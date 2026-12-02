import type { CharacterProfile } from '../builder/profile';

export const profileDraftContext = Symbol('profile-draft');

type Scope = {campaignId: string; accountId: string; characterId: string};
type TypedDraft = {
  membershipEpoch: string;
  changes: CharacterProfile;
};

export type ProfileDraftStore = ReturnType<typeof createProfileDraftStore>;

// Only the active owner's typed changes survive a session projection refresh.
export function createProfileDraftStore(currentScope: () => Scope | undefined) {
  let stored: {scope: Scope; draft: TypedDraft} | undefined;

  function matches(scope: Scope | undefined) {
    return stored && scope && scope.campaignId === stored.scope.campaignId
      && scope.accountId === stored.scope.accountId && scope.characterId === stored.scope.characterId;
  }

  function has(characterId: string) {
    const scope = currentScope();
    return scope?.characterId === characterId && Boolean(matches(scope));
  }

  return {
    has,
    read(characterId: string, membershipEpoch: string) {
      if (!has(characterId) || !stored) return undefined;
      if (stored.draft.membershipEpoch === membershipEpoch) return stored.draft;
      stored = undefined;
      return undefined;
    },
    write(characterId: string, draft: TypedDraft) {
      const scope = currentScope();
      if (scope?.characterId !== characterId) return;
      stored = Object.keys(draft.changes).length ? {scope, draft} : undefined;
    },
    restrict() {
      if (!matches(currentScope())) stored = undefined;
    },
    clear() {
      stored = undefined;
    },
  };
}
