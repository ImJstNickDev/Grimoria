use super::*;

const FIXTURE_PACK: &str = "demo.save-damage";
const FIXTURE_CLASS: &str = "class.save-damage.caster";
const FIXTURE_SPELL: &str = "spell.save-damage.test-roll";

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

async fn install_fixture(
    db: &PgPool,
    table: &Table,
    edition: &str,
    damage_type_ref: &str,
    definition: Value,
) -> Uuid {
    let entry = |id, kind, data| {
        json!({"id":id,"kind":kind,"source":"save-damage","revision":1,"visibility":"public",
            "translations":{"en":{"name":id,"description":"Synthetic qualification source."}},
            "data":data,"relations":[]})
    };
    let pack = json!({"manifest":{"schemaVersion":1,"id":FIXTURE_PACK,"name":"Saving throw damage fixture",
        "version":"1.0.0","sources":[{"id":"save-damage","name":"Synthetic sources",
            "edition":edition,"family":"homebrew"}],"languages":["en"],"dependencies":[]},"entries":[
        entry(damage_type_ref, "damage-type", json!({})),
        entry(FIXTURE_CLASS, "class", json!({"levels":[{"level":1}],"spellcasting":{"ability":"wis",
            "castPolicy":{"version":1,"edition":edition,"ritual":"prepared","focusTags":[]}}})),
        entry(FIXTURE_SPELL, "spell", definition),
    ]});
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.id)
        .execute(db)
        .await
        .unwrap();
    let response = table
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/catalog/install")
                .header(header::COOKIE, &table.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(pack.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let installed: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(status, 200, "{installed}");
    let release = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    super::physical_formula_matrix::activate(table, &[release]).await;
    release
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
    let reference =
        |id| json!({"entryId":id,"packId":FIXTURE_PACK,"packVersion":"1.0.0","revision":1});
    let class_ref = reference(FIXTURE_CLASS);
    let spell_ref = reference(FIXTURE_SPELL);
    let independent = success == "unchanged";
    let (ability, damage_type) = if independent {
        ("int", "psychic")
    } else {
        ("dex", "fire")
    };
    let damage_type_ref = format!("damage-type.save-damage.damagetype-{damage_type}");
    let mut definition = json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":30},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "save":{"ability":ability,"success":success}});
    if component_profile {
        definition["castDamageProfile"] = json!({"version":1,"components":[
            {"types":[damage_type],"steps":[{"at":1,"count":1,"sides":6}]},
            {"types":[damage_type],"steps":[{"at":1,"count":1,"sides":6}]}
        ]});
    } else {
        definition["castFormula"] = json!({"version":1,"kind":"damage","scale":"castLevel",
            "addCastingModifier":false,"steps":[{"at":1,"count":2,"sides":6}]});
        definition["damage"] = json!([{"dice":{"count":2,"sides":6},
            "type":{"target":damage_type_ref}}]);
    }
    let release = install_fixture(&db, &table, edition, &damage_type_ref, definition).await;
    sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        SELECT gen_random_uuid(),$1,$2,$3,'character-test',$4,entry_id,1 FROM unnest($5::text[]) AS refs(entry_id)")
        .bind(table.campaign).bind(table.player.id).bind(caster).bind(release).bind(vec![FIXTURE_CLASS, FIXTURE_SPELL])
        .execute(&db)
        .await.unwrap();
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{FIXTURE_CLASS}@{FIXTURE_PACK}@1.0.0@1/spells-prepared"):[spell_ref]}}))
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
        "mode":"assisted","defenses":[{"type":damage_type,"kind":"resistance","applicability":"always"}]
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
        json!({"ability":ability,"success":success})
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
    let report_save = |previous: &Value, final_result: bool| {
        spell_command(
            &previous["revision"],
            json!({"kind":"report","intentId":cast["intentId"],
            "intentRevision":previous["intentRevision"],"total":20,"resultKind":"saveTotal","finalResult":final_result}),
        )
    };
    let before_damage = if independent {
        cast.clone()
    } else {
        request(
            &table,
            &table.player,
            Method::POST,
            &commands,
            Some(&report_save(&cast, false)),
            200,
        )
        .await
    };
    let mut report = json!({"kind":"report","intentId":cast["intentId"],"intentRevision":before_damage["intentRevision"],
        "total":11,"resultKind":"damage","finalResult":!independent});
    if component_profile {
        report["damageComponents"] = json!([
            {"type":damage_type,"total":5,"dice":[{"sides":6,"value":5}]},
            {"type":damage_type,"total":6,"dice":[{"sides":6,"value":6}]}
        ]);
    } else {
        report["dice"] = json!([{"sides":6,"value":5},{"sides":6,"value":6}]);
    }
    let physical = request(
        &table,
        &table.player,
        Method::POST,
        &commands,
        Some(&spell_command(&before_damage["revision"], report)),
        200,
    )
    .await;
    assert_eq!(
        physical["status"],
        if independent { "confirmed" } else { "resolved" }
    );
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
    let result_index = usize::from(!independent);
    assert_eq!(result["resultIndex"], result_index);
    assert_eq!(result["reportedTotal"], 11);
    assert_eq!(
        result["saveDamage"],
        json!({"ability":ability,"success":success,"edition":edition,
        "type":damage_type,"failed":11,"succeeded":succeeded})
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
        let mut command = json!({"protocolVersion":1,
        "commandId":Uuid::new_v4(),"expectedRevision":target["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":view["membershipEpoch"],"castResult":{"castId":id,"resultIndex":result_index,
            "reportedTotal":11,"castRevision":view["castRevision"]},
        "operation":{"kind":"damage","basis":basis,"parts":[{"type":damage_type,"amount":amount}],
            "confirmAssisted":true,"provenance":{"attackSource":"notAttack","magical":true}}});
        if !independent {
            command["castResult"]["saveOutcome"] = json!("succeeded");
        }
        command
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
    if independent {
        let mut missing_revision = original.clone();
        missing_revision["castResult"]
            .as_object_mut()
            .unwrap()
            .remove("castRevision");
        request(
            &table,
            &table.dm,
            Method::POST,
            &hp,
            Some(&missing_revision),
            409,
        )
        .await;
        for outcome in ["failed", "succeeded"] {
            let mut invented = original.clone();
            invented["castResult"]["saveOutcome"] = json!(outcome);
            request(&table, &table.dm, Method::POST, &hp, Some(&invented), 400).await;
        }
    } else {
        let wrong = command(target(recipient), "final", succeeded);
        request(&table, &table.dm, Method::POST, &hp, Some(&wrong), 400).await;
    }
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
    let effective = succeeded / 2;
    assert_eq!(applied["resolution"]["totalDamage"], effective);
    assert_eq!(
        applied["resolution"]["after"]["current"],
        15 - effective.saturating_sub(2)
    );
    assert_eq!(
        applied["resolution"]["after"]["temporary"],
        2_u32.saturating_sub(effective)
    );
    let mut changed = original;
    changed["commandId"] = json!(Uuid::new_v4());
    changed["expectedRevision"] = applied["revision"].clone();
    if !independent {
        changed["castResult"]["saveOutcome"] = json!("failed");
    }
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
    if independent {
        assert!(settled(recipient).get("saveOutcome").is_none());
        let before_save = request(&table, &table.dm, Method::GET, &hp, None, 200).await;
        let effects_path = format!("/characters/{recipient}/effects");
        let before_effects =
            request(&table, &table.dm, Method::GET, &effects_path, None, 200).await;
        // The caster also received a table-adjudicated amount, so use the current runtime revision.
        let mut ready = physical;
        ready["revision"] = request(
            &table,
            &table.player,
            Method::GET,
            &format!("/characters/{caster}/runtime"),
            None,
            200,
        )
        .await["revision"]
            .clone();
        let reported = request(
            &table,
            &table.player,
            Method::POST,
            &commands,
            Some(&report_save(&ready, true)),
            200,
        )
        .await;
        assert_eq!(reported["status"], "resolved");
        let history = request(&table, &table.dm, Method::GET, "/magic", None, 200).await;
        let saved = history["casts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        assert_eq!(saved["result"]["entries"][1]["kind"], "saveTotal");
        assert_eq!(saved["result"]["entries"][1]["total"], 20);
        assert_eq!(
            request(&table, &table.dm, Method::GET, &hp, None, 200).await,
            before_save
        );
        assert_eq!(
            request(&table, &table.dm, Method::GET, &effects_path, None, 200).await,
            before_effects
        );
    } else {
        assert_eq!(settled(recipient)["saveOutcome"], "succeeded");
    }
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

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn classic_homebrew_independent_damage_settles_before_the_mental_save(db: PgPool) {
    exercise(db, "2014", "unchanged", false, 11).await;
}
