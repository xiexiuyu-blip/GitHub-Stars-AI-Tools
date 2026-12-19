"""只持有本次 cargo test 的临时根。即使测试进程异常退出，也不必扫描历史目录。"""
import os
import signal
import subprocess
import sys
import tempfile


def run(command):
    # 让测试进程继承唯一临时根。显式指定的验收结果留在根目录之外。
    with tempfile.TemporaryDirectory(prefix="fsl-run-") as root:
        env = dict(os.environ, TMPDIR=root, TEMP=root, TMP=root)
        child = subprocess.Popen(command, env=env, start_new_session=True)
        previous = {}

        def interrupt(signum, frame):
            if child.poll() is None:
                try:
                    os.killpg(child.pid, signum)
                except ProcessLookupError:
                    pass

        try:
            for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
                previous[sig] = signal.signal(sig, interrupt)
            return child.wait()
        finally:
            for sig, handler in previous.items():
                signal.signal(sig, handler)


if __name__ == "__main__":
    code = run(sys.argv[1:])
    sys.exit(code if code >= 0 else 128 - code)
