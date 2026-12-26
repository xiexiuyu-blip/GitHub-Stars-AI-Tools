import type { ToastInput } from '@/components/kit/toast-state';
import { describeInvokeError } from './api';
import { archiveAction, inboxHeading, undoTarget, type InboxFilter } from './capture-view';
import type { InboxItem, InboxStarRequest, InboxStarResult } from './contracts';
import {
  observeRepositoryReceipt, repositoryOutcome, repositoryView, type RepositoryOperation, type RepositoryReceipt,
} from './inbox-repository-action';
import { InboxWrites } from './inbox-window';

type Status = NonNullable<ReturnType<typeof undoTarget>>;
export type InboxReceipt = { id: string; status: Status; undo: boolean } | { repository: RepositoryReceipt };
type RepositoryCommands = {
  accountId: string;
  star: (request: InboxStarRequest) => Promise<InboxStarResult>;
  reconcile: (request: InboxStarRequest) => Promise<InboxStarResult>;
};
type Listener = (receipt: InboxReceipt) => void;

/** 一次连接拥有写入和撤销权；页面只订阅回执，不被全局提示持有。 */
export function createInboxStatusSession(
  save: (id: string, status: Status) => Promise<null>,
  show: (input: ToastInput) => void,
  commands?: RepositoryCommands,
) {
  const writes = new InboxWrites();
  const latest = new Map<string, symbol>();
  let connection: symbol | undefined;
  let listener: Listener | undefined;
  let receipts = new Map<string, RepositoryReceipt>();
  const observers = new Set<() => void>();
  let repositoryRevision = 0;
  let unread: RepositoryReceipt | null = null;

  function publish(next: Map<string, RepositoryReceipt>) {
    receipts = next;
    observers.forEach(notify => notify());
  }

  async function repository(
    item: InboxItem, operation: RepositoryOperation, filter: InboxFilter, expected = receipts.get(item.id),
  ) {
    const owner = connection;
    const prior = receipts.get(item.id);
    if (!owner || !commands || !commands.accountId || writes.isWriting(item.id) || prior !== expected ||
        prior?.needsRead || repositoryView(item, prior)?.operation !== operation) return;
    const finish = writes.begin(item.id, operation);
    let receipt: RepositoryReceipt;
    try {
      let result: InboxStarResult | null = null;
      let error: unknown;
      try {
        result = await commands[operation]({ accountId: commands.accountId, itemId: item.id });
      } catch (reason: unknown) {
        error = reason;
      }
      if (connection !== owner) return;
      receipt = repositoryOutcome(item, operation, result, error, filter);
      if (result?.status === 'imported' && !result.error) latest.delete(item.id);
      repositoryRevision++;
      unread = receipt;
      publish(new Map(receipts).set(item.id, receipt));
    } finally {
      finish();
    }
    if (connection === owner) listener?.({ repository: receipt });
  }

  function observeRows(items: readonly InboxItem[]) {
    unread = null;
    if (!receipts.size) return;
    let next: Map<string, RepositoryReceipt> | undefined;
    for (const item of items) {
      const receipt = receipts.get(item.id);
      if (!receipt) continue;
      const observed = observeRepositoryReceipt(receipt, item);
      if (receipt === observed) continue;
      next ??= new Map(receipts);
      if (observed) next.set(item.id, observed);
      else next.delete(item.id);
    }
    if (next) publish(next);
  }

  function undoAction(label: string, id: string, name: string, back: Status, receipt: symbol) {
    return { label, onClick: () => { void submit(id, name, back, null, receipt); } };
  }

  async function submit(id: string, name: string, status: Status, back: Status | null, undoOf?: symbol) {
    const owner = connection;
    if (!owner || writes.isWriting(id) || receipts.get(id)?.needsRead || (undoOf && latest.get(id) !== undoOf)) return false;
    const finish = writes.begin(id);
    try {
      await save(id, status);
    } catch (reason: unknown) {
      if (connection === owner) {
        show({ tone: 'error', title: describeInvokeError(reason), sub: name, undo: Boolean(undoOf),
          actions: undoOf ? [undoAction('重试撤销', id, name, status, undoOf)] : undefined });
      }
      return false;
    } finally {
      finish();
    }
    if (connection !== owner) return false;

    latest.delete(id);
    listener?.({ id, status, undo: Boolean(undoOf) });
    if (!undoOf) {
      const receipt = Symbol();
      if (back) latest.set(id, receipt);
      show({
        title: status === 'archived' ? '已归档' : '已恢复',
        sub: name,
        undo: Boolean(back),
        actions: back ? [undoAction('撤销', id, name, back, receipt)] : undefined,
      });
    }
    return true;
  }

  return {
    writes, repository, observeRows, accountId: commands?.accountId,
    get connected() { return Boolean(connection); },
    get repositoryRevision() { return repositoryRevision; },
    get repositoryWindowDirty() { return unread !== null; },
    get lastRepositoryOutcome() { return unread; },
    getReceipts: (): ReadonlyMap<string, RepositoryReceipt> => receipts,
    watchReceipts(notify: () => void) {
      observers.add(notify);
      return () => { observers.delete(notify); };
    },
    change(item: Pick<InboxItem, 'id' | 'status' | 'title' | 'normalizedUrl'>) {
      return submit(item.id, inboxHeading(item.title, item.normalizedUrl), archiveAction(item.status).target, undoTarget(item.status));
    },
    subscribe(next: Listener) {
      listener = next;
      return () => { if (listener === next) listener = undefined; };
    },
    connect() {
      const owner = connection = Symbol();
      return () => {
        if (connection !== owner) return;
        connection = undefined;
        latest.clear();
        unread = null;
        if (receipts.size) publish(new Map());
      };
    },
  };
}

export type InboxStatusSession = ReturnType<typeof createInboxStatusSession>;
