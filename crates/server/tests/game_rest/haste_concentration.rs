use super::qualified::{Catalog, reference};
use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn replacing_self_haste_cannot_begin_concentration_when_its_consequence_incapacitates(
    db: PgPool,
) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 22).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-caster";
    let haste = "spell.phb-2024.fixture-self-haste";
    let spell = "spell.phb-2024.fixture-concentration";
    let class_ref = reference(class, 1);
    let haste_ref = reference(haste, 1);
    let spell_ref = reference(spell, 1);
    let release: Uuid = sqlx::query_scalar(
        "SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1",
    )
    .bind(table.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    let duration = json!({"kind":"timed","amount":1,"unit":"minute","endsOn":["elapsed","concentration-lost"]});
    catalog
        .entry(
            &db,
            class,
            "class",
            1,
            json!({"spellcasting":{"ability":"wis",
        "castPolicy":{"version":1,"edition":"2024","ritual":"prepared","focusTags":[]}}}),
            true,
        )
        .await;
    let after_end = json!({"version":1,"onEnd":{"kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"}});
    catalog.entry(&db,haste,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":duration,"concentration":true,
        "effectLifecycle":after_end}),true).await;
    catalog.entry(&db,spell,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":duration,"concentration":true}),true).await;
    for id in [class, haste, spell] {
        catalog.pin(&db, &table, character, id, 1).await;
    }
    let old = Uuid::new_v4();
    let charge = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
       (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
       VALUES($1,$2,$3,$4,$5,1,'2024')",
    )
    .bind(table.campaign)
    .bind(character)
    .bind(old)
    .bind(release)
    .bind(haste)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[class_ref]}))
        .bind(json!({"spellSelectionTracks":{format!("{class}@official.phb-2024@1.3.0@1/spells-prepared"):[spell_ref]}}))
        .bind(json!({"resources":[{"id":charge,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}],
            "effects":[{"id":Uuid::new_v4(),"reference":haste_ref,"sourceReleaseId":release,
                "operational":true,"concentration":true,"concentrationId":old,"lifecycle":after_end}]}))
        .execute(&db).await.unwrap();
    let path = format!("/characters/{character}/magic");
    let (status, options) = table
        .request(
            &table.player,
            Method::POST,
            &format!("{path}/options"),
            Some(&json!({"spell":spell_ref})),
        )
        .await;
    assert_eq!(status, 200, "{options}");
    assert_eq!(options["options"][0]["level"], 1);
    let selection = json!({"spell":spell_ref,"source":class_ref,"mode":"slot","level":1,
        "resourceId":charge,"targets":[{"kind":"self"}],"attestations":{"voice":true}});
    let cmd = |operation: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":1,"expectedSessionId":table.session,
        "expectedMembershipEpoch":options["membershipEpoch"],"operation":operation})
    };
    let commands = format!("{path}/commands");
    let (status,prepared) = table.request(&table.player,Method::POST,&commands,Some(&cmd(json!({
        "kind":"prepare","selection":selection,"expectedTurn":null,"expectedConcentrationId":old
    })))).await;
    assert_eq!(status, 200, "{prepared}");
    let confirm = cmd(json!({"kind":"confirm","intentId":prepared["intentId"],
        "intentRevision":1,"replaceConcentration":true}));
    let (status, replaced) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(status, 200, "{replaced}");
    assert_eq!(replaced["status"], "interrupted", "{replaced}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&confirm))
            .await
            .1,
        replaced
    );
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.character_concentrations
        WHERE character_id=$1 AND ended_at IS NULL",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(active, 0);
    let remaining: i32 = sqlx::query_scalar(
        "SELECT (state #>> '{resources,0,current}')::integer
        FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 0);
    let (_, effects) = table
        .request(
            &table.player,
            Method::GET,
            &format!("/characters/{character}/effects"),
            None,
        )
        .await;
    assert_eq!(effects["effects"][0]["condition"], "incapacitated");
}
