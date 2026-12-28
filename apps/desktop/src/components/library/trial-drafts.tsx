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

const empty: readonly Draft[] = [];
function visible(stack: readonly Draft[], owner: object) {
  const draft = stack.at(-1);
  // 保存中的入口继续显示进度，其他入口可以基于自己的快照开始新编辑。
  return draft && (!draft.saving || draft.owner === owner) ? draft : null;
}

// 同一仓库按编辑顺序保留在途请求和失败原稿。换库、清空或切号后旧回执失效。
export function createTrialDrafts() {
  const rows = new Map<string, readonly Draft[]>();
  const listeners = new Set<() => void>();
  let sequence = 0;
  let active = true;
  const history = (scope: Scope) => rows.get(keyOf(scope)) ?? empty;
  function publish(scope: Scope, next: readonly Draft[]) {
    if (next.length) rows.set(keyOf(scope), next);
    else rows.delete(keyOf(scope));
    listeners.forEach(notify => notify());
  }
  const current = (draft: Draft) => active && history(draft.baseline).at(-1) === draft;
  return {
    connect() {
      active = true;
      return () => { active = false; rows.clear(); };
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    history,
    read(scope: Scope, owner: object) {
      return visible(history(scope), owner);
    },
    begin(baseline: TrialSnapshot, owner: object) {
      if (!active || this.read(baseline, owner)) return;
      publish(baseline, [...history(baseline), {
        baseline, generation: ++sequence, owner, note:baseline.note, tags:baseline.tags, tag:'', saving:false, error:'',
      }]);
    },
    edit(draft: Draft, fields: Partial<Pick<Draft, 'note' | 'tags' | 'tag' | 'error'>>) {
      if (draft.saving || !current(draft)) return;
      publish(draft.baseline, [...history(draft.baseline).slice(0,-1), {...draft, error:'', ...fields}]);
    },
    discard(draft: Draft) {
      if (!draft.saving && current(draft)) publish(draft.baseline, history(draft.baseline).slice(0,-1));
    },
    saving(draft: Draft, owner: object) {
      if (draft.saving || !current(draft)) return null;
      const receipt = {...draft, saving:true, owner, error:''};
      publish(draft.baseline, [...history(draft.baseline).slice(0,-1), receipt]);
      return (failure?: string) => {
        // 按提交时的对象定位，重试和迟到回执都只能结算各自的请求。
        const stack = history(draft.baseline);
        const index = stack.indexOf(receipt);
        if (!active || index < 0) return false;
        const next = stack.slice();
        if (failure) next[index] = {...draft, error:failure};
        else next.splice(index, 1);
        publish(draft.baseline, next);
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
  // 当前编辑不变时，旧稿的失败也必须唤起提醒。
  const stack = useSyncExternalStore(store.subscribe, () => store.history(scope));
  const draft = visible(stack, owner);
  return {store, draft, previousFailed:stack.some(item => item !== draft && !!item.error)};
}
