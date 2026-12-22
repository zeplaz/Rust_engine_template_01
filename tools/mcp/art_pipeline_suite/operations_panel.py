"""Review & export panels (B2.10, B2.11): game export gate and the Operations projection.

``build_review_panels(lab, host)`` adds both to the Review step. The export gate comes from
``study_export_extent.export_gate`` (via ``study_materials.export_review``): unsupported game export is
disabled with its reason, every violation and Studio-only item is listed, and "Prepare compatible copy"
saves a NEW draft without the Studio-only slots (the open draft is untouched). The Operations panel is a
dated projection, never a measured tick; selecting a bottleneck returns to Plan with its cells highlighted.
"""
from __future__ import annotations

import tkinter as tk
from tkinter import messagebox, simpledialog

from rust_engine_mcp import study_kit_review as kits
from rust_engine_mcp import study_materials as sm
from rust_engine_mcp import study_operations as ops

from .role_workspace import plan_cells_text, show_in_plan


def promote_export(lab):
    """Install the current exported revision after reviewing its destination."""
    if not lab.flush():
        return
    from rust_engine_mcp.studio_promote import install_report

    gate = sm.export_review(lab.draft)
    if not gate["enabled"]:
        lab.status.set(gate["reason"])
        return
    exported = lab.exports.get("Building")
    if not exported or exported[1] != lab.draft:
        lab.status.set("Export the current building draft before promotion.")
        return
    catalog_id = simpledialog.askstring("Promote building", "Building catalog row ID",
                                       initialvalue=lab.draft.catalog_id or "", parent=lab)
    if not catalog_id or not catalog_id.strip():
        return
    gate = sm.export_review(lab.draft, base_catalog_id=catalog_id.strip())
    if not gate["enabled"]:
        lab.status.set(gate["reason"])
        return
    variant = simpledialog.askstring("Save game variant", "Variant ID (letters, digits, _ or -)",
                                     parent=lab)
    if not variant or not variant.strip():
        return
    name = getattr(lab, "names", {}).get("Building") or catalog_id.strip()
    if not messagebox.askyesno("Promote building",
                              f"Install {catalog_id.strip()}.{variant.strip()} as a separate building? "
                              "The base role and other designs will stay unchanged.",
                              parent=lab):
        return
    try:
        result = install_report(exported[0], catalog_id.strip(), variant=variant.strip(),
                                display_name=f"{name} · {variant.strip()}")
    except (OSError, ValueError, KeyError, TypeError) as exc:
        lab.status.set(f"Promotion failed: {exc}")
        messagebox.showerror("Promotion failed", str(exc), parent=lab)
        return
    lab.status.set(f"Installed {result['package']}")


def prepare_copy(lab, create=None):
    """Save the compatible copy as a new project; returns (path, name, copy, stripped) or None."""
    from rust_engine_mcp.studio_projects import new_project

    create = create or new_project
    copy, stripped = sm.prepare_compatible_copy(lab.draft)
    name = (str(getattr(lab, "names", {}).get("Building") or "Building") + " · compatible")[:80]
    try:
        path = create("Building", name, copy)
    except (OSError, ValueError) as exc:
        lab.status.set(f"Could not save the compatible copy. {exc}")
        return None
    lab.status.set(f"Saved '{name}' without {len(stripped)} Studio-only item(s). This draft is unchanged.")
    lab.compatible_copy = (path, name, copy, stripped)
    return path, name, copy, stripped


def open_copy(lab):
    saved = getattr(lab, "compatible_copy", None)
    if saved and lab.confirm_replace("Building"):
        path, name, copy, _ = saved
        lab.activate("Building", copy, path, name)
        if hasattr(lab, "rebuild"):
            lab.rebuild()


def build_export_gate(lab, host):
    from .design_lab import MUTED, WARN, button, label

    review = sm.export_review(lab.draft)
    lab.export_gate = review
    frame = tk.Frame(host, bg=host.cget("bg"))
    frame.pack(fill="x", pady=(8, 0))
    label(frame, "Game export", bold=True).pack(fill="x")
    head = ("Enabled · every slot has a game reader and the footprint fits the limits." if review["enabled"]
            else "Disabled · " + review["reason"])
    lab.export_gate_label = label(frame, head, size=9, color=MUTED if review["enabled"] else WARN,
                                  wraplength=250, justify="left")
    lab.export_gate_label.pack(fill="x")
    exported = lab.exports.get("Building")
    can_promote = review["enabled"] and exported is not None and exported[1] == lab.draft
    lab.promote_button = button(frame, "Promote exported building", lambda: promote_export(lab),
                                state="normal" if can_promote else "disabled")
    lab.promote_button.pack(fill="x", pady=3)
    if review["enabled"] and not can_promote:
        label(frame, "Export the current draft to enable promotion.", size=9, color=MUTED).pack(fill="x")
    limits = review["limits"]
    label(frame, f"Limits · {limits['min_bays_per_axis']} bays or more per side, {limits['max_total_bays']} bays in all, "
                 f"{limits['storeys']} storeys. A bay is {limits['bay_m']} m.",
          size=8, color=MUTED, wraplength=250, justify="left").pack(fill="x")
    for v in review["violations"]:
        cells = [tuple(p) for p in v["at"]] if v.get("frame") == "lot bay" else []
        text = f"{'Blocks' if v['blocks_export'] else 'Left out'} · {v['reason']}"
        if cells:
            button(frame, f"Bay {plan_cells_text(cells)} · " + text, lambda c=cells: show_in_plan(lab, c),
                   wraplength=225, anchor="w", justify="left", pady=3).pack(fill="x", pady=1)
        else:
            label(frame, text, size=9, color=WARN if v["blocks_export"] else MUTED, wraplength=250,
                  justify="left").pack(fill="x")
    if review["studio_only"]:
        label(frame, "Studio-only (no game reader)", size=9, bold=True).pack(fill="x", pady=(6, 0))
        for row in review["studio_only"][:12]:
            label(frame, f"{row['preview']} · {row['label']}", size=9, color=MUTED, wraplength=250,
                  justify="left").pack(fill="x")
        if len(review["studio_only"]) > 12:
            label(frame, f"… and {len(review['studio_only']) - 12} more", size=9, color=MUTED).pack(fill="x")
        lab.prepare_copy_button = button(frame, "Prepare compatible copy (new draft)", lambda: prepare_copy(lab))
        lab.prepare_copy_button.pack(fill="x", pady=3)
        button(frame, "Open the compatible copy", lambda: open_copy(lab)).pack(fill="x", pady=2)
    return review


def apply_kit_plan(lab, make, done):
    """Commit a plan made from the current draft as one undo step."""
    if not lab.flush():
        return
    try:
        plan = make(lab.draft)
    except ValueError as exc:
        lab.status.set(str(exc))
        return
    lab.commit(plan, rebuild=True)
    lab.status.set(done)


def use_starter(lab):
    if (lab.draft.equipment or lab.draft.edits) and not messagebox.askyesno(
            "Use starter plan", "Replace this plan with a starter for the linked role? Undo brings this plan back.",
            parent=lab):
        return
    apply_kit_plan(lab, kits.starter, "Starter plan placed. Move, add or remove anything.")


def build_kit_review(lab, host):
    """PK-4: is this process plant complete, and can people reach every unit?"""
    from .design_lab import MUTED, WARN, button, label

    rows = kits.kit_review(lab.draft)
    lab.kit_review = rows
    lab.starter_button = lab.add_missing_button = None
    if not rows:
        return rows
    frame = tk.Frame(host, bg=host.cget("bg"))
    frame.pack(fill="x", pady=(8, 0))
    label(frame, "Process kit", bold=True).pack(fill="x")
    bad = any(row["ok"] is False for row in rows)
    label(frame, kits.headline(rows), size=9, color=WARN if bad else MUTED, wraplength=250,
          justify="left").pack(fill="x")
    for row in rows:
        text = ("⚠  " if row["ok"] is False else "✓  " if row["ok"] else "") + row["text"]
        if row["check"] != "optional":
            text += f" · {row['game']}"
        if row["cells"] and row["ok"] is not True:
            button(frame, text, lambda c=row["cells"]: show_in_plan(lab, c), wraplength=225, anchor="w",
                   justify="left", pady=3).pack(fill="x", pady=1)
        else:
            label(frame, text, size=9, color=WARN if row["ok"] is False else MUTED, wraplength=250,
                  justify="left").pack(fill="x")
    if any(row["check"] == "units" and not row["ok"] for row in rows):
        lab.add_missing_button = button(frame, "Add missing units", lambda: apply_kit_plan(
            lab, kits.add_missing, "Missing units placed on open ground. Move them where you like."))
        lab.add_missing_button.pack(fill="x", pady=(4, 0))
    lab.starter_button = button(frame, "Use a starter plan", lambda: use_starter(lab))
    lab.starter_button.pack(fill="x", pady=3)
    return rows


def build_operations(lab, host):
    from .design_lab import MUTED, WARN, button, label

    result = ops.projection(lab.draft)
    lab.operations = result
    frame = tk.Frame(host, bg=host.cget("bg"))
    frame.pack(fill="x", pady=(8, 0))
    label(frame, "Operations", bold=True).pack(fill="x")
    label(frame, "Design forecast · based on the linked role and installed equipment", size=9, color=MUTED,
          wraplength=250, justify="left").pack(fill="x")
    lab.operations_label = label(frame, result["label"], size=8, color=MUTED, wraplength=250, justify="left")
    lab.operations_label.pack(fill="x")
    label(frame, result["headline"], size=9, color=WARN if result["primary"] else MUTED, wraplength=250,
          justify="left").pack(fill="x", pady=(2, 4))
    if lab.draft.catalog_id:
        label(frame, "  ·  ".join(f"{c['label']} {c['text']}" for c in result["costs"]), size=9,
              wraplength=250, justify="left").pack(fill="x")
    recipe = result["recipe"]
    q = result["quantities"]
    price = result["construction"] if result["construction"] is not None else "link a role to forecast"
    label(frame, f"Build cost · {price}  ·  {q['ticks']} ticks\n"
          f"Labour {q['labour']} work units\nConcrete {q['concrete']}  ·  Steel {q['steel']}\n"
          f"Construction fuel {q['fuel']}  ·  Machinery {q['machinery']}",
          size=9, wraplength=250, justify="left").pack(fill="x")
    label(frame, f"Role inputs: {', '.join(recipe['inputs']) or 'none'}\nRole outputs: {', '.join(recipe['outputs']) or 'none'}",
          size=9, wraplength=250, justify="left").pack(fill="x")
    capacity = result["installed"]["installed_capacity_per_tick"]
    last = getattr(lab, "game_runs", {}).get("Building")
    samples = (last["run"].get("operations", [])
               if last and last.get("study") == lab.draft else [])
    measured = "Measured output: not available (run the current design in game)"
    if samples:
        measured = "Measured production windows: " + "; ".join(
            f"site {s['entity']} tick {s['tick']}, {s['ticks']} ticks: "
            + ", ".join(f"{tag} {value / s['ticks']:g}/tick" for tag, value in s['produced_by_tag'].items())
            + ("; consumed " + ", ".join(f"{tag} {value / s['ticks']:g}/tick"
                 for tag, value in s['consumed_by_tag'].items())
               if isinstance(s.get('consumed_by_tag'), dict) else "; consumption not modelled")
            for s in samples)
    records = [r for r in (ops.site_record(s) for s in samples) if r]
    for text in [line for r in records for line in ops.refinery_lines(r)] or [f"Refinery: {ops.NOT_MEASURED}"]:
        label(frame, text, size=9, wraplength=250, justify="left").pack(fill="x")
    for text in (
        "Projected installed capacity: " + ops.format_value(capacity, "units/tick"),
        measured,
        f"Equipment staffing: {result['installed']['equipment_workers']} workers in addition to role staffing",
        "Maintenance: " + str(result["maintenance"] if result["maintenance"] is not None else "not available"),
        "Damage: not available (no placed-site tick)",
    ):
        label(frame, text, size=9, wraplength=250, justify="left").pack(fill="x")
    for s in result["stages"]:
        label(frame, f"{s['need'][0]} · {s['stage'].replace('_', ' ')} · {s['status']}"
                     + (f" ×{s['count']}" if s["count"] > 1 else ""), size=9,
              color=MUTED if s["status"] == "installed" else WARN).pack(fill="x")
    lab.bottleneck_buttons = []
    for i, b in enumerate(result["bottlenecks"]):
        cells = [tuple(c) for c in b["cells"]]
        where = f"Bay {plan_cells_text(cells)} · " if cells else ""
        if cells:
            item = button(frame, where + b["reason"], lambda c=cells: show_in_plan(lab, c),
                          wraplength=225, anchor="w", justify="left", pady=3)
        else:
            from .role_workspace import open_equipment_for
            item = button(frame, f"{b['reason']} · open Equipment",
                          lambda unit=b["stage"]: open_equipment_for(lab, unit),
                          wraplength=225, anchor="w", justify="left", pady=3)
        item.pack(fill="x", pady=1)
        lab.bottleneck_buttons.append(item)
    label(frame, "Hidden predictions (no authoritative model)", size=9, bold=True).pack(fill="x", pady=(6, 0))
    for h in result["hidden"]:
        label(frame, f"{h['name']} · needs {h['missing_input']}", size=8, color=MUTED, wraplength=250,
              justify="left").pack(fill="x")
    return result


def build_review_panels(lab, host):
    """Hook for ``DesignLab.review`` (Building only)."""
    build_kit_review(lab, host)
    gate = build_export_gate(lab, host)
    build_operations(lab, host)
    return gate
