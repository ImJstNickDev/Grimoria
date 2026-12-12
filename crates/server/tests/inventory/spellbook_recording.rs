use super::*;

const PACK: &str = "official.phb-2014";
const CLASS: &str = "class.phb-2014.ink-scholar";
const SLOTS: &str = "progression.phb-2014.ink-slots";
const GOLD: &str = "currency.phb-2014.gold-piece";
const REDUCTION: &str = "feat.phb-2014.synthetic-school-copying";
const PREPARED: &str = "spell.phb-2014.ember-sign";
const COPY: &str = "spell.phb-2014.silver-sign";
const OTHER_SCHOOL: &str = "spell.phb-2014.ink-veil";
const HIGH: &str = "spell.phb-2014.high-seal";
const HIDDEN: &str = "spell.phb-2014.hidden-seal";
const FOREIGN: &str = "spell.phb-2014.fey-seal";
const ORIGINAL: &str = "magic-item.phb-2014.library-book";
const BOOK: &str = "magic-item.phb-2014.field-book";

fn reference(entry: &str) -> Value {
    json!({"entryId":entry,"packId":PACK,"packVersion":"1.0.0","revision":1})
}

fn book(contents: &[&str]) -> Value {
    json!({"attunement":true,"charges":{"maximum":3,"recharge":"dawn"},"spellbookStudy":{
        "version":1,"classes":[{"target":CLASS}],"school":"abjuration","extendsClassList":true,
        "spells":contents.iter().map(|target| json!({"target":target})).collect::<Vec<_>>(),"minutes":1,"charges":1,
        "recording":{"version":1,"class":{"target":CLASS},
            "copy":{"minutesPerLevel":120,"costPerLevel":{"amount":50,"currency":{"target":GOLD}}},
            "backup":{"minutesPerLevel":60,"costPerLevel":{"amount":10,"currency":{"target":GOLD}}}}
    }})
}

async fn catalog(table: &Table) {
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,$2)")
        .bind(pack)
        .bind(PACK)
        .execute(&table.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
                 VALUES($1,$2,$3,'1.0.0','Grimori sintetici','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .bind(PACK)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
                 VALUES($1,'study','Fonte sintetica','2014','phb')",
    )
    .bind(release)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES($1,'2024')",
    )
    .bind(table.campaign)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id) VALUES($1,$2,$3)")
        .bind(table.campaign).bind(PACK).bind(release).execute(&table.db).await.unwrap();
    for (id, kind, data) in [
        (
            CLASS,
            "class",
            json!({"spellcasting":{"ability":"int","slots":[{"level":1,"progression":{"target":SLOTS}}]}}),
        ),
        (
            SLOTS,
            "progression",
            json!({"levels":[{"level":1,"maximum":2},{"level":2,"maximum":3}]}),
        ),
        (GOLD, "currency", json!({"symbol":"GP"})),
        (
            REDUCTION,
            "feat",
            json!({"spellbookRecordingModifier":{
                "version":1,"class":{"target":CLASS},"school":"abjuration","divisor":2
            }}),
        ),
        (PREPARED, "spell", json!({"level":1,"school":"abjuration"})),
        (COPY, "spell", json!({"level":1,"school":"abjuration"})),
        (
            OTHER_SCHOOL,
            "spell",
            json!({"level":1,"school":"illusion"}),
        ),
        (HIGH, "spell", json!({"level":2,"school":"abjuration"})),
        (FOREIGN, "spell", json!({"level":1,"school":"abjuration"})),
        (HIDDEN, "spell", json!({"level":1,"school":"abjuration"})),
        (
            ORIGINAL,
            "magic-item",
            book(&[COPY, OTHER_SCHOOL, HIGH, FOREIGN, HIDDEN]),
        ),
        (BOOK, "magic-item", book(&[PREPARED])),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
                     VALUES($1,$2,1,'synthetic')",
        )
        .bind(pack)
        .bind(id)
        .execute(&table.db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                     VALUES($1,$2,$3,'study',$4,1,'synthetic',$5,$6)")
            .bind(release).bind(pack).bind(id).bind(kind).bind(if id == HIDDEN { "dm" } else { "public" })
            .bind(json!({"data":data})).execute(&table.db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
                     VALUES($1,$2,'en',$2,'Contenuto sintetico','{}')")
            .bind(release).bind(id).execute(&table.db).await.unwrap();
    }
    let mut relations = vec![(
        CLASS,
        "/spellcasting/slots/0/progression/target".to_owned(),
        SLOTS,
    )];
    for spell in [PREPARED, COPY, OTHER_SCHOOL, HIGH, HIDDEN] {
        relations.push((spell, "addToSpellList".into(), CLASS));
    }
    for (book, spells) in [
        (ORIGINAL, vec![COPY, OTHER_SCHOOL, HIGH, FOREIGN, HIDDEN]),
        (BOOK, vec![PREPARED]),
    ] {
        relations.push((book, "/spellbookStudy/classes/0/target".into(), CLASS));
        relations.push((book, "/spellbookStudy/recording/class/target".into(), CLASS));
        relations.push((
            book,
            "/spellbookStudy/recording/copy/costPerLevel/currency/target".into(),
            GOLD,
        ));
        relations.push((
            book,
            "/spellbookStudy/recording/backup/costPerLevel/currency/target".into(),
            GOLD,
        ));
        for (index, spell) in spells.into_iter().enumerate() {
            relations.push((
                book,
                format!("/spellbookStudy/spells/{index}/target"),
                spell,
            ));
        }
    }
    relations.push((
        REDUCTION,
        "/spellbookRecordingModifier/class/target".into(),
        CLASS,
    ));
    for (source, relation, target) in relations {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
                     VALUES($1,$2,$3,$1,$4)")
            .bind(release).bind(source).bind(relation).bind(target).execute(&table.db).await.unwrap();
    }
    // The alternate release keeps the same class ID and revision. Its spell-list
    // membership still belongs to that release, not to the pinned class.
    let other_release = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
                 VALUES($1,$2,$3,'0.9.0','Vecchia stampa sintetica','{}',repeat('1',64))",
    )
    .bind(other_release)
    .bind(pack)
    .bind(PACK)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
                 VALUES($1,'study','Vecchia fonte sintetica','2014','phb')",
    )
    .bind(other_release)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                 SELECT $1,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry
                 FROM grimoria.catalog_entries WHERE release_id=$2 AND entry_id=$3")
        .bind(other_release).bind(release).bind(CLASS).execute(&table.db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
                 VALUES($1,$2,'addToSpellList',$3,$4)")
        .bind(release).bind(FOREIGN).bind(other_release).bind(CLASS).execute(&table.db).await.unwrap();
    for member in [&table.first, &table.second] {
        let reduced = member.character == table.second.character;
        let entries = if reduced {
            vec![CLASS, PREPARED, REDUCTION]
        } else {
            vec![CLASS, PREPARED]
        };
        for entry in entries {
            sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                         VALUES($1,$2,$3,$4,'character-test',$5,$6,1)")
                .bind(Uuid::new_v4()).bind(table.campaign).bind(member.account).bind(member.character)
                .bind(release).bind(entry).execute(&table.db).await.unwrap();
        }
        let track = format!("{CLASS}@{PACK}@1.0.0@1/spells-prepared");
        let mut report = json!({"spellSelectionTracks":{(track):[reference(PREPARED)]}});
        if reduced {
            report["grants"] = json!([{"benefit":{"kind":"entry","entry":reference(REDUCTION)}}]);
        }
        sqlx::query("UPDATE grimoria.character_sheets SET mode='guided',build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
            .bind(member.character).bind(json!({"classes":[reference(CLASS)]}))
            .bind(report)
            .bind(json!({"coins":{"pp":10},"resources":[{"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":2,"maximum":2}]}))
            .execute(&table.db).await.unwrap();
    }
}

fn row<'a>(view: &'a Value, item: &Value) -> &'a Value {
    view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *item)
        .unwrap()
}

fn command(
    view: &Value,
    target: &Value,
    source: &Value,
    spell: &str,
    minutes: u32,
    payment: Value,
) -> Value {
    Table::from_view(
        view,
        json!({"kind":"copySpellbookSpell","itemId":target,
        "expectedItemRevision":row(view,target)["revision"],"sourceItemId":source,
        "expectedSourceItemRevision":row(view,source)["revision"],"class":reference(CLASS),
        "spell":reference(spell),"completedMinutes":minutes,"confirmed":true,"payment":payment}),
    )
}

async fn attune(table: &Table, member: &Member, item: &Value) {
    table
        .ok(
            &table.dm,
            member,
            json!({"kind":"attune","itemId":item,"attuned":true,
        "overrideReason":"Sintonia attestata al tavolo"}),
        )
        .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn recording_is_paid_per_copy_and_study_uses_only_the_written_instance(db: PgPool) {
    let table = Table::new(db).await;
    catalog(&table).await;
    let owner = &table.first;
    let assign = |entry| json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":{"reference":reference(entry)}}});
    let source = table.ok(&table.dm, owner, assign(ORIGINAL)).await["itemId"].clone();
    let book = table.ok(&table.dm, owner, assign(BOOK)).await["itemId"].clone();
    let backup = table.ok(&table.dm, owner, assign(BOOK)).await["itemId"].clone();
    for item in [&source, &book, &backup] {
        attune(&table, owner, item).await;
    }
    let view = table.view(owner, owner).await;
    let recording = &row(&view, &book)["gear"]["spellbookRecording"];
    assert_eq!(recording["canCopy"], true);
    assert_eq!(recording["copiedSpells"], json!([]));
    let offered = recording["options"].as_array().unwrap();
    assert_eq!(offered.len(), 2);
    for excluded in [HIGH, FOREIGN, HIDDEN] {
        let rejected = command(
            &view,
            &book,
            &source,
            excluded,
            240,
            json!({"kind":"wallet"}),
        );
        assert_eq!(
            table.submit(owner, owner, rejected, false).await.0,
            StatusCode::CONFLICT
        );
    }
    let issued = command(&view, &book, &source, COPY, 120, json!({"kind":"wallet"}));
    let inventory = format!("characters/{}/inventory", owner.character);
    assert_eq!(
        table
            .request(&table.second, Method::GET, &inventory, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        table
            .submit(&table.second, owner, issued.clone(), true)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let mut stale_source = issued.clone();
    stale_source["operation"]["expectedSourceItemRevision"] =
        json!(row(&view, &source)["revision"].as_i64().unwrap() + 1);
    assert_eq!(
        table.submit(owner, owner, stale_source, true).await.0,
        StatusCode::CONFLICT
    );
    let mut short = issued.clone();
    short["operation"]["completedMinutes"] = json!(119);
    assert_eq!(
        table.submit(owner, owner, short, false).await.0,
        StatusCode::CONFLICT
    );
    let mut wrong_revision = issued.clone();
    wrong_revision["operation"]["spell"]["revision"] = json!(2);
    assert_eq!(
        table.submit(owner, owner, wrong_revision, true).await.0,
        StatusCode::CONFLICT
    );
    let (status, preview) = table.submit(owner, owner, issued.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["preflight"]["before"]["pp"], 10);
    assert_eq!(preview["preflight"]["after"]["pp"], 5);
    let quote = preview["preflight"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["kind"] == "inventory.spellbook_spell_copied")
        .unwrap();
    assert_eq!(quote["after"]["copyQuote"]["cost"]["gp"], 50);
    assert_eq!(quote["after"]["copyQuote"]["spell"], reference(COPY));
    let still_unwritten = table.view(owner, owner).await;
    assert_eq!(still_unwritten["wallet"]["pp"], 10);
    assert_eq!(
        row(&still_unwritten, &book)["gear"]["spellbookRecording"]["copiedSpells"],
        json!([])
    );
    let committed = table.submit(owner, owner, issued.clone(), false).await;
    assert_eq!(committed.0, StatusCode::OK, "{}", committed.1);
    assert_eq!(table.submit(owner, owner, issued, false).await, committed);
    let observed = table.view(owner, owner).await;
    assert_eq!(observed["wallet"]["pp"], 5);
    assert_eq!(observed["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(
        row(&observed, &book)["gear"]["spellbookRecording"]["copiedSpells"][0]["reference"],
        reference(COPY)
    );
    assert_eq!(
        row(&observed, &backup)["gear"]["spellbookRecording"]["copiedSpells"],
        json!([])
    );
    let duplicate = command(
        &observed,
        &book,
        &source,
        COPY,
        120,
        json!({"kind":"wallet"}),
    );
    assert_eq!(
        table.submit(owner, owner, duplicate, false).await.0,
        StatusCode::CONFLICT
    );

    let activation = |item: &Value| {
        json!({"kind":"studySpellbook","itemId":item,"class":reference(CLASS),
        "removed":reference(PREPARED),"prepared":reference(COPY),"studyConfirmed":true})
    };
    for item in [&book, &backup] {
        table
            .ok(
                owner,
                owner,
                json!({"kind":"equip","itemId":item,"equipped":true}),
            )
            .await;
    }
    let runtime = format!("characters/{}/runtime", owner.character);
    let (status, prepared) = table
        .request(owner, Method::GET, &runtime, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{prepared}");
    assert_eq!(prepared["preparedSpells"], json!([]));
    let before_study = table.view(owner, owner).await;
    assert_eq!(
        row(&before_study, &book)["gear"]["spellbookStudy"][0]["removals"][0]["reference"],
        reference(PREPARED)
    );
    let magic_options = format!("characters/{}/magic/options", owner.character);
    assert_eq!(
        table
            .request(
                owner,
                Method::POST,
                &magic_options,
                json!({"spell":reference(COPY)})
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let wrong_copy = table.intent(owner, owner, activation(&backup)).await;
    assert_eq!(
        table.submit(owner, owner, wrong_copy, false).await.0,
        StatusCode::CONFLICT
    );
    table.ok(owner, owner, activation(&book)).await;
    let (status, prepared) = table
        .request(owner, Method::GET, &runtime, Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK, "{prepared}");
    assert_eq!(
        prepared["preparedSpells"][0]["prepared"],
        json!([reference(COPY)])
    );
    let observed = table.view(owner, owner).await;
    assert_eq!(row(&observed, &book)["gear"]["charges"]["current"], 2);
    let own_copy = command(
        &observed,
        &backup,
        &book,
        COPY,
        60,
        json!({"kind":"wallet"}),
    );
    assert_eq!(
        table.submit(owner, owner, own_copy, false).await.0,
        StatusCode::OK
    );
    let observed = table.view(owner, owner).await;
    assert_eq!(observed["wallet"]["pp"], 4);
    assert_eq!(
        row(&observed, &backup)["gear"]["spellbookRecording"]["copiedSpells"][0]["reference"],
        reference(COPY)
    );

    let unaffordable = command(
        &observed,
        &book,
        &source,
        OTHER_SCHOOL,
        120,
        json!({"kind":"wallet"}),
    );
    assert_eq!(
        table.submit(owner, owner, unaffordable, false).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(table.view(owner, owner).await["wallet"]["pp"], 4);

    let materials = json!({"kind":"attestedMaterials","reason":"Inchiostri e materiali già consumati al tavolo"});
    let unprivileged = command(
        &observed,
        &book,
        &source,
        OTHER_SCHOOL,
        120,
        materials.clone(),
    );
    assert_eq!(
        table.submit(owner, owner, unprivileged, false).await.0,
        StatusCode::FORBIDDEN
    );
    let from_dm = table.view(&table.dm, owner).await;
    let authorized = command(&from_dm, &book, &source, OTHER_SCHOOL, 120, materials);
    assert_eq!(
        table.submit(&table.dm, owner, authorized, false).await.0,
        StatusCode::OK
    );
    let observed = table.view(owner, owner).await;
    assert_eq!(observed["wallet"]["pp"], 4);
    assert_eq!(observed["ledger"].as_array().unwrap().len(), 2);
    assert_eq!(
        row(&observed, &book)["gear"]["spellbookRecording"]["copiedSpells"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        !row(&observed, &book)["gear"]["spellbookStudy"]
            .to_string()
            .contains(OTHER_SCHOOL)
    );

    let recipient = &table.second;
    let recipient_id = table.token(recipient).await;
    let offer = table.ok(owner, owner, json!({"kind":"offerItem","itemId":book,
        "expectedItemRevision":row(&observed,&book)["revision"],"recipientId":recipient_id,"quantity":1})).await["offerId"].clone();
    table
        .ok(
            recipient,
            recipient,
            json!({"kind":"acceptOffer","offerId":offer,"expectedOfferRevision":1}),
        )
        .await;
    attune(&table, recipient, &book).await;
    let fresh = table.ok(&table.dm, recipient, assign(BOOK)).await["itemId"].clone();
    attune(&table, recipient, &fresh).await;
    let received = table.view(recipient, recipient).await;
    assert_eq!(
        row(&received, &book)["gear"]["spellbookRecording"]["copiedSpells"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let new_options = row(&received, &fresh)["gear"]["spellbookRecording"]["options"]
        .as_array()
        .unwrap();
    let reduced = new_options
        .iter()
        .find(|option| option["spell"] == reference(COPY))
        .unwrap();
    assert_eq!(reduced["mode"], "copy");
    assert_eq!(reduced["minutes"], 60);
    assert_eq!(reduced["cost"]["gp"], 25);
    let ordinary = new_options
        .iter()
        .find(|option| option["spell"] == reference(OTHER_SCHOOL))
        .unwrap();
    assert_eq!(ordinary["minutes"], 120);
    assert_eq!(ordinary["cost"]["gp"], 50);
    let written: Uuid = sqlx::query_scalar(
        "SELECT written_by_character_id FROM grimoria.inventory_spellbook_entries
        WHERE (campaign_id,item_id,spell_entry_id)=($1,$2,$3)",
    )
    .bind(table.campaign)
    .bind(book.as_str().unwrap().parse::<Uuid>().unwrap())
    .bind(COPY)
    .fetch_one(&table.db)
    .await
    .unwrap();
    assert_eq!(written, owner.character);
}
