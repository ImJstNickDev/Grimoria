<script lang="ts">
  import { tick, onMount } from 'svelte';
  import { getNarrativeDrafts } from './drafts';
  import type { Asset } from '../assets/assets';
  import { campaignPath } from '../campaigns/api';
  import { readEntry } from '../catalog/api';
  import { api } from '../ui/api';
  import { editBackstory, type BackstoryCommand } from '../builder/profile-markdown';
  import Icon from '../ui/Icon.svelte';
  import SequenceEditor from './SequenceEditor.svelte';
  import Audience from './Audience.svelte';
  import ContentAttachments from './ContentAttachments.svelte';
  import DocumentReader from './DocumentReader.svelte';
  import NoticeFields from './NoticeFields.svelte';
  import ProgramReceipts from './ProgramReceipts.svelte';
  import { commandWriter, message, read } from './api';
  import {
    blankContent,
    contentKinds,
    contentPayload,
    defaultNotice,
    type Publication,
    type Reference,
    type DocumentView,
    type Revision,
    type Program,
    type Target,
  } from './model';
  let {
    campaignId,
    program,
    onUpdate,
    onExperience,
    revision,
    active = true,
    targets = $bindable([]),
  }: {
    campaignId: string;
    program: Program;
    onUpdate: () => void;
    onExperience: () => void;
    revision: number;
    active?: boolean;
    targets?: Target[];
  } = $props();
  const drafts = getNarrativeDrafts();
  const resumed = drafts.composer;
  let content = $state(resumed ? { ...resumed.content, assets: [], references: [] } : blankContent()),
    notice = $state(resumed?.notice ?? defaultNotice());
  let restoring = $state(!!(resumed?.content.assets.length || resumed?.content.references.length));
  let all = $state(false),
    preview = $state(false),
    busy = $state(false),
    error = $state(''),
    status = $state('');
  let documentId = $state<string | undefined>(resumed?.documentId),
    version = $state<string | undefined>(resumed?.version),
    saved = $state(resumed?.saved ?? ''),
    area = $state<HTMLTextAreaElement>();
  let publishedVersion = $state<string | undefined>(resumed?.publishedVersion);
  onMount(() => {
    const ctl = new AbortController();
    async function restore() {
      if (!resumed || !restoring) return;
      try {
        const wanted = new Set(resumed.content.assets.map((a) => a.id));
        const assets = wanted.size
          ? (
              await api<{ assets: Asset[] }>(campaignPath(campaignId) + '/assets', { signal: ctl.signal })
            ).assets.filter((a) => wanted.has(a.id))
          : [];
        const refs = await Promise.all(
          resumed.content.references.map(async (ref): Promise<Reference | undefined> => {
            try {
              const title =
                ref.type === 'compendium'
                  ? (await readEntry(campaignId, ref, undefined, ctl.signal)).name
                  : (await read<Publication>(campaignId, '/publications/' + ref.publicationId, ctl.signal)).content
                      .title;
              return { ...ref, title };
            } catch {
              return undefined;
            }
          }),
        );
        if (!ctl.signal.aborted) {
          content.assets = assets;
          content.references = refs.filter((r): r is Reference => r !== undefined);
        }
      } catch (e) {
        if (!ctl.signal.aborted) error = message(e);
      } finally {
        if (!ctl.signal.aborted) restoring = false;
      }
    }
    void restore();
    return () => ctl.abort();
  });
  $effect(() => {
    if (restoring) return;
    drafts.composer = {
      content: $state.snapshot(content),
      notice: $state.snapshot(notice),
      targets: $state.snapshot(targets),
      documentId,
      version,
      publishedVersion,
      saved,
    };
  });
  $effect(() => {
    if (!active) preview = false;
  });
  const write = commandWriter();
  const valid = $derived(
    !!content.title.trim() &&
      (content.kind === 'sequence'
        ? !!content.sequence?.segments.length
        : content.kind === 'image'
          ? content.assets.some((a) => a.mediaType.startsWith('image/'))
          : content.kind === 'gallery'
            ? content.assets.some((a) => a.mediaType.startsWith('image/'))
            : content.kind === 'document'
              ? !!content.assets.length
              : !!(content.markdown.trim() || content.assets.length || content.references.length)),
  );
  const fingerprint = $derived(JSON.stringify(contentPayload(content)));
  const dirty = $derived(
    !!(content.title || content.markdown || content.assets.length || content.references.length) &&
      fingerprint !== saved,
  );
  const formatting: [BackstoryCommand, string, string][] = [
    ['strong', 'Grassetto', 'G'],
    ['emphasis', 'Corsivo', 'C'],
    ['heading', 'Titolo', 'Titolo'],
    ['list', 'Elenco', 'Elenco'],
  ];
  export function openDraft(doc: DocumentView, duplicate = false, prior?: Revision) {
    if ((prior?.content ?? doc.content).kind === 'experience' || busy || (dirty && !window.confirm('Scartare le modifiche a questa bozza?'))) return false;
    publishedVersion = duplicate ? undefined : prior?.id;
    content = structuredClone($state.snapshot(prior?.content ?? doc.content));
    documentId = duplicate ? undefined : doc.id;
    version = duplicate ? undefined : doc.revision;
    if (duplicate) content.title += ' (copia)';
    saved = duplicate ? '' : JSON.stringify(contentPayload(content));
    status = '';
    error = '';
    preview = false;
    return true;
  }
  function newDraft() {
    if (dirty && !window.confirm('Scartare le modifiche a questa bozza?')) return;
    content = blankContent();
    documentId = undefined;
    version = undefined;
    publishedVersion = undefined;
    saved = '';
    status = '';
    error = '';
    preview = false;
  }
  async function format(cmd: BackstoryCommand) {
    if (!area) return;
    const edit = editBackstory(content.markdown, area.selectionStart, area.selectionEnd, cmd);
    content.markdown = edit.value;
    await tick();
    area.focus();
    area.setSelectionRange(edit.start, edit.end);
  }
  async function save(submitted: ReturnType<typeof contentPayload>, submittedFingerprint: string, epoch: string) {
    if (documentId && version && !publishedVersion && saved === submittedFingerprint)
      return { id: documentId, revision: version };
    const payload = { documentId, expectedRevision: version, content: submitted };
    const value = await write<{ id: string; revision: string }>(campaignId, '/library', 'POST', epoch, payload);
    documentId = value.id;
    version = value.revision;
    publishedVersion = undefined;
    saved = submittedFingerprint;
    return value;
  }
  async function submit(publish: boolean) {
    if (busy || restoring || !content.title.trim() || (publish && (!valid || !targets.length))) return;
    busy = true;
    status = '';
    error = '';
    try {
      const { programRevision: expectedProgramRevision, membershipEpoch: epoch } = program;
      const submitted = contentPayload($state.snapshot(content));
      const submittedFingerprint = JSON.stringify(submitted);
      const recipients = $state.snapshot(targets);
      const policy =
        notice.mode === 'cinematic' && content.kind === 'sequence'
          ? { ...notice, dismissible: false, deferrable: false }
          : { ...notice, mode: notice.mode === 'cinematic' ? 'normal' : notice.mode };
      const historical = publish && publishedVersion && documentId && saved === submittedFingerprint;
      const doc = historical
        ? { id: documentId!, revision: publishedVersion! }
        : await save(submitted, submittedFingerprint, epoch);
      if (publish)
        await write(campaignId, '/program', 'POST', epoch, {
          expectedProgramRevision,
          documentId: doc.id,
          revision: doc.revision,
          source: historical ? 'published' : 'draft',
          all: false,
          recipients,
          notice: policy,
        });
      status = publish ? 'Pubblicazione inviata ai destinatari selezionati.' : 'Bozza salvata.';
      onUpdate();
    } catch (e) {
      error = message(e);
      onUpdate();
    } finally {
      busy = false;
    }
  }
</script>

{#snippet saveButton()}
  <button type="button" disabled={busy || restoring || !content.title.trim()} onclick={() => submit(false)}>
    {publishedVersion ? 'Salva come bozza corrente' : 'Salva bozza'}
  </button>
{/snippet}

<div
  class="n-studio"
  class:n-sequence-studio={content.kind === 'sequence'}
  data-pwa-update-blocked={dirty || busy ? '' : undefined}
>
  {#if content.kind !== 'sequence'}<aside class="n-studio-audience">
      <Audience people={program.recipients ?? []} bind:targets bind:all />
    </aside>{/if}
  <section class="n-composer" aria-label="Compositore della diretta" aria-busy={busy}>
    <header class="n-heading">
      <h3>{publishedVersion ? 'Revisione pubblicata' : documentId ? 'Modifica bozza' : 'Nuovo contenuto'}</h3>
      <div class="n-actions">
        <button type="button" class="n-link" onclick={onExperience}><Icon name="plus" size={17} />Esperienza</button>
        {#if content.kind === 'sequence'}{@render saveButton()}{/if}
        {#if documentId || dirty}<button class="n-link" type="button" disabled={busy} onclick={newDraft}>
            <Icon name="plus" />Nuova bozza
          </button>{/if}
        <button class="n-link" type="button" onclick={() => (preview = !preview)}>
          <Icon name={preview ? 'arrow-left' : 'eye'} />{preview ? 'Modifica' : 'Anteprima'}
        </button>
      </div>
    </header>
    {#if preview}<DocumentReader {campaignId} {content} {revision} />
    {:else}<fieldset class="n-stack" disabled={busy || restoring}>
        <div class="n-fields">
          <label>
            Titolo<input
              type="text"
              maxlength="160"
              bind:value={content.title}
              placeholder="Titolo del contenuto"
            />
          </label>
          <label>
            Tipo<select
              aria-label="Tipo"
              value={content.kind}
              onchange={(e) => {
                content.kind = e.currentTarget.value as typeof content.kind;
                if (content.kind === 'sequence') content.sequence ??= { segments: [], ending: 'end' };
                else if (notice.mode === 'cinematic') notice.mode = 'normal';
              }}
            >
              {#each Object.entries(contentKinds).filter(([id]) => id !== 'experience') as [key, label]}<option value={key}>{label}</option>{/each}
            </select>
          </label>
        </div>
        {#if content.kind === 'sequence'}<SequenceEditor {campaignId} bind:content {revision} />{:else}
          <label for="n-body">Testo</label>
          <div class="n-editor">
            <div class="n-format" role="group" aria-label="Formattazione">
              {#each formatting as [cmd, label, glyph]}<button
                  type="button"
                  aria-label={label}
                  title={label}
                  onclick={() => format(cmd)}
                >
                  {glyph}
                </button>{/each}
            </div>
            <textarea
              id="n-body"
              bind:this={area}
              bind:value={content.markdown}
              rows="8"
              placeholder="Scrivi il contenuto da condividere…"></textarea>
          </div>
          <ContentAttachments isDm {campaignId} bind:content {revision} />{/if}
        {#if content.kind === 'sequence'}<Audience people={program.recipients ?? []} bind:targets bind:all />{/if}
        <NoticeFields cinematic={content.kind === 'sequence'} bind:value={notice} />
      </fieldset>{/if}
    <div class="n-actions n-submit">
      {#if content.kind !== 'sequence'}{@render saveButton()}{/if}<button
        type="button"
        class="n-primary"
        disabled={busy || restoring || !valid || !targets.length}
        onclick={() => submit(true)}
      >
        Pubblica{targets.length ? ' · ' + targets.length : ''}
      </button>
    </div>
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}{#if status}<p role="status">
        {status}
      </p>{/if}
  </section>
  {#if active}<aside class="n-monitor">
      <h3>In diretta</h3>
      {#each (program.programs ?? []).filter( (p) => p.recipients?.some((r) => r.current) ) as publication (publication.id)}
        <ProgramReceipts
          {campaignId}
          epoch={program.membershipEpoch}
          programRevision={program.programRevision}
          {publication}
          {onUpdate}
        />
      {:else}<p class="n-empty">Nessun contenuto in diretta.</p>{/each}
    </aside>{/if}
</div>
