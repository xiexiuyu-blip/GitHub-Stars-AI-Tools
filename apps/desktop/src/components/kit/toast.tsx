import { createContext, ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '@/components/ui/icon';
import { Button } from './button';
import {
  pushToast,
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
const ToastDockRef = createContext<Record<DockPosition, (node: HTMLDivElement | null) => void> | null>(null);

export function ToastDock({ position = 'page' }: { position?: DockPosition }) {
  const ref = useContext(ToastDockRef)?.[position];
  return <div ref={ref} className="max-h-[30vh] shrink-0 overflow-y-auto empty:hidden" />;
}

export const useToastVisible = () => useContext(ToastVisibility);

export function useToast(): ToastApi {
  const api = useContext(ToastContext);
  if (!api) throw new Error('提示条还没挂上');
  return api;
}

export function ToastProvider(props: { children: ReactNode }) {
  const [pageDock, setPageDock] = useState<HTMLDivElement | null>(null);
  const [dialogDock, setDialogDock] = useState<HTMLDivElement | null>(null);
  const dockRefs = useMemo(() => ({ page: setPageDock, dialog: setDialogDock }), []);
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
    const next = pushToast(itemsRef.current, record);
    const keep = new Set(next.map((item) => item.id));
    for (const item of itemsRef.current) {
      if (keep.has(item.id)) continue;
      const timer = timersRef.current.get(item.id);
      if (timer != null) window.clearTimeout(timer);
      timersRef.current.delete(item.id);
    }
    itemsRef.current = next;
    setItems(next);

    const duration = toastDuration(input);
    if (duration > 0 && keep.has(id)) {
      const timer = window.setTimeout(() => dismiss(id), duration);
      timersRef.current.set(id, timer);
    }
    return () => { if (itemsRef.current.some(item => item.id === id)) dismiss(id); };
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
  const rack = items.length > 0 && (
      <div className={dock
        ? 'flex flex-col items-center gap-1 border-t border-border bg-surface-container-low p-1'
        : 'pointer-events-none fixed bottom-6 left-1/2 z-[70] flex w-max max-w-[calc(100vw-2rem)] -translate-x-1/2 flex-col items-center gap-2'}>
        {[...items.filter(item => !item.undo), ...items.filter(item => item.undo)].map((item) => (
          <div
            key={item.id}
            role="status"
            className="pointer-events-auto flex max-w-full items-center gap-2.5 rounded-lg bg-card py-2.5 pr-2.5 pl-3.5 text-sm text-foreground shadow-lg"
            onMouseEnter={() => pause(item.id)}
            onMouseLeave={() => resume(item.id)}
          >
            <Icon name="check_circle" size={18} className="shrink-0 text-accent-foreground" />
            <div className="min-w-0 wrap-anywhere">
              {item.title}
              {item.sub ? <span className="ml-1.5 text-xs text-on-surface-variant">{item.sub}</span> : null}
            </div>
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
          </div>
        ))}
      </div>
  );
  return (
    <ToastContext.Provider value={api}>
      <ToastDockRef.Provider value={dockRefs}>
        <ToastVisibility.Provider value={items.length > 0}>{props.children}</ToastVisibility.Provider>
      </ToastDockRef.Provider>
      {dock ? createPortal(rack, dock) : rack}
    </ToastContext.Provider>
  );
}
