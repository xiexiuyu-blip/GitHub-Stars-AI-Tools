import { lstatSync, realpathSync } from 'node:fs';
import { join } from 'node:path';

export function isDevDatabase(file, home, platform) {
  if (platform !== 'darwin') return false;
  const expected = join(home, 'Library', 'Application Support', 'com.foxwork.fox-stars-lab.dev', 'fox-stars-lab.sqlite3');
  if (file !== expected) return false;
  try {
    const stat = lstatSync(file);
    return stat.isFile() && stat.nlink === 1 && realpathSync(file) === expected;
  } catch {
    return false;
  }
}
