import assert from 'node:assert/strict';
import path from 'node:path';
import { button, settle } from './flow-helpers.mjs';
import { calls, heading } from './library-helpers.mjs';

function setup() {
  const f = window.__FSL_ACCEPTANCE__;
  f.progress = {
    'fixture:4': {
      readme: { state: 'failed', reason: '读取项目说明超时', retryable: true },
      classify: { state: 'waiting' }, queue: { state: 'done' }, card: { state: 'budget' },
    },
  };
  f.retryItem = ({ repoId }) => new Promise(resolve => {
    f.completeStep = () => {
      Object.assign(f.progress[repoId], { version: 'v2', readme: {state:'done'}, classify: {state:'pending',retryable:true} });
      resolve();
    };
  });
}

export async function runItemProgress({ run, nav, output }) {
  await run('137-item-recover', async page => {
    await nav(page,'资料库');
    const filter = button(page,/^待 AI 整理\s*1$/);
    await filter.click();
    await heading(page,'pending');
    await settle(page);
    await page.screenshot({path:path.join(output,'pending.png')});
    const retry = button(page,'重试项目说明');
    await retry.waitFor();
    await page.getByText('读取项目说明超时',{exact:true}).waitFor();
    await page.getByText('等待可用额度',{exact:true}).waitFor();
    const before = (await calls(page,'list_library_view')).length;
    await retry.focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => !!window.__FSL_ACCEPTANCE__.completeStep);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.completeStep());
    await button(page,'重试场景归类').waitFor();
    assert.deepEqual(await calls(page,'retry_item_step'),[{accountId:'1',repoId:'fixture:4',step:'readme',version:'v1'}]);
    for (const cmd of ['retry_failed_ai_jobs','sync_github_stars','regenerate_library_card','star_github_recommendation_candidate']) assert.equal((await calls(page,cmd)).length,0);
    assert.equal((await calls(page,'list_library_view')).length,before);
    assert.equal(await filter.getAttribute('aria-pressed'),'true');
    await heading(page,'pending');
    return { retries: await calls(page,'retry_item_step') };
  },{prepare:setup});
}
