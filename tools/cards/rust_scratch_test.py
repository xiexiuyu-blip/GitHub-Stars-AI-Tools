"""模拟两个会话、失败和打断，只在本测试的临时目录下注入样本。"""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest


class ScratchTests(unittest.TestCase):
    def test_owns_only_one_run_even_when_child_is_killed(self):
        launcher = Path(__file__).with_name('rust_scratch.py')
        stub = """
import os, signal, sys, tempfile
from pathlib import Path
p = Path(tempfile.gettempdir())
print(p, flush=True)
for name in ('app.db','app.db-wal','app.db-shm','cache','backup'):
    (p/name).write_text('sample')
if sys.argv[1]=='kill':
    os.kill(os.getpid(), signal.SIGKILL)
if sys.argv[1]=='interrupt':
    os.kill(os.getppid(), signal.SIGTERM)
    signal.pause()
sys.exit(int(sys.argv[1]))
"""
        with tempfile.TemporaryDirectory() as root:
            env = dict(os.environ, TMPDIR=root, TEMP=root, TMP=root)
            evidence = Path(root, 'fsl-run-neighbor')
            evidence.mkdir()
            (evidence/'app.db-wal').write_text('keep')

            def execute(case):
                result = subprocess.run([sys.executable, '-B', launcher, sys.executable, '-c', stub, case],
                                        env=env, capture_output=True, text=True, timeout=15)
                return result.returncode, Path(result.stdout.strip())

            with ThreadPoolExecutor(max_workers=4) as workers:
                results = list(workers.map(execute, ['0','1','kill','interrupt']))
            self.assertEqual([r[0] for r in results], [0,1,128+signal.SIGKILL,128+signal.SIGTERM])
            self.assertEqual(len(set(p for _,p in results)), 4)
            for _, path in results:
                self.assertEqual(path.parent.resolve(), Path(root).resolve())
                self.assertFalse(path.exists())
            self.assertEqual((evidence/'app.db-wal').read_text(), 'keep')
            self.assertEqual(list(Path(root).iterdir()), [evidence])
