use super::{
    environmental_suppression::{entry, field, get, install_entries, reference},
    magic_suppression::fight_command,
    *,
};

const SPELL: &str = "spell.antimagic-fixture.test-object";
const GRANT: &str = "option.antimagic-fixture.object-casting";
const RESOURCE: &str = "resource.antimagic-fixture.object-uses";
const CLASSIC: &str = "spell.antimagic-fixture.classic-field";
const REVISED: &str = "spell.antimagic-fixture.revised-field";
const SWELL: &str = "table.antimagic-fixture.object-swell";
const STILL: &str = "rule.antimagic-fixture.object-still";
const ZONES: &str = "/magic-suppression/zones";
const CAMPAIGN_OBJECTS: &str = "/created-objects";
const WARD: &str = "spell.antimagic-fixture.test-ward";
const SHORT: &str = "spell.antimagic-fixture.test-short-attempt";
const LONG: &str = "spell.antimagic-fixture.test-long-attempt";
const POWDER: &str = "item.antimagic-fixture.test-powder";
const TOOL_CLASS: &str = "class.antimagic-fixture.test-craft";
const TOOL: &str = "equipment.antimagic-fixture.test-tool";

async fn install(db: &PgPool, table: &Table, character: Uuid, slot: Uuid, uses: Uuid) -> Uuid {
    let grants: Vec<_> = [
        (SPELL, "2024"),
        (WARD, "2024"),
        (SHORT, "2014"),
        (LONG, "2024"),
    ]
    .into_iter()
    .map(|(target, edition)| {
        json!({"version":1,"target":target,"minLevel":1,"edition":edition,
            "ability":"wis","castWithSlots":true,"resource":{"target":RESOURCE,"amount":1},
            "freeComponents":"normal","freeConcentration":"normal"})
    })
    .collect();
    let mut entries = vec![
        entry(
            SPELL,
            "spell",
            json!({
                "level":1,"school":"conjuration","range":{"kind":"distance","feet":30},
                "castingTime":{"amount":1,"unit":"action"},"concentration":false,
                "duration":{"kind":"special","description":"The material determines the duration."},
                "components":{"verbal":true},
                "createdObject":{"version":1,"materialUse":"failsSpell","cubeFeet":{"base":5,"perHigherSlot":5},"materials":[
                    {"id":"vegetable","durationMinutes":18},{"id":"gem","durationMinutes":7}]}
            }),
        ),
        entry(GRANT, "option", json!({"spellGrants":grants})),
        entry(
            RESOURCE,
            "resource",
            json!({"maximum":2,"recovery":"long-rest","unit":"use"}),
        ),
        entry(CLASSIC, "spell", field("spellAndOtherMagic", false)),
        entry(REVISED, "spell", field("spell", true)),
        entry(
            WARD,
            "spell",
            json!({
                "level":1,"school":"abjuration","range":{"kind":"self"},"castingTime":{"amount":1,"unit":"action"},
                "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
                "concentration":true,"components":{"verbal":true}
            }),
        ),
        entry(POWDER, "item", json!({"weightLb":1})),
        entry(
            TOOL,
            "equipment",
            json!({"category":"tool","weightLb":1,
            "semanticTags":["grimoria:focus/artisan-tool"]}),
        ),
        entry(
            TOOL_CLASS,
            "class",
            json!({"levels":[{"level":1}],"spellcasting":{"ability":"wis",
            "castPolicy":{"version":1,"edition":"2014","ritual":"none",
                "focusTags":["grimoria:focus/artisan-tool"],"requiredFocus":{"proficientTool":true}}}}),
        ),
        entry(
            STILL,
            "rule",
            json!({"magicSuppressionZone":{
                "version":1,"field":{"target":REVISED},"lifetime":{"kind":"permanent"}
            }}),
        ),
        entry(
            SWELL,
            "table",
            json!({"columns":["d6","Result"],"dice":{"count":1,"sides":6},
                "physicalLookup":{"version":1},"rows":[{"cells":["1–6","Temporary field"],
                "bounds":{"min":1,"max":6},"magicSuppressionZone":{"version":1,
                "field":{"target":CLASSIC},"lifetime":{"kind":"tableMinutes","minutes":60}}}]
            }),
        ),
    ];
    for (id, unit) in [(SHORT, "action"), (LONG, "minute")] {
        entries.push(entry(id, "spell", json!({
            "level":1,"school":"abjuration","range":{"kind":"self"},"castingTime":{"amount":1,"unit":unit},
            "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
            "concentration":true,"components":{"material":{"description":"A two-part material","consumed":true,"parts":[
                {"description":"A small gem"},{"description":"Powder","item":{"target":POWDER}}]
            }}
        })));
    }
    let release = install_entries(db, table, entries).await;
    for source in [GRANT, SPELL, RESOURCE, WARD, SHORT, LONG, POWDER] {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
          VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player.id).bind(character)
            .bind(release).bind(source).execute(db).await.unwrap();
    }
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(GRANT)}}]}))
        .bind(json!({"resources":[
            {"id":slot,"kind":"spellSlot","slotLevel":2,"maximum":1,"current":1},
            {"id":uses,"kind":"class","key":RESOURCE,"reference":reference(RESOURCE),"maximum":2,"current":2}
        ]}))
        .execute(db).await.unwrap();
    release
}

async fn zone(table: &Table, operation: Value) -> Value {
    let view = get(table, &table.dm, ZONES).await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":table.session,"expectedMembershipEpoch":view["membershipEpoch"],"operation":operation});
    let (status, receipt) = table
        .request(&table.dm, Method::POST, ZONES, Some(&input))
        .await;
    assert_eq!(status, 200, "{receipt}");
    receipt
}

async fn object_command(table: &Table, actor: &Actor, payload: Value, expected: u16) -> Value {
    let view = get(table, actor, "/combat").await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"kind":"createdObject","payload":payload,
        "encounterId":view["active"]["id"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
    let (status, receipt) = table
        .request(actor, Method::POST, "/combat/commands", Some(&input))
        .await;
    assert_eq!(status, expected, "{receipt}");
    if expected == 200 {
        assert_eq!(
            table
                .request(actor, Method::POST, "/combat/commands", Some(&input))
                .await,
            (status, receipt.clone()),
        );
    }
    receipt
}

async fn cast(table: &Table, character: Uuid, resource: Uuid, mode: &str, rank: u8) -> Value {
    cast_spell(table, character, resource, mode, rank, SPELL).await
}

async fn cast_spell(
    table: &Table,
    character: Uuid,
    resource: Uuid,
    mode: &str,
    rank: u8,
    spell: &str,
) -> Value {
    let path = format!("/characters/{character}/magic");
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":reference(spell)})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    let option = options["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["mode"] == mode && row["level"] == rank && row["resourceId"] == json!(resource)
        })
        .unwrap_or_else(|| panic!("{options}"));
    assert_eq!(option["effectiveLevel"], rank);
    let input = |rev: &Value, operation: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":rev,"expectedSessionId":options["sessionId"],"expectedMembershipEpoch":options["membershipEpoch"],
        "operation":operation})
    };
    let mut selection = json!({
        "spell":option["spell"],"source":option["source"],"mode":mode,"level":rank,
        "resourceId":resource,"grantChoiceId":option["grantChoiceId"],"itemId":option["itemId"],
        "attestations":{"voice":true}
    });
    if options["expectedTurn"].is_object() {
        selection["turnPool"] = json!("action");
    }
    let prepare = input(
        &options["revision"],
        json!({
            "kind":"prepare","expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"],
            "selection":selection
        }),
    );
    let req = async |body: &Value| {
        let (status, result) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{path}/commands"),
                Some(body),
            )
            .await;
        assert_eq!(status, 200, "{result}");
        result
    };
    let prepared = req(&prepare).await;
    assert_eq!(prepared["status"], "prepared");
    let unconfirmed = get(table, &table.dm, "/combat").await;
    assert!(
        !unconfirmed["active"]["createdObjects"]["casts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["castId"] == prepared["intentId"])
    );
    let cast = req(&input(
        &prepared["revision"],
        json!({"kind":"confirm","intentId":prepared["intentId"],
        "intentRevision":prepared["intentRevision"]}),
    ))
    .await;
    assert_eq!(cast["status"], "confirmed");
    cast
}

fn campaign_input(view: &Value, revision: Option<i32>, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"expectedObjectRevision":revision,"operation":operation})
}

async fn campaign_edit(
    table: &Table,
    actor: &Actor,
    revision: Option<i32>,
    operation: Value,
    expected: u16,
) -> Value {
    let view = get(table, actor, CAMPAIGN_OBJECTS).await;
    let input = campaign_input(&view, revision, operation);
    let (status, receipt) = table
        .request(actor, Method::POST, CAMPAIGN_OBJECTS, Some(&input))
        .await;
    assert_eq!(status, expected, "{receipt}");
    if expected == 200 {
        assert_eq!(
            table
                .request(actor, Method::POST, CAMPAIGN_OBJECTS, Some(&input))
                .await,
            (status, receipt.clone())
        );
    }
    receipt
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_campaign_object_survives_encounter_changes_and_requires_a_current_dm_revision(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let player = table.character(&db, &table.player, 20).await;
    let (slot, uses) = (Uuid::new_v4(), Uuid::new_v4());
    install(&db, &table, player, slot, uses).await;
    assert_eq!(
        table
            .request(&table.other, Method::GET, CAMPAIGN_OBJECTS, None)
            .await
            .0,
        403
    );
    sqlx::query("UPDATE grimoria.memberships SET role='dm' WHERE campaign_id=$1 AND account_id=$2")
        .bind(table.campaign)
        .bind(table.other.id)
        .execute(&db)
        .await
        .unwrap();

    let outside = cast(&table, player, uses, "resource", 1).await;
    let view = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    assert_eq!(view["casts"][0]["castId"], outside["intentId"]);
    assert!(get(&table, &table.dm, "/combat").await["active"].is_null());
    let materialize = json!({"kind":"materialize","castId":outside["intentId"],"castRevision":outside["intentRevision"],
        "name":"Lanterna di carta","position":"Banco","extentFeet":4,"distanceFeet":7,
        "seenShapeAndMaterials":true,"outsideAntimagic":true,"materials":["vegetable","gem"],"elapsedMinutes":1});
    let receipt = campaign_edit(&table, &table.dm, None, materialize.clone(), 200).await;
    assert!(receipt["encounterId"].is_null());
    assert_eq!(receipt["remainingMinutes"], 6);
    let id = &receipt["id"];
    campaign_edit(&table, &table.other, None, materialize, 409).await;

    let dm = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    let other = get(&table, &table.other, CAMPAIGN_OBJECTS).await;
    let first = campaign_input(
        &dm,
        Some(1),
        json!({"kind":"elapse","objectId":id,"elapsedMinutes":2}),
    );
    let second = campaign_input(
        &other,
        Some(1),
        json!({"kind":"elapse","objectId":id,"elapsedMinutes":3}),
    );
    let ((a, _), (b, _)) = tokio::join!(
        table.request(&table.dm, Method::POST, CAMPAIGN_OBJECTS, Some(&first)),
        table.request(&table.other, Method::POST, CAMPAIGN_OBJECTS, Some(&second)),
    );
    assert!(matches!((a.as_u16(), b.as_u16()), (200, 409) | (409, 200)));
    let current = async || get(&table, &table.dm, CAMPAIGN_OBJECTS).await["objects"][0].clone();
    assert_eq!(current().await["revision"], 2);

    let classic = zone(
        &table,
        json!({"kind":"attest","source":reference(SWELL),"name":"Vortice","physicalTotal":3}),
    )
    .await;
    let revised = zone(
        &table,
        json!({"kind":"attest","source":reference(STILL),"name":"Zona moderna"}),
    )
    .await;
    let moved = campaign_edit(
        &table,
        &table.dm,
        Some(2),
        json!({
            "kind":"move","objectId":id,"encounterId":null,"position":"Stanza protetta",
            "contactSourceIds":[classic["zoneId"],revised["zoneId"]]
        }),
        200,
    )
    .await;
    assert_eq!(moved["state"], "absent");
    let elapsed = moved["elapsedMinutes"].clone();
    campaign_edit(
        &table,
        &table.dm,
        Some(3),
        json!({
            "kind":"move","objectId":id,"encounterId":null,"position":"Altrove",
            "contactSourceIds":[]
        }),
        409,
    )
    .await;

    let opened = fight_command(
        &table,
        "startEncounter",
        json!({
            "title":"Custodia temporanea","mode":"public","characters":[player]
        }),
    )
    .await;
    campaign_edit(
        &table,
        &table.dm,
        Some(3),
        json!({
            "kind":"move","objectId":id,"encounterId":opened["id"],"position":"Stanza protetta",
            "contactSourceIds":[classic["zoneId"],revised["zoneId"]]
        }),
        200,
    )
    .await;
    let current_combat = get(&table, &table.dm, "/combat").await;
    assert_eq!(
        current_combat["active"]["createdObjects"]["objects"][0]["id"],
        *id
    );
    fight_command(&table, "conclude", json!({})).await;
    let detached = current().await;
    assert_eq!(detached["state"], "absent");
    assert!(detached["encounterId"].is_null());
    assert_eq!(detached["elapsedMinutes"], elapsed);

    zone(
        &table,
        json!({"kind":"end","zoneId":classic["zoneId"],"elapsedMinutes":60}),
    )
    .await;
    let latest = current().await;
    assert_eq!(latest["state"], "suppressed");
    assert_eq!(latest["elapsedMinutes"], elapsed);
    let reopened = fight_command(
        &table,
        "startEncounter",
        json!({"title":"Seconda stanza","mode":"public","characters":[player]}),
    )
    .await;
    let second_move = campaign_edit(
        &table,
        &table.dm,
        Some(latest["revision"].as_i64().unwrap() as i32),
        json!({
            "kind":"move","objectId":id,"encounterId":reopened["id"],"position":"Seconda stanza",
            "contactSourceIds":[revised["zoneId"]]
        }),
        200,
    )
    .await;
    assert_eq!(second_move["id"], *id);
    assert_eq!(second_move["state"], "suppressed");
    object_command(
        &table,
        &table.dm,
        json!({
            "kind":"presence","objectId":id,"sourceId":revised["zoneId"],"inside":false
        }),
        200,
    )
    .await;
    assert_eq!(current().await["state"], "available");

    let stale_actor_view = get(&table, &table.other, CAMPAIGN_OBJECTS).await;
    let revoked = campaign_input(
        &stale_actor_view,
        current().await["revision"].as_i64().map(|n| n as i32),
        json!({"kind":"dispel","objectId":id}),
    );
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::DELETE,
                &format!("/members/{}", table.other.id),
                None
            )
            .await
            .0,
        204
    );
    let (status, _) = table
        .request(&table.other, Method::POST, CAMPAIGN_OBJECTS, Some(&revoked))
        .await;
    assert!(matches!(status.as_u16(), 403 | 404));
    assert_eq!(current().await["state"], "available");
    let revision = current().await["revision"].as_i64().unwrap() as i32;
    assert_eq!(
        campaign_edit(
            &table,
            &table.dm,
            Some(revision),
            json!({"kind":"elapse","objectId":id,"elapsedMinutes":7}),
            200
        )
        .await["state"],
        "expired"
    );
    let expired = current().await;
    campaign_edit(&table, &table.dm, expired["revision"].as_i64().map(|n| n as i32),
        json!({"kind":"move","objectId":id,"encounterId":null,"position":"Altrove","contactSourceIds":[]}), 409).await;
    let historic = get(
        &table,
        &table.dm,
        &format!("/combat/{}", opened["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(historic["createdObjects"]["objects"][0]["state"], "absent");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_created_object_keeps_its_identity_through_intersecting_anti_magic_until_expiry(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let player = table.character(&db, &table.player, 20).await;
    let witness = table.character(&db, &table.other, 20).await;
    let (slot, uses) = (Uuid::new_v4(), Uuid::new_v4());
    let release = install(&db, &table, player, slot, uses).await;
    let classic = zone(
        &table,
        json!({"kind":"attest","source":reference(SWELL),"name":"Vortice","physicalTotal":3}),
    )
    .await;
    let revised = zone(
        &table,
        json!({"kind":"attest","source":reference(STILL),"name":"Zona moderna"}),
    )
    .await;
    fight_command(
        &table,
        "startEncounter",
        json!({"title":"Oggetto sintetico","mode":"public","characters":[player,witness]}),
    )
    .await;
    let before = get(&table, &table.dm, "/combat").await;
    for row in before["active"]["participants"].as_array().unwrap() {
        let total = if row["characterId"] == json!(player) {
            20
        } else {
            12
        };
        fight_command(
            &table,
            "initiative",
            json!({"rowId":row["rowId"],"total":total}),
        )
        .await;
    }
    fight_command(&table, "startTurns", json!({})).await;
    let paid = cast(&table, player, slot, "slot", 2).await;
    let objects =
        async || get(&table, &table.dm, "/combat").await["active"]["createdObjects"].clone();
    let available = objects().await;
    assert_eq!(available["casts"][0]["cubeFeet"], 10);
    let materialize = |cast: &Value, extent, materials| {
        json!({
            "kind":"materialize","castId":cast["intentId"],"castRevision":cast["intentRevision"],"name":"Sfera di carta",
            "position":"Piano di appoggio","extentFeet":extent,"distanceFeet":20,"seenShapeAndMaterials":true,
            "materials":materials,"elapsedMinutes":0,"outsideAntimagic":true
        })
    };
    let mixed = json!(["vegetable", "gem"]);
    let create = materialize(&paid, 9, mixed.clone());
    let mut stale = create.clone();
    stale["castRevision"] = json!(999);
    object_command(&table, &table.dm, stale, 409).await;
    let mut inside = create.clone();
    inside["outsideAntimagic"] = json!(false);
    object_command(&table, &table.dm, inside, 409).await;
    object_command(
        &table,
        &table.dm,
        materialize(&paid, 11, mixed.clone()),
        409,
    )
    .await;
    object_command(
        &table,
        &table.dm,
        materialize(&paid, 9, json!(["gem", "gem"])),
        400,
    )
    .await;
    object_command(&table, &table.player, create.clone(), 403).await;
    assert_eq!(objects().await["objects"], json!([]));
    object_command(&table, &table.dm, create.clone(), 200).await;
    object_command(&table, &table.dm, create, 409).await;
    let object = objects().await["objects"][0].clone();
    let id = &object["id"];
    assert_eq!(
        object["source"],
        json!({"entryId":SPELL,"releaseId":release,"revision":1})
    );
    assert_eq!(object["remainingMinutes"], 7);
    assert_eq!(object["state"], "available");
    let set = async |source: &Value, inside, state| {
        object_command(
            &table,
            &table.dm,
            json!({"kind":"presence","objectId":id,"sourceId":source["zoneId"],"inside":inside}),
            200,
        )
        .await;
        let changed = objects().await["objects"][0].clone();
        assert_eq!(changed["state"], state);
        assert_eq!(changed["id"], *id);
        assert_eq!(changed["position"], object["position"]);
    };
    set(&revised, true, "suppressed").await;
    set(&classic, true, "absent").await;
    set(&classic, false, "suppressed").await;
    set(&revised, false, "available").await;
    set(&classic, true, "absent").await;
    set(&revised, true, "absent").await;
    object_command(
        &table,
        &table.dm,
        json!({"kind":"elapse","objectId":id,"elapsedMinutes":4}),
        200,
    )
    .await;
    let elapsed = objects().await;
    assert_eq!(elapsed["objects"][0]["state"], "absent");
    assert_eq!(elapsed["objects"][0]["remainingMinutes"], 3);
    zone(
        &table,
        json!({"kind":"end","zoneId":classic["zoneId"],"elapsedMinutes":60}),
    )
    .await;
    assert_eq!(objects().await["objects"][0]["state"], "suppressed");
    object_command(
        &table,
        &table.dm,
        json!({"kind":"elapse","objectId":id,"elapsedMinutes":7}),
        200,
    )
    .await;
    assert_eq!(objects().await["objects"][0]["state"], "expired");
    object_command(
        &table,
        &table.dm,
        json!({"kind":"presence","objectId":id,"sourceId":revised["zoneId"],"inside":false}),
        409,
    )
    .await;
    assert_eq!(objects().await["objects"][0]["state"], "expired");
    assert!(
        get(&table, &table.other, "/combat").await["active"]
            .get("createdObjects")
            .is_none()
    );
    assert!(
        !get(&table, &table.player, "/combat")
            .await
            .to_string()
            .contains("Sfera di carta")
    );

    fight_command(&table, "nextTurn", json!({})).await;
    fight_command(&table, "nextTurn", json!({})).await;
    let granted = cast(&table, player, uses, "resource", 1).await;
    assert_eq!(objects().await["casts"][0]["cubeFeet"], 5);
    object_command(
        &table,
        &table.dm,
        materialize(&granted, 6, mixed.clone()),
        409,
    )
    .await;
    object_command(&table, &table.dm, materialize(&granted, 5, mixed), 200).await;
    let retained = objects().await["objects"][1].clone();
    let active = get(&table, &table.dm, "/combat").await;
    let encounter = active["active"]["id"].as_str().unwrap();
    fight_command(&table, "conclude", json!({})).await;
    let archive = get(&table, &table.dm, &format!("/combat/{encounter}")).await;
    assert_eq!(archive["createdObjects"]["casts"], json!([]));
    assert_eq!(archive["createdObjects"]["objects"][1], retained);
    fight_command(
        &table,
        "startEncounter",
        json!({"title":"Altro incontro","mode":"public","characters":[player,witness]}),
    )
    .await;
    assert!(
        get(&table, &table.dm, "/combat").await["active"]
            .get("createdObjects")
            .is_none()
    );
    object_command(
        &table,
        &table.dm,
        materialize(&granted, 5, json!(["gem"])),
        409,
    )
    .await;
}

async fn created_material_trial(db: PgPool, long: bool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 20).await;
    let (slot, uses, powder) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let release = install(&db, &table, character, slot, uses).await;
    sqlx::query(
        "INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition)
        VALUES ($1,$2,$3,3,$4)",
    )
    .bind(powder)
    .bind(table.campaign)
    .bind(character)
    .bind(
        json!({"name":"Polvere di prova","reference":reference(POWDER),
            "mechanics":{"kind":"item","releaseId":release,"data":{"weightLb":1}}}),
    )
    .execute(&db)
    .await
    .unwrap();

    let tool = Uuid::new_v4();
    if !long {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player.id).bind(character)
            .bind(release).bind(TOOL_CLASS).execute(&db).await.unwrap();
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=evaluation||$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[reference(TOOL_CLASS)]}))
            .bind(json!({"spellSelectionTracks":{
                format!("{TOOL_CLASS}@demo.antimagic-fixture@1.0.0@1/spells-prepared"):[reference(SHORT)]}}))
            .bind(json!({"resources":[
                {"id":slot,"kind":"spellSlot","slotLevel":2,"maximum":2,"current":2},
                {"id":uses,"kind":"class","key":RESOURCE,"reference":reference(RESOURCE),"maximum":2,"current":2}
            ]})).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime)
            VALUES ($1,$2,$3,1,$4,$5)")
            .bind(tool).bind(table.campaign).bind(character)
            .bind(json!({"name":"Attrezzo di prova","reference":reference(TOOL),"mechanics":{
                "kind":"equipment","releaseId":release,"data":{"category":"tool","semanticTags":["grimoria:focus/artisan-tool"]}}}))
            .bind(json!({"equipped":true})).execute(&db).await.unwrap();
    }
    let created = cast(&table, character, slot, "slot", 2).await;
    let manifest = campaign_edit(&table, &table.dm, None, json!({
        "kind":"materialize","castId":created["intentId"],"castRevision":created["intentRevision"],
        "name":"Gemma da Creazione","position":"Banco","extentFeet":1,"distanceFeet":5,
        "seenShapeAndMaterials":true,"outsideAntimagic":true,"materials":["gem"],"elapsedMinutes":0
    }), 200).await;
    assert_eq!(manifest["materialUse"], "failsSpell");
    let object_id = manifest["id"].as_str().unwrap();
    let prior = cast_spell(&table, character, uses, "resource", 1, WARD).await;
    let path = format!("/characters/{character}/magic");
    let spell = if long { LONG } else { SHORT };
    let (status, options) = table
        .request(
            &table.dm,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":reference(spell)})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    let spent_pool = if long { uses } else { slot };
    let option = options["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["resourceId"] == json!(spent_pool)
                && row["source"] == reference(if long { GRANT } else { TOOL_CLASS })
        })
        .unwrap();
    assert_eq!(option["edition"], if long { "2024" } else { "2014" });
    assert_eq!(option["mode"], if long { "resource" } else { "slot" });
    if !long {
        assert_eq!(option["source"], reference(TOOL_CLASS));
        assert_eq!(option["requiredFocus"]["proficientTool"], true);
    }
    let typed = |revision| json!({"objectId":object_id,"objectRevision":revision,"partIndex":0,"attested":true});
    let mut selection = json!({"spell":option["spell"],"source":option["source"],"mode":option["mode"],"level":option["level"],
        "resourceId":spent_pool,"grantChoiceId":option["grantChoiceId"],"attestations":{"hands":true},
        "materialParts":[{"index":1,"itemId":powder}]});
    if !long {
        selection["focusId"] = json!(tool);
        selection["attestations"]["toolProficiency"] = json!(true);
    }
    let req_preview = async |actor: &Actor, selection: &Value| {
        table
            .request(
                actor,
                Method::POST,
                &format!("{path}/preview"),
                Some(&json!({"selection":selection})),
            )
            .await
    };

    selection["createdMaterial"] = typed(1);
    let (status, denied) = req_preview(&table.player, &selection).await;
    assert_eq!(status, 403, "{denied}");
    assert!(!denied.to_string().contains(object_id));
    let mut wrong_inventory = selection.clone();
    wrong_inventory
        .as_object_mut()
        .unwrap()
        .remove("createdMaterial");
    wrong_inventory["materialParts"][0]["itemId"] = json!(object_id);
    assert_eq!(req_preview(&table.player, &wrong_inventory).await.0, 404);
    let (status, valid) = req_preview(&table.dm, &selection).await;
    assert_eq!(status, 200, "{valid}");
    assert_eq!(valid["createdMaterial"]["objectId"], object_id);
    if !long {
        assert_eq!(valid["ready"], true, "{valid}");
        let mut missing_tool = selection.clone();
        missing_tool.as_object_mut().unwrap().remove("focusId");
        let (status, incomplete) = req_preview(&table.dm, &missing_tool).await;
        assert_eq!(status, 200, "{incomplete}");
        assert_eq!(incomplete["ready"], false);
    }
    let mut missing_other_part = selection.clone();
    missing_other_part["materialParts"] = json!([]);
    let (_, incomplete) = req_preview(&table.dm, &missing_other_part).await;
    assert_eq!(incomplete["ready"], false);
    if !long {
        selection.as_object_mut().unwrap().remove("createdMaterial");
    }

    let prepared = |selection| {
        json!({"kind":"prepare","selection":selection,
        "expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"]})
    };
    let cmd = |revision: &Value, operation: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":revision,"expectedSessionId":table.session,"expectedMembershipEpoch":options["membershipEpoch"],"operation":operation})
    };
    let send = async |operation: &Value, expected: u16| {
        let (status, out) = table
            .request(
                &table.dm,
                Method::POST,
                &format!("{path}/commands"),
                Some(operation),
            )
            .await;
        assert_eq!(status, expected, "{out}");
        out
    };
    let balance = async || {
        let runtime = get(
            &table,
            &table.player,
            &format!("/characters/{character}/runtime"),
        )
        .await;
        let current = runtime["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(spent_pool))
            .unwrap()["current"]
            .as_i64()
            .unwrap();
        let quantity: i64 =
            sqlx::query_scalar("SELECT quantity FROM grimoria.inventory_items WHERE id=$1")
                .bind(powder)
                .fetch_one(&db)
                .await
                .unwrap();
        (current, quantity)
    };
    let concentration = async || {
        get(
            &table,
            &table.dm,
            &format!("/characters/{character}/effects"),
        )
        .await["concentration"]
            .clone()
    };
    let draft = send(&cmd(&options["revision"], prepared(selection)), 200).await;
    assert_eq!(balance().await, (1, 3));
    assert_eq!(concentration().await["id"], prior["commandId"]);
    let attempted = if long {
        let start = send(
            &cmd(
                &draft["revision"],
                json!({"kind":"beginLongCast","intentId":draft["intentId"],
            "intentRevision":draft["intentRevision"],"replaceConcentration":true}),
            ),
            200,
        )
        .await;
        assert_eq!(start["status"], "casting");
        assert_ne!(concentration().await["id"], prior["commandId"]);
        assert_eq!(balance().await, (1, 3));
        let finish = |elapsed, revision| {
            cmd(
                &start["revision"],
                json!({"kind":"finishLongCast","intentId":start["intentId"],
            "intentRevision":start["intentRevision"],"elapsedAttested":elapsed,"abandon":false,"createdMaterial":typed(revision)}),
            )
        };
        send(&finish(false, 1), 409).await;
        assert_eq!(balance().await, (1, 3));
        campaign_edit(
            &table,
            &table.dm,
            Some(1),
            json!({"kind":"elapse","objectId":object_id,"elapsedMinutes":1}),
            200,
        )
        .await;
        send(&finish(true, 1), 409).await;
        assert_eq!(balance().await, (1, 3));
        finish(true, 2)
    } else {
        let confirm = |revision| {
            cmd(
                &draft["revision"],
                json!({"kind":"confirm","intentId":draft["intentId"],
            "intentRevision":draft["intentRevision"],"replaceConcentration":true,"createdMaterial":typed(revision)}),
            )
        };
        send(&confirm(99), 409).await;
        assert_eq!(balance().await, (1, 3));
        assert_eq!(concentration().await["id"], prior["commandId"]);
        confirm(1)
    };
    let resolved = send(&attempted, 200).await;
    assert_eq!(resolved["status"], "interrupted");
    assert_eq!(send(&attempted, 200).await, resolved);
    assert_eq!(balance().await, (0, 2));
    assert!(concentration().await.is_null());
    let own = get(&table, &table.player, &path).await;
    assert!(!own.to_string().contains(object_id));
    let dm = get(&table, &table.dm, &path).await;
    let record = dm["casts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == resolved["intentId"])
        .unwrap();
    assert_eq!(record["preview"]["interruptionReason"], "createdMaterial");
    assert_eq!(record["preview"]["createdMaterial"]["objectId"], object_id);
    assert_eq!(
        get(&table, &table.dm, CAMPAIGN_OBJECTS).await["objects"][0]["state"],
        "available"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_short_classic_attempt_with_created_material_spends_only_at_confirmation(db: PgPool) {
    created_material_trial(db, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_long_revised_attempt_with_created_material_preserves_time_and_concentration_boundaries(
    db: PgPool,
) {
    created_material_trial(db, true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_creation_lists_all_current_casts_and_revalidates_the_caster_after_read(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 20).await;
    let (slot, uses) = (Uuid::new_v4(), Uuid::new_v4());
    install(&db, &table, character, slot, uses).await;
    let cast = cast(&table, character, slot, "slot", 2).await;
    let cast_id: Uuid = serde_json::from_value(cast["intentId"].clone()).unwrap();
    // Synthetic earlier/later receipts exercise the listing boundary. The first
    // cast used below was actually authorized and paid through Magia.
    sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,session_id,membership_epoch,status,revision,
                selection,preview,spell_release_id,suppression_contacts,created_at)
        SELECT gen_random_uuid(),campaign_id,character_id,session_id,membership_epoch,status,revision,
               selection,preview,spell_release_id,suppression_contacts,
               created_at + (n * interval '1 second')
        FROM grimoria.magic_casts CROSS JOIN generate_series(1,101) n WHERE id=$1")
        .bind(cast_id).execute(&db).await.unwrap();
    let list = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    let candidates = list["casts"].as_array().unwrap();
    assert_eq!(candidates.len(), 102);
    assert_eq!(candidates.last().unwrap()["castId"], cast["intentId"]);
    let object = |id: &Value, rev: &Value| {
        json!({"kind":"materialize","castId":id,"castRevision":rev,
        "name":"Sfera","position":"Tavolo","extentFeet":3,"distanceFeet":10,
        "seenShapeAndMaterials":true,"outsideAntimagic":true,"materials":["gem"],"elapsedMinutes":1})
    };
    let accepted = campaign_edit(
        &table,
        &table.dm,
        None,
        object(&cast["intentId"], &cast["intentRevision"]),
        200,
    )
    .await;
    assert_eq!(accepted["remainingMinutes"], 6);
    let before_revocation = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    let offered = &before_revocation["casts"][0];
    let stale = campaign_input(
        &before_revocation,
        None,
        object(&offered["castId"], &offered["castRevision"]),
    );
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::DELETE,
                &format!("/members/{}", table.player.id),
                None
            )
            .await
            .0,
        204
    );
    assert_eq!(
        table
            .request(&table.dm, Method::POST, CAMPAIGN_OBJECTS, Some(&stale))
            .await
            .0,
        409
    );
    let after_revocation = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    assert_eq!(after_revocation["objects"].as_array().unwrap().len(), 1);
    assert_eq!(after_revocation["casts"], json!([]));
    assert_eq!(
        table
            .request(&table.other, Method::GET, CAMPAIGN_OBJECTS, None)
            .await
            .0,
        403
    );

    let end = format!("/sessions/{}/end", table.session);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &end, Some(&json!({})))
            .await
            .0,
        204
    );
    let closed = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    assert!(closed["sessionId"].is_null());
    assert_eq!(closed["objects"][0], after_revocation["objects"][0]);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/sessions", Some(&json!({})))
            .await
            .0,
        200
    );
    let opened = get(&table, &table.dm, CAMPAIGN_OBJECTS).await;
    assert_ne!(opened["sessionId"], before_revocation["sessionId"]);
    assert_eq!(opened["objects"][0]["id"], accepted["id"]);
    let resumed = campaign_edit(
        &table,
        &table.dm,
        Some(1),
        json!({"kind":"elapse","objectId":accepted["id"],"elapsedMinutes":2}),
        200,
    )
    .await;
    assert_eq!(resumed["remainingMinutes"], 5);
}
