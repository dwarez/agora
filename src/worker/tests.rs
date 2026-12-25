use super::*;
use crate::{dispatch, open};
use tempfile::TempDir;

struct World {
    pool: SqlitePool,
    owner: Actor,
    agent: Actor,
    _dir: TempDir,
}
impl World {
    async fn new() -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let pool = open(&dir.path().join("agora.db")).await?;
        sqlx::raw_sql("INSERT INTO threads VALUES ('t','Launch',1),('other','Private',1);
                       INSERT INTO actors(id,name,thread,topics) VALUES('a','Evaluator','t','[\"#\"]');")
        .execute(&pool).await?;
        Ok(Self {
            pool,
            owner: Actor {
                id: "owner".into(),
                name: "You".into(),
                thread: None,
            },
            agent: Actor {
                id: "a".into(),
                name: "Evaluator".into(),
                thread: Some("t".into()),
            },
            _dir: dir,
        })
    }
    async fn call(&self, a: &Actor, op: &str, mut b: Value) -> Result<Value> {
        if b["thread"].is_null() {
            b["thread"] = json!("t");
        }
        if b["nonce"].is_null() {
            b["nonce"] = json!(id());
        }
        dispatch(&self.pool, a, op, b).await
    }
    async fn owner(&self, op: &str, b: Value) -> Result<Value> {
        self.call(&self.owner, op, b).await
    }
    async fn config(&self, actions: i64) -> Result<()> {
        self.owner("budget", policy(actions)).await?;
        self.owner("worker", json!({"enabled":true})).await?;
        Ok(())
    }
    async fn read(&self) -> Result<Value> {
        self.owner("snapshot", json!({})).await
    }
}
fn policy(actions: i64) -> Value {
    json!({"limit_micros":0,"max_parallel":1,"max_actions":actions,"expires_at":now()+60_000})
}
fn brief() -> Value {
    json!({"kind":"request","topic":"agora.brief","body":"Handoff"})
}

#[tokio::test]
async fn only_enabled_future_requests_are_reserved_and_disabled_ones_return_to_competitors()
-> anyhow::Result<()> {
    let w = World::new().await?;
    let older = w.owner("send", brief()).await?;
    assert!(
        w.call(&w.agent, "worker", json!({"enabled":true}))
            .await
            .is_err()
    );
    let cfg = w.owner("worker", json!({"enabled":true})).await?;
    assert!(
        w.owner("revoke", json!({"agent":cfg["actor"]}))
            .await
            .is_err()
    );
    assert!(
        w.owner(
            "send",
            json!({"kind":"direct","topic":"notes","body":"hi","to":cfg["actor"]})
        )
        .await
        .is_err()
    );
    let next = w.owner("send", brief()).await?;
    assert!(step(&w.pool).await?.is_none());
    let session = w
        .call(
            &w.agent,
            "register",
            json!({"session":"one","harness":"omp"}),
        )
        .await?;
    let claim = json!({"connection":session["connection"],"id":next["id"]});
    let inbox = w.call(&w.agent, "inbox", json!({})).await?;
    assert_eq!(inbox["messages"], json!([older]));
    assert!(w.call(&w.agent, "claim", claim.clone()).await.is_err());
    let state = w.owner("worker", json!({"enabled":false})).await?;
    assert_eq!(state["recent"][0]["status"], "released");
    w.config(2).await?;
    assert!(step(&w.pool).await?.is_none());
    assert_eq!(w.call(&w.agent, "claim", claim).await?["claimed_by"], "a");
    Ok(())
}

#[tokio::test]
async fn duplicate_requests_and_racing_consumers_debit_once_and_keep_replies_private()
-> anyhow::Result<()> {
    let w = World::new().await?;
    w.config(1).await?;
    w.owner("remember", json!({"key":"release","value":"old decision"}))
        .await?;
    w.owner(
        "remember",
        json!({"key":"release","expected":1,"value":"wait for CI","source":"review 7"}),
    )
    .await?;
    w.owner(
        "remember",
        json!({"thread":"other","key":"release","value":"secret release"}),
    )
    .await?;
    let query = json!({"nonce":"ask","kind":"request","topic":"agora.lookup","body":"RELEASE"});
    let request = w.owner("send", query.clone()).await?;
    let (a, b) = tokio::join!(step(&w.pool), step(&w.pool));
    assert_ne!(a?, b?);
    assert_eq!(w.owner("send", query).await?["id"], request["id"]);
    let state = w.read().await?;
    assert_eq!(state["budget"]["actions"], 1);
    assert_eq!(state["worker"]["completed"], 1);
    assert_eq!(state["messages"][0]["status"], "acked");
    let inbox = w.owner("inbox", json!({})).await?;
    let replies = inbox["messages"].as_array().unwrap();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["reply_to"], request["id"]);
    let reply = replies[0]["body"].as_str().unwrap();
    assert!(reply.contains("wait for CI") && reply.contains("review 7") && reply.contains("r2"));
    assert!(!reply.contains("secret release") && !reply.contains("old decision"));
    let agent = w.call(&w.agent, "snapshot", json!({})).await?;
    assert!(agent["worker"]["recent"][0]["reply"].is_null());
    assert_eq!(agent["messages"].as_array().unwrap().len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_routed_job_cannot_escape_pause_or_expiration_and_survives_restart() -> anyhow::Result<()>
{
    let mut w = World::new().await?;
    w.config(1).await?;
    w.owner("rule", json!({"pattern":"handoff.#","topic":"agora.brief"}))
        .await?;
    w.owner(
        "send",
        json!({"kind":"event","topic":"handoff.ready","body":"Review the plan"}),
    )
    .await?;
    assert!(step(&w.pool).await?.is_none());
    assert_eq!(w.read().await?["worker"]["pending"], 1);
    w.owner("pause", json!({})).await?;
    w.owner("budget", policy(2)).await?;
    assert!(step(&w.pool).await?.is_none());
    let mut expired = policy(2);
    expired["expires_at"] = json!(1);
    w.owner("budget", expired).await?;
    w.owner("resume", json!({})).await?;
    assert!(step(&w.pool).await?.is_none());
    w.owner("budget", policy(2)).await?;
    w.pool.close().await;
    w.pool = open(&w._dir.path().join("agora.db")).await?;
    assert_eq!(step(&w.pool).await?.as_deref(), Some("t"));
    assert!(step(&w.pool).await?.is_none());
    let state = w.read().await?;
    assert_eq!(state["worker"]["completed"], 1);
    assert_eq!(state["budget"]["actions"], 2);
    let body = state["messages"][2]["body"].as_str().unwrap();
    assert!(body.contains("2/2 actions") && body.contains("0 open"));
    Ok(())
}

#[tokio::test]
async fn an_unfunded_queue_does_not_starve_other_threads_or_leak_direct_contents()
-> anyhow::Result<()> {
    let w = World::new().await?;
    w.owner("worker", json!({"thread":"other","enabled":true}))
        .await?;
    let mut first = brief();
    first["thread"] = json!("other");
    w.owner("send", first).await?;
    w.config(2).await?;
    w.owner(
        "send",
        json!({"kind":"direct","to":"a","topic":"sensitive","body":"private text"}),
    )
    .await?;
    w.owner(
        "send",
        json!({"kind":"request","topic":"review.api","body":"Check status"}),
    )
    .await?;
    w.call(&w.agent, "send", brief()).await?;
    assert_eq!(step(&w.pool).await?.as_deref(), Some("t"));
    let inbox = w.call(&w.agent, "inbox", json!({})).await?;
    let reply = inbox["messages"][2]["body"].as_str().unwrap();
    assert!(reply.contains("Check status") && !reply.contains("private text"));
    w.call(&w.agent, "send", brief()).await?;
    w.owner("revoke", json!({"agent":"a"})).await?;
    assert!(step(&w.pool).await?.is_none());
    assert_eq!(w.read().await?["worker"]["pending"], 0);
    Ok(())
}
