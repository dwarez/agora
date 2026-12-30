use super::*;
use crate::{
    open,
    remote::Endpoint,
    server::{Service, Updates, credentials, router},
};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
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
    let app = Arc::new(Service {
        pool: open(&home.path().join("agora.db")).await?,
        owner_hash: credentials(home.path())?,
        omp_presence: Default::default(),
        remote: Remote::new(home.path()),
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
    let status = tokio::select! {
        result=timeout(Duration::from_secs(90),node.wait())=>result??,
        error=poll=>{
            let status=timeout(Duration::from_secs(2),node.wait()).await??;
            if !status.success(){return Err(error);}
            status
        }
    };
    server.abort();
    assert!(status.success(), "Remote trial failed: {status}");
    let after = Remote::new(home.path());
    let state = after.state.lock().await;
    assert!(!state.enabled() && state.devices.is_empty());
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
            expires: now() - 1,
            last_seen: now(),
            grants: vec![],
            revision: id(),
        },
    );
    state.invite = Some((Key::invite().1, now() - 1));
    state.expire();
    assert!(state.devices.is_empty() && state.invite.is_none());
}
