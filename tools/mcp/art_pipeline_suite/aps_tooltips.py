"""Designer-reviewed tooltip dictionary for Art Pipeline Suite."""

from __future__ import annotations

import tkinter as tk
from tkinter import ttk
from typing import Any

TOOLTIPS: dict[str, str] = {
    # Flow bar
    "flow_send_assembly": "Send catalog style selection to the Assembly step for generation.",
    "flow_bake_variants": (
        "Turn your variant set into a tile job and open the Atlas step (needs an Assembly + a variant set)."
    ),
    "flow_pack_atlas": "Pack PNG folder into the ship atlas (set folder on Atlas step first).",
    # Tabs
    "tab_catalog": "Browse building parts, their details and checks.",
    "tab_assembly": "Generate or load the Assembly — ship authority for materials and tags.",
    "tab_materials": "Browse materials and preview textures — assign on Assembly only.",
    "tab_effects": "Browse effects, check previews, assign to scenario markers.",
    "tab_variants": "Variant layers and tags — declarative tile-state expansion.",
    "tab_atlas": "Run tile jobs, pack picture folders and check the sheet.",
    "eff_honesty_pending": "No preview frames yet — assign stays blocked.",
    "eff_honesty_honest": "Preview capture passed — safe to assign.",
    "eff_honesty_dishonest": "The preview failed its check — do not assign or publish.",
    "eff_assign_marker": "Write a scenario trigger RON bound to this effect_id.",
    "eff_preview_ladder": "Preview steps open as checks pass — not a live game view.",
    "pipeline_effects": "Effects — browse, then assign checked effects to scenario markers.",
    "tab_presets": "Browse landscape presets — layout and disturbance authority.",
    "tab_grammar": "Edit the landscape layout graph (roads, rings, patches). Not the building footprint grid.",
    "tab_states": "Vegetation states over time — growth stages, fire, and regrowth.",
    # Landscape States
    "state_succession_axis": "Growth stages in the catalog — long-term cover ladder (Grass to Old Growth).",
    "state_regrowth_axis": "Regrowth phases — transient post-disturbance window (Scar to Mature).",
    "state_burn_frames": "Burn frame loop — matches engine burn frame count (default 8).",
    "veg_extract_authority": (
        "Read-only: engine maps vegetation variant keys to landscape atlas tiles. APS does not write extract."
    ),
    "state_bake": "Expand catalog entries to tile variants — the preset file stays in charge.",
    "state_catalog_validate": "Validate against the vegetation catalog before bake.",
    # Pipeline pills
    "pipeline_catalog": "Catalog — module selected and model validate pass.",
    "pipeline_assembly": "Assembly — valid only after ship check; saved (not checked) = file on disk only.",
    "pipeline_materials": "Materials — every piece has a material assigned.",
    "pipeline_variants": "Variants — variant set valid and ready for tile batch.",
    "pipeline_atlas": "Tiles — pictures packed; valid means the check passed.",
    "pipeline_presets": "Presets — a landscape preset is selected and its file passed the check.",
    "pipeline_grammar": "Rules — the layout is saved in the preset file.",
    "pipeline_states": "States — growth and disturbance variant rows ready.",
    "pipeline_stamp": "Stamp — atlas registered for map stamp; engine resolves UV lookup.",
    "pipeline_step": "Valid = check passed. Saved (not checked) = data on disk only. Pending = not started.",
    # Catalog
    "cat_batch_filter": "Filter module list by production batch id.",
    "cat_category_filter": "Filter modules by kit category.",
    "cat_refresh": "Reload module index from disk.",
    "cat_sidecar_truth": "These tags are hints only — assembly tags and materials win at ship.",
    "cat_validate": "Check the selected part's model and details.",
    "cat_metadata": "Editable part details — hints, not what ships.",
    "cat_save_metadata": "Save the details next to the part's model.",
    "cat_reindex": "Rebuild module index after batch changes.",
    "cat_browser_preview": "Open isolated model in system browser / preview worker.",
    "cat_trimesh": "Quick ortho thumb (optional 3D preview dependency).",
    "cat_list_thumb": "Select module — thumb shows isolated model when indexed.",
    # Assembly
    "asm_engine_path": "Engine reads the Assembly you save here at runtime.",
    "asm_grammar": "Building style preset drives procedural module placement.",
    "asm_archetype": "Archetype id (warehouse, rowhouse, …) for grammar rules.",
    "asm_district": "District style influences facade and massing tags.",
    "asm_style_pack": "Style pack links catalog modules to grammar.",
    "asm_tier": "Detail / production tier for module kit selection.",
    "asm_footprint_dims": "Footprint width × depth and floor count for placement grid.",
    "asm_generate": "Build from the style rules and save the assembly.",
    "asm_material_lib": "Assign material per piece — Assembly is ship authority.",
    "asm_load": "Load a saved assembly.",
    "asm_save": "Save current Assembly — run ship check before bake.",
    "asm_validate": "Check the file for missing models, materials and fields.",
    "asm_p0": "Plain-language ship issues for artists (read-only).",
    "asm_preview": "Spawn assembly preview (worker or browser fallback).",
    "asm_footprint": "Footprint grid — click cell to inspect piece.",
    "asm_footprint_heatmap": "Colors show role density on grid — not ship status.",
    "asm_slot_preview": "Module + material + combined thumbs for selected cell.",
    "asm_save_reminder": "Save Assembly after material edits so runtime picks up authority.",
    "asm_iterate": "Change one grammar layer without a full seed reroll. Re-rolls only that layer.",
    "asm_preview_thumb": "Assembly PNG preview. Blank? Wait for spinner, then Retry.",
    "asm_grammar_dna": "Advanced building shape bias (yard / module density). Leave default unless tuning style.",
    "asm_grammar_dna_enable": "Turn on advanced shape controls when generating. Off by default.",
    "asm_grammar_dna_preset": "Pick a shape-bias preset (how dense / spread out the building is).",
    # Atlas
    "atl_batch_json": "Tile job file path for ortho/keyframe bake.",
    "atl_batch_run": "Run tile batch job (Blender/keyframe pipeline).",
    "atl_folder": "Folder of PNG tiles to pack into atlas meta.",
    "atl_keyframe_rename": "Rename keyframe PNGs to pack-friendly names before packing.",
    "atl_pack": "Pack folder → staging atlas meta + cells.",
    "atl_preview": "Refresh atlas UV grid and cell strip preview.",
    "atl_validate": "Check the tile sheet's details before shipping.",
    "atl_open_folder": "Open atlas output folder in file explorer.",
    "atl_uv_grid": "UV layout preview — check seam and cell bounds.",
    "atl_cell_strip": "Per-cell thumb strip from packed atlas.",
    "atl_batch": "Select tile job manifest for smoke-test runs.",
    # Materials
    "mat_preview_modes": "Sphere, wall strip, and building-section material previews.",
    "mat_status": "Texture readiness for selected material.",
    "mat_add_profile": "Register a new material in the catalog.",
    "mat_generate": "Generate PBR textures for selected material.",
    "mat_generate_all": "Generate all materials missing textures (background job).",
    "mat_open_folder": "Open material texture folder on disk.",
    "mat_open_registry": "Open the material list file in an editor.",
    "mat_use_in_assembly": "Jump to Assembly and highlight this material for assign.",
    "mat_search": "Filter materials by id substring.",
    "mat_category": "Filter materials by category.",
    "mat_category_tree": "Nested category tree — industrial, residential, roof, …",
    "mat_apply": "Apply selected material to Assembly piece (via callback).",
    "mat_reload_preview": "Refresh preview thumbs after texture generate.",
    # Variants — DES-APS-VARIANTS-LIVE-PREVIEW-001
    "var_apply_layers": (
        "Save layer dropdowns onto the selected variant row. Preview updates live while you "
        "edit; Apply commits the row before Save / tile batch."
    ),
    "var_lighting": "Day · night_off · night_on — drives tile lighting layer and Night preview chip.",
    "var_power": "Grid story for reaction sessions — off · partial · on.",
    "var_damage": "clean · dirty · damaged · ruined — wear read for tile stills.",
    "var_fill": "Occupancy overlay for sim tiles — not a geometry swap.",
    "var_draft_preview": "Preview shows your current controls. Apply layers commits them to the variant row.",
    "var_layers": "Lighting, damage, fill, and tags become variant_key data. Apply, then Save.",
    "var_reaction_filter": "Filter sessions by reaction event — shows suggested tag anchors when selected.",
    "gen_trace_approve": (
        "Artist sign-off that this assembly snapshot is the parent for variant rows and tile bake."
    ),
    "gen_trace_edit_assembly": "Switch to Assembly tab to change archetype, district, seed, or regenerate.",
    # Metadata / misc
    "meta_flow": "Show how metadata flows Catalog → Assembly → Variants → Atlas.",
    "onboard_dismiss": "Hide the welcome card — reopen from Help → getting started.",
    "onboard_steps": "Show the six-step guide.",
    "job_cancel": "Cancel the running background job.",
    "grammar_set_refresh": "Reload building style set brief from disk.",
    "grammar_eval_sweep": "Run grammar evaluation sweep across seeds.",
    "landscape_validate_schema": "Check the landscape rules of the selected preset.",
    "landscape_preset_refresh": "Reload landscape preset list.",
    "landscape_preset_validate": "Check the selected landscape preset file.",
    "landscape_preset_pick": "Select this landscape preset for Grammar and States tabs.",
    "preview_open_url": "Open assembly preview URL in the system browser.",
    "preview_copy_url": "Copy assembly preview URL to clipboard.",
    # Artist Studio · Create (design_lab.py)
    "studio_game_building": (
        "The game building this design stands for: a file in assets/configs/buildings. Linking it lets "
        "the Studio show that building's numbers from the game, such as the power it draws. "
        "It never changes the game, and the game does not load this design."
    ),
    "studio_game_power": (
        "Power the game's grid supplies to the linked building, from its catalog power_consumption. "
        "Painted transformers, utility rooms and other tags do not change it."
    ),
    "studio_game_import": (
        "Copies a game building's footprint (each 16 m tile becomes 4 × 4 bays) and storeys into a new "
        "design linked to that building, then opens it on the Plan page. Nothing in the game changes."
    ),
    "studio_damage_preview": (
        "Preview only, never saved. Strikes: click the plan where a missile lands; columns near it break, "
        "as the game's blast carve does. The four stages are the game's fallback pattern when fire or "
        "flood damages a building without a strike. A broken 16 m column turns to rubble, the inner walls "
        "it exposes are scorched, and equipment and lights on it are lost."
    ),
    "studio_game_test": (
        "Run the current design on the Studio plot. Check its texture, doors and lights against "
        "the actual grid supply. End cycles day, dusk and night in the game window. Page Up and "
        "Page Down adjust sun and ambient light. The comparison runs one scene at a time. "
        "Images and reports stay in debug_runs/studio_game_test."
    ),
    "studio_game_strike": (
        "Optional. Drops one warhead from the game's warhead table (warheads_v1.ron) on the last built "
        "copy on the Studio plot, so you can see how the design breaks in the real game. No strike is "
        "the default. The design itself is not changed."
    ),
    "studio_blender_mode": (
        "Still renders one frame. Animated renders a short loop in Blender: lights blink and pulse, "
        "beams sweep and turn, the warning lamp flashes, smoke and steam rise and fans spin. Both "
        "follow the Operating state under the Studio preview; nothing is saved to the design."
    ),
    "studio_gb_new": (
        "Adds a row to the game's building catalog (assets/configs/buildings). New starts from a blank "
        "template; Duplicate copies the selected row. Nothing is written until Save to game."
    ),
    "studio_gb_search": "Filter the catalog by name or id.",
    "studio_gb_save": (
        "Writes this row's file. Asks first and names the changed fields. Fields the building "
        "loader does not read are kept as they are. The game reads the catalog at start-up."
    ),
    "studio_gb_asset_name": "Name players see in the build menu. Contains 'dam', 'weir' or 'embankment'? The game treats it as a dam.",
    "studio_gb_description": "Shown when the name is empty, and in tooltips.",
    "studio_gb_segment": "Economic segment. 'Civilian' with no products makes a Retail building. Menu placement is set separately.",
    "studio_gb_library_subcategory": "Where the building appears in the game build menu (category.subcategory from library_taxonomy.ron).",
    "studio_gb_library_visibility": "player: in build menus. dev: editor and test tools only. hidden: never listed. New roles start as dev.",
    "studio_gb_construction_cost_per_tile_floor": (
        "Build cost rate for published designs. One tile-floor contains 16 bay floors."
    ),
    "studio_gb_power_consumption": (
        "Power drawn, in catalog units. The game divides by consumption_units_per_mw "
        "(power_ratings.ron) to get grid load in MW."
    ),
    "studio_gb_power_generation": "Power generated in MW. Above zero makes it a power plant.",
    "studio_gb_is_power": "Marks a power building (power plant kind) even without generation.",
    "studio_gb_utility_role": "Grid role: power plant kinds, transformer, substation or dam. Grid equipment draws no load.",
    "studio_gb_is_productive": "Productive buildings need 4 workers and, as industry, a supply-chain or utility role.",
    "studio_gb_supply_chain_role": "Which production chain step this plant fills. Values the game does not know are ignored.",
    "studio_gb_produces_resources": "Resources this building makes, comma-separated.",
    "studio_gb_consumes_resources": "Resources this building uses, comma-separated.",
    "studio_gb_concrete_type": "For concrete plants: the mix it makes.",
    "studio_light_size": (
        "How big the light is. Marker only glows and lights nothing around it. Use Marker for many small "
        "lights: the game shows at most 24 real lights at once near the camera. Flood suits a big yard mast."
    ),
    "studio_light_glow": "Size and strength of the glow around the lamp. 100% is normal, 0% removes it (0–300).",
    "studio_light_brightness": (
        "How strongly the light shines on what is around it. 100% is normal (0–300). A Marker throws no light."
    ),
    "studio_light_reach": (
        "How far the light carries. 100% is normal (25–300). The preview shows it on beams only. "
        "A Marker throws no light."
    ),
    "studio_light_swivel": (
        "Fixed points the beam at the aim. Sweep swings it across the arc, centred on the aim, and back. "
        "Rotate turns it a full circle, like a lighthouse."
    ),
    "studio_light_aim": (
        "Beam direction in degrees, measured clockwise seen from above. 0° faces the street (bottom of "
        "the plan), 90° the left side, 180° the rear, 270° the right side. Click the compass to aim."
    ),
    "studio_light_arc": "Total swing of a sweeping beam in degrees, centred on the aim (10–360).",
    "studio_light_rpm": "How fast the beam sweeps back and forth or turns, in turns per minute (1–60).",
    "studio_strike_warhead": (
        "Warhead for the next impact, from the game's warhead table: blast radius, peak damage and "
        "penetration. Each 16 m column loses integrity by its distance from the impact."
    ),
    "studio_damage_placement": (
        "The game chooses which tiles break from the building's position in the world. Try another "
        "placement to see a different pattern, or to see any hit at all on a small building."
    ),
    "studio_operating_preview": (
        "Preview only, never saved. These are the simulation's own states: power (connected, overloaded, "
        "disconnected) and work (running, idle, paused because output is full). Each state sets window "
        "light, lamps, the red warning lamp, smoke, steam and fans."
    ),
    "studio_preview_motion": (
        "Play or freeze pulsing lights, smoke, steam and fans. Smoke and steam follow the chosen "
        "operating load and the painted stack, vent, tank, transformer or AC."
    ),
    "studio_light_list": "Every light in this design. Select one to change it, or pick it on the plan with Select.",
    "studio_light_colour": "Light colour. Click to pick any colour, or use a swatch.",
    "studio_light_behaviour": "Steady stays on. Pulse fades up and down. Blink switches on and off like the game's warning lamp.",
    "studio_light_pulse": "Pulses or blinks per second. The game's warning lamp blinks at 0.83 Hz (every 1.2 s).",
    "studio_light_irregular": (
        "0% keeps an exact rhythm. Higher values shift each pulse, vary its strength and make a "
        "steady light flicker."
    ),
    "studio_light_when": (
        "Powered: on whenever power arrives. Running: only while the building works. Warning: on "
        "when power is cut or short, like the game's red warning lamp."
    ),
    "studio_use_tags": (
        "Marks what a bay is for. The export records floor area per tag. The game does not read tags yet "
        "(board card APS-TAG-SIM), so they create no demand, jobs or storage."
    ),
    "studio_courtyard": (
        "What fills the open bays inside the grid, such as the yard of an Open U. Ground shows the terrain; "
        "Grass, Paved, Trees and Pool are drawn in the game as a look only. A pool holds no water you can use "
        "and does not affect fire or floods."
    ),
    "studio_courtyard_brush": (
        "Paint this fill on one open bay. Right click returns the bay to the Courtyard setting. "
        "Built bays keep their floors; remove them with the Height brush first."
    ),
}


def _tooltip_text(key: str) -> str:
    if key in TOOLTIPS:
        return TOOLTIPS[key]
    if key.startswith("var_mandate_tag:"):
        tag_id = key.split(":", 1)[1]
        try:
            from rust_engine_mcp.aps_tag_vocabulary import mandate_tag_hint

            return mandate_tag_hint(tag_id)
        except ImportError:
            return tag_id
    if key.startswith("asm_semantic_tag:"):
        tag_id = key.split(":", 1)[1]
        try:
            from rust_engine_mcp.aps_tag_vocabulary import semantic_tag_hint

            return semantic_tag_hint(tag_id)
        except ImportError:
            return tag_id
    if key.startswith("asm_variant_tag:"):
        tag_id = key.split(":", 1)[1]
        try:
            from rust_engine_mcp.aps_tag_vocabulary import assembly_variant_tag_hint

            return assembly_variant_tag_hint(tag_id)
        except ImportError:
            return tag_id
    if key.startswith("asm_grammar_dna_"):
        return "Shape control — affects how dense / spread out the building is."
    if key.startswith("asm_grammar_beta_"):
        return "Fine shape adjustment — advanced grammar tuning."
    return f"({key})"


def _wrap_tooltip_text(text: str, width: int = 72) -> str:
    """Soft-wrap a tooltip string to a readable width (no external deps)."""
    import textwrap

    return "\n".join(
        "\n".join(textwrap.wrap(line, width=width)) if line.strip() else line
        for line in text.splitlines()
    ) or text


_HOVER_DELAY_MS = 450


def bind_aps_tooltip(widget: tk.Misc, key: str) -> None:
    text = _wrap_tooltip_text(_tooltip_text(key))
    state: dict[str, Any] = {"after_id": None}

    def _cancel_pending() -> None:
        after_id = state.get("after_id")
        if after_id is not None:
            try:
                widget.after_cancel(after_id)
            except (tk.TclError, ValueError):
                pass
            state["after_id"] = None

    def _show() -> None:
        state["after_id"] = None
        try:
            under = widget.winfo_containing(
                widget.winfo_pointerx(), widget.winfo_pointery()
            )
        except tk.TclError:
            return
        if under is not widget and not _is_descendant(widget, under):
            return
        _Tooltip.show_for(widget, text)

    def _enter(_event: tk.Event) -> None:
        _cancel_pending()
        try:
            state["after_id"] = widget.after(_HOVER_DELAY_MS, _show)
        except tk.TclError:
            state["after_id"] = None

    def _hide(_event: tk.Event | None = None) -> None:
        _cancel_pending()
        _Tooltip.hide()

    widget.bind("<Enter>", _enter, add="+")
    widget.bind("<Leave>", _hide, add="+")
    widget.bind("<ButtonPress>", _hide, add="+")
    widget.bind("<MouseWheel>", _hide, add="+")
    widget.bind("<Unmap>", _hide, add="+")
    widget.bind("<Destroy>", _hide, add="+")


def _is_descendant(ancestor: tk.Misc, widget: tk.Misc | None) -> bool:
    node = widget
    while node is not None:
        if node is ancestor:
            return True
        node = getattr(node, "master", None)
    return False


def bind_many(pairs: list[tuple[Any, str]]) -> None:
    for widget, key in pairs:
        if widget is not None:
            bind_aps_tooltip(widget, key)


def hide_all_tooltips(_event: tk.Event | None = None) -> None:
    """Public hook — call on tab change / focus loss to drop any floating tip."""
    _Tooltip.hide()


class _Tooltip:
    """Single shared tooltip window — at most one is visible at any time."""

    _current: _Tooltip | None = None

    def __init__(self, widget: tk.Misc, text: str) -> None:
        self._top = tk.Toplevel(widget)
        self._top.wm_overrideredirect(True)
        try:
            self._top.wm_attributes("-topmost", True)
        except tk.TclError:
            pass
        lbl = ttk.Label(self._top, text=text, relief=tk.SOLID, padding=4, font=("Segoe UI", 9))
        lbl.pack()
        self._top.update_idletasks()
        try:
            x = widget.winfo_rootx() + 8
            y = widget.winfo_rooty() + widget.winfo_height() + 4
        except tk.TclError:
            x, y = 0, 0
        self._top.wm_geometry(f"+{x}+{y}")

    @classmethod
    def show_for(cls, widget: tk.Misc, text: str) -> None:
        cls.hide()
        try:
            cls._current = cls(widget, text)
        except tk.TclError:
            cls._current = None

    @classmethod
    def hide(cls) -> None:
        tip = cls._current
        cls._current = None
        if tip is not None:
            tip.destroy()

    def destroy(self) -> None:
        try:
            self._top.destroy()
        except tk.TclError:
            pass
