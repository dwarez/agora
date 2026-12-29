use super::{App, Message, Result, WebSocket, budget, json, time};
use serde::Serialize;
use sqlx::FromRow;
use std::time::Duration;

#[derive(FromRow, Serialize, PartialEq)]
struct Pending {
    id: String,
    title: String,
    count: i64,
    latest: i64,
}

pub(super) async fn listen(state: &App, stream: &mut WebSocket) -> Result<()> {
    let mut changes = state.updates.subscribe(None);
    let mut previous = None;
    let mut refresh = time::Instant::now();
    loop {
        let current = {
            let mut tx = state.pool.begin().await?;
            let threads: Vec<Pending> = sqlx::query_as(
                "SELECT t.id,t.title,count(*) AS count,max(m.seq) AS latest
                 FROM messages m JOIN threads t ON t.id=m.thread
                 WHERE m.recipient='owner' AND m.status='open'
                 GROUP BY m.thread ORDER BY latest DESC",
            )
            .fetch_all(&mut *tx)
            .await?;
            let blocked = budget::workspace::denial(&mut tx, 0).await?;
            tx.commit().await?;
            (threads, blocked)
        };
        if previous.as_ref() != Some(&current) || time::Instant::now() >= refresh {
            let payload = json!({"threads":current.0,"blocked":current.1});
            let send = stream.send(Message::Text(payload.to_string().into()));
            if !matches!(
                time::timeout(Duration::from_secs(5), send).await,
                Ok(Ok(()))
            ) {
                break;
            }
            previous = Some(current);
            refresh = time::Instant::now() + Duration::from_secs(15);
        }
        tokio::select! {
            _ = changes.changed() => {},
            _ = time::sleep_until(refresh) => {},
            next = stream.recv() => if !matches!(next, Some(Ok(Message::Ping(_) | Message::Pong(_)))) { break },
        }
    }
    Ok(())
}
