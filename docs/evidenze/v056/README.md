# Narrative Studio al tavolo

Le immagini mostrano una campagna sintetica aperta in Grimoria. *Il sigillo del corvo* è stato composto dal canvas collegando documento, tiro fisico, condizione, reveal, visione cinematografica, ricongiungimento e conclusione. Dopo la simulazione con due personaggi virtuali, il Dungeon Master ha avviato l’esperienza in Diretta per un personaggio della campagna.

| Percorso | Evidenza |
| --- | --- |
| Iniziare una bozza o scegliere una storia già strutturata | [Canvas vuoto](editor-vuoto.webp) · [Sette modelli](modelli.webp) |
| Configurare una prova, leggerne la CD e seguire il confronto | [Arcano e condizione](prova-arcano.webp) · [Preset e variabili](preset-variabili.webp) |
| Organizzare la bozza, annotare un ramo e raggiungere un errore | [Gruppo e commento](gruppo-commento.webp) · [Verifica](validazione.webp) |
| Conservare una convergenza avanzata quando si chiede la modalità Blocchi | [Motivo indicato nell’editor](grafo-avanzato.webp) |
| Seguire un singolo partecipante e cambiare l’inquadratura | [Debug sul grafo](debug.webp) · [Registrazione del canvas e della simulazione](canvas-simulazione.webm) |
| Riaprire le proprietà e navigare con lo spazio di un tablet o telefono | [iPad verticale emulato, Celestia](nodi-celestia.webp) · [Telefono](proprieta-telefono.webp) · [Lenovo fisico](lenovo.webp) |

## Composizione, esecuzione e riservatezza

- La prova di equivalenza cambia editor sei volte. Modifica lo stesso campo da entrambe le rappresentazioni, salva una disposizione diversa ed esegue il grafo prima e dopo. A parità di totali 18 e 8, i due partecipanti ritrovano gli stessi identificatori, passaggi, risposte, variabili ed effetti. Il server ha anche eseguito tutti e sette i modelli con due partecipanti e due serie di input ciascuno. La visione richiede la selezione di una sequenza reale. [Test riproducibile](../../../tests/runtime/narrative-studio.mjs)
- Con due Dungeon Master, un aggiornamento semantico seguito da un salvataggio del layout sulla revisione precedente ha prodotto un conflitto. L’interfaccia ha conservato il lavoro del secondo autore in una copia. Una bozza con versione futura si è aperta in consultazione protetta. La prova PostgreSQL salva 181 nodi in bozza e ne verifica il rifiuto all’esecuzione. [Prove API e PostgreSQL](../../../crates/server/tests/narrative_program/engine.rs)
- Nella campagna di prova il giocatore autorizzato ha ricevuto la richiesta di tiro. Il dettaglio, il Program, gli avvisi e l’inventario hanno conservato il segreto del ramo futuro. Il dettaglio della simulazione privata e quello dell’esecuzione per un escluso hanno restituito 404. La lettura della definizione dal giocatore ha restituito 403. La regressione con due Dungeon Master e tre giocatori ha verificato anche allegati, chat, CD privata, ricevute, revoca e riconnessione su Socket.IO.
- Dall’immagine ufficiale v0.5.5 è stata salvata una campagna con un’interazione in attesa. Dopo il ripristino congiunto di PostgreSQL e media, il confronto di tutte le righe delle 78 tabelle ha dato gli stessi risultati. La richiesta ha conservato l’identificatore di attivazione. La risposta, ritentata con lo stesso comando, ha concluso il percorso una sola volta.

## Browser e dispositivi

Sul desktop Linux sono stati provati Chromium 158, Firefox 156.0.1 e WebKitGTK MiniBrowser 2.54.3. In Firefox e WebKit il trascinamento è passato da WebDriver. In MiniBrowser i pulsanti ordinari sono stati attivati nel documento durante la prova Xvfb. La PWA Chromium standalone ha riaperto la shell offline e recuperato la bozza al rientro. Dopo l’apertura del debug, CacheStorage conteneva 28 risorse della shell, zero URL API e zero occorrenze dei marcatori privati. Il renderer isolato di Grimoria Studio Linux ha salvato una bozza, cambiato editor e aperto il grafo della simulazione.

Sul Lenovo TB-8505F fisico con Android 14 e System WebView 156, il Dungeon Master ha selezionato e trascinato un nodo, scritto con la tastiera Android, cambiato modalità, regolato lo zoom, salvato e riaperto la bozza dopo una disconnessione. Sono stati osservati 18 eventi touch attendibili e uno spostamento di 44 CSS px. La matrice ha inoltre coperto 1920 × 1080, 1440 × 900, 1280 × 800, 1180 × 820, 820 × 1180 e 360 × 800 in entrambi i temi e nelle due densità. Le due dimensioni iPad sono emulate. Safari su iPad fisico resta da verificare.

## Prestazioni

Le distribuzioni registrate comprendono apertura e primo rendering, pan e zoom, spostamento, selezione multipla, proprietà, connessioni, disposizione automatica, cronologia e passaggio fra editor. I campioni riguardano il desktop locale. A 180 nodi l’heap JavaScript misurato era 14,9 MiB. [Condizioni e campioni](misure.json)

Su 30 operazioni per versione, il p95 dal comando PF alla visualizzazione sul secondo browser è stato 115,2 ms sulla v0.5.5 e 121,2 ms sulla candidata, eseguite in successione con build Rust debug e database distinti. Sulla candidata il primo passaggio con altre prove in parallelo ha misurato 299,3 ms. Per gli slot il p95 è stato 124,9 ms. Nella regressione video H.264/AAC il p95 dello scarto tra frame presentati su due Chromium locali è stato 40 ms.
