//! Lays the lamps of the roads in view: the player's own, the single ones of the rule
//! ([`RoadLampPlan`]), then the rows along the streets. A row gives way to the others, and no lamp
//! of the rule comes back where the player took one away.
use super::*;
use crate::infrastructure::road_lamps::{road_lamp_rules, KeyPlace, RoadLampCoverage, RoadLampPlan, SAME_SPOT_TILES};

/// From the road's edge to the foot of a lamp (tiles).
pub(super) const KERB_TILES: f32 = 0.08;
/// Number of a lamp that is not in a row. Even: it stays lit on a damaged road.
pub(super) const SINGLE_LAMP: u16 = u16::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LampPlace {
    /// Its stretch, in the corridor rows.
    pub row: usize,
    /// On the middle of the road.
    pub at: Vec2,
    pub index: u16,
    /// Where it stands; `None` is the left edge of the road.
    pub foot: Option<Vec2>,
    pub key: Option<KeyPlace>,
}

/// Corridor rows by the tiles they run over.
struct RowsByTile<'a> {
    rows: &'a [StreetLampCorridor],
    tiles: HashMap<IVec2, Vec<usize>>,
}

impl<'a> RowsByTile<'a> {
    fn of(rows: &'a [StreetLampCorridor]) -> Self {
        let mut tiles: HashMap<IVec2, Vec<usize>> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            let steps = (row.seg.a.distance(row.seg.b) * 2.0).ceil().max(1.0) as u32;
            for k in 0..=steps {
                let on = tiles.entry(row.seg.a.lerp(row.seg.b, k as f32 / steps as f32).floor().as_ivec2()).or_default();
                if on.last() != Some(&i) {
                    on.push(i);
                }
            }
        }
        Self { rows, tiles }
    }

    /// The road at `p`, the widest where several meet, and the point on its middle.
    fn find(&self, p: Vec2, on_deck: bool) -> Option<(usize, Vec2)> {
        let tile = p.floor().as_ivec2();
        let around = (-1..=1).flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y)));
        around
            .filter_map(|d| self.tiles.get(&(tile + d)))
            .flatten()
            .filter_map(|&i| {
                let seg = &self.rows[i].seg;
                let d = seg.b - seg.a;
                let on = seg.a + d * ((p - seg.a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let off = on.distance(p);
                (off <= 0.5 && (!on_deck || seg.deck.is_some())).then_some(((off * 10.0).round() as i32, seg.half_width, i, on))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)))
            .map(|(_, _, i, on)| (i, on))
    }
}

fn spots(points: impl Iterator<Item = Vec2>) -> GridFeedIndex {
    let mut out = GridFeedIndex::default();
    points.for_each(|p| out.push(p, FeedSupply::Live));
    out
}

fn near(spots: &GridFeedIndex, p: Vec2, tiles: f32) -> bool {
    spots.nearest(p).is_some_and(|(metres, _)| metres < tiles * TILE_METRES_GAMEPLAY - 1e-3)
}

/// Foot of a lamp at `at` on the middle of its road.
pub(crate) fn lamp_foot(seg: &RoadSurfaceSeg, at: Vec2, right: bool) -> Vec2 {
    let left = (seg.b - seg.a).normalize_or_zero().perp();
    let side = if right { -left } else { left };
    at + side * (seg.half_width + KERB_TILES)
}

/// How the lamps of a stretch stand and burn.
pub(super) fn lamp_run(
    corridor: &StreetLampCorridor,
    paint: &StreetLampPaintBook,
    styles: &StreetLampStyleBook,
    own_spacing_m: Option<f32>,
) -> LampRun {
    let paint = paint.by_edge.get(&corridor.edge);
    let style = styles.style(paint.and_then(|p| p.style.as_deref()).unwrap_or(""), corridor.seg.tier);
    LampRun {
        spacing: spacing_tiles(&style, paint, own_spacing_m),
        colour: style.colour,
        on_from_night: paint.and_then(|p| p.on_from_night).unwrap_or(style.on_from_night),
        hours: paint.and_then(|p| p.hours),
    }
}

/// What lamps are laid from, besides the players' choices.
pub(crate) struct LampBooks<'a> {
    pub plan: &'a RoadLampPlan,
    pub styles: &'a StreetLampStyleBook,
    pub residual: Option<&'a StreetLampResidualBook>,
    pub own_spacing_m: Option<f32>,
}

/// A lamp as it stands, for the lamp tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LampSpot {
    /// Its stretch, in the corridor rows.
    pub row: usize,
    /// On the middle of the road.
    pub at: Vec2,
    pub foot: Vec2,
    /// Right of the road as it was laid.
    pub right: bool,
    /// Radius of its light on the ground (tiles).
    pub pool_r: f32,
}

/// The lamps the view draws for these choices.
pub(crate) fn lamp_spots(rows: &[StreetLampCorridor], paint: &StreetLampPaintBook, books: LampBooks) -> Vec<LampSpot> {
    let places = lay_lamps(rows, paint, books.plan, |c| lamp_run(c, paint, books.styles, books.own_spacing_m));
    places
        .into_iter()
        .filter_map(|place| {
            let corridor = &rows[place.row];
            let seg = &corridor.seg;
            let own = paint.by_edge.get(&corridor.edge);
            let burnt = books.residual.is_some_and(|r| r.burnt.get(&corridor.edge) == Some(&true));
            if !fixture_for_lamp(corridor, own, burnt, place.index).drawn() {
                return None;
            }
            let style = books.styles.style(lamp_style_id(own.and_then(|p| p.style.as_deref()), seg.tier, place.key), seg.tier);
            let foot = place.foot.unwrap_or_else(|| lamp_foot(seg, place.at, false));
            let pool_r = style.kind.map_or(LampSize::Normal.measures().pool_r, |k| k.size.measures().pool_r * k.reach);
            let right = (seg.b - seg.a).perp().dot(foot - place.at) < 0.0;
            Some(LampSpot { row: place.row, at: place.at, foot, right, pool_r })
        })
        .collect()
}

pub(super) fn lay_lamps(
    rows: &[StreetLampCorridor],
    paint: &StreetLampPaintBook,
    plan: &RoadLampPlan,
    run_of: impl Fn(&StreetLampCorridor) -> LampRun,
) -> Vec<LampPlace> {
    let rules = road_lamp_rules();
    let roads = RowsByTile::of(rows);
    let coverage = |row: usize| paint.by_edge.get(&rows[row].edge).and_then(|p| p.coverage);
    let hand = spots(paint.hand.iter().map(|l| l.place()));
    let cleared = spots(paint.cleared.iter().copied());
    let free = |at: Vec2, reach: f32| !near(&cleared, at, reach) && !near(&hand, at, SAME_SPOT_TILES);
    let mut out = Vec::new();
    for lamp in &paint.hand {
        if let Some((row, at)) = roads.find(lamp.place(), false) {
            let foot = Some(lamp_foot(&rows[row].seg, at, lamp.right));
            out.push(LampPlace { row, at, index: SINGLE_LAMP, foot, key: None });
        }
    }
    let mut keys = GridFeedIndex::default();
    for key in &plan.keys {
        let bridge = key.place == KeyPlace::Bridge;
        let Some((row, _)) = roads.find(key.at, bridge) else {
            continue;
        };
        let half_width = rows[row].seg.half_width;
        // Along a lit street a drive needs no lamp of its own.
        let wanted = match (key.place, coverage(row)) {
            (KeyPlace::Drive, None) => !plan.in_town(key.at),
            (KeyPlace::Drive, Some(RoadLampCoverage::Full)) => false,
            _ => !key.wide_only || half_width * 2.0 * TILE_METRES_GAMEPLAY > rules.wide_road_m,
        };
        let gap = if bridge { rules.bridge_spacing_m / TILE_METRES_GAMEPLAY } else { run_of(&rows[row]).spacing };
        if !wanted || !free(key.at, gap * 0.5) {
            continue;
        }
        keys.push(key.at, FeedSupply::Live);
        // A bridge lamp stands on the edge of the deck.
        let foot = key.at + key.out * (half_width + if bridge { 0.0 } else { KERB_TILES });
        out.push(LampPlace { row, at: key.at, index: SINGLE_LAMP, foot: Some(foot), key: Some(key.place) });
    }
    for (row, at, index, town) in place_road_lamps(rows, &run_of, |p| plan.in_town(p), rules.street_gap_m) {
        let wanted = coverage(row).map_or(town, |c| c == RoadLampCoverage::Full);
        let half_gap = run_of(&rows[row]).spacing * 0.5;
        if wanted && !near(&keys, at, half_gap) && free(at, half_gap) {
            out.push(LampPlace { row, at, index, foot: None, key: None });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::road_lamps::{HandLamp, KeyLamp, StreetLampRunPaint};

    /// A paved road along y 0.5 from x 0 to 32 (512 m).
    fn road() -> Vec<StreetLampCorridor> {
        let seg = RoadSurfaceSeg {
            a: Vec2::new(0.0, 0.5),
            b: Vec2::new(32.0, 0.5),
            half_width: 0.2,
            deck: None,
            lit: true,
            tier: RoadTier::Paved,
            tile_a: IVec2::ZERO,
            tile_b: IVec2::new(32, 0),
            fallen: false,
        };
        vec![StreetLampCorridor { seg, edge: 7, damage: 0.0, washed_out: false, flooded: false, blocked: false }]
    }

    /// Lamps every two tiles, at 1, 3, 5 ...
    fn lay(paint: &StreetLampPaintBook, plan: &RoadLampPlan) -> Vec<LampPlace> {
        let run = |_: &StreetLampCorridor| LampRun { spacing: 2.0, colour: LAMP_WARM, on_from_night: 0.5, hours: None };
        lay_lamps(&road(), paint, plan, run)
    }

    fn painted(coverage: RoadLampCoverage) -> StreetLampPaintBook {
        let mut paint = StreetLampPaintBook::default();
        paint.by_edge.insert(7, StreetLampRunPaint { coverage: Some(coverage), ..default() });
        paint
    }

    fn drive(x: f32) -> KeyLamp {
        KeyLamp { at: Vec2::new(x, 0.5), place: KeyPlace::Drive, out: Vec2::NEG_Y, wide_only: false }
    }

    #[test]
    fn a_country_road_has_one_lamp_at_the_drive_until_the_player_wants_all() {
        let plan = RoadLampPlan { keys: vec![drive(9.0)], ..default() };
        let lamps = lay(&StreetLampPaintBook::default(), &plan);
        assert_eq!(lamps.len(), 1);
        assert_eq!((lamps[0].at.x, lamps[0].key), (9.0, Some(KeyPlace::Drive)));
        assert!(lamps[0].foot.is_some_and(|f| f.y < 0.5), "opposite the drive");
        assert_eq!(lay(&painted(RoadLampCoverage::Full), &plan).len(), 16);
    }

    #[test]
    fn a_town_street_is_lit_along_its_length_and_gives_way_at_a_junction() {
        let town = (0..16).map(|x| IVec2::new(x, 0)).collect();
        let junction = KeyLamp { place: KeyPlace::Junction, ..drive(5.5) };
        let plan = RoadLampPlan { keys: vec![drive(9.0), junction], town, ..default() };
        let x = |paint: &StreetLampPaintBook| {
            let mut x: Vec<f32> = lay(paint, &plan).iter().map(|l| l.at.x).collect();
            x.sort_by(f32::total_cmp);
            x
        };
        assert_eq!(x(&StreetLampPaintBook::default()), [1.0, 3.0, 5.5, 7.0, 9.0, 11.0, 13.0, 15.0]);
        assert_eq!(x(&painted(RoadLampCoverage::KeyPoints)), [5.5, 9.0]);
    }

    #[test]
    fn what_the_player_added_or_took_away_wins_over_the_rule() {
        let plan = RoadLampPlan { keys: vec![drive(9.0)], ..default() };
        let mut paint = StreetLampPaintBook::default();
        paint.hand.push(HandLamp { at: [20.3, 0.6], right: true });
        paint.cleared.push(Vec2::new(9.0, 0.5));
        let lamps = lay(&paint, &plan);
        assert_eq!(lamps.len(), 1, "{lamps:?}");
        assert!(lamps[0].at.distance(Vec2::new(20.3, 0.5)) < 1e-4);
        assert!(lamps[0].foot.is_some_and(|f| f.y < 0.5));
        // The gap stays when the whole road is lit.
        paint.by_edge = painted(RoadLampCoverage::Full).by_edge;
        let lamps = lay(&paint, &plan);
        assert!(lamps.iter().all(|l| l.at.x != 9.0), "{lamps:?}");
        assert_eq!(lamps.len(), 16);
    }

    #[test]
    fn the_players_style_goes_before_the_kind_for_the_place() {
        let rules = road_lamp_rules();
        for kind in [&rules.junction_kind, &rules.bridge_kind] {
            assert!(lamp_table().kind(kind).is_some_and(|k| !k.on_wall()), "{kind}");
        }
        assert_eq!(lamp_style_id(None, RoadTier::Paved, Some(KeyPlace::Junction)), rules.junction_kind);
        assert_eq!(lamp_style_id(None, RoadTier::Gravel, Some(KeyPlace::Junction)), "");
        assert_eq!(lamp_style_id(Some("town"), RoadTier::Paved, Some(KeyPlace::Bridge)), "town");
    }
}
