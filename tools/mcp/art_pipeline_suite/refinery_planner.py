"""Illustrative refinery scenarios: a read-only comparison of the current draft."""
from __future__ import annotations
import tkinter as tk
from tkinter import ttk


GRADES = ("LightSweet", "LightSour", "HeavySweet", "HeavySour")


def build_refinery_planner(lab, host, study):
    from .design_lab import CARD, MUTED, WARN, button, label
    from rust_engine_mcp.refinery_model import forecast

    label(host, "Refinery scenario planner", bold=True).pack(fill="x", pady=(10, 4))
    label(host, "Illustrative batch yields. An available parallel unit keeps its stage open. Rates, utilities and storage limits are excluded.",
          size=9, color=MUTED, wraplength=500, justify="left").pack(fill="x", pady=(0, 8))
    controls = tk.Frame(host, bg=CARD)
    controls.pack(fill="x", pady=4)
    label(controls, "Feed mass (kg)", size=9).grid(row=0, column=0, sticky="w")
    mass = tk.StringVar(host, "1000")
    ttk.Entry(controls, textvariable=mass, width=12).grid(row=1, column=0, sticky="ew", padx=(0, 8))
    label(controls, "Unit outage", size=9).grid(row=0, column=1, sticky="w")
    outage = ttk.Combobox(controls, state="readonly")
    outage.grid(row=1, column=1, sticky="ew")
    controls.columnconfigure(1, weight=1)
    feedback = label(host, "", size=9, color=WARN, wraplength=500, justify="left")
    feedback.pack(fill="x", pady=4)
    table = ttk.Treeview(host, columns=("grade", "api", "sulfur", "volume", "processed", "Gasoline", "Diesel", "JetFuel", "Residue"),
                         show="headings", height=4, selectmode="browse")
    for col in table["columns"]:
        heads = {"grade": "grade", "api": "API °", "sulfur": "S % mass", "volume": "feed m³"}
        table.heading(col, text=heads.get(col, col + " kg"))
        table.column(col, width=100 if col == "grade" else 75, minwidth=60, stretch=True)
    table.pack(fill="x", pady=6)
    scroll = ttk.Scrollbar(host, orient="horizontal", command=table.xview)
    scroll.pack(fill="x")
    table.configure(xscrollcommand=scroll.set)
    notes = label(host, "", size=9, color=MUTED, wraplength=500, justify="left")
    notes.pack(fill="x", pady=6)
    units = []
    results = {}

    def details(_event=None):
        selected = table.selection()
        if selected:
            row = results.get(selected[0], {})
            notes.configure(text="\n".join(row.get("reasons", [])) or "All modeled processing requirements are available.")

    def compare(_event=None):
        try:
            if not mass.get().strip().isdecimal():
                raise ValueError("Enter a positive whole number of kilograms.")
            kg = int(mass.get())
            if kg <= 0:
                raise ValueError("Enter a positive whole number of kilograms.")
            index = outage.current()
            offline = units[index-1][0] if index > 0 and index <= len(units) else None
            computed = {grade: forecast(study, grade, kg, offline_id=offline) for grade in GRADES}
            normal = {grade: forecast(study, grade, kg) for grade in GRADES} if offline else computed
            baseline = normal[GRADES[0]]
            if offline:
                for grade, result in computed.items():
                    changes = [f"{key} {value-normal[grade]['products'][key]:+,} kg"
                               for key, value in result["products"].items()
                               if value != normal[grade]["products"][key]]
                    result["reasons"].append("Change from all online · " + (", ".join(changes) or "no yield change"))
        except (OSError, ValueError, TypeError, KeyError) as exc:
            table.delete(*table.get_children())
            results.clear()
            notes.configure(text="")
            feedback.configure(text=str(exc))
            return
        units[:] = baseline.get("units", [])
        outage.configure(values=["All units online", *[f"{name} ({uid})" for uid, name in units]])
        outage.current(index if 0 <= index <= len(units) else 0)
        selected = table.selection()
        table.delete(*table.get_children())
        results.clear()
        results.update(computed)
        for grade, row in computed.items():
            products = row.get("products", {})
            table.insert("", "end", iid=grade, values=(grade, f"{row.get('api_gravity', 0):.1f}",
                         f"{row.get('sulfur_mg_per_kg', 0) / 10000:.2f} %", f"{row.get('volume_m3', 0):,.1f}",
                         f"{row.get('processed', 0):,.1f}",
                         *[f"{products.get(name, 0):,.1f}" for name in ("Gasoline", "Diesel", "JetFuel", "Residue")]))
        feedback.configure(text="Outage scenario: inspect processed mass and selected grade notes for remaining capacity."
                           if offline else "All units online. Select a grade to inspect processing constraints.")
        table.selection_set(selected[0] if selected else GRADES[0])
        details()

    button(host, "Compare feed grades", compare).pack(anchor="w", pady=4)
    outage.bind("<<ComboboxSelected>>", compare)
    table.bind("<<TreeviewSelect>>", details)
    mass_entry = controls.grid_slaves(row=1, column=0)[0]
    mass_entry.bind("<Return>", compare)
    notes.bind("<Configure>", lambda e: notes.configure(wraplength=max(100, e.width-8)))
    compare()
    return host
