import type { ReactElement, ReactNode } from 'react';
import { expect, it, vi } from 'vitest';
import { createTrialDrafts } from './trial-drafts';
import { onTrialSaved, TrialRecord } from './trial-record';

const hooks = vi.hoisted(() => ({ store: null as ReturnType<typeof createTrialDrafts> | null, index: 0, values: [] as unknown[], invoke: vi.fn(), show: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: hooks.invoke }));
vi.mock('@/components/kit', () => ({ Button: 'button', Tag: 'span', useToast: () => ({ show: hooks.show }) }));
vi.mock('react', async () => ({
  ...await vi.importActual<typeof import('react')>('react'),
  useLayoutEffect: vi.fn(),
  useId: () => '',
  useContext: () => hooks.store,
  useSyncExternalStore: (_subscribe: unknown, read: () => unknown) => read(),
  useRef: (current: unknown) => ({ current }),
  useState: (initial: unknown) => {
    const i = hooks.index++;
    if (!(i in hooks.values)) hooks.values[i] = initial;
    return [hooks.values[i], (value: unknown) => { hooks.values[i] = value; }];
  },
}));

type Element = ReactElement<Record<string, any>>;
function elements(node: ReactNode): Element[] {
  if (Array.isArray(node)) return node.flatMap(elements);
  if (!node || typeof node !== 'object' || !('props' in node)) return [];
  const el = node as Element;
  return [el, ...elements(el.props.children)];
}

const initial = { accountId: 'u', repoId: 'r', connected: true, note: '', tags: [] };
function openEditor() {
  hooks.index = 0;
  hooks.values = [];
  hooks.store = createTrialDrafts();
  hooks.show.mockClear();
  hooks.invoke.mockReset();
  const start = elements(TrialRecord({ initial })).find(el => el.type === 'button');
  start!.props.onClick();
  return () => {
    hooks.index = 0;
    const nodes = elements(TrialRecord({ initial }));
    return (name: string) => nodes.find(el => el.props.id === name || el.props.children === name)?.props;
  };
}

it.each(['metaKey', 'ctrlKey'])('%s + Enter 与保存按钮一致，保留尚未添加的标签', async modifier => {
  const render = openEditor();
  hooks.invoke.mockResolvedValue({ ...initial, note: '可用', tags: ['桌面'] });
  const key = { key: 'Enter', [modifier]: true, nativeEvent: {}, preventDefault: vi.fn() };
  render()('trial-note')!.onChange({ target: { value: '可用' } });
  render()('trial-tag')!.onChange({ target: { value: '桌面' } });
  expect(render()('保存')!.disabled).toBe(true);
  render()('trial-note')!.onKeyDown(key);
  await Promise.resolve();
  expect(hooks.invoke).not.toHaveBeenCalled();
  expect(render()('trial-tag')!.value).toBe('桌面');
  expect(render()('trial-note')!.value).toBe('可用');
  render()('添加')!.onClick();
  expect(render()('保存')!.disabled).toBe(false);
  render()('trial-note')!.onKeyDown(key);
  expect(hooks.invoke).toHaveBeenCalledWith('save_trial_record', { request: { original: initial, note: '可用', tags: ['桌面'] } });
});

it.each([{ accountId: 'other' }, { repoId: 'other' }, { connected: false }])('忽略身份不匹配的保存回执 %j', async mismatch => {
  const render = openEditor();
  const notified = vi.fn();
  const stop = onTrialSaved(notified);
  try {
    hooks.invoke.mockResolvedValue({ ...initial, ...mismatch, note: '其他记录' });
    render()('trial-note')!.onChange({ target: { value: '当前草稿' } });
    render()('保存')!.onClick();
    await Promise.resolve();
    expect(hooks.invoke).toHaveBeenCalledOnce();
    expect(notified).not.toHaveBeenCalled();
    expect(hooks.show).not.toHaveBeenCalled();
    expect(render()('trial-note')!.value).toBe('当前草稿');
  } finally {
    stop();
  }
});
