import { useLayoutEffect, useMemo } from 'react';
import { useToast } from '@/components/kit';
import { setInboxStatus } from '@/lib/api';
import { createInboxStatusSession } from '@/lib/inbox-status-session';

export function useInboxSession(revision: number, accountId?: number) {
  const { show } = useToast();
  const session = useMemo(() => createInboxStatusSession(setInboxStatus, show), [revision, accountId, show]);
  useLayoutEffect(() => session.connect(), [session]);
  return session;
}
