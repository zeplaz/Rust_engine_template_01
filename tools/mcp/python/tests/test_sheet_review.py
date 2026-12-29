"""STU-REVIEW: the "New art" window, pressed through its real buttons against a copy of the game's files."""

import hashlib
import json
import shutil
import time

import pytest

tk = pytest.importorskip("tkinter")

from art_pipeline_suite import sheet_review_window as window_module  # noqa: E402
from rust_engine_mcp import sheet_review as sr  # noqa: E402
from rust_engine_mcp import vehicle_document as vd  # noqa: E402
from rust_engine_mcp import vehicle_sheets as vs  # noqa: E402
from rust_engine_mcp.paths import repo_root  # noqa: E402


@pytest.fixture(scope="module")
def drawn(tmp_path_factory):
    """One staging folder of real bakes: a truck the game can take, a machine it cannot, and a trial."""
    staged = tmp_path_factory.mktemp("drawn")
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(vs, "staging", lambda: staged)
        vs.bake("ural_01")
        vs.bake("grader_01")
        trial = staged / "grader_01_blade"
        trial.mkdir()
        shutil.copyfile(vd.grammar_dir() / "grader_01.ron", trial / "grader_01.ron")
        vs.bake("grader_01", "blade")
    return staged


@pytest.fixture
def game(drawn, tmp_path, monkeypatch):
    """Copies of the staging folder and of every game file the review reads or writes."""
    staged, root = tmp_path / "staged", tmp_path / "game"
    shutil.copytree(drawn, staged)
    monkeypatch.setattr(vs, "staging", lambda: staged)
    configs = root / "assets/configs/vehicles"
    (configs / "grammar").mkdir(parents=True)
    shutil.copyfile(repo_root() / vs.CATALOG, root / vs.CATALOG)
    shutil.copyfile(repo_root() / vs.SPEC, root / vs.SPEC)
    for family in ("ural_01", "grader_01", "civ_truck_01"):
        shutil.copyfile(vd.grammar_dir() / f"{family}.ron", configs / "grammar" / f"{family}.ron")
    for family in ("ural_01", "civ_truck_01"):
        shutil.copytree(repo_root() / "assets/textures/vehicles" / family, root / "assets/textures/vehicles" / family)
    return root


@pytest.fixture
def studio():
    try:
        root = tk.Tk()
    except tk.TclError as error:
        pytest.skip(f"Tk unavailable: {error}")
    root.geometry("1264x660+0+0")
    errors = []
    root.report_callback_exception = lambda _type, value, _trace: errors.append(value)
    root.update()
    try:
        yield root
        assert not errors, errors
    finally:
        root.destroy()


def pump(window):
    deadline = time.perf_counter() + 20
    window.update()
    while window.winfo_exists() and window.busy:
        assert time.perf_counter() < deadline
        time.sleep(.005)
        window.update()


def open_window(studio, game):
    button = window_module.new_art_button(studio, lambda p, t, a: tk.Button(p, text=t, command=a), root=game)
    button.pack()
    studio.update()
    button.invoke()
    window = studio._sheet_review
    pump(window)
    return window, button


def files(*roots):
    return {str(p): p.read_bytes() for root in roots for p in root.rglob("*") if p.is_file()}


def choose(window, family):
    """Walk to a vehicle with the Next and Previous buttons."""
    for button in (window.previous, window.next):
        for _ in range(len(window.items) + 1):
            if window.item.family == family:
                pump(window)
                return
            button.invoke()
    raise AssertionError(family)


def shown(button):
    return bool(button.winfo_manager())


def test_open_lists_waiting_art_and_next_and_arrows_move(studio, game):
    before = files(game, vs.staging())
    window, button = open_window(studio, game)
    assert button.cget("text") == "New art (2 waiting)"
    assert [i.family for i in window.items] == ["grader_01", "ural_01"]
    assert window.item.family == "grader_01" and window.state.cget("text") == "Waiting"
    assert [v.trial for v in window.item.versions] == ["", "blade"]
    assert window.photos, "pictures were drawn"
    window.next.invoke()
    pump(window)
    assert window.item.family == "ural_01"
    window.previous.invoke()
    assert window.item.family == "grader_01"
    window.items_box.focus_force()
    window.update()
    window.items_box.event_generate("<Down>")
    assert window.item.family == "ural_01"
    window.items_box.event_generate("<Up>")
    assert window.item.family == "grader_01"
    for variable in (window.light, window.load, window.ground):
        variable.set(dict(midday="night", empty="full", dark="light")[variable.get()])
    window.show()
    pump(window)
    assert window.photos and "no loaded picture" in window.load_note.cget("text")
    window.note.focus_force()
    window.update()
    window.note.event_generate("<Down>")
    assert window.item.family == "grader_01", "arrows in the note move the text cursor only"
    assert files(game, vs.staging()) == before, "looking writes nothing"
    window.note.event_generate("<Escape>")
    studio.update()
    assert not window.winfo_exists()


def test_accept_says_what_changes_installs_and_undo_restores_every_byte(studio, game):
    before = files(game, vs.staging())
    window, button = open_window(studio, game)
    choose(window, "ural_01")
    window.accept_button.invoke()
    said = window.info.get("1.0", "end")
    assert "Accept will change the game" in said and "assets/textures/vehicles/ural_01" in said
    assert shown(window.confirm_button) and not shown(window.accept_button)
    assert files(game, vs.staging()) == before, "nothing is written before the second press"
    window.cancel_button.invoke()
    window.accept_button.invoke()
    window.confirm_button.invoke()
    pump(window)
    assert "is in the game" in window.said.cget("text")
    assert window.item.family == "grader_01", "moved on to the next waiting one"
    assert {i.family: i.state for i in window.items}["ural_01"] == sr.IN_GAME
    assert button.cget("text") == "New art (1 waiting)"
    changed = {path for path, content in files(game, vs.staging()).items() if before.get(path) != content}
    assert any(path.endswith("vehicle_atlas_catalog.ron") for path in changed)
    window.undo_button.invoke()
    pump(window)
    assert files(game, vs.staging()) == before
    assert window.item.family == "ural_01" and window.state.cget("text") == "Waiting"
    assert button.cget("text") == "New art (2 waiting)"


def test_undo_survives_closing_and_refuses_when_the_game_files_moved_on(studio, game):
    window, button = open_window(studio, game)
    choose(window, "ural_01")
    window.accept_button.invoke()
    window.confirm_button.invoke()
    window.destroy()
    button.invoke()
    window = studio._sheet_review
    pump(window)
    catalog = game / vs.CATALOG
    catalog.write_bytes(catalog.read_bytes() + b"// someone else\n")
    before = files(game, vs.staging())
    window.undo_button.invoke()
    pump(window)
    assert "nothing was undone" in window.said.cget("text")
    assert files(game, vs.staging()) == before


@pytest.mark.parametrize("version, needed", [("grader_01", "cannot show the grader"),
                                             ("grader_01_blade", "trial shape")])
def test_accepting_what_cannot_be_installed_records_it_and_says_what_is_missing(version, needed, studio, game):
    before = files(game)
    window, _button = open_window(studio, game)
    choose(window, "grader_01")
    toggles = window.versions.winfo_children()[0].winfo_children()
    next(t for t in toggles if str(t.cget("value")) == version).invoke()
    assert needed in window.info.get("1.0", "end")
    window.accept_button.invoke()
    pump(window)
    assert "the game is unchanged" in window.said.cget("text") and needed in window.said.cget("text")
    assert files(game) == before
    assert {i.family: i.state for i in window.items}["grader_01"] == sr.ACCEPTED
    assert window.item.family == "ural_01"
    assert sr.decisions()[version]["decision"] == "accept"
    choose(window, "grader_01")
    assert window.state.cget("text") == "Accepted, not in the game yet"
    window.reject_button.invoke()  # a decision can be changed
    assert sr.decisions()[version]["decision"] == "reject"


def test_reject_keeps_the_pictures_records_the_note_and_a_redraw_waits_again(studio, game):
    before = files(game, vs.staging())
    window, _button = open_window(studio, game)
    choose(window, "ural_01")
    window.note.insert("1.0", "too plain")
    window.reject_button.invoke()
    pump(window)
    after = files(game, vs.staging())
    record = vs.staging() / sr.DECISIONS
    assert {k: v for k, v in after.items() if k != str(record)} == before
    assert sr.decisions()["ural_01"]["note"] == "too plain"
    assert set(json.loads(record.read_text(encoding="utf-8"))["decisions"]["ural_01"]) == {"decision", "note", "sheets"}
    choose(window, "ural_01")
    assert window.state.cget("text") == "Rejected" and window.note.get("1.0", "end").strip() == "too plain"

    folder = vs.staging() / "ural_01"
    meta = json.loads((folder / "atlas_meta.json").read_text(encoding="utf-8"))
    picture = folder / meta["sheets"][0]["file"]
    picture.write_bytes(picture.read_bytes() + b"redrawn")
    meta["sheets"][0]["sha256"] = hashlib.sha256(picture.read_bytes()).hexdigest()
    (folder / "atlas_meta.json").write_text(json.dumps(meta), encoding="utf-8")
    assert {i.family: i.state for i in sr.scan(game)[0]}["ural_01"] == sr.WAITING


def test_a_changed_shape_is_out_of_date_and_cannot_be_accepted(studio, game):
    shape = game / "assets/configs/vehicles/grammar/ural_01.ron"
    shape.write_bytes(shape.read_bytes() + b"\n")
    window, _button = open_window(studio, game)
    choose(window, "ural_01")
    assert window.state.cget("text") == "Out of date"
    assert str(window.accept_button.cget("state")) == "disabled"
    assert "Draw the sheets again" in window.info.get("1.0", "end")
    before = files(game, vs.staging())
    window.accept_button.invoke()
    assert files(game, vs.staging()) == before


def test_bad_folders_are_named_with_a_reason_and_never_break_the_window(studio, game):
    staged = vs.staging()
    for name, content in (("notes", None), ("old_draft", '{"frames": []}'), ("broken", "{")):
        (staged / name).mkdir()
        if content:
            (staged / name / "atlas_meta.json").write_text(content, encoding="utf-8")
    (staged / "ural_01" / "tile_map_ural_01_empty_night.png").unlink()
    window, _button = open_window(studio, game)
    assert [i.family for i in window.items] == ["grader_01"]
    assert {name for name, _reason in window.skipped} == {"notes", "old_draft", "broken", "ural_01"}
    text = window.left_out.cget("text")
    assert "Not shown" in text and "no description file" in text


def test_it_opens_quickly_fits_the_screen_and_takes_larger_text(studio, game):
    before = studio.tk.call("tk", "scaling")
    studio.tk.call("tk", "scaling", float(before) * 1.5)
    try:
        start = time.perf_counter()
        window_module.open_review(studio, root=game)
        window = studio._sheet_review
        window.update()
        assert time.perf_counter() - start < .5
        pump(window)
        assert window.winfo_width() <= 1264 and window.winfo_height() <= 640
        for button in (window.accept_button, window.reject_button, window.undo_button, window.next):
            assert button.winfo_viewable() and button.winfo_height() >= button.winfo_reqheight()
            assert button.winfo_rooty() + button.winfo_height() <= window.winfo_rooty() + window.winfo_height()
    finally:
        studio.tk.call("tk", "scaling", before)


def test_game_size_pairs_come_first_and_f_flips_them_in_place(studio, game):
    theme = window_module.theme
    window, _button = open_window(studio, game)
    choose(window, "ural_01")
    assert window.zoom.get() == "game"
    title = lambda: window.canvas.itemcget(window.canvas.find_withtag("title")[0], "text")
    assert title().startswith("New  |  In the game now") and "game size" in title()
    assert window.all_seen() and window.accept_button.cget("bg") == theme.COLOR_ACCENT
    pairs = len(window.photos)
    window.items_box.focus_force()
    window.update()
    window.items_box.event_generate("<f>")
    assert window.flip == "new" and title().startswith("New  ·") and len(window.photos) == pairs - 8
    window.items_box.event_generate("<f>")
    assert window.flip == "now" and title().startswith("In the game now")
    window.note.focus_force()
    window.update()
    window.note.event_generate("<f>")
    assert window.flip == "now", "typing a note does not flip"
    window.zoom.set("large")
    window.draw()
    assert "larger" in title()
    window.seen.clear()
    window.light_accept()
    assert window.accept_button.cget("bg") == theme.COLOR_SELECT_BG, "not highlighted before every direction"
    window.destroy()
