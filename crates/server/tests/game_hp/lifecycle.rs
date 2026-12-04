use super::*;

async fn enter(db: &PgPool, release: Uuid, slug: &str, mechanics: Value) -> Value {
    let entry = format!("spell.synthetic.{slug}");
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(&entry)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,revision,fingerprint,visibility,source_id,kind,entry)
        SELECT id,pack_key,$2,1,'synthetic','public','synthetic','spell',$3
        FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(&entry)
    .bind(json!({"data":{"effectLifecycle": mechanics}}))
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en',$3,'Fixture','{}')")
        .bind(release).bind(&entry).bind(slug).execute(db).await.unwrap();
    json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":1})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn effect_dice_are_physical_and_concentration_end_materializes_only_its_consequence(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":50,"maximum":50})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let cast = concentration::start(&db, &t, release, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let blessing = enter(
        &db,
        release,
        "Tiro favorevole",
        json!({"version":1,"physicalRollBonus":{
        "scopes":["attack","save"],"count":1,"sides":4}}),
    )
    .await;
    let bane = enter(
        &db,
        release,
        "Tiro sfavorevole",
        json!({"version":1,"physicalRollBonus":{
        "scopes":["attack","save"],"count":1,"sides":4,"sign":"subtract"}}),
    )
    .await;
    let ending = enter(
        &db,
        release,
        "Velocità sintetica",
        json!({"version":1,"onEnd":{
        "kind":"restrictMovementAndActions","until":"endOfTargetNextTurn"}}),
    )
    .await;
    let path = format!("/characters/{}/effects", t.character);
    for (reference, dependency) in [
        (&blessing, None),
        (&blessing, None),
        (&bane, None),
        (&ending, Some(cast)),
    ] {
        let view = t.get(&t.dm, &path).await;
        t.post(
            &t.dm,
            &path,
            command(
                &view,
                json!({"kind":"apply",
            "effect":{"name":"","description":"","reference":reference,
                "modifiers":[],"concentration":false,"concentrationId":dependency}}),
            ),
        )
        .await;
    }
    let hp = t.get(&t.dm, &t.hp()).await;
    t.post(
        &t.dm,
        &t.hp(),
        command(
            &hp,
            json!({"kind":"damage","basis":"final",
        "parts":[{"type":"generic","amount":7}]}),
        ),
    )
    .await;
    let roll = &t.get(&t.player, "/narrative/rolls?pending=true").await["items"][0];
    assert_eq!(roll["reason"], "concentration");
    assert_eq!(
        roll["recipients"][0]["bonusDice"],
        json!([
            {"count":1,"sides":4,"sign":"add"},{"count":1,"sides":4,"sign":"subtract"},
        ])
    );
    assert!(roll.get("dc").is_none());
    let owner = t.get(&t.player, &path).await;
    t.post(
        &t.player,
        &path,
        command(
            &owner,
            json!({"kind":"endConcentration","concentrationId":cast}),
        ),
    )
    .await;
    let after = t.get(&t.player, &path).await;
    assert!(after["concentration"].is_null());
    let effects = after["effects"].as_array().unwrap();
    assert_eq!(effects.len(), 4);
    let consequence = effects
        .iter()
        .find(|row| row["name"] == "Recupero dall’effetto")
        .unwrap();
    assert_eq!(consequence["duration"]["status"], "suspended");
    assert_eq!(consequence["duration"]["anchor"], "turnEnd");
    assert_eq!(
        t.get(&t.player, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );
}
