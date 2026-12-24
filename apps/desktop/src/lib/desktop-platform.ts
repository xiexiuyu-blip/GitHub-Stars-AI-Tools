export const MAC_WINDOW_NOTE = '在 Mac 上关闭窗口（⌘W）会退回程序坞，已确认开始的任务会在后台继续。要完全退出应用请按 ⌘Q。';

export type DesktopPlatform = 'macos' | 'windows' | 'other';

/** WebView 的平台名只用于界面、键位和本机偏好分区；Win32 / MacIntel 都不能说明 CPU 架构。 */
export function detectDesktopPlatform(name: string): DesktopPlatform {
  if (/^win(?:32|64|dows)?$/i.test(name)) return 'windows';
  if (/^mac(?:intel|ppc|68k|os)?$/i.test(name)) return 'macos';
  return 'other';
}

export function desktopPresentation(platform: DesktopPlatform) {
  const mac = platform === 'macos';
  const win = platform === 'windows';
  const credentialStore = mac ? '钥匙串' : win ? '凭据管理器' : '系统安全存储';
  return {
    platform,
    fileManager: mac ? '访达' : win ? '文件资源管理器' : '文件管理器',
    credentialStore,
    credentialLocation: mac ? 'Mac 的钥匙串' : win ? 'Windows 凭据管理器' : credentialStore,
    paletteShortcut: mac ? '⌘K' : 'Ctrl+K',
    paletteAriaShortcut: mac ? 'Meta+K' : 'Control+K',
    copyShortcut: mac ? '⌘C' : 'Ctrl+C',
  };
}

const nav: (Navigator & { userAgentData?: { platform?: string } }) | undefined = globalThis.navigator;
export const desktop = desktopPresentation(detectDesktopPlatform(nav?.userAgentData?.platform || nav?.platform || ''));

type ShortcutEvent = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey' | 'isComposing' | 'repeat'>;

export function matchesPaletteShortcut(event: ShortcutEvent, platform = desktop.platform): boolean {
  if (event.key.toLowerCase() !== 'k' || event.shiftKey || event.altKey || event.isComposing || event.repeat) return false;
  return platform === 'macos' ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
}
