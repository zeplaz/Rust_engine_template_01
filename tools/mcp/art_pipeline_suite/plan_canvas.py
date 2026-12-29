"""Responsive bay editor. The plan stays interactive while the shaded view renders."""
from dataclasses import asdict
import tkinter as tk
from tkinter import font as tkfont

from rust_engine_mcp.study_geometry import (
    resolved_features, entrance_sides, connector_kind, connector_refusal, connector_row,
    CONNECTOR_PORT, assign_tiers, pinned_connector_problem, snap_endpoint,
)
from rust_engine_mcp.design_study import YARD_PLAN, yard_contours, yard_fills
from rust_engine_mcp import study_equipment
from rust_engine_mcp.study_plan import connector_truck_lanes, paint_bay
from rust_engine_mcp.study_instances import instances

from .aps_theme import COLOR_ACCENT
from .plan_layers import ACCESS_BRUSHES, PlanLayers, layer_of
from .study_damage import damaged_heights

SYMBOL = {"Vent":"V","AC":"AC","Tank":"T","Lamp":"L","Transformer":"TR","Smokestack":"S","Door":"D"}
ZONE = {"Utility room":"#bf9bf6","Storage":"#e0ac73","Workshop":"#99c3ff","Reinforced":"#f19bb1"}
ICON = "#ffe390"
DOOR = "#ffbd50"
LIGHT_RIM = "#0b1119"
LIGHT_PICKED = "#edf3fc"
LIGHT_KEY = "#ffdb38"
STRIKE = "#ff5a48"
EQUIP = "#9fd3ff"
EQUIP_BAD = "#ff7a6b"
CLEAR_MARK = "#8ea3ba"
HELD = "#e8b04a"
LOCK = "#f2f5f8"
# Connector runs (PK-3): amber polylines between equipment ports. The brush name is
# "Connect:<kind>" so the palette (design_lab.py) can add one brush per run kind.
CONNECT = "Connect:"
CONNECTOR_COLOUR = "#f0b429"
# Prospective edit target (pointer position) is bright cyan, kept distinct from the
# committed-selection white LIGHT_PICKED so hover and selected never read as the same state.
HOVER = "#6ee7ff"
# Restrained per-fill pattern over the region tint (Tk stipple), instead of dots.
YARD_PATTERN = {"Trees": ("#1d4a25", "gray25"), "Pool": ("#2c6f96", "gray50"), "Paved": ("#d6d2c4", "gray12")}


def mix(a, b, t):
    """Blend two #rrggbb colours; t is the share of b."""
    ca = [int(a[i:i+2], 16) for i in (1, 3, 5)]
    cb = [int(b[i:i+2], 16) for i in (1, 3, 5)]
    return "#" + "".join(f"{round(x+(y-x)*t):02x}" for x, y in zip(ca, cb))


def draw_icon(canvas, kind, cx, cy, r, tags=()):
    """Plan glyph for one piece of equipment, sized to the cell (r = half width)."""
    w = max(1, r // 6)
    if kind == "Tank":
        canvas.create_oval(cx-r, cy-r, cx+r, cy+r, outline=ICON, width=w+1, tags=tags)
        canvas.create_line(cx-r*.7, cy, cx+r*.7, cy, fill=ICON, width=w, tags=tags)
    elif kind == "Smokestack":
        canvas.create_oval(cx-r, cy-r, cx+r, cy+r, fill=ICON, outline="", tags=tags)
        canvas.create_oval(cx-r*.5, cy-r*.5, cx+r*.5, cy+r*.5, fill="#2a2f38", outline="", tags=tags)
    elif kind == "Vent":
        canvas.create_rectangle(cx-r, cy-r*.8, cx+r, cy+r*.8, outline=ICON, width=w, tags=tags)
        for k in (-0.4, 0.0, 0.4):
            canvas.create_line(cx-r*.7, cy+r*k, cx+r*.7, cy+r*k, fill=ICON, width=w, tags=tags)
    elif kind == "AC":
        canvas.create_rectangle(cx-r, cy-r, cx+r, cy+r, outline=ICON, width=w, tags=tags)
        canvas.create_line(cx-r*.7, cy-r*.7, cx+r*.7, cy+r*.7, fill=ICON, width=w, tags=tags)
        canvas.create_line(cx-r*.7, cy+r*.7, cx+r*.7, cy-r*.7, fill=ICON, width=w, tags=tags)
    elif kind == "Transformer":
        canvas.create_rectangle(cx-r, cy-r, cx+r, cy+r, outline=ICON, width=w, tags=tags)
        canvas.create_line(cx+r*.2, cy-r*.8, cx-r*.35, cy+r*.05, cx+r*.3, cy+r*.05, cx-r*.2, cy+r*.8,
                           fill=ICON, width=w+1, tags=tags)
    elif kind == "Lamp":
        canvas.create_oval(cx-r*.45, cy-r*.45, cx+r*.45, cy+r*.45, fill=ICON, outline="", tags=tags)
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            canvas.create_line(cx+dx*r*.65, cy+dy*r*.65, cx+dx*r, cy+dy*r, fill=ICON, width=w, tags=tags)
    elif kind == "Door":
        canvas.create_rectangle(cx-r*.55, cy-r, cx+r*.55, cy+r, fill=DOOR, outline="", tags=tags)
        canvas.create_oval(cx+r*.15, cy, cx+r*.35, cy+r*.2, fill="#2a2f38", outline="", tags=tags)
    else:
        canvas.create_text(cx, cy, text=SYMBOL.get(kind, "?"), fill=ICON, font=("Segoe UI", 9, "bold"), tags=tags)


def held_reasons(study, heights):
    """Open bays kept at Ground by a leftover item: {bay: reason}. Shared by plan and draft hover."""
    if study.courtyard == "Ground" and not study.yard:
        return {}
    override = {(x,y):k for x,y,k in study.yard}
    out = {}
    for row in (*study.features, *study.zones, *study.lights):
        p = (row[0], row[1])
        if (p not in heights and 0 <= p[0] < study.width and 0 <= p[1] < study.depth
                and override.get(p, study.courtyard) != "Ground"):
            out.setdefault(p, f"Held at Ground by leftover {row[2]}. Clear it to restore {override.get(p, study.courtyard)}.")
    return out


SHORT_CELL = 12  # Pixels of bay, at 100 percent text, under which the key is left out.


class PlanCanvas(tk.Canvas):
    def __init__(self, parent, paint):
        super().__init__(parent, bg="#111c29", highlightthickness=2, highlightbackground="#111c29",
                         highlightcolor=COLOR_ACCENT, width=160, height=160, cursor="crosshair")
        self._apply_paint = paint
        # The last layer refusal, shown first in the info line; the shell may also take it.
        self.blocked_note = ""
        self.on_blocked = None
        # The shell widens the plan while the layer list is open.
        self.on_layers_room = None
        # Strike mode: clicks place an impact point (metres) instead of painting.
        self.on_strike = None
        self.strike_mode = False
        self.strikes = ()
        self.study = None
        # Process equipment: quarter turns for the next placement; on_rotate is set by the Studio.
        self.turn = 0
        self.on_rotate = None
        self.on_finish = None
        self.lighting_mode = False
        # Operating load whose plume the Lighting step draws.
        self.plume_load = 0.0
        self.on_inspect = None
        self.equip_color = None
        self.picked = None
        self.layer = 0
        self.press = None
        self.on_drop_tool = None
        # Drag a placed piece: on_move(index, x, y) commits; drag holds (index, grab offset).
        self.on_move = None
        self.drag = None
        # Brush stroke: bays visited this stroke, whether it already holds an undo step, refusals.
        self.stroke = None
        self.stroke_open = False
        self.stroke_blocked = {}
        self.through = False
        self.on_lock = None
        # Connector runs (PK-3): drawn polylines between equipment ports. The palette and the
        # ``Study.connectors`` model field are wired by the Studio shell; the canvas renders and
        # previews whatever it is given and reports refusals through the pure rules above.
        self.connectors = ()
        self.ports = ()
        self.connector_draft = ()
        self.connector_start = None
        self.connector_pointer = None
        self.on_connector = None
        self.on_remove_connector = None
        # Shell hooks: status line on hover, Ctrl+click multi-select, brush letters, zoom/pan.
        self.on_hover = None
        self.on_select_toggle = None
        self.on_brush_key = None
        self.brush_keys = {}
        self.selection = set()
        self.highlighted_cells = set()
        self.on_wall_pick = None
        self.on_door_edit = None
        self.on_door_preview = None
        self.door_face = None
        self.door_press = None
        self.on_door_move = None
        self.on_access_click = None
        self.access_work = {}
        self.wall_face = None
        self._describe_key = None
        self.nav = None
        self.bind("<B1-Motion>", self.drag_motion)
        self.bind("<ButtonRelease-1>", self.drag_release)
        self.cursor = (0,0)
        self.bind("<Configure>", self.draw)
        self.bind("<Button-1>", self.click)
        self.bind("<Button-3>", self.click)
        self.bind("<Motion>", self.hover)
        self.bind("<Leave>",lambda _:self.delete("hover"))
        self.bind("<Key>", self.key)
        self.bind("<Tab>", self.cycle)
        self.configure(takefocus=True)
        from . import design_lab as ui
        self.layers = PlanLayers(self, ui, self.layers_changed)

    # ---- layers: hidden is view only, locked and hidden layers are skipped by the brushes ----

    def shows(self, key):
        return not self.layers.hidden(key)

    def say(self, text):
        """Put a refusal in the info line, where it stays until the pointer or cursor moves on."""
        self.blocked_note = text
        self.itemconfigure("info", text=text)
        if self.on_blocked:
            self.on_blocked(text)

    def blocked(self, reason):
        if reason:
            self.say(reason)
        return bool(reason)

    def layers_changed(self):
        """Drop whatever is held on a layer that can no longer be edited, then redraw."""
        self.stroke, self.stroke_open = None, False
        self.layer, self.blocked_note = 0, ""
        if not self.layers.usable("equipment"):
            self.picked = self.drag = self.press = None
            self.connector_draft, self.connector_start = (), None
        if not self.layers.usable("doors"):
            self.door_press = None
        self.draw()

    def paint(self, x, y, remove=False, target=None, stroke=False):
        """The Studio's paint, skipping what the layers protect. False when refused."""
        brush = target if remove and target else getattr(self, "brush", "")
        if not brush and not self.layers.usable("equipment") and study_equipment.piece_at(self.study, x, y):
            reason = self.layers.refusal("equipment")
        else:
            reason = self.layers.paint_refusal(self.study, x, y, brush, remove, self.turn)
        if self.blocked(reason):
            return False
        extra = {"target": target} if target is not None else {}
        if stroke:
            extra["stroke"] = stroke
        return self._apply_paint(x, y, remove, **extra)

    def update_plan(self, study, brush, damage="Intact", offset=(0, 0), selected=None, fracs=None, strikes=()):
        if self.study != study or getattr(self, "brush", None) != brush:
            self.connector_draft = ()
            self.connector_start = None
            self.connector_pointer = None
            self.drag = self.press = None
            self.layer = 0
        # A picked piece survives page/tool switches; only a removed piece or an explicit
        # strike preview drops it, so one selected object is preserved on return.
        if self.picked and (self.picked not in study.equipment or self.strike_mode):
            self.picked = None
        self.cursor = min(self.cursor[0], study.width-1), min(self.cursor[1], study.depth-1)
        self.study,self.brush,self.damage = study,brush,damage
        self.selected = selected
        self.strikes = strikes
        self.heights = study.heights()
        # Preview only: floors left after a strike carve or the engine's stage pattern.
        if fracs is not None:
            self.standing = {(x,y):int(h*fracs.get((x//4,y//4),1.0)) for (x,y),h in self.heights.items()}
        else:
            self.standing = damaged_heights(self.heights,damage,offset) if damage!="Intact" else self.heights
        self.cell_box = {}
        self.lights = {}
        for row in study.lights:
            self.lights.setdefault((row[0],row[1]),[]).append(row)
        rules = asdict(study)
        self.props = resolved_features(self.heights,rules)
        self.entries = entrance_sides(self.heights,rules)
        from rust_engine_mcp.study_plan import door_module_span, door_spans
        span = door_module_span(study.door)
        self.door_spans = door_spans(study, span)[0] if span and span > 0 else {}
        self.zones = {(x,y):z for x,y,z in study.zones}
        self.cleared = {(x,y) for x,y,k in study.features if k == "Clear"}
        self.yard = yard_fills(study, self.heights)
        self.yard_regions = yard_contours(self.yard)
        self.yard_region = {c: r for r in self.yard_regions for c in r["cells"]}
        self.yard_held = self.held_reasons(study)
        self.locks = set(study.locks)
        self.yard_marks = {(x,y):k for x,y,k in study.yard}
        self.features = {(x,y):k for x,y,k in study.features}
        try:
            self.kit = study_equipment.library()[1]
            self.bad_pieces = {(b["x"], b["y"], b["piece_id"]): b["reason"] for b in study_equipment.review(study)}
        except Exception:  # A broken kit file must not stop the plan.
            self.kit, self.bad_pieces = {}, {}
        self.connectors = tuple(getattr(study, "connectors", ()))
        self.ports = study_equipment.connector_endpoints(
            ((iid, *row) for iid, row in instances(study) if row[:3] not in self.bad_pieces), self.kit)
        self.draw()
        # Keep the hover target and its info line correct after undo, resize, brush or page
        # changes, where no fresh pointer event would otherwise refresh them.
        if self.winfo_ismapped():
            self.describe()

    def draw(self, event=None):
        if self.study is None:
            return
        self.delete("all")
        self._describe_key = None
        w,h = self.winfo_width(),self.winfo_height()
        if w - self.layers.width() >= 220:
            w -= self.layers.width()  # Keep the plan beside the open list, not under it.
        nx,ny = self.study.width,self.study.depth
        zoom, (panx, pany) = self.nav.state() if self.nav else (1.0, (0, 0))
        unit = max(1.0, self.winfo_fpixels("1i")/96)  # Text size; the key grows with it.
        short = h > 1 and (h-150*unit)/ny < SHORT_CELL*unit  # Tiny squares: the key gives its room to the grid.
        p = max(1,int(min((w-24)//nx,(h-(100 if short else round(150*unit)))//ny)*zoom))
        ox,oy = (w-p*nx)//2+panx, (h-p*ny)//2-(0 if short else 22)+pany
        self.grid_box = ox,oy,p
        self.create_text(12,16,text=f"PLAN    {nx} × {ny} bays    ·    {nx*4} × {ny*4} m",fill="#edf3fc",anchor="w",font=("Segoe UI",9,"bold"))
        self.create_text(w/2,oy-12,text=f"{nx*4} m",fill="#b6c6dc")
        used_features, used_zones, lost = set(), set(), False
        used_yard = set()
        show_height, show_rooms, show_doors, show_equipment, show_yard = (
            self.shows(k) for k in ("height", "rooms", "doors", "equipment", "yard"))
        for x in range(nx):
            for y in range(ny):
                i,j = ox+x*p,oy+y*p
                n = self.heights.get((x,y),0)
                feature = self.props.get((x,y))
                if feature and not (show_doors if feature == "Door" else show_equipment):
                    feature = None
                zone = self.zones.get((x,y)) if show_rooms else None
                fill = "#263449" if not n else f"#1b{66+n*7:02x}{89+n*7:02x}" if show_height else "#1b6f92"
                if n and zone:
                    fill = mix(fill, ZONE[zone], .45)
                ground = None if n or not show_yard else self.yard.get((x,y))
                if ground:
                    fill = mix("#263449", YARD_PLAN[ground], .6)
                    used_yard.add(ground)
                self.create_rectangle(i,j,i+p,j+p,fill=fill,outline="#101923")
                if not n:
                    if ground in YARD_PATTERN:
                        colour, stipple = YARD_PATTERN[ground]
                        self.create_rectangle(i+1,j+1,i+p-1,j+p-1,fill=colour,stipple=stipple,outline="")
                    elif show_yard and (x,y) in self.yard_held:
                        # Held apart: a leftover item keeps this open bay at Ground.
                        self.create_line(i+3,j+p-3,i+p-3,j+3,fill=HELD,width=2,tags="yard_held")
                        self.create_rectangle(i+2,j+2,i+p-2,j+p-2,outline=HELD,dash=(2,3),tags="yard_held")
                    continue
                if zone:
                    used_zones.add(zone)
                    self.create_rectangle(i+2,j+2,i+p-2,j+p-2,outline=ZONE[zone],width=2 if p>=20 else 1)
                if show_equipment and (x,y) in self.cleared and p>=10:
                    # Clear mark: generated roof equipment skips this bay.
                    k = p*.22
                    self.create_line(i+k,j+k,i+p-k,j+p-k,fill=CLEAR_MARK,width=2)
                    self.create_line(i+p-k,j+k,i+k,j+p-k,fill=CLEAR_MARK,width=2)
                    used_features.add("Clear")
                left = self.standing.get((x,y),n)
                if show_height and left<n:
                    lost = True
                    # Red band = share of floors lost at this damage stage.
                    self.create_rectangle(i+1,j+1,i+p-1,j+1+(p-2)*(n-left)/n,fill="#8f2d2d",outline="")
                # Small cells show storeys left only; the red band already shows the share lost.
                text = str(n) if left==n else f"{left}/{n}" if p>=34 else str(left)
                if not show_height:
                    text = ""
                if feature:
                    used_features.add(feature)
                    if p>=25:
                        # Equipment owns the cell centre; the floor count moves to the corner.
                        draw_icon(self,feature,i+p/2,j+p/2+2,int(p*.28))
                        self.create_text(i+4,j+2,text=text,anchor="nw",fill="white",font=("Segoe UI",9,"bold"))
                    else:
                        self.create_oval(i+1,j+1,i+5,j+5,fill=ICON,outline="")
                elif p>=12:
                    self.create_text(i+p/2,j+p/2,text=text,fill="white",font=("Segoe UI",min(13,max(9,p//2)),"bold"))
                self.cell_box[(x,y)] = (i,j,p)
                if self.lights.get((x,y)) and self.shows("lights"):
                    self.draw_bay_lights(x,y)
                    used_features.add("Light")
                sides = {self.entries[anchor] for anchor, cells in self.door_spans.items() if (x,y) in cells}
                if (x,y) in self.entries:
                    sides.add(self.entries[x,y])
                for side in sides if show_doors else ():
                    a,b = 1,p-1
                    line = ((p-2,a,p-2,b),(a,p-2,b,p-2),(2,a,2,b),(a,2,b,2))[side]
                    self.create_line(i+line[0],j+line[1],i+line[2],j+line[3],fill=DOOR,width=4)
        if show_yard:
            self.draw_yard_contours(ox,oy,p)
            self.draw_access(ox,oy,p)
        self.draw_locks(ox,oy,p)
        # Each group is the width of one gameplay tile if aligned at local origin.
        for x in range(4,nx,4):
            self.create_line(ox+x*p,oy,ox+x*p,oy+ny*p,fill="#8da6bd",dash=(3,4))
        for y in range(4,ny,4):
            self.create_line(ox,oy+y*p,ox+nx*p,oy+y*p,fill="#8da6bd",dash=(3,4))
        for sx,sy,radius in self.strikes:
            # Impact and its blast radius (metres; one bay is 4 m).
            cx,cy,rr = ox+sx/4*p, oy+sy/4*p, radius/4*p
            self.create_oval(cx-rr,cy-rr,cx+rr,cy+rr,outline=STRIKE,dash=(4,3),width=2)
            self.create_oval(cx-rr*1.35,cy-rr*1.35,cx+rr*1.35,cy+rr*1.35,outline=STRIKE,dash=(1,4))
            self.create_line(cx-8,cy,cx+8,cy,fill=STRIKE,width=3)
            self.create_line(cx,cy-8,cx,cy+8,fill=STRIKE,width=3)
        if show_equipment:
            self.draw_equipment(ox,oy,p)
            self.draw_connectors(ox,oy,p)
        if self.lighting_mode:
            self.draw_plume(ox,oy,p)
        # Draw last so the neighbouring bay and its equipment cannot cover the arrow.
        for (x, y), side in self.entries.items() if show_doors else ():
            sx, sy = ((1,0),(0,1),(-1,0),(0,-1))[side]
            ax, ay = x + sx, y + sy
            blocked = ((ax, ay) in self.heights or self.yard.get((ax, ay), "").lower() == "pool"
                       or study_equipment.piece_at(self.study, ax, ay) is not None)
            cx, cy = ox + (x + .5)*p, oy + (y + .5)*p
            self.create_line(cx + sx*p*.52, cy + sy*p*.52, cx + sx*p*.9, cy + sy*p*.9,
                             fill="#ef786b" if blocked else "#78c995", width=2,
                             arrow="last", tags="door_approach")
        self.draw_stroke_blocked()
        self.highlight_pick()
        self.draw_selection()
        self.draw_highlights()
        if self.study.equipment and show_equipment:
            used_features.add("Equipment")
        self.create_text(w/2,oy+p*ny+12,text="STREET",fill="#ffce83")
        if not short:
            self.legend(w,oy+p*ny+34,used_features,used_zones,lost,used_yard)
        info = ("Strike mode   ·   left click places an impact, right click removes the nearest"
                if self.strike_mode else (self.brush+" brush" if self.brush else "Inspect   ·   click a piece to edit")) + (
                "" if self.damage=="Intact" else f"   ·   {self.damage} preview, red = floors lost")
        self.create_text(12,h-18,anchor="w",fill="#c7d9ef",text=info,tags="info",
                         width=max(120, self.winfo_width()-24))

    def draw_plume(self, ox, oy, p):
        from rust_engine_mcp.study_plan import plume_puffs
        for x, y, radius, colour in plume_puffs(self.study, self.plume_load):
            cx, cy, r = ox+x*p, oy+y*p, max(2, radius*p)
            self.create_oval(cx-r,cy-r,cx+r,cy+r,fill=colour,outline=colour,stipple="gray50",tags="plume")

    def held_reasons(self, study):
        return held_reasons(study, self.heights)

    def draw_yard_contours(self, ox, oy, p):
        """One closed outline per connected courtyard region, plus its holes."""
        for region in self.yard_regions:
            for loop in (*region["outer"], *region["holes"]):
                pts = [c for x, y in loop + loop[:1] for c in (ox+x*p, oy+y*p)]
                self.create_line(*pts, fill="#c7d9ef", width=2, tags="yard_bounds")
        self.tag_raise("yard_bounds")

    def draw_locks(self, ox, oy, p):
        """Locked bays: a small padlock square in the lower-right corner. Generators keep these bays."""
        if p < 10:
            return
        for x, y in self.locks:
            if x < self.study.width and y < self.study.depth:
                i, j, k = ox+x*p+p, oy+y*p+p, max(3, p//7)
                self.create_rectangle(i-2*k-2, j-2*k-2, i-2, j-2, fill="#101923", outline=LOCK, tags="locks")
                self.create_line(i-2*k, j-2*k-2, i-2*k, j-3*k, i-4, j-3*k, i-4, j-2*k-2, fill=LOCK, tags="locks")

    def highlight_cells(self, cells):
        """Keep review marks across redraws until explicitly replaced or cleared."""
        self.highlighted_cells = {tuple(c) for c in cells}
        self.draw_highlights()

    def draw_highlights(self):
        self.delete("review_highlights")
        if not hasattr(self, "grid_box"):
            return
        ox, oy, p = self.grid_box
        for x, y in self.highlighted_cells:
            self.create_rectangle(ox+x*p+2, oy+y*p+2, ox+(x+1)*p-2, oy+(y+1)*p-2,
                                  outline=STRIKE, width=3, tags="review_highlights")

    def draw_selection(self):
        """Ctrl+click multi-selection, shared with the draft view."""
        self.delete("selection")
        if not hasattr(self, "grid_box"):
            return
        ox,oy,p = self.grid_box
        for x,y in self.selection:
            self.create_rectangle(ox+x*p+3,oy+y*p+3,ox+(x+1)*p-3,oy+(y+1)*p-3,outline=LIGHT_PICKED,
                                  width=2,dash=(4,2),tags="selection")

    def through_result(self):
        """Shift paint-through: what the armed brush would do to the layer beneath the piece."""
        brush = getattr(self, "brush", "")
        if not brush or brush == "Select" or brush.startswith(study_equipment.BRUSH_PREFIX):
            return "pick a plan brush to paint beneath"
        cell = self.cursor
        try:
            after = paint_bay(self.study, *cell, brush, False, turn=self.turn)
        except ValueError as exc:
            return f"refused: {exc}"
        if after == self.study:
            return "no change"
        before_h, after_h = self.heights.get(cell, 0), after.heights().get(cell, 0)
        if before_h != after_h:
            return f"result {before_h} → {after_h} floors"
        return f"result: {brush} painted beneath"

    def show_clips(self, rows):
        """Outline every bay a pending shrink would cut (full equipment spans); [] clears."""
        self.delete("clips")
        ox, oy, p = self.grid_box
        for x, y in {c for r in rows for c in r["cells"]}:
            self.create_rectangle(ox+x*p+1, oy+y*p+1, ox+(x+1)*p-1, oy+(y+1)*p-1, outline=STRIKE,
                                  dash=(3, 2), width=2, tags="clips")

    def draw_stroke_blocked(self):
        """Bays a brush stroke could not change, with a red cross until the next stroke."""
        self.delete("stroke_blocked")
        ox, oy, p = self.grid_box
        for x, y in self.stroke_blocked:
            i, j = ox+x*p, oy+y*p
            self.create_line(i+3, j+3, i+p-3, j+p-3, fill=EQUIP_BAD, width=2, tags="stroke_blocked")
            self.create_line(i+p-3, j+3, i+3, j+p-3, fill=EQUIP_BAD, width=2, tags="stroke_blocked")

    def draw_equipment(self, ox, oy, p):
        """Each placed piece as one block over its bays; red dashes when it no longer fits."""
        for x, y, pid, turn in self.study.equipment:
            piece = self.kit.get(pid)
            if piece is None:
                continue
            w, d = study_equipment.footprint(piece, turn)
            bad = (x, y, pid) in self.bad_pieces
            colour = EQUIP_BAD if bad else EQUIP
            i, j = ox + x*p, oy + y*p
            self.create_rectangle(i+2, j+2, i+w*p-2, j+d*p-2, outline=colour, width=2 if p >= 14 else 1,
                                  dash=(5, 3) if bad else (), tags="equipment")
            # Finish swatch in the corner: the override, else the kit body material.
            finish = study_equipment.finish_for(self.study, x, y, pid) or piece.get("material")
            if finish and p >= 10:
                s = max(5, min(12, p // 2))
                self.create_rectangle(i+4, j+4, i+4+s, j+4+s, outline=colour,
                                      fill="#%02x%02x%02x" % study_equipment.finish_rgb(finish), tags="equipment")
            name = study_equipment.piece_label(pid)
            if w*p >= 28 and d*p >= 14:
                words = name if len(name)*6 < w*p - 6 else "".join(part[0] for part in name.split()).upper()
                self.create_text(i + w*p/2, j + d*p/2, text=words, fill=colour, width=max(20, w*p - 6),
                                 font=("Segoe UI", 9, "bold"), tags="equipment")

    def _connector_dicts(self):
        return [connector_row(row) for row in self.connectors]

    def _resolved_tier(self, kind, points):
        """The tier a new run would carry once crossing runs force it up a tier."""
        if len(points) < 2:
            return 0
        rows = assign_tiers([*self._connector_dicts(), dict(kind=kind, tier=0, points=[list(p) for p in points])])
        return rows[-1]["tier"]

    def draw_connectors(self, ox, oy, p):
        """Authored connector runs as amber polylines, tier-labelled at their first point."""
        self.delete("connectors")
        for index, row in enumerate(self.connectors):
            kind, tier, points, *pins = row
            coords = [v for x, y in points for v in (ox + x * p, oy + y * p)]
            problem = pinned_connector_problem(kind, points, pins[0], self.ports) if pins else None
            color = EQUIP_BAD if problem else CONNECTOR_COLOUR
            self.create_line(*coords, fill=color, width=3, tags=("connectors", f"connector:{index}"))
            x0, y0 = points[0]
            self.create_text(ox + x0 * p + 3, oy + y0 * p + 3, text=f"{kind[0]}{tier}",
                             anchor="nw", fill=color, font=("Segoe UI", 9, "bold"), tags="connectors")

    def connector_click(self, remove, event=None):
        """Place or remove one point of the connector being drawn (ends snap to matching ports)."""
        brush = getattr(self, "brush", "")
        kind = connector_kind(brush[len(CONNECT):]) if brush.startswith(CONNECT) else None
        if kind is None:
            return
        if remove:
            if not self.connector_draft and event and self.on_remove_connector:
                items = self.find_overlapping(event.x-3, event.y-3, event.x+3, event.y+3)
                hits = {int(tag.split(":")[1]) for item in items for tag in self.gettags(item)
                        if tag.startswith("connector:")}
                if len(hits) == 1:
                    self.on_remove_connector(hits.pop())
                elif hits:
                    self.itemconfigure("info", text="Choose a part of the run away from the crossing.")
                return
            self.connector_draft = self.connector_draft[:-1]
            if not self.connector_draft:
                self.connector_start = None
            self.describe()
            return
        x, y = self.cursor
        probe = self.connector_probe(event) if event else (x + 0.5, y + 0.5)
        try:
            snapped = snap_endpoint(kind, probe, self.ports)
        except ValueError as exc:
            self.itemconfigure("info", text=str(exc))
            return
        if not self.connector_draft:
            if snapped is None:
                self.itemconfigure("info", text="Start a connector at a matching equipment port.")
                return
            if snapped[1].get("direction") == "input":
                self.itemconfigure("info", text="An input-only port can only finish a connector.")
                return
            self.connector_start = snapped[0]
            self.connector_draft = (snapped[2],)
        elif snapped is not None:
            points = (*self.connector_draft, snapped[2])
            pins = (self.connector_start, snapped[0])
            problem = self._connector_problem(kind, points, pins)
            if problem:
                self.itemconfigure("info", text=problem)
                return
            if self.on_connector and self.on_connector(kind, points, pins):
                self.connector_draft = ()
                self.connector_start = None
        else:
            self.connector_draft = (*self.connector_draft, tuple(probe))
        self.describe()

    def connector_probe(self, event):
        ox, oy, p = self.grid_box
        return (event.x - ox) / p, (event.y - oy) / p

    def _connector_problem(self, kind, points, pins):
        if not 2 <= len(points) <= 64:
            return "A connector needs between 2 and 64 points."
        return (pinned_connector_problem(kind, points, pins, self.ports)
                or connector_refusal(points, study_equipment.door_approaches(self.study, self.heights),
                                     connector_truck_lanes(self.study)))

    def describe_connector(self, x, y, ox, oy, p):
        """Hover preview for a connector brush: draft line, snapped end and refusal reason."""
        kind = connector_kind(getattr(self, "brush", "")[len(CONNECT):])
        self.create_rectangle(ox+x*p, oy+y*p, ox+(x+1)*p, oy+(y+1)*p, outline=HOVER, width=2, tags="hover")
        draft = list(self.connector_draft)
        for _, port, (px, py) in self.ports:
            if port.get("kind") == CONNECTOR_PORT.get(kind):
                cx, cy = ox + px * p, oy + py * p
                self.create_oval(cx-3, cy-3, cx+3, cy+3, fill=CONNECTOR_COLOUR, tags="hover")
        problem = None
        try:
            snap = snap_endpoint(kind, self.connector_pointer or (x + 0.5, y + 0.5), self.ports)
        except ValueError as exc:
            snap, problem = None, str(exc)
        line = [*draft, snap[2]] if snap else draft
        if len(line) >= 2:
            coords = [v for px, py in line for v in (ox+px*p, oy+py*p)]
            self.create_line(*coords, fill=CONNECTOR_COLOUR, width=2, dash=(4, 2), tags="hover")
        if snap and draft:
            problem = self._connector_problem(kind, line, (self.connector_start, snap[0]))
        elif snap and not draft and snap[1].get("direction") == "input":
            problem = "An input-only port can only finish a connector."
        tier = self._resolved_tier(kind, line) if line else 0
        hint = problem or ("click a matching port to finish" if draft else "click a matching port to start")
        self.itemconfigure("info", text=f"{kind}  ·  tier {tier}  ·  {hint}  ·  Esc cancels")

    def drag_ghost(self):
        """While dragging: the moved footprint at the cursor, red with the reason when it cannot go there."""
        if self.drag is None:
            return None
        index, (gx, gy) = self.drag
        x0, y0, pid, turn = self.study.equipment[index]
        piece = self.kit.get(pid)
        x, y = self.cursor[0] - gx, self.cursor[1] - gy
        ox, oy, p = self.grid_box
        w, d = study_equipment.footprint(piece, turn)
        problem = study_equipment.placement_problem(self.study, x, y, pid, turn, skip_index=index)
        self.create_rectangle(ox+x*p, oy+y*p, ox+(x+w)*p, oy+(y+d)*p, outline=EQUIP_BAD if problem else HOVER,
                              width=3, dash=(2, 2) if problem else (6, 3), tags="hover")
        return problem or f"Moving {study_equipment.piece_label(pid)}  ·  release to drop"

    def highlight_pick(self):
        self.delete("picked")
        if self.picked and self.picked[2] in self.kit:
            self.outline_piece(self.picked, "picked")

    def outline_piece(self, row, tag):
        x,y,pid,turn = row
        w,d = study_equipment.footprint(self.kit[pid],turn)
        ox,oy,p = self.grid_box
        self.create_rectangle(ox+x*p,oy+y*p,ox+(x+w)*p,oy+(y+d)*p,
                              outline=LIGHT_PICKED,width=3,tags=tag)

    def pick(self, index):
        self.picked = None if index is None else self.study.equipment[index]
        self.highlight_pick()

    def drag_motion(self, event):
        if self.door_press is not None:
            cell = self.cell(event)
            if cell is not None:
                self.cursor = cell
                self.door_face = self.pointer_door_face(event, cell)
                self.describe()
            return
        if self.stroke is not None:
            cell = self.cell(event)
            if cell is not None:
                self.cursor = cell
                self.stroke_to(cell)
            return
        if self.press:
            px,py,index,offset = self.press
            # At overview scale a whole bay can be smaller than the mouse slop.
            if self.cell(event) == self.cursor and max(abs(px-event.x),abs(py-event.y)) < 4:
                return
            self.drag = index,offset
            self.press = None
        cell = self.cell(event)
        if cell is not None and cell != self.cursor:
            self.cursor = cell
            self.describe()

    def cancel(self):
        """Esc: drop a piece being dragged (it stays where it was), else drop the current tool."""
        if self.connector_draft:
            self.connector_draft = ()
            self.connector_start = None
            self.delete("hover")
            self.describe()
            return
        if self.door_press is not None:
            self.door_press = None
            self.delete("hover")
            self.describe()
            return
        if self.stroke is not None:
            self.stroke, self.stroke_open = None, False
        if self.drag is not None or self.press:
            self.drag = self.press = None
            self.delete("hover")
            self.describe()
        elif self.picked:
            self.pick(None)
        elif self.on_drop_tool:
            self.on_drop_tool()

    def drag_release(self, event):
        if self.door_press is not None:
            source, self.door_press = self.door_press, None
            cell = self.cell(event)
            if cell is not None and self.on_door_move:
                face = self.pointer_door_face(event, cell)
                if (cell != source or face != self.entries.get(source)) and not self.blocked(
                        self.layers.door_refusal(self.study, *cell, False, face, source)):
                    self.on_door_move(*cell, face=face, move_from=source)
            self.describe()
            return
        self.stroke, self.stroke_open = None, False
        pending = self.press
        self.press = None
        if self.drag is None:
            if pending and self.on_inspect and self.cell(event) == self.cursor:
                self.on_inspect(pending[2])
            return
        index, (gx, gy) = self.drag
        self.drag = None
        if self.cell(event) is None:
            self.describe()
            return
        self.cursor = self.cell(event)
        x0, y0 = self.study.equipment[index][:2]
        x, y = self.cursor[0] - gx, self.cursor[1] - gy
        if (x, y) != (x0, y0) and self.on_move:
            self.on_move(index, x, y)
        self.describe()

    def equipment_ghost(self):
        """Footprint of the selected piece at the cursor, green when it fits and red with the reason when not."""
        brush = getattr(self, "brush", "")
        if not brush.startswith(study_equipment.BRUSH_PREFIX):
            return None
        pid = brush[len(study_equipment.BRUSH_PREFIX):]
        piece = self.kit.get(pid)
        if piece is None:
            return f"{pid} is not in the kit library"
        x, y = self.cursor
        ox, oy, p = self.grid_box
        w, d = study_equipment.footprint(piece, self.turn)
        problem = study_equipment.placement_problem(self.study, x, y, pid, self.turn)
        radius = study_equipment.clearance_bays(self.study, piece)
        if radius:
            self.create_rectangle(ox+(x-radius)*p, oy+(y-radius)*p,
                                  ox+(x+w+radius)*p, oy+(y+d+radius)*p,
                                  outline=EQUIP_BAD if problem else "#e2b65f",
                                  width=1, dash=(3, 4), tags="hover")
        if self.equip_color:
            self.create_rectangle(ox+x*p, oy+y*p, ox+(x+w)*p, oy+(y+d)*p,
                                  fill=self.equip_color, stipple="gray50", outline="", tags="hover")
        self.create_rectangle(ox+x*p, oy+y*p, ox+(x+w)*p, oy+(y+d)*p, outline=EQUIP_BAD if problem else HOVER,
                              width=3, dash=(2, 2) if problem else (6, 3), tags="hover")
        turn = f"turn {self.turn*90}°  (R rotates)"
        return problem or f"{study_equipment.piece_label(pid)}  {w} × {d} bays  ·  {piece['game_height_m']:g} m  ·  {turn}"

    def legend(self, w, y, features, zones, lost, yard=()):
        """Key for what this plan shows: entrances, painted tags, equipment, courtyard and damage."""
        items = [("door", "Entrance")]
        items += [("yard", k) for k in YARD_PLAN if k in yard]
        items += [("zone", z) for z in ZONE if z in zones]
        items += [("icon", k) for k in SYMBOL if k in features and k != "Door"]
        if "Door" in features:
            items.append(("icon", "Door"))
        if "Light" in features:
            items.append(("light", "Lights"))
        if "Equipment" in features:
            items.append(("equipment", "Process equipment"))
        if "Clear" in features:
            items.append(("clear", "Cleared (no generated equipment)"))
        if lost:
            items.append(("lost", "Floors lost"))
        font = tkfont.Font(self, family="Segoe UI", size=9)
        line = max(18, font.metrics("linespace") + 4)
        x = 14
        for kind, name in items:
            width = 30 + font.measure(name)  # Measured, so large text does not run into the next entry.
            if x + width > w - 8 and x > 14:
                x, y = 14, y + line
            if kind == "door":
                self.create_line(x, y, x+12, y, fill=DOOR, width=4, tags="legend")
            elif kind == "zone":
                self.create_rectangle(x, y-6, x+12, y+6, fill=mix("#1b8aa9", ZONE[name], .45),
                                      outline=ZONE[name], width=2, tags="legend")
            elif kind == "yard":
                self.create_rectangle(x, y-6, x+12, y+6, fill=mix("#263449", YARD_PLAN[name], .6),
                                      outline="", tags="legend")
            elif kind == "light":
                self.create_oval(x+2, y-4, x+10, y+4, fill=LIGHT_KEY, outline=LIGHT_RIM, tags="legend")
            elif kind == "equipment":
                self.create_rectangle(x, y-6, x+12, y+6, outline=EQUIP, width=2, fill="#16283b", tags="legend")
            elif kind == "clear":
                self.create_line(x+1, y-5, x+11, y+5, fill=CLEAR_MARK, width=2, tags="legend")
                self.create_line(x+11, y-5, x+1, y+5, fill=CLEAR_MARK, width=2, tags="legend")
            elif kind == "lost":
                self.create_rectangle(x, y-6, x+12, y+6, fill="#8f2d2d", outline="", tags="legend")
            else:
                draw_icon(self, name, x+6, y, 6, tags="legend")
            self.create_text(x+18, y, text=name, anchor="w", fill="#c7d9ef", font=("Segoe UI", 9), tags="legend")
            x += width

    def cell(self,event):
        ox,oy,p = self.grid_box
        x,y = (event.x-ox)//p,(event.y-oy)//p
        if 0<=x<self.study.width and 0<=y<self.study.depth:
            return x,y

    def targets(self):
        """Brush keys of authored layers. Generated decorations have no removable record."""
        return [t for t in self.stacked() if self.layers.usable(layer_of(t) or "equipment")]

    def stacked(self):
        """Everything painted on the cursor bay, topmost first, whatever its layer's state."""
        cell = self.cursor
        lights = [r[2] for r in self.lights.get(cell,())]
        if self.lighting_mode:
            return lights
        # Paint-through (Shift) skips the piece and targets the layers beneath it.
        here = study_equipment.piece_at(self.study,*cell) if self.kit and not self.through else None
        layers = [study_equipment.BRUSH_PREFIX + here[1][2]] if here else []
        layers.extend(lights)
        layers.extend(m[cell] for m in (self.features,self.zones,self.yard_marks) if cell in m)
        if self.heights.get(cell):
            layers.append("Height")
        return layers

    def cycle(self,event):
        if self.study and not self.strike_mode and len(self.targets()) > 1:
            self.layer = (self.layer+1) % len(self.targets())
            self.describe()
            return "break"

    def stroke_brush(self):
        """Brushes that paint along a drag: one undo step, each bay once."""
        brush = getattr(self, "brush", "")
        return bool(brush) and brush != "Select" and not brush.startswith(study_equipment.BRUSH_PREFIX) \
            and not brush.startswith(CONNECT) \
            and not self.lighting_mode and not self.strike_mode

    def stroke_to(self, cell):
        """Continue a brush stroke onto a bay not yet visited in this stroke."""
        if self.stroke is None or cell in self.stroke:
            return
        self.stroke.add(cell)
        done = self.paint(*cell, False, stroke=self.stroke_open)
        if done:
            self.stroke_open = True
        elif done is False:
            self.stroke_blocked[cell] = "refused"
        self.draw_stroke_blocked()

    def activate(self,remove,event=None):
        self.blocked_note = ""
        if getattr(self, "brush", "").startswith(CONNECT):
            if not self.blocked(self.layers.refusal("equipment")):
                self.connector_click(remove, event)
            return
        if self.brush in ACCESS_BRUSHES and self.on_access_click:
            if self.blocked(self.layers.refusal("yard")):
                return
            face = self.door_face if self.door_face is not None else self.first_door_face()
            self.on_access_click(self.brush, self.cursor, face, remove)
            return
        if getattr(self, "brush", "") == "Door" and getattr(self, "on_door_edit", None):
            face = self.door_face if self.door_face is not None else self.first_door_face()
            target = self.door_anchor(self.cursor, face) if remove else self.cursor
            if self.blocked(self.layers.door_refusal(self.study, *target, remove, face)):
                return
            self.on_door_edit(*target, remove=remove, face=face)
            return
        if self.strike_mode or self.drag:
            return
        layers = self.targets()
        target = layers[self.layer % len(layers)] if layers else None
        if remove:
            if not target:
                if held := self.stacked():
                    self.say(self.layers.refusal(layer_of(held[0]) or "equipment"))
                return
            if target == "Height" and self.layer:
                if self.heights[self.cursor] == 1 or layers[0].startswith(study_equipment.BRUSH_PREFIX):
                    self.itemconfigure("info",text="Remove supported items before lowering this bay.")
                    return
            self.layer = 0
            self.paint(*self.cursor, True, target=target)
        elif target and target.startswith(study_equipment.BRUSH_PREFIX):
            index,(px,py,_,_) = study_equipment.piece_at(self.study,*self.cursor)
            self.pick(index)
            if event:
                self.press = event.x,event.y,index,(self.cursor[0]-px,self.cursor[1]-py)
            elif self.on_inspect:
                self.on_inspect(index)
        else:
            if self.picked:
                self.pick(None)
            if self.layer and layers and layers[0].startswith(study_equipment.BRUSH_PREFIX) and self.brush in ("Height","Clear"):
                self.itemconfigure("info",text="Move the equipment before changing its support.")
                return
            done = self.paint(*self.cursor,False)
            if event is not None and self.stroke_brush():
                self.stroke, self.stroke_open = {self.cursor}, bool(done)
                if done is False:
                    self.stroke_blocked[self.cursor] = "refused"
                    self.draw_stroke_blocked()
        self.describe()

    def describe(self):
        key = (id(self.study), self.cursor, getattr(self, "brush", ""), self.door_face,
               getattr(self, "wall_face", None), self.through,
               self.layer, frozenset(self.selection), self.lighting_mode, self.strike_mode,
               self.door_press is not None, self.drag is not None, bool(self.on_wall_pick), self.blocked_note)
        if getattr(self, "brush", "").startswith(CONNECT):
            key += (self.connector_pointer, self.connector_draft)
        if key == self._describe_key:
            return
        self._describe_key = key
        x,y = self.cursor
        ox,oy,p = self.grid_box
        self.delete("hover")
        if self.on_wall_pick:
            self.describe_wall(x, y, ox, oy, p)
            return
        self.create_rectangle(ox+x*p,oy+y*p,ox+(x+1)*p,oy+(y+1)*p,outline=HOVER,width=2,tags="hover")
        if self.selection:
            self.create_text(12, 34, anchor="w", fill=LIGHT_PICKED,
                             text=f"{len(self.selection)} selected / Ctrl+click toggles", tags="hover")
        if self.brush in ("Road tie", "Access path", "Service area", "Reserved open"):
            hints = {"Road tie":"Choose an outward lot edge",
                     "Access path":"Click adjacent open bays / right click backtracks",
                     "Service area":"Click area bays / right click removes",
                     "Reserved open":"Click to reserve / right click clears"}
            self.itemconfigure("info", text=self.blocked_note or self.layers.refusal("yard")
                               or f"{self.brush} / {hints[self.brush]} / Esc cancels")
            return
        if self.brush == "Door" and self.on_door_preview:
            face = self.door_face
            if face is None:
                face = self.first_door_face()
            cells, reason = self.on_door_preview(x, y, face)
            color = "#ef786b" if reason else DOOR
            for cx, cy in cells or ((x, y),):
                self.create_rectangle(ox+cx*p+2, oy+cy*p+2, ox+(cx+1)*p-2, oy+(cy+1)*p-2,
                                      outline=color, width=3, dash=(3, 2), tags="hover")
            if face is not None:
                a, b = p*.15, p*.85
                line = ((p-2,a,p-2,b),(a,p-2,b,p-2),(2,a,2,b),(a,2,b,2))[face]
                self.create_line(ox+x*p+line[0], oy+y*p+line[1], ox+x*p+line[2], oy+y*p+line[3],
                                 fill=color, width=5, tags="hover")
            label = ("east", "south", "west", "north")[face] if face is not None else "no exposed face"
            self.itemconfigure("info", text=self.blocked_note or self.layers.refusal("doors")
                               or f"{self.study.door} / {label} / {reason or 'R cycles exposed faces'}")
            return
        if getattr(self, "brush", "").startswith(CONNECT):
            if reason := self.layers.refusal("equipment"):
                self.itemconfigure("info", text=reason)
            else:
                self.describe_connector(x, y, ox, oy, p)
            return
        layers = self.targets()
        target = layers[self.layer % len(layers)] if layers else None
        here = study_equipment.piece_at(self.study, x, y) if target and target.startswith(study_equipment.BRUSH_PREFIX) else None
        refused = self.blocked_note or self.layers.refusal(layer_of(getattr(self, "brush", "")))
        ghost = refused or self.drag_ghost() or (None if here else self.equipment_ghost())
        if here and not self.drag:
            self.outline_piece(here[1],"hover")
        piece = None
        if here:
            _, (px, py, pid, _turn) = here
            piece = study_equipment.piece_label(pid) + (f" (no longer fits: {self.bad_pieces[(px, py, pid)]})"
                                                        if (px, py, pid) in self.bad_pieces else "")
        action = "RMB: lower 1 floor" if target == "Height" else f"RMB: remove {piece or target}" if target else ""
        if len(layers)>1:
            action += " (Tab cycles)"
        if self.through and study_equipment.piece_at(self.study, x, y):
            action = f"Shift: through the piece · LMB {self.through_result()} · " + action
            self.create_rectangle(ox+x*p+4,oy+y*p+4,ox+(x+1)*p-4,oy+(y+1)*p-4,outline=ICON,dash=(2,2),tags="hover")
        info = [ghost, action, f"{x+1}, {y+1}",
                f"{self.heights.get(self.cursor,0)} floors" if self.shows("height") else None,
                self.yard_text(self.cursor) if self.shows("yard") else None,
                "Locked" if self.cursor in self.locks else None,
                self.props.get(self.cursor) if self.shows("equipment") else None,
                self.zones.get(self.cursor) if self.shows("rooms") else None,
                ", ".join(r[2] for r in self.lights.get(self.cursor,())) if self.shows("lights") else None]
        self.itemconfigure("info",text="  ·  ".join(filter(None,info)))
        if self.on_hover:
            self.on_hover(self.cursor, action)

    def describe_wall(self, x, y, ox, oy, p):
        """Materials wall picking: highlight the hovered bay edge and name its face."""
        face = getattr(self, "wall_face", None)
        if face is None:
            self.create_rectangle(ox+x*p, oy+y*p, ox+(x+1)*p, oy+(y+1)*p,
                                  outline=HOVER, width=2, tags="hover")
            return
        a, b = p*.1, p*.9
        line = ((p-2, a, p-2, b), (a, p-2, b, p-2), (2, a, 2, b), (a, 2, b, 2))[face]
        self.create_line(ox+x*p+line[0], oy+y*p+line[1], ox+x*p+line[2], oy+y*p+line[3],
                         fill=HOVER, width=5, tags="hover")
        label = ("east", "south", "west", "north")[face]
        self.itemconfigure("info", text=f"Pick wall / {label} face of bay {x+1}, {y+1}")

    def yard_text(self, cell):
        """Region fill, area and holes, or why an open bay is held at Ground."""
        if cell in self.heights:
            return None
        if cell in self.yard_held:
            return self.yard_held[cell]
        region = self.yard_region.get(cell)
        if region is None:
            return "Ground"
        holes = len(region["holes"])
        return (f"{region['fill']} · {region['area_m2']} m² region" +
                (f" · {holes} hole{'s' if holes != 1 else ''}" if holes else ""))

    def first_door_face(self):
        x, y = self.cursor
        return next((i for i, (dx, dy) in enumerate(((1,0),(0,1),(-1,0),(0,-1)))
                     if (x+dx, y+dy) not in self.heights), None)

    def draw_access(self, ox, oy, p):
        access = self.study.access
        if access is None:
            return
        def box(c, color, dash=None):
            x,y = c
            self.create_rectangle(ox+x*p+3,oy+y*p+3,ox+(x+1)*p-3,oy+(y+1)*p-3,
                                  outline=color,width=2,dash=dash or (),tags="access")
        for x,y in access.reserved_open:
            box((x,y), "#b2a5ff", (2,3))
        for _,kind,cells in access.pads:
            for c in cells:
                box(c, "#56d6bd" if kind == "parking" else "#74aaff")
        for _,_,_,cells in access.routes:
            self.access_line(cells, ox, oy, p, "#78c995")
        for _,x,y,face,service,primary in access.ties:
            dx,dy = ((1,0),(0,1),(-1,0),(0,-1))[face]
            box((x,y), "#ffdc75" if primary else "#78c995")
            cx,cy = ox+(x+.5)*p,oy+(y+.5)*p
            self.create_line(cx,cy,cx+dx*p*.45,cy+dy*p*.45,arrow="last",fill="#78c995",width=2,tags="access")
        for c in self.access_work.get("cells", ()):
            box(c, "#ffffff", (3,2))
        self.access_line(self.access_work.get("cells", ()), ox, oy, p, "#ffffff")

    def access_line(self, cells, ox, oy, p, color):
        if len(cells) == 1:
            x,y = cells[0]
            self.create_oval(ox+(x+.35)*p,oy+(y+.35)*p,ox+(x+.65)*p,oy+(y+.65)*p,
                             fill=color,outline="",tags="access")
        elif cells:
            coords = [v for x,y in cells for v in (ox+(x+.5)*p,oy+(y+.5)*p)]
            self.create_line(*coords,fill=color,width=3,arrow="last",tags="access")

    def pointer_side(self, event, cell):
        """Which bay edge the pointer is nearest (0 east, 1 south, 2 west, 3 north)."""
        ox, oy, p = self.grid_box
        x, y = cell
        dx, dy = (event.x-ox)/p-x, (event.y-oy)/p-y
        return min(range(4), key=lambda i: (1-dx, 1-dy, dx, dy)[i])

    def pointer_door_face(self, event, cell):
        return self.pointer_side(event, cell)

    def door_anchor(self, cell, face):
        return next((anchor for anchor, cells in self.door_spans.items()
                     if cell in cells and self.entries[anchor] == face), cell)

    def hover(self,event):
        cell = self.cell(event)
        through = bool(getattr(event, "state", 0) & 0x1)
        if through != self.through:
            self.through, self.layer = through, 0
        if cell is not None:
            if self.on_wall_pick:
                self.wall_face = self.pointer_side(event, cell)
            elif self.brush in ("Door", "Road tie"):
                self.door_face = self.pointer_door_face(event, cell)
            elif self.brush.startswith(CONNECT):
                self.connector_pointer = self.connector_probe(event)
            if cell != self.cursor:
                self.layer, self.blocked_note = 0, ""
            self.cursor = cell
            self.describe()
        else:
            self.connector_pointer = None
            self.delete("hover")
            self._describe_key = None

    def draw_bay_lights(self, x, y):
        """Authored lights: dots in their own colour along the top edge of one bay (own tag)."""
        tag = f"lights_{x}_{y}"
        self.delete(tag)
        if (x,y) not in self.cell_box or not self.shows("lights"):
            return
        i,j,p = self.cell_box[(x,y)]
        for k,row in enumerate(self.lights.get((x,y),())):
            r = max(2,min(5,p//9))
            cx,cy = i+p-r-2-k*(2*r+2),j+r+2
            self.create_oval(cx-r,cy-r,cx+r,cy+r,fill=row[3],outline=LIGHT_RIM,tags=("lights",tag))
            if row == self.selected:
                self.create_oval(cx-r-3,cy-r-3,cx+r+3,cy+r+3,outline=LIGHT_PICKED,width=2,tags=("lights",tag))

    def update_lights(self, study, selected=None):
        """Light edits and picks: redraw only the bays whose lights or selection ring changed."""
        before, old_selected = self.lights, self.selected
        self.study, self.selected = study, selected
        self.lights = {}
        for row in study.lights:
            self.lights.setdefault((row[0],row[1]),[]).append(row)
        bays = {b for b in set(before)|set(self.lights) if before.get(b) != self.lights.get(b)}
        for row in (old_selected, selected):
            if row is not None:
                bays.add((row[0],row[1]))
        for x,y in bays:
            self.draw_bay_lights(x,y)
        return bays

    def click(self,event):
        cell = self.cell(event)
        if cell is not None and event.num == 1 and getattr(event, "state", 0) & 0x4 and self.on_select_toggle:
            self.focus_set()
            self.cursor = cell
            self.on_select_toggle(cell)
            self.describe()
            return
        self.blocked_note = ""
        if cell is not None and self.brush in ACCESS_BRUSHES and self.on_access_click:
            self.focus_set()
            self.cursor = cell
            if self.blocked(self.layers.refusal("yard")):
                return
            face = self.pointer_door_face(event, cell) if self.brush == "Road tie" else None
            self.on_access_click(self.brush, cell, face, event.num == 3)
            return
        if self.on_wall_pick and event.num == 1:
            cell = self.cell(event)
            if cell is not None:
                self.focus_set()
                x, y = cell
                self.on_wall_pick(x, y, self.pointer_side(event, cell))
            return
        if self.strike_mode and self.on_strike:
            ox,oy,p = self.grid_box
            xm,ym = (event.x-ox)/p*4,(event.y-oy)/p*4
            if -8 <= xm <= self.study.width*4+8 and -8 <= ym <= self.study.depth*4+8:
                self.focus_set()
                self.on_strike(round(xm,1),round(ym,1),event.num==3)
            return
        if cell is not None and getattr(self, "brush", "") == "Door" and getattr(self, "on_door_edit", None):
            x, y = cell
            self.focus_set()
            self.cursor = cell
            face = self.door_face = self.pointer_door_face(event, cell)
            target = self.door_anchor(cell, face) if event.num == 3 else cell
            anchor = self.door_anchor(cell, face)
            if self.blocked(self.layers.refusal("doors")):
                return
            if event.num == 1 and self.entries.get(anchor) == face and self.on_door_move:
                self.door_press = anchor
                self.describe()
                return
            if self.blocked(self.layers.door_refusal(self.study, *target, event.num == 3, face)):
                return
            self.on_door_edit(*target, remove=event.num == 3, face=face)
            return
        if cell is not None:
            self.focus_set()
            if cell != self.cursor:
                self.layer = 0
            self.cursor = cell
            self.through = bool(getattr(event, "state", 0) & 0x1)
            if self.stroke_blocked:
                self.stroke_blocked = {}
                self.draw_stroke_blocked()
            self.activate(event.num==3,event)

    def key(self,event):
        if event.keysym in ("y", "Y") and not (getattr(event, "state", 0) & 0x4):
            self.layers.open(opener=self)
            return "break"
        if self.strike_mode:
            return
        if self.brush == "Door" and event.keysym in ("r", "R"):
            x, y = self.cursor
            faces = [i for i, (dx, dy) in enumerate(((1,0),(0,1),(-1,0),(0,-1)))
                     if (x+dx, y+dy) not in self.heights]
            self.door_face = faces[(faces.index(self.door_face)+1) % len(faces)] if self.door_face in faces else next(iter(faces), None)
            self.describe()
            return "break"
        if event.keysym in ("Shift_L", "Shift_R"):
            # Keyboard paint-through: hold Shift, then Space, Enter or Delete.
            self.through, self.layer = True, 0
            self.describe()
            return
        self.through = bool(getattr(event, "state", 0) & 0x1)
        letter = event.keysym.lower() if len(event.keysym) == 1 else ""
        if letter in self.brush_keys and self.on_brush_key and not (getattr(event, "state", 0) & 0x4):
            self.on_brush_key(self.brush_keys[letter])
            return "break"
        dx,dy = {"Left":(-1,0),"Right":(1,0),"Up":(0,-1),"Down":(0,1)}.get(event.keysym,(0,0))
        if dx or dy:
            self.layer, self.blocked_note = 0, ""
            self.door_face = None
        self.cursor = (min(self.study.width-1,max(0,self.cursor[0]+dx)),
                       min(self.study.depth-1,max(0,self.cursor[1]+dy)))
        if not self.lighting_mode and event.keysym in ("r","R") and self.on_rotate:
            if not (self.picked and self.blocked(self.layers.refusal("equipment"))):
                self.on_rotate()
        if not self.lighting_mode and event.keysym in ("f","F") and self.on_finish:
            if not (study_equipment.piece_at(self.study, *self.cursor)
                    and self.blocked(self.layers.refusal("equipment"))):
                self.on_finish(*self.cursor)
        if not self.lighting_mode and event.keysym in ("l","L") and self.on_lock:
            self.on_lock(*self.cursor)
        if event.keysym == "Escape":
            self.cancel()
            return
        if event.keysym in ("space","Return","Delete","BackSpace"):
            self.activate(event.keysym in ("Delete","BackSpace"))
            return "break"
        self.describe()
