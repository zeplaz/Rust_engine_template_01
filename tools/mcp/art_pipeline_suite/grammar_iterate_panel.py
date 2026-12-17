"""GRAMMAR-ITER-001 — Iterate grammar panel for Assembly tab."""

from __future__ import annotations

import json
import tkinter as tk
from tkinter import ttk
from typing import Any, Callable

from rust_engine_mcp import assembly, building_grammar
from rust_engine_mcp.aps_grammar_labels import human_label
from rust_engine_mcp.grammar_iterate import iterate_grammar
from rust_engine_mcp.paths import repo_root

from .aps_inline_feedback import set_inline_status
from .aps_theme import COLOR_TEXT_HINT, COLOR_TEXT_SUBTLE, FONT_SMALL


def _ui_labels() -> dict[str, str]:
    path = repo_root() / "assets/configs/buildings/grammars/grammar_labels_v1.json"
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    ui = data.get("ui") if isinstance(data.get("ui"), dict) else {}
    modes = data.get("iteration_modes") if isinstance(data.get("iteration_modes"), dict) else {}
    return {**{str(k): str(v) for k, v in ui.items()}, **{f"mode.{k}": str(v) for k, v in modes.items()}}


class GrammarIteratePanel(ttk.LabelFrame):
    def __init__(
        self,
        master: tk.Misc,
        *,
        on_applied: Callable[[dict[str, Any], dict[str, Any], dict[str, Any]], None] | None = None,
        on_log: Callable[[str], None] | None = None,
    ) -> None:
        ui = _ui_labels()
        super().__init__(master, text=ui.get("panel_title", "Iterate grammar"), padding=6)
        self._on_applied = on_applied
        self._on_log = on_log or (lambda _m: None)
        self._before_snapshot: dict[str, Any] | None = None

        top = ttk.Frame(self)
        top.pack(fill=tk.X, pady=2)
        ttk.Label(top, text="Mode").pack(side=tk.LEFT)
        self.mode_var = tk.StringVar(value="massing")
        mode_values = ["massing", "roof", "facade", "material_strategy", "placement", "full"]
        self.mode_combo = ttk.Combobox(
            top, textvariable=self.mode_var, width=18, values=mode_values, state="readonly"
        )
        self.mode_combo.pack(side=tk.LEFT, padx=4)
        self.mode_combo.bind("<<ComboboxSelected>>", self._on_mode_change)
        ttk.Label(top, text="Seed").pack(side=tk.LEFT, padx=(8, 0))
        self.seed_var = tk.IntVar(value=43)
        ttk.Spinbox(top, from_=0, to=999999, textvariable=self.seed_var, width=8).pack(side=tk.LEFT, padx=4)
        apply_btn = ttk.Button(top, text=ui.get("apply_iteration", "Apply iteration"), command=self._on_apply)
        apply_btn.pack(side=tk.LEFT, padx=8)
        from .aps_tooltips import bind_aps_tooltip

        bind_aps_tooltip(apply_btn, "asm_iterate")
        bind_aps_tooltip(self.mode_combo, "asm_iterate")

        self.massing_frame = ttk.Frame(self)
        self.massing_frame.pack(fill=tk.X, pady=4)
        ttk.Label(self.massing_frame, text="Massing strategy").grid(row=0, column=0, sticky=tk.W)
        self.strategy_var = tk.StringVar()
        self.strategy_box = ttk.Combobox(
            self.massing_frame, textvariable=self.strategy_var, state="readonly", width=24
        )
        self.strategy_box.grid(row=0, column=1, sticky=tk.W, padx=4)
        fp = ttk.Frame(self.massing_frame)
        fp.grid(row=3, column=0, columnspan=2, sticky=tk.W, pady=4)
        ttk.Label(fp, text="Footprint W×D").pack(side=tk.LEFT)
        self.width_var = tk.IntVar(value=10)
        self.depth_var = tk.IntVar(value=6)
        self.iter_floors_var = tk.IntVar(value=2)
        ttk.Spinbox(fp, from_=2, to=32, textvariable=self.width_var, width=4).pack(side=tk.LEFT, padx=2)
        ttk.Label(fp, text="×").pack(side=tk.LEFT)
        ttk.Spinbox(fp, from_=2, to=32, textvariable=self.depth_var, width=4).pack(side=tk.LEFT, padx=2)
        ttk.Label(fp, text="Floors").pack(side=tk.LEFT, padx=(8, 0))
        ttk.Spinbox(fp, from_=1, to=8, textvariable=self.iter_floors_var, width=4).pack(side=tk.LEFT, padx=2)

        self.options = ttk.Frame(self)
        self.options.pack(fill=tk.X)
        pin_row = ttk.Frame(self)
        pin_row.pack(fill=tk.X, pady=2)
        self.pin_district_var = tk.BooleanVar(value=True)
        self.pin_age_var = tk.BooleanVar(value=False)
        ttk.Checkbutton(
            pin_row, text=ui.get("pin_district_style", "Pin district style"), variable=self.pin_district_var
        ).pack(side=tk.LEFT, padx=4)
        ttk.Checkbutton(
            pin_row, text=ui.get("pin_age_band", "Pin age band"), variable=self.pin_age_var
        ).pack(side=tk.LEFT, padx=4)

        self.diff_var = tk.StringVar(value="")
        self._diff_lbl = ttk.Label(self, textvariable=self.diff_var, foreground=COLOR_TEXT_SUBTLE, wraplength=520)
        self._diff_lbl.pack(anchor=tk.W, pady=4)
        ttk.Label(
            self,
            text=ui.get("generate_vs_iterate_hint", ""),
            foreground=COLOR_TEXT_HINT,
            font=FONT_SMALL,
            wraplength=520,
        ).pack(anchor=tk.W)

        self.fields = {}
        self._on_mode_change()

    def set_base_snapshot(self, snapshot: dict[str, Any] | None) -> None:
        self._before_snapshot = dict(snapshot) if snapshot else None
        if snapshot and snapshot.get("seed") is not None:
            self.seed_var.set(int(snapshot["seed"]))
        fp = (snapshot or {}).get("footprint") or {}
        if fp.get("width"):
            self.width_var.set(int(fp["width"]))
        if fp.get("depth"):
            self.depth_var.set(int(fp["depth"]))
        if fp.get("floors"):
            self.iter_floors_var.set(int(fp["floors"]))
        chain = (snapshot or {}).get("grammar_rule_chain") or {}
        arch = (snapshot or {}).get("archetype_id")
        strategies = self.massing_strategies_for_archetype(arch) if arch else []
        self.strategies = {human_label(s): s for s in strategies}
        self.strategy_box.configure(values=list(self.strategies))
        current = chain.get("massing")
        self.strategy_var.set(human_label(current) if current in strategies else next(iter(self.strategies), ""))
        self._on_mode_change()

    def _choice(self, name, title, choices, current=None):
        row = ttk.Frame(self.options)
        row.pack(fill=tk.X, pady=2)
        ttk.Label(row, text=title, width=14).pack(side=tk.LEFT)
        box = ttk.Combobox(row, state="readonly", values=choices, width=36)
        box.pack(side=tk.LEFT, fill=tk.X, expand=True)
        if choices:
            box.set(current if current in choices else choices[0])
        self.fields[name] = box

    def _on_mode_change(self, _event=None) -> None:
        mode = self.mode_var.get()
        self.fields.clear()
        for widget in self.options.winfo_children():
            widget.destroy()
        if mode in ("massing", "full"):
            self.massing_frame.pack(before=self.options, fill=tk.X, pady=4)
            return
        self.massing_frame.pack_forget()
        snap = self._before_snapshot
        if not snap:
            return
        rows = snap.get("module_placements") or []
        if mode in ("roof", "facade"):
            try:
                slots = assembly.load_style_pack(snap["style_pack_id"])["slots"]
            except (KeyError, OSError, ValueError) as exc:
                self._set_status(f"Cannot load style pack · {exc}", ok=False)
                return
            parts = {"roof": "R"} if mode == "roof" else {"wall": "W", "door": "D", "window": "O"}
            for part, token in parts.items():
                current = next((r.get("slot_key") for r in rows if r.get("token") == token), None)
                choices = [k for k in slots if k.startswith(part + "_")]
                self._choice(part + "_slot", part.title(), choices, current)
        else:
            from rust_engine_mcp.material_profiles import load_material_profile_catalog

            if mode == "placement":
                self._choice("node_id", "Placement", [assembly.placement_node_id(r) for r in rows])
            else:
                self._choice("slot", "All in slot", sorted({r["slot_key"] for r in rows if r.get("slot_key")}))
            self._choice("material_profile", "Material", [p.profile_id for p in load_material_profile_catalog()])

    def _build_request(self, base: dict[str, Any]) -> dict[str, Any]:
        mode = self.mode_var.get()
        if not base.get("archetype_id") or not base.get("district_style"):
            raise ValueError("Load a grammar assembly with a district first.")
        preserve: list[str] = []
        if self.pin_district_var.get():
            preserve.append("district_style")
        if self.pin_age_var.get():
            preserve.append("age")
        req: dict[str, Any] = {
            "schema": "grammar_iterate_request_v1",
            "mode": mode,
            "seed": int(self.seed_var.get()),
            "archetype_id": base["archetype_id"],
            "district_style": base["district_style"],
            "base_snapshot": base,
            "preserve_layers": preserve,
            "parent_lineage_id": str(base.get("assembly_id") or ""),
        }
        if mode in ("massing", "full"):
            if self.strategy_var.get() not in self.strategies:
                raise ValueError("Choose a strategy from this archetype.")
            if not (2 <= self.width_var.get() <= 32 and 2 <= self.depth_var.get() <= 32
                    and 1 <= self.iter_floors_var.get() <= 8):
                raise ValueError("Use 2–32 bays and 1–8 floors.")
            req["overrides"] = {
                "massing_strategy": self.strategies[self.strategy_var.get()],
                "footprint": {
                    "width": int(self.width_var.get()),
                    "depth": int(self.depth_var.get()),
                    "floors": int(self.iter_floors_var.get()),
                },
            }
        else:
            values = {name: box.get() for name, box in self.fields.items()}
            if not values or not all(values.values()):
                raise ValueError("No compatible selection for this assembly.")
            if mode == "material_strategy":
                values = {"slot_material_overrides": {values["slot"]: values["material_profile"]}}
            req["overrides"] = values
        return req

    def _set_status(self, text: str, *, ok: bool | None = None) -> None:
        set_inline_status(self._diff_lbl, self.diff_var, text, ok=ok)

    def _on_apply(self) -> None:
        if not self._before_snapshot:
            self._set_status("Load or generate a snapshot first.", ok=False)
            return
        try:
            req = self._build_request(self._before_snapshot)
            self._on_log(f"grammar-iterate mode={req['mode']} seed={req['seed']}")
            result = iterate_grammar(req)
        except (ValueError, KeyError, OSError, tk.TclError) as exc:
            self._set_status(f"Cannot apply · {exc}", ok=False)
            return
        if not result.get("ok"):
            err = result.get("errors") or [{}]
            msg = str(err[0].get("message") if err else result)
            self._set_status(f"Iterate failed: {msg}", ok=False)
            self._on_log(f"grammar-iterate error: {msg}")
            return
        after = result["snapshot"]
        diff = result.get("diff") or {}
        ui = _ui_labels()
        tpl = ui.get("last_change_template", "+{added} −{removed} ~{changed}")
        self._set_status(
            f"Last diff: {tpl.format(added=diff.get('cells_added', 0), removed=diff.get('cells_removed', 0), changed=diff.get('cells_changed', 0))} · "
            f"{ui.get('layers_prefix', 'layers')}: {', '.join(diff.get('layers_touched') or [])}",
            ok=True,
        )
        if self._on_applied:
            self._on_applied(self._before_snapshot, after, result)
        self._before_snapshot = after

    def massing_strategies_for_archetype(self, archetype_id: str) -> list[str]:
        try:
            grammar = building_grammar.load_building_grammar_by_archetype(archetype_id)
            return [str(s["id"]) for s in grammar.get("massing", {}).get("strategies") or []]
        except (KeyError, FileNotFoundError, NotImplementedError):
            return []
