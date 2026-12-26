import { describe, expect, it } from 'vitest';
import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import type { InboxItem, InboxPage } from '@/lib/contracts';
import type { InboxFilter } from '@/lib/capture-view';
import { InboxCard } from './inbox-card';

function textOf(html: string): string {
  return html
    .replace(/<span class="material-symbols-outlined[^>]*>[^<]*<\/span>/g, '')
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

const COUNTS = { pending: 5, ready: 1, failed: 2, archived: 7 };

function item(id: string, status: InboxItem['status'] = 'pending'): InboxItem {
  return {
    id,
    title: `标题 ${id}`,
    originalUrl: `https://example.com/${id}`,
    normalizedUrl: `https://example.com/${id}`,
    itemType: 'web',
    platform: '网页',
    sourceContext: '微信群',
    userNote: '',
    status,
    repositoryId: null,
    createdAt: '2026-10-03T10:00:00Z',
  };
}

function render(options: {
  filter?: InboxFilter;
  page: InboxPage | null;
  phase?: 'loading' | 'ready' | 'error';
  error?: string;
  local?: Pick<ComponentProps<typeof InboxCard>, 'localTabActive' | 'localCount' | 'localSearch' | 'archivedScope' | 'onSelectLocalTab'>;
}): string {
  return renderToStaticMarkup(
    <InboxCard
      {...options.local}
      accountLogin="synthetic-reader"
      onRepositoryAction={() => {}}
      onOpenRepository={() => {}}
      filter={options.filter ?? 'pending'}
      page={options.page}
      phase={options.phase ?? 'ready'}
      error={options.error ?? null}
      loadingMore={false}
      busyId={null}
      editingId={null}
      draft=""
      noteMessage={null}
      savingNote={false}
      fetching={false}
      collectingId={null}
      onCollectRepos={() => {}}
      onFilter={() => {}}
      onLoadMore={() => {}}
      onRetry={() => {}}
      onStartNote={() => {}}
      onDraft={() => {}}
      onSaveNote={() => {}}
      onCancelNote={() => {}}
      onArchive={() => {}}
      onRetryFetch={() => {}}
    />,
  );
}

/** 标题那一行（h3 和它后面紧跟着的小数字，如果有）。 */
function headingOf(html: string): string {
  const match = /<h3[^>]*>收集箱<\/h3>(<span[^>]*>[^<]*<\/span>)?/.exec(html);
  expect(match, '找不到「收集箱」标题').not.toBeNull();
  return match?.[0] ?? '';
}

describe('CAP-01.5 行内操作和持久筛选', () => {
  const url = 'https://github.com/demo/lantern';
  const repo = { ...item('row-a'), itemType: 'github_repository', normalizedUrl: url, originalUrl: url };
  const page = (row: InboxItem) => ({ items: [row], totalCount: 1, counts: { ...COUNTS, imported: 3 } });

  it('只在目标行展示明确的首次动作，同时在顶栏看得见账号、行内看得见目标全名', () => {
    const html = render({ page: page(repo) });
    expect(html).toMatch(/<button[^>]*>在 GitHub 收藏<\/button>/);
    expect(textOf(html)).toContain('@synthetic-reader');
    expect(textOf(html)).toContain('demo/lantern');
    expect(html).toContain('data-inbox-item-id="row-a"');
  });

  it('重开后按待补投影只给补同步，不因已有本机 ID 显示已完成', () => {
    const html = render({ page: page({ ...repo, starImportState: 'starred_pending_sync', repositoryId: 'local-a' }) });
    expect(html).toMatch(/<button[^>]*>补本机同步<\/button>/);
    expect(html).not.toMatch(/<button[^>]*>在 GitHub 收藏<\/button>/);
    expect(html).not.toContain('data-inbox-detail-id=');
  });

  it('使用后端已入库计数，持久行及详情控件有独立的焦点锚点', () => {
    const html = render({ page: page({ ...repo, starImportState: 'imported', githubStarred: true, repositoryId: 'local-a' }), filter: 'imported' });
    expect(textOf(html)).toContain('已入库 3');
    expect(html).toMatch(/<button[^>]*data-inbox-detail-id="row-a"[^>]*>查看资料库<\/button>/);
  });

  it('普通文章与未读取的计数不会伪装成可操作仓库或零条', () => {
    const html = render({ page: page({ ...repo, itemType: 'webpage' }) });
    expect(html).not.toMatch(/<button[^>]*>(在 GitHub 收藏|补本机同步)<\/button>/);
    expect(textOf(render({ page: null, phase: 'error' }))).not.toMatch(/(待处理|已入库) 0/);
  });
});

describe('收集箱本机筛选', () => {
  const local = { onSelectLocalTab: () => {}, localSearch: { value: '灯塔', onChange: () => {} } };

  it('本机暂存明确显示本页条数', () => {
    const html = render({ page: null, local: { ...local, localTabActive: true, localCount: 20 } });
    expect(textOf(html)).toContain('本机暂存 本页 20 条');
  });

  it('本机归档仍能看见并修改当前关键词，账号归档不展示本机搜索框', () => {
    const archive = (value: 'local' | 'account') => render({
      page: null, filter: 'archived', local: { ...local, archivedScope: { value, onChange: () => {} } },
    });
    expect(archive('local')).toMatch(/<input[^>]*aria-label="查找本机资料"[^>]*value="灯塔"/);
    expect(archive('account')).not.toContain('查找本机资料');
  });
});

describe('收集箱：标题不带数字', () => {
  it('标题就是「收集箱」，后面没有数字（那个数字只是当前页签里有几条，放在标题后面像是总数）', () => {
    const page: InboxPage = { items: [item('a'), item('b')], totalCount: 2, counts: COUNTS };
    const heading = headingOf(render({ page }));
    expect(heading).toBe('<h3 class="m-0 text-base font-semibold whitespace-nowrap text-foreground">收集箱</h3>');
    expect(textOf(heading)).toBe('收集箱');
  });

  it('读取中、读出错、没有数据时也一样不带数字', () => {
    expect(textOf(headingOf(render({ page: null, phase: 'loading' })))).toBe('收集箱');
    expect(textOf(headingOf(render({ page: null, phase: 'error' })))).toBe('收集箱');
    expect(textOf(headingOf(render({ page: { items: [], totalCount: 0, counts: COUNTS } })))).toBe('收集箱');
  });

  it('页签上的数字保留：待处理 5、失败 2、已归档 7', () => {
    const text = textOf(render({ page: { items: [item('a')], totalCount: 1, counts: COUNTS } }));
    expect(text).toContain('待处理 5');
    expect(text).toContain('失败 2');
    expect(text).toContain('已归档 7');
  });
});

describe('收集箱：空状态按页签说', () => {
  const empty: InboxPage = { items: [], totalCount: 0, counts: COUNTS };

  it('待处理页签：没有待处理的链接。', () => {
    const text = textOf(render({ filter: 'pending', page: empty }));
    expect(text).toContain('没有待处理的链接。');
    expect(text).toContain('上面粘贴后即可保存到本机或放入收集箱');
  });

  it('失败页签：没有失败的链接。', () => {
    expect(textOf(render({ filter: 'failed', page: empty }))).toContain('没有失败的链接。');
  });

  it('已归档页签：还没有归档的链接。', () => {
    expect(textOf(render({ filter: 'archived', page: empty }))).toContain('还没有归档的链接。');
  });

  it('不再有「这里没有内容」', () => {
    for (const filter of ['pending', 'failed', 'archived'] as const) {
      expect(textOf(render({ filter, page: empty })), filter).not.toContain('这里没有内容');
    }
  });

  it('INBOX-01.2a 重读失败保留可用行，并有明确的重读入口', () => {
    const page = { items: [item('保留项')], totalCount: 1, counts: COUNTS };
    const text = textOf(render({ page, phase: 'error', error: '列表读取失败' }));
    expect(text).toContain('标题 保留项');
    expect(text).toContain('列表读取失败');
    expect(text).toContain('重试');
    expect(text).not.toContain('正在读取收集箱');
  });

  it('有内容时不显示空状态', () => {
    const text = textOf(render({ filter: 'pending', page: { items: [item('a')], totalCount: 1, counts: COUNTS } }));
    expect(text).not.toContain('没有待处理的链接');
    expect(text).toContain('标题 a');
  });
});
