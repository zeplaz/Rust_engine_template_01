"""Run DamFlood once and grab periodic window stills (PrintWindow) tagged with the dump tick.

Usage: python damshots.py <label> [--until-tick N] [--every S] [--secs S]
Holds debug_runs/sim_review/playcheck.lock like playcheck (waits if held). Runs a private copy of
target/debug/proc_A_dine01.exe + bevy_dylib.dll so a concurrent cargo build is not blocked.
"""
import argparse
import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image

REPO = Path(r"C:\dev_world\gitstuff\Rust_engine_template_01")
SCRATCH = Path(__file__).parent
LOCK = REPO / "debug_runs" / "sim_review" / "playcheck.lock"
DUMP = REPO / "debug_runs" / "sim_run_dump.json"

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32


def find_window(pid: int):
    found = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(hwnd, _):
        p = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(hwnd):
            r = wt.RECT()
            user32.GetClientRect(hwnd, ctypes.byref(r))
            if r.right - r.left > 400:
                found.append(hwnd)
        return True

    user32.EnumWindows(cb, 0)
    return found[0] if found else None


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG),
                ("biPlanes", wt.WORD), ("biBitCount", wt.WORD), ("biCompression", wt.DWORD),
                ("biSizeImage", wt.DWORD), ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG),
                ("biClrUsed", wt.DWORD), ("biClrImportant", wt.DWORD)]


def grab(hwnd) -> Image.Image | None:
    r = wt.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    if w <= 0 or h <= 0:
        return None
    hdc = user32.GetDC(hwnd)
    mdc = gdi32.CreateCompatibleDC(hdc)
    bmp = gdi32.CreateCompatibleBitmap(hdc, w, h)
    gdi32.SelectObject(mdc, bmp)
    # PW_CLIENTONLY | PW_RENDERFULLCONTENT
    ok = user32.PrintWindow(hwnd, mdc, 1 | 2)
    bi = BITMAPINFOHEADER()
    bi.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    bi.biWidth, bi.biHeight, bi.biPlanes, bi.biBitCount = w, -h, 1, 32
    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mdc, bmp, 0, h, buf, ctypes.byref(bi), 0)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mdc)
    user32.ReleaseDC(hwnd, hdc)
    if not ok:
        return None
    return Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")


def dodge_cursor(hwnd) -> None:
    """Edge-scroll pans the map whenever the cursor rests over the window: move it away."""
    pt = wt.POINT()
    user32.GetCursorPos(ctypes.byref(pt))
    r = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    if r.left - 40 <= pt.x <= r.right + 40 and r.top - 40 <= pt.y <= r.bottom + 40:
        w, h = r.right - r.left, r.bottom - r.top
        sw = user32.GetSystemMetrics(0)
        x = pt.x + 60 if pt.x + 60 + w <= sw else max(0, pt.x - 60 - w)
        if r.left <= pt.x <= r.right and x <= pt.x <= x + w:
            x = sw  # no room beside the cursor: park it just off the right edge of the screen
        user32.SetWindowPos(hwnd, 0, x, r.top, 0, 0, 0x0001 | 0x0004 | 0x0010)


def dump_tick(since: float) -> int:
    try:
        if DUMP.stat().st_mtime < since:
            return 0
        return int(json.loads(DUMP.read_text(encoding="utf-8")).get("tick") or 0)
    except (OSError, ValueError):
        return -1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("label")
    ap.add_argument("--until-tick", type=int, default=42500)
    ap.add_argument("--every", type=float, default=20.0)
    ap.add_argument("--secs", type=int, default=4200)
    ap.add_argument("--scenario", default=None)
    ap.add_argument("--bin", default=None, help="reuse this bin_<label> dir instead of copying target/debug")
    ap.add_argument("--shaders", default=None, help="dir of water shaders swapped in for this run only")
    a = ap.parse_args()

    out = SCRATCH / f"shots_{a.label}"
    out.mkdir(parents=True, exist_ok=True)
    while LOCK.exists() and time.time() - LOCK.stat().st_mtime < 3600:
        print("lock held:", LOCK.read_text().strip(), flush=True)
        time.sleep(30)
    LOCK.write_text(f"pid={os.getpid()} started={time.strftime('%H:%M:%S')} (water-visual damshots)")
    try:
        run_dir = SCRATCH / (a.bin or f"bin_{a.label}")
        if not a.bin:
            run_dir.mkdir(exist_ok=True)
            for f in ["proc_A_dine01.exe", "bevy_dylib.dll"]:
                shutil.copy2(REPO / "target" / "debug" / f, run_dir / f)
        swapped = []
        if a.shaders:
            for src in Path(a.shaders).iterdir():
                dst = REPO / "assets" / "shaders" / "water" / src.name
                keep = out / ("keep_" + src.name)
                shutil.copy2(dst, keep)
                swapped.append((keep, dst))
                shutil.copy2(src, dst)
        sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True).stdout.strip()
        dll_dirs = [run_dir, REPO / "target" / "debug" / "deps", Path(sysroot) / "bin"]
        dll_dirs += list((Path(sysroot) / "lib" / "rustlib").glob("*/lib"))
        env = dict(os.environ)
        env.update({
            "RUST_ENGINE_SIM_DUMP": "1", "WORLD_GEN_SEED": "77", "VFX_CAPTURE": "1",
            "VFX_CAPTURE_FRAME": "24000", "VFX_CAPTURE_NO_MACRO_ZOOM": "1",
            "VFX_CAPTURE_VIEW": "voxel", "RUST_BACKTRACE": "1",
        })
        env["PATH"] = os.pathsep.join(str(d) for d in dll_dirs if Path(d).is_dir()) + os.pathsep + env["PATH"]
        started = time.time()
        log = open(out / "run.log", "w", encoding="utf-8", errors="replace")
        cmd = [str(run_dir / "proc_A_dine01.exe"), "--test", "dam", "--stay-open"]
        if a.scenario:
            cmd += ["--scenario", a.scenario]
        proc = subprocess.Popen(cmd,
                                cwd=REPO, env=env, stdout=log, stderr=subprocess.STDOUT)
        print(f"started pid={proc.pid}", flush=True)
        index = []
        try:
            last = 0.0
            while time.time() - started < a.secs and proc.poll() is None:
                time.sleep(0.5)
                hw = find_window(proc.pid)
                if hw is not None:
                    dodge_cursor(hw)
                if time.time() - last < a.every:
                    continue
                last = time.time()
                tick = dump_tick(started)
                hwnd = find_window(proc.pid)
                if hwnd is None:
                    continue
                dodge_cursor(hwnd)
                img = grab(hwnd)
                if img is None:
                    continue
                t = int(time.time() - started)
                name = f"t{t:05d}_tick{tick:06d}.png"
                img.save(out / name)
                index.append({"t": t, "tick": tick, "file": name})
                (out / "index.json").write_text(json.dumps(index, indent=1))
                print(name, flush=True)
                if tick >= a.until_tick:
                    break
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=30)
            log.close()
            if DUMP.exists():
                shutil.copy2(DUMP, out / "sim_run_dump.json")
            for keep, dst in swapped:
                shutil.copy2(keep, dst)
    finally:
        LOCK.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
