from rust_engine_mcp import art_request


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
