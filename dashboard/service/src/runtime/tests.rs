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

fn options(environment: Environment) -> LaunchOptions {
    LaunchOptions {
        environment,
        project_id: None,
        bootstrap: NONCE,
    }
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
