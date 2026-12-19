import type { RepositoryReceipt } from './inbox-repository-action';

export function inboxFeedback({ rejected, view, operation }: RepositoryReceipt) {
  if (view.state === 'imported' && view.repositoryId) {
    return { title: operation === 'star' ? '已收藏并加入资料库' : '已进资料库。', repositoryId: view.repositoryId };
  }
  if (rejected || view.state === 'pending') {
    return { title: operation === 'star' ? '收藏结果待核对' : '同步结果待核对', repositoryId: null };
  }
  return { title: view.message, repositoryId: null };
}

/** 提示需要出现在当前滚动窗口内，固定的底栏不属于滚动窗口。 */
export function isInboxFeedbackVisible(viewport: HTMLElement | null, receipt: RepositoryReceipt) {
  if (!viewport) return true;
  const moved = receipt.view.state === 'imported' && receipt.filter !== 'imported';
  const marker = moved ? viewport.querySelector('[data-inbox-receipt-anchor]')
    : viewport.querySelector(`[data-inbox-item-id="${CSS.escape(receipt.id)}"] [data-inbox-feedback]`);
  if (!marker || moved && viewport.querySelector('[data-inbox-receipts-collapsed]')) return false;
  const window = viewport.getBoundingClientRect();
  const box = marker.getBoundingClientRect();
  // 移出后的回执将在标记下方绘制，至少要留出一行的位置。
  return box.top >= Math.max(0, window.top)
    && Math.max(box.bottom, box.top + 32) <= Math.min(window.bottom, innerHeight);
}
