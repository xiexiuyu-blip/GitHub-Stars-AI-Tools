"""用 Windows Job 的累计进程数捕捉短命子进程，不能当作桌面肉眼观察。"""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import subprocess
import sys

CASE = "inbox_fetch::transport_tests::twenty_sequential_captures_fetch_and_reopen_without_external_tools"


def probe(exe):
    if sys.platform != "win32" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("仅在 Windows 托管 Runner 执行")
    if not exe.is_file() or not exe.resolve().is_relative_to(Path(os.environ["CARGO_TARGET_DIR"]).resolve()):
        raise ValueError("拒绝非本轮 Cargo 产物")
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    handle = wintypes.HANDLE
    kernel.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
    kernel.CreateJobObjectW.restype = handle
    kernel.GetCurrentProcess.argtypes = []
    kernel.GetCurrentProcess.restype = handle
    kernel.AssignProcessToJobObject.argtypes = [handle, handle]
    kernel.QueryInformationJobObject.argtypes = [handle, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
    kernel.CloseHandle.argtypes = [handle]

    class Accounting(ctypes.Structure):
        _fields_ = [(n, ctypes.c_int64) for n in ("user", "kernel", "period_user", "period_kernel")] + [
            (n, wintypes.DWORD) for n in ("page_faults", "total", "active", "terminated")]

    def total():
        result = Accounting()
        if not kernel.QueryInformationJobObject(job, 1, ctypes.byref(result), ctypes.sizeof(result), None):
            raise ctypes.WinError(ctypes.get_last_error())
        return result.total

    job = kernel.CreateJobObjectW(None, None)
    if not job:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if not kernel.AssignProcessToJobObject(job, kernel.GetCurrentProcess()):
            raise ctypes.WinError(ctypes.get_last_error())
        before = total()
        result = subprocess.run([exe, "--exact", CASE], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                encoding="utf-8", errors="replace", timeout=120)
        print(result.stdout)
        result.check_returncode()
        if f"test {CASE} ... ok" not in result.stdout or "1 passed; 0 failed" not in result.stdout:
            raise RuntimeError("未命中 20 条连续收集专项")
        descendants = total() - before - 1
        if descendants != 0:
            raise RuntimeError(f"连续收集期间出现 {descendants} 个额外子进程")
        print("20 条收集：实际 Windows 测试进程的额外子进程 = 0；未观测真实桌面。")
    finally:
        kernel.CloseHandle(job)


if __name__ == "__main__":
    probe(Path(sys.argv[1]))
