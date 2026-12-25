use anyhow::Result;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::timeout;
mod common;
use common::Server;

#[tokio::test]
async fn waits_for_a_matching_delivery_without_locking_out_writers_or_claiming_work() -> Result<()>
{
    let server = Server::start().await?;
    let owner = async |op: &str, b: Value| server.owner(op, b).await;
    let thread = owner("create_thread", json!({"title":"Await review"})).await?["id"].clone();
    let a = owner(
        "enroll",
        json!({"thread":thread,"name":"Reviewer","topics":["#"]}),
    )
    .await?;
    let inbox = |body: Value| {
        server
            .http
            .post(format!("{}/api/inbox", server.url))
            .bearer_auth(a["token"].as_str().unwrap())
            .json(&body)
            .send()
    };
    assert_eq!(
        inbox(json!({"thread":thread,"wait_seconds":301}))
            .await?
            .status(),
        400
    );
    let other = owner(
        "send",
        json!({"thread":thread,"kind":"event","topic":"release.test","body":"test"}),
    )
    .await?;
    let filter = json!({"thread":thread,"wait_seconds":3,"kind":"request","topic":"release.test","reply_to":other["id"]});
    let mut waiting = Box::pin(inbox(filter.clone()));
    assert!(
        timeout(Duration::from_millis(50), &mut waiting)
            .await
            .is_err()
    );
    owner(
        "send",
        json!({"thread":thread,"kind":"request","topic":"release.test","body":"no parent"}),
    )
    .await?;
    owner("send",json!({"thread":thread,"kind":"request","topic":"other","body":"different topic","reply_to":other["id"]})).await?;
    let request=owner("send",json!({"thread":thread,"kind":"request","topic":"release.test","body":"job","reply_to":other["id"]})).await?;
    let first = waiting.await?.error_for_status()?.json::<Value>().await?;
    assert_eq!(first["messages"], json!([request]));
    assert_eq!(
        inbox(filter)
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?,
        first
    );
    let mut blocked = Box::pin(inbox(
        json!({"thread":thread,"wait_seconds":3,"kind":"direct"}),
    ));
    assert!(
        timeout(Duration::from_millis(50), &mut blocked)
            .await
            .is_err()
    );
    owner("revoke", json!({"thread":thread,"agent":a["id"]})).await?;
    assert_eq!(blocked.await?.status(), 401);
    server.stop().await
}
