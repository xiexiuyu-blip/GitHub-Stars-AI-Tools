export const PROFILE_KEY = 'handoff-profile-v1';
export const profiles = { general: '通用', business: '业务与运营', developer: '开发者', custom: '个人介绍' };
export type Profile = { mode: keyof typeof profiles; text: string };

export function readProfile(): Profile {
  try {
    const { mode, text } = JSON.parse(localStorage.getItem(PROFILE_KEY) ?? '{}');
    if (typeof mode === 'string' && Object.hasOwn(profiles, mode) && typeof text === 'string' && text.length <= 300) {
      return { mode: mode as Profile['mode'], text };
    }
  } catch { /* 未启用存储时使用通用版本 */ }
  return { mode: 'general', text: '' };
}

export function introduction(base: string, profile = readProfile()) {
  const extra = { general: '', business: '请从业务与运营角度说明效果、成本和风险。', developer: '请补充开发环境、接口与验收方法。', custom: profile.text.trim().replace(/[\r\n]+/g, ' ') };
  return base + extra[profile.mode];
}

// 只替换模板的介绍字段。用户问题和工具描述可能包含相同的文字。
export function personalize(content: string, base: string, json = false) {
  const intro = introduction(base);
  if (intro === base) return content;
  if (json) {
    const output = JSON.parse(content);
    if (output.aboutMe !== base) return content;
    output.aboutMe = intro;
    return JSON.stringify(output, null, 2);
  }
  return content.replace(/^(> Fox Stars Lab 生成于.*?|我收藏了一个工具，.*?)请用简明中文说明做法、依据和限制。/m,
    (_, prefix) => prefix + intro);
}
