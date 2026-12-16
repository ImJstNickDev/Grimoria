# Content Pack v1

Il contratto JSON Schema 2020-12 parte da [pack.schema.json](pack.schema.json). Il documento combina il [manifest multifonte](manifest.schema.json), la [struttura comune delle voci](envelope.schema.json) e le [meccaniche di ogni categoria](domains/data.schema.json). Gli identificativi assoluti degli schemi servono alla risoluzione dei riferimenti con un registro locale. Il server e il convertitore includono gli schemi nella build.

Un background 2024 senza aumenti di caratteristica dichiara `originAbilityIncreases: "none"` nella definizione. Qualificare l’assenza durante la verifica della fonte. Per i background pubblicati dall’editor homebrew, `guidedCompatibility` dichiara la compatibilità con il percorso guidato (`"2024"`) o con il percorso storico (`"historical"`). Il Builder verifica la disponibilità della revisione nella campagna. Una release già importata richiede una nuova versione per la pubblicazione dall’editor.

Il documento canonico contiene `manifest` ed `entries`. Nell’archivio ZIP i valori delle due proprietà occupano rispettivamente `manifest.json` ed `entries.json`. Il manifest può dichiarare un elenco `assets` con percorsi relativi sotto `assets/` e digest SHA-256 esadecimali minuscoli. Ogni asset dichiarato deve essere presente e verificabile. Il percorso occupa al massimo 1024 byte UTF-8.

Una scelta esplicita può dichiarare `excludeOwned: true` sull’opzione che contiene un riferimento `entry`. Il Builder rende indisponibile l’opzione già acquisita nelle scelte successive e conserva la selezione storica. La verifica si applica al riferimento acquisito nella scheda.

## Identità, provenienza e lingue

La release di un pacchetto è la coppia `id`, `version`. La versione segue SemVer e le dipendenze fissano una release esatta. Ogni fonte ha una chiave, un nome editoriale, una famiglia e un’edizione. Gli identificativi indicizzati di pacchetto, fonte e voce e le versioni hanno un massimo di 256 caratteri ASCII, per consentire anche gli indici composti del catalogo. La famiglia accomuna le varianti dello stesso libro. Ogni voce dichiara la propria fonte, anche se il pacchetto contiene più manuali.

L’identità di una voce segue il formato `kind.source.slug`. Il nome tradotto può cambiare senza modificare la chiave. Due edizioni omonime usano chiavi di fonte distinte. Una correzione della stessa voce conserva la chiave, incrementa `revision` e arriva in una successiva release del pacchetto. In ciascuna release compare una sola revisione per identità. Conservare il riferimento completo a pacchetto, release, identità e revisione permette di riaprire i dati già usati da una scheda.

L’envelope può dichiarare `availability: "operational"` per una voce necessaria a una meccanica autorizzata. Le voci senza il campo seguono la disponibilità ordinaria. La distinta proprietà `visibility` continua a regolare l’accesso del destinatario. Una voce operativa si risolve attraverso la revisione e l’arco tipizzato della meccanica che la usa. Il ramo facoltativo viene attivato dal Dungeon Master nella sua superficie di dominio. Una concessione esplicita applicata dal Builder può usare l’arco esatto e conservarne la provenienza sulla scheda. Un rimando descrittivo `references` rimane consultivo.

Le traduzioni di una revisione occupano `translations`. Ogni lingua presente deve figurare nel manifest. Nome e descrizione inglesi sono obbligatori con la chiave `en`, utilizzata anche per il fallback. Ogni traduzione può dichiarare alias. Gli esempi sintetici usano il [pacchetto multifonte](fixtures/multisource.json) e il suo [supplemento](fixtures/supplement.json). Le 35 voci del [Lantern Atlas](domains/lantern-atlas.fixture.json) illustrano insieme tutte le 33 categorie della v1.

## Illustrazioni di una voce

Una voce può dichiarare `illustrations` per presentare una tavola, un indizio o una galleria nell’ordine scelto dall’autore. Ogni illustrazione punta a un asset della stessa release e indica cosa comunica l’immagine con un testo alternativo inglese. Le altre lingue del manuale possono fornire la loro traduzione.

```json
{
  "illustrations": [
    {
      "path": "assets/prism.png",
      "alt": {
        "en": "Three etched prisms in a row, with the center prism turned clockwise.",
        "it": "Tre prismi incisi in fila, con quello centrale ruotato in senso orario."
      }
    }
  ]
}
```

Dichiarare percorso e SHA-256 nel manifest e inserire il file nel ZIP. I formati ammessi per le illustrazioni sono PNG, JPEG e WebP statici, con estensione minuscola `.png`, `.jpg`, `.jpeg` o `.webp`. Il lettore verifica il formato e decodifica l’immagine, fino a 4096 pixel per lato e 64 MiB di dati pixel decodificati. Un file può illustrare più voci e comparire una volta in ciascuna. Una correzione che cambia i byte dell’immagine richiede una nuova revisione di ogni voce che la allega.

Le voci `species` e `lineage` possono dichiarare una `thumbnail` per la scelta nel Character Builder, per esempio `"thumbnail": "assets/species/selkie.webp"`. Il manifest ne dichiara percorso e digest. Il file è un WebP statico da 320 × 320 pixel e al massimo 24 KiB. Ogni modifica al file richiede una nuova revisione delle voci che lo allegano. Le voci senza miniatura usano il segnaposto del Builder.

La lista del Builder espone `thumbnailUrl` per le voci autorizzate con miniatura. L’URL punta alla campagna, alla release e alla revisione esatte. Il server ricontrolla l’autorizzazione a ogni richiesta e consegna il file con `Cache-Control: private, no-store`.

Quando la miniatura deriva dall’illustrazione di un’altra voce della stessa release, `thumbnailSource` può indicare l’identificativo della voce illustrata. Il giocatore deve poter consultare entrambe le voci per vedere la miniatura. Una modifica alla revisione della sorgente richiede una nuova revisione della voce con miniatura. La duplicazione homebrew di questa voce conserva il diritto di consultare l’originale e omette l’allegato vincolato alla release di partenza.

## Relazioni

Una relazione appartiene alla voce di origine e contiene `kind` e `target`. Il target è una chiave canonica. La risoluzione considera le voci del pacchetto e le release esatte dichiarate fra le sue dipendenze.

| Relazione | Origine e destinazione |
| --- | --- |
| `addToSpellList` | Un incantesimo aggiunge se stesso alla lista della classe di destinazione. |
| `grants` | La voce concede una voce di gioco. Le destinazioni descrittive `setting`, `adventure` e `lore` usano `references`. |
| `prerequisite` | La voce richiede una voce di gioco. Valgono le stesse destinazioni di `grants`. |
| `revisionOf` | La voce rimanda a un’altra identità della stessa categoria, per esempio la variante di un’altra edizione. |
| `variantOf` | Una variante rimanda all’identità d’origine, della stessa categoria. |
| `equivalentTo` | Due voci della stessa categoria rappresentano la medesima competenza, il medesimo tipo di arma o due stampe dello stesso talento. Il motore risolve entrambe nel catalogo autorizzato. |
| `references` | Una citazione collega due voci di qualsiasi categoria. |

Le meccaniche possono contenere ulteriori riferimenti `target` tipizzati nel campo `data`. Il validatore controlla l’esistenza anche di questi target. I percorsi di diagnostica JSON sono JSON Pointer RFC 6901. Per esempio, un target errato nella prima relazione della prima voce riceve il percorso `/entries/0/relations/0/target`.

## Profili arma negli oggetti

Le voci `equipment` e `magic-item` possono dichiarare `weaponProfile` con `version: 1`. Un profilo con `data.base.target` eredita modalità, categoria e campi dell’arma base risolta nella release esatta. Può sostituire `damage`, `alternateDamage`, `properties`, `rangeFeet` e `longRangeFeet`. La lista `properties: []` esclude tutte le proprietà ereditate. Un profilo intrinseco dichiara `mode` (`melee` o `ranged`), `category` e almeno una parte di `damage`. I tipi di danno e le proprietà puntano a voci del catalogo dalla definizione che li dichiara.

Inventario ed Elementi offensivi applicano il profilo magico all’istanza equipaggiata quando è disponibile e soddisfa la sintonia richiesta. Quando il profilo magico è inattivo, la proiezione usa l’eventuale arma base. I modificatori `attack` e `damage` di un oggetto si applicano all’opzione di attacco della sua istanza equipaggiata. Una voce con categoria di focus conserva quella funzione sulla stessa istanza.

Un `magic-item` con `variantSelection: {"version": 1}` è un modello da consultare e richiede una variante concreta per una nuova acquisizione. La variante dichiara una relazione `variantOf` verso il modello e conserva riferimento e dati meccanici propri. Il dettaglio del modello con `includeLinks=true` restituisce `variants` con le sole voci attive e leggibili che puntano alla release esatta del modello. Il Dungeon Master può selezionare la variante nell’editor dei beni. I riferimenti degli oggetti già acquisiti restano associati alla revisione originale.

## Selezioni da progressione nel Character Builder

Ogni livello di classe o sottoclasse può dichiarare `featChoices`. Un gruppo contiene un `id`, un eventuale `count` e un insieme di candidati. Può usare le `categories` dei talenti, le `entries` tipizzate oppure `anyEligible: true`. I candidati rispettano il catalogo autorizzato, i prerequisiti e la ripetibilità del talento.

Un record di livello della stampa 2014 può aggiungere talenti a un suo gruppo esplicito, per esempio `ability-package`. La dichiarazione `featChoices` indica `alternativeTo: "ability-package"` e `requiresPolicy: "legacyAsiFeats"`. Il gruppo indicato deve essere univoco nello stesso record, avere opzioni esplicite e fissare `min` e `max` a 1. La dichiarazione ammette `count: 1` oppure il valore predefinito. L’importazione verifica l’edizione della fonte esatta della classe o sottoclasse nel manifest, anche per i pack homebrew. Quando Il Dungeon Master abilita la regola, il Builder conserva lo stesso gruppo e vi offre i talenti 2014, 2024 e Homebrew compatibili col catalogo autorizzato e con i vincoli della dichiarazione. Fra stampe equivalenti ammissibili privilegia la 2024. Una deroga esplicita di stampa riguarda un riferimento esatto e lascia applicabili le condizioni di acquisizione. Le relazioni versionate determinano l’identità usata per la ripetibilità. La scheda conserva la stampa e i benefici già acquisiti. ASI e talento occupano la stessa scelta.

Per un talento non ripetibile, le correzioni della stessa identità e le altre stampe collegate da `equivalentTo` o `revisionOf` condividono il limite di acquisizione. Il Builder valuta i prerequisiti e applica i benefici della stampa effettivamente scelta. Le stampe conservano riferimenti distinti anche sullo storico della scheda. Una variante `variantOf` conserva la propria identità di acquisizione.

Il prerequisito `classFeatureChoice` richiede la scelta del gruppo `choice` al livello di classe `level`. `class` e `feature` sono riferimenti tipizzati alla classe e al privilegio già acquisito. Il Builder verifica entrambi nel catalogo autorizzato e applica il requisito anche in multiclasse, usando il livello della singola classe.

Il PHB 2024 fino alla release privata 1.3.0 rappresentava il requisito di Druidic Warrior e Blessed Warrior come testo descrittivo. Il Builder riconosce le revisioni pubblicate di questi due record e applica il prerequisito nel relativo gruppo Fighting Style. Per Druidic Warrior il gruppo si apre al secondo livello da Ranger e la scelta concede due trucchetti da Druido. [D&D Beyond Basic Rules](https://www.dndbeyond.com/sources/dnd/br-2024/character-classes#Ranger)

Il campo facoltativo `spellcasting` definisce le scelte a partire da progressioni cumulative `cantrips`, `prepared` e `spellbook`. A ciascun livello il Builder chiede le nuove selezioni dovute all’aumento della progressione. Gli incantesimi del libro e quelli preparati occupano gruppi distinti. Se esiste un libro, la preparazione usa gli incantesimi già scelti al suo interno, compresi quelli aggiunti nello stesso livello.

Un gruppo di scelta esplicito può dichiarare `spellPurpose` per presentare le proprie voci come `cantrips`, `book`, `prepared` o `known`. Un gruppo `book` di classe o sottoclasse contribuisce al libro di quella progressione. La fonte dichiara gli incantesimi candidati. Il Builder verifica che appartengano alla lista e ai livelli della classe al momento dell’acquisizione. Le aggiunte rispettano la quota e gli identificatori del gruppo.

- Una concessione `{"kind":"entry","entry":{"target":"spell.esempio.luce"},"preparedFor":{"target":"class.esempio.custode"}}` rende l’incantesimo sempre preparato per la classe indicata. Quando la classe l’aveva preparato a un livello precedente, il Builder conserva la scelta storica e apre un posto da riassegnare se ci sono candidati idonei oltre a quelli richiesti dalla progressione ordinaria. Una scheda già confermata con la sovrapposizione può recuperare il posto durante un avanzamento autorizzato. Il libro e le liste delle altre classi seguono le proprie regole.
- `preparedReplacement: true` consente di sostituire un incantesimo preparato a partire dall’avanzamento successivo alla prima preparazione. Il nuovo incantesimo rispetta la lista, gli slot e l’eventuale libro della classe o sottoclasse.
- `cantripReplacement: true` richiede `cantrips` e `list` e consente di sostituire un trucchetto scelto in un livello precedente a ogni avanzamento nella classe proprietaria. La scelta usa la lista esatta della fonte, è indipendente dalla sostituzione di un incantesimo di cerchia superiore e conserva i trucchetti concessi da `fixedCantrips`.
- `slots` associa il livello dello slot alla relativa `progression`. Per `pact` si usano le due progressioni `count` e `level`. Le scelte di una classe usano il proprio limite di livello degli incantesimi.
- `contribution` esprime il `divisor` e l’arrotondamento `rounding` (`up` o `down`) con cui la classe contribuisce agli slot condivisi in una scheda multiclasse.
- `list.class` indica la classe che fornisce la lista tramite le associazioni `addToSpellList`. Una classe senza `list` usa le proprie associazioni. Se `list` contiene solo `entries`, il Builder propone le sole voci elencate. Dichiarando insieme `class` ed `entries`, il Builder unisce i due insiemi.

Le release che dichiarano già gruppi di scelta espliciti in `choices` possono continuare a usarli.

La classe può dichiarare requisiti, concessioni e scelte specifici per il multiclassing con `multiclassPrerequisites`, `multiclassGrants` e `multiclassChoices`. Un record di livello può dichiarare `replacements` per sostituire un talento o un incantesimo, specificando le opzioni ammesse.

Una modifica a una voce già pubblicata richiede una nuova revisione e una nuova versione del pack. Quando cambia una dipendenza esatta va aggiornata anche la release che la dichiara. I pacchetti v1 precedenti restano importabili. Una progressione disponibile soltanto nella descrizione resta consultabile come testo.

## Competenze, lingue e Maestria

Un gruppo di nuove competenze può concedere un beneficio `proficiency` oppure riferirsi direttamente a una voce `skill`, `language` o `proficiency`. Il Builder risolve ogni beneficio alla sua revisione. Le revisioni della stessa voce e dello stesso pacchetto condividono l’identità della competenza. `revisionOf` ed `equivalentTo` dichiarano ulteriori equivalenze quando entrambe le voci sono autorizzate. Le concessioni da fonti diverse conservano la provenienza.

Durante la creazione, le concessioni fisse applicabili alla build hanno precedenza sulle scelte. Durante l’avanzamento si conservano anche le scelte già confermate. Tra le scelte ancora modificabili, la precedenza segue il livello di personaggio, la profondità del gruppo annidato, l’identificativo del gruppo e quello dell’opzione. Il motore rivaluta le concessioni e le scelte figlie quando rimuove un’opzione incompatibile.

Una scelta linguistica usa `options` e riferimenti espliciti alle voci della tabella applicabile alla fonte e alla sua revisione. La regola base di creazione 2024 è una voce `rule` con `characterLanguages: "2024"`, il Comune nei `grants` e un gruppo di due lingue standard. In una specie o in un lignaggio precedente, `legacyDefaultLanguages` può identificare le sole concessioni implicite con `entries` e gli ID dei relativi gruppi con `choices`. Il Builder applica questa compatibilità quando usa la regola base 2024. Le lingue esplicite continuano a provenire dalla propria fonte.

Un gruppo con `selection: {"kind":"skillExpertise"}` sceglie abilità già competenti. Un gruppo con `selection: {"kind":"weaponMastery"}` sceglie tipi di arma con una proprietà `mastery` autorizzata. Ogni arma richiede competenza diretta oppure una voce di competenza con la relativa categoria in `weaponCategories`. Entrambi i gruppi usano `min` e `max`. I benefici tipizzati `expertise` e `weaponMastery` registrano la fonte e il grado acquisito. Nelle statistiche dell’abilità, la Maestria aggiunge il secondo contributo del bonus di competenza. La Maestria di un’arma registra il tipo e la proprietà senza aggiungere l’arma all’inventario.

Un gruppo con `selection: {"kind":"skillOrToolProficiency"}` richiede una sola scelta totale nella tappa Competenze, con `min: 1` e `max: 1`. Il Builder propone le abilità e gli strumenti individuali selezionabili nel catalogo attivo della campagna. Le opzioni conservano il riferimento esatto, l’edizione e la fonte. Il gruppo conserva l’opzione selezionata. La concessione `proficiency` registra la fonte e il livello di acquisizione.

Per dichiarare un singolo strumento in Homebrew usare `kind: "equipment"` e `data.category: "tool"`. Il Builder riconosce anche i singoli set con `category: "gaming-set"`, i tag semantici `grimoria:focus/artisan-tool`, `grimoria:focus/instrument`, `grimoria:focus/thieves-tools` e il tipo di provenienza `t` in `tags`. Le voci generiche con i soli tag `at`, `gs` o `ins` rimangono consultabili come categorie. Le equivalenze di competenza seguono le relazioni dichiarate nel catalogo.

## Verifica

Dalla radice del repository eseguire `cargo test -p grimoria-compendium --test contract`. Le prove controllano lo schema completo in modalità offline, le edizioni omonime, l’identità dopo un’errata e l’estensione della lista di classe mediante una dipendenza.

La [qualifica sintetica dei contratti dei manuali](manual-verification.md) elenca gli scenari riproducibili di conversione, installazione e consultazione in campagna.

## Categorie e meccaniche dichiarative

Le proprietà opzionali dei domini permettono di definire categorie locali, composizioni di regole, risorse recuperabili e opportunità al riposo. Il validatore verifica il tipo della voce, i limiti delle formule, la coerenza delle classificazioni e i riferimenti nelle dipendenze fissate. [Schema dei domini](domains/data.schema.json) · [Tag semantici](../../docs/semantic-tags.md) · [Comandi e contributi](../../docs/declarative-rules-engine.md)

Un privilegio acquisito può dichiarare `resourceConversions` v1. Ogni opzione ha un’identità stabile, due saldi distinti, importi, un limite d’uso e la disponibilità come scelta prima del recupero. Il Compendium risolve i bersagli delle riserve nella release esatta. [Conversione di risorse acquisite](../../docs/declarative-rules-engine.md#conversione-di-risorse-acquisite)

## Rami operativi delle scene

`lore.data.encounterScenes` contiene le scene dichiarate dal custode. Ogni chiave designa una scena e reca `version: 1` e la mappa `branches`. Un ramo `kind: "introduceCreature"` dichiara `statBlock.target` e può fissare `quantity` da 1 a 100 e `disposition`. La quantità predefinita è uno. Il Dungeon Master sceglie la disposizione quando la fonte la lascia aperta. Compendium crea l’arco meccanico al percorso `/encounterScenes/<scena>/branches/<ramo>/statBlock/target` nella release selezionata.

Per una quantità determinata al tavolo, il ramo dichiara `quantityDice` con `count`, `sides` e un eventuale `bonus` intero. `quantityDice` e `quantity` sono mutuamente esclusivi. Tutti gli esiti della formula devono essere compresi fra 1 e 100. Il dado stabilisce il numero di esemplari del profilo referenziato.

Un ramo `kind: "introduceCreatures"` introduce insieme i gruppi dichiarati nella mappa `slots`. Ogni chiave è un identificatore stabile. Ogni gruppo dichiara `statBlock.target`, `quantity` oppure `quantityDice` e usa uno come quantità predefinita. Il massimo complessivo del ramo è 100 esemplari. La disposizione è comune al ramo. Compendium crea per ciascun gruppo l’arco `/encounterScenes/<scena>/branches/<ramo>/slots/<id>/statBlock/target`. Le alternative appartengono alla stessa scena. Un risultato che sostituisce un’identità richiede una dichiarazione propria.

Combattimento rende disponibili i rami con punti ferita e CA di base definiti. L’operazione applica la scelta a una singola occorrenza per chiave di scena e custode nell’incontro. Ogni esemplare conserva i riferimenti esatti a custode, ramo e profilo. Le qualità contestuali della creatura continuano a seguire i propri contratti.

Il ramo `kind: "introduceVehicle"` dichiara `vehicle.target` e può fissare `disposition`. Introduce un esemplare. L’arco tipizzato `/encounterScenes/<scena>/branches/<ramo>/vehicle/target` risolve una voce `vehicle` nella release selezionata. Il profilo dichiara CA, PF e soglia dello scafo, equipaggio di riferimento e le eventuali armi d’assedio con equipaggio, CA e PF propri. Il ciclo fisico `loadAimFire` richiede un attacco a gittata normale e lunga con danno fisico tipizzato.

Il profilo dichiarato con `availability: "operational"` entra nell’incontro solo per scelta del Dungeon Master dal custode competente. [Esempio sintetico](domains/vehicle-scene.fixture.json) · [Operazioni in incontro](../../docs/combat-encounters.md#veicoli-in-un-ramo)

## Impugnatura condizionale

`gripRequirement` dichiara `{ "hands": 2 }` per gli attacchi che richiedono due mani. Aggiungere `"whileMounted": 1` quando la fonte consente di attaccare a una mano in sella. Il campo si applica su `weapon.data` o su un `weaponProfile`. Una variante con base acquisita eredita il requisito dall’esatta definizione base, a meno che il suo profilo dichiari esplicitamente il proprio. Il minimo a una mano richiede una posizione in sella attestata dal Dungeon Master. [Attestazione fisica e mani occupate](../../docs/combat-encounters.md#posizione-in-sella-e-impugnatura)

## Estensioni per il lancio e gli effetti

I profili di classe, concessione, oggetto, reazione, metamagia e lifecycle dichiarano la propria versione nel campo della voce. Il resolver fissa i riferimenti meccanici alle release del pack importato. Il registro identifica il dominio che applica ciascun contratto. [Registro operativo](../rules/registry.v1.json) · [Guida alle definizioni](../../docs/declarative-rules-engine.md#adattatori-della-magia)

### Concessioni che usano una riserva

In `spellGrants` versione 1, `resource.target` identifica la riserva della fonte. `resource.amount` indica la spesa base, con valore predefinito 1. `class.target` rende `minLevel` relativo ai livelli effettivamente acquisiti nella classe collegata. La classe e la riserva devono risolversi ai riferimenti fissati nel catalogo. In assenza di `class`, `minLevel` usa il livello complessivo del personaggio.

Un grant `kind: "resource"` può dichiarare `minLevel` per concedere il proprio contributo al saldo dal livello indicato. Con `class.target`, il Builder usa i livelli acquisiti nella classe fissata dal catalogo. Ogni fonte contribuisce secondo il proprio grant. All'avanzamento il saldo aumenta della nuova capacità e gli usi già spesi vengono conservati.

`scaling` richiede sia `class` sia `resource`. `costPerLevel` indica il costo di ogni cerchia aggiuntiva. `limits` contiene gradini `{ "classLevel": 5, "maximumCost": 3 }` con livelli e spesa massima crescenti. Il massimo comprende la spesa base, si applica al primo livello dichiarato del gradino e resta valido fino al successivo. Sotto il primo gradino si usa la cerchia base. Il pack dichiara i gradini sulle concessioni con un beneficio effettivo a livello superiore. La disponibilità dipende dal saldo attuale della riserva comune e la conferma verifica nuovamente quel saldo.

`targetScope: "self"` limita il lancio via concessione al solo lanciatore. Le modalità con slot continuano ad applicare il targeting proprio dell’incantesimo. `freeComponents: "without-material"` conserva le altre componenti.


### Componenti composte

In `spell.data.components.material`, `parts` descrive fino a dodici parti, di cui almeno una consumata alla conferma. Una parte con `consumed: false` deve essere disponibile e viene conservata. Ciascuna richiede `description` e ammette `item.target`, `quantity` e `cost`. Un riferimento esatto richiede un’istanza autorizzata di Inventory. Il valore minimo si riferisce alla quantità della parte per singolo destinatario. Quando manca un riferimento o il valore non è confrontabile, la parte richiede un’attestazione. Con `perRecipientIncludingCaster: true` il server include il lanciatore e moltiplica le quantità per i singoli destinatari dichiarati. Un eventuale costo riepilogativo alla radice è consultivo. Per una componente singola con `optionalConsumption: true` il consumo differito `effectEnd` o `laterUse` si registra solo quando viene scelto.


Una modalità `itemCasting` può fissare `targetScope: "self"`. In quel caso si dichiara come unico destinatario `{"kind":"self"}`. Il vincolo appartiene a quella specifica fonte: le altre fonti dello stesso incantesimo conservano il proprio targeting.


Per un oggetto che usa la caratteristica di lancio del portatore, `itemCasting[].abilitySource` accetta `"wielder"`. La fonte offre una scelta per ciascuna caratteristica acquisita con una capacità di lancio propria. La CD usa 8 + competenza + modificatore, l’attacco competenza + modificatore. In assenza di caratteristica si applica modificatore zero. Per una scheda trascritta il giocatore attesta questo dato al tavolo. La scelta resta associata all’intenzione di lancio.

### Rituali concessi da un privilegio

Una concessione può dichiarare `ritualOnly: true`, `castWithSlots: false`, il bersaglio e la normale policy delle componenti. Il Compendium controlla il contrassegno rituale dell’incantesimo nella release esatta, anche per tutte le alternative di `targetChoice`. La caratteristica può essere omessa se la fonte tace. Il ramo rituale usa il livello base, aggiunge dieci minuti al tempo di lancio e non accetta risorse, livelli gratuiti o scaling del costo.

Una concessione 2024 può indicare `alwaysPrepared: true` anche con `targetChoice`. Il runtime offre la modalità rituale al livello base per gli incantesimi scelti che portano il contrassegno rituale nella revisione acquisita. L’uso gratuito, con i suoi eventuali benefici speciali, rimane disponibile separatamente. La modalità rituale utilizza componenti, concentrazione e bersagli ordinari. Per i privilegi che concedono esclusivamente un rituale resta valido `ritualOnly`.

### Rimedi magici per le riduzioni

Un incantesimo istantaneo a contatto senza concentrazione può dichiarare `spell.data.restoresReduction: {"version":1}`. La riduzione elenca i rimedi consentiti in `effect.data.restReduction.restorableByMagic`, con un `spell.target` univoco per ciascun incantesimo. Il Compendium risolve la relazione alla release esatta. Il campo `attestEquivalent: true` indica che la fonte ammette il rimedio per equivalenza. Il Dungeon Master ne registra il motivo. Le riduzioni che dipendono da una condizione usano il proprio profilo di scadenza.

La dichiarazione può coesistere con `removesItemCurses` sullo stesso incantesimo. Il Dungeon Master seleziona una sola conseguenza per ciascun lancio confermato. I pack v1 senza queste dichiarazioni continuano a usare i propri profili.

### D20 registrati e sostituiti prima del tiro

In `feature.data.d20Substitution`, il profilo `pool` versione 1 dichiara quanti d20 naturali registrare a fine riposo lungo e quali tiri sono ammessi fra `abilityCheck`, `savingThrow` e `attackRoll`. Il campo `targets` permette l’uso sul titolare o anche su una creatura che vede. Il profilo `increasePool` rimanda con `source.target` alla riserva da aumentare. Il motore verifica l’acquisizione e la revisione fissata di entrambe le fonti e usa il numero maggiore per la stessa riserva. [Esempio sintetico importabile](../rules/fixtures/d20-substitution.json)

### Esito del tiro salvezza sul danno

`spell.data.save` dichiara `ability` e `success`. Per un ramo di danno monotipico verificato, `negates` indica zero danni in caso di successo e `half` la metà. Usare `unchanged` quando il tiro salvezza riguarda un altro effetto e la fonte infligge per intero il danno iniziale in entrambi gli esiti. `custom` conserva la risoluzione al tavolo quando il danno dipende da circostanze ulteriori, per esempio da una posizione ottenuta dopo il tiro. Un elenco `saves` separato indica altri tiri salvezza e mantiene la risoluzione del danno al tavolo. Geometria, idoneità, condizioni ed effetti collaterali restano nelle procedure della singola fonte.

Magia usa un risultato fisico di `castDamageProfile` se tutte le componenti registrate hanno lo stesso tipo. Con `castFormula` di danno richiede un solo riferimento `data.damage[].type.target` a un tipo standard. L’anteprima del lancio comunica la dichiarazione. Il riepilogo riservato ai DM propone i valori del ramo di danno secondo l’edizione della fonte. Il Dungeon Master manda al comando PF originale la revisione del lancio e l’importo corrispondente. Per `negates` e `half` aggiunge `castResult.saveOutcome` con `failed` o `succeeded`. Per `unchanged` omette `castResult.saveOutcome` e può confermare l’intero importo tipizzato appena comunicato, prima di registrare il tiro salvezza. Il danno finale usa il percorso con importo deciso al tavolo.

### Creature evocate

Un incantesimo che offre una scelta al lancio usa `summon.variants` con `id`, `name` e `statBlock` per ogni variante. `statBlock` fissa `packId`, `packVersion`, `entryId` e `revision`. Il blocco appartiene alla release dell’incantesimo o a una sua dipendenza esatta. La scheda comunica solo le opzioni autorizzate al lanciatore. La ricevuta confermata conserva la chiave e governa la successiva creazione. Un profilo a blocco unico continua a dichiarare `summon.statBlock`.

Un incantesimo istantaneo senza concentrazione può dichiarare `summon.recast: "replaceActive"` insieme a `maxActive: 1`. Alla conferma riuscita, anche tra due incontri, termina l’evocazione senza concentrazione presente o in pausa dello stesso personaggio creata dallo stesso incantesimo. L’identità dell’incantesimo segue il pack e l’ID della voce attraverso le sue release. Il nuovo lancio rende inutilizzabili i piazzamenti ancora in attesa dei lanci precedenti senza concentrazione. Le versioni pregresse con concentrazione seguono la propria durata. Il limite di un’evocazione impedisce di collocare entrambe quando una delle revisioni dichiara `replaceActive`. Il Dungeon Master può collocare la nuova creatura quando l’incontro lo consente. La creatura riceve una nuova identità e il suo blocco resta legato alla revisione confermata.

`requiresVisibleSpace` richiede un’attestazione `placement.visibleToCaster` nel comando di creazione. Quando un incantesimo a varianti dichiara `sharesResistance`, Il Dungeon Master registra la scelta del lanciatore con `sharedResistance` al momento della comparsa della creatura. Il server ricava le opzioni dalle resistenze incondizionate del blocco fissato dal lancio e le rivalida al comando. L’effetto appartiene a quel lanciatore e dura finché resta attivo l’incantesimo. La fine della concentrazione, la sostituzione del lancio e la scadenza attestata dell’incantesimo rimuovono l’effetto. La scomparsa anticipata della creatura a zero PF lascia la resistenza attiva fino alla fine dell’incantesimo.

`data.summon` versione 1 è disponibile per incantesimi e oggetti magici. `statBlock` identifica un blocco `creature` o `npc` tramite `packId`, `packVersion`, `entryId` e `revision`. Il blocco deve essere presente nel catalogo adottato dalla campagna. Questo riferimento operativo può essere opzionale per il catalogo e resta vincolato alla versione dichiarata. Combat conserva lo snapshot e il riferimento effettivo di ciascuna partecipazione.

Per un oggetto, Combat rivalida la definizione acquisita dell’esemplare e il blocco fissato al momento della conferma. Se il profilo dichiara `itemActivation.requiresHeld`, deve risultare che il portatore impugna l’esemplare nella sua revisione corrente. In assenza di un’osservazione, Il Dungeon Master può attestare l’impugnatura per quella singola attivazione. Un rilascio già registrato richiede una nuova presa prima dell’attivazione.

`rangeFeet` limita la distanza che Il Dungeon Master può attestare in uno spazio libero. `initiative` indica iniziativa indipendente, turno condiviso o turno distinto immediatamente dopo quello del controllore. `maxActive` limita le creature contemporanee quando la fonte lo dichiara. `variations` può cambiare tipo, allineamento e descrizioni di azioni per indice, preservando il resto del blocco. `sharesControllerLanguages` dichiara che la creatura comprende le lingue di chi l’ha evocata.

La fonte può indicare `endsAtZero`, `endsOnDeath`, `durationMinutes` e `dismissAction`. La durata avanza con i round effettivi. Il Dungeon Master può attestare il tempo di gioco trascorso fuori dai turni. Per un lancio che richiede concentrazione, `concentrationEnd` determina la scomparsa o la continuità del controllo quando la concentrazione si interrompe. Alla scadenza ordinaria della concentrazione la creatura termina.

Un incantesimo a blocco fisso può dichiarare `durationAnchor: "caster"` in `summon` versione 1. Richiede `durationMinutes` e `concentrationEnd: "dismiss"`. La durata di concentrazione dell’incantesimo deve corrispondere in round, anche a ogni soglia di lancio dichiarata. Combat usa l’orologio fissato alla conferma del lancio, conserva il saldo alla materializzazione e lo riancora quando l’evocazione riprende. I profili a blocco fisso senza questa dichiarazione usano il proprio conteggio a partire dalla comparsa. I profili a varianti con durata finita e cessazione alla perdita di concentrazione usano l’orologio del lanciatore.

Con `persistsBetweenEncounters`, la conclusione mette la creatura in pausa conservando l’istanza, il limite attivo e i round residui. La ripresa riusa il blocco fissato e accetta un’attestazione del tempo trascorso fra gli incontri per le durate finite.

Le reazioni immediate a un colpo possono dichiarare `data.statBlock.actionEconomy.hitReactions`. Il profilo indica la reazione nello stat block, distingue un colpo con tiro per colpire da un colpo in mischia e collega le scelte alle azioni tipizzate della stessa creatura. La portata dell’attacco è dichiarata in piedi. `withinFiveFeet` impone un limite di 5 piedi anche al trigger. `advantage` aggiunge il vantaggio della fonte alle circostanze attive al tavolo. Il Dungeon Master attesta il tiro e, quando manca un’osservazione della portata, la posizione al momento del colpo.

Una reazione a danno tipizzato può dichiarare `data.statBlock.actionEconomy.damageReaction`. Il profilo indica la reazione nello stat block, il raggio dell’area e il tiro salvezza fisico. `incomingDamageTypes` può limitare i tipi di danno in ingresso. Senza questo campo l’innesco riguarda ogni danno effettivo. Il server considera le componenti effettive dopo le difese, anche se assorbite dai PF temporanei. Il Dungeon Master attesta le creature coinvolte al momento del danno e registra i totali fisici. Il riferimento del danno resta associato al partecipante che lo ha subito. `conditionOnFailure` può applicare Assordato ai singoli bersagli che falliscono il TS per il numero di round dichiarato.

Per una transizione guidata dai PF, `data.statBlock.actionEconomy.phase.summon` può dichiarare un riferimento `statBlock` esatto, `rangeFeet` e un elenco `variants` di nomi e indici di azione. Ogni variante riceve un partecipante distinto. Il Dungeon Master attesta le posizioni in un solo comando dopo la transizione. Le varianti seguono il turno della creatura che le evoca.

Per gli oggetti `itemActivation` indica il costo di azione, l’eventuale requisito di equipaggiamento e il recupero all’alba. `instanceProperty` richiede un’attestazione sulla singola istanza. Con `limitPerCreator`, il limite vale per controllore e proprietà, anche se il controllore possiede più esemplari. Per i lanci l’azione si paga alla conferma nel dominio Magic. [Esempi sintetici importabili](domains/summon.fixture.json)
