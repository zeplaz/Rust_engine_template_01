//! **Combat / front domain** (fleet `front`, PLAN-FRONT-COMBAT-v1 — `src/dev/plan_front_combat_v1.md`).
//!
//! Pure, headless, deterministic cores live here; Bevy systems are thin wrappers.
//! Attaches to authoritative fields: `ChunkStrategicOverlay` (control / threat), `FrontlineState`,
//! construction sites (fortification), the `Zone` pass (formation presence). No second field store.
//!
//! **LOOP-06 dependency tier — Combat:** gameplay combat systems run in
//! [`StrategicFieldPipeline::ZoneAndReadModel`](crate::strategic::StrategicFieldPipeline) after the
//! logistics spine (`NetworkFlow`) and env weather gate — see
//! [`configure_sim_dependency_tier_edges`](crate::systems::chunk_environment_set::configure_sim_dependency_tier_edges)
//! (env → logistics → **combat** → AI).

use bevy::prelude::*;

pub mod balance;
pub mod ballistics;
pub mod ballistic_present;
pub mod flight_kinematics;
pub mod air_vehicle_catalog;
pub mod missile_catalog;
pub mod blast_casualties;
pub mod magazine_loss;
pub mod capability_toe;
pub mod drone_doctrine;
pub mod drone_missions;
pub mod drone_supply;
pub mod events;
pub mod present;
pub mod symbology;
pub mod formation;
pub mod formation_members;
pub mod formation_parts;
pub mod fortification;
pub mod front_stock_pool;
pub mod tier_handoff;
pub mod toe_demand;
pub mod toe_refill;
pub mod front;
pub mod missile_supply;
pub mod fire_mission;
pub mod warheads;
pub mod air_defense;
pub mod orders;
pub mod personnel_supply;
pub mod pressure;
pub mod supply;
pub mod relax;
pub mod resolve;
pub mod theater;
pub mod weather;
pub mod weather_poll_sites;

pub use balance::{
    load_front_balance, load_front_balance_from_path, parse_front_balance, FortKind,
    FortificationProfile, FrontBalance, UnitKind, UnitProfile, FRONT_BALANCE_RON,
};
pub use front::{
    classify_cell, condense_front_cells, derive_fronts, flood_ownership_regions, CellOwnership,
    ControlGrid, FrontCell, FrontDerivation, FrontDeriveCache, FrontPolyline, FrontSegment, Hostility,
};
pub use relax::{control_relaxation_system, relax_step, ControlRelaxation, RelaxCell, RelaxGrid, RelaxParams};
pub use theater::{
    assign_stable_ids, derive_theaters_system, partition_segments, Theater, TheaterBook, TheaterCandidate, TheaterId,
};
pub use fortification::{
    fort_kind_of, plan_fortification_rows, plan_fortification_rows_with_analysis,
    prefer_chokepoint_origin, prefer_defensible_origin, rebuild_fortification_index_system,
    FortificationIndex, FortifyRow,
};
pub use pressure::{
    score_cell, score_pressure_points_system, score_theater, CellFields, PressureDrivers, PressureKind, PressurePoint,
    PressurePointBook,
};
pub use formation::{
    advance_combat_clock_system, advance_formations_system, dig_in_system, formation_supply_system,
    restore_saved_formations_system, spawn_formation, sync_formation_zones_system, CombatClock, Formation,
    FormationFireZone, FormationId, FormationLoad, FormationLoadQueue, FormationRoster, Posture, SavedFormation,
    SavedFormations,
};
pub use formation_parts::{
    formation_parts_system, living_members, member_heading, visible_body_count, FormationCondition, FormationLoss,
    LostParts, MemberDamage, RunningGear, SavedCondition, VehiclePart,
};
pub use formation_members::{
    assign_member_slots_system, assign_slots_by_cost, bounding_overwatch_pairs,
    bounding_overwatch_tick_system, despawn_orphan_members_system, flip_overwatch_roles,
    member_count_for_kind, slot_offset_for, spawn_formation_members, spawn_formation_with_members,
    steer_members_to_slots_system, FormationMember, FormationOverwatchClock, OverwatchRole,
    OVERWATCH_FLIP_INTERVAL_S,
};
pub use orders::{
    apply_deployment_order, execute_deployment_orders_system, order_for_pressure_point, DeploymentKind,
    expand_compound_orders, DeploymentOrder, DeploymentOrderId, DeploymentOrderQueue, DeploymentOutcomes, DeploymentReject, EnqueueError,
    FortifyPlans, OrderEffect, OutcomeRecord,
};
pub use resolve::{combat_resolve_system, resolve_step, Combatant, Outcome};
pub use events::{
    collect_combat_events, write_combat_event_stream, CombatEvent, FormationDestroyed,
};
pub use present::{
    present_combat_events_system, CombatContactFlashBook, ContactFlash, CONTACT_FLASH_HOLD_TICKS,
};
pub use symbology::{Affiliation, SymbolFrame, SymbolStatus, UnitSymbol};
pub use blast_casualties::{BlastCasualtyQueue, BlastStrike};
pub use weather::{
    artillery_weather_stamp, engagement_visibility_scale, ArtilleryWeatherDump,
};
pub use weather_poll_sites::gather_weather_poll_sites;
pub use drone_missions::{
    apply_drone_sortie_launches_system, apply_missile_sortie_launches_system,
    publish_mission_sense_frame_system, pulse_drone_sorties, step_drone_missions_system, AirOpZone,
    DroneAo, DroneCombatModifiers, DroneMissionDump, DroneMissionKind, DronePackage,
    script_group_package_intents, DroneRole, DroneSortieLaunch, DroneSortieLaunchQueue, MissionBook,
    MissionIntent, MissionIntentQueue, MissionSenseFrame,
};
pub use drone_doctrine::{doctrine_preferred_role, FactionDroneDoctrine};
pub use capability_toe::{
    load_capability_toe_registry, CapabilityToeRegistry, MissileClass, CAPABILITY_TOE_RON,
};
pub use drone_supply::DroneCargoDemandBook;
pub use ballistics::{
    BallisticFlightBook, BallisticKind, BallisticsPlugin, FlightGuideQueue, FlightKillQueue,
    FlightKillReason, FlightKillRequest, FlightLaunchQueue, FlightLaunchRequest, InterceptorKind,
};
pub use air_defense::{
    flight_class_short, format_air_pill_line, format_air_tray_body, AirAltitudeBand, AirAttackMode,
    AirAttackPlanner, AirCoverageSnapshot, AirDefensePlugin, AirDefenseSiteCommand,
    AirDefenseSiteCommandQueue, AirElevationProfileBook, AirLeakEvent, AirLeakEventLog,
    AirLeakReason, AirPictureSiteRow, AirPictureSnapshot, AirPictureSummary, AirTrackBook,
    AirTrackLifecycle, EngagementBook, InterceptorSite, RadarSite,
};
pub use flight_kinematics::{FlightClass, FlightPhase};
pub use air_vehicle_catalog::{
    AirVehicleCatalog, AirVehicleDef, AirVehicleFlightStats, AirVehicleSlot, AIR_VEHICLES_RON,
};
pub use missile_catalog::{AirDefenseCounters, MissileCatalogPlugin};
pub use ballistic_present::BallisticPresentFrame;
pub use missile_supply::{
    pulse_missile_sorties, MissileSortieLaunch, MissileSortieLaunchQueue, MissileCargoDemandBook,
    MissilePackage, MissileSortieDump,
};
pub use warheads::{
    apply_cep_offset, apply_strike_orders_system, load_warheads, StrikeOrder, StrikeOrderQueue,
    WarheadCatalog, WarheadDef, WARHEADS_RON,
};
pub use fire_mission::{
    FireCapable, FireMissionPlugin, StrikePackageBook, StrikePackageIntent,
    StrikePackageIntentQueue,
};
pub use personnel_supply::PersonnelRestockBook;
pub use front_stock_pool::{rebuild_front_stock_pool_system, FrontStockPoolFrame};
pub use toe_demand::publish_toe_cargo_demands_system;
pub use toe_refill::refill_toe_from_front_system;
pub use supply::{
    draw_front_supply_system, formation_draw, front_demand_targets, front_draw_kg_per_s, front_draw_t_per_min,
    publish_front_supply_demands_system, update_front_supply_coverage_system, FrontSupplyCoverage, FrontSupplyDraw,
    FrontSupplyPoint, FrontSupplyPoints, KG_PER_TONNE,
};

/// Load outcome of [`FrontBalance`] (disk error keeps the compiled-in default).
#[derive(Resource, Clone, Debug, Default)]
pub struct FrontBalanceLoadReport {
    pub error: Option<String>,
}

/// Registers front / combat resources and systems. Added by [`crate::strategic::FactionPlugin`].
pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        crate::systems::sim_control::ensure_sim_step_clock(app);
        app.add_plugins(ballistics::BallisticsPlugin);
        app.add_plugins(missile_catalog::MissileCatalogPlugin);
        app.add_plugins(air_defense::AirDefensePlugin);
        app.add_plugins(fire_mission::FireMissionPlugin);
        // What the combat systems read / write but other domains own: declared here so the plugin
        // stands on its own (registering an existing resource or message is a no-op).
        app.init_resource::<crate::construction::BlastCraterBook>()
            .init_resource::<magazine_loss::MagazineLossBook>()
            .add_systems(
                Update,
                magazine_loss::apply_magazine_blast_losses_system
                    .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick),
            )
            .init_resource::<crate::systems::weather::AirOpsTuning>()
            .init_resource::<crate::systems::weather::WeatherPollingStations>()
            .init_resource::<crate::systems::weather::WeatherPollSiteBook>()
            .init_resource::<crate::audio::AudioOneShotQueue>()
            .init_resource::<crate::research::ResearchCapabilityBook>()
            .add_message::<crate::economy::logistics::orders::plugin::LogisticsOrderRequest>();
        app.init_resource::<BallisticPresentFrame>()
            .init_resource::<ballistic_present::BallisticImpactRing>()
            .add_systems(
                Update,
                (
                    ballistic_present::publish_ballistic_present_system,
                    ballistic_present::record_impacts_from_blast_craters,
                    ballistic_present::present_air_defense_kills_system,
                )
                    .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick),
            );
        if !app.world().contains_resource::<WarheadCatalog>() {
            let (catalog, err) = load_warheads();
            if let Some(e) = err {
                warn!("warheads: using compiled-in default ({e})");
            }
            app.insert_resource(catalog);
        }
        app.init_resource::<StrikeOrderQueue>().add_systems(
            Update,
            apply_strike_orders_system
                .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
        if !app.world().contains_resource::<FrontBalance>() {
            let (balance, error) = load_front_balance();
            if let Some(err) = &error {
                warn!("front balance: using compiled-in default ({err})");
            }
            app.insert_resource(balance)
                .insert_resource(FrontBalanceLoadReport { error });
        }
        // FC-2: control relaxes over sim time; the zone pass stops stamping Control zones once this exists.
        app.init_resource::<ControlRelaxation>().add_systems(
            Update,
            control_relaxation_system
                .before(crate::strategic::apply_zones_to_strategic_overlays_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
        // FC-3: theaters follow the derived front.
        app.init_resource::<TheaterBook>().add_systems(
            Update,
            derive_theaters_system
                .after(crate::strategic::derive_frontline_from_control_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
        // FC-4: pressure points over the theaters.
        app.init_resource::<FortificationIndex>()
            .init_resource::<PressurePointBook>()
            .add_systems(
                Update,
                score_pressure_points_system
                    .after(derive_theaters_system)
                    .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
            );
        // FC-6 groundwork: one order queue for UI + AI; fronts publish supply demand to logistics.
        app.init_resource::<DeploymentOrderQueue>()
            .init_resource::<DeploymentOutcomes>()
            .init_resource::<FortifyPlans>()
            .init_resource::<FrontSupplyPoints>()
            .init_resource::<FrontSupplyCoverage>()
            .init_resource::<FrontSupplyDraw>()
            .add_systems(
                Update,
                (
                    publish_front_supply_demands_system.after(derive_theaters_system),
                    update_front_supply_coverage_system.after(publish_front_supply_demands_system),
                    draw_front_supply_system
                        .after(publish_front_supply_demands_system)
                        .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick),
                )
                    .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
            );
        // FC-5: formations. Orders -> supply -> combat -> movement -> zones, all before the relaxation
        // that reads those zones, so a formation's presence this frame is what moves control.
        app.add_systems(
            Update,
            gather_weather_poll_sites
                .before(crate::systems::chunk_environment_set::ChunkEnvironmentSet::Weather)
                .in_set(crate::systems::chunk_environment_set::ChunkEnvironmentSet::Lod),
        );
        app.add_systems(
            Update,
            rebuild_fortification_index_system
                .before(combat_resolve_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
        // A load replaces formations before anything reads them this frame, and before strike tasks
        // are put back, so no command lands on a formation that is being removed.
        app.init_resource::<FormationRoster>()
            .init_resource::<formation::RefitOrders>()
            .init_resource::<FormationLoadQueue>()
            .add_systems(
                Update,
                restore_saved_formations_system
                    .before(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel)
                    .before(fire_mission::hydrate_strike_package_overlay_system),
            );
        // A load must not carry the old world's over; saved books are filled in after this reset.
        {
            use crate::economy::logistics::orders::plugin::reset_demand_book_on_play_load as reset;
            app.add_systems(
                Update,
                (
                    reset::<PersonnelRestockBook>,
                    reset::<MissionBook>,
                    reset::<MissionIntentQueue>,
                    reset::<DroneCombatModifiers>,
                    reset::<DroneSortieLaunchQueue>,
                    reset::<MissileSortieLaunchQueue>,
                    reset::<DeploymentOrderQueue>,
                    reset::<DeploymentOutcomes>,
                    reset::<FortifyPlans>,
                )
                    .after(crate::io::save::drain_play_load_pending_system)
                    .before(crate::io::save::apply_play_hydrate_reset_b_system)
                    .before(crate::io::save::read_formations_on_play_load)
                    .before(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
            );
        }
        app.init_resource::<CombatClock>()
            .init_resource::<ArtilleryWeatherDump>()
            .init_resource::<MissionIntentQueue>()
            .init_resource::<MissionBook>()
            .init_resource::<MissionSenseFrame>()
            .init_resource::<DroneCombatModifiers>()
            .init_resource::<DroneMissionDump>()
            .init_resource::<FactionDroneDoctrine>()
            .init_resource::<DroneCargoDemandBook>()
            .init_resource::<MissileCargoDemandBook>()
            .init_resource::<MissileSortieDump>()
            .init_resource::<MissileSortieLaunchQueue>()
            .init_resource::<DroneSortieLaunchQueue>()
            .init_resource::<BlastCasualtyQueue>()
            .init_resource::<PersonnelRestockBook>()
            .init_resource::<FrontStockPoolFrame>()
            .init_resource::<CapabilityToeRegistry>()
            .add_message::<CombatEvent>()
            .add_message::<FormationDestroyed>()
            .add_message::<FormationLoss>()
            .init_resource::<CombatContactFlashBook>()
            .add_systems(
                Startup,
                capability_toe::load_capability_toe_on_startup,
            )
            .add_systems(
            Update,
            (
                advance_combat_clock_system,
                execute_deployment_orders_system,
                // Sense frame → mission pulse → stock pool → refill → formation feed.
                publish_mission_sense_frame_system,
                step_drone_missions_system,
                rebuild_front_stock_pool_system,
                refill_toe_from_front_system,
                formation_supply_system,
            )
                .chain()
                .before(combat_resolve_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        )
        .add_systems(
            Update,
            blast_casualties::queue_blast_casualties_system
                .before(combat_resolve_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        )
        .add_systems(
            Update,
            (
                apply_missile_sortie_launches_system,
                apply_drone_sortie_launches_system,
            )
                .after(step_drone_missions_system)
                .before(combat_resolve_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        )
        .add_systems(
            Update,
            (
                formation::apply_refits,
                combat_resolve_system,
                present_combat_events_system,
                formation_parts_system,
                advance_formations_system,
                assign_member_slots_system,
                steer_members_to_slots_system,
                bounding_overwatch_tick_system,
                despawn_orphan_members_system,
                dig_in_system,
                sync_formation_zones_system,
            )
                .chain()
                .after(formation_supply_system)
                .before(control_relaxation_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
        app.add_systems(
            Update,
            publish_toe_cargo_demands_system
                .after(publish_front_supply_demands_system)
                .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
        );
    }
}
