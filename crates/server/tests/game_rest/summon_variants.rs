use super::qualified::{Catalog, reference};
use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn confirmed_variant_and_cast_rank_bind_independent_summons_and_their_casters(db: PgPool) {
    let table = Table::new(&db).await;
    let characters = [
        table.character(&db, &table.player, 18).await,
        table.character(&db, &table.other, 18).await,
    ];
    let catalog = Catalog::install(&db, &table).await;
    let spell = "spell.phb-2024.fixture-summon";
    let source = "option.phb-2024.fixture-invocation";
    let land = "creature.phb-2024.fixture-land-spirit";
    let air = "creature.phb-2024.fixture-air-spirit";
    catalog.entry(&db,source,"option",1,json!({"spellGrants":[{"version":1,"target":spell,"minLevel":1,"edition":"2024",
        "ability":"wis","castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"}]}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":2,"range":{"kind":"distance","feet":90},"castingTime":{"amount":1,"unit":"action"},
        "duration":{"kind":"timed","amount":1,"unit":"hour"},"concentration":true,"components":{"verbal":true},
        "summon":{"version":1,"initiative":"afterController","rangeFeet":90,"endsAtZero":true,"endsOnDeath":true,
            "durationMinutes":60,"concentrationEnd":"dismiss","persistsBetweenEncounters":true,
            "variants":[{"id":"land","name":"Terra","statBlock":reference(land,1)},
                {"id":"air","name":"Aria","statBlock":reference(air,1)},
                {"id":"missing","name":"Revisione assente","statBlock":reference(air,2)}]}}),true).await;
    for (entry, base) in [(land, 30), (air, 20)] {
        catalog
            .entry(
                &db,
                entry,
                "creature",
                1,
                json!({"statBlock":{"type":"beast",
            "armorClassFormula":{"base":11,"input":{"kind":"castLevel"}},
            "castHitPointsFormula":{"base":base,"minimumLevel":2,"perLevelAboveMinimum":5}}}),
                false,
            )
            .await;
    }
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,'/spellGrants/0/target',$1,$3)").bind(catalog.release).bind(source).bind(spell).execute(&db).await.unwrap();
    let slots = [Uuid::new_v4(), Uuid::new_v4()];
    for ((character, slot), rank) in characters.into_iter().zip(slots).zip([2, 3]) {
        for entry in [source, spell] {
            catalog.pin(&db, &table, character, entry, 1).await;
        }
        sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1")
            .bind(character).bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
            .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":rank,"maximum":1,"current":1}]}))
            .execute(&db).await.unwrap();
    }
    let combat = async |actor: &Actor| -> Value {
        let (status, view) = table.request(actor, Method::GET, "/combat", None).await;
        assert_eq!(status, 200, "{view}");
        view
    };
    let command = async |kind: &str, payload: Value, expected: u16| -> Value {
        let view = combat(&table.dm).await;
        let body = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
            "encounterId":if kind=="endParkedSummon" {Value::Null} else {view["active"]["id"].clone()},
            "expectedRevision":if kind=="endParkedSummon" {0} else {view["active"]["revision"].as_i64().unwrap_or(0)},
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
        let (status, result) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
            .await;
        assert_eq!(status, expected, "{result}");
        if expected == 200 {
            assert_eq!(
                table
                    .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
                    .await,
                (status, result.clone())
            );
        }
        result
    };
    command(
        "startEncounter",
        json!({"title":"Prova delle varianti","mode":"hidden","characters":characters}),
        200,
    )
    .await;
    let initial = combat(&table.dm).await;
    for (i, caster) in characters.iter().enumerate() {
        let row = initial["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(caster))
            .unwrap();
        command(
            "initiative",
            json!({"rowId":row["rowId"],"total":20-i}),
            200,
        )
        .await;
    }
    command("startTurns", json!({}), 200).await;
    let mut created = Vec::new();
    let mut focuses = Vec::new();
    for ((i, actor), rank) in [&table.player, &table.other]
        .into_iter()
        .enumerate()
        .zip([2, 3])
    {
        let character = characters[i];
        let path = format!("/characters/{character}/magic");
        let (status, options) = table
            .request(
                actor,
                Method::POST,
                &format!("{path}/options"),
                Some(&json!({"spell":reference(spell,1)})),
            )
            .await;
        assert_eq!(status, 200, "{options}");
        assert_eq!(
            options["summonVariants"],
            json!([{"id":"land","name":"Terra"},{"id":"air","name":"Aria"}])
        );
        assert!(!options.to_string().contains(land));
        let mut selection = json!({"spell":reference(spell,1),"source":reference(source,1),"mode":"slot","level":rank,"resourceId":slots[i],
            "attestations":{"voice":true},"turnPool":"action"});
        let preview = async |value: &Value| {
            table
                .request(
                    actor,
                    Method::POST,
                    &format!("{path}/preview"),
                    Some(&json!({"selection":value})),
                )
                .await
        };
        assert_eq!(preview(&selection).await.1["ready"], false);
        selection["summonVariant"] = json!("missing");
        assert_eq!(preview(&selection).await.0, 400);
        selection["summonVariant"] = json!("land");
        assert_eq!(preview(&selection).await.1["ready"], true);
        let mut command_input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":options["revision"],
            "expectedSessionId":options["sessionId"],"expectedMembershipEpoch":options["membershipEpoch"],
            "operation":{"kind":"prepare","selection":selection,"expectedTurn":options["expectedTurn"],"expectedConcentrationId":options["concentrationId"]}});
        let (status, prepared) = table
            .request(
                actor,
                Method::POST,
                &format!("{path}/commands"),
                Some(&command_input),
            )
            .await;
        assert_eq!(status, 200, "{prepared}");
        command_input["commandId"] = json!(Uuid::new_v4());
        command_input["operation"] = json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":prepared["intentRevision"]});
        let (status, confirmed) = table
            .request(
                actor,
                Method::POST,
                &format!("{path}/commands"),
                Some(&command_input),
            )
            .await;
        assert_eq!(status, 200, "{confirmed}");
        assert_eq!(confirmed["status"], "confirmed");
        let (status, availability) = table
            .request(&table.dm, Method::GET, "/combat/summons", None)
            .await;
        assert_eq!(status, 200, "{availability}");
        assert_eq!(availability["casts"][0]["variantName"], "Terra");
        let payload = json!({"source":{"kind":"cast","castId":confirmed["intentId"],"castRevision":confirmed["intentRevision"]},
            "placement":{"position":"Spazio libero","distanceFeet":10,"unoccupied":true}});
        let mut tampered = payload.clone();
        tampered["summonVariant"] = json!("air");
        command("summon", tampered, 400).await;
        command("summon", payload.clone(), 200).await;
        command("summon", payload, 409).await;
        let view = combat(&table.dm).await;
        let creature = view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == "summon" && row["controller"] == json!(character))
            .unwrap();
        created.push(creature["id"].clone());
        assert_eq!(creature["reference"]["entryId"], land);
        assert_eq!(creature["reference"]["revision"], 1);
        assert_eq!(creature["controller"], json!(character));
        assert_eq!(creature["hp"], 30 + 5 * (rank - 2));
        assert_eq!(creature["armorClass"], 11 + rank);
        let rows = view["active"]["rows"].as_array().unwrap();
        let owner = rows
            .iter()
            .position(|row| row["id"] == creature["initiativeFollows"])
            .unwrap();
        assert_eq!(rows[owner + 1]["id"], creature["rowId"]);
        let focus:(Uuid,Value)=sqlx::query_as("SELECT id,duration FROM grimoria.character_concentrations WHERE character_id=$1 AND ended_at IS NULL")
            .bind(character).fetch_one(&db).await.unwrap();
        assert_eq!(focus.1["anchorCharacterId"], json!(character));
        assert_eq!(focus.1["roundsRemaining"], 600);
        focuses.push(focus.0);
        if i == 0 {
            command("nextTurn", json!({}), 200).await;
            command("nextTurn", json!({}), 200).await;
        }
    }
    let private = combat(&table.player).await;
    let visible = private["active"]["participants"].as_array().unwrap();
    assert!(
        visible
            .iter()
            .any(|row| row["id"] == created[0] && row["own"] == true)
    );
    assert!(!visible.iter().any(|row| row["id"] == created[1]));
    command("conclude", json!({}), 200).await;
    let (_, parked) = table
        .request(&table.dm, Method::GET, "/combat/summons", None)
        .await;
    assert_eq!(parked["parked"].as_array().unwrap().len(), 2);
    assert!(
        parked["parked"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["remainingRounds"] == 600)
    );
    command(
        "startEncounter",
        json!({"title":"Ripresa","mode":"hidden","characters":characters}),
        200,
    )
    .await;
    command("restoreSummon",json!({"summonId":created[0],"elapsedMinutes":4,"position":"Altra scena","unoccupied":true}),200).await;
    let retained: (Value,) = sqlx::query_as(
        "SELECT duration FROM grimoria.character_concentrations WHERE id=$1 AND ended_at IS NULL",
    )
    .bind(focuses[0])
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(retained.0["roundsRemaining"], 560);
    let view = combat(&table.dm).await;
    assert_eq!(retained.0["encounterId"], view["active"]["id"]);
    command(
        "endParkedSummon",
        json!({"summonId":created[1],"outcome":"expired","elapsedMinutes":60}),
        200,
    )
    .await;
    let ended: bool = sqlx::query_scalar(
        "SELECT ended_at IS NOT NULL FROM grimoria.character_concentrations WHERE id=$1",
    )
    .bind(focuses[1])
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(ended);
    assert!(
        combat(&table.dm).await["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == created[0])
    );
}
