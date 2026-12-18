import type { ToastInput } from '@/components/kit/toast-state';
import { describeInvokeError } from './api';
import { archiveAction, inboxHeading, undoTarget } from './capture-view';
import type { InboxItem } from './contracts';
import { InboxWrites } from './inbox-window';

type Status = NonNullable<ReturnType<typeof undoTarget>>;
export type InboxReceipt = { id: string; status: Status; undo: boolean };
type Listener = (receipt: InboxReceipt) => void;

/** 一次连接拥有写入和撤销权；页面只订阅回执，不被全局提示持有。 */
export function createInboxStatusSession(
  save: (id: string, status: Status) => Promise<null>,
  show: (input: ToastInput) => void,
) {
  const writes = new InboxWrites();
  const latest = new Map<string, symbol>();
  let connection: symbol | undefined;
  let listener: Listener | undefined;

  function undoAction(label: string, id: string, name: string, back: Status, receipt: symbol) {
    return { label, onClick: () => { void submit(id, name, back, null, receipt); } };
  }

  async function submit(id: string, name: string, status: Status, back: Status | null, undoOf?: symbol) {
    const owner = connection;
    if (!owner || writes.isWriting(id) || (undoOf && latest.get(id) !== undoOf)) return false;
    const finish = writes.begin(id);
    try {
      await save(id, status);
    } catch (reason: unknown) {
      if (connection === owner) {
        show({ title: describeInvokeError(reason), sub: name,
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
        actions: back ? [undoAction('撤销', id, name, back, receipt)] : undefined,
      });
    }
    return true;
  }

  return {
    writes,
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
      };
    },
  };
}

export type InboxStatusSession = ReturnType<typeof createInboxStatusSession>;
