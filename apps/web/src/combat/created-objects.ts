import { campaignPath } from '../campaigns/api';
import type { SuppressionSource } from '../game/effects-api';
import { api } from '../ui/api';
import type { CreatedObjectCollection } from './model';

export type CampaignCreatedObjects = CreatedObjectCollection & {
  sessionId: string | null;
  membershipEpoch: string;
  suppressionSources: SuppressionSource[];
};
export type CreatedObjectCommand = {
  protocolVersion: 1;
  commandId: string;
  expectedSessionId: string;
  expectedMembershipEpoch: string;
  expectedObjectRevision?: number;
  operation: object;
};
export type CampaignCreatedObjectControls = {
  view?: CampaignCreatedObjects;
  error: string;
  busy: boolean;
  uncertain: boolean;
  submit: (operation: object, revision?: number) => Promise<boolean>;
  retry: () => Promise<boolean>;
};

const path = (campaignId: string) => campaignPath(campaignId) + '/created-objects';
export const readCreatedObjects = (campaignId: string, signal: AbortSignal) =>
  api<CampaignCreatedObjects>(path(campaignId), {signal});
export const updateCreatedObject = (campaignId: string, body: CreatedObjectCommand) =>
  api(path(campaignId), {method:'POST', body});
