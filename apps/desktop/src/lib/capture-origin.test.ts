import { describe, expect, it } from 'vitest';
import { suggestedSource, sameAddress, sourceBody } from './capture-origin';

describe('推荐出处和正文', () => {
  const x = 'https://x.com/a/status/100';
  const alias = 'https://twitter.com/b/status/100?s=20';
  const next = 'https://x.com/a/status/200';
  it('单一原帖按编号合并，首行优先，多帖不猜测', () => {
    expect(suggestedSource('转发 '+alias+' 文\n'+x)).toBe(alias);
    expect(suggestedSource('推荐\n'+alias+'\n'+next)).toBe('');
    expect(suggestedSource(alias+'\n推荐\n'+next)).toBe(alias);
    expect(sameAddress(x,alias)).toBe(true);
    expect(sameAddress(x, next)).toBe(false);
    expect(suggestedSource('https://example.org/?p='+x)).toBe('');
  });
  it('换帖和清空时不删原文，只移除仍匹配的整行', () => {
    const body = x+'\n推荐';
    expect(sourceBody(body,alias)).toBe('推荐');
    expect(sourceBody(body,next)).toBe(body);
    expect(sourceBody(body,'')).toBe(body);
    expect(sourceBody(x+' 推荐\n下文',x)).toBe(x+' 推荐\n下文');
    expect(sourceBody(x,x)).toBe(x);
  });
});
