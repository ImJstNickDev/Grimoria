use super::{qualified::{Catalog, reference}, *};

async fn call(
    table: &Table,
    actor: &Actor,
    method: Method,
    path: &str,
    body: Option<&Value>,
    expected: u16,
) -> Value {
    let (status, reply) = table.request(actor, method, path, body).await;
    assert_eq!(status, expected, "{path}: {reply}");
    reply
}

async fn combat(table: &Table, kind: &str, payload: Value) -> Value {
    let view = call(table, &table.dm, Method::GET, "/combat", None, 200).await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"kind":kind,"payload":payload,
        "encounterId":view["active"]["id"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
    call(table, &table.dm, Method::POST, "/combat/commands", Some(&input), 200).await
}

fn attempt(context: &Value, rule: &Value, phase: &str, origin: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":context["membershipEpoch"],
        "expectedSessionId":context["sessionId"],"expectedSheetRevision":context["sheetRevision"],
        "expectedEncounter":context["encounter"],"action":rule,"phase":phase,"origin":origin,
        "observedCasting":phase=="duringCasting","observedEffect":phase=="afterEffect","tableCostAvailable":false})
}

async fn finish(
    table: &Table, observer: Uuid, route: &str, ctx: &Value, request: &Value, total: i32,
) -> Value {
    let id = request["rollId"].as_str().unwrap();
    let path = format!("/narrative/rolls/{id}");
    let enrolled = call(table, &table.other, Method::GET, &format!("/characters/{observer}/runtime"), None, 200).await;
    let player = call(table, &table.other, Method::GET, &path, None, 200).await;
    assert!(player.get("dc").is_none());
    assert!(player.get("spellRecognition").is_none());
    let revision = &player["recipients"][0]["revision"];
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":enrolled["membershipEpoch"],
        "expectedRevision":revision,"action":"answer","total":total});
    call(table, &table.other, Method::PUT, &format!("{path}/{observer}"), Some(&input), 200).await;
    let answered = call(table, &table.dm, Method::GET, &path, None, 200).await;
    let revision = &answered["recipients"][0]["revision"];
    assert_eq!(answered["spellRecognition"]["canResolve"], true);
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":ctx["membershipEpoch"],
        "expectedSessionId":ctx["sessionId"],"expectedRevision":revision});
    let decision = format!("{route}/{id}");
    call(table, &table.other, Method::POST, &decision, Some(&input), 403).await;
    let answered = call(table, &table.other, Method::GET, &path, None, 200).await;
    assert!(answered.get("spellRecognition").is_none());
    let decision_receipt = call(table, &table.dm, Method::POST, &decision, Some(&input), 200).await;
    assert_eq!(decision_receipt, call(table, &table.dm, Method::POST, &decision, Some(&input), 200).await);
    assert_eq!(decision_receipt["success"], total >= request["dc"].as_i64().unwrap() as i32);
    call(table, &table.other, Method::GET, &path, None, 200).await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn spell_recognition_pays_observer_and_reveals_only_confirmed_visible_source(db: PgPool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let original = table.character(&db, &table.player, 21).await;
    let observer = table.character(&db, &table.other, 12).await;
    let class = "class.phb-2024.fixture-recognizer";
    let spell = "spell.phb-2024.fixture-signal";
    let action = "action.phb-2024.fixture-recognition";
    let class_ref = reference(class, 1);
    let spell_ref = reference(spell, 1);
    let rule = reference(action, 1);
    catalog.entry(&db,class,"class",1,json!({"spellcasting":{"ability":"wis",
        "castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"instantaneous"}}),true).await;
    let profile = json!({"spellRecognition":{"version":1,"ability":"int","skill":"arcana","baseDc":15,
        "advantage":"sameCastingClass"}});
    assert!(grimoria_compendium::domain_schema::validate_data("action", &profile, "/data").is_empty());
    catalog.entry(&db, action, "action", 1, profile, true).await;
    let pool = Uuid::new_v4();
    for id in [class, spell] {
        catalog.pin(&db, &table, original, id, 1).await;
    }
    catalog.pin(&db, &table, observer, class, 1).await;
    sqlx::query("UPDATE grimoria.character_sheets SET build=$3,evaluation=$4,
          state=state||CASE WHEN character_id=$1 THEN $5::jsonb ELSE '{}'::jsonb END WHERE character_id IN ($1,$2)")
        .bind(original).bind(observer).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":pool,"kind":"spellSlot","slotLevel":3,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();

    combat(&table, "startEncounter", json!({"title":"Incontro sintetico","mode":"hidden","characters":[original,observer]})).await;
    let view = call(&table, &table.dm, Method::GET, "/combat", None, 200).await;
    for (character, total) in [(original, 20), (observer, 8)] {
        let participant = view["active"]["participants"].as_array().unwrap().iter()
            .find(|row| row["characterId"] == json!(character)).unwrap();
        combat(&table, "initiative", json!({"rowId":participant["rowId"],"total":total})).await;
    }
    combat(&table, "startTurns", json!({})).await;
    let origin = format!("/characters/{original}/magic");
    let route = format!("/characters/{observer}/magic/spell-recognition");
    let opts = call(&table, &table.player, Method::POST, &format!("{origin}/options"), Some(&json!({"spell":spell_ref})), 200).await;
    let command = |revision: &Value, operation: Value| json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":revision,"expectedSessionId":table.session,"expectedMembershipEpoch":opts["membershipEpoch"],"operation":operation});
    let draft = call(&table, &table.player, Method::POST, &format!("{origin}/commands"), Some(&command(&opts["revision"],
        json!({"kind":"prepare","expectedTurn":opts["expectedTurn"],"expectedConcentrationId":null,
            "selection":{"spell":spell_ref,"source":class_ref,"mode":"slot","level":3,"resourceId":pool,
                "attestations":{"voice":true},"turnPool":"action"}}))), 200).await;
    let announced = call(&table, &table.player, Method::POST, &format!("{origin}/commands"), Some(&command(&draft["revision"],
        json!({"kind":"announce","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]}))), 200).await;
    let tracked = json!({"kind":"tracked","castId":announced["intentId"],"revision":announced["intentRevision"]});
    let ctx = call(&table, &table.dm, Method::GET, &route, None, 200).await;
    let reaction = attempt(&ctx, &rule, "duringCasting", tracked);
    call(&table, &table.other, Method::POST, &route, Some(&reaction), 403).await;
    let mut invalid = reaction.clone();
    invalid["observedCasting"] = json!(false);
    call(&table, &table.dm, Method::POST, &route, Some(&invalid), 400).await;
    let opened = call(&table, &table.dm, Method::POST, &route, Some(&reaction), 200).await;
    assert_eq!(opened["dc"], 18);
    assert_eq!(opened["sameCastingClass"], true);
    assert_eq!(opened, call(&table, &table.dm, Method::POST, &route, Some(&reaction), 200).await);
    let mut second = reaction.clone();
    second["commandId"] = json!(Uuid::new_v4());
    second["expectedEncounter"] = call(&table, &table.dm, Method::GET, &route, None, 200).await["encounter"].clone();
    call(&table, &table.dm, Method::POST, &route, Some(&second), 409).await;
    let roll_path = format!("/narrative/rolls/{}", opened["rollId"].as_str().unwrap());
    let private = call(&table, &table.other, Method::GET, &roll_path, None, 200).await;
    assert_eq!(private["mode"], "advantage");
    for forbidden in [spell, class, "effectiveLevel", "castingClass", "castId", "\"dc\""] {
        assert!(!private.to_string().contains(forbidden), "unwanted field {forbidden}: {private}");
    }
    call(&table, &table.player, Method::GET, &roll_path, None, 404).await;
    let completed = call(&table, &table.player, Method::POST, &format!("{origin}/commands"), Some(&command(&announced["revision"],
        json!({"kind":"confirm","intentId":announced["intentId"],"intentRevision":announced["intentRevision"]}))), 200).await;
    assert_eq!(completed["status"], "confirmed");
    let identified = finish(&table, observer, &route, &ctx, &opened, 18).await;
    assert_eq!(identified["spellRecognition"]["spell"], spell_ref);
    for forbidden in [class, "effectiveLevel", "castingClass", "castId", "\"dc\""] {
        assert!(!identified.to_string().contains(forbidden));
    }
    let history = call(&table, &table.other, Method::GET, "/history", None, 200).await;
    assert!(!history.to_string().contains("magic.spell_recognition"));
    assert!(!call(&table, &table.player, Method::GET, "/history", None, 200).await.to_string().contains("magic.spell_recognition"));
    let outsider_events: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.outbox_events
        WHERE campaign_id=$1 AND kind='narrative.rolls' AND (recipient_id IS NULL OR recipient_id=$2))")
        .bind(table.campaign).bind(table.player.id).fetch_one(&db).await.unwrap();
    assert!(!outsider_events);

    let manual = json!({"kind":"table","spell":spell_ref,"level":2,"castingClass":null,"otherCaster":true,"perceivedComponent":null});
    let ctx = call(&table, &table.dm, Method::GET, &route, None, 200).await;
    let effect = attempt(&ctx, &rule, "afterEffect", manual.clone());
    call(&table, &table.dm, Method::POST, &route, Some(&effect), 409).await;
    combat(&table, "nextTurn", json!({})).await;
    let ctx = call(&table, &table.dm, Method::GET, &route, None, 200).await;
    let hidden_casting = attempt(&ctx, &rule, "duringCasting", manual.clone());
    call(&table, &table.dm, Method::POST, &route, Some(&hidden_casting), 400).await;
    let effect = attempt(&ctx, &rule, "afterEffect", manual);
    let opened = call(&table, &table.dm, Method::POST, &route, Some(&effect), 200).await;
    assert_eq!(opened["dc"], 17);
    assert_eq!(opened["sameCastingClass"], false);
    let missed = finish(&table, observer, &route, &ctx, &opened, 16).await;
    assert!(missed.get("spellRecognition").is_none());
    let mut second = effect;
    second["commandId"] = json!(Uuid::new_v4());
    second["expectedEncounter"] = call(&table, &table.dm, Method::GET, &route, None, 200).await["encounter"].clone();
    call(&table, &table.dm, Method::POST, &route, Some(&second), 409).await;

    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2")
        .bind(catalog.release).bind(spell).execute(&db).await.unwrap();
    let hidden = call(&table, &table.other, Method::GET, &roll_path, None, 200).await;
    assert!(hidden.get("spellRecognition").is_none());
    sqlx::query("UPDATE grimoria.memberships SET revoked_at=now() WHERE campaign_id=$1 AND account_id=$2")
        .bind(table.campaign).bind(table.other.id).execute(&db).await.unwrap();
    assert!(!table.request(&table.other, Method::GET, &roll_path, None).await.0.is_success());
}

async fn install_pack(table: &Table, pack: Value) -> Uuid {
    let response = table.app.clone().oneshot(Request::builder()
        .method(Method::POST).uri("/api/v1/admin/catalog/install")
        .header(header::COOKIE, &table.dm.cookie).header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(pack.to_string())).unwrap()).await.unwrap();
    let status = response.status();
    let installed: Value = serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(status, 200, "{installed}");
    serde_json::from_value(installed["releaseId"].clone()).unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn spell_recognition_uses_versioned_class_equivalences_and_combines_roll_modes(db: PgPool) {
    let table = Table::new(&db).await;
    let observer = table.character(&db, &table.other, 18).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.id).execute(&db).await.unwrap();
    let entry = |id, source, kind, name, data, relations| json!({"id":id,"kind":kind,"source":source,
        "revision":1,"visibility":"public","translations":{"en":{"name":name,"description":"Synthetic qualification source."}},
        "data":data,"relations":relations});
    let reference = |pack, id| json!({"entryId":id,"packId":pack,"packVersion":"1.0.0","revision":1});
    let base_pack = "demo.recognition-base";
    let other_pack = "demo.recognition-variants";
    let base = "class.recognition-base.reader";
    let equivalent = "class.recognition-variants.reader-revised";
    let unrelated = "class.recognition-variants.reader";
    let spell = "spell.recognition-base.signal";
    let rule = "action.recognition-base.recognition";
    let manifest = |id, source, edition, dependencies| json!({"schemaVersion":1,"id":id,"name":"Qualification fixture",
        "version":"1.0.0","sources":[{"id":source,"name":"Synthetic sources","edition":edition,"family":"homebrew"}],
        "languages":["en"],"dependencies":dependencies});
    let base_release = install_pack(&table, json!({
        "manifest":manifest(base_pack,"recognition-base","2014",json!([])),
        "entries":[
            entry(base,"recognition-base","class","Reader",json!({"levels":[{"level":1}]}),json!([])),
            entry(spell,"recognition-base","spell","Signal",json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
                "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"instantaneous"},
                "concentration":false}),json!([])),
            entry(rule,"recognition-base","action","Recognition",json!({"spellRecognition":{"version":1,"ability":"int",
                "skill":"arcana","baseDc":15,"advantage":"sameCastingClass"}}),json!([])),
        ]})).await;
    let variants = install_pack(&table, json!({
        "manifest":manifest(other_pack,"recognition-variants","2024",json!([{"id":base_pack,"version":"1.0.0"}])),
        "entries":[
            entry(equivalent,"recognition-variants","class","Reader",json!({"levels":[{"level":1}]}),
                json!([{"kind":"equivalentTo","target":base}])),
            entry(unrelated,"recognition-variants","class","Reader",json!({"levels":[{"level":1}]}),json!([])),
        ]})).await;
    table.activate_releases(&[base_release, variants]).await;
    let route = format!("/characters/{observer}/magic/spell-recognition");
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,state=state||$3 WHERE character_id=$1")
        .bind(observer).bind(json!({"classes":[reference(base_pack,base)]}))
        .bind(json!({"abilityScores":{"strength":10,"dexterity":10,"constitution":10,"intelligence":12,"wisdom":10,"charisma":10},
            "effects":[{"id":Uuid::new_v4(),"operational":true,"condition":"poisoned"}]}))
        .execute(&db).await.unwrap();
    let ctx = call(&table, &table.dm, Method::GET, &route, None, 200).await;
    for (class, disadvantage, same_class, mode) in [
        (unrelated,true,false,"disadvantage"), (equivalent,true,true,"normal"), (equivalent,false,true,"advantage"),
    ] {
        if !disadvantage {
            sqlx::query("UPDATE grimoria.character_sheets SET state=state-'effects' WHERE character_id=$1")
                .bind(observer).execute(&db).await.unwrap();
        }
        let origin = json!({"kind":"table","spell":reference(base_pack,spell),"level":2,
            "castingClass":reference(other_pack,class),"otherCaster":true,"perceivedComponent":null});
        let mut input = attempt(&ctx, &reference(base_pack,rule), "afterEffect", origin);
        input["tableCostAvailable"] = json!(true);
        let opened = call(&table, &table.dm, Method::POST, &route, Some(&input), 200).await;
        assert_eq!(opened["sameCastingClass"], same_class);
        let roll = format!("/narrative/rolls/{}", opened["rollId"].as_str().unwrap());
        let visible = call(&table, &table.other, Method::GET, &roll, None, 200).await;
        assert_eq!(visible["mode"], mode, "{visible}");
        assert!(visible.get("spellRecognition").is_none());
        assert!(visible.get("dc").is_none());
        for secret in [base, equivalent, unrelated, spell] {
            assert!(!visible.to_string().contains(secret));
        }
    }
}
