use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn last_charge_selects_the_linked_definition_or_alternate_recovery(db: PgPool) {
    let table = Table::new(db).await;
    let actor = &table.first;
    let pack_id = "official.phb-2024";
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    let original = "magic-item.phb-2024.copper-spindle";
    let changed = "magic-item.phb-2024.silver-spindle";
    let reference =
        |entry| json!({"entryId":entry,"packId":pack_id,"packVersion":"1.0.0","revision":1});
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,$2)")
        .bind(pack)
        .bind(pack_id)
        .execute(&table.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
                 VALUES ($1,$2,$3,'1.0.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .bind(pack_id)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
                 VALUES ($1,'inventory','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(table.campaign)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id) VALUES ($1,$2,$3)")
        .bind(table.campaign).bind(pack_id).bind(release).execute(&table.db).await.unwrap();
    let last = json!({"effect":"replaceItem","roll":{"sides":20,"equals":1},"replacement":{"target":changed},
        "alternateRecovery":{"equals":20,"roll":{"count":1,"sides":8,"bonus":2}}});
    for (entry, name, charges) in [
        (
            original,
            "Fuso di rame",
            json!({"maximum":6,"recharge":"dawn","lastUse":last}),
        ),
        (
            changed,
            "Fuso d’argento",
            json!({"maximum":3,"recharge":"dawn","amount":3}),
        ),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint) VALUES ($1,$2,1,'synthetic')")
            .bind(pack).bind(entry).execute(&table.db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                     VALUES ($1,$2,$3,'inventory','magic-item',1,'synthetic','public',$4)")
            .bind(release).bind(pack).bind(entry).bind(json!({"data":{"charges":charges}})).execute(&table.db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
                     VALUES ($1,$2,'en',$3,$4,'{}')")
            .bind(release).bind(entry).bind(name).bind(format!("Scheda di {name}.")).execute(&table.db).await.unwrap();
    }
    sqlx::query("INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
                 VALUES ($1,$2,'/charges/lastUse/replacement/target',$1,$3)")
        .bind(release).bind(original).bind(changed).execute(&table.db).await.unwrap();
    let item = table.ok(&table.dm,actor,json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
        "item":{"reference":reference(original),"initialCharges":1,"secrets":[{"field":"text","label":"Incisione","value":"Testo riservato"}]}}})).await["itemId"].clone();
    table
        .ok(actor, actor, json!({"kind":"useItem","itemId":item}))
        .await;
    table
        .ok(
            actor,
            actor,
            json!({"kind":"resolveLastCharge","itemId":item,"physicalTotal":20,"recoveryTotal":5}),
        )
        .await;
    let view = table.view(actor, actor).await;
    assert_eq!(view["items"][0]["gear"]["charges"]["current"], 5);
    assert_eq!(view["items"][0]["reference"], reference(original));
    table
        .ok(
            actor,
            actor,
            json!({"kind":"useItem","itemId":item,"amount":5}),
        )
        .await;
    let intent = table
        .intent(
            actor,
            actor,
            json!({"kind":"resolveLastCharge","itemId":item,"physicalTotal":1}),
        )
        .await;
    let preview = table.submit(actor, actor, intent.clone(), true).await;
    assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
    assert_eq!(
        preview.1["preflight"]["changes"][0]["after"]["lastCharge"],
        "replaceItem"
    );
    assert_eq!(
        table.view(actor, actor).await["items"][0]["reference"],
        reference(original)
    );
    let commit = table.submit(actor, actor, intent.clone(), false).await;
    assert_eq!(commit.0, StatusCode::OK, "{}", commit.1);
    assert_eq!(table.submit(actor, actor, intent, false).await, commit);
    let view = table.view(actor, actor).await;
    assert_eq!(view["items"][0]["id"], item);
    assert_eq!(view["items"][0]["quantity"], 1);
    assert_eq!(view["items"][0]["reference"], reference(changed));
    assert_eq!(
        view["items"][0]["gear"]["charges"],
        json!({"current":0,"maximum":3})
    );
    assert!(!view.to_string().contains("Testo riservato"));
    let internal = table.view(&table.dm, actor).await;
    assert!(internal.to_string().contains("Testo riservato"));
    let origin: Value = sqlx::query_scalar(
        "SELECT definition->'depletionOrigin' FROM grimoria.inventory_items WHERE id=$1",
    )
    .bind(Uuid::parse_str(item.as_str().unwrap()).unwrap())
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(origin, reference(original));

    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(original)
    .execute(&table.db)
    .await
    .unwrap();
    for (legacy, custom) in [(true, false), (false, false), (false, true)] {
        let secrets = if custom {
            json!([{"field":"name","label":"Nome identificato","value":"Fuso di rame"}])
        } else {
            json!([])
        };
        let instance = table.ok(&table.dm,actor,json!({
            "kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,
                "item":{"reference":reference(original),"initialCharges":1,"secrets":secrets}}
        })).await["itemId"].clone();
        if legacy {
            sqlx::query(
                "UPDATE grimoria.inventory_items SET secrets=(
                    SELECT jsonb_agg(property - 'catalogLabel' ORDER BY ordinal)
                    FROM jsonb_array_elements(secrets) WITH ORDINALITY AS existing(property,ordinal)
                 ) WHERE id=$1",
            )
            .bind(Uuid::parse_str(instance.as_str().unwrap()).unwrap())
            .execute(&table.db)
            .await
            .unwrap();
        }
        let manager = table.view(&table.dm, actor).await;
        let previous = manager["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == instance)
            .unwrap();
        let previous_name = previous["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|property| property["field"] == "name")
            .unwrap();
        let name_id = &previous_name["id"];
        table
            .ok(
                &table.dm,
                actor,
                json!({"kind":"revealProperty","itemId":instance,
            "expectedItemRevision":previous["revision"],"propertyId":name_id,
            "recipientId":table.token(actor).await,"revealed":true}),
            )
            .await;
        table
            .ok(
                &table.dm,
                actor,
                json!({"kind":"useItem","itemId":instance}),
            )
            .await;
        table
            .ok(
                &table.dm,
                actor,
                json!({"kind":"resolveLastCharge","itemId":instance,"physicalTotal":1}),
            )
            .await;
        let manager = table.view(&table.dm, actor).await;
        let live = manager["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == instance)
            .unwrap();
        assert_eq!(live["reference"], reference(changed));
        assert_eq!(live["description"], "Scheda di Fuso d’argento.");
        assert!(
            live["properties"]
                .as_array()
                .unwrap()
                .iter()
                .any(|property| &property["id"] == name_id
                    && property["revealedTo"].as_array().unwrap().len() == 1)
        );
        let owner = table.view(actor, actor).await;
        let known = owner["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == instance)
            .unwrap();
        let expected = if custom {
            "Fuso di rame"
        } else {
            "Fuso d’argento"
        };
        assert_eq!(known["name"], expected);
        assert_eq!(known["description"], "");
    }
}
