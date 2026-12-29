use std::fs;
use std::time::Duration;

use boelen_http::{AppState, build_router};
use boelen_manifest::{LockMode, TypesLock};
use boelen_rt::TypeProfiler;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn dev_type_profiler() {
    let tmp = std::env::temp_dir().join(format!("boelen_dev_prof_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let lock_path = tmp.join(".boelen").join("types.lock");

    let profiler = TypeProfiler::new("0.1.0");
    let app = build_router(AppState {
        profiler: Some(profiler.clone()),
    });

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let body = r#"{"price":50.0,"qty":4,"discount_pct":0.0}"#;
    let req = format!(
        "POST /checkout HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.expect("write");
    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.expect("read");
    assert!(resp.starts_with("HTTP/1.1 200"));
    assert!(resp.contains("222.0"));

    tokio::time::sleep(Duration::from_millis(10)).await;
    profiler.flush_to_file(&lock_path).expect("flush");
    server.abort();

    let raw = fs::read_to_string(&lock_path).expect("read types.lock");
    let parsed = TypesLock::from_toml(&raw).expect("parse types.lock");
    assert_eq!(parsed.meta.mode, LockMode::Observe);
    assert!(parsed.types.contains_key("app.checkout.calc_total"));
    assert!(parsed.types.contains_key("app.checkout.checkout_response"));

    let _ = fs::remove_dir_all(&tmp);
}
