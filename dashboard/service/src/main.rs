#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("The dashboard launcher requires Windows.");
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match windows_main::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
mod windows_main {
    use std::io::{self, BufRead, Read, Write};
    use std::path::PathBuf;

    use vss_dashboard_service::{
        Environment,
        runtime::{ControlCommand, LaunchOptions, Runtime, read_control_command},
    };

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut arguments = std::env::args().skip(1);
        let environment = match arguments.next().as_deref() {
            Some("development") => Environment::Development,
            Some("staging") => Environment::Staging,
            Some("production") => Environment::Production,
            _ => return Err("Expected environment development, staging or production.".into()),
        };
        let first = arguments.next();
        let (project_id, flag) = match first.as_deref() {
            Some("--browser-resources") => (None, first),
            _ => (first, arguments.next()),
        };
        let resources = match flag.as_deref() {
            None => None,
            Some("--browser-resources") => Some(PathBuf::from(
                arguments.next().ok_or("Missing browser resource path.")?,
            )),
            _ => return Err("Expected --browser-resources followed by an absolute path.".into()),
        };
        if arguments.next().is_some() {
            return Err("Unexpected dashboard launch argument.".into());
        }
        require_launcher_pipe()?;
        let bootstrap = read_bootstrap(io::stdin().lock())?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let dashboard = Runtime::start(LaunchOptions {
                environment,
                project_id,
                bootstrap,
            })
            .await?;
            let dashboard = match resources {
                Some(dist) => dashboard.with_browser(&dist)?,
                None => dashboard,
            };
            let approve = dashboard.browser_approver();
            let (stop, signal) = tokio::sync::oneshot::channel();
            dashboard
                .run_verified(
                    async {
                        let _ = signal.await;
                    },
                    |ready| {
                        let mut output = io::stdout().lock();
                        serde_json::to_writer(&mut output, ready)?;
                        writeln!(output)?;
                        output.flush()?;
                        std::thread::Builder::new()
                            .name("dashboard-control".into())
                            .spawn(move || {
                                let _ = run_control(approve);
                                let _ = stop.send(());
                            })?;
                        Ok(())
                    },
                )
                .await?;
            Ok(())
        })
    }

    fn run_control(approve: impl Fn(&str) -> bool) -> io::Result<()> {
        let mut input = io::stdin().lock();
        while let Some(command) = read_control_command(&mut input)? {
            let result = match command {
                ControlCommand::Stop => break,
                ControlCommand::Pair(code) if approve(&code) => "VSS_PAIR_ACCEPTED",
                _ => "VSS_PAIR_REJECTED",
            };
            let mut output = io::stdout().lock();
            writeln!(output, "{result}")?;
            output.flush()?;
        }
        Ok(())
    }

    fn require_launcher_pipe() -> io::Result<()> {
        use windows_sys::Win32::{
            Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
            System::Console::{GetStdHandle, STD_INPUT_HANDLE},
        };

        // SAFETY: These calls inspect the borrowed process standard handle.
        // Invalid or absent handles yield a type other than FILE_TYPE_PIPE.
        let kind = unsafe { GetFileType(GetStdHandle(STD_INPUT_HANDLE)) };
        if kind == FILE_TYPE_PIPE {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Dashboard must start with a private launcher input pipe.",
            ))
        }
    }

    fn read_bootstrap(reader: impl BufRead) -> io::Result<[u8; 32]> {
        let mut input = reader.take(67);
        let mut line = Vec::with_capacity(66);
        input.read_until(b'\n', &mut line)?;
        let mut key = [0; 32];
        let decoded = line.strip_suffix(b"\n").and_then(|bytes| {
            let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
            if bytes.len() == 64 && hex::decode_to_slice(bytes, &mut key).is_ok() {
                Some(())
            } else {
                None
            }
        });
        line.fill(0);
        decoded.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected one bootstrap frame on the private input pipe.",
            )
        })?;
        Ok(key)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn private_bootstrap_frame_is_bounded_and_leaves_the_stop_frame_unread() {
            let secret = [0x29; 32];
            let wire = format!("{}\r\nstop\r\n", hex::encode(secret));
            let mut input = io::Cursor::new(wire.into_bytes());
            assert_eq!(read_bootstrap(&mut input).unwrap(), secret);
            let mut stop = String::new();
            input.read_line(&mut stop).unwrap();
            assert_eq!(stop, "stop\r\n");

            let overlong = "a".repeat(100);
            let bad = read_bootstrap(overlong.as_bytes()).unwrap_err();
            assert_eq!(bad.kind(), io::ErrorKind::InvalidInput);
            assert!(!bad.to_string().contains(&overlong));
        }
    }
}
