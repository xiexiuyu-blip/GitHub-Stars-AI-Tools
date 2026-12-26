import { createContext, useContext, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { checkWithProgress } from '@/lib/trial-notice-wire';
import { createTrialNotice, type NoticeReply } from '@/lib/trial-notice';

type Controller = ReturnType<typeof createTrialNotice>;
type Context = {
  controller: Controller;
  state: ReturnType<Controller['getSnapshot']>;
  visit: number;
  openPanel: () => void;
  takeFocus: () => boolean;
};
const TrialNoticeContext = createContext<Context | null>(null);

export function TrialNoticeProvider({ children }: { children: ReactNode }) {
  const [controller] = useState(() => createTrialNotice({
    checkWithProgress,
    read: mode => invoke<NoticeReply>('macos_update_notice', { mode }),
    now: () => Date.now(),
    storage: {
      get length() { return window.localStorage.length; },
      key: i => window.localStorage.key(i),
      getItem: key => window.localStorage.getItem(key),
      setItem: (key, value) => window.localStorage.setItem(key, value),
    },
  }));
  const state = useSyncExternalStore(controller.subscribe, controller.getSnapshot, controller.getSnapshot);
  const [visit, setVisit] = useState(0);
  const focus = useRef(false);
  useEffect(() => {
    void controller.start();
    const foreground = () => { if (!document.hidden) void controller.foreground(); };
    window.addEventListener('focus', foreground);
    document.addEventListener('visibilitychange', foreground);
    return () => {
      window.removeEventListener('focus', foreground);
      document.removeEventListener('visibilitychange', foreground);
    };
  }, [controller]);
  return <TrialNoticeContext.Provider value={{ controller, state, visit,
    openPanel: () => { controller.view(); focus.current = true; setVisit(n => n + 1); },
    takeFocus: () => { const requested = focus.current; focus.current = false; return requested; },
  }}>{children}</TrialNoticeContext.Provider>;
}

export const useTrialNotice = () => useContext(TrialNoticeContext);
