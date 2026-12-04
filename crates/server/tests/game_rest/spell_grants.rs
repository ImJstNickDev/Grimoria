use super::qualified::{Catalog, reference};
use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn class_scoped_spell_grant_spends_a_shared_pool_at_the_selected_rank(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 18).await;
    let catalog = Catalog::install(&db, &table).await;
    let class = "class.phb-2024.fixture-disciple";
    let another_class = "class.phb-2024.fixture-other-class";
    let source = "option.phb-2024.fixture-disciplined-lift";
    let legacy = "option.phb-2024.fixture-older-lift";
    let spell = "spell.phb-2024.fixture-lift";
    let resource = "resource.phb-2024.fixture-discipline-points";
    let spell_ref = reference(spell, 1);
    let pool = Uuid::new_v4();
    let grant = |entry| json!({"benefit":{"kind":"entry","entry":reference(entry,1)}});
    for (id, kind, data) in [
        (class, "class", json!({})),
        (another_class, "class", json!({})),
        (resource, "resource", json!({})),
        (
            spell,
            "spell",
            json!({"level":1,"range":{"kind":"touch"},"castingTime":{"amount":1,"unit":"action"},
            "duration":{"kind":"instantaneous"},"concentration":false,"components":{"verbal":true,"material":{"text":"Una fibra"}},
            "castFormula":{"version":1,"kind":"healing","scale":"castLevel","addCastingModifier":false,
                "steps":[{"at":1,"count":1,"sides":6},{"at":2,"count":2,"sides":6}]}}),
        ),
        (
            source,
            "option",
            json!({"spellGrants":[{"version":1,"target":spell,"class":{"target":class},"minLevel":3,
            "edition":"2014","ability":"wis","resource":{"target":resource,"amount":2},"castWithSlots":false,
            "freeComponents":"without-material","freeConcentration":"normal","targetScope":"self",
            "scaling":{"costPerLevel":1,"limits":[{"classLevel":5,"maximumCost":3},{"classLevel":9,"maximumCost":4},
                {"classLevel":13,"maximumCost":5},{"classLevel":17,"maximumCost":6}]}}]}),
        ),
        (
            legacy,
            "option",
            json!({"spellGrants":[{"version":1,"target":spell,"minLevel":1,"edition":"2014","ability":"wis",
            "resource":{"target":resource},"castWithSlots":false,"freeComponents":"none","freeConcentration":"normal"}]}),
        ),
    ] {
        catalog.entry(&db, id, kind, 1, data, true).await;
        catalog.pin(&db, &table, character, id, 1).await;
    }
    for (from, relationship, to) in [
        (source, "/spellGrants/0/target", spell),
        (legacy, "/spellGrants/0/target", spell),
        (source, "/spellGrants/0/resource/target", resource),
        (legacy, "/spellGrants/0/resource/target", resource),
        (source, "/spellGrants/0/class/target", class),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES($1,$2,$3,$1,$4)").bind(catalog.release).bind(from).bind(relationship).bind(to).execute(&db).await.unwrap();
    }
    let roster = |level: usize| {
        let classes = [
            vec![reference(another_class, 1); 20 - level],
            vec![reference(class, 1); level],
        ]
        .concat();
        json!({"classes":classes})
    };
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(roster(2)).bind(json!({"grants":[grant(source),grant(legacy)]}))
        .bind(json!({"level":20,"resources":[{"id":pool,"key":resource,"kind":"class","reference":reference(resource,1),"maximum":5,"current":5}]}))
        .execute(&db).await.unwrap();
    let base = format!("/characters/{character}/magic");
    let read_options = async || {
        let (status, result) = table
            .request(
                &table.player,
                Method::POST,
                &format!("{base}/options"),
                Some(&json!({"spell":spell_ref})),
            )
            .await;
        assert_eq!(status, 200, "{result}");
        result
    };
    let low = read_options().await;
    assert_eq!(low["options"].as_array().unwrap().len(), 1, "{low}");
    assert_eq!(low["options"][0]["source"]["entryId"], legacy);
    assert_eq!(low["options"][0]["cost"], 1);

    let set_level = async |level| {
        sqlx::query("UPDATE grimoria.character_sheets SET build=$2 WHERE character_id=$1")
            .bind(character)
            .bind(roster(level))
            .execute(&db)
            .await
            .unwrap()
    };
    for (class_level, cap) in [
        (4, 2),
        (5, 3),
        (8, 3),
        (9, 4),
        (12, 4),
        (13, 5),
        (16, 5),
        (17, 6),
    ] {
        set_level(class_level).await;
        let view = read_options().await;
        let ranks = view["options"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["source"]["entryId"] == source)
            .map(|row| {
                (
                    row["level"].as_u64().unwrap(),
                    row["cost"].as_u64().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            ranks,
            (2..=cap).map(|cost| (cost - 1, cost)).collect::<Vec<_>>(),
            "{view}"
        );
    }
    set_level(5).await;
    let view = read_options().await;

    let selection = |entry, target| {
        json!({"spell":spell_ref,"source":reference(entry,1),"mode":"resource",
        "level":if entry==source {2} else {1},"resourceId":pool,"targets":[target],"attestations":{"voice":true}})
    };
    let preview_path = format!("{base}/preview");
    let preview = async |choice: &Value| {
        table
            .request(
                &table.player,
                Method::POST,
                &preview_path,
                Some(&json!({"selection":choice})),
            )
            .await
    };
    let other = json!({"kind":"description","text":"Un altro partecipante"});
    assert_ne!(preview(&selection(source, other.clone())).await.0, 200);
    assert_eq!(preview(&selection(legacy, other)).await.0, 200);
    let choice = selection(source, json!({"kind":"self"}));
    let (status, projected) = preview(&choice).await;
    assert_eq!(status, 200, "{projected}");
    assert_eq!(projected["ready"], true, "{projected}");
    assert_eq!(projected["option"]["formula"]["count"], 2);
    assert_eq!(projected["option"]["cost"], 3);
    assert!(projected["option"]["components"].get("material").is_none());

    let command = |operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedSessionId":table.session,"expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
    };
    let endpoint = format!("{base}/commands");
    let prepare = async || {
        let input = command(
            json!({"kind":"prepare","selection":choice,"expectedTurn":null,"expectedConcentrationId":null}),
        );
        let (status, prepared) = table
            .request(&table.player, Method::POST, &endpoint, Some(&input))
            .await;
        assert_eq!(status, 200, "{prepared}");
        command(json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1}))
    };
    let first = prepare().await;
    let second = prepare().await;
    let confirm = async |input: &Value| {
        table
            .request(&table.player, Method::POST, &endpoint, Some(input))
            .await
    };
    let (one, two) = tokio::join!(confirm(&first), confirm(&second));
    let (success, receipt, other) = if one.0 == 200 {
        (&first, one, two)
    } else {
        (&second, two, one)
    };
    assert_eq!(receipt.0, 200, "{}", receipt.1);
    assert_eq!(other.0, 409, "{}", other.1);
    assert_eq!(confirm(success).await, receipt);
    let balance:Value=sqlx::query_scalar("SELECT state #> '{resources,0,current}' FROM grimoria.character_sheets WHERE character_id=$1")
        .bind(character).fetch_one(&db).await.unwrap();
    assert_eq!(balance, 2);
    let after = read_options().await;
    let unavailable = after["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"]["entryId"] == source && row["level"] == 2)
        .unwrap();
    assert_eq!(unavailable["available"], false);
}
