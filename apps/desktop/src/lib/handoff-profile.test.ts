import { expect, it, vi } from 'vitest';
import { introduction, personalize } from './handoff-profile';
import { ABOUT_ME, buildInstallPrompt, buildCommunityPrompt, workRules } from './codex-prompts';

it('介绍只随所选模式进入当前交接，保留任务和引用', () => {
  const target = { fullName: 'fixture/repo' };
  for (const mode of ['custom', 'general', 'business', 'developer', 'unknown']) {
    vi.stubGlobal('localStorage', { getItem: () => JSON.stringify({mode, text: '合成背景'}) });
    const intro = introduction(ABOUT_ME);
    expect(intro.includes('合成背景')).toBe(mode === 'custom');
    for (const text of [buildInstallPrompt(target),buildCommunityPrompt(target),personalize('> Fox Stars Lab 生成于今天。'+ABOUT_ME,ABOUT_ME),personalize('我收藏了一个工具，想用它。'+ABOUT_ME,ABOUT_ME)]) {
      expect(text).toContain(intro);
      expect(text+workRules()).not.toMatch(/Codex|~\/|web-search|AGENTS.md|品牌营销/);
    }
    const pack = {aboutMe:ABOUT_ME, task:ABOUT_ME};
    expect(JSON.parse(personalize(JSON.stringify(pack),ABOUT_ME,true))).toEqual({...pack,aboutMe:intro});
    vi.unstubAllGlobals();
  }
});
