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
        catalog
            .entry(
                db,
                &class,
                "class",
                1,
                json!({"spellcasting":{"ability":"wis",
            "castPolicy":{"version":1,"edition":edition,"ritual":"none","focusTags":[]}}}),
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

async fn combat(table: &Table, kind: &str, payload: Value) {
    let (_, view) = table.request(&table.dm, Method::GET, "/combat", None).await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":view["sessionId"],
        "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),"encounterId":view["active"]["id"],
        "expectedMembershipEpoch":view["membershipEpoch"],"kind":kind,"payload":payload});
    let (status, result) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&input))
        .await;
    assert_eq!(status, 200, "{kind}: {result}");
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
