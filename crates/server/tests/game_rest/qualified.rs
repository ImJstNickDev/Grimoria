use super::*;

pub(super) struct Catalog {
    pack: Uuid,
    pub(super) release: Uuid,
}

pub(super) fn reference(entry: &str, revision: i32) -> Value {
    json!({"entryId":entry,"packId":"official.phb-2024","packVersion":"1.3.0","revision":revision})
}

impl Catalog {
    pub(super) async fn install(db: &PgPool, table: &Table) -> Self {
        let pack = Uuid::new_v4();
        let release = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')",
        )
        .bind(pack)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
                 VALUES ($1,$2,'official.phb-2024','1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .execute(db)
    .await
    .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
                 VALUES ($1,'fixture','Fonte sintetica','2024','phb')",
        )
        .bind(release)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
        )
        .bind(table.campaign)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
                 VALUES ($1,'official.phb-2024',$2)",
        )
        .bind(table.campaign)
        .bind(release)
        .execute(db)
        .await
        .unwrap();
        Self { pack, release }
    }

    pub(super) async fn successor(&self, db: &PgPool, table: &Table) -> Self {
        let release = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
             VALUES ($1,$2,'official.phb-2024','1.4.0','Sintetico','{}',repeat('1',64))",
        )
        .bind(release)
        .bind(self.pack)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
             SELECT $1,source_id,name,edition,family FROM grimoria.catalog_sources WHERE release_id=$2",
        )
        .bind(release)
        .bind(self.release)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE grimoria.campaign_catalog_packs SET release_id=$2
             WHERE campaign_id=$1 AND pack_id='official.phb-2024'",
        )
        .bind(table.campaign)
        .bind(release)
        .execute(db)
        .await
        .unwrap();
        Self {
            pack: self.pack,
            release,
        }
    }

    pub(super) async fn entry(
        &self,
        db: &PgPool,
        id: &str,
        kind: &str,
        revision: i32,
        data: Value,
        public: bool,
    ) {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
                     VALUES ($1,$2,$3,'synthetic')",
        )
        .bind(self.pack)
        .bind(id)
        .bind(revision)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries
                    (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                    VALUES ($1,$2,$3,'fixture',$4,$5,'synthetic',$6,$7)")
            .bind(self.release).bind(self.pack).bind(id).bind(kind).bind(revision)
            .bind(if public { "public" } else { "dm" }).bind(json!({"data":data})).execute(db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
                     VALUES ($1,$2,'en',$2,'Contenuto sintetico','{}')")
             .bind(self.release).bind(id).execute(db).await.unwrap();
    }

    pub(super) async fn pin(
        &self,
        db: &PgPool,
        table: &Table,
        character: Uuid,
        entry: &str,
        revision: i32,
    ) {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                     SELECT $1,$2,s.account_id,$3,'character-test',$4,$5,$6 FROM grimoria.character_sheets s WHERE s.campaign_id=$2 AND s.character_id=$3")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(character).bind(self.release)
            .bind(entry).bind(revision).execute(db).await.unwrap();
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn guided_preparation_uses_class_capacity_and_exact_visible_references(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 5).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.paladin";
    let prepared = "progression.phb-2024.fixture-prepared";
    let slots = "progression.phb-2024.fixture-slots";
    let old_a = "spell.phb-2024.fixture-old-a";
    let old_b = "spell.phb-2024.fixture-old-b";
    let fresh_a = "spell.phb-2024.fixture-new-a";
    let fresh_b = "spell.phb-2024.fixture-new-b";
    let high = "spell.phb-2024.fixture-high";
    let automatic = "spell.phb-2024.fixture-automatic";
    let hidden = "spell.phb-2024.fixture-hidden";
    let list = [old_a, old_b, fresh_a, fresh_b, high, automatic, hidden]
        .map(|spell| json!({"target":spell}));
    catalog.entry(&db,class,"class",4,json!({"spellcasting":{
        "ability":"cha","prepared":{"target":prepared},"slots":[{"level":1,"progression":{"target":slots}}],
        "list":{"entries":list},
    }}),true).await;
    for progression in [prepared, slots] {
        catalog
            .entry(
                &db,
                progression,
                "progression",
                1,
                json!({"levels":[{"level":1,"maximum":2}]}),
                true,
            )
            .await;
    }
    for (spell, level, visible) in [
        (old_a, 1, true),
        (old_b, 1, true),
        (fresh_a, 1, true),
        (fresh_b, 1, true),
        (high, 2, true),
        (automatic, 1, true),
        (hidden, 1, false),
    ] {
        catalog
            .entry(&db, spell, "spell", 1, json!({"level":level}), visible)
            .await;
    }
    for (entry, revision) in [(class, 4), (old_a, 1), (old_b, 1), (automatic, 1)] {
        catalog.pin(&db, &table, character, entry, revision).await;
    }
    let source = reference(class, 4);
    let track = format!("{class}@official.phb-2024@1.3.0@4/spells-prepared");
    sqlx::query("UPDATE grimoria.character_sheets SET mode='guided',build=$2,evaluation=$3 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[source]})).bind(json!({
            "spellSelectionTracks":{track: [reference(old_a,1), reference(old_b,1)]},
            "alwaysPreparedSpells":[{"class":source, "entry":reference(automatic,1)}],
        })).execute(&db).await.unwrap();

    let input = table.declaration(&[character], "long").await;
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    let path = format!("/characters/{character}/rests");
    let resolve_path = format!(
        "{}/{}/choices",
        path,
        response.1["restId"].as_str().unwrap()
    );
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let offer = &view["pending"][0]["choices"][0];
    let plan = &offer["choice"]["classes"][0];
    assert_eq!(offer["choice"]["kind"], "prepareSpells", "{view}");
    assert_eq!(plan["capacity"], 2);
    assert_eq!(plan["limit"], 1);
    assert_eq!(plan["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(
        plan["alwaysPrepared"][0]["reference"],
        reference(automatic, 1)
    );

    let command = |prepared: [Value; 2]| {
        resolution(
            &view,
            offer,
            json!({"kind":"prepareSpells","changes":[{"class":source,"prepared":prepared}]}),
        )
    };
    for invalid in [
        [reference(fresh_a, 1), reference(fresh_b, 1)],
        [reference(old_a, 1), reference(high, 1)],
        [reference(old_a, 1), reference(automatic, 1)],
        [reference(old_a, 1), reference(hidden, 1)],
        [reference(old_a, 1), reference(fresh_a, 2)],
    ] {
        let response = table
            .request(
                &table.player,
                Method::POST,
                &resolve_path,
                Some(&command(invalid)),
            )
            .await;
        assert_eq!(response.0, StatusCode::BAD_REQUEST, "{}", response.1);
    }
    let accepted = command([reference(old_a, 1), reference(fresh_a, 1)]);
    let updated = table
        .request(&table.player, Method::POST, &resolve_path, Some(&accepted))
        .await;
    assert_eq!(updated.0, StatusCode::OK, "{}", updated.1);
    let runtime = table
        .request(
            &table.player,
            Method::GET,
            &format!("/characters/{character}/runtime"),
            None,
        )
        .await
        .1;
    let current = &runtime["preparedSpells"][0];
    assert_eq!(current["class"], source);
    assert!(
        current["prepared"]
            .as_array()
            .unwrap()
            .contains(&reference(fresh_a, 1))
    );
    assert!(
        !current["prepared"]
            .as_array()
            .unwrap()
            .contains(&reference(old_b, 1))
    );
    let pin_count: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.catalog_references WHERE character_id=$1 AND entry_id=$2 AND revision=1")
        .bind(character).bind(fresh_a).fetch_one(&db).await.unwrap();
    assert_eq!(pin_count, 1);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolve_path, Some(&accepted))
            .await,
        updated
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn wizard_memorizes_one_spell_from_the_book_after_a_short_rest(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    let wizard = "class.phb-2024.wizard";
    let memorize = "feature.phb-2024.classfeature-wizard-xphb-5-memorize-spell";
    let progression = "progression.phb-2024.fixture-wizard";
    let old_a = "spell.phb-2024.fixture-wizard-a";
    let old_b = "spell.phb-2024.fixture-wizard-b";
    let in_book = "spell.phb-2024.fixture-wizard-book";
    let outside = "spell.phb-2024.fixture-wizard-outside";
    catalog.entry(&db,wizard,"class",4,json!({"spellcasting":{
        "ability":"int","prepared":{"target":progression},"spellbook":{"target":progression},
        "slots":[{"level":1,"progression":{"target":progression}}],
    }}),true).await;
    catalog
        .entry(&db, memorize, "feature", 3, json!({}), true)
        .await;
    catalog
        .entry(
            &db,
            progression,
            "progression",
            1,
            json!({"levels":[{"level":1,"maximum":2}]}),
            true,
        )
        .await;
    for spell in [old_a, old_b, in_book, outside] {
        catalog
            .entry(&db, spell, "spell", 1, json!({"level":1}), true)
            .await;
        sqlx::query(
            "INSERT INTO grimoria.catalog_relations
            (release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES ($1,$2,'addToSpellList',$1,$3)",
        )
        .bind(catalog.release)
        .bind(spell)
        .bind(wizard)
        .execute(&db)
        .await
        .unwrap();
    }
    for (entry, revision) in [
        (wizard, 4),
        (memorize, 3),
        (old_a, 1),
        (old_b, 1),
        (in_book, 1),
    ] {
        catalog.pin(&db, &table, character, entry, revision).await;
    }
    let wizard_ref = reference(wizard, 4);
    let prepared_track = format!("{wizard}@official.phb-2024@1.3.0@4/spells-prepared");
    let book_track = format!("{wizard}@official.phb-2024@1.3.0@4/spellbook");
    sqlx::query("UPDATE grimoria.character_sheets SET mode='guided',build=$2,evaluation=$3 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[wizard_ref,wizard_ref,wizard_ref,wizard_ref,wizard_ref]})).bind(json!({
            "grants":[{"benefit":{"kind":"entry","entry":reference(memorize,3)}}],
            "spellSelectionTracks":{
                prepared_track: [reference(old_a,1), reference(old_b,1)],
                book_track: [reference(old_a,1),reference(old_b,1),reference(in_book,1)],
            },
        })).execute(&db).await.unwrap();

    let path = format!("/characters/{character}/rests");
    let input = table.declaration(&[character], "short").await;
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    let resolve_path = format!(
        "{}/{}/choices",
        path,
        response.1["restId"].as_str().unwrap()
    );
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let offer = &view["pending"][0]["choices"][0];
    let plan = &offer["choice"]["classes"][0];
    assert_eq!(offer["choice"]["kind"], "prepareSpells", "{view}");
    assert_eq!(plan["limit"], 1);
    assert_eq!(plan["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(plan["candidates"][0]["reference"], reference(in_book, 1));
    let choice = resolution(
        &view,
        offer,
        json!({"kind":"prepareSpells","changes":[{
            "class":wizard_ref,"prepared":[reference(old_a,1),reference(in_book,1)]
        }]}),
    );
    let updated = table
        .request(&table.player, Method::POST, &resolve_path, Some(&choice))
        .await;
    assert_eq!(updated.0, StatusCode::OK, "{}", updated.1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn resourceful_preserves_an_existing_excess_and_keeps_only_the_latest_opportunity(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    let resourceful = "trait.phb-2024.human-xphb-resourceful";
    catalog
        .entry(&db, resourceful, "trait", 1, json!({}), true)
        .await;
    catalog.pin(&db, &table, character, resourceful, 1).await;
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(resourceful,1)}}]}))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO grimoria.character_runtime_state (campaign_id,character_id,state) VALUES ($1,$2,$3)")
        .bind(table.campaign).bind(character).bind(json!({
            "inspiration":{"origin":"dungeonMaster"}, "excessInspiration":{"origin":"assignment"}
        })).execute(&db).await.unwrap();
    let rests_path = format!("/characters/{character}/rests");
    let runtime_path = format!("/characters/{character}/runtime");

    let first_input = table.declaration(&[character], "long").await;
    let first = table
        .request(&table.dm, Method::POST, "/rests", Some(&first_input))
        .await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(first.1["participants"][0]["pendingChoices"], 1);
    let first_path = format!(
        "{rests_path}/{}/choices",
        first.1["restId"].as_str().unwrap()
    );
    let first_view = table
        .request(&table.player, Method::GET, &rests_path, None)
        .await
        .1;
    let first_offer = &first_view["pending"][0]["choices"][0];
    assert_eq!(first_offer["choice"]["kind"], "grantResourceful");
    let response = table
        .request(
            &table.player,
            Method::POST,
            &first_path,
            Some(&resolution(
                &first_view,
                first_offer,
                json!({"kind":"grantResourceful"}),
            )),
        )
        .await;
    assert_eq!(response.0, StatusCode::CONFLICT, "{}", response.1);

    let next_input = table.declaration(&[character], "long").await;
    let next = table
        .request(&table.dm, Method::POST, "/rests", Some(&next_input))
        .await;
    assert_eq!(next.0, StatusCode::OK, "{}", next.1);
    let view = table
        .request(&table.player, Method::GET, &rests_path, None)
        .await
        .1;
    let active: Vec<_> = view["pending"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|rest| rest["choices"].as_array().unwrap())
        .collect();
    assert_eq!(active.len(), 1);
    assert_ne!(active[0]["id"], first_offer["id"]);
    let runtime = table
        .request(&table.player, Method::GET, &runtime_path, None)
        .await
        .1;
    let discard = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":runtime["sessionId"],
        "expectedMembershipEpoch":runtime["membershipEpoch"],"expectedRevision":runtime["revision"],
        "operation":{"kind":"discardInspirationExcess"},
    });
    let status = table
        .request(&table.player, Method::POST, &runtime_path, Some(&discard))
        .await;
    assert_eq!(status.0, StatusCode::OK, "{}", status.1);
    let view = table
        .request(&table.player, Method::GET, &rests_path, None)
        .await
        .1;
    let current = view["pending"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rest| rest["restId"] == next.1["restId"])
        .unwrap();
    let selection = resolution(
        &view,
        &current["choices"][0],
        json!({"kind":"grantResourceful"}),
    );
    let path = format!(
        "{rests_path}/{}/choices",
        current["restId"].as_str().unwrap()
    );
    let response = table
        .request(&table.player, Method::POST, &path, Some(&selection))
        .await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&selection))
            .await,
        response
    );
    let state: Value = sqlx::query_scalar(
        "SELECT state FROM grimoria.character_runtime_state WHERE character_id=$1",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(state["inspiration"]["origin"], "dungeonMaster");
    assert_eq!(state["excessInspiration"]["origin"], "resourceful");
}
