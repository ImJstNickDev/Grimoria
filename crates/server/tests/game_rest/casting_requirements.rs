use super::qualified::{Catalog, reference};
use super::*;

struct Caster {
    character: Uuid,
    pool: Uuid,
    class: Value,
    spell: Value,
}

impl Caster {
    async fn new(
        db: &PgPool,
        table: &Table,
        catalog: &Catalog,
        edition: &str,
        data: Value,
    ) -> Self {
        let character = table.character(db, &table.player, 18).await;
        let class = format!("class.phb-{edition}.fixture-keeper");
        let spell = format!("spell.phb-{edition}.fixture-keeper-magic");
        let ritual = if data["ritual"] == true {
            "prepared"
        } else {
            "none"
        };
        catalog
            .entry(
                db,
                &class,
                "class",
                1,
                json!({"spellcasting":{"ability":"wis",
            "castPolicy":{"version":1,"edition":edition,"ritual":ritual,"focusTags":[]}}}),
                true,
            )
            .await;
        catalog.entry(db, &spell, "spell", 3, data, true).await;
        catalog.pin(db, table, character, &class, 1).await;
        catalog.pin(db, table, character, &spell, 3).await;
        let pool = Uuid::new_v4();
        let class_ref = reference(&class, 1);
        let spell_ref = reference(&spell, 3);
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(character)
            .bind(json!({"classes":[class_ref]}))
            .bind(json!({"originRules":edition,"spellSelectionTracks":{
                format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
            .bind(json!({"resources":[{"id":pool,"kind":"spellSlot","slotLevel":3,"current":2,"maximum":2}]}))
            .execute(db).await.unwrap();
        Self {
            character,
            pool,
            class: class_ref,
            spell: spell_ref,
        }
    }

    fn route(&self, action: &str) -> String {
        format!("/characters/{}/magic/{action}", self.character)
    }

    fn choice(&self) -> Value {
        json!({"spell":self.spell,"source":self.class,"mode":"slot","level":3,
            "resourceId":self.pool,"attestations":{"voice":true,"hands":true}})
    }

    async fn remaining(&self, db: &PgPool) -> i32 {
        sqlx::query_scalar("SELECT (state #>> '{resources,0,current}')::integer FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(self.character).fetch_one(db).await.unwrap()
    }
}

fn envelope(view: &Value, revision: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":revision,
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
}

async fn setup(db: &PgPool) -> (Table, Catalog) {
    let table = Table::new(db).await;
    let catalog = Catalog::install(db, &table).await;
    (table, catalog)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn alternative_time_pins_a_classic_long_cast(db: PgPool) {
    alternative_time(db, "2014").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn alternative_time_pins_a_revised_long_cast(db: PgPool) {
    alternative_time(db, "2024").await;
}

async fn alternative_time(db: PgPool, edition: &str) {
    let (table, catalog) = setup(&db).await;
    let caster = Caster::new(&db,&table,&catalog,edition,json!({"level":3,
            "castingTime":{"amount":1,"unit":"action"},"castingAlternatives":[{"amount":8,"unit":"hour"}],
            "range":{"kind":"distance","feet":120},"components":{"verbal":true,"somatic":true},
            "duration":{"kind":"instantaneous"}})).await;
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &caster.route("options"),
            Some(&json!({"spell":caster.spell})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    let rows = options["options"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["castingTime"]["unit"], "action");
    assert!(rows[0].get("castingTimeVariant").is_none());
    assert_eq!(rows[1]["castingTime"], json!({"amount":8,"unit":"hour"}));
    assert_eq!(rows[1]["castingTimeVariant"], 0);
    let preview = async |selection| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("preview"),
                Some(&json!({"selection":selection})),
            )
            .await
    };
    let (_, standard) = preview(caster.choice()).await;
    assert_eq!(standard["ready"], true, "{standard}");
    assert!(standard["longCasting"].is_null());

    let mut choice = caster.choice();
    choice["castingTimeVariant"] = json!(1);
    assert_eq!(preview(choice.clone()).await.0, 409);
    choice["castingTimeVariant"] = json!(0);
    let (_, alternate) = preview(choice.clone()).await;
    assert_eq!(alternate["ready"], false, "{alternate}");
    assert_eq!(alternate["longCasting"]["canBegin"], true);
    let commands = caster.route("commands");
    let initial_revision = json!(1);
    let send = async |revision, operation| {
        table
            .request(
                &table.player,
                Method::POST,
                &commands,
                Some(&envelope(&options, revision, operation)),
            )
            .await
    };
    let (status,draft) = send(&initial_revision,json!({"kind":"prepare","selection":choice,
            "expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"]})).await;
    assert_eq!(status, 200, "{draft}");
    let id = &draft["intentId"];
    assert_eq!(
        send(
            &initial_revision,
            json!({"kind":"confirm","intentId":id,"intentRevision":1})
        )
        .await
        .0,
        409
    );
    assert_eq!(caster.remaining(&db).await, 2);
    let (status, started) = send(
        &initial_revision,
        json!({"kind":"beginLongCast","intentId":id,"intentRevision":1}),
    )
    .await;
    assert_eq!(status, 200, "{started}");
    assert_eq!(started["status"], "casting");
    assert_eq!(caster.remaining(&db).await, 2);
    let finish = |elapsed| {
        json!({"kind":"finishLongCast","intentId":id,"intentRevision":started["intentRevision"],
            "elapsedAttested":elapsed,"abandon":false})
    };
    assert_eq!(send(&started["revision"], finish(false)).await.0, 409);
    let request = envelope(&options, &started["revision"], finish(true));
    let (status, complete) = table
        .request(&table.player, Method::POST, &commands, Some(&request))
        .await;
    assert_eq!(status, 200, "{complete}");
    assert_eq!(complete["status"], "confirmed");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&request))
            .await
            .1,
        complete
    );
    assert_eq!(caster.remaining(&db).await, 1);
}

async fn combat(table: &Table, kind: &str, payload: Value) -> Uuid {
    let (_, view) = table.request(&table.dm, Method::GET, "/combat", None).await;
    let command = Uuid::new_v4();
    let input = json!({"protocolVersion":1,"commandId":command,"expectedSessionId":view["sessionId"],
        "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),"encounterId":view["active"]["id"],
        "expectedMembershipEpoch":view["membershipEpoch"],"kind":kind,"payload":payload});
    let (status, result) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&input))
        .await;
    assert_eq!(status, 200, "{kind}: {result}");
    command
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn long_cast_uses_the_previewed_surge_and_an_associated_finish_action(db: PgPool) {
    let (table, catalog) = setup(&db).await;
    let caster = Caster::new(
        &db,
        &table,
        &catalog,
        "2014",
        json!({
            "level":3, "castingTime":{"amount":2,"unit":"action"}, "range":{"kind":"self"},
            "castingAlternatives":[{"amount":1,"unit":"minute"}],
            "components":{"verbal":true,"somatic":true},"duration":{"kind":"instantaneous"}
        }),
    )
    .await;
    let other = table.character(&db, &table.other, 18).await;
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=evaluation||$2 WHERE character_id=$1",
    )
    .bind(caster.character)
    .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":{
        "packId":"official.phb-2014", "packVersion":"1.3.0", "revision":3,
        "entryId":"feature.phb-2014.classfeature-fighter-phb-2-action-surge"
    }}}]}))
    .execute(&db)
    .await
    .unwrap();
    combat(
        &table,
        "startEncounter",
        json!({"title":"Lancio prolungato","characters":[caster.character,other]}),
    )
    .await;
    let encounter = async || {
        table
            .request(&table.dm, Method::GET, "/combat", None)
            .await
            .1
    };
    let caster_participant = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .expect("combat lists the participants")
            .iter()
            .find(|member| member["characterId"] == json!(caster.character))
            .expect("the encounter includes the caster")
            .clone()
    };
    let view = encounter().await;
    let member = caster_participant(&view);
    let participant = member["id"].clone();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["id"] == member["rowId"] { 20 } else { 10 };
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let spend = async || {
        combat(&table, "economy", json!({
        "participantId":participant,"poolId":"action","operation":"spend","amount":1,"confirm":true
    })).await
    };
    spend().await;

    let options = async || {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("options"),
                Some(&json!({"spell":caster.spell})),
            )
            .await
            .1
    };
    let preview = async |selection| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("preview"),
                Some(&json!({"selection":selection})),
            )
            .await
    };
    let mut choice = caster.choice();
    let (status, ordinary) = preview(choice.clone()).await;
    assert_eq!(status, 200, "{ordinary}");
    assert_eq!(ordinary["longCasting"]["canBegin"], false, "{ordinary}");
    choice["turnPool"] = json!("haste");
    assert_eq!(preview(choice.clone()).await.0, 400);
    choice["turnPool"] = json!("actionSurge");
    let (status, surge) = preview(choice.clone()).await;
    assert_eq!(status, 200, "{surge}");
    assert_eq!(surge["payment"]["available"], true, "{surge}");
    assert_eq!(surge["longCasting"]["canBegin"], true, "{surge}");
    assert_eq!(surge["ready"], false, "{surge}");

    let send = async |input: &Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("commands"),
                Some(input),
            )
            .await
    };
    let initial = options().await;
    let (status, draft) = send(&envelope(
        &initial,
        &initial["revision"],
        json!({
            "kind":"prepare", "selection":choice,"expectedTurn":surge["expectedTurn"],
            "expectedConcentrationId":surge["concentrationId"]
        }),
    ))
    .await;
    assert_eq!(status, 200, "{draft}");
    let start = envelope(
        &initial,
        &initial["revision"],
        json!({
            "kind":"beginLongCast","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]
        }),
    );
    let (status, started) = send(&start).await;
    assert_eq!(status, 200, "{started}");
    assert_eq!(started["status"], "casting");
    assert_eq!(send(&start).await.1, started);
    assert_eq!(caster.remaining(&db).await, 2);
    let pool_used = |view: &Value, id: &str| {
        caster_participant(view)["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["id"] == id)
            .unwrap()["used"]
            .clone()
    };
    let view = encounter().await;
    assert_eq!(pool_used(&view, "action"), 1);
    assert_eq!(pool_used(&view, "actionSurge"), 1);

    for _ in 0..2 {
        combat(&table, "nextTurn", json!({})).await;
    }
    let recorded = spend().await;
    let current = options().await;
    let finish = envelope(
        &current,
        &current["revision"],
        json!({
            "kind":"finishLongCast","intentId":started["intentId"],"intentRevision":started["intentRevision"],
            "elapsedAttested":true,"abandon":false,"recordedAction":recorded
        }),
    );
    let (status, done) = send(&finish).await;
    assert_eq!(status, 200, "{done}");
    assert_eq!(done["status"], "confirmed");
    assert_eq!(send(&finish).await.1, done);
    assert_eq!(pool_used(&encounter().await, "action"), 1);
    assert_eq!(caster.remaining(&db).await, 1);

    let mut retrospective = caster.choice();
    retrospective["castingTimeVariant"] = json!(0);
    retrospective["attestations"]["castingTime"] = json!(true);
    let (status, blocked) = preview(retrospective.clone()).await;
    assert_eq!(status, 200, "{blocked}");
    assert_eq!(blocked["ready"], false, "{blocked}");
    assert_eq!(blocked["payment"]["available"], false);
    for _ in 0..2 {
        combat(&table, "nextTurn", json!({})).await;
    }
    retrospective["recordedAction"] = json!(spend().await);
    let (status, ready) = preview(retrospective.clone()).await;
    assert_eq!(status, 200, "{ready}");
    assert_eq!(ready["ready"], true, "{ready}");
    assert_eq!(
        ready["payment"]["recorded"],
        retrospective["recordedAction"]
    );
    let current = options().await;
    let (status, draft) = send(&envelope(
        &current,
        &current["revision"],
        json!({
            "kind":"prepare","selection":retrospective,"expectedTurn":ready["expectedTurn"],
            "expectedConcentrationId":ready["concentrationId"]
        }),
    ))
    .await;
    assert_eq!(status, 200, "{draft}");
    let confirm = envelope(
        &current,
        &current["revision"],
        json!({
            "kind":"confirm","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]
        }),
    );
    let (status, done) = send(&confirm).await;
    assert_eq!(status, 200, "{done}");
    assert_eq!(done["status"], "confirmed");
    assert_eq!(pool_used(&encounter().await, "action"), 1);
    assert_eq!(caster.remaining(&db).await, 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_reaction_requires_a_classic_trigger_during_combat(db: PgPool) {
    physical_reaction(db, "2014").await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_reaction_requires_a_revised_trigger_during_combat(db: PgPool) {
    physical_reaction(db, "2024").await;
}

async fn physical_reaction(db: PgPool, edition: &str) {
    let (table, catalog) = setup(&db).await;
    let caster = Caster::new(&db,&table,&catalog,edition,json!({"level":3,"castingTime":{"amount":1,"unit":"reaction"},
            "range":{"kind":"self"},"components":{"verbal":true,"somatic":true},"duration":{"kind":"instantaneous"}})).await;
    let other = table.character(&db, &table.other, 18).await;
    combat(
        &table,
        "startEncounter",
        json!({"title":"Incontro sintetico","characters":[caster.character,other]}),
    )
    .await;
    let (_, view) = table.request(&table.dm, Method::GET, "/combat", None).await;
    for (index, row) in view["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":10+index}),
        )
        .await;
    }
    combat(&table, "startTurns", json!({})).await;
    let (_, options) = table
        .request(
            &table.player,
            Method::POST,
            &caster.route("options"),
            Some(&json!({"spell":caster.spell})),
        )
        .await;
    assert!(options["expectedTurn"].is_object(), "{options}");
    let preview = async |selection| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("preview"),
                Some(&json!({"selection":selection})),
            )
            .await
    };
    let commands = caster.route("commands");
    let prep = |selection| {
        json!({"kind":"prepare","selection":selection,"expectedTurn":options["expectedTurn"],
            "expectedConcentrationId":options["concentrationId"]})
    };
    let send = async |input: &Value| {
        table
            .request(&table.player, Method::POST, &commands, Some(input))
            .await
    };
    let mut choice = caster.choice();
    let (_, denied) = preview(choice.clone()).await;
    assert_eq!(denied["ready"], false, "{denied}");
    assert_eq!(denied["payment"]["available"], true);
    let (status, draft) = send(&envelope(&options, &json!(1), prep(choice.clone()))).await;
    assert_eq!(status, 200, "{draft}");
    let confirm = |draft: &Value| json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]});
    assert_eq!(
        send(&envelope(&options, &json!(1), confirm(&draft)))
            .await
            .0,
        409
    );
    assert_eq!(caster.remaining(&db).await, 2);
    choice["attestations"]["tableTurn"] = json!(true);
    let (_, ready) = preview(choice.clone()).await;
    assert_eq!(ready["ready"], true, "{ready}");
    let (status, draft) = send(&envelope(&options, &json!(1), prep(choice.clone()))).await;
    assert_eq!(status, 200, "{draft}");
    let request = envelope(&options, &json!(1), confirm(&draft));
    let (status, done) = send(&request).await;
    assert_eq!(status, 200, "{done}");
    assert_eq!(done["status"], "confirmed");
    assert_eq!(send(&request).await.1, done);
    assert_eq!(caster.remaining(&db).await, 1);
    let (_, spent) = preview(choice).await;
    assert_eq!(spent["ready"], false, "{spent}");
    assert_eq!(spent["payment"]["available"], false);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn identify_spell_requires_contact_and_returns_only_private_item_facts(db: PgPool) {
    use super::magic_suppression::effect_command;

    let (table, catalog) = setup(&db).await;
    let profile =
        json!({"version":1,"contact":"throughoutCasting","itemFacts":"attunementAndCharges"});
    let spell = json!({"level":3, "castingTime":{"amount":1,"unit":"minute"}, "range":{"kind":"touch"},
        "components":{"verbal":true,"somatic":true},"duration":{"kind":"instantaneous"},
        "ritual":true,"concentration":false,"spellIdentification":profile});
    assert!(grimoria_compendium::domain_schema::validate_data("spell", &spell, "/data").is_empty());
    let caster = Caster::new(&db, &table, &catalog, "2024", spell).await;
    let inaccessible_owner = table.character(&db, &table.other, 14).await;
    let item_input = json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
        "item":{"name":"Scatola incisa","initialCharges":2,
        "mechanics":{"kind":"magic-item","data":{"attunement":true,"charges":{"maximum":4,"recharge":"none"}}},
        "secrets":[{"field":"text","label":"Maleficio","value":"Mai divulgare questo dettaglio"},
                   {"field":"charges","label":"Cariche riservate"}]}}});
    let own_inventory = format!("/characters/{}/inventory", caster.character);
    let other_inventory = format!("/characters/{inaccessible_owner}/inventory");
    let own = effect_command(&table, &own_inventory, item_input.clone()).await;
    let hidden = effect_command(&table, &other_inventory, item_input).await;
    let catalog_name = "magic-item.phb-2024.fixture-sealed-compass";
    catalog
        .entry(
            &db,
            catalog_name,
            "magic-item",
            1,
            json!({"attunement":true}),
            true,
        )
        .await;
    let cataloged = effect_command(
        &table,
        &own_inventory,
        json!({
            "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
            "item":{"reference":reference(catalog_name,1)}}
        }),
    )
    .await["itemId"]
        .clone();
    let options = async || {
        let (status, response) = table
            .request(
                &table.player,
                Method::POST,
                &caster.route("options"),
                Some(&json!({"spell":caster.spell})),
            )
            .await;
        assert_eq!(status, 200, "{response}");
        response
    };
    let preview = async |selection: &Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("preview"),
                Some(&json!({"selection":selection})),
            )
            .await
    };
    let command = async |input: &Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &caster.route("commands"),
                Some(input),
            )
            .await
    };
    let current = options().await;
    assert_eq!(current["spellIdentification"], true);
    assert!(
        current["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|target| target["id"] == own["itemId"])
    );
    assert!(
        !current["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|target| target["id"] == hidden["itemId"])
    );
    let mut choice = caster.choice();
    choice["targets"] = json!([{"kind":"object","id":hidden["itemId"]}]);
    assert_eq!(preview(&choice).await.0, 404);
    choice["targets"] = json!([{"kind":"object","id":own["itemId"]},{"kind":"self"}]);
    assert_eq!(preview(&choice).await.0, 400);

    choice["targets"] = json!([{"kind":"object","id":cataloged}]);
    let (status, before) = preview(&choice).await;
    assert_eq!(status, 200, "{before}");
    assert_eq!(before["targets"][0]["name"], catalog_name);
    let known = options().await;
    let (status, known_draft) = command(&envelope(
        &known,
        &known["revision"],
        json!({
            "kind":"prepare","selection":choice,"expectedTurn":known["expectedTurn"],
            "expectedConcentrationId":known["concentrationId"]
        }),
    ))
    .await;
    assert_eq!(status, 200, "{known_draft}");
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(catalog.release)
    .bind(catalog_name)
    .execute(&db)
    .await
    .unwrap();
    let projected_options = options().await;
    let target = projected_options["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|target| target["id"] == cataloged)
        .expect("the physical target remains accessible");
    assert_eq!(target["name"], "Oggetto non identificato");
    assert!(!projected_options.to_string().contains(catalog_name));
    let (status, after) = preview(&choice).await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(after["targets"][0]["name"], "Oggetto non identificato");
    assert!(!after.to_string().contains(catalog_name));
    let read = format!("/characters/{}/magic", caster.character);
    let (status, history) = table.request(&table.player, Method::GET, &read, None).await;
    assert_eq!(status, 200, "{history}");
    let draft = history["casts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == known_draft["intentId"])
        .expect("the earlier draft remains visible");
    assert_eq!(
        draft["preview"]["targets"][0]["name"],
        "Oggetto non identificato"
    );
    assert!(!draft.to_string().contains(catalog_name));

    for (mode, remaining) in [("slot", 1), ("ritual", 1)] {
        let balance_before = caster.remaining(&db).await;
        let current = options().await;
        let option = current["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["mode"] == mode && row["available"] == true)
            .expect("a usable cast option");
        choice["mode"] = json!(mode);
        choice["level"] = option["level"].clone();
        choice["resourceId"] = option["resourceId"].clone();
        choice["targets"] = json!([{"kind":"object","id":own["itemId"]}]);
        let (status, draft) = command(&envelope(
            &current,
            &current["revision"],
            json!({
                "kind":"prepare","selection":choice,"expectedTurn":current["expectedTurn"],
                "expectedConcentrationId":current["concentrationId"]
            }),
        ))
        .await;
        assert_eq!(status, 200, "{draft}");
        let (status, started) = command(&envelope(&current, &current["revision"], json!({
            "kind":"beginLongCast","intentId":draft["intentId"],"intentRevision":draft["intentRevision"]
        }))).await;
        assert_eq!(status, 200, "{started}");
        let mut finish = json!({"kind":"finishLongCast","intentId":started["intentId"],
            "intentRevision":started["intentRevision"],"elapsedAttested":true,"abandon":false});
        let (status, declined) =
            command(&envelope(&current, &started["revision"], finish.clone())).await;
        assert_eq!(status, 400, "{declined}");
        assert_eq!(caster.remaining(&db).await, balance_before);
        finish["contactThroughout"] = json!(true);
        let request = envelope(&current, &started["revision"], finish);
        let (status, finished) = command(&request).await;
        assert_eq!(status, 200, "{finished}");
        assert_eq!(finished["status"], "confirmed");
        assert_eq!(command(&request).await.1, finished);
        assert_eq!(caster.remaining(&db).await, remaining);

        let read = format!("/characters/{}/magic", caster.character);
        let (status, view) = table.request(&table.player, Method::GET, &read, None).await;
        assert_eq!(status, 200, "{view}");
        let record = view["casts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == finished["intentId"])
            .expect("the committed cast");
        assert_eq!(
            record["preview"]["identifiedItem"],
            json!({"status":"itemFacts","requiresAttunement":true,"charges":2})
        );
        assert!(!record.to_string().contains("Mai divulgare"));
        let (status, dm) = table.request(&table.dm, Method::GET, &read, None).await;
        assert_eq!(status, 200, "{dm}");
        assert!(!dm.to_string().contains("identifiedItem"));
        let (_, other) = table.request(&table.other, Method::GET, &read, None).await;
        assert!(!other.to_string().contains("identifiedItem"));
        let (status, session_log) = table.request(&table.dm, Method::GET, "/magic", None).await;
        assert_eq!(status, 200, "{session_log}");
        assert!(!session_log.to_string().contains("identifiedItem"));
        let (_, player_history) = table
            .request(&table.other, Method::GET, "/history", None)
            .await;
        assert!(!player_history.to_string().contains("identifiedItem"));
    }
}
