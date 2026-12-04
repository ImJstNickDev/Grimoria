// States are immutable references to the graph and layout committed at gesture end.
export class DraftHistory<T> {
  private past: T[] = [];
  private future: T[] = [];
  private lastKey?: string;
  private lastAt = 0;
  private readonly capacity = 40;
  get canUndo() { return this.past.length > 0; }
  get canRedo() { return this.future.length > 0; }
  record(before: T, key?: string, now = performance.now()) {
    if (!key || key !== this.lastKey || now - this.lastAt > 700) {
      this.past.push(before);
      if (this.past.length > this.capacity) this.past.shift();
    }
    this.lastKey = key;
    this.lastAt = now;
    this.future = [];
  }
  undo(current: T) {
    if (!this.past.length) return;
    this.future.push(current);
    this.lastKey = undefined;
    return this.past.pop();
  }
  redo(current: T) {
    if (!this.future.length) return;
    this.past.push(current);
    this.lastKey = undefined;
    return this.future.pop();
  }
}
