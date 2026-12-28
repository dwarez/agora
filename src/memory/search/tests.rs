use super::search;
use crate::{
    Actor, Db, knowledge,
    memory::{Document, append},
};
use serde_json::{Value, json};
use sqlx::{Connection, types::Json};

pub(super) async fn setup() -> anyhow::Result<Db> {
    let mut db = Db::connect("sqlite::memory:").await?;
    crate::apply_schemas(&mut db, 0..crate::SCHEMAS.len()).await?;
    sqlx::raw_sql(
        "INSERT INTO threads VALUES('north','North',1),('south','South',1);
        INSERT INTO actors(id,name,thread) VALUES('ada','Ada','north');",
    )
    .execute(&mut db)
    .await?;
    Ok(db)
}

pub(super) async fn remember(db: &mut Db, thread: &str, fact: Value) -> crate::Result<Value> {
    let owner = Actor {
        id: "owner".into(),
        name: "You".into(),
        thread: None,
    };
    knowledge::handle(db, &owner, thread, "remember", &fact).await
}

#[tokio::test]
async fn current_heads_only_even_when_old_text_would_win() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let north = Some("north");
    let mut doc = Document::new(
        "Checklist.md".into(),
        "decision".into(),
        "water forbidden".into(),
    );
    doc.meta = Json(json!({"aliases":["forbidden"],"source":"forbidden"}));
    append(&mut db, None, &doc).await?;
    doc.thread = Some("south".into());
    append(&mut db, None, &doc).await?;
    doc.thread = Some("north".into());
    let old = append(&mut db, None, &doc).await?;
    doc.body = "water restored".into();
    doc.meta = Json(json!({"aliases":["aqueduct"]}));
    let current = append(&mut db, Some(&old), &doc).await?;
    for scope in ["north", "south"] {
        remember(
            &mut db,
            scope,
            json!({"key":"supply","value":"water forbidden","source":"forbidden"}),
        )
        .await?;
    }
    let fact = remember(
        &mut db,
        "north",
        json!({"key":"supply","value":"water safe","source":"Inspection Über_50%_A","expected":1}),
    )
    .await?;
    for query in [json!({}), json!({"query":"water"})] {
        let page = search(&mut db, north, &query).await?;
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert!(!page.to_string().contains("forbidden"));
        assert!(!page.to_string().contains("conflict"));
        assert!(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["thread"] == "north"
                    && item["revision"] == 2
                    && item["reason"].as_str().unwrap().contains("supersedes r1"))
        );
    }
    let page = search(
        &mut db,
        north,
        &json!({"query":"inspection","source":"über_50%_a"}),
    )
    .await?;
    assert_eq!(page["items"][0]["id"], fact["id"]);
    assert_eq!(page["items"][0]["snippet"], "water safe");
    assert_eq!(page["items"][0]["meta"]["source"], "Inspection Über_50%_A");
    assert_eq!(
        search(&mut db, None, &json!({"kind":"fact"})).await?["items"],
        json!([])
    );
    assert_eq!(
        search(&mut db, north, &json!({"query":"forbidden"})).await?["items"],
        json!([])
    );
    assert_eq!(
        search(&mut db, north, &json!({"query":"aqueduct"})).await?["items"][0]["id"],
        current.id
    );
    doc.deleted = true;
    append(&mut db, Some(&current), &doc).await?;
    assert_eq!(
        search(&mut db, north, &json!({"query":"aqueduct"})).await?["items"],
        json!([])
    );
    assert_eq!(
        search(&mut db, north, &json!({"kind":"decision"})).await?["items"],
        json!([])
    );
    Ok(())
}

#[tokio::test]
async fn exact_paths_then_authority_with_bounded_plain_text_excerpts() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let north = Some("north");
    let mut doc = Document::new(
        "Manual.md".into(),
        "guide".into(),
        format!("{}Café bridge reopened", "météo ".repeat(2000)),
    );
    doc.thread = Some("north".into());
    append(&mut db, None, &doc).await?;
    doc.path = "Update.md".into();
    doc.kind = "journal".into();
    doc.body = "Cafe bridge closing".into();
    append(&mut db, None, &doc).await?;
    doc.path = "Agent.md".into();
    doc.kind = "guide".into();
    doc.actor = "ada".into();
    append(&mut db, None, &doc).await?;
    doc.path = "Cafe bridge.md".into();
    append(&mut db, None, &doc).await?;
    let page = search(&mut db, north, &json!({"query":"cafe bridge","limit":2})).await?;
    assert_eq!(page["items"][0]["path"], "Cafe bridge.md");
    assert_eq!(page["items"][1]["path"], "Manual.md");
    let snippet = page["items"][1]["snippet"].as_str().unwrap();
    assert!(snippet.contains("Café bridge reopened") && snippet.chars().count() <= 320);
    assert_eq!(page["more"], true);
    let next = search(
        &mut db,
        north,
        &json!({"query":"cafe bridge","offset":2,"limit":2}),
    )
    .await?;
    assert_eq!(next["items"][0]["path"], "Update.md");
    assert_eq!(next["items"][1]["path"], "Agent.md");
    assert_eq!(next["more"], false);
    for q in [
        "\" * ()",
        "cafe OR unknown",
        "bridge NEAR(cafe)",
        "path:Manual",
    ] {
        assert_eq!(
            search(&mut db, north, &json!({"query":q})).await?["items"],
            json!([])
        );
    }
    Ok(())
}

#[tokio::test]
async fn journal_filters_include_earlier_entries_and_imported_owners() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let mut doc = Document::new("Daily.md".into(), "journal".into(), "shift report".into());
    doc.actor = "owner:import-local".into();
    doc.meta = Json(
        json!({"entries":[{"status":"blocked","source":"Überprüfung: Test 17"},{"status":"done","source":"Incident B"}]}),
    );
    append(&mut db, None, &doc).await?;
    for (status, source) in [("done", "überprüfung"), ("blocked", "incident")] {
        assert_eq!(
            search(&mut db, None, &json!({"status":status,"source":source})).await?["items"],
            json!([])
        );
    }
    for (status, source) in [
        ("blocked", "überprüfung"),
        ("blocked", "tEst 17"),
        ("done", "INCIDENT B"),
    ] {
        let page = search(
            &mut db,
            None,
            &json!({"query":"shift","status":status,"source":source}),
        )
        .await?;
        assert_eq!(page["items"][0]["path"], "Daily.md");
        assert!(
            page["items"][0]["reason"]
                .as_str()
                .unwrap()
                .contains("owner journal")
        );
    }
    assert_eq!(
        search(&mut db, None, &json!({"status":"open"})).await?["items"],
        json!([])
    );
    Ok(())
}

#[tokio::test]
async fn question_modifiers_do_not_hide_evidence_or_relax_literal_searches() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let doc = Document::new(
        "Roster.md".into(),
        "note".into(),
        "Long Beach supervisors rotate weekly.".into(),
    );
    append(&mut db, None, &doc).await?;
    for q in [
        "How frequently do Long Beach supervisors rotate?",
        "How long before supervisors rotate?",
    ] {
        let answers = search(&mut db, None, &json!({"query":q})).await?;
        assert_eq!(answers["items"][0]["path"], "Roster.md");
    }
    for q in ["frequently rotate", "Where is Short Beach?", "How often?"] {
        assert_eq!(
            search(&mut db, None, &json!({"query":q})).await?["items"],
            json!([])
        );
    }
    Ok(())
}

#[tokio::test]
async fn question_fallback_keeps_scope_names_and_pagination() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let mut doc = Document::new(
        "Coast.md".into(),
        "decision".into(),
        "Coast pump inspections: Rina".into(),
    );
    append(&mut db, None, &doc).await?;
    doc.thread = Some("south".into());
    doc.body = "Evan schedules Coast pump inspections".into();
    append(&mut db, None, &doc).await?;
    let query = "Who schedules Coast pump inspections?";
    assert_eq!(
        search(&mut db, None, &json!({"query":query})).await?["items"],
        json!([])
    );
    let page = search(
        &mut db,
        None,
        &json!({"query":query,"related":true,"brief":true}),
    )
    .await?;
    assert!(page["items"][0].get("meta").is_none());
    assert_eq!(page["items"][0]["snippet"], "Coast pump inspections: Rina");
    assert!(
        page["items"][0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("Partial")
    );
    for q in [
        "Who schedules Coast II pump inspections?",
        "Who schedules Coast 2 pump inspections?",
        "schedules Coast pump inspections",
    ] {
        assert_eq!(
            search(&mut db, None, &json!({"query":q,"related":true})).await?["items"],
            json!([])
        );
    }
    doc.thread = None;
    doc.path = "Signups.md".into();
    append(&mut db, None, &doc).await?;
    let exact = search(
        &mut db,
        None,
        &json!({"query":query,"limit":1,"related":true}),
    )
    .await?;
    assert_eq!(exact["items"][0]["path"], "Signups.md");
    assert_eq!(
        search(
            &mut db,
            None,
            &json!({"query":query,"offset":1,"related":true})
        )
        .await?["items"],
        json!([])
    );
    Ok(())
}

#[tokio::test]
async fn passage_candidates_respect_scope_revisions_and_specific_identifiers() -> anyhow::Result<()>
{
    let mut db = setup().await?;
    let mut doc = Document::new(
        "Manual.md".into(),
        "decision".into(),
        "Kite 12 export button on the left".into(),
    );
    append(&mut db, None, &doc).await?;
    doc.thread = Some("south".into());
    append(&mut db, None, &doc).await?;
    doc.thread = Some("north".into());
    let old = append(&mut db, None, &doc).await?;
    doc.body = format!(
        "{} Kite 12 downloads are in the toolbar.",
        "background ".repeat(1200)
    );
    let current = append(&mut db, Some(&old), &doc).await?;
    remember(
        &mut db,
        "north",
        json!({"key":"old.release","value":"Kite 2 export button is hidden"}),
    )
    .await?;
    let ask = |query: &str| json!({"query":query,"passages":true,"brief":true});
    let found = search(
        &mut db,
        Some("north"),
        &ask("Where is the Kite 12 export button"),
    )
    .await?;
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    let item = &found["items"][0];
    assert_eq!(item["id"], current.id);
    assert_eq!(item["revision"], 2);
    assert!(item["snippet"].as_str().unwrap().contains("toolbar"));
    for question in [
        "",
        "How long?",
        "Where is the Kite 11 button?",
        "Does Flint 12 export?",
    ] {
        assert_eq!(
            search(&mut db, Some("north"), &ask(question)).await?["items"],
            json!([])
        );
    }
    Ok(())
}

#[tokio::test]
async fn private_ranking_and_conflict_hints_ignore_unapproved_documents() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let mut doc = Document::new("Cloud.md".into(), "note".into(), "Nimbus latency".into());
    doc.collection = "approved".into();
    append(&mut db, None, &doc).await?;
    doc.body = "Aurora latency".into();
    for path in ["Sky.md", "Times.md"] {
        doc.path = path.into();
        append(&mut db, None, &doc).await?;
    }
    let request = json!({"query":"Nimbus Aurora latency?", "passages":true, "scoped":true, "brief":true,"collection":"approved"});
    let before = search(&mut db, None, &request).await?;
    assert_eq!(before["items"][0]["path"], "Cloud.md");
    doc.collection = "unrelated".into();
    doc.body = "Nimbus latency".into();
    doc.path = "Cloud.md".into();
    append(&mut db, None, &doc).await?;
    doc.thread = Some("south".into());
    doc.collection.clear();
    for n in 0..6 {
        doc.path = format!("More {n}.md");
        append(&mut db, None, &doc).await?;
    }
    assert_eq!(search(&mut db, None, &request).await?, before);
    Ok(())
}

#[tokio::test]
async fn reader_candidates_tolerate_capitalized_prose_but_keep_numeric_constraints()
-> anyhow::Result<()> {
    let mut db = setup().await?;
    let doc = Document::new(
        "Guide.md".into(),
        "guide".into(),
        "Mistral 81 supports rolling deployments.".into(),
    );
    append(&mut db, None, &doc).await?;
    let question = |q: &str| json!({"query": q, "passages": true, "scoped": true});
    let q = "I use Mistral 81. Must upgrades require downtime?";
    let page = search(&mut db, None, &question(q)).await?;
    assert_eq!(page["items"][0]["snippet"], doc.body);
    let absent = search(&mut db, None, &question("Can I upgrade Mistral 82?")).await?;
    assert_eq!(absent["items"], json!([]));
    Ok(())
}

#[tokio::test]
async fn date_questions_match_iso_paths_without_crossing_days_or_relaxing_strict_search()
-> anyhow::Result<()> {
    let mut db = setup().await?;
    for (date, body) in [
        ("2026-10-01", "Moved the queue."),
        ("2026-01-10", "Deleted the queue."),
        ("2026-10-11", "Reverted the queue."),
    ] {
        let doc = Document::new(format!("Daily/{date}.md"), "journal".into(), body.into());
        append(&mut db, None, &doc).await?;
    }
    for query in [
        "Where did the October 1 queue go?",
        "What changed on 1 Oct 2026?",
    ] {
        let page = search(&mut db, None, &json!({"query":query,"passages":true})).await?;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["snippet"], "Moved the queue.");
        assert_eq!(
            search(&mut db, None, &json!({"query":query})).await?["items"],
            json!([])
        );
    }
    for query in [
        "Did October have 1 queue?",
        "What changed on October 1 2025?",
    ] {
        let page = search(&mut db, None, &json!({"query":query,"passages":true})).await?;
        assert_eq!(page["items"], json!([]));
    }
    Ok(())
}

#[tokio::test]
async fn filters_and_links_apply_before_pagination() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let mut doc = Document::new("Review.md".into(), "journal".into(), "project entry".into());
    doc.collection = "import".into();
    doc.meta = Json(
        json!({"type":"Person","tags":["Topic"],"repos":["local"],"day":"2026-03-15",
        "status":"open","links":["Teams/Aster"],"source":"log:50%_A","unknown":true}),
    );
    append(&mut db, None, &doc).await?;
    doc.collection.clear();
    doc.meta = Json(json!({"links":["Aster.md"]}));
    append(&mut db, None, &doc).await?;
    doc.path = "Unrelated.md".into();
    doc.meta = Json(json!({"links":["People/Aster.md"]}));
    append(&mut db, None, &doc).await?;
    let backlinks = search(&mut db, None, &json!({"backlink":"Teams/Aster.md"})).await?;
    assert_eq!(backlinks["items"].as_array().unwrap().len(), 2);
    assert_eq!(backlinks["items"][0]["collection"], "");
    for facet in ["project", "topic", "person"] {
        let page=search(&mut db,None,&json!({"backlink":"Teams/Aster.md","source":"LOG:50%_a",
            "day":"2026-03-15","status":"open","collection":"import","kind":"journal","facet":facet,"limit":1})).await?;
        assert_eq!(page["items"][0]["meta"]["unknown"], true);
        assert!(
            page["items"][0]["reason"]
                .as_str()
                .unwrap()
                .contains("conflict")
        );
        assert_eq!(page["more"], false);
    }
    for filters in [
        json!({"status":"done"}),
        json!({"collection":"missing"}),
        json!({"day":"2026-03-14"}),
        json!({"source":"log:50_A"}),
    ] {
        assert_eq!(search(&mut db, None, &filters).await?["items"], json!([]));
    }
    for filters in [
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"offset":-1}),
        json!({"facet":"unknown"}),
        json!({"query":true}),
    ] {
        assert!(search(&mut db, None, &filters).await.is_err());
    }
    Ok(())
}
