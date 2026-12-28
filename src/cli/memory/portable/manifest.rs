use super::files;
use agora::memory::Document;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, BufWriter, Seek, Write},
};

#[derive(Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub(super) struct Counts {
    documents: i64,
    deleted: i64,
    attachments: i64,
    journals: i64,
    revisions: i64,
    facts: i64,
    fact_revisions: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    seq: i64,
    id: String,
    revision: i64,
    thread: Option<String>,
    collection: String,
    path: String,
    kind: String,
    actor: String,
    created_at: i64,
    current: bool,
    deleted: bool,
    origin: Option<String>,
    meta: Value,
    file: String,
    bytes: u64,
    sha256: String,
}

fn output(doc: &Document, extension: &str) -> String {
    if doc.kind == "fact" {
        return format!("facts/{}.md", doc.seq);
    }
    if !doc.current || doc.deleted {
        return format!("history/{}.{extension}", doc.seq);
    }
    if doc.thread.as_ref().is_some_and(|t| t.contains('/')) || doc.collection.contains('/') {
        return format!("recovered/{}.{extension}", doc.seq);
    }
    let scope = match &doc.thread {
        None => "private".to_owned(),
        Some(id) => format!("threads/{id}"),
    };
    if doc.collection.is_empty() {
        format!("{scope}/local/{}", doc.path)
    } else {
        format!("{scope}/collections/{}/{}", doc.collection, doc.path)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    version: u8,
    counts: Counts,
    records: Vec<Entry>,
}

fn digest(mut file: &File) -> Result<String> {
    let mut sha = Sha256::new();
    io::copy(&mut file, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

impl Manifest {
    pub fn new(counts: Counts) -> Self {
        Self {
            version: 1,
            counts,
            records: Vec::new(),
        }
    }

    pub fn add(&mut self, root: &File, names: &mut files::Names, doc: Document) -> Result<()> {
        let attachment = doc.kind == "attachment";
        let extension = if attachment { "bin" } else { "md" };
        let path = output(&doc, extension);
        let bytes = if attachment {
            STANDARD
                .decode(doc.body)
                .context("Invalid attachment encoding")?
        } else {
            doc.body.into_bytes()
        };
        let file = names.save(
            root,
            path,
            || format!("recovered/{}.{extension}", doc.seq),
            &bytes,
        )?;
        self.records.push(Entry {
            seq: doc.seq,
            id: doc.id,
            revision: doc.revision,
            thread: doc.thread,
            collection: doc.collection,
            path: doc.path,
            kind: doc.kind,
            actor: doc.actor,
            created_at: doc.created_at,
            current: doc.current,
            deleted: doc.deleted,
            origin: doc.origin,
            meta: doc.meta.0,
            file,
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        });
        Ok(())
    }

    fn checksums(&self, mut out: impl Write, manifest_hash: &str) -> Result<()> {
        writeln!(out, "{manifest_hash}  manifest.json")?;
        for entry in &self.records {
            writeln!(out, "{}  {}", entry.sha256, entry.file)?;
        }
        out.flush()?;
        Ok(())
    }

    pub fn write(self, root: &File) -> Result<()> {
        let mut out = BufWriter::new(files::create(root, "manifest.json")?);
        serde_json::to_writer_pretty(&mut out, &self)?;
        out.flush()?;
        out.get_ref().sync_all()?;
        let hash = digest(&files::read(root, "manifest.json")?)?;
        let mut sums = BufWriter::new(files::create(root, "SHA256SUMS")?);
        self.checksums(&mut sums, &hash)?;
        sums.get_ref().sync_all()?;
        Ok(())
    }

    pub fn verify(root: &File) -> Result<Value> {
        let mut file = files::read(root, "manifest.json").context("Missing or unsafe manifest")?;
        let hash = digest(&file)?;
        file.rewind()?;
        let manifest: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| anyhow::anyhow!("Invalid memory manifest"))?;
        ensure!(manifest.version == 1, "Unsupported memory export version");
        let mut expected = Sha256::new();
        manifest.checksums(&mut expected, &hash)?;
        ensure!(
            format!("{:x}", expected.finalize()) == digest(&files::read(root, "SHA256SUMS")?)?,
            "Memory manifest or checksum index changed"
        );
        manifest.check_records(root)?;
        Ok(
            json!({"ok": true, "version": manifest.version, "counts": manifest.counts, "sha256": hash}),
        )
    }

    fn check_records(&self, root: &File) -> Result<()> {
        let mut files = HashMap::new();
        let mut latest = HashMap::new();
        let mut counts = Counts::default();
        for entry in &self.records {
            ensure!(
                files::safe_path(&entry.file) && files.insert(entry.file.as_str(), entry).is_none(),
                "Unsafe or duplicate file path"
            );
            let fact = entry.kind == "fact";
            let key = (
                fact,
                &entry.thread,
                if fact { &entry.path } else { &entry.id },
            );
            let (revision, current) = latest
                .insert(key, (entry.revision, entry.current))
                .unwrap_or_default();
            ensure!(
                !current && revision.checked_add(1) == Some(entry.revision),
                "Incomplete revision history"
            );
            if fact {
                counts.fact_revisions += 1;
                counts.facts += i64::from(entry.current);
            } else {
                counts.revisions += 1;
                if entry.current {
                    if entry.deleted {
                        counts.deleted += 1;
                    } else {
                        counts.documents += 1;
                        counts.attachments += i64::from(entry.kind == "attachment");
                        counts.journals += i64::from(entry.kind == "journal");
                    }
                }
            }
        }
        ensure!(
            counts == self.counts && latest.values().all(|(_, current)| *current),
            "Incomplete record counts"
        );
        files::visit(root, "", &mut |path, file| {
            let entry = files.remove(path).context("Unexpected export file")?;
            ensure!(
                file.metadata()?.len() == entry.bytes && digest(&file)? == entry.sha256,
                "Wrong memory file size or SHA-256"
            );
            Ok(())
        })?;
        ensure!(files.is_empty(), "Missing export files");
        Ok(())
    }
}
