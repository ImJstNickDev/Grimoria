export type InstanceRole = 'owner' | 'admin' | 'member';

export interface Account {
  id: string;
  username: string;
  name: string;
  role: InstanceRole;
}

export interface ManagedAccount extends Account {
  suspended: boolean;
}

export const instanceRoles: Record<InstanceRole, string> = {
  owner: 'Owner',
  admin: 'Amministratore',
  member: 'Utente',
};

export function canManageInstance(account: Account): boolean {
  return account.role === 'owner' || account.role === 'admin';
}
