"""STU-NAV: the older windows open beside their control, stay on screen, close on Esc and give the keyboard back."""

from types import SimpleNamespace

import pytest

from art_pipeline_suite import studio_shell
from art_pipeline_suite.design_lab import BG, CHANNELS, SURFACES, button

from test_study_equipment import lab, settle  # noqa: F401  (lab is a fixture)


@pytest.fixture
def shown(lab):
    root = lab.winfo_toplevel()
    root.geometry("1280x720+40+40")
    root.deiconify()
    settle(lab)
    lab.select("Building", "Plan")
    settle(lab)
    home = lab.links_button
    home.focus_force()
    root.update()
    return SimpleNamespace(lab=lab, root=root, home=home)


def pump(root):
    for _ in range(3):
        root.update()


def check(shown, win, control):
    """On screen, beside (not over) its control; Esc closes it and the keyboard is back where it was."""
    root = shown.root
    win.deiconify()
    pump(root)
    x, y, w, h = win.winfo_rootx(), win.winfo_rooty(), win.winfo_width(), win.winfo_height()
    assert w > 100 and h > 50
    assert x >= 0 and y >= 0 and x < win.winfo_screenwidth() - 100 and y < win.winfo_screenheight() - 100
    cx, cy = control.winfo_rootx(), control.winfo_rooty()
    room = cy + control.winfo_height() + h < win.winfo_screenheight() - 80
    if room:
        assert y >= cy + control.winfo_height() and x <= cx + control.winfo_width()
    focus = shown.lab.focus_get()
    assert focus is not None and str(focus).startswith(str(win)), focus
    focus.event_generate("<Escape>")
    pump(root)
    assert not win.winfo_exists() or not win.winfo_viewable()
    assert shown.lab.focus_get() is shown.home


def test_publish_choices(shown, monkeypatch):
    opened = []

    def wait(win):
        opened.append(win)
        for item in win.winfo_children():
            if item.winfo_class() == "Label":  # Light theme once left the question unreadable.
                assert item.cget("bg") == win.cget("bg") == BG
        check(shown, win, shown.home)

    monkeypatch.setattr(shown.lab, "wait_window", wait)
    assert shown.lab.ask_publish_mode() is None and len(opened) == 1


def test_equipment_library_and_wall_study(shown):
    from art_pipeline_suite.equipment_library import open_library
    from art_pipeline_suite.study_material_editor import open_editor

    check(shown, open_library(shown.lab), shown.home)
    open_editor(shown.lab, SURFACES, CHANNELS)
    check(shown, shown.lab.material_editor, shown.home)


def test_capture_review_and_shape_editor(shown, tmp_path):
    from PIL import Image

    from art_pipeline_suite.game_capture_review import open_capture_review
    from art_pipeline_suite.shape_library import open_shape_editor

    Image.new("RGB", (64, 64)).save(tmp_path / "shot.png")
    check(shown, open_capture_review(shown.lab, [{"label": "Day", "capture": str(tmp_path / "shot.png")}]),
          shown.home)
    shown.home.focus_force()
    check(shown, open_shape_editor(shown.lab, shown.lab.draft, lambda *_: None), shown.home)


def test_blender_preview_hides_and_returns_the_keyboard(shown, monkeypatch):
    from art_pipeline_suite.blender_preview import BlenderPreview

    preview = BlenderPreview(shown.lab)
    monkeypatch.setattr(preview, "render", lambda: None)
    preview.show()
    preview.deiconify()
    preview.button.focus_force()
    check(shown, preview, shown.home)
    assert preview.winfo_exists()


def test_the_pressed_control_is_the_one_asked_beside(shown):
    """A mouse press does not move the keyboard, so the window goes to the button and focus stays home."""
    other = button(shown.lab, "Ask", lambda: None)
    other.place(x=300, y=200)
    pump(shown.root)
    other.event_generate("<ButtonPress-1>", x=2, y=2)
    other.event_generate("<ButtonRelease-1>", x=-5, y=-5)
    win = studio_shell.tk.Toplevel(shown.lab)
    studio_shell.tk.Label(win, text="Question", width=20, height=4).pack()
    studio_shell.follow_popup_rules(win, focus=win)
    check(shown, win, other)


def test_window_box_never_covers_the_control_when_it_can_go_beside():
    screen = (0, 0, 1280, 700)
    assert studio_shell.window_box((100, 300, 80, 30), (400, 600), screen) == (180, 100)
    assert studio_shell.window_box((1100, 300, 80, 30), (400, 600), screen) == (700, 100)
    assert studio_shell.window_box((100, 50, 80, 30), (400, 300), screen) == (100, 80)


def test_a_short_window_keeps_the_plan_and_draft_visible(shown):
    """STU-FLOW: at large text the notes under the preview once squeezed both views to nothing."""
    lab, root = shown.lab, shown.root
    lab.editor()
    lab.select("Building", "Plan")
    root.geometry("1280x640+40+40")
    pump(root)
    settle(lab)
    pump(root)
    assert not lab.state_note.winfo_ismapped() and not lab.trace_label.winfo_ismapped()
    assert lab.stage_area.winfo_height() >= 150
    root.geometry("1280x900+40+40")
    pump(root)
    settle(lab)
    pump(root)
    assert lab.state_note.winfo_ismapped() and lab.trace_label.winfo_ismapped()


def test_role_picker_shows_names_and_the_plan_key_does_not_overlap(shown):
    lab, root = shown.lab, shown.root
    lab.editor()
    lab.select("Building", "Role & Game Link")
    settle(lab)
    values = lab.role_picker.cget("values")[1:]
    assert any(" " in value for value in values)  # Names, not ids such as industrial_fuel_refinery.
    assert len(set(values)) == len(values)

    before = root.tk.call("tk", "scaling")
    try:
        root.tk.call("tk", "scaling", float(before) * 1.5)
        lab.select("Building", "Lighting")
        root.geometry("1280x900+40+40")
        pump(root)
        settle(lab)
        lab.plan.legend(360, 40, {"Door", "Equipment", "Clear", "Light"}, set(), True)
        words = [lab.plan.bbox(i) for i in lab.plan.find_withtag("legend") if lab.plan.type(i) == "text"]
        assert len(words) > 4
        for n, a in enumerate(words):
            for b in words[n + 1:]:
                assert a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] + 2 or b[3] <= a[1] + 2, (a, b)
    finally:
        root.tk.call("tk", "scaling", before)
