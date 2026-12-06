from pathlib import Path

HERE = Path(__file__).parent
R = HERE / "orig_shaders"
blk = (HERE / "new_block.wgsl").read_text(encoding="utf-8").rstrip("\n")
(HERE / "new_shaders").mkdir(exist_ok=True)
EDITS = {
    "water_field.wgsl": [(
        """    let rip = flow_ripple(in.world_xy, flow, globals.time_secs);
    let look = water_tint(depth01, speed, texel.a, shoreline, rip, aa);""",
        """    let rip = flow_ripple(in.world_xy, flow, globals.time_secs);
    let slick = flow_slick(in.world_xy, flow, globals.time_secs);
    let look = water_tint(depth01, speed, water_foam(depth01, speed), shoreline, rip, slick, aa);""")],
    "water_field_3d.wesl": [(
        """    let rip = flow_ripple(world_xy, flow, t);
    let look = water_tint(depth01, speed, texel.a, shoreline, rip, aa);

    // Ripple slope -> normal, so the sun and sky catch the moving surface.
    let e = 0.15;
    let gx = (flow_ripple(world_xy + vec2<f32>(e, 0.0), flow, t) - rip) / e;
    let gy = (flow_ripple(world_xy + vec2<f32>(0.0, e), flow, t) - rip) / e;
    let bump = 0.12 * (0.3 + clamp(speed * 2.5, 0.0, 1.0)) * aa;""",
        """    let rip = flow_ripple(world_xy, flow, t);
    let slick = flow_slick(world_xy, flow, t);
    let look = water_tint(depth01, speed, water_foam(depth01, speed), shoreline, rip, slick, aa);

    // Ripple slope -> normal, so the sun and sky catch the moving surface (one advected sample:
    // the streaked colour pattern is too costly to difference three times).
    let e = 0.15;
    let b0 = flow_bump(world_xy, flow, t);
    let gx = (flow_bump(world_xy + vec2<f32>(e, 0.0), flow, t) - b0) / e;
    let gy = (flow_bump(world_xy + vec2<f32>(0.0, e), flow, t) - b0) / e;
    let bump = 0.14 * (0.3 + clamp(speed * 2.5, 0.0, 1.0)) * aa;"""),
        ("""    var color = apply_pbr_lighting(pbr_input);
""",
         """    var color = apply_pbr_lighting(pbr_input);
    // Keep the water's hue under any sun: real water takes its blue from the sky it reflects, and
    // with no sky reflection a low warm sun turned the blue albedo grey-olive. Lit brightness stays
    // (dark at night, bright at noon); the hue is pulled back to the water colour.
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let hue_kept = look.rgb * (dot(color.rgb, luma) / max(dot(look.rgb, luma), 1.0e-4));
    color = vec4<f32>(mix(color.rgb, hue_kept, WATER_HUE_KEEP), color.a);
""")],
}
for name, edits in EDITS.items():
    s = (R / name).read_text(encoding="utf-8")
    a = s.index("// ONE water look")
    b = s.index("// END flow look") + len("// END flow look")
    s = s[:a] + blk + s[b:]
    for old, new in edits:
        assert s.count(old) == 1, name
        s = s.replace(old, new)
    (HERE / "new_shaders" / name).write_text(s, encoding="utf-8", newline="")
print("ok")
