use super::*;

pub(super) async fn apply(
    db: &mut Db,
    actor: &Actor,
    op: &str,
    body: &Value,
    message: &Message,
) -> Result<()> {
    actor.require_owner()?;
    if message.kind != "request" {
        return Err(Error::bad("Expected a request"));
    }
    let attempt = body["attempt"]
        .as_i64()
        .ok_or_else(|| Error::bad("Supply the attempt number you reviewed"))?;
    if attempt != message.attempt {
        return Err(Error::conflict(
            "This request has a newer claim. Review the current attempt first.",
        ));
    }
    let (kind, outcome) = if op == "withdraw" {
        if message.status != "open" {
            return Err(Error::conflict(
                "Only unclaimed open requests can be withdrawn",
            ));
        }
        let reason = text(body, "reason", 512)?;
        sqlx::query("UPDATE local_runs SET status='released' WHERE status='queued' AND request=(SELECT seq FROM messages WHERE id=?)")
            .bind(&message.id).execute(&mut *db).await?;
        sqlx::query("UPDATE messages SET status='acked',withdrawal=? WHERE id=?")
            .bind(reason)
            .bind(&message.id)
            .execute(&mut *db)
            .await?;
        ("request.withdrawn", reason)
    } else {
        if message.status != "uncertain" {
            return Err(Error::conflict("Only uncertain claims need resolution"));
        }
        let action = text(body, "action", 16)?;
        let query = match action {
            "requeue" => "UPDATE messages SET status='open',claimed_by=NULL WHERE id=?",
            "complete" => "UPDATE messages SET status='acked' WHERE id=?",
            _ => return Err(Error::bad("Expected requeue or complete")),
        };
        sqlx::query(query)
            .bind(&message.id)
            .execute(&mut *db)
            .await?;
        ("request.resolved", action)
    };
    record(
        db,
        &message.thread,
        &actor.id,
        kind,
        &format!(
            "{} [{}] attempt {attempt}: {outcome}",
            message.topic, message.id
        ),
    )
    .await
}
