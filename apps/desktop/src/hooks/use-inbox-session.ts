import { useLayoutEffect, useMemo } from 'react';
import { useToast } from '@/components/kit';
import { reconcileInboxRepository, setInboxStatus, starInboxRepository } from '@/lib/api';
import { createInboxStatusSession } from '@/lib/inbox-status-session';

export function useInboxSession(revision: number, accountId?: number) {
  const { show } = useToast();
  const session = useMemo(() => createInboxStatusSession(setInboxStatus, show,
    accountId != null && Number.isSafeInteger(accountId) && accountId > 0
      ? { accountId: String(accountId), star: starInboxRepository, reconcile: reconcileInboxRepository }
      : undefined), [revision, accountId, show]);
  useLayoutEffect(() => session.connect(), [session]);
  return session;
}
