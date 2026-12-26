import { useLayoutEffect, useMemo } from 'react';
import { useToast } from '@/components/kit';
import { describeInvokeError, getLibraryDetail, setLibraryReading } from '@/lib/api';
import type { ReadingGroup } from '@/lib/contracts';
import { readingGroupLabel } from '@/lib/item-format';
import { createReadingQueue } from '@/lib/library-reading-queue';

type Notify = (id: string, saved?: ReadingGroup) => void;

/** 资料库、今日和找方案详情共用本次连接，回执刷新当前可见页。 */
export function useLibraryReading(revision: number, accountId?: number) {
  const { show } = useToast();
  const reading = useMemo(() => {
    let notify: Notify | undefined;
    let page = 0;
    const queue = createReadingQueue({
      save: (id, group) => setLibraryReading([id], group),
      failed: (reason) => show({ tone: 'error', title: describeInvokeError(reason) }),
      refresh: (id, group) => notify?.(id, group),
      offerUndo(change, canUndoOrReoffer) {
        const { id, label, group, previous } = change;
        async function undo() {
          if (!canUndoOrReoffer()) return;
          if (!notify || page !== change.page) {
            try {
              const detail = await getLibraryDetail(id);
              if (!canUndoOrReoffer() || detail.id !== id || detail.readingGroup !== group) return;
            } catch (reason) {
              if (canUndoOrReoffer()) show({ tone: 'error', title: describeInvokeError(reason) });
              return;
            }
          }
          void queue.submit({ id, label, previous: group, group: previous, page, undo: true });
        }
        show({
          undo: true,
          title: `已标为「${readingGroupLabel(group)}」`,
          sub: label,
          actions: [{ label: '撤销', onClick: () => { void undo(); } }],
        });
      },
    });
    return {
      write(id: string, label: string, previous: ReadingGroup, group: ReadingGroup) {
        void queue.submit({ id, label, previous, group, page });
      },
      subscribe(onResult: Notify) {
        page++;
        notify = onResult;
        return () => { if (notify === onResult) notify = undefined; };
      },
      connect: queue.connect,
    };
  }, [revision, accountId, show]);
  useLayoutEffect(() => reading.connect(), [reading]);
  return reading;
}

export type LibraryReading = ReturnType<typeof useLibraryReading>;
