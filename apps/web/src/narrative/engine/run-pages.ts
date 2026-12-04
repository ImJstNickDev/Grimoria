import type { RunResult } from './engine-api';

export function mergeRunPages<T extends RunResult>(...pages: readonly T[][]): T[] {
  const runs = new Map<string, T>();
  for (const page of pages) {
    for (const run of page) {
      const previous = runs.get(run.id);
      if (!previous || run.revision > previous.revision) runs.set(run.id, run);
    }
  }
  return [...runs.values()];
}
