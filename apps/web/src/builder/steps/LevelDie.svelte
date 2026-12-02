<script lang="ts">
  import {d20Faces, faceLight} from './d20';

  let {level}: {level: number} = $props();
  const front = $derived(d20Faces[level - 1]);
</script>

<div class="level-d20" aria-hidden="true" data-level={level}>
  <div class="die-viewport">
    <div class="die-mesh" style:--orientation={front.orientation}>
      {#each d20Faces as face (face.value)}
        <div class="die-face" data-d20-face={face.value} style:--face-transform={face.transform}>
          <div class="die-surface" class:front={face === front} class:underlined={face.value === 6 || face.value === 9}
            style:--light={faceLight(face, front)}>
            <span>{face.value}</span>
          </div>
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .level-d20 {
    --edge: clamp(5rem, 24cqi, 6.4rem);
    --face-height: calc(var(--edge) * .8660254);
    --apothem: calc(var(--edge) * .7557613);
    --die-motion: 310ms cubic-bezier(.16, .78, .24, 1);
    position: relative;
    display: grid;
    place-items: center;
    min-width: 0;
    isolation: isolate;
    background: radial-gradient(ellipse at 50% 49%, #aa796027 0%, #b3826510 43%, transparent 73%);
  }
  .level-d20::before {
    position: absolute;
    inset-inline: 8%;
    inset-block-end: 4%;
    block-size: 15%;
    background: radial-gradient(ellipse at center, #080509b8, transparent 70%);
    content: '';
  }
  .die-viewport {
    position: relative;
    inline-size: 100%;
    block-size: calc(var(--edge) * 2.12);
    perspective: 44rem;
  }
  .die-mesh {
    position: absolute;
    inset: 49% auto auto 50%;
    transform-style: preserve-3d;
    transform: var(--orientation);
    transition: transform var(--die-motion);
  }
  .die-face {
    position: absolute;
    inset: calc(var(--face-height) * -2 / 3) auto auto calc(var(--edge) / -2);
    inline-size: var(--edge);
    block-size: var(--face-height);
    transform-origin: 50% 66.6667%;
    transform: var(--face-transform) translateZ(var(--apothem));
    backface-visibility: hidden;
  }
  /* Keep the flat clip inside its transformed plane, so it only clips the surface paint. */
  .die-surface {
    position: absolute;
    inset: 0;
    clip-path: polygon(50% 0, 100% 100%, 0 100%);
    background-color: color-mix(in srgb, #d5ab87 var(--light), #634a62);
    color: #ead0c3;
    transition: background-color var(--die-motion), color var(--die-motion);
  }
  .die-surface::before {
    position: absolute;
    inset: 0;
    clip-path: polygon(50% 2.5%, 98.15% 98.75%, 1.85% 98.75%);
    background: linear-gradient(145deg, #f8d7b637, transparent 58%, #140c1980 100%);
    background-color: color-mix(in srgb, #9b6c81 var(--light), #32233b);
    content: '';
    transition: background-color var(--die-motion);
  }
  .die-surface span {
    position: absolute;
    inset: 66.6667% auto auto 50%;
    transform: translate(-50%, -50%);
    font: calc(var(--edge) * .47)/1 var(--heading);
    font-variant-numeric: lining-nums tabular-nums;
    text-shadow: 0 1px 2px #160c17;
  }
  .die-surface.front {
    background-color: #ecc689;
    color: #fff1d2;
  }
  .die-surface.front::before { background-color: #725065; }
  .die-surface.underlined span {
    text-decoration: underline;
    text-decoration-thickness: .045em;
    text-underline-offset: .065em;
  }
  @media (prefers-reduced-motion: reduce) {
    .level-d20 { --die-motion: 0s; }
  }
  @media (forced-colors: active) {
    .level-d20 { forced-color-adjust: none; background: none; }
    .level-d20::before { display: none; }
    .die-surface { background-color: GrayText; color: CanvasText; }
    .die-surface::before { background: Canvas; }
    .die-surface span { text-shadow: none; }
    .die-surface.front { background-color: Highlight; color: HighlightText; }
    .die-surface.front::before { background-color: Highlight; }
  }
</style>
