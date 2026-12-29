"""Materials workspace wall inspector (B2.7–B2.9). Applied overrides are saved with the project and published with the building.

Pick a wall in the plan (or pass ``face`` from a draft hit), choose Section / Brush / Elevation / Building
scope, see every affected face listed and highlighted before Apply. Facade styles (blank, single, paired,
divided, ribbon, gabled opening, infill) are wall-finish styles; door faces keep their structural opening.
Resolution is base facade → local override → reset. Library, generator, local texture and sign editing share
this inspector; signs are anchored overlays checked for bounds, layering, font, atlas and damage visibility.
"""
from dataclasses import replace
from pathlib import Path
from . import aps_theme as theme
from .studio_shell import follow_popup_rules
import tkinter as tk
from tkinter import ttk, filedialog, messagebox

from PIL import ImageTk
from rust_engine_mcp.design_study import FACADES, read_project
from rust_engine_mcp import study_materials as sm
from rust_engine_mcp.study_wall_finish import (
    Finish, WINDOWS, SIDES, SCOPES, decode, encode, faces, sample, targets, sign_stroke,
)


def open_editor(lab, presets, channels, face=None):
    from .design_lab import surface_choices
    study = lab.draft
    walls = faces(study)
    if not walls:
        messagebox.showinfo("Wall study", "Build at least one wall in Plan first.", parent=lab)
        return
    win = tk.Toplevel(lab)
    win.title("Materials   /   wall study")
    win.transient(lab.winfo_toplevel())
    win.grab_set()
    win.columnconfigure(0, weight=1)
    win.rowconfigure(1, weight=1)
    layers = {(x,y,z,side): finish for x,y,z,side,finish in study.wall_finishes}
    undo = []
    active = tuple(face) if face is not None and tuple(face) in walls else next(iter(walls))
    scope = tk.StringVar(win, "Section")
    level = tk.StringVar(win, str(active[2]+1))
    channel = tk.StringVar(win, "Lit")
    material = tk.StringVar(win)
    opening = tk.StringVar(win)
    text = tk.StringVar(win)
    caption = tk.StringVar(win)
    status = tk.StringVar(win)
    facade = tk.StringVar(win, study.facade)
    checks = tk.StringVar(win)
    source = tk.StringVar(win)
    ink = set()
    stroke = [None]
    hit = {}
    surface = study.surface
    original = layers.copy()
    toolbar = ttk.Frame(win, padding=8)
    toolbar.grid(row=0, columnspan=2, sticky="ew")
    plan = tk.Canvas(win, width=450, height=430, bg=theme.COLOR_PREVIEW_PLACEHOLDER, highlightthickness=0)
    plan.grid(row=1, column=0, sticky="nsew", padx=8)
    panel = ttk.Frame(win, padding=8)
    panel.grid(row=1, column=1, sticky="n")
    ttk.Label(panel, textvariable=caption).pack(anchor="w")
    preview = ttk.Label(panel)
    preview.pack(pady=5)
    controls = ttk.Frame(panel)
    controls.pack(fill="x")
    ttk.Label(panel, text="Sign   /   16 characters and 16 × 8 pixels").pack(anchor="w", pady=(8,2))
    ttk.Entry(panel, textvariable=text).pack(fill="x")
    grid = tk.Canvas(panel, width=192, height=96, bg=theme.COLOR_INPUT_BG, highlightthickness=0)
    grid.pack(anchor="w", pady=4)
    ttk.Label(panel, textvariable=checks, wraplength=330, justify="left").pack(anchor="w")
    local = ttk.Frame(panel)
    local.pack(fill="x")
    ttk.Label(panel, textvariable=source, wraplength=330, justify="left").pack(anchor="w", pady=(6, 0))
    ttk.Label(panel, text="Select a wall on the plan to inspect its finish.", wraplength=330,
              justify="left").pack(anchor="w", pady=(4, 0))
    ttk.Label(panel, text="Affected before Apply").pack(anchor="w", pady=(6, 0))
    affected = tk.Listbox(panel, height=6, width=44, exportselection=False)
    affected.pack(fill="x")
    ttk.Label(panel, text="Orphaned overrides (wall no longer exists)").pack(anchor="w", pady=(6, 0))
    orphans = tk.Listbox(panel, height=3, width=44, exportselection=False)
    orphans.pack(fill="x")
    lab.material_editor = win
    bar = ttk.Frame(win, padding=8)
    bar.grid(row=2, columnspan=2, sticky="ew")
    ttk.Label(win, textvariable=status, wraplength=760).grid(row=3,columnspan=2,sticky="w",padx=8)
    ttk.Label(win, text="Apply locally, then update the draft. Local walls are saved with the design and published with the building.",
              padding=8).grid(row=4,columnspan=2,sticky="w")

    def choice(parent, title, var, values, callback):
        ttk.Label(parent, text=title).pack(side="left", padx=(4,2))
        box = ttk.Combobox(parent, state="readonly", values=values, textvariable=var,
                           width=max(6,max(map(lambda s: len(str(s)), values))))
        box.pack(side="left")
        box.bind("<<ComboboxSelected>>", callback)

    def button(parent, label, callback):
        ttk.Button(parent, text=label, command=callback).pack(side="left", padx=2)

    def finish():
        return Finish(surface, opening.get(), text.get(), tuple(sorted(ink)))

    def render(*_):
        grid.delete("all")
        for i in range(128):
            x,y = i%16*12,i//16*12
            grid.create_rectangle(x,y,x+12,y+12,outline=theme.COLOR_OUTLINE,
                                  fill=theme.COLOR_WARN if i in ink else theme.COLOR_INPUT_BG)
        try:
            image = sample(replace(study, facade=facade.get()), finish(), walls[active], channel.get())
        except ValueError as err:
            status.set(str(err))
            return
        preview.image = ImageTk.PhotoImage(image, master=win)
        preview.configure(image=preview.image)
        try:
            found = sm.sign_checks(study, active, finish())
        except ValueError as err:
            found = [dict(check="sign", severity="error", text=str(err))]
        checks.set("\n".join(("✖ " if c["severity"] == "error" else "! " if c["severity"] == "warn" else "· ")
                              + f"{c['check']}: {c['text']}" for c in found))
        here = layers.get(active)
        source.set("Resolved from · " + ("local override" if here else f"base facade {facade.get()}")
                   + ("   ·   door face keeps its structural opening" if walls[active] else ""))
        missing = len(layers.keys()-walls.keys())
        status.set(f"{len(layers)} local overrides · {missing} orphaned · Click a wall edge to inspect. "
                   "Picking another wall keeps your changes to this one. Brush paints on drag. Right click erases pixels.")
        x,y,z,side = active
        caption.set(f"Bay {x+1}, {y+1}   /   {SIDES[side]}   /   level {z+1}"
                    + ("   /   protected door" if walls[active] else ""))

    def draw(*_):
        plan.delete("all")
        hit.clear()
        pitch = min((max(1,plan.winfo_width())-30)/study.width,
                    (max(1,plan.winfo_height())-30)/study.depth)
        if pitch <= 0:
            return
        z = int(level.get())-1
        for (x,y),h in study.heights().items():
            if h>z:
                a,b = 15+x*pitch,15+y*pitch
                plan.create_rectangle(a,b,a+pitch,b+pitch,fill=theme.COLOR_SELECT_BG,outline=theme.COLOR_SASH_DARK)
        marked = targets(walls,active,scope.get())
        affected.delete(0, "end")
        for k in sorted(marked, key=lambda k: (k[2], k[3], k[1], k[0])):
            affected.insert("end", sm.face_label(k) + ("   ·   door opening kept" if walls[k] else "")
                            + ("   ·   overridden" if k in layers else ""))
        affected.insert(0, f"{len(marked)} face{'s' if len(marked) != 1 else ''} · scope {scope.get()}")
        orphans.delete(0, "end")
        for k in sorted(layers.keys() - walls.keys()):
            orphans.insert("end", sm.face_label(k))
        for key in walls:
            x,y,f,side = key
            if z != f:
                continue
            a,b = 15+x*pitch,15+y*pitch
            c,d = a+pitch,b+pitch
            line = ((c,b,c,d),(a,d,c,d),(a,b,a,d),(a,b,c,b))[side]
            color = (theme.COLOR_WARN if key in marked else theme.COLOR_PASS if key in layers else theme.COLOR_TEXT_SUBTLE)
            dash = (2, 2) if key in marked else () if key in layers else (6, 3)
            item = plan.create_line(*line,fill=color,width=5,dash=dash,activefill=theme.COLOR_INPUT_BG)
            hit[item] = key

    def settle():
        """Keep unapplied edits on the wall they were made for. False when they cannot be used."""
        nonlocal layers
        held = layers.get(active)
        try:
            value = finish()
            errors = [c["text"] for c in sm.sign_checks(study, active, value) if c["severity"] == "error"]
        except ValueError as err:
            errors = [str(err)]
        if errors:
            status.set(f"Fix this wall first: {errors[0]}")
            return False
        if walls[active]:
            value = replace(value, window="Inherited")
        if value != (held or Finish(study.surface)):
            remember()
            layers[active] = value
        return True

    def inspect(key):
        nonlocal active, surface
        active = key
        value = layers.get(active, Finish(study.surface))
        surface = value.surface
        material.set(surface.material)
        opening.set(value.window)
        ink.clear()
        ink.update(value.pixels)
        text.set(value.sign)
        draw()
        render()

    def remember():
        undo.append(layers.copy())
        del undo[:-50]

    def paint(key, reset=False, snapshot=True):
        nonlocal active
        try:
            value = None if reset else finish()
        except ValueError as err:
            status.set(str(err))
            return
        if value is not None and any(c["severity"] == "error" for c in sm.sign_checks(study, key, value)):
            status.set("Fix the sign before applying: it does not fit its panel.")
            return
        if snapshot:
            remember()
        active = key
        for target in targets(walls,active,scope.get()):
            if reset:
                layers.pop(target,None)
            else:
                # Structural openings stay: a door face never takes a window style.
                layers[target] = replace(value, window="Inherited") if walls[target] else value
        inspect(active)

    def pick(event, drag=False):
        for item in reversed(plan.find_overlapping(event.x-3,event.y-3,event.x+3,event.y+3)):
            if item in hit:
                if scope.get()=="Brush":
                    paint(hit[item], snapshot=not drag)
                elif not drag and hit[item] != active and settle():
                    inspect(hit[item])
                break

    def floor(_):
        if settle():
            inspect(next(k for k in walls if k[2]+1 == int(level.get())))
        else:
            level.set(str(active[2]+1))

    def preset(_):
        nonlocal surface
        cols,rows,joint,stagger = presets.get(material.get(),
                                              (surface.columns,surface.rows,surface.joint,surface.stagger))
        surface = replace(surface,material=material.get(),columns=cols,rows=rows,joint=joint,stagger=stagger)
        render()

    def generate():
        nonlocal surface
        surface = replace(surface,seed=(surface.seed+1)%1000000)
        render()

    def texture():
        nonlocal surface
        path = filedialog.askopenfilename(parent=win,title="Texture project",filetypes=[("Studio project","*.json")])
        if path:
            try:
                surface = read_project(Path(path))[0].surface
                material.set(surface.material)
                render()
            except (ValueError,TypeError,KeyError,OSError) as err:
                status.set(str(err))

    def dot(event, erase=False, begin=False):
        if 0<=event.x<192 and 0<=event.y<96:
            point = event.x//12 + 16*(event.y//12)
            previous = point if begin or stroke[0] is None else stroke[0]
            for pixel in sign_stroke(previous, point):
                (ink.discard if erase else ink.add)(pixel)
            stroke[0] = point
            render()
        else:
            stroke[0] = None

    def restore():
        nonlocal layers
        if undo:
            layers = undo.pop()
            inspect(active)

    def file_op(mode):
        nonlocal layers
        try:
            if mode=="open":
                name = filedialog.askopenfilename(parent=win,filetypes=[("Wall study","*.walls.json")])
                if name:
                    new = decode(Path(name).read_text(encoding="utf8"))
                    remember()
                    layers = new
                    inspect(active)
            elif mode=="save":
                name = filedialog.asksaveasfilename(parent=win,defaultextension=".walls.json",
                                                    filetypes=[("Wall study","*.walls.json")])
                if name:
                    Path(name).write_text(encode(layers),encoding="utf8")
                    status.set(f"Saved {len(layers)} applied overrides to {name}")
            else:
                name = filedialog.asksaveasfilename(parent=win,defaultextension=".png",
                                                    filetypes=[("Wall sample","*.png")])
                if name:
                    sample(study,finish(),walls[active],channel.get()).save(name)
        except (OSError,KeyError,TypeError,ValueError) as err:
            messagebox.showerror("Wall study", str(err), parent=win)

    def clear():
        if layers and messagebox.askyesno("Clear local walls",
                "Remove all local finishes, windows and signs, including orphaned walls?",parent=win):
            remember()
            layers.clear()
            inspect(active)

    def close(commit=False, use_base=False):
        # A finish that becomes the base needs no override of its own.
        only_base = use_base and opening.get() == "Inherited" and not text.get() and not ink
        kept = only_base or settle()
        if commit and not kept:
            return
        if not commit and (not kept or layers != original or facade.get() != study.facade) and not messagebox.askyesno("Uncommitted walls",
                "Leave the building draft unchanged and discard picker edits?", parent=win):
            return
        if commit:
            try:
                draft = replace(study,surface=surface if use_base else study.surface,facade=facade.get(),
                                wall_finishes=tuple((*k,v) for k,v in sorted(layers.items())))
            except ValueError as err:
                messagebox.showerror("Invalid wall",str(err),parent=win)
                return
            lab.commit(draft,True)
        win.destroy()

    def compare():
        try:
            before, after = sm.before_after(replace(study, facade=facade.get(),
                                                    wall_finishes=tuple((*k, v) for k, v in sorted(layers.items()))),
                                            active, finish(), channel.get())
        except ValueError as err:
            status.set(str(err))
            return
        top = tk.Toplevel(win)
        top.transient(win)
        top.title(f"Before / after · fixed sun {sm.FIXED_AZIMUTH}° · {sm.face_label(active)}")
        for title, image in (("Before", before), ("After", after)):
            frame = ttk.Frame(top, padding=6)
            frame.pack(side="left")
            ttk.Label(frame, text=title).pack()
            photo = ImageTk.PhotoImage(image, master=top)
            holder = ttk.Label(frame, image=photo)
            holder.image = photo
            holder.pack()
        follow_popup_rules(top, focus=top)

    def reset_orphans():
        lost = layers.keys() - walls.keys()
        if lost:
            remember()
            for k in lost:
                layers.pop(k, None)
            inspect(active)

    choice(toolbar,"Base facade",facade,FACADES,render)
    choice(toolbar,"Storey", level, sorted({k[2]+1 for k in walls}), floor)
    choice(toolbar,"Apply to",scope,SCOPES,draw)
    choice(toolbar,"Channel",channel,channels,render)
    button(toolbar,"Update draft + use finish as base",lambda: close(True,True))
    choice(controls,"Finish",material,surface_choices(),preset)
    choice(controls,"Facade style",opening,WINDOWS,render)
    button(local,"New seed",generate)
    button(local,"Load texture",texture)
    button(local,"Apply locally",lambda: paint(active))

    def open_material():
        from . import studio_links
        from .design_lab import is_library
        picked = surface.material
        if not is_library(picked):
            status.set("This finish is a built-in pattern. It has no page in Materials.")
            return
        close()  # asks before it drops wall edits
        if not win.winfo_exists():
            studio_links.open(lab, "material", picked)

    button(local,"Open material",open_material)
    button(bar,"Reset scope",lambda: paint(active,reset=True))
    button(bar,"Clear overrides",clear)
    button(bar,"Reset orphans",reset_orphans)
    button(bar,"Before / after",compare)
    button(bar,"Undo",restore)
    button(bar,"Open study",lambda:file_op("open"))
    button(bar,"Save applied",lambda:file_op("save"))
    button(bar,"Save sample PNG",lambda:file_op("png"))
    button(bar,"Cancel",close)
    # The one main button: it keeps the work.
    ttk.Style(win).configure("Main.TButton", background=theme.COLOR_ACCENT, foreground=theme.COLOR_PANEL_BG,
                             font=theme.FONT_UI_BOLD)
    ttk.Style(win).map("Main.TButton", background=[("active", theme.COLOR_ACCENT)])
    ttk.Button(bar, text="Update draft", style="Main.TButton", command=lambda: close(True)).pack(side="right", padx=2)
    text.trace_add("write",render)
    grid.bind("<Button-1>",lambda e:dot(e,begin=True))
    grid.bind("<B1-Motion>",dot)
    grid.bind("<Button-3>",lambda e:dot(e,True,True))
    grid.bind("<B3-Motion>",lambda e:dot(e,True))
    grid.bind("<ButtonRelease-1>",lambda _:stroke.__setitem__(0,None))
    grid.bind("<ButtonRelease-3>",lambda _:stroke.__setitem__(0,None))
    plan.bind("<Configure>",draw)
    plan.bind("<Button-1>",pick)
    plan.bind("<B1-Motion>",lambda e:pick(e,True))
    win.protocol("WM_DELETE_WINDOW",close)
    win.bind("<Escape>",lambda _: close())
    inspect(active)
    first = next(w for w in toolbar.winfo_children() if isinstance(w, ttk.Combobox))
    follow_popup_rules(win, focus=first)
