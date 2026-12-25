#!/usr/bin/env python3
"""GIMP 3 plug-in: open Studio materials as layers and send edits back.

Filters > Rust Engine > Open Texture Pack: one image, one layer per material, the layer named by its ID.
Filters > Rust Engine > Send to Studio: writes every changed layer to its material's albedo.png.
Install with ``python -m rust_engine_mcp.cli install-art-plugins gimp``.
"""
import hashlib
import json
import os
import sys
from pathlib import Path

import gi

gi.require_version("Gimp", "3.0")
gi.require_version("GimpUi", "3.0")
gi.require_version("Gtk", "3.0")
gi.require_version("Gegl", "0.4")
from gi.repository import Gegl, Gimp, GimpUi, Gio, GLib, GObject, Gtk  # noqa: E402

OPEN, SEND = "rust-engine-open-pack", "rust-engine-send-materials"
SEEN = "rust-engine-pixels"  # Pixels last read from or written to the Studio.


def repo() -> Path:
    if os.environ.get("RUST_ENGINE_REPO"):
        return Path(os.environ["RUST_ENGINE_REPO"])
    installed = Path(__file__).with_name("repo.txt")
    if installed.is_file():
        return Path(installed.read_text(encoding="utf-8").strip())
    return Path(__file__).resolve().parents[4]


def rows() -> dict:
    path = repo() / "assets/materials/profiles/material_profiles_v1.json"
    return json.loads(path.read_text(encoding="utf-8")).get("profiles") or {}


def albedo(pid: str) -> Path:
    return repo() / "assets/materials/textures" / pid / "albedo.png"


def pixels(layer) -> str:
    """Digest of the layer as the Studio would see it, its mask and opacity left out."""
    area = Gegl.Rectangle.new(0, 0, layer.get_width(), layer.get_height())
    data = layer.get_buffer().get(area, 1.0, "R'G'B'A u8", Gegl.AbyssPolicy.NONE)
    return hashlib.sha256(bytes(data)).hexdigest()


def remember(layer) -> None:
    layer.attach_parasite(Gimp.Parasite.new(SEEN, Gimp.PARASITE_PERSISTENT, list(pixels(layer).encode())))


def seen(layer) -> str:
    mark = layer.get_parasite(SEEN)
    return bytes(mark.get_data()).decode() if mark else ""


def choose_pack(name: str):
    packs = sorted({row["pack"] for row in rows().values() if row.get("pack")})
    if not packs:
        raise ValueError("No packs yet. Import a scan on the Studio's Materials page first.")
    GimpUi.init(name)
    dialog = GimpUi.Dialog(title="Open Texture Pack", role=name)
    dialog.add_button("_Cancel", Gtk.ResponseType.CANCEL)
    dialog.add_button("_Open", Gtk.ResponseType.OK)
    dialog.set_default_response(Gtk.ResponseType.OK)
    box = Gtk.ComboBoxText()
    for pack in packs:
        box.append_text(pack)
    box.set_active(0)
    dialog.get_content_area().pack_start(box, True, True, 12)
    dialog.show_all()
    picked = box.get_active_text() if dialog.run() == Gtk.ResponseType.OK else None
    dialog.destroy()
    return picked


def open_pack(pack: str):
    pids = [p for p, row in sorted(rows().items()) if row.get("pack") == pack and albedo(p).is_file()]
    if not pids:
        raise ValueError(f"No materials in {pack}.")
    image = None
    for i, pid in enumerate(pids):
        source = Gio.File.new_for_path(str(albedo(pid)))
        if image is None:
            # A new image has no file of its own, so Overwrite can never flatten the pack onto one material.
            probe = Gimp.file_load(Gimp.RunMode.NONINTERACTIVE, source)
            image = Gimp.Image.new(probe.get_width(), probe.get_height(), Gimp.ImageBaseType.RGB)
            probe.delete()
        layer = Gimp.file_load_layer(Gimp.RunMode.NONINTERACTIVE, image, source)
        image.insert_layer(layer, None, i)
        layer.set_name(pid)
        layer.set_visible(i == 0)
        remember(layer)
    image.clean_all()
    return image


def send(image) -> list:
    known, sent = rows(), []
    for layer in image.get_layers():
        pid = layer.get_name()
        # A single albedo opened from the Studio keeps its file's name as the layer name.
        if pid not in known:
            source = image.get_imported_file() or image.get_file()
            path = Path(source.get_path()) if source and source.get_path() else None
            if len(image.get_layers()) != 1 or path is None or path != albedo(path.parent.name):
                continue
            pid = path.parent.name
        if pixels(layer) == seen(layer):
            continue
        copy = Gimp.Image.new(layer.get_width(), layer.get_height(), Gimp.ImageBaseType.RGB)
        flat = Gimp.Layer.new_from_drawable(layer, copy)
        copy.insert_layer(flat, None, 0)
        flat.set_offsets(0, 0)
        flat.set_visible(True)
        copy.flatten()
        target = albedo(pid)
        staged = target.with_name(".gimp.png")
        try:
            if not Gimp.file_save(Gimp.RunMode.NONINTERACTIVE, copy, Gio.File.new_for_path(str(staged)), None):
                raise ValueError(f"{pid} could not be written.")
            os.replace(staged, target)
        finally:
            staged.unlink(missing_ok=True)
            copy.delete()
        remember(layer)
        sent.append(pid)
    return sent


class RustEngineMaterials(Gimp.PlugIn):
    def do_set_i18n(self, _name):
        return False

    def do_query_procedures(self):
        return [OPEN, SEND]

    def do_create_procedure(self, name):
        if name == OPEN:
            proc = Gimp.Procedure.new(self, name, Gimp.PDBProcType.PLUGIN, self.run_open, None)
            proc.set_menu_label("_Open Texture Pack...")
            proc.set_documentation("Open a Studio texture pack", "One layer per material, named by its ID", name)
            proc.add_enum_argument("run-mode", "Run mode", "", Gimp.RunMode, Gimp.RunMode.INTERACTIVE,
                                   GObject.ParamFlags.READWRITE)
            # Text, not a choice: GIMP stores choices at startup and would not know packs added later.
            proc.add_string_argument("pack", "_Pack", "Materials cut from one scan", "", GObject.ParamFlags.READWRITE)
            proc.add_image_return_value("image", "Image", "The pack", False, GObject.ParamFlags.READWRITE)
        else:
            proc = Gimp.ImageProcedure.new(self, name, Gimp.PDBProcType.PLUGIN, self.run_send, None)
            proc.set_image_types("*")
            proc.set_sensitivity_mask(Gimp.ProcedureSensitivityMask.ALWAYS)
            proc.set_menu_label("_Send to Studio")
            proc.set_documentation("Send changed layers to the Studio",
                                   "Each layer named by a material ID replaces that material's picture", name)
        proc.set_attribution("Rust Engine", "Rust Engine", "2026")
        proc.add_menu_path("<Image>/Filters/Rust Engine")
        return proc

    def fail(self, proc, error):
        return proc.new_return_values(Gimp.PDBStatusType.EXECUTION_ERROR, GLib.Error(str(error)))

    def run_open(self, proc, config, _data):
        Gegl.init(None)
        ask = config.get_property("run-mode") == Gimp.RunMode.INTERACTIVE
        try:
            pack = choose_pack(proc.get_name()) if ask else config.get_property("pack")
            if pack is None:
                return proc.new_return_values(Gimp.PDBStatusType.CANCEL, GLib.Error())
            image = open_pack(pack)
        except (OSError, ValueError, GLib.Error) as err:
            return self.fail(proc, err)
        if ask:
            Gimp.Display.new(image)
        result = proc.new_return_values(Gimp.PDBStatusType.SUCCESS, GLib.Error())
        result.remove(1)
        result.insert(1, GObject.Value(Gimp.Image, image))
        return result

    def run_send(self, proc, _mode, image, _drawables, _config, _data):
        Gegl.init(None)
        try:
            sent = send(image)
        except (OSError, ValueError, GLib.Error) as err:
            return self.fail(proc, err)
        Gimp.message(f"Sent to the Studio: {', '.join(sent)}" if sent else
                     "Nothing to send. Name a layer after a material ID, or change one first.")
        return proc.new_return_values(Gimp.PDBStatusType.SUCCESS, GLib.Error())


Gimp.main(RustEngineMaterials.__gtype__, sys.argv)
