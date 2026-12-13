import assert from 'node:assert/strict';
import { button, settle } from './flow-helpers.mjs';

export const row = (page, n) => page.getByTitle(`fixture/paged-${n}`, { exact: true });
export const heading = (page, name) => page.getByRole('heading', { name, exact: true }).waitFor();
export const search = (page) => page.getByRole('textbox', { name: '搜索资料库' });
export const more = (page) => button(page, '加载更多').click();
export const unseen = (page, n) => page.getByRole('button', { name: new RegExp(`^没看\\s*${n}$`), pressed: true });
export const filters = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === 'list_library_view').at(-1).args.filters);
export const calls = (page, command) => page.evaluate((key) => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === key).map((c) => c.args), command);
export async function initPages(page, nav, n) {
  await page.evaluate((count) => window.__FSL_ACCEPTANCE__.items.splice(count), n);
  await nav(page, '资料库');
  if (n) await heading(page, 'paged-1');
  await button(page, new RegExp(`^没看\\s*${n}$`)).click();
  await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'list_library_view' && c.args.filters.reading === 'unseen'));
  await unseen(page, n).waitFor();
  if (n) await row(page, Math.min(n, 80)).waitFor();
  await settle(page);
}

export async function ordered(page, n, except = [], limit = n) {
  const expected = Array.from({ length: n }, (_, i) => i + 1).filter((i) => !except.includes(i)).slice(0, limit);
  const actual = await page.locator('b[title^="fixture/paged-"]').evaluateAll((nodes) => nodes.map((node) => Number(node.title.split('-').at(-1))));
  assert.deepEqual(actual, expected, '逐项核对筛选结果、顺序和数量');
  return actual.length;
}
