<script lang="ts">
  import SecondarySections from '../../src/game/runtime/SecondarySections.svelte';
  import { getAttackFavoriteGroups } from './favorites';
  import type { CompetenceGroup } from '../../src/game/runtime/model';

  let { favoriteIds, multiclass = false, oninspect }: {
    favoriteIds: readonly string[];
    multiclass?: boolean;
    oninspect: (name: string, trigger: HTMLButtonElement) => void;
  } = $props();

  const favorites = $derived(getAttackFavoriteGroups(favoriteIds, multiclass).flatMap(group => group.favorites.map(favorite => ({
    ...favorite, kind: group.kind === 'spell' ? 'cantrip' as const : group.kind,
    attackBonus: favorite.check.kind === 'attack' ? favorite.checkLabel : undefined,
    saveDc: favorite.check.kind === 'save' ? favorite.check.dc : undefined,
    saveAbility: favorite.check.kind === 'save' ? favorite.check.ability : undefined,
    damage: [{ formula: favorite.damage, label: favorite.damageType, icon: favorite.damageIcon }],
  }))));
  const groups = $derived<CompetenceGroup[]>([
    {
      label: 'Armature', icon: 'armor',
      entries: [
        { name: 'Armature leggere', source: 'Druido' },
        ...(multiclass ? [{ name: 'Armature medie', source: 'Multiclasse · Guerriero 1' }] : []),
        { name: 'Scudi', source: 'Druido' },
      ],
    },
    {
      label: 'Armi', icon: 'mastery',
      entries: [
        { name: 'Armi semplici', source: 'Druido' },
        ...(multiclass ? [{ name: 'Armi da guerra', source: 'Multiclasse · Guerriero 1' }] : []),
      ],
    },
    {
      label: 'Strumenti', icon: 'equipment',
      entries: [
        { name: 'Borsa da erborista', source: 'Druido' },
        { name: 'Strumenti da cartografo', source: 'Background Guida' },
      ],
    },
    {
      label: 'Lingue', icon: 'book-open',
      entries: [
        { name: 'Comune', source: 'Lingua iniziale' },
        { name: 'Elfico', source: 'Lingua scelta' },
        { name: 'Halfling', source: 'Lingua scelta' },
        { name: 'Druidico', source: 'Druido' },
      ],
    },
  ]);
</script>

<SecondarySections {favorites} {groups} oninspect={(favorite, trigger) => oninspect(favorite.name, trigger)} />
