//! Qualification using exact, externally supplied pack archives.
use super::physical_formula_matrix::{
    Archive, activate, command, digest, install, ok, seed_caster,
};
use super::*;
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    reference: Value,
    entry_digest: String,
    level: u8,
    damage_profile: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Matrix {
    schema_version: u32,
    lock_path: PathBuf,
    lock_sha256: String,
    archives: Vec<Archive>,
    classes: BTreeMap<String, Value>,
    cases: Vec<Case>,
}

fn expected(case: &Case, rank: u8, chosen: Option<usize>) -> Vec<Value> {
    case.damage_profile["components"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(index, component)| {
            let step = component["steps"]
                .as_array()
                .unwrap()
                .iter()
                .rev()
                .find(|step| step["at"].as_u64().unwrap() <= u64::from(rank))
                .unwrap();
            let increase = if chosen == Some(index) {
                u64::from(rank - case.level)
                    * case.damage_profile["upcastChoice"]["countPerLevel"]
                        .as_u64()
                        .unwrap()
            } else {
                0
            };
            json!({"types":component["types"],"count":step["count"].as_u64().unwrap()+increase,
            "sides":step["sides"],"bonus":step["bonus"].as_i64().unwrap_or_default()})
        })
        .collect()
}

async fn run_cast(
    table: &Table,
    caster: Uuid,
    target: Uuid,
    case: &Case,
    rank: u8,
    chosen: Option<usize>,
) -> Value {
    let id = case.reference["entryId"].as_str().unwrap();
    let path = format!("/characters/{caster}/magic");
    let options = ok(
        table,
        &table.player,
        Method::POST,
        &format!("{path}/options"),
        Some(&json!({"spell":case.reference})),
        id,
    )
    .await;
    let option = options["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["mode"] == "slot" && row["level"] == rank)
        .unwrap();
    let mut selection = json!({"spell":case.reference,"source":option["source"],"mode":"slot","level":rank,"resourceId":option["resourceId"],
        "targets":[{"kind":"area","text":"Zona del tavolo"}],"attestations":{"voice":true,"hands":true,"material":true,"armorTraining":true}});
    if let Some(selected) = chosen {
        selection["damageScalingComponent"] = json!(selected);
    }
    if let Some(material) = options["materials"]
        .as_array()
        .and_then(|rows| rows.first())
    {
        selection["materialId"] = material["id"].clone();
    }
    let preview = ok(
        table,
        &table.player,
        Method::POST,
        &format!("{path}/preview"),
        Some(&json!({"selection":selection})),
        id,
    )
    .await;
    assert_eq!(preview["ready"], true, "{id}: {preview}");
    let rolls = expected(case, rank, chosen);
    assert_eq!(
        preview["option"]["damageProfile"],
        json!(rolls),
        "{id} rank {rank}"
    );
    let post = format!("{path}/commands");
    let prepared = ok(table,&table.player,Method::POST,&post,Some(&command(table,&options,preview["revision"].clone(),json!({
        "kind":"prepare","expectedTurn":preview["expectedTurn"],"expectedConcentrationId":preview["concentrationId"],"selection":selection
    }))),id).await;
    let cast = &prepared["intentId"];
    let confirmed = ok(
        table,
        &table.player,
        Method::POST,
        &post,
        Some(&command(
            table,
            &options,
            preview["revision"].clone(),
            json!({
                "kind":"confirm","intentId":cast,"intentRevision":prepared["intentRevision"]
            }),
        )),
        id,
    )
    .await;
    let components = rolls
        .iter()
        .map(|roll| {
            let types = roll["types"].as_array().unwrap();
            let selected = if rank > case.level {
                types.last().unwrap()
            } else {
                &types[0]
            };
            let count = roll["count"].as_i64().unwrap();
            json!({"type":selected,"total":count*2+roll["bonus"].as_i64().unwrap(),
            "dice":(0..count).map(|_|json!({"sides":roll["sides"],"value":2})).collect::<Vec<_>>()})
        })
        .collect::<Vec<_>>();
    let total = components
        .iter()
        .map(|part| part["total"].as_i64().unwrap())
        .sum::<i64>();
    let report = command(
        table,
        &options,
        confirmed["revision"].clone(),
        json!({"kind":"report","intentId":cast,"intentRevision":confirmed["intentRevision"],
        "resultKind":"damage","total":total,"damageComponents":components}),
    );
    let recorded = ok(table, &table.player, Method::POST, &post, Some(&report), id).await;
    assert_eq!(recorded["status"], "resolved");
    let health = format!("/magic/{}/health", cast.as_str().unwrap());
    let panel = ok(table, &table.dm, Method::GET, &health, None, id).await;
    let result = &panel["results"][0];
    for (index, part) in components.iter().enumerate() {
        assert_eq!(part["total"], result["damageComponents"][index]["total"]);
        assert_eq!(part["type"], result["damageComponents"][index]["type"]);
    }
    let mut settled = Vec::new();
    for (recipient, divisor) in [(target, 1), (caster, 2)] {
        let target_view = result["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(recipient))
            .unwrap();
        let parts = components.iter().map(|part| json!({"type":part["type"],"amount":part["total"].as_i64().unwrap()/divisor})).collect::<Vec<_>>();
        let mut apply = command(
            table,
            &panel,
            target_view["revision"].clone(),
            json!({"kind":"damage","basis":"final","parts":parts}),
        );
        apply["castResult"] = json!({"castId":cast,"resultIndex":0,"reportedTotal":total,"castRevision":panel["castRevision"]});
        let receipt = ok(
            table,
            &table.dm,
            Method::POST,
            &format!("/characters/{recipient}/hp"),
            Some(&apply),
            id,
        )
        .await;
        let amount = parts
            .iter()
            .map(|part| part["amount"].as_i64().unwrap())
            .sum::<i64>();
        assert_eq!(receipt["resolution"]["totalDamage"], amount);
        settled.push(amount);
    }
    json!({"rank":rank,"scalingChoice":chosen,"components":components,"total":total,"settled":settled})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL and an exact private damage profile matrix"]
async fn simultaneous_damage_qualifies_the_exact_reviewed_spell_archives(db: PgPool) {
    let input = fs::read(
        std::env::var_os("GRIMORIA_QA_SIMULTANEOUS_DAMAGE")
            .expect("Set GRIMORIA_QA_SIMULTANEOUS_DAMAGE"),
    )
    .unwrap();
    let matrix: Matrix = serde_json::from_slice(&input).unwrap();
    assert_eq!(matrix.schema_version, 1);
    let lock = fs::read(&matrix.lock_path).unwrap();
    assert_eq!(digest(&lock), matrix.lock_sha256);
    let archives: Value = serde_json::from_slice(&lock).unwrap();
    for archive in &matrix.archives {
        assert_eq!(archives[&archive.id]["sha256"], archive.sha256);
    }
    let installer = Table::new(&db).await;
    let releases = install(&db, &installer, &matrix.archives).await;
    assert_eq!(matrix.cases.len(), 8);
    let mut observations = Vec::new();
    for edition in ["2014", "2024"] {
        let pack = format!("official.phb-{edition}");
        let cases = matrix
            .cases
            .iter()
            .filter(|case| case.reference["packId"] == pack)
            .collect::<Vec<_>>();
        assert_eq!(cases.len(), 4);
        let table = Table::new(&db).await;
        let sequence = matrix
            .archives
            .iter()
            .filter(|archive| edition == "2024" || archive.id == pack)
            .map(|archive| releases[&archive.id])
            .collect::<Vec<_>>();
        activate(&table, &sequence).await;
        let spell_refs = cases.iter().map(|case| &case.reference).collect::<Vec<_>>();
        let (caster, _) = seed_caster(
            &db,
            &table,
            &matrix.classes[edition],
            &spell_refs,
            &releases,
            17,
        )
        .await;
        let target = table.character(&db, &table.other, 18).await;
        sqlx::query(
            "UPDATE grimoria.character_sheets SET state=state||$2 WHERE character_id=ANY($1)",
        )
        .bind(vec![caster, target])
        .bind(json!({"hitPoints":{"current":10000,"maximum":10000,"temporary":0}}))
        .execute(&db)
        .await
        .unwrap();
        for case in cases {
            let id = case.reference["entryId"].as_str().unwrap();
            let options = ok(
                &table,
                &table.player,
                Method::POST,
                &format!("/characters/{caster}/magic/options"),
                Some(&json!({"spell":case.reference})),
                id,
            )
            .await;
            let offered = options["options"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["mode"] == "slot")
                .collect::<Vec<_>>();
            assert_eq!(offered.len(), usize::from(10 - case.level));
            for option in &offered {
                let rank = option["level"].as_u64().unwrap() as u8;
                assert_eq!(option["damageProfile"], json!(expected(case, rank, None)));
            }
            let mut casts = vec![run_cast(&table, caster, target, case, case.level, None).await];
            if case.level < 9 {
                if let Some(choices) = case.damage_profile["upcastChoice"]["components"].as_array()
                {
                    for index in choices {
                        casts.push(
                            run_cast(
                                &table,
                                caster,
                                target,
                                case,
                                9,
                                Some(index.as_u64().unwrap() as usize),
                            )
                            .await,
                        );
                    }
                } else {
                    casts.push(run_cast(&table, caster, target, case, 9, None).await);
                }
            }
            println!("SIMULTANEOUS-CASE {id} rev {}", case.reference["revision"]);
            observations.push(json!({"reference":case.reference,"entryDigest":case.entry_digest,"rankOptions":offered.len(),"casts":casts}));
        }
    }
    if let Some(output) = std::env::var_os("GRIMORIA_QA_SIMULTANEOUS_RESULT") {
        fs::write(
            output,
            serde_json::to_vec_pretty(&json!({"schemaVersion":1,"lockSha256":matrix.lock_sha256,
            "matrixSha256":digest(&input),"cases":observations}))
            .unwrap(),
        )
        .unwrap();
    }
}
