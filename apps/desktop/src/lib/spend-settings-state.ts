import { parseOnDemandBudget } from './ai-spend-view';
import type { AiSpendSnapshot } from './ai-spend';
import { describeInvokeError, getAiSpendSnapshot, setAiOnDemandBudget, setAllPaidAiPaused } from './api';

export type SpendSettingsState = {
  snapshot: AiSpendSnapshot | null;
  pendingBudget: number | null;
  saving: 'budget' | 'pause' | null;
  error: string | null;
};
const initial: SpendSettingsState = { snapshot: null, pendingBudget: null, saving: null, error: null };

export function createSpendSettings() {
  let state = initial;
  let revision = 0;
  let refreshAfterSave = false;
  const listeners = new Set<() => void>();

  function publish(patch: Partial<SpendSettingsState>) {
    state = { ...state, ...patch };
    for (const notify of listeners) notify();
  }

  async function refresh(): Promise<AiSpendSnapshot | null> {
    if (state.saving) { refreshAfterSave = true; return null; }
    const ticket = ++revision;
    try {
      const snapshot = await getAiSpendSnapshot();
      if (ticket !== revision) return null;
      publish({ snapshot, error: null, pendingBudget: state.pendingBudget === snapshot.onDemandLimit ? null : state.pendingBudget });
      return snapshot;
    } catch (e) {
      if (ticket === revision) publish({ snapshot: null, error: describeInvokeError(e) });
      return null;
    }
  }

  async function save(kind: 'budget' | 'pause', write: () => Promise<AiSpendSnapshot>): Promise<boolean> {
    if (state.saving || !state.snapshot) return false;
    const ticket = ++revision;
    publish({ saving: kind, error: null });
    try {
      const snapshot = await write();
      if (ticket !== revision) return false;
      publish({ snapshot, saving: null, pendingBudget: kind === 'budget' ? null : state.pendingBudget });
      return true;
    } catch (e) {
      if (ticket === revision) {
        refreshAfterSave = false;
        publish({ snapshot: null, saving: null, error: describeInvokeError(e) });
      }
      return false;
    } finally {
      if (ticket === revision && refreshAfterSave) {
        refreshAfterSave = false;
        void refresh();
      }
    }
  }

  return {
    getSnapshot: () => state,
    subscribe(notify: () => void) { listeners.add(notify); return () => { listeners.delete(notify); }; },
    refresh,
    invalidate(reason: unknown) {
      revision++;
      refreshAfterSave = false;
      publish({ snapshot: null, saving: null, error: describeInvokeError(reason) });
    },
    detach() { revision++; state = initial; refreshAfterSave = false; },
    cancelBudget() { if (!state.saving && state.pendingBudget !== null) publish({ pendingBudget: null }); },
    async chooseBudget(tokens: number) {
      if (!state.snapshot || state.saving) return false;
      const checked = parseOnDemandBudget(String(tokens));
      if (typeof checked === 'string') { publish({ pendingBudget: null, error: checked }); return false; }
      if (tokens === state.snapshot.onDemandLimit) { publish({ pendingBudget: null }); return false; }
      if (tokens === 0) { publish({ pendingBudget: null }); return save('budget', () => setAiOnDemandBudget(0)); }
      publish({ pendingBudget: tokens, error: null });
      return false;
    },
    async confirmBudget() {
      const n = state.pendingBudget;
      return n !== null && save('budget', () => setAiOnDemandBudget(n));
    },
    async setPaused(paused: boolean) {
      if (paused === state.snapshot?.pauseAllPaidAi) return false;
      return save('pause', () => setAllPaidAiPaused(paused));
    },
  };
}

export type SpendSettingsSession = ReturnType<typeof createSpendSettings>;
