import { useEffect, useRef, type RefObject } from 'react';

export type ListKeyTarget = {
  tagName?: string;
  isContentEditable?: boolean;
  metaKey?: boolean;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
} | null | undefined;

/**
 * j / ArrowDown 向下、k / ArrowUp 向上，到头不绕圈。
 * 当前没有选中、或不在列表里时，选第一个。列表为空返回 null。其他键返回 null。
 */
export function nextSelection(ids: readonly string[], currentId: string | null, key: string): string | null {
  if (ids.length === 0) return null;
  const normalized = key === 'ArrowDown' ? 'j' : key === 'ArrowUp' ? 'k' : key.toLowerCase();
  if (normalized !== 'j' && normalized !== 'k') return null;
  const index = currentId ? ids.indexOf(currentId) : -1;
  if (index < 0) return ids[0] ?? null;
  if (normalized === 'j') return ids[Math.min(ids.length - 1, index + 1)] ?? null;
  return ids[Math.max(0, index - 1)] ?? null;
}

/** 焦点在输入控件里，或按着 ⌘ / Ctrl / Alt 时，不处理列表快捷键。 */
export function shouldIgnoreKey(target: ListKeyTarget): boolean {
  if (!target) return false;
  if (target.metaKey || target.ctrlKey || target.altKey || target.shiftKey) return true;
  const tag = target.tagName?.toLowerCase() ?? '';
  if (tag === 'input' || tag === 'textarea' || tag === 'select') return true;
  return Boolean(target.isContentEditable);
}

type ListKeyOptions = {
  list: RefObject<HTMLElement | null>;
  ids: readonly string[];
  currentId: string | null;
  enabled?: boolean;
  onMove: (id: string) => void;
  onStatus: (group: 'want' | 'dropped' | 'in_use') => void;
  onCopy: () => void;
};

// 弹层内的方向键和斜杠也不能穿到列表。/ 搜索与项目操作共用这个边界。
export function ignoreListEvent(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229 ||
      !document.hasFocus() || document.visibilityState === 'hidden') return true;
  if (document.querySelector('dialog[open], [role="dialog"], [aria-modal="true"], .app-top-actions [aria-expanded="true"], #library-filters, .reading-menu')) return true;
  const element = event.target instanceof Element ? event.target : null;
  return shouldIgnoreKey({
    tagName: element?.tagName,
    isContentEditable: element instanceof HTMLElement && element.isContentEditable,
    metaKey: event.metaKey, ctrlKey: event.ctrlKey, altKey: event.altKey, shiftKey: event.shiftKey,
  });
}

// 行本身可能仍有高度，先与实际滚动区域相交，再验证可见区域没有被其他内容盖住。
function reachable(node: Element | null | undefined, viewport: Element) {
  if (!node) return false;
  const rect = node.getBoundingClientRect();
  const clip = viewport.getBoundingClientRect();
  const left = Math.max(0, rect.left, clip.left);
  const right = Math.min(innerWidth, rect.right, clip.right);
  const top = Math.max(0, rect.top, clip.top);
  const bottom = Math.min(innerHeight, rect.bottom, clip.bottom);
  if (right <= left || bottom <= top) return false;
  return node.contains(document.elementFromPoint((left + right) / 2, (top + bottom) / 2));
}

function hasVisibleTarget(list: HTMLElement | null, id: string) {
  if (!list) return false;
  const escaped = CSS.escape(id);
  const row = list.querySelector(`[data-repo-id="${escaped}"][aria-current=true]`);
  if (reachable(row, list)) return true;
  const section = list.closest('section');
  return !!section && reachable(section.querySelector(`[data-detail-repo-id="${escaped}"]`), section);
}

/** 监听 J/K 移动、T 想试、X 不要了、C 复制。输入框、模态弹窗和修饰键留给浏览器。 */
export function useListKeys(options: ListKeyOptions) {
  const optionsRef = useRef(options);
  optionsRef.current = options;

  useEffect(() => {
    if (options.enabled === false) return undefined;

    function onKeyDown(event: KeyboardEvent) {
      if (ignoreListEvent(event)) return;
      const current = optionsRef.current;
      const key = event.key.toLowerCase();
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || key === 'j' || key === 'k') {
        const next = nextSelection(current.ids, current.currentId, event.key);
        if (!next) return;
        event.preventDefault();
        current.onMove(next);
        window.requestAnimationFrame(() => {
          const escaped = typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(next) : next.replace(/"/g, '\\"');
          current.list.current?.querySelector(`[data-repo-id="${escaped}"]`)?.scrollIntoView?.({ block: 'nearest' });
        });
        return;
      }
      if (event.repeat || !current.currentId || !['t', 'u', 'x', 'c'].includes(key)) return;
      if (!hasVisibleTarget(current.list.current, current.currentId)) return;
      event.preventDefault();
      if (key === 'c') current.onCopy();
      else current.onStatus(key === 'u' ? 'in_use' : key === 't' ? 'want' : 'dropped');
    }

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [options.enabled]);
}
