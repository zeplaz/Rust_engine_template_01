//! Headless water-lab recorder: run the lab timeline on the real solver and write cell matrices
//! for `tools/sim_review/water_lab.py`.
//!
//! `cargo test -p proc_A_dine01 --release --lib -- --ignored water_lab_record --nocapture`
//!
//! Env: `WATER_LAB_SECS` (default 14400), `WATER_LAB_DT` (solver call, default 0.2 s like the
//! game tick), `WATER_LAB_LABEL` (output folder name, default `latest`).
//!
//! Output `debug_runs/water_lab/<label>/`:
//! - `meta.json` — sizes, dx, rivers (course, inflow, normal depth, barrier), events, frame times;
//! - `frames.f16` — per frame `depth`, `qx`, `qy` (`side * side` little-endian f16 each);
//! - `beds.f32` — the bed after authoring and after every barrier event (`side * side` f32);
//! - `cells.u8` — river index then role per cell (`side * side` each).

use std::io::Write;

use serde_json::json;

use super::*;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as DX;

/// Normal frame interval and the dense interval just after a barrier event.
const FRAME_EVERY_S: f32 = 60.0;
const DENSE_EVERY_S: f32 = 10.0;
const DENSE_FOR_S: f32 = 900.0;

fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let man = b & 0x7f_ffff;
    if v.is_nan() {
        return 0x7e00;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (man | 0x80_0000) >> (1 - exp);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    // Add (not OR) the rounded mantissa: a carry out of it bumps the exponent (7.998 -> 8.0).
    let rounded = (((exp as u32) << 10) + ((man + 0x1000) >> 13)).min(0x7c00) as u16;
    sign | rounded
}

#[test]
fn f16_rounding_carries_into_the_exponent() {
    let back = |b: u16| -> f32 {
        let e = i32::from((b >> 10) & 0x1f);
        let m = f32::from(b & 0x3ff);
        let v = if e == 0 { m / 1024.0 * 2f32.powi(-14) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) };
        if b & 0x8000 != 0 { -v } else { v }
    };
    for v in [7.9999_f32, 3.9999, 0.49999, 1.0, 8.016, 123.4, -15.9999, 0.0001] {
        let r = back(f16_bits(v));
        assert!((r - v).abs() <= v.abs() * 1e-3 + 1e-4, "{v} -> {r}");
    }
}

fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
#[ignore = "writes debug_runs/water_lab; run on demand"]
fn water_lab_record() {
    let total_s = env_f32("WATER_LAB_SECS", 14_400.0);
    let dt = env_f32("WATER_LAB_DT", 0.2);
    let label = std::env::var("WATER_LAB_LABEL").unwrap_or_else(|_| "latest".into());
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("debug_runs/water_lab").join(&label);
    std::fs::create_dir_all(&out).unwrap();

    let rivers = water_lab_layout();
    let lab = author_water_lab(&rivers, DX);
    let mut f = water_lab_field(&lab, DX);
    let n = lab.bed_m.len();

    // Events in time order: (time, river, place | breach).
    let mut events: Vec<(f32, usize, &'static str)> = Vec::new();
    for (ri, r) in rivers.iter().enumerate() {
        if let Some(b) = &r.barrier {
            events.push((b.place_s, ri, "place"));
            if let Some(t) = b.breach_s {
                events.push((t, ri, "breach"));
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut frames = std::io::BufWriter::new(std::fs::File::create(out.join("frames.f16")).unwrap());
    let mut beds = std::io::BufWriter::new(std::fs::File::create(out.join("beds.f32")).unwrap());
    let mut cells = std::fs::File::create(out.join("cells.u8")).unwrap();
    cells.write_all(&lab.river).unwrap();
    cells.write_all(&lab.role).unwrap();
    let write_bed = |beds: &mut std::io::BufWriter<std::fs::File>, f: &SurfaceWaterField| {
        for v in &f.bed_m {
            beds.write_all(&v.to_le_bytes()).unwrap();
        }
    };
    write_bed(&mut beds, &f);

    let mut frame_t: Vec<f32> = Vec::new();
    let mut frame_mass: Vec<f64> = Vec::new();
    let mut event_log = Vec::new();
    let mut bed_t = vec![0.0_f32];
    let mut next_event = 0;
    let mut t = 0.0_f32;
    let mut next_frame = 0.0_f32;
    let mut dense_until = -1.0_f32;
    let mut inflow_total = 0.0_f64;
    let wall = std::time::Instant::now();
    loop {
        while next_event < events.len() && events[next_event].0 <= t {
            let (et, ri, kind) = events[next_event];
            let detail = if kind == "place" {
                let displaced = place_barrier(&mut f, &lab, &rivers, ri);
                json!({ "displaced_m3": displaced.round() })
            } else {
                json!({ "cells_cut": breach_barrier(&mut f, &lab, &rivers, ri) })
            };
            event_log.push(json!({ "t": et, "river": ri, "name": rivers[ri].name, "kind": kind, "detail": detail, "mass_m3": f.mass_m3 }));
            write_bed(&mut beds, &f);
            bed_t.push(t);
            dense_until = t + DENSE_FOR_S;
            next_event += 1;
        }
        if t + 1e-3 >= next_frame {
            for field in [&f.depth_m, &f.qx_m3s, &f.qy_m3s] {
                let mut buf = Vec::with_capacity(n * 2);
                for v in field.iter() {
                    buf.extend_from_slice(&f16_bits(*v).to_le_bytes());
                }
                frames.write_all(&buf).unwrap();
            }
            frame_t.push(t);
            frame_mass.push(f.mass_m3);
            next_frame += if t < dense_until { DENSE_EVERY_S } else { FRAME_EVERY_S };
        }
        if t >= total_s {
            break;
        }
        f.advance(dt);
        inflow_total += f64::from(f.inflow_m3s) * f64::from(dt);
        t += dt;
    }
    frames.flush().unwrap();
    beds.flush().unwrap();

    let meta = json!({
        "schema": "water_lab_v1",
        "side": lab.side,
        "dx_m": DX,
        "dt_s": dt,
        "total_s": total_s,
        "wall_s": wall.elapsed().as_secs_f32(),
        "frames": { "t": frame_t, "mass_m3": frame_mass, "fields": ["depth_m", "qx_m3s", "qy_m3s"], "dtype": "f16" },
        "beds": { "t": bed_t, "dtype": "f32" },
        "cells": { "layers": ["river", "role"], "roles": ["wall", "channel", "floodplain", "barrier"] },
        "events": event_log,
        "inflow_total_m3": inflow_total,
        "mass_error_frac": f.mass_error_frac,
        "rivers": rivers.iter().enumerate().map(|(ri, r)| json!({
            "name": r.name,
            "course": r.course.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
            "length_cells": course_length(&r.course),
            "half_width": r.half_width,
            "fall_m_per_cell": r.fall_m_per_cell,
            "inflow_m3s": r.inflow_m3s,
            "normal_depth_m": lab.normal_depth_m[ri],
            "lane_min": [r.lane_min.x, r.lane_min.y],
            "lane_max": [r.lane_max.x, r.lane_max.y],
            "barrier": r.barrier.as_ref().map(|b| json!({
                "at": b.at, "height_m": b.height_m, "place_s": b.place_s, "breach_s": b.breach_s,
                "breach_half_cells": b.breach_half_cells,
                "cells": barrier_cells(&lab, &rivers, ri),
            })),
        })).collect::<Vec<_>>(),
        "along": lab.along,
    });
    std::fs::write(out.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    println!("water lab: {} frames, {:.0} s wall -> {}", frame_t.len(), wall.elapsed().as_secs_f32(), out.display());
}
