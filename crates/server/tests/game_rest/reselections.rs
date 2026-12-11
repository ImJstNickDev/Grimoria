use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn caster_changes_seen_form_with_a_cap_on_remaining_hp(db: PgPool) {
    exercise(db, "capCurrent", false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn group_changes_keep_independent_originals_and_grant_new_classic_bodies(db: PgPool) {
    exercise(db, "newForm", true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn group_changes_retain_temporary_hp_without_regrant_or_ending_at_zero(db: PgPool) {
    exercise(db, "unchanged", true).await;
}

async fn exercise(db: PgPool, policy: &str, group: bool) {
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
            "spell":sr,"source":cl,"mode":"slot","level":1,"resourceId":slot,"targets":[target],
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
    let command = change(choices.clone());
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
