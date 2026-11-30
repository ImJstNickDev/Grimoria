# Prova di compatibilità di Grimoria Studio

La sonda riproduce la stessa scena sintetica in Tauri 2 e in Electron. I due eseguibili aprono la fixture HTTP su `127.0.0.1`, come una UI servita separatamente dal processo desktop. Il risultato orienta la [scelta della shell](https://github.com/ImJstNickDev/Grimoria/issues/8) insieme al collaudo sulle postazioni del tavolo.

## Avvio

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

La modalità predefinita esegue il grafo a volume zero e riproduce i video silenziati. Un rapporto JSON viene scritto anche se la fixture non completa la prova. Il workflow [Prova Studio](../.github/workflows/studio-probe.yml) avvia le due shell su Windows e Linux e carica il rapporto per ciascun job. La CI hosted verifica runtime, grafo, decodifica e propagazione all’overlay. Su Windows abilita l’avvio automatico per quella singola esecuzione. Su Linux usa un clic X11. Il runner è virtuale e il rapporto lo identifica come tale.

## Due uscite virtuali su Linux

Lo script usa `unshare`, `ip`, Xvfb, `xdotool`, D-Bus, PipeWire, `wireplumber`, `pactl` e `parec`. Richiede namespace utente e di rete non privilegiati, una versione util-linux con `--map-current-user` e `--keep-caps`, WirePlumber 0.5 e un ambiente X11 funzionante sotto Xvfb. Prepara un server PulseAudio privato con tre sink sintetici e apre i monitor di Program e Monitor per misurare il segnale effettivamente arrivato a ciascuno. Rete, audio, bus di sessione e configurazione del test sono temporanei. In questa modalità Electron può aprire brevemente il monitor sintetico predefinito per ottenere l’elenco delle uscite.

```bash
./linux-virtual.sh --shell tauri --out results/linux-tauri-virtual.json
./linux-virtual.sh --shell electron --out results/linux-electron-virtual.json
./linux-virtual.sh --shell tauri --obs-fixture --out results/linux-tauri-obs.json
```

Con `--obs-fixture` serve un'installazione di OBS Studio con obs-websocket 5.x. Il processo di prova usa un profilo temporaneo isolato e una password generata al momento. Lo script crea una scena sintetica, richiede la transizione in modalità Studio, legge Program e osserva il relativo evento. Verifica anche l’overlay come Browser Source, se presente il modulo, e misura il tono di un Media Source sul terzo sink. La connessione usa [OBS WebSocket 5](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md).

## Uscite e monitor fisici

Sul sistema da collaudare, collegare due interfacce che il sistema operativo elenca distintamente. Su Windows usare casse collegate via jack e cuffie USB. Collegare un secondo display, se disponibile. Il Dungeon Master può usare `--mode physical` per selezionare le due uscite e avviare i toni. In assenza di due selezioni distinte o di un’API di routing, la prova rimane silenziosa e riporta il percorso scelto. Lanciare entrambe le shell sugli stessi dispositivi.

```bash
node probe.mjs --shell tauri --mode physical --out results/tauri-physical.json
node probe.mjs --shell electron --mode physical --out results/electron-physical.json
```

Per misurare la separazione ripetere la prova con loopback o cattura separata di ogni uscita. Verificare che Program abbia i layer a 440 e 660 Hz, Monitor abbia 997 Hz e che il tono del Monitor sia assente dalle casse. Annotare il modello delle interfacce, sistema operativo, versione runtime, display su cui si è aperto l’overlay ed eventuali interruzioni. Il rapporto della sonda registra i dati del runtime e della fixture. La prova hardware rimane aperta fino a quando sono documentati i due segnali su ciascun sistema target.

Per osservare un’istanza locale di OBS già in esecuzione, aggiungere `--obs-port 4455` e impostare `GRIMORIA_OBS_PASSWORD` nell’ambiente. `--obs-input` consente di leggere la modalità di monitoraggio della sorgente indicata. La connessione all’istanza esistente rende disponibili versione e stato leggibile di Program. La prova di transizione automatica è disponibile nel profilo temporaneo Linux.

## Lettura dei rapporti

- `playback.audio` registra disponibilità delle API, clock condiviso, blocchi del worklet, discontinuità e primo campione sopra soglia rispetto alla programmazione nello stesso clock. `baseLatencyMs` e `outputLatencyMs` sono stime del runtime.
- `playback.codecs` usa filmati H.264/AAC e VP8/Opus con fotogrammi e pixel effettivamente renderizzati. `audioDecodedBytes` dipende dal runtime.
- `playback.webgl` verifica lettura di un pixel via WebGL, insieme al nome del renderer quando esposto.
- `overlay` mostra la revisione osservata dalla seconda finestra e, se presente, dalla Browser Source OBS.
- `routeMeasurement` usa ampiezza normalizzata per le frequenze attese su finestre da 100 ms. `isolated` richiede i segnali attesi su due registrazioni distinte e assenza di bleed sopra soglia. `bleed`, `unconfirmed` e `missing` evidenziano esiti diversi. L’onset è relativo alla registrazione sul sink software. La latenza completa fino alle casse o alle cuffie richiede misura hardware.
- `smoke` richiede due bus elaborati senza discontinuità rilevate, almeno un codec con fotogrammi renderizzati e il cambio di revisione nell’overlay. Il confronto delle shell usa anche routing, codec singoli, WebGL e OBS, anche quando il controllo minimo passa.

## Decisione sulla shell

La decisione resta su [#8](https://github.com/ImJstNickDev/Grimoria/issues/8). Se un WebView Tauri non espone il routing richiesto, il confronto verificabile è la stessa fixture in Electron nella stessa configurazione. Il collaudo dovrà considerare anche se un adapter audio nativo di Tauri soddisfa la stessa separazione sui due sistemi. La prova della GUI non anticipa i risultati di quell’adapter.
