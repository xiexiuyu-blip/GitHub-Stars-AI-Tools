import type { ReadingGroup } from './contracts';

export type ReadingChange = {
  id: string;
  label: string;
  previous: ReadingGroup;
  group: ReadingGroup;
  page: number;
  undo?: boolean;
};

type Pending = {
  page: number;
  wanted: ReadingGroup;
  saved: ReadingGroup;
  started: boolean;
  done: Promise<void>;
};

type Receipt = { order: number; unpublished?: ReadingChange };

/** 同一连接内每个项目各有一条队列。写入顺序和回执到达顺序可能不同。 */
export function createReadingQueue(events: {
  save: (id: string, group: ReadingGroup) => Promise<number>;
  failed: (error: unknown) => void;
  refresh: (id: string, group?: ReadingGroup) => void;
  offerUndo: (change: ReadingChange, canUndoOrReoffer: () => boolean) => void;
}) {
  const pending = new Map<string, Pending>();
  const latest = new Map<string, Receipt>();
  let sequence = 0;
  let active = true;

  function publish(id: string) {
    if (pending.has(id)) return;
    const receipt = latest.get(id);
    const change = receipt?.unpublished;
    events.refresh(id, change?.group);
    if (!receipt || !change) return;
    delete receipt.unpublished;
    if (change.undo || change.group === change.previous) return;
    events.offerUndo(change, () => {
      if (!active || latest.get(id) !== receipt) return false;
      if (!pending.has(id)) return true;
      // 点击会关闭提示。后写失败时再提供这次撤销，成功则整条替换回执。
      receipt.unpublished = change;
      return false;
    });
  }

  function submit(change: ReadingChange) {
    const { id, page, previous, group } = change;
    const tail = pending.get(id);
    if (!active || (tail?.wanted ?? previous) === group) return;
    // 换页后，新页面已从本地读到前一次发出的值，允许继续写。
    // 这只解除等待，成功提示仍以实际写入条数及提交序号为准。
    const observed = tail?.started && tail.page !== page && tail.wanted === previous;
    const prior = observed ? undefined : tail;
    const order = ++sequence;
    const op: Pending = { page, wanted: group, saved: previous, started: false, done: Promise.resolve() };
    op.done = (prior?.done ?? Promise.resolve()).then(async () => {
      if (!active) return;
      op.started = true;
      op.saved = prior?.saved ?? previous;
      const superseded = () => !active || (latest.get(id)?.order ?? 0) > order;
      try {
        const count = await events.save(id, group);
        if (superseded()) return;
        if (count !== 1) throw new Error('没有改动，项目可能已不在资料库中。');
        latest.set(id, { order, unpublished: { ...change, previous: op.saved } });
        op.saved = group;
      } catch (error) {
        if (superseded()) return;
        events.failed(error);
      }
      if (pending.get(id) === op) pending.delete(id);
      publish(id);
    });
    pending.set(id, op);
    return op.done;
  }

  return {
    submit,
    connect() {
      active = true;
      return () => { active = false; };
    },
  };
}
