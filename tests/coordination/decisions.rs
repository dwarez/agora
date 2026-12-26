use super::*;

#[tokio::test]
async fn old_review_cannot_complete_a_second_lost_claim() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Reviewer", &["qa"]).await;
    let req = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"qa","body":"check"}),
        )
        .await?;
    let id = &req["id"];
    let withdraw = json!({"id":id,"attempt":0,"reason":"obsolete"});
    let first = json!({"id":id,"attempt":1,"action":"requeue"});
    for i in 1..=2 {
        let conn = w.join(&a).await;
        if i == 2 {
            assert!(
                w.call(&a, "claim", json!({"id":id,"connection":conn,"attempt":0}))
                    .await
                    .is_err()
            );
        }
        let current = w
            .call(
                &a,
                "claim",
                json!({"id":id,"connection":conn,"attempt":i-1}),
            )
            .await?;
        assert_eq!(current["attempt"], i);
        assert!(
            w.call(
                &w.owner,
                "withdraw",
                json!({"id":id,"attempt":i,"reason":"stop"})
            )
            .await
            .is_err()
        );
        w.call(&a, "disconnect", json!({"connection":conn})).await?;
        if i == 1 {
            w.call(&w.owner, "resolve", first.clone()).await?;
            assert!(
                w.call(&w.owner, "withdraw", withdraw.clone())
                    .await
                    .is_err()
            );
        }
    }
    for stale in [
        first,
        json!({"id":id,"attempt":1,"action":"complete"}),
        json!({"id":id,"action":"complete"}),
    ] {
        assert!(w.call(&w.owner, "resolve", stale).await.is_err());
    }
    assert_eq!(
        w.call(&w.owner, "queue", json!({})).await?["requests"][0]["attempt"],
        2
    );
    let done = w
        .call(
            &w.owner,
            "resolve",
            json!({"id":id,"attempt":2,"action":"complete"}),
        )
        .await?;
    assert_eq!(done["status"], "acked");
    Ok(())
}

#[tokio::test]
async fn withdrawal_can_only_win_before_a_claim_and_prevents_local_execution() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Agent", &["#"]).await;
    let lease = w.join(&a).await;
    let shared = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"qa","body":"run it"}),
        )
        .await?;
    let args = json!({"id":shared["id"],"attempt":0,"reason":"no longer needed"});
    assert!(w.call(&a, "withdraw", args.clone()).await.is_err());
    let (closed, claimed) = tokio::join!(
        w.call(&w.owner, "withdraw", args),
        w.call(&a, "claim", json!({"id":shared["id"],"connection":lease}))
    );
    assert_ne!(closed.is_ok(), claimed.is_ok());
    if claimed.is_ok() {
        w.call(&a, "ack", json!({"id":shared["id"],"connection":lease}))
            .await?;
    }
    w.call(&w.owner, "worker", json!({"enabled":true})).await?;
    let local = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"agora.brief","body":"wait"}),
        )
        .await?;
    let before = w.call(&w.owner, "snapshot", json!({})).await?;
    assert_eq!(before["worker"]["pending"], 1);
    let after = w
        .call(
            &w.owner,
            "withdraw",
            json!({"id":local["id"],"attempt":0,"reason":"superseded"}),
        )
        .await?;
    assert_eq!(after["status"], "withdrawn");
    assert_eq!(after["withdrawal"], "superseded");
    assert_eq!(after["acks"], json!([]));
    assert!(w.inbox(&a).await.is_empty());
    assert_eq!(
        w.call(&w.owner, "snapshot", json!({})).await?["worker"]["pending"],
        0
    );
    assert_eq!(
        w.call(&w.owner, "queue", json!({})).await?["requests"],
        json!([])
    );
    let late = w.enroll("Late", &["#"]).await;
    assert!(w.inbox(&late).await.is_empty());
    assert!(
        w.call(&a, "claim", json!({"id":local["id"],"connection":lease}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn history_filters_before_limiting_and_never_uses_a_private_cursor() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Agent", &[]).await;
    let outsider = w.enroll("Observer", &[]).await;
    let oldest = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"event","topic":"ci.review","body":"CPU 80%_peak"}),
        )
        .await?;
    let private = w
        .call(
            &a,
            "send",
            json!({"kind":"direct","topic":"ci.review","to":"owner","body":"80%_private"}),
        )
        .await?;
    let latest = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"ci.review","body":"new 80%_job"}),
        )
        .await?;
    for _ in 0..200 {
        w.call(
            &w.owner,
            "send",
            json!({"kind":"event","topic":"noise","body":"8000"}),
        )
        .await?;
    }
    let search = json!({"query":"80%_"});
    assert_eq!(
        w.call(&outsider, "history", search.clone()).await?["messages"],
        json!([oldest, latest])
    );
    assert_eq!(
        w.call(&a, "history", search).await?["messages"],
        json!([oldest, private, latest])
    );
    let filtered = json!({"query":"REVIEW","kind":"event","topic":"ci.review"});
    assert_eq!(
        w.call(&a, "history", filtered).await?["messages"],
        json!([oldest])
    );
    let before = json!({"before":private["id"],"query":"cpu"});
    assert!(w.call(&outsider, "history", before.clone()).await.is_err());
    assert_eq!(
        w.call(&w.owner, "history", before).await?["messages"],
        json!([oldest])
    );
    assert!(
        w.call(&a, "history", json!({"kind":"anything"}))
            .await
            .is_err()
    );
    Ok(())
}
