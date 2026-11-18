use std::io;
use std::net::{SocketAddr, SocketAddrV4};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::client::conn::http1::{self, SendRequest};
use hyper::{Method, Request, header};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use tokio::net::TcpStream;

use super::{ReadyStatus, peer};

type Sender = SendRequest<Full<Bytes>>;

#[derive(Deserialize)]
struct Envelope<T> {
    schema_version: u32,
    environment: String,
    instance_id: String,
    data_generation: String,
    project_id: Option<String>,
    data: T,
}

#[derive(Deserialize)]
struct Bootstrap {
    token: String,
}

#[derive(Deserialize)]
struct Status {
    database_ready: bool,
    role: String,
}

pub(super) async fn authenticated_status(
    address: SocketAddrV4,
    expected_pid: u32,
    nonce: &[u8; 32],
    expected: &ReadyStatus,
) -> io::Result<()> {
    tokio::time::timeout(
        Duration::from_secs(5),
        exchange(address, expected_pid, nonce, expected),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "local verification timed out"))?
}

async fn exchange(
    address: SocketAddrV4,
    expected_pid: u32,
    nonce: &[u8; 32],
    expected: &ReadyStatus,
) -> io::Result<()> {
    let stream = TcpStream::connect(address).await?;
    let (SocketAddr::V4(local), SocketAddr::V4(remote)) =
        (stream.local_addr()?, stream.peer_addr()?)
    else {
        return Err(invalid());
    };
    if remote != address {
        return Err(invalid());
    }
    // No HTTP bytes are sent before this connection's server PID is verified.
    // This handshake drives one socket and never reconnects or follows redirects.
    peer::verify_owner(local, remote, expected_pid)?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| invalid())?;
    let (result, _) = tokio::join!(
        async move {
            let result = validate(&mut sender, address, nonce, expected).await;
            drop(sender);
            result
        },
        connection,
    );
    result
}

async fn validate(
    sender: &mut Sender,
    address: SocketAddrV4,
    nonce: &[u8; 32],
    expected: &ReadyStatus,
) -> io::Result<()> {
    let authority = address.to_string();
    let bootstrap = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/bootstrap")
        .header(header::HOST, &authority)
        .header(header::ORIGIN, &expected.origin)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(
            serde_json::to_vec(&serde_json::json!({ "nonce": hex::encode(nonce) }))
                .map_err(|_| invalid())?,
        )))
        .map_err(|_| invalid())?;
    let bootstrap: Envelope<Bootstrap> = receive(sender, bootstrap).await?;
    verify_scope(&bootstrap, expected)?;
    let mut token = [0; 32];
    hex::decode_to_slice(&bootstrap.data.token, &mut token).map_err(|_| invalid())?;

    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/system/status")
        .header(header::HOST, &authority)
        .header(header::ORIGIN, &expected.origin)
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", bootstrap.data.token),
        )
        .header(header::CONNECTION, "close")
        .body(Full::new(Bytes::new()))
        .map_err(|_| invalid())?;
    let status: Envelope<Status> = receive(sender, request).await?;
    verify_scope(&status, expected)?;
    if status.data.database_ready && status.data.role == "read_only" {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn verify_scope<T>(reply: &Envelope<T>, expected: &ReadyStatus) -> io::Result<()> {
    if reply.schema_version == 1
        && reply.environment == expected.environment
        && reply.instance_id == expected.instance_id
        && reply.data_generation == expected.data_generation
        && reply.project_id == expected.project_id
    {
        Ok(())
    } else {
        Err(invalid())
    }
}

async fn receive<T: serde::de::DeserializeOwned>(
    sender: &mut Sender,
    request: Request<Full<Bytes>>,
) -> io::Result<Envelope<T>> {
    let response = sender.send_request(request).await.map_err(|_| invalid())?;
    if !response.status().is_success() {
        return Err(invalid());
    }
    let body = Limited::new(response.into_body(), 16 * 1024)
        .collect()
        .await
        .map_err(|_| invalid())?
        .to_bytes();
    serde_json::from_slice(&body).map_err(|_| invalid())
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "local authenticated response did not verify",
    )
}
