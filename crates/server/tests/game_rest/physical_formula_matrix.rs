//! Qualification against externally supplied, verified private pack archives.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Archive {
    pub(super) id: String,
    path: PathBuf,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    reference: Value,
    entry_digest: String,
    formula: Value,
    target_limit: Option<Value>,
    level: u32,
    damage_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Matrix {
    schema_version: u32,
    lock_path: PathBuf,
    lock_sha256: String,
    classes: BTreeMap<String, Value>,
    archives: Vec<Archive>,
    cases: Vec<Case>,
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) async fn install(
    db: &PgPool,
    table: &Table,
    archives: &[Archive],
) -> BTreeMap<String, Uuid> {
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.id)
        .execute(db)
        .await
        .unwrap();
    let mut ids = BTreeMap::new();
    for archive in archives {
        let bytes = fs::read(&archive.path).unwrap();
        assert_eq!(digest(&bytes), archive.sha256, "{}", archive.id);
        let response = table
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/admin/catalog/install")
                    .header(header::COOKIE, &table.dm.cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"archiveBase64":STANDARD.encode(bytes)}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let code = response.status();
        let payload: Value = serde_json::from_slice(
            &to_bytes(response.into_body(), 4 * 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(code, 200, "{}: {payload}", archive.id);
        ids.insert(archive.id.clone(), parse_id(&payload["releaseId"]));
    }
    ids
}

fn parse_id(raw: &Value) -> Uuid {
    Uuid::parse_str(raw.as_str().unwrap()).unwrap()
}

pub(super) async fn activate(table: &Table, releases: &[Uuid]) {
    let (status, lock) = table
        .request(
            &table.dm,
            Method::PUT,
            "/catalog/lock",
            Some(&json!({
                "ruleset":"2024","releaseIds":releases,"expectedReleaseIds":[],
            })),
        )
        .await;
    assert_eq!(status, 200, "{lock}");
}

async fn pin(db: &PgPool, table: &Table, character: Uuid, reference: &Value, release: Uuid) {
    sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES ($1,$2,$3,$4,'character-test',$5,$6,$7)")
        .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player.id).bind(character).bind(release)
        .bind(reference["entryId"].as_str().unwrap()).bind(reference["revision"].as_i64().unwrap() as i32)
        .execute(db).await.unwrap();
}

async fn seed_materials(db: &PgPool, table: &Table, character: Uuid, releases: &[Uuid]) {
    let items: Vec<(Uuid,String,Value)> = sqlx::query_as("SELECT DISTINCT ON (e.release_id,e.entry_id) e.release_id,e.entry_id,e.entry
        FROM grimoria.catalog_relations r JOIN grimoria.catalog_entry_details e
          ON e.release_id=r.target_release_id AND e.entry_id=r.target_entry_id
        WHERE r.release_id=ANY($1) AND r.kind LIKE '/components/material/%/target' AND e.kind!='currency'")
        .bind(releases).fetch_all(db).await.unwrap();
    for (release, id, row) in items {
        let (pack, version): (String, String) =
            sqlx::query_as("SELECT pack_id,version FROM grimoria.catalog_releases WHERE id=$1")
                .bind(release)
                .fetch_one(db)
                .await
                .unwrap();
        let name = row["translations"]["en"]["name"].as_str().unwrap_or(&id);
        let definition = json!({"name":name,"reference":{"packId":pack,"packVersion":version,"entryId":id,"revision":row["revision"]},
            "mechanics":{"kind":row["kind"],"releaseId":release,"data":row["data"]}});
        sqlx::query(
            "INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition)
            VALUES($1,$2,$3,50,$4)",
        )
        .bind(Uuid::new_v4())
        .bind(table.campaign)
        .bind(character)
        .bind(definition)
        .execute(db)
        .await
        .unwrap();
    }
}

pub(super) async fn seed_caster(
    db: &PgPool,
    table: &Table,
    class: &Value,
    spells: &[&Value],
    release_ids: &BTreeMap<String, Uuid>,
    char_level: u32,
) -> (Uuid, BTreeMap<u32, (Uuid, u32)>) {
    let caster = table.character(db, &table.player, 18).await;
    let pins = std::iter::once(class).chain(spells.iter().copied());
    for reference in pins {
        pin(
            db,
            table,
            caster,
            reference,
            release_ids[reference["packId"].as_str().unwrap()],
        )
        .await;
    }
    let resources = (1..=9)
        .map(|rank| (rank, (Uuid::new_v4(), spells.len() as u32 * 2)))
        .collect::<BTreeMap<_, _>>();
    let list = resources.iter().map(|(rank, (id, count))| {
        json!({"id":id,"kind":"spellSlot","slotLevel":rank,"current":count,"maximum":count})
    }).collect::<Vec<_>>();
    let source_key = format!(
        "{}@{}@{}@{}",
        class["entryId"].as_str().unwrap(),
        class["packId"].as_str().unwrap(),
        class["packVersion"].as_str().unwrap(),
        class["revision"]
    );
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[class]}))
        .bind(json!({"spellSelectionTracks":{format!("{source_key}/spells-prepared"):spells}}))
        .bind(json!({"level":char_level,"abilityScores":{"strength":10,"dexterity":10,"constitution":10,
            "intelligence":16,"wisdom":10,"charisma":10},"resources":list})).execute(db).await.unwrap();
    seed_materials(
        db,
        table,
        caster,
        &release_ids.values().copied().collect::<Vec<_>>(),
    )
    .await;
    (caster, resources)
}

fn effective_at(steps: &Value, rank: u32) -> &Value {
    steps
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|step| step["at"].as_u64().unwrap() <= rank as u64)
        .unwrap()
}

fn test_roll(case: &Case, rank: u32, char_level: u32) -> Value {
    let level = if case.formula["scale"] == "characterLevel" {
        char_level
    } else {
        rank
    };
    let expected = effective_at(&case.formula["steps"], level);
    let bonus = expected["bonus"].as_i64().unwrap_or_default()
        + if case.formula["addCastingModifier"] == true {
            3
        } else {
            0
        };
    json!({"kind":case.formula["kind"],"count":expected["count"],"sides":expected["sides"],"bonus":bonus})
}

fn test_limit(case: &Case, rank: u32, char_level: u32) -> Option<Value> {
    let limit = case.target_limit.as_ref()?;
    let at = if limit["scale"] == "characterLevel" {
        char_level
    } else {
        rank
    };
    let maximum = &effective_at(&limit["steps"], at)["maximum"];
    Some(json!({"kind":limit["kind"],"maximum":maximum}))
}

pub(super) fn command(table: &Table, context: &Value, revision: Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":revision,
        "expectedSessionId":table.session,"expectedMembershipEpoch":context["membershipEpoch"],"operation":operation})
}

pub(super) async fn ok(
    table: &Table,
    actor: &Actor,
    method: Method,
    path: &str,
    body: Option<&Value>,
    case: &str,
) -> Value {
    let (status, result) = table.request(actor, method, path, body).await;
    assert_eq!(status, 200, "{case}: {path}: {result}");
    result
}

async fn case_rank(
    table: &Table,
    path: &str,
    context: &Value,
    case: &Case,
    option: &Value,
    target: Uuid,
    char_level: u32,
) -> Value {
    let id = case.reference["entryId"].as_str().unwrap();
    let rank = option["level"].as_u64().unwrap() as u32;
    let expected = test_roll(case, rank, char_level);
    let mut selection = json!({"spell":case.reference,"source":option["source"],"mode":option["mode"],"level":rank,"resourceId":option["resourceId"],
        "targets":[{"kind":"area","text":"Zona del tavolo di prova"}],
        "attestations":{"voice":true,"hands":true,"material":true,"castingTime":true,"tableTurn":true,"armorTraining":true}});
    if let Some(material) = context["materials"]
        .as_array()
        .and_then(|materials| materials.first())
    {
        selection["materialId"] = material["id"].clone();
    }
    let preview_path = format!("{path}/magic/preview");
    let send_preview = json!({"selection":selection});
    let preview = ok(
        table,
        &table.player,
        Method::POST,
        &preview_path,
        Some(&send_preview),
        id,
    )
    .await;
    assert_eq!(preview["ready"], true, "{id} rank {rank}: {preview}");
    assert_eq!(preview["option"]["formula"], expected, "{id} rank {rank}");
    let mut maximum = None;
    if let Some(limit) = test_limit(case, rank, char_level) {
        let cap = limit["maximum"].as_u64().unwrap();
        assert_eq!(preview["option"]["targetLimit"], limit, "{id} rank {rank}");
        let mut too_many = selection.clone();
        too_many["targets"] = json!((0..=cap).map(|candidate| json!({"kind":"description","text":format!("Bersaglio {candidate}")})).collect::<Vec<_>>());
        assert_eq!(
            table
                .request(
                    &table.player,
                    Method::POST,
                    &preview_path,
                    Some(&json!({"selection":too_many}))
                )
                .await
                .0,
            400,
            "{id} has a target limit"
        );
        maximum = Some(cap);
    }
    let commands_path = format!("{path}/magic/commands");
    let prepare = command(
        table,
        context,
        preview["revision"].clone(),
        json!({"kind":"prepare","expectedTurn":preview["expectedTurn"],
        "expectedConcentrationId":preview["concentrationId"],"selection":selection}),
    );
    let prepared = ok(
        table,
        &table.player,
        Method::POST,
        &commands_path,
        Some(&prepare),
        id,
    )
    .await;
    let confirm = command(
        table,
        context,
        preview["revision"].clone(),
        json!({"kind":"confirm","intentId":prepared["intentId"],
        "intentRevision":prepared["intentRevision"],"replaceConcentration":preview["replacesConcentration"]==true}),
    );
    let confirmed = ok(
        table,
        &table.player,
        Method::POST,
        &commands_path,
        Some(&confirm),
        id,
    )
    .await;
    assert_eq!(confirmed["status"], "confirmed", "{id}: {confirmed}");
    assert_eq!(
        ok(
            table,
            &table.player,
            Method::POST,
            &commands_path,
            Some(&confirm),
            id
        )
        .await,
        confirmed
    );
    let result_kind = expected["kind"].as_str().unwrap();
    let count = expected["count"].as_u64().unwrap();
    let sides = expected["sides"].as_u64().unwrap();
    let bonus = expected["bonus"].as_i64().unwrap();
    let rolled = count as i64 * 2 + bonus;
    let dice = json!(
        (0..count)
            .map(|_| json!({"sides":sides,"value":2}))
            .collect::<Vec<_>>()
    );
    let report = |kind: &str, total, dice: Value| {
        command(
            table,
            context,
            confirmed["revision"].clone(),
            json!({"kind":"report",
        "intentId":confirmed["intentId"],"intentRevision":confirmed["intentRevision"],"total":total,"resultKind":kind,"dice":dice}),
        )
    };
    let opposite = if result_kind == "damage" {
        "healing"
    } else {
        "damage"
    };
    for wrong in [
        report(opposite, rolled, dice.clone()),
        report(result_kind, (count * sides) as i64 + bonus + 1, json!([])),
    ] {
        assert_eq!(
            table
                .request(&table.player, Method::POST, &commands_path, Some(&wrong))
                .await
                .0,
            400,
            "{id} rejects invalid physical result"
        );
    }
    let reported = ok(
        table,
        &table.player,
        Method::POST,
        &commands_path,
        Some(&report(result_kind, rolled, dice)),
        id,
    )
    .await;
    assert_eq!(reported["status"], "resolved", "{id}");
    let cast_id = confirmed["intentId"].as_str().unwrap();
    let health_path = format!("/magic/{cast_id}/health");
    assert_eq!(
        table
            .request(&table.player, Method::GET, &health_path, None)
            .await
            .0,
        403
    );
    let panel = ok(table, &table.dm, Method::GET, &health_path, None, id).await;
    let result = &panel["results"][0];
    assert_eq!(result["reportedTotal"], rolled, "{id}");
    assert_eq!(result["kind"], result_kind, "{id}");
    let selected = result["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(target))
        .unwrap();
    let effect = if result_kind == "healing" {
        json!({"kind":"heal","amount":rolled})
    } else {
        json!({"kind":"damage","basis":"final","parts":[{"type":case.damage_type,"amount":rolled}]})
    };
    let mut hp = command(table, &panel, selected["revision"].clone(), effect);
    hp["castResult"] = json!({"castId":cast_id,"resultIndex":0,"reportedTotal":rolled});
    let hp_path = format!("/characters/{target}/hp");
    let receipt = ok(table, &table.dm, Method::POST, &hp_path, Some(&hp), id).await;
    assert_eq!(
        ok(table, &table.dm, Method::POST, &hp_path, Some(&hp), id).await,
        receipt
    );
    let settled = ok(table, &table.dm, Method::GET, &health_path, None, id).await;
    assert_eq!(
        settled["results"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(target))
            .unwrap()["settled"]["effectiveAmount"],
        rolled,
        "{id}"
    );
    if maximum == Some(1)
        && let Some(other) = result["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] != json!(target))
    {
        let mut exceeded = hp;
        exceeded["expectedRevision"] = other["revision"].clone();
        exceeded["commandId"] = json!(Uuid::new_v4());
        let route = format!("/characters/{}/hp", other["id"].as_str().unwrap());
        assert_eq!(
            table
                .request(&table.dm, Method::POST, &route, Some(&exceeded))
                .await
                .0,
            409,
            "{id} bounds resolved recipients"
        );
    }
    json!({"level":rank,"characterLevel":char_level,"rolled":rolled,"formula":expected,"targetLimit":maximum,
        "settled":rolled,"wrongKindDenied":true,"impossibleTotalDenied":true,"receiptReplay":true})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL and an exact private formula matrix"]
async fn physical_formula_matrix_checks_exact_imports_through_cast_and_health(db: PgPool) {
    let path = std::env::var_os("GRIMORIA_QA_FORMULAS")
        .map(PathBuf::from)
        .expect("Set GRIMORIA_QA_FORMULAS");
    let input = fs::read(path).unwrap();
    let matrix: Matrix = serde_json::from_slice(&input).unwrap();
    assert_eq!(matrix.schema_version, 1);
    assert_eq!(
        digest(&fs::read(&matrix.lock_path).unwrap()),
        matrix.lock_sha256
    );
    assert!(!matrix.cases.is_empty());
    let installer = Table::new(&db).await;
    let releases = install(&db, &installer, &matrix.archives).await;
    let mut observations = Vec::new();
    for edition in ["2014", "2024"] {
        let class = &matrix.classes[edition];
        let sequence = matrix
            .archives
            .iter()
            .filter(|archive| edition == "2024" || archive.id == "official.phb-2014")
            .map(|archive| releases[&archive.id])
            .collect::<Vec<_>>();
        for char_level in [1, 5, 11, 17] {
            let full = matrix
                .cases
                .iter()
                .filter(|case| {
                    let pack = case.reference["packId"].as_str().unwrap();
                    let group = if pack == "official.phb-2014" {
                        "2014"
                    } else {
                        "2024"
                    };
                    group == edition && (char_level == 17 || case.level == 0)
                })
                .collect::<Vec<_>>();
            if full.is_empty() {
                continue;
            }
            let table = Table::new(&db).await;
            activate(&table, &sequence).await;
            let spells = full.iter().map(|case| &case.reference).collect::<Vec<_>>();
            let (caster, mut balances) =
                seed_caster(&db, &table, class, &spells, &releases, char_level).await;
            let target = table.character(&db, &table.other, 18).await;
            sqlx::query(
                "UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=$1",
            )
            .bind(target)
            .bind(json!({"hitPoints":{"current":8000,"maximum":30000,"temporary":0}}))
            .execute(&db)
            .await
            .unwrap();
            let caster_path = format!("/characters/{caster}");
            let options_path = format!("{caster_path}/magic/options");
            for case in full {
                let reference = &case.reference;
                let entry = reference["entryId"].as_str().unwrap();
                let show = ok(
                    &table,
                    &table.player,
                    Method::POST,
                    &options_path,
                    Some(&json!({"spell":reference})),
                    entry,
                )
                .await;
                let options = show["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["mode"] == if case.level == 0 { "cantrip" } else { "slot" })
                    .collect::<Vec<_>>();
                assert_eq!(
                    options.len(),
                    if case.level == 0 {
                        1
                    } else {
                        10 - case.level as usize
                    },
                    "{entry}: {show}"
                );
                for option in &options {
                    let rank = option["level"].as_u64().unwrap() as u32;
                    assert_eq!(
                        option["formula"],
                        test_roll(case, rank, char_level),
                        "{entry} rank {rank}"
                    );
                    assert_eq!(
                        option["targetLimit"],
                        test_limit(case, rank, char_level).unwrap_or(Value::Null),
                        "{entry} rank {rank}"
                    );
                }
                let mut ranks = vec![case.level];
                if case.level > 0 && case.level < 9 {
                    ranks.push(9);
                }
                let mut seen = Vec::new();
                for rank in ranks {
                    let show = ok(
                        &table,
                        &table.player,
                        Method::POST,
                        &options_path,
                        Some(&json!({"spell":reference})),
                        entry,
                    )
                    .await;
                    let option = show["options"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|row| {
                            row["mode"] == if rank == 0 { "cantrip" } else { "slot" }
                                && row["level"] == rank
                        })
                        .unwrap();
                    seen.push(
                        case_rank(
                            &table,
                            &caster_path,
                            &show,
                            case,
                            option,
                            target,
                            char_level,
                        )
                        .await,
                    );
                    if let Some((id, current)) = balances.get_mut(&rank) {
                        *current -= 1;
                        let persisted:i32=sqlx::query_scalar("SELECT (row->>'current')::integer FROM grimoria.character_sheets
                            CROSS JOIN LATERAL jsonb_array_elements(state->'resources') row WHERE character_id=$1 AND row->>'id'=$2::text")
                            .bind(caster).bind(*id).fetch_one(&db).await.unwrap();
                        assert_eq!(
                            persisted, *current as i32,
                            "{entry}: exactly one slot per commit"
                        );
                    }
                }
                println!(
                    "FORMULA-CASE {entry} rev {} level {char_level}",
                    reference["revision"]
                );
                observations.push(json!({"reference":reference,"entryDigest":case.entry_digest,"characterLevel":char_level,
                    "expectedOptions":options.len(),"observed":seen}));
            }
        }
    }
    if let Some(output) = std::env::var_os("GRIMORIA_QA_FORMULA_RESULT") {
        fs::write(
            Path::new(&output),
            serde_json::to_vec_pretty(&json!({"schemaVersion":1,"lockSha256":matrix.lock_sha256,
            "matrixSha256":digest(&input),"cases":observations}))
            .unwrap(),
        )
        .unwrap();
    }
}
