use super::{
    combat::{apply, command, send, snapshot},
    *,
};

const PACK: &str = "official.phb-2014";
const VERSION: &str = "1.6.0-alpha.12.consolidated.1";
const CONDITION: &str = "condition.phb-2014.condition-grappled";

async fn classic_catalog(db: &PgPool, campaign: Uuid) -> Uuid {
    // Reuse the qualified test instance as a local stand-in for the three exact
    // printing records. Runtime archive qualification remains a separate proof.
    let release = catalog_fixture(db, campaign).await;
    let pack_key = Uuid::new_v4();
    let classic = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,$2)")
        .bind(pack_key)
        .bind(PACK)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
        VALUES($1,$2,$3,$4,'PHB 2014','{}',repeat('1',64))",
    )
    .bind(classic)
    .bind(pack_key)
    .bind(PACK)
    .bind(VERSION)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
        VALUES($1,'phb','PHB 2014','2014','phb')",
    )
    .bind(classic)
    .execute(db)
    .await
    .unwrap();
    for (id, kind, data) in [
        (
            "action.phb-2014.grapple",
            "action",
            json!({"economy":"action"}),
        ),
        (
            "action.phb-2014.escape-a-grapple",
            "action",
            json!({"economy":"action"}),
        ),
        (CONDITION, "condition", json!({})),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
            VALUES($1,$2,13,'fixture')",
        )
        .bind(pack_key)
        .bind(id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
            (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            VALUES($1,$2,$3,'phb',$4,13,'fixture','public',$5)",
        )
        .bind(classic)
        .bind(pack_key)
        .bind(id)
        .bind(kind)
        .bind(json!({"data":data}))
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'it',$2,'Descrizione sintetica','{}')")
            .bind(classic).bind(id).execute(db).await.unwrap();
    }
    sqlx::query(
        "UPDATE grimoria.campaign_catalog_packs SET release_id=$3,pack_id=$4
        WHERE campaign_id=$1 AND release_id=$2",
    )
    .bind(campaign)
    .bind(release)
    .bind(classic)
    .bind(PACK)
    .execute(db)
    .await
    .unwrap();
    classic
}

fn member<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()
}

fn link_ids(view: &Value) -> Vec<Value> {
    member(view, "Viandante 0")["grapples"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].clone())
        .collect()
}

async fn answer(f: &Fixture, player: &Member, roll: &Value, total: i32, status: StatusCode) {
    let path = format!(
        "/rolls/{}/{}",
        roll.as_str().unwrap(),
        player.character.unwrap()
    );
    let response = f
        .api(
            player,
            Method::PUT,
            &path,
            Some(json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedMembershipEpoch":f.program(player).await["membershipEpoch"],
                "expectedRevision":1,"action":"answer","total":total,
            })),
        )
        .await;
    assert_eq!(response.status(), status, "{}", body(response).await);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn classic_grapple_escape_correlates_opposed_physical_checks(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [target_owner, holder_owner, observer] = &f.players;
    let release = classic_catalog(&db, f.campaign).await;
    let src = |id| json!({"releaseId":release,"revision":13,"entryId":id});
    let source = src("action.phb-2014.escape-a-grapple");
    let grapple = src("action.phb-2014.grapple");
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    for player in [target_owner, holder_owner] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
            VALUES($1,$2,$3,'transcription',1,'{}',$4,'{}')")
            .bind(player.character).bind(f.campaign).bind(player.id)
            .bind(json!({"effects":[],"hitPoints":{"current":25,"maximum":25,"temporary":0}}))
            .execute(&db).await.unwrap();
    }
    apply(&f,&f.dm,"startEncounter",json!({"title":"Due prese","mode":"hidden",
        "characters":[target_owner.character,holder_owner.character],
        "creatures":[{"name":"Seconda presa","kind":"enemy","quantity":1,"group":"Controllo","maxHp":40,"armorClass":10}]})).await;
    let initial = snapshot(&f, &f.dm).await;
    for (name, total) in [
        ("Viandante 0", 20),
        ("Viandante 1", 15),
        ("Seconda presa", 10),
    ] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":member(&initial,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let dm = snapshot(&f, &f.dm).await;
    assert_eq!(dm["active"]["classicGrappleSources"][0]["escape"], source);
    let victim = member(&dm, "Viandante 0")["id"].clone();
    let holder = member(&dm, "Viandante 1")["id"].clone();
    let second = member(&dm, "Seconda presa")["id"].clone();
    let qualified = json!({"entryId":CONDITION,"packId":PACK,"packVersion":VERSION,"revision":13});
    let mut effects = Vec::new();
    for (name, reference) in [
        ("Afferrato generico", Value::Null),
        ("Afferrato A", qualified.clone()),
        ("Afferrato B", qualified),
    ] {
        apply(
            &f,
            &f.dm,
            "condition",
            json!({"participantId":victim,"operation":"apply","effect":{
                "name":name,"description":"","reference":reference,"condition":"grappled",
                "concentration":false,"modifiers":[],
            }}),
        )
        .await;
        let view = snapshot(&f, &f.dm).await;
        let effect = member(&view, "Viandante 0")["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["name"] == name
                    || row["reference"] == reference && !effects.contains(&row["id"])
            })
            .unwrap()["id"]
            .clone();
        effects.push(effect);
    }
    let bind = |holder: &Value, effect: &Value| {
        json!({"participantId":victim,"effectId":effect,
        "holderId":holder,"source":grapple,"escapeSource":source,"confirm":true})
    };
    let dm = snapshot(&f, &f.dm).await;
    let wrong = command(&dm, "bindClassicGrapple", bind(&holder, &effects[0]));
    assert_eq!(send(&f, &f.dm, &wrong).await.status(), StatusCode::CONFLICT);
    apply(&f, &f.dm, "bindClassicGrapple", bind(&holder, &effects[1])).await;
    apply(&f, &f.dm, "bindClassicGrapple", bind(&second, &effects[2])).await;
    assert_eq!(
        link_ids(&snapshot(&f, &f.dm).await),
        vec![effects[1].clone(), effects[2].clone()]
    );

    for (index, (check, physical, success)) in [
        ("athletics", 17, false),
        ("acrobatics", 18, false),
        ("acrobatics", 19, true),
    ]
    .into_iter()
    .enumerate()
    {
        let before = snapshot(&f, &f.dm).await;
        let open = command(
            &before,
            "beginClassicGrappleEscape",
            json!({"participantId":victim,
            "effectId":effects[1],"source":source,"check":check}),
        );
        let observer_view = snapshot(&f, observer).await;
        assert_eq!(observer_view["sessionId"], before["sessionId"]);
        let mut observing = open.clone();
        observing["expectedMembershipEpoch"] = observer_view["membershipEpoch"].clone();
        let denied = send(&f, observer, &observing).await;
        assert_eq!(
            denied.status(),
            StatusCode::FORBIDDEN,
            "{}",
            body(denied).await
        );
        observing["commandId"] = json!(Uuid::new_v4());
        observing["payload"]["effectId"] = json!(Uuid::new_v4());
        let unknown = send(&f, observer, &observing).await;
        assert_eq!(unknown.status(), StatusCode::FORBIDDEN);
        assert_eq!(snapshot(&f, &f.dm).await["active"], before["active"]);
        let opened = send(&f, &f.dm, &open).await;
        assert_eq!(opened.status(), StatusCode::OK, "{}", body(opened).await);
        assert_eq!(send(&f, &f.dm, &open).await.status(), StatusCode::OK);
        let waiting = snapshot(&f, &f.dm).await;
        let target_view = member(&waiting, "Viandante 0");
        assert!(
            target_view["economy"]["pools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|pool| pool["id"] == "action" && pool["available"] == false)
        );
        let attempt = &target_view["classicGrapple"]["attempt"];
        let target_roll = &attempt["target"]["rollId"];
        let holder_roll = &attempt["holder"]["rollId"];
        assert_ne!(target_roll, holder_roll);
        let request_path = format!("/rolls/{}", target_roll.as_str().unwrap());
        assert_eq!(
            f.api(observer, Method::GET, &request_path, None)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        assert!(
            !snapshot(&f, observer)
                .await
                .to_string()
                .contains(target_roll.as_str().unwrap())
        );
        answer(&f, target_owner, target_roll, physical, StatusCode::OK).await;
        answer(&f, holder_owner, holder_roll, 18, StatusCode::OK).await;
        let answered = snapshot(&f, &f.dm).await;
        let attempt = &member(&answered, "Viandante 0")["classicGrapple"]["attempt"];
        let resolve = |target: Value| {
            json!({"participantId":victim,"attemptId":attempt["id"],
            "target":target,"holder":{"kind":"requestedRoll","revision":attempt["holder"]["revision"]}})
        };
        let wrong = command(
            &answered,
            "resolveClassicGrappleEscape",
            resolve(json!({"kind":"physicalTotal","total":99})),
        );
        assert_eq!(send(&f, &f.dm, &wrong).await.status(), StatusCode::CONFLICT);
        let outcome = command(
            &answered,
            "resolveClassicGrappleEscape",
            resolve(json!({"kind":"requestedRoll","revision":attempt["target"]["revision"]})),
        );
        let resolved = send(&f, &f.dm, &outcome).await;
        assert_eq!(
            resolved.status(),
            StatusCode::OK,
            "{}",
            body(resolved).await
        );
        assert_eq!(send(&f, &f.dm, &outcome).await.status(), StatusCode::OK);
        let final_view = snapshot(&f, &f.dm).await;
        let expected = if success {
            vec![effects[2].clone()]
        } else {
            vec![effects[1].clone(), effects[2].clone()]
        };
        assert_eq!(link_ids(&final_view), expected);
        if index < 2 {
            for _ in 0..3 {
                apply(&f, &f.dm, "nextTurn", json!({})).await;
            }
        }
    }
}

fn profile_pack(namespace: &str, condition_kind: &str) -> Value {
    let source = namespace;
    let action = format!("action.{namespace}.hold");
    let condition = format!("condition.{namespace}.held");
    let entry = |id: &str, kind: &str, data: Value| {
        json!({
            "id":id,"kind":kind,"source":source,"visibility":"public","revision":1,
            "translations":{"en":{"name":id,"description":"Synthetic grapple rules."}},
            "data":data,"relations":[],
        })
    };
    json!({
        "manifest":{"schemaVersion":1,"id":format!("homebrew.{namespace}"),"name":namespace,"version":"1.0.0",
            "sources":[{"id":source,"name":source,"family":"demo","edition":"system"}],
            "languages":["en"],"dependencies":[]},
        "entries":[
            entry(&action,"action",json!({"economy":"action"})),
            entry(&condition,"condition",json!({"effectLifecycle":{"version":1,"condition":{
                "kind":condition_kind,"edition":"2014",
            }}})),
            entry(&format!("action.{namespace}.escape"),"action",json!({"economy":"action","grappleEscape":{
                "version":1,"kind":"opposedSkillCheck","grappleAction":{"target":action},
                "condition":{"target":condition},
            }})),
        ],
    })
}

async fn install_profile(
    f: &Fixture,
    namespace: &str,
    condition: &str,
    expected: StatusCode,
) -> Value {
    let response = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(profile_pack(namespace, condition)),
    )
    .await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, expected, "{result}");
    result
}

async fn publish_profile(f: &Fixture, namespace: &str) -> Value {
    let pack = profile_pack(namespace, "grappled");
    let mut drafts = Vec::new();
    for entry in pack["entries"].as_array().unwrap() {
        let response = call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/catalog/drafts", f.base),
            Some(json!({"entry":entry})),
        )
        .await;
        let status = response.status();
        let data = body(response).await;
        assert_eq!(status, StatusCode::CREATED, "{data}");
        drafts.push(json!({"id":data["id"],"version":data["version"]}));
    }
    let response = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/catalog/publish", f.base),
        Some(json!({"drafts":drafts,"scope":"campaign","manifest":pack["manifest"]})),
    )
    .await;
    let status = response.status();
    let data = body(response).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    data["releaseId"].clone()
}

async fn select_profiles(f: &Fixture, releases: &[Value], old: &[Value]) {
    let response = call(
        &f.app,
        &f.dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","releaseIds":releases,"expectedReleaseIds":old})),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
}

async fn declare_profile_effect(f: &Fixture, target: &Value, namespace: &str) -> Value {
    let reference = json!({"entryId":format!("condition.{namespace}.held"),"packId":format!("homebrew.{namespace}"),
        "packVersion":"1.0.0","revision":1});
    apply(f,&f.dm,"condition",json!({"participantId":target,"operation":"apply","effect":{
        "name":"Presa","description":"","reference":reference,"concentration":false,"modifiers":[],
    }})).await;
    let view = snapshot(f, &f.dm).await;
    member(&view, "Bersaglio")["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|effect| effect["reference"] == reference)
        .unwrap()["id"]
        .clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn imported_grapple_profiles_keep_exact_campaign_providers_and_conditions(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let invalid = install_profile(
        &f,
        "grapple-invalid",
        "restrained",
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert!(
        invalid["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["code"] == "invalid_grapple_escape_reference")
    );
    let first = publish_profile(&f, "grapple-cords").await;
    let second = publish_profile(&f, "grapple-knots").await;
    select_profiles(&f, std::slice::from_ref(&first), &[]).await;
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    let creature =
        |name| json!({"name":name,"kind":"enemy","quantity":1,"maxHp":40,"armorClass":10});
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Due pack di presa","mode":"hidden",
        "creatures":[creature("Bersaglio"),creature("Afferratore A"),creature("Afferratore B")]}),
    )
    .await;
    let initial = snapshot(&f, &f.dm).await;
    for (name, total) in [
        ("Bersaglio", 30),
        ("Afferratore A", 20),
        ("Afferratore B", 10),
    ] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":member(&initial,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let dm = snapshot(&f, &f.dm).await;
    let target = member(&dm, "Bersaglio")["id"].clone();
    let first_holder = member(&dm, "Afferratore A")["id"].clone();
    let second_holder = member(&dm, "Afferratore B")["id"].clone();
    let sources = |name, release: &Value| {
        let source = |kind| json!({"entryId":format!("action.{name}.{kind}"),"revision":1,"releaseId":release});
        (source("hold"), source("escape"))
    };
    let (a_grapple, a_escape) = sources("grapple-cords", &first);
    let (b_grapple, b_escape) = sources("grapple-knots", &second);
    assert_eq!(
        dm["active"]["classicGrappleSources"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let first_effect = declare_profile_effect(&f, &target, "grapple-cords").await;
    let bind = |holder: &Value, effect: &Value, source: &Value, escape: &Value| {
        json!({
            "participantId":target,"holderId":holder,"effectId":effect,
            "source":source,"escapeSource":escape,"confirm":true,
        })
    };
    let outside = command(
        &snapshot(&f, &f.dm).await,
        "bindClassicGrapple",
        bind(&first_holder, &first_effect, &b_grapple, &b_escape),
    );
    assert_eq!(
        send(&f, &f.dm, &outside).await.status(),
        StatusCode::NOT_FOUND
    );
    apply(
        &f,
        &f.dm,
        "bindClassicGrapple",
        bind(&first_holder, &first_effect, &a_grapple, &a_escape),
    )
    .await;
    select_profiles(&f, &[first.clone(), second], &[first]).await;
    let combined = snapshot(&f, &f.dm).await;
    assert_eq!(
        combined["active"]["classicGrappleSources"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let second_effect = declare_profile_effect(&f, &target, "grapple-knots").await;
    let mismatch = command(
        &snapshot(&f, &f.dm).await,
        "bindClassicGrapple",
        bind(&second_holder, &second_effect, &a_grapple, &a_escape),
    );
    assert_eq!(
        send(&f, &f.dm, &mismatch).await.status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        &f.dm,
        "bindClassicGrapple",
        bind(&second_holder, &second_effect, &b_grapple, &b_escape),
    )
    .await;
    let begin = |effect: &Value, source: &Value| {
        json!({"participantId":target,
        "effectId":effect,"source":source,"check":"acrobatics"})
    };
    for (effect, escape, total) in [
        (&first_effect, &a_escape, 18),
        (&second_effect, &b_escape, 19),
    ] {
        apply(
            &f,
            &f.dm,
            "beginClassicGrappleEscape",
            begin(effect, escape),
        )
        .await;
        let view = snapshot(&f, &f.dm).await;
        let attempt = &member(&view, "Bersaglio")["classicGrapple"]["attempt"];
        assert_eq!(attempt["effectId"], *effect);
        apply(
            &f,
            &f.dm,
            "resolveClassicGrappleEscape",
            json!({"participantId":target,
            "attemptId":attempt["id"],"target":{"kind":"physicalTotal","total":total},
            "holder":{"kind":"physicalTotal","total":18}}),
        )
        .await;
        let after = snapshot(&f, &f.dm).await;
        let links = member(&after, "Bersaglio")["grapples"].as_array().unwrap();
        assert!(links.iter().any(|link| link["id"] == first_effect));
        assert_eq!(
            links.iter().any(|link| link["id"] == second_effect),
            total == 18
        );
        if total == 18 {
            for _ in 0..3 {
                apply(&f, &f.dm, "nextTurn", json!({})).await;
            }
        }
    }
}
