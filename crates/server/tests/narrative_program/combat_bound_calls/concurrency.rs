use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bound_creature_concurrent_orders_share_one_cost_and_one_arrival(db: PgPool) {
    let c = setup(&db, false).await;
    let f = &c.f;
    let player = &f.players[0];
    let first = request(&c, 0, &c.bearer).await;
    let mut second = first.clone();
    second["commandId"] = json!(Uuid::new_v4());
    let (a, b) = tokio::join!(send(f, player, &first), send(f, player, &second));
    let (winner, original) = match (a.status(), b.status()) {
        (StatusCode::OK, StatusCode::CONFLICT) => (&first, a),
        (StatusCode::CONFLICT, StatusCode::OK) => (&second, b),
        statuses => panic!("Competing calls returned {statuses:?}"),
    };
    assert_eq!(
        body(original).await,
        checked(send(f, player, winner).await, StatusCode::OK).await
    );
    let view = snapshot(f, player).await;
    assert!(
        member(&view, &c.bearer).unwrap()["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["id"] == "action" && pool["available"] == false)
    );

    for _ in 0..2 {
        apply(f, &f.dm, "nextTurn", json!({})).await;
    }
    let place = json!({"itemId":c.item,"callId":winner["commandId"],
        "placement":{"distanceFeet":20,"position":"Cortile","unoccupied":true}});
    let placement = command(
        &snapshot(f, &f.dm).await,
        "placeBoundCreatureCall",
        place.clone(),
    );
    let advance = command(&snapshot(f, &f.codm).await, "nextTurn", json!({}));
    let (placed, advanced) = tokio::join!(send(f, &f.dm, &placement), send(f, &f.codm, &advance));
    match (placed.status(), advanced.status()) {
        (StatusCode::OK, StatusCode::CONFLICT) => {
            apply(f, &f.codm, "nextTurn", json!({})).await;
        }
        (StatusCode::CONFLICT, StatusCode::OK) => {
            apply(f, &f.dm, "placeBoundCreatureCall", place).await;
        }
        statuses => panic!("Competing boundary commands returned {statuses:?}"),
    }
    let view = snapshot(f, &f.dm).await;
    assert_eq!(view["active"]["currentRow"], c.bearer_row);
    assert_eq!(projected_call(&view)["state"], "arrived");
    let participants = view["active"]["participants"].as_array().unwrap();
    assert_eq!(
        participants
            .iter()
            .filter(|row| row["id"] == c.individual)
            .count(),
        1
    );
    let creature = member(&view, &c.individual).unwrap();
    assert_eq!(creature["rowId"], c.bearer_row);
    assert_eq!(creature["hp"], 4);
    let starts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grimoria.combat_boundaries WHERE encounter_id=$1 AND member_id=$2 AND boundary='start'",
    )
    .bind(Uuid::parse_str(view["active"]["id"].as_str().unwrap()).unwrap())
    .bind(Uuid::parse_str(c.individual.as_str().unwrap()).unwrap())
    .fetch_one(&db).await.unwrap();
    assert_eq!(starts, 1);
}
