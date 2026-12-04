<script lang="ts">
  import {onMount, tick} from 'svelte';
  import Star from '@lucide/svelte/icons/star';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Icon from '../../src/ui/Icon.svelte';
  import HorizontalNavigation from '../../src/ui/HorizontalNavigation.svelte';
  import {campaignNavigation} from '../../src/campaigns/view';
  import {createOverlaySession} from '../../src/ui/overlay-session';
  import Hero from './Hero.svelte';
  import LifeState from './LifeState.svelte';
  import DeathDialog from './DeathDialog.svelte';
  import Stats from './Stats.svelte';
  import SecondarySections from './SecondarySections.svelte';
  import {defaultFavoriteIds, findAttackFavorite} from './favorites';
  import {getHeaderMetrics, headerMetricDetails} from './header-sheet-metrics';
  import portraitUrl from './portrait.webp';
  import Resources from './Resources.svelte';
  import SheetPages from './SheetPages.svelte';
  import EffectHud from './EffectHud.svelte';
  import {getReviewEffects, type EffectMode} from './effects-fixture';
  import {capabilityDetails, capabilityPools, poolBalance, type Pool, type Rest} from './capabilities';
  import {getStatDetails} from './fixture';
  import HealthDialog from './HealthDialog.svelte';
  import ReviewDialog from '../../src/game/runtime/CompanionDialog.svelte';
  import './review.css';

  const pages = [
    {id:'general', name:'Generale'}, {id:'resources', name:'Risorse'}, {id:'magic', name:'Magia'},
    {id:'inventory', name:'Inventario'}, {id:'profile', name:'Profilo'}
  ] as const;
  type Page = typeof pages[number]['id'];
  const query = new URLSearchParams(location.search);
  const playerNavigation = campaignNavigation({role:'player', capabilities:{
    invitePlayers:false, inviteDungeonMasters:false, revokeMembers:false, manageLiveSession:false
  }}, []).primary;
  const initialEffects = query.get('effects');
  const initialRest = query.get('rest');
  const startedDown = query.get('state') === 'down';
  const characterName = query.get('name') || 'Iria Valcorvo';
  const inspiration = 'Ispirazione eroica';
  const death = 'Tiri salvezza contro morte';

  let theme = $state<'light' | 'dark'>(query.get('theme') === 'light' ? 'light' : 'dark');
  let density = $state(query.get('density') === 'compact' ? 'compact' : 'comfortable');
  let multiclass = $state(query.get('character') === 'multi');
  let many = $state(query.get('many') === '1');
  let combat = $state(query.get('combat') === '1');
  let roundsSuspended = $state(false);
  let effectsMode = $state<EffectMode>(initialEffects === 'none' || initialEffects === 'many' || initialEffects === 'one' ? initialEffects : startedDown ? 'many' : 'one');
  let concentrationEnded = $state(startedDown);
  let activeEffects = $derived(getReviewEffects(effectsMode, concentrationEnded));
  let effectCount = $derived(activeEffects.length);
  let hp = $state(startedDown ? 0 : 38);
  let temp = $state(startedDown ? 0 : 5);
  let down = $derived(hp === 0);
  let inspired = $state(query.get('inspired') !== '0');
  let rest = $state<Rest | null>(initialRest === 'short' || initialRest === 'long' ? initialRest : null);
  let page = $state<Page>(initialRest === 'short' || initialRest === 'long' ? 'profile' : pages.find(p=>p.id === query.get('tab'))?.id ?? 'general');
  let healthOpen = $state(query.get('dialog') === 'health');
  let effectsOpen = $state(query.get('panel') === 'effects' && query.get('dialog') !== 'health');
  let detail = $state('');
  let spellSlot = $state<Pool>();
  let options = $state(false);
  let collapsed = $state(false);
  let bar: HTMLDivElement;
  let sheet: HTMLDivElement;
  let sentinel = $state<HTMLDivElement>();
  let tabStrip = $state<HTMLElement>();
  let tabShell = $state<HTMLElement>();
  let tabOverflow = $state(false);
  let tabAtEnd = $state(false);
  function updateTabEdge() {
    if (tabStrip) tabAtEnd = tabStrip.scrollLeft + tabStrip.clientWidth >= tabStrip.scrollWidth - 2;
  }
  $effect(() => {
    const strip = tabStrip;
    const shell = tabShell;
    if (!strip || !shell || forcedLive) return;
    function measure() {
      if (!strip || !shell) return;
      const children = [...strip.children] as HTMLElement[];
      const first = children[0], last = children.at(-1);
      if (first && last) tabOverflow = last.offsetLeft + last.offsetWidth - first.offsetLeft > shell.clientWidth - (shell.querySelector<HTMLElement>('[data-effects-trigger]')?.offsetWidth ?? 0) + 1;
      revealTab(page);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(shell);
    observer.observe(strip);
    for (const child of strip.children) observer.observe(child);
    measure();
    return () => observer.disconnect();
  });
  function revealTab(id: Page) {
    const active = document.getElementById('tab-' + id);
    if (!tabStrip || !active) return;
    const left = active.getBoundingClientRect().left - tabStrip.getBoundingClientRect().left;
    if (left < 0) tabStrip.scrollLeft += left;
    else if (left + active.offsetWidth > tabStrip.clientWidth) tabStrip.scrollLeft += left + active.offsetWidth - tabStrip.clientWidth;
    updateTabEdge();
  }
  function shiftTabs() {
    if (!tabStrip) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    tabStrip.scrollBy({left: (tabAtEnd ? -1 : 1) * tabStrip.clientWidth * .85, behavior: reduced ? 'instant' : 'smooth'});
  }
  let stateHeading = $state<HTMLHeadingElement>();
  let liveHeading = $state<HTMLHeadingElement>();
  let lastGeneralScroll = 0;
  let balances = $state<Record<string, number>>({});
  let pools = $derived(capabilityPools(multiclass, many));
  let headerMetrics = $derived(getHeaderMetrics(activeEffects, down));
  let details = $derived({...getStatDetails(multiclass, activeEffects), ...capabilityDetails(multiclass, many), ...headerMetricDetails(headerMetrics)});
  let favoriteIds = $state<string[]>(query.get('favorites') === 'none' ? [] : [...defaultFavoriteIds]);
  function toggleFavorite(id: string) {
    if (!findAttackFavorite(id, multiclass)) return;
    favoriteIds = favoriteIds.includes(id) ? favoriteIds.filter(value => value !== id) : [...favoriteIds, id];
  }
  let detailFavorite = $derived(findAttackFavorite(detail, multiclass));
  let favoriteOpener: HTMLButtonElement | undefined;
  let favoriteIndex = -1;
  function returnToFavorite(): HTMLElement | undefined {
    if (favoriteOpener?.isConnected) return favoriteOpener;
    if (favoriteIndex < 0) return;
    const rows = document.querySelectorAll<HTMLButtonElement>('[data-favorite-summary]');
    return rows[Math.min(favoriteIndex, rows.length - 1)] ?? document.getElementById('favorite-attacks-heading') ?? undefined;
  }
  function selectSourceFavorite(id: string, opener: HTMLButtonElement) {
    const favorite = findAttackFavorite(id, multiclass);
    if (!favorite) return;
    if (favoriteIds.includes(id)) inspect(favorite.name, opener);
    else toggleFavorite(id);
  }
  async function closeDetail() {
    const target = returnToFavorite();
    favoriteOpener = undefined;
    favoriteIndex = -1;
    detail = '';
    await tick();
    if (!transitioning && !forcedLive) target?.focus({preventScroll: true});
  }
  let pool = $derived(pools.find(row => row.name === detail));
  let entry = $derived(details[detail]);
  let successes = $state(2);
  let failures = $state(1);
  let life = $state<'down'|'stable'|'pending'|'awake'>(startedDown ? 'down' : 'awake');

  const surfaces = createOverlaySession();
  let forcedLive = $state(false);
  let transitioning = false;
  let screenBeforeLive = 0;
  let originBeforeLive: HTMLElement | null = null;
  let liveTimer: number | undefined;
  let liveScheduled = $state(false);

  onMount(() => {
    const unregister = surfaces.register(() => {
      healthOpen = false;
      effectsOpen = false;
      detail = '';
      options = false;
    });
    function shortcut(event: KeyboardEvent) {
      if (event.altKey && event.shiftKey && event.code === 'KeyL' && !event.repeat) {
        event.preventDefault();
        if (forcedLive) void leaveLive();
        else void enterLive();
      }
    }
    window.addEventListener('keydown', shortcut, true);
    return () => {
      window.removeEventListener('keydown', shortcut, true);
      unregister();
      clearTimeout(liveTimer);
    };
  });

  async function enterLive() {
    if (forcedLive || transitioning) return;
    transitioning = true;
    clearTimeout(liveTimer);
    liveScheduled = false;
    screenBeforeLive = window.scrollY;
    originBeforeLive = returnToFavorite() ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    favoriteOpener = undefined;
    favoriteIndex = -1;
    surfaces.closeTransientSurfaces();
    await tick();
    forcedLive = true;
    await tick();
    window.scrollTo({top:0, behavior:'instant'});
    liveHeading?.focus({preventScroll:true});
    transitioning = false;
  }

  async function leaveLive() {
    if (!forcedLive || transitioning) return;
    transitioning = true;
    forcedLive = false;
    await tick();
    window.scrollTo({top:screenBeforeLive, behavior:'instant'});
    const target = originBeforeLive?.isConnected && originBeforeLive.getClientRects().length
      ? originBeforeLive : document.getElementById('tab-' + page);
    target?.focus({preventScroll:true});
    transitioning = false;
  }

  function scheduleLive() {
    clearTimeout(liveTimer);
    options = false;
    liveScheduled = true;
    liveTimer = window.setTimeout(enterLive, 5000);
  }

  $effect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.density = density;
  });
  $effect(() => {
    const marker = sentinel;
    const general = page === 'general';
    if (!bar || !sheet || forcedLive || (general && !marker)) return;
    const nativeClip = CSS.supports('animation-range: exit-crossing');
    let threshold = 0;
    function update() {
      collapsed = general && window.scrollY >= threshold;
      if (!nativeClip) {
        sheet.style.clipPath = (!general || collapsed) ? `inset(${Math.max(0, bar.getBoundingClientRect().bottom - sheet.getBoundingClientRect().top)}px -8px -8px)` : '';
      }
    }
    function measure() {
      if (marker) threshold = marker.getBoundingClientRect().bottom + window.scrollY;
      sheet.style.setProperty('--sheet-bar-height', bar.offsetHeight + 'px');
      update();
    }
    const size = new ResizeObserver(measure);
    size.observe(bar);
    if (marker?.previousElementSibling) size.observe(marker.previousElementSibling);
    measure();
    window.addEventListener('scroll', update, {passive: true});
    return () => {
      size.disconnect();
      window.removeEventListener('scroll', update);
      sheet?.style.removeProperty('clip-path');
    };
  });

  async function selectPage(id: Page) {
    if (page === id) return;
    if (page === 'general') lastGeneralScroll = window.scrollY;
    page = id;
    rest = null;
    collapsed = false;
    await tick();
    revealTab(id);
    window.scrollTo({top:id === 'general' ? lastGeneralScroll : 0, behavior:'instant'});
  }
  async function openRest(target: Rest) {
    await selectPage('profile');
    rest = target;
  }
  async function openProfile() {
    await selectPage('profile');
    document.getElementById('tab-profile')?.focus({preventScroll:true});
  }
  function moveTab(event:KeyboardEvent, index:number) {
    const offset = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (!offset && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? pages.length-1 : (index + offset + pages.length) % pages.length;
    void selectPage(pages[next].id).then(() => {
      const button = tabStrip?.querySelectorAll('button')[next];
      button?.focus({preventScroll:true});
      revealTab(pages[next].id);
    });
  }
  function changeBalances(changes: Record<string,number>) {
    const valid = Object.entries(changes).every(([name, value]) => {
      const pool = pools.find(p => p.name === name);
      return pool && Number.isInteger(value) && value >= 0 && value <= pool.max;
    });
    if (valid) balances = {...balances, ...changes};
  }
  function changeResource(target: Pool, amount: number) {
    changeBalances({[target.name]: poolBalance(target, balances) + amount});
  }
  function fixtureHealth(current:number, temporary:number) {
    if (current === 0 && hp > 0) { successes = 0; failures = 0; life = 'down'; concentrationEnded = true; }
    if (current > 0) life = 'awake';
    hp = current;
    temp = temporary;
  }
  function setCombat(next: boolean) {
    if (combat && !next) roundsSuspended = true;
    combat = next;
  }
  function fixtureCondition(injured: boolean) {
    fixtureHealth(injured ? 0 : 38, injured ? 0 : 5);
    concentrationEnded = injured;
    if (injured) { successes=2; failures=1; life='down'; }
  }
  function inspect(title: string, opener?: HTMLButtonElement, slot?: Pool) {
    spellSlot = slot;
    favoriteOpener = opener;
    favoriteIndex = opener ? [...document.querySelectorAll('[data-favorite-summary]')].indexOf(opener) : -1;
    opener?.focus({preventScroll: true});
    detail = title;
  }
</script>

{#snippet hero(compact = false)}
  <Hero metrics={headerMetrics} {compact} {down} {hp} {temp} {inspired} {characterName} {multiclass} {balances}
    onhealth={()=>healthOpen=true} oninspect={inspect} onprofile={openProfile} />
{/snippet}

<div hidden={forcedLive}>
  <header class="review-mast">
    <div class="mast-content">
      <div class="campaign-name"><img src="/icons/grimoria-192.png" alt="" width="34" height="34" /><span class="wordmark">Grimoria</span><span class="mast-separator"></span><span class="campaign-title">Le Terre di Bruma</span></div>
      <button class="review-settings" type="button" aria-label="Impostazioni del prototipo" aria-haspopup="dialog" onclick={()=>options = true}><SlidersHorizontal size={18}/><span>Prototipo</span></button>
    </div>
  </header>
  <main id="review-sheet" class="companion-page" class:peril={down && life === 'down'} class:general={page === 'general'} class:down>
    <div class="body-art" aria-hidden="true"><img src={portraitUrl} width="480" height="640" alt="" fetchpriority="high"/></div>
    <div class="sheet-fade" aria-hidden="true"></div>
    {#if page === 'general'}
      <div class="hero-extended" inert={collapsed} aria-hidden={collapsed}>
        {@render hero()}
        {#if down}
          <LifeState status={life === 'awake' ? 'down' : life} {successes} {failures} oninspect={inspect} bind:heading={stateHeading}/>
        {/if}
      </div>
      <div class="compact-threshold" bind:this={sentinel}></div>
    {/if}
    <div class="pinned" class:overlay={collapsed && page === 'general'}>
      <div class="pinned-content" bind:this={bar}>
        {#if page !== 'general' || collapsed}
          {@render hero(true)}
        {/if}
        <div class="tab-shell" bind:this={tabShell}>
        <div class="sheet-tabs" onscroll={updateTabEdge} role="tablist" aria-label="Sezioni della scheda" bind:this={tabStrip}>
          {#each pages as p,index}
            <button type="button" id={'tab-'+p.id} role="tab" aria-selected={page === p.id} aria-controls="sheet-content" tabindex={page === p.id ? 0 : -1}
              onkeydown={(e)=>moveTab(e,index)} onclick={()=>selectPage(p.id)}>{p.name}</button>
          {/each}
        </div>
        {#if tabOverflow}<button type="button" class="tab-shift" onclick={shiftTabs} aria-label={tabAtEnd ? 'Mostra le prime sezioni' : 'Mostra altre sezioni'}><Icon name={tabAtEnd ? 'chevron-left' : 'chevron-right'} size={18}/></button>{/if}
        <button type="button" class="effects-command" data-effects-trigger
          aria-haspopup="dialog" aria-expanded={effectsOpen} aria-label={`Effetti attivi, ${effectCount}`}
          title="Effetti attivi" onclick={event => {
            event.currentTarget.focus({preventScroll:true});
            effectsOpen = true;
          }}>
          <Icon name="effects" size={23} />
          {#if effectCount}<span>{effectCount}</span>{/if}
        </button>
        </div>
      </div>
    </div>
    <div bind:this={sheet} id="sheet-content" class="companion-sheet-content" role="tabpanel" aria-labelledby={'tab-'+page} tabindex="-1">
      <div class="sheet-window">
        <div class="sheet-paper">
          {#if page === 'general'}
            <div class="general-primary">
              <Stats {theme} metrics={headerMetrics} {multiclass} oninspect={inspect}/>
            </div>
            <SecondarySections {favoriteIds} {multiclass} oninspect={inspect}/>
          {:else if page === 'resources'}
            <Resources {favoriteIds} ontogglefavorite={selectSourceFavorite} {multiclass} {many} {balances} oninspect={inspect} onrest={openRest}/>
          {:else}
            <SheetPages {favoriteIds} ontogglefavorite={selectSourceFavorite} {characterName} {hp} {page} {rest} {multiclass} {many} {balances} oninspect={inspect} onbalances={changeBalances}/>
          {/if}
        </div>
      </div>
    </div>
  </main>
  <HorizontalNavigation label="Navigazione campagna" placement="bottom" destinations={playerNavigation} current="characters" controls="review-sheet" onNavigate={()=>selectPage('general')}/>
</div>
{#if !forcedLive && down && life === 'down'}
  <div class="death-save-vignette" aria-hidden="true"></div>
{/if}
{#if forcedLive}
  <main class="review-live" aria-label="Simulazione Live">
    <Icon name="clapperboard" size={40}/>
    <h1 tabindex="-1" bind:this={liveHeading}>Live</h1>
    <p>Simulazione della regia del Dungeon Master</p>
    <button class="shell-button" onclick={leaveLive}>Torna alla scheda</button>
  </main>
{/if}
{#if liveScheduled}<div class="demo-announcement" role="status">Simulazione Live tra 5 secondi</div>{/if}

<EffectHud open={effectsOpen} mode={effectsMode} combat={combat && !roundsSuspended} {concentrationEnded} restoreFocus={()=>!transitioning} onclose={()=>effectsOpen=false}/>
{#if healthOpen}<HealthDialog {down} {hp} {temp} onapply={fixtureHealth} onclose={()=>healthOpen=false}/>{/if}
{#if options}
  <ReviewDialog title="Impostazioni del prototipo" onclose={()=>options=false}>
    <p class="fixture-note">Le scelte modificano questa scheda sintetica fino al ricaricamento della pagina.</p>
    <div class="review-field"><label for="review-theme">Tema</label><select id="review-theme" bind:value={theme}><option value="dark">Shadowfell</option><option value="light">Celestia</option></select></div>
    <div class="review-field"><label for="review-density">Densità</label><select id="review-density" bind:value={density}><option value="comfortable">Comfortable</option><option value="compact">Compact</option></select></div>
    <div class="review-field"><label for="review-class">Personaggio</label><select id="review-class" value={multiclass?'multi':'druid'} onchange={e=>{multiclass=e.currentTarget.value==='multi';balances={};}}><option value="druid">Druida</option><option value="multi">Multiclasse</option></select></div>
    <div class="review-field"><label for="review-abilities">Capacità</label><select id="review-abilities" value={many?'many':'normal'} onchange={e=>many=e.currentTarget.value==='many'}><option value="normal">Essenziali</option><option value="many">Numerose</option></select></div>
    <div class="review-field"><label for="review-state">Condizione</label><select id="review-state" value={down?'down':'active'} onchange={e=>fixtureCondition(e.currentTarget.value==='down')}><option value="active">In gioco</option><option value="down">A 0 PF</option></select></div>
    <div class="review-field"><label for="review-effects">Effetti attivi</label><select id="review-effects" bind:value={effectsMode}><option value="none">Nessuno</option><option value="one">Uno</option><option value="many">Numerosi</option></select></div>
    <div class="review-field"><label for="review-combat">Combattimento</label><input id="review-combat" type="checkbox" checked={combat} onchange={e=>setCombat(e.currentTarget.checked)}/></div>
    {#if combat && roundsSuspended}<div class="review-field"><span>Durate sospese</span><button type="button" class="shell-button" onclick={()=>roundsSuspended=false}>Riprendi il conteggio dei round</button></div>{/if}
    <div class="review-field"><label for="review-inspiration">Ispirazione eroica</label><input id="review-inspiration" type="checkbox" bind:checked={inspired}/></div>
    <div class="review-simulation"><button type="button" class="shell-button" onclick={scheduleLive}>Simula Live tra 5 secondi</button><small>Per attivarla subito usa Alt + Maiusc + L, anche con un dialogo aperto.</small></div>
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
      target?.focus({preventScroll:true});
    });
  }}/>
{:else if detail}
  <ReviewDialog title={detail} onclose={closeDetail}>
    {#if detail === inspiration}
      <p class="reading-prose">Puoi spendere l’Ispirazione per ritirare un dado appena tirato al tavolo. Tieni il nuovo risultato.</p>
      <dl class="companion-facts"><div><dt>Stato</dt><dd>{inspired ? 'Disponibile' : 'Assente'}</dd></div></dl>
      {#if inspired}<button class="shell-button shell-primary" onclick={()=>{inspired=false;detail='';}}>Spendi Ispirazione</button>{/if}
    {:else if entry || pool}
      <p class="reading-prose">{entry?.description ?? pool?.description}</p>
      {#if pool}
        {@const resource = pool}
        {@const current = poolBalance(resource, balances)}
        {@const isSlot = resource.kind === 'slot' || resource.kind === 'pact'}
        <dl class="companion-facts"><div><dt>{spellSlot ? 'Usi gratuiti del lignaggio' : 'Disponibili'}</dt><dd aria-live="polite">{current} / {resource.max}</dd></div></dl>
        <div class="pool-actions">
          <button type="button" class="shell-button" disabled={current === 0} onclick={()=>changeResource(resource, -1)}>{isSlot ? 'Usa uno slot' : 'Consuma un utilizzo'}</button>
          <button type="button" class="shell-button" disabled={current >= resource.max} onclick={()=>changeResource(resource, 1)}>{isSlot ? 'Recupera uno slot' : 'Ripristina un utilizzo'}</button>
        </div>
      {/if}
      {#if entry?.parts?.length}
        <dl class="companion-facts">{#each entry.parts as part}<div><dt>{part.label}</dt><dd>{part.value}</dd></div>{/each}</dl>
      {/if}
      {#if entry?.source || pool?.source}<p class="source-note">Fonte · {entry?.source ?? pool?.source}</p>{/if}
      {#if spellSlot}
        {@const slot = spellSlot}
        {@const current = poolBalance(slot, balances)}
        <dl class="companion-facts"><div><dt>{slot.name}</dt><dd>{current} / {slot.max}</dd></div></dl>
        <button type="button" class="shell-button shell-primary" disabled={current === 0}
          onclick={() => { changeResource(slot, -1); void closeDetail(); }}>Conferma uso dello slot</button>
      {/if}
      {#if detailFavorite}
        {@const favorite = detailFavorite}
        {@const marked = favoriteIds.includes(favorite.id)}
        <div class="favorite-detail-action">
          <button type="button" class="favorite-detail-toggle" aria-pressed={marked} onclick={()=>toggleFavorite(favorite.id)}>
            <Star size={18} fill={marked ? 'currentColor' : 'none'} aria-hidden="true"/>
            {marked ? 'Rimuovi dai preferiti' : 'Aggiungi ai preferiti'}
          </button>
        </div>
      {/if}
    {/if}
  </ReviewDialog>
{/if}
