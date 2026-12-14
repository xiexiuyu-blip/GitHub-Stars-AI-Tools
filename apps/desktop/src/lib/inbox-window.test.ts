import { describe, expect, it } from 'vitest';
import { InboxWrites } from './inbox-window';

describe('收集箱分页起点', () => {
  it('回执前暂停，行数相同也不能用旧页', async () => {
    const writes = new InboxWrites();
    const before = writes.revision;
    const commit = writes.begin('214');
    expect(writes.isWriting('214')).toBe(true);
    expect(writes.isWriting('215')).toBe(false);
    let ready = false;
    const next = writes.settled().then(() => { ready = true; });
    await Promise.resolve();
    expect(ready).toBe(false);
    expect(writes.canAppend(writes.revision, 100, 100, false)).toBe(false);
    commit();
    await next;
    expect(writes.isWriting('214')).toBe(false);
    expect(ready).toBe(true);
    expect(writes.canAppend(before, 100, 100, false)).toBe(false);
    expect(writes.canAppend(writes.revision, 99, 99, false)).toBe(true);
  });

  it('等待所有重叠写入，失败也释放', async () => {
    const writes = new InboxWrites();
    const a = writes.begin('214');
    const b = writes.begin('16');
    const next = writes.settled();
    b();
    expect(writes.canAppend(writes.revision, 0, 0, false)).toBe(false);
    a();
    await next;
    expect(writes.canAppend(writes.revision, 199, 200, false)).toBe(false);
    expect(writes.canAppend(writes.revision, 199, 199, true)).toBe(false);
    expect(writes.canAppend(writes.revision, 199, 199, false)).toBe(true);
  });
});
