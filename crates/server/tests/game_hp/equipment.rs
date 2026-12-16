use super::*;

fn path(f: &Fixture, endpoint: &str) -> String {
    format!("/characters/{}/{endpoint}", f.character)
}

fn command(view: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],"operation":operation})
}

async fn insert_item(
    db: &PgPool,
    f: &Fixture,
    definition: Value,
    runtime: Value,
    secrets: Value,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime,secrets) VALUES ($1,$2,$3,1,$4,$5,$6)")
        .bind(id).bind(f.campaign).bind(f.character).bind(definition).bind(runtime).bind(secrets).execute(db).await.unwrap();
    id
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn inventory_seed_keeps_existing_charges_and_does_not_restore_spent_items(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    let id = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character)
        .bind(
            json!({"items":[{"id":id,"quantity":1,"name":"Bacchetta sintetica"}],
                                  "resources":[{"itemChargeFor":id,"current":1,"maximum":3}]}),
        )
        .execute(&db)
        .await
        .unwrap();
    let first = f.get(&f.player, &path(&f, "inventory")).await;
    assert_eq!(first["items"][0]["id"], id.to_string());
    assert_eq!(
        first["items"][0]["gear"]["charges"],
        json!({"current":1,"maximum":3})
    );
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    let operation = json!({"kind":"correctItem","itemId":id,"expectedItemRevision":dm["items"][0]["revision"],"quantity":0,"reason":"Bene esaurito"});
    f.post(&f.dm, &path(&f, "inventory"), command(&dm, operation))
        .await;
    assert_eq!(
        f.get(&f.player, &path(&f, "inventory")).await["items"],
        json!([])
    );
    assert_eq!(
        f.get(&f.player, &path(&f, "inventory")).await["items"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn equipped_private_mechanic_changes_armor_without_disclosing_the_source(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character).bind(json!({"level":1,"abilityScores":{"strength":10,"dexterity":16,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
        .execute(&db).await.unwrap();
    let secret = Uuid::new_v4();
    let item = insert_item(&db,&f,json!({"name":"Anello anonimo","mechanics":{"kind":"magic-item","data":{"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}}),
        json!({"equipped":false,"attuned":false}),json!([{"id":secret,"field":"mechanics","label":"Segreto sintetico","value":null}])).await;
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    f.post(
        &f.dm,
        &path(&f, "inventory"),
        command(&dm, json!({"kind":"equip","itemId":item,"equipped":true})),
    )
    .await;
    let sheet = f.get(&f.player, &path(&f, "sheet")).await;
    assert_eq!(
        sheet["runtimeStatistics"]["values"]["armor.class"]["value"].as_f64(),
        Some(15.0)
    );
    assert_eq!(
        sheet["runtimeStatistics"]["values"]["armor.class"]["contributions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let player = f.get(&f.player, &path(&f, "inventory")).await;
    let raw = player.to_string();
    assert!(!raw.contains(&secret.to_string()));
    assert!(!raw.contains("Segreto sintetico"));
    assert!(
        player["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == item.to_string())
            .unwrap()["gear"]
            .is_null()
    );
    for revealed in [true, false] {
        let dm = f.get(&f.dm, &path(&f, "inventory")).await;
        let held = dm["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == item.to_string())
            .unwrap();
        let recipient = dm["recipients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == f.character.to_string())
            .unwrap();
        f.post(&f.dm,&path(&f,"inventory"),command(&dm,json!({"kind":"revealProperty","itemId":item,
          "expectedItemRevision":held["revision"],"propertyId":secret,"recipientId":recipient["id"],"revealed":revealed}))).await;
        let owner = f.get(&f.player, &path(&f, "inventory")).await;
        let shown = owner["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == item.to_string())
            .unwrap();
        assert_eq!(!shown["gear"].is_null(), revealed);
        assert_eq!(f.get(&f.player,&path(&f,"sheet")).await["runtimeStatistics"]["values"]["armor.class"]["value"].as_f64(),Some(15.0));
    }
}

async fn pin_synthetic_item(db: &PgPool, f: &Fixture, reference: &Value, name: &str, data: Value) {
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    let entry = reference["entryId"].as_str().unwrap();
    let revision = reference["revision"].as_i64().unwrap() as i32;
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,$2)")
        .bind(pack)
        .bind(reference["packId"].as_str().unwrap())
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,$3,$4,'Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .bind(reference["packId"].as_str().unwrap())
    .bind(reference["packVersion"].as_str().unwrap())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'synthetic','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
         VALUES ($1,$2,$3,'synthetic')",
    )
    .bind(pack)
    .bind(entry)
    .bind(revision)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
             (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'synthetic','magic-item',$4,'synthetic','public',$5)",
    )
    .bind(release)
    .bind(pack)
    .bind(entry)
    .bind(revision)
    .bind(json!({"data":data}))
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'en',$3,'Contenuto sintetico','{}')")
        .bind(release).bind(entry).bind(name).execute(db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
             VALUES ($1,$2,$3,$4,'character-test',$5,$6,$7)")
        .bind(Uuid::new_v4()).bind(f.campaign).bind(f.player.id).bind(f.character).bind(release).bind(entry).bind(revision).execute(db).await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn legacy_charged_stack_needs_a_declared_balance_for_each_ambiguous_instance(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    let old = Uuid::new_v4();
    let reference = json!({"packId":"synthetic.gear","packVersion":"1.0.0","revision":1,"entryId":"magic-item.gear.blue-wand"});
    pin_synthetic_item(
        &db,
        &f,
        &reference,
        "Bacchetta blu",
        json!({"charges":{"maximum":5,"recharge":"dawn"}}),
    )
    .await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character)
        .bind(
            json!({"items":[{"id":old,"quantity":2,"name":"Bacchetta blu","reference":reference}],
                                  "resources":[{"itemChargeFor":old,"current":1,"maximum":3}]}),
        )
        .execute(&db)
        .await
        .unwrap();
    let view = f.get(&f.dm, &path(&f, "inventory")).await;
    let items = view["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let saved = items
        .iter()
        .find(|row| row["id"] == old.to_string())
        .unwrap();
    assert_eq!(saved["gear"]["charges"], json!({"current":1,"maximum":3}));
    let unknown = items
        .iter()
        .find(|row| row["id"] != old.to_string())
        .unwrap();
    assert_eq!(
        unknown["gear"]["charges"],
        json!({"current":null,"maximum":5})
    );
    assert_eq!(unknown["gear"]["chargeReconciliationRequired"], true);
    let (status, _) = f
        .request(
            &f.dm,
            Method::POST,
            &path(&f, "inventory"),
            command(&view, json!({"kind":"useItem","itemId":unknown["id"]})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    f.post(
        &f.dm,
        &path(&f, "inventory"),
        command(
            &view,
            json!({"kind":"correctCharges","itemId":unknown["id"],
        "current":2,"maximum":5,"reason":"Saldo attestato al tavolo"}),
        ),
    )
    .await;
    let latest = f.get(&f.dm, &path(&f, "inventory")).await;
    let restored = latest["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == unknown["id"])
        .unwrap();
    assert_eq!(
        restored["gear"]["charges"],
        json!({"current":2,"maximum":5})
    );
    assert_eq!(restored["gear"]["chargeReconciliationRequired"], false);
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn healing_potion_checks_physical_roll_and_commits_hp_and_quantity_together(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":2})).await;
    let reference = json!({"packId":"official.dmg","packVersion":"1.3.0","revision":3,"entryId":"magic-item.dmg.potion-of-healing"});
    pin_synthetic_item(
        &db,
        &f,
        &reference,
        "Pozione sintetica",
        json!({"tags":["p"]}),
    )
    .await;
    let id = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character).bind(json!({"items":[{"id":id,"quantity":2,"name":"Pozione sintetica","reference":reference}]}))
        .execute(&db).await.unwrap();
    f.post(&f.dm, "/sessions", json!({})).await;
    let player = f.get(&f.player, &path(&f, "inventory")).await;
    let other_benefit = command(
        &player,
        json!({"kind":"useItem","itemId":id,"healingRoll":7,"resourceId":Uuid::new_v4()}),
    );
    let (status, _) = f
        .request(
            &f.player,
            Method::POST,
            &path(&f, "inventory"),
            other_benefit,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(f.get(&f.player, &f.hp()).await["hitPoints"]["current"], 4);
    let view = f.get(&f.dm, &path(&f, "inventory")).await;
    let (status, _) = f
        .request(
            &f.dm,
            Method::POST,
            &path(&f, "inventory"),
            command(
                &view,
                json!({"kind":"useItem","itemId":id,"healingRoll":11}),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(f.get(&f.dm, &f.hp()).await["hitPoints"]["current"], 4);
    let use_potion = command(&view, json!({"kind":"useItem","itemId":id,"healingRoll":7}));
    let first = f
        .post(&f.dm, &path(&f, "inventory"), use_potion.clone())
        .await;
    let replay = f.post(&f.dm, &path(&f, "inventory"), use_potion).await;
    assert_eq!(first, replay);
    assert_eq!(
        f.get(&f.dm, &f.hp()).await["hitPoints"],
        json!({"current":9,"maximum":9,"temporary":2})
    );
    assert_eq!(
        f.get(&f.dm, &path(&f, "inventory")).await["items"][0]["quantity"],
        1
    );
    let release = effects::seed_effect_sources(&db, &f).await;
    let source = lifecycle::enter(
        &db,
        release,
        "rimedio-sospeso",
        json!({"version":1,"preventHealing":true}),
    )
    .await;
    let hp = f.get(&f.dm, &f.hp()).await;
    f.post(
        &f.dm,
        &f.hp(),
        command(&hp, json!({"kind":"setCurrent","current":4})),
    )
    .await;
    let endpoint = format!("/characters/{}/effects", f.character);
    let current = f.get(&f.dm, &endpoint).await;
    f.post(
        &f.dm,
        &endpoint,
        command(
            &current,
            json!({"kind":"apply","effect":{
                "name":"","description":"","reference":source,"modifiers":[],"concentration":false
            }}),
        ),
    )
    .await;
    let inventory = f.get(&f.dm, &path(&f, "inventory")).await;
    let potion = command(
        &inventory,
        json!({"kind":"useItem","itemId":id,"healingRoll":7}),
    );
    let receipt = f.post(&f.dm, &path(&f, "inventory"), potion.clone()).await;
    assert_eq!(f.post(&f.dm, &path(&f, "inventory"), potion).await, receipt);
    assert_eq!(f.get(&f.dm, &f.hp()).await["hitPoints"]["current"], 4);
    assert!(
        f.get(&f.dm, &path(&f, "inventory")).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != json!(id) || row["quantity"] == 0)
    );
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn rest_recovers_instance_charges_and_attunes_once_per_short_rest(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    let session = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.game_sessions (id,campaign_id,started_by) VALUES ($1,$2,$3)")
        .bind(session)
        .bind(f.campaign)
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let first = insert_item(
        &db,
        &f,
        json!({"name":"Anello sintetico","mechanics":{"kind":"magic-item","data":{
        "attunement":true,"charges":{"maximum":3,"recharge":"short-rest","amount":1}}}}),
        json!({"equipped":false,"attuned":false,"charges":{"current":0,"maximum":3}}),
        json!([]),
    )
    .await;
    let second = insert_item(
        &db,
        &f,
        json!({"name":"Amuleto sintetico","mechanics":{"kind":"magic-item","data":{
        "attunement":true}}}),
        json!({"equipped":false,"attuned":false}),
        json!([]),
    )
    .await;
    let roster = f.get(&f.dm, "/rests").await;
    let character = roster["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == f.character.to_string())
        .unwrap();
    let rest = f.post(&f.dm,"/rests",json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":roster["membershipEpoch"],
        "expectedSessionId":session,"kind":"short","requirementsConfirmed":true,
        "participants":[{"characterId":f.character,"expectedRevision":character["revision"]}]})).await;
    let inventory = f.get(&f.dm, &path(&f, "inventory")).await;
    let ring = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == first.to_string())
        .unwrap();
    assert_eq!(ring["gear"]["charges"]["current"], 1);
    assert_eq!(ring["gear"]["attunementRestId"], rest["restId"]);
    f.post(
        &f.dm,
        &path(&f, "inventory"),
        command(
            &inventory,
            json!({"kind":"attune","itemId":first,"attuned":true,"restId":rest["restId"]}),
        ),
    )
    .await;
    let next = f.get(&f.dm, &path(&f, "inventory")).await;
    assert_eq!(next["attunement"]["current"], 1);
    let (status, _) = f
        .request(
            &f.dm,
            Method::POST,
            &path(&f, "inventory"),
            command(
                &next,
                json!({"kind":"attune","itemId":second,"attuned":true,"restId":rest["restId"]}),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn item_charge_spending_from_resources_requires_inventory_use(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    let session = f.post(&f.dm, "/sessions", json!({})).await["id"].clone();
    let item = insert_item(
        &db,
        &f,
        json!({"name":"Bacchetta sintetica","mechanics":{"kind":"magic-item","data":{
            "charges":{"maximum":3,"recharge":"short-rest","amount":1}
        }}}),
        json!({"equipped":false,"attuned":false,"charges":{"current":2,"maximum":3}}),
        json!([]),
    )
    .await;
    let inventory = path(&f, "inventory");
    let runtime = path(&f, "runtime");
    let key = format!("item-charge.{item}");
    let charge_pool = |view: &Value| {
        view["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["key"] == key)
            .unwrap()
            .clone()
    };
    let balance = |view: &Value| {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(item))
            .unwrap()["gear"]["charges"]["current"]
            .clone()
    };
    let policy = async |use_item, spend_resource| {
        let current = f.get(&f.dm, "/game/policy").await;
        let (status, changed) = f
            .request(
                &f.dm,
                Method::PUT,
                "/game/policy",
                json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
                    "expectedMembershipEpoch":current["membershipEpoch"],"expectedRevision":current["revision"],
                    "outsideSession":false,"actions":{"currentHp":true,"profile":true},
                    "details":{"inventory":{"use":use_item},"runtime":{"spendResource":spend_resource}}}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{changed}");
    };
    let original = f.get(&f.player, &runtime).await;
    let resource = charge_pool(&original)["id"].clone();
    let spend = json!({"kind":"spendResource","resourceId":resource,"amount":1});
    assert_eq!(charge_pool(&original)["canSpend"], true);

    policy(false, true).await;
    let denied_view = f.get(&f.player, &runtime).await;
    assert_eq!(denied_view["capabilities"]["spendResource"], true);
    assert_eq!(charge_pool(&denied_view)["canSpend"], false);
    for (path, operation, view) in [
        (&runtime, spend.clone(), denied_view),
        (
            &inventory,
            json!({"kind":"useItem","itemId":item,"amount":1}),
            f.get(&f.player, &inventory).await,
        ),
    ] {
        let (status, error) = f
            .request(&f.player, Method::POST, path, command(&view, operation))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
    }
    let unchanged = f.get(&f.player, &runtime).await;
    assert_eq!(unchanged["revision"], original["revision"]);
    assert_eq!(charge_pool(&unchanged)["current"], 2);
    assert_eq!(balance(&f.get(&f.player, &inventory).await), 2);

    let dm_view = f.get(&f.dm, &runtime).await;
    f.post(
        &f.dm,
        &runtime,
        command(
            &dm_view,
            json!({"kind":"correctResource","resourceId":resource,"current":1,"maximum":3}),
        ),
    )
    .await;
    assert_eq!(balance(&f.get(&f.player, &inventory).await), 1);
    let roster = f.get(&f.dm, "/rests").await;
    let participant = roster["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(f.character))
        .unwrap();
    f.post(
        &f.dm,
        "/rests",
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":roster["membershipEpoch"],"expectedSessionId":session,
        "kind":"short","requirementsConfirmed":true,
        "participants":[{"characterId":f.character,"expectedRevision":participant["revision"]}]}),
    )
    .await;
    assert_eq!(balance(&f.get(&f.player, &inventory).await), 2);

    policy(true, false).await;
    let runtime_denied = f.get(&f.player, &runtime).await;
    assert_eq!(runtime_denied["capabilities"]["spendResource"], false);
    assert_eq!(charge_pool(&runtime_denied)["canSpend"], false);
    let (status, error) = f
        .request(
            &f.player,
            Method::POST,
            &runtime,
            command(&runtime_denied, spend.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
    assert_eq!(balance(&f.get(&f.player, &inventory).await), 2);

    policy(true, true).await;
    let allowed = f.get(&f.player, &runtime).await;
    assert_eq!(charge_pool(&allowed)["canSpend"], true);
    let payment = command(&allowed, spend);
    let accepted = f.post(&f.player, &runtime, payment.clone()).await;
    assert_eq!(f.post(&f.player, &runtime, payment).await, accepted);
    assert_eq!(charge_pool(&f.get(&f.player, &runtime).await)["current"], 1);
    assert_eq!(balance(&f.get(&f.player, &inventory).await), 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn imported_item_passive_rechecks_health_equipment_and_attunement(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":5,"maximum":10,"temporary":12})).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character)
        .bind(
            json!({"level":1,"abilityScores":{"strength":10,"dexterity":16,"constitution":10,
            "intelligence":14,"wisdom":10,"charisma":10}}),
        )
        .execute(&db)
        .await
        .unwrap();
    let entry = "magic-item.synthetic.passive-sigil";
    let reference =
        json!({"packId":"qa.passive-item","packVersion":"1.0.0","entryId":entry,"revision":1});
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"qa.passive-item","name":"Passive Fixture",
            "version":"1.0.0","sources":[{"id":"synthetic","name":"Synthetic","family":"test",
                "edition":"system"}],"languages":["en"],"dependencies":[]},
        "entries":[{"id":entry,"kind":"magic-item","source":"synthetic","revision":1,
            "visibility":"public","translations":{"en":{"name":"Passive Sigil","description":"Synthetic example."}},
            "data":{"attunement":true,"rules":{"version":1,"trigger":"itemPassive",
                "requires":{"op":"all","terms":[{"op":"itemState","state":"possessed"},
                    {"op":"itemState","state":"equipped"},{"op":"itemState","state":"attuned"},
                    {"op":"hpThreshold","percent":50,"comparison":"atOrBelow"}]},
                "contributions":[{"stat":"armor.class","operation":"add",
                    "value":{"op":"abilityModifier","ability":"int"}}]}},
            "relations":[]}]
    });
    let installed = f
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/catalog/install")
                .header(header::COOKIE, &f.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(pack.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, bytes) = (
        installed.status(),
        to_bytes(installed.into_body(), 1024 * 1024).await.unwrap(),
    );
    let installed: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{installed}");
    let (status, locked) = f
        .request(
            &f.dm,
            Method::PUT,
            "/catalog/lock",
            json!({"ruleset":"2024","releaseIds":[installed["releaseId"]]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    let session = f.post(&f.dm, "/sessions", json!({})).await["id"].clone();
    let inventory = path(&f, "inventory");
    let assign = command(
        &f.get(&f.dm, &inventory).await,
        json!({"kind":"assign","reward":{
            "kind":"grantItem","distribution":"each","quantity":1,"item":{"reference":reference,
            "secrets":[{"field":"mechanics","label":"Proprietà sintetica","value":null}]}
        }}),
    );
    let item = f.post(&f.dm, &inventory, assign).await["itemId"].clone();
    let armor_class = async |actor: &Actor| {
        f.get(actor, &path(&f, "sheet")).await["runtimeStatistics"]["values"]["armor.class"].clone()
    };
    assert_eq!(armor_class(&f.player).await["value"], 13.0);
    let equip = async |equipped: bool| {
        let view = f.get(&f.dm, &inventory).await;
        f.post(
            &f.dm,
            &inventory,
            command(
                &view,
                json!({"kind":"equip","itemId":item,"equipped":equipped}),
            ),
        )
        .await
    };
    equip(true).await;
    assert_eq!(armor_class(&f.player).await["value"], 13.0);
    let roster = f.get(&f.dm, "/rests").await;
    let rest = f.post(&f.dm, "/rests", json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":roster["membershipEpoch"],"expectedSessionId":session,
        "kind":"short","requirementsConfirmed":true,
        "participants":[{"characterId":f.character,"expectedRevision":roster["participants"][0]["revision"]}]
    })).await;
    let view = f.get(&f.dm, &inventory).await;
    f.post(
        &f.dm,
        &inventory,
        command(
            &view,
            json!({"kind":"attune","itemId":item,"attuned":true,"restId":rest["restId"]}),
        ),
    )
    .await;
    let projected = armor_class(&f.player).await;
    assert_eq!(projected["value"], 15.0);
    assert!(!projected.to_string().contains(entry));
    assert!(armor_class(&f.dm).await.to_string().contains(entry));

    let hp = f.hp();
    let view = f.get(&f.dm, &hp).await;
    f.post(
        &f.dm,
        &hp,
        command(&view, json!({"kind":"setCurrent","current":6})),
    )
    .await;
    assert_eq!(armor_class(&f.player).await["value"], 13.0);
    let view = f.get(&f.dm, &hp).await;
    f.post(
        &f.dm,
        &hp,
        command(&view, json!({"kind":"setCurrent","current":5})),
    )
    .await;
    assert_eq!(armor_class(&f.player).await["value"], 15.0);
    equip(false).await;
    assert_eq!(armor_class(&f.player).await["value"], 13.0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn distinct_catalog_items_without_local_names_can_both_attune(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":8,"maximum":12})).await;
    let session = f.post(&f.dm, "/sessions", json!({})).await["id"].clone();
    let first = json!({"packId":"qa.attunement.one","packVersion":"1.0.0","entryId":"magic-item.qa.synthetic-eyes","revision":1});
    let second = json!({"packId":"qa.attunement.two","packVersion":"1.0.0","entryId":"magic-item.qa.synthetic-ring","revision":1});
    let data = json!({"attunement":true});
    pin_synthetic_item(&db, &f, &first, "Lenti sintetiche", data.clone()).await;
    pin_synthetic_item(&db, &f, &second, "Anello sintetico", data.clone()).await;
    let instance = async |reference: &Value| {
        insert_item(
            &db,
            &f,
            json!({"reference":reference,"mechanics":{"kind":"magic-item","data":data}}),
            json!({"attuned":false}),
            json!([]),
        )
        .await
    };
    let initial = instance(&first).await;
    let distinct = instance(&second).await;
    let duplicate = instance(&first).await;
    let endpoint = path(&f, "inventory");
    let attempt = async |item| {
        let roster = f.get(&f.dm, "/rests").await;
        let rest = f.post(&f.dm,"/rests",json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":roster["membershipEpoch"],"expectedSessionId":session,"kind":"short",
            "requirementsConfirmed":true,"participants":[{"characterId":f.character,"expectedRevision":roster["participants"][0]["revision"]}]})).await;
        let view = f.get(&f.player, &endpoint).await;
        f.request(
            &f.player,
            Method::POST,
            &endpoint,
            command(
                &view,
                json!({"kind":"attune","itemId":item,"attuned":true,"restId":rest["restId"]}),
            ),
        )
        .await
    };
    let (status, result) = attempt(initial).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let (status, result) = attempt(distinct).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let (status, result) = attempt(duplicate).await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    assert_eq!(
        f.get(&f.player, &endpoint).await["attunement"]["current"],
        2
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn typed_attunement_uses_acquired_classes_spells_and_savant_and_checks_legacy_instances(
    db: PgPool,
) {
    let f = Fixture::new(&db, json!({"current":8,"maximum":12})).await;
    let session = f.post(&f.dm, "/sessions", json!({})).await["id"].clone();
    let release = effects::seed_effect_sources(&db, &f).await;
    let wizard = "class.phb-2024.wizard";
    let fighter = "class.phb-2024.fighter";
    let cantrip = "spell.phb-2024.c-0-light";
    let trait_id = "trait.synthetic.light";
    let savant = "feature.tasha.classfeature-artificer-tce-14-magic-item-savant";
    let tasha = Uuid::new_v4();
    let pack = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,'official.tasha')")
        .bind(pack)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
        VALUES($1,$2,'official.tasha','1.5.0','Fixture sintetica','{}',repeat('0',64))",
    )
    .bind(tasha)
    .bind(pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
        VALUES($1,'synthetic','Fixture sintetica','2014','tasha')",
    )
    .bind(tasha)
    .execute(&db)
    .await
    .unwrap();
    for (release, id, revision, kind, data) in [
        (
            release,
            wizard,
            1,
            "class",
            json!({"spellcasting":{"ability":"int","castPolicy":{
            "version":1,"edition":"2024","ritual":"book","focusTags":[]}}}),
        ),
        (release, fighter, 1, "class", json!({})),
        (release, cantrip, 1, "spell", json!({"level":0})),
        (
            release,
            trait_id,
            1,
            "trait",
            json!({"spellGrants":[{"target":cantrip,"minLevel":3,"ability":"int"}]}),
        ),
        (tasha, savant, 5, "feature", json!({})),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
            SELECT pack_key,$2,$3,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .bind(revision)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
            (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            SELECT id,pack_key,$2,'synthetic',$3,$4,'synthetic','public',$5
            FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .bind(kind)
        .bind(revision)
        .bind(json!({"data":data}))
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'en','Fonte sintetica','Fixture','{}')")
            .bind(release).bind(id).execute(&db).await.unwrap();
    }
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,'/spellGrants/0/target',$1,$3)")
        .bind(release).bind(trait_id).bind(cantrip).execute(&db).await.unwrap();
    let pin = async |release: Uuid, id: &str, revision: i32| {
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES(gen_random_uuid(),$1,$2,$3,'test-attunement',$4,$5,$6)",
        )
        .bind(f.campaign)
        .bind(f.player.id)
        .bind(f.character)
        .bind(release)
        .bind(id)
        .bind(revision)
        .execute(&db)
        .await
        .unwrap();
    };
    pin(release, fighter, 1).await;
    pin(release, cantrip, 1).await;
    pin(release, trait_id, 1).await;
    let reference =
        |id| json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":id,"revision":1});
    let grant = |reference| json!({"benefit":{"kind":"entry","entry":reference}});
    let update = async |classes: Value, report: Value, level: u8| {
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(f.character).bind(json!({"classes":classes})).bind(report)
            .bind(json!({"level":level,"abilityScores":{"strength":10,"dexterity":10,"constitution":10,
                "intelligence":10,"wisdom":10,"charisma":10},
                "resources":[{"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
            .execute(&db).await.unwrap();
    };
    let classes = json!([reference(fighter), reference(wizard)]);
    update(
        classes.clone(),
        json!({"grants":[grant(reference(trait_id))]}),
        2,
    )
    .await;
    let class_item = insert_item(&db,&f,json!({"name":"Anello sintetico","mechanics":{"kind":"magic-item","data":{
        "attunementGate":{"version":1,"kind":"class","classIds":["class.phb-2014.wizard",wizard]}}}}),
        json!({"attuned":false}),json!([])).await;
    let wand = insert_item(&db,&f,json!({"name":"Bacchetta sintetica","mechanics":{"kind":"magic-item","data":{
        "attunementGate":{"version":1,"kind":"spellcaster"},"charges":{"maximum":3,"recharge":"none"},
        "modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}}),
        json!({"attuned":true,"equipped":true,"charges":{"current":3,"maximum":3}}),json!([])).await;
    let inventory = path(&f, "inventory");
    let sheet = path(&f, "sheet");
    let armor_class = async || {
        f.get(&f.player, &sheet).await["runtimeStatistics"]["values"]["armor.class"]["value"]
            .as_f64()
    };
    let gear = |view: &Value, item| {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(item))
            .unwrap()["gear"]
            .clone()
    };
    let initial = f.get(&f.player, &inventory).await;
    assert_eq!(gear(&initial, class_item)["attunementEligible"], false);
    assert_eq!(gear(&initial, wand)["canUse"], false);
    assert_eq!(armor_class().await, Some(10.0));
    let request = |view: &Value, item, operation| {
        command(
            view,
            json!({"kind":operation,"itemId":item,"attuned":true,"confirmRequirement":true}),
        )
    };
    assert_eq!(
        f.request(
            &f.player,
            Method::POST,
            &inventory,
            request(&initial, class_item, "attune")
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        f.request(
            &f.player,
            Method::POST,
            &inventory,
            command(&initial, json!({"kind":"useItem","itemId":wand}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, wand)["charges"]["current"],
        3
    );

    pin(release, wizard, 1).await;
    let view = f.get(&f.player, &inventory).await;
    assert_eq!(gear(&view, class_item)["attunementEligible"], true);
    assert_eq!(gear(&view, class_item)["requiresConfirmation"], false);
    assert_eq!(gear(&view, wand)["attunementEligible"], false);
    let roster = f.get(&f.dm, "/rests").await;
    let rest = f.post(&f.dm,"/rests",json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":roster["membershipEpoch"],
        "expectedSessionId":session,"kind":"short","requirementsConfirmed":true,
        "participants":[{"characterId":f.character,"expectedRevision":roster["participants"][0]["revision"]}]})).await;
    let view = f.get(&f.player, &inventory).await;
    let attune = command(
        &view,
        json!({"kind":"attune","itemId":class_item,"attuned":true,"restId":rest["restId"]}),
    );
    let receipt = f.post(&f.player, &inventory, attune.clone()).await;
    assert_eq!(f.post(&f.player, &inventory, attune).await, receipt);
    update(classes.clone(),json!({"spellSelectionTracks":{format!("{wizard}@official.phb-2024@1.3.0@1/spell-cantrips"):[reference(cantrip)]}}),2).await;
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, wand)["canUse"],
        true
    );
    update(
        json!([reference(fighter)]),
        json!({"grants":[grant(reference(trait_id))]}),
        3,
    )
    .await;
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, wand)["canUse"],
        true
    );
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, class_item)["attunementEligible"],
        false
    );

    let savant_ref =
        json!({"packId":"official.tasha","packVersion":"1.5.0","entryId":savant,"revision":5});
    pin(tasha, savant, 5).await;
    update(json!([reference(fighter)]), json!({}), 2).await;
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, wand)["canUse"],
        false
    );
    update(
        json!([reference(fighter)]),
        json!({"grants":[grant(savant_ref)]}),
        2,
    )
    .await;
    let with_savant = f.get(&f.player, &inventory).await;
    assert_eq!(gear(&with_savant, wand)["canUse"], true);
    assert_eq!(gear(&with_savant, class_item)["attunementEligible"], true);
    assert_eq!(armor_class().await, Some(12.0));
    let runtime = path(&f, "runtime");
    let resource = f.get(&f.player, &runtime).await["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pool| pool["key"] == format!("item-charge.{wand}"))
        .unwrap()["id"]
        .clone();

    update(json!([reference(fighter)]), json!({}), 2).await;
    let view = f.get(&f.player, &runtime).await;
    assert_eq!(
        f.request(
            &f.player,
            Method::POST,
            &runtime,
            command(
                &view,
                json!({
                    "kind":"spendResource","resourceId":resource,"amount":1
                })
            )
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(armor_class().await, Some(10.0));
    let reconciliation = |view: &Value| {
        command(
            view,
            json!({"kind":"attune","itemId":wand,"attuned":true,"overrideReason":"Deroga sintetica"}),
        )
    };
    assert_eq!(
        f.request(
            &f.player,
            Method::POST,
            &inventory,
            reconciliation(&f.get(&f.player, &inventory).await)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    f.post(
        &f.dm,
        &inventory,
        reconciliation(&f.get(&f.dm, &inventory).await),
    )
    .await;
    assert_eq!(
        gear(&f.get(&f.player, &inventory).await, wand)["canUse"],
        true
    );
    assert_eq!(armor_class().await, Some(12.0));
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn legacy_blank_caption_recovers_the_exact_pin_only_for_authorized_readers(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    let id = Uuid::new_v4();
    let reference = json!({"packId":"synthetic.gear","packVersion":"1.0.0","revision":1,"entryId":"magic-item.gear.reserved-name"});
    pin_synthetic_item(
        &db,
        &f,
        &reference,
        "Nome sintetico riservato",
        json!({"rarity":"rare"}),
    )
    .await;
    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='dm' WHERE entry_id=$1")
        .bind(reference["entryId"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character).bind(json!({"items":[{"id":id,"quantity":1,"name":"","description":"","reference":reference}]}))
        .execute(&db).await.unwrap();
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    assert_eq!(dm["items"][0]["name"], "Nome sintetico riservato");
    assert_eq!(dm["items"][0]["description"], "Contenuto sintetico");
    sqlx::query("UPDATE grimoria.inventory_items SET definition=definition || '{\"name\":\"\"}'::jsonb WHERE id=$1")
        .bind(id).execute(&db).await.unwrap();
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    assert_eq!(dm["items"][0]["name"], "Nome sintetico riservato");
    let player = f.get(&f.player, &path(&f, "inventory")).await;
    assert_eq!(player["items"][0]["name"], "Oggetto non identificato");
    assert!(player["items"][0]["gear"].is_null());
    assert!(player["items"][0]["reference"].is_null());
    assert!(!player.to_string().contains("Nome sintetico riservato"));
    assert!(!player.to_string().contains("Contenuto sintetico"));
    let original: String = sqlx::query_scalar(
        "SELECT state #>> '{items,0,name}' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(f.character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(original.is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn non_favorite_weapon_has_operational_details_and_equipping_updates_favorites(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    super::offense::seed_entries(&db, &f).await;
    f.post(&f.dm, "/sessions", json!({})).await;
    let old = f.get(&f.player, &path(&f, "runtime")).await;
    let legacy = old["eligibleFavorites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "weapon")
        .unwrap();
    f.post(
        &f.player,
        &path(&f, "runtime"),
        command(
            &old,
            json!({"kind":"setFavorite","favoriteId":legacy["id"],"selected":true}),
        ),
    )
    .await;
    let view = f.get(&f.player, &path(&f, "inventory")).await;
    let item = &view["items"][0];
    let weapon = &item["gear"]["weapon"];
    assert_eq!(weapon["abilities"], json!(["str"]));
    assert_eq!(weapon["proficient"], true);
    assert_eq!(weapon["attackBonus"], 1);
    assert_eq!(
        weapon["damage"],
        json!([{"formula":"1d6-1","damageType":"Fuoco sintetico"}])
    );
    let initial = f.get(&f.player, &path(&f, "runtime")).await;
    assert!(
        initial["eligibleFavorites"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] != "weapon")
    );
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    f.post(
        &f.dm,
        &path(&f, "inventory"),
        command(
            &dm,
            json!({"kind":"equip","itemId":item["id"],"equipped":true}),
        ),
    )
    .await;
    let active = f.get(&f.player, &path(&f, "runtime")).await;
    let favorite = active["eligibleFavorites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "weapon")
        .unwrap();
    assert_eq!(favorite["itemId"], item["id"]);
    assert_eq!(favorite["attackBonus"], 1);
    assert_eq!(active["favorites"][0]["itemId"], item["id"]);

    f.post(
        &f.player,
        &path(&f, "runtime"),
        command(
            &active,
            json!({"kind":"setFavorite","favoriteId":favorite["id"],"selected":true}),
        ),
    )
    .await;
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    f.post(
        &f.dm,
        &path(&f, "inventory"),
        command(
            &dm,
            json!({"kind":"equip","itemId":item["id"],"equipped":false}),
        ),
    )
    .await;
    assert_eq!(
        f.get(&f.player, &path(&f, "runtime")).await["favorites"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn assigned_weapon_uses_owned_versioned_properties_without_a_builder_pin(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    super::offense::seed_entries(&db, &f).await;
    let entry = "weapon.offense.staff";
    let property = "rule.phb-2024.itemproperty-reach";
    let (release, pack): (Uuid, Uuid) = sqlx::query_as(
        "SELECT id,pack_key FROM grimoria.catalog_releases WHERE pack_id='synthetic.offense'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint) VALUES ($1,$2,1,'synthetic')")
        .bind(pack).bind(property).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        VALUES ($1,$2,$3,'synthetic','rule',1,'synthetic','public','{\"data\":{}}')")
        .bind(release).bind(pack).bind(property).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
        VALUES ($1,$2,'en','Portata sintetica','Dettaglio sintetico della proprietà','{}')")
        .bind(release).bind(property).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'references',$1,$3)")
        .bind(release).bind(entry).bind(property).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data}',(entry->'data') || $3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(entry).bind(json!({"properties":[{"target":property}],"weightLb":4,"cost":{"amount":500,"currency":{"target":"currency.phb-2024.copper-piece"}}}))
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM grimoria.catalog_references WHERE character_id=$1 AND entry_id=$2")
        .bind(f.character)
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state-'items' WHERE character_id=$1")
        .bind(f.character)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(f.campaign)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id) VALUES ($1,'synthetic.offense',$2)")
        .bind(f.campaign).bind(release).execute(&db).await.unwrap();
    let reference =
        json!({"packId":"synthetic.offense","packVersion":"1.0.0","revision":1,"entryId":entry});
    let dm = f.get(&f.dm, &path(&f, "inventory")).await;
    f.post(&f.dm,&path(&f,"inventory"),command(&dm,json!({"kind":"assign","reward":{"kind":"grantItem","quantity":1,"distribution":"each","item":{"reference":reference}}}))).await;
    let player = f.get(&f.player, &path(&f, "inventory")).await;
    assert_eq!(player["items"][0]["gear"]["weapon"]["reachFeet"], 10);
    assert_eq!(
        player["items"][0]["gear"]["weapon"]["properties"][0]["description"],
        "Dettaglio sintetico della proprietà"
    );
    assert_eq!(
        player["items"][0]["details"]["origin"]["label"],
        "Fonte sintetica"
    );
    assert_eq!(
        player["items"][0]["details"]["weightLb"].as_f64(),
        Some(4.0)
    );
    assert_eq!(
        player["items"][0]["details"]["value"]["amount"].as_f64(),
        Some(500.0)
    );
    assert_eq!(player["items"][0]["details"]["value"]["denomination"], "cp");
    let stored:bool=sqlx::query_scalar("SELECT EXISTS (SELECT FROM grimoria.catalog_references WHERE character_id=$1 AND entry_id IN ($2,$3))")
        .bind(f.character).bind(entry).bind(property).fetch_one(&db).await.unwrap();
    assert!(!stored);
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(property)
    .execute(&db)
    .await
    .unwrap();
    let hidden = f.get(&f.player, &path(&f, "inventory")).await;
    assert_eq!(
        hidden["items"][0]["gear"]["weapon"]["properties"],
        json!([])
    );
    assert!(
        !hidden
            .to_string()
            .contains("Dettaglio sintetico della proprietà")
    );
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn pearl_spends_one_instance_charge_for_one_eligible_spell_slot(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":4,"maximum":9,"temporary":0})).await;
    f.post(&f.dm, "/sessions", json!({})).await;
    let reference = json!({"packId":"official.dmg","packVersion":"1.3.0","revision":3,"entryId":"magic-item.dmg.pearl-of-power"});
    let data = json!({"attunement":true,"attunementRequirement":"by a spellcaster"});
    pin_synthetic_item(&db, &f, &reference, "Perla sintetica", data.clone()).await;
    let pearl=insert_item(&db,&f,json!({"reference":reference,"name":"Perla sintetica","mechanics":{"kind":"magic-item","data":data}}),
        json!({"equipped":false,"attuned":true,"charges":{"current":1,"maximum":1}}),json!([])).await;
    let eligible = Uuid::new_v4();
    let higher = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(f.character).bind(json!({"resources":[
            {"id":eligible,"kind":"spellSlot","slotLevel":2,"name":"Secondo livello","current":1,"maximum":3},
            {"id":higher,"kind":"spellSlot","slotLevel":4,"name":"Quarto livello","current":0,"maximum":1},
        ]})).execute(&db).await.unwrap();
    let player = f.get(&f.player, &path(&f, "inventory")).await;
    let invalid = command(
        &player,
        json!({"kind":"useItem","itemId":pearl,"resourceId":higher}),
    );
    let (status, _) = f
        .request(&f.player, Method::POST, &path(&f, "inventory"), invalid)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let valid = command(
        &player,
        json!({"kind":"useItem","itemId":pearl,"resourceId":eligible}),
    );
    let committed = f
        .post(&f.player, &path(&f, "inventory"), valid.clone())
        .await;
    assert_eq!(
        committed,
        f.post(&f.player, &path(&f, "inventory"), valid).await
    );
    let after = f.get(&f.player, &path(&f, "runtime")).await;
    let recovered = after["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == eligible.to_string())
        .unwrap();
    assert_eq!(recovered["current"], 2);
    let inventory = f.get(&f.player, &path(&f, "inventory")).await;
    let item = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == pearl.to_string())
        .unwrap();
    assert_eq!(item["gear"]["charges"], json!({"current":0,"maximum":1}));
    assert_eq!(item["gear"]["recharge"], "dawn");
    assert_eq!(item["gear"]["canUse"], false);
}
