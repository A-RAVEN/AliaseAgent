import type { GroupMemberSummary, GroupSummary, GroupViewResult } from '../protocol';
import { loadingMemberSnapshot, snapshotStateFromView, type MemberSnapshotState } from './model';

// Run one complete pass before consuming a burst. A caller during a pass
// waits for the following pass, not an older result or an endless quiet period.
export class RefreshLane {
  private active?: Promise<boolean>;
  private next?: Promise<boolean>;

  request(run: () => Promise<boolean>): Promise<boolean> {
    if (!this.active) {
      const active = run().finally(() => {
        if (this.active === active) this.active = undefined;
      });
      return this.active = active;
    }
    return this.next ??= this.active.then(() => {
      this.next = undefined;
      return this.request(run);
    });
  }
}

type SnapshotMap = Record<string, MemberSnapshotState>;
type Entry = {
  identity: string;
  running: boolean;
  again: boolean;
  state: MemberSnapshotState;
};

function identity(member: GroupMemberSummary) {
  return JSON.stringify([member.id, member.configRevision, member.removedAt,
    member.template, member.overrides, member.effective]);
}

export function invalidateRunning(group: GroupSummary | null) {
  return group && {...group, busy: false, runningMemberId: null, runningMemberIds: []};
}

// A roster is owned by one activation of a group on one connection. Identity
// changes replace the entry itself, so a late reply cannot update its successor.
export class SnapshotQueue {
  private entries = new Map<string, Entry>();
  private waiting = new Set<string>();
  private inFlight = 0;
  private closed = false;
  constructor(
    readonly groupId: string,
    private read: (id: string) => Promise<GroupViewResult>,
    private publish: (snapshots: SnapshotMap) => void,
  ) {}

  close() {
    this.closed = true;
    this.entries.clear();
    this.waiting.clear();
  }

  private emit() {
    this.publish(Object.fromEntries(Array.from(this.entries, ([id, e]) => [id, e.state])));
  }

  reconcile(members: GroupMemberSummary[], refresh: boolean) {
    if (this.closed) return;
    const next = new Map<string, Entry>();
    for (const member of members) {
      const key = identity(member);
      const old = this.entries.get(member.id);
      next.set(member.id, old?.identity === key ? old :
        {identity: key, running: false, again: false, state: loadingMemberSnapshot()});
    }
    this.entries = next;
    this.emit();
    if (refresh) {
      for (const id of next.keys()) this.retry(id);
    }
  }

  retry(id: string) {
    const entry = this.entries.get(id);
    if (!entry) return;
    if (entry.running) entry.again = true;
    else this.waiting.add(id);
    this.pump();
  }

  private pump() {
    // Two lanes allow progress past one slow RPC. FIFO requeues go to the
    // back, never drop a member and never block history or group.chain.
    while (this.waiting.size && this.inFlight < 2) {
      const id = this.waiting.values().next().value!;
      this.waiting.delete(id);
      const entry = this.entries.get(id);
      if (!entry) continue;
      entry.running = true;
      this.inFlight++;
      void this.fetch(id, entry);
    }
  }

  private async fetch(id: string, entry: Entry) {
    try {
      const result = await this.read(id);
      if (result.groupId !== this.groupId || result.memberId !== id) throw new Error('成员信息已变化，请重试');
      entry.state = snapshotStateFromView(result);
    } catch (error) {
      entry.state = {status: 'error', snapshot: null,
        error: error instanceof Error ? error.message : String(error)};
    } finally {
      entry.running = false;
      this.inFlight--;
      if (this.entries.get(id) === entry) {
        this.emit();
        if (entry.again) {
          entry.again = false;
          this.waiting.add(id);
        }
      }
      this.pump();
    }
  }
}
