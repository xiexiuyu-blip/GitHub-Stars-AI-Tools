import { vi } from 'vitest';

// 旧版 Mac 文案断言在 Windows / Linux 的测试机器上也应验证同一套界面。
vi.mock('@/lib/desktop-platform', async load => {
  const actual = await load<typeof import('@/lib/desktop-platform')>();
  return { ...actual, desktop: actual.desktopPresentation('macos') };
});
