# Grimoria — ciclo v0.5.x (Session Cycle)

**Decisioni approvate dal proprietario, 2 dicembre 2026.** Baseline: v0.4.6, `ce2315331fe2896233f710e65c136ef54d73aaac`. Questo è il contratto di pianificazione; non attesta funzionalità già implementate. Codex cura implementazione e qualifica, non ridefinisce autonomamente l'esperienza concordata. Applicare Arcane Editorial e consultare i contratti di dominio esistenti. Non pubblicare dati dei manuali privati: usare fixture sintetiche nella CI pubblica e verifiche nel repository locale dei manuali.

## Organizzazione del ciclo

La v0.5 è un ciclo di release incrementali, non un rilascio monolitico. La milestone storica #5 diventa `Session Cycle · v0.5.x (pool)` (nome deliberatamente non riconosciuto come versione dal gate). Tutte le issue del ciclo conservano la label `cycle:v0.5` e un gruppo `pool:*`. Solo le attività approvate per la prossima release sono assegnate alla sua milestone numerica, iniziando da `v0.5.0`. Non creare milestone v0.5.1+ né assegnare loro lavoro prima della relativa selezione. Non chiudere issue con la sola pianificazione; le implementazioni devono chiudere le issue mediante PR integrate secondo il contratto esistente. Non eliminare issue o cronologia, né spostare retroattivamente lavoro già pubblicato. Il gate normalizza `v0.5` in `v0.5.0`: rinominare #5 prima di creare la milestone numerica, altrimenti si introduce una collisione.

## Prima release: v0.5.0 — Character First

Risultato: un giocatore apre direttamente il proprio personaggio attivo e usa una scheda privata, leggibile e adattiva, con PF realmente interattivi, permessi, rivelazioni consentite e storico delle operazioni. Il DM consulta e corregge le schede. Nessuna promessa di supporto completo a magia, combattimento, riposi o RTDungeon in questa prima release. Le sezioni non ancora operative restano consultabili con i dati disponibili o esplicitamente indisponibili. Non anticipare Director, VTT o audio. Ambito selezionato: FND-01, FND-03, FND-04 (fondamenta), CHR-01 (accesso alla scheda), CHR-02, CHR-03, RUL-01, HIS-01 (eventi effettivamente consegnati), primo contratto del registro RUL-09 e qualifica integrata. Conservare il ciclo di vita già esistente; i nuovi tiri contro morte e automatismi di morte sono nel pool, non fingere che siano completati. Nessun'altra release è pianificata in anticipo.

## Contratti trasversali

- Tutti i dadi fisici. Il giocatore sceglie le azioni e i bersagli; il DM decide esiti, eccezioni e danni applicati. Gli attacchi interattivi sono facoltativi: la piattaforma non sostituisce le interazioni verbali.
- Un personaggio attivo per giocatore/campagna; conservare riferimenti e revisioni, schede trascritte e create, migrazioni esplicite. Una sessione aperta per campagna. Fuori sessione: consultazione, creazione, avanzamento autorizzato, Compendium e preparazione disponibili; comunicazioni possibili, mutazioni di gioco player configurabili (default prudente: disattivate fuori sessione); DM può correggere anche fuori sessione; combattimento solo in sessione. Policy configurabile senza aggirare autorizzazioni.
- Server autorevole. Verifica ruolo, campagna, titolarità, pubblico e permessi in transazione; revisioni/lock coerenti, commandId idempotente, outbox e replay/snapshot filtrati. Evitare scritture trasversali dirette alle tabelle di altri moduli; riusare comandi di dominio. Non duplicare servizi esistenti. Le correzioni sono nuovi eventi, non cancellazione dello storico. Non inviare campi segreti in payload, cache, metadati, log pubblici o notifiche a destinatari esclusi. Proteggere la privacy anche a cambio personaggio, revoca, riconnessione, Co-DM e concorrenza. I giocatori possono ricordare ciò che hanno già letto.
- Design system Arcane Editorial: gerarchia pulita, sottotab principali e pannelli adattivi, nessuna duplicazione del chrome, entrambi i temi, touch e tastiera, safe area, responsive, riduzione movimento, font locali. Non creare un design system parallelo.

## Character e runtime delle regole

Scheda con sottotab Generale, Azioni, Magia, Inventario, Privilegi, Profilo; pannelli affiancati quando utile. Testata persistente dentro la scheda: nome, PF, CA, iniziativa, velocità, effetti attivi. Consultazione separata dall'azione; riferimenti versionati al Compendium. Scheda privata: proprietario e DM; altri player vedono soltanto nome, illustrazione, classe e livello quando il proprietario li divulga esplicitamente ai destinatari scelti, rispettando la proiezione d'identità già esistente. Nessuna visibilità automatica di PF, inventario, incantesimi, caratteristiche o storia. Permessi predefiniti per campagna e override per personaggio/campo/azione; PF correnti, consumi, beni già posseduti, equipaggiamento e profilo consentiti di default dove pertinente; massimi, statistiche meccaniche, progressione e concessioni riservati. Nessun flusso digitale di richiesta approvazione per modifiche bloccate; si parla al tavolo.

PF: slider come correzione diretta distinta dall'evento danno, dialogo quantità, cure e danni composti. Tipo Generico indica tipologia non comunicata e non attiva resistenze specifiche; possibilità di inserire danno originale (calcolo assistito/automatico) o danno finale già deciso al tavolo (nessuna doppia applicazione). Trattare immunità, resistenze, vulnerabilità, arrotondamenti e PF temporanei secondo le regole applicabili; mostrare risultato e consentire override DM. Conservare origine e variazioni. Morte: a 0 PF gestione contestuale dei tiri fisici contro morte, 1/20 naturali, stabilizzazione, danni a 0 PF e casi pertinenti; morte definitiva e archiviazione con conferma DM.

Rules Engine: modalità manuale, assistita e automatica configurabili; automatica di default per regole qualificate, sempre con override del DM. Effetti e condizioni devono produrre modificatori effettivi, non solo icone: CA, velocità, vantaggi/svantaggi, resistenze, azioni, limiti, durata, concentrazione, fonti e cumulo. Coprire il regolamento 2024 e le meccaniche dei manuali supportati/qualificati del tavolo, incluse interazioni fra fonti; costruire un registro di copertura versionato, distinguendo automatico, interattivo, assistito, manuale non ancora coperto e non applicabile. Una descrizione consultabile non equivale a copertura. Non dichiarare supporto inesistente; mantenere un percorso manuale esplicito, non un sostituto della copertura richiesta prima di concludere il ciclo. Delimitare il corpus con il catalogo effettivamente supportato, non promettere la copertura di ogni futuro homebrew arbitrario; ogni nuova meccanica introdotta estende il registro. Test sintetici per comportamento, casi limite e interazioni; evidenza privata per i manuali.

Magia: distinguere consultazione e lancio, niente Preferiti. Slot normali, Pact Magic, upcast, rituali, trucchetti, usi gratuiti, cariche, privilegi, incantesimi conosciuti/preparati e relative regole. Componenti V/S/M, mani/focus/borsa delle componenti secondo eccezioni reali (costo specificato e consumo non sostituiti arbitrariamente), metamagia e punti, concentrazione, reazioni. Il giocatore sceglie bersagli conosciuti o li descrive; DM riceve un riepilogo non invasivo di lancio, CD, risultati, danno e altre informazioni utili. Il DM applica i danni e tira i TS pertinenti. Consumo una volta alla conferma; annullamento precedente non consuma; futuro VTT riusa il comando. Attacchi fisici interattivi facoltativi, senza obbligo di registrare ogni azione.

Concentrazione: avviso prima di sostituirla, interruzione volontaria, TS suggerito/automaticamente richiesto a seguito di danni secondo regole applicabili; tiro fisico, esito e correzione DM; rimuovere effetti collegati coerentemente. Effetti applicabili a sé dal player se autorizzato, effetti sugli altri secondo permessi e autorità DM.

Riposo: una sola dichiarazione DM per i personaggi scelti, senza comando finale. Recuperi deterministici automatici; opportunità facoltative antecedenti al recupero dipendente vanno presentate prima di applicarlo, poi scelta o salto del player completa la parte dipendente. Dadi vita, conversioni Forma Selvatica/slot secondo privilegi e limiti, Portento, preparazione incantesimi e altre scelte suggerite restano interattive. Idempotenza, rientro e nessuna doppia concessione. Il modello non forza una sequenza sbagliata per classi diverse.

## Inventario, equipaggiamento ed economia

Lista dei beni, equipaggiamento separato; armi, armature, scudi, focus, oggetti indossati e sintonizzazione. Equipaggiare ricalcola CA/attacchi e altri modificatori pertinenti; uso di consumabili, quantità e cariche secondo le regole, effetti e dadi fisici quando richiesti. Definizione versionata distinta dall'istanza. DM assegna beni e valuta, anche a più destinatari; può correggere e salvare definizioni custom. Proprietà segrete e identificazione selettiva senza divulgare metadati. Monete nelle cinque denominazioni, conversione automatica esatta senza perdita/creazione di valore, entrate/uscite e motivazione; trasferimento tra giocatori atomico e idempotente, motivo precompilato modificabile. Storico coerente per entrambe le parti, nessuna spesa oltre disponibilità salvo override DM esplicito. Oggetti: offerte con accettazione, annullabili prima di accettazione, quantità parziali, verifica proprietà al commit. Registro contestuale di drop/raccolta anche senza mappa; DM governa disponibilità e pubblico, oggetti posati dal DM nascosti di default. Raccolta consentita se il deposito è accessibile/autorizzato; niente race o duplicazione. Futuro VTT aggiunge posizione, non un secondo inventario.

## Combattimento

Workspace DM a tab superiori e pannelli: libreria incontri privati persistenti e duplicabili, istanze separate dalle bozze, creature del Compendium e custom, PF/condizioni distinti anche per iniziativa di gruppo. Preparazione prima della partita, avvio senza mappa, stat block, PF nemici, condizioni, registro eventi, rinforzi, modifica ordine, salto/correzione e ritorno al turno precedente senza duplicare effetti. Il DM decide esclusivamente quando avanzare; nessun pulsante player per suggerire fine turno. Il player inserisce il totale di iniziativa fisico inclusivo del bonus. Famigli con turno condiviso o indipendente. Barra player compatta ed espandibile sopra navigazione inferiore, nessuna quinta tab. Public / Discover (prima azione del nemico) / Hidden; niente leak di ordine, posizioni, iniziative o anticipazioni dei nemici nascosti. Stato qualitativo e morte delle creature solo se pubblicati dal DM; soglie Ferito ≤2/3 e Morente ≤1/3 per creature visibili, PF numerici nemici privati. Tracciamento contestuale di azione, bonus, reazione e movimento, capacità aggiuntive e restrizioni secondo classe/effetti; reset secondo regole (reazione al momento pertinente), correzioni DM; non bloccare eccezioni autorizzate. Effetti in round al ritorno del turno dell'attivatore, salvo criteri specifici di regola; fine combattimento converte round residui in secondi narrativi (circa 6 s/round), senza doppio conteggio.

## RTDungeon e Live (intero ciclo v0.5.x)

RTDungeon è un motore narrativo con tre ambienti: **Diretta**, **Inventario narrativo**, **Chat privata**. La tab principale Live è la proiezione della stessa Diretta, non un secondo servizio; la tab RTDungeon offre accesso a tutte e tre. La Diretta è un Program principale per destinatario (il nuovo contenuto sostituisce il precedente per quel pubblico) e richieste pendenti indipendenti, recuperabili senza perdere stato. DM può selezionare un player, più player individualmente o tutti; non esiste chat fra player. Le risposte sono private di default, anche votazioni di gruppo; il DM può pubblicare singoli voti, aggregati o niente. Identità e destinatari filtrati dal server. Rivelazioni personali e destinatari per personaggio o account vanno distinti: un nuovo personaggio non eredita automaticamente segreti del precedente.

Chat privata: un player e tutti i DM autorizzati, autori DM con nome reale, testo, allegati, citazioni/tag di messaggi e riferimenti autorizzati a Compendium/inventario narrativo; niente blocchi programmabili, codici animati, votazioni, richieste strutturate o forced dialog nella chat (scorciatoie possono aprire il compositore Live). Nessuna chat player↔player. Storico persistente e accessibile secondo policy anche fuori sessione, ricerca, pin, filtri per sessione; edit/revoca sotto autorizzazione, storico DM protetto.

Diretta: bozze e contenuti riutilizzabili, revisioni immutabili pubblicate, anteprime private, invio a singolo/multiplo/globale; due DM con revisioni e conflitti espliciti. Inventario narrativo conserva ciò che il destinatario ha ricevuto/visto e può consultare, salvo nascondimento/revoca DM; stati di reveal/risposta per destinatario, ricerca e riferimenti. Nessun accesso a contenuti esclusi, bloccati o futuri rami prima dell'autorizzazione. Ricevute sent/delivered/read/revealed/answered dove pertinenti, senza confondere consegna con lettura.

Notifiche: silenziosa, normale, importante persistente, interattiva, Forced Dialog centrale, Forced Live. DM controlla se può chiudere/rimandare; una sola superficie forzata attiva per destinatario, coda e priorità deterministiche, non perdere risposte né bozze. Niente testo segreto nelle anteprime di notifica. Le presentazioni bloccanti hanno precedenza e accodano notifiche; quando terminano ritorno alla pagina precedente alla prima presentazione anche dopo sostituzioni. Reconnect recupera Program corrente e richieste autorizzate, non rigioca gli effetti già completati. Il blocco riguarda la UI, non i controlli OS.

### Media e sincronizzazione — trasferiti dalla v0.6 al ciclo v0.5.x

Testo, immagini, documenti, video e animazioni (anche sequenze) sono contenuti Live. Preparazione ordinata, durata, destinatari, anteprima e pubblicazione esplicita. Per ogni riproduzione sincronizzata usare una timeline autorevole e istante d'avvio del server, clock offset misurato e correzione dello scarto entro soglia misurata/documentata; precaricamento HTTP di asset autorizzati, stato ready per destinatario, avvio non subordinato a dispositivi lenti/offline. Un client che si collega o rientra si allinea alla posizione corrente e non riparte dal primo frame; gestione sostituzione/stop, sospensione, autoplay bloccato, errore asset e recupero; DM vede gli esiti reali per destinatario. Applicare a video, animazioni a timeline e sequenze, non sincronizzare inutilmente interazioni individuali. Movimento ridotto accessibile senza compromettere lo stato narrativo. Adeguare il limite attuale degli allegati (5 MiB) con gestione streaming, range, autorizzazioni e quote/limiti espliciti, senza caricare media lunghi integralmente in RAM o WebSocket; non anticipare il motore audio adattivo. Director v0.6 coordinerà i servizi Live già disponibili, non li reimplementerà; Draft/Preview/Program e Cue multi-modulo restano della v0.6.

### Runtime narrativo e due editor

Un unico formato dichiarativo versionato, registro blocchi/nodi e runtime autorevole, senza codice arbitrario fornito dal DM. Block Editor guidato e Node Editor avanzato entrambi nel ciclo; compilazione dei blocchi nello stesso modello, apertura in editor avanzato, conversione inversa solo se rappresentabile senza perdita (altrimenti preservare grafo e segnalare limite). Bozze, anteprime, validazione grafi/porte e riferimenti, versioni, stato d'esecuzione per pubblico/istanza, cancellazione e ripresa, condizioni, variabili tipizzate, sequenze, diramazioni, attese, timer, conseguenze. Limiti di esecuzione e loop, niente effetti duplicati, idempotenza e autorizzazione al momento di ciascuna azione; azioni di gioco delegano ai comandi Character/Inventory/Rules Engine con audit. Nessun bypass di permessi.

Libreria estesa e non ridondante, da iterare con scenari reali: impaginazione, media, testo e documenti Markdown, segreti/codici, reveal player/DM/immediato, animazioni selezionabili (card/overlay/fullscreen), input testuale/numerico/conferma, scelte singole/multiple, votazioni, richieste di dadi fisici (modificatori, vantaggio/svantaggio, CD segreta/pubblica, esito suggerito al DM), riferimenti Compendium, logica/variabili, condizioni, attese per evento/durata/condizione, sequenze, ramificazioni, intervento DM, pause, scadenze, pubblicazione/conclusione, azioni di gioco autorizzate per oggetti/valuta/effetti/risorse/identità. Preferire primitive parametrizzabili a decine di blocchi duplicati. Validare scenari diversi e documentare esempi, non fissare un numero artificiale di blocchi. Interazioni individuali, sincronizzate, DM controlled e temporizzate; voto privato default e risposte rivedibili se configurato. Distinguere timer reali (votazione/media) da tempo narrativo. Segreti non inviati prima dello sblocco autorizzato.

## Game Clock

Servizio persistente condiviso per tempo narrativo di campagna, controllato dal DM: pausa, ripresa, avanzamento e correzione; chiusura sessione ferma il clock. Proiezione precisa, generica (fase del giorno/posizione illustrativa del sole) o nascosta; non inviare timestamp esatto quando segreto, evitare inferenza da aggiornamenti troppo granulari. Round/turni e durata temporale si integrano senza doppio conteggio. Riposi e avanzamenti manuali coordinati, con override DM; non imporre il tempo reale della stanza al mondo di gioco. Timer tecnici Live restano indipendenti. Future integrazioni VTT, audio, Director. Definire casi di correzione del tempo senza resuscitare automaticamente effetti già scaduti e senza perdere lo storico.

## Storico della campagna

Registro di eventi di gioco persistente distinto dall'audit tecnico-amministrativo, da introdurre con le prime mutazioni. Evento con tipo/schema, autore, campagna, sessione opzionale, personaggi/entità, tempo reale e narrativo quando disponibile, variazioni prima/dopo pertinenti, correlazione comando e visibilità. Registrare nella stessa transazione delle mutazioni; deduplicare retry. Non esporre campi segreti, riferimenti non autorizzati o dettagli degli altri giocatori. DM ha cronologia completa autorizzata; player consulta solo i propri eventi e quelli espressamente divulgati. Ricerca e filtri per sessione, personaggio, combattimento, categoria e periodo. Correzioni aggiungono eventi. Economie, drop, raccolte, danni, cure, incantesimi, risorse, riposi, combattimenti, rivelazioni e interazioni RTDungeon man mano che consegnati. Non inventare eventi mancanti delle versioni precedenti.

## Criteri di completamento del ciclo

Tutte le meccaniche approvate e la copertura del corpus qualificato sono implementate e verificate, non soltanto descritte. Dadi e decisioni narrative restano umani. Qualifica integrata con più player e due DM, rientri, revoche, concorrenza, privacy, sessioni senza mappa, migrazioni, Web/PWA/Studio, temi, tablet, LAN e prestazioni. Ogni release mantiene una sezione funzionante end-to-end, senza chiudere anticipatamente gruppi futuri. La v0.6 inizia solo dopo maturità del ciclo. Nessuna assegnazione anticipata alle patch successive.


## Indice operativo delle issue

[Pool generale](https://github.com/ImJstNickDev/Grimoria/milestone/5) · [Prima milestone v0.5.0](https://github.com/ImJstNickDev/Grimoria/milestone/18) · [Tutte le issue del ciclo](https://github.com/ImJstNickDev/Grimoria/issues?q=is%3Aissue+label%3A%22cycle%3Av0.5%22)

La tabella registra la selezione iniziale; dopo la v0.5.0 fa fede la milestone effettiva di ogni issue, non la colonna storica.

| Gruppo | Issue | Selezione iniziale |
| --- | --- | --- |
| FND | [#340](https://github.com/ImJstNickDev/Grimoria/issues/340) · Realtime · Aggiornare la dipendenza ws del client Socket.IO | v0.5.0 |
| FND | [#348](https://github.com/ImJstNickDev/Grimoria/issues/348) · Mantiene il titolo precedente | Pool |
| FND | [#319](https://github.com/ImJstNickDev/Grimoria/issues/319) · Mantiene il titolo precedente | Pool |
| FND | [#360](https://github.com/ImJstNickDev/Grimoria/issues/360) · Mantiene il titolo precedente | Pool |
| FND | [#361](https://github.com/ImJstNickDev/Grimoria/issues/361) · Mantiene il titolo precedente | Pool |
| FND | [#378](https://github.com/ImJstNickDev/Grimoria/issues/378) · Sessione · Comandi di gioco e sincronizzazione autorevoli | v0.5.0 |
| FND | [#379](https://github.com/ImJstNickDev/Grimoria/issues/379) · Sessione · Policy per operazioni durante e fuori partita | v0.5.0 |
| FND | [#402](https://github.com/ImJstNickDev/Grimoria/issues/402) · v0.5.0 · Qualifica integrata Character First | v0.5.0 |
| FND | [#403](https://github.com/ImJstNickDev/Grimoria/issues/403) · Pianificazione · Contratto approvato e pool del ciclo v0.5.x | v0.5.0 |
| CHR | [#95](https://github.com/ImJstNickDev/Grimoria/issues/95) · Character · Scheda di gioco adattiva e consultazione del Compendium | v0.5.0 |
| CHR | [#96](https://github.com/ImJstNickDev/Grimoria/issues/96) · Character · Permessi iniziali della scheda e delle azioni | v0.5.0 |
| CHR | [#97](https://github.com/ImJstNickDev/Grimoria/issues/97) · Character · Permessi granulari, privacy e divulgazione volontaria | v0.5.0 |
| CHR | [#119](https://github.com/ImJstNickDev/Grimoria/issues/119) · Identità · Rivelare volontariamente il nome del proprio personaggio | v0.5.0 |
| CHR | [#276](https://github.com/ImJstNickDev/Grimoria/issues/276) · Player · Collegare Scheda, Mappa, RTDungeon e Live alla sessione | Pool |
| CHR | [#382](https://github.com/ImJstNickDev/Grimoria/issues/382) · Character · Ciclo di vita, morte definitiva e archiviazione | Pool |
| RUL | [#98](https://github.com/ImJstNickDev/Grimoria/issues/98) · Rules · PF, danni tipizzati e generici, cure e PF temporanei | v0.5.0 |
| RUL | [#99](https://github.com/ImJstNickDev/Grimoria/issues/99) · Magia · Comunicare al DM lancio, bersagli scelti e risultati | Pool |
| RUL | [#100](https://github.com/ImJstNickDev/Grimoria/issues/100) · Magia · Lancio confermato, slot, upcast e modalità alternative | Pool |
| RUL | [#101](https://github.com/ImJstNickDev/Grimoria/issues/101) · Rules · Motore risorse, consumi, recuperi e conversioni | Pool |
| RUL | [#102](https://github.com/ImJstNickDev/Grimoria/issues/102) · Rules · Riposi dichiarati dal DM, recuperi e scelte contestuali | Pool |
| RUL | [#103](https://github.com/ImJstNickDev/Grimoria/issues/103) · Rules · Effetti e condizioni con modificatori effettivi | Pool |
| RUL | [#104](https://github.com/ImJstNickDev/Grimoria/issues/104) · Rules · Scadenze degli effetti legate ai turni | Pool |
| RUL | [#381](https://github.com/ImJstNickDev/Grimoria/issues/381) · Rules · Fondare il registro verificabile di copertura | v0.5.0 |
| RUL | [#383](https://github.com/ImJstNickDev/Grimoria/issues/383) · Rules · Tiri salvezza contro morte e stabilizzazione | Pool |
| RUL | [#384](https://github.com/ImJstNickDev/Grimoria/issues/384) · Magia · Componenti, focus, modalità di lancio e metamagia | Pool |
| RUL | [#385](https://github.com/ImJstNickDev/Grimoria/issues/385) · Rules · Concentrazione e richieste automatiche di tiro | Pool |
| RUL | [#386](https://github.com/ImJstNickDev/Grimoria/issues/386) · Rules · Azioni, attacchi e action economy dinamica | Pool |
| RUL | [#387](https://github.com/ImJstNickDev/Grimoria/issues/387) · Rules · Completare e qualificare la copertura del corpus v0.5 | Pool |
| INV | [#106](https://github.com/ImJstNickDev/Grimoria/issues/106) · Inventario · Assegnazioni DM di oggetti e valuta | Pool |
| INV | [#107](https://github.com/ImJstNickDev/Grimoria/issues/107) · Economia · Entrate, uscite, conversioni e trasferimenti atomici | Pool |
| INV | [#108](https://github.com/ImJstNickDev/Grimoria/issues/108) · Inventario · Offerte di trasferimento con accettazione | Pool |
| INV | [#109](https://github.com/ImJstNickDev/Grimoria/issues/109) · Inventario · Depositi contestuali, drop e raccolta senza VTT | Pool |
| INV | [#110](https://github.com/ImJstNickDev/Grimoria/issues/110) · Inventario · Segreti, identificazione e rivelazioni di proprietà | Pool |
| INV | [#388](https://github.com/ImJstNickDev/Grimoria/issues/388) · Inventario · Lista beni e equipaggiamento attivo | Pool |
| INV | [#389](https://github.com/ImJstNickDev/Grimoria/issues/389) · Inventario · Uso, consumabili, cariche e sintonizzazione | Pool |
| CMB | [#197](https://github.com/ImJstNickDev/Grimoria/issues/197) · Combat · Libreria incontri e combattimento senza VTT | Pool |
| CMB | [#111](https://github.com/ImJstNickDev/Grimoria/issues/111) · Combat · Richiesta di iniziativa e risultati fisici | Pool |
| CMB | [#112](https://github.com/ImJstNickDev/Grimoria/issues/112) · Combat · Turni, round, correzioni e avanzamento DM | Pool |
| CMB | [#113](https://github.com/ImJstNickDev/Grimoria/issues/113) · Mantiene il titolo precedente | Pool |
| CMB | [#114](https://github.com/ImJstNickDev/Grimoria/issues/114) · Mantiene il titolo precedente | Pool |
| CMB | [#115](https://github.com/ImJstNickDev/Grimoria/issues/115) · Combat · Public, Discover, Hidden e stato qualitativo dei nemici | Pool |
| CMB | [#390](https://github.com/ImJstNickDev/Grimoria/issues/390) · Combat · Workspace DM e barra contestuale player | Pool |
| RTD | [#116](https://github.com/ImJstNickDev/Grimoria/issues/116) · RTDungeon · Chat privata con i Dungeon Master | Pool |
| RTD | [#117](https://github.com/ImJstNickDev/Grimoria/issues/117) · RTDungeon · Diretta a destinatari scelti e Live Program | Pool |
| RTD | [#118](https://github.com/ImJstNickDev/Grimoria/issues/118) · RTDungeon · Segreti e reveal configurabili | Pool |
| RTD | [#120](https://github.com/ImJstNickDev/Grimoria/issues/120) · RTDungeon · Allegati, documenti e riferimenti autorizzati | Pool |
| RTD | [#121](https://github.com/ImJstNickDev/Grimoria/issues/121) · RTDungeon · Richieste tipizzate di tiri fisici | Pool |
| RTD | [#122](https://github.com/ImJstNickDev/Grimoria/issues/122) · RTDungeon · Notifiche, Forced Dialog e Forced Live | Pool |
| RTD | [#123](https://github.com/ImJstNickDev/Grimoria/issues/123) · RTDungeon · Ricevute e richieste pendenti per destinatario | Pool |
| RTD | [#124](https://github.com/ImJstNickDev/Grimoria/issues/124) · RTDungeon · Scelte, votazioni e interazioni di gruppo | Pool |
| RTD | [#133](https://github.com/ImJstNickDev/Grimoria/issues/133) · Live · Preparare sequenze multimediali e anteprima privata | Pool |
| RTD | [#134](https://github.com/ImJstNickDev/Grimoria/issues/134) · Live · Presentazioni forzate, priorità e ritorno alla vista precedente | Pool |
| RTD | [#135](https://github.com/ImJstNickDev/Grimoria/issues/135) · Live · Sincronizzazione realtime di video, animazioni e sequenze | Pool |
| RTD | [#136](https://github.com/ImJstNickDev/Grimoria/issues/136) · Live · Autoplay, client non pronti e stato effettivo di riproduzione | Pool |
| RTD | [#391](https://github.com/ImJstNickDev/Grimoria/issues/391) · RTDungeon · Libreria narrativa, bozze e inventario del giocatore | Pool |
| RTD | [#392](https://github.com/ImJstNickDev/Grimoria/issues/392) · Live · Asset narrativi e multimediali autorizzati | Pool |
| RTD | [#393](https://github.com/ImJstNickDev/Grimoria/issues/393) · RTDungeon · Runtime dichiarativo delle interazioni narrative | Pool |
| RTD | [#394](https://github.com/ImJstNickDev/Grimoria/issues/394) · RTDungeon · Registro esteso e non ridondante di blocchi e nodi | Pool |
| RTD | [#395](https://github.com/ImJstNickDev/Grimoria/issues/395) · RTDungeon · Block Editor guidato | Pool |
| RTD | [#396](https://github.com/ImJstNickDev/Grimoria/issues/396) · RTDungeon · Node Editor avanzato | Pool |
| RTD | [#397](https://github.com/ImJstNickDev/Grimoria/issues/397) · RTDungeon · Azioni di gioco dichiarative e conseguenze autorizzate | Pool |
| CLK | [#105](https://github.com/ImJstNickDev/Grimoria/issues/105) · Game Clock · Convertire durate residue alla fine del combattimento | Pool |
| CLK | [#398](https://github.com/ImJstNickDev/Grimoria/issues/398) · Game Clock · Tempo narrativo persistente della campagna | Pool |
| CLK | [#399](https://github.com/ImJstNickDev/Grimoria/issues/399) · Game Clock · Proiezione precisa, generica o nascosta | Pool |
| CLK | [#400](https://github.com/ImJstNickDev/Grimoria/issues/400) · Game Clock · Integrare effetti, turni e riposi | Pool |
| HIS | [#380](https://github.com/ImJstNickDev/Grimoria/issues/380) · Storico · Registro durevole degli eventi di gioco | v0.5.0 |
| HIS | [#401](https://github.com/ImJstNickDev/Grimoria/issues/401) · Storico · Timeline campagna e cronologia del personaggio | Pool |
