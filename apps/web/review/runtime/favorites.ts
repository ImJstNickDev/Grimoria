import type { IconName } from '../../src/ui/Icon.svelte';
import { abilities, modifier, proficiencyBonus, signed } from './fixture.ts';

type FavoriteCandidate =
  | { kind: 'weapon' | 'item' }
  | { kind: 'spell'; level: number; offensive: boolean }
  | { kind: 'trait'; offensive: boolean };

type AttackFavoriteKind = Exclude<FavoriteCandidate['kind'], 'item'>;

type AttackCheck =
  | { kind: 'attack'; bonus: number }
  | { kind: 'save'; dc: number; ability: string };

export type AttackFavorite = Readonly<{
  id: string;
  name: string;
  kind: AttackFavoriteKind;
  source: 'Inventario' | 'Magia' | 'Risorse';
  check: AttackCheck;
  checkLabel: string;
  damage: string;
  damageType: string;
  damageIcon: IconName;
}>;

type FavoriteEntry = FavoriteCandidate & Omit<AttackFavorite, 'checkLabel'> & { multiclassOnly?: boolean };

const strength = modifier(abilities.find((ability) => ability.code === 'FOR')!.score);
const wisdom = modifier(abilities.find((ability) => ability.code === 'SAG')!.score);
const charisma = modifier(abilities.find((ability) => ability.code === 'CAR')!.score);

const entries = [
  {
    id: 'bastone-ferrato', name: 'Bastone ferrato', kind: 'weapon', source: 'Inventario',
    check: { kind: 'attack', bonus: proficiencyBonus + strength },
    damage: '1d6', damageType: 'contundente', damageIcon: 'damage-bludgeoning',
  },
  {
    id: 'frusta-di-spine', name: 'Frusta di Spine', kind: 'spell', level: 0, offensive: true, source: 'Magia',
    check: { kind: 'attack', bonus: proficiencyBonus + wisdom },
    damage: '2d6', damageType: 'perforante', damageIcon: 'damage-piercing',
  },
  {
    id: 'bagliore-stellare', name: 'Bagliore Stellare', kind: 'spell', level: 0, offensive: true, source: 'Magia',
    check: { kind: 'attack', bonus: proficiencyBonus + wisdom },
    damage: '2d8', damageType: 'radiante', damageIcon: 'damage-radiant',
  },
  {
    id: 'deflagrazione-occulta', name: 'Deflagrazione Occulta', kind: 'spell', level: 0, offensive: true, source: 'Magia', multiclassOnly: true,
    check: { kind: 'attack', bonus: proficiencyBonus + charisma },
    damage: '2 × 1d10', damageType: 'forza', damageIcon: 'damage-force',
  },
  {
    id: 'spine-della-bruma', name: 'Spine della Bruma', kind: 'trait', offensive: true, source: 'Risorse',
    check: { kind: 'save', dc: 8 + proficiencyBonus + wisdom, ability: 'Costituzione' },
    damage: '2d6', damageType: 'veleno', damageIcon: 'damage-poison',
  },
] satisfies FavoriteEntry[];

export function isAttackFavoriteEligible(candidate: FavoriteCandidate): boolean {
  switch (candidate.kind) {
    case 'weapon': return true;
    case 'spell': return candidate.level === 0 && candidate.offensive;
    case 'trait': return candidate.offensive;
    default: return false;
  }
}

function checkLabel(check: AttackCheck): string {
  if (check.kind === 'save') return `CD ${check.dc} · ${check.ability}`;
  return signed(check.bonus);
}

export const attackFavorites: readonly (AttackFavorite & { multiclassOnly?: boolean })[] = entries
  .filter(isAttackFavoriteEligible)
  .map(({ id, name, kind, source, check, damage, damageType, damageIcon, multiclassOnly }) => ({
    id, name, kind, source, check, checkLabel: checkLabel(check), damage, damageType, damageIcon, multiclassOnly,
  }));

export const defaultFavoriteIds = ['bastone-ferrato', 'frusta-di-spine', 'spine-della-bruma'] as const;

export function findAttackFavorite(nameOrId: string, multiclass = false): AttackFavorite | undefined {
  return attackFavorites.find((favorite) =>
    (!favorite.multiclassOnly || multiclass) && (favorite.id === nameOrId || favorite.name === nameOrId),
  );
}

export function getAttackFavorites(ids: readonly string[], multiclass = false): AttackFavorite[] {
  const favorites = new Map(attackFavorites
    .filter((favorite) => !favorite.multiclassOnly || multiclass)
    .map((favorite) => [favorite.id, favorite]));

  return [...new Set(ids)].flatMap((id) => {
    const favorite = favorites.get(id);
    return favorite ? [favorite] : [];
  });
}

const attackFavoriteGroups = [
  { kind: 'weapon', label: 'Armi fisiche' },
  { kind: 'spell', label: 'Trucchetti' },
  { kind: 'trait', label: 'Tratti' },
] as const satisfies readonly { kind: AttackFavoriteKind; label: string }[];

const favoriteNameOrder = new Intl.Collator('it');

export function getAttackFavoriteGroups(ids: readonly string[], multiclass = false) {
  const selected = getAttackFavorites(ids, multiclass);

  return attackFavoriteGroups.map((group) => ({
    ...group,
    favorites: selected.filter((favorite) => favorite.kind === group.kind)
      .sort((left, right) => favoriteNameOrder.compare(left.name, right.name)),
  })).filter((group) => group.favorites.length > 0);
}

export function favoriteAttackParts(favorite: AttackFavorite): { label: string; value: string }[] {
  return [
    { label: favorite.check.kind === 'attack' ? 'A colpire' : 'Tiro salvezza', value: favorite.checkLabel },
    { label: 'Danno', value: `${favorite.damage} ${favorite.damageType}` },
  ];
}

const briars = findAttackFavorite('spine-della-bruma')!;

export const offensiveTrait = {
  name: briars.name,
  source: 'Le Terre di Bruma · tratto homebrew',
  icon: briars.damageIcon,
  summary: 'Spine velenose emergono sotto una creatura entro 9 m.',
  description: 'Iria risveglia rovi velenosi sotto una creatura che vede entro 9 metri. La creatura effettua un tiro salvezza di Costituzione e subisce il danno indicato se fallisce.',
  parts: [{ label: 'Attivazione', value: 'Azione' }, { label: 'Gittata', value: '9 m' }, ...favoriteAttackParts(briars)],
};
