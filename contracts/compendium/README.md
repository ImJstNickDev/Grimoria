# Content Pack v1

Il contratto JSON Schema 2020-12 parte da [pack.schema.json](pack.schema.json). Il documento combina il [manifest multifonte](manifest.schema.json), la [struttura comune delle voci](envelope.schema.json) e le [meccaniche di ogni categoria](domains/data.schema.json). Gli identificativi assoluti degli schemi servono alla risoluzione dei riferimenti con un registro locale. Il server e il convertitore includono gli schemi nella build.

Il documento canonico contiene `manifest` ed `entries`. Nell’archivio ZIP i valori delle due proprietà occupano rispettivamente `manifest.json` ed `entries.json`. Il manifest può dichiarare un elenco `assets` con percorsi relativi sotto `assets/` e digest SHA-256 esadecimali minuscoli. Ogni asset dichiarato deve essere presente e verificabile. Il percorso occupa al massimo 1024 byte UTF-8.

## Identità, provenienza e lingue

La release di un pacchetto è la coppia `id`, `version`. La versione segue SemVer e le dipendenze fissano una release esatta. Ogni fonte ha una chiave, un nome editoriale, una famiglia e un’edizione. Gli identificativi indicizzati di pacchetto, fonte e voce e le versioni hanno un massimo di 256 caratteri ASCII, per consentire anche gli indici composti del catalogo. La famiglia accomuna le varianti dello stesso libro. Ogni voce dichiara la propria fonte, anche se il pacchetto contiene più manuali.

L’identità di una voce segue il formato `kind.source.slug`. Il nome tradotto può cambiare senza modificare la chiave. Due edizioni omonime usano chiavi di fonte distinte. Una correzione della stessa voce conserva la chiave, incrementa `revision` e arriva in una successiva release del pacchetto. In ciascuna release compare una sola revisione per identità. Conservare il riferimento completo a pacchetto, release, identità e revisione permette di riaprire i dati già usati da una scheda.

Le traduzioni di una revisione occupano `translations`. Ogni lingua presente deve figurare nel manifest. Nome e descrizione inglesi sono obbligatori con la chiave `en`, utilizzata anche per il fallback. Ogni traduzione può dichiarare alias. Gli esempi sintetici usano il [pacchetto multifonte](fixtures/multisource.json) e il suo [supplemento](fixtures/supplement.json). Le 35 voci del [Lantern Atlas](domains/lantern-atlas.fixture.json) illustrano insieme tutte le 33 categorie della v1.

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

## Verifica

Dalla radice del repository eseguire `cargo test -p grimoria-compendium --test contract`. Le prove controllano lo schema completo in modalità offline, le edizioni omonime, l’identità dopo un’errata e l’estensione della lista di classe mediante una dipendenza.
