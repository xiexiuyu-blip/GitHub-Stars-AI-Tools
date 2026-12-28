import { useCallback } from 'react';
import { useToast } from '@/components/kit';
import { COPY_FAILED_NOTICE } from '@/lib/item-format';

// 单工具请求、直接复制和交接单共享同一剪贴板。只记录顺序，不保留复制内容。
let sequence = 0;

export function beginCopy() {
  const id = ++sequence;
  return () => id === sequence;
}

/** 复制一段文字到剪贴板，并给一句提示。复制失败时告诉用户手动复制。返回是否复制成功。 */
export function useCopy(): (text: string, title: string, sub?: string) => Promise<boolean> {
  const toast = useToast();
  return useCallback(async (text, title, sub) => {
    const latest = beginCopy();
    try {
      if (!navigator.clipboard?.writeText) throw new Error('clipboard');
      await navigator.clipboard.writeText(text);
      if (!latest()) return false;
      toast.show({ title, sub });
      return true;
    } catch {
      if (latest()) toast.show({ tone: 'error', title: COPY_FAILED_NOTICE });
      return false;
    }
  }, [toast]);
}
