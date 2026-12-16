# Regole dichiarative v1

Una voce di tipo privilegio, tratto, talento, incantesimo, effetto o oggetto magico può contenere `data.rules`. L’importatore verifica la versione, gli operatori, i tipi e i riferimenti. Il server seleziona e interpreta la definizione fissata alla revisione acquisita. La visualizzazione e il ricalcolo usano lo stesso stato persistente. [Registro v1](../contracts/rules/registry.v1.json) · [Schema delle proprietà dei pack](../contracts/compendium/domains/data.schema.json)

## Attivazioni e contributi

| Campo | Comportamento |
| --- | --- |
| `version` | Intero 1. Una versione sconosciuta produce un errore in importazione. |
| `trigger: "activate"` | Il giocatore o Il Dungeon Master conferma una capacità acquisita. L’operazione rivaluta permessi, revisione, requisiti, saldo, sessione e turno. |
| `trigger: "effectApplied"` | Il dominio Effetti carica la definizione alla conferma dell’applicazione. I contributi devono essere determinabili anche per una creatura dell’incontro. L’effetto usa il lifecycle della propria istanza. |
| `trigger: "itemPassive"` | Inventario valuta la definizione dell’oggetto posseduto durante la proiezione della CA, dell’attacco con un’arma o della difesa contestuale da un attacco. |
| `requires` | Predicato composto con `all`, `any`, `not`, `equippedTag` e `incapacitated`. Un fatto vero, falso o sconosciuto ha un esito distinto. Un dato di equipaggiamento sconosciuto può richiedere un’attestazione. |
| `cost` | Un riferimento esatto a una risorsa, l’importo positivo ed eventualmente `bonusAction`. La progressione deve concedere la risorsa. Il conteggio degli usi rimane nel dominio Risorse. |
| `durationRounds` | Durata in round secondo le transizioni autorevoli di Combat. Fuori combattimento si applica la sospensione del tavolo. Il Dungeon Master decide la ripresa. |
| `contributions` | Contributi tipizzati con una destinazione e un’operazione. La provenienza visibile risale alla revisione della capacità. |

Per i valori numerici sono disponibili `constant`, `abilityModifier`, `maximum` e `add`. I moduli della scheda calcolano i modificatori di caratteristica con arrotondamento per difetto. L’interprete combina interi con controllo dell’overflow. Le velocità sono in piedi. Un’espressione che richiede una caratteristica assente rende indisponibile l’attivazione. La v1 limita il documento di regola a 256 nodi JSON e profondità 16, ciascuna composizione a 16 predicati e ogni regola a 8 contributi. Un costo accetta da 1 a 1.000 unità, una durata da 1 a 1.000 round.

`armor.class` e `movement.walk` accettano bonus additivi. `movement.all` agisce sulle velocità presenti. `check.acrobatics` registra il vantaggio alla prova pertinente. `save.concentration` registra il bonus situazionale utilizzabile quando il tavolo risolve il tiro di mantenimento. La richiesta fisica dopo un evento di danno legge questo contributo dalla concentrazione corrente e lo applica una volta. Le operazioni disponibili e le famiglie ancora aperte sono nel [registro delle primitive](../contracts/rules/registry.v1.json).

Una capacità acquisita può dichiarare `concentrationCheck` versione 1. Il trigger `damage` considera ogni evento di danno effettivo, mentre `anySave` comprende anche la richiesta ambientale del Dungeon Master. Il beneficio `advantage` entra nel normale confronto con lo svantaggio. Il beneficio `maintain` evita il tiro per danno e dichiara la scuola, il riferimento a un singolo incantesimo oppure il campo esplicito `allSpells: true` per una fonte che protegge ogni incantesimo. Il server confronta la fonte della concentrazione con la release fissata e conserva le altre cause di cessazione, inclusa l’incapacitazione. Per esempio, un privilegio Homebrew può proteggere soltanto l’invocazione acquisita dal suo pack.

`statBlock.actionEconomy.lairClairvoyance` dichiara la regola di tana, il riferimento all’incantesimo 2024 e la caratteristica. Combat legge la revisione autorizzata della creatura, verifica i collegamenti dichiarati e richiede che la regola di tana referenzi lo stesso incantesimo nella stessa release. Il Dungeon Master attesta il lancio e la posizione del sensore. Il server conserva il sensore insieme alla concentrazione della creatura.

`statBlock.actionEconomy.flamingSphere` dichiara il riferimento diretto all’incantesimo 2014. Il profilo richiede una sola azione a esaurimento con `movingSphere`. L’azione dichiara il recupero al riposo lungo, la portata iniziale, il raggio, il movimento e il tiro salvezza fisico. Combat verifica che l’azione usata appartenga alla stessa revisione che concede l’incantesimo. I due profili richiedono la release esatta nel lock della campagna. Le autorizzazioni di consultazione del Compendium e le proiezioni per i giocatori continuano a seguire le proprie regole.

```json
{"concentrationCheck":{"version":1,"on":"damage","benefit":"maintain","spell":{"target":"spell.homebrew.lanterna"}}}
```


La valutazione usa le caratteristiche correnti e applica i contributi temporanei alla statistica derivata. I bonus precedono i fattori e i limiti di velocità. Le correzioni finali del Dungeon Master hanno precedenza. Due istanze della stessa fonte versionata forniscono una sola volta il contributo automatico. I contributi migrati che risultavano già equivalenti nelle due edizioni conservano il gruppo di cumulo storico. Il possesso di più oggetti della stessa categoria conserva le loro identità distinte. [Tag e profili](semantic-tags.md)

### Movimento e azione aggiuntiva da un effetto

`effectApplied` può aggiungere a `movement.all` un contributo `multiplyPercent` con una costante intera da 1 a 300. Per esempio, `150` moltiplica per 1,5 le velocità già disponibili. Il contributo segue la durata e la soppressione dell’istanza attiva.

Un effetto può dichiarare `effectLifecycle.additionalAction.choices` con una o più alternative tra `attackOnce`, `dash`, `disengage`, `dodge`, `hide`, `utilize`, `weaponAttackOnce` e `useObject`. Le scelte distinguono un attacco con arma da un attacco singolo e l’azione Usare un Oggetto da Utilizzo, secondo il testo della revisione. Combat offre un uso nel turno di ciascun destinatario, col suo contatore. Le occorrenze di uno stesso effetto composto condividono il saldo attraverso le revisioni della stessa voce e dello stesso pack. Se l’istanza che fornisce il beneficio termina, subentra l’altra istanza attiva con lo stesso saldo. Il registro associa le istanze storiche di Velocità alle due voci che possono dichiararne i benefici. La prima istanza operativa del gruppo fornisce valori e usi della propria edizione. Il server conserva la provenienza di ogni applicazione, inclusa la cessazione prevista dalla sua revisione. [Combattimento](combat-encounters.md)

### Contributi passivi degli oggetti

`itemPassive` aggiunge valori a `armor.class`, `weapon.attack`, `weapon.damage` e `defense.armorClass` con `add`. `weapon.proficiency` usa `grant` per concedere competenza nell’attacco proiettato. I predicati risolvono fatti distinti sull’istanza della fonte e sul contesto dell’attacco.

| Predicato | Fatto valutato |
| --- | --- |
| `itemState` con `possessed`, `equipped` o `attuned` | L’inventario legge possesso, equipaggiamento e sintonia. Una sintonia richiesta dalla definizione dell’oggetto deve essere valida anche quando il predicato è omesso. |
| `itemState` con `held` | L’anteprima considera impugnata l’istanza equipaggiata selezionata per quell’attacco. In difesa il server usa l’attestazione del Dungeon Master per l’unico scudo equipaggiato nell’inventario operativo. Negli altri casi l’impugnatura resta sconosciuta. |
| `hpThreshold` | Confronta i PF attuali con `percent` dei PF massimi effettivi. `below` usa una soglia stretta e `atOrBelow` include l’uguaglianza. I PF temporanei non cambiano la frazione. |
| `attackWithSource` e `attackWeaponTag` | Il primo identifica l’istanza esatta dell’arma della fonte. Il secondo verifica la categoria semantica dell’arma usata nell’anteprima. Entrambi richiedono contributi al solo attacco con arma. |
| `incomingAttackMode` | La richiesta di tiro fisico distingue `melee` e `ranged` quando Il Dungeon Master attesta il tipo. Contribuisce alla sola difesa contestuale. |

Il server applica il contributo quando il predicato è vero e l’espressione ha un valore determinabile. Una negazione conserva lo stato sconosciuto. Il totale può includere una fonte riservata e il dettaglio segue i permessi di identificazione. I modificatori statici dell’equipaggiamento richiedono un valore incondizionato all’importazione. Le clausole dipendenti da un tiro, una soglia o una scelta richiedono una primitiva qualificata.

Il resolver traduce le revisioni storiche qualificate dei bracciali di difesa, dei bracciali di tiro con l’arco, dell’ascia con soglia di PF e dello scudo con difesa a distanza nello stesso formato durante il calcolo. La correzione conserva il riferimento acquisito e sopprime gli addendi estratti impropriamente nelle revisioni riconosciute.

Il Dungeon Master può attestare il tipo di attacco e l’impugnatura dello scudo quando invia una richiesta di tiro fisico. La CA contestuale si somma alla base e agli addendi ordinari prima di applicare i minimi e le correzioni finali. La vista del Dungeon Master conserva la CA calcolata per quella richiesta. Il Dungeon Master conferma l’esito del tiro e registra separatamente eventuali danni.

`weaponBonusAllocation` assegna un unico totale a tiro per colpire, danno e CA. Richiede un’arma da mischia concreta e sintonizzata. Quando Il Dungeon Master invia il primo tiro del proprio turno con quella precisa istanza, registra la scelta del giocatore da zero al totale. Richieste successive usano il residuo per colpire e per i danni. La CA aumenta della quota trasferita durante l’impugnatura attestata. Il giocatore o Il Dungeon Master può aggiornare l’impugnatura dall’oggetto. Un cambio dell’istanza in Inventario richiede una nuova attestazione. La scelta persiste oltre la fine del turno e scade all’inizio del prossimo turno dell’utilizzatore. Combat la termina anche quando il partecipante lascia l’incontro o l’incontro si conclude.

Il gruppo storico del Defender resta consultabile. La variante concreta dichiara la base e il totale senza gli addendi estratti dall’esempio. Il tiro e il danno rimangono fisici.

## Prove per il controllo dei veicoli

Una voce `rule` può dichiarare `data.vehicleControl` versione 1 con un riferimento `land` e uno `water` a due competenze distinte di categoria `vehicle`. In **RTDungeon → Interazioni → Nuova richiesta**, Il Dungeon Master può scegliere **Controllo del veicolo** su una prova fisica di caratteristica o abilità. Il compositore mostra per nome le fonti autorizzate dal lock della campagna e i terreni disponibili. Il Dungeon Master sceglie terra o acqua e conferma le circostanze difficili. La conferma vale per la sessione associata alla scelta.

Il server legge la competenza effettiva del personaggio per il tipo attestato e applica il grado di competenza più alto già pertinente alla prova. Più concessioni della stessa competenza producono un solo bonus. I giocatori vedono il modificatore e possono rispondere con il totale registrato al tavolo. Fonte, variante e attestazione rimangono nello storico del Dungeon Master.

Il trigger facoltativo `attackAction` qualifica la ripartizione della Spada di Kas. Il Dungeon Master attesta l’azione di Attacco con l’arma. Combat spende l’azione disponibile, associa una spesa già registrata o usa Azione Impetuosa. La scelta riduce il bonus a colpire e conserva il bonus ai danni. La quota di CA persiste finché il personaggio possiede l’arma ed è in sintonia, fino all’inizio del prossimo proprio turno. Le ripartizioni fuori da un turno di Combat restano nel censimento. [Contributi contestuali #467](https://github.com/ImJstNickDev/Grimoria/issues/467)

`attackRedirection` abilita la deviazione prima del tiro a distanza. Il Dungeon Master attesta la scelta del giocatore, la distanza dal bersaglio originale e l’impugnatura dello scudo. Il server ricontrolla lo scudo e la sintonia, consuma la reazione tramite Combat e usa il nuovo bersaglio per le circostanze e la CA del tiro fisico. Lo storico riservato conserva il bersaglio originale e la fonte.

La scheda di un lancio confermato permette al Dungeon Master di verificare la CA contro l’attacco o registrare la deviazione. Magia richiede un attacco dichiarato dalla revisione dell’incantesimo e rivaluta sessione, bersaglio e revisione del lancio prima di effetti o risultati fisici registrati. Il Dungeon Master può collegare un bersaglio descritto al tavolo a un personaggio o a una creatura identificata e visibile al lanciatore, attestando che rientra nella portata dell’incantesimo. Le creature usano gli identificatori della proiezione autorizzata. L’attestazione e la deviazione sostituiscono la selezione per gli esiti successivi. La reazione usa lo stesso saldo di Combat impiegato dalle richieste di tiro fisico. Gli attacchi senza indicazione strutturata, le aree prive di un singolo bersaglio e le deviazioni fuori da un incontro attivo restano affidati al tavolo.

`itemCurse` registra un effetto persistente sul personaggio quando acquisisce la sintonia con l’istanza fissata. Sfilare, cedere o perdere la sintonia con l’oggetto lascia attiva la maledizione. Le vulnerabilità dichiarate confluiscono nelle normali regole dei PF. Nei tiri fisici in sessione, anche fuori da un incontro, Il Dungeon Master attesta il tipo di attacco. Per un attacco con un’arma a distanza attesta il portatore entro 10 piedi dal bersaglio originale o l’assenza di portatori in portata. La maledizione impone il bersaglio senza spendere una reazione. Un incantesimo a distanza o il lancio di un’arma da mischia segue il proprio tipo attestato.

`itemDamageDefense` lega la resistenza all’armatura indossata o allo scudo impugnato. Il comando PF tratta come sconosciuti i fatti mancanti che possono cambiare il totale. Il Dungeon Master attesta la fonte del danno e, se serve, l’impugnatura della precisa istanza sintonizzata. I totali finali e le sostituzioni decise al tavolo seguono il percorso PF finale.

`removesItemCurses` applica la rimozione attraverso un lancio istantaneo con contatto attestato sul personaggio. Il Dungeon Master può anche terminare un’istanza di maledizione dal pannello Effetti, motivando la decisione. L’applicazione al personaggio conserva la sintonia sull’oggetto. Il Dungeon Master può attestare dall’Inventario una maledizione tuttora presente per un oggetto ancora sintonizzato, con revisione dell’istanza e motivazione. Oggetti bersaglio dell’incantesimo, maledizioni pregresse delle quali manca l’istanza e risoluzioni simultanee di più deviazioni restano decisioni del tavolo.

## Comandi, persistenza e proiezioni

Il client riceve la capacità disponibile e il costo dalla proiezione della scheda. L’intenzione rimane annullabile prima della conferma. Platform Core verifica membership, titolarità e permessi, riserva il `commandId` e coordina costo, disponibilità del turno ed effetto. La transazione registra storico e invalidazione filtrata. Un retry della stessa richiesta riusa la ricevuta. L’equipaggiamento e le condizioni possono terminare le capacità che hanno perso un requisito, anche fuori combattimento. Le modifiche derivate non generano una nuova attivazione volontaria. La ricezione di Socket.IO provoca una rilettura della proiezione.

Le reazioni preventive a un danno o a un lancio utilizzano intenzioni persistenti. Il server rivaluta sessione, identità, revisione, destinatario, risorse e finestra di intervento alla conferma. L’attesa di una decisione umana avviene a transazione chiusa. Il registro determina quali trigger sono utilizzabili nella release. Gli attacchi, le distanze e i dadi rimangono fisici. Le conseguenze narrative passano dagli adattatori e dalle autorizzazioni della rispettiva operazione di gioco. [Platform Core](platform-core.md) · [Primitive narrative](narrative-primitives.md)

## Scelte al riposo e fatti osservati al tavolo

La definizione `data.restChoice` usa il trigger `tranceCompleted`. Il Rest Engine verifica la fonte acquisita e il riposo lungo pertinente. `feature.target` e `initialChoice` collegano la prima scelta al Builder. Ogni opzione ha un identificatore stabile e un riferimento alla voce che ne descrive il beneficio. Il giocatore può mantenere la scelta attuale o confermare una nuova opzione dopo la Trance. `minimumLevel` regola quando il beneficio contestuale compare. Il Runtime conserva la scelta dopo il riposo e l’avanzamento. Se una fonte prevede addestramenti temporanei, `temporaryProficiencies` indica quantità e candidati ammessi. Il rinnovo della concessione riguarda solo la sua fonte. [Schema dei domini](../contracts/compendium/domains/data.schema.json)

`data.restProficiencyChoice` usa il trigger `longRestCompleted` e indica un singolo gruppo di competenza del Builder con `choiceGroup`. Il gruppo può dichiarare le opzioni esatte o ricavarle dal catalogo autorizzato mediante `skillOrToolProficiency`. Al termine del riposo lungo Il Dungeon Master conferma il completamento. Il giocatore mantiene la competenza attuale oppure la sostituisce con una delle alternative. La nuova competenza persiste durante gli avanzamenti e la sostituzione conserva le concessioni delle altre fonti. I prerequisiti e la Maestria di un nuovo livello usano la competenza effettiva al momento della conferma. La successiva ricostruzione del livello usa la scelta registrata durante quella conferma. [Schema dei domini](../contracts/compendium/domains/data.schema.json)

`endsOnTableEvent: "twoHandedWeaponAttack"` permette di registrare una causa di cessazione osservata al tavolo quando l’effetto acquisito la prevede. Il comando termina l’istanza attiva e rimuove i contributi associati. Gli obiettivi spaziali, i risultati dei tiri fisici e le decisioni del Dungeon Master restano distinti dai costi pagati dalla capacità.

## Compatibilità

Un pack v1 senza `rules` mantiene l’interpretazione della propria revisione. Per una definizione dichiarativa valida il server conserva la definizione selezionata sull’istanza dell’effetto. Le revisioni legacy mantengono gli adattatori qualificati. Il resolver riconosce le corrispondenze verificate tra release per questi adattatori, lasciando intatte le identità della scheda e dei contributi. Errori di importazione e revisioni sconosciute restano distinguibili. Un aggiornamento delle traduzioni o della selezione di campagna mantiene i riferimenti acquisiti fino alla migrazione esplicita.

| Famiglia legacy | Destinazione e motivazione |
| --- | --- |
| Bonus alla CA e alla velocità dei due incantesimi pilota | Applicazione dell’effetto e valore dichiarativo sulle revisioni aggiornate. Le reazioni, il lancio e gli altri obblighi dell’incantesimo sono censiti separatamente. |
| Restrizioni di condizioni, Velocità e Lentezza | Il resolver precedente coordina modificatori, finestre del turno, difese e movimento secondo l’edizione. |
| Portento, conversioni, preparazione e recuperi | Il Rest Engine gestisce richieste fisiche, bilanci dipendenti, conferme e limiti per classe. |
| Cariche, sintonia, benefici contestuali delle armi e disponibilità del turno | Gli adattatori esistenti operano sui beni individuali e sulla finestra di Combat. |

Nella migrazione autorizzata un effetto applicato segue il nuovo contributo selezionato. Per una capacità attiva la migrazione verifica la compatibilità della definizione e segnala quando occorre terminare l’attivazione prima dell’aggiornamento. Lo storico conserva le revisioni precedenti.

## Provare una nuova capacità

La classe sintetica Artisan concede Resonance e la relativa risorsa. Il costo è un utilizzo, la durata è tre round e la CA aumenta in funzione del modificatore di Intelligenza, con minimo +1. Lo scudo dichiarato nello stesso pack è un bene indipendente e soddisfa il requisito di equipaggiamento alla sua applicazione. [Esempio completo importabile](../contracts/rules/fixtures/resonance.json)

```sh
cargo test --locked -p grimoria-compendium --test declarative_rules
cargo test --locked -p grimoria-server --lib effects::declarative
cargo test --locked -p grimoria-server --test builder_migration homebrew_class_acquires_and_activates_a_rule_through_the_guided_builder -- --ignored
cargo test --locked -p grimoria-server --test narrative_program imported_ability_shares_turn_resource_effect_and_rest_authority -- --ignored
```

I test di integrazione contrassegnati con `--ignored` richiedono `DATABASE_URL` verso PostgreSQL di collaudo con permesso di creare database temporanei. Gli archivi dei manuali del tavolo seguono il workflow privato. [Censimento e qualifica](rules-coverage.md)

## Adattatori della magia

I pack possono estendere il lancio attraverso proprietà tipizzate sulla revisione della fonte. La classe descrive la disponibilità dei rituali e i focus con `castPolicy`. Un privilegio usa `spellGrants` per concedere un incantesimo con modalità, caratteristica e costi propri. Un oggetto usa `itemCasting` per collegare lo stesso incantesimo alla propria istanza. Per un aggiornamento si pubblicano insieme le revisioni e le dipendenze esatte. Gli effetti già applicati conservano l'identità di origine.

Sull’incantesimo, `castFormula` e `castDurationSteps` indicano le soglie dalle quali cambiano tiro o durata. `castTargetLimit` distingue destinatari e proiettili, con ripartizione esplicita sul bersaglio. `castTraits` dichiara proprietà osservabili utilizzate per valutare la compatibilità delle opzioni di metamagia. L’anteprima applica le scelte al livello effettivo. Il costo resta associato alla risorsa realmente selezionata.

`castReaction` descrive l’evento che apre una finestra e il criterio di risoluzione. `damageReaction` descrive la riduzione preventiva sul danno originale. Il servizio PF applica il residuo e genera l’eventuale richiesta di concentrazione. `effectLifecycle` può specificare una formula alternativa della CA, un dado fisico contestuale o una conseguenza alla terminazione. Il registro elenca i punti di ingresso e lo schema di ciascun adattatore. Il tracker misura separatamente le revisioni che li usano e le prove raccolte. [Registro](../contracts/rules/registry.v1.json) · [Guida al tavolo](magic-conditions.md) · [Pack Homebrew importabile](../contracts/rules/fixtures/glasswork.json)

La proprietà facoltativa `spellcasting.preparedFormula` dichiara `version: 1`, il numero di livelli di classe da usare (`full` oppure `halfDown`) e `minimum: 1`. Il Builder aggiunge il modificatore della caratteristica dichiarata dalla fonte e calcola la capienza a partire dal primo livello con slot propri. La selezione dal libro e il riposo usano gli stessi riferimenti acquisiti. Una progressione può continuare a usare la tabella fissa `prepared`.

Una concessione in `spellGrants` può fissare `ability` oppure riferirsi con `abilityChoice` a una scelta univoca della stessa definizione. L’ID può essere quello di un gruppo locale o di un incremento guidato `ability-increase-N` che seleziona una sola caratteristica. Il server risolve la selezione conservata nella valutazione di quella scheda e distingue le acquisizioni ripetute con un identificatore opaco. Il giocatore seleziona la fonte di lancio già acquisita.

`spellGrants.slotPayment` accetta `pact` insieme ai riferimenti esatti di `class` e `resource`. La classe deve figurare fra le origini della riserva di Patto. Il costo usa uno slot della cerchia disponibile e la quantità prevista da `resource.amount`. Il pack concede la risorsa personale con `grants`. Il server valida e addebita entrambi i saldi alla conferma. La modalità mantiene componenti, concentrazione e progressione della cerchia dell’incantesimo. `castWithSlots` è `false` per questa concessione.

`spellGrants.targetUsage.creatureTypes` identifica i tipi ammessi per una concessione che consuma un uso per singola creatura fino al riposo lungo. L’identità autorevole è quella dell’istanza in Combattimento. Fuori iniziativa Il Dungeon Master può scegliere la stessa istanza da un incontro concluso e attestarne la presenza. Una creatura introdotta solo con una descrizione richiede un’identità registrata per usare questa modalità. La ricevuta del lancio mostra il consumo senza esporre l’identificativo interno.

### Esito fisico e finestra individuale

`castEffectWindow.on` accetta `attackHit` e `failedSave`. Il Dungeon Master conferma il fatto osservato per il singolo destinatario prima di applicare i contributi di `rules.trigger = effectApplied` o il profilo `effectLifecycle`. La semplice dichiarazione del danno non conferma il colpo. L’eventuale `until` consente di ancorare la conseguenza all’inizio o alla fine del prossimo turno del lanciatore. Nel secondo caso la fine del turno in cui ha lanciato non consuma il residuo. Per un esito che dura un numero preciso di round, anche dopo un lancio istantaneo, il pack può indicare `rounds` da 1 a 1000. Il validatore ammette un solo orologio fra `until`, `rounds` e concentrazione. Fuori incontro rimane disponibile la sospensione gestita dal servizio Effetti.

Per esempio un trucchetto Homebrew può dichiarare questi due campi accanto al proprio tempo, portata, durata e componenti. Il beneficio dura oltre la risoluzione istantanea del danno.

```json
{
  "castEffectWindow": {"version":1, "on":"attackHit", "until":"startOfCasterNextTurn"},
  "rules": {
    "version":1, "trigger":"effectApplied",
    "contributions":[{"stat":"movement.all","operation":"add","value":{"op":"constant","value":-10}}]
  }
}
```

Un effetto può impostare un minimo di CA con `armor.class`, operazione `minimum` e un’espressione costante compresa tra 1 e 30. La soglia si applica dopo i contributi additivi. Per esempio CA 12, scudo +2 e minimo 16 producono 16. Con CA 18 e lo stesso scudo il risultato è 20.

## Adattatori in qualifica per Rules Parity

| Proprietà della definizione | Evento e dominio responsabile |
|---|---|
| `slotRecovery`, `restSong` | Rest propone la scelta dopo aver verificato acquisizione, livello di classe e condizioni del riposo. |
| `restReduction` | Effects conserva la riduzione per istanza. Rest verifica la condizione della fonte e termina le istanze ammesse. `minimumAmount` e `maximumAmount` delimitano l’importo fisico attestato. `minimum` fissa il pavimento della statistica dopo la riduzione. |
| `resourceRecovery` | Resources risolve il riferimento alla riserva acquisita. La conversione confermata di uno slot aggiorna i due saldi nella stessa transazione. |
| `resourceConversions` | Resources autorizza la scelta dalla fonte acquisita e risolve entrambi i saldi. Rest può riservare le risorse coinvolte fino alla scelta o al salto. |
| `knownRepertoire`, `spellbookStudy` | Builder verifica le scelte per livello di classe. Inventory e Rest registrano lo studio e la sostituzione a carico del grimorio effettivamente utilizzato. |
| `spellbookStudy.recording` | Il libro dichiara la classe e le tariffe per cerchia. La trascrizione registra magia, autore e provenienza sull’esemplare di destinazione. L’autore determina l’accesso alla tariffa di copia di riserva. |
| `spellbookRecordingModifier` | Una concessione acquisita può ridurre tempo e costo di trascrizione per una scuola. Il preventivo verifica la revisione della classe, la scuola della magia e la possibilità di rappresentare esattamente il risultato. |
| `d20Substitution` | Rest conserva il naturale per fonte. Prima del tiro, Il Dungeon Master può confermare la sostituzione nel turno di Combat o nel turno attestato al tavolo. RTDungeon risolve anche i tiri salvezza di concentrazione e fine effetto con il modificatore della richiesta. Vantaggio, svantaggio e dadi aggiuntivi richiedono ancora una risoluzione al tavolo. |
| `prerequisite.kind = castingFeature` | Builder verifica il privilegio di Incantesimi o Magia del Patto effettivamente acquisito al livello della classe. |
| `actionEconomy`, `help` | Combat conserva la disponibilità per partecipante. RTDungeon usa il primo tiro fisico compatibile con l’aiuto dichiarato. |
| `charges.recoveryRoll`, `charges.lastUse` | Inventory convalida il tiro fisico e tiene traccia dell’evento sul singolo esemplare. |
| `magicSuppression`, `transformation` | Effects risolve la fonte e la durata. Il servizio PF applica il profilo dei punti ferita della forma. |
| `actionEconomy.retaliations` | Combat collega la capacità al colpo o al contatto attestato. Il Dungeon Master conferma distanza e circostanze richieste. Il servizio PF applica il risultato fisico al destinatario della ritorsione. |
| `typedHitFeat` | Combat verifica la concessione acquisita, il colpo fisico e il tipo di danno al momento dell’applicazione. Le opzioni sul colpo seguono il turno effettivo. Gli effetti del critico e gli eventuali dadi aggiuntivi hanno condizioni separate. |
| `actionEconomy.hitReactions` | Un colpo confermato apre una finestra di reazione sulla singola creatura. Il Dungeon Master attesta la distanza quando la fonte lo richiede e sceglie fra gli attacchi ammessi. Combat registra la spesa della reazione, RTDungeon raccoglie il tiro fisico e il servizio PF applica il danno confermato. |
| `timedItemEffect` | Inventario conserva la disponibilità sul singolo esemplare. Combat verifica il costo del turno e il servizio Effetti applica le difese o la velocità dichiarate per la durata prevista. Il Dungeon Master registra l’alba quando la fonte la usa per il recupero. |
| `summon.durationAnchor` | Un blocco fisso con durata finita e termine alla perdita di concentrazione può dichiarare l’orologio del lanciatore. La durata deve coincidere con quella dell’incantesimo. Combat conserva il conteggio già avviato dal lancio e usa lo stesso orologio dopo la ripresa. |
| `summon.variants`, `statBlock.castHitPointsFormula` | La scelta del giocatore vincola il lancio a un blocco di creatura del pack o di una dipendenza esatta. Combat legge la cerchia confermata, calcola i PF massimi dal valore base e dall’incremento per cerchia e assegna alla nuova istanza il proprio saldo. |
| `transformation.reselection` | Magia verifica il lancio, i destinatari già trasformati, la revisione corrente e il costo del turno. Il profilo determina i PF da usare al cambio della forma. |
| `antimagicAreaImmune` | La revisione può preservare la propria area durante l’intersezione con un campo antimagia. Magia conserva i contatti al rilascio, Effects segue le intersezioni successive delle istanze persistenti. |
| `spellGrant.targetUsage` | Magia lega l’uso al bersaglio e alla fonte acquisita. Quando il tipo della creatura è riservato, Il Dungeon Master riceve l’esito di ammissibilità. L’anteprima del giocatore conserva la riservatezza del bersaglio. |

I riferimenti nel registro identificano lo schema e il dominio proprietario. La fotografia privata specifica per ogni obbligo la revisione del pack, il livello dimostrato e le interazioni provate. [Registro delle primitive e degli adattatori](../contracts/rules/registry.v1.json)

`data.typedHitFeat` dichiara `version: 1`, un `damageType` e almeno una conseguenza fra `onHit` e `onCritical`. Il beneficio `onHit` è facoltativo e ciascuna concessione può usarlo una volta per turno effettivo, durante il turno di qualsiasi partecipante. Il gruppo facoltativo `exclusiveGroup` condivide questo limite fra concessioni equivalenti e permette di usare una sola fonte del gruppo per colpo. L’eventuale `onCritical` segue il risultato registrato per lo stesso colpo. Le durate fino al turno seguente si ancorano all’inizio effettivo del turno dell’attaccante. Combat conserva sia le attestazioni sia il consumo con il comando che applica il danno. [Colpi fisici e talenti](combat-encounters.md#colpi-fisici-e-talenti)

### Conversione di risorse acquisite

Ogni opzione in `feature.data.resourceConversions` v1 dichiara un costo `spend` e un guadagno `grant`. Il Compendium risolve una riserva `resource` o `feature` nella release esatta. Il selettore di slot distingue ordinari, Patto o entrambi, con una cerchia facoltativa. Il giocatore seleziona i saldi effettivi dall’offerta. La richiesta include fonte, opzione e identità dei due saldi. Il server rivaluta acquisizione, saldi e permessi prima di scrivere.

`grant.capacity: "recover"` usa la capienza recuperabile. L’opzione può richiedere che la riserva di arrivo sia a zero. `grant.capacity: "extraSlot"` indica uno slot ordinario aggiuntivo della cerchia dichiarata, disponibile finché viene speso. Gli slot aggiuntivi spesi non vengono riottenuti dai recuperi. Quelli ancora disponibili restano tali al riposo lungo.

Le conversioni v1 non spendono Azione né Azione Bonus. `frequency` distingue impiego senza limite aggiuntivo, una volta durante ogni proprio turno e una volta tra due riposi lunghi. Un turno osservato richiede il segnale di Combat, valido nel turno corrente del personaggio. Nel gioco fisico il personaggio conferma la circostanza al tavolo. `rest: "beforeRecovery"` offre la conversione anche come scelta facoltativa prima del recupero delle risorse interessate. Una scelta ancora aperta riserva quei saldi. `rest: "unavailable"` lascia l’opzione alla pagina Risorse. La cadenza al riposo lungo significa che il riposo completato rende disponibile un nuovo uso.

## Profili di trasformazione

`data.transformation` fissa il profilo sulla revisione dell’incantesimo o della capacità acquisita. Il Dungeon Master sceglie una creatura idonea nel bestiario della campagna e conferma l’esito previsto dalla fonte. La forma conserva il riferimento esatto al blocco scelto. La scheda e Combat mantengono l’identità del bersaglio nei turni e nello storico.

`formWithOverflow` usa il saldo della forma e conserva i punti ferita ordinari precedenti. Il danno residuo oltre zero raggiunge la forma originale nello stesso evento PF. `formTemporary` mantiene i PF ordinari e concede una riserva temporanea. Al termine dell’effetto rimangono i temporanei di un’altra fonte. `levelTemporary` ricava i temporanei dal livello della classe della capacità. I temporanei seguono la normale scelta fra la riserva disponibile e quella nuova.

Per le capacità acquisite, `activation.levels` specifica il grado di sfida, le modalità di movimento escluse e la capienza del repertorio ai livelli pertinenti. `seen` usa la conferma del Dungeon Master per la forma osservata. `known` usa il repertorio persistente. Il Dungeon Master può sostituire una forma dopo un riposo lungo. L’attivazione verifica la revisione della scheda e il turno, quindi coordina il costo, il profilo e l’effetto nella stessa transazione.

L’Inventario conserva gli esemplari e considera indisponibili quelli fusi. Se la fonte consente equipaggiamento indossato, il Dungeon Master può attestare gli esemplari compatibili. Il servizio Effetti ripristina la forma quando termina l’istanza pertinente, incluse le cessazioni causate da Combat e dalla concentrazione. La ricevuta del comando permette di ripetere una richiesta con lo stesso identificativo.
