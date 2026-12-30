use std::collections::BTreeMap;
use std::error::Error;
use std::time::{Duration, Instant};

use agent_core::{CoreError, DeviceCodeResponse, OAuthConfig, OAuthFlow};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

type TestResult = Result<(), Box<dyn Error>>;

/// Serves one canned reply per connection and returns the raw requests it saw.
async fn serve(
    replies: Vec<(u16, &'static str)>,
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

fn flow_for(token_url: &str) -> OAuthFlow {
    OAuthFlow::with_client(
        OAuthConfig {
            client_id: "darkhorse-cli".to_owned(),
            auth_url: String::new(),
            token_url: token_url.to_owned(),
            device_auth_url: None,
            redirect_uri: "http://127.0.0.1/callback".to_owned(),
            scopes: Vec::new(),
            extra_params: BTreeMap::new(),
        },
        reqwest::Client::new(),
    )
}

fn device(expires_in: u64, interval: Option<u64>) -> DeviceCodeResponse {
    DeviceCodeResponse {
        device_code: "dev-123".to_owned(),
        user_code: "WDJB-MJHT".to_owned(),
        verification_uri: "https://auth.example.com/device".to_owned(),
        verification_uri_complete: None,
        expires_in,
        interval,
    }
}

#[tokio::test]
async fn device_poll_waits_through_pending_then_returns_the_token() -> TestResult {
    let (url, server) = serve(vec![
        (400, r#"{"error":"authorization_pending"}"#),
        (
            200,
            r#"{"access_token":"tok-live","refresh_token":"ref-live","expires_in":3600,"token_type":"Bearer"}"#,
        ),
    ])
    .await?;
    let flow = flow_for(&format!("{url}/token"));

    let token = flow.poll_device_token(&device(60, Some(1))).await?;

    assert_eq!(token.access_token, "tok-live");
    assert_eq!(token.refresh_token.as_deref(), Some("ref-live"));
    let seen = server.await?;
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|req| req.contains("device_code=dev-123")));
    Ok(())
}

#[tokio::test]
async fn device_poll_backs_off_after_slow_down() -> TestResult {
    let (url, server) = serve(vec![
        (400, r#"{"error":"slow_down"}"#),
        (200, r#"{"access_token":"tok-slow","expires_in":3600}"#),
    ])
    .await?;
    let flow = flow_for(&format!("{url}/token"));
    let started = Instant::now();

    let token = flow.poll_device_token(&device(60, Some(1))).await?;

    // One 1 s wait, then slow_down adds 5 s to the interval before the second poll.
    assert!(started.elapsed() >= Duration::from_secs(6));
    assert_eq!(token.access_token, "tok-slow");
    assert_eq!(server.await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn device_poll_stops_when_the_user_denies() -> TestResult {
    let (url, server) = serve(vec![(400, r#"{"error":"access_denied"}"#)]).await?;
    let flow = flow_for(&format!("{url}/token"));

    let Err(err) = flow.poll_device_token(&device(60, Some(1))).await else {
        return Err("a denied device code must not yield a token".into());
    };

    assert!(matches!(err, CoreError::OAuth(_)), "{err}");
    assert!(err.to_string().contains("denied"), "{err}");
    assert_eq!(server.await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn device_poll_reports_an_expired_code_from_the_server() -> TestResult {
    let (url, server) = serve(vec![(400, r#"{"error":"expired_token"}"#)]).await?;
    let flow = flow_for(&format!("{url}/token"));

    let Err(err) = flow.poll_device_token(&device(60, Some(1))).await else {
        return Err("an expired device code must not yield a token".into());
    };

    assert!(matches!(err, CoreError::Timeout(_)), "{err}");
    assert_eq!(server.await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn device_poll_gives_up_when_the_local_deadline_passes() -> TestResult {
    let (url, server) = serve(vec![(400, r#"{"error":"authorization_pending"}"#)]).await?;
    let flow = flow_for(&format!("{url}/token"));

    let Err(err) = flow.poll_device_token(&device(1, Some(1))).await else {
        return Err("an expired device code must not yield a token".into());
    };

    assert!(matches!(err, CoreError::Timeout(_)), "{err}");
    server.abort();
    Ok(())
}
