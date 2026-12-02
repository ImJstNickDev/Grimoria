<script lang="ts">
  import { onMount } from 'svelte';
  import { pwaAsset } from '../pwa-update';
  import stylesheetUrl from './setup-token-frame.css?url&no-inline';

  interface Props {
    value: string;
    onEnter: () => void;
  }

  let { value = $bindable(''), onEnter }: Props = $props();
  let frame: HTMLIFrameElement;
  let template: HTMLTemplateElement;
  let host: HTMLDivElement;
  let field = $state<HTMLInputElement>();

  export function reportValidity() {
    return field?.reportValidity() === true;
  }

  $effect(() => {
    if (field && field.value !== value) field.value = value;
  });

  onMount(() => {
    const doc = frame.contentDocument;
    const target = doc?.body ?? host;
    frame.hidden = target === host;
    target.append(target.ownerDocument.importNode(template.content, true));

    const input = target.querySelector<HTMLInputElement>('#setup-token')!;
    field = input;
    const listeners = new AbortController();
    input.addEventListener('input', () => value = input.value, { signal: listeners.signal });
    input.addEventListener('keydown', (event) => {
      if (event.defaultPrevented || event.isComposing || event.key !== 'Enter') return;
      event.preventDefault();
      if (input.reportValidity()) onEnter();
    }, { signal: listeners.signal });

    let resize: ResizeObserver | undefined;
    if (doc && target !== host) {
      // Keep native masking in a script-free document separate from the sign-in form.
      doc.title = frame.title;
      doc.documentElement.lang = 'it';
      const syncTheme = () => {
        doc.documentElement.dataset.theme = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
      };
      syncTheme();
      window.addEventListener('grimoria:theme-change', syncTheme, { signal: listeners.signal });
      for (const path of ['/design-tokens.css', stylesheetUrl]) {
        const stylesheet = doc.createElement('link');
        stylesheet.rel = 'stylesheet';
        stylesheet.href = pwaAsset(path);
        doc.head.append(stylesheet);
      }
      const label = input.parentElement!;
      resize = new ResizeObserver(() => {
        frame.style.height = `${Math.ceil(label.getBoundingClientRect().height)}px`;
      });
      resize.observe(label);
    }

    return () => {
      listeners.abort();
      resize?.disconnect();
    };
  });
</script>

<div bind:this={host}>
  <iframe class="setup-token-frame" title="Inizializzazione dell’istanza"
    sandbox="allow-same-origin" bind:this={frame}></iframe>
  <template bind:this={template}>
    <label class="shell-field" for="setup-token">
      Token di inizializzazione
      <input id="setup-token" type="password" autocomplete="one-time-code" data-op-ignore
        spellcheck="false" required aria-describedby="setup-token-note" />
    </label>
    <span id="setup-token-note" hidden>Apri «Come ottenere il token» per leggere il comando.</span>
  </template>
</div>
