use super::{
    weapon_profiles::{adopt, grant, install, row},
    *,
};

const CHARM: &str = "magic-item.timed-gear.flame-charm";
const CROWN: &str = "magic-item.timed-gear.air-crown";
const SAVE_DICE: &str = "spell.timed-gear.test-save-dice";
const MANTLE: &str = "magic-item.timed-gear.frost-mantle";

async fn setup(db: PgPool) -> Table {
    let table = Table::new(db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.account)
        .execute(&table.db)
        .await
        .unwrap();
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"demo.timed-gear","version":"1.0.0","name":"Timed Gear",
            "sources":[{"id":"timed-gear","name":"Timed Gear","family":"test","edition":"system"}],
            "languages":["en"],"dependencies":[]},
        "entries":[
            {"id":SAVE_DICE,"kind":"spell","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Physical Save Dice","description":"Synthetic example."}},"relations":[],
            "data":{"level":0,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"self"},
                "components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
                "effectLifecycle":{"version":1,"savingThrowAdvantages":["dex"],"physicalRollBonus":{
                    "scopes":["save"],"count":1,"sides":4,"sign":"subtract","consume":"nextEligibleRoll"}}}},
            {"id":CHARM,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Flame Charm","description":"Synthetic example."}},"relations":[],
            "data":{"timedItemEffect":{"version":1,"timing":"bonusAction","presence":"touch","durationRounds":1,
                "defenses":[{"kind":"immunity","damageType":"fire"}]}}},
            {"id":CROWN,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Air Crown","description":"Synthetic example."}},"relations":[],
            "data":{"attunement":true,"timedItemEffect":{"version":1,"timing":"action","presence":"worn",
                "durationRounds":10,"whileEquipped":true,"dismissible":true,"endsOnIncapacitated":true,"flySpeed":60,
                "defenses":[{"kind":"resistance","damageType":"slashing"}],
                "conditionCleansing":{"timing":"bonusAction","rangeFeet":10,"allowSelf":false,"conditions":["poisoned"]}}}},
            {"id":MANTLE,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Frost Mantle","description":"Synthetic example."}},"relations":[],
            "data":{"attunement":true,"timedItemEffect":{"version":1,"timing":"bonusAction","presence":"worn",
                "durationRounds":10,"whileEquipped":true,"attackReplacement":{"rangeFeet":10,"saveAbility":"dex",
                    "dcAbility":"wis","damage":[{"type":"cold","dice":{"count":2,"sides":8,"bonus":1}}],
                    "successDamage":"none","failedCondition":"poisoned"}}}}
        ]
    });
    let mut invalid = pack.clone();
    invalid["entries"][0]["data"]["charges"] = json!({"maximum":1,"recharge":"dawn"});
    assert_eq!(
        install(&table, invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, uploaded) = install(&table, pack).await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    adopt(&table, vec![uploaded["releaseId"].clone()]).await;
    table
}

fn reference(entry_id: &str) -> Value {
    json!({"packId":"demo.timed-gear","packVersion":"1.0.0","entryId":entry_id,"revision":1})
}

async fn combat_view(table: &Table) -> Value {
    let (status, data) = table
        .request(&table.dm, Method::GET, "combat", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    data
}

async fn combat(table: &Table, kind: &str, payload: Value) {
    let (status, result) = combat_command(table, kind, payload).await;
    assert_eq!(status, StatusCode::OK, "{result}");
}

async fn combat_command(table: &Table, kind: &str, payload: Value) -> (StatusCode, Value) {
    let view = combat_view(table).await;
    table
        .request(
            &table.dm,
            Method::POST,
            "combat/commands",
            json!({
                "commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
                "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
                "encounterId":view["active"]["id"],"expectedSessionId":view["sessionId"],
                "expectedMembershipEpoch":view["membershipEpoch"],
            }),
        )
        .await
}

async fn gear(table: &Table, who: &Member, item: &Value) -> Value {
    row(&table.view(&table.dm, who).await, item)["gear"]["timedItemEffect"].clone()
}

fn use_effect(item: &Value, presence: &str, turn: &Value) -> Value {
    json!({"kind":"invokeItemEffect","itemId":item,"selection":{
        "presence":presence,"expectedTurn":turn,"confirmAction":true,
    }})
}

async fn damage(table: &Table, damage_type: &str) -> Value {
    let path = format!("characters/{}/hp", table.first.character);
    let (status, view) = table
        .request(&table.dm, Method::GET, &path, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let (status, result) = table.request(&table.dm, Method::POST, &format!("{path}/preview"), json!({
        "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":{"kind":"damage","basis":"original",
        "parts":[{"type":damage_type,"amount":9}]},
    })).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result["resolution"]["parts"][0]["finalAmount"].clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn timed_items_use_exact_turn_and_retain_dawn_through_transfer(db: PgPool) {
    let table = setup(db).await;
    let first = grant(&table, &reference(CHARM)).await;
    let other = grant(&table, &reference(CHARM)).await;
    combat(&table, "startEncounter", json!({"title":"Incontro sintetico","characters":[table.first.character,table.second.character]})).await;
    let view = combat_view(&table).await;
    let pc = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(table.first.character))
        .unwrap();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&pc["id"]) {
            20
        } else {
            10
        };
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let turn = gear(&table, &table.first, &first).await["expectedTurn"].clone();
    assert!(turn.is_object());
    let operation = use_effect(&first, "touch", &turn);
    let intent = table
        .intent(&table.dm, &table.first, operation.clone())
        .await;
    let competitor = table.intent(&table.other_dm, &table.first, operation).await;
    assert_eq!(
        table
            .submit(&table.dm, &table.first, intent.clone(), true)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(damage(&table, "fire").await, 9);
    let (one, two) = tokio::join!(
        table.submit(&table.dm, &table.first, intent.clone(), false),
        table.submit(&table.other_dm, &table.first, competitor.clone(), false),
    );
    assert!(
        matches!(
            (one.0, two.0),
            (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
        ),
        "{one:?} {two:?}"
    );
    let (winner, input, receipt) = if one.0 == StatusCode::OK {
        (&table.dm, intent, one)
    } else {
        (&table.other_dm, competitor, two)
    };
    assert_eq!(
        table.submit(winner, &table.first, input, false).await,
        receipt
    );
    assert_eq!(damage(&table, "fire").await, 0);
    assert_eq!(
        gear(&table, &table.first, &first).await["pendingDawn"],
        true
    );
    assert_eq!(
        gear(&table, &table.first, &other).await["pendingDawn"],
        false
    );
    combat(&table, "nextTurn", json!({})).await;
    assert_eq!(damage(&table, "fire").await, 0);
    combat(&table, "nextTurn", json!({})).await;
    assert_eq!(damage(&table, "fire").await, 9);
    let view = table.view(&table.first, &table.first).await;
    let recipient = table.token(&table.second).await;
    let offer = table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"offerItem","itemId":first,
        "expectedItemRevision":row(&view,&first)["revision"],"recipientId":recipient,"quantity":1}),
        )
        .await["offerId"]
        .clone();
    table
        .ok(
            &table.second,
            &table.second,
            json!({"kind":"acceptOffer","offerId":offer,"expectedOfferRevision":1}),
        )
        .await;
    assert_eq!(
        gear(&table, &table.second, &first).await["pendingDawn"],
        true
    );
    let dawn = json!({"kind":"attestItemEffectDawn","itemId":first,"occurrence":1});
    let attempt = table
        .intent(&table.second, &table.second, dawn.clone())
        .await;
    assert_eq!(
        table
            .submit(&table.second, &table.second, attempt, false)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    table.ok(&table.dm, &table.second, dawn).await;
    assert_eq!(
        gear(&table, &table.second, &first).await["dawnOccurrence"],
        1
    );
    assert_eq!(
        gear(&table, &table.second, &first).await["pendingDawn"],
        false
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn timed_items_worn_profile_stops_on_suppression_or_dismissal(db: PgPool) {
    let mut table = setup(db).await;
    let item = grant(&table, &reference(CROWN)).await;
    let use_crown = use_effect(&item, "worn", &Value::Null);
    let denied = table
        .intent(&table.dm, &table.first, use_crown.clone())
        .await;
    assert_eq!(
        table.submit(&table.dm, &table.first, denied, false).await.0,
        StatusCode::CONFLICT
    );
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        )
        .await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"attune","itemId":item,"attuned":true,
        "overrideReason":"Sintonia in prova isolata"}),
        )
        .await;
    table.ok(&table.dm, &table.first, use_crown).await;
    let effect = gear(&table, &table.first, &item).await["activeEffectId"].clone();
    assert!(effect.is_string());
    table.router = grimoria_server::platform::router(table.db.clone());
    assert_eq!(damage(&table, "slashing").await, 4);
    let flight = async |table: &Table| {
        let (status, result) = table
            .request(
                &table.first,
                Method::GET,
                &format!("characters/{}/sheet", table.first.character),
                Value::Null,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{result}");
        for effect in result["state"]["effects"].as_array().into_iter().flatten() {
            assert!(effect.get("timedItem").is_none());
            assert!(effect.get("reference").is_none());
            assert!(effect.get("declaredModifiers").is_none());
        }
        result["runtimeStatistics"]["values"]["movement.fly"]["value"].clone()
    };
    assert_eq!(flight(&table).await, 60.0);
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(json!({"magicSuppression":{"items":{(item.as_str().unwrap()):[Uuid::new_v4()]}}}))
        .execute(&table.db)
        .await
        .unwrap();
    assert_eq!(damage(&table, "slashing").await, 9);
    assert_eq!(flight(&table).await, Value::Null);
    sqlx::query("UPDATE grimoria.character_sheets SET state=state - 'magicSuppression' WHERE character_id=$1")
        .bind(table.first.character).execute(&table.db).await.unwrap();
    assert_eq!(flight(&table).await, 60.0);
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"dismissItemEffect","itemId":item}),
        )
        .await;
    assert_eq!(flight(&table).await, Value::Null);
    assert_eq!(gear(&table, &table.first, &item).await["pendingDawn"], true);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn item_attack_replacement_uses_homebrew_range_dc_dice_and_save_consequences(db: PgPool) {
    let table = setup(db).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(
            json!({"level":9,"abilityScores":{"strength":18,"dexterity":14,"constitution":10,
            "intelligence":10,"wisdom":16,"charisma":10}}),
        )
        .execute(&table.db)
        .await
        .unwrap();
    let item = grant(&table, &reference(MANTLE)).await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        )
        .await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"attune","itemId":item,"attuned":true,
        "overrideReason":"Sintonia in prova isolata"}),
        )
        .await;
    combat(
        &table,
        "startEncounter",
        json!({"title":"Attacco sostitutivo",
        "characters":[table.first.character,table.second.character],"creatures":[
            {"name":"Bersaglio sintetico","kind":"enemy","maxHp":24,"quantity":1}
        ]}),
    )
    .await;
    let view = combat_view(&table).await;
    let participants = view["active"]["participants"].as_array().unwrap();
    let character = |member: &Member| {
        participants
            .iter()
            .find(|row| row["characterId"] == json!(member.character))
            .unwrap()["id"]
            .clone()
    };
    let source = character(&table.first);
    let target = character(&table.second);
    let creature = participants
        .iter()
        .find(|row| row["name"] == "Bersaglio sintetico")
        .unwrap()["id"]
        .clone();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&source) {
            20
        } else {
            10
        };
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let turn = gear(&table, &table.first, &item).await["expectedTurn"].clone();
    table
        .ok(&table.dm, &table.first, use_effect(&item, "worn", &turn))
        .await;
    let view = combat_view(&table).await;
    let profile = &view["active"]["itemAttackReplacements"]["available"][0];
    assert_eq!(profile["dc"], 15, "{view}");
    assert_eq!(profile["saveAbility"], "dex");
    let effect = |target: &Value| {
        json!({"participantId":target,"operation":"apply","effect":{
            "name":"","description":"","reference":reference(SAVE_DICE),"concentration":false,"modifiers":[]
        }})
    };
    combat(&table, "condition", effect(&target)).await;
    let attempt = |target, feet| {
        json!({"participantId":source,"itemId":item,"itemRevision":profile["itemRevision"],
        "targetId":target,"pool":"action","attackNumber":2,"attestedAttackCount":2,"distanceFeet":feet,"visibleTarget":true,"presence":"worn"})
    };
    assert_eq!(
        combat_command(&table, "prepareItemAttackReplacement", attempt(&target, 11))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let mut invalid_ordinal = attempt(&target, 10);
    invalid_ordinal["attestedAttackCount"] = json!(1);
    assert_eq!(
        combat_command(&table, "prepareItemAttackReplacement", invalid_ordinal)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    combat(&table, "prepareItemAttackReplacement", attempt(&target, 10)).await;
    assert_eq!(
        combat_command(
            &table,
            "prepareItemAttackReplacement",
            attempt(&creature, 10)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(pending["attackNumber"], 2);
    assert_eq!(pending["attestedAttackCount"], 2);
    assert_eq!(
        pending["damage"],
        json!([{"type":"cold","dice":{"count":2,"sides":8,"bonus":1}}])
    );
    let rolls_path = format!("narrative/rolls/{}", pending["rollId"].as_str().unwrap());
    let (status, roll) = table
        .request(&table.second, Method::GET, &rolls_path, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{roll}");
    assert_eq!(roll["stat"], "saving-throw.dex");
    assert!(roll["dc"].is_null());
    let token = &roll["recipients"][0]["physicalDice"]["token"];
    assert!(token.is_string());
    assert_eq!(roll["recipients"][0]["mode"], "advantage");
    let leave = json!({"replacementId":pending["id"],"damageTotals":[12]});
    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", leave.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    let player = table.view(&table.second, &table.second).await;
    let (status, answer) = table.request(&table.second, Method::PUT,
        &format!("{rolls_path}/{}", table.second.character),
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":14,"expectedPhysicalDice":token})).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let mut invalid_damage = leave.clone();
    invalid_damage["damageTotals"] = json!([18]);
    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", invalid_damage)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        combat_view(&table).await["active"]["itemAttackReplacements"]["pending"][0]["recordedSaveSucceeded"],
        false
    );
    combat(&table, "condition", effect(&target)).await;
    combat(&table, "resolveItemAttackReplacement", leave.clone()).await;
    let result: Value = sqlx::query_scalar(
        "SELECT resolution FROM grimoria.combat_item_attack_replacements WHERE id=$1::uuid",
    )
    .bind(pending["id"].as_str().unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(result["savingThrow"]["id"], pending["rollId"]);
    assert_eq!(result["savingThrow"]["mode"], "advantage");
    assert_eq!(result["savingThrow"]["total"], 14);
    let dice_remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.character_sheets s
         CROSS JOIN LATERAL jsonb_array_elements(s.state->'effects') effect
         WHERE s.character_id=$1 AND effect ? 'physicalBonusNonce'",
    )
    .bind(table.second.character)
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(dice_remaining, 1);

    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", leave)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let view = combat_view(&table).await;
    let linked = &view["active"]["creatureActionDamage"][0];
    assert_eq!(linked["targetId"], target);
    assert_eq!(linked["attackSource"], "notAttack");
    assert_eq!(linked["damage"], json!([{"type":"cold","amount":12}]));
    let (status, hp) = table
        .request(
            &table.dm,
            Method::GET,
            &format!("characters/{}/hp", table.second.character),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{hp}");
    let path = format!("characters/{}/hp", table.second.character);
    let apply = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedRevision":hp["revision"],
        "expectedSessionId":hp["sessionId"],"expectedMembershipEpoch":hp["membershipEpoch"],
        "creatureActionResultId":linked["id"],"operation":{"kind":"damage","basis":"original","parts":linked["damage"]}});
    let (status, result) = table
        .request(&table.dm, Method::POST, &path, apply.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["resolution"]["after"]["current"], 6);
    assert_eq!(
        table.request(&table.dm, Method::POST, &path, apply).await,
        (status, result)
    );
    let (status, effects) = table
        .request(
            &table.second,
            Method::GET,
            &format!("characters/{}/effects", table.second.character),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{effects}");
    assert!(
        effects["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|effect| effect["condition"] == "poisoned")
    );
    let (_status, public) = table
        .request(&table.first, Method::GET, "combat", Value::Null)
        .await;
    assert!(public["active"].get("itemAttackReplacements").is_none());

    for _ in 0..3 {
        combat(&table, "nextTurn", json!({})).await;
    }
    combat(
        &table,
        "economy",
        json!({"participantId":source,"poolId":"action",
        "operation":"spend","amount":1,"confirm":true}),
    )
    .await;
    let view = combat_view(&table).await;
    let payment = &view["active"]["itemAttackReplacements"]["available"][0]["payments"][0];
    assert_eq!(payment["available"], false);
    assert!(payment["recordedActionId"].is_string());
    let mut recorded = attempt(&creature, 10);
    recorded["recordedActionId"] = payment["recordedActionId"].clone();
    combat(&table, "condition", effect(&creature)).await;
    combat(&table, "prepareItemAttackReplacement", recorded).await;
    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(pending["recordPhysicalSave"], true);
    let offer = &pending["physicalSaveOffer"];
    let token = &offer["physicalDice"]["token"];
    assert!(token.is_string());
    assert_eq!(offer["mode"], "advantage");
    let hit = |damage_totals: Value| {
        json!({"replacementId":pending["id"],"physicalSaveTotal":15,
        "expectedPhysicalDice":token,"expectedMode":"advantage","damageTotals":damage_totals})
    };
    let wrong = json!({"replacementId":pending["id"],"physicalSaveTotal":15,
        "expectedPhysicalDice":token,"expectedMode":"normal","damageTotals":[]});
    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", wrong)
            .await
            .0,
        StatusCode::CONFLICT
    );

    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", hit(json!([12])))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let command = json!({
        "commandId":Uuid::new_v4(),"protocolVersion":1,"kind":"resolveItemAttackReplacement",
        "payload":hit(json!([])),"expectedRevision":view["active"]["revision"],
        "encounterId":view["active"]["id"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],
    });
    let receipt = table
        .request(&table.dm, Method::POST, "combat/commands", command.clone())
        .await;
    assert_eq!(receipt.0, StatusCode::OK, "{}", receipt.1);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "combat/commands", command)
            .await,
        receipt
    );
    let result: Value = sqlx::query_scalar(
        "SELECT resolution FROM grimoria.combat_item_attack_replacements WHERE id=$1::uuid",
    )
    .bind(pending["id"].as_str().unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(result["savingThrow"]["total"], 15);
    assert_eq!(result["savingThrow"]["mode"], "advantage");
    assert_eq!(
        result["savingThrow"]["bonusDice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );
    assert!(result["savingThrow"]["id"].is_string());
    assert!(result["resultId"].is_null());
    let view = combat_view(&table).await;
    assert_eq!(view["active"]["creatureActionDamage"], json!([]));
    let member = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == creature)
        .unwrap();
    assert!(
        !member["conditions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|condition| condition == "poisoned")
    );

    for _ in 0..3 {
        combat(&table, "nextTurn", json!({})).await;
    }
    combat(&table, "condition", effect(&creature)).await;
    combat(
        &table,
        "condition",
        json!({"participantId":creature,"operation":"apply",
        "effect":{"condition":"paralyzed"}}),
    )
    .await;
    let active = combat_view(&table).await;
    let mut automatic = attempt(&creature, 10);
    automatic["itemRevision"] =
        active["active"]["itemAttackReplacements"]["available"][0]["itemRevision"].clone();
    combat(&table, "prepareItemAttackReplacement", automatic).await;
    let active = combat_view(&table).await;
    let opportunity = &active["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(opportunity["physicalSaveOffer"]["automaticFailure"], true);
    assert!(opportunity["physicalSaveOffer"]["physicalDice"].is_null());
    combat(
        &table,
        "resolveItemAttackReplacement",
        json!({
            "replacementId":opportunity["id"],"physicalSaveTotal":99,"damageTotals":[12]
        }),
    )
    .await;
    let persisted: Value = sqlx::query_scalar(
        "SELECT resolution FROM grimoria.combat_item_attack_replacements WHERE id=$1::uuid",
    )
    .bind(opportunity["id"].as_str().unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(persisted["automaticFailure"], true);
    assert_eq!(persisted["succeeded"], false);
    assert!(persisted["savingThrow"].is_null());
    assert!(persisted["total"].is_null());
    assert_eq!(persisted["damage"], json!([{"type":"cold","amount":12}]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn item_cleansing_removes_only_the_selected_standalone_condition(db: PgPool) {
    let table = setup(db).await;
    let item = grant(&table, &reference(CROWN)).await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        )
        .await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"attune","itemId":item,"attuned":true,
        "overrideReason":"Sintonia in prova isolata"}),
        )
        .await;
    combat(&table,"startEncounter",json!({"title":"Purificazione sintetica","characters":[table.first.character,table.second.character],
        "creatures":[{"name":"Creatura sintetica","kind":"enemy","maxHp":24,"quantity":1}]})).await;
    let view = combat_view(&table).await;
    let participants = view["active"]["participants"].as_array().unwrap();
    let pc = |member: &Member| {
        participants
            .iter()
            .find(|row| row["characterId"] == json!(member.character))
            .unwrap()["id"]
            .clone()
    };
    let source = pc(&table.first);
    let target = pc(&table.second);
    let creature = participants
        .iter()
        .find(|row| row["kind"] == "enemy")
        .unwrap()["id"]
        .clone();
    let add = async |participant: &Value, name: &str, condition: Option<&str>, modifiers: Value| {
        combat(&table,"condition",json!({"participantId":participant,"operation":"apply",
            "effect":{"name":name,"description":"","concentration":false,"condition":condition,"modifiers":modifiers}})).await;
    };
    add(&target, "Veleno A", Some("poisoned"), json!([])).await;
    add(&target, "Veleno B", Some("poisoned"), json!([])).await;
    add(
        &target,
        "Veleno e velocità",
        Some("poisoned"),
        json!([{"kind":"walk","amount":5}]),
    )
    .await;
    add(&target, "Fascino", Some("charmed"), json!([])).await;
    add(&target, "Malattia narrata", None, json!([])).await;
    add(
        &creature,
        "Veleno della creatura",
        Some("poisoned"),
        json!([]),
    )
    .await;
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&source) {
            20
        } else {
            10
        };
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let view = combat_view(&table).await;
    assert_eq!(view["active"]["itemConditionCleansing"], json!([]));
    let turn = gear(&table, &table.first, &item).await["expectedTurn"].clone();
    table
        .ok(&table.dm, &table.first, use_effect(&item, "worn", &turn))
        .await;
    let view = combat_view(&table).await;
    let profile = &view["active"]["itemConditionCleansing"][0];
    assert_eq!(
        profile["profile"],
        json!({"timing":"bonusAction","rangeFeet":10,"allowSelf":false,"conditions":["poisoned"],"diseaseAtTable":false})
    );
    let member = |view: &Value, id: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .unwrap()
            .clone()
    };
    let target_view = member(&view, &target);
    let effect = |name| {
        target_view["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    };
    assert_eq!(effect("Veleno A")["cleansableCondition"], "poisoned");
    assert!(effect("Veleno e velocità")["cleansableCondition"].is_null());
    let input = |name, distance| {
        json!({"participantId":source,"itemId":item,"itemRevision":profile["itemRevision"],
        "targetId":target,"effectId":effect(name)["id"],"expectedSheetRevision":target_view["sheetRevision"],
        "presence":"worn","distanceFeet":distance,"visibleTarget":true})
    };
    for (payload, status) in [
        (input("Veleno A", 11), StatusCode::BAD_REQUEST),
        (input("Veleno e velocità", 10), StatusCode::CONFLICT),
        (input("Fascino", 10), StatusCode::CONFLICT),
        (input("Malattia narrata", 10), StatusCode::CONFLICT),
    ] {
        assert_eq!(
            combat_command(&table, "cleanseItemCondition", payload)
                .await
                .0,
            status
        );
    }
    let mut stale = input("Veleno A", 10);
    stale["expectedSheetRevision"] = json!(1);
    assert_eq!(
        combat_command(&table, "cleanseItemCondition", stale)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let mut disease = input("Veleno A", 10);
    disease["disease"] = json!("Malattia narrata");
    assert_eq!(
        combat_command(&table, "cleanseItemCondition", disease)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let before = combat_view(&table).await;
    assert_eq!(
        before["active"]["itemConditionCleansing"][0]["itemId"],
        item
    );
    combat(&table, "cleanseItemCondition", input("Veleno A", 10)).await;
    let cleared = combat_view(&table).await;
    let target_now = member(&cleared, &target);
    let labels: Vec<_> = target_now["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert!(!labels.contains(&"Veleno A"));
    assert!(
        labels.contains(&"Veleno B")
            && labels.contains(&"Veleno e velocità")
            && labels.contains(&"Malattia narrata")
    );
    assert_eq!(cleared["active"]["itemConditionCleansing"], json!([]));
    assert_eq!(
        combat_command(&table, "cleanseItemCondition", input("Veleno B", 10))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, public) = table
        .request(&table.second, Method::GET, "combat", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{public}");
    assert!(public["active"].get("itemConditionCleansing").is_none());
    for _ in 0..3 {
        combat(&table, "nextTurn", json!({})).await;
    }
    let member_now = member(&combat_view(&table).await, &creature);
    combat(&table,"cleanseItemCondition",json!({"participantId":source,"itemId":item,"itemRevision":profile["itemRevision"],
        "targetId":creature,"effectId":member_now["effects"][0]["id"],"presence":"worn","distanceFeet":10,"visibleTarget":true})).await;
    assert_eq!(
        member(&combat_view(&table).await, &creature)["effects"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn automatically_failed_player_save_resolves_item_replacement_without_dice(db: PgPool) {
    let table = setup(db).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(
            json!({"level":9,"abilityScores":{"strength":18,"dexterity":14,"constitution":10,
            "intelligence":10,"wisdom":16,"charisma":10}}),
        )
        .execute(&table.db)
        .await
        .unwrap();
    let item = grant(&table, &reference(MANTLE)).await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        )
        .await;
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"attune","itemId":item,"attuned":true,
        "overrideReason":"Sintonia in prova sintetica"}),
        )
        .await;
    combat(&table, "startEncounter", json!({
        "title":"Sostituzione sintetica","characters":[table.first.character,table.second.character]
    })).await;
    let view = combat_view(&table).await;
    let member = |character| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(character))
            .unwrap()
    };
    let caster = &member(table.first.character)["id"];
    let target = &member(table.second.character)["id"];
    for (row, total) in [
        (member(table.first.character), 20),
        (member(table.second.character), 10),
    ] {
        combat(
            &table,
            "initiative",
            json!({"rowId":row["rowId"],"total":total}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let turn = gear(&table, &table.first, &item).await["expectedTurn"].clone();
    table
        .ok(&table.dm, &table.first, use_effect(&item, "worn", &turn))
        .await;
    for modifier in [
        json!({"reference":reference(SAVE_DICE)}),
        json!({"condition":"paralyzed"}),
    ] {
        let mut effect = json!({"name":"","description":"","concentration":false,"modifiers":[]});
        for (key, value) in modifier.as_object().unwrap() {
            effect[key] = value.clone();
        }
        combat(
            &table,
            "condition",
            json!({"participantId":target,"operation":"apply","effect":effect}),
        )
        .await;
    }
    let view = combat_view(&table).await;
    let profile = &view["active"]["itemAttackReplacements"]["available"][0];
    combat(&table, "prepareItemAttackReplacement", json!({
        "participantId":caster,"targetId":target,"itemId":item,"itemRevision":profile["itemRevision"],
        "attackNumber":1,"attestedAttackCount":1,"pool":"action","distanceFeet":5,"visibleTarget":true,"presence":"worn",
    })).await;
    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert!(pending["recordedSaveSucceeded"].is_null());
    let roll_id = &pending["rollId"];
    let path = format!("narrative/rolls/{}", roll_id.as_str().unwrap());
    let (status, roll) = table
        .request(&table.second, Method::GET, &path, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{roll}");
    assert!(roll["dc"].is_null());
    assert_eq!(roll["recipients"][0]["automaticFailure"], true);
    assert!(roll["recipients"][0]["physicalDice"].is_null());

    let request = json!({"replacementId":pending["id"],"damageTotals":[12]});
    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", request.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    let response_path = format!("{path}/{}", table.second.character);
    let own = table.view(&table.second, &table.second).await;
    let dm = table.view(&table.dm, &table.second).await;
    let illicit = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":own["membershipEpoch"],"expectedRevision":1,"action":"answer","total":99});
    assert_eq!(
        table
            .request(&table.second, Method::PUT, &response_path, illicit)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let judgment = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":dm["membershipEpoch"],"expectedRevision":1,"action":"confirmFailure"});
    let recorded = table
        .request(&table.dm, Method::PUT, &response_path, judgment.clone())
        .await;
    assert_eq!(recorded.0, StatusCode::OK, "{}", recorded.1);
    assert_eq!(
        table
            .request(&table.dm, Method::PUT, &response_path, judgment)
            .await,
        recorded
    );

    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(pending["recordedSaveSucceeded"], false);
    assert_eq!(pending["recordedAutomaticFailure"], true);
    let mut supplied_total = request.clone();
    supplied_total["physicalSaveTotal"] = json!(99);
    assert_eq!(
        combat_command(&table, "resolveItemAttackReplacement", supplied_total)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let command = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":"resolveItemAttackReplacement",
        "payload":request,"expectedRevision":view["active"]["revision"],"encounterId":view["active"]["id"],
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
    let result = table
        .request(&table.dm, Method::POST, "combat/commands", command.clone())
        .await;
    assert_eq!(result.0, StatusCode::OK, "{}", result.1);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "combat/commands", command)
            .await,
        result
    );
    let saved: Value = sqlx::query_scalar(
        "SELECT resolution FROM grimoria.combat_item_attack_replacements WHERE id=$1::uuid",
    )
    .bind(pending["id"].as_str().unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(
        saved["saveDecision"],
        json!({"rollId":roll_id,"kind":"automaticFailure"})
    );
    assert_eq!(saved["automaticFailure"], true);
    assert_eq!(saved["succeeded"], false);
    assert!(saved["total"].is_null());
    assert!(saved["savingThrow"].is_null());
    assert_eq!(saved["damage"], json!([{"type":"cold","amount":12}]));
    let (_, sheet) = table
        .request(
            &table.second,
            Method::GET,
            &format!("characters/{}/effects", table.second.character),
            Value::Null,
        )
        .await;
    assert!(
        sheet["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|effect| effect["physicalRollBonus"]["sides"] == 4)
    );
}
