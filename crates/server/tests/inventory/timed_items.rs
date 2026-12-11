use super::{
    weapon_profiles::{adopt, grant, install, row},
    *,
};

const CHARM: &str = "magic-item.timed-gear.flame-charm";
const CROWN: &str = "magic-item.timed-gear.air-crown";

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
                "defenses":[{"kind":"resistance","damageType":"slashing"}]}}}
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
    let view = combat_view(table).await;
    let (status, result) = table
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
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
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
