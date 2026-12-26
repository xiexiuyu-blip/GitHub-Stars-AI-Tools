import type { ReactElement, ReactNode } from 'react';
import { expect, it, vi } from 'vitest';
import { TrialRecord } from './trial-record';

const hooks = vi.hoisted(() => ({ index: 0, values: [] as unknown[], invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: hooks.invoke }));
vi.mock('@/components/kit', () => ({ Button: 'button', Tag: 'span', useToast: () => ({ show: vi.fn() }) }));
vi.mock('react', async () => ({
  ...await vi.importActual<typeof import('react')>('react'),
  useLayoutEffect: vi.fn(),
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

it.each(['metaKey', 'ctrlKey'])('%s + Enter 与保存按钮一致，保留尚未添加的标签', async modifier => {
  const initial = { accountId: 'u', repoId: 'r', connected: true, note: '', tags: [] };
  hooks.index = 0;
  hooks.values = [];
  hooks.invoke.mockReset().mockResolvedValue({ ...initial, note: '可用', tags: ['桌面'] });
  function render() {
    hooks.index = 0;
    const nodes = elements(TrialRecord({ initial }));
    return (name: string) => nodes.find(el => el.props.id === name || el.props.children === name)?.props;
  }
  const key = { key: 'Enter', [modifier]: true, nativeEvent: {}, preventDefault: vi.fn() };
  const start = elements(TrialRecord({ initial })).find(el => el.type === 'button');
  start!.props.onClick();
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
