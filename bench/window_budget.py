"""Measure the isolated native window and check what the core attributes to it."""
import asyncio
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import statistics
import winreg

import psutil


class Counters(C.Structure):
    # PROCESS_MEMORY_COUNTERS_EX2 adds private resident bytes to EX.
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD), ("other", C.c_size_t * 8),
                ("commit", C.c_size_t), ("resident", C.c_size_t), ("shared_commit", C.c_uint64)]


def bind(dll, name, result, *args):
    f = getattr(dll, name)
    f.restype, f.argtypes = result, args
    return f


kernel = C.WinDLL("kernel32", use_last_error=True)
user = C.WinDLL("user32", use_last_error=True)
open_process = bind(kernel, "OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD)
close_handle = bind(kernel, "CloseHandle", W.BOOL, W.HANDLE)
get_memory = bind(kernel, "K32GetProcessMemoryInfo", W.BOOL, W.HANDLE, C.POINTER(Counters), W.DWORD)
find_window = bind(user, "FindWindowW", W.HWND, W.LPCWSTR, W.LPCWSTR)
window_pid = bind(user, "GetWindowThreadProcessId", W.DWORD, W.HWND, C.POINTER(W.DWORD))
post = bind(user, "PostMessageW", W.BOOL, W.HWND, W.UINT, W.WPARAM, W.LPARAM)


def memory(pid):
    handle = open_process(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle:
        raise C.WinError(C.get_last_error())
    try:
        count = Counters(cb=C.sizeof(Counters))
        if not get_memory(handle, C.byref(count), count.cb):
            raise C.WinError(C.get_last_error())
        return count.resident, count.commit
    finally:
        close_handle(handle)


def check_policy():
    for hive in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        for key in ("UserDataFolder", "AdditionalBrowserArguments", "BrowserExecutableFolder"):
            try:
                with winreg.OpenKey(hive, rf"Software\Policies\Microsoft\Edge\WebView2\{key}"):
                    raise RuntimeError(f"WebView2 policy {key} prevents an isolated budget run")
            except FileNotFoundError:
                pass


async def measure_window(http, exe, port, data, env, core):
    check_policy()
    name = f"utatane-window-{port}"
    if port == 18800 or find_window(name, None):
        raise RuntimeError("A separate native window class is required for the budget")
    env = {k: v for k, v in env.items() if not k.upper().startswith("WEBVIEW2_")}
    env.update(UTATANE_DATA=str(data), UTATANE_PORT=str(port))
    window = psutil.Popen([exe], env=env)
    owned = []

    def hwnd():
        handle, pid = find_window(name, None), W.DWORD()
        if handle and window_pid(handle, C.byref(pid)) and pid.value == window.pid:
            return handle

    def tree():
        return [window, *window.children(recursive=True)]

    async def reported():
        async with http.get("/api/memory") as r:
            r.raise_for_status()
            return (await r.json())["window"]

    try:
        for _ in range(80):
            if window.poll() is not None:
                raise RuntimeError("Budget window exited before WebView2 was ready")
            owned = tree()
            profile = data / "webview"
            for p in owned[1:]:
                if p.name().lower() != "msedgewebview2.exe":
                    continue
                argv = p.cmdline()
                if any(a.startswith("--type=") for a in argv):
                    continue
                if not any(a.lower().startswith("--user-data-dir=") and Path(a.split("=", 1)[1]).resolve().is_relative_to(profile.resolve())
                           for a in argv):
                    raise RuntimeError("Budget window owns a browser outside its test profile")
                break
            else:
                await asyncio.sleep(0.25)
                continue
            if hwnd():
                break
        else:
            raise RuntimeError("The isolated budget window was not ready")

        await asyncio.sleep(10)
        samples = []
        for _ in range(3):
            owned = tree()
            costs = [memory(p.pid) for p in owned]
            total = tuple(sum(x) for x in zip(*costs))
            core_cost = memory(core.pid)
            samples.append((*total, *(x + y for x, y in zip(total, core_cost))))
            await asyncio.sleep(2)
        result = tuple(statistics.median(x) for x in zip(*samples))
        assert abs(await reported() - result[1] / 2**20) < 12, "The core's window memory differs from its own process tree"
        handle = hwnd()
        if not handle or not post(handle, 0x10, 0, 0):  # WM_CLOSE, verified by PID
            raise RuntimeError("Cannot close the owned budget window")
        _, alive = await asyncio.to_thread(psutil.wait_procs, owned, timeout=15)
        if alive or await reported() != 0:
            raise RuntimeError("The closed budget window still shows up in memory")
        return result
    finally:
        for p in reversed(owned or [window]):
            # psutil checks process creation time before killing the PID.
            try:
                p.kill()
            except psutil.NoSuchProcess:
                pass
        await asyncio.to_thread(psutil.wait_procs, owned or [window], timeout=10)
