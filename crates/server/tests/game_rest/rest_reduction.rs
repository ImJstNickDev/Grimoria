use super::{
    qualified::{Catalog, reference},
    *,
};

const STRENGTH: &str = "effect.phb-2024.fixture-rest-strength";
const ORDINARY: &str = "effect.phb-2024.fixture-rest-ordinary";
const OUTSIDE: &str = "effect.phb-2024.fixture-rest-outside";
const BLOCKED: &str = "effect.phb-2024.fixture-rest-blocked";
const CAUSE: &str = "effect.phb-2024.fixture-origin-poison";
const UNRELATED: &str = "effect.phb-2024.fixture-unrelated-poison";

async fn post_effect(table: &Table, path: &str, operation: Value) -> (StatusCode, Value) {
    let (status, view) = table.request(&table.dm, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let request = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],
        "expectedMembershipEpoch":view["membershipEpoch"], "operation":operation,
    });
    table
        .request(&table.dm, Method::POST, path, Some(&request))
        .await
}

fn effect(source: &str, modifiers: &[Value]) -> Value {
    json!({"name":source,"description":"","reference":reference(source,1),
        "concentration":false,"modifiers":modifiers})
}

fn reduction(source: &str, amount: u32, cause: Option<&Value>) -> Value {
    let mut modifier = json!({"kind":"restReduction","amount":amount});
    if let Some(cause) = cause {
        modifier["causeEffectId"] = cause.clone();
    }
    effect(source, &[modifier])
}

async fn add(table: &Table, path: &str, effect: Value) -> Value {
    let (status, reply) = post_effect(table, path, json!({"kind":"apply","effect":effect})).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let (status, view) = table.request(&table.dm, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    view["effects"].as_array().unwrap().last().unwrap()["id"].clone()
}

async fn sheet(table: &Table, character: Uuid, strength: i32, maximum: u32) {
    let path = format!("/characters/{character}/sheet");
    let (status, view) = table.request(&table.player, Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"]["hitPoints"]["maximum"], maximum, "{view}");
    assert_eq!(
        view["runtimeStatistics"]["values"]["ability.str"]["value"].as_f64(),
        Some(f64::from(strength))
    );
    assert_eq!(
        view["runtimeStatistics"]["values"]["ability.str.modifier"]["value"].as_f64(),
        Some(f64::from((strength - 10).div_euclid(2)))
    );
}

async fn declare(
    table: &Table,
    character: Uuid,
    kind: &str,
    confirmation: Option<&Value>,
) -> (Value, Value) {
    let mut input = table.declaration(&[character], kind).await;
    if let Some(confirmation) = confirmation {
        input["participants"][0]["confirmedReductions"] = json!([confirmation]);
    }
    let (status, result) = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    (input, result)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_reduction_bounds_reject_untouched_commands_and_allow_clamping(db: PgPool) {
    const BOUNDED: &str = "effect.phb-2024.fixture-rest-physical-range";
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    add_hit_dice(&db, character).await;
    let catalog = Catalog::install(&db, &table).await;
    catalog
        .entry(
            &db,
            BOUNDED,
            "effect",
            1,
            json!({"restReduction":{
                "version":1,"stat":"hpMaximum","restoration":"long",
                "minimum":22,"minimumAmount":4,"maximumAmount":24,
            }}),
            true,
        )
        .await;
    let path = format!("/characters/{character}/effects");
    let read = async || {
        let (status, view) = table.request(&table.dm, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    };
    let initial = read().await;
    for amount in [1, 3, 25] {
        let (status, reply) = post_effect(
            &table,
            &path,
            json!({"kind":"apply","effect":reduction(BOUNDED,amount,None)}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
        assert_eq!(read().await, initial);
    }
    let id = add(&table, &path, reduction(BOUNDED, 4, None)).await;
    sheet(&table, character, 10, 22).await;
    let applied = read().await;
    for amount in [3, 25] {
        let (status, reply) = post_effect(
            &table,
            &path,
            json!({"kind":"correct","effectId":id,"effect":reduction(BOUNDED,amount,None)}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
        assert_eq!(read().await, applied);
    }
    let (status, reply) = post_effect(
        &table,
        &path,
        json!({"kind":"correct","effectId":id,"effect":reduction(BOUNDED,24,None)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    sheet(&table, character, 10, 22).await;
    let (command, receipt) = declare(&table, character, "long", None).await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&command))
            .await,
        (StatusCode::OK, receipt)
    );
    sheet(&table, character, 10, 24).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn rest_recovers_only_source_bound_health_and_ability_reductions(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    add_hit_dice(&db, character).await;
    let catalog = Catalog::install(&db, &table).await;
    for (source, data) in [
        (
            STRENGTH,
            json!({"restReduction":{"version":1,"stat":"str","restoration":"shortOrLong","maximumAmount":4}}),
        ),
        (
            ORDINARY,
            json!({"restReduction":{"version":1,"stat":"hpMaximum","restoration":"long"}}),
        ),
        (
            OUTSIDE,
            json!({"restReduction":{"version":1,"stat":"hpMaximum","restoration":"longOutsideSource","maximumAmount":4}}),
        ),
        (
            BLOCKED,
            json!({"restReduction":{"version":1,"stat":"hpMaximum","restoration":"longAfterSourceCondition",
                                        "blockingCondition":"poisoned","blockingEffect":{"target":CAUSE}}}),
        ),
        (
            CAUSE,
            json!({"effectLifecycle":{"version":1,"condition":{"kind":"poisoned","edition":"2024"}}}),
        ),
        (
            UNRELATED,
            json!({"effectLifecycle":{"version":1,"condition":{"kind":"poisoned","edition":"2024"}}}),
        ),
    ] {
        catalog.entry(&db, source, "effect", 1, data, true).await;
    }
    sqlx::query("INSERT INTO grimoria.catalog_relations VALUES ($1,$2,'/restReduction/blockingEffect/target',$1,$3)")
        .bind(catalog.release).bind(BLOCKED).bind(CAUSE).execute(&db).await.unwrap();

    let effects = format!("/characters/{character}/effects");
    let (status, _) = post_effect(
        &table,
        &effects,
        json!({"kind":"apply","effect":reduction(STRENGTH,5,None)}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    add(&table, &effects, reduction(STRENGTH, 2, None)).await;
    let ordinary = add(&table, &effects, reduction(ORDINARY, 4, None)).await;
    let outside = add(&table, &effects, reduction(OUTSIDE, 3, None)).await;
    let cause = add(&table, &effects, effect(CAUSE, &[])).await;
    let unrelated = add(&table, &effects, effect(UNRELATED, &[])).await;
    let (status, _) = post_effect(
        &table,
        &effects,
        json!({"kind":"apply","effect":reduction(BLOCKED,2,Some(&unrelated))}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    add(&table, &effects, reduction(BLOCKED, 2, Some(&cause))).await;
    sheet(&table, character, 8, 15).await;

    let (status, reply) = post_effect(
        &table,
        &effects,
        json!({"kind":"correct","effectId":ordinary,"effect":reduction(ORDINARY,5,None)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    sheet(&table, character, 8, 14).await;
    declare(&table, character, "short", None).await;
    sheet(&table, character, 10, 14).await;
    let path = format!("/characters/{character}/rests");
    let (status, summary) = table.request(&table.player, Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(
        summary["pending"][0]["changes"]["before"]["restReductions"][0]["target"],
        "str"
    );
    assert!(
        summary["pending"][0]["changes"]["after"]["restReductions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["target"] != "str")
    );
    declare(&table, character, "long", None).await;
    sheet(&table, character, 10, 19).await;

    let (status, reply) =
        post_effect(&table, &effects, json!({"kind":"end","effectId":cause})).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    declare(&table, character, "long", None).await;
    sheet(&table, character, 10, 21).await;

    let (command, receipt) = declare(&table, character, "long", Some(&outside)).await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&command))
            .await,
        (StatusCode::OK, receipt)
    );
    sheet(&table, character, 10, 24).await;
    let state: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state["hitPoints"]["maximum"], 24);
    assert_eq!(state["abilityScores"]["strength"], 10);
    assert_eq!(state["effects"].as_array().unwrap().len(), 1);
    assert_eq!(state["effects"][0]["id"], unrelated);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn condition_expiry_ends_the_exact_linked_reductions_before_rest_recovery(db: PgPool) {
    const TIMED: &str = "effect.phb-2024.fixture-rest-expiring-poison";
    const LINKED: &str = "effect.phb-2024.fixture-rest-linked-hp";
    const LONG_TIMED: &str = "effect.phb-2024.fixture-long-rest-expiring-poison";
    const AFTER_LONG: &str = "effect.phb-2024.fixture-rest-after-long-poison";
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    let entries = [
        (
            TIMED,
            json!({"effectLifecycle":{
                "version":1,"condition":{"kind":"poisoned","edition":"2024"},"endOnRest":"shortOrLong"
            }}),
        ),
        (
            UNRELATED,
            json!({"effectLifecycle":{
                "version":1,"condition":{"kind":"poisoned","edition":"2024"}
            }}),
        ),
        (
            LONG_TIMED,
            json!({"effectLifecycle":{
                "version":1,"condition":{"kind":"poisoned","edition":"2024"},"endOnRest":"long"
            }}),
        ),
        (
            LINKED,
            json!({"restReduction":{
                "version":1,"stat":"hpMaximum","restoration":"sourceConditionEnds",
                "blockingCondition":"poisoned","blockingEffect":{"target":TIMED}
            }}),
        ),
        (
            BLOCKED,
            json!({"restReduction":{
                "version":1,"stat":"hpMaximum","restoration":"longAfterSourceCondition",
                "blockingCondition":"poisoned","blockingEffect":{"target":TIMED}
            }}),
        ),
        (
            AFTER_LONG,
            json!({"restReduction":{
                "version":1,"stat":"hpMaximum","restoration":"longAfterSourceCondition",
                "blockingCondition":"poisoned","blockingEffect":{"target":LONG_TIMED}
            }}),
        ),
    ];
    for (source, data) in &entries {
        catalog
            .entry(&db, source, "effect", 1, data.clone(), true)
            .await;
    }
    for (linked, cause) in [(LINKED, TIMED), (BLOCKED, TIMED), (AFTER_LONG, LONG_TIMED)] {
        sqlx::query("INSERT INTO grimoria.catalog_relations VALUES ($1,$2,'/restReduction/blockingEffect/target',$1,$3)")
            .bind(catalog.release).bind(linked).bind(cause).execute(&db).await.unwrap();
    }
    let effects = format!("/characters/{character}/effects");
    let sheet = format!("/characters/{character}/sheet");
    let points = async || {
        let (status, view) = table
            .request(&table.player, Method::GET, &sheet, None)
            .await;
        assert_eq!(status, StatusCode::OK, "{view}");
        let hp = &view["state"]["hitPoints"];
        (
            hp["current"].as_u64().unwrap(),
            hp["maximum"].as_u64().unwrap(),
        )
    };
    let one = add(&table, &effects, effect(TIMED, &[])).await;
    let two = add(&table, &effects, effect(TIMED, &[])).await;
    let unrelated = add(&table, &effects, effect(UNRELATED, &[])).await;
    let long = add(&table, &effects, effect(LONG_TIMED, &[])).await;
    let first = add(&table, &effects, reduction(LINKED, 3, Some(&one))).await;
    let second = add(&table, &effects, reduction(LINKED, 4, Some(&two))).await;
    let at_long_rest = add(&table, &effects, reduction(BLOCKED, 2, Some(&two))).await;
    let next_long_rest = add(&table, &effects, reduction(AFTER_LONG, 1, Some(&long))).await;
    assert_eq!(points().await, (14, 14));

    let successor = catalog.successor(&db, &table).await;
    for (source, data) in entries {
        successor.entry(&db, source, "effect", 2, data, true).await;
    }
    let migration = format!("/characters/{character}/migration");
    let mut migration_input = json!({
        "packId":"official.phb-2024","fromVersion":"1.3.0","toVersion":"1.4.0"
    });
    let (status, preview) = table
        .request(
            &table.dm,
            Method::POST,
            &format!("{migration}/preview"),
            Some(&migration_input),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    migration_input["expectedSheetRevision"] = preview["sheetRevision"].clone();
    migration_input["expectedLockRevision"] = preview["lockRevision"].clone();
    for source in [TIMED, LINKED] {
        migration_input["selectedRefs"] = json!([reference(source, 1)]);
        let (status, reply) = table
            .request(
                &table.dm,
                Method::POST,
                &format!("{migration}/apply"),
                Some(&migration_input),
            )
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{reply}");
        assert!(
            reply.to_string().contains("Termina la riduzione"),
            "{reply}"
        );
    }
    migration_input["selectedRefs"] = json!([reference(UNRELATED, 1)]);
    let (status, reply) = table
        .request(
            &table.dm,
            Method::POST,
            &format!("{migration}/apply"),
            Some(&migration_input),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_eq!(points().await, (14, 14));

    let (status, reply) = post_effect(&table, &effects, json!({"kind":"end","effectId":one})).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_eq!(points().await, (14, 17));
    let history: Value = sqlx::query_scalar(
        "SELECT details FROM grimoria.character_sheet_history
         WHERE character_id=$1 AND action='character.effect_ended' ORDER BY revision DESC LIMIT 1",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(history["endedEffectIds"], json!([first]));
    let view = table
        .request(&table.player, Method::GET, &effects, None)
        .await
        .1;
    assert!(
        view["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == second)
    );
    assert!(
        view["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == two && row["endOnRest"] == "shortOrLong")
    );

    let (short, receipt) = declare(&table, character, "short", None).await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&short))
            .await,
        (StatusCode::OK, receipt)
    );
    assert_eq!(points().await, (14, 21));
    let state: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character)
            .fetch_one(&db)
            .await
            .unwrap();
    let ids = state["effects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![unrelated.clone(), long, at_long_rest, next_long_rest]
    );
    let rest = format!("/characters/{character}/rests");
    let pending = table
        .request(&table.player, Method::GET, &rest, None)
        .await
        .1;
    let changes = &pending["pending"][0]["changes"];
    assert_eq!(changes["before"]["hitPoints"]["maximum"], 17);
    assert_eq!(changes["after"]["hitPoints"]["maximum"], 21);
    assert_eq!(changes["after"]["hitPoints"]["current"], 14);

    declare(&table, character, "long", None).await;
    assert_eq!(points().await, (23, 23));

    declare(&table, character, "long", None).await;
    assert_eq!(points().await, (24, 24));
    let state: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state["effects"].as_array().unwrap().len(), 1);
    assert_eq!(state["effects"][0]["id"], unrelated);
    assert_eq!(state["effects"][0]["reference"]["packVersion"], "1.4.0");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn restoration_cast_removes_one_exact_reduction_with_source_specific_attestation(db: PgPool) {
    const CLASS: &str = "class.phb-2024.fixture-restorer";
    const SPELL: &str = "spell.phb-2024.fixture-magic-remedy";
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 24).await;
    let target = table.character(&db, &table.other, 24).await;
    add_hit_dice(&db, target).await;
    let catalog = Catalog::install(&db, &table).await;
    let declared = |stat, needs_note| {
        let mut link = json!({"spell":{"target":SPELL}});
        if needs_note {
            link["attestEquivalent"] = json!(true);
        }
        json!({"restReduction":{"version":1,"stat":stat,"restoration":"manual",
            "restorableByMagic":[link]}})
    };
    for (entry, kind, data) in [
        (
            CLASS,
            "class",
            json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),
        ),
        (
            SPELL,
            "spell",
            json!({"level":5,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
            "components":{},"duration":{"kind":"instantaneous"},"restoresReduction":{"version":1},"removesItemCurses":{"version":1}}),
        ),
        (ORDINARY, "effect", declared("hpMaximum", false)),
        (STRENGTH, "effect", declared("str", true)),
        (
            OUTSIDE,
            "effect",
            json!({"restReduction":{"version":1,"stat":"hpMaximum","restoration":"manual"}}),
        ),
    ] {
        catalog.entry(&db, entry, kind, 1, data, true).await;
    }
    for effect in [ORDINARY, STRENGTH] {
        sqlx::query("INSERT INTO grimoria.catalog_relations VALUES ($1,$2,'/restReduction/restorableByMagic/0/spell/target',$1,$3)")
            .bind(catalog.release).bind(effect).bind(SPELL).execute(&db).await.unwrap();
    }
    for entry in [CLASS, SPELL] {
        catalog.pin(&db, &table, caster, entry, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[reference(CLASS,1)]}))
        .bind(json!({"spellSelectionTracks":{format!("{CLASS}@official.phb-2024@1.3.0@1/spells-prepared"):[reference(SPELL,1)]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":5,"current":2,"maximum":2}]}))
        .execute(&db).await.unwrap();

    let effects = format!("/characters/{target}/effects");
    let hp = add(&table, &effects, reduction(ORDINARY, 3, None)).await;
    let ability = add(&table, &effects, reduction(STRENGTH, 2, None)).await;
    let protected = add(&table, &effects, reduction(OUTSIDE, 2, None)).await;
    let target_sheet = async |strength, maximum| {
        let (status, view) = table
            .request(
                &table.other,
                Method::GET,
                &format!("/characters/{target}/sheet"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{view}");
        assert_eq!(view["state"]["hitPoints"]["maximum"], maximum);
        assert_eq!(
            view["runtimeStatistics"]["values"]["ability.str"]["value"].as_f64(),
            Some(strength)
        );
        view
    };
    target_sheet(8.0, 19).await;

    let magic = format!("/characters/{caster}/magic");
    let cast = async || {
        let (status, opts) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{magic}/options"),
                Some(&json!({"spell":reference(SPELL,1)})),
            )
            .await;
        assert_eq!(status, 200, "{opts}");
        assert_eq!(opts["options"][0]["appliesEffect"], true);
        let (_, runtime) = table
            .request(
                &table.player,
                Method::GET,
                &format!("/characters/{caster}/runtime"),
                None,
            )
            .await;
        let person = opts["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == "person")
            .unwrap();
        let base = |operation| {
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
          "expectedRevision":runtime["revision"],"expectedMembershipEpoch":opts["membershipEpoch"],"operation":operation})
        };
        let command = format!("{magic}/commands");
        let (status, prepared) = table.request(&table.player,Method::POST,&command,Some(&base(json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,
            "selection":{"spell":reference(SPELL,1),"source":reference(CLASS,1),"mode":"slot","level":5,"resourceId":slot,"targets":[{"kind":"person","id":person["id"]}]}})))).await;
        assert_eq!(status, 200, "{prepared}");
        let (status, confirmed) = table.request(&table.player, Method::POST, &command, Some(&base(json!({
            "kind":"confirm","intentId":prepared["intentId"],"intentRevision":prepared["intentRevision"]
        })))).await;
        assert_eq!(status, 200, "{confirmed}");
        format!("/magic/{}/effects", confirmed["intentId"].as_str().unwrap())
    };
    let panel = async |route: &str| {
        let (status, panel) = table.request(&table.dm, Method::GET, route, None).await;
        assert_eq!(status, 200, "{panel}");
        panel
    };
    let command = |view: &Value, id: &Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
        "castRevision":view["castRevision"],"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedRevision":view["targets"][0]["revision"],"characterId":target,
        "restoration":{"effectId":id,"targetTouched":true}})
    };
    let route = cast().await;
    assert_eq!(
        table
            .request(&table.other, Method::GET, &route, None)
            .await
            .0,
        403
    );
    let view = panel(&route).await;
    let eligible = &view["restorableReductions"][target.to_string()];
    assert_eq!(eligible.as_array().unwrap().len(), 2, "{view}");
    assert_eq!(eligible[0]["effectId"], hp);
    assert_eq!(eligible[1]["effectId"], ability);
    assert_eq!(eligible[1]["attestEquivalent"], true);
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::POST,
                &route,
                Some(&command(&view, &protected))
            )
            .await
            .0,
        409
    );
    let mut invalid = command(&view, &hp);
    invalid["restoration"]["targetTouched"] = json!(false);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&invalid))
            .await
            .0,
        400
    );
    let mut mixed = command(&view, &hp);
    mixed["curseTargetTouched"] = json!(true);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&mixed))
            .await
            .0,
        400
    );
    let left = command(&view, &hp);
    let right = command(&view, &hp);
    let (a, b) = tokio::join!(
        table.request(&table.dm, Method::POST, &route, Some(&left)),
        table.request(&table.dm, Method::POST, &route, Some(&right)),
    );
    let (winner, success, rejected) = if a.0 == 200 {
        (&left, a, b)
    } else {
        (&right, b, a)
    };
    assert_eq!(success.0, 200, "{}", success.1);
    assert_eq!(rejected.0, 409, "{}", rejected.1);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(winner))
            .await,
        success
    );
    assert_eq!(panel(&route).await["available"], false);
    let after_hp = target_sheet(8.0, 22).await;
    assert_eq!(after_hp["state"]["hitPoints"]["current"], 19);

    let route = cast().await;
    let view = panel(&route).await;
    let mut reasoning = command(&view, &ability);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&reasoning))
            .await
            .0,
        400
    );
    reasoning["restoration"]["equivalenceNote"] =
        json!("Rimedio equivalente verificato dal Dungeon Master.");
    let (status, result) = table
        .request(&table.dm, Method::POST, &route, Some(&reasoning))
        .await;
    assert_eq!(status, 200, "{result}");
    target_sheet(10.0, 22).await;
    let notes: Value = sqlx::query_scalar("SELECT after_state #> '{_dmDetails,equivalenceNote}' FROM grimoria.game_events WHERE command_id=$1 AND kind='character.reduction_restored'")
        .bind(Uuid::parse_str(reasoning["commandId"].as_str().unwrap()).unwrap()).fetch_one(&db).await.unwrap();
    assert_eq!(notes, reasoning["restoration"]["equivalenceNote"]);
    let (_, owner) = table
        .request(
            &table.other,
            Method::GET,
            &format!("/characters/{target}/sheet"),
            None,
        )
        .await;
    assert!(!owner.to_string().contains(notes.as_str().unwrap()));
}
