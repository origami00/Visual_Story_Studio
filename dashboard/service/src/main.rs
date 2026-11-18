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
        collectors::local::{LocalAction, LocalBinding},
        runtime::{ControlCommand, LaunchOptions, Runtime, collect_local, read_control_command},
    };

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut arguments = std::env::args().skip(1);
        let first_arg = arguments.next();
        let collecting = first_arg.as_deref() == Some("collect-local");
        let environment_arg = if collecting {
            arguments.next()
        } else {
            first_arg
        };
        let environment = match environment_arg.as_deref() {
            Some("development") => Environment::Development,
            Some("staging") => Environment::Staging,
            Some("production") => Environment::Production,
            _ => return Err("Expected environment development, staging or production.".into()),
        };
        if collecting {
            if arguments.next().is_some() {
                return Err("Expected collect-local followed by the environment.".into());
            }
            require_launcher_pipe()?;
            let (binding, action) = read_local_request(io::stdin().lock())?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let value = runtime
                .block_on(collect_local(environment, &binding, action))
                .map_err(|error| -> Box<dyn std::error::Error> { error })?;
            writeln!(io::stdout().lock(), "{value}")?;
            return Ok(());
        }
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

    fn read_local_request(reader: impl Read) -> io::Result<(LocalBinding, LocalAction)> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            binding: LocalBinding,
            action: LocalAction,
        }

        const LIMIT: u64 = 32 * 1024;
        let mut bytes = Vec::new();
        reader.take(LIMIT + 1).read_to_end(&mut bytes)?;
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid local collector request",
            )
        };
        if bytes.len() as u64 > LIMIT {
            return Err(invalid());
        }
        let Request { binding, action } = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        Ok((binding, action))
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
        fn local_request_uses_one_bounded_frame_and_rejects_paths_on_scan() {
            let mut request = serde_json::json!({
                "binding":{"project_id":"p","source_id":"s","principal_id":"operator",
                           "development_session_id":"d","task_uuid":"t","worktree_id":"w"},
                "action":{"operation":"scan","snapshot_id":"one"}
            });
            let (b, action) = read_local_request(request.to_string().as_bytes()).unwrap();
            assert_eq!(b.worktree_id, "w");
            assert!(matches!(action, LocalAction::Scan { .. }));
            request["action"]["worktree"] = "unregistered".into();
            assert!(read_local_request(request.to_string().as_bytes()).is_err());
            assert!(read_local_request([b' '; 32 * 1024 + 1].as_slice()).is_err());
        }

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
