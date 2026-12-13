use std::path::PathBuf;

/// The owner is the invoking Tauri window's HWND, obtained on the Rust side.
#[cfg(windows)]
pub fn choose_directory(owner: isize, title: &str) -> Result<Option<PathBuf>, String> {
    if owner == 0 {
        return Err("无法获取目录选择器的父窗口".into());
    }
    if title.contains('\0') {
        return Err("目录选择器标题含有无效字符".into());
    }
    let title = if title.trim().is_empty() {
        "选择文件夹"
    } else {
        title
    };
    native::show(owner, title, true).map_err(|error| format!("无法选择文件夹（{error}）"))
}

#[cfg(windows)]
pub(crate) fn choose_file(owner: isize, title: &str) -> Result<Option<PathBuf>, String> {
    if owner == 0 || title.contains('\0') {
        return Err("无法打开素材文件选择器。".into());
    }
    native::show(owner, title, false).map_err(|error| format!("无法选择素材（{error}）"))
}

#[cfg(not(windows))]
pub fn choose_directory(_owner: isize, _title: &str) -> Result<Option<PathBuf>, String> {
    Err("目录选择器目前仅支持 Windows".into())
}

#[cfg(windows)]
mod native {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows::{
        Win32::{
            Foundation::{E_POINTER, ERROR_CANCELLED, HWND},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
                FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
                IFileOpenDialog, SIGDN_FILESYSPATH,
            },
        },
        core::{HSTRING, PWSTR, Result},
    };

    struct Apartment;

    impl Drop for Apartment {
        fn drop(&mut self) {
            // Both S_OK and S_FALSE require a matching call on this thread.
            unsafe { CoUninitialize() }
        }
    }

    struct ShellPath(PWSTR);

    impl Drop for ShellPath {
        fn drop(&mut self) {
            // IShellItem::GetDisplayName transfers a task-allocator string.
            unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) }
        }
    }

    pub(super) fn show(owner: isize, title: &str, folders: bool) -> Result<Option<PathBuf>> {
        // Stay on this thread and release the shell objects before the apartment.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _apartment = Apartment;
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()?
                    | if folders {
                        FOS_PICKFOLDERS
                    } else {
                        FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS
                    }
                    | FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST
                    | FOS_NOCHANGEDIR
                    | FOS_DONTADDTORECENT,
            )?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if let Err(error) = dialog.Show(Some(HWND(owner as *mut _))) {
                if error.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(None);
                }
                return Err(error);
            }

            let selected = dialog.GetResult()?;
            let path = ShellPath(selected.GetDisplayName(SIGDN_FILESYSPATH)?);
            if path.0.is_null() {
                return Err(E_POINTER.into());
            }
            // Copy the complete Windows path before ShellPath frees the buffer.
            Ok(Some(PathBuf::from(OsString::from_wide(path.0.as_wide()))))
        }
    }
}
