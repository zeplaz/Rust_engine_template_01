"""Study mesh contracts shared between the Studio canvas and Blender."""
import pytest

from rust_engine_mcp.study_geometry import (
    DOOR_STYLES, bays, emission_scale, entrance_sides, openings, resolved_features, study_quads,
)

RULES = dict(surface={"seed": 42}, detail_seed=17, density=30, power="Powered",
             facade="Loft", sky="Night", occupancy=60)
HEIGHTS = {(x,y): 2 for x in range(4) for y in range(3)}
COLUMNS = [dict(x=x,y=y,floors=h) for (x,y),h in HEIGHTS.items()]


def test_painted_details_survive_seed_changes():
    features = [(0,0,"Vent"),(2,0,"Lamp"),(2,1,"Clear")]
    recipes = [dict(RULES,features=features,density=100,detail_seed=i) for i in (0,1)]
    a,b = [resolved_features(HEIGHTS,r) for r in recipes]
    assert a != b
    assert a == resolved_features(dict(reversed(list(HEIGHTS.items()))),recipes[0])
    for plan in (a,b):
        assert plan[0,0] == "Vent"
        assert plan[2,0] == "Lamp"
        assert (2,1) not in plan


def test_painted_entrances_face_exposed_ground_and_keep_street_access():
    rules = dict(RULES,features=[(0,1,"Door"),(3,1,"Door"),(2,0,"Door"),(1,1,"Door")])
    entries = entrance_sides(HEIGHTS,rules)
    assert entries == {(0,1):2,(3,1):0,(2,0):3,(0,2):1}
    assert {(x,y,z,side) for x,y,z,side,door,_ in bays(HEIGHTS,rules) if door} == {
        (x,y,0,side) for (x,y),side in entries.items()}
    assert len({repr(openings("Loft",True,s)) for s in DOOR_STYLES}) == 8
    assert len({repr(list(study_quads(COLUMNS,dict(rules,door=s)))) for s in DOOR_STYLES}) == 8


def test_power_only_changes_emission():
    rules = dict(RULES,features=[(2,0,"Lamp")])
    reference = list(study_quads(COLUMNS,rules))
    assert {index for index,_ in reference} == set(range(6))
    for sky,power,expected in (("Night","Powered",1),("Dusk","Brownout",.35),
                               ("Night","Off",0),("Day","Powered",0)):
        settings = dict(rules,sky=sky,power=power)
        assert emission_scale(settings) == expected
        assert any(row[-1] for row in bays(HEIGHTS,settings)) == bool(expected)
        assert list(study_quads(COLUMNS,settings)) == reference


@pytest.mark.parametrize("kind",["Vent","Smokestack","Tank","Transformer","AC","Lamp"])
def test_prop_adds_geometry(kind):
    base = dict(RULES,density=0)
    props = list(study_quads(COLUMNS,dict(base,features=[(0,0,kind)])))
    assert len(props) > len(list(study_quads(COLUMNS,base)))
    assert all(len(set(points)) == 4 for _,points in props)


def test_max_grid_support_and_bounds():
    grid = [dict(x=x,y=y,floors=1) for x in range(24) for y in range(24)]
    assert len(list(study_quads(grid,RULES))) > 576
    with pytest.raises(ValueError):
        list(study_quads([dict(x=24,y=0,floors=1)],RULES))
