<script lang="ts">
  import { api } from '../ui/api';
  import { campaignPath } from '../campaigns/api';
  import { newCommandId } from '../game/command';
  import type { Asset } from '../assets/assets';
  import type { Content } from './model';
  import { duration, timeLabel, type Segment } from './timeline';
  import { message } from './api';
  import SequenceStage from './SequenceStage.svelte';
  let {
    campaignId,
    content = $bindable(),
    revision,
  }: { campaignId: string; content: Content; revision: number } = $props();
  const labels = { text: 'Testo', image: 'Immagine', video: 'Video', animation: 'Animazione' };
  let selected = $state(''),
    kind = $state<Segment['type']>('image'),
    assets = $state<Asset[]>([]),
    error = $state('');
  let cursor = $state(0),
    zoom = $state(1);
  const segments = $derived(content.sequence?.segments ?? []);
  const total = $derived(duration(segments));
  const index = $derived(
    Math.max(
      0,
      segments.findIndex((s) => s.id === selected),
    ),
  );
  const segment = $derived(segments[index]);
  const start = (i: number) => duration(segments.slice(0, i));
  const title = (s: Segment) => assets.find((a) => a.id === s.assetId)?.name || s.text || labels[s.type];
  $effect(() => {
    const ctl = new AbortController();
    void revision;
    api<{ assets: Asset[] }>(campaignPath(campaignId) + '/assets', { signal: ctl.signal })
      .then((result) => {
        if (!ctl.signal.aborted) assets = result.assets.filter((a) => a.audience === 'private');
      })
      .catch((e) => {
        if (!ctl.signal.aborted) error = message(e);
      });
    return () => ctl.abort();
  });
  function select(i: number) {
    selected = segments[i]?.id ?? '';
    cursor = start(i);
  }
  function add() {
    const s: Segment = { id: newCommandId(), type: kind, durationMs: 5000 };
    if (kind === 'animation') s.effect = 'reveal';
    content.sequence!.segments.push(s);
    select(segments.length - 1);
  }
  function duplicate() {
    if (!segment) return;
    segments.splice(index + 1, 0, { ...segment, id: newCommandId() });
    select(index + 1);
  }
  function move(direction: number) {
    const i = index;
    [segments[i], segments[i + direction]] = [segments[i + direction], segments[i]];
    select(i + direction);
  }
  function remove() {
    segments.splice(index, 1);
    select(Math.max(0, Math.min(index, segments.length - 1)));
  }
  function pick(id: string) {
    const asset = assets.find((a) => a.id === id);
    if (!segment) return;
    segment.assetId = asset?.id;
    if (asset && !content.assets.some((a) => a.id === id)) content.assets.push(asset);
    if (segment.type === 'video' && asset?.durationMs) segment.durationMs = asset.durationMs;
  }
</script>

<div class="sequence-grid">
  <section class="sequence-order">
    <h4>Segmenti</h4>
    <ol>
      {#each segments as s, i (s.id)}<li>
          <button type="button" aria-current={index === i ? 'step' : undefined} onclick={() => select(i)}>
            <span>{String(i + 1).padStart(2, '0')} · {labels[s.type]}</span><strong>{title(s)}</strong><small>
              {timeLabel(s.durationMs)}
            </small>
          </button>
        </li>{/each}
    </ol>
    <label>
      Nuovo segmento<select aria-label="Nuovo segmento" bind:value={kind}>
        {#each Object.entries(labels) as [k, l]}<option value={k}>{l}</option>{/each}
      </select>
    </label>
    <button onclick={add}>+ Segmento</button>
  </section>
  <div class="sequence-canvas">
    <SequenceStage {campaignId} {segments} position={Math.min(cursor, total)} running={false} />
  </div>
  {#if segment}<section class="sequence-properties">
      <h4>Proprietà · {labels[segment.type]}</h4>
      {#if segment.type !== 'text'}<label>
          Asset<select
            aria-label="Asset"
            value={segment.assetId ?? ''}
            onchange={(e) => pick(e.currentTarget.value)}
          >
            <option value="">Scegli dalla libreria</option>
            {#each assets.filter( (a) => a.mediaType.startsWith(segment.type === 'video' ? 'video/' : 'image/') ) as a}<option
                value={a.id}
              >
                {a.name}
              </option>{/each}
          </select>
        </label>{/if}
      {#if segment.type !== 'video'}<label>
          Testo narrativo<textarea rows="3" bind:value={segment.text}></textarea>
        </label>{/if}
      <label>
        Durata (secondi)<input
          type="number"
          min=".1"
          step=".001"
          value={segment.durationMs / 1000}
          onchange={(e) => (segment.durationMs = Math.max(100, Math.round(Number(e.currentTarget.value) * 1000)))}
        />
      </label>
      {#if segment.type === 'video'}<label class="n-check">
          <input type="checkbox" bind:checked={segment.muted} />Video senza audio
        </label>{/if}
      {#if segment.assetId}<label>
          Inquadratura<select aria-label="Inquadratura" bind:value={segment.fit}>
            <option value="contain">Intera</option><option value="cover">Riempi</option>
          </select>
        </label>{/if}
      <label>
        Transizione<select
          aria-label="Transizione"
          value={segment.effect ?? 'none'}
          onchange={(e) => (segment.effect = e.currentTarget.value as Segment['effect'])}
        >
          <option value="none">Taglio</option><option value="fade">Dissolvenza</option>
          {#if segment.type === 'animation' || segment.type === 'text'}<option value="reveal">
              Testo progressivo
            </option>{/if}
          {#if segment.type === 'animation' || segment.type === 'image'}<option value="zoom">
              Zoom lento
            </option>{/if}
        </select>
      </label>
      <div class="n-actions">
        <button disabled={index === 0} onclick={() => move(-1)}>Prima</button><button
          disabled={index === segments.length - 1}
          onclick={() => move(1)}
        >
          Dopo
        </button>
        <button onclick={duplicate}>Duplica segmento</button><button onclick={remove}>Rimuovi</button>
      </div>
    </section>{/if}
</div>
{#if segments.length}<div class="sequence-track">
    <div class="sequence-scale">
      <strong>Timeline</strong><output>{timeLabel(cursor)} / {timeLabel(total)}</output>
      <label>
        Zoom<select bind:value={zoom}>
          <option value={1}>1×</option><option value={2}>2×</option><option value={4}>4×</option>
        </select>
      </label>
    </div>
    <div class="sequence-scroll">
      <div class="sequence-ruler" style:width={zoom * 100 + '%'}>
        <div class="sequence-bars">
          {#each segments as s, i (s.id)}<button
              data-type={s.type}
              style:flex-grow={s.durationMs}
              aria-current={index === i ? 'step' : undefined}
              onclick={() => select(i)}
              title={title(s)}
            >
              {timeLabel(start(i))} · {labels[s.type]}
            </button>{/each}
        </div>
        <input aria-label="Cursore timeline" type="range" min="0" max={total} step="1" bind:value={cursor} />
      </div>
    </div>
  </div>{/if}
{#if content.sequence}<label>
    Alla conclusione<select aria-label="Alla conclusione" bind:value={content.sequence.ending}>
      <option value="end">Termina la presentazione</option><option value="hold">
        Mantieni il contenuto finale
      </option>
    </select>
  </label>{/if}
{#if error}<p role="alert">{error}</p>{/if}
