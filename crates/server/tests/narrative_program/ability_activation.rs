use super::{
    combat::{apply, snapshot},
    *,
};

const ABILITY: &str = "feature.testatelier.resonance";
const RESOURCE: &str = "resource.testatelier.spark";

fn reference(entry_id: &str) -> Value {
    json!({"entryId":entry_id,"packId":"demo.atelier","packVersion":"1.0.0","revision":1})
}

async fn request(
    f: &Fixture,
    actor: &Member,
    method: Method,
    path: &str,
    data: Option<Value>,
) -> (StatusCode, Value) {
    let response = call(&f.app, actor, method, path, data).await;
    (response.status(), body(response).await)
}

fn runtime_command(view: &Value, operation: Value) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn imported_ability_shares_turn_resource_effect_and_rest_authority(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let player = &f.players[0];
    let character = player.character.unwrap();
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap();
    let entries = pack["entries"].as_array_mut().unwrap();
    entries
        .iter_mut()
        .find(|row| row["id"] == RESOURCE)
        .unwrap()["data"] =
        json!({"maximumByProficiency":true,"recovery":"long-rest","restRecovery":"full"});
    let (status, installed) = request(
        &f,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    let lock = format!("{}/catalog/lock", f.base);
    let (status, locked) = request(
        &f,
        dm,
        Method::PUT,
        &lock,
        Some(json!({
            "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    let sessions = format!("{}/sessions", f.base);
    assert_eq!(
        request(&f, dm, Method::POST, &sessions, Some(json!({})))
            .await
            .0,
        StatusCode::OK
    );

    // The test runner supplies the persisted Builder acquisition and its pool.
    // The downloaded pack supplies the exact rule and catalog dependency.
    let pool_id = Uuid::new_v4();
    let state = json!({
        "level":3,
        "abilityScores":{"strength":10,"dexterity":12,"constitution":12,"intelligence":18,"wisdom":10,"charisma":10},
        "hitPoints":{"current":18,"maximum":18,"temporary":0},
        "resources":[{"id":pool_id,"key":RESOURCE,"reference":reference(RESOURCE),"kind":"custom","current":2,"maximum":2}]
    });
    let report = json!({
        "grants":[{"level":1,"source":reference(ABILITY),"benefit":{"kind":"entry","entry":reference(ABILITY)}}],
        "stats":{
            "values":{"armor.class":{"value":11,"base":11,"contributions":[]}},
            "resources":[{"key":RESOURCE,"entry":reference(RESOURCE),"maximum":2,"sources":[reference(ABILITY)]}]
        }
    });
    sqlx::query(
        "INSERT INTO grimoria.character_sheets
        (character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
        VALUES ($1,$2,$3,'transcription',1,'{}',$4,$5)",
    )
    .bind(character)
    .bind(f.campaign)
    .bind(player.id)
    .bind(state)
    .bind(report)
    .execute(&db)
    .await
    .unwrap();
    for entry in [ABILITY, RESOURCE] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES ($1,$2,$3,$4,'builder',$5,$6,1)",
        )
        .bind(Uuid::new_v4())
        .bind(f.campaign)
        .bind(player.id)
        .bind(character)
        .bind(release)
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
    }

    let runtime = format!("{}/characters/{character}/runtime", f.base);
    let effects = format!("{}/characters/{character}/effects", f.base);
    let (status, view) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["activations"][0]["contributions"][0]["value"], 4);
    assert_eq!(
        view["activations"][0]["cost"]["resourceId"],
        pool_id.to_string()
    );
    assert_eq!(view["activations"][0]["confirmBonusAction"], true);
    let outside = runtime_command(
        &view,
        json!({
            "kind":"activateAbility","reference":reference(ABILITY),"expectedTurn":null,"confirmRequirements":true
        }),
    );
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(outside))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request(&f, &f.players[1], Method::GET, &runtime, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    apply(
        &f,
        dm,
        "startEncounter",
        json!({"title":"Atelier","characters":[character]}),
    )
    .await;
    let enc = snapshot(&f, dm).await;
    apply(
        &f,
        dm,
        "initiative",
        json!({"rowId":enc["active"]["rows"][0]["id"],"total":18}),
    )
    .await;
    apply(&f, dm, "startTurns", json!({})).await;
    let (_, view) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(view["activations"][0]["canActivate"], true, "{view}");
    let command = runtime_command(
        &view,
        json!({
            "kind":"activateAbility","reference":reference(ABILITY),
            "expectedTurn":view["activations"][0]["expectedTurn"],"confirmRequirements":true
        }),
    );
    let (status, first) = request(&f, player, Method::POST, &runtime, Some(command.clone())).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(command)).await,
        (status, first)
    );
    let (_, after) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(after["resources"][0]["current"], 1);
    assert_eq!(after["activations"][0]["active"], true);
    let (_, active) = request(&f, player, Method::GET, &effects, None).await;
    assert_eq!(active["effects"][0]["duration"]["roundsRemaining"], 3);
    let encounter = snapshot(&f, dm).await;
    let player_projection = &encounter["active"]["participants"][0];
    assert_eq!(player_projection["armorClass"], 15);
    let bonus = player_projection["economy"]["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pool| pool["id"] == "bonusAction")
        .unwrap();
    assert_eq!(bonus["used"], 1);

    apply(&f, dm, "nextTurn", json!({})).await;
    let (_, counted) = request(&f, player, Method::GET, &effects, None).await;
    assert_eq!(counted["effects"][0]["duration"]["roundsRemaining"], 2);
    apply(&f, dm, "conclude", json!({})).await;
    let (_, suspended) = request(&f, player, Method::GET, &effects, None).await;
    assert_eq!(suspended["effects"][0]["duration"]["status"], "suspended");
    let (_, view) = request(&f, player, Method::GET, &runtime, None).await;
    let undeclared = runtime_command(
        &view,
        json!({
            "kind":"endAbility","reference":reference(ABILITY),"event":"twoHandedWeaponAttack"
        }),
    );
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(undeclared))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let end = runtime_command(
        &view,
        json!({"kind":"endAbility","reference":reference(ABILITY)}),
    );
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(end))
            .await
            .0,
        StatusCode::OK
    );
    let (_, ended) = request(&f, player, Method::GET, &effects, None).await;
    assert_eq!(ended["effects"], json!([]));

    let rest = format!("{}/rests", f.base);
    let (_, initial) = request(&f, dm, Method::GET, &rest, None).await;
    let (_, player_after) = request(&f, player, Method::GET, &runtime, None).await;
    let (status, result) = request(&f, dm, Method::POST, &rest, Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"kind":"long","requirementsConfirmed":true,
        "expectedMembershipEpoch":initial["membershipEpoch"],"expectedSessionId":player_after["sessionId"],
        "participants":[{"characterId":character,"expectedRevision":player_after["revision"]}]
    }))).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let (_, recovered) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(recovered["resources"][0]["current"], 2);

    let attested = runtime_command(
        &recovered,
        json!({
            "kind":"activateAbility","reference":reference(ABILITY),"expectedTurn":null,
            "confirmRequirements":true,"confirmBonusAction":true
        }),
    );
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(attested))
            .await
            .0,
        StatusCode::OK
    );
    let inventory = format!("{}/characters/{character}/inventory", f.base);
    let (_, bag) = request(&f, dm, Method::GET, &inventory, None).await;
    let assign = runtime_command(
        &bag,
        json!({
        "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
        "item":{"name":"Oggetto trascritto","mechanics":{"kind":"shield","data":{"armorBonus":1}},
        "secrets":[{"field":"mechanics","label":"Classificazione privata dello scudo"}]}}
        }),
    );
    let (status, received) = request(&f, dm, Method::POST, &inventory, Some(assign)).await;
    assert_eq!(status, StatusCode::OK, "{received}");
    let (_, carrying) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(carrying["activations"][0]["active"], true);
    let (_, bag) = request(&f, dm, Method::GET, &inventory, None).await;
    let equip = runtime_command(
        &bag,
        json!({
            "kind":"equip","itemId":received["itemId"],"equipped":true
        }),
    );
    let (status, equipped) = request(&f, dm, Method::POST, &inventory, Some(equip)).await;
    assert_eq!(status, StatusCode::OK, "{equipped}");
    let (_, stopped) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(stopped["activations"][0]["active"], false);
    assert_eq!(stopped["activations"][0]["blockedReason"], "requirements");
    let projected = stopped["activations"].to_string();
    assert!(!projected.contains("Classificazione privata"));
    assert!(!projected.contains("grimoria:equipment/shield"));
    let blocked = runtime_command(
        &stopped,
        json!({
            "kind":"activateAbility","reference":reference(ABILITY),"expectedTurn":null,
            "confirmRequirements":true,"confirmBonusAction":true
        }),
    );
    assert_eq!(
        request(&f, player, Method::POST, &runtime, Some(blocked))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (_, unchanged) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(unchanged["resources"][0]["current"], 1);

    // A runtime at an older interpreter version must report an incompatible
    // acquired rule while leaving stored balances and effects intact.
    sqlx::query(
        "UPDATE grimoria.catalog_entries
        SET entry=jsonb_set(entry,'{data,rules,version}','2') WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(ABILITY)
    .execute(&db)
    .await
    .unwrap();
    let (status, invalid) = request(&f, player, Method::GET, &runtime, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{invalid}");
}
