<script lang="ts">
  import SequenceStage from './SequenceStage.svelte';
  import { duration, timeLabel, type Sequence } from './timeline';
  let { campaignId, sequence }: { campaignId: string; sequence: Sequence } = $props();
  let position = $state(0),
    running = $state(false);
  let anchor = 0,
    base = 0;
  const total = $derived(duration(sequence.segments));
  function seek(ms: number) {
    position = Math.max(0, Math.min(total, ms));
    base = position;
    anchor = performance.now();
  }
  function toggle() {
    seek(position >= total ? 0 : position);
    running = !running;
  }
  $effect(() => {
    if (!running) return;
    const end = total;
    const timer = setInterval(() => {
      position = Math.min(end, base + performance.now() - anchor);
      if (position >= end) running = false;
    }, 40);
    return () => clearInterval(timer);
  });
</script>

<SequenceStage {campaignId} segments={sequence.segments} {position} {running} />
<div class="sequence-transport">
  <button onclick={toggle}>{running ? 'Pausa' : 'Riproduci'}</button>
  <input
    aria-label="Posizione anteprima"
    type="range"
    min="0"
    max={total}
    step="1"
    value={position}
    oninput={(e) => seek(+e.currentTarget.value)}
  />
  <output>{timeLabel(position)} / {timeLabel(total)}</output>
</div>
