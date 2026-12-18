import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { LibraryDetail } from '@/lib/contracts';
import { useItemProgress } from './use-item-progress';

type Cleanup = () => void;
const host = vi.hoisted(() => ({
  effects: [] as Array<() => Cleanup | void>,
  listeners: new Map<string, (event: {payload:string}) => void>(),
  progress: vi.fn(), detail: vi.fn(),
}));
// 只测订阅和异步回执的交接。真实组件、切筛选与卸载在浏览器 162/163 中实测。
vi.mock('react', async () => ({
  ...await vi.importActual('react'),
  useRef: (current: unknown) => ({current}),
  useState: (value: unknown) => [value, vi.fn()],
  useLayoutEffect: (effect: () => Cleanup | void) => { host.effects.push(effect); },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, fn: (event:{payload:string}) => void) => {
    host.listeners.set(name,fn);
    return () => host.listeners.delete(name);
  },
}));
vi.mock('@/lib/api', () => ({getItemProgress:host.progress, getLibraryDetail:host.detail}));
vi.mock('./use-repo-readme', () => ({invalidateRepoReadmes:vi.fn()}));

const notify = (id: string) => host.listeners.get('item-progress-changed')?.({payload:id});
const stage = {state:'none',retryable:false};
const receipt = {accountId:'A',repoId:'1',hasCard:false,queue:stage,classify:stage,readme:stage,card:stage};
function mount(id: string | null, onOtherItem?: (id: string) => void) {
  const apply = vi.fn();
  const detail = id ? {id,hasCard:false} as LibraryDetail : null;
  useItemProgress('A',detail,null,apply,{queryKey:'current',onOtherItem});
  const cleanups = host.effects.map(start => start());
  return {apply,unmount:() => cleanups.forEach(stop => stop?.())};
}
beforeEach(() => {
  vi.useFakeTimers();
  Object.assign(host,{effects:[]});
  host.listeners.clear();
  host.progress.mockReset().mockResolvedValue(receipt);
  host.detail.mockReset();
  vi.stubGlobal('window',Object.assign(new EventTarget(),{setTimeout,clearTimeout}));
  vi.stubGlobal('document',Object.assign(new EventTarget(),{hidden:false}));
});
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

it('LIB-02.1h 没有打开详情也能核对筛选成员，不读取进度或把旧监听交给新视图', async () => {
  const other = vi.fn();
  const view = mount(null,other);
  const late = host.listeners.get('item-progress-changed');
  notify('2');
  view.unmount();
  late?.({payload:'3'});
  expect(other.mock.calls).toEqual([['2']]);
  expect(host.progress).not.toHaveBeenCalled();
  expect(host.detail).not.toHaveBeenCalled();
});

it('LIB-02.2h 详情回执前改选，只交还原 ID 核对成员，不应用原详情', async () => {
  let release!: (detail: {id:string}) => void;
  host.detail.mockImplementation(() => new Promise(resolve => {release=resolve;}));
  const other = vi.fn();
  const view = mount('1',other);
  await vi.advanceTimersByTimeAsync(0);
  host.progress.mockResolvedValue({...receipt,hasCard:true});
  notify('1');
  await vi.advanceTimersByTimeAsync(60);
  expect(host.detail).toHaveBeenCalledExactlyOnceWith('1');
  view.unmount();
  release({id:'1'});
  await vi.advanceTimersByTimeAsync(0);
  expect(other.mock.calls).toEqual([['1']]);
  expect(view.apply).not.toHaveBeenCalled();
});

it('LIB-02.1i 普通列表的 250 条通知不扩大项目读取', async () => {
  const view = mount('1');
  await vi.advanceTimersByTimeAsync(0);
  host.progress.mockClear();
  for (let id=1;id<=250;id++) notify(String(id));
  await vi.advanceTimersByTimeAsync(60);
  expect(host.progress).toHaveBeenCalledExactlyOnceWith('A','1');
  expect(host.detail).not.toHaveBeenCalled();
  view.unmount();
});
