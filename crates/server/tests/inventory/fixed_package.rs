use super::*;

const PACK: &str = "demo.parcels";
const PARCEL: &str = "equipment.demo.parcel";
const SHEET: &str = "item.demo.sheet";
const CASE: &str = "item.demo.case";

fn reference(entry: &str) -> Value {
    json!({"entryId":entry,"packId":PACK,"packVersion":"1.0.0","revision":1})
}

async fn catalog(table: &Table) -> (Uuid, Uuid) {
    let (pack, original, current) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let db = &table.db;
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,$2)")
        .bind(pack)
        .bind(PACK)
        .execute(db)
        .await
        .unwrap();
    for (release, version) in [(original, "1.0.0"), (current, "2.0.0")] {
        sqlx::query("INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
            VALUES($1,$2,$3,$4,'Pacchi sintetici','{}',repeat('0',64))")
            .bind(release).bind(pack).bind(PACK).bind(version).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
            VALUES($1,'parcel','Fonte sintetica','system','demo')",
        )
        .bind(release)
        .execute(db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES($1,'2024')",
    )
    .bind(table.campaign)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id) VALUES($1,$2,$3)")
        .bind(table.campaign).bind(PACK).bind(original).execute(db).await.unwrap();
    for (release, entry, kind, revision, data) in [
        (
            original,
            PARCEL,
            "equipment",
            1,
            json!({"fixedPackage":true,"grants":[
                {"kind":"entry","entry":{"target":SHEET},"quantity":10},
                {"kind":"entry","entry":{"target":CASE}}
            ]}),
        ),
        (original, SHEET, "item", 1, json!({})),
        (original, CASE, "item", 1, json!({})),
        (current, SHEET, "item", 2, json!({})),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
            VALUES($1,$2,$3,'synthetic')",
        )
        .bind(pack)
        .bind(entry)
        .bind(revision)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            VALUES($1,$2,$3,'parcel',$4,$5,'synthetic','public',$6)")
            .bind(release).bind(pack).bind(entry).bind(kind).bind(revision).bind(json!({"data":data}))
            .execute(db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'en',$2,'Contenuto sintetico','{}')")
            .bind(release).bind(entry).execute(db).await.unwrap();
    }
    for (path, target) in [
        ("/grants/0/entry/target", SHEET),
        ("/grants/1/entry/target", CASE),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES($1,$2,$3,$1,$4)")
            .bind(original).bind(PARCEL).bind(path).bind(target).execute(db).await.unwrap();
    }
    (original, current)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixed_package_opens_atomically_with_exact_contents_and_idempotent_receipt(db: PgPool) {
    let table = Table::new(db).await;
    let (original, current) = catalog(&table).await;
    let owner = &table.first;
    let assigned = table.ok(&table.dm, owner, json!({"kind":"assign","reward":{
        "kind":"grantItem","quantity":3,"distribution":"each","item":{"reference":reference(PARCEL)}
    }})).await;
    let parcel = &assigned["itemId"];
    assert!(parcel.is_string());
    let sealed = table.view(owner, owner).await;
    assert_eq!(sealed["items"].as_array().unwrap().len(), 1);
    assert_eq!(sealed["items"][0]["id"], *parcel);
    assert_eq!(sealed["items"][0]["quantity"], 3);
    assert_eq!(sealed["items"][0]["fixedPackage"], true);

    let opening = json!({"kind":"openPackage","itemId":parcel,
        "expectedItemRevision":sealed["items"][0]["revision"],"quantity":2});
    let input = Table::from_view(&sealed, opening.clone());
    assert_eq!(
        table
            .submit(&table.second, owner, input.clone(), false)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // The acquired parcel retains its original sheet after a catalog upgrade.
    sqlx::query("UPDATE grimoria.campaign_catalog_packs SET release_id=$2 WHERE campaign_id=$1")
        .bind(table.campaign)
        .bind(current)
        .execute(&table.db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(original)
    .bind(CASE)
    .execute(&table.db)
    .await
    .unwrap();
    let blocked = table.submit(owner, owner, input.clone(), false).await;
    assert_eq!(blocked.0, StatusCode::CONFLICT, "{}", blocked.1);
    assert!(!blocked.1.to_string().contains(CASE));
    assert_eq!(table.view(owner, owner).await["items"], sealed["items"]);
    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='public' WHERE release_id=$1 AND entry_id=$2")
        .bind(original).bind(CASE).execute(&table.db).await.unwrap();

    let (status, preview) = table.submit(owner, owner, input.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let change = &preview["preflight"]["changes"][0];
    assert_eq!(change["kind"], "inventory.package_opened");
    assert_eq!(change["after"]["quantity"], 1);
    assert_eq!(
        change["after"]["components"],
        json!([
            {"name":SHEET,"quantity":20},{"name":CASE,"quantity":2}
        ])
    );
    assert_eq!(table.view(owner, owner).await["items"], sealed["items"]);
    let committed = table.submit(owner, owner, input.clone(), false).await;
    assert_eq!(committed.0, StatusCode::OK, "{}", committed.1);
    assert_eq!(table.submit(owner, owner, input, false).await, committed);

    let observed = table.view(owner, owner).await;
    let items = observed["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    let item_for = |entry| {
        items
            .iter()
            .find(|row| row["reference"] == reference(entry))
            .unwrap()
    };
    assert_eq!(item_for(PARCEL)["quantity"], 1);
    assert_eq!(item_for(SHEET)["quantity"], 20);
    assert_eq!(item_for(CASE)["quantity"], 2);
    assert_eq!(observed["wallet"], sealed["wallet"]);
    let definition: Value =
        sqlx::query_scalar("SELECT definition FROM grimoria.inventory_items WHERE id=$1")
            .bind(
                item_for(SHEET)["id"]
                    .as_str()
                    .unwrap()
                    .parse::<Uuid>()
                    .unwrap(),
            )
            .fetch_one(&table.db)
            .await
            .unwrap();
    assert_eq!(definition["mechanics"]["releaseId"], json!(original));
    assert_eq!(
        definition["packageOrigin"],
        json!({"itemId":parcel,"releaseId":original,
        "reference":reference(PARCEL),"path":"/grants/0/entry/target"})
    );
    let stale = Table::from_view(&observed, opening);
    assert_eq!(
        table.submit(owner, owner, stale, false).await.0,
        StatusCode::CONFLICT
    );
    let mut final_opening = json!({"kind":"openPackage","itemId":parcel,
        "expectedItemRevision":item_for(PARCEL)["revision"],"quantity":2});
    let excessive = Table::from_view(&observed, final_opening.clone());
    assert_eq!(
        table.submit(owner, owner, excessive, false).await.0,
        StatusCode::CONFLICT
    );
    final_opening["quantity"] = json!(1);
    table.ok(owner, owner, final_opening).await;
    let exhausted = table.view(owner, owner).await;
    let items = exhausted["items"].as_array().unwrap();
    assert!(items.iter().all(|row| row["id"] != *parcel));
    let sheet_total: i64 = items
        .iter()
        .filter(|row| row["reference"] == reference(SHEET))
        .map(|row| row["quantity"].as_i64().unwrap())
        .sum();
    assert_eq!(sheet_total, 30);
}
