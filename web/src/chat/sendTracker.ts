import { RpcNotSentError } from '../protocol';
import type { RequestFn } from './paging';

type SendMethod = 'agent.send' | 'group.send';
type ReceiptStatus = 'unknown' | 'accepted' | 'completed' | 'failed' | 'interrupted';
export type SendPhase = 'uploading' | 'sending' | 'checking' | 'retry' | 'accepted' |
  'completed' | 'failed' | 'interrupted' | 'cancelled';

interface Receipt {
  status: ReceiptStatus;
  sessionId?: string;
  clientSendId?: string;
  userSeq?: number;
  result?: {
    status?: string;
    error?: string | null;
    reasonCode?: string;
    provider?: string | null;
    model?: string | null;
    retryable?: boolean;
  };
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
  provider?: string;
  model?: string;
  retryable?: boolean;
  retryConfirmed?: true;
  pendingUploads?: { filename: string; base64: string; allowAnyFile?: boolean }[];
  updatedAt?: number;
}

export const MAX_TERMINAL_RECORDS = 100;

export function sendIsTerminal(send: TrackedSend): boolean {
  return ['completed', 'failed', 'interrupted', 'cancelled'].includes(send.phase);
}

export class SendTracker {
  private readonly records = new Map<string, TrackedSend>();
  private readonly runtime = new Map<string, (accepted: boolean) => void>();
  private readonly groupSubmissions = new Set<string>();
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
        if (!record || key !== this.storageRecordKey(record.clientSendId)) continue;
        this.records.set(record.clientSendId, {
          ...record,
          phase: record.phase === 'uploading' && record.pendingUploads?.length ? 'retry' :
            sendIsTerminal(record) || record.phase === 'accepted' ||
              (record.phase === 'retry' && record.retryConfirmed) ? record.phase : 'checking',
        });
      }
    } catch {
      // In-memory tracking still works when storage is unavailable.
    }
    this.pruneTerminalRecords();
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
    pendingUploads?: TrackedSend['pendingUploads'],
  ): Promise<boolean> {
    const locked = method === 'group.send' ? this.groupSubmissions.has(sessionId) :
      [...this.records.values()].some((record) => record.sessionId === sessionId && !sendIsTerminal(record));
    if (locked) {
      throw new Error('上一条消息仍在处理中');
    }
    if (method === 'group.send') {
      this.groupSubmissions.add(sessionId);
      queueMicrotask(() => this.groupSubmissions.delete(sessionId));
    }
    const clientSendId = globalThis.crypto?.randomUUID?.() ??
      Array.from(globalThis.crypto.getRandomValues(new Uint8Array(16)),
        (byte) => byte.toString(16).padStart(2, '0')).join('');
    const record: TrackedSend = {
      method, sessionId, clientSendId, params: { ...params, clientSendId },
      phase: pendingUploads?.length ? 'uploading' : 'sending',
      pendingUploads,
    };
    this.update(record);
    return new Promise<boolean>((resolve) => {
      this.runtime.set(clientSendId, resolve);
      void this.prepareAndDispatch(record);
    });
  }

  retry = (id: string) => {
    const record = this.records.get(id);
    if (record?.phase === 'retry') void this.prepareAndDispatch(record);
  };

  cancelUnsent = (id: string) => {
    const record = this.records.get(id);
    if (record?.phase !== 'retry') return;
    this.update({ ...record, phase: 'cancelled', error: undefined, pendingUploads: undefined });
    this.runtime.get(id)?.(false);
    this.runtime.delete(id);
  };

  query = (id: string) => this.check(id);

  reconcile = async () => {
    await Promise.all([...this.records.values()]
      .filter((record) => !sendIsTerminal(record) && !['uploading', 'retry'].includes(record.phase))
      .map((record) => this.check(record.clientSendId)));
  };

  private update(record: TrackedSend) {
    const nextRecord: TrackedSend = sendIsTerminal(record)
      ? { ...record, updatedAt: record.updatedAt ?? Date.now() }
      : record;
    this.records.set(nextRecord.clientSendId, nextRecord);
    if (this.storageKey) {
      try {
        const key = this.storageRecordKey(nextRecord.clientSendId);
        if (sendIsTerminal(nextRecord)) localStorage.setItem(key, JSON.stringify({ ...nextRecord, params: {} }));
        else localStorage.setItem(key, JSON.stringify(nextRecord));
      } catch {
        // The live operation remains tracked even if browser storage is full.
      }
    }
    if (sendIsTerminal(nextRecord)) {
      this.pruneTerminalRecords();
    }
    this.snapshot = [...this.records.values()];
    for (const listener of this.listeners) listener();
  }

  private pruneTerminalRecords(maxTerminal = MAX_TERMINAL_RECORDS) {
    const terminals: { id: string; order: number; updatedAt: number }[] = [];
    let order = 0;
    for (const [id, rec] of this.records) {
      if (sendIsTerminal(rec)) {
        terminals.push({ id, order, updatedAt: rec.updatedAt ?? 0 });
      }
      order++;
    }
    if (terminals.length <= maxTerminal) return;
    terminals.sort((a, b) => (a.updatedAt - b.updatedAt) || (a.order - b.order));
    const excess = terminals.length - maxTerminal;
    for (let i = 0; i < excess; i++) {
      const id = terminals[i].id;
      this.records.delete(id);
      if (this.storageKey) {
        try {
          localStorage.removeItem(this.storageRecordKey(id));
        } catch {
          // Best-effort storage cleanup.
        }
      }
    }
  }

  private storageRecordKey(id: string): string {
    return this.storageKey + ':' + id;
  }

  private async prepareAndDispatch(record: TrackedSend) {
    if (!record.pendingUploads?.length) return this.dispatch(record);
    this.update({ ...record, phase: 'uploading', error: undefined });
    const attachments: string[] = [];
    try {
      for (const upload of record.pendingUploads) {
        const { path } = await this.request<{ path: string }>('attachment.upload', upload);
        attachments.push(path);
      }
    } catch (error) {
      this.update({ ...record, phase: 'retry', retryConfirmed: true,
        error: error instanceof Error ? error.message : String(error) });
      return;
    }
    return this.dispatch({ ...record, params: { ...record.params, attachments }, pendingUploads: undefined });
  }

  private apply(record: TrackedSend, receipt: Receipt) {
    if (receipt.status === 'unknown' ||
        (receipt.clientSendId != null && receipt.clientSendId !== record.clientSendId) ||
        (receipt.sessionId != null && receipt.sessionId !== record.sessionId)) return false;
    // A failed model turn may still have a durable user message.
    this.runtime.get(record.clientSendId)?.(receipt.status === 'accepted' ||
      receipt.status === 'completed' || receipt.userSeq != null || record.userSeq != null);
    this.runtime.delete(record.clientSendId);
    const phase = receipt.status === 'completed' && receipt.result?.status === 'cancelled'
      ? 'cancelled' : receipt.status;
    const userSeq = receipt.userSeq ?? record.userSeq;
    const error = receipt.result?.error ?? undefined;
    const reasonCode = receipt.result?.reasonCode;
    const provider = receipt.result?.provider ?? undefined;
    const model = receipt.result?.model ?? undefined;
    const retryable = receipt.result?.retryable;
    if (phase !== record.phase || userSeq !== record.userSeq || error !== record.error ||
        reasonCode !== record.reasonCode || provider !== record.provider ||
        model !== record.model || retryable !== record.retryable) {
      this.update({ ...record, phase, userSeq, error, reasonCode, provider, model, retryable });
    }
    return true;
  }

  private async dispatch(record: TrackedSend) {
    const id = record.clientSendId;
    this.update({ ...record, phase: 'sending', error: undefined, retryConfirmed: undefined });
    try {
      const result = await this.request<{ status?: string; error?: string | null; receipt?: Receipt; triggerSeq?: number }>(
        record.method, record.params,
      );
      const current = this.records.get(id);
      if (!current || sendIsTerminal(current)) return;
      if (result.receipt) {
        if (!this.apply(current, result.receipt) && current.phase !== 'accepted') {
          this.update({ ...current, phase: 'checking' });
          await this.check(id);
        }
      } else if (result.status === 'busy' && record.method === 'agent.send' && current.phase !== 'accepted') {
        this.update({ ...current, phase: 'retry', retryConfirmed: true, error: '实例正忙，本次没有发送' });
      } else {
        const status = record.method === 'group.send' ? 'accepted' :
          result.status === 'failed' ? 'failed' : 'completed';
        this.apply(current, { status, result, userSeq: result.triggerSeq });
      }
    } catch (error) {
      const current = this.records.get(id);
      if (!current || sendIsTerminal(current)) return;
      if (error instanceof RpcNotSentError && current.phase !== 'accepted') {
        this.update({ ...current, phase: 'retry', retryConfirmed: true, error: error.message });
        return;
      }
      if (current.phase !== 'accepted') this.update({ ...current, phase: 'checking' });
      // RPC errors may arrive after the durable accept boundary, so query before reporting rejection.
      await this.check(id);
    }
  }

  private async check(id: string) {
    if (this.checking.has(id)) return;
    const record = this.records.get(id);
    if (!record || sendIsTerminal(record) || ['uploading', 'retry'].includes(record.phase)) return;
    this.checking.add(id);
    try {
      const receipt = await this.request<Receipt>('send.status', {
        sessionId: record.sessionId, clientSendId: id,
      });
      // An older query must not overwrite a newer send transition.
      if (this.records.get(id) !== record) return;
      this.apply(record, receipt);
    } catch {
      // Reconnect and foreground reconciliation repeat only the query.
    } finally {
      this.checking.delete(id);
    }
  }
}
