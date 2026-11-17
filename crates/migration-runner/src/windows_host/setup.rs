use std::ffi::c_void;
#[cfg(test)]
use std::fs;
use std::mem::{self, MaybeUninit};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE},
    Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
    System::{
        Com::CoTaskMemFree,
        Registry::*,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
    UI::Shell::{
        FOLDERID_LocalAppData, GetCurrentProcessExplicitAppUserModelID, SHGetKnownFolderPath,
        SetCurrentProcessExplicitAppUserModelID,
    },
};

use super::native_files::{from_windows_string, sid_string, wide};
use super::{Anchor, Application, FirstSetup, PATH, Result, invalid, io_error, parse, serialize};
use crate::WithCode;

pub(super) fn local_app_data() -> Result<PathBuf> {
    let mut result = ptr::null_mut();
    // SAFETY: this binds to the current user's standard Windows Known Folder.
    let status =
        unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, ptr::null_mut(), &mut result) };
    allocated_name(status, result).map(PathBuf::from)
}

pub(super) fn identify_process(application: Application) -> Result<()> {
    let expected = application.app_id();
    let name = wide(expected.as_ref());
    // SAFETY: name is a NUL-terminated AppUserModelID.
    let status = unsafe { SetCurrentProcessExplicitAppUserModelID(name.as_ptr()) };
    if status < 0 {
        return Err(invalid("setting Windows process identity failed"));
    }
    let mut raw = ptr::null_mut();
    // SAFETY: raw is the documented writable string output.
    let status = unsafe { GetCurrentProcessExplicitAppUserModelID(&mut raw) };
    if allocated_name(status, raw)? != expected {
        return Err(invalid("unexpected Windows process identity"));
    }
    Ok(())
}

fn allocated_name(status: i32, raw: *mut u16) -> Result<String> {
    if status < 0 || raw.is_null() {
        return Err(invalid(format!(
            "Windows identity query failed: {status:#x}"
        )));
    }
    // SAFETY: a successful Shell query yields a live, terminated, COM-allocated string.
    let result = unsafe { from_windows_string(raw) };
    // SAFETY: the Shell query transferred ownership to the caller.
    unsafe { CoTaskMemFree(raw.cast()) };
    result
}

struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: this is the owned process token from OpenProcessToken.
        unsafe { CloseHandle(self.0) };
    }
}

pub(super) fn user_sid() -> Result<String> {
    let mut token = ptr::null_mut();
    // SAFETY: the process pseudo-handle is valid, and token is a writable output.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io_error());
    }
    let token = Token(token);
    let mut size = 0;
    // SAFETY: a null buffer with length zero asks Windows for the required bytes.
    unsafe { GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size) };
    if (size as usize) < mem::size_of::<TOKEN_USER>() {
        return Err(io_error());
    }
    let mut storage =
        vec![MaybeUninit::<usize>::uninit(); (size as usize).div_ceil(mem::size_of::<usize>())];
    // SAFETY: aligned storage is writable and large enough for the token information.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            storage.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io_error());
    }
    // SAFETY: GetTokenInformation wrote TOKEN_USER and the SID lives in storage.
    sid_string(unsafe { (*storage.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}

pub(super) enum Ledger {
    Windows(Application),
    #[cfg(test)]
    Synthetic(PathBuf),
}

impl Ledger {
    pub fn setup(&self) -> Result<Option<FirstSetup>> {
        self.read(false)
    }

    pub fn anchor(&self) -> Result<Option<Anchor>> {
        self.read(true)
    }

    fn read<T: serde::de::DeserializeOwned>(&self, anchor: bool) -> Result<Option<T>> {
        let bytes = match self {
            Self::Windows(app) => {
                let Some(key) = Key::open(&key_name(*app, anchor), KEY_QUERY_VALUE)? else {
                    return Ok(None);
                };
                let Some(value) = key.read()? else {
                    if anchor {
                        return Err(invalid(
                            "first registration was claimed but initialization is unconfirmed",
                        ));
                    }
                    return Ok(None);
                };
                value
            }
            #[cfg(test)]
            Self::Synthetic(base) => {
                let path = base.join(if anchor { "anchor" } else { "setup" });
                if super::native_files::absent(&path)? {
                    return Ok(None);
                }
                fs::read(path).code(PATH)?
            }
        };
        parse(&bytes).map(Some)
    }

    pub fn claim(&self) -> Result<()> {
        match self {
            Self::Windows(app) => {
                let name = wide(key_name(*app, true).as_ref());
                let mut raw = ptr::null_mut();
                let mut disposition = 0;
                // SAFETY: the NUL-terminated subkey contains fixed application identifiers.
                // The call creates precisely the permanent per-user claim, with default security.
                let result = unsafe {
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        name.as_ptr(),
                        0,
                        ptr::null(),
                        REG_OPTION_NON_VOLATILE,
                        KEY_QUERY_VALUE | KEY_SET_VALUE,
                        ptr::null(),
                        &mut raw,
                        &mut disposition,
                    )
                };
                win(result)?;
                let key = Key(raw);
                if disposition != REG_CREATED_NEW_KEY {
                    return Err(invalid("first registration has already been claimed"));
                }
                // SAFETY: this owns the newly created HKCU claim.
                win(unsafe { RegFlushKey(key.0) })
            }
            #[cfg(test)]
            Self::Synthetic(base) => super::native_files::create_file(&base.join("anchor"), b""),
        }
    }

    pub fn consume_setup(&self) -> Result<()> {
        match self {
            Self::Windows(app) => {
                let key = Key::open(&key_name(*app, false), KEY_SET_VALUE)?
                    .ok_or_else(|| invalid("first-registration proof disappeared"))?;
                let name = wide("Record".as_ref());
                // SAFETY: the key and fixed value name are valid.
                win(unsafe { RegDeleteValueW(key.0, name.as_ptr()) })?;
                // SAFETY: the key is live and owned by this scope.
                win(unsafe { RegFlushKey(key.0) })
            }
            #[cfg(test)]
            Self::Synthetic(base) => fs::remove_file(base.join("setup")).code(PATH),
        }
    }

    pub fn complete(&self, value: &Anchor) -> Result<()> {
        let bytes = serialize(value)?;
        match self {
            Self::Windows(app) => {
                let key = Key::open(&key_name(*app, true), KEY_SET_VALUE)?
                    .ok_or_else(|| invalid("first-registration claim disappeared"))?;
                let name = wide("Record".as_ref());
                // SAFETY: buffers and the owned writable key remain live through this operation.
                win(unsafe {
                    RegSetValueExW(
                        key.0,
                        name.as_ptr(),
                        0,
                        REG_BINARY,
                        bytes.as_ptr(),
                        bytes.len() as u32,
                    )
                })?;
                // SAFETY: the key is owned by this value.
                win(unsafe { RegFlushKey(key.0) })
            }
            #[cfg(test)]
            Self::Synthetic(base) => {
                use std::io::Write;
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(base.join("anchor"))
                    .code(PATH)?;
                file.write_all(&bytes)
                    .and_then(|()| file.sync_all())
                    .code(PATH)
            }
        }
    }
}

fn key_name(app: Application, anchor: bool) -> String {
    let suffix = if anchor { r"\RegistryClaim" } else { "" };
    format!(
        r"Software\VisualStoryStudio\{}\FirstSetup{suffix}",
        app.app_id()
    )
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle was returned to this owner by an opening or creation call.
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(name: &str, access: REG_SAM_FLAGS) -> Result<Option<Self>> {
        let name = wide(name.as_ref());
        let mut raw = ptr::null_mut();
        // SAFETY: name is terminated and raw is writable. This never creates a key.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, access, &mut raw) };
        if status == ERROR_FILE_NOT_FOUND {
            Ok(None)
        } else {
            win(status)?;
            Ok(Some(Self(raw)))
        }
    }

    fn read(&self) -> Result<Option<Vec<u8>>> {
        let name = wide("Record".as_ref());
        let mut size = 0;
        // SAFETY: the key and name are live; a null result buffer queries size.
        let status = unsafe {
            RegGetValueW(
                self.0,
                ptr::null(),
                name.as_ptr(),
                RRF_RT_REG_BINARY,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        win(status)?;
        if size == 0 || size > 32768 {
            return Err(invalid("invalid Windows setup evidence size"));
        }
        let mut bytes = vec![0; size as usize];
        // SAFETY: bytes is writable and sized to the first query.
        win(unsafe {
            RegGetValueW(
                self.0,
                ptr::null(),
                name.as_ptr(),
                RRF_RT_REG_BINARY,
                ptr::null_mut(),
                bytes.as_mut_ptr().cast::<c_void>(),
                &mut size,
            )
        })?;
        bytes.truncate(size as usize);
        Ok(Some(bytes))
    }
}

fn win(status: u32) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32)).code(PATH)
    }
}

#[cfg(test)]
pub(super) fn synthetic_ledger(base: &Path) -> Ledger {
    Ledger::Synthetic(base.to_path_buf())
}
