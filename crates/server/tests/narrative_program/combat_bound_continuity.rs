use super::combat::{apply, command, send, snapshot};
use super::combat_bound_calls::{
    CallFixture, checked, member, projected_call, request, setup_with_service,
};
use super::*;

async fn next_encounter(c: &CallFixture) -> (Value, Value, Value) {
    let f = &c.f;
    let original = snapshot(f, &f.dm).await["active"]["id"].clone();
    apply(f, &f.dm, "conclude", json!({})).await;
    apply(
        f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"L’incontro seguente","mode":"hidden",
            "characters":[f.players[0].character,f.players[1].character]
        }),
    )
    .await;
    let view = snapshot(f, &f.dm).await;
    let holder = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(f.players[0].character))
        .unwrap();
    let participant = holder["id"].clone();
    assert_ne!(participant, c.bearer);
    (original, participant, view["active"]["id"].clone())
}

fn transfer_payload(c: &CallFixture, source: &Value, bearer: &Value) -> Value {
    json!({
        "sourceEncounterId":source,"itemId":c.item,"itemRevision":c.item_revision,
        "participantId":bearer,"wearerConfirmed":true,"associationConfirmed":true,"controlConfirmed":true,
    })
}

async fn initiate(c: &CallFixture, bearer: &Value, first: bool) {
    let f = &c.f;
    let dm = snapshot(f, &f.dm).await;
    let row = member(&dm, bearer).unwrap()["rowId"].clone();
    for candidate in dm["active"]["rows"].as_array().unwrap() {
        let total = if (candidate["id"] == row) == first {
            20
        } else {
            10
        };
        apply(
            f,
            &f.dm,
            "initiative",
            json!({"rowId":candidate["id"],"total":total}),
        )
        .await;
    }
    apply(f, &f.dm, "startTurns", json!({})).await;
}

async fn place(c: &CallFixture, call: &Value) {
    apply(
        &c.f,
        &c.f.dm,
        "placeBoundCreatureCall",
        json!({
            "itemId":c.item,"callId":call,
            "placement":{"position":"Accanto al portatore","distanceFeet":20,"unoccupied":true},
        }),
    )
    .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_continuity_keeps_a_paid_request_waiting_for_the_bearer_in_the_next_encounter(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let original_request = request(&c, 0, &c.bearer).await;
    checked(
        send(f, &f.players[0], &original_request).await,
        StatusCode::OK,
    )
    .await;
    let id = &original_request["commandId"];
    let (source, new_bearer, target) = next_encounter(&c).await;
    let target_view = snapshot(f, &f.dm).await;
    let read = &target_view["active"]["boundCreatureCalls"]["transfers"][0];
    assert_eq!(read["sourceEncounterId"], source);
    assert_eq!(read["state"], "scheduled");
    let wrong = command(
        &target_view,
        "returnCreature",
        json!({
            "sourceEncounterId":source,"participantId":c.individual,"controller":null
        }),
    );
    checked(send(f, &f.dm, &wrong).await, StatusCode::CONFLICT).await;

    let mut payload = transfer_payload(&c, &source, &new_bearer);
    payload["nextBearerTurn"] = json!("waiting");
    let origin = command(&target_view, "transferBoundCreatureCall", payload.clone());
    let receipt = checked(send(f, &f.dm, &origin).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.dm, &origin).await, StatusCode::OK).await,
        receipt
    );
    let transfer = projected_call(&snapshot(f, &f.dm).await);
    assert_eq!(transfer["callId"], *id);
    assert_eq!(transfer["requestedEncounterId"], source);
    assert_eq!(transfer["state"], "scheduled");
    assert!(transfer["arrivalVisit"].is_null());
    let renewed = command(
        &snapshot(f, &f.dm).await,
        "transferBoundCreatureCall",
        payload,
    );
    checked(send(f, &f.dm, &renewed).await, StatusCode::CONFLICT).await;
    let viewer = snapshot(f, &f.players[1]).await;
    assert!(
        viewer["active"]["boundCreatureCalls"]
            .get("transfers")
            .is_none()
    );

    place(&c, id).await;
    initiate(&c, &new_bearer, false).await;
    let before = snapshot(f, &f.dm).await;
    assert!(member(&before, &c.individual).is_none());
    assert_eq!(projected_call(&before)["state"], "scheduled");
    apply(f, &f.dm, "nextTurn", json!({})).await;
    let after = snapshot(f, &f.dm).await;
    let arrived = member(&after, &c.individual).unwrap();
    assert_eq!(arrived["hp"], 4);
    assert_eq!(
        arrived["rowId"],
        member(&after, &new_bearer).unwrap()["rowId"]
    );
    assert_eq!(projected_call(&after)["arrivalEncounterId"], target);
    let owner = snapshot(f, &f.players[0]).await;
    assert!(
        member(&owner, &new_bearer).unwrap()["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["id"] == "action" && pool["available"] == true)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_continuity_accepts_an_outside_turn_without_reopening_a_current_turn(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let original = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &original).await, StatusCode::OK).await;
    let id = &original["commandId"];
    let (source, bearer, target) = next_encounter(&c).await;
    initiate(&c, &bearer, true).await;
    let mut payload = transfer_payload(&c, &source, &bearer);
    payload["nextBearerTurn"] = json!("waiting");
    let view = snapshot(f, &f.dm).await;
    checked(
        send(
            f,
            &f.dm,
            &command(&view, "transferBoundCreatureCall", payload.clone()),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    payload["nextBearerTurn"] = json!("attestedElapsed");
    let transferred = command(&view, "transferBoundCreatureCall", payload);
    checked(send(f, &f.dm, &transferred).await, StatusCode::OK).await;
    let waiting = projected_call(&snapshot(f, &f.dm).await);
    assert_eq!(waiting["state"], "awaitingPlacement");
    assert_eq!(waiting["callId"], *id);
    assert_eq!(waiting["boundaryAttestation"], transferred["commandId"]);
    assert!(waiting["arrivalVisit"].is_null());
    place(&c, id).await;
    let appearing = snapshot(f, &f.dm).await;
    assert!(member(&appearing, &c.individual).is_some());
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grimoria.combat_boundaries WHERE encounter_id=$1 AND member_id=$2 AND boundary='start'",
    )
    .bind(Uuid::parse_str(target.as_str().unwrap()).unwrap())
    .bind(Uuid::parse_str(c.individual.as_str().unwrap()).unwrap())
    .fetch_one(&db).await.unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_continuity_preserves_original_appearance_elapsed_time_and_identity(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let original = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &original).await, StatusCode::OK).await;
    let id = &original["commandId"];
    place(&c, id).await;
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    apply(
        f,
        &f.dm,
        "attestBoundCreatureElapsedTime",
        json!({
            "itemId":c.item,"callId":id,"elapsedMinutes":900,
        }),
    )
    .await;
    let (source, bearer, _) = next_encounter(&c).await;
    let mut transfer = transfer_payload(&c, &source, &bearer);
    transfer["elapsedMinutes"] = json!(899);
    let dm = snapshot(f, &f.dm).await;
    checked(
        send(
            f,
            &f.dm,
            &command(&dm, "transferBoundCreatureCall", transfer.clone()),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    transfer["elapsedMinutes"] = json!(1000);
    let mut second_appearance = transfer.clone();
    second_appearance["placement"] =
        json!({"position":"Altro riparo","distanceFeet":20,"unoccupied":true});
    checked(
        send(
            f,
            &f.dm,
            &command(&dm, "transferBoundCreatureCall", second_appearance),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    apply(f, &f.dm, "transferBoundCreatureCall", transfer).await;
    let now = snapshot(f, &f.dm).await;
    let call = projected_call(&now);
    assert_eq!(call["presence"]["id"], *id);
    assert_eq!(call["presence"]["appearanceEncounterId"], source);
    assert_eq!(call["presence"]["elapsedMinutes"], 1000);
    assert_eq!(call["placement"]["position"], "Accanto al portatore");
    let arrived = member(&now, &c.individual).unwrap();
    assert_eq!(arrived["hp"], 4);
    assert_eq!(arrived["rowId"], member(&now, &bearer).unwrap()["rowId"]);
    for elapsed in [1439, 1440] {
        apply(
            f,
            &f.dm,
            "attestBoundCreatureElapsedTime",
            json!({
                "itemId":c.item,"callId":id,"elapsedMinutes":elapsed,
            }),
        )
        .await;
        assert_eq!(
            member(&snapshot(f, &f.dm).await, &c.individual).is_some(),
            elapsed < 1440
        );
    }
    assert_eq!(
        projected_call(&snapshot(f, &f.dm).await)["presence"]["state"],
        "expired"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_continuity_keeps_a_service_that_expired_between_encounters_absent(
    db: PgPool,
) {
    let c = setup_with_service(&db, false, true).await;
    let f = &c.f;
    let original = request(&c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &original).await, StatusCode::OK).await;
    let id = &original["commandId"];
    place(&c, id).await;
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let (source, bearer, _) = next_encounter(&c).await;
    let mut transfer = transfer_payload(&c, &source, &bearer);
    transfer["elapsedMinutes"] = json!(1440);
    apply(f, &f.dm, "transferBoundCreatureCall", transfer).await;
    let state = snapshot(f, &f.dm).await;
    let call = projected_call(&state);
    assert_eq!(call["presence"]["id"], *id);
    assert_eq!(call["presence"]["appearanceEncounterId"], source);
    assert_eq!(call["presence"]["state"], "expired");
    assert_eq!(call["state"], "absent");
    assert!(member(&state, &c.individual).is_none());
}
