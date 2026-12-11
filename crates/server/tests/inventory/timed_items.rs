use super::{
    weapon_profiles::{adopt, grant, install, row},
    *,
};

const CHARM: &str = "magic-item.timed-gear.flame-charm";
const CROWN: &str = "magic-item.timed-gear.air-crown";
const BASH_SHIELD: &str = "magic-item.timed-gear.fire-shield";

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
            {"id":CHARM,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Flame Charm","description":"Synthetic example."}},"relations":[],
            "data":{"timedItemEffect":{"version":1,"timing":"bonusAction","presence":"touch","durationRounds":1,
                "defenses":[{"kind":"immunity","damageType":"fire"}]}}},
            {"id":CROWN,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Air Crown","description":"Synthetic example."}},"relations":[],
            "data":{"attunement":true,"timedItemEffect":{"version":1,"timing":"action","presence":"worn",
                "durationRounds":10,"whileEquipped":true,"dismissible":true,"endsOnIncapacitated":true,"flySpeed":60,
                "defenses":[{"kind":"resistance","damageType":"slashing"}]}}},
            {"id":"shield.timed-gear.shield","kind":"shield","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Shield","description":"Synthetic example."}},"relations":[],
            "data":{"armorBonus":2}},
            {"id":BASH_SHIELD,"kind":"magic-item","source":"timed-gear","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Fire Shield","description":"Synthetic example."}},"relations":[],
            "data":{"base":{"target":"shield.timed-gear.shield"},"attunement":true,
                "timedItemEffect":{"version":1,"timing":"bonusAction","presence":"held","durationRounds":10,
                "whileEquipped":true,"defenses":[{"kind":"immunity","damageType":"fire"}],"shieldBash":{"rangeFeet":5}}}}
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
async fn shield_bash_binds_a_physical_save_and_linked_damage_to_one_real_attack(db: PgPool) {
    let table = setup(db).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(
            json!({"level":9,"abilityScores":{"strength":18,"dexterity":14,"constitution":10,
            "intelligence":10,"wisdom":10,"charisma":10}}),
        )
        .execute(&table.db)
        .await
        .unwrap();
    let item = grant(&table, &reference(BASH_SHIELD)).await;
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
        json!({"title":"Colpo di scudo",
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
        .ok(&table.dm, &table.first, use_effect(&item, "held", &turn))
        .await;
    let view = combat_view(&table).await;
    let bash = &view["active"]["itemAttackReplacements"]["available"][0];
    assert_eq!(bash["dc"], 16, "{view}");
    let attempt = |target, feet| {
        json!({"participantId":source,"itemId":item,"itemRevision":bash["itemRevision"],
        "targetId":target,"pool":"action","attackNumber":2,"distanceFeet":feet,"visibleTarget":true,"shieldHeld":true})
    };
    assert_eq!(
        combat_command(&table, "prepareShieldBash", attempt(&target, 6))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    combat(&table, "prepareShieldBash", attempt(&target, 5)).await;
    assert_eq!(
        combat_command(&table, "prepareShieldBash", attempt(&creature, 5))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(pending["attackNumber"], 2);
    let rolls_path = format!("narrative/rolls/{}", pending["rollId"].as_str().unwrap());
    let (status, roll) = table
        .request(&table.second, Method::GET, &rolls_path, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{roll}");
    assert!(roll["dc"].is_null());
    let leave = json!({"replacementId":pending["id"],"bludgeoningTotal":9,"fireTotal":7});
    assert_eq!(
        combat_command(&table, "resolveShieldBash", leave.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    let player = table.view(&table.second, &table.second).await;
    let (status, answer) = table.request(&table.second, Method::PUT,
        &format!("{rolls_path}/{}", table.second.character),
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":15})).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        combat_view(&table).await["active"]["itemAttackReplacements"]["pending"][0]["saveRecorded"],
        true
    );
    combat(&table, "resolveShieldBash", leave.clone()).await;
    assert_eq!(
        combat_command(&table, "resolveShieldBash", leave).await.0,
        StatusCode::CONFLICT
    );
    let view = combat_view(&table).await;
    let linked = &view["active"]["creatureActionDamage"][0];
    assert_eq!(linked["targetId"], target);
    assert_eq!(linked["attackSource"], "notAttack");
    assert_eq!(
        linked["damage"],
        json!([{"type":"bludgeoning","amount":9},{"type":"fire","amount":7}])
    );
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
    assert_eq!(result["resolution"]["after"]["current"], 2);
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
            .any(|effect| effect["condition"] == "prone")
    );
    let (_status, public) = table
        .request(&table.first, Method::GET, "combat", Value::Null)
        .await;
    assert!(public["active"].get("itemAttackReplacements").is_none());

    for _ in 0..3 {
        combat(&table, "nextTurn", json!({})).await;
    }
    combat(&table, "prepareShieldBash", attempt(&creature, 5)).await;
    let view = combat_view(&table).await;
    let pending = &view["active"]["itemAttackReplacements"]["pending"][0];
    assert_eq!(pending["recordPhysicalSave"], true);
    let hit = |fire| json!({"replacementId":pending["id"],"physicalSaveTotal":16,"bludgeoningTotal":9,"fireTotal":fire});
    assert_eq!(
        combat_command(&table, "resolveShieldBash", hit(2)).await.0,
        StatusCode::BAD_REQUEST
    );
    combat(&table, "resolveShieldBash", hit(7)).await;
    let view = combat_view(&table).await;
    let linked = &view["active"]["creatureActionDamage"][0];
    assert_eq!(
        linked["damage"],
        json!([{"type":"bludgeoning","amount":4},{"type":"fire","amount":3}])
    );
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
            .any(|condition| condition == "prone")
    );
}
