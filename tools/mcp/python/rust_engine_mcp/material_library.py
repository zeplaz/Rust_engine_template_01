"""Editable material library: unsaved settings, saved profiles and their maps on one undo line.

Settings are edited in memory. ``save`` writes the registry row and its maps together. Duplicate, rename,
delete and replacing an albedo write at once. Every step, saved or not, can be undone in the session.

Picture source, library classification and renderer assignment are independent.
"""

from __future__ import annotations

import io
import json
import re
import os
import tempfile
from pathlib import Path

from PIL import Image

from . import material_profiles as mp
from . import material_textures as mt
from . import texture_scan as ts
from .paths import repo_root

PATTERN = ("generator", "tint", "seed")
EXTRA = dict(specular=.15, specular_tint=(1., 1., 1.), clearcoat=0., coat_roughness=.25,
             normal_strength=0., occlusion=0., anisotropy=0., grain_angle=0.,
             ripple_strength=.5, stroke_strength=.5, foam_strength=.5)
RESPONSE = ("roughness_base", "metallic", *EXTRA)
LABELS = ("label", "category", "surface_type")
FIELDS = (*PATTERN, *RESPONSE, *LABELS)
CATEGORIES = tuple(c for c in mp.CATEGORY_ORDER if c != "all") + ("industrial/equipment",)
FILES = tuple(f"{name}.png" for name in mt.MAPS) + ("manifest.json",)
_WATER = re.compile(r'^[ \t]*(strokes|foam)\s*:\s*"([a-z0-9_]{1,64})"', re.MULTILINE)
_ID = re.compile(r"[a-z0-9_]{1,64}")


TYPES = {"concrete": "Concrete", "formwork": "Concrete", "wood": "Wood", "brick": "Brick",
         "cladding": "Metal", "paint": "Metal", "steel": "Metal", "weathered": "Metal",
         "grating": "Metal", "weave": "Fabric", "ripples": "Water"}
# These are optional starting values for solid finishes. Water rendering has its own shader.
PRESETS = {"Fabric": (.92, 0.), "Metal": (.28, .93), "Wood": (.68, 0.), "Concrete": (.88, 0.),
           "Brick": (.81, 0.), "Glass": (.09, 0.), "Water": (.12, 0.), "Stone": (.7, 0.),
           "Rubber": (.8, 0.), "Ceramic": (.22, 0.), "Plastic": (.42, 0.)}


def takes_tint(generator: str) -> bool:
    return generator in mt._TINTED


def _check(key: str, value):
    if key == "generator":
        if value not in mt.GENERATOR_NAMES:
            raise ValueError(f"Unknown pattern {value!r}.")
    elif key == "seed":
        if type(value) is not int or not 0 <= value <= 999_999:
            raise ValueError("Seed must be a whole number from 0 to 999999.")
    elif key == "grain_angle":
        if not 0 <= value <= 360:
            raise ValueError("Direction must be between 0 and 360 degrees.")
    elif key == "specular_tint":
        if value is None:
            raise ValueError("Choose a highlight colour.")
        return _check("tint", value)
    elif key in RESPONSE:
        if not 0 <= value <= 1:
            raise ValueError("Choose a value between 0 and 1.")
    elif key == "tint":
        if value is not None and (len(value) != 3 or not all(0 <= c <= 1 for c in value)):
            raise ValueError("A colour needs three values between 0 and 1.")
        return None if value is None else tuple(round(float(c), 4) for c in value)
    elif key == "label":
        if not str(value).strip():
            raise ValueError("The material needs a name.")
        return str(value).strip()[:64]
    elif key in ("category", "surface_type"):
        value = str(value).strip()
        if not value or len(value) > 48 or not value.isprintable() or value.casefold() == "all":
            raise ValueError("Choose a name of 1 to 48 characters other than All.")
    else:
        raise ValueError(f"Unknown setting {key!r}.")
    return value


class MaterialLibrary:
    def __init__(self):
        self.work: dict[str, dict] = {}  # Unsaved settings by profile.
        self._past: list[dict] = []
        self._future: list[dict] = []

    # ---- reading -------------------------------------------------------------------------

    def _rows(self) -> dict:
        path = mp.registry_path()
        return json.loads(path.read_text(encoding="utf-8")).get("profiles") or {} if path.is_file() else {}

    def ids(self) -> list[str]:
        """Registered profiles, and texture folders with an albedo that no row names yet."""
        root = mt.texture_dir("x").parent
        found = {p.parent.name for p in root.glob("*/albedo.png")} if root.is_dir() else set()
        return sorted({*self._rows(), *found})

    def saved(self, pid: str) -> dict:
        row, settings = self._rows().get(pid) or {}, mp.profile_def_for_id(pid)
        extra = {k: row.get(k, v) for k, v in EXTRA.items()}
        extra["specular_tint"] = tuple(extra["specular_tint"])
        return dict(**extra, generator=settings.generator, tint=settings.tint, seed=settings.seed,
                    roughness_base=settings.roughness_base, metallic=settings.metallic,
                    label=str(row.get("label") or mp._profile_label(pid)),
                    surface_type=row.get("surface_type") or ("Unclassified" if row.get("pack") else
                        TYPES.get(settings.generator, "Unclassified")),
                    category=str(row.get("category") or mp.infer_category(pid)))

    def fields(self, pid: str) -> dict:
        return dict(self.work.get(pid) or self.saved(pid))

    def dirty(self, pid: str | None = None) -> bool:
        return pid in self.work if pid else bool(self.work)

    def settings(self, pid: str) -> mt.ProfileDef:
        f = self.fields(pid)
        return mt.ProfileDef(pid, f["generator"], f["seed"], f["metallic"], f["roughness_base"], f["tint"])

    def redraws(self, pid: str) -> bool:
        """Saving would draw the maps again. Names and groups never touch them."""
        now, old = self.fields(pid), self.saved(pid)
        return (any(now[k] != old[k] for k in (*PATTERN, "roughness_base"))
                or any(not (mt.texture_dir(pid) / f"{name}.png").is_file() for name in mt.MAPS))

    def albedo(self, pid: str) -> Image.Image:
        """The albedo as saving would leave it: the artist's own file, or the generated pattern."""
        path = mt.texture_dir(pid) / "albedo.png"
        if path.is_file() and (not self.redraws(pid) or "albedo" in mt.hand_made_maps(pid)):
            with Image.open(path) as image:
                return image.convert("RGB")
        return mt.draw_profile(self.settings(pid))["albedo"]

    def choices(self, key):
        builtins = CATEGORIES if key == "category" else (*PRESETS, "Unclassified")
        values = {r.get(key) for r in [*self._rows().values(), *self.work.values()]}
        return sorted({*builtins, *(v for v in values if v)}, key=str.casefold)

    def preset(self, pid, kind):
        rough, metal = PRESETS[kind]
        fields = dict(self.fields(pid), surface_type=kind, roughness_base=rough, metallic=metal)
        self._step(lambda: self.work.update({pid: fields}) if fields != self.saved(pid)
                   else self.work.pop(pid, None))

    def preview_maps(self, pid):
        """Use saved maps when possible. A kept picture always wins over the generator."""
        kept = mt.hand_made_maps(pid)
        redraw = self.redraws(pid)
        folder = mt.texture_dir(pid)
        maps = {}
        for name in mt.MAPS:
            if name in kept or not redraw:
                with Image.open(folder / f"{name}.png") as source:
                    maps[name] = source.convert("L" if name == "roughness" else "RGB")
        if len(maps) < len(mt.MAPS):
            maps = {**mt.draw_profile(self.settings(pid), albedo=maps.get("albedo")), **maps}
        return maps

    def water_path(self):
        return repo_root() / "assets/configs/water/water_ink_v1.ron"

    def water_roles(self):
        path = self.water_path()
        if not path.is_file():
            return {}
        pairs = _WATER.findall(path.read_text(encoding="utf-8"))
        return dict(pairs) if len(pairs) == 2 and len(dict(pairs)) == 2 else {}

    def assign_water(self, pid, role, expected):
        if role not in ("strokes", "foam") or not _ID.fullmatch(pid) or self.dirty(pid):
            raise ValueError("Choose a saved material and a water slot.")
        if not (mt.texture_dir(pid) / "albedo.png").is_file():
            raise ValueError("Save the colour image first.")
        before = self.water_path().read_bytes()
        current = self.water_roles()
        if not current or current[role] != expected:
            raise ValueError("Water settings changed. Reopen Materials to review them.")
        if expected == pid:
            return
        after = _WATER.sub(lambda m: m[0][:m.start(2)-m.start()] + pid + '"' if m[1] == role else m[0],
                           before.decode("utf-8")).encode("utf-8")
        self._water_write(before, after)
        self._past = [*self._past[-49:], {"water": (before, after)}]
        self._future.clear()

    def _water_write(self, expected, content):
        path = self.water_path()
        with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
            staged = Path(out.name)
            out.write(content)
        try:
            if path.read_bytes() != expected:
                raise ValueError("Water settings changed on disk. Reopen Materials before editing.")
            os.replace(staged, path)
        finally:
            staged.unlink(missing_ok=True)

    def packs(self) -> dict[str, list[str]]:
        """Materials cut from the same sheet, by pack name."""
        out: dict[str, list[str]] = {}
        for pid, row in sorted(self._rows().items()):
            if row.get("pack"):
                out.setdefault(row["pack"], []).append(pid)
        return out

    def outside_edits(self) -> list[str]:
        """Materials whose albedo another program changed after the other maps were made from it."""
        out = []
        for pid in self.ids():
            folder = mt.texture_dir(pid)
            try:
                follows = json.loads((folder / "manifest.json").read_text(encoding="utf-8")).get("follows")
            except (OSError, ValueError, AttributeError):
                continue
            path = folder / "albedo.png"
            if follows and path.is_file() and follows != mt._digest(path):
                out.append(pid)
        return out

    def users(self, pid: str, drafts: dict[str, object] | None = None) -> list[str]:
        """Everything that names the profile: game data, Studio projects, code and open drafts."""
        from .study_wall_finish import SURFACE_PROFILES

        out = ["Built-in profile"] if pid in mt.PILOT_PROFILES else []
        out += [f"Studio finish {name}" for name, own in SURFACE_PROFILES.items() if own == pid]
        out += [f"Open {name}" for name, draft in (drafts or {}).items()
                if f"'{pid}'" in repr(draft) or f'"{pid}"' in repr(draft)]
        root, needle = repo_root(), f'"{pid}"'.encode()
        skip = {mp.registry_path()}
        textures = mt.texture_dir("x").parent
        for folder, kinds in (("assets", ("json", "ron")), ("src", ("rs",))):
            for kind in kinds:
                for path in (root / folder).rglob(f"*.{kind}"):
                    if path in skip or textures in path.parents:
                        continue
                    if needle in path.read_bytes():
                        out.append(path.relative_to(root).as_posix())
        return out

    # ---- history -------------------------------------------------------------------------

    def _disk(self, pid: str) -> dict:
        folder = mt.texture_dir(pid)
        return dict(row=self._rows().get(pid),
                    files={n: (folder / n).read_bytes() for n in FILES if (folder / n).is_file()})

    def _restore(self, pid: str, state: dict) -> None:
        self._write_row(pid, state["row"])
        folder = mt.texture_dir(pid)
        for name in FILES:
            if name in state["files"]:
                folder.mkdir(parents=True, exist_ok=True)
                (folder / name).write_bytes(state["files"][name])
            else:
                (folder / name).unlink(missing_ok=True)
        if folder.is_dir() and not any(folder.iterdir()):
            folder.rmdir()  # Anything else an artist keeps in the folder stays.

    def _write_row(self, pid: str, row: dict | None) -> None:
        path = mp.registry_path()
        data = (json.loads(path.read_text(encoding="utf-8")) if path.is_file()
                else {"schema_version": 1, "generator": "procedural_tile_v1", "profiles": {}})
        rows = data.setdefault("profiles", {})
        if rows.get(pid) == row:
            return
        if row is None:
            rows.pop(pid, None)
        else:
            rows[pid] = row
        mt.save_registry(path, data)

    def _step(self, action, disk: tuple[str, ...] = ()):
        """Run one edit as one undo step. A failed write leaves the files as they were."""
        work = {pid: dict(f) for pid, f in self.work.items()}
        before = {pid: self._disk(pid) for pid in disk}
        try:
            result = action()
        except BaseException:
            self.work = work
            for pid, state in before.items():
                self._restore(pid, state)
            raise
        after = {pid: self._disk(pid) for pid in disk}
        if work != self.work or before != after:
            self._past = [*self._past[-49:], dict(
                before=(work, before), after=({p: dict(f) for p, f in self.work.items()}, after))]
            self._future.clear()
        return result

    @property
    def can_undo(self) -> bool:
        return bool(self._past)

    @property
    def can_redo(self) -> bool:
        return bool(self._future)

    def travel(self, redo: bool = False) -> bool:
        source, target = (self._future, self._past) if redo else (self._past, self._future)
        if not source:
            return False
        if "water" in source[-1]:
            before, after = source[-1]["water"]
            self._water_write(before, after) if redo else self._water_write(after, before)
            target.append(source.pop())
            return True
        step = source.pop()
        work, disk = step["after" if redo else "before"]
        self.work = {pid: dict(f) for pid, f in work.items()}
        for pid, state in disk.items():
            self._restore(pid, state)
        target.append(step)
        return True

    # ---- editing -------------------------------------------------------------------------

    def set_field(self, pid: str, key: str, value) -> None:
        value = _check(key, value)

        def action():
            fields = {**self.fields(pid), key: value}
            if fields == self.saved(pid):
                self.work.pop(pid, None)
            else:
                self.work[pid] = fields

        self._step(action)

    def discard(self, pid: str | None = None) -> None:
        self._step(lambda: self.work.pop(pid, None) if pid else self.work.clear())

    def _new_id(self, pid: str) -> str:
        if not _ID.fullmatch(pid):
            raise ValueError("Use lower-case letters, numbers and underscores, up to 64 characters.")
        if pid in self.ids():
            raise ValueError(f"{pid} already exists.")
        if mt.texture_dir(pid).exists():
            raise ValueError(f"A texture folder named {pid} already exists.")
        return pid

    def _row(self, pid: str, fields: dict) -> dict:
        row = {**(self._rows().get(pid) or {}), **fields,
               "textures": {name: f"assets/materials/textures/{pid}/{name}.png" for name in mt.MAPS}}
        for key, default in EXTRA.items():
            if row.get(key) == default:
                row.pop(key, None)
        if fields["tint"] is None:
            row.pop("tint")
        else:
            row["tint"] = list(fields["tint"])
        return row

    def save(self, pid: str, *, replace_hand_made: bool = False) -> None:
        def action():
            draw, settings = self.redraws(pid) or replace_hand_made, self.settings(pid)
            self._write_row(pid, self._row(pid, self.fields(pid)))
            if draw:
                mt.generate_profile(settings, replace_hand_made=replace_hand_made)
            self.work.pop(pid, None)

        self._step(action, (pid,))

    def create(self, pid: str, generator: str) -> None:
        pid = self._new_id(pid)
        _check("generator", generator)

        def action():
            kind = TYPES.get(generator, "Unclassified")
            fields = {**self.saved(pid), "generator": generator, "surface_type": kind}
            if generator in ("weave", "ripples"):
                fields.update(category=kind.lower(), roughness_base=PRESETS[kind][0], metallic=0.)
            self._write_row(pid, self._row(pid, fields))
            mt.generate_profile(self.settings(pid))

        self._step(action, (pid,))

    def _copy(self, pid: str, new: str, label: str) -> None:
        state = self._disk(pid)
        if "manifest.json" in state["files"]:
            text = state["files"]["manifest.json"].decode("utf-8")
            manifest = json.loads(text)
            manifest["profile_id"] = new
            manifest["paths"] = {n: f"assets/materials/textures/{new}/{n}.png" for n in mt.MAPS}
            state["files"]["manifest.json"] = (json.dumps(manifest, indent=2) + "\n").encode()
        state["row"] = self._row(new, {**self.saved(pid), "label": label})
        original = self._rows().get(pid) or {}
        for key in ("pack", "source"):
            if key in original:
                state["row"][key] = original[key]
        self._restore(new, state)
        if pid in self.work:
            self.work[new] = {**self.work[pid], "label": label}

    def duplicate(self, pid: str, new: str) -> None:
        new = self._new_id(new)
        self._step(lambda: self._copy(pid, new, mp._profile_label(new)), (new,))

    def _refuse_used(self, pid: str, verb: str, drafts) -> None:
        if used := self.users(pid, drafts):
            more = f" and {len(used) - 4} more" if len(used) > 4 else ""
            raise ValueError(f"{pid} cannot be {verb} while it is used by: {', '.join(used[:4])}{more}.")

    def rename(self, pid: str, new: str, drafts=None) -> None:
        """Change the ID. Names shown to artists are the ``label`` setting and can always change."""
        new = self._new_id(new)
        self._refuse_used(pid, "renamed", drafts)

        def action():
            self._copy(pid, new, self.fields(pid)["label"])
            self._remove(pid)

        self._step(action, (pid, new))

    def _remove(self, pid: str) -> None:
        self.work.pop(pid, None)
        self._restore(pid, dict(row=None, files={}))

    def delete(self, pid: str, drafts=None) -> None:
        self._refuse_used(pid, "deleted", drafts)
        self._step(lambda: self._remove(pid), (pid,))

    def use_image(self, pid: str, source: Path) -> None:
        """Make the artist's picture the albedo. The other generated maps follow it."""
        picture = ts.read_scan(source)
        if min(picture.size) < 16:
            raise ValueError("The picture must be at least 16 pixels wide and tall.")
        picture.thumbnail((1024, 1024), Image.Resampling.LANCZOS)
        data = io.BytesIO()
        picture.save(data, format="PNG")

        def action():
            folder = mt.texture_dir(pid)
            folder.mkdir(parents=True, exist_ok=True)
            (folder / "albedo.png").write_bytes(data.getvalue())
            self._write_row(pid, {**self._row(pid, self.saved(pid)), "source": Path(source).name})
            mt.generate_profile(mp.profile_def_for_id(pid))

        self._step(action, (pid,))

    def import_pack(self, pack: str, sheet: Image.Image, boxes: list[ts.Box], source: str = "") -> list[str]:
        """One material per box, named ``<pack>_01`` onward. The whole pack is one undo step."""
        if not boxes:
            raise ValueError("Mark at least one swatch.")
        if pack in self.packs():
            raise ValueError(f"A pack named {pack} already exists.")
        new = [self._new_id(f"{pack}_{i:02}") for i in range(1, len(boxes) + 1)]
        tiles = [ts.cut_tile(sheet, box, mt.SIZE) for box in boxes]

        def action():
            for pid, tile in zip(new, tiles):
                folder = mt.texture_dir(pid)
                folder.mkdir(parents=True, exist_ok=True)
                tile.save(folder / "albedo.png")
                fields = {**self.saved(pid), "metallic": 0.0, "roughness_base": 0.85, "category": "other", "surface_type": "Unclassified"}
                self._write_row(pid, {**self._row(pid, fields), "pack": pack, "source": Path(source).name})
                mt.generate_profile(mp.profile_def_for_id(pid))

        self._step(action, tuple(new))
        return new

    def follow_edits(self, pids: list[str]) -> None:
        """Take in pictures changed by GIMP or Blender and draw the maps that follow them again.

        The picture is saved again as plain RGB, which drops the paths and history those programs embed.
        """
        # Read first: a half-written file must fail here, before anything on disk changes.
        pictures = {pid: ts.read_scan(mt.texture_dir(pid) / "albedo.png") for pid in pids}

        def action():
            for pid, picture in pictures.items():
                picture.save(mt.texture_dir(pid) / "albedo.png")
                mt.generate_profile(mp.profile_def_for_id(pid))

        self._step(action, tuple(pids))
