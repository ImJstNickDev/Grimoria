use super::combat::{apply, command, send, snapshot};
use super::*;

const ITEM: &str = "magic-item.brasswork.clock";
const CREATURE: &str = "creature.brasswork.messenger";
const NAME: &str = "Messaggero riservato";

pub(super) struct CallFixture {
    pub(super) f: Fixture,
    pub(super) bearer: Value,
    pub(super) second: Value,
    pub(super) individual: Value,
    pub(super) item: Value,
    pub(super) item_revision: Value,
    pub(super) bearer_row: Value,
}

pub(super) fn member(view: &Value, id: &Value) -> Option<Value> {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *id)
        .cloned()
}

pub(super) fn projected_call(view: &Value) -> Value {
    view["active"]["boundCreatureCalls"]["calls"][0].clone()
}

pub(super) async fn checked(response: Response, expected: StatusCode) -> Value {
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, expected, "{result}");
    result
}

fn inventory_path(f: &Fixture) -> String {
    format!(
        "{}/characters/{}/inventory",
        f.base,
        f.players[0].character.unwrap()
    )
}

async fn inventory_view(f: &Fixture) -> Value {
    checked(
        call(&f.app, &f.dm, Method::GET, &inventory_path(f), None).await,
        StatusCode::OK,
    )
    .await
}

async fn inventory_operation(f: &Fixture, operation: Value, expected: StatusCode) -> Value {
    let bag = inventory_view(f).await;
    checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &inventory_path(f),
            Some(json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedRevision":bag["revision"],"expectedSessionId":bag["sessionId"],
                "expectedMembershipEpoch":bag["membershipEpoch"],"operation":operation
            })),
        )
        .await,
        expected,
    )
    .await
}

pub(super) async fn reveal(f: &Fixture, item: &Value, revealed: bool) {
    let bag = inventory_view(f).await;
    let item = bag["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *item)
        .unwrap();
    let property = item["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["field"] == "mechanics")
        .unwrap();
    let owner = bag["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|recipient| recipient["characterId"] == json!(f.players[0].character))
        .unwrap();
    inventory_operation(
        f,
        json!({
            "kind":"revealProperty","itemId":item["id"],"expectedItemRevision":item["revision"],
            "propertyId":property["id"],"recipientId":owner["id"],"revealed":revealed
        }),
        StatusCode::OK,
    )
    .await;
}

async fn setup(db: &PgPool, dead: bool) -> CallFixture {
    setup_with_service(db, dead, false).await
}

pub(super) async fn setup_with_reformation(db: &PgPool, parked: bool) -> CallFixture {
    setup_catalog_fixture(db, false, true, true, parked).await
}

pub(super) async fn setup_with_service(db: &PgPool, dead: bool, service: bool) -> CallFixture {
    setup_catalog_fixture(db, dead, service, false, true).await
}

async fn setup_catalog_fixture(
    db: &PgPool,
    dead: bool,
    service: bool,
    reformation: bool,
    parked: bool,
) -> CallFixture {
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
    if service {
        source["data"]["boundCreatureCall"]["service"] = json!({
            "durationMinutes":1440,"dismissal":"action","endsOn":"bearerOrCreatureDeath",
            "control":"attestedBearer"
        });
    }
    if reformation {
        source["data"]["boundCreatureCall"]["service"]["reformation"] = json!({
            "withinMinutes":1440,"destinationLabel":"Piano della Forgia",
        });
    }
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
    let assigned = inventory_operation(&f, json!({
        "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
            "item":{"reference":{"packId":"demo.brasswork","packVersion":"1.0.0","entryId":ITEM,"revision":1},
                "secrets":[{"field":"mechanics","label":"Richiamo riservato"}]}}
    }), StatusCode::OK).await;
    let item = assigned["itemId"].clone();
    inventory_operation(&f, json!({
        "kind":"attune","itemId":item,"attuned":true,"overrideReason":"Preparazione del tavolo di prova"
    }), StatusCode::OK).await;
    reveal(&f, &item, true).await;
    let item_revision = inventory_view(&f).await["items"][0]["revision"].clone();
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
            "wearerConfirmed":true,"associationConfirmed":true,"controlConfirmed":service,
        }),
    );
    checked(send(&f, &f.dm, &bind).await, StatusCode::CONFLICT).await;
    bind["commandId"] = json!(Uuid::new_v4());
    bind["payload"]["creatureId"] = individual.clone();
    if service {
        let missing_control = command(
            &dm,
            "bindCreatureCall",
            json!({
                "itemId":item,"itemRevision":item_revision,"participantId":bearer,"creatureId":individual,
                "wearerConfirmed":true,"associationConfirmed":true,
            }),
        );
        checked(
            send(&f, &f.dm, &missing_control).await,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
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
    if parked {
        apply(&f, &f.dm, "remove", json!({"participantId":individual})).await;
    }
    for (index, row) in dm["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| !parked || !row["members"].as_array().unwrap().contains(&individual))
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

pub(super) async fn request(c: &CallFixture, player: usize, participant: &Value) -> Value {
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

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_authorization_redacts_revocation_and_reattests_only_the_same_live_binding(
    db: PgPool,
) {
    let c = setup(&db, false).await;
    let f = &c.f;
    inventory_operation(f, json!({
        "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
            "item":{"name":"Richiamo senza riferimento","mechanics":{"kind":"magic-item","data":{
                "rarity":"uncommon","boundCreatureCall":{
                    "version":1,"actor":"bearer","timing":"action","arrival":"startOfNextBearerTurn",
                    "initiative":"withBearer","rangeFeet":20,"statBlock":{"target":CREATURE}
                }
            }}}}
    }), StatusCode::BAD_REQUEST).await;
    let other = snapshot(f, &f.players[1]).await;
    assert_eq!(other["active"]["boundCreatureCalls"]["calls"], json!([]));
    let view = snapshot(f, &f.players[0]).await;
    assert_eq!(projected_call(&view)["state"], "ready");
    assert!(projected_call(&view).get("creatureId").is_none());
    assert!(projected_call(&view).get("callId").is_none());

    reveal(f, &c.item, false).await;
    let hidden = snapshot(f, &f.players[0]).await;
    assert_eq!(hidden["active"]["boundCreatureCalls"]["calls"], json!([]));
    let revoked = request(&c, 0, &c.bearer).await;
    let mut random = revoked.clone();
    random["commandId"] = json!(Uuid::new_v4());
    random["payload"]["itemId"] = json!(Uuid::new_v4());
    let revoked_error = checked(
        send(f, &f.players[0], &revoked).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let nonexistent_error =
        checked(send(f, &f.players[0], &random).await, StatusCode::NOT_FOUND).await;
    assert_eq!(revoked_error["error"], nonexistent_error["error"]);

    reveal(f, &c.item, true).await;
    inventory_operation(
        f,
        json!({
            "kind":"customizeItem","itemId":c.item,"expectedItemRevision":c.item_revision,
            "name":"Orologio inciso","reason":"Aggiorna il nome annotato"
        }),
        StatusCode::OK,
    )
    .await;
    let current = inventory_view(f).await["items"][0]["revision"].clone();
    assert_ne!(current, c.item_revision);
    assert_eq!(
        projected_call(&snapshot(f, &f.players[0]).await)["state"],
        "unavailable"
    );
    let mut pending = request(&c, 0, &c.bearer).await;
    pending["payload"]["itemRevision"] = current.clone();
    checked(send(f, &f.players[0], &pending).await, StatusCode::CONFLICT).await;

    let confirm = |creature: &Value| {
        json!({
            "itemId":c.item,"itemRevision":current,"participantId":c.bearer,"creatureId":creature,
            "wearerConfirmed":true,"associationConfirmed":true
        })
    };
    let view = snapshot(f, &f.dm).await;
    let wrong = command(&view, "reattestCreatureCall", confirm(&c.second));
    checked(send(f, &f.dm, &wrong).await, StatusCode::CONFLICT).await;
    let attestation = command(&view, "reattestCreatureCall", confirm(&c.individual));
    let confirmed = checked(send(f, &f.dm, &attestation).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.dm, &attestation).await, StatusCode::OK).await,
        confirmed
    );
    let view = snapshot(f, &f.dm).await;
    let audit = view["active"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["detail"]["operation"] == "reattestCreatureCall")
        .unwrap();
    assert_eq!(audit["detail"]["previousItemRevision"], c.item_revision);
    assert_eq!(audit["detail"]["pins"]["itemRevision"], current);
    assert_eq!(audit["detail"]["pins"]["item"]["entryId"], ITEM);
    assert_eq!(audit["detail"]["pins"]["creature"]["entryId"], CREATURE);
    assert_eq!(
        projected_call(&snapshot(f, &f.players[0]).await)["state"],
        "ready"
    );

    pending["commandId"] = json!(Uuid::new_v4());
    checked(send(f, &f.players[0], &pending).await, StatusCode::OK).await;
    apply(
        f,
        &f.dm,
        "detachBoundCreatureCall",
        json!({"itemId":c.item}),
    )
    .await;
    let detached = projected_call(&snapshot(f, &f.players[0]).await);
    assert_eq!(detached["state"], "unavailable");
    assert!(detached.get("callId").is_none());
    let final_view = snapshot(f, &f.dm).await;
    let blocked = command(&final_view, "reattestCreatureCall", confirm(&c.individual));
    checked(send(f, &f.dm, &blocked).await, StatusCode::CONFLICT).await;
    let placement = command(
        &final_view,
        "placeBoundCreatureCall",
        json!({
            "itemId":c.item,"callId":pending["commandId"],
            "placement":{"position":"Al riparo","distanceFeet":20,"unoccupied":true}
        }),
    );
    checked(send(f, &f.dm, &placement).await, StatusCode::CONFLICT).await;
    assert!(member(&final_view, &c.individual).is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_absence_preserves_the_native_historical_return(db: PgPool) {
    let c = setup(&db, false).await;
    let f = &c.f;
    let source = snapshot(f, &f.dm).await["active"]["id"].clone();
    apply(
        f,
        &f.dm,
        "detachBoundCreatureCall",
        json!({"itemId":c.item}),
    )
    .await;
    apply(f, &f.dm, "conclude", json!({})).await;
    apply(
        f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Incontro successivo","mode":"hidden","characters":[f.players[0].character],
        }),
    )
    .await;
    apply(
        f,
        &f.dm,
        "returnCreature",
        json!({
            "sourceEncounterId":source,"participantId":c.individual,"controller":null
        }),
    )
    .await;
    let after = snapshot(f, &f.dm).await;
    let creature = member(&after, &c.individual).unwrap();
    assert_eq!(creature["hp"], 4);
    assert_eq!(creature["reference"]["entryId"], CREATURE);
    assert!(creature["controller"].is_null());
    assert_eq!(after["active"]["boundCreatureCalls"]["calls"], json!([]));
}

#[path = "combat_bound_calls/concurrency.rs"]
mod concurrency;
