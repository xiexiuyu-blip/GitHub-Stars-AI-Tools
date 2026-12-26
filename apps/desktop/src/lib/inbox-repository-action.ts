import type { InboxFilter } from './capture-view';
import type { InboxItem, InboxStarResult } from './contracts';

export type RepositoryOperation = 'star' | 'reconcile';
type State = 'fresh' | 'known' | 'conflict' | 'pending' | 'partial' | 'imported' | 'unstarred' | 'failed';
export type RepositoryView = {
  state: State;
  fullName: string;
  operation: RepositoryOperation | null;
  repositoryId: string | null;
  message: string;
  detail?: string | null;
  error: string | null;
};
export type RepositoryReceipt = {
  id: string;
  filter: InboxFilter;
  operation: RepositoryOperation;
  rejected: boolean;
  needsRead: boolean;
  view: RepositoryView;
};

// 与 capture.rs 的 GitHub 非用户路径一致。头像用的 githubFullName 接受子路径，不能用于决定写入。
const RESERVED = new Set(('about account apps blog codespaces collections contact copilot customer-stories discussions enterprise explore ' +
  'features git-guides issues join login logout marketplace new notifications orgs organizations password_reset pricing ' +
  'pulls readme resources search security sessions settings signup sitemap solutions sponsors stars topics').split(' '));

function repositoryName(item: InboxItem) {
  if (item.itemType !== 'github_repository') return null;
  const match = /^https:\/\/github\.com\/([\w.-]+)\/([\w.-]+)\/?$/i.exec(item.normalizedUrl);
  if (!match || RESERVED.has(match[1].toLowerCase()) ||
      match.slice(1).some(part => part === '.' || part === '..')) return null;
  // 旧投递有时把教程的规范化地址收短了；不能据此将原始子路径当成项目首页。
  if (item.originalUrl !== item.normalizedUrl && /^https?:\/\/(?:www\.)?github\.com\//i.test(item.originalUrl)) {
    try {
      const original = new URL(item.originalUrl);
      if (original.pathname.split('/').filter(Boolean).length !== 2 || original.username || original.password) return null;
    } catch { return null; }
  }
  return item.boundFullName && /^[\w.-]+\/[\w.-]+$/.test(item.boundFullName)
    ? item.boundFullName : match[1] + '/' + match[2];
}

/** 只回显简短的中文原因；未知技术错误可能含地址、路径、请求头或凭据。 */
export function repositoryError(reason: unknown, fallback = '操作没有完成，请检查账号和网络后重试。'): string {
  const message = (typeof reason === 'string' ? reason : reason instanceof Error ? reason.message : '').trim();
  if (!message || message.length > 160) return fallback;
  const prose = message.replace(/GitHub|Star|ID/gi, '');
  return /^[\p{Script=Han} ，。；：、！？（）「」〈〉…]+$/u.test(prose) ? message : fallback;
}

function candidateLabel(id: unknown) {
  if (typeof id !== 'string' || !/^[1-9][0-9]{0,19}$/.test(id) || (id.length === 20 && id > '18446744073709551615')) return null;
  return `本机匹配到同名项目（GitHub ID ${id}）`;
}

function starredSinceCancellation(item: InboxItem) {
  return item.starImportState === 'unstarred' && item.githubStarred === true;
}

function hasDetailBinding(item: InboxItem, fullName: string) {
  return item.candidateGithubId === undefined && (item.starImportState === 'imported' || item.boundFullName === fullName);
}

function projected(item: InboxItem, fullName: string): RepositoryView {
  const base = { fullName, error: item.starImportError ? repositoryError(item.starImportError) : null };
  if (item.identityConflict === true) {
    return { ...base, state: 'conflict', operation: null, repositoryId: null, message: '这个链接可能已指向另一个 GitHub 项目，请先核对是不是原来的工具。' };
  }
  const starredAgain = starredSinceCancellation(item);
  // 列表的本机 ID 也可能来自候选匹配。重新收藏不等于已关联此收集条目。
  if (starredAgain && item.repositoryId && item.retainedLocally === true && hasDetailBinding(item, fullName)) {
    return { ...base, state: 'imported', operation: null, repositoryId: item.repositoryId, message: 'GitHub 上已收藏，已进资料库。' };
  }
  const state = starredAgain ? null : item.starImportState;
  if (state === 'unstarred' || (state === 'imported' && item.githubStarred === false)) {
    return { ...base, state: 'unstarred', operation: 'star', repositoryId: item.retainedLocally ? item.repositoryId : null,
      message: 'GitHub 上未收藏。' + (item.retainedLocally ? '本机仍保留这个工具。' : '本机没有保留这个工具。') };
  }
  if (state === 'imported') {
    return { ...base, state, operation: null, repositoryId: item.repositoryId,
      message: item.repositoryId ? '已进资料库。' : '已入库，但还没有读到本机位置。请刷新收集箱。' };
  }
  if (state === 'follow_up' || state === 'starred_pending_sync') {
    return { ...base, state: 'partial', operation: 'reconcile', repositoryId: null, message: '已在 GitHub 收藏，本机还没同步。' };
  }
  if (!state && item.candidateGithubId !== undefined) {
    const label = candidateLabel(item.candidateGithubId);
    return { ...base, state: 'known', operation: label ? 'reconcile' : null, repositoryId: null,
      detail: label,
      message: label ? '资料库已有同名项目，请确认是要关联的项目后再补本机同步，不会再次 Star。' : '本机身份无法核实，请先刷新。' };
  }
  if (state === 'pending' || (item.repositoryId && !item.githubStarred)) {
    return { ...base, state: 'pending', operation: 'reconcile', repositoryId: null, message: '上次收藏结果待核对，不会再次 Star。' };
  }
  if (item.githubStarred) {
    return { ...base, state: 'known', operation: 'reconcile', repositoryId: null, message: '已在 GitHub 收藏，可以补本机同步。' };
  }
  return { ...base, state: 'fresh', operation: 'star', repositoryId: null, message: '' };
}

// 行内和筛选外回执共用详情资格，不让旧回执把不可靠的本机 ID 带回归档项。
function archiveSafeDetail(item: InboxItem, listed: RepositoryView, view: RepositoryView): RepositoryView {
  if (item.status !== 'archived' || !view.repositoryId) return view;
  return hasDetailBinding(item, listed.fullName) && view.repositoryId === listed.repositoryId
    ? view : { ...view, repositoryId: null };
}

export function repositoryView(item: InboxItem, receipt?: RepositoryReceipt): RepositoryView | null {
  const name = repositoryName(item);
  if (!name) return null;
  const listed = projected(item, name);
  if (listed.state === 'conflict') return listed;
  const view = receipt?.id === item.id ? receipt.view : listed;
  if (item.status !== 'archived') return view;
  const label = view.state === 'known' ? candidateLabel(item.candidateGithubId) : null;
  return { ...archiveSafeDetail(item, listed, view), operation: null, detail: label, message: label ? '已归档。资料库已有同名项目，尚未关联。' : '已归档。' };
}

/** 命令拒绝不是成功；结果内带错误时也只保留已经确认的事实。 */
export function repositoryOutcome(
  item: InboxItem, operation: RepositoryOperation, result: InboxStarResult | null, rejection?: unknown, filter: InboxFilter = 'pending',
): RepositoryReceipt {
  const original = repositoryView(item);
  if (!original) throw new Error('请选择有效的 GitHub 项目首页。');
  const fullName = result?.fullName && /^[\w.-]+\/[\w.-]+$/.test(result.fullName) ? result.fullName : original.fullName;
  let view: RepositoryView;
  if (!result) {
    view = { ...original, fullName, operation: 'reconcile', message: '请求未完成，正在核对本机记录。',
      error: repositoryError(rejection) };
  } else if (result.status === 'failed' || result.error && result.status !== 'starred_pending_sync') {
    const partial = result.githubStarred;
    view = { fullName, state: partial ? 'partial' : 'failed', operation: partial ? 'reconcile' : operation, repositoryId: null,
      message: partial ? '已在 GitHub 收藏，本机还没同步。' : operation === 'reconcile' ? '还没核对成功，不会重新 Star。' : '这次收藏没有完成。',
      error: repositoryError(result.error) };
  } else {
    view = projected({ ...item, repositoryId: result.repositoryId, githubStarred: result.githubStarred,
      retainedLocally: result.retainedLocally, starImportState: result.status, starImportError: result.error ?? '' }, fullName);
  }
  return { id: item.id, filter, operation, rejected: !result, needsRead: true, view };
}

/** 此窗口已在操作后重读；按持久事实决定动作，错误仅作为恢复提示。 */
export function observeRepositoryReceipt(receipt: RepositoryReceipt, item: InboxItem): RepositoryReceipt | null {
  const name = repositoryName(item);
  if (!name) return null;
  const prior = receipt.view;
  const listedFirst = item.identityConflict === true || prior.state === 'conflict' ||
    item.starImportState === 'pending' || starredSinceCancellation(item);
  const actual = projected(item, listedFirst || item.boundFullName === name ? name : prior.fullName || name);
  let view = prior;
  const checking = prior.state === 'partial' || (receipt.operation === 'reconcile' && prior.operation === 'reconcile' &&
    (receipt.rejected || prior.state === 'failed'));
  const resolvedPending = !receipt.needsRead && prior.state === 'pending' && item.githubStarred === false;
  if (listedFirst) {
    view = actual.state === 'pending' ? { ...actual, error: actual.error ?? prior.error } : actual;
  } else if (actual.state === 'imported' || actual.state === 'partial' || (actual.state === 'unstarred' && (!checking || resolvedPending))) {
    view = { ...actual, error: actual.state === prior.state ? prior.error ?? actual.error : actual.error };
  } else if (receipt.rejected || prior.state === 'failed') {
    const operation = checking && actual.operation === 'star' ? 'reconcile' : actual.operation;
    view = { ...actual, operation, error: prior.error,
      message: operation === 'reconcile' && actual.operation !== operation ? '请先核对 GitHub 状态，不会重新 Star。' : actual.message };
  }
  view = archiveSafeDetail(item, actual, view);
  if (!receipt.needsRead && (Object.keys(view) as (keyof RepositoryView)[]).every(key => view[key] === prior[key])) return receipt;
  return { ...receipt, view, needsRead: false };
}
