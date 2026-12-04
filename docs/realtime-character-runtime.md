# Latenza di Character Runtime · #412

## Misura e attribuzione

Il gesto misurato corregge da 31 a 30 i PF correnti di una scheda trascritta, con sessione attiva. Un giocatore usa Chromium con tablet touch emulato 820 × 1180. Il Dungeon Master osserva la stessa scheda da un contesto autorizzato indipendente a 1440 × 900. Il banco usa solo dati sintetici e blocca il service worker per controllare gli asset effettivamente misurati. Le prove LAN eseguono due namespace collegati da veth, senza route predefinita, con HTTPS e WSS. Browser, server, proxy e PostgreSQL 18.6 usano lo stesso host. PostgreSQL parte vuoto a ogni run, su tmpfs e socket Unix.

| Riferimento · correzione PF | Campioni | Locale p50 / p95 | Peer p50 / p95 |
| --- | ---: | ---: | ---: |
| Qualifica storica v0.5.0 | 30 | 25,8 / 33,8 ms | 439,7 / 981,4 ms |
| Ripetizione con l’immagine pubblicata v0.5.0 | 30 | 35,1 / 50,1 ms | 423,9 / 926,7 ms |

La ripetizione usa server e asset dell’OCI `sha256:b8951b360d73dbe72bee87f2e629995d9432065e7040de17d03021c24149f7a1`, commit `d65e85c4666be0d6f57c03391cd4d868b2a47e45`. Il percorso di misura storico include anche l’anteprima del danno assistito e la conferma. La conferma ha registrato p95 di 49,3 ms in locale e 930,7 ms sul Dungeon Master, con un campione di 30 gesti dopo due riscaldamenti.

Il server pubblicato rilegge l’outbox a intervalli di un secondo. La fase del timer rispetto al commit spiega un’attesa da quasi zero a quasi un secondo. Per misurare il contributo individuale delle fasi, il banco correla l’ID del comando, il cursore privato del secondo client e la revisione restituita dalla proiezione. Impone che il valore visibile nel primo frame osservato corrisponda esattamente a quella revisione. Distribuisce i gesti nel periodo del timer con attese di preparazione fuori misura. I percentili usano il rango più vicino.

La correzione usa una notifica PostgreSQL emessa con l’append dell’outbox. Il commit la rende disponibile al listener. La notifica risveglia solo le sottoscrizioni del destinatario e della campagna interessati. Per la consegna valgono le verifiche di accesso del percorso esistente e la rilettura durevole tramite cursore. Il timer resta il recupero per listener assente, perdita del segnale, presenza e cambi di accesso. I client riutilizzano la stessa sincronizzazione Socket.IO e gli stessi cursori di replay dopo la riconnessione.

## Confronto a parità di build

La coppia strumentata isola il meccanismo di consegna sul codice v0.5.0 con le sole modifiche dell’outbox e le sonde. Stesso binario ottimizzato, stessi asset, stesso runner, Chromium 159.0.8154.6 e LAN isolata. Ogni condizione usa due gesti di riscaldamento e 30 campioni. In entrambe le condizioni ogni gesto si associa a un solo cursore ricevuto e accettato dal client del Dungeon Master. Il run senza segnale ascolta il timer, con lo stesso append transazionale. Le misure sono p50 / p95 in millisecondi.

| Fase | Solo timer | Con segnale |
| --- | ---: | ---: |
| Invio dopo il gesto | 0,20 / 0,30 | 0,20 / 0,30 |
| Invio → ricezione dopo il parsing | 1,36 / 1,80 | 1,44 / 1,93 |
| Validazione, esecuzione e storico | 3,38 / 7,78 | 3,36 / 7,69 |
| Scrittura outbox | 1,89 / 4,31 | 1,31 / 2,83 |
| Commit PostgreSQL | 0,12 / 0,39 | 0,13 / 0,28 |
| Commit → inizio consegna | 474,44 / 928,12 | 0,12 / 0,30 |
| Autorizzazione per la lettura | 0,92 / 1,68 | 0,85 / 1,30 |
| Lettura outbox e replay | 1,29 / 2,90 | 0,92 / 2,33 |
| Controllo finale e accodamento socket | 0,56 / 1,24 | 0,50 / 1,23 |
| Accodamento socket → ricezione browser | 0,52 / 1,76 | 0,46 / 1,04 |
| Ricezione → invalidazione | 0,10 / 0,20 | 0,10 / 0,20 |
| Invalidazione → richiesta proiezione | 1,90 / 2,80 | 1,70 / 2,50 |
| Richiesta e decodifica della proiezione | 4,60 / 11,20 | 5,70 / 12,80 |
| Proiezione → frame osservato | 7,00 / 10,40 | 9,30 / 16,00 |
| Gesto → frame del giocatore | 33,90 / 56,20 | 43,20 / 51,80 |
| Gesto → frame del Dungeon Master | 497,70 / 991,10 | 26,80 / 36,80 |

Il p95 del Dungeon Master passa da **991,1 a 36,8 ms**. Il tratto tra commit e inizio consegna passa da **928,12 a 0,30 ms**. Al ritorno online il Dungeon Master ha letto e mostrato la revisione 65 in entrambe le condizioni, rispettivamente in 64,5 e 67,9 ms in un singolo scenario separato per condizione. Le singole fasi si possono sovrapporre. I loro percentili descrivono distribuzioni diverse. Il p95 locale di 51,8 ms appartiene a questa build strumentata e alla sua finestra di carico, mentre 33,8 ms resta la misura storica.

Il browser può richiedere più proiezioni in parallelo e una risposta relativa alla stessa revisione può terminare dopo il frame aggiornato. Nella serie con timer il minimo del tratto proiezione → frame era −5 ms per una risposta parallela. Il runner consegnato associa la fase alla prima proiezione della stessa revisione che ha completato la decodifica entro il frame osservato.

## Verifiche della build integrata

La correzione PF usa il dialogo di Character Runtime e prepara l’anteprima prima del cronometro. Nel preflight ottimizzato, 30 conferme hanno dato **62,4 ms al p95 locale** e **48,6 ms al p95 del Dungeon Master**. Il p95 dal commit all’inizio della consegna è stato di 0,39 ms. La risposta HTTP ha raggiunto 11,2 ms al p95. Il tratto risposta → aggiornamento visibile sul client di origine ha raggiunto 53,8 ms al p95. Il peer ha recuperato la revisione 65 in 43,5 ms dopo il ritorno online nello scenario separato.

La gestione di Magia consuma uno slot di livello II dal dialogo aperto attraverso i simboli del livello. Nel preflight, 30 conferme hanno dato **106,1 ms al p95 locale** e **56,2 ms al p95 del Dungeon Master**, con un p95 commit → inizio consegna di 0,23 ms. Dopo la riconnessione il peer ha riaperto Magia dalla scheda Generale e ha visto la revisione 65. I 156 ms di questa prova includono il tocco per riaprire la sottotab.

Il test Socket.IO eseguito sul binario integrato e su un database effimero ha superato i quattro controlli di origine, autenticazione, convergenza con consegna privata e revoca. Verifica più dispositivi, replay, accessi dopo un cambio di identità e deduplicazione dei comandi. Il nuovo test PostgreSQL verifica il segnale di una transazione confermata, uno solo per destinatario in presenza di più invalidazioni, e l’assenza di segnale dopo il rollback.

## Riproduzione

Preparare un binario ottimizzato, gli asset web di produzione e Playwright con Chromium secondo [le prove Builder](../tests/builder/README.md). Impostare `DATABASE_URL` su un database nuovo per ciascuna esecuzione. Il launcher riserva una porta su loopback, migra il database e avvia l’app con il token di configurazione della fixture.

```bash
export GRIMORIA_QA_SERVER=/percorso/grimoria-server
export GRIMORIA_QA_WEB_DIR=/percorso/web
export GRIMORIA_QA_PERFORMANCE_REVISION=$(git rev-parse HEAD)
export GRIMORIA_QA_PERFORMANCE_LABEL=pf-solo-timer
export GRIMORIA_QA_OUT=/percorso/nuovo/solo-timer
GRIMORIA_REALTIME_WAKE=0 bash tests/runtime/run-realtime-qualification.sh
```

Per l’altra condizione usare una directory nuova, un database nuovo ed eseguire il launcher con il valore predefinito di `GRIMORIA_REALTIME_WAKE`. Il sottocomando facoltativo `slot` usa il consumo di uno slot dalla finestra del livello di Magia e controlla che il Dungeon Master visualizzi il saldo della stessa revisione. Usare una build con Character Runtime per questa prova. Ogni esecuzione salva campioni, revisioni e misure in `report.json`. Verifica anche il recupero dell’ultimo aggiornamento dopo il ritorno online del peer.

Per la variante LAN avviare lo stesso server e il runner `node tests/runtime/realtime-timing.mjs` nei rispettivi namespace, con `GRIMORIA_PUBLIC_ORIGIN=https://192.168.77.1:18443` e `GRIMORIA_QA_TLS_SPKI` impostato al pin del certificato temporaneo. Preparare `GRIMORIA_QA_OUT` con `server.log` come destinazione del log del server, e passare al runner `GRIMORIA_BUILDER_TEST_TOKEN` e `GRIMORIA_QA_POSTGRES_VERSION`. Mantiene gli stessi selettori, dati e criteri del launcher loopback.

`GRIMORIA_RUNTIME_TIMING=1` abilita i riferimenti tecnici nel log del server. I log della misura contengono timestamp, ID opachi dei comandi e cursori, revisioni e nomi delle fasi. I dati della scheda e le credenziali restano fuori da queste righe. Nel browser solo la fixture di qualifica installa la callback di misura e gli osservatori WebSocket e DOM. Le durate trasversali al processo valgono sull’host condiviso senza correzioni dell’orologio durante la prova. Il completamento PostgreSQL può risvegliare il listener prima del rientro della callback `commit()` nello scrittore. Un intervallo firmato intorno allo zero rappresenta la sovrapposizione di queste fasi. Le misure DOM hanno la risoluzione di un frame e la fine della proiezione include la decodifica JSON eseguita dall’app. Il banco LAN isolato non misura radio, dispositivi iPad fisici, orologi remoti o capacità sotto carico multi-campagna.
