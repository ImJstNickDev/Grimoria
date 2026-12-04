# Media narrativi

Libreria e Diretta usano gli UUID del servizio `campaign-assets`. Gli allegati piccoli e precedenti alla v0.5.4 rimangono in PostgreSQL con gli stessi riferimenti. Il server conserva nel database nome, formato, durata e dimensione con il pubblico privato del video. Il volume locale contiene i byte identificati dallo stesso UUID. Questa scelta consente al server di leggere e trasmettere direttamente l'intervallo richiesto, mantenendo commit, revisioni e autorizzazioni su PostgreSQL.

## Configurazione

| Impostazione | Predefinito | Significato |
| --- | ---: | --- |
| `GRIMORIA_MEDIA_FILE_MIB` | 256 | Limite per video. Accetta da 1 a 1024 MiB. |
| `GRIMORIA_MEDIA_QUOTA_MIB` | 8192 | Quota complessiva dei video validati per istanza. Parte dal limite per singolo video e arriva a 1 TiB. |
| `GRIMORIA_MEDIA_UPLOADS` | 2 | Trasferimenti e validazioni concorrenti per processo. Accetta da 1 a 8. |
| `GRIMORIA_MEDIA_DIR` | `/var/lib/grimoria/media` nel container | Volume esterno all'albero degli asset pubblici. Con installazione nativa configurare un percorso persistente riservato all'utente del server e installare `ffprobe`. |

I valori predefiniti lasciano spazio per più clip della dimensione provata nel banco di misura, con due caricamenti simultanei e circa 70 clip da 116 MiB entro la quota. Il server integra la quota con lo spazio effettivo del filesystem. Riserva un margine di 256 MiB e usa un margine aggiuntivo proporzionale agli upload simultanei. I file in lavorazione possono occupare fino alla dimensione massima per file moltiplicata per i trasferimenti simultanei. I limiti dei video si consultano dalla Libreria e dal pannello Allegati. Immagini, PDF e testo usano il caricamento esistente.

Sul reverse proxy, per `PUT /api/v1/campaigns/{campaign}/assets/video` configurare un limite corpo pari almeno al massimo video effettivo. Disattivare il buffering integrale della richiesta per quella route. Inoltrare la risposta durante lo streaming e conservare gli header Range e Content-Range. Lasciare un margine sul timeout del proxy per trasferimento e validazione. Configurare il servizio e il volume su un solo host e associare un volume dei media a un unico database. Solo l'utente del servizio, UID/GID 65532 nel container, deve accedere in scrittura al volume. Rispettare `Cache-Control: private, no-store` ed escludere le route degli asset da ogni cache del proxy.

## Trasferimento e autorizzazione

Il browser trasmette il file come corpo HTTP binario e mostra l'avanzamento dei byte. Dopo il trasferimento mostra lo stato di validazione fino alla risposta del server. Il Dungeon Master può annullare il trasferimento e riprovare dall'inizio. Il server verifica sessione, campagna e ruolo prima di accettare byte e li verifica ancora al commit.

Il server identifica il contenitore, i codec, i parametri video, la durata, il numero di tracce e la presenza di pacchetti video. Accetta MP4 con H.264 e audio AAC facoltativo, oppure WebM con VP8 o VP9 e audio Opus o Vorbis facoltativo. Limita la risoluzione a 1920 × 1080 in orizzontale o 1080 × 1920 in verticale, il colore a YUV 4:2:0 a 8 bit e la durata a 30 minuti. Il controllo usa un campione di demux e metadati determinati da `ffprobe`. Formati e client effettivamente verificati sono riportati nella qualifica integrata. Un export MP4 con l'indice all'inizio (`faststart`) facilita la preparazione sui client con banda ridotta.

Il trasferimento ha un tetto di 30 minuti e scade dopo 30 secondi senza dati. Il processo di validazione ha 15 secondi, un massimo di 64 MiB per allocazione del validatore, un output di 64 KiB e accesso ai file locali attraverso il demuxer scelto dal server. Terminato il controllo, il server rinomina atomicamente il file sullo stesso volume e sincronizza il file e la directory prima del commit PostgreSQL. I file temporanei hanno il suffisso `.part` e i video confermati `.media`. L'interruzione rimuove il temporaneo e il controllo periodico, ogni 15 minuti, raccoglie temporanei e orfani di oltre due ore. Il controllo verifica la presenza della riga PostgreSQL dei file confermati prima di rimuoverli. Una bozza, revisione o conversazione che referenzia un asset ne impedisce l'eliminazione.

Quando il server conferma un nuovo file, l’outbox invia `assets.created` al pubblico autorizzato dell’asset. Le postazioni interessate rileggono l’elenco e possono proseguire un proprio caricamento. Le modifiche dei permessi e le rimozioni richiedono la verifica completa della proiezione.

Ogni GET o HEAD ripete la verifica sulla proiezione autorizzata. I video supportano risposte 200, intervalli singoli 206 e 416 per intervalli non validi o non soddisfacibili. Metadati, stato di caricamento e durata delle bozze sono privati. Una pubblicazione concede l'accesso ai suoi destinatari secondo il modello narrativo di RTDungeon. Una revoca lascia attive le concessioni indipendenti allo stesso asset. Le risposte private usano `no-store`, compresi gli intervalli, e i file rimangono fuori dalla cache del service worker. Lo streaming usa blocchi fino a 64 KiB e la chiusura della risposta interrompe la lettura del file.

## Backup e ripristino

Per ottenere un punto di ripristino coerente fermare il servizio e salvare il database e il volume nella stessa finestra di manutenzione. Salvare anche il file Compose e la configurazione.

```sh
docker compose stop grimoria
docker compose exec -T db pg_dump -U grimoria -d grimoria -Fc > grimoria.dump
docker compose exec -T db pg_restore --list < grimoria.dump > /dev/null
docker compose run --rm --no-deps -T --user 0 --entrypoint tar grimoria \
  -C /var/lib/grimoria/media -cf - . > media.tar
tar -tf media.tar > /dev/null
sha256sum grimoria.dump media.tar > grimoria.sha256
docker compose up -d --wait
```

Provare il ripristino in un progetto separato con volumi vuoti, la stessa versione di Grimoria e la configurazione di rete del nuovo progetto. Avviare PostgreSQL, ripristinare il dump e poi il volume dei media. Tar preserva l'UID/GID numerico del servizio. Dopo l'avvio, verificare un download completo confrontando SHA-256 con un file del backup e un intervallo HTTP con un account autorizzato.

```sh
sha256sum -c grimoria.sha256
docker compose up -d --wait db
docker compose exec -T db pg_restore --exit-on-error -U grimoria -d grimoria < grimoria.dump
docker compose run --rm --no-deps -T --user 0 --entrypoint tar grimoria \
  --numeric-owner -C /var/lib/grimoria/media -xf - < media.tar
docker compose up -d --wait
```

## Misure sullo storage

Il banco locale ha usato il server Linux e PostgreSQL 18, con un MP4 H.264/AAC sintetico di 120 secondi, 1280 × 720 a 30 fps e 121.503.310 byte (115,9 MiB). La prova ha usato HTTP su loopback, connessioni distinte e lettura ogni 25 ms del RSS del processo server. Le velocità erano limitate dal client per tenere sovrapposti i trasferimenti.

| Prova | Risultato |
| --- | --- |
| Due upload concorrenti | HTTP 201 in 9,21 e 9,24 s, circa 12,5 MiB/s ciascuno. Volume occupato da 243.006.620 byte. |
| Tre stream simultanei a tre account autorizzati | HTTP 200 in 14,50–14,51 s, circa 8 MiB/s per destinatario. Primi byte a 19–35 ms. |
| RSS del server | 35.684–35.688 KiB per gli upload. 35.688 KiB per gli stream. Misura del solo processo server, esclusi il processo di validazione e la cache del sistema operativo. |
| 20 richieste Range da 128 KiB | Byte identici al sorgente. Mediana 24,6 ms, p95 34,8 ms e massimo 35,8 ms. |
| Upload interrotto dopo 0,5 s | Richiesta chiusa senza creare asset. Il temporaneo è stato rimosso. |

Migrazione provata partendo dall'immagine OCI v0.5.3 e da un allegato di testo già condiviso. Dopo la migrazione, il destinatario ha riletto i byte preesistenti. Ripristino provato con `pg_dump` e tar su database e directory separati. Al riavvio, uno dei destinatari ha scaricato tutti i byte con lo stesso SHA-256 del sorgente e ha ricevuto l'intervallo 17–24 con HTTP 206. Le misure HTTP di questo banco descrivono il trasporto dei byte. La riproduzione, la memoria dei browser e l'allineamento fra dispositivi richiedono le prove del player.

Lo smoke test Compose ha caricato un MP4 nell'immagine OCI locale e ha confrontato con il sorgente sia la risposta integrale sia l'intervallo 17–24. La stessa verifica è riuscita dopo la ricreazione del container `grimoria` con il volume nominato.

## Compatibilità del player su Linux

La Diretta è stata pubblicata tramite il Program effettivo, con un MP4 H.264/AAC orizzontale 1280 × 720 seguito da un WebM VP9/Opus verticale 480 × 854. Il seek del Dungeon Master ha posizionato entrambi i segmenti a 8 secondi dal loro inizio. Nel player Live i due formati hanno mantenuto le proporzioni in Celestia, con audio abilitato.

| Client | Riscontro |
| --- | --- |
| Firefox 159, Playwright Linux, 820 × 1180 | Entrambi i video sono ripartiti da 8,0 s. Posizione letta dopo 700 ms pari a 8,57 s per MP4 e 8,67 s per WebM. Quattro risposte 206 osservate e nessun errore JavaScript. |
| WebKitGTK MiniBrowser 2.54.3, Linux, 820 × 1142 | Il primo autoplay MP4 ha richiesto il pulsante di avvio in Grimoria. Il video è ripartito da 8,1 s. Il WebM è ripartito da 8,0 s al cambio di segmento. I due screenshot dopo il caricamento mostrano fotogrammi leggibili con timecode a circa 8,8 s e 8,7 s. |

Queste verifiche osservano `currentTime`, avanzamento e fotogrammi catturati negli screenshot. La prova WebKitGTK riguarda il motore Linux e i suoi decoder. Safari su iPad fisico richiede un collaudo dedicato.

## Revoca nel player

Una prova su Chromium 158 su Linux ha pubblicato due volte la stessa revisione per lo stesso giocatore. Con il service worker attivo e la seconda presentazione in riproduzione, la revoca della prima ha conservato sia il player attivo sia la risposta HTTP 206 alla richiesta dell'intervallo. Revocando anche la seconda, il player ha messo in pausa l'elemento video e ne ha rimosso la sorgente. In questa singola prova su loopback sono trascorsi circa 58 ms dall'invio del comando di revoca alla verifica dell'elemento fermato. File intero e Range hanno poi risposto entrambi 404, senza `Content-Range`. La Cache Storage del browser non conteneva il file.
