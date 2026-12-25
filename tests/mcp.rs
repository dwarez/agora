use std::{process::Stdio, time::Duration};

use anyhow::Result;
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};
mod common;
use common::{AGORA, Server};

#[tokio::test]
async fn malformed_frames_cannot_take_a_lease_or_send_messages() -> Result<()> {
    let server = Server::start().await?;
    let room = server
        .owner("create_thread", json!({"title":"MCP"}))
        .await?;
    let thread = room["id"].as_str().unwrap();
    let agent = server
        .owner(
            "enroll",
            json!({"thread":thread,"name":"checker","topics":[]}),
        )
        .await?;
    let mut client = Command::new(AGORA)
        .args(["mcp", "--url", &server.url, "--thread", thread, "--home"])
        .arg(server.home.path())
        .env("AGORA_TOKEN", agent["token"].as_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let frames = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":[],"clientInfo":17}}
{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":3,"result":{},"method":"tools/call","params":{"name":"agora_send","arguments":{"kind":"direct","to":"owner","topic":"check","body":"invalid"}}}
{"jsonrpc":"2.0","id":4,"error":null,"method":"tools/call","params":{"name":"agora_send","arguments":{"kind":"direct","to":"owner","topic":"check","body":"invalid"}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"agora_send","arguments":{"kind":"direct","to":"owner","topic":"check","body":"valid"}}}
"#;
    client.stdin.take().unwrap().write_all(frames).await?;
    let output = timeout(Duration::from_secs(5), client.wait_with_output()).await??;
    assert!(output.status.success());
    let replies = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(replies[0]["error"]["code"], -32602);
    assert!(replies[1]["result"]["capabilities"].is_object());
    assert_eq!(replies[2]["error"]["code"], -32600);
    assert_eq!(replies[3]["error"]["code"], -32600);
    assert_eq!(replies[4]["result"]["isError"], false);
    let inbox = server.owner("inbox", json!({"thread":thread})).await?;
    let messages = inbox["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["body"], "valid");
    server.stop().await
}
