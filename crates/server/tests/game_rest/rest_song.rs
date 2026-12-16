use super::{
    qualified::{Catalog, reference},
    *,
};

const BASE: &str = "feature.phb-2024.fixture-rest-song";
const UPGRADE: &str = "feature.phb-2024.fixture-rest-song-d10";
const PINNED_ONLY: &str = "feature.phb-2024.fixture-rest-song-d12";

async fn join(table: &Table, db: &PgPool) -> Actor {
    let player = actor(db).await;
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id,account_id,role) VALUES ($1,$2,'player')",
    )
    .bind(table.campaign)
    .bind(player.id)
    .execute(db)
    .await
    .unwrap();
    player
}

async fn grants(db: &PgPool, table: &Table, catalog: &Catalog, character: Uuid, sources: &[&str]) {
    for source in [BASE, UPGRADE, PINNED_ONLY] {
        catalog.pin(db, table, character, source, 1).await;
    }
    let grants: Vec<_> = sources
        .iter()
        .map(|source| json!({"benefit":{"kind":"entry","entry":reference(source,1)}}))
        .collect();
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":grants}))
        .execute(db)
        .await
        .unwrap();
}

async fn read(table: &Table, player: &Actor, character: Uuid, rest: &str) -> Value {
    let (status, view) = table
        .request(
            player,
            Method::GET,
            &format!("/characters/{character}/rests"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["pending"][0]["restId"], rest);
    view
}

fn pending<'a>(view: &'a Value, kind: &str) -> Option<&'a Value> {
    view["pending"][0]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["choice"]["kind"] == kind)
}

fn beneficiary(input: &mut Value, target: Uuid, performer: Uuid) {
    let row = input["participants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["characterId"] == target.to_string())
        .unwrap();
    row["restSongPerformerId"] = json!(performer);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn hearing_one_acquired_rest_song_enables_one_private_physical_heal(db: PgPool) {
    let table = Table::new(&db).await;
    let ally = join(&table, &db).await;
    let outside = join(&table, &db).await;
    let low = join(&table, &db).await;
    let bard = table.character(&db, &table.player, 20).await;
    let second_bard = table.character(&db, &table.other, 24).await;
    let included = table.character(&db, &ally, 5).await;
    let excluded = table.character(&db, &outside, 4).await;
    let zero_heal = table.character(&db, &low, 5).await;
    let catalog = Catalog::install(&db, &table).await;
    for (feature, die) in [(BASE, 6), (UPGRADE, 10), (PINNED_ONLY, 12)] {
        catalog
            .entry(
                &db,
                feature,
                "feature",
                1,
                json!({"restSong":{"version":1,"dieFaces":die}}),
                true,
            )
            .await;
    }
    grants(&db, &table, &catalog, bard, &[BASE]).await;
    grants(&db, &table, &catalog, second_bard, &[BASE, UPGRADE]).await;
    let bard_die = add_hit_dice(&db, bard).await;
    let ally_die = add_hit_dice(&db, included).await;
    let outside_die = add_hit_dice(&db, excluded).await;
    let low_die = add_hit_dice(&db, zero_heal).await;

    let mut invalid = table.declaration(&[bard, included], "short").await;
    beneficiary(&mut invalid, included, second_bard);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&invalid))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let mut input = table
        .declaration(&[bard, second_bard, included, excluded, zero_heal], "short")
        .await;
    beneficiary(&mut input, bard, bard);
    beneficiary(&mut input, included, second_bard);
    beneficiary(&mut input, zero_heal, bard);
    let (status, declaration) = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(status, StatusCode::OK, "{declaration}");
    let rest = declaration["restId"].as_str().unwrap();
    sqlx::query(
        "UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{effects}',$2) WHERE character_id=$1",
    )
    .bind(zero_heal)
    .bind(json!([{"id":Uuid::new_v4(),"operational":true,"lifecycle":{"version":1,"preventHealing":true}}]))
    .execute(&db)
    .await
    .unwrap();

    for (owner, character, die, expected_song) in [
        (&table.player, bard, bard_die, Some(6)),
        (&ally, included, ally_die, Some(10)),
        (&outside, excluded, outside_die, None),
        (&low, zero_heal, low_die, Some(6)),
    ] {
        let view = read(&table, owner, character, rest).await;
        let spend = pending(&view, "spendHitDice").unwrap();
        assert_eq!(spend["choice"]["songFaces"].as_u64(), expected_song);
        assert!(pending(&view, "restSong").is_none());
        let path = format!("/characters/{character}/rests/{rest}/choices");
        let early = resolution(&view, spend, json!({"kind":"restSong","result":1}));
        assert_eq!(
            table
                .request(owner, Method::POST, &path, Some(&early))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        let roll = resolution(
            &view,
            spend,
            json!({
                "kind":"spendHitDice","rolls":[{"resourceId":die,"result":1}]
            }),
        );
        let (status, receipt) = table.request(owner, Method::POST, &path, Some(&roll)).await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        let view = read(&table, owner, character, rest).await;
        assert!(!view.to_string().contains(&second_bard.to_string()));
        assert!(!view.to_string().contains(UPGRADE));
        if character == excluded || character == zero_heal {
            assert!(pending(&view, "restSong").is_none());
            continue;
        }
        let song = pending(&view, "restSong").unwrap();
        assert_eq!(song["choice"]["faces"].as_u64(), expected_song);

        if character == included {
            sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{hitPoints,current}',state#>'{hitPoints,maximum}') WHERE character_id=$1")
                .bind(character).execute(&db).await.unwrap();
            let view = read(&table, owner, character, rest).await;
            let song = pending(&view, "restSong").unwrap();
            assert_eq!(song["canResolve"], false);
            let stale = resolution(&view, song, json!({"kind":"restSong","result":10}));
            assert_eq!(
                table
                    .request(owner, Method::POST, &path, Some(&stale))
                    .await
                    .0,
                StatusCode::CONFLICT,
            );
            let skip = resolution(&view, song, json!({"kind":"skip"}));
            let (status, receipt) = table.request(owner, Method::POST, &path, Some(&skip)).await;
            assert_eq!(status, StatusCode::OK, "{receipt}");
            assert_eq!(
                read(&table, owner, character, rest).await["pending"][0]["changes"]["after"]["hitPoints"]
                    ["current"],
                8
            );
            continue;
        }
        let out_of_range = resolution(&view, song, json!({"kind":"restSong","result":7}));
        assert_eq!(
            table
                .request(owner, Method::POST, &path, Some(&out_of_range))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        let roll = resolution(&view, song, json!({"kind":"restSong","result":6}));
        let (status, receipt) = table.request(owner, Method::POST, &path, Some(&roll)).await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        assert_eq!(
            table.request(owner, Method::POST, &path, Some(&roll)).await,
            (status, receipt)
        );
        let view = read(&table, owner, character, rest).await;
        assert!(pending(&view, "restSong").is_none());
        assert_eq!(
            view["pending"][0]["changes"]["after"]["hitPoints"]["current"],
            24
        );
    }
}
