use super::{Db, Error, Result, search};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Connection;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Journal {
        day: Option<String>,
        source: Option<String>,
        #[serde(default)]
        structured: bool,
        #[serde(default)]
        offset: u32,
    },
    Search {
        query: String,
        #[serde(default)]
        question: bool,
        #[serde(default)]
        offset: u32,
    },
    Get {
        id: String,
        revision: u64,
        #[serde(default)]
        offset: u32,
        focus: Option<Vec<String>>,
    },
}

fn focused(body: &str, terms: &[String]) -> Result<Value> {
    if !(1..=6).contains(&terms.len()) || terms.iter().any(|t| t.trim().is_empty() || t.len() > 80)
    {
        return Err(Error::bad(
            "Supply 1 to 6 nonempty terms of at most 80 bytes each",
        ));
    }
    let mut keys: Vec<_> = terms.iter().map(|t| t.trim().to_lowercase()).collect();
    keys.sort_unstable();
    keys.dedup();
    let mut best: Vec<(usize, usize, &str, usize)> = Vec::with_capacity(3);
    let mut lower = String::new();
    for (number, line) in body.lines().enumerate() {
        lower.clear();
        lower.extend(line.chars().flat_map(char::to_lowercase));
        let mut hits = 0;
        let mut first = usize::MAX;
        for key in &keys {
            if let Some(at) = lower.find(key) {
                hits += 1;
                first = first.min(at);
            }
        }
        if hits == 0 {
            continue;
        }
        let pos = best.partition_point(|&(score, ..)| score >= hits);
        if pos < 3 {
            if best.len() == 3 {
                best.pop();
            }
            best.insert(pos, (hits, number + 1, line, first));
        }
    }
    let excerpts: Vec<_> = best
        .into_iter()
        .map(|(_, number, line, first)| {
            let start = line
                .char_indices()
                .scan(0, |bytes, (at, c)| {
                    *bytes += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                    Some((at, *bytes))
                })
                .find(|&(_, end)| end > first)
                .map_or(0, |(at, _)| at);
            let from = line[..start]
                .char_indices()
                .rev()
                .nth(159)
                .map_or(0, |(i, _)| i);
            let text = &line[from..];
            let end = text.char_indices().nth(640).map_or(text.len(), |(i, _)| i);
            json!({"line":number,"text":&text[..end],"truncated":from>0 || end<text.len()})
        })
        .collect();
    Ok(Value::Array(excerpts))
}

pub(super) async fn check(db: &mut Db, pin: &str, collection: &str) -> Result<()> {
    if collection.trim().is_empty() || collection.len() > 64 {
        return Err(Error::bad("Expected an approved collection"));
    }
    if pin.len() > 128 || pin.matches(',').count() > 1 {
        return Err(Error::bad(
            "Expected a base policy and at most one specialist",
        ));
    }
    for part in pin.split(',') {
        let (policy, version) = part
            .split_once('@')
            .ok_or_else(|| Error::bad("Pin a current owner policy"))?;
        let version = version
            .parse::<i64>()
            .map_err(|_| Error::bad("Invalid policy version"))?;
        let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM memory WHERE id=? AND revision=? AND actor='owner' AND kind='policy' AND current=1 AND deleted=0 AND collection='' AND thread IS NULL)")
            .bind(policy).bind(version).fetch_one(&mut *db).await?;
        if !active {
            return Err(Error::forbidden(
                "Owner policy changed. Relaunch with a current pin",
            ));
        }
    }
    Ok(())
}

pub async fn lookup(db: &mut Db, pin: &str, collection: &str, input: Value) -> Result<Value> {
    let request: Request =
        serde_json::from_value(input).map_err(|_| Error::bad("Invalid private memory request"))?;
    let mut tx = db.begin().await?;
    check(&mut tx, pin, collection).await?;
    let result = match request {
        Request::Journal {
            day,
            source,
            offset,
            structured,
        } => {
            super::journal::recall(
                &mut tx,
                collection,
                day.as_deref(),
                source.as_deref(),
                offset,
                structured,
            )
            .await?
        }
        Request::Search {
            query,
            offset,
            question,
        } => {
            let mut page = search::search(
                &mut tx,
                None,
                &json!({"query":query,"collection":collection,"limit":5,"brief":true,"offset":offset,"passages":question,"scoped":true}),
            )
            .await?;
            if question {
                page["warning"] = json!(
                    "Candidate passages only. Answer only from explicit support, cite the matching id and revision, otherwise abstain."
                );
            }
            page
        }
        Request::Get {
            id,
            revision,
            offset,
            focus: Some(terms),
        } => {
            if offset != 0 {
                return Err(Error::bad("Use focus or offset, not both"));
            }
            let (path,kind,body): (String,String,String) = sqlx::query_as("SELECT path,kind,body FROM memory WHERE id=? AND revision=? AND collection=? AND current=1 AND deleted=0 AND thread IS NULL AND kind!='attachment'")
                .bind(&id).bind(i64::try_from(revision).map_err(|_|Error::bad("Invalid revision"))?).bind(collection)
                .fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("No current text at that citation in the approved collection"))?;
            json!({"path":path,"kind":kind,"id":id,"revision":revision,"excerpts":focused(&body,&terms)?})
        }
        Request::Get {
            id,
            revision,
            offset,
            focus: None,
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
