use super::*;
#[cfg(feature = "private-corpus-qa")]
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileCase {
    reference: Value,
    sides: u8,
    damage_type: String,
    #[serde(default)]
    damage_bonus: i32,
    #[serde(default)]
    base_damage_type: Option<String>,
    #[serde(default)]
    alternate_sides: Option<u8>,
    #[serde(default)]
    properties: Vec<String>,
    #[serde(default)]
    range: Option<[u16; 2]>,
    #[serde(default)]
    focus: bool,
    #[serde(default)]
    shield: Option<Value>,
    #[cfg(feature = "private-corpus-qa")]
    focus_cast: Option<FocusCast>,
}

#[cfg(feature = "private-corpus-qa")]
#[derive(Deserialize)]
struct FocusCast {
    class: Value,
    spell: Value,
}

pub(super) async fn install(table: &Table, pack: Value) -> (StatusCode, Value) {
    let response = table
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/admin/catalog/install")
                .method(Method::POST)
                .header(header::COOKIE, &table.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(pack.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn authorize(table: &Table) {
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.account)
        .execute(&table.db)
        .await
        .unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(
            json!({"abilityScores":{"strength":16,"dexterity":14,"constitution":14,
        "intelligence":10,"wisdom":10,"charisma":10}}),
        )
        .execute(&table.db)
        .await
        .unwrap();
}

pub(super) async fn adopt(table: &Table, releases: Vec<Value>) {
    let (status, result) = table
        .request(
            &table.dm,
            Method::PUT,
            "catalog/lock",
            json!({"ruleset":"2024","releaseIds":releases,"expectedReleaseIds":[]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
}

pub(super) async fn grant(table: &Table, reference: &Value) -> Value {
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"assign","reward":{"kind":"grantItem",
        "distribution":"each","quantity":1,"item":{"reference":reference}}}),
        )
        .await["itemId"]
        .clone()
}

pub(super) fn row<'a>(view: &'a Value, item: &Value) -> &'a Value {
    view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *item)
        .unwrap()
}

fn assert_damage(option: &Value, sides: u8, bonus: i32, damage_type: &str) {
    let ability = option["abilityModifier"]
        .as_i64()
        .unwrap_or_else(|| panic!("missing ability modifier for {damage_type} d{sides}"));
    let modifier = ability + i64::from(bonus);
    let formula = if modifier == 0 {
        format!("1d{sides}")
    } else {
        format!("1d{sides}{modifier:+}")
    };
    assert_eq!(
        option["damage"],
        json!([{"formula":formula,"damageType":damage_type}])
    );
}

#[cfg(feature = "private-corpus-qa")]
async fn check_focus_cast(table: &Table, cast: &FocusCast, item: &Value) {
    for pin in [&cast.class, &cast.spell] {
        let inserted = sqlx::query(
            "INSERT INTO grimoria.catalog_references
             (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
             SELECT $1,$2,$3,$4,'character-test',release_id,entry_id,revision
             FROM grimoria.catalog_entry_details
             WHERE pack_id=$5 AND version=$6 AND entry_id=$7 AND revision=$8",
        )
        .bind(Uuid::new_v4())
        .bind(table.campaign)
        .bind(table.first.account)
        .bind(table.first.character)
        .bind(pin["packId"].as_str().unwrap())
        .bind(pin["packVersion"].as_str().unwrap())
        .bind(pin["entryId"].as_str().unwrap())
        .bind(i32::try_from(pin["revision"].as_i64().unwrap()).unwrap())
        .execute(&table.db)
        .await
        .unwrap();
        assert_eq!(inserted.rows_affected(), 1);
    }
    let source: grimoria_compendium::builder::EntryRef =
        serde_json::from_value(cast.class.clone()).unwrap();
    let track = format!("{}/spells-prepared", source.key());
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2, evaluation=$3, state=state || $4 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(json!({"classes":[cast.class]}))
        .bind(json!({"spellSelectionTracks":{(track):[cast.spell]}}))
        .bind(json!({"resources":[{"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"maximum":1,"current":1}]}))
        .execute(&table.db)
        .await
        .unwrap();
    for equipped in [true, false] {
        let (status, options) = table
            .request(
                &table.first,
                Method::POST,
                &format!("characters/{}/magic/options", table.first.character),
                json!({"spell":cast.spell}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{options}");
        let slot = options["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["mode"] == "slot" && row["source"] == cast.class)
            .expect("a prepared spell must have an option for its class slot");
        assert!(slot["components"]["material"].is_object());
        assert_eq!(
            slot["focuses"]
                .as_array()
                .unwrap()
                .iter()
                .any(|candidate| candidate["id"] == *item),
            equipped,
        );
        if equipped {
            table
                .ok(
                    &table.dm,
                    &table.first,
                    json!({"kind":"equip","itemId":item,"equipped":false}),
                )
                .await;
        }
    }
}

async fn check(table: &Table, profile: ProfileCase, suppress: bool) {
    let reference: grimoria_compendium::builder::EntryRef =
        serde_json::from_value(profile.reference.clone()).unwrap();
    let training = grimoria_compendium::builder::Proficiency {
        key: reference.entry_id.clone(),
        entry: Some(reference),
        sources: Vec::new(),
        expertise_sources: Vec::new(),
    };
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(json!({"stats":{"proficiencies":[training]}}))
        .execute(&table.db)
        .await
        .unwrap();
    let item = grant(table, &profile.reference).await;
    let before = table.view(&table.dm, &table.first).await;
    let gear = &row(&before, &item)["gear"];
    assert_eq!(gear["kind"], "weapon");
    let attunes = gear["requiresAttunement"] == true;
    if attunes {
        if let Some(base_damage) = &profile.base_damage_type {
            assert_eq!(gear["weapon"]["damage"][0]["damageType"], *base_damage);
        } else {
            assert_eq!(gear["weapon"]["damage"], json!([]));
        }
        table
            .ok(
                &table.dm,
                &table.first,
                json!({"kind":"attune","itemId":item,"attuned":true,
            "overrideReason":"Prova in una campagna isolata"}),
            )
            .await;
    }
    let stowed = table.view(&table.dm, &table.first).await;
    let stowed_weapon = &row(&stowed, &item)["gear"]["weapon"];
    if let Some(base_damage) = &profile.base_damage_type {
        assert_eq!(stowed_weapon["damage"][0]["damageType"], *base_damage);
    } else if profile.focus {
        assert_damage(
            &stowed_weapon["options"][0],
            profile.sides,
            0,
            &profile.damage_type,
        );
    } else {
        assert_eq!(stowed_weapon["options"], json!([]));
    }
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        )
        .await;
    let active = table.view(&table.dm, &table.first).await;
    let weapon = &row(&active, &item)["gear"]["weapon"];
    assert_damage(
        &weapon["options"][0],
        profile.sides,
        profile.damage_bonus,
        &profile.damage_type,
    );
    assert_eq!(weapon["proficient"], true);
    assert_eq!(
        weapon["attackBonus"].as_i64(),
        weapon["options"][0]["abilityModifier"]
            .as_i64()
            .map(|modifier| modifier + 2 + i64::from(profile.damage_bonus)),
    );
    let (status, runtime) = table
        .request(
            &table.dm,
            Method::GET,
            &format!("characters/{}/runtime", table.first.character),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{runtime}");
    let favorite = runtime["eligibleFavorites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|favorite| favorite["itemId"] == item)
        .expect("an equipped weapon is available as a favorite");
    assert_eq!(favorite["damage"], weapon["damage"]);
    assert_eq!(favorite["attackBonus"], weapon["attackBonus"]);
    assert_eq!(
        weapon["properties"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["reference"]["entryId"].as_str().unwrap())
            .collect::<Vec<_>>(),
        profile.properties,
    );
    if let Some([short, long]) = profile.range {
        assert_eq!(weapon["rangeFeet"], short);
        assert_eq!(weapon["longRangeFeet"], long);
    }
    if let Some(sides) = profile.alternate_sides {
        let option = weapon["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["grip"] == "twoHands")
            .unwrap();
        assert_damage(
            option,
            sides,
            profile.damage_bonus,
            profile
                .base_damage_type
                .as_deref()
                .unwrap_or(&profile.damage_type),
        );
        assert_eq!(option["available"], true);
    }
    if profile.focus {
        let mechanics: Value = sqlx::query_scalar(
            "SELECT definition->'mechanics' FROM grimoria.inventory_items WHERE id=$1",
        )
        .bind(Uuid::parse_str(item.as_str().unwrap()).unwrap())
        .fetch_one(&table.db)
        .await
        .unwrap();
        assert!(grimoria_compendium::semantic::casting_implement(&mechanics));
    }
    if let Some(shield) = profile.shield {
        let shield = grant(table, &shield).await;
        table
            .ok(
                &table.dm,
                &table.first,
                json!({"kind":"equip","itemId":shield,"equipped":true,
            "overrideReason":"Verifica del vincolo sulle mani con scudo"}),
            )
            .await;
        let constrained = table.view(&table.dm, &table.first).await;
        let options = row(&constrained, &item)["gear"]["weapon"]["options"]
            .as_array()
            .unwrap();
        let grip = if profile.alternate_sides.is_some() {
            "twoHands"
        } else {
            "normal"
        };
        assert!(
            options
                .iter()
                .any(|op| op["grip"] == grip && op["available"] == false)
        );
        table
            .ok(
                &table.dm,
                &table.first,
                json!({"kind":"equip","itemId":shield,"equipped":false}),
            )
            .await;
    }
    if suppress {
        sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
            .bind(table.first.character)
            .bind(json!({"magicSuppression":{"items":{(item.as_str().unwrap()):[Uuid::new_v4()]}}}))
            .execute(&table.db)
            .await
            .unwrap();
        let suppressed = table.view(&table.dm, &table.first).await;
        let weapon = &row(&suppressed, &item)["gear"]["weapon"];
        if let Some(base_damage) = &profile.base_damage_type {
            assert_eq!(weapon["damage"][0]["damageType"], *base_damage);
        } else if profile.focus {
            assert_damage(
                &weapon["options"][0],
                profile.sides,
                0,
                &profile.damage_type,
            );
        } else {
            assert_eq!(weapon["options"], json!([]));
        }
        sqlx::query("UPDATE grimoria.character_sheets SET state=state - 'magicSuppression' WHERE character_id=$1")
            .bind(table.first.character).execute(&table.db).await.unwrap();
    }
    #[cfg(feature = "private-corpus-qa")]
    if let Some(cast) = &profile.focus_cast {
        check_focus_cast(table, cast, &item).await;
        return;
    }
    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"equip","itemId":item,"equipped":false}),
        )
        .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn homebrew_weapon_profiles_resolve_pins_and_preserve_mundane_fallback(db: PgPool) {
    let table = Table::new(db).await;
    authorize(&table).await;
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/balanced-weapon.json"
    ))
    .unwrap();
    let entries = pack["entries"].as_array_mut().unwrap();
    let target = "damage-type.balance.arc";
    entries.push(json!({"id":target,"kind":"damage-type","source":"balance","revision":1,
        "visibility":"public","translations":{"en":{"name":"Arc","description":"Synthetic damage."}},
        "data":{},"relations":[]}));
    let damage = json!([{"dice":{"count":1,"sides":10},"type":{"target":target}}]);
    let intrinsic = "magic-item.balance.arc-projector";
    let based = "magic-item.balance.arc-blade";
    let variants = [
        (
            intrinsic,
            json!({"weaponProfile":{"version":1,"mode":"ranged","category":"martial",
            "damage":damage,"rangeFeet":40,"longRangeFeet":120,"properties":[]}}),
        ),
        (
            based,
            json!({"base":{"target":"weapon.balance.practice-blade"},"attunement":true,
            "modifiers":[{"stat":"attack","operation":"add","value":2},
                {"stat":"damage","operation":"add","value":2}],
            "weaponProfile":{"version":1,"damage":damage}}),
        ),
    ];
    for (id, data) in variants {
        entries.push(json!({"id":id,"kind":"magic-item","source":"balance","revision":1,
            "visibility":"public","translations":{"en":{"name":id,"description":"Synthetic example."}},
            "data":data,"relations":[]}));
    }
    let mut invalid = pack.clone();
    invalid["entries"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()["data"]["base"] = json!({"target":"magic-item.balance.allocation-blade"});
    let (status, problem) = install(&table, invalid).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    let (status, result) = install(&table, pack).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    adopt(&table, vec![result["releaseId"].clone()]).await;
    for (entry, bonus, fallback, range) in [
        (intrinsic, 0, None, Some([40, 120])),
        (based, 2, Some("Cut"), None),
    ] {
        check(&table, ProfileCase {
            reference: json!({"packId":"demo.balance","packVersion":"1.0.0","entryId":entry,"revision":1}),
            sides: 10, damage_type: "Arc".into(), damage_bonus: bonus,
            base_damage_type: fallback.map(str::to_owned), alternate_sides: None, properties: vec![],
                range, focus:false, shield:None,
                #[cfg(feature = "private-corpus-qa")]
                focus_cast: None,
        }, true).await;
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bracers_use_the_pinned_bow_source_in_inventory_and_favorites(db: PgPool) {
    let table = Table::new(db).await;
    authorize(&table).await;
    let mut pack = json!({
        "manifest":{"schemaVersion":1,"id":"homebrew.atelier","version":"1.0.0","name":"Atelier",
            "languages":["en"],"dependencies":[],"sources":[
                {"id":"atelier","name":"Atelier","family":"test","edition":"system"},
                {"id":"phb-2024","name":"Synthetic label","family":"test","edition":"system"}
            ]},
        "entries":[
            {"id":"damage-type.atelier.cut","kind":"damage-type","source":"atelier","revision":1,
                "visibility":"public","translations":{"en":{"name":"Cut","description":"Synthetic damage."}},
                "data":{},"relations":[]},
            {"id":"magic-item.atelier.rangers-cuffs","kind":"magic-item","source":"atelier","revision":1,
                "visibility":"public","translations":{"en":{"name":"Ranger Cuffs","description":"Synthetic training."}},
                "data":{"attunement":true,"rules":{"version":1,"trigger":"itemPassive",
                    "requires":{"op":"all","terms":[
                        {"op":"itemState","state":"equipped"},{"op":"itemState","state":"attuned"},
                        {"op":"attackWeaponTag","tag":"grimoria:weapon/bow"}
                    ]},"contributions":[
                        {"stat":"weapon.damage","operation":"add","value":{"op":"constant","value":2}},
                        {"stat":"weapon.proficiency","operation":"grant"}
                    ]}},"relations":[]}
        ]
    });
    let untagged = "weapon.phb-2024.longbow";
    let tagged = "weapon.atelier.stage-bow";
    for (id, source, tags) in [
        (untagged, "phb-2024", json!([])),
        (tagged, "atelier", json!(["grimoria:weapon/bow"])),
    ] {
        pack["entries"].as_array_mut().unwrap().push(json!({
            "id":id,"kind":"weapon","source":source,"revision":1,"visibility":"public",
            "translations":{"en":{"name":"Stage weapon","description":"Synthetic weapon."}},
            "data":{"tags":["r","martial"],"semanticTags":tags,
                "damage":[{"dice":{"count":1,"sides":6},"type":{"target":"damage-type.atelier.cut"}}]},
            "relations":[]
        }));
    }
    let (status, result) = install(&table, pack).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    adopt(&table, vec![result["releaseId"].clone()]).await;
    let reference = |entry| json!({"packId":"homebrew.atelier","packVersion":"1.0.0","entryId":entry,"revision":1});
    let mut previous_base = reference(untagged);
    previous_base["packId"] = json!("official.phb-2024");
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(table.first.character)
        .bind(json!({"stats":{"proficiencies":[{
            "key":untagged,"entry":previous_base,"sources":[]
        }]}}))
        .execute(&table.db)
        .await
        .unwrap();
    let untagged = grant(&table, &reference(untagged)).await;
    let tagged = grant(&table, &reference(tagged)).await;
    let bracers = grant(&table, &reference("magic-item.atelier.rangers-cuffs")).await;
    for item in [&untagged, &tagged, &bracers] {
        table
            .ok(
                &table.dm,
                &table.first,
                json!({"kind":"equip","itemId":item,"equipped":true}),
            )
            .await;
    }
    let ordinary = table.view(&table.dm, &table.first).await;
    assert_ne!(
        row(&ordinary, &untagged)["gear"]["weapon"]["proficient"],
        true
    );

    table
        .ok(
            &table.dm,
            &table.first,
            json!({"kind":"attune","itemId":bracers,"attuned":true,
        "overrideReason":"Prova sintetica della fonte della competenza"}),
        )
        .await;
    let enhanced = table.view(&table.dm, &table.first).await;
    assert_eq!(
        row(&enhanced, &untagged)["gear"]["weapon"],
        row(&ordinary, &untagged)["gear"]["weapon"]
    );
    let eligible = &row(&enhanced, &tagged)["gear"]["weapon"];
    assert_eq!(eligible["proficient"], true);
    assert_damage(&eligible["options"][0], 6, 2, "Cut");

    let (status, runtime) = table
        .request(
            &table.dm,
            Method::GET,
            &format!("characters/{}/runtime", table.first.character),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{runtime}");
    for item in [&untagged, &tagged] {
        let gear = &row(&enhanced, item)["gear"]["weapon"];
        let favorite = runtime["eligibleFavorites"]
            .as_array()
            .unwrap()
            .iter()
            .find(|candidate| candidate["itemId"] == *item)
            .unwrap();
        assert_eq!(favorite["damage"], gear["damage"]);
        assert_eq!(favorite["attackBonus"], gear["attackBonus"]);
    }
}

#[cfg(feature = "private-corpus-qa")]
async fn review_source(db: PgPool, family: &str) {
    #[derive(Deserialize)]
    struct Fixture {
        archives: Vec<std::path::PathBuf>,
        cases: Vec<ProfileCase>,
    }
    let path =
        std::env::var("GRIMORIA_WEAPON_SOURCE_FIXTURE").expect("reviewed private fixture path");
    let document: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let fixture: Fixture = serde_json::from_value(document[family].clone()).unwrap();
    let table = Table::new(db).await;
    authorize(&table).await;
    let mut releases = Vec::new();
    for path in fixture.archives {
        let bytes = std::fs::read(&path).unwrap();
        let (status, result) =
            install(&table, json!({"archiveBase64":STANDARD.encode(bytes)})).await;
        assert_eq!(status, StatusCode::OK, "{}: {result}", path.display());
        releases.push(result["releaseId"].clone());
    }
    adopt(&table, releases).await;
    for case in fixture.cases {
        println!("Checking {}", case.reference["entryId"]);
        check(&table, case, true).await;
    }
}

#[cfg(feature = "private-corpus-qa")]
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL and GRIMORIA_WEAPON_SOURCE_FIXTURE with the reviewed official archives"]
async fn reviewed_weapon_profiles_resolve_through_inventory(db: PgPool) {
    review_source(db, "bgg").await;
}

#[cfg(feature = "private-corpus-qa")]
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL and GRIMORIA_WEAPON_SOURCE_FIXTURE with the reviewed official archives"]
async fn reviewed_weapon_profiles_keep_both_focus_functions(db: PgPool) {
    review_source(db, "focus").await;
}
