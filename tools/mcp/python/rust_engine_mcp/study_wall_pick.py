"""Hit-test exposed wall faces in a projected Studio draft."""
from .design_study import view_xy
from .study_wall_finish import faces

EDGES = (((1, 0), (1, 1)), ((1, 1), (0, 1)),
         ((0, 1), (0, 0)), ((0, 0), (1, 0)))
NORMALS = ((1, 0), (0, 1), (-1, 0), (0, -1))


def draft_wall_at(study, view, px, py):
    """Return the visible face under a frame pixel, or None."""
    hits = []
    for key in faces(study):
        x, y, z, side = key
        nx, ny = view_xy(*NORMALS[side], view.turns)
        if nx + ny <= 0:
            continue
        a, b = EDGES[side]
        points = [view.project(x+i, y+j, h) for (i,j), h in
                  ((a,z), (b,z), (b,z+1), (a,z+1))]
        cross = [(points[(i+1)%4][0]-u)*(py-v) -
                 (points[(i+1)%4][1]-v)*(px-u)
                 for i, (u,v) in enumerate(points)]
        if all(c >= -1e-6 for c in cross) or all(c <= 1e-6 for c in cross):
            hits.append((sum(view_xy(x, y, view.turns)), z, key))
    return max(hits)[2] if hits else None
