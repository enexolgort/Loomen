//! Pictures with a past: burning paper, a slit camera and afterglow.
use super::*;

// ----- burn -----
/// r: heat, which spreads and feeds itself. g: how far the fire has moved on since this spot caught fire, in picture heights.
const FIRE: &str = "
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let q = uv * vec2f(aspect(), 1.0); let c = at(i); let e = at(i + vec2i(1, 0)).r + at(i - vec2i(1, 0)).r + at(i + vec2i(0, 1)).r + at(i - vec2i(0, 1)).r; let g = at(i + vec2i(1, 1)).r + at(i - vec2i(1, 1)).r + at(i + vec2i(1, -1)).r + at(i + vec2i(-1, 1)).r; let lap = (4.0 * e + g - 20.0 * c.r) / 6.0;
  let n = perlin(vec3f(q * 5.0, 2.0)) + 0.6 * perlin(vec3f(q * 14.0, 6.0)) + 0.4 * perlin(vec3f(q * 40.0, 9.0)); var fast = exp(n * p.rough * 2.2); fast *= mix(1.0, 1.8 - 1.5 * clamp(luma(ok(t0(uv)).rgb), 0.0, 1.0), p.dark); fast = clamp(fast, 0.03, 2.5);
  var h = c.r + p.dif_ * lap + p.gro_ * fast * fast * c.r * (1.0 - c.r) * step(0.004, c.r);
  if (p.fresh_ > 0.5) { h = 0.0; let k = i32(p.start); let w = 0.012 * (1.5 + n); let r = q - 0.5 * vec2f(aspect(), 1.0); if (k == 0 && uv.y < w) { h = 1.0; } if (k == 1 && length(r) < w * 2.0) { h = 1.0; } if (k == 2 && min(min(uv.x * aspect(), (1.0 - uv.x) * aspect()), min(uv.y, 1.0 - uv.y)) < w) { h = 1.0; } if (k == 3) { for (var j = 0; j < 7; j++) { let d = hash3(vec3f(f32(j), 3.0, floor(p.seed + 0.5))); if (length((uv - d.xy) * vec2f(aspect(), 1.0)) < 0.015) { h = 1.0; } } } }
  if (p.lit_ > 0.5 && power(ok(t1(uv))) > 0.5) { h = 1.0; } return within(vec4f(clamp(h, 0.0, 1.0), c.g + f32(h > 0.5) * p.move_, 0.0, 1.0), 1000.0); }";
const ASHES: &str = "
fn px_(uv: vec2f) -> vec4f { let q = uv * vec2f(aspect(), 1.0); let f = t0(uv); let src = ok(t1(uv)); let w = max(p.band, 1e-3); let n = perlin(vec3f(q * 26.0, 1.0)); let fine = perlin(vec3f(q * 90.0, 4.0)); let live = 0.5 + 0.5 * perlin(vec3f(q * 22.0, u.time * 2.5));
  // Ahead of the fire the picture turns brown, then black; behind it glows, crumbles and is gone.
  let a = f.g / w; let sc = clamp(f.r * (1.0 + 0.4 * n), 0.0, 1.0); let grey = luma(src.rgb); var c = mix(src.rgb, vec3f(0.42, 0.22, 0.09) * (grey * 0.8 + 0.2 * src.a), smoothstep(0.004, 0.18, sc)); c = mix(c, vec3f(0.025, 0.018, 0.015) * src.a, smoothstep(0.1, 0.5, sc));
  let hole = smoothstep(0.75, 0.95, a * (1.0 + 0.35 * n + 0.25 * fine)); let edge = smoothstep(0.25, 0.55, f.r) * (1.0 - smoothstep(0.25, 0.95, a + 0.25 * n)); let ember = smoothstep(0.55, 0.85, live + fine * 0.35) * smoothstep(0.35, 0.7, f.r) * (1.0 - hole) * 0.7; let hot = clamp(edge * (0.55 + 0.6 * live) + ember, 0.0, 1.4) * f32(p.bright > 0.0);
  let glow = vec3f(p.firer, p.fireg, p.fireb); var light = (glow * hot + vec3f(1.0, 0.85, 0.55) * pow(hot, 4.0) * 0.7) * p.bright;
  // A little light falls on the paper around the fire.
  var near = 0.0; for (var k = 0; k < 16; k++) { let t = f32(k) * 2.399963; let r = 0.055 * sqrt((f32(k) + 0.5) / 16.0); let s = t0(uv + vec2f(cos(t), sin(t)) * r / vec2f(aspect(), 1.0)); near += smoothstep(0.3, 0.6, s.r) * (1.0 - smoothstep(0.2, 1.0, s.g / w)); } light += glow * near / 16.0 * p.bright * 0.45 * (0.7 + 0.5 * live) * (0.35 + src.a * 0.65);
  let under = select(vec4f(0.0), ok(t2(uv)), p.under_ > 0.5); let paper = vec4f(c, src.a) * (1.0 - hole); let r = paper + under * (1.0 - paper.a); return vec4f(r.rgb + light * max(src.a, 0.0), clamp(max(r.a, power(vec4f(light, 1.0)) * src.a), 0.0, 1.0)); }";
fn burn(cx: &mut Cx) -> Res {
    tame(cx); let src = input(cx)?; let (under, lit) = (cx.img(1).cloned(), cx.img(2).cloned()); let g = grid(cx, match cx.m("detail") { "low" => 200, "high" => 600, _ => 360 });
    world(cx, &[g], true, |cx, st, fresh| {
        // The front is about three cells wide. Its speed fixes how fast heat has to spread and grow.
        let rate = cx.f("speed") * g.1 as f32 / 0.3; let n = if cx.b("on") { st.ticks(cx, rate, 40) } else { 0 }; let (d, r) = (0.3 * 2.2 / 2.0, 0.3 / (2.0 * 2.2));
        for k in 0..n + fresh as u32 { let ex = [("dif_", d * 0.6), ("gro_", r * 1.6), ("fresh_", (fresh && k == 0) as u8 as f32), ("lit_", lit.is_some() as u8 as f32), ("move_", 0.3 / g.1 as f32)]; st.f[0].step(cx, FIRE, &ex, [Some(&src), lit.as_deref(), None, None], (k, n))?; }
        show(cx, ASHES, &[("under_", under.is_some() as u8 as f32)], [Some(&st.f[0].now), Some(&src), under.as_deref(), None])
    })
}

// ----- slit scan -----
/// The strip between the old and the new place of the cursor is filled from the slit, blending from the last frame to this one.
const SLIT: &str = "
fn px_(uv: vec2f) -> vec4f { let c = tp(uv); let x = select(uv.x, 1.0 - uv.y, p.along > 0.5); let d = fract(x - p.from_ + 1.0); if (p.fresh_ < 0.5 && d >= p.wide_) { return c; } let k = select(1.0, clamp(d / max(p.wide_, 1e-6), 0.0, 1.0), p.fresh_ < 0.5); let s = select(p.slit, x, p.layout_ > 1.5); let q = select(vec2f(s, uv.y), vec2f(uv.x, 1.0 - s), p.along > 0.5); let now = ok(t0(q)); return mix(select(now, ok(t1(q)), p.had_ > 0.5), now, k); }";
fn slit_scan(cx: &mut Cx) -> Res {
    tame(cx); let src = input(cx)?; let d = out_size(cx);
    world(cx, &[(d.0, d.1)], false, |cx, st, fresh| {
        // rest holds the cursor here: the place where the next strip begins, from 0 to 1.
        let from = if fresh { 0.0 } else { st.rest }; let wide = (span(cx) / cx.f("seconds").max(0.05)).min(1.0); st.rest = (from + wide as f64).fract();
        if wide > 0.0 || fresh { let ex = [("from_", from as f32), ("wide_", wide), ("fresh_", fresh as u8 as f32), ("had_", st.seen.is_some() as u8 as f32)]; st.f[0].step(cx, SLIT, &ex, [Some(&src), st.seen.as_deref(), None, None], (0, 1))?; st.see(cx, Some(&src)); }
        show(cx, "
fn px_(uv: vec2f) -> vec4f { let down = p.along > 0.5; var x = select(uv.x, 1.0 - uv.y, down); let n = select(u.size[0].x, u.size[0].y, down); if (p.layout_ > 1.5) { let l = exp(-abs(x - p.head_) * n * 0.35) * p.line; return t0(uv) + vec4f(l); }
  // Age 0 is now: at the right or lower side, or in the middle.
  var age = 1.0 - x; if (p.layout_ > 0.5) { age = abs(x - 0.5) * 2.0; } if (p.flip > 0.5) { age = 1.0 - age; } let t = clamp(age, 0.5 / n, 1.0 - 1.5 / n); let g = fract(p.head_ - t + 1.0) * n - 0.5; let i = i32(floor(g)); let m = i32(n); let o = i32(clamp(select(1.0 - uv.y, uv.x, down) * select(u.size[0].y, u.size[0].x, down), 0.0, select(u.size[0].y, u.size[0].x, down) - 1.0)); let a = ((i % m) + m) % m; let b = (a + 1) % m;
  return mix(textureLoad(in0, select(vec2i(a, o), vec2i(o, a), down), 0), textureLoad(in0, select(vec2i(b, o), vec2i(o, b), down), 0), fract(g)); }", &[("head_", st.rest as f32)], [Some(&st.f[0].now), None, None, None])
    })
}

// ----- afterglow -----
const GLOW: &str = "
fn px_(uv: vec2f) -> vec4f { let sq = vec2f(aspect(), 1.0); let dt = p.dt_; let v = (uv - 0.5) * sq; let q = rot(v, -radians(p.spin) * dt) * exp(-p.grow * dt) / sq + 0.5 - vec2f(p.driftx, p.drifty) / sq * dt; var c = tp(q); if (p.soft > 0.0) { let d = px() * (0.5 + p.soft); c = mix(c, (tp(q + vec2f(d.x, 0.0)) + tp(q - vec2f(d.x, 0.0)) + tp(q + vec2f(0.0, d.y)) + tp(q - vec2f(0.0, d.y))) * 0.25, 1.0 - exp(-dt * p.soft * 12.0)); } if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { c = vec4f(0.0); }
  let k = exp(-dt * 4.0 / max(p.length_, 0.01)); let m = max(c.r, max(c.g, c.b)); let tail = vec3f(p.tailr, p.tailg, p.tailb); c = vec4f(mix(c.rgb, tail * m, 1.0 - exp(-dt * p.tint * 3.0 / max(p.length_, 0.01))), c.a) * k; if (p.hue != 0.0) { let h = rgb2hsv(c.rgb); c = vec4f(hsv2rgb(vec3f(h.x + p.hue * dt, h.yz)), c.a); } c -= min(c, vec4f(0.002 * dt * 60.0 * 0.25));
  var s = ok(t0(uv)); s *= smoothstep(p.level - 0.05, p.level + 0.05, power(s) + 0.05 * f32(p.level <= 0.0)); return ok(max(c, s)); }";
fn afterglow(cx: &mut Cx) -> Res {
    tame(cx); let src = input(cx)?; let d = out_size(cx);
    world(cx, &[(d.0, d.1)], true, |cx, st, _| {
        let ex = [("dt_", span(cx))]; st.f[0].step(cx, GLOW, &ex, [Some(&src), None, None, None], (0, 1))?;
        show(cx, "fn px_(uv: vec2f) -> vec4f { let g = t0(uv) * p.strength; let s = ok(t1(uv)) * p.pict; return vec4f(max(g.rgb, s.rgb), clamp(max(g.a, s.a), 0.0, 1.0)); }", &[], [Some(&st.f[0].now), Some(&src), None, None])
    })
}

pub fn register(v: &mut Vec<OpDef>) {
    let c = "Combine";
    v.extend([
        def(I, "burn", c, "Burns a picture away along a glowing edge, as if it were paper. Input 2 appears behind it, and bright parts of input 3 set it alight.", burn).ins(1, 3).always().tog("on", "Burning", true).menu("start", "Catches fire at", "bottom centre edges spots nowhere").f("seed", "Other spots", 0.0, 0.0, 100.0).f("speed", "Speed (heights per second)", 0.12, 0.0, 1.0).f("rough", "Ragged edge", 0.5, 0.0, 1.0).f("dark", "Dark parts burn faster", 0.3, 0.0, 1.0).f("band", "Width of the glow (heights)", 0.035, 0.002, 0.5).f("bright", "Brightness of the fire", 1.6, 0.0, 8.0).color("fire", "Fire", [1.0, 0.33, 0.05, 1.0]).menu("detail", "Detail", "medium low high").pulse("reset", "Reset").common(),
        def(I, "slit_scan", c, "Looks at the picture through a narrow slit and lays the moments side by side, so movement turns into stretched and bent shapes.", slit_scan).ins(1, 1).always().menu("layout_", "Lay out", "scroll from-middle in-place").menu("along", "Direction", "sideways downward").f("seconds", "Seconds across the picture", 5.0, 0.05, 120.0).f("slit", "Place of the slit", 0.5, 0.0, 1.0).tog("flip", "Other way round", false).f("line", "Show the moving line", 0.0, 0.0, 1.0).pulse("reset", "Reset").common(),
        def(I, "afterglow", c, "Everything bright leaves a trail of light that fades, changes colour and can drift away. No feedback loop needed.", afterglow).ins(1, 1).always().f("length_", "Trail lasts (seconds)", 2.0, 0.02, 60.0).f("strength", "Trail brightness", 0.9, 0.0, 3.0).f("level", "Only brighter than", 0.0, 0.0, 1.0).f("tint", "Turns into the tail colour", 1.0, 0.0, 5.0).color("tail", "Tail colour", [0.35, 0.1, 1.0, 1.0]).f("hue", "Hue turns (per second)", 0.0, -2.0, 2.0).f("soft", "Softens", 0.4, 0.0, 5.0).vec("drift", "Drifts (heights per second)", "xy", &[0.0], -2.0, 2.0).f("grow", "Grows", 0.0, -2.0, 2.0).f("spin", "Turns (degrees per second)", 0.0, -180.0, 180.0).f("pict", "Picture on top", 1.0, 0.0, 1.0).pulse("reset", "Reset").common(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{add, eng, text};
    use super::super::tests::{after, disc, frame, gap, set, small, sum};
    #[test] fn fire_keeps_its_speed_and_uncovers_what_is_behind() {
        for fps in [24, 60] { let mut e = eng(); let white = add(&mut e, "constant_image", &[("resw", 96.0), ("resh", 54.0)], &[]); for k in ["colorr", "colorg", "colorb"] { set(&mut e, white, k, 1.0); } let green = add(&mut e, "constant_image", &[("colorr", 0.0), ("colorg", 1.0), ("colorb", 0.0), ("resw", 96.0), ("resh", 54.0)], &[]);
            let n = small(&mut e, "burn", &[("speed", 0.25), ("rough", 0.0), ("dark", 0.0)], &[white, green]); let p = after(&mut e, n, fps * 2, 1.0 / fps as f64); let gone = (0..54).filter(|y| { let c = p[y * 96 + 48]; c[1] > 0.9 && c[0] < 0.4 }).count(); assert!((15..=32).contains(&gone), "about half after two seconds: {gone} of 54 lines");
            assert!(p[48][0] > 0.95, "the top is untouched"); set(&mut e, n, "on", 0.0); let count = |p: &[[f32; 4]]| p.iter().filter(|c| c[1] > 0.9 && c[0] < 0.1).count(); let a = count(&after(&mut e, n, 1, 0.02)); let b = count(&after(&mut e, n, 30, 1.0 / fps as f64)); assert!(a > 500 && a.abs_diff(b) < 200, "held: {a} {b}"); set(&mut e, n, "on", 1.0); let p = after(&mut e, n, fps * 6, 1.0 / fps as f64); assert!(p.iter().all(|c| c[1] > 0.9 && c[0] < 0.1), "all gone"); }
    }
    #[test] fn fire_starts_where_it_is_lit() {
        let mut e = eng(); let s = disc(&mut e, 0.0, 0.0, 0.05); let white = add(&mut e, "constant_image", &[("resw", 96.0), ("resh", 54.0)], &[]); let n = small(&mut e, "burn", &[], &[white, white]); text(&mut e, n, "start", "nowhere"); let a = after(&mut e, n, 3, 0.1); let b = after(&mut e, n, 20, 0.1); assert!(gap(&a, &b) < 1e-3); e.g.connect(s, 0, n, 2).unwrap(); let c = after(&mut e, n, 10, 0.1); assert!(gap(&b, &c) > 0.01);
    }
    #[test] fn the_slit_keeps_moments_in_order() {
        // The input brightens evenly with time, so every column has to show the time it was taken.
        let mut e = eng(); let c = add(&mut e, "constant_image", &[("resw", 96.0), ("resh", 54.0), ("colorg", 0.0), ("colorb", 0.0)], &[]); let n = small(&mut e, "slit_scan", &[("seconds", 1.0)], &[c]); let mut p = vec![];
        for k in 0..75 { set(&mut e, c, "colorr", k as f64 / 100.0); p = after(&mut e, n, 1, 1.0 / 50.0); } let r = &p[96 * 20..96 * 21]; assert!((r[94][0] - 0.735).abs() < 0.02, "{:?}", r[94]); assert!((r[2][0] - 0.25).abs() < 0.03, "{:?}", r[2]); assert!(r[1..95].windows(2).all(|w| w[1][0] >= w[0][0] - 0.002), "{r:?}");
        text(&mut e, n, "layout_", "from-middle"); let p = after(&mut e, n, 1, 0.0); let r = &p[96 * 20..96 * 21]; assert!(r[48][0] > r[2][0] + 0.3 && (r[20][0] - r[75][0]).abs() < 0.02);
    }
    #[test] fn light_fades_at_the_same_pace() {
        let mut v = vec![]; for fps in [15, 60, 120] { let mut e = eng(); let s = disc(&mut e, 0.0, 0.0, 0.2); let n = small(&mut e, "afterglow", &[("soft", 0.0), ("length_", 1.0)], &[s]); frame(&mut e, n, 1.0 / fps as f64); set(&mut e, s, "cx", 9.0); let p = after(&mut e, n, fps / 3, 1.0 / fps as f64); v.push(p[27 * 96 + 48][2]); assert!(p[27 * 96 + 48][2] > p[27 * 96 + 48][1], "it turns to the tail colour"); let p = after(&mut e, n, fps * 6, 1.0 / fps as f64); assert_eq!(sum(&p), 0.0, "and goes out"); }
        assert!(v[0] > 0.1 && v.iter().all(|x| (x - v[0]).abs() < 0.03), "{v:?}");
    }
}
