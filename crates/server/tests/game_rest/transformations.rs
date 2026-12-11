use super::{
    qualified::{Catalog, reference},
    *,
};

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn form_damage_overflows_to_original_hit_points(db: PgPool) {
    exercise(db, "formWithOverflow", "overflow").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_ending_form_discards_only_its_own_temporary_points(db: PgPool) {
    exercise(db, "formTemporary", "competing").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_form_with_no_temporary_points_ends_before_reconnection(db: PgPool) {
    exercise(db, "formTemporary", "depleted").await;
}

async fn exercise(db: PgPool, hit_points: &str, ending: &str) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let caster = table.character(&db, &table.player, 15).await;
    let recipient = table.character(&db, &table.other, 12).await;
    let class = "class.phb-2024.fixture-caster";
    let spell = "spell.phb-2024.fixture-change";
    let form = "creature.phb-2024.fixture-form";
    let sr = reference(spell, 1);
    let cl = reference(class, 1);
    let fr = reference(form, 1);
    let original_effect = Uuid::new_v4();

    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis","castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({
        "level":1,"castingTime":{"amount":1,"unit":"action"},"school":"transmutation",
        "components":{},"duration":{"kind":"timed","amount":1,"unit":"minute"},
        "concentration":true,"range":{"kind":"touch"},"save":{"ability":"wis","success":"custom"},
        "transformation":{
            "version":1,"hitPoints":hit_points,"retain":["alignment","personality"],
            "creatureType":"beast","equipment":"melded","blocksSpeech":true,"blocksCasting":true,"targetSave":"failedSave"
        }
    }),true).await;
    catalog
        .entry(
            &db,
            form,
            "creature",
            1,
            json!({"statBlock":{
                "type":"beast","challenge":1,"size":"small","armorClass":13,"hitPoints":8,
                "abilities":{"str":8,"dex":16,"con":12,"int":4,"wis":13,"cha":8},
                "movement":[{"mode":"walk","feet":45}],"saves":[{"ability":"dex","bonus":5}],
                "skills":[{"name":"Stealth","bonus":5}]
            }}),
            true,
        )
        .await;
    for pin in [class, spell] {
        catalog.pin(&db, &table, caster, pin, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster)
        .bind(json!({"classes":[cl]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[sr]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1")
        .bind(recipient)
        .bind(json!({"effects":[{"id":original_effect,"name":"Riferimento","description":"","concentration":false}]}))
        .execute(&db).await.unwrap();

    let magic = format!("/characters/{caster}/magic");
    let (status, opts) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":sr})),
        )
        .await;
    assert_eq!(status, 200, "{opts}");
    let target = &opts["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "person")
        .unwrap()["id"];
    let command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":operation})
    };
    let (status, prepared) = table.request(&table.player,Method::POST,&format!("{magic}/commands"),
        Some(&command(json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,"selection":{
            "spell":sr,"source":cl,"mode":"slot","level":1,"resourceId":slot,"targets":[{"kind":"person","id":target}]
        }})))).await;
    assert_eq!(status, 200, "{prepared}");
    let (status, cast) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/commands"),
            Some(&command(
                json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1}),
            )),
        )
        .await;
    assert_eq!(status, 200, "{cast}");
    let remaining: i32 = sqlx::query_scalar(
        "SELECT (state #>> '{resources,0,current}')::integer
         FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(caster)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 0);
    let route = format!("/magic/{}/effects", cast["intentId"].as_str().unwrap());
    let (status, panel) = table.request(&table.dm, Method::GET, &route, None).await;
    assert_eq!(status, 200, "{panel}");
    assert_eq!(panel["requiresForm"], true);
    assert_eq!(panel["requiredOutcome"], "failedSave");
    let forms = format!("{route}/forms?characterId={recipient}");
    assert_eq!(
        table
            .request(&table.other, Method::GET, &forms, None)
            .await
            .0,
        403
    );
    let (status, listed) = table.request(&table.dm, Method::GET, &forms, None).await;
    assert_eq!(status, 200, "{listed}");
    assert_eq!(listed["forms"][0]["form"], fr);

    let mut application = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":panel["membershipEpoch"],"castRevision":cast["intentRevision"],
        "characterId":recipient,"attestedOutcome":"failedSave","transformation":{"form":fr}});
    if hit_points == "formTemporary" {
        application["transformation"]["temporaryChoice"] = json!("replace");
    }
    let mut unavailable = application.clone();
    unavailable["transformation"]["form"]["revision"] = json!(2);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&unavailable))
            .await
            .0,
        404
    );
    assert_eq!(
        table
            .request(&table.player, Method::POST, &route, Some(&application))
            .await
            .0,
        403
    );
    let (status, applied) = table
        .request(&table.dm, Method::POST, &route, Some(&application))
        .await;
    assert_eq!(status, 200, "{applied}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&application))
            .await
            .1,
        applied
    );

    let hp = format!("/characters/{recipient}/hp");
    let effects = format!("/characters/{recipient}/effects");
    let (_, active) = table
        .request(&table.other, Method::GET, &effects, None)
        .await;
    assert_eq!(active["transformation"]["form"], fr);
    assert_eq!(active["transformation"]["effectId"], applied["effectId"]);
    assert!(active["transformation"].get("original").is_none());
    let (_, active_hp) = table.request(&table.dm, Method::GET, &hp, None).await;
    let classic = hit_points == "formWithOverflow";
    assert_eq!(
        active_hp["hitPoints"],
        if classic {
            json!({"current":8,"maximum":8,"temporary":2})
        } else {
            json!({"current":12,"maximum":24,"temporary":8})
        }
    );
    let hp_command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":active_hp["revision"],"expectedSessionId":table.session,
        "expectedMembershipEpoch":active_hp["membershipEpoch"],"operation":operation})
    };
    let damage = |amount| json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":amount}]});

    let expected = match ending {
        "overflow" | "depleted" => {
            let input = hp_command(damage(if classic { 13 } else { 11 }));
            let (status, receipt) = table
                .request(&table.dm, Method::POST, &hp, Some(&input))
                .await;
            assert_eq!(status, 200, "{receipt}");
            assert_eq!(receipt["life"]["state"], "healthy");
            assert_eq!(
                table
                    .request(&table.dm, Method::POST, &hp, Some(&input))
                    .await
                    .1,
                receipt
            );
            json!({"current":9,"maximum":24,"temporary":0})
        }
        "competing" => {
            let (status, granted) = table
                .request(
                    &table.dm,
                    Method::POST,
                    &hp,
                    Some(&hp_command(
                        json!({"kind":"grantTemporary","amount":6,"replace":true}),
                    )),
                )
                .await;
            assert_eq!(status, 200, "{granted}");
            let (_, caster_effects) = table
                .request(
                    &table.player,
                    Method::GET,
                    &format!("/characters/{caster}/effects"),
                    None,
                )
                .await;
            let (status, ended) = table.request(&table.player,Method::POST,&format!("/characters/{caster}/effects"),
                Some(&json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
                    "expectedMembershipEpoch":caster_effects["membershipEpoch"],"expectedRevision":caster_effects["revision"],
                    "operation":{"kind":"endConcentration","concentrationId":caster_effects["concentration"]["id"]}}))).await;
            assert_eq!(status, 200, "{ended}");
            json!({"current":12,"maximum":24,"temporary":6})
        }
        _ => unreachable!(),
    };
    let (_, finished) = table
        .request(&table.other, Method::GET, &effects, None)
        .await;
    assert!(finished["transformation"].is_null(), "{finished}");
    assert_eq!(finished["effects"].as_array().unwrap().len(), 1);
    assert_eq!(finished["effects"][0]["id"], original_effect.to_string());
    let (_, status) = table.request(&table.other, Method::GET, &hp, None).await;
    assert_eq!(status["hitPoints"], expected);
}
