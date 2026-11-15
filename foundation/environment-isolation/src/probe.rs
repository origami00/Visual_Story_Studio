//! Native process entry points used by the Foundation integration test.
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::ptr;

use serde_json::{Value, json};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    GetCurrentProcessExplicitAppUserModelID, SetCurrentProcessExplicitAppUserModelID,
};

use crate::{Environment, IsolationError, Resource, Store};

/// Each executable supplies its environment as a compiled constant.
pub fn main(active: Environment) {
    match run(active) {
        Ok(receipt) => println!("{receipt}"),
        Err(error @ IsolationError::CrossEnvironment { .. }) => {
            eprintln!("CROSS_ENVIRONMENT: {error}");
            std::process::exit(2);
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

fn run(active: Environment) -> Result<Value, IsolationError> {
    let app_id = windows_identity(active.profile().application_id)?;
    let mut arguments = std::env::args_os().skip(1);
    let root = arguments
        .next()
        .ok_or_else(|| invalid("expected a synthetic fixture root"))?;
    let requested = argument(arguments.next())?;
    let requested = Environment::ALL
        .into_iter()
        .find(|env| env.name() == requested)
        .ok_or_else(|| invalid("unknown environment"))?;
    let operation = argument(arguments.next())?;
    let category = argument(arguments.next())?;
    let resource = match category.as_str() {
        "config" => Resource::Settings,
        "database" => Resource::Database,
        "log" => Resource::Log,
        "asset" => Resource::Asset("sample"),
        _ => return Err(invalid("unknown resource")),
    };

    let root = fixture_root(PathBuf::from(root))?;
    let store = Store::open(&root, active)?;
    let value = match (operation.as_str(), arguments.next(), arguments.next()) {
        ("read", None, None) => store.read(requested, resource)?,
        ("write", Some(value), None) => {
            store.write(requested, resource, argument(Some(value))?.as_bytes())?;
            None
        }
        _ => return Err(invalid("expected read or write with a single value")),
    };
    Ok(json!({
        "environment": active,
        "pid": std::process::id(),
        "application_id": app_id,
        "root": store.root(),
        "resource": category,
        "operation": operation,
        "value": value,
    }))
}

fn fixture_root(path: PathBuf) -> Result<PathBuf, IsolationError> {
    let canonical = path.canonicalize()?;
    let temporary = std::env::temp_dir().canonicalize()?;
    let name = canonical.file_name().and_then(|name| name.to_str());
    if canonical.parent() != Some(temporary.as_path())
        || !name.is_some_and(|name| name.starts_with("vss-fnd009-"))
        || crate::is_reparse(&std::fs::symlink_metadata(&path)?)
    {
        return Err(invalid(
            "the probe requires a vss-fnd009-* directory under Windows Temp",
        ));
    }
    Ok(canonical)
}

fn argument(argument: Option<OsString>) -> Result<String, IsolationError> {
    argument
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| invalid("missing or non-Unicode argument"))
}

fn invalid(message: &'static str) -> IsolationError {
    io::Error::new(io::ErrorKind::InvalidInput, message).into()
}

fn windows_identity(expected: &str) -> io::Result<String> {
    let wide: Vec<_> = expected.encode_utf16().chain([0]).collect();
    // SAFETY: wide is a live, NUL-terminated UTF-16 app identifier.
    let result = unsafe { SetCurrentProcessExplicitAppUserModelID(wide.as_ptr()) };
    if result < 0 {
        return Err(io::Error::other(format!(
            "setting AppUserModelID failed: {result:#010x}"
        )));
    }

    let mut raw = ptr::null_mut();
    // SAFETY: raw is a valid output pointer. On success, Windows allocates a
    // NUL-terminated string and transfers ownership to the caller.
    let result = unsafe { GetCurrentProcessExplicitAppUserModelID(&mut raw) };
    if result < 0 || raw.is_null() {
        return Err(io::Error::other(format!(
            "reading AppUserModelID failed: {result:#010x}"
        )));
    }
    // SAFETY: the Windows API guarantees the readable string through its NUL.
    // AppUserModelIDs contain at most 128 UTF-16 units.
    let observed = unsafe {
        let length = (0..=128).find(|index| raw.add(*index).read() == 0);
        let observed =
            length.map(|len| String::from_utf16_lossy(std::slice::from_raw_parts(raw, len)));
        CoTaskMemFree(raw.cast());
        observed
    };
    if let Some(observed) = observed.filter(|observed| observed == expected) {
        Ok(observed)
    } else {
        Err(io::Error::other(
            "Windows returned a different AppUserModelID",
        ))
    }
}
