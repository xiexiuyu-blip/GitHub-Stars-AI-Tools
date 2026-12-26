import { afterEach, describe, expect, it } from 'vitest';
import { withInitial } from './library-filters';
import { captureLibrarySession, inboxLibraryEntry, loadLibrarySession, saveLibrarySession, searchEntry, type LibrarySessionSnapshot } from './library-session';

function snapshot(overrides: Partial<LibrarySessionSnapshot> = {}): LibrarySessionSnapshot {
  const ui = withInitial('', null, null);
  return {
    ui: { ...ui, keyword: 'agent', reading: 'want' },
    keywordDraft: 'agent',
    selectedId: 'repo-42',
    scrollTop: 360,
    range: 160,
    detailOpen: true,
    cardStateTouched: true,
    ...overrides,
  };
}

describe('library-session', () => {
  afterEach(() => {
    saveLibrarySession(null);
  });

  it('无初始覆盖条件时可保存并恢复筛选、选中项和滚动位置', () => {
    expect(loadLibrarySession(false)).toBeNull();
    const saved = snapshot();
    saveLibrarySession(saved);
    expect(loadLibrarySession(false)).toEqual(saved);
  });

  it('切换账号不恢复前一个账号的搜索、选择和滚动', () => {
    const saved = snapshot({ accountId: 1 });
    saveLibrarySession(saved);
    expect(loadLibrarySession(false, 2)).toBeNull();
    expect(loadLibrarySession(false)).toBeNull();
    expect(loadLibrarySession(false, 1)).toEqual(saved);
  });

  it('从外页带着初始筛选/关键词进入时忽略历史会话', () => {
    saveLibrarySession(snapshot());
    expect(loadLibrarySession(true)).toBeNull();
    expect(loadLibrarySession(false)?.selectedId).toBe('repo-42');
  });
});

describe('资料库跳转', () => {
  it('从收集箱按本机 ID 临时定位，不复用或覆盖普通资料库搜索', () => {
    const previous = snapshot({ accountId: 1, revision: 42 });
    saveLibrarySession(previous);
    const entry = inboxLibraryEntry(1, 42, '1:65001');
    expect(entry).toMatchObject({
      fromInbox: true, targetId: '1:65001',
      view: { accountId: 1, revision: 42, ui: { keyword: '', reading: null, cardState: 'all' } },
    });
    expect(loadLibrarySession(false, 1, 42)).toEqual(previous);
    saveLibrarySession(null);
  });
  it('按 ID 打开时允许同名再次跳转，只保留最初的筛选、排序和浏览位置', () => {
    const saved = snapshot();
    saved.ui.sort = 'stars';
    const first = searchEntry(saved, 'fox/app', 'a');
    const next = searchEntry(first.view, 'fox/app', 'b', first.origin);
    expect(first.targetId).toBe('a');
    expect(next.targetId).toBe('b');
    expect(next.view.ui.reading).toBeNull();
    expect(next.origin).toEqual(snapshot({ ui: { ...saved.ui, sort: 'stars' } }));
    expect(searchEntry(saved, '关键词')).toMatchObject({
      view: { ui: { reading: 'want', sort: 'stars', keyword: '关键词' }, selectedId: null, scrollTop: 0 },
    });
  });
  it('同一个账号重新连接也不继承旧快照', () => {
    saveLibrarySession(snapshot({ accountId: 2, revision: 1 }));
    expect(loadLibrarySession(false, 2, 2)).toBeNull();
    saveLibrarySession(null);
  });
});

it('在跳转当下保存可见行，不把旧页面的滚动写到另一个账号', () => {
  const read = () => ({ scrollTop: 824, anchor: { id: 'repo-38', offset: -12 } });
  const original = snapshot({ accountId: 1, revision: 2 });
  saveLibrarySession(original, read);
  expect(captureLibrarySession(1, 2)).toEqual({ ...original, ...read() });
  expect(captureLibrarySession(1, 3)).toBeNull();
  expect(captureLibrarySession(2, 2)).toBeNull();
  saveLibrarySession(null);
  expect(captureLibrarySession()).toBeNull();
});

it('会话保留显式收藏时间、展开页与选区，后续改词不会覆盖原快照',()=>{
  const view=snapshot();
  view.ui.sort='starred';
  saveLibrarySession(view);
  view.ui.sort='auto';
  const loaded=loadLibrarySession(false)!;
  expect(loaded).toMatchObject({range:160,selectedId:'repo-42',ui:{sort:'starred'}});
  expect(searchEntry(loaded,'抠图').view.ui.sort).toBe('starred');
});
