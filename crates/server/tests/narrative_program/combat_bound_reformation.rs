use super::combat::{apply, command, send, snapshot};
use super::combat_bound_calls::{
    CallFixture, checked, member, projected_call, request, setup_with_reformation,
};
use super::*;

const DESTINATION: &str = "Piano della Forgia";

async fn arrive(c: &CallFixture) -> Value {
    let f = &c.f;
    let request = request(c, 0, &c.bearer).await;
    checked(send(f, &f.players[0], &request).await, StatusCode::OK).await;
    let call_id = request["commandId"].clone();
    apply(
        f,
        &f.dm,
        "placeBoundCreatureCall",
        json!({
            "itemId":c.item,"callId":call_id,
            "placement":{"position":"Accanto agli speroni","distanceFeet":20,"unoccupied":true},
        }),
    )
    .await;
    for _ in 0..3 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    call_id
}

async fn die(c: &CallFixture) -> Value {
    let f = &c.f;
    apply(
        f,
        &f.dm,
        "creatureLife",
        json!({
            "participantId":c.individual,"dead":true,"reason":"Morte confermata al tavolo",
        }),
    )
    .await;
    projected_call(&snapshot(f, &f.dm).await)["reformation"].clone()
}

fn attestation(c: &CallFixture, episode: &Value, minute: u32) -> Value {
    json!({
        "itemId":c.item,"episodeId":episode,"destinationConfirmed":true,"destinationLabel":DESTINATION,
        "reformedAtMinutes":minute,"observedAtMinutes":1800,"hitPoints":7,
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_reformation_attests_the_fixed_place_and_late_observation_without_reappearing(
    db: PgPool,
) {
    let c = setup_with_reformation(&db, true).await;
    let f = &c.f;
    let first_call = arrive(&c).await;
    let pending = die(&c).await;
    assert_eq!(pending["pending"], true);
    assert_eq!(pending["canAttest"], true);
    assert_eq!(pending["destinationLabel"], DESTINATION);
    let id = &pending["episodeId"];
    assert!(id.is_string());
    let holder = snapshot(f, &f.players[0]).await;
    assert!(projected_call(&holder).get("reformation").is_none());
    let too_soon = request(&c, 0, &c.bearer).await;
    checked(
        send(f, &f.players[0], &too_soon).await,
        StatusCode::CONFLICT,
    )
    .await;

    let dm = snapshot(f, &f.dm).await;
    let valid = attestation(&c, id, 1439);
    for (field, value) in [
        ("destinationLabel", json!("Altro piano")),
        ("destinationConfirmed", json!(false)),
        ("reformedAtMinutes", json!(1441)),
        ("observedAtMinutes", json!(1438)),
        ("hitPoints", json!(0)),
        ("hitPoints", json!(11)),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        checked(
            send(
                f,
                &f.dm,
                &command(&dm, "attestBoundCreatureReformation", bad),
            )
            .await,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let mut unknown = valid.clone();
    unknown["episodeId"] = json!(Uuid::new_v4());
    checked(
        send(
            f,
            &f.dm,
            &command(&dm, "attestBoundCreatureReformation", unknown),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;

    let encounter = Uuid::parse_str(dm["active"]["id"].as_str().unwrap()).unwrap();
    let item = Uuid::parse_str(c.item.as_str().unwrap()).unwrap();
    let episode: Value = sqlx::query_scalar(
        "SELECT life_state FROM grimoria.combat_bound_creature_calls WHERE encounter_id=$1 AND item_id=$2",
    ).bind(encounter).bind(item).fetch_one(&db).await.unwrap();
    let mut adulterated = episode.clone();
    adulterated["seal"]["creatureEntryFingerprint"] = json!("differente");
    for proof in [&adulterated, &episode] {
        sqlx::query(
            "UPDATE grimoria.combat_bound_creature_calls SET life_state=$3 WHERE encounter_id=$1 AND item_id=$2",
        ).bind(encounter).bind(item).bind(proof).execute(&db).await.unwrap();
        if proof == &adulterated {
            checked(
                send(
                    f,
                    &f.dm,
                    &command(&dm, "attestBoundCreatureReformation", valid.clone()),
                )
                .await,
                StatusCode::CONFLICT,
            )
            .await;
        }
    }

    let confirmed = command(&dm, "attestBoundCreatureReformation", valid.clone());
    let receipt = checked(send(f, &f.dm, &confirmed).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(f, &f.dm, &confirmed).await, StatusCode::OK).await,
        receipt
    );
    let renewed = snapshot(f, &f.dm).await;
    assert!(member(&renewed, &c.individual).is_none());
    let state = projected_call(&renewed);
    assert_eq!(state["reformation"]["pending"], false);
    assert_eq!(
        state["reformation"]["confirmation"]["reformedAtMinutes"],
        1439
    );
    assert_eq!(
        state["reformation"]["confirmation"]["observedAtMinutes"],
        1800
    );
    assert_eq!(state["reformation"]["confirmation"]["hitPoints"], 7);
    checked(
        send(
            f,
            &f.dm,
            &command(&renewed, "attestBoundCreatureReformation", valid),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    let recurring = arrive(&c).await;
    assert_ne!(recurring, first_call);
    let present = snapshot(f, &f.dm).await;
    assert_eq!(member(&present, &c.individual).unwrap()["hp"], 7);
    assert_eq!(projected_call(&present)["presence"]["id"], recurring);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_reformation_records_a_death_without_service_and_rejects_an_older_episode(
    db: PgPool,
) {
    let c = setup_with_reformation(&db, false).await;
    let f = &c.f;
    let first = die(&c).await;
    let corpse = snapshot(f, &f.dm).await;
    assert_eq!(first["pending"], true);
    assert_eq!(first["canAttest"], false);
    assert!(member(&corpse, &c.individual).is_some());
    assert!(projected_call(&corpse)["callId"].is_null());
    let stale = attestation(&c, &first["episodeId"], 1440);
    checked(
        send(
            f,
            &f.dm,
            &command(&corpse, "attestBoundCreatureReformation", stale.clone()),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    apply(f, &f.dm, "creatureLife", json!({
        "participantId":c.individual,"dead":false,"reason":"Correzione dell’annotazione di morte",
    })).await;
    let reversed = projected_call(&snapshot(f, &f.dm).await)["reformation"].clone();
    assert_eq!(reversed["pending"], false);
    assert!(reversed["reversedBy"].is_string());
    let second = die(&c).await;
    assert_ne!(second["episodeId"], first["episodeId"]);
    apply(f, &f.dm, "remove", json!({"participantId":c.individual})).await;
    let source = snapshot(f, &f.dm).await["active"]["id"].clone();
    apply(f, &f.dm, "conclude", json!({})).await;
    apply(f, &f.dm, "startEncounter", json!({
        "title":"L’incontro dopo la riformazione","mode":"hidden","characters":[f.players[0].character],
    })).await;
    let next = snapshot(f, &f.dm).await;
    let bearer = &next["active"]["participants"][0]["id"];
    apply(f, &f.dm, "transferBoundCreatureCall", json!({
        "sourceEncounterId":source,"itemId":c.item,"itemRevision":c.item_revision,"participantId":bearer,
        "wearerConfirmed":true,"associationConfirmed":true,"controlConfirmed":true,
    })).await;
    let absent = snapshot(f, &f.dm).await;
    assert_eq!(
        projected_call(&absent)["reformation"]["episodeId"],
        second["episodeId"]
    );
    checked(
        send(
            f,
            &f.dm,
            &command(&absent, "attestBoundCreatureReformation", stale),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    apply(
        f,
        &f.dm,
        "attestBoundCreatureReformation",
        attestation(&c, &second["episodeId"], 1440),
    )
    .await;
    let confirmed = snapshot(f, &f.dm).await;
    assert_eq!(
        projected_call(&confirmed)["reformation"]["confirmation"]["reformedAtMinutes"],
        1440
    );
    assert!(member(&confirmed, &c.individual).is_none());
    assert_eq!(projected_call(&confirmed)["state"], "absent");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_detachment_does_not_create_a_reformation_episode(db: PgPool) {
    let c = setup_with_reformation(&db, true).await;
    let f = &c.f;
    arrive(&c).await;
    apply(
        f,
        &f.dm,
        "detachBoundCreatureCall",
        json!({"itemId":c.item}),
    )
    .await;
    let detached = snapshot(f, &f.dm).await;
    assert!(projected_call(&detached).get("reformation").is_none());
    assert_eq!(member(&detached, &c.individual).unwrap()["hp"], 4);
    let unknown = attestation(&c, &json!(Uuid::new_v4()), 1440);
    checked(
        send(
            f,
            &f.dm,
            &command(&detached, "attestBoundCreatureReformation", unknown),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
}
