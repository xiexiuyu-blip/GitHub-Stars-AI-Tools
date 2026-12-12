import assert from 'node:assert/strict';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const question = (page) => page.getByRole('textbox', { name: '你想解决什么' });
const submit = (page) => button(page, '找').click();
const configure = (page, changes) => page.evaluate((changes) => { Object.assign(window.__FSL_ACCEPTANCE__, changes); }, changes);
const clipboard = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
const settle = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
const format = (page, name) => page.locator('label').filter({ has: page.getByRole('radio', { name }) }).click();
const pendingRead = (page) => page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingReads.length === 1);
async function releaseRead(page) {
  await page.evaluate(() => window.__FSL_ACCEPTANCE__.pendingReads.shift()());
  await settle(page);
}

async function copyPack(page, copyButton) {
  await configure(page, { clipboard: '' });
  await copyButton(page).click();
  await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard.length > 0);
  return clipboard(page);
}

async function blocked(page, copyButton) {
  await configure(page, { clipboard: '保持原文' });
  if (await copyButton(page).isEnabled()) await copyButton(page).click();
  assert.equal(await clipboard(page), '保持原文', '不得复制其他题目或旧版内容');
  assert.equal(await copyButton(page).isEnabled(), false);
}

export { button, question, submit, configure, clipboard, settle, format, pendingRead, releaseRead, copyPack, blocked };
