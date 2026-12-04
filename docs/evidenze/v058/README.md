# Qualifica di Combat & Encounters

## Dal tavolo alla scheda

Due Dungeon Master hanno condotto un incontro sintetico con due giocatori inclusi e un terzo escluso. Il Dungeon Master ha preparato un cavaliere da una revisione Homebrew del Compendium, tre sentinelle in gruppo e una civetta controllata. Il giocatore ha comunicato **16** con un tiro fisico di 14 e un modificatore di +2. Il registro e l’ordine hanno conservato 16 anche al retry.

| Percorso | Evidenza |
| --- | --- |
| Preparazione prima della sessione | [Libreria](libreria.webp) · [Selezione dal Compendium](compendium.webp) |
| Condurre e consultare una creatura | [Shadowfell su desktop](incontro-shadowfell.webp) · [Celestia in densità Compact](incontro-celestia-compatto.webp) · [Regia a 320 px](regia-viewport-stretto.webp) |
| Rispondere e registrare il turno | [Totale fisico su telefono](iniziativa-telefono.webp) · [Disponibilità del partecipante](disponibilita-tablet.webp) |
| Cambiare ciò che il tavolo conosce | [Public](public-telefono.webp) · [Discover](discover-telefono.webp) · [Hidden](hidden-telefono.webp) |
| Danno e sospensione | [Registrazione del danno](danno.webp) · [Ancoraggio](ancoraggio.webp) · [Richiamo della creatura ferita](richiamo.webp) · [Ripresa selettiva](ripresa.webp) |
| Tablet e secondo motore browser | [Ordine sul Lenovo](lenovo-ordine.webp) · [Tastiera Android](lenovo-tastiera.webp) · [WebKitGTK su Linux](webkitgtk.webp) |

Il passaggio da 36 a 24 PF ha reso visibile «Ferito» al giocatore autorizzato. Il test server copre anche 25, 13, 12 e zero PF e verifica che la proiezione ometta i valori numerici. Il turno della civetta ha attivato l’avviso del suo controllore. Durante la presentazione cinematografica la barra ha ceduto il posto a Live. Alla chiusura è riapparso l’avviso ancora valido.

Due contesti Chromium dello stesso giocatore hanno visto il medesimo turno e la spesa della stessa reazione. Uno è rimasto offline durante l’avanzamento. Al rientro ha ricevuto il turno corrente, quindi entrambi hanno osservato il ripristino della reazione all’inizio della successiva attivazione del personaggio.

La revisione visiva ha portato a correggere i comandi che andavano a capo a 320 e 360 px, la distinzione tra selezione e turno e la posizione della conferma del tiro con il tastierino aperto. Chromium ha esercitato sette viewport da 320 × 680 a 1920 × 1080 nei temi Shadowfell e Celestia. Sul Lenovo TB-8505F fisico il giocatore ha aperto l’ordine, usato la tastiera Android e registrato 1,5 m su 9 per il famiglio. Il server ha restituito 7,5 m. Le dimensioni iPad sono state emulate. La prova WebKitGTK 2.54.3 è stata eseguita su Linux. [Configurazioni e verifiche per dispositivo](interfaccia.json)

## Persistenza, regole e privacy

| Scenari | Contratto verificato |
| --- | --- |
| A–D | Revisione dell’incontro indipendente dalle modifiche successive in Libreria, totale fisico già modificato, PF individuali nel gruppo e controllo distinto dei famigli. |
| E–H | Avanzamento esclusivo del Dungeon Master, confini del turno dopo un riordino o un rinforzo, scoperta persistente, occultamento individuale e soglie esatte della salute. |
| I, L–N | Reazione fuori turno, movimento parziale, Azione Impetuosa e suo recupero con riposo, effetto di tre round su ancore differenti, sospensione e ripresa scelta. Il ritorno a una visita precedente conserva spese e scadenze. |
| O–Q | Modifiche dalla scheda e dall’incontro sul medesimo stato, precedenza di Live, conflitto fra due Dungeon Master. Due richieste di avanzamento sulla stessa revisione consolidano una sola transizione. |
| R–T | Recupero dopo interruzione, retry dell’ultimo comando, proiezioni HTTP e invalidazioni per destinatario, revoca e cambio del personaggio, aggiornamento dalla v0.5.7 ufficiale. |

Il test sui gruppi cambia la composizione di una riga durante il turno. Un effetto di fine turno scade soltanto per la creatura che aveva iniziato quella finestra. Al richiamo della stessa civetta in un altro incontro, il Dungeon Master ritrova PF e durata precedenti. Un nuovo esemplare della stessa definizione riceve la propria identità.

Le verifiche PostgreSQL confrontano i payload del giocatore incluso, del controllore e dell’escluso e contano gli eventi outbox destinati a ciascuno. Un passaggio fra due nemici nascosti conserva la proiezione e il numero di invalidazioni del giocatore. Nel browser del giocatore escluso sono stati osservati 2 frame WebSocket senza i marcatori riservati dell’incontro. La cache della PWA conteneva 30 risorse della shell e zero richieste API. La risposta HTTP in Hidden riportava `no-store`. La cronologia riservata usa gli eventi originali della scheda e gli intervalli effettivi di partecipazione. Una revoca o un cambio di personaggio impediscono l’utilizzo dei comandi obsoleti. [Test di visibilità](../../../crates/server/tests/narrative_program/combat_visibility.rs) · [Test di progressione](../../../crates/server/tests/narrative_program/combat_journeys.rs)

L’aggiornamento della copia v0.5.7 ha conservato i conteggi e le impronte delle righe di tutte le 85 tabelle precedenti. Le proiezioni di scheda, PF, inventario e risorse, quattro esecuzioni narrative e cento eventi recuperati hanno mantenuto gli stessi dati. I tre asset sono rimasti leggibili, incluso il video di 87.784.915 byte con accesso Range. Due riavvii hanno verificato prima la richiesta di iniziativa pendente, poi turno, ordine, disponibilità utilizzate, condizioni e round residui. [Procedura di aggiornamento](../../deploy.md#aggiornare-alla-v058)

La verifica privata ha controllato i digest dei dodici archivi selezionati, 1.188 stat block, 3.397 riferimenti di difesa e 40 revisioni esplicite. Il registro specifica le edizioni di Azione Impetuosa, le restrizioni di Velocità e le condizioni qualificate. Le capacità che dipendono da una decisione del tavolo seguono il percorso assistito o manuale. [Registro di copertura](../../../contracts/rules/README.md)

## Tempi di conduzione

Il banco locale usa un server Rust debug, PostgreSQL 18, Socket.IO e Chromium sullo stesso host. Ciascun incontro comprende due personaggi, un capitano e un gruppo di sentinelle. Un personaggio possiede 60 istanze di inventario e un effetto modifica la CA. Il capitano ha cinque effetti. Il secondo Dungeon Master osserva la revisione nel workspace. Il giocatore osserva il proprio turno dalla scheda. I tempi HTTP comprendono la risposta. La misura del secondo Dungeon Master termina al callback di animazione successivo alla nuova revisione nel DOM. Trasporto su una LAN diversa e scansione fisica dello schermo richiedono misure dedicate.

I percentili usano il rango intero superiore. Ogni dimensione comprende 15 avanzamenti ordinari più un avanzamento con scadenza. La riconnessione viene provata una volta per dimensione. Il tempo dell’avviso al giocatore comprende l’attesa del secondo Dungeon Master e una rilettura di verifica. È un limite superiore al tempo di comparsa. [Campioni per operazione e fasi del comando](misure.json) · [Procedura ripetibile](../../../tests/runtime/README.md)

| Partecipanti | Avanzamento HTTP p50 / p95 | Commit p95 | Secondo Dungeon Master p50 / p95 | Avviso giocatore, limite superiore p95 |
| ---: | ---: | ---: | ---: | ---: |
| 6 | 19,6 / 23,2 ms | 5,8 ms | 66,2 / 82,6 ms | 115,1 ms |
| 24 | 20,9 / 26,7 ms | 9,8 ms | 82,0 / 83,0 ms | 108,5 ms |
| 90 | 30,3 / 35,5 ms | 7,1 ms | 99,4 / 99,9 ms | 140,2 ms |

Con un personaggio selezionato, la prima misura di sei cambi turno aveva prodotto sei richieste HTTP al runtime e sei all’Inventario. Dopo la correzione il medesimo percorso ha richiesto sei proiezioni Combat e zero letture di runtime e Inventario. La prova automatica sulle tre dimensioni ha verificato anche zero riletture della richiesta di iniziativa conclusa. Una modifica reale dei PF dalla scheda ha aggiornato il dettaglio aperto, e una correzione effettuata nel workspace è stata riletta sulla scheda.

## Confronto di Character Runtime

La stessa fixture ha eseguito 60 comandi per operazione e versione dopo due comandi di riscaldamento. Entrambe le versioni hanno usato binari Rust debug, la stessa versione di Chromium, database dedicati e due client sullo stesso host. La misura inizia al comando e termina al rendering della scheda sul secondo client. Il server ha conservato il risveglio immediato dell’outbox al commit.

| Operazione | v0.5.7 p50 / p95 | v0.5.8 p50 / p95 |
| --- | ---: | ---: |
| Punti ferita | 76,5 / 92,0 ms | 80,1 / 91,9 ms |
| Slot | 75,3 / 91,3 ms | 74,0 / 94,3 ms |

Durante le serie senza incontro attivo i due client hanno effettuato zero letture aggiuntive della proiezione Combat. Il confronto include la correzione che limita le riletture ai cambiamenti pertinenti. Questi percentili descrivono il banco locale. I dati completi riportano anche latenza HTTP, rilettura della proiezione e rendering. [Dati dei quattro confronti](scheda.json)
