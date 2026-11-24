use std::future;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::client::conn::http1::{self, SendRequest};
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

use super::*;
use crate::NewProject;

const ALPHA: &str = "10000000-0000-4000-8000-000000000001";
const BETA: &str = "10000000-0000-4000-8000-000000000002";
const NONCE: [u8; 32] = [7; 32];

#[tokio::test]
async fn collection_opens_only_initialized_environment_directories() {
    let temp = tempfile::tempdir().unwrap();
    let b = LocalBinding {
        project_id: ALPHA.into(),
        worktree_id: "test-tree".into(),
        source_id: "source".into(),
        principal_id: "operator".into(),
        task_uuid: BETA.into(),
        development_session_id: ALPHA.into(),
    };
    let scan = || LocalAction::Scan {
        snapshot_id: BETA.into(),
    };
    assert!(
        collect_local_in(temp.path(), Environment::Development, &b, scan())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
    let _dev = windows::prepare_root(temp.path(), Environment::Development).unwrap();
    assert!(
        collect_local_in(temp.path(), Environment::Staging, &b, scan())
            .await
            .is_err()
    );
    assert!(
        !temp
            .path()
            .join("VisualStoryStudio/Dashboard/Staging")
            .exists()
    );
}

fn options(environment: Environment) -> LaunchOptions {
    LaunchOptions {
        environment,
        project_id: None,
        bootstrap: NONCE,
    }
}

#[tokio::test]
async fn staging_registration_reuses_matching_project_without_overwriting_it() {
    let temp = tempfile::tempdir().unwrap();
    assert!(
        register_staging_project_in(temp.path(), "42", "Example repository")
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
    let environment = Environment::Staging;
    let root = windows::prepare_root(temp.path(), environment).unwrap();
    let files = StoreFiles::in_root(&root);
    let state = files.inspect(&root).unwrap();
    let (_, store) = open_bound_store(&root, &files, state, environment)
        .await
        .unwrap();
    store.close().await.unwrap();

    for (repository_id, name) in [
        ("0", "Example repository"),
        ("042", "Example repository"),
        ("42", " "),
        ("42", "Example\nrepository"),
    ] {
        assert!(
            register_staging_project_in(temp.path(), repository_id, name)
                .await
                .is_err()
        );
    }

    let (first, concurrent) = tokio::join!(
        register_staging_project_in(temp.path(), "42", "Example repository"),
        register_staging_project_in(temp.path(), "42", "Example repository"),
    );
    let first = first.unwrap();
    let concurrent = concurrent.unwrap();
    assert_ne!(first.created, concurrent.created);
    assert_eq!(first.project_id, concurrent.project_id);
    let repeated = register_staging_project_in(temp.path(), "42", "Example repository")
        .await
        .unwrap();
    assert!(!repeated.created);
    assert_eq!(first.project_id, repeated.project_id);
    assert!(crate::store::is_uuid(&first.project_id));
    assert!(
        register_staging_project_in(temp.path(), "42", "Different repository name")
            .await
            .is_err()
    );

    let (_, mut store) = open_collection_store(temp.path(), environment)
        .await
        .unwrap();
    assert_eq!(
        store.project_registration("42").await.unwrap(),
        Some((first.project_id.clone(), "Example repository".into(), None))
    );
    store
        .register_project(NewProject {
            project_id: "legacy-project",
            repository_id: "43",
            name: "Legacy repository",
        })
        .await
        .unwrap();
    sqlx::query("UPDATE projects SET archived_at = '2026-11-23' WHERE project_id = ?")
        .bind(&first.project_id)
        .execute(&mut store.connection)
        .await
        .unwrap();
    store.close().await.unwrap();

    assert!(
        register_staging_project_in(temp.path(), "42", "Example repository")
            .await
            .is_err()
    );
    assert!(
        register_staging_project_in(temp.path(), "43", "Legacy repository")
            .await
            .is_err()
    );
}

struct Running {
    address: SocketAddrV4,
    ready: ReadyStatus,
    stop: oneshot::Sender<()>,
    serve: JoinHandle<Result<(), RuntimeError>>,
}

impl Running {
    async fn stop(self) {
        self.stop.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(7), self.serve)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}

async fn serve(runtime: Runtime) -> Running {
    let address = runtime.address;
    let ready = runtime.ready();
    let (stop, wait) = oneshot::channel();
    let service = tokio::spawn(async move {
        runtime
            .serve(async {
                let _ = wait.await;
            })
            .await
    });
    Running {
        address,
        ready,
        stop,
        serve: service,
    }
}

struct Client {
    send: SendRequest<Full<Bytes>>,
    drive: JoinHandle<()>,
    authority: String,
    origin: String,
}

impl Client {
    async fn connect(address: SocketAddrV4) -> Self {
        let stream = TcpStream::connect(address).await.unwrap();
        let SocketAddr::V4(local) = stream.local_addr().unwrap() else {
            panic!("fixture requires IPv4");
        };
        peer::verify_owner(local, address, std::process::id()).unwrap();
        let (send, connection) = http1::handshake(TokioIo::new(stream)).await.unwrap();
        let drive = tokio::spawn(async move {
            let _ = connection.await;
        });
        Self {
            send,
            drive,
            authority: address.to_string(),
            origin: format!("http://{address}"),
        }
    }

    async fn request(
        &mut self,
        method: Method,
        path: &'static str,
        content: Option<Value>,
        token: Option<&str>,
        host_override: Option<&str>,
        origin_override: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, host_override.unwrap_or(&self.authority))
            .header(header::ORIGIN, origin_override.unwrap_or(&self.origin));
        let body = match content {
            Some(body) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Bytes::from(serde_json::to_vec(&body).unwrap())
            }
            None => Bytes::new(),
        };
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = self
            .send
            .send_request(request.body(Full::new(body)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
        let payload = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&payload).unwrap())
    }

    async fn bootstrap(&mut self) -> (StatusCode, Value) {
        self.request(
            Method::POST,
            "/api/v1/auth/bootstrap",
            Some(serde_json::json!({"nonce":hex::encode(NONCE)})),
            None,
            None,
            None,
        )
        .await
    }

    async fn get(&mut self, path: &'static str, token: Option<&str>) -> (StatusCode, Value) {
        self.request(Method::GET, path, None, token, None, None)
            .await
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.drive.abort();
    }
}

#[tokio::test]
async fn verified_start_survives_client_disconnect_and_restarts_with_same_identity() {
    let fixture = tempfile::tempdir().unwrap();
    let first = Runtime::start_in(fixture.path(), options(Environment::Development), 0)
        .await
        .unwrap();
    let address = first.address;
    assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
    let (stop, wait) = oneshot::channel();
    let (ready, notification) = oneshot::channel();
    let service = tokio::spawn(first.run_verified(
        async {
            let _ = wait.await;
        },
        |status| {
            let _ = ready.send(status.clone());
            Ok(())
        },
    ));
    let ready = match tokio::time::timeout(Duration::from_secs(7), notification).await {
        Ok(Ok(ready)) => ready,
        Ok(Err(_)) => panic!("readiness ended: {:?}", service.await),
        Err(_) => panic!("verified readiness timed out"),
    };
    for _ in 0..2 {
        let mut reader = Client::connect(address).await;
        let (status, health) = reader.get("/api/v1/system/health", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(health, serde_json::json!({"alive":true}));
        assert_eq!(
            reader.get("/api/v1/system/status", None).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(7), service)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let next = Runtime::start_in(fixture.path(), options(Environment::Development), 0)
        .await
        .unwrap();
    assert_eq!(next.ready().instance_id, ready.instance_id);
    assert_eq!(next.ready().data_generation, ready.data_generation);
    next.serve(future::ready(())).await.unwrap();
}

#[tokio::test]
async fn duplicate_instance_and_occupied_port_fail_before_opening_another_store() {
    let fixture = tempfile::tempdir().unwrap();
    let running = Runtime::start_in(fixture.path(), options(Environment::Development), 0)
        .await
        .unwrap();
    let duplicate = Runtime::start_in(fixture.path(), options(Environment::Development), 0).await;
    assert!(matches!(
        duplicate,
        Err(RuntimeError::Path(PathError::AlreadyRunning))
    ));
    let address = running.address;
    let occupied = Runtime::start_in(
        fixture.path(),
        options(Environment::Staging),
        address.port(),
    )
    .await;
    assert!(matches!(occupied, Err(RuntimeError::PortInUse)));
    let staging_root = windows::prepare_root(fixture.path(), Environment::Staging).unwrap();
    assert!(!StoreFiles::in_root(&staging_root).database.exists());
    assert_eq!(running.address, address);
    running.serve(future::ready(())).await.unwrap();
}

#[tokio::test]
async fn redemption_is_once_and_requires_exact_host_origin_and_project_audience() {
    let fixture = tempfile::tempdir().unwrap();
    let mut seed = Runtime::start_in(fixture.path(), options(Environment::Development), 0)
        .await
        .unwrap();
    for (project_id, repository_id, name) in
        [(ALPHA, "repo-alpha", "Alpha"), (BETA, "repo-beta", "Beta")]
    {
        seed.store
            .register_project(NewProject {
                project_id,
                repository_id,
                name,
            })
            .await
            .unwrap();
    }
    seed.serve(future::ready(())).await.unwrap();

    let mut scoped = options(Environment::Development);
    scoped.project_id = Some(ALPHA.to_owned());
    let dev = serve(Runtime::start_in(fixture.path(), scoped, 0).await.unwrap()).await;
    let stage = serve(
        Runtime::start_in(fixture.path(), options(Environment::Staging), 0)
            .await
            .unwrap(),
    )
    .await;
    let prod = serve(
        Runtime::start_in(fixture.path(), options(Environment::Production), 0)
            .await
            .unwrap(),
    )
    .await;
    assert_ne!(dev.ready.instance_id, stage.ready.instance_id);
    assert_ne!(stage.ready.instance_id, prod.ready.instance_id);
    let mut client = Client::connect(dev.address).await;
    for (host, origin) in [
        (Some("wrong.invalid"), None),
        (None, Some(stage.ready.origin.as_str())),
    ] {
        let response = client
            .request(
                Method::POST,
                "/api/v1/auth/bootstrap",
                Some(serde_json::json!({"nonce":hex::encode(NONCE)})),
                None,
                host,
                origin,
            )
            .await;
        assert_eq!(response.0, StatusCode::FORBIDDEN);
    }
    let (status, exchange) = client.bootstrap().await;
    assert_eq!(status, StatusCode::OK);
    let token = exchange["data"]["token"].as_str().unwrap();
    assert_eq!(client.bootstrap().await.0, StatusCode::UNAUTHORIZED);
    let (status, project) = client.get("/api/v1/project", Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(project["project_id"], ALPHA);
    assert_eq!(project["data"]["name"], "Alpha");
    assert_eq!(project["snapshot_watermark"], "0");
    for other in [&stage, &prod] {
        let mut wrong = Client::connect(other.address).await;
        assert_eq!(
            wrong.get("/api/v1/system/status", Some(token)).await.0,
            StatusCode::UNAUTHORIZED
        );
        let (status, paired) = wrong.bootstrap().await;
        assert_eq!(status, StatusCode::OK);
        let viewer = paired["data"]["token"].as_str().unwrap();
        assert_eq!(
            wrong.get("/api/v1/project", Some(viewer)).await.0,
            StatusCode::FORBIDDEN
        );
    }
    drop(client);
    dev.stop().await;
    stage.stop().await;
    prod.stop().await;
}

#[tokio::test]
async fn a_listener_with_wrong_expected_pid_receives_no_bootstrap_bytes() {
    let socket = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let SocketAddr::V4(address) = socket.local_addr().unwrap() else {
        panic!("fixture requires IPv4");
    };
    let expected = ReadyStatus {
        origin: format!("http://{address}"),
        environment: "development",
        instance_id: String::new(),
        data_generation: String::new(),
        project_id: None,
    };
    let wrong_pid = std::process::id().wrapping_add(1).max(1);
    let (refusal, count) = tokio::join!(
        verify::authenticated_status(address, wrong_pid, &NONCE, &expected),
        async {
            let (mut connection, _) = socket.accept().await.unwrap();
            let mut buffer = [0; 64];
            tokio::time::timeout(Duration::from_secs(3), connection.read(&mut buffer))
                .await
                .unwrap()
                .unwrap()
        },
    );
    assert!(refusal.is_err());
    assert_eq!(count, 0);
}

#[tokio::test]
async fn incomplete_initialization_resumes_and_missing_ready_db_is_preserved_as_failure() {
    let fixture = tempfile::tempdir().unwrap();
    let env = Environment::Development;
    let root = windows::prepare_root(fixture.path(), env).unwrap();
    let files = StoreFiles::in_root(&root);
    let record = IdentityRecord::fresh(env).unwrap();
    record.publish(&files.config, false).unwrap();
    assert!(!files.database.exists());
    let resumed = Runtime::start_in(fixture.path(), options(env), 0)
        .await
        .unwrap();
    assert_eq!(resumed.identity.instance_id, record.instance_id);
    assert!(IdentityRecord::read(&files.config).unwrap().phase == IdentityPhase::Ready);
    resumed.serve(future::ready(())).await.unwrap();

    let env = Environment::Staging;
    let root = windows::prepare_root(fixture.path(), env).unwrap();
    let files = StoreFiles::in_root(&root);
    let mut record = IdentityRecord::fresh(env).unwrap();
    record.phase = IdentityPhase::Ready;
    record.publish(&files.config, false).unwrap();
    let before = std::fs::read(&files.config).unwrap();
    let missing = Runtime::start_in(fixture.path(), options(env), 0).await;
    assert!(matches!(missing, Err(RuntimeError::MissingDatabase)));
    assert_eq!(std::fs::read(&files.config).unwrap(), before);
    assert!(!files.database.exists());
}

#[tokio::test]
async fn incomplete_request_drain_closes_sqlite_before_the_next_launch() {
    let fixture = tempfile::tempdir().unwrap();
    let env = Environment::Development;
    let mut runtime = Runtime::start_in(fixture.path(), options(env), 0)
        .await
        .unwrap();
    runtime
        .store
        .register_project(NewProject {
            project_id: ALPHA,
            repository_id: "repo-alpha",
            name: "Alpha",
        })
        .await
        .unwrap();
    let identity = runtime.identity.instance_id.clone();
    let wal = runtime.lease._root.data.join("dashboard.sqlite-wal");
    assert!(wal.exists());

    let service = serve(runtime).await;
    let mut client = TcpStream::connect(service.address).await.unwrap();
    let header = format!(
        "POST /api/v1/auth/bootstrap HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nContent-Type: application/json\r\nContent-Length: 80\r\nExpect: 100-continue\r\n\r\n",
        service.address, service.ready.origin
    );
    client.write_all(header.as_bytes()).await.unwrap();
    let continued = b"HTTP/1.1 100 Continue\r\n\r\n";
    let mut buffer = [0; 25];
    tokio::time::timeout(Duration::from_secs(2), client.read_exact(&mut buffer))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buffer, continued);

    service.stop.send(()).unwrap();
    let drained = tokio::time::timeout(Duration::from_secs(8), service.serve)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(drained, Err(RuntimeError::DrainPending)));
    assert!(!wal.exists());
    drop(client);

    let next = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match Runtime::start_in(fixture.path(), options(env), 0).await {
                Err(RuntimeError::Path(PathError::AlreadyRunning)) => {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                outcome => break outcome,
            }
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(next.identity.instance_id, identity);
    let mut next = next;
    assert_eq!(
        next.store.observe_scope(ALPHA).await.unwrap().unwrap().name,
        "Alpha"
    );
    next.serve(future::ready(())).await.unwrap();
}

const STREAM_SESSION: &str = "30000000-0000-4000-8000-000000000011";
const STREAM_AGENT: &str = "20000000-0000-4000-8000-000000000011";
const STREAM_AGENT_SESSION: &str = "40000000-0000-4000-8000-000000000011";
const STREAM_TASK: &str = "50000000-0000-4000-8000-000000000011";
const EVENT_ONE: &str = "60000000-0000-4000-8000-000000000011";
const EVENT_TWO: &str = "60000000-0000-4000-8000-000000000012";
const FOREIGN_EVENT: &str = "60000000-0000-4000-8000-000000000013";
const LIVE_RUN: &str = "70000000-0000-4000-8000-000000000011";
const LIVE_UNKNOWN_RUN: &str = "70000000-0000-4000-8000-000000000012";

impl Client {
    async fn raw(
        &mut self,
        method: Method,
        path: &str,
        token: Option<&str>,
        additional: &[(&str, &str)],
        body: Bytes,
    ) -> hyper::Response<hyper::body::Incoming> {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, &self.authority)
            .header(header::ORIGIN, &self.origin);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        for (key, value) in additional {
            request = request.header(*key, *value);
        }
        self.send
            .send_request(request.body(Full::new(body)).unwrap())
            .await
            .unwrap()
    }
}

async fn receipt(response: hyper::Response<hyper::body::Incoming>) -> (StatusCode, Value) {
    let status = response.status();
    let response = tokio::time::timeout(Duration::from_secs(5), response.into_body().collect())
        .await
        .unwrap()
        .unwrap()
        .to_bytes();
    (status, serde_json::from_slice(&response).unwrap())
}

struct Frames {
    body: hyper::body::Incoming,
    bytes: Vec<u8>,
}

impl Frames {
    async fn next_event_id(&mut self) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                while let Some(end) = self.bytes.windows(2).position(|pair| pair == b"\n\n") {
                    let frame: Vec<u8> = self.bytes.drain(..end + 2).collect();
                    let text = std::str::from_utf8(&frame).unwrap();
                    if let Some(id) = text.lines().find_map(|line| line.strip_prefix("id:")) {
                        assert!(!text.contains(FOREIGN_EVENT));
                        return Some(id.trim().to_owned());
                    }
                }
                let frame = self.body.frame().await?.unwrap();
                if let Some(data) = frame.data_ref() {
                    self.bytes.extend_from_slice(data);
                    assert!(self.bytes.len() < 65536);
                }
            }
        })
        .await
        .unwrap()
    }
}

async fn register_event_fixture(
    store: &mut RoundStore,
    project_id: &str,
    repository_id: &str,
    name: &str,
) {
    use crate::*;
    store
        .register_project(NewProject {
            project_id,
            repository_id,
            name,
        })
        .await
        .unwrap();
    store
        .assign_project_agent(project_id, STREAM_AGENT)
        .await
        .unwrap();
    store
        .register_development_session(NewDevelopmentSession {
            project_id,
            session_id: STREAM_SESSION,
            session_number: 1,
            initiator: "owner",
        })
        .await
        .unwrap();
    store
        .register_task(NewTask {
            project_id,
            task_uuid: STREAM_TASK,
            task_id: "DDP-03",
            title: "Replay test",
            initial_status: InitialTaskStatus::Ready,
        })
        .await
        .unwrap();
    store
        .assign_development_session_task(project_id, STREAM_SESSION, STREAM_TASK)
        .await
        .unwrap();
    store
        .register_agent_session(NewAgentSession {
            project_id,
            agent_session_id: STREAM_AGENT_SESSION,
            agent_uuid: STREAM_AGENT,
            development_session_id: STREAM_SESSION,
            principal_id: "fixture-principal",
        })
        .await
        .unwrap();
    store
        .assign_agent_session_task(
            project_id,
            STREAM_AGENT_SESSION,
            STREAM_SESSION,
            STREAM_TASK,
        )
        .await
        .unwrap();
    store
        .register_event_source(NewEventSource {
            project_id,
            source_id: "fixture-source",
            principal_id: "fixture-principal",
            source_kind: EventSourceKind::Agent,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn scoped_ingest_and_sse_replay_survive_client_disconnect() {
    use crate::{AgentExecution, EventInput, EventKind, EventScope, NewAgent};

    let fixture = tempfile::tempdir().unwrap();
    let env = Environment::Development;
    let mut seeded = Runtime::start_in(fixture.path(), options(env), 0)
        .await
        .unwrap();
    seeded
        .store
        .register_agent(NewAgent {
            agent_uuid: STREAM_AGENT,
            agent_id: "A01",
            role: "fixture",
        })
        .await
        .unwrap();
    register_event_fixture(&mut seeded.store, ALPHA, "alpha", "alpha").await;
    register_event_fixture(&mut seeded.store, BETA, "beta", "beta").await;

    seeded
        .store
        .append_event(
            EventScope {
                project_id: BETA,
                source_id: "fixture-source",
                principal_id: "fixture-principal",
            },
            EventInput {
                schema_version: 1,
                event_id: FOREIGN_EVENT,
                kind: EventKind::AgentTaskStarted,
                idempotency_key: "foreign",
                development_session_id: STREAM_SESSION,
                task_uuid: Some(STREAM_TASK),
                agent: Some(AgentExecution {
                    agent_uuid: STREAM_AGENT,
                    agent_session_id: STREAM_AGENT_SESSION,
                }),
                occurred_at: "2026-11-18T03:00:00Z",
                correlation_id: None,
                source_epoch: None,
                source_sequence: None,
                expected_version: None,
                payload_json: "{}",
            },
        )
        .await
        .unwrap();
    seeded.serve(future::ready(())).await.unwrap();

    let mut scoped = options(env);
    scoped.project_id = Some(ALPHA.to_owned());
    let writer_secret = [11; 32];
    let csrf_secret = [13; 32];
    let mut runtime = Runtime::start_in(fixture.path(), scoped, 0)
        .await
        .unwrap()
        .with_adapter(AdapterOptions {
            project_id: ALPHA.into(),
            source_id: "fixture-source".into(),
            principal_id: "fixture-principal".into(),
            development_session_id: STREAM_SESSION.into(),
            agent_uuid: STREAM_AGENT.into(),
            agent_session_id: STREAM_AGENT_SESSION.into(),
            task_uuid: STREAM_TASK.into(),
            bearer: writer_secret,
            csrf: csrf_secret,
        })
        .unwrap();
    for reader in [&mut runtime.replay_reader, &mut runtime.stream_reader] {
        let read_only = reader.as_mut().expect("scoped runtime reader");
        let denied = sqlx::query("CREATE TABLE synthetic_reader_write (value INTEGER)")
            .execute(&mut read_only.connection)
            .await
            .unwrap_err();
        assert_eq!(
            denied.as_database_error().and_then(|e| e.code()).as_deref(),
            Some("8")
        );
    }

    let server = serve(runtime).await;
    let mut reader = Client::connect(server.address).await;
    let (code, bootstrap) = reader.bootstrap().await;
    assert_eq!(code, StatusCode::OK);
    let reader_token = bootstrap["data"]["token"].as_str().unwrap();
    let (status, snapshot) = receipt(
        reader
            .raw(
                Method::GET,
                "/api/v1/project/overview?snapshot=full",
                Some(reader_token),
                &[],
                Bytes::new(),
            )
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snapshot["data"]["watermark"], "1");
    let generation = snapshot["data_generation"].as_str().unwrap();
    let binding = snapshot["data"]["scope_binding"].as_str().unwrap();

    let mut writer = Client::connect(server.address).await;
    let writer_token = hex::encode(writer_secret);
    let csrf = hex::encode(csrf_secret);
    let path = format!("/api/v1/sessions/{STREAM_SESSION}/events");
    let headers = [
        ("Content-Type", "application/json"),
        ("Idempotency-Key", "round-start"),
        ("X-VSS-CSRF-Token", csrf.as_str()),
    ];
    let data = Bytes::from(
        serde_json::json!({
            "event_id":EVENT_ONE,"schema_version":1,"kind":"task.started",
            "occurred_at":"2026-11-18T03:00:01Z","task_uuid":STREAM_TASK,"expected_version":0,
            "payload":{"name":"a fixture"}
        })
        .to_string(),
    );

    let rejected = writer
        .raw(
            Method::POST,
            &path,
            Some(reader_token),
            &headers,
            data.clone(),
        )
        .await;
    assert!(matches!(
        receipt(rejected).await.0,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    let rejected = writer
        .raw(
            Method::POST,
            &path,
            Some(&writer_token),
            &headers[..2],
            data.clone(),
        )
        .await;
    assert_eq!(receipt(rejected).await.0, StatusCode::FORBIDDEN);
    let (status, committed) = receipt(
        writer
            .raw(
                Method::POST,
                &path,
                Some(&writer_token),
                &headers,
                data.clone(),
            )
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(committed["data"]["sequence_number"], "2");
    let (status, same) = receipt(
        writer
            .raw(Method::POST, &path, Some(&writer_token), &headers, data)
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same["data"]["sequence_number"], "2");
    assert_eq!(same["data"]["replayed"], true);

    let bound = [
        ("X-VSS-Data-Generation", generation),
        ("X-VSS-Scope-Binding", binding),
    ];
    let stale = [
        (
            "X-VSS-Data-Generation",
            "70000000-0000-4000-8000-000000000000",
        ),
        bound[1],
    ];
    for (url, headers, expected) in [
        (
            "/api/v1/events/stream?after=1",
            stale.as_slice(),
            StatusCode::GONE,
        ),
        (
            "/api/v1/events/stream?after=999",
            bound.as_slice(),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(
            receipt(
                reader
                    .raw(Method::GET, url, Some(reader_token), headers, Bytes::new())
                    .await
            )
            .await
            .0,
            expected
        );
    }

    let conflicting = [bound[0], bound[1], ("Last-Event-ID", "1")];
    assert_eq!(
        receipt(
            reader
                .raw(
                    Method::GET,
                    "/api/v1/events/stream?after=1",
                    Some(reader_token),
                    &conflicting,
                    Bytes::new()
                )
                .await
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let wrong_binding = [bound[0], ("X-VSS-Scope-Binding", "invalid")];
    assert_eq!(
        receipt(
            reader
                .raw(
                    Method::GET,
                    "/api/v1/events/stream?after=1",
                    Some(reader_token),
                    &wrong_binding,
                    Bytes::new()
                )
                .await
        )
        .await
        .0,
        StatusCode::GONE
    );

    let mut stream_client = Client::connect(server.address).await;
    let response = stream_client
        .raw(
            Method::GET,
            "/api/v1/events/stream?after=1",
            Some(reader_token),
            &bound,
            Bytes::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut frames = Frames {
        body: response.into_body(),
        bytes: Vec::new(),
    };
    assert_eq!(frames.next_event_id().await.as_deref(), Some("2"));
    drop(frames);
    drop(stream_client);

    let mut reconnected = Client::connect(server.address).await;
    let again = [bound[0], bound[1], ("Last-Event-ID", "1")];
    let response = reconnected
        .raw(
            Method::GET,
            "/api/v1/events/stream",
            Some(reader_token),
            &again,
            Bytes::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut frames = Frames {
        body: response.into_body(),
        bytes: Vec::new(),
    };
    assert_eq!(frames.next_event_id().await.as_deref(), Some("2"));

    let data = Bytes::from(
        serde_json::json!({
            "event_id":EVENT_TWO,"schema_version":1,"kind":"agent.task_started",
            "occurred_at":"2026-11-18T03:00:02Z","task_uuid":STREAM_TASK,"payload":{}
        })
        .to_string(),
    );
    let headers = [
        headers[0],
        ("Idempotency-Key", "agent-observation"),
        headers[2],
    ];
    assert_eq!(
        receipt(
            writer
                .raw(Method::POST, &path, Some(&writer_token), &headers, data)
                .await
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(frames.next_event_id().await.as_deref(), Some("3"));
    let (code, latest) = receipt(
        reader
            .raw(
                Method::GET,
                "/api/v1/project/overview?snapshot=full",
                Some(reader_token),
                &[],
                Bytes::new(),
            )
            .await,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(latest["data"]["watermark"], "3");
    assert_eq!(latest["data"]["tasks"][0]["status"], "in_progress");
    assert_eq!(latest["data"]["tasks"][0]["row_version"], "1");
    drop(reader);
    drop(writer);
    // The service's closing signal drains the still-connected SSE client.
    server.stop().await;
    drop(frames);
    drop(reconnected);
}

/// Run explicitly with VSS_DASHBOARD_FIXTURE_DIST set to a built Vite dist and
/// standard input redirected by the local acceptance controller.
#[tokio::test]
#[ignore = "interactive synthetic browser acceptance fixture"]
async fn browser_fixture() {
    use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

    let empty = std::env::var_os("VSS_DASHBOARD_FIXTURE_EMPTY").is_some_and(|value| value == "1");
    let live_github = !empty
        && std::env::var_os("VSS_DASHBOARD_FIXTURE_GITHUB").is_some_and(|value| value == "1");
    let live_reports = !empty
        && std::env::var_os("VSS_DASHBOARD_FIXTURE_REPORTS").is_some_and(|value| value == "1");
    let live_git = std::env::var_os("VSS_DASHBOARD_FIXTURE_GIT")
        .filter(|_| !empty)
        .map(PathBuf::from);
    let dist = PathBuf::from(
        std::env::var_os("VSS_DASHBOARD_FIXTURE_DIST").expect("set the fixture dist path"),
    );
    let shared_root = browser_fixture_restart_root();
    let reopen = std::env::var_os("VSS_DASHBOARD_FIXTURE_REOPEN").is_some_and(|value| value == "1");
    assert!(
        !reopen || shared_root.is_some(),
        "reopen requires a synthetic root"
    );
    let port = std::env::var("VSS_DASHBOARD_FIXTURE_PORT")
        .unwrap_or_else(|_| "0".to_owned())
        .parse::<u16>()
        .expect("fixture port must be a u16");
    let prepare_release =
        std::env::var_os("VSS_DASHBOARD_FIXTURE_PREPARE_RELEASE").is_some_and(|value| value == "1");
    if prepare_release {
        assert!(
            !reopen
                && shared_root.is_some()
                && live_reports
                && !live_github
                && live_git.is_none()
                && port == port_for_environment(Environment::Development),
            "Release preparation requires a fresh isolated report fixture on the Development origin"
        );
    } else {
        assert_eq!(
            reopen,
            port != 0,
            "a reopened fixture uses the original port"
        );
    }
    let local_root = shared_root.is_none().then(|| tempfile::tempdir().unwrap());
    let base = shared_root
        .as_deref()
        .unwrap_or_else(|| local_root.as_ref().unwrap().path());
    let marker = base.join(".vss-browser-fixture");
    let env = Environment::Development;
    let live_binding = LocalBinding {
        project_id: ALPHA.into(),
        source_id: "synthetic-live-source".into(),
        principal_id: "synthetic-live-principal".into(),
        development_session_id: STREAM_SESSION.into(),
        task_uuid: STREAM_TASK.into(),
        worktree_id: "synthetic-live-worktree".into(),
    };

    if let Some(root) = &shared_root {
        assert!(live_reports && !live_github && live_git.is_none());
        if reopen {
            assert_eq!(std::fs::read(&marker).unwrap(), b"round-browser-fixture-v1");
        } else {
            assert!(std::fs::read_dir(root).unwrap().next().is_none());
        }
    }
    if !reopen {
        seed_browser_fixture(
            base,
            &live_binding,
            live_git.is_some(),
            live_github,
            live_reports,
        )
        .await;
        if shared_root.is_some() {
            std::fs::write(&marker, b"round-browser-fixture-v1").unwrap();
        }
    }
    let live_paths = if let Some(git_exe) = &live_git {
        let paths = init_fixture_git(base, "synthetic-live-locator", git_exe);
        collect_local_in(
            base,
            env,
            &live_binding,
            LocalAction::Register {
                paths: paths.clone(),
            },
        )
        .await
        .unwrap();
        Some(paths)
    } else {
        None
    };
    let report_fixture = (live_reports && !reopen).then(|| {
        let git_exe = live_git.unwrap_or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH").expect("fixture requires PATH"))
                .map(|dir| dir.join("git.exe"))
                .find(|path| path.is_file())
                .expect("report fixture requires local git.exe")
        });
        ReportFixture::new(base, &git_exe)
    });

    let mut scoped = options(env);
    scoped.project_id = Some(if empty { EMPTY } else { ALPHA }.into());
    getrandom::fill(&mut scoped.bootstrap).unwrap();
    let mut bearer = [0; 32];
    let mut csrf = [0; 32];
    getrandom::fill(&mut bearer).unwrap();
    getrandom::fill(&mut csrf).unwrap();
    let runtime = Runtime::start_in(base, scoped, port)
        .await
        .unwrap()
        .with_browser(&dist)
        .unwrap();
    let database = StoreFiles::in_root(&runtime.lease._root).database;
    let identity = runtime.identity.clone();
    let runtime = if empty || reopen {
        runtime
    } else {
        runtime
            .with_adapter(AdapterOptions {
                project_id: ALPHA.into(),
                source_id: "fixture-source".into(),
                principal_id: "fixture-principal".into(),
                development_session_id: STREAM_SESSION.into(),
                agent_uuid: STREAM_AGENT.into(),
                agent_session_id: STREAM_AGENT_SESSION.into(),
                task_uuid: STREAM_TASK.into(),
                bearer,
                csrf,
            })
            .unwrap()
    };
    let runtime = match &report_fixture {
        Some(report) => runtime
            .with_report_writer(ReportWriterOptions {
                binding: report_fixture_binding(ALPHA),
                bearer: report.bearer,
                csrf: report.csrf,
            })
            .unwrap(),
        None => runtime,
    };
    let address = runtime.address;
    let approve = runtime.browser_approver();
    enum FixtureCommand {
        Event { observation: bool },
        Import { known_coverage: bool },
        SyncGitHub { pull_number: u64 },
        Report(ReportFixtureCommand),
    }
    let (events, mut incoming) = tokio::sync::mpsc::channel(1);
    runtime
        .run_verified(
            async {
                while let Some(command) = incoming.recv().await {
                    if let FixtureCommand::Report(command) = command {
                        if let Some(report) = &report_fixture {
                            report.run(command, address, base, &database, &identity).await;
                            println!("VSS_FIXTURE_REPORT_ACCEPTED");
                        } else {
                            println!("VSS_FIXTURE_REPORT_REJECTED");
                        }
                        continue;
                    }
                    if let FixtureCommand::SyncGitHub { pull_number } = command {
                        if live_github {
                            let binding = github_fixture_binding(ALPHA, pull_number);
                            sync_github_fixture(&database, &identity, &binding, GITHUB_HEAD).await;
                            println!("VSS_FIXTURE_GITHUB_ACCEPTED");
                        } else {
                            println!("VSS_FIXTURE_GITHUB_REJECTED");
                        }
                        continue;
                    }
                    if let FixtureCommand::Import { known_coverage } = command {
                        if let Some(paths) = &live_paths {
                            let (run_id, event_kind) = if known_coverage {
                                (LIVE_RUN, "test.succeeded")
                            } else {
                                (LIVE_UNKNOWN_RUN, "project.updated")
                            };
                            import_live_receipt(base, env, &live_binding, paths, run_id, known_coverage).await;
                            let mut reader = SqliteConnection::connect_with(
                                &SqliteConnectOptions::new().filename(&database).read_only(true),
                            ).await.unwrap();
                            let kinds: Vec<String> = sqlx::query_scalar(
                                "SELECT event_type FROM development_events WHERE project_id = ? AND event_id = ?",
                            ).bind(ALPHA).bind(run_id).fetch_all(&mut reader).await.unwrap();
                            reader.close().await.unwrap();
                            assert_eq!(kinds, [event_kind]);
                            println!("VSS_FIXTURE_IMPORT_ACCEPTED");
                        } else {
                            println!("VSS_FIXTURE_IMPORT_REJECTED");
                        }
                        continue;
                    }
                    let FixtureCommand::Event { observation } = command else {
                        unreachable!("other fixture commands already handled");
                    };
                    if empty || reopen {
                        println!("VSS_FIXTURE_EVENT_REJECTED");
                    } else {
                        tokio::time::timeout(
                            Duration::from_secs(5),
                            publish_fixture_event(
                                address,
                                &hex::encode(bearer),
                                &hex::encode(csrf),
                                observation,
                            ),
                        )
                        .await
                        .expect("synthetic event timed out");
                        println!("VSS_FIXTURE_EVENT_ACCEPTED");
                    }
                }
            },
            |ready| {
                println!("\nVSS_FIXTURE_READY {}", serde_json::to_string(ready)?);
                io::stdout().flush()?;
                std::thread::Builder::new()
                    .name("dashboard-fixture-control".into())
                    .spawn(move || {
                        let mut input = io::stdin().lock();
                        while let Ok(Some(frame)) = control::read_control_frame(&mut input) {
                            let command = match frame.as_slice() {
                                b"event" => Some(FixtureCommand::Event { observation: false }),
                                b"observe-task" => Some(FixtureCommand::Event { observation: true }),
                                b"import" => Some(FixtureCommand::Import { known_coverage: true }),
                                b"import-unknown" => Some(FixtureCommand::Import { known_coverage: false }),
                                b"github-success" => Some(FixtureCommand::SyncGitHub { pull_number: GITHUB_SUCCESS }),
                                b"github-limit" => Some(FixtureCommand::SyncGitHub { pull_number: GITHUB_LIMITED }),
                                b"report-create" => Some(FixtureCommand::Report(ReportFixtureCommand::Create)),
                                b"report-seal" => Some(FixtureCommand::Report(ReportFixtureCommand::Seal)),
                                b"report-revise" => Some(FixtureCommand::Report(ReportFixtureCommand::Revise)),
                                b"report-new" => Some(FixtureCommand::Report(ReportFixtureCommand::New)),
                                _ => None,
                            };
                            if let Some(command) = command {
                                if events.blocking_send(command).is_err() {
                                    break;
                                }
                                continue;
                            }
                            match control::parse_control_command(&frame) {
                                ControlCommand::Stop => break,
                                ControlCommand::Pair(code) if approve(&code) => {
                                    println!("VSS_PAIR_ACCEPTED")
                                }
                                _ => println!("VSS_PAIR_REJECTED"),
                            }
                        }
                    })?;
                Ok(())
            },
        )
        .await
        .unwrap();
}

const EMPTY: &str = "10000000-0000-4000-8000-000000000003";

fn browser_fixture_restart_root() -> Option<PathBuf> {
    let root = std::env::var_os("VSS_DASHBOARD_FIXTURE_ROOT").filter(|value| !value.is_empty())?;
    let root = std::fs::canonicalize(root).unwrap();
    let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    assert!(
        root.is_dir()
            && root.parent() == Some(temp.as_path())
            && root
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("vss-round-restart-")),
        "restart fixture needs its own temporary directory"
    );
    Some(root)
}

async fn seed_browser_fixture(
    base: &Path,
    live_binding: &LocalBinding,
    live_git: bool,
    live_github: bool,
    live_reports: bool,
) {
    use crate::{AgentExecution, EventInput, EventKind, EventScope, NewAgent};
    use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

    let env = Environment::Development;
    let mut seed = Runtime::start_in(base, options(env), 0).await.unwrap();
    seed.store
        .register_agent(NewAgent {
            agent_uuid: STREAM_AGENT,
            agent_id: "A01",
            role: "fixture",
        })
        .await
        .unwrap();
    seed.store
        .register_project(NewProject {
            project_id: EMPTY,
            repository_id: "empty",
            name: "Synthetic Empty",
        })
        .await
        .unwrap();
    register_event_fixture(&mut seed.store, ALPHA, "alpha", "Synthetic Alpha").await;
    register_event_fixture(&mut seed.store, BETA, "beta", "Synthetic Beta").await;
    if live_git {
        seed.store
            .register_event_source(crate::NewEventSource {
                project_id: ALPHA,
                source_id: &live_binding.source_id,
                principal_id: &live_binding.principal_id,
                source_kind: crate::EventSourceKind::Operator,
            })
            .await
            .unwrap();
    }
    if live_github {
        register_github_fixture(&mut seed.store).await;
    } else if live_reports {
        register_fixture_github_source(&mut seed.store, ALPHA).await;
    }
    if live_reports {
        register_report_fixture(&mut seed.store).await;
    }
    for (project, event) in [
        (ALPHA, "60000000-0000-4000-8000-000000000010"),
        (BETA, FOREIGN_EVENT),
    ] {
        seed.store
            .append_event(
                EventScope {
                    project_id: project,
                    source_id: "fixture-source",
                    principal_id: "fixture-principal",
                },
                EventInput {
                    schema_version: 1,
                    event_id: event,
                    kind: EventKind::AgentStarted,
                    idempotency_key: "fixture-seed",
                    development_session_id: STREAM_SESSION,
                    task_uuid: None,
                    agent: Some(AgentExecution {
                        agent_uuid: STREAM_AGENT,
                        agent_session_id: STREAM_AGENT_SESSION,
                    }),
                    occurred_at: "2026-11-18T03:00:00Z",
                    correlation_id: None,
                    source_epoch: None,
                    source_sequence: None,
                    expected_version: None,
                    payload_json: "{}",
                },
            )
            .await
            .unwrap();
    }
    let database = StoreFiles::in_root(&seed.lease._root).database;
    seed.serve(future::ready(())).await.unwrap();
    // Fixed rows exercise the real evidence read model and its public-field boundary.
    let mut connection = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&database)
            .foreign_keys(true),
    )
    .await
    .unwrap();
    for (project, evidence) in [
        (ALPHA, "synthetic-alpha-evidence"),
        (BETA, "synthetic-beta-evidence"),
    ] {
        sqlx::query(
            r#"INSERT INTO evidence (
                project_id, evidence_id, kind, source_id, principal_id,
                trust_level, content_hash, controlled_locator, captured_at,
                command_arguments_json, exit_code
             ) VALUES (?, ?, 'test', 'fixture-source', 'fixture-principal',
                'observed', zeroblob(32), 'synthetic-private-locator',
                '2026-11-18T03:00:00Z', '["synthetic-private-argument"]', 0)"#,
        )
        .bind(project)
        .bind(evidence)
        .execute(&mut connection)
        .await
        .unwrap();
    }
    connection.close().await.unwrap();
}

const REPORT_SESSION: &str = "30000000-0000-4000-8000-000000000071";
const REPORT_NEXT: &str = "30000000-0000-4000-8000-000000000072";
const REPORT_FOREIGN: &str = "30000000-0000-4000-8000-000000000073";
const REPORT_TASK: &str = "50000000-0000-4000-8000-000000000071";
const REPORT_AGENT: &str = "20000000-0000-4000-8000-000000000071";
const REPORT_AGENT_SESSION: &str = "40000000-0000-4000-8000-000000000071";
const REPORT_FOREIGN_TASK: &str = "50000000-0000-4000-8000-000000000073";
const REPORT_FIRST_RUN: &str = "70000000-0000-4000-8000-000000000071";
const REPORT_LATE_RUN: &str = "70000000-0000-4000-8000-000000000072";
const REPORT_SNAPSHOT: &str = "70000000-0000-4000-8000-000000000073";
const REPORT_SUMMARY: &str = "Synthetic delivery at initial review";
const REPORT_REVISED_SUMMARY: &str = "Synthetic delivery with late verification metadata";

fn report_fixture_binding(project_id: &str) -> crate::reports::Binding {
    crate::reports::Binding {
        project_id: project_id.into(),
        source_id: "synthetic-report-source".into(),
        principal_id: "synthetic-report-operator".into(),
        task_uuids: vec![if project_id == ALPHA {
            REPORT_TASK.into()
        } else {
            REPORT_FOREIGN_TASK.into()
        }],
    }
}

async fn register_report_fixture(store: &mut RoundStore) {
    use crate::{EventSourceKind, InitialTaskStatus, NewEventSource, NewTask, reports};

    for (project_id, task_uuid, title) in [
        (ALPHA, REPORT_TASK, "Round report acceptance"),
        (BETA, REPORT_FOREIGN_TASK, "Synthetic foreign-only task"),
    ] {
        let binding = report_fixture_binding(project_id);
        store
            .register_task(NewTask {
                project_id,
                task_uuid,
                task_id: "DDP-07",
                title,
                initial_status: InitialTaskStatus::Ready,
            })
            .await
            .unwrap();
        store
            .register_event_source(NewEventSource {
                project_id,
                source_id: &binding.source_id,
                principal_id: &binding.principal_id,
                source_kind: EventSourceKind::Operator,
            })
            .await
            .unwrap();
    }

    let foreign = report_fixture_binding(BETA);
    reports::create(
        store,
        &foreign,
        "fixture-foreign-create",
        &reports::Create {
            session_id: REPORT_FOREIGN.into(),
            task_uuids: vec![REPORT_FOREIGN_TASK.into()],
            goal: "Synthetic foreign-only goal".into(),
        },
    )
    .await
    .unwrap();
    reports::finalize(
        store,
        &foreign,
        REPORT_FOREIGN,
        "fixture-foreign-finalize",
        &reports::Finalize {
            expected_session_version: 0,
            summary: "Synthetic foreign-only report".into(),
            evidence_ids: Vec::new(),
            revise: false,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn native_report_read_uses_current_operator_scope_and_sealed_revision() {
    use crate::{EventSourceKind, NewEventSource, reports::ReportError};
    use serde_json::json;

    async fn counts(store: &mut RoundStore) -> (i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM development_events),
                    (SELECT COUNT(*) FROM development_reports)",
        )
        .fetch_one(&mut store.connection)
        .await
        .unwrap()
    }

    let temp = tempfile::tempdir().unwrap();
    let env = Environment::Staging;
    let root = windows::prepare_root(temp.path(), env).unwrap();
    let files = StoreFiles::in_root(&root);
    let state = files.inspect(&root).unwrap();
    let (_, mut store) = open_bound_store(&root, &files, state, env).await.unwrap();
    for id in [ALPHA, BETA] {
        store
            .register_project(NewProject {
                project_id: id,
                repository_id: id,
                name: "Synthetic project",
            })
            .await
            .unwrap();
    }
    register_report_fixture(&mut store).await;
    let binding = report_fixture_binding(ALPHA);
    let different_source = crate::reports::Binding {
        source_id: "another-operator-source".into(),
        ..binding.clone()
    };
    store
        .register_event_source(NewEventSource {
            project_id: ALPHA,
            source_id: &different_source.source_id,
            principal_id: &different_source.principal_id,
            source_kind: EventSourceKind::Operator,
        })
        .await
        .unwrap();
    store.close().await.unwrap();

    let invoke = |b: &crate::reports::Binding, action: Value| {
        let request = serde_json::from_value(json!({"binding": b, "action": action})).unwrap();
        round::report_round_in(temp.path(), env, request)
    };

    invoke(
        &binding,
        json!({
            "operation": "create", "key": "start-native-reader",
            "request": {
                "session_id": REPORT_SESSION, "task_uuids": [REPORT_TASK],
                "goal": "Synthetic native report readback"
            }
        }),
    )
    .await
    .unwrap();

    let seal = |key: &str, version: u32, summary: &str, revise: bool| {
        invoke(
            &binding,
            json!({
                "operation": "finalize", "key": key, "session_id": REPORT_SESSION,
                "request": {
                    "expected_session_version": version, "summary": summary,
                    "evidence_ids": [], "revise": revise
                }
            }),
        )
    };
    let first = seal("seal-native-reader", 0, REPORT_SUMMARY, false)
        .await
        .unwrap();
    let latest = seal("revise-native-reader", 1, REPORT_REVISED_SUMMARY, true)
        .await
        .unwrap();

    let (_, mut store) = open_collection_store(temp.path(), env).await.unwrap();
    let before_reads = counts(&mut store).await;
    store.close().await.unwrap();

    let read = || json!({"operation": "read", "session_id": REPORT_SESSION});
    let previous = invoke(
        &binding,
        json!({"operation": "read", "session_id": REPORT_SESSION, "revision": 1}),
    )
    .await
    .unwrap();
    assert_eq!(previous["revision"], 1);
    assert_eq!(previous["report_id"], first["report_id"]);
    assert_eq!(previous["content_hash"], first["content_hash"]);
    let sections = previous["sections"].as_array().unwrap();
    assert_eq!(
        sections
            .iter()
            .map(|section| section["code"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["A", "B", "C", "D", "E", "F", "G"]
    );

    let current = invoke(&binding, read()).await.unwrap();
    assert_eq!(current["revision"], 2);
    assert_eq!(current["report_id"], latest["report_id"]);
    assert_eq!(current["content_hash"], latest["content_hash"]);
    assert_ne!(current["content_hash"], previous["content_hash"]);

    let outside_tasks = crate::reports::Binding {
        task_uuids: vec![REPORT_FOREIGN_TASK.into()],
        ..binding.clone()
    };
    let wrong_principal = crate::reports::Binding {
        principal_id: "another-principal".into(),
        ..binding.clone()
    };
    for (b, session_id) in [
        (&different_source, REPORT_SESSION),
        (&outside_tasks, REPORT_SESSION),
        (&wrong_principal, REPORT_SESSION),
        (&binding, REPORT_FOREIGN),
    ] {
        let denied = invoke(b, json!({"operation": "read", "session_id": session_id}))
            .await
            .unwrap_err();
        assert_eq!(denied.downcast_ref(), Some(&ReportError::Forbidden));
    }
    for (revision, error) in [(0, ReportError::Invalid), (3, ReportError::NotFound)] {
        let result = invoke(
            &binding,
            json!({"operation": "read", "session_id": REPORT_SESSION, "revision": revision}),
        )
        .await
        .unwrap_err();
        assert_eq!(result.downcast_ref(), Some(&error));
    }

    let (_, mut store) = open_collection_store(temp.path(), env).await.unwrap();
    assert_eq!(counts(&mut store).await, before_reads);
    store
        .revoke_event_source(ALPHA, &binding.source_id)
        .await
        .unwrap();
    store.close().await.unwrap();

    let revoked = invoke(&binding, read()).await.unwrap_err();
    assert_eq!(revoked.downcast_ref(), Some(&ReportError::Forbidden));
}

#[derive(Clone, Copy)]
enum ReportFixtureCommand {
    Create,
    Seal,
    Revise,
    New,
}

struct ReportFixture {
    paths: crate::collectors::local::LocalPaths,
    bearer: [u8; 32],
    csrf: [u8; 32],
}

impl ReportFixture {
    fn new(base: &Path, git_exe: &Path) -> Self {
        let mut bearer = [0; 32];
        let mut csrf = [0; 32];
        getrandom::fill(&mut bearer).unwrap();
        getrandom::fill(&mut csrf).unwrap();
        Self {
            paths: init_fixture_git(base, "synthetic-report-locator", git_exe),
            bearer,
            csrf,
        }
    }

    async fn run(
        &self,
        command: ReportFixtureCommand,
        address: SocketAddrV4,
        base: &Path,
        database: &Path,
        identity: &StoreIdentity,
    ) {
        use serde_json::json;

        let mut client = Client::connect(address).await;
        match command {
            ReportFixtureCommand::Create | ReportFixtureCommand::New => {
                let (session_id, key) = if matches!(command, ReportFixtureCommand::New) {
                    (REPORT_NEXT, "fixture-create-next")
                } else {
                    (REPORT_SESSION, "fixture-create")
                };
                let path = "/api/v1/sessions";
                let mut input = json!({
                    "session_id": session_id,
                    "task_uuids": [REPORT_TASK],
                    "goal": "Check round report history with synthetic evidence"
                });
                let (status, first) = self.write(&mut client, path, key, &input).await;
                assert_eq!(status, StatusCode::CREATED);
                let first = &first["data"]["result"];
                assert_eq!(first["session_id"], session_id);
                assert_eq!(first["session_version"], 0);
                assert_eq!(first["replayed"], false);
                if session_id == REPORT_SESSION {
                    self.check_replay(&mut client, path, key, &input, first)
                        .await;
                    input["goal"] = json!("Synthetic changed request");
                    let (status, _) = self.write(&mut client, path, key, &input).await;
                    assert_eq!(status, StatusCode::CONFLICT);

                    let mut writer = RoundStore::open(database, identity).await.unwrap();
                    writer
                        .register_agent(crate::NewAgent {
                            agent_uuid: REPORT_AGENT,
                            agent_id: "G03",
                            role: "Synthetic backend reviewer",
                        })
                        .await
                        .unwrap();
                    writer
                        .assign_project_agent(ALPHA, REPORT_AGENT)
                        .await
                        .unwrap();
                    writer
                        .register_agent_session(crate::NewAgentSession {
                            project_id: ALPHA,
                            agent_session_id: REPORT_AGENT_SESSION,
                            agent_uuid: REPORT_AGENT,
                            development_session_id: REPORT_SESSION,
                            principal_id: "synthetic-agent-principal",
                        })
                        .await
                        .unwrap();
                    writer
                        .assign_agent_session_task(
                            ALPHA,
                            REPORT_AGENT_SESSION,
                            REPORT_SESSION,
                            REPORT_TASK,
                        )
                        .await
                        .unwrap();
                    writer.close().await.unwrap();
                }
            }
            ReportFixtureCommand::Seal | ReportFixtureCommand::Revise => {
                let revise = matches!(command, ReportFixtureCommand::Revise);
                let run_id = if revise {
                    REPORT_LATE_RUN
                } else {
                    REPORT_FIRST_RUN
                };
                let report = report_fixture_binding(ALPHA);
                let binding = LocalBinding {
                    project_id: report.project_id,
                    source_id: report.source_id,
                    principal_id: report.principal_id,
                    development_session_id: REPORT_SESSION.into(),
                    task_uuid: REPORT_TASK.into(),
                    worktree_id: "synthetic-report-worktree".into(),
                };
                let env = Environment::Development;
                if !revise {
                    collect_local_in(
                        base,
                        env,
                        &binding,
                        LocalAction::Register {
                            paths: self.paths.clone(),
                        },
                    )
                    .await
                    .unwrap();
                    std::fs::write(
                        self.paths.worktree.join("round-report-notes.txt"),
                        b"fixture notes\n",
                    )
                    .unwrap();
                    collect_local_in(
                        base,
                        env,
                        &binding,
                        LocalAction::Scan {
                            snapshot_id: REPORT_SNAPSHOT.into(),
                        },
                    )
                    .await
                    .unwrap();
                    let mut github_binding = github_fixture_binding(ALPHA, GITHUB_SUCCESS);
                    github_binding.development_session_id = REPORT_SESSION.into();
                    github_binding.task_uuid = REPORT_TASK.into();
                    let mut writer = RoundStore::open(database, identity).await.unwrap();
                    register_fixture_github_target(
                        &mut writer,
                        &github_binding,
                        GITHUB_REPO,
                        GITHUB_REPO_ID,
                    )
                    .await;
                    writer.close().await.unwrap();
                    let head = fixture_git(&self.paths, &["rev-parse", "HEAD"]);
                    let head = std::str::from_utf8(&head).unwrap().trim();
                    sync_github_fixture(database, identity, &github_binding, head).await;
                }
                import_live_receipt(base, env, &binding, &self.paths, run_id, !revise).await;
                let path = format!("/api/v1/sessions/{REPORT_SESSION}/finalize");
                let key = if revise {
                    "fixture-report-v2"
                } else {
                    "fixture-report-v1"
                };
                let mut input = json!({
                    "expected_session_version": u32::from(revise),
                    "summary": if revise { REPORT_REVISED_SUMMARY } else { REPORT_SUMMARY },
                    "evidence_ids": [run_id],
                    "revise": revise,
                });
                let (status, first) = self.write(&mut client, &path, key, &input).await;
                assert_eq!(status, StatusCode::OK);
                let first = &first["data"]["result"];
                assert_eq!(first["revision"], 1 + u32::from(revise));
                assert_eq!(first["session_version"], first["revision"]);
                assert_eq!(first["replayed"], false);
                self.check_replay(&mut client, &path, key, &input, first)
                    .await;
                input["summary"] = json!("Synthetic conflicting summary");
                let (status, _) = self.write(&mut client, &path, key, &input).await;
                assert_eq!(status, StatusCode::CONFLICT);
            }
        }
    }

    async fn write(
        &self,
        client: &mut Client,
        path: &str,
        key: &str,
        input: &Value,
    ) -> (StatusCode, Value) {
        let response = client
            .raw(
                Method::POST,
                path,
                Some(&hex::encode(self.bearer)),
                &[
                    ("Content-Type", "application/json"),
                    ("Idempotency-Key", key),
                    ("X-CSRF-Token", &hex::encode(self.csrf)),
                ],
                Bytes::from(serde_json::to_vec(input).unwrap()),
            )
            .await;
        receipt(response).await
    }

    async fn check_replay(
        &self,
        client: &mut Client,
        path: &str,
        key: &str,
        input: &Value,
        first: &Value,
    ) {
        let (status, response) = self.write(client, path, key, input).await;
        assert_eq!(status, StatusCode::OK);
        let mut expected = first.clone();
        expected["replayed"] = true.into();
        assert_eq!(response["data"]["result"], expected);
    }
}

const GITHUB_SUCCESS: u64 = 41;
const GITHUB_LIMITED: u64 = 42;
const GITHUB_FOREIGN: u64 = 99;
const GITHUB_REPO: &str = "fixture-owner/synthetic-alpha";
const GITHUB_REPO_ID: u64 = 4101;
const GITHUB_HEAD: &str = "abcdef0123456789abcdef0123456789abcdef01";
const GITHUB_CHECK: &str = "synthetic-required-check";

fn github_fixture_binding(
    project_id: &str,
    pull_number: u64,
) -> crate::collectors::github::Binding {
    crate::collectors::github::Binding {
        project_id: project_id.into(),
        source_id: "synthetic-github-private-source".into(),
        principal_id: "synthetic-github-private-principal".into(),
        development_session_id: STREAM_SESSION.into(),
        task_uuid: STREAM_TASK.into(),
        pull_number,
    }
}

async fn register_github_fixture(store: &mut RoundStore) {
    for project_id in [ALPHA, BETA] {
        register_fixture_github_source(store, project_id).await;
    }
    for (project_id, repository, repository_id, pull_number) in [
        (ALPHA, GITHUB_REPO, GITHUB_REPO_ID, GITHUB_SUCCESS),
        (ALPHA, GITHUB_REPO, GITHUB_REPO_ID, GITHUB_LIMITED),
        (
            BETA,
            "fixture-owner/synthetic-beta-github",
            9901,
            GITHUB_FOREIGN,
        ),
    ] {
        register_fixture_github_target(
            store,
            &github_fixture_binding(project_id, pull_number),
            repository,
            repository_id,
        )
        .await;
    }
}

async fn register_fixture_github_source(store: &mut RoundStore, project_id: &str) {
    let binding = github_fixture_binding(project_id, GITHUB_SUCCESS);
    store
        .register_event_source(crate::NewEventSource {
            project_id,
            source_id: &binding.source_id,
            principal_id: &binding.principal_id,
            source_kind: crate::EventSourceKind::Operator,
        })
        .await
        .unwrap();
}

async fn register_fixture_github_target(
    store: &mut RoundStore,
    binding: &crate::collectors::github::Binding,
    repository: &str,
    repository_id: u64,
) {
    use crate::collectors::github::{self, Target};
    github::register(
        store,
        binding,
        &Target {
            repository: repository.into(),
            repository_id,
            base_branch: "main".into(),
            interval_seconds: 60,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires a same-repository Actions job with a read-only GitHub token"]
async fn github_private_read_smoke() {
    use crate::NewAgent;
    use crate::collectors::github::{self, CiState, GitHubHttps, Target};

    let repository = std::env::var("GITHUB_REPOSITORY").expect("set the Actions repository");
    let repository_id = std::env::var("GITHUB_REPOSITORY_ID")
        .expect("set the Actions repository ID")
        .parse()
        .unwrap();
    let number = std::env::var("VSS_CI_PULL_NUMBER")
        .expect("set the current pull request number")
        .parse()
        .unwrap();
    let expected_head =
        std::env::var("VSS_CI_PULL_HEAD").expect("set the current pull request head");
    let transport = GitHubHttps::new(Some(
        std::env::var("VSS_CI_GITHUB_TOKEN").expect("inject a job-scoped read token"),
    ))
    .unwrap();

    let temp = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::start_in(temp.path(), options(Environment::Development), 0)
        .await
        .unwrap();
    runtime
        .store
        .register_agent(NewAgent {
            agent_uuid: STREAM_AGENT,
            agent_id: "A01",
            role: "fixture",
        })
        .await
        .unwrap();
    register_event_fixture(&mut runtime.store, ALPHA, "alpha", "Synthetic Alpha").await;
    register_fixture_github_source(&mut runtime.store, ALPHA).await;
    let binding = github_fixture_binding(ALPHA, number);
    github::register(
        &mut runtime.store,
        &binding,
        &Target {
            repository,
            repository_id,
            base_branch: "main".into(),
            interval_seconds: 60,
        },
    )
    .await
    .unwrap();
    let observed = github::sync_with(&mut runtime.store, &binding, transport)
        .await
        .unwrap();
    assert_eq!(observed.issue, None);
    assert_eq!(observed.pull_number, number);
    assert_eq!(
        observed.last_success_head.as_deref(),
        Some(expected_head.as_str())
    );
    assert!(observed.checks.iter().any(|check| {
        check.name == "validate-foundation"
            && check.app_id == Some(15368)
            && check.state != CiState::Unknown
    }));
    let view = runtime.store.github_snapshot(ALPHA).await.unwrap().unwrap();
    assert_eq!(
        view.pull_requests.as_slice(),
        std::slice::from_ref(&observed)
    );
    runtime.serve(future::ready(())).await.unwrap();
    println!(
        "Private Actions read verified PR #{number} at {expected_head}, required CI {:?}",
        observed.ci
    );
}

struct GitHubFixtureTransport {
    pull_number: u64,
    head: String,
    expected: std::collections::VecDeque<String>,
}

impl crate::collectors::github::ReadTransport for GitHubFixtureTransport {
    fn get(
        &mut self,
        path: &str,
    ) -> Result<crate::collectors::github::HttpReply, crate::collectors::github::SyncIssue> {
        use crate::collectors::github::HttpReply;
        use serde_json::json;

        // Every request must match the exact next synthetic path. This transport has no
        // network client and cannot read credentials.
        let expected = self.expected.pop_front();
        assert_eq!(expected.as_deref(), Some(path), "unexpected synthetic GET");
        let limited = self.pull_number == GITHUB_LIMITED;
        let retry_after = if limited {
            Some("120".into())
        } else if self.expected.is_empty() {
            // GitHub can return a complete final response and defer future calls.
            Some("240".into())
        } else {
            None
        };
        let body = if limited {
            json!({"message": "synthetic-github-raw-error"})
        } else if path.ends_with("/pulls/41") {
            json!({
                "number": GITHUB_SUCCESS, "state": "open", "draft": false, "merged": false,
                "updated_at": "2026-11-18T03:01:00Z", "head": {"sha": self.head},
                "base": {"ref": "main", "sha": "2".repeat(40),
                    "repo": {"id": GITHUB_REPO_ID, "full_name": GITHUB_REPO}},
                "body": "synthetic-github-raw-pr"
            })
        } else if path.ends_with("/rules/branches/main") {
            json!([{"type": "required_status_checks", "parameters": {"required_status_checks": [
                {"context": GITHUB_CHECK, "integration_id": 15368}
            ]}}])
        } else {
            json!({"total_count": 1, "check_runs": [{
                "id": 41001, "name": GITHUB_CHECK, "head_sha": self.head,
                "status": "completed", "conclusion": "success", "app": {"id": 15368},
                "details_url": "https://example.invalid/synthetic-github-raw-check"
            }]})
        };
        Ok(HttpReply {
            status: if limited { 429 } else { 200 },
            body: serde_json::to_vec(&body).unwrap(),
            link: None,
            rate_remaining: retry_after.as_ref().map(|_| "0".into()),
            retry_after,
            rate_reset: None,
        })
    }
}

async fn sync_github_fixture(
    database: &Path,
    identity: &StoreIdentity,
    binding: &crate::collectors::github::Binding,
    head: &str,
) {
    use crate::collectors::github::{self, CiState, SyncIssue};

    let pull_number = binding.pull_number;
    let repo = format!("/repos/{GITHUB_REPO}");
    let pr_path = format!("{repo}/pulls/{pull_number}");
    let expected = if pull_number == GITHUB_SUCCESS {
        [
            pr_path.clone(),
            format!("{repo}/rules/branches/main"),
            format!("{repo}/commits/{head}/check-runs?filter=all&per_page=100&page=1"),
            pr_path,
        ]
        .into_iter()
        .collect()
    } else {
        assert_eq!(pull_number, GITHUB_LIMITED);
        [pr_path].into_iter().collect()
    };
    let mut writer = RoundStore::open(database, identity).await.unwrap();
    let view = github::sync_with(
        &mut writer,
        binding,
        GitHubFixtureTransport {
            pull_number,
            head: head.into(),
            expected,
        },
    )
    .await
    .unwrap();
    writer.close().await.unwrap();
    assert_eq!(view.pull_number, pull_number);
    if pull_number == GITHUB_SUCCESS {
        assert_eq!(view.ci, CiState::Success);
        assert_eq!(view.pr.unwrap().head_sha, head);
        assert_eq!(view.last_success_head.as_deref(), Some(head));
    } else {
        assert_eq!(view.ci, CiState::Unknown);
        assert_eq!(view.issue, Some(SyncIssue::RateLimited));
        assert!(view.pr.is_none());
        assert!(view.last_success_at.is_none());
        assert!(view.next_sync_at >= view.last_attempt_at.unwrap() + 120);
    }
}

fn init_fixture_git(
    base: &Path,
    name: &str,
    git_exe: &Path,
) -> crate::collectors::local::LocalPaths {
    let base = base.join(name);
    std::fs::create_dir(&base).unwrap();
    let base = base.canonicalize().unwrap();
    let paths = crate::collectors::local::LocalPaths {
        worktree: base.join("worktree"),
        common_dir: base.join("worktree/.git"),
        git_exe: git_exe.canonicalize().unwrap(),
        inbox: base.join("inbox"),
    };
    std::fs::create_dir(&paths.worktree).unwrap();
    std::fs::create_dir(&paths.inbox).unwrap();
    fixture_git(&paths, &["init", "--template=", "--initial-branch=main"]);
    fixture_git(
        &paths,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "--no-gpg-sign",
            "-m",
            "Synthetic fixture",
        ],
    );
    paths
}

fn fixture_git(paths: &crate::collectors::local::LocalPaths, args: &[&str]) -> Vec<u8> {
    let mut git = std::process::Command::new(&paths.git_exe);
    git.current_dir(&paths.worktree).args(args);
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            git.env_remove(name);
        }
    }
    let output = git
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "NUL")
        .output()
        .unwrap();
    assert!(output.status.success(), "synthetic git command failed");
    output.stdout
}

async fn import_live_receipt(
    base: &Path,
    env: Environment,
    binding: &LocalBinding,
    paths: &crate::collectors::local::LocalPaths,
    run_id: &str,
    known_coverage: bool,
) {
    use sha2::{Digest, Sha256};

    const FILE: &str = "synthetic-live-argument";
    let sha = fixture_git(paths, &["rev-parse", "HEAD"]);
    std::fs::write(paths.worktree.join(FILE), b"synthetic fixture\n").unwrap();
    fixture_git(paths, &["-c", "core.autocrlf=false", "add", "--", FILE]);
    let args = ["diff", "--check", "HEAD", "--", FILE];
    let mut log = fixture_git(paths, &args);
    log.extend_from_slice(b"synthetic-live-log: git diff --check exited 0\n");
    std::fs::write(paths.inbox.join(format!("{run_id}.log")), &log).unwrap();
    let mut run = serde_json::json!({
        "schema_version": 1, "run_id": run_id, "kind": "test",
        "project_id": binding.project_id, "worktree_id": binding.worktree_id,
        "source_id": binding.source_id, "development_session_id": binding.development_session_id,
        "task_uuid": binding.task_uuid, "source_sha": std::str::from_utf8(&sha).unwrap().trim(),
        "environment": env.as_str(), "command": ["git.exe", "diff", "--check", "HEAD", "--", FILE],
        "started_at": "2026-11-18T03:00:02Z", "finished_at": "2026-11-18T03:00:03Z",
        "exit_code": 0, "log_sha256": hex::encode(Sha256::digest(&log)),
    });
    if known_coverage {
        run["total_count"] = 1.into();
        run["failed_count"] = 0.into();
        run["skipped_count"] = 0.into();
    }
    std::fs::write(
        paths.inbox.join(format!("{run_id}.json")),
        serde_json::to_vec(&run).unwrap(),
    )
    .unwrap();
    let result = collect_local_in(
        base,
        env,
        binding,
        LocalAction::Import {
            run_id: run_id.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result["run_id"], run_id);
}

async fn publish_fixture_event(address: SocketAddrV4, bearer: &str, csrf: &str, observation: bool) {
    let (event_id, key, kind, occurred_at, version, payload) = if observation {
        (
            EVENT_TWO,
            "fixture-agent-observation",
            "agent.task_started",
            "2026-11-18T03:00:02Z",
            None,
            serde_json::json!({}),
        )
    } else {
        (
            EVENT_ONE,
            "fixture-task-start",
            "task.started",
            "2026-11-18T03:00:01Z",
            Some(0),
            serde_json::json!({"name": "Synthetic task start"}),
        )
    };
    let mut client = Client::connect(address).await;
    let response = client
        .raw(
            Method::POST,
            &format!("/api/v1/sessions/{STREAM_SESSION}/events"),
            Some(bearer),
            &[
                ("Content-Type", "application/json"),
                ("Idempotency-Key", key),
                ("X-VSS-CSRF-Token", csrf),
            ],
            Bytes::from(
                serde_json::json!({
                    "event_id": event_id, "schema_version": 1, "kind": kind,
                    "occurred_at": occurred_at, "task_uuid": STREAM_TASK,
                    "expected_version": version, "payload": payload
                })
                .to_string(),
            ),
        )
        .await;
    let (status, body) = receipt(response).await;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::CREATED),
        "{status}: {body}"
    );
}

mod staging_upgrade;
