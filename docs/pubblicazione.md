# Pubblicazione stabile

Il workflow di release seleziona un commit di `main` dopo la chiusura della milestone e il passaggio dei controlli. Compila e prova i due eseguibili di Studio e un singolo archivio OCI per Linux amd64 dallo stesso commit. Il tag Git usa il prefisso `v`, ad esempio `v0.1.0`. Il tag OCI usa la stessa versione, ad esempio `ghcr.io/imjstnickdev/grimoria:0.1.0`.

## Configurazione GitHub

- Abilitare **Immutable releases** nelle impostazioni del repository prima della prima release e mantenerlo abilitato. Un amministratore può controllare l'impostazione con `gh api repos/ImJstNickDev/Grimoria/immutable-releases --jq .enabled`. La lettura dell'impostazione richiede il permesso **Administration**. Il token del job verifica l'immutabilità della singola release pubblicata prima di poter aggiornare `latest`. [Immutabilità delle release](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/establish-provenance-and-integrity/prevent-release-changes)
- Usare l'environment Actions `release` e consentire il deploy da `main`. Il workflow usa il token integrato di GitHub con scrittura sui contenuti e sui package e i permessi di lettura richiesti dal gate.
- GHCR crea il package privato al primo push. Un amministratore lo rende pubblico in **Package settings → Change visibility** quando compare. Se il package esiste già, concedere al repository Grimoria accesso in **Manage Actions access**. [Configurazione del Container registry](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)

## Sequenza verificata

1. Il job di pubblicazione tiene una coda condivisa fra tutte le versioni e verifica di nuovo il gate per il tag e lo SHA attesi. Un candidato che diventerebbe `latest` deve includere nella propria storia il commit della versione stabile precedente. Se il candidato è più vecchio, integrare su `main` una PR della milestone che includa quel commit e attendere la CI sul nuovo SHA.
2. Verifica le etichette OCI, i checksum e i metadati dei due eseguibili prodotti dai job a monte. Crea o riprende la bozza GitHub, carica gli allegati mancanti e confronta dimensioni e SHA-256 con quelli attestati da GitHub. Allega i due eseguibili e `grimoria-provenance.json`, che registra versione, commit, digest OCI, digest e dimensione di ciascun eseguibile.
3. Copia l'immagine preservando il digest originale. Se un tag versionato esiste, prosegue soltanto quando il manifest è identico. Scarica senza credenziali manifest, configurazione e layer del tag versione e verifica il digest del risultato.
4. Pubblica la GitHub Release e verifica immutabilità, commit del tag e tutti gli allegati. Promuove `latest` dallo stesso digest su GHCR e lo verifica in lettura anonima. La precedenza SemVer sulle release pubblicate e sull'immagine già etichettata `latest` impedisce a una ripresa tardiva di arretrare l'alias.

## Riprendere una pubblicazione interrotta

Se la release si ferma dopo aver creato il package privato, impostare la visibilità pubblica di GHCR e rieseguire i job falliti. Lo stesso comando riprende una bozza incompleta o un push del tag versione interrotto.

```sh
gh run rerun RUN_ID --failed
```

Usare il run originale e conservare gli artefatti Actions per l'intera finestra di ripresa prevista dal progetto. Il job riutilizza soltanto le risorse che corrispondono a SHA e digest di quel run. In caso di conflitto verificare la provenienza del tag, della bozza o degli allegati. Usare il workflow come unico autore dei tag OCI della versione. Una release pubblicata che richiede binari differenti si corregge con una nuova versione.

Se la release è già immutabile e resta soltanto da aggiornare `latest`, usare il comando seguente anche dopo la scadenza degli artefatti Actions. Il job rilegge il tag Git, il manifesto della release, i metadati degli eseguibili e il digest del tag versionato su GHCR. Può completare l'alias senza ricompilare o ricaricare gli artefatti.

```sh
gh workflow run release.yml --ref main -f resume_tag=v0.1.0
```

## Quando la milestone richiede un nuovo commit

Se le issue della milestone richiedono un nuovo commit dopo la creazione della bozza o del tag OCI, riservare un numero di patch nuovo alla stessa milestone. Per esempio, un tentativo interrotto per `v0.2.0` può essere seguito da `v0.2.1`.

1. Applicare questa procedura ai tentativi interrotti prima della pubblicazione stabile, dopo che è terminato il job di pubblicazione precedente. Scegliere il prossimo numero di patch libero fra milestone, tag Git, release anche in bozza e tag OCI. Conservare la bozza, i suoi allegati e l’eventuale tag OCI con il digest originale. La release immutabile su GitHub attesta la pubblicazione, anche se il tag OCI del tentativo è già scaricabile.
2. Rinominare la milestone esistente, mantenendo lo stesso numero e tutte le issue. La rinomina rende superato il tentativo precedente e lascia intatte le verifiche di chiusura via PR, `Contratto PR` e `Fondamenta`. Registrare nella descrizione della milestone il tag superato e il run di pubblicazione, così il numero resta riservato al tentativo originale. [Aggiornare una milestone su GitHub](https://docs.github.com/en/rest/issues/milestones#update-a-milestone)
3. Lasciare ripartire il gate automatico oppure avviare un nuovo run per il tag di sostituzione. Per accelerare il nuovo run della milestone `#2`, usare questi comandi dopo aver controllato il numero e il tag scelti.

```sh
gh api --method PATCH repos/ImJstNickDev/Grimoria/milestones/2 -f title=v0.2.1
gh workflow run release.yml --ref main -f resume_tag=v0.2.1
```
