# Deploy di Grimoria

Il Compose usa `ghcr.io/imjstnickdev/grimoria:latest`. Il proxy dell'host raggiunge il servizio `grimoria` sulla porta `8080` attraverso la rete Docker esterna `prod-frontend`. PostgreSQL e il servizio di migrazione usano la rete interna del progetto. PostgreSQL conserva i dati nel volume `postgres-data`. Dalla v0.5.4 i video persistono nel volume `media-data`.

## Prima installazione

L'immagine pubblicata su GHCR è per Linux amd64 (x86-64). Per compilare l'immagine in locale su una piattaforma per cui sono disponibili le immagini base del Dockerfile, seguire [Build e verifica OCI](#build-e-verifica-oci).

Configurare sul proxy un’origine HTTPS attendibile dai browser, da Studio e dai tablet del gruppo. Il proxy termina TLS e inoltra a `http://grimoria:8080` sulla rete esterna, preservando l’header `Host`, il percorso delle richieste e l’upgrade WebSocket su `/socket.io/`. Le richieste di polling Socket.IO usano lo stesso percorso. In LAN il nome del server deve risolversi sui tablet e il suo certificato deve essere attendibile dai dispositivi.

Se il proxy limita il corpo delle richieste, riservare almeno 8 MiB per gli allegati di campagna fino a 5 MiB. Per le route di importazione dei manuali consentire almeno 44 MiB per un archivio ZIP da 32 MiB codificato in Base64. Per i video applicare [i limiti e le impostazioni del proxy dedicati](media.md#configurazione).

```sh
docker network inspect prod-frontend
```

Dalla cartella che contiene `compose.yaml`, creare un file `.env` privato con `GRIMORIA_DB_PASSWORD`. Per generare il file su una nuova installazione:

```sh
(umask 077 && set -C && password=$(openssl rand -hex 32) &&
  printf 'GRIMORIA_DB_PASSWORD=%s\n' "$password" > .env)
```

Per usare una password già assegnata, inserirla come valore letterale tra apici singoli nel file `.env`. Per rappresentare un apostrofo nella password, scrivere `\'` come in questo esempio per la password `Audit'word`.

```dotenv
GRIMORIA_DB_PASSWORD='Audit\'word'
```

Compose passa il valore letterale a PostgreSQL, al servizio di migrazione e a Grimoria tramite l'ambiente. Il valore di `DATABASE_URL` contiene host, utente e database. La password viaggia in `PGPASSWORD` e non richiede la codifica dei caratteri riservati in una URL.

Si può fissare l’origine pubblica attesa in `.env` usando solo schema, host ed eventuale porta.

```dotenv
GRIMORIA_PUBLIC_ORIGIN=https://grimoria.example
```

Il valore deve corrispondere all’origine aperta nel browser. In assenza di configurazione Grimoria usa HTTPS e l’header `Host` per validare l’origine. Impostare un’origine HTTP solo per lo sviluppo in loopback. Il cookie di sessione in produzione richiede HTTPS.

Per usare un tag stabile o un registro diverso, aggiungere a `.env` il riferimento completo all'immagine desiderata:

```dotenv
GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.4.5
```

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Il servizio `migrate` esegue il comando `grimoria-server migrate` quando PostgreSQL è pronto. Il server parte dopo che il comando è terminato con codice 0. La diagnostica è disponibile su `/health/live`, `/health/ready` e `/api/v1/status`. Ripetere `pull` e `up -d --wait` per applicare un aggiornamento dell'immagine selezionata.

## Primo accesso e inviti

Dopo l’avvio, generare il token di configurazione sul server Compose.

```sh
docker compose exec grimoria grimoria-server setup-token
```

Aprire l’origine HTTPS dell’istanza e andare a **Configura Grimoria**. Inserire il token e premere **Continua**. Nella schermata successiva scegliere le credenziali, confermare la password e creare l’account Owner. Il server verifica e consuma il token al momento della creazione. Trattare il token come una credenziale. Prima del setup, il comando può generarne uno nuovo e invalida quello precedente.

Dal pannello di amministrazione l’Owner può generare inviti di istanza con scadenza e numero di utilizzi. Dopo aver creato il proprio account, chi riceve un invito di campagna può accettarlo per entrare nel ruolo assegnato. Il Dungeon Master gestisce i membri della campagna e apre la sessione live dai controlli della campagna.

## Installare i manuali

Dopo l’accesso, l’Owner apre **Manuali** e seleziona o trascina uno o più file JSON o ZIP. Con **Importa e attiva**, Grimoria verifica l’intero gruppo e risolve le dipendenze tra i manuali selezionati. Se tutti i file sono validi, attiva insieme tutte le release del gruppo. Per un singolo file l’Owner può anche usare **Verifica pacchetto** per consultare l’anteprima e poi **Installa release**.

La prima barra indica quanti byte sono stati caricati. Al termine dell’upload il server prende in carico l’attivazione e la seconda barra mostra i manuali elaborati. Se ricarichi la pagina durante l’attivazione, riapri **Manuali** nella stessa scheda del browser per ritrovare lo stato del gruppo. Se manca una dipendenza, il rapporto indica il manuale e la versione da includere.

Il Dungeon Master apre il **Compendium** della campagna e sceglie quali release rendere disponibili in quella campagna. I personaggi che conservano un riferimento a una revisione precedente continuano a usarla. Pack installati, lock, bozze homebrew e concessioni di visibilità risiedono nel volume PostgreSQL.

Per validare un file locale con la stessa versione del server si può usare la CLI contenuta nell’immagine. Il volume di questo comando rende disponibile un solo file e il processo funziona offline.

```sh
docker run --rm --network none --user "$(id -u):$(id -g)" \
  --mount "type=bind,src=$PWD/manuale.zip,dst=/manuale.zip,readonly" \
  --entrypoint grimoria-compendium ghcr.io/imjstnickdev/grimoria:0.4.5 validate /manuale.zip
```

Per verificare pacchetti che richiedono altre release, fornire alla CLI anche il file delle dipendenze esatte. Formato e comandi di conversione sono nel [contratto di importazione](../contracts/compendium/import.md).

## Cache e aggiornamenti

Per installare la Player PWA, aprire l’istanza sul tablet con un browser compatibile e seguire il comando di installazione o l’indicazione per aggiungerla alla schermata Home. La PWA rende disponibile offline la shell pubblica. I dati della campagna, gli allegati e le notifiche richiedono una sessione autorizzata e il collegamento al server.

Il proxy deve rispettare `Cache-Control: no-store` per le API e gli allegati autorizzati. Lasciare che Grimoria gestisca gli header anche per HTML, manifest e service worker.

Prima di aggiornare dalla v0.3.0 alla v0.4.0, salvare una copia del database. Eseguire il comando sullo stack ancora alla versione precedente. Il dump comprende account, campagne e storico delle migrazioni.

```sh
umask 077
backup=$(mktemp ./grimoria-prima-v0.4-XXXXXXXX.dump)
docker compose exec -T db pg_dump -U grimoria -d grimoria -Fc > "$backup" &&
  docker compose exec -T db pg_restore --list < "$backup" > /dev/null
```

Dopo un backup riuscito, applicare `docker compose pull` e `docker compose up -d --wait`. Il migratore conserva il volume e aggiunge le tabelle per bozze, schede e avanzamenti. Il server v0.3.0 richiede lo schema della propria versione. Per tornare alla v0.3.0, usare un database ripristinato dal backup precedente su un volume separato, tenendo disponibile il volume aggiornato.

### Controllo di pubblicazione di Rules Parity

Per la v0.5.11 il release manager verifica la qualifica privata sul commit candidato, conserva il lock e confronta i digest delle due esecuzioni indipendenti dell’audit. Il commit include la proiezione pubblica in `contracts/rules/coverage-v0511.aggregate.json`. La pipeline legge la variabile di repository `GRIMORIA_V0511_PARITY` solo dopo che questi riscontri sono disponibili.

| Campo dell’attestazione JSON | Valore verificato |
| --- | --- |
| `schemaVersion`, `tag`, `candidateSha` | Intero 1, `v0.5.11`, SHA Git completo del candidato |
| `aggregateSha256`, `lockSha256` | SHA-256 del file aggregato nel commit e dell’elenco canonico degli archivi verificati, rispettivamente |
| `audit.candidateSha`, `audit.lockSha256` | Commit e lock sui quali sono stati eseguiti i due audit |
| `audit.reportSha256`, `audit.replaySha256` | Digest del rapporto di ciascuna esecuzione |
| `qualification.candidateSha`, `qualification.lockSha256` | Commit e lock sottoposti a qualifica |
| `qualification.binarySha256` | Digest del binario effettivamente esercitato |
| `qualification.evidenceSha256`, `audit.evidenceSha256` | Digest comune del fascicolo di prove usato anche per l’audit |

Il gate legge l’aggregato dal commit indicato, controlla il perimetro dei quattordici archivi, il riesame delle voci, il raccordo storico, i conteggi e le prove L4. Per il registro storico confronta le decisioni sulle 51 voci con il dettaglio dei singoli comportamenti. Una lacuna di fonte, una prova di esecuzione mancante o una regressione in quel dettaglio mantiene aperta la qualifica. Un candidato di sviluppo con denominatore sconosciuto resta nella milestone aperta. Il fascicolo, gli ZIP dei manuali e la dashboard popolata restano locali. [Implementazione del gate](../scripts/release_gate.py)

### Aggiornamento dalla v0.5.9 per Magic & Conditions

Prima dell’aggiornamento ferma le scritture e salva insieme database PostgreSQL, volume `media-data`, configurazione Compose e indici dei pack privati. Verifica che il dump sia leggibile con `pg_restore --list` e che i file del volume corrispondano al backup. Per provare l’aggiornamento, ripristina una copia su volumi separati. [Backup e ripristino](media.md#backup-e-ripristino)

Dopo la pubblicazione, fissa `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.10` in `.env`. Esegui `docker compose pull` e `docker compose up -d --wait`. Controlla l’uscita di `migrate`, `/health/ready` e la versione su `/api/v1/status`. Riapri schede, risorse, inventari, vecchi effetti, incontri, asset ed esecuzioni narrative. Le concentrazioni annotate in precedenza conservano la loro annotazione. I nuovi lanci generano il collegamento operativo.

Verifica i digest dei nuovi ZIP privati contro il loro indice. L’Owner importa insieme archivi e dipendenze. Il Dungeon Master aggiorna il lock della campagna, poi verifica l’anteprima sulle singole schede prima di autorizzarne la migrazione. Conserva gli archivi precedenti per i riferimenti ancora acquisiti. Per un ripristino usa la versione v0.5.9 insieme al backup congiunto su volumi separati. [Procedura di importazione](../contracts/compendium/import.md)

### Aggiornare alla v0.5.9

Ferma il servizio applicativo. Conserva la configurazione Compose e un backup congiunto del database e di `media-data`. Verifica il dump con `pg_restore --list` e la leggibilità dei media. Conserva anche gli indici, i digest e gli ZIP distribuiti dei manuali privati. [Backup e ripristino](media.md#backup-e-ripristino)

Imposta `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.9` nel file `.env` del deploy e avvia l’aggiornamento dalla directory di Compose.

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
docker compose logs migrate
```

Verifica l’uscita 0 di `migrate`, lo stato su `/health/ready` e la versione su `/api/v1/status`. Riapri una scheda con effetti e risorse esistenti, un incontro e un’esecuzione narrativa. Le schede mantengono le revisioni acquisite. Per ripristinare il sistema precedente, usa la v0.5.8 con il backup congiunto su volumi separati.

Dopo l’aggiornamento del server, l’Owner può installare gli ZIP privati verificati in **Manuali**. Carica insieme gli archivi e le dipendenze esatte del nuovo indice. Il Dungeon Master sceglie le release disponibili nella campagna. Per aggiornare una scheda esistente apri l’anteprima di migrazione, confronta le revisioni e applica soltanto le sostituzioni autorizzate. Una capacità attiva con definizione incompatibile deve essere terminata prima della sostituzione. [Contratto di importazione](../contracts/compendium/import.md)

Se il Compendium segnala vecchie release Homebrew nel namespace riservato `official.*`, verifica le origini nella singola campagna interessata. [Verifica delle origini Homebrew](semantic-tags.md#categorie-del-pack)

### Aggiornare alla v0.5.8

Ferma il servizio applicativo e salva insieme dump PostgreSQL, volume `media-data` e configurazione Compose. Conserva una copia verificata del backup v0.5.7. [Procedura di backup e ripristino](media.md#backup-e-ripristino)

Imposta `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.8` in `.env`. Dalla directory di Compose esegui

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
docker compose logs migrate
```

Verifica l’uscita 0 di `migrate`, lo stato su `/health/ready` e la versione su `/api/v1/status`. Riapri una scheda con inventario ed effetti precedenti e verifica l’accesso alla Libreria incontri come Dungeon Master. Combat usa PostgreSQL e i volumi esistenti. Per ripristinare la v0.5.7 usa la sua immagine e il backup congiunto su volumi separati.

### Aggiornare alla v0.5.7

Ferma il server applicativo e conserva dump PostgreSQL, volume `media-data` e configurazione Compose nello stesso backup. Imposta `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.7` nel file `.env`. [Procedura di backup e ripristino](media.md#backup-e-ripristino)

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Verifica l’uscita 0 di `migrate`, la versione in `/api/v1/status` e l’apertura di una scheda in Inventario. Controlla borsa e cariche delle istanze precedenti. Il migratore mantiene i volumi esistenti. Per ripristinare la v0.5.6 usa il suo tag e ripristina il backup congiunto su volumi separati.

### Aggiornare alla v0.5.6

Fermare il servizio e conservare insieme il dump di PostgreSQL, il volume `media-data` e la configurazione Compose seguendo la [procedura di backup e ripristino](media.md#backup-e-ripristino). Impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.6` nel file `.env` del progetto.

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Controllare che `migrate` termini con codice 0 e che `/api/v1/status` riporti la v0.5.6. I dati editoriali e le tracce usano campi JSON opzionali nello schema 42. I volumi e la configurazione della v0.5.5 restano compatibili. Da Libreria aprire un’esperienza precedente, passare a Nodi e salvare la disposizione. Dal monitor si può riprendere una richiesta pendente. Per tornare alla v0.5.5, ripristinare il backup congiunto precedente in un progetto separato con il tag `0.5.5`.

### Aggiornare alla v0.5.5

Fermare il servizio e salvare PostgreSQL e il volume `media-data` nello stesso punto di ripristino, seguendo la [procedura di backup e ripristino dei media](media.md#backup-e-ripristino). Conservare la configurazione Compose. Impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.5` nell’ambiente del progetto, quindi eseguire:

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a migrate
```

La migrazione 0042 aggiunge esecuzioni narrative, attese e collegamenti alle operazioni di dominio in PostgreSQL. Il volume dei video e le impostazioni dello streaming continuano a usare i percorsi della v0.5.4. Dopo l’aggiornamento accedere con un personaggio che dispone già di un documento o di una sequenza e riaprire quel contenuto. Controllare dal monitor le attese attive dopo un riavvio.

### Aggiornare alla v0.5.4

Prima di aggiornare dalla v0.5.3, fermare il servizio `grimoria` e salvare un dump di PostgreSQL insieme alla configurazione del deploy. Verificare che il dump sia leggibile con `pg_restore --list`. Aggiornare il file Compose del deploy alla versione v0.5.4, che aggiunge il volume nominato `media-data`. Con un tag fisso impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.4`.

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Controllare l'uscita a zero di `migrate`, lo stato `healthy` di `db` e `grimoria` e la versione restituita da `/api/v1/status`. La migrazione conserva riferimenti, autorizzazioni e byte degli allegati esistenti in PostgreSQL. Aprire un allegato già presente e verificare caricamento e anteprima di un video privato. Verificare dal dispositivo di un destinatario che la barra del video possa raggiungere un punto successivo al primo segmento scaricato.

Da questo momento salvare e ripristinare insieme PostgreSQL e il volume dei media. Per tornare alla v0.5.3 usare l'immagine precedente e il dump preso prima della migrazione in un progetto separato. Conservare il progetto v0.5.4 con entrambi i volumi. [Backup, ripristino e configurazione del volume](media.md#backup-e-ripristino)

### Aggiornare alla v0.5.3

Dalla v0.5.2, verificare il dump PostgreSQL e conservare configurazione e pack privati. Impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.3` in `.env`. Dalla directory di Compose eseguire:

```sh
docker compose pull
docker compose up -d --wait
docker compose logs migrate
```

Verificare `/health/ready` e la versione in `/api/v1/status`. Le migrazioni preservano le notifiche delle sessioni precedenti con il pubblico originale. Entrare come Dungeon Master, salvare una bozza in RTDungeon e verificarne la presenza in Libreria. Per ripristinare lo stato precedente usare insieme il dump e l’immagine v0.5.2 su un volume separato.

### Aggiornare alla v0.5.2

Da v0.5.1 conservare un backup verificato di PostgreSQL, della configurazione e dei pack privati. Per fissare la versione impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.2` in `.env`. Dalla directory di Compose eseguire:

```sh
docker compose pull
docker compose up -d --wait
docker compose logs migrate
```

Controllare la disponibilità su `/health/ready` e la versione su `/api/v1/status`. Aprire una scheda con ritratto già caricato e verificare il ritaglio in Profilo. Per il ripristino usare insieme il backup precedente e la corrispondente versione dell’immagine.

## Aggiornare alla v0.4.1

Prima di aggiornare un’istanza v0.4.0, eseguire il backup e il controllo del dump descritti sopra sullo stack ancora in funzione. Se `GRIMORIA_IMAGE` è fissata in `.env`, aggiornare il riferimento a `ghcr.io/imjstnickdev/grimoria:0.4.1` dopo il backup. Eseguire `docker compose pull`, `docker compose up -d --wait` e `docker compose ps -a`. Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano `healthy`. Per ripristinare la v0.4.0, usare l’immagine corrispondente e il backup precedente su un volume separato.

L’aggiornamento dell’applicazione può essere fatto mantenendo i manuali e le selezioni di campagna già in uso. Per adottare scelte o dotazioni aggiunte in una nuova release di un manuale, l’Owner valida e installa lo ZIP dal proprio archivio privato. Il Dungeon Master attiva poi la nuova release nel **Compendium** della campagna. Tenere i file ZIP e i relativi percorsi nell’archivio privato del gruppo. Le schede che puntano a revisioni precedenti continuano a usarle. Il Dungeon Master può aprire il confronto dalla scheda e confermare la migrazione dei riferimenti interessati.

### Aggiornare alla v0.4.2

Prima di aggiornare un’istanza v0.4.1, eseguire il backup e verificare il dump con i comandi riportati sopra. Se `GRIMORIA_IMAGE` è fissata in `.env`, aggiornare il riferimento a `ghcr.io/imjstnickdev/grimoria:0.4.2` dopo il backup. Eseguire `docker compose pull`, `docker compose up -d --wait` e `docker compose ps -a`. Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano `healthy`. Per ripristinare la v0.4.1, avviare l’immagine corrispondente con il backup precedente ripristinato su un volume separato.

Riaprire una bozza guidata in corso e una scheda confermata per controllare le scelte salvate e il profilo. Le scelte di sottoclasse si ritrovano nella tappa **Sottoclasse**, dopo **Classe**. L’aggiornamento dell’applicazione preserva i riferimenti alle release dei manuali. Per adottare una release di contenuto seguire la procedura del Compendium descritta sopra. Se una classe usa ancora un manuale ritirato dalla campagna, i privilegi già acquisiti restano consultabili. Per acquisire quelli del prossimo livello dalla nuova release, il Dungeon Master apre **Revisioni dei manuali → Rivedi aggiornamenti** sulla scheda, seleziona le release, calcola le differenze e applica i riferimenti desiderati prima di riprendere l’avanzamento.

### Aggiornare alla v0.4.3

Eseguire e verificare il dump con i comandi riportati sopra mentre è ancora in funzione la v0.4.2. Se `GRIMORIA_IMAGE` è fissata in `.env`, aggiornare il riferimento a `ghcr.io/imjstnickdev/grimoria:0.4.3` dopo il backup. Eseguire `docker compose pull`, `docker compose up -d --wait` e `docker compose ps -a`. Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano `healthy`. Per tornare alla v0.4.2, ripristinare il dump precedente in un volume PostgreSQL separato e avviare lo stack con `ghcr.io/imjstnickdev/grimoria:0.4.2`, conservando il volume aggiornato.

Riaprire una bozza salvata e una scheda confermata per verificare le scelte e i riferimenti alle release dei manuali. Per installare più manuali, usare **Importa e attiva** come descritto in [Installare i manuali](#installare-i-manuali).

### Aggiornare alla v0.4.4

Eseguire e verificare il dump riportato sopra con lo stack ancora alla v0.4.3. Se `GRIMORIA_IMAGE` è fissata in `.env`, aggiornare il riferimento a `ghcr.io/imjstnickdev/grimoria:0.4.4` dopo il backup. Eseguire `docker compose pull`, `docker compose up -d --wait` e `docker compose ps -a`. Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano `healthy`.

Riaprire una bozza del Character Builder ed esaminare la tappa, le scelte salvate e i riferimenti ai manuali. Per ripristinare la v0.4.3, avviare l’immagine corrispondente con il dump precedente ripristinato su un volume separato.

### Aggiornare alla v0.4.5

Per passare dalla v0.4.4, il Compose con `latest` può usare direttamente `docker compose pull` e `docker compose up -d --wait`. Chi fissa la versione in `.env` può usare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.4.5`. La patch usa lo stesso schema del database e legge i manuali già installati. Riaprire una bozza per provare il selettore di livello.

### Aggiornare alla v0.4.6

Eseguire e verificare il dump riportato sopra con lo stack ancora alla v0.4.5. Se `GRIMORIA_IMAGE` è fissata in `.env`, aggiornare il riferimento a `ghcr.io/imjstnickdev/grimoria:0.4.6` dopo il backup. Eseguire `docker compose pull`, `docker compose up -d --wait` e `docker compose ps -a`. Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano `healthy`.

La migrazione 0025 aggiunge alle bozze il campo facoltativo per le tappe raggiunte. Quando riapre una bozza precedente, il Builder ricostruisce le tappe raggiunte dalla tappa salvata o dalle scelte. Le release dei manuali già installate restano utilizzabili. Per ripristinare la v0.4.5, avviare l’immagine corrispondente con il dump precedente ripristinato su un volume separato.

Riaprire l’istanza nel browser o nella PWA e provare il tema e la densità nelle impostazioni personali. Il tema è locale all’origine del sito. La densità segue l’account e gli eventuali valori di campagna e istanza. Riaprire una bozza guidata per verificare la tappa salvata e la navigazione dello stepper. Per il nuovo launcher offline, aggiornare anche il pacchetto di Studio della propria piattaforma. [Design system Arcane Editorial](design-system.md) · [Aggiornare Grimoria Studio](studio.md#pacchetti-e-verifica)

### Aggiornare alla v0.5.0

Con la v0.4.6 in esecuzione, eseguire il backup e verificarne il ripristino come descritto sopra. Chi usa un tag fisso può impostare `GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.5.0` nel proprio `.env`. Con `latest` basta aggiornare lo stack.

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Verificare che `migrate` sia terminato con codice 0 e che `db` e `grimoria` siano sani. Aprire una scheda con il suo proprietario e controllare i PF e i riferimenti ai manuali. Lo storico di gioco inizia con le operazioni registrate dalla v0.5.0. Fuori sessione il Dungeon Master può correggere la scheda. Le modifiche di gioco dei giocatori fuori sessione richiedono l’abilitazione nelle impostazioni della campagna.

I PF e le revisioni delle schede esistenti vengono conservati. La migrazione conserva le vecchie rivelazioni del nome con il relativo autore. Gli altri giocatori vedono le divulgazioni del proprietario quando è possibile verificare a quale personaggio e partecipazione erano rivolte. Se un destinatario precedente non vede più il nome, il proprietario può divulgarlo di nuovo dal profilo. Le divulgazioni fatte in passato dal Dungeon Master restano registrate.

Per tornare alla v0.4.6, ripristinare il backup precedente in un volume separato e avviare lo stack con il tag `0.4.6`.

## Riavvio

Per riavviare solo il server con lo schema già aggiornato, usare `docker compose restart grimoria`. Per riavviare tutto lo stack, usare `docker compose restart` con un'immagine che include i tentativi di connessione del migratore. Con l'immagine `0.1.0`, o se PostgreSQL impiega più tempo a tornare disponibile, usare `docker compose stop` seguito da `docker compose up -d --wait` per rispettare health check e dipendenze.

Il codice corrente del migratore riprova la connessione per un massimo di 10 secondi se PostgreSQL è temporaneamente indisponibile durante un riavvio. Credenziali errate, database inesistente ed errori nelle migrazioni causano il fallimento del comando. Verificare con `docker compose ps -a` che `db` e `grimoria` siano `healthy` e che `migrate` sia terminato con codice 0.

## Build e verifica OCI

Dalla radice del repository pubblico, con Docker Compose, Bash e `jq` disponibili:

```sh
version=0.0.0-dev
revision=$(git rev-parse HEAD)
docker build --build-arg VERSION="$version" --build-arg REVISION="$revision" -t grimoria:local .
scripts/test-container.sh grimoria:local "$version" "$revision"
```

La build include il bundle web e dichiara origine, versione e commit nelle etichette OCI. Lo smoke test avvia uno stack temporaneo e verifica bundle, risposte HTTP, metadati di versione, reti Docker, storico delle migrazioni e bootstrap dell’Owner. Prova la persistenza dei dati e della sessione dopo il riavvio. Usa nomi distinti per progetto, volume e rete esterna e rimuove le risorse della prova al termine.
