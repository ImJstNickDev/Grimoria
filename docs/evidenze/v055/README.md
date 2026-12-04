# Narrative Engine · evidenze visive

Le catture provengono da una campagna sintetica aperta nel browser e aggiornata dalla v0.5.4. Il Dungeon Master ha costruito l’esperienza *Il varco di cenere* nella Libreria, ha provato la votazione con partecipanti virtuali e l’ha avviata per un personaggio nel test reale.

| Superficie | Evidenza |
| --- | --- |
| Libreria e tipo Esperienza interattiva | [Libreria](libreria.webp) |
| Editor a tre colonne, percorso ramificato e proprietà del reveal | [Shadowfell su desktop](editor-shadowfell.webp) |
| Diramazione per personaggio e limiti di selezione | [Personaggi scelti](rami-per-personaggio.webp) · [Due scelte su telefono](scelta-multipla.webp) |
| Condizioni componibili e diagnostica selezionabile | [Condizioni](condizioni-celestia.webp) · [Verifica](validazione-celestia.webp) |
| Proprietà contestuali su telefono | [Celestia a 360 × 800](proprieta-telefono-celestia.webp) |
| Simulazione e monitor delle esecuzioni | [Simulazione privata](simulazione-privata.webp) · [Regia](regia.webp) |
| Votazione privata e rivelazione in Diretta | [Voto su telefono](votazione-telefono.webp) · [Prima dello sblocco](sigillo-chiuso.webp) · [Dopo lo sblocco](sigillo-rivelato.webp) · [Registrazione WebM](sigillo-arcano.webm) |
| Risposta testuale e richiesta di tiro generata dal runtime | [Campo attivo nel viewport ridotto](risposta-tablet.webp) · [Prova di Arcano](tiro-fisico.webp) |
| Presentazione cinematografica avviata dal runtime | [Apertura dalla scheda](presentazione-cinematografica.webp) |

Le verifiche in Chromium hanno coperto Shadowfell e Celestia su desktop a 1440 × 900 e 1920 × 1080, tablet a 1280 × 800, 1180 × 820 e 820 × 1180, telefoni a 360 × 800 e viewport stretto da 320 × 720. La prova touch e del viewport ridotto è emulata. La navigazione interna conserva una risposta ancora da inviare. Con movimento ridotto il reveal resta leggibile e lo storico presenta l’esito già acquisito. L’animazione WebM è acquisita durante uno sblocco effettivo in Diretta.

La presentazione dell’esperienza *La visione del corvo* si è aperta dal pannello Risorse. Al termine della timeline, il client ha restituito la stessa sottotab della scheda.

Sul Lenovo fisico con Android 14 e System WebView 156, il giocatore ha aperto una richiesta, attivato la tastiera a schermo, confermato il testo e toccato il sigillo per ottenere il codice. Il server ha restituito una sola ricevuta. [Tastiera Android durante la risposta](tastiera-android.webp)
