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

#[derive(Clone, Copy)]
enum Completion {
    Park,
    Active,
    ActiveAfterReplacement,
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

async fn check_active_expiry(
    db: &PgPool,
    table: &Table,
    profile: Profile,
    caster: Uuid,
    witness: Uuid,
    summon: Value,
    replacement: bool,
) {
    let original: Uuid = sqlx::query_scalar(
        "SELECT id FROM grimoria.character_concentrations WHERE character_id=$1",
    )
    .bind(caster)
    .fetch_one(db)
    .await
    .unwrap();
    let unrelated = Uuid::new_v4();
    let other_caster = if replacement { caster } else { witness };
    if replacement {
        // A saved encounter can still contain the old token when a focus has
        // already been replaced. Exercise the exact historical focus pointer.
        sqlx::query(
            "UPDATE grimoria.character_concentrations SET ended_at=clock_timestamp() WHERE id=$1",
        )
        .bind(original)
        .execute(db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
           (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
         SELECT campaign_id,$2,$3,release_id,entry_id,source_revision,edition
         FROM grimoria.character_concentrations WHERE id=$1",
    )
    .bind(original)
    .bind(other_caster)
    .bind(unrelated)
    .execute(db)
    .await
    .unwrap();
    let related_effect = Uuid::new_v4();
    let second_related_effect = Uuid::new_v4();
    let unrelated_effect = Uuid::new_v4();
    let mut effects = vec![json!({"id":unrelated_effect,"concentrationId":unrelated})];
    if !replacement {
        effects.extend([
            json!({"id":related_effect,"concentrationId":original}),
            json!({"id":second_related_effect,"concentrationId":original}),
        ]);
    }
    sqlx::query(
        "UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{effects}',$2)
         WHERE character_id=$1",
    )
    .bind(witness)
    .bind(json!(effects))
    .execute(db)
    .await
    .unwrap();

    let (status, player_view) = table
        .request(&table.player, Method::GET, "/combat", None)
        .await;
    assert_eq!(status, 200);
    let payload = json!({"participantId":summon,"summonId":summon,"elapsedMinutes":2});
    let denied = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"kind":"expireSummon","payload":payload,
        "encounterId":player_view["active"]["id"],"expectedRevision":0,
        "expectedSessionId":player_view["sessionId"],"expectedMembershipEpoch":player_view["membershipEpoch"]
    });
    let (status, reply) = table
        .request(
            &table.player,
            Method::POST,
            "/combat/commands",
            Some(&denied),
        )
        .await;
    assert_eq!(status, 403, "{reply}");
    let mut early = payload.clone();
    early["elapsedMinutes"] = json!(1);
    command(table, "expireSummon", early, 409).await;
    let ended_before: bool = sqlx::query_scalar(
        "SELECT ended_at IS NOT NULL FROM grimoria.character_concentrations WHERE id=$1",
    )
    .bind(original)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(ended_before, replacement);

    let request = command(table, "expireSummon", payload, 200).await;
    // The command helper also retries the same envelope and compares its result.
    let retired: String =
        sqlx::query_scalar("SELECT end_reason FROM grimoria.combat_summons WHERE id=$1")
            .bind(Uuid::parse_str(summon.as_str().unwrap()).unwrap())
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(retired, "expired");
    let visible = combat_view(table).await;
    assert!(
        visible["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|member| member["id"] != summon)
    );
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM grimoria.character_concentrations WHERE id=ANY($1) AND ended_at IS NOT NULL",
    )
    .bind([original, unrelated].as_slice())
    .fetch_all(db)
    .await
    .unwrap();
    let ends_current = profile.caster_clock() && !replacement;
    let expected_ended = if ends_current || replacement {
        vec![original]
    } else {
        Vec::new()
    };
    assert_eq!(ended, expected_ended);
    let terminal_events: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT (before_state->>'concentrationId')::uuid,after_state->>'reason'
         FROM grimoria.game_events
         WHERE command_id=$1 AND kind='character.concentration_ended'",
    )
    .bind(Uuid::parse_str(request["commandId"].as_str().unwrap()).unwrap())
    .fetch_all(db)
    .await
    .unwrap();
    let expected_events = if ends_current {
        vec![(original, "expired".into())]
    } else {
        Vec::new()
    };
    assert_eq!(terminal_events, expected_events);
    let stored_effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(witness)
    .fetch_one(db)
    .await
    .unwrap();
    let mut expected_effects = vec![json!(unrelated_effect)];
    if !ends_current && !replacement {
        expected_effects.extend([json!(related_effect), json!(second_related_effect)]);
    }
    assert_eq!(
        stored_effects
            .as_array()
            .unwrap()
            .iter()
            .map(|effect| effect["id"].clone())
            .collect::<Vec<_>>(),
        expected_effects
    );
}

async fn exercise_timer(
    db: &PgPool,
    profile: Profile,
    cast_during_turns: bool,
    completion: Completion,
) {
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
    if !matches!(completion, Completion::Park) {
        check_active_expiry(
            db,
            &table,
            profile,
            caster,
            witness,
            summon_id,
            matches!(completion, Completion::ActiveAfterReplacement),
        )
        .await;
        return;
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
    exercise_timer(&db, Profile::FixedCaster, false, Completion::Park).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn variant_summon_keeps_the_caster_clock_after_parking_and_reload(db: PgPool) {
    exercise_timer(&db, Profile::Variant, false, Completion::Park).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn unmarked_fixed_summon_keeps_its_legacy_encounter_deadline(db: PgPool) {
    exercise_timer(&db, Profile::FixedLegacy, false, Completion::Park).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn delayed_fixed_summon_preserves_the_clock_started_by_the_cast(db: PgPool) {
    exercise_timer(&db, Profile::FixedCaster, true, Completion::Park).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn delayed_variant_summon_preserves_the_clock_started_by_the_cast(db: PgPool) {
    exercise_timer(&db, Profile::Variant, true, Completion::Park).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn active_fixed_summon_expiration_retires_only_linked_focus_and_effects(db: PgPool) {
    exercise_timer(&db, Profile::FixedCaster, false, Completion::Active).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn active_variant_summon_expiration_retires_its_linked_focus(db: PgPool) {
    exercise_timer(&db, Profile::Variant, false, Completion::Active).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn active_legacy_summon_expiration_keeps_the_separate_focus(db: PgPool) {
    exercise_timer(&db, Profile::FixedLegacy, false, Completion::Active).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn active_summon_expiration_does_not_end_replacement_focus(db: PgPool) {
    exercise_timer(
        &db,
        Profile::FixedCaster,
        false,
        Completion::ActiveAfterReplacement,
    )
    .await;
}
