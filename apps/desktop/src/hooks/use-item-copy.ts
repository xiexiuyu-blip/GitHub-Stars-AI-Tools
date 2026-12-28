import { useLayoutEffect, useRef } from 'react';
import { useToast } from '@/components/kit';
import { copyItemForCodex, describeInvokeError } from '@/lib/api';
import type { LibraryDetail } from '@/lib/contracts';
import { codexFallbackText, copiedNotice, type CopyKind } from '@/lib/item-format';
import { beginCopy, useCopy } from './use-copy';

type ItemCopyOptions = {
  id: string | null;
  detail: LibraryDetail | null;
  labelOf: (id: string) => string;
  hidden?: boolean;
  problem?: string;
  installNotice?: string;
  promptNotice?: (text: string) => string;
};

/** 今日、资料库和找方案共用。单工具文本要等后端返回，期间用户可能切换工具或复制其他内容。 */
export function useItemCopy({ id, detail, hidden, problem, labelOf, installNotice, promptNotice }: ItemCopyOptions) {
  const toast = useToast();
  const copy = useCopy();
  const pending = useRef<(() => boolean) | null>(null);
  // 账号或页面切换会卸载当前组件。窄屏返回列表时详情只隐藏，不会卸载。
  useLayoutEffect(() => () => { pending.current = null; }, [id, problem, hidden]);

  async function copyForCodex() {
    if (!id) return;
    const latest = beginCopy();
    pending.current = latest;
    const active = () => pending.current === latest && latest();
    const name = labelOf(id);
    let text: string;
    try {
      text = await copyItemForCodex(id, problem);
    } catch (reason) {
      if (!active()) return;
      const message = describeInvokeError(reason);
      if (message.includes('这个功能还没接上') && detail?.id === id) {
        text = codexFallbackText(detail);
      } else {
        toast.show({ tone: 'error', title: message });
        return;
      }
    }
    if (active()) await copy(text, installNotice ?? copiedNotice('install'), name || undefined);
  }

  return {
    onCopyCodex: () => { void copyForCodex(); },
    onCopyHow: (text: string) => { void copy(text, '已复制'); },
    onCopyPrompt: (text: string, kind: CopyKind) => { void copy(text, promptNotice?.(text) ?? copiedNotice(kind)); },
  };
}
