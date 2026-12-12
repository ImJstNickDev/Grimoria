# RTDungeon · Narrative Foundation

Il Dungeon Master può preparare una lettera prima della sessione, pubblicarla per due personaggi e chiedere una prova a uno solo. Se cambia la lettera del primo, il secondo mantiene la propria Diretta. Entrambi possono ritrovare il documento ricevuto nell’Inventario narrativo finché conservano l’autorizzazione.

## Dalla bozza al tavolo

In **RTDungeon → Diretta** il Dungeon Master sceglie i destinatari, scrive il titolo e il testo e può aggiungere immagini, allegati o riferimenti. I controlli dell’editor applicano la formattazione al testo selezionato. **Anteprima** usa la stessa pagina narrativa vista dal giocatore. **Salva bozza** mantiene il documento nella Libreria condivisa dai Dungeon Master. **Pubblica** identifica la revisione e sostituisce il Program dei soli destinatari scelti.

Una definizione ha una bozza modificabile e può avere più revisioni pubblicate. Ogni pubblicazione identifica una revisione immutabile e congela il pubblico. La Libreria permette di cercare, filtrare, duplicare e riprendere una revisione. Il server confronta la revisione attesa della bozza o del Program prima di scrivere. Se due Dungeon Master intervengono contemporaneamente, il secondo può riesaminare lo stato aggiornato.

| Operazione sul destinatario | Diretta e Live | Inventario e allegati |
| --- | --- | --- |
| Sostituire | Mostrano la nuova pubblicazione | La precedente resta consultabile |
| Concludere | Termina la presentazione interessata | Il documento resta consultabile |
| Nascondere | Rimuove la pubblicazione corrente, se presente | Sospende consultazione e concessioni associate |
| Mostrare di nuovo | Serve una pubblicazione esplicita per ricominciare la presentazione | Ripristina la visibilità autorizzata |
| Revocare | Conclude la presentazione per quel destinatario | Ritira il suo accesso tramite questa pubblicazione |

Se uno stesso allegato è stato consegnato tramite due pubblicazioni distinte, il secondo titolo di accesso resta valido. I file già salvati fuori da Grimoria rimangono in possesso del destinatario.

## Shell e lettura

Il giocatore apre **RTDungeon** dalla barra della campagna. **Diretta** presenta il Program personale e le richieste pendenti. **Inventario** permette di cercare per titolo, tipo e sessione e ritrovare i documenti fissati o da leggere. Aprire un documento dall’archivio lascia al suo posto la presentazione in corso. **Live** visualizza lo stesso Program con lo stesso renderer, identificatore e stato di lettura. Il workspace **Sessione** del Dungeon Master conserva la sua funzione.

La pagina narrativa usa Marcellus per il titolo e Newsreader per il corpo. Le operazioni usano le primitive Arcane Editorial. Immagini e gallerie preservano le proporzioni. Le parti narrative del Markdown supportano la formattazione locale. Il renderer disabilita HTML, immagini remote, link automatici e riferimenti Markdown esterni. Il compositore inserisce gli allegati tramite il servizio asset e i riferimenti tramite i selettori autorizzati.

## Pubblico e trasporto

Il server risolve la selezione globale in destinatari espliciti. Ogni concessione identifica campagna, iscrizione e account e, per la conoscenza personale, il personaggio. Il nuovo personaggio conserva i soli contenuti destinati esplicitamente all’account. Una nuova iscrizione non eredita la precedente. La stessa verifica protegge elenchi, ricerca, citazioni, riferimenti, metadati e download.

I file passano per il servizio HTTP degli asset, con validazione dei piccoli allegati fino a 5 MiB e streaming autorizzato per i video. I riferimenti al Compendium identificano voce, release e revisione. Il destinatario apre soltanto riferimenti per cui dispone già del permesso. La pubblicazione e le relative invalidazioni entrano nella stessa transazione PostgreSQL. L’outbox risveglia il trasporto Socket.IO al commit. Il client destinatario rilegge la proiezione autorizzata dopo un’invalidazione o una riconnessione. Il testo, gli allegati e la CD segreta restano fuori dagli eventi condivisi. [Platform Core](platform-core.md)

## Notifiche e ricevute

| Modalità | Comportamento |
| --- | --- |
| Silenziosa | Aggiorna il contatore e l’elenco |
| Normale | Avviso temporaneo con accesso all’elemento |
| Importante | Avviso persistente fino all’apertura o all’azione consentita |
| Interattiva | Apre direttamente l’interazione |
| Forced Dialog | Presenta una richiesta nella superficie centrale |
| Forced Live | Mostra il Program a tutto schermo sopra il contesto conservato |

Il Dungeon Master sceglie priorità, possibilità di chiudere e possibilità di rimandare. La coda presenta una sola superficie forzata per volta, ordinata per priorità, data e identificatore. Un avviso rimandato resta raggiungibile. Forced Live chiude prima le superfici transitorie e conserva la destinazione originale anche durante una sostituzione del Program. Alla conclusione il giocatore ritrova il contesto precedente.

La riga persistente attesta l’invio. Il client conferma la consegna della proiezione. La lettura richiede l’apertura o la visibilità della superficie pertinente. La risposta è un comando distinto. Le conferme ripetute da più dispositivi preservano il primo timestamp. Il campo riservato al reveal resta inutilizzato fino alla consegna delle rivelazioni interattive. Le notifiche di sessione precedenti conservano testo, destinatario, sessione e stato originari.

## Tiri fisici

In **Interazioni** il Dungeon Master seleziona i personaggi e chiede una prova di abilità, una prova di caratteristica, un tiro salvezza, l’iniziativa o un tiro personalizzato. Può indicare istruzioni, vantaggio o svantaggio, un modificatore situazionale, una CD e una scadenza. La richiesta conserva la revisione della scheda e il modificatore qualificato al momento dell’invio. Un valore non ricavabile resta da verificare al tavolo.

Il giocatore usa i propri dadi e comunica il totale, anche negativo o superiore a 20. Il server conserva il totale dichiarato. Il Dungeon Master può correggere una risposta o annullare una richiesta e vede l’eventuale confronto con la CD. Una CD segreta e l’esito suggerito sono esclusi dalla proiezione del giocatore. Ogni risposta appartiene al proprio destinatario e sopravvive al cambio del Program. Il giocatore la ritrova in **Inventario → Tiri comunicati**. L’esito narrativo resta al tavolo.

Per chiedere un **Tiro per colpire**, Il Dungeon Master seleziona chi tira e un bersaglio fra i personaggi e le creature dell’incontro. Può attestare distanza, visibilità reciproca e fonte della presa per valutare le condizioni pertinenti. Una circostanza lasciata indeterminata rimane da verificare al tavolo. Il giocatore riceve la modalità, i modificatori qualificati e l’eventuale formula con dadi fisici. Il Dungeon Master registra separatamente se il tiro ha colpito e se il tavolo ha attestato un critico. Le circostanze, il bersaglio riservato e l’esito restano nella proiezione del Dungeon Master. I danni usano i comandi dei PF.

Quando il titolare di un privilegio sceglie di usare un d20 già registrato, Il Dungeon Master può usare **Sostituisci d20** prima del tiro. La richiesta deve essere pendente in un turno effettivo. Fuori da un incontro **Registra il turno al tavolo** permette al Dungeon Master di attestare che è iniziato un nuovo turno. Il Dungeon Master conferma la scelta del titolare e, per il tiro di un altro personaggio, che il titolare possa vederlo. Il server somma il modificatore congelato, consuma il risultato una sola volta e applica il limite del privilegio nel turno. Il destinatario vede il d20 utilizzato e il totale. I tiri salvezza collegati a un effetto o alla concentrazione conservano la propria risoluzione. Vantaggio, svantaggio, dadi aggiuntivi, modificatori sconosciuti e richieste senza un turno verificabile restano da risolvere al tavolo.

Nelle richieste di prova di caratteristica o abilità, Il Dungeon Master può indicare il compito oppure selezionare lo strumento pertinente dal catalogo della campagna. La prova applica il grado di competenza più alto tra quelli pertinenti. Nelle regole 2024, chi è competente sia nell’abilità sia nello strumento effettua la prova con vantaggio, combinato con Aiutare e le altre condizioni del tiro. Per concedere Aiutare con uno strumento del catalogo, la scheda di chi aiuta deve includere la competenza corrispondente. Una descrizione libera dello strumento continua a permettere ad Aiutare di collegarsi alla stessa descrizione in un altro comando. Il giocatore registra un solo totale fisico con la modalità risultante.

Una fonte qualificata può aggiungere o sottrarre dadi fisici una sola volta al prossimo tiro salvezza del personaggio, anche per mantenere la concentrazione. La richiesta pendente mostra i dadi disponibili. Il giocatore li tira al tavolo e li include nel totale. La prima risposta confermata li consuma. Aprire o annullare una richiesta li lascia disponibili. Se nel frattempo il contributo è scaduto, è stato soppresso o è già stato usato da un’altra risposta, RTDungeon chiede di ricontrollare il totale. Correggere una risposta confermata conserva i dadi del tiro originario.

Il Dungeon Master può richiedere da Magic il tiro salvezza del destinatario dichiarato e poi collegare la risposta registrata in RTDungeon. Magic conserva l’identità della richiesta, il totale già confermato e la modalità effettiva del tiro, anche quando vantaggio e svantaggio si annullano. La trascrizione manuale resta disponibile. Il collegamento e la trascrizione lasciano intatti i dadi monouso. Nel pannello PF il tiro salvezza contro morte consuma i dadi ancora disponibili per tutti i TS soltanto alla registrazione. Il d20 naturale conserva i suoi esiti speciali.

Per le creature dell’incontro i dadi monouso dedicati alla concentrazione si confermano nel tiro della creatura interessata. La CD usa il danno finale dopo le difese. La modalità assistita lascia la decisione al Dungeon Master.

Quando un’azione o un soffio di una creatura richiede un tiro salvezza in Combattimento, Il Dungeon Master vede la modalità e i dadi disponibili per ogni bersaglio. La conferma conserva il totale fisico e una ricevuta per bersaglio, anche se il tiro riuscito evita ogni danno. Per un attacco sostitutivo contro un personaggio, Combattimento usa il tiro già registrato in RTDungeon o il fallimento automatico confermato dal Dungeon Master. Per un bersaglio creatura la conferma usa il tiro dell’attacco sostitutivo. Il consumo avviene nella stessa transazione dell’esito e il dato del personaggio compare nel suo storico.

Per un effetto che concede un tiro a fine turno, la finestra identifica la creatura, l’effetto e l’abilità. Combattimento mostra i dadi disponibili e registra il totale e l’eventuale conclusione dell’effetto insieme. Se il tiro fallisce, l’effetto resta e il dado monouso già usato non torna disponibile alla finestra successiva. I personaggi rispondono alla richiesta collegata in RTDungeon. Un fallimento automatico si registra senza tiro, senza totale e senza usare i dadi monouso.

Per le reazioni al danno, la conferma usa i bersagli dell’opportunità aperta dal danno registrato. Il tiro e gli eventuali danni o condizioni della reazione sono registrati insieme.

L’urto di una sfera usa il bersaglio, la sfera attiva e il turno in corso. Il tiro a fine turno usa la propria opportunità. La conferma registra il danno e consuma il dado monouso disponibile insieme. Fuori area chiude l’opportunità senza tiro.

## Chat privata

Ogni giocatore condivide una sola conversazione con tutti i Dungeon Master della campagna. Ogni messaggio conserva autore, ruolo, sessione e timestamp. Prima dell’invio soltanto chi ha caricato un allegato può ritrovarlo e scartarlo nel compositore. Dopo l’invio le citazioni e gli allegati vengono rivalutati alla lettura. Il compositore e la cronologia supportano risposte, ricerca, filtri per sessione e messaggi fissati. L’autore può modificare i propri messaggi. Il Dungeon Master può fissarli e revocarli. Lo storico amministrativo delle correzioni rimane riservato.

Il controllo **Fuori sessione**, nella Chat del Dungeon Master, regola i nuovi invii narrativi e le risposte fra sessioni. Per impostazione iniziale sono consentiti. La consultazione autorizzata e la preparazione delle bozze rimangono disponibili. Una richiesta strutturata di tiro si prepara in Interazioni.

## Preparare una presentazione

In Libreria, **Media della libreria** permette di caricare immagini e video privati. In Diretta scegliere **Sequenza multimediale**, aggiungere segmenti e impostare durate, inquadrature ed effetti. Il cursore della timeline permette di controllare un passaggio preciso. **Anteprima** riproduce la bozza sul dispositivo del Dungeon Master. Dopo **Pubblica**, i destinatari autorizzati possono preparare il contenuto. **Avvia** avvia la timeline condivisa.

Il Dungeon Master può mettere in pausa, spostare la posizione o terminare la riproduzione. Un intervento su parte dei destinatari crea una timeline distinta per quel gruppo. La modalità cinematografica occupa la superficie di gioco fino alla conclusione. I riscontri dei dispositivi sono separati dalle ricevute di invio e lettura. [Tempi, controlli e compatibilità](synchronized-live.md)

## Estensioni successive

Definizione, revisione, pubblicazione, destinatario e risposta sono entità separate. Il Narrative Engine usa queste identità per proseguire un percorso dopo una risposta, un reveal o una sequenza. Il Dungeon Master può preparare il percorso in Blocchi o Nodi dalla Libreria. La Mappa resta riservata al VTT. [Contratto del ciclo](session-cycle-v05.md)

## Esperienze interattive

In Libreria il Dungeon Master sceglie **Nuova esperienza**, compone i blocchi e avvia una simulazione privata. In esecuzione ogni personaggio riceve i contenuti e le richieste del proprio percorso in Diretta. Il monitor permette di seguire risposte, tiri fisici, scadenze, votazioni e reveal, o di assumere la conduzione di un’esperienza sospesa. [Guida al Narrative Engine](narrative-engine.md) · [Esempi per il tavolo](narrative-primitives.md#esempi-nel-block-editor)

## Narrative Studio

In Libreria il Dungeon Master può scegliere Blocchi o Nodi, partire da un modello e osservare il percorso simulato sul canvas. [Guida a Narrative Studio](narrative-studio.md)
