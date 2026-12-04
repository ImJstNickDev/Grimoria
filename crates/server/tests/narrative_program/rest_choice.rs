use super::*;

const PACK: &str = "demo.rest-pilot";
const FEATURE: &str = "feature.rest-pilot.form";
const SOURCE: &str = "trait.rest-pilot.attunement";
const FIRST: &str = "option.rest-pilot.north";
const SECOND: &str = "option.rest-pilot.south";
const TOOL: &str = "equipment.rest-pilot.tool";
const HIDDEN: &str = "equipment.rest-pilot.sealed";

fn reference(entry_id: &str) -> Value {
    json!({"entryId":entry_id,"packId":PACK,"packVersion":"1.0.0","revision":1})
}

async fn request(
    f: &Fixture,
    actor: &Member,
    method: Method,
    path: &str,
    data: Option<Value>,
    expected: StatusCode,
) -> Value {
    let response = call(&f.app, actor, method, path, data).await;
    let status = response.status();
    let value = body(response).await;
    assert_eq!(status, expected, "{value}");
    value
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn rest_choice_resolves_only_visible_exact_catalog_targets(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let player = &f.players[0];
    let character = player.character.unwrap();
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();

    let record = |id, kind, visibility, data: Value| {
        json!({
            "id":id,"kind":kind,"source":"rest-pilot","visibility":visibility,"revision":1,
            "translations":{"en":{"name":id,"description":"Synthetic directional choice."}},
            "data":data,"relations":[]
        })
    };
    let pack = json!({
        "manifest": {
            "schemaVersion":1,"id":PACK,"name":"Rest pilot","version":"1.0.0",
            "sources":[{"id":"rest-pilot","name":"Rest pilot","family":"demo","edition":"system"}],
            "languages":["en"],"dependencies":[]
        },
        "entries":[
            record(FEATURE,"feature","public",json!({})),
            record(FIRST,"option","public",json!({})),
            record(SECOND,"option","public",json!({})),
            record(TOOL,"equipment","public",json!({})),
            record(HIDDEN,"equipment","dm",json!({})),
            record(SOURCE,"trait","public",json!({
                "restChoice":{
                    "version":1,"trigger":"tranceCompleted","feature":{"target":FEATURE},
                    "initialChoice":"direction","minimumLevel":3,
                    "options":[{"id":"north","entry":{"target":FIRST}},{"id":"south","entry":{"target":SECOND}}],
                    "temporaryProficiencies":{"count":1,"candidates":[{"target":TOOL},{"target":HIDDEN}]}
                }
            }))
        ]
    });
    let installed = request(
        &f,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
        StatusCode::OK,
    )
    .await;
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    request(
        &f,
        dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]})),
        StatusCode::OK,
    )
    .await;

    let grants = [SOURCE, FEATURE].map(|id| {
        json!({
            "level":1,"source":reference(SOURCE),"benefit":{"kind":"entry","entry":reference(id)}
        })
    });
    let report = json!({
        "grants":grants,
        "retainedChoices":{(format!("{FEATURE}@{PACK}@1.0.0@1/species/direction")):["north"]}
    });
    sqlx::query(
        "INSERT INTO grimoria.character_sheets
        (character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
        VALUES ($1,$2,$3,'transcription',1,'{}',$4,$5)",
    )
    .bind(character)
    .bind(f.campaign)
    .bind(player.id)
    .bind(json!({"level":3,"hitPoints":{"current":10,"maximum":10,"temporary":0}}))
    .bind(report)
    .execute(&db)
    .await
    .unwrap();
    for entry in [SOURCE, FEATURE] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES ($1,$2,$3,$4,'builder',$5,$6,1)",
        )
        .bind(Uuid::new_v4())
        .bind(f.campaign)
        .bind(player.id)
        .bind(character)
        .bind(release)
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
    }

    let roster = format!("{}/rests", f.base);
    let path = format!("{}/characters/{character}/rests", f.base);
    let before = request(&f, player, Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(before["short"]["choices"], json!([]));
    let initial = &before["long"]["choices"][0]["plan"];
    assert_eq!(initial["current"], "north");
    assert_eq!(
        initial["options"][1]["description"],
        "Synthetic directional choice."
    );
    assert_eq!(initial["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(initial["candidates"][0]["reference"], reference(TOOL));
    let dm_view = request(&f, dm, Method::GET, &roster, None, StatusCode::OK).await;
    assert!(
        dm_view["participants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["characterId"] == character.to_string())
    );

    let rest = request(&f,dm,Method::POST,&roster,Some(json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":dm_view["sessionId"],
        "expectedMembershipEpoch":dm_view["membershipEpoch"], "kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":character,"expectedRevision":before["revision"]}]
    })),StatusCode::OK).await;
    let view = request(&f, player, Method::GET, &path, None, StatusCode::OK).await;
    let choice = &view["pending"][0]["choices"][0];
    let resolve = format!("{path}/{}/choices", rest["restId"].as_str().unwrap());
    let command = |proficiency: Value| {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],"expectedRevision":view["revision"],
            "choiceId":choice["id"],"resolution":{"kind":"restChoice","confirmed":true,"option":"south","proficiencies":[proficiency]}
        })
    };
    request(
        &f,
        player,
        Method::POST,
        &resolve,
        Some(command(reference(HIDDEN))),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let mut stale = reference(TOOL);
    stale["revision"] = json!(2);
    request(
        &f,
        player,
        Method::POST,
        &resolve,
        Some(command(stale)),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    request(
        &f,
        player,
        Method::POST,
        &resolve,
        Some(command(reference(TOOL))),
        StatusCode::OK,
    )
    .await;

    let after = request(&f, player, Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(after["long"]["choices"][0]["plan"]["current"], "south");
    let runtime = format!("{}/characters/{character}/runtime", f.base);
    let active = request(&f, player, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(
        active["temporaryProficiencies"][0]["reference"],
        reference(TOOL)
    );
}
