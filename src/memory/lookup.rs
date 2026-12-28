use super::{Db, Error, Result, search};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Connection;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Search {
        query: String,
        #[serde(default)]
        offset: u32,
    },
    Get {
        id: String,
        revision: u64,
        #[serde(default)]
        offset: u32,
    },
}

pub async fn lookup(db: &mut Db, pin: &str, collection: &str, input: Value) -> Result<Value> {
    let (policy, version) = pin
        .split_once('@')
        .ok_or_else(|| Error::bad("Pin a current owner policy"))?;
    let version = version
        .parse::<i64>()
        .map_err(|_| Error::bad("Invalid policy version"))?;
    if collection.trim().is_empty() || collection.len() > 64 {
        return Err(Error::bad("Expected an approved collection"));
    }
    let request: Request =
        serde_json::from_value(input).map_err(|_| Error::bad("Invalid private memory request"))?;
    let mut tx = db.begin().await?;
    let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM memory WHERE id=? AND revision=? AND actor='owner' AND kind='policy' AND current=1 AND deleted=0 AND collection='' AND thread IS NULL)")
        .bind(policy).bind(version).fetch_one(&mut *tx).await?;
    if !active {
        return Err(Error::forbidden(
            "Owner policy changed. Relaunch with a current pin",
        ));
    }
    let result = match request {
        Request::Search { query, offset } => search::search(
            &mut tx,
            None,
            &json!({"query":query,"collection":collection,"limit":5,"brief":true,"offset":offset}),
        )
        .await?,
        Request::Get {
            id,
            revision,
            offset,
        } => {
            let (path,kind,mut body): (String,String,String) = sqlx::query_as("SELECT path,kind,substr(body,?,2001) FROM memory WHERE id=? AND revision=? AND collection=? AND current=1 AND deleted=0 AND thread IS NULL AND kind!='attachment'")
                .bind(i64::from(offset)+1).bind(&id).bind(i64::try_from(revision).map_err(|_|Error::bad("Invalid revision"))?).bind(collection)
                .fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("No current text at that citation in the approved collection"))?;
            let next = body.char_indices().nth(2000).map(|(i, _)| i);
            if let Some(end) = next {
                body.truncate(end);
            }
            json!({"path":path,"kind":kind,"id":id,"revision":revision,"offset":offset,"body":body,"next":next.map(|_|u64::from(offset)+2000)})
        }
    };
    tx.commit().await?;
    Ok(result)
}
