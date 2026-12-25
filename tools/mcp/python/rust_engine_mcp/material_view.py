"""Small lighting studies for the Materials page. Static approximations, not engine frames."""
import numpy as np
from PIL import Image

VIEWS = ("Lit sphere", "Wall / 128 px", "Water strokes", "Breaking foam", "Roughness", "Normals", "Specular tint")
LIGHTS = ("Daylight", "Low sun", "Cool sky")


def _pixels(image, size):
    return np.asarray(image.resize((size, size), Image.Resampling.BILINEAR), dtype=np.float32) / 255.


def _image(rgb):
    return Image.fromarray((np.clip(rgb, 0, 1) * 255).round().astype(np.uint8))


def preview(maps, fields, view, light):
    if view == "Wall / 128 px":
        return maps["albedo"].resize((128, 128), Image.Resampling.BILINEAR)
    if view in ("Roughness", "Normals"):
        return maps["roughness" if view == "Roughness" else "normal"].convert("RGB")
    if view == "Specular tint":
        return _image(np.full((64, 64, 3), fields["specular_tint"]) * fields["specular"])
    water = view in ("Water strokes", "Breaking foam")
    n = 256 if water else 384
    rgb = _pixels(maps["albedo"], n)
    y, x = np.mgrid[-1:1:complex(n), -1:1:complex(n)]
    rough = _pixels(maps["roughness"], n)
    metal = fields["metallic"]
    if water:
        # Match water_ink.rs row/column levelling and its foam percentile stretch.
        lum = [.2126, .7152, .0722]
        if view == "Breaking foam":
            grey = rgb @ lum
            lo, hi = np.percentile(grey, (5, 98))
            gaps = np.clip((grey - lo) / max(hi - lo, .01), 0, 1)
            foam = np.clip((gaps * fields["foam_strength"] * 2 - .35) / .4, 0, 1)
            return _image((np.array([.035, .16, .36]) + .60 * (foam * foam * (3-2*foam))[..., None]) ** (1/2.2))
        ink = rgb - rgb.mean(1, keepdims=True)
        ink -= ink.mean(0, keepdims=True)
        ink = np.clip(ink * (.16 / max((ink @ lum).std(), .01)), -.5, .5)
        base = [.035, .16, .36] * (1 + ink * 2.2 * fields["stroke_strength"])
        rough = fields["roughness_base"]
        nx = .3*x + fields["ripple_strength"]*.12*np.cos(17*x + 27*y)
        ny = .4*y + fields["ripple_strength"]*.14*np.sin(32*y - 3*np.sin(x*12))
        mask = np.ones_like(x, bool)
    else:
        mask = x*x+y*y < .85
        normals = (_pixels(maps["normal"], n) * 2 - 1) * fields["normal_strength"]
        nx, ny = x / .922 + normals[..., 0], y / .922 - normals[..., 1]
        base = rgb ** 2.2
    nz = np.sqrt(np.maximum(0, 1 - nx*nx - ny*ny))
    lx, ly, warmth = {"Daylight": (-.44, -.55, [1., .97, .91]), "Low sun": (.86, -.23, [1., .63, .32]),
                      "Cool sky": (.18, -.32, [.65, .8, 1.])}[light]
    lz = np.sqrt(1 - lx*lx - ly*ly)
    d = np.maximum(0, nx*lx + ny*ly + nz*lz)
    hx, hy = nx-lx/np.sqrt(2+2*lz), ny-ly/np.sqrt(2+2*lz)
    angle = np.radians(fields["grain_angle"])
    grain = 1 if water else 1 + 4 * fields["anisotropy"]
    radius = ((hx*np.cos(angle)+hy*np.sin(angle))/grain)**2 + ((hy*np.cos(angle)-hx*np.sin(angle))*grain)**2
    width = .005 + .24 * rough**3
    highlight = np.exp(-radius/width) * (.13/width)
    spec = .16 * (fields["specular"] * np.asarray(fields["specular_tint"]))**2
    f0 = spec*(1-metal) + base*metal
    ambient = .2 if water else .2 * (1 - fields["occlusion"])
    colour = base * (ambient + d[..., None] * warmth * (1-metal)) + f0 * highlight[..., None] * warmth
    if not water:
        coat = .004 + .16 * fields["coat_roughness"]**3
        colour += (.01 * fields["clearcoat"] / coat * np.exp(-(hx*hx+hy*hy)/coat))[..., None] * warmth
    return _image(np.where(mask[..., None], np.maximum(colour, 0)**(1/2.2), [.11,.15,.2]))
