//! Order-clock stress only: no physical truck, graph, terrain, or congestion claims.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Load {
    tier: &'static str,
    depots: u32,
    sites: u32,
    fleet: u32,
    orders: u32,
    ticks: u64,
}

// Compact synthetic distances: the allocator asks for arbitrary deadhead legs;
// no all-pairs distance table or graph search is built in this mode.
struct WorkTravel {
    island: SiteId,
    isolated: bool,
    seed: u64,
}
impl TravelModel for WorkTravel {
    fn travel_ticks(&self, a: SiteId, b: SiteId, speed: f32) -> Option<u32> {
        if a == b {
            return Some(0);
        }
        if self.isolated && (a == self.island || b == self.island) {
            return None;
        }
        let lo = u64::from(a.0.min(b.0));
        let hi = u64::from(a.0.max(b.0));
        let metres = 60 + (lo * 17 + hi * 31 + self.seed) % 140;
        Some((metres as f32 / speed).ceil() as u32)
    }
}

fn rng(state: &mut u64) -> u32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*state >> 32) as u32
}
fn cargos() -> [CargoKind; 3] {
    [
        CargoKind::new("Cement"),
        CargoKind::new("Diesel"),
        CargoKind::new("Food"),
    ]
}
fn source(i: u32) -> SiteId {
    SiteId(i + 1)
}
fn site(load: Load, i: u32) -> SiteId {
    SiteId(load.depots + i + 1)
}
fn create_run(
    sim: &mut LogisticsOrderSim,
    from: SiteId,
    to: SiteId,
    cargo: &CargoKind,
    quantity: u32,
    cap: Option<u32>,
) -> OrderId {
    match ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: from,
        sink: to,
        cargo: cargo.clone(),
        quantity,
        priority: Priority::Normal,
        vehicle_cap: cap,
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("unexpected outcome {other:?}"),
    }
}
fn created_line(
    sim: &mut LogisticsOrderSim,
    from: SiteId,
    to: SiteId,
    cargo: &CargoKind,
) -> OrderId {
    match ok(sim.apply(LogisticsOrderCommand::CreateStandingLine {
        owner: OwnerId::PLAYER,
        source: from,
        sink: to,
        cargo: cargo.clone(),
        priority: Priority::High,
        vehicle_cap: Some(2),
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("unexpected outcome {other:?}"),
    }
}
fn add_stock(
    sim: &mut LogisticsOrderSim,
    at: SiteId,
    cargo: &CargoKind,
    n: u32,
    supplied: &mut BTreeMap<CargoKind, u64>,
) {
    ok(sim.apply(LogisticsOrderCommand::AddStock {
        site: at,
        cargo: cargo.clone(),
        amount: n,
    }));
    *supplied.entry(cargo.clone()).or_default() += u64::from(n);
}
fn consume(
    sim: &mut LogisticsOrderSim,
    at: SiteId,
    cargo: &CargoKind,
    n: u32,
    consumed: &mut BTreeMap<CargoKind, u64>,
) {
    let before = sim.stock.get(at, cargo).on_hand;
    ok(sim.apply(LogisticsOrderCommand::ConsumeStock {
        site: at,
        cargo: cargo.clone(),
        amount: n,
    }));
    let after = sim.stock.get(at, cargo).on_hand;
    *consumed.entry(cargo.clone()).or_default() += u64::from(before - after);
}

// Recompute claims from actual assignments independently of the stock ledger
// and verify mass without treating reservations or inbound as additional stock.
fn audit(
    sim: &LogisticsOrderSim,
    supplied: &BTreeMap<CargoKind, u64>,
    consumed: &BTreeMap<CargoKind, u64>,
    previous: &mut BTreeMap<OrderId, (u32, u32, Option<OrderStatus>)>,
) {
    let mut claims: BTreeMap<(SiteId, CargoKind), (u64, u64)> = BTreeMap::new();
    let mut flight: BTreeMap<OrderId, (u64, u32)> = BTreeMap::new();
    let mut mass: BTreeMap<CargoKind, u64> = BTreeMap::new();
    for v in sim.vehicles.values() {
        let Some(a) = &v.assignment else {
            assert!(
                v.is_free(),
                "tick {} unassigned vehicle {:?}",
                sim.tick,
                v.id
            );
            continue;
        };
        assert!(!v.is_free() && !matches!(v.phase, VehiclePhase::Idle));
        assert!(a.load > 0 && a.load <= v.capacity_units);
        assert!(v.class_mask.accepts(a.cargo.class()));
        let order = &sim.orders[&a.order];
        assert!(!order.status.is_terminal());
        assert_eq!(
            (a.source, a.sink, &a.cargo),
            (order.source, order.sink, &order.cargo)
        );
        let units = u64::from(a.load);
        if v.phase.is_loaded() {
            *mass.entry(a.cargo.clone()).or_default() += units;
        } else {
            claims.entry((a.source, a.cargo.clone())).or_default().0 += units;
        }
        claims.entry((a.sink, a.cargo.clone())).or_default().1 += units;
        let f = flight.entry(a.order).or_default();
        f.0 += units;
        f.1 += 1;
    }
    for (key, entry) in &sim.stock.entries {
        assert!(
            entry.reserved_out <= entry.on_hand,
            "tick {} {key:?} oversubscribed",
            sim.tick
        );
        assert_eq!(
            (u64::from(entry.reserved_out), u64::from(entry.inbound)),
            claims.remove(key).unwrap_or_default(),
            "tick {} {key:?} ledger claims",
            sim.tick
        );
        *mass.entry(key.1.clone()).or_default() += u64::from(entry.on_hand);
    }
    assert!(
        claims.values().all(|v| *v == (0, 0)),
        "missing claimed ledger entry"
    );
    for (id, o) in &sim.orders {
        assert_eq!(
            (u64::from(o.stats.in_flight), o.stats.trips_in_flight),
            flight.remove(id).unwrap_or_default(),
            "tick {} order {id:?}",
            sim.tick
        );
        if let Some(cap) = o.vehicle_cap {
            assert!(o.stats.trips_in_flight <= cap);
        }
        assert_eq!(o.stats.lost, 0, "no loss event in this experiment");
        if let OrderKind::OneOffRun { quantity } = o.kind {
            assert!(
                o.stats.delivered + o.stats.in_flight <= quantity,
                "overserved {id:?}"
            );
            if o.status == OrderStatus::Completed {
                assert_eq!(o.stats.delivered, quantity, "partial completion {id:?}");
            }
        }
        if let Some(&(old_delivered, old_trips, terminal)) = previous.get(id) {
            assert!(o.stats.delivered >= old_delivered && o.stats.trips_done >= old_trips);
            if let Some(status) = terminal {
                assert_eq!(
                    (o.status, o.stats.delivered, o.stats.trips_done),
                    (status, old_delivered, old_trips),
                    "terminal order changed: {id:?}"
                );
            }
        }
        previous.insert(
            *id,
            (
                o.stats.delivered,
                o.stats.trips_done,
                o.status.is_terminal().then_some(o.status),
            ),
        );
    }
    assert!(flight.is_empty());
    for (cargo, input) in supplied {
        assert_eq!(
            mass.get(cargo).copied().unwrap_or(0) + consumed.get(cargo).copied().unwrap_or(0),
            *input,
            "tick {} material {cargo:?}",
            sim.tick
        );
    }
}

// Process working-set high-water mark includes all test-process allocations.
#[cfg(windows)]
fn process_peak_bytes() -> Option<u64> {
    #[repr(C)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        values: [usize; 8],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
    }
    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut Counters,
            size: u32,
        ) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut counters = Counters {
        cb: size,
        page_fault_count: 0,
        values: [0; 8],
    };
    // The API writes into the correctly sized PROCESS_MEMORY_COUNTERS buffer.
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.values[0] as u64)
}

#[cfg(target_os = "linux")]
fn process_peak_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    kib.checked_mul(1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_peak_bytes() -> Option<u64> {
    None
}

const LARGE_ORDER_HOST_LIMIT: std::time::Duration = std::time::Duration::from_secs(600);
const SOAK_PROCESS_PEAK_LIMIT: u64 = 1024 * 1024 * 1024;

fn large_order_tier(load: Load) -> bool {
    matches!(load.tier, "region" | "soak")
}

fn check_large_order_deadline(load: Load, start: std::time::Instant) {
    if large_order_tier(load) {
        assert!(
            start.elapsed() < LARGE_ORDER_HOST_LIMIT,
            "{} incomplete: exceeded 600-second host limit", load.tier
        );
    }
}

fn check_soak_process_peak(load: Load) {
    if load.tier == "soak" {
        let peak = process_peak_bytes().expect("Soak incomplete: process peak unavailable");
        assert!(peak <= SOAK_PROCESS_PEAK_LIMIT, "Soak incomplete: process peak exceeded 1 GiB");
    }
}

fn report(load: Load, seed: u64, kind: &str, tick: u64, data: serde_json::Value) {
    super::emit_scale(
        kind,
        seed,
        load.tier,
        "orders",
        "mixed_workload",
        tick,
        data,
    );
}

fn mixed_workload_inner(load: Load, seed: u64, progress: &std::cell::Cell<u64>) {
    let start = std::time::Instant::now();
    let mut sim = LogisticsOrderSim::new(SimConfig {
        keep_finished_ticks: load.ticks + 1,
        max_events: (load.orders + load.depots * 2 + 16) as usize,
        ..cfg()
    });
    let mut seed_state = seed;
    let materials = cargos();
    let mut supplied = BTreeMap::new();
    let mut consumed = BTreeMap::new();
    let mut previous = BTreeMap::new();
    for i in 0..load.depots {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: source(i),
            name: format!("depot {i}"),
        }));
    }
    for i in 0..load.sites {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: site(load, i),
            name: format!("worksite {i}"),
        }));
        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
            site: site(load, i),
            priority: if i % 2 == 0 { 15 } else { 4 },
        }));
    }
    for i in 0..load.fleet {
        ok(sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home: source(i % load.depots),
            class_mask: if i % 3 == 0 {
                CargoClassMask::TANKER
            } else {
                CargoClassMask::FREIGHT
            },
            capacity_units: 12,
            speed_mps: 10.0,
        }));
    }

    let island = site(load, load.sites - 2);
    let full = site(load, load.sites - 1);
    let mut travel = WorkTravel {
        island,
        isolated: true,
        seed,
    };
    let mut required: BTreeMap<(SiteId, CargoKind), u32> = BTreeMap::new();
    // Include deterministic control rows within the initial concurrent-order target.
    let starved = create_run(
        &mut sim,
        source(0),
        site(load, 0),
        &materials[1],
        20,
        Some(1),
    );
    let unreachable = create_run(&mut sim, source(1), island, &materials[0], 20, Some(1));
    required.insert((source(0), materials[1].clone()), 20);
    required.insert((source(1), materials[0].clone()), 20);
    add_stock(&mut sim, full, &materials[2], 20, &mut supplied);
    ok(sim.apply(LogisticsOrderCommand::PublishDemand {
        site: full,
        cargo: materials[2].clone(),
        consumer: ConsumerKind::Construction,
        buffer_target: 20,
        reorder_point: 10,
        draw_rate_per_min: 0,
        priority: Priority::High,
    }));
    let standing = created_line(&mut sim, source(2), full, &materials[2]);
    for i in 0..load.orders - 3 {
        if i % 256 == 0 {
            check_large_order_deadline(load, start);
            check_soak_process_peak(load);
        }
        let by = source(rng(&mut seed_state) % load.depots);
        // Explicitly cover all work sites before repeating, with unequal order counts by zone.
        let at = site(load, i % (load.sites - 2));
        let cargo = &materials[(i % 3) as usize];
        let qty = 12 + rng(&mut seed_state) % 13;
        create_run(&mut sim, by, at, cargo, qty, Some(1 + i % 3));
        *required.entry((by, cargo.clone())).or_default() += qty;
    }
    for ((depot, cargo), n) in &required {
        if (*depot, cargo) != (source(0), &materials[1]) {
            add_stock(&mut sim, *depot, cargo, (n / 3).max(12), &mut supplied);
        }
    }
    // The standing buffer must remain full without a new reservation.
    assert_eq!(sim.orders.len(), load.orders as usize);
    let window_ticks = [
        1,
        20,
        40,
        80,
        load.ticks / 6,
        load.ticks / 3,
        load.ticks / 2,
        load.ticks,
    ];
    let registered_depots = sim.sites.keys().filter(|id| id.0 <= load.depots).count();
    assert_eq!(registered_depots, load.depots as usize);
    assert_eq!(sim.sites.len() - registered_depots, load.sites as usize);
    assert_eq!(sim.vehicles.len(), load.fleet as usize);
    let actual = serde_json::json!({
        "nodes":0,"edges":0,"directed_edges":0,"depots":registered_depots,
        "sites":sim.sites.len()-registered_depots,"fleet":sim.vehicles.len(),
        "orders":sim.orders.len(),"tiles":0
    });
    let setup_wall = start.elapsed();
    report(
        load,
        seed,
        "manifest",
        0,
        serde_json::json!({
            "actual":actual,"targets":{"depots":load.depots,"sites":load.sites,"fleet":load.fleet,"orders":load.orders},
            "expected_windows":window_ticks.len(),"window_ticks":window_ticks,"planned_ticks":load.ticks,"units":"one sim tick = one simulated second",
            "materials":["Cement","Diesel","Food"],
            "setup_ms":setup_wall.as_secs_f64()*1000.0,
            "host_limit_seconds":if large_order_tier(load) { Some(LARGE_ORDER_HOST_LIMIT.as_secs()) } else { None },
            "process_peak_limit_bytes":if load.tier == "soak" { Some(SOAK_PROCESS_PEAK_LIMIT) } else { None },
            "unsupported":["physical_pos","actual_road_distance","trip_latency","congestion","allocator_only_memory"],
            "replay_command":format!("$env:ROAD_LAB_SEED='{}'; powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_{}_orders -- --{}nocapture --test-threads=1",
                seed,load.tier,if load.tier == "smoke" { "" } else { "ignored --" })
        }),
    );
    let mut previous_trips = 0u64;
    let mut previous_delivered = [0u64; 3];
    let mut previous_window = 0u64;
    let mut cancelled = Vec::new();
    let mut peak_backlog = 0;
    let mut refill_seen = false;
    let mut drained_at = None;
    let mut waiting_seen = std::collections::BTreeSet::new();
    let mut prior_zone_trips = [0u64; 2];
    let mut burst_orders = 0u32;
    let mut peak_active = sim.orders.len();
    let mut production_wall = std::time::Duration::ZERO;
    let mut audit_wall = std::time::Duration::ZERO;
    let mut metrics_wall = std::time::Duration::ZERO;
    for tick in 1..=load.ticks {
        progress.set(tick);
        check_large_order_deadline(load, start);
        // A cancellation while a truck is loaded: it must finish its loaded trip
        // while an unloaded or waiting order releases its claim immediately.
        if tick == 5 {
            let loaded = sim
                .vehicles
                .values()
                .find(|v| v.phase.is_loaded())
                .and_then(|v| v.assignment.as_ref())
                .map(|a| a.order);
            let unloaded = sim
                .vehicles
                .values()
                .find(|v| !v.phase.is_loaded())
                .and_then(|v| v.assignment.as_ref())
                .map(|a| a.order)
                .or_else(|| {
                    sim.orders
                        .values()
                        .find(|o| {
                            o.status.accepts_trips()
                                && o.id != starved
                                && o.id != unreachable
                                && o.id != standing
                                && o.stats.trips_in_flight == 0
                        })
                        .map(|o| o.id)
                });
            for id in [loaded, unloaded].into_iter().flatten() {
                if !cancelled.contains(&id) {
                    ok(sim.apply(LogisticsOrderCommand::Cancel { order: id }));
                    cancelled.push(id);
                }
            }
            assert!(
                loaded.is_some(),
                "load cancellation control was not exercised"
            );
            assert!(
                unloaded.is_some(),
                "waiting/pickup cancellation control was not exercised"
            );
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"cancel", "orders":cancelled.iter().map(|id| id.0).collect::<Vec<_>>() }),
            );
        }
        if tick == 10 {
            for k in 0..load.depots * 2 {
                let at = site(load, k % (load.sites - 2));
                create_run(
                    &mut sim,
                    source(k % load.depots),
                    at,
                    &materials[(k % 3) as usize],
                    24,
                    Some(2),
                );
                burst_orders += 1;
            }
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"burst","orders":burst_orders}),
            );
        }
        if tick == 20 {
            for i in 0..load.sites {
                ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
                    site: site(load, i),
                    priority: if i % 2 == 0 { 4 } else { 15 },
                }));
            }
            // Recover a depleted source, but still finite.
            add_stock(&mut sim, source(0), &materials[1], 12, &mut supplied);
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"priority_reverse_and_partial_resupply"}),
            );
        }
        if tick == 30 {
            consume(&mut sim, full, &materials[2], 15, &mut consumed);
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"buffer_draw", "units":15}),
            );
        }
        if tick == 40 {
            travel.isolated = false;
            for d in 0..load.depots {
                for cargo in &materials {
                    let n = required
                        .get(&(source(d), cargo.clone()))
                        .copied()
                        .unwrap_or(0)
                        + 96
                        + 48 * load.depots;
                    add_stock(&mut sim, source(d), cargo, n, &mut supplied);
                }
            }
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"restore_and_finite_resupply"}),
            );
        }
        if tick == 80 {
            for i in 0..load.sites - 2 {
                for cargo in &materials {
                    consume(&mut sim, site(load, i), cargo, 2, &mut consumed);
                }
            }
            report(
                load,
                seed,
                "event",
                tick,
                serde_json::json!({"event":"worksite_draw"}),
            );
        }

        let tick_start = std::time::Instant::now();
        sim.tick(&travel);
        production_wall += tick_start.elapsed();
        check_large_order_deadline(load, start);
        // Region retains the complete independent ledger and assignment audit
        // at checkpoints. Small and City retain their per-tick audit.
        let region = large_order_tier(load);
        let audit_now = !region || tick <= 80 || tick % 32 == 0 || window_ticks.contains(&tick);
        if audit_now {
            let audit_start = std::time::Instant::now();
            audit(&sim, &supplied, &consumed, &mut previous);
            audit_wall += audit_start.elapsed();
        }
        let metrics_start = std::time::Instant::now();
        if tick == 1 {
            assert_eq!(
                sim.orders[&starved].status,
                OrderStatus::Waiting(WaitReason::SourceEmpty)
            );
            assert_eq!(
                sim.orders[&unreachable].status,
                OrderStatus::Waiting(WaitReason::Unreachable)
            );
            assert_eq!(sim.orders[&standing].status, OrderStatus::Idle);
        }
        if tick <= 29 {
            assert_eq!(sim.stock.get(full, &materials[2]).projected(), 20);
            assert_eq!(sim.orders[&standing].stats.trips_in_flight, 0);
        }
        let full_stock = sim.stock.get(full, &materials[2]);
        assert!(
            full_stock.projected() <= 20,
            "standing line oversaturated buffer"
        );
        // A 15-unit draw from 20 creates one full 12-unit load. The remaining
        // 3-unit deficit is intentionally batched above reorder_point = 10.
        // Check the production policy rather than requiring exact saturation.
        if tick >= 30
            && !refill_seen
            && full_stock.on_hand == 17
            && full_stock.inbound == 0
            && sim.orders[&standing].status == OrderStatus::Waiting(WaitReason::FillingLoad)
        {
            assert!(sim.orders[&standing].stats.trips_done > 0);
            assert_eq!(full_stock.inbound, 0);
            refill_seen = true;
            ok(sim.apply(LogisticsOrderCommand::Cancel { order: standing }));
            cancelled.push(standing);
        }
        // Region peaks and drain observation are sampled at checkpoints.
        // Completion latencies remain exact.
        let metrics_now = !region || tick <= 80 || tick % 32 == 0 || window_ticks.contains(&tick);
        if metrics_now {
            check_soak_process_peak(load);
            let mut wait_reasons = BTreeMap::new();
            let mut oldest_wait = 0u64;
            let mut longest_wait_streak = 0u64;
            let mut backlog = 0usize;
            let mut active = 0usize;
            let mut zone_trips = [0u64; 2];
            let mut trips = 0u64;
            let mut delivered = [0u64; 3];
            let mut completed = 0usize;
            for o in sim.orders.values() {
                if !o.status.is_terminal() {
                    active += 1;
                }
                if o.status == OrderStatus::Completed {
                    completed += 1;
                }
                if let OrderStatus::Waiting(reason) = o.status {
                    backlog += 1;
                    *wait_reasons.entry(reason.label()).or_insert(0u32) += 1;
                    waiting_seen.insert(reason.label());
                    oldest_wait = oldest_wait.max(sim.tick - o.created_tick);
                    longest_wait_streak = longest_wait_streak.max(u64::from(o.waiting_ticks));
                }
                zone_trips[((o.sink.0 - load.depots - 1) % 2) as usize] +=
                    u64::from(o.stats.trips_done);
                trips += u64::from(o.stats.trips_done);
                let cargo = materials
                    .iter()
                    .position(|c| c == &o.cargo)
                    .expect("registered material");
                delivered[cargo] += u64::from(o.stats.delivered);
            }
            peak_backlog = peak_backlog.max(backlog);
            peak_active = peak_active.max(active);
            if tick > 80 && active == 0 && drained_at.is_none() {
                drained_at = Some(tick);
            }
            metrics_wall += metrics_start.elapsed();
            if window_ticks.contains(&tick) {
                report(
                    load,
                    seed,
                    "window",
                    tick,
                    serde_json::json!({
                        "start_tick":previous_window,"end_tick":tick,"host_elapsed_ms":start.elapsed().as_millis() as u64,
                        "production_tick_ms":production_wall.as_secs_f64()*1000.0,"audit_ms":audit_wall.as_secs_f64()*1000.0,"metrics_ms":metrics_wall.as_secs_f64()*1000.0,
                        "process_peak_bytes":process_peak_bytes(),
                        "active_orders":active,"completed_orders":completed,"cancelled_orders":cancelled.len(),
                        "backlog":backlog,"backlog_by_reason":wait_reasons,
                        "oldest_waiting_ticks":oldest_wait,"longest_wait_streak":longest_wait_streak,"fleet_busy":sim.vehicles.values().filter(|v|!v.is_free()).count(),
                        "trips":trips-previous_trips,"delivered_by_material":{"Cement":delivered[0]-previous_delivered[0],"Diesel":delivered[1]-previous_delivered[1],"Food":delivered[2]-previous_delivered[2]},
                        "trips_per_simulated_minute":(trips-previous_trips) as f64*60.0/(tick-previous_window) as f64,
                        "district_trips":[zone_trips[0]-prior_zone_trips[0],zone_trips[1]-prior_zone_trips[1]],
                        "active_order_peak":peak_active,"backlog_peak":peak_backlog
                    }),
                );
                previous_window = tick;
                previous_trips = trips;
                previous_delivered = delivered;
                prior_zone_trips = zone_trips;
            }
        }
    }
    assert!(
        refill_seen,
        "standing line did not refill one full load and batch the remaining deficit"
    );
    assert_eq!(sim.orders[&starved].status, OrderStatus::Completed);
    assert_eq!(sim.orders[&unreachable].status, OrderStatus::Completed);
    for (id, o) in &sim.orders {
        let expect = if cancelled.contains(id) {
            OrderStatus::Cancelled
        } else {
            OrderStatus::Completed
        };
        assert_eq!(o.status, expect, "undrained order {id:?}: {:?}", o.stats);
    }
    assert!(sim.vehicles.values().all(Vehicle::is_free));
    assert!(sim
        .stock
        .entries
        .values()
        .all(|e| e.reserved_out == 0 && e.inbound == 0));
    assert!(waiting_seen.contains(WaitReason::SourceEmpty.label()));
    assert!(waiting_seen.contains(WaitReason::Unreachable.label()));
    assert!(waiting_seen.contains(WaitReason::NoVehicles.label()));
    // Every terminal order must have exactly one matching completion/cancellation
    // event. The fixture's bounded event capacity retains one event per order.
    let mut terminal_events = BTreeMap::new();
    for e in &sim.events {
        let status = match e.kind {
            OrderEventKind::Completed => OrderStatus::Completed,
            OrderEventKind::Cancelled => OrderStatus::Cancelled,
            _ => continue,
        };
        let id = e.order.expect("terminal event identifies order");
        assert!(
            terminal_events.insert(id, status).is_none(),
            "duplicate completion/cancellation event {id:?}"
        );
        assert_eq!(sim.orders[&id].status, status);
    }
    assert_eq!(
        terminal_events.len(),
        sim.orders.len(),
        "missing terminal event"
    );
    // Independently match delivered totals (not an extra inventory bucket) to
    // sink stock + consumed, net of the standing buffer's original inventory.
    for cargo in &materials {
        let delivered: u64 = sim
            .orders
            .values()
            .filter(|o| &o.cargo == cargo)
            .map(|o| u64::from(o.stats.delivered))
            .sum();
        let sink_stock: u64 = sim
            .stock
            .entries
            .iter()
            .filter(|((s, c), _)| s.0 > load.depots && c == cargo)
            .map(|(_, e)| u64::from(e.on_hand))
            .sum();
        assert_eq!(
            delivered + if cargo == &materials[2] { 20 } else { 0 },
            sink_stock + consumed.get(cargo).copied().unwrap_or(0),
            "{cargo:?} sink balance"
        );
    }
    let mut completion_ticks: Vec<u64> = sim
        .orders
        .values()
        .filter(|o| o.status == OrderStatus::Completed)
        .map(|o| o.finished_tick.unwrap() - o.created_tick)
        .collect();
    completion_ticks.sort_unstable();
    let percentile = |p: usize| completion_ticks[(completion_ticks.len() - 1) * p / 100];
    // Orders are iterated in ID order, so this fingerprint can be compared
    // between separate runs of the same seed.
    let outcome_fingerprint = sim.orders.iter().fold(0u64, |hash, (id, o)| {
        [
            u64::from(id.0),
            u64::from(o.stats.delivered),
            u64::from(o.stats.trips_done),
            o.finished_tick.unwrap_or(0),
            u64::from(u8::from(o.status == OrderStatus::Cancelled)),
        ]
        .into_iter()
        .fold(hash, |h, n| (h ^ n).wrapping_mul(0x100000001b3))
    });
    check_large_order_deadline(load, start);
    check_soak_process_peak(load);
    report(
        load,
        seed,
        "complete",
        load.ticks,
        serde_json::json!({
            "status":"pass","total_orders":sim.orders.len(),"completed":completion_ticks.len(),
            "cancelled":cancelled.len(),"peak_concurrent_orders":peak_active,"peak_backlog":peak_backlog,
            "drained_at":drained_at,"wait_reasons_seen":waiting_seen,
            "order_latency_ticks":{"p50":percentile(50),"p95":percentile(95),"p99":percentile(99),"samples":completion_ticks.len()},
            "host_elapsed_ms":start.elapsed().as_millis() as u64,
            "production_tick_ms":production_wall.as_secs_f64()*1000.0,"audit_ms":audit_wall.as_secs_f64()*1000.0,"metrics_ms":metrics_wall.as_secs_f64()*1000.0,
            "remaining_reserved_out":0,"remaining_inbound":0,"mass_balanced":true,
            "process_peak_bytes":process_peak_bytes(),
            "audit_and_metrics_sampling":if large_order_tier(load) { "every tick through 80, then every 32 ticks and at windows" } else { "every tick" },
            "production_tick_cost_scope":"entire simulation tick, including allocator",
            "outcome_fingerprint":outcome_fingerprint,
            "supplied_by_material":supplied.iter().map(|(c,n)|(c.as_str(),*n)).collect::<BTreeMap<_,_>>(),
            "consumed_by_material":consumed.iter().map(|(c,n)|(c.as_str(),*n)).collect::<BTreeMap<_,_>>()
        }),
    );
}

fn mixed_workload(load: Load, seed: u64) {
    let progress = std::cell::Cell::new(0);
    if let Err(err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mixed_workload_inner(load, seed, &progress);
    })) {
        let message = err
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| err.downcast_ref::<&str>().copied())
            .unwrap_or("unknown error");
        report(
            load,
            seed,
            "failure",
            progress.get(),
            serde_json::json!({"status":"incomplete","message":message}),
        );
        std::panic::resume_unwind(err);
    }
}

fn chosen_seed() -> u64 {
    std::env::var("ROAD_LAB_SEED")
        .ok()
        .map(|s| s.parse().expect("ROAD_LAB_SEED integer"))
        .unwrap_or(77)
}

#[test]
fn road_lab_scale_smoke_orders() {
    mixed_workload(
        Load {
            tier: "smoke",
            depots: 3,
            sites: 8,
            fleet: 12,
            orders: 36,
            ticks: 600,
        },
        chosen_seed(),
    );
}
#[test]
#[ignore = "opt-in 256 concurrent orders"]
fn road_lab_scale_small_orders() {
    mixed_workload(
        Load {
            tier: "small",
            depots: 3,
            sites: 24,
            fleet: 64,
            orders: 256,
            ticks: 6000,
        },
        chosen_seed(),
    );
}
#[test]
#[ignore = "opt-in city allocator stress; profile small tier first"]
fn road_lab_scale_city_orders() {
    mixed_workload(
        Load {
            tier: "city",
            depots: 12,
            sites: 240,
            fleet: 512,
            orders: 4096,
            ticks: 30000,
        },
        chosen_seed(),
    );
}

#[test]
#[ignore = "opt-in Region allocator stress; run City first"]
fn road_lab_scale_region_orders() {
    mixed_workload(
        Load {
            tier: "region",
            depots: 48,
            sites: 1200,
            fleet: 2048,
            orders: 16384,
            ticks: 1200,
        },
        chosen_seed(),
    );
}

#[test]
#[ignore = "opt-in bounded Soak allocator stress; verify Region headroom first"]
fn road_lab_scale_soak_orders() {
    mixed_workload(
        Load {
            tier: "soak",
            depots: 96,
            sites: 3000,
            fleet: 8192,
            orders: 65536,
            ticks: 1200,
        },
        chosen_seed(),
    );
}

#[test]
fn road_lab_scale_priority_per_order() {
    // Fresh worlds, equal distances and stocks, equal then skewed order counts.
    // The measured contract is priority share per order, NOT a zone quota.
    for low_count in [2u32, 4] {
        let (mut sim, _) = world();
        let d = Distances::default()
            .with(1, 2, 100.0)
            .with(1, 3, 100.0)
            .with(2, 3, 100.0);
        stock(&mut sim, DEPOT, cement(), 100_000);
        for _ in 0..64 {
            truck(&mut sim, OwnerId::PLAYER, 10);
        }
        let high: Vec<_> = (0..2)
            .map(|_| run(&mut sim, cement(), SITE, 100_000))
            .collect();
        let low: Vec<_> = (0..low_count)
            .map(|_| run(&mut sim, cement(), FRONT, 100_000))
            .collect();
        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
            site: SITE,
            priority: 15,
        }));
        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
            site: FRONT,
            priority: 4,
        }));
        sim.tick(&d);
        let high_assigned: u32 = high.iter().map(|id| sim.vehicles_on(*id)).sum();
        let low_assigned: u32 = low.iter().map(|id| sim.vehicles_on(*id)).sum();
        assert_eq!(high_assigned + low_assigned, 64);
        assert!(
            low_assigned > 0 && high_assigned * low_count > low_assigned * 2,
            "high={high_assigned}/2 low={low_assigned}/{low_count}"
        );
        // Invert site priorities through the same public command and allow the
        // original loaded assignments to finish. Compare normalized completed
        // trips, not raw zone totals or instantaneous occupancy.
        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
            site: SITE,
            priority: 4,
        }));
        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
            site: FRONT,
            priority: 15,
        }));
        let count = |sim: &LogisticsOrderSim, ids: &[OrderId]| {
            ids.iter()
                .map(|id| sim.orders[id].stats.trips_done)
                .sum::<u32>()
        };
        step(&mut sim, &d, 100);
        let before = (count(&sim, &high), count(&sim, &low));
        step(&mut sim, &d, 500);
        let high_trips = count(&sim, &high) - before.0;
        let low_trips = count(&sim, &low) - before.1;
        assert!(
            high_trips > 0 && low_trips * 2 > high_trips * low_count,
            "inverted control: {high_trips}/2 vs {low_trips}/{low_count}"
        );
        eprintln!(
            "ROAD_LAB_PRIORITY high_per_order={high_assigned}/2 low_per_order={low_assigned}/{low_count}"
        );
    }
}
