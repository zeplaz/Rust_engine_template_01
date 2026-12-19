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
             f"Connections · {', '.join(c['connection_types']) or 'none'}",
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


def open_footprint_editor(parent, piece, on_save, *, recipe=None, check_placement=None):
    """Preview a centred footprint from above and save it with its own piece id."""
    from .design_lab import BG, CARD, ACCENT, MUTED, WARN, label, button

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
    label(body, "Click the grid or enter dimensions in 4 m bays.",
          color=MUTED, size=9).pack(anchor="w")
    width, depth = [tk.StringVar(win, str(n)) for n in piece["footprint_bays"]]
    initial_radius, _ = se.clearance_rule(piece, recipe)
    clearance = tk.StringVar(win, str(initial_radius))
    inherit = tk.BooleanVar(win, variants.CLEARANCE_OVERRIDE not in piece)
    edit_mode = tk.StringVar(win, "Footprint")
    name = tk.StringVar(win)
    capacity = tk.StringVar(win, str(piece.get("rated_capacity_per_tick", "")))
    workers = tk.StringVar(win, str(piece.get("workers_required", "")))
    dims = tk.Frame(body, bg=BG)
    dims.pack(fill="x", pady=5)
    for title, variable in (("Width", width), ("Depth", depth)):
        label(dims, title).pack(side="left", padx=(0, 5))
        ttk.Spinbox(dims, textvariable=variable, from_=1, to=variants.MAX_BAYS,
                    width=4).pack(side="left", padx=(0, 14))
    clearance_row = tk.Frame(body, bg=BG)
    clearance_row.pack(fill="x", pady=4)
    label(clearance_row, "Clearance").pack(side="left", padx=(0, 5))
    radius_input = ttk.Spinbox(clearance_row, textvariable=clearance, from_=0,
                               to=variants.MAX_CLEARANCE_BAYS, width=4)
    radius_input.pack(side="left")
    ttk.Checkbutton(clearance_row, text="Use recipe / kit rule", variable=inherit).pack(side="left", padx=8)
    mode_row = tk.Frame(body, bg=BG)
    mode_row.pack(fill="x")
    for mode in ("Footprint", "Clearance"):
        ttk.Radiobutton(mode_row, text=f"Draw {mode.lower()}", value=mode,
                        variable=edit_mode).pack(side="left", padx=(0, 5))
    grid_px, pad = 290, 6
    grid_view = {}
    canvas = tk.Canvas(body, width=grid_px + 2 * pad, height=grid_px + 2 * pad,
                       bg=CARD, highlightthickness=0)
    canvas.pack()
    label(body, "Teal footprint · Purple clearance · Amber ports · Red outlets", color=MUTED,
          size=9).pack(anchor="w", pady=4)
    status = label(body, "", color=WARN, size=9, wraplength=370, justify="left")
    status.pack(fill="x")

    def draft_piece():
        trial = variants.resize(piece, int(width.get()), int(depth.get()))
        return variants.with_clearance(trial, None if inherit.get() else int(clearance.get()))

    def redraw(*_):
        canvas.delete("all")
        grid_view.clear()
        status.configure(text="")
        radius_input.configure(state="disabled" if inherit.get() else "normal")
        try:
            trial = draft_piece()
        except ValueError as err:
            status.configure(text=str(err))
            return
        w, d = trial["footprint_bays"]
        radius, source = se.clearance_rule(trial, recipe)
        margin = radius + 1
        span = max(8, max(w, d) + 2 * margin + 1)
        cell = grid_px / span
        origin = pad + cell * margin
        grid_view.update(origin=origin, cell=cell, width=w, depth=d)
        problem = check_placement(trial) if check_placement else None
        halo_color = WARN if problem and "clear" in problem else "#9275c5"
        if radius:
            canvas.create_rectangle(origin - radius * cell, origin - radius * cell,
                                    origin + (w + radius) * cell, origin + (d + radius) * cell,
                                    fill=halo_color, stipple="gray25", outline=halo_color, width=2)
        canvas.create_rectangle(origin, origin, origin + w * cell, origin + d * cell, fill=CARD, width=0)
        for i in range(span + 1):
            p = pad + i * cell
            canvas.create_line(p, pad, p, pad + grid_px, fill=BG)
            canvas.create_line(pad, p, pad + grid_px, p, fill=BG)
        canvas.create_rectangle(origin, origin, origin + w * cell, origin + d * cell,
                                outline=WARN if problem and halo_color != WARN else ACCENT, width=2)

        def pixel(metres):
            return origin + cell * metres / se.BAY_M

        problems = []
        for part in trial["primitive"]["Group"]:
            x0, y0, x1, y1, _ = se.process_kits.shape_extent(part["shape"], part["offset_m"])
            fits = 0 <= x0 <= x1 <= w * se.BAY_M and 0 <= y0 <= y1 <= d * se.BAY_M
            canvas.create_rectangle(pixel(x0), pixel(y0), pixel(x1), pixel(y1), fill=MUTED if fits else WARN)
            if not fits:
                problems.append("Equipment extends beyond the footprint.")
        for key, color in (("ports", WARN), ("outlets", "#f16a61")):
            for marker in trial.get(key, []):
                mx, my, _ = marker["local_m"]
                x, y = pixel(mx), pixel(my)
                canvas.create_oval(x - 3, y - 3, x + 3, y + 3, fill=color, outline=BG)
        if problem:
            problems.append(problem)
        status.configure(text="\n".join([f"Effective clearance · {radius} bays ({radius * se.BAY_M:g} m) · {source}",
                                        *dict.fromkeys(problems)]))

    def pick(event):
        if not grid_view:
            return
        x, y = (int((p - grid_view["origin"]) // grid_view["cell"]) for p in (event.x, event.y))
        if edit_mode.get() == "Clearance":
            radius = max(0, -x, -y, x - grid_view["width"] + 1, y - grid_view["depth"] + 1)
            if radius <= variants.MAX_CLEARANCE_BAYS:
                clearance.set(str(radius))
                inherit.set(False)
        elif 0 <= x < variants.MAX_BAYS and 0 <= y < variants.MAX_BAYS:
            width.set(str(int(x) + 1))
            depth.set(str(int(y) + 1))

    def save():
        try:
            trial = draft_piece()
            pid = variants.save(piece["piece_id"], name.get().strip(), int(width.get()), int(depth.get()),
                                clearance_bays=trial.get(variants.CLEARANCE_OVERRIDE),
                                rated_capacity_per_tick=float(capacity.get()) if capacity.get().strip() else None,
                                workers_required=int(workers.get()) if workers.get().strip() else None)
        except (ValueError, OSError) as err:
            status.configure(text=str(err))
            return
        close()
        on_save(pid)

    operations = tk.Frame(body, bg=BG)
    operations.pack(fill="x", pady=4)
    for title, variable in (("Output per tick", capacity), ("Workers", workers)):
        label(operations, title, size=9).pack(side="left", padx=(0, 5))
        ttk.Entry(operations, textvariable=variable, width=8).pack(side="left", padx=(0, 12))
    row = tk.Frame(body, bg=BG)
    row.pack(fill="x", pady=5)
    label(row, "Variant name").pack(side="left", padx=(0, 6))
    entry = ttk.Entry(row, textvariable=name, width=18)
    entry.pack(side="left", fill="x", expand=True)
    button(row, "Save variant", save, primary=True).pack(side="right", padx=(6, 0))
    canvas.bind("<Button-1>", pick)
    for var in (width, depth, clearance, inherit):
        var.trace_add("write", redraw)
    redraw()
    win.grab_set()
    entry.focus_set()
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
        label(right, f"Instance {iid} · bay {old[0]+1},{old[1]+1}\nConnections · {links}", size=9,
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
                tail = f"   ·   loses {', '.join(l['kind'] for l in lost)}" if lost else ""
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
                              check_placement=check_placement if old else None)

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
