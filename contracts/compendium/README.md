# Content Pack v1

Il contratto JSON Schema 2020-12 parte da [pack.schema.json](pack.schema.json). Il documento combina il [manifest multifonte](manifest.schema.json), la [struttura comune delle voci](envelope.schema.json) e le [meccaniche di ogni categoria](domains/data.schema.json). Gli identificativi assoluti degli schemi servono alla risoluzione dei riferimenti con un registro locale. Il server e il convertitore includono gli schemi nella build.

Il documento canonico contiene `manifest` ed `entries`. Nell’archivio ZIP i valori delle due proprietà occupano rispettivamente `manifest.json` ed `entries.json`. Il manifest può dichiarare un elenco `assets` con percorsi relativi sotto `assets/` e digest SHA-256 esadecimali minuscoli. Ogni asset dichiarato deve essere presente e verificabile. Il percorso occupa al massimo 1024 byte UTF-8.

## Identità, provenienza e lingue

La release di un pacchetto è la coppia `id`, `version`. La versione segue SemVer e le dipendenze fissano una release esatta. Ogni fonte ha una chiave, un nome editoriale, una famiglia e un’edizione. Gli identificativi indicizzati di pacchetto, fonte e voce e le versioni hanno un massimo di 256 caratteri ASCII, per consentire anche gli indici composti del catalogo. La famiglia accomuna le varianti dello stesso libro. Ogni voce dichiara la propria fonte, anche se il pacchetto contiene più manuali.

L’identità di una voce segue il formato `kind.source.slug`. Il nome tradotto può cambiare senza modificare la chiave. Due edizioni omonime usano chiavi di fonte distinte. Una correzione della stessa voce conserva la chiave, incrementa `revision` e arriva in una successiva release del pacchetto. In ciascuna release compare una sola revisione per identità. Conservare il riferimento completo a pacchetto, release, identità e revisione permette di riaprire i dati già usati da una scheda.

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

## Relazioni

Una relazione appartiene alla voce di origine e contiene `kind` e `target`. Il target è una chiave canonica. La risoluzione considera le voci del pacchetto e le release esatte dichiarate fra le sue dipendenze.

| Relazione | Origine e destinazione |
| --- | --- |
| `addToSpellList` | Un incantesimo aggiunge se stesso alla lista della classe di destinazione. |
| `grants` | La voce concede una voce di gioco. Le destinazioni descrittive `setting`, `adventure` e `lore` usano `references`. |
| `prerequisite` | La voce richiede una voce di gioco. Valgono le stesse destinazioni di `grants`. |
| `revisionOf` | La voce rimanda a un’altra identità della stessa categoria, per esempio la variante di un’altra edizione. |
| `variantOf` | Una variante rimanda all’identità d’origine, della stessa categoria. |
| `references` | Una citazione collega due voci di qualsiasi categoria. |

Le meccaniche possono contenere ulteriori riferimenti `target` tipizzati nel campo `data`. Il validatore controlla l’esistenza anche di questi target. I percorsi di diagnostica JSON sono JSON Pointer RFC 6901. Per esempio, un target errato nella prima relazione della prima voce riceve il percorso `/entries/0/relations/0/target`.

## Selezioni da progressione nel Character Builder

Ogni livello di classe o sottoclasse può dichiarare `featChoices`. Un gruppo contiene un `id`, un eventuale `count` e un insieme di candidati. Può usare le `categories` dei talenti, le `entries` tipizzate oppure `anyEligible: true`. I candidati rispettano il catalogo autorizzato, i prerequisiti e la ripetibilità del talento.

Il campo facoltativo `spellcasting` definisce le scelte a partire da progressioni cumulative `cantrips`, `prepared` e `spellbook`. A ciascun livello il Builder chiede le nuove selezioni dovute all’aumento della progressione. Gli incantesimi del libro e quelli preparati occupano gruppi distinti. Se esiste un libro, la preparazione usa gli incantesimi già scelti al suo interno, compresi quelli aggiunti nello stesso livello.

- Una concessione `{"kind":"entry","entry":{"target":"spell.esempio.luce"},"preparedFor":{"target":"class.esempio.custode"}}` rende l’incantesimo sempre preparato per la classe indicata. Non occupa un posto nella preparazione né offre un duplicato tra le nuove selezioni e sostituzioni di quella classe. Il libro e le liste delle altre classi seguono le proprie regole. Le concessioni senza `preparedFor` mantengono il comportamento precedente.
- `preparedReplacement: true` consente di sostituire un incantesimo preparato a partire dall’avanzamento successivo alla prima preparazione. Il nuovo incantesimo rispetta la lista, gli slot e l’eventuale libro della classe o sottoclasse.
- `slots` associa il livello dello slot alla relativa `progression`. Per `pact` si usano le due progressioni `count` e `level`. Le scelte di una classe usano il proprio limite di livello degli incantesimi.
- `contribution` esprime il `divisor` e l’arrotondamento `rounding` (`up` o `down`) con cui la classe contribuisce agli slot condivisi in una scheda multiclasse.
- `list.class` indica la classe che fornisce la lista tramite le associazioni `addToSpellList`. Una classe senza `list` usa le proprie associazioni. Se `list` contiene solo `entries`, il Builder propone le sole voci elencate. Dichiarando insieme `class` ed `entries`, il Builder unisce i due insiemi.

Le release che dichiarano già gruppi di scelta espliciti in `choices` possono continuare a usarli.

La classe può dichiarare requisiti, concessioni e scelte specifici per il multiclassing con `multiclassPrerequisites`, `multiclassGrants` e `multiclassChoices`. Un record di livello può dichiarare `replacements` per sostituire un talento o un incantesimo, specificando le opzioni ammesse.

Una modifica a una voce già pubblicata richiede una nuova revisione e una nuova versione del pack. Quando cambia una dipendenza esatta va aggiornata anche la release che la dichiara. I pacchetti v1 precedenti restano importabili. Una progressione disponibile soltanto nella descrizione resta consultabile come testo.

## Verifica

Dalla radice del repository eseguire `cargo test -p grimoria-compendium --test contract`. Le prove controllano lo schema completo in modalità offline, le edizioni omonime, l’identità dopo un’errata e l’estensione della lista di classe mediante una dipendenza.

La [qualifica sintetica dei contratti dei manuali](manual-verification.md) elenca gli scenari riproducibili di conversione, installazione e consultazione in campagna.
