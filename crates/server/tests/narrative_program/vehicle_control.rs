use super::combat_bound_calls::checked;
use super::combat_scene_branches::{campaign, select_lock};
use super::*;

const LAND: &str = "proficiency.crossings.driving";
const WATER: &str = "proficiency.crossings.piloting";
const SKILL: &str = "skill.crossings.perception";
const RULE: &str = "rule.crossings.difficult-control";
const GUIDE: &str = "background.crossings.guide";
const SECOND: &str = "background.crossings.traveller";

fn entry(id: &str, kind: &str, visibility: &str, data: Value) -> Value {
    json!({"id":id,"kind":kind,"source":"crossings","revision":1,"visibility":visibility,
        "translations":{"en":{"name":id,"description":"Synthetic test entry."}},"data":data,"relations":[]})
}

fn reference(entry: &str) -> Value {
    json!({"entryId":entry,"packId":"demo.crossings","packVersion":"1.0.0","revision":1})
}

async fn request(
    f: &Fixture,
    dm: &Member,
    member: &Member,
    kind: &str,
    stat: &str,
    context: Value,
) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":f.program(dm).await["membershipEpoch"],
        "expectedSessionId":combat::snapshot(f, dm).await["sessionId"],
        "recipients":[member.character],"kind":kind,"stat":stat,
        "label":"Controllare il veicolo","mode":"normal","vehicleControl":context})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn difficult_vehicle_control_uses_exact_training_without_double_bonus_or_disclosure(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let manifest = json!({"schemaVersion":1,"id":"demo.crossings","version":"1.0.0","name":"Crossing Lessons",
        "languages":["en"],
        "sources":[{"id":"crossings","name":"Synthetic Crossing Lessons","edition":"2014","family":"test"}],
        "dependencies":[]});
    let profile = |land, water| json!({"vehicleControl":{"version":1,"land":{"target":land},"water":{"target":water}}});
    let mut entries = vec![
        entry(RULE, "rule", "dm", profile(LAND, WATER)),
        entry(LAND, "proficiency", "public", json!({"category":"vehicle"})),
        entry(
            WATER,
            "proficiency",
            "public",
            json!({"category":"vehicle"}),
        ),
        entry(SKILL, "skill", "public", json!({"ability":"wis"})),
        entry(GUIDE, "background", "public", json!({})),
        entry(SECOND, "background", "public", json!({})),
    ];
    let wrong = vec![
        entry(RULE, "rule", "dm", profile(LAND, LAND)),
        entries[1].clone(),
    ];
    let invalid = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(json!({"manifest":manifest,"entries":wrong})),
    )
    .await;
    assert!(!invalid.status().is_success());
    let wrong_category = "proficiency.crossings.other-training";
    let wrong_rule = "rule.crossings.wrong-category";
    entries.push(entry(
        wrong_category,
        "proficiency",
        "public",
        json!({"category":"armor"}),
    ));
    entries.push(entry(
        wrong_rule,
        "rule",
        "dm",
        profile(wrong_category, WATER),
    ));
    let installed = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(json!({"manifest":manifest,"entries":entries})),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let release = &installed["releaseId"];
    select_lock(&f, json!([release])).await;
    let options = checked(
        f.api(&f.dm, Method::GET, "/rolls/vehicle-options", None)
            .await,
        StatusCode::OK,
    )
    .await;
    let sources = options["sources"].as_array().unwrap();
    let source = sources
        .iter()
        .find(|option| option["source"]["entryId"] == RULE)
        .unwrap();
    assert_eq!(
        source["source"],
        json!({"releaseId":release,"entryId":RULE,"revision":1})
    );
    assert_eq!(source["name"], RULE);
    assert_eq!(source["terrains"], json!(["land", "water"]));
    assert!(sources.iter().any(|option| {
        option["source"]["entryId"] == wrong_rule && option["terrains"] == json!(["water"])
    }));
    checked(
        f.api(&f.players[0], Method::GET, "/rolls/vehicle-options", None)
            .await,
        StatusCode::FORBIDDEN,
    )
    .await;

    for (index, member) in f.players.iter().enumerate() {
        let character = member.character.unwrap();
        let learned = |entry, sources| json!({"key":entry,"entry":reference(entry),"sources":sources,"expertiseSources":[]});
        let training = match index {
            0 => vec![
                learned(LAND, vec![reference(GUIDE), reference(SECOND)]),
                learned(SKILL, vec![reference(GUIDE)]),
            ],
            1 => vec![learned(WATER, vec![reference(GUIDE)])],
            _ => Vec::new(),
        };
        let state = json!({"level":3,
            "abilityScores":{"strength":10,"dexterity":16,"constitution":10,"intelligence":10,"wisdom":14,"charisma":10}});
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
            VALUES($1,$2,$3,'guided','{}',$4,$5)")
            .bind(character).bind(f.campaign).bind(member.id).bind(state)
            .bind(json!({"originRules":"2014","stats":{"proficiencies":training}})).execute(&db).await.unwrap();
        for id in [LAND, WATER, SKILL, GUIDE, SECOND] {
            sqlx::query(
                "INSERT INTO grimoria.catalog_references
                (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                VALUES($1,$2,$3,$4,'vehicle-control-test',$5,$6,1)",
            )
            .bind(Uuid::new_v4())
            .bind(f.campaign)
            .bind(member.id)
            .bind(character)
            .bind(Uuid::parse_str(release.as_str().unwrap()).unwrap())
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        }
    }
    let context = |rule: &str, terrain: &str, revision: u32, confirm: bool| {
        json!({"source":{"releaseId":release,"entryId":rule,"revision":revision},
            "terrain":terrain,"confirmDifficult":confirm})
    };
    for (index, terrain, kind, stat, modifier) in [
        (0, "land", "ability", "dex", 5.0),
        (0, "water", "ability", "dex", 3.0),
        (1, "water", "ability", "dex", 5.0),
        (2, "land", "ability", "dex", 3.0),
        (0, "land", "skill", "perception", 4.0),
    ] {
        let player = &f.players[index];
        let mut input = request(
            &f,
            &f.dm,
            player,
            kind,
            stat,
            json!({"source": source["source"], "terrain": terrain, "confirmDifficult": true}),
        )
        .await;
        input["expectedSessionId"] = options["sessionId"].clone();
        let created = checked(
            f.api(&f.dm, Method::POST, "/rolls", Some(input.clone()))
                .await,
            StatusCode::OK,
        )
        .await;
        let retry = checked(
            f.api(&f.dm, Method::POST, "/rolls", Some(input)).await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(retry, created);
        let id = created["id"].as_str().unwrap();
        let view = checked(
            f.api(player, Method::GET, &format!("/rolls/{id}"), None)
                .await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(view["recipients"][0]["modifier"], modifier, "{view}");
        assert_eq!(view["mode"], "normal", "{view}");
        assert!(view["recipients"][0].get("mode").is_none(), "{view}");
        assert!(!view.to_string().contains(RULE));
        assert!(!view.to_string().contains(LAND));
        assert!(!view.to_string().contains(WATER));
        if index == 0 && kind == "ability" && terrain == "land" {
            let path = format!("/rolls/{id}/{}", player.character.unwrap());
            let answer = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedMembershipEpoch":f.program(player).await["membershipEpoch"],
                "expectedRevision":view["recipients"][0]["revision"],"action":"answer","total":16});
            checked(
                f.api(player, Method::PUT, &path, Some(answer)).await,
                StatusCode::OK,
            )
            .await;
            let settled = checked(
                f.api(player, Method::GET, &format!("/rolls/{id}"), None)
                    .await,
                StatusCode::OK,
            )
            .await;
            assert_eq!(settled["recipients"][0]["total"], 16);
        }
    }
    let player = &f.players[0];
    for (context, status) in [
        (context(RULE, "land", 1, false), StatusCode::BAD_REQUEST),
        (context(RULE, "land", 2, true), StatusCode::NOT_FOUND),
        (context(wrong_rule, "land", 1, true), StatusCode::NOT_FOUND),
    ] {
        let input = request(&f, &f.dm, player, "ability", "dex", context).await;
        checked(
            f.api(&f.dm, Method::POST, "/rolls", Some(input)).await,
            status,
        )
        .await;
    }
    let mut stale_session = request(
        &f,
        &f.dm,
        player,
        "ability",
        "dex",
        context(RULE, "land", 1, true),
    )
    .await;
    stale_session["expectedSessionId"] = json!(Uuid::new_v4());
    checked(
        f.api(&f.dm, Method::POST, "/rolls", Some(stale_session))
            .await,
        StatusCode::CONFLICT,
    )
    .await;
    let forged = request(
        &f,
        player,
        player,
        "ability",
        "dex",
        context(RULE, "land", 1, true),
    )
    .await;
    checked(
        f.api(player, Method::POST, "/rolls", Some(forged)).await,
        StatusCode::FORBIDDEN,
    )
    .await;
    let dm_history = checked(
        campaign(&f, &f.dm, Method::GET, "/history", None).await,
        StatusCode::OK,
    )
    .await;
    let player_history = checked(
        campaign(&f, player, Method::GET, "/history", None).await,
        StatusCode::OK,
    )
    .await;
    assert!(dm_history.to_string().contains(RULE));
    assert!(!player_history.to_string().contains(RULE));
}
