import type { Campaign, Person } from './api';

export type CampaignPage = 'live' | 'characters' | 'people' | 'invites' | 'assets' | 'compendium' | 'settings' | 'audit';

type Page = { id: CampaignPage; label: string };

export function campaignPages(campaign: Pick<Campaign, 'role' | 'capabilities'>, modules: {page: string | null; available: boolean}[]) {
  const pages: Page[] = [
    {id: 'live', label: 'Sessione'},
    {id: 'characters', label: 'Personaggi'},
    {id: 'people', label: 'Partecipanti'},
  ];
  const {invitePlayers, inviteDungeonMasters} = campaign.capabilities;
  if (invitePlayers || inviteDungeonMasters) pages.push({id: 'invites', label: 'Inviti'});
  if (modules.some(module => module.available && module.page === 'assets')) pages.push({id: 'assets', label: 'Allegati'});
  if (modules.some(module => module.available && module.page === 'compendium')) pages.push({id: 'compendium', label: 'Compendium'});
  if (campaign.role === 'dm') pages.push({id: 'settings', label: 'Impostazioni'}, {id: 'audit', label: 'Registro'});
  return pages;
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
