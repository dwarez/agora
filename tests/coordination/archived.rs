use super::*;

#[tokio::test]
async fn archived_deliveries_belong_to_the_acknowledger_not_the_thread() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Reviewer", &["review"]).await;
    let b = w.enroll("Builder", &["review"]).await;
    let event = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"event","topic":"review","body":"ready"}),
        )
        .await?;
    let dm = w
        .call(
            &a,
            "send",
            json!({"kind":"direct","topic":"review","body":"finished","to":"owner"}),
        )
        .await?;
    let outgoing = w
        .call(
            &w.owner,
            "send",
            json!({"kind":"direct","topic":"review","body":"thanks","to":b.id}),
        )
        .await?;
    let archive = async |actor: &Actor| -> Result<Value> {
        Ok(w.call(actor, "history", json!({"archived":true})).await?["messages"].take())
    };
    assert_eq!(archive(&w.owner).await?, json!([]));
    for (actor, message) in [(&a, &event), (&b, &outgoing), (&w.owner, &dm)] {
        let acknowledged = w.call(actor, "ack", json!({"id":message["id"]})).await?;
        assert_eq!(archive(actor).await?, json!([acknowledged]));
    }
    assert_eq!(w.inbox(&b).await[0]["id"], event["id"]);
    assert!(w.inbox(&w.owner).await.is_empty());
    assert_eq!(archive(&w.owner).await?[0]["body"], "finished");
    assert!(
        w.call(&a, "history", json!({"archived":"yes"}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn archived_history_filters_before_paging_and_preserves_pending_mail() -> Result<()> {
    let w = World::new().await;
    let a = w.enroll("Reviewer", &[]).await;
    for n in 0..202 {
        let msg = w
            .call(
                &a,
                "send",
                json!({"kind":"direct","topic":"review","body":format!("Result {n}"),"to":"owner"}),
            )
            .await?;
        if n != 201 {
            w.call(&w.owner, "ack", json!({"id":msg["id"]})).await?;
        }
    }
    let first = w
        .call(&w.owner, "history", json!({"archived":true}))
        .await?;
    assert_eq!(first["messages"][0]["body"], "Result 1");
    assert_eq!(first["messages"][199]["body"], "Result 200");
    let older = w
        .call(
            &w.owner,
            "history",
            json!({"archived":true,"before":first["messages"][0]["id"]}),
        )
        .await?;
    let found = w
        .call(
            &w.owner,
            "history",
            json!({"archived":true,"query":"result 0"}),
        )
        .await?;
    assert_eq!(older, found);
    assert_eq!(found["messages"][0]["body"], "Result 0");
    assert_eq!(w.inbox(&w.owner).await[0]["body"], "Result 201");
    Ok(())
}
