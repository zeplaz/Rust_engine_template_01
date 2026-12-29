"""Role & Game Link workspace (B2.1–B2.4). Built by ``DesignLab.build_game_step``.

Compare the linked role with a candidate beside the same plan. Preview never writes the draft;
Apply changes only the link (all plan work is preserved); Unlink keeps an editable art draft;
"Start from role template" proposes a NEW draft. A missing requirement opens Equipment filtered
to it. Only game export is blocked, with the reason (``study_role_link.export_block_reason``).
"""
from __future__ import annotations

from . import aps_theme as theme
import tkinter as tk
from tkinter import ttk

from rust_engine_mcp import study_role_link as link
from rust_engine_mcp.study_plan import catalog_rows, power_note, power_review
from rust_engine_mcp.study_role import process_note

from .studio_shell import explain_disabled

HIGHLIGHT = "#ff5a48"
MINI = 236
ACTION_WRAP = 230  # Pixels: inside the side panel at any text size.


def plan_cells_text(cells, limit=3) -> str:
    shown = ", ".join(f"{x + 1},{y + 1}" for x, y in cells[:limit])
    return shown + (f" +{len(cells) - limit}" if len(cells) > limit else "")


def show_in_plan(lab, cells):
    """Return to Plan with the same draft and frame + highlight ``cells`` (bay coordinates)."""
    from .design_lab import PLAN

    lab.select("Building", PLAN)
    plan = getattr(lab, "plan", None)
    if plan is None or not cells:
        return
    lab.shell.focus_bay(tuple(cells[0]))

    def mark():
        if not plan.winfo_exists():
            return
        plan.highlight_cells(cells)
        if hasattr(plan, "grid_box"):
            plan.describe()
        plan.focus_set()

    lab.after_idle(mark)


def open_equipment_for(lab, unit):
    from .equipment_library import open_library

    open_library(lab, unit=unit)


def draw_mini_plan(canvas, study, marks=(), selected=()):
    """The same plan as Plan, small: occupied bays, equipment, then highlighted discrepancy cells."""
    from rust_engine_mcp import study_equipment as se

    canvas.delete("all")
    p = max(4, min((MINI - 8) // max(study.width, 1), (MINI - 8) // max(study.depth, 1)))
    ox, oy = 4, 4
    for (x, y), h in study.heights().items():
        shade = min(255, 70 + 14 * h)
        canvas.create_rectangle(ox + x * p, oy + y * p, ox + (x + 1) * p, oy + (y + 1) * p,
                                fill="#%02x%02x%02x" % (40, shade // 2 + 20, shade // 2 + 40), outline=theme.COLOR_SASH_DARK)
    pieces = se.library()[1]
    for x, y, pid, turn in study.equipment:
        if pid in pieces:
            w, d = se.footprint(pieces[pid], turn)
            canvas.create_rectangle(ox + x * p + 1, oy + y * p + 1, ox + (x + w) * p - 1, oy + (y + d) * p - 1,
                                    outline=theme.COLOR_TEXT_BODY, width=1)
    canvas.create_rectangle(ox, oy, ox + study.width * p, oy + study.depth * p, outline=theme.COLOR_OUTLINE)
    for x, y in marks:
        canvas.create_rectangle(ox + x * p + 1, oy + y * p + 1, ox + (x + 1) * p - 1, oy + (y + 1) * p - 1,
                                outline=HIGHLIGHT, dash=(3, 2), width=1, tags="marks")
    for x, y in selected:
        canvas.create_rectangle(ox + x * p, oy + y * p, ox + (x + 1) * p, oy + (y + 1) * p,
                                outline=HIGHLIGHT, width=3, tags="selected")
    canvas.configure(height=oy * 2 + study.depth * p)
    return p


def build_role_workspace(lab, host):
    from .design_lab import ACCENT, CARD, INK, MUTED, WARN, PLAN, button, label, role_names

    lab.host = host
    draft = lab.draft
    current = draft.catalog_id
    ids = list(catalog_rows())
    if current and current not in ids:
        ids.insert(0, current)
    choices = ["", *ids]
    lab.note(f"{link.link_summary(draft)}\n"
             "Preview compares a role with this plan. Applying a role keeps every plan edit.")

    picker_row = tk.Frame(host, bg=CARD)
    picker_row.pack(fill="x", pady=4)
    label(picker_row, "Link this draft to a catalog role", size=9, color=MUTED).pack(fill="x")
    lab.role_picker = ttk.Combobox(picker_row, state="readonly", values=[link.UNLINKED, *role_names(ids)])
    lab.role_picker.pack(fill="x", pady=2)
    button(picker_row, "Open role in catalog admin",
           lambda: lab.game_buildings(chosen() or None)).pack(anchor="w", pady=(4, 8))
    lab.role_picker.current(choices.index(current))
    try:
        from .aps_tooltips import bind_aps_tooltip
        bind_aps_tooltip(lab.role_picker, "studio_game_building")
    except Exception:  # tooltips are optional chrome
        pass

    actions = tk.Frame(lab.panel, bg=CARD)
    actions.pack(fill="x")

    def chosen():
        i = lab.role_picker.current()
        return choices[i] if i >= 0 else lab.role_picker.get()

    def apply():
        try:
            candidate = link.apply_role(lab.draft, chosen())
        except (ValueError, AssertionError) as exc:
            lab.status.set(str(exc))
            return
        lab.commit(candidate, rebuild=True)
        lab.status.set("Role updated. The plan is unchanged. Save to keep the link or Undo to restore it.")

    def unlink():
        lab.commit(link.unlink(lab.draft), rebuild=True)
        lab.status.set("Unlinked. The draft stays editable; game export needs a role.")

    def template():
        role = chosen()
        if not role:
            lab.status.set("Choose a role first. A template starts a new draft; this one is kept.")
            return
        lab.import_game_building(role)

    lab.role_apply = button(actions, "Apply role", apply, primary=True)
    lab.role_apply.pack(fill="x", pady=2)
    explain_disabled(lab.role_apply, "Choose a different role in the list first.", lab.status_line.show_hint)
    lab.role_preview = button(actions, "Preview", lambda: preview(), selected=True)
    lab.role_preview.pack(fill="x", pady=2)
    lab.role_unlink = button(actions, "Unlink", unlink, state="normal" if current else "disabled")
    lab.role_unlink.pack(fill="x", pady=2)
    if not current:
        explain_disabled(lab.role_unlink, "Nothing is linked to unlink.", lab.status_line.show_hint)
    button(actions, "Return to Plan", lambda: lab.select("Building", PLAN)).pack(fill="x", pady=2)
    button(actions, "Save variant", lambda: lab.save_draft(copy=True)).pack(fill="x", pady=2)
    button(actions, "Start from role template (new draft)", template).pack(fill="x", pady=2)
    for item in actions.winfo_children():
        item.configure(wraplength=ACTION_WRAP, justify="center")  # Long names wrap at large text.
    lab.role_feedback = label(host, "", size=9, color=MUTED, wraplength=250, justify="left")
    lab.role_feedback.pack(fill="x", pady=(4, 2))

    label(lab.panel, "Same plan · highlighted cells conflict with the candidate", size=9, color=MUTED,
          wraplength=250, justify="left").pack(fill="x", pady=(6, 0))
    mini = tk.Canvas(lab.panel, width=MINI, height=MINI, bg=theme.COLOR_PREVIEW_PLACEHOLDER, highlightthickness=0)
    mini.pack(anchor="w", pady=4)
    lab.role_mini = mini
    label(host, "The catalog supplies gameplay defaults. Applying a link changes this draft only. Catalog editing is a separate destination.",
          size=9, color=MUTED, wraplength=250, justify="left").pack(fill="x", pady=(4, 12))
    notebook = ttk.Notebook(host)
    notebook.pack(fill="both", expand=True, pady=(4, 8))
    pages = {}
    for title in ("Role", "Plan", "Equipment", "Operations"):
        page = tk.Frame(notebook, bg=CARD, padx=8, pady=8)
        notebook.add(page, text=title)
        pages[title] = page
    details = pages["Role"]

    def section(title, text, color=MUTED):
        label(details, title, bold=True).pack(fill="x", pady=(8, 2))
        body = label(details, text, size=9, wraplength=250, justify="left", color=color)
        body.pack(fill="x")
        body.bind("<Configure>", lambda e: body.configure(wraplength=max(100, e.width - 8)))
        return body

    def preview(_event=None):
        nonlocal details
        for page in pages.values():
            for child in page.winfo_children():
                child.destroy()
        details = pages["Role"]
        role = chosen()
        # "Remove link" only when there is a link to remove.
        lab.role_apply.configure(text="Apply role" if role or not current else "Remove link")
        ready(role != current)
        try:
            result = link.compare(lab.draft, role)
        except (OSError, ValueError, KeyError) as exc:
            lab.role_feedback.configure(text=f"Cannot review this role. {exc}")
            ready(False)
            return
        lab.role_result = result
        cand, cur = result["candidate"], result["current"]
        marks = sorted({tuple(c) for d in result["discrepancies"] for c in d["cells"]})
        draw_mini_plan(mini, lab.draft, marks)
        lab.role_feedback.configure(
            text=f"{cand['fit_detail']}\n" + ("Missing · " + ", ".join(result["missing_stages"])
                                              if result["missing_stages"] else
                                              "All required stages installed" if cand["recipe"] else
                                              "No equipment recipe for this role"))
        rows = [("Inputs", ", ".join(cur["inputs"]) or "none", ", ".join(cand["inputs"]) or "none"),
                ("Outputs", ", ".join(cur["outputs"]) or "none", ", ".join(cand["outputs"]) or "none"),
                ("Build cost", str(cur.get("construction_cost") or "—"),
                 str(cand.get("construction_cost") or "—")),
                ("Missing stages", ", ".join(cur["missing"]) or "none", ", ".join(cand["missing"]) or "none")]
        compat = result["compatibility"]
        section("Compatibility with this draft", "Plan: " + ("ready" if compat["plan"] else "review highlighted issues")
                + "\nEquipment placement: " + ("valid" if compat["equipment"] else "review placements")
                + "\nProduction stages: " + ("no recipe defined" if compat["production"] is None else
                                                "complete" if compat["production"] else "required stages missing"))
        section("Construction cost", str(cand.get("construction_cost")) if cand.get("construction_cost") is not None
                else "Choose a known role to calculate the draft's construction cost.")
        table = tk.Frame(details, bg=CARD)
        for col in range(3):
            table.columnconfigure(col, weight=1)
        table.pack(fill="x", pady=(6, 0))
        for col, head in enumerate(("", "Current", "Candidate")):
            label(table, head, size=9, bold=True, color=MUTED).grid(row=0, column=col, sticky="w", padx=2)
        for r, (title, a, b) in enumerate(rows, 1):
            label(table, title, size=9).grid(row=r, column=0, sticky="nw", padx=2)
            label(table, a, size=9, color=MUTED, wraplength=150, justify="left").grid(row=r, column=1, sticky="nw", padx=2)
            label(table, b, size=9, color=WARN if a != b else MUTED, wraplength=150,
                  justify="left").grid(row=r, column=2, sticky="nw", padx=2)
        lines = []
        for row in result["rows"]:
            delta = row["delta_role"]
            lines.append(f"{row['label']} · {row['text']}"
                         + (f" ({delta:+g} {row['unit']})" if delta else "")
                         + f" · {row['source']}")
            if row["delta_tags"]:
                lines.append(f"    catalogue inherits {row['inherited']:g}; draft tags recompute {row['recomputed']:g}")
        lab.role_profile = section("Resolved profile · current → candidate", "\n".join(lines) or "Unlinked")
        details = pages["Plan"]
        plan = result["plan"]
        sockets = ", ".join(f"{n} {k}" for k, n in plan["sockets"].items()) or "none"
        section("From Plan", f"Lot {plan['lot_m'][0]} × {plan['lot_m'][1]} m · envelope "
                f"{plan['envelope_tiles'][0]} × {plan['envelope_tiles'][1]} tiles\n"
                f"Occupied {plan['occupied_m2']} m² · floor {plan['floor_m2']} m² · open {plan['open_m2']} m²\n"
                f"Yard finish {plan['yard_m2']} m² · heights {plan['heights_m'][0]}–{plan['heights_m'][1]} m\n"
                f"Access · {plan['entrances']} entrances, {plan['street']} street"
                + (f", {len(plan['blocked_doors'])} blocked" if plan["blocked_doors"] else "")
                + (" (door span data unavailable)" if not plan["access_known"] else "")
                + f"\nUtility sockets · {sockets} · {plan['outlets']} outlets")
        details = pages["Equipment"]
        section("Recipe coverage", "Installed · " + (", ".join(cand["present"]) or "none")
                + "\nOptional · " + (", ".join(cand["optional"]) or "none")
                + "\nMissing · " + (", ".join(cand["missing"]) or "none"))
        if result["discrepancies"]:
            label(details, "Discrepancies", bold=True).pack(fill="x", pady=(8, 2))
        for item in result["discrepancies"]:
            cells = [tuple(c) for c in item["cells"]]
            if item["action"][0] == "equipment":
                text = f"{item['reason']} · open Equipment"
                command = (lambda unit=item["action"][1]: open_equipment_for(lab, unit))
            else:
                where = f"Bay {plan_cells_text(cells)} · " if cells else ""
                text = where + item["reason"]
                command = (lambda c=cells: select_issue(c))
            button(details, text, command, wraplength=225, anchor="w", justify="left",
                   pady=3).pack(fill="x", pady=1)
        details = pages["Operations"]
        export = result["export"]
        section("Game export", export or "Allowed for this role. Studio saves are never blocked.",
                WARN if export else MUTED)
        candidate_row = link.catalog_row(role) or {}
        if (candidate_row.get("supply_chain_role") == "fuel_refinery"
                or candidate_row.get("equipment_recipe_id") == "industrial_fuel_refinery"):
            from .refinery_planner import build_refinery_planner
            build_refinery_planner(lab, details, link_candidate(role))
        for note in result["notes"]:
            label(details, note, size=8, color=MUTED, wraplength=250, justify="left").pack(fill="x")
        section("Process and use tags", process_note(link_candidate(role)))
        lab.power_label = section("Base catalogue power", power_note(power_review(lab.draft)))
        try:
            from .aps_tooltips import bind_aps_tooltip
            bind_aps_tooltip(lab.power_label, "studio_game_power")
        except Exception:
            pass

    def ready(on):
        """Highlight the main button only while a press would do something."""
        lab.role_apply.configure(state="normal" if on else "disabled", bg=ACCENT if on else CARD)

    def link_candidate(role):
        from dataclasses import replace
        return replace(lab.draft, catalog_id=role)

    def select_issue(cells):
        """First click highlights on the mini plan; the second opens Plan framed on the cells."""
        if getattr(lab, "role_selected", None) == cells:
            show_in_plan(lab, cells)
            return
        lab.role_selected = cells
        marks = sorted({tuple(c) for d in lab.role_result["discrepancies"] for c in d["cells"]})
        draw_mini_plan(mini, lab.draft, marks, cells)
        lab.status.set(f"Bay {plan_cells_text(cells)} highlighted · click again to edit it in Plan")

    lab.role_picker.bind("<<ComboboxSelected>>", preview)
    lab.role_select_issue = select_issue
    preview()
    return host
