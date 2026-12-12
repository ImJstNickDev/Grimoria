use super::{
    magic_suppression::{effect_command, fight_command},
    qualified::{Catalog, reference},
    *,
};

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn transformed_object_returns_to_original_deposit_after_concentration_loss(db: PgPool) {
    exercise(db, Case::Loss).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn stabilized_object_form_survives_suppression_and_encounter_close_then_returns_on_dispel(
    db: PgPool,
) {
    exercise(db, Case::Sustain).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_item_pickup_and_transformation_cannot_both_claim_the_same_object(db: PgPool) {
    exercise(db, Case::Compete).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_creature_at_zero_stays_transformed_until_death_returns_the_object(db: PgPool) {
    exercise(db, Case::Death).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn object_form_2014_shares_the_casters_current_turn_and_ends_at_zero(db: PgPool) {
    exercise(db, Case::SharedZero).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn object_form_2014_resumes_the_shared_turn_then_stabilizes_without_a_second_turn(
    db: PgPool,
) {
    exercise(db, Case::SharedSustain).await;
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Loss,
    Sustain,
    Compete,
    Death,
    SharedZero,
    SharedSustain,
}

fn command(view: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],"operation":operation})
}

async fn get(table: &Table, actor: &Actor, path: &str) -> Value {
    let (status, result) = table.request(actor, Method::GET, path, None).await;
    assert_eq!(status, 200, "{result}");
    result
}

async fn post(table: &Table, actor: &Actor, path: &str, input: &Value) -> Value {
    let (status, result) = table.request(actor, Method::POST, path, Some(input)).await;
    assert_eq!(status, 200, "{path} {result}");
    result
}

async fn exercise(db: PgPool, case: Case) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 15).await;
    let owner = table.character(&db, &table.other, 12).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-object-caster";
    let spell = "spell.phb-2024.fixture-transformed-object";
    let form = "creature.phb-2024.fixture-object-wolf";
    let over_limit = "creature.phb-2024.fixture-object-bear";
    let shared = matches!(case, Case::SharedZero | Case::SharedSustain);
    let profile = match case {
        Case::SharedZero | Case::SharedSustain => {
            json!({"initiative":"withController","endsAtZero":true,"maximumChallenge":9})
        }
        Case::Loss => json!({"initiative":"afterController","maximumChallenge":0.25}),
        _ => json!({"initiative":"afterController"}),
    };
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    let form_ref = reference(form, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "components":{},"range":{"kind":"distance","feet":60},"school":"transmutation",
        "concentration":true,"duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
        "transformation":{"version":1,"hitPoints":"retainedTemporary","retain":["hitDice"],"equipment":"melded",
            "targetSave":"willingOrFailedSave","concentrationCompletion":"untilDispelled","endsOnDeath":true},
        "objectToCreature":profile
    }),true).await;
    catalog.entry(&db,form,"creature",1,json!({"statBlock":{"size":"medium","type":"beast","challenge":0.25,
        "armorClass":13,"hitPoints":11,"movement":[{"mode":"walk","feet":40}],"abilities":{"str":12,"dex":15,"con":12,"int":3,"wis":12,"cha":6}}}),true).await;
    if case == Case::Loss {
        catalog.entry(&db,over_limit,"creature",1,json!({"statBlock":{"size":"medium","type":"beast","challenge":0.5,
            "armorClass":12,"hitPoints":13,"movement":[{"mode":"walk","feet":30}],"abilities":{"str":12,"dex":12,"con":12,"int":3,"wis":12,"cha":6}}}),true).await;
    }
    for entry in [class, spell] {
        catalog.pin(&db, &table, caster, entry, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    let suppression = if matches!(case, Case::Sustain | Case::SharedSustain) {
        Some(
            super::transformations::start_suppressor(&db, &table, &catalog, class, &class_ref)
                .await
                .0,
        )
    } else {
        None
    };

    let inventory = format!("/characters/{owner}/inventory");
    let item = effect_command(
        &table,
        &inventory,
        json!({"kind":"assign","reward":{"kind":"grantItem",
        "distribution":"each","quantity":1,"item":{"name":"Statua di legno"}}}),
    )
    .await["itemId"]
        .clone();
    let view = get(&table, &table.other, &inventory).await;
    let dropped = post(
        &table,
        &table.other,
        &inventory,
        &command(
            &view,
            json!({"kind":"dropItem","itemId":item,
        "expectedItemRevision":view["items"][0]["revision"],"quantity":1,"context":"Atrio"}),
        ),
    )
    .await;
    assert_eq!(dropped["itemId"], item);
    let deposit = dropped["depositId"].clone();
    let dropped_view = get(&table, &table.other, &inventory).await;
    let dropped_row = &dropped_view["deposits"][0];
    assert_eq!(dropped_row["items"][0]["id"], item);

    fight_command(
        &table,
        "startEncounter",
        json!({"title":"Prova della statua","mode":"hidden","characters":[caster,owner]}),
    )
    .await;
    let combat = get(&table, &table.dm, "/combat").await;
    let caster_row = combat["active"]["participants"][0]["rowId"].clone();
    let owner_row = combat["active"]["participants"][1]["rowId"].clone();
    fight_command(&table, "initiative", json!({"rowId":caster_row,"total":20})).await;
    fight_command(&table, "initiative", json!({"rowId":owner_row,"total":10})).await;
    fight_command(&table, "startTurns", json!({})).await;

    let magic = format!("/characters/{caster}/magic");
    let options = post(
        &table,
        &table.player,
        &format!("{magic}/options"),
        &json!({"spell":spell_ref}),
    )
    .await;
    assert!(
        options["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "object" && r["id"] == item),
        "{options}"
    );
    let casts = format!("{magic}/commands");
    let prepared=post(&table,&table.player,&casts,&command(&options,json!({"kind":"prepare","expectedTurn":options["expectedTurn"],
        "expectedConcentrationId":options["concentrationId"],"selection":{"spell":spell_ref,"source":class_ref,"mode":"slot","level":1,
        "resourceId":slot,"turnPool":"action","targets":[{"kind":"object","id":item}]}}))).await;
    let cast=post(&table,&table.player,&casts,&command(&options,json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":prepared["intentRevision"]}))).await;
    let effects_route = format!("/magic/{}/effects", cast["intentId"].as_str().unwrap());
    let effect = get(&table, &table.dm, &effects_route).await;
    assert!(effect["targets"].as_array().unwrap().is_empty());
    let choice = &effect["objectForm"];
    assert_eq!(choice["objectId"], item);
    assert_eq!(choice["available"], true);
    let apply_path = format!("{effects_route}/object-form");
    let forms = get(&table, &table.dm, &format!("{apply_path}?size=medium")).await;
    assert!(
        forms["forms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["form"] == form_ref)
    );
    let filtered = get(&table, &table.dm, &format!("{apply_path}?size=tiny")).await;
    assert!(filtered["forms"].as_array().unwrap().is_empty());
    let apply = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":effect["membershipEpoch"],
        "expectedSessionId":effect["sessionId"],"castRevision":effect["castRevision"],"encounterId":choice["encounterId"],
        "encounterRevision":choice["encounterRevision"],"objectId":item,"objectRevision":choice["objectRevision"],
        "form":form_ref,"size":"medium","distanceFeet":20,"confirmedAtTable":true});
    for (field, invalid) in [
        ("objectId", json!(Uuid::new_v4())),
        ("size", json!("tiny")),
        ("distanceFeet", json!(61)),
    ] {
        let mut bad = apply.clone();
        bad[field] = invalid;
        let (status, result) = table
            .request(&table.dm, Method::POST, &apply_path, Some(&bad))
            .await;
        assert_eq!(status, 409, "{result}");
    }
    if case == Case::Loss {
        let reference = reference(over_limit, 1);
        assert!(
            forms["forms"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["form"] != reference)
        );
        let mut bad = apply.clone();
        bad["form"] = reference;
        let (status, result) = table
            .request(&table.dm, Method::POST, &apply_path, Some(&bad))
            .await;
        assert_eq!(status, 409, "{result}");
    }
    if case == Case::Compete {
        let pickup = command(
            &dropped_view,
            json!({"kind":"pickupItem","depositId":deposit,"itemId":item,
            "expectedDepositRevision":dropped_row["revision"],"expectedItemRevision":dropped_row["items"][0]["revision"],"quantity":1}),
        );
        let (transformed, picked) = tokio::join!(
            table.request(&table.dm, Method::POST, &apply_path, Some(&apply)),
            table.request(&table.other, Method::POST, &inventory, Some(&pickup))
        );
        assert_ne!(
            transformed.0 == 200,
            picked.0 == 200,
            "{transformed:?} {picked:?}"
        );
        if picked.0 == 200 {
            assert_eq!(
                get(&table, &table.other, &inventory).await["items"][0]["id"],
                item
            );
            assert_eq!(
                get(&table, &table.dm, &effects_route).await["objectForm"]["available"],
                false
            );
        } else {
            assert!(
                get(&table, &table.other, &inventory).await["deposits"][0]["items"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        return;
    }

    let receipt = post(&table, &table.dm, &apply_path, &apply).await;
    assert_eq!(post(&table, &table.dm, &apply_path, &apply).await, receipt);
    let creature = &receipt["participantId"];
    let combat = get(&table, &table.dm, "/combat").await;
    let members = combat["active"]["participants"].as_array().unwrap();
    let new = members.iter().find(|row| row["id"] == *creature).unwrap();
    assert_eq!(new["transformedObject"], item);
    assert_eq!(new["controller"], json!(caster));
    assert_eq!(new["hp"], 11);
    let row = new["rowId"].clone();
    if shared {
        assert_eq!(row, caster_row);
        assert!(new["initiativeFollows"].is_null());
        let player = get(&table, &table.player, "/combat").await;
        assert!(
            player["active"]["participants"]
                .as_array()
                .unwrap()
                .iter()
                .any(|participant| {
                    participant["id"] == *creature && participant["turnActive"] == true
                })
        );
    } else {
        assert_ne!(row, caster_row);
        assert_eq!(new["initiativeFollows"], caster_row);
        fight_command(&table, "nextTurn", json!({})).await;
        assert_eq!(
            get(&table, &table.dm, "/combat").await["active"]["currentRow"],
            row
        );
    }
    let active_inventory = get(&table, &table.other, &inventory).await;
    assert!(
        active_inventory["deposits"][0]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let return_deposit = |view: &Value| {
        command(
            view,
            json!({"kind":"returnDeposit","depositId":deposit,
        "expectedDepositRevision":view["deposits"][0]["revision"]}),
        )
    };
    let (status, denied) = table
        .request(
            &table.other,
            Method::POST,
            &inventory,
            Some(&return_deposit(&active_inventory)),
        )
        .await;
    assert_eq!(status, 409, "{denied}");
    let caster_effects = format!("/characters/{caster}/effects");
    let focus = get(&table, &table.dm, &caster_effects).await["concentration"]["id"].clone();
    if let Some(zone) = suppression {
        let (caster_row, owner_row) = if case == Case::SharedSustain {
            fight_command(
                &table,
                "magicSuppression",
                json!({"participantId":creature,"sourceId":zone,
                    "target":{"kind":"creature"},"enabled":true}),
            )
            .await;
            fight_command(&table, "conclude", json!({})).await;
            let parked = get(&table, &table.dm, "/combat/summons").await;
            let pending = parked["parked"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["summonId"] == *creature)
                .unwrap();
            assert_eq!(pending["initiative"], "withController");
            assert_eq!(pending["endsAtZero"], true);
            fight_command(
                &table,
                "startEncounter",
                json!({"title":"Ritorno durante la concentrazione","mode":"hidden","characters":[caster,owner]}),
            )
            .await;
            let combat = get(&table, &table.dm, "/combat").await;
            let caster_row = combat["active"]["participants"][0]["rowId"].clone();
            let owner_row = combat["active"]["participants"][1]["rowId"].clone();
            fight_command(&table, "initiative", json!({"rowId":caster_row,"total":20})).await;
            fight_command(&table, "initiative", json!({"rowId":owner_row,"total":10})).await;
            fight_command(&table, "startTurns", json!({})).await;
            fight_command(
                &table,
                "restoreSummon",
                json!({"summonId":creature,"position":"Atrio","unoccupied":true}),
            )
            .await;
            let player = get(&table, &table.player, "/combat").await;
            assert!(
                player["active"]["participants"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|participant| {
                        participant["id"] == *creature
                            && participant["rowId"] == caster_row
                            && participant["turnActive"] == true
                    })
            );
            (caster_row, owner_row)
        } else {
            (caster_row, owner_row)
        };
        fight_command(
            &table,
            "magicSuppression",
            json!({"participantId":creature,"sourceId":zone,
            "target":{"kind":"creature"},"enabled":true}),
        )
        .await;
        let combat = get(&table, &table.dm, "/combat").await;
        let bypass = json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":combat["membershipEpoch"],
            "expectedSessionId":combat["sessionId"],
            "expectedRevision":combat["active"]["revision"],
            "encounterId":combat["active"]["id"],"kind":"magicSuppression",
            "payload":{"participantId":creature,"sourceId":zone,
                "target":{"kind":"summon"},"enabled":false}
        });
        let (status, denied) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&bypass))
            .await;
        assert_eq!(status, 400, "{denied}");
        let hidden = get(&table, &table.player, "/combat").await;
        assert!(
            hidden["active"]["participants"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["id"] != *creature)
        );
        effect_command(
            &table,
            &caster_effects,
            json!({"kind":"completeFormConcentration","concentrationId":focus,
            "maintainedRounds":600,"confirmedAtTable":true}),
        )
        .await;
        if shared {
            let suppressed = get(&table, &table.dm, "/combat").await;
            let rooms = suppressed["active"]["rows"].as_array().unwrap();
            let former = rooms.iter().find(|row| row["id"] == caster_row).unwrap();
            assert!(!former["members"].as_array().unwrap().contains(creature));
            let split = rooms
                .iter()
                .find(|row| row["members"].as_array().unwrap().contains(creature))
                .unwrap();
            assert_ne!(split["id"], caster_row);
            assert_eq!(split["total"], 20);
            assert_eq!(suppressed["active"]["currentRow"], caster_row);
        }
        fight_command(
            &table,
            "magicSuppression",
            json!({"participantId":creature,"sourceId":zone,
            "target":{"kind":"creature"},"enabled":false}),
        )
        .await;
        let restored = get(&table, &table.dm, "/combat").await;
        let creature_view = restored["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *creature)
            .unwrap();
        assert!(creature_view["antimagicZones"].is_null());
        assert!(creature_view["magicSuppressedSummon"].is_null());
        assert!(creature_view["controller"].is_null());
        assert!(creature_view["initiativeFollows"].is_null());
        assert_eq!(creature_view["summonControlLost"], true);
        if shared {
            fight_command(&table, "nextTurn", json!({})).await;
            assert_eq!(
                get(&table, &table.dm, "/combat").await["active"]["currentRow"],
                owner_row
            );
        } else {
            assert_eq!(creature_view["rowId"], row);
        }
        fight_command(&table, "conclude", json!({})).await;
        assert!(
            get(&table, &table.other, &inventory).await["deposits"][0]["items"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        fight_command(
            &table,
            "startEncounter",
            json!({"title":"Ritorno della statua","mode":"hidden","characters":[caster,owner]}),
        )
        .await;
        fight_command(
            &table,
            "restoreSummon",
            json!({"summonId":creature,"position":"Atrio","unoccupied":true}),
        )
        .await;
        let view = get(&table, &table.dm, "/combat").await;
        let same = view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *creature)
            .unwrap();
        assert_eq!(same["hp"], 11);
        assert!(same["controller"].is_null());
        assert!(same["initiativeFollows"].is_null());
        fight_command(
            &table,
            "dispelObjectForm",
            json!({"participantId":creature,"summonId":creature}),
        )
        .await;
    } else if matches!(case, Case::Death | Case::SharedZero) {
        fight_command(&table,"creatureHp",json!({"participantId":creature,
            "operation":{"kind":"damage","basis":"final","parts":[{"type":"generic","amount":11}]}})).await;
        if case == Case::Death {
            let combat = get(&table, &table.dm, "/combat").await;
            let zero = combat["active"]["participants"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == *creature)
                .unwrap();
            assert_eq!(zero["hp"], 0);
            assert_eq!(zero["transformedObject"], item);
            fight_command(
                &table,
                "creatureLife",
                json!({"participantId":creature,"dead":true,"reason":"Morte risolta al tavolo"}),
            )
            .await;
        }
        assert!(get(&table, &table.dm, &caster_effects).await["concentration"].is_null());
    } else {
        let current = get(&table, &table.player, &caster_effects).await;
        post(
            &table,
            &table.player,
            &caster_effects,
            &command(
                &current,
                json!({"kind":"endConcentration","concentrationId":focus}),
            ),
        )
        .await;
    }
    let ended = get(&table, &table.dm, "/combat").await;
    assert!(
        ended["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != *creature)
    );
    let returned = get(&table, &table.other, &inventory).await;
    assert_eq!(returned["deposits"][0]["id"], deposit);
    assert_eq!(returned["deposits"][0]["items"][0]["id"], item);
    assert_eq!(returned["deposits"][0]["items"][0]["quantity"], 1);
    post(&table, &table.other, &inventory, &return_deposit(&returned)).await;
    assert_eq!(
        get(&table, &table.other, &inventory).await["items"][0]["id"],
        item
    );
}
