import { useLayoutEffect, useMemo } from 'react';
import { listLibraryView } from '@/lib/api';
import type { LibraryDetail } from '@/lib/contracts';
import { toFilters, type LibraryUiState } from '@/lib/library-filters';
import type { LibraryPagination } from './use-library-pagination';

/** 进度事件只有 ID，不是“卡片已完成”。普通列表不订阅后台项目的读取。 */
export function useLibraryMembership(ui: LibraryUiState, key: string, pages: LibraryPagination) {
  const { latest, generation, invalidate, reload, fail } = pages;
  const dependent = ui.cardState !== 'all' || !!(ui.form || ui.scenario || ui.keyword.trim());

  // 每个查询独立持有提示。新筛选首读被扣住时先记 ID，等它发表了自己的基线再比较。
  const observer = useMemo(() => {
    let active = false;
    let timer: number | undefined;
    let sequence = 0;
    let ids = new Set<string>();
    // 刷新中或刷新失败时，屏幕上的旧行不是核对基线；保留提示到新快照发布。
    const ready = () => latest.current.owner === key && latest.current.phase === 'idle' && !latest.current.refreshError;
    const flush = () => {
      if (!active || !dependent || !ids.size || timer !== undefined || !ready()) return;
      timer = window.setTimeout(async () => {
        timer = undefined;
        const baseline = latest.current;
        if (!active || !ids.size || !ready()) return;
        const batch = ids;
        ids = new Set();
        const id = baseline.items.find(row => batch.has(row.id))?.id ?? batch.values().next().value!;
        const ticket = ++sequence;
        const epoch = generation.current;
        const current = () => active && ticket === sequence && epoch === generation.current;
        try {
          // 同批多个完成只查一行。总数反映页外变更，retainedId 可验证通知中的行是否仍在范围内。
          const check = await listLibraryView({ ...toFilters(ui, 0, 1), selectedId: id });
          if (!current()) return;
          const matches = check.retainedId === id || check.items.some(row => row.id === id);
          const visible = baseline.items.some(row => row.id === id);
          if (check.totalCount !== baseline.total || (visible && !matches) ||
              (!visible && baseline.noMore && matches) || check.items[0]?.id !== baseline.items[0]?.id) reload();
        } catch {
          if (!current()) return;
          // 无法确认偏移时不再追加旧页；用户只需重读本地列表。
          invalidate();
          fail('列表刷新失败，请重试。', true);
        }
      }, 60);
    };
    return {
      start() { active = true; },
      stop() { active = false; sequence++; ids.clear(); window.clearTimeout(timer); timer = undefined; },
      hint(id: string) { if (active && dependent) { ids.add(id); flush(); } },
      flush,
    };
  }, [ui, key, dependent, latest, generation, invalidate, reload, fail]);

  useLayoutEffect(() => {
    observer.start();
    return () => observer.stop();
  }, [observer]);
  useLayoutEffect(() => { observer.flush(); }, [observer, pages.page]);

  function apply(fresh: LibraryDetail, oldDetail: LibraryDetail | null) {
    const baseline = latest.current;
    if (baseline.owner !== key) return;
    const prior = baseline.items.find(row => row.id === fresh.id) ?? oldDetail;
    if (!prior || prior.id !== fresh.id) return;
    // 用资料库详情的 hasCard（存储的中文一句话），而不是进度里的 hasCard（卡片 JSON）。
    const membershipChanged =
      (ui.cardState !== 'all' && prior.hasCard !== fresh.hasCard) ||
      (ui.form && (prior.form === ui.form) !== (fresh.form === ui.form)) ||
      (ui.scenario && prior.scenarioIds.includes(ui.scenario) !== fresh.scenarioIds.includes(ui.scenario));
    if (membershipChanged) {
      reload();
      return;
    }
    if (ui.keyword.trim()) observer.hint(fresh.id);
    pages.patchDetail(fresh);
  }

  return { apply, onOtherItem: dependent ? observer.hint : undefined };
}
