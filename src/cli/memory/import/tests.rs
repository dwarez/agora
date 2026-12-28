use super::*;
use std::{fs, os::unix::fs::symlink};

fn import(root: &Path) -> Import {
    Import {
        directory: root.to_owned(),
        collection: "research".into(),
        exclude: vec![],
        delete_missing: false,
        rename: vec![],
        take_source: vec![],
        keep_local: vec![],
        apply: None,
    }
}

fn approve(mut cmd: Import, preview: &Value) -> Import {
    cmd.apply = Some(preview["digest"].as_str().unwrap().to_owned());
    cmd
}

async fn setup() -> (tempfile::TempDir, PathBuf, SqlitePool) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap().join("vault");
    fs::create_dir(&root).unwrap();
    let pool = agora::open(&tmp.path().join("test.sqlite")).await.unwrap();
    (tmp, root, pool)
}

async fn head(pool: &SqlitePool, path: &str) -> Document {
    sqlx::query_as("SELECT * FROM memory WHERE current=1 AND path=?")
        .bind(path)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn apply(root: &Path, pool: &SqlitePool) -> Value {
    let preview = import(root).run(pool).await.unwrap();
    approve(import(root), &preview).run(pool).await.unwrap()
}

#[test]
fn legacy_plain_summaries_and_inert_placeholders_keep_project_routes() {
    let source =
        b"---\nsummary: Tools: compare outputs\nupdated: {{date}}\npaths: [~/work]\n---\nBody";
    let mut warnings = Vec::new();
    let (_, meta) = metadata::extract("Guide.md", source, 1, &mut warnings).unwrap();
    assert_eq!(meta["paths"], json!(["~/work"]));
    assert_eq!(meta["updated"], "{{date}}");
    assert_eq!(meta["frontmatter"]["summary"], "Tools: compare outputs");
    assert!(warnings.is_empty());
}

#[tokio::test]
async fn preview_is_redacted_and_round_trips_obsidian_and_binary_files() {
    let (_tmp, root, pool) = setup().await;
    let note = "\u{feff}---\r\ntype: project\r\naliases: ['A, B', C]\r\npaths:\r\n  - ~/work\r\nremotes: [git@example.com:org/repo]\r\ncustom: {private: withheld}\r\n---\r\n[[Topic|alias]] ![picture](../img.png)";
    let image = [0, 255, 1, 2];
    fs::create_dir(root.join("Study")).unwrap();
    fs::write(root.join("Study/Study.md"), note).unwrap();
    fs::write(root.join("img.png"), image).unwrap();
    fs::write(root.join("2026-03-19.md"), "---\nstatus: open\n---\ndaily").unwrap();
    fs::write(root.join("Study.md"), "---\ninvalid: [withheld\n---\nbody").unwrap();
    let preview = import(&root).run(&pool).await.unwrap();
    assert!(!preview.to_string().contains("withheld"));
    assert_eq!(preview["counts"]["files"], 4);
    assert_eq!(preview["counts"]["unsupported"], 1);
    assert_eq!(
        preview["duplicates"]["study.md"],
        json!(["Study.md", "Study/Study.md"])
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM memory")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    approve(import(&root), &preview).run(&pool).await.unwrap();
    let guide = head(&pool, "Study/Study.md").await;
    assert_eq!(guide.kind, "guide");
    assert!(guide.thread.is_none());
    assert_eq!(guide.body, note);
    assert_eq!(guide.meta["source"], "Study/Study.md:1-9");
    assert_eq!(guide.meta["aliases"], json!(["A, B", "C"]));
    assert_eq!(guide.meta["repos"], json!(["git@example.com:org/repo"]));
    assert_eq!(guide.meta["links"], json!(["Topic", "img.png"]));
    assert_eq!(guide.meta["frontmatter"]["custom"]["private"], "withheld");
    let journal = head(&pool, "2026-03-19.md").await;
    assert_eq!(journal.kind, "journal");
    assert_eq!(journal.meta["day"], "2026-03-19");
    assert_eq!(
        STANDARD.decode(head(&pool, "img.png").await.body).unwrap(),
        image
    );
    assert_eq!(
        apply(&root, &pool).await["counts"]["actions"]["unchanged"],
        4
    );
    assert_eq!(head(&pool, "Study/Study.md").await.revision, 1);
}

#[tokio::test]
async fn refuses_symlink_roots_and_never_treats_skipped_subtrees_as_missing() {
    let (tmp, root, pool) = setup().await;
    fs::create_dir(root.join("skip")).unwrap();
    fs::write(root.join("skip/a.md"), "kept").unwrap();
    fs::write(root.join("b.md"), "kept too").unwrap();
    apply(&root, &pool).await;
    let outside = tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("out.md"), "not selected").unwrap();
    fs::write(root.join(".env"), "not selected").unwrap();
    fs::write(root.join("owner.token"), "not selected").unwrap();
    fs::hard_link(outside.join("out.md"), root.join("hard.md")).unwrap();
    symlink(&outside, root.join("redirect")).unwrap();
    fs::remove_file(root.join("b.md")).unwrap();
    symlink(outside.join("out.md"), root.join("b.md")).unwrap();
    assert!(import(&root.join("redirect")).run(&pool).await.is_err());
    let cmd = || {
        let mut cmd = import(&root);
        cmd.delete_missing = true;
        cmd.exclude.push("skip/".into());
        cmd
    };
    let preview = cmd().run(&pool).await.unwrap();
    assert_eq!(preview["items"], json!([]));
    assert_eq!(preview["counts"]["excluded"], 6);
    approve(cmd(), &preview).run(&pool).await.unwrap();
    assert!(!head(&pool, "skip/a.md").await.deleted);
    assert!(!head(&pool, "b.md").await.deleted);
}

#[tokio::test]
async fn stale_source_and_local_edits_cannot_bypass_review() {
    let (_tmp, root, pool) = setup().await;
    let path = root.join("a.md");
    fs::write(&path, "one").unwrap();
    let stale = import(&root).run(&pool).await.unwrap();
    fs::write(&path, "two").unwrap();
    assert!(approve(import(&root), &stale).run(&pool).await.is_err());
    apply(&root, &pool).await;
    fs::write(&path, "three").unwrap();
    fs::write(root.join("extra.md"), "also pending").unwrap();
    let preview = import(&root).run(&pool).await.unwrap();
    let old = head(&pool, "a.md").await;
    let mut edit = old.clone();
    edit.actor = "owner".into();
    edit.body = "local decision".into();
    append(&mut pool.acquire().await.unwrap(), Some(&old), &edit)
        .await
        .unwrap();
    assert!(approve(import(&root), &preview).run(&pool).await.is_err());
    let conflict = import(&root).run(&pool).await.unwrap();
    assert_eq!(conflict["counts"]["actions"]["conflict"], 1);
    assert!(approve(import(&root), &conflict).run(&pool).await.is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM memory")
            .fetch_one(&pool)
            .await
            .unwrap(),
        2
    );
    let keep = || {
        let mut cmd = import(&root);
        cmd.keep_local.push("a.md".into());
        cmd
    };
    assert!(approve(keep(), &conflict).run(&pool).await.is_err());
    let preview = keep().run(&pool).await.unwrap();
    approve(keep(), &preview).run(&pool).await.unwrap();
    apply(&root, &pool).await;
    let kept = head(&pool, "a.md").await;
    assert_eq!(kept.body, "local decision");
    assert_eq!(kept.revision, 3);
    fs::write(&path, "four").unwrap();
    let take = || {
        let mut cmd = import(&root);
        cmd.take_source.push("a.md".into());
        cmd
    };
    let preview = take().run(&pool).await.unwrap();
    approve(take(), &preview).run(&pool).await.unwrap();
    let accepted = head(&pool, "a.md").await;
    assert_eq!(accepted.body, "four");
    assert_eq!(accepted.id, old.id);
}

#[tokio::test]
async fn moves_and_reviewed_tombstones_keep_stable_revision_history() {
    let (_tmp, root, pool) = setup().await;
    fs::write(root.join("a.md"), "original").unwrap();
    apply(&root, &pool).await;
    let original = head(&pool, "a.md").await;
    fs::rename(root.join("a.md"), root.join("b.md")).unwrap();
    apply(&root, &pool).await;
    assert_eq!(head(&pool, "b.md").await.id, original.id);
    fs::remove_file(root.join("b.md")).unwrap();
    fs::write(root.join("c.md"), "edited").unwrap();
    let moved = || {
        let mut cmd = import(&root);
        cmd.rename.push("b.md=c.md".into());
        cmd
    };
    let preview = moved().run(&pool).await.unwrap();
    approve(moved(), &preview).run(&pool).await.unwrap();
    fs::remove_file(root.join("c.md")).unwrap();
    let untouched = apply(&root, &pool).await;
    assert_eq!(untouched["counts"]["actions"]["missing"], 1);
    let delete = || {
        let mut cmd = import(&root);
        cmd.delete_missing = true;
        cmd
    };
    assert!(approve(delete(), &untouched).run(&pool).await.is_err());
    let preview = delete().run(&pool).await.unwrap();
    approve(delete(), &preview).run(&pool).await.unwrap();
    assert!(head(&pool, "c.md").await.deleted);
    fs::write(root.join("c.md"), "back").unwrap();
    apply(&root, &pool).await;
    let restored = head(&pool, "c.md").await;
    assert_eq!(restored.id, original.id);
    assert_eq!(restored.revision, 5);
    assert_eq!(restored.body, "back");
}
