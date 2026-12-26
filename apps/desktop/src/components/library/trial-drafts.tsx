import { createContext, useContext, useLayoutEffect, useMemo, useSyncExternalStore, type ReactNode } from 'react';
import type { TrialSnapshot } from '@/lib/contracts';

type Scope = Pick<TrialSnapshot, 'accountId' | 'repoId' | 'connected'>;
type Draft = {
  baseline: TrialSnapshot;
  generation: number;
  owner: object;
  note: string;
  tags: string[];
  tag: string;
  saving: boolean;
  error: string;
};

const keyOf = (scope: Scope) => JSON.stringify([scope.accountId, scope.repoId, scope.connected]);

// 本次资料库和连接共用一个内存容器。换库、清空或切号时撤销旧容器，回执不再广播。
export function createTrialDrafts() {
  const rows = new Map<string, Draft>();
  const listeners = new Set<() => void>();
  let sequence = 0;
  let active = true;
  function publish(key: string, next: Draft | null) {
    if (next) rows.set(key, next);
    else rows.delete(key);
    listeners.forEach(notify => notify());
  }
  const current = (draft: Draft) => active && rows.get(keyOf(draft.baseline)) === draft;
  return {
    connect() {
      active = true;
      return () => { active = false; rows.clear(); };
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    read(scope: Scope, owner: object) {
      const row = rows.get(keyOf(scope));
      // 保存回执被阻塞时，其他入口可以基于自己的快照发起下一次编辑。
      return row && (!row.saving || row.owner === owner) ? row : null;
    },
    begin(baseline: TrialSnapshot, owner: object) {
      if (!active || this.read(baseline, owner)) return;
      publish(keyOf(baseline), {
        baseline, generation: ++sequence, owner, note:baseline.note, tags:baseline.tags, tag:'', saving:false, error:'',
      });
    },
    edit(draft: Draft, fields: Partial<Pick<Draft, 'note' | 'tags' | 'tag' | 'error'>>) {
      if (!draft.saving && current(draft)) publish(keyOf(draft.baseline), {...draft, error:'', ...fields});
    },
    discard(draft: Draft) {
      if (!draft.saving && current(draft)) publish(keyOf(draft.baseline), null);
    },
    saving(draft: Draft, owner: object) {
      if (draft.saving || !current(draft)) return null;
      const receipt = {...draft, saving:true, owner, error:''};
      publish(keyOf(draft.baseline), receipt);
      return (failure?: string) => {
        if (!active) return false;
        // 老请求仍可令资料库重读，但只有提交时的编辑代次可以结束或恢复这份草稿。
        if (current(receipt)) publish(keyOf(draft.baseline), failure ? {...draft, saving:false, error:failure} : null);
        return true;
      };
    },
  };
}

const Session = createContext<ReturnType<typeof createTrialDrafts> | null>(null);

export function TrialDraftProvider({ revision, account, connected, children }: {
  revision: number; account?: number; connected: boolean; children: ReactNode;
}) {
  const drafts = useMemo(createTrialDrafts, [revision, account, connected]);
  useLayoutEffect(() => drafts.connect(), [drafts]);
  return <Session.Provider value={drafts}>{children}</Session.Provider>;
}

export function useTrialDraft(scope: Scope, owner: object) {
  const store = useContext(Session);
  if (!store) throw new Error('无法读取本次试用草稿');
  const draft = useSyncExternalStore(store.subscribe, () => store.read(scope, owner));
  return {store, draft};
}
