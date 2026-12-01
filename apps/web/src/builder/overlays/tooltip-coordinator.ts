import { writable } from 'svelte/store';

type Candidate = { order: number; ready: boolean; dismiss: () => void };

export function createTooltipCoordinator() {
  const active = writable<symbol | undefined>();
  const candidates = new Map<symbol, Candidate>();
  let sequence = 0;

  function updateActive() {
    let winner: symbol | undefined;
    let latest = 0;
    for (const [key, candidate] of candidates) {
      if (candidate.ready && candidate.order > latest) {
        winner = key;
        latest = candidate.order;
      }
    }
    active.set(winner);
  }

  return {
    active: { subscribe: active.subscribe },
    nextOrder: () => ++sequence,
    offer(key: symbol, candidate: Candidate) {
      candidates.set(key, candidate);
      updateActive();
    },
    withdraw(key: symbol) {
      if (candidates.delete(key)) updateActive();
    },
    dismissAll() {
      for (const candidate of candidates.values()) candidate.dismiss();
      candidates.clear();
      active.set(undefined);
    },
  };
}

export const tooltipCoordinator = createTooltipCoordinator();
