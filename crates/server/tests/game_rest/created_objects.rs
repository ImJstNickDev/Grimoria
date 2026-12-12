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

async fn install(db: &PgPool, table: &Table, character: Uuid, slot: Uuid, uses: Uuid) -> Uuid {
    let entries = vec![
        entry(
            SPELL,
            "spell",
            json!({
                "level":1,"school":"conjuration","range":{"kind":"distance","feet":30},
                "castingTime":{"amount":1,"unit":"action"},"concentration":false,
                "duration":{"kind":"special","description":"The material determines the duration."},
                "components":{"verbal":true},
                "createdObject":{"version":1,"cubeFeet":{"base":5,"perHigherSlot":5},"materials":[
                    {"id":"vegetable","durationMinutes":18},{"id":"gem","durationMinutes":7}]}
            }),
        ),
        entry(
            GRANT,
            "option",
            json!({"spellGrants":[
                {"version":1,"target":SPELL,"minLevel":1,"edition":"2024","ability":"wis",
                 "castWithSlots":true,"resource":{"target":RESOURCE,"amount":1},
                 "freeComponents":"normal","freeConcentration":"normal"}
            ]}),
        ),
        entry(
            RESOURCE,
            "resource",
            json!({"maximum":2,"recovery":"long-rest","unit":"use"}),
        ),
        entry(CLASSIC, "spell", field("spellAndOtherMagic", false)),
        entry(REVISED, "spell", field("spell", true)),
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
    let release = install_entries(db, table, entries).await;
    for source in [GRANT, SPELL, RESOURCE] {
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
    let path = format!("/characters/{character}/magic");
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":reference(SPELL)})),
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
    let prepare = input(
        &options["revision"],
        json!({
            "kind":"prepare","expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"],
            "selection":{"spell":option["spell"],"source":option["source"],"mode":mode,"level":rank,
            "resourceId":resource,"grantChoiceId":option["grantChoiceId"],"itemId":option["itemId"],
            "attestations":{"voice":true},"turnPool":"action"}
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
