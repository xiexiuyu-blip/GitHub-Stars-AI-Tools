export const TOAST_LIMIT = 4;
export const DEFAULT_TOAST_DURATION_MS = 4600;
/** 带「撤销」之类按钮的提示要留得久一点：来得及看清、移过去点（实测 4.6 秒经常点不到）。 */
export const ACTION_TOAST_DURATION_MS = 9000;
/** 鼠标移开后再留多久。 */
export const TOAST_HOVER_GRACE_MS = 2500;

export type ToastAction = {
  label: string;
  onClick: () => void;
};

export type ToastTone = 'info' | 'success' | 'warning' | 'error';

export type ToastInput = {
  title: string;
  sub?: string;
  tone?: ToastTone;
  actions?: ToastAction[];
  durationMs?: number;
  undo?: boolean;
};

export type ToastRecord = ToastInput & {
  id: string;
  count?: number;
};

/** 合并同文案同语义的重复提示（可撤销操作各自独立闭包，永不合并），避免连续操作刷屏。 */
export function dedupeToast(items: readonly ToastRecord[], toast: ToastRecord): { next: ToastRecord[]; matchedId: string | null } {
  if (toast.undo || toast.actions?.length) return { next: pushToast(items, toast), matchedId: null };
  const match = items.find(
    (item) =>
      !item.undo
      && !item.actions?.length
      && item.title === toast.title
      && (item.sub ?? '') === (toast.sub ?? '')
      && (item.tone ?? 'success') === (toast.tone ?? 'success'),
  );
  if (!match) return { next: pushToast(items, toast), matchedId: null };
  const merged = { ...match, ...toast, id: match.id, count: (match.count ?? 1) + 1 };
  return { next: [...removeToast(items, match.id), merged], matchedId: match.id };
}

/** 新提示放在最后。空间不足时先让普通提示让位，保留可撤销的操作。 */
export function pushToast(items: readonly ToastRecord[], toast: ToastRecord): ToastRecord[] {
  const next = [...items, toast];
  if (next.length <= TOAST_LIMIT) return next;
  const ordinary = next.filter(item => !item.undo && !item.actions?.length);
  const low = ordinary.find(item => item.tone !== 'error' && item.tone !== 'warning');
  // 全是动作时允许多一条告警，避免新错误把自己挤掉。所有动作仍按各自的时限退出。
  const victim = low ?? (ordinary.length > 1 ? ordinary[0] : null);
  return victim ? removeToast(next, victim.id) : next;
}

export function removeToast(items: readonly ToastRecord[], id: string): ToastRecord[] {
  return items.filter((item) => item.id !== id);
}

/** 没写时长：普通提示 4.6 秒，带按钮的 9 秒。0 和负数表示不自动消失。 */
export function toastDuration(input: { durationMs?: number; actions?: readonly unknown[] }): number {
  if (input.durationMs == null) return input.actions && input.actions.length > 0 ? ACTION_TOAST_DURATION_MS : DEFAULT_TOAST_DURATION_MS;
  if (!Number.isFinite(input.durationMs) || input.durationMs <= 0) return 0;
  return input.durationMs;
}
