<script lang="ts">
  import { ApiError, api, errorMessage } from '../ui/api';
  import { instanceRoles, type Account, type ManagedAccount } from './account';

  interface Props {
    account: ManagedAccount;
    viewer: Account;
    onSave: (value: ManagedAccount) => void;
  }

  let { account, viewer, onSave }: Props = $props();
  let role = $state<ManagedAccount['role']>();
  let suspended = $state<boolean>();
  let pending = $state(false);
  let feedback = $state('');
  let failure = $state(false);
  const canChangeRole = $derived(viewer.role === 'owner');
  const canChangeAccess = $derived(canChangeRole || (viewer.role === 'admin' && account.role === 'member'));
  const currentRole = $derived(role ?? account.role);
  const currentAccess = $derived(suspended ?? account.suspended);
  const dirty = $derived(currentRole !== account.role || currentAccess !== account.suspended);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (pending || !dirty) return;
    pending = true;
    failure = false;
    feedback = '';

    try {
      const updated = await api<ManagedAccount>(`/admin/accounts/${account.id}`, {
        method: 'PATCH',
        body: {
          ...(canChangeRole && currentRole !== account.role && { role: currentRole }),
          ...(canChangeAccess && currentAccess !== account.suspended && { suspended: currentAccess }),
        },
      });
      role = undefined;
      suspended = undefined;
      onSave(updated);
      feedback = 'Modifiche salvate.';
    } catch (error) {
      failure = true;
      feedback = error instanceof ApiError && error.status === 409
        ? 'L’istanza deve mantenere almeno un Owner attivo.'
        : errorMessage(error);
    } finally {
      pending = false;
    }
  }
</script>

<li class="account-row" data-pwa-update-blocked={dirty || pending ? "" : undefined}>
  <form class="account-row-content" onsubmit={save} aria-label={`Modifica account di ${account.name}`}>
    <div class="account-name">
      <strong>{account.name}</strong>
      <span>@{account.username}{account.id === viewer.id ? ' · Il tuo account' : ''}</span>
    </div>

    <label class="shell-field">
      Ruolo
      {#if canChangeRole}
        <select value={currentRole} onchange={(event) => role = event.currentTarget.value as ManagedAccount['role']} disabled={pending}>
          {#each Object.entries(instanceRoles) as [value, label]}
            <option {value}>{label}</option>
          {/each}
        </select>
      {:else}
        <span class="account-read-only">{instanceRoles[account.role]}</span>
      {/if}
    </label>

    <label class="shell-field">
      Accesso
      {#if canChangeAccess}
        <select value={currentAccess ? 'suspended' : 'active'} onchange={(event) => suspended = event.currentTarget.value === 'suspended'} disabled={pending}>
          <option value="active">Attivo</option>
          <option value="suspended">Sospeso</option>
        </select>
      {:else}
        <span class="account-read-only">{account.suspended ? 'Sospeso' : 'Attivo'}</span>
      {/if}
    </label>

    {#if canChangeRole || canChangeAccess}
      <button class="shell-button" type="submit" disabled={!dirty || pending}>{pending ? 'Salvataggio…' : 'Salva'}</button>
    {/if}

    {#if feedback}
      <p class="account-feedback" class:shell-alert={failure} role={failure ? 'alert' : 'status'}>{feedback}</p>
    {/if}
  </form>
</li>
