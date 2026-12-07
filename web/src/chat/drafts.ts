export class DraftStore<T> {
  private snapshot: ReadonlyMap<string, T> = new Map();
  private readonly listeners = new Set<() => void>();

  constructor(private readonly storage?: {
    key: string;
    snapshot: (draft: T) => T | undefined;
  }) {
    if (!storage) return;
    try {
      this.snapshot = new Map(JSON.parse(sessionStorage.getItem(storage.key) ?? '[]'));
    } catch {
      // The draft remains editable when browser storage is unavailable.
    }
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  getSnapshot = () => this.snapshot;

  update(key: string, updater: (current: T | undefined) => T) {
    const next = new Map(this.snapshot);
    next.set(key, updater(next.get(key)));
    this.snapshot = next;
    if (this.storage) {
      try {
        const snapshots = [...next.entries()].flatMap(([id, draft]) => {
          const saved = this.storage?.snapshot(draft);
          return saved === undefined ? [] : [[id, saved]];
        });
        sessionStorage.setItem(this.storage.key, JSON.stringify(snapshots));
      } catch {
        // Browser storage failure does not block the active editor.
      }
    }
    for (const listener of this.listeners) listener();
  }
}
