# Revisione della scheda di gioco

Il prototipo di Character Runtime apre la scheda di Iria Valcorvo, una druida di livello 5. Tutti i dati di questa pagina sono sintetici. Le operazioni restano nella memoria della pagina. L’ordine delle abilità ha una propria preferenza locale. La build ordinaria del client usa solo l’ingresso di produzione.

Dalla radice del worktree, con le dipendenze del progetto installate tramite `npm ci`, avviare il prototipo:

```sh
npx --no-install vite --config apps/web/review/vite.config.ts
```

Aprire [la scheda locale](http://127.0.0.1:5187/review/runtime/). Il comando **Prototipo** nella barra della campagna cambia tema, densità e scenario PF. La sottotab Generale distingue i dettagli di un valore dal comando sui PF. Su una risorsa, i simboli di recupero aprono la regola specifica. Le altre sottotab mostrano esempi statici per giudicare la continuità della testata.

Per aprire direttamente uno scenario, aggiungere `theme=light`, `density=compact`, `view=grouped`, `tab=magic`, `state=down` o `dialog=health` alla query. Ricaricando si riparte dai saldi della fixture.

```sh
npx --no-install svelte-check --workspace apps/web --tsconfig ./review/tsconfig.json --fail-on-warnings
npx --no-install vite build --config apps/web/review/vite.config.ts
python -m http.server 5188 --bind 127.0.0.1 --directory apps/web/review/dist
```

La build statica contiene font, icone e ritratto locali. Il ritratto WebP è un’illustrazione originale generata per questa fixture. La [specifica di gioco](../../../docs/game-ui-design.md) registra i checkpoint estetici.
