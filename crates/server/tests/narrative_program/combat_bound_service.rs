use super::combat::{apply, command, send, snapshot};
use super::combat_bound_calls::{
    CallFixture, checked, member, projected_call, request, reveal, setup_with_service,
};
use super::*;

async fn cycle(c: &CallFixture) {
    for _ in 0..3 {
        apply(&c.f, &c.f.dm, "nextTurn", json!({})).await;
    }
}

async fn scheduled(c: &CallFixture, preplace: bool) -> Value {
    let owner = request(c, 0, &c.bearer).await;
    checked(send(&c.f, &c.f.players[0], &owner).await, StatusCode::OK).await;
    let id = owner["commandId"].clone();
    if preplace {
        place(c, &id).await;
    }
    id
}

async fn place(c: &CallFixture, id: &Value) {
    apply(
        &c.f,
        &c.f.dm,
        "placeBoundCreatureCall",
        json!({
            "itemId":c.item,"callId":id,
            "placement":{"position":"Al riparo","distanceFeet":20,"unoccupied":true},
        }),
    )
    .await;
}

async fn elapsed(c: &CallFixture, id: &Value, minutes: u32) -> Value {
    command(
        &snapshot(&c.f, &c.f.dm).await,
        "attestBoundCreatureElapsedTime",
        json!({"itemId":c.item,"callId":id,"elapsedMinutes":minutes}),
    )
}

async fn dismissal(c: &CallFixture, id: &Value) -> Value {
    let owner = snapshot(&c.f, &c.f.players[0]).await;
    let mut cmd = command(
        &owner,
        "dismissBoundCreatureCall",
        json!({
            "itemId":c.item,"participantId":c.bearer,"callId":id,"itemRevision":c.item_revision,
        }),
    );
    cmd["expectedRevision"] = member(&owner, &c.bearer).unwrap()["economy"]["revision"].clone();
    cmd
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_service_begins_at_appearance_and_expiry_is_tied_to_its_own_receipt(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let first = scheduled(&c, false).await;
    cycle(&c).await;
    let before = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&before)["state"], "awaitingPlacement");
    assert!(projected_call(&before).get("presence").is_none());
    let premature = elapsed(&c, &first, 1440).await;
    checked(send(f, &f.dm, &premature).await, StatusCode::CONFLICT).await;

    apply(f, &f.dm, "nextTurn", json!({})).await;
    place(&c, &first).await;
    let appeared = snapshot(f, &f.dm).await;
    let presence = projected_call(&appeared)["presence"].clone();
    assert_eq!(presence["state"], "arrived");
    assert_eq!(presence["elapsedMinutes"], 0);
    assert_eq!(presence["durationMinutes"], 1440);
    assert_eq!(member(&appeared, &c.individual).unwrap()["hp"], 4);

    let wrong = elapsed(&c, &json!(Uuid::new_v4()), 1440).await;
    checked(send(f, &f.dm, &wrong).await, StatusCode::CONFLICT).await;
    let near = elapsed(&c, &first, 1439).await;
    let receipt = checked(send(f, &f.dm, &near).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.dm, &near).await, StatusCode::OK).await,
        receipt
    );
    let backwards = elapsed(&c, &first, 1438).await;
    checked(send(f, &f.dm, &backwards).await, StatusCode::CONFLICT).await;
    assert!(member(&snapshot(f, &f.dm).await, &c.individual).is_some());
    let final_minute = elapsed(&c, &first, 1440).await;
    checked(send(f, &f.dm, &final_minute).await, StatusCode::OK).await;
    let expired = snapshot(f, &f.dm).await;
    assert!(member(&expired, &c.individual).is_none());
    assert_eq!(projected_call(&expired)["presence"]["state"], "expired");

    for _ in 0..2 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let second = scheduled(&c, true).await;
    cycle(&c).await;
    let stale = elapsed(&c, &first, 1600).await;
    checked(send(f, &f.dm, &stale).await, StatusCode::CONFLICT).await;
    let active = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&active)["presence"]["id"], second);
    assert_eq!(projected_call(&active)["presence"]["elapsedMinutes"], 0);
    assert_eq!(member(&active, &c.individual).unwrap()["hp"], 4);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_service_control_requires_current_property_and_dismissal_costs_one_action(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let first = scheduled(&c, true).await;
    cycle(&c).await;
    let owner = snapshot(f, &f.players[0]).await;
    let controlled = member(&owner, &c.individual).unwrap();
    assert_eq!(controlled["controller"], json!(f.players[0].character));
    assert_eq!(controlled["own"], true);
    assert!(controlled.get("statBlock").is_none());
    assert!(member(&snapshot(f, &f.players[1]).await, &c.individual).is_none());

    reveal(f, &c.item, false).await;
    let concealed = snapshot(f, &f.players[0]).await;
    assert!(member(&concealed, &c.individual).is_none());
    assert_eq!(
        concealed["active"]["boundCreatureCalls"]["calls"],
        json!([])
    );
    let blocked = dismissal(&c, &first).await;
    checked(
        send(f, &f.players[0], &blocked).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    reveal(f, &c.item, true).await;
    let dismiss = dismissal(&c, &first).await;
    let receipt = checked(send(f, &f.players[0], &dismiss).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.players[0], &dismiss).await, StatusCode::OK).await,
        receipt
    );
    let dismissed = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&dismissed)["presence"]["state"], "dismissed");
    assert!(member(&dismissed, &c.individual).is_none());
    let owner = snapshot(f, &f.players[0]).await;
    let holder = member(&owner, &c.bearer).unwrap();
    assert!(
        holder["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["id"] == "action" && pool["available"] == false)
    );

    cycle(&c).await;
    let second = scheduled(&c, true).await;
    cycle(&c).await;
    assert_ne!(first, second);
    apply(
        f,
        &f.dm,
        "detachBoundCreatureCall",
        json!({"itemId":c.item}),
    )
    .await;
    let detached = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&detached)["presence"]["state"], "detached");
    let still_present = member(&detached, &c.individual).unwrap();
    assert_eq!(still_present["hp"], 4);
    assert!(still_present["controller"].is_null());
    let end = elapsed(&c, &second, 1440).await;
    checked(send(f, &f.dm, &end).await, StatusCode::CONFLICT).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_service_confirmed_creature_death_ends_presence_without_reforming_it(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    scheduled(&c, true).await;
    cycle(&c).await;
    apply(
        f,
        &f.dm,
        "creatureHp",
        json!({
            "participantId":c.individual,"operation":{"kind":"setCurrent","current":0}
        }),
    )
    .await;
    let zero = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&zero)["presence"]["state"], "arrived");
    assert!(member(&zero, &c.individual).is_some());
    apply(
        f,
        &f.dm,
        "creatureLife",
        json!({
            "participantId":c.individual,"dead":true,"reason":"Morte confermata al tavolo"
        }),
    )
    .await;
    let dead = snapshot(f, &f.dm).await;
    assert!(member(&dead, &c.individual).is_none());
    assert_eq!(projected_call(&dead)["presence"]["state"], "creatureDead");
    let impossible = request(&c, 0, &c.bearer).await;
    checked(
        send(f, &f.players[0], &impossible).await,
        StatusCode::CONFLICT,
    )
    .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_service_bearer_finalization_parks_the_original_creature(db: PgPool) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    scheduled(&c, true).await;
    cycle(&c).await;
    let character = format!("{}/characters/{}", f.base, f.players[0].character.unwrap());
    let sheet = checked(
        call(
            &f.app,
            &f.dm,
            Method::GET,
            &format!("{character}/sheet"),
            None,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let death = format!("{character}/death");
    let declared = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &death,
            Some(json!({
                "action":"declare","revision":sheet["revision"]
            })),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let still_present = snapshot(f, &f.dm).await;
    assert_eq!(
        projected_call(&still_present)["presence"]["state"],
        "arrived"
    );
    let finalize = json!({"action":"finalize","revision":declared["revision"]});
    checked(
        call(&f.app, &f.dm, Method::POST, &death, Some(finalize.clone())).await,
        StatusCode::OK,
    )
    .await;
    checked(
        call(&f.app, &f.dm, Method::POST, &death, Some(finalize)).await,
        StatusCode::OK,
    )
    .await;
    let ended = snapshot(f, &f.dm).await;
    assert_eq!(projected_call(&ended)["presence"]["state"], "bearerDead");
    assert!(member(&ended, &c.individual).is_none());
    let receipts: Vec<_> = ended["active"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "combat.boundCreature.serviceEnded")
        .collect();
    assert_eq!(receipts.len(), 1);
    assert!(receipts[0]["detail"]["bearerDeathEventId"].is_string());
}
