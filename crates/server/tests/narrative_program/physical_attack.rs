use super::*;

async fn request(f: &Fixture, actor: &Member, mut fields: Value) -> Value {
    fields["protocolVersion"] = json!(1);
    fields["commandId"] = json!(Uuid::new_v4());
    fields["expectedMembershipEpoch"] = f.program(actor).await["membershipEpoch"].clone();
    fields
}

async fn success(response: Response) -> Value {
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_close_hit_against_a_hidden_paralyzed_creature_is_critical_after_attestation(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    combat::apply(&f, &f.dm, "startEncounter", json!({
        "title":"La cripta", "mode":"hidden", "characters":[a.character,b.character],
        "creatures":[{"name":"Custode velato","kind":"enemy","maxHp":30,"armorClass":18,"quantity":1}]
    })).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let target = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Custode velato")
        .unwrap();
    combat::apply(&f, &f.dm, "condition", json!({"participantId":target["id"],"operation":"apply",
        "effect":{"name":"Vincolo segreto","description":"","concentration":false,"modifiers":[],"condition":"paralyzed"}})).await;
    let create = request(&f, &f.dm, json!({
        "kind":"attack","label":"Tiro fisico","mode":"normal","recipients":[a.character],"adjustment":5,
        "attackContext":{"target":{"kind":"creature","encounterId":view["active"]["id"],"participantId":target["id"]},"withinFiveFeet":true}
    })).await;
    let saved = success(
        f.api(&f.dm, Method::POST, "/rolls", Some(create.clone()))
            .await,
    )
    .await;
    assert_eq!(
        saved,
        success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await
    );
    let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
    let modify = format!("{detail}/{}", a.character.unwrap());
    let own = success(f.api(a, Method::GET, &detail, None).await).await;
    assert_eq!(own["mode"], "advantage");
    assert_eq!(own["recipients"][0]["modifier"], 5.0);
    assert!(own.get("attackContext").is_none());
    assert!(own.get("attackTargetName").is_none());
    assert!(!own.to_string().contains(target["id"].as_str().unwrap()));
    assert!(!own.to_string().contains("Vincolo segreto"));
    assert_eq!(
        f.api(b, Method::GET, &detail, None).await.status(),
        StatusCode::NOT_FOUND
    );

    let hit = request(
        &f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":1,"attackHit":true}),
    )
    .await;
    assert_eq!(
        f.api(&f.dm, Method::PUT, &modify, Some(hit)).await.status(),
        StatusCode::CONFLICT
    );
    let answer = request(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":11}),
    )
    .await;
    success(f.api(a, Method::PUT, &modify, Some(answer)).await).await;
    let unauthorized = request(
        &f,
        a,
        json!({"action":"resolveAttack","expectedRevision":2,"attackHit":true}),
    )
    .await;
    assert_eq!(
        f.api(a, Method::PUT, &modify, Some(unauthorized))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let before = success(f.api(&f.codm, Method::GET, &detail, None).await).await;
    assert_eq!(before["attackTargetName"], "Custode velato");
    assert_eq!(before["recipients"][0]["canResolveAttack"], true);
    assert!(before["recipients"][0].get("attackOutcome").is_none());

    let miss = request(
        &f,
        &f.codm,
        json!({"action":"resolveAttack","expectedRevision":2,"attackHit":false}),
    )
    .await;
    let first = success(
        f.api(&f.codm, Method::PUT, &modify, Some(miss.clone()))
            .await,
    )
    .await;
    assert_eq!(first["attackOutcome"], "miss");
    assert_eq!(
        first,
        success(f.api(&f.codm, Method::PUT, &modify, Some(miss)).await).await
    );

    let correction = request(
        &f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":3,"attackHit":true}),
    )
    .await;
    let amended = success(f.api(&f.dm, Method::PUT, &modify, Some(correction)).await).await;
    assert_eq!(amended["attackOutcome"], "critical");
    assert_eq!(amended["attackCriticalCause"], "condition");
    let own = success(f.api(a, Method::GET, &detail, None).await).await;
    assert_eq!(own["recipients"][0]["total"], 11);
    assert!(own["recipients"][0].get("attackOutcome").is_none());
    assert!(own["recipients"][0].get("canResolveAttack").is_none());
    let creature = combat::snapshot(&f, &f.dm).await["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == target["id"])
        .unwrap()
        .clone();
    assert_eq!(creature["hp"], 30);
}

fn condition(kind: &str, edition: &str) -> Value {
    json!({"id":Uuid::new_v4(),"operational":true,"lifecycle":{"version":1,"condition":{"kind":kind,"edition":edition}}})
}

async fn effects(db: &PgPool, f: &Fixture, member: &Member, effects: Vec<Value>) {
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}',jsonb_build_object('effects',$4::jsonb))
        ON CONFLICT (character_id) DO UPDATE SET state=excluded.state")
        .bind(member.character).bind(f.campaign).bind(member.id).bind(json!(effects))
        .execute(db).await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn persistent_item_curses_use_exact_attunement_and_authoritative_roll_damage_and_magic(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let [attacker, original, bearer] = &f.players;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let installed = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(
                serde_json::from_str(include_str!(
                    "../../../../contracts/rules/fixtures/persistent-item-curse.json"
                ))
                .unwrap(),
            ),
        )
        .await,
    )
    .await;
    success(call(&f.app, &f.dm, Method::PUT, &format!("{}/catalog/lock",f.base),
        Some(json!({"ruleset":"2024","releaseIds":[installed["releaseId"]],"expectedReleaseIds":[]}))).await).await;
    let session = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    for participant in &f.players {
        effects(&db, &f, participant, vec![]).await;
        sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
            .bind(participant.character)
            .bind(json!({"level":1,"hitPoints":{"current":25,"maximum":25},"abilityScores":{
                "strength":10,"dexterity":14,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
            .execute(&db).await.unwrap();
    }
    let character = format!("{}/characters/{}", f.base, bearer.character.unwrap());
    let inventory = format!("{character}/inventory");
    let effect_path = format!("{character}/effects");
    let hp = format!("{character}/hp");
    let command = async |url: &str, operation: Value| {
        let view = success(call(&f.app, &f.dm, Method::GET, url, None).await).await;
        call(
            &f.app,
            &f.dm,
            Method::POST,
            url,
            Some(json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
                "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation
            })),
        )
        .await
    };
    let grant = async |entry: &str| {
        let receipt = success(
            command(
                &inventory,
                json!({"kind":"assign","reward":{"kind":"grantItem",
            "distribution":"each","quantity":1,"item":{"reference":{"packId":"demo.curse",
            "packVersion":"1.0.0","entryId":entry,"revision":1}}}}),
            )
            .await,
        )
        .await;
        receipt["itemId"].clone()
    };
    let shield = grant("magic-item.curse.echoing-shield").await;
    let coat = grant("magic-item.curse.glass-coat").await;
    let equip = async |item: &Value, equipped: bool| {
        success(
            command(
                &inventory,
                json!({"kind":"equip","itemId":item,"equipped":equipped}),
            )
            .await,
        )
        .await
    };
    let attune = async |item: &Value, attuned: bool| {
        success(
            command(
                &inventory,
                json!({"kind":"attune","itemId":item,"attuned":attuned,
            "overrideReason":"Prova sintetica di transizione"}),
            )
            .await,
        )
        .await
    };
    equip(&shield, true).await;
    equip(&coat, true).await;
    attune(&shield, true).await;
    attune(&coat, true).await;
    let get_effects =
        async || success(call(&f.app, &f.dm, Method::GET, &effect_path, None).await).await;
    let stored = get_effects().await;
    assert_eq!(stored["effects"].as_array().unwrap().len(), 2);
    let curse_id = stored["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reference"]["entryId"] == "magic-item.curse.echoing-shield")
        .unwrap()["id"]
        .clone();
    assert_eq!(stored["effects"][0]["itemCurse"], true);
    assert_eq!(
        command(&effect_path, json!({"kind":"end","effectId":curse_id}))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let preview = async |basis: &str, types: &[&str], provenance: Option<Value>| {
        let view = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
        let parts: Vec<_> = types
            .iter()
            .map(|kind| json!({"type":kind,"amount":6}))
            .collect();
        let mut operation = json!({"kind":"damage","basis":basis,"parts":parts});
        if let Some(provenance) = provenance {
            operation["provenance"] = provenance;
        }
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{hp}/preview"),
            Some(json!({
                "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
                "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation
            })),
        )
        .await
    };
    let hp_view = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    let shield_revision = &hp_view["rangedWeaponShields"][0]["itemRevision"];
    let held = |held: bool| {
        Some(json!({"attackSource":"rangedWeapon",
        "heldShield":{"itemId":shield,"itemRevision":shield_revision,"held":held}}))
    };
    assert_eq!(
        preview("original", &["piercing"], None).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        success(preview("original", &["piercing"], held(true)).await).await["resolution"]["totalDamage"],
        3
    );
    assert_eq!(
        success(preview("original", &["piercing"], held(false)).await).await["resolution"]["totalDamage"],
        6
    );
    assert_eq!(
        success(
            preview(
                "original",
                &["cold", "thunder"],
                Some(json!({"attackSource":"spellAttack"}))
            )
            .await
        )
        .await["resolution"]["totalDamage"],
        15
    );
    assert_eq!(
        success(preview("final", &["thunder"], held(true)).await).await["resolution"]["totalDamage"],
        6
    );

    let active_form = json!({
        "effectId":Uuid::new_v4(),
        "form":{"packId":"demo.curse","packVersion":"1.0.0","entryId":"creature.curse.test-form","revision":1},
        "release":installed["releaseId"],
        "definition":{"version":1,"hitPoints":"retain","retain":[],"creatureType":"beast","equipment":"melded"},
        "profile":{"type":"beast","size":"medium","abilities":{},"armorClass":12,"hitPoints":25,"challenge":1},
        "ownsTemporary":false
    });
    let set_form = async |form: Value| {
        sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{transformation}',$2) WHERE character_id=$1")
            .bind(bearer.character).bind(form).execute(&db).await.unwrap();
    };
    set_form(active_form.clone()).await;
    let melded = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    assert!(melded.get("rangedWeaponShields").is_none());
    assert_eq!(
        success(preview("original", &["cold", "thunder"], None).await).await["resolution"]["totalDamage"],
        18
    );
    assert_eq!(get_effects().await["effects"].as_array().unwrap().len(), 2);
    let mut worn = active_form.clone();
    worn["definition"]["equipment"] = json!("chosen");
    worn["worn"] = json!([shield]);
    set_form(worn).await;
    assert_eq!(
        success(preview("original", &["cold", "thunder"], held(true)).await).await["resolution"]["totalDamage"],
        9
    );
    sqlx::query(
        "UPDATE grimoria.character_sheets SET state=state-'transformation' WHERE character_id=$1",
    )
    .bind(bearer.character)
    .execute(&db)
    .await
    .unwrap();

    let field_id = Uuid::new_v4();
    let field_cast = Uuid::new_v4();
    let field_ref = json!({"packId":"demo.curse","packVersion":"1.0.0","entryId":"spell.curse.silent-room","revision":1});
    let release = serde_json::from_value::<Uuid>(installed["releaseId"].clone()).unwrap();
    sqlx::query("INSERT INTO grimoria.character_concentrations (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
        VALUES ($1,$2,$3,$4,'spell.curse.silent-room',1,'2014')")
        .bind(f.campaign).bind(original.character).bind(field_id).bind(release).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
        VALUES ($1,$2,$3,$4,$5,'confirmed',$6,$7,$8)")
        .bind(field_cast).bind(f.campaign).bind(original.character)
        .bind(serde_json::from_value::<Uuid>(f.program(original).await["membershipEpoch"].clone()).unwrap())
        .bind(serde_json::from_value::<Uuid>(session["id"].clone()).unwrap())
        .bind(json!({"spell":field_ref})).bind(json!({"concentrationAfter":field_id})).bind(release)
        .execute(&db).await.unwrap();
    let occupy = |enabled| {
        json!({"kind":"setSuppression","sourceId":field_id,
        "target":{"kind":"character"},"enabled":enabled})
    };
    let item_contact = |item: &Value, enabled| {
        json!({"kind":"setSuppression","sourceId":field_id,
        "target":{"kind":"item","itemId":item},"enabled":enabled})
    };
    success(command(&effect_path, occupy(true)).await).await;
    let carrier_only = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    assert!(carrier_only.get("rangedWeaponShields").is_some());
    for item in [&shield, &coat] {
        success(command(&effect_path, item_contact(item, true)).await).await;
    }
    let suppressed_gear = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    assert!(suppressed_gear.get("rangedWeaponShields").is_none());
    assert_eq!(
        success(preview("original", &["cold", "thunder"], None).await).await["resolution"]["totalDamage"],
        18
    );
    for curse in stored["effects"].as_array().unwrap() {
        success(command(&effect_path, json!({"kind":"setSuppression","sourceId":field_id,
            "target":{"kind":"effect","effectId":curse["id"],"origin":"ordinaryMagic"},"enabled":true})).await).await;
    }
    let suppressed_effects = get_effects().await;
    assert_eq!(suppressed_effects["effects"].as_array().unwrap().len(), 2);
    assert!(suppressed_effects["effects"].as_array().unwrap().iter().all(|effect|
        effect["magicallySuppressed"] == true && effect["modifiers"] == json!([])));
    let suppressed_candidates = success(
        f.api(&f.dm, Method::GET, "/rolls/missile-attraction", None)
            .await,
    )
    .await;
    assert_eq!(suppressed_candidates["candidates"], json!([]));
    assert_eq!(
        success(preview("original", &["cold", "thunder"], None).await).await["resolution"]["totalDamage"],
        12
    );
    success(command(&effect_path, occupy(false)).await).await;
    let items_only = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    assert!(items_only.get("rangedWeaponShields").is_none());
    for item in [&shield, &coat] {
        success(command(&effect_path, item_contact(item, false)).await).await;
    }
    assert_eq!(
        success(
            preview(
                "original",
                &["cold", "thunder"],
                Some(json!({"attackSource":"spellAttack"}))
            )
            .await
        )
        .await["resolution"]["totalDamage"],
        15
    );

    equip(&shield, false).await;
    attune(&shield, false).await;
    attune(&shield, true).await;
    assert_eq!(get_effects().await["effects"].as_array().unwrap().len(), 2);
    let possessions = success(call(&f.app, &f.dm, Method::GET, &inventory, None).await).await;
    let detached = possessions["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == shield)
        .unwrap();
    success(
        command(
            &inventory,
            json!({"kind":"dropItem","itemId":shield,
        "expectedItemRevision":detached["revision"],"quantity":1,"context":"Banco di prova"}),
        )
        .await,
    )
    .await;
    assert_eq!(get_effects().await["effects"].as_array().unwrap().len(), 2);
    equip(&coat, false).await;
    assert_eq!(
        success(preview("original", &["cold", "thunder"], None).await).await["resolution"]["totalDamage"],
        18
    );
    assert_eq!(
        success(
            preview(
                "original",
                &["piercing"],
                Some(json!({"attackSource":"rangedWeapon"}))
            )
            .await
        )
        .await["resolution"]["totalDamage"],
        6
    );
    assert_eq!(
        f.api(attacker, Method::GET, "/rolls/missile-attraction", None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let candidates = success(
        f.api(&f.dm, Method::GET, "/rolls/missile-attraction", None)
            .await,
    )
    .await;
    assert_eq!(candidates["candidates"][0]["effectId"], curse_id);
    let shoot = async |source: &str, attraction: Option<Value>| {
        let mut context = json!({"target":{"kind":"character","characterId":original.character},
            "attackMode":"ranged","attackSource":source});
        if let Some(attraction) = attraction {
            context["missileAttraction"] = attraction;
        }
        let input = request(
            &f,
            &f.dm,
            json!({"kind":"attack","label":"Tiro fisico","mode":"normal",
            "recipients":[attacker.character],"attackContext":context}),
        )
        .await;
        f.api(&f.dm, Method::POST, "/rolls", Some(input)).await
    };
    let nearby = |distance| {
        Some(json!({"kind":"nearby","characterId":bearer.character,
        "effectId":curse_id,"distanceFeet":distance}))
    };
    assert_eq!(
        shoot("rangedWeapon", None).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        shoot("rangedWeapon", nearby(11)).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        shoot("meleeWeapon", nearby(10)).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        shoot("spellAttack", nearby(10)).await.status(),
        StatusCode::BAD_REQUEST
    );
    let spell_roll = success(shoot("spellAttack", None).await).await;
    let spell_roll_path = format!("/rolls/{}", spell_roll["id"].as_str().unwrap());
    let spell_roll_view = success(f.api(&f.dm, Method::GET, &spell_roll_path, None).await).await;
    assert_eq!(
        spell_roll_view["attackContext"]["target"]["characterId"],
        json!(original.character)
    );
    let redirected = success(shoot("rangedWeapon", nearby(10)).await).await;
    let roll_route = format!("/rolls/{}", redirected["id"].as_str().unwrap());
    let dm = success(f.api(&f.dm, Method::GET, &roll_route, None).await).await;
    assert_eq!(
        dm["attackContext"]["target"]["characterId"],
        json!(bearer.character)
    );
    assert_eq!(
        dm["attackContext"]["redirectedFrom"]["characterId"],
        json!(original.character)
    );
    let player = success(f.api(attacker, Method::GET, &roll_route, None).await).await;
    assert!(player.get("attackContext").is_none());
    assert!(combat::snapshot(&f, &f.dm).await["active"].is_null());

    let cast = Uuid::new_v4();
    let spell = json!({"packId":"demo.curse","packVersion":"1.0.0","entryId":"spell.curse.quiet-hands","revision":1});
    let token: Uuid = sqlx::query_scalar(
        "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
         FROM grimoria.characters c JOIN grimoria.memberships m ON (c.campaign_id,c.account_id)=(m.campaign_id,m.account_id)
         WHERE c.id=$1"
    ).bind(bearer.character).fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
        VALUES ($1,$2,$3,$4,$5,'confirmed',$6,'{}',$7)")
        .bind(cast).bind(f.campaign).bind(attacker.character)
        .bind(serde_json::from_value::<Uuid>(f.program(attacker).await["membershipEpoch"].clone()).unwrap())
        .bind(serde_json::from_value::<Uuid>(session["id"].clone()).unwrap())
        .bind(json!({"spell":spell,"source":spell,"mode":"slot","level":3,"targets":[{"kind":"person","id":token}]}))
        .bind(serde_json::from_value::<Uuid>(installed["releaseId"].clone()).unwrap())
        .execute(&db).await.unwrap();
    let cast_path = format!("{}/magic/{cast}/effects", f.base);
    success(command(&effect_path, occupy(true)).await).await;
    let options = success(call(&f.app, &f.dm, Method::GET, &cast_path, None).await).await;
    assert_eq!(options["requiresCurseTargetTouched"], true);
    assert_eq!(
        options["targets"][0]["characterId"],
        json!(bearer.character)
    );
    let mut cure = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":session["id"],"expectedMembershipEpoch":options["membershipEpoch"],
        "castRevision":options["castRevision"],"characterId":bearer.character,
        "expectedRevision":options["targets"][0]["revision"]});
    assert_eq!(
        call(&f.app, &f.dm, Method::POST, &cast_path, Some(cure.clone()))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    cure["curseTargetTouched"] = json!(true);
    assert_eq!(
        call(&f.app, &f.dm, Method::POST, &cast_path, Some(cure.clone()))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(get_effects().await["effects"].as_array().unwrap().len(), 2);
    success(command(&effect_path, occupy(false)).await).await;
    let outside = success(call(&f.app, &f.dm, Method::GET, &cast_path, None).await).await;
    cure["expectedRevision"] = outside["targets"][0]["revision"].clone();
    let removed =
        success(call(&f.app, &f.dm, Method::POST, &cast_path, Some(cure.clone())).await).await;
    assert_eq!(
        removed,
        success(call(&f.app, &f.dm, Method::POST, &cast_path, Some(cure)).await).await
    );
    assert_eq!(get_effects().await["effects"], json!([]));
    let inventory_view = success(call(&f.app, &f.dm, Method::GET, &inventory, None).await).await;
    let retained = inventory_view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == coat)
        .unwrap();
    assert_eq!(retained["gear"]["attuned"], true);
    assert_eq!(
        success(preview("original", &["thunder"], None).await).await["resolution"]["totalDamage"],
        6
    );
    assert_eq!(
        shoot("rangedWeapon", nearby(10)).await.status(),
        StatusCode::NOT_FOUND
    );

    assert_eq!(retained["gear"]["canAttestItemCurse"], true);
    let restore = json!({"kind":"attestItemCurse","itemId":coat,"itemRevision":retained["revision"],
        "reason":"Il Dungeon Master ha verificato la maledizione pregressa."});
    success(command(&inventory, restore.clone()).await).await;
    assert_eq!(
        command(&inventory, restore).await.status(),
        StatusCode::CONFLICT
    );
    let replacement = get_effects().await["effects"][0]["id"].clone();
    assert_ne!(replacement, curse_id);
    success(command(&effect_path, json!({"kind":"liftItemCurse","effectId":replacement,"reason":"Una magia analoga confermata dal Dungeon Master."})).await).await;
    assert_eq!(get_effects().await["effects"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn ranged_attack_projects_held_shield_defense_only_to_the_dm(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [attacker, defender, _] = &f.players;
    success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    effects(&db, &f, defender, vec![]).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(defender.character)
        .bind(json!({"level":1,"hitPoints":{"current":10,"maximum":10},"abilityScores":{
            "strength":10,"dexterity":14,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
        .execute(&db).await.unwrap();
    let shield = Uuid::new_v4();
    let definition = json!({
        "reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.arrow-catching-shield","revision":5},
        "mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},
            "data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}
    });
    sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
        VALUES ($1,$2,$3,1,$4,$5)")
        .bind(shield).bind(f.campaign).bind(defender.character).bind(definition)
        .bind(json!({"equipped":true,"attuned":true}))
        .execute(&db).await.unwrap();
    let attack = async |mode: Option<&str>, shield_held: Option<bool>| {
        let mut context = json!({"target":{"kind":"character","characterId":defender.character}});
        if let Some(mode) = mode {
            context["attackMode"] = json!(mode);
        }
        if let Some(held) = shield_held {
            context["targetShieldHeld"] = json!(held);
        }
        let create = request(&f, &f.dm, json!({
            "kind":"attack","label":"Tiro fisico","mode":"normal","recipients":[attacker.character],
            "attackContext":context
        })).await;
        let saved = success(
            f.api(&f.dm, Method::POST, "/rolls", Some(create.clone()))
                .await,
        )
        .await;
        assert_eq!(
            saved,
            success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await
        );
        format!("/rolls/{}", saved["id"].as_str().unwrap())
    };
    for (mode, held, expected) in [
        (None, Some(true), Value::Null),
        (Some("melee"), Some(true), Value::Null),
        (Some("ranged"), None, Value::Null),
        (Some("ranged"), Some(false), Value::Null),
        (Some("ranged"), Some(true), json!({"value":16.0,"bonus":2})),
    ] {
        let detail = attack(mode, held).await;
        let dm = success(f.api(&f.dm, Method::GET, &detail, None).await).await;
        assert_eq!(dm["attackContext"]["contextualArmorClass"], expected);
        let own = success(f.api(attacker, Method::GET, &detail, None).await).await;
        assert!(own.get("attackContext").is_none());
    }

    // The contextual addend precedes a floor instead of adding to it.
    let floor = json!({
        "id":Uuid::new_v4(),"operational":true,
        "reference":{"packId":"qa.attack","packVersion":"1.0.0","entryId":"spell.qa.ward","revision":1},
        "definition":{"version":1,"trigger":"effectApplied","contributions":[
            {"stat":"armor.class","operation":"minimum","value":{"op":"constant","value":17}}
        ]}
    });
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(defender.character)
        .bind(json!({"effects":[floor]}))
        .execute(&db)
        .await
        .unwrap();
    let detail = attack(Some("ranged"), Some(true)).await;
    let dm = success(f.api(&f.dm, Method::GET, &detail, None).await).await;
    assert_eq!(
        dm["attackContext"]["contextualArmorClass"],
        json!({"value":17.0,"bonus":2})
    );

    let change = format!("{detail}/{}", attacker.character.unwrap());
    let answer = request(
        &f,
        attacker,
        json!({"action":"answer","expectedRevision":1,"total":17}),
    )
    .await;
    success(f.api(attacker, Method::PUT, &change, Some(answer)).await).await;
    let resolve = request(
        &f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":2,"attackHit":true}),
    )
    .await;
    let resolved = success(f.api(&f.dm, Method::PUT, &change, Some(resolve)).await).await;
    assert_eq!(resolved["attackOutcome"], "hit");
    let hp = format!("{}/characters/{}/hp", f.base, defender.character.unwrap());
    let view = success(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    assert_eq!(view["hitPoints"]["current"], 10);
    let final_damage = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":{
            "kind":"damage","basis":"final","parts":[{"type":"piercing","amount":3}]
    }});
    let damage = success(call(&f.app, &f.dm, Method::POST, &hp, Some(final_damage)).await).await;
    assert_eq!(damage["resolution"]["after"]["current"], 7);

    sqlx::query("UPDATE grimoria.inventory_items SET runtime=runtime || $2 WHERE id=$1")
        .bind(shield)
        .bind(json!({"attuned":false}))
        .execute(&db)
        .await
        .unwrap();
    let detail = attack(Some("ranged"), Some(true)).await;
    let dm = success(f.api(&f.dm, Method::GET, &detail, None).await).await;
    assert!(dm["attackContext"].get("contextualArmorClass").is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn weapon_allocation_uses_the_first_attack_and_survives_until_the_next_own_start(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [attacker, defender, _] = &f.players;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let pack = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/balanced-weapon.json"
    ))
    .unwrap();
    let release = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(pack),
        )
        .await,
    )
    .await;
    success(call(&f.app, &f.dm, Method::PUT, &format!("{}/catalog/lock",f.base),
        Some(json!({"ruleset":"2024","releaseIds":[release["releaseId"]],"expectedReleaseIds":[]}))).await).await;
    success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    effects(&db, &f, attacker, vec![]).await;
    effects(&db, &f, defender, vec![]).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(attacker.character).bind(json!({"level":1,"hitPoints":{"current":10,"maximum":10},
            "abilityScores":{"strength":14,"dexterity":14,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
        .execute(&db).await.unwrap();

    let inventory = format!(
        "{}/characters/{}/inventory",
        f.base,
        attacker.character.unwrap()
    );
    let inventory_send = async |operation: Value| {
        let view = success(call(&f.app, &f.dm, Method::GET, &inventory, None).await).await;
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &inventory,
            Some(json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
                "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation
            })),
        )
        .await
    };
    let inventory_command = async |operation: Value| success(inventory_send(operation).await).await;
    let assigned = inventory_command(json!({"kind":"assign","reward":{"kind":"grantItem",
        "distribution":"each","quantity":1,"item":{"reference":{"packId":"demo.balance",
            "packVersion":"1.0.0","entryId":"magic-item.balance.allocation-blade","revision":1}}}}))
    .await;
    let item = &assigned["itemId"];
    inventory_command(json!({"kind":"equip","itemId":item,"equipped":true})).await;
    inventory_command(
        json!({"kind":"attune","itemId":item,"attuned":true,"overrideReason":"Prova sintetica"}),
    )
    .await;
    let armor_class = async || {
        let path = format!(
            "{}/characters/{}/sheet",
            f.base,
            attacker.character.unwrap()
        );
        success(call(&f.app, &f.dm, Method::GET, &path, None).await).await
            ["runtimeStatistics"]["values"]["armor.class"]["value"].clone()
    };
    assert_eq!(armor_class().await, 12.0);
    let attack_request =
        async |armor: Option<u8>| {
            let view = success(call(&f.app, &f.dm, Method::GET, &inventory, None).await).await;
            let current = view["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == *item)
                .unwrap();
            let mut usage = json!({"itemId":item,"itemRevision":current["revision"],"held":true});
            if let Some(armor) = armor {
                usage["armor"] = json!(armor);
            }
            request(&f, &f.dm, json!({
            "kind":"attack","label":"Tiro fisico","mode":"normal","adjustment":4,
            "recipients":[attacker.character],"attackContext":{
                "target":{"kind":"character","characterId":defender.character},"weaponUse":usage
            }
        })).await
        };
    let unsupported = attack_request(Some(2)).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(unsupported))
            .await
            .status(),
        StatusCode::CONFLICT
    );

    combat::apply(&f, &f.dm, "startEncounter", json!({
        "title":"Prova","mode":"public","characters":[attacker.character,defender.character],"creatures":[]
    })).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let participant = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(attacker.character))
        .unwrap();
    for row in view["active"]["rows"].as_array().unwrap() {
        let owns_turn = row["members"]
            .as_array()
            .unwrap()
            .contains(&participant["id"]);
        combat::apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":if owns_turn {20} else {1}}),
        )
        .await;
    }
    combat::apply(&f, &f.dm, "startTurns", json!({})).await;
    let no_choice = attack_request(None).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(no_choice))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let choice = attack_request(Some(2)).await;
    let saved = success(
        f.api(&f.dm, Method::POST, "/rolls", Some(choice.clone()))
            .await,
    )
    .await;
    assert_eq!(
        saved,
        success(f.api(&f.dm, Method::POST, "/rolls", Some(choice)).await).await
    );
    let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
    let own = success(f.api(attacker, Method::GET, &detail, None).await).await;
    assert_eq!(own["recipients"][0]["modifier"], 5.0);
    assert_eq!(own["weaponDamageBonus"], 1);
    assert!(own.get("attackContext").is_none());
    let answer = request(
        &f,
        attacker,
        json!({"action":"answer","expectedRevision":1,"total":15}),
    )
    .await;
    success(
        f.api(
            attacker,
            Method::PUT,
            &format!("{detail}/{}", attacker.character.unwrap()),
            Some(answer),
        )
        .await,
    )
    .await;
    assert_eq!(armor_class().await, 14.0);

    // An intersection suspends the item's magic while its turn allocation stays in effect.
    let contact = json!({"magicSuppression":{"items":{(item.as_str().unwrap()):[Uuid::new_v4()]}}});
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(attacker.character)
        .bind(contact)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(armor_class().await, 12.0);
    let unavailable = attack_request(None).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(unavailable))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let mut mundane = attack_request(None).await;
    mundane["attackContext"]
        .as_object_mut()
        .unwrap()
        .remove("weaponUse");
    let ordinary = success(f.api(&f.dm, Method::POST, "/rolls", Some(mundane)).await).await;
    let detail = format!("/rolls/{}", ordinary["id"].as_str().unwrap());
    let roll = success(f.api(attacker, Method::GET, &detail, None).await).await;
    assert!(roll["weaponDamageBonus"].is_null());
    sqlx::query("UPDATE grimoria.character_sheets SET state=state - 'magicSuppression' WHERE character_id=$1")
        .bind(attacker.character)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(armor_class().await, 14.0);

    let too_late = attack_request(Some(0)).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(too_late))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    inventory_command(json!({"kind":"holdAllocatedWeapon","itemId":item,"held":false})).await;
    assert_eq!(armor_class().await, 12.0);
    let same_turn = attack_request(None).await;
    success(f.api(&f.dm, Method::POST, "/rolls", Some(same_turn)).await).await;
    assert_eq!(armor_class().await, 14.0);
    combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(armor_class().await, 14.0);
    let off_turn = attack_request(None).await;
    let stored = success(f.api(&f.dm, Method::POST, "/rolls", Some(off_turn)).await).await;
    let reaction = format!("/rolls/{}", stored["id"].as_str().unwrap());
    assert_eq!(
        success(f.api(attacker, Method::GET, &reaction, None).await).await["weaponDamageBonus"],
        1
    );
    let hold = json!({"kind":"holdAllocatedWeapon","itemId":item,"held":true});
    inventory_command(json!({"kind":"equip","itemId":item,"equipped":false})).await;
    assert_eq!(armor_class().await, 12.0, "unequipped on the other turn");
    assert_eq!(
        inventory_send(hold.clone()).await.status(),
        StatusCode::CONFLICT
    );
    inventory_command(json!({"kind":"equip","itemId":item,"equipped":true})).await;
    assert_eq!(
        armor_class().await,
        12.0,
        "equipping alone restores no grip"
    );
    inventory_command(hold.clone()).await;
    assert_eq!(
        armor_class().await,
        14.0,
        "regripping restores the unexpired allocation"
    );
    // The Dungeon Master reconciles attunement at the table without advancing a turn.
    inventory_command(
        json!({"kind":"attune","itemId":item,"attuned":false,"overrideReason":"Prova sintetica"}),
    )
    .await;
    assert_eq!(armor_class().await, 12.0, "detuned on the other turn");
    assert_eq!(
        inventory_send(hold.clone()).await.status(),
        StatusCode::CONFLICT
    );
    inventory_command(
        json!({"kind":"attune","itemId":item,"attuned":true,"overrideReason":"Prova sintetica"}),
    )
    .await;
    assert_eq!(
        armor_class().await,
        12.0,
        "restored attunement gives no grip"
    );
    inventory_command(hold.clone()).await;
    assert_eq!(
        armor_class().await,
        14.0,
        "restored attunement and explicit grip"
    );
    combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(armor_class().await, 12.0);
    let clear = attack_request(Some(0)).await;
    let stored = success(f.api(&f.dm, Method::POST, "/rolls", Some(clear)).await).await;
    let roll = format!("/rolls/{}", stored["id"].as_str().unwrap());
    assert_eq!(
        success(f.api(attacker, Method::GET, &roll, None).await).await["weaponDamageBonus"],
        3
    );
    assert_eq!(armor_class().await, 12.0);
    combat::apply(&f, &f.dm, "conclude", json!({})).await;
    assert_eq!(inventory_send(hold).await.status(), StatusCode::CONFLICT);
    let outside = attack_request(None).await;
    let stored = success(f.api(&f.dm, Method::POST, "/rolls", Some(outside)).await).await;
    let roll = format!("/rolls/{}", stored["id"].as_str().unwrap());
    assert_eq!(
        success(f.api(attacker, Method::GET, &roll, None).await).await["weaponDamageBonus"],
        3
    );
    assert_eq!(armor_class().await, 12.0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn sword_of_kas_allocation_requires_attack_action_and_preserves_damage(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [attacker, defender, _] = &f.players;
    success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    effects(&db, &f, attacker, vec![]).await;
    effects(&db, &f, defender, vec![]).await;
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(attacker.character).bind(json!({"level":1,"hitPoints":{"current":10,"maximum":10},
            "abilityScores":{"strength":14,"dexterity":14,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
        .execute(&db).await.unwrap();
    let item = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
        VALUES ($1,$2,$3,1,$4,$5)")
        .bind(item).bind(f.campaign).bind(attacker.character)
        .bind(json!({"reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.sword-of-kas","revision":5},
            "mechanics":{"kind":"magic-item","releaseId":Uuid::new_v4(),"baseKind":"weapon",
                "baseData":{"tags":["m"]},"data":{"attunement":true,"modifiers":[
                    {"stat":"attack","operation":"add","value":3},{"stat":"damage","operation":"add","value":3}
                ]}}})).bind(json!({"equipped":true,"attuned":true}))
        .execute(&db).await.unwrap();
    combat::apply(&f,&f.dm,"startEncounter",json!({
        "title":"Prova","mode":"public","characters":[attacker.character,defender.character],"creatures":[]
    })).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let owner = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(attacker.character))
        .unwrap();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&owner["id"]) {
            20
        } else {
            1
        };
        combat::apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat::apply(&f, &f.dm, "startTurns", json!({})).await;

    let attack_request = async |armor: Option<u8>, action: bool| {
        let mut usage = json!({"itemId":item,"itemRevision":1,"held":true});
        if let Some(armor) = armor {
            usage["armor"] = json!(armor);
        }
        if action {
            usage["attackAction"] = json!({"pool":"action"});
        }
        request(
            &f,
            &f.dm,
            json!({"kind":"attack","label":"Tiro fisico","mode":"normal","adjustment":4,
                "recipients":[attacker.character],"attackContext":{
                    "target":{"kind":"character","characterId":defender.character},"weaponUse":usage
                }
            }),
        )
        .await
    };
    let denied = attack_request(Some(2), false).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(denied))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let declaration = attack_request(Some(2), true).await;
    let saved = success(
        f.api(&f.dm, Method::POST, "/rolls", Some(declaration.clone()))
            .await,
    )
    .await;
    assert_eq!(
        saved,
        success(
            f.api(&f.dm, Method::POST, "/rolls", Some(declaration))
                .await
        )
        .await
    );
    let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
    let result = success(f.api(attacker, Method::GET, &detail, None).await).await;
    assert_eq!(result["recipients"][0]["modifier"], 5.0);
    assert_eq!(result["weaponDamageBonus"], 3);
    let duplicate = attack_request(Some(1), true).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(duplicate))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let sheet = format!(
        "{}/characters/{}/sheet",
        f.base,
        attacker.character.unwrap()
    );
    let armor_class = async || {
        success(call(&f.app,&f.dm,Method::GET,&sheet,None).await).await
        ["runtimeStatistics"]["values"]["armor.class"]["value"].clone()
    };
    assert_eq!(armor_class().await, 14.0);
    sqlx::query(
        "UPDATE grimoria.inventory_items SET runtime=runtime || $2,revision=revision+1 WHERE id=$1",
    )
    .bind(item)
    .bind(json!({"equipped":false}))
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(armor_class().await, 14.0);
    combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(armor_class().await, 14.0);
    combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(armor_class().await, 12.0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn shield_redirection_shares_reaction_authority_across_physical_and_magic_attacks(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let [attacker, original, interceptor] = &f.players;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let installed = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(
                serde_json::from_str(include_str!(
                    "../../../../contracts/rules/fixtures/glasswork.json"
                ))
                .unwrap(),
            ),
        )
        .await,
    )
    .await;
    let session = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    for participant in &f.players {
        effects(&db, &f, participant, vec![]).await;
        sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
            .bind(participant.character)
            .bind(json!({"level":1,"hitPoints":{"current":10,"maximum":10},"abilityScores":{
                "strength":10,"dexterity":14,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10}}))
            .execute(&db).await.unwrap();
    }
    let shield = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
        VALUES ($1,$2,$3,1,$4,$5)")
        .bind(shield).bind(f.campaign).bind(interceptor.character)
        .bind(json!({"reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.arrow-catching-shield","revision":5},
            "mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},"data":{"attunement":true}}}))
        .bind(json!({"equipped":true,"attuned":true}))
        .execute(&db).await.unwrap();
    combat::apply(&f, &f.dm, "startEncounter", json!({
        "title":"Prova","mode":"public","characters":[attacker.character,original.character,interceptor.character],"creatures":[
            {"name":"Sentinella esposta","kind":"enemy","maxHp":8,"quantity":1,"visibility":{"identity":true,"initiative":true,"health":true}},
            {"name":"Sentinella velata","kind":"enemy","maxHp":8,"quantity":1,"visibility":{"identity":false,"initiative":true,"health":false}}
        ]
    })).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let participants = view["active"]["participants"].as_array().unwrap();
    let attacker_id = &participants
        .iter()
        .find(|row| row["characterId"] == json!(attacker.character))
        .unwrap()["id"];
    let interceptor_id = &participants
        .iter()
        .find(|row| row["characterId"] == json!(interceptor.character))
        .unwrap()["id"];
    for row in view["active"]["rows"].as_array().unwrap() {
        let members = row["members"].as_array().unwrap();
        let total = if members.contains(attacker_id) {
            20
        } else if members.contains(interceptor_id) {
            10
        } else {
            1
        };
        combat::apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat::apply(&f, &f.dm, "startTurns", json!({})).await;
    let redirect = json!({"characterId":interceptor.character,"itemId":shield,"itemRevision":1,
        "distanceFeet":5,"held":true,"reactionConfirmed":true});
    let physical = |mode: &str, redirect: Value| {
        json!({"kind":"attack","label":"Tiro fisico","mode":"normal",
        "recipients":[attacker.character],"attackContext":{"target":{"kind":"character","characterId":original.character},
            "attackMode":mode,"redirect":redirect}})
    };
    let melee = request(&f, &f.dm, physical("melee", redirect.clone())).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(melee))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let mut far = redirect.clone();
    far["distanceFeet"] = json!(6);
    let distant = request(&f, &f.dm, physical("ranged", far)).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(distant))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(interceptor.character)
        .bind(json!({"magicSuppression":{"items":{(shield.to_string()):[Uuid::new_v4()]}}}))
        .execute(&db)
        .await
        .unwrap();
    let suppressed = request(&f, &f.dm, physical("ranged", redirect.clone())).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(suppressed))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE grimoria.character_sheets SET state=state - 'magicSuppression' WHERE character_id=$1")
        .bind(interceptor.character)
        .execute(&db)
        .await
        .unwrap();
    let declared = request(&f, &f.dm, physical("ranged", redirect.clone())).await;
    let rolled = success(
        f.api(&f.dm, Method::POST, "/rolls", Some(declared.clone()))
            .await,
    )
    .await;
    assert_eq!(
        rolled,
        success(f.api(&f.dm, Method::POST, "/rolls", Some(declared)).await).await
    );
    let detail = format!("/rolls/{}", rolled["id"].as_str().unwrap());
    let dm = success(f.api(&f.dm, Method::GET, &detail, None).await).await;
    assert_eq!(
        dm["attackContext"]["target"]["characterId"],
        json!(interceptor.character)
    );
    assert_eq!(
        dm["attackContext"]["redirectedFrom"]["characterId"],
        json!(original.character)
    );
    assert_eq!(dm["attackContext"]["contextualArmorClass"]["value"], 16.0);
    let player = success(f.api(attacker, Method::GET, &detail, None).await).await;
    assert!(player.get("attackContext").is_none());

    let cast = Uuid::new_v4();
    let spell = json!({"packId":"demo.prism-atelier","packVersion":"1.0.0","entryId":"spell.prismatelier.refraction","revision":1});
    let token: Uuid = sqlx::query_scalar(
        "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
         FROM grimoria.characters c JOIN grimoria.memberships m ON (c.campaign_id,c.account_id)=(m.campaign_id,m.account_id)
         WHERE c.id=$1"
    ).bind(original.character).fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
                  VALUES ($1,$2,$3,$4,$5,'confirmed',$6,'{}',$7)")
        .bind(cast).bind(f.campaign).bind(attacker.character)
        .bind(serde_json::from_value::<Uuid>(f.program(attacker).await["membershipEpoch"].clone()).unwrap())
        .bind(serde_json::from_value::<Uuid>(session["id"].clone()).unwrap())
        .bind(json!({"spell":spell,"source":spell,"mode":"cantrip","level":0,"targets":[{"kind":"person","id":token}]}))
        .bind(serde_json::from_value::<Uuid>(installed["releaseId"].clone()).unwrap())
        .execute(&db).await.unwrap();
    let attack_path = format!("{}/magic/{cast}/attack-defense", f.base);
    let options = success(call(&f.app, &f.dm, Method::GET, &attack_path, None).await).await;
    assert_eq!(
        options["targets"][0]["characterId"],
        json!(original.character)
    );
    assert_eq!(
        call(&f.app, attacker, Method::GET, &attack_path, None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let magic = |revision: i32| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":options["membershipEpoch"],"expectedSessionId":session["id"],
        "castRevision":revision,"targetIndex":0,"attackMode":"ranged","redirect":redirect})
    };
    let denied = call(&f.app, &f.dm, Method::POST, &attack_path, Some(magic(1))).await;
    assert_eq!(
        denied.status(),
        StatusCode::CONFLICT,
        "{}",
        body(denied).await
    );
    combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    let chosen = magic(1);
    let changed = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &attack_path,
            Some(chosen.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(
        changed,
        success(call(&f.app, &f.dm, Method::POST, &attack_path, Some(chosen)).await).await
    );
    assert_eq!(
        changed["target"]["characterId"],
        json!(interceptor.character)
    );
    assert_eq!(changed["contextualArmorClass"]["value"], 16.0);
    let changed_options = success(call(&f.app, &f.dm, Method::GET, &attack_path, None).await).await;
    assert_eq!(
        changed_options["targets"][0]["characterId"],
        json!(interceptor.character)
    );
    assert_eq!(changed_options["targets"][0]["redirected"], true);
    let duplicate = call(&f.app, &f.dm, Method::POST, &attack_path, Some(magic(2))).await;
    assert_eq!(
        duplicate.status(),
        StatusCode::CONFLICT,
        "{}",
        body(duplicate).await
    );

    let visible = participants
        .iter()
        .find(|row| row["name"] == "Sentinella esposta")
        .unwrap();
    let hidden = participants
        .iter()
        .find(|row| row["name"] == "Sentinella velata")
        .unwrap();
    let prepared_attack = async |target: Value| {
        let fresh = Uuid::new_v4();
        sqlx::query("INSERT INTO grimoria.magic_casts
           (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
           SELECT $1,campaign_id,character_id,membership_epoch,session_id,'confirmed',
             jsonb_set(selection,'{targets}',$2),'{}',spell_release_id FROM grimoria.magic_casts WHERE id=$3")
            .bind(fresh).bind(json!([target])).bind(cast).execute(&db).await.unwrap();
        format!("{}/magic/{fresh}/attack-defense", f.base)
    };
    let unknown =
        prepared_attack(json!({"kind":"description","text":"Una sentinella al tavolo"})).await;
    let view = success(call(&f.app, &f.dm, Method::GET, &unknown, None).await).await;
    assert_eq!(view["targets"][0]["kind"], "description");
    assert_eq!(view["creatures"].as_array().unwrap().len(), 1);
    assert_eq!(view["creatures"][0]["name"], "Sentinella esposta");
    let attestation = |id: &Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":options["membershipEpoch"],"expectedSessionId":session["id"],
            "castRevision":1,"targetIndex":0,"attackMode":"ranged","attestedTarget":{"kind":"creature","id":id,"withinRange":true}
        })
    };
    for guessed in [&hidden["id"], &hidden["presentationId"]] {
        assert_eq!(
            call(
                &f.app,
                &f.dm,
                Method::POST,
                &unknown,
                Some(attestation(guessed))
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );
    }
    let mut unconfirmed = attestation(&view["creatures"][0]["id"]);
    unconfirmed["attestedTarget"]["withinRange"] = json!(false);
    assert_eq!(
        call(&f.app, &f.dm, Method::POST, &unknown, Some(unconfirmed))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let bound = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &unknown,
            Some(attestation(&view["creatures"][0]["id"])),
        )
        .await,
    )
    .await;
    assert_eq!(bound["target"]["name"], "Sentinella esposta");
    assert_eq!(bound["castRevision"], 2);
    let hidden_cast =
        prepared_attack(json!({"kind":"creature","id":hidden["presentationId"]})).await;
    let view = success(call(&f.app, &f.dm, Method::GET, &hidden_cast, None).await).await;
    assert!(view["targets"].as_array().unwrap().is_empty());
    let guess = call(&f.app, &f.dm, Method::POST, &hidden_cast, Some(magic(1))).await;
    assert_eq!(guess.status(), StatusCode::NOT_FOUND);

    let rows = combat::snapshot(&f, &f.dm).await["active"]["rows"]
        .as_array()
        .unwrap()
        .len();
    for _ in 0..rows {
        combat::apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let known_cast =
        prepared_attack(json!({"kind":"creature","id":visible["presentationId"]})).await;
    let retargeted =
        success(call(&f.app, &f.dm, Method::POST, &known_cast, Some(magic(1))).await).await;
    assert_eq!(
        retargeted["target"]["characterId"],
        json!(interceptor.character)
    );
    assert_eq!(retargeted["contextualArmorClass"]["value"], 16.0);

    combat::apply(&f, &f.dm, "conclude", json!({})).await;
    let scene =
        prepared_attack(json!({"kind":"description","text":"Una persona alla porta"})).await;
    let named = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":options["membershipEpoch"],"expectedSessionId":session["id"],
        "castRevision":1,"targetIndex":0,"attackMode":"ranged",
        "attestedTarget":{"kind":"character","id":original.character,"withinRange":true}
    });
    let attested = success(call(&f.app, &f.dm, Method::POST, &scene, Some(named)).await).await;
    assert_eq!(attested["target"]["characterId"], json!(original.character));
    let rejected = call(&f.app, &f.dm, Method::POST, &scene, Some(magic(2))).await;
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn qualified_editions_use_relative_sight_distance_and_grapple_source(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, outsider] = &f.players;
    let session = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let session_id = session["id"].as_str().unwrap();
    let target = json!({"kind":"character","characterId":b.character});
    let base = json!({"kind":"attack","label":"Tiro fisico", "mode":"normal", "recipients":[a.character], "adjustment":7, "attackContext":{"target":target}});
    let bonus = json!({"id":Uuid::new_v4(),"operational":true,
        "reference":{"packId":"test.physical-attack","packVersion":"1.0.0","entryId":"spell.test.bonus","revision":1},
        "lifecycle":{"version":1,"physicalRollBonus":{"scopes":["attack","save"],"count":1,"sides":4}}});
    let exhaustion =
        json!({"id":Uuid::new_v4(),"operational":true,"exhaustion":{"edition":"2024","level":1}});
    effects(
        &db,
        &f,
        a,
        vec![condition("grappled", "2024"), bonus, exhaustion],
    )
    .await;
    effects(&db, &f, b, vec![condition("prone", "2014")]).await;

    for (distance, grapple, expected) in [
        (Some(true), "another", "normal"),
        (Some(true), "targetOnly", "advantage"),
        (Some(false), "targetOnly", "disadvantage"),
        (None, "targetOnly", "normal"),
        (None, "another", "disadvantage"),
    ] {
        let mut fields = base.clone();
        fields["attackContext"]["withinFiveFeet"] = json!(distance);
        fields["attackContext"]["grappleSource"] = json!(grapple);
        let create = request(&f, &f.dm, fields).await;
        let saved = success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await;
        let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
        let own = success(f.api(a, Method::GET, &detail, None).await).await;
        assert_eq!(own["mode"], expected, "{distance:?}, {grapple}: {own}");
        assert_eq!(own["recipients"][0]["modifier"], 5.0);
        assert_eq!(
            own["recipients"][0]["bonusDice"],
            json!([{"count":1,"sides":4,"sign":"add"}])
        );
    }

    effects(
        &db,
        &f,
        a,
        vec![
            condition("grappled", "2014"),
            condition("invisible", "2024"),
        ],
    )
    .await;
    let mut last = String::new();
    for (edition, can_see, sees_attacker, expected) in [
        ("2014", Some(true), Some(true), "disadvantage"),
        ("2024", Some(true), Some(true), "normal"),
        ("2024", None, Some(true), "normal"),
        ("2024", Some(false), Some(true), "disadvantage"),
        ("2024", Some(false), Some(false), "normal"),
        ("2024", Some(true), Some(false), "advantage"),
    ] {
        effects(&db, &f, b, vec![condition("invisible", edition)]).await;
        let mut fields = base.clone();
        fields["attackContext"]["grappleSource"] = json!("another");
        fields["attackContext"]["attackerSeesTarget"] = json!(can_see);
        fields["attackContext"]["targetSeesAttacker"] = json!(sees_attacker);
        let create = request(&f, &f.dm, fields).await;
        let saved = success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await;
        last = format!("/rolls/{}", saved["id"].as_str().unwrap());
        let own = success(f.api(a, Method::GET, &last, None).await).await;
        assert_eq!(
            own["mode"], expected,
            "{edition}, {can_see:?}, {sees_attacker:?}: {own}"
        );
    }
    let invalid = request(&f, outsider, base.clone()).await;
    assert_eq!(
        f.api(outsider, Method::POST, "/rolls", Some(invalid))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut wrong_target = base.clone();
    wrong_target["attackContext"]["target"]["characterId"] = json!(Uuid::new_v4());
    let invalid = request(&f, &f.dm, wrong_target).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(invalid))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let notice = success(f.api(a, Method::GET, "/notices", None).await).await;
    assert!(!notice["items"].as_array().unwrap().is_empty());
    let closed = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions/{session_id}/end", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(closed.status(), StatusCode::NO_CONTENT);
    success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let historical = success(f.api(a, Method::GET, &last, None).await).await;
    assert_eq!(historical["recipients"][0]["status"], "expired");
    let notices = success(f.api(a, Method::GET, "/notices", None).await).await;
    assert_eq!(notices["items"], json!([]));
    let answer = request(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":24}),
    )
    .await;
    assert_eq!(
        f.api(
            a,
            Method::PUT,
            &format!("{last}/{}", a.character.unwrap()),
            Some(answer)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn conditional_weapon_grip_reconciles_exact_and_table_attested_mounts(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [attacker, defender, _] = &f.players;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/balanced-weapon.json"
    ))
    .unwrap();
    pack["entries"][0]["data"]["gripRequirement"] = json!({"hands":2,"whileMounted":1});
    let mut fixed = pack["entries"][0].clone();
    fixed["id"] = json!("weapon.balance.training-pole");
    fixed["data"]["gripRequirement"] = json!({"hands":2});
    let shield = json!({
        "id":"shield.balance.training-shield","kind":"shield","source":"balance","revision":1,
        "visibility":"public","translations":{"en":{"name":"Training shield","description":"Synthetic shield."}},
        "data":{"armorBonus":2},"relations":[]
    });
    let entries = pack["entries"].as_array_mut().unwrap();
    entries.extend([fixed, shield]);
    let release = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(pack),
        )
        .await,
    )
    .await;
    super::combat_scene_branches::select_lock(&f, json!([release["releaseId"]])).await;
    success(
        super::combat_scene_branches::campaign(
            &f,
            &f.dm,
            Method::POST,
            "/sessions",
            Some(json!({})),
        )
        .await,
    )
    .await;
    effects(&db, &f, attacker, vec![]).await;
    effects(&db, &f, defender, vec![]).await;
    let inventory = format!(
        "{}/characters/{}/inventory",
        f.base,
        attacker.character.unwrap()
    );
    let inventory_view =
        async || success(call(&f.app, &f.dm, Method::GET, &inventory, None).await).await;
    let change = async |operation: Value| {
        let view = inventory_view().await;
        success(
            call(
                &f.app,
                &f.dm,
                Method::POST,
                &inventory,
                Some(json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
           "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
           "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})),
            )
            .await,
        )
        .await
    };
    let grant = async |entry: &str| {
        change(json!({"kind":"assign","reward":{"kind":"grantItem",
        "distribution":"each","quantity":1,"item":{"reference":{"packId":"demo.balance",
            "packVersion":"1.0.0","entryId":entry,"revision":1}}}}))
        .await["itemId"]
            .clone()
    };
    let base = grant("weapon.balance.practice-blade").await;
    change(json!({"kind":"equip","itemId":base,"equipped":true})).await;
    let item = async |id: &Value| {
        inventory_view().await["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .unwrap()
            .clone()
    };
    let prepare_roll =
        async |selected: &Value, grip: Option<Value>, allocated: bool, armor: Option<u8>| {
            let equipment = item(selected).await;
            let mut context = json!({"target":{"kind":"character","characterId":defender.character},
                                 "attackMode":"melee","attackSource":"meleeWeapon"});
            let mut chosen = json!({"itemId":selected,"itemRevision":equipment["revision"]});
            if let Some(grip) = grip {
                chosen["grip"] = grip;
            }
            if allocated {
                chosen["held"] = json!(true);
                if let Some(armor) = armor {
                    chosen["armor"] = json!(armor);
                }
                context["weaponUse"] = chosen;
            } else {
                context["weaponGrip"] = chosen;
            }
            request(
                &f,
                &f.dm,
                json!({"kind":"attack","label":"Tiro fisico","mode":"normal","adjustment":0,
                                 "recipients":[attacker.character],"attackContext":context}),
            )
            .await
        };
    let roll_with_armor =
        async |selected: &Value, grip: Option<Value>, allocated: bool, armor: Option<u8>| {
            let data = prepare_roll(selected, grip, allocated, armor).await;
            f.api(&f.dm, Method::POST, "/rolls", Some(data)).await
        };
    let roll = async |selected: &Value, grip: Option<Value>, allocated: bool| {
        roll_with_armor(selected, grip, allocated, None).await
    };
    let hands = |hands| Some(json!({"hands":hands}));
    let fixed = grant("weapon.balance.training-pole").await;
    let shield = grant("shield.balance.training-shield").await;
    change(json!({"kind":"equip","itemId":base,"equipped":false})).await;
    for (first, second) in [(&shield, &fixed), (&fixed, &shield)] {
        change(json!({"kind":"equip","itemId":first,"equipped":true})).await;
        change(json!({"kind":"equip","itemId":second,"equipped":true})).await;
        assert_eq!(item(&shield).await["gear"]["equipped"], true);
        let gear = item(&fixed).await;
        assert_eq!(gear["gear"]["equipped"], true);
        assert_eq!(
            gear["gear"]["weapon"]["gripRequirement"],
            json!({"hands":2})
        );
        assert_eq!(
            roll(&fixed, hands(2), false).await.status(),
            StatusCode::CONFLICT
        );
        change(json!({"kind":"equip","itemId":shield,"equipped":false})).await;
        assert_eq!(
            roll(
                &fixed,
                Some(json!({"hands":1,"mountedAtTable":true})),
                false
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );
        success(roll(&fixed, hands(2), false).await).await;
        change(json!({"kind":"equip","itemId":fixed,"equipped":false})).await;
    }
    change(json!({"kind":"equip","itemId":base,"equipped":true})).await;
    assert_eq!(item(&base).await["gear"]["weapon"]["minimumHands"], 2);
    assert_eq!(
        roll(&base, hands(1), false).await.status(),
        StatusCode::CONFLICT
    );
    success(roll(&base, hands(2), false).await).await;
    let table =
        success(roll(&base, Some(json!({"hands":1,"mountedAtTable":true})), false).await).await;
    let table_path = format!("/rolls/{}", table["id"].as_str().unwrap());
    let table_view = success(f.api(&f.dm, Method::GET, &table_path, None).await).await;
    assert_eq!(
        table_view["attackContext"]["verifiedGrip"],
        json!({"hands":1,"mounted":true,"evidence":"table","otherHands":0,"otherHandsAtTable":false})
    );
    assert_eq!(
        roll(&base, hands(1), false).await.status(),
        StatusCode::CONFLICT
    );

    combat::apply(&f,&f.dm,"startEncounter",json!({"title":"Prova in sella","mode":"public",
        "characters":[attacker.character,defender.character],"creatures":[{"name":"Cavalcatura di prova",
        "kind":"ally","quantity":1,"maxHp":12,"armorClass":11}]})).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let participants = view["active"]["participants"].as_array().unwrap();
    let rider = &participants
        .iter()
        .find(|row| row["characterId"] == json!(attacker.character))
        .unwrap()["id"];
    let mount = &participants
        .iter()
        .find(|row| row["name"] == "Cavalcatura di prova")
        .unwrap()["id"];
    let mounting = json!({"riderId":rider,"mountId":mount});
    assert_eq!(
        roll(&base, hands(1), false).await.status(),
        StatusCode::CONFLICT
    );
    let player = combat::snapshot(&f, attacker).await;
    let forged = combat::command(&player, "attestMountedPosition", mounting.clone());
    assert_eq!(
        combat::send(&f, attacker, &forged).await.status(),
        StatusCode::FORBIDDEN
    );
    combat::apply(&f, &f.dm, "attestMountedPosition", mounting.clone()).await;
    assert_eq!(
        combat::snapshot(&f, &f.dm).await["active"]["mounted"],
        json!([mounting])
    );
    assert!(combat::snapshot(&f, attacker).await["active"]["mounted"].is_null());
    assert_eq!(item(&base).await["gear"]["weapon"]["minimumHands"], 1);
    success(roll(&base, hands(1), false).await).await;
    assert_eq!(
        roll(&base, Some(json!({"hands":1,"otherHandsAtTable":2})), false)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        roll(
            &base,
            Some(json!({"hands":1,"mountedAtTable":false})),
            false
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );

    change(json!({"kind":"equip","itemId":base,"equipped":false})).await;
    let inherited = grant("magic-item.balance.allocation-blade").await;
    change(json!({"kind":"equip","itemId":inherited,"equipped":true})).await;
    change(json!({"kind":"attune","itemId":inherited,"attuned":true,"overrideReason":"Prova sintetica"})).await;
    assert_eq!(item(&inherited).await["gear"]["weapon"]["minimumHands"], 1);
    assert_eq!(
        roll(&inherited, None, true).await.status(),
        StatusCode::CONFLICT
    );
    success(roll(&inherited, hands(1), true).await).await;
    combat::apply(
        &f,
        &f.dm,
        "attestMountedPosition",
        json!({"riderId":rider,"mountId":null}),
    )
    .await;
    assert_eq!(
        roll(&inherited, hands(1), true).await.status(),
        StatusCode::CONFLICT
    );
    combat::apply(
        &f,
        &f.dm,
        "attestMountedPosition",
        json!({"riderId":rider,"mountId":mount}),
    )
    .await;
    combat::apply(&f, &f.dm, "remove", json!({"participantId":mount})).await;
    assert_eq!(item(&inherited).await["gear"]["weapon"]["minimumHands"], 2);
    assert_eq!(
        roll(&inherited, hands(1), true).await.status(),
        StatusCode::CONFLICT
    );

    let before_turns = combat::snapshot(&f, &f.dm).await;
    for row in before_turns["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(rider) {
            20
        } else {
            10
        };
        combat::apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat::apply(&f, &f.dm, "startTurns", json!({})).await;
    success(roll_with_armor(&inherited, hands(2), true, Some(1)).await).await;
    change(json!({"kind":"equip","itemId":base,"equipped":true})).await;
    assert!(item(&base).await["gear"]["weapon"]["otherHandsUnverified"] == true);
    assert_eq!(
        roll(&base, Some(json!({"hands":2,"otherHandsAtTable":0})), false)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    change(json!({"kind":"holdAllocatedWeapon","itemId":inherited,"held":false})).await;
    assert_eq!(item(&inherited).await["gear"]["equipped"], true);
    assert_eq!(
        item(&base).await["gear"]["weapon"]["otherHandsUnverified"],
        false
    );
    // A fresh router has no runtime grip state. It reads the same durable allocation and inventory.
    let restarted = router(
        StatusService::new(ReleaseInfo {
            version: "test-restart".into(),
            revision: "synthetic".into(),
        }),
        db.clone(),
        f._web.path(),
    );
    let restored = success(call(&restarted, &f.dm, Method::GET, &inventory, None).await).await;
    let restored_item = |id: &Value| {
        restored["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .unwrap()
    };
    assert_eq!(restored_item(&inherited)["gear"]["equipped"], true);
    assert_eq!(
        restored_item(&base)["gear"]["weapon"]["otherHandsUnverified"],
        false
    );
    let two_hands = prepare_roll(&base, hands(2), false, None).await;
    success(
        call(
            &restarted,
            &f.dm,
            Method::POST,
            &format!("{}/narrative/rolls", f.base),
            Some(two_hands),
        )
        .await,
    )
    .await;
    change(json!({"kind":"equip","itemId":inherited,"equipped":false})).await;
    change(json!({"kind":"equip","itemId":inherited,"equipped":true})).await;
    assert_eq!(
        item(&base).await["gear"]["weapon"]["otherHandsUnverified"],
        true
    );
    assert_eq!(
        roll(&base, hands(2), false).await.status(),
        StatusCode::CONFLICT
    );
    success(roll(&base, Some(json!({"hands":2,"otherHandsAtTable":0})), false).await).await;
}
