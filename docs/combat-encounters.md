# Combattimento e incontri

## Preparare la sessione

Il Dungeon Master apre **Combattimento → Libreria** anche a sessione chiusa. Crea un incontro, sceglie il titolo e annota ciò che gli servirà al tavolo. Può cercare nel Compendium fra creature e PNG, usare una definizione Homebrew pubblicata nel catalogo oppure preparare una creatura improvvisata. Per distinguere tre miniature può assegnare un nome a ciascun esemplare. PF iniziali, visibilità, associazione a un controllore e gruppi si configurano nella preparazione.

### Rami di scena

Il Dungeon Master apre la fonte nel Compendium e seleziona **Rami della scena in Combattimento** quando l’incontro attivo offre un ramo. In Combattimento sceglie il ramo e lo conferma. Se la fonte lascia libera la disposizione, può sceglierla prima della conferma.

Il Compendium usa `GET /combat/scene-branches` per l’incontro attivo. Combattimento rilegge le opportunità con `GET /combat/{encounterId}/scene-branches`. Entrambe le richieste passano `releaseId`, `entryId` e `revision` del custode. Il comando `chooseSceneBranch` riceve quel riferimento in `source` e le chiavi `sceneId` e `branchId`.

Quando la fonte dichiara `quantityDice`, Il Dungeon Master vede la formula e i limiti in `quantityRange`. Dopo aver tirato al tavolo, inserisce il totale intero in `quantityTotal` e conferma il ramo. Il server convalida il totale contro la formula originale e verifica il limite di 150 partecipanti. I rami fissi usano `quantity` e rifiutano `quantityTotal`. Gli esemplari vengono creati alla conferma riuscita. Il Dungeon Master può rileggere formula e totale in `active.sceneChoices[].quantityRoll`.

Un ramo `introduceCreatures` presenta tutti i suoi gruppi in una sola scelta. Il comando usa `quantityTotals` per associare il risultato fisico a ciascun ID nello stesso ramo che richiede un dado. Gli altri gruppi mantengono le quantità della fonte. Il server autorizza tutti i profili, controlla il totale complessivo degli esemplari e crea tutti i gruppi in una transazione. La conferma rende indisponibili gli altri rami della stessa scena per l’incontro corrente. La scelta privata conserva profilo, risultato e partecipanti di ciascun gruppo in `active.sceneChoices[].slots`.

La scena fornisce la quantità e lega la creatura alla revisione esatta che contiene nome, punti ferita e CA di base. Gli esemplari entrano nell’incontro con visibilità privata, pronti per l’iniziativa ordinaria. La scelta registra account, comando e partecipanti. Ogni scena del custode può essere scelta una volta per incontro. La rimozione di un esemplare e il passaggio a un’altra revisione dello stesso custode conservano la scelta. Custodi appartenenti a pack distinti conservano occorrenze indipendenti. Le scene ripetibili richiedono un contratto di occorrenza distinto.

Il Dungeon Master può riprendere dallo storico un individuo già introdotto quando custode, ramo e creatura sono ancora autorizzati nella selezione attuale. Le proiezioni dei giocatori seguono le normali divulgazioni del combattimento. [Contratto delle fonti](../contracts/compendium/README.md#rami-operativi-delle-scene)

### Veicoli in un ramo

Il Dungeon Master può attivare un ramo `introduceVehicle` con lo stesso comando di scena. La scelta registra un esemplare separato dall’iniziativa delle creature, con il riferimento esatto al custode e al provider. Solo Il Dungeon Master riceve `active.vehicles` e i relativi esiti. Operazioni successive verificano di nuovo l’autorizzazione del custode e della release del veicolo.

In **Incontro attivo**, la sezione **Veicoli** apre il dettaglio dello scafo e delle armi. Il Dungeon Master registra un danno dal componente interessato e sceglie l’azione fisica disponibile in base alla preparazione dell’arma. Se l’incontro cambia prima della conferma, il comando va riaperto sui dati aggiornati. In caso di esito incerto, **Verifica l’operazione** invia di nuovo lo stesso comando.

`applyVehicleDamage` riceve `target: {vehicleId, component}` e le componenti di danno finale attestate per un singolo attacco o effetto. `component` ha `kind: "hull"` oppure `kind: "siegeWeapon"` con `weaponId`. Le parti seguono il formato dei PF, con `type` e `amount`. Lo scafo perde tutti i PF previsti dall’evento quando il totale raggiunge la soglia. Gli eventi inferiori sono superficiali e ciascuna arma conserva i propri PF.

`operateSiegeWeapon` riceve `vehicleId`, `weaponId`, `availableCrew`, `actionAttested` e `operation`. Il Dungeon Master dichiara l’equipaggio disponibile e un’azione ordinaria spesa al tavolo per ciascun passo. Può usare equipaggio collettivo o senza nome. `load` prepara l’arma, `aim` fissa il bersaglio e `fire` richiede `distanceFeet`, `attackDice` e, su un colpo, `damageTotal` ottenuto con i dadi fisici. Le attestazioni opzionali `otherAdvantage` e `otherDisadvantage` concorrono con lo svantaggio della gittata lunga. L’attacco usa la CA del componente mirato e l’arma torna scarica dopo il tiro. Un’arma a zero PF è fuori uso.

Il primo percorso copre attacchi contro componenti di veicoli già introdotti. L’incontro registra la meccanica fisica dichiarata dal Dungeon Master. Distanza, equipaggio e spesa delle azioni vengono dal tavolo. Navigazione, attivazione del timone, trasporto, collisioni, riparazioni e consumo di munizioni restano fuori dal profilo operativo.

### Posizione in sella e impugnatura

In **Incontro attivo**, Il Dungeon Master può registrare **Posizione in sella** con due partecipanti presenti. La posizione termina allo smontaggio attestato o quando uno dei due esce dall’incontro. Il giocatore riceve solo lo stato del proprio partecipante. Chiamata, controllo e disponibilità di una cavalcatura restano fatti distinti. Idoneità fisica, movimento e caduta si risolvono al tavolo.

In Inventario si possono equipaggiare insieme uno scudo e un’arma a due mani. Per un tiro fisico che richiede due mani occorre prima liberare la mano occupata dallo scudo. Se il profilo consente l’uso a una mano in sella, il personaggio può attaccare con lo scudo equipaggiato quando la posizione è attestata. Lo stesso profilo passa alla variante che acquisisce la base esatta. Nel compositore dei tiri fisici Il Dungeon Master sceglie l’esemplare e il numero di mani usate. Quando la cavalcatura è al tavolo o fuori incontro può attestare la posizione solo per quel tiro. Questa attestazione lascia intatta la posizione registrata nell’incontro. [Contratto del profilo](../contracts/compendium/README.md#impugnatura-condizionale)

Uno scudo equipaggiato occupa una mano. Un’arma con presa attestata per l’esemplare e la revisione correnti occupa almeno una mano. Un rilascio esplicito prova che quella mano è libera e l’arma rimane equipaggiata. Una semplice posizione di equipaggiamento, un’attestazione scaduta o una revisione diversa lasciano incerta l’occupazione. Il Dungeon Master può precisare al tavolo quante mani occupano gli altri oggetti, tenendo conto anche di quelli assenti dall’inventario. Il server confronta il totale attestato con il minimo osservato e il limite delle due mani.

Per un’arma la cui ripartizione difensiva richiede la presa, togliere l’arma dall’equipaggiamento, rilasciarla o perdere la sintonia sospende subito il bonus alla CA, anche durante il turno di un altro partecipante. Prima della scadenza, il Dungeon Master può attestare di nuovo la presa dell’esemplare equipaggiato e in sintonia. Il bonus torna con la ripartizione già scelta. All’inizio del prossimo turno proprio o alla chiusura dell’incontro la ripartizione termina. Il primo attacco qualificato nel nuovo turno offre una nuova scelta.

Per un’imboscata, aggiungi un capitano e tre sentinelle. Assegna alle sentinelle lo stesso gruppo di iniziativa. Il capitano ha una riga propria. Seleziona **Discover** e scegli quali identità e informazioni sulla salute i giocatori potranno vedere. Salva. La duplicazione crea una nuova definizione. All’avvio di ciascuna istanza il server registra la revisione scelta e assegna nuovi identificatori alle creature. Puoi quindi preparare una variante in Libreria mentre conduci l’originale.

## Tirare iniziativa

Apri la sessione, seleziona i personaggi presenti e avvia l’incontro. **Tirate iniziativa** apre la richiesta di tiro fisico di RTDungeon. Il giocatore inserisce il totale già modificato. Con 14 sul dado e +2 di iniziativa comunica **16**. Il Dungeon Master può inserire il risultato di chi è offline, correggere un totale, risolvere un pareggio cambiando l’ordine oppure annullare la raccolta. All’avvio dei turni le richieste ancora pendenti vengono ritirate.

Un famiglio può condividere la riga del controllore oppure avere un turno indipendente. In entrambi i casi conserva PF, effetti e disponibilità propri. Per una creatura con limiti particolari il Dungeon Master consulta la fonte e configura le restrizioni pertinenti.

### Aiutare con una creatura

Il Dungeon Master può registrare **Aiutare** per una creatura o un famiglio durante il suo turno, spendendo l’azione ordinaria dell’esemplare. La creatura può aiutare un personaggio giocante anche quando il famiglio ha una restrizione sugli attacchi. Una condizione che impedisce le azioni rende indisponibile Aiutare. Le forme di oggetto sono escluse dai ruoli di aiutante, beneficiario e avversario da distrarre.

Il Dungeon Master sceglie la fonte esatta. Il PHB 2014 richiede di attestare che la creatura può svolgere il compito e contribuire alla prova. Il PHB 2024 offre le abilità in cui il profilo attivo indica competenza. Gli strumenti delle creature richiedono un profilo di competenza dedicato. Per la distrazione Il Dungeon Master attesta il rapporto di avversario, la distanza entro 5 piedi dall’aiutante e la possibilità di distrarre il bersaglio. Il beneficio segue il primo tiro pertinente dell’alleato scelto nel 2014 o di un alleato indicato nel 2024.

Quando la creatura è registrata come cavalcatura, Il Dungeon Master conferma che agisce in modo indipendente per quell’Aiutare. Una cavalcatura controllata può scattare, disimpegnarsi o schivare. Il vantaggio di Aiutare si consuma sul tiro fisico compatibile prima dell’inizio del prossimo turno dell’aiutante. Se il beneficiario è una creatura con un attacco fisico ordinario, Il Dungeon Master registra i d20 nel turno di quell’esemplare. Il vantaggio entra nel calcolo della modalità contro l’avversario indicato e si consuma anche quando l’attacco manca. Nel 2014 si indica un singolo alleato. Nel 2024 il primo attacco compatibile di uno degli alleati indicati esaurisce l’aiuto.

## Condurre l’incontro

**Incontro attivo** raccoglie iniziativa, dettaglio del partecipante e registro. Espandi le sentinelle e selezionane una per registrare i danni a quella miniatura. La selezione rimane indipendente dal turno attivo. I personaggi fanno riferimento alla scheda corrente, comprese le modifiche a PF, equipaggiamento ed effetti. Per le creature il dettaglio usa lo stat block della revisione scelta. Le sezioni disponibili dipendono dai dati del manuale.

Nel dettaglio della creatura, Il Dungeon Master consulta le velocità del profilo attivo, il valore effettivo dopo gli effetti, il volo stazionario e le note da risolvere al tavolo. In **Movimento**, chi controlla il partecipante seleziona cammino, volo, scalata, nuoto o scavo fra le modalità disponibili. Il server sottrae il totale già speso nel turno dalla velocità della modalità scelta. Il Dungeon Master può correggere quel totale con una motivazione. Per una creatura prona, il comando di cammino registra il costo di strisciare o rialzarsi dopo conferma al tavolo. Con una nota di movimento, il comando chiede di confermare le condizioni del profilo al tavolo. Il volo di una creatura incapacitata secondo la stampa 2024 richiede di confermare una regola che lo permette quando manca il volo stazionario. Cadute, terreno e alternative di velocità condizionali si risolvono al tavolo.

Negli incontri avviati con il regolamento 2024, ogni **Scatto** aumenta soltanto la modalità scelta per quella azione. Vale anche per un personaggio giocante che ha una velocità speciale nella scheda. Due Scatti in modalità diverse incrementano ciascuno la propria modalità. La quota segue il valore effettivo di quella velocità anche se cambia durante il turno. La distanza già percorsa resta comune a tutte le modalità e si sottrae da ogni nuovo saldo. L’opzione **Determina la quota al tavolo** registra l’azione e lascia in sospeso la modalità e il relativo incremento. Gli incontri storici e i comandi precedenti privi della scelta conservano il tracciamento di cammino originale.

- Con cammino di 30 piedi e volo di 60 piedi, dopo uno Scatto in volo e 35 piedi volati rimangono 85 piedi in volo e zero a piedi.
- Con volo di 60 piedi e nuoto di 20 piedi, dopo uno Scatto in volo, uno Scatto in nuoto e 25 piedi volati rimangono 95 piedi in volo e 15 in nuoto.

Un effetto attivo può concedere un’azione aggiuntiva con una lista chiusa di usi. Chi controlla il partecipante apre **Azione aggiuntiva**, sceglie l’uso e conferma quanto svolto al tavolo. Scatto usa la stessa scelta di velocità del contatore ordinario. La disponibilità è personale e si rinnova all’inizio del turno del destinatario. La proiezione mostra gli usi ammessi senza esporre il riferimento della fonte. Gli attacchi, i tiri e l’uso degli oggetti seguono i rispettivi percorsi fisici.

Un privilegio può dichiarare `data.bonusActionOptions` con `version` pari a `1` e una o più alternative tra `dash`, `disengage` e `hide`. Usa questo campo per azioni indipendenti che spendono soltanto l’azione bonus. Combat verifica che il personaggio abbia acquisito la revisione fissata nella scheda prima di abilitare lo Scatto automatico. Se la fonte è riservata, il partecipante può usare l’opzione e vede una dicitura generica. Le capacità che richiedono risorse, condizioni o una finestra di attivazione seguono la propria procedura.

### Compagno Expert

Durante la preparazione, Il Dungeon Master può adottare come Expert una creatura dell’incontro che ha un blocco Compendium con GS fino a 1/2, PF e Dadi Vita. Sceglie la revisione della classe di Tasha dal Compendium della campagna e conferma la fiducia del gruppo, la lingua parlata inclusa nel profilo e il livello medio 1. Il Dungeon Master assegna il controllo mediante i comandi del partecipante. La media resta una dichiarazione del tavolo perché l’iniziativa corrente può includere solo una parte del gruppo.

Quando la media sale a 2, Il Dungeon Master registra un tiro del tipo di Dado Vita del profilo base. Il compagno guadagna un Dado Vita e aumenta i PF massimi del tiro più il modificatore di Costituzione, con un minimo di 1. I PF correnti conservano il valore registrato. **Richiama una creatura** continua la progressione dello stesso individuo dall’ultima partecipazione. Se la revisione acquisita di Azione Scaltra dichiara Scatto, il controllore lo registra nel contatore di azione bonus del compagno. Gli altri privilegi si risolvono al tavolo. [Tasha, Sidekicks, p. 142](../contracts/rules/README.md)

Per registrare il danno originale a una creatura, Il Dungeon Master può attestare la fonte del danno dopo aver risolto l’evento al tavolo. Quando il profilo lo richiede, il dialogo chiede se la fonte è magica, argentata o di adamantio, oppure quanta luce raggiunge il bersaglio. Un dato lasciato senza attestazione rimane indeterminato. Se il dato cambia l’esito, Combat richiede la decisione al tavolo. In modalità assistita Il Dungeon Master conferma il risultato prima di applicarlo. Il danno già finale viene registrato con il valore fornito. I giocatori ricevono soltanto le informazioni autorizzate sulla creatura.

Soltanto il Dungeon Master usa **Prossimo turno**, corregge l’ordine o conclude il combattimento. L’inizio di un giro incrementa il round. Un rinforzo collocato dopo il turno corrente può agire nello stesso giro se la sua riga deve ancora agire. Una riga inserita prima del cursore attende il giro seguente. **Salta** omette l’attivazione della prossima riga. Una riga già visitata conserva la propria attivazione anche se viene riordinata. Se modifichi un gruppo mentre agisce, la finestra già iniziata e le sue scadenze di fine turno restano legate ai membri che l’hanno aperta. Il nuovo gruppo stabilisce le finestre successive.

**Turno precedente** riporta il cursore su una visita registrata. Prossimo turno ripercorre le visite fino a quella corrente prima di aprirne una nuova. Il registro conserva la correzione. PF, cariche, oggetti consumati e disponibilità già utilizzate mantengono il valore consolidato. Per correggere uno di questi valori il Dungeon Master usa il relativo comando. La chiusura della sessione conclude anche l’incontro aperto.

Il Registro include i cambiamenti di PF, stato vitale, risorse e Ispirazione eroica registrati sulla scheda durante la partecipazione del personaggio nella stessa sessione. Se il personaggio viene rimosso e poi rientra, gli eventi del periodo di assenza restano nella cronologia di gioco. Il registro dell’incontro resta consultabile dopo la conclusione.

## Visibilità al tavolo

| Modalità | Ordine sul dispositivo del giocatore |
| --- | --- |
| Public | Mostra da subito le righe ammesse dalla visibilità del singolo partecipante. |
| Discover | Mostra ciascuna creatura ammessa al primo turno effettivo. Il server conserva la scoperta anche dopo una disconnessione o una correzione del cursore. |
| Hidden | Mostra i personaggi e le creature controllate pertinenti. Le transizioni fra due righe entrambe riservate non aggiungono segnaposto o posizioni alla lista. |

Il Dungeon Master può divulgare separatamente identità, iniziativa, salute qualitativa, condizioni e morte. Per una creatura con 36 PF massimi, **In salute** inizia a 25, **Ferito** comprende da 13 a 24 e **Morente** da 1 a 12. A zero PF il giocatore può continuare a vedere l’ultimo stato osservabile. **Morto** richiede la decisione esplicita del Dungeon Master e il relativo permesso di visibilità. Le qualifiche della salute servono a descrivere la scena al tavolo.

Chi riceve **Aiutare** vede il beneficio sul proprio partecipante. Il nome di chi aiuta compare quando il destinatario può già vederne l’identità nell’incontro e Il Dungeon Master ha concesso l’aiuto in forma pubblica. Il beneficio riservato resta utilizzabile anche con il nome nascosto.

## Il turno del giocatore

La barra sopra la navigazione presenta il turno corrente autorizzato. Espandila per consultare le righe visibili e le disponibilità del personaggio o della creatura controllata. Il tracciamento è facoltativo. Per esempio puoi registrare parte del movimento dopo avere spostato fisicamente la miniatura. La reazione è utilizzabile anche durante il turno altrui, se la fonte la consente. Si ripristina nella finestra del partecipante. La scheda continua a mostrare le statistiche effettive delle armi. Bersagli, dadi e risultati degli attacchi si risolvono al tavolo.

## Ricariche e fasi delle creature

Il Dungeon Master registra un uso dal dettaglio dell’esemplare. Il profilo della revisione stabilisce il numero di usi e la ricarica al riposo o al d6. Il d6 si comunica all’inizio del turno della singola creatura. La soglia indica quando il server ripristina gli usi consumati. Se un tratto richiede un tiro fallito o un’azione richiede un lancio, Il Dungeon Master conferma l’evento risolto al tavolo.

Il Dungeon Master apre la finestra leggendaria terminando il turno del partecipante pertinente. Le opzioni consumano il saldo dell’esemplare e il saldo torna al massimo al suo prossimo turno. Una scelta può richiedere uno stato o vincolare la prossima opzione. Il profilo può far entrare o uscire dallo stato usando la scelta. Le correzioni rimangono nel registro.

Una fase dichiarata dalla revisione interviene se un danno ridurrebbe la creatura a zero PF. L’anteprima mostra i PF della nuova fase. La conferma ripristina gli usi indicati e abilita le azioni mitiche nel saldo leggendario. Il Dungeon Master registra il tempo trascorso se la fonte prevede una scadenza e il riposo completato se il tratto può essere recuperato. Ogni esemplare conserva questi dati fra i propri turni e quando viene richiamato.

Una forma con PF propri può attivare la propria fase prima di tornare al corpo originale. Se la forma cessa, il danno eccedente può attivare la fase del corpo originale. Quando esaurire i PF temporanei termina la trasformazione, la fase si valuta sul corpo originale. Ogni profilo conserva il proprio saldo delle azioni e gli usi della fase.

Quando la scelta assegna PF temporanei fino al turno seguente, Il Dungeon Master può conservare il saldo precedente oppure sostituirlo con quello della scelta. All’inizio del turno dell’esemplare scade il residuo assegnato dalla scelta. I danni assorbono quei PF secondo la normale risoluzione e un saldo sostituito successivamente segue la durata della nuova fonte.

Quando la revisione dichiara un attacco collegato, Il Dungeon Master registra il bersaglio, il d20 fisico e l’esito al tavolo. Per una capacità ad area seleziona i bersagli coinvolti, registra il totale del tiro salvezza di ciascuno e immette i danni fisici una volta. Combat verifica gli intervalli dei dadi e determina la riduzione del danno per i tiri salvezza riusciti. Il Dungeon Master vede il risultato presso il bersaglio e lo applica una sola volta attraverso la normale risoluzione dei punti ferita, con difese e condizioni per quell’esemplare o personaggio.

Una rappresaglia dichiarata dalla revisione usa il profilo attivo quando Il Dungeon Master conferma il colpo. Nel dettaglio del bersaglio, applica il danno dal tiro fisico registrato. Attesta la distanza del colpo quando la fonte lo richiede e il tiro non la contiene. Per una capacità che reagisce anche al contatto, usa **Registra contatto** e seleziona chi ha toccato la creatura. La richiesta appare nel dettaglio della creatura che reagisce. Registra il totale dei suoi dadi fisici e applica il risultato dal dettaglio di chi ha innescato la rappresaglia. Combat conserva una sola risoluzione per ogni innesco e associa le richieste alla singola istanza.

Se la fonte prevede un contrattacco dopo un colpo, la creatura può reagire durante la visita in corso. Il Dungeon Master apre il dettaglio dell’esemplare colpito, verifica la portata e registra i d20 fisici e l’esito contro chi lo ha colpito. La reazione consuma la disponibilità anche in caso di mancato. Un attacco riuscito prepara il danno per l’applicazione ai PF del bersaglio. Il Dungeon Master vede le opzioni e il bersaglio nel dettaglio riservato.

Per una reazione al danno con un’area, Il Dungeon Master seleziona le creature che si trovavano nel raggio al momento del danno. Registra il totale di ciascun tiro salvezza fisico e il totale dei dadi di danno. La disponibilità spesa è quella dell’esemplare che reagisce e i risultati restano associati ai singoli bersagli. Il Dungeon Master li applica dal dettaglio dei rispettivi PF. Se la fonte impone una condizione sul TS fallito, la condizione viene registrata con il tiro e la durata viene conteggiata dai successivi inizi del turno che ha aperto la finestra.

Un attacco con ragnatela può trattenere il bersaglio e creare una ragnatela attaccabile con la propria CA, PF e difese. Il bersaglio può spendere un’azione nel proprio turno per registrare la prova fisica di Forza. Un successo o la distruzione della ragnatela rimuove il suo effetto. Il Dungeon Master vede i dati della ragnatela. Il bersaglio vede la prova per liberarsi.

Gli attacchi ordinari dichiarati dal blocco si registrano nel turno effettivo dell’esemplare e consumano l’azione anche quando mancano. Il Dungeon Master attesta la distanza al tavolo e Combat la confronta con la portata del profilo.

## Attacco sostitutivo da oggetto

Se il profilo attivo dell’esemplare abilita un **Attacco sostitutivo**, Il Dungeon Master può registrarlo dal dettaglio del portatore nel turno effettivo. Seleziona l’azione di Attacco e il bersaglio, attesta la distanza e indica quanti attacchi sono ammessi al tavolo. Sceglie il numero dell’attacco sostituito fra quelli disponibili. La stessa proprietà si può usare una volta nel turno. Combat associa la sostituzione all’azione registrata, conserva la dichiarazione del Dungeon Master e usa il modificatore di caratteristica previsto dalla fonte e il bonus di competenza del portatore per calcolare la CD.

Un personaggio riceve il tiro salvezza fisico in RTDungeon. Per una creatura Il Dungeon Master registra il totale nel dettaglio dell’attacco. Inserisce i danni fisici secondo i dadi indicati dalla fonte. La CD e il profilo registrati all’apertura governano il risultato anche se cambiano le statistiche del portatore. Il risultato compare nel dettaglio del bersaglio per l’applicazione autorizzata dei danni ai PF. Se il fallimento applica una condizione, Combat verifica l’immunità del bersaglio. La rimozione di un partecipante o la conclusione dell’incontro ritira le richieste in attesa.

## Rimozione di condizioni da oggetto

Con la proprietà attiva, Il Dungeon Master apre **Scegli una condizione** dal dettaglio del portatore. Seleziona un bersaglio a portata e l’istanza rimovibile, quindi attesta la distanza e la visibilità al tavolo. Grimoria spende l’azione prevista e termina quella sola istanza. Gli effetti che combinano la condizione con altre conseguenze richiedono una decisione al tavolo. Quando la fonte consente di curare una malattia, Il Dungeon Master ne risolve la cura al tavolo e registra l’azione in Combattimento.

## Colpi fisici e talenti

Il Dungeon Master può collegare il danno a un colpo fisico confermato da un personaggio contro una creatura dell’incontro. Combat legge le concessioni esatte acquisite dal personaggio e propone i benefici compatibili con le componenti del danno. Sul colpo il Dungeon Master può attestare uno spostamento di 5 piedi in uno spazio libero con le taglie richieste, sostituire la faccia fisica di un dado dell’attacco o applicare la riduzione di 10 piedi alle velocità. Il ritiro usa sempre la nuova faccia della componente selezionata. Se la componente partiva da zero, Il Dungeon Master attesta il subtotale senza quel dado.

Su un critico il profilo può concedere un dado fisico della componente richiesta, il vantaggio agli attacchi contro il bersaglio o lo svantaggio agli attacchi del bersaglio. Gli effetti durano fino all’inizio del prossimo turno dell’attaccante. Se il danno viene registrato più tardi, il turno del colpo determina l’uso e l’inizio successivo già trascorso chiude gli effetti temporanei. In presenza di più ristampe acquisite dello stesso beneficio, Il Dungeon Master sceglie la fonte usata sul colpo.

Il Dungeon Master registra i dadi con il danno originale e Grimoria applica le difese una volta al totale risultante. In forma di oggetto il bersaglio riceve il danno del colpo confermato secondo le regole della forma. Per i successivi attacchi fisici di una creatura, Combat propone la modalità dalle circostanze note e dalle attestazioni del tavolo. Il Dungeon Master registra uno o due d20 fisici secondo quella modalità.

## Durata degli effetti

Quando configuri una durata, scegli i round residui, il partecipante e la transizione prevista dalla fonte. Per un effetto di tre round ancorato al ritorno del capitano, il turno della sentinella lascia il residuo a tre. Al successivo inizio effettivo del turno del capitano scende a due. Le finestre di fine turno seguono la stessa identità del partecipante anche quando più creature condividono una riga.

A fine incontro il conteggio si sospende. La scheda mostra **Attivo**. Il residuo resta nel database anche dopo una notte o un riavvio. All’incontro successivo il Dungeon Master seleziona gli effetti da riprendere e verifica l’ancoraggio. La ripresa mantiene i round residui e i contributi già applicati. La rimozione di un partecipante che fungeva da ancoraggio sospende il conteggio interessato. Per gli effetti preesistenti privi di durata registrata il Dungeon Master può indicare il residuo e l’ancoraggio quando li conosce.

Per ritrovare la stessa civetta ferita un’altra sera, usa **Rinforzi → Richiama una creatura** e scegli la sua partecipazione più recente. Ritrovi PF, effetti sospesi e configurazione. Il Dungeon Master assegna la nuova iniziativa, decide chi la controlla e cosa divulgare. Può poi riprendere i singoli conteggi. Un nuovo esemplare aggiunto dalla Libreria parte invece dai valori della definizione.

## Concentrazione delle creature

Nel dettaglio dell’istanza, **Configura progressione** registra per quella creatura la revisione della classe e il livello acquisito indicati dal Dungeon Master. Le concessioni della progressione si applicano dal relativo livello. Una capacità che mantiene la concentrazione dopo i danni può dichiarare un filtro per incantesimo o scuola. Un beneficio dichiarato per tutti gli incantesimi si applica indipendentemente da scuola e grado. Un’altra creatura nella stessa riga conserva le proprie concessioni e richieste.

**Dichiara concentrazione** registra l’incantesimo e il grado già risolti al tavolo. Il Dungeon Master o il giocatore che controlla la creatura può dichiarare la concentrazione, confermarne la sostituzione o terminarla. Il Dungeon Master può applicare l’effetto operativo della fonte a più partecipanti dell’incontro e richiedere un tiro ambientale. La sostituzione, la cessazione volontaria, il fallimento, la scadenza, l’incapacitazione e la cessazione della creatura ritirano la concentrazione e i soli effetti che dipendono dalla stessa istanza.

Con **Registra uso e concentrazione**, Il Dungeon Master registra l’uso di una capacità a ricarica o leggendaria e attesta la sua durata in round. Nella registrazione con tiri fisici può inserire la stessa attestazione insieme all’esito. I tiri seguono l’edizione del profilo esatto della capacità. Per un profilo privo di edizione valgono le regole del Manuale del Giocatore, se le fonti della campagna ne indicano una sola edizione. Se l’edizione resta indeterminata, Il Dungeon Master la attesta nel comando. La concentrazione conserva l’edizione determinata all’attivazione per tutti i tiri successivi. Combat consuma la disponibilità e l’eventuale azione prevista dalla capacità e chiede conferma prima di sostituire la concentrazione precedente. L’area e gli effetti particolari della capacità si risolvono al tavolo.

Una capacità di presa dichiarata nel profilo usa il risultato fisico del suo attacco, la portata attestata e la taglia del bersaglio. Il Dungeon Master può registrare il Tentacolo dell’Elder Brain Dragon nel suo turno o nella finestra leggendaria prevista. Nella stampa Fizban il colpo può afferrare fino a quattro creature Enormi o più piccole a 15 piedi. Ogni presa rimane legata alle due istanze e alla condizione del bersaglio. Il Dungeon Master attesta il totale di Forza (Atletica) o Destrezza (Acrobazia) nel turno del bersaglio per tentare di liberarlo contro CD 18. Il tentativo usa l’azione anche se fallisce. In assenza di una mappa, Il Dungeon Master può chiudere la condizione quando il bersaglio esce dalla portata. La rimozione dall’incontro o l’incapacitazione di chi trattiene la creatura termina la presa.

**Sfuggire a una presa (2014).** Per una presa risolta al tavolo con le regole del Manuale del Giocatore 2014, Il Dungeon Master apre il dettaglio del partecipante afferrato e associa la creatura che lo trattiene all’effetto Afferrato pertinente. Se le due creature sono coinvolte in più prese, ogni legame conserva il proprio effetto. La campagna deve rendere disponibile la revisione delle regole utilizzata.

Nel turno della creatura afferrata, Il Dungeon Master apre il tentativo e sceglie con il giocatore Atletica o Acrobazia. Il tentativo spende un’azione. Chi trattiene tira Atletica. I giocatori inseriscono i totali fisici nelle rispettive richieste. Per una creatura senza scheda, Il Dungeon Master attesta il totale nel dettaglio del partecipante. La fuga riesce soltanto se il totale della creatura afferrata supera quello di chi la trattiene. Il pareggio conserva la presa. Se intanto il legame termina, i risultati pendenti perdono efficacia.

Un Content Pack può usare lo stesso confronto dichiarando `data.grappleEscape` sull’azione di fuga. Il profilo `opposedSkillCheck` versione 1 collega `grappleAction.target` all’azione che stabilisce la presa e `condition.target` alla condizione Afferrato pertinente. Il Compendium risolve entrambi i riferimenti nelle release autorizzate per la campagna. Il Dungeon Master può associare il profilo soltanto all’istanza di effetto corrispondente.


**Spezzare concentrazione** spende due usi leggendari e termina la concentrazione del solo bersaglio ancora afferrato dallo stesso drago. Il Dungeon Master registra il totale fisico di 3d12 psichici e può applicarlo una volta dai PF del bersaglio usando la ricevuta dell’azione.

Il Dungeon Master può registrare **Chiaroveggenza in tana** dopo aver attestato la tana e dieci minuti di lancio ininterrotto con una creatura che dispone di questa capacità. La registrazione segue la relazione fra la revisione della creatura, la regola della sua tana e l’incantesimo. Fissa Intelligenza, l’esenzione dai componenti e la posizione del sensore entro un miglio. Il sensore usa la vista o l’udito scelto al completamento. Il Dungeon Master può cambiare senso con un’azione bonus nel turno della creatura. La durata e i tiri fisici seguono la concentrazione di quella creatura. La registrazione riguarda il lancio già completato al tavolo.

Il Dungeon Master può collocare **Sfera infuocata** usando il lancio concesso dal profilo della creatura. La registrazione attesta lo spazio libero e la componente verbale, consuma un’azione e avvia la concentrazione. Con un’azione bonus, Il Dungeon Master può muovere la sfera e registrare il tiro fisico di chi viene urtato. A fine turno può attestare la distanza e registrare il tiro fisico di una creatura nell’area. I risultati producono ricevute di danno applicabili con il comando dei PF.

Ogni evento di danno effettivo può aprire una richiesta fisica separata, anche quando viene assorbito interamente dai PF temporanei. In RTDungeon soltanto il Dungeon Master vede la CD e può registrare, correggere o confermare l’esito secondo la modalità PF. Il controllore autorizzato può inviare il totale. Il server collega la richiesta all’istanza, alla concentrazione e all’iscrizione valida al momento della richiesta. Un cambio di controllore, una sostituzione o la chiusura dell’incontro ritira le richieste pendenti. Dopo un riavvio restano disponibili quelle ancora valide. Se la creatura esce dall’iniziativa o l’incontro si conclude, la concentrazione resta attiva e il conteggio si sospende. Richiama la stessa creatura per riprendere il conteggio.

## Evocazioni

In **Evocazioni**, Il Dungeon Master sceglie un lancio confermato o una proprietà dell’oggetto disponibile. Registra la posizione e attesta la distanza e lo spazio libero. Per l’iniziativa indipendente può inserire il totale fisico. Se la fonte assegna lo stesso turno o il turno successivo a quello del controllore, Combat compone l’ordine dall’iniziativa del personaggio.

Quando una proprietà richiede uno specifico blocco di creatura, la sua stampa deve essere selezionata nella campagna anche al momento della conferma. La creatura già evocata conserva il blocco con cui è comparsa. Se la fonte richiede che il portatore impugni l’oggetto, Combat usa la presa o il rilascio registrati per quell’esemplare. In assenza dell’osservazione, Il Dungeon Master attesta l’impugnatura alla conferma.

Per un’evocazione che condivide una resistenza, Il Dungeon Master registra il tipo scelto dal lanciatore mentre attesta posizione, distanza e visibilità. La scelta al lancio resta quella indicata dall’incantesimo, come il tipo di soffio o la famiglia draconica. La resistenza condivisa compare tra gli effetti del lanciatore e segue la durata dell’incantesimo anche se la creatura scompare prima.

Se l’incantesimo ha più forme, il giocatore sceglie la variante nell’anteprima di Magia. La ricevuta fissa quella scelta e la cerchia del lancio. Il Dungeon Master trova il nome della variante nella fonte disponibile e indica dove appare. Evocazioni omonime mantengono identità, posizione, controllore e concentrazione distinti.

Il giocatore ritrova la creatura tra i partecipanti controllati. Il comando **Congeda** usa l’azione prevista dalla fonte durante i turni. La fonte determina la cessazione a 0 PF, alla morte, per scadenza o a fine concentrazione. Alcune fonti lasciano la creatura in combattimento dopo l’interruzione della concentrazione e fanno cessare il controllo del giocatore.

I blocchi di creatura possono dichiarare una formula per la CA. Combat usa la cerchia della ricevuta confermata nell’evocazione abilitata. Quando il profilo dipende dal creatore, Il Dungeon Master può attestare il legame con il controllore durante la preparazione del compagno. Combat verifica la capacità acquisita sulla revisione esatta e usa il modificatore di caratteristica o il bonus di competenza della scheda associata. Il valore viene determinato alla creazione dell’esemplare. Il cambio di controllore conserva la CA già determinata. Se la fonte o il dato richiesto è assente, la CA resta indeterminata salvo un valore inserito da Il Dungeon Master. Le formule leggono i soli valori dichiarati nel profilo e il gruppo vede la proiezione autorizzata dell’esemplare.

Le evocazioni che continuano fuori incontro conservano identità, PF, durata residua e disponibilità. Un’evocazione a varianti con durata di concentrazione e un blocco fisso che dichiara `durationAnchor: "caster"` usano l’orologio del lanciatore. La comparsa della creatura conserva il saldo del lancio. Alla ripresa, l’attestazione scala il tempo trascorso da quello stesso orologio. Il Dungeon Master può riprenderle in un incontro successivo da **Evocazioni**. Attesta una nuova posizione libera e il tempo trascorso fra gli incontri quando la fonte ha una durata. Può registrare la cessazione prevista dalla fonte anche fuori incontro. La ripresa mantiene il limite di creature attive e il controllo del personaggio autorizzato.

Una fase di creatura può richiedere più evocazioni. Dopo la transizione, Il Dungeon Master attesta gli spazi liberi e la distanza. Combat colloca tutte le creature della fase in una sola operazione, subito dopo l’evocatore. Ogni creatura conserva il proprio blocco di statistiche e le azioni della propria variante.

Il Dungeon Master può registrare il tempo di gioco trascorso o l’avvenuta alba quando la fonte lo richiede. Le proprietà variabili si attestano sull’esemplare che le possiede. [Definizione per i Content Pack](../contracts/compendium/README.md#creature-evocate)

### Richiamo di una creatura legata

Un oggetto magico può dichiarare `boundCreatureCall` con il riferimento a un blocco di creatura e la portata del richiamo. Il Dungeon Master associa un esemplare acquisito alla creatura già registrata nell’incontro. Attesta l’associazione e verifica chi indossa l’esemplare. La creatura diventa richiamabile dopo la sua uscita dall’iniziativa. Una creatura morta o a 0 PF resta indisponibile.

Il giocatore autorizzato conferma il richiamo durante il proprio turno e spende un’azione. All’inizio del suo prossimo turno effettivo, Combat registra la visita che attiva il richiamo. Il Dungeon Master attesta uno spazio libero entro la portata. Se la collocazione è già nota, la creatura entra insieme al portatore. Se arriva dopo la chiusura del turno, la creatura compare sulla sua riga e potrà agire da un nuovo inizio. PF, identità, riferimenti e controllo già assegnato seguono il partecipante originario. La visibilità resta quella dell’incontro.

Il Dungeon Master può terminare l’associazione e annullare una richiesta in sospeso. Questo percorso usa un portatore giocante. Il richiamo da parte di un PNG richiede una fonte e un percorso propri.

Se l’esemplare cambia revisione, Il Dungeon Master può rinnovare le attestazioni sullo stesso portatore, esemplare e individuo. Il registro conserva le due revisioni e l’esito originale delle richieste precedenti. Il giocatore vede la possibilità di richiamo e le proprie richieste finché ha accesso alla proprietà.

Nel nuovo incontro, Il Dungeon Master può trasferire un legame ancora valido dallo storico. Attesta di nuovo il portatore e la relazione con lo stesso individuo. Un richiamo in attesa conserva l’azione spesa. Il Dungeon Master indica se il prossimo turno del portatore è ancora da iniziare oppure è già trascorso. Nel secondo caso può attestare la collocazione, e la creatura agisce da un nuovo inizio effettivo. Per una creatura già comparsa, il trasferimento conserva la collocazione originaria e il tempo trascorso. La distanza di richiamo si verifica al momento della comparsa. Dopo la cessazione del legame, la creatura assente resta disponibile nella Libreria con il ritorno ordinario.

La dichiarazione facoltativa `service` apre una presenza distinta per ciascuna comparsa. Il Dungeon Master può affidare esplicitamente la creatura al portatore per quella presenza. La delega segue la proprietà, la sintonia e l’iscrizione autorizzata.

Il tempo del servizio parte dalla collocazione. Il Dungeon Master registra i minuti complessivi di gioco trascorsi dalla comparsa e il server li associa a quella presenza. Al trasferimento, conferma il tempo complessivo dalla comparsa originaria. Una creatura il cui servizio è già scaduto resta assente. Alla scadenza, alla morte confermata del portatore o della creatura oppure al congedo, la stessa creatura esce dall’iniziativa. **Congeda** richiede un’azione del portatore. Quando Il Dungeon Master termina l’associazione, revoca la delega e la creatura resta dov’è.

Se il profilo dichiara una riformazione, la morte confermata della creatura crea un episodio per quell’individuo. Il Dungeon Master registra l’assenza, attesta la riformazione nel luogo fissato dal profilo e distingue il momento in cui è avvenuta dal momento dell’osservazione. Se la fonte lascia indeterminati i PF correnti, Il Dungeon Master li indica entro il massimo registrato. Dopo l’attestazione la stessa creatura torna richiamabile come assente. Un richiamo successivo segue la sua normale spesa e il suo normale turno.

## Avanzamento di un sopravvissuto

Un profilo dichiarato con `statBlock.survivorAdvancement` versione 1 entra al livello 1 con i Dadi Vita del blocco statistiche. Il Dungeon Master decide il momento dell’avanzamento. La regola di riferimento è *Survivors*, in *Van Richten’s Guide to Ravenloft*, p. 198.

Nel dettaglio dell’esemplare in **Combattimento**, Il Dungeon Master vede il livello e i Dadi Vita. Sceglie **Avanza al livello** e registra la faccia ottenuta sul dado fisico indicato. Se il profilo cambia durante la compilazione, riapre il dialogo dal dettaglio aggiornato.

Il comando di Combattimento `advanceSurvivor` riceve `participantId`, il riferimento esatto `reference` con `releaseId`, `entryId` e `revision`, il livello corrente `expectedLevel` e la faccia fisica `hitDieResult`. Applica un avanzamento alla volta, fino al terzo livello. Aggiunge un Dado Vita del profilo e aumenta i PF massimi del risultato fisico più il modificatore di Costituzione, con aumento minimo di 1. I PF correnti seguono il proprio comando. Il conteggio aggiornato compare nel campo riservato `survivorAdvancement.hitDice`.

L’avanzamento appartiene allo stesso individuo richiamato da un incontro concluso tramite `returnCreature`. Una nuova istanza del medesimo profilo riparte dal primo livello. Il registro riservato conserva il risultato attestato e lo stato prima e dopo. Il recupero dei Dadi Vita e le regole a 0 PF richiedono le rispettive operazioni.

### Talenti di competenza

Il profilo `statBlock.survivorProficiencyTalents` versione 1 dichiara il bonus di
competenza e le alternative ammesse. Ogni alternativa indica il proprio ID, l'etichetta,
il tipo di competenza e il numero di valori da scegliere. Il Dungeon Master registra la
scelta del giocatore con `chooseSurvivorTalent`. Il comando riceve l’esemplare,
la stampa esatta, il livello atteso, il livello della scelta, l'ID e le competenze.
Il tipo di concessione proviene dalla stampa del profilo. Il livello 2 e il livello 3
offrono ciascuno un solo posto, che può essere registrato dopo aver raggiunto quel livello.
Resilience aggiunge la competenza nel tiro salvezza di una caratteristica. Skillful aggiunge
le competenze in due abilità distinte. Ciascun talento si può scegliere una sola volta e le
competenze già registrate mantengono il proprio bonus.

Il profilo e le scelte rimangono con lo stesso individuo al rientro. Il Dungeon Master
vede nel dettaglio Combattimento soltanto le opzioni ancora disponibili della stampa. Le scelte di altri talenti, gli effetti
attivati e la gestione a 0 PF hanno contratti propri.

## Contratti di integrazione

Le definizioni revisionate appartengono alla campagna. Un solo incontro può essere aperto per campagna e richiede una sessione attiva. L’istanza registra ordine, gruppi, partecipanti, visite e transizioni in PostgreSQL. Il limite è di 150 partecipanti. Una transizione effettiva identifica incontro, giro interno, partecipante e confine di inizio o fine. La correzione del numero di round visualizzato conserva questa identità. Il registro degli eventi conserva autore e correlazione del comando.

Le mutazioni usano `commandId`, sessione attesa, epoca di membership e revisione. I due Dungeon Master vedono un conflitto esplicito quando intervengono sulla medesima revisione. La spesa del giocatore usa la revisione delle proprie disponibilità. Il server confronta la proiezione autorizzata prima e dopo la mutazione e inserisce nell’outbox le invalidazioni pertinenti. A riconnessione il client rilegge l’incontro. Il registro completo e i riferimenti ai manuali sono riservati al Dungeon Master.

Il futuro VTT potrà associare un token alla coppia incontro–partecipante. Il collegamento alla scheda individua il Character Runtime autorevole. Director e Narrative Engine potranno invocare gli stessi comandi autorizzati. Le integrazioni di Magia e Concentrazione potranno usare i confini di turno pertinenti alle rispettive fonti. La Timeline generale potrà leggere gli eventi autorizzati. Il Game Clock e la timeline multimediale di Live hanno domini temporali indipendenti.

[Qualifica degli incontri, dispositivi e misure](evidenze/v058/README.md) · [Meccaniche qualificate per edizione](../contracts/rules/README.md)
