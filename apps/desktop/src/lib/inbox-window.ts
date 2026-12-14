// 写入提交和界面收到回执之间，页面行数不能作为数据库的分页起点。
export class InboxWrites {
  private active = new Map<Promise<void>, string>();
  revision = 0;

  isWriting(id: string) {
    return Array.from(this.active.values()).includes(id);
  }

  begin(id: string) {
    this.revision++;
    let done!: () => void;
    const pending = new Promise<void>(resolve => { done = resolve; });
    this.active.set(pending, id);
    return () => {
      this.active.delete(pending);
      done();
    };
  }

  async settled() {
    while (this.active.size) await Promise.all(this.active.keys());
  }

  canAppend(revision: number, offset: number, currentLength: number, refreshing: boolean) {
    return !this.active.size && !refreshing && this.revision === revision && offset === currentLength;
  }
}
