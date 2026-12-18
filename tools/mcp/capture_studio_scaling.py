"""Capture the real Studio window at 125% and 150% Tk scaling on Windows."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import sys
import tkinter as tk
import time

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE / "python")]
from art_pipeline_suite.design_lab import DesignLab


def capture_window(root):
    user = c.WinDLL("user32", use_last_error=True)
    gdi = c.WinDLL("gdi32", use_last_error=True)
    def bind(dll, name, result, *args):
        fn = getattr(dll, name)
        fn.restype, fn.argtypes = result, args
        return fn
    parent = bind(user, "GetParent", w.HWND, w.HWND)
    rect_fn = bind(user, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    get_dc = bind(user, "GetDC", w.HDC, w.HWND)
    release = bind(user, "ReleaseDC", c.c_int, w.HWND, w.HDC)
    compatible_dc = bind(gdi, "CreateCompatibleDC", w.HDC, w.HDC)
    bitmap = bind(gdi, "CreateCompatibleBitmap", w.HBITMAP, w.HDC, c.c_int, c.c_int)
    select = bind(gdi, "SelectObject", w.HANDLE, w.HDC, w.HANDLE)
    delete = bind(gdi, "DeleteObject", w.BOOL, w.HANDLE)
    delete_dc = bind(gdi, "DeleteDC", w.BOOL, w.HDC)
    print_window = bind(user, "PrintWindow", w.BOOL, w.HWND, w.HDC, w.UINT)
    class Header(c.Structure):
        _fields_ = [("size", w.DWORD), ("width", w.LONG), ("height", w.LONG),
                    ("planes", w.WORD), ("bits", w.WORD), ("compression", w.DWORD),
                    ("image_size", w.DWORD), ("xppm", w.LONG), ("yppm", w.LONG),
                    ("used", w.DWORD), ("important", w.DWORD)]
    class Info(c.Structure):
        _fields_ = [("header", Header), ("colors", w.DWORD * 3)]
    dib = bind(gdi, "GetDIBits", c.c_int, w.HDC, w.HBITMAP, w.UINT, w.UINT,
               c.c_void_p, c.POINTER(Info), w.UINT)
    hwnd = parent(root.winfo_id()) or root.winfo_id()
    rect = w.RECT()
    if not rect_fn(hwnd, c.byref(rect)):
        raise OSError("GetWindowRect failed")
    width, height = rect.right - rect.left, rect.bottom - rect.top
    dc = get_dc(hwnd)
    mem = compatible_dc(dc)
    bmp = bitmap(dc, width, height)
    if not dc or not mem or not bmp:
        raise OSError("Could not create window bitmap")
    old = select(mem, bmp)
    try:
        if not print_window(hwnd, mem, 2):
            raise OSError("PrintWindow failed")
        select(mem, old)
        info = Info()
        info.header = Header(c.sizeof(Header), width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
        buf = c.create_string_buffer(width * height * 4)
        if not dib(mem, bmp, 0, height, buf, c.byref(info), 0):
            raise OSError("GetDIBits failed")
        return Image.frombytes("RGB", (width, height), buf.raw, "raw", "BGRX")
    finally:
        select(mem, old)
        delete(bmp)
        delete_dc(mem)
        release(hwnd, dc)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=HERE.parents[1] / "debug_runs" / "studio_scaling")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for percent, width, height in ((p, w, h) for p in (125, 150) for w, h in ((1280, 720), (1600, 900), (2560, 1440))):
        root = tk.Tk()
        try:
            root.tk.call("tk", "scaling", percent / 100 * 96 / 72)
            root.maxsize(width + 32, height + 64)
            root.geometry(f"{width}x{height}+20+20")
            lab = DesignLab(root)
            lab.pack(fill="both", expand=True)
            lab.editor()
            root.update()
            lab.shell.relayout()
            root.update()
            deadline = time.monotonic() + 20
            while lab.running or lab.timer:
                if time.monotonic() > deadline:
                    raise TimeoutError("Studio preview did not settle")
                root.update()
                time.sleep(0.01)
            root.update()
            metrics = dict(percent=percent, requested_size=[width, height], scaling=float(root.tk.call("tk", "scaling")),
                           widgets={})
            def visit(widget):
                if widget.winfo_ismapped():
                    metrics["widgets"][str(widget)] = [widget.winfo_rootx(), widget.winfo_rooty(),
                                                        widget.winfo_width(), widget.winfo_height()]
                for child in widget.winfo_children():
                    visit(child)
            visit(root)
            (args.output / f"studio_{percent}_{width}x{height}.json").write_text(json.dumps(metrics, indent=2))
            image = capture_window(root)
            extrema = image.getextrema()
            if not any(hi - lo > 10 for lo, hi in extrema):
                raise RuntimeError("PrintWindow produced a blank image; layout metrics saved")
            path = args.output / f"studio_{percent}_{width}x{height}.png"
            image.save(path)
            print(f"{path} {image.size} Tk scaling={metrics['scaling']}")
        finally:
            root.destroy()


if __name__ == "__main__":
    main()



