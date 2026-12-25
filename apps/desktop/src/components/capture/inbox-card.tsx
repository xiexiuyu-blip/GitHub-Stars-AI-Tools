import { ReadLink, Description } from '@/features/reading/controls';
import { useMemo, useState } from 'react';
import type { CSSProperties, KeyboardEvent } from 'react';
import type { InboxItem, InboxPage } from '@/lib/contracts';
import { Button, Card, CardHeader, EmptyState, RepoAvatar, Segmented, Spinner, Tag } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { relativeDays } from '@/lib/item-format';
import { cn } from '@/lib/utils';
import { repositoryView, type RepositoryReceipt } from '@/lib/inbox-repository-action';
import type { InboxWrites } from '@/lib/inbox-window';
import { RepositoryActions, RepositoryReceipts, useRowActivity, type RepositoryControls } from './inbox-repository-controls';
import {
  archiveAction,
  canOpenUrl,
  emptyInboxCopy,
  fetchLine,
  githubFullName,
  inboxByline,
  inboxContext,
  inboxExcerpt,
  inboxFilterOptions,
  inboxHeading,
  inboxMeta,
  inboxQuote,
  mentionLine,
  mentionSummary,
  inboxStatusTag,
  kindIcon,
  type InboxFilter,
} from '@/lib/capture-view';

export function InboxCard(props: RepositoryControls & {
  receipts?: ReadonlyMap<string, RepositoryReceipt>;
  writes?: InboxWrites;
  repositoryReadError?: boolean;
  filter: InboxFilter;
  page: InboxPage | null;
  phase: 'loading' | 'ready' | 'error';
  error: string | null;
  loadingMore: boolean;
  busyId: string | null;
  editingId: string | null;
  draft: string;
  noteMessage: string | null;
  savingNote: boolean;
  /** 后台正在联网读取收集箱里的链接（标题和摘要） */
  fetching: boolean;
  /** 正在把某条文章里提到的新 GitHub 项目放进收集箱 */
  collectingId: string | null;
  onCollectRepos: (item: InboxItem) => void;
  onFilter: (value: InboxFilter) => void;
  onLoadMore: () => void;
  onRetry: () => void;
  onStartNote: (item: InboxItem) => void;
  onDraft: (value: string) => void;
  onSaveNote: () => void;
  onCancelNote: () => void;
  onArchive: (item: InboxItem) => void;
  onOpenSource?: (id: string, editOnOpen: boolean, trigger: HTMLElement) => void;
  onRetryFetch: (item: InboxItem) => void;
}) {
  const options = inboxFilterOptions(props.page?.counts);
  const hasMore = Boolean(props.page && props.page.items.length < props.page.totalCount);

  return (
    <Card>
      {/* 标题上不放数字：它只是当前页签里有几条，放在「收集箱」后面像是总数。各页签的个数在页签上。 */}
      <CardHeader
        title="收集箱"
        actions={(
          <Segmented
            ariaLabel="收集箱筛选"
            options={options}
            value={props.filter}
            onChange={props.onFilter}
          />
        )}
      />
      {props.filter === 'pending' && props.page && props.page.items.length > 0 ? (
        <div className="m-0 border-b border-muted bg-surface-container-low px-4 py-2 text-xs leading-[1.6] text-on-surface-variant">
          <p className="m-0 max-[900px]:hidden">收集箱：链接先放这里，还没有进资料库。</p>
          <p className="m-0">想收藏 GitHub 项目，先核对项目旁的账号。放进收集箱不会自动 Star；补本机同步也不会重新 Star。</p>
          <p className="m-0 max-[900px]:hidden">文章 / 帖子：里面提到的 GitHub 项目会列出来，可以一键放进收集箱；没用的点「归档」。</p>
        </div>
      ) : null}
      {props.phase === 'error' ? (
        <div role="alert" className="flex flex-col items-center gap-2 px-4 py-3 text-center">
          <p className="text-sm text-error">{props.error ?? '收集箱没有读出来。'}</p>
          <Button onClick={props.onRetry}>{props.repositoryReadError ? '重试刷新' : '重试'}</Button>
        </div>
      ) : null}
      <div data-inbox-receipt-anchor aria-hidden="true" />
      <RepositoryReceipts receipts={props.receipts} items={props.page?.items} filter={props.filter}
        accountLogin={props.accountLogin} onOpenRepository={props.onOpenRepository} onFilter={props.onFilter} />
      {renderBody()}
      {hasMore ? (
        <div className="flex justify-center border-t border-muted px-4 py-3">
          <Button loading={props.loadingMore} disabled={props.repositoryReadError} onClick={props.onLoadMore}>加载更多</Button>
        </div>
      ) : null}
    </Card>
  );

  function renderBody() {
    if (props.phase === 'error' && !props.page?.items.length) return null;
    if (props.phase === 'loading' && (!props.page || props.page.items.length === 0)) {
      return (
        <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-on-surface-variant">
          <Spinner />
          正在读取收集箱…
        </div>
      );
    }
    if (!props.page || props.page.items.length === 0) {
      const empty = emptyInboxCopy(props.filter);
      return <EmptyState icon="inbox" title={empty.title} description={empty.description} />;
    }
    return (
      <div>
        {props.page.items.map((item) => (
          <InboxRow
            key={item.id}
            item={item}
            busy={props.busyId === item.id}
            writes={props.writes}
            receipt={props.receipts?.get(item.id)}
            accountLogin={props.accountLogin}
            onRepositoryAction={props.onRepositoryAction}
            onOpenRepository={props.onOpenRepository}
            onRefreshRepository={props.phase === 'ready' ? props.onRefreshRepository : undefined}
            editing={props.editingId === item.id}
            draft={props.draft}
            noteMessage={props.editingId === item.id ? props.noteMessage : null}
            savingNote={props.savingNote && props.editingId === item.id}
            fetching={props.fetching}
            collecting={props.collectingId === item.id}
            onCollectRepos={props.onCollectRepos}
            onRetryFetch={props.onRetryFetch}
            onStartNote={props.onStartNote}
            onDraft={props.onDraft}
            onSaveNote={props.onSaveNote}
            onCancelNote={props.onCancelNote}
            onArchive={props.onArchive}
            onOpenSource={props.onOpenSource}
          />
        ))}
      </div>
    );
  }
}

function InboxRow(props: RepositoryControls & {
  writes?: InboxWrites;
  receipt?: RepositoryReceipt;
  item: InboxItem;
  busy: boolean;
  editing: boolean;
  draft: string;
  noteMessage: string | null;
  savingNote: boolean;
  fetching: boolean;
  collecting: boolean;
  onCollectRepos: (item: InboxItem) => void;
  onRetryFetch: (item: InboxItem) => void;
  onStartNote: (item: InboxItem) => void;
  onDraft: (value: string) => void;
  onSaveNote: () => void;
  onCancelNote: () => void;
  onArchive: (item: InboxItem) => void;
  onOpenSource?: (id: string, editOnOpen: boolean, trigger: HTMLElement) => void;
}) {
  const title = inboxHeading(props.item.title, props.item.normalizedUrl);
  const repoName = githubFullName(props.item);
  const view = useMemo(() => repositoryView(props.item, props.receipt), [props.item, props.receipt]);
  const activity = useRowActivity(props.writes, props.item.id);
  const locked = props.busy || activity !== null || Boolean(props.receipt?.needsRead);
  const meta = inboxByline(
    props.item.pageAuthor,
    inboxMeta(
      inboxContext(props.item.sourceContext, props.item.platform),
      relativeDays(props.item.createdAt, new Date()),
    ),
  );
  const excerpt = inboxExcerpt(props.item);
  const quote = inboxQuote(props.item);
  const mentions = mentionSummary(props.item.githubRepos);
  const [mentionsOpen, setMentionsOpen] = useState(false);
  const fetchNote = fetchLine(props.item, props.fetching);
  const tag = inboxStatusTag(props.item.status);
  const action = archiveAction(props.item.status);
  const errorId = `inbox-note-error-${props.item.id}`;
  const needsBody = props.item.fetchStatus === 'failed' && !props.item.hasSourceBody;

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 || event.key === 'Process') return;
    if (event.key === 'Enter') {
      event.preventDefault();
      props.onSaveNote();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      props.onCancelNote();
    }
  }

  return (
    <div data-inbox-item-id={props.item.id} tabIndex={-1}
      className={cn('group grid grid-cols-[32px_minmax(0,1fr)_auto] items-start gap-2.5 border-t border-muted px-4 py-2.5 first:border-t-0 focus-visible:outline-primary',
        view && 'max-md:grid-cols-[32px_minmax(0,1fr)]')}>
      {repoName ? (
        <RepoAvatar name={repoName} size="sm" />
      ) : (
        <span className="grid size-8 place-items-center rounded-md bg-accent text-accent-foreground">
          <Icon name={kindIcon(props.item.itemType)} size={16} />
        </span>
      )}
      <div className="min-w-0">
        <b className="block truncate text-sm font-medium text-foreground" title={title}>{title}</b>
        {excerpt ? <p className="mt-0.5 mb-0 line-clamp-2 text-xs leading-[1.6] text-on-surface-variant">{excerpt}</p> : null}
        {quote ? (
          <p className="mt-0.5 mb-0 line-clamp-2 border-l-2 border-muted pl-2 text-xs leading-[1.6] text-on-surface-variant" title={quote}>
            {quote}
          </p>
        ) : null}
        {mentions ? (
          <div className="mt-1">
            {repoName&&<ReadLink name={repoName}/>}
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-on-surface-variant">
              <button
                type="button"
                className="inline-flex items-center gap-0.5 text-accent-foreground hover:underline hover:underline-offset-[3px]"
                aria-expanded={mentionsOpen}
                onClick={() => setMentionsOpen((open) => !open)}
              >
                <Icon name={mentionsOpen ? 'expand_more' : 'chevron_right'} size={16} />
                {mentionLine(mentions)}
              </button>
              {mentions.fresh > 0 ? (
                <Button size="sm" loading={props.collecting} onClick={() => props.onCollectRepos(props.item)}>
                  把 {mentions.fresh} 个新的放进收集箱
                </Button>
              ) : null}
            </div>
            {mentionsOpen ? (
              <ul className="mt-1.5 mb-0 flex list-none flex-wrap gap-1.5 p-0">
                {(props.item.githubRepos ?? []).map((mention) => (
                  <li key={mention.fullName} className="inline-flex items-center gap-1.5 rounded-md border border-border bg-card px-2 py-0.5 text-xs">
                    <a
                      className="text-foreground hover:underline hover:underline-offset-[3px]"
                      href={`https://github.com/${mention.fullName}`}
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      {mention.fullName}
                    </a>
                    <ReadLink name={mention.fullName}/>
                    {mention.starred ? (
                      <Tag tone="blue">已收藏</Tag>
                    ) : mention.inInbox ? (
                      <Tag>已在收集箱</Tag>
                    ) : (
                      <span className="scn-chip" style={{ '--h': 150 } as CSSProperties}>新的</span>
                    )}
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
        ) : null}
        {meta ? <div className="truncate text-xs text-subtle">{meta}</div> : null}
        {fetchNote ? (
          <div className={cn('mt-0.5 flex items-center gap-1.5 text-xs', fetchNote.tone === 'red' ? 'text-error' : 'text-on-surface-variant')}>
            {fetchNote.spinning ? <Spinner /> : null}
            <span>{fetchNote.text}</span>
            {fetchNote.retry ? (
              <button
                type="button"
                className="text-accent-foreground hover:underline hover:underline-offset-[3px]"
                disabled={props.fetching}
                onClick={() => props.onRetryFetch(props.item)}
              >
                重试
              </button>
            ) : null}
          </div>
        ) : null}
        {props.onOpenSource && props.item.canOpenSource ? (
          <Button
            size="sm"
            variant="text"
            onClick={event => props.onOpenSource?.(props.item.id, needsBody, event.currentTarget)}
          >
            {needsBody ? '补贴正文' : '查看原文'}
          </Button>
        ) : null}
        {props.onOpenSource && props.item.sources?.length ? (
          <details className="mt-1 text-xs text-on-surface-variant">
            <summary className="cursor-pointer">出处 {props.item.sources.length} 条</summary>
            <ul className="m-0 mt-1 flex list-none flex-col items-start p-0">
              {props.item.sources.map((entry) => (
                <li key={entry.id} className="max-w-full">
                  <Button
                    variant="text"
                    className="max-w-full"
                    onClick={event => props.onOpenSource?.(entry.id, false, event.currentTarget)}
                  >
                    <span className="truncate">{entry.title || '查看原文'}</span>
                  </Button>
                </li>
              ))}
            </ul>
          </details>
        ) : null}
        {props.editing ? (
          <div className="mt-1.5">
            <div className="flex flex-wrap items-center gap-2">
              <input
                aria-label="编辑备注"
                aria-invalid={props.noteMessage ? true : undefined}
                aria-describedby={props.noteMessage ? errorId : undefined}
                autoFocus
                className="h-8 min-w-0 flex-1 rounded-md border border-input bg-card px-2 text-sm text-foreground"
                value={props.draft}
                onChange={(event) => props.onDraft(event.target.value)}
                onKeyDown={onKeyDown}
              />
              <Button size="sm" loading={props.savingNote} onClick={props.onSaveNote}>保存</Button>
              <Button size="sm" variant="text" onClick={props.onCancelNote}>取消</Button>
            </div>
            {props.noteMessage ? (
              <p id={errorId} className="mt-1 text-xs text-error">{props.noteMessage}</p>
            ) : null}
          </div>
        ) : props.item.userNote.trim() ? (
          <div className="truncate text-xs text-on-surface-variant" title={props.item.userNote}>{props.item.userNote}</div>
        ) : null}
      </div>
      <div className={cn('relative flex items-center justify-end', view && 'min-w-0 flex-col items-start gap-2 max-md:col-start-2 md:max-w-80 md:items-end')}>
        {view ? <RepositoryActions item={props.item} view={view} receipt={props.receipt}
          accountLogin={props.accountLogin} activity={activity} disabled={locked || props.editing}
          onOpenRepository={props.onOpenRepository} onRepositoryAction={props.onRepositoryAction} onRefreshRepository={props.onRefreshRepository} /> : null}
        {props.editing ? (
          <Tag tone={tag.tone}>
            {tag.spinning ? <Spinner /> : null}
            {tag.text}
          </Tag>
        ) : (
          <>
            <div className={view ? 'hidden' : 'group-hover:invisible group-focus-within:invisible'}>
              <Tag tone={tag.tone}>
                {tag.spinning ? <Spinner /> : null}
                {tag.text}
              </Tag>
            </div>
            <div className={cn('flex items-center gap-1', !view && 'pointer-events-none absolute top-1/2 right-0 -translate-y-1/2 opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100')}>
              <Button size="sm" onClick={() => props.onStartNote(props.item)}>备注</Button>
              <Button size="sm" disabled={locked} onClick={() => props.onArchive(props.item)}>{action.label}</Button>
              {canOpenUrl(props.item.originalUrl) ? (
                <a
                  className="inline-flex h-7 items-center rounded-md border border-input bg-card px-2.5 text-sm whitespace-nowrap text-foreground hover:bg-surface-container-low"
                  href={props.item.originalUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  打开
                </a>
              ) : null}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
