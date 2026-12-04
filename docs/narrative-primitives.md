# Registro delle primitive narrative v0.5.5

Il [registro v1](../contracts/narrative/registry.v1.json) guida le modalità Blocchi e Nodi e il validatore del server. Ogni blocco produce un nodo con identificativo stabile, versione della primitiva e parametri. Le uscite sono connessioni nominate. Lo stesso grafo alimenta l’esecuzione reale e la simulazione privata. La matrice copre il registro iniziale. Il lavoro sulla libreria estesa e sulle ulteriori conseguenze resta nelle [issue #394](https://github.com/ImJstNickDev/Grimoria/issues/394) e [#397](https://github.com/ImJstNickDev/Grimoria/issues/397).

| Blocco v1 | Categoria | Parametri e ingressi | Uscite e comportamento | Scenari e limiti |
| --- | --- | --- | --- | --- |
| `publish` · Pubblica in Diretta | Contenuti e media | Contenuto Live incorporato oppure documento e versione della Libreria. Presentazione forzata e inventario facoltativi. | `next` dopo la conferma. Per una sequenza può attendere l’esito di Synchronized Live e usare `interrupted`. | A, D, E, L. Esegue per pubblico autorizzato. La riproduzione e i riferimenti seguono i rispettivi servizi. |
| `reveal` · Rivela un segreto | Segreti | Titolo, descrizione visibile, testo, codice, identità oppure documento o immagine della Libreria. Modalità giocatore, Dungeon Master o immediata. Scheda, sovrimpressione o schermo intero, transizione e inventario facoltativi. | `next` dopo la pubblicazione autorizzata. Produce una ricevuta con istante di rivelazione e riferimento alla pubblicazione, se disponibile. | A, C, D, L. Prima dello sblocco il giocatore riceve solo titolo, descrizione e configurazione visiva. Il Dungeon Master può sbloccare tutto il pubblico del percorso o i singoli destinatari. |
| `prompt` · Chiedi una risposta | Interazioni e gruppo | Testo, numero, conferma, scelta singola, insieme di scelte o voto. Avanzamento individuale, sincronizzato, controllato dal Dungeon Master o temporizzato. Quorum, scadenza, modalità di risoluzione e visibilità configurabili. | `next`, eventuali `option:<id>`, `timeout`, `abstained`, `declined` e `cancelled`. Consolida una sola volta e può memorizzare la risposta in una variabile. | B, C, D, F, G, H. Il quorum conta risposte, astensioni e rifiuti. La soglia minima dei voti conta solo i voti validi. |
| `roll` · Richiedi un tiro fisico | Dadi fisici | Caratteristica, abilità, salvezza, iniziativa o tiro personalizzato. Statistica qualificata, modificatore, vantaggio o svantaggio, CD privata o pubblica. Avanzamento automatico o conferma del Dungeon Master. | `success` o `failure`, con `timeout` e `cancelled` facoltativi. Può memorizzare totale ed esito per destinatario. | A, D, F, G. Riceve il totale del servizio dei tiri fisici. |
| `set` · Imposta una variabile | Variabili | Variabile dichiarata e valore compatibile. Imposta, incrementa o decrementa. | `next` dopo l’aggiornamento. Il calcolo numerico verifica la disponibilità e i limiti prima di scrivere. | A, C, D. Le scritture condivise dopo una divergenza richiedono un punto di sincronizzazione. |
| `audience` · Seleziona i personaggi | Pubblico | Uno o più personaggi attivi scelti dal Dungeon Master. | `yes` riceve i personaggi scelti del percorso. `no` riceve gli altri partecipanti dello stesso percorso. | D. Un nome selezionato fuori dal pubblico iniziale non acquisisce accesso. I due gruppi possono convergere a un punto di sincronizzazione. |
| `branch` · Valuta una condizione | Logica | Una o più condizioni tipizzate, con confronti, appartenenza, presenza e composizione AND/OR. | `yes` o `no`. Se la condizione legge valori individuali, il motore la valuta per destinatario. | A, C, D. Prima di confrontare una variabile che potrebbe essere vuota, usa il controllo Ha un valore. |
| `wait` · Attendi | Tempo e controllo | Durata in millisecondi, condizione, segnale dichiarato o conferma del Dungeon Master. | `next` alla risoluzione dell’attesa. | D, F, G. Il tempo reale è indipendente dal Game Clock. Il Dungeon Master può aggiornare i valori semplici già citati in una condizione in attesa. |
| `sync` · Riunisci il pubblico | Gruppo | Pubblico dei percorsi ancora attivi. | `next` quando tutti i percorsi ancora attivi raggiungono lo stesso punto. | D. Un percorso già terminato è escluso. Due punti diversi dopo la stessa divergenza vengono respinti in validazione. |
| `endProgram` · Concludi la presentazione | Contenuti e media | Pubblico corrente della pubblicazione di questa esecuzione. | `next` dopo il comando Program. | E, F. L’operazione è limitata alla pubblicazione dell’esperienza. |
| `gameAction` · Applica una conseguenza | Character Runtime | `grantHeroicInspiration` per i partecipanti del percorso. | `next` solo dopo il comando di dominio. Un errore resta ritentabile con lo stesso identificativo dell’effetto. | L. La simulazione registra l’effetto senza assegnare Ispirazione nel gioco. |
| `end` · Concludi il percorso | Controllo | Percorso corrente. | Conclude il percorso. L’istanza termina quando sono conclusi tutti i percorsi attivi. | Tutti gli scenari. È possibile conservare contenuti nell’Inventario narrativo se il relativo blocco lo prevede. |

## Variabili, risposte e attese

- I tipi disponibili sono booleano, intero, numero, testo, scelta singola, insieme di scelte, risultato di tiro e riferimento tipizzato. L’istanza condivide le variabili di gruppo. Le variabili individuali appartengono al personaggio autorizzato. Un’attivazione mantiene le proprie risposte provvisorie fino alla chiusura.
- Una variabile priva di valore resta assente. Un’espressione può verificarne la presenza. Se una lettura necessaria incontra un valore assente, il monitor indica il blocco e la variabile. La stessa regola vale per incremento e decremento.
- Il Dungeon Master può fissare una scadenza e scegliere se attendere una decisione, usare le risposte ricevute, adottare un’opzione dichiarata o annullare. Pareggio e voti insufficienti richiedono una decisione esplicita. Una correzione autorizzata dopo la chiusura rimane nello storico lasciando invariato l’esito già usato dal grafo.
- La visibilità dei voti parte da Privati. La modalità aggregata calcola i conteggi sul server e li pubblica dopo la chiusura delle risposte, con almeno tre voti validi. La modalità Singole risposte divulga esplicitamente le risposte agli autorizzati della stessa interazione.
- La pausa congela le durate e le scadenze di risposta del runtime. Alla ripresa, il server le sposta del tempo trascorso in pausa. L’esito di una presentazione resta governato dalla timeline di Synchronized Live. L’istanza scade al trentesimo giorno reale anche se sospesa. Se il Dungeon Master che ha avviato l’istanza perde l’autorizzazione, il motore la sospende prima di altri effetti. Per riprenderla, un Dungeon Master autorizzato deve assumere la responsabilità dell’esecuzione.
- I limiti del formato v1 sono 256 KiB, 180 nodi, 720 connessioni e 64 variabili. Una condizione ammette fino a sei livelli e da due a otto clausole per gruppo. Una richiesta può scegliere tra due e sedici opzioni. Per una scelta multipla il Dungeon Master può fissare minimo e massimo di selezioni. Server e modulo del giocatore applicano entrambi i limiti. Una durata o scadenza configurabile può arrivare a sette giorni.
- L’istanza ammette fino a 100 destinatari, 4.096 attivazioni di blocchi e 512 richieste o effetti di dominio. Il server cede il controllo dopo 160 operazioni automatiche nella stessa iterazione. Un grafo ciclico viene rifiutato prima dell’avvio.

## Esempi nel Block Editor

**Il sigillo del corvo (A).** Inserisci Pubblica in Diretta e scrivi la descrizione della porta. Aggiungi Richiedi un tiro fisico, seleziona Abilità e Arcano, imposta Classe Difficoltà 15 e visibilità Il Dungeon Master. Se vuoi valutare il totale in un blocco separato, salva il risultato nella variabile individuale `prova` e fai convergere le uscite del tiro su Valuta una condizione. Scegli il campo Totale di `prova` e la condizione maggiore o uguale a 15. Su Successo inserisci Rivela un segreto con il messaggio del corvo. Su Fallimento pubblica in Diretta una visione della porta chiusa. Concludi entrambi i percorsi. In anteprima prova valori 17 e 13 su due personaggi.

**Il bivio (B).** Inserisci Chiedi una risposta, scegli Votazione e crea Ponte, Guado e Sentiero. Scegli Alla scadenza, indica trenta secondi e seleziona Elabora le risposte ricevute. Consenti le modifiche, lascia Privati e instrada le opzioni verso tre contenuti diversi. In anteprima lascia un partecipante offline, modifica un voto e prova un pareggio. Dal monitor, Il Dungeon Master può selezionare un esito oppure annullare la richiesta.

**La parola dimenticata (C).** Crea una variabile individuale di testo `parola`. Chiedi una risposta di tipo Testo e salvala nella variabile. Inserisci Valuta una condizione e confronta `parola` con la risposta preparata. Nel ramo vero, rivela l’identità in una scheda con l’animazione Sigillo arcano. Nel ramo falso mostra un indizio. Concludi i due percorsi.

**Visioni individuali (D).** Chiedi una scelta individuale, collega le opzioni a due documenti diversi e fai convergere entrambi su Riunisci il pubblico. Dopo la convergenza, pubblica il documento condiviso. Prova il percorso con uno dei tre personaggi che risponde dopo gli altri.

**Presentazione cinematografica (E).** Pubblica una sequenza della Libreria e seleziona Attendi la fine della riproduzione. Collega Prosegui a una domanda e Riproduzione interrotta a un testo alternativo. Concludi la presentazione prima di ricominciare a pubblicare. Prova la conclusione naturale e la sostituzione del Program per un solo personaggio.

**Intervento e ripresa (F–H).** Prepara un’attesa con conferma del Dungeon Master e una richiesta con scadenza. Dal monitor sospendi l’esperienza, consulta le risposte, decidi l’avanzamento e riprendi. Verifica che il personaggio ritrovi la propria richiesta dopo riconnessione. Revoca un destinatario e controlla che il nuovo personaggio non riceva il percorso o le rivelazioni.

**Anteprima privata (L).** Prepara una pubblicazione, una rivelazione, una domanda e l’Ispirazione Eroica. Avvia la simulazione con due personaggi di prova, verifica rami ed effetti e controlla il Program e Character Runtime reali prima e dopo.

## Evidenza nel runtime

I [test del motore](../crates/server/src/platform/narrative/engine/machine/tests.rs) eseguono il compilatore e l’interprete usati dal server. Coprono risposte individuali e convergenza, rivelazione mirata, totale del tiro e CD privata, riconnessione tramite serializzazione dello stato, scadenza e pausa, pareggio e correzione, sostituzione parziale di una sequenza, revoca, espressioni tipizzate e retry. La [prova HTTP sul database migrato](../tests/runtime/narrative-consequence.mjs) verifica l’Ispirazione reale e simulata, il consumo del beneficio, il replay e il recupero di una ricevuta di rivelazione fuori dall’inventario. La qualifica integrata verifica separatamente l’autorizzazione dei comandi, le pubblicazioni reali, i client e la persistenza del server.

## Preset e modelli della v0.5.6

Le dodici primitive restano alla versione 1. I preset seguenti inizializzano parametri modificabili. La matrice dei sette modelli e le istruzioni per provarli si trovano nella [guida a Narrative Studio](narrative-studio.md#iniziare-da-una-storia).

| Primitiva | Preset | Configurazione iniziale |
| --- | --- | --- |
| roll | Prova di Percezione, Tiro salvezza su Saggezza | Abilità Percezione CD 15 o salvezza Saggezza CD 13, tiro fisico e CD privata. |
| prompt | Scelta individuale, Votazione privata | Due strade, avanzamento individuale o voto di gruppo privato modificabile. |
| reveal | Sigillo arcano, Reveal del Dungeon Master | Messaggio aperto dal giocatore o identità sbloccata dal Dungeon Master. |
| wait | Conferma del Dungeon Master | Ripresa dal monitor. |
| publish | Attendi la presentazione, Visione cinematografica | Riferimento da scegliere in Libreria, attesa della timeline, eventuale Live cinematografico. |
| branch | Confronta il totale del tiro | Confronto con una soglia, variabile di tiro da selezionare. |
