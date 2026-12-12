use super::{
    environmental_suppression::{entry, field, get, install_entries},
    magic_suppression::{effect_command, fight_command},
    *,
};

async fn combat_input(table: &Table, kind: &str, payload: Value) -> Value {
    let view = get(table, &table.dm, "/combat").await;
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":table.session,"expectedRevision":view["active"]["revision"],
        "encounterId":view["active"]["id"],"kind":kind,"payload":payload})
}

async fn send(table: &Table, input: &Value) -> (StatusCode, Value) {
    table
        .request(&table.dm, Method::POST, "/combat/commands", Some(input))
        .await
}

async fn creature(table: &Table, name: &str) -> Value {
    get(table, &table.dm, "/combat").await["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()
        .clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn qualified_cones_use_their_own_boundaries_and_keep_effect_lifetimes_independent(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.other, 20).await;
    let class = "spell.antimagic-fixture.classic";
    let modern = "spell.antimagic-fixture.modern";
    let bonus = "creature.antimagic-fixture.bonus-cone";
    let trait_cone = "creature.antimagic-fixture.sighted-cone";
    let block = |field, trigger, rays| {
        let mut block = json!({"type":"aberration","size":"large","armorClass":15,"hitPoints":30,"challenge":4,
            "traits":[{"name":"Cono a vista","description":"Tratto di prova."}],
            "bonusActions":[{"name":"Cono emesso","description":"Azione bonus di prova."}],
            "actions":[{"name":"Raggi multipli","description":"Azione di prova."}],
            "legendaryActions":[{"name":"Raggio leggendario","description":"Azione leggendaria di prova."}],
            "actionEconomy":{"version":1,"legendary":{"maximum":3,"actions":[{"id":"glare","index":0,"cost":1}]}},
            "magicSuppressionCone":{"version":1,"distanceFeet":150,"field":{"target":field},
                "trigger":{"kind":trigger,"index":0}}});
        if rays {
            block["magicSuppressionCone"]["ownRays"] =
                json!({"actionIndex":0,"maximumTargets":3,"legendaryIndex":0});
        }
        json!({"statBlock":block})
    };
    let release = install_entries(
        &db,
        &table,
        vec![
            entry(class, "spell", field("spellAndOtherMagic", false)),
            entry(modern, "spell", field("spell", true)),
            entry(bonus, "creature", block(modern, "bonusAction", true)),
            entry(trait_cone, "creature", block(class, "sightedTrait", false)),
        ],
    )
    .await;
    let selected = |id| json!({"releaseId":release,"entryId":id,"revision":1});
    let definition = fight_command(
        &table,
        "saveDefinition",
        json!({"title":"Coni sovrapposti","mode":"public","creatures":[
            {"name":"Emettitore","kind":"enemy","quantity":1,"reference":selected(bonus)},
            {"name":"Osservatore","kind":"enemy","quantity":1,"reference":selected(trait_cone)},
            {"name":"Bersaglio","kind":"enemy","quantity":1,"maxHp":24}]
        }),
    )
    .await;
    fight_command(&table,"startEncounter",json!({"definitionId":definition["id"],"definitionRevision":definition["revision"],"characters":[character]})).await;
    for (name, total) in [
        ("Emettitore", 20),
        ("Osservatore", 15),
        ("Bersaglio", 10),
        ("Personaggio sintetico", 7),
    ] {
        let row = creature(&table, name).await;
        fight_command(
            &table,
            "initiative",
            json!({"rowId":row["rowId"],"total":total}),
        )
        .await;
    }
    fight_command(&table, "startTurns", json!({})).await;
    let emitter = creature(&table, "Emettitore").await;
    let observer = creature(&table, "Osservatore").await;
    let target = creature(&table, "Bersaglio").await;
    let player_row = creature(&table, "Personaggio sintetico").await;
    let emitter_visit = &emitter["antimagicCone"]["visit"];
    let orient = |who: &Value, visit: &Value, eye: Option<bool>| {
        json!({"participantId":who["id"],"kind":"orient","visit":visit,
        "direction":"Verso il passaggio","eyeOpen":eye})
    };
    let early = combat_input(
        &table,
        "creatureAntimagic",
        orient(&observer, emitter_visit, Some(true)),
    )
    .await;
    assert_eq!(send(&table, &early).await.0, 409);
    let input = combat_input(
        &table,
        "creatureAntimagic",
        orient(&emitter, emitter_visit, None),
    )
    .await;
    let (status, receipt) = send(&table, &input).await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(send(&table, &input).await, (StatusCode::OK, receipt));
    let mut stale = input.clone();
    stale["commandId"] = json!(Uuid::new_v4());
    assert_eq!(send(&table, &stale).await.0, StatusCode::CONFLICT);

    let public = get(&table, &table.other, "/combat").await;
    assert!(public["active"].get("suppressionSources").is_none());
    assert!(!public.to_string().contains("antimagicCone"));
    assert!(!public.to_string().contains("Verso il passaggio"));
    let mut unauthorized = input.clone();
    unauthorized["commandId"] = json!(Uuid::new_v4());
    unauthorized["expectedMembershipEpoch"] = public["membershipEpoch"].clone();
    assert_eq!(
        table
            .request(
                &table.other,
                Method::POST,
                "/combat/commands",
                Some(&unauthorized)
            )
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let emitter = creature(&table, "Emettitore").await;
    let modern_zone = emitter["antimagicCone"]["current"]["id"].clone();
    let modern_spent: i64 = sqlx::query_scalar("SELECT COALESCE((p#>>'{ruleEconomy,used,bonusAction}')::bigint,0)
        FROM grimoria.combat_encounters c CROSS JOIN LATERAL jsonb_array_elements(c.state->'participants') p
        WHERE c.campaign_id=$1 AND p->>'id'=$2")
        .bind(table.campaign).bind(emitter["id"].as_str().unwrap()).fetch_one(&db).await.unwrap();
    assert_eq!(modern_spent, 1, "{emitter}");
    let source_contact = |zone: &Value, origin: &Value| {
        json!({"participantId":origin["id"],"sourceId":zone,
        "target":{"kind":"creature"},"enabled":true})
    };
    let invalid = combat_input(
        &table,
        "magicSuppression",
        source_contact(&modern_zone, &emitter),
    )
    .await;
    assert_eq!(send(&table, &invalid).await.0, 400);
    fight_command(
        &table,
        "magicSuppression",
        source_contact(&modern_zone, &target),
    )
    .await;
    let sheet = format!("/characters/{character}/effects");
    let position = |zone: &Value| json!({"kind":"setSuppression","sourceId":zone,"target":{"kind":"character"},"enabled":true});
    effect_command(&table, &sheet, position(&modern_zone)).await;
    assert_eq!(
        get(&table, &table.other, &sheet).await["magicActionBlocked"],
        true
    );
    let rays = |targets: Vec<Value>| json!({"participantId":emitter["id"],"kind":"attestRays","visit":emitter_visit,"targets":targets});
    let ray = combat_input(
        &table,
        "creatureAntimagic",
        rays(vec![target["id"].clone()]),
    )
    .await;
    assert_eq!(send(&table, &ray).await.0, 409);
    let ray = combat_input(
        &table,
        "creatureAntimagic",
        rays(vec![player_row["id"].clone()]),
    )
    .await;
    assert_eq!(send(&table, &ray).await.0, 409);
    fight_command(
        &table,
        "creatureAntimagic",
        rays(vec![observer["id"].clone()]),
    )
    .await;
    let ray = combat_input(
        &table,
        "creatureAntimagic",
        rays(vec![observer["id"].clone()]),
    )
    .await;
    assert_eq!(send(&table, &ray).await.0, 409);

    fight_command(&table, "nextTurn", json!({})).await;
    let observer = creature(&table, "Osservatore").await;
    fight_command(
        &table,
        "creatureAntimagic",
        orient(&observer, &observer["antimagicCone"]["visit"], Some(true)),
    )
    .await;
    let observer = creature(&table, "Osservatore").await;
    let classic_zone = observer["antimagicCone"]["current"]["id"].clone();
    let spent: bool = sqlx::query_scalar("SELECT COALESCE((p#>'{ruleEconomy,used}') != '{}'::jsonb,false)
        FROM grimoria.combat_encounters c CROSS JOIN LATERAL jsonb_array_elements(c.state->'participants') p
        WHERE c.campaign_id=$1 AND p->>'id'=$2")
        .bind(table.campaign).bind(observer["id"].as_str().unwrap()).fetch_one(&db).await.unwrap();
    assert!(!spent);
    fight_command(
        &table,
        "magicSuppression",
        source_contact(&classic_zone, &target),
    )
    .await;
    effect_command(&table, &sheet, position(&classic_zone)).await;
    let eye = |open| json!({"participantId":observer["id"],"kind":"setEye","zoneId":classic_zone,"eyeOpen":open});
    fight_command(&table, "creatureAntimagic", eye(false)).await;
    assert_eq!(
        creature(&table, "Bersaglio").await["antimagicZones"],
        json!([modern_zone])
    );
    fight_command(&table, "creatureAntimagic", eye(true)).await;
    assert_eq!(
        creature(&table, "Bersaglio").await["antimagicZones"],
        json!([modern_zone])
    );
    fight_command(
        &table,
        "magicSuppression",
        source_contact(&classic_zone, &target),
    )
    .await;
    fight_command(&table,"condition",json!({"participantId":observer["id"],"operation":"apply",
        "effect":{"name":"Accecamento","description":"","concentration":false,"condition":"blinded","modifiers":[]}})).await;
    assert_eq!(
        creature(&table, "Osservatore").await["antimagicCone"]["current"]["blinded"],
        true
    );
    assert_eq!(
        creature(&table, "Bersaglio").await["antimagicZones"],
        json!([modern_zone])
    );
    let blind = creature(&table, "Osservatore").await["effects"][0]["id"].clone();
    fight_command(
        &table,
        "endEffect",
        json!({"participantId":observer["id"],"effectId":blind}),
    )
    .await;
    fight_command(
        &table,
        "magicSuppression",
        source_contact(&classic_zone, &target),
    )
    .await;
    effect_command(&table, &sheet, position(&classic_zone)).await;

    fight_command(&table,"condition",json!({"participantId":target["id"],"operation":"apply",
        "effect":{"name":"Stasi di prova","description":"","concentration":false,"condition":"stunned","modifiers":[]}})).await;
    let effect = creature(&table, "Bersaglio").await["effects"][0]["id"].clone();
    fight_command(
        &table,
        "anchorEffect",
        json!({"participantId":target["id"],"effectId":effect,"anchor":"turnEnd",
        "anchorParticipantId":target["id"],"rounds":1}),
    )
    .await;
    for zone in [&modern_zone, &classic_zone] {
        fight_command(&table,"magicSuppression",json!({"participantId":target["id"],"sourceId":zone,"enabled":true,
            "target":{"kind":"effect","effectId":effect,"origin":"ordinaryMagic","intersection":"area"}})).await;
    }
    assert_eq!(
        creature(&table, "Bersaglio").await["effects"][0]["magicallySuppressed"],
        true
    );
    fight_command(
        &table,
        "openLegendaryWindow",
        json!({"participantId":observer["id"]}),
    )
    .await;
    let emitter = creature(&table, "Emettitore").await;
    let window = emitter["creatureActions"]["legendary"]["windowId"].clone();
    let glare = |target: &Value| json!({"participantId":emitter["id"],"operation":"useLegendary","windowId":window,"actionId":"glare","rayTarget":target["id"]});
    let blocked = combat_input(&table, "creatureAction", glare(&target)).await;
    assert_eq!(send(&table, &blocked).await.0, 409);
    assert_eq!(
        creature(&table, "Emettitore").await["creatureActions"]["legendary"]["remaining"],
        3
    );
    fight_command(&table, "creatureAction", glare(&observer)).await;
    assert_eq!(
        creature(&table, "Emettitore").await["creatureActions"]["legendary"]["remaining"],
        2
    );
    fight_command(&table, "closeLegendaryWindow", json!({"windowId":window})).await;
    for _ in 0..3 {
        fight_command(&table, "nextTurn", json!({})).await;
    }
    let target = creature(&table, "Bersaglio").await;
    assert_eq!(target["effects"], json!([]));
    assert_eq!(target["antimagicZones"], json!([classic_zone]));
    let view = get(&table, &table.other, &sheet).await;
    assert_eq!(view["magicBlocked"], true);
    assert_eq!(view["magicActionBlocked"], false);
    assert!(view.get("suppressionSources").is_none());
    fight_command(&table, "nextTurn", json!({})).await;
    assert_eq!(
        get(&table, &table.other, &sheet).await["magicBlocked"],
        true
    );
    let observer = creature(&table, "Osservatore").await;
    assert_eq!(observer["antimagicCone"]["canOrient"], true);
    assert_eq!(observer["antimagicCone"]["current"]["id"], classic_zone);
    fight_command(
        &table,
        "creatureAntimagic",
        orient(&observer, &observer["antimagicCone"]["visit"], Some(true)),
    )
    .await;
    assert_eq!(
        creature(&table, "Bersaglio").await["antimagicZones"],
        json!([classic_zone])
    );
    assert_eq!(
        get(&table, &table.other, &sheet).await["magicBlocked"],
        true
    );

    for _ in 0..4 {
        fight_command(&table, "nextTurn", json!({})).await;
    }
    let observer = creature(&table, "Osservatore").await;
    let mut changed = orient(&observer, &observer["antimagicCone"]["visit"], Some(true));
    changed["direction"] = json!("Verso il fondo della sala");
    fight_command(&table, "creatureAntimagic", changed).await;
    assert_eq!(
        get(&table, &table.other, &sheet).await["magicBlocked"],
        false
    );
    assert_eq!(
        creature(&table, "Osservatore").await["antimagicCone"]["current"]["id"],
        classic_zone
    );
    effect_command(&table, &sheet, position(&classic_zone)).await;
    fight_command(&table, "conclude", json!({})).await;
    assert_eq!(
        get(&table, &table.other, &sheet).await["magicBlocked"],
        false
    );
}
