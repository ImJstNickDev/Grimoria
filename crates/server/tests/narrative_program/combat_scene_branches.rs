use super::combat::{apply, command, send, snapshot};
use super::combat_bound_calls::checked;
use super::*;

const SOURCE: &str = "lore.paper-scenes.field-notes";
const HIDDEN: &str = "creature.paper-wilds.folded-guardian";
const AVAILABLE: &str = "creature.paper-scenes.paper-companion";

fn entry(id: &str, kind: &str, name: &str, data: Value) -> Value {
    json!({
        "id":id, "kind":kind, "source":"paper-scenes", "revision":1, "visibility":"public",
        "translations":{"en":{"name":name,"description":"A synthetic entry."}},
        "data":data, "relations":[],
    })
}

fn creature(id: &str, hp: u8, ac: u8) -> Value {
    entry(
        id,
        "creature",
        "Paper Figure",
        json!({"statBlock":{
            "size":"small","type":"construct","armorClass":ac,"hitPoints":hp,
            "movement":[{"mode":"walk","feet":20}],
        }}),
    )
}

pub(super) async fn campaign(
    fixture: &Fixture,
    actor: &Member,
    method: Method,
    path: &str,
    input: Option<Value>,
) -> Response {
    call(
        &fixture.app,
        actor,
        method,
        &format!("{}{path}", fixture.base),
        input,
    )
    .await
}

pub(super) async fn select_lock(fixture: &Fixture, releases: Value) {
    checked(
        campaign(
            fixture,
            &fixture.dm,
            Method::PUT,
            "/catalog/lock",
            Some(json!({"ruleset":"2024","releaseIds":releases})),
        )
        .await,
        StatusCode::OK,
    )
    .await;
}

async fn install(f: &Fixture, pack: Value) -> Value {
    checked(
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
    .await["releaseId"]
        .clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_scene_groups_commit_all_slots_and_exclude_the_alternative(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let keeper = "creature.paper-scenes.paper-keeper";
    let shade = "creature.paper-scenes.paper-shade";
    let mut guardian_entry = creature(HIDDEN, 13, 9);
    guardian_entry["source"] = json!("paper-wilds");
    guardian_entry["availability"] = json!("operational");
    let dependency_pack = json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.paper-wilds","name":"Paper Wilds",
         "version":"1.0.0","sources":[{"id":"paper-wilds","name":"Paper Wilds","edition":"2014","family":"test"}],
         "languages":["en"],"dependencies":[]},
        "entries":[guardian_entry],
    });
    let dependency = install(&f, dependency_pack.clone()).await;
    let mut newer = dependency_pack;
    newer["manifest"]["version"] = json!("1.1.0");
    newer["entries"][0]["revision"] = json!(2);
    newer["entries"][0]["data"]["statBlock"]["hitPoints"] = json!(19);
    let newer_dependency = install(&f, newer).await;
    let mut keeper_entry = creature(keeper, 4, 10);
    keeper_entry["translations"]["en"]["name"] = json!("Paper Figure 1");
    let mut unsupported = creature(shade, 12, 9);
    let stats = unsupported["data"]["statBlock"].as_object_mut().unwrap();
    stats.remove("armorClass");
    stats.insert(
        "armorClassFormula".into(),
        json!({"base":11,"input":{"kind":"castLevel"}}),
    );
    let rolled = |target, count, sides| {
        json!({"statBlock":{"target":target},
        "quantityDice":{"count":count,"sides":sides}})
    };
    let first_slot = rolled(AVAILABLE, 2, 4);
    let release = install(&f, json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.paper-scenes","name":"Paper Scenes",
         "version":"1.0.0","sources":[{"id":"paper-scenes","name":"Paper Scenes","edition":"2024","family":"test"}],
         "languages":["en"],"dependencies":[{"id":"synthetic.paper-wilds","version":"1.0.0"}]},
        "entries":[
            entry(SOURCE,"lore","Field Notes",json!({"encounterScenes":{
                "in-the-yard":{"version":1,"branches":{
                    "arrivals":{"kind":"introduceCreatures","disposition":"enemy","slots":{
                        "companion":first_slot, "guardian":rolled(HIDDEN, 1, 3),
                    }},
                    "patrol":{"kind":"introduceCreatures","disposition":"enemy","slots":{
                        "companion":first_slot, "keeper":{"statBlock":{"target":keeper}},
                    }},
                    "spellbound":{"kind":"introduceCreatures","disposition":"neutral","slots":{
                        "companion":first_slot, "shade":{"statBlock":{"target":shade}},
                    }},
                }},
                "repeated-profile":{"version":1,"branches":{
                    "reinforce":{"kind":"introduceCreatures","disposition":"enemy","slots":{
                        "earlier":{"statBlock":{"target":AVAILABLE},"quantity":2},
                        "later":{"statBlock":{"target":AVAILABLE}},
                    }},
                }},
            }})),
            creature(AVAILABLE, 22, 16), keeper_entry, unsupported,
        ],
    })).await;
    select_lock(&f, json!([release, dependency])).await;
    let substitution = checked(
        campaign(
            &f,
            &f.dm,
            Method::PUT,
            "/catalog/lock",
            Some(json!({
                "ruleset":"2024", "releaseIds":[release,newer_dependency],
            })),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    assert!(
        substitution
            .to_string()
            .contains("release richieste come dipendenze")
    );
    checked(
        campaign(&f, &f.dm, Method::POST, "/sessions", Some(json!({}))).await,
        StatusCode::OK,
    )
    .await;
    let first = apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Paper encounter","mode":"public","characters":[f.players[0].character],
            "creatures":[
                {"name":"Paper reserve","kind":"neutral","maxHp":1,"quantity":100},
                {"name":"Paper watch","kind":"neutral","maxHp":1,"quantity":44},
            ],
        }),
    )
    .await;
    let before = snapshot(&f, &f.dm).await;
    assert_eq!(
        before["active"]["participants"].as_array().unwrap().len(),
        145
    );
    let source = json!({"releaseId":release,"entryId":SOURCE,"revision":1});
    let path = format!(
        "/combat/scene-branches?releaseId={}&entryId={SOURCE}&revision=1",
        release.as_str().unwrap(),
    );
    let offered = checked(
        campaign(&f, &f.dm, Method::GET, &path, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        offered["branches"],
        json!([
            {"sceneId":"in-the-yard","branchId":"arrivals","disposition":"enemy","kind":"introduceCreatures",
             "slots":{"companion":{"quantityDice":{"count":2,"sides":4,"bonus":0},"quantityRange":{"min":2,"max":8}},
                      "guardian":{"quantityDice":{"count":1,"sides":3,"bonus":0},"quantityRange":{"min":1,"max":3}}}},
            {"sceneId":"in-the-yard","branchId":"patrol","disposition":"enemy","kind":"introduceCreatures",
             "slots":{"companion":{"quantityDice":{"count":2,"sides":4,"bonus":0},"quantityRange":{"min":2,"max":8}},
                      "keeper":{"quantity":1}}},
            {"sceneId":"repeated-profile","branchId":"reinforce","disposition":"enemy","kind":"introduceCreatures",
             "slots":{"earlier":{"quantity":2},"later":{"quantity":1}}},
        ])
    );
    checked(
        campaign(&f, &f.players[0], Method::GET, &path, None).await,
        StatusCode::NOT_FOUND,
    )
    .await;

    let pick = |branch, totals: Value| {
        json!({"source":source,"sceneId":"in-the-yard","branchId":branch,
                                            "quantityTotals":totals})
    };
    let mut scalar = pick("arrivals", json!({"companion":2, "guardian":1}));
    scalar["quantityTotal"] = json!(3);
    for (input, expected) in [
        (
            pick("arrivals", json!({"companion":2})),
            StatusCode::BAD_REQUEST,
        ),
        (
            pick("arrivals", json!({"companion":2, "guardian":4})),
            StatusCode::BAD_REQUEST,
        ),
        (
            pick("arrivals", json!({"companion":2, "guardian":1, "spare":1})),
            StatusCode::BAD_REQUEST,
        ),
        (
            pick("arrivals", json!({"companion":2, "guardian":1.5})),
            StatusCode::BAD_REQUEST,
        ),
        (
            pick("arrivals", json!({"companion":i64::MAX, "guardian":1})),
            StatusCode::BAD_REQUEST,
        ),
        (
            pick("patrol", json!({"companion":2, "keeper":1})),
            StatusCode::BAD_REQUEST,
        ),
        (scalar, StatusCode::BAD_REQUEST),
        (
            pick("spellbound", json!({"companion":2})),
            StatusCode::NOT_FOUND,
        ),
    ] {
        checked(
            send(&f, &f.dm, &command(&before, "chooseSceneBranch", input)).await,
            expected,
        )
        .await;
    }
    let capacity = checked(
        send(
            &f,
            &f.dm,
            &command(
                &before,
                "chooseSceneBranch",
                pick("arrivals", json!({"companion":4, "guardian":2})),
            ),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert!(capacity.to_string().contains("Limite di 150 partecipanti"));
    let valid = pick("arrivals", json!({"companion":2, "guardian":3}));
    let player = snapshot(&f, &f.players[0]).await;
    checked(
        send(
            &f,
            &f.players[0],
            &command(&player, "chooseSceneBranch", valid.clone()),
        )
        .await,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(snapshot(&f, &f.dm).await["active"], before["active"]);
    let selected = command(&before, "chooseSceneBranch", valid);
    let first_receipt = checked(send(&f, &f.dm, &selected).await, StatusCode::OK).await;
    assert_eq!(
        checked(send(&f, &f.dm, &selected).await, StatusCode::OK).await,
        first_receipt
    );
    let after = snapshot(&f, &f.dm).await;
    let choices = after["active"]["sceneChoices"].as_array().unwrap();
    let participants = after["active"]["participants"].as_array().unwrap();
    assert_eq!(choices.len(), 1);
    assert_eq!(participants.len(), 150);
    let choice = &choices[0];
    assert_eq!(choice["participantIds"].as_array().unwrap().len(), 5);
    assert_eq!(choice["origin"]["source"], source);
    assert!(choice["origin"].get("provider").is_none());
    assert_eq!(choice["slots"][0]["provider"]["releaseId"], release);
    assert_eq!(choice["slots"][1]["provider"]["releaseId"], dependency);
    assert_scene_labels(
        &after,
        choice,
        &[
            "Paper Figure 1",
            "Paper Figure 2",
            "Paper Figure 3",
            "Paper Figure 4",
            "Paper Figure 5",
        ],
    );
    for (slot, (id, provider, count, hp)) in choice["slots"]
        .as_array()
        .unwrap()
        .iter()
        .zip([("companion", AVAILABLE, 2, 22), ("guardian", HIDDEN, 3, 13)])
    {
        assert_eq!(slot["id"], id);
        assert_eq!(slot["provider"]["entryId"], provider);
        assert_eq!(slot["quantityRoll"]["total"], count);
        let members = slot["participantIds"].as_array().unwrap();
        assert_eq!(members.len(), count);
        for id_value in members {
            let member = participants
                .iter()
                .find(|row| row["id"] == *id_value)
                .unwrap();
            assert_eq!(member["sceneOrigin"]["slotId"], id);
            assert_eq!(member["reference"], slot["provider"]);
            assert_eq!(member["maxHp"], hp);
        }
    }
    checked(
        send(
            &f,
            &f.codm,
            &command(
                &snapshot(&f, &f.codm).await,
                "chooseSceneBranch",
                pick("patrol", json!({"companion":2})),
            ),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    let done = checked(
        campaign(&f, &f.dm, Method::GET, &path, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(done["branches"], json!([offered["branches"][2]]));
    let public = snapshot(&f, &f.players[0]).await;
    assert_eq!(
        public["active"]["participants"],
        player["active"]["participants"]
    );
    assert!(!public.to_string().contains("guardian"));

    apply(&f, &f.dm, "conclude", json!({})).await;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Paper patrol","characters":[f.players[0].character],
        }),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "chooseSceneBranch",
        pick("patrol", json!({"companion":2})),
    )
    .await;
    let patrol = snapshot(&f, &f.dm).await;
    let slots = patrol["active"]["sceneChoices"][0]["slots"]
        .as_array()
        .unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1]["provider"]["entryId"], keeper);
    assert_eq!(slots[1]["participantIds"].as_array().unwrap().len(), 1);
    assert!(slots[1].get("quantityRoll").is_none());
    assert_scene_labels(
        &patrol,
        &patrol["active"]["sceneChoices"][0],
        &["Paper Figure 2", "Paper Figure 3", "Paper Figure 1"],
    );
    let guardian = &choice["slots"][1]["participantIds"][0];
    let recall = json!({"sourceEncounterId":first["id"],"participantId":guardian});
    select_lock(&f, json!([dependency])).await;
    let locked_out = snapshot(&f, &f.dm).await;
    checked(
        send(
            &f,
            &f.dm,
            &command(&locked_out, "returnCreature", recall.clone()),
        )
        .await,
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(snapshot(&f, &f.dm).await["active"], locked_out["active"]);
    select_lock(&f, json!([release, dependency])).await;
    apply(&f, &f.dm, "returnCreature", recall).await;
    let returned = snapshot(&f, &f.dm).await["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *guardian)
        .unwrap()
        .clone();
    assert_eq!(returned["sceneOrigin"]["slotId"], "guardian");
    assert_eq!(returned["reference"]["entryId"], HIDDEN);
    assert_eq!(returned["reference"]["releaseId"], dependency);

    apply(&f, &f.dm, "conclude", json!({})).await;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Paper arrivals", "characters":[f.players[0].character],
        }),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "chooseSceneBranch",
        json!({
            "source":source, "sceneId":"repeated-profile", "branchId":"reinforce",
        }),
    )
    .await;
    let repeated = snapshot(&f, &f.dm).await;
    let choice = &repeated["active"]["sceneChoices"][0];
    assert_eq!(
        choice["slots"][0]["provider"],
        choice["slots"][1]["provider"]
    );
    assert_scene_labels(
        &repeated,
        choice,
        &["Paper Figure 1", "Paper Figure 2", "Paper Figure 3"],
    );
}

fn assert_scene_labels(view: &Value, choice: &Value, expected: &[&str]) {
    let active = &view["active"];
    let participants = active["participants"].as_array().unwrap();
    let rows = active["rows"].as_array().unwrap();
    let ids = choice["participantIds"].as_array().unwrap();
    assert_eq!(ids.len(), expected.len());
    for (id, label) in ids.iter().zip(expected) {
        let participant = participants.iter().find(|row| row["id"] == *id).unwrap();
        let row = rows
            .iter()
            .find(|r| r["id"] == participant["rowId"])
            .unwrap();
        assert_eq!(participant["name"], *label);
        assert_eq!(row["name"], *label);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_scene_quantity_is_private_atomic_and_repeat_safe(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut provider = creature(AVAILABLE, 22, 16);
    provider["source"] = json!("paper-wilds");
    provider["availability"] = json!("operational");
    let release = install(&f, json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.paper-scenes","name":"Paper Scenes",
         "version":"1.0.0","sources":[
            {"id":"paper-scenes","name":"Paper Scenes","edition":"2024","family":"test"},
            {"id":"paper-wilds","name":"Paper Wilds","edition":"2014","family":"test"}
         ],
         "languages":["en"],"dependencies":[]},
        "entries":[
            entry(SOURCE,"lore","Field Notes",json!({"encounterScenes":{
                "in-the-yard":{"version":1,"branches":{
                    "arrivals":{"kind":"introduceCreature","statBlock":{"target":AVAILABLE},
                        "quantityDice":{"count":2,"sides":6},"disposition":"enemy"},
                    "patrol":{"kind":"introduceCreature","statBlock":{"target":AVAILABLE},"quantity":2,"disposition":"ally"},
                }},
            }})),
            provider,
        ],
    })).await;
    select_lock(&f, json!([release])).await;
    checked(
        campaign(&f, &f.dm, Method::POST, "/sessions", Some(json!({}))).await,
        StatusCode::OK,
    )
    .await;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Paper encounter","mode":"public","characters":[f.players[0].character],
            "creatures":[
                {"name":"Paper reserve","kind":"neutral","maxHp":1,"quantity":100},
                {"name":"Paper watch","kind":"neutral","maxHp":1,"quantity":44},
            ],
        }),
    )
    .await;
    let before = snapshot(&f, &f.dm).await;
    let active = &before["active"];
    assert_eq!(active["participants"].as_array().unwrap().len(), 145);
    assert!(active["sceneChoices"].is_null());
    let source = json!({"releaseId":release,"entryId":SOURCE,"revision":1});
    let path = format!(
        "/combat/scene-branches?releaseId={}&entryId={SOURCE}&revision=1",
        release.as_str().unwrap(),
    );
    let offered = checked(
        campaign(&f, &f.dm, Method::GET, &path, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        offered["branches"],
        json!([
            {"sceneId":"in-the-yard","branchId":"arrivals","disposition":"enemy",
                "quantityDice":{"count":2,"sides":6,"bonus":0},"quantityRange":{"min":2,"max":12}},
            {"sceneId":"in-the-yard","branchId":"patrol","disposition":"ally","quantity":2},
        ])
    );
    checked(
        campaign(&f, &f.players[0], Method::GET, &path, None).await,
        StatusCode::NOT_FOUND,
    )
    .await;

    let pick = json!({"source":source,"sceneId":"in-the-yard","branchId":"arrivals"});
    let with_total = |total: Value| {
        let mut selected = pick.clone();
        selected["quantityTotal"] = total;
        selected
    };
    let mut forged = with_total(json!(2));
    forged["quantityDice"] = json!({"count":1,"sides":2});
    let mut fixed_with_total = with_total(json!(2));
    fixed_with_total["branchId"] = json!("patrol");
    let mut fixed_with_null = fixed_with_total.clone();
    fixed_with_null["quantityTotal"] = Value::Null;
    for input in [
        pick.clone(),
        with_total(json!(1)),
        with_total(json!(13)),
        with_total(json!(2.5)),
        with_total(json!("3")),
        forged,
        fixed_with_total,
        fixed_with_null,
    ] {
        checked(
            send(&f, &f.dm, &command(&before, "chooseSceneBranch", input)).await,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let capacity = checked(
        send(
            &f,
            &f.dm,
            &command(&before, "chooseSceneBranch", with_total(json!(6))),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert!(capacity.to_string().contains("Limite di 150 partecipanti"));
    let player = snapshot(&f, &f.players[0]).await;
    checked(
        send(
            &f,
            &f.players[0],
            &command(&player, "chooseSceneBranch", with_total(json!(2))),
        )
        .await,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(snapshot(&f, &f.dm).await["active"], *active);

    let first = command(&before, "chooseSceneBranch", with_total(json!(4)));
    let other_view = snapshot(&f, &f.codm).await;
    let second = command(&other_view, "chooseSceneBranch", with_total(json!(5)));
    let (a, b) = tokio::join!(send(&f, &f.dm, &first), send(&f, &f.codm, &second));
    assert!(matches!(
        (a.status(), b.status()),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    let (winner, chosen, receipt) = if a.status() == StatusCode::OK {
        (&f.dm, &first, body(a).await)
    } else {
        (&f.codm, &second, body(b).await)
    };
    let retry = checked(send(&f, winner, chosen).await, StatusCode::OK).await;
    assert_eq!(retry, receipt);
    let mut changed_retry = chosen.clone();
    changed_retry["payload"]["quantityTotal"] = json!(2);
    checked(send(&f, winner, &changed_retry).await, StatusCode::CONFLICT).await;
    let after = snapshot(&f, &f.dm).await;
    let total = chosen["payload"]["quantityTotal"].as_u64().unwrap() as usize;
    let choices = after["active"]["sceneChoices"].as_array().unwrap();
    assert_eq!(choices.len(), 1);
    let choice = &choices[0];
    let ids = choice["participantIds"].as_array().unwrap();
    assert_eq!(ids.len(), total);
    assert_eq!(choice["commandId"], chosen["commandId"]);
    assert_eq!(choice["accountId"], json!(winner.id));
    assert_eq!(
        choice["quantityRoll"],
        json!({
            "dice":{"count":2,"sides":6,"bonus":0},"total":total,
        })
    );
    let provider = json!({"releaseId":release,"entryId":AVAILABLE,"revision":1});
    assert_eq!(choice["origin"]["provider"], provider);
    let participants = after["active"]["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 145 + total);
    for id in ids {
        let row = participants.iter().find(|row| row["id"] == *id).unwrap();
        assert_eq!(row["reference"], provider);
        assert_eq!(row["maxHp"], 22);
    }
    checked(
        send(
            &f,
            &f.dm,
            &command(&after, "chooseSceneBranch", with_total(json!(2))),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    let public = snapshot(&f, &f.players[0]).await;
    assert_eq!(
        public["active"]["participants"],
        player["active"]["participants"]
    );
    for private in [AVAILABLE, "quantityRoll", "quantityDice", "sceneChoices"] {
        assert!(!public.to_string().contains(private));
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn exact_scene_branches_are_private_pinned_and_repeat_safe(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut hidden = creature(HIDDEN, 13, 9);
    hidden["availability"] = json!("operational");
    hidden["source"] = json!("paper-wilds");
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.paper-scenes","name":"Paper Scenes",
         "version":"1.0.0","sources":[
            {"id":"paper-scenes","name":"Paper Scenes","edition":"2024","family":"test"},
            {"id":"paper-wilds","name":"Paper Wilds","edition":"2014","family":"test"}
         ],
         "languages":["en"],"dependencies":[]},
        "entries":[
            entry(SOURCE,"lore","Field Notes",json!({"encounterScenes":{
                "at-the-door":{"version":1,"branches":{
                    "watch":{"kind":"introduceCreature","statBlock":{"target":HIDDEN},"disposition":"enemy"},
                    "listen":{"kind":"introduceCreature","statBlock":{"target":AVAILABLE},"disposition":"neutral"},
                }},
                "in-the-yard":{"version":1,"branches":{
                    "arrivals":{"kind":"introduceCreature","statBlock":{"target":AVAILABLE},"quantity":2},
                }},
            }})),
            hidden,
            creature(AVAILABLE, 22, 16),
        ],
    });
    let mut undeclared = pack.clone();
    let removed = undeclared["manifest"]["sources"]
        .as_array_mut()
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(removed["id"], "paper-wilds");
    let rejected = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(undeclared),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert!(rejected["errors"].as_array().unwrap().iter().any(|error| {
        error["code"] == "unknown_source" && error["path"] == "/entries/1/source"
    }));
    let release = install(&f, pack.clone()).await;
    select_lock(&f, json!([release])).await;
    for actor in [&f.dm, &f.players[0]] {
        let query = format!(
            "?releaseId={}&revision=1&includeLinks=true",
            release.as_str().unwrap()
        );
        let ordinary = checked(
            campaign(
                &f,
                actor,
                Method::GET,
                &format!("/catalog/entries/{SOURCE}{query}"),
                None,
            )
            .await,
            StatusCode::OK,
        )
        .await;
        assert!(!ordinary.to_string().contains("encounterScenes"));
        assert!(!ordinary.to_string().contains(HIDDEN));
        checked(
            campaign(
                &f,
                actor,
                Method::GET,
                &format!("/catalog/entries/{HIDDEN}{query}"),
                None,
            )
            .await,
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    checked(
        campaign(&f, &f.dm, Method::POST, "/sessions", Some(json!({}))).await,
        StatusCode::OK,
    )
    .await;
    let source = json!({"releaseId":release,"entryId":SOURCE,"revision":1});
    let provider = json!({"releaseId":release,"entryId":HIDDEN,"revision":1});
    let pc = f.players[0].character;
    let start = json!({"title":"Paper encounter","mode":"public","characters":[pc]});
    let mut generic = start.clone();
    generic["creatures"] = json!([{
        "name":"Injected","kind":"enemy","quantity":1,"reference":provider,
    }]);
    let empty = snapshot(&f, &f.dm).await;
    checked(
        send(
            &f,
            &f.dm,
            &command(&empty, "startEncounter", generic.clone()),
        )
        .await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let encounter = apply(&f, &f.dm, "startEncounter", start.clone()).await;
    let before = snapshot(&f, &f.codm).await;
    let reinforce = json!({"creatures":generic["creatures"]});
    checked(
        send(&f, &f.codm, &command(&before, "reinforce", reinforce)).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let path = format!(
        "/combat/{}/scene-branches?releaseId={}&entryId={SOURCE}&revision=1",
        encounter["id"].as_str().unwrap(),
        release.as_str().unwrap(),
    );
    let available = checked(
        campaign(&f, &f.codm, Method::GET, &path, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(available["source"], source);
    assert_eq!(available["branches"].as_array().unwrap().len(), 3);
    assert!(!available.to_string().contains(HIDDEN));
    checked(
        campaign(&f, &f.players[0], Method::GET, &path, None).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let pick = json!({"source":source,"sceneId":"at-the-door","branchId":"watch"});
    let forged = command(
        &before,
        "chooseSceneBranch",
        json!({
            "source":source,"sceneId":"at-the-door","branchId":"watch","statBlock":provider,
        }),
    );
    checked(send(&f, &f.codm, &forged).await, StatusCode::BAD_REQUEST).await;
    let mut stale = pick.clone();
    stale["source"]["revision"] = json!(2);
    checked(
        send(&f, &f.codm, &command(&before, "chooseSceneBranch", stale)).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let mut override_pick = pick.clone();
    override_pick["disposition"] = json!("ally");
    checked(
        send(
            &f,
            &f.codm,
            &command(&before, "chooseSceneBranch", override_pick),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    let denied = command(
        &snapshot(&f, &f.players[0]).await,
        "chooseSceneBranch",
        pick.clone(),
    );
    checked(
        send(&f, &f.players[0], &denied).await,
        StatusCode::FORBIDDEN,
    )
    .await;
    let chosen = command(&before, "chooseSceneBranch", pick);
    let first = checked(send(&f, &f.codm, &chosen).await, StatusCode::OK).await;
    let retry = checked(send(&f, &f.codm, &chosen).await, StatusCode::OK).await;
    assert_eq!(retry, first);
    let view = snapshot(&f, &f.dm).await;
    let choice = &view["active"]["sceneChoices"][0];
    assert_eq!(choice["accountId"], json!(f.codm.id));
    assert_eq!(choice["commandId"], chosen["commandId"]);
    assert_eq!(choice["origin"]["source"], source);
    assert_eq!(choice["origin"]["provider"], provider);
    let first_member = choice["participantIds"][0].clone();
    let participants = view["active"]["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 2);
    let figure = participants
        .iter()
        .find(|p| p["id"] == first_member)
        .unwrap();
    assert_eq!(figure["reference"], provider);
    assert_eq!(figure["maxHp"], 13);
    assert_eq!(figure["armorClass"], 9);
    assert_eq!(figure["kind"], "enemy");
    let player = snapshot(&f, &f.players[0]).await;
    assert_eq!(
        player["active"]["participants"].as_array().unwrap().len(),
        1
    );
    assert!(player["active"]["sceneChoices"].is_null());
    assert!(!player.to_string().contains(HIDDEN));
    let again = command(
        &view,
        "chooseSceneBranch",
        json!({
            "source":source,"sceneId":"at-the-door","branchId":"listen",
        }),
    );
    checked(send(&f, &f.dm, &again).await, StatusCode::CONFLICT).await;

    let mut arrivals = json!({"source":source,"sceneId":"in-the-yard","branchId":"arrivals"});
    checked(
        send(
            &f,
            &f.dm,
            &command(&view, "chooseSceneBranch", arrivals.clone()),
        )
        .await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    arrivals["disposition"] = json!("ally");
    apply(&f, &f.dm, "chooseSceneBranch", arrivals.clone()).await;
    let view = snapshot(&f, &f.dm).await;
    let second = &view["active"]["sceneChoices"][1];
    assert_eq!(second["participantIds"].as_array().unwrap().len(), 2);
    for participant in view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["kind"] == "ally")
    {
        assert_eq!(participant["maxHp"], 22);
        assert_eq!(participant["armorClass"], 16);
    }
    apply(
        &f,
        &f.dm,
        "remove",
        json!({"participantId":second["participantIds"][0]}),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    checked(
        send(&f, &f.dm, &command(&view, "chooseSceneBranch", arrivals)).await,
        StatusCode::CONFLICT,
    )
    .await;

    let mut revised = pack.clone();
    revised["manifest"]["version"] = json!("1.1.0");
    revised["entries"][0]["revision"] = json!(2);
    revised["entries"][0]["translations"]["en"]["name"] = json!("Revised Field Notes");
    let revised_release = install(&f, revised).await;
    select_lock(&f, json!([revised_release])).await;
    let same_custodian = json!({"releaseId":revised_release,"entryId":SOURCE,"revision":2});
    let active_path = |release: &Value, entry: &str, revision: u8| {
        format!(
            "/combat/scene-branches?releaseId={}&entryId={entry}&revision={revision}",
            release.as_str().unwrap(),
        )
    };
    let result = checked(
        campaign(
            &f,
            &f.dm,
            Method::GET,
            &active_path(&revised_release, SOURCE, 2),
            None,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["encounterId"], encounter["id"]);
    assert_eq!(result["branches"], json!([]));
    let view = snapshot(&f, &f.dm).await;
    checked(
        send(
            &f,
            &f.dm,
            &command(
                &view,
                "chooseSceneBranch",
                json!({
                    "source":same_custodian,"sceneId":"at-the-door","branchId":"watch",
                }),
            ),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;

    let mut distinct = pack;
    distinct["manifest"]["id"] = json!("synthetic.other-paper-scenes");
    let conflict = checked(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(distinct.clone()),
        )
        .await,
        StatusCode::CONFLICT,
    )
    .await;
    assert!(
        conflict["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["code"] == "identity_conflict")
    );

    // Distinct packs cannot register the same catalog entry ID. Their scene
    // and branch keys can coincide, including with the same displayed names.
    let alternate_source = "lore.vellum-scenes.field-notes";
    let alternate_hidden = "creature.vellum-wilds.folded-guardian";
    let alternate_available = "creature.vellum-scenes.paper-companion";
    distinct["manifest"]["sources"][0]["id"] = json!("vellum-scenes");
    distinct["manifest"]["sources"][1]["id"] = json!("vellum-wilds");
    for (row, (id, source)) in distinct["entries"].as_array_mut().unwrap().iter_mut().zip([
        (alternate_source, "vellum-scenes"),
        (alternate_hidden, "vellum-wilds"),
        (alternate_available, "vellum-scenes"),
    ]) {
        row["id"] = json!(id);
        row["source"] = json!(source);
    }
    let scenes = &mut distinct["entries"][0]["data"]["encounterScenes"];
    scenes["at-the-door"]["branches"]["watch"]["statBlock"]["target"] = json!(alternate_hidden);
    scenes["at-the-door"]["branches"]["listen"]["statBlock"]["target"] = json!(alternate_available);
    scenes["in-the-yard"]["branches"]["arrivals"]["statBlock"]["target"] =
        json!(alternate_available);
    let different_release = install(&f, distinct).await;
    select_lock(&f, json!([different_release])).await;
    let different_custodian =
        json!({"releaseId":different_release,"entryId":alternate_source,"revision":1});
    let result = checked(
        campaign(
            &f,
            &f.dm,
            Method::GET,
            &active_path(&different_release, alternate_source, 1),
            None,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["branches"].as_array().unwrap().len(), 3);
    apply(
        &f,
        &f.dm,
        "chooseSceneBranch",
        json!({
            "source":different_custodian,"sceneId":"at-the-door","branchId":"watch",
        }),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(
        view["active"]["sceneChoices"][0]["origin"]["source"],
        source
    );
    assert_eq!(
        view["active"]["sceneChoices"][2]["origin"]["source"],
        different_custodian
    );
    assert_ne!(
        view["active"]["sceneChoices"][0]["sourcePackKey"],
        view["active"]["sceneChoices"][2]["sourcePackKey"]
    );
    sqlx::query(
        "UPDATE grimoria.memberships SET role='player' WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(f.campaign)
    .bind(f.codm.id)
    .execute(&db)
    .await
    .unwrap();
    checked(send(&f, &f.codm, &chosen).await, StatusCode::FORBIDDEN).await;

    apply(&f, &f.dm, "conclude", json!({})).await;
    select_lock(&f, json!([])).await;
    apply(&f, &f.dm, "startEncounter", start).await;
    let view = snapshot(&f, &f.dm).await;
    let returning = json!({"sourceEncounterId":encounter["id"],"participantId":first_member});
    checked(
        send(
            &f,
            &f.dm,
            &command(&view, "returnCreature", returning.clone()),
        )
        .await,
        StatusCode::NOT_FOUND,
    )
    .await;
    select_lock(&f, json!([release])).await;
    apply(&f, &f.dm, "returnCreature", returning).await;
    let returned = snapshot(&f, &f.dm).await;
    let players = returned["active"]["participants"].as_array().unwrap();
    let same = players
        .iter()
        .find(|row| row["id"] == first_member)
        .unwrap();
    assert_eq!(same["reference"], provider);
    assert_eq!(same["sceneOrigin"]["source"], source);
}
