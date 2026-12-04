use super::*;

fn treasure() -> Value {
    graph(
        vec![
            node(
                "chest",
                "publish",
                json!({"document":{"kind":"text","title":"Il forziere","markdown":"Una cerniera sporge dal fondo."}}),
            ),
            node(
                "roll",
                "roll",
                json!({"title":"Indaga sul fondo","rollKind":"skill","stat":"investigation","dc":15}),
            ),
            node(
                "ring",
                "gameAction",
                json!({"operation":"grantItem","reward":{"kind":"grantItem","quantity":1,"distribution":"each","item":{"name":"Anello d’argento","secrets":[{"field":"name","label":"Identità","value":"SIGILLO-RISERVATO"}]}}}),
            ),
            node(
                "gold",
                "gameAction",
                json!({"operation":"grantCoins","reward":{"kind":"grantCoins","coins":{"gp":50},"distribution":"each"}}),
            ),
            node(
                "hint",
                "publish",
                json!({"document":{"kind":"text","title":"L’indizio","markdown":"Una tacca segna il cardine."}}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("chest", "next", "roll"),
            edge("roll", "success", "ring"),
            edge("roll", "failure", "hint"),
            edge("ring", "next", "gold"),
            edge("gold", "next", "end"),
            edge("hint", "next", "end"),
        ],
        json!([]),
    )
}

async fn inventory(f: &Fixture, viewer: &Member, owner: &Member) -> Value {
    let path = format!(
        "{}/characters/{}/inventory",
        f.base,
        owner.character.unwrap()
    );
    let response = call(&f.app, viewer, Method::GET, &path, None).await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn treasure_at_the_table_is_scoped_idempotent_and_simulation_is_isolated(db: PgPool) {
    let f = Fixture::new(&db).await;
    for member in &f.players {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
                     VALUES($1,$2,$3,'transcription','{}','{\"coins\":{\"gp\":0},\"items\":[],\"resources\":[]}')")
            .bind(member.character.unwrap()).bind(f.campaign).bind(member.id).execute(&db).await.unwrap();
    }
    let [a, b, excluded] = &f.players;
    let g = treasure();
    let before = f.program(&f.dm).await;
    let sim=ok(&f,&f.dm,Method::POST,"/engine/simulations",Some(json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":before["membershipEpoch"],"title":"Il forziere","participants":2,"graph":g}))).await;
    let peers = run_view(&f, &f.dm, &sim).await["participants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["participantId"].clone())
        .collect::<Vec<_>>();
    for (peer, total) in peers.into_iter().zip([18, 9]) {
        let v = run_view(&f, &f.dm, &sim).await;
        let path = v["paths"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| {
                p["waiting"] == "roll"
                    && p["participants"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(&peer))
            })
            .unwrap();
        act(&f,&f.dm,&v,json!({"action":"rollResult","activationId":path["activationId"],"participantId":peer,"value":total})).await;
    }
    let sim_view = run_view(&f, &f.dm, &sim).await;
    assert_eq!(sim_view["status"], "completed");
    assert_eq!(
        sim_view["effects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "gameAction"
                && e["allocations"].as_array().is_some_and(|a| a.len() == 1))
            .count(),
        2
    );
    assert_eq!(inventory(&f, a, a).await["items"], json!([]));
    let real = run(&f, &g, &[a, b]).await;
    for (who, total) in [(a, 18), (b, 9)] {
        let v = run_view(&f, who, &real).await;
        assert!(!v.to_string().contains("SIGILLO-RISERVATO"));
        let roll = v["interaction"]["rollId"].as_str().unwrap();
        let data = ok(&f, who, Method::GET, &format!("/rolls/{roll}"), None).await;
        let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":f.program(who).await["membershipEpoch"],
            "expectedRevision":data["recipients"][0]["revision"],"action":"answer","total":total});
        let path = format!("/rolls/{roll}/{}", who.character.unwrap());
        assert_eq!(
            ok(&f, who, Method::PUT, &path, Some(input.clone())).await,
            ok(&f, who, Method::PUT, &path, Some(input)).await
        );
    }
    let worker = tokio::spawn(grimoria_server::platform::work_engine(db.clone()));
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while run_view(&f, &f.dm, &real).await["status"] != "completed" {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    let bag = inventory(&f, a, a).await;
    assert_eq!(bag["items"].as_array().unwrap().len(), 1);
    assert_eq!(bag["items"][0]["quantity"], 1);
    assert_eq!(bag["wallet"]["gp"], 50);
    assert!(!bag.to_string().contains("SIGILLO-RISERVATO"));
    assert!(
        inventory(&f, &f.codm, a)
            .await
            .to_string()
            .contains("SIGILLO-RISERVATO")
    );
    for who in [b, excluded] {
        let bag = inventory(&f, who, who).await;
        assert_eq!(bag["items"], json!([]));
        assert_eq!(bag["wallet"]["gp"], 0);
    }
    assert!(run_view(&f, a, &real).await.get("effects").is_none());
    assert_eq!(
        f.program(b).await["current"]["content"]["title"],
        "L’indizio"
    );
    let staff_inventory = inventory(&f, &f.dm, a).await;
    let item = &staff_inventory["items"][0];
    let reveal = graph(
        vec![
            node(
                "unlock",
                "gameAction",
                json!({"operation":"revealProperty","reward":{
                    "kind":"revealProperty","itemId":item["id"],"propertyId":item["properties"][0]["id"]
                }}),
            ),
            node("last", "end", json!({})),
        ],
        vec![edge("unlock", "next", "last")],
        json!([]),
    );
    let simulation=ok(&f,&f.dm,Method::POST,"/engine/simulations",Some(json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":f.program(&f.dm).await["membershipEpoch"],"title":"Rivela identità","participants":1,"graph":reveal}))).await;
    let simulated = run_view(&f, &f.dm, &simulation).await;
    assert_eq!(
        simulated["effects"][0]["allocations"][0][1]["propertyLabel"],
        "Identità"
    );
    assert!(
        !inventory(&f, b, b)
            .await
            .to_string()
            .contains("SIGILLO-RISERVATO")
    );
    let revealed = run(&f, &reveal, &[b]).await;
    assert_eq!(run_view(&f, &f.dm, &revealed).await["status"], "completed");
    assert!(
        inventory(&f, b, b).await["identifiedItems"]
            .to_string()
            .contains("SIGILLO-RISERVATO")
    );
    assert!(
        !inventory(&f, excluded, excluded)
            .await
            .to_string()
            .contains("SIGILLO-RISERVATO")
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn split_paths_require_convergence_for_a_shared_treasure(db: PgPool) {
    let f = Fixture::new(&db).await;
    let mut g = treasure();
    g["nodes"][2]["params"]["reward"]["distribution"] = json!("total");
    let result = ok(
        &f,
        &f.dm,
        Method::POST,
        "/engine/validate",
        Some(json!({"graph":g})),
    )
    .await;
    assert!(
        result["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["nodeId"] == "ring" && issue["code"] == "ambiguous_group_reward")
    );
    g["nodes"]
        .as_array_mut()
        .unwrap()
        .push(node("gather", "sync", json!({})));
    g["edges"][1]["to"] = json!("gather");
    g["edges"]
        .as_array_mut()
        .unwrap()
        .push(edge("gather", "next", "ring"));
    let result = ok(
        &f,
        &f.dm,
        Method::POST,
        "/engine/validate",
        Some(json!({"graph":g})),
    )
    .await;
    assert_eq!(result["issues"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn fixing_a_wallet_then_retrying_awards_only_the_missing_consequence(db: PgPool) {
    let f = Fixture::new(&db).await;
    let owner = &f.players[0];
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
                 VALUES($1,$2,$3,'transcription','{}',$4)")
        .bind(owner.character.unwrap()).bind(f.campaign).bind(owner.id)
        .bind(json!({"coins":{"cp":9_007_199_254_740_991_i64},"items":[],"resources":[]})).execute(&db).await.unwrap();
    let nodes = treasure()["nodes"].clone();
    let g = graph(
        vec![nodes[2].clone(), nodes[3].clone(), nodes[5].clone()],
        vec![edge("ring", "next", "gold"), edge("gold", "next", "end")],
        json!([]),
    );
    let run_id = run(&f, &g, &[owner]).await;
    let bag = inventory(&f, &f.dm, owner).await;
    let original = bag["items"][0]["id"].clone();
    let path = format!(
        "{}/characters/{}/inventory",
        f.base,
        owner.character.unwrap()
    );
    let corrected=call(&f.app,&f.dm,Method::POST,&path,Some(json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":bag["sessionId"],"expectedRevision":bag["revision"],"expectedMembershipEpoch":bag["membershipEpoch"],
        "operation":{"kind":"correctWallet","coins":{"gp":1},"reason":"Riconciliazione del saldo"}}))).await;
    assert_eq!(corrected.status(), StatusCode::OK);
    let monitor = run_view(&f, &f.codm, &run_id).await;
    let pending = &monitor["paths"][0];
    assert_eq!(pending["nodeId"], "gold");
    assert!(pending["error"].is_string());
    act(
        &f,
        &f.codm,
        &monitor,
        json!({"action":"retry","activationId":pending["activationId"]}),
    )
    .await;
    let final_bag = inventory(&f, owner, owner).await;
    assert_eq!(final_bag["items"].as_array().unwrap().len(), 1);
    assert_eq!(final_bag["items"][0]["id"], original);
    assert_eq!(final_bag["wallet"]["gp"], 51);
    assert_eq!(run_view(&f, &f.dm, &run_id).await["status"], "completed");
}
