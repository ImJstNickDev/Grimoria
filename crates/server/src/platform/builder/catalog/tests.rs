use sqlx::{ConnectOptions, PgPool};
use uuid::Uuid;

use super::{EntryRef, ResolvedCatalog, active, active_for, with_pins};

const ACCOUNT: Uuid = Uuid::from_u128(1);
const CAMPAIGN: Uuid = Uuid::from_u128(2);
const CHARACTER: Uuid = Uuid::from_u128(3);
const OTHER_CHARACTER: Uuid = Uuid::from_u128(4);
const HISTORICAL_RELEASE: Uuid = Uuid::from_u128(6);
const CURRENT_RELEASE: Uuid = Uuid::from_u128(7);
const ENTRY: &str = "item.test.compass";

async fn catalog(db: &PgPool, character: Uuid) -> ResolvedCatalog {
    let mut tx = db.begin().await.unwrap();
    with_pins(&mut tx, CAMPAIGN, ACCOUNT, false, character)
        .await
        .unwrap()
}

fn reference(version: &str, revision: i32) -> EntryRef {
    EntryRef {
        pack_id: "synthetic.pin".into(),
        pack_version: version.into(),
        entry_id: ENTRY.into(),
        revision,
    }
}

async fn setup(db: &PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
             VALUES ('00000000-0000-0000-0000-000000000001', 'synthetic', 'Persona sintetica', 'owner', 'unused');
         INSERT INTO grimoria.campaigns (id, name, owner_id)
             SELECT '00000000-0000-0000-0000-000000000002', 'Tavolo sintetico', id FROM grimoria.accounts;
         INSERT INTO grimoria.memberships (campaign_id, account_id, role)
             SELECT id, owner_id, 'player' FROM grimoria.campaigns;
         INSERT INTO grimoria.characters (id, campaign_id, account_id, name)
             SELECT ids.id, m.campaign_id, m.account_id, 'Personaggio sintetico'
             FROM grimoria.memberships m
             CROSS JOIN (VALUES ('00000000-0000-0000-0000-000000000003'::uuid),
                                ('00000000-0000-0000-0000-000000000004')) ids(id);
         INSERT INTO grimoria.character_sheets (character_id, campaign_id, account_id, mode, build, state)
             SELECT id, campaign_id, account_id, 'guided', '{}', '{}' FROM grimoria.characters;
         INSERT INTO grimoria.catalog_packs (id, pack_id)
             VALUES ('00000000-0000-0000-0000-000000000005', 'synthetic.pin');
         INSERT INTO grimoria.catalog_releases (id, pack_key, pack_id, version, name, manifest, digest)
             SELECT versions.id, p.id, p.pack_id, versions.version, 'Sintetico', '{}', repeat('0',64)
             FROM grimoria.catalog_packs p
             CROSS JOIN (VALUES ('00000000-0000-0000-0000-000000000006'::uuid,'1.0.0'),
                                ('00000000-0000-0000-0000-000000000007','2.0.0')) versions(id,version);
         INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
             SELECT id,'test','Fonte sintetica','2024','phb' FROM grimoria.catalog_releases;
         INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             SELECT pack_key,'item.test.compass',left(version,1)::int,version FROM grimoria.catalog_releases;
         INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             SELECT id,pack_key,'item.test.compass','test','item',left(version,1)::int,version,
                    CASE version WHEN '1.0.0' THEN 'public' ELSE 'dm' END,'{\"data\":{}}'
             FROM grimoria.catalog_releases;
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,'en','Compass','Synthetic example','{}' FROM grimoria.catalog_entries;
         INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
             SELECT gen_random_uuid(),s.campaign_id,s.account_id,s.character_id,'character:' || s.character_id,
                    e.release_id,e.entry_id,e.revision
             FROM grimoria.character_sheets s
             CROSS JOIN grimoria.catalog_entries e
             WHERE s.character_id='00000000-0000-0000-0000-000000000003' AND e.revision=1;
         INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset)
             SELECT id, '2024' FROM grimoria.campaigns",
    )
    .execute(db)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn historical_pins_respect_character_scope_and_current_revelations(db: PgPool) {
    setup(&db).await;
    let old = reference("1.0.0", 1);
    let current = reference("2.0.0", 2);
    let retired = catalog(&db, CHARACTER).await;
    assert_eq!(retired.find(&old).unwrap().release_id, HISTORICAL_RELEASE);
    assert!(retired.find_active(&old).is_none());
    assert!(catalog(&db, OTHER_CHARACTER).await.find(&old).is_none());

    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
                 VALUES ($1,'synthetic.pin',$2)",
    )
    .bind(CAMPAIGN)
    .bind(CURRENT_RELEASE)
    .execute(&db)
    .await
    .unwrap();
    let restricted = catalog(&db, CHARACTER).await;
    assert!(restricted.find(&old).is_none());
    assert!(restricted.find(&current).is_none());

    sqlx::query(
        "INSERT INTO grimoria.catalog_entry_revelations
                 (campaign_id,account_id,release_id,entry_id,membership_joined_at)
                 SELECT campaign_id,account_id,$3,$4,joined_at FROM grimoria.memberships
                 WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .bind(CURRENT_RELEASE)
    .bind(ENTRY)
    .execute(&db)
    .await
    .unwrap();
    let revealed = catalog(&db, CHARACTER).await;
    assert_eq!(revealed.find(&old).unwrap().release_id, HISTORICAL_RELEASE);
    assert!(revealed.find_active(&old).is_none());
    assert_eq!(
        revealed.find_active(&current).unwrap().release_id,
        CURRENT_RELEASE
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_ambiguous_live_reference_does_not_replace_an_exact_sheet_pin(db: PgPool) {
    setup(&db).await;
    sqlx::raw_sql(
        "INSERT INTO grimoria.catalog_packs (id,pack_id,campaign_id)
             SELECT '00000000-0000-0000-0000-000000000008','synthetic.pin',id FROM grimoria.campaigns;
         INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,campaign_id,manifest,digest)
             SELECT '00000000-0000-0000-0000-000000000009',id,pack_id,'1.0.0',
                    'Variante della campagna',campaign_id,'{}',repeat('1',64)
             FROM grimoria.catalog_packs WHERE campaign_id IS NOT NULL;
         INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
             SELECT id,'test','Fonte sintetica','2024','phb' FROM grimoria.catalog_releases WHERE campaign_id IS NOT NULL;
         INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             SELECT pack_key,'item.test.compass',1,'variante' FROM grimoria.catalog_releases WHERE campaign_id IS NOT NULL;
         INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             SELECT id,pack_key,'item.test.compass','test','item',1,'variante','public','{\"data\":{}}'
             FROM grimoria.catalog_releases WHERE campaign_id IS NOT NULL;
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT id,'item.test.compass','en','Campaign compass','Synthetic example','{}'
             FROM grimoria.catalog_releases WHERE campaign_id IS NOT NULL;
         INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
             SELECT campaign_id,pack_id,id FROM grimoria.catalog_releases WHERE campaign_id IS NOT NULL",
    )
    .execute(&db)
    .await
    .unwrap();

    let same_reference = reference("1.0.0", 1);
    let pins = catalog(&db, CHARACTER).await;
    assert_eq!(
        pins.find(&same_reference).unwrap().release_id,
        HISTORICAL_RELEASE
    );
    assert!(pins.find_active(&same_reference).is_none());
    assert_eq!(pins.entries().len(), 1);

    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1")
        .bind(HISTORICAL_RELEASE)
        .execute(&db)
        .await
        .unwrap();
    assert!(
        catalog(&db, CHARACTER)
            .await
            .find(&same_reference)
            .is_none()
    );

    let mut tx = db.begin().await.unwrap();
    let active = active_for(
        &mut tx,
        CAMPAIGN,
        ACCOUNT,
        false,
        std::slice::from_ref(&same_reference),
    )
    .await
    .unwrap();
    assert_eq!(
        active.find_active(&same_reference).unwrap().release_id,
        Uuid::from_u128(9)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn guided_resolution_loads_only_lore_linked_to_mechanics(db: PgPool) {
    setup(&db).await;
    sqlx::raw_sql(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             SELECT r.pack_key, ids.id, 1, ids.id
             FROM grimoria.catalog_releases r
             CROSS JOIN (VALUES ('lore.test.origin'),('lore.test.unrelated')) ids(id)
             WHERE r.version='1.0.0';
         INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             SELECT r.id,r.pack_key,v.entry_id,'test','lore',1,v.fingerprint,'public','{\"data\":{}}'
             FROM grimoria.catalog_releases r JOIN grimoria.catalog_revisions v USING(pack_key)
             WHERE r.version='1.0.0' AND v.entry_id LIKE 'lore.%';
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,'en',entry_id,'Synthetic example','{}'
             FROM grimoria.catalog_entries WHERE kind='lore';
         INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
             SELECT id,'item.test.compass','prerequisite',id,'lore.test.origin'
             FROM grimoria.catalog_releases WHERE version='1.0.0';
         INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
             SELECT c.id,r.pack_id,r.id FROM grimoria.campaigns c CROSS JOIN grimoria.catalog_releases r
             WHERE r.version='1.0.0'",
    )
    .execute(&db)
    .await
    .unwrap();
    let mut tx = db.begin().await.unwrap();
    let guided = active(&mut tx, CAMPAIGN, ACCOUNT, false).await.unwrap();
    let mut link = reference("1.0.0", 1);
    link.entry_id = "lore.test.origin".into();
    assert!(guided.find_active(&link).is_some());
    link.entry_id = "lore.test.unrelated".into();
    assert!(guided.find_active(&link).is_none());
}
