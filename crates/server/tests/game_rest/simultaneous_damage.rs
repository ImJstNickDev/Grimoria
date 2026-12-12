use super::qualified::{Catalog, reference};
use super::*;
use axum::http::StatusCode;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn simultaneous_cast_damage_uses_one_typed_hp_event_per_recipient(db: PgPool) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 50).await;
    let target = table.character(&db, &table.other, 50).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-simultaneous";
    let focus = "spell.phb-2024.fixture-focus";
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
    catalog.entry(&db,spell,"spell",1,json!({"level":5,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
        "castDamageProfile":{"version":1,"components":[
            {"types":["fire"],"steps":[{"at":5,"count":4,"sides":6}]},
            {"types":["radiant"],"steps":[{"at":5,"count":4,"sides":6}]}
        ],"upcastChoice":{"components":[0,1],"countPerLevel":1}}}),true).await;
    catalog.entry(&db,focus,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"minute"},
        "concentration":true}),true).await;
    for id in [class, spell] {
        catalog.pin(&db, &table, caster, id, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":6,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1")
        .bind(target)
        .bind(json!({"hitPoints":{"current":50,"maximum":50,"temporary":7}}))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO grimoria.character_hp_rules(campaign_id,character_id,configuration) VALUES($1,$2,$3)")
        .bind(table.campaign).bind(target).bind(json!({"mode":"automatic","defenses":[
            {"type":"fire","kind":"resistance","applicability":"always"},
            {"type":"radiant","kind":"resistance","applicability":"always"}
        ]})).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.character_concentrations (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
        SELECT campaign_id,$2,$3,release_id,$4,1,'2024' FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1")
        .bind(table.campaign).bind(target).bind(Uuid::new_v4()).bind(focus).execute(&db).await.unwrap();

    let magic = format!("/characters/{caster}/magic");
    let preview_path = format!("{magic}/preview");
    let commands = format!("{magic}/commands");
    let mut selection = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":6,"resourceId":slot,
        "targets":[{"kind":"area","text":"Zona del tavolo"}],"attestations":{"voice":true}});
    let (status, incomplete) = table
        .request(
            &table.player,
            Method::POST,
            &preview_path,
            Some(&json!({"selection":selection})),
        )
        .await;
    assert_eq!(status, 200, "{incomplete}");
    assert_eq!(incomplete["ready"], false);
    assert_eq!(incomplete["option"]["damageUpcast"]["additionalDice"], 1);
    selection["damageScalingComponent"] = json!(2);
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &preview_path,
                Some(&json!({"selection":selection}))
            )
            .await
            .0,
        400
    );
    selection["damageScalingComponent"] = json!(0);
    let (status, preview) = table
        .request(
            &table.player,
            Method::POST,
            &preview_path,
            Some(&json!({"selection":selection})),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["ready"], true, "{preview}");
    assert_eq!(preview["option"]["damageProfile"][0]["count"], 5);
    assert_eq!(preview["option"]["damageProfile"][1]["count"], 4);
    let (_, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":spell_ref})),
        )
        .await;
    let command = |revision: &Value, operation: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":revision,"expectedSessionId":table.session,"expectedMembershipEpoch":options["membershipEpoch"],"operation":operation})
    };
    let (status, prepared) = table.request(&table.player,Method::POST,&commands,Some(&command(&preview["revision"],json!({
        "kind":"prepare","selection":selection,"expectedTurn":null,"expectedConcentrationId":null
    })))).await;
    assert_eq!(status, 200, "{prepared}");
    let cast = &prepared["intentId"];
    let (status, confirmed) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&command(
                &preview["revision"],
                json!({
                    "kind":"confirm","intentId":cast,"intentRevision":prepared["intentRevision"]
                }),
            )),
        )
        .await;
    assert_eq!(status, 200, "{confirmed}");

    let report = |intent_revision: &Value, parts: Value| {
        json!({"kind":"report","intentId":cast,"intentRevision":intent_revision,
        "resultKind":"damage","total":48,"damageComponents":parts,"finalResult":false})
    };
    for invalid in [
        json!([{"type":"fire","total":48}]),
        json!([{"type":"fire","total":25},{"type":"cold","total":23}]),
        json!([{"type":"fire","total":25},{"type":"radiant","total":0}]),
    ] {
        assert_eq!(
            table
                .request(
                    &table.player,
                    Method::POST,
                    &commands,
                    Some(&command(
                        &confirmed["revision"],
                        report(&confirmed["intentRevision"], invalid)
                    ))
                )
                .await
                .0,
            400
        );
    }
    let dice = json!([{"type":"fire","total":25,"dice":vec![json!({"sides":6,"value":5});5]},
        {"type":"radiant","total":23,"dice":[{"sides":6,"value":5},{"sides":6,"value":6},{"sides":6,"value":6},{"sides":6,"value":6}]}]);
    let report_command = command(
        &confirmed["revision"],
        report(&confirmed["intentRevision"], dice.clone()),
    );
    let (status, reported) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&report_command),
        )
        .await;
    assert_eq!(status, 200, "{reported}");
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &commands,
                Some(&report_command)
            )
            .await,
        (StatusCode::OK, reported.clone())
    );
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &commands,
                Some(&command(
                    &reported["revision"],
                    report(&reported["intentRevision"], dice)
                ))
            )
            .await
            .0,
        409
    );

    let health = format!("/magic/{}/health", cast.as_str().unwrap());
    assert_eq!(
        table
            .request(&table.player, Method::GET, &health, None)
            .await
            .0,
        403
    );
    let (status, panel) = table.request(&table.dm, Method::GET, &health, None).await;
    assert_eq!(status, 200, "{panel}");
    assert_eq!(panel["results"][0]["damageComponents"][0]["total"], 25);
    assert_eq!(panel["results"][0]["damageComponents"][1]["total"], 23);
    let apply = |recipient: Uuid, revision: Value, basis: &str, parts: Value| {
        let recipient = panel["results"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(recipient))
            .unwrap();
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":recipient["revision"],
            "expectedSessionId":table.session,"expectedMembershipEpoch":panel["membershipEpoch"],
            "castResult":{"castId":cast,"resultIndex":0,"reportedTotal":48,"castRevision":revision},
            "operation":{"kind":"damage","basis":basis,"parts":parts,
                "provenance":{"attackSource":"notAttack","magical":true}}})
    };
    let hp = format!("/characters/{target}/hp");
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::POST,
                &hp,
                Some(&apply(
                    target,
                    panel["castRevision"].clone(),
                    "original",
                    json!([{"type":"fire","amount":26},{"type":"radiant","amount":22}])
                ))
            )
            .await
            .0,
        400
    );
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::POST,
                &hp,
                Some(&apply(
                    target,
                    json!(0),
                    "original",
                    json!([{"type":"fire","amount":25},{"type":"radiant","amount":23}])
                ))
            )
            .await
            .0,
        409
    );
    let valid = apply(
        target,
        panel["castRevision"].clone(),
        "original",
        json!([
            {"type":"fire","amount":13},{"type":"fire","amount":12},{"type":"radiant","amount":23}
        ]),
    );
    let (status, applied) = table
        .request(&table.dm, Method::POST, &hp, Some(&valid))
        .await;
    assert_eq!(status, 200, "{applied}");
    let resolution = &applied["resolution"];
    assert_eq!(resolution["parts"][0]["finalAmount"], 12);
    assert_eq!(resolution["parts"][1]["finalAmount"], 11);
    assert_eq!(resolution["totalDamage"], 23);
    assert_eq!(resolution["absorbedTemporary"], 7);
    assert_eq!(resolution["after"]["current"], 34);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &hp, Some(&valid))
            .await,
        (StatusCode::OK, applied)
    );
    let checks: Vec<i32> = sqlx::query_scalar(
        "SELECT r.dc FROM grimoria.concentration_checks c JOIN grimoria.narrative_rolls r
        ON r.id=c.roll_id WHERE c.character_id=$1",
    )
    .bind(target)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(checks, [11]);

    let other_hp = format!("/characters/{caster}/hp");
    let (status, final_damage) = table
        .request(
            &table.dm,
            Method::POST,
            &other_hp,
            Some(&apply(
                caster,
                panel["castRevision"].clone(),
                "final",
                json!([{"type":"fire","amount":30},{"type":"radiant","amount":5}]),
            )),
        )
        .await;
    assert_eq!(status, 200, "{final_damage}");
    assert_eq!(final_damage["resolution"]["totalDamage"], 35);
    let receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.magic_hit_point_results WHERE cast_id=$1",
    )
    .bind(Uuid::parse_str(cast.as_str().unwrap()).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(receipts, 2);
}
