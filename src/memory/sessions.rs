use super::*;

pub(super) async fn handle(
    db: &mut Db,
    actor: &Actor,
    scope: Option<&str>,
    op: &str,
    body: &Value,
) -> Result<Value> {
    if op == "memory_sessions" {
        actor.require_owner()?;
        let mut items:Vec<Value>=sqlx::query_scalar("SELECT json_object('session',session,'actor',actor,'created_at',created_at,'bytes',bytes,'items',json(items)) FROM memory_sessions WHERE thread IS ? ORDER BY seq DESC LIMIT 31 OFFSET ?")
            .bind(scope).bind(integer(body,"offset")?.unwrap_or(0)).fetch_all(db).await?;
        let more = items.len() > 30;
        items.truncate(30);
        return Ok(json!({"items":items,"more":more}));
    }
    let thread = scope.ok_or_else(|| Error::bad("Missing thread"))?;
    let session: String =
        sqlx::query_scalar("SELECT session FROM connections WHERE id=? AND actor=?")
            .bind(text(body, "connection", 64)?)
            .bind(&actor.id)
            .fetch_one(&mut *db)
            .await?;
    let bytes = integer(body, "bytes")?
        .filter(|b| (1..=4096).contains(b))
        .ok_or_else(|| Error::bad("Invalid briefing size"))?;
    let ids = body["ids"]
        .as_array()
        .filter(|v| v.len() <= 5)
        .ok_or_else(|| Error::bad("Expected up to five citations"))?;
    let mut items = Vec::with_capacity(ids.len());
    for key in ids {
        let row:Value=sqlx::query_scalar("SELECT json_object('id',id,'revision',revision,'path',key,'reason','Recent shared fact','kind','fact') FROM facts WHERE thread=? AND id=?")
            .bind(thread).bind(key.as_str().ok_or_else(||Error::bad("Invalid fact id"))?).fetch_one(&mut *db).await?;
        items.push(row);
    }
    sqlx::query("INSERT INTO memory_sessions(thread,session,actor,created_at,bytes,items) VALUES(?,?,?,?,?,?)")
        .bind(thread).bind(session).bind(&actor.id).bind(now()).bind(bytes).bind(Json(items)).execute(db).await?;
    Ok(json!({"ok":true}))
}
