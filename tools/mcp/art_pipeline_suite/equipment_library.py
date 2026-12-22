"""Process equipment browser and placed-instance inspector (B2.5, B2.6).

Library mode: required / installed / optional filters, search by function or kit, grouping by family,
recipe slot, model or variant, cards with scale, metric dimensions, connection types, capacity (or the
missing kit field), mount, clearance, ports, missing dependencies, geometry and finish, and a ghost of
the occupied area and connectors in the chosen material. Instance mode edits one placed piece by its
stable instance id: swap, turn, move, finish, reset, remove; lost connections are listed before a
replacement and every edit is labelled Cosmetic or Simulation before Apply.
"""
from . import aps_theme as theme
from dataclasses import replace
import tkinter as tk
from tkinter import ttk

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_equipment_browser as eb
from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp.study_instances import id_at, index_of_id


def _preview(canvas, piece, turn, finish):
    """Draw the same rotated, material-resolved kit geometry as the building draft."""
    canvas.delete("all")
    w, d = se.footprint(piece, turn)
    w, d = w * se.BAY_M, d * se.BAY_M
    base = [(0, 0, 0), (w, 0, 0), (w, -d, 0), (0, -d, 0)]
    faces = list(se.piece_quads(piece, 0, 0, turn, 0, finish or True))

    def project(x, y, z):
        return (x + y) * .866, (x - y) * .5 - z

    points = [project(*p) for p in base + [v for _, face in faces for v in face]]
    xs, ys = zip(*points)
    scale = min(288 / (max(xs) - min(xs)), 182 / (max(ys) - min(ys)))

    def screen(p):
        x, y = project(*p)
        return 160 + scale * (x - (min_x + max_x) / 2), 106 + scale * (y - (min_y + max_y) / 2)

    min_x, max_x, min_y, max_y = min(xs), max(xs), min(ys), max(ys)
    canvas.create_polygon([screen(p) for p in base], fill=theme.COLOR_PANE_BG, outline=theme.COLOR_LANE_LANDSCAPE)
    for material, face in sorted(faces, key=lambda f: sum(x - y + z for x, y, z in f[1])):
        rgb = se.finish_rgb(material if isinstance(material, str) else None)
        a, b, c = face[:3]
        u, v = [[p[i] - a[i] for i in range(3)] for p in (b, c)]
        normal = [u[i-2] * v[i-1] - u[i-1] * v[i-2] for i in range(3)]
        shade = .62 + .55 * abs(normal[2] - .6 * normal[1]) / (sum(map(abs, normal)) or 1)
        color = "#%02x%02x%02x" % tuple(min(255, int(k * shade)) for k in rgb)
        canvas.create_polygon([screen(p) for p in face], fill=color)
    for port in piece.get("ports", []):
        x, y, z = port["local_m"]
        x, y = se.rotate_point(piece, x, y, turn)
        a, b = screen((x, -y, z))
        canvas.create_oval(a-3, b-3, a+3, b+3, fill=theme.COLOR_WARN, outline=theme.COLOR_TEXT_BODY)




def finish_ids(lab):
    """Finish label -> material id. Built here when the Plan toolbox has not built it yet."""
    ids = getattr(lab, "finish_ids", None)
    if not ids:
        ids = {se.finish_label(None): None}
        ids.update({se.finish_label(m): m for m in se.finish_choices()})
        lab.finish_ids = ids
    return ids


def card_text(c) -> str:
    """Library card body: one fact per line, metric units, unknowns named."""
    w, d, h = c["dims_m"]
    ports = ", ".join(f"{p['kind']} {p['facing']}" for p in c["ports"]) or "none"
    lines = [f"{w:g} × {d:g} m footprint · {h:g} m tall   ({c['scale']})",
             f"Mount · {c['mount']}",
             f"Clearance · {c['clearance_bays']} bays ({c['clearance_m']:g} m) · {c['clearance_source']}",
             f"Compatible port types · {', '.join(c['connection_types']) or 'none'}",
             f"Ports · {ports}   ·   outlets {c['outlets']}",
             "Capacity · " + (f"{c['capacity']['value']:g} {c['capacity']['unit']}" if c["capacity"] is not None else c["capacity_note"]),
             f"Geometry · {c['geometry']}   ·   finish {se.finish_label(c['finish'])}",
             f"Recipe slot · {c['role'] + ' ' + c['slot'] if c['slot'] else 'not in the linked recipe'}"
             + (f"   ·   installed {c['installed']}" if c["installed"] else "")]
    if c["rated_capacity_per_tick"] is not None:
        lines.append(f"Rated output · {c['rated_capacity_per_tick']:g} per tick")
    if c["workers_required"] is not None:
        lines.append(f"Staffing · {c['workers_required']} workers")
    if c["missing"]:
        lines.append("Missing · " + "; ".join(c["missing"]))
    return "\n".join(lines)


def open_footprint_editor(parent, piece, on_save, *, recipe=None, check_placement=None,
                          replace_instance=None, study=None, iid=None, unused_draft=None):
    """Edit footprint/clearance/capacity on a stable grid, then publish as a new kit variant.

    The grid and numeric controls edit in memory. Explicit actions save a private draft or
    publish a fresh ID. Draft overwrite needs the caller's authoritative unused check.
    ``replace_instance`` (instance mode) exposes an explicit atomic "Replace selected instance"
    action after a successful publish; without it (library mode) publishing just selects the variant.
    """
    from .design_lab import BG, CARD, ACCENT, MUTED, WARN, INK, ACTIVE, label, button

    win = tk.Toplevel(parent, bg=BG)
    win.transient(parent)
    win.title(f"Footprint · {se.piece_label(piece['piece_id'])}")
    grab = parent.grab_current()

    def close(_event=None):
        win.destroy()
        if grab is not None and grab.winfo_exists():
            grab.grab_set()

    win.protocol("WM_DELETE_WINDOW", close)
    win.bind("<Escape>", close)
    body = tk.Frame(win, bg=BG, padx=14, pady=12)
    body.pack(fill="both", expand=True)

    # Fixed grid geometry: origin and cell size never change while editing, so the footprint
    # grows and shrinks in place instead of rescaling the whole view.
    GRID, PAD = 320, 6
    MAX_CELLS = variants.MAX_BAYS + 2 * variants.MAX_CLEARANCE_BAYS + 2
    CELL = GRID / MAX_CELLS
    ORIGIN = PAD + CELL * (variants.MAX_CLEARANCE_BAYS + 1)

    def _num(value):
        return "" if value is None else str(value)

    initial_radius, _ = se.clearance_rule(piece, recipe)
    state = variants.EditorState(
        width=piece["footprint_bays"][0], depth=piece["footprint_bays"][1],
        radius=initial_radius, inherit=variants.CLEARANCE_OVERRIDE not in piece,
        capacity=_num(piece.get("rated_capacity_per_tick")), workers=_num(piece.get("workers_required")))

    width = tk.StringVar(win, str(state.width))
    depth = tk.StringVar(win, str(state.depth))
    clearance = tk.StringVar(win, str(state.radius))
    inherit = tk.BooleanVar(win, state.inherit)
    capacity = tk.StringVar(win, state.capacity)
    workers = tk.StringVar(win, state.workers)
    name = tk.StringVar(win)
    edit_mode = tk.StringVar(win, "Footprint")
    published_pid = tk.StringVar(win, "")
    syncing = {"on": False}
    hover = {"x": -1, "y": -1}
    drag = {"active": False}

    def _set(var, value):
        var.set(str(value))

    def _sync_from_state():
        syncing["on"] = True
        try:
            _set(width, state.width)
            _set(depth, state.depth)
            _set(clearance, state.radius)
            inherit.set(state.inherit)
            _set(capacity, state.capacity)
            _set(workers, state.workers)
        finally:
            syncing["on"] = False

    def _clearance_bays():
        return None if state.inherit else state.radius

    def _ops():
        rated = float(capacity.get().strip()) if capacity.get().strip() else None
        work = int(workers.get().strip()) if workers.get().strip() else None
        return rated, work

    label(body, "Click the grid, drag the corner handle, or use the steppers. Arrow keys nudge the focused grid.",
          color=MUTED, size=9).pack(anchor="w")

    canvas = tk.Canvas(body, width=GRID + 2 * PAD, height=GRID + 2 * PAD, bg=CARD,
                       highlightthickness=1, highlightbackground=BG, takefocus=1)
    canvas.pack(pady=(4, 0))
    dims_text = label(body, "", size=9, color=ACCENT, bold=True)
    dims_text.pack(fill="x")
    clearance_text = label(body, "", size=9, color=MUTED)
    clearance_text.pack(fill="x")
    label(body, "Teal footprint · Purple clearance · Grey geometry · Amber ports · Red outlets · dashed = click target",
          color=MUTED, size=8).pack(anchor="w", pady=(0, 4))

    def _px(metres):
        return ORIGIN + CELL * metres / se.BAY_M

    def _py(metres):
        return ORIGIN + CELL * metres / se.BAY_M

    def _draw_grid():
        for i in range(MAX_CELLS + 1):
            p = PAD + i * CELL
            canvas.create_line(p, PAD, p, PAD + GRID, fill=BG)
            canvas.create_line(PAD, p, PAD + GRID, p, fill=BG)

    def _draw_hover(w, d):
        x, y = hover["x"], hover["y"]
        if x < 0 or y < 0:
            return
        if edit_mode.get() == "Clearance":
            r = max(0, -x, -y, x - w + 1, y - d + 1)
            if r <= variants.MAX_CLEARANCE_BAYS:
                canvas.create_rectangle(ORIGIN - r * CELL, ORIGIN - r * CELL,
                                        ORIGIN + (w + r) * CELL, ORIGIN + (d + r) * CELL,
                                        outline=ACCENT, dash=(2, 2), width=1)
        elif 0 <= x < variants.MAX_BAYS and 0 <= y < variants.MAX_BAYS:
            canvas.create_rectangle(ORIGIN, ORIGIN, ORIGIN + (x + 1) * CELL, ORIGIN + (y + 1) * CELL,
                                    outline=ACCENT, dash=(2, 2), width=1)

    def _draw_geometry(trial, w, d):
        for part in trial["primitive"]["Group"]:
            x0, y0, x1, y1, _ = se.process_kits.shape_extent(part["shape"], part["offset_m"])
            fits = -0.01 <= x0 and -0.01 <= y0 and x1 <= w * se.BAY_M + 0.01 and y1 <= d * se.BAY_M + 0.01
            canvas.create_rectangle(_px(x0), _py(y0), _px(x1), _py(y1),
                                    fill=MUTED if fits else WARN, outline=BG, width=1)

    def _draw_markers(trial):
        for key, color in (("ports", WARN), ("outlets", "#f16a61")):
            for marker in trial.get(key, []):
                mx, my, _ = marker["local_m"]
                x, y = _px(mx), _py(my)
                if key == "ports":
                    # Display authored clearance without implying occupancy or a simulation link.
                    radius = min(GRID * 2, (marker.get("clearance_m") or 0) * CELL / se.BAY_M)
                    if radius > 0:
                        canvas.create_oval(x - radius, y - radius, x + radius, y + radius,
                                           outline=color, dash=(2, 3))
                    facing = {"North": (0, -1), "East": (1, 0), "South": (0, 1), "West": (-1, 0)}
                    dx, dy = facing.get(marker.get("facing"), (0, 0))
                    if dx or dy:
                        canvas.create_line(x, y, x + 9 * dx, y + 9 * dy, fill=color, arrow="last")
                canvas.create_oval(x - 3, y - 3, x + 3, y + 3, fill=color, outline=BG)

    status = label(body, "", color=MUTED, size=9, wraplength=430, justify="left")
    publish_problems_label = label(body, "", size=9, color=WARN, justify="left", wraplength=430)

    def redraw(*_):
        canvas.delete("all")
        _draw_grid()
        status.configure(text="")
        radius_input.configure(state="disabled" if state.inherit else "normal")
        w, d = state.width, state.depth
        radius = _clearance_bays()
        try:
            trial = variants.draft(piece, w, d, clearance_bays=radius, port_edits=state.port_edits)
        except ValueError as err:
            dims_text.configure(text="")
            clearance_text.configure(text="")
            status.configure(text=str(err), fg=WARN)
            _refresh_publish()
            return
        eff, source = se.clearance_rule(trial, recipe)
        if eff:
            canvas.create_rectangle(ORIGIN - eff * CELL, ORIGIN - eff * CELL,
                                    ORIGIN + (w + eff) * CELL, ORIGIN + (d + eff) * CELL,
                                    fill="#9275c5", stipple="gray25", outline="#9275c5", width=2)
        _draw_hover(w, d)
        _draw_geometry(trial, w, d)
        canvas.create_rectangle(ORIGIN, ORIGIN, ORIGIN + w * CELL, ORIGIN + d * CELL,
                                fill=ACTIVE, outline=ACCENT, width=2)
        canvas.create_rectangle(ORIGIN + w * CELL - 4, ORIGIN + d * CELL - 4,
                                ORIGIN + w * CELL + 4, ORIGIN + d * CELL + 4, fill=ACCENT, outline=BG)
        _draw_markers(trial)
        ports_text.configure(text=f"Ports: {len(trial.get('ports', []))}  |  {len(state.port_edits)} edited")
        dims_text.configure(text=f"{w} × {d} bays · {w * se.BAY_M:g} × {d * se.BAY_M:g} m · "
                                 f"{trial['game_height_m']:g} m tall")
        clearance_text.configure(text=f"Clearance · {eff} bays ({eff * se.BAY_M:g} m) · {source}")
        problems = []
        fit = variants.geometry_fit(trial)
        if fit:
            problems.append(fit)
        placement = check_placement(trial) if check_placement else None
        if placement:
            problems.append(placement)
        if problems:
            status.configure(text="\n".join(dict.fromkeys(problems)), fg=WARN)
        else:
            status.configure(text="Ready to publish." if name.get().strip() else "Enter a variant name to publish.",
                             fg=MUTED)
        _refresh_publish()

    def _on_control_change(*_):
        if syncing["on"]:
            return
        try:
            w = int(width.get())
            d = int(depth.get())
            r = int(clearance.get())
        except ValueError:
            status.configure(text="Enter whole bay numbers.", fg=WARN)
            _refresh_publish()
            return
        if state.edit(width=w, depth=d, radius=r, inherit=bool(inherit.get()),
                      capacity=capacity.get(), workers=workers.get()):
            redraw()

    def pick(event):
        x = int((event.x - ORIGIN) // CELL)
        y = int((event.y - ORIGIN) // CELL)
        if edit_mode.get() == "Clearance":
            r = max(0, -x, -y, x - state.width + 1, y - state.depth + 1)
            if 0 <= r <= variants.MAX_CLEARANCE_BAYS and state.edit(radius=r, inherit=False):
                _sync_from_state()
                redraw()
        elif 0 <= x < variants.MAX_BAYS and 0 <= y < variants.MAX_BAYS and state.edit(width=x + 1, depth=y + 1):
            _sync_from_state()
            redraw()

    def _press(event):
        hx, hy = ORIGIN + state.width * CELL, ORIGIN + state.depth * CELL
        if abs(event.x - hx) <= 6 and abs(event.y - hy) <= 6 and not piece.get("module_id"):
            drag["active"] = True
        else:
            pick(event)

    def _drag(event):
        if not drag["active"]:
            return
        x = int((event.x - ORIGIN) // CELL) + 1
        y = int((event.y - ORIGIN) // CELL) + 1
        if 1 <= x <= variants.MAX_BAYS and 1 <= y <= variants.MAX_BAYS and state.edit(width=x, depth=y):
            _sync_from_state()
            redraw()

    def _release(_event):
        drag["active"] = False

    def _motion(event):
        x = int((event.x - ORIGIN) // CELL)
        y = int((event.y - ORIGIN) // CELL)
        if (x, y) != (hover["x"], hover["y"]):
            hover["x"], hover["y"] = x, y
            redraw()

    def _leave(_event):
        hover["x"], hover["y"] = -1, -1
        redraw()

    def _key(event):
        key = event.keysym
        changed = False
        if key == "Left":
            changed = state.edit(width=max(1, state.width - 1))
        elif key == "Right":
            changed = state.edit(width=min(variants.MAX_BAYS, state.width + 1))
        elif key == "Up" and edit_mode.get() == "Clearance":
            changed = state.edit(radius=min(variants.MAX_CLEARANCE_BAYS, state.radius + 1), inherit=False)
        elif key == "Up":
            changed = state.edit(depth=min(variants.MAX_BAYS, state.depth + 1))
        elif key == "Down" and edit_mode.get() == "Clearance":
            changed = state.edit(radius=max(0, state.radius - 1), inherit=False)
        elif key == "Down":
            changed = state.edit(depth=max(1, state.depth - 1))
        if changed:
            _sync_from_state()
            redraw()
        return "break"

    def _focus_in(_event):
        canvas.configure(highlightbackground=ACCENT, highlightcolor=ACCENT, highlightthickness=2)

    def _focus_out(_event):
        canvas.configure(highlightbackground=BG, highlightcolor=BG, highlightthickness=1)

    mode_row = tk.Frame(body, bg=BG)
    mode_row.pack(fill="x")
    for mode in ("Footprint", "Clearance"):
        ttk.Radiobutton(mode_row, text=f"Draw {mode.lower()}", value=mode, variable=edit_mode,
                        command=redraw).pack(side="left", padx=(0, 5))

    dims = tk.Frame(body, bg=BG)
    dims.pack(fill="x", pady=5)
    for title, var in (("Width", width), ("Depth", depth)):
        label(dims, title).pack(side="left", padx=(0, 5))
        ttk.Spinbox(dims, textvariable=var, from_=1, to=variants.MAX_BAYS,
                    width=4).pack(side="left", padx=(0, 14))

    clearance_row = tk.Frame(body, bg=BG)
    clearance_row.pack(fill="x", pady=4)
    label(clearance_row, "Clearance").pack(side="left", padx=(0, 5))
    radius_input = ttk.Spinbox(clearance_row, textvariable=clearance, from_=0,
                               to=variants.MAX_CLEARANCE_BAYS, width=4)
    radius_input.pack(side="left")
    ttk.Checkbutton(clearance_row, text="Use recipe / kit rule", variable=inherit,
                    command=redraw).pack(side="left", padx=8)

    operations = tk.Frame(body, bg=BG)
    operations.pack(fill="x", pady=4)
    for title, var in (("Output per tick", capacity), ("Workers", workers)):
        label(operations, title, size=9).pack(side="left", padx=(0, 5))
        ttk.Entry(operations, textvariable=var, width=8).pack(side="left", padx=(0, 12))
    port_row = tk.Frame(body, bg=BG)
    port_row.pack(fill="x", pady=(2, 3))
    ports_text = label(port_row, f"Ports: {len(piece.get('ports', []))}", size=9, color=MUTED)
    ports_text.pack(side="left")

    def edit_ports():
        """Edit a single named socket in local metres; Apply participates in main undo/redo."""
        try:
            resized = variants.resize(piece, state.width, state.depth)
        except ValueError as err:
            status.configure(text=str(err), fg=WARN)
            return
        base_ports = {p["id"]: p for p in resized.get("ports", [])}
        if not base_ports:
            return
        dialog = tk.Toplevel(win, bg=BG)
        dialog.title("Equipment port")
        dialog.transient(win)
        dialog.grab_set()
        frame = tk.Frame(dialog, bg=BG, padx=14, pady=10)
        frame.pack(fill="both", expand=True)
        selected = tk.StringVar(dialog, next(iter(base_ports)))
        label(frame, "Port ID").grid(row=0, column=0, sticky="w", pady=4)
        selector = ttk.Combobox(frame, textvariable=selected, values=tuple(base_ports), state="readonly")
        selector.grid(row=0, column=1, columnspan=3, sticky="ew")
        field_specs = [
            ("kind", "Kind", ("Pipe", "Conveyor", "Power", "Rail")),
            ("facing", "Facing", ("North", "East", "South", "West", "Up")),
            ("direction", "Direction", ("", "input", "output", "bidirectional")),
            ("resource_id", "Resource ID", ()),
            ("capacity_per_tick", "Capacity / tick", ()),
            ("clearance_m", "Clearance (m)", ()),
            ("x", "Local x (m)", ()), ("y", "Local y (m)", ()), ("z", "Local height (m)", ()),
        ]
        values = {}
        for row, (key, title, choices) in enumerate(field_specs, 1):
            label(frame, title).grid(row=row, column=0, sticky="w", padx=(0, 8), pady=3)
            value = values[key] = tk.StringVar(dialog)
            field = (ttk.Combobox(frame, textvariable=value, values=choices, state="readonly")
                     if choices else ttk.Entry(frame, textvariable=value))
            field.grid(row=row, column=1, columnspan=3, sticky="ew")
        error = label(frame, "", color=WARN, size=9, wraplength=380)
        error.grid(row=10, column=0, columnspan=4, sticky="w")
        label(frame, "Blank direction, resource or rate preserves unspecified semantics.\n"
              "Compatibility does not establish simulated flow.", color=MUTED, size=8,
              wraplength=380).grid(row=11, column=0, columnspan=4, sticky="w", pady=4)

        def load_port(*_):
            port = dict(base_ports[selected.get()], **state.port_edits.get(selected.get(), {}))
            for key, _, _ in field_specs:
                val = port["local_m"]["xyz".index(key)] if key in ("x", "y", "z") else port.get(key)
                values[key].set(_num(val))
            error.configure(text="")

        def close_port(*_):
            dialog.destroy()
            if win.winfo_exists():
                win.grab_set()

        def apply_port():
            port_id = selected.get()
            try:
                fields = {key: values[key].get().strip() for key in
                          ("kind", "facing", "direction", "resource_id")}
                for key in ("direction", "resource_id"):
                    fields[key] = fields[key] or None
                for key in ("capacity_per_tick", "clearance_m"):
                    raw = values[key].get().strip()
                    fields[key] = float(raw) if raw else None
                fields["local_m"] = [float(values[k].get()) for k in ("x", "y", "z")]
                edits = dict(state.port_edits)
                changed = {key: val for key, val in fields.items() if val != base_ports[port_id].get(key)}
                if changed:
                    edits[port_id] = changed
                else:
                    edits.pop(port_id, None)
                variants.draft(piece, state.width, state.depth, clearance_bays=_clearance_bays(),
                               port_edits=edits)
            except ValueError as err:
                error.configure(text=str(err))
                return
            state.edit(port_edits=edits)
            close_port()
            redraw()

        selector.bind("<<ComboboxSelected>>", load_port)
        dialog.protocol("WM_DELETE_WINDOW", close_port)
        dialog.bind("<Escape>", close_port)
        button(frame, "Cancel", close_port).grid(row=12, column=2, pady=6)
        button(frame, "Apply", apply_port, primary=True).grid(row=12, column=3, pady=6)
        load_port()

    edit_ports_button = button(port_row, "Edit ports", edit_ports, pady=3)
    edit_ports_button.pack(side="right")
    if not piece.get("ports") or piece.get("module_id"):
        edit_ports_button.configure(state="disabled")

    edit_row = tk.Frame(body, bg=BG)
    edit_row.pack(fill="x", pady=5)

    def _undo():
        if state.undo():
            _sync_from_state()
            redraw()

    def _redo():
        if state.redo():
            _sync_from_state()
            redraw()

    def _reset():
        if state.reset():
            _sync_from_state()
            redraw()

    button(edit_row, "Undo", _undo, pady=3).pack(side="left")
    button(edit_row, "Redo", _redo, pady=3).pack(side="left", padx=4)
    button(edit_row, "Reset", _reset, pady=3).pack(side="left", padx=4)
    button(edit_row, "Cancel", close, pady=3).pack(side="right")

    label(body, "PUBLISH AS KIT VARIANT", size=9, color=MUTED, bold=True).pack(fill="x", pady=(8, 2))
    label(body, variants.REPLACEMENT_REASON, size=8, color=MUTED, wraplength=430,
          justify="left").pack(fill="x", pady=(0, 2))
    pub_row = tk.Frame(body, bg=BG)
    pub_row.pack(fill="x", pady=4)
    label(pub_row, "Variant name").pack(side="left", padx=(0, 6))
    name_entry = ttk.Entry(pub_row, textvariable=name, width=18)
    name_entry.pack(side="left", fill="x", expand=True)

    preview_label = label(body, "", size=9, color=INK, justify="left", wraplength=430)
    preview_label.pack(fill="x", pady=(2, 0))
    publish_problems_label.pack(fill="x")
    draft_row = tk.Frame(body, bg=BG)
    draft_row.pack(fill="x", pady=(4, 0))
    draft_note = label(body, "", size=8, color=MUTED, justify="left", wraplength=430)
    draft_note.pack(fill="x")

    def _cap_text(preview):
        if preview["rated_capacity_per_tick"] is not None:
            return f"rated {preview['rated_capacity_per_tick']:g} per tick"
        if isinstance(preview["capacity"], dict):
            return f"{preview['capacity']['value']:g} {preview['capacity']['unit']}"
        return "no rated capacity"

    def _refresh_publish(*_):
        slug = name.get().strip()
        preview_label.configure(text="")
        publish_problems_label.configure(text="")
        publish_button.configure(state="disabled")
        save_draft_button.configure(state="disabled")
        overwrite_draft_button.configure(state="disabled")
        draft_note.configure(text="")
        if not slug:
            return
        try:
            rated, work = _ops()
        except ValueError as err:
            publish_problems_label.configure(text=f"Operational fields: {err}")
            return
        preview = eb.publish_preview(
            study, piece["piece_id"], slug=slug, width=state.width, depth=state.depth,
            clearance_bays=_clearance_bays(), rated_capacity_per_tick=rated,
            workers_required=work, recipe=recipe, iid=iid, port_edits=state.port_edits)
        if preview["problems"]:
            publish_problems_label.configure(text="\n".join(dict.fromkeys(preview["problems"])))
            return
        d = preview["dims"]
        deps = preview["dependencies"]
        before = preview["comparison"]["before"]
        impact = preview["impact"]
        dep_txt = deps["slot"][1] if deps["slot"] else "no recipe stage"
        miss = ", ".join(deps["missing"]) or "none"
        lines = [
            f"Root {preview['root_id']}",
            f"Predecessor {preview['predecessor_id']} → {preview['target_id']} ({preview['family']})",
            f"Footprint  {d['old'][0]}×{d['old'][1]} bays ({d['old_m'][0]:g}×{d['old_m'][1]:g} m) → "
            f"{d['new'][0]}×{d['new'][1]} bays ({d['new_m'][0]:g}×{d['new_m'][1]:g} m)",
            f"Clearance  {before['clearance']['bays']} → {preview['clearance']['bays']} bays "
            f"({preview['clearance']['source']})",
            f"Capacity  {_cap_text(before)} → {_cap_text(preview)}",
            f"Workers  {before['workers_required']} → {preview['workers_required']}",
            f"Dependencies  {dep_txt} • Missing {miss}",
        ]
        if state.port_edits:
            lines.append("Port revisions  " + ", ".join(sorted(state.port_edits)))
        if impact["introduced_dependencies"] or impact["resolved_dependencies"]:
            added = ", ".join(impact["introduced_dependencies"]) or "none"
            resolved = ", ".join(impact["resolved_dependencies"]) or "none"
            lines.append(f"Dependency changes  Added {added} • Resolved {resolved}")
        if impact["kit_references"]:
            lines.append("Source kit references  " + ", ".join(impact["kit_references"]))
        if study is not None:
            lines.append(f"Source instances on this plan  {len(impact['source_instances'])}")
        if impact["recipient_id"] and replace_instance is not None:
            lines.append(f"Replacement recipient  {impact['recipient_id']} ({impact['recipient_piece_id']})")
        lines.append(f"Destination  {preview['destination']}")
        preview_label.configure(text="\n".join(lines))
        publish_button.configure(state="normal")
        target = preview["publication"]
        kits = se.library()[0]
        problems = variants.draft_write_problems(target, kits)
        if not problems:
            save_draft_button.configure(state="normal")
            return
        overwrite_problems = variants.draft_write_problems(target, kits, overwrite=True, unused=unused_draft)
        if overwrite_problems:
            draft_note.configure(text=" ".join(problems + overwrite_problems))
        else:
            overwrite_draft_button.configure(state="normal")
            draft_note.configure(text=problems[0])

    def write_variant(*, publish=True, overwrite=False):
        slug = name.get().strip()
        try:
            rated, work = _ops()
        except ValueError as err:
            status.configure(text=f"Operational fields: {err}", fg=WARN)
            return
        kits = se.library()[0]
        family = variants.source_family(kits, piece["piece_id"])
        problems = variants.publish_problems(
            kits, family, piece["piece_id"], state.width, state.depth, clearance_bays=_clearance_bays(),
            rated_capacity_per_tick=rated, workers_required=work, slug=slug, port_edits=state.port_edits)
        if problems:
            status.configure(text="\n".join(dict.fromkeys(problems)), fg=WARN)
            return
        try:
            pid = variants.save(piece["piece_id"], slug, state.width, state.depth,
                                clearance_bays=_clearance_bays(), rated_capacity_per_tick=rated,
                                workers_required=work, expected_source=piece, publish=publish,
                                overwrite_draft=overwrite, unused=unused_draft, port_edits=state.port_edits)
        except (ValueError, OSError) as err:
            status.configure(text=str(err), fg=WARN)
            return
        if not publish:
            _refresh_publish()
            status.configure(text=f"Saved unpublished draft {pid}.", fg=ACCENT)
            return
        published_pid.set(pid)
        publish_button.configure(state="disabled")
        if replace_instance is not None:
            replace_button.configure(state="normal")
            done_button.configure(state="normal")
            status.configure(text=f"Published {pid}. Replace the selected instance or finish.", fg=ACCENT)
        else:
            close()
            on_save(pid)

    def do_replace():
        pid = published_pid.get()
        err = replace_instance(pid)
        if err:
            status.configure(text=err, fg=WARN)
        else:
            close()

    def done():
        pid = published_pid.get()
        close()
        on_save(pid)

    publish_button = button(pub_row, "Publish as kit variant", write_variant, primary=True)
    publish_button.pack(side="right", padx=(6, 0))
    save_draft_button = button(draft_row, "Save unpublished draft", lambda: write_variant(publish=False))
    save_draft_button.pack(side="left", padx=(0, 4))
    overwrite_draft_button = button(draft_row, "Overwrite unused draft",
                                    lambda: write_variant(publish=False, overwrite=True))
    overwrite_draft_button.pack(side="left")

    replace_button = button(body, "Replace selected instance with published variant", do_replace, primary=True)
    done_button = button(body, "Finish (variant published)", done)
    if replace_instance is not None:
        replace_button.pack(fill="x", pady=(4, 0))
        done_button.pack(fill="x", pady=(2, 0))
    replace_button.configure(state="disabled")
    done_button.configure(state="disabled")
    publish_button.configure(state="disabled")
    status.pack(fill="x", pady=(6, 0))

    canvas.bind("<Button-1>", _press)
    canvas.bind("<B1-Motion>", _drag)
    canvas.bind("<ButtonRelease-1>", _release)
    canvas.bind("<Motion>", _motion)
    canvas.bind("<Leave>", _leave)
    canvas.bind("<FocusIn>", _focus_in)
    canvas.bind("<FocusOut>", _focus_out)
    for key in ("Left", "Right", "Up", "Down"):
        canvas.bind(f"<{key}>", _key)
    for var in (width, depth, clearance, capacity, workers):
        var.trace_add("write", _on_control_change)
    inherit.trace_add("write", _on_control_change)
    name.trace_add("write", _refresh_publish)
    edit_mode.trace_add("write", redraw)
    redraw()
    win.grab_set()
    name_entry.focus_set()
    return win


def open_library(lab, index=None, *, unit=None):
    """Library (index None) or instance inspector (index = equipment row). ``unit`` opens the
    library filtered to one missing requirement (from Role & Game Link)."""
    from .design_lab import BG, CARD, ACCENT, MUTED, INK, WARN, PLAN, label, button

    original = lab.draft.equipment
    if not lab.flush():
        return None
    source = lab.draft
    if index is not None and (source.equipment != original or not 0 <= index < len(original)):
        lab.status.set("The plan changed. Select the piece again.")
        return None
    old = source.equipment[index] if index is not None else None
    iid = id_at(source, index) if old else None
    pieces = se.library()[1]
    if old and old[2] not in pieces:
        lab.status.set("This equipment kit is unavailable. Restore the kit before editing.")
        return None
    families = [f for f in se.families() if not old or f in pieces[old[2]]["families"]]
    if not families:
        lab.status.set("No matching kit family. Restore the kit before editing.")
        return None
    names = finish_ids(lab)
    own = se.family_for(source.catalog_id) if source.catalog_id else None
    start = dict(filter="All", search="", group="Recipe slot" if own else "Family")
    if unit:
        start.update(eb.requirement_filter(unit))
    win = tk.Toplevel(lab, bg=BG)
    win.transient(lab.winfo_toplevel())
    win.title(f"Edit installed equipment · {iid}" if old else "Process equipment library")
    win.bind("<Escape>", lambda e: win.destroy())
    lab.equipment_window = win
    left, right = [tk.Frame(win, bg=BG) for _ in range(2)]
    for frame in (left, right):
        frame.pack(side="left", fill="both", expand=True, padx=12, pady=12)
    all_label = "All families"
    fam_values = families if old else [all_label, *families]
    family = tk.StringVar(win, (own if own in families else families[0]) if old or own else all_label)
    if unit and not old:
        family.set(own if own in families else all_label)
    show = tk.StringVar(win, start["filter"])
    group = tk.StringVar(win, start["group"])
    search = tk.StringVar(win, start["search"])
    finish = tk.StringVar(win, se.finish_label(se.finish_for(source, *old[:3])) if old else lab.equip_finish.get())
    if finish.get() not in names:
        finish.set(se.finish_label(None))
    state = dict(turn=old[3] if old else getattr(lab, "equip_turn", 0),
                 pid=old[2] if old else lab.brush.get().removeprefix(se.BRUSH_PREFIX))
    visible = []
    label(left, "REPLACE MODEL · same family" if old else "PROCESS EQUIPMENT", size=9, color=MUTED, bold=True).pack(fill="x")
    label(left, "Equipment family", size=9, color=MUTED).pack(fill="x")
    ttk.Combobox(left, textvariable=family, values=fam_values, state="readonly").pack(fill="x", pady=4)
    if not old:
        filters = tk.Frame(left, bg=BG)
        filters.pack(fill="x", pady=2)
        for name in eb.FILTERS:
            tk.Radiobutton(filters, text=name, value=name, variable=show, bg=BG, fg=INK, selectcolor=CARD,
                           activebackground=BG, activeforeground=ACCENT, indicatoron=False, relief="flat",
                           padx=6, pady=2).pack(side="left", padx=1)
        row = tk.Frame(left, bg=BG)
        row.pack(fill="x", pady=2)
        label(row, "Group by", size=9).pack(side="left")
        ttk.Combobox(row, textvariable=group, values=eb.GROUPS, state="readonly", width=12).pack(side="left", padx=6)
    label(left, "Search by function or kit (stage, port, family)", size=9).pack(fill="x")
    entry = ttk.Entry(left, textvariable=search)
    entry.pack(fill="x", pady=4)
    listing = tk.Listbox(left, bg=CARD, fg=INK, selectbackground=ACCENT, selectforeground=BG,
                         exportselection=False, width=42, height=16, relief="flat", font=("Segoe UI", 10))
    scroll = ttk.Scrollbar(left, command=listing.yview)
    listing.configure(yscrollcommand=scroll.set)
    scroll.pack(side="right", fill="y")
    listing.pack(fill="both", expand=True)
    empty = label(left, "", size=9, color=WARN, wraplength=300, justify="left")
    empty.pack(fill="x")
    title = label(right, "", bold=True, color=ACCENT)
    title.pack(fill="x")
    view = tk.Canvas(right, width=320, height=212, bg=CARD, highlightthickness=0)
    view.pack(pady=5)
    label(right, "Ghost · occupied area (teal outline) · connectors (amber) · chosen finish", size=8,
          color=MUTED).pack(fill="x")
    detail = label(right, "", size=9, justify="left", wraplength=340)
    detail.pack(fill="x")
    controls = tk.Frame(right, bg=BG)
    controls.pack(fill="x", pady=6)
    kind_note = label(right, "", size=9, color=MUTED, justify="left", wraplength=340)
    kind_note.pack(fill="x")
    message = label(right, "", size=9, color=WARN, justify="left", wraplength=340)
    message.pack(fill="x")
    actions = tk.Frame(right, bg=BG)
    actions.pack(fill="x", pady=(6, 0))
    coords = []
    if old:
        info = eb.instance_card(source, iid)
        found, reason = info["attachments"], info["attachments_reason"]
        links = ", ".join(f"{c['kind']} ↔ {c['label']} ({c['bay'][0]+1},{c['bay'][1]+1})"
                          for c in info["connections"]) or "none"
        label(right, f"Instance {iid} · bay {old[0]+1},{old[1]+1}\nCompatible port candidates · {links}", size=9,
              color=MUTED, justify="left", wraplength=340).pack(before=title, fill="x")
        location = tk.Frame(right, bg=BG)
        location.pack(before=controls, fill="x", pady=4)
        for axis, limit, value in zip(("Bay X", "Bay Y"), (source.width, source.depth), old):
            label(location, axis, size=9).pack(side="left")
            var = tk.StringVar(win, str(value + 1))
            coords.append(var)
            ttk.Spinbox(location, from_=1, to=limit, textvariable=var, width=5).pack(side="left", padx=6)
        # Attachments: shown only when the kit defines them; otherwise the reason replaces the control.
        if found:
            label(right, "Compatible attachments · " + ", ".join(a.get("piece_id", "?") for a in found),
                  size=9).pack(before=controls, fill="x")
        else:
            label(right, f"Add attachment unavailable · {reason}", size=8, color=MUTED,
                  wraplength=340, justify="left").pack(before=controls, fill="x")

    def candidate():
        x, y = (int(v.get()) - 1 for v in coords)
        return se.revise(source, index, x, y, state["pid"], state["turn"], names[finish.get()])

    def refresh(*_):
        view.delete("all")
        accept.configure(state="disabled")
        footprint_button.configure(state="disabled")
        message.configure(text="")
        kind_note.configure(text="")
        pid = state["pid"]
        if not pid or pid not in pieces:
            title.configure(text="No matching kit")
            detail.configure(text="")
            return
        p = pieces[pid]
        if not p.get("module_id"):
            footprint_button.configure(state="normal")
        _preview(view, p, state["turn"], names[finish.get()])
        c = eb.card(source, pid)
        title.configure(text=f"{c['label']}   /   {90 * state['turn']}°")
        detail.configure(text=card_text(c))
        if old:
            lost = eb.lost_connections(source, iid, pid) if pid != old[2] else []
            try:
                updated = candidate()
            except (ValueError, KeyError) as err:
                message.configure(text=str(err))
                return
            kind, why = eb.change_kind(source, updated)
            kind_note.configure(text=f"{kind} change · {why}" if updated != source else "No change yet")
            warn = []
            if lost:
                warn.append("Replacement loses " + ", ".join(f"{l['kind']} to {l['label']}" for l in lost))
            missing = se.summary(updated)["missing"]
            if missing:
                warn.append("Still required: " + ", ".join(missing))
            message.configure(text="\n".join(warn))
        else:
            g = eb.ghost(source, pid, 0, 0, state["turn"], names[finish.get()])
            kind_note.configure(text=f"Covers {len(g['cells'])} bays · {len(g['ports'])} connectors · "
                                     "placing is a Simulation change; finish alone is Cosmetic")
        accept.configure(state="normal")

    def populate(*_):
        listing.delete(0, "end")
        visible.clear()
        fam = None if family.get() == all_label else family.get()
        if old:
            groups = [("Installed", [eb.card(source, old[2])])]
            groups += [("Swap", [eb.card(source, c["piece_id"]) for c in eb.swap_choices(source, iid)
                                 if not search.get() or search.get().casefold() in c["label"].casefold()])]
        else:
            try:
                groups = eb.browse(source, filter=show.get(), search=search.get(), group=group.get(), family=fam)
            except ValueError as err:
                empty.configure(text=str(err))
                groups = []
        for heading, cards in groups:
            for c in cards:
                lost = eb.lost_connections(source, iid, c["piece_id"]) if old and c["piece_id"] != old[2] else []
                tail = f"   ·   loses candidates {', '.join(l['kind'] for l in lost)}" if lost else ""
                tail += f"   ·   installed {c['installed']}" if c["installed"] and not old else ""
                listing.insert("end", f"{heading}   ·   {c['label']}{tail}")
                visible.append(c["piece_id"])
        empty.configure(text="" if visible else
                        f"Nothing matches {show.get()} · '{search.get()}'. Clear the search or choose All.")
        if state["pid"] not in visible:
            state["pid"] = visible[0] if visible else None
        if state["pid"]:
            i = visible.index(state["pid"])
            listing.selection_set(i)
            listing.activate(i)
            listing.see(i)
        refresh()

    def choose(_):
        if listing.curselection():
            state["pid"] = visible[listing.curselection()[0]]
            refresh()

    def turn_piece():
        state["turn"] = (state["turn"] + 1) % 4
        refresh()

    def edit_footprint():
        def select_variant(pid):
            nonlocal pieces
            pieces = se.library()[1]
            search.set("")
            show.set("All")
            state["pid"] = pid
            populate()
            notice = "Variant saved. Apply it to this instance." if old else "Variant saved. Choose Use on plan to place it."
            message.configure(text="\n".join(filter(None, (notice, message.cget("text")))))

        def replace_instance(pid):
            """Atomically swap the selected instance to a freshly published variant (one undo step)."""
            if lab.draft != source:
                return "The plan changed. Reopen this inspector."
            try:
                updated, same_iid = eb.replace_with_variant(source, iid, pid, expected_piece_id=old[2])
            except (ValueError, KeyError) as exc:
                return str(exc)
            reselect(updated, *updated.equipment[index_of_id(updated, same_iid)])
            lab.status.set(f"Replaced {iid} with {pid} · Undo restores")
            return None

        def check_placement(trial):
            try:
                x, y = (int(v.get()) - 1 for v in coords)
            except ValueError:
                return "Set a valid bay in the inspector to check this placement."
            layout = se.PlacementLayout.from_study(source)
            pid = trial["piece_id"]
            layout = replace(layout, pieces={**layout.pieces, pid: trial})
            return se.placement_problem(source, x, y, pid, state["turn"], skip_index=index, layout=layout)

        recipe = se.recipe_for(source.catalog_id) if source.catalog_id else None
        open_footprint_editor(win, pieces[state["pid"]], select_variant, recipe=recipe,
                              check_placement=check_placement if old else None,
                              replace_instance=replace_instance if old else None,
                              study=source, iid=iid)

    def reselect(study, x, y, pid, turn):
        lab.plan.picked = (x, y, pid, turn)
        lab.commit(study)
        if hasattr(lab.plan, "highlight_pick"):
            lab.plan.highlight_pick()

    def apply(remove=False, reset=False):
        if lab.draft != source:
            message.configure(text="The plan changed. Reopen this inspector.")
            return
        if old:
            try:
                if remove:
                    updated = eb.remove_instance(source, iid)
                elif reset:
                    updated, _ = eb.reset_instance(source, iid)
                else:
                    updated = candidate()
            except (ValueError, KeyError) as exc:
                message.configure(text=str(exc))
                return
            if remove:
                lab.plan.picked = None
                lab.commit(updated)
            else:
                i = index_of_id(updated, iid)
                reselect(updated, *updated.equipment[i])
            lab.status.set(("Removed" if remove else "Reset" if reset else "Updated") + f" {iid} · Undo restores")
        else:
            if lab.step != PLAN:
                lab.select("Building", PLAN)
            picked_families = [f for f in families if f in pieces[state["pid"]]["families"]]
            chosen_family = family.get()
            if chosen_family not in picked_families:
                chosen_family = own if own in picked_families else next(iter(picked_families), families[0])
            lab.equip_family.set(chosen_family)
            lab.equip_finish.set(finish.get())
            lab.equip_turn = state["turn"]
            lab.set_brush(se.BRUSH_PREFIX + state["pid"])
            if hasattr(lab, "build_brush_bar"):
                lab.build_brush_bar()
            if hasattr(lab, "equip_choices") and state["pid"] in lab.equip_choices.values():
                lab.equip_piece.set(next(k for k, v in lab.equip_choices.items() if v == state["pid"]))
                lab.pick_equipment()
        win.destroy()
        if hasattr(lab, "plan"):
            lab.plan.focus_set()

    button(controls, "Turn 90°", turn_piece, pady=4).pack(side="left")
    ttk.Combobox(controls, values=list(names), textvariable=finish, state="readonly", width=23).pack(side="left", padx=6)
    footprint_button = button(right, "Edit footprint and clearance…", edit_footprint, pady=4)
    footprint_button.pack(before=kind_note, anchor="w", pady=(0, 5))
    if old:
        button(actions, "Remove", lambda: apply(remove=True)).pack(side="left")
        button(actions, "Reset", lambda: apply(reset=True)).pack(side="left", padx=5)
    accept = button(actions, "Apply edits" if old else "Use on plan", apply, primary=True)
    accept.pack(side="right")
    button(actions, "Cancel", win.destroy).pack(side="right", padx=5)
    listing.bind("<<ListboxSelect>>", choose)
    for variable in (search, family, show, group):
        variable.trace_add("write", populate)
    finish.trace_add("write", refresh)
    for var in coords:
        var.trace_add("write", refresh)
    populate()
    try:
        win.grab_set()
    except tk.TclError:
        pass
    entry.focus_set()
    return win
