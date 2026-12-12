import { useLayoutEffect, useMemo } from 'react';
import { useToast } from '@/components/kit';
import { describeInvokeError, getLibraryDetail, setLibraryReading } from '@/lib/api';
import type { ReadingGroup } from '@/lib/contracts';
import { readingGroupLabel } from '@/lib/item-format';

type Notify = (id: string, saved?: ReadingGroup) => void;
type Pending = { saved: ReadingGroup; wanted: ReadingGroup; done: Promise<void> };

/** 同一项目顺序写，不同项目可并发。提示和撤销跟随连接，刷新只交给当前可见的列表。 */
export function useLibraryReading(revision: number, accountId?: number) {
  const { show } = useToast();
  const reading = useMemo(() => {
    const pending = new Map<string, Pending>();
    const latest = new Map<string, symbol>();
    let notify: Notify | undefined;
    let active = true;

    function write(id: string, label: string, previous: ReadingGroup, group: ReadingGroup, undo = false) {
      const prior = pending.get(id);
      if (!active || (prior?.wanted ?? previous) === group) return;
      const token = Symbol();
      const operation: Pending = { saved: previous, wanted: group, done: Promise.resolve() };
      operation.done = (prior?.done ?? Promise.resolve()).then(async () => {
        if (!active) return;
        const before = prior?.saved ?? previous;
        operation.saved = before;
        try {
          if (await setLibraryReading([id], group) !== 1) throw new Error('没有改动，项目可能已不在资料库中。');
          if (!active) return;
          latest.set(id, token);
          operation.saved = group;
          notify?.(id, group);
          if (!undo && pending.get(id) === operation && before !== group) {
            const page = notify;
            const current = () => active && latest.get(id) === token && !pending.has(id);
            const undoIfCurrent = async () => {
              if (!current()) return;
              // 切页后可能在别处改过同一项，撤销前再次核实，不覆盖后来的操作。
              if (!page || page !== notify) {
                try {
                  const detail = await getLibraryDetail(id);
                  if (!current() || detail.id !== id || detail.readingGroup !== group) return;
                } catch (reason) {
                  if (current()) show({ title: describeInvokeError(reason) });
                  return;
                }
              }
              write(id, label, group, before, true);
            };
            show({
              title: `已标为「${readingGroupLabel(group)}」`,
              sub: label,
              actions: [{ label: '撤销', onClick: () => { void undoIfCurrent(); } }],
            });
          }
        } catch (reason) {
          if (!active) return;
          notify?.(id);
          show({ title: describeInvokeError(reason) });
        } finally {
          if (pending.get(id) === operation) pending.delete(id);
        }
      });
      pending.set(id, operation);
    }

    return {
      write,
      subscribe(onResult: Notify) {
        notify = onResult;
        return () => { notify = undefined; };
      },
      connect() {
        active = true;
        return () => { active = false; };
      },
    };
  }, [revision, accountId, show]);
  useLayoutEffect(() => reading.connect(), [reading]);
  return reading;
}

export type LibraryReading = ReturnType<typeof useLibraryReading>;
