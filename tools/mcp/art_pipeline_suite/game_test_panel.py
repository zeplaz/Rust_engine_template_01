"""Review & export · Test in game: what the engine reads of this design, and a real game run.

The run is the heavy job `--test studio` through tools/sim_review/playcheck.py with the design's
massing loaded. It runs on its own worker so exports and previews stay responsive, and only this
section redraws when it finishes.
"""
from __future__ import annotations

import os
import subprocess
import tkinter as tk
from concurrent.futures import ThreadPoolExecutor
from tkinter import ttk

from PIL import Image, ImageTk

from rust_engine_mcp.paths import repo_root
from rust_engine_mcp import game_test as gt

from .aps_tooltips import bind_aps_tooltip

# One game at a time: the machine runs one heavy job at a time.
_RUNNER = ThreadPoolExecutor(max_workers=1)


def _run_game(folder, build):
    proc = subprocess.run(gt.command(build, artifact_dir=folder), cwd=repo_root(), env=gt.environment(folder, os.environ),
                          capture_output=True, text=True, errors="replace", timeout=2400)
    log = (proc.stdout or "") + "\n" + (proc.stderr or "")
    if proc.returncode:
        log += f"\nERROR game process exited with code {proc.returncode}"
    return log


NO_STRIKE = "No strike"


def run_lighting_checks(study, name, times, level, turns, build, close=False, strike=None):
    """Capture each run before another one can replace the shared dump and screenshot."""
    return _capture_series(study, name, [(preset, turns) for preset in times], level, build, close, strike)


def run_facing_checks(study, name, preset, level, build, close=False, strike=None):
    return _capture_series(study, name, [(preset, turn) for turn in range(4)], level, build, close, strike, True)


def _capture_series(study, name, views, level, build, close, strike, facings=False):
    results = []
    for index, (preset, turns) in enumerate(views):
        angle = "facing " if facings else ""
        label = f"{preset} · {level}% · {angle}{turns * 90}°" + (f" · {strike} strike" if strike else "")
        folder, expected = gt.prepare(study, f"{gt.slug(name)[:26]}_{preset}_{level}_{angle.strip()}{turns}_{int(close)}"
                                      + (f"_{strike}" if strike else ""),
                                      time_of_day_secs=gt.LIGHT_TIMES[preset],
                                      light_percent=level, quarter_turns=turns, close=close, strike=strike,
                                      isolated=True)
        try:
            log = _run_game(folder, build and index == 0)
        except (OSError, subprocess.SubprocessError) as exc:
            log = f"ERROR game test could not run · {exc}"
        run = gt.read_run(folder, expected, log)
        result = dict(study=study, run=run, folder=folder, label=label)
        results.append(result)
        (folder/"report.md").write_text(gt.report(f"{name} · {label}", study, gt.coverage(study, run), run),
                                         encoding="utf-8")
        if any(item["status"] == gt.ERROR for item in run["findings"]):
            break
    return results


def shot_caption(shot):
    """Comparison caption: the time preset and the game clock the dump read for that capture."""
    preset = shot["label"].split(" · ")[0]
    if " · facing " in shot["label"]:
        preset += " · " + shot["label"].split(" · ")[2]
    clock = shot["run"].get("clock")
    return f"{preset} · {clock}" if clock else f"{preset} · clock not in dump"


def game_exe_present():
    return (repo_root()/"target"/"debug"/"proc_A_dine01.exe").is_file()


class GameTestSection:
    """Lives inside the Review & export panel. ``lab.game_runs[kind]`` keeps the last run."""

    def __init__(self, lab, host):
        from .design_lab import label, button, INK, MUTED, ACCENT, WARN, CARD
        self.ui = dict(label=label, button=button, INK=INK, MUTED=MUTED, ACCENT=ACCENT, WARN=WARN, CARD=CARD)
        self.lab = lab
        if not hasattr(lab, "game_runs"):
            lab.game_runs = {}
        self.frame = tk.Frame(host, bg=host.cget("bg"))
        self.frame.pack(fill="x", pady=(10, 4))
        self.build = tk.BooleanVar(value=not game_exe_present())
        self.close = tk.BooleanVar(value=True)
        self.preset = tk.StringVar(value=lab.draft.sky)
        self.level = tk.IntVar(value=100)
        self.angle = tk.StringVar(value="0°")
        self.strike = tk.StringVar(value=NO_STRIKE)
        self.photo = None
        self.thumbs = []
        lab.game_test_section = self
        self.fill()

    # ---- drawing ------------------------------------------------------------------------------

    def colour(self, status):
        u = self.ui
        return {gt.READS: u["ACCENT"], gt.PARTLY: u["WARN"], gt.ERROR: u["WARN"]}.get(status, u["MUTED"])

    def row(self, item):
        u = self.ui
        line = tk.Frame(self.frame, bg=self.frame.cget("bg"))
        line.pack(fill="x", pady=2)
        mark = {gt.READS: "✓", gt.PARTLY: "◐", gt.ERROR: "!", gt.MISSING: "○"}.get(item["status"], "·")
        u["label"](line, mark, color=self.colour(item["status"]), bold=True, width=2).pack(side="left", anchor="n")
        body = tk.Frame(line, bg=line.cget("bg"))
        body.pack(side="left", fill="x", expand=True)
        u["label"](body, f"{item['name']} · {item['status']}", color=u["INK"], size=9, bold=True,
                   wraplength=225, justify="left").pack(fill="x")
        detail = item["detail"] + (f"  ({item['plan']})" if item.get("plan") else "")
        u["label"](body, detail, color=u["MUTED"], size=9, wraplength=225, justify="left").pack(fill="x")
        if bay := item.get("bay"):
            u["button"](body, "Show on plan", lambda: self.show_bay(bay)).pack(anchor="w", pady=(2, 0))

    def show_bay(self, bay):
        lab = self.lab
        if lab.flush():
            lab.select("Building", "Plan")
            lab.shell.focus_bay(bay)

    def fill(self):
        for child in self.frame.winfo_children():
            child.destroy()
        u, lab = self.ui, self.lab
        study = lab.draft
        u["label"](self.frame, "Test in game", bold=True, size=11).pack(fill="x")
        u["label"](self.frame, "Before export, check what the game engine reads of this design, then run "
                   "the real game with it to catch errors and missing engine features.",
                   color=u["MUTED"], wraplength=250, justify="left").pack(fill="x", pady=(2, 6))
        last = lab.game_runs.get(lab.kind)
        u["label"](self.frame, "Design capabilities", bold=True).pack(fill="x", pady=(8, 2))
        u["label"](self.frame, "Expected support before running the game.", color=u["MUTED"],
                   size=9, wraplength=250, justify="left").pack(fill="x")
        self.rows = gt.coverage(study)
        for item in self.rows:
            self.row(item)
        if last:
            u["label"](self.frame, "Last game run", bold=True).pack(fill="x", pady=(10, 2))
            u["label"](self.frame, "Run findings include loader hints. Missing measurements remain unknown.",
                       color=u["MUTED"], size=9, wraplength=250, justify="left").pack(fill="x")
            shots = getattr(lab, "game_shots", {}).get(lab.kind, [])
            self.thumbs = []
            if len(shots) > 1:
                # Each capture with the clock the game reported for it, so day, dusk and night compare.
                strip = tk.Frame(self.frame, bg=self.frame.cget("bg"))
                strip.pack(fill="x")
                for shot in shots:
                    cell = tk.Frame(strip, bg=strip.cget("bg"))
                    cell.pack(side="left", expand=True, fill="x", padx=1)
                    capture = shot["run"].get("capture")
                    if capture and os.path.isfile(capture):
                        with Image.open(capture) as img:
                            img.thumbnail((80, 56))
                            photo = ImageTk.PhotoImage(img)
                        self.thumbs.append(photo)
                        pic = tk.Label(cell, image=photo, bg=cell.cget("bg"), cursor="hand2")
                        pic.pack()
                        pic.bind("<Button-1>", lambda _e, item=shot: self.show_shot(item))
                    u["button"](cell, shot_caption(shot), lambda item=shot: self.show_shot(item),
                                selected=shot is last).pack(fill="x")
                if any(shot["run"].get("capture") for shot in shots):
                    from .game_capture_review import open_capture_review
                    u["button"](self.frame, "Review captures",
                                 lambda: open_capture_review(self.frame, shots)).pack(fill="x", pady=(2, 0))
            if last.get("label"):
                u["label"](self.frame, last["label"], size=9).pack(fill="x")
            if last["study"] != study:
                u["label"](self.frame, "Draft changed since this run", color=u["WARN"], size=9).pack(fill="x")
            for item in last["run"]["findings"]:
                self.row(item)
            if last["run"]["capture"]:
                img = Image.open(last["run"]["capture"])
                img.thumbnail((250, 180))
                self.photo = ImageTk.PhotoImage(img)
                pic = tk.Label(self.frame, image=self.photo, bg=self.frame.cget("bg"), cursor="hand2")
                pic.pack(pady=(4, 0))
                pic.bind("<Button-1>", lambda _e: os.startfile(last["run"]["capture"]))
                clock = last["run"].get("clock")
                asked = last["run"].get("clock_requested")
                u["label"](self.frame, (f"Game clock {clock}" if clock else "Game clock not in dump")
                           + (f" · asked {asked}" if asked else ""), color=u["MUTED"], size=9).pack(pady=(0, 4))
        u["label"](self.frame, "Time and facing", bold=True).pack(fill="x", pady=(8, 2))
        controls = tk.Frame(self.frame, bg=self.frame.cget("bg"))
        controls.pack(fill="x")
        for title, variable, choices in (("Time preset", self.preset, tuple(gt.LIGHT_TIMES)),
                                          ("Facing", self.angle, ("0°", "90°", "180°", "270°"))):
            field = tk.Frame(controls, bg=controls.cget("bg"))
            field.pack(side="left", fill="x", expand=True, padx=2)
            u["label"](field, title, size=9).pack(fill="x")
            ttk.Combobox(field, state="readonly", textvariable=variable,
                         values=choices, width=8).pack(fill="x", expand=True)
        u["label"](self.frame, "Sun and ambient light (%)", size=9).pack(fill="x", pady=(4, 0))
        tk.Scale(self.frame, from_=0, to=200, resolution=10, orient="horizontal",
                 variable=self.level, bg=self.frame.cget("bg"), fg=u["INK"],
                 troughcolor=u["CARD"], highlightthickness=0).pack(fill="x")
        u["label"](self.frame, "In the plot, End cycles time. Page Up and Page Down change light by 10%.",
                   color=u["MUTED"], size=9, wraplength=245, justify="left").pack(fill="x")
        u["label"](self.frame, "Strike", size=9).pack(fill="x", pady=(4, 0))
        strike = ttk.Combobox(self.frame, state="readonly", textvariable=self.strike,
                              values=(NO_STRIKE, *gt.warhead_ids()), width=12)
        strike.pack(fill="x")
        bind_aps_tooltip(strike, "studio_game_strike")
        tk.Checkbutton(self.frame, text="Close view of power states", variable=self.close,
                       bg=self.frame.cget("bg"), fg=u["INK"], selectcolor=u["CARD"],
                       activebackground=self.frame.cget("bg"), activeforeground=u["INK"],
                       anchor="w").pack(fill="x")
        tk.Checkbutton(self.frame, text="Build the game first (several minutes)", variable=self.build,
                       bg=self.frame.cget("bg"), fg=u["INK"], selectcolor=u["CARD"],
                       activebackground=self.frame.cget("bg"), activeforeground=u["INK"],
                       anchor="w").pack(fill="x", pady=(8, 0))
        running = getattr(lab, "game_test_job", None) is not None
        self.run_button = u["button"](self.frame, "Game is running…" if running else "Run game test",
                                      self.run, selected=True, state="disabled" if running else "normal")
        self.run_button.pack(fill="x", pady=4)
        bind_aps_tooltip(self.run_button, "studio_game_test")
        self.compare_button = u["button"](self.frame, "Compare day, dusk and night",
                                          lambda: self.run(compare=True),
                                          state="disabled" if running else "normal")
        self.compare_button.pack(fill="x", pady=2)
        self.facing_button = u["button"](self.frame, "Compare four facings",
                                          lambda: self.run(facings=True),
                                          state="disabled" if running else "normal")
        self.facing_button.pack(fill="x", pady=2)
        u["button"](self.frame, "Copy engine gap report", self.copy_report).pack(fill="x", pady=2)
        if last:
            u["button"](self.frame, "Open test folder", lambda: os.startfile(last["folder"])).pack(fill="x", pady=2)

    # ---- actions ------------------------------------------------------------------------------

    def report_text(self):
        lab = self.lab
        last = lab.game_runs.get(lab.kind)
        run = last["run"] if last and last["study"] == lab.draft else None
        return gt.report(lab.names.get(lab.kind, "Untitled"), lab.draft, self.rows, run)

    def copy_report(self):
        self.lab.clipboard_clear()
        self.lab.clipboard_append(self.report_text())
        self.lab.status.set("Copied the engine gap report")

    def show_shot(self, shot):
        self.lab.game_runs[self.lab.kind] = shot
        self.fill()

    def run(self, compare=False, facings=False):
        lab = self.lab
        if not lab.flush() or getattr(lab, "game_test_job", None) is not None:
            return
        study, kind = lab.draft, lab.kind
        name = lab.names.get(kind, "Untitled building")
        times = tuple(gt.LIGHT_TIMES) if compare else (self.preset.get(),)
        build = self.build.get()
        turns = int(self.angle.get().rstrip("°")) // 90
        strike = None if self.strike.get() == NO_STRIKE else self.strike.get()
        if facings:
            job = _RUNNER.submit(run_facing_checks, study, name, self.preset.get(),
                                 self.level.get(), build, self.close.get(), strike)
        else:
            job = _RUNNER.submit(run_lighting_checks, study, name, times,
                                 self.level.get(), turns, build, self.close.get(), strike)
        lab.game_test_job = job
        self.compare_button.configure(state="disabled")
        self.facing_button.configure(state="disabled")
        lab.status.set("Building and running the game…" if build else "Running the game with this design…")
        self.run_button.configure(text="Game is running…", state="disabled")

        def done():
            if not job.done():
                lab.after(500, done)
                return
            lab.game_test_job = None
            try:
                shots = job.result()
                if not hasattr(lab, "game_shots"):
                    lab.game_shots = {}
                lab.game_shots[kind] = shots
                lab.game_runs[kind] = shots[-1]
                findings = [f for shot in shots for f in shot["run"]["findings"]]
                problems = sum(f["status"] == gt.ERROR for f in findings)
                partial = sum(f["status"] == gt.PARTLY for f in findings)
                ignored = sum(f["status"] == gt.MISSING for f in findings)
                unmeasured = sum(f["status"] == gt.NOT_IN_DUMP for f in findings)
                if problems or partial or ignored or unmeasured:
                    summary = " · ".join(filter(None, (
                        f"{problems} problem(s)" if problems else "",
                        f"{partial} partly" if partial else "",
                        f"{ignored} ignored" if ignored else "",
                        f"{unmeasured} unmeasured" if unmeasured else "",
                    )))
                elif findings:
                    summary = f"{len(shots)} run(s), all findings read clean"
                else:
                    summary = "no findings"
                lab.status.set(f"Game test finished · {summary}. Review the run below.")
            except Exception as exc:
                lab.status.set(f"Game test failed · {exc}")
            # Redraw only the section on screen now (the page may have been rebuilt meanwhile).
            section = getattr(lab, "game_test_section", None)
            if section is not None and section.frame.winfo_exists():
                section.fill()
        done()
