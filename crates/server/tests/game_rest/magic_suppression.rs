use super::qualified::{Catalog, reference};
use super::*;

pub(super) async fn cast_field(
    table: &Table,
    caster: &Actor,
    character: Uuid,
    spell: &Value,
    class: &Value,
    slot: Uuid,
    announce: bool,
) -> Value {
    let prefix = format!("/characters/{character}/magic");
    let (status, context) = table
        .request(
            caster,
            Method::POST,
            &format!("{prefix}/options"),
            Some(&json!({"spell":spell})),
        )
        .await;
    assert_eq!(status, 200, "{context}");
    let command = |operation: Value| {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":context["revision"],
            "expectedSessionId":table.session,"expectedMembershipEpoch":context["membershipEpoch"],"operation":operation,
        })
    };
    let prepare = command(
        json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,
            "selection":{"spell":spell,"source":class,"mode":"slot","level":1,"resourceId":slot,
            "targets":[{"kind":"self"}],"attestations":{"voice":true}}
        }),
    );
    let (status, ready) = table
        .request(
            caster,
            Method::POST,
            &format!("{prefix}/commands"),
            Some(&prepare),
        )
        .await;
    assert_eq!(status, 200, "{ready}");
    let mut revision = context["revision"].clone();
    let mut intent_revision = json!(1);
    let focus = if announce {
        let notice =
            command(json!({"kind":"announce","intentId":ready["intentId"],"intentRevision":1}));
        let (status, pending) = table
            .request(
                caster,
                Method::POST,
                &format!("{prefix}/commands"),
                Some(&notice),
            )
            .await;
        assert_eq!(status, 200, "{pending}");
        assert_eq!(pending["status"], "announced");
        let caster_view = get(table, caster, &format!("/characters/{character}/effects")).await;
        assert_eq!(caster_view["magicBlocked"], false);
        revision = pending["revision"].clone();
        intent_revision = pending["intentRevision"].clone();
        Some(notice["commandId"].clone())
    } else {
        None
    };
    let mut confirm = command(
        json!({"kind":"confirm","intentId":ready["intentId"],"intentRevision":intent_revision}),
    );
    confirm["expectedRevision"] = revision;
    let (status, result) = table
        .request(
            caster,
            Method::POST,
            &format!("{prefix}/commands"),
            Some(&confirm),
        )
        .await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(result["status"], "confirmed");
    focus.unwrap_or_else(|| confirm["commandId"].clone())
}

async fn get(table: &Table, actor: &Actor, path: &str) -> Value {
    let (status, view) = table.request(actor, Method::GET, path, None).await;
    assert_eq!(status, 200, "{view}");
    view
}

fn command(table: &Table, view: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],
        "expectedSessionId":table.session,"expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
}

pub(super) async fn effect_command(table: &Table, path: &str, operation: Value) -> Value {
    let view = get(table, &table.dm, path).await;
    let input = command(table, &view, operation);
    let (status, receipt) = table
        .request(&table.dm, Method::POST, path, Some(&input))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, path, Some(&input))
            .await,
        (StatusCode::OK, receipt.clone())
    );
    receipt
}

pub(super) async fn fight_command(table: &Table, kind: &str, payload: Value) -> Value {
    let view = get(table, &table.dm, "/combat").await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":view["sessionId"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "encounterId":view["active"]["id"],"kind":kind,"payload":payload});
    let (status, result) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&input))
        .await;
    assert_eq!(status, 200, "{kind}: {result}");
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn antimagic_recipient_contact_is_pinned_at_release_and_ongoing_spells_follow_entry(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let field_caster = table.character(&db, &table.player, 16).await;
    let caster = table.character(&db, &table.dm, 18).await;
    let target = table.character(&db, &table.other, 20).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let field = "spell.phb-2024.fixture-field";
    let influence = "spell.phb-2024.fixture-influence";
    let immune = "spell.phb-2024.fixture-protected-area";
    catalog
        .entry(
            &db,
            class,
            "class",
            1,
            json!({"spellcasting":{"ability":"wis",
        "castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),
            true,
        )
        .await;
    catalog.entry(&db,field,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"hour"},"concentration":true,
        "magicSuppression":{"ongoingEffects":"spell","artifactOrDeityExemption":"spell","blocksMagicAction":true,"suppressesSummons":false}}),true).await;
    catalog.entry(&db,influence,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"minute"},"concentration":false,
        "rules":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}]}}),true).await;
    catalog.entry(&db,immune,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"minute"},"concentration":false,"antimagicAreaImmune":true}),true).await;
    let mut slots = Vec::new();
    for (character, spell, count) in [(field_caster, field, 1), (caster, influence, 3)] {
        let slot = Uuid::new_v4();
        slots.push(slot);
        for id in [class, spell] {
            catalog.pin(&db, &table, character, id, 1).await;
        }
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[reference(class,1)]}))
            .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[reference(spell,1)]}}))
            .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":count,"maximum":count}]}))
            .execute(&db).await.unwrap();
    }
    let zone = cast_field(
        &table,
        &table.player,
        field_caster,
        &reference(field, 1),
        &reference(class, 1),
        slots[0],
        false,
    )
    .await;
    let magic = format!("/characters/{caster}/magic");
    let commands = format!("{magic}/commands");
    let effects = format!("/characters/{target}/effects");
    let hp = format!("/characters/{target}/hp");
    let release = async || {
        let (status, context) = table
            .request(
                &table.dm,
                Method::POST,
                &format!("{magic}/options"),
                Some(&json!({"spell":reference(influence,1)})),
            )
            .await;
        assert_eq!(status, 200, "{context}");
        let prepare = command(
            &table,
            &context,
            json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,
            "selection":{"spell":reference(influence,1),"source":reference(class,1),"mode":"slot","level":1,"resourceId":slots[1],
            "targets":[{"kind":"area","text":"Zona del tavolo"}],"attestations":{"voice":true}}}),
        );
        let (status, draft) = table
            .request(&table.dm, Method::POST, &commands, Some(&prepare))
            .await;
        assert_eq!(status, 200, "{draft}");
        let confirm = command(
            &table,
            &context,
            json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]}),
        );
        let (status, outcome) = table
            .request(&table.dm, Method::POST, &commands, Some(&confirm))
            .await;
        assert_eq!(status, 200, "{outcome}");
        (context, outcome)
    };
    let report = async |context: &Value, confirmed: &Value| {
        let mut input = command(
            &table,
            context,
            json!({"kind":"report","intentId":confirmed["intentId"],
            "intentRevision":confirmed["intentRevision"],"total":4,"resultKind":"damage"}),
        );
        input["expectedRevision"] = confirmed["revision"].clone();
        let (status, receipt) = table
            .request(&table.dm, Method::POST, &commands, Some(&input))
            .await;
        assert_eq!(status, 200, "{receipt}");
        assert_eq!(receipt["status"], "resolved");
        assert!(receipt.get("suppressionContacts").is_none());
    };
    let move_into = async |inside| {
        effect_command(&table,&effects,json!({"kind":"setSuppression","sourceId":zone,"target":{"kind":"character"},"enabled":inside})).await;
    };
    let apply_hp = async |cast: &Value, protected: bool| {
        let path = format!("/magic/{}/health", cast.as_str().unwrap());
        let view = get(&table, &table.dm, &path).await;
        let target_view = view["results"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(target))
            .unwrap();
        assert_eq!(target_view["antimagicProtected"], protected);
        assert_eq!(
            table
                .request(&table.other, Method::GET, &path, None)
                .await
                .0,
            403
        );
        let mut input = command(
            &table,
            &view,
            json!({"kind":"damage","basis":"final","parts":[{"type":"force","amount":4}]}),
        );
        input["expectedRevision"] = target_view["revision"].clone();
        input["castResult"] = json!({"castId":cast,"resultIndex":0,"reportedTotal":4});
        let (status, response) = table
            .request(&table.dm, Method::POST, &hp, Some(&input))
            .await;
        assert_eq!(status, if protected { 409 } else { 200 }, "{response}");
        if protected {
            assert!(
                response.to_string().contains("protetto dall’antimagia"),
                "{response}"
            );
        }
    };
    let apply_effect = async |cast: &Value, protected: bool| {
        let path = format!("/magic/{}/effects", cast.as_str().unwrap());
        let view = get(&table, &table.dm, &path).await;
        let target_view = view["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(target))
            .unwrap();
        assert_eq!(
            target_view["antimagicProtected"]
                .as_bool()
                .unwrap_or_default(),
            protected
        );
        let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
            "expectedSessionId":table.session,"expectedRevision":target_view["revision"],"castRevision":view["castRevision"],"characterId":target});
        let (status, response) = table
            .request(&table.dm, Method::POST, &path, Some(&input))
            .await;
        assert_eq!(status, if protected { 409 } else { 200 }, "{response}");
        if protected {
            assert!(
                response.to_string().contains("protetto dall’antimagia"),
                "{response}"
            );
        }
    };

    let template = fight_command(&table, "saveDefinition", json!({
        "title":"Contatto alla risoluzione","mode":"public",
        "creatures":[{"name":"Eco","kind":"enemy","quantity":1,"maxHp":24,"visibility":{"identity":true,"initiative":true}}]
    })).await;
    fight_command(&table, "startEncounter", json!({
        "definitionId":template["id"],"definitionRevision":template["revision"],"characters":[field_caster]
    })).await;
    let enemy_in = |fight: &Value| {
        fight["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Eco")
            .unwrap()
            .clone()
    };
    let fight = get(&table, &table.dm, "/combat").await;
    let enemy = enemy_in(&fight);
    let move_creature = async |inside| {
        fight_command(&table, "magicSuppression", json!({
            "participantId":enemy["id"],"sourceId":zone,"target":{"kind":"creature"},"enabled":inside
        })).await;
    };
    let check_creature = async |cast: &Value, protected: bool| {
        let id = cast.as_str().unwrap();
        let view = get(&table, &table.dm, &format!("/magic/{id}/health")).await;
        let hp_target = view["results"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == "creature" && row["id"] == enemy["id"])
            .unwrap();
        assert_eq!(hp_target["antimagicProtected"], protected);
        let view = get(&table, &table.dm, &format!("/magic/{id}/effects")).await;
        let effect_target = view["creatures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["participantId"] == enemy["id"])
            .unwrap();
        assert_eq!(
            effect_target["antimagicProtected"]
                .as_bool()
                .unwrap_or_default(),
            protected
        );
    };
    let (context, outside) = release().await;
    move_into(true).await;
    move_creature(true).await;
    assert_eq!(
        enemy_in(&get(&table, &table.dm, "/combat").await)["antimagicZones"],
        json!([zone])
    );
    assert!(
        enemy_in(&get(&table, &table.player, "/combat").await)
            .get("antimagicZones")
            .is_none()
    );
    report(&context, &outside).await;
    check_creature(&outside["intentId"], false).await;
    apply_hp(&outside["intentId"], false).await;
    apply_effect(&outside["intentId"], false).await;
    let suspended = get(&table, &table.other, &effects).await;
    assert_eq!(suspended["effects"][0]["magicallySuppressed"], true);
    assert!(suspended["effects"][0].get("suppressingSources").is_none());
    let (context, inside) = release().await;
    move_into(false).await;
    move_creature(false).await;
    assert_eq!(
        get(&table, &table.other, &effects).await["effects"][0]["magicallySuppressed"],
        false
    );
    report(&context, &inside).await;
    check_creature(&inside["intentId"], true).await;
    let fight = get(&table, &table.dm, "/combat").await;
    let (status, response) = table.request(&table.dm, Method::POST, "/combat/commands", Some(&json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":fight["membershipEpoch"],
        "expectedSessionId":table.session,"expectedRevision":fight["active"]["revision"],"encounterId":fight["active"]["id"],
        "kind":"creatureHp","payload":{"participantId":enemy["id"],
            "operation":{"kind":"damage","basis":"final","parts":[{"type":"force","amount":4}]},
            "castResult":{"castId":inside["intentId"],"resultIndex":0,"reportedTotal":4}}
    }))).await;
    assert_eq!(status, 409, "{response}");
    assert!(
        response.to_string().contains("protetto dall’antimagia"),
        "{response}"
    );
    apply_effect(&inside["intentId"], true).await;
    apply_hp(&inside["intentId"], true).await;
    let remaining = get(&table, &table.other, &hp).await;
    assert_eq!(remaining["hitPoints"]["current"], 18);
    assert_eq!(remaining["hitPoints"]["temporary"], 0);

    move_into(true).await;
    assert_eq!(
        get(&table, &table.other, &effects).await["effects"][0]["magicallySuppressed"],
        true
    );
    effect_command(&table,&effects,json!({"kind":"apply","effect":{"name":"Area protetta","description":"",
        "reference":reference(immune,1),"concentration":false,"modifiers":[{"kind":"armorClass","amount":1}]}})).await;
    let view = get(&table, &table.dm, &effects).await;
    let wall = view["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Area protetta")
        .unwrap();
    let wall_id = &wall["id"];
    assert_eq!(wall["antimagicAreaImmune"], true);
    let attempt = |intersection| {
        json!({"kind":"setSuppression","sourceId":zone,"enabled":true,
        "target":{"kind":"effect","effectId":wall_id,"origin":"ordinarySpell","intersection":intersection}})
    };
    assert_eq!(
        table
            .request(
                &table.dm,
                Method::POST,
                &effects,
                Some(&command(&table, &view, attempt("area")))
            )
            .await
            .0,
        409
    );
    effect_command(&table, &effects, attempt("ongoing")).await;
    let own = get(&table, &table.other, &effects).await;
    assert!(
        own["effects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|effect| effect.get("antimagicAreaImmune").is_none())
    );
    move_creature(true).await;
    effect_command(
        &table,
        &format!("/characters/{field_caster}/effects"),
        json!({"kind":"endConcentration","concentrationId":zone}),
    )
    .await;
    assert!(
        enemy_in(&get(&table, &table.dm, "/combat").await)
            .get("antimagicZones")
            .is_none()
    );
    let (context, ended) = release().await;
    report(&context, &ended).await;
    check_creature(&ended["intentId"], false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn magic_suppression_keeps_independent_sources_private_and_recovers_through_real_commands(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let caster_a = table.character(&db, &table.player, 16).await;
    let caster_b = table.character(&db, &table.other, 17).await;
    let target = table.character(&db, &table.dm, 18).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let field_a = "spell.phb-2024.fixture-zone-a";
    let field_b = "spell.phb-2024.fixture-zone-b";
    let spell = "spell.phb-2024.fixture-ward";
    let class_ref = reference(class, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),true).await;
    catalog
        .entry(
            &db,
            spell,
            "spell",
            1,
            json!({"level":1,"concentration":true,
            "duration":{"kind":"timed","amount":1,"unit":"minute"}}),
            true,
        )
        .await;
    let mut ids = Vec::new();
    for (field, classic, character, actor) in [
        (field_a, true, caster_a, &table.player),
        (field_b, false, caster_b, &table.other),
    ] {
        let scope = if classic {
            "spellAndOtherMagic"
        } else {
            "spell"
        };
        let field_ref = reference(field, 1);
        catalog.entry(&db,field,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
            "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"hour"},"concentration":true,
            "magicSuppression":{"ongoingEffects":scope,"artifactOrDeityExemption":scope,"blocksMagicAction":!classic,"suppressesSummons":classic}}),true).await;
        for entry in [class, field] {
            catalog.pin(&db, &table, character, entry, 1).await;
        }
        let slot = Uuid::new_v4();
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character).bind(json!({"classes":[class_ref]}))
            .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[field_ref]}}))
            .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]})).execute(&db).await.unwrap();
        ids.push(
            cast_field(
                &table, actor, character, &field_ref, &class_ref, slot, !classic,
            )
            .await,
        );
        let caster_view = get(&table, actor, &format!("/characters/{character}/effects")).await;
        assert_eq!(caster_view["magicBlocked"], true);
        assert_eq!(caster_view["magicActionBlocked"], !classic);
        assert!(caster_view.get("suppressionSources").is_none());
    }
    let [a, b]: [Value; 2] = ids.try_into().unwrap();
    let path = format!("/characters/{target}/effects");
    let (status, _) = table.request(&table.player, Method::GET, &path, None).await;
    assert_eq!(status, 404);
    let view = get(&table, &table.dm, &path).await;
    assert_eq!(view["suppressionSources"].as_array().unwrap().len(), 2);
    effect_command(&table, &path, json!({"kind":"apply","effect":{
        "name":"Difesa temporanea","description":"","concentration":false,"reference":reference(spell,1),
        "modifiers":[{"kind":"armorClass","amount":3}]}})).await;
    let view = get(&table, &table.dm, &path).await;
    assert_eq!(view["effects"][0]["modifiers"][0]["amount"], 3);
    let effect = view["effects"][0]["id"].clone();
    let set = |source: &Value, enabled: bool, origin: &str| {
        json!({"kind":"setSuppression","sourceId":source,
        "target":{"kind":"effect","effectId":effect,"origin":origin},"enabled":enabled})
    };
    let invalid = command(&table, &view, set(&b, true, "artifactOrDeitySpell"));
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &path, Some(&invalid))
            .await
            .0,
        409
    );
    for source in [&a, &b] {
        effect_command(&table, &path, set(source, true, "ordinarySpell")).await;
        effect_command(&table, &path, json!({"kind":"setSuppression","sourceId":source,"target":{"kind":"character"},"enabled":true})).await;
    }
    effect_command(&table, &path, json!({"kind":"setSuppression","sourceId":&a,"target":{"kind":"character"},"enabled":false})).await;
    let view = get(&table, &table.dm, &path).await;
    assert_eq!(view["magicBlocked"], true);
    assert_eq!(view["effects"][0]["magicallySuppressed"], true);
    assert_eq!(view["effects"][0]["modifiers"], json!([]));
    assert_eq!(view["effects"][0]["suppressingSources"], json!([b]));
    let item = Uuid::new_v4();
    let definition = json!({"name":"Luce d’ambra", "mechanics":{"kind":"magic-item","data":{"charges":{"maximum":3}}}});
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime)
                VALUES($1,$2,$3,1,$4,$5)")
        .bind(item).bind(table.campaign).bind(target).bind(definition)
        .bind(json!({"charges":{"current":2,"maximum":3}})).execute(&db).await.unwrap();
    let inventory = format!("/characters/{target}/inventory");
    let inv = get(&table, &table.dm, &inventory).await;
    assert_eq!(inv["items"][0]["gear"]["magicallySuppressed"], false);
    assert_eq!(inv["items"][0]["gear"]["charges"]["current"], 2);

    effect_command(
        &table,
        &path,
        json!({"kind":"setSuppression","sourceId":&b,
        "target":{"kind":"item","itemId":item},"enabled":true}),
    )
    .await;
    let inv = get(&table, &table.dm, &inventory).await;
    assert_eq!(inv["items"][0]["gear"]["magicallySuppressed"], true);
    assert_eq!(inv["items"][0]["gear"]["charges"]["current"], 2);
    effect_command(
        &table,
        &path,
        json!({"kind":"setSuppression","sourceId":&b,
        "target":{"kind":"character"},"enabled":false}),
    )
    .await;
    assert_eq!(get(&table, &table.dm, &path).await["magicBlocked"], false);
    let inv = get(&table, &table.dm, &inventory).await;
    assert_eq!(inv["items"][0]["gear"]["magicallySuppressed"], true);
    assert_eq!(inv["items"][0]["gear"]["charges"]["current"], 2);
    let blocked = command(
        &table,
        &inv,
        json!({"kind":"useItem","itemId":item,"amount":1}),
    );
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &inventory, Some(&blocked))
            .await
            .0,
        409
    );
    let runtime = format!("/characters/{target}/runtime");
    let resource = async || {
        let view = get(&table, &table.dm, &runtime).await;
        let key = format!("item-charge.{item}");
        view["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["key"] == key)
            .unwrap()
            .clone()
    };
    let pool = resource().await;
    let spend = json!({"kind":"spendResource","resourceId":pool["id"],"amount":1});
    let blocked = command(
        &table,
        &get(&table, &table.dm, &runtime).await,
        spend.clone(),
    );
    let (status, error) = table
        .request(&table.dm, Method::POST, &runtime, Some(&blocked))
        .await;
    assert_eq!(status, 409, "{error}");
    assert_eq!(
        error["error"]["message"],
        "Le proprietà magiche dell’oggetto sono soppresse."
    );
    assert_eq!(resource().await, pool);
    effect_command(
        &table,
        &runtime,
        json!({"kind":"correctResource","resourceId":pool["id"],"current":1,"maximum":3}),
    )
    .await;
    effect_command(
        &table,
        &runtime,
        json!({"kind":"recoverResource","resourceId":pool["id"],"amount":1}),
    )
    .await;
    let retained = get(&table, &table.dm, &inventory).await;
    assert_eq!(retained["items"][0]["gear"]["charges"]["current"], 2);
    assert_eq!(retained["items"][0]["gear"]["magicallySuppressed"], true);

    let set_item_contact = |enabled| {
        json!({"kind":"setSuppression","sourceId":&b,
        "target":{"kind":"item","itemId":item},"enabled":enabled})
    };
    effect_command(&table, &path, set_item_contact(false)).await;
    effect_command(&table, &runtime, spend).await;
    assert_eq!(resource().await["current"], 1);
    effect_command(&table, &path, set_item_contact(true)).await;
    let inv = get(&table, &table.dm, &inventory).await;
    let remove = command(
        &table,
        &inv,
        json!({"kind":"correctItem","itemId":item,
        "expectedItemRevision":inv["items"][0]["revision"],"quantity":0,"reason":"Rimosso dal tavolo"}),
    );
    let (status, receipt) = table
        .request(&table.dm, Method::POST, &inventory, Some(&remove))
        .await;
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(get(&table, &table.dm, &inventory).await["items"], json!([]));
    let tracked_item: bool = sqlx::query_scalar(
        "SELECT COALESCE(state#>'{magicSuppression,items}' ? $2::text,false)
        FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(target)
    .bind(item)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(!tracked_item);

    let template = fight_command(
        &table,
        "saveDefinition",
        json!({"title":"Prova soppressione","mode":"public",
        "creatures":[{"name":"Eco","kind":"enemy","quantity":1,"maxHp":24,"visibility":{"identity":true,"initiative":true}}]}),
    )
    .await;
    let template_id = template["id"].clone();
    let template_revision = template["revision"].clone();
    fight_command(&table, "startEncounter", json!({"definitionId":template_id,"definitionRevision":template_revision,"characters":[caster_a]})).await;
    let fight = get(&table, &table.dm, "/combat").await;
    let participant = |fight: &Value, name: &str| {
        fight["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("Missing {name} in {fight}"))
            .clone()
    };
    let enemy = participant(&fight, "Eco");
    let player = participant(&fight, "Personaggio sintetico");
    fight_command(
        &table,
        "initiative",
        json!({"rowId":player["rowId"],"total":20}),
    )
    .await;
    fight_command(
        &table,
        "initiative",
        json!({"rowId":enemy["rowId"],"total":10}),
    )
    .await;
    fight_command(&table, "startTurns", json!({})).await;
    fight_command(&table, "condition", json!({"participantId":enemy["id"],"operation":"apply",
        "effect":{"name":"Stasi di quarzo","description":"","concentration":false,"condition":"stunned","modifiers":[]}})).await;
    let enemy_after = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    let temporary = enemy_after["effects"][0]["id"].clone();
    fight_command(
        &table,
        "anchorEffect",
        json!({"participantId":enemy["id"],"effectId":temporary,
        "anchor":"turnEnd","anchorParticipantId":enemy["id"],"rounds":1}),
    )
    .await;
    fight_command(&table, "magicSuppression", json!({"participantId":enemy["id"],"sourceId":&b,
        "target":{"kind":"effect","effectId":temporary,"origin":"ordinaryMagic","intersection":"area"},"enabled":true})).await;
    let suppressed = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    assert_eq!(suppressed["effects"][0]["magicallySuppressed"], true);
    assert_eq!(suppressed["effects"][0]["duration"]["roundsRemaining"], 1);
    fight_command(&table, "nextTurn", json!({})).await;
    fight_command(&table, "nextTurn", json!({})).await;
    let expired = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    assert_eq!(expired["effects"], json!([]));

    effect_command(
        &table,
        &format!("/characters/{caster_b}/effects"),
        json!({"kind":"endConcentration","concentrationId":&b}),
    )
    .await;
    let view = get(&table, &table.dm, &path).await;
    assert_eq!(view["magicBlocked"], false);
    assert_eq!(view["effects"][0]["magicallySuppressed"], false);
    assert_eq!(view["effects"][0]["modifiers"][0]["amount"], 3);
    assert_eq!(view["suppressionSources"][0]["id"], a);

    fight_command(&table,"condition",json!({"participantId":enemy["id"],"operation":"apply",
        "effect":{"name":"Stasi di prova","description":"","concentration":false,"condition":"stunned","modifiers":[]}})).await;
    let restrained = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    let restraint = &restrained["effects"][0]["id"];
    fight_command(&table,"magicSuppression",json!({"participantId":enemy["id"],"sourceId":a,
        "target":{"kind":"effect","effectId":restraint,"origin":"ordinaryMagic","intersection":"area"},"enabled":true})).await;
    fight_command(
        &table,
        "startCreatureConcentration",
        json!({"participantId":enemy["id"],"spell":reference(spell,1),"castLevel":1,"expectedConcentrationId":null}),
    )
    .await;
    let concentrating = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    let creature_focus: Uuid =
        serde_json::from_value(concentrating["concentration"]["id"].clone()).unwrap();

    // Mark the encounter fixture as a summon with the identifier used by its domain.
    let encounter = fight["active"]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let enemy_id = enemy["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    sqlx::query("UPDATE grimoria.combat_encounters SET state=jsonb_set(state,'{participants}',(
        SELECT jsonb_agg(CASE WHEN member_value->>'id'=$2::text THEN member_value || jsonb_build_object('summonId',$2::text) ELSE member_value END ORDER BY pos)
        FROM jsonb_array_elements(state->'participants') WITH ORDINALITY AS member(member_value,pos))) WHERE id=$1")
        .bind(encounter).bind(enemy_id).execute(&db).await.unwrap();
    let present = get(&table, &table.player, "/combat").await;
    assert_ne!(participant(&present, "Eco")["id"], enemy["id"]);
    fight_command(
        &table,
        "magicSuppression",
        json!({"participantId":enemy_id,"sourceId":&a,
        "target":{"kind":"summon"},"enabled":true}),
    )
    .await;
    let absent = get(&table, &table.player, "/combat").await;
    assert!(
        !absent["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["name"] == "Eco")
    );
    let dm = get(&table, &table.dm, "/combat").await;
    assert_eq!(participant(&dm, "Eco")["magicSuppressedSummon"], json!([a]));
    effect_command(
        &table,
        &format!("/characters/{caster_a}/effects"),
        json!({"kind":"endConcentration","concentrationId":&a}),
    )
    .await;
    let restored = participant(&get(&table, &table.dm, "/combat").await, "Eco");
    assert!(restored["concentration"].is_null());
    assert_eq!(restored["effects"][0]["magicallySuppressed"], false);
    let terminated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.creature_concentration_ends WHERE concentration_id=$1",
    )
    .bind(creature_focus)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(terminated, 1);
    let again = get(&table, &table.player, "/combat").await;
    assert_eq!(
        participant(&again, "Eco")["id"],
        participant(&present, "Eco")["id"]
    );
}
