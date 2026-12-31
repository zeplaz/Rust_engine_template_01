//! **Economy brain** — decides which building a faction needs next and where to put it. The tick
//! system sends the result through the construction commit funnel (`CommitConstructionSiteEvent`,
//! validated by `evaluate_site_placement_at_world_tile`) exactly like a player placement.
//!
//! What it wants, in order of how loudly the world asks for it:
//! * **Input shortage** — one of our consumers (a plant, a construction site) is short of a cargo
//!   and nothing we own or are building produces it: build a catalog producer of that cargo. Each
//!   producer in turn publishes its own input demands, so a short chain grows one link per decision.
//!   Road jobs publish no demands, so their open bills count here too.
//! * **Roads far from a depot** — material for them comes a long way: build a road depot beside the
//!   open road nearest to them, of a size the faction can pay for and find ground for.
//! * **Bootstrap** — a faction with no productive building starts with the cheapest producer of a
//!   construction staple.
//!
//! Pure over a [`LogisticsOrdersSnapshot`] and a catalog slice; no randomness except the seeded
//! placement jitter in [`choose_origin`].

use bevy::prelude::{IVec2, Vec2};

use crate::construction::corridor_works::yard_slots::DepotSpot;
use crate::construction::corridor_works::{CorridorWorks, CorridorWorksBook};
use crate::construction::library_taxonomy::BuildingLibrary;
use crate::construction::{parametric_placement_snapshot, BuildingDefinitionRegistry, CorridorNetwork};
use crate::research::ResearchCapabilityBook;
use crate::strategic::{BuildSiteTile, CommittedPlacementSnapshot, SiteArchetype, SiteResourceManifest};
use crate::economy::logistics::orders::construction_demand::CONSTRUCTION_MATERIALS;
use crate::economy::logistics::orders::plant_demand::is_cargo_tag;
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::economy::logistics::orders::snapshot::METRES_PER_TILE;
use crate::economy::shortage_hint::none_left;
use crate::economy::logistics::orders::{
    best_source_for, DemandHealth, LogisticsOrdersSnapshot, OwnerId, SiteRole,
};

use super::decide::{FactionDoctrine, ScoreTerm, StrategicGoal};
use super::orders::BuildReason;
use super::rng::DetRng;

/// Score a want needs before the faction commits to building it.
pub const BUILD_MIN_SCORE: f32 = 0.15;
/// Most road depots one faction builds.
const MOST_ROAD_DEPOTS: usize = 3;
/// A road with no more than this still to bring (units, about three truck loads) needs no depot.
const SMALL_BILL_UNITS: f32 = 60.0;
/// The largest depot is built only by a faction that holds this many times its material.
const PLENTY: u32 = 2;
/// Search radius (tiles) around the anchor for a placement.
pub const PLACEMENT_RADIUS_TILES: i32 = 10;
/// Construction sites a faction may have open at once.
pub const DEFAULT_MAX_ACTIVE_SITES: u32 = 2;
/// Sim ticks between two placements of one faction.
pub const DEFAULT_BUILD_COOLDOWN_TICKS: u64 = 120;

/// The slice of a catalog row the brain scores.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogRow {
    pub id: String,
    pub produces: Vec<String>,
    pub consumes: Vec<String>,
    pub cost: u32,
    pub footprint: (u32, u32),
    pub archetype: SiteArchetype,
    /// Missing research for the deciding faction: never a build candidate.
    pub locked: bool,
}

impl CatalogRow {
    fn produces_cargo(&self, cargo: &str) -> bool {
        self.produces.iter().any(|p| p.eq_ignore_ascii_case(cargo))
    }

    fn hauled_inputs(&self) -> impl Iterator<Item = &String> {
        self.consumes.iter().filter(|c| is_cargo_tag(c))
    }
}

/// Productive catalog rows with a hauled output, sorted by id (the registry is a `HashMap`).
#[must_use]
pub fn catalog_rows(reg: &BuildingDefinitionRegistry) -> Vec<CatalogRow> {
    let mut rows: Vec<CatalogRow> = reg
        .by_id
        .values()
        .filter(|d| d.is_productive && !d.id.starts_with("builtin:"))
        .filter(|d| d.produces.iter().any(|p| is_cargo_tag(p)))
        .map(|d| CatalogRow {
            id: d.id.clone(),
            produces: d.produces.clone(),
            consumes: d.consumes.clone(),
            cost: d.construction_cost,
            footprint: (d.footprint.width.max(1), d.footprint.depth.max(1)),
            archetype: d.site_archetype,
            locked: false,
        })
        .collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows
}

/// The road depots, smallest first. They make nothing and so are in no list of [`catalog_rows`].
#[must_use]
pub fn road_depot_rows(reg: &BuildingDefinitionRegistry) -> Vec<CatalogRow> {
    let defs = DepotSize::ALL.into_iter().filter_map(|size| reg.get(size.catalog_id()));
    defs.map(|d| CatalogRow {
        id: d.id.clone(),
        produces: Vec::new(),
        consumes: Vec::new(),
        cost: d.construction_cost,
        footprint: (d.footprint.width.max(1), d.footprint.depth.max(1)),
        archetype: d.site_archetype,
        locked: false,
    })
    .collect()
}

/// Lock the roles whose library research gates faction `slot` has not unlocked. Without a research
/// book nothing is gated.
pub fn mark_locked(
    rows: &mut [CatalogRow],
    library: &BuildingLibrary,
    research: Option<&ResearchCapabilityBook>,
    slot: u8,
) {
    for row in rows {
        row.locked = research.zip(library.get(&row.id)).is_some_and(|(book, entry)| {
            !book.all_unlocked_for(slot, entry.required_research.iter().map(String::as_str))
        });
    }
}

/// A building the faction already has (or is building).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedBuilding {
    pub catalog_id: String,
    pub operational: bool,
}

/// What the economy brain reads.
pub struct EconomyView<'a> {
    pub owner: OwnerId,
    pub snapshot: &'a LogisticsOrdersSnapshot,
    pub catalog: &'a [CatalogRow],
    pub owned: &'a [OwnedBuilding],
    /// Line works with their material bills.
    pub works: Option<&'a CorridorWorksBook>,
    /// Road depots of every size, smallest first.
    pub road_depots: &'a [CatalogRow],
}

/// The unfinished line of `owner` farthest from all its depots, and how many lie so far away: farther
/// than an ordinary road depot searches, with more than a small bill still to bring.
#[must_use]
pub fn line_without_yard<'a>(
    works: Option<&'a CorridorWorksBook>,
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
) -> Option<(&'a CorridorWorks, usize)> {
    let book = works?;
    let depots = depots_of(works, snap, owner);
    let reach = tiles_of(DepotSize::Medium.search_km());
    let to_bring = |w: &CorridorWorks| w.short().iter().filter(|(c, _)| is_cargo_tag(c)).map(|(_, n)| *n).sum::<f32>();
    let mut far: Vec<(f32, &CorridorWorks)> = book
        .works
        .values()
        .filter(|w| w.owner == owner && !w.closed && w.shares_its_yard() && to_bring(w) > SMALL_BILL_UNITS)
        .map(|w| (depots.iter().map(|at| at.distance(w.mid)).fold(f32::INFINITY, f32::min), w))
        .filter(|(gap, _)| *gap > reach)
        .collect();
    far.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.segment_id.cmp(&b.1.segment_id)));
    Some((far.first()?.1, far.len()))
}

/// Where the depots of `owner` stand (tile units), the headquarters among them.
fn depots_of(works: Option<&CorridorWorksBook>, snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Vec<Vec2> {
    let road_depots = works.into_iter().flat_map(|b| &b.depots).filter(|d| d.owner == owner).map(|d| d.at);
    snap.sites_of(owner, SiteRole::Depot)
        .map(|s| Vec2::new(s.tile[0] as f32 + 0.5, s.tile[1] as f32 + 0.5))
        .chain(road_depots)
        .collect()
}

/// Whether the road depot `row` builds a road like `line`.
#[must_use]
pub fn depot_builds(row: &CatalogRow, line: &CorridorWorks) -> bool {
    DepotSize::of_catalog(&row.id)
        .is_some_and(|size| DepotSpot { owner: line.owner, at: line.mid, size }.can_build(line))
}

fn tiles_of(km: f32) -> f32 {
    km * 1000.0 / METRES_PER_TILE
}

/// Whether a road depot at `at` would be so near a depot `owner` has that it brings nothing nearer.
#[must_use]
pub fn depot_already_near(
    works: Option<&CorridorWorksBook>,
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    at: IVec2,
) -> bool {
    let near = tiles_of(DepotSize::Small.search_km());
    depots_of(works, snap, owner).iter().any(|d| d.distance(at.as_vec2() + 0.5) < near)
}

/// A cargo one of our consumers is short of with no producer of ours behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortage {
    pub cargo: String,
    /// Mean demand severity (Starving 1.0, Low 0.5).
    pub severity: f32,
    pub waiting: u32,
    pub construction: u32,
}

/// One building the faction would like, with the terms that rank it.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildWant {
    pub catalog_id: String,
    pub footprint: (u32, u32),
    pub archetype: SiteArchetype,
    pub reason: BuildReason,
    pub subject: String,
    pub total: f32,
    pub terms: Vec<ScoreTerm>,
}

impl EconomyView<'_> {
    fn catalog_row(&self, id: &str) -> Option<&CatalogRow> {
        self.catalog.iter().find(|r| r.id == id)
    }

    /// The road depot to build for `line` and the others of `lines` roads: a small one for a single
    /// road, a medium one for more, the largest where there is plenty for it. A size the depots do
    /// not hold the material for gives way to a smaller one, down to a bare yard if that builds
    /// `line`. The smallest that does is always possible.
    fn depot_for(&self, line: &CorridorWorks, lines: usize) -> Option<&CatalogRow> {
        let holds = |row: &CatalogRow, times: u32| {
            SiteResourceManifest::bill_for_construction_cost(row.cost).short_materials().iter().all(|(cargo, units)| {
                let stock = self.snapshot.sites_of(self.owner, SiteRole::Depot).flat_map(|s| &s.stock);
                let free: u32 =
                    stock.filter(|r| r.cargo == *cargo).map(|r| r.on_hand.saturating_sub(r.reserved_out)).sum();
                free >= units * times
            })
        };
        let open = move || self.road_depots.iter().filter(move |r| !r.locked && depot_builds(r, line));
        open()
            .rev()
            .find(|r| match DepotSize::of_catalog(&r.id) {
                Some(DepotSize::Large) => lines > 1 && holds(r, PLENTY),
                Some(DepotSize::Medium) => lines > 1 && holds(r, 1),
                Some(DepotSize::Small) => holds(r, 1),
                Some(DepotSize::Yard) => true,
                None => false,
            })
            .or_else(|| open().next())
    }

    fn owns(&self, id: &str) -> bool {
        self.owned.iter().any(|o| o.catalog_id == id)
    }

    /// Do we own or build anything that outputs `cargo`?
    fn produces(&self, cargo: &str) -> bool {
        self.owned
            .iter()
            .filter_map(|o| self.catalog_row(&o.catalog_id))
            .any(|r| r.produces_cargo(cargo))
    }

    /// Fraction of `row`'s hauled inputs nobody of ours produces or holds.
    fn inputs_unmet(&self, row: &CatalogRow) -> f32 {
        let inputs: Vec<&String> = row.hauled_inputs().collect();
        if inputs.is_empty() {
            return 0.0;
        }
        let held = |cargo: &str| {
            self.snapshot
                .sites
                .iter()
                .filter(|s| s.owner == self.owner)
                .any(|s| s.stock.iter().any(|r| r.cargo.eq_ignore_ascii_case(cargo) && r.on_hand > 0))
        };
        let unmet = inputs.iter().filter(|c| !self.produces(c) && !held(c)).count();
        unmet as f32 / inputs.len() as f32
    }
}

/// Cargo our consumers and road jobs are short of that no source of ours can serve and nothing of
/// ours makes.
#[must_use]
pub fn shortages(view: &EconomyView<'_>) -> Vec<Shortage> {
    let mut out: Vec<Shortage> = Vec::new();
    for d in view.snapshot.demands.iter().filter(|d| d.owner == view.owner) {
        if d.health == DemandHealth::Satisfied || !is_cargo_tag(&d.cargo) {
            continue;
        }
        if best_source_for(view.snapshot, d).is_some() || view.produces(&d.cargo) {
            continue;
        }
        let sev = if d.health == DemandHealth::Starving { 1.0 } else { 0.5 };
        let is_construction = u32::from(d.consumer == crate::economy::logistics::orders::ConsumerKind::Construction);
        add_waiting(&mut out, &d.cargo, sev, is_construction);
    }
    let jobs = view.works.into_iter().flat_map(|b| b.works.values()).filter(|w| w.owner == view.owner && !w.closed);
    for (cargo, _) in jobs.flat_map(|w| w.short()) {
        if is_cargo_tag(&cargo) && !view.produces(&cargo) && none_left(view.snapshot, view.owner, &cargo) {
            add_waiting(&mut out, &cargo, 1.0, 1);
        }
    }
    out.sort_by(|a, b| a.cargo.cmp(&b.cargo));
    out
}

/// Count one more consumer waiting on `cargo`.
fn add_waiting(out: &mut Vec<Shortage>, cargo: &str, severity: f32, construction: u32) {
    match out.iter_mut().find(|s| s.cargo == cargo) {
        Some(s) => {
            s.severity = (s.severity * s.waiting as f32 + severity) / (s.waiting + 1) as f32;
            s.waiting += 1;
            s.construction += construction;
        }
        None => out.push(Shortage { cargo: cargo.to_owned(), severity, waiting: 1, construction }),
    }
}

fn goal_term(goal: StrategicGoal) -> ScoreTerm {
    let input = match goal {
        StrategicGoal::Develop => 1.0,
        StrategicGoal::SecureSupply => 0.3,
        StrategicGoal::Hold | StrategicGoal::Advance => 0.0,
        StrategicGoal::DefendFront => -1.0,
    };
    ScoreTerm { label: "goal emphasis", input, weight: 0.3 }
}

fn common_terms(view: &EconomyView<'_>, row: &CatalogRow, doctrine: &FactionDoctrine, goal: StrategicGoal) -> Vec<ScoreTerm> {
    vec![
        ScoreTerm { label: "inputs unmet", input: -view.inputs_unmet(row), weight: 0.5 },
        ScoreTerm { label: "build cost", input: -(row.cost as f32 / 5000.0), weight: 0.5 },
        ScoreTerm { label: "development focus", input: 1.0, weight: 0.3 * doctrine.development_focus },
        goal_term(goal),
    ]
}

/// Every building worth building, best first (ties by catalog id).
#[must_use]
pub fn rank_builds(view: &EconomyView<'_>, doctrine: &FactionDoctrine, goal: StrategicGoal) -> Vec<BuildWant> {
    let mut wants: Vec<BuildWant> = Vec::new();

    for s in shortages(view) {
        for row in view.catalog.iter().filter(|r| !r.locked && r.produces_cargo(&s.cargo) && !view.owns(&r.id)) {
            let mut terms = vec![
                ScoreTerm { label: "shortage severity", input: s.severity, weight: 1.0 },
                ScoreTerm { label: "consumers waiting", input: s.waiting as f32, weight: 0.15 },
                ScoreTerm { label: "construction bill", input: f32::from(s.construction > 0), weight: 0.3 },
            ];
            terms.extend(common_terms(view, row, doctrine, goal));
            wants.push(BuildWant {
                catalog_id: row.id.clone(),
                footprint: row.footprint,
                archetype: row.archetype,
                reason: BuildReason::InputShort { cargo: s.cargo.clone() },
                subject: format!("build {} for {}", row.id, s.cargo),
                total: terms.iter().map(ScoreTerm::value).sum(),
                terms,
            });
        }
    }

    // One at a time.
    let depots = view.owned.iter().filter(|o| DepotSize::of_catalog(&o.catalog_id).is_some());
    let (standing, coming) = depots.fold((0, 0), |(s, c), o| if o.operational { (s + 1, c) } else { (s, c + 1) });
    // A depot that has just opened counts for the lines only once the works book knows it.
    let known = view.works.map_or(0, |b| b.depots.iter().filter(|d| d.owner == view.owner).count());
    let settled = coming == 0 && known >= standing;
    let lacking =
        line_without_yard(view.works, view.snapshot, view.owner).filter(|_| settled && standing < MOST_ROAD_DEPOTS);
    if let Some((lines, row)) = lacking.and_then(|(line, lines)| Some((lines, view.depot_for(line, lines)?))) {
        let mut terms = vec![
            ScoreTerm { label: "roads far from a depot", input: lines as f32, weight: 0.4 },
            ScoreTerm { label: "depots already", input: -(standing as f32), weight: 0.3 },
        ];
        terms.extend(common_terms(view, row, doctrine, goal));
        wants.push(BuildWant {
            catalog_id: row.id.clone(),
            footprint: row.footprint,
            archetype: row.archetype,
            reason: BuildReason::RoadWorks,
            subject: format!("build {} for {lines} roads far from a depot", row.id),
            total: terms.iter().map(ScoreTerm::value).sum(),
            terms,
        });
    }

    let has_productive = view.owned.iter().any(|o| view.catalog_row(&o.catalog_id).is_some());
    if !has_productive && wants.is_empty() {
        for row in view.catalog.iter().filter(|r| !r.locked) {
            let staple = row
                .produces
                .iter()
                .any(|p| CONSTRUCTION_MATERIALS.iter().any(|m| m.eq_ignore_ascii_case(p)));
            let mut terms = vec![
                ScoreTerm { label: "staple output", input: f32::from(staple), weight: 0.5 },
                ScoreTerm { label: "bootstrap", input: 1.0, weight: 0.3 },
            ];
            terms.extend(common_terms(view, row, doctrine, goal));
            wants.push(BuildWant {
                catalog_id: row.id.clone(),
                footprint: row.footprint,
                archetype: row.archetype,
                reason: BuildReason::Bootstrap,
                subject: format!("build {} (bootstrap)", row.id),
                total: terms.iter().map(ScoreTerm::value).sum(),
                terms,
            });
        }
    }

    wants.sort_by(|a, b| b.total.total_cmp(&a.total).then_with(|| a.catalog_id.cmp(&b.catalog_id)));
    wants
}

/// Depots of `owner` in the snapshot (first by id), as a placement anchor tile.
#[must_use]
pub fn depot_anchor(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Option<IVec2> {
    snap.sites_of(owner, SiteRole::Depot)
        .min_by_key(|s| s.id)
        .map(|s| IVec2::new(s.tile[0], s.tile[1]))
}

/// Where a road depot for the line at `mid` belongs: the nearest point of the roads trucks drive on
/// now, open ones and those under construction from a yard.
#[must_use]
pub fn road_depot_anchor(network: &CorridorNetwork, works: Option<&CorridorWorksBook>, mid: Vec2) -> Option<IVec2> {
    let served = |id: u32| works.and_then(|b| b.works.get(&id)).is_some_and(|w| w.site.is_some());
    let centre = |t: BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    network
        .road_spans()
        .filter(|(s, ..)| !s.kind.limited_access() && (!network.awaits_works(s.id) || served(s.id)))
        .flat_map(|(_, a, b)| [centre(a), centre(b), centre(a).midpoint(centre(b))])
        .min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid)))
        .map(|p| p.floor().as_ivec2())
}

/// Best origin within [`PLACEMENT_RADIUS_TILES`] of `anchor`. `score` returns `None` for an invalid
/// origin. Candidates are visited in a fixed ring order; ties are broken by a tiny seeded jitter so
/// two factions with different seeds do not stack on the same tile, and the same seed always picks
/// the same one.
pub fn choose_origin(
    anchor: IVec2,
    rng: &mut DetRng,
    mut score: impl FnMut(IVec2) -> Option<f32>,
) -> Option<(IVec2, f32)> {
    let mut best: Option<(IVec2, f32)> = None;
    for r in 0..=PLACEMENT_RADIUS_TILES {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let origin = anchor + IVec2::new(dx, dy);
                if origin.x < 0 || origin.y < 0 {
                    continue;
                }
                let jitter = rng.next_f32() * 1e-3;
                let Some(base) = score(origin) else { continue };
                let s = base - 0.02 * (r as f32) + jitter;
                if best.is_none_or(|(_, b)| s > b) {
                    best = Some((origin, s));
                }
            }
        }
    }
    best
}

/// Resolve a catalog row's authored occupancy mask into the same committed placement snapshot a
/// player placement builds, so the AI scores and reserves the exact occupied cells (a courtyard,
/// L, or hollow stays open) instead of the bounding-box broad phase. `None` when the catalog id is
/// absent or the registry is unavailable; callers fall back to the legacy rectangle.
#[must_use]
pub fn catalog_placement_snapshot(
    registry: Option<&BuildingDefinitionRegistry>,
    catalog_id: &str,
    origin: BuildSiteTile,
    rotation_quarter_turns: u8,
    mirror_x: bool,
) -> Option<CommittedPlacementSnapshot> {
    let def = registry.and_then(|reg| reg.get(catalog_id))?;
    Some(parametric_placement_snapshot(
        &def.footprint,
        def.family,
        origin,
        rotation_quarter_turns,
        mirror_x,
        None,
    ))
}

/// The world tiles a resolved placement mask occupies, dilated by `margin` tiles on every side.
/// The economy brain uses this for its per-tick occupancy reservation so a sparse mask reserves its
/// occupied cells (never the whole bounding box) while a solid mask keeps the historical rectangle.
#[must_use]
pub fn placement_mask_tiles(snapshot: &CommittedPlacementSnapshot, margin: i32) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (tile, weight) in &snapshot.weights {
        if *weight <= 0.0 {
            continue;
        }
        for dy in -margin..=margin {
            for dx in -margin..=margin {
                out.push((tile.x + dx, tile.y + dy));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::{
        ConsumerKind, DemandRow, Priority, SiteId, SiteRow, StockRow,
    };

    fn row(id: &str, produces: &[&str], consumes: &[&str], cost: u32) -> CatalogRow {
        CatalogRow {
            id: id.into(),
            produces: produces.iter().map(|s| (*s).into()).collect(),
            consumes: consumes.iter().map(|s| (*s).into()).collect(),
            cost,
            footprint: (3, 2),
            archetype: SiteArchetype::Factory,
            locked: false,
        }
    }

    fn catalog() -> Vec<CatalogRow> {
        vec![
            row("kiln", &["Cement"], &["Limestone", "Labour"], 2200),
            row("mixer", &["Concrete"], &["Cement", "Water", "Labour"], 900),
            row("mine", &["Limestone", "Gravel"], &["Diesel", "Labour"], 600),
        ]
    }

    fn line(id: u32) -> (u32, CorridorWorks) {
        let w = CorridorWorks {
            segment_id: id,
            owner: OwnerId(1),
            what: "Gravel road".into(),
            mid: Vec2::new(id as f32 * 100.0, 0.5),
            yard: Vec2::ZERO,
            other_bank: None,
            length_m: 100.0,
            bill: Vec::new(),
            last_source: None,
            site: None,
            closed: false,
            slot: Default::default(),
        };
        (id, w)
    }

    fn depot_rows() -> Vec<CatalogRow> {
        [20, 250, 700, 1600].into_iter().zip(DepotSize::ALL).map(|(cost, size)| row(size.catalog_id(), &[], &[], cost)).collect()
    }

    /// Line `id` at 1.6 km times `id` along x with `units` of gravel still to bring.
    fn far_line(id: u32, units: f32) -> (u32, CorridorWorks) {
        use crate::construction::corridor_works::WorksMaterial;
        let (_, mut w) = line(id);
        w.bill = vec![WorksMaterial { cargo: "Gravel".into(), needed: units, delivered: 0.0 }];
        (id, w)
    }

    #[test]
    fn far_roads_get_one_road_depot_at_a_time() {
        let (snap, cat, depots) = (LogisticsOrdersSnapshot::default(), catalog(), depot_rows());
        let wanted_with = |units: f32, owned: &[OwnedBuilding], known: usize| {
            let mut book = CorridorWorksBook::default();
            book.depots.extend((0..known).map(|i| DepotSpot { owner: OwnerId(1), at: Vec2::new(i as f32, 0.0), size: DepotSize::default() }));
            book.works.extend([far_line(1, 10.0), far_line(2, units)]);
            let view = EconomyView {
                owner: OwnerId(1),
                snapshot: &snap,
                catalog: &cat,
                owned,
                works: Some(&book),
                road_depots: &depots,
            };
            rank_builds(&view, &FactionDoctrine::default(), StrategicGoal::Develop)
                .into_iter()
                .find(|w| w.reason == BuildReason::RoadWorks)
                .map(|w| w.total)
        };
        let wanted = |units, owned: &[OwnedBuilding]| wanted_with(units, owned, owned.iter().filter(|o| o.operational).count());
        let has = |size: DepotSize, operational| OwnedBuilding { catalog_id: size.catalog_id().into(), operational };
        let small = || has(DepotSize::Small, true);
        assert!(wanted(500.0, &[]).is_some_and(|t| t >= BUILD_MIN_SCORE));
        assert_eq!(wanted(10.0, &[]), None, "little is left to bring");
        assert_eq!(wanted(500.0, &[has(DepotSize::Medium, false)]), None, "one is being built");
        assert_eq!(wanted_with(500.0, &[small()], 0), None, "the new one is not known yet");
        assert!(wanted(500.0, &[small()]) < wanted(500.0, &[]));
        assert_eq!(wanted(500.0, &[small(), small(), has(DepotSize::Large, true)]), None);
    }

    #[test]
    fn the_farthest_road_counts_and_one_near_a_depot_does_not() {
        let mut book = CorridorWorksBook::default();
        book.works.extend([far_line(1, 500.0), far_line(2, 500.0), far_line(3, 500.0)]);
        let found = |book: &CorridorWorksBook, snap: &LogisticsOrdersSnapshot| {
            line_without_yard(Some(book), snap, OwnerId(1)).map(|(w, lines)| (w.segment_id, lines))
        };
        let mut snap = LogisticsOrdersSnapshot::default();
        assert_eq!(found(&book, &snap).map(|(_, lines)| lines), Some(3), "no depot at all");
        // The headquarters stands more than 1.5 km from each of them.
        snap.sites = vec![site(1, 1, SiteRole::Depot, &[])];
        assert_eq!(found(&book, &snap), Some((3, 3)));
        let depot = |x| DepotSpot { owner: OwnerId(1), at: Vec2::new(x, 0.5), size: DepotSize::default() };
        book.depots.push(depot(120.5));
        assert_eq!(found(&book, &snap), Some((3, 1)));
        book.depots.push(depot(300.5));
        assert_eq!(found(&book, &snap), None, "a depot is in reach of each");
        let near = |owner, x| depot_already_near(Some(&book), &snap, OwnerId(owner), IVec2::new(x, 0));
        assert!(near(1, 130) && near(1, 20) && !near(1, 210) && !near(2, 130));
    }

    #[test]
    fn a_depot_is_of_a_size_that_the_roads_need_and_the_stock_can_pay() {
        let mut depots = depot_rows();
        let cat = catalog();
        let (_, mut long) = far_line(1, 500.0);
        long.length_m = 900.0;
        let (_, short) = far_line(1, 500.0);
        let size_for = |line: &CorridorWorks, depots: &[CatalogRow], share: u32, lines: usize| {
            // `share` hundredths of what a large depot takes.
            let stock = [("Concrete", 320), ("Steel", 128), ("Diesel", 64), ("Machinery", 32)].map(|(c, n)| (c, n * share / 100));
            let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 1, SiteRole::Depot, &stock)], ..Default::default() };
            let view = EconomyView { owner: OwnerId(1), snapshot: &snap, catalog: &cat, owned: &[], works: None, road_depots: depots };
            view.depot_for(line, lines).and_then(|r| DepotSize::of_catalog(&r.id))
        };
        let size = |depots: &[CatalogRow], share: u32, lines: usize| size_for(&long, depots, share, lines);
        assert_eq!(size(&depots, 300, 1), Some(DepotSize::Small), "one road");
        assert_eq!(size(&depots, 300, 2), Some(DepotSize::Large));
        assert_eq!(size(&depots, 120, 2), Some(DepotSize::Medium), "enough, but not plenty");
        assert_eq!(size(&depots, 10, 3), Some(DepotSize::Small));
        assert_eq!(size(&depots, 0, 3), Some(DepotSize::Small), "material can still come");
        assert_eq!(size_for(&short, &depots, 10, 1), Some(DepotSize::Yard), "short of material, and a short road");
        assert_eq!(size_for(&short, &depots, 300, 1), Some(DepotSize::Small));
        depots[2].locked = true;
        assert_eq!(size(&depots, 120, 2), Some(DepotSize::Small));
        assert_eq!(size(&[], 300, 2), None);
    }

    #[test]
    fn a_road_depot_goes_beside_a_road_trucks_already_drive_on() {
        use crate::construction::corridor_network::CorridorKind;
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        let tile = |x| BuildSiteTile { x, z: 10 };
        let mut roads = CorridorNetwork::default();
        let id = roads.add_segment(kind, tile(10), tile(30)).expect("a road");
        let mid = Vec2::new(40.0, 10.5);
        assert!(road_depot_anchor(&roads, None, mid).is_some(), "an open road");
        roads.mark_charged(id, 1);
        assert_eq!(road_depot_anchor(&roads, None, mid), None, "nobody drives there yet");
        let mut book = CorridorWorksBook::default();
        let (_, mut line) = line(id);
        line.site = Some(SiteId(7));
        book.works.insert(id, line);
        assert_eq!(road_depot_anchor(&roads, Some(&book), mid), Some(IVec2::new(30, 10)), "built from a yard");
    }

    fn site(id: u32, owner: u8, role: SiteRole, stock: &[(&str, u32)]) -> SiteRow {
        SiteRow {
            priority: 8,
            id: SiteId(id),
            name: format!("s{id}"),
            owner: OwnerId(owner),
            role,
            world_xz: [0.0, 0.0],
            tile: [5, 6],
            stock: stock
                .iter()
                .map(|(c, n)| StockRow { cargo: (*c).into(), unit: "t", on_hand: *n, reserved_out: 0, inbound: 0 })
                .collect(),
        }
    }

    fn demand(site: u32, cargo: &str, consumer: ConsumerKind, health: DemandHealth) -> DemandRow {
        DemandRow {
            site: SiteId(site),
            site_name: String::new(),
            owner: OwnerId(1),
            cargo: cargo.into(),
            unit: "t",
            consumer,
            on_hand: 0,
            inbound: 0,
            buffer_target: 50,
            reorder_point: 12,
            draw_rate_per_min: 0,
            priority: Priority::Normal,
            health,
            served_by: 0,
            starved_ticks: 0,
            unmet_ticks: 0,
            shortfall_total: 0,
            time_to_empty_ticks: None,
            round_trip_ticks: None,
            trucks_needed: None,
        }
    }

    fn rank(snap: &LogisticsOrdersSnapshot, owned: &[OwnedBuilding]) -> Vec<BuildWant> {
        let cat = catalog();
        let view = EconomyView { owner: OwnerId(1), snapshot: snap, catalog: &cat, owned, works: None, road_depots: &[] };
        rank_builds(&view, &FactionDoctrine::default(), StrategicGoal::Develop)
    }

    #[test]
    fn empty_faction_bootstraps_a_construction_staple() {
        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 1, SiteRole::Depot, &[])], ..Default::default() };
        let wants = rank(&snap, &[]);
        assert_eq!(wants[0].reason, BuildReason::Bootstrap);
        assert_eq!(wants[0].catalog_id, "mixer", "Concrete is a construction staple: {wants:?}");
        assert!(wants[0].terms.iter().any(|t| t.label == "staple output" && t.value() > 0.0));
    }

    #[test]
    fn locked_role_is_absent_from_candidates() {
        let mut reg = crate::construction::building_definitions::load_building_definitions(
            std::path::Path::new("__ai_lock_missing__"),
            std::path::Path::new("__ai_lock_missing__"),
        );
        let mut def = reg.by_id.values().next().expect("builtin row").clone();
        def.id = "mixer".into();
        def.required_research_ids = vec!["gate".into()];
        reg.by_id.insert(def.id.clone(), def);
        let library = crate::construction::library_taxonomy::build_library(&reg, &Default::default(), None, None);
        let mut cat = catalog();
        let mut book = ResearchCapabilityBook::default();
        mark_locked(&mut cat, &library, Some(&book), 1);

        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 1, SiteRole::Depot, &[])], ..Default::default() };
        let view = EconomyView { owner: OwnerId(1), snapshot: &snap, catalog: &cat, owned: &[], works: None, road_depots: &[] };
        let wants = rank_builds(&view, &FactionDoctrine::default(), StrategicGoal::Develop);
        assert!(wants.iter().all(|w| w.catalog_id != "mixer"), "{wants:?}");

        book.unlock_for(1, "gate");
        mark_locked(&mut cat, &library, Some(&book), 1);
        assert!(cat.iter().all(|r| !r.locked));
    }

    #[test]
    fn short_input_with_no_producer_asks_for_one() {
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(1, 1, SiteRole::Depot, &[]), site(2, 1, SiteRole::Plant, &[])],
            demands: vec![demand(2, "Cement", ConsumerKind::Plant, DemandHealth::Starving)],
            ..Default::default()
        };
        let owned = [OwnedBuilding { catalog_id: "mixer".into(), operational: true }];
        let wants = rank(&snap, &owned);
        assert_eq!(wants[0].catalog_id, "kiln");
        assert_eq!(wants[0].reason, BuildReason::InputShort { cargo: "Cement".into() });
        assert!(wants.iter().all(|w| w.reason != BuildReason::Bootstrap));
    }

    #[test]
    fn chain_grows_one_link_at_a_time() {
        // Kiln is being built: its Limestone demand is now the open gap, the mine the answer.
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(2, 1, SiteRole::Plant, &[]), site(3, 1, SiteRole::Plant, &[])],
            demands: vec![
                demand(2, "Cement", ConsumerKind::Plant, DemandHealth::Starving),
                demand(3, "Limestone", ConsumerKind::Plant, DemandHealth::Low),
            ],
            ..Default::default()
        };
        let owned = [
            OwnedBuilding { catalog_id: "mixer".into(), operational: true },
            OwnedBuilding { catalog_id: "kiln".into(), operational: false },
        ];
        let wants = rank(&snap, &owned);
        assert_eq!(wants.len(), 1, "Cement is covered by the kiln in progress: {wants:?}");
        assert_eq!(wants[0].catalog_id, "mine");
    }

    #[test]
    fn a_road_job_waiting_on_gravel_nobody_holds_asks_for_one_quarry() {
        use crate::construction::corridor_works::{CorridorWorks, WorksMaterial};
        let mut book = CorridorWorksBook::default();
        book.works.insert(
            7,
            CorridorWorks {
                segment_id: 7,
                owner: OwnerId(1),
                what: "Gravel road".into(),
                mid: bevy::prelude::Vec2::ZERO,
                yard: bevy::prelude::Vec2::ZERO,
                other_bank: None,
                length_m: 100.0,
                bill: vec![WorksMaterial { cargo: "Gravel".into(), needed: 100.0, delivered: 0.0 }],
                last_source: None,
                site: None,
                closed: false,
                slot: Default::default(),
            },
        );
        let cat = catalog();
        let wants = |owner: u8, gravel: u32, owned: &[OwnedBuilding]| {
            let snapshot = LogisticsOrdersSnapshot {
                sites: vec![site(1, owner, SiteRole::Depot, &[("Gravel", gravel)])],
                ..Default::default()
            };
            let view = EconomyView { owner: OwnerId(owner), snapshot: &snapshot, catalog: &cat, owned, works: Some(&book), road_depots: &[] };
            rank_builds(&view, &FactionDoctrine::default(), StrategicGoal::Develop)
        };
        let mixer = OwnedBuilding { catalog_id: "mixer".into(), operational: true };
        let short = wants(1, 0, std::slice::from_ref(&mixer));
        assert_eq!(short.len(), 1, "{short:?}");
        assert_eq!(short[0].catalog_id, "mine");
        assert_eq!(short[0].reason, BuildReason::InputShort { cargo: "Gravel".into() });
        assert!(wants(1, 40, std::slice::from_ref(&mixer)).is_empty(), "stock can still be trucked");
        assert!(wants(2, 0, std::slice::from_ref(&mixer)).is_empty(), "another side's road");
        let planned = OwnedBuilding { catalog_id: "mine".into(), operational: false };
        assert!(wants(1, 0, &[mixer, planned]).is_empty(), "one quarry at a time");
    }

    #[test]
    fn stocked_source_means_no_shortage() {
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(1, 1, SiteRole::Depot, &[("Cement", 80)]), site(2, 1, SiteRole::Plant, &[])],
            demands: vec![demand(2, "Cement", ConsumerKind::Plant, DemandHealth::Low)],
            ..Default::default()
        };
        let owned = [OwnedBuilding { catalog_id: "mixer".into(), operational: true }];
        assert!(rank(&snap, &owned).is_empty());
    }

    #[test]
    fn other_factions_demands_and_labour_are_ignored() {
        let mut d = demand(2, "Cement", ConsumerKind::Plant, DemandHealth::Starving);
        d.owner = OwnerId(2);
        let labour = demand(2, "Labour", ConsumerKind::Plant, DemandHealth::Starving);
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(2, 1, SiteRole::Plant, &[])],
            demands: vec![d, labour],
            ..Default::default()
        };
        let owned = [OwnedBuilding { catalog_id: "mixer".into(), operational: true }];
        assert!(rank(&snap, &owned).is_empty());
    }

    #[test]
    fn construction_bill_and_severity_raise_the_score() {
        let mk = |consumer, health| LogisticsOrdersSnapshot {
            sites: vec![site(2, 1, SiteRole::Plant, &[])],
            demands: vec![demand(2, "Cement", consumer, health)],
            ..Default::default()
        };
        let owned = [OwnedBuilding { catalog_id: "mixer".into(), operational: true }];
        let low = rank(&mk(ConsumerKind::Plant, DemandHealth::Low), &owned)[0].total;
        let starving = rank(&mk(ConsumerKind::Plant, DemandHealth::Starving), &owned)[0].total;
        let bill = rank(&mk(ConsumerKind::Construction, DemandHealth::Starving), &owned)[0].total;
        assert!(low < starving && starving < bill);
    }

    #[test]
    fn placement_is_seeded_and_prefers_near_the_anchor() {
        let pick = |seed| {
            let mut rng = DetRng::new(seed);
            choose_origin(IVec2::new(10, 10), &mut rng, |o| Some(if o == IVec2::new(12, 10) { 1.0 } else { 0.0 }))
        };
        assert_eq!(pick(1), pick(1));
        assert_eq!(pick(1).map(|p| p.0), Some(IVec2::new(12, 10)));
        let mut rng = DetRng::new(1);
        assert_eq!(choose_origin(IVec2::new(10, 10), &mut rng, |_| None), None);
    }

    #[test]
    fn placement_never_leaves_the_map() {
        let mut rng = DetRng::new(3);
        let (o, _) = choose_origin(IVec2::ZERO, &mut rng, |o| Some(-(o.x + o.y) as f32)).expect("a tile");
        assert!(o.x >= 0 && o.y >= 0);
    }

    #[test]
    fn depot_anchor_is_the_lowest_own_depot() {
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(4, 1, SiteRole::Depot, &[]), site(2, 1, SiteRole::Depot, &[]), site(1, 2, SiteRole::Depot, &[])],
            ..Default::default()
        };
        assert_eq!(depot_anchor(&snap, OwnerId(1)), Some(IVec2::new(5, 6)));
        assert_eq!(depot_anchor(&snap, OwnerId(3)), None);
    }

    // --- AI-MASK-PLACE: the economy brain resolves the authored occupancy mask, never the
    // bounding box, before terrain/reservation scoring (same gates the player reuses). ---

    use crate::construction::{BuildingFamily, FootprintMatrix};
    use crate::strategic::{FootprintTiles, PlacementWorldContext};
    use crate::terrain::generation::WorldGenDenseTerrainCache;

    const MASK_CID: &str = "ai_mask_place_test";

    fn mask_dense(cliff: Option<(u32, u32)>) -> WorldGenDenseTerrainCache {
        let mut elevation = vec![0.1_f32; 8 * 8];
        if let Some((x, z)) = cliff {
            elevation[(z * 8 + x) as usize] = 0.9;
        }
        WorldGenDenseTerrainCache {
            width: 8,
            height: 8,
            elevation,
            moisture: vec![0.0; 64],
            temperature: vec![0.0; 64],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; 64],
            region_index: vec![0; 64],
        }
    }

    fn mask_registry(id: &str, matrix: FootprintMatrix) -> BuildingDefinitionRegistry {
        let mut registry = crate::construction::building_definitions::load_building_definitions(
            std::path::Path::new("__ai_mask_place_missing__"),
            std::path::Path::new("__ai_mask_place_missing__"),
        );
        let mut def = registry.by_id.values().next().expect("builtin row").clone();
        def.id = id.into();
        def.base_catalog_id = id.into();
        def.family = BuildingFamily::Industry;
        def.footprint = matrix;
        registry.by_id.insert(id.into(), def);
        registry
    }

    /// A 3x1 sparse row (occupied at x=0 and x=2, hole at x=1) is accepted when the cliff sits
    /// under the hole, while the bounding-box broad phase would reject it.
    #[test]
    fn ai_mask_cliff_hole_accepts_a_sparse_row() {
        let mask = FootprintMatrix { width: 3, depth: 1, cells: vec![1, 0, 1] };
        let dense = mask_dense(Some((1, 0))); // cliff under the hole
        let ctx = PlacementWorldContext::with_world(Some(&dense), None);
        let origin = BuildSiteTile { x: 0, z: 0 };
        let bounds = FootprintTiles { width: 3, depth: 1 };
        let snapshot = catalog_placement_snapshot(
            Some(&mask_registry(MASK_CID, mask)),
            MASK_CID,
            origin,
            0,
            false,
        )
        .expect("mask resolves");
        // Mask path probes only the two occupied (flat) cells.
        assert!(ctx
            .evaluate_placement(origin, bounds, None, Some(&snapshot))
            .allows_commit);
        // Bounding box probes the hole centre (the cliff) and must reject.
        assert!(!ctx.evaluate_placement(origin, bounds, None, None).allows_commit);
    }

    /// The same sparse row is rejected when the cliff lies under an occupied cell.
    #[test]
    fn ai_mask_cliff_under_occupied_cell_rejects() {
        let mask = FootprintMatrix { width: 3, depth: 1, cells: vec![1, 0, 1] };
        let dense = mask_dense(Some((1, 0))); // cliff at world (1,0)
        let ctx = PlacementWorldContext::with_world(Some(&dense), None);
        // Origin (1,0): occupied cells are (1,0) [cliff] and (3,0) [flat].
        let origin = BuildSiteTile { x: 1, z: 0 };
        let bounds = FootprintTiles { width: 3, depth: 1 };
        let snapshot = catalog_placement_snapshot(
            Some(&mask_registry(MASK_CID, mask)),
            MASK_CID,
            origin,
            0,
            false,
        )
        .expect("mask resolves");
        assert!(!ctx
            .evaluate_placement(origin, bounds, None, Some(&snapshot))
            .allows_commit);
    }

    /// A hollow 3x3 mask keeps its interior courtyard out of the resolved occupancy.
    #[test]
    fn ai_mask_courtyard_stays_usable() {
        let hollow = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 1, 1, 1, 0, 1, 1, 1, 1] };
        let origin = BuildSiteTile { x: 10, z: 10 };
        let snapshot = catalog_placement_snapshot(
            Some(&mask_registry(MASK_CID, hollow)),
            MASK_CID,
            origin,
            0,
            false,
        )
        .expect("mask resolves");
        let occupied: Vec<IVec2> = snapshot.weights.iter().map(|(t, _)| *t).collect();
        assert_eq!(occupied.len(), 8, "the bounding box would claim 9 tiles");
        assert!(!occupied.contains(&IVec2::new(11, 11)), "courtyard stays open");
    }

    /// A solid row's resolved mask is the full rectangle and its verdict is unchanged.
    #[test]
    fn ai_mask_solid_row_unchanged() {
        let solid = FootprintMatrix::from_size(3, 2, true);
        let origin = BuildSiteTile { x: 0, z: 0 };
        let bounds = FootprintTiles { width: 3, depth: 2 };
        let snapshot = catalog_placement_snapshot(
            Some(&mask_registry(MASK_CID, solid)),
            MASK_CID,
            origin,
            0,
            false,
        )
        .expect("mask resolves");
        let occupied: Vec<IVec2> = snapshot.weights.iter().map(|(t, _)| *t).collect();
        assert_eq!(occupied.len(), 6);
        let dense = mask_dense(None);
        let ctx = PlacementWorldContext::with_world(Some(&dense), None);
        assert_eq!(
            ctx.evaluate_placement(origin, bounds, None, Some(&snapshot))
                .allows_commit,
            ctx.evaluate_placement(origin, bounds, None, None).allows_commit,
            "solid rows keep the legacy rectangle verdict"
        );
    }

    /// A courtyard left open by the resolved mask can be reserved as an approach and the shared
    /// reservation read rule still protects it from a crossing road.
    #[test]
    fn ai_mask_reserved_approach_protected() {
        use crate::construction::driveway::road_reservation_conflict;
        use crate::construction::studio_entrance::DoorApproachBook;

        let hollow = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 1, 1, 1, 0, 1, 1, 1, 1] };
        let origin = BuildSiteTile { x: 10, z: 10 };
        let snapshot = catalog_placement_snapshot(
            Some(&mask_registry(MASK_CID, hollow)),
            MASK_CID,
            origin,
            0,
            false,
        )
        .expect("mask resolves");
        let occupied: Vec<IVec2> = snapshot.weights.iter().map(|(t, _)| *t).collect();
        let court = IVec2::new(11, 11);
        assert!(!occupied.contains(&court), "the mask keeps the courtyard open to reserve");

        let mut book = DoorApproachBook::default();
        book.reserve(7, vec![court]);
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(10, 11), court, IVec2::new(12, 11)], None),
            Some(court),
            "a road across the reserved approach is flagged"
        );
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(10, 10), IVec2::new(12, 10)], None),
            None,
            "a road clear of the reservation stays legal"
        );
    }
}
