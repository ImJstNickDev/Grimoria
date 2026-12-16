# Inventario ed economia

Apri **Scheda → Inventario**. La Borsa mostra le monete fisiche. Le liste Armi ed Equipaggiamento mostrano ciò che il personaggio possiede oggi. Seleziona un bene per consultarne la descrizione, le regole disponibili e le azioni consentite. La stella aggiunge l’arma agli Elementi offensivi della pagina Generale. I tiri e i danni dell’attacco si risolvono al tavolo.

## Usare un bene durante la sessione

**Equipaggia** attiva i contributi qualificati. Il calcolo della CA combina la formula applicabile e i contributi ammessi, fra cui lo scudo. Disequipaggiare ripristina la formula pertinente. La competenza e la maestria dell’arma dipendono dal personaggio. Un modificatore che deve restare segreto può cambiare il totale mostrato in scheda mantenendo riservata la fonte.

**Utilizza** mostra il costo. Per una pozione di guarigione qualificata tira i dadi fisici indicati, inserisci il totale, verifica il riepilogo e conferma. Consumo e cura sono registrati nella stessa transazione. Per gli utilizzi risolti al tavolo la scheda registra il consumo o la spesa delle cariche. La descrizione dell’oggetto indica gli ulteriori passaggi da risolvere.

Ogni bacchetta conserva il proprio saldo di cariche. Inventario e Risorse leggono lo stesso contatore e applicano la sospensione dell’oggetto alla spesa. Per spendere una carica da Risorse servono sia il permesso di usare l’oggetto in Inventario sia il permesso di consumare risorse. La regola della fonte determina il recupero. Il Dungeon Master può correggere un saldo motivando l’intervento. Per acquisire una sintonia il server verifica il riposo breve attestato e le condizioni applicabili. La sezione Sintonia mostra capacità e occupazione. Il Dungeon Master può motivare un’eccezione nel dettaglio.

**Attiva l’effetto** richiede la presenza dell’oggetto prevista dal profilo e la conferma dell’azione. Nell’incontro usa la disponibilità e il turno registrati. Fuori dall’incontro il Dungeon Master gestisce il tempo trascorso nella scheda Effetti. **Dissolvi l’effetto** compare quando la fonte permette di chiuderlo volontariamente. La soppressione sospende i benefici senza fermare il conteggio. Dopo l’uso Il Dungeon Master sceglie **Attesta l’alba** per ripristinarlo. Lo stato dell’uso e il progressivo dell’alba seguono l’esemplare dopo un trasferimento.

### Leggere prezzi e pesi

Il dettaglio mostra il valore e il peso di una singola unità. Se la fonte non specifica il peso, il campo rimane assente. Un bene `equipment` può indicare `pricePeriod: "day"` insieme a `cost` per mostrare **Prezzo al giorno**. Il prezzo rimane indicativo e la scheda non effettua addebiti periodici.

Con `weightWhen: "full"`, `weightLb` descrive il **Peso a recipiente pieno**. Il livello di riempimento rimane al tavolo. Quando un oggetto eredita il peso dalla base, eredita anche questa precisazione. Chi imposta un peso proprio specifica di nuovo la condizione, se pertinente.

### Aprire un pacco

Una dotazione con contenuto fisso entra nell’inventario come pacco chiuso. Dal dettaglio scegli **Apri il pacco**, indica quanti pacchi aprire e verifica il contenuto nel riepilogo. La conferma scala i pacchi e aggiunge i componenti dell’esatta fonte nello stesso aggiornamento. La quantità di ciascun componente è quella dichiarata per pacco, moltiplicata per i pacchi aperti.

Nei Content Pack il marcatore `data.fixedPackage` appartiene a un bene `equipment`. I suoi `grants` elencano da 1 a 64 componenti di tipo `entry`. La quantità predefinita è uno. Se un componente è a sua volta un pacco, rimane chiuso. Più dotazioni possono includere lo stesso pacco. L’importazione rifiuta i cicli con `package_cycle`.

Per esempio, un corredo può contenere dieci fogli e un astuccio chiuso. L’operazione `openPackage` su due corredi consegna venti fogli e due astucci. Se un componente è inaccessibile, l’inventario resta invariato e l’errore non ne rivela il nome.

## Assegnare o identificare

Il Dungeon Master sceglie **Assegna**, seleziona un bene del Compendium oppure prepara un oggetto personalizzato. Può impostare l’aspetto visibile, i dati meccanici supportati e le proprietà riservate. Le istanze con cariche o sintonia hanno identità indipendenti. Le quantità impilabili si possono separare. L’unione verifica definizione, stato, provenienza e conoscenze applicabili.

Per dividere **50 MO** fra i destinatari, scegliere *Un totale da dividere*. Per assegnare **50 MO a ciascuno**, scegliere *A ciascun personaggio*. Verificare le quote nominali del riepilogo prima di confermare. Per un totale indivisibile, le unità residue seguono l’ordine stabile degli identificatori dei personaggi. La quota zero lascia invariato l’inventario.

Per preparare un anello misterioso, scrivi «Anello d’argento» nel nome visibile e registra il nome reale fra le proprietà riservate. Dal dettaglio, **Gestione del Dungeon Master → Gestisci rivelazioni** permette di scegliere proprietà, destinatario e concessione o revoca. L’identificazione segue il personaggio e l’iscrizione corrente alla campagna. Un nuovo proprietario riceve la propria vista dell’istanza. Una revoca governa le letture successive. La persona che ha già letto una proprietà può ricordarla.

**Personalizza** modifica l’aspetto dell’esemplare. **Salva definizione** permette di riutilizzare un oggetto personalizzato attraverso il Compendium della campagna. Le regole scritte in prosa restano affidate al tavolo.

## Gestire la Borsa

Da **Borsa → Gestisci**, scegli l’operazione, quantità, denominazione e motivazione. Per un trasferimento indica il destinatario. Prima della conferma il server esegue il calcolo sul saldo corrente e restituisce le denominazioni prima e dopo l’operazione. Le monete di platino, oro, electrum, argento e rame valgono rispettivamente 1.000, 100, 50, 10 e 1 unità di rame. La contabilità usa interi con limiti verificati.

Una spesa può utilizzare altre denominazioni e restituire il resto. Il comando Converti esegue un cambio esplicito quando ammesso al tavolo. Un trasferimento di valuta accredita il destinatario e addebita il mittente nello stesso commit. Il giocatore consulta i propri movimenti recenti. Le entrate e le correzioni richiedono l’autorità del Dungeon Master.

## Offrire, lasciare, raccogliere

Dal dettaglio scegli **Offri**, seleziona personaggio e quantità. Il bene rimane al mittente fino all’accettazione. La quantità offerta resta utilizzabile. Un’offerta divenuta ineseguibile si può rifiutare o annullare. Il destinatario può rispondere dalla notifica o riaprire **Inventario → Offerte**. Un trasferimento conserva cariche e personalizzazioni e termina i legami di equipaggiamento e sintonia del proprietario precedente.

Con **Lascia** un bene passa nel deposito contestuale. Il Dungeon Master prepara una cassa da **Depositi → Prepara un deposito**, aggiunge beni e monete, poi sceglie disponibilità e pubblico. I giocatori autorizzati possono raccogliere anche una quantità parziale. Quando due persone prendono l’ultimo esemplare, la seconda vede il conflitto e può consultare lo stato aggiornato.

## Ricompensa narrativa

In Libreria scegli il modello **Ricompensa narrativa**. Nel ramo di successo della prova fisica di Investigazione configura **Applica una conseguenza → Assegna oggetto**, quindi un secondo blocco per le 50 MO. Configura l’indizio nel ramo di fallimento. Blocchi e Nodi condividono il pannello proprietà. Prova due esiti con partecipanti virtuali e controlla le quote nel monitor prima di pubblicare.

Una ricompensa personale si applica ai partecipanti del percorso che raggiunge il blocco. Per distribuire un unico totale di gruppo dopo percorsi individuali, inserisci una convergenza **Riunisci il pubblico** prima della conseguenza. Il validatore segnala una ripartizione ambigua. Le esperienze salvate conservano i parametri originari, comprese le ricompense di Ispirazione Eroica.

## Contratti di dominio

Le nuove schede inizializzano le istanze dalle scelte di costruzione. Per le schede precedenti il dominio importa i dati operativi una sola volta e conserva l’origine. L’avanzamento rivaluta le regole senza rigenerare gli acquisti iniziali. I riferimenti al Compendium fissano pacchetto, versione, voce e revisione. Un saldo storico di cariche con più possibili destinatari richiede una riconciliazione esplicita.

L’API della scheda espone `/characters/{character}/inventory` sotto la campagna. Il GET è una proiezione autorizzata. Il POST richiede identità di comando, revisione, sessione ed epoca di membership. Il POST su `/preflight` usa le stesse verifiche in una transazione annullata. Un retry dopo risposta persa ripete l’identico comando. La cronologia registra eventi aggiuntivi e le invalidazioni dell’outbox aggiornano soltanto i client autorizzati.

Combat potrà leggere statistiche e disponibilità dalla proiezione effettiva. Un futuro VTT potrà associare una posizione all’identificatore di deposito e utilizzare i comandi di raccolta. Per gli effetti narrativi `gameAction` delega ai comandi Inventario e conserva la relazione con attivazione, pubblico e ricevuta. La simulazione usa il riparto del dominio su personaggi virtuali. [Copertura delle regole](../contracts/rules/README.md) · [Aggiornamento e backup](deploy.md#aggiornare-alla-v057) · [Evidenze della qualifica](evidenze/v057/README.md)

## Ricariche, ultimo utilizzo e studio dei grimori

Il Dungeon Master può attestare un’alba o un recupero giornaliero previsto dalla definizione dell’oggetto. Dal dettaglio dell’esemplare, scegliere **Attesta la ricarica**, indicare il progressivo dell’evento confermato al tavolo. Per una ricarica fissa Grimoria usa la quantità dichiarata dall’oggetto. Se la ricarica richiede un dado, inserire il totale del tiro fisico con il modificatore previsto. Il server verifica il valore e limita il recupero alla capienza residua dell’esemplare. Il progressivo già attestato resta registrato dopo un trasferimento. Un riposo ordinario segue le proprie regole di recupero.

Quando una spesa esaurisce le cariche, Grimoria applica le conseguenze deterministiche dichiarate. Con un esito fisico o deciso al tavolo, l’esemplare rimane nell’inventario con l’azione **Risolvi l’ultima carica**. Il Dungeon Master attesta gli esiti al tavolo. La distruzione conserva l’identità e lo storico dell’esemplare. La perdita della proprietà a cariche conserva l’oggetto fisico.

Un’arma a due mani può restare equipaggiata insieme a uno scudo. Per usarla in un tiro fisico, Il Dungeon Master seleziona l’esemplare e attesta la presa. Il gioco tiene conto delle mani già occupate e delle eventuali eccezioni dichiarate dal profilo dell’arma. [Impugnatura durante il tiro](combat-encounters.md#posizione-in-sella-e-impugnatura)

Per sostituire una magia preparata, equipaggiare il proprio grimorio e verificare la sintonia. In **Studia il grimorio** scegliere la magia da sostituire e una di quelle ammesse nel libro. Confermare di avere impugnato e studiato il grimorio per un minuto. Il server verifica le selezioni, il limite della classe, la scuola quando prevista e addebita una carica dell’esemplare nello stesso aggiornamento. Le magie ottenute da una fonte indipendente rimangono accessibili secondo le regole di quella fonte. Per i libri che estendono la lista della classe durante la sintonia, la disponibilità della magia non nativa segue l’esatto esemplare che ha permesso la sostituzione.

Lo studio richiede una magia diversa da quelle già preparate per la classe. Le versioni e le revisioni di una stessa voce dello stesso pacchetto contano come un’unica magia ai fini della scelta. Una sostituzione valida acquisisce il riferimento esatto dichiarato dal grimorio.

### Trascrivere una magia

Nei grimori con profilo di trascrizione, scegli una magia da un altro esemplare accessibile e in sintonia. Il server verifica la lista nativa e la cerchia del Mago dichiarato dal libro. Il preventivo indica il tempo e il costo effettivi. La tariffa da copia di riserva si applica a una magia già trascritta dallo stesso personaggio. Le copie di partenza mantengono le magie registrate alla scoperta.

Il giocatore autorizzato conferma il tempo trascorso e paga dalla propria Borsa. Il Dungeon Master può attestare i materiali già consumati motivando l’operazione. La conferma registra la magia sull’esemplare e il movimento di Borsa applicabile nella stessa transazione. Lo studio successivo usa la nuova magia solo se l’esemplare soddisfa ancora i requisiti e la magia rientra nella scuola dello studio. La trascrizione aggiunge una scelta nel libro. La sostituzione di una preparazione richiede la spesa della carica attraverso **Studia il grimorio**.

I libri dichiarano le tariffe base della classe. Un talento o un privilegio acquisito può dichiarare un divisore di tempo e costo per una scuola attraverso `data.spellbookRecordingModifier`. Il preventivo applica il modificatore alla classe, alla scuola e alle revisioni esatte. Se più modificatori competono per lo stesso preventivo o una concessione della classe appartiene a una release storica incompatibile, quel preventivo richiede una verifica al tavolo. Le magie trascritte seguono l’esemplare con le sue revisioni e autorizzazioni quando passa a un altro proprietario.

La trascrizione da pergamena, il ripristino da una lista preparata e i vantaggi legati all’uso della Penna del Mago richiedono le rispettive procedure al tavolo. Il Mago che ha acquisito la Penna può continuare a usare la trascrizione con inchiostro ordinario.

Le revisioni dei pack con le nuove dichiarazioni espongono i comandi corrispondenti. L’adozione delle release e l’eventuale aggiornamento di una singola acquisizione seguono il percorso del Compendium. I saldi degli esemplari già posseduti rimangono dati storici indipendenti dalla capienza iniziale della nuova definizione.
