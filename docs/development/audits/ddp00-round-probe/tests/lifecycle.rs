use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde::Serialize;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn health(State(pool): State<SqlitePool>) -> Result<Json<Health>, StatusCode> {
    let ready: i64 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&pool)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    assert_eq!(ready, 1);
    Ok(Json(Health { status: "ok" }))
}

async fn serve_oneshot(listener: TcpListener, pool: SqlitePool) {
    let address = listener.local_addr().unwrap();
    let (stop, signal) = oneshot::channel::<()>();
    let app = Router::new().route("/health", get(health)).with_state(pool);
    let task = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async { signal.await.unwrap() })
            .await
    });

    let mut client = TcpStream::connect(address).await.unwrap();
    client
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(response.ends_with(r#"{"status":"ok"}"#));
    drop(client);

    stop.send(()).unwrap();
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn loopback_health_queries_sqlite_after_same_port_restart() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        assert_eq!(
            address,
            SocketAddr::from((Ipv4Addr::LOCALHOST, address.port()))
        );
        let error = TcpListener::bind(address).await.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
        serve_oneshot(listener, pool.clone()).await;

        let replacement = TcpListener::bind(address).await.unwrap();
        assert_eq!(replacement.local_addr().unwrap(), address);
        serve_oneshot(replacement, pool.clone()).await;
        pool.close().await;
    })
    .await
    .unwrap();
}
