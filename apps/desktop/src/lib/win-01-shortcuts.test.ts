import { describe, expect, it } from 'vitest';
import { detectDesktopPlatform, matchesPaletteShortcut } from './desktop-platform';

const key = { key: 'K', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, isComposing: false };

describe('WIN-01 系统键位', () => {
  it.each([['Win32', 'windows'], ['Windows', 'windows'], ['MacIntel', 'macos'], ['macOS', 'macos'],
    ['Linux x86_64', 'other'], ['', 'other']] as const)('%s 只识别系统，不猜 CPU 架构', (id, expected) => {
    expect(detectDesktopPlatform(id)).toBe(expected);
  });

  it('只响应当前系统显示的组合键，不拦截其他系统组合、输入法和长按', () => {
    const win = { ...key, ctrlKey: true }, mac = { ...key, metaKey: true };
    expect(matchesPaletteShortcut(win, 'windows')).toBe(true);
    expect(matchesPaletteShortcut(mac, 'macos')).toBe(true);
    expect(matchesPaletteShortcut(win, 'macos')).toBe(false);
    expect(matchesPaletteShortcut(mac, 'windows')).toBe(false);
    for (const changed of [{ altKey: true }, { shiftKey: true }, { metaKey: true }, { repeat: true }, { isComposing: true }, { key: 'C' }]) {
      expect(matchesPaletteShortcut({ ...win, ...changed }, 'windows')).toBe(false);
    }
  });
});
