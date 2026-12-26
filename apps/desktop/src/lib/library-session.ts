import { withInitial, type LibraryPreset, type LibraryUiState } from '@/lib/library-filters';

/**
 * 资料库会话内状态快照：切去发现/找方案/设置再回来时，保持当前筛选、搜索词、选中项和滚动位置。
 * 只保存在内存里，应用关闭即清空。
 */
export type LibrarySessionSnapshot = {
  accountId?: number;
  revision?: number;
  range: number;
  origin?: LibrarySessionSnapshot;
  targetId?: string;
  anchor?: { id: string; offset: number } | null;
  detailOpen: boolean;
  ui: LibraryUiState;
  keywordDraft: string;
  selectedId: string | null;
  scrollTop: number;
  cardStateTouched: boolean;
};

let currentSession: LibrarySessionSnapshot | null = null;
let readPosition: (() => Pick<LibrarySessionSnapshot, 'scrollTop' | 'anchor'>) | undefined;

export function saveLibrarySession(snapshot: LibrarySessionSnapshot | null, position?: typeof readPosition): void {
  currentSession = snapshot && { ...snapshot, ui: { ...snapshot.ui } };
  readPosition = position;
}

/** 进命令面板后仍可能滚动。跳转即将发生时再采样，不在每帧遍历列表。 */
export function captureLibrarySession(accountId?: number, revision?: number) {
  const saved = loadLibrarySession(false, accountId, revision);
  return saved && readPosition ? { ...saved, ...readPosition() } : saved;
}

/** 若带着初始筛选条件从别的页面跳进来，忽略历史会话；常规切回才恢复。 */
export function loadLibrarySession(hasInitialOverride: boolean, accountId?: number, revision?: number): LibrarySessionSnapshot | null {
  return hasInitialOverride || currentSession?.accountId !== accountId || currentSession?.revision !== revision ? null : currentSession;
}

export type LibraryEntry = {
  fromInbox?: boolean;
  view: LibrarySessionSnapshot;
  targetId?: string;
  origin?: LibrarySessionSnapshot;
};

export function initialView(accountId?: number, revision?: number, preset?: LibraryPreset): LibrarySessionSnapshot {
  return {
    accountId, revision, ui: withInitial('', null, preset), keywordDraft: '',
    selectedId: null, scrollTop: 0, range: 0, detailOpen: false, cardStateTouched: false,
  };
}

export function inboxLibraryEntry(accountId: number, revision: number, repositoryId: string): LibraryEntry {
  return { view: initialView(accountId, revision), targetId: repositoryId, fromInbox: true };
}

/** 明确选中时临时解除原筛选。普通回车仍是在当前范围搜词。 */
export function searchEntry(
  current: LibrarySessionSnapshot, keyword: string, targetId?: string, origin?: LibrarySessionSnapshot,
): LibraryEntry {
  const view = initialView(current.accountId, current.revision);
  view.keywordDraft = keyword;
  if (targetId) {
    view.ui.keyword = keyword;
    return { view, targetId, origin: origin ?? current };
  }
  view.ui = { ...current.ui, keyword };
  view.cardStateTouched = current.cardStateTouched;
  return { view };
}
