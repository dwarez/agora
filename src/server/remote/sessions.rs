use super::{Device, State};
use crate::{Actor, Error, Result, dispatch, id, identity, now, server::App, text};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Serialize, serde::Deserialize, sqlx::FromRow)]
pub(super) struct Session {
    pub session: String,
    #[serde(skip)]
    pub(super) actor: String,
    #[serde(skip)]
    pub(super) launch: String,
    #[serde(skip)]
    pub(super) pi: bool,
    pub(super) name: String,
    thread: String,
    title: String,
    #[sqlx(skip)]
    #[serde(
        default,
        rename = "historyAvailable",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub(super) history_available: bool,
}

pub(super) async fn live(app: &App) -> Result<Vec<Session>> {
    Ok(sqlx::query_as("SELECT c.id AS session,c.session AS launch,c.actor,a.harness=?3 AS pi,coalesce(n.name,a.name) AS name,a.thread,t.title
        FROM connections c JOIN actors a ON c.actor=a.id JOIN threads t ON t.id=a.thread
        LEFT JOIN session_names n ON n.actor=c.actor AND n.launch=c.session
        WHERE c.expires>?1 AND a.revoked=0 AND a.harness IN (?2,?3) ORDER BY t.title,name")
        .bind(now()).bind(identity::OMP_STEERING).bind(identity::PI_STEERING).fetch_all(&app.pool).await?)
}

#[derive(serde::Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Metrics {
    #[serde(skip_serializing_if = "Option::is_none")]
    cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<u64>,
}

pub(super) struct Activity {
    seq: u64,
    pub(super) history: bool,
    pub(super) state: String,
    phase: Option<String>,
    since: i64,
    metrics: Option<Metrics>,
    pub(super) actions: Option<super::actions::Snapshot>,
    pub(super) updated: i64,
}

#[derive(Serialize)]
struct Reply {
    text: String,
    at: i64,
    seq: u64,
}

#[derive(Serialize)]
struct Receipt {
    #[serde(skip)]
    id: String,
    nonce: String,
    body: String,
    status: String,
    at: i64,
}

#[derive(Serialize)]
pub(super) struct Grant {
    pub(super) link: String,
    #[serde(flatten)]
    pub(super) session: Session,
    pub(super) steer: bool,
    pub(super) history: bool,
    #[serde(skip)]
    pub(super) question: Option<String>,
    #[serde(skip)]
    turn: Option<String>,
    #[serde(skip)]
    pub(super) connected: bool,
    #[serde(skip)]
    ticket: Option<(String, i64)>,
    #[serde(skip)]
    replies: VecDeque<Reply>,
    #[serde(skip)]
    gap: bool,
    #[serde(skip)]
    receipts: VecDeque<Receipt>,
}

impl Grant {
    pub fn new(session: Session, steer: bool, history: bool) -> Self {
        Grant {
            session,
            steer,
            history,
            link: id(),
            question: None,
            turn: None,
            connected: true,
            ticket: None,
            replies: VecDeque::new(),
            gap: false,
            receipts: VecDeque::new(),
        }
    }

    fn resume(&mut self, live: &Session) -> bool {
        if self.session.session == live.session
            || self.session.actor != live.actor
            || self.session.thread != live.thread
            || self.session.launch != live.launch
            || self.session.pi != live.pi
            || !uuid::Uuid::try_parse(&live.launch).is_ok_and(|id| id.get_version_num() == 4)
        {
            return false;
        }
        self.session = live.clone();
        self.ticket = None;
        self.question = None;
        self.turn = None;
        self.receipts.clear();
        self.connected = true;
        true
    }

    pub(super) fn clear_shared_content(&mut self) {
        self.question = None;
        self.turn = None;
        self.replies.clear();
        self.gap = false;
    }

    fn answer(&mut self, body: &Value, seq: u64) -> Result<()> {
        if self.turn.is_none() || self.turn.as_deref() != body["turn"].as_str() {
            return Ok(());
        }
        let answer = text(body, "reply", 16384)?;
        self.turn = None;
        self.replies.push_back(Reply {
            text: answer.to_owned(),
            seq,
            at: now(),
        });
        let mut size = self.replies.iter().map(|r| r.text.len()).sum::<usize>();
        while size > 32768 || self.replies.len() > 12 {
            size -= self.replies.pop_front().unwrap().text.len();
            self.gap = true;
        }
        Ok(())
    }

    async fn refresh(&mut self, app: &App, connected: bool) -> Result<bool> {
        let mut changed = false;
        if !connected {
            self.question = None;
            changed = self.ticket.take().is_some();
        } else if self.steer
            && self
                .ticket
                .as_ref()
                .is_none_or(|(_, expiry)| *expiry <= now())
        {
            self.ticket = Some((id(), now() + 30000));
            changed = true;
        }
        for receipt in self.receipts.iter_mut().filter(|r| r.status == "open") {
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM messages WHERE id=? AND connection=?")
                    .bind(&receipt.id)
                    .bind(&self.session.session)
                    .fetch_optional(&app.pool)
                    .await?;
            let status = match status.as_deref() {
                Some("acked") => "acked",
                Some("open") if connected => continue,
                Some("open") => "expired",
                _ => "uncertain",
            };
            receipt.status = status.into();
            changed = true;
        }
        Ok(changed)
    }

    pub(super) fn take_ticket(&mut self, request: &Value) -> bool {
        if self.steer
            && self
                .ticket
                .as_ref()
                .is_some_and(|(key, expiry)| request["ticket"] == *key && *expiry > now())
        {
            self.ticket = None;
            return true;
        }
        false
    }

    async fn send(&mut self, app: &App, device: &str, request: &Value) -> Result<()> {
        let body = text(request, "body", 4096)?;
        let nonce = text(request, "nonce", 36)?;
        if uuid::Uuid::try_parse(nonce).is_err() || !self.take_ticket(request) {
            return Err(Error::forbidden("No valid steering grant"));
        }
        let session = &self.session;
        let owner = Actor {
            id: "owner".into(),
            name: "You".into(),
            thread: None,
        };
        let result=dispatch(&app.pool,&owner,"send",json!({"kind":"steer","thread":session.thread,"to":session.actor,"session":session.session,"nonce":format!("remote:{device}:{nonce}"),"body":body})).await?;
        let message = text(&result, "id", 64)?;
        if !self.receipts.iter().any(|r| r.id == message) {
            if self.receipts.len() >= 4 {
                self.receipts.pop_front();
            }
            self.receipts.push_back(Receipt {
                id: message.to_owned(),
                nonce: nonce.to_owned(),
                body: body.to_owned(),
                status: "open".into(),
                at: result["created_at"].as_i64().unwrap_or_else(now),
            });
        }
        app.updates.publish(Some(&session.thread));
        Ok(())
    }
}

impl Device {
    pub fn grant(&mut self, session: &str) -> Option<&mut Grant> {
        self.grants
            .iter_mut()
            .find(|g| g.session.session == session)
    }

    pub async fn request(
        &mut self,
        app: &App,
        activity: &HashMap<String, Activity>,
        request: &Value,
    ) -> Result<Value> {
        if self.grants.is_empty() {
            return Ok(json!({"pending":true,"check":self.check}));
        }
        if request["op"] == "rename" {
            let session = text(request, "session", 64)?;
            let nonce = text(request, "nonce", 36)?;
            let device = self.key.id.clone();
            let grant = self.grant(session).ok_or_else(Error::unauthorized)?;
            if !grant.history
                || !grant.connected
                || uuid::Uuid::try_parse(nonce).is_err()
                || !grant.take_ticket(request)
            {
                return Err(Error::forbidden("No session control permission"));
            }
            let owner = Actor {
                id: "owner".into(),
                name: "You".into(),
                thread: None,
            };
            let result = dispatch(
                &app.pool,
                &owner,
                "rename_session",
                json!({
                    "thread":grant.session.thread,"session":session,"name":request["name"],
                    "nonce":format!("remote:{device}:{nonce}")
                }),
            )
            .await;
            app.updates.publish(Some(&grant.session.thread));
            self.revision = id();
            return match result {
                Err(e) if e.0.is_client_error() => Ok(json!({"error":e.1})),
                other => other,
            };
        }
        if request["op"] == "steer" {
            let device = self.key.id.clone();
            let session = text(request, "session", 64)?;
            if activity.get(session).is_none_or(|a| {
                a.state == "waiting" || a.actions.as_ref().is_some_and(|s| s.busy())
            }) {
                return Err(Error::conflict("Session unavailable"));
            }
            let grant = self.grant(session).ok_or_else(Error::unauthorized)?;
            grant.send(app, &device, request).await?;
            self.revision = id();
            return Ok(json!({"ok":true}));
        }
        if request["op"] != "view" {
            return Err(Error::bad("Unsupported operation"));
        }
        let current = live(app).await?;
        let mut states = Vec::new();
        for grant in &mut self.grants {
            let key = &grant.session.session;
            let live = current.iter().find(|s| s.session == *key);
            if let Some(session) = live
                && session.name != grant.session.name
            {
                grant.session.name.clone_from(&session.name);
                self.revision = id();
            }
            let status = activity.get(key).filter(|_| live.is_some());
            if grant.refresh(app, status.is_some()).await? || grant.connected != status.is_some() {
                grant.connected = status.is_some();
                self.revision = id();
            }
            states.push(status);
        }
        if request["since"] == self.revision {
            return Ok(json!({"unchanged":true}));
        }
        let sessions: Vec<_> = self
            .grants
            .iter()
            .zip(states)
            .map(|(grant, status)| {
                let mut view = json!(grant);
                view["state"] = status.map_or("disconnected", |s| s.state.as_str()).into();
                view["updated"] = status.map_or(self.last_seen, |s| s.updated).into();
                if let Some(status) = status {
                    view["since"] = status.since.into();
                    if grant.history
                        && grant.steer
                        && let Some(actions) = &status.actions
                    {
                        view["actions"] = json!(actions);
                    }
                    if let Some(phase) = &status.phase {
                        view["phase"] = json!(phase);
                    }
                    if let Some(metrics) = &status.metrics {
                        view["metrics"] = json!(metrics);
                    }
                }
                view["ticket"] = json!(grant.ticket.as_ref().map(|t| &t.0));
                view["gap"] = grant.gap.into();
                view["replies"] = json!(grant.replies);
                view["receipts"] = json!(grant.receipts);
                view
            })
            .collect();
        Ok(
            json!({"expires":self.expires,"sessions":sessions,"revision":self.revision,"alerts":self.alerts.view()}),
        )
    }
}

impl State {
    pub fn sharing(&self, connection: &str) -> bool {
        self.devices.values().any(|d| {
            d.active(now())
                && d.grants
                    .iter()
                    .any(|g| !g.history && g.session.session == connection)
        })
    }
}

pub(super) async fn connection<'a>(app: &App, actor: &Actor, body: &'a Value) -> Result<&'a str> {
    let conn = text(body, "connection", 64)?;
    if actor.owner() || actor.thread.as_deref() != body["thread"].as_str() {
        return Err(Error::unauthorized());
    }
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM connections c JOIN actors a ON c.actor=a.id WHERE c.id=? AND c.actor=? AND c.expires>? AND a.harness IN (?,?) AND a.revoked=0)")
        .bind(conn).bind(&actor.id).bind(now()).bind(identity::OMP_STEERING).bind(identity::PI_STEERING)
        .fetch_one(&app.pool).await?;
    if !valid {
        return Err(Error::conflict("Session disconnected"));
    }
    Ok(conn)
}

pub(in crate::server) async fn activity(app: &App, actor: &Actor, body: &Value) -> Result<Value> {
    let state = text(body, "state", 16)?;
    if !matches!(state, "working" | "idle" | "waiting" | "finished") {
        return Err(Error::bad("Unknown session state"));
    }
    let phase = match (state, body.get("phase")) {
        (_, None | Some(Value::Null)) => None,
        ("working", Some(Value::String(s)))
            if matches!(
                s.as_str(),
                "model"
                    | "reading"
                    | "searching"
                    | "editing"
                    | "executing"
                    | "web"
                    | "delegating"
                    | "waiting"
                    | "tool"
                    | "parallel"
            ) =>
        {
            Some(s.as_str())
        }
        ("waiting", Some(Value::String(s)))
            if matches!(s.as_str(), "question" | "approval" | "plan") =>
        {
            Some(s.as_str())
        }
        _ => return Err(Error::bad("Unknown activity phase")),
    };
    let seq = body["seq"]
        .as_u64()
        .ok_or_else(|| Error::bad("Missing activity sequence"))?;
    let mut remote = app.remote.state.lock().await;
    let conn = connection(app, actor, body).await?;
    if !remote.activity.contains_key(conn)
        && remote.devices.values().any(|d| {
            d.grants
                .iter()
                .any(|g| g.session.actor == actor.id && g.session.session != conn)
        })
        && let Some(live) = live(app).await?.into_iter().find(|s| s.session == conn)
    {
        for device in remote.devices.values_mut() {
            if device.grants.iter_mut().any(|grant| grant.resume(&live)) {
                device.revision = id();
            }
        }
    }
    let sharing = remote.sharing(conn);
    let prev = remote.activity.get(conn);
    if prev.is_some_and(|p| p.seq >= seq) {
        return Ok(json!({"ok":true,"sharing":sharing}));
    }
    let actions: Option<super::actions::Snapshot> =
        serde_json::from_value(body["actions"].clone())?;
    if let Some(snapshot) = &actions {
        snapshot.validate()?;
    }
    let metrics: Option<Metrics> = serde_json::from_value(body["metrics"].clone())?;
    if metrics.as_ref().is_some_and(|m| {
        m.cost.is_some_and(|cost| cost < 0.0)
            || m.started_at.is_some_and(|at| at > 8_640_000_000_000_000)
    }) {
        return Err(Error::bad("Invalid usage totals"));
    }
    let since = prev
        .filter(|p| p.state == state && body["turnStart"] != true)
        .map_or_else(now, |p| p.since);
    let changed = prev.is_none_or(|p| {
        p.state != state
            || p.phase.as_deref() != phase
            || p.since != since
            || p.metrics != metrics
            || p.actions != actions
    }) || !body["reply"].is_null();
    let event = match (prev.map(|p| p.state.as_str()), state) {
        (Some("working" | "waiting"), "finished") => Some("finished"),
        (Some(previous), "waiting") if previous != "waiting" => Some("input"),
        _ => None,
    };
    let turn = (sharing && body["turnStart"] == true).then(id);
    if sharing || changed {
        for device in remote.devices.values_mut().filter(|d| d.active(now())) {
            if let Some(grant) = device.grant(conn) {
                if state != "waiting" {
                    grant.question = None;
                }
                if !grant.history && body["turnStart"] == true {
                    grant.turn = turn.clone();
                }
                if !body["reply"].is_null() {
                    grant.answer(body, seq)?;
                }
                if changed {
                    device.revision = id();
                }
            }
        }
    }
    if let Some(event) = event {
        app.remote.outbox.notify(&mut remote, conn, event);
    }
    remote.activity.insert(
        conn.to_owned(),
        Activity {
            seq,
            history: body["history"] == true,
            metrics,
            actions,
            state: state.to_owned(),
            phase: phase.map(str::to_owned),
            since,
            updated: now(),
        },
    );
    let mut result = json!({"ok":true,"sharing":sharing});
    if let Some(turn) = turn {
        result["turn"] = turn.into();
    }
    Ok(result)
}
