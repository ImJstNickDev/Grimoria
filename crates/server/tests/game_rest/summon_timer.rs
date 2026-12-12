use super::qualified::{Catalog, reference};
use super::*;

#[derive(Clone, Copy)]
enum Profile {
    FixedCaster,
    Variant,
    FixedLegacy,
}

impl Profile {
    fn caster_clock(&self) -> bool {
        !matches!(self, Self::FixedLegacy)
    }
}

async fn combat_view(table: &Table) -> Value {
    let (status, view) = table.request(&table.dm, Method::GET, "/combat", None).await;
    assert_eq!(status, 200, "{view}");
    view
}

async fn command(table: &Table, kind: &str, payload: Value, expected: u16) -> Value {
    let view = combat_view(table).await;
    let active = &view["active"];
    let outside = kind == "endParkedSummon";
    let body = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "kind":kind,"payload":payload,
        "encounterId":if outside { Value::Null } else { active["id"].clone() },
        "expectedRevision":if outside { 0 } else { active["revision"].as_i64().unwrap_or(0) },
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]
    });
    let (status, result) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
        .await;
    assert_eq!(status, expected, "{kind}: {result}");
    if expected == 200 {
        assert_eq!(
            table
                .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
                .await,
            (status, result)
        );
    }
    body
}

async fn start_encounter(table: &Table, characters: &[Uuid]) {
    command(
        table,
        "startEncounter",
        json!({"title":"Orologio di evocazione","mode":"hidden","characters":characters}),
        200,
    )
    .await;
    let view = combat_view(table).await;
    for (index, character) in characters.iter().enumerate() {
        let row = view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(character))
            .unwrap();
        command(
            table,
            "initiative",
            json!({"rowId":row["rowId"],"total":20-index}),
            200,
        )
        .await;
    }
    command(table, "startTurns", json!({}), 200).await;
}

async fn focus(db: &PgPool, character: Uuid) -> (Value, bool) {
    sqlx::query_as(
        "SELECT duration, ended_at IS NOT NULL FROM grimoria.character_concentrations WHERE character_id=$1",
    )
    .bind(character)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn exercise_timer(db: &PgPool, profile: Profile, cast_during_turns: bool) {
    let mut table = Table::new(db).await;
    let caster = table.character(db, &table.player, 18).await;
    let witness = table.character(db, &table.other, 18).await;
    let catalog = Catalog::install(db, &table).await;
    let spell = "spell.phb-2024.fixture-timed-summon";
    let source = "option.phb-2024.fixture-summoning-grant";
    let creature = "creature.phb-2024.fixture-timed-spirit";
    let mut summon = json!({"version":1,"initiative":"afterController","rangeFeet":60,
                            "durationMinutes":2,"concentrationEnd":"dismiss",
                            "endsAtZero":true,"persistsBetweenEncounters":true});
    match profile {
        Profile::FixedCaster => {
            summon["statBlock"] = reference(creature, 1);
            summon["durationAnchor"] = json!("caster");
        }
        Profile::Variant => {
            summon["variants"] = json!([{"id":"one","name":"Variante sintetica",
                                        "statBlock":reference(creature,1)}]);
        }
        Profile::FixedLegacy => {
            summon["statBlock"] = reference(creature, 1);
        }
    }
    catalog
        .entry(
            db,
            source,
            "option",
            1,
            json!({"spellGrants":[{"version":1,"target":spell,"minLevel":1,
        "edition":"2024","ability":"wis","castWithSlots":true,"freeComponents":"normal",
        "freeConcentration":"normal"}]}),
            true,
        )
        .await;
    catalog.entry(db,spell,"spell",1,json!({"level":2,"range":{"kind":"distance","feet":60},
        "castingTime":{"amount":1,"unit":"action"},"components":{"verbal":true},"concentration":true,
        "duration":{"kind":"timed","amount":2,"unit":"minute","endsOn":["elapsed","concentration-lost"]},
        "summon":summon}),true).await;
    catalog
        .entry(
            db,
            creature,
            "creature",
            1,
            json!({"statBlock":{"type":"beast","armorClass":11,"hitPoints":22}}),
            false,
        )
        .await;
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,'/spellGrants/0/target',$1,$3)")
        .bind(catalog.release).bind(source).bind(spell).execute(db).await.unwrap();
    for entry in [source, spell] {
        catalog.pin(db, &table, caster, entry, 1).await;
    }
    let slot = Uuid::new_v4();
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1",
    )
    .bind(caster)
    .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
    .bind(
        json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":2,"maximum":1,"current":1}]}),
    )
    .execute(db)
    .await
    .unwrap();

    if cast_during_turns {
        start_encounter(&table, &[caster, witness]).await;
    }
    let magic = format!("/characters/{caster}/magic");
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":reference(spell,1)})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    let mut selection = json!({"spell":reference(spell,1),"source":reference(source,1),"mode":"slot",
        "level":2,"resourceId":slot,"attestations":{"voice":true}});
    if cast_during_turns {
        selection["turnPool"] = json!("action");
    }
    if matches!(profile, Profile::Variant) {
        selection["summonVariant"] = json!("one");
    }
    let mut cast = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
    "expectedRevision":options["revision"],"expectedSessionId":options["sessionId"],
    "expectedMembershipEpoch":options["membershipEpoch"],"operation":{
        "kind":"prepare","selection":selection,"expectedTurn":options["expectedTurn"],
        "expectedConcentrationId":options["concentrationId"]
    }});
    let (status, prepared) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/commands"),
            Some(&cast),
        )
        .await;
    assert_eq!(status, 200, "{prepared}");
    cast["commandId"] = json!(Uuid::new_v4());
    cast["operation"] = json!({"kind":"confirm","intentId":prepared["intentId"],
                               "intentRevision":prepared["intentRevision"]});
    let (status, confirmed) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/commands"),
            Some(&cast),
        )
        .await;
    assert_eq!(status, 200, "{confirmed}");
    assert_eq!(confirmed["status"], "confirmed");
    let confirmed_clock = focus(db, caster).await.0;
    assert_eq!(
        confirmed_clock["status"],
        if cast_during_turns {
            "counting"
        } else {
            "suspended"
        }
    );
    assert_eq!(confirmed_clock["roundsRemaining"], 20);
    let at_creation = if cast_during_turns {
        // Let the caster return once before Combat materializes the creature.
        for _ in 0..2 {
            command(&table, "nextTurn", json!({}), 200).await;
        }
        19
    } else {
        start_encounter(&table, &[caster, witness]).await;
        20
    };
    assert_eq!(focus(db, caster).await.0["roundsRemaining"], at_creation);
    command(&table, "summon", json!({
        "source":{"kind":"cast","castId":confirmed["intentId"],"castRevision":confirmed["intentRevision"]},
        "placement":{"position":"Spazio libero","distanceFeet":10,"unoccupied":true}
    }), 200).await;
    let view = combat_view(&table).await;
    let rows = view["active"]["participants"].as_array().unwrap();
    let summon = rows.iter().find(|row| row["kind"] == "summon").unwrap();
    let owner = rows
        .iter()
        .find(|row| row["characterId"] == json!(caster))
        .unwrap();
    let summon_id = summon["id"].clone();
    assert_eq!(summon["reference"]["entryId"], creature);
    assert_eq!(summon["reference"]["revision"], 1);

    let (cycle, stored): (Option<i32>, Value) = sqlx::query_as(
        "SELECT expires_cycle, profile FROM grimoria.combat_summons WHERE creator_id=$1",
    )
    .bind(caster)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(cycle, (!profile.caster_clock()).then_some(21));
    if matches!(profile, Profile::FixedLegacy) {
        assert!(stored.get("durationAnchor").is_none());
    }
    let started = focus(db, caster).await.0;
    assert_eq!(started["roundsRemaining"], at_creation);
    if profile.caster_clock() {
        assert_eq!(started["anchorParticipantId"], owner["id"]);
        assert_eq!(started["encounterId"], view["active"]["id"]);
        assert_eq!(started["status"], "counting");
    } else {
        assert_eq!(started, confirmed_clock);
    }
    for turns in 1..=3 {
        command(&table, "nextTurn", json!({}), 200).await;
        let clock = focus(db, caster).await.0;
        assert_eq!(
            clock["roundsRemaining"],
            if turns == 3 && profile.caster_clock() {
                at_creation - 1
            } else {
                at_creation
            }
        );
    }
    command(&table, "conclude", json!({}), 200).await;

    // Router replacement preserves the real database, actors and request identity.
    table.app = Table::router(db, &table.web);
    let (status, parked) = table
        .request(&table.dm, Method::GET, "/combat/summons", None)
        .await;
    assert_eq!(status, 200, "{parked}");
    assert_eq!(parked["parked"][0]["summonId"], summon_id);
    assert_eq!(parked["parked"][0]["remainingRounds"], at_creation - 1);
    assert_eq!(focus(db, caster).await.0["status"], "suspended");

    start_encounter(&table, &[caster]).await;
    let destination = combat_view(&table).await;
    let mut placement = json!({"summonId":summon_id,"position":"Nuovo spazio","unoccupied":true});
    let before_restore = focus(db, caster).await.0;
    command(&table, "restoreSummon", placement.clone(), 400).await;
    assert_eq!(focus(db, caster).await.0, before_restore);
    placement["elapsedMinutes"] = json!(1);
    let restored = command(&table, "restoreSummon", placement, 200).await;
    let moved = focus(db, caster).await.0;
    if profile.caster_clock() {
        assert_eq!(moved["roundsRemaining"], at_creation - 11);
        assert_eq!(moved["encounterId"], destination["active"]["id"]);
        assert_eq!(
            moved["anchorParticipantId"],
            destination["active"]["participants"][0]["id"]
        );
    } else {
        assert_eq!(moved, confirmed_clock);
    }
    table.app = Table::router(db, &table.web);
    let (status, reply) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&restored))
        .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(focus(db, caster).await.0, moved);
    command(&table, "conclude", json!({}), 200).await;
    command(
        &table,
        "endParkedSummon",
        json!({"summonId":summon_id,"outcome":"expired","elapsedMinutes":0}),
        409,
    )
    .await;
    command(
        &table,
        "endParkedSummon",
        json!({"summonId":summon_id,"outcome":"expired","elapsedMinutes":1}),
        200,
    )
    .await;
    let ended: Option<String> =
        sqlx::query_scalar("SELECT end_reason FROM grimoria.combat_summons WHERE creator_id=$1")
            .bind(caster)
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(ended.as_deref(), Some("expired"));
    assert_eq!(focus(db, caster).await.1, profile.caster_clock());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_summon_reuses_the_caster_clock_after_parking_and_reload(db: PgPool) {
    exercise_timer(&db, Profile::FixedCaster, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn variant_summon_keeps_the_caster_clock_after_parking_and_reload(db: PgPool) {
    exercise_timer(&db, Profile::Variant, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn unmarked_fixed_summon_keeps_its_legacy_encounter_deadline(db: PgPool) {
    exercise_timer(&db, Profile::FixedLegacy, false).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn delayed_fixed_summon_preserves_the_clock_started_by_the_cast(db: PgPool) {
    exercise_timer(&db, Profile::FixedCaster, true).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn delayed_variant_summon_preserves_the_clock_started_by_the_cast(db: PgPool) {
    exercise_timer(&db, Profile::Variant, true).await;
}
