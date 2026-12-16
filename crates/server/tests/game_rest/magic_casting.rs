use super::qualified::{Catalog, reference};
use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn ordinary_cast_preview_cancellation_upcast_and_private_physical_result(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 15).await;
    let additional = table.character(&db, &table.other, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-pulse";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
        "castTargetLimit":{"version":1,"scale":"castLevel","kind":"recipients","steps":[{"at":1,"maximum":1}]},
        "castFormula":{"version":1,"kind":"healing","scale":"castLevel","addCastingModifier":false,
        "steps":[{"at":1,"count":1,"sides":6},{"at":2,"count":2,"sides":6}]}}),true).await;
    for id in [class, spell] {
        catalog.pin(&db, &table, character, id, 1).await;
    }
    let charge = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":charge,"kind":"spellSlot","slotLevel":2,"current":1,"maximum":1}]})).execute(&db).await.unwrap();
    let route = format!("/characters/{character}/magic");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/options"),
            Some(&json!({"spell":spell_ref})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let option = &opts["options"][0];
    assert_eq!(option["level"], 2);
    assert_eq!(option["formula"]["count"], 2);
    let choice = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":2,"resourceId":charge,
        "targets":[{"kind":"area","text":"I feriti al tavolo"}],"attestations":{"voice":true}});
    let prepare = json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null});
    let cmd = |op: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op})
    };
    let commands = format!("{route}/commands");
    let (_, preview) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(preview["ready"], true, "{preview}");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.magic_casts")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (status, first) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&cmd(prepare.clone())),
        )
        .await;
    assert_eq!(status, 200, "{first}");
    let (status, res) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&cmd(
                json!({"kind":"cancel","intentId":first["intentId"],"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{res}");
    let (_, next) = table
        .request(&table.player, Method::POST, &commands, Some(&cmd(prepare)))
        .await;
    let confirm = cmd(json!({"kind":"confirm","intentId":next["intentId"],"intentRevision":1}));
    let (status, confirmed) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(status, 200, "{confirmed}");
    let (_, replay) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(confirmed, replay);
    let current:i32=sqlx::query_scalar("SELECT (state #>> '{resources,0,current}')::integer FROM grimoria.character_sheets WHERE character_id=$1").bind(character).fetch_one(&db).await.unwrap();
    assert_eq!(current, 0);
    let (_, invalid) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&cmd(
                json!({"kind":"report","intentId":next["intentId"],"intentRevision":2,"total":13}),
            )),
        )
        .await;
    assert!(invalid.get("status").is_none());
    let wrong_kind = cmd(
        json!({"kind":"report","intentId":next["intentId"],"intentRevision":2,
        "total":9,"resultKind":"damage"}),
    );
    let (status, _) = table
        .request(&table.player, Method::POST, &commands, Some(&wrong_kind))
        .await;
    assert_eq!(status, 400);

    let (status, reported) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&cmd(
                json!({"kind":"report","intentId":next["intentId"],"intentRevision":2,"total":9,"finalResult":false}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{reported}");
    let second_report = cmd(
        json!({"kind":"report","intentId":next["intentId"],"intentRevision":reported["intentRevision"],"total":9}),
    );
    let (status, result) = table
        .request(&table.player, Method::POST, &commands, Some(&second_report))
        .await;
    assert_eq!(status, 200, "{result}");

    let (status, private) = table.request(&table.dm, Method::GET, "/magic", None).await;
    assert_eq!(status, 200, "{private}");
    assert_eq!(private["casts"].as_array().unwrap().len(), 1);
    assert_eq!(private["casts"][0]["result"]["total"], 9);
    assert_eq!(
        table
            .request(&table.other, Method::GET, "/magic", None)
            .await
            .0,
        403
    );
    let cast_id = next["intentId"].as_str().unwrap();
    let settlement_path = format!("/magic/{cast_id}/health");
    assert_eq!(
        table
            .request(&table.player, Method::GET, &settlement_path, None)
            .await
            .0,
        403
    );
    let (status, panel) = table
        .request(&table.dm, Method::GET, &settlement_path, None)
        .await;
    assert_eq!(status, 200, "{panel}");
    let target = &panel["results"][0]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == character.to_string())
        .unwrap();
    assert_eq!(panel["results"][0]["reportedTotal"], 9);
    assert!(target["settled"].is_null());
    let hp = format!("/characters/{character}/hp");
    let mut settle = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":target["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":panel["membershipEpoch"],"castResult":{"castId":cast_id,"resultIndex":0,"reportedTotal":8},"operation":{"kind":"heal","amount":6}});
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &hp, Some(&settle))
            .await
            .0,
        409
    );
    settle["castResult"]["reportedTotal"] = json!(9);
    let (status, receipt) = table
        .request(&table.dm, Method::POST, &hp, Some(&settle))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &hp, Some(&settle))
            .await
            .1,
        receipt
    );
    settle["commandId"] = json!(Uuid::new_v4());
    settle["expectedRevision"] = receipt["revision"].clone();
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &hp, Some(&settle))
            .await
            .0,
        409
    );
    let other = panel["results"][1]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(additional))
        .unwrap();
    settle["commandId"] = json!(Uuid::new_v4());
    settle["expectedRevision"] = other["revision"].clone();
    settle["castResult"]["resultIndex"] = json!(1);
    let other_hp = format!("/characters/{additional}/hp");
    let (status, refused) = table
        .request(&table.dm, Method::POST, &other_hp, Some(&settle))
        .await;
    assert_eq!(status, 409, "{refused}");
    let other_health: i32 = sqlx::query_scalar(
        "SELECT (state #>> '{hitPoints,current}')::integer
        FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(additional)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(other_health, 15);
    let (_, after) = table
        .request(&table.dm, Method::GET, &settlement_path, None)
        .await;
    let settled = &after["results"][0]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == character.to_string())
        .unwrap()["settled"];
    assert_eq!(settled["amount"], 6);
    assert_eq!(settled["commandId"], receipt["commandId"]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_counterspell_window_survives_requests_and_intercepts_only_the_announced_cast(
    db: PgPool,
) {
    exercise_interruption(db, "interruptByLevelCheck", false, true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn target_save_interrupts_without_spending_the_original_slot(db: PgPool) {
    exercise_interruption(db, "interruptByTargetSave", false, true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn prolonged_cast_can_be_countered_before_charging_and_retains_its_unused_slot(db: PgPool) {
    exercise_interruption(db, "interruptByTargetSave", true, true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_unobservable_cast_creates_no_component_based_reaction(db: PgPool) {
    exercise_interruption(db, "interruptByTargetSave", false, false).await;
}

async fn exercise_interruption(db: PgPool, resolver: &str, prolonged: bool, component: bool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let original = table.character(&db, &table.player, 21).await;
    let reactor = table.character(&db, &table.other, 12).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-cast";
    let counter = "spell.phb-2024.fixture-intervention";
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    for (id, unit) in [
        (spell, if prolonged { "minute" } else { "action" }),
        (counter, "reaction"),
    ] {
        let mut data = json!({"level":1,"castingTime":{"amount":1,"unit":unit},"range":{"kind":"self"},"components":{},"duration":{"kind":"instantaneous"}});
        if id == counter {
            data["castReaction"] = json!({"version":1,"on":["observedCast"],"resolve":resolver,"requiresObservableComponent":true});
        } else {
            data["components"] = json!({"verbal":component});
        }
        catalog.entry(&db, id, "spell", 1, data, true).await;
    }
    let class_ref = reference(class, 1);
    let mut ids = Vec::new();
    for (character, id) in [(original, spell), (reactor, counter)] {
        for pin in [class, id] {
            catalog.pin(&db, &table, character, pin, 1).await;
        }
        let pool = Uuid::new_v4();
        ids.push(pool);
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[class_ref]}))
            .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[reference(id,1)]}}))
            .bind(json!({"abilityScores":{"strength":10,"dexterity":12,"constitution":14,"intelligence":12,"wisdom":16,"charisma":12},"resources":[{"id":pool,"kind":"spellSlot","slotLevel":2,"current":1,"maximum":1}]})).execute(&db).await.unwrap();
    }
    let path = |c| format!("/characters/{c}/magic");
    let opts = |character, id| {
        (
            format!("{}/options", path(character)),
            json!({"spell":reference(id,1)}),
        )
    };
    let (a, b) = opts(original, spell);
    let (_, caster) = table
        .request(&table.player, Method::POST, &a, Some(&b))
        .await;
    let (a, b) = opts(reactor, counter);
    let (_, player) = table
        .request(&table.other, Method::POST, &a, Some(&b))
        .await;
    let (_, dm) = table.request(&table.dm, Method::POST, &a, Some(&b)).await;
    let cmd = |view: &Value, op: Value, rev: i32| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":rev,"expectedSessionId":table.session,
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":op})
    };
    let selection = |spell: &str, pool: Uuid| json!({"spell":reference(spell,1),"source":class_ref,"mode":"slot","level":2,"resourceId":pool,"attestations":{"voice":true}});
    let prepare = |choice: Value| json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null});
    let original_api = format!("{}/commands", path(original));
    let react_api = format!("{}/commands", path(reactor));
    let windows = format!("{}/reactions", path(reactor));
    let (_, draft) = table
        .request(
            &table.player,
            Method::POST,
            &original_api,
            Some(&cmd(&caster, prepare(selection(spell, ids[0])), 1)),
        )
        .await;
    let (status, announced) = table
        .request(
            &table.player,
            Method::POST,
            &original_api,
            Some(&cmd(
                &caster,
                json!({"kind":if prolonged { "beginLongCast" } else { "announce" },"intentId":draft["intentId"],"intentRevision":1}),
                1,
            )),
        )
        .await;
    assert_eq!(status, 200, "{announced}");
    let open = json!({"kind":"open","trigger":"observedCast","spell":reference(counter,1),"originCastId":draft["intentId"]});
    assert_eq!(
        table
            .request(
                &table.other,
                Method::POST,
                &windows,
                Some(&cmd(&player, open.clone(), 1))
            )
            .await
            .0,
        403
    );
    let (status, window) = table
        .request(&table.dm, Method::POST, &windows, Some(&cmd(&dm, open, 1)))
        .await;
    if !component {
        assert_eq!(status, 409, "{window}");
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.spell_reactions")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(count, 0);
        return;
    }
    assert_eq!(status, 200, "{window}");
    let (_, view) = table
        .request(&table.other, Method::GET, &path(reactor), None)
        .await;
    assert_eq!(view["reactions"][0]["id"], window["id"], "{view}");
    assert!(!view.to_string().contains(&draft["intentId"].to_string()));
    let finalise = cmd(
        &caster,
        if prolonged {
            json!({"kind":"finishLongCast","intentId":draft["intentId"],"intentRevision":2,"elapsedAttested":true,"abandon":false})
        } else {
            json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":2})
        },
        2,
    );
    assert_eq!(
        table
            .request(&table.player, Method::POST, &original_api, Some(&finalise))
            .await
            .0,
        409
    );
    let mut choice = selection(counter, ids[1]);
    choice["reactionId"] = window["id"].clone();
    let (status, react) = table
        .request(
            &table.other,
            Method::POST,
            &react_api,
            Some(&cmd(&player, prepare(choice), 1)),
        )
        .await;
    assert_eq!(status, 200, "{react}");
    let confirm = cmd(
        &player,
        json!({"kind":"confirm","intentId":react["intentId"],"intentRevision":1}),
        1,
    );
    let (status, receipt) = table
        .request(&table.other, Method::POST, &react_api, Some(&confirm))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.other, Method::POST, &react_api, Some(&confirm))
            .await
            .1,
        receipt
    );
    if resolver == "interruptByTargetSave" {
        let (_, v) = table
            .request(&table.dm, Method::GET, &path(reactor), None)
            .await;
        let check = &v["reactions"][0];
        assert_eq!(check["resolution"]["roll"], "targetConstitutionSave", "{v}");
        let dc = check["resolution"]["dc"].as_i64().unwrap();
        let response = cmd(&dm, json!({"kind":"resolve","revision":2,"total":dc-1}), 2);
        let id = window["id"].as_str().unwrap();
        let (status, outcome) = table
            .request(
                &table.dm,
                Method::POST,
                &format!("{windows}/{id}"),
                Some(&response),
            )
            .await;
        assert_eq!(status, 200, "{outcome}");
        assert_eq!(outcome["result"]["interrupted"], true);
        assert_eq!(
            table
                .request(
                    &table.dm,
                    Method::POST,
                    &format!("{windows}/{id}"),
                    Some(&response)
                )
                .await
                .1,
            outcome
        );
    }
    assert_eq!(
        table
            .request(&table.player, Method::POST, &original_api, Some(&finalise))
            .await
            .0,
        409
    );
    let (_, dm_view) = table.request(&table.dm, Method::GET, "/magic", None).await;
    assert_eq!(
        dm_view["casts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["status"] == "interrupted")
            .count(),
        1
    );
    let spent:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.character_sheets WHERE (state #>> '{resources,0,current}')='0'").fetch_one(&db).await.unwrap();
    assert_eq!(
        spent,
        if resolver == "interruptByTargetSave" {
            1
        } else {
            2
        }
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_dm_applies_one_linked_effect_per_recipient_of_a_confirmed_cast(db: PgPool) {
    applied_cast_fixture(db, None, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_confirmed_hit_anchors_the_effect_separately_from_spell_duration(db: PgPool) {
    applied_cast_fixture(db, Some(json!({"until":"startOfCasterNextTurn"})), false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_instantaneous_spell_can_leave_a_ten_round_condition(db: PgPool) {
    applied_cast_fixture(db, Some(json!({"rounds":10})), false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn declared_turn_effect_provides_independent_physical_actions_per_recipient(db: PgPool) {
    applied_cast_fixture(db, None, true).await;
}

async fn applied_cast_fixture(db: PgPool, window: Option<Value>, compound: bool) {
    let concentrated = window.is_none();
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let caster = table.character(&db, &table.player, 15).await;
    let recipient = table.character(&db, &table.other, 12).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-ward";
    let sr = reference(spell, 1);
    let cl = reference(class, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    let mut data = json!({"level":0,"castingTime":{"amount":1,"unit":"action"},"components":{},
        "duration":{"kind":"timed","amount":1,"unit":"minute"},"concentration":concentrated,"range":{"kind":"touch"},
        "rules":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}]}});
    if compound {
        data["duration"]["endsOn"] = json!(["elapsed", "concentration-lost"]);
        data["rules"]["contributions"] = json!([{"stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":150}}]);
        data["effectLifecycle"] =
            json!({"version":1,"additionalAction":{"choices":["dodge","dash"]}});
    }
    let trigger = if concentrated {
        "failedSave"
    } else {
        "attackHit"
    };
    data["castEffectWindow"] = json!({"version":1,"on":trigger});
    if !concentrated {
        data["duration"] = json!({"kind":"instantaneous"});
        data["castEffectWindow"]
            .as_object_mut()
            .unwrap()
            .extend(window.as_ref().unwrap().as_object().unwrap().clone());
    }
    catalog.entry(&db, spell, "spell", 1, data, true).await;
    for pin in [class, spell] {
        catalog.pin(&db, &table, caster, pin, 1).await;
    }
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[cl]})).bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spell-cantrips"):[sr]}})).execute(&db).await.unwrap();
    let route = format!("/characters/{caster}/magic");
    let (_, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/options"),
            Some(&json!({"spell":sr})),
        )
        .await;
    assert_eq!(opts["options"][0]["appliesEffect"], true, "{opts}");
    let target = &opts["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "person")
        .unwrap()["id"];
    let command = |op| json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,"expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op});
    let (_,prepared)=table.request(&table.player,Method::POST,&format!("{route}/commands"),Some(&command(json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,"selection":{
        "spell":sr,"source":cl,"mode":"cantrip","level":0,"targets":[{"kind":"self"},{"kind":"person","id":target}]}})))).await;
    let (status, cast) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/commands"),
            Some(&command(
                json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{cast}");
    let effect_route = format!("/magic/{}/effects", cast["intentId"].as_str().unwrap());
    assert_eq!(
        table
            .request(&table.other, Method::GET, &effect_route, None)
            .await
            .0,
        403
    );
    let (status, panel) = table
        .request(&table.dm, Method::GET, &effect_route, None)
        .await;
    assert_eq!(status, 200, "{panel}");
    assert_eq!(panel["targets"].as_array().unwrap().len(), 2, "{panel}");
    assert_eq!(panel["requiredOutcome"], trigger);
    for target in [recipient, caster] {
        let entry = panel["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["characterId"] == target.to_string())
            .unwrap();
        let mut body = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":panel["membershipEpoch"],
            "expectedSessionId":table.session,"expectedRevision":entry["revision"],"characterId":target,"castRevision":cast["intentRevision"]});
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &effect_route, Some(&body))
                .await
                .0,
            409
        );
        body["attestedOutcome"] = json!(trigger);
        let (status, first) = table
            .request(&table.dm, Method::POST, &effect_route, Some(&body))
            .await;
        assert_eq!(status, 200, "{first}");
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &effect_route, Some(&body))
                .await
                .1,
            first
        );
        let mut duplicate = body;
        duplicate["commandId"] = json!(Uuid::new_v4());
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &effect_route, Some(&duplicate))
                .await
                .0,
            409
        );
        let values: Value = sqlx::query_scalar(
            "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(target)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(values.as_array().unwrap().len(), 1);
        if concentrated {
            assert!(values[0]["concentrationId"].is_string());
        } else {
            if window.as_ref().unwrap()["rounds"] == 10 {
                assert_eq!(values[0]["duration"]["roundsRemaining"], 10);
                assert_eq!(values[0]["duration"]["anchor"], "activatorReturn");
            } else {
                assert_eq!(values[0]["duration"]["anchor"], "turnStart");
            }
            assert_eq!(
                values[0]["duration"]["anchorCharacterId"],
                caster.to_string()
            );
            assert_eq!(values[0]["duration"]["status"], "suspended");
        }
    }
    if compound {
        check_additional_actions(&table, caster, recipient).await;
    }
}

async fn check_additional_actions(table: &Table, first: Uuid, second: Uuid) {
    let combat = async || {
        let (status, view) = table.request(&table.dm, Method::GET, "/combat", None).await;
        assert_eq!(status, 200, "{view}");
        view
    };
    let command = async |kind: &str, payload: Value| {
        let view = combat().await;
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"kind":kind,"payload":payload,
          "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),"encounterId":view["active"]["id"],
          "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]})
    };
    let send = async |command: &Value| {
        table
            .request(&table.dm, Method::POST, "/combat/commands", Some(command))
            .await
    };
    let apply = async |kind: &str, payload: Value| {
        let (status, result) = send(&command(kind, payload).await).await;
        assert_eq!(status, 200, "{kind}: {result}");
    };
    let participant = |view: &Value, id: Uuid| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(id))
            .unwrap()
            .clone()
    };
    let extra = |member: &Value| {
        member["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row.get("actionChoices").is_some())
            .unwrap()
            .clone()
    };
    apply("startEncounter", json!({"title":"Prova delle azioni aggiuntive","mode":"hidden","characters":[first,second]})).await;
    let initial = combat().await;
    let first_actor = participant(&initial, first);
    let second_actor = participant(&initial, second);
    for (actor, total) in [(&first_actor, 20), (&second_actor, 10)] {
        apply("initiative", json!({"rowId":actor["rowId"],"total":total})).await;
    }
    let first_member = &first_actor["id"];
    let second_member = &second_actor["id"];
    apply("startTurns", json!({})).await;
    let view = combat().await;
    let first_pool = extra(&participant(&view, first));
    let second_pool = extra(&participant(&view, second));
    assert_eq!(first_pool["actionChoices"], json!(["dodge", "dash"]));
    assert_ne!(first_pool["id"], second_pool["id"]);
    let (status, private_view) = table
        .request(&table.other, Method::GET, "/combat", None)
        .await;
    assert_eq!(status, 200);
    let private_view = private_view.to_string();
    assert!(!private_view.contains(first_pool["id"].as_str().unwrap()));
    assert!(private_view.contains(second_pool["id"].as_str().unwrap()));
    assert!(!private_view.contains("spell.phb-2024.fixture-ward"));
    let action = |member: &Value, pool: &Value, choice: &str| {
        json!({"participantId":member,
        "poolId":pool["id"],"operation":"spend","amount":1,"choice":choice,"confirm":true})
    };
    let cross_scope = command("economy", action(second_member, &first_pool, "dodge")).await;
    assert_eq!(send(&cross_scope).await.0, StatusCode::NOT_FOUND);
    let disallowed = command("economy", action(first_member, &first_pool, "attackOnce")).await;
    assert_eq!(send(&disallowed).await.0, StatusCode::BAD_REQUEST);
    let spend = command("economy", action(first_member, &first_pool, "dodge")).await;
    let (status, stored) = send(&spend).await;
    assert_eq!(status, 200, "{stored}");
    assert_eq!(send(&spend).await.1, stored);
    let after_spend = combat().await;
    assert_eq!(extra(&participant(&after_spend, first))["remaining"], 0);
    assert_eq!(extra(&participant(&after_spend, second))["remaining"], 1);
    apply("nextTurn", json!({})).await;
    let (status, controlled) = table
        .request(&table.other, Method::GET, "/combat", None)
        .await;
    assert_eq!(status, 200);
    let own = controlled["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["own"] == true)
        .unwrap();
    let mut controlled_use = command("economy", action(&own["id"], &second_pool, "dodge")).await;
    controlled_use["expectedRevision"] = own["economy"]["revision"].clone();
    controlled_use["expectedMembershipEpoch"] = controlled["membershipEpoch"].clone();
    let (status, stored) = table
        .request(
            &table.other,
            Method::POST,
            "/combat/commands",
            Some(&controlled_use),
        )
        .await;
    assert_eq!(status, 200, "{stored}");
    assert_eq!(extra(&participant(&combat().await, second))["remaining"], 0);
    apply("nextTurn", json!({})).await;
    let next = combat().await;
    assert_eq!(extra(&participant(&next, first))["remaining"], 1);
    assert_eq!(extra(&participant(&next, second))["remaining"], 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_acquired_alteration_uses_restricted_points_and_physical_rerolls(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-sorcerer";
    let spell = "spell.phb-2024.fixture-flame";
    let ordinary = "resource.phb-2024.fixture-points";
    let restricted = "resource.phb-2024.fixture-adept";
    let seeking = "option.phb-2024.fixture-reroll";
    let transmuted = "option.phb-2024.fixture-element";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"cha","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":0,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"distance","feet":30},
        "duration":{"kind":"instantaneous"},"components":{},"castTraits":{"version":1,"attackRoll":true,"damageTypes":["fire"]}}),true).await;
    catalog
        .entry(&db, ordinary, "resource", 1, json!({}), true)
        .await;
    catalog
        .entry(
            &db,
            restricted,
            "resource",
            1,
            json!({"spendPurpose":"metamagic"}),
            true,
        )
        .await;
    for (id, kind) in [(seeking, "seeking"), (transmuted, "transmuted")] {
        catalog.entry(&db,id,"option",1,json!({"metamagic":{"version":1,"kind":kind,"edition":"2024","points":1,"resource":{"target":ordinary}}}),true).await;
        sqlx::query("INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/metamagic/resource/target',$1,$3)")
            .bind(catalog.release).bind(id).bind(ordinary).execute(&db).await.unwrap();
    }
    for id in [class, spell, ordinary, restricted, seeking, transmuted] {
        catalog.pin(&db, &table, character, id, 1).await;
    }
    let grant = |id| json!({"benefit":{"kind":"entry","entry":reference(id,1)}});
    let balance = |id| json!({"id":Uuid::new_v4(),"key":id,"kind":"class","reference":reference(id,1),"current":1,"maximum":1});
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[class_ref]}))
        .bind(json!({"grants":[grant(seeking),grant(transmuted)],"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spell-cantrips"):[spell_ref]}}))
        .bind(json!({"resources":[balance(ordinary),balance(restricted)]})).execute(&db).await.unwrap();
    let path = format!("/characters/{character}/magic");
    let (_, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":spell_ref})),
        )
        .await;
    assert_eq!(opts["metamagic"].as_array().unwrap().len(), 2, "{opts}");
    let choice = json!({"spell":spell_ref,"source":class_ref,"mode":"cantrip","level":0,"metamagic":[reference(transmuted,1)],"metaChoices":{"fromDamage":"fire","toDamage":"cold"}});
    let (status, preview) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(
        preview["option"]["metaProfile"]["damageTypes"],
        json!(["cold"])
    );
    assert_eq!(preview["postRollOptions"][0]["kind"], "seeking");
    let cmd = |rev, op| json!({"protocolVersion":1,"expectedRevision":rev,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op});
    let api = format!("{path}/commands");
    let (_,draft)=table.request(&table.player,Method::POST,&api,Some(&cmd(1,json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null})))).await;
    let id = &draft["intentId"];
    let (status, cast) = table
        .request(
            &table.player,
            Method::POST,
            &api,
            Some(&cmd(
                1,
                json!({"kind":"confirm","intentId":id,"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{cast}");
    let balances = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT state->'resources' FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(character)
        .fetch_one(&db)
    };
    let after = balances().await.unwrap();
    assert_eq!(after[0]["current"], 1);
    assert_eq!(after[1]["current"], 0);
    let (status, reported) = table
        .request(
            &table.player,
            Method::POST,
            &api,
            Some(&cmd(
                2,
                json!({"kind":"report","intentId":id,"intentRevision":2,
        "total":7,"resultKind":"attackTotal","missed":true,"dice":[{"sides":20,"value":3}]}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{reported}");
    assert_eq!(reported["status"], "resolved");
    let reroll = |die| {
        cmd(
            2,
            json!({"kind":"reroll","intentId":id,"intentRevision":3,"resultIndex":0,"metamagic":reference(seeking,1),"replacements":[{"index":0,"value":die}]}),
        )
    };
    assert_eq!(
        table
            .request(&table.player, Method::POST, &api, Some(&reroll(21)))
            .await
            .0,
        400
    );
    let valid = reroll(13);
    let (status, replaced) = table
        .request(&table.player, Method::POST, &api, Some(&valid))
        .await;
    assert_eq!(status, 200, "{replaced}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &api, Some(&valid))
            .await
            .1,
        replaced
    );
    assert_eq!(balances().await.unwrap()[0]["current"], 0);
    let (_, summary) = table.request(&table.dm, Method::GET, "/magic", None).await;
    assert_eq!(summary["casts"][0]["result"]["entries"][0]["total"], 17);
    assert_eq!(
        summary["casts"][0]["result"]["entries"][0]["reroll"]["originalTotal"],
        7
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_casting_restrictions_spend_once_and_finish_the_exact_delayed_spell(db: PgPool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-restricted";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),true).await;
    catalog
        .entry(
            &db,
            spell,
            "spell",
            1,
            json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"somatic":true},"duration":{"kind":"instantaneous"}}),
            true,
        )
        .await;
    for (owner, rule, sides, die, status) in [
        (&table.player, "slowCast2014", 20, 11, "delayed"),
        (&table.other, "slowCast2024", 4, 1, "interrupted"),
    ] {
        let character = table.character(&db, owner, 15).await;
        for pin in [class, spell] {
            catalog.pin(&db, &table, character, pin, 1).await;
        }
        let pool = Uuid::new_v4();
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[class_ref]}))
            .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
            .bind(json!({"resources":[{"id":pool,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}],
                "effects":[{"id":Uuid::new_v4(),"operational":true,"lifecycle":{"version":1,"castingRestriction":{"kind":rule}}}]})).execute(&db).await.unwrap();
        let base = format!("/characters/{character}/magic");
        let (_, opts) = table
            .request(
                owner,
                Method::POST,
                &format!("{base}/options"),
                Some(&json!({"spell":spell_ref})),
            )
            .await;
        let command = |rev: i32, op: Value| {
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":rev,
                "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op})
        };
        let choice = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":1,"resourceId":pool,"attestations":{"hands":true}});
        let (http, preview) = table
            .request(
                owner,
                Method::POST,
                &format!("{base}/preview"),
                Some(&json!({"selection":choice})),
            )
            .await;
        assert_eq!(http, 200, "{preview}");
        assert_eq!(preview["castingCheck"]["sides"], sides, "{preview}");
        let path = format!("{base}/commands");
        let (http,draft)=table.request(owner,Method::POST,&path,Some(&command(1,json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null})))).await;
        assert_eq!(http, 200, "{draft}");
        let id = draft["intentId"].clone();
        let invalid = command(
            1,
            json!({"kind":"confirm","intentId":id,"intentRevision":1,"castingDie":sides+1}),
        );
        assert_eq!(
            table
                .request(owner, Method::POST, &path, Some(&invalid))
                .await
                .0,
            400
        );
        let confirm = command(
            1,
            json!({"kind":"confirm","intentId":id,"intentRevision":1,"castingDie":die}),
        );
        let (http, paid) = table
            .request(owner, Method::POST, &path, Some(&confirm))
            .await;
        assert_eq!(http, 200, "{paid}");
        assert_eq!(paid["status"], status);
        assert_eq!(
            table
                .request(owner, Method::POST, &path, Some(&confirm))
                .await
                .1,
            paid
        );
        if status == "delayed" {
            let duration_op = |next| json!({"kind":"finishDelayed","intentId":id,"intentRevision":2,"abandon":false,"nextTurnAttested":next});
            let rev = paid["revision"].as_i64().unwrap() as i32;
            assert_eq!(
                table
                    .request(
                        owner,
                        Method::POST,
                        &path,
                        Some(&command(rev, duration_op(false)))
                    )
                    .await
                    .0,
                409
            );
            let finish = command(rev, duration_op(true));
            let zone = Uuid::new_v4().to_string();
            sqlx::query(
                "UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1",
            )
            .bind(character)
            .bind(json!({"magicSuppression":{"character":{(zone):{
                "blocksMagicAction":true,"suppressesSummons":false,
                "artifactOrDeityExemption":"spell","ongoingEffects":"spell"
            }}}}))
            .execute(&db)
            .await
            .unwrap();
            let (http, blocked) = table
                .request(owner, Method::POST, &path, Some(&finish))
                .await;
            assert_eq!(http, 409, "delayed completion in antimagic: {blocked}");
            assert!(
                blocked
                    .to_string()
                    .contains("Una zona di soppressione magica")
            );
            let still_delayed: String = sqlx::query_scalar(
                "SELECT status FROM grimoria.magic_casts WHERE id=($1::text)::uuid",
            )
            .bind(id.as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
            assert_eq!(still_delayed, "delayed");
            sqlx::query("UPDATE grimoria.character_sheets SET state=state-'magicSuppression' WHERE character_id=$1")
                .bind(character).execute(&db).await.unwrap();
            let (http, completed) = table
                .request(owner, Method::POST, &path, Some(&finish))
                .await;
            assert_eq!(http, 200, "{completed}");
            assert_eq!(completed["status"], "confirmed");
            assert_eq!(
                table
                    .request(owner, Method::POST, &path, Some(&finish))
                    .await
                    .1,
                completed
            );
        }
        let current:i32=sqlx::query_scalar("SELECT (state #>> '{resources,0,current}')::integer FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character).fetch_one(&db).await.unwrap();
        assert_eq!(current, 0);
        let held:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.character_concentrations WHERE character_id=$1 AND ended_at IS NULL").bind(character).fetch_one(&db).await.unwrap();
        assert_eq!(held, 0);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn repeated_grants_use_the_ability_selected_for_that_specific_acquisition(db: PgPool) {
    exercise_grant_choices(db, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn spells_selected_by_one_acquisition_use_only_its_own_casting_ability(db: PgPool) {
    exercise_grant_choices(db, true).await;
}

async fn exercise_grant_choices(db: PgPool, selected_spell: bool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 22).await;
    let catalog = Catalog::install(&db, &table).await;
    let source = "feat.phb-2024.fixture-study";
    let spell = "spell.phb-2024.fixture-note";
    let pick = reference(source, 1);
    let note = reference(spell, 1);
    let mut grant = json!({"version":1,"minLevel":1,"edition":"2024","abilityChoice":"study",
        "castWithSlots":false,"freeComponents":"normal","freeConcentration":"normal"});
    if selected_spell {
        grant["targetChoice"] = json!("note");
    } else {
        grant["target"] = json!(spell);
    }
    catalog
        .entry(&db, source, "feat", 1, json!({"spellGrants":[grant]}), true)
        .await;
    catalog
        .entry(
            &db,
            spell,
            "spell",
            1,
            json!({"level":0,"castingTime":{"amount":1,"unit":"action"},"components":{},
        "range":{"kind":"self"},"duration":{"kind":"instantaneous"}}),
            true,
        )
        .await;
    if !selected_spell {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/spellGrants/0/target',$1,$3)")
        .bind(catalog.release).bind(source).bind(spell).execute(&db).await.unwrap();
    }
    catalog.pin(&db, &table, character, source, 1).await;
    let group =
        |id: &str, src: Value| json!({"id":id,"source":src,"options":[{"id":"int"},{"id":"wis"}]});
    let mut report = json!({"grants":[{"benefit":{"kind":"entry","entry":pick}}],
        "choices":[group("private/level4/study",pick.clone()),group("private/level8/study",pick.clone()),
                   group("private/other/study",reference(source,2))],
        "retainedChoices":{"private/level4/study":["int"],"private/level8/study":["wis"],"private/other/study":["int"]}});
    if selected_spell {
        for (scope, selection) in [("level4", "owned"), ("level8", "other")] {
            let group = format!("private/{scope}/note");
            report["choices"].as_array_mut().unwrap().push(json!({"source":pick,"id":group,"options":[
                {"id":"owned","entry":note},{"id":"other","entry":reference("spell.phb-2024.fixture-alternative",1)}]}));
            report["retainedChoices"][group] = json!([selection]);
        }
    }
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1",
    )
    .bind(character)
    .bind(report)
    .bind(json!({"level":8,"abilityScores":{"intelligence":18,"wisdom":12}}))
    .execute(&db)
    .await
    .unwrap();
    let path = format!("/characters/{character}/magic");
    let (status, result) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":note})),
        )
        .await;
    assert_eq!(status, 200, "{result}");
    let options = result["options"].as_array().unwrap();
    assert_eq!(
        options.len(),
        if selected_spell { 1 } else { 2 },
        "{result}"
    );
    if !selected_spell {
        assert_ne!(options[0]["grantChoiceId"], options[1]["grantChoiceId"]);
    }
    assert!(!result.to_string().contains("private/"));
    let mut keys = std::collections::BTreeSet::new();
    for option in options {
        keys.insert(option["ability"].as_str().unwrap());
        let choice = json!({"spell":note,"source":pick,"mode":"cantrip","level":0,"grantChoiceId":option["grantChoiceId"]});
        let (status, preview) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{path}/preview"),
                Some(&json!({"selection":choice})),
            )
            .await;
        assert_eq!(status, 200, "{preview}");
        assert_eq!(preview["option"]["ability"], option["ability"]);
    }
    assert_eq!(
        keys,
        if selected_spell {
            std::collections::BTreeSet::from(["int"])
        } else {
            std::collections::BTreeSet::from(["int", "wis"])
        }
    );
    let forged = json!({"spell":note,"source":pick,"mode":"cantrip","level":0,"grantChoiceId":Uuid::new_v4()});
    assert_ne!(
        table
            .request(
                &table.player,
                Method::POST,
                &format!("{path}/preview"),
                Some(&json!({"selection":forged}))
            )
            .await
            .0,
        200
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn later_material_use_survives_the_session_and_only_spends_the_chosen_item_once(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 16).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-marker";
    let material = "item.phb-2024.fixture-stone";
    let cls = reference(class, 1);
    let mark = reference(spell, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"material":{"description":"Pietra di prova","item":{"target":material},"consumed":true,"consumptionTiming":"laterUse"}},
        "duration":{"kind":"instantaneous"}}),true).await;
    catalog
        .entry(&db, material, "item", 1, json!({}), true)
        .await;
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/components/material/item/target',$1,$3)")
        .bind(catalog.release).bind(spell).bind(material).execute(&db).await.unwrap();
    for entry in [class, spell] {
        catalog.pin(&db, &table, character, entry, 1).await;
    }
    let item = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition) VALUES ($1,$2,$3,2,$4)")
        .bind(item).bind(table.campaign).bind(character).bind(json!({"name":"Pietra","reference":reference(material,1),"mechanics":{"releaseId":catalog.release,"kind":"item","data":{}}})).execute(&db).await.unwrap();
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[cls]})).bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[mark]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]})).execute(&db).await.unwrap();
    let path = format!("/characters/{character}/magic");
    let commands = format!("{path}/commands");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":mark})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let cmd = |rev: &Value, op: Value| {
        json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedRevision":rev,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op})
    };
    let choice = json!({"spell":mark,"source":cls,"mode":"slot","level":1,"resourceId":slot,"materialId":item,"attestations":{"hands":true}});
    let prepare = cmd(
        &json!(1),
        json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null}),
    );
    let (status, draft) = table
        .request(&table.player, Method::POST, &commands, Some(&prepare))
        .await;
    assert_eq!(status, 200, "{draft}");
    let confirm = cmd(
        &json!(1),
        json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":1}),
    );
    let (status, cast) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(status, 200, "{cast}");
    async fn quantity(db: &PgPool, item: Uuid) -> i64 {
        sqlx::query_scalar("SELECT quantity FROM grimoria.inventory_items WHERE id=$1")
            .bind(item)
            .fetch_one(db)
            .await
            .unwrap()
    }
    assert_eq!(quantity(&db, item).await, 2);
    // Represent a cast recorded between sessions. The outstanding material belongs to the same enrollment.
    sqlx::query("UPDATE grimoria.magic_casts SET session_id=NULL WHERE id=$1")
        .bind(Uuid::parse_str(draft["intentId"].as_str().unwrap()).unwrap())
        .execute(&db)
        .await
        .unwrap();
    let (_, list) = table.request(&table.player, Method::GET, &path, None).await;
    assert_eq!(
        list["casts"][0]["preview"]["deferredMaterial"]["status"], "pending",
        "{list}"
    );
    let settle = |attested| {
        cmd(
            &cast["revision"],
            json!({"kind":"settleMaterial","intentId":draft["intentId"],"intentRevision":cast["intentRevision"],"eventAttested":attested}),
        )
    };
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&settle(false)))
            .await
            .0,
        409
    );
    let actual = settle(true);
    let (status, receipt) = table
        .request(&table.player, Method::POST, &commands, Some(&actual))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&actual))
            .await
            .1,
        receipt
    );
    assert_eq!(quantity(&db, item).await, 1);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&settle(true)))
            .await
            .0,
        409
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_material_bundle_is_paid_once_for_the_caster_and_each_distinct_recipient(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 16).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-marker";
    let material = "item.phb-2024.fixture-stone";
    let cls = reference(class, 1);
    let mark = reference(spell, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"material":{"description":"Pietra di prova","consumed":true,"perRecipientIncludingCaster":true,"parts":[{"description":"Pietra","item":{"target":material}},{"description":"Polvere di prova"},{"description":"Pietra di appoggio","item":{"target":material},"consumed":false}]}},
        "duration":{"kind":"instantaneous"}}),true).await;
    catalog
        .entry(&db, material, "item", 1, json!({}), true)
        .await;
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/components/material/parts/0/item/target',$1,$3),($1,$2,'/components/material/parts/2/item/target',$1,$3)")
        .bind(catalog.release).bind(spell).bind(material).execute(&db).await.unwrap();
    for entry in [class, spell] {
        catalog.pin(&db, &table, character, entry, 1).await;
    }
    let item = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition) VALUES ($1,$2,$3,4,$4)")
        .bind(item).bind(table.campaign).bind(character).bind(json!({"name":"Pietra","reference":reference(material,1),"mechanics":{"releaseId":catalog.release,"kind":"item","data":{}}})).execute(&db).await.unwrap();
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[cls]})).bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[mark]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]})).execute(&db).await.unwrap();
    let path = format!("/characters/{character}/magic");
    let commands = format!("{path}/commands");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":mark})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let cmd = |rev: &Value, op: Value| {
        json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedRevision":rev,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op})
    };

    assert_eq!(opts["materialPartItems"][0][0]["id"], item.to_string());
    let mut choice = json!({"spell":mark,"source":cls,"mode":"slot","level":1,"resourceId":slot,"targets":[{"kind":"self"},{"kind":"description","text":"Una guida"}],"materialParts":[{"index":0,"itemId":item},{"index":1,"attested":true},{"index":2,"itemId":item}],"attestations":{"hands":true}});
    let prepare = |choice: &Value| {
        cmd(
            &json!(1),
            json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null}),
        )
    };
    let preview = format!("{path}/preview");
    choice["materialParts"][1]["attested"] = json!(false);
    let (status, incomplete) = table
        .request(
            &table.player,
            Method::POST,
            &preview,
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(status, 200, "{incomplete}");
    assert_eq!(incomplete["ready"], false);
    choice["materialParts"][1]["attested"] = json!(true);
    choice["targets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"description","text":"Un terzo"}));
    let (_, too_many) = table
        .request(
            &table.player,
            Method::POST,
            &preview,
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(too_many["ready"], false, "{too_many}");
    choice["targets"].as_array_mut().unwrap().pop();
    let (status, draft) = table
        .request(
            &table.player,
            Method::POST,
            &commands,
            Some(&prepare(&choice)),
        )
        .await;
    assert_eq!(status, 200, "{draft}");
    assert_eq!(incomplete["materialBreakdown"][1]["quantity"], 2);
    let confirm = cmd(
        &json!(1),
        json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":1}),
    );
    let (status, receipt) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&confirm))
            .await
            .1,
        receipt
    );
    let remaining: Option<i64> =
        sqlx::query_scalar("SELECT quantity FROM grimoria.inventory_items WHERE id=$1")
            .bind(item)
            .fetch_optional(&db)
            .await
            .unwrap();
    assert_eq!(remaining, Some(2));
    assert_eq!(incomplete["materialBreakdown"][2]["consumed"], false);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_item_can_limit_one_of_its_spells_to_its_wearer(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 16).await;
    let catalog = Catalog::install(&db, &table).await;
    let item = "item.phb-2024.fixture-brooch";
    let spell = "spell.phb-2024.fixture-lift";
    let opt = json!({"version":1,"edition":"2024","target":spell,"baseLevel":1,"maxLevel":1,"baseCharges":0,"chargesPerLevel":0,"consumeItem":false,"requiresEquipped":true,"requiresAttuned":false,"components":"without-material","targetScope":"self","abilitySource":"wielder"});
    catalog
        .entry(&db, item, "item", 1, json!({"itemCasting":[opt]}), true)
        .await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},"components":{"somatic":true,"material":{"description":"inchiostro","consumed":true}},"duration":{"kind":"instantaneous"},"concentration":false}),true).await;
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/itemCasting/0/target',$1,$3)")
        .bind(catalog.release).bind(item).bind(spell).execute(&db).await.unwrap();
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime) VALUES ($1,$2,$3,1,$4,$5)")
        .bind(id).bind(table.campaign).bind(character).bind(json!({"name":"Spilla","reference":reference(item,1),"mechanics":{"releaseId":catalog.release,"kind":"item","data":{"itemCasting":[opt]}}})).bind(json!({"equipped":true})).execute(&db).await.unwrap();
    let path = format!("/characters/{character}/magic");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":reference(spell,1)})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    assert_eq!(opts["options"][0]["targetScope"], "self", "{opts}");
    let mut choice = json!({"spell":reference(spell,1),"source":reference(item,1),"mode":"item","level":1,"itemId":id,"targets":[{"kind":"description","text":"Un alleato"}]});
    let (status, denied) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_ne!(status, 200, "{denied}");
    choice["targets"] = json!([{"kind":"self"}]);
    let (_, incomplete) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(incomplete["ready"], false, "{incomplete}");
    assert_eq!(incomplete["option"]["saveDc"], 10, "{incomplete}");
    assert_eq!(incomplete["option"]["attackBonus"], 2, "{incomplete}");
    assert_eq!(
        incomplete["option"]["requiresNoCastingAbilityAttestation"], true,
        "{incomplete}"
    );
    assert_eq!(incomplete["option"]["components"]["somatic"], true);
    assert!(incomplete["option"]["components"].get("material").is_none());
    choice["attestations"] = json!({"noCastingAbility":true,"hands":true});
    let (status, preview) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["ready"], true, "{preview}");

    let spark = "spell.phb-2024.fixture-spark";
    catalog
        .entry(&db, spark, "spell", 1, json!({"level":0}), true)
        .await;
    catalog.pin(&db, &table, character, spark, 1).await;
    let classes = [
        ("class.phb-2024.fixture-study", "int"),
        ("class.phb-2024.fixture-prayer", "wis"),
    ];
    let mut tracks = json!({});
    for (class, ability) in classes {
        catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":ability,"castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
        catalog.pin(&db, &table, character, class, 1).await;
        tracks[format!("{class}@official.phb-2024@1.3.0@1/spell-cantrips")] =
            json!([reference(spark, 1)]);
    }
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":classes.map(|(class,_)|reference(class,1))})).bind(json!({"spellSelectionTracks":tracks}))
        .bind(json!({"abilityScores":{"strength":10,"dexterity":12,"constitution":12,"intelligence":12,"wisdom":18,"charisma":10}})).execute(&db).await.unwrap();
    let (status, multiple) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":reference(spell,1)})),
        )
        .await;
    assert_eq!(status, 200, "{multiple}");
    let options = multiple["options"].as_array().unwrap();
    assert_eq!(options.len(), 2, "{multiple}");
    assert_ne!(options[0]["grantChoiceId"], options[1]["grantChoiceId"]);
    assert_ne!(options[0]["saveDc"], options[1]["saveDc"]);
    for profile in options {
        let dc = match profile["ability"].as_str() {
            Some("int") => 11,
            Some("wis") => 14,
            other => panic!("Unexpected ability {other:?}"),
        };
        assert_eq!(profile["saveDc"], dc);
        choice["attestations"] = json!({"hands":true});
        choice["grantChoiceId"] = profile["grantChoiceId"].clone();
        let (code, chosen) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{path}/preview"),
                Some(&json!({"selection":choice})),
            )
            .await;
        assert_eq!(code, 200, "{chosen}");
        assert_eq!(chosen["ready"], true, "{chosen}");
        assert_eq!(chosen["option"]["saveDc"], profile["saveDc"]);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_ritual_granted_by_a_feature_requires_time_and_never_uses_an_ordinary_slot(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    let spell = "spell.phb-2024.fixture-vigil";
    let source = "feature.phb-2024.fixture-tradition";
    let grant = json!({"version":1,"ritualOnly":true,"target":spell,"minLevel":1,"edition":"2014","castWithSlots":false,"freeComponents":"normal","freeConcentration":"normal"});
    catalog
        .entry(
            &db,
            source,
            "feature",
            1,
            json!({"spellGrants":[grant]}),
            true,
        )
        .await;
    catalog
        .entry(
            &db,
            spell,
            "spell",
            1,
            json!({"level":2,"ritual":true,"castingTime":{"amount":1,"unit":"action"},
        "components":{"verbal":true},"duration":{"kind":"instantaneous"},"range":{"kind":"self"}}),
            true,
        )
        .await;
    catalog.pin(&db, &table, character, source, 1).await;
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,'/spellGrants/0/target',$1,$3)")
        .bind(catalog.release).bind(source).bind(spell).execute(&db).await.unwrap();
    let pool = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1")
        .bind(character).bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
        .bind(json!({"level":3,"resources":[{"id":pool,"kind":"spellSlot","slotLevel":2,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    let route = format!("/characters/{character}/magic");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/options"),
            Some(&json!({"spell":reference(spell,1)})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let options = opts["options"].as_array().unwrap();
    assert_eq!(options.len(), 1, "{opts}");
    assert_eq!(options[0]["mode"], "ritual");
    assert_eq!(options[0]["additionalCastingMinutes"], 10);
    assert_eq!(options[0]["cost"], 0);
    assert!(options[0]["ability"].is_null());
    let choice = json!({"spell":reference(spell,1),"source":reference(source,1),"mode":"ritual","level":2,"attestations":{"voice":true}});
    let (_, preview) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{route}/preview"),
            Some(&json!({"selection":choice})),
        )
        .await;
    assert_eq!(preview["ready"], false, "{preview}");
    assert_eq!(preview["longCasting"]["canBegin"], true, "{preview}");
    let mut attested = choice;
    attested["attestations"]["ritualTime"] = json!(true);
    let send = async |op: Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &format!("{route}/commands"),
                Some(&op),
            )
            .await
    };
    let cmd = |op| json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,"expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":op});
    let (_,intent)=send(cmd(json!({"kind":"prepare","selection":attested,"expectedTurn":null,"expectedConcentrationId":null}))).await;
    let confirm = cmd(json!({"kind":"confirm","intentId":intent["intentId"],"intentRevision":1}));
    let (status, result) = send(confirm.clone()).await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(send(confirm).await.1, result);
    let balance:i32=sqlx::query_scalar("SELECT (state #>> '{resources,0,current}')::integer FROM grimoria.character_sheets WHERE character_id=$1").bind(character).fetch_one(&db).await.unwrap();
    assert_eq!(balance, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn projectile_defense_persists_per_cast_and_recipient_through_reporting(db: PgPool) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 15).await;
    let warded = table.character(&db, &table.other, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.glass-projectiles";
    let ward = "spell.phb-2024.glass-ward";
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    let base = json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},"components":{},"duration":{"kind":"instantaneous"}});
    let mut darts = base.clone();
    darts["castTraits"] = json!({"version":1,"automaticProjectiles":true});
    darts["castFormula"] = json!({"version":1,"kind":"damage","scale":"castLevel","addCastingModifier":false,"steps":[{"at":1,"count":1,"sides":4}]});
    catalog.entry(&db, spell, "spell", 1, darts, true).await;
    let mut block = base;
    block["castingTime"]["unit"] = json!("reaction");
    block["castReaction"] = json!({"version":1,"on":["magicMissile","incomingAttack"],"resolve":"applySourceUntilOwnTurn"});
    block["rules"] = json!({"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}]});
    catalog.entry(&db, ward, "spell", 1, block, true).await;
    let mut pools = Vec::new();
    for (actor, learned) in [(caster, spell), (warded, ward)] {
        for pin in [class, learned] {
            catalog.pin(&db, &table, actor, pin, 1).await;
        }
        let pool = Uuid::new_v4();
        pools.push(pool);
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
          .bind(actor).bind(json!({"classes":[reference(class,1)]}))
          .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[reference(learned,1)]}}))
          .bind(json!({"resources":[{"id":pool,"kind":"spellSlot","slotLevel":1,"current":4,"maximum":4}]})).execute(&db).await.unwrap();
    }
    let path = |id| format!("/characters/{id}/magic");
    let origin = format!("{}/commands", path(caster));
    let defense = format!("{}/commands", path(warded));
    let requests = format!("{}/reactions", path(warded));
    let (_, caster_opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{}/options", path(caster)),
            Some(&json!({"spell":reference(spell,1)})),
        )
        .await;
    assert_eq!(
        caster_opts["options"][0]["metaProfile"]["automaticProjectiles"], true,
        "{caster_opts}"
    );
    let (_, ward_opts) = table
        .request(
            &table.other,
            Method::POST,
            &format!("{}/options", path(warded)),
            Some(&json!({"spell":reference(ward,1)})),
        )
        .await;
    let (_, dm) = table
        .request(
            &table.dm,
            Method::POST,
            &format!("{}/options", path(warded)),
            Some(&json!({"spell":reference(ward,1)})),
        )
        .await;
    let env = |scope: &Value, rev: &Value, op: Value| json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":rev,"expectedSessionId":table.session,"expectedMembershipEpoch":scope["membershipEpoch"],"operation":op});
    let prepare = |source: &str, pool: Uuid, r: Option<&Value>| json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,"selection":{"spell":reference(source,1),"source":reference(class,1),"mode":"slot","level":1,"resourceId":pool,"reactionId":r,"targets":[{"kind":"description","text":"Una creatura dichiarata al tavolo"}]}});
    let (_, draft) = table
        .request(
            &table.player,
            Method::POST,
            &origin,
            Some(&env(
                &caster_opts,
                &json!(1),
                prepare(spell, pools[0], None),
            )),
        )
        .await;
    let id = &draft["intentId"];
    let (_, cast) = table
        .request(
            &table.player,
            Method::POST,
            &origin,
            Some(&env(
                &caster_opts,
                &json!(1),
                json!({"kind":"confirm","intentId":id,"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(cast["status"], "confirmed", "{cast}");
    let (rc,window)=table.request(&table.dm,Method::POST,&requests,Some(&env(&dm,&json!(1),json!({"kind":"open","trigger":"magicMissile","spell":reference(ward,1),"originCastId":id})))).await;
    assert_eq!(rc, 200, "{window}");
    let (_,report)=table.request(&table.player,Method::POST,&origin,Some(&env(&caster_opts,&cast["revision"],json!({"kind":"report","intentId":id,"intentRevision":cast["intentRevision"],"total":3})))).await;
    assert_eq!(report["status"], "resolved", "{report}");
    let health = format!("/magic/{}/health", id.as_str().unwrap());
    let protection = |panel: &Value, character: Uuid| {
        panel["results"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == character.to_string())
            .unwrap()["damageProtection"]
            .clone()
    };
    let (_, pending) = table.request(&table.dm, Method::GET, &health, None).await;
    assert_eq!(protection(&pending, warded), "pending");
    assert!(protection(&pending, caster).is_null());
    let hp = |character| format!("/characters/{character}/hp");
    let apply = |rev: &Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":rev,"expectedSessionId":table.session,
      "expectedMembershipEpoch":dm["membershipEpoch"],"castResult":{"castId":id,"resultIndex":0,"reportedTotal":3},"operation":{"kind":"damage","basis":"final","parts":[{"type":"force","amount":3}]}})
    };
    let (rc, pending_damage) = table
        .request(
            &table.dm,
            Method::POST,
            &hp(warded),
            Some(&apply(&json!(1))),
        )
        .await;
    assert_eq!(rc, 409, "{pending_damage}");
    assert!(
        pending_damage
            .to_string()
            .contains("reazione ai proiettili"),
        "{pending_damage}"
    );

    let (_, d) = table
        .request(
            &table.other,
            Method::POST,
            &defense,
            Some(&env(
                &ward_opts,
                &json!(1),
                prepare(ward, pools[1], Some(&window["id"])),
            )),
        )
        .await;
    let (rc, done) = table
        .request(
            &table.other,
            Method::POST,
            &defense,
            Some(&env(
                &ward_opts,
                &json!(1),
                json!({"kind":"confirm","intentId":d["intentId"],"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(rc, 200, "{done}");
    let (_, after) = table.request(&table.dm, Method::GET, &health, None).await;
    assert_eq!(protection(&after, warded), "prevented");
    assert!(protection(&after, caster).is_null());
    let (rc, message) = table
        .request(
            &table.dm,
            Method::POST,
            &hp(warded),
            Some(&apply(&done["revision"])),
        )
        .await;
    assert_eq!(rc, 409, "{message}");
    assert!(message.to_string().contains("proiettili"), "{message}");
    let (rc, other) = table
        .request(
            &table.dm,
            Method::POST,
            &hp(caster),
            Some(&apply(&cast["revision"])),
        )
        .await;
    assert_eq!(rc, 200, "{other}");
    // A second cast while the ward is active keeps the decision even if the table
    // removes the effect before reporting its physical result.
    let (_, second) = table
        .request(
            &table.player,
            Method::POST,
            &origin,
            Some(&env(
                &caster_opts,
                &other["revision"],
                prepare(spell, pools[0], None),
            )),
        )
        .await;
    let id = &second["intentId"];
    let (_, confirmed) = table
        .request(
            &table.player,
            Method::POST,
            &origin,
            Some(&env(
                &caster_opts,
                &other["revision"],
                json!({"kind":"confirm","intentId":id,"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(confirmed["status"], "confirmed", "{confirmed}");
    sqlx::query("UPDATE grimoria.character_sheets SET state=state-'effects' WHERE character_id=$1")
        .bind(warded)
        .execute(&db)
        .await
        .unwrap();
    let (_, report) = table
        .request(
            &table.player,
            Method::POST,
            &origin,
            Some(&env(
                &caster_opts,
                &confirmed["revision"],
                json!({"kind":"report","intentId":id,"intentRevision":2,"total":3}),
            )),
        )
        .await;
    assert_eq!(report["status"], "resolved", "{report}");
    let (_, after) = table
        .request(
            &table.dm,
            Method::GET,
            &format!("/magic/{}/health", id.as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(protection(&after, warded), "prevented");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_prepared_grant_offers_only_tagged_rituals_and_preserves_normal_requirements(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 15).await;
    let catalog = Catalog::install(&db, &table).await;
    let source = "trait.phb-2024.fixture-vigil";
    let spells = [
        "spell.phb-2024.fixture-song",
        "spell.phb-2024.fixture-light",
    ];
    let grants = spells.map(|spell| json!({"version":1,"alwaysPrepared":true,"target":spell,"minLevel":1,
        "edition":"2024","ability":"wis","freeLevel":1,"castWithSlots":true,"freeComponents":"none","freeConcentration":"none","targetScope":"self"}));
    catalog
        .entry(&db, source, "trait", 1, json!({"spellGrants":grants}), true)
        .await;
    for (i, spell) in spells.iter().enumerate() {
        catalog.entry(&db,spell,"spell",1,json!({"level":1,"ritual":i==0,"castingTime":{"amount":1,"unit":"action"},
            "components":{"verbal":true},"concentration":true,"duration":{"kind":"timed","amount":1,"unit":"minute"},"range":{"kind":"touch"}}),true).await;
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,$3,$1,$4)")
            .bind(catalog.release).bind(source).bind(format!("/spellGrants/{i}/target")).bind(spell).execute(&db).await.unwrap();
    }
    catalog.pin(&db, &table, character, source, 1).await;
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1")
        .bind(character).bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
        .bind(json!({"level":3,"resources":[{"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    for (i, spell) in spells.iter().enumerate() {
        let (status, response) = table
            .request(
                &table.player,
                Method::POST,
                &format!("/characters/{character}/magic/options"),
                Some(&json!({"spell":reference(spell,1)})),
            )
            .await;
        assert_eq!(status, 200, "{response}");
        let list = response["options"].as_array().unwrap();
        assert_eq!(list.len(), if i == 0 { 3 } else { 2 }, "{response}");
        let free = list.iter().find(|x| x["mode"] == "resource").unwrap();
        assert_eq!(free["components"], json!({}));
        assert_eq!(free["concentration"], false);
        if i == 0 {
            let ritual = list.iter().find(|x| x["mode"] == "ritual").unwrap();
            assert_eq!(ritual["components"]["verbal"], true);
            assert_eq!(ritual["concentration"], true);
            assert!(ritual["targetScope"].is_null());
            assert!(ritual["resourceId"].is_null());
            assert_eq!(ritual["additionalCastingMinutes"], 10);
            assert_eq!(ritual["cost"], 0);
        } else {
            assert!(list.iter().all(|x| x["mode"] != "ritual"));
        }
    }
}
