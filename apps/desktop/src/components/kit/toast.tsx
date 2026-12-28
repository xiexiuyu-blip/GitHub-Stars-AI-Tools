import { createContext, ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '@/components/ui/icon';
import { Button } from './button';
import {
  dedupeToast,
  removeToast,
  toastDuration,
  TOAST_HOVER_GRACE_MS,
  type ToastInput,
  type ToastRecord,
} from './toast-state';

type ToastApi = {
  show: (input: ToastInput) => () => void;
};

const ToastContext = createContext<ToastApi | null>(null);
const ToastVisibility = createContext(false);
type DockPosition = 'page' | 'dialog';
type RegisterDock = (position: DockPosition, node: HTMLDivElement) => () => void;
const ToastDockRef = createContext<RegisterDock | null>(null);

export function ToastDock({ position = 'page' }: { position?: DockPosition }) {
  const register = useContext(ToastDockRef);
  const ref = useCallback((node: HTMLDivElement | null) => {
    if (node && register) return register(position, node);
  }, [position, register]);
  return (
    <div
      ref={ref}
      className={position === 'dialog'
        ? 'pointer-events-none absolute top-12 right-3 left-3 z-[70] empty:hidden'
        : 'max-h-[25dvh] shrink-0 overflow-auto overscroll-contain border-b border-border bg-background/95 px-3 py-1.5 empty:hidden'}
    />
  );
}

export const useToastVisible = () => useContext(ToastVisibility);

export function useToast(): ToastApi {
  const api = useContext(ToastContext);
  if (!api) throw new Error('提示条还没挂上');
  return api;
}

export function ToastProvider(props: { children: ReactNode }) {
  // 抽屉上还可以打开阅读窗。只移动同一组提示，关闭某一层时只注销它自己的节点。
  const [dialogs, setDialogs] = useState<HTMLDivElement[]>([]);
  const [pageDock, setPageDock] = useState<HTMLDivElement | null>(null);
  const register = useCallback<RegisterDock>((position, node) => {
    if (position === 'page') {
      setPageDock(node);
      return () => setPageDock(current => current === node ? null : current);
    }
    setDialogs(current => [...current, node]);
    return () => setDialogs(current => current.filter(item => item !== node));
  }, []);
  const dialogDock = dialogs.at(-1);
  const dock = dialogDock ?? pageDock;
  const [items, setItems] = useState<ToastRecord[]>([]);
  const itemsRef = useRef<ToastRecord[]>([]);
  const timersRef = useRef(new Map<string, number>());

  const dismiss = useCallback((id: string) => {
    const timer = timersRef.current.get(id);
    if (timer != null) window.clearTimeout(timer);
    timersRef.current.delete(id);
    const next = removeToast(itemsRef.current, id);
    itemsRef.current = next;
    setItems(next);
  }, []);

  const show = useCallback((input: ToastInput) => {
    const id = `toast-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
    const record: ToastRecord = { ...input, id };
    const { next, matchedId } = dedupeToast(itemsRef.current, record);
    const activeId = matchedId ?? id;
    const keep = new Set(next.map((item) => item.id));
    for (const item of itemsRef.current) {
      if (keep.has(item.id) && item.id !== activeId) continue;
      const timer = timersRef.current.get(item.id);
      if (timer != null) window.clearTimeout(timer);
      timersRef.current.delete(item.id);
    }
    itemsRef.current = next;
    setItems(next);

    const duration = toastDuration(input);
    if (duration > 0 && keep.has(activeId)) {
      const timer = window.setTimeout(() => dismiss(activeId), duration);
      timersRef.current.set(activeId, timer);
    }
    return () => { if (itemsRef.current.some(item => item.id === activeId)) dismiss(activeId); };
  }, [dismiss]);

  // 鼠标放上去就暂停计时，移开后再留一小会儿
  const pause = useCallback((id: string) => {
    const timer = timersRef.current.get(id);
    if (timer != null) window.clearTimeout(timer);
    timersRef.current.delete(id);
  }, []);
  const resume = useCallback((id: string) => {
    if (timersRef.current.has(id)) return;
    timersRef.current.set(id, window.setTimeout(() => dismiss(id), TOAST_HOVER_GRACE_MS));
  }, [dismiss]);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      for (const timer of timers.values()) window.clearTimeout(timer);
      timers.clear();
    };
  }, []);

  const api = useMemo(() => ({ show }), [show]);
  // 非阻塞右上角悬浮：同屏最多显示 1 条纯告知提示 + 全部带操作/撤销按钮的提示，避免挤缩主内容区也不吞掉撤销入口
  const isActionable = (item: ToastRecord) => Boolean(item.undo || item.actions?.length);
  const primary = items.filter(item => !isActionable(item)).slice(-1);
  const actionItems = items.filter(isActionable);
  const visibleItems = [...primary, ...actionItems];
  const rack = visibleItems.length > 0 && (
      <div className={dock
        ? dialogDock
          ? 'pointer-events-none flex flex-col items-end gap-1.5 max-[900px]:items-stretch'
          : 'flex flex-wrap items-center justify-end gap-1.5'
        : 'pointer-events-none fixed top-[54px] right-4 z-[70] flex w-max max-w-[min(420px,calc(100vw-1.5rem))] flex-col items-end gap-1.5 max-[900px]:right-3 max-[900px]:left-3 max-[900px]:w-auto max-[900px]:items-stretch'}>
        {visibleItems.map((item) => {
          const iconName = item.tone === 'error' ? 'error' : item.tone === 'warning' ? 'warning' : item.tone === 'info' ? 'info' : 'check_circle';
          const iconTone = item.tone === 'error' ? 'text-error' : item.tone === 'warning' ? 'text-warning' : 'text-accent-foreground';
          const borderTone = item.tone === 'error' ? 'border-error/40' : item.tone === 'warning' ? 'border-warning/40' : 'border-border';
          return (
            <div
              key={item.id}
              role="status"
              data-tone={item.tone ?? 'success'}
              className={`pointer-events-auto flex max-w-full items-center gap-2 rounded-lg border bg-card py-1.5 pr-2 pl-2.5 text-xs text-foreground shadow-sm ${borderTone}`}
              onMouseEnter={() => pause(item.id)}
              onMouseLeave={() => resume(item.id)}
            >
              <Icon name={iconName} size={17} className={`shrink-0 ${iconTone}`} />
              <div className="min-w-0 flex-1 wrap-anywhere">
                {item.title}
                {item.sub ? <span className="ml-1.5 text-xs text-on-surface-variant">{item.sub}</span> : null}
              </div>
              {item.count && item.count > 1 ? (
                <span className="shrink-0 rounded-full bg-surface-container px-1.5 py-0.5 text-[11px] font-medium text-on-surface-variant tabular-nums">
                  ×{item.count}
                </span>
              ) : null}
              {item.actions?.map((action) => (
                <Button
                  key={action.label}
                  variant="text"
                  size="sm"
                  onClick={() => {
                    action.onClick();
                    dismiss(item.id);
                  }}
                >
                  {action.label}
                </Button>
              ))}
              <button
                type="button"
                aria-label="关闭提示"
                className="grid size-6 shrink-0 place-items-center rounded text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
                onClick={() => dismiss(item.id)}
              >
                <Icon name="close" size={14} />
              </button>
            </div>
          );
        })}
      </div>
  );
  return (
    <ToastContext.Provider value={api}>
      <ToastDockRef.Provider value={register}>
        <ToastVisibility.Provider value={items.length > 0}>{props.children}</ToastVisibility.Provider>
      </ToastDockRef.Provider>
      {dock ? createPortal(rack, dock) : rack}
    </ToastContext.Provider>
  );
}
