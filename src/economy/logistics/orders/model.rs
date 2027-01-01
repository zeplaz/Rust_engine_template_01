//! Order-layer data model (PLAN-LOGISTICS-ORDERS-v1 §3–§4).
//!
//! Plain data, no Bevy types: ids, cargo, stock, vehicles, orders, draw demands.
//! Quantities are integer **units** (1 t bulk/munitions, 1 m³ liquid, 1 person).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Sim tick counter (the order sim advances one per economy tick).
pub type Tick = u64;

/// Logistics endpoint — depot, front supply point, construction site, plant, unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OrderId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VehicleId(pub u32);

/// Owning faction slot (overlay faction `u8`). `OwnerId::PLAYER` = slot 0; AI factions use others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct OwnerId(pub u8);

impl OwnerId {
    pub const PLAYER: Self = Self(0);
}

/// Buffer tag of the goods moved (`"Cement"`, `"ammo"`, `"personnel"`, …).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CargoKind(pub String);

impl CargoKind {
    /// Pre-catalog-vocabulary construction tags (saves from before `Concrete`/`Steel`/`Diesel`/
    /// `Machinery`) mapped to the catalog spelling; `None` for every other tag.
    #[must_use]
    pub fn legacy_catalog_spelling(&self) -> Option<CargoKind> {
        let fixed = match self.0.as_str() {
            "concrete" => "Concrete",
            "steel" => "Steel",
            "fuel" | "Fuel" => "Diesel",
            "machinery" => "Machinery",
            "Gas" | "NaturalGas" => crate::economy::resource_flow::LNG_TAG,
            _ => return None,
        };
        Some(CargoKind::new(fixed))
    }

    #[must_use]
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Vehicle-compatibility class inferred from the tag.
    #[must_use]
    pub fn class(&self) -> CargoClass {
        let t = self.0.to_ascii_lowercase();
        if matches!(t.as_str(), "personnel" | "men" | "troops" | "crew" | "workers") {
            CargoClass::Personnel
        } else if matches!(t.as_str(), "fuel" | "water" | "oil" | "diesel" | "gasoline" | "jetfuel" | "residue" | "lng") {
            CargoClass::Liquid
        } else if matches!(t.as_str(), "ammo" | "munitions" | "shells" | "explosives")
            || t.starts_with("drone_airframe")
            || t.starts_with("drone_warhead_")
            || t.starts_with("drone_seeker_")
            || t.starts_with("missile_")
            || t == "drone_battery"
            || t == "fiber_spool_km"
            || t == "uas_spare_kit"
        {
            CargoClass::Munitions
        } else if t.ends_with("_unit") {
            CargoClass::Deployable
        } else {
            CargoClass::Bulk
        }
    }

    /// Display unit for quantities of this cargo.
    #[must_use]
    pub fn unit_label(&self) -> &'static str {
        match self.class() {
            CargoClass::Personnel => "pers",
            CargoClass::Liquid => "m³",
            CargoClass::Deployable => "pcs",
            CargoClass::Bulk | CargoClass::Munitions => "t",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CargoClass {
    Bulk,
    Liquid,
    Munitions,
    Personnel,
    Deployable,
}

impl CargoClass {
    pub const ALL: [Self; 5] = [
        Self::Bulk,
        Self::Liquid,
        Self::Munitions,
        Self::Personnel,
        Self::Deployable,
    ];

    #[must_use]
    pub const fn bit(self) -> u8 {
        match self {
            Self::Bulk => 1,
            Self::Liquid => 2,
            Self::Munitions => 4,
            Self::Personnel => 8,
            Self::Deployable => 16,
        }
    }
}

/// Bitmask of [`CargoClass`]es a vehicle may carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct CargoClassMask(pub u8);

impl CargoClassMask {
    pub const ALL: Self = Self(0x1f);
    /// Flatbed / box truck: bulk, munitions, deployables.
    pub const FREIGHT: Self = Self(1 | 4 | 16);
    /// Bulk hauler (dump / hopper truck): bulk only.
    pub const BULK: Self = Self(1);
    pub const TANKER: Self = Self(2);
    pub const TROOP: Self = Self(8);

    #[must_use]
    pub const fn of(class: CargoClass) -> Self {
        Self(class.bit())
    }

    #[must_use]
    pub const fn accepts(self, class: CargoClass) -> bool {
        self.0 & class.bit() != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
    Critical,
}

impl Priority {
    pub const ALL: [Self; 4] = [Self::Critical, Self::High, Self::Normal, Self::Low];

    /// Base allocation weight; aging adds at most [`super::SimConfig::aging_cap`].
    #[must_use]
    pub const fn weight(self) -> u32 {
        match self {
            Self::Critical => 300,
            Self::High => 200,
            Self::Normal => 100,
            Self::Low => 0,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Critical => "Critical",
            Self::High => "High",
            Self::Normal => "Normal",
            Self::Low => "Low",
        }
    }
}

/// Player-set delivery priority of a site (receiving building): 1 = least urgent, 15 = most.
pub const SITE_PRIORITY_MIN: u8 = 1;
pub const SITE_PRIORITY_MAX: u8 = 15;
/// Every site starts here; at the default the fleet is shared as before priorities existed.
pub const SITE_PRIORITY_DEFAULT: u8 = 8;

/// Fleet share weight per site priority step: ×1.15 a step, 100 at the default (8).
/// Priority 15 draws about 7× the trucks of priority 1 — more, never all: with ten trucks a
/// 15 and a 4 split about 8 / 2.
const SITE_PRIORITY_SHARE: [u32; SITE_PRIORITY_MAX as usize] =
    [38, 43, 50, 57, 66, 76, 87, 100, 115, 132, 152, 175, 201, 231, 266];

/// Share weight of `priority` (clamped to 1..=15).
#[must_use]
pub fn site_priority_share(priority: u8) -> u32 {
    let p = priority.clamp(SITE_PRIORITY_MIN, SITE_PRIORITY_MAX);
    SITE_PRIORITY_SHARE[usize::from(p - 1)]
}

/// Per-site, per-cargo stock. `available` feeds pickups; `projected` feeds demand evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockEntry {
    pub on_hand: u32,
    /// Claimed by assigned pickups not yet loaded.
    pub reserved_out: u32,
    /// Loaded or assigned cargo heading here.
    pub inbound: u32,
}

impl StockEntry {
    #[must_use]
    pub fn available(&self) -> u32 {
        self.on_hand.saturating_sub(self.reserved_out)
    }

    #[must_use]
    pub fn projected(&self) -> u32 {
        self.on_hand.saturating_add(self.inbound)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockLedger {
    pub entries: BTreeMap<(SiteId, CargoKind), StockEntry>,
}

impl StockLedger {
    #[must_use]
    pub fn get(&self, site: SiteId, cargo: &CargoKind) -> StockEntry {
        self.entries
            .get(&(site, cargo.clone()))
            .copied()
            .unwrap_or_default()
    }

    pub fn entry_mut(&mut self, site: SiteId, cargo: &CargoKind) -> &mut StockEntry {
        self.entries.entry((site, cargo.clone())).or_default()
    }
}

/// One leg of a trip with a countdown and its total (total drives progress fractions in UI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leg {
    pub remaining: u32,
    pub total: u32,
}

impl Leg {
    #[must_use]
    pub fn new(ticks: u32) -> Self {
        Self {
            remaining: ticks,
            total: ticks,
        }
    }

    /// 0.0 at leg start → 1.0 at arrival.
    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            1.0 - self.remaining as f32 / self.total as f32
        }
    }

    /// The same line run the other way from here: what was driven is what is left.
    #[must_use]
    pub(super) fn turned(self) -> Self {
        Self { remaining: self.total.saturating_sub(self.remaining).max(1), total: self.total.max(1) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VehiclePhase {
    Idle,
    ToPickup(Leg),
    Loading(Leg),
    Hauling(Leg),
    Unloading(Leg),
    /// No work: driving back to the home depot. Still free: a new job takes it from where it is.
    Returning(Leg),
}

impl VehiclePhase {
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::ToPickup(_) => "to pickup",
            Self::Loading(_) => "loading",
            Self::Hauling(_) => "hauling",
            Self::Unloading(_) => "unloading",
            Self::Returning(_) => "driving home",
        }
    }

    /// True once cargo is on board (cancel no longer aborts the trip).
    #[must_use]
    pub const fn is_loaded(&self) -> bool {
        matches!(self, Self::Hauling(_) | Self::Unloading(_))
    }
}

/// The trip a busy vehicle is running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub order: OrderId,
    pub source: SiteId,
    pub sink: SiteId,
    pub cargo: CargoKind,
    pub load: u32,
}

/// How a vehicle travels (PLAN-ROADS-v1 RD-7): on roads / off-road, or on rail between yards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VehicleMode {
    #[default]
    Road,
    /// A train: an engine pulling `wagons` (capacity = wagons × wagon load); runs yard → yard on
    /// rail only.
    Rail { wagons: u8 },
    /// A construction machine (MACH-FLEET): drives by road, never loads. `job`: the stop it was
    /// sent to; `None` is its home yard.
    Machine { kind: MachineKind, job: Option<SiteId> },
}

/// Which construction machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, bevy::reflect::Reflect)]
pub enum MachineKind {
    Dozer,
    Excavator,
    Loader,
    Grader,
    /// Belongs to a fire station. It moves no earth and no depot buys it.
    FireEngine,
    /// Rolls the finished surface of a road. It moves no earth.
    Roller,
}

impl MachineKind {
    /// The machines a depot buys.
    pub const ALL: [Self; 5] = [Self::Dozer, Self::Excavator, Self::Loader, Self::Grader, Self::Roller];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dozer => "Bulldozer",
            Self::Excavator => "Excavator",
            Self::Loader => "Front end loader",
            Self::Grader => "Grader",
            Self::FireEngine => "Fire engine",
            Self::Roller => "Road roller",
        }
    }
}

impl VehicleMode {
    #[must_use]
    pub const fn is_rail(self) -> bool {
        matches!(self, Self::Rail { .. })
    }

    #[must_use]
    pub const fn is_machine(self) -> bool {
        matches!(self, Self::Machine { .. })
    }

    /// Bays it claims in its home yard.
    #[must_use]
    pub const fn bays(self) -> usize {
        match self {
            Self::Road => 1,
            Self::Rail { .. } => 0,
            Self::Machine { .. } => 2,
        }
    }

    /// Where a vehicle without a job drives to: a sent machine its stop, all others home.
    #[must_use]
    pub const fn drive_goal(self, home: SiteId) -> SiteId {
        match self {
            Self::Machine { job: Some(stop), .. } => stop,
            _ => home,
        }
    }

    /// Load / unload time multiplier (a train loads wagon by wagon).
    #[must_use]
    pub fn handling_mul(self) -> u32 {
        match self {
            Self::Road | Self::Machine { .. } => 1,
            Self::Rail { wagons } => 1 + u32::from(wagons) / 4,
        }
    }
}

/// The accepted road geometry and confirmed cursor for an in-progress truck leg.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadTrip {
    pub points_m: Vec<[f32; 2]>,
    pub accepted_revision: u64,
    pub(super) pair: (SiteId, SiteId),
    pub(super) pose_m: [f32; 2],
    pub(crate) segment: usize,
    pub(crate) segment_offset_m: f64,
    pub(super) driven_m: f64,
    pub(super) length_m: f64,
    pub(super) delay_ticks: u32,
    pub(super) held: bool,
    #[serde(default)]
    pub(crate) generation: u64,
    #[serde(default)]
    pub(crate) provenance: Vec<crate::economy::logistics::routes::RoadSpan>,
    #[serde(default)]
    pub(crate) caps_mps: Vec<f32>,
    #[serde(default)]
    pub(crate) is_suffix: bool,
    /// Distance driven on earlier accepted segments before the local suffix began.
    #[serde(default)]
    pub(super) prior_driven_m: f64,
    #[serde(default)]
    pub hold_reason: Option<super::suffix::SuffixFailure>,
    /// Waiting for its turn past a wreck or work on the road.
    #[serde(default)]
    pub at_wreck: bool,
}

impl RoadTrip {
    #[must_use]
    pub fn pair(&self) -> (SiteId, SiteId) {
        self.pair
    }

    #[must_use]
    pub fn confirmed_pose_m(&self) -> [f32; 2] {
        self.pose_m
    }

    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.length_m > 0.0 {
            (self.driven_m / self.length_m).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    #[must_use]
    pub fn cumulative_driven_m(&self) -> f64 { self.prior_driven_m + self.driven_m }

    /// Not left yet: queued at the gate (or waiting for a way) where the trip begins.
    #[must_use]
    pub fn waiting_to_pull_out(&self) -> bool {
        (self.delay_ticks > 0 || self.held) && self.cumulative_driven_m() <= 0.0
    }

    #[must_use]
    pub fn is_held(&self) -> bool {
        self.held
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: VehicleId,
    pub owner: OwnerId,
    pub class_mask: CargoClassMask,
    pub capacity_units: u32,
    pub speed_mps: f32,
    pub home: SiteId,
    /// Last site reached (pickup origin for the next deadhead leg).
    pub at: SiteId,
    pub phase: VehiclePhase,
    pub assignment: Option<Assignment>,
    /// Road (trucks) unless a train.
    #[serde(default)]
    pub mode: VehicleMode,
    /// A loaded train held at its yard by the signals (opposing train on the single track, or
    /// the one ahead not a headway clear yet).
    #[serde(default)]
    pub signal_hold: bool,
    /// Route checks a loaded vehicle has failed at its source in a row (the road to the sink
    /// broke after loading). Past [`super::sim::NO_ROUTE_GIVE_UP`] it puts
    /// the load back and frees itself for orders it can reach.
    #[serde(default)]
    pub no_route_retries: u16,
    /// Authoritative travel cursor for a managed road leg. Older saves have no accepted route.
    #[serde(default)]
    pub road_trip: Option<RoadTrip>,
    /// Where the truck stopped when its last managed trip ended (m). A job site can vanish while a
    /// truck stands at it or drives back from it (finished road works); the next trip starts here,
    /// not at whatever site the ledger books the truck to.
    #[serde(default)]
    pub stands_m: Option<[f32; 2]>,
    /// A managed legacy intersite leg has elapsed travel but no provable historical pose.
    /// It is held with its assignment and claims; neither movement nor spatial readers may guess.
    #[serde(default)]
    pub unknown_legacy_held: bool,
    /// The line `(from, to)` a train called back runs along. Its booking names only the yard it
    /// goes to, so without this it would leave the track and appear there. Cleared on arrival.
    #[serde(default)]
    pub turned_back: Option<(SiteId, SiteId)>,
}

/// [`Vehicle::stands_away_from`] for a stopping place `stands_m`.
pub(super) fn stands_away(stands_m: Option<[f32; 2]>, site_m: [f32; 2]) -> Option<[f32; 2]> {
    /// Farther than any yard bay or unload tile of a site (m).
    const AWAY_M: f32 = 200.0;
    stands_m.filter(|s| (s[0] - site_m[0]).hypot(s[1] - site_m[1]) > AWAY_M)
}

impl Vehicle {
    #[must_use]
    pub fn is_free(&self) -> bool {
        // A train called back is out on the line: it takes work again once it is in a yard.
        // A machine never takes a job.
        !self.unknown_legacy_held && self.turned_back.is_none() && !self.mode.is_machine()
            && matches!(self.phase, VehiclePhase::Idle | VehiclePhase::Returning(_)) && self.assignment.is_none()
    }

    /// Held where it stands without a way on being found yet, or with none because the ground
    /// under it closed: no use for a new job.
    #[must_use]
    pub fn boxed_in(&self) -> bool {
        self.road_trip.as_ref().is_some_and(|t| t.held && t.hold_reason != Some(super::suffix::SuffixFailure::NoRoute))
    }

    /// The higher ground a truck drives to, or waits on, because of a flood
    /// ([`super::sim::flood_shelter`]). Only a truck is turned round for a place; a train is
    /// turned round along a line.
    #[must_use]
    pub fn shelter_stop(&self) -> Option<SiteId> {
        self.turned_back.filter(|l| !self.mode.is_rail() && l.0 == l.1).map(|l| l.1)
    }

    /// Standing on the higher ground it was sent to.
    #[must_use]
    pub fn in_shelter(&self) -> bool {
        self.shelter_stop().is_some()
            && self.road_trip.as_ref().is_some_and(|t| !t.points_m.is_empty() && t.segment + 1 >= t.points_m.len())
    }

    /// Held on a job with no way on, and not already bringing its load back. An empty truck also
    /// gives up its job when the ground under it closed: someone else can fetch that load.
    #[must_use]
    pub fn can_turn_back(&self) -> bool {
        use super::suffix::SuffixFailure::{BlockedOccupied, NoRoute};
        let empty = matches!(self.phase, VehiclePhase::ToPickup(_));
        !self.unknown_legacy_held
            && self.turned_back.is_none()
            && matches!(self.phase, VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_))
            && self.assignment.as_ref().is_some_and(|a| a.source != a.sink)
            && self.road_trip.as_ref().is_some_and(|t| {
                t.held && (t.hold_reason == Some(NoRoute) || empty && t.hold_reason == Some(BlockedOccupied))
            })
    }

    /// The site pair this vehicle is driving between now, and how far along it is.
    #[must_use]
    pub fn driving(&self) -> Option<((SiteId, SiteId), Leg)> {
        match (self.phase, &self.assignment) {
            (VehiclePhase::ToPickup(l), Some(a)) => Some(((self.at, a.source), l)),
            (VehiclePhase::Hauling(l), Some(a)) => Some((self.turned_back.unwrap_or((a.source, a.sink)), l)),
            (VehiclePhase::Returning(l), None) => {
                Some((self.turned_back.unwrap_or((self.at, self.mode.drive_goal(self.home))), l))
            }
            _ => None,
        }
    }

    /// The yard a vehicle turned round for, while it is still on its way there: a called-back
    /// train, or a truck bringing its load back. `None` on an ordinary trip.
    #[must_use]
    pub fn turned_back_to(&self) -> Option<SiteId> {
        if self.shelter_stop().is_some() {
            return None;
        }
        let loaded_back = matches!(&self.assignment, Some(a) if a.source == a.sink)
            && matches!(self.phase, VehiclePhase::Hauling(_));
        (self.turned_back.is_some() || loaded_back).then(|| self.called_back_to())
    }

    /// The yard a train called back is bound for: where its load is booked, or, empty, the yard
    /// it set out from.
    pub(super) fn called_back_to(&self) -> SiteId {
        self.assignment.as_ref().map_or(self.at, |a| a.sink)
    }

    /// End the managed trip where the truck is.
    pub(super) fn stop_trip(&mut self) {
        if let Some(trip) = self.road_trip.take() {
            self.stands_m = Some(trip.pose_m);
        }
    }

    /// Where the truck stands when that is not at its site (`site_m`): out on the road after its
    /// job site vanished. A truck in its depot's yard is at its site.
    #[must_use]
    pub fn stands_away_from(&self, site_m: [f32; 2]) -> Option<[f32; 2]> {
        stands_away(self.stands_m, site_m)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderKind {
    /// Continuous: keep the sink's draw demand satisfied from the source.
    StandingLine,
    /// One-off: deliver `quantity`, then complete and release vehicles.
    OneOffRun { quantity: u32 },
}

impl OrderKind {
    #[must_use]
    pub const fn is_standing(&self) -> bool {
        matches!(self, Self::StandingLine)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WaitReason {
    /// Every compatible vehicle of the owner is busy.
    NoVehicles,
    /// Owner has no vehicle able to carry this cargo class at all.
    NoCompatibleVehicle,
    /// Source has no unreserved stock.
    SourceEmpty,
    /// Travel model reports no route source → sink.
    Unreachable,
    /// Standing line: sink publishes no draw demand for this cargo.
    NoDemand,
    /// Order's vehicle cap is reached; more trips wait for those trucks.
    VehicleCap,
    /// Batching: the sink is not short and the source / deficit does not yet fill a truck.
    FillingLoad,
    /// Source or sink is held by a faction hostile to the owner: no new trips until that changes.
    HostileSite,
}

impl WaitReason {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NoVehicles => "no free vehicles",
            Self::NoCompatibleVehicle => "no compatible vehicle",
            Self::SourceEmpty => "source empty",
            Self::Unreachable => "no route",
            Self::NoDemand => "no demand at sink",
            Self::VehicleCap => "vehicle cap reached",
            Self::FillingLoad => "waiting for a full load",
            Self::HostileSite => "site is hostile",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FailReason {
    SiteRemoved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderStatus {
    /// Created, not yet evaluated by an allocation pass.
    Pending,
    /// Has trips in flight or just got vehicles.
    Active,
    /// Needs trips but cannot get them right now.
    Waiting(WaitReason),
    /// Standing line with a satisfied demand — nothing to do.
    Idle,
    Paused,
    /// No new trips; loaded vehicles finish delivering.
    Cancelling,
    Cancelled,
    Completed,
    Failed(FailReason),
}

impl OrderStatus {
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Cancelled | Self::Completed | Self::Failed(_))
    }

    /// May the allocator hand this order new vehicles?
    #[must_use]
    pub const fn accepts_trips(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Active | Self::Waiting(_) | Self::Idle
        )
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Pending => "pending".into(),
            Self::Active => "active".into(),
            Self::Waiting(r) => format!("waiting: {}", r.label()),
            Self::Idle => "idle (supplied)".into(),
            Self::Paused => "paused".into(),
            Self::Cancelling => "cancelling".into(),
            Self::Cancelled => "cancelled".into(),
            Self::Completed => "completed".into(),
            Self::Failed(FailReason::SiteRemoved) => "failed: site removed".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStats {
    pub delivered: u32,
    /// Assigned or loaded, not yet unloaded.
    pub in_flight: u32,
    pub trips_done: u32,
    pub trips_in_flight: u32,
    /// Cargo lost to aborted trips (site removed mid-haul, source shrank under a pickup).
    pub lost: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub id: OrderId,
    pub owner: OwnerId,
    pub kind: OrderKind,
    pub source: SiteId,
    pub sink: SiteId,
    pub cargo: CargoKind,
    pub priority: Priority,
    /// Max vehicles this order may hold at once (`None` = whole pool).
    pub vehicle_cap: Option<u32>,
    pub status: OrderStatus,
    pub created_tick: Tick,
    pub finished_tick: Option<Tick>,
    pub stats: OrderStats,
    /// Consecutive ticks with unmet need and no new vehicle (drives aging).
    pub waiting_ticks: u32,
    /// Standing-line hysteresis: true between reorder trigger and reaching buffer target.
    pub refilling: bool,
    /// Made by auto supply. Missing in older saves, which reads as made by hand so a player
    /// line is never taken away.
    #[serde(default)]
    pub auto_made: bool,
}

impl Order {
    /// One-off: undelivered and unassigned quantity.
    #[must_use]
    pub fn run_remaining(&self) -> u32 {
        match self.kind {
            OrderKind::OneOffRun { quantity } => quantity
                .saturating_sub(self.stats.delivered)
                .saturating_sub(self.stats.in_flight),
            OrderKind::StandingLine => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ConsumerKind {
    Front,
    Depot,
    Construction,
    Unit,
    Plant,
}

impl ConsumerKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Depot => "depot",
            Self::Construction => "construction",
            Self::Unit => "unit",
            Self::Plant => "plant",
        }
    }

    /// Whether the order sim itself draws `draw_rate_per_min` out of the site's stock.
    ///
    /// Plants, construction sites and fronts meter their own consumption (the plant's flow-node
    /// buffer, reconciled by the plant stock bridge; the construction manifest's `ConsumeStock`; the
    /// front's kg-accurate formation draw, `combat::supply::draw_front_supply_system`). For them the
    /// published rate drives health, time-to-empty and truck sizing only: drawing it here as well
    /// would consume the same units twice.
    #[must_use]
    pub const fn drawn_by_order_sim(self) -> bool {
        !matches!(self, Self::Plant | Self::Construction | Self::Front)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DemandHealth {
    #[default]
    Satisfied,
    /// Projected stock below reorder point.
    Low,
    /// Nothing on hand while drawing.
    Starving,
}

impl DemandHealth {
    /// 0 satisfied, 1 low, 2 starving — for urgency sorting.
    #[must_use]
    pub const fn severity(self) -> u8 {
        match self {
            Self::Satisfied => 0,
            Self::Low => 1,
            Self::Starving => 2,
        }
    }
}

/// A consumer's published need (fronts, depots, construction sites, units).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawDemand {
    pub site: SiteId,
    pub cargo: CargoKind,
    pub consumer: ConsumerKind,
    /// High watermark — refills aim here.
    pub buffer_target: u32,
    /// Low watermark — a standing line starts refilling when projected stock drops below.
    pub reorder_point: u32,
    /// Modelled consumption drawn from on-hand stock.
    pub draw_rate_per_min: u32,
    pub priority: Priority,
    pub health: DemandHealth,
    pub starved_ticks: u64,
    /// Ticks without a standing line serving this `(site, cargo)` (DEC-10 advert urgency).
    pub unmet_ticks: u64,
    pub consumed_total: u64,
    /// Units drawn but not satisfied by on-hand stock.
    pub shortfall_total: u64,
    /// Integer draw accumulator (units × ticks_per_minute).
    pub draw_accum: u64,
}
