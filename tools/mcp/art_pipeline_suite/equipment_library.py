"""Process equipment browser and placed-instance inspector (B2.5, B2.6).

Library mode: required / installed / optional filters, search by function or kit, grouping by family,
recipe slot, model or variant, cards with scale, metric dimensions, connection types, capacity (or the
missing kit field), mount, clearance, ports, missing dependencies, geometry and finish, and a ghost of
the occupied area and connectors in the chosen material. Instance mode edits one placed piece by its
stable instance id: swap, turn, move, finish, reset, remove; lost connections are listed before a
replacement and every edit is labelled Cosmetic or Simulation before Apply.
"""
import tkinter as tk
from tkinter import ttk

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_equipment_browser as eb
from rust_engine_mcp.study_instances import id_at, index_of_id

from . import studio_links
from .aps_tk import mark_choice
from .kit_workspace import confirm_leave, draw_piece, open_kits
from .studio_shell import follow_popup_rules


def finish_ids(lab):
    """Finish label -> material id. Built here when the Plan toolbox has not built it yet."""
    ids = getattr(lab, "finish_ids", None)
    if not ids:
        ids = {se.finish_label(None): None}
        ids.update({se.finish_label(m): m for m in se.finish_choices()})
        lab.finish_ids = ids
    return ids


GROUP_WORDS = {"Family": "Family", "Recipe slot": "Job in the role", "Model": "Model", "Variant": "Version"}


CHANGE_WORDS = {"Cosmetic": "Changes the look only.", "Simulation": "Changes how the site works."}


def plain(text) -> str:
    """An id as words: ``oil_well`` reads Oil well."""
    text = str(text).replace("_", " ")
    return text[:1].upper() + text[1:]


def card_text(c) -> str:
    """Library card body: one fact per line, metric units, unknowns named."""
    w, d, h = c["dims_m"]
    ports = ", ".join(f"{p['kind']} {p['facing']}" for p in c["ports"]) or "none"
    lines = [f"{w:g} × {d:g} m on the plan · {h:g} m tall   ({c['scale']})",
             f"Stands on · {plain(c['mount'])}",
             f"Free space around it · {c['clearance_bays']} bays ({c['clearance_m']:g} m)",
             f"Connects · {', '.join(c['connection_types']) or 'nothing'}",
             f"Connection points · {ports}   ·   outlets {c['outlets']}",
             "Capacity · " + (f"{c['capacity']['value']:g} {c['capacity']['unit']}" if c["capacity"] is not None else "not set for this kit"),
             f"Finish · {se.finish_label(c['finish'])}",
             f"Job in the linked role · {plain(c['role'] + ' ' + c['slot']) if c['slot'] else 'none'}"
             + (f"   ·   on the plan {c['installed']}" if c["installed"] else "")]
    if c["rated_capacity_per_tick"] is not None:
        lines.append(f"Output · {c['rated_capacity_per_tick']:g} per game step")
    if c["workers_required"] is not None:
        lines.append(f"Workers · {c['workers_required']}")
    if c["missing"]:
        lines.append("Missing · " + "; ".join(c["missing"]))
    return "\n".join(lines)


def open_library(lab, index=None, *, unit=None):
    """Library (index None) or instance inspector (index = equipment row). ``unit`` opens the
    library filtered to one missing requirement (from Role & Game Link)."""
    from .design_lab import BG, CARD, MUTED, INK, WARN, PLAN, label, button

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
    family = tk.StringVar(win, plain((own if own in families else families[0]) if old or own else all_label))
    if unit and not old:
        family.set(plain(own if own in families else all_label))
    family_id = lambda: next((f for f in fam_values if plain(f) == family.get()), family.get())
    show = tk.StringVar(win, start["filter"])
    group = tk.StringVar(win, GROUP_WORDS[start["group"]])
    search = tk.StringVar(win, start["search"])
    finish = tk.StringVar(win, se.finish_label(se.finish_for(source, *old[:3])) if old else lab.equip_finish.get())
    if finish.get() not in names:
        finish.set(se.finish_label(None))
    state = dict(turn=old[3] if old else getattr(lab, "equip_turn", 0),
                 pid=old[2] if old else lab.brush.get().removeprefix(se.BRUSH_PREFIX))
    visible = []
    label(left, "REPLACE MODEL · same family" if old else "PROCESS EQUIPMENT", size=9, color=MUTED, bold=True).pack(fill="x")
    label(left, "Equipment family", size=9, color=MUTED).pack(fill="x")
    ttk.Combobox(left, textvariable=family, values=[plain(v) for v in fam_values], state="readonly").pack(fill="x", pady=4)
    if not old:
        filters = tk.Frame(left, bg=BG)
        filters.pack(fill="x", pady=2)
        for name in eb.FILTERS:
            tk.Radiobutton(filters, text=name, value=name, variable=show, bg=BG, fg=INK, selectcolor=CARD,
                           activebackground=BG, activeforeground=INK, indicatoron=False, relief="flat",
                           padx=6, pady=2).pack(side="left", padx=1)
        mark_choice(filters.winfo_children(), show)
        row = tk.Frame(left, bg=BG)
        row.pack(fill="x", pady=2)
        label(row, "Group by", size=9).pack(side="left")
        ttk.Combobox(row, textvariable=group, values=list(GROUP_WORDS.values()), state="readonly", width=15).pack(side="left", padx=6)
    label(left, "Search by name, job or connection", size=9).pack(fill="x")
    entry = ttk.Entry(left, textvariable=search)
    entry.pack(fill="x", pady=4)
    listing = tk.Listbox(left, bg=CARD, fg=INK, selectbackground=INK, selectforeground=BG,
                         exportselection=False, width=42, height=16, relief="flat", font=("Segoe UI", 10))
    scroll = ttk.Scrollbar(left, command=listing.yview)
    listing.configure(yscrollcommand=scroll.set)
    scroll.pack(side="right", fill="y")
    listing.pack(fill="both", expand=True)
    empty = label(left, "", size=9, color=WARN, wraplength=300, justify="left")
    empty.pack(fill="x")
    title = label(right, "", bold=True, color=INK)
    title.pack(fill="x")
    view = tk.Canvas(right, width=320, height=212, bg=CARD, highlightthickness=0)
    view.pack(pady=5)
    label(right, "Teal outline: space used · amber dots: connections · shown in the chosen finish", size=8,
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
        label(right, f"Piece {iid} · bay {old[0]+1},{old[1]+1}\nCan connect to · {links}", size=9,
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

    def open_material():
        material = names.get(finish.get())
        win.destroy()
        studio_links.open(lab, "material", material)

    def refresh(*_):
        material_button.configure(state="normal" if names.get(finish.get()) else "disabled")
        view.delete("all")
        accept.configure(state="disabled")
        kit_button.configure(state="disabled")
        message.configure(text="")
        kind_note.configure(text="")
        pid = state["pid"]
        if not pid or pid not in pieces:
            title.configure(text="No matching kit")
            detail.configure(text="")
            return
        p = pieces[pid]
        kit_button.configure(state="normal")
        draw_piece(view, p, state["turn"], names[finish.get()])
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
            kind_note.configure(text=CHANGE_WORDS.get(kind, why) if updated != source else "No change yet")
            warn = []
            if lost:
                warn.append("Replacement loses " + ", ".join(f"{l['kind']} to {l['label']}" for l in lost))
            missing = se.summary(updated)["missing"]
            if missing:
                warn.append("Still required: " + ", ".join(missing))
            message.configure(text="\n".join(warn))
        else:
            g = eb.ghost(source, pid, 0, 0, state["turn"], names[finish.get()])
            kind_note.configure(text=f"Covers {len(g['cells'])} bays · {len(g['ports'])} connection points. "
                                     "Placing it changes how the site works; the finish only changes the look.")
        accept.configure(state="normal")

    def populate(*_):
        listing.delete(0, "end")
        visible.clear()
        fam = None if family.get() == all_label else family_id()
        if old:
            groups = [("Installed", [eb.card(source, old[2])])]
            groups += [("Swap", [eb.card(source, c["piece_id"]) for c in eb.swap_choices(source, iid)
                                 if not search.get() or search.get().casefold() in c["label"].casefold()])]
        else:
            try:
                groups = eb.browse(source, filter=show.get(), search=search.get(), group=next(k for k, v in GROUP_WORDS.items() if v == group.get()), family=fam)
            except ValueError as err:
                empty.configure(text=str(err))
                groups = []
        for heading, cards in groups:
            for c in cards:
                lost = eb.lost_connections(source, iid, c["piece_id"]) if old and c["piece_id"] != old[2] else []
                tail = f"   ·   loses {', '.join(l['kind'] for l in lost)}" if lost else ""
                tail += f"   ·   on the plan {c['installed']}" if c["installed"] and not old else ""
                listing.insert("end", f"{plain(heading).replace('this recipe', 'this role')}   ·   {c['label']}{tail}")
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

    def edit_kit():
        """Leave this window for the kit page. A placed piece stays marked for swapping."""
        if lab.draft != source:
            message.configure(text="The plan changed. Reopen this inspector.")
            return
        if not confirm_leave(lab):
            return
        lab.kit_doc = None
        win.destroy()
        open_kits(lab, state["pid"], iid if old and state["pid"] == old[2] else None)

    def reselect(study, x, y, pid, turn):
        if not lab.commit(study):
            return False
        lab.plan.picked = (x, y, pid, turn)
        if hasattr(lab.plan, "highlight_pick"):
            lab.plan.highlight_pick()
        return True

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
                done = lab.commit(updated)
                if done:
                    lab.plan.picked = None
            else:
                i = index_of_id(updated, iid)
                done = reselect(updated, *updated.equipment[i])
            if not done:
                message.configure(text=lab.status.get())  # A locked layer: the window stays.
                return
            lab.status.set(("Removed" if remove else "Reset" if reset else "Updated") + f" {iid} · Undo restores")
        else:
            if lab.step != PLAN:
                lab.select("Building", PLAN)
            picked_families = [f for f in families if f in pieces[state["pid"]]["families"]]
            chosen_family = family_id()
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
    kit_button = button(right, "Edit or update this kit…", edit_kit, pady=4)
    kit_button.pack(before=kind_note, anchor="w", pady=(0, 5))
    material_button = button(right, "Open material", open_material, pady=4)
    material_button.pack(before=kind_note, anchor="w", pady=(0, 5))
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
    follow_popup_rules(win, focus=entry)
    return win
