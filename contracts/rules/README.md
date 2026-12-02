# Copertura delle regole in gioco

Il [registro v1](coverage.v1.json) elenca le meccaniche PF della v0.5.0, le fonti con revisione e le prove sintetiche. La qualifica del ciclo prosegue quando una release introduce nuove meccaniche o interazioni fra fonti. [Session Cycle](../../docs/session-cycle-v05.md) · [Issue #381](https://github.com/ImJstNickDev/Grimoria/issues/381)

| Stato | Comportamento |
| --- | --- |
| `automatic` | Il server calcola o applica la regola da dati qualificati. |
| `interactive` | La persona autorizzata dichiara una quantità o compie una scelta. |
| `assisted` | Il server propone un esito qualificato e attende una conferma. |
| `manual-uncovered` | Il tavolo decide l'esito. La fonte o l'interazione richiede ancora qualifica. |
| `not-applicable` | La meccanica è esterna ai comandi PF della scheda personaggio in questa release. |

## Prove e fonti

Eseguire `cargo test --locked -p grimoria-compendium --test hit_points` per verificare i casi elencati nel registro. Il calcolo usa i tredici tipi 2024. Un singolo evento contiene un subtotale per tipo. Una componente Generico può usare una difesa qualificata valida per tutti i danni. Per un danno originale si applicano immunità, resistenza arrotondata per difetto e vulnerabilità, con una sola applicazione per ciascuna difesa. Il danno finale comunicato dal tavolo e il danno calcolato dal server consumano prima i PF temporanei. [Regole ufficiali 2024](https://www.dndbeyond.com/sources/dnd/br-2024/playing-the-game)

La modalità assistita usa il calcolo della modalità automatica e richiede conferma. Il Dungeon Master può dichiarare difese tipizzate per il personaggio e registrare il valore finale scelto al tavolo. Quando una condizione indeterminabile potrebbe cambiare il totale, il tavolo fornisce il valore finale. Questo percorso gestisce anche riduzioni, bonus e altre regole di danno che richiedono ancora qualifica.

Con `DATABASE_URL` puntato a un PostgreSQL 18 di prova e un ruolo che può creare database, eseguire `cargo test --locked -p grimoria-server --test game_hp -- --ignored` per verificare il flusso assistito e l'override del Dungeon Master.

Il corpus dei manuali del tavolo è l'insieme dei dodici archivi dell'indice Builder 1.3.0, incluse due dipendenze o raccolte ausiliarie. L'audit locale ha verificato digest e manifesti, quindi esaminato la struttura delle voci. I 26 riferimenti di tipo appartengono alle due edizioni del manuale base. Le difese strutturate si trovano nei blocchi statistiche di creature e PNG. L'attivazione automatica delle difese dei personaggi dai manuali del tavolo richiede dati dichiarativi qualificati. [Qualifica del Compendium](../compendium/manual-verification.md)

Nel repository locale dei manuali, `python mapping/audit_hit_points.py` riproduce `verifiche/hit-points-v0.5.0.json` partendo dall'indice esatto. L'audit riguarda i campi meccanici degli archivi. Le fonti, il testo, i riferimenti per singola voce e gli archivi restano nel repository locale.

## Estensione del registro

Per una nuova meccanica aggiungere un identificatore stabile, le fonti e revisioni, lo stato della meccanica e i casi sintetici eseguibili. Verificare anche la combinazione con le fonti già supportate, i limiti, la modalità assistita e l'override del Dungeon Master. Conservare l'esito sui pack reali nel repository locale e citare il nuovo rapporto dal registro. Se una fonte introduce una condizione che il server non sa valutare, registrare il caso e il percorso manuale. Un nuovo pack può estendere la copertura con dati e condizioni dichiarati.
