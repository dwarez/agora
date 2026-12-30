use super::*;
use crate::{
    open,
    remote::Endpoint,
    server::{Service, Updates, credentials, router},
};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    process::Command,
    time::timeout,
};

#[tokio::test]
async fn paired_browser_controls_only_the_approved_live_connection() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let files = home.path().join("space");
    fs::create_dir(&files)?;
    for (name, data) in remote::bundle() {
        fs::write(files.join(name), data)?;
    }
    let owner_hash = credentials(home.path())?;
    let app = Arc::new(Service {
        pool: open(&home.path().join("agora.db")).await?,
        owner_hash,
        omp_presence: Default::default(),
        remote: Remote::new(home.path(), &owner_hash),
        updates: Updates::new(),
        pending: Notify::new(),
    });
    {
        let mut state = app.remote.state.lock().await;
        state.deployment = Some(Deployment {
            space: "trial/remote".into(),
            sha: "a".repeat(40),
            enabled: true,
        });
        state.connected = true;
        state.awake_until = now() + 60000;
    }
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let server = tokio::spawn(axum::serve(listener, router(app.clone())).into_future());
    let mut node = Command::new("node")
        .arg("web/remote.e2e.mjs")
        .arg(url)
        .arg(home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut output = BufReader::new(node.stdout.take().unwrap()).lines();
    let port = timeout(Duration::from_secs(10), output.next_line())
        .await??
        .expect("relay listening")
        .parse::<u16>()?;
    let relay = Endpoint {
        host: format!("http://127.0.0.1:{port}"),
        bearer: id(),
    };
    let http = remote::client()?;
    let poll = async {
        loop {
            if let Err(error) = relay.poll(&http, &app, 0).await {
                break error;
            }
        }
    };
    let mut input = node.stdin.take().unwrap();
    let restarts = async {
        while let Some(command) = output.next_line().await? {
            if let Some(status) = command.strip_prefix("push ") {
                use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
                let (job, request) = timeout(
                    Duration::from_secs(2),
                    app.remote.outbox.next(&app.remote, &http),
                )
                .await?;
                let packet = json!({
                    "endpoint":request.url().as_str(),
                    "auth":request.headers()["authorization"].to_str()?,
                    "ttl":request.headers()["ttl"].to_str()?,
                    "encoding":request.headers()["content-encoding"].to_str()?,
                    "data":B64.encode(request.body().unwrap().as_bytes().unwrap()),
                });
                job.complete(&app.remote, Some(status.parse()?)).await;
                input.write_all(format!("{packet}\n").as_bytes()).await?;
                continue;
            }
            assert_eq!(command, "restart");
            let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
            identity::expire(&mut tx, true).await?;
            tx.commit().await?;
            let restored = Remote::new(home.path(), &owner_hash);
            let mut state = app.remote.state.lock().await;
            *state = restored.state.into_inner();
            assert!(state.enabled());
            state.connected = true;
            state.awake_until = now() + 60000;
            input.write_all(b"ready\n").await?;
        }
        std::future::pending::<anyhow::Result<()>>().await
    };
    let status = tokio::select! {
        result=restarts=>return result,
        result=timeout(Duration::from_secs(90),node.wait())=>result??,
        error=poll=>{
            let status=timeout(Duration::from_secs(2),node.wait()).await??;
            if !status.success(){return Err(error);}
            status
        }
    };
    server.abort();
    assert!(status.success(), "Remote trial failed: {status}");
    let after = Remote::new(home.path(), &owner_hash);
    let state = after.state.lock().await;
    assert!(!state.enabled() && state.devices.is_empty());
    assert!(
        serde_json::from_slice::<Value>(&fs::read(home.path().join("remote.json"))?)?["pairings"]
            .is_null()
    );
    Ok(())
}

#[tokio::test]
async fn pairings_require_the_original_owner_and_release() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let owner = credentials(home.path())?;
    let remote = Remote::new(home.path(), &owner);
    let deployment = Deployment {
        space: "trial/remote".into(),
        sha: "a".repeat(40),
        enabled: true,
    };
    let path = home.path().join("remote.json");
    fs::write(&path, serde_json::to_vec(&deployment)?)?;
    assert!(
        Remote::new(home.path(), &owner)
            .state
            .into_inner()
            .enabled()
    );
    let session = serde_json::from_value(
        json!({"session":id(),"name":"Agent","thread":id(),"title":"Release"}),
    )?;
    let device = Device {
        key: Key::invite().1,
        name: "Browser".into(),
        check: channel::check(),
        expires: Some(now() + 60000),
        last_seen: now(),
        grants: vec![Grant::new(session, true, true)],
        alerts: Default::default(),
        revision: id(),
    };
    remote.save(&deployment, std::iter::once(&device))?;
    let wrong = Remote::new(home.path(), &[0; 32]).state.into_inner();
    assert!(!wrong.enabled() && wrong.devices.is_empty());
    let mut file: Value = serde_json::from_slice(&fs::read(&path)?)?;
    file["sha"] = "b".repeat(40).into();
    fs::write(&path, serde_json::to_vec(&file)?)?;
    let changed = Remote::new(home.path(), &owner).state.into_inner();
    assert!(!changed.enabled() && changed.devices.is_empty());
    Ok(())
}

#[test]
fn expired_browser_and_invite_cannot_resume() {
    let mut state = State::default();
    let (_, key) = Key::invite();
    state.devices.insert(
        key.id.clone(),
        Device {
            key,
            name: "Lost".into(),
            check: channel::check(),
            expires: Some(now() - 1),
            last_seen: now(),
            grants: vec![],
            alerts: Default::default(),
            revision: id(),
        },
    );
    state.invite = Some((Key::invite().1, now() - 1));
    state.expire();
    assert!(state.devices.is_empty() && state.invite.is_none());
}
