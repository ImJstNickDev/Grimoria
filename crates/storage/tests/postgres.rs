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
async fn migrates_created_objects_from_0104_without_changing_the_encounter_archive(db: PgPool) {
    let mut previous = Migrator {
        migrations: Cow::Owned(
            MIGRATIONS
                .iter()
                .filter(|m| m.version <= 104)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    };
    previous.dangerous_set_table_name("public._sqlx_migrations");
    previous.run(&db).await.unwrap();
    let installed = migration_history(&db).await;
    sqlx::raw_sql(
        "INSERT INTO grimoria.accounts (id,username,name,role,password_hash)
         VALUES ('10000000-0000-4000-8000-000000000001','fixture','Fixture','owner','synthetic');
         INSERT INTO grimoria.campaigns (id,name,owner_id)
         VALUES ('10000000-0000-4000-8000-000000000002','Fixture','10000000-0000-4000-8000-000000000001');
         INSERT INTO grimoria.game_sessions (id,campaign_id,started_by)
         VALUES ('10000000-0000-4000-8000-000000000003','10000000-0000-4000-8000-000000000002',
                 '10000000-0000-4000-8000-000000000001');
         INSERT INTO grimoria.combat_encounters (id,campaign_id,session_id,state,ended_at)
         SELECT encounter,'10000000-0000-4000-8000-000000000002','10000000-0000-4000-8000-000000000003',
            jsonb_build_object('createdObjects',jsonb_build_array(jsonb_build_object(
                'id',object_id,'castId',cast_id,'source',jsonb_build_object('entryId','spell.fixture.created'),
                'origin','ordinarySpell','name','Fixture','position','Table','extentFeet',2,
                'materials',jsonb_build_array('gem'),'durationMinutes',10,'elapsedMinutes',elapsed,
                'ended',reason,'contacts',jsonb_build_object('10000000-0000-4000-8000-000000000010','absent')))),
            closed
         FROM (VALUES
              ('10000000-0000-4000-8000-000000000004'::uuid,'10000000-0000-4000-8000-000000000006'::uuid,
               '10000000-0000-4000-8000-000000000008'::uuid,4,NULL::text,NULL::timestamptz),
              ('10000000-0000-4000-8000-000000000005'::uuid,'10000000-0000-4000-8000-000000000007'::uuid,
               '10000000-0000-4000-8000-000000000009'::uuid,10,'expired',clock_timestamp())
         ) AS fixtures(encounter,object_id,cast_id,elapsed,reason,closed)",
    ).execute(&db).await.unwrap();
    let archived: String = sqlx::query_scalar(
        "SELECT state::text FROM grimoria.combat_encounters WHERE ended_at IS NOT NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let url = db.connect_options().to_url_lossy();
    migrate(url.as_str()).await.unwrap();
    let upgraded = migration_history(&db).await;
    assert_complete_history(&upgraded);
    assert_eq!(upgraded[..installed.len()], installed);
    let records: Vec<(String, Option<String>, String, Option<String>, String)> = sqlx::query_as(
        "SELECT cast_id::text,encounter_id::text,record->>'elapsedMinutes',record->>'ended',
                (record->'contacts')::text
         FROM grimoria.campaign_created_objects ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        records,
        vec![
            (
                "10000000-0000-4000-8000-000000000008".into(),
                Some("10000000-0000-4000-8000-000000000004".into()),
                "4".into(),
                None,
                "{}".into()
            ),
            (
                "10000000-0000-4000-8000-000000000009".into(),
                None,
                "10".into(),
                Some("expired".into()),
                "{}".into()
            ),
        ]
    );
    let live_kept_copy: bool = sqlx::query_scalar(
        "SELECT state ? 'createdObjects' FROM grimoria.combat_encounters WHERE ended_at IS NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(!live_kept_copy);
    let archive: String = sqlx::query_scalar(
        "SELECT state::text FROM grimoria.combat_encounters WHERE ended_at IS NOT NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(archive, archived);
    migrate(url.as_str()).await.unwrap();
    assert_eq!(migration_history(&db).await, upgraded);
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
