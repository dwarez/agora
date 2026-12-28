use super::*;

#[tokio::test]
async fn a_visible_leaf_opens_the_family_but_never_a_private_sibling() -> Result<()> {
    let w = World::new().await;
    let agent = w.enroll("Reviewer", &["review.#"]).await;
    let observer = w.enroll("Builder", &[]).await;
    let root = w
        .call(
            &w.owner,
            "send",
            json!({"topic":"build","kind":"event","body":"run"}),
        )
        .await?;
    let task = w
        .call(
            &w.owner,
            "send",
            json!({"topic":"review.test","kind":"request","body":"review","reply_to":root["id"]}),
        )
        .await?;
    let connection = w.join(&agent).await;
    w.call(
        &agent,
        "claim",
        json!({"connection":connection,"id":task["id"]}),
    )
    .await?;
    let child = w
        .call(
            &agent,
            "send",
            json!({"topic":"check","kind":"request","body":"check","reply_to":task["id"]}),
        )
        .await?;
    let receipt = w
        .call(
            &agent,
            "finish",
            json!({"id":task["id"],"body":"private text","connection":connection}),
        )
        .await?;
    let leaf = w.call(&w.owner,"send",json!({"kind":"direct","topic":"feedback","to":agent.id,"reply_to":receipt["reply_id"],"body":"second private text"})).await?;
    let visible = w
        .call(&observer, "trail", json!({"id":child["id"]}))
        .await?;
    assert_eq!(visible["root"], root["id"]);
    assert_eq!(visible["messages"].as_array().unwrap().len(), 3);
    assert_eq!(visible["messages"][1]["status"], "acked");
    assert_eq!(visible["messages"][1]["attempt"], 1);
    assert_eq!(visible["messages"][2]["status"], "open");
    assert_eq!(visible["messages"][2]["depth"], 2);
    assert!(!visible.to_string().contains("private text"));
    for key in [&receipt["reply_id"], &leaf["id"]] {
        assert!(w.call(&observer, "trail", json!({"id":key})).await.is_err());
        assert!(
            w.call(&observer, "trail", json!({"id":root["id"],"after":key}))
                .await
                .is_err()
        );
    }
    let summary = json!({"id":root["id"], "summary":true});
    let public = w.call(&observer, "trail", summary.clone()).await?;
    let private = w.call(&w.owner, "trail", summary).await?;
    assert_eq!(public["summary"]["requests"], 2);
    assert_eq!(public["summary"]["open"], 1);
    assert_eq!(public["summary"]["acknowledged"], 1);
    assert_eq!(public["summary"]["acknowledged_with_visible_reply"], 0);
    assert_eq!(private["summary"]["acknowledged_with_visible_reply"], 1);
    assert!(!private.to_string().contains("private text"));
    assert!(private.get("messages").is_none());
    let full = w.call(&agent, "trail", json!({"id":leaf["id"]})).await?;
    assert_eq!(
        full,
        w.call(&w.owner, "trail", json!({"id":root["id"]})).await?
    );
    assert_eq!(full["messages"][4]["id"], leaf["id"]);
    assert_eq!(full["messages"][4]["depth"], 3);
    assert_eq!(w.inbox(&agent).await[0]["id"], leaf["id"]);
    Ok(())
}

#[tokio::test]
async fn chronological_trail_pages_keep_branches_and_reject_other_roots() -> Result<()> {
    let w = World::new().await;
    let make = async |parent: &Value, n: i64| {
        w.call(
            &w.owner,
            "send",
            json!({"kind":"request","topic":"build","body":format!("test {n}"),"reply_to":parent}),
        )
        .await
    };
    let unrelated = make(&Value::Null, -1).await?;
    let root = make(&Value::Null, 0).await?;
    let mut last = root.clone();
    for n in 1..=42 {
        last = make(if n == 40 { &root["id"] } else { &last["id"] }, n).await?;
    }
    w.call(
        &w.owner,
        "withdraw",
        json!({"id":last["id"],"attempt":0,"reason":"Done elsewhere"}),
    )
    .await?;
    let report = w
        .call(&w.owner, "trail", json!({"id":last["id"],"summary":true}))
        .await?;
    assert_eq!(report["summary"]["requests"], 43);
    assert_eq!(report["summary"]["withdrawn"], 1);
    assert_eq!(report["summary"]["open"], 42);
    assert_eq!(report["summary"]["acknowledged"], 0);
    assert_eq!(report["summary"]["attempts"], 0);
    assert!(
        w.call(
            &w.owner,
            "trail",
            json!({"id":root["id"],"after":last["id"],"summary":true})
        )
        .await
        .is_err()
    );
    let first = w.call(&w.owner, "trail", json!({"id":last["id"]})).await?;
    assert_eq!(first["more"], true);
    assert_eq!(first["messages"][39]["depth"], 39);
    let next = w
        .call(
            &w.owner,
            "trail",
            json!({"id":root["id"],"after":first["messages"][39]["id"]}),
        )
        .await?;
    assert_eq!(next["more"], false);
    assert_eq!(next["messages"][0]["preview"], "test 40");
    assert_eq!(next["messages"][0]["depth"], 1);
    assert_eq!(next["messages"][2]["id"], last["id"]);
    assert_eq!(next["messages"][2]["status"], "withdrawn");
    assert!(
        w.call(
            &w.owner,
            "trail",
            json!({"id":root["id"],"after":unrelated["id"]})
        )
        .await
        .is_err()
    );
    let other = dispatch(
        &w.pool,
        &w.owner,
        "create_thread",
        json!({"nonce":id(),"title":"Unrelated"}),
    )
    .await?;
    assert!(
        dispatch(
            &w.pool,
            &w.owner,
            "trail",
            json!({"thread":other["id"],"id":last["id"]})
        )
        .await
        .is_err()
    );
    Ok(())
}
