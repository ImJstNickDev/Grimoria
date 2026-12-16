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

async fn add_player(db: &PgPool) -> Uuid {
    let other_player = Uuid::from_u128(10);
    sqlx::query(
        "WITH new_account AS (
             INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
             VALUES ($1,'other-player','Altra persona','member','unused') RETURNING id
         )
         INSERT INTO grimoria.memberships (campaign_id,account_id,role)
         SELECT $2,id,'player' FROM new_account",
    )
    .bind(other_player)
    .bind(CAMPAIGN)
    .execute(db)
    .await
    .unwrap();
    other_player
}

async fn reveal(db: &PgPool, release: Uuid, entry: &str) {
    sqlx::query(
        "INSERT INTO grimoria.catalog_entry_revelations
                 (campaign_id,account_id,release_id,entry_id,membership_joined_at)
                 SELECT campaign_id,account_id,$3,$4,joined_at FROM grimoria.memberships
                 WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .bind(release)
    .bind(entry)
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

    reveal(&db, CURRENT_RELEASE, ENTRY).await;
    let revealed = catalog(&db, CHARACTER).await;
    assert_eq!(revealed.find(&old).unwrap().release_id, HISTORICAL_RELEASE);
    assert!(revealed.find_active(&old).is_none());
    assert_eq!(
        revealed.find_active(&current).unwrap().release_id,
        CURRENT_RELEASE
    );

    let other_player = add_player(&db).await;
    let mut tx = db.begin().await.unwrap();
    let other_catalog = active(&mut tx, CAMPAIGN, other_player, false)
        .await
        .unwrap();
    assert!(other_catalog.find_active(&current).is_none());
    tx.commit().await.unwrap();

    sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at=now() WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    assert!(catalog(&db, CHARACTER).await.find(&current).is_none());
    sqlx::query(
        "UPDATE grimoria.memberships
         SET revoked_at=NULL, joined_at=joined_at + interval '1 second'
         WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    let rejoined = catalog(&db, CHARACTER).await;
    assert!(rejoined.find(&old).is_none());
    assert!(rejoined.find(&current).is_none());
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
             CROSS JOIN (VALUES ('lore.test.origin'),('lore.test.transitive'),
                                ('lore.test.annotation'),('lore.test.hidden')) ids(id)
             WHERE r.version='1.0.0';
         INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             SELECT r.id,r.pack_key,v.entry_id,'test','lore',1,v.fingerprint,
                    CASE WHEN v.entry_id='lore.test.hidden' THEN 'dm' ELSE 'public' END,'{\"data\":{}}'
             FROM grimoria.catalog_releases r JOIN grimoria.catalog_revisions v USING(pack_key)
             WHERE r.version='1.0.0' AND v.entry_id LIKE 'lore.%';
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,'en',entry_id,'Synthetic example','{}'
             FROM grimoria.catalog_entries WHERE kind='lore';
         INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
             SELECT id,edge.source,edge.kind,id,edge.target
             FROM grimoria.catalog_releases
             CROSS JOIN (VALUES ('item.test.compass','prerequisite','lore.test.origin'),
                                ('lore.test.origin','/data/choices/0/pool','lore.test.transitive'),
                                ('lore.test.transitive','grants','lore.test.origin'),
                                ('lore.test.origin','/data/choicesLabel/0','lore.test.annotation'),
                                ('lore.test.transitive','grants','lore.test.hidden')) edge(source,kind,target)
             WHERE version='1.0.0';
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
    link.entry_id = "lore.test.transitive".into();
    assert!(guided.find_active(&link).is_some());
    link.entry_id = "lore.test.annotation".into();
    assert!(guided.find_active(&link).is_none());
    link.entry_id = "lore.test.hidden".into();
    assert!(guided.find_active(&link).is_none());

    sqlx::query("DELETE FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1")
        .bind(CAMPAIGN)
        .execute(&mut *tx)
        .await
        .unwrap();
    let historical = with_pins(&mut tx, CAMPAIGN, ACCOUNT, false, CHARACTER)
        .await
        .unwrap();
    link.entry_id = "lore.test.origin".into();
    assert!(historical.find(&link).is_some());
    assert!(historical.find_active(&link).is_none());
    link.entry_id = "lore.test.transitive".into();
    assert!(historical.find(&link).is_some());
    assert!(historical.find_active(&link).is_none());
    link.entry_id = "lore.test.annotation".into();
    assert!(historical.find(&link).is_none());
    link.entry_id = "lore.test.hidden".into();
    assert!(historical.find(&link).is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn builder_names_prefer_an_exact_language_then_a_variant_then_english(db: PgPool) {
    setup(&db).await;
    sqlx::raw_sql(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
             SELECT c.id,r.pack_id,r.id FROM grimoria.campaigns c CROSS JOIN grimoria.catalog_releases r
             WHERE r.version='1.0.0';
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,language,name,'Synthetic example','{}'
             FROM grimoria.catalog_entries
             CROSS JOIN (VALUES ('it-CH','Bussola CH'),('it-IT','Bussola IT'),('it','Bussola')) translations(language,name)
             WHERE revision=1",
    )
    .execute(&db)
    .await
    .unwrap();

    let mut tx = db.begin().await.unwrap();
    let compass = reference("1.0.0", 1);
    let resolve_name = |catalog: ResolvedCatalog| {
        let entry = catalog.find_active(&compass).unwrap();
        assert_eq!(entry.metadata.name, entry.engine.name);
        entry.metadata.name.clone()
    };
    let exact = active(&mut tx, CAMPAIGN, ACCOUNT, false).await.unwrap();
    assert_eq!(resolve_name(exact), "Bussola");

    sqlx::query("DELETE FROM grimoria.catalog_translations WHERE language='it'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let variant = active(&mut tx, CAMPAIGN, ACCOUNT, false).await.unwrap();
    assert_eq!(resolve_name(variant), "Bussola CH");

    sqlx::query("DELETE FROM grimoria.catalog_translations WHERE language LIKE 'it-%'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let english = active(&mut tx, CAMPAIGN, ACCOUNT, false).await.unwrap();
    assert_eq!(resolve_name(english), "Compass");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn preview_reuses_the_catalog_until_language_visibility_or_release_changes(db: PgPool) {
    setup(&db).await;
    sqlx::raw_sql(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
             SELECT c.id,r.pack_id,r.id FROM grimoria.campaigns c CROSS JOIN grimoria.catalog_releases r
             WHERE r.version='1.0.0';
         INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,'it','Bussola','Esempio sintetico','{}'
             FROM grimoria.catalog_entries WHERE revision=1",
    )
    .execute(&db)
    .await
    .unwrap();

    let other_player = add_player(&db).await;
    let cache = super::PreviewCache::default();
    let mut tx = db.begin().await.unwrap();
    let old = reference("1.0.0", 1);
    let initial = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    let repeat = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert!(std::sync::Arc::ptr_eq(&initial, &repeat));
    assert_eq!(repeat.find_active(&old).unwrap().metadata.name, "Bussola");
    let other = cache
        .resolve(&mut tx, CAMPAIGN, other_player)
        .await
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(&initial, &other));

    sqlx::query(
        "INSERT INTO grimoria.catalog_language_preferences (account_id,language) VALUES ($1,'en')",
    )
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    let english = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert_eq!(english.find_active(&old).unwrap().metadata.name, "Compass");
    assert!(!std::sync::Arc::ptr_eq(&repeat, &english));
    let other = cache
        .resolve(&mut tx, CAMPAIGN, other_player)
        .await
        .unwrap();
    assert_eq!(other.find_active(&old).unwrap().metadata.name, "Bussola");

    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1")
        .bind(HISTORICAL_RELEASE)
        .execute(&db)
        .await
        .unwrap();
    let hidden = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert!(hidden.find_active(&old).is_none());

    reveal(&db, CURRENT_RELEASE, ENTRY).await;
    sqlx::query("UPDATE grimoria.campaign_catalog_packs SET release_id=$2 WHERE campaign_id=$1")
        .bind(CAMPAIGN)
        .bind(CURRENT_RELEASE)
        .execute(&db)
        .await
        .unwrap();
    let updated = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    let current = reference("2.0.0", 2);
    assert!(updated.find_active(&old).is_none());
    assert_eq!(
        updated.find_active(&current).unwrap().release_id,
        CURRENT_RELEASE
    );

    let other = cache
        .resolve(&mut tx, CAMPAIGN, other_player)
        .await
        .unwrap();
    assert!(other.find_active(&current).is_none());
    sqlx::query(
        "DELETE FROM grimoria.catalog_entry_revelations WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    let concealed = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert!(concealed.find_active(&current).is_none());

    reveal(&db, CURRENT_RELEASE, ENTRY).await;
    let revealed_again = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert!(std::sync::Arc::ptr_eq(&updated, &revealed_again));

    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at=joined_at + interval '1 second'
         WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    let rejoined = cache.resolve(&mut tx, CAMPAIGN, ACCOUNT).await.unwrap();
    assert!(rejoined.find_active(&current).is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn study_ranks_use_scoped_progressions_and_keep_historical_permissions(db: PgPool) {
    use std::collections::BTreeMap;

    use grimoria_compendium::builder::preparation_rank;
    use serde_json::json;

    use super::spell_progressions;
    use crate::platform::builder::rest_preparation::study_ranks;

    setup(&db).await;
    let wizard = "class.test.study-wizard";
    let pact = "class.test.study-pact";
    let unrelated = "spell.test.unrelated";
    let unrelated_track = "progression.test.unrelated";
    for (entry, kind, data) in [
        (
            wizard,
            "class",
            json!({"spellcasting":{"slots":[
                {"level":1,"progression":{"target":"progression.test.first-slot"}},
                {"level":2,"progression":{"target":"progression.test.second-slot"}}
            ]}}),
        ),
        (
            pact,
            "class",
            json!({"spellcasting":{"pact":{
                "count":{"target":"progression.test.pact-count"},
                "level":{"target":"progression.test.pact-level"}
            }}}),
        ),
        (
            "progression.test.first-slot",
            "progression",
            json!({"levels":[{"level":1,"maximum":1}]}),
        ),
        (
            "progression.test.second-slot",
            "progression",
            json!({"levels":[{"level":1,"maximum":0},{"level":3,"maximum":1}]}),
        ),
        (
            "progression.test.pact-count",
            "progression",
            json!({"levels":[{"level":1,"maximum":1}]}),
        ),
        (
            "progression.test.pact-level",
            "progression",
            json!({"levels":[{"level":1,"maximum":1},{"level":3,"maximum":2}]}),
        ),
        (unrelated, "spell", json!({"level":1})),
        (
            unrelated_track,
            "progression",
            json!({"levels":[{"level":1,"maximum":9}]}),
        ),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             SELECT pack_key,$1,left(version,1)::int,version FROM grimoria.catalog_releases",
        )
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
               (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             SELECT id,pack_key,$1,'test',$2,left(version,1)::int,version,'public',$3
             FROM grimoria.catalog_releases",
        )
        .bind(entry)
        .bind(kind)
        .bind(json!({"data":data}))
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations
               (release_id,entry_id,language,name,description,aliases)
             SELECT release_id,entry_id,'en',entry_id,'Synthetic study example','{}'
             FROM grimoria.catalog_entries WHERE entry_id=$1",
        )
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
         SELECT r.id,x.source,x.kind,r.id,x.target FROM grimoria.catalog_releases r
         CROSS JOIN (VALUES
             ('class.test.study-wizard','/spellcasting/slots/0/progression/target','progression.test.first-slot'),
             ('class.test.study-wizard','/spellcasting/slots/1/progression/target','progression.test.second-slot'),
             ('class.test.study-pact','/spellcasting/pact/count/target','progression.test.pact-count'),
             ('class.test.study-pact','/spellcasting/pact/level/target','progression.test.pact-level')
         ) x(source,kind,target)",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE grimoria.catalog_entries
         SET entry=jsonb_set(entry,'{data,levels,0,maximum}','0')
         WHERE release_id=$1 AND entry_id='progression.test.first-slot'",
    )
    .bind(CURRENT_RELEASE)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE grimoria.catalog_entries
         SET entry=jsonb_set(entry,'{data,levels,1,maximum}','4')
         WHERE release_id=$1 AND entry_id='progression.test.pact-level'",
    )
    .bind(CURRENT_RELEASE)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
         SELECT gen_random_uuid(),$1,$2,$3,'character:' || $3::uuid,e.release_id,e.entry_id,e.revision
         FROM grimoria.catalog_entries e WHERE e.release_id=$4 AND e.kind='class'",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .bind(CHARACTER)
    .bind(HISTORICAL_RELEASE)
    .execute(&db)
    .await
    .unwrap();
    let pact_pack = Uuid::from_u128(12);
    let pact_release = Uuid::from_u128(13);
    sqlx::query(
        "INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'synthetic.study-dependency')",
    )
    .bind(pact_pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,'synthetic.study-dependency','1.0.0','Seconda fonte sintetica','{}',repeat('0',64))",
    ).bind(pact_release).bind(pact_pack).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'test','Seconda fonte sintetica','2024','phb')",
    )
    .bind(pact_release)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
         SELECT $1,entry_id,revision,fingerprint FROM grimoria.catalog_entries WHERE release_id=$2 AND entry_id=$3",
    ).bind(pact_pack).bind(HISTORICAL_RELEASE).bind(pact).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
         SELECT $1,$2,entry_id,source_id,kind,revision,fingerprint,visibility,entry
         FROM grimoria.catalog_entries WHERE release_id=$3 AND entry_id=$4",
    ).bind(pact_release).bind(pact_pack).bind(HISTORICAL_RELEASE).bind(pact).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
         SELECT $1,entry_id,language,name,description,aliases FROM grimoria.catalog_translations WHERE release_id=$2 AND entry_id=$3",
    ).bind(pact_release).bind(HISTORICAL_RELEASE).bind(pact).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_dependencies (release_id,dependency_release_id) VALUES ($1,$2)")
        .bind(pact_release).bind(HISTORICAL_RELEASE).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
         SELECT $1,entry_id,kind,target_release_id,target_entry_id FROM grimoria.catalog_relations WHERE release_id=$2 AND entry_id=$3",
    ).bind(pact_release).bind(HISTORICAL_RELEASE).bind(pact).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
         VALUES (gen_random_uuid(),$1,$2,$3,'character:' || $3::uuid,$4,$5,1)",
    ).bind(CAMPAIGN).bind(ACCOUNT).bind(CHARACTER).bind(pact_release).bind(pact).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
         VALUES ($1,'synthetic.pin',$2)",
    )
    .bind(CAMPAIGN)
    .bind(CURRENT_RELEASE)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(CURRENT_RELEASE)
    .bind(wizard)
    .execute(&db)
    .await
    .unwrap();
    reveal(&db, CURRENT_RELEASE, wizard).await;

    let class = |id: &str, version: &str, revision| EntryRef {
        entry_id: id.into(),
        ..reference(version, revision)
    };
    let historic = class(wizard, "1.0.0", 1);
    let current = class(wizard, "2.0.0", 2);
    let pact = EntryRef {
        pack_id: "synthetic.study-dependency".into(),
        ..class(pact, "1.0.0", 1)
    };
    let classes = BTreeMap::from([
        (historic.clone(), 1),
        (current.clone(), 3),
        (pact.clone(), 3),
    ]);
    let references: Vec<_> = classes.keys().cloned().collect();
    let compare = |catalog: &ResolvedCatalog| {
        let entries = catalog.entries();
        classes
            .iter()
            .filter_map(|(reference, level)| {
                Some((
                    reference.clone(),
                    preparation_rank(&entries, reference, *level)?,
                ))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let mut tx = db.begin().await.unwrap();
    let full = with_pins(&mut tx, CAMPAIGN, ACCOUNT, false, CHARACTER)
        .await
        .unwrap();
    let scoped = spell_progressions(&mut tx, CAMPAIGN, ACCOUNT, CHARACTER, &references)
        .await
        .unwrap();
    assert!(
        full.entries()
            .iter()
            .any(|entry| entry.reference.entry_id == unrelated)
    );
    assert!(
        scoped
            .iter()
            .all(|entry| ![unrelated, unrelated_track].contains(&entry.reference.entry_id.as_str()))
    );
    assert!(scoped.len() < full.entries().len());
    let before = study_ranks(&mut tx, CAMPAIGN, ACCOUNT, CHARACTER, &classes)
        .await
        .unwrap();
    assert_eq!(before, compare(&full));
    assert_eq!(
        before,
        BTreeMap::from([
            (historic.clone(), 1),
            (current.clone(), 2),
            (pact.clone(), 2)
        ])
    );
    tx.commit().await.unwrap();

    let other_campaign = Uuid::from_u128(11);
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id,name,owner_id) VALUES ($1,'Altro tavolo sintetico',$2)",
    )
    .bind(other_campaign)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id,account_id,role) VALUES ($1,$2,'player')",
    )
    .bind(other_campaign)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(other_campaign)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id) VALUES ($1,'synthetic.pin',$2)")
        .bind(other_campaign).bind(CURRENT_RELEASE).execute(&db).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    assert!(
        study_ranks(&mut tx, other_campaign, ACCOUNT, CHARACTER, &classes)
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();

    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id='progression.test.first-slot'")
        .bind(CURRENT_RELEASE).execute(&db).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let restricted = study_ranks(&mut tx, CAMPAIGN, ACCOUNT, CHARACTER, &classes)
        .await
        .unwrap();
    let full = with_pins(&mut tx, CAMPAIGN, ACCOUNT, false, CHARACTER)
        .await
        .unwrap();
    assert_eq!(restricted, compare(&full));
    assert_eq!(
        restricted,
        BTreeMap::from([(historic, 0), (current, 2), (pact.clone(), 2)])
    );
    tx.commit().await.unwrap();

    let withdrawn = sqlx::query(
        "DELETE FROM grimoria.catalog_entry_revelations
         WHERE campaign_id=$1 AND account_id=$2 AND release_id=$3 AND entry_id=$4",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .bind(CURRENT_RELEASE)
    .bind(wizard)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(withdrawn.rows_affected(), 1);
    let mut tx = db.begin().await.unwrap();
    assert_eq!(
        crate::platform::campaigns::role_in(&mut tx, CAMPAIGN, ACCOUNT)
            .await
            .unwrap(),
        "player"
    );
    let unavailable = with_pins(&mut tx, CAMPAIGN, ACCOUNT, false, CHARACTER)
        .await
        .unwrap();
    let after_withdrawal = study_ranks(&mut tx, CAMPAIGN, ACCOUNT, CHARACTER, &classes)
        .await
        .unwrap();
    assert_eq!(after_withdrawal, compare(&unavailable));
    // Neither revision of the concealed Wizard can supply a rank. The Pact
    // class remains public and usable for this member.
    let public = BTreeMap::from([(pact, 2)]);
    assert_eq!(after_withdrawal, public);
    tx.commit().await.unwrap();

    reveal(&db, CURRENT_RELEASE, wizard).await;
    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at=joined_at + interval '1 second'
         WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(CAMPAIGN)
    .bind(ACCOUNT)
    .execute(&db)
    .await
    .unwrap();
    let mut tx = db.begin().await.unwrap();
    let rejoined = study_ranks(&mut tx, CAMPAIGN, ACCOUNT, CHARACTER, &classes)
        .await
        .unwrap();
    assert_eq!(rejoined, public);
}
