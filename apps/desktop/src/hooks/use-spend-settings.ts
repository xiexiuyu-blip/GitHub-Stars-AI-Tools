import { useEffect, useState, useSyncExternalStore } from 'react';
import { createSpendSettings } from '@/lib/spend-settings-state';

export function useSpendSettings() {
  const [session] = useState(createSpendSettings);
  const state = useSyncExternalStore(session.subscribe, session.getSnapshot, session.getSnapshot);
  useEffect(() => {
    void session.refresh();
    return session.detach;
  }, [session]);
  return [session, state] as const;
}
