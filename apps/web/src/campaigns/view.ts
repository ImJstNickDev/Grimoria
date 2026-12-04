import type { Campaign, Person } from './api';
import type { NavigationDestination } from '../ui/HorizontalNavigation.svelte';

export type CampaignPage = 'live' | 'rtdungeon' | 'program' | 'characters' | 'people' | 'invites' | 'assets' | 'compendium' | 'combat' | 'settings' | 'audit';

type Page = { id: CampaignPage; label: string };
type CampaignContext = Pick<Campaign, 'role' | 'capabilities'>;
type Module = {page: string | null; available: boolean};

export function campaignPages(campaign: CampaignContext, modules: readonly Module[]) {
  const pages: Page[] = [
    {id: 'live', label: 'Sessione'},
    {id: 'characters', label: campaign.role === 'player' ? 'Scheda' : 'Personaggi'},
    {id: 'people', label: 'Partecipanti'},
  ];
  if (modules.some(module => module.available && module.page === 'rtdungeon')) {
    pages.splice(1, 0, {id: 'rtdungeon', label: 'RTDungeon'});
    if (campaign.role === 'player') pages.push({id: 'program', label: 'Live'});
  }
  const {invitePlayers, inviteDungeonMasters} = campaign.capabilities;
  if (invitePlayers || inviteDungeonMasters) pages.push({id: 'invites', label: 'Inviti'});
  if (modules.some(module => module.available && module.page === 'assets')) pages.push({id: 'assets', label: 'Allegati'});
  if (modules.some(module => module.available && module.page === 'compendium')) pages.push({id: 'compendium', label: 'Compendium'});
  if (campaign.role === 'dm') {
    pages.splice(1, 0, {id: 'combat', label: 'Combattimento'});
    pages.push({id: 'settings', label: 'Impostazioni'}, {id: 'audit', label: 'Registro'});
  }
  return pages;
}

export function campaignNavigation(campaign: CampaignContext, modules: readonly Module[], compactCombat = false): {
  pages: Page[];
  primary: NavigationDestination<CampaignPage>[];
  secondary: Page[];
} {
  const pages = campaignPages(campaign, modules);
  if (campaign.role === 'player') {
    const narrative = pages.some(p => p.id === 'rtdungeon');
    return {
      pages,
      primary: [
        {id: 'characters', label: 'Scheda', icon: 'book-open'},
        {id: null, label: 'Mappa', icon: 'map', unavailable: 'Non disponibile'},
        narrative ? {id: 'rtdungeon', label: 'RTDungeon', icon: 'radio'} : {id: null, label: 'RTDungeon', icon: 'radio', unavailable: 'Non disponibile'},
        narrative ? {id: 'program', label: 'Live', icon: 'clapperboard'} : {id: null, label: 'Live', icon: 'clapperboard', unavailable: 'Non disponibile'},
      ],
      secondary: pages.filter(({id}) => id !== 'characters' && id !== 'rtdungeon' && id !== 'program'),
    };
  }
  const secondary = pages.filter(({id}) => compactCombat ? id !== 'live' && id !== 'combat'
    : id === 'invites' || id === 'settings' || id === 'audit');
  return {pages, primary: pages.filter(page => !secondary.includes(page)), secondary};
}

export function revealTargets(people: readonly Person[], sourceAccountId: string) {
  return people.flatMap(({accountId, displayName, revealTargetId}) =>
    accountId !== sourceAccountId && revealTargetId ? [{id: revealTargetId, label: displayName}] : []);
}

// Treat responses without a matching request as stale, even if a transport ignores abort.
export function latestRequest() {
  let pending: AbortController | undefined;
  function cancel() {
    const previous = pending;
    pending = undefined;
    previous?.abort();
  }
  return {
    begin() {
      cancel();
      const controller = new AbortController();
      pending = controller;
      return {signal: controller.signal, current: () => pending === controller};
    },
    cancel,
  };
}
