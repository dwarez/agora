use agora::{Actor, Result, dispatch, id, matches_topic, open, validate_topic};
use serde_json::{Value, json};
use sqlx::SqlitePool;

#[path = "coordination/archived.rs"]
mod archived;
#[path = "coordination/decisions.rs"]
mod decisions;
#[path = "coordination/requests.rs"]
mod requests;
#[path = "coordination/trail.rs"]
mod trail;

struct World {
    pool: SqlitePool,
    owner: Actor,
    thread: Value,
    _dir: tempfile::TempDir,
}
impl World {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pool = open(&dir.path().join("test.db")).await.unwrap();
        let owner = Actor {
            id: "owner".into(),
            name: "You".into(),
            thread: None,
        };
        let thread = dispatch(
            &pool,
            &owner,
            "create_thread",
            json!({"title":"IE","nonce":id()}),
        )
        .await
        .unwrap()["id"]
            .clone();
        Self {
            pool,
            owner,
            thread,
            _dir: dir,
        }
    }
    async fn call(&self, a: &Actor, op: &str, mut b: Value) -> Result<Value> {
        b["thread"] = self.thread.clone();
        if b["nonce"].is_null() {
            b["nonce"] = json!(id())
        }
        dispatch(&self.pool, a, op, b).await
    }
    async fn enroll(&self, name: &str, topics: &[&str]) -> Actor {
        let v = self
            .call(&self.owner, "enroll", json!({"name":name,"topics":topics}))
            .await
            .unwrap();
        Actor {
            id: v["id"].as_str().unwrap().into(),
            name: name.into(),
            thread: Some(self.thread.as_str().unwrap().into()),
        }
    }
    async fn join(&self, a: &Actor) -> Value {
        self.call(a, "register", json!({"session":id(),"harness":"omp"}))
            .await
            .unwrap()["connection"]
            .clone()
    }
    async fn inbox(&self, a: &Actor) -> Vec<Value> {
        self.call(a, "inbox", json!({})).await.unwrap()["messages"]
            .as_array()
            .unwrap()
            .clone()
    }
}

#[test]
fn segment_wildcards_match_zero_one_or_many_levels() {
    for (pat, topic, ok) in [
        ("a.#", "a", true),
        ("a.*", "a", false),
        ("*.z", "a.b.z", false),
        ("a.#.z", "a.b.c.z", true),
        ("a.#.z", "a.z", true),
        ("#.b.#.c", "a.b.b.c", true),
        ("#.b.*.c", "b.z.z.c", false),
        ("#.#", "x", true),
        ("a.b", "a.bc", false),
    ] {
        assert_eq!(matches_topic(pat, topic), ok, "{pat} {topic}");
    }
    for s in [
        ".", "", "foo.", "*.foo.*.", "a..b", "a*", "*test", "##", "é",
    ] {
        assert!(validate_topic(s, true).is_err())
    }
    assert!(validate_topic("*.z", false).is_err());
}

#[tokio::test]
async fn subscriptions_fan_out_once_and_offline_deliveries_survive_rebinding() {
    let w = World::new().await;
    let agent = w.enroll("Evaluator", &["run.*", "run.#"]).await;
    let peer = w.enroll("Writer", &["run.#"]).await;
    let event = json!({"kind":"event","topic":"run.done","body":"result","nonce":"stable"});
    let (a, b) = tokio::join!(
        w.call(&w.owner, "send", event.clone()),
        w.call(&w.owner, "send", event.clone())
    );
    let sent = a.unwrap();
    assert_eq!(sent, b.unwrap());
    let mut conflicting = event;
    conflicting["body"] = json!("other");
    assert!(w.call(&w.owner, "send", conflicting).await.is_err());
    w.call(&agent, "subscribe", json!({"topics":[]}))
        .await
        .unwrap();
    assert_eq!(w.inbox(&agent).await, vec![sent.clone()]);
    w.call(&agent, "ack", json!({"id":sent["id"]}))
        .await
        .unwrap();
    assert!(w.inbox(&agent).await.is_empty());
    assert_eq!(w.inbox(&peer).await[0]["acks"], json!([agent.id]));
    let late = w.enroll("Late", &["#"]).await;
    assert!(w.inbox(&late).await.is_empty());
}

#[tokio::test]
async fn late_subscribers_race_one_claim_then_disconnect_requires_human_resolution() {
    let w = World::new().await;
    let m = w
        .call(
            &w.owner,
            "send",
            json!({"topic":"validate.recipe","kind":"request","body":"check"}),
        )
        .await
        .unwrap();
    let one = w.enroll("First", &["validate.#"]).await;
    let two = w.enroll("Second", &[]).await;
    let first = w.join(&one).await;
    let second = w.join(&two).await;
    assert!(
        w.call(&one, "register", json!({"session":"fork","harness":"omp"}))
            .await
            .is_err()
    );
    assert!(w.inbox(&two).await.is_empty());
    w.call(&two, "subscribe", json!({"topics":["*.recipe"]}))
        .await
        .unwrap();
    assert_eq!(w.inbox(&two).await, vec![m.clone()]);
    let (a, b) = tokio::join!(
        w.call(&one, "claim", json!({"id":m["id"],"connection":first})),
        w.call(&two, "claim", json!({"id":m["id"],"connection":second}))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let (winner, lease, loser, other) = if a.is_ok() {
        (&one, first, &two, second)
    } else {
        (&two, second, &one, first)
    };
    assert_eq!(w.inbox(winner).await[0]["claimed_by"], winner.id);
    assert!(w.inbox(loser).await.is_empty());
    w.call(winner, "disconnect", json!({"connection":lease}))
        .await
        .unwrap();
    let snapshot = w.call(&w.owner, "snapshot", json!({})).await.unwrap();
    assert_eq!(snapshot["uncertain"][0]["id"], m["id"]);
    for op in ["inbox", "snapshot", "message", "queue"] {
        assert!(
            w.call(winner, op, json!({"connection":lease,"id":m["id"]}))
                .await
                .is_err()
        );
    }
    assert!(
        w.call(loser, "claim", json!({"id":m["id"],"connection":other}))
            .await
            .is_err()
    );
    assert!(
        w.call(
            loser,
            "resolve",
            json!({"id":m["id"],"action":"complete","attempt":1})
        )
        .await
        .is_err()
    );
    w.call(
        &w.owner,
        "resolve",
        json!({"id":m["id"],"action":"requeue","attempt":1}),
    )
    .await
    .unwrap();
    w.call(loser, "claim", json!({"id":m["id"],"connection":other}))
        .await
        .unwrap();
    assert!(
        w.call(winner, "ack", json!({"id":m["id"],"connection":lease}))
            .await
            .is_err()
    );
    let done = w
        .call(loser, "ack", json!({"id":m["id"],"connection":other}))
        .await
        .unwrap();
    assert_eq!(done["acks"], json!([loser.id]));
    assert!(w.inbox(loser).await.is_empty());
}

#[tokio::test]
async fn conversations_hide_private_siblings_and_page_by_visible_parent() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Reviewer", &[]).await;
    let b = w.enroll("Other", &[]).await;
    let parent = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"review","body":"Review"}),
        )
        .await?;
    let key = &parent["id"];
    let mut oldest = Value::Null;
    for i in 0..21 {
        let reply=w.call(&a,"send",json!({"kind":"direct","topic":"result","to":"owner","body":format!("reply {i}"),"reply_to":key})).await?;
        if i == 0 {
            oldest = reply["id"].clone();
        }
    }
    let child = w
        .call(
            &a,
            "send",
            json!({"kind":"request","topic":"child","body":"subtask","reply_to":key}),
        )
        .await?;
    let first = w.call(&w.owner, "message", json!({"id":key})).await?;
    assert_eq!(first["message"], parent);
    assert_eq!(first["replies"][0], child);
    assert_eq!(first["more"], true);
    let last = w
        .call(
            &a,
            "message",
            json!({"id":key,"before":first["replies"][19]["id"]}),
        )
        .await?;
    assert_eq!(last["replies"][0]["body"], "reply 1");
    assert_eq!(last["replies"][1]["id"], oldest);
    assert_eq!(last["more"], false);
    let visible = w.call(&b, "message", json!({"id":key})).await?;
    assert_eq!(visible["replies"], json!([child]));
    assert_eq!(visible["more"], false);
    assert!(w.call(&b, "message", json!({"id":oldest})).await.is_err());
    assert!(
        w.call(&b, "message", json!({"id":key,"before":oldest}))
            .await
            .is_err()
    );
    assert!(
        w.call(&a, "message", json!({"id":child["id"],"before":oldest}))
            .await
            .is_err()
    );
    assert_eq!(w.inbox(&w.owner).await.len(), 21);
    Ok(())
}

#[tokio::test]
async fn direct_messages_have_private_contents_and_explicit_replies() {
    let w = World::new().await;
    let a = w.enroll("A", &["#"]).await;
    let b = w.enroll("B", &["#"]).await;
    let dm = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"direct","topic":"private.note","body":"private text","to":a.id}),
        )
        .await
        .unwrap();
    assert_eq!(w.inbox(&a).await, vec![dm.clone()]);
    assert!(w.inbox(&b).await.is_empty());
    let snapshot = w.call(&b, "snapshot", json!({})).await.unwrap().to_string();
    assert!(!snapshot.contains("private text") && !snapshot.contains("private.note"));
    assert!(
        w.call(
            &b,
            "send",
            json!({"kind":"event","topic":"cross","body":"copy","reply_to":dm["id"]})
        )
        .await
        .is_err()
    );
    assert!(
        w.call(
            &a,
            "send",
            json!({"kind":"event","topic":"cross","body":"copy","reply_to":dm["id"]})
        )
        .await
        .is_err()
    );
    w.call(
        &a,
        "send",
        json!({"kind":"direct","topic":"result","to":"owner","reply_to":dm["id"],"body":"checked"}),
    )
    .await
    .unwrap();
    assert_eq!(w.inbox(&w.owner).await[0]["reply_to"], dm["id"]);
    assert_eq!(w.inbox(&a).await[0]["status"], "open");
    let foreign = dispatch(
        &w.pool,
        &w.owner,
        "create_thread",
        json!({"title":"Other project","nonce":id()}),
    )
    .await
    .unwrap();
    for op in [
        "snapshot", "journal", "history", "search", "context", "inbox", "queue",
    ] {
        assert!(
            dispatch(&w.pool, &a, op, json!({"thread":foreign["id"]}))
                .await
                .is_err()
        );
    }
    w.call(&w.owner, "revoke", json!({"agent":a.id}))
        .await
        .unwrap();
    assert!(w.call(&a, "snapshot", json!({})).await.is_err());
}
