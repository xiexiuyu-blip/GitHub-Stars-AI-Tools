import { describe, expect, it, vi } from 'vitest';
import GITHUB_SOURCE from './github-section.tsx?raw';

const hookHost = vi.hoisted(() => ({
  states: [] as unknown[],
  refs: [] as { current: unknown }[],
  cleanups: [] as Array<(() => void) | undefined>,
  depsList: [] as Array<unknown[] | undefined>,
  cursor: 0,
  refCursor: 0,
  effectCursor: 0,
}));

vi.mock('react', async () => {
  const actual = await vi.importActual<typeof import('react')>('react');
  return {
    ...actual,
    useState: <T,>(initial: T | (() => T)) => {
      const idx = hookHost.cursor++;
      if (!(idx in hookHost.states)) {
        hookHost.states[idx] = typeof initial === 'function' ? (initial as () => T)() : initial;
      }
      return [
        hookHost.states[idx] as T,
        (next: T | ((prev: T) => T)) => {
          hookHost.states[idx] = typeof next === 'function'
            ? (next as (prev: T) => T)(hookHost.states[idx] as T)
            : next;
        },
      ] as const;
    },
    useRef: <T,>(initial: T) => {
      const idx = hookHost.refCursor++;
      if (!(idx in hookHost.refs)) {
        hookHost.refs[idx] = { current: initial };
      }
      return hookHost.refs[idx] as { current: T };
    },
    useEffect: (effect: () => void | (() => void), deps?: unknown[]) => {
      const idx = hookHost.effectCursor++;
      const prev = hookHost.depsList[idx];
      const changed = !prev || !deps || deps.length !== prev.length || deps.some((d, i) => !Object.is(d, prev[i]));
      if (changed) {
        hookHost.cleanups[idx]?.();
        hookHost.depsList[idx] = deps;
        const cleanup = effect();
        hookHost.cleanups[idx] = typeof cleanup === 'function' ? cleanup : undefined;
      }
    },
  };
});

import { useSyncIntervalDraft } from './github-section';

function mountIntervalDraft(
  committedInterval: number,
  updateSync: (patch: { enableAutoSync?: boolean; autoSyncInterval?: number }) => Promise<boolean>,
  onSaved?: () => void,
) {
  hookHost.states = [];
  hookHost.refs = [];
  hookHost.cleanups = [];
  hookHost.depsList = [];

  const render = (interval = committedInterval) => {
    hookHost.cursor = 0;
    hookHost.refCursor = 0;
    hookHost.effectCursor = 0;
    return useSyncIntervalDraft({ committedInterval: interval, updateSync, onSaved });
  };

  const unmount = () => {
    for (const cleanup of hookHost.cleanups) {
      cleanup?.();
    }
    hookHost.cleanups = [];
  };

  return { render, unmount };
}

describe('GitHubSettings 同步间隔脏值刷盘', () => {
  it('未触发 blur 直接卸载时刷盘脏间隔；未改动直接卸载不发出多余写入', () => {
    const updateSync = vi.fn(async () => true);
    const dirtyHost = mountIntervalDraft(30, updateSync);
    const api = dirtyHost.render();

    api.changeIntervalDraft('15');
    expect(updateSync).not.toHaveBeenCalled();

    dirtyHost.unmount();
    expect(updateSync).toHaveBeenCalledTimes(1);
    expect(updateSync).toHaveBeenCalledWith({ autoSyncInterval: 15 });

    updateSync.mockClear();
    const cleanHost = mountIntervalDraft(30, updateSync);
    cleanHost.render();
    cleanHost.unmount();
    expect(updateSync).not.toHaveBeenCalled();
  });

  it('未失焦直接关闭自动同步开关时先一并刷入脏间隔，随后卸载不重复刷盘', () => {
    const updateSync = vi.fn(async () => true);
    const host = mountIntervalDraft(30, updateSync);
    const api = host.render();

    api.changeIntervalDraft('20');
    api.toggleAutoSync(false);

    expect(updateSync).toHaveBeenCalledTimes(1);
    expect(updateSync).toHaveBeenCalledWith({ autoSyncInterval: 20, enableAutoSync: false });

    host.unmount();
    expect(updateSync).toHaveBeenCalledTimes(1);
  });

  it('间隔和开关写入失败均不报已保存，未修改数值再次失焦也可重试', async () => {
    const updateSync = vi.fn(async () => true).mockResolvedValueOnce(false).mockResolvedValueOnce(false);
    const onSaved = vi.fn();
    const host = mountIntervalDraft(30, updateSync, onSaved);
    const api = host.render();
    api.toggleAutoSync(true);
    await Promise.resolve();
    api.changeIntervalDraft('15');
    api.commitIntervalDraft();
    await Promise.resolve();
    expect(onSaved).not.toHaveBeenCalled();

    const retry = host.render(15);
    retry.commitIntervalDraft();
    await Promise.resolve();
    expect(updateSync).toHaveBeenCalledTimes(3);
    expect(updateSync).toHaveBeenLastCalledWith({ autoSyncInterval: 15 });
    expect(onSaved).toHaveBeenCalledTimes(1);
    retry.commitIntervalDraft();
    host.unmount();
    expect(updateSync).toHaveBeenCalledTimes(3);
  });

  it('GitHubSettings 将 useSyncIntervalDraft 接入开关与输入框控件', () => {
    expect(GITHUB_SOURCE).toContain('useSyncIntervalDraft({');
    expect(GITHUB_SOURCE).toContain('onChange={toggleAutoSync}');
    expect(GITHUB_SOURCE).toContain('onChange={(event) => changeIntervalDraft(event.target.value)}');
    expect(GITHUB_SOURCE).toContain('onBlur={commitIntervalDraft}');
  });
});
