# Narrative Studio

Nella Libreria di RTDungeon, scegli **Nuova esperienza** oppure **Apri editor** su una bozza. Il selettore **Blocchi | Nodi** cambia la vista sul lavoro corrente. Puoi provare un ramo, tornare ai blocchi per scriverne il testo e salvare una sola volta.

## Iniziare da una storia

**Modelli** apre sette punti di partenza. Ogni scelta crea una bozza indipendente con nuovi identificatori. Il contenuto si modifica dal pannello delle proprietà.

| Modello | Cosa provare |
| --- | --- |
| Lettera sigillata | Scrivi la lettera nel primo blocco. Nel secondo prepara il messaggio che ogni giocatore potrà svelare. |
| Enigma | Cambia la domanda, la parola che soddisfa la condizione e l’indizio del ramo alternativo. |
| Votazione del gruppo | Dai un nome alle due strade. Simula voti diversi e risolvi il pareggio dal monitor. |
| Porta magica | Imposta la CD della prova di Arcano. Prova un totale sopra e uno sotto la soglia e osserva i due percorsi. |
| Visione cinematografica | Seleziona una sequenza e la sua revisione dalla Libreria. Prepara cosa succede alla fine e in caso di interruzione. Il modello richiede questa scelta prima della pubblicazione. |
| Scelte individuali | Fai prendere strade diverse ai due partecipanti. Il ricongiungimento aspetta entrambi prima del documento finale. |
| Ricompensa narrativa | Prepara il forziere con prova fisica di Investigazione. Al successo assegna un anello e 50 MO, al fallimento mostra l’indizio. I modelli già istanziati conservano le proprie conseguenze. |

Per aggiungere un solo passaggio scegli **Operazioni** o **Preset** nella libreria laterale. Un preset imposta i normali controlli della primitiva. Ad esempio, **Prova di Percezione** prepara un tiro fisico di abilità con CD 15. Il Dungeon Master può cambiare abilità, soglia e visibilità. Le scelte di un modello e di un preset rimangono modificabili nella bozza.

## Disegnare e leggere un percorso

In **Nodi** il contrassegno **Inizio** identifica il primo passaggio. Per cambiarlo, seleziona un nodo e scegli **Imposta come inizio** dai comandi della selezione. Cerca un’operazione nella libreria, trascinala sul canvas oppure premi **N** nel canvas per inserirla. Titolo, icona e uscite si leggono nel nodo. Il pannello **Proprietà** contiene lo stesso form usato in **Blocchi**.

Trascina un’uscita su un ingresso oppure attiva i due pulsanti in successione con il mouse, il touch o la tastiera. Gli ingressi che riporterebbero a un nodo precedente mostrano «Ciclo». Un’uscita già occupata richiede la conferma della sostituzione. **Collegamenti** permette di scegliere partenza, uscita e arrivo o di eliminare una connessione. Se togli un’opzione utilizzata, la bozza può conservare il collegamento da riparare. **Verifica** segnala i problemi e permette di raggiungere il nodo interessato.

Il comando **Disponi automaticamente** dispone ingresso, rami e convergenze da sinistra a destra. Per conservare una disposizione manuale basta salvare la bozza. La mappa in miniatura consente di raggiungere una zona distante. Su tablet le proprietà e la libreria si aprono sopra una parte del canvas e si possono richiudere. Su desktop entrambe le colonne sono comprimibili.

Usa la selezione multipla per spostare, allineare, distribuire o duplicare più nodi. Nella bozza aperta, la copia assegna nuovi identificatori e rimappa i soli collegamenti interni alla selezione. L’eliminazione rimuove i nodi selezionati e gli archi incidenti. La rimozione dell’intero grafo o di almeno cinque nodi richiede conferma. I nodi rimasti isolati restano disponibili per riorganizzare la bozza. I **gruppi** conservano un titolo e un commento privati. Un gruppo non esegue operazioni.

### Scorciatoie

| Focus nell’editor | Operazione |
| --- | --- |
| Ctrl/Cmd + Z, Ctrl/Cmd + Shift + Z | Annulla, ripristina. |
| Ctrl/Cmd + A, C, V, D nel canvas | Seleziona tutti, copia, incolla, duplica. |
| Canc, Esc | Elimina la selezione, esci dall’interazione. |
| N, F, C | Cerca un nodo, inquadra tutto, centra la selezione. |
| +, −, 0 | Cambia lo zoom, ripristina il 100%. |
| Tab e Invio | Raggiungi e attiva nodi, porte e comandi. |

La guida nel canvas riporta i comandi locali. Durante la scrittura i campi mantengono le proprie scorciatoie. La cronologia conserva fino a 40 modifiche della bozza aperta. Raggruppa la digitazione ravvicinata sullo stesso campo e lo spostamento continuo dei nodi. Pubblicazioni, ricevute ed effetti dell’esecuzione hanno uno storico distinto.

## Interoperabilità e revisioni

Il grafo v1 è la definizione canonica per entrambe le viste. Il cambio di modalità legge gli stessi nodi, porte, parametri, variabili e riferimenti. Blocchi rappresenta sequenze e diramazioni annidate. Più rami possono riunirsi sul blocco **Riunisci il pubblico**. Un grafo con più ingressi su un’operazione ordinaria si modifica in Nodi. Il selettore spiega il motivo e conserva i collegamenti originali. Una versione sconosciuta richiede l’aggiornamento dell’editor.

La proprietà privata `content.editorLayout` è distinta da `content.experience`. Memorizza le posizioni per identificatore, i gruppi, i commenti e il viewport. Le esperienze v0.5.5 si aprono con una disposizione calcolata. La Libreria salva contenuto e layout con lo stesso controllo della revisione attesa. Se due Dungeon Master intervengono sulla stessa bozza, chi riceve un conflitto può conservare il lavoro in una copia oppure riaprire la versione aggiornata. Ogni esecuzione reale continua a usare la sua revisione immutabile.

**Variabili** permette di controllare quali nodi usano un valore. La rinomina aggiorna i riferimenti nelle condizioni annidate e nei parametri. Al cambio di tipo verifica i passaggi segnalati prima di pubblicare. Una bozza incompleta si può salvare. I limiti di pubblicazione e le regole sulle porte provengono dal [Narrative Engine](narrative-engine.md).

## Simulazione e debug

Scegli **Simulazione**, indica il numero di partecipanti virtuali e avvia la prova. Nel monitor scegli **Osserva il grafo**. Puoi osservare tutti i partecipanti o seguirne uno, vedere i passaggi raggiunti, le uscite effettivamente percorse, le attese, le risposte e i valori delle variabili. I comandi per rispondere, inserire un tiro fisico, sospendere, intervenire e concludere restano quelli del monitor. **Nuova prova** avvia una simulazione con i nuovi parametri e uno stato indipendente.

Il grafo osservato proviene dall’istanza del simulatore o dalla revisione immutabile in esecuzione. Le tracce si ricavano dai passaggi eseguiti sul server. Per le istanze già attive prima dell’aggiornamento la vista indica quando è disponibile soltanto la parte recente. Definizioni, layout e tracce sono riservati ai Dungeon Master autorizzati. La simulazione è privata al suo autore. Le normali proiezioni per i giocatori continuano a distribuire i contenuti del percorso autorizzato.

## Implementazione del canvas

Il canvas usa componenti Svelte caricati su richiesta, nodi HTML, collegamenti SVG e Pointer Events. Posizioni e trasformazioni dei gesti restano locali fino al completamento del gesto. Il salvataggio resta esplicito. È stata valutata Svelte Flow 2.0.3, MIT, compatibile con Svelte 5 e fornita con viewport, handle e minimappa. La soluzione adottata integra direttamente le porte dinamiche, la riparazione di archi obsoleti, la selezione da tastiera e la cronologia della bozza. I bundle e i caratteri sono serviti dall’istanza. [Svelte Flow](https://svelteflow.dev/) · [Licenza del progetto](https://github.com/xyflow/xyflow)

## Misure sul canvas

Build web di produzione, Chromium 158 su Linux, desktop a 1440 × 900, PostgreSQL 18 sullo stesso host. I grafi di prova sono percorsi lineari validi. I tempi comprendono l’azione nel browser e due aggiornamenti dello schermo. L’apertura e il primo rendering sono singole osservazioni per dimensione. Le altre colonne temporali riportano le mediane di cinque azioni.

| Nodi | Apertura bozza | Primo canvas | Pan | Trascinamento | Nuovo collegamento | Layout automatico | Heap JS |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 310 ms | 165 ms | 37 ms | 107 ms | 65 ms | 35 ms | 8,5 MiB |
| 50 | 326 ms | 131 ms | 48 ms | 119 ms | 65 ms | 38 ms | 10,0 MiB |
| 100 | 304 ms | 298 ms | 48 ms | 136 ms | 82 ms | 57 ms | 12,0 MiB |
| 180 | 304 ms | 383 ms | 49 ms | 125 ms | 98 ms | 63 ms | 14,9 MiB |

A 180 nodi la modifica di una proprietà ha richiesto circa 49 ms e il ritorno alla vista Blocchi circa 148 ms in mediana. Nelle finestre misurate ci sono state zero richieste di salvataggio o validazione durante l’editing. Le misure di heap si riferiscono agli oggetti JavaScript dopo garbage collection. I tempi sul Lenovo fisico e su iPad possono differire da quelli del desktop. [Campioni per operazione e condizioni di prova](evidenze/v056/misure.json) · [Evidenze e limiti della qualifica](evidenze/v056/README.md)
