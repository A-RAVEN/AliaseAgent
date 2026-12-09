import type { RequestFn } from './paging';

type SendMethod = 'agent.send' | 'group.send';
type ReceiptStatus = 'unknown' | 'accepted' | 'completed' | 'failed' | 'interrupted';
export type SendPhase = 'uploading' | 'sending' | 'checking' | 'retry' | 'accepted' |
  'completed' | 'failed' | 'interrupted' | 'cancelled';

interface Receipt {
  status: ReceiptStatus;
  userSeq?: number;
  result?: { status?: string; error?: string | null; reasonCode?: string };
}

export interface TrackedSend {
  sessionId: string;
  clientSendId: string;
  method: SendMethod;
  params: Record<string, unknown>;
  phase: SendPhase;
  userSeq?: number;
  error?: string;
  reasonCode?: string;
}

interface RuntimeSend {
  resolve: () => void;
  reject: (error: unknown) => void;
}

export function sendIsTerminal(send: TrackedSend): boolean {
  return ['completed', 'failed', 'interrupted', 'cancelled'].includes(send.phase);
}

export class SendTracker {
  private readonly records = new Map<string, TrackedSend>();
  private readonly runtime = new Map<string, RuntimeSend>();
  private readonly rpcRejections = new Map<string, Error>();
  private readonly submitting = new Set<string>();
  private readonly checking = new Set<string>();
  private readonly listeners = new Set<() => void>();
  private snapshot: TrackedSend[] = [];

  constructor(private readonly request: RequestFn, private readonly storageKey?: string) {
    if (!storageKey) return;
    try {
      const prefix = storageKey + ':';
      for (let index = 0; index < localStorage.length; index++) {
        const key = localStorage.key(index);
        if (!key?.startsWith(prefix)) continue;
        const record = JSON.parse(localStorage.getItem(key) ?? 'null') as TrackedSend | null;
        if (!record || key !== this.storageRecordKey(record.clientSendId) || sendIsTerminal(record)) continue;
        this.records.set(record.clientSendId, {
          ...record,
          phase: record.phase === 'accepted' ? 'accepted' : 'checking',
        });
      }
    } catch {
      // In-memory tracking still works when storage is unavailable.
    }
    this.snapshot = [...this.records.values()];
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  getSnapshot = () => this.snapshot;

  async submit(
    method: SendMethod,
    sessionId: string,
    params: Record<string, unknown>,
    prepare?: () => Promise<Record<string, unknown>>,
  ): Promise<void> {
    const clientSendId = globalThis.crypto?.randomUUID?.() ??
      Array.from(globalThis.crypto.getRandomValues(new Uint8Array(16)),
        (byte) => byte.toString(16).padStart(2, '0')).join('');
    let record: TrackedSend = {
      method, sessionId, clientSendId, params: { ...params, clientSendId },
      phase: prepare ? 'uploading' : 'sending',
    };
    for (const old of this.records.values()) {
      if (old.sessionId === sessionId && sendIsTerminal(old)) this.records.delete(old.clientSendId);
    }
    this.update(record);
    if (prepare) {
      try {
        record = { ...record, params: { ...record.params, ...await prepare() }, phase: 'sending' };
      } catch (error) {
        this.fail(record, error);
        throw error;
      }
    }
    return new Promise<void>((resolve, reject) => {
      this.runtime.set(clientSendId, { resolve, reject });
      void this.dispatch(record);
    });
  }

  retry = (id: string) => {
    const record = this.records.get(id);
    if (record?.phase === 'retry') void this.dispatch(record);
  };

  reconcile = async () => {
    await Promise.all([...this.records.values()]
      .filter((record) => !sendIsTerminal(record) && record.phase !== 'uploading')
      .map((record) => this.check(record.clientSendId)));
  };

  private update(record: TrackedSend) {
    this.records.set(record.clientSendId, record);
    this.snapshot = [...this.records.values()];
    if (this.storageKey) {
      try {
        const key = this.storageRecordKey(record.clientSendId);
        if (sendIsTerminal(record)) localStorage.removeItem(key);
        else if (record.phase !== 'uploading') localStorage.setItem(key, JSON.stringify(record));
      } catch {
        // The live operation remains tracked even if browser storage is full.
      }
    }
    for (const listener of this.listeners) listener();
  }

  private storageRecordKey(id: string): string {
    return this.storageKey + ':' + id;
  }

  private fail(record: TrackedSend, error: unknown) {
    this.rpcRejections.delete(record.clientSendId);
    this.update({ ...record, phase: 'failed', error: String(error instanceof Error ? error.message : error) });
    this.runtime.get(record.clientSendId)?.reject(error);
    this.runtime.delete(record.clientSendId);
  }

  private apply(record: TrackedSend, receipt: Receipt) {
    if (receipt.status === 'unknown') return;
    this.rpcRejections.delete(record.clientSendId);
    this.runtime.get(record.clientSendId)?.resolve();
    this.runtime.delete(record.clientSendId);
    const phase = receipt.status === 'completed' && receipt.result?.status === 'cancelled'
      ? 'cancelled' : receipt.status;
    const userSeq = receipt.userSeq ?? record.userSeq;
    const error = receipt.result?.error ?? undefined;
    const reasonCode = receipt.result?.reasonCode;
    if (phase !== record.phase || userSeq !== record.userSeq || error !== record.error ||
        reasonCode !== record.reasonCode) {
      this.update({ ...record, phase, userSeq, error, reasonCode });
    }
  }

  private async dispatch(record: TrackedSend) {
    const id = record.clientSendId;
    this.submitting.add(id);
    this.update({ ...record, phase: 'sending' });
    try {
      const result = await this.request<{ status?: string; error?: string | null; receipt?: Receipt }>(
        record.method, record.params,
      );
      const current = this.records.get(id);
      if (!current || sendIsTerminal(current)) return;
      if (result.receipt) {
        this.apply(current, result.receipt);
      } else if (result.status === 'busy' || result.status === 'cancelled') {
        this.fail(current, new Error(result.status === 'busy' ? '实例正忙，本次没有发送' : '发送已取消'));
      } else if (result.status === 'failed' && current.phase !== 'accepted') {
        this.fail(current, new Error(result.error ?? '核心未接收本次发送'));
      } else {
        const status = record.method === 'group.send' ? 'accepted' :
          result.status === 'failed' ? 'failed' : 'completed';
        this.apply(current, { status, result });
      }
    } catch (error) {
      const current = this.records.get(id);
      if (!current || sendIsTerminal(current)) return;
      if (error instanceof Error && /^\[-?\d+\]/.test(error.message)) {
        this.rpcRejections.set(id, error);
      }
      if (current.phase !== 'accepted') this.update({ ...current, phase: 'checking' });
      // RPC errors may arrive after the durable accept boundary, so query before reporting rejection.
      await this.check(id);
    } finally {
      this.submitting.delete(id);
      if (this.records.get(id)?.phase === 'checking') void this.check(id);
    }
  }

  private async check(id: string) {
    if (this.checking.has(id)) return;
    const record = this.records.get(id);
    if (!record || sendIsTerminal(record)) return;
    this.checking.add(id);
    try {
      const receipt = await this.request<Receipt>('send.status', {
        sessionId: record.sessionId, clientSendId: id,
      });
      // An older query must not overwrite a newer send transition.
      if (this.records.get(id) !== record) return;
      const rejection = this.rpcRejections.get(id);
      if (receipt.status !== 'unknown') {
        this.apply(record, receipt);
      } else if (rejection) {
        this.fail(record, rejection);
      } else if (!this.submitting.has(id) && record.phase !== 'accepted' && record.phase !== 'retry') {
        this.update({ ...record, phase: 'retry' });
      }
    } catch {
      // Reconnect and foreground reconciliation repeat only the query.
    } finally {
      this.checking.delete(id);
    }
  }
}
