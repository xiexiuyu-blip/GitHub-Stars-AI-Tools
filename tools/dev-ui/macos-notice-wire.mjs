/** 从回环服务实收的原生读取回执进入生产界面，不在页面内重写版本裁决。 */
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';

function prepare(_name, reply) {
  const api = window.__TAURI_INTERNALS__, original = api.invoke;
  window.noticeWireCalls = [];
  api.invoke = async (command, args) => {
    window.noticeWireCalls.push({ command, mode: args?.mode });
    if (command !== 'macos_update_notice') return original(command, args);
    if (args.mode === 'config') return { ...reply, status: 'configured', release: null };
    if (args.mode !== 'check') throw Error('未知检查模式');
    return reply;
  };
}

export async function runNativeNotice({ run, output }) {
  const check = spawnSync('tools/cards/run.sh', ['rust-test', 'loopback_records_one_anonymous_get_and_only_display_fields'], {
    env: { ...process.env, CARGO_NET_OFFLINE:'true', RUST_TEST_NOCAPTURE:'1' }, encoding:'utf8', timeout:300_000,
  });
  const transcript = [check.stdout, check.stderr].join('\n');
  await writeFile(path.join(output, 'native-wire.log'), transcript);
  assert.equal(check.status, 0, check.error?.message || '原生回环读取失败');
  assert.match(transcript, /test result: ok\. 1 passed;/);
  const matches = [...transcript.matchAll(/^REL02_WIRE (.+)$/gm)];
  assert.equal(matches.length, 1, '未收到唯一原生回执');
  const wire = JSON.parse(matches[0][1]);
  assert.equal(wire.requests, 1);
  assert.equal(wire.bodyBytes, 0);
  assert.equal(wire.result.status, 'available');
  const release = wire.result.release;
  await run('REL-02-native-wire', async page => {
    await page.getByRole('button', { name:'查看更新', exact:true }).click();
    const panel = page.getByRole('region', { name:'应用更新', exact:true });
    await panel.getByText(release.summary, {exact:true}).waitFor();
    await panel.getByText(release.date, {exact:true}).waitFor();
    await panel.getByRole('heading', { name:'新版本 ' + release.version }).waitFor();
    await panel.getByText('请通过原试用渠道获取新版', {exact:true}).waitFor();
    const calls = await page.evaluate(() => window.noticeWireCalls);
    const modes = calls.filter(c => c.command === 'macos_update_notice').map(c => c.mode);
    assert.equal(modes.filter(mode => mode === 'check').length, 1);
    assert.equal(calls.filter(c => /plugin:(updater|process|shell|opener)\|/.test(c.command)).length, 0);
    await page.screenshot({path:path.join(output, 'native-wire-panel.png')});
    return { http:wire, modes, installerCalls:0 };
  }, { prepare, prepareData:wire.result, viewport:{width:720,height:560}, colorScheme:'light' });
}
