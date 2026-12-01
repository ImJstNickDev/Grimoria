mod admin;

use std::fmt::Write;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::{Problem, Result, events::audit, secure_cookies};

const SECURE_COOKIE: &str = "__Host-grimoria_session";
const LOCAL_COOKIE: &str = "grimoria_session";
const SESSION_SECONDS: i32 = 7 * 24 * 60 * 60;
const TOKEN_BYTES: usize = 32;
const MAX_PASSWORD_CHARS: usize = 128;
// Use the normal Argon2id parameters and a syntactically valid, synthetic digest
// so missing and suspended users incur the same verification cost.
const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c3ludGhldGljLWxvZ2luLWhhc2g$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
static PASSWORD_WORKERS: Semaphore = Semaphore::const_new(4);
static PASSWORD_ADMISSION: Semaphore = Semaphore::const_new(32);

const ACTIVE_SESSION: &str = "SELECT a.id, a.name, a.role, a.username
    FROM grimoria.accounts a JOIN grimoria.sessions s ON a.id = s.account_id
    WHERE s.token_hash = $1 AND s.expires_at > statement_timestamp() AND NOT a.suspended";

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Actor {
    pub id: Uuid,
    pub role: String,
    pub name: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Profile {
    id: Uuid,
    username: String,
    name: String,
    role: String,
}

impl From<Profile> for Actor {
    fn from(profile: Profile) -> Self {
        Self {
            id: profile.id,
            role: profile.role,
            name: profile.name,
        }
    }
}

#[derive(Deserialize)]
struct Registration {
    token: String,
    username: String,
    name: String,
    password: String,
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

#[derive(Serialize)]
struct SetupStatus {
    required: bool,
}

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/setup", get(setup_status).post(setup))
        .route("/api/v1/auth/register", post(register))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/auth/logout", post(logout))
        .merge(admin::routes())
        .layer(DefaultBodyLimit::max(4096))
}

/// Rotate the setup credential on explicit operator request. Return no token
/// once initialization has committed. The database only keeps its digest.
pub async fn issue_setup_token(pool: &PgPool) -> std::result::Result<Option<String>, sqlx::Error> {
    let token = new_token();
    let updated = sqlx::query(
        "UPDATE grimoria.instance_setup SET token_hash = $1
         WHERE singleton AND NOT initialized",
    )
    .bind(token_hash(&token))
    .execute(pool)
    .await?;
    Ok((updated.rows_affected() == 1).then_some(token))
}

pub async fn authenticate(pool: &PgPool, headers: &HeaderMap) -> Result<Actor> {
    Ok(profile(pool, headers).await?.into())
}

/// Revalidate before taking domain locks. An in-flight command holds the actor
/// and session stable until commit so revocation and writes have a defined order.
pub async fn authenticate_in(
    tx: &mut Transaction<'_, Postgres>,
    headers: &HeaderMap,
) -> Result<Actor> {
    let hash = session_hash(headers).ok_or_else(Problem::unauthorized)?;
    let actor = sqlx::query_as::<_, Actor>(
        "SELECT a.id, a.name, a.role
         FROM grimoria.accounts a JOIN grimoria.sessions s ON a.id = s.account_id
         WHERE s.token_hash = $1 AND s.expires_at > statement_timestamp() AND NOT a.suspended
         FOR SHARE OF a",
    )
    .bind(&hash)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::unauthorized)?;
    sqlx::query_scalar::<_, bool>(
        "SELECT true FROM grimoria.sessions
         WHERE token_hash = $1 AND account_id = $2 AND expires_at > statement_timestamp()
         FOR SHARE",
    )
    .bind(hash)
    .bind(actor.id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::unauthorized)?;
    Ok(actor)
}

async fn profile(pool: &PgPool, headers: &HeaderMap) -> Result<Profile> {
    let hash = session_hash(headers).ok_or_else(Problem::unauthorized)?;
    sqlx::query_as(ACTIVE_SESSION)
        .bind(hash)
        .fetch_optional(pool)
        .await?
        .ok_or_else(Problem::unauthorized)
}

async fn setup_status(State(pool): State<PgPool>) -> Result<Json<SetupStatus>> {
    let required =
        sqlx::query_scalar("SELECT NOT initialized FROM grimoria.instance_setup WHERE singleton")
            .fetch_one(&pool)
            .await?;
    Ok(Json(SetupStatus { required }))
}

async fn setup(State(pool): State<PgPool>, Json(input): Json<Registration>) -> Result<Response> {
    let initialize = sqlx::query_as::<_, (bool, bool)>(
        "SELECT initialized, COALESCE(token_hash = $1, false)
         FROM grimoria.instance_setup WHERE singleton",
    )
    .bind(token_hash(&input.token))
    .fetch_one(&pool)
    .await?;
    if initialize.0 {
        return Err(setup_complete());
    }
    if !valid_token(&input.token) || !initialize.1 {
        return Err(Problem::unauthorized());
    }
    let username = account_username(&input.username)?;
    let name = display_name(&input.name)?;
    let password_hash = hash_password(input.password).await?;

    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE grimoria.instance_setup SET initialized = true, token_hash = NULL
         WHERE singleton AND NOT initialized AND token_hash = $1",
    )
    .bind(token_hash(&input.token))
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        let initialized =
            sqlx::query_scalar("SELECT initialized FROM grimoria.instance_setup WHERE singleton")
                .fetch_one(&mut *tx)
                .await?;
        return Err(if initialized {
            setup_complete()
        } else {
            Problem::unauthorized()
        });
    }

    let profile = create_account(&mut tx, &username, name, &password_hash, "owner").await?;
    let cookie = issue_session(&mut tx, profile.id).await?;
    audit(&mut tx, profile.id, None, "instance.setup", profile.id).await?;
    tx.commit().await?;
    Ok(session_response(StatusCode::CREATED, profile, cookie))
}

fn setup_complete() -> Problem {
    Problem::conflict("La configurazione iniziale è già stata completata.")
}

async fn register(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Json(input): Json<Registration>,
) -> Result<Response> {
    if !valid_token(&input.token) {
        return Err(invalid_invite());
    }
    let username = account_username(&input.username)?;
    let name = display_name(&input.name)?;
    let invite_hash = token_hash(&input.token);

    // Check eligibility before spending resources on Argon2. The UPDATE
    // below rechecks all conditions in the account creation transaction.
    let available: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM grimoria.instance_invites
         WHERE token_hash = $1 AND NOT revoked
           AND expires_at > statement_timestamp() AND remaining_uses > 0)",
    )
    .bind(&invite_hash)
    .fetch_one(&pool)
    .await?;
    if !available {
        return Err(invalid_invite());
    }
    let password_hash = hash_password(input.password).await?;

    let mut tx = pool.begin().await?;
    lock_instance_accounts(&mut tx).await?;
    revoke_session(&mut *tx, &headers).await?;
    let used = sqlx::query(
        "UPDATE grimoria.instance_invites SET remaining_uses = remaining_uses - 1
         WHERE token_hash = $1 AND NOT revoked
           AND expires_at > clock_timestamp() AND remaining_uses > 0",
    )
    .bind(invite_hash)
    .execute(&mut *tx)
    .await?;
    if used.rows_affected() == 0 {
        return Err(invalid_invite());
    }
    let profile = create_account(&mut tx, &username, name, &password_hash, "member").await?;
    let cookie = issue_session(&mut tx, profile.id).await?;
    audit(&mut tx, profile.id, None, "account.register", profile.id).await?;
    tx.commit().await?;
    Ok(session_response(StatusCode::CREATED, profile, cookie))
}

fn invalid_invite() -> Problem {
    Problem::bad("Invito non valido o non più disponibile.")
}

async fn login(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Json(input): Json<Credentials>,
) -> Result<Response> {
    let username = account_username(&input.username).map_err(|_| Problem::unauthorized())?;
    if input.password.is_empty() || input.password.chars().count() > MAX_PASSWORD_CHARS {
        return Err(Problem::unauthorized());
    }
    reserve_login_attempt(&pool, &username).await?;

    let candidate = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, password_hash FROM grimoria.accounts WHERE username = $1 AND NOT suspended",
    )
    .bind(&username)
    .fetch_optional(&pool)
    .await?;
    let password_hash = candidate.as_ref().map_or(DUMMY_HASH, |(_, hash)| hash);
    let valid = verify_password(input.password, password_hash.to_owned()).await?;
    let Some((id, password_hash)) = candidate.filter(|_| valid) else {
        return Err(Problem::unauthorized());
    };

    let mut tx = pool.begin().await?;
    lock_instance_accounts(&mut tx).await?;
    // Check again under the account lock. A suspension that committed while
    // Argon2 was running must not be followed by a new session.
    let profile = sqlx::query_as::<_, Profile>(
        "SELECT id, username, name, role FROM grimoria.accounts
         WHERE id = $1 AND password_hash = $2 AND NOT suspended
         FOR SHARE",
    )
    .bind(id)
    .bind(password_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::unauthorized)?;
    revoke_session(&mut *tx, &headers).await?;
    let cookie = issue_session(&mut tx, id).await?;
    tx.commit().await?;
    Ok(session_response(StatusCode::OK, profile, cookie))
}

async fn me(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Json<Profile>> {
    Ok(Json(profile(&pool, &headers).await?))
}

async fn logout(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response> {
    revoke_session(&pool, &headers).await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session_cookie("", 0))],
    )
        .into_response())
}

async fn revoke_session<'e>(
    executor: impl sqlx::Executor<'e, Database = Postgres>,
    headers: &HeaderMap,
) -> Result<()> {
    if let Some(hash) = session_hash(&headers) {
        sqlx::query("DELETE FROM grimoria.sessions WHERE token_hash = $1")
            .bind(hash)
            .execute(executor)
            .await?;
    }
    Ok(())
}

async fn lock_instance_accounts(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query_scalar::<_, bool>(
        "SELECT initialized FROM grimoria.instance_setup WHERE singleton FOR UPDATE",
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(())
}

async fn create_account(
    tx: &mut Transaction<'_, Postgres>,
    username: &str,
    name: &str,
    password_hash: &str,
    role: &str,
) -> Result<Profile> {
    sqlx::query_as(
        "INSERT INTO grimoria.accounts (id, username, name, password_hash, role)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (username) DO NOTHING
         RETURNING id, username, name, role",
    )
    .bind(Uuid::new_v4())
    .bind(username)
    .bind(name)
    .bind(password_hash)
    .bind(role)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Problem::conflict("Il nome utente è già in uso."))
}

async fn issue_session(
    tx: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
) -> Result<HeaderValue> {
    sqlx::query(
        "DELETE FROM grimoria.sessions WHERE account_id = $1
         AND expires_at <= statement_timestamp()",
    )
    .bind(account_id)
    .execute(&mut **tx)
    .await?;
    let token = new_token();
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash, account_id, expires_at)
         VALUES ($1, $2, statement_timestamp() + $3 * interval '1 second')",
    )
    .bind(token_hash(&token))
    .bind(account_id)
    .bind(SESSION_SECONDS)
    .execute(&mut **tx)
    .await?;
    Ok(session_cookie(&token, SESSION_SECONDS))
}

fn session_response(status: StatusCode, profile: Profile, cookie: HeaderValue) -> Response {
    (status, [(header::SET_COOKIE, cookie)], Json(profile)).into_response()
}

fn cookie_name() -> &'static str {
    if secure_cookies() {
        SECURE_COOKIE
    } else {
        LOCAL_COOKIE
    }
}

fn session_cookie(token: &str, max_age: i32) -> HeaderValue {
    let secure = if secure_cookies() { "; Secure" } else { "" };
    let mut value = HeaderValue::from_str(&format!(
        "{}={token}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict{secure}",
        cookie_name(),
    ))
    .expect("generated session cookie contains only valid ASCII");
    value.set_sensitive(true);
    value
}

fn session_hash(headers: &HeaderMap) -> Option<Vec<u8>> {
    let mut session = None;
    for value in headers.get_all(header::COOKIE) {
        for entry in value.to_str().ok()?.split(';') {
            if let Some((name, token)) = entry.trim().split_once('=')
                && name == cookie_name()
            {
                if session.is_some() || !valid_token(token) {
                    return None;
                }
                session = Some(token);
            }
        }
    }
    session.map(token_hash)
}

pub(crate) fn new_token() -> String {
    let mut bytes = [0; TOKEN_BYTES];
    OsRng.fill_bytes(&mut bytes);
    let mut token = String::with_capacity(TOKEN_BYTES * 2);
    for byte in bytes {
        write!(token, "{byte:02x}").expect("writing to a String cannot fail");
    }
    token
}

pub(crate) fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn valid_token(token: &str) -> bool {
    token.len() == TOKEN_BYTES * 2 && token.as_bytes().iter().all(u8::is_ascii_hexdigit)
}

fn account_username(input: &str) -> Result<String> {
    let username = input.trim();
    if !(3..=64).contains(&username.len())
        || !username
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(Problem::bad(
            "Il nome utente deve contenere da 3 a 64 caratteri. Usa lettere ASCII, cifre, punti, trattini o underscore.",
        ));
    }
    Ok(username.to_ascii_lowercase())
}

fn display_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(Problem::bad(
            "Il nome visualizzato deve contenere da 1 a 100 caratteri stampabili.",
        ));
    }
    Ok(name)
}

async fn hash_password(password: String) -> Result<String> {
    if !(12..=MAX_PASSWORD_CHARS).contains(&password.chars().count()) {
        return Err(Problem::bad(
            "La password deve contenere da 12 a 128 caratteri.",
        ));
    }
    password_work(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|_| Problem::internal())
    })
    .await
}

async fn verify_password(password: String, expected: String) -> Result<bool> {
    password_work(move || {
        let hash = PasswordHash::new(&expected).map_err(|_| Problem::internal())?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok())
    })
    .await
}

async fn password_work<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let admission = PASSWORD_ADMISSION
        .try_acquire()
        .map_err(|_| Problem::rate_limited())?;
    let slot = PASSWORD_WORKERS
        .acquire()
        .await
        .map_err(|_| Problem::internal())?;
    tokio::task::spawn_blocking(move || {
        let _admission = admission;
        let _slot = slot;
        operation()
    })
    .await
    .map_err(|_| Problem::internal())?
}

async fn reserve_login_attempt(pool: &PgPool, username: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    // The global bucket bounds Argon2 requests and the rate at which an
    // unauthenticated caller can create distinct username buckets.
    let accepted = if consume_attempt(&mut tx, &[], 120, 60).await? {
        sqlx::query(
            "DELETE FROM grimoria.login_attempts
             WHERE bucket <> ''::bytea AND expires_at <= statement_timestamp()",
        )
        .execute(&mut *tx)
        .await?;
        consume_attempt(&mut tx, &token_hash(username), 8, 300).await?
    } else {
        false
    };
    tx.commit().await?;
    accepted.then_some(()).ok_or_else(Problem::rate_limited)
}

async fn consume_attempt(
    tx: &mut Transaction<'_, Postgres>,
    bucket: &[u8],
    limit: i32,
    duration_seconds: i32,
) -> Result<bool> {
    let count = sqlx::query_scalar::<_, i32>(
        "INSERT INTO grimoria.login_attempts AS attempts (bucket, attempts, expires_at)
         VALUES ($1, 1, statement_timestamp() + $2 * interval '1 second')
         ON CONFLICT (bucket) DO UPDATE SET
           attempts = CASE WHEN attempts.expires_at <= statement_timestamp()
                           THEN 1 ELSE attempts.attempts + 1 END,
           expires_at = CASE WHEN attempts.expires_at <= statement_timestamp()
                             THEN EXCLUDED.expires_at ELSE attempts.expires_at END
         WHERE attempts.expires_at <= statement_timestamp() OR attempts.attempts < $3
         RETURNING attempts.attempts",
    )
    .bind(bucket)
    .bind(duration_seconds)
    .bind(limit)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(count.is_some())
}
