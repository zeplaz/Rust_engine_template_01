from rust_engine_mcp import art_request

from test_study_equipment import lab  # noqa: F401


def test_submit_claim_handoff_any_status(tmp_path, monkeypatch):
    monkeypatch.setattr(art_request, "requests_root", lambda: tmp_path)
    row = art_request.submit(
        title="Street lamp styles",
        kind="new_lamp",
        why="Washed-out roads need missing posts and a Studio preview.",
        role="agent",
        name="lamp-pass",
        request_id="art_lamp_test",
    )
    assert row["status"] == "queued"
    claimed = art_request.claim("art_lamp_test", "artist")
    assert claimed["status"] == "claimed"
    handed = art_request.handoff(
        "art_lamp_test",
        note="Preview states wired; pickup the motorway style.",
        claimed_by="next-agent",
        resume="Studio Street lamps · motorway · washed_out",
        status="in_studio",
    )
    assert handed["status"] == "in_studio"
    assert handed["claimed_by"] == "next-agent"
    assert "motorway" in handed["resume"]
    closed = art_request.set_status("art_lamp_test", "closed")
    assert closed["status"] == "closed"
    assert art_request.list_requests() == []
    assert art_request.list_requests(include_closed=True)[0]["request_id"] == "art_lamp_test"


def test_handoff_keeps_status_when_omitted(tmp_path, monkeypatch):
    monkeypatch.setattr(art_request, "requests_root", lambda: tmp_path)
    art_request.submit(title="Barn", kind="new_building", why="Need a yard barn.", role="debugger", request_id="art_barn")
    art_request.claim("art_barn", "human")
    row = art_request.handoff("art_barn", note="Footprint done; lighting left.")
    assert row["status"] == "claimed"
    assert row["handoff_note"].startswith("Footprint")


def test_library_buttons_claim_hand_over_and_close(tmp_path, monkeypatch, lab):  # noqa: F811
    """The shipped request is listed, and each Library button writes the request it sits beside."""
    import json
    import shutil
    from tkinter import simpledialog

    seed = art_request.requests_root() / "art_street_lamp_styles.json"
    shutil.copy(seed, tmp_path / seed.name)
    monkeypatch.setattr(art_request, "requests_root", lambda: tmp_path)
    monkeypatch.setattr(simpledialog, "askstring", lambda title, prompt, **_k: "arms next" if "pick up" in prompt else "")
    saved = lambda: json.loads((tmp_path / seed.name).read_text(encoding="utf-8"))
    title = saved()["title"]

    def widgets(root):
        yield root
        for child in root.winfo_children():
            yield from widgets(child)

    def press(text):
        lab.library()
        lab.update()
        shown = [w for w in widgets(lab.page) if "text" in w.keys()]
        assert any(title in str(w.cget("text")) for w in shown)
        next(w for w in shown if w.cget("text") == text and w.winfo_class() == "Button").invoke()
        assert not lab.errors

    press("Claim")
    assert saved()["claimed_by"] == "studio"
    press("Handoff")
    assert "arms next" in json.dumps(saved())
    press("Close")
    assert saved()["status"] == "closed"
