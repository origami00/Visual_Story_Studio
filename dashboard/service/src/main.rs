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
    use serde::Deserialize;
    use std::io::{self, BufRead, Read, Write};
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use vss_dashboard_service::{
        Environment,
        collectors::{
            github::{Binding as GitHubBinding, Target},
            local::{LocalAction, LocalBinding},
        },
        runtime::{
            ControlCommand, LaunchOptions, ReportWriterOptions, RoundRequest, Runtime,
            collect_local, read_control_command, register_github, register_staging_project,
            report_round, sync_github,
        },
    };

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut arguments = std::env::args().skip(1);
        let first_arg = arguments.next();
        let github = first_arg.as_deref() == Some("collect-github");
        let reporting = first_arg.as_deref() == Some("report-round");
        let registering = first_arg.as_deref() == Some("register-project");
        let native_command =
            registering || reporting || github || first_arg.as_deref() == Some("collect-local");
        let environment_arg = if native_command {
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
        if native_command {
            if arguments.next().is_some() {
                return Err("Expected only the environment after the command name.".into());
            }
            if registering && environment != Environment::Staging {
                return Err("Project registration requires the Staging environment.".into());
            }
            require_launcher_pipe()?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            if registering {
                let request: ProjectRegistrationRequest = read_frame(io::stdin().lock())?;
                let result = runtime
                    .block_on(register_staging_project(
                        &request.repository_id,
                        &request.name,
                    ))
                    .map_err(|error| -> Box<dyn std::error::Error> { error })?;
                writeln!(io::stdout().lock(), "{}", serde_json::to_string(&result)?)?;
                return Ok(());
            }
            if reporting {
                let request: RoundRequest =
                    read_bounded_frame(io::stdin().lock(), 6 * 1024 * 1024 + 64 * 1024)?;
                let result = runtime
                    .block_on(report_round(environment, request))
                    .map_err(|e| -> Box<dyn std::error::Error> { e })?;
                writeln!(io::stdout().lock(), "{result}")?;
                return Ok(());
            }
            if github {
                let request = read_frame(io::stdin().lock())?;
                return runtime
                    .block_on(run_github(environment, request))
                    .map_err(|e| -> Box<dyn std::error::Error> { e });
            }
            let (binding, action) = read_local_request(io::stdin().lock())?;
            let value = runtime
                .block_on(collect_local(environment, &binding, action))
                .map_err(|error| -> Box<dyn std::error::Error> { error })?;
            writeln!(io::stdout().lock(), "{value}")?;
            return Ok(());
        }
        let mut arguments = arguments.peekable();
        let project_id = arguments.next_if(|value| !value.starts_with("--"));
        let mut resources = None;
        let mut enable_report_writer = false;
        while let Some(flag) = arguments.next() {
            match flag.as_str() {
                "--browser-resources" if resources.is_none() => {
                    resources = Some(PathBuf::from(
                        arguments.next().ok_or("Missing browser resource path.")?,
                    ))
                }
                "--report-writer" if !enable_report_writer && project_id.is_some() => {
                    enable_report_writer = true
                }
                _ => return Err("Unexpected dashboard launch argument.".into()),
            }
        }
        require_launcher_pipe()?;
        let (bootstrap, report_writer) = {
            let mut pipe = io::stdin().lock();
            let bootstrap = read_bootstrap(&mut pipe)?;
            let writer = if enable_report_writer {
                Some(read_writer_frame(&mut pipe)?)
            } else {
                None
            };
            (bootstrap, writer)
        };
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
            let dashboard = match report_writer {
                Some(writer) => dashboard.with_report_writer(writer)?,
                None => dashboard,
            };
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

        let Request { binding, action } = read_frame(reader)?;
        Ok((binding, action))
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct GitHubRequest {
        binding: GitHubBinding,
        action: GitHubAction,
    }

    #[derive(Deserialize)]
    #[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
    enum GitHubAction {
        Register { target: Target },
        Sync { token: Option<String> },
        Watch { token: Option<String> },
    }

    async fn run_github(
        environment: Environment,
        request: GitHubRequest,
    ) -> vss_dashboard_service::collectors::github::SyncResult<()> {
        let GitHubRequest { binding, action } = request;
        let (watch, token) = match action {
            GitHubAction::Register { target } => {
                register_github(environment, &binding, &target).await?;
                writeln!(
                    io::stdout().lock(),
                    "{}",
                    serde_json::json!({"pull_number":binding.pull_number})
                )?;
                return Ok(());
            }
            GitHubAction::Sync { token } => (false, token),
            GitHubAction::Watch { token } => (true, token),
        };
        let mut previous = None;
        loop {
            let view = sync_github(environment, &binding, token.clone()).await?;
            if previous.as_ref() != Some(&view) {
                let mut output = io::stdout().lock();
                serde_json::to_writer(&mut output, &view)?;
                writeln!(output)?;
                output.flush()?;
            }
            if !watch {
                return Ok(());
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            let wait = view.next_sync_at.saturating_sub(now as i64).clamp(1, 3600) as u64;
            previous = Some(view);
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ProjectRegistrationRequest {
        repository_id: String,
        name: String,
    }

    fn read_frame<T: serde::de::DeserializeOwned>(reader: impl Read) -> io::Result<T> {
        read_bounded_frame(reader, 32 * 1024)
    }

    fn read_writer_frame(reader: &mut impl BufRead) -> io::Result<ReportWriterOptions> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Grant {
            binding: vss_dashboard_service::reports::Binding,
            bearer: String,
            csrf: String,
        }
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid private report writer frame",
            )
        };
        let mut line = Vec::new();
        reader.take(32 * 1024 + 1).read_until(b'\n', &mut line)?;
        if line.len() > 32 * 1024 || line.last() != Some(&b'\n') {
            return Err(invalid());
        }
        let decoded = serde_json::from_slice::<Grant>(&line);
        line.fill(0);
        let grant = decoded.map_err(|_| invalid())?;
        let mut bearer = [0; 32];
        let mut csrf = [0; 32];
        hex::decode_to_slice(&grant.bearer, &mut bearer).map_err(|_| invalid())?;
        hex::decode_to_slice(&grant.csrf, &mut csrf).map_err(|_| invalid())?;
        Ok(ReportWriterOptions {
            binding: grant.binding,
            bearer,
            csrf,
        })
    }

    fn read_bounded_frame<T: serde::de::DeserializeOwned>(
        reader: impl Read,
        limit: u64,
    ) -> io::Result<T> {
        let mut bytes = Vec::new();
        reader.take(limit + 1).read_to_end(&mut bytes)?;
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid local collector request",
            )
        };
        if bytes.len() as u64 > limit {
            return Err(invalid());
        }
        let message = serde_json::from_slice(&bytes).map_err(|_| invalid());
        bytes.fill(0);
        message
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
        fn explicit_report_grant_consumes_one_private_line_and_leaves_lifecycle_control() {
            let grant = serde_json::json!({"binding":{"project_id":"p","source_id":"operator",
                "principal_id":"fixture","task_uuids":["00000000-0000-4000-8000-000000000001"]},
                "bearer":"ab".repeat(32),"csrf":"cd".repeat(32)});
            let wire = format!("{}\nstop\n", grant);
            let mut reader = io::Cursor::new(wire.as_bytes());
            let parsed = read_writer_frame(&mut reader).unwrap();
            assert_eq!(parsed.bearer, [0xab; 32]);
            assert_eq!(parsed.csrf, [0xcd; 32]);
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            assert_eq!(command, "stop\n");
            let raw = format!("{}\n", "private-sentinel".repeat(4000));
            let error = read_writer_frame(&mut io::Cursor::new(raw)).err().unwrap();
            assert!(!error.to_string().contains("private-sentinel"));
        }

        #[test]
        fn bridge_private_frame_preserves_original_export_text() {
            let package = "\u{feff}{\r\n  \"source\": \"测试\"\r\n}\n";
            let body = serde_json::json!({"binding":{"project_id":"p","source_id":"s","principal_id":"u",
                "task_uuids":["00000000-0000-4000-8000-000000000001"]},
                "action":{"operation":"import_bridge","session_id":"00000000-0000-4000-8000-000000000002",
                "package_json":package}});
            let request: RoundRequest =
                read_bounded_frame(body.to_string().as_bytes(), 65536).unwrap();
            let vss_dashboard_service::runtime::RoundAction::ImportBridge { package_json, .. } =
                request.action
            else {
                panic!("wrong round command")
            };
            assert_eq!(package_json.as_bytes(), package.as_bytes());
        }

        #[test]
        fn github_request_accepts_a_private_token_only_for_sync_or_watch() {
            let binding = serde_json::json!({"project_id":"p","source_id":"s","principal_id":"owner",
                "development_session_id":"round","task_uuid":"task","pull_number":43});
            let mut request = serde_json::json!({"binding":binding, "action":{"operation":"watch","token":"fixture-only"}});
            let decoded: GitHubRequest = read_frame(request.to_string().as_bytes()).unwrap();
            assert!(matches!(decoded.action, GitHubAction::Watch { .. }));
            request["action"]["origin"] = "https://fixture.invalid".into();
            assert!(read_frame::<GitHubRequest>(request.to_string().as_bytes()).is_err());
            request["action"] = serde_json::json!({"operation":"register","target":{
                "repository":"example/test","repository_id":12,"base_branch":"main","interval_seconds":300
            },"token":"fixture-only"});
            assert!(read_frame::<GitHubRequest>(request.to_string().as_bytes()).is_err());
        }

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
