# Narrative Engine

Nella Libreria di RTDungeon, **Nuova esperienza** apre il Block Editor. Il Dungeon Master può conservare una bozza incompleta, controllarne la validità, provarla con partecipanti virtuali e avviarla per i personaggi scelti. La [matrice delle primitive e gli esempi di composizione](narrative-primitives.md) descrivono i comandi e tre percorsi da costruire al tavolo.

## Definizione e avvio

Il formato v1 identifica il registro, la versione delle primitive, le variabili, il nodo d’ingresso e le connessioni fra le uscite e i nodi successivi. La disposizione verticale del Block Editor è una vista di questo grafo. I rami condividono un punto di convergenza quando la struttura lo permette. Un editor che incontra una struttura che non può rappresentare conserva la definizione originale. Un futuro Node Editor dovrà usare lo stesso formato e lo stesso validatore.

Il salvataggio modifica la bozza con controllo della revisione attesa. All’avvio il server valida tipi, porte, riferimenti, versioni, aciclicità e raggiungibilità. Congela la revisione dell’esperienza e le revisioni dei documenti o delle sequenze richiamati. Ogni esecuzione ha un’identità, un pubblico e uno stato propri. Il Dungeon Master può correggere un errore indicato su un blocco e validare di nuovo prima di pubblicare.

## Dal grafo al tavolo

Il server esegue le operazioni pronte e salva in PostgreSQL le posizioni, le variabili, i risultati consolidati e le attese. Un percorso può riguardare un singolo personaggio. Le interazioni di gruppo raccolgono le risposte secondo la regola del blocco. Un punto di sincronizzazione esplicito riunisce i partecipanti ancora attivi. Pareggi e quorum mancanti possono richiedere l’intervento del Dungeon Master.

- **Diretta e Live.** Un blocco pubblica attraverso il Program esistente. Per una sequenza avvia la timeline di Synchronized Live e può attendere la conclusione naturale oppure seguire un’uscita per l’interruzione. Il buffering di un tablet resta locale. Una sostituzione manuale conserva le richieste pendenti. Se un blocco successivo tenta di sovrascrivere il nuovo Program, il monitor indica il conflitto. Il Dungeon Master riprende la Diretta e ritenta il blocco per il pubblico interessato.
- **Tiri fisici.** Il servizio di tiri restituisce il totale comunicato dal giocatore. La regola configurata può selezionare un ramo oppure attendere la decisione del Dungeon Master. Il tiro e la sua accettazione nell’istanza vengono salvati nella stessa transazione. Una correzione successiva conserva sia il risultato consolidato sia la correzione. Nessun ramo già completato viene rieseguito.
- **Reveal e votazioni.** Il giocatore riceve la domanda, le proprie risposte e i contenuti del proprio percorso. La consegna del segreto crea una pubblicazione autorizzata per i destinatari sbloccati. Il Dungeon Master sceglie separatamente se farla apparire nell’Inventario. I conteggi divulgabili vengono costruiti sul server. L’identità del personaggio e l’iscrizione corrente regolano la visibilità anche dopo una riconnessione.
- **Conseguenze.** L’Ispirazione Eroica passa attraverso il comando di Character Runtime con i controlli sulla scheda e sul ruolo del Dungeon Master. L’identità del comando comprende istanza, attivazione, operazione e, quando pertinente, personaggio. Un errore conserva l’effetto pendente e le ricevute delle operazioni già applicate.
- **Simulazione privata.** La simulazione usa lo stesso interprete con personaggi virtuali e un adattatore che registra gli esiti simulati. I comandi, le pubblicazioni simulate e le proiezioni di prova sono privati al Dungeon Master che le ha avviate. Il monitor consente di inserire un totale fisico, confermare una risposta e seguire il percorso risultante.

## Orologio, permessi e recupero

La pausa conserva il tempo restante delle attese narrative relative. La durata massima dell’istanza è una scadenza assoluta di trenta giorni. La timeline multimediale mantiene il suo stato autorevole. Nel monitor il Dungeon Master può risolvere un’attesa, intervenire sulle risposte, revocare un destinatario, sospendere, riprendere o concludere. La perdita del ruolo o dell’iscrizione del Dungeon Master sospende la conduzione. Un altro Dungeon Master può assumersela con una ripresa esplicita, registrata nello storico.

Un solo worker per processo interroga le scadenze indicizzate e i segnali PostgreSQL ogni 250 ms. Quando riparte, usa lo stato durevole e le ricevute dei domini. Le transazioni serializzano i comandi concorrenti. Il frontend rilegge le proiezioni autorizzate all’invalidazione Socket.IO e al rientro. Lo storico registra autore, istanza, revisione e interventi. Le informazioni interne al percorso restano riservate ai Dungeon Master.

## Contratto per gli altri editor

Le route sono relative a `/api/v1/campaigns/{campaign}/narrative`. Il chiamante usa una sessione di campagna autenticata. Per i comandi mantiene lo stesso `commandId` nel retry della stessa intenzione e invia `protocolVersion` ed `expectedMembershipEpoch`.

| Operazione | Route e controllo |
| --- | --- |
| Leggere il catalogo o validare una bozza | `GET /engine/registry`, `POST /engine/validate`. Errori e avvisi identificano blocco e campo. |
| Simulare | `POST /engine/simulations` con grafo e numero di partecipanti virtuali. |
| Avviare | `POST /engine/runs` con definizione, revisione, pubblico, policy delle richieste e revisione attesa del Program. |
| Consultare | `GET /engine/runs` e `GET /engine/runs/{id}` restituiscono la proiezione autorizzata. |
| Rispondere o intervenire | `PUT /engine/runs/{id}` con azione, revisione attesa e identificativo di attivazione quando richiesto. Per un giocatore vale la revisione della sua proiezione. Per il Dungeon Master vale quella dell’istanza. |

La v1 ammette 32 esecuzioni reali attive per campagna e 8 simulazioni attive per Dungeon Master. I limiti dei grafi e delle attivazioni sono nella [matrice del registro](narrative-primitives.md). La [qualifica integrata](https://github.com/ImJstNickDev/Grimoria/issues/432) raccoglie scenari, misure e limiti del banco. Per il ripristino occorrono il database e il volume dei media dello stesso backup. [Aggiornamento e backup](deploy.md#aggiornare-alla-v055)
