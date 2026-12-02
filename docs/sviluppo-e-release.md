# Sviluppo, release e deploy

## Repository

| Ambito | Collocazione di lavoro | Contenuti |
| --- | --- | --- |
| Sistema | Monorepo pubblico [ImJstNickDev/Grimoria](https://github.com/ImJstNickDev/Grimoria). | Server, frontend condiviso, PWA, DM Studio per Windows/Linux, Local Bridge, contratti del protocollo e dei pack, CI, packaging e Compose. |
| Manuali | Repository Git locale indipendente, con accesso privato e senza remote. | Materiali sorgente dei libri, mapping, procedure specifiche di importazione, pack generati per il tavolo. |

Tenere insieme DM Studio e server permette di aggiornare con una PR entrambi i lati dello stesso protocollo e compilare separatamente i rispettivi artefatti. La build pubblica usa il formato comune e fixture sintetiche. Un'installazione di gioco importa separatamente i pack privati. Il clone e la CI pubblica devono funzionare senza checkout o credenziali del repository dei manuali. La configurazione proposta tiene i due repository affiancati e indipendenti, senza submodule. Il repository dei manuali risiede solo sul sistema locale.

## Flusso di sviluppo

1. Tracciare ogni intervento (feature, bug, miglioramento, implementazione, manutenzione) in una issue. Nel ciclo v0.5.x il backlog non selezionato resta nella milestone pool non versionata e porta la label `cycle:v0.5`; quando Nico seleziona la prossima release, spostare soltanto le issue approvate nella milestone numerica (`v0.5.0`, `v0.5.1` ecc.) prima dell’implementazione/chiusura. Non preassegnare le patch future. Vedi [Session Cycle](session-cycle-v05.md). Per le altre versioni valgono le convenzioni esistenti.
2. Lavorare tramite Git e GitHub CLI. Ogni modifica che risolve una o più issue passa da una PR verso `main`. Collegare esplicitamente le issue risolte dalla PR; ad esempio `Closes #42` nel corpo della PR.
3. Pubblicare una versione solo quando il lavoro di tutte le issue della sua milestone numerica è completato e integrato. La milestone pool non è una versione pubblicabile e non deve avere un titolo interpretato come SemVer dal gate; `v0.5` e `v0.5.0` sarebbero equivalenti. Non chiudere issue del pool senza selezione della release.
4. Al completamento della milestone e dei controlli, avviare automaticamente la release. Le release pubblicate sono immutabili.

Su `main` il controllo obbligatorio `Fondamenta` verifica Rust, PostgreSQL, frontend e immagine OCI. Il controllo `Contratto PR` consulta le issue che GitHub chiuderà al merge. Richiede almeno una issue di Grimoria e una milestone per ciascuna. Se si assegna una milestone dopo un controllo fallito, rieseguire il job sulla PR.

Per ciascun manuale si apre una issue pubblica con identificatore, obiettivo e criteri verificabili su dati sintetici. Mapping, fonti ed evidenza dettagliata della verifica sono registrati nel Git locale dei manuali. La PR pubblica può riferire esito e copertura con un test sintetico o un breve resoconto pubblico. Le note locali indicano il numero della issue corrispondente.

## Artefatti della versione

| Destinazione | Artefatto | Criterio di completamento |
| --- | --- | --- |
| GitHub Releases | Distribuzione eseguibile di DM Studio per Windows e Linux | Entrambi gli artefatti appartengono alla versione pubblicata. Attivare l'immutabilità di tag e allegati. |
| GitHub Container Registry | Immagine pubblica `ghcr.io/imjstnickdev/grimoria` | Tag di versione stabile e alias mobile `latest`, scaricabili anonimamente. |
| Deploy di produzione | `compose.yaml` | Usa `image:` con `latest` di default e accetta un tag di versione esplicito. Nessuna compilazione del progetto sull'host. |

Il workflow `Release` verifica la chiusura delle issue tramite PR integrate in `main`, identifica il commit della versione e ne controlla la CI. Da quel commit costruisce i pacchetti Studio e l’immagine OCI per Linux x86-64. Pubblica la versione su GHCR e verifica gli allegati prima di rendere definitiva la release GitHub. Promuove `latest` dopo la pubblicazione. [Configurazione e ripresa di una pubblicazione](pubblicazione.md).

Il tag di versione (ad esempio `0.1.0`) identifica la build rilasciata. Una correzione produce una nuova versione. `latest` segue l'ultima release stabile. Il Compose di produzione usa i tag direttamente. La pubblicazione aggiorna GHCR. Per applicare un aggiornamento a un host già in esecuzione il flusso previsto è `docker compose pull` seguito da `docker compose up -d`. L'eventuale aggiornamento automatico dell'host è una decisione separata.

## Topologia Docker di produzione

- La rete `prod-frontend` esiste già sull'host ed è dichiarata con `external: true` nel Compose.
- Il servizio `grimoria` partecipa a `prod-frontend` e alla rete interna `backend`. Il proxy dell'host raggiunge il servizio all'indirizzo `http://grimoria:8080`.
- PostgreSQL 18 e il servizio di migrazione usano soltanto `backend`. PostgreSQL conserva i dati in un volume Docker e le sue porte restano interne. Il Compose attende il completamento delle migrazioni prima di avviare Grimoria.

La [procedura di deploy](deploy.md) descrive installazione, aggiornamento e verifica locale dell'immagine.

## Convenzioni di versione e decisioni operative

- Usare una versione comune per server e Studio. La prima release stabile è pubblicata con il tag Git `v0.1.0` e il tag immagine `0.1.0` nel package pubblico `ghcr.io/imjstnickdev/grimoria`.
- GitHub Actions pubblica il package usando il proprio `GITHUB_TOKEN` con `packages: write` nel job di pubblicazione. Al primo rilascio verificare che un host senza login possa scaricarlo. La CI di Studio costruisce un installer Windows x86-64 e un AppImage Linux x86-64 e avvia i pacchetti su runner dedicati.
- Definire come ricostruire un'istanza: backup e ripristino coordinati di database, asset e pack privati, inclusi i riferimenti alle versioni usate dalle campagne.
