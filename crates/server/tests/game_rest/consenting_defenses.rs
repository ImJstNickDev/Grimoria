use super::qualified::{Catalog, reference};
use super::*;

async fn ok(
    table: &Table,
    actor: &Actor,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Value {
    let (status, body) = table.request(actor, method, path, body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

fn command(view: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn consenting_cast_defenses_follow_one_recipient_and_its_casters_concentration(db: PgPool) {
    let table = Table::new(&db).await;
    let caster = table.character(&db, &table.player, 22).await;
    let recipient = table.character(&db, &table.other, 22).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-mental-ward";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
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
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":30},"components":{"verbal":true},"concentration":true,
        "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
        "castEffectWindow":{"version":1,"on":"willing"},"effectLifecycle":{"version":1,
            "damageResistances":["psychic"],"savingThrowAdvantages":["int","wis","cha"]}}),true).await;
    for entry in [class, spell] {
        catalog.pin(&db, &table, caster, entry, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    let recipient_token: Uuid = sqlx::query_scalar(
        "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
         FROM grimoria.characters c JOIN grimoria.memberships m
         ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id) WHERE c.id=$1",
    )
    .bind(recipient)
    .fetch_one(&db)
    .await
    .unwrap();
    let effects = format!("/characters/{recipient}/effects");
    let dm_view = ok(&table, &table.dm, Method::GET, &effects, None).await;
    let ordinary = |reference, modifiers| {
        command(
            &dm_view,
            json!({"kind":"apply","effect":{
                "name":"Protezione sintetica","description":"","reference":reference,
                "concentration":false,"modifiers":modifiers
            }}),
        )
    };
    let (status, response) = table
        .request(
            &table.dm,
            Method::POST,
            &effects,
            Some(&ordinary(spell_ref.clone(), json!([]))),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    ok(
        &table,
        &table.dm,
        Method::POST,
        &effects,
        Some(&ordinary(
            Value::Null,
            json!([
                {"kind":"resistance","damageType":"psychic"}
            ]),
        )),
    )
    .await;

    let path = format!("/characters/{caster}/magic");
    let options = ok(
        &table,
        &table.player,
        Method::POST,
        &format!("{path}/options"),
        Some(&json!({"spell":spell_ref})),
    )
    .await;
    let selection = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":1,
        "resourceId":slot,"targets":[{"kind":"person","id":recipient_token}],
        "attestations":{"voice":true}});
    let commands = format!("{path}/commands");
    let prepared = ok(&table,&table.player,Method::POST,&commands,Some(&command(&options,
        json!({"kind":"prepare","selection":selection,"expectedTurn":null,"expectedConcentrationId":null})
    ))).await;
    ok(
        &table,
        &table.player,
        Method::POST,
        &commands,
        Some(&command(
            &options,
            json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1}),
        )),
    )
    .await;
    let cast = format!("/magic/{}/effects", prepared["intentId"].as_str().unwrap());
    let panel = ok(&table, &table.dm, Method::GET, &cast, None).await;
    assert_eq!(panel["requiredOutcome"], "willing");
    assert_eq!(panel["permitsWilling"], true);
    assert_eq!(panel["targets"].as_array().unwrap().len(), 1);
    assert_eq!(panel["targets"][0]["characterId"], json!(recipient));
    assert_eq!(
        table
            .request(&table.other, Method::GET, &cast, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let mut apply = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":panel["membershipEpoch"],"expectedSessionId":panel["sessionId"],
        "castRevision":panel["castRevision"],"expectedRevision":panel["targets"][0]["revision"],
        "characterId":recipient});
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &cast, Some(&apply))
            .await
            .0,
        StatusCode::CONFLICT
    );
    apply["attestedOutcome"] = json!("willing");
    let mut wrong = apply.clone();
    wrong["characterId"] = json!(caster);
    let caster_effects = format!("/characters/{caster}/effects");
    let owner = ok(&table, &table.player, Method::GET, &caster_effects, None).await;
    wrong["expectedRevision"] = owner["revision"].clone();
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &cast, Some(&wrong))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let granted = ok(&table, &table.dm, Method::POST, &cast, Some(&apply)).await;
    assert_eq!(
        ok(&table, &table.dm, Method::POST, &cast, Some(&apply)).await,
        granted
    );
    let own = ok(&table, &table.other, Method::GET, &effects, None).await;
    let ward = own["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == granted["effectId"])
        .unwrap();
    assert_eq!(
        ward["modifiers"],
        json!([
            {"kind":"resistance","damageType":"psychic"},
            {"kind":"savingThrowAdvantage","ability":"int"},
            {"kind":"savingThrowAdvantage","ability":"wis"},
            {"kind":"savingThrowAdvantage","ability":"cha"}
        ])
    );
    assert!(ward.get("concentrationId").is_none());
    assert_eq!(
        table
            .request(&table.player, Method::GET, &effects, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert!(owner["effects"].as_array().unwrap().is_empty());

    let hp = format!("/characters/{recipient}/hp");
    let profile = ok(&table, &table.dm, Method::GET, &hp, None).await;
    ok(
        &table,
        &table.dm,
        Method::POST,
        &hp,
        Some(&command(
            &profile,
            json!({"kind":"configureRules","mode":"automatic","defenses":[]}),
        )),
    )
    .await;
    let profile = ok(&table, &table.dm, Method::GET, &hp, None).await;
    for (basis, kind, expected) in [
        ("original", "psychic", 4),
        ("original", "fire", 9),
        ("final", "psychic", 9),
    ] {
        let body = json!({"expectedRevision":profile["revision"],"expectedSessionId":profile["sessionId"],
            "expectedMembershipEpoch":profile["membershipEpoch"],
            "operation":{"kind":"damage","basis":basis,"parts":[{"type":kind,"amount":9}]}});
        let preview = ok(
            &table,
            &table.dm,
            Method::POST,
            &format!("{hp}/preview"),
            Some(&body),
        )
        .await;
        assert_eq!(
            preview["resolution"]["parts"][0]["finalAmount"], expected,
            "{preview}"
        );
    }
    let resolved = ok(
        &table,
        &table.dm,
        Method::POST,
        &hp,
        Some(&command(
            &profile,
            json!({
                "kind":"damage","basis":"final","parts":[{"type":"psychic","amount":9}]
            }),
        )),
    )
    .await;
    assert_eq!(resolved["resolution"]["parts"][0]["finalAmount"], 9);
    for (kind, ability, requested, effective) in [
        ("save", "int", "normal", Some("advantage")),
        ("save", "wis", "normal", Some("advantage")),
        ("save", "cha", "normal", Some("advantage")),
        ("save", "con", "normal", None),
        ("ability", "int", "normal", None),
        ("save", "int", "disadvantage", Some("normal")),
    ] {
        let roll = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":profile["membershipEpoch"],"recipients":[recipient],
            "label":"Tiro sintetico","kind":kind,"stat":ability,"mode":requested});
        let result = ok(
            &table,
            &table.dm,
            Method::POST,
            "/narrative/rolls",
            Some(&roll),
        )
        .await;
        let route = format!("/narrative/rolls/{}", result["id"].as_str().unwrap());
        let roll = ok(&table, &table.other, Method::GET, &route, None).await;
        assert_eq!(roll["recipients"][0]["mode"].as_str(), effective, "{roll}");
    }

    let owner = ok(&table, &table.player, Method::GET, &caster_effects, None).await;
    assert!(!owner["concentration"]["id"].is_null());
    let end = command(
        &owner,
        json!({"kind":"endConcentration","concentrationId":owner["concentration"]["id"]}),
    );
    ok(
        &table,
        &table.player,
        Method::POST,
        &caster_effects,
        Some(&end),
    )
    .await;
    let after = ok(&table, &table.other, Method::GET, &effects, None).await;
    let remaining = after["effects"].as_array().unwrap();
    assert_eq!(remaining.len(), 1, "{after}");
    assert_eq!(
        remaining[0]["modifiers"],
        json!([{"kind":"resistance","damageType":"psychic"}])
    );
    assert_eq!(
        ok(&table, &table.dm, Method::POST, &cast, Some(&apply)).await,
        granted
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn correcting_a_cast_defense_cannot_change_its_original_concentration_link(db: PgPool) {
    let table = Table::new(&db).await;
    let recipient = table.character(&db, &table.other, 22).await;
    let caster = table.character(&db, &table.player, 22).await;
    let catalog = Catalog::install(&db, &table).await;
    let ward = "spell.phb-2024.fixture-independent-ward";
    let focus = "spell.phb-2024.fixture-unrelated-focus";
    let ward_ref = reference(ward, 1);
    let rule = json!({"version":1,"damageResistances":["psychic"]});
    catalog
        .entry(
            &db,
            ward,
            "spell",
            1,
            json!({"level":1,"concentration":false,
        "duration":{"kind":"timed","amount":1,"unit":"minute"},"effectLifecycle":rule}),
            true,
        )
        .await;
    catalog
        .entry(
            &db,
            focus,
            "spell",
            1,
            json!({"level":1,"concentration":true,
        "duration":{"kind":"timed","amount":1,"unit":"minute"}}),
            true,
        )
        .await;
    catalog.pin(&db, &table, recipient, ward, 1).await;
    catalog.pin(&db, &table, caster, focus, 1).await;
    let release: Uuid = sqlx::query_scalar(
        "SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1",
    )
    .bind(table.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    let active_concentration = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
           (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
         VALUES($1,$2,$3,$4,$5,1,'2024')",
    )
    .bind(table.campaign)
    .bind(caster)
    .bind(active_concentration)
    .bind(release)
    .bind(focus)
    .execute(&db)
    .await
    .unwrap();
    let independent = Uuid::new_v4();
    let transcribed = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1")
        .bind(recipient)
        .bind(json!({"effects":[
            {"id":independent,"operational":true,"reference":ward_ref,"sourceReleaseId":release,
             "concentration":false,"lifecycle":rule},
            {"id":transcribed,"operational":false,"reference":ward_ref,"concentration":false}
        ]}))
        .execute(&db)
        .await
        .unwrap();

    let path = format!("/characters/{recipient}/effects");
    let before = ok(&table, &table.dm, Method::GET, &path, None).await;
    let correct = |view: &Value, id, link: Option<Uuid>| {
        command(
            view,
            json!({
                "kind":"correct","effectId":id,"effect":{"name":"","description":"Correzione motivata",
                    "reference":ward_ref,"concentration":false,"concentrationId":link,"modifiers":[]}
            }),
        )
    };
    let (status, response) = table
        .request(
            &table.dm,
            Method::POST,
            &path,
            Some(&correct(&before, independent, Some(active_concentration))),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    assert_eq!(
        response["error"]["message"],
        "La difesa conserva il collegamento alla concentrazione stabilito dal lancio."
    );
    assert_eq!(
        ok(&table, &table.dm, Method::GET, &path, None).await,
        before
    );

    ok(
        &table,
        &table.dm,
        Method::POST,
        &path,
        Some(&correct(&before, independent, None)),
    )
    .await;
    let corrected = ok(&table, &table.dm, Method::GET, &path, None).await;
    ok(
        &table,
        &table.dm,
        Method::POST,
        &path,
        Some(&correct(&corrected, transcribed, None)),
    )
    .await;
    let after = ok(&table, &table.other, Method::GET, &path, None).await;
    let rows = after["effects"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, id) in rows.iter().zip([independent, transcribed]) {
        assert_eq!(row["id"], json!(id));
        assert_eq!(
            row["modifiers"],
            json!([{"kind":"resistance","damageType":"psychic"}])
        );
        assert_eq!(row["concentration"], false);
    }
}
