use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

struct Member {
    account: Uuid,
    cookie: String,
    character: Uuid,
}

struct Table {
    db: PgPool,
    router: Router,
    campaign: Uuid,
    dm: Member,
    other_dm: Member,
    first: Member,
    second: Member,
    third: Member,
}

async fn member(db: &PgPool, campaign: Uuid, label: &str, role: &str, gp: i64) -> Member {
    let account = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.accounts (id,username,name,role,password_hash) VALUES ($1,$2,$2,'member','unused')")
        .bind(account).bind(label).execute(db).await.unwrap();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash,account_id,expires_at)
                 VALUES (sha256(convert_to($1,'UTF8')),$2,now()+interval '1 day')",
    )
    .bind(&token)
    .bind(account)
    .execute(db)
    .await
    .unwrap();
    if label == "dm-first" {
        sqlx::query(
            "INSERT INTO grimoria.campaigns (id,name,owner_id) VALUES ($1,'Tavolo inventario',$2)",
        )
        .bind(campaign)
        .bind(account)
        .execute(db)
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO grimoria.memberships (campaign_id,account_id,role) VALUES ($1,$2,$3)")
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    let character = Uuid::new_v4();
    if role == "player" {
        sqlx::query("INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status) VALUES ($1,$2,$3,$4,'active')")
            .bind(character).bind(campaign).bind(account).bind(format!("Personaggio {label}")).execute(db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.character_sheets (character_id,campaign_id,account_id,mode,build,state)
                     VALUES ($1,$2,$3,'transcription','{}',$4)")
            .bind(character).bind(campaign).bind(account).bind(json!({
                "level":3,"coins":{"gp":gp},"items":[],"hitPoints":{"current":18,"maximum":24,"temporary":0},
            })).execute(db).await.unwrap();
    }
    Member {
        account,
        cookie: format!("__Host-grimoria_session={token}"),
        character,
    }
}

impl Table {
    async fn new(db: PgPool) -> Self {
        grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let campaign = Uuid::new_v4();
        let dm = member(&db, campaign, "dm-first", "dm", 0).await;
        let other_dm = member(&db, campaign, "dm-other", "dm", 0).await;
        let first = member(&db, campaign, "player-first", "player", 100).await;
        let second = member(&db, campaign, "player-second", "player", 50).await;
        let third = member(&db, campaign, "player-third", "player", 0).await;
        sqlx::query(
            "INSERT INTO grimoria.game_sessions (id,campaign_id,started_by) VALUES ($1,$2,$3)",
        )
        .bind(Uuid::new_v4())
        .bind(campaign)
        .bind(dm.account)
        .execute(&db)
        .await
        .unwrap();
        let router = grimoria_server::platform::router(db.clone());
        Self {
            db,
            router,
            campaign,
            dm,
            other_dm,
            first,
            second,
            third,
        }
    }

    async fn request(
        &self,
        actor: &Member,
        method: Method,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/campaigns/{}/{path}", self.campaign))
                    .method(method)
                    .header(header::COOKIE, &actor.cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn view(&self, actor: &Member, sheet: &Member) -> Value {
        let (status, view) = self
            .request(
                actor,
                Method::GET,
                &format!("characters/{}/inventory", sheet.character),
                Value::Null,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    }

    async fn intent(&self, actor: &Member, sheet: &Member, operation: Value) -> Value {
        let view = self.view(actor, sheet).await;
        Self::from_view(&view, operation)
    }

    fn from_view(view: &Value, operation: Value) -> Value {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],"operation":operation,
        })
    }

    async fn submit(
        &self,
        actor: &Member,
        sheet: &Member,
        body: Value,
        preview: bool,
    ) -> (StatusCode, Value) {
        let suffix = if preview { "/preflight" } else { "" };
        self.request(
            actor,
            Method::POST,
            &format!("characters/{}/inventory{suffix}", sheet.character),
            body,
        )
        .await
    }

    async fn ok(&self, actor: &Member, sheet: &Member, operation: Value) -> Value {
        let body = self.intent(actor, sheet, operation).await;
        let (status, result) = self.submit(actor, sheet, body, false).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        result
    }

    async fn token(&self, who: &Member) -> Uuid {
        sqlx::query_scalar(
            "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
             FROM grimoria.characters c JOIN grimoria.memberships m
               ON (c.campaign_id,c.account_id)=(m.campaign_id,m.account_id)
             WHERE c.campaign_id=$1 AND c.id=$2",
        )
        .bind(self.campaign)
        .bind(who.character)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn wallet_preview_transfer_retry_exact_change_and_race(db: PgPool) {
    let table = Table::new(db).await;
    let to = table.token(&table.second).await;
    let operation = json!({"kind":"transferCoins","recipientId":to,"coins":{"gp":25},"reason":"Acquisto condiviso"});
    let input = table.intent(&table.first, &table.first, operation).await;
    let (status, preview) = table
        .submit(&table.first, &table.first, input.clone(), true)
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["preflight"]["before"]["gp"], 100);
    assert_eq!(preview["preflight"]["after"]["gp"], 75);
    assert!(
        !preview
            .to_string()
            .contains(&table.second.character.to_string())
    );
    assert_eq!(
        table.view(&table.first, &table.first).await["wallet"]["gp"],
        100
    );
    assert_eq!(
        table.view(&table.first, &table.first).await["ledger"],
        json!([])
    );

    let applied = table
        .submit(&table.first, &table.first, input.clone(), false)
        .await;
    assert_eq!(applied.0, StatusCode::OK, "{}", applied.1);
    assert_eq!(
        table
            .submit(&table.first, &table.first, input.clone(), false)
            .await,
        applied
    );
    let mut different = input;
    different["operation"]["reason"] = json!("Comando diverso");
    assert_eq!(
        table
            .submit(&table.first, &table.first, different, false)
            .await
            .0,
        StatusCode::CONFLICT
    );
    for player in [&table.first, &table.second] {
        let view = table.view(player, player).await;
        assert_eq!(view["wallet"]["gp"], 75);
        assert_eq!(view["ledger"].as_array().unwrap().len(), 1);
        assert_eq!(view["ledger"][0]["reason"], "Acquisto condiviso");
        assert_eq!(view["ledger"][0]["commandId"], applied.1["commandId"]);
    }
    assert_eq!(
        table.view(&table.third, &table.third).await["ledger"],
        json!([])
    );
    let path = format!("characters/{}/inventory", table.first.character);
    assert_eq!(
        table
            .request(&table.third, Method::GET, &path, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let spend =
        json!({"kind":"walletEntry","direction":"debit","coins":{"cp":1},"reason":"Un rame"});
    table.ok(&table.first, &table.first, spend).await;
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"], json!({"gp":74,"pp":0,"ep":1,"sp":4,"cp":9}));
    let convert =
        json!({"kind":"convertCoins","from":"ep","to":"sp","quantity":1,"reason":"Cambio"});
    table.ok(&table.first, &table.first, convert).await;
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"], json!({"gp":74,"pp":0,"ep":0,"sp":9,"cp":9}));

    let expenditure = json!({"kind":"transferCoins","recipientId":to,"coins":{"gp":60}});
    let (a, b) = tokio::join!(
        table.submit(
            &table.first,
            &table.first,
            Table::from_view(&view, expenditure.clone()),
            false
        ),
        table.submit(
            &table.first,
            &table.first,
            Table::from_view(&view, expenditure.clone()),
            false
        )
    );
    assert!([a.0, b.0].contains(&StatusCode::OK), "{a:?} {b:?}");
    assert!([a.0, b.0].contains(&StatusCode::CONFLICT), "{a:?} {b:?}");
    assert_eq!(
        table.view(&table.second, &table.second).await["wallet"]["gp"],
        135
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_dawn_uses_the_declared_amount_and_an_independent_occurrence(db: PgPool) {
    let table = Table::new(db).await;
    let dm = &table.dm;
    let owner = &table.first;
    let grant = |balance: u32| {
        json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
            "item":{"name":"Riserva sintetica","initialCharges":balance,
                "mechanics":{"kind":"magic-item","data":{"charges":{"maximum":5,"recharge":"dawn","amount":2}}}}}})
    };
    let a = table.ok(dm, owner, grant(4)).await["itemId"].clone();
    let b = table.ok(dm, owner, grant(1)).await["itemId"].clone();
    let event = |item: &Value, occurrence: u32| json!({"kind":"rechargeItem","itemId":item,"event":"dawn","occurrence":occurrence});
    let gear = |view: &Value, id: &Value| {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .unwrap()["gear"]
            .clone()
    };
    let before = table.view(owner, owner).await;
    assert_eq!(
        gear(&before, &a)["rechargeEvent"],
        json!({"event":"dawn","amount":2,"lastOccurrence":0,"available":true})
    );
    let denied = table.intent(owner, owner, event(&a, 1)).await;
    assert_eq!(
        table.submit(owner, owner, denied, false).await.0,
        StatusCode::FORBIDDEN
    );
    let mut supplied = event(&a, 1);
    supplied["physicalTotal"] = json!(2);
    let invalid = table.intent(dm, owner, supplied).await;
    assert_eq!(
        table.submit(dm, owner, invalid, false).await.0,
        StatusCode::BAD_REQUEST
    );
    let fixed = table.intent(dm, owner, event(&a, 1)).await;
    let (status, preview) = table.submit(dm, owner, fixed.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(
        preview["preflight"]["changes"][0]["after"]["charges"]["current"],
        5
    );
    assert_eq!(
        gear(&table.view(owner, owner).await, &a)["charges"]["current"],
        4
    );
    let accepted = table.submit(dm, owner, fixed.clone(), false).await;
    assert_eq!(accepted.0, StatusCode::OK, "{}", accepted.1);
    assert_eq!(table.submit(dm, owner, fixed, false).await, accepted);
    let updated = table.view(owner, owner).await;
    assert_eq!(gear(&updated, &a)["charges"]["current"], 5);
    assert_eq!(gear(&updated, &b)["charges"]["current"], 1);
    let duplicate = table.intent(dm, owner, event(&a, 1)).await;
    assert_eq!(
        table.submit(dm, owner, duplicate, false).await.0,
        StatusCode::CONFLICT
    );
    table.ok(dm, owner, event(&b, 1)).await;
    let updated = table.view(owner, owner).await;
    assert_eq!(gear(&updated, &b)["charges"]["current"], 3);
    assert_eq!(gear(&updated, &b)["rechargeEvent"]["lastOccurrence"], 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn inventory_projects_measurement_context_only_with_visible_mechanics(db: PgPool) {
    let table = Table::new(db).await;
    let owner = &table.first;
    let grant = |name: &str, data: Value, secrets: Value| {
        json!({
            "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
                "item":{"name":name,"mechanics":{"kind":"equipment","data":data},"secrets":secrets}}
        })
    };
    let daily = json!({"pricePeriod":"day","cost":{"amount":7,"currency":{"target":"currency.phb-2024.copper-piece"}}});
    let full = json!({"weightWhen":"full","weightLb":2.5});
    let before = table.view(owner, owner).await;
    let tariff = table
        .ok(&table.dm, owner, grant("Noleggio", daily, json!([])))
        .await;
    let vessel = table
        .ok(&table.dm, owner, grant("Giara", full.clone(), json!([])))
        .await;
    let secret = table
        .ok(
            &table.dm,
            owner,
            grant(
                "Ampolla",
                full,
                json!([{"field":"mechanics","label":"Proprietà"}]),
            ),
        )
        .await;
    let details = |v: &Value, receipt: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == receipt["itemId"])
            .unwrap()["details"]
            .clone()
    };
    let received = table.view(owner, owner).await;
    assert_eq!(received["wallet"], before["wallet"]);
    let price = details(&received, &tariff);
    assert_eq!(price["value"]["period"], "day");
    assert_eq!(price["value"]["denomination"], "cp");
    assert_eq!(price["value"]["amount"].as_f64(), Some(7.0));
    assert!(price.get("weightLb").is_none());
    let mass = details(&received, &vessel);
    assert_eq!(mass["weightWhen"], "full");
    assert_eq!(mass["weightLb"], 2.5);
    assert!(mass.get("value").is_none());
    let hidden = details(&received, &secret);
    assert!(hidden.get("weightWhen").is_none() && hidden.get("weightLb").is_none());
    assert_eq!(
        details(&table.view(&table.other_dm, owner).await, &secret)["weightWhen"],
        "full"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_recharge_and_last_charge_are_per_instance_and_retry_safe(db: PgPool) {
    let table = Table::new(db).await;
    let dm = &table.dm;
    let owner = &table.first;
    let recipient = &table.second;
    let item = |balance: u32, charges: Value, secrets: Value| {
        json!({
            "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":{
                "name":"Lanterna di vetro","initialCharges":balance,
                "mechanics":{"kind":"magic-item","data":{"charges":charges}},"secrets":secrets
            }}
        })
    };
    let declared = json!({
        "maximum":3,"recharge":"dawn","recoveryRoll":{"count":1,"sides":4,"bonus":-1},
        "lastUse":{"effect":"destroy","roll":{"sides":20,"equals":1}}
    });
    let a = table
        .ok(dm, owner, item(1, declared.clone(), json!([])))
        .await["itemId"]
        .clone();
    let b = table
        .ok(dm, owner, item(2, declared.clone(), json!([])))
        .await["itemId"]
        .clone();
    let hidden = table
        .ok(
            dm,
            owner,
            item(
                1,
                declared.clone(),
                json!([{"field":"charges","label":"Riserva riservata"}]),
            ),
        )
        .await["itemId"]
        .clone();
    assert_ne!(a, b);
    let select = |view: &Value, id: &Value| {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .map(|row| row["gear"].clone())
            .unwrap_or_default()
    };
    let recharge = |id: &Value, occurrence: u32, total: u32| {
        json!({
            "kind":"rechargeItem","itemId":id,"event":"dawn","occurrence":occurrence,"physicalTotal":total
        })
    };
    let denied = table.intent(owner, owner, recharge(&a, 1, 3)).await;
    assert_eq!(
        table.submit(owner, owner, denied, false).await.0,
        StatusCode::FORBIDDEN
    );
    let invalid = table.intent(dm, owner, recharge(&a, 1, 4)).await;
    assert_eq!(
        table.submit(dm, owner, invalid, false).await.0,
        StatusCode::BAD_REQUEST
    );
    let zero = table.ok(dm, owner, recharge(&a, 1, 0)).await;
    let view = table.view(owner, owner).await;
    assert_eq!(select(&view, &a)["charges"]["current"], 1);
    assert_eq!(select(&view, &a)["rechargeEvent"]["lastOccurrence"], 1);
    assert!(select(&view, &hidden)["rechargeEvent"].is_null());

    let (_, rests) = table.request(dm, Method::GET, "rests", Value::Null).await;
    let declaration = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":rests["membershipEpoch"],"kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":owner.character,"expectedRevision":zero["revision"]}],
    });
    let (status, data) = table.request(dm, Method::POST, "rests", declaration).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let view = table.view(owner, owner).await;
    assert_eq!(select(&view, &a)["charges"]["current"], 1);
    assert_eq!(select(&view, &b)["charges"]["current"], 2);

    let intent = table.intent(dm, owner, recharge(&a, 2, 3)).await;
    let (status, preflight) = table.submit(dm, owner, intent.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{preflight}");
    assert_eq!(
        preflight["preflight"]["changes"][0]["after"]["charges"]["current"],
        3
    );
    assert_eq!(
        select(&table.view(owner, owner).await, &a)["charges"]["current"],
        1
    );
    let applied = table.submit(dm, owner, intent.clone(), false).await;
    assert_eq!(applied.0, StatusCode::OK, "{}", applied.1);
    assert_eq!(table.submit(dm, owner, intent, false).await, applied);
    table.ok(dm, owner, recharge(&b, 2, 1)).await;
    table
        .ok(
            owner,
            owner,
            json!({"kind":"useItem","itemId":b,"amount":1}),
        )
        .await;
    let duplicate = table.intent(dm, owner, recharge(&b, 2, 1)).await;
    assert_eq!(
        table.submit(dm, owner, duplicate, false).await.0,
        StatusCode::CONFLICT
    );

    let path = format!("characters/{}/runtime", owner.character);
    let (status, runtime) = table.request(owner, Method::GET, &path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{runtime}");
    let pool = runtime["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["key"] == format!("item-charge.{}", a.as_str().unwrap()))
        .unwrap();
    assert_eq!(pool["recoverable"], 0);
    let spend = Table::from_view(
        &runtime,
        json!({"kind":"spendResource","resourceId":pool["id"],"amount":3}),
    );
    let (status, data) = table.request(owner, Method::POST, &path, spend).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let pending = select(&table.view(owner, owner).await, &a);
    assert_eq!(pending["lastChargeResolution"]["sides"], 20);
    assert_eq!(pending["canUse"], false);

    let view = table.view(owner, owner).await;
    let revision = view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == a)
        .unwrap()["revision"]
        .clone();
    let to = table.token(recipient).await;
    let offer = table.ok(owner, owner, json!({"kind":"offerItem","itemId":a,"expectedItemRevision":revision,"recipientId":to,"quantity":1})).await["offerId"].clone();
    let offered = table.view(recipient, recipient).await;
    let revision = offered["offers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == offer)
        .unwrap()["revision"]
        .clone();
    table
        .ok(
            recipient,
            recipient,
            json!({"kind":"acceptOffer","offerId":offer,"expectedOfferRevision":revision}),
        )
        .await;
    assert_eq!(
        select(&table.view(recipient, recipient).await, &a)["lastChargeResolution"]["sides"],
        20
    );
    let resolve = |total: u32| json!({"kind":"resolveLastCharge","itemId":a,"physicalTotal":total});
    let invalid = table.intent(recipient, recipient, resolve(21)).await;
    assert_eq!(
        table.submit(recipient, recipient, invalid, false).await.0,
        StatusCode::BAD_REQUEST
    );
    let intent = table.intent(recipient, recipient, resolve(1)).await;
    let applied = table
        .submit(recipient, recipient, intent.clone(), false)
        .await;
    assert_eq!(applied.0, StatusCode::OK, "{}", applied.1);
    assert_eq!(
        table.submit(recipient, recipient, intent, false).await,
        applied
    );
    assert!(select(&table.view(recipient, recipient).await, &a).is_null());
    let row: (i64, Value) =
        sqlx::query_as("SELECT quantity,runtime FROM grimoria.inventory_items WHERE id=$1")
            .bind(Uuid::parse_str(a.as_str().unwrap()).unwrap())
            .fetch_one(&table.db)
            .await
            .unwrap();
    assert_eq!(row.0, 0);
    assert_eq!(row.1["lastChargeRecovery"]["occurrence"], 2);
    assert!(row.1.get("lastChargePending").is_none());
    assert_eq!(
        select(&table.view(owner, owner).await, &b)["charges"]["current"],
        2
    );

    let deterministic =
        json!({"maximum":1,"recharge":"none","lastUse":{"effect":"disableCharges"}});
    let spent = table.ok(dm, owner, item(1, deterministic, json!([]))).await["itemId"].clone();
    table
        .ok(owner, owner, json!({"kind":"useItem","itemId":spent}))
        .await;
    let view = table.view(owner, owner).await;
    assert_eq!(select(&view, &spent)["chargesDisabled"], true);
    assert_eq!(select(&view, &spent)["canUse"], false);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn distinct_charges_and_selective_grants_survive_offer_without_revealing_hidden_fields(
    db: PgPool,
) {
    let table = Table::new(db).await;
    let item_input = json!({
        "name":"Bastone in legno",
        "mechanics":{"kind":"magic-item","data":{"charges":{"maximum":5,"recharge":"dawn"}}},
        "initialCharges":2,
        "secrets":[{"field":"name","label":"Nome vero","value":"Nome marcatore privato"},
                   {"field":"charges","label":"Riserva di cariche"},
                   {"field":"text","label":"Incisione","value":"Marcatore segreto"}],
    });
    let grant = |item: &Value| json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":item}});
    let a = table.ok(&table.dm, &table.first, grant(&item_input)).await["itemId"].clone();
    let mut second_input = item_input.clone();
    second_input["initialCharges"] = json!(4);
    let b = table
        .ok(&table.other_dm, &table.first, grant(&second_input))
        .await["itemId"]
        .clone();
    assert_ne!(a, b);
    let dm_view = table.view(&table.dm, &table.first).await;
    let first = dm_view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == a)
        .unwrap();
    let second = dm_view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == b)
        .unwrap();
    assert_eq!(first["gear"]["charges"]["current"], 2);
    assert_eq!(second["gear"]["charges"]["current"], 4);
    let property_id = first["properties"][2]["id"].clone();
    let name_id = first["properties"][0]["id"].clone();
    let first_view = table.view(&table.first, &table.first).await;
    assert!(!first_view.to_string().contains("Marcatore"));
    assert!(!first_view.to_string().contains("cariche"));
    assert!(first_view["items"][0].get("gear").is_none());

    let recipient = table.token(&table.second).await;
    let offer = table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"offerItem","itemId":a,
        "expectedItemRevision":first["revision"],"recipientId":recipient,"quantity":1}),
        )
        .await;
    assert!(
        table.view(&table.first, &table.first).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == a)
    );
    let target_view = table.view(&table.second, &table.second).await;
    assert_eq!(target_view["offers"][0]["item"]["name"], "Bastone in legno");
    assert_eq!(target_view["items"], json!([]));
    let (status, notices) = table
        .request(&table.second, Method::GET, "narrative/notices", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices["items"][0]["kind"], "inventoryOffer");
    assert_eq!(notices["items"][0]["targetId"], offer["offerId"]);
    assert_eq!(
        table
            .request(&table.third, Method::GET, "narrative/notices", Value::Null)
            .await
            .1["items"],
        json!([])
    );

    let accepted = Table::from_view(
        &target_view,
        json!({"kind":"acceptOffer","offerId":offer["offerId"],"expectedOfferRevision":1}),
    );
    let moved = table
        .submit(&table.second, &table.second, accepted.clone(), false)
        .await;
    assert_eq!(moved.0, StatusCode::OK, "{}", moved.1);
    assert_eq!(moved.1["itemId"], a);
    assert_eq!(
        table
            .submit(&table.second, &table.second, accepted, false)
            .await,
        moved
    );
    assert_eq!(
        table
            .request(&table.second, Method::GET, "narrative/notices", Value::Null)
            .await
            .1["items"],
        json!([])
    );
    let recipient_item = table.view(&table.second, &table.second).await["items"][0].clone();
    assert_eq!(recipient_item["id"], a);
    assert_eq!(recipient_item["name"], "Bastone in legno");
    let reveal = |property: &Value, to: Uuid, revealed: bool| {
        json!({"kind":"revealProperty","itemId":a,
         "expectedItemRevision":recipient_item["revision"],"propertyId":property,"recipientId":to,"revealed":revealed})
    };
    table
        .ok(
            &table.dm,
            &table.second,
            reveal(&property_id, recipient, true),
        )
        .await;
    assert_eq!(
        table.view(&table.second, &table.second).await["items"][0]["properties"][0]["value"],
        "Marcatore segreto"
    );
    assert!(
        table.view(&table.third, &table.third).await["identifiedItems"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    table
        .ok(&table.dm, &table.second, reveal(&name_id, recipient, true))
        .await;
    assert_eq!(
        table.view(&table.second, &table.second).await["items"][0]["name"],
        "Nome marcatore privato"
    );
    table
        .ok(
            &table.other_dm,
            &table.second,
            reveal(&property_id, recipient, false),
        )
        .await;
    let history = table
        .request(&table.second, Method::GET, "history", Value::Null)
        .await
        .1;
    assert!(!history.to_string().contains("Marcatore segreto"));
    assert!(!history.to_string().contains(&property_id.to_string()));
    sqlx::query("UPDATE grimoria.memberships SET joined_at=clock_timestamp() WHERE campaign_id=$1 AND account_id=$2")
        .bind(table.campaign).bind(table.second.account).execute(&table.db).await.unwrap();
    let returned = table.view(&table.second, &table.second).await;
    assert_eq!(returned["items"][0]["name"], "Bastone in legno");
    assert_eq!(returned["offers"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn hidden_aggregate_depot_scopes_assets_and_allows_only_one_pickup(db: PgPool) {
    let table = Table::new(db).await;
    let created = table.ok(&table.dm,&table.first,json!({
        "kind":"createDeposit","name":"Cassa privata","context":"Cripta","description":"Marcatore cassaforte",
        "items":[{"item":{"name":"Anello contestuale"},"quantity":1},{"item":{"name":"Frecce"},"quantity":5}],
        "coins":{"gp":4},
    })).await;
    let deposit = created["depositId"].clone();
    assert_eq!(
        table.view(&table.first, &table.first).await["deposits"],
        json!([])
    );
    let hidden = table.view(&table.other_dm, &table.third).await["deposits"][0].clone();
    let item = hidden["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "Anello contestuale")
        .unwrap();
    let pickup = |revision: Value| {
        json!({"kind":"pickupItem","depositId":deposit,"expectedDepositRevision":revision,
        "itemId":item["id"],"expectedItemRevision":item["revision"],"quantity":1})
    };
    let guessed = table
        .intent(
            &table.third,
            &table.third,
            pickup(hidden["revision"].clone()),
        )
        .await;
    assert_eq!(
        table
            .submit(&table.third, &table.third, guessed, false)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let third_notifications: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.outbox_events WHERE campaign_id=$1 AND kind='inventory.changed' AND recipient_id=$2",
    ).bind(table.campaign).bind(table.third.account).fetch_one(&table.db).await.unwrap();
    assert_eq!(third_notifications, 0);

    let audience = [
        table.token(&table.first).await,
        table.token(&table.second).await,
    ];
    table.ok(&table.other_dm,&table.third,json!({"kind":"configureDeposit","depositId":deposit,
        "expectedDepositRevision":hidden["revision"],"audience":"selected","recipientIds":audience,"available":true})).await;
    let public = table.view(&table.first, &table.first).await["deposits"][0].clone();
    assert_eq!(public["coins"]["gp"], 4);
    assert!(public.get("recipientIds").is_none());
    assert_eq!(public["description"], "Marcatore cassaforte");
    assert_eq!(
        table.view(&table.third, &table.third).await["deposits"],
        json!([])
    );

    let one = table
        .intent(
            &table.first,
            &table.first,
            pickup(public["revision"].clone()),
        )
        .await;
    let two = table
        .intent(
            &table.second,
            &table.second,
            pickup(public["revision"].clone()),
        )
        .await;
    let (one, two) = tokio::join!(
        table.submit(&table.first, &table.first, one, false),
        table.submit(&table.second, &table.second, two, false)
    );
    assert!([one.0, two.0].contains(&StatusCode::OK), "{one:?} {two:?}");
    assert!(
        [one.0, two.0].contains(&StatusCode::CONFLICT),
        "{one:?} {two:?}"
    );
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["deposits"][0]["items"].as_array().unwrap().len(), 1);
    let remaining = view["deposits"][0]["revision"].clone();
    table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"pickupCoins","depositId":deposit,
        "expectedDepositRevision":remaining,"coins":{"sp":5}}),
        )
        .await;
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"]["sp"], 5);
    assert_eq!(view["deposits"][0]["coins"]["gp"], 3);
    assert_eq!(view["deposits"][0]["coins"]["ep"], 1);
    table.ok(&table.other_dm,&table.third,json!({"kind":"configureDeposit","depositId":deposit,
        "expectedDepositRevision":view["deposits"][0]["revision"],"audience":"hidden","available":false})).await;
    assert_eq!(
        table.view(&table.second, &table.second).await["deposits"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn group_distribution_pairs_with_preflight_and_player_can_split_merge_and_drop(db: PgPool) {
    let table = Table::new(db).await;
    let tokens = [
        table.token(&table.first).await,
        table.token(&table.second).await,
        table.token(&table.third).await,
    ];
    let input = table
        .intent(
            &table.dm,
            &table.first,
            json!({"kind":"assign","recipientIds":tokens,"reward":{
                "kind":"grantCoins","coins":{"cp":2},"distribution":"total","reason":"Resto comune",
            }}),
        )
        .await;
    let (status, preview) = table
        .submit(&table.dm, &table.first, input.clone(), true)
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let allocations = preview["preflight"]["allocations"].as_array().unwrap();
    assert_eq!(allocations.len(), 2);
    assert!(
        allocations
            .iter()
            .all(|row| row["reward"]["coins"]["cp"] == 1)
    );
    let (status, result) = table.submit(&table.dm, &table.first, input, false).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    for (player, token) in [&table.first, &table.second, &table.third]
        .into_iter()
        .zip(tokens)
    {
        let view = table.view(player, player).await;
        assert_eq!(
            view["wallet"]["cp"],
            i64::from(
                allocations
                    .iter()
                    .any(|a| a["recipientId"] == token.to_string())
            )
        );
    }

    let assigned = table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"assign","reward":{
                "kind":"grantItem","distribution":"each","quantity":6,"item":{"name":"Cordini"},
            }}),
        )
        .await;
    let id = assigned["itemId"].clone();
    let row = table.view(&table.first, &table.first).await["items"][0].clone();
    let split = table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"splitStack","itemId":id,
        "quantity":2,"expectedItemRevision":row["revision"]}),
        )
        .await;
    let split_id = split["itemId"].clone();
    assert_ne!(id, split_id);
    let view = table.view(&table.first, &table.first).await;
    let (source, target) =
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .fold((None, None), |(source, target), item| {
                if item["id"] == id {
                    (source, Some(item))
                } else {
                    (Some(item), target)
                }
            });
    let (source, target) = (source.unwrap(), target.unwrap());
    assert_eq!(source["quantity"], 2);
    assert_eq!(target["quantity"], 4);
    table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"mergeStacks","itemId":id,"sourceItemId":split_id,
        "expectedItemRevision":target["revision"],"expectedSourceItemRevision":source["revision"]}),
        )
        .await;
    let row = table.view(&table.first, &table.first).await["items"][0].clone();
    assert_eq!(row["quantity"], 6);
    let dropped = table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"dropItem","itemId":id,
        "quantity":6,"expectedItemRevision":row["revision"],"context":"Fiume"}),
        )
        .await;
    assert_eq!(dropped["itemId"], id);
    let view = table.view(&table.second, &table.second).await;
    assert_eq!(view["deposits"][0]["items"][0]["id"], id);
    let deposited = view["deposits"][0].clone();
    table
        .ok(
            &table.first,
            &table.first,
            json!({"kind":"dropCoins","depositId":deposited["id"],
        "expectedDepositRevision":deposited["revision"],"coins":{"gp":1}}),
        )
        .await;
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"]["gp"], 99);
    assert_eq!(view["deposits"][0]["coins"]["gp"], 1);
    let input = Table::from_view(
        &view,
        json!({"kind":"returnDeposit","depositId":deposited["id"],
        "expectedDepositRevision":view["deposits"][0]["revision"]}),
    );
    let returned = table
        .submit(&table.first, &table.first, input.clone(), false)
        .await;
    assert_eq!(returned.0, StatusCode::OK, "{returned:?}");
    assert_eq!(
        table.submit(&table.first, &table.first, input, false).await,
        returned
    );
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"]["gp"], 100);
    assert_eq!(view["items"][0]["id"], id);
    assert_eq!(view["deposits"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn publishing_a_custom_definition_preserves_mechanics_and_name_gates_the_pin(db: PgPool) {
    let table = Table::new(db).await;
    let input = json!({
        "name":"Sigillo marcatore privato",
        "description":"Descrizione marcatore privato",
        "mechanics":{"kind":"magic-item","data":{"charges":{"maximum":5,"recharge":"dawn"}}},
        "initialCharges":2,
    });
    let grant = |item: &Value| json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":item}});
    let owner = table.ok(&table.dm, &table.first, grant(&input)).await;
    let row = table.view(&table.dm, &table.first).await["items"][0].clone();
    assert_eq!(row["id"], owner["itemId"]);
    let published = table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"saveDefinition",
        "itemId":row["id"],"expectedItemRevision":row["revision"]}),
        )
        .await;
    let pinned = published["reference"].clone();
    let mechanics: Value = sqlx::query_scalar(
        "SELECT entry->'data' FROM grimoria.catalog_entries WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(Uuid::parse_str(pinned["releaseId"].as_str().unwrap()).unwrap())
    .bind(pinned["entryId"].as_str().unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(mechanics["charges"]["maximum"], 5);
    assert_eq!(
        table.view(&table.first, &table.first).await["items"][0]["gear"]["charges"]["current"],
        2
    );
    let mut reference = pinned.clone();
    reference.as_object_mut().unwrap().remove("releaseId");
    let received = table
        .ok(
            &table.other_dm,
            &table.second,
            grant(&json!({"reference":reference})),
        )
        .await;
    let dm_view = table.view(&table.dm, &table.second).await;
    let managed = dm_view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == received["itemId"])
        .unwrap();
    let properties = managed["properties"].as_array().unwrap();
    let name = &properties.iter().find(|p| p["field"] == "name").unwrap()["id"];
    let catalog = &properties
        .iter()
        .find(|p| p["field"] == "reference")
        .unwrap()["id"];
    let target = table.token(&table.second).await;
    let reveal = |property: &Value| {
        json!({"kind":"revealProperty","itemId":managed["id"],
        "expectedItemRevision":managed["revision"],"propertyId":property,"recipientId":target,"revealed":true})
    };
    table
        .ok(&table.other_dm, &table.second, reveal(catalog))
        .await;
    let owner_view = table.view(&table.second, &table.second).await;
    assert!(
        !owner_view
            .to_string()
            .contains(pinned["entryId"].as_str().unwrap())
    );
    assert!(!owner_view.to_string().contains("marcatore privato"));
    table.ok(&table.dm, &table.second, reveal(name)).await;
    let owner_view = table.view(&table.second, &table.second).await;
    assert_eq!(owner_view["items"][0]["name"], "Sigillo marcatore privato");
    assert_eq!(
        owner_view["items"][0]["reference"]["entryId"],
        pinned["entryId"]
    );
    assert!(
        !owner_view
            .to_string()
            .contains("Descrizione marcatore privato")
    );
    assert!(owner_view["items"][0].get("gear").is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn policy_enrollment_and_session_reauthorize_before_applying_a_command(db: PgPool) {
    let table = Table::new(db).await;
    sqlx::query(
        "INSERT INTO grimoria.game_campaign_policies
         (campaign_id,revision,outside_session,current_hp,profile,details)
         VALUES ($1,1,false,true,true,$2)",
    )
    .bind(table.campaign)
    .bind(json!({"inventory":{"wallet":false}}))
    .execute(&table.db)
    .await
    .unwrap();
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["capabilities"]["wallet"], false);
    let operation =
        json!({"kind":"walletEntry","direction":"debit","coins":{"gp":1},"reason":"Uscita"});
    let input = Table::from_view(&view, operation.clone());
    assert_eq!(
        table
            .submit(&table.first, &table.first, input, false)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    sqlx::query(
        "INSERT INTO grimoria.game_character_policies
         (campaign_id,character_id,revision,details) VALUES ($1,$2,1,$3)",
    )
    .bind(table.campaign)
    .bind(table.first.character)
    .bind(json!({"inventory":{"wallet":true}}))
    .execute(&table.db)
    .await
    .unwrap();
    assert_eq!(
        table.view(&table.first, &table.first).await["capabilities"]["wallet"],
        true
    );
    let credit = table
        .intent(
            &table.first,
            &table.first,
            json!({"kind":"walletEntry",
        "direction":"credit","coins":{"gp":1},"reason":"Entrata"}),
        )
        .await;
    assert_eq!(
        table
            .submit(&table.first, &table.first, credit, false)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let before_rejoin = table
        .intent(&table.first, &table.first, operation.clone())
        .await;
    sqlx::query("UPDATE grimoria.memberships SET joined_at=clock_timestamp() WHERE campaign_id=$1 AND account_id=$2")
        .bind(table.campaign).bind(table.first.account).execute(&table.db).await.unwrap();
    assert_eq!(
        table
            .submit(&table.first, &table.first, before_rejoin, false)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let before_session = table.intent(&table.first, &table.first, operation).await;
    sqlx::query("UPDATE grimoria.game_sessions SET ended_at=clock_timestamp(),ended_by=$2 WHERE campaign_id=$1")
        .bind(table.campaign).bind(table.dm.account).execute(&table.db).await.unwrap();
    assert_eq!(
        table
            .submit(&table.first, &table.first, before_session, false)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let view = table.view(&table.first, &table.first).await;
    assert_eq!(view["wallet"]["gp"], 100);
    assert_eq!(view["ledger"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn last_charge_can_recover_from_a_second_physical_roll(db: PgPool) {
    let table = Table::new(db).await;
    let owner = &table.first;
    let item = table.ok(&table.dm, owner, json!({
        "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":{
            "name":"Cilindro d’ambra","initialCharges":1,"mechanics":{"kind":"magic-item","data":{"charges":{
                "maximum":3,"recharge":"dawn","recoveryRoll":{"count":4,"sides":6,"bonus":2},
                "lastUse":{"effect":"recoverCharges","roll":{"sides":20,"equals":20},"recoveryRoll":{"count":1,"sides":12,"bonus":1}}
            }}}
        }}
    })).await["itemId"].clone();
    table
        .ok(owner, owner, json!({"kind":"useItem","itemId":item}))
        .await;
    let pending = table.view(owner, owner).await;
    assert_eq!(pending["items"][0]["gear"]["charges"]["current"], 0);
    assert_eq!(
        pending["items"][0]["gear"]["lastChargeResolution"]["recovery"],
        json!({"roll":{"count":1,"sides":12,"bonus":1},"trigger":20,"minimum":2,"maximum":13})
    );
    for (roll, recovery) in [(20, None), (20, Some(1)), (20, Some(14)), (19, Some(13))] {
        let intent = table
            .intent(
                owner,
                owner,
                json!({"kind":"resolveLastCharge","itemId":item,
            "physicalTotal":roll,"recoveryTotal":recovery}),
            )
            .await;
        let failure = table.submit(owner, owner, intent, false).await;
        assert_eq!(failure.0, StatusCode::BAD_REQUEST, "{}", failure.1);
    }
    let intent = table
        .intent(
            owner,
            owner,
            json!({"kind":"resolveLastCharge","itemId":item,
        "physicalTotal":20,"recoveryTotal":13}),
        )
        .await;
    let preview = table.submit(owner, owner, intent.clone(), true).await;
    assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
    assert_eq!(
        preview.1["preflight"]["changes"][0]["after"]["charges"]["current"],
        3
    );
    assert_eq!(
        table.view(owner, owner).await["items"][0]["gear"]["charges"]["current"],
        0
    );
    let applied = table.submit(owner, owner, intent.clone(), false).await;
    assert_eq!(applied.0, StatusCode::OK, "{}", applied.1);
    assert_eq!(table.submit(owner, owner, intent, false).await, applied);
    let view = table.view(owner, owner).await;
    assert_eq!(view["items"][0]["id"], item);
    assert_eq!(view["items"][0]["gear"]["charges"]["current"], 3);
    assert!(view["items"][0]["gear"]["lastChargeResolution"].is_null());
}

#[path = "inventory/spellbook.rs"]
mod spellbook;
#[path = "inventory/spellbook_recording.rs"]
mod spellbook_recording;

#[path = "inventory/depletion.rs"]
mod depletion;

#[path = "inventory/timed_items.rs"]
mod timed_items;
#[path = "inventory/weapon_profiles.rs"]
mod weapon_profiles;

#[path = "inventory/charge_presence.rs"]
mod charge_presence;

#[path = "inventory/fixed_package.rs"]
mod fixed_package;
