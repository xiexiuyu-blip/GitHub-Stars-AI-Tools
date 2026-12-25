import { postId, sameAddress } from './capture-origin';
import type { CaptureCommit } from '@/lib/api';
import type { CapturePreview, CapturePreviewRow, InboxItem, InboxPage, RepoMention } from '@/lib/contracts';

/**
 * 收集页的展示规则。不依赖 React。
 * 字数按 Unicode 码位计（与后端 `chars()` 一致），粘贴长度按 UTF-8 字节计（64KiB，与入库前预览一致）。
 */

export const CAPTURE_SOURCES = ['微信群', 'X', '论坛', '其他'] as const;
export type CaptureSource = (typeof CAPTURE_SOURCES)[number];

export const SOURCE_CONTEXT_LIMIT = 200;
export const NOTE_LIMIT = 500;
export const TEXT_LIMIT_BYTES = 64 * 1024;
export const PREVIEW_MIN_CHARS = 8;
export const TOO_LONG_MESSAGE = '这段文字太长，请分几次粘贴';

export type InboxFilter = 'pending' | 'ready' | 'failed' | 'archived' | 'imported';
export type PreviewDecision = 'too-long' | 'skip' | 'fetch';
export type StatusTone = 'blue' | 'gray' | 'red';

export type RowStatusTag = {
  tone: StatusTone;
  text: string;
  reason?: string;
};

export type InboxStatusTag = {
  tone: StatusTone;
  text: string;
  spinning: boolean;
};

const REPO_KINDS = new Set(['github_repo', 'github_repository', 'repo']);
const X_KINDS = new Set(['x', 'x_post', 'xpost']);
const WEB_KINDS = new Set(['web', 'webpage']);

function charLength(value: string): number {
  return Array.from(value).length;
}

function clipChars(value: string, limit: number): string {
  const chars = Array.from(value);
  if (chars.length <= limit) return value;
  return chars.slice(0, limit).join('');
}

/** 去掉协议和结尾斜杠，供网页链接和没有标题的收集条目显示。 */
export function displayLink(url: string): string {
  return url.trim().replace(/^https?:\/\//i, '').replace(/\/+$/, '');
}

export function describeCommit(commit: CaptureCommit): string {
  if (commit.linksFound === 0) return '没有找到链接。';
  if (commit.duplicateBatch) return '这段已经放进过收集箱，没有重复写入。';
  const parts = [`新的 ${commit.created} 条`];
  if (commit.alreadyStarred) parts.push(`${commit.alreadyStarred} 条你已经收藏过了`);
  if (commit.alreadyInInbox) parts.push(`${commit.alreadyInInbox} 条已在收集箱`);
  if (commit.blocked) parts.push(`${commit.blocked} 条是本机或内网地址，没放进收集箱`);
  return `${parts.join('，')}。`;
}

export function buildSourceContext(source: string, note: string): string {
  const trimmedSource = source.trim();
  const allowed = (CAPTURE_SOURCES as readonly string[]).includes(trimmedSource) ? trimmedSource : '其他';
  const trimmedNote = note.trim();
  const combined = trimmedNote ? `${allowed} · ${trimmedNote}` : allowed;
  return clipChars(combined, SOURCE_CONTEXT_LIMIT);
}

export function previewSummary(preview: CapturePreview): string | null {
  const fresh = preview.counts.new;
  const starred = preview.counts.starred;
  const inbox = preview.counts.inbox;
  const blocked = preview.counts.blocked;
  const total = fresh + starred + inbox + blocked;
  if (total <= 0) return null;
  return `识别到 ${total} 个链接：新的 ${fresh} · 已收藏 ${starred} · 已在收集箱 ${inbox} · 不会放进收集箱 ${blocked}`;
}

export function canCommit(preview: CapturePreview): boolean {
  return preview.counts.new > 0;
}

export function commitButtonLabel(newCount: number): string {
  if (newCount > 0) return `加入收集箱（${newCount}）`;
  return '加入收集箱';
}

export function rowLabel(row: Pick<CapturePreviewRow, 'kind' | 'owner' | 'name' | 'normalizedUrl'>): string {
  const owner = row.owner?.trim() ?? '';
  const name = row.name?.trim() ?? '';
  if (REPO_KINDS.has(row.kind) && owner && name) return `${owner}/${name}`;
  return displayLink(row.normalizedUrl);
}

export function rowStatusTag(row: Pick<CapturePreviewRow, 'status' | 'blockedReason'>): RowStatusTag {
  if (row.status === 'new') return { tone: 'blue', text: '新' };
  if (row.status === 'starred') return { tone: 'gray', text: '你已经收藏了' };
  if (row.status === 'inbox') return { tone: 'gray', text: '已在收集箱' };
  const reason = row.blockedReason?.trim();
  return reason ? { tone: 'red', text: '不会放进收集箱', reason } : { tone: 'red', text: '不会放进收集箱' };
}

/** 收集箱里的 GitHub 项目条目 → `owner/repo`（用来显示头像）。不是这类链接、或认不出来就返回 null。 */
export function githubFullName(item: { itemType: string; normalizedUrl: string }): string | null {
  if (!REPO_KINDS.has(item.itemType)) return null;
  const match = /^https?:\/\/(?:www\.)?github\.com\/([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?(?:[/?#]|$)/i.exec(item.normalizedUrl.trim());
  return match ? `${match[1]}/${match[2]}` : null;
}

export function kindIcon(kind: string): string {
  if (REPO_KINDS.has(kind)) return 'inventory_2';
  if (X_KINDS.has(kind)) return 'forum';
  if (WEB_KINDS.has(kind)) return 'language';
  return 'link';
}

export function inboxFilterOptions(counts?: InboxPage['counts']): { value: InboxFilter; label: string }[] {
  const options: { value: InboxFilter; label: string }[] = [
    { value: 'pending', label: `待处理 ${counts?.pending ?? '—'}` },
    { value: 'failed', label: `失败 ${counts?.failed ?? '—'}` },
    { value: 'archived', label: `已归档 ${counts?.archived ?? '—'}` },
  ];
  // 旧后台可能只有三项；有 041 计数时始终保留入口，包括 0 条。
  if (!counts || counts.imported !== undefined) options.push({ value: 'imported', label: `已入库 ${counts?.imported ?? '—'}` });
  return options;
}

export function inboxStatusTag(status: InboxItem['status']): InboxStatusTag {
  // ready 是内部状态，没有页签。界面上跟待处理用同一句。
  if (status === 'ready') return { tone: 'gray', text: '待处理', spinning: false };
  if (status === 'failed') return { tone: 'red', text: '失败', spinning: false };
  if (status === 'archived') return { tone: 'gray', text: '已归档', spinning: false };
  // 不转圈：目前没有后台会自动处理收集箱，转圈会让人以为它正在忙。以后接上自动整理再按真实状态转。
  return { tone: 'gray', text: '待处理', spinning: false };
}

export function archiveAction(status: InboxItem['status']): { label: string; target: 'pending' | 'archived' } {
  if (status === 'archived') return { label: '恢复', target: 'pending' };
  return { label: '归档', target: 'archived' };
}

/** 失败状态只能由系统写入，撤销时不能把它设回去。 */
export function undoTarget(status: InboxItem['status']): 'pending' | 'ready' | 'archived' | null {
  if (status === 'pending' || status === 'ready' || status === 'archived') return status;
  return null;
}

export function noteError(note: string): string | null {
  if (charLength(note) > NOTE_LIMIT) return '备注最多 500 个字';
  return null;
}

export function shouldPreview(text: string): boolean {
  return charLength(text.trim()) >= PREVIEW_MIN_CHARS;
}

export function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function isTooLong(text: string): boolean {
  return utf8ByteLength(text) > TEXT_LIMIT_BYTES;
}

export function previewDecision(text: string): PreviewDecision {
  if (isTooLong(text)) return 'too-long';
  if (!shouldPreview(text)) return 'skip';
  return 'fetch';
}

export function inboxHeading(title: string, normalizedUrl: string): string {
  const trimmed = title.trim();
  if (trimmed) return trimmed;
  return displayLink(normalizedUrl);
}

const PLATFORM_LABELS: Record<string, string> = {
  feishu: '飞书',
  douyin: '抖音',
  xiaohongshu: '小红书',
  wechat: '微信',
  bilibili: 'B 站',
  forum: '论坛',
  x: 'X',
  other: '其他',
};

export function platformLabel(platform: string): string {
  const key = platform.trim();
  if (!key) return '';
  return PLATFORM_LABELS[key.toLowerCase()] ?? key;
}

export function inboxContext(sourceContext: string, platform: string): string {
  const source = sourceContext.trim();
  if (source) return source;
  return platformLabel(platform);
}

function matchesLineAddress(value: string, url: string): boolean {
  return sameAddress(value, url) || value === url.replace(/^https:\/\//i, '');
}

/** 识别粘贴正文附带的单条 X 原帖链接：首行独占直接去首行当正文，含作者/导语时整段保留并回填原帖地址。 */
export function detectSourceXPost(
  text: string,
  rows: readonly CapturePreviewRow[],
): { post: CapturePreviewRow; stripFirstLine: boolean } | null {
  const sourceText = text.trimStart();
  const firstLine = sourceText.split('\n', 1)[0].trim();
  const firstLinePost = rows.find(
    (row) => row.kind === 'x_post' && row.status !== 'blocked' && matchesLineAddress(firstLine, row.url),
  );
  if (firstLinePost) return { post: firstLinePost, stripFirstLine: true };

  const xPosts = rows.filter((row) => row.kind === 'x_post' && row.status !== 'blocked');
  const uniqueUrls = new Set(xPosts.map((row) => postId(row.normalizedUrl) ?? row.normalizedUrl));
  if (uniqueUrls.size === 1 && xPosts[0]) {
    return { post: xPosts[0], stripFirstLine: false };
  }
  return null;
}

export function inboxMeta(context: string, relativeTime: string): string {
  const when = relativeTime.trim();
  if (context && when) return `${context} · ${when}`;
  return context || when;
}

/**
 * 当前页签里一条都没有时说什么，按页签说：待处理 / 失败 / 已归档各一句。
 * 内部的 `ready` 状态界面上也叫「待处理」（没有单独的页签），跟待处理说同一句。
 * 说「没有待处理的链接」而不是「收集箱是空的」：已归档、失败的里面可能还有，收集箱不一定是空的。
 */
export function emptyInboxCopy(filter: InboxFilter): { title: string; description?: string } {
  if (filter === 'imported') return { title: '还没有已入库的工具。' };
  if (filter === 'failed') return { title: '没有失败的链接。' };
  if (filter === 'archived') return { title: '还没有归档的链接。' };
  return {
    title: '没有待处理的链接。',
    description: '上面粘贴后点「加入收集箱」，新链接会进来',
  };
}

export function canOpenUrl(url: string): boolean {
  return /^https?:\/\//i.test(url.trim());
}

export const INBOX_FETCH_CAP = 200;

export function appendInboxItems(current: InboxPage, next: InboxPage): InboxPage {
  const seen = new Set(current.items.map((item) => item.id));
  const items = current.items.slice();
  for (const item of next.items) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    items.push(item);
  }
  return {
    items,
    totalCount: next.totalCount,
    counts: next.counts,
  };
}

/** 按后端单次 200 条上限分段拉取至 targetCount，保持顺序并按 id 去重；中途失效时返回 null。 */
export async function fetchInboxWindow(
  fetchPage: (limit: number, offset: number) => Promise<InboxPage>,
  targetCount: number,
  isCurrent?: () => boolean,
): Promise<InboxPage | null> {
  const goal = Math.max(1, Math.floor(targetCount));
  let offset = 0;
  let merged: InboxPage | null = null;
  while (offset < goal) {
    const limit = Math.min(INBOX_FETCH_CAP, goal - offset);
    const page = await fetchPage(limit, offset);
    if (isCurrent && !isCurrent()) return null;
    merged = merged ? appendInboxItems(merged, page) : page;
    if (page.items.length < limit || merged.items.length >= page.totalCount) break;
    offset += page.items.length;
  }
  return merged;
}

type InboxCountItem = Pick<InboxItem, 'fetchStatus' | 'starImportState' | 'repositoryId'>;

function inboxBucketMembership(status: InboxItem['status'], item?: InboxCountItem) {
  const archived = status === 'archived';
  const imported = !archived
    && (item?.starImportState === 'imported' || item?.starImportState === 'unstarred')
    && item?.repositoryId != null;
  const fetchFailed = !archived && item?.fetchStatus === 'failed';
  const processingFailed = status === 'failed';
  return {
    pending: (status === 'pending' || status === 'ready') && !imported,
    ready: status === 'ready',
    failed: processingFailed || fetchFailed,
    archived,
    fetchFailed,
    processingFailed,
    imported,
  };
}

export function shiftInboxCounts(
  counts: InboxPage['counts'],
  from: InboxItem['status'],
  to: InboxItem['status'],
  item?: InboxCountItem,
): InboxPage['counts'] {
  if (from === to) return counts;
  const before = inboxBucketMembership(from, item);
  const after = inboxBucketMembership(to, item);
  const delta = (key: keyof typeof before) => (after[key] ? 1 : 0) - (before[key] ? 1 : 0);
  const adjust = (current: number, diff: number) => Math.max(0, current + diff);
  const next: InboxPage['counts'] = {
    ...counts,
    pending: adjust(counts.pending, delta('pending')),
    ready: adjust(counts.ready, delta('ready')),
    failed: adjust(counts.failed, delta('failed')),
    archived: adjust(counts.archived, delta('archived')),
  };
  if (counts.fetchFailed !== undefined) next.fetchFailed = adjust(counts.fetchFailed, delta('fetchFailed'));
  if (counts.processingFailed !== undefined) next.processingFailed = adjust(counts.processingFailed, delta('processingFailed'));
  if (counts.imported !== undefined) next.imported = adjust(counts.imported, delta('imported'));
  return next;
}

export function removeInboxItem(
  page: InboxPage,
  id: string,
  from: InboxItem['status'],
  to: InboxItem['status'],
): InboxPage {
  const target = page.items.find((entry) => entry.id === id);
  return {
    items: page.items.filter((item) => item.id !== id),
    totalCount: Math.max(0, page.totalCount - 1),
    counts: shiftInboxCounts(page.counts, from, to, target),
  };
}

/** 后台给的拦截原因里有「云元数据地址」这类词：换成人话。 */
export function plainBlockedReason(reason: string): string {
  const text = reason.trim();
  if (/内网|本机|云元数据|localhost|127\.0\.0\.1|metadata/i.test(text)) return '这是你电脑本机或公司内网的地址，不是公开网页，不会放进收集箱';
  return text;
}

export type FetchLine = { tone: 'gray' | 'red'; text: string; spinning?: boolean; retry?: boolean };

/**
 * 收集箱一条在「读取内容」上要说的话（后台联网读公开页面的标题和摘要）。
 * 读到了、不需要读、没有这项信息（旧版后台）、已归档，都没什么可说的，返回 null。
 * 还没读时：正在读就转圈，没在读（比如命令没法用）也不说话，免得让人以为它一直在忙。
 */
export function fetchLine(
  item: Pick<InboxItem, 'status' | 'fetchStatus' | 'fetchError'> & Partial<Pick<InboxItem, 'itemType' | 'repositoryId'>>,
  fetching: boolean,
): FetchLine | null {
  if (item.status === 'archived') return null;
  if (item.fetchStatus === 'skipped' && item.itemType && REPO_KINDS.has(item.itemType)) {
    return {tone:'gray',text:item.repositoryId?.trim()
      ? '已保存项目链接，点「查看资料库」可读项目说明'
      : '已保存项目链接（GitHub 项目不重复抓取普通网页摘要）'};
  }
  if (item.fetchStatus === 'failed') {
    return { tone: 'red', text: plainFetchError(item.fetchError ?? ''), retry: true };
  }
  if (item.fetchStatus === 'pending' && fetching) {
    return { tone: 'gray', text: '正在读取内容…', spinning: true };
  }
  return null;
}

/** 后台写的失败原因本来就是人话；这里只补空的、压长的。 */
export function plainFetchError(reason: string): string {
  const text = reason.replace(/\s+/g, ' ').trim();
  if (!text) return '读不到内容';
  return charLength(text) > 60 ? `${Array.from(text).slice(0, 60).join('')}…` : text;
}

/** 摘要：折成一行；没有、或和标题一模一样（没有额外信息）就不显示。 */
export function inboxExcerpt(item: Pick<InboxItem, 'excerpt' | 'title'>): string | null {
  const text = (item.excerpt ?? '').replace(/\s+/g, ' ').trim();
  if (!text) return null;
  if (text === item.title.trim()) return null;
  return text;
}

/** 放进收集箱时的原话（微信群里那条消息）：折成一行；没有就不显示。 */
export function inboxQuote(item: Pick<InboxItem, 'quote'>): string | null {
  const text = (item.quote ?? '').replace(/\s+/g, ' ').trim();
  return text || null;
}

export type MentionSummary = {
  total: number;
  starred: number;
  inInbox: number;
  fresh: number;
  /** 新的名字，按文章里出现的顺序 */
  freshNames: string[];
};

/** 文章里提到的 GitHub 项目：没有就是 null。先算「已收藏」，再算「已在收集箱」，剩下的是新的。 */
export function mentionSummary(mentions: readonly RepoMention[] | undefined): MentionSummary | null {
  if (!mentions || mentions.length === 0) return null;
  let starred = 0;
  let inInbox = 0;
  const freshNames: string[] = [];
  for (const mention of mentions) {
    if (mention.starred) starred += 1;
    else if (mention.inInbox) inInbox += 1;
    else freshNames.push(mention.fullName);
  }
  return { total: mentions.length, starred, inInbox, fresh: freshNames.length, freshNames };
}

/** 一行说明：「文中提到 7 个 GitHub 项目：3 个已收藏，1 个已在收集箱，3 个是新的」。 */
export function mentionLine(summary: MentionSummary): string {
  const parts: string[] = [];
  if (summary.starred > 0) parts.push(`${summary.starred} 个已收藏`);
  if (summary.inInbox > 0) parts.push(`${summary.inInbox} 个已在收集箱`);
  if (summary.fresh > 0) parts.push(`${summary.fresh} 个是新的`);
  return `文中提到 ${summary.total} 个 GitHub 项目：${parts.join('，')}`;
}

/** 把新的 GitHub 项目放进收集箱时交给 `commit_capture_batch` 的文字：每个链接一行网址。 */
export function mentionText(summary: MentionSummary): string {
  return summary.freshNames.map((name) => `https://github.com/${name}`).join('\n');
}

/** 还有没读过的链接吗（GitHub 项目、已归档的不算）。 */
export function hasUnfetched(items: readonly Pick<InboxItem, 'status' | 'itemType' | 'fetchStatus'>[]): boolean {
  return items.some((item) => item.fetchStatus === 'pending' && item.status !== 'archived' && !REPO_KINDS.has(item.itemType));
}

/** 作者放在来源前面：「张三 · 微信群 · 3 天前」。 */
export function inboxByline(author: string | undefined, context: string): string {
  const name = (author ?? '').trim();
  if (name && context) return `${name} · ${context}`;
  return name || context;
}
