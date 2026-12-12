use super::combat::{apply, command, send, snapshot};
use super::*;

const GUARD: &str = "creature.sidekick-test.guard";
const WOLF: &str = "creature.sidekick-test.wolf";
const CAPTAIN: &str = "creature.sidekick-test.captain";
const CLASS: &str = "class.tasha.expert-sidekick";
const LANGUAGE: &str = "language.sidekick-test.common";

fn member<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()
}

fn pool<'a>(participant: &'a Value, pool: &str) -> &'a Value {
    participant["economy"]["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == pool)
        .unwrap()
}

async fn decline(f: &Fixture, actor: &Member, kind: &str, data: Value, status: StatusCode) {
    let input = command(&snapshot(f, actor).await, kind, data);
    let response = send(f, actor, &input).await;
    assert_eq!(
        response.status(),
        status,
        "{kind}: {}",
        body(response).await
    );
}

async fn start_turn(f: &Fixture, first: &str) {
    let view = snapshot(f, &f.dm).await;
    let first = &member(&view, first)["rowId"];
    for (index, row) in view["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let total = if &row["id"] == first { 40 } else { 20 - index };
        apply(
            f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(f, &f.dm, "startTurns", json!({})).await;
}

fn bonus_dash(view: &Value, creature: &Value) -> Value {
    let mut request = command(
        view,
        "economy",
        json!({"participantId":creature["id"],"poolId":"bonusAction",
        "operation":"spend","choice":"dash","amount":1}),
    );
    request["expectedRevision"] = creature["economy"]["revision"].clone();
    request
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn expert_sidekick_keeps_its_progression_and_health_across_encounters(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let controller = &f.players[0];
    let observer = &f.players[1];
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/expert-sidekick.json"
    ))
    .unwrap();
    let base = pack["entries"][0].clone();
    let mut wolf = base.clone();
    wolf["id"] = json!(WOLF);
    wolf["data"]["statBlock"]["languages"] = json!([]);
    let mut captain = base;
    captain["id"] = json!(CAPTAIN);
    captain["data"]["statBlock"]["challenge"] = json!(2);
    pack["entries"]
        .as_array_mut()
        .unwrap()
        .extend([wolf, captain]);
    let installed = call(
        &f.app,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    let status = installed.status();
    let installed = body(installed).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release = &installed["releaseId"];
    for (method, path, input) in [
        (
            Method::PUT,
            format!("{}/catalog/lock", f.base),
            json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]}),
        ),
        (Method::POST, format!("{}/sessions", f.base), json!({})),
    ] {
        let response = call(&f.app, dm, method, &path, Some(input)).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            body(response).await
        );
    }
    let reference = |entry| json!({"releaseId":release,"entryId":entry,"revision":1});
    let seed = |name, entry| {
        json!({"name":name,"kind":"ally","quantity":1,
        "controller":controller.character,"reference":reference(entry)})
    };
    let characters = [controller.character, observer.character];
    apply(&f, dm, "startEncounter", json!({"title":"Primo incontro","mode":"public","characters":characters,
        "creatures":[seed("Guardia",GUARD),seed("Altra guardia",GUARD),seed("Lupo",WOLF),seed("Capitano",CAPTAIN)]})).await;
    let open = snapshot(&f, dm).await;
    let previous = open["active"]["id"].clone();
    let guard = member(&open, "Guardia")["id"].clone();
    let adopt = |id: &Value| {
        json!({"participantId":id,"classSource":reference(CLASS),"groupLevel":1,
        "spokenLanguage":LANGUAGE,"confirmSpeech":true,"confirmFriendship":true})
    };
    decline(
        &f,
        controller,
        "adoptSidekick",
        adopt(&guard),
        StatusCode::FORBIDDEN,
    )
    .await;
    decline(
        &f,
        dm,
        "adoptSidekick",
        adopt(&member(&open, "Lupo")["id"]),
        StatusCode::CONFLICT,
    )
    .await;
    decline(
        &f,
        dm,
        "adoptSidekick",
        adopt(&member(&open, "Capitano")["id"]),
        StatusCode::CONFLICT,
    )
    .await;
    let mut greater_group = adopt(&guard);
    greater_group["groupLevel"] = json!(2);
    decline(
        &f,
        dm,
        "adoptSidekick",
        greater_group,
        StatusCode::BAD_REQUEST,
    )
    .await;
    apply(&f, dm, "adoptSidekick", adopt(&guard)).await;
    let initial = snapshot(&f, dm).await;
    let at_one = member(&initial, "Guardia");
    assert_eq!(at_one["sidekick"]["level"], 1);
    assert_eq!(at_one["sidekick"]["hitDice"], json!({"count":2,"sides":8}));
    assert_eq!(at_one["sidekick"]["features"].as_array().unwrap().len(), 1);
    assert_eq!(at_one["maxHp"], 11);
    assert!(member(&initial, "Altra guardia").get("sidekick").is_none());
    decline(
        &f,
        dm,
        "setCreatureProgression",
        json!({"participantId":guard,
        "progression":{"source":reference(CLASS),"level":2}}),
        StatusCode::CONFLICT,
    )
    .await;

    start_turn(&f, "Guardia").await;
    let owned = snapshot(&f, controller).await;
    let creature = member(&owned, "Guardia");
    assert_eq!(pool(creature, "bonusAction")["canDash"], false);
    assert_eq!(
        send(&f, controller, &bonus_dash(&owned, creature))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    apply(&f, dm, "conclude", json!({})).await;

    apply(
        &f,
        dm,
        "startEncounter",
        json!({"title":"Secondo incontro","mode":"public","characters":characters}),
    )
    .await;
    let restore = json!({"sourceEncounterId":previous,"participantId":guard,"controller":controller.character});
    apply(&f, dm, "returnCreature", restore.clone()).await;
    decline(&f, dm, "returnCreature", restore, StatusCode::CONFLICT).await;
    assert_eq!(member(&snapshot(&f, dm).await, "Guardia")["id"], guard);
    let advance =
        |face| json!({"participantId":guard,"expectedLevel":1,"groupLevel":2,"hitDieRoll":face});
    decline(
        &f,
        dm,
        "advanceSidekick",
        advance(9),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let request = command(&snapshot(&f, dm).await, "advanceSidekick", advance(3));
    let applied = send(&f, dm, &request).await;
    let status = applied.status();
    let receipt = body(applied).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(body(send(&f, dm, &request).await).await, receipt);
    let advanced = snapshot(&f, dm).await;
    let final_guard = member(&advanced, "Guardia");
    assert_eq!(final_guard["maxHp"], 15);
    assert_eq!(final_guard["hp"], 11);
    assert_eq!(final_guard["sidekick"]["level"], 2);
    assert_eq!(
        final_guard["sidekick"]["hitDice"],
        json!({"count":3,"sides":8})
    );
    assert_eq!(final_guard["statBlock"]["hitDice"]["count"], 2);
    assert_eq!(
        final_guard["sidekick"]["features"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    decline(&f, dm, "advanceSidekick", advance(3), StatusCode::CONFLICT).await;

    start_turn(&f, "Guardia").await;
    let owner = snapshot(&f, controller).await;
    let creature = member(&owner, "Guardia");
    assert!(creature.get("sidekick").is_none());
    assert_eq!(pool(creature, "bonusAction")["canDash"], true);
    let action = send(&f, controller, &bonus_dash(&owner, creature)).await;
    assert_eq!(action.status(), StatusCode::OK, "{}", body(action).await);
    let used = snapshot(&f, controller).await;
    assert_eq!(pool(member(&used, "Guardia"), "movement")["maximum"], 60);
    let public = snapshot(&f, observer).await;
    assert!(
        !public
            .to_string()
            .contains("feature.sidekick-test.quick-steps")
    );
    assert!(!public.to_string().contains("classSource"));
}
