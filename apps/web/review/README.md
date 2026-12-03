# Revisione RPG Companion · Checkpoint A2

Questa superficie apre la scheda sintetica di Iria Valcorvo. Da Generale, il nome apre Profilo, la stella apre Ispirazione, i PF aprono il dialogo di danno e cura, l’icona a destra apre gli effetti. Nella zona Caratteristiche un tocco sul valore ne mostra il calcolo. Le capacità che hanno utilizzi espongono il saldo. Gli slot si consultano in Magia accanto al livello. Le due scorciatoie di riposo raggiungono il riepilogo personale in Profilo.

## Avvio

Dalla radice del progetto o dalla radice dei sorgenti estratti, usare la versione di Node indicata in `.node-version`.

```sh
npm ci
npx --no-install vite --config apps/web/review/vite.config.ts
```

Aprire [il prototipo locale](http://127.0.0.1:5187/review/runtime/). Per produrre l’edizione statica, eseguire i comandi seguenti dalla stessa directory.

```sh
npx --no-install svelte-check --workspace apps/web --tsconfig ./review/tsconfig.json --fail-on-warnings
npx --no-install vite build --config apps/web/review/vite.config.ts
python -m http.server 5188 --bind 127.0.0.1 --directory apps/web/review/dist
```

Nell’edizione statica aprire `/review/runtime/` sulla porta 5188. I font, le icone e l’artwork vengono serviti localmente. Il ritratto è un’illustrazione originale realizzata per la fixture.

## Scenari

Il comando **Prototipo** nella barra della campagna permette di cambiare tema, densità, progressione di classe, numero di capacità ed effetti, combattimento, Ispirazione e stato dei PF. Le operazioni restano nella memoria della pagina. Un ricaricamento riparte dallo scenario indicato nell’indirizzo.

| Parametro | Stato iniziale |
| --- | --- |
| `theme=light`, `density=compact` | Tema Celestia, densità Compact. I predefiniti sono Shadowfell e Comfortable. |
| `character=multi&many=1` | Druido 3 / Guerriero 1 / Warlock 1 con capacità aggiuntive, due tipi di dado vita e Magia del Patto. |
| `tab=magic`, `tab=inventory`, `tab=profile` | Apertura di una sottotab con testata compatta. |
| `rest=short`, `rest=long` | Profilo con riepilogo del riposo scelto. |
| `panel=effects&effects=many&combat=1` | Pannello con più effetti e durata in round per gli effetti pertinenti. `effects=none` e `effects=one` aprono gli altri scenari. |
| `state=down`, `inspired=0` | Personaggio a 0 PF, Ispirazione assente. |
| `dialog=health` | Dialogo dei punti ferita. |
| `name=…` | Variante del nome in testata per prove di impaginazione. |

Per simulare una chiamata Live su tablet, aprire **Prototipo**, attivare **Simula Live tra 5 secondi** e aprire la superficie da verificare. Da tastiera usare **Alt + Maiusc + L** anche con un dialogo aperto. **Torna alla scheda** riporta alla sottotab e alla posizione di lettura precedenti. Per verificare le durate nella fixture, togliere la spunta a **Combattimento** e controllare che il pannello mostri **Attivo**. Riattivare il combattimento conserva la sospensione. **Riprendi il conteggio dei round** in Prototipo simula la decisione esplicita del Dungeon Master. Il comando Live simula solo la transizione della shell. Il server di gioco e il calendario della campagna restano esterni al prototipo.

La [specifica RPG Companion](../../../docs/game-ui-design.md) definisce l’oggetto della revisione estetica.
