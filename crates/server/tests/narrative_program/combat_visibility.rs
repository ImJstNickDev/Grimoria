use super::combat::{apply, command, send, snapshot};
use super::*;

async fn player_invalidations(db: &PgPool, f: &Fixture, actor: &Member) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM grimoria.outbox_events WHERE campaign_id=$1 AND (recipient_id=$2 OR recipient_id IS NULL) AND kind LIKE 'combat.%'")
        .bind(f.campaign).bind(actor.id).fetch_one(db).await.unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_transitions_and_familiar_control_follow_the_enrolled_character(db: PgPool) {
    let f = Fixture::new(&db).await;
    assert!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status()
        .is_success()
    );
    let owner = &f.players[0];
    let other = &f.players[1];
    let excluded = &f.players[2];
    let id = owner.character.unwrap();
    let seeds = json!([
        {"name":"Corvo", "quantity":1,"kind":"familiar","maxHp":4,"speedFeet":30,"controller":id,"sharedTurn":true},
        {"name":"Gufo", "quantity":1,"kind":"familiar","maxHp":5,"speedFeet":30,"controller":id},
        {"name":"Primo segreto","quantity":1,"kind":"enemy","maxHp":9},
        {"name":"Secondo segreto","quantity":1,"kind":"enemy","maxHp":9}
    ]);
    apply(&f,&f.dm,"startEncounter",json!({"title":"Privato","mode":"hidden","creatures":seeds,"characters":[id,other.character]})).await;
    let initial = snapshot(&f, &f.dm).await;
    let encounter = &initial["active"];
    let rows = encounter["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for row in rows {
        let total = match row["name"].as_str().unwrap() {
            "Primo segreto" => 25,
            "Secondo segreto" => 22,
            "Gufo" => 19,
            "Viandante 0" => 16,
            _ => 12,
        };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let before = snapshot(&f, owner).await;
    let count = player_invalidations(&db, &f, owner).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(before, snapshot(&f, owner).await);
    assert_eq!(count, player_invalidations(&db, &f, owner).await);
    assert_eq!(player_invalidations(&db, &f, excluded).await, 0);
    for suffix in ["", "/history"] {
        let path = format!(
            "{}/combat/{}{}",
            f.base,
            encounter["id"].as_str().unwrap(),
            suffix
        );
        assert_eq!(
            call(&f.app, owner, Method::GET, &path, None).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let owner_view = snapshot(&f, owner).await;
    let own = owner_view["active"]["participants"].as_array().unwrap();
    let owl = own.iter().find(|p| p["name"] == "Gufo").unwrap();
    let raven = own.iter().find(|p| p["name"] == "Corvo").unwrap();
    assert_eq!(owner_view["active"]["currentRow"], owl["rowId"]);
    assert_ne!(owl["rowId"], raven["rowId"]);
    assert_eq!(
        raven["rowId"],
        own.iter()
            .find(|p| p["characterId"] == id.to_string())
            .unwrap()["rowId"]
    );
    let mut spend = command(
        &owner_view,
        "economy",
        json!({"participantId":owl["id"],"poolId":"movement","operation":"spend","amount":5,"confirm":true}),
    );
    spend["expectedRevision"] = owl["economy"]["revision"].clone();
    assert_eq!(send(&f, owner, &spend).await.status(), StatusCode::OK);
    let other_view = snapshot(&f, other).await;
    assert!(!other_view.to_string().contains("Gufo"));
    let probe = command(&other_view, "economy", spend["payload"].clone());
    assert_eq!(
        send(&f, other, &probe).await.status(),
        StatusCode::NOT_FOUND
    );
    let switched = f.character(&db, owner, "Un altro personaggio").await;
    assert_ne!(switched, id);
    assert!(snapshot(&f, owner).await["active"].is_null());
    assert_eq!(
        send(&f, owner, &spend).await.status(),
        StatusCode::NOT_FOUND
    );
}
