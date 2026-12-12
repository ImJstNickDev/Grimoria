use super::qualified::{Catalog, reference};
use super::*;

async fn request(
    table: &Table,
    actor: &Actor,
    method: Method,
    path: &str,
    body: Option<&Value>,
    expected: u16,
) -> Value {
    let (status, reply) = table.request(actor, method, path, body).await;
    assert_eq!(status, expected, "{path}: {reply}");
    reply
}

async fn exercise(
    db: PgPool,
    edition: &str,
    success: &str,
    component_profile: bool,
    succeeded: u32,
) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 15).await;
    let recipient = table.character(&db, &table.other, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    sqlx::query("UPDATE grimoria.catalog_sources SET edition=$2 WHERE release_id=$1")
        .bind(catalog.release)
        .bind(edition)
        .execute(&db)
        .await
        .unwrap();
    let class = "class.phb-2024.fixture-save-caster";
    let spell = "spell.phb-2024.fixture-save";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    catalog
        .entry(
            &db,
            class,
            "class",
            1,
            json!({"spellcasting":{"ability":"wis",
        "castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),
            true,
        )
        .await;
    let mut definition = json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":30},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "save":{"ability":"dex","success":success}});
    if component_profile {
        definition["castDamageProfile"] = json!({"version":1,"components":[
            {"types":["fire"],"steps":[{"at":1,"count":1,"sides":6}]},
            {"types":["fire"],"steps":[{"at":1,"count":1,"sides":6}]}
        ]});
    } else {
        definition["castFormula"] = json!({"version":1,"kind":"damage","scale":"castLevel",
            "addCastingModifier":false,"steps":[{"at":1,"count":2,"sides":6}]});
        definition["damage"] = json!([{"dice":{"count":2,"sides":6},
            "type":{"target":format!("damage-type.phb-{edition}.damagetype-fire")}}]);
    }
    catalog
        .entry(&db, spell, "spell", 1, definition, true)
        .await;
    for id in [class, spell] {
        catalog.pin(&db, &table, caster, id, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.character_hp_rules(campaign_id,character_id,configuration)
        SELECT $1,id,CASE WHEN id=$4 THEN jsonb_set($3,'{mode}',to_jsonb('manual'::text)) ELSE $3 END
        FROM grimoria.characters WHERE id=ANY($2)",
    )
    .bind(table.campaign)
    .bind(vec![caster, recipient])
    .bind(json!({
        "mode":"assisted","defenses":[{"type":"fire","kind":"resistance","applicability":"always"}]
    }))
    .bind(caster)
    .execute(&db)
    .await
    .unwrap();

    let magic = format!("/characters/{caster}/magic");
    let commands = format!("{magic}/commands");
    let options = request(
        &table,
        &table.player,
        Method::POST,
        &format!("{magic}/options"),
        Some(&json!({"spell":spell_ref})),
        200,
    )
    .await;
    let selection = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":1,"resourceId":slot,
        "targets":[{"kind":"area","text":"Destinatari attestati"}],"attestations":{"voice":true}});
    let preview = request(
        &table,
        &table.player,
        Method::POST,
        &format!("{magic}/preview"),
        Some(&json!({"selection":selection})),
        200,
    )
    .await;
    assert_eq!(
        preview["option"]["savingThrow"],
        json!({"ability":"dex","success":success})
    );
    let spell_command = |revision: &Value, operation: Value| {
        json!({"protocolVersion":1,
        "commandId":Uuid::new_v4(),"expectedRevision":revision,"expectedSessionId":table.session,
        "expectedMembershipEpoch":options["membershipEpoch"],"operation":operation})
    };
    let prepared = request(
        &table,
        &table.player,
        Method::POST,
        &commands,
        Some(&spell_command(
            &preview["revision"],
            json!({"kind":"prepare","selection":selection,"expectedTurn":preview["expectedTurn"],
            "expectedConcentrationId":preview["concentrationId"]}),
        )),
        200,
    )
    .await;
    let confirmation = spell_command(
        &preview["revision"],
        json!({"kind":"confirm",
        "intentId":prepared["intentId"],"intentRevision":prepared["intentRevision"]}),
    );
    let cast = request(
        &table,
        &table.player,
        Method::POST,
        &commands,
        Some(&confirmation),
        200,
    )
    .await;
    assert_eq!(
        request(
            &table,
            &table.player,
            Method::POST,
            &commands,
            Some(&confirmation),
            200
        )
        .await,
        cast
    );
    let physical = request(&table, &table.player, Method::POST, &commands, Some(&spell_command(&cast["revision"],
        json!({"kind":"report","intentId":cast["intentId"],"intentRevision":cast["intentRevision"],
            "total":20,"resultKind":"saveTotal","finalResult":false}))), 200).await;
    let mut report = json!({"kind":"report","intentId":cast["intentId"],"intentRevision":physical["intentRevision"],
        "total":11,"resultKind":"damage","finalResult":true});
    if component_profile {
        report["damageComponents"] = json!([
            {"type":"fire","total":5,"dice":[{"sides":6,"value":5}]},
            {"type":"fire","total":6,"dice":[{"sides":6,"value":6}]}
        ]);
    } else {
        report["dice"] = json!([{"sides":6,"value":5},{"sides":6,"value":6}]);
    }
    request(
        &table,
        &table.player,
        Method::POST,
        &commands,
        Some(&spell_command(&physical["revision"], report)),
        200,
    )
    .await;
    let slot_balance: i32 = sqlx::query_scalar(
        "SELECT (state#>>'{resources,0,current}')::integer
        FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(caster)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(slot_balance, 0);

    let id = cast["intentId"].as_str().unwrap();
    let health = format!("/magic/{id}/health");
    request(&table, &table.other, Method::GET, &health, None, 403).await;
    let view = request(&table, &table.dm, Method::GET, &health, None, 200).await;
    let result = &view["results"][0];
    assert_eq!(result["resultIndex"], 1);
    assert_eq!(result["reportedTotal"], 11);
    assert_eq!(
        result["saveDamage"],
        json!({"ability":"dex","success":success,"edition":edition,
        "type":"fire","failed":11,"succeeded":succeeded})
    );
    let target = |id: Uuid| {
        result["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(id))
            .unwrap()
    };
    let hp = format!("/characters/{recipient}/hp");
    assert_eq!(target(caster)["manualDamage"], true);
    assert_eq!(target(recipient)["manualDamage"], false);
    let prior = request(&table, &table.dm, Method::GET, &hp, None, 200).await;
    assert_eq!(
        prior["hitPoints"],
        json!({"current":15,"maximum":24,"temporary":2})
    );
    assert!(target(recipient)["settled"].is_null());
    let command = |target: &Value, basis: &str, amount: u32| {
        json!({"protocolVersion":1,
        "commandId":Uuid::new_v4(),"expectedRevision":target["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":view["membershipEpoch"],"castResult":{"castId":id,"resultIndex":1,
            "reportedTotal":11,"castRevision":view["castRevision"],"saveOutcome":"succeeded"},
        "operation":{"kind":"damage","basis":basis,"parts":[{"type":"fire","amount":amount}],
            "confirmAssisted":true,"provenance":{"attackSource":"notAttack","magical":true}}})
    };
    let original = command(target(recipient), "original", succeeded);
    let mut old = original.clone();
    old["castResult"]["castRevision"] = json!(1);
    request(&table, &table.dm, Method::POST, &hp, Some(&old), 409).await;
    let mut unconfirmed = original.clone();
    unconfirmed["operation"]["confirmAssisted"] = json!(false);
    let rejected = request(
        &table,
        &table.dm,
        Method::POST,
        &hp,
        Some(&unconfirmed),
        409,
    )
    .await;
    assert_eq!(rejected["error"]["code"], "confirmation_required");
    let wrong = command(target(recipient), "original", succeeded + 1);
    request(&table, &table.dm, Method::POST, &hp, Some(&wrong), 400).await;
    let wrong = command(target(recipient), "final", succeeded);
    request(&table, &table.dm, Method::POST, &hp, Some(&wrong), 400).await;
    let mut wrong_type = original.clone();
    wrong_type["operation"]["parts"][0]["type"] = json!("cold");
    request(&table, &table.dm, Method::POST, &hp, Some(&wrong_type), 400).await;
    assert_eq!(
        prior,
        request(&table, &table.dm, Method::GET, &hp, None, 200).await
    );

    let applied = request(&table, &table.dm, Method::POST, &hp, Some(&original), 200).await;
    assert_eq!(
        applied,
        request(&table, &table.dm, Method::POST, &hp, Some(&original), 200).await
    );
    assert_eq!(
        applied["resolution"]["parts"][0]["originalAmount"],
        succeeded
    );
    assert_eq!(applied["resolution"]["totalDamage"], succeeded / 2);
    assert_eq!(applied["resolution"]["after"]["current"], 15);
    assert_eq!(
        applied["resolution"]["after"]["temporary"],
        2 - succeeded / 2
    );
    let mut changed = original;
    changed["commandId"] = json!(Uuid::new_v4());
    changed["expectedRevision"] = applied["revision"].clone();
    changed["castResult"]["saveOutcome"] = json!("failed");
    changed["operation"]["parts"][0]["amount"] = json!(11);
    request(&table, &table.dm, Method::POST, &hp, Some(&changed), 409).await;

    let caster_hp = format!("/characters/{caster}/hp");
    let rejected = request(
        &table,
        &table.dm,
        Method::POST,
        &caster_hp,
        Some(&command(target(caster), "original", succeeded)),
        409,
    )
    .await;
    assert_eq!(rejected["error"]["code"], "manual_damage_required");
    let mut final_at_table = command(target(caster), "final", 3);
    final_at_table["castResult"]
        .as_object_mut()
        .unwrap()
        .remove("saveOutcome");
    let final_result = request(
        &table,
        &table.dm,
        Method::POST,
        &caster_hp,
        Some(&final_at_table),
        200,
    )
    .await;
    assert_eq!(final_result["resolution"]["totalDamage"], 3);
    assert_eq!(
        final_result["resolution"]["after"],
        json!({"current":14,"maximum":24,"temporary":0})
    );
    let final_view = request(&table, &table.dm, Method::GET, &health, None, 200).await;
    let targets = final_view["results"][0]["targets"].as_array().unwrap();
    let settled = |id: Uuid| &targets.iter().find(|row| row["id"] == json!(id)).unwrap()["settled"];
    assert_eq!(settled(recipient)["saveOutcome"], "succeeded");
    assert_eq!(settled(recipient)["amount"], succeeded);
    assert_eq!(settled(recipient)["effectiveAmount"], succeeded / 2);
    assert!(settled(caster).get("saveOutcome").is_none());
    assert_eq!(settled(caster)["amount"], 3);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn classic_formula_save_floors_odd_damage_before_resistance(db: PgPool) {
    exercise(db, "2014", "half", false, 5).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_monotype_pools_floor_the_shared_damage_before_resistance(db: PgPool) {
    exercise(db, "2024", "half", true, 5).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_save_negates_damage_without_consuming_temporary_hp(db: PgPool) {
    exercise(db, "2024", "negates", false, 0).await;
}
