use super::{
    magic_suppression::{cast_field, effect_command, fight_command},
    qualified::{Catalog, reference},
    *,
};

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn form_damage_overflows_to_original_hit_points(db: PgPool) {
    exercise(db, "formWithOverflow", "overflow").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_ending_form_discards_only_its_own_temporary_points(db: PgPool) {
    exercise(db, "formTemporary", "competing").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_form_with_no_temporary_points_ends_before_reconnection(db: PgPool) {
    exercise(db, "formTemporary", "depleted").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn ending_concentration_releases_unspent_form_temporary_points(db: PgPool) {
    exercise(db, "formTemporary", "owned").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_form_keeps_the_same_participant_and_reverts_with_overflow(db: PgPool) {
    exercise(db, "formWithOverflow", "creature").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_classic_mythic_phases_keep_separate_body_balances(db: PgPool) {
    exercise(db, "formWithOverflow", "mythicClassic").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_temporary_form_reverts_before_resolving_the_original_mythic_phase(db: PgPool) {
    exercise(db, "formTemporary", "mythicTemporary").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn suppressed_classic_form_keeps_both_hit_point_reserves(db: PgPool) {
    exercise(db, "formWithOverflow", "suppressedClassic").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn suppressed_temporary_form_honors_damage_replacement_and_concentration_end(db: PgPool) {
    exercise(db, "formTemporary", "suppressedTemporary").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn suppressed_creature_form_swaps_its_block_and_hit_points_without_replacing_the_instance(
    db: PgPool,
) {
    exercise(db, "formWithOverflow", "suppressedCreature").await;
}

fn mythic_profile(block: &mut Value, phase: &str, restored_hp: u32) {
    block["traits"] = json!([{"name":phase}]);
    block["actions"] = json!([{"name":"Scintilla"},{"name":"Lampo"}]);
    block["actionEconomy"] = json!({
        "version":1,"phase":{"traitIndex":0,"restoredHp":restored_hp,
            "recovery":"shortOrLongRest","recharge":["flash"]},
        "recharge":[{"id":"spark","section":"actions","index":0,"minimum":5},
            {"id":"flash","section":"actions","index":1,"minimum":6}]
    });
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn two_dms_can_only_stabilize_a_classic_form_once_and_zero_hp_still_ends_it(db: PgPool) {
    exercise(db, "formWithOverflow", "completeClassic").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_form_stabilizes_only_on_attestation_and_ends_on_death_not_zero_hp(db: PgPool) {
    exercise(db, "retainedTemporary", "completeSuppressed").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn losing_concentration_and_stabilizing_are_mutually_exclusive(db: PgPool) {
    exercise(db, "retainedTemporary", "completeInterrupt").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn massive_damage_before_stabilization_keeps_the_caster_unplayable(db: PgPool) {
    exercise(db, "retainedTemporary", "completeFatalDamageFirst").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn nonfatal_incapacitation_before_stabilization_invalidates_the_focus(db: PgPool) {
    exercise(db, "retainedTemporary", "completeDowningDamageFirst").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn stabilization_before_massive_damage_keeps_the_same_transformation(db: PgPool) {
    exercise(db, "retainedTemporary", "completeStabilizeFirst").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_stabilization_keeps_the_same_effect_and_can_be_dispelled(db: PgPool) {
    exercise(db, "retainedTemporary", "completeCreature").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn ending_early_cancels_pending_checks_and_forbids_late_stabilization(db: PgPool) {
    exercise(db, "retainedTemporary", "completeCancelled").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_declared_death_ends_a_stabilized_form_even_with_positive_hp(db: PgPool) {
    exercise(db, "retainedTemporary", "completeDeclared").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn extending_the_cast_changes_the_required_concentration_duration(db: PgPool) {
    exercise(db, "retainedTemporary", "completeExtended").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_to_object_uses_a_separate_body_and_destruction_keeps_the_creature(db: PgPool) {
    exercise(db, "formWithOverflow", "objectDestroyed").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_to_object_preserves_character_life_and_item_instances(db: PgPool) {
    exercise(db, "formWithOverflow", "objectCharacter").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_to_object_rejects_conflicting_exact_save_result(db: PgPool) {
    exercise(db, "formWithOverflow", "objectSaved").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_to_object_checks_requested_save_before_import(db: PgPool) {
    exercise(db, "formWithOverflow", "objectExternalSave").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn transformed_character_resolves_conditional_defenses_and_recovers_legacy_pins(db: PgPool) {
    exercise(db, "retainedTemporary", "conditionalDefenses").await;
}

async fn exercise(db: PgPool, hit_points: &str, ending: &str) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let caster = table.character(&db, &table.player, 15).await;
    let recipient = table.character(&db, &table.other, 12).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-change";
    let form = "creature.phb-2024.fixture-form";
    let sr = reference(spell, 1);
    let cl = reference(class, 1);
    let fr = reference(form, 1);
    let original_effect = Uuid::new_v4();
    let creature = Uuid::new_v4();
    let encounter = Uuid::new_v4();
    let has_mythic = matches!(ending, "mythicClassic" | "mythicTemporary");
    let completion = ending.starts_with("complete");
    let conditional_defenses = ending == "conditionalDefenses";
    let object_target = matches!(
        ending,
        "objectDestroyed" | "objectCharacter" | "objectSaved" | "objectExternalSave"
    );
    let stored_item = Uuid::new_v4();
    let creature_target = matches!(
        ending,
        "creature" | "suppressedCreature" | "completeCreature"
    ) || has_mythic
        || ending == "objectDestroyed";
    let mut retained = vec!["alignment", "personality"];
    if hit_points == "formTemporary" {
        retained.extend(["creatureType", "hitDice"]);
    }

    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    let mut field = None;
    if ending.starts_with("suppressed")
        || matches!(
            ending,
            "completeSuppressed" | "objectDestroyed" | "objectCharacter"
        )
    {
        field = Some(start_suppressor(&db, &table, &catalog, class, &cl).await);
    }
    let mut definition = json!({
        "level":1,"castingTime":{"amount":1,"unit":"action"},"school":"transmutation",
        "components":{},"duration":{"kind":"timed","amount":1,"unit":"minute"},
        "concentration":true,"range":{"kind":"touch"},"save":{"ability":"wis","success":"custom"},
        "transformation":{
            "version":1,"hitPoints":hit_points,"retain":retained,
            "creatureType":"beast","equipment":"melded","blocksSpeech":true,"blocksCasting":true,"targetSave":"failedSave"
        }
    });
    if completion || object_target {
        definition["duration"] = json!({"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]});
        definition["transformation"]["concentrationCompletion"] = json!("untilDispelled");
        definition["transformation"]["endsOnDeath"] = json!(true);
        definition["transformation"]
            .as_object_mut()
            .unwrap()
            .remove("creatureType");
    }
    if object_target {
        definition["range"] = json!({"kind":"distance","feet":30});
        definition["creatureToObject"] = json!({"version":1,"excludesZeroHp":true,
            "excludesShapechangers":true,"targetSave":"willingOrFailedSave","hitPoints":"objectNoOverflow"});
    }
    catalog
        .entry(&db, spell, "spell", 1, definition, true)
        .await;
    let mut form_block = json!({
        "type":"beast","challenge":1,"size":"small","armorClass":13,"hitPoints":8,
        "abilities":{"str":8,"dex":16,"con":12,"int":4,"wis":13,"cha":8},
        "movement":[{"mode":"walk","feet":45}],"saves":[{"ability":"dex","bonus":5}],
        "skills":[{"name":"Stealth","bonus":5}]
    });
    if has_mythic {
        mythic_profile(&mut form_block, "Fase della forma", 6);
    }
    if conditional_defenses {
        form_block["defenses"] = json!({"resistances":[{
            "target":"damage-type.phb-2024.damagetype-slashing","qualifier":"nonmagicalAttackWithoutSilver"
        }, {"target":"damage-type.phb-2024.damagetype-cold"}]});
        let origin = "feature.phb-2024.fixture-body-resistance";
        catalog
            .entry(&db, origin, "feature", 1, json!({}), true)
            .await;
        catalog.pin(&db, &table, recipient, origin, 1).await;
        sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
            .bind(recipient)
            .bind(json!({"grants":[{"source":reference(origin,1),"level":1,
                "benefit":{"kind":"modifier","modifier":{"stat":"defense.resistance.fire","operation":"set","value":1}}}]}))
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO grimoria.character_hp_rules(campaign_id,character_id,configuration) VALUES($1,$2,$3)")
            .bind(table.campaign)
            .bind(recipient)
            .bind(json!({"mode":"automatic","defenses":[{"type":"acid","kind":"resistance","applicability":"always"}]}))
            .execute(&db)
            .await
            .unwrap();
    }
    catalog
        .entry(
            &db,
            form,
            "creature",
            1,
            json!({"statBlock":form_block}),
            true,
        )
        .await;
    for pin in [class, spell] {
        catalog.pin(&db, &table, caster, pin, 1).await;
    }
    let slot = Uuid::new_v4();
    let study = format!("{class}@official.phb-2024@1.3.0@1/spells-prepared");
    let mut evaluation = json!({"spellSelectionTracks":{study:[sr]}});
    let mut resources =
        vec![json!({"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1})];
    let mut metamagic = Vec::new();
    if ending == "completeExtended" {
        let points = "resource.phb-2024.fixture-form-extension-points";
        let extended = "option.phb-2024.fixture-form-extension";
        catalog
            .entry(&db, points, "resource", 1, json!({}), true)
            .await;
        catalog.entry(&db, extended, "option", 1, json!({
            "metamagic":{"version":1,"kind":"extended","edition":"2024","points":1,"resource":{"target":points}}
        }), true).await;
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES($1,$2,'/metamagic/resource/target',$1,$3)")
            .bind(catalog.release).bind(extended).bind(points).execute(&db).await.unwrap();
        for id in [points, extended] {
            catalog.pin(&db, &table, caster, id, 1).await;
        }
        metamagic.push(reference(extended, 1));
        evaluation["grants"] = json!([{"benefit":{"kind":"entry","entry":metamagic[0]}}]);
        resources.push(json!({"id":Uuid::new_v4(),"key":points,"kind":"class","reference":reference(points,1),"current":1,"maximum":1}));
    }
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster)
        .bind(json!({"classes":[cl]}))
        .bind(evaluation)
        .bind(json!({"resources":resources,"abilityScores":{"strength":10,"dexterity":10,
            "constitution":10,"intelligence":10,"wisdom":16,"charisma":10}}))
        .execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1")
        .bind(recipient)
        .bind(json!({"effects":[{"id":original_effect,"name":"Riferimento","description":"","concentration":false}]}))
        .execute(&db).await.unwrap();

    if ending == "objectCharacter" {
        sqlx::query(
            "UPDATE grimoria.character_sheets
            SET state=jsonb_set(state,'{effects}',(state->'effects')||$2)||$3
            WHERE character_id=$1",
        )
        .bind(recipient)
        .bind(
            json!([{"id":Uuid::new_v4(),"name":"Esaurimento della riserva del corpo",
                "description":"","concentration":false,"operational":true,
                "exhaustion":{"level":4,"edition":"2014"}}]),
        )
        .bind(
            json!({"abilityScores":{"strength":10,"dexterity":14,"constitution":10,
            "intelligence":10,"wisdom":10,"charisma":10}}),
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime)
                VALUES($1,$2,$3,2,$4,'{}')")
            .bind(stored_item).bind(table.campaign).bind(recipient)
            .bind(json!({"name":"Corda della prova"})).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.character_hp_rules(campaign_id,character_id,configuration) VALUES($1,$2,$3)")
            .bind(table.campaign).bind(recipient)
            .bind(json!({"mode":"automatic","defenses":[{"type":"force","kind":"resistance","applicability":"always"}]}))
            .execute(&db).await.unwrap();
    }

    let check_spell = "spell.phb-2024.fixture-polymorph-check";
    let beast_spell = "feature.phb-2024.fixture-form-casting";
    let beast_form = "feature.phb-2024.fixture-form-casting-shape";
    let probe = async || {
        let route = format!("/characters/{recipient}/magic/preview");
        let (status, result) = table
            .request(
                &table.other,
                Method::POST,
                &route,
                Some(&json!({"selection":{
                    "spell":reference(check_spell,1),"source":cl,"mode":"cantrip","level":0,
                    "attestations":{"wildShape":true,"voice":true}
                }})),
            )
            .await;
        assert_eq!(status, 200, "{result}");
        result
    };
    if ending == "overflow" {
        catalog.entry(&db,check_spell,"spell",1,json!({"level":0,"castingTime":{"amount":1,"unit":"action"},
            "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"instantaneous"}}),true).await;
        catalog
            .entry(&db, beast_form, "feature", 1, json!({}), true)
            .await;
        catalog
            .entry(
                &db,
                beast_spell,
                "feature",
                1,
                json!({"castingException":{"version":1,"kind":"beastCasting2024",
            "form":{"target":beast_form}}}),
                true,
            )
            .await;
        for id in [class, check_spell, beast_spell, beast_form] {
            catalog.pin(&db, &table, recipient, id, 1).await;
        }
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/castingException/form/target',$1,$3)")
            .bind(catalog.release).bind(beast_spell).bind(beast_form).execute(&db).await.unwrap();
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3 WHERE character_id=$1")
            .bind(recipient).bind(json!({"classes":[cl]}))
            .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(beast_spell,1)}}],
                "spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spell-cantrips"):[reference(check_spell,1)]}}))
            .execute(&db).await.unwrap();
        assert_eq!(probe().await["ready"], true);
    }

    let magic = format!("/characters/{caster}/magic");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":sr})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let target = if creature_target {
        let mut participant = json!({
            "id":creature,"presentationId":Uuid::new_v4(),"name":"Originale","kind":"enemy",
            "hp":12,"maxHp":24,"temporaryHp":2,"armorClass":11,"speedFeet":30,
            "statBlock":{"challenge":1,"type":"humanoid","armorClass":11,"hitDice":{"count":3,"sides":8}},
            "ruleEffects":[{"id":original_effect,"name":"Riferimento","description":"","concentration":false}]
        });
        if object_target {
            participant["hpRules"] = json!({"mode":"automatic","defenses":[
                {"type":"force","kind":"resistance","applicability":"always"}
            ]});
        }
        if has_mythic {
            mythic_profile(&mut participant["statBlock"], "Fase originale", 17);
            participant["creatureActionState"] =
                json!({"recharge":{"spark":{"spent":1},"flash":{"spent":1}}});
        }
        let mut combat = json!({
            "id":encounter,"title":"Forma della creatura","notes":"","mode":"hidden","phase":"preparation",
            "round":0,"rows":[],"participants":[participant],"discovered":[],
            "cycle":0,"cursor":0,"frontier":0,"acted":[]
        });
        if ending == "objectDestroyed" {
            let row = Uuid::new_v4();
            combat["phase"] = json!("running");
            combat["round"] = json!(1);
            combat["currentRow"] = json!(row);
            combat["turnMembers"] = json!([creature]);
            combat["rows"] = json!([{"id":row,"name":"Originale","total":14,"members":[creature]}]);
            let original = &mut combat["participants"][0];
            original["rowId"] = json!(row);
            original["statBlock"]["movement"] = json!([
                {"mode":"walk","feet":30},{"mode":"fly","feet":60},{"mode":"hover","equals":"fly"}
            ]);
        }
        sqlx::query("INSERT INTO grimoria.combat_encounters (id,campaign_id,session_id,state) VALUES($1,$2,$3,$4)")
            .bind(encounter).bind(table.campaign).bind(table.session)
            .bind(combat).execute(&db).await.unwrap();
        json!({"kind":"description","text":"Bersaglio sintetico"})
    } else {
        let target = &opts["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == "person")
            .unwrap()["id"];
        json!({"kind":"person","id":target})
    };
    let command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":operation})
    };
    let (status, prepared) = table.request(&table.player,Method::POST,&format!("{magic}/commands"),
        Some(&command(json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,"selection":{
            "spell":sr,"source":cl,"mode":"slot","level":1,"resourceId":slot,"targets":[target],"metamagic":metamagic
        }})))).await;
    assert_eq!(status, 200, "{prepared}");
    let (status, cast) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/commands"),
            Some(&command(
                json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{cast}");
    let remaining: i32 = sqlx::query_scalar(
        "SELECT (state #>> '{resources,0,current}')::integer
         FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(caster)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 0);
    let target_effects = format!("/characters/{recipient}/effects");
    let target_hp = format!("/characters/{recipient}/hp");
    if conditional_defenses {
        let (status, before) =
            damage_preview(&table, &target_hp, original_damage("fire", None)).await;
        assert_eq!(status, 200, "{before}");
        assert_eq!(before["resolution"]["totalDamage"], 2);
    }
    let before_object_save = if matches!(ending, "objectSaved" | "objectExternalSave") {
        let history = read_dm(&table, "/magic").await;
        let record = visible_cast(&history, &cast["intentId"]);
        assert_eq!(record["intentRevision"], cast["intentRevision"]);
        assert_eq!(record["preview"]["option"]["saveDc"], 13);
        let hp = read_dm(&table, &target_hp).await["hitPoints"].clone();
        assert_eq!(hp, json!({"current":12,"maximum":24,"temporary":2}));
        Some((read_dm(&table, &target_effects).await, hp))
    } else {
        None
    };
    let cast = if ending == "objectSaved" {
        let mut report = command(json!({"kind":"report","intentId":cast["intentId"],
            "intentRevision":cast["intentRevision"],"total":30,"resultKind":"saveTotal",
            "targetIndex":0,"finalResult":false}));
        report["expectedRevision"] = cast["revision"].clone();
        let (status, reported) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{magic}/commands"),
                Some(&report),
            )
            .await;
        assert_eq!(status, 200, "{reported}");
        assert_eq!(reported["status"], "confirmed");
        assert_eq!(
            reported["intentRevision"].as_i64().unwrap(),
            cast["intentRevision"].as_i64().unwrap() + 1
        );
        let (status, own) = table
            .request(&table.player, Method::GET, &magic, None)
            .await;
        assert_eq!(status, 200, "{own}");
        let history = read_dm(&table, "/magic").await;
        for view in [&own, &history] {
            let record = visible_cast(view, &reported["intentId"]);
            assert_eq!(record["intentRevision"], reported["intentRevision"]);
            let result = &record["result"]["entries"][0];
            assert_eq!(result["kind"], "saveTotal");
            assert_eq!(result["targetIndex"], 0);
            assert_eq!(result["total"], 30);
        }
        assert_eq!(
            table
                .request(&table.other, Method::GET, "/magic", None)
                .await
                .0,
            403
        );
        reported
    } else {
        cast
    };
    let route = format!("/magic/{}/effects", cast["intentId"].as_str().unwrap());
    let (status, panel) = table.request(&table.dm, Method::GET, &route, None).await;
    assert_eq!(status, 200, "{panel}");
    assert_eq!(panel["castRevision"], cast["intentRevision"]);
    assert_eq!(panel["requiresForm"], true);
    assert_eq!(panel["requiredOutcome"], "failedSave");
    let forms = if creature_target {
        format!("{route}/forms?participantId={creature}&encounterId={encounter}")
    } else {
        format!("{route}/forms?characterId={recipient}")
    };
    assert_eq!(
        table
            .request(&table.other, Method::GET, &forms, None)
            .await
            .0,
        403
    );
    let (status, listed) = table.request(&table.dm, Method::GET, &forms, None).await;
    assert_eq!(status, 200, "{listed}");
    assert_eq!(listed["forms"][0]["form"], fr);

    let mut application = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":panel["membershipEpoch"],"castRevision":cast["intentRevision"],
        "characterId":recipient,"attestedOutcome":"failedSave","transformation":{"form":fr}});
    if creature_target {
        application.as_object_mut().unwrap().remove("characterId");
        application["participantId"] = json!(creature);
        application["encounterId"] = json!(encounter);
    }
    if matches!(hit_points, "formTemporary" | "retainedTemporary") {
        application["transformation"]["temporaryChoice"] = json!("replace");
    }
    let mut unavailable = application.clone();
    if object_target {
        application
            .as_object_mut()
            .unwrap()
            .remove("transformation");
        application["creatureToObject"] = json!({
            "object":{"name":"Scultura della prova","size":"small","armorClass":17,"hitPoints":8},
            "targetSize":"medium","targetIsShapechanger":false,"visibleTarget":true,
            "nonmagicalWholeObject":true,"distanceFeet":30
        });
        unavailable = application.clone();
        unavailable["creatureToObject"]["object"]["size"] = json!("large");
    } else {
        unavailable["transformation"]["form"]["revision"] = json!(2);
    }
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&unavailable))
            .await
            .0,
        if object_target { 409 } else { 404 },
    );
    assert_eq!(
        table
            .request(&table.player, Method::POST, &route, Some(&application))
            .await
            .0,
        403
    );
    if ending == "objectExternalSave" {
        let saves = format!(
            "/magic/{}/saving-throw-receipts",
            cast["intentId"].as_str().unwrap()
        );
        let picker = format!("{saves}?targetIndex=0");
        assert_eq!(
            read_dm(&table, &picker).await,
            json!({"choices":[],"canRequest":true,"pending":false})
        );
        let mut request = json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
            "expectedMembershipEpoch":panel["membershipEpoch"],"castRevision":panel["castRevision"],"targetIndex":0
        });
        let mut outdated = request.clone();
        outdated["castRevision"] = json!(panel["castRevision"].as_i64().unwrap() - 1);
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &saves, Some(&outdated))
                .await
                .0,
            409
        );
        assert_eq!(
            table
                .request(&table.other, Method::POST, &saves, Some(&request))
                .await
                .0,
            403
        );
        request["commandId"] = json!(Uuid::new_v4());
        let (status, requested) = table
            .request(&table.dm, Method::POST, &saves, Some(&request))
            .await;
        assert_eq!(status, 200, "{requested}");
        assert_eq!(
            read_dm(&table, &picker).await,
            json!({"choices":[],"canRequest":false,"pending":true})
        );
        let roll = format!(
            "/narrative/rolls/{}/{recipient}",
            requested["rollId"].as_str().unwrap()
        );
        assert_object_rejection(
            table
                .request(&table.dm, Method::POST, &route, Some(&application))
                .await,
        );
        let (_, owner) = table
            .request(
                &table.other,
                Method::GET,
                &format!("/characters/{recipient}/hp"),
                None,
            )
            .await;
        let (status, answered) = table
            .request(
                &table.other,
                Method::PUT,
                &roll,
                Some(&json!({
                    "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
                    "expectedMembershipEpoch":owner["membershipEpoch"],"action":"answer","total":30
                })),
            )
            .await;
        assert_eq!(status, 200, "{answered}");
        let observed = read_dm(&table, &picker).await;
        assert_eq!(observed["pending"], false);
        assert_eq!(observed["choices"][0]["rollId"], requested["rollId"]);
        assert_eq!(observed["choices"][0]["total"], 30);
        assert_object_rejection(
            table
                .request(&table.dm, Method::POST, &route, Some(&application))
                .await,
        );
        let (effects, hp) = before_object_save.unwrap();
        assert_eq!(read_dm(&table, &target_effects).await, effects);
        assert_eq!(read_dm(&table, &target_hp).await["hitPoints"], hp);
        return;
    }
    let roller = if ending == "objectCharacter" {
        let body = read_dm(&table, &format!("/characters/{recipient}/sheet")).await;
        let body_armor = body["runtimeStatistics"]["values"]["armor.class"].clone();
        assert_eq!(body_armor["value"].as_f64(), Some(12.0));
        let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":panel["membershipEpoch"],
            "recipients":[recipient],"label":"Tiro sospeso dalla forma","kind":"save","stat":"wis","mode":"normal"});
        let (status, request) = table
            .request(&table.dm, Method::POST, "/narrative/rolls", Some(&input))
            .await;
        assert_eq!(status, 200, "{request}");
        Some((input, request, body_armor))
    } else {
        None
    };
    let (status, applied) = table
        .request(&table.dm, Method::POST, &route, Some(&application))
        .await;
    if ending == "objectSaved" {
        assert_object_rejection((status, applied));
        let (effects, hp) = before_object_save.unwrap();
        assert_eq!(read_dm(&table, &target_effects).await, effects);
        assert_eq!(read_dm(&table, &target_hp).await["hitPoints"], hp);
        return;
    }
    assert_eq!(status, 200, "{applied}");
    if ending == "overflow" {
        assert_eq!(probe().await["ready"], false);
    }
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&application))
            .await
            .1,
        applied
    );
    if completion {
        check_completion(
            &db,
            &table,
            CompletionTest {
                ending,
                caster,
                recipient,
                creature,
                effect: &applied["effectId"],
                independent: original_effect,
                suppression: field.as_ref().map(|(source, _)| source),
            },
        )
        .await;
        return;
    }
    if has_mythic {
        check_mythic_creature(&db, &table, encounter, creature, hit_points).await;
        return;
    }
    if let Some((source, field_caster)) = &field
        && !object_target
    {
        if creature_target {
            check_suppressed_creature(&table, creature, &applied["effectId"], source).await;
        } else {
            check_suppressed_character(
                &table,
                recipient,
                caster,
                *field_caster,
                &applied["effectId"],
                source,
                hit_points,
            )
            .await;
        }
        return;
    }
    if ending == "objectCharacter" {
        let path = format!("/characters/{recipient}/hp");
        let effects = format!("/characters/{recipient}/effects");
        let inventory = format!("/characters/{recipient}/inventory");
        let active = table
            .request(&table.other, Method::GET, &effects, None)
            .await
            .1;
        assert_eq!(
            active["transformation"]["object"]["name"],
            "Scultura della prova"
        );
        assert_eq!(active["transformation"]["effectId"], applied["effectId"]);
        assert!(active["transformation"].get("form").is_none());
        let (mut roll_input, roll, body_armor) = roller.unwrap();
        let sheet = format!("/characters/{recipient}/sheet");
        let armor = |sheet: Value| sheet["runtimeStatistics"]["values"]["armor.class"].clone();
        let object_armor = armor(read_dm(&table, &sheet).await);
        assert_eq!(object_armor["value"].as_f64(), Some(17.0));
        let (source, _) = field.as_ref().unwrap();
        let suppress = |enabled| {
            json!({"kind":"setSuppression","sourceId":source,
                "target":{"kind":"character"},"enabled":enabled})
        };
        effect_command(&table, &effects, suppress(true)).await;
        assert_eq!(
            read_dm(&table, &effects).await["transformation"]["suppressed"],
            true
        );
        assert_eq!(armor(read_dm(&table, &sheet).await), body_armor);
        assert_eq!(
            read_dm(&table, &path).await["hitPoints"],
            json!({"current":12,"maximum":12,"temporary":2})
        );
        effect_command(&table, &effects, suppress(false)).await;
        assert_eq!(
            read_dm(&table, &effects).await["transformation"]["effectId"],
            applied["effectId"]
        );
        assert_eq!(armor(read_dm(&table, &sheet).await), object_armor);
        roll_input["commandId"] = json!(Uuid::new_v4());
        assert_eq!(
            table
                .request(
                    &table.dm,
                    Method::POST,
                    "/narrative/rolls",
                    Some(&roll_input)
                )
                .await
                .0,
            409
        );
        let roll_route = format!(
            "/narrative/rolls/{}/{recipient}",
            roll["id"].as_str().unwrap()
        );
        let recorded = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
            "expectedMembershipEpoch":active["membershipEpoch"],"action":"answer","total":8});
        assert_eq!(
            table
                .request(&table.other, Method::PUT, &roll_route, Some(&recorded))
                .await
                .0,
            409
        );
        let inventory_view = read_dm(&table, &inventory).await;
        let item = &inventory_view["items"][0];
        assert_eq!(item["id"], stored_item.to_string());
        assert_eq!(item["quantity"], 2);
        let split = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":table.session,"expectedRevision":inventory_view["revision"],
        "expectedMembershipEpoch":inventory_view["membershipEpoch"],"operation":{
            "kind":"splitStack","itemId":stored_item,"quantity":1,"expectedItemRevision":item["revision"]
        }});
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &inventory, Some(&split))
                .await
                .0,
            409
        );
        let active_hp = read_dm(&table, &path).await;
        assert_eq!(
            active_hp["hitPoints"],
            json!({"current":8,"maximum":8,"temporary":0})
        );
        assert_eq!(active_hp["capabilities"]["applyHealing"], false);
        assert_eq!(active_hp["capabilities"]["recordDeathSave"], false);
        effect_command(
            &table,
            &path,
            json!({"kind":"damage","basis":"original","parts":[
                {"type":"poison","amount":7},{"type":"psychic","amount":9}
            ]}),
        )
        .await;
        assert_eq!(read_dm(&table, &path).await["hitPoints"]["current"], 8);
        effect_command(
            &table,
            &path,
            json!({"kind":"damage","basis":"final","parts":[
                {"type":"force","amount":27}
            ]}),
        )
        .await;
        let body = read_dm(&table, &path).await;
        assert_eq!(
            body["hitPoints"],
            json!({"current":12,"maximum":12,"temporary":2})
        );
        assert_eq!(body["life"]["state"], "healthy");
        let restored = read_dm(&table, &effects).await;
        assert!(restored["transformation"].is_null());
        assert_eq!(armor(read_dm(&table, &sheet).await), body_armor);
        assert_eq!(restored["effects"][0]["id"], original_effect.to_string());
        let (status, answer) = table
            .request(&table.other, Method::PUT, &roll_route, Some(&recorded))
            .await;
        assert_eq!(status, 200, "{answer}");
        let item = &read_dm(&table, &inventory).await["items"][0];
        assert_eq!(item["id"], stored_item.to_string());
        assert_eq!(item["quantity"], 2);
        return;
    }
    if object_target {
        let combat = read_dm(&table, "/combat").await;
        let target = &combat["active"]["participants"][0];
        assert_eq!(target["id"], creature.to_string());
        assert_eq!(target["armorClass"], 17);
        assert_eq!(target["hp"], 8);
        assert_eq!(target["temporaryHp"], 0);
        assert_eq!(target["statBlock"]["type"], "object");
        assert_eq!(
            target["transformation"]["object"]["name"],
            "Scultura della prova"
        );
        assert!(target["transformation"].get("form").is_none());
        assert!(target.get("formOriginalBlock").is_none());

        let (source, _) = field.as_ref().unwrap();
        let suppress = |enabled| {
            json!({"participantId":creature,"sourceId":source,
                "target":effect_target(&applied["effectId"]),"enabled":enabled})
        };
        let spend_flight = json!({"participantId":creature,"poolId":"movement",
            "operation":"spend","movementMode":"fly","amount":10});
        assert!(target.get("creatureMovement").is_none());
        assert_eq!(target["economy"]["canTrack"], false);

        fight_command(&table, "magicSuppression", suppress(true)).await;
        let suspended = &read_dm(&table, "/combat").await["active"]["participants"][0];
        assert_eq!(suspended["transformation"]["suppressed"], true);
        let flight = suspended["creatureMovement"]["speeds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|speed| speed["mode"] == "fly")
            .unwrap();
        assert_eq!(flight["feet"], 60.0);
        assert_eq!(suspended["creatureMovement"]["hover"], true);
        fight_command(&table, "economy", spend_flight).await;
        fight_command(&table, "magicSuppression", suppress(false)).await;
        let resumed = &read_dm(&table, "/combat").await["active"]["participants"][0];
        assert_eq!(resumed["transformation"]["effectId"], applied["effectId"]);
        assert_eq!(resumed["armorClass"], 17);
        assert!(resumed.get("creatureMovement").is_none());
        assert_eq!(resumed["economy"]["canTrack"], false);

        fight_command(
            &table,
            "creatureHp",
            json!({"participantId":creature,"operation":{"kind":"damage","basis":"original",
                "parts":[{"type":"poison","amount":7},{"type":"psychic","amount":9}]}}),
        )
        .await;
        let combat = read_dm(&table, "/combat").await;
        assert_eq!(combat["active"]["participants"][0]["hp"], 8);
        let correction = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedSessionId":table.session,"expectedRevision":combat["active"]["revision"],
            "expectedMembershipEpoch":combat["membershipEpoch"],"encounterId":encounter,
            "kind":"creatureLife","payload":{"participantId":creature,"dead":true,"reason":"Prova riserva"}});
        assert_eq!(
            table
                .request(
                    &table.dm,
                    Method::POST,
                    "/combat/commands",
                    Some(&correction)
                )
                .await
                .0,
            409
        );
        fight_command(
            &table,
            "creatureHp",
            json!({"participantId":creature,
                "operation":{"kind":"damage","basis":"final","parts":[{"type":"force","amount":27}]}
            }),
        )
        .await;
        let combat = read_dm(&table, "/combat").await;
        let reverted = &combat["active"]["participants"][0];
        assert_eq!(reverted["id"], creature.to_string());
        assert_eq!(reverted["hp"], 12);
        assert_eq!(reverted["temporaryHp"], 2);
        assert_eq!(reverted["armorClass"], 11);
        assert_eq!(reverted["statBlock"]["type"], "humanoid");
        assert!(reverted["transformation"].is_null());
        assert_ne!(reverted["dead"], true);
        let movement = reverted["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["id"] == "movement")
            .unwrap();
        assert_eq!(movement["used"], 10);
        let flight = movement["movementModes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|mode| mode["mode"] == "fly")
            .unwrap();
        assert_eq!(flight["remaining"], 50);
        assert!(
            reverted["effects"]
                .as_array()
                .unwrap()
                .iter()
                .all(|effect| effect["id"] != applied["effectId"])
        );
        return;
    }
    if creature_target {
        let (status, combat) = table.request(&table.dm, Method::GET, "/combat", None).await;
        assert_eq!(status, 200, "{combat}");
        let target = &combat["active"]["participants"][0];
        assert_eq!(target["id"], creature.to_string());
        assert_eq!(target["armorClass"], 13);
        assert_eq!(target["hp"], 8);
        assert_eq!(target["transformation"]["form"], fr);
        assert!(target.get("formOriginalBlock").is_none());
        let command = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"encounterId":encounter,
            "expectedSessionId":table.session,"expectedRevision":combat["active"]["revision"],
            "expectedMembershipEpoch":combat["membershipEpoch"],"kind":"creatureHp",
            "payload":{"participantId":creature,"operation":{"kind":"damage","basis":"final",
                "parts":[{"type":"generic","amount":13}]}}});
        let (status, damaged) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&command))
            .await;
        assert_eq!(status, 200, "{damaged}");
        let (_, combat) = table.request(&table.dm, Method::GET, "/combat", None).await;
        let reverted = &combat["active"]["participants"][0];
        assert_eq!(reverted["hp"], 9);
        assert_eq!(reverted["armorClass"], 11);
        assert_eq!(reverted["statBlock"]["type"], "humanoid");
        assert!(reverted["transformation"].is_null());
        return;
    }

    let hp = format!("/characters/{recipient}/hp");
    let effects = format!("/characters/{recipient}/effects");
    let (_, active) = table
        .request(&table.other, Method::GET, &effects, None)
        .await;
    assert_eq!(active["transformation"]["form"], fr);
    assert_eq!(active["transformation"]["effectId"], applied["effectId"]);
    assert!(active["transformation"].get("original").is_none());
    let (_, active_hp) = table.request(&table.dm, Method::GET, &hp, None).await;
    let classic = hit_points == "formWithOverflow";
    assert_eq!(
        active_hp["hitPoints"],
        if classic {
            json!({"current":8,"maximum":8,"temporary":2})
        } else {
            json!({"current":12,"maximum":24,"temporary":8})
        }
    );
    if conditional_defenses {
        conditional_form_damage(
            &db,
            &table,
            catalog.release,
            recipient,
            form,
            &applied["effectId"],
        )
        .await;
        return;
    }
    let hp_command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":active_hp["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":active_hp["membershipEpoch"],"operation":operation})
    };
    let damage = |amount| json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":amount}]});

    let expected = match ending {
        "overflow" | "depleted" => {
            let input = hp_command(damage(if classic { 13 } else { 11 }));
            let (status, receipt) = table
                .request(&table.dm, Method::POST, &hp, Some(&input))
                .await;
            assert_eq!(status, 200, "{receipt}");
            assert_eq!(receipt["life"]["state"], "healthy");
            assert_eq!(
                table
                    .request(&table.dm, Method::POST, &hp, Some(&input))
                    .await
                    .1,
                receipt
            );
            json!({"current":9,"maximum":24,"temporary":0})
        }
        "competing" | "owned" => {
            if ending == "competing" {
                let (status, granted) = table
                    .request(
                        &table.dm,
                        Method::POST,
                        &hp,
                        Some(&hp_command(
                            json!({"kind":"grantTemporary","amount":6,"replace":true}),
                        )),
                    )
                    .await;
                assert_eq!(status, 200, "{granted}");
            }
            let (_, caster_effects) = table
                .request(
                    &table.player,
                    Method::GET,
                    &format!("/characters/{caster}/effects"),
                    None,
                )
                .await;
            let (status, ended) = table.request(&table.player,Method::POST,&format!("/characters/{caster}/effects"),
                Some(&json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
                    "expectedMembershipEpoch":caster_effects["membershipEpoch"],"expectedRevision":caster_effects["revision"],
                    "operation":{"kind":"endConcentration","concentrationId":caster_effects["concentration"]["id"]}}))).await;
            assert_eq!(status, 200, "{ended}");
            json!({"current":12,"maximum":24,"temporary":if ending == "owned" {0} else {6}})
        }
        _ => unreachable!(),
    };
    let (_, finished) = table
        .request(&table.other, Method::GET, &effects, None)
        .await;
    assert!(finished["transformation"].is_null(), "{finished}");
    assert_eq!(finished["effects"].as_array().unwrap().len(), 1);
    assert_eq!(finished["effects"][0]["id"], original_effect.to_string());
    let (_, status) = table.request(&table.other, Method::GET, &hp, None).await;
    assert_eq!(status["hitPoints"], expected);
}

fn original_damage(kind: &str, provenance: Option<Value>) -> Value {
    let mut operation =
        json!({"kind":"damage","basis":"original","parts":[{"type":kind,"amount":4}]});
    if let Some(provenance) = provenance {
        operation["provenance"] = provenance;
    }
    operation
}

async fn damage_preview(table: &Table, path: &str, operation: Value) -> (StatusCode, Value) {
    let state = read_dm(table, path).await;
    let input = json!({"expectedRevision":state["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":state["membershipEpoch"],"operation":operation});
    table
        .request(
            &table.dm,
            Method::POST,
            &format!("{path}/preview"),
            Some(&input),
        )
        .await
}

async fn conditional_form_damage(
    db: &PgPool,
    table: &Table,
    release: Uuid,
    recipient: Uuid,
    entry: &str,
    effect_id: &Value,
) {
    let hp = &format!("/characters/{recipient}/hp");
    let effects = &format!("/characters/{recipient}/effects");
    let sheet = &format!("/characters/{recipient}/sheet");
    let slashing = |magical, silvered| {
        original_damage(
            "slashing",
            Some(json!({"attackSource":"meleeWeapon","magical":magical,"silvered":silvered})),
        )
    };
    let full = read_dm(table, hp).await["hitPoints"].clone();
    let (status, incomplete) = damage_preview(table, hp, original_damage("slashing", None)).await;
    assert_eq!(status, 409);
    assert_eq!(incomplete["error"]["code"], "manual_damage_required");
    for (operation, expected) in [
        (slashing(false, false), 2),
        (slashing(true, false), 4),
        (slashing(false, true), 4),
        (original_damage("fire", None), 4),
        (original_damage("cold", None), 2),
        (original_damage("acid", None), 2),
    ] {
        let (status, result) = damage_preview(table, hp, operation).await;
        assert_eq!(status, 200, "{result}");
        assert_eq!(result["resolution"]["totalDamage"], expected);
    }
    assert_eq!(read_dm(table, hp).await["hitPoints"], full);
    let applied = effect_command(table, hp, slashing(false, false)).await;
    assert_eq!(applied["resolution"]["after"]["temporary"], 6);
    assert_eq!(applied["resolution"]["after"]["current"], 12);

    // Reproduce the saved shape from before damage qualifiers were retained.
    sqlx::query(
        "UPDATE grimoria.character_sheets SET state=state
        #- '{transformation,profile,defenses,snapshotComplete}'
        #- '{transformation,profile,defenses,resistances,0,qualifier}' WHERE character_id=$1",
    )
    .bind(recipient)
    .execute(db)
    .await
    .unwrap();
    for (operation, expected) in [(slashing(false, false), 2), (slashing(true, false), 4)] {
        let (status, result) = damage_preview(table, hp, operation).await;
        assert_eq!(status, 200, "{result}");
        assert_eq!(result["resolution"]["totalDamage"], expected);
    }
    let (status, issue) = damage_preview(table, hp, original_damage("slashing", None)).await;
    assert_eq!(status, 409);
    assert_eq!(issue["error"]["code"], "manual_damage_required");
    let projected = read_dm(table, sheet).await;
    let defenses = projected["runtimeStatistics"]["defenses"]
        .as_array()
        .unwrap();
    assert!(
        defenses.iter().any(|entry| {
            entry["damageType"] == "slashing" && entry["applicability"] == "unknown"
        })
    );
    assert!(
        defenses
            .iter()
            .any(|entry| { entry["damageType"] == "cold" && entry["applicability"] == "applies" })
    );
    assert!(
        projected["state"]["transformation"]
            .get("profile")
            .is_none()
    );

    let bind = sqlx::query(
        "DELETE FROM grimoria.catalog_references WHERE campaign_id=$1 AND character_id=$2
        AND release_id=$3 AND entry_id=$4 AND revision=1",
    )
    .bind(table.campaign)
    .bind(recipient)
    .bind(release)
    .bind(entry)
    .execute(db)
    .await
    .unwrap();
    assert_eq!(bind.rows_affected(), 1);
    let (status, missing) = damage_preview(table, hp, slashing(false, false)).await;
    assert_eq!(status, 409);
    assert_eq!(missing["error"]["code"], "manual_damage_required");
    let (status, unrelated) = damage_preview(table, hp, original_damage("acid", None)).await;
    assert_eq!(status, 200, "{unrelated}");
    assert_eq!(unrelated["resolution"]["totalDamage"], 2);
    let (status, final_damage) = damage_preview(
        table,
        hp,
        json!({"kind":"damage","basis":"final","parts":[{"type":"slashing","amount":4}]}),
    )
    .await;
    assert_eq!(status, 200, "{final_damage}");
    assert_eq!(final_damage["resolution"]["totalDamage"], 4);

    effect_command(table, effects, json!({"kind":"end","effectId":effect_id})).await;
    assert!(read_dm(table, effects).await["transformation"].is_null());
    assert_eq!(
        read_dm(table, hp).await["hitPoints"],
        json!({"current":12,"maximum":24,"temporary":0})
    );
    let (status, unformed) = damage_preview(table, hp, slashing(false, false)).await;
    assert_eq!(status, 200, "{unformed}");
    assert_eq!(unformed["resolution"]["totalDamage"], 4);
    let (status, regained) = damage_preview(table, hp, original_damage("fire", None)).await;
    assert_eq!(status, 200, "{regained}");
    assert_eq!(regained["resolution"]["totalDamage"], 2);
}

pub(super) async fn start_suppressor(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    class: &str,
    class_ref: &Value,
) -> (Value, Uuid) {
    let caster = table.character(db, &table.dm, 18).await;
    let entry = "spell.phb-2024.fixture-suppression";
    let reference = reference(entry, 1);
    catalog.entry(db,entry,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"hour"},"concentration":true,
        "magicSuppression":{"ongoingEffects":"spell","artifactOrDeityExemption":"spell",
            "blocksMagicAction":true,"suppressesSummons":false}}),true).await;
    for pinned in [class, entry] {
        catalog.pin(db, table, caster, pinned, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[reference]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]})).execute(db).await.unwrap();
    (
        cast_field(table, &table.dm, caster, &reference, class_ref, slot, false).await,
        caster,
    )
}

fn damage(amount: u32) -> Value {
    json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":amount}]})
}

fn effect_target(effect: &Value) -> Value {
    json!({"kind":"effect","effectId":effect,"origin":"ordinarySpell"})
}

async fn read_dm(table: &Table, path: &str) -> Value {
    let (status, view) = table.request(&table.dm, Method::GET, path, None).await;
    assert_eq!(status, 200, "{view}");
    view
}

fn visible_cast<'a>(view: &'a Value, id: &Value) -> &'a Value {
    view["casts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|cast| cast["id"] == *id)
        .expect("the exact cast is visible in the authorized history")
}

fn assert_object_rejection((status, reply): (StatusCode, Value)) {
    assert_eq!(status, 409, "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "La forma oggetto richiede un solo bersaglio e un esito compatibile con il lancio registrato."
    );
}

struct CompletionTest<'a> {
    ending: &'a str,
    caster: Uuid,
    recipient: Uuid,
    creature: Uuid,
    effect: &'a Value,
    independent: Uuid,
    suppression: Option<&'a Value>,
}

async fn check_completion(db: &PgPool, table: &Table, test: CompletionTest<'_>) {
    let caster_path = format!("/characters/{}/effects", test.caster);
    let target_path = format!("/characters/{}/effects", test.recipient);
    let view = read_dm(table, &caster_path).await;
    let focus = &view["concentration"]["id"];
    let hours = if test.ending == "completeExtended" {
        2
    } else {
        1
    };
    let rounds_required = hours * 600;
    assert_eq!(
        view["concentration"]["formCompletion"],
        json!({"amount":hours,"unit":"hour","rounds":rounds_required})
    );
    assert!(view["concentration"]["duration"].is_null());
    let owner = table
        .request(&table.player, Method::GET, &caster_path, None)
        .await
        .1;
    assert!(owner["concentration"]["formCompletion"].is_null());
    let command = |view: &Value, operation| {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],"expectedRevision":view["revision"],"operation":operation,
        })
    };
    let completion = |rounds, confirmed| {
        json!({"kind":"completeFormConcentration","concentrationId":focus,
        "maintainedRounds":rounds,"confirmedAtTable":confirmed})
    };
    for (actor, view, rounds, confirmed, expected) in [
        (&table.player, &owner, rounds_required, true, 403),
        (&table.dm, &view, rounds_required, false, 400),
        (&table.dm, &view, rounds_required - 1, true, 400),
    ] {
        let input = command(view, completion(rounds, confirmed));
        let (status, error) = table
            .request(actor, Method::POST, &caster_path, Some(&input))
            .await;
        assert_eq!(status, expected, "{error}");
    }
    if test.ending == "completeCancelled" {
        effect_command(
            table,
            &caster_path,
            json!({"kind":"requestConcentrationCheck",
            "concentrationId":focus,"dc":10,"circumstance":"Prova ambientale della forma"}),
        )
        .await;
        let (_, canceled) = table
            .request(
                &table.player,
                Method::POST,
                &caster_path,
                Some(&command(
                    &owner,
                    json!({"kind":"endConcentration","concentrationId":focus}),
                )),
            )
            .await;
        assert!(canceled["eventId"].is_string(), "{canceled}");
        let current = read_dm(table, &caster_path).await;
        let (status, error) = table
            .request(
                &table.dm,
                Method::POST,
                &caster_path,
                Some(&command(&current, completion(600, true))),
            )
            .await;
        assert_eq!(status, 409, "{error}");
        assert_eq!(
            read_dm(table, "/narrative/rolls?pending=true").await["items"],
            json!([])
        );
        let target = read_dm(table, &target_path).await;
        assert!(target["transformation"].is_null());
        assert_eq!(target["effects"][0]["id"], json!(test.independent));
        return;
    }
    if let Some(source) = test.suppression {
        effect_command(
            table,
            &target_path,
            json!({"kind":"setSuppression","sourceId":source,
            "target":effect_target(test.effect),"enabled":true}),
        )
        .await;
        let roll = effect_command(
            table,
            &caster_path,
            json!({"kind":"requestConcentrationCheck",
            "concentrationId":focus,"dc":10,"circumstance":"Prova ambientale della forma"}),
        )
        .await;
        let (_, blocked) = table
            .request(
                &table.dm,
                Method::POST,
                &caster_path,
                Some(&command(&view, completion(600, true))),
            )
            .await;
        assert!(
            blocked["error"]["message"]
                .as_str()
                .unwrap()
                .contains("prove di concentrazione"),
            "{blocked}"
        );
        let target_roll = format!(
            "/narrative/rolls/{}/{}",
            roll["rollId"].as_str().unwrap(),
            test.caster
        );
        let (status, saved) = table.request(&table.player, Method::PUT, &target_roll, Some(&json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":owner["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":20,
        }))).await;
        assert_eq!(status, 200, "{saved}");
        sqlx::query("UPDATE grimoria.character_concentrations SET started_at=now()-INTERVAL '2 hours' WHERE id=$1")
            .bind(serde_json::from_value::<Uuid>(focus.clone()).unwrap()).execute(db).await.unwrap();
        let suspended = read_dm(table, &target_path).await;
        assert_eq!(suspended["transformation"]["suppressed"], true);
        assert!(suspended["transformation"]["untilDispelled"].is_null());
        assert_eq!(
            read_dm(table, &caster_path).await["concentration"]["id"],
            *focus
        );
    }

    let view = read_dm(table, &caster_path).await;
    let input = command(&view, completion(rounds_required, true));
    let attempt = table.request(&table.dm, Method::POST, &caster_path, Some(&input));
    let (status, receipt) = match test.ending {
        "completeClassic" => {
            let second = actor(db).await;
            sqlx::query(
                "INSERT INTO grimoria.memberships (campaign_id,account_id,role) VALUES($1,$2,'dm')",
            )
            .bind(table.campaign)
            .bind(second.id)
            .execute(db)
            .await
            .unwrap();
            let (status, second_view) = table
                .request(&second, Method::GET, &caster_path, None)
                .await;
            assert_eq!(status, 200, "{second_view}");
            let second_input = command(&second_view, completion(600, true));
            let (first, second_result) = tokio::join!(
                attempt,
                table.request(&second, Method::POST, &caster_path, Some(&second_input))
            );
            let (winner, winning_input, won, loser, lost) = if first.0 == 200 {
                (&table.dm, &input, first, &second, second_result)
            } else {
                (&second, &second_input, second_result, &table.dm, first)
            };
            assert_eq!(won.0, 200, "{won:?}");
            assert_eq!(lost.0, 409, "{lost:?}");
            assert_eq!(lost.1["error"]["code"], "revision_conflict");
            assert_eq!(
                table
                    .request(winner, Method::POST, &caster_path, Some(winning_input))
                    .await,
                won
            );

            let (status, refreshed) = table.request(loser, Method::GET, &caster_path, None).await;
            assert_eq!(status, 200, "{refreshed}");
            let (status, stale_focus) = table
                .request(
                    loser,
                    Method::POST,
                    &caster_path,
                    Some(&command(&refreshed, completion(600, true))),
                )
                .await;
            assert_eq!(status, 409, "{stale_focus}");
            assert_eq!(stale_focus["error"]["code"], "concentration_changed");
            won
        }
        "completeInterrupt"
        | "completeFatalDamageFirst"
        | "completeDowningDamageFirst"
        | "completeStabilizeFirst" => {
            let hp = format!("/characters/{}/hp", test.caster);
            let downing = test.ending == "completeDowningDamageFirst";
            // The caster starts with 15 HP and 2 temporary HP. Damage of 17
            // incapacitates without setting the lifecycle to death pending.
            let amount = if downing { 17 } else { 100 };
            let damage_input = command(&read_dm(table, &hp).await, damage(amount));
            let hit = table.request(&table.dm, Method::POST, &hp, Some(&damage_input));
            let (completed, hit) = match test.ending {
                "completeFatalDamageFirst" | "completeDowningDamageFirst" => {
                    let hit = hit.await;
                    assert_eq!(hit.0, 200, "{hit:?}");
                    (attempt.await, hit)
                }
                "completeStabilizeFirst" => {
                    let completed = attempt.await;
                    assert_eq!(completed.0, 200, "{completed:?}");
                    (completed, hit.await)
                }
                "completeInterrupt" => tokio::join!(attempt, hit),
                _ => unreachable!(),
            };
            let rejected = if hit.0 == 200 {
                let (life, status, code, refreshed_status, refreshed_code) = if downing {
                    (
                        "dying",
                        409,
                        "revision_conflict",
                        409,
                        "concentration_changed",
                    )
                } else {
                    ("pending", 403, "forbidden", 403, "forbidden")
                };
                assert_eq!(hit.1["life"]["state"], life);
                assert_eq!(completed.0, status, "{completed:?}");
                assert_eq!(completed.1["error"]["code"], code);
                assert!(completed.1.get("revision").is_none());
                assert!(completed.1.get("effectId").is_none());
                assert_eq!(
                    table
                        .request(&table.dm, Method::POST, &hp, Some(&damage_input))
                        .await,
                    hit
                );
                let refreshed = read_dm(table, &caster_path).await;
                let (status, rejected) = table
                    .request(
                        &table.dm,
                        Method::POST,
                        &caster_path,
                        Some(&command(&refreshed, completion(rounds_required, true))),
                    )
                    .await;
                assert_eq!(status, refreshed_status, "{rejected}");
                assert_eq!(rejected["error"]["code"], refreshed_code);

                assert!(read_dm(table, &target_path).await["transformation"].is_null());
                &input
            } else {
                assert_eq!(hit.0, 409, "{hit:?}");
                assert_eq!(hit.1["error"]["code"], "revision_conflict");
                assert_eq!(completed.0, 200, "{completed:?}");
                assert_eq!(completed.1["effectId"], *test.effect);
                let current_hp = read_dm(table, &hp).await;
                assert_eq!(
                    current_hp["hitPoints"],
                    json!({"current":15,"maximum":24,"temporary":2})
                );
                let applied_damage = effect_command(table, &hp, damage(amount)).await;
                assert_eq!(applied_damage["life"]["state"], "pending");
                assert_eq!(
                    table
                        .request(&table.dm, Method::POST, &caster_path, Some(&input))
                        .await,
                    completed
                );
                let target = read_dm(table, &target_path).await;
                assert_eq!(target["transformation"]["effectId"], *test.effect);
                assert_eq!(target["transformation"]["untilDispelled"], true);
                &damage_input
            };
            assert!(read_dm(table, &caster_path).await["concentration"].is_null());
            let rejected_id: Uuid = serde_json::from_value(rejected["commandId"].clone()).unwrap();
            let untouched: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT FROM grimoria.game_command_receipts WHERE campaign_id=$1 AND command_id=$2)
                    AND NOT EXISTS (SELECT FROM grimoria.game_events WHERE campaign_id=$1 AND command_id=$2)",
            ).bind(table.campaign).bind(rejected_id).fetch_one(db).await.unwrap();
            assert!(
                untouched,
                "Il comando respinto non produce ricevute o eventi."
            );
            let (completions, endings): (i64, Vec<String>) = sqlx::query_as(
                "SELECT count(*) FILTER (WHERE kind='character.form_concentration_completed'),
                    COALESCE(array_agg(after_state->>'reason') FILTER (
                        WHERE kind='character.concentration_ended' AND before_state->>'concentrationId'=$2
                    ), ARRAY[]::text[])
                 FROM grimoria.game_events WHERE campaign_id=$1",
            )
            .bind(table.campaign)
            .bind(focus.as_str().unwrap())
            .fetch_one(db)
            .await
            .unwrap();
            let stabilized = completed.0 == 200;
            assert_eq!(completions, i64::from(stabilized));
            assert_eq!(
                endings,
                [if stabilized {
                    "maintainedDuration"
                } else {
                    "incapacitated"
                }]
            );
            return;
        }
        _ => {
            let completed = attempt.await;
            assert_eq!(
                table
                    .request(&table.dm, Method::POST, &caster_path, Some(&input))
                    .await,
                completed
            );
            completed
        }
    };
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(receipt["effectId"], *test.effect);
    assert!(read_dm(table, &caster_path).await["concentration"].is_null());
    let event_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.game_events WHERE campaign_id=$1 AND kind='character.form_concentration_completed'"
    ).bind(table.campaign).fetch_one(db).await.unwrap();
    assert_eq!(event_count, 1);
    if test.ending == "completeCreature" {
        let combat = read_dm(table, "/combat").await;
        let target = &combat["active"]["participants"][0];
        assert_eq!(target["transformation"]["effectId"], *test.effect);
        assert_eq!(target["transformation"]["untilDispelled"], true);
        fight_command(
            table,
            "endEffect",
            json!({"participantId":test.creature,"effectId":test.effect}),
        )
        .await;
        let combat = read_dm(table, "/combat").await;
        let target = &combat["active"]["participants"][0];
        assert!(target["transformation"].is_null());
        assert_eq!(target["effects"][0]["id"], json!(test.independent));
        return;
    }

    let target = read_dm(table, &target_path).await;
    assert_eq!(target["transformation"]["untilDispelled"], true);
    let applied = target["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *test.effect)
        .unwrap();
    assert_eq!(applied["concentration"], false);
    let hp = format!("/characters/{}/hp", test.recipient);
    if let Some(source) = test.suppression {
        assert_eq!(target["transformation"]["suppressed"], true);
        effect_command(
            table,
            &target_path,
            json!({"kind":"setSuppression","sourceId":source,
            "target":effect_target(test.effect),"enabled":false}),
        )
        .await;
        effect_command(table, &hp, damage(8)).await;
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":12,"maximum":24,"temporary":0})
        );
        let down = effect_command(table, &hp, damage(12)).await;
        assert_eq!(down["life"]["state"], "dying");
        assert_eq!(
            read_dm(table, &target_path).await["transformation"]["effectId"],
            *test.effect
        );
        effect_command(
            table,
            &hp,
            json!({"kind":"correctDeathSaves","successes":0,"failures":2,"stable":false}),
        )
        .await;
        let dead = effect_command(
            table,
            &hp,
            json!({"kind":"deathSave","natural":5,"total":5}),
        )
        .await;
        assert_eq!(dead["life"]["state"], "pending");
    } else if test.ending == "completeExtended" {
        effect_command(
            table,
            &target_path,
            json!({"kind":"end","effectId":test.effect}),
        )
        .await;
    } else if test.ending == "completeDeclared" {
        let route = format!("/characters/{}/death", test.recipient);
        let (status, response) = table
            .request(
                &table.dm,
                Method::POST,
                &route,
                Some(&json!({"action":"declare","revision":target["revision"]})),
            )
            .await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":12,"maximum":24,"temporary":0})
        );
    } else {
        effect_command(table, &hp, damage(13)).await;
        assert_eq!(read_dm(table, &hp).await["hitPoints"]["current"], 9);
    }
    let ended = read_dm(table, &target_path).await;
    assert!(ended["transformation"].is_null());
    assert_eq!(ended["effects"][0]["id"], json!(test.independent));
}

async fn check_suppressed_character(
    table: &Table,
    character: Uuid,
    caster: Uuid,
    field_caster: Uuid,
    effect: &Value,
    source: &Value,
    health: &str,
) {
    let classic = health == "formWithOverflow";
    let effects = format!("/characters/{character}/effects");
    let hp = format!("/characters/{character}/hp");
    let suppress = |enabled| {
        json!({"kind":"setSuppression","sourceId":source,
        "target":effect_target(effect),"enabled":enabled})
    };

    effect_command(table, &hp, damage(3)).await;
    assert_eq!(
        read_dm(table, &hp).await["hitPoints"],
        if classic {
            json!({"current":7,"maximum":8,"temporary":0})
        } else {
            json!({"current":12,"maximum":24,"temporary":5})
        }
    );
    effect_command(table, &effects, suppress(true)).await;
    let suspended = read_dm(table, &effects).await;
    assert_eq!(suspended["transformation"]["suppressed"], true);
    assert_eq!(suspended["transformation"]["effectId"], *effect);
    assert_eq!(suspended["transformation"]["blocksCasting"], false);
    assert_eq!(suspended["transformation"]["equipment"], "retained");
    assert_eq!(
        read_dm(table, &hp).await["hitPoints"],
        json!({"current":12,"maximum":24,"temporary":0})
    );
    effect_command(table, &hp, damage(2)).await;
    assert_eq!(read_dm(table, &hp).await["hitPoints"]["current"], 10);

    if classic {
        effect_command(
            table,
            &format!("/characters/{field_caster}/effects"),
            json!({"kind":"endConcentration","concentrationId":source}),
        )
        .await;
    } else {
        effect_command(table, &effects, suppress(false)).await;
    }
    let resumed = read_dm(table, &effects).await;
    assert_eq!(resumed["transformation"]["effectId"], *effect);
    assert_eq!(resumed["transformation"]["blocksCasting"], true);
    assert!(resumed["transformation"].get("suppressed").is_none());
    if classic {
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":7,"maximum":8,"temporary":0})
        );
        effect_command(table, &hp, damage(8)).await;
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":9,"maximum":24,"temporary":0})
        );
    } else {
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":10,"maximum":24,"temporary":5})
        );
        effect_command(table, &effects, suppress(true)).await;
        effect_command(
            table,
            &hp,
            json!({"kind":"grantTemporary","amount":4,"replace":true}),
        )
        .await;
        effect_command(table, &effects, suppress(false)).await;
        assert_eq!(read_dm(table, &hp).await["hitPoints"]["temporary"], 4);
        effect_command(table, &effects, suppress(true)).await;
        let parent = format!("/characters/{caster}/effects");
        let active = read_dm(table, &parent).await;
        effect_command(
            table,
            &parent,
            json!({"kind":"endConcentration","concentrationId":active["concentration"]["id"]}),
        )
        .await;
        assert_eq!(
            read_dm(table, &hp).await["hitPoints"],
            json!({"current":10,"maximum":24,"temporary":4})
        );
    }
    let reverted = read_dm(table, &effects).await;
    assert!(reverted["transformation"].is_null());
    assert_eq!(reverted["effects"].as_array().unwrap().len(), 1);
}

async fn check_suppressed_creature(table: &Table, creature: Uuid, effect: &Value, source: &Value) {
    let suppress = |enabled| {
        json!({"participantId":creature,"sourceId":source,
        "target":effect_target(effect),"enabled":enabled})
    };
    let hurt = |amount| json!({"participantId":creature,"operation":damage(amount)});
    fight_command(table, "creatureHp", hurt(3)).await;
    fight_command(table, "magicSuppression", suppress(true)).await;
    let suspended = &read_dm(table, "/combat").await["active"]["participants"][0];
    assert_eq!(suspended["id"], creature.to_string());
    assert_eq!(suspended["hp"], 12);
    assert_eq!(suspended["armorClass"], 11);
    assert_eq!(suspended["statBlock"]["type"], "humanoid");
    assert_eq!(suspended["transformation"]["suppressed"], true);
    assert!(suspended.get("formOriginalBlock").is_none());
    fight_command(table, "creatureHp", hurt(2)).await;
    fight_command(table, "magicSuppression", suppress(false)).await;
    let resumed = &read_dm(table, "/combat").await["active"]["participants"][0];
    assert_eq!(resumed["id"], creature.to_string());
    assert_eq!(resumed["hp"], 7);
    assert_eq!(resumed["armorClass"], 13);
    assert_eq!(resumed["statBlock"]["type"], "beast");
    assert_eq!(resumed["transformation"]["effectId"], *effect);
    fight_command(table, "creatureHp", hurt(8)).await;
    let ended = &read_dm(table, "/combat").await["active"]["participants"][0];
    assert_eq!(ended["id"], creature.to_string());
    assert_eq!(ended["hp"], 9);
    assert_eq!(ended["armorClass"], 11);
    assert!(ended["transformation"].is_null());
}

async fn saved_creature_state(db: &PgPool, encounter: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT state->'participants'->0 FROM grimoria.combat_encounters WHERE id=$1",
    )
    .bind(encounter)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn damage_mythic_creature(
    db: &PgPool,
    table: &Table,
    encounter: Uuid,
    creature: Uuid,
    amount: u32,
    expected_hp: u32,
    expected_phase: Option<&str>,
) -> Value {
    let before = saved_creature_state(db, encounter).await;
    let (status, combat) = table.request(&table.dm, Method::GET, "/combat", None).await;
    assert_eq!(status, 200, "{combat}");
    let mut input = json!({"protocolVersion":1,"encounterId":encounter,
        "expectedSessionId":table.session,"expectedRevision":combat["active"]["revision"],
        "expectedMembershipEpoch":combat["membershipEpoch"],"kind":"creatureHp",
        "payload":{"participantId":creature,"operation":{"kind":"damage","basis":"final",
            "parts":[{"type":"generic","amount":amount}]}}});
    let (status, preview) = table
        .request(&table.dm, Method::POST, "/combat/preview", Some(&input))
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["resolution"]["after"]["current"], expected_hp);
    assert_eq!(preview["phase"]["name"].as_str(), expected_phase);
    assert_eq!(saved_creature_state(db, encounter).await, before);
    input["commandId"] = json!(Uuid::new_v4());
    let (status, receipt) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&input))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&input))
            .await,
        (status, receipt)
    );
    let after = saved_creature_state(db, encounter).await;
    assert_eq!(after["id"], creature.to_string());
    assert_eq!(after["hp"], expected_hp);
    after
}

async fn check_mythic_creature(
    db: &PgPool,
    table: &Table,
    encounter: Uuid,
    creature: Uuid,
    hit_points: &str,
) {
    let before = saved_creature_state(db, encounter).await;
    assert_eq!(before["armorClass"], 13);
    assert_eq!(before["statBlock"]["traits"][0]["name"], "Fase della forma");
    assert!(before.get("creatureActionState").is_none());
    let personal = &before["formOriginalBlock"]["creatureActionState"];
    assert_eq!(personal["recharge"]["spark"]["spent"], 1);
    assert_eq!(personal["recharge"]["flash"]["spent"], 1);
    let finishing_damage = if hit_points == "formWithOverflow" {
        let stayed = damage_mythic_creature(
            db,
            table,
            encounter,
            creature,
            13,
            6,
            Some("Fase della forma"),
        )
        .await;
        assert_eq!(stayed["statBlock"]["type"], "beast");
        assert_eq!(stayed["creatureActionState"]["phaseUsed"], true);
        assert!(stayed["transformation"].is_object());
        assert_eq!(stayed["transformation"]["original"]["current"], 12);
        assert_eq!(
            stayed["formOriginalBlock"]["creatureActionState"],
            *personal
        );
        18
    } else {
        assert_eq!(before["hp"], 12);
        assert_eq!(before["temporaryHp"], 8);
        assert_eq!(before["statBlock"]["type"], "humanoid");
        assert_eq!(before["statBlock"]["hitDice"], json!({"count":3,"sides":8}));
        20
    };
    let reverted = damage_mythic_creature(
        db,
        table,
        encounter,
        creature,
        finishing_damage,
        17,
        Some("Fase originale"),
    )
    .await;
    assert_eq!(reverted["statBlock"]["type"], "humanoid");
    assert_eq!(reverted["armorClass"], 11);
    assert_eq!(reverted["temporaryHp"], 0);
    assert_eq!(reverted["creatureActionState"]["phaseUsed"], true);
    assert_eq!(
        reverted["creatureActionState"]["recharge"]["spark"]["spent"],
        1
    );
    assert!(
        reverted["creatureActionState"]["recharge"]
            .get("flash")
            .is_none()
    );
    assert!(reverted.get("transformation").is_none());
    assert_eq!(reverted["ruleEffects"].as_array().unwrap().len(), 1);
    damage_mythic_creature(db, table, encounter, creature, 17, 0, None).await;
    for (kind, payload) in [
        (
            "creatureAction",
            json!({"participantId":creature,"operation":"recover","rest":"short"}),
        ),
        (
            "creatureHp",
            json!({"participantId":creature,"operation":{"kind":"heal","amount":5}}),
        ),
    ] {
        let (_, combat) = table.request(&table.dm, Method::GET, "/combat", None).await;
        let command = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"encounterId":encounter,
            "expectedSessionId":table.session,"expectedRevision":combat["active"]["revision"],
            "expectedMembershipEpoch":combat["membershipEpoch"],"kind":kind,"payload":payload});
        let (status, receipt) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&command))
            .await;
        assert_eq!(status, 200, "{receipt}");
    }
    damage_mythic_creature(
        db,
        table,
        encounter,
        creature,
        5,
        17,
        Some("Fase originale"),
    )
    .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn seen_shapes_reject_ineligible_profiles_before_paying(db: PgPool) {
    acquired_shape(db, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn known_shapes_persist_and_change_only_after_long_rest(db: PgPool) {
    acquired_shape(db, true).await;
}

async fn acquired_shape(db: PgPool, revised: bool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let character = table.character(&db, &table.player, 12).await;
    let class = "class.phb-2024.fixture-naturalist";
    let feature = "feature.phb-2024.fixture-embodiment";
    let resource = "resource.phb-2024.fixture-uses";
    let walking = "creature.phb-2024.fixture-walker";
    let flying = "creature.phb-2024.fixture-flyer";
    let other = "creature.phb-2024.fixture-other";
    let exception = "feature.phb-2024.fixture-beast-components";
    let arch = "feature.phb-2024.fixture-free-components";
    let alternate = "feature.phb-2024.fixture-alternate-transformation";
    let voice_hands = "spell.phb-2024.fixture-voice-hands";
    let ordinary = "spell.phb-2024.fixture-ordinary-component";
    let priced = "spell.phb-2024.fixture-valued-component";
    let consumed = "spell.phb-2024.fixture-consumed-component";
    let shape = reference(feature, 1);
    let class_ref = reference(class, 1);
    let resource_ref = reference(resource, 1);
    let walking_ref = reference(walking, 1);
    let flying_ref = reference(flying, 1);
    let other_ref = reference(other, 1);

    let edition = if revised { "2024" } else { "2014" };
    catalog
        .entry(
            &db,
            class,
            "class",
            1,
            json!({"spellcasting":{"ability":"wis",
        "castPolicy":{"version":1,"edition":edition,"ritual":"none","focusTags":[]}}}),
            true,
        )
        .await;
    catalog
        .entry(&db, resource, "resource", 1, json!({"unit":"uses"}), true)
        .await;
    let mut limits = json!({"at":2,"maximumChallenge":0.25,"prohibits":["fly"]});
    if revised {
        limits["knownForms"] = json!(1);
    }
    catalog.entry(&db,feature,"feature",1,json!({"transformation":{
            "version":1,"hitPoints":if revised {"levelTemporary"} else {"formWithOverflow"},
            "retain":["alignment","mentalAbilities","skillAndSaveProficiencies"],
            "equipment":"chosen","creatureType":"beast","blocksCasting":true,"endsOnIncapacitated":revised,
            "activation":{
                "class":{"target":class},"resource":{"target":resource},
                "action":if revised {"bonusAction"} else {"action"},
                "learning":if revised {"known"} else {"seen"},"levels":[limits]
            }
        }}),true).await;
    catalog
        .entry(&db, alternate, "feature", 1, json!({}), true)
        .await;
    let mut permission = json!({"version":1,"kind":if revised {"beastCasting2024"} else {"beastCasting2014"},
        "form":{"target":feature}});
    if !revised {
        permission["class"] = json!({"target":class});
    }
    catalog
        .entry(
            &db,
            exception,
            "feature",
            1,
            json!({"castingException":permission}),
            true,
        )
        .await;
    if !revised {
        catalog
            .entry(
                &db,
                arch,
                "feature",
                1,
                json!({"castingException":{"version":1,"kind":"ignoreOrdinaryComponents",
            "class":{"target":class},"form":{"target":feature}}}),
                true,
            )
            .await;
        catalog.pin(&db, &table, character, arch, 1).await;
    }
    for (owner, key, target) in [
        (exception, "/castingException/form/target", feature),
        (exception, "/castingException/class/target", class),
        (arch, "/castingException/form/target", feature),
        (arch, "/castingException/class/target", class),
    ] {
        if revised && (key.ends_with("class/target") || owner == arch) {
            continue;
        }
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,$3,$1,$4)")
            .bind(catalog.release).bind(owner).bind(key).bind(target).execute(&db).await.unwrap();
    }
    for (spell, material) in [
        (voice_hands, Value::Null),
        (ordinary, json!({"description":"Filo sintetico"})),
        (
            priced,
            json!({"description":"Scaglia sintetica","cost":{"amount":10,"currency":{"target":"currency.fixture.token"}}}),
        ),
        (
            consumed,
            json!({"description":"Foglio sintetico","consumed":true}),
        ),
    ] {
        let mut components = json!({"verbal":true,"somatic":true});
        if !material.is_null() {
            components["material"] = material;
        }
        catalog
            .entry(
                &db,
                spell,
                "spell",
                1,
                json!({"level":0,"castingTime":{"amount":1,"unit":"action"},
            "components":components,"range":{"kind":"self"},"duration":{"kind":"instantaneous"}}),
                true,
            )
            .await;
        catalog.pin(&db, &table, character, spell, 1).await;
    }
    for (creature, mode) in [(walking, "walk"), (flying, "fly"), (other, "swim")] {
        catalog
            .entry(
                &db,
                creature,
                "creature",
                1,
                json!({"statBlock":{
                    "type":"beast","challenge":0.25,"size":"small","armorClass":13,"hitPoints":9,
                    "abilities":{"str":8,"dex":16,"con":12,"int":4,"wis":13,"cha":8},
                    "movement":[{"mode":mode,"feet":45}]
                }}),
                true,
            )
            .await;
    }
    for id in [class, feature, resource, exception, alternate] {
        catalog.pin(&db, &table, character, id, 1).await;
    }
    let uses = Uuid::new_v4();
    let track = format!("{class}@official.phb-2024@1.3.0@1/spell-cantrips");
    let cantrips = [voice_hands, ordinary, priced, consumed].map(|id| reference(id, 1));
    let grants = |extra: &str| {
        json!([{"benefit":{"kind":"entry","entry":shape}},
        {"benefit":{"kind":"entry","entry":reference(extra,1)}}])
    };
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[class_ref,class_ref]}))
            .bind(json!({"grants":grants(exception),"spellSelectionTracks":{(track):cantrips}}))
            .bind(json!({"resources":[{"id":uses,"kind":"class","key":resource,"reference":resource_ref,"current":2,"maximum":2}]}))
            .execute(&db).await.unwrap();
    let runtime = format!("/characters/{character}/runtime");
    let preview = async |spell, attestations| {
        let path = format!("/characters/{character}/magic/preview");
        let selection = json!({"spell":reference(spell,1),"source":class_ref,"mode":"cantrip","level":0,"attestations":attestations});
        let (status, result) = table
            .request(
                &table.player,
                Method::POST,
                &path,
                Some(&json!({"selection":selection})),
            )
            .await;
        assert_eq!(status, 200, "{result}");
        result
    };
    let physical = json!({"voice":true,"hands":true,"material":true});
    assert_eq!(
        preview(
            voice_hands,
            json!({"voice":true,"hands":true,"wildShape":true})
        )
        .await["ready"],
        true
    );
    let (status, dm) = table.request(&table.dm, Method::GET, &runtime, None).await;
    assert_eq!(status, 200, "{dm}");
    assert_eq!(dm["transformations"][0]["classLevel"], 2);
    let command = |view: &Value, operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedRevision":view["revision"],"expectedSessionId":table.session,
            "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
    };
    let (status, options) = table
        .request(
            &table.dm,
            Method::POST,
            &format!("{runtime}/forms"),
            Some(&json!({"reference":shape})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    assert!(
        options["forms"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["form"] != flying_ref)
    );
    let activate = |form: &Value| {
        json!({"kind":"activateForm","input":{"reference":shape,
             "expectedTurn":null,"confirmedAtTable":true,"seen":true,
             "selection":if revised {json!({"form":form,"temporaryChoice":"replace"})} else {json!({"form":form})}}})
    };
    let (status, response) = table
        .request(
            &table.dm,
            Method::POST,
            &runtime,
            Some(&command(&dm, activate(&flying_ref))),
        )
        .await;
    assert_eq!(status, 409, "{response}");
    let mut actor = &table.dm;
    if revised {
        let input = command(
            &dm,
            json!({"kind":"learnForms","reference":shape,"forms":[walking_ref]}),
        );
        let (status, response) = table
            .request(&table.dm, Method::POST, &runtime, Some(&input))
            .await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &runtime, Some(&input))
                .await
                .1,
            response
        );
        let (_, updated) = table.request(&table.dm, Method::GET, &runtime, None).await;
        let (status, response) = table
            .request(
                &table.dm,
                Method::POST,
                &runtime,
                Some(&command(
                    &updated,
                    json!({"kind":"learnForms","reference":shape,"forms":[other_ref]}),
                )),
            )
            .await;
        assert_eq!(status, 409, "{response}");
        actor = &table.player;
    }
    let (_, runtime_view) = table.request(actor, Method::GET, &runtime, None).await;
    assert_eq!(runtime_view["resources"][0]["current"], 2);
    let input = command(&runtime_view, activate(&walking_ref));
    let (status, active) = table
        .request(actor, Method::POST, &runtime, Some(&input))
        .await;
    assert_eq!(status, 200, "{active}");
    assert_eq!(
        table
            .request(actor, Method::POST, &runtime, Some(&input))
            .await
            .1,
        active
    );
    let (_, current) = table.request(actor, Method::GET, &runtime, None).await;
    assert_eq!(current["resources"][0]["current"], 1);
    assert!(current["transformations"][0]["activeEffectId"].is_string());
    assert_eq!(preview(voice_hands, physical.clone()).await["ready"], true);
    assert_eq!(preview(ordinary, physical.clone()).await["ready"], revised);
    assert_eq!(preview(priced, physical.clone()).await["ready"], false);
    assert_eq!(preview(consumed, physical.clone()).await["ready"], false);
    assert_eq!(
        preview(voice_hands, json!({"hands":true})).await["ready"],
        false
    );
    sqlx::query("UPDATE grimoria.catalog_relations SET target_entry_id=$1 WHERE release_id=$2 AND entry_id=$3 AND kind='/castingException/form/target'")
        .bind(alternate).bind(catalog.release).bind(exception).execute(&db).await.unwrap();
    assert_eq!(
        preview(
            voice_hands,
            json!({"voice":true,"hands":true,"wildShape":true})
        )
        .await["ready"],
        false
    );
    sqlx::query("UPDATE grimoria.catalog_relations SET target_entry_id=$1 WHERE release_id=$2 AND entry_id=$3 AND kind='/castingException/form/target'")
        .bind(feature).bind(catalog.release).bind(exception).execute(&db).await.unwrap();
    if !revised {
        sqlx::query("UPDATE grimoria.character_sheets SET evaluation=jsonb_set(evaluation,'{grants}',$2) WHERE character_id=$1")
            .bind(character).bind(grants(arch)).execute(&db).await.unwrap();
        assert_eq!(preview(ordinary, json!({})).await["ready"], true);
        assert_eq!(preview(priced, physical.clone()).await["ready"], false);
    }
    let magic = format!("/characters/{character}/magic");
    let spell = reference(voice_hands, 1);
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":spell})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    let send = async |input: &Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &format!("{magic}/commands"),
                Some(input),
            )
            .await
    };
    let (status, intent) = send(&command(&options,json!({"kind":"prepare",
        "expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"],
        "selection":{"spell":spell,"source":class_ref,"mode":"cantrip","level":0,"attestations":physical}
    }))).await;
    assert_eq!(status, 200, "{intent}");
    let request = command(
        &options,
        json!({"kind":"confirm","intentId":intent["intentId"],"intentRevision":intent["intentRevision"]}),
    );
    let (status, cast) = send(&request).await;
    assert_eq!(status, 200, "{cast}");
    assert_eq!(cast["status"], "confirmed");
    assert_eq!(send(&request).await.1, cast);
    let (_, current) = table.request(actor, Method::GET, &runtime, None).await;
    let hp = format!("/characters/{character}/hp");
    let (_, health) = table.request(actor, Method::GET, &hp, None).await;
    assert_eq!(health["hitPoints"]["current"], if revised { 12 } else { 9 });
    let (status, departed) = table.request(actor,Method::POST,&runtime,Some(&command(&current,
            json!({"kind":"leaveForm","reference":shape,"expectedTurn":null,"confirmedAtTable":true})))).await;
    assert_eq!(status, 200, "{departed}");
    let (_, health) = table.request(actor, Method::GET, &hp, None).await;
    assert_eq!(
        health["hitPoints"],
        json!({"current":12,"maximum":24,"temporary":2})
    );
    if revised {
        let declaration = table.declaration(&[character], "long").await;
        let (status, rested) = table
            .request(&table.dm, Method::POST, "/rests", Some(&declaration))
            .await;
        assert_eq!(status, 200, "{rested}");
        let (_, runtime_view) = table.request(&table.dm, Method::GET, &runtime, None).await;
        let replacement = command(
            &runtime_view,
            json!({"kind":"learnForms","reference":shape,"forms":[other_ref]}),
        );
        let (status, changed) = table
            .request(&table.dm, Method::POST, &runtime, Some(&replacement))
            .await;
        assert_eq!(status, 200, "{changed}");
        let (_, updated) = table
            .request(&table.player, Method::GET, &runtime, None)
            .await;
        assert_eq!(updated["transformations"][0]["forms"][0]["form"], other_ref);
        assert_eq!(
            table
                .request(
                    &table.player,
                    Method::POST,
                    &runtime,
                    Some(&command(&updated, activate(&walking_ref)))
                )
                .await
                .0,
            409
        );
        sqlx::query(
            "UPDATE grimoria.memberships SET revoked_at=clock_timestamp()
            WHERE campaign_id=$1 AND account_id=$2",
        )
        .bind(table.campaign)
        .bind(table.player.id)
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(
            table
                .request(
                    &table.player,
                    Method::POST,
                    &runtime,
                    Some(&command(&updated, activate(&other_ref)))
                )
                .await
                .0,
            404
        );
    }
}
