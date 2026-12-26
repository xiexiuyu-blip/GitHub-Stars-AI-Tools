import { describe, expect, it } from 'vitest';
import { createTrialDrafts } from './trial-drafts';

const initial = {accountId:'1', repoId:'repo', connected:true, note:'原笔记', tags:['已有']};
const detail = {};
const reading = {};

function started() {
  const store = createTrialDrafts();
  store.begin(initial, reading);
  const draft = store.read(initial, reading)!;
  store.edit(draft, {note:'新笔记', tags:['想试'], tag:'待添加'});
  return store;
}

describe('试用草稿的归属和并发', () => {
  it('本次连接的多个入口共享同一草稿，保留起始快照和未添加输入', () => {
    const store = started();
    const edited = store.read(initial, detail)!;
    expect(edited).toBe(store.read(initial, reading));
    expect(edited).toMatchObject({baseline:initial, note:'新笔记', tags:['想试'], tag:'待添加'});
    expect(store.read({...initial,connected:false}, detail)).toBeNull();
    expect(store.read({...initial,accountId:'2'}, detail)).toBeNull();
    expect(store.read({...initial,repoId:'other'}, detail)).toBeNull();
    const changed = {...initial,note:'已由另一窗口更新'};
    store.begin(changed, detail);
    expect(store.read(changed, detail)?.baseline).toBe(initial);
    store.discard(edited);
    expect(store.read(initial, reading)).toBeNull();
  });

  it.each([undefined,'保存失败'])('旧回执 %s 不得覆盖同一条目的后开草稿', error => {
    const store = started();
    const old = store.read(initial, reading)!;
    const done = store.saving(old, reading)!;
    expect(store.saving(old, reading)).toBeNull();
    expect(store.read(initial, detail)).toBeNull();
    const newer = {...initial,note:'新起点'};
    store.begin(newer, detail);
    const draft = store.read(newer,detail)!;
    expect(draft.generation).toBeGreaterThan(old.generation);
    store.edit(draft, {note:'新的输入'});
    expect(done(error)).toBe(true);
    store.discard(old);
    expect(store.read(newer,detail)).toMatchObject({baseline:newer,note:'新的输入',error:''});
  });

  it('失败恢复同一份草稿，可重试一次成功', () => {
    const store = started();
    const draft = store.read(initial, reading)!;
    store.saving(draft, reading)!('写入失败');
    const retry = store.read(initial, detail)!;
    expect(retry).toMatchObject({...draft,error:'写入失败'});
    store.saving(retry, detail)!();
    expect(store.read(initial, reading)).toBeNull();
  });

  it('换库、清库或切号后，原进程回执不通知新视图且不能恢复旧草稿', () => {
    const old = started();
    const disconnect = old.connect();
    const receipt = old.saving(old.read(initial, reading)!, reading)!;
    disconnect();
    const next = started();
    expect(receipt('旧请求失败')).toBe(false);
    old.begin(initial, detail);
    expect(old.read(initial, reading)).toBeNull();
    expect(next.read(initial, detail)?.note).toBe('新笔记');
  });
});
