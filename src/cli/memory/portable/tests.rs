use super::*;
use agora::memory::append;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

fn index(dir: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(
        dir.join("manifest.json"),
    )?)?)
}

fn offline(dest: &Path) -> Portable {
    Portable::Verify { dest: dest.into() }
}

#[tokio::test]
async fn offline_after_edit_delete_restore_and_workspace_removal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let parent = tmp.path().canonicalize()?;
    let db = parent.join("source.db");
    let pool = agora::open(&db).await?;
    let mut tx = pool.begin().await?;
    sqlx::raw_sql(
        "INSERT INTO threads VALUES ('team','Team',0);
        INSERT INTO receipts VALUES ('owner','unique','enroll',zeroblob(32),'credential-not-content');
        INSERT INTO facts VALUES (1,'old','team','../key','before','book',1,'owner',0,NULL),
                                 (2,'new','team','../key','after','book',2,'owner',1,'after');",
    )
    .execute(&mut *tx)
    .await?;
    let mut note = Document::new(
        "Read me.md".into(),
        "note".into(),
        "![scan](assets/scan.png)\r\n[[Guide]]\n".into(),
    );
    note.collection = "Notebook".into();
    note.meta.0 = json!({"links":["Guide"],"extra":{"date":"2026-02-01"}});
    note.origin = Some("ab".repeat(32));
    let original = append(&mut tx, None, &note).await?;
    note.body = "edited".into();
    let edit = append(&mut tx, Some(&original), &note).await?;
    note.deleted = true;
    note.body.clear();
    let removed = append(&mut tx, Some(&edit), &note).await?;
    append(&mut tx, Some(&removed), &original).await?;
    let mut asset = Document::new(
        "assets/scan.png".into(),
        "attachment".into(),
        STANDARD.encode([0, 255, 1, 128]),
    );
    asset.collection = note.collection.clone();
    append(&mut tx, None, &asset).await?;
    let mut journal = Document::new(
        "Journal/2026-02/2026-02-01.md".into(),
        "journal".into(),
        "- [ ] recover".into(),
    );
    append(&mut tx, None, &journal).await?;
    journal.thread = Some("team".into());
    journal.body = "shared entry".into();
    append(&mut tx, None, &journal).await?;
    let mut gone = Document::new("Gone.md".into(), "note".into(), "retired".into());
    let past = append(&mut tx, None, &gone).await?;
    gone.deleted = true;
    gone.body.clear();
    append(&mut tx, Some(&past), &gone).await?;
    tx.commit().await?;
    let rows = sqlx::query_as::<_, Document>("SELECT * FROM memory ORDER BY seq")
        .fetch_all(&pool)
        .await?;
    let audited = audit(&pool, "Notebook").await?;
    let items = audited["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["revision"], 4);
    assert_eq!(
        items[0]["sha256"],
        format!("{:x}", Sha256::digest(original.body.as_bytes()))
    );
    assert_eq!(
        items[1]["sha256"],
        format!("{:x}", Sha256::digest([0, 255, 1, 128]))
    );
    assert_eq!(items[1]["bytes"], 4);
    assert!(audit(&pool, "").await.is_err());
    assert!(audit(&pool, "Other").await.is_err());
    let dest = parent.join("portable");
    let report = Portable::Export { dest: dest.clone() }
        .run(Some(&pool))
        .await?;
    pool.close().await;
    fs::remove_file(db)?;
    assert_eq!(
        report["counts"],
        json!({"documents":4,"deleted":1,"attachments":1,"journals":2,"revisions":9,"facts":1,"fact_revisions":2})
    );
    assert_eq!(offline(&dest).run(None).await?, report);
    assert_eq!(fs::metadata(&dest)?.permissions().mode() & 0o077, 0);
    assert_eq!(
        fs::read_to_string(dest.join("private/collections/Notebook/Read me.md"))?,
        original.body
    );
    assert_eq!(
        fs::read(dest.join("private/collections/Notebook/assets/scan.png"))?,
        [0, 255, 1, 128]
    );
    assert_eq!(
        fs::read_to_string(dest.join("threads/team/local").join(journal.path))?,
        "shared entry"
    );
    assert!(!dest.join("private/local/Gone.md").exists());
    let manifest = index(&dest)?;
    assert!(!manifest.to_string().contains("credential-not-content"));
    let records = manifest["records"].as_array().unwrap();
    for (row, record) in rows.iter().zip(records) {
        let data = fs::read(dest.join(record["file"].as_str().unwrap()))?;
        let mut recovered = record.clone();
        recovered["body"] = Value::String(if record["kind"] == "attachment" {
            STANDARD.encode(data)
        } else {
            String::from_utf8(data)?
        });
        let doc = serde_json::from_value::<Document>(recovered)?;
        assert_eq!(serde_json::to_value(doc)?, serde_json::to_value(row)?);
    }
    for (i, body) in ["before", "after"].into_iter().enumerate() {
        let fact = &records[rows.len() + i];
        assert_eq!(fact["path"], "../key");
        assert_eq!(fact["meta"]["source"], "book");
        assert_eq!(
            fs::read_to_string(dest.join(fact["file"].as_str().unwrap()))?,
            body
        );
    }
    Ok(())
}

#[tokio::test]
async fn collisions_unsafe_names_and_corruption_never_silently_replace_data() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let pool = agora::open(&root.join("source.db")).await?;
    let mut tx = pool.begin().await?;
    for name in [
        "A.md",
        "a.md",
        "A.md/sub.md",
        "CON.md",
        ".git/config",
        "bad?.md",
    ] {
        append(
            &mut tx,
            None,
            &Document::new(name.into(), "note".into(), name.into()),
        )
        .await?;
    }
    tx.commit().await?;
    let dest = root.join("output");
    let report = export(&pool, &dest).await?;
    assert!(export(&pool, &dest).await.is_err());
    let manifest = index(&dest)?;
    for entry in manifest["records"].as_array().unwrap() {
        let file = entry["file"].as_str().unwrap();
        if entry["path"] != "A.md" {
            assert!(file.starts_with("recovered/"));
        }
        assert_eq!(
            fs::read_to_string(dest.join(file))?,
            entry["path"].as_str().unwrap()
        );
    }
    let file = dest.join("private/local/A.md");
    fs::write(&file, "B.md")?;
    assert!(offline(&dest).run(None).await.is_err());
    fs::remove_file(&file)?;
    assert!(offline(&dest).run(None).await.is_err());
    let outside = root.join("outside");
    fs::write(&outside, "A.md")?;
    symlink(&outside, &file)?;
    assert!(offline(&dest).run(None).await.is_err());
    fs::remove_file(&file)?;
    fs::rename(&outside, &file)?;
    let alias = root.join("alias");
    symlink(&dest, &alias)?;
    assert!(offline(&alias).run(None).await.is_err());
    assert!(export(&pool, &alias.join("nested")).await.is_err());
    assert!(!dest.join("nested").exists());
    assert_eq!(offline(&dest).run(None).await?, report);
    fs::write(dest.join("untracked"), "not part of the backup")?;
    assert!(offline(&dest).run(None).await.is_err());
    fs::remove_file(dest.join("untracked"))?;
    fs::write(dest.join("manifest.json"), serde_json::to_vec(&manifest)?)?;
    assert!(offline(&dest).run(None).await.is_err());
    Ok(())
}

#[tokio::test]
async fn incomplete_or_interrupted_export_is_not_published() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let parent = tmp.path().canonicalize()?;
    let dest: PathBuf = parent.join("result");
    let pool = agora::open(&parent.join("source.db")).await?;
    let mut tx = pool.begin().await?;
    let note = Document::new("first.md".into(), "note".into(), "first".into());
    let first = append(&mut tx, None, &note).await?;
    append(&mut tx, Some(&first), &note).await?;
    sqlx::query("DELETE FROM memory WHERE revision=1")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    assert!(export(&pool, &dest).await.is_err());
    assert!(!dest.exists());
    let stage = files::Stage::new(&dest)?;
    fs::create_dir(&dest)?;
    assert!(stage.publish(&dest).is_err());
    assert!(
        !fs::read_dir(parent)?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".agora-"))
    );
    Ok(())
}
