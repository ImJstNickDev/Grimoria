//! The Socket.IO transport for authenticated campaign views and commands.
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use socketioxide::{
    SocketIo,
    extract::{AckSender, SocketRef, TryData},
    handler::ConnectHandler,
    socket::Sid,
};
use sqlx::{PgPool, postgres::PgListener};
use time::OffsetDateTime;
use tokio::{
    sync::{Mutex as AsyncMutex, broadcast},
    task::JoinHandle,
    time::{Instant, MissedTickBehavior, interval_at},
};
use uuid::Uuid;

use super::{Problem, Result, auth, events, origin_allowed, people, runtime_timing};

const PROTOCOL_VERSION: u8 = 1;
const PRESENCE_LEASE: Duration = Duration::from_secs(30);
const DELIVERY_INTERVAL: Duration = Duration::from_secs(1);

pub fn routes(db: PgPool) -> Router<PgPool> {
    let (service, io) = SocketIo::builder()
        .ping_interval(Duration::from_secs(10))
        .ping_timeout(Duration::from_secs(10))
        .max_payload(64 * 1024)
        .build_svc();
    let live = Live {
        db,
        delivery: Arc::new(DeliverySignals::new()),
        devices: Arc::new(Mutex::new(HashMap::new())),
    };
    io.ns(
        "/",
        (async || {}).with(move |socket: SocketRef| {
            let live = live.clone();
            async move {
                auth::authenticate(&live.db, &socket.req_parts().headers)
                    .await
                    .map_err(|error| {
                        if error.status == StatusCode::UNAUTHORIZED {
                            "session_invalid"
                        } else {
                            "view_unavailable"
                        }
                    })?;
                // Install handlers before delivering the namespace connect packet.
                Connection::new(live).register(&socket);
                Ok::<(), &'static str>(())
            }
        }),
    );
    Router::new()
        .route_service("/socket.io", service.clone())
        .route_service("/socket.io/", service)
        .route_layer(middleware::from_fn(transport_boundary))
}

async fn transport_boundary(request: Request, next: Next) -> Response {
    let mut response = if origin_allowed(request.headers()) {
        next.run(request).await
    } else {
        Problem::forbidden().into_response()
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[derive(Clone)]
struct Live {
    db: PgPool,
    delivery: Arc<DeliverySignals>,
    devices: Arc<Mutex<HashMap<Sid, OnlineDevice>>>,
}

#[derive(Clone, Copy)]
struct Wake {
    campaign: Uuid,
    recipient: Option<Uuid>,
}

impl Wake {
    fn from_payload(payload: &str) -> Option<Self> {
        let (campaign, recipient) = payload.split_once(':')?;
        Some(Self {
            campaign: campaign.parse().ok()?,
            recipient: if recipient.is_empty() {
                None
            } else {
                Some(recipient.parse().ok()?)
            },
        })
    }

    fn concerns(self, subscription: &Subscription) -> bool {
        self.campaign == subscription.campaign_id
            && self
                .recipient
                .is_none_or(|account| account == subscription.account_id)
    }
}

struct DeliverySignals {
    sender: broadcast::Sender<Wake>,
    listener: OnceLock<JoinHandle<()>>,
}

impl DeliverySignals {
    fn new() -> Self {
        Self {
            sender: broadcast::channel(128).0,
            listener: OnceLock::new(),
        }
    }

    fn subscribe(&self, db: PgPool) -> broadcast::Receiver<Wake> {
        let receiver = self.sender.subscribe();
        if std::env::var("GRIMORIA_REALTIME_WAKE").as_deref() != Ok("0") {
            self.listener
                .get_or_init(|| tokio::spawn(listen_for_outbox(db, self.sender.clone())));
        }
        receiver
    }
}

impl Drop for DeliverySignals {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.get() {
            listener.abort();
        }
    }
}

async fn listen_for_outbox(db: PgPool, sender: broadcast::Sender<Wake>) {
    // Notifications only wake a durable read. The timer still handles missed
    // notifications, idle presence updates, and authorization changes.
    loop {
        let result = async {
            let mut listener = PgListener::connect_with(&db).await?;
            listener.listen(events::WAKE_CHANNEL).await?;
            loop {
                let notification = listener.recv().await?;
                if let Some(wake) = Wake::from_payload(notification.payload()) {
                    let _ = sender.send(wake);
                }
            }
        }
        .await;
        if matches!(result, Err::<(), _>(sqlx::Error::PoolClosed)) {
            return;
        }
        tokio::time::sleep(DELIVERY_INTERVAL).await;
    }
}

struct OnlineDevice {
    campaign_id: Uuid,
    session_id: Uuid,
    account_id: Uuid,
    expires: Instant,
}

impl Live {
    fn set_presence(&self, socket: &SocketRef, account_id: Uuid, sub: &Subscription) {
        let mut devices = self.devices.lock().expect("presence mutex poisoned");
        if sub.scope.role == "player"
            && let Some(session_id) = sub.scope.session_id
            && socket.connected()
        {
            devices.insert(
                socket.id,
                OnlineDevice {
                    campaign_id: sub.campaign_id,
                    session_id,
                    account_id,
                    expires: sub.expires,
                },
            );
        } else {
            devices.remove(&socket.id);
        }
    }

    fn remove_device(&self, socket: Sid) {
        self.devices
            .lock()
            .expect("presence mutex poisoned")
            .remove(&socket);
    }

    async fn players(
        &self,
        campaign_id: Uuid,
        session_id: Uuid,
        viewer: Uuid,
    ) -> Result<Vec<OnlinePlayer>> {
        let online = {
            let mut devices = self.devices.lock().expect("presence mutex poisoned");
            let now = Instant::now();
            devices.retain(|_, device| device.expires > now);
            devices
                .values()
                .filter_map(|device| {
                    (device.campaign_id == campaign_id && device.session_id == session_id)
                        .then_some(device.account_id)
                })
                .collect::<HashSet<_>>()
        };
        if online.is_empty() {
            return Ok(Vec::new());
        }
        let view = people::project(&self.db, campaign_id, viewer).await?;
        if !view
            .people
            .iter()
            .any(|person| person.account_id == viewer && person.role == "dm")
        {
            return Err(Problem::forbidden());
        }
        let mut players: Vec<_> = view
            .people
            .into_iter()
            .filter(|person| person.role == "player" && online.contains(&person.account_id))
            .map(|person| OnlinePlayer {
                account_id: person.account_id,
                display_name: person.display_name,
            })
            .collect();
        players.sort_unstable_by_key(|player| player.account_id);
        Ok(players)
    }
}

#[derive(Clone)]
struct Connection {
    live: Live,
    subscription: Arc<AsyncMutex<Option<Subscription>>>,
}

#[derive(PartialEq, Eq)]
struct Scope {
    role: String,
    session_id: Option<Uuid>,
    joined_at: OffsetDateTime,
}

struct Subscription {
    campaign_id: Uuid,
    account_id: Uuid,
    scope: Scope,
    sync: events::Sync,
    expires: Instant,
    roster: Option<Vec<OnlinePlayer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CampaignInput {
    protocol_version: u8,
    campaign_id: Uuid,
    cursor: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandInput {
    campaign_id: Uuid,
    session_id: Uuid,
    #[serde(flatten)]
    envelope: events::CommandEnvelope,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Delivery<'a> {
    campaign_id: Uuid,
    session_id: Option<Uuid>,
    sync: &'a events::Sync,
}

#[derive(PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct OnlinePlayer {
    account_id: Uuid,
    display_name: String,
}

impl Connection {
    fn new(live: Live) -> Self {
        Self {
            live,
            subscription: Arc::new(AsyncMutex::new(None)),
        }
    }

    fn register(self, socket: &SocketRef) {
        let subscribe = self.clone();
        socket.on("subscribe", move |socket, TryData(input), ack| {
            let subscribe = subscribe.clone();
            async move { subscribe.subscribe(socket, input, ack).await }
        });
        let command = self.clone();
        socket.on("command", move |socket, TryData(input), ack| {
            let command = command.clone();
            async move { command.command(socket, input, ack).await }
        });
        let heartbeat = self.clone();
        socket.on("heartbeat", move |socket, TryData(input), ack| {
            let heartbeat = heartbeat.clone();
            async move { heartbeat.heartbeat(socket, input, ack).await }
        });
        let unsubscribe = self.clone();
        socket.on("unsubscribe", move |socket, TryData(input), ack| {
            let unsubscribe = unsubscribe.clone();
            async move { unsubscribe.unsubscribe(socket, input, ack).await }
        });
        let disconnect = self.live.clone();
        socket.on_disconnect(move |socket: SocketRef| {
            let disconnect = disconnect.clone();
            async move { disconnect.remove_device(socket.id) }
        });

        let socket = socket.clone();
        let mut wakeups = self.live.delivery.subscribe(self.live.db.clone());
        tokio::spawn(async move {
            let mut time = interval_at(Instant::now() + DELIVERY_INTERVAL, DELIVERY_INTERVAL);
            time.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                let wake = tokio::select! {
                    biased;
                    _ = time.tick() => None,
                    wake = wakeups.recv() => match wake {
                        Ok(wake) => Some(wake),
                        Err(broadcast::error::RecvError::Lagged(_)) => None,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                };
                if !socket.connected() {
                    break;
                }
                self.deliver(&socket, wake).await;
            }
        });
    }

    async fn subscribe(&self, socket: SocketRef, input: Parsed<CampaignInput>, ack: AckSender) {
        let mut current = self.subscription.lock().await;
        let loaded = async {
            let input = campaign_input(input)?;
            let actor = auth::authenticate(&self.live.db, &socket.req_parts().headers).await?;
            let scope = self.scope(input.campaign_id, actor.id).await?;
            let sync = events::sync(
                &self.live.db,
                input.campaign_id,
                scope.session_id,
                actor.id,
                input.cursor,
            )
            .await?;
            self.check_delivery(&socket, input.campaign_id, actor.id, &scope)
                .await?;
            Ok((
                actor.id,
                Subscription {
                    campaign_id: input.campaign_id,
                    account_id: actor.id,
                    scope,
                    sync,
                    expires: Instant::now() + PRESENCE_LEASE,
                    roster: None,
                },
            ))
        }
        .await;
        match loaded {
            Ok((account_id, next)) => {
                acknowledge(ack, Ok(next.delivery()));
                self.live.set_presence(&socket, account_id, &next);
                *current = Some(next);
            }
            Err(problem) => acknowledge::<()>(ack, Err(problem)),
        }
    }

    async fn command(&self, socket: SocketRef, input: Parsed<CommandInput>, ack: AckSender) {
        let current = self.subscription.lock().await;
        let result = async {
            let input = input.map_err(|_| Problem::bad("Comando realtime non valido."))?;
            if !current.as_ref().is_some_and(|sub| {
                sub.campaign_id == input.campaign_id
                    && sub.scope.session_id == Some(input.session_id)
                    && sub.expires > Instant::now()
            }) {
                return Err(Problem::missing());
            }
            events::command_authenticated(
                &self.live.db,
                input.campaign_id,
                input.session_id,
                &socket.req_parts().headers,
                input.envelope,
            )
            .await
        }
        .await;
        acknowledge(ack, result);
    }

    async fn heartbeat(&self, socket: SocketRef, input: Parsed<CampaignInput>, ack: AckSender) {
        let mut current = self.subscription.lock().await;
        let result = async {
            let input = campaign_input(input)?;
            let sub = current
                .as_mut()
                .filter(|sub| sub.campaign_id == input.campaign_id && sub.expires > Instant::now())
                .ok_or_else(Problem::missing)?;
            let actor = auth::authenticate(&self.live.db, &socket.req_parts().headers).await?;
            self.scope(input.campaign_id, actor.id).await?;
            sub.expires = Instant::now() + PRESENCE_LEASE;
            Ok(())
        }
        .await;
        acknowledge(ack, result);
    }

    async fn unsubscribe(&self, socket: SocketRef, input: Parsed<CampaignInput>, ack: AckSender) {
        let mut current = self.subscription.lock().await;
        let result = campaign_input(input).map(|input| {
            if current
                .as_ref()
                .is_some_and(|sub| sub.campaign_id == input.campaign_id)
            {
                current.take();
                self.live.remove_device(socket.id);
            }
        });
        acknowledge(ack, result);
    }

    async fn scope(&self, campaign: Uuid, account: Uuid) -> Result<Scope> {
        let (role, session_id, joined_at) = sqlx::query_as(
            "SELECT m.role, s.id, m.joined_at FROM grimoria.memberships m
             JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
             LEFT JOIN grimoria.game_sessions s ON s.campaign_id = m.campaign_id AND s.ended_at IS NULL
             WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.revoked_at IS NULL",
        )
        .bind(campaign)
        .bind(account)
        .fetch_one(&self.live.db)
        .await?;
        Ok(Scope {
            role,
            session_id,
            joined_at,
        })
    }

    async fn deliver(&self, socket: &SocketRef, wake: Option<Wake>) {
        let started_at = runtime_timing::now();
        let mut current = self.subscription.lock().await;
        if let Some(wake) = wake
            && !current.as_ref().is_some_and(|sub| wake.concerns(sub))
        {
            return;
        }
        let actor = match auth::authenticate(&self.live.db, &socket.req_parts().headers).await {
            Ok(actor) => actor,
            Err(problem) if problem.status == StatusCode::UNAUTHORIZED => {
                current.take();
                self.live.remove_device(socket.id);
                revoke(socket, None, "session_invalid");
                let _ = socket.clone().disconnect();
                return;
            }
            Err(_) => {
                if let Some(sub) = current.take() {
                    self.live.remove_device(socket.id);
                    revoke(socket, Some(sub.campaign_id), "view_unavailable");
                }
                return;
            }
        };
        let Some(sub) = current.as_mut() else {
            return;
        };
        let campaign_id = sub.campaign_id;
        if sub.expires <= Instant::now() {
            current.take();
            self.live.remove_device(socket.id);
            revoke(socket, Some(campaign_id), "heartbeat_expired");
            return;
        }
        let scope = match self.scope(campaign_id, actor.id).await {
            Ok(scope) => scope,
            Err(problem) => {
                current.take();
                self.live.remove_device(socket.id);
                let reason = if problem.status == StatusCode::NOT_FOUND {
                    "campaign_access_lost"
                } else {
                    "view_unavailable"
                };
                revoke(socket, Some(campaign_id), reason);
                return;
            }
        };
        let new_scope = scope != sub.scope;
        let cursor = (!new_scope).then_some(sub.sync.cursor).flatten();
        let sync_started_at = runtime_timing::now();
        let sync = match events::sync(
            &self.live.db,
            campaign_id,
            scope.session_id,
            actor.id,
            cursor,
        )
        .await
        {
            Ok(sync) => sync,
            // A concurrent session transition can invalidate the scoped read. The next tick reads the new scope.
            Err(problem) if problem.status == StatusCode::NOT_FOUND => return,
            Err(_) => {
                current.take();
                self.live.remove_device(socket.id);
                revoke(socket, Some(campaign_id), "view_unavailable");
                return;
            }
        };
        let sync_finished_at = runtime_timing::now();
        let changed = new_scope
            || sync.cursor != sub.sync.cursor
            || sync.notifications != sub.sync.notifications;
        if changed {
            if self
                .check_delivery(socket, campaign_id, actor.id, &scope)
                .await
                .is_err()
            {
                return;
            }
            let delivery = Delivery {
                campaign_id,
                session_id: scope.session_id,
                sync: &sync,
            };
            let emit_at = runtime_timing::now();
            if socket.emit("sync", &delivery).is_err() {
                return;
            }
            for event in &sync.events {
                runtime_timing::cursor("delivery_started", event.cursor, started_at);
                runtime_timing::cursor("sync_started", event.cursor, sync_started_at);
                runtime_timing::cursor("sync_finished", event.cursor, sync_finished_at);
                runtime_timing::cursor("socket_emit", event.cursor, emit_at);
            }
            if sync.mode == "snapshot" {
                sub.roster = None;
            }
            sub.sync = sync;
        }
        sub.scope = scope;
        self.live.set_presence(socket, actor.id, sub);
        self.deliver_presence(socket, actor.id, sub).await;
    }

    async fn check_delivery(
        &self,
        socket: &SocketRef,
        campaign_id: Uuid,
        account_id: Uuid,
        scope: &Scope,
    ) -> Result<()> {
        let actor = auth::authenticate(&self.live.db, &socket.req_parts().headers).await?;
        if actor.id != account_id {
            return Err(Problem::unauthorized());
        }
        if &self.scope(campaign_id, account_id).await? != scope {
            return Err(Problem::missing());
        }
        Ok(())
    }

    async fn deliver_presence(&self, socket: &SocketRef, viewer: Uuid, sub: &mut Subscription) {
        let Some(session_id) = sub.scope.session_id.filter(|_| sub.scope.role == "dm") else {
            return;
        };
        let Ok(players) = self.live.players(sub.campaign_id, session_id, viewer).await else {
            return;
        };
        if sub.roster.as_ref() == Some(&players)
            || self
                .check_delivery(socket, sub.campaign_id, viewer, &sub.scope)
                .await
                .is_err()
        {
            return;
        }
        if socket.emit("presence", &json!({ "campaignId": sub.campaign_id, "sessionId": session_id, "players": players })).is_ok() {
            sub.roster = Some(players);
        }
    }
}

impl Subscription {
    fn delivery(&self) -> Delivery<'_> {
        Delivery {
            campaign_id: self.campaign_id,
            session_id: self.scope.session_id,
            sync: &self.sync,
        }
    }
}

type Parsed<T> = std::result::Result<T, socketioxide::ParserError>;

fn campaign_input(input: Parsed<CampaignInput>) -> Result<CampaignInput> {
    match input {
        Ok(input) if input.protocol_version == PROTOCOL_VERSION => Ok(input),
        _ => Err(Problem::bad(
            "Richiesta realtime o versione di protocollo non valida.",
        )),
    }
}

fn acknowledge<T: Serialize>(ack: AckSender, result: Result<T>) {
    let message = match result {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(problem) => json!({
            "ok": false,
            "protocolVersion": PROTOCOL_VERSION,
            "correlationId": Uuid::new_v4(),
            "error": { "code": problem.code, "message": problem.message },
        }),
    };
    let _ = ack.send(&message);
}

fn revoke(socket: &SocketRef, campaign_id: Option<Uuid>, reason: &str) {
    let _ = socket.emit(
        "revoked",
        &json!({ "campaignId": campaign_id, "reason": reason }),
    );
}
