use super::combat::{apply, command, send, snapshot};
use super::*;

const ITEM: &str = "magic-item.brasswork.clock";
const CREATURE: &str = "creature.brasswork.messenger";
const NAME: &str = "Messaggero riservato";

struct CallFixture {
    f: Fixture,
    bearer: Value,
    second: Value,
    individual: Value,
    item: Value,
    item_revision: Value,
    bearer_row: Value,
}

fn member(view: &Value, id: &Value) -> Option<Value> {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *id)
        .cloned()
}

fn projected_call(view: &Value) -> Value {
    view["active"]["boundCreatureCalls"]["calls"][0].clone()
}

async fn checked(response: Response, expected: StatusCode) -> Value {
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, expected, "{result}");
    result
}

async fn setup(db: &PgPool, dead: bool) -> CallFixture {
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
    pack["manifest"]["sources"][0]["edition"] = json!("2024");
    let source = pack["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == ITEM)
        .unwrap();
    source["data"].as_object_mut().unwrap().remove("summon");
    source["data"]["boundCreatureCall"] = json!({
        "version":1,"actor":"bearer","timing":"action","arrival":"startOfNextBearerTurn",
        "initiative":"withBearer","rangeFeet":20,"statBlock":{"target":CREATURE}
    });
    let installed = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(pack),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let release = &installed["releaseId"];
    checked(
        call(
            &f.app,
            &f.dm,
            Method::PUT,
            &format!("{}/catalog/lock", f.base),
            Some(json!({
                "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]
            })),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    for player in &f.players[..2] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
            VALUES($1,$2,$3,'transcription',1,'{}','{\"hitPoints\":{\"current\":10,\"maximum\":10,\"temporary\":0}}','{}')")
            .bind(player.character).bind(f.campaign).bind(player.id).execute(db).await.unwrap();
    }
    let inventory = format!(
        "{}/characters/{}/inventory",
        f.base,
        f.players[0].character.unwrap()
    );
    let bag = checked(
        call(&f.app, &f.dm, Method::GET, &inventory, None).await,
        StatusCode::OK,
    )
    .await;
    let assigned = checked(call(&f.app, &f.dm, Method::POST, &inventory, Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":bag["revision"],"expectedSessionId":bag["sessionId"],
        "expectedMembershipEpoch":bag["membershipEpoch"],
        "operation":{"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
            "item":{"reference":{"packId":"demo.brasswork","packVersion":"1.0.0","entryId":ITEM,"revision":1}}}}
    }))).await, StatusCode::OK).await;
    let item = assigned["itemId"].clone();
    let bag = checked(
        call(&f.app, &f.dm, Method::GET, &inventory, None).await,
        StatusCode::OK,
    )
    .await;
    checked(call(&f.app, &f.dm, Method::POST, &inventory, Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":bag["revision"],"expectedSessionId":bag["sessionId"],
        "expectedMembershipEpoch":bag["membershipEpoch"],
        "operation":{"kind":"attune","itemId":item,"attuned":true,"overrideReason":"Preparazione del tavolo di prova"}
    }))).await, StatusCode::OK).await;
    let bag = checked(
        call(&f.app, &f.dm, Method::GET, &inventory, None).await,
        StatusCode::OK,
    )
    .await;
    let item_revision = bag["items"][0]["revision"].clone();
    assert!(item_revision.is_number());
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Richiamo differito","mode":"hidden",
            "characters":[f.players[0].character,f.players[1].character],
            "creatures":[
                {"name":NAME,"kind":"neutral","quantity":1,"maxHp":10,
                    "reference":{"entryId":CREATURE,"releaseId":release,"revision":1}},
                {"name":NAME,"kind":"neutral","quantity":1,"maxHp":10}
            ]
        }),
    )
    .await;
    let dm = snapshot(&f, &f.dm).await;
    let participants = dm["active"]["participants"].as_array().unwrap();
    let find_character = |i: usize| {
        participants
            .iter()
            .find(|row| row["characterId"] == json!(f.players[i].character))
            .unwrap()
    };
    let bearer = find_character(0)["id"].clone();
    let bearer_row = find_character(0)["rowId"].clone();
    let second = find_character(1)["id"].clone();
    let individual = participants
        .iter()
        .find(|row| row["reference"]["entryId"] == CREATURE)
        .unwrap()["id"]
        .clone();
    let lookalike = participants
        .iter()
        .find(|row| row["name"] == NAME && row["reference"].is_null())
        .unwrap()["id"]
        .clone();
    let mut bind = command(
        &dm,
        "bindCreatureCall",
        json!({
            "itemId":item,"itemRevision":item_revision,"participantId":bearer,"creatureId":lookalike,
            "wearerConfirmed":true,"associationConfirmed":true,
        }),
    );
    checked(send(&f, &f.dm, &bind).await, StatusCode::CONFLICT).await;
    bind["commandId"] = json!(Uuid::new_v4());
    bind["payload"]["creatureId"] = individual.clone();
    checked(send(&f, &f.dm, &bind).await, StatusCode::OK).await;
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":individual,
        "operation":{"kind":"setCurrent","current":4}}),
    )
    .await;
    if dead {
        apply(
            &f,
            &f.dm,
            "creatureLife",
            json!({"participantId":individual,"dead":true,"reason":"Verifica dell’indisponibilità"}),
        )
        .await;
    }
    apply(&f, &f.dm, "remove", json!({"participantId":individual})).await;
    for (index, row) in dm["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| !row["members"].as_array().unwrap().contains(&individual))
        .enumerate()
    {
        let total = if row["id"] == bearer_row {
            20
        } else {
            10 - index
        };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    CallFixture {
        f,
        bearer,
        second,
        individual,
        item,
        item_revision,
        bearer_row,
    }
}

async fn request(c: &CallFixture, player: usize, participant: &Value) -> Value {
    let f = &c.f;
    let view = snapshot(f, &f.players[player]).await;
    let mut cmd = command(
        &view,
        "scheduleBoundCreatureCall",
        json!({
            "participantId":participant,"itemId":c.item,"itemRevision":c.item_revision
        }),
    );
    cmd["expectedRevision"] = member(&view, participant).unwrap()["economy"]["revision"].clone();
    cmd
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_calls_preserve_identity_and_the_original_turn_when_placed_late(db: PgPool) {
    let c = setup(&db, false).await;
    let f = &c.f;
    let other = request(&c, 1, &c.second).await;
    checked(send(f, &f.players[1], &other).await, StatusCode::NOT_FOUND).await;
    let owner = request(&c, 0, &c.bearer).await;
    let done = checked(send(f, &f.players[0], &owner).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.players[0], &owner).await, StatusCode::OK).await,
        done
    );
    let view = snapshot(f, &f.players[0]).await;
    assert_eq!(projected_call(&view)["state"], "scheduled");
    assert!(!view.to_string().contains(NAME));
    assert!(!view.to_string().contains(c.individual.as_str().unwrap()));
    assert_eq!(
        snapshot(f, &f.players[1]).await["active"]["boundCreatureCalls"]["calls"],
        json!([])
    );
    let payer = member(&view, &c.bearer).unwrap();
    assert!(
        payer["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["id"] == "action" && pool["available"] == false)
    );
    let before = snapshot(f, &f.dm).await;
    let place = |feet| {
        json!({"itemId":c.item,"callId":owner["commandId"],
        "placement":{"position":"Accanto al portatore","distanceFeet":feet,"unoccupied":true}})
    };
    checked(
        send(
            f,
            &f.dm,
            &command(&before, "placeBoundCreatureCall", place(21)),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    apply(f, &f.dm, "nextTurn", json!({})).await;
    apply(f, &f.dm, "previousTurn", json!({})).await;
    apply(f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(
        projected_call(&snapshot(f, &f.dm).await)["state"],
        "scheduled"
    );
    apply(f, &f.dm, "nextTurn", json!({})).await;
    apply(f, &f.dm, "nextTurn", json!({})).await;
    let boundary = snapshot(f, &f.dm).await;
    let outcome = projected_call(&boundary);
    assert_eq!(boundary["active"]["currentRow"], c.bearer_row);
    assert_eq!(outcome["state"], "awaitingPlacement");
    assert!(outcome["arrivalVisit"].is_number());
    assert!(member(&boundary, &c.individual).is_none());
    let player_boundary = projected_call(&snapshot(f, &f.players[0]).await);
    assert_eq!(player_boundary["state"], "awaitingPlacement");
    assert!(player_boundary.get("arrivalVisit").is_none());
    apply(f, &f.dm, "nextTurn", json!({})).await;
    let cmd = command(
        &snapshot(f, &f.dm).await,
        "placeBoundCreatureCall",
        place(20),
    );
    let receipt = checked(send(f, &f.dm, &cmd).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.dm, &cmd).await, StatusCode::OK).await,
        receipt
    );
    let after = snapshot(f, &f.dm).await;
    let restored = member(&after, &c.individual).unwrap();
    assert_eq!(restored["hp"], 4);
    assert_eq!(restored["reference"]["entryId"], CREATURE);
    assert_eq!(restored["rowId"], c.bearer_row);
    assert!(restored["controller"].is_null());
    assert_eq!(
        projected_call(&after)["arrivalVisit"],
        outcome["arrivalVisit"]
    );
    let starts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grimoria.combat_boundaries WHERE encounter_id=$1 AND member_id=$2 AND boundary='start'",
    )
    .bind(Uuid::parse_str(after["active"]["id"].as_str().unwrap()).unwrap())
    .bind(Uuid::parse_str(c.individual.as_str().unwrap()).unwrap())
    .fetch_one(&db).await.unwrap();
    assert_eq!(starts, 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_preplacement_is_resolved_once_and_detachment_cancels_the_next_call(
    db: PgPool,
) {
    let c = setup(&db, false).await;
    let f = &c.f;
    let owner = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &owner).await, StatusCode::OK).await;
    apply(
        f,
        &f.dm,
        "placeBoundCreatureCall",
        json!({
            "itemId":c.item,"callId":owner["commandId"],
            "placement":{"position":"Al riparo","distanceFeet":20,"unoccupied":true}
        }),
    )
    .await;
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let arrived = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&arrived)["state"], "arrived");
    assert_eq!(
        member(&arrived, &c.individual).unwrap()["rowId"],
        c.bearer_row
    );
    apply(f, &f.dm, "remove", json!({"participantId":c.individual})).await;
    let second = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &second).await, StatusCode::OK).await;
    apply(
        f,
        &f.dm,
        "detachBoundCreatureCall",
        json!({"itemId":c.item}),
    )
    .await;
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let final_view = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&final_view)["state"], "detached");
    assert!(member(&final_view, &c.individual).is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_death_does_not_spend_the_bearers_action_or_restore_the_participant(
    db: PgPool,
) {
    let c = setup(&db, true).await;
    let f = &c.f;
    let owner = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &owner).await, StatusCode::CONFLICT).await;
    let view = snapshot(f, &f.players[0]).await;
    let payer = member(&view, &c.bearer).unwrap();
    assert!(
        payer["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["id"] == "action" && pool["available"] == true)
    );
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let view = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&view)["state"], "unavailable");
    assert!(projected_call(&view)["callId"].is_null());
    assert!(member(&view, &c.individual).is_none());
}
