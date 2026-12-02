import { api } from '../ui/api';

export type Scope = 'instance' | 'campaign' | 'personal';
export type Density = 'comfortable' | 'compact';

export interface SettingsView {
  density: Density | null;
  effectiveDensity: Density;
}

export interface ModuleView {
  id: string;
  label: string;
  page: string | null;
  enabled: boolean;
  available: boolean;
  dependencies: string[];
  override: boolean | null;
}

type ModuleList = { modules: ModuleView[] };

export function settingsPath(scope: Scope, campaignId: string | undefined) {
  switch (scope) {
    case 'instance': return '/admin/settings';
    case 'campaign': return `/campaigns/${encodeURIComponent(campaignId ?? '')}/settings`;
    case 'personal': return campaignId
      ? `/settings/me?campaign=${encodeURIComponent(campaignId)}`
      : '/settings/me';
  }
}

export function personalSettings(campaignId?: string, signal?: AbortSignal, studio = false) {
  const path = settingsPath('personal', campaignId);
  return api<SettingsView>(campaignId && studio ? `${path}&studio=true` : path, { signal });
}

export function modulesPath(campaignId?: string) {
  return campaignId ? `/campaigns/${encodeURIComponent(campaignId)}/modules` : '/admin/modules';
}

export function campaignModules(campaignId: string, signal?: AbortSignal) {
  return getModules(modulesPath(campaignId), signal);
}

export function getModules(path: string, signal?: AbortSignal) {
  return api<ModuleList>(path, { signal });
}

export function setModule(path: string, moduleId: string, enabled: boolean | null, signal: AbortSignal) {
  return api<ModuleList>(`${path}/${encodeURIComponent(moduleId)}`, {
    method: 'PUT',
    body: { enabled },
    signal,
  });
}
