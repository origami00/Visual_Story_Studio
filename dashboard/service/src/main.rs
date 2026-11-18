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

    use vss_dashboard_service::{
        Environment,
        runtime::{LaunchOptions, Runtime},
    };

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut arguments = std::env::args().skip(1);
        let environment = match arguments.next().as_deref() {
            Some("development") => Environment::Development,
            Some("staging") => Environment::Staging,
            Some("production") => Environment::Production,
            _ => return Err("Expected environment development, staging or production.".into()),
        };
        let project_id = arguments.next();
        if arguments.next().is_some() {
            return Err("Expected an environment and optional project UUID.".into());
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
            let (stop, signal) = tokio::sync::oneshot::channel();
            // The private stdin control pipe stops the process on "stop" or EOF.
            // An ordinary thread makes a blocked stdin read independent of Tokio shutdown.
            std::thread::Builder::new()
                .name("dashboard-control".into())
                .spawn(move || {
                    let mut input = io::stdin().lock().take(7);
                    let mut frame = Vec::new();
                    let _ = input.read_until(b'\n', &mut frame);
                    let _ = stop.send(());
                })?;
            dashboard
                .run_verified(
                    async {
                        let _ = signal.await;
                    },
                    |ready| {
                        let mut output = io::stdout().lock();
                        serde_json::to_writer(&mut output, ready)?;
                        writeln!(output)?;
                        output.flush()
                    },
                )
                .await?;
            Ok(())
        })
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
