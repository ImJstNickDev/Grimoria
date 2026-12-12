use super::*;

const PACK: &str = "synthetic.variants";
const MODEL: &str = "magic-item.studio.ceremonial-model";
const PUBLIC: &str = "magic-item.studio.amber-edition";
const HIDDEN: &str = "magic-item.studio.sealed-edition";
const OLD_CHILD: &str = "magic-item.studio.archived-edition";
const ANOTHER: &str = "magic-item.studio.unrelated-design";

fn item(
    id: &str,
    name: &str,
    revision: u32,
    visibility: &str,
    origin: Option<&str>,
    data: Value,
) -> Value {
    let relations = origin.map_or_else(
        || json!([]),
        |target| json!([{"kind":"variantOf","target":target}]),
    );
    json!({"id":id,"kind":"magic-item","source":"studio","revision":revision,"visibility":visibility,
           "translations":{"en":{"name":name,"description":"Synthetic example.","aliases":[]}},"data":data,"relations":relations})
}

fn reference(id: &str, version: &str, revision: u32) -> Value {
    json!({"entryId":id,"packId":PACK,"packVersion":version,"revision":revision})
}

fn assign(view: &Value, entry: &Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],
           "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],
           "operation":{"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":{"reference":entry}}}})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn item_models_list_visible_exact_variants_and_reject_direct_grants(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let base = format!("/api/v1/campaigns/{campaign}");
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign).execute(&db).await.unwrap();
    let character = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status) VALUES ($1,$2,$3,'Protagonista','active')")
        .bind(character).bind(campaign).bind(recipient).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets (character_id,campaign_id,account_id,mode,build,state)
                 VALUES ($1,$2,$3,'transcription','{}',$4)")
        .bind(character).bind(campaign).bind(recipient)
        .bind(json!({"level":1,"items":[],"hitPoints":{"current":8,"maximum":8,"temporary":0}})).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.game_sessions (id,campaign_id,started_by) VALUES ($1,$2,$3)")
        .bind(Uuid::new_v4())
        .bind(campaign)
        .bind(dm)
        .execute(&db)
        .await
        .unwrap();

    let former = install(
        &app,
        &owner,
        pack(
            PACK,
            "1.0.0",
            vec![source("studio", "2024", "dmg")],
            vec![
                item(MODEL, "Catalog model", 1, "public", None, json!({})),
                item(
                    OLD_CHILD,
                    "Archived edition",
                    1,
                    "public",
                    Some(MODEL),
                    json!({}),
                ),
            ],
        ),
    )
    .await;
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{base}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[former],"expectedReleaseIds":[]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");

    let inventory = format!("{base}/characters/{character}/inventory");
    let old_reference = reference(MODEL, "1.0.0", 1);
    let view = get(&app, &owner, &inventory).await;
    let prior = assign(&view, &old_reference);
    let (status, held) = request(&app, &owner, Method::POST, &inventory, prior.clone()).await;
    assert_eq!(status, StatusCode::OK, "{held}");

    let current = install(
        &app,
        &owner,
        pack(
            PACK,
            "2.0.0",
            vec![source("studio", "2024", "dmg")],
            vec![
                item(
                    MODEL,
                    "Catalog model",
                    2,
                    "public",
                    None,
                    json!({"variantSelection":{"version":1}}),
                ),
                item(
                    PUBLIC,
                    "Amber edition",
                    1,
                    "public",
                    Some(MODEL),
                    json!({"charges":{"maximum":3,"recharge":"dawn"}}),
                ),
                item(HIDDEN, "Sealed edition", 1, "dm", Some(MODEL), json!({})),
                item(
                    ANOTHER,
                    "Different design",
                    1,
                    "public",
                    Some(PUBLIC),
                    json!({}),
                ),
            ],
        ),
    )
    .await;
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{base}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[current],"expectedReleaseIds":[former]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");

    let catalog = format!("{base}/catalog/entries");
    let model_path = format!("{catalog}/{MODEL}?releaseId={current}&revision=2&includeLinks=true");
    let public = get(&app, &player, &model_path).await;
    assert_eq!(
        public["variants"],
        json!([
            {"target":PUBLIC,"releaseId":current,"revision":1,"name":"Amber edition","packId":PACK,"packVersion":"2.0.0"},
        ])
    );
    assert!(!public.to_string().contains(HIDDEN));
    let visible_to_owner = get(&app, &owner, &model_path).await;
    assert_eq!(visible_to_owner["variants"].as_array().unwrap().len(), 2);
    assert_eq!(visible_to_owner["variants"][1]["target"], HIDDEN);
    let concrete_path =
        format!("{catalog}/{PUBLIC}?releaseId={current}&revision=1&includeLinks=true");
    let concrete = get(&app, &player, &concrete_path).await;
    assert!(concrete.get("variants").is_none());

    assert_eq!(
        request(&app, &owner, Method::POST, &inventory, prior).await,
        (StatusCode::OK, held.clone())
    );
    let before = get(&app, &owner, &inventory).await;
    assert_eq!(before["items"][0]["reference"], old_reference);
    let direct = assign(&before, &reference(MODEL, "2.0.0", 2));
    for path in [format!("{inventory}/preflight"), inventory.clone()] {
        let (status, denial) = request(&app, &owner, Method::POST, &path, direct.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{denial}");
    }
    let unchanged = get(&app, &owner, &inventory).await;
    assert_eq!(unchanged["items"], before["items"]);
    assert_eq!(unchanged["revision"], before["revision"]);

    let expected = reference(PUBLIC, "2.0.0", 1);
    let intent = assign(&unchanged, &expected);
    let (status, reply) = request(&app, &owner, Method::POST, &inventory, intent.clone()).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_ne!(reply["itemId"], held["itemId"]);
    assert_eq!(
        request(&app, &owner, Method::POST, &inventory, intent).await,
        (status, reply.clone())
    );
    let after = get(&app, &player, &inventory).await;
    let chosen = after["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == reply["itemId"])
        .unwrap();
    assert_eq!(chosen["reference"], expected);
    assert_eq!(chosen["gear"]["charges"], json!({"current":3,"maximum":3}));
}
