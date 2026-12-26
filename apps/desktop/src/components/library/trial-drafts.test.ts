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

  it.each(['先取消后失败','先失败后取消'])('%s，保留失败原稿、标签和原有快照供下次重试', order => {
    const store = started();
    const first = store.read(initial, reading)!;
    const finish = store.saving(first, reading)!;
    const fresh = {...initial,note:'详情页读到的新版', tags:['别的标签']};
    store.begin(fresh, detail);
    if (order === '先失败后取消') {
      store.edit(store.read(fresh,detail)!, {note:'另一份草稿',tag:'另一笔输入'});
      const newer = store.read(fresh,detail)!;
      finish('原稿没能保存');
      expect(store.read(fresh,detail)).toBe(newer);
      expect(newer).toMatchObject({error:'',tag:'另一笔输入',baseline:fresh});
      store.discard(newer);
    } else {
      store.discard(store.read(fresh,detail)!);
      expect(store.read(fresh,detail)).toBeNull();
      finish('原稿没能保存');
    }
    const restored = store.read(initial,detail)!;
    expect(restored).toEqual({...first,error:'原稿没能保存'});
    expect(restored.baseline).toBe(initial);
    expect(store.read(initial,reading)).toBe(restored);
    store.saving(restored,detail)!();
    expect(store.read(initial,reading)).toBeNull();
  });

  it.each([true,false])('后开的稿件可以保存，旧请求先失败为 %s，成功回执只处理对应的一份', firstFails => {
    const store = started();
    const first = store.read(initial,reading)!;
    const finishFirst = store.saving(first,reading)!;
    store.begin(initial,detail);
    store.edit(store.read(initial,detail)!,{note:'后开的草稿'});
    if (firstFails) finishFirst('原稿没能保存');
    const second = store.read(initial,detail)!;
    expect(second).toMatchObject({note:'后开的草稿',error:''});
    const finishSecond = store.saving(second,detail)!;
    finishSecond();
    if (!firstFails) finishFirst('原稿没能保存');
    expect(store.read(initial,detail)).toEqual({...first,error:'原稿没能保存'});
  });

  it.each([true,false])('三份编辑按代次恢复，两个失败回执按发起顺序返回为 %s', inOrder => {
    const store = started();
    const first = store.read(initial,reading)!;
    const finishFirst = store.saving(first,reading)!;
    store.begin(initial,detail);
    store.edit(store.read(initial,detail)!, {note:'第二份'});
    const second = store.read(initial,detail)!;
    const finishSecond = store.saving(second,detail)!;
    store.begin(initial,reading);
    const last = store.read(initial,reading)!;
    if (inOrder) finishFirst('第一次失败');
    finishSecond('第二次失败');
    if (!inOrder) finishFirst('第一次失败');
    expect(store.read(initial,detail)).toBe(last);
    store.discard(last);
    const recovered = store.read(initial,detail)!;
    expect(recovered).toEqual({...second,error:'第二次失败'});
    store.discard(recovered);
    expect(store.read(initial,detail)).toEqual({...first,error:'第一次失败'});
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
