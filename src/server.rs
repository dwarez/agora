use crate::{Actor, Error, Result, budget, dispatch, id, identity, open, readonly, views};
use anyhow::{Context, ensure};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Path as ApiPath, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    net::Ipv4Addr,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time};

mod inbox;
mod presence;
mod remote;
mod updates;
use presence::Presence;
use updates::Updates;

#[derive(RustEmbed)]
#[folder = "web/dist/"]
struct Assets;

struct Service {
    pool: SqlitePool,
    owner_hash: [u8; 32],
    omp_presence: Mutex<Presence>,
    remote: remote::Remote,
    updates: Updates,
    pending: tokio::sync::Notify,
}
type App = Arc<Service>;

fn credentials(home: &Path) -> anyhow::Result<[u8; 32]> {
    let path = home.join("owner.token");
    if !path.try_exists()? {
        let mut temp = tempfile::NamedTempFile::new_in(home)?;
        writeln!(temp, "ag_{}{}", id(), id())?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(&path)?;
    }
    let token = fs::read_to_string(path)?;
    let token = token.trim();
    ensure!(token.len() >= 32, "Owner token too short");
    Ok(Sha256::digest(token.as_bytes()).into())
}

pub async fn serve(home: &Path, port: u16) -> anyhow::Result<()> {
    fs::create_dir_all(home)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::metadata(home)?;
        if metadata.permissions().mode() & 0o077 != 0 {
            ensure!(
                fs::read_dir(home)?.next().is_none(),
                "Use a dedicated private directory for Agora (mode 0700): {}",
                home.display()
            );
            fs::set_permissions(home, fs::Permissions::from_mode(0o700))?;
        }
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join("serve.lock"))?;
    lock.try_lock()
        .context("Another Agora instance is using this workspace")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .context("Cannot bind Agora loopback listener")?;
    let owner_hash = credentials(home)?;
    let pool = open(&home.join("agora.db")).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    identity::expire(&mut tx, true).await?;
    budget::recover(&mut tx).await?;
    tx.commit().await?;
    let state = Arc::new(Service {
        pool,
        owner_hash,
        omp_presence: Mutex::default(),
        remote: remote::Remote::new(home, &owner_hash),
        updates: Updates::new(),
        pending: tokio::sync::Notify::new(),
    });
    let relay = tokio::spawn(remote::run(state.clone()));
    let sweep = tokio::spawn(sweep(state.clone()));
    let worker = tokio::spawn(drain(state.clone()));
    let app = router(state.clone());
    let address = listener.local_addr()?;
    eprintln!(
        "Agora listening on http://{address}\nRun `agora --url http://{address} open` with the same --home or AGORA_HOME to open the dashboard."
    );
    let result = axum::serve(listener, app).await;
    relay.abort();
    sweep.abort();
    worker.abort();
    state.pool.close().await;
    result?;
    Ok(())
}

fn router(state: App) -> Router {
    Router::new()
        .route(
            "/health",
            get(async || Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")}))),
        )
        .route("/ws", get(socket))
        .route(
            "/remote/{action}",
            post(remote::control).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/report/{action}",
            post(report).layer(DefaultBodyLimit::max(8192)),
        )
        .route(
            "/api/trace",
            post(trace).layer(DefaultBodyLimit::max(18 * 1024 * 1024)),
        )
        .route(
            "/api/memory_save",
            post(memory_save).layer(DefaultBodyLimit::max(26 * 1024 * 1024)),
        )
        .route(
            "/api/{op}",
            post(command).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .fallback(get(asset))
        .layer(axum::middleware::map_response(headers))
        .with_state(state)
}

async fn headers(mut response: Response) -> Response {
    let h = response.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static("default-src 'self'; connect-src 'self' ws://127.0.0.1:* ws://localhost:*; style-src 'self' 'unsafe-inline'; img-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
    response
}

async fn asset(uri: axum::http::Uri) -> Response {
    let file = match uri.path() {
        "/" => "index.html",
        s => s.trim_start_matches('/'),
    };
    match Assets::get(file) {
        Some(asset) => {
            let mime = mime_guess::from_path(file).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref())], asset.data).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn drain(state: App) {
    loop {
        match crate::worker::step(&state.pool).await {
            Ok(Some(thread)) => {
                state.updates.publish(Some(&thread));
                tokio::task::yield_now().await;
            }
            Ok(None) => state.pending.notified().await,
            Err(error) => {
                tracing::error!(%error, "Local queue transaction failed");
                state.pending.notified().await;
            }
        }
    }
}

async fn sweep(state: App) {
    let mut interval = time::interval(Duration::from_secs(5));
    loop {
        interval.tick().await;
        state.remote.sweep().await;
        state
            .omp_presence
            .lock()
            .unwrap()
            .expire(time::Instant::now());
        let attempt: Result<bool> = async {
            let mut tx = state.pool.begin_with("BEGIN IMMEDIATE").await?;
            let changed = identity::expire(&mut tx, false).await?;
            tx.commit().await?;
            Ok(changed)
        }
        .await;
        match attempt {
            Ok(true) => {
                state.updates.publish(None);
            }
            Ok(false) => {}
            Err(err) => tracing::error!(%err,"Lease cleanup failed"),
        }
    }
}

async fn report(
    State(state): State<App>,
    headers: HeaderMap,
    ApiPath(action): ApiPath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let actor = identity::authenticate(&state.pool, &state.owner_hash, bearer(&headers)?).await?;
    actor.require_owner()?;
    match action.as_str() {
        "preview" => {
            let code = crate::text(&body, "code", 64)?;
            crate::report::preview(code, &body["diagnostic"])
                .map(Json)
                .map_err(|_| Error::bad("Unknown report code"))
        }
        "send" => {
            crate::report::send(&body).await?;
            Ok(Json(json!({"received":true})))
        }
        _ => Err(Error::missing("Unknown report action")),
    }
}

fn bearer(headers: &HeaderMap) -> Result<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or_else(Error::unauthorized)
}

async fn memory_save(
    state: State<App>,
    headers: HeaderMap,
    body: Json<Value>,
) -> Result<Json<Value>> {
    command(state, headers, ApiPath("memory_save".into()), body).await
}

async fn trace(state: State<App>, headers: HeaderMap, body: Json<Value>) -> Result<Json<Value>> {
    command(state, headers, ApiPath("trace".into()), body).await
}
async fn command(
    State(state): State<App>,
    headers: HeaderMap,
    ApiPath(op): ApiPath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let actor = identity::authenticate(&state.pool, &state.owner_hash, bearer(&headers)?).await?;
    if op == "remote_activity" {
        return remote::activity(&state, &actor, &body).await.map(Json);
    }
    if op == "remote_history" {
        return remote::history(&state, &actor, &body).await.map(Json);
    }
    if op == "omp_presence" {
        // Keep private heartbeats out of receipts, the journal and thread notifications.
        actor.require_owner()?;
        if !body.is_object() || !body["thread"].is_null() {
            return Err(Error::bad(
                "Expected a workspace heartbeat without a thread",
            ));
        }
        state
            .omp_presence
            .lock()
            .unwrap()
            .update(body, time::Instant::now())?;
        return Ok(Json(json!({"ok":true})));
    }
    if op == "inbox" && !body["wait_seconds"].is_null() {
        let seconds = body["wait_seconds"]
            .as_u64()
            .filter(|n| *n <= 300)
            .ok_or_else(|| Error::bad("wait_seconds must be an integer from 0 to 300"))?;
        let deadline = time::Instant::now() + Duration::from_secs(seconds);
        let mut changes = state
            .updates
            .subscribe(Some(crate::text(&body, "thread", 64)?));
        loop {
            let result = dispatch(&state.pool, &actor, &op, &body).await?;
            if !result["messages"].as_array().is_some_and(Vec::is_empty)
                || time::Instant::now() >= deadline
            {
                return Ok(Json(result));
            }
            if time::timeout_at(deadline, changes.changed()).await.is_err() {
                return Ok(Json(dispatch(&state.pool, &actor, &op, &body).await?));
            }
        }
    }
    let mut result = dispatch(&state.pool, &actor, &op, &body)
        .await
        .map_err(|e| e.frame("dispatch").frame("server::command"))?;
    if op == "register" && result["steering"] == true {
        result["history"] = true.into();
    }
    if op == "heartbeat" {
        result["sharing"] = state
            .remote
            .sharing(body["connection"].as_str().unwrap_or_default())
            .await
            .into();
    }
    if op == "snapshot" && actor.owner() {
        result["omp_presence"] = state
            .omp_presence
            .lock()
            .unwrap()
            .labels(time::Instant::now());
    }
    if matches!(
        op.as_str(),
        "send" | "budget" | "resume" | "settle" | "worker" | "resume_all" | "workspace_budget"
    ) {
        state.pending.notify_one();
    }
    let private = op.starts_with("memory_") && body["thread"].is_null();
    if !readonly(&op) && op != "heartbeat" && !private && op != "memory_attached" {
        // Registration can retire expired connections in other threads.
        let thread = match op.as_str() {
            "register" | "create_thread" => None,
            _ => body["thread"].as_str().map(str::trim),
        };
        state.updates.publish(thread);
    }
    Ok(Json(result))
}

#[derive(Deserialize)]
struct Join {
    token: String,
    #[serde(default)]
    after: i64,
    #[serde(default)]
    inbox: bool,
}

async fn socket(
    ws: WebSocketUpgrade,
    State(state): State<App>,
    headers: HeaderMap,
) -> Result<Response> {
    if let Some(origin) = headers.get(header::ORIGIN) {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if origin.as_bytes() != format!("http://{host}").as_bytes() {
            return Err(Error::forbidden("Wrong origin"));
        }
    }
    Ok(ws
        .max_message_size(1024)
        .on_upgrade(move |mut stream| async move {
            let Ok(Some(Ok(Message::Text(msg)))) =
                time::timeout(Duration::from_secs(5), stream.recv()).await
            else {
                return;
            };
            let Ok(join) = serde_json::from_str::<Join>(&msg) else {
                return;
            };
            if let Ok(actor) =
                identity::authenticate(&state.pool, &state.owner_hash, &join.token).await
            {
                if join.inbox {
                    if actor.owner() {
                        let _ = inbox::listen(&state, &mut stream).await;
                    }
                } else {
                    let _ = listen(&state, actor, &mut stream, join.after).await;
                }
            }
        }))
}

async fn listen(state: &App, a: Actor, stream: &mut WebSocket, mut after: i64) -> Result<()> {
    let mut changes = state.updates.subscribe(a.thread.as_deref());
    loop {
        let seq = {
            let mut db = state.pool.acquire().await?;
            if !a.owner() {
                let revoked: bool = sqlx::query_scalar("SELECT revoked FROM actors WHERE id=?")
                    .bind(&a.id)
                    .fetch_one(&mut *db)
                    .await?;
                if revoked {
                    return Ok(());
                }
            }
            views::sequence(&mut db, &a).await?
        };
        if seq != after {
            let payload = Message::Text(json!({"seq":seq}).to_string().into());
            if !matches!(
                time::timeout(Duration::from_secs(5), stream.send(payload)).await,
                Ok(Ok(()))
            ) {
                break;
            }
            after = seq;
        }
        tokio::select! {
            _=changes.changed()=>{},
            next=stream.recv()=>if !matches!(next,Some(Ok(Message::Ping(_)|Message::Pong(_)))){break},
        }
    }
    Ok(())
}
