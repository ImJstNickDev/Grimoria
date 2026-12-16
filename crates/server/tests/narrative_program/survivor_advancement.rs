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

fn talent(participant: &Value, current: u8, level: u8, id: &str, values: &[&str]) -> Value {
    json!({"participantId":participant["id"],"reference":participant["reference"],
        "expectedLevel":current,"level":level,"choiceId":id,"proficiencies":values})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn survivor_proficiency_talents_follow_the_creature_without_stacking(db: PgPool) {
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
    assert_eq!(installed.status(), StatusCode::OK);
    let release = body(installed).await["releaseId"].clone();
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::PUT,
            &format!("{}/catalog/lock", f.base),
            Some(json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]})),
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await
        .status(),
        StatusCode::OK
    );
    let player = &f.players[0];
    let seed = json!({"name":"Lantern Keeper","kind":"ally","quantity":1,"controller":player.character,
        "reference":{"entryId":KEEPER,"releaseId":release,"revision":1}});
    let first = apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"First night", "mode":"public","characters":[player.character],"creatures":[
                seed.clone(),{"name":"Porter","kind":"ally","quantity":1,
                              "reference":{"entryId":PORTER,"releaseId":release,"revision":1}},
            {"name":"Trail Guide","kind":"ally","quantity":1,
             "reference":{"entryId":"creature.waystation.trail-guide","releaseId":release,"revision":1}}
            ]
        }),
    )
    .await;
    let initial = snapshot(&f, &f.dm).await;
    let keeper = participant(&initial, "Lantern Keeper");
    let id = keeper["id"].clone();
    for denied in [
        talent(keeper, 1, 2, "ward-training", &["con"]),
        talent(
            participant(&initial, "Porter"),
            1,
            2,
            "ward-training",
            &["con"],
        ),
    ] {
        assert_eq!(
            send(
                &f,
                &f.dm,
                &command(&initial, "chooseSurvivorTalent", denied)
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );
    }
    apply(&f, &f.dm, "advanceSurvivor", advancement(keeper, 1, 1)).await;
    let second_level = snapshot(&f, &f.dm).await;
    let keeper = participant(&second_level, "Lantern Keeper");
    assert_eq!(keeper["survivorTalents"]["openLevels"], json!([2]));
    let player_view = snapshot(&f, player).await;
    assert!(
        participant(&player_view, "Lantern Keeper")
            .get("survivorTalents")
            .is_none()
    );
    assert_eq!(
        send(
            &f,
            player,
            &command(
                &player_view,
                "chooseSurvivorTalent",
                talent(keeper, 2, 2, "ward-training", &["con"])
            )
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let mut stale = talent(keeper, 2, 2, "ward-training", &["con"]);
    stale["reference"]["revision"] = json!(2);
    for denied in [
        stale,
        talent(keeper, 1, 2, "ward-training", &["con"]),
        talent(keeper, 2, 3, "ward-training", &["con"]),
    ] {
        assert_eq!(
            send(
                &f,
                &f.dm,
                &command(&second_level, "chooseSurvivorTalent", denied)
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );
    }
    let record = command(
        &second_level,
        "chooseSurvivorTalent",
        talent(keeper, 2, 2, "ward-training", &["con"]),
    );
    let choice = send(&f, &f.dm, &record).await;
    assert_eq!(choice.status(), StatusCode::OK, "{}", body(choice).await);
    assert_eq!(send(&f, &f.dm, &record).await.status(), StatusCode::OK);
    let chosen = snapshot(&f, &f.dm).await;
    let keeper = participant(&chosen, "Lantern Keeper");
    assert_eq!(
        keeper["statBlock"]["saves"],
        json!([{"ability":"int","bonus":3},{"ability":"con","bonus":1}])
    );
    assert_eq!(keeper["survivorTalents"]["openLevels"], json!([]));
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(
                &chosen,
                "chooseSurvivorTalent",
                talent(
                    keeper,
                    2,
                    2,
                    "field-practice",
                    &["arcana", "sleight-of-hand"]
                )
            )
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    apply(&f, &f.dm, "advanceSurvivor", advancement(keeper, 2, 2)).await;
    let next = snapshot(&f, &f.dm).await;
    let keeper = participant(&next, "Lantern Keeper");
    let repeated = talent(keeper, 3, 3, "ward-training", &["wis"]);
    assert_eq!(
        send(&f, &f.dm, &command(&next, "chooseSurvivorTalent", repeated))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    for skills in [["insight", "insight"], ["insight", "not-a-skill"]] {
        let invalid = talent(keeper, 3, 3, "field-practice", &skills);
        assert_eq!(
            send(&f, &f.dm, &command(&next, "chooseSurvivorTalent", invalid))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let unchanged = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&unchanged, "Lantern Keeper")["statBlock"]["skills"],
        json!([{"name":"arcana","bonus":2}])
    );
    apply(
        &f,
        &f.dm,
        "chooseSurvivorTalent",
        talent(
            keeper,
            3,
            3,
            "field-practice",
            &["arcana", "sleight-of-hand"],
        ),
    )
    .await;
    let choose_trail = snapshot(&f, &f.dm).await;
    let guide = participant(&choose_trail, "Trail Guide");
    apply(&f, &f.dm, "advanceSurvivor", advancement(guide, 1, 2)).await;
    let trail_level_two = snapshot(&f, &f.dm).await;
    let guide = participant(&trail_level_two, "Trail Guide");
    assert_eq!(
        guide["survivorTalents"]["options"],
        json!([
            {"id":"field-practice","label":"Trail Reserves","kind":"savingThrow","count":2}
        ])
    );
    for denied in [
        talent(guide, 2, 2, "ward-training", &["con"]),
        talent(guide, 2, 2, "field-practice", &["con"]),
        talent(guide, 2, 2, "field-practice", &["con", "arcana"]),
    ] {
        assert_eq!(
            send(
                &f,
                &f.dm,
                &command(&trail_level_two, "chooseSurvivorTalent", denied)
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    apply(
        &f,
        &f.dm,
        "chooseSurvivorTalent",
        talent(guide, 2, 2, "field-practice", &["con", "wis"]),
    )
    .await;
    let completed = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&completed, "Trail Guide")["statBlock"]["saves"],
        json!([
            {"ability":"con","bonus":2},{"ability":"wis","bonus":4}
        ])
    );
    assert_eq!(
        participant(&completed, "Trail Guide")["survivorTalents"]["options"],
        json!([])
    );
    let final_keeper = participant(&completed, "Lantern Keeper");
    assert_eq!(
        final_keeper["statBlock"]["skills"],
        json!([{"name":"arcana","bonus":2},{"name":"sleight of hand","bonus":3}])
    );
    apply(&f, &f.dm, "conclude", json!({})).await;
    let mut new_seed = seed;
    new_seed["name"] = json!("Another Keeper");
    new_seed["controller"] = Value::Null;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Second night","creatures":[new_seed]}),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "returnCreature",
        json!({"sourceEncounterId":first["id"],"participantId":id}),
    )
    .await;
    let replayed = snapshot(&f, &f.dm).await;
    let returned = participant(&replayed, "Lantern Keeper");
    assert_eq!(returned["id"], id);
    assert_eq!(returned["survivorTalents"], final_keeper["survivorTalents"]);
    assert_eq!(
        returned["statBlock"]["saves"],
        final_keeper["statBlock"]["saves"]
    );
    assert_eq!(
        returned["statBlock"]["skills"],
        final_keeper["statBlock"]["skills"]
    );
    let separate = participant(&replayed, "Another Keeper");
    assert_ne!(separate["id"], id);
    assert_eq!(
        separate["survivorTalents"],
        json!({"choices":[],"openLevels":[],"options":[
            {"id":"field-practice","label":"Field Practice","kind":"skill","count":2},
            {"id":"ward-training","label":"Ward Training","kind":"savingThrow","count":1}
        ]})
    );
    assert_eq!(
        separate["statBlock"]["saves"],
        json!([{"ability":"int","bonus":3}])
    );
}
