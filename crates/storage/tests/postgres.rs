use std::{borrow::Cow, time::Duration};

use grimoria_storage::{PgPool, StorageError, check_ready, migrate, pool};
use sqlx::{
    ConnectOptions,
    migrate::{Migrate, Migrator},
};

static MIGRATIONS: Migrator = sqlx::migrate!();

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn migrates_a_blank_database_once(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    let pool = pool(url.as_str()).unwrap();
    assert!(matches!(
        check_ready(&pool).await,
        Err(StorageError::Schema)
    ));

    migrate(url.as_str()).await.unwrap();
    check_ready(&pool).await.unwrap();
    let installed = migration_history(&db).await;
    assert_complete_history(&installed);

    migrate(url.as_str()).await.unwrap();
    assert_eq!(migration_history(&db).await, installed);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn upgrades_v01_without_rewriting_history_or_data(db: PgPool) {
    let baseline = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 1)
        .unwrap();
    assert_eq!(baseline.sql.as_ref(), "CREATE SCHEMA grimoria;\n");
    let mut v01 = Migrator {
        migrations: Cow::Borrowed(std::slice::from_ref(baseline)),
        ..Migrator::DEFAULT
    };
    v01.dangerous_set_table_name("public._sqlx_migrations");
    v01.run(&db).await.unwrap();
    let installed_v01 = migration_history(&db).await;
    assert_eq!(installed_v01.len(), 1);
    sqlx::raw_sql("CREATE TABLE grimoria.upgrade_probe (marker text); INSERT INTO grimoria.upgrade_probe VALUES ('preserved')")
        .execute(&db)
        .await
        .unwrap();
    assert!(matches!(check_ready(&db).await, Err(StorageError::Schema)));

    let url = db.connect_options().to_url_lossy();
    migrate(url.as_str()).await.unwrap();
    check_ready(&db).await.unwrap();
    let upgraded = migration_history(&db).await;
    assert_complete_history(&upgraded);
    assert_eq!(upgraded[..installed_v01.len()], installed_v01);
    let marker: String = sqlx::query_scalar("SELECT marker FROM grimoria.upgrade_probe")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(marker, "preserved");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn serializes_concurrent_migration_commands(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    let mut lock = db.acquire().await.unwrap();
    lock.lock().await.unwrap();

    let both = async { tokio::try_join!(migrate(url.as_str()), migrate(url.as_str())) };
    let mut both = std::pin::pin!(both);
    assert!(
        tokio::time::timeout(Duration::from_millis(250), &mut both)
            .await
            .is_err()
    );

    lock.unlock().await.unwrap();
    both.await.unwrap();
    check_ready(&db).await.unwrap();
    assert_complete_history(&migration_history(&db).await);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn rejects_modified_migration_history(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    migrate(url.as_str()).await.unwrap();

    sqlx::query("UPDATE public._sqlx_migrations SET checksum = ''::bytea")
        .execute(&db)
        .await
        .unwrap();
    assert!(matches!(check_ready(&db).await, Err(StorageError::Schema)));
    assert!(migrate(url.as_str()).await.is_err());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn rejects_missing_database_without_retrying(db: PgPool) {
    let url = db
        .connect_options()
        .as_ref()
        .clone()
        .database("grimoria_missing_test_db")
        .to_url_lossy();
    let result = tokio::time::timeout(Duration::from_secs(2), migrate(url.as_str())).await;
    match result {
        Ok(Err(StorageError::Database(sqlx::Error::Database(error)))) => {
            assert_eq!(error.code().as_deref(), Some("3D000"));
        }
        other => panic!("expected a missing database error, got {other:?}"),
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bounds_readiness_when_the_database_blocks_the_query(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    migrate(url.as_str()).await.unwrap();
    let mut blocker = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE public._sqlx_migrations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let result = tokio::time::timeout(Duration::from_secs(5), check_ready(&db)).await;
    assert!(matches!(result, Ok(Err(StorageError::Timeout))));
    blocker.rollback().await.unwrap();
}

type MigrationRecord = (i64, bool, Vec<u8>, String, i64);

fn assert_complete_history(history: &[MigrationRecord]) {
    let expected: Vec<_> = MIGRATIONS
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
        .map(|migration| (migration.version, true, migration.checksum.as_ref()))
        .collect();
    let applied: Vec<_> = history
        .iter()
        .map(|(version, success, checksum, _, _)| (*version, *success, checksum.as_slice()))
        .collect();
    assert_eq!(applied, expected);
}

async fn migration_history(db: &PgPool) -> Vec<MigrationRecord> {
    sqlx::query_as(
        "SELECT version, success, checksum, installed_on::text, execution_time
         FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(db)
    .await
    .unwrap()
}
