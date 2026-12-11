use super::combat::{apply, command, send, snapshot};
use super::*;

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
