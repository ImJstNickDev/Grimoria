use super::combat::{apply, command, send, snapshot};
use super::*;

#[path = "combat_summons/fixed_provider.rs"]
mod fixed_provider;

const ITEM: &str = "magic-item.brasswork.clock";
const SPELL: &str = "spell.brasswork.pinwheel";

fn reference(entry: &str) -> Value {
    json!({"entryId":entry,"packId":"demo.brasswork","packVersion":"1.0.0","revision":1})
}

fn participants(view: &Value) -> &[Value] {
    view["active"]["participants"].as_array().unwrap()
}

fn summons(view: &Value) -> Vec<&Value> {
    participants(view)
        .iter()
        .filter(|p| p["kind"] == "summon")
        .collect()
}

fn placement() -> Value {
    json!({"position":"Sotto il portico","distanceFeet":20,"unoccupied":true})
}

async fn setup(db: &PgPool) -> (Fixture, Uuid, Value, Value) {
    setup_with_concentration_end(db, "loseControl").await
}

async fn setup_with_concentration_end(
    db: &PgPool,
    concentration_end: &str,
) -> (Fixture, Uuid, Value, Value) {
    setup_with_pack(db, concentration_end, |_| {}).await
}

async fn setup_with_pack(
    db: &PgPool,
    concentration_end: &str,
    patch: impl FnOnce(&mut Value),
) -> (Fixture, Uuid, Value, Value) {
    let f = Fixture::new(db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/summon.fixture.json"
    ))
    .unwrap();
    patch(&mut pack);
    let spell = pack["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == SPELL)
        .unwrap();
    spell["data"]["summon"]["concentrationEnd"] = json!(concentration_end);
    pack["manifest"]["sources"][0]["edition"] = json!("2024");
    let installed = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack.clone()),
    )
    .await;
    let status = installed.status();
    let installed = body(installed).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    let lock = call(
        &f.app,
        &f.dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({
            "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[],
        })),
    )
    .await;
    assert_eq!(lock.status(), StatusCode::OK, "{}", body(lock).await);
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    for player in &f.players[..2] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
            VALUES($1,$2,$3,'transcription',1,'{}','{\"hitPoints\":{\"current\":10,\"maximum\":10,\"temporary\":0}}','{}')")
            .bind(player.character).bind(f.campaign).bind(player.id).execute(db).await.unwrap();
    }
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Prova sotto il portico","mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character]}),
    )
    .await;
    let data = pack["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == ITEM)
        .unwrap()["data"]
        .clone();
    let definition = json!({"name":"Orologio di tela","description":"","reference":reference(ITEM),
        "mechanics":{"kind":"magic-item","releaseId":release,"data":data}});
    let view = snapshot(&f, &f.dm).await;
    (f, release, definition, view)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn persistent_summon_preserves_identity_and_ends_on_its_own_rule_across_sessions(db: PgPool) {
    let (f, _, definition, _) = setup_with_pack(&db, "loseControl", |pack| {
        let item = pack["entries"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == ITEM)
            .unwrap();
        item["data"]["summon"]["persistsBetweenEncounters"] = json!(true);
    })
    .await;
    let creator = f.players[0].character;
    let first = item(&db, &f, 0, &definition).await;
    let other_copy = item(&db, &f, 0, &definition).await;
    for item in [first, other_copy] {
        apply(
            &f,
            &f.dm,
            "attestSummonProperty",
            json!({"characterId":creator,"itemId":item,"itemRevision":1,"propertyPresent":true}),
        )
        .await;
    }
    apply(&f, &f.dm, "summon", summon_item(creator, first, 2)).await;
    let prior = snapshot(&f, &f.dm).await;
    let creature = summons(&prior)[0];
    let id = creature["id"].clone();
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":id,"operation":{"kind":"setCurrent","current":4}}),
    )
    .await;
    let session = prior["sessionId"].as_str().unwrap();
    let closed = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions/{session}/end", f.base),
        Some(json!({})),
    )
    .await;
    assert!(closed.status().is_success(), "{}", closed.status());
    let route = format!("{}/combat/summons", f.base);
    let parked = body(call(&f.app, &f.dm, Method::GET, &route, None).await).await;
    assert_eq!(parked["parked"][0]["summonId"], id);
    assert_eq!(parked["parked"][0]["remainingRounds"], 10);
    assert_eq!(
        call(&f.app, &f.players[1], Method::GET, &route, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Nuovo incontro","characters":[creator,f.players[1].character]}),
    )
    .await;
    let next = snapshot(&f, &f.dm).await;
    assert_ne!(next["sessionId"], prior["sessionId"]);
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(&next, "summon", summon_item(creator, other_copy, 2))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let restore = command(
        &next,
        "restoreSummon",
        json!({"summonId":id,"elapsedMinutes":0,"position":"Sulla soglia","unoccupied":true}),
    );
    let receipt = body(send(&f, &f.dm, &restore).await).await;
    assert_eq!(receipt["id"], next["active"]["id"], "{receipt}");
    assert_eq!(body(send(&f, &f.dm, &restore).await).await, receipt);
    let restored = snapshot(&f, &f.dm).await;
    assert_eq!(summons(&restored)[0]["id"], id);
    assert_eq!(summons(&restored)[0]["hp"], 4);
    assert_eq!(summons(&restored)[0]["controller"], json!(creator));
    assert!(summons(&snapshot(&f, &f.players[1]).await).is_empty());
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":id,"operation":{"kind":"setCurrent","current":0}}),
    )
    .await;
    assert!(summons(&snapshot(&f, &f.dm).await).is_empty());
    apply(&f, &f.dm, "summon", summon_item(creator, other_copy, 2)).await;
    let later = snapshot(&f, &f.dm).await;
    let second = summons(&later)[0]["id"].clone();
    apply(&f, &f.dm, "conclude", json!({})).await;
    let inactive = snapshot(&f, &f.dm).await;
    let request = command(
        &inactive,
        "endParkedSummon",
        json!({"summonId":second,"outcome":"expired","elapsedMinutes":1}),
    );
    let finished = body(send(&f, &f.dm, &request).await).await;
    assert_eq!(finished["reason"], "expired", "{finished}");
    assert_eq!(body(send(&f, &f.dm, &request).await).await, finished);
    let parked = body(call(&f.app, &f.dm, Method::GET, &route, None).await).await;
    assert_eq!(parked["parked"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_creature_phase_creates_its_three_distinct_servitors_once(db: PgPool) {
    let parent_entry = "creature.brasswork.captain";
    let target_entry = "creature.brasswork.messenger";
    let names = ["Rame", "Ottone", "Bronzo"];
    let (f, release, _, _) = setup_with_pack(&db, "loseControl", |pack| {
        let entries = pack["entries"].as_array_mut().unwrap();
        let target = entries.iter_mut().find(|row| row["id"] == target_entry).unwrap();
        target["data"]["statBlock"]["actions"] = json!(names.map(|name| json!({"name":name,"description":"Azione sintetica."})));
        let mut parent = target.clone();
        parent["id"] = json!(parent_entry);
        parent["data"]["statBlock"]["traits"] = json!([{"name":"Cambio fase","description":"Transizione sintetica."}]);
        parent["data"]["statBlock"]["actionEconomy"] = json!({"version":1,"phase":{
            "traitIndex":0,"restoredHp":7,"recovery":"shortOrLongRest",
            "summon":{"statBlock":reference(target_entry),"rangeFeet":5,
                "variants":names.iter().enumerate().map(|(index,name)|json!({"name":name,"actionIndex":index})).collect::<Vec<_>>()}
        }});
        entries.push(parent);
    }).await;
    apply(&f,&f.dm,"reinforce",json!({"creatures":[{
        "name":"Comandante","kind":"enemy","quantity":1,"reference":{"releaseId":release,"entryId":parent_entry,"revision":1}
    }]})).await;
    let start = snapshot(&f, &f.dm).await;
    let parent = &participants(&start)
        .iter()
        .find(|member| member["name"] == "Comandante")
        .unwrap();
    let id = parent["id"].clone();
    let row_id = parent["rowId"].clone();
    let placements = names.map(|name| json!({"position":name,"distanceFeet":5,"unoccupied":true}));
    let requested = json!({"participantId":id,"placements":placements});
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(&start, "summonPhase", requested.clone())
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    apply(&f,&f.dm,"creatureHp",json!({"participantId":id,"operation":{"kind":"damage","basis":"final","parts":[{"type":"generic","amount":20}]}})).await;
    let activated = snapshot(&f, &f.dm).await;
    let actor = &participants(&activated)
        .iter()
        .find(|member| member["id"] == id)
        .unwrap();
    assert_eq!(actor["hp"], 7);
    assert_eq!(
        actor["creatureActions"]["phase"]["summon"]["names"],
        json!(names)
    );
    let mut invalid = requested.clone();
    invalid["placements"][1]["position"] = invalid["placements"][0]["position"].clone();
    assert_eq!(
        send(&f, &f.dm, &command(&activated, "summonPhase", invalid))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let spawn = command(&activated, "summonPhase", requested.clone());
    let player = snapshot(&f, &f.players[0]).await;
    let mut unauthorized = spawn.clone();
    unauthorized["expectedMembershipEpoch"] = player["membershipEpoch"].clone();
    assert_eq!(
        send(&f, &f.players[0], &unauthorized).await.status(),
        StatusCode::FORBIDDEN
    );
    let result = body(send(&f, &f.dm, &spawn).await).await;
    assert_eq!(result["id"], activated["active"]["id"], "{result}");
    assert_eq!(body(send(&f, &f.dm, &spawn).await).await, result);
    let after = snapshot(&f, &f.dm).await;
    let members = summons(&after);
    assert_eq!(members.len(), 3);
    for (row, name) in members.iter().zip(names) {
        assert_eq!(row["name"], name);
        assert_eq!(row["statBlock"]["actions"].as_array().unwrap().len(), 1);
        assert_eq!(row["statBlock"]["actions"][0]["name"], name);
        assert_eq!(row["hp"], 9);
    }
    let rows = after["active"]["rows"].as_array().unwrap();
    let parent_row = rows.iter().position(|row| row["id"] == row_id).unwrap();
    let heads = rows[parent_row + 1..][..3]
        .iter()
        .map(|row| row["members"][0].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        heads,
        members
            .iter()
            .map(|member| member["id"].clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        send(&f, &f.dm, &command(&after, "summonPhase", requested))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert!(summons(&snapshot(&f, &f.players[0]).await).is_empty());
    apply(
        &f,
        &f.dm,
        "creatureLife",
        json!({"participantId":id,"dead":true,"reason":"Cessazione sintetica"}),
    )
    .await;
    assert_eq!(summons(&snapshot(&f, &f.dm).await).len(), 3);
}

async fn item(db: &PgPool, f: &Fixture, owner: usize, definition: &Value) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime)
         VALUES($1,$2,$3,1,$4,'{\"attuned\":true}')")
        .bind(id).bind(f.campaign).bind(f.players[owner].character).bind(definition).execute(db).await.unwrap();
    id
}

fn summon_item(character: Option<Uuid>, item_id: Uuid, revision: i32) -> Value {
    json!({"source":{"kind":"item","characterId":character,"itemId":item_id,"itemRevision":revision},
        "placement":placement()})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn summoned_items_preserve_instance_uses_control_and_turns(db: PgPool) {
    let (f, _, definition, view) = setup(&db).await;
    let creator = f.players[0].character;
    let other = f.players[1].character;
    let first = item(&db, &f, 0, &definition).await;
    let second = item(&db, &f, 0, &definition).await;
    let third = item(&db, &f, 1, &definition).await;
    let before = command(&view, "summon", summon_item(creator, first, 1));
    assert_eq!(
        send(&f, &f.dm, &before).await.status(),
        StatusCode::CONFLICT
    );
    for (id, character) in [(first, creator), (second, creator), (third, other)] {
        apply(
            &f,
            &f.dm,
            "attestSummonProperty",
            json!({"itemId":id,"characterId":character,"itemRevision":1,"propertyPresent":true}),
        )
        .await;
    }
    let fresh = snapshot(&f, &f.dm).await;
    let mut occupied = summon_item(creator, first, 2);
    occupied["placement"]["unoccupied"] = json!(false);
    assert_eq!(
        send(&f, &f.dm, &command(&fresh, "summon", occupied))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let eligible = command(&fresh, "summon", summon_item(creator, first, 2));
    let competing = command(&fresh, "summon", summon_item(creator, second, 2));
    let (left, right) = tokio::join!(send(&f, &f.dm, &eligible), send(&f, &f.codm, &competing));
    let (used, actor, receipt) = match (left.status(), right.status()) {
        (StatusCode::OK, StatusCode::CONFLICT) => (first, &f.dm, eligible),
        (StatusCode::CONFLICT, StatusCode::OK) => (second, &f.codm, competing),
        _ => panic!("{} {}", body(left).await, body(right).await),
    };
    assert_eq!(send(&f, actor, &receipt).await.status(), StatusCode::OK);
    let same_creator = if used == first { second } else { first };
    let latest = snapshot(&f, &f.dm).await;
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(&latest, "summon", summon_item(creator, same_creator, 2))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    apply(&f, &f.dm, "summon", summon_item(other, third, 2)).await;
    let latest = snapshot(&f, &f.dm).await;
    let instances = summons(&latest);
    assert_eq!(instances.len(), 2);
    let mine = instances
        .iter()
        .copied()
        .find(|p| p["controller"] == json!(creator))
        .unwrap();
    assert_eq!(
        mine["statBlock"]["actions"][0]["description"],
        "Avvisa la piazza."
    );
    assert_eq!(mine["statBlock"]["type"], "elemental");
    let mine_id = mine["id"].clone();
    let hers = instances
        .iter()
        .copied()
        .find(|p| p["controller"] == json!(other))
        .unwrap();
    let hers_id = hers["id"].clone();
    let peer = snapshot(&f, &f.players[1]).await;
    assert_eq!(summons(&peer).len(), 1);
    assert_eq!(summons(&peer)[0]["id"], hers_id);
    assert_eq!(summons(&peer)[0]["statBlock"], Value::Null);
    let spoof = command(
        &peer,
        "dismissSummon",
        json!({"participantId":participants(&peer)[0]["id"],"summonId":mine_id}),
    );
    assert!(matches!(
        send(&f, &f.players[1], &spoof).await.status(),
        StatusCode::NOT_FOUND | StatusCode::CONFLICT
    ));
    for (character, total) in [(creator, 17), (other, 12)] {
        let p = participants(&latest)
            .iter()
            .find(|p| p["characterId"] == json!(character))
            .unwrap();
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":p["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let combat = snapshot(&f, &f.dm).await;
    let rows = combat["active"]["rows"].as_array().unwrap();
    assert_eq!(rows[1]["total"], 17);
    assert_eq!(rows[1]["members"], json!([mine_id]));
    let account = f.players[0].id;
    sqlx::query("DELETE FROM grimoria.sessions WHERE account_id=$1")
        .bind(account)
        .execute(&db)
        .await
        .unwrap();
    let disconnected = call(
        &f.app,
        &f.players[0],
        Method::GET,
        &format!("{}/combat", f.base),
        None,
    )
    .await;
    assert_eq!(disconnected.status(), StatusCode::UNAUTHORIZED);
    let still_active = snapshot(&f, &f.dm).await;
    assert!(
        summons(&still_active)
            .iter()
            .any(|creature| creature["id"] == mine_id && creature["controller"] == json!(creator))
    );
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.sessions(token_hash,account_id,expires_at) VALUES($1,$2,now()+interval '1 hour')")
        .bind(Sha256::digest(token.as_bytes()).to_vec()).bind(account).execute(&db).await.unwrap();
    let reconnected = Member {
        id: account,
        character: creator,
        cookie: format!("__Host-grimoria_session={token}"),
    };
    let owned = snapshot(&f, &reconnected).await;
    assert_eq!(summons(&owned)[0]["id"], mine_id);
    let character = participants(&owned)
        .iter()
        .find(|p| p["characterId"] == json!(creator))
        .unwrap();
    let mut dismiss = command(
        &owned,
        "dismissSummon",
        json!({"participantId":character["id"],"summonId":mine_id}),
    );
    dismiss["expectedRevision"] = character["actionRevision"].clone();
    for _ in 0..2 {
        let response = send(&f, &reconnected, &dismiss).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            body(response).await
        );
    }
    assert!(summons(&snapshot(&f, &reconnected).await).is_empty());
    let remaining = snapshot(&f, &f.dm).await;
    assert_eq!(summons(&remaining)[0]["id"], hers_id);
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(&remaining, "summon", summon_item(creator, used, 3))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        &f.dm,
        "recoverSummon",
        json!({"itemId":used,"characterId":creator,"itemRevision":3,"occurrence":1}),
    )
    .await;
    apply(&f, &f.dm, "summon", summon_item(creator, used, 4)).await;
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":hers_id,"operation":{"kind":"setCurrent","current":0}}),
    )
    .await;
    assert!(summons(&snapshot(&f, &f.players[1]).await).is_empty());
    apply(&f, &f.dm, "conclude", json!({})).await;
    let reasons: Vec<String> = sqlx::query_scalar(
        "SELECT end_reason FROM grimoria.combat_summons WHERE campaign_id=$1 ORDER BY end_reason",
    )
    .bind(f.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        reasons,
        vec!["dismissed", "encounterClosed", "zeroHitPoints"]
    );
}

async fn placement_cost_state(
    db: &PgPool,
    campaign: Uuid,
    character: Uuid,
    item_id: Uuid,
    cast_id: Uuid,
    concentration_id: Uuid,
) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'item', (SELECT to_jsonb(i) FROM grimoria.inventory_items i WHERE i.id=$3),
            'cast', (SELECT to_jsonb(c) FROM grimoria.magic_casts c WHERE c.id=$4),
            'concentration', (SELECT to_jsonb(f) FROM grimoria.character_concentrations f WHERE f.id=$5),
            'sheet', (SELECT to_jsonb(s) FROM grimoria.character_sheets s WHERE s.campaign_id=$1 AND s.character_id=$2),
            'summons', (SELECT count(*) FROM grimoria.combat_summons s WHERE s.campaign_id=$1)
        )",
    )
    .bind(campaign)
    .bind(character)
    .bind(item_id)
    .bind(cast_id)
    .bind(concentration_id)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn summon_visibility_is_distinct_from_free_space_and_precedes_costs(db: PgPool) {
    let (f, release, definition, view) = setup_with_pack(&db, "dismiss", |pack| {
        for entry in pack["entries"].as_array_mut().unwrap() {
            if entry["id"] == SPELL || entry["id"] == ITEM {
                entry["data"]["summon"]["requiresVisibleSpace"] = json!(true);
            }
        }
    })
    .await;
    let owner = &f.players[0];
    let character = owner.character.unwrap();
    let epoch: Uuid =
        serde_json::from_value(snapshot(&f, owner).await["membershipEpoch"].clone()).unwrap();
    let encounter: Uuid = serde_json::from_value(view["active"]["id"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(view["sessionId"].clone()).unwrap();
    let concentration_id = Uuid::new_v4();
    let cast_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
            (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
         VALUES($1,$2,$3,$4,$5,1,'2024')",
    )
    .bind(f.campaign)
    .bind(character)
    .bind(concentration_id)
    .bind(release)
    .bind(SPELL)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.magic_casts
            (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,encounter_id,spell_release_id)
         VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8,$9)",
    )
    .bind(cast_id)
    .bind(f.campaign)
    .bind(character)
    .bind(epoch)
    .bind(session)
    .bind(json!({"spell":reference(SPELL)}))
    .bind(json!({"concentrationAfter":concentration_id}))
    .bind(encounter)
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    let item_id = item(&db, &f, 0, &definition).await;
    apply(
        &f,
        &f.dm,
        "attestSummonProperty",
        json!({"characterId":character,"itemId":item_id,"itemRevision":1,"propertyPresent":true}),
    )
    .await;

    let before = snapshot(&f, &f.dm).await;
    let costs = placement_cost_state(
        &db,
        f.campaign,
        character,
        item_id,
        cast_id,
        concentration_id,
    )
    .await;
    let item_request = summon_item(Some(character), item_id, 2);
    let cast_request = json!({
        "source":{"kind":"cast","castId":cast_id,"castRevision":1},
        "placement":placement(),"initiativeTotal":19,
    });
    let missing_sight = placement();
    let mut denied_sight = placement();
    denied_sight["visibleToCaster"] = json!(false);
    let mut occupied = placement();
    occupied["unoccupied"] = json!(false);
    occupied["visibleToCaster"] = json!(true);
    for seed in [&item_request, &cast_request] {
        for (invalid, expected_message) in [
            (&missing_sight, "vede lo spazio scelto"),
            (&denied_sight, "vede lo spazio scelto"),
            (&occupied, "uno spazio libero entro la distanza"),
        ] {
            let mut request = (*seed).clone();
            request["placement"] = (*invalid).clone();
            let response = send(&f, &f.dm, &command(&before, "summon", request)).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert!(body(response).await.to_string().contains(expected_message));
            assert_eq!(snapshot(&f, &f.dm).await["active"], before["active"]);
            assert_eq!(
                placement_cost_state(
                    &db,
                    f.campaign,
                    character,
                    item_id,
                    cast_id,
                    concentration_id
                )
                .await,
                costs,
            );
        }
    }
    let mut item_request = item_request;
    item_request["placement"]["visibleToCaster"] = json!(true);
    let mut cast_request = cast_request;
    cast_request["placement"]["visibleToCaster"] = json!(true);
    apply(&f, &f.dm, "summon", item_request).await;
    apply(&f, &f.dm, "summon", cast_request).await;
    assert_eq!(summons(&snapshot(&f, &f.dm).await).len(), 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn ended_concentration_revokes_control_without_deleting_the_creature(db: PgPool) {
    let (f, release, _, view) = setup(&db).await;
    let owner = &f.players[0];
    let character = owner.character.unwrap();
    let epoch: Uuid =
        serde_json::from_value(snapshot(&f, owner).await["membershipEpoch"].clone()).unwrap();
    let encounter: Uuid = serde_json::from_value(view["active"]["id"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(view["sessionId"].clone()).unwrap();
    let focus = Uuid::new_v4();
    let cast = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.character_concentrations(campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
      VALUES($1,$2,$3,$4,$5,1,'2024')").bind(f.campaign).bind(character).bind(focus).bind(release).bind(SPELL).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,encounter_id,spell_release_id)
      VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8,$9)").bind(cast).bind(f.campaign).bind(character).bind(epoch).bind(session)
      .bind(json!({"spell":reference(SPELL)})).bind(json!({"concentrationAfter":focus})).bind(encounter).bind(release)
      .execute(&db).await.unwrap();
    let eligibility = call(
        &f.app,
        &f.dm,
        Method::GET,
        &format!("{}/combat/summons", f.base),
        None,
    )
    .await;
    assert_eq!(eligibility.status(), StatusCode::OK);
    assert_eq!(body(eligibility).await["casts"][0]["castId"], json!(cast));
    let request = json!({"source":{"kind":"cast","castId":cast,"castRevision":1},"placement":placement(),"initiativeTotal":19});
    apply(&f, &f.dm, "summon", request.clone()).await;
    let ready = snapshot(&f, &f.dm).await;
    let pid = summons(&ready)[0]["id"].clone();
    assert_eq!(
        send(&f, &f.dm, &command(&ready, "summon", request))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let before = snapshot(&f, owner).await;
    assert_eq!(summons(&before)[0]["id"], pid);
    apply(&f,&f.dm,"startCreatureConcentration",json!({"participantId":pid,"spell":reference(SPELL),"castLevel":1,"expectedConcentrationId":null})).await;
    let focus_id: Uuid = serde_json::from_value(
        summons(&snapshot(&f, &f.dm).await)[0]["concentration"]["id"].clone(),
    )
    .unwrap();
    apply(
        &f,
        &f.dm,
        "requestCreatureConcentrationCheck",
        json!({"participantId":pid,"concentrationId":focus_id,"dc":12}),
    )
    .await;
    let roll: Uuid = sqlx::query_scalar(
        "SELECT roll_id FROM grimoria.creature_concentration_checks WHERE concentration_id=$1",
    )
    .bind(focus_id)
    .fetch_one(&db)
    .await
    .unwrap();
    let roll_path = format!("/rolls/{roll}");
    assert_eq!(
        f.api(owner, Method::GET, &roll_path, None).await.status(),
        StatusCode::OK
    );
    let result = call(&f.app,owner,Method::POST,&format!("{}/characters/{character}/effects",f.base),Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,"expectedSessionId":session,
        "expectedMembershipEpoch":epoch,"operation":{"kind":"endConcentration","concentrationId":focus},
    }))).await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    assert!(summons(&snapshot(&f, owner).await).is_empty());
    let now = snapshot(&f, &f.dm).await;
    let unconscious = summons(&now);
    assert_eq!(unconscious[0]["id"], pid);
    assert_eq!(unconscious[0]["controller"], Value::Null);
    assert_eq!(unconscious[0]["concentration"]["id"], json!(focus_id));
    assert_eq!(
        f.api(owner, Method::GET, &roll_path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    let reassignment = command(
        &now,
        "control",
        json!({"participantId":pid,"controller":character}),
    );
    assert_eq!(
        send(&f, &f.dm, &reassignment).await.status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        &f.dm,
        "expireSummon",
        json!({"participantId":pid,"summonId":pid,"elapsedMinutes":2}),
    )
    .await;
    assert!(summons(&snapshot(&f, &f.dm).await).is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_focus_ends_durably_when_the_summoners_sheet_despawns_it(db: PgPool) {
    let (f, release, _, view) = setup_with_concentration_end(&db, "dismiss").await;
    let owner = &f.players[0];
    let character = owner.character.unwrap();
    let epoch = snapshot(&f, owner).await["membershipEpoch"].clone();
    let encounter: Uuid = serde_json::from_value(view["active"]["id"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(view["sessionId"].clone()).unwrap();
    let summoner_focus = Uuid::new_v4();
    let cast = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.character_concentrations(campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
      VALUES($1,$2,$3,$4,$5,1,'2024')")
        .bind(f.campaign).bind(character).bind(summoner_focus).bind(release).bind(SPELL).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,encounter_id,spell_release_id)
      VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8,$9)")
        .bind(cast).bind(f.campaign).bind(character).bind(serde_json::from_value::<Uuid>(epoch.clone()).unwrap()).bind(session)
        .bind(json!({"spell":reference(SPELL)})).bind(json!({"concentrationAfter":summoner_focus})).bind(encounter).bind(release)
        .execute(&db).await.unwrap();
    apply(&f,&f.dm,"summon",json!({"source":{"kind":"cast","castId":cast,"castRevision":1},"placement":placement(),"initiativeTotal":19})).await;
    let pid = summons(&snapshot(&f, &f.dm).await)[0]["id"].clone();
    apply(
        &f,
        &f.dm,
        "startCreatureConcentration",
        json!({"participantId":pid,"spell":reference(SPELL),"castLevel":1,"expectedConcentrationId":null}),
    )
    .await;
    let focus: Uuid = serde_json::from_value(
        summons(&snapshot(&f, &f.dm).await)[0]["concentration"]["id"].clone(),
    )
    .unwrap();
    apply(
        &f,
        &f.dm,
        "requestCreatureConcentrationCheck",
        json!({"participantId":pid,"concentrationId":focus,"dc":12}),
    )
    .await;
    let result = call(&f.app,owner,Method::POST,&format!("{}/characters/{character}/effects",f.base),Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,"expectedSessionId":session,
        "expectedMembershipEpoch":epoch,"operation":{"kind":"endConcentration","concentrationId":summoner_focus},
    }))).await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    let stored: bool = sqlx::query_scalar(
        "SELECT state->'participants' @> jsonb_build_array(jsonb_build_object('id',$2::uuid))
        FROM grimoria.combat_encounters WHERE id=$1",
    )
    .bind(encounter)
    .bind(serde_json::from_value::<Uuid>(pid).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(
        stored,
        "A sheet command must leave the encounter row untouched"
    );
    assert!(summons(&snapshot(&f, &f.dm).await).is_empty());
    let ended: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.creature_concentration_ends WHERE campaign_id=$1 AND concentration_id=$2)")
        .bind(f.campaign).bind(focus).fetch_one(&db).await.unwrap();
    assert!(ended);
    let live_checks: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.creature_concentration_checks WHERE concentration_id=$1 AND retired_at IS NULL")
        .bind(focus).fetch_one(&db).await.unwrap();
    assert_eq!(live_checks, 0);
}
