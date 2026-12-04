# Arcane Editorial

Il nome della campagna, il testo di un incantesimo e il comando che manda in diretta una scena hanno priorità diverse. La composizione le rende riconoscibili prima della lettura. Il logo, Grimoria Atlas e il d20 del Builder sono riferimenti visivi del prodotto.

| Espressione | Esempio | Composizione |
| --- | --- | --- |
| Narrative | Accesso, campagna, origine di un personaggio | Un titolo Marcellus, un’immagine o un segno inciso, una decisione principale. Lo spazio attorno alla scelta separa le informazioni di supporto. |
| Codex | Voce del Compendium, tratto aperto dal Builder | Nome e fonte precedono il testo. Prosa in Newsreader a misura di lettura, dati e azioni in DM Sans. |
| Studio | Sessione, manuali, gestione e strumenti del Dungeon Master | Tab superiori, controlli compatti, pannelli affiancati quando resta spazio per lavorare. Ordine di lettura e di tastiera coincidono anche in colonna. |
| [RPG Companion](game-ui-design.md) | Scheda di gioco e indicatori di sessione | Gerarchia centrata sui valori usati al tavolo, con consultazione e comandi contestuali. Usa i token e le primitive condivisi. |

## Contratto dei token

Il [foglio condiviso](../apps/web/public/design-tokens.css) contiene valori, scale e varianti. Il web lo carica nel documento iniziale e Studio ne impacchetta una copia. Una modifica a un token richiede il controllo di entrambe le superfici. I CSS di modulo possono definire la geometria di un dado, di un editor o di una mappa. Per testo, colori di stato, elevazione, spaziature e focus si attinge alla scala comune.

| Famiglia | Applicazione |
| --- | --- |
| Fondo, superficie, rilievo | `--bg` è il piano della pagina, `--surface` raggruppa uno strumento autonomo, `--raised` evidenzia un piano sovrapposto o interattivo. Una lista può stare direttamente sul piano della pagina. |
| Testo e confini | `--ink` e `--muted` mantengono leggibili titolo e metadati. `--border` è il filetto editoriale. `--border-strong` identifica un controllo che altrimenti si confonderebbe con il fondo. |
| Azione, selezione, focus | L’azione primaria abbina `--accent` a `--on-accent`. La selezione dispone della coppia `--selection` / `--on-selection`. `--focus` indica la posizione della tastiera anche su un’opzione già scelta. |
| Stato | Usare successo, errore, pericolo, avviso e informazione per il risultato dell’operazione. Cura, danno, magia e concentrazione appartengono al gioco. Connessione e realtime descrivono il trasporto e gli aggiornamenti. Ogni stato visibile ha anche testo o forma identificabile. |
| Geometria | La scala di spaziatura ha base 4 px. Controlli con raggi contenuti, pannelli leggermente più ampi, cerchi per avatar e indicatori. Una nuova superficie o un’ombra richiedono un distinto piano di interazione. |
| Sovrapposizione | Il piè di pagina fisso e le barre usano il livello sticky. Popover, overlay e dialoghi seguono il loro ordine di interazione. Un dialogo modale nativo usa il top layer del browser. Un tooltip descrittivo lascia passare il puntatore. |

**Shadowfell** è il tema iniziale. Il fondo prugna, il testo caldo e l’ottone riprendono il marchio. **Celestia** usa carta avorio, inchiostro scuro e un focus prugna. Gli identificativi persistiti sono `dark` e `light`. Per una nuova tinta verificare il testo normale a 4,5:1 e l’indicatore essenziale del controllo o del focus a 3:1 contro il piano adiacente. Provare anche modalità a contrasto forzato e interazione senza colore.

## Tipografia

| Funzione | Famiglia e trattamento |
| --- | --- |
| Marchio, titolo di campagna, personaggio o pagina | Marcellus regular. La scala display è riservata agli ingressi narrativi. |
| Sezione significativa, nome di una regola o di un incantesimo | Marcellus nella scala di sezione o sottosezione. Il titolo rimane distinguibile anche lasciando il fondo della pagina visibile. |
| Navigazione, operazioni, form e metadati | DM Sans Variable. Usare un peso di enfasi dalla scala comune. Le intestazioni di colonne, i gruppi di strumenti e le etichette dei campi restano funzionali. |
| PF, CA, quantità, iniziativa e altri valori confrontabili | DM Sans con cifre tabulari. L’unità rimane vicina al valore e i controlli mantengono la stessa posizione al cambio di cifra. |
| Descrizioni, prosa personale e lettura del Compendium | Newsreader, corpo fluido 18–20 px e interlinea da lettura. Limitare la lunghezza della riga indipendentemente dallo spazio disponibile per gli strumenti. Corsivo ed enfasi conservano il significato della fonte. |

I font, gli insiemi di caratteri distribuiti e le licenze viaggiano nella build. La lingua di una voce e i permessi di lettura restano proprietà del contenuto.

## Primitive e varianti

- **Azioni.** Per un comando usare un `button` nativo con `.shell-button`. `.shell-primary` evidenzia l’azione principale del gruppo, `.shell-plain` espone l’azione terziaria. Un comando con sola icona riceve un nome accessibile dal pulsante. Le azioni distruttive hanno un verbo preciso e il trattamento di pericolo.
- **Campi e scelte.** Collegare etichetta e input nativi. Per un gruppo di scelte mantenere radio, checkbox o semantica equivalente, con stato, nome e attivazione da tastiera. Un messaggio vicino al campo usa anche un’associazione accessibile. Lo spazio per il messaggio deve rispettare l’allineamento dei controlli vicini.
- **Sezioni, righe e card.** Una card identifica una scelta, una campagna o un’anteprima autonoma. Un elenco di account, file o risultati usa righe con titolo, metadati e azioni. Prima di aggiungere un pannello attorno a una lista, verificare se bastano un titolo e un separatore.
- **Stati.** Lo stato vuoto indica cosa manca e, quando l’utente ha i permessi, l’azione disponibile. Il caricamento conserva il contesto. Un errore consente il recupero pertinente. Gli esiti delle azioni usano `role="status"`; riservare `role="alert"` agli errori che richiedono attenzione immediata. Gli aggiornamenti realtime preservano focus e lettura corrente.
- **Dettagli.** Un’anteprima può apparire su hover o focus. L’azione Dettagli funziona anche al tocco e apre un dialogo. Il dialogo riceve un nome, gestisce Escape e riporta il focus al comando che l’ha aperto. Per contenuti brevi in linea è sufficiente un disclosure nativo.
- **Progresso.** Un indicatore di trasferimento usa la misura effettiva disponibile. Nel Builder la sequenza proviene dal modello delle tappe. La tappa corrente, quelle raggiungibili e quelle da rivedere devono essere distinguibili tramite nome e stato.
- **Icone.** Usare il [registro Icon](../apps/web/src/ui/Icon.svelte). Lucide rappresenta azioni software. I simboli di gioco sono SVG originali su griglia 24, con incisioni geometriche e `currentColor`. Dimensione e tratto seguono il controllo adiacente. Le icone decorative rimangono escluse dall’albero accessibile.

Esempio. Nel Compendium una riga di ricerca contiene il titolo della voce e la fonte. La descrizione completa si apre quando il lettore sceglie la voce. Una card esterna, una seconda card per i metadati e una terza per il comando trasformerebbero la stessa riga in tre elementi in competizione. Nel Builder, invece, due dotazioni tra cui scegliere meritano due superfici attivabili con un’indicazione persistente della scelta.

## Navigazione, densità e movimento

La shell dell’istanza presenta le campagne e gli strumenti generali autorizzati. Entrando in campagna compaiono l’identità della campagna, il ritorno alle campagne e la navigazione propria del ruolo. Il giocatore trova le destinazioni nella barra orizzontale inferiore anche su desktop. Il Dungeon Master cambia strumento con le tab superiori. I percorsi secondari restano contestuali. La sezione [Esperienza durante la sessione](sessione.md#esperienza-durante-la-sessione) descrive quali destinazioni sono disponibili e dove portano. Il [Builder dedicato](compendium.md#creazione-guidata) riserva lo spazio a stepper, contenuto e comandi di avanzamento.

La densità agisce su righe, intervalli e padding. Comfortable favorisce lettura e touch, Compact la postazione di lavoro. La [precedenza delle preferenze](platform-core.md#impostazioni-moduli-e-asset) conserva la scelta esplicita dell’utente. I comandi primari mantengono un bersaglio di almeno 44 px su touch.

Usare le durate comuni per feedback, cambio di stato, navigazione e apertura dei dialoghi. Le transizioni più lunghe sono riservate agli ingressi e alle rivelazioni narrative. La selezione resta operativa durante una transizione. Con `prefers-reduced-motion` mostrare lo stato finale senza spostamento, inclusa la faccia scelta sul d20.

## Verifica di una nuova superficie

Per la scheda di gioco, [RPG Companion](game-ui-design.md#checkpoint-ed-evidenze) specifica il riferimento approvato A10 e le evidenze richieste al checkpoint B.

1. Individuare il contesto, il compito principale e il ruolo autorizzato. Riutilizzare la primitiva esistente quando tastiera, focus, stato e significato coincidono. Una variante condivisa prende il nome dalla funzione, per esempio azione primaria o distruttiva.
2. Partire da una singola colonna e aggiungere pannelli affiancati solo dove testo e controlli mantengono la loro misura. I gutter proteggono le safe area. Una barra fissa deve riservare spazio al contenuto e al focus. Eventuale scorrimento orizzontale resta confinato allo strumento interessato.
3. Provare entrambi i temi e le densità con dati sintetici brevi e lunghi. Verificare a 320, 360, 820, 1180, 1440 e 1920 px, con zoom elevato e con tastiera. Osservare una descrizione estesa, un elenco vuoto, una selezione attiva e un errore.
4. Usare l’applicazione e le fixture esistenti per il confronto visivo. Per modifiche a token o font controllare anche la pagina di accesso, la PWA in LAN e il launcher locale. Per cambi alla navigazione verificare ruolo, revoca, bozza da salvare e ritorno del focus.
