<script lang="ts">
  import {tick} from 'svelte';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Icon from '../../src/ui/Icon.svelte';
  import HorizontalNavigation from '../../src/ui/HorizontalNavigation.svelte';
  import {campaignNavigation} from '../../src/campaigns/view';
  import Hero from './Hero.svelte';
  import LifeState from './LifeState.svelte';
  import DeathDialog from './DeathDialog.svelte';
  import Stats from './Stats.svelte';
  import {resourcePoolList, statDetails} from './fixture';
  import HealthDialog from './HealthDialog.svelte';
  import ReviewDialog from './ReviewDialog.svelte';
  import './review.css';

  const pages = [
    {id:'general',name:'Generale'}, {id:'actions',name:'Azioni'}, {id:'magic',name:'Magia'},
    {id:'inventory',name:'Inventario'}, {id:'features',name:'Privilegi'}, {id:'profile',name:'Profilo'}
  ] as const;
  type Page = typeof pages[number]['id'];
  const query = new URLSearchParams(location.search);
  const playerNavigation = campaignNavigation({role:'player', capabilities:{
    invitePlayers:false, inviteDungeonMasters:false, revokeMembers:false, manageLiveSession:false
  }}, []).primary;

  let theme = $state(query.get('theme') === 'light' ? 'light' : 'dark');
  let density = $state(query.get('density') === 'compact' ? 'compact' : 'comfortable');
  let grouped = $state(query.has('view') ? query.get('view') === 'grouped' : localStorage.getItem('grimoria.review.skillOrder') === 'ability');
  let hp = $state(query.get('state') === 'down' ? 0 : 38);
  let temp = $state(query.get('state') === 'down' ? 0 : 5);
  let down = $derived(hp === 0);
  let inspired = $state(true);
  let page = $state<Page>(pages.find(p=>p.id === query.get('tab'))?.id ?? 'general');
  let healthOpen = $state(query.get('dialog') === 'health');
  let detail = $state('');
  let options = $state(false);
  let collapsed = $state(false);
  let sentinel = $state<HTMLDivElement>();
  let tabStrip = $state<HTMLElement>();
  let stateHeading = $state<HTMLHeadingElement>();
  let lastGeneralScroll = 0;
  let balances = $state<Record<string, number>>({});
  let pool = $derived(resourcePoolList.find(row => row.name === detail));
  let successes = $state(2);
  let failures = $state(1);
  let life = $state<'down'|'stable'|'pending'|'awake'>('down');
  function changeResource(amount: number) {
    if (!pool) return;
    const available = balances[pool.name] ?? pool.current;
    balances[pool.name] = Math.max(0, Math.min(pool.max, available + amount));
  }

  const effectTitle = 'Raggio lunare';
  const inspiration = 'Ispirazione eroica';
  const death = 'Tiri salvezza contro morte';
  const secondary: Record<Exclude<Page,'general'>,{heading:string;items:[string,string][]}> = {
    magic: {heading:'Magia druidica',items:[['Caratteristica da incantatore','Saggezza'],['CD degli incantesimi','15'],['Bonus di attacco','+7'],['Incantesimo in concentrazione', effectTitle]]},
    inventory: {heading:'Equipaggiamento',items:[['Scudo','1'],['Bastone ferrato','1'],['Amuleto della brace','1']]},
    features: {heading:'Privilegi',items:[['Circolo della Luna','Druida'],['Forma Selvatica','Druida'],['Scurovisione','Elfa alta']]},
    actions: {heading:'Armi equipaggiate',items:[['Bastone ferrato','Mischia']]},
    profile: {heading:'Profilo di Iria',items:[['Lignaggio','Elfa alta'],['Background','Guida']]}
  };

  $effect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.density = density;
  });
  $effect(() => {
    const marker = sentinel;
    if (!marker || page !== 'general') return;
    const update = () => { collapsed = marker.getBoundingClientRect().bottom <= 0; };
    const observer = new IntersectionObserver(update);
    observer.observe(marker);
    update();
    return ()=>observer.disconnect();
  });

  function selectPage(id: Page) {
    if (page === id) return;
    if (page === 'general') lastGeneralScroll = window.scrollY;
    page = id;
    collapsed = false;
    void tick().then(()=>window.scrollTo({top:id === 'general' ? lastGeneralScroll : 0, behavior:'instant'}));
  }
  function moveTab(event:KeyboardEvent, index:number) {
    const offset = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (!offset && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? pages.length-1 : (index + offset + pages.length) % pages.length;
    selectPage(pages[next].id);
    void tick().then(() => {
      const button = tabStrip?.querySelectorAll('button')[next];
      button?.focus({preventScroll: true});
      if (button && tabStrip) {
        const offset = button.offsetLeft - tabStrip.offsetLeft;
        if (offset < tabStrip.scrollLeft) tabStrip.scrollLeft = offset;
        else if (offset + button.offsetWidth > tabStrip.scrollLeft + tabStrip.clientWidth) {
          tabStrip.scrollLeft = offset + button.offsetWidth - tabStrip.clientWidth;
        }
      }
    });
  }
  function switchOrder() {
    grouped = !grouped;
    localStorage.setItem('grimoria.review.skillOrder', grouped ? 'ability' : 'alphabetical');
  }
  function fixtureHealth(current:number, temporary:number) {
    if (current === 0 && hp > 0) { successes = 0; failures = 0; life = 'down'; }
    if (current > 0) life = 'awake';
    hp = current;
    temp = temporary;
  }
</script>

<header class="review-mast">
  <div class="mast-content">
    <div class="campaign-name"><img src="/icons/grimoria-192.png" alt="" width="34" height="34" /><span class="wordmark">Grimoria</span><span class="mast-separator"></span><span class="campaign-title">Le Terre di Bruma</span></div>
    <button class="review-settings" type="button" aria-label="Impostazioni del prototipo" aria-haspopup="dialog" onclick={()=>options = true}><SlidersHorizontal size={18}/><span>Prototipo</span></button>
  </div>
</header>
<main id="review-sheet" class="companion-page" class:down>
  {#if page === 'general'}
    <div class="hero-extended" inert={collapsed}><Hero {down} {hp} {temp} {inspired} onhealth={()=>healthOpen=true} oninspect={(title)=>detail=title} /></div>
    <div class="compact-threshold" bind:this={sentinel}></div>
  {/if}
  <div class="pinned" class:overlay={collapsed && page === 'general'}>
    <div class="pinned-content">
      {#if page !== 'general' || collapsed}<Hero compact {down} {hp} {temp} {inspired} onhealth={()=>healthOpen=true} oninspect={(title)=>detail=title} />{/if}
      <div class="sheet-tabs" role="tablist" aria-label="Sezioni della scheda" bind:this={tabStrip}>
        {#each pages as p,index}
          <button type="button" id={'tab-'+p.id} role="tab" aria-selected={page === p.id} aria-controls="sheet-content" tabindex={page === p.id ? 0 : -1}
            onkeydown={(e)=>moveTab(e,index)} onclick={()=>selectPage(p.id)}>{p.name}</button>
        {/each}
      </div>
    </div>
  </div>
  <div id="sheet-content" role="tabpanel" aria-labelledby={'tab-'+page} tabindex="0">
    {#if page === 'general'}
      {#if down}
        {#if life === 'stable' || life === 'pending'}
          <section class="condition-note"><h2 tabindex="-1" bind:this={stateHeading}>{life === 'stable' ? 'Stabilizzata' : 'Decisione del Dungeon Master'}</h2><p>{life === 'stable' ? 'Iria è a 0 PF. I tiri salvezza contro morte sono sospesi.' : 'La morte definitiva richiede la conferma del Dungeon Master.'}</p></section>
        {:else}<LifeState {successes} {failures} oninspect={(title)=>detail=title}/>{/if}
      {/if}
      <Stats {grouped} {balances} ontoggle={switchOrder} oninspect={(title)=>detail=title}/>
    {:else}
      <section class="subpage">
        <h2>{secondary[page].heading}</h2>
        <dl>{#each secondary[page].items as row}<div><dt>{row[0]}</dt><dd>{row[1]}</dd></div>{/each}</dl>
        {#if page === 'profile'}<h3>Backstory</h3><p class="reading-prose">Iria conosce la via che il fiume seguiva prima della piena. Ogni inverno torna a cercarla sotto il ghiaccio.</p>{/if}
      </section>
    {/if}
  </div>
</main>
<HorizontalNavigation label="Navigazione campagna" placement="bottom" destinations={playerNavigation} current="characters" controls="review-sheet" onNavigate={()=>selectPage('general')}/>
{#if healthOpen}<HealthDialog {down} {hp} {temp} onapply={fixtureHealth} onclose={()=>healthOpen=false}/>{/if}
{#if options}
  <ReviewDialog title="Impostazioni del prototipo" onclose={()=>options=false}>
    <p class="fixture-note">Iria è un personaggio di prova. Le operazioni sulla scheda durano fino alla chiusura o al ricaricamento della pagina.</p>
    <div class="review-field"><label for="review-theme">Tema</label><select id="review-theme" bind:value={theme}><option value="dark">Shadowfell</option><option value="light">Celestia</option></select></div>
    <div class="review-field"><label for="review-density">Densità</label><select id="review-density" bind:value={density}><option value="comfortable">Comfortable</option><option value="compact">Compact</option></select></div>
    <div class="review-field"><label for="review-state">Condizione iniziale</label><select id="review-state" value={down ? 'down' : 'active'} onchange={(e)=>{const injured=e.currentTarget.value==='down'; fixtureHealth(injured ? 0 : 38, injured ? 0 : 5); if (injured) { successes=2; failures=1; life='down'; }}}><option value="active">In gioco</option><option value="down">A 0 PF</option></select></div>
  </ReviewDialog>
{/if}
{#if detail === death}
  <DeathDialog {successes} {failures} onclose={()=>detail=''} onresult={result=>{
    life = result.status;
    successes = result.successes;
    failures = result.failures;
    if (life === 'awake') fixtureHealth(1, temp);
    detail = '';
    if (life !== 'down') void tick().then(() => {
      const target = stateHeading ?? document.querySelector<HTMLElement>('.pinned .health, .hero-extended:not([inert]) .health');
      target?.focus({preventScroll: true});
    });
  }}/>
{:else if detail}
  <ReviewDialog title={detail} onclose={()=>detail=''}>
    {#if detail === effectTitle}
      <p class="reading-prose">Iria mantiene un raggio di luce sulla zona scelta. La concentrazione lega l’incantesimo alla druida finché riesce a sostenerlo.</p>
      <dl class="companion-facts"><div><dt>Origine</dt><dd>Magia druidica</dd></div><div><dt>Concentrazione</dt><dd>Attiva</dd></div></dl>
    {:else if detail === inspiration}
      <p class="reading-prose">{inspired ? 'Puoi spendere l’Ispirazione per ritirare un dado appena tirato al tavolo. Tieni il nuovo risultato.' : 'Iria ha già speso la sua Ispirazione eroica.'}</p>
      <dl class="companion-facts"><div><dt>Stato</dt><dd>{inspired ? 'Disponibile' : 'Assente'}</dd></div></dl>
      {#if inspired}<button class="shell-button shell-primary" onclick={()=>{inspired=false;detail='';}}>Spendi Ispirazione</button>{/if}
    {:else if statDetails[detail]}
      <p class="reading-prose">{statDetails[detail].description}</p>
      {#if pool}
        <dl class="companion-facts"><div><dt>Disponibili</dt><dd>{balances[pool.name] ?? pool.current} / {pool.max}</dd></div></dl>
        <div class="pool-actions"><button type="button" class="shell-button" disabled={(balances[pool.name] ?? pool.current) < 1} onclick={()=>changeResource(-1)}>Consuma un utilizzo</button>
          <button type="button" class="shell-button" disabled={(balances[pool.name] ?? pool.current) >= pool.max} onclick={()=>changeResource(1)}>Ripristina un utilizzo</button></div>
      {:else if statDetails[detail].parts}
        <dl class="companion-facts">{#each statDetails[detail].parts ?? [] as part}<div><dt>{part.label}</dt><dd>{part.value}</dd></div>{/each}</dl>
      {/if}
      {#if statDetails[detail].source}<p class="source-note">Fonte · {statDetails[detail].source}</p>{/if}
    {/if}
  </ReviewDialog>
{/if}
