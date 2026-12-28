//! Worlds made of cells: slime mould, falling sand, cellular automata and ice crystals.
use super::*;

// ----- slime -----
/// One wanderer per cell at most: place inside the cell in rg, heading in turns in b, presence in a.
/// Every move is agreed on by both cells, so wanderers are never lost or doubled.
const WANDER: &str = "
fn got(i: vec2i) -> vec4f { return textureLoad(prev, wrap(i), 0); }
fn goal(i: vec2i, a: vec4f) -> vec2i { return wrap(i + vec2i(floor(a.xy))); }
fn first(t: vec2i) -> vec2i { var best = -1.0; var r = vec2i(-1); for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let j = wrap(t + vec2i(x, y)); let a = got(j); if (a.a < 0.5 || all(floor(a.xy) == vec2f(0.0)) || any(goal(j, a) != t)) { continue; } let k = dice(j, p.seed_).x; if (k > best) { best = k; r = j; } } } return r; }
";
const SETTLERS: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let q = (uv - 0.5) * vec2f(aspect(), 1.0); let r = length(q); let d = dice(i, 11.0); let e = dice(i, 23.0); var k = 1.0; var h = d.y; let m = i32(p.start); if (m == 1) { k = f32(r < 0.22) * 2.5; h = atan2(-q.y, q.x) / TAU; } else if (m == 2) { k = f32(abs(r - 0.36) < 0.05) * 3.0; h = atan2(q.y, -q.x) / TAU; } else if (m == 3) { k = power(ok(t0(uv))) * 2.0; }
  return select(vec4f(0.0), vec4f(d.z, e.x, h, 1.0), d.x < p.crowd * k); }";
const SENSE: &str = "
fn smell(q: vec2f) -> f32 { let s = q / u.res; var v = textureSampleLevel(in0, s_repeat, s, 0.0).r; if (p.has_ > 0.5) { v += power(ok(textureSampleLevel(in1, s_repeat, s, 0.0))) * p.lure * 4.0; } return v; }
fn way(h: f32) -> vec2f { return vec2f(cos(h * TAU), sin(h * TAU)); }
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let a = at(i); if (a.a < 0.5) { return vec4f(0.0); } let q = vec2f(i) + a.xy; let s = p.angle / 360.0; let far = p.reach; let f = smell(q + way(a.b) * far); let l = smell(q + way(a.b - s) * far); let r = smell(q + way(a.b + s) * far); let d = dice(i, p.seed_ + 1.0); var h = a.b; let t = p.turn / 360.0;
  if (f >= l && f >= r) { } else if (f < l && f < r) { h += select(-t, t, d.x > 0.5); } else if (l > r) { h -= t; } else { h += t; } h += (d.y - 0.5) * p.restless * 0.25; return vec4f(a.xy + way(h) * 0.98, fract(h), 1.0); }";
const MOVE: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let a = got(i);
  if (a.a > 0.5) { if (all(floor(a.xy) == vec2f(0.0))) { return a; } let t = goal(i, a); if (got(t).a < 0.5 && all(first(t) == i)) { return vec4f(0.0); } let d = dice(i, p.seed_ + 2.0); return vec4f(clamp(a.xy, vec2f(0.02), vec2f(0.98)), d.x, 1.0); }
  let w = first(i); if (w.x < 0) { return vec4f(0.0); } let b = got(w); return vec4f(fract(b.xy), b.b, 1.0); }";
const SCENT: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = textureLoad(prev, i, 0); var s = 0.0; for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { s += textureLoad(prev, wrap(i + vec2i(x, y)), 0).r; } } let r = mix(c.r, s / 9.0, p.blur) * exp(-4.0 / max(p.linger, 1.0)) + textureLoad(in0, i, 0).a * 0.5; return ok(vec4f(r, mix(c.g, r, 0.012), 0.0, 1.0)); }";
fn slime(cx: &mut Cx) -> Res {
    tame(cx); let food = cx.img(0).cloned(); if cx.m("start") == "picture" && food.is_none() { return Err("connect an image to start from, or choose another Start".into()); }
    let g = grid(cx, match cx.m("detail") { "low" => 200, "high" => 720, _ => 360 });
    world(cx, &[g, g], false, |cx, st, fresh| {
        let n = st.ticks(cx, cx.f("speed"), 12); let has = ("has_", food.is_some() as u8 as f32); let mv = format!("{WANDER}{MOVE}"); let [a, t] = &mut st.f[..] else { unreachable!() };
        if fresh { a.step(cx, SETTLERS, &[], [food.as_deref(), None, None, None], (0, 1))?; }
        for k in 0..n {
            st.n += 1; let ex = [("seed_", (st.n % 1_000_000) as f32 * 8.0), has];
            a.step(cx, SENSE, &ex, [Some(&t.now), food.as_deref(), None, None], (k, n))?; a.step(cx, &mv, &ex, [None; 4], (k, n))?; t.step(cx, SCENT, &ex, [Some(&a.now), None, None, None], (k, n))?;
        }
        show(cx, "fn px_(uv: vec2f) -> vec4f { let t = t0(uv); let v = 1.0 - exp(-t.r * p.bright * 0.55); let o = 1.0 - exp(-t.g * p.bright * 0.6); let bg = vec4f(p.bgr, p.bgg, p.bgb, 1.0) * p.bga; let c = mix(vec3f(p.oldr, p.oldg, p.oldb), vec3f(p.newr, p.newg, p.newb), smoothstep(0.35, 0.95, v * (1.15 - 0.35 * o))); let k = smoothstep(0.02, 0.75, v); return vec4f(c * k * (0.55 + 0.75 * v), k) + bg * (1.0 - k); }", &[], [Some(&t.now), None, None, None])
    })
}

// ----- falling sand -----
/// A cell holds a grain's colour, and presence in a. Cells are handled in blocks of four that shift every step, so grains only ever swap places.
const FALL: &str = "
fn wall(i: vec2i) -> bool { if (any(i < vec2i(0)) || any(i >= vec2i(u.res))) { return true; } if (p.walls_ < 0.5) { return false; } return power(ok(t1((vec2f(f32(i.x), u.res.y - 1.0 - f32(i.y)) + 0.5) / u.res))) > 0.5; }
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let o = vec2i(i32(p.ox_), i32(p.oy_)); let b = ((i + o) / 2) * 2 - o; let r = dice(b + 4, p.seed_); var c = array<vec4f, 4>(); var k = array<i32, 4>();
  for (var n = 0; n < 4; n++) { let j = b + vec2i(n & 1, n >> 1u); c[n] = at(j); k[n] = select(i32(c[n].a > 0.5), 2, wall(j)); }
  var a = -1; var z = 0; var a2 = -1; let me = (i.x - b.x) + (i.y - b.y) * 2; var from_ = me;
  let left = k[0] == 1 && k[2] == 0; let right = k[1] == 1 && k[3] == 0;
  if (left || right) { if (left && (me & 1) == 0) { from_ = 2 - me; } if (right && (me & 1) == 1) { from_ = 4 - me; } }
  else if (k[0] == 1 && k[1] == 0 && k[3] == 0 && r.x < p.loose) { if (me == 0 || me == 3) { from_ = 3 - me; } }
  else if (k[1] == 1 && k[0] == 0 && k[2] == 0 && r.x < p.loose) { if (me == 1 || me == 2) { from_ = 3 - me; } }
  else if (k[0] + k[1] == 1 && r.y < p.runny * 0.5) { if (me < 2) { from_ = 1 - me; } }
  var g = c[from_]; if (k[me] == 2) { return c[me]; } let d = dice(i, p.seed_ + 3.0);
  if (g.a > 0.5 && i.y == i32(u.res.y) - 1 && d.x < p.drain * p.dt_) { return vec4f(0.0); }
  if (g.a < 0.5) { var s = vec4f(0.0); if (p.own_ > 0.5) { for (var n = 0; n < 3; n++) { let f = f32(n); let x = 0.5 + (f - 1.0) * 0.29 + 0.07 * sin(p.clock_ * (0.31 + 0.13 * f) + f * 2.0); if (abs(uv.x - x) * aspect() < 0.014 && i.y < 2) { let t = 0.5 + 0.5 * sin(p.clock_ * 0.55 + f * 2.1); var q = mix(vec3f(p.ar, p.ag, p.ab), vec3f(p.br, p.bg, p.bb), smoothstep(0.1, 0.5, t)); q = mix(q, vec3f(p.cr, p.cg, p.cb), smoothstep(0.55, 0.9, t)); s = vec4f(q, 1.0); } } } else { let t = ok(t0(uv)); s = vec4f(t.rgb, power(t)); }
    if (d.y < s.a * p.pour * p.dt_ && s.a > 0.02) { g = vec4f(clamp(s.rgb * (0.82 + 0.36 * d.z), vec3f(0.0), vec3f(16.0)), 1.0); } else { g = vec4f(0.0); } }
  return g; }";
fn falling_sand(cx: &mut Cx) -> Res {
    tame(cx); let (src, wall) = (cx.img(0).cloned(), cx.img(1).cloned()); let g = grid(cx, cx.i("lines") as u32); let walls = ("walls_", wall.is_some() as u8 as f32);
    world(cx, &[g], false, |cx, st, _| {
        // Falling speed is given in picture heights, so a finer grid takes more steps. A grain falls about one cell per step.
        let rate = (cx.f("speed") * g.1 as f32).clamp(1.0, 4000.0); let n = st.ticks(cx, rate, 48);
        for k in 0..n {
            let seed = st.seed(); let (ox, oy) = [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0)][(st.n % 4) as usize];
            let ex = [("dt_", 1.0 / rate), ("seed_", seed), ("ox_", ox), ("oy_", oy), ("own_", src.is_none() as u8 as f32), walls, ("clock_", (st.clock % 10_000.0) as f32)];
            st.f[0].step(cx, FALL, &ex, [src.as_deref(), wall.as_deref(), None, None], (k, n))?;
        }
        show(cx, "fn px_(uv: vec2f) -> vec4f { let n = u.size[0].xy; let i = clamp(vec2i(vec2f(uv.x, 1.0 - uv.y) * n), vec2i(0), vec2i(n) - 1); let c = textureLoad(in0, i, 0); let bg = vec4f(p.bgr, p.bgg, p.bgb, 1.0) * p.bga; if (p.walls_ > 0.5 && power(ok(t1((vec2f(f32(i.x), n.y - 1.0 - f32(i.y)) + 0.5) / n))) > 0.5) { return mix(bg, vec4f(p.wallr, p.wallg, p.wallb, 1.0), p.walla); } return select(bg, vec4f(c.rgb, 1.0), c.a > 0.5); }", &[walls], [Some(&st.f[0].now), wall.as_deref(), None, None])
    })
}

// ----- automaton -----
/// Reads a rule such as B3/S23: born with 3 neighbours, survives with 2 or 3. A third part, such as /C4, adds stages of dying.
fn rule(s: &str) -> Result<(u32, u32, u32), String> {
    let bad = || format!("'{s}' is not a rule; write for example B3/S23, or B2/S/C3 with stages of dying"); let (mut b, mut k, mut c) = (None, None, 2);
    for part in s.trim().split('/') { let part = part.trim(); let Some(head) = part.chars().next() else { return Err(bad()) }; let rest = &part[head.len_utf8()..];
        let mut mask = 0u32; if !matches!(head, 'C' | 'c') { for d in rest.chars() { match d.to_digit(10) { Some(d) if d < 9 => mask |= 1 << d, _ => return Err(bad()) } } }
        match head { 'B' | 'b' => b = Some(mask), 'S' | 's' => k = Some(mask), 'C' | 'c' => c = rest.parse::<u32>().map_err(|_| bad())?.clamp(2, 64), _ => return Err(bad()) } }
    // Birth without any neighbour would make the whole picture flash.
    match (b, k) { (Some(b), Some(_)) if b & 1 == 1 => Err("birth with 0 neighbours is left out, because the whole picture would flash".into()), (Some(b), Some(k)) => Ok((b, k, c)), _ => Err(bad()) }
}
/// r: 0 dead, 1 alive, 2 and more dying. g: age in steps. b: the glow it leaves.
const LIVE: &str = "
fn alive(i: vec2i) -> f32 { if (p.edges > 0.5) { if (any(i < vec2i(0)) || any(i >= vec2i(u.res))) { return 0.0; } return f32(abs(textureLoad(prev, i, 0).r - 1.0) < 0.5); } return f32(abs(textureLoad(prev, wrap(i), 0).r - 1.0) < 0.5); }
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let d = dice(i, p.seed_); let ink = select(0.0, power(ok(t0(uv))), p.has_ > 0.5); if (p.fresh_ > 0.5) { let on = f32(d.x < max(p.fill, ink * 0.5 * f32(p.has_ > 0.5))); return vec4f(on, 0.0, on, 1.0); }
  let c = at(i); let s = floor(c.r + 0.5); var n = 0.0; for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { if (x != 0 || y != 0) { n += alive(i + vec2i(x, y)); } } }
  let bit = 1u << u32(n + 0.5); var r = 0.0; if (s < 0.5) { r = f32((u32(p.birth_) & bit) != 0u); } else if (s < 1.5) { r = select(select(0.0, 2.0, p.stages_ > 2.5), 1.0, (u32(p.stay_) & bit) != 0u); } else { r = s + 1.0; if (r > p.stages_ - 0.5) { r = 0.0; } }
  if (d.x < ink * p.paint * 0.3) { r = 1.0; } let t = dice(i / 5, p.seed_ + 4.0); if (t.x < p.sprinkle * 0.0005 * p.per_ && d.y < 0.5) { r = 1.0; }
  let on = abs(r - 1.0) < 0.5; return vec4f(r, select(0.0, min(c.g + 1.0, 2000.0), on && s > 0.5 && s < 1.5), select(c.b * p.fade_, 1.0, on), 1.0); }";
fn automaton(cx: &mut Cx) -> Res {
    tame(cx); let src = cx.img(0).cloned();
    let r = match cx.m("rule") { "life" => "B3/S23".into(), "high-life" => "B36/S23".into(), "day-and-night" => "B3678/S34678".into(), "maze" => "B3/S12345".into(), "coral" => "B3/S45678".into(), "sparks" => "B2/S/C3".into(), "waves" => "B2/S345/C4".into(), "embers" => "B2/S23/C8".into(), "islands" => "B5678/S45678".into(), _ => cx.s("own") };
    let (birth, stay, stages) = rule(&r)?; let g = grid(cx, cx.i("lines") as u32);
    world(cx, &[g], false, |cx, st, fresh| {
        let rate = cx.f("speed"); let n = st.ticks(cx, rate, 16); let fade = (-3.0 / (cx.f("trail") * rate.max(0.01)).max(0.01)).exp();
        for k in 0..n + fresh as u32 { let ex = [("birth_", birth as f32), ("stay_", stay as f32), ("stages_", stages as f32), ("seed_", st.seed()), ("has_", src.is_some() as u8 as f32), ("fresh_", (fresh && k == 0) as u8 as f32), ("fade_", fade), ("per_", 30.0 / rate.max(1.0))]; st.f[0].step(cx, LIVE, &ex, [src.as_deref(), None, None, None], (k, n))?; }
        show(cx, "fn px_(uv: vec2f) -> vec4f { let n = u.size[0].xy; let q = vec2f(uv.x, 1.0 - uv.y) * n; let i = clamp(vec2i(q), vec2i(0), vec2i(n) - 1); let c = textureLoad(in0, i, 0); let f = abs(q - vec2f(i) - 0.5); let e = 0.5 * (1.0 - p.gap); let r = e * p.round_; let d = length(max(f - (e - r), vec2f(0.0))) - r; let w = max(n.y / u.res.y, 1e-3); let k = select(clamp(0.5 - d / w, 0.0, 1.0), 1.0, p.gap <= 0.0 && p.round_ <= 0.0);
  let bg = vec4f(p.bgr, p.bgg, p.bgb, 1.0) * p.bga; let trail = c.b * c.b; var s = vec4f(p.trailr, p.trailg, p.trailb, 1.0) * trail; if (abs(c.r - 1.0) < 0.5) { s = vec4f(mix(vec3f(p.newr, p.newg, p.newb), vec3f(p.oldr, p.oldg, p.oldb), 1.0 - exp(-c.g / max(p.ripe, 0.1))), 1.0); } s *= k; return s + bg * (1.0 - s.a); }", &[], [Some(&st.f[0].now), None, None, None])
    })
}

// ----- frost -----
/// Ice on a grid of hexagons: every second line is shifted by half a cell. r: vapour, or ice from 1 up. g: near ice. b: when it froze.
const HEX: &str = "
fn side(i: vec2i, k: i32) -> vec2i { let s = i.y & 1; if (k == 0) { return i + vec2i(1, 0); } if (k == 1) { return i + vec2i(-1, 0); } if (k == 2) { return i + vec2i(s - 1, -1); } if (k == 3) { return i + vec2i(s, -1); } if (k == 4) { return i + vec2i(s - 1, 1); } return i + vec2i(s, 1); }
fn damp(i: vec2i) -> f32 { let q = vec2f(i) / u.res.y; return clamp(p.vapour * (1.0 + p.uneven * perlin(vec3f(q * 7.0, 4.0))), 0.02, 0.95); }
";
const NEAR_ICE: &str = "fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let c = at(i); var n = c.r >= 1.0; for (var k = 0; k < 6; k++) { n = n || at(side(i, k)).r >= 1.0; } return vec4f(c.r, f32(n), c.b, 1.0); }";
const FREEZE: &str = "
fn seeded(i: vec2i, uv: vec2f) -> bool { let d = dice(i, 31.0); let m = vec2i(u.res) - 1; let k = i32(p.start); if (p.fresh_ > 0.5) { if (k == 0 && (any(i == vec2i(0)) || any(i == m)) && d.x < 0.12) { return true; } if (k == 1 && all(i == m / 2)) { return true; } if (k == 2 && d.x * u.res.x * u.res.y < p.count * aspect()) { return true; } } return p.has_ > 0.5 && d.y < 0.04 && power(ok(t0(uv))) > 0.5; }
fn px_(uv: vec2f) -> vec4f { let i = cell(uv); let b = damp(i); if (p.fresh_ > 0.5) { return vec4f(select(b, 1.0, seeded(i, uv)), 0.0, 0.0, 1.0); } let c = at(i); var s = select(c.r, 0.0, c.g > 0.5); var a = 0.0; for (var k = 0; k < 6; k++) { let n = at(side(i, k)); a += select(n.r, 0.0, n.g > 0.5); }
  let edge = any(i == vec2i(0)) || any(i == vec2i(u.res) - 1); s = mix(s, a / 6.0, 0.5); if (c.g > 0.5) { s += c.r + p.thick * 0.004; } else { s += (b - s) * p.feed * 0.01; if (edge) { s = b; } }
  if (seeded(i, uv)) { s = max(s, 1.0); } var t = select(0.0, c.b, c.r >= 1.0); if (s >= 1.0) { t = min(t + p.dt_, 100.0); }
  if (p.warm_ > 0.5) { let w = power(ok(t1(uv))); if (w > 0.02) { s = mix(s, b * 0.6, clamp(w * 0.12, 0.0, 1.0)); } } if (p.melt > 0.0 && t > p.melt * (0.7 + 0.6 * dice(i / 3, 5.0).x)) { s = b * 0.6; t = 0.0; }
  return ok(vec4f(min(s, 3.0), 0.0, t, 1.0)); }";
fn frost(cx: &mut Cx) -> Res {
    tame(cx); let (src, warm) = (cx.img(0).cloned(), cx.img(1).cloned()); if cx.m("start") == "picture" && src.is_none() { return Err("connect an image whose bright parts start to freeze, or choose another place to grow from".into()); }
    // The lines of a hexagonal grid lie closer together than the cells within a line.
    let (w, h) = grid(cx, match cx.m("detail") { "low" => 240, "high" => 760, _ => 440 }); let g = (((w as f32 * 0.866).round() as u32).max(8), h);
    world(cx, &[g], false, |cx, st, fresh| {
        let rate = cx.f("speed") * h as f32 / 440.0; let n = st.ticks(cx, rate, 24); let near = format!("{HEX}{NEAR_ICE}"); let grow = format!("{HEX}{FREEZE}");
        for k in 0..n + fresh as u32 { let f = fresh && k == 0; let ex = [("fresh_", f as u8 as f32), ("has_", src.is_some() as u8 as f32), ("warm_", warm.is_some() as u8 as f32), ("dt_", 1.0 / rate.max(1.0))];
            if !f { st.f[0].step(cx, &near, &ex, [None; 4], (k, n))?; } st.f[0].step(cx, &grow, &ex, [src.as_deref(), warm.as_deref(), None, None], (k, n))?; }
        show(cx, "
fn row(y: i32, x: f32) -> vec4f { let n = vec2i(u.size[0].xy); let j = clamp(y, 0, n.y - 1); let s = x - 0.5 * f32(j & 1); let i = i32(floor(s)); let a = textureLoad(in0, vec2i(clamp(i, 0, n.x - 1), j), 0); let b = textureLoad(in0, vec2i(clamp(i + 1, 0, n.x - 1), j), 0); return mix(ice(a), ice(b), fract(s)); }
fn ice(c: vec4f) -> vec4f { let k = smoothstep(0.75, 1.0, c.r); return vec4f(k * (0.45 + 0.55 * clamp(c.r - 0.8, 0.0, 1.0)), k, c.b * k, c.r); }
fn see(q: vec2f) -> vec4f { let g = vec2f(q.x, 1.0 - q.y) * u.size[0].xy - 0.5; let y = i32(floor(g.y)); return mix(row(y, g.x), row(y + 1, g.x), fract(g.y)); }
fn px_(uv: vec2f) -> vec4f { let d = vec2f(0.0022 / aspect(), 0.0022); let c = see(uv); let g = vec2f(see(uv + vec2f(d.x, 0.0)).r - see(uv - vec2f(d.x, 0.0)).r, see(uv + vec2f(0.0, d.y)).r - see(uv - vec2f(0.0, d.y)).r); let light = 0.72 + dot(g, vec2f(-0.7, 0.9)) * 0.75; let glint = pow(clamp(dot(g, vec2f(-0.6, 0.8)) * 1.1, 0.0, 1.0), 3.0);
  let col = mix(vec3f(p.newr, p.newg, p.newb), vec3f(p.oldr, p.oldg, p.oldb), 1.0 - exp(-c.b / max(p.ripe, 0.05))) * clamp(light, 0.15, 1.6) + glint * p.shine; let a = clamp(c.g * (0.35 + 0.75 * c.r) * p.cover, 0.0, 1.0); let bg = vec4f(p.bgr, p.bgg, p.bgb, 1.0) * p.bga; return vec4f(col * a, a) + bg * (1.0 - a); }", &[], [Some(&st.f[0].now), None, None, None])
    })
}

pub fn register(v: &mut Vec<OpDef>) {
    let g = "Generate"; let det = "medium low high";
    v.extend([
        def(I, "slime", g, "Thousands of tiny wanderers follow each other's scent and build living networks, like slime mould. Bright parts of the input attract them.", slime).ins(0, 1).always().menu("start", "Start", "everywhere disc ring picture").f("crowd", "How many (share of the picture)", 0.14, 0.0, 0.6).f("speed", "Steps per second", 90.0, 0.0, 600.0).f("reach", "Looks ahead (cells)", 9.0, 1.0, 40.0).f("angle", "Looks aside (degrees)", 40.0, 0.0, 180.0).f("turn", "Turns by (degrees)", 40.0, 0.0, 180.0).f("restless", "Restlessness", 0.15, 0.0, 2.0).f("linger", "Scent lasts (steps)", 45.0, 1.0, 500.0).f("blur", "Scent spreads", 0.6, 0.0, 1.0).f("lure", "Drawn to the picture", 1.0, -5.0, 5.0).f("bright", "Brightness", 1.0, 0.0, 5.0).color("new", "Busy paths", [1.0, 0.93, 0.6, 1.0]).color("old", "Quiet paths", [0.75, 0.3, 0.06, 1.0]).color("bg", "Background", [0.02, 0.018, 0.03, 1.0]).menu("detail", "Detail", det).pulse("reset", "Reset").common(),
        def(I, "falling_sand", g, "Coloured grains that fall, pile up and slide. Bright parts of input 1 pour sand in their own colours; bright parts of input 2 are solid.", falling_sand).ins(0, 2).always().f("pour", "Pours (grains per cell and second)", 25.0, 0.0, 200.0).f("speed", "Falling speed (heights per second)", 0.8, 0.0, 5.0).f("loose", "Slides", 0.7, 0.0, 1.0).f("runny", "Runs like water", 0.0, 0.0, 1.0).f("drain", "Leaks away at the bottom (grains per second)", 1.2, 0.0, 60.0).int("lines", "Grains from top to bottom", 200, 16, 720).color("a", "Sand 1", [0.96, 0.72, 0.36, 1.0]).color("b", "Sand 2", [0.82, 0.3, 0.22, 1.0]).color("c", "Sand 3", [0.16, 0.45, 0.5, 1.0]).color("wall", "Solid parts", [0.35, 0.36, 0.42, 1.0]).color("bg", "Background", [0.03, 0.03, 0.045, 1.0]).pulse("reset", "Reset").common(),
        def(I, "automaton", g, "Cells that live and die by simple rules, such as the Game of Life. Bright parts of the input bring cells to life.", automaton).ins(0, 1).always().menu("rule", "Rule", "life high-life day-and-night maze coral sparks waves embers islands own").str("own", "Own rule (born / survives)", "B3/S23").f("speed", "Steps per second", 12.0, 0.0, 120.0).int("lines", "Cells from top to bottom", 108, 8, 720).f("fill", "Filled at the start", 0.25, 0.0, 1.0).f("sprinkle", "New life falls in", 1.0, 0.0, 20.0).f("paint", "Input brings life", 1.0, 0.0, 1.0).menu("edges", "Edges", "joined empty").f("ripe", "Grows old in (steps)", 12.0, 0.1, 200.0).f("trail", "Glow after death (seconds)", 1.5, 0.0, 20.0).f("gap", "Gap between cells", 0.12, 0.0, 0.9).f("round_", "Roundness", 0.5, 0.0, 1.0).color("new", "Newborn", [1.0, 0.97, 0.8, 1.0]).color("old", "Old", [0.1, 0.75, 0.7, 1.0]).color("trail", "Glow", [0.28, 0.12, 0.5, 1.0]).color("bg", "Background", [0.02, 0.02, 0.05, 1.0]).pulse("reset", "Reset").common(),
        def(I, "frost", g, "Ice crystals that grow across the picture like frost on a window. They start at the edges or at bright parts of input 1, and bright parts of input 2 melt them.", frost).ins(0, 2).always().menu("start", "Grow from", "edges centre scattered picture").f("count", "Scattered crystals", 9.0, 0.0, 500.0).f("speed", "Growing speed (steps per second)", 420.0, 0.0, 1400.0).f("vapour", "Moisture", 0.46, 0.05, 0.95).f("feed", "Moist air returns", 0.1, 0.0, 5.0).f("thick", "Fills in", 0.3, 0.0, 10.0).f("uneven", "Unevenness", 0.5, 0.0, 1.0).f("melt", "Melts after (seconds, 0 = never)", 0.0, 0.0, 120.0).f("cover", "Cover", 1.0, 0.0, 2.0).f("shine", "Glints", 0.5, 0.0, 3.0).f("ripe", "Changes colour in (seconds)", 4.0, 0.05, 60.0).color("new", "Fresh ice", [0.92, 0.98, 1.0, 1.0]).color("old", "Old ice", [0.5, 0.74, 0.95, 1.0]).color("bg", "Background", [0.015, 0.04, 0.09, 1.0]).menu("detail", "Detail", det).pulse("reset", "Reset").common(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{add, eng, text};
    use super::super::tests::{after, disc, set, small, sum};
    use super::*;
    fn state(e: &mut crate::engine::Engine, n: crate::graph::NodeId, k: usize) -> Vec<[f32; 4]> { let t = e.rt[&n].state.as_ref().unwrap().downcast_ref::<World>().unwrap().f[k].now.clone(); e.gpu.read(&t).unwrap() }
    #[test] fn wanderers_are_never_lost_and_gather() {
        let mut e = eng(); let n = small(&mut e, "slime", &[("crowd", 0.3)], &[]); text(&mut e, n, "detail", "low"); let count = |p: &[[f32; 4]]| p.iter().filter(|c| c[3] > 0.5).count();
        after(&mut e, n, 1, 0.0); let a = count(&state(&mut e, n, 0)); assert!(a > 15_000, "{a}"); after(&mut e, n, 60, 1.0 / 30.0); assert_eq!(count(&state(&mut e, n, 0)), a);
        // Paths form: the scent is far less even than at random.
        let t = state(&mut e, n, 1); let m = t.iter().map(|c| c[0]).sum::<f32>() / t.len() as f32; let s = (t.iter().map(|c| (c[0] - m).powi(2)).sum::<f32>() / t.len() as f32).sqrt(); assert!(s > m * 0.5, "{s} {m}");
        // Food draws them in.
        let f = disc(&mut e, 0.0, 0.0, 0.15); let n = small(&mut e, "slime", &[("lure", 5.0)], &[f]); text(&mut e, n, "detail", "low"); let near = |p: &[[f32; 4]], w: usize| p.iter().enumerate().filter(|(i, c)| { let (x, y) = ((i % w) as f32 - w as f32 / 2.0, (i / w) as f32 - 100.0); c[3] > 0.5 && x * x + y * y < 900.0 }).count();
        after(&mut e, n, 1, 0.0); let s = state(&mut e, n, 0); let w = s.len() / 200; let a = near(&s, w); after(&mut e, n, 90, 1.0 / 30.0); let b = near(&state(&mut e, n, 0), w); assert!(b > a * 3 / 2, "{a} {b}");
    }
    #[test] fn sand_is_kept_and_comes_to_rest() {
        let mut e = eng(); let s = disc(&mut e, 0.0, 0.2, 0.1); let n = small(&mut e, "falling_sand", &[("drain", 0.0), ("lines", 54.0)], &[s]); after(&mut e, n, 20, 1.0 / 30.0); set(&mut e, n, "pour", 0.0); let count = |p: &[[f32; 4]]| p.iter().filter(|c| c[3] > 0.5).count();
        after(&mut e, n, 1, 0.0); let a = count(&state(&mut e, n, 0)); assert!(a > 50, "{a}"); after(&mut e, n, 500, 1.0 / 30.0); let p = state(&mut e, n, 0); assert_eq!(count(&p), a, "grains are neither lost nor made");
        assert_eq!(count(&p[..96 * 27]), 0, "all have fallen"); assert!(count(&p[96 * 53..]) < a, "they pile up"); after(&mut e, n, 10, 1.0 / 30.0); assert_eq!(p, state(&mut e, n, 0), "and lie still");
        // Water levels out where sand makes a hill, and a floor of solid cells holds everything up.
        set(&mut e, n, "runny", 1.0); after(&mut e, n, 200, 1.0 / 30.0); let q = state(&mut e, n, 0); let hi = |p: &[[f32; 4]]| p.iter().position(|c| c[3] > 0.5).unwrap() / 96; assert!(hi(&q) > hi(&p), "{} {}", hi(&q), hi(&p));
        set(&mut e, n, "drain", 60.0); after(&mut e, n, 60, 1.0 / 30.0); assert_eq!(count(&state(&mut e, n, 0)), 0, "drained");
        let w = add(&mut e, "rectangle_image", &[("sizex", 3.0), ("sizey", 0.1), ("cy", -0.1), ("resw", 96.0), ("resh", 54.0)], &[]); let n = small(&mut e, "falling_sand", &[("lines", 54.0)], &[s, w]); after(&mut e, n, 90, 1.0 / 30.0); let p = state(&mut e, n, 0); assert!(count(&p) > 20 && count(&p[96 * 36..]) == 0);
    }
    #[test] fn rules_are_read() {
        assert_eq!(rule("B3/S23"), Ok((8, 12, 2))); assert_eq!(rule(" b2/s/c3 "), Ok((4, 0, 3))); for bad in ["", "/", "3/23", "B9/S1", "B3", "B3/S2x", "B2/S/Cx", "é/ß"] { assert!(rule(bad).is_err(), "{bad}"); } assert!(rule("B0/S1").unwrap_err().contains("flash"));
        let mut e = eng(); let n = small(&mut e, "automaton", &[], &[]); text(&mut e, n, "rule", "own"); text(&mut e, n, "own", "hello"); e.step(0.01); e.output(n, 0); assert!(e.error(n).unwrap().contains("B3/S23")); e.finish(); text(&mut e, n, "own", "B3/S23"); after(&mut e, n, 2, 0.1);
    }
    #[test] fn a_block_stays_and_a_bar_blinks() {
        // Checked against the same rule worked out by hand.
        let mut e = eng(); let n = small(&mut e, "automaton", &[("lines", 54.0), ("sprinkle", 0.0), ("speed", 10.0), ("fill", 0.3)], &[]); after(&mut e, n, 1, 0.0); let on = |p: &[[f32; 4]]| p.iter().map(|c| (c[0] - 1.0).abs() < 0.5).collect::<Vec<bool>>(); let mut a = on(&state(&mut e, n, 0)); assert!(a.iter().filter(|x| **x).count() > 1000);
        for _ in 0..12 { after(&mut e, n, 1, 0.1001); let b: Vec<bool> = (0..a.len()).map(|i| { let (x, y) = (i % 96, i / 96); let k = (0..9).filter(|k| *k != 4 && a[(y + 53 + k / 3) % 54 * 96 + (x + 95 + k % 3) % 96]).count(); k == 3 || (k == 2 && a[i]) }).collect(); a = on(&state(&mut e, n, 0)); assert!(a == b, "a step follows the rule"); }
    }
    #[test] fn frost_grows_inward_and_melts() {
        let mut e = eng(); let n = small(&mut e, "frost", &[("speed", 700.0)], &[]); text(&mut e, n, "detail", "low"); let ice = |p: &[[f32; 4]]| p.iter().filter(|c| c[0] >= 1.0).count();
        after(&mut e, n, 1, 0.0); let a = ice(&state(&mut e, n, 0)); after(&mut e, n, 20, 1.0 / 30.0); let b = ice(&state(&mut e, n, 0)); after(&mut e, n, 60, 1.0 / 30.0); let p = state(&mut e, n, 0); let c = ice(&p); assert!(a > 20 && b > a * 5 && c > b, "{a} {b} {c}");
        let warm = add(&mut e, "constant_image", &[("resw", 96.0), ("resh", 54.0)], &[]); for k in ["colorr", "colorg", "colorb"] { set(&mut e, warm, k, 1.0); } e.g.connect(warm, 0, n, 1).unwrap(); after(&mut e, n, 40, 1.0 / 30.0); assert!(ice(&state(&mut e, n, 0)) < c / 20);
        let s = disc(&mut e, 0.0, 0.0, 0.1); let n = small(&mut e, "frost", &[], &[s]); text(&mut e, n, "start", "picture"); let p = after(&mut e, n, 40, 1.0 / 30.0); assert!(p[27 * 96 + 48][2] > p[2][2] + 0.1); assert!(sum(&p[..96]) < 96.0 * 0.2);
    }
}
