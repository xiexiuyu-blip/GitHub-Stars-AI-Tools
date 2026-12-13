import { describe, expect, it } from 'vitest';
import { nextSelection } from './use-view-selection';

describe('同步后仍按项目身份选择', () => {
  const before = ['a', 'b', 'c'];
  it('前面插入新收藏后保留原项目', () => {
    expect(nextSelection(before, 'b', ['new', ...before])).toBe('b');
  });
  it('中间项或末项消失时选相邻项', () => {
    expect(nextSelection(before, 'b', ['a', 'c'])).toBe('c');
    expect(nextSelection(before, 'c', ['a', 'b'])).toBe('b');
  });
  it('空结果清空详情，空库新增时自动选中', () => {
    expect(nextSelection(before, 'b', [])).toBeNull();
    expect(nextSelection([], null, ['new'])).toBe('new');
  });
});
