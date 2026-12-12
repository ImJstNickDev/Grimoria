use super::combat::{apply, command, send, snapshot};
use super::combat_bound_calls::checked;
use super::combat_scene_branches::{campaign, select_lock};
use super::*;

const SOURCE: &str = "lore.paper-tides.ferry-crossing";
const PROVIDER: &str = "vehicle.paper-vessels.paper-ferry";

async fn reject(f: &Fixture, actor: &Member, kind: &str, payload: Value, status: StatusCode) {
    let state = snapshot(f, actor).await;
    let response = checked(
        send(f, actor, &command(&state, kind, payload)).await,
        status,
    )
    .await;
    assert_ne!(
        response["error"]["message"], "API route not found",
        "{kind}"
    );
    assert_eq!(
        snapshot(f, actor).await,
        state,
        "Rejected {kind} mutated the encounter"
    );
}

fn choose(source: &Value, scene: &str) -> Value {
    json!({"source":source,"sceneId":scene,"branchId":"introduce"})
}

fn target(id: &Value, weapon: bool) -> Value {
    let component = if weapon {
        json!({"kind":"siegeWeapon","weaponId":"deck-bolt"})
    } else {
        json!({"kind":"hull"})
    };
    json!({"vehicleId":id,"component":component})
}

fn operate(id: &Value, crew: u32, operation: Value) -> Value {
    json!({"vehicleId":id,"weaponId":"deck-bolt","availableCrew":crew,"actionAttested":true,"operation":operation})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn exact_vehicle_branch_uses_private_hull_and_physical_weapon_state(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/vehicle-scene.fixture.json"
    ))
    .unwrap();
    pack["manifest"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"paper-vessels","name":"Paper Vessels","edition":"2014","family":"test",
        }));
    pack["entries"][1]["source"] = json!("paper-vessels");
    pack["entries"][1]["id"] = json!(PROVIDER);
    for branch in ["north-berth", "south-berth"] {
        pack["entries"][2]["data"]["encounterScenes"][branch]["branches"]["introduce"]["vehicle"]
            ["target"] = json!(PROVIDER);
    }
    let installed = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(pack),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let release = &installed["releaseId"];
    select_lock(&f, json!([release])).await;
    checked(
        campaign(&f, &f.dm, Method::POST, "/sessions", Some(json!({}))).await,
        StatusCode::OK,
    )
    .await;
    let opened = apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Paper crossing","mode":"public","characters":[f.players[0].character]}),
    )
    .await;
    let encounter = opened["id"].as_str().unwrap();
    let source = json!({"releaseId":release,"entryId":SOURCE,"revision":3});
    let provider = json!({"releaseId":release,"entryId":PROVIDER,"revision":2});
    let query = format!(
        "releaseId={}&entryId={SOURCE}&revision=3",
        release.as_str().unwrap()
    );
    let path = format!("/combat/{encounter}/scene-branches?{query}");
    let options = checked(
        campaign(&f, &f.dm, Method::GET, &path, None).await,
        StatusCode::OK,
    )
    .await;
    let active_options = checked(
        campaign(
            &f,
            &f.dm,
            Method::GET,
            &format!("/combat/scene-branches?{query}"),
            None,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(options, active_options);
    assert_eq!(
        options["branches"],
        json!([
            {"sceneId":"north-berth","branchId":"introduce","quantity":1,"disposition":"enemy","kind":"introduceVehicle"},
            {"sceneId":"south-berth","branchId":"introduce","quantity":1,"disposition":null,"kind":"introduceVehicle"}
        ])
    );
    assert!(!options.to_string().contains(PROVIDER));
    checked(
        campaign(&f, &f.players[0], Method::GET, &path, None).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let untouched = snapshot(&f, &f.dm).await;
    assert!(untouched["active"]["vehicles"].is_null());
    reject(
        &f,
        &f.players[0],
        "chooseSceneBranch",
        choose(&source, "north-berth"),
        StatusCode::FORBIDDEN,
    )
    .await;
    reject(
        &f,
        &f.dm,
        "chooseSceneBranch",
        choose(&source, "south-berth"),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let mut stale = choose(&source, "north-berth");
    stale["source"]["revision"] = json!(2);
    reject(&f, &f.dm, "chooseSceneBranch", stale, StatusCode::NOT_FOUND).await;
    let mut forged = choose(&source, "north-berth");
    forged["hull"] = json!({"hitPoints":700});
    reject(
        &f,
        &f.dm,
        "chooseSceneBranch",
        forged,
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(snapshot(&f, &f.dm).await, untouched);

    let north = command(
        &untouched,
        "chooseSceneBranch",
        choose(&source, "north-berth"),
    );
    let first = checked(send(&f, &f.dm, &north).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(&f, &f.dm, &north).await, StatusCode::OK).await,
        first
    );
    let mut south = choose(&source, "south-berth");
    south["disposition"] = json!("ally");
    apply(&f, &f.dm, "chooseSceneBranch", south).await;
    let initial = snapshot(&f, &f.dm).await;
    let active = &initial["active"];
    assert_eq!(active["participants"].as_array().unwrap().len(), 1);
    assert_eq!(active["vehicles"].as_array().unwrap().len(), 2);
    let attacker = &active["vehicles"][0]["id"];
    let defender = &active["vehicles"][1]["id"];
    assert_ne!(attacker, defender);
    assert_eq!(active["sceneChoices"][0]["vehicleIds"], json!([attacker]));
    assert_eq!(active["sceneChoices"][0]["participantIds"], json!([]));
    for vehicle in active["vehicles"].as_array().unwrap() {
        assert_eq!(vehicle["origin"]["source"], source);
        assert_eq!(vehicle["origin"]["provider"], provider);
        assert_eq!(
            vehicle["profile"]["hull"],
            json!({"armorClass":14,"hitPoints":70,"damageThreshold":12})
        );
        assert_eq!(vehicle["hullHp"], 70);
        assert_eq!(vehicle["weapons"]["deck-bolt"]["hp"], 9);
    }
    let details = checked(
        campaign(
            &f,
            &f.dm,
            Method::GET,
            &format!("/combat/{encounter}"),
            None,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(details["vehicles"], active["vehicles"]);
    let player = snapshot(&f, &f.players[0]).await;
    assert!(player["active"]["vehicles"].is_null());
    assert!(player["active"]["sceneChoices"].is_null());
    assert!(!player.to_string().contains(PROVIDER));
    reject(
        &f,
        &f.players[0],
        "applyVehicleDamage",
        json!({"target":target(defender,false),"parts":[{"amount":12,"type":"generic"}]}),
        StatusCode::FORBIDDEN,
    )
    .await;

    for _ in 0..2 {
        apply(
            &f,
            &f.dm,
            "applyVehicleDamage",
            json!({"target":target(defender,false),"parts":[{"amount":11,"type":"generic"}]}),
        )
        .await;
    }
    assert_eq!(
        snapshot(&f, &f.dm).await["active"]["vehicles"][1]["hullHp"],
        70
    );
    apply(&f,&f.dm,"applyVehicleDamage",json!({"target":target(defender,false),"parts":[{"amount":6,"type":"piercing"},{"amount":6,"type":"force"}]})).await;
    apply(
        &f,
        &f.dm,
        "applyVehicleDamage",
        json!({"target":target(defender,true),"parts":[{"amount":2,"type":"generic"}]}),
    )
    .await;
    let damaged = snapshot(&f, &f.dm).await;
    assert_eq!(damaged["active"]["vehicles"][1]["hullHp"], 58);
    assert_eq!(
        damaged["active"]["vehicles"][1]["weapons"]["deck-bolt"]["hp"],
        7
    );

    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"aim","target":target(defender,false)}),
        ),
        StatusCode::CONFLICT,
    )
    .await;
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(attacker, 1, json!({"kind":"load"})),
        StatusCode::CONFLICT,
    )
    .await;
    let mut no_action = operate(attacker, 2, json!({"kind":"load"}));
    no_action["actionAttested"] = json!(false);
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        no_action,
        StatusCode::CONFLICT,
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(attacker, 2, json!({"kind":"load"})),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"aim","target":target(defender,false)}),
        ),
    )
    .await;
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":81,"attackDice":[11],"damageTotal":12}),
        ),
        StatusCode::BAD_REQUEST,
    )
    .await;
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":80,"attackDice":[11],"damageTotal":12}),
        ),
        StatusCode::BAD_REQUEST,
    )
    .await;
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":40,"attackDice":[11],"damageTotal":17}),
        ),
        StatusCode::BAD_REQUEST,
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":40,"attackDice":[11],"damageTotal":13}),
        ),
    )
    .await;
    let hit = snapshot(&f, &f.dm).await;
    assert_eq!(hit["active"]["vehicles"][1]["hullHp"], 45);
    assert_eq!(
        hit["active"]["vehicles"][0]["weapons"]["deck-bolt"]["preparation"],
        json!({"stage":"empty"})
    );
    assert_eq!(hit["active"]["vehicles"][0]["hullHp"], 70);

    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(attacker, 2, json!({"kind":"load"})),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"aim","target":target(defender,true)}),
        ),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":80,"attackDice":[20,1]}),
        ),
    )
    .await;
    let miss = snapshot(&f, &f.dm).await;
    assert_eq!(
        miss["active"]["vehicles"][1]["weapons"]["deck-bolt"]["hp"],
        7
    );
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(attacker, 2, json!({"kind":"load"})),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"aim","target":target(defender,true)}),
        ),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(
            attacker,
            2,
            json!({"kind":"fire","distanceFeet":5,"attackDice":[20],"damageTotal":20}),
        ),
    )
    .await;
    let destroyed = snapshot(&f, &f.dm).await;
    assert_eq!(
        destroyed["active"]["vehicles"][1]["weapons"]["deck-bolt"]["hp"],
        0
    );
    assert_eq!(destroyed["active"]["vehicles"][1]["hullHp"], 45);
    reject(
        &f,
        &f.dm,
        "operateSiegeWeapon",
        operate(defender, 2, json!({"kind":"load"})),
        StatusCode::CONFLICT,
    )
    .await;
    select_lock(&f, json!([])).await;
    reject(
        &f,
        &f.dm,
        "applyVehicleDamage",
        json!({"target":target(defender,false),"parts":[{"amount":12,"type":"generic"}]}),
        StatusCode::NOT_FOUND,
    )
    .await;
}
