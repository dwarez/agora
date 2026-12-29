#[cfg(test)]
mod evaluation;
#[cfg(test)]
mod tests;

use crate::{Db, Error, Result, access::Scope};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Row, Sqlite, sqlite::SqliteRow};
use std::{fmt::Write, future::poll_fn};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Facet {
    Project,
    Person,
    Topic,
}

#[derive(Deserialize)]
struct Filters<'a> {
    query: Option<&'a str>,
    #[serde(default)]
    brief: bool,
    #[serde(default)]
    related: bool,
    #[serde(default)]
    passages: bool,
    #[serde(default)]
    scoped: bool,
    kind: Option<&'a str>,
    day: Option<&'a str>,
    status: Option<&'a str>,
    collection: Option<&'a str>,
    source: Option<&'a str>,
    facet: Option<Facet>,
    backlink: Option<&'a str>,
    limit: Option<i64>,
    offset: Option<i64>,
}

const QUESTION_WORDS: &[&str] = &[
    "a", "an", "the", "what", "who", "when", "where", "which", "why", "how", "many", "much",
    "does", "do", "did", "is", "are", "was", "were", "can", "should", "we", "i", "our", "for",
    "to", "of", "on", "in", "at", "by", "with", "and", "from", "until", "since", "during",
    "before", "after", "about", "will", "would", "could", "have", "has", "had", "be", "been",
];

fn terms(query: &str, question: bool) -> Result<Vec<&str>> {
    if query.len() > 1024 || query.contains('\0') {
        return Err(Error::bad("query must contain at most 1024 bytes of text"));
    }
    let mut words = Vec::new();
    let mut after_how = false;
    for word in query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let measure = after_how
            && [
                "long",
                "often",
                "frequently",
                "far",
                "soon",
                "early",
                "late",
            ]
            .iter()
            .any(|w| word.eq_ignore_ascii_case(w));
        after_how = question && word.eq_ignore_ascii_case("how");
        if measure
            || (question
                && (word == "s" || QUESTION_WORDS.iter().any(|w| word.eq_ignore_ascii_case(w))))
        {
            continue;
        }
        if words.len() == 64 {
            return Err(Error::bad("query must contain at most 64 search terms"));
        }
        words.push(word);
    }
    Ok(words)
}

fn conjunction(words: &[&str]) -> String {
    let mut text = String::new();
    for word in words {
        write!(text, "\"{word}\" ").unwrap();
    }
    text
}

struct Match {
    expression: String,
    coverage: Option<(Vec<String>, usize)>,
}

fn calendar_pair(query: &str, first: &str, second: &str) -> Option<String> {
    let (month, day) = if let Ok(month) = first.parse::<chrono::Month>() {
        (month, second)
    } else {
        (second.parse().ok()?, first)
    };
    if day.len() > 2 {
        return None;
    }
    let day = day.parse::<u32>().ok()?;
    let number = month.number_from_month();
    chrono::NaiveDate::from_ymd_opt(2000, number, day)?;
    let raw = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty());
    if !raw
        .clone()
        .zip(raw.skip(1))
        .any(|pair| pair == (first, second))
    {
        return None;
    }
    let name = month.name();
    let short = &name[..3];
    Some(format!(
        "(path : \"{number:02} {day:02}\" OR \"{name} {day}\" OR \"{day} {name}\" OR \"{short} {day}\" OR \"{day} {short}\" OR \"{first} {second}\")"
    ))
}

impl Match {
    fn strict(words: &[&str]) -> Self {
        Self {
            expression: conjunction(words),
            coverage: None,
        }
    }

    fn passages(query: &str, words: &[&str], candidates: bool) -> Result<Self> {
        if words.len() > 24 {
            return Err(Error::bad(
                "Ask a shorter question (at most 24 content words)",
            ));
        }
        let mut terms = Vec::new();
        let mut anchors = String::new();
        let mut words = words.iter().copied().peekable();
        while let Some(word) = words.next() {
            let term = if let Some(date) = words
                .peek()
                .and_then(|next| calendar_pair(query, word, next))
            {
                words.next();
                write!(anchors, "{date} AND ").unwrap();
                date
            } else {
                if word.chars().any(char::is_numeric)
                    || (!candidates
                        && word.starts_with(char::is_uppercase)
                        && word.chars().skip(1).all(char::is_lowercase)
                        && !query.starts_with(word))
                {
                    write!(anchors, "\"{word}\" AND ").unwrap();
                }
                format!("\"{word}\"")
            };
            if !terms.contains(&term) {
                terms.push(term);
            }
        }
        let expression = format!("{anchors}({})", terms.join(" OR "));
        Ok(Self {
            expression,
            coverage: Some((terms, 1)),
        })
    }

    fn related(query: &str, words: &[&str]) -> Option<Self> {
        if !query.ends_with('?') || !(3..=12).contains(&words.len()) {
            return None;
        }
        let mut start = query.split_whitespace();
        let who = start.next()?.eq_ignore_ascii_case("who") && start.next()? == words[0];
        let (names, rest): (Vec<_>, Vec<_>) = words
            .iter()
            .copied()
            .partition(|word| word.chars().any(|c| c.is_uppercase() || c.is_numeric()));
        if names.is_empty() && words.len() == 3 {
            return who.then(|| Self::strict(&words[1..]));
        }
        if rest.is_empty() {
            return None;
        }
        let minimum = words
            .len()
            .div_ceil(2)
            .max(2)
            .saturating_sub(names.len())
            .max(1);
        let terms: Vec<_> = rest.iter().map(|w| format!("\"{w}\"")).collect();
        let mut expression = conjunction(&names);
        if !names.is_empty() {
            expression.push_str("AND ");
        }
        expression.push('(');
        expression.push_str(&terms.join(" OR "));
        expression.push(')');
        Some(Self {
            expression,
            coverage: Some((terms, minimum)),
        })
    }
}

impl<'a> Filters<'a> {
    fn entry_preview(&self) -> bool {
        self.query.is_none_or(|q| q.trim().is_empty())
            && (self.status.is_some() || self.source.is_some_and(|s| !s.is_empty()))
    }

    fn constraints(&self, sql: &mut QueryBuilder<'a, Sqlite>, document: bool) {
        let field = if document { "d.meta" } else { "value" };
        if let Some(status) = self.status {
            sql.push(" AND json_extract(")
                .push(field)
                .push(",'$.status') = ")
                .push_bind(status);
        }
        if let Some(source) = self.source.filter(|s| !s.is_empty() && s.is_ascii()) {
            sql.push(" AND instr(lower(json_extract(")
                .push(field)
                .push(",'$.source')),lower(")
                .push_bind(source)
                .push(")) > 0");
        }
    }

    fn apply(&self, sql: &mut QueryBuilder<'a, Sqlite>) {
        for (field, value) in [
            ("d.kind", self.kind),
            ("d.collection", self.collection.filter(|_| !self.scoped)),
            ("json_extract(d.meta,'$.day')", self.day),
        ] {
            if let Some(value) = value {
                sql.push(" AND ").push(field).push(" = ").push_bind(value);
            }
        }
        if self.status.is_some() || self.source.is_some_and(|s| !s.is_empty() && s.is_ascii()) {
            sql.push(" AND ((1");
            self.constraints(sql, true);
            sql.push(") OR (d.kind='journal' AND EXISTS (SELECT 1 FROM json_each(d.meta,'$.entries') WHERE type='object'");
            self.constraints(sql, false);
            sql.push(")))");
        }
        if let Some(facet) = &self.facet {
            let name = match facet {
                Facet::Project => "project",
                Facet::Person => "person",
                Facet::Topic => "topic",
            };
            sql.push(" AND (lower(json_extract(d.meta,'$.type')) = ")
                .push_bind(name)
                .push(" OR EXISTS (SELECT 1 FROM json_each(d.meta,'$.tags') WHERE lower(value) = ")
                .push_bind(name)
                .push(")");
            if matches!(facet, Facet::Project) {
                sql.push(" OR json_array_length(d.meta,'$.paths') > 0 OR json_array_length(d.meta,'$.repos') > 0");
            }
            sql.push(")");
        }
        if let Some(path) = self.backlink {
            let stem = match path.rsplit_once('.') {
                Some((stem, ext)) if ext.eq_ignore_ascii_case("md") => stem,
                _ => path,
            };
            let title = stem.rsplit('/').next().unwrap();
            sql.push(" AND EXISTS (SELECT 1 FROM json_each(d.meta,'$.links') WHERE value COLLATE NOCASE IN (")
                .push_bind(stem).push(",").push_bind(stem).push(" || '.md',")
                .push_bind(title).push(",").push_bind(title).push(" || '.md'))");
        }
    }
}

fn summary(row: SqliteRow, meta: Value, filters: &Filters<'_>) -> Result<Value> {
    let thread: Option<&str> = row.try_get("thread")?;
    let actor: &str = row.try_get("actor")?;
    let kind: &str = row.try_get("kind")?;
    let revision: i64 = row.try_get("revision")?;
    let role = if row.try_get::<bool, _>("owner")? {
        "owner"
    } else {
        "agent"
    };
    let selected = if row.try_get::<bool, _>("exact")? {
        "Exact path"
    } else if row.try_get::<i64, _>("title_hits")? > 0 {
        "Path match"
    } else if row.try_get::<bool, _>("reference_hit")? {
        "Reference match"
    } else if filters.query.is_some_and(|q| !q.trim().is_empty()) {
        "Text match"
    } else if filters.backlink.is_some() {
        "Backlink"
    } else {
        "Most recent first"
    };
    let mut excerpt: &str = row.try_get("snippet")?;
    let mut matched = None;
    if kind == "journal" && filters.entry_preview() {
        if let Some((block, entry)) =
            super::journal::preview(excerpt, &meta, filters.status, filters.source)
        {
            excerpt = block;
            matched = Some(entry);
        }
        if let Some((end, _)) = excerpt.char_indices().nth(320) {
            excerpt = &excerpt[..end];
        }
    }
    let mut reason = format!("{selected}, {role} {kind}, current r{revision}");
    if revision > 1 {
        write!(reason, " supersedes r{}", revision - 1).unwrap();
    }
    if row.try_get::<bool, _>("ambiguous")? {
        reason.push_str(", same path in another source; check for conflicts");
    }
    if let Some(entry) = matched {
        write!(reason, ", journal line {}", entry["line"]).unwrap();
    }
    let mut item = json!({
        "id":row.try_get::<&str,_>("id")?, "revision":revision, "kind":kind,
        "path":row.try_get::<&str,_>("path")?, "snippet":excerpt, "reason":reason,
    });
    if thread.is_some() {
        item["thread"] = json!(thread);
        item["thread_title"] = json!(row.try_get::<&str, _>("thread_title")?);
        item["source"] = json!(
            matched
                .and_then(|entry| entry["source"].as_str())
                .or(row.try_get::<Option<&str>, _>("source")?)
        );
    }
    if filters.brief {
        return Ok(item);
    }
    item["thread"] = json!(thread);
    item["actor"] = json!(actor);
    item["created_at"] = json!(row.try_get::<i64, _>("created_at")?);
    item["collection"] = json!(row.try_get::<&str, _>("collection")?);
    if let Some(entry) = matched {
        item["entry"] = entry.clone();
    }
    item["meta"] = meta;
    Ok(item)
}

pub(super) async fn search<'a>(
    db: &mut Db,
    scope: impl Into<Scope<'a>>,
    body: &Value,
) -> Result<Value> {
    let thread = scope.into();
    let filters = Filters::deserialize(body)?;
    let limit = filters.limit.unwrap_or(if filters.brief { 5 } else { 30 });
    let offset = filters.offset.unwrap_or(0);
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(Error::bad(
            "limit must be 1..100 and offset must be nonnegative",
        ));
    }
    let query = filters.query.unwrap_or_default().trim();
    let words = terms(query, filters.passages || query.ends_with('?'))?;
    if filters.passages {
        if words.is_empty() {
            return Ok(json!({"items":[], "more":false, "passages":true}));
        }
        let request = Match::passages(query, &words, filters.scoped)?;
        let mut page = matches(db, thread, &filters, query, request, limit, offset).await?;
        page["passages"] = true.into();
        return Ok(page);
    }
    if !query.is_empty() && words.is_empty() {
        return Ok(json!({"items":[], "more":false}));
    }
    let page = matches(
        db,
        thread,
        &filters,
        query,
        Match::strict(&words),
        limit,
        offset,
    )
    .await?;
    if filters.related
        && page["items"].as_array().is_some_and(Vec::is_empty)
        && let Some(expression) = Match::related(query, &words)
    {
        if offset > 0
            && matches(db, thread, &filters, query, Match::strict(&words), 1, 0).await?["items"][0]
                .is_object()
        {
            return Ok(page);
        }
        let mut partial = matches(db, thread, &filters, query, expression, limit, offset).await?;
        for item in partial["items"].as_array_mut().unwrap() {
            item["reason"] = json!(format!(
                "Partial question match, verify against source. {}",
                item["reason"].as_str().unwrap()
            ));
        }
        return Ok(partial);
    }
    Ok(page)
}

async fn matches(
    db: &mut Db,
    thread: Scope<'_>,
    filters: &Filters<'_>,
    query: &str,
    request: Match,
    limit: i64,
    mut offset: i64,
) -> Result<Value> {
    let mut sql = QueryBuilder::new(
        "WITH visible AS NOT MATERIALIZED (
            SELECT seq,id,revision,path,kind,actor,created_at,collection,meta,thread FROM memory
            WHERE current=1 AND deleted=0 AND ",
    );
    thread.predicate(&mut sql);
    if let Some(collection) = filters.collection.filter(|_| filters.scoped) {
        sql.push(" AND collection=").push_bind(collection);
    }
    if !matches!(thread, Scope::One(None))
        && (!filters.scoped || filters.collection.is_none_or(str::is_empty))
    {
        sql.push(
            " UNION ALL
            SELECT -seq,id,revision,key,'fact',actor,created_at,'',json_object('source',source),thread
            FROM facts WHERE searchable IS NOT NULL AND ",
        );
        thread.predicate(&mut sql);
    }
    let ranked = filters.passages && filters.scoped;
    if let Some((terms, minimum)) = &request.coverage {
        sql.push("), coverage AS (SELECT rowid, count(*) AS hits");
        if ranked {
            sql.push(", sum(weight) AS rarity");
        }
        sql.push(" FROM (");
        for (i, term) in terms.iter().enumerate() {
            if i > 0 {
                sql.push(" UNION ALL ");
            }
            sql.push(if ranked {
                "SELECT memory_fts.rowid AS rowid,1.0/count(*) OVER () AS weight
                 FROM memory_fts JOIN visible v ON v.seq=memory_fts.rowid WHERE memory_fts MATCH "
            } else {
                "SELECT rowid FROM memory_fts WHERE memory_fts MATCH "
            })
            .push_bind(term);
        }
        sql.push(") GROUP BY rowid HAVING count(*) >= ")
            .push_bind(*minimum as i64);
    }
    sql.push(") SELECT d.*, (SELECT title FROM threads WHERE id=d.thread) AS thread_title,
        d.meta->>'$.source' AS source, d.actor IN ('owner','owner:import','owner:import-local') AS owner,
        EXISTS (SELECT 1 FROM visible other WHERE other.path=d.path AND other.seq!=d.seq) AS ambiguous,");
    // SQLite's lower() only folds ASCII; filter other citations before paging in Rust.
    let unicode_source = filters
        .source
        .filter(|s| !s.is_ascii())
        .map(str::to_lowercase);
    if query.is_empty() {
        sql.push("0 AS exact,0 AS title_hits,0 AS reference_hit,coalesce(")
            .push(if filters.entry_preview() {
                "CASE WHEN d.kind='journal' THEN memory_fts.body ELSE substr(memory_fts.body,1,240) END"
            } else { "substr(memory_fts.body,1,240)" })
            .push(",'') AS snippet FROM visible d LEFT JOIN memory_fts ON memory_fts.rowid=d.seq WHERE 1");
    } else {
        sql.push("d.path COLLATE NOCASE = ").push_bind(query).push(" AS exact,
            length(highlight(memory_fts,0,'+',''))-length(d.path) AS title_hits,
            coalesce(length(highlight(memory_fts,2,'+',''))>length(memory_fts.refs),0) AS reference_hit,
            ")
            .push(if filters.passages {
                "CASE WHEN length(memory_fts.body)<=1800 THEN memory_fts.body ELSE
                 substr(memory_fts.body, max(1,instr(memory_fts.body,snippet(memory_fts,1,'','','',64))-700),1800) END"
            } else {
                "substr(snippet(memory_fts,1,'','',' … ',48),1,320)"
            })
            .push(" AS snippet FROM memory_fts JOIN visible d ON d.seq=memory_fts.rowid ");
        if request.coverage.is_some() {
            sql.push("JOIN coverage ON coverage.rowid=d.seq ");
        }
        sql.push("WHERE memory_fts MATCH ")
            .push_bind(request.expression);
        if filters.passages {
            sql.push(" AND length(trim(memory_fts.body)) > 0");
        }
    }
    filters.apply(&mut sql);
    sql.push(" ORDER BY ");
    if request.coverage.is_some() {
        sql.push("coverage.hits DESC, ");
        if ranked {
            sql.push("coverage.rarity DESC, ");
        }
    }
    if !query.is_empty() {
        sql.push(
            "exact DESC, title_hits DESC, CASE WHEN title_hits>0 THEN length(d.path) END,
            owner DESC,
            CASE d.kind WHEN 'policy' THEN 5 WHEN 'preference' THEN 4 WHEN 'guide' THEN 3
                WHEN 'decision' THEN 2 WHEN 'fact' THEN 2 WHEN 'note' THEN 1 ELSE 0 END DESC,",
        );
    }
    sql.push("d.created_at DESC,abs(d.seq) DESC,d.seq DESC");
    if unicode_source.is_none() {
        sql.push(" LIMIT ")
            .push_bind(limit + 1)
            .push(" OFFSET ")
            .push_bind(offset);
    }
    let mut rows = sql.build().fetch(db);
    let mut items = Vec::new();
    let mut more = false;
    while let Some(row) = poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let meta: Value = if filters.brief && unicode_source.is_none() && !filters.entry_preview() {
            Value::Null
        } else {
            row.try_get("meta")?
        };
        if let Some(source) = &unicode_source {
            let matches = |entry: &Value| {
                filters
                    .status
                    .is_none_or(|status| entry["status"] == status)
                    && entry["source"]
                        .as_str()
                        .is_some_and(|s| s.to_lowercase().contains(source))
            };
            if !(matches(&meta)
                || (row.try_get::<&str, _>("kind")? == "journal"
                    && meta["entries"]
                        .as_array()
                        .is_some_and(|entries| entries.iter().any(matches))))
            {
                continue;
            }
            if offset > 0 {
                offset -= 1;
                continue;
            }
        }
        if items.len() == limit as usize {
            more = true;
            break;
        }
        items.push(summary(row, meta, filters)?);
    }
    let mut page = json!({"more": more});
    page["items"] = Value::Array(items);
    Ok(page)
}
