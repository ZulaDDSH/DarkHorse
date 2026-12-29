#![forbid(unsafe_code)]

use agent_core::{LlmProvider as _, OpenAiCompatibleProvider};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Serves one canned reply per connection and returns the requests it saw.
async fn serve(
    replies: Vec<(u16, String)>,
) -> Result<(String, JoinHandle<Vec<String>>), std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let handle = tokio::spawn(async move {
        let mut seen = Vec::new();
        for (status, body) in replies {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            seen.push(read_request(&mut stream).await);
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.flush().await;
        }
        seen
    });
    Ok((url, handle))
}

async fn read_request(stream: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut buf = [0u8; 1024];
    while !is_complete(&String::from_utf8_lossy(&request)) {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&request).into_owned()
}

fn is_complete(request: &str) -> bool {
    let Some((head, body)) = request.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("content-length") {
            value.trim().parse::<usize>().ok()
        } else {
            None
        }
    });
    body.len() >= length.unwrap_or(0)
}

#[tokio::test]
async fn loaded_model_window_is_read_from_ps() -> TestResult {
    let (url, server) = serve(vec![(
        200,
        r#"{"models":[{"name":"qwen:latest","model":"qwen:latest","context_length":8192}]}"#
            .to_owned(),
    )])
    .await?;
    let provider = OpenAiCompatibleProvider::new(format!("{url}/v1/"), "");
    assert_eq!(provider.context_window("qwen").await, Some(8192));
    assert!(server.await?[0].starts_with("GET /api/ps "));
    Ok(())
}

#[tokio::test]
async fn unloaded_model_window_comes_from_show() -> TestResult {
    for (show, expected) in [
        (
            r#"{"parameters":"temperature 0.7\nnum_ctx    16384","model_info":{"qwen2.context_length":131072}}"#,
            Some(16_384),
        ),
        (
            r#"{"serving_context_length":32768,"parameters":"num_ctx 16384"}"#,
            Some(32_768),
        ),
        (r#"{"model_info":{"qwen2.context_length":131072}}"#, None),
    ] {
        let (url, server) = serve(vec![
            (200, r#"{"models":[]}"#.to_owned()),
            (200, show.to_owned()),
        ])
        .await?;
        let provider = OpenAiCompatibleProvider::new(url, "");
        assert_eq!(provider.context_window("qwen").await, expected);
        assert!(server.await?[1].starts_with("POST /api/show "));
    }
    Ok(())
}

#[tokio::test]
async fn servers_without_the_ollama_api_report_no_window() -> TestResult {
    let (url, server) = serve(vec![(404, "not found".to_owned())]).await?;
    let provider = OpenAiCompatibleProvider::new(url, "");
    assert_eq!(provider.context_window("qwen").await, None);
    assert_eq!(server.await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn oversized_probe_replies_are_ignored() -> TestResult {
    let (url, _server) = serve(vec![(
        200,
        format!(
            r#"{{"models":[{{"name":"qwen","context_length":8192}}],"pad":"{}"}}"#,
            "a".repeat(5 * 1024 * 1024)
        ),
    )])
    .await?;
    let provider = OpenAiCompatibleProvider::new(url, "");
    assert_eq!(provider.context_window("qwen").await, None);
    Ok(())
}
