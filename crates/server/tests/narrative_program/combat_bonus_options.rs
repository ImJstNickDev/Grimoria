use super::combat::{apply, command, send, snapshot};
use super::*;

const FEATURE: &str = "feature.glasstrail.quick-steps";

fn participant(view: &Value, character: Uuid) -> &Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(character))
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

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bonus_dash_uses_an_acquired_pinning_without_disclosing_the_source(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let pack = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/bonus-action-options.json"
    ))
    .unwrap();
    let installed = call(
        &f.app,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::OK);
    let release: Uuid = serde_json::from_value(body(installed).await["releaseId"].clone()).unwrap();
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

    // Keep the durable catalog pin the same in all cases. These reports represent
    // an acquired grant, a stale acquisition and a reference consulted without a grant.
    for (player, acquired_revision) in f.players.iter().zip([Some(1), Some(2), None]) {
        let character = player.character.unwrap();
        let grants = acquired_revision.map(|rev| {
            json!({"benefit":{"kind":"entry","entry":{
                "packId":"demo.bonus-options","packVersion":"1.0.0","entryId":FEATURE,"revision":rev
            }}})
        });
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
            VALUES($1,$2,$3,'transcription','{}',$4,$5)")
            .bind(character).bind(f.campaign).bind(player.id)
            .bind(json!({"level":1,"hitPoints":{"current":10,"maximum":10}}))
            .bind(json!({"grants":grants.into_iter().collect::<Vec<_>>(),"stats":{"values":{
                "movement.walk":{"base":30,"value":30,"unit":"feet","contributions":[]}
            }}}))
            .execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES($1,$2,$3,$4,'builder',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(f.campaign).bind(player.id).bind(character).bind(release).bind(FEATURE)
            .execute(&db).await.unwrap();
    }

    let characters: Vec<_> = f
        .players
        .iter()
        .map(|player| player.character.unwrap())
        .collect();
    apply(
        &f,
        dm,
        "startEncounter",
        json!({"title":"Privilegi di Scatto","mode":"public","characters":characters}),
    )
    .await;
    let initial = snapshot(&f, dm).await;
    for (index, character) in characters.iter().enumerate() {
        apply(
            &f,
            dm,
            "initiative",
            json!({"rowId":participant(&initial, *character)["rowId"],"total":20-index}),
        )
        .await;
    }
    apply(&f, dm, "startTurns", json!({})).await;

    let tabletop = snapshot(&f, dm).await;
    assert_eq!(
        pool(participant(&tabletop, characters[0]), "bonusAction")["options"],
        json!(["Scatto · Quick Steps"])
    );

    for (index, (player, character)) in f.players.iter().zip(characters).enumerate() {
        let expected = index == 0;
        let view = snapshot(&f, player).await;
        let owner = participant(&view, character);
        let bonus = pool(owner, "bonusAction");
        assert_eq!(bonus["canDash"], expected);
        assert_eq!(owner["turnActive"], true);
        assert_eq!(
            bonus.get("options"),
            expected
                .then(|| json!(["Scatto · Privilegio riservato"]))
                .as_ref()
        );
        assert!(!view.to_string().contains(FEATURE));
        let mut spend = command(
            &view,
            "economy",
            json!({"participantId":owner["id"],"poolId":"bonusAction",
            "operation":"spend","amount":1,"choice":"dash"}),
        );
        spend["expectedRevision"] = owner["economy"]["revision"].clone();
        let response = send(&f, player, &spend).await;
        assert_eq!(
            response.status(),
            if expected {
                StatusCode::OK
            } else {
                StatusCode::CONFLICT
            },
            "{}",
            body(response).await
        );
        let next = snapshot(&f, player).await;
        let owner = participant(&next, character);
        assert_eq!(pool(owner, "bonusAction")["used"], u32::from(expected));
        assert_eq!(
            pool(owner, "movement")["maximum"],
            if expected { 60 } else { 30 }
        );
        if index < 2 {
            apply(&f, dm, "nextTurn", json!({})).await;
        }
    }
}
