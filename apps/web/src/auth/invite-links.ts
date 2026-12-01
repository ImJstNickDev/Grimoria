export type InviteKind = 'register' | 'campaign';

export interface Invite {
  kind: InviteKind;
  token: string;
}

export function inviteFragment(kind: InviteKind, token: string): string {
  return `/#${new URLSearchParams({ [kind]: token })}`;
}

export function readInvite(fragment: string): Invite | undefined {
  const values = [...new URLSearchParams(fragment.replace(/^#/, ''))];
  if (values.length !== 1) return undefined;
  const [kind, token] = values[0];
  if ((kind === 'register' || kind === 'campaign') && token) return { kind, token };
}
