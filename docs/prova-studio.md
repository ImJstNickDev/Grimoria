# Prova di compatibilità di Grimoria Studio

La sonda riproduce la stessa scena sintetica in Tauri 2 e in Electron. I due eseguibili aprono la fixture HTTP su `127.0.0.1`, come una UI servita separatamente dal processo desktop. Il risultato orienta la [scelta della shell](https://github.com/ImJstNickDev/Grimoria/issues/8) insieme al collaudo sulle postazioni del tavolo.

## Avvio su Windows con la sonda portatile

Aprire una [esecuzione del workflow Prova Studio](https://github.com/ImJstNickDev/Grimoria/actions/workflows/studio-probe.yml) relativa alla stessa revisione per entrambe le shell. Scaricare `studio-probe-windows-tauri-portable` e `studio-probe-windows-electron-portable`, estrarre i due archivi in cartelle distinte e avviare `run-physical.cmd` in ciascuna. Gli archivi includono Node, la fixture e il relativo eseguibile desktop. Per Tauri serve Evergreen WebView2, preinstallato nelle postazioni Windows recenti.

## Avvio dal sorgente

Servono Node.js 24, Rust 1.98.0 e, per compilare Tauri, le [dipendenze di sistema ufficiali](https://v2.tauri.app/start/prerequisites/). Su Windows serve il runtime Evergreen WebView2. I due video sintetici sono nel repository e si possono rigenerare con `tools/studio-probe/assets/prepare.sh` e FFmpeg con x264, VP8 e Opus.

```bash
cd tools/studio-probe
npm ci
npm run prepare:electron
cargo +1.98.0 build --locked --manifest-path tauri/Cargo.toml
npm test
node probe.mjs --shell tauri --out results/tauri-smoke.json
node probe.mjs --shell electron --out results/electron-smoke.json
```

La modalità predefinita esegue il grafo a volume zero e riproduce i video silenziati. Un rapporto JSON viene scritto anche se la fixture non completa la prova. Il workflow [Prova Studio](../.github/workflows/studio-probe.yml) avvia le due shell su Windows e Linux e carica il rapporto per ciascun job. La CI hosted verifica runtime, grafo, decodifica e propagazione all’overlay. Su Windows e con Electron su Ubuntu abilita l’avvio automatico per il processo di prova. Tauri su Ubuntu usa un clic X11. Entrambe le prove Linux su server audio privato usano un clic X11. Il runner è virtuale e il rapporto lo identifica come tale.

## Due uscite virtuali su Linux

Lo script usa `unshare`, `ip`, Xvfb, `xdotool`, D-Bus, PipeWire, `wireplumber`, `pactl` e `parec`. Richiede namespace utente e di rete non privilegiati, una versione util-linux con `--map-current-user` e `--keep-caps`, WirePlumber 0.5 e un ambiente X11 funzionante sotto Xvfb. Prepara un server PulseAudio privato con tre sink sintetici e apre i monitor di Program e Monitor per misurare il segnale effettivamente arrivato a ciascuno. Rete, audio, bus di sessione e configurazione del test sono temporanei. In questa modalità Electron può aprire brevemente un ingresso sintetico collegato al monitor virtuale per ottenere l’elenco delle uscite.

```bash
./linux-virtual.sh --shell tauri --out results/linux-tauri-virtual.json
./linux-virtual.sh --shell electron --out results/linux-electron-virtual.json
./linux-virtual.sh --shell tauri --obs-fixture --out results/linux-tauri-obs.json
```

Con `--obs-fixture` serve un'installazione di OBS Studio con obs-websocket 5.x. Il processo di prova usa un profilo temporaneo isolato e una password generata al momento. Lo script crea una scena sintetica, richiede la transizione in modalità Studio, legge Program e osserva il relativo evento. Verifica anche l’overlay come Browser Source, se presente il modulo, e misura il tono di un Media Source sul terzo sink. La connessione usa [OBS WebSocket 5](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md).

## Uscite e monitor fisici

Sul sistema da collaudare, collegare due interfacce che il sistema operativo elenca distintamente. Su Windows usare casse collegate via jack e cuffie USB. Collegare un secondo display, se disponibile. Il Dungeon Master seleziona le due uscite, poi preme **Avvia prova** per riprodurre i toni. In assenza di due selezioni distinte o di un’API di routing, la prova rimane silenziosa e riporta il percorso scelto. Lanciare entrambe le shell sugli stessi dispositivi.

Se l’elenco è incompleto, **Autorizza il microfono per elencare le uscite** richiede opzionalmente al runtime di accedere all’ingresso, poi chiude subito le tracce. Il pulsante è disponibile nell’archivio portatile e con `--allow-input-enumeration`. La sonda usa solo le informazioni sui dispositivi.

```bash
node probe.mjs --shell tauri --mode physical --allow-input-enumeration --out results/tauri-physical.json
node probe.mjs --shell electron --mode physical --allow-input-enumeration --out results/electron-physical.json
```

Per misurare la separazione ripetere la prova con loopback o cattura separata di ogni uscita. Verificare che Program abbia i layer a 440 e 660 Hz, Monitor abbia 997 Hz e che il tono del Monitor sia assente dalle casse. Indicare in **Riscontro sul posto** l’esito di Program, Monitor e secondo display e premere **Salva rapporto**. Il rapporto resta nella cartella `results`. In un nuovo collaudo aggiungere il tipo di connessione e il metodo di cattura, se usato. I rapporti esportano conteggi e risultati, con i nomi delle uscite limitati ai dispositivi sintetici nel collaudo virtuale. L’ascolto dichiarato e le misure di loopback sono riscontri distinti.

Per osservare un’istanza locale di OBS già in esecuzione, aggiungere `--obs-port 4455` e impostare `GRIMORIA_OBS_PASSWORD` nell’ambiente. `--obs-input` consente di leggere la modalità di monitoraggio della sorgente indicata. La connessione all’istanza esistente rende disponibili versione e stato leggibile di Program. La prova di transizione automatica è disponibile nel profilo temporaneo Linux.

## Lettura dei rapporti

- `playback.audio` registra disponibilità delle API, clock condiviso, blocchi del worklet, frame delle discontinuità e primo campione sopra soglia rispetto alla programmazione nello stesso clock. `continuity` distingue i salti prima, durante e dopo l’intervallo schedulato. `baseLatencyMs` e `outputLatencyMs` sono stime del runtime.
- `playback.codecs` usa filmati H.264/AAC e VP8/Opus con dimensioni, tempo di playback e contatori dei fotogrammi. `audioDecodedBytes` dipende dal runtime.
- `playback.webgl` verifica lettura di un pixel via WebGL, insieme al nome del renderer quando esposto.
- `overlay` mostra la revisione osservata dalla seconda finestra e, se presente, dalla Browser Source OBS.
- `routeMeasurement` usa ampiezza normalizzata per le frequenze attese su finestre da 100 ms. `isolated` richiede i segnali attesi su due registrazioni distinte e assenza di bleed sopra soglia. `bleed`, `unconfirmed` e `missing` evidenziano esiti diversi. L’onset è relativo alla registrazione sul sink software. La latenza completa fino alle casse o alle cuffie richiede misura hardware.
- `smoke` richiede due bus elaborati senza discontinuità nell’intervallo schedulato del segnale, almeno un codec con fotogrammi renderizzati e il cambio di revisione nell’overlay. Il confronto delle shell usa anche routing, codec singoli, WebGL e OBS, anche quando il controllo minimo passa.

## Riscontri del 30 novembre 2026

| Ambiente | Riproduzione e overlay | Uscite e grafica |
| --- | --- | --- |
| Arch Linux, Tauri 2.13.0 e WebKitGTK 2.54.3 | AudioWorklet con due bus, H.264/AAC e VP8/Opus con fotogrammi e overlay alla revisione 1. | Le due API `setSinkId` sono assenti. I tre toni sono misurati sul sink Program. Il test di lettura dei pixel WebGL e WebGL2 riesce in Xvfb. [Rapporto Linux Tauri](../tools/studio-probe/reports/linux-tauri-obs.json) |
| Arch Linux, Electron 45.5.0 e Chromium 156.0.8078.109 | AudioWorklet con due bus, i due video e overlay alla revisione 1. | `HTMLMediaElement.setSinkId` separa i layer a 440/660 Hz dal tono Monitor a 997 Hz sul server audio privato. WebGL e WebGL2 non erano disponibili in Xvfb. [Rapporto Linux Electron](../tools/studio-probe/reports/linux-electron-virtual.json) |

Il server privato è PipeWire 1.6.12 con compatibilità PulseAudio. OBS Studio 33.0.3 e obs-websocket 5.7.6 hanno confermato il cambio di Program con lettura dello stato ed evento. L’overlay Browser Source ha mostrato entrambe le revisioni e il tono a 300 Hz è stato misurato sul sink di monitoraggio. Alla richiesta `MONITOR_ONLY` l’API ha restituito `MONITOR_AND_OUTPUT`. In OBS 33.0.3 il setter usato da obs-websocket per entrambe le modalità abilita il monitoraggio con lo stesso valore booleano. [libobs 33.0.3](https://github.com/obsproject/obs-studio/blob/33.0.3/libobs/obs-source.c#L5645-L5662) · [obs-websocket 5.7.6](https://github.com/obsproject/obs-websocket/blob/5.7.6/src/requesthandler/RequestHandler_Inputs.cpp#L695-L775)

Un secondo collaudo con OBS isolato ha misurato il tono a 300 Hz sul sink di monitoraggio e nella prima traccia AAC della registrazione. Con tutte e sei le tracce della sorgente disattivate via `SetInputAudioTracks`, il tono è rimasto misurabile sul monitor per 36 finestre da 100 ms. La traccia AAC di 2,1 secondi non conteneva il tono. La lettura della modalità OBS è rimasta `MONITOR_AND_OUTPUT`. [Rapporto di monitoraggio e registrazione](../tools/studio-probe/reports/linux-obs-track-routing.json)

I risultati WebGL sotto Xvfb danno evidenza della lettura dei pixel e della disponibilità del contesto in quell’ambiente. L’accelerazione per il VTT va verificata sul display fisico.

## Riscontri dei runner CI

La [matrice del workflow Prova Studio](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532426363) ha completato tutte le quattro prove. Ogni job ha renderizzato entrambi i video, elaborato i due bus nell’intervallo schedulato e osservato la revisione 1 dell’overlay. I test su runner hosted sono stati eseguiti a volume zero.

| Runner | Runtime e video | Grafica e continuità |
| --- | --- | --- |
| Windows Server 2025 x64, build 26100 | Tauri 2.13.0 e WebView2 157.0.4341.60, 32 fotogrammi per codec. | WebGL e WebGL2 leggono il pixel via ANGLE su Microsoft Basic Render Driver. Un salto di 512 frame prima del segnale, zero durante. [Job Windows Tauri](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532426363/job/142249572989) · [Rapporto](../tools/studio-probe/reports/windows-ci-tauri.json) |
| Windows Server 2025 x64, build 26100 | Electron 45.5.0 e Chromium 156.0.8078.109, 33 fotogrammi per codec. | WebGL e WebGL2 leggono il pixel con lo stesso renderer virtuale. Un salto di 512 frame prima del segnale, zero durante. [Job Windows Electron](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532426363/job/142249573157) · [Rapporto](../tools/studio-probe/reports/windows-ci-electron.json) |
| Ubuntu 24.04 x64 | Tauri 2.13.0 e WebKitGTK 2.52.6, 29 fotogrammi per codec. | Lettura del pixel disponibile con WebGL e WebGL2. Zero discontinuità. [Job Ubuntu Tauri](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532426363/job/142249573058) |
| Ubuntu 24.04 x64 | Electron 45.5.0 e Chromium 156.0.8078.109, 33 fotogrammi per codec. | Contesti WebGL indisponibili su questo runner. Un salto prima del segnale, zero durante. [Job Ubuntu Electron](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532426363/job/142249572617) |

I rapporti conservano anche i salti durante l’avvio silenzioso, così resta possibile misurarli separatamente dalla continuità del segnale. La grafica osservata su Windows appartiene al renderer virtuale. Il riscontro fisico è riportato di seguito. La prova del secondo display prosegue nella [issue #180](https://github.com/ImJstNickDev/Grimoria/issues/180).

## Riscontro fisico Windows

Sul PC di prova Windows x64, build 26200, Electron 45.5.0 con Chromium 156.0.8078.109 ha elencato tre uscite distinte oltre alle voci predefinite. L’operatore ha verificato all’ascolto Program sulla cuffia collegata via jack e Monitor sulla cuffia USB. La sonda ha usato `HTMLMediaElement.setSinkId` e ha elaborato entrambi i bus a 48 kHz senza discontinuità. L’esito del routing fisico deriva dall’ascolto dell’operatore. L’ampiezza e l’isolamento misurato tramite loopback provengono dalla prova Linux su sink software. [Rapporto Windows depurato](../tools/studio-probe/reports/windows-physical-electron.json) · [Build della sonda usata nel collaudo](https://github.com/ImJstNickDev/Grimoria/actions/runs/46532090067)

Entrambi i filmati hanno prodotto 34 fotogrammi e WebGL e WebGL2 hanno letto correttamente il pixel. L’overlay è passato alla revisione 1 sul display disponibile. Il secondo display e il collegamento OBS su Windows erano fuori da questa sessione di prova. Il riscontro OBS nella fixture isolata Linux è riportato sopra.

## Decisione sulla shell

Grimoria Studio v0.1 usa Electron. Sulla fixture Linux Electron ha separato Program e Monitor su due sink virtuali. Nella stessa prova, la WebView di Tauri ha inviato entrambi i segnali al sink predefinito. Il riscontro all’ascolto su Windows conferma la separazione su jack e USB. Le misure virtuali su Linux e il riscontro fisico motivano la scelta registrata in [#8](https://github.com/ImJstNickDev/Grimoria/issues/8). Il collaudo esteso di Studio prosegue nelle issue v0.9 per le [uscite fisiche](https://github.com/ImJstNickDev/Grimoria/issues/179) e i [display secondari](https://github.com/ImJstNickDev/Grimoria/issues/180).

Con CPAL 0.17.3 su Linux, due stream nativi distinti hanno separato i toni sui due sink. Il controllo negativo ha rilevato entrambi i toni su una sola uscita. Questa misura copre il tratto dal processo Rust al dispositivo. Trasferire con continuità gli stem del grafo Web Audio a quegli stream richiede ancora un collaudo. [Sonda nativa](../tools/studio-probe/native-output/README.md) · [Misure CPAL](../tools/studio-probe/reports/linux-native-virtual.json).
