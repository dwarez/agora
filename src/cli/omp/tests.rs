use std::ffi::OsStr;

use super::*;
use crate::cli::Cli;
use clap::Parser;

#[test]
fn descendant_environment_has_no_credentials_or_memory_pointers() {
    check_descendant("omp");
    check_descendant("pi");
}

fn check_descendant(program: &str) {
    let cli = Cli::try_parse_from([
        "agora",
        "--thread",
        "review",
        program,
        "builder",
        "--topic",
        "build.#",
        "--",
        "--model",
        "a b; $(echo not-a-command)",
    ])
    .unwrap();
    let (harness, launch) = match cli.command {
        crate::cli::Command::Omp(launch) => (Harness::Omp, launch),
        crate::cli::Command::Pi(launch) => (Harness::Pi, launch),
        _ => unreachable!(),
    };
    assert!(extension(harness, Some(Path::new("./index.ts"))).is_err());
    let bundle = extension(harness, None).unwrap();
    let path = bundle.root.join("launch.ts");
    let command = launch
        .command(&bundle, "http://127.0.0.1:4747", "review", "ag_scoped")
        .unwrap();
    assert_eq!(command.get_program(), program);
    assert!(command.get_args().eq([
        OsStr::new("-e"),
        path.as_os_str(),
        OsStr::new("--model"),
        OsStr::new("a b; $(echo not-a-command)"),
    ]));
    let env = command
        .get_envs()
        .collect::<std::collections::BTreeMap<_, _>>();
    for key in [
        "AGORA_TOKEN",
        "AGORA_THREAD",
        "AGORA_AUTO",
        "AGORA_URL",
        "AGORA_HOME",
        "AGORA_CONNECTION",
        "AGORA_OWNER_TOKEN",
        "AGORA_ASSIST",
    ] {
        assert_eq!(env[OsStr::new(key)], None);
    }
    let config = bundle.root.join("launch.json");
    drop(bundle);
    assert!(!path.exists() && !config.exists());
}

fn state(id: &str, agents: Value) -> Snapshot {
    serde_json::from_value(json!({
        "thread": "review", "threads": [{"id":"review", "title":"Review"}], "me": {"name": "Builder", "id": id}, "agents": agents
    }))
    .unwrap()
}

#[test]
fn revoked_names_require_explicit_new_enrollment_and_never_resurrect() {
    let old = json!({
        "id":"old", "name":"Builder", "revoked":true, "online":false, "local":false, "topics":[]
    });
    let active = json!({
        "id":"new", "name":"builder", "revoked":false, "online":false, "local":false, "topics":[]
    });
    let revoked = || state("owner", json!([old]));
    assert!(revoked().available("BUILDER", false).is_err());
    assert!(revoked().available("builder", true).unwrap().is_none());
    let restored = || state("owner", json!([old, active]));
    assert!(restored().available("builder", true).is_err());
    let agent = restored().available("BUILDER", false).unwrap().unwrap();
    assert_eq!(agent.id, "new");
    assert!(
        state("old", json!([old, active]))
            .verify("builder", "new")
            .is_err()
    );
}

#[test]
fn never_launch_owner_worker_or_live_agent() {
    assert!(agent_token("ag_owner", "ag_owner\n").is_err());
    let mut agent = json!({
        "id":"agent", "name":"Builder", "revoked":false, "online":true, "local":false, "topics":[]
    });
    assert!(
        state("agent", json!([agent]))
            .verify("builder", "agent")
            .is_err()
    );
    agent["online"] = false.into();
    agent["local"] = true.into();
    assert!(
        state("owner", json!([agent]))
            .available("builder", false)
            .is_err()
    );
    agent["local"] = false.into();
    assert!(
        state("owner", json!([agent]))
            .verify("builder", "agent")
            .is_err()
    );
}

#[cfg(unix)]
mod files {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, os::unix::fs::symlink};

    fn workspace() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = home.path().join("owner.token");
        fs::write(&path, "ag_owner\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        home
    }

    #[test]
    fn credential_is_private_locked_scoped_and_never_replaced() -> Result<()> {
        let home = workspace();
        let (store, _) = Store::open(home.path())?;
        let thread = agora::id();
        let id = agora::id();
        let first = store.save(&thread, &id, "ag_first".into())?;
        assert!(store.load(&thread, &id).is_err());
        drop(first);
        assert!(store.save(&thread, &id, "ag_second".into()).is_err());
        assert!(store.load(&agora::id(), &id).is_err());
        assert!(store.load(&thread, &agora::id()).is_err());
        assert!(store.save("../outside", &id, "ag_bad".into()).is_err());
        assert!(store.save(&thread, "../owner", "ag_bad".into()).is_err());
        assert_eq!(store.load(&thread, &id)?.token, "ag_first");
        let dir = home.path().join("omp");
        let path = fs::read_dir(&dir)?.next().unwrap()?.path();
        assert_eq!(dir.metadata()?.permissions().mode() & 0o777, 0o700);
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        assert!(store.load(&thread, &id).is_err());
        Ok(())
    }

    #[test]
    fn refuses_credential_links_and_redirected_storage() -> Result<()> {
        let home = workspace();
        let dir = home.path().join("omp");
        let owner = home.path().join("owner.token");
        let (store, _) = Store::open(home.path())?;
        let thread = agora::id();
        let id = agora::id();
        drop(store.save(&thread, &id, "ag_first".into())?);
        let path = fs::read_dir(&dir)?.next().unwrap()?.path();
        fs::remove_file(&path)?;
        symlink(&owner, &path)?;
        assert!(store.load(&thread, &id).is_err());
        assert!(store.save(&thread, &id, "ag_new".into()).is_err());
        assert_eq!(fs::read_to_string(&owner)?, "ag_owner\n");
        fs::remove_file(&path)?;
        fs::hard_link(&owner, &path)?;
        assert!(store.load(&thread, &id).is_err());
        fs::remove_file(&path)?;
        fs::remove_dir(&dir)?;
        symlink(home.path(), &dir)?;
        assert!(Store::open(home.path()).is_err());
        assert!(store.save(&thread, &id, "ag_new".into()).is_err());
        Ok(())
    }
}
