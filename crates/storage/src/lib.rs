use std::{io::ErrorKind, sync::LazyLock, time::Duration};

pub use sqlx::PgPool;
use sqlx::{
    ConnectOptions, PgConnection,
    migrate::{MigrateError, Migrator},
    postgres::{PgConnectOptions, PgPoolOptions},
};
use thiserror::Error;
use tokio::time::{Instant, sleep, timeout, timeout_at};

static MIGRATOR: LazyLock<Migrator> = LazyLock::new(|| {
    let mut migrator = sqlx::migrate!();
    // Creating the schema "grimoria" can change the first schema in PostgreSQL's search path.
    migrator.dangerous_set_table_name("public._sqlx_migrations");
    migrator
});
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(250);
const READINESS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("DATABASE_URL is not a valid PostgreSQL connection URL")]
    Configuration,
    #[error("PostgreSQL operation failed")]
    Database(#[source] sqlx::Error),
    #[error("PostgreSQL migration failed. Check the migration history and database access")]
    Migration(#[source] MigrateError),
    #[error("PostgreSQL schema does not match the embedded migrations")]
    Schema,
    #[error("PostgreSQL operation timed out")]
    Timeout,
}

/// Construct a pool without connecting so the server can start before its database is ready.
pub fn pool(database_url: &str) -> Result<PgPool, StorageError> {
    let options = connect_options(database_url)?;
    Ok(PgPoolOptions::new().connect_lazy_with(options))
}

/// Apply embedded migrations using SQLx's PostgreSQL advisory lock.
pub async fn migrate(database_url: &str) -> Result<(), StorageError> {
    let options = connect_options(database_url)?;
    // Use a dedicated connection so PostgreSQL releases the lock even after a migration error.
    let mut connection = connect_for_migration(&options).await?;
    MIGRATOR
        .run(&mut connection)
        .await
        .map_err(StorageError::Migration)?;
    validate_schema(&mut connection).await
}

async fn connect_for_migration(options: &PgConnectOptions) -> Result<PgConnection, StorageError> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match timeout_at(deadline, options.connect()).await {
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(error))
                if retryable_connect_error(&error)
                    && Instant::now() + CONNECT_RETRY_DELAY < deadline =>
            {
                sleep(CONNECT_RETRY_DELAY).await;
            }
            Ok(Err(error)) => return Err(StorageError::Database(error)),
            Err(_) => return Err(StorageError::Timeout),
        }
    }
}

fn retryable_connect_error(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Io(error) => match error.kind() {
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NetworkUnreachable
            | ErrorKind::HostUnreachable
            | ErrorKind::BrokenPipe
            | ErrorKind::TimedOut
            | ErrorKind::UnexpectedEof => true,
            ErrorKind::PermissionDenied
            | ErrorKind::InvalidInput
            | ErrorKind::InvalidData
            | ErrorKind::Unsupported => false,
            // Docker DNS may briefly lose the service name during a restart.
            // The resolver can report an opaque I/O error with no OS error number.
            _ => error.raw_os_error().is_none(),
        },
        // admin_shutdown, crash_shutdown and cannot_connect_now.
        sqlx::Error::Database(error) => {
            matches!(error.code().as_deref(), Some("57P01" | "57P02" | "57P03"))
        }
        _ => false,
    }
}

/// Check the live database with a deadline covering connection acquisition and queries.
pub async fn check_ready(pool: &PgPool) -> Result<(), StorageError> {
    timeout(READINESS_TIMEOUT, async {
        let mut connection = pool.acquire().await.map_err(StorageError::Database)?;
        validate_schema(&mut connection).await
    })
    .await
    .map_err(|_| StorageError::Timeout)?
}

fn connect_options(database_url: &str) -> Result<PgConnectOptions, StorageError> {
    let valid_scheme = database_url.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("postgres") || scheme.eq_ignore_ascii_case("postgresql")
    });
    if !valid_scheme {
        return Err(StorageError::Configuration);
    }
    database_url
        .parse()
        .map_err(|_| StorageError::Configuration)
}

async fn validate_schema(connection: &mut PgConnection) -> Result<(), StorageError> {
    let applied: Vec<(i64, bool, Vec<u8>)> = sqlx::query_as(
        "SELECT version, success, checksum FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| {
        // PostgreSQL reports undefined_table when the database has never been migrated.
        if error
            .as_database_error()
            .is_some_and(|error| error.code().as_deref() == Some("42P01"))
        {
            StorageError::Schema
        } else {
            StorageError::Database(error)
        }
    })?;

    let applied = applied
        .iter()
        .map(|(version, success, checksum)| (*version, *success, checksum.as_slice()));
    let expected = MIGRATOR
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
        .map(|migration| (migration.version, true, migration.checksum.as_ref()));
    if !expected.eq(applied) {
        return Err(StorageError::Schema);
    }

    let namespace_exists: bool =
        sqlx::query_scalar("SELECT to_regnamespace('grimoria') IS NOT NULL")
            .fetch_one(connection)
            .await
            .map_err(StorageError::Database)?;
    namespace_exists.then_some(()).ok_or(StorageError::Schema)
}
