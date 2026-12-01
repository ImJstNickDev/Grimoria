<script lang="ts">
  import Backstory from './Backstory.svelte';
  import { backstoryLabel, formatProfileDetail, profileDetails, profileLocale, profileNotes, type CharacterProfile } from './profile';

  let {profile}: {profile: CharacterProfile} = $props();
  const heading = $props.id();
  const locale = profileLocale();
  const details = $derived(profileDetails
    .map(({key, label}) => ({key, label, value: formatProfileDetail(profile[key], locale)}))
    .filter(({value}) => value.trim()));
  const notes = $derived(profileNotes.filter(({key}) => profile[key]?.trim()));
  const story = $derived(profile.backstory?.trim() ? profile.backstory : '');
</script>

{#if details.length || notes.length || story}
  <section class="builder-card profile" aria-labelledby={heading}>
    <h4 id={heading}>Profilo del personaggio</h4>
    {#if details.length}
      <dl>
        {#each details as {key, label, value} (key)}
          <div>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        {/each}
      </dl>
    {/if}
    {#each notes as {key, label} (key)}
      <div>
        <h5>{label}</h5>
        <p class="builder-description">{profile[key]}</p>
      </div>
    {/each}
    {#if story}
      <div>
        <h5>{backstoryLabel}</h5>
        <Backstory value={story} />
      </div>
    {/if}
  </section>
{/if}

<style>
  .profile {
    display: grid;
    gap: .9rem;
  }

  .profile :is(h4, p, dl, dd) {
    margin: 0;
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
    gap: .7rem;
  }

  dd {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  dt {
    color: var(--muted);
    font-size: .85rem;
  }
</style>
