type Candidate = { order: number; ready: boolean; dismiss: () => void; setActive: (active: boolean) => void };

export function createTooltipCoordinator() {
  const candidates = new Map<symbol, Candidate>();
  let active: { key: symbol; candidate: Candidate } | undefined;
  let sequence = 0;

  function updateActive() {
    let winner: typeof active;
    let latest = 0;
    for (const [key, candidate] of candidates) {
      if (candidate.ready && candidate.order > latest) {
        winner = { key, candidate };
        latest = candidate.order;
      }
    }
    if (winner?.key !== active?.key) {
      active?.candidate.setActive(false);
      winner?.candidate.setActive(true);
    }
    active = winner;
  }

  return {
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
      updateActive();
    },
  };
}

export const tooltipCoordinator = createTooltipCoordinator();
