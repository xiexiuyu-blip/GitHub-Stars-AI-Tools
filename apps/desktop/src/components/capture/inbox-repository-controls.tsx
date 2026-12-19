import { useCallback, useState, useSyncExternalStore } from 'react';
import { Button } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import type { InboxFilter } from '@/lib/capture-view';
import type { InboxItem } from '@/lib/contracts';
import type { RepositoryOperation, RepositoryReceipt, RepositoryView } from '@/lib/inbox-repository-action';
import type { InboxWrites, InboxActivity } from '@/lib/inbox-window';

export type RepositoryControls = {
  accountLogin?: string;
  onRepositoryAction?: (item: InboxItem, operation: RepositoryOperation, expected?: RepositoryReceipt) => void;
  onOpenRepository?: (repositoryId: string, itemId: string) => void;
  onRefreshRepository?: () => void;
};

const noop = () => {};
export function useRowActivity(writes: InboxWrites | undefined, id: string) {
  const subscribe = useCallback((notify: () => void) => writes?.watch(id, notify) ?? noop, [writes, id]);
  const snapshot = useCallback(() => writes?.activity(id) ?? null, [writes, id]);
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

function DetailButton({ itemId, repositoryId, onOpen }: {
  itemId: string; repositoryId: string; onOpen: NonNullable<RepositoryControls['onOpenRepository']>;
}) {
  return <Button size="sm" data-inbox-detail-id={itemId} onClick={() => onOpen(repositoryId, itemId)}>查看资料库</Button>;
}

export function RepositoryActions(props: RepositoryControls & {
  item: InboxItem; view: RepositoryView; receipt?: RepositoryReceipt; activity: InboxActivity | null; disabled: boolean;
}) {
  const { view, receipt, item, accountLogin, onOpenRepository } = props;
  if (!accountLogin) return <p className="m-0 text-xs text-on-surface-variant">尚未确认 GitHub 账号，不能操作收藏。</p>;
  const { operation } = view;
  const label = operation === 'star' ? '在 GitHub 上 Star' : '补本机同步';
  const working = operation != null && props.activity === operation;
  return (
    <div className="flex max-w-full flex-col items-start gap-1 md:items-end md:text-right">
      <p className="m-0 text-xs font-medium wrap-anywhere text-foreground">当前 GitHub 账号 {'@' + accountLogin} · {view.fullName}</p>
      {view.state === 'conflict' ? (
        <p role="note" data-inbox-feedback className="m-0 flex items-start gap-1 rounded-md border border-warning/25 bg-warning/10 px-2 py-1 text-xs wrap-anywhere text-warning">
          <Icon name="warning" size={14} className="shrink-0" />
          {view.message} 本条暂不能收藏或补同步。
        </p>
      ) : <p data-inbox-feedback className="m-0 text-xs wrap-anywhere text-on-surface-variant">{view.message}</p>}
      {view.error ? <p role="alert" className="m-0 text-xs wrap-anywhere text-error">{view.error}</p> : null}
      <div className="flex flex-wrap items-center gap-1.5 md:justify-end">
        {view.repositoryId && onOpenRepository ? (
          <DetailButton itemId={item.id} repositoryId={view.repositoryId} onOpen={onOpenRepository} />
        ) : null}
        {operation && props.onRepositoryAction ? (
          <Button size="sm" aria-label={label} loading={working} disabled={props.disabled}
            onClick={() => props.onRepositoryAction?.(item, operation, receipt)}>
            {working ? operation === 'star' ? '收藏中…' : '核对中…' : label}
          </Button>
        ) : null}
        {view.state === 'imported' && !view.repositoryId && props.onRefreshRepository ? (
          <Button size="sm" onClick={props.onRefreshRepository}>重试刷新</Button>
        ) : null}
      </div>
    </div>
  );
}

/** 回执与当前筛选的真实条目分开展示，不占分页位置、不存旧页面的跳转函数。 */
export function RepositoryReceipts({ receipts, items, filter, accountLogin, onOpenRepository, onFilter }: {
  receipts?: ReadonlyMap<string, RepositoryReceipt>; items?: readonly InboxItem[]; filter: InboxFilter;
  onFilter: (value: InboxFilter) => void;
} & Pick<RepositoryControls, 'accountLogin' | 'onOpenRepository'>) {
  const [collapsed, setCollapsed] = useState(false);
  if (!receipts?.size || !accountLogin) return null;
  const visible = new Set(items?.map(item => item.id));
  const outside = [...receipts.values()].filter(receipt => receipt.filter === filter && !visible.has(receipt.id));
  if (!outside.length) return null;
  return (
    <section aria-label="本次操作回执" data-inbox-receipts-collapsed={collapsed ? true : undefined}
      className="border-b border-muted bg-surface-container-low px-4 py-2">
      {outside.length > 1 || collapsed ? (
        <Button size="sm" variant="text" aria-expanded={!collapsed} onClick={() => setCollapsed(value => !value)}>
          {collapsed ? `展开回执（${outside.length}）` : '收起回执'}
        </Button>
      ) : null}
      {!collapsed && outside.map(({ id, view }) => (
        <div key={id} tabIndex={-1} data-inbox-receipt-id={id}
          className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1 text-sm focus-visible:outline-primary">
          <span className="font-medium wrap-anywhere">{view.fullName}</span>
          <span role="status" className="text-on-surface-variant">{view.message}</span>
          {view.error ? <span role="alert" className="text-error">{view.error}</span> : null}
          {view.repositoryId && onOpenRepository ? <DetailButton itemId={id} repositoryId={view.repositoryId} onOpen={onOpenRepository} /> : null}
          {view.state === 'failed' && filter !== 'failed' ? <Button size="sm" onClick={() => onFilter('failed')}>查看失败项</Button> : null}
        </div>
      ))}
    </section>
  );
}
