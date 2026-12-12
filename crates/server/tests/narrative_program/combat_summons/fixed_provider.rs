use super::*;

const PROVIDER: &str = "creature.earthen.bound-guardian";

async fn setup_item(db: &PgPool) -> (Fixture, Uuid) {
    let (f, release, _, _) = setup_with_pack(db, "loseControl", |pack| {
        let weapon_pack: Value = serde_json::from_str(include_str!(
            "../../../../../contracts/rules/fixtures/balanced-weapon.json"
        ))
        .unwrap();
        pack["manifest"]["sources"]
            .as_array_mut()
            .unwrap()
            .push(weapon_pack["manifest"]["sources"][0].clone());
        let entries = pack["entries"].as_array_mut().unwrap();
        let item = entries.iter_mut().find(|row| row["id"] == ITEM).unwrap();
        item["data"]["base"] = json!({"target":"weapon.balance.practice-blade"});
        item["data"]["weaponBonusAllocation"] =
            json!({"version":1,"total":3,"trigger":"firstAttackOnOwnTurn"});
        item["data"]["summon"] = json!({
            "version":1,
            "statBlock":{"packId":"demo.earthen","packVersion":"1.0.0","entryId":PROVIDER,"revision":1},
            "rangeFeet":30,"endsOnDeath":true,"dismissAction":"bonusAction",
            "initiative":"afterController","durationMinutes":1440,"persistsBetweenEncounters":true,
            "itemActivation":{"action":"action","requiresEquipped":true,"requiresHeld":true,"recoverAtDawn":true},
        });
        entries.extend(
            weapon_pack["entries"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["kind"] != "magic-item")
                .cloned(),
        );
    })
    .await;
    (f, release)
}

async fn install_provider(f: &Fixture, version: &str, revision: i32, hp: u8) -> Uuid {
    let package = json!({
        "manifest":{"schemaVersion":1,"id":"demo.earthen","version":version,"name":"Usi elementali",
            "sources":[{"id":"earthen","name":"Guardian witnesses","edition":"2024","family":"test"}],
            "languages":["en"],"dependencies":[]},
        "entries":[{"id":PROVIDER,"kind":"creature","source":"earthen","revision":revision,"visibility":"dm",
            "translations":{"en":{"name":"Earthen Guardian","description":"Synthetic provider."}},
            "data":{"statBlock":{"size":"large","type":"elemental","alignment":"neutral",
                "armorClass":17,"hitPoints":hp,"movement":[{"mode":"walk","feet":30}]}}, "relations":[]}]
    });
    let response = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(package),
    )
    .await;
    let status = response.status();
    let value = body(response).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    serde_json::from_value(value["releaseId"].clone()).unwrap()
}

async fn select(f: &Fixture, expected: &[Uuid], release_ids: &[Uuid]) {
    let response = call(
        &f.app,
        &f.dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","expectedReleaseIds":expected,"releaseIds":release_ids})),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
}

async fn inventory_view(f: &Fixture, character: Uuid) -> Value {
    let result = call(
        &f.app,
        &f.dm,
        Method::GET,
        &format!("{}/characters/{character}/inventory", f.base),
        None,
    )
    .await;
    assert_eq!(result.status(), StatusCode::OK);
    body(result).await
}

async fn inventory_command(f: &Fixture, character: Uuid, operation: Value) -> Value {
    let view = inventory_view(f, character).await;
    let response = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/characters/{character}/inventory", f.base),
        Some(json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})),
    )
    .await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

async fn acquire(f: &Fixture, character: Uuid) -> Uuid {
    let resource = inventory_command(
        f,
        character,
        json!({"kind":"assign","reward":{"kind":"grantItem",
        "quantity":1,"distribution":"each","item":{"reference":reference(ITEM)}}}),
    )
    .await;
    let item: Uuid = serde_json::from_value(resource["itemId"].clone()).unwrap();
    inventory_command(
        f,
        character,
        json!({"kind":"equip","itemId":item,"equipped":true}),
    )
    .await;
    inventory_command(
        f,
        character,
        json!({"kind":"attune","itemId":item,"attuned":true,"overrideReason":"Sintonia osservata."}),
    )
    .await;
    item
}

async fn option(f: &Fixture, item: Uuid) -> Option<Value> {
    let response = call(
        &f.app,
        &f.dm,
        Method::GET,
        &format!("{}/combat/summons", f.base),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    body(response).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["itemId"] == json!(item))
        .cloned()
}

async fn take_turn(f: &Fixture) -> (Value, Value) {
    let original = snapshot(f, &f.dm).await;
    let mut ids = Vec::new();
    for (idx, player) in f.players[..2].iter().enumerate() {
        let row = participants(&original)
            .iter()
            .find(|part| part["characterId"] == json!(player.character))
            .unwrap();
        ids.push(row["id"].clone());
        apply(
            f,
            &f.dm,
            "initiative",
            json!({"rowId":row["rowId"], "total":20-idx}),
        )
        .await;
    }
    apply(f, &f.dm, "startTurns", json!({})).await;
    (ids.remove(0), snapshot(f, &f.dm).await)
}

fn action_ready(view: &Value, participant: &Value) -> bool {
    participants(view)
        .iter()
        .find(|row| row["id"] == *participant)
        .unwrap()["economy"]["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pool| pool["id"] == "action")
        .unwrap()["available"]
        == true
}

fn from_option(choice: &Value, attest_holding: bool) -> Value {
    let mut payload = json!({"source":{"kind":"item","itemId":choice["itemId"],
                                      "itemRevision":choice["itemRevision"],"characterId":choice["characterId"],
                                      "expectedProvider":choice["provider"]},"placement":placement()});
    if attest_holding {
        payload["heldAtTable"] = json!(true);
    }
    payload
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_item_provider_is_selected_exactly_and_rechecked_before_payment(db: PgPool) {
    let (f, source) = setup_item(&db).await;
    let exact = install_provider(&f, "1.0.0", 1, 21).await;
    let substitute = install_provider(&f, "1.1.0", 2, 45).await;
    let character = f.players[0].character.unwrap();
    let item = acquire(&f, character).await;
    let (participant, start) = take_turn(&f).await;
    assert!(action_ready(&start, &participant));

    let absent = option(&f, item).await.unwrap();
    assert_eq!(absent["ready"], false);
    assert!(absent["provider"].is_null());
    assert_eq!(absent["holding"], "unobserved");
    let no_provider = command(&start, "summon", from_option(&absent, true));
    assert_eq!(
        send(&f, &f.dm, &no_provider).await.status(),
        StatusCode::CONFLICT
    );

    select(&f, &[source], &[source, exact]).await;
    let available = option(&f, item).await.unwrap();
    assert_eq!(available["ready"], true);
    let pinned = json!({"releaseId":exact,"entryId":PROVIDER,"revision":1});
    assert_eq!(available["provider"], pinned);
    let staged = snapshot(&f, &f.dm).await;
    let mut stale_provider = from_option(&available, true);
    stale_provider["source"]["expectedProvider"]["releaseId"] = json!(substitute);
    assert_eq!(
        send(&f, &f.dm, &command(&staged, "summon", stale_provider))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let old_confirmation = command(&staged, "summon", from_option(&available, true));
    select(&f, &[source, exact], &[source, substitute]).await;
    assert_eq!(
        send(&f, &f.dm, &old_confirmation).await.status(),
        StatusCode::CONFLICT
    );
    let other_printing = option(&f, item).await.unwrap();
    assert_eq!(other_printing["ready"], false);
    assert!(other_printing["provider"].is_null());
    assert_eq!(other_printing["itemRevision"], available["itemRevision"]);
    assert_eq!(other_printing["dawnPending"], false);
    let rejected = snapshot(&f, &f.dm).await;
    assert!(action_ready(&rejected, &participant));
    assert!(summons(&rejected).is_empty());

    select(&f, &[source, substitute], &[source, exact]).await;
    inventory_command(
        &f,
        character,
        json!({"kind":"equip","itemId":item,"equipped":false}),
    )
    .await;
    let unequipped = option(&f, item).await.unwrap();
    assert_eq!(unequipped["provider"], pinned);
    assert_eq!(unequipped["ready"], false);
    let unattached = command(
        &snapshot(&f, &f.dm).await,
        "summon",
        from_option(&unequipped, true),
    );
    assert_eq!(
        send(&f, &f.dm, &unattached).await.status(),
        StatusCode::CONFLICT
    );
    inventory_command(
        &f,
        character,
        json!({"kind":"equip","itemId":item,"equipped":true}),
    )
    .await;
    let now = option(&f, item).await.unwrap();
    let ready = snapshot(&f, &f.dm).await;
    let without_holding = command(&ready, "summon", from_option(&now, false));
    assert_eq!(
        send(&f, &f.dm, &without_holding).await.status(),
        StatusCode::CONFLICT
    );
    let forbidden = command(
        &snapshot(&f, &f.players[0]).await,
        "summon",
        from_option(&now, true),
    );
    assert_eq!(
        send(&f, &f.players[0], &forbidden).await.status(),
        StatusCode::FORBIDDEN
    );
    let before = snapshot(&f, &f.dm).await;
    assert!(action_ready(&before, &participant));
    let activate = command(&before, "summon", from_option(&now, true));
    let applied = send(&f, &f.dm, &activate).await;
    assert_eq!(applied.status(), StatusCode::OK, "{}", body(applied).await);
    let after = snapshot(&f, &f.dm).await;
    let summoned = summons(&after);
    assert_eq!(summoned.len(), 1);
    assert_eq!(summoned[0]["reference"], pinned);
    assert_eq!(summoned[0]["maxHp"], 21);
    assert_eq!(after["active"]["log"][0]["detail"]["heldAtTable"], true);
    assert!(!action_ready(&after, &participant));
    let item_state = option(&f, item).await.unwrap();
    assert_eq!(item_state["dawnPending"], true);

    // The acquired creature keeps the original provider even if the campaign
    // later replaces that release. A retry of the settled command adds nothing.
    select(&f, &[source, exact], &[source, substitute]).await;
    assert_eq!(send(&f, &f.dm, &activate).await.status(), StatusCode::OK);
    let preserved = snapshot(&f, &f.dm).await;
    let persisted = summons(&preserved);
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0]["id"], summoned[0]["id"]);
    assert_eq!(persisted[0]["reference"], pinned);
    assert_eq!(persisted[0]["maxHp"], 21);
    assert!(option(&f, item).await.unwrap()["provider"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_item_summon_honors_the_recorded_holding_revision(db: PgPool) {
    let (f, source) = setup_item(&db).await;
    let provider = install_provider(&f, "1.0.0", 1, 21).await;
    select(&f, &[source], &[source, provider]).await;
    let character = f.players[0].character.unwrap();
    let item = acquire(&f, character).await;
    let (participant, active) = take_turn(&f).await;
    let choice = option(&f, item).await.unwrap();
    let encounter: Uuid = serde_json::from_value(active["active"]["id"].clone()).unwrap();
    let participant_id: Uuid = serde_json::from_value(participant.clone()).unwrap();
    // A previous attack has allocated the weapon's bonus. Only subsequent
    // public records of holding or releasing it may change this observation.
    sqlx::query("INSERT INTO grimoria.weapon_bonus_allocations
        (campaign_id,encounter_id,visit,participant_id,character_id,item_id,source_release_id,source,total,armor)
        SELECT $1,$2,max(visit),$3,$4,$5,$6,$7,3,0 FROM grimoria.combat_visits WHERE encounter_id=$2")
        .bind(f.campaign).bind(encounter).bind(participant_id).bind(character).bind(item)
        .bind(source).bind(reference(ITEM)).execute(&db).await.unwrap();
    inventory_command(
        &f,
        character,
        json!({"kind":"holdAllocatedWeapon","itemId":item,"held":false}),
    )
    .await;
    let released = option(&f, item).await.unwrap();
    assert_eq!(released["holding"], "released");
    assert_eq!(released["ready"], false);
    assert_eq!(released["itemRevision"], choice["itemRevision"]);
    let before = snapshot(&f, &f.dm).await;
    let contradictory = command(&before, "summon", from_option(&released, true));
    assert_eq!(
        send(&f, &f.dm, &contradictory).await.status(),
        StatusCode::CONFLICT
    );
    assert!(action_ready(&snapshot(&f, &f.dm).await, &participant));
    assert_eq!(option(&f, item).await.unwrap()["dawnPending"], false);

    inventory_command(
        &f,
        character,
        json!({"kind":"holdAllocatedWeapon","itemId":item,"held":true}),
    )
    .await;
    let held = option(&f, item).await.unwrap();
    assert_eq!(held["holding"], "held");
    assert_eq!(held["ready"], true);
    let by_record = command(
        &snapshot(&f, &f.dm).await,
        "summon",
        from_option(&held, false),
    );
    let applied = send(&f, &f.dm, &by_record).await;
    assert_eq!(applied.status(), StatusCode::OK, "{}", body(applied).await);
    let last = snapshot(&f, &f.dm).await;
    assert_eq!(summons(&last).len(), 1);
    assert!(
        last["active"]["log"][0]["detail"]
            .get("heldAtTable")
            .is_none()
    );
    assert!(!action_ready(&last, &participant));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_item_summon_rechecks_the_creators_membership_after_preview(db: PgPool) {
    let (f, source) = setup_item(&db).await;
    let provider = install_provider(&f, "1.0.0", 1, 21).await;
    select(&f, &[source], &[source, provider]).await;
    let player = &f.players[0];
    let item = acquire(&f, player.character.unwrap()).await;
    let (participant, active) = take_turn(&f).await;
    assert!(action_ready(&active, &participant));
    let choice = option(&f, item).await.unwrap();
    assert_eq!(choice["ready"], true);
    let staged = command(&active, "summon", from_option(&choice, true));

    let response = call(
        &f.app,
        &f.dm,
        Method::DELETE,
        &format!("{}/members/{}", f.base, player.id),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(option(&f, item).await.is_none());
    assert_eq!(
        send(&f, &f.dm, &staged).await.status(),
        StatusCode::CONFLICT
    );
    assert!(summons(&snapshot(&f, &f.dm).await).is_empty());
    let ready: bool = sqlx::query_scalar(
        "SELECT coalesce(runtime->>'summonDawnPending','false')='false'
         FROM grimoria.inventory_items WHERE id=$1 AND campaign_id=$2",
    )
    .bind(item)
    .bind(f.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(ready);
}
