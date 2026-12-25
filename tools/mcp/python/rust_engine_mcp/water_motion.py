"""Water mask interchange. Publish immutable masks before replacing the shared manifest."""
import hashlib
import json
import uuid
from PIL import Image
from .paths import repo_root

LIMITS = {"speed": (0, 4), "direction": (0, 360), "strength": (0, 1), "repeat": (2, 64)}


class Motion:
    def __init__(self, source=None, selected=None, allow_empty=False):
        """``selected`` holds repeating masks (``wave_layers.tile_mask``) to replace the saved ones."""
        self.folder = repo_root() / "assets/materials/water_layers"
        self.path = self.folder / "layers_v1.json"
        self.original = self.path.read_bytes() if self.path.exists() else None
        self.config = json.loads(self.original or b"{}")
        self.masks = {}
        for key in ("waves", "highlights"):
            row = self.config.get(key)
            if selected and key in selected:
                mask = selected[key]
                if not mask.getbbox():
                    raise ValueError(f"No visible {key} selected")
                name = key + "_" + hashlib.sha256(mask.tobytes()).hexdigest()[:16] + ".png"
                row = self.config.setdefault(key, dict(speed=.5, direction=0, strength=.6, repeat=16))
                row.update(mask=name, source=source)
                self.masks[key] = mask
            elif row:
                path = self.folder / row["mask"]
                if path.parent != self.folder or path.suffix != ".png":
                    raise ValueError("Invalid water mask path")
                with Image.open(path) as im:
                    self.masks[key] = im.convert("L")
        if not self.masks and not allow_empty:
            raise ValueError("Extract waves or highlights first.")

    def save(self):
        self.folder.mkdir(parents=True, exist_ok=True)
        for key, mask in self.masks.items():
            row = self.config[key]
            for field, (low, high) in LIMITS.items():
                if not low <= row[field] <= high:
                    raise ValueError(f"Check {key} {field}")
            path = self.folder / row["mask"]
            if not path.exists():
                tmp = self.folder / (uuid.uuid4().hex + ".tmp")
                mask.save(tmp, format="PNG")
                tmp.replace(path)
        data = (json.dumps(self.config, indent=2) + chr(10)).encode()
        if (self.path.read_bytes() if self.path.exists() else None) != self.original:
            raise ValueError("Water layers changed elsewhere. Reopen motion controls.")
        tmp = self.folder / (uuid.uuid4().hex + ".tmp")
        tmp.write_bytes(data)
        tmp.replace(self.path)
        self.original = data
