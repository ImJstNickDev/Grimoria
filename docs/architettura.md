# Architettura della piattaforma

Questo documento descrive i confini tra piattaforma, client e integrazioni locali. Il [riferimento Platform Core v0.2](platform-core.md) documenta i contratti da riusare nel codice. Qui restano la visione d’insieme e le proposte per le funzionalità successive.

## Requisiti espliciti del gruppo

- Il giocatore usa un tablet. Le azioni del Dungeon Master possono aggiornare in tempo reale l’esperienza del giocatore e viceversa.
- L’istanza è privata per il gruppo. Al primo avvio viene registrato l’Owner che amministra l’istanza e invita gli utenti. Un utente può creare una campagna e ottenervi il ruolo di Dungeon Master. Il Dungeon Master invita giocatori e altri Dungeon Master. Il giocatore ammesso può creare la propria scheda e configurare il nome esposto agli altri.
- Il Dungeon Master decide campo per campo quali modifiche della scheda delegare. I giocatori usano, scartano e trasferiscono risorse secondo i permessi. Il Dungeon Master può assegnare oggetti e valuta. Le rivelazioni selettive per personaggio sono richieste fin dall’inizio.
- Il Dungeon Master mantiene l’autorità sul gioco. Le operazioni preparabili restano in anteprima finché il Dungeon Master le manda in diretta. Le azioni immediate continuano a funzionare in realtime. È richiesta un’integrazione con OBS, con il backend sul server e OBS sul PC del Dungeon Master.

Il [collaudo della shell desktop](prova-studio.md) documenta la scelta per v0.1. Per i comportamenti dei moduli di gioco e il catalogo dei contenuti, vedi [Sessione di gioco](sessione.md) e [Compendium](compendium.md).

## Topologia e confini

Il backend è un monolite modulare e mantiene lo stato ufficiale. Un client invia comandi al server, che autentica l’attore, verifica ambito, permessi e precondizioni, applica la modifica e costruisce la proiezione autorizzata per ogni destinatario. I client comunicano attraverso il backend. Le regole di D&D potranno offrire suggerimenti o automatismi correggibili dal Dungeon Master. Gli invarianti dei dati e l’autorizzazione restano responsabilità del server.

| Superficie | Responsabilità proposta |
| --- | --- |
| Player PWA | Partecipazione in presenza come caso principale, con supporto alle sessioni da remoto. La proposta prevede l’installazione via browser su tablet Android e iPadOS e l’accesso anche da browser desktop. Azioni e contenuti dipendono da utente e personaggio attivo. |
| Web del Dungeon Master | Preparazione e conduzione della campagna dal browser, compresi i controlli di un Bridge già collegato quando l’utente è autorizzato. |
| Grimoria Studio | Stessa superficie applicativa del Dungeon Master con accesso al runtime locale, hotkey globali, output audio nativo, finestre multi-monitor e cache più ampia. I target di distribuzione sono Windows e Linux. |
| Admin Web | Configurazione dell’istanza, utenti, inviti, moduli, Content Pack, dispositivi e integrazioni secondo i permessi di istanza. |
| Client di output | Renderizzazione in sola lettura per una funzione e un pubblico specifici, ad esempio un display da tavolo o una Browser Source di OBS. |
| Server centrale | Identità, autorizzazione, stato, persistenza, orchestrazione e distribuzione dei dati. Registra target di output e distingue stato pubblicato da stato effettivo. |
| Local Bridge | Identità del dispositivo, connessione in uscita e adapter verso programmi e apparati locali. |

La codebase Svelte condivide componenti, accesso alle API, protocollo realtime e moduli tra Web e desktop. Nella topologia proposta, i moduli frontend interrogano un’astrazione di piattaforma per le capability native. L’editor e la preparazione restano disponibili sul Web. Le azioni che richiedono un dispositivo fisico possono raggiungerlo attraverso il Bridge autorizzato.

Il [design system Arcane Editorial](design-system.md) definisce i ruoli tipografici, i temi e le regole della shell condivisa. I font sono distribuiti con Grimoria e disponibili sulla LAN.

## Istanza, campagna e accesso

- **Istanza** è l’installazione. **Utente** è l’account personale. I ruoli di istanza sono Owner, Admin e Member.
- **Campagna** è persistente. **Membership** associa un utente alla campagna e al ruolo di Dungeon Master o giocatore. Il creatore è Campaign Owner e riceve il ruolo di Dungeon Master. Trasferimento della proprietà ed eliminazione sono privilegi aggiuntivi proposti per il Campaign Owner. Lo Spectator è un’ipotesi futura.
- **Personaggio** appartiene a una campagna. **Sessione di gioco** è una partita della campagna. **Connessione** è la presenza di un client, distinta dall’account e dalla sessione di gioco. Un utente può avere ruoli diversi in campagne diverse. Ogni giocatore può avere un solo personaggio giocabile attivo per campagna. I personaggi archiviati rimangono consultabili secondo i permessi. È previsto che il giocatore possa controllare i token delle creature che gli vengono affidate.
- I privilegi tecnici di istanza e quelli narrativi di campagna hanno ambiti distinti. L’accesso alla campagna richiede una membership attiva.

Inviti e membership supportano più Dungeon Master. Le funzionalità di gioco previste assegnano gli stessi controlli di regia a ciascun Dungeon Master della campagna. Per la futura messaggistica di gioco, le conversazioni private tra giocatore e Dungeon Master saranno condivise con tutti i Dungeon Master della campagna. Chi scrive come Dungeon Master sarà identificato con il proprio nome effettivo.

### Primo avvio e inviti

1. Il server rileva un’istanza da inizializzare. Il token di setup permette di creare il primo Owner. Il percorso di setup si chiude dopo l’inizializzazione.
2. L’Owner accede ad Admin Web, configura l’istanza e genera gli inviti alla registrazione. La registrazione richiede un invito.
3. Un utente crea una campagna. Il server lo associa come Campaign Owner con il ruolo di Dungeon Master.
4. Il Dungeon Master genera un invito alla campagna per il ruolo di giocatore o Dungeon Master. L’accettazione associa l’account alla campagna secondo l’ambito e il ruolo dell’invito.
5. Il giocatore configura la propria identità visibile e crea un personaggio. Il Dungeon Master può aprire una sessione di gioco alla quale i dispositivi partecipano in realtime.

Gli inviti registrano scadenza, limite di utilizzi e revoca. Il server conserva il digest del token e verifica e consuma l’invito nella transazione di accettazione. Il Dungeon Master può riammettere un account revocato con un invito emesso dopo la revoca. Gli altri destinatari possono ancora usare gli inviti precedenti entro i limiti previsti.

### Autorizzazione

Il [Platform Core v0.2](platform-core.md#identità-accesso-e-proiezioni) verifica ruoli e risorse in base all’azione richiesta. Per i moduli futuri, la proposta prevede capability affinabili per campagna, personaggio e operazione. Esempi proposti sono `character.hp.modify`, `character.inventory.transfer`, `character.inventory.grant`, `character.currency.mint`, `rtdungeon.reveal.create`, `vtt.token.move` e `media.presentation.start`.

I valori predefiniti e le eccezioni per personaggio, campo e azione sono definiti nel [contratto della scheda](session-cycle-v05.md#character-e-runtime-delle-regole). Scarto e trasferimento operano su risorse esistenti, con controllo su proprietà e permessi. L’assegnazione di nuovi oggetti e valuta richiede il permesso di concessione. Un trasferimento di valuta aggiorna saldo di origine e destinazione in una sola transazione. Lo stesso controllo server-side vale per REST, Socket.IO e comandi sugli output.

## Identità, pubblico e anti-spoiler

Il [Platform Core v0.2](platform-core.md#identità-accesso-e-proiezioni) risolve l’identità visibile e la rivelazione dei nomi per chi guarda e per il suo personaggio attivo. RTDungeon, VTT, elenco dei giocatori, schede e output dovranno riusare questo modello.

- Una rivelazione riguarda un soggetto e un campo. Conservare l’autore e il pubblico della rivelazione. Per le schede dei giocatori vale la [divulgazione volontaria del proprietario](session-cycle-v05.md#character-e-runtime-delle-regole). Per i contenuti narrativi e le informazioni su oggetti o PNG valgono i permessi dei moduli che li gestiscono.
- Il server costruisce risposte, eventi, replay e snapshot per il pubblico effettivo. Nomi, immagini, metadati degli asset e riferimenti riservati restano fuori dai payload e dalle cache dei destinatari privi di accesso. Lo stesso vale per notifiche e output OBS. L’animazione di reveal può accompagnare solo una rivelazione già autorizzata.
- Alla revoca o al cambio di personaggio attivo, aggiornare vista, sottoscrizioni e cache associata all’identità precedente. La revoca interrompe gli accessi futuri. Il cambio di personaggio dopo l’archiviazione seleziona il nuovo pubblico per i contenuti vincolati all’identità del personaggio.
- Nella proposta per gli output, ciascuna uscita ha un’identità tecnica con un pubblico configurato. La selezione di ciò che trasmette segue le sue credenziali e il relativo pubblico. L’identità del Dungeon Master che l’ha configurata e quella dell’output hanno autorizzazioni indipendenti.

## Realtime e recupero dopo la disconnessione

Il [contratto realtime v0.2](platform-core.md#sessioni-modifiche-durevoli-e-sync) usa comandi versionati, un outbox transazionale, invalidazioni e proiezioni autorizzate. Questi criteri guidano l’estensione ai moduli di gioco.

1. Autenticare la connessione, associare utente e dispositivo oppure identità tecnica dell’output, poi derivare dal server le sottoscrizioni consentite. Le room possono essere per utente, campagna e ruolo, sessione di gioco, controller di un personaggio o dispositivo. Una room serve a instradare i messaggi. La disclosure si applica al payload anche dopo averne identificato i destinatari.
2. Validare il comando e applicare le modifiche durevoli in una transazione. Ove necessario, registrare l’evento nell’outbox nella stessa transazione. Usare revisioni per risorsa o stream autorizzato, con controlli di concorrenza per le modifiche incompatibili tra Dungeon Master.
3. Distinguere gli eventi durevoli, come danni, trasferimenti e messaggi, dallo stato corrente recuperabile via snapshot, come scena attiva, presentazione ed effetti. Presenza, cursori e ping possono restare effimeri quando basta uno stato in memoria.
4. Alla riconnessione, anche dopo sospensione o perdita del Wi-Fi, il client comunica il proprio ultimo cursore. Il server verifica nuovamente accesso e pubblico, riproduce gli aggiornamenti ancora disponibili e rilevanti oppure restituisce uno snapshot filtrato quando il recupero incrementale è insufficiente. La vista converge allo stato ufficiale. Le precedenti autorizzazioni del socket non valgono come prova di accesso.

Heartbeat, room, riconnessione e acknowledgement di Socket.IO assistono il trasporto. Il recupero dopo una disconnessione dipende dal protocollo applicativo. Il Service Worker della PWA conserva le risorse pubbliche della shell. Il ritorno in foreground avvia la verifica dello stato. Il gioco live richiede di raggiungere il backend.

## Servizi e regia

Per le decisioni approvate su runtime delle regole, Game Clock, storico, RTDungeon e Live, vedi [Session Cycle](session-cycle-v05.md). I due editor RTDungeon condividono un runtime dichiarativo. Live proietta la Diretta di RTDungeon. Il Director della v0.6 orchestra i servizi consegnati nel ciclo v0.5.x.

| Componente | Responsabilità proposta |
| --- | --- |
| Platform Core | [Contratti v0.2](platform-core.md) per account, membership, autorizzazioni, identità e rivelazioni, sessioni, realtime, presenza, impostazioni, notifiche, audit, asset e registro moduli. In seguito si aggiungono instradamento degli output e integrazioni. |
| Application Shell e Presentation Controller | La [shell di campagna](design-system.md) offre la navigazione per ruolo. Il Presentation Controller di Live nel ciclo v0.5.x gestisce presentazioni prioritarie, sincronizzazione e ritorno alla pagina precedente. Il Director v0.6 lo riusa per orchestrare scene e output. |
| Feature Modules | RTDungeon, Character, VTT e Media possiedono pagine, API, eventi, persistenza e permessi del loro dominio. Scambiano dati mediante servizi ed eventi, evitando scritture sulle tabelle degli altri moduli. Riusano il registro compilato con abilitazione configurabile per istanza e campagna, nel rispetto delle dipendenze. |
| Compendium e Rules Engine | Il Compendium fornisce contenuti e regole come dati. Il Rules Engine gestisce scelte, modificatori e validazione del dominio, con automatismi configurabili e correggibili dal Dungeon Master. Il Platform Core rimane indipendente dalle meccaniche di D&D. |
| Director Core | Coordina i moduli e gli output mediante revisioni di Draft, Preview e Program, scene, Cue, transizioni e azioni live. Riceve lo stato effettivo degli output dagli adapter. |

Nel modello di regia proposto, il **Draft** è persistente e modificabile. La **Preview** seleziona una revisione per i Dungeon Master autorizzati. Il **Program** è la revisione pubblicata per il suo pubblico. Modificare la bozza lascia in vigore la revisione pubblicata. Una scena può coinvolgere vari moduli e specifica quali proprietà aggiorna, mantiene o ripristina. Un cambio di audio o illuminazione può mantenere token, PF e inventario correnti. Una Cue è un’azione preparata, attivabile anche fuori da una sequenza fissa.

I Dungeon Master possono condividere bozze e usare anteprime personali, con un Program ufficiale per ciascun output. Segnalare i conflitti di revisione. Operazioni immediate quali messaggi, variazioni di PF, trasferimenti, movimento dei token e SFX possono essere Live. Ogni Dungeon Master della campagna può mandare in Program una scena intera o un singolo componente.

## Local Bridge e OBS

| Collegamento | Contratto proposto |
| --- | --- |
| Client Web e Grimoria Studio → server | HTTPS per REST e asset, Socket.IO per realtime. |
| Local Bridge → server | WSS persistente in uscita, autenticato come dispositivo, con protocollo versionato indipendente dal rilascio del server. |
| Local Bridge → OBS | OBS WebSocket 5.x via loopback, `127.0.0.1:4455` come configurazione di prova, con autenticazione. Adapter Rust candidato `obws`. |
| Browser Source OBS → server | Client web in sola lettura con credenziali dedicate, autorizzato a una campagna, a un output e al suo pubblico. |

L’installazione del Bridge viene registrata con identità propria. Il Bridge dichiara capability e stato di connessione. Il Dungeon Master autorizzato seleziona il dispositivo che serve ogni output, anche se un altro Dungeon Master usa il browser su un’altra macchina. Il server instrada solo comandi autorizzati e coerenti con le capability del dispositivo selezionato. Le credenziali OBS rimangono sul computer di OBS, idealmente nel portachiavi del sistema operativo. Il PC apre la connessione verso il server. L’accesso a OBS resta locale, senza una porta OBS da pubblicare. L’interfaccia web usa questo percorso per evitare dipendenze dalle politiche del browser per rete locale e mixed content. Il Bridge va mantenuto utilizzabile come componente Rust indipendente dal runtime di Studio, sia integrato nel desktop sia eseguibile senza interfaccia su una postazione dedicata. Identità, autenticazione e registro sono comuni agli adapter. Audio nativo, filesystem, display e altri dispositivi possono usare lo stesso modello.

La pubblicazione del Program e l’esecuzione di una transizione OBS sono esiti distinti. Il server pubblica lo stato di gioco, poi coordina i comandi verso gli output. L’adapter OBS può leggere scene, impostare Preview e Program, avviare transizioni, modificare sorgenti e livelli audio e ricevere eventi di conferma. Il controllo di registrazione e streaming rientra tra le operazioni proposte per l’adapter. Un’associazione tra scena narrativa e scena OBS è facoltativa. Un cambio manuale in OBS può aggiornare Grimoria Studio e, se configurato, attivare una scena narrativa. Correlare eventi e comandi per evitare che una conferma provochi una seconda transizione.

Il Dungeon Master vede lo stato effettivo per output, anche quando il risultato è pendente o fallito. Se OBS è chiuso, il Bridge cade o un comando fallisce, gioco e pubblicazione verso i giocatori proseguono. Tablet, OBS e dispositivi audio eseguono le transizioni in modo indipendente. Il Bridge riconnesso deve poter dichiarare il proprio stato reale. Un comando con effetto esterno già emesso richiede riconciliazione prima di un retry che potrebbe ripeterlo.

Le Browser Sources ricevono mappa, party, presentazione, audio, iniziativa, PF di entità e campi autorizzati per l’output o overlay direttamente dal server, con URL dedicati adatti al proprio output. Funzionano indipendentemente dal canale di controllo. Un output da streaming usa solo la proiezione autorizzata al suo pubblico.

Possibili integrazioni future includono Stream Deck per scene e Cue, MIDI per il mixer, proiettori e monitor secondari per output dedicati, e Home Assistant e DMX per l’illuminazione fisica. Queste possibili estensioni orientano il confine degli adapter del Bridge.

## Stack e deployment proposti

| Area | Scelta proposta |
| --- | --- |
| Web | SPA Svelte 5 e TypeScript, Vite. Player PWA con manifest e Service Worker. Zod è una proposta per future validazioni del frontend. |
| Backend e realtime | Rust, Axum, Tokio, REST, Socketioxide con `socket.io-client`, Serde e JSON versionato. |
| Persistenza | PostgreSQL con SQLx e vincoli relazionali. Per i moduli futuri sono proposti JSONB, ricerca full-text e storage per asset di dimensioni maggiori dietro un’astrazione compatibile con S3. |
| Multimedia | Web Audio API, AudioWorklet per elaborazioni personalizzate ed eventuale DSP Rust/Wasm o nativo. Distribuzione degli asset via HTTP, comandi realtime. FFmpeg e FFprobe proposti per analisi e conversione. |
| Desktop | Electron per Studio v0.1. Local Bridge Rust e Tokio e `obws` per OBS restano proposte. |
| Distribuzione | Docker Compose, backend centrale, PostgreSQL, storage persistente e reverse proxy. |

La configurazione iniziale prevede una singola istanza server modulare con PostgreSQL e reverse proxy. Le istruzioni operative sono in [Deploy](deploy.md).

La LAN è un percorso di deployment proposto per continuare a giocare senza Internet. Il nome del server deve risolversi in LAN, il certificato HTTPS deve essere attendibile dai tablet e il proxy deve inoltrare correttamente il traffico realtime e il WSS del Bridge. Asset e servizi necessari alla sessione devono essere utilizzabili in LAN. La cache della PWA può rendere disponibile l’interfaccia durante una disconnessione, mentre il gioco live richiede che l’istanza sia raggiungibile. L’accesso remoto è un’opzione compatibile con l’istanza privata a inviti.

### Avvio e aggiornamento della Player PWA

La v0.2 conserva per l’avvio offline il documento, i font, le icone e gli altri file pubblici della shell. Il service worker verifica i file di ogni build prima di offrirla. Al ritorno online il client riprende le richieste autorizzate al server.

Ogni scheda applica l’aggiornamento dal proprio pulsante. Le superfici con una bozza o un’operazione in corso espongono `data-pwa-update-blocked` finché il lavoro è salvato o annullato. Le altre schede continuano a usare i file della propria build. Il worker rimuove una vecchia cache quando le schede che la usavano hanno aggiornato o chiuso.

Il passaggio dalla v0.1 richiede di chiudere le schede e le finestre installate di Grimoria e riaprire il client. Da quel momento gli aggiornamenti sono disponibili anche nelle finestre rimaste aperte.

## Criteri di verifica e PoC desktop

| Scenario | Risultato osservabile richiesto dalla proposta |
| --- | --- |
| Bootstrap e inviti | Creazione del primo Owner, setup chiuso dopo l’inizializzazione, inviti di istanza e campagna distinti. Scadenza, revoca, ruoli e utilizzi verificati dal server anche con accettazioni concorrenti. |
| Autorità e isolamento | Un utente può avere il ruolo di Dungeon Master in una campagna e giocatore in un’altra. Le capability e la risorsa comandata governano REST e Socket.IO. Riallocare monete conserva il totale anche dopo retry. |
| Anti-spoiler | Due destinatari vedono alias o nome diversi. REST, eventi, replay, notifiche, asset e cache del pubblico escluso sono privi dei campi riservati. Ripetere dopo cambio personaggio, revoca e rientro. |
| Disconnessione | Un tablet perde rete tra due aggiornamenti durevoli, si riconnette e converge allo stato autorizzato tramite replay o snapshot. Provare anche sospensione e ritorno in foreground. |
| Regia con più Dungeon Master | Aggiornare un Draft o una Preview lascia in vigore il Program pubblicato. Due comandi incompatibili ricevono esito esplicito. Un output OBS guasto è segnalato mentre il Program arriva ai giocatori. |
| Bridge e browser source | Dal backend raggiungere il dispositivo attraverso la connessione in uscita, leggere e cambiare una scena OBS in loopback, osservare la conferma e verificare assenza di cicli. La Browser Source mostra il Program autorizzato anche con Bridge disconnesso. |
| LAN senza Internet | Aprire la PWA su tablet con TLS attendibile, usare REST e realtime, caricare asset e verificare l’eventuale Bridge con la connettività esterna indisponibile e l’istanza raggiungibile in LAN. |

Il primo [Grimoria Studio](studio.md) usa Electron 45.5.0. Il [confronto dei runtime](prova-studio.md) ha misurato Program e Monitor su due sink virtuali Linux. Electron ha instradato i due bus separatamente e WebKitGTK ha riprodotto entrambi sul sink predefinito. Il grafo, la decodifica video e una seconda finestra sono stati provati con entrambe le shell sui runner Windows e Linux. Su Windows l’operatore ha confermato all’ascolto la separazione su cuffie jack e USB con Electron. Il pacchetto v0.1 contiene il launcher e il client condiviso, con sandbox Chromium e API native limitate al launcher.

La qualifica estesa copre la latenza fino all’uscita, i [display secondari](https://github.com/ImJstNickDev/Grimoria/issues/180), la [selezione delle uscite audio fisiche in Studio](https://github.com/ImJstNickDev/Grimoria/issues/179), l’accelerazione del VTT e OBS sulle macchine di gioco. La sonda CPAL ha separato stream nativi sintetici su Linux. Il trasferimento dei bus del grafo Web Audio al motore nativo richiede una prova dedicata.

Per estendere la piattaforma restano da definire le politiche di conservazione per replay e cache di gioco, le credenziali e il protocollo degli output, i codec da supportare in produzione, il routing del motore audio definitivo e le soglie di qualifica. Usare la tabella per verificare i contratti delle prossime integrazioni e aggiornare qui le scelte confermate.

## Runtime delle esperienze narrative

Il server compila la revisione del grafo e conserva in PostgreSQL istanze, attivazioni e ricevute. Il Block Editor e il futuro Node Editor condividono il registro e il formato versionato. I comandi usano i punti di ingresso dei rispettivi domini per pubblicare, controllare Live, richiedere tiri e assegnare Ispirazione. La proiezione per personaggio è calcolata prima della consegna. [Contratto del runtime e degli editor](narrative-engine.md)
