"""Responsive bay editor. The plan stays interactive while the shaded view renders."""
from dataclasses import asdict
import tkinter as tk

from rust_engine_mcp.study_geometry import resolved_features, entrance_sides
from rust_engine_mcp.design_study import YARD_PLAN, yard_fills
from rust_engine_mcp import study_equipment

from .study_damage import damaged_heights

SYMBOL = {"Vent":"V","AC":"AC","Tank":"T","Lamp":"L","Transformer":"TR","Smokestack":"S","Door":"D"}
ZONE = {"Utility room":"#bf9bf6","Storage":"#e0ac73","Workshop":"#99c3ff","Reinforced":"#f19bb1"}
ICON = "#ffe390"
DOOR = "#ffbd50"
LIGHT_RIM = "#0b1119"
LIGHT_PICKED = "#70e0c3"
LIGHT_KEY = "#ffdb38"
STRIKE = "#ff5a48"
EQUIP = "#9fd3ff"
EQUIP_BAD = "#ff7a6b"
CLEAR_MARK = "#8ea3ba"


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


class PlanCanvas(tk.Canvas):
    def __init__(self, parent, paint):
        super().__init__(parent, bg="#111c29", highlightthickness=0, width=160, height=160, cursor="crosshair")
        self.paint = paint
        # Strike mode: clicks place an impact point (metres) instead of painting.
        self.on_strike = None
        self.strike_mode = False
        self.strikes = ()
        self.study = None
        # Process equipment: quarter turns for the next placement; on_rotate is set by the Studio.
        self.turn = 0
        self.on_rotate = None
        self.on_finish = None
        # Esc, or a right click with nothing to remove, drops the current tool (set by the Studio).
        self.on_drop_tool = None
        # Drag a placed piece: on_move(index, x, y) commits; drag holds (index, grab offset).
        self.on_move = None
        self.drag = None
        self.bind("<B1-Motion>", self.drag_motion)
        self.bind("<ButtonRelease-1>", self.drag_release)
        self.cursor = (0,0)
        self.bind("<Configure>", self.draw)
        self.bind("<Button-1>", self.click)
        self.bind("<Button-3>", self.click)
        self.bind("<Motion>", self.hover)
        self.bind("<Leave>",lambda _:self.delete("hover"))
        self.bind("<Key>", self.key)
        self.configure(takefocus=True)

    def update_plan(self, study, brush, damage="Intact", offset=(0, 0), selected=None, fracs=None, strikes=()):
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
        self.zones = {(x,y):z for x,y,z in study.zones}
        self.cleared = {(x,y) for x,y,k in study.features if k == "Clear"}
        self.yard = yard_fills(study, self.heights)
        self.yard_marks = {(x,y) for x,y,_ in study.yard}
        try:
            self.kit = study_equipment.library()[1]
            self.bad_pieces = {(b["x"], b["y"], b["piece_id"]): b["reason"] for b in study_equipment.review(study)}
        except Exception:  # A broken kit file must not stop the plan.
            self.kit, self.bad_pieces = {}, {}
        self.draw()

    def draw(self, event=None):
        if self.study is None:
            return
        self.delete("all")
        w,h = self.winfo_width(),self.winfo_height()
        nx,ny = self.study.width,self.study.depth
        p = max(1,min((w-24)//nx,(h-150)//ny))
        ox,oy = (w-p*nx)//2, (h-p*ny)//2-22
        self.grid_box = ox,oy,p
        self.create_text(12,16,text=f"PLAN    {nx} × {ny} bays    ·    {nx*4} × {ny*4} m",fill="#70e0c3",anchor="w",font=("Segoe UI",9,"bold"))
        self.create_text(w/2,oy-12,text=f"{nx*4} m",fill="#b6c6dc")
        used_features, used_zones, lost = set(), set(), False
        used_yard = set()
        for x in range(nx):
            for y in range(ny):
                i,j = ox+x*p,oy+y*p
                n = self.heights.get((x,y),0)
                feature = self.props.get((x,y))
                zone = self.zones.get((x,y))
                fill = "#263449" if not n else f"#1b{66+n*7:02x}{89+n*7:02x}"
                if n and zone:
                    fill = mix(fill, ZONE[zone], .45)
                ground = None if n else self.yard.get((x,y))
                if ground:
                    fill = mix("#263449", YARD_PLAN[ground], .6)
                    used_yard.add(ground)
                self.create_rectangle(i,j,i+p,j+p,fill=fill,outline="#101923")
                if not n:
                    if ground == "Trees" and p>=14:
                        r = p*.16
                        for u,v in ((.32,.35),(.66,.6)):
                            self.create_oval(i+p*u-r,j+p*v-r,i+p*u+r,j+p*v+r,fill="#1d4a25",outline="")
                    elif ground == "Pool" and p>=10:
                        self.create_rectangle(i+p*.2,j+p*.2,i+p*.8,j+p*.8,fill="#2c6f96",outline="#d6d2c4")
                    if (x,y) in self.yard_marks and p>=14:
                        # Painted with a courtyard brush (differs from the panel's fill).
                        self.create_oval(i+3,j+3,i+8,j+8,fill="#c7d9ef",outline="")
                    continue
                if zone:
                    used_zones.add(zone)
                    self.create_rectangle(i+2,j+2,i+p-2,j+p-2,outline=ZONE[zone],width=2 if p>=20 else 1)
                if (x,y) in self.cleared and p>=10:
                    # Clear mark: generated roof equipment skips this bay.
                    k = p*.22
                    self.create_line(i+k,j+k,i+p-k,j+p-k,fill=CLEAR_MARK,width=2)
                    self.create_line(i+p-k,j+k,i+k,j+p-k,fill=CLEAR_MARK,width=2)
                    used_features.add("Clear")
                left = self.standing.get((x,y),n)
                if left<n:
                    lost = True
                    # Red band = share of floors lost at this damage stage.
                    self.create_rectangle(i+1,j+1,i+p-1,j+1+(p-2)*(n-left)/n,fill="#8f2d2d",outline="")
                # Small cells show storeys left only; the red band already shows the share lost.
                text = str(n) if left==n else f"{left}/{n}" if p>=34 else str(left)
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
                if self.lights.get((x,y)):
                    self.draw_bay_lights(x,y)
                    used_features.add("Light")
                side = self.entries.get((x,y))
                if side is not None:
                    a,b = p*.2,p*.8
                    line = ((p-2,a,p-2,b),(a,p-2,b,p-2),(2,a,2,b),(a,2,b,2))[side]
                    self.create_line(i+line[0],j+line[1],i+line[2],j+line[3],fill=DOOR,width=4)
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
        self.draw_equipment(ox,oy,p)
        if self.study.equipment:
            used_features.add("Equipment")
        self.create_text(w/2,oy+p*ny+12,text="STREET",fill="#ffce83")
        self.legend(w,oy+p*ny+34,used_features,used_zones,lost,used_yard)
        info = ("Strike mode   ·   left click places an impact, right click removes the nearest"
                if self.strike_mode else (self.brush+" brush" if self.brush else "No tool   ·   pick a brush above")) + (
                "" if self.damage=="Intact" else f"   ·   {self.damage} preview, red = floors lost")
        self.create_text(12,h-18,anchor="w",fill="#c7d9ef",text=info,tags="info")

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
        self.create_rectangle(ox+x*p, oy+y*p, ox+(x+w)*p, oy+(y+d)*p, outline=EQUIP_BAD if problem else "#70e0c3",
                              width=3, dash=(6, 3), tags="hover")
        return problem or f"Moving {study_equipment.piece_label(pid)}  ·  release to drop"

    def drag_motion(self, event):
        cell = self.cell(event)
        if cell is not None and cell != self.cursor:
            self.cursor = cell
            self.describe()

    def cancel(self):
        """Esc: drop a piece being dragged (it stays where it was), else drop the current tool."""
        if self.drag is not None:
            self.drag = None
            self.delete("hover")
            self.describe()
        elif self.on_drop_tool:
            self.on_drop_tool()

    def drag_release(self, event):
        if self.drag is None:
            return
        index, (gx, gy) = self.drag
        self.drag = None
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
        self.create_rectangle(ox+x*p, oy+y*p, ox+(x+w)*p, oy+(y+d)*p, outline=EQUIP_BAD if problem else "#70e0c3",
                              width=3, dash=(6, 3), tags="hover")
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
        x = 14
        for kind, name in items:
            width = 26 + 7*len(name)
            if x + width > w - 8:
                x, y = 14, y + 18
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

    def describe(self):
        x,y = self.cursor
        ox,oy,p = self.grid_box
        self.delete("hover")
        self.create_rectangle(ox+x*p,oy+y*p,ox+(x+1)*p,oy+(y+1)*p,outline="#70e0c3",width=2,tags="hover")
        ghost = self.drag_ghost() or self.equipment_ghost()
        here = study_equipment.piece_at(self.study, x, y) if self.kit else None
        piece = None
        if here:
            _, (px, py, pid, _turn) = here
            piece = study_equipment.piece_label(pid) + (f" (no longer fits: {self.bad_pieces[(px, py, pid)]})"
                                                        if (px, py, pid) in self.bad_pieces else "")
        info = [ghost, f"{x+1}, {y+1}",f"{self.heights.get(self.cursor,0)} floors", piece,
                None if self.cursor in self.heights else self.yard.get(self.cursor,"Ground"),
                self.props.get(self.cursor),self.zones.get(self.cursor),
                ", ".join(r[2] for r in self.lights.get(self.cursor,()))]
        self.itemconfigure("info",text="  ·  ".join(filter(None,info)))

    def hover(self,event):
        cell = self.cell(event)
        if cell is not None:
            self.cursor = cell
            self.describe()

    def draw_bay_lights(self, x, y):
        """Authored lights: dots in their own colour along the top edge of one bay (own tag)."""
        tag = f"lights_{x}_{y}"
        self.delete(tag)
        if (x,y) not in self.cell_box:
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
        if self.strike_mode and self.on_strike:
            ox,oy,p = self.grid_box
            xm,ym = (event.x-ox)/p*4,(event.y-oy)/p*4
            if -8 <= xm <= self.study.width*4+8 and -8 <= ym <= self.study.depth*4+8:
                self.focus_set()
                self.on_strike(round(xm,1),round(ym,1),event.num==3)
            return
        cell = self.cell(event)
        if cell is None and event.num == 3 and self.on_drop_tool:
            self.on_drop_tool()  # right click off the grid steps out of the tool
            return
        if cell is not None:
            self.focus_set()
            self.cursor = cell
            here = study_equipment.piece_at(self.study, *cell) if self.kit and event.num == 1 else None
            if here and getattr(self, "brush", "").startswith(study_equipment.BRUSH_PREFIX):
                # Left press on a placed piece with an equipment brush picks it up instead of placing.
                index, (px, py, _pid, _turn) = here
                self.drag = index, (cell[0] - px, cell[1] - py)
            else:
                self.paint(*cell, event.num==3)
            self.describe()

    def key(self,event):
        dx,dy = {"Left":(-1,0),"Right":(1,0),"Up":(0,-1),"Down":(0,1)}.get(event.keysym,(0,0))
        self.cursor = (min(self.study.width-1,max(0,self.cursor[0]+dx)),
                       min(self.study.depth-1,max(0,self.cursor[1]+dy)))
        if event.keysym in ("r","R") and self.on_rotate:
            self.on_rotate()
        if event.keysym in ("f","F") and self.on_finish:
            self.on_finish(*self.cursor)
        if event.keysym == "Escape":
            self.cancel()
            return
        if event.keysym in ("space","Return","Delete","BackSpace"):
            self.paint(*self.cursor,event.keysym in ("Delete","BackSpace"))
        self.describe()
