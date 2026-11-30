# Sonda per le uscite audio native di Grimoria

La sonda apre due stream CPAL indipendenti e genera tre secondi di audio. Il tono Program è a 440 Hz, quello Monitor a 997 Hz. Il comando `--list` elenca gli ID CPAL e i nomi delle uscite. Per riprodurre i toni occorre passare `--play` con due ID distinti. Se un ID manca o non è disponibile, la sonda termina prima di avviare gli stream.

## Misura su Linux

Servono Rust 1.98.0, Node.js 24, le librerie di sviluppo ALSA, il plugin ALSA per PulseAudio, PipeWire con compatibilità PulseAudio, WirePlumber 0.5, `pactl`, `parec` e `dbus-run-session`. Il kernel deve consentire namespace utente, di mount e di rete non privilegiati.

```bash
./linux-virtual.sh > native-virtual.json
```

Lo script monta un filesystem vuoto su `/dev/snd` all'interno del namespace privato. Avvia due sink virtuali su un server PipeWire privato e imposta un PCM ALSA temporaneo per ciascun sink. D-Bus, il server audio e il processo della sonda ricevono una home e directory XDG temporanee. Lo script registra i due monitor, misura i toni su blocchi di 100 ms e verifica che la prova con due uscite sia isolata. Rimappa poi le due definizioni ALSA allo stesso sink per controllare che le catture rilevino il segnale di Monitor finito su Program.

Nella prova su Linux con CPAL 0.17.3, ALSA 1.2.16.1 e PipeWire 1.6.12, ciascun tono è rimasto sul sink previsto per 31 blocchi consecutivi. I picchi dei due toni sul sink opposto erano rispettivamente 0,00064 e 0,00051 rispetto alla soglia 0,006. Quando entrambe le definizioni puntavano a Program, quel sink ha ricevuto entrambi i toni e Monitor è rimasto in silenzio. La sonda ha respinto anche il tentativo di riusare lo stesso ID.

## Prova fisica su Windows

Compilare con il toolchain Rust indicato in `rust-toolchain.toml`, oppure usare l'eseguibile x64 della sonda. Da PowerShell, elencare le uscite e copiare l'ID completo delle casse collegate via jack e quello della cuffia sull'interfaccia USB.

```powershell
cargo build --release --locked
.\target\release\grimoria-native-output.exe --list
.\target\release\grimoria-native-output.exe --play '<ID delle casse jack>' '<ID della cuffia USB>'
```

Con il volume basso, verificare contemporaneamente il tono grave nelle casse e il tono acuto in cuffia. Registrare se un tono compare anche sull'altra uscita. La build x64 è stata compilata da Linux con MinGW, con DLL di sistema Windows come sole dipendenze importate. Il percorso WASAPI con jack e USB resta da verificare sulla postazione.

## Portata della prova

La misura Linux dimostra l'invio nativo simultaneo di due segnali distinti a due sink virtuali. Restano da verificare la consegna continua degli stem dal grafo Web Audio al processo desktop, buffering, latenza e deriva tra dispositivi reali, hot-plug e carico d'esecuzione con più tracce. Il confronto con Electron dipende dal risultato della stessa scena Web Audio nelle due postazioni. Se Electron separa le uscite su entrambe, quel percorso evita di dover sviluppare e misurare il passaggio dei campioni al processo nativo.
