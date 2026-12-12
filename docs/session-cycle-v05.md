# Grimoria — ciclo v0.5.x (Session Cycle)

**Decisioni del ciclo approvate dal proprietario il 2 dicembre 2026, con direzione Character Runtime approvata al checkpoint A10 il 4 dicembre 2026.** Baseline: v0.4.6, `ce2315331fe2896233f710e65c136ef54d73aaac`. Questo è il contratto di pianificazione; non attesta funzionalità già implementate. Codex cura implementazione e qualifica, non ridefinisce autonomamente l'esperienza concordata. Applicare Arcane Editorial e consultare i contratti di dominio esistenti. Non pubblicare dati dei manuali privati: usare fixture sintetiche nella CI pubblica e verifiche nel repository locale dei manuali.

## Organizzazione del ciclo

La v0.5 è un ciclo di release incrementali, non un rilascio monolitico. La milestone storica #5 diventa `Session Cycle · v0.5.x (pool)` (nome deliberatamente non riconosciuto come versione dal gate). Tutte le issue del ciclo conservano la label `cycle:v0.5` e un gruppo `pool:*`. Solo le attività approvate per la prossima release sono assegnate alla sua milestone numerica, iniziando da `v0.5.0`. Creare le milestone successive e assegnare loro lavoro dopo la relativa selezione. Non chiudere issue con la sola pianificazione; le implementazioni devono chiudere le issue mediante PR integrate secondo il contratto esistente. Non eliminare issue o cronologia, né spostare retroattivamente lavoro già pubblicato. Il gate normalizza `v0.5` in `v0.5.0`: rinominare #5 prima di creare la milestone numerica, altrimenti si introduce una collisione.

## Prima release: v0.5.0 — Character First

Risultato: un giocatore apre direttamente il proprio personaggio attivo e usa una scheda privata, leggibile e adattiva, con PF realmente interattivi, permessi, rivelazioni consentite e storico delle operazioni. Il Dungeon Master consulta e corregge le schede. Nessuna promessa di supporto completo a magia, combattimento, riposi o RTDungeon in questa prima release. Le sezioni non ancora operative restano consultabili con i dati disponibili o esplicitamente indisponibili. Non anticipare Director, VTT o audio. Ambito selezionato: FND-01, FND-03, FND-04 (fondamenta), CHR-01 (accesso alla scheda), CHR-02, CHR-03, RUL-01, HIS-01 (eventi effettivamente consegnati), primo contratto del registro RUL-09 e qualifica integrata. La v0.5.0 conserva il ciclo di vita preesistente. I nuovi tiri contro morte e la morte definitiva rientrano nella selezione successiva.

## Seconda release: v0.5.1 — Character Runtime

La [milestone v0.5.1](https://github.com/ImJstNickDev/Grimoria/milestone/19) seleziona dieci issue. L’obiettivo è una scheda da usare al tavolo, con **Generale**, **Risorse**, **Magia**, **Inventario** e **Profilo**, e con i comandi e le regole della selezione. Le altre superfici e le transizioni simulate nel prototipo servono a verificare il design. Leggere la [specifica RPG Companion](game-ui-design.md) per anatomia, controlli, accessibilità e checklist di consultazione.

| Issue | Lavoro selezionato |
| --- | --- |
| [#407](https://github.com/ImJstNickDev/Grimoria/issues/407) | Statistiche derivate, iniziativa, abilità, TS e Percezione passiva. |
| [#408](https://github.com/ImJstNickDev/Grimoria/issues/408) | Modificatori e difese effettive qualificate, fonti ed eccezioni. |
| [#101](https://github.com/ImJstNickDev/Grimoria/issues/101) | Risorse tipizzate, consumi, recuperi e conversioni. |
| [#409](https://github.com/ImJstNickDev/Grimoria/issues/409) | Ispirazione eroica 2024, concessione, eccedenza e spesa. |
| [#383](https://github.com/ImJstNickDev/Grimoria/issues/383) | Tiri salvezza contro morte e stabilizzazione. |
| [#382](https://github.com/ImJstNickDev/Grimoria/issues/382) | Ciclo di vita, morte definitiva, archiviazione e nuovo personaggio. |
| [#410](https://github.com/ImJstNickDev/Grimoria/issues/410) | Specifica e prototipo RPG Companion. |
| [#411](https://github.com/ImJstNickDev/Grimoria/issues/411) | Composizione adattiva di Generale e integrazione delle interazioni. |
| [#412](https://github.com/ImJstNickDev/Grimoria/issues/412) | [Misura della latenza](realtime-character-runtime.md) dal comando al render sui due client. |
| [#413](https://github.com/ImJstNickDev/Grimoria/issues/413) | Qualifica integrata, migrazione da v0.5.0 e evidenza A10 approvata e accettazione della build al checkpoint B. |

Le altre issue non selezionate restano nella [pool del ciclo](https://github.com/ImJstNickDev/Grimoria/milestone/5). Fra quelle rimaste dopo v0.5.2, il sistema generale di effetti e condizioni #103, il lancio degli incantesimi, le operazioni complete di inventario, il combattimento, RTDungeon, Live, Game Clock e la qualifica dell’intero corpus #387.

Nico ha approvato il [checkpoint A10 e la build integrata del checkpoint B](game-ui-design.md#checkpoint-ed-evidenze) e ha autorizzato la pubblicazione della v0.5.1. La [qualifica #413](https://github.com/ImJstNickDev/Grimoria/issues/413) raccoglie i risultati.

## Terza release: v0.5.2 — Rest & Recovery

La [milestone v0.5.2](https://github.com/ImJstNickDev/Grimoria/milestone/20) comprende cinque issue. Il Dungeon Master dichiara una volta il riposo breve o lungo per tutti i personaggi attivi o un sottoinsieme. I recuperi indipendenti sono immediati. Ciascun giocatore può riprendere le proprie scelte, riferire i tiri fisici o saltare un’opportunità. I recuperi dipendenti seguono la decisione del singolo personaggio. Le scorciatoie in Profilo rimandano alle informazioni personali. [Riposi #102](https://github.com/ImJstNickDev/Grimoria/issues/102)

Il Dungeon Master applica, corregge e termina gli effetti nel pannello della scheda. I contributi qualificati vengono ricalcolati. Le regole di concentrazione e il conteggio dei turni restano nei rispettivi domini. La scadenza degli effetti è indipendente dal Game Clock. [Effetti operativi #415](https://github.com/ImJstNickDev/Grimoria/issues/415) · [Sistema generale #103](https://github.com/ImJstNickDev/Grimoria/issues/103)

Il proprietario gestisce il ritratto e il punto focale in Profilo. Le Rivelazioni regolano chi può vedere l’illustrazione. Dalla scheda la freccia della campagna torna ai personaggi, dall’elenco torna alle campagne. La pubblicazione segue la qualifica integrata e il gate ordinario. [Illustrazione #416](https://github.com/ImJstNickDev/Grimoria/issues/416) · [Navigazione #417](https://github.com/ImJstNickDev/Grimoria/issues/417) · [Qualifica #418](https://github.com/ImJstNickDev/Grimoria/issues/418)

## Quarta release · v0.5.3 Narrative Foundation

La Diretta, la Libreria privata del Dungeon Master, l’Inventario narrativo e la Chat arrivano nella shell della campagna. Live condivide il Program della Diretta. Le richieste di tiri fisici conservano destinatari, modificatore e risposta quando il Program cambia. La milestone comprende #117, #391, #120, #123, #122, #121, #116 e la qualifica #426. La #276 resta nella pool per il completamento della shell. [Contratto RTDungeon](rtdungeon.md) · [Milestone v0.5.3](https://github.com/ImJstNickDev/Grimoria/milestone/21)

## Quinta release · v0.5.4 Synchronized Live

Il Dungeon Master prepara una sequenza lineare nella Libreria e pubblica una revisione immutabile a destinatari scelti. La timeline per istanza usa tempo reale. Il perimetro comprende #392, #133, #135, #136, #134 e la qualifica #428. La #134 estende il Forced Live di #122. Il completamento della shell #276 resta nella pool. [Contratto multimediale](synchronized-live.md) · [Milestone v0.5.4](https://github.com/ImJstNickDev/Grimoria/milestone/22)

## Selezione v0.5.10 · Magic & Conditions

La milestone 28 seleziona #99, #100, #103, #384, #385, #420 e #454 dalla Development Pool. La dashboard offline (#458) e la qualifica integrata (#459) completano la selezione. La pubblicazione richiede la qualifica dell’infrastruttura e dei comportamenti abilitati. La release consegna il censimento incrementale, i pack versionati, l’aggregato verificato e le evidenze per obbligo. Il completamento del censimento di Magia e Condizioni prosegue nella #457, nella Development Pool. La #387 mantiene i criteri di conclusione del ciclo, compresa la parità regolamentare qualificata del corpus concordato. [Contratto funzionale](magic-conditions.md) · [Milestone](https://github.com/ImJstNickDev/Grimoria/milestone/28)

## Selezione v0.5.11 · Rules Parity

Il perimetro dei quattordici pack comprende le dipendenze operative esterne e le loro transitive necessarie. Le alternative previste dalle fonti richiedono la scelta del Dungeon Master per il singolo ramo. Il contratto di copertura registra i criteri di inclusione, provenienza e qualifica. [Dipendenze operative](rules-coverage.md#citazioni-esterne-al-lock)

La v0.5.11 assume il criterio di chiusura della #387 come requisito di pubblicazione. Il corpus iniziale comprende i quattordici archivi del lock Z8. La fotografia v0.5.10 censisce 15.742 obblighi, di cui 15.741 applicabili e sei qualificati L4. Restano 9.388 voci della coda da esaminare. Le decisioni del riesame precedente conservano il loro perimetro documentato. Il denominatore complessivo rimane indeterminato. [Aggregato v0.5.10](../contracts/rules/coverage-v0510.aggregate.json)

La #457 comprende il censimento. Le famiglie iniziali riguardano Builder e varianti (#361, #468), risorse e riposi (#421–#425), creature e combattimento (#453, #455, #461, #466), oggetti (#456, #462, #465, #467), soppressioni e trasformazioni (#463, #464). La qualifica integrata verifica le interazioni, i percorsi con dado fisico, le migrazioni dalla v0.5.10 e le prove indipendenti per revisione e digest. Le fotografie, le attestazioni puntuali e i pack rimangono nel repository privato. [Milestone v0.5.11](https://github.com/ImJstNickDev/Grimoria/milestone/29) · [Qualifica integrata #469](https://github.com/ImJstNickDev/Grimoria/issues/469)

La #471 copre le tabelle con risultati fisici, soglie aperte, intestazioni composte e lacune negli intervalli. Il risultato consultato conserva la revisione del manuale e le condizioni applicabili del tavolo. [Qualifica delle tabelle](https://github.com/ImJstNickDev/Grimoria/issues/471)

Per i livelli di classe della stampa 2014, Il Dungeon Master può abilitare i talenti facoltativi nei permessi di campagna. Il Content Pack indica il gruppo di aumento delle caratteristiche interessato. Il giocatore seleziona un solo beneficio tra l’aumento e un talento 2014, 2024 o Homebrew autorizzato e compatibile. Le ristampe equivalenti condividono l’identità per il controllo della ripetibilità. Per le nuove scelte il Builder preferisce la versione 2024. Il Dungeon Master può autorizzare una revisione che aggiunge un’alternativa a un gruppo ASI, registrando una motivazione. Le deroghe seguono i livelli di classe salvati nella bozza guidata e le scelte che il passaggio di livello apre, comprese quelle dichiarate dalla sottoclasse. Il Builder verifica prerequisiti e ripetibilità quando il giocatore sceglie. Una revoca prima della conferma richiede una nuova anteprima. Le decisioni rimangono consultabili nello storico della deroga. La migrazione 0092 lascia l’opzione disattivata nelle campagne esistenti. Cambiarla modifica le scelte disponibili alle nuove acquisizioni. Le scelte già confermate conservano fonte e revisione. [Contratto del Builder](../contracts/compendium/README.md)

## Contratti trasversali

- Tutti i dadi sono fisici. Il giocatore sceglie azioni e bersagli e risolve gli attacchi al tavolo. Il Dungeon Master decide esiti, eccezioni e danni applicati. La scheda rende consultabili armi e maestrie. La futura [economia del turno](#combattimento) può tracciare azione, azione bonus e reazione.
- Un personaggio attivo per giocatore/campagna; conservare riferimenti e revisioni, schede trascritte e create, migrazioni esplicite. Una sessione aperta per campagna. Fuori sessione: consultazione, creazione, avanzamento autorizzato, Compendium e preparazione disponibili; comunicazioni possibili, mutazioni di gioco player configurabili (default prudente: disattivate fuori sessione). Il Dungeon Master può correggere anche fuori sessione. Il combattimento richiede una sessione aperta. Policy configurabile senza aggirare autorizzazioni.
- Server autorevole. Verifica ruolo, campagna, titolarità, pubblico e permessi in transazione; revisioni/lock coerenti, commandId idempotente, outbox e replay/snapshot filtrati. Evitare scritture trasversali dirette alle tabelle di altri moduli; riusare comandi di dominio. Non duplicare servizi esistenti. Le correzioni sono nuovi eventi, non cancellazione dello storico. Non inviare campi segreti in payload, cache, metadati, log pubblici o notifiche a destinatari esclusi. Proteggere la privacy al cambio di personaggio, alla revoca, alla riconnessione e durante operazioni concorrenti, anche con più Dungeon Master. I giocatori possono ricordare ciò che hanno già letto.
- Design system Arcane Editorial: gerarchia pulita, sottotab principali e pannelli adattivi, nessuna duplicazione del chrome, entrambi i temi, touch e tastiera, safe area, responsive, riduzione movimento, font locali. Non creare un design system parallelo.

## Character e runtime delle regole

La [specifica RPG Companion](game-ui-design.md) definisce l’interfaccia della scheda di gioco. Talenti, tratti, privilegi e incantesimi conservano riferimenti versionati al Compendium. La scheda completa è privata e accessibile al proprietario e al Dungeon Master. Il Dungeon Master può correggerla secondo i permessi. Solo il proprietario può divulgare ad altri giocatori nome, illustrazione, classe e livello, scegliendo i destinatari per i singoli campi. La scheda riusa la proiezione d’identità esistente. PF, inventario, incantesimi, caratteristiche e storia restano privati. Permessi predefiniti per campagna e override per personaggio/campo/azione; PF correnti, consumi, beni già posseduti, equipaggiamento e profilo consentiti di default dove pertinente; massimi, statistiche meccaniche, progressione e concessioni riservati. Nessun flusso digitale di richiesta approvazione per modifiche bloccate; si parla al tavolo.

Per PF, cure e danni si applica il [contratto delle regole qualificate](../contracts/rules/README.md). Il Dungeon Master può correggere l’esito attraverso il percorso avanzato autorizzato e lo storico conserva origine e variazioni. A 0 PF gestire i tiri fisici contro morte, 1/20 naturali, stabilizzazione e danni a 0 PF. Gli effetti cessano singolarmente per regola applicabile o decisione del Dungeon Master. Morte definitiva e archiviazione richiedono la conferma del Dungeon Master.

Rules Engine: modalità manuale, assistita e automatica configurabili; automatica di default per regole qualificate, sempre con override del Dungeon Master. Effetti e condizioni devono produrre modificatori effettivi, non solo icone: CA, velocità, vantaggi/svantaggi, resistenze, azioni, limiti, durata, concentrazione, fonti e cumulo. Le scadenze operative seguono il [contratto delle durate](#durata-degli-effetti-e-transizioni-di-combattimento). Coprire il regolamento 2024 e le meccaniche dei manuali supportati/qualificati del tavolo, incluse interazioni fra fonti; costruire un registro di copertura versionato, distinguendo automatico, interattivo, assistito, manuale non ancora coperto e non applicabile. Una descrizione consultabile non equivale a copertura. Non dichiarare supporto inesistente; mantenere un percorso manuale esplicito, non un sostituto della copertura richiesta prima di concludere il ciclo. Delimitare il corpus con il catalogo effettivamente supportato, non promettere la copertura di ogni futuro homebrew arbitrario; ogni nuova meccanica introdotta estende il registro. Test sintetici per comportamento, casi limite e interazioni; evidenza privata per i manuali.

Risorse raccoglie i contatori diversi dagli slot, le capacità e i riferimenti per fonte. Generale offre una vista rapida per le armi, i trucchetti offensivi e i tratti offensivi contrassegnati dal giocatore. Le scorciatoie aprono le stesse voci consultabili in Inventario, Magia o Risorse.

Magia distingue consultazione e lancio. La consultazione affianca gli slot ordinari al rispettivo livello degli incantesimi, dedica alla Pact Magic una riserva distinta ed esclude una sezione Preferiti. Il futuro flusso di lancio tratta upcast, rituali, trucchetti, usi gratuiti, cariche, privilegi, incantesimi conosciuti e preparati e relative regole. Componenti V/S/M, mani/focus/borsa delle componenti secondo eccezioni reali (costo specificato e consumo non sostituiti arbitrariamente), metamagia e punti, concentrazione, reazioni. Il giocatore sceglie bersagli conosciuti o li descrive. Il Dungeon Master riceve un riepilogo non invasivo di lancio, CD, risultati, danno e altre informazioni utili. Il Dungeon Master applica i danni e tira i TS pertinenti. Consumo una volta alla conferma; annullamento precedente non consuma; futuro VTT riusa il comando.

Concentrazione: avviso prima di sostituirla, interruzione volontaria, TS suggerito/automaticamente richiesto a seguito di danni secondo regole applicabili; tiro fisico, esito e correzione del Dungeon Master. Rimuovere effetti collegati coerentemente. Effetti applicabili a sé dal player se autorizzato, effetti sugli altri secondo permessi e autorità del Dungeon Master.

Le scorciatoie **Riposo breve** e **Riposo lungo** aprono le due sezioni informative di Profilo per il personaggio. Le icone sulle risorse indicano passivamente il recupero. Nel flusso operativo v0.5.2 il Dungeon Master dichiara il riposo una volta per i personaggi scelti, senza comando finale. Recuperi deterministici automatici; opportunità facoltative antecedenti al recupero dipendente vanno presentate prima di applicarlo, poi scelta o salto del player completa la parte dipendente. Dadi vita, conversioni Forma Selvatica/slot secondo privilegi e limiti, Portento, preparazione incantesimi e altre scelte suggerite restano interattive. Idempotenza, rientro e nessuna doppia concessione. Il modello non forza una sequenza sbagliata per classi diverse.

## Inventario, equipaggiamento ed economia

Lista dei beni, equipaggiamento separato; armi, armature, scudi, focus, oggetti indossati e sintonizzazione. Le armi espongono dadi e tipi di danno, proprietà e maestrie pertinenti per la risoluzione al tavolo. Equipaggiare ricalcola CA, bonus d’attacco e altri modificatori pertinenti; uso di consumabili, quantità e cariche secondo le regole, effetti e dadi fisici quando richiesti. La definizione versionata è distinta dall’istanza. Il Dungeon Master assegna beni e valuta, anche a più destinatari, e può correggerne lo stato. Può salvare in Compendium le definizioni personalizzate, comprese quelle degli oggetti inseriti durante la trascrizione. Proprietà segrete e identificazione selettiva senza divulgare metadati. Monete nelle cinque denominazioni, conversione automatica esatta senza perdita/creazione di valore, entrate/uscite e motivazione; trasferimento tra giocatori atomico e idempotente, motivo precompilato modificabile. Storico coerente per entrambe le parti, nessuna spesa oltre disponibilità salvo correzione esplicita del Dungeon Master. Oggetti: offerte con accettazione, annullabili prima di accettazione, quantità parziali, verifica proprietà al commit. Registro contestuale di drop/raccolta anche senza mappa. Il Dungeon Master governa disponibilità e pubblico. Gli oggetti che posa sono nascosti per impostazione iniziale. Raccolta consentita se il deposito è accessibile/autorizzato; niente race o duplicazione. Futuro VTT aggiunge posizione, non un secondo inventario.

## Combattimento

Il workspace del Dungeon Master usa tab superiori e pannelli. La libreria conserva incontri privati, persistenti e duplicabili, con creature del Compendium e personalizzate. Le istanze restano distinte dalle bozze. Ogni creatura conserva PF e condizioni propri anche nell’iniziativa di gruppo. Preparazione prima della partita, avvio senza mappa, stat block, PF nemici, condizioni, registro eventi, rinforzi, modifica ordine, salto/correzione e ritorno al turno precedente senza duplicare effetti. Il Dungeon Master decide esclusivamente quando avanzare; nessun pulsante player per suggerire fine turno. Il player inserisce il totale di iniziativa fisico inclusivo del bonus. Famigli con turno condiviso o indipendente. Barra player compatta ed espandibile sopra navigazione inferiore, nessuna quinta tab. La modalità Public pubblica iniziativa e ordine dei partecipanti visibili fin dall’inizio. Discover li pubblica al primo turno in cui agisce il nemico o il gruppo, rispettando la visibilità di ogni creatura, e li conserva al rientro. Hidden mostra sul tabellone pubblico le sole iniziative dei personaggi dei giocatori, che ricevono comunque l’avviso quando tocca a loro. Posizioni, spazi vuoti e anticipazioni del prossimo turno non devono rivelare i nemici nascosti. Stato qualitativo e morte delle creature solo se pubblicati dal Dungeon Master; soglie Ferito ≤2/3 e Morente ≤1/3 per creature visibili, PF numerici nemici privati. Tracciamento contestuale di azione, bonus, reazione e movimento, capacità aggiuntive e restrizioni secondo classe/effetti; reset secondo regole (reazione al momento pertinente), correzioni del Dungeon Master. Consentire le eccezioni autorizzate.

### Durata degli effetti e transizioni di combattimento

In combattimento gli effetti con durata in round avanzano al ritorno del turno dell’attivatore, salvo criteri specifici della regola. Gli effetti scaduti vengono rimossi secondo la regola e lo stato visibile può segnalare la scadenza imminente.

Alla fine del combattimento il residuo in round viene sospeso. Gli effetti ancora validi appaiono come «Attivo» fuori combattimento. Il Dungeon Master può terminare singoli effetti e scegliere esplicitamente quali proseguono dal loro residuo quando riprende il conteggio in combattimento. Un nuovo incontro, da solo, lascia i residui sospesi. La UI fuori combattimento non mostra un timer in corso e non converte i round in secondi. Il Game Clock rimane indipendente da questa transizione. Le singole cause di cessazione, inclusa la perdita di concentrazione quando applicabile, conservano le proprie regole. [Effetti e condizioni #103](https://github.com/ImJstNickDev/Grimoria/issues/103) · [Scadenze nei turni #104](https://github.com/ImJstNickDev/Grimoria/issues/104) · [Sospensione a fine combattimento #105](https://github.com/ImJstNickDev/Grimoria/issues/105) · [Concentrazione #385](https://github.com/ImJstNickDev/Grimoria/issues/385)

## RTDungeon e Live (intero ciclo v0.5.x)

RTDungeon è un motore narrativo con tre ambienti: **Diretta**, **Inventario narrativo**, **Chat privata**. La tab principale Live è la proiezione della stessa Diretta, non un secondo servizio; la tab RTDungeon offre accesso a tutte e tre. La Diretta è un Program principale per destinatario (il nuovo contenuto sostituisce il precedente per quel pubblico) e richieste pendenti indipendenti, recuperabili senza perdere stato. Il Dungeon Master può selezionare un giocatore, più giocatori individualmente o tutti; non esiste chat fra player. Le risposte sono private di default, anche votazioni di gruppo; il Dungeon Master può pubblicare singoli voti, aggregati o niente. Identità e destinatari filtrati dal server. Rivelazioni personali e destinatari per personaggio o account vanno distinti: un nuovo personaggio non eredita automaticamente segreti del precedente.

La Chat privata riunisce un giocatore e tutti i Dungeon Master autorizzati, ciascuno con il proprio nome reale. Supporta testo, allegati, citazioni e tag dei messaggi, oltre a riferimenti autorizzati a Compendium o Inventario narrativo. Niente blocchi programmabili, codici animati, votazioni, richieste strutturate o forced dialog nella chat (scorciatoie possono aprire il compositore Live). Nessuna chat player↔player. Storico persistente e accessibile secondo policy anche fuori sessione, ricerca, pin, filtri per sessione; edit/revoca sotto autorizzazione, storico del Dungeon Master protetto.

Diretta: bozze e contenuti riutilizzabili, revisioni immutabili pubblicate, anteprime private, invio a singolo/multiplo/globale; due Dungeon Master con revisioni e conflitti espliciti. Inventario narrativo conserva ciò che il destinatario ha ricevuto/visto e può consultare, salvo nascondimento o revoca da parte del Dungeon Master; stati di reveal/risposta per destinatario, ricerca e riferimenti. Nessun accesso a contenuti esclusi, bloccati o futuri rami prima dell'autorizzazione. Ricevute sent/delivered/read/revealed/answered dove pertinenti, senza confondere consegna con lettura.

Notifiche: silenziosa, normale, importante persistente, interattiva, Forced Dialog centrale, Forced Live. Il Dungeon Master decide se il destinatario può chiudere o rimandare la notifica; una sola superficie forzata attiva per destinatario, coda e priorità deterministiche, non perdere risposte né bozze. Niente testo segreto nelle anteprime di notifica. Le presentazioni bloccanti hanno precedenza e accodano notifiche; quando terminano ritorno alla pagina precedente alla prima presentazione anche dopo sostituzioni. Reconnect recupera Program corrente e richieste autorizzate, non rigioca gli effetti già completati. Il blocco riguarda la UI, non i controlli OS. Prima di navigare per Forced Live, il client chiude tutte le superfici transitorie attraverso il percorso condiviso, conserva il punto e le coordinate di ritorno e mantiene esito e idempotenza dei comandi già confermati. La v0.5.3 collega la transizione alle pubblicazioni autorizzate. [Forced Live #122](https://github.com/ImJstNickDev/Grimoria/issues/122) · [Presentazioni forzate #134](https://github.com/ImJstNickDev/Grimoria/issues/134)

### Media e sincronizzazione — trasferiti dalla v0.6 al ciclo v0.5.x

Testo, immagini, documenti, video e animazioni (anche sequenze) sono contenuti Live. Preparazione ordinata, durata, destinatari, anteprima e pubblicazione esplicita. Per ogni riproduzione sincronizzata usare una timeline autorevole e istante d'avvio del server, clock offset misurato e correzione dello scarto entro soglia misurata/documentata; precaricamento HTTP di asset autorizzati, stato ready per destinatario, avvio non subordinato a dispositivi lenti/offline. Un client che si collega o rientra si allinea alla posizione corrente e non riparte dal primo frame; gestione sostituzione/stop, sospensione, autoplay bloccato, errore asset e recupero. Prevedere un tentativo verificabile di sblocco di riproduzione e audio quando il browser richiede un’interazione. Il Dungeon Master vede gli esiti reali per destinatario. Applicare a video, animazioni a timeline e sequenze, non sincronizzare inutilmente interazioni individuali. Movimento ridotto accessibile senza compromettere lo stato narrativo. Adeguare il limite attuale degli allegati (5 MiB) con gestione streaming, range, autorizzazioni e quote/limiti espliciti, senza caricare media lunghi integralmente in RAM o WebSocket; non anticipare il motore audio adattivo. Director v0.6 coordinerà i servizi Live già disponibili, non li reimplementerà; Draft/Preview/Program e Cue multi-modulo restano della v0.6.

### Runtime narrativo e due editor

Un unico formato dichiarativo versionato, registro blocchi/nodi e runtime autorevole, senza codice arbitrario fornito dal Dungeon Master. Block Editor guidato e Node Editor avanzato entrambi nel ciclo; compilazione dei blocchi nello stesso modello, apertura in editor avanzato, conversione inversa solo se rappresentabile senza perdita (altrimenti preservare grafo e segnalare limite). Bozze, anteprime, validazione grafi/porte e riferimenti, versioni, stato d'esecuzione per pubblico/istanza, cancellazione e ripresa, condizioni, variabili tipizzate, sequenze, diramazioni, attese, timer, conseguenze. Limiti di esecuzione e loop, niente effetti duplicati, idempotenza e autorizzazione al momento di ciascuna azione; azioni di gioco delegano ai comandi Character/Inventory/Rules Engine con audit. Nessun bypass di permessi.

Libreria estesa e non ridondante, da iterare con scenari reali: impaginazione, media, testo e documenti Markdown, segreti/codici, rivelazioni immediate o attivate dal giocatore o dal Dungeon Master, animazioni selezionabili (card/overlay/fullscreen), input testuale/numerico/conferma, scelte singole/multiple, votazioni, richieste di dadi fisici (modificatori, vantaggio/svantaggio, CD segreta/pubblica, esito suggerito al Dungeon Master), riferimenti Compendium, logica/variabili, condizioni, attese per evento/durata/condizione, sequenze, ramificazioni, intervento del Dungeon Master, pause, scadenze, pubblicazione/conclusione, azioni di gioco autorizzate per oggetti/valuta/effetti/risorse/identità. Preferire primitive parametrizzabili a decine di blocchi duplicati. Validare scenari diversi e documentare esempi, non fissare un numero artificiale di blocchi. Interazioni individuali, sincronizzate, controllate dal Dungeon Master e temporizzate; voto privato default e risposte rivedibili se configurato. Distinguere timer reali (votazione/media) da tempo narrativo. Segreti non inviati prima dello sblocco autorizzato.

## Game Clock

Servizio persistente condiviso per tempo narrativo di campagna, controllato dal Dungeon Master: pausa, ripresa, avanzamento e correzione; chiusura sessione ferma il clock. Proiezione precisa, generica (fase del giorno/posizione illustrativa del sole) o nascosta; non inviare timestamp esatto quando segreto, evitare inferenza da aggiornamenti troppo granulari. Il Game Clock resta indipendente dal conteggio degli effetti in round e dalla sospensione di quel residuo. Un avanzamento narrativo e un avanzamento di turno hanno le proprie regole. Riposi e avanzamenti manuali coordinati, con correzioni del Dungeon Master. Il tempo reale della stanza non determina il tempo del mondo di gioco. Timer tecnici Live restano indipendenti. Future integrazioni ambientali con VTT, audio e Director. Le correzioni del tempo mantengono lo storico e lo stato degli effetti già scaduti. [Contesto ambientale indipendente dalle meccaniche #400](https://github.com/ImJstNickDev/Grimoria/issues/400)

## Storico della campagna

Registro di eventi di gioco persistente distinto dall'audit tecnico-amministrativo, da introdurre con le prime mutazioni. Evento con tipo/schema, autore, campagna, sessione opzionale, personaggi/entità, tempo reale e narrativo quando disponibile, variazioni prima/dopo pertinenti, correlazione comando e visibilità. Registrare nella stessa transazione delle mutazioni; deduplicare retry. Non esporre campi segreti, riferimenti non autorizzati o dettagli degli altri giocatori. Il Dungeon Master ha accesso alla cronologia autorizzata completa. Il giocatore consulta solo i propri eventi e quelli espressamente divulgati. Ricerca e filtri per sessione, personaggio, combattimento, categoria e periodo. Correzioni aggiungono eventi. Economie, drop, raccolte, danni, cure, incantesimi, risorse, riposi, combattimenti, rivelazioni e interazioni RTDungeon man mano che consegnati. Non inventare eventi mancanti delle versioni precedenti.

## Criteri di completamento del ciclo

La chiusura richiede un corpus identificato per release e digest, il censimento verificato di ogni fonte e obbligo applicabile e la loro qualifica L4. Ogni obbligo ha una classificazione, una provenienza e prove verificabili. Il residuo manual-uncovered deve essere zero. Le evidenze coprono interazioni pertinenti, differenze di edizione, compatibilità, policy del tavolo, migrazioni e regressioni. Il numero di patch resta aperto. [Epic di copertura #387](https://github.com/ImJstNickDev/Grimoria/issues/387). Dadi e decisioni narrative restano umani. Qualifica integrata con più player e due Dungeon Master, rientri, revoche, concorrenza, privacy, sessioni senza mappa, migrazioni, Web/PWA/Studio, temi, tablet, LAN e prestazioni. Ogni release mantiene una sezione funzionante end-to-end, senza chiudere anticipatamente gruppi futuri. La v0.6 inizia solo dopo maturità del ciclo. Nessuna assegnazione anticipata alle patch successive.


## Indice operativo delle issue

[Pool generale](https://github.com/ImJstNickDev/Grimoria/milestone/5) · [Prima milestone v0.5.0](https://github.com/ImJstNickDev/Grimoria/milestone/18) · [Selezione v0.5.1](#seconda-release-v051--character-runtime) · [Tutte le issue del ciclo](https://github.com/ImJstNickDev/Grimoria/issues?q=is%3Aissue+label%3A%22cycle%3Av0.5%22)

La tabella registra la selezione iniziale della v0.5.0. Per la v0.5.1 consultare la selezione qui sopra e le milestone effettive su GitHub.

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
| RUL | [#99](https://github.com/ImJstNickDev/Grimoria/issues/99) · Magia · Comunicare al DM lancio, bersagli scelti e risultati | v0.5.10 |
| RUL | [#100](https://github.com/ImJstNickDev/Grimoria/issues/100) · Magia · Lancio confermato, slot, upcast e modalità alternative | v0.5.10 |
| RUL | [#101](https://github.com/ImJstNickDev/Grimoria/issues/101) · Rules · Motore risorse, consumi, recuperi e conversioni | Pool |
| RUL | [#102](https://github.com/ImJstNickDev/Grimoria/issues/102) · Rules · Riposi dichiarati dal DM, recuperi e scelte contestuali | v0.5.2 |
| RUL | [#103](https://github.com/ImJstNickDev/Grimoria/issues/103) · Rules · Effetti e condizioni con modificatori effettivi | v0.5.10 |
| RUL | [#104](https://github.com/ImJstNickDev/Grimoria/issues/104) · Rules · Scadenze degli effetti legate ai turni | v0.5.8 |
| RUL | [#381](https://github.com/ImJstNickDev/Grimoria/issues/381) · Rules · Fondare il registro verificabile di copertura | v0.5.0 |
| RUL | [#383](https://github.com/ImJstNickDev/Grimoria/issues/383) · Rules · Tiri salvezza contro morte e stabilizzazione | Pool |
| RUL | [#384](https://github.com/ImJstNickDev/Grimoria/issues/384) · Magia · Componenti, focus, modalità di lancio e metamagia | v0.5.10 |
| RUL | [#385](https://github.com/ImJstNickDev/Grimoria/issues/385) · Rules · Concentrazione e richieste automatiche di tiro | v0.5.10 |
| RUL | [#386](https://github.com/ImJstNickDev/Grimoria/issues/386) · Rules · Consultazione armi e action economy dinamica | v0.5.8 |
| RUL | [#387](https://github.com/ImJstNickDev/Grimoria/issues/387) · Rules · Completare e qualificare la copertura del corpus v0.5 | Pool |
| INV | [#106](https://github.com/ImJstNickDev/Grimoria/issues/106) · Inventario · Assegnazioni DM di oggetti e valuta | v0.5.7 |
| INV | [#107](https://github.com/ImJstNickDev/Grimoria/issues/107) · Economia · Entrate, uscite, conversioni e trasferimenti atomici | v0.5.7 |
| INV | [#108](https://github.com/ImJstNickDev/Grimoria/issues/108) · Inventario · Offerte di trasferimento con accettazione | v0.5.7 |
| INV | [#109](https://github.com/ImJstNickDev/Grimoria/issues/109) · Inventario · Depositi contestuali, drop e raccolta senza VTT | v0.5.7 |
| INV | [#110](https://github.com/ImJstNickDev/Grimoria/issues/110) · Inventario · Segreti, identificazione e rivelazioni di proprietà | v0.5.7 |
| INV | [#388](https://github.com/ImJstNickDev/Grimoria/issues/388) · Inventario · Lista beni e equipaggiamento attivo | v0.5.7 |
| INV | [#389](https://github.com/ImJstNickDev/Grimoria/issues/389) · Inventario · Uso, consumabili, cariche e sintonizzazione | v0.5.7 |
| CMB | [#197](https://github.com/ImJstNickDev/Grimoria/issues/197) · Combat · Libreria incontri e combattimento senza VTT | v0.5.8 |
| CMB | [#111](https://github.com/ImJstNickDev/Grimoria/issues/111) · Combat · Richiesta di iniziativa e risultati fisici | v0.5.8 |
| CMB | [#112](https://github.com/ImJstNickDev/Grimoria/issues/112) · Combat · Turni, round, correzioni e avanzamento DM | v0.5.8 |
| CMB | [#113](https://github.com/ImJstNickDev/Grimoria/issues/113) · Mantiene il titolo precedente | v0.5.8 |
| CMB | [#114](https://github.com/ImJstNickDev/Grimoria/issues/114) · Mantiene il titolo precedente | v0.5.8 |
| CMB | [#115](https://github.com/ImJstNickDev/Grimoria/issues/115) · Combat · Public, Discover, Hidden e stato qualitativo dei nemici | v0.5.8 |
| CMB | [#390](https://github.com/ImJstNickDev/Grimoria/issues/390) · Combat · Workspace DM e barra contestuale player | v0.5.8 |
| RTD | [#116](https://github.com/ImJstNickDev/Grimoria/issues/116) · RTDungeon · Chat privata con i Dungeon Master | v0.5.3 |
| RTD | [#117](https://github.com/ImJstNickDev/Grimoria/issues/117) · RTDungeon · Diretta a destinatari scelti e Live Program | v0.5.3 |
| RTD | [#118](https://github.com/ImJstNickDev/Grimoria/issues/118) · RTDungeon · Segreti e reveal configurabili | v0.5.5 |
| RTD | [#120](https://github.com/ImJstNickDev/Grimoria/issues/120) · RTDungeon · Allegati, documenti e riferimenti autorizzati | v0.5.3 |
| RTD | [#121](https://github.com/ImJstNickDev/Grimoria/issues/121) · RTDungeon · Richieste tipizzate di tiri fisici | v0.5.3 |
| RTD | [#122](https://github.com/ImJstNickDev/Grimoria/issues/122) · RTDungeon · Notifiche, Forced Dialog e Forced Live | v0.5.3 |
| RTD | [#123](https://github.com/ImJstNickDev/Grimoria/issues/123) · RTDungeon · Ricevute e richieste pendenti per destinatario | v0.5.3 |
| RTD | [#124](https://github.com/ImJstNickDev/Grimoria/issues/124) · RTDungeon · Scelte, votazioni e interazioni di gruppo | v0.5.5 |
| RTD | [#133](https://github.com/ImJstNickDev/Grimoria/issues/133) · Live · Preparare sequenze multimediali e anteprima privata | v0.5.4 |
| RTD | [#134](https://github.com/ImJstNickDev/Grimoria/issues/134) · Live · Presentazioni forzate, priorità e ritorno alla vista precedente | v0.5.4 |
| RTD | [#135](https://github.com/ImJstNickDev/Grimoria/issues/135) · Live · Sincronizzazione realtime di video, animazioni e sequenze | v0.5.4 |
| RTD | [#136](https://github.com/ImJstNickDev/Grimoria/issues/136) · Live · Autoplay, client non pronti e stato effettivo di riproduzione | v0.5.4 |
| RTD | [#391](https://github.com/ImJstNickDev/Grimoria/issues/391) · RTDungeon · Libreria narrativa, bozze e inventario del giocatore | v0.5.3 |
| RTD | [#392](https://github.com/ImJstNickDev/Grimoria/issues/392) · Live · Asset narrativi e multimediali autorizzati | v0.5.4 |
| RTD | [#393](https://github.com/ImJstNickDev/Grimoria/issues/393) · RTDungeon · Runtime dichiarativo delle interazioni narrative | v0.5.5 |
| RTD | [#394](https://github.com/ImJstNickDev/Grimoria/issues/394) · RTDungeon · Registro esteso e non ridondante di blocchi e nodi | Pool |
| RTD | [#395](https://github.com/ImJstNickDev/Grimoria/issues/395) · RTDungeon · Block Editor guidato | v0.5.6 |
| RTD | [#396](https://github.com/ImJstNickDev/Grimoria/issues/396) · RTDungeon · Node Editor avanzato | v0.5.6 |
| RTD | [#397](https://github.com/ImJstNickDev/Grimoria/issues/397) · RTDungeon · Azioni di gioco dichiarative e conseguenze autorizzate | Pool |
| CLK | [#105](https://github.com/ImJstNickDev/Grimoria/issues/105) · Rules · Sospendere gli effetti alla fine del combattimento | v0.5.8 |
| CLK | [#398](https://github.com/ImJstNickDev/Grimoria/issues/398) · Game Clock · Tempo narrativo persistente della campagna | Pool |
| CLK | [#399](https://github.com/ImJstNickDev/Grimoria/issues/399) · Game Clock · Proiezione precisa, generica o nascosta | Pool |
| CLK | [#400](https://github.com/ImJstNickDev/Grimoria/issues/400) · Game Clock · Contesto ambientale indipendente dalle meccaniche | Pool |
| HIS | [#380](https://github.com/ImJstNickDev/Grimoria/issues/380) · Storico · Registro durevole degli eventi di gioco | v0.5.0 |
| HIS | [#401](https://github.com/ImJstNickDev/Grimoria/issues/401) · Storico · Timeline campagna e cronologia del personaggio | Pool |

## Sesta release v0.5.5 · Narrative Engine

La [milestone v0.5.5](https://github.com/ImJstNickDev/Grimoria/milestone/23) comprende il runtime #393, i reveal #118, le scelte e votazioni #124, il registro operativo #430, il Block Editor operativo #431 e la qualifica integrata #432. Il formato e l’esecuzione sono condivisi con il futuro Node Editor. Le estensioni #394, #395, #396, #397 e #276 restano aperte. Alla selezione, la Development Pool contiene 42 issue aperte.

## Settima release v0.5.6 · Narrative Studio

La [milestone v0.5.6](https://github.com/ImJstNickDev/Grimoria/milestone/24) comprende Block Editor #395, Node Editor #396, preset e modelli #434 e qualifica integrata #435. I due editor condividono la stessa bozza e il grafo v1. La selezione lascia 40 issue aperte nella Development Pool, incluse #394, #397 e #276.

## Ottava release v0.5.7 · Inventory & Economy

La selezione comprende #388, #389, #106–#110, #437 e #438. La consultazione delle armi copre la parte della #386 relativa alla scheda. Action economy, copertura integrale delle regole e conseguenze future restano rispettivamente nelle #386, #387 e #397. Dopo la selezione la Development Pool conta 33 issue. [Milestone v0.5.7](https://github.com/ImJstNickDev/Grimoria/milestone/25) · [Contratti operativi](inventory-economy.md) · [Evidenze della qualifica](evidenze/v057/README.md)

## Nona release v0.5.8 · Combat & Encounters

La selezione comprende #197, #111–#115, #390, #386, #104, #105 e la qualifica #440. Le due parti della #386 collegano la consultazione delle armi in Inventario al tracciamento delle disponibilità durante il turno. Dopo la selezione la Development Pool conta 23 issue. [Milestone v0.5.8](https://github.com/ImJstNickDev/Grimoria/milestone/26) · [Guida a Combattimento](combat-encounters.md)


## Decima release v0.5.9 · Declarative Rules Foundation

Il tavolo ha dato precedenza alle fondamenta dichiarative. La piattaforma interpreta primitive versionate. I pack ne specificano parametri, condizioni e composizione. Il Dungeon Master mantiene il controllo sulle circostanze attestate al tavolo. La baseline immutabile è v0.5.8, commit `8a498b79e863aa9f6aaad07a963b97a83f0a434f`. Le 51 righe di quel registro descrivono 18 automatismi, 22 interazioni, 2 percorsi assistiti, 8 obblighi manuali scoperti e una esclusione motivata. Il denominatore globale richiede l’inventario privato.

| Attività della milestone | Prova richiesta |
| --- | --- |
| [#442 · Censimento e copertura](https://github.com/ImJstNickDev/Grimoria/issues/442) | Inventario versionato, audit ripetibile, dashboard locale e regressioni delle evidenze. |
| [#443 · Tag semantici](https://github.com/ImJstNickDev/Grimoria/issues/443) | Appartenenze validate e scudi di pack differenti con parametri individuali. |
| [#444 · Contratto](https://github.com/ImJstNickDev/Grimoria/issues/444) | Primitive eseguibili e versionate, limiti ed errori di importazione. |
| [#445 · Runtime](https://github.com/ImJstNickDev/Grimoria/issues/445) | Autorità transazionale, migrazione incrementale e confronto dei contributi con il percorso precedente. |
| [#446 · Progressione](https://github.com/ImJstNickDev/Grimoria/issues/446) | ASI e talenti ripetibili per acquisizione e livello di classe. |
| [#447 · Eladrin](https://github.com/ImJstNickDev/Grimoria/issues/447) | Scelta persistente, Trance e Fey Step secondo la revisione acquisita. |
| [#448 · Bladesong](https://github.com/ImJstNickDev/Grimoria/issues/448) | Attivazione, costo, requisiti, durata, cessazione e riuso Homebrew. |
| [#449 · Qualifica integrata](https://github.com/ImJstNickDev/Grimoria/issues/449) | Due Dungeon Master, tre giocatori, UI, ripristino dalla v0.5.8, prestazioni, CI e gate. |

Il perimetro del corpus comprende anche *Ravenloft: The Horrors Within* e *Van Richten’s Guide to Ravenloft*. Generazione, fonti ed evidenze puntuali vivono nel Git privato. [The Horrors Within #450](https://github.com/ImJstNickDev/Grimoria/issues/450) · [Van Richten #451](https://github.com/ImJstNickDev/Grimoria/issues/451)

Alla chiusura della v0.5.9 rimanevano in pool Magia, Concentrazione, gli effetti generali, le primitive e le conseguenze narrative, la shell e la parità del corpus. Gli obblighi di recupero #420–#425 restano aperti fino alle prove dei relativi comportamenti. L’audit può aggiungere famiglie senza assegnare versioni future.

Il percorso successivo dipende dalle prove del corpus e da una nuova selezione del tavolo. Le reazioni prima del danno si possono raggruppare con le intenzioni differite e le richieste fisiche. Un secondo gruppo collega le risorse degli esemplari agli eventi di recupero. Le capacità che coinvolgono due partecipanti richiedono identità del beneficiario, privacy e consumo al tiro pertinente. L’impatto minimo dei riscontri è un obbligo per ciascuna delle prime tre famiglie censite e due obblighi distinti per gli oggetti con ricariche variabili o limite finale. Il tracker conserva l’estensione ancora da riesaminare. [Creature e azioni leggendarie](https://github.com/ImJstNickDev/Grimoria/issues/453) · [Riduzione prima del danno](https://github.com/ImJstNickDev/Grimoria/issues/454) · [Aiutare un altro partecipante](https://github.com/ImJstNickDev/Grimoria/issues/455) · [Ricariche degli esemplari](https://github.com/ImJstNickDev/Grimoria/issues/456)
