"""Studio refit kits. Geometry stays editable using the ordinary parts inspector."""
from copy import deepcopy

from .vehicle_tree import MAX_MOVING

KITS = {
    "Running gear": ("4 wheels", "6 wheels", "8 wheels", "Tracks"),
    "Motor": ("Diesel", "Turbine", "Remove"),
    "Sensor": ("Optics", "Radar", "Remove"),
    "Armor": ("Reactive", "Remove"),
    "Barrel": ("Short", "Long"),
}


def fit(doc, choices):
    """Check the entire change before touching the undo stack."""
    data = deepcopy(doc.value)
    hull = data["chassis"]
    length, height, width = hull["size_m"]
    x, y, z = hull["center_m"]
    roof = y + height / 2
    if "Running gear" in choices and any(r["name"] == "kit_armor_reactive" for r in data.get("implements", [])):
        choices = {"Armor": "Reactive", **choices}
    for slot in sorted(choices, key=lambda s: s != "Running gear"):
        option = choices[slot]
        if option not in KITS[slot]:
            raise ValueError("Unknown equipment choice.")
        if slot == "Running gear":
            tracked = option == "Tracks"
            name, other = ("tracks", "wheels") if tracked else ("wheels", "tracks")
            data.pop(other, None)
            if tracked:
                data[name] = dict(run_length_m=length, road_wheels=max(3, round(length / 1.15)),
                                  height_m=min(.9, length * .19), track_width_m=width / 2, color_slot="trim")
            else:
                count = int(option[0])
                d = min(1.05, length / (count / 2 + .5))
                data[name] = dict(count=count, diameter_m=d, axle_spacing_m=(length - d * 1.2) / (count / 2 - 1),
                                  track_width_m=width / 2, color_slot="trim")
            for rule in data["state_rules"].values():
                for key in ("parts", "drop_parts"):
                    if key in rule:
                        rule[key] = list(dict.fromkeys(name if p == other else p for p in rule[key]))
            continue
        if slot == "Barrel":
            gun = data.get("barrel")
            if not gun:
                raise ValueError("Add a barrel before switching its length.")
            pivot = gun["elevation_pivot_m"]
            reach = length * (.72 if option == "Long" else .42)
            gun["size_m"][0] = reach
            gun["center_m"][0] = pivot[0] + reach / 2
            for socket in data["sockets"]:
                if socket["name"] == "muzzle":
                    socket["translation_m"] = [pivot[0] + reach, *gun["center_m"][1:]]
            continue
        prefix = "kit_" + slot.lower() + "_"
        rows = data.setdefault("implements", [])
        rows[:] = [r for r in rows if not r["name"].startswith(prefix)]
        if option == "Remove":
            continue
        row = dict(name=prefix + option.lower(), pivot_m=[0, 0, 0], rest_deg=0, range_deg=[0, 0], parts=[])
        rows.append(row)

        def box(at, size, paint):
            row["parts"].append(dict(center_m=list(at), size_m=list(size), color_slot=paint))

        if slot == "Armor":
            for side in (-1, 1):
                for i in range(5):
                    wheels = data.get("wheels")
                    plate_height = .2 if wheels else .4
                    level = roof
                    if wheels:
                        level = max(level, data["ground_contact_y"] + wheels["diameter_m"] + plate_height / 2 + .06)
                    box((x + (i - 2) * length * .17, level, z + side * (width / 2 + .12)),
                        (length * .14, plate_height, .24), "cargo" if i % 2 else "body")
        elif slot == "Sensor":
            mount = data.get("turret") or hull
            if mount is not hull:
                row["parent"] = "house"
            a, b, c = mount["center_m"]
            b += mount["size_m"][1] / 2
            c -= mount["size_m"][2] * .3
            radar = option == "Radar"
            box((a, b + .2, c), (.2, .4, .2), "trim")
            box((a, b + .55, c), (.3, .4, .9 if radar else .4), "body")
            box((a + .2, b + .55, c), (.15, .22, .8 if radar else .25), "glass")
        else:
            for side in (-1, 1):
                box((x - length * .4, roof + .2, z + side * width * .24),
                    (.6, .4, .5) if option == "Diesel" else (.9, .5, .4), "trim")
                box((x - length * .48, roof + .35, z + side * width * .24),
                    (.2, .55 if option == "Diesel" else .2, .3), "cargo")
    if len(data.get("implements", [])) > MAX_MOVING:
        raise ValueError("Remove a fitting to make room for this kit.")
    check = type(doc)(data, source=doc.source)
    for issue in check.problems():
        if issue.blocks:
            raise ValueError(issue.text)

    def replace(value):
        value.clear()
        value.update(data)
    return doc.change(replace)
