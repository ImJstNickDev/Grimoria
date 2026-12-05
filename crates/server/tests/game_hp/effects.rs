use super::*;

const LONGSTRIDER: &str = "spell.phb-2024.n-1-longstrider";
const GRAPPLED: &str = "condition.phb-2024.condition-grappled";
const EMERGING_SHIELD: &str = "spell.phb-2024.n-1-shield";

fn reference(entry: &str, revision: i32) -> Value {
    json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":revision})
}

pub(super) async fn seed_effect_sources(db: &PgPool, fixture: &Fixture) -> Uuid {
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')")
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
         VALUES ($1,'synthetic','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    for (id, kind, revision, visibility, name) in [
        (LONGSTRIDER, "spell", 3, "public", "Passo sintetico"),
        (GRAPPLED, "condition", 1, "public", "Presa sintetica"),
        (EMERGING_SHIELD, "spell", 3, "dm", "Scudo riservato"),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             VALUES ($1,$2,$3,'synthetic')",
        )
        .bind(pack)
        .bind(id)
        .bind(revision)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
             (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'synthetic',$4,$5,'synthetic',$6,'{\"data\":{}}')",
        )
        .bind(release)
        .bind(pack)
        .bind(id)
        .bind(kind)
        .bind(revision)
        .bind(visibility)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'en',$3,'Contenuto sintetico','{}')",
        ).bind(release).bind(id).bind(name).execute(db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(fixture.campaign)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
         VALUES ($1,'official.phb-2024',$2)",
    )
    .bind(fixture.campaign)
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    release
}

fn apply(effect: Value) -> Value {
    json!({"kind":"apply","effect":effect})
}

fn sourced(entry: &str, revision: i32) -> Value {
    json!({"name":"","description":"Spiegazione privata","concentration":false,
          "reference":reference(entry,revision),"modifiers":[]})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn effects_recalculate_sheets_and_damage_with_private_revisioned_commands(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    seed_effect_sources(&db, &t).await;
    let legacy = Uuid::new_v4();
    let stat = |base, unit| json!({"base":base,"value":base,"unit":unit,"contributions":[]});
    sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{effects}',$2), evaluation=$3 WHERE character_id=$1")
        .bind(t.character)
        .bind(json!([{"id":legacy,"name":"Annotazione di trascrizione","description":"Manuale."}]))
        .bind(json!({"stats":{"values":{"armor.class":stat(16,None),"movement.walk":stat(30,Some("feet")),"movement.swim":stat(20,Some("feet"))}},
                      "armorClassPolicy":{"appliedValue":16}}))
        .execute(&db).await.unwrap();

    let endpoint = format!("/characters/{}/effects", t.character);
    let sheet = format!("/characters/{}/sheet", t.character);
    let history = format!("/history?characterId={}", t.character);
    let hp = t.hp();
    t.post(&t.dm, "/sessions", json!({})).await;
    t.post(
        &t.dm,
        &hp,
        command(
            &t.get(&t.dm, &hp).await,
            json!({"kind":"configureRules","mode":"automatic","defenses":[]}),
        ),
    )
    .await;
    let player = t.get(&t.player, &endpoint).await;
    assert_eq!(player["effects"][0]["id"], json!(legacy));
    assert_eq!(player["canManage"], false);
    assert_eq!(
        t.request(&t.other, Method::GET, &endpoint, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let custom = json!({"name":"Protezione del tavolo","description":"Fino a termine esplicito.",
                        "concentration":true,"modifiers":[{"kind":"armorClass","amount":2},
                                                              {"kind":"resistance","damageType":"fire"}]});
    let initial = t.get(&t.dm, &endpoint).await;
    let add = command(&initial, apply(custom.clone()));
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &endpoint,
            command(&player, apply(custom.clone()))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let replay = t.post(&t.dm, &endpoint, add.clone()).await;
    assert_eq!(t.post(&t.dm, &endpoint, add).await, replay);
    let stale = t
        .request(
            &t.second_dm,
            Method::POST,
            &endpoint,
            command(
                &t.get(&t.second_dm, &endpoint).await,
                apply(sourced(LONGSTRIDER, 999)),
            ),
        )
        .await;
    assert_eq!(stale.0, StatusCode::BAD_REQUEST);
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(18.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["armor.class"]["contributions"][0]["description"],
        "Protezione del tavolo"
    );
    let preview_damage = async || {
        let view = t.get(&t.player, &hp).await;
        t.post(&t.player,&format!("{hp}/preview"),json!({
            "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],
            "operation":{"kind":"damage","basis":"original","parts":[{"type":"fire","amount":7}]}
        })).await
    };
    assert_eq!(
        preview_damage().await["resolution"]["parts"][0]["finalAmount"],
        3
    );

    let first = t.get(&t.dm, &endpoint).await;
    let second = t.get(&t.second_dm, &endpoint).await;
    let (a, b) = tokio::join!(
        t.request(
            &t.dm,
            Method::POST,
            &endpoint,
            command(&first, apply(sourced(LONGSTRIDER, 3)))
        ),
        t.request(
            &t.second_dm,
            Method::POST,
            &endpoint,
            command(&second, apply(sourced(LONGSTRIDER, 3)))
        )
    );
    assert!(
        (a.0 == StatusCode::OK && b.0 == StatusCode::CONFLICT)
            || (b.0 == StatusCode::OK && a.0 == StatusCode::CONFLICT)
    );
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.walk"]["value"].as_f64(),
        Some(40.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.swim"]["value"].as_f64(),
        Some(30.0)
    );

    for effect in [
        sourced(LONGSTRIDER, 3),
        sourced(GRAPPLED, 1),
        sourced(EMERGING_SHIELD, 3),
    ] {
        let current = t.get(&t.second_dm, &endpoint).await;
        t.post(&t.second_dm, &endpoint, command(&current, apply(effect)))
            .await;
    }
    let player = t.get(&t.player, &endpoint).await;
    let views = player["effects"].as_array().unwrap();
    assert_eq!(
        views
            .iter()
            .filter(|e| e["name"] == "Passo sintetico")
            .count(),
        2
    );
    let mut copies = views
        .iter()
        .filter(|effect| effect["name"] == "Passo sintetico");
    assert_eq!(
        copies.next().unwrap()["qualifiedContributionSuppressed"],
        false
    );
    let duplicate = copies.next().unwrap();
    assert_eq!(duplicate["qualifiedContributionSuppressed"], true);
    assert_eq!(duplicate["modifiers"], json!([]));
    let hidden = views
        .iter()
        .find(|e| e["name"] == "Effetto riservato")
        .unwrap();
    assert_eq!(hidden["reference"], Value::Null);
    assert_eq!(hidden["description"], "");
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(23.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.walk"]["value"].as_f64(),
        Some(0.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.swim"]["value"].as_f64(),
        Some(0.0)
    );

    let effect = |name| views.iter().find(|e| e["name"] == name).unwrap()["id"].clone();
    let dm = t.get(&t.dm, &endpoint).await;
    t.post(
        &t.dm,
        &endpoint,
        command(
            &dm,
            json!({"kind":"end","effectId":effect("Presa sintetica")}),
        ),
    )
    .await;
    assert_eq!(
        t.get(&t.player, &sheet).await["runtimeStatistics"]["values"]["movement.walk"]["value"]
            .as_f64(),
        Some(40.0)
    );
    let dm = t.get(&t.dm, &endpoint).await;
    t.post(&t.dm,&endpoint,command(&dm,json!({"kind":"correct","effectId":effect("Protezione del tavolo"),
        "effect":{"name":"Protezione corretta","description":"","concentration":false,"modifiers":[]}}))).await;
    assert_eq!(
        preview_damage().await["resolution"]["parts"][0]["finalAmount"],
        7
    );
    assert_eq!(
        t.get(&t.player, &sheet).await["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(21.0)
    );

    let dm_history = t.get(&t.dm, &history).await;
    let events = dm_history["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "character.effect_applied")
            .count(),
        5
    );
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "character.effect_ended")
    );
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "character.effect_corrected")
    );
    assert!(
        !t.get(&t.player, &history)
            .await
            .to_string()
            .contains(EMERGING_SHIELD)
    );
    assert!(
        t.get(&t.other, &history).await["events"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT recipient_id FROM grimoria.outbox_events
         WHERE campaign_id=$1 AND kind='character.sheet_changed'",
    )
    .bind(t.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(recipients.contains(&t.player.id));
    assert!(recipients.contains(&t.second_dm.id));
    assert!(!recipients.contains(&t.other.id));
}

fn encounter_member<'a>(view: &'a Value, key: &str, value: &Value) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row[key] == *value)
        .unwrap()
}

fn combat_command(view: &Value, kind: &str, payload: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":view["sessionId"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "encounterId":view["active"]["id"],"kind":kind,"payload":payload})
}

async fn combat(f: &Fixture, kind: &str, payload: Value) -> Value {
    let view = f.get(&f.dm, "/combat").await;
    f.post(
        &f.dm,
        "/combat/commands",
        combat_command(&view, kind, payload),
    )
    .await
}

async fn start_fixture_encounter(f: &Fixture, definition: &Value) -> Value {
    combat(f,"startEncounter",json!({"definitionId":definition["id"],"definitionRevision":definition["revision"],"characters":[f.character]})).await;
    let view = f.get(&f.dm, "/combat").await;
    let pc = encounter_member(&view, "characterId", &json!(f.character));
    let enemy = encounter_member(&view, "name", &json!("Eco"));
    combat(f, "initiative", json!({"rowId":pc["rowId"],"total":20})).await;
    combat(f, "initiative", json!({"rowId":enemy["rowId"],"total":10})).await;
    combat(f, "startTurns", json!({})).await;
    f.get(&f.dm, "/combat").await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn combat_effects_share_the_sheet_and_suspend_without_replaying_boundaries(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    let endpoint = format!("/characters/{}/effects", f.character);
    let custom = |name| json!({"name":name,"description":"","concentration":false,"modifiers":[]});
    f.post(&f.dm, "/sessions", json!({})).await;
    let def = combat(
        &f,
        "saveDefinition",
        json!({"title":"Prova round","mode":"hidden",
        "creatures":[{"name":"Eco","kind":"enemy","quantity":1,"maxHp":24}]}),
    )
    .await;
    let view = start_fixture_encounter(&f, &def).await;
    let pc = encounter_member(&view, "characterId", &json!(f.character))["id"].clone();
    let enemy = encounter_member(&view, "name", &json!("Eco"))["id"].clone();
    for name in ["Sorgente A", "Sorgente B"] {
        f.post(
            &f.dm,
            &endpoint,
            command(&f.get(&f.dm, &endpoint).await, apply(custom(name))),
        )
        .await;
    }
    let sheet = f.get(&f.player, &endpoint).await;
    let a = sheet["effects"][0]["id"].clone();
    let b = sheet["effects"][1]["id"].clone();
    let stale_revision = sheet["revision"].clone();
    combat(
        &f,
        "anchorEffect",
        json!({"participantId":pc,"effectId":a,"anchor":"activatorReturn",
        "anchorParticipantId":pc,"rounds":2,"expectedSheetRevision":stale_revision}),
    )
    .await;
    let view = f.get(&f.dm, "/combat").await;
    let stale = combat_command(
        &view,
        "condition",
        json!({"participantId":pc,"effectId":b,"operation":"correct",
        "effect":custom("Nome obsoleto"),"expectedSheetRevision":stale_revision}),
    );
    assert_eq!(
        f.request(&f.second_dm, Method::POST, "/combat/commands", {
            let other = f.get(&f.second_dm, "/combat").await;
            let mut stale = stale;
            stale["expectedMembershipEpoch"] = other["membershipEpoch"].clone();
            stale
        })
        .await
        .0,
        StatusCode::CONFLICT
    );
    combat(
        &f,
        "anchorEffect",
        json!({"participantId":pc,"effectId":b,"anchor":"turnEnd","anchorParticipantId":enemy,
        "rounds":4,"expectedSheetRevision":encounter_member(&view,"id",&pc)["sheetRevision"]}),
    )
    .await;
    let snapshot = f.get(&f.player, &endpoint).await;
    let sheet_projection = f
        .get(&f.player, &format!("/characters/{}/sheet", f.character))
        .await;
    for private_id in [
        pc.as_str().unwrap(),
        enemy.as_str().unwrap(),
        view["active"]["id"].as_str().unwrap(),
    ] {
        assert!(!sheet_projection.to_string().contains(private_id));
    }
    assert!(
        snapshot["effects"][1]["duration"]
            .get("anchorParticipantId")
            .is_none()
    );
    assert_eq!(snapshot["effects"][0]["duration"]["roundsRemaining"], 2);
    combat(&f, "nextTurn", json!({})).await;
    assert_eq!(
        f.get(&f.player, &endpoint).await["effects"][1]["duration"]["roundsRemaining"],
        4
    );
    combat(&f, "nextTurn", json!({})).await;
    for kind in ["previousTurn", "nextTurn"] {
        combat(&f, kind, json!({})).await;
    }
    let sheet = f.get(&f.player, &endpoint).await;
    assert_eq!(sheet["effects"][0]["duration"]["roundsRemaining"], 1);
    assert_eq!(sheet["effects"][1]["duration"]["roundsRemaining"], 3);
    combat(&f, "conclude", json!({})).await;
    let sheet = f.get(&f.player, &endpoint).await;
    assert_eq!(sheet["effects"][0]["duration"]["status"], "suspended");
    assert_eq!(sheet["effects"][1]["duration"]["roundsRemaining"], 3);
    let view = start_fixture_encounter(&f, &def).await;
    let next_pc = encounter_member(&view, "characterId", &json!(f.character));
    assert_ne!(next_pc["id"], pc);
    combat(
        &f,
        "resumeEffect",
        json!({"participantId":next_pc["id"],"effectId":a,
        "expectedSheetRevision":next_pc["sheetRevision"]}),
    )
    .await;
    combat(&f, "nextTurn", json!({})).await;
    combat(&f, "nextTurn", json!({})).await;
    let sheet = f.get(&f.player, &endpoint).await;
    let active = sheet["effects"].as_array().unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["id"], b);
    assert_eq!(active[0]["duration"]["status"], "suspended");
    assert_eq!(active[0]["duration"]["roundsRemaining"], 3);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn combat_action_surge_spans_encounters_and_recovers_on_a_real_short_rest(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    let reference = reference(
        "feature.phb-2024.classfeature-fighter-xphb-2-action-surge",
        3,
    );
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(f.character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference}}]}))
        .execute(&db)
        .await
        .unwrap();
    f.post(&f.dm, "/sessions", json!({})).await;
    let def = combat(
        &f,
        "saveDefinition",
        json!({"title":"Prova risorse","mode":"hidden",
        "creatures":[{"name":"Eco","kind":"enemy","quantity":1,"maxHp":24}]}),
    )
    .await;
    start_fixture_encounter(&f, &def).await;
    let player = f.get(&f.player, "/combat").await;
    let pc = encounter_member(&player, "characterId", &json!(f.character));
    let surge_remaining = |pc: &Value| {
        pc["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["id"] == "actionSurge")
            .unwrap()["remaining"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(surge_remaining(pc), 1);
    let mut spend = combat_command(
        &player,
        "economy",
        json!({"participantId":pc["id"],"poolId":"actionSurge",
        "operation":"spend","amount":1,"confirm":true}),
    );
    spend["expectedRevision"] = pc["economy"]["revision"].clone();
    let receipt = f.post(&f.player, "/combat/commands", spend.clone()).await;
    assert_eq!(f.post(&f.player, "/combat/commands", spend).await, receipt);
    combat(&f, "nextTurn", json!({})).await;
    combat(&f, "nextTurn", json!({})).await;
    let view = f.get(&f.dm, "/combat").await;
    assert_eq!(
        surge_remaining(encounter_member(&view, "characterId", &json!(f.character))),
        0
    );
    combat(&f, "conclude", json!({})).await;
    let view = start_fixture_encounter(&f, &def).await;
    assert_eq!(
        surge_remaining(encounter_member(&view, "characterId", &json!(f.character))),
        0
    );
    combat(&f, "conclude", json!({})).await;
    let roster = f.get(&f.dm, "/rests").await;
    let character = roster["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(f.character))
        .unwrap();
    f.post(
        &f.dm,
        "/rests",
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":roster["membershipEpoch"],"expectedSessionId":roster["sessionId"],
        "kind":"short","requirementsConfirmed":true,
        "participants":[{"characterId":f.character,"expectedRevision":character["revision"]}]}),
    )
    .await;
    let view = start_fixture_encounter(&f, &def).await;
    assert_eq!(
        surge_remaining(encounter_member(&view, "characterId", &json!(f.character))),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn combat_log_reuses_sheet_events_only_while_the_character_participates(db: PgPool) {
    let f = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2 WHERE character_id=$1")
        .bind(f.character).bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":3,"maximum":3}]}))
        .execute(&db).await.unwrap();
    f.post(&f.dm, "/sessions", json!({})).await;
    let hp = f.hp();
    let runtime = format!("/characters/{}/runtime", f.character);
    let set_hp = async |value| {
        f.post(
            &f.player,
            &hp,
            command(
                &f.get(&f.player, &hp).await,
                json!({"kind":"setCurrent","current":value}),
            ),
        )
        .await
    };
    let before_join = set_hp(19).await;
    let definition = combat(
        &f,
        "saveDefinition",
        json!({"title":"Prova cronologia","mode":"hidden",
        "creatures":[{"name":"Eco","kind":"enemy","quantity":1,"maxHp":24}]}),
    )
    .await;
    let first = start_fixture_encounter(&f, &definition).await;
    let pc = encounter_member(&first, "characterId", &json!(f.character));
    let encounter = first["active"]["id"].as_str().unwrap();
    let first_participation = pc["id"].clone();
    let damage = f
        .post(
            &f.player,
            &hp,
            command(
                &f.get(&f.player, &hp).await,
                json!({
        "kind":"damage","basis":"final","parts":[{"type":"fire","amount":4}]}),
            ),
        )
        .await;
    let spend = command(
        &f.get(&f.player, &runtime).await,
        json!({"kind":"spendResource","resourceId":slot,"amount":1}),
    );
    let used = f.post(&f.player, &runtime, spend.clone()).await;
    assert_eq!(f.post(&f.player, &runtime, spend).await, used);
    let running = f.get(&f.second_dm, "/combat").await;
    let event = |log: &Value, id: &Value| {
        log.as_array()
            .unwrap()
            .iter()
            .filter(|item| item["id"] == *id)
            .cloned()
            .collect::<Vec<_>>()
    };
    let damage_row = event(&running["active"]["log"], &damage["eventId"]);
    assert_eq!(damage_row.len(), 1);
    assert_eq!(damage_row[0]["kind"], "hp.damaged");
    assert_eq!(
        damage_row[0]["detail"]["participantId"],
        first_participation
    );
    assert_eq!(
        damage_row[0]["detail"]["before"]["hitPoints"]["current"],
        19
    );
    assert_eq!(damage_row[0]["detail"]["after"]["hitPoints"]["current"], 15);
    let resource_row = event(&running["active"]["log"], &used["eventId"]);
    assert_eq!(resource_row.len(), 1);
    assert_eq!(resource_row[0]["detail"]["before"]["current"], 3);
    assert_eq!(resource_row[0]["detail"]["after"]["current"], 2);
    assert!(
        f.get(&f.player, "/combat").await["active"]
            .get("log")
            .is_none()
    );

    combat(&f, "nextTurn", json!({})).await;
    combat(&f, "remove", json!({"participantId":first_participation})).await;
    let between = set_hp(18).await;
    combat(&f, "reinforce", json!({"characters":[f.character]})).await;
    let rejoined = f.get(&f.dm, "/combat").await;
    let second_participation =
        encounter_member(&rejoined, "characterId", &json!(f.character))["id"].clone();
    assert_ne!(first_participation, second_participation);
    let rejoined_change = set_hp(17).await;
    combat(&f, "conclude", json!({})).await;
    let after_conclude = set_hp(16).await;
    let path = format!("/combat/{encounter}/history?offset=0");
    assert_eq!(
        f.request(&f.player, Method::GET, &path, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let archived = f.get(&f.dm, &path).await;
    assert_eq!(event(&archived["items"], &damage["eventId"]).len(), 1);
    assert_eq!(event(&archived["items"], &used["eventId"]).len(), 1);
    let returned_change = event(&archived["items"], &rejoined_change["eventId"]);
    assert_eq!(returned_change.len(), 1);
    assert_eq!(
        returned_change[0]["detail"]["participantId"],
        second_participation
    );
    for id in [
        &before_join["eventId"],
        &between["eventId"],
        &after_conclude["eventId"],
    ] {
        assert!(event(&archived["items"], id).is_empty());
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn applied_pack_contribution_uses_pinned_definition_once_and_redacts_it(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":12})).await;
    seed_effect_sources(&db, &t).await;
    // A test-only installation has both an old adapter identity and a new declarative value.
    // The value of 7 distinguishes the selected path from the previous +5 adapter.
    let rule = json!({"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":7}}]});
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,rules}',$2) WHERE entry_id=$1")
        .bind(EMERGING_SHIELD).bind(rule).execute(&db).await.unwrap();
    let stats = json!({"stats":{"values":{"armor.class":{"base":12,"value":12,"unit":null,"contributions":[]}}},"armorClassPolicy":{"appliedValue":12}});
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(t.character)
        .bind(stats)
        .execute(&db)
        .await
        .unwrap();
    let endpoint = format!("/characters/{}/effects", t.character);
    let sheet = format!("/characters/{}/sheet", t.character);
    t.post(&t.dm, "/sessions", json!({})).await;
    let mut effect = sourced(EMERGING_SHIELD, 3);
    effect["modifiers"] = json!([{"kind":"initiative","amount":2}]);
    let cmd = command(&t.get(&t.dm, &endpoint).await, apply(effect));
    let first = t.post(&t.dm, &endpoint, cmd.clone()).await;
    assert_eq!(t.post(&t.dm, &endpoint, cmd).await, first);
    let public = t.get(&t.player, &endpoint).await;
    let concealed = &public["effects"][0];
    assert!(concealed["reference"].is_null());
    assert_eq!(concealed["modifiers"], json!([]));
    let history = t
        .get(&t.player, &format!("/history?characterId={}", t.character))
        .await;
    let event = history["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "character.effect_applied")
        .unwrap();
    assert_eq!(event["after"]["modifiers"], json!([]));
    let authorized = t.get(&t.dm, &endpoint).await;
    assert!(
        authorized["effects"][0]["modifiers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["amount"] == 7)
    );
    let player_sheet = t.get(&t.player, &sheet).await;
    assert_eq!(
        player_sheet["runtimeStatistics"]["values"]["armor.class"]["value"].as_f64(),
        Some(19.0)
    );
    assert!(!player_sheet.to_string().contains("effectApplied"));
    t.post(
        &t.second_dm,
        &endpoint,
        command(
            &t.get(&t.second_dm, &endpoint).await,
            json!({"kind":"end","effectId":concealed["id"]}),
        ),
    )
    .await;
    assert_eq!(
        t.get(&t.player, &sheet).await["runtimeStatistics"]["values"]["armor.class"]["value"]
            .as_f64(),
        Some(12.0)
    );
}
