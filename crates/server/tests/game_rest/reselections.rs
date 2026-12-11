use super::{
    magic_suppression::{cast_field, effect_command, fight_command},
    *,
};

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn caster_changes_seen_form_with_a_cap_on_remaining_hp(db: PgPool) {
    exercise(db, "capCurrent", false, None).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn group_changes_keep_independent_originals_and_grant_new_classic_bodies(db: PgPool) {
    exercise(db, "newForm", true, None).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn group_changes_retain_temporary_hp_without_regrant_or_ending_at_zero(db: PgPool) {
    exercise(db, "unchanged", true, None).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn both_antimagic_profiles_block_ordinary_reselection_and_roll_back_the_action(db: PgPool) {
    exercise(db, "newForm", true, Some(SpellOrigin::Ordinary)).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn both_antimagic_profiles_exempt_an_ongoing_artifact_spell_using_an_ordinary_action(
    db: PgPool,
) {
    exercise(db, "newForm", true, Some(SpellOrigin::Artifact)).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn only_the_magic_action_block_stops_an_exempt_artifact_spell_from_changing_form(db: PgPool) {
    exercise(db, "unchanged", true, Some(SpellOrigin::Artifact)).await;
}

#[derive(Clone, Copy)]
enum SpellOrigin {
    Ordinary,
    Artifact,
}

const FIELDS: [(&str, bool); 2] = [
    ("spell.form-test.zone-classic", true),
    ("spell.form-test.zone-modern", false),
];

async fn exercise(db: PgPool, policy: &str, group: bool, suppression: Option<SpellOrigin>) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 15).await;
    let other = table.character(&db, &table.other, 12).await;
    let (encounter, creature) = (Uuid::new_v4(), Uuid::new_v4());
    let class = "class.form-test.fixture-body-caster";
    let spell = "spell.form-test.fixture-body-changes";
    let normal = "creature.form-test.fixture-body-initial";
    let bigger = "creature.form-test.fixture-body-bigger";
    let denied = "creature.form-test.fixture-body-denied";
    let cl = reference(class, 1);
    let sr = reference(spell, 1);
    let initial = reference(normal, 1);
    let replacement = reference(bigger, 1);
    let temporary = policy == "unchanged";
    let artifact = matches!(suppression, Some(SpellOrigin::Artifact));
    let item_entry = "magic-item.form-test.fixture-artifact";
    let item_data = json!({"rarity":"artifact","itemCasting":[{
        "version":1,"target":spell,"edition":"2024","baseLevel":1,"maxLevel":1,
        "baseCharges":0,"chargesPerLevel":0,"consumeItem":false,"requiresEquipped":false,
        "requiresAttuned":false,"components":"none","abilitySource":"wielder"
    }]});

    let mut definition = json!({
        "version":1,"hitPoints":if temporary {"retainedTemporary"} else {"formWithOverflow"},
        "retain":["mentalAbilities","alignment"],
        "equipment":"melded","blocksSpeech":true,"blocksCasting":true,
        "reselection":{"action":if temporary {"magicAction"} else {"action"},
            "targets":if group {"affected"} else {"caster"},"hitPoints":policy, "subsequentTurn":true}
    });
    if group {
        definition["creatureType"] = json!("beast");
        definition["targetSave"] = json!("willing");
        definition["criteria"] = json!({"maximumSize":"large","maximumChallenge":4});
    } else {
        definition["criteria"] = json!({"seen":true,"forbiddenTypes":["undead","construct"]});
    }
    let mut entries = vec![
        entry(
            class,
            "class",
            json!({
                "levels":[{"level":1}],
                "spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}
            }),
        ),
        entry(
            spell,
            "spell",
            json!({
                "level":1,"castingTime":{"amount":1,"unit":"action"},"school":"transmutation",
                "components":{},"duration":{"kind":"timed","amount":1,"unit":"minute","endsOn":["elapsed","concentration-lost"]},
                "concentration":true,"range":if group {json!({"kind":"distance","feet":30})} else {json!({"kind":"self"})},
                "transformation":definition
            }),
        ),
    ];
    for (id, hp, kind, size, cr) in [
        (normal, 8, "beast", "small", 1),
        (
            bigger,
            13,
            if group { "beast" } else { "dragon" },
            "large",
            3,
        ),
        (
            denied,
            40,
            if group { "beast" } else { "undead" },
            "huge",
            4,
        ),
    ] {
        entries.push(entry(
            id,
            "creature",
            json!({"statBlock":{
                "type":kind,"challenge":cr,"size":size,"armorClass":hp+5,"hitPoints":hp,
                "abilities":{"str":12,"dex":15,"con":12,"int":4,"wis":13,"cha":8},
                "movement":[{"mode":"walk","feet":30}]
            }}),
        ));
    }
    if suppression.is_some() {
        for (field, classic) in FIELDS {
            let scope = if classic {
                "spellAndOtherMagic"
            } else {
                "spell"
            };
            entries.push(entry(field,"spell",json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
                "range":{"kind":"self"},"components":{"verbal":true},"school":"abjuration",
                "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},"concentration":true,
                "magicSuppression":{"ongoingEffects":scope,"artifactOrDeityExemption":scope,"blocksMagicAction":!classic,"suppressesSummons":classic}})));
        }
    }
    if artifact {
        entries.push(entry(item_entry, "magic-item", item_data.clone()));
    }
    let release = install_pack(&db, &table, entries).await;
    for id in [class, spell] {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player.id).bind(caster)
            .bind(release).bind(id).execute(&db).await.unwrap();
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[cl]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@demo.form-test@1.0.0@1/spells-prepared"):[sr]}}))
        .bind(json!({"level":9,"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    let mut fields = Vec::new();
    if suppression.is_some() {
        for (field, classic) in FIELDS {
            let field_actor = actor(&db).await;
            sqlx::query("INSERT INTO grimoria.memberships (campaign_id,account_id,role) VALUES ($1,$2,'player')")
                .bind(table.campaign).bind(field_actor.id).execute(&db).await.unwrap();
            let character = table.character(&db, &field_actor, 18).await;
            for entry in [class, field] {
                sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                    VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
                    .bind(Uuid::new_v4()).bind(table.campaign).bind(field_actor.id).bind(character)
                    .bind(release).bind(entry).execute(&db).await.unwrap();
            }
            let field_slot = Uuid::new_v4();
            sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
                .bind(character).bind(json!({"classes":[cl]}))
                .bind(json!({"spellSelectionTracks":{format!("{class}@demo.form-test@1.0.0@1/spells-prepared"):[reference(field,1)]}}))
                .bind(json!({"resources":[{"id":field_slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
                .execute(&db).await.unwrap();
            let source = cast_field(
                &table,
                &field_actor,
                character,
                &reference(field, 1),
                &cl,
                field_slot,
                false,
            )
            .await;
            fields.push((source, classic));
        }
    }
    let item = Uuid::new_v4();
    if artifact {
        sqlx::query(
            "INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition)
                     VALUES ($1,$2,$3,1,$4)",
        )
        .bind(item)
        .bind(table.campaign)
        .bind(caster)
        .bind(
            json!({"name":"Artefatto di prova","reference":reference(item_entry,1),
                "mechanics":{"releaseId":release,"kind":"magic-item","data":item_data}}),
        )
        .execute(&db)
        .await
        .unwrap();
    }
    let running = group && !temporary;
    if group {
        let caster_participant = Uuid::new_v4();
        let other_row = Uuid::new_v4();
        let caster_row = Uuid::new_v4();
        let mut state = json!({
            "id":encounter,"title":"Più forme","notes":"","mode":"hidden","phase":"preparation",
            "round":0,"rows":[],"participants":[{
                "id":creature,"presentationId":Uuid::new_v4(),"name":"Originale","kind":"enemy",
                "hp":21,"maxHp":27,"temporaryHp":0,"armorClass":11,"speedFeet":30,
                "statBlock":{"type":"humanoid","armorClass":11,
                    "abilities":{"int":15,"wis":16,"cha":14}},"ruleEffects":[]
            }],"discovered":[],"cycle":0,"cursor":0,"frontier":0,"acted":[]
        });
        if running {
            let membership = table
                .request(
                    &table.player,
                    Method::GET,
                    &format!("/characters/{caster}/effects"),
                    None,
                )
                .await
                .1;
            state["participants"].as_array_mut().unwrap().push(json!({
                "id":caster_participant, "kind":"character","name":"Lanciatore",
                "characterId":caster,"account":table.player.id,"epoch":membership["membershipEpoch"]
            }));
            state["phase"] = json!("running");
            state["round"] = json!(1);
            state["currentRow"] = json!(caster_row);
            state["turnMembers"] = json!([caster_participant]);
            state["rows"] = json!([
                {"id":caster_row,"name":"Lanciatore","total":16,"members":[caster_participant]},
                {"id":other_row,"name":"Creatura","total":10,"members":[creature]}
            ]);
        }
        sqlx::query("INSERT INTO grimoria.combat_encounters (id,campaign_id,session_id,state) VALUES($1,$2,$3,$4)")
            .bind(encounter).bind(table.campaign).bind(table.session).bind(state)
            .execute(&db).await.unwrap();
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
    let option = opts["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| {
            if artifact {
                option["itemId"] == json!(item)
            } else {
                option["resourceId"] == json!(slot)
            }
        })
        .unwrap_or_else(|| panic!("Opzione di lancio assente. {opts}"));
    let target = if group {
        json!({"kind":"description","text":"Destinatari disponibili"})
    } else {
        json!({"kind":"self"})
    };
    let command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":operation})
    };
    let (status, prepared) = table.request(&table.player,Method::POST,&format!("{magic}/commands"),
        Some(&command(json!({"kind":"prepare","expectedTurn":opts["expectedTurn"],"expectedConcentrationId":null,"selection":{
            "spell":sr,"source":option["source"],"mode":option["mode"],"level":option["level"],
            "resourceId":option["resourceId"],"itemId":option["itemId"],"grantChoiceId":option["grantChoiceId"],"targets":[target],
            "turnPool":if running {Some("action")} else {None}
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
    if artifact {
        // The released item's origin must survive transfer out of the caster's inventory.
        sqlx::query("UPDATE grimoria.inventory_items SET character_id=$2 WHERE id=$1")
            .bind(item)
            .bind(other)
            .execute(&db)
            .await
            .unwrap();
    }
    let route = format!("/magic/{}/effects", cast["intentId"].as_str().unwrap());
    let forms_route = format!("{route}/forms");
    let primary = if group { other } else { caster };
    let before = get(&table, &route).await;
    assert_eq!(before["requiresSeenForm"], !group);
    assert_eq!(
        before["requiredOutcome"],
        if group { json!("willing") } else { Value::Null }
    );
    let listed = get(&table, &format!("{forms_route}?characterId={primary}")).await;
    assert_eq!(listed["forms"].as_array().unwrap().len(), 2);

    let apply = |panel: &Value, character: bool| {
        let mut data = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedSessionId":table.session,"expectedMembershipEpoch":panel["membershipEpoch"],
            "castRevision":panel["castRevision"],"expectedRevision":if character {
                panel["targets"].as_array().unwrap().iter().find(|row| row["characterId"]==json!(primary)).unwrap()["revision"].clone()
            } else {panel["creatures"][0]["expectedRevision"].clone()},
            "transformation":{"form":initial,"seen":!group}
        });
        if group {
            data["attestedOutcome"] = json!("willing");
        }
        if temporary {
            data["transformation"]["temporaryChoice"] = json!("replace");
        }
        if character {
            data["characterId"] = json!(primary);
        } else {
            data["encounterId"] = json!(encounter);
            data["participantId"] = json!(creature);
        }
        data
    };
    let mut bad = apply(&before, true);
    if group {
        bad["attestedOutcome"] = json!("failedSave");
    } else {
        bad["transformation"]["seen"] = json!(false);
    }
    assert!(
        table
            .request(&table.dm, Method::POST, &route, Some(&bad))
            .await
            .0
            .is_client_error()
    );
    let (status, applied) = table
        .request(&table.dm, Method::POST, &route, Some(&apply(&before, true)))
        .await;
    assert_eq!(status, 200, "{applied}");
    let applied_creature = if group {
        let current = get(&table, &route).await;
        let (status, result) = table
            .request(
                &table.dm,
                Method::POST,
                &route,
                Some(&apply(&current, false)),
            )
            .await;
        assert_eq!(status, 200, "{result}");
        result
    } else {
        Value::Null
    };

    let hp = format!("/characters/{primary}/hp");
    let hp_data = get(&table, &hp).await;
    let damage = |hp_data: &Value, amount| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":table.session,"expectedMembershipEpoch":hp_data["membershipEpoch"],
        "expectedRevision":hp_data["revision"],"operation":{"kind":"damage","basis":"final",
            "parts":[{"type":"generic","amount":amount}]}})
    };
    let (status, changed) = table
        .request(&table.dm, Method::POST, &hp, Some(&damage(&hp_data, 4)))
        .await;
    assert_eq!(status, 200, "{changed}");
    let after_damage = get(&table, &hp).await;
    if running {
        let same_turn = get(&table, &route).await;
        let row = same_turn["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(primary))
            .unwrap();
        let (status, error) = table.request(&table.dm, Method::POST, &forms_route, Some(&json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
            "expectedMembershipEpoch":same_turn["membershipEpoch"],"castRevision":same_turn["castRevision"],
            "expectedTurn":same_turn["formReselection"]["expectedTurn"],"forms":[{
                "recipient":{"kind":"character","characterId":primary,"expectedRevision":row["revision"]},
                "effectId":applied["effectId"],"expectedForm":initial,"transformation":{"form":replacement}
            }]
        }))).await;
        assert_eq!(status, 409, "{error}");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("turno successivo"),
            "{error}"
        );
        for _ in 0..2 {
            let combat = get(&table, "/combat").await;
            let (status, advanced) = table.request(&table.dm, Method::POST, "/combat/commands", Some(&json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
                "expectedMembershipEpoch":combat["membershipEpoch"],"encounterId":encounter,
                "expectedRevision":combat["active"]["revision"],"kind":"nextTurn","payload":{}
            }))).await;
            assert_eq!(status, 200, "{advanced}");
        }
        assert_eq!(used_action(&db, encounter).await, 0);
    }
    let panel = get(&table, &route).await;
    let row = panel["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(primary))
        .unwrap();
    assert_eq!(row["activeForm"]["effectId"], applied["effectId"]);
    let mut choices = vec![
        json!({"recipient":{"kind":"character","characterId":primary,"expectedRevision":row["revision"]},
        "effectId":applied["effectId"],"expectedForm":initial,"transformation":{"form":replacement,"seen":!group}}),
    ];
    if group {
        choices.push(json!({"recipient":{"kind":"creature","encounterId":encounter,"participantId":creature,"expectedRevision":panel["creatures"][0]["expectedRevision"]},
            "effectId":applied_creature["effectId"],"expectedForm":initial,"transformation":{"form":replacement}}));
    }
    let change = |forms| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
        "expectedMembershipEpoch":panel["membershipEpoch"],"castRevision":panel["castRevision"],
        "expectedTurn":panel["formReselection"]["expectedTurn"],"confirmedAtTable":true,"forms":forms})
    };
    let mutate = async |input: &Value| {
        table
            .request(&table.dm, Method::POST, &forms_route, Some(input))
            .await
    };
    let mut invalid = choices.clone();
    invalid[0]["transformation"]["form"] = reference(denied, 1);
    let (status, failure) = mutate(&change(invalid)).await;
    assert_eq!(status, 404, "{failure}");
    assert_eq!(
        get(&table, &route).await["castRevision"],
        panel["castRevision"]
    );
    assert_eq!(
        get(&table, &hp).await["hitPoints"],
        after_damage["hitPoints"]
    );
    if group {
        assert_eq!(
            get(&table, "/combat").await["active"]["participants"][0]["transformation"]["form"],
            initial
        );
    }
    if running {
        assert_eq!(used_action(&db, encounter).await, 0);
    }
    let mut wrong_effect = choices.clone();
    wrong_effect[0]["effectId"] = json!(Uuid::new_v4());
    assert_eq!(mutate(&change(wrong_effect)).await.0, 404);
    let mut duplicate = choices.clone();
    duplicate.push(choices[0].clone());
    assert_eq!(mutate(&change(duplicate)).await.0, 400);
    let mut command = change(choices.clone());
    if suppression.is_some() {
        let character_query = format!("{forms_route}?characterId={primary}");
        let creature_query =
            format!("{forms_route}?encounterId={encounter}&participantId={creature}");
        let character_position = async |character, source: &Value, inside| {
            effect_command(&table, &format!("/characters/{character}/effects"), json!({
                "kind":"setSuppression","sourceId":source,"target":{"kind":"character"},"enabled":inside
            })).await;
        };
        let creature_position = async |source: &Value, inside| {
            fight_command(&table, "magicSuppression", json!({
                "participantId":creature,"sourceId":source,"target":{"kind":"creature"},"enabled":inside
            })).await;
        };
        let refresh = async |input: &mut Value| {
            let current = get(&table, &route).await;
            let row = current["targets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["characterId"] == json!(primary))
                .unwrap();
            input["forms"][0]["recipient"]["expectedRevision"] = row["revision"].clone();
            input["forms"][1]["recipient"]["expectedRevision"] =
                current["creatures"][0]["expectedRevision"].clone();
            current
        };
        let forms_status =
            async |path: &str| table.request(&table.dm, Method::GET, path, None).await.0;
        let reject = async |input: &mut Value, message: &str| {
            let current = refresh(input).await;
            let (status, error) = mutate(input).await;
            assert_eq!(status, 409, "{error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(message),
                "{error}"
            );
            assert_eq!(get(&table, &route).await, current);
            if running {
                assert_eq!(used_action(&db, encounter).await, 0);
            }
        };
        assert_eq!(forms_status(&character_query).await, 200);
        assert_eq!(forms_status(&creature_query).await, 200);
        for (source, classic) in &fields {
            character_position(caster, source, true).await;
            let current = refresh(&mut command).await;
            assert_eq!(
                current["formReselection"].is_object(),
                artifact && (!temporary || *classic)
            );
            if !artifact || temporary && !classic {
                assert_eq!(forms_status(&character_query).await, 404);
                assert_eq!(forms_status(&creature_query).await, 404);
                reject(&mut command, "Lo stato di chi lancia").await;
                character_position(caster, source, false).await;
            } else {
                assert_eq!(forms_status(&character_query).await, 200);
                assert_eq!(forms_status(&creature_query).await, 200);
            }

            character_position(primary, source, true).await;
            let current = refresh(&mut command).await;
            let row = current["targets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["characterId"] == json!(primary))
                .unwrap();
            assert_eq!(row["activeForm"].is_object(), artifact);
            assert_eq!(
                forms_status(&character_query).await,
                if artifact { 200 } else { 404 }
            );
            if !artifact {
                // The creature is processed first. A blocked character must roll back both changes.
                reject(&mut command, "L’antimagia sospende la trasformazione").await;
                character_position(primary, source, false).await;
            }

            creature_position(source, true).await;
            let current = refresh(&mut command).await;
            assert_eq!(current["creatures"][0]["activeForm"].is_object(), artifact);
            assert_eq!(
                forms_status(&creature_query).await,
                if artifact { 200 } else { 404 }
            );
            if !artifact {
                reject(&mut command, "L’antimagia sospende la trasformazione").await;
                creature_position(source, false).await;
            }
        }
        refresh(&mut command).await;
        for index in 0..2 {
            let mut outdated = command.clone();
            outdated["commandId"] = json!(Uuid::new_v4());
            let expected = &mut outdated["forms"][index]["recipient"]["expectedRevision"];
            *expected = json!(expected.as_i64().unwrap() - 1);
            assert_eq!(mutate(&outdated).await.0, 409);
            if running {
                assert_eq!(used_action(&db, encounter).await, 0);
            }
        }
        assert_eq!(forms_status(&character_query).await, 200);
        assert_eq!(forms_status(&creature_query).await, 200);
    }
    let (status, receipt) = mutate(&command).await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(receipt["forms"].as_array().unwrap().len(), choices.len());
    assert_eq!(mutate(&command).await.1, receipt);
    if running {
        assert_eq!(used_action(&db, encounter).await, 1);
    }
    assert_eq!(mutate(&change(choices)).await.0, 409);

    let active = get(&table, &format!("/characters/{primary}/effects")).await;
    assert_eq!(active["transformation"]["form"], replacement);
    assert_eq!(active["transformation"]["effectId"], applied["effectId"]);
    let revised_hp = get(&table, &hp).await;
    let points = &revised_hp["hitPoints"];
    assert_eq!(
        points,
        &match policy {
            "newForm" => json!({"current":13,"maximum":13,"temporary":0}),
            "capCurrent" => json!({"current":6,"maximum":13,"temporary":0}),
            _ => json!({"current":12,"maximum":24,"temporary":4}),
        }
    );
    if group {
        let fight = get(&table, "/combat").await;
        let row = &fight["active"]["participants"][0];
        assert_eq!(row["id"], json!(creature));
        assert_eq!(
            row["transformation"]["effectId"],
            applied_creature["effectId"]
        );
        assert_eq!(row["transformation"]["form"], replacement);
        assert_eq!(row["statBlock"]["abilities"]["int"], 15);
        assert_eq!(row["hp"], if temporary { 21 } else { 13 });
        assert_eq!(row["temporaryHp"], if temporary { 8 } else { 0 });
    }
    if temporary {
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &hp, Some(&damage(&revised_hp, 4)))
                .await
                .0,
            200
        );
        assert_eq!(
            get(&table, &format!("/characters/{primary}/effects")).await["transformation"]["form"],
            replacement
        );
    }
    let concentration = get(&table, &format!("/characters/{caster}/effects")).await;
    let (status, ended) = table.request(&table.player,Method::POST,&format!("/characters/{caster}/effects"),
        Some(&json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
            "expectedMembershipEpoch":opts["membershipEpoch"],"expectedRevision":concentration["revision"],
            "operation":{"kind":"endConcentration","concentrationId":concentration["concentration"]["id"]}}))).await;
    assert_eq!(status, 200, "{ended}");
    assert!(
        get(&table, &format!("/characters/{primary}/effects")).await["transformation"].is_null()
    );
    assert_eq!(
        get(&table, &hp).await["hitPoints"]["current"],
        if group { 12 } else { 15 }
    );
    if group {
        let fight = get(&table, "/combat").await;
        let row = &fight["active"]["participants"][0];
        assert_eq!(row["hp"], 21);
        assert_eq!(row["temporaryHp"], 0);
        assert!(row["transformation"].is_null());
    }
}

async fn get(table: &Table, path: &str) -> Value {
    let (status, reply) = table.request(&table.dm, Method::GET, path, None).await;
    assert_eq!(status, 200, "{reply}");
    reply
}

async fn used_action(db: &PgPool, encounter: Uuid) -> u32 {
    let count: Option<i32> = sqlx::query_scalar(
        "SELECT (state #>> '{participants,1,ruleEconomy,used,action}')::int
         FROM grimoria.combat_encounters WHERE id=$1",
    )
    .bind(encounter)
    .fetch_one(db)
    .await
    .unwrap();
    count.unwrap_or_default().try_into().unwrap()
}

fn reference(entry: &str, revision: i32) -> Value {
    json!({"entryId":entry,"packId":"demo.form-test","packVersion":"1.0.0","revision":revision})
}

fn entry(id: &str, kind: &str, data: Value) -> Value {
    json!({"id":id,"kind":kind,"source":"form-test","revision":1,"visibility":"public",
        "translations":{"en":{"name":id,"description":"Synthetic test source."}},"data":data,"relations":[]})
}

async fn install_pack(db: &PgPool, table: &Table, entries: Vec<Value>) -> Uuid {
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.id)
        .execute(db)
        .await
        .unwrap();
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"demo.form-test","name":"Cambio di forma di prova",
            "version":"1.0.0","sources":[{"id":"form-test","name":"Cambio di forma di prova","family":"demo","edition":"2024"}],
            "languages":["en"],"dependencies":[]},
        "entries":entries
    });
    let import = async |pack: &Value| {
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
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice::<Value>(&body).unwrap())
    };
    let mut invalid = pack.clone();
    invalid["entries"][1]["data"]["transformation"]["reselection"]["targets"] = json!("invalid");
    let (status, rejected) = import(&invalid).await;
    assert_eq!(status, 422, "{rejected}");
    assert!(
        rejected["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["path"] == "/entries/1/data/transformation/reselection/targets"),
        "{rejected}"
    );
    let (status, installed) = import(&pack).await;
    assert_eq!(status, 200, "{installed}");
    assert_eq!(installed["status"], "installed");
    let release = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    let (status, catalog) = table
        .request(
            &table.dm,
            Method::PUT,
            "/catalog/lock",
            Some(&json!({
                "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]
            })),
        )
        .await;
    assert_eq!(status, 200, "{catalog}");
    release
}
