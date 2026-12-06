"""Run the water lab with the 1x-window scenario and grab frame bursts for GIFs.

Usage: python lab_gif.py <label> [--bin DIR] [--windows a-b,c-d,...] [--fps 8] [--secs 1500]
Bursts are saved while the dump tick is inside a window; one GIF per window is written at the end.
Holds the playcheck lock like damshots.py (waits if held).
"""
import argparse
import ctypes
import json
import os
import shutil
import subprocess
import time
from pathlib import Path

from PIL import Image

import damshots as ds

SCRATCH = Path(__file__).parent


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("label")
    ap.add_argument("--bin", default=None)
    ap.add_argument("--windows", default="1440-1660,1920-2140,7200-7420")
    ap.add_argument("--fps", type=float, default=8.0)
    ap.add_argument("--secs", type=int, default=1500)
    ap.add_argument("--size", default="1600x900")
    ap.add_argument("--zoom", type=int, default=0, help="mouse-wheel notches posted to the window (no real cursor move)")
    ap.add_argument("--at", default="745,350", help="client x,y to zoom toward")
    ap.add_argument("--shaders", default=None, help="dir of water shaders swapped in for this run only")
    a = ap.parse_args()
    wins = [tuple(int(x) for x in w.split("-")) for w in a.windows.split(",")]
    out = SCRATCH / f"gif_{a.label}"
    out.mkdir(parents=True, exist_ok=True)
    while ds.LOCK.exists() and time.time() - ds.LOCK.stat().st_mtime < 3600:
        print("lock held:", ds.LOCK.read_text().strip(), flush=True)
        time.sleep(2)
    ds.LOCK.write_text(f"pid={os.getpid()} started={time.strftime('%H:%M:%S')} (water-visual lab_gif)")
    try:
        run_dir = SCRATCH / (a.bin or f"bin_{a.label}")
        if not a.bin:
            run_dir.mkdir(exist_ok=True)
            for f in ["proc_A_dine01.exe", "bevy_dylib.dll"]:
                shutil.copy2(ds.REPO / "target" / "debug" / f, run_dir / f)
        sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True).stdout.strip()
        dll_dirs = [run_dir, ds.REPO / "target" / "debug" / "deps", Path(sysroot) / "bin"]
        dll_dirs += list((Path(sysroot) / "lib" / "rustlib").glob("*/lib"))
        env = dict(os.environ)
        env.update({"RUST_ENGINE_SIM_DUMP": "1", "RUST_BACKTRACE": "1", "VFX_CAPTURE": "1", "WORLD_GEN_SEED": "77",
                    "VFX_CAPTURE_VIEW": "voxel", "VFX_CAPTURE_FRAME": "999999", "VFX_CAPTURE_NO_MACRO_ZOOM": "1"})
        swapped = []
        if a.shaders:
            for src in Path(a.shaders).iterdir():
                dst = ds.REPO / "assets" / "shaders" / "water" / src.name
                keep = out / ("keep_" + src.name)
                shutil.copy2(dst, keep)
                swapped.append((keep, dst))
                shutil.copy2(src, dst)
        env["PATH"] = os.pathsep.join(str(d) for d in dll_dirs if Path(d).is_dir()) + os.pathsep + env["PATH"]
        started = time.time()
        log = open(out / "run.log", "w", encoding="utf-8", errors="replace")
        cmd = [str(run_dir / "proc_A_dine01.exe"), "--test", "waterlab", "--stay-open",
               "--scenario", str(SCRATCH / "lab_gif.scenario.ron")]
        proc = subprocess.Popen(cmd, cwd=ds.REPO, env=env, stdout=log, stderr=subprocess.STDOUT)
        print(f"started pid={proc.pid}", flush=True)
        w, h = (int(v) for v in a.size.split("x"))
        sized = False
        zoomed = a.zoom == 0
        frames = {i: [] for i in range(len(wins))}
        last_tick, last_poll, last_slow = 0, 0.0, 0.0
        try:
            while time.time() - started < a.secs and proc.poll() is None:
                hw = ds.find_window(proc.pid)
                if hw is None:
                    time.sleep(0.5)
                    continue
                if not sized:
                    ds.user32.SetWindowPos(hw, 0, 0, 0, w, h, 0x0004 | 0x0010 | 0x0002)
                    sized = True
                ds.dodge_cursor(hw)
                if not zoomed and last_tick > 100:
                    cx, cy = (int(v) for v in a.at.split(","))
                    ds.user32.PostMessageW(hw, 0x0200, 0, (cy << 16) | cx)  # WM_MOUSEMOVE (client)
                    pt = ds.wt.POINT(cx, cy)
                    ds.user32.ClientToScreen(hw, ctypes.byref(pt))
                    for _ in range(a.zoom):
                        ds.user32.PostMessageW(hw, 0x020A, (120 << 16), ((pt.y & 0xFFFF) << 16) | (pt.x & 0xFFFF))
                        time.sleep(0.15)
                    zoomed = True
                now = time.time()
                if now - last_poll > 0.5:
                    t = ds.dump_tick(started)
                    if t > 0:
                        last_tick = t
                    last_poll = now
                win = next((i for i, (lo, hi) in enumerate(wins) if lo <= last_tick <= hi), None)
                if win is None:
                    if now - last_slow > 15:
                        last_slow = now
                        img = ds.grab(hw)
                        if img:
                            img.save(out / f"slow_t{int(now - started):05d}_tick{last_tick:06d}.png")
                        print(f"tick {last_tick}", flush=True)
                    if last_tick > max(hi for _, hi in wins):
                        break
                    time.sleep(0.25)
                    continue
                t0 = time.time()
                img = ds.grab(hw)
                if img:
                    name = f"w{win}_{len(frames[win]):04d}_tick{last_tick:06d}.png"
                    img.save(out / name)
                    frames[win].append(name)
                time.sleep(max(0.0, 1.0 / a.fps - (time.time() - t0)))
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=30)
            log.close()
            if ds.DUMP.exists():
                shutil.copy2(ds.DUMP, out / "sim_run_dump.json")
            for keep, dst in swapped:
                shutil.copy2(keep, dst)
        (out / "frames.json").write_text(json.dumps({"windows": wins, "frames": frames}, indent=1))
        for i, names in frames.items():
            if not names:
                continue
            ims = [Image.open(out / n).convert("RGB") for n in names]
            ims = [im.resize((im.width // 2, im.height // 2), Image.LANCZOS) for im in ims]
            ims[0].save(out / f"window{i}_{wins[i][0]}-{wins[i][1]}.gif", save_all=True,
                        append_images=ims[1:], duration=int(1000 / a.fps), loop=0)
            print("gif", i, len(names), flush=True)
    finally:
        ds.LOCK.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
