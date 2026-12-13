use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) fn dummy_val(label: &str) -> String {
    format!("fixture-{label}")
}

pub(crate) async fn spawn_one_shot_http_server(
    response_body: String,
    content_type: &'static str,
) -> Result<(u16, tokio::task::JoinHandle<String>), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let handle = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return String::new();
        };
        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let captured = String::from_utf8_lossy(&buf[..n]).into_owned();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            response_body.len()
        );
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.flush().await;
        captured
    });
    Ok((port, handle))
}
