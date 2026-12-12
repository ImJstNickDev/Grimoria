use super::qualified::Catalog;
use super::*;

const MOUNT: &str = "spell.phb-2024.fixture-recast-mount";
const WARD: &str = "spell.phb-2024.fixture-independent-ward";
const SOURCE: &str = "option.phb-2024.fixture-recast-source";
const BLOCK: &str = "creature.phb-2024.fixture-recast-beast";

fn reference(entry: &str, version: &str, revision: i32) -> Value {
    json!({"entryId":entry,"packId":"official.phb-2024","packVersion":version,"revision":revision})
}

async fn definitions(db: &PgPool, catalog: &Catalog, version: &str, revision: i32) {
    catalog
        .entry(
            db,
            BLOCK,
            "creature",
            revision,
            json!({"statBlock":{"type":"beast",
            "armorClassFormula":{"base":10,"input":{"kind":"castLevel"}},
            "castHitPointsFormula":{"base":25,"minimumLevel":2,"perLevelAboveMinimum":10}}}),
            false,
        )
        .await;
    catalog
        .entry(
            db,
            SOURCE,
            "option",
            revision,
            json!({"spellGrants":[MOUNT, WARD].map(|spell| json!({
                "version":1,"target":spell,"minLevel":1,"edition":"2024","ability":"cha",
                "castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"
            }))}),
            true,
        )
        .await;
    for (index, spell) in [MOUNT, WARD].into_iter().enumerate() {
        let mut profile = json!({"version":1,"initiative":"withController","rangeFeet":30,
            "maxActive":1,"endsAtZero":true,"persistsBetweenEncounters":true,
            "statBlock":reference(BLOCK,version,revision)});
        if spell == MOUNT {
            profile["recast"] = json!("replaceActive");
        }
        catalog
            .entry(
                db,
                spell,
                "spell",
                revision,
                json!({"level":2,
                "range":{"kind":"distance","feet":30},"castingTime":{"amount":1,"unit":"action"},
                "duration":{"kind":"instantaneous"},"concentration":false,
                "components":{"verbal":true},"summon":profile}),
                true,
            )
            .await;
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES($1,$2,$3,$1,$4)")
            .bind(catalog.release).bind(SOURCE).bind(format!("/spellGrants/{index}/target")).bind(spell)
            .execute(db).await.unwrap();
    }
}

async fn pin_spell_access(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    character: Uuid,
    version: &str,
    revision: i32,
) {
    for entry in [SOURCE, MOUNT, WARD] {
        catalog.pin(db, table, character, entry, revision).await;
    }
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(SOURCE,version,revision)}}]}))
        .execute(db).await.unwrap();
}

struct Caster<'a> {
    table: &'a Table,
    actor: &'a Actor,
    character: Uuid,
    slot: Uuid,
}

impl Caster<'_> {
    async fn prepare(&self, spell: &str, version: &str, revision: i32, in_turn: bool) -> Value {
        let path = format!("/characters/{}/magic", self.character);
        let (status, options) = self
            .table
            .request(
                self.actor,
                Method::POST,
                &format!("{path}/options"),
                Some(&json!({"spell":reference(spell,version,revision)})),
            )
            .await;
        assert_eq!(status, 200, "options {spell}: {options}");
        let mut selection = json!({"spell":reference(spell,version,revision),
            "source":reference(SOURCE,version,revision),"mode":"slot","level":2,"resourceId":self.slot,
            "attestations":{"voice":true}});
        if in_turn {
            selection["turnPool"] = json!("action");
        }
        let mut command = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedRevision":options["revision"],"expectedSessionId":options["sessionId"],
            "expectedMembershipEpoch":options["membershipEpoch"],"operation":{"kind":"prepare",
                "selection":selection,"expectedTurn":options["expectedTurn"],
                "expectedConcentrationId":options["concentrationId"]}});
        let (status, prepared) = self
            .table
            .request(
                self.actor,
                Method::POST,
                &format!("{path}/commands"),
                Some(&command),
            )
            .await;
        assert_eq!(status, 200, "prepare {spell}: {prepared}");
        command["commandId"] = json!(Uuid::new_v4());
        command["operation"] = json!({"kind":"confirm","intentId":prepared["intentId"],
            "intentRevision":prepared["intentRevision"]});
        command
    }

    async fn confirm(&self, command: &Value, expected: u16) -> Value {
        let path = format!("/characters/{}/magic/commands", self.character);
        let (status, receipt) = self
            .table
            .request(self.actor, Method::POST, &path, Some(command))
            .await;
        assert_eq!(status, expected, "confirm: {receipt}");
        if expected == 200 {
            assert_eq!(receipt["status"], "confirmed");
            assert_eq!(
                self.table
                    .request(self.actor, Method::POST, &path, Some(command))
                    .await,
                (status, receipt.clone()),
                "confirm replay"
            );
        }
        receipt
    }
}

fn placement(cast: &Value, unoccupied: bool) -> Value {
    json!({"source":{"kind":"cast","castId":cast["intentId"],"castRevision":cast["intentRevision"]},
        "placement":{"position":"Spazio libero","unoccupied":unoccupied,"distanceFeet":10}})
}

fn participants(view: &Value) -> &[Value] {
    view["active"]["participants"].as_array().unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn confirmed_recast_retires_active_and_parked_summons_and_supersedes_pending_placements(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let characters = [
        table.character(&db, &table.player, 18).await,
        table.character(&db, &table.other, 18).await,
    ];
    let slots = [Uuid::new_v4(), Uuid::new_v4()];
    let catalog = Catalog::install(&db, &table).await;
    definitions(&db, &catalog, "1.3.0", 1).await;
    for (character, slot) in characters.into_iter().zip(slots) {
        pin_spell_access(&db, &table, &catalog, character, "1.3.0", 1).await;
        sqlx::query("UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1")
            .bind(character).bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":2,"maximum":8,"current":8}]}))
            .execute(&db).await.unwrap();
    }
    let caster = Caster {
        table: &table,
        actor: &table.player,
        character: characters[0],
        slot: slots[0],
    };
    let other = Caster {
        table: &table,
        actor: &table.other,
        character: characters[1],
        slot: slots[1],
    };
    let combat = async |actor: &Actor| -> Value {
        let (status, view) = table.request(actor, Method::GET, "/combat", None).await;
        assert_eq!(status, 200, "combat: {view}");
        view
    };
    let command = async |kind: &str, payload: Value, expected: u16| -> Value {
        let view = combat(&table.dm).await;
        let body = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
            "encounterId":view["active"]["id"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
        let (status, result) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
            .await;
        assert_eq!(status, expected, "{kind}: {result}");
        result
    };
    let initial = caster
        .confirm(&caster.prepare(MOUNT, "1.3.0", 1, false).await, 200)
        .await;
    let ordinary = caster
        .confirm(&caster.prepare(WARD, "1.3.0", 1, false).await, 200)
        .await;
    let independent = other
        .confirm(&other.prepare(MOUNT, "1.3.0", 1, false).await, 200)
        .await;
    command(
        "startEncounter",
        json!({"title":"Incontro iniziale","mode":"hidden","characters":characters}),
        200,
    )
    .await;
    for i in [0, 1] {
        let view = combat(&table.dm).await;
        let row = participants(&view)
            .iter()
            .find(|p| p["characterId"] == json!(characters[i]))
            .unwrap();
        command(
            "initiative",
            json!({"rowId":row["rowId"],"total":20-i}),
            200,
        )
        .await;
    }
    command("startTurns", json!({}), 200).await;
    for cast in [&initial, &ordinary, &independent] {
        command("summon", placement(cast, true), 200).await;
    }
    let original = combat(&table.dm).await;
    let ids: Vec<_> = participants(&original)
        .iter()
        .filter(|p| p["kind"] == "summon")
        .map(|p| p["id"].clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let first = &ids[0];
    let waiting = caster.prepare(MOUNT, "1.3.0", 1, true).await;
    let mut stale = waiting.clone();
    stale["commandId"] = json!(Uuid::new_v4());
    stale["operation"]["intentRevision"] = json!(0);
    caster.confirm(&stale, 409).await;
    assert!(
        participants(&combat(&table.dm).await)
            .iter()
            .any(|p| &p["id"] == first)
    );
    let replacement = caster.confirm(&waiting, 200).await;
    let view = combat(&table.dm).await;
    assert!(!participants(&view).iter().any(|p| &p["id"] == first));
    for id in &ids[1..] {
        assert!(participants(&view).iter().any(|p| &p["id"] == id));
    }
    assert!(
        !combat(&table.other)
            .await
            .to_string()
            .contains(first.as_str().unwrap())
    );
    command("summon", placement(&replacement, false), 400).await;
    assert!(
        !participants(&combat(&table.dm).await)
            .iter()
            .any(|p| &p["id"] == first)
    );
    command("summon", placement(&replacement, true), 200).await;
    let after_placement = combat(&table.dm).await;
    let current = participants(&after_placement)
        .iter()
        .find(|p| p["kind"] == "summon" && !ids.contains(&p["id"]))
        .unwrap();
    let parked_id = current["id"].clone();
    command("conclude", json!({}), 200).await;

    let catalog = catalog.successor(&db, &table).await;
    definitions(&db, &catalog, "1.4.0", 2).await;
    pin_spell_access(&db, &table, &catalog, caster.character, "1.4.0", 2).await;
    let pending = caster
        .confirm(&caster.prepare(MOUNT, "1.4.0", 2, false).await, 200)
        .await;
    let latest = caster
        .confirm(&caster.prepare(MOUNT, "1.4.0", 2, false).await, 200)
        .await;
    let (status, options) = table
        .request(&table.dm, Method::GET, "/combat/summons", None)
        .await;
    assert_eq!(status, 200, "parked options: {options}");
    let parked = options["parked"].as_array().unwrap();
    assert_eq!(parked.len(), 2);
    assert!(!parked.iter().any(|p| p["summonId"] == parked_id));
    for id in &ids[1..] {
        assert!(parked.iter().any(|p| &p["summonId"] == id));
    }
    let identity = |raw: &Value| Uuid::parse_str(raw.as_str().unwrap()).unwrap();
    for (former, replacing) in [
        (&initial, &replacement),
        (&replacement, &pending),
        (&pending, &latest),
    ] {
        let linked: Uuid =
            sqlx::query_scalar("SELECT summon_superseded_by FROM grimoria.magic_casts WHERE id=$1")
                .bind(identity(&former["intentId"]))
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(linked, identity(&replacing["intentId"]));
    }
    let reason: String =
        sqlx::query_scalar("SELECT end_reason FROM grimoria.combat_summons WHERE id=$1")
            .bind(identity(&parked_id))
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(reason, "replaced");
    command(
        "startEncounter",
        json!({"title":"Incontro successivo","mode":"hidden","characters":characters}),
        200,
    )
    .await;
    command(
        "restoreSummon",
        json!({"summonId":parked_id,"position":"Qui","unoccupied":true}),
        404,
    )
    .await;
    command("summon", placement(&pending, true), 409).await;
    command("summon", placement(&latest, true), 200).await;
    command("summon", placement(&latest, true), 409).await;
    let view = combat(&table.dm).await;
    let finished = participants(&view)
        .iter()
        .find(|p| p["kind"] == "summon")
        .unwrap();
    assert_ne!(finished["id"], parked_id);
    assert_eq!(
        finished["reference"],
        json!({"entryId":BLOCK,"releaseId":catalog.release,"revision":2})
    );
    assert_eq!(finished["hp"], 25);
    assert_eq!(finished["armorClass"], 12);
}
