# Misurare il Character Builder

Usare un database PostgreSQL 18 vuoto e dedicato al collaudo. Compilare il server in modalità release e gli asset web di produzione. Il runner avvia il server su loopback, installa le fixture via API e misura il Builder a `820 × 1180` con tocco. Usa 30 campioni per azione dopo due riscaldamenti. L’attivazione ha un campione separato per impostazione predefinita. Imposta `GRIMORIA_BUILDER_PERFORMANCE_ACTIVATIONS=30` per misurare 30 bozze successive. Il Dungeon Master archivia ogni scheda sintetica fuori dalla finestra di misura per liberare il posto del giocatore.

```bash
cargo build --release --locked -p grimoria-server --bin grimoria-server
npm ci
npm run build
npm ci --prefix tests/builder
npm exec --prefix tests/builder -- playwright-core install --only-shell chromium

GRIMORIA_BUILDER_SERVER=target/release/grimoria-server \
GRIMORIA_BUILDER_PERFORMANCE=1 \
GRIMORIA_BUILDER_TIMING=1 \
GRIMORIA_BUILDER_PERFORMANCE_REQUIRE_TIMING=1 \
GRIMORIA_BUILDER_PERFORMANCE_LABEL=candidata \
GRIMORIA_BUILDER_PERFORMANCE_ENTRIES=5000 \
GRIMORIA_BUILDER_PERFORMANCE_OUTPUT=/tmp/grimoria-candidata.json \
bash tests/builder/run.sh
```

Per confrontare la v0.4.1, usa un altro database vuoto e imposta `GRIMORIA_BUILDER_SERVER` e `GRIMORIA_BUILDER_WEB_DIR` ai percorsi di server e client della v0.4.1. Usa la stessa macchina, browser, numero di voci aggiunte, impostazioni di rete e azioni. La v0.4.1 pubblicata non emette le fasi `Server-Timing`. Togli `GRIMORIA_BUILDER_PERFORMANCE_REQUIRE_TIMING` per quella serie. Riporta separatamente versione di PostgreSQL, commit o digest dei due server, concorrenza durante il test e volume effettivo della fixture. La scala sintetica aggiunge voci di incantesimo e oggetto con dati di fantasia.

- `GRIMORIA_BUILDER_PERFORMANCE_RTT` imposta il ritardo aggiunto al percorso HTTP della bozza dal relay di Playwright. Il valore predefinito è 80 ms, metà prima di inoltrare la richiesta e metà dopo aver ricevuto la risposta. Il rapporto include tre coppie di richieste allo stesso endpoint di controllo con e senza relay. Imposta 0 per misurare il loopback direttamente.
- `GRIMORIA_BUILDER_PERFORMANCE_TRIALS`, `GRIMORIA_BUILDER_PERFORMANCE_WARMUP` e `GRIMORIA_BUILDER_PERFORMANCE_ACTIONS` controllano quante prove eseguire e i nomi delle azioni. Un collaudo veloce può usare due campioni a rete locale su tutte le azioni.
- `GRIMORIA_BUILDER_PERFORMANCE_FIXTURE` può indicare un modulo locale con `prepare({ browser, origin, rttMs, extraEntries })`. Usa il servizio su loopback già avviato e il token di inizializzazione effimero del runner. Restituisce `{ profile, actions }` con la forma di `performance-fixture.mjs`, che può anche essere riutilizzato per navigare. Conservare pack e credenziali fuori dal repository. Il report include misure, dimensioni e conteggi delle richieste. Omettere nomi, identificativi delle bozze e payload dalla descrizione del profilo.

## Interpretare il rapporto

Prima di ogni campione il runner attende che le richieste di catalogo già emesse si concludano, per distinguere una selezione a bozza aperta dal lavoro di apertura o da una raffica. Il cronometro parte dall’evento DOM del gesto. `feedbackMs` indica il primo frame con il nuovo valore, `dispatchMs` il tratto prima dell’invio, `httpMs` il tempo fino al body secondo Resource Timing. `parseMs` stima la parte di decodifica JSON successiva alla ricezione. `confirmedMs` arriva al frame applicato dopo la lettura del risultato e la fine dell’attesa. Per il cambio di quantità il gesto misurato è la conferma del campo. Il conteggio delle richieste di dettaglio include quelle emesse fino a quel frame.

Il server aggiunge le fasi solo quando `GRIMORIA_BUILDER_TIMING=1`. `pool` include l’acquisizione e l’avvio della transazione. `access` e `draft_read` includono le verifiche SQL e le eventuali attese dei rispettivi lock. `catalog_sql` include query, trasferimento dal database e decodifica SQLx. Le metriche successive coprono conversione in Rust, policy, preparazione dei dati del motore, calcolo, commit e codifica dell’anteprima. `server` copre anche il lavoro fuori dalle singole fasi fino alla risposta pronta. `catalog_rows` conta le righe meccaniche restituite da SQL. Per distinguere l’esecuzione di PostgreSQL dal trasferimento e dalla decodifica, raccogliere un piano `EXPLAIN (ANALYZE, BUFFERS)` sulla stessa fixture isolata.

I budget di riferimento per la selezione a bozza aperta sono p95 entro 100 ms per il riscontro, 650 ms per la conferma con 80 ms aggiunti al percorso browser e 300 ms per il server. Confrontare apertura, salvataggio e attivazione separatamente. Il runner verifica ogni risposta e conta le richieste associate al gesto. Le soglie temporali si valutano su una macchina di collaudo controllata. I test funzionali e di concorrenza restano ripetibili in CI senza soglie wall-clock.

Per raccogliere una serie reale confrontabile, usare gli stessi manuali qualificati e una bozza riproducibile, per esempio un Eladrin Ranger che alterna due stagioni. Raccogliere anche un piccolo scenario con richieste sovrapposte e annotarlo a parte. Usare p50 e p95 al rango più vicino e registrare il numero di campioni esclusi dal riscaldamento. Tenere il risultato di rete locale distinto dal tocco sul tablet.
