import { afterEach, expect, it, vi } from 'vitest';
import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { AppLayout } from './app-layout';
import { HitDrawer } from './solve/hit-drawer';

// 无浏览器的单测只模拟 effect 的依赖比对、清理和最新回调，运行组件本身的监听与计时逻辑。
const host = vi.hoisted(() => ({
  cursor: 0,
  effects: [] as { deps: unknown[]; cleanup: void | (() => void) }[],
  event: () => {},
}));
vi.mock('react', async (load) => ({
  ...await load<typeof import('react')>(),
  useEffectEvent: (event: () => void) => {
    host.event = event;
    return () => host.event();
  },
  useEffect: (run: () => void | (() => void), deps: unknown[]) => {
    const index = host.cursor++;
    const prev = host.effects[index];
    if (prev && deps && deps.length === prev.deps.length && deps.every((value, i) => Object.is(prev.deps[i], value))) return;
    prev?.cleanup?.();
    host.effects[index] = { deps, cleanup: run() };
  },
}));
vi.mock('@/hooks/use-library-detail', () => ({ useLibraryDetail: () => ({ loading: true }) }));
vi.mock('@/hooks/use-regenerate', () => ({ useRegenerate: () => vi.fn() }));
vi.mock('@/hooks/use-item-copy', () => ({ useItemCopy: () => ({}) }));
vi.mock('@/components/library', () => ({ ItemDetail: () => null }));
vi.mock('@/components/kit', () => ({ Button: () => null, useToast: () => ({}) }));

function unmount() {
  host.effects.splice(0).forEach(effect => effect.cleanup?.());
  host.cursor = 0;
}
afterEach(() => {
  unmount();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('找方案抽屉重渲染保留焦点，Escape 使用新回调，仅卸载时还给打开按钮', () => {
  class FocusTarget {
    focus = vi.fn();
    isConnected = true;
    getClientRects() { return [{}]; }
  }
  const opener = new FocusTarget();
  let modal = true;
  const doc = { activeElement: opener, querySelector: (selector: string) => modal && selector === 'dialog:modal' ? {} : null };
  const win = new EventTarget();
  vi.stubGlobal('HTMLElement', FocusTarget);
  vi.stubGlobal('document', doc);
  vi.stubGlobal('window', win);
  const render = (onClose: () => void) => {
    host.cursor = 0;
    const props = { hit: { id: 'item', fullName: 'demo/item' }, onClose } as ComponentProps<typeof HitDrawer>;
    renderToStaticMarkup(<HitDrawer {...props} />);
  };
  const first = vi.fn();
  const latest = vi.fn();
  render(first);
  doc.activeElement = new FocusTarget();
  render(latest);
  expect(opener.focus).not.toHaveBeenCalled();
  win.dispatchEvent(Object.assign(new Event('keydown'), { key: 'Escape' }));
  expect(latest).not.toHaveBeenCalled();
  modal = false;
  win.dispatchEvent(Object.assign(new Event('keydown'), { key: 'Escape' }));
  expect(first).not.toHaveBeenCalled();
  expect(latest).toHaveBeenCalledTimes(1);
  unmount();
  expect(opener.focus).toHaveBeenCalledTimes(1);
  expect(doc.activeElement.focus).not.toHaveBeenCalled();
});

it('父组件重渲染不延期，状态提示在原来的 4500ms 到期时使用最新回调', () => {
  vi.useFakeTimers();
  vi.stubGlobal('window', Object.assign(new EventTarget(), { setTimeout, clearTimeout }));
  const render = (onDismissStatus: () => void) => {
    host.cursor = 0;
    const props = { currentPage: 'today', notificationOpenSignal: 0, statusMessage: '完成', onDismissStatus } as ComponentProps<typeof AppLayout>;
    renderToStaticMarkup(<AppLayout {...props} />);
  };
  const first = vi.fn();
  const latest = vi.fn();
  render(first);
  vi.advanceTimersByTime(4000);
  render(latest);
  vi.advanceTimersByTime(499);
  expect(latest).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1);
  expect(first).not.toHaveBeenCalled();
  expect(latest).toHaveBeenCalledTimes(1);
});
