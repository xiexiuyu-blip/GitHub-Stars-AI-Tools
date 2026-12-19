// 兼容原入口，禁止直接把现成的验证包改名为正式 DMG。
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const args = process.argv.slice(2);
if (args.length && args.join(' ') !== '--target aarch64-apple-darwin') {
  throw new Error('此入口仅构建 Apple Silicon 版。');
}
const result = spawnSync('python3', ['-B', 'tools/cards/mac_trial.py', '--candidate'], {
  cwd: root, stdio: 'inherit',
});
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
