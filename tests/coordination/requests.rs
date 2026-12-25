use super::*;

#[tokio::test]
async fn queue_explains_blockers_and_does_not_depend_on_the_history_window() -> Result<()> {
    let w = World::new().await;
    let create = |topic: &'static str| {
        w.call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":topic,"body":"check this"}),
        )
    };
    let agent = w.enroll("Reviewer", &["qa.*"]).await;
    let request = create("qa.job").await?;
    let unmatched = create("doc.job").await?;
    w.call(&w.owner, "worker", json!({"enabled":true})).await?;
    create("agora.brief").await?;
    let page = w.call(&w.owner, "queue", json!({})).await?;
    assert_eq!(
        page["counts"],
        json!({"unmatched":1,"local":1,"offline":1,"ready":0,"claimed":0,"uncertain":0})
    );
    assert_eq!(page["requests"][1]["id"], unmatched["id"]);
    let lease = w.join(&agent).await;
    let ready = w
        .call(&agent, "queue", json!({"state":"ready","topic":"qa.job"}))
        .await?;
    assert_eq!(ready["requests"][0]["id"], request["id"]);
    assert_eq!(ready["requests"][0]["online"], 1);
    assert_eq!(ready["counts"]["local"], 0);
    w.call(
        &agent,
        "claim",
        json!({"id":request["id"],"connection":lease}),
    )
    .await?;
    assert_eq!(
        w.call(&w.owner, "queue", json!({})).await?["counts"]["claimed"],
        1
    );
    w.call(&w.owner, "revoke", json!({"agent":agent.id}))
        .await?;
    let uncertain = w
        .call(&w.owner, "queue", json!({"state":"uncertain"}))
        .await?;
    assert_eq!(uncertain["requests"][0]["claimed_by"], agent.id);
    assert_eq!(uncertain["requests"][0]["subscribers"], 0);
    w.call(
        &w.owner,
        "resolve",
        json!({"id":request["id"],"action":"requeue","attempt":1}),
    )
    .await?;
    for _ in 0..39 {
        create("doc.job").await?;
    }
    let first = w
        .call(&w.owner, "queue", json!({"state":"unmatched"}))
        .await?;
    assert_eq!(first["counts"]["unmatched"], 41);
    assert_eq!(first["requests"][0]["id"], request["id"]);
    assert_eq!(first["more"], true);
    let last = w
        .call(
            &w.owner,
            "queue",
            json!({"state":"unmatched","after":first["requests"][39]["id"]}),
        )
        .await?;
    assert_eq!(last["requests"].as_array().unwrap().len(), 1);
    assert_eq!(last["more"], false);
    assert!(
        w.call(&w.owner, "queue", json!({"state":"acked"}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn finish_is_atomic_private_and_deduplicated() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Reviewer", &["qa.#"]).await;
    let b = w.enroll("Observer", &["qa.#"]).await;
    let leader = w.enroll("Leader", &[]).await;
    let request = w
        .call(
            &leader,
            "send",
            json!({"kind":"request","topic":"qa","body":"check"}),
        )
        .await?;
    let lease = w.join(&a).await;
    let other = w.join(&b).await;
    let key = &request["id"];
    w.call(&a, "claim", json!({"id":key,"connection":lease}))
        .await?;
    let action = json!({"id":key,"connection":lease,"body":"private result","nonce":id()});
    assert!(
        w.call(
            &b,
            "finish",
            json!({"id":key,"connection":other,"body":"not my job"})
        )
        .await
        .is_err()
    );
    assert!(
        w.call(
            &a,
            "finish",
            json!({"id":key,"connection":lease,"body":"  "})
        )
        .await
        .is_err()
    );
    assert!(w.inbox(&leader).await.is_empty());
    assert_eq!(w.inbox(&a).await[0]["status"], "claimed");
    let (one, two) = tokio::join!(
        w.call(&a, "finish", action.clone()),
        w.call(&a, "finish", action)
    );
    let result = one?;
    assert_eq!(result, two?);
    assert_eq!(result["status"], "acked");
    assert!(w.inbox(&a).await.is_empty());
    let inbox = w.inbox(&leader).await;
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0]["body"], "private result");
    assert_eq!(inbox[0]["reply_to"], *key);
    assert_eq!(inbox[0]["id"], result["reply_id"]);
    assert_eq!(
        w.call(&b, "message", json!({"id":key})).await?["replies"],
        json!([])
    );
    assert!(
        !w.call(&b, "journal", json!({}))
            .await?
            .to_string()
            .contains("private result")
    );
    assert!(
        w.call(
            &a,
            "finish",
            json!({"id":key,"connection":lease,"body":"duplicate"})
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn revoked_recipient_rolls_back_completion_and_lost_lease_cannot_finish() -> Result<()> {
    let w = World::new().await;
    let sender = w.enroll("Sender", &[]).await;
    let a = w.enroll("A", &["#"]).await;
    let lease = w.join(&a).await;
    let req = w
        .call(
            &sender,
            "send",
            json!({"kind":"request","topic":"test","body":"check"}),
        )
        .await?;
    let claim = json!({"id":req["id"],"connection":lease});
    w.call(&a, "claim", claim.clone()).await?;
    w.call(&w.owner, "revoke", json!({"agent":sender.id}))
        .await?;
    let mut finish = claim;
    finish["body"] = json!("would be orphaned");
    assert!(w.call(&a, "finish", finish.clone()).await.is_err());
    assert_eq!(w.inbox(&a).await[0]["status"], "claimed");
    w.call(&a, "disconnect", json!({"connection":lease}))
        .await?;
    assert!(w.call(&a, "finish", finish).await.is_err());
    let side = w.call(&w.owner, "message", json!({"id":req["id"]})).await?;
    assert_eq!(side["message"]["status"], "uncertain");
    assert_eq!(side["replies"], json!([]));
    Ok(())
}

#[tokio::test]
async fn inbox_pages_survive_ack_without_exposing_private_cursors() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("A", &[]).await;
    let b = w.enroll("B", &[]).await;
    for i in 0..201 {
        w.call(
            &w.owner,
            "send",
            json!({"kind":"direct","topic":"qa","body":format!("message {i}"),"to":a.id}),
        )
        .await?;
    }
    let first = w.call(&a, "inbox", json!({})).await?;
    assert_eq!(first["more"], true);
    let cursor = &first["messages"][199]["id"];
    w.call(&a, "ack", json!({"id":cursor})).await?;
    let last = w.call(&a, "inbox", json!({"after":cursor})).await?;
    assert_eq!(last["messages"][0]["body"], "message 200");
    assert_eq!(last["more"], false);
    let id = &last["messages"][0]["id"];
    assert_eq!(w.call(&a, "inbox", json!({"id":id})).await?, last);
    assert_eq!(
        w.call(&b, "inbox", json!({"id":id})).await?["messages"],
        json!([])
    );
    assert!(w.call(&b, "inbox", json!({"after":cursor})).await.is_err());
    assert!(w.call(&b, "queue", json!({"after":cursor})).await.is_err());
    assert_eq!(w.inbox(&a).await.len(), 200);
    Ok(())
}
