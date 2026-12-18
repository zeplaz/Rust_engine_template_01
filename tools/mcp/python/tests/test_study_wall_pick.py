from rust_engine_mcp.design_study import DraftView, Study
from rust_engine_mcp.study_wall_finish import faces
from rust_engine_mcp.study_wall_pick import EDGES, NORMALS, draft_wall_at
from rust_engine_mcp.design_study import view_xy


def test_projected_visible_wall_centres_are_pickable(monkeypatch):
    import rust_engine_mcp.study_wall_pick as picking
    study = Study()
    for turns in range(4):
        view = DraftView(320, 260, 12, turns, study.width, study.depth)
        for key in faces(study):
            x, y, z, side = key
            nx, ny = view_xy(*NORMALS[side], turns)
            if nx + ny <= 0:
                continue
            a, b = EDGES[side]
            monkeypatch.setattr(picking, "faces", lambda _study, k=key: {k: False})
            px, py = view.project(x+(a[0]+b[0])/2, y+(a[1]+b[1])/2, z+.5)
            assert draft_wall_at(study, view, px, py) == key
