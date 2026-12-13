use std::io::Cursor;

use agent_protocol::methods::names;
use agent_protocol::{
    JsonRpcNotification, JsonRpcRequest, ProtocolError, RequestId, RpcMessage, StdioCodec,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn stdio_codec_sync_framing_and_bounds() -> TestResult {
    let codec = StdioCodec::new(256);
    let msg1 = RpcMessage::Request(JsonRpcRequest::new(
        RequestId::new("r1"),
        names::THREAD_LIST,
        Some(json!({})),
    ));
    let msg2 = RpcMessage::Notification(JsonRpcNotification::new(
        names::HARNESS_EVENT,
        Some(json!({ "ok": true })),
    ));

    let mut wire = Vec::new();
    codec.write_message(&mut wire, &msg1)?;
    codec.write_message(&mut wire, &msg2)?;

    let mut cursor = Cursor::new(wire);
    let decoded1: Option<RpcMessage> = codec.read_message(&mut cursor)?;
    let decoded2: Option<RpcMessage> = codec.read_message(&mut cursor)?;
    let eof: Option<RpcMessage> = codec.read_message(&mut cursor)?;

    assert_eq!(decoded1, Some(msg1));
    assert_eq!(decoded2, Some(msg2));
    assert_eq!(eof, None);

    let crlf = "{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\r\n";
    let decoded_crlf: RpcMessage = codec.decode_line(crlf)?;
    assert!(matches!(decoded_crlf, RpcMessage::Notification(_)));

    let empty_err: Result<RpcMessage, ProtocolError> = codec.decode_line("   \n");
    assert!(matches!(empty_err, Err(ProtocolError::EmptyFrame)));

    let tiny = StdioCodec::new(16);
    let big_msg = RpcMessage::Notification(JsonRpcNotification::new("very/long/method/name", None));
    assert!(matches!(
        tiny.encode_line(&big_msg),
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let oversized_terminated = format!("{}\n", "x".repeat(32));
    let mut oversized_cursor = Cursor::new(oversized_terminated.as_bytes());
    let read_err: Result<Option<RpcMessage>, ProtocolError> =
        tiny.read_message(&mut oversized_cursor);
    assert!(matches!(
        read_err,
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let oversized_unterminated = "y".repeat(64);
    let mut unterminated_cursor = Cursor::new(oversized_unterminated.as_bytes());
    let read_err2: Result<Option<RpcMessage>, ProtocolError> =
        tiny.read_message(&mut unterminated_cursor);
    assert!(matches!(
        read_err2,
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let mut bad_utf8 = Cursor::new(vec![0xff, 0xfe, b'\n']);
    let utf8_err: Result<Option<RpcMessage>, ProtocolError> = codec.read_message(&mut bad_utf8);
    assert!(matches!(utf8_err, Err(ProtocolError::InvalidUtf8(_))));

    Ok(())
}
