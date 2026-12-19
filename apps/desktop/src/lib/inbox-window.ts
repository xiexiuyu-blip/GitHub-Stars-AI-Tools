import type { RepositoryOperation } from './inbox-repository-action';

export type InboxActivity = 'status' | RepositoryOperation;

// 写入提交和界面收到回执之间，页面行数不能作为数据库的分页起点。
export class InboxWrites {
  private active = new Map<Promise<void>, { id: string; activity: InboxActivity }>();
  private observers = new Map<string, Set<() => void>>();
  revision = 0;

  activity(id: string) {
    for (const entry of this.active.values()) if (entry.id === id) return entry.activity;
    return null;
  }

  isWriting(id: string) {
    return this.activity(id) !== null;
  }

  watch(id: string, notify: () => void) {
    const listeners = this.observers.get(id) ?? new Set<() => void>();
    this.observers.set(id, listeners);
    listeners.add(notify);
    return () => {
      listeners.delete(notify);
      if (!listeners.size) this.observers.delete(id);
    };
  }

  begin(id: string, activity: InboxActivity = 'status') {
    this.revision++;
    let done!: () => void;
    const pending = new Promise<void>(resolve => { done = resolve; });
    this.active.set(pending, { id, activity });
    this.observers.get(id)?.forEach(notify => notify());
    return () => {
      this.active.delete(pending);
      done();
      this.observers.get(id)?.forEach(notify => notify());
    };
  }

  async settled() {
    while (this.active.size) await Promise.all(this.active.keys());
  }

  canAppend(revision: number, offset: number, currentLength: number, refreshing: boolean) {
    return !this.active.size && !refreshing && this.revision === revision && offset === currentLength;
  }
}
