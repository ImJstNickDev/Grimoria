# Synchronized Live

## Definizione e pubblicazione

La Libreria salva i segmenti nel contenuto narrativo di tipo `sequence`. Ogni segmento conserva un UUID stabile, tipo, durata in millisecondi, testo o UUID asset e proprietà dichiarative. La revisione pubblicata congela ordine, durate, effetti, audio e modalità di conclusione. Gli UUID media confluiscono nelle concessioni narrative della pubblicazione. Una nuova revisione della bozza e una nuova pubblicazione hanno identità distinte.

## Contratto per il Director e il runtime narrativo

Le operazioni appartengono a `/api/v1/campaigns/{campaign}/narrative`. Il chiamante usa un'identità autorizzata nella campagna.

| Operazione | Contratto |
|---|---|
| Pubblicare | `POST /program` con revisione narrativa, destinatari e politica della notifica. Nasce un'istanza in preparazione. |
| Recuperare la Diretta | `GET /program` restituisce le istanze correnti nella proiezione autorizzata. |
| Controllare | `PUT /program/{publication}/playback/{instance}` con azione `play`, `pause`, `seek` o `end`. Includere protocolVersion, commandId, expectedMembershipEpoch, expectedProgramRevision ed expectedPlaybackRevision. Seek include positionMs. |
| Selezionare parte del pubblico | `accountIds` restringe il comando a destinatari ancora attivi. La risposta identifica l'istanza risultante. |
| Sostituire o revocare | Pubblicare ai destinatari da sostituire, oppure usare il comando di revoca del Program. |
| Rilevare lo stato | `GET /clock` per il tempo autorevole. Il dispositivo comunica su `PUT …/device` con revisione, UUID locale, seriale crescente, stato e posizione. Il Dungeon Master consulta `GET …/devices`. |

I retry dopo una risposta persa conservano l'identità e il contenuto del comando. Un conflitto di revisione richiede una nuova lettura del Program. L'outbox attiva l'invalidazione Socket.IO dopo il commit. Al rientro ogni dispositivo rilegge la proiezione filtrata. Lo storico conserva i comandi significativi. I campioni di posizione hanno durata limitata.

## Ricostruzione della posizione

Alla partenza il server programma l'avvio 750 ms nel futuro. Durante la riproduzione la posizione è la somma del riferimento e del tempo trascorso dall'avvio, limitata alla durata totale. In pausa vale il riferimento fissato. Le durate cumulative individuano il segmento e l'avanzamento locale, anche dopo un seek tra segmenti. La conclusione può ritirare il Program oppure mantenere il contenuto finale. Questi tempi sono indipendenti dal Game Clock.

Cinque richieste brevi misurano il round trip della lettura dell'orologio. Il browser associa il tempo ricevuto al punto medio tra invio e risposta, usando `performance.now()`. La mediana dei tre campioni a RTT minore attenua code e jitter. I campioni si rinnovano ogni minuto e al ritorno in foreground o online. La stima risente di ritardi asimmetrici e sospensioni.

Il player confronta la posizione prevista con quella del video circa ogni 750 ms. Entro 80 ms mantiene velocità normale. Per scarti intermedi applica una correzione del 3,5%. Da 500 ms corregge la posizione con seek. Dopo buffering o un gesto di sblocco usa la posizione corrente. Dissolvenza, rivelazione del testo e zoom derivano dalla posizione del segmento. Reduced motion conserva il contenuto e la durata.

## Stati dei dispositivi

Il browser distingue preparazione, riproduzione, pausa, buffering, blocco audio o autoplay, formato incompatibile, errore e sospensione. La presentazione con audio richiede un gesto quando il browser lo impone. Il monitor del Dungeon Master usa un'anteprima silenziosa. La consultazione locale di una sequenza archiviata e l'anteprima privata usano il renderer della Diretta.

I dispositivi segnalano cambi di stato e trasmettono una posizione ogni cinque secondi. Il server considera offline un dispositivo dopo venti secondi senza aggiornamenti. I rapporti appartengono all'istanza, al dispositivo e alla revisione, separati dalla ricevuta narrativa. Con `requestVideoFrameCallback` il client legge il tempo media dell'ultimo frame inviato al compositore grafico. Negli altri browser usa `currentTime`. Nessuno dei due misura quando il pannello fisico emette luce.

[Storage e backup](deploy.md) · [Qualifica integrata](https://github.com/ImJstNickDev/Grimoria/issues/428)

## Qualifica della v0.5.4

Sul banco Linux con due client Chromium, il test ha confrontato 200 coppie di frame su circa un minuto di un video con timecode a 25 fps. Il p50 dello scarto tra i client era 0 ms, il p95 40 ms e il massimo 40 ms. Il p95 dell'errore assoluto dei frame rispetto al server era 114 ms. Sono letture campionate dell'ultimo callback disponibile, con una risoluzione del filmato di 40 ms. La pubblicazione HTTP ha impiegato 37 ms e la preparazione successiva 149 ms. Dal click sul controllo del Dungeon Master al riscontro del primo frame oltre 50 ms su entrambi i client sono trascorsi 1,89 s, inclusi interazione UI e avvio programmato.

La prova fisica ha affiancato il Lenovo TB-8505F al client Linux. Lo scarto p95 tra i client era 111 ms durante la riproduzione e 143 ms dopo seek e ripresa. Con disconnessione e banda limitata, il primo frame del tablet dopo il rientro è arrivato in 2,43 s. Lo scarto misurato dipende anche da rete, decoder e carico. Il banco impiega come criterio di regressione locale 250 ms al p95 tra i frame su due client dello stesso host. [Condizioni, percentili e memoria sul Lenovo](qualifica-live-lan.md)

Chromium, Firefox 159 e WebKitGTK 2.54.3 hanno riprodotto sequenze con il browser su Linux. WebKitGTK ha richiesto un gesto per avviare l'MP4 con audio. La PWA Chromium ha recuperato la sessione dopo una disconnessione, con cache persistente limitata al guscio. Grimoria Studio Linux 0.5.4 con Electron 45.5.0 ha restituito un callback di frame da un video 1280 × 720 nella superficie Live. Le dimensioni iPad sono state provate in emulazione. Safari su iPad fisico e la latenza acustica tra altoparlanti restano fuori dalla misura. [Formati, streaming e revoca](media.md)

Durante il cinema, anche una notifica aperta manualmente viene chiusa. La prova di regressione revoca il relativo contenuto durante la presentazione e verifica che al termine il giocatore possa interagire con la sottoscheda Magia. Gli avvisi ancora validi restano consultabili nella coda.

Su una rete Docker interna isolata, senza route IPv4 predefinita e con IPv6 disabilitato, il client ha consultato la Diretta in riproduzione e ricevuto via HTTP 206 un intervallo di 256 KiB a partire dal byte 40.000.000. I byte corrispondevano al video originale. Il banco Wi-Fi con il Lenovo e il banco senza Internet misurano condizioni diverse.

| Superficie | Evidenze |
|---|---|
| Preparazione | [Libreria](evidenze/v054/libreria.webp) · [Compositore e timeline](evidenze/v054/compositore.webp) · [Telefono](evidenze/v054/telefono.webp) · [Anteprima privata](evidenze/v054/anteprima.webp) |
| Conduzione e proiezione | [Monitor e destinatari](evidenze/v054/monitor.webp) · [Live](evidenze/v054/live.webp) · [Cinema](evidenze/v054/cinema.webp) · [Video verticale in Celestia](evidenze/v054/verticale.webp) |
| Recupero | [Gesto richiesto](evidenze/v054/autoplay.webp) · [Buffering](evidenze/v054/buffering.webp) |
