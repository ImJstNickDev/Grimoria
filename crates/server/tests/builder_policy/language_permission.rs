use super::*;

const STANDARD: &str = "language.leggio2024.harbor-speech";
const NAMED: &str = "language.leggio2024.star-speech";
const EXTRA: &str = "language.leggio2024.whistle-speech";
const PRIVATE: &str = "language.leggio2024.silent-speech";

fn language_book() -> Value {
    let mut pack = handbook(false);
    let entries = pack["entries"].as_array_mut().unwrap();
    let background = entries
        .iter_mut()
        .find(|row| row["id"] == BACKGROUND)
        .unwrap();
    background["data"]["choices"] = json!([
        {"id":"named-language","min":1,"max":1,"step":"proficiencies","options":[
            {"id":"star","grants":[{"kind":"proficiency","entry":{"target":NAMED}}]}
        ]},
        {"id":"other-language","min":1,"max":1,"step":"proficiencies","options":[
            {"id":"harbor","grants":[{"kind":"proficiency","entry":{"target":STANDARD}}]},
            {"id":"star","requiresLanguagePermission":true,
             "grants":[{"kind":"proficiency","entry":{"target":NAMED}}]},
            {"id":"whistle","requiresLanguagePermission":true,
             "grants":[{"kind":"proficiency","entry":{"target":EXTRA}}]},
            {"id":"silent","requiresLanguagePermission":true,
             "grants":[{"kind":"proficiency","entry":{"target":PRIVATE}}]}
        ]}
    ]);
    entries.extend([STANDARD, NAMED, EXTRA, PRIVATE].map(|id| {
        json!({
            "id":id,"kind":"language","source":"leggio2024","revision":1,
            "visibility":if id == PRIVATE {"dm"} else {"public"},
            "translations":{"en":{"name":id,"description":"Synthetic example."}},
            "relations":[],"data":{}
        })
    }));
    pack
}

fn language_group<'a>(draft: &'a Value, suffix: &str) -> &'a Value {
    draft["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["id"].as_str().is_some_and(|id| id.ends_with(suffix)))
        .unwrap()
}

fn change(page: &Value, operation: Value) -> Value {
    json!({"revision":page["revision"],"expectedMembershipEpoch":page["membershipEpoch"],"operation":operation})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn language_permission_is_exact_private_and_revocable_until_activation(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, player_cookie) = account(&db, "member").await;
    let (outsider, outsider_cookie) = account(&db, "member").await;
    let campaign_id = campaign(&db, dm, player).await;
    let other_campaign = campaign(&db, dm, outsider).await;
    let app = grimoria_server::platform::router(db.clone());
    let installed = expect(
        &app,
        &dm_cookie,
        Method::POST,
        "/api/v1/admin/catalog/install",
        language_book(),
        StatusCode::OK,
    )
    .await;
    lock_release(&app, &dm_cookie, campaign_id, &installed["releaseId"]).await;
    let (draft, created) = create_draft(&app, &player_cookie, campaign_id).await;
    let saved = save_draft(
        &app,
        &player_cookie,
        &draft,
        &created["revision"],
        json!({}),
        build(),
    )
    .await;
    let endpoint = format!("{draft}/language-permissions");
    let read = expect(
        &app,
        &dm_cookie,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(read["candidates"].as_array().unwrap().len(), 2);
    let extra = read["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["permission"]["language"]["entryId"] == EXTRA)
        .unwrap()["permission"]
        .clone();
    assert_eq!(
        language_group(&saved, "/other-language")["options"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let authorization = json!({"kind":"authorize","permission":extra,"reason":"Accordo al tavolo"});
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &endpoint,
        change(&read, authorization.clone()),
        StatusCode::FORBIDDEN,
    )
    .await;
    expect(
        &app,
        &outsider_cookie,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let other_endpoint = path(
        other_campaign,
        &format!(
            "builder/drafts/{}/language-permissions",
            created["id"].as_str().unwrap()
        ),
    );
    expect(
        &app,
        &dm_cookie,
        Method::GET,
        &other_endpoint,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let mut wrong = authorization.clone();
    wrong["permission"]["language"]["revision"] = json!(999);
    expect(
        &app,
        &dm_cookie,
        Method::POST,
        &endpoint,
        change(&read, wrong),
        StatusCode::NOT_FOUND,
    )
    .await;
    let allowed = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &endpoint,
        change(&read, authorization.clone()),
        StatusCode::OK,
    )
    .await;
    expect(
        &app,
        &dm_cookie,
        Method::POST,
        &endpoint,
        change(&read, authorization.clone()),
        StatusCode::CONFLICT,
    )
    .await;
    let visible = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let options = language_group(&visible, "/other-language")["options"]
        .as_array()
        .unwrap();
    assert_eq!(
        options
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["harbor", "whistle"]
    );
    assert!(!visible.to_string().contains("Accordo al tavolo"));
    let named_choice = language_group(&saved, "/named-language")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_choice = language_group(&saved, "/other-language")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut selected = build();
    selected["choices"] = json!({(named_choice):["star"], (other_choice):["whistle"]});
    let saved = save_draft(
        &app,
        &player_cookie,
        &draft,
        &allowed["revision"],
        json!({}),
        selected.clone(),
    )
    .await;
    let revoke = json!({"kind":"revoke","id":allowed["decisions"][0]["id"]});
    let revoked = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &endpoint,
        change(
            &json!({"revision":saved["revision"],"membershipEpoch":read["membershipEpoch"]}),
            revoke,
        ),
        StatusCode::OK,
    )
    .await;
    let activation = format!("{draft}/activate");
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &activation,
        json!({"revision":saved["revision"]}),
        StatusCode::CONFLICT,
    )
    .await;
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &activation,
        json!({"revision":revoked["revision"]}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let cleared = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(cleared["build"]["choices"][&other_choice].is_null());
    let permitted = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &endpoint,
        change(&revoked, authorization),
        StatusCode::OK,
    )
    .await;
    let saved = save_draft(
        &app,
        &player_cookie,
        &draft,
        &permitted["revision"],
        json!({}),
        selected,
    )
    .await;
    let activated = expect(
        &app,
        &player_cookie,
        Method::POST,
        &activation,
        json!({"revision":saved["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    let acquired: Vec<(Uuid,String)> = sqlx::query_as(
        "SELECT acquired_character_id,language_entry_id FROM grimoria.builder_language_choice_permissions
         WHERE campaign_id=$1 AND acquired_character_id IS NOT NULL AND draft_id IS NULL"
    ).bind(campaign_id).fetch_all(&db).await.unwrap();
    assert_eq!(
        acquired,
        vec![(
            Uuid::parse_str(activated["id"].as_str().unwrap()).unwrap(),
            EXTRA.to_owned()
        )]
    );
    expect(
        &app,
        &dm_cookie,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}
