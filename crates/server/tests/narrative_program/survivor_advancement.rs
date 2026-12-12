use super::combat::{apply, command, send, snapshot};
use super::*;

const KEEPER: &str = "creature.waystation.lantern-keeper";
const PORTER: &str = "creature.waystation.porter";

fn participant<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["name"] == name)
        .unwrap()
}

fn advancement(participant: &Value, expected_level: u8, hit_die_result: u8) -> Value {
    json!({
        "participantId":participant["id"],
        "reference":participant["reference"],
        "expectedLevel":expected_level,
        "hitDieResult":hit_die_result
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn survivor_advancement_follows_the_same_creature_into_a_later_encounter(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/survivor-advancement.fixture.json"
    ))
    .unwrap();
    let installed = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    let status = installed.status();
    let installed = body(installed).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release = &installed["releaseId"];
    let catalog_lock = call(
        &f.app,
        &f.dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]})),
    )
    .await;
    assert_eq!(
        catalog_lock.status(),
        StatusCode::OK,
        "{}",
        body(catalog_lock).await
    );
    let session = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(session.status(), StatusCode::OK);
    let player = &f.players[0];
    let keeper_seed = json!({
        "name":"Lantern Keeper","kind":"ally","quantity":1,"controller":player.character,
        "reference":{"entryId":KEEPER,"releaseId":release,"revision":1}
    });
    let first = apply(&f, &f.dm, "startEncounter", json!({
        "title":"First night", "mode":"public", "characters":[player.character], "creatures":[
            keeper_seed.clone(), {"name":"Porter","kind":"ally","quantity":1,
                                  "reference":{"entryId":PORTER,"releaseId":release,"revision":1}}
        ]
    })).await;
    let initial = snapshot(&f, &f.dm).await;
    let keeper = participant(&initial, "Lantern Keeper");
    let id = keeper["id"].clone();
    assert_eq!(
        keeper["survivorAdvancement"],
        json!({"level":1,"hitDice":{"count":2,"sides":6}})
    );
    let undeclared = participant(&initial, "Porter");
    assert!(undeclared.get("survivorAdvancement").is_none());
    let refused = send(
        &f,
        &f.dm,
        &command(&initial, "advanceSurvivor", advancement(undeclared, 1, 1)),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let player_view = snapshot(&f, player).await;
    assert_eq!(participant(&player_view, "Lantern Keeper")["id"], id);
    assert!(
        participant(&player_view, "Lantern Keeper")
            .get("survivorAdvancement")
            .is_none()
    );
    let forbidden = send(
        &f,
        player,
        &command(&player_view, "advanceSurvivor", advancement(keeper, 1, 1)),
    )
    .await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    let mut stale_reference = advancement(keeper, 1, 1);
    stale_reference["reference"]["revision"] = json!(2);
    for (payload, status) in [
        (stale_reference, StatusCode::CONFLICT),
        (advancement(keeper, 2, 1), StatusCode::CONFLICT),
        (advancement(keeper, 1, 7), StatusCode::BAD_REQUEST),
        (advancement(keeper, 1, 0), StatusCode::BAD_REQUEST),
    ] {
        let response = send(&f, &f.dm, &command(&initial, "advanceSurvivor", payload)).await;
        assert_eq!(response.status(), status, "{}", body(response).await);
    }
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({
            "participantId":id,"operation":{"kind":"setCurrent","current":4}
        }),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    let advance = command(&view, "advanceSurvivor", advancement(keeper, 1, 1));
    let response = send(&f, &f.dm, &advance).await;
    assert_eq!(response.status(), StatusCode::OK);
    let recorded = body(response).await;
    let retry = send(&f, &f.dm, &advance).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, recorded);
    let advanced = snapshot(&f, &f.dm).await;
    let winner = participant(&advanced, "Lantern Keeper");
    assert_eq!(winner["hp"], 4);
    assert_eq!(winner["maxHp"], 7);
    assert_eq!(
        winner["survivorAdvancement"],
        json!({"level":2,"hitDice":{"count":3,"sides":6}})
    );
    assert_eq!(
        winner["statBlock"]["hitDice"],
        json!({"count":2,"sides":6,"bonus":-2})
    );
    let stale = command(&view, "advanceSurvivor", advancement(keeper, 1, 6));
    assert_eq!(send(&f, &f.dm, &stale).await.status(), StatusCode::CONFLICT);

    apply(&f, &f.dm, "conclude", json!({})).await;
    let mut separate_seed = keeper_seed;
    separate_seed["name"] = json!("Another Keeper");
    separate_seed["controller"] = Value::Null;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Second night","creatures":[separate_seed]
        }),
    )
    .await;
    let recall = json!({"sourceEncounterId":first["id"],"participantId":id});
    apply(&f, &f.dm, "returnCreature", recall.clone()).await;
    let view = snapshot(&f, &f.dm).await;
    let returned = participant(&view, "Lantern Keeper");
    let separate = participant(&view, "Another Keeper");
    assert_eq!(returned["id"], id);
    assert_ne!(returned["presentationId"], keeper["presentationId"]);
    assert_eq!(
        returned["survivorAdvancement"],
        winner["survivorAdvancement"]
    );
    assert_eq!(returned["maxHp"], 7);
    assert_eq!(returned["hp"], 4);
    assert_ne!(separate["id"], id);
    assert_eq!(separate["survivorAdvancement"]["level"], 1);
    assert_eq!(
        send(&f, &f.dm, &command(&view, "returnCreature", recall))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    apply(&f, &f.dm, "advanceSurvivor", advancement(returned, 2, 6)).await;
    let view = snapshot(&f, &f.dm).await;
    let final_keeper = participant(&view, "Lantern Keeper");
    assert_eq!(final_keeper["hp"], 4);
    assert_eq!(final_keeper["maxHp"], 12);
    assert_eq!(
        final_keeper["survivorAdvancement"],
        json!({"level":3,"hitDice":{"count":4,"sides":6}})
    );
    let cap = command(&view, "advanceSurvivor", advancement(final_keeper, 3, 5));
    assert_eq!(send(&f, &f.dm, &cap).await.status(), StatusCode::CONFLICT);
}
