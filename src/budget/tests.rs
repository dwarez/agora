use super::*;
use crate::{dispatch, open};
use axum::http::StatusCode;
use sqlx::SqlitePool;
use tempfile::TempDir;

struct Workspace {
    pool: SqlitePool,
    home: TempDir,
    owner: Actor,
    ada: Actor,
    ben: Actor,
}

impl Workspace {
    async fn new() -> anyhow::Result<Self> {
        let home = tempfile::tempdir()?;
        let pool = open(&home.path().join("test.db")).await?;
        sqlx::raw_sql(
            "INSERT INTO threads(id,title,created_at) VALUES ('a','A',1),('b','B',1);
             INSERT INTO actors(id,name,thread) VALUES ('ada','Ada','a'),('ben','Ben','a');",
        )
        .execute(&pool)
        .await?;
        let agent = |id: &str| Actor {
            id: id.into(),
            name: id.into(),
            thread: Some("a".into()),
        };
        Ok(Self {
            pool,
            home,
            owner: Actor {
                id: "owner".into(),
                name: "You".into(),
                thread: None,
            },
            ada: agent("ada"),
            ben: agent("ben"),
        })
    }

    async fn call(&self, actor: &Actor, op: &str, mut body: Value) -> Result<Value> {
        if !crate::workspace_operation(op) && body.get("thread").is_none() {
            body["thread"] = json!("a");
        }
        if !crate::readonly(op) && body.get("nonce").is_none() {
            body["nonce"] = json!(id());
        }
        dispatch(&self.pool, actor, op, body).await
    }

    async fn owner(&self, op: &str, body: Value) -> Result<Value> {
        self.call(&self.owner, op, body).await
    }

    async fn restart(&mut self) -> Result<()> {
        self.pool.close().await;
        self.pool = open(&self.home.path().join("test.db")).await?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        recover(&mut tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

fn policy(limit: i64, actions: i64, parallel: i64) -> Value {
    json!({"limit_micros":limit,"expires_at":now()+86_400_000,"max_actions":actions,"max_parallel":parallel})
}

fn hold(amount: i64) -> Value {
    json!({"amount_micros":amount,"label":"trial"})
}

fn receipt(charge: &Value, actual: i64) -> Value {
    json!({"id":charge["id"],"actual_micros":actual})
}

#[tokio::test]
async fn only_one_agent_gets_the_last_dollar_and_a_restart_cannot_refund_it() -> anyhow::Result<()>
{
    let mut w = Workspace::new().await?;
    w.owner("budget", policy(10_000_000, 10, 4)).await?;
    let initial = w.owner("reserve", hold(7_000_000)).await?;
    w.owner("settle", receipt(&initial, 6_000_000)).await?;
    let other = w.call(&w.ada, "reserve", hold(3_000_000)).await?;
    let mut dollar = hold(1_000_000);
    dollar["nonce"] = json!("last");
    let (a, b) = tokio::join!(
        w.call(&w.ada, "reserve", dollar.clone()),
        w.call(&w.ben, "reserve", dollar.clone())
    );
    let (winner, loser, charge) = match (a, b) {
        (Ok(c), Err(e)) if e.0 == StatusCode::CONFLICT => (w.ada.clone(), w.ben.clone(), c),
        (Err(e), Ok(c)) if e.0 == StatusCode::CONFLICT => (w.ben.clone(), w.ada.clone(), c),
        result => panic!("expected one winning reservation, got {result:?}"),
    };
    w.restart().await?;
    assert_eq!(
        w.call(&winner, "reserve", dollar.clone()).await?["id"],
        charge["id"]
    );
    assert!(w.call(&loser, "reserve", hold(1)).await.is_err());
    let snapshot = w.owner("snapshot", json!({})).await?;
    assert_eq!(snapshot["budget"]["reserved_micros"], 4_000_000);
    assert_eq!(snapshot["budget"]["spent_micros"], 6_000_000);
    assert_eq!(snapshot["budget"]["actions"], 3);
    for id in [&charge["id"], &other["id"]] {
        assert!(
            snapshot["charges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| &c["id"] == id && c["status"] == "uncertain")
        );
    }
    w.owner("settle", receipt(&charge, 0)).await?;
    assert!(w.owner("settle", receipt(&charge, 0)).await.is_err());
    w.call(&loser, "reserve", dollar).await?;
    assert!(w.call(&winner, "reserve", hold(1)).await.is_err());
    Ok(())
}

#[tokio::test]
async fn edits_preserve_pause_holds_and_consumed_actions() -> anyhow::Result<()> {
    let mut w = Workspace::new().await?;
    w.owner("budget", policy(20, 2, 1)).await?;
    let charge = w.call(&w.ada, "reserve", hold(10)).await?;
    assert!(w.call(&w.ben, "reserve", hold(1)).await.is_err());
    w.restart().await?;
    assert!(w.call(&w.ben, "reserve", hold(1)).await.is_err());
    w.owner("pause", json!({})).await?;
    assert!(w.owner("budget", policy(9, 2, 2)).await.is_err());
    let edited = w.owner("budget", policy(30, 2, 2)).await?;
    assert_eq!(edited["paused"], true);
    assert_eq!(edited["reserved_micros"], 10);
    assert!(w.owner("reserve", hold(1)).await.is_err());
    assert!(w.owner("settle", receipt(&charge, 11)).await.is_err());
    w.owner("settle", receipt(&charge, 6)).await?;
    w.owner("resume", json!({})).await?;
    let next = w.owner("reserve", hold(24)).await?;
    w.owner("settle", receipt(&next, 0)).await?;
    assert!(w.owner("budget", policy(30, 1, 2)).await.is_err());
    let edited = w.owner("budget", policy(50, 2, 2)).await?;
    assert_eq!(edited["spent_micros"], 6);
    assert_eq!(edited["actions"], 2);
    assert!(w.owner("reserve", hold(1)).await.is_err());
    Ok(())
}

#[tokio::test]
async fn agent_authority_and_numeric_inputs_are_bounded() -> anyhow::Result<()> {
    let w = Workspace::new().await?;
    w.owner("budget", policy(10, 2, 2)).await?;
    for amount in [
        json!(-1),
        json!(0),
        json!(1.5),
        json!("5"),
        json!(MAX_SAFE_INTEGER + 1),
    ] {
        let bad = json!({"amount_micros":amount,"label":"invalid"});
        assert_eq!(
            w.call(&w.ada, "reserve", bad).await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
    }
    let charge = w.call(&w.ada, "reserve", hold(5)).await?;
    for (op, body) in [
        ("budget", policy(100, 100, 100)),
        ("workspace", json!({})),
        ("workspace_budget", policy(100, 100, 100)),
        ("pause_all", json!({})),
        ("resume_all", json!({})),
        ("pause", json!({})),
        ("resume", json!({})),
        ("rule", json!({"pattern":"#","topic":"work"})),
        ("settle", receipt(&charge, 0)),
        (
            "reserve",
            json!({"thread":"b","amount_micros":1,"label":"escape"}),
        ),
    ] {
        assert_eq!(
            w.call(&w.ada, op, body).await.unwrap_err().0,
            StatusCode::FORBIDDEN
        );
    }
    let mut wrong = receipt(&charge, 0);
    wrong["thread"] = json!("b");
    assert!(w.owner("settle", wrong).await.is_err());
    assert!(w.owner("settle", receipt(&charge, -1)).await.is_err());
    let b = &w.owner("snapshot", json!({})).await?["budget"];
    assert_eq!(b["reserved_micros"], 5);
    assert_eq!(b["actions"], 1);
    Ok(())
}

#[tokio::test]
async fn newer_settlements_do_not_hide_outstanding_holds() -> anyhow::Result<()> {
    let mut w = Workspace::new().await?;
    w.owner("budget", policy(3, RECENT_SETTLED + 3, 3)).await?;
    let uncertain = w.owner("reserve", hold(1)).await?;
    w.restart().await?;
    let reserved = w.owner("reserve", hold(1)).await?;
    let mut tx = w.pool.begin_with("BEGIN IMMEDIATE").await?;
    for _ in 0..=RECENT_SETTLED {
        let c = reserve(&mut tx, &w.owner, "a", &hold(1)).await?;
        settle(&mut tx, &w.owner, "a", &receipt(&c, 0)).await?;
    }
    let snapshot = snapshot(&mut tx, "a").await?;
    let charges = snapshot["charges"].as_array().unwrap();
    assert!(
        charges
            .iter()
            .any(|c| c["id"] == uncertain["id"] && c["status"] == "uncertain")
    );
    assert!(charges.contains(&reserved));
    assert_eq!(
        charges.iter().filter(|c| c["status"] == "settled").count(),
        RECENT_SETTLED as usize
    );
    Ok(())
}

#[tokio::test]
async fn cross_thread_last_dollar_is_not_duplicated_or_released_by_restart() -> anyhow::Result<()> {
    let mut w = Workspace::new().await?;
    let mut b = policy(20_000_000, 20, 5);
    w.owner("budget", b.clone()).await?;
    b["thread"] = json!("b");
    w.owner("budget", b).await?;
    let spent = w.owner("reserve", hold(6_000_000)).await?;
    w.owner("settle", receipt(&spent, 6_000_000)).await?;
    let pending = w.owner("reserve", hold(3_000_000)).await?;
    assert!(
        w.owner("workspace_budget", policy(8_999_999, 20, 5))
            .await
            .is_err()
    );
    let cap = w
        .owner("workspace_budget", policy(10_000_000, 20, 5))
        .await?;
    assert_eq!(cap["budget"]["actions"], 2);
    let mut other = hold(1_000_000);
    other["thread"] = json!("b");
    let (a, b) = tokio::join!(
        w.call(&w.ada, "reserve", hold(1_000_000)),
        w.owner("reserve", other.clone())
    );
    assert!(matches!(
        (&a, &b),
        (Ok(_), Err(Error(StatusCode::CONFLICT, ..)))
            | (Err(Error(StatusCode::CONFLICT, ..)), Ok(_))
    ));
    w.restart().await?;
    let state = w.owner("workspace", json!({})).await?;
    assert_eq!(state["budget"]["reserved_micros"], 4_000_000);
    assert_eq!(state["budget"]["spent_micros"], 6_000_000);
    assert_eq!(state["active"], 2);
    assert!(
        w.owner("workspace_budget", policy(10_000_000, 20, 1))
            .await
            .is_err()
    );
    assert!(
        w.owner("workspace_budget", policy(10_000_000, 2, 5))
            .await
            .is_err()
    );
    assert!(w.owner("reserve", hold(1)).await.is_err());
    assert!(w.owner("reserve", other.clone()).await.is_err());
    w.owner("pause_all", json!({})).await?;
    w.owner("settle", receipt(&pending, 1_000_000)).await?;
    let changed = w
        .owner("workspace_budget", policy(10_000_000, 20, 2))
        .await?;
    assert_eq!(changed["paused"], true);
    assert!(w.owner("reserve", other.clone()).await.is_err());
    w.owner("resume_all", json!({})).await?;
    w.owner("reserve", other).await?;
    assert!(w.owner("reserve", hold(1)).await.is_err());
    assert!(
        w.call(&w.ada, "snapshot", json!({}))
            .await?
            .get("workspace")
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn pause_and_action_limit_cover_routes_and_workers_in_future_threads() -> anyhow::Result<()> {
    let mut w = Workspace::new().await?;
    w.owner("pause_all", json!({})).await?;
    w.restart().await?;
    let t = w.owner("create_thread", json!({"title":"New"})).await?["id"].clone();
    let mut b = policy(0, 20, 2);
    b["thread"] = t.clone();
    w.owner("budget", b).await?;
    w.owner("worker", json!({"thread":t,"enabled":true}))
        .await?;
    w.owner(
        "send",
        json!({"thread":t,"kind":"request","topic":"agora.brief","body":"Handoff"}),
    )
    .await?;
    w.owner("budget", policy(10, 20, 2)).await?;
    w.owner("rule", json!({"pattern":"#","topic":"review"}))
        .await?;
    w.owner("send", event("paused")).await?;
    assert_eq!(
        w.owner("snapshot", json!({})).await?["budget"]["actions"],
        0
    );
    assert!(crate::worker::step(&w.pool).await?.is_none());
    w.owner("pause", json!({})).await?;
    let mut expired = policy(10, 1, 1);
    expired["expires_at"] = json!(1);
    w.owner("workspace_budget", expired).await?;
    w.owner("resume_all", json!({})).await?;
    assert!(crate::worker::step(&w.pool).await?.is_none());
    w.owner("workspace_budget", policy(10, 1, 1)).await?;
    assert!(w.owner("reserve", hold(1)).await.is_err());
    w.owner("resume", json!({})).await?;
    let (route, worker) = tokio::join!(
        w.owner("send", event("shared")),
        crate::worker::step(&w.pool)
    );
    route?;
    let answered = worker?.is_some();
    let tally = w.owner("workspace", json!({})).await?;
    assert_eq!(tally["budget"]["actions"], 1);
    assert_eq!(
        w.owner("snapshot", json!({})).await?["budget"]["actions"],
        i64::from(!answered)
    );
    assert!(crate::worker::step(&w.pool).await?.is_none());
    assert!(w.owner("reserve", hold(1)).await.is_err());
    Ok(())
}

#[tokio::test]
async fn stale_limits_and_resume_cannot_undo_a_newer_pause() -> anyhow::Result<()> {
    let mut w = Workspace::new().await?;
    for (set, pause, resume) in [
        ("budget", "pause", "resume"),
        ("workspace_budget", "pause_all", "resume_all"),
    ] {
        let mut initial = policy(100, 4, 1);
        initial["expected"] = if set == "budget" {
            json!(0)
        } else {
            w.owner("workspace", json!({})).await?["revision"].clone()
        };
        let saved = w.owner(set, initial.clone()).await?;
        assert_eq!(
            w.owner(set, initial).await.unwrap_err().0,
            StatusCode::CONFLICT
        );
        let mut lowered = policy(20, 2, 1);
        lowered["expected"] = saved["revision"].clone();
        let (one, two) = tokio::join!(w.owner(set, lowered.clone()), w.owner(set, lowered));
        assert!(matches!(
            (one, two),
            (Ok(_), Err(Error(StatusCode::CONFLICT, ..)))
                | (Err(Error(StatusCode::CONFLICT, ..)), Ok(_))
        ));
        let old = w.owner(pause, json!({})).await?;
        let new = w.owner(pause, json!({})).await?;
        w.restart().await?;
        assert_eq!(
            w.owner(resume, json!({"expected":old["revision"]}))
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        assert!(w.owner("reserve", hold(1)).await.is_err());
        w.owner(resume, json!({"expected":new["revision"]})).await?;
        assert!(w.owner("reserve", hold(21)).await.is_err());
    }
    let charge = w.owner("reserve", hold(5)).await?;
    w.owner("settle", receipt(&charge, 4)).await?;
    assert_eq!(
        w.owner("workspace", json!({})).await?["budget"]["spent_micros"],
        4
    );
    Ok(())
}

fn event(nonce: &str) -> Value {
    json!({"nonce":nonce,"topic":"build.done","kind":"event","body":"ready"})
}

#[tokio::test]
async fn routing_is_opt_in_atomic_and_never_recursive() -> anyhow::Result<()> {
    let w = Workspace::new().await?;
    let rule = json!({"pattern":"build.*","topic":"build.review"});
    w.owner("rule", rule.clone()).await?;
    assert!(
        w.owner("rule", json!({"pattern":"#","topic":"build.*"}))
            .await
            .is_err()
    );
    assert_eq!(w.owner("rules", json!({})).await?, json!({"rules":[rule]}));
    w.owner("send", event("unfunded")).await?;
    let mut expired = policy(0, 3, 1);
    expired["expires_at"] = json!(1);
    w.owner("budget", expired).await?;
    w.owner("send", event("expired")).await?;
    w.owner("budget", policy(0, 3, 1)).await?;
    w.owner("pause", json!({})).await?;
    w.owner("send", event("paused")).await?;
    w.owner("resume", json!({})).await?;
    let first = w.call(&w.ada, "send", event("once")).await?;
    assert_eq!(w.call(&w.ada, "send", event("once")).await?, first);
    let disabled = json!({"pattern":"","topic":""});
    w.owner("rule", disabled).await?;
    assert_eq!(w.owner("rules", json!({})).await?, json!({"rules":[]}));
    w.owner("send", event("disabled")).await?;
    let state = w.owner("snapshot", json!({})).await?;
    assert_eq!(state["budget"]["actions"], 1);
    let requests: Vec<_> = state["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["kind"] == "request")
        .collect();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["actor"], "ada");
    assert_eq!(requests[0]["reply_to"], first["id"]);
    assert_eq!(requests[0]["body"], "ready");
    assert_eq!(requests[0]["topic"], "build.review");
    Ok(())
}

#[tokio::test]
async fn a_route_and_a_reservation_compete_for_the_same_last_action() -> anyhow::Result<()> {
    let w = Workspace::new().await?;
    w.owner("budget", policy(10, 1, 2)).await?;
    w.owner("rule", json!({"pattern":"#","topic":"review"}))
        .await?;
    let (reservation, published) = tokio::join!(
        w.call(&w.ada, "reserve", hold(1)),
        w.call(&w.ben, "send", event("race"))
    );
    published?;
    if let Err(e) = &reservation {
        assert_eq!(e.0, StatusCode::CONFLICT);
    }
    w.owner("send", event("after")).await?;
    let state = w.owner("snapshot", json!({})).await?;
    assert_eq!(state["budget"]["actions"], 1);
    let messages = state["messages"].as_array().unwrap();
    assert_eq!(messages.iter().filter(|m| m["kind"] == "event").count(), 2);
    let requests = messages.iter().filter(|m| m["kind"] == "request").count();
    assert_eq!(requests, usize::from(reservation.is_err()));
    assert_eq!(
        state["charges"].as_array().unwrap().len(),
        usize::from(reservation.is_ok())
    );
    Ok(())
}
