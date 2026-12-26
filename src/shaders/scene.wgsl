struct Light { pos: vec4f, dir: vec4f, color: vec4f, extra: vec4f }
struct Scene { vp: mat4x4f, view: mat4x4f, shadow: mat4x4f, eye: vec4f, res: vec4f, ambient: vec4f, fog: vec4f, info: vec4f, env: vec4f, lights: array<Light, 8> }
struct Mat { color: vec4f, spec: vec4f, emit: vec4f, k: vec4f, user: vec4f, flags: vec4f }
@group(0) @binding(0) var<uniform> S: Scene;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_s: sampler_comparison;
@group(0) @binding(3) var glossy_map: texture_2d<f32>;
@group(0) @binding(4) var soft_map: texture_2d<f32>;
@group(0) @binding(5) var sky_s: sampler;
@group(1) @binding(0) var<uniform> M: Mat;
@group(1) @binding(1) var smp: sampler;
@group(1) @binding(2) var color_map: texture_2d<f32>;
@group(1) @binding(3) var env_map: texture_2d<f32>;
struct I { @location(0) p: vec3f, @location(1) n: vec3f, @location(2) uv: vec2f, @location(3) c: vec4f, @location(4) size: f32,
  @location(5) m0: vec4f, @location(6) m1: vec4f, @location(7) m2: vec4f, @location(8) m3: vec4f, @location(9) ic: vec4f }
struct F { @builtin(position) pos: vec4f, @location(0) world: vec3f, @location(1) n: vec3f, @location(2) uv: vec2f, @location(3) c: vec4f, @location(4) sprite: f32 }
fn model(i: I) -> mat4x4f { return mat4x4f(i.m0, i.m1, i.m2, i.m3); }
@vertex fn vs_mesh(i: I) -> F {
  let m = model(i); let w = m * vec4f(i.p, 1.0);
  let a = m[0].xyz; let b = m[1].xyz; let c = m[2].xyz;
  let n = cross(b, c) * i.n.x + cross(c, a) * i.n.y + cross(a, b) * i.n.z;
  let det = dot(a, cross(b, c));
  return F(S.vp * w, w.xyz, n * sign(det), i.uv, i.c * i.ic, 0.0);
}
// n holds the segment's other end; uv.x the side, uv.y which end
@vertex fn vs_line(i: I) -> F {
  let m = model(i); let w = m * vec4f(i.p, 1.0);
  var a = S.vp * w; var b = S.vp * (m * vec4f(i.n, 1.0));
  if (a.w < 0.001) { a = mix(a, b, clamp((0.001 - a.w) / (b.w - a.w), 0.0, 1.0)); }
  if (b.w < 0.001) { b = mix(b, a, clamp((0.001 - b.w) / (a.w - b.w), 0.0, 1.0)); }
  let d = (b.xy / b.w - a.xy / a.w) * S.res.xy * select(1.0, -1.0, i.uv.y > 0.5);
  let l = length(d); let t = select(vec2f(1.0, 0.0), d / max(l, 1e-6), l > 1e-6);
  let off = vec2f(-t.y, t.x) * i.uv.x * M.k.w * i.size;
  return F(vec4f(a.xy + off / S.res.xy * a.w, a.z - 0.0001 * a.w, a.w), w.xyz, S.eye.xyz - w.xyz, vec2f(i.uv.y, 0.5), i.c * i.ic, 0.0);
}
@vertex fn vs_point(i: I) -> F {
  let m = model(i); let w = m * vec4f(i.p, 1.0);
  let r = vec3f(S.view[0].x, S.view[1].x, S.view[2].x); let up = vec3f(S.view[0].y, S.view[1].y, S.view[2].y);
  var s = i.size * abs(M.user.w) * 0.5 * length(m[0].xyz);
  // GPU points never get thinner than a pixel, so distant clouds do not flicker away.
  var round = 1.0; if (M.user.w < 0.0 && s > 0.0) { let least = 1.2 * (S.vp * w).w / max(abs((S.vp * vec4f(up, 0.0)).y) * S.res.y, 1e-6); if (s < least * 1.5) { round = 0.25; } s = max(s, least); }
  let q = w.xyz + (r * i.uv.x + up * i.uv.y) * s;
  return F(S.vp * vec4f(q, 1.0), q, S.eye.xyz - q, i.uv * 0.5 + 0.5, i.c * i.ic, round);
}
@vertex fn vs_shadow(i: I) -> @builtin(position) vec4f { return S.shadow * (model(i) * vec4f(i.p, 1.0)); }
fn shade_shadow(w: vec3f, n: vec3f) -> f32 {
  if (S.info.y < 0.5) { return 1.0; }
  let q = S.shadow * vec4f(w + n * S.info.w, 1.0); let c = q.xyz / q.w; let uv = vec2f(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
  if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || c.z > 1.0 || q.w <= 0.0) { return 1.0; }
  var s = 0.0; let d = 1.0 / f32(textureDimensions(shadow_map).x);
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { s += textureSampleCompareLevel(shadow_map, shadow_s, uv + vec2f(f32(x), f32(y)) * d * 1.3, c.z - 0.0008); } }
  return s / 9.0;
}
fn env(d: vec3f) -> vec3f { return textureSampleLevel(env_map, smp, vec2f(atan2(d.x, -d.z) / 6.2831853 + 0.5, acos(clamp(d.y, -1.0, 1.0)) / 3.14159265), 0.0).rgb; }
fn sky_uv(d: vec3f) -> vec2f { return vec2f(atan2(d.x, -d.z) / 6.2831853 + 0.5 + S.env.w, acos(clamp(d.y, -1.0, 1.0)) / 3.14159265); }
fn sky_glossy(d: vec3f, rough: f32) -> vec3f { return textureSampleLevel(glossy_map, sky_s, sky_uv(d), rough * 5.0).rgb * S.env.rgb; }
fn sky_soft(d: vec3f) -> vec3f { return textureSampleLevel(soft_map, sky_s, sky_uv(d), 0.0).rgb * S.env.rgb; }
//USER
@fragment fn fs(f: F) -> @location(0) vec4f { return surface(f); }
// GPU points come in any order, so soft edges cover some of a pixel's samples instead of blending.
struct Dot { @location(0) c: vec4f, @builtin(sample_mask) mask: u32 }
@fragment fn fs_dot(f: F) -> Dot {
  let c = surface(f); let n = S.res.z; let grain = fract(52.98 * fract(dot(f.pos.xy + fract(f.world.xy * 91.7) * 64.0, vec2f(0.0671, 0.00584))));
  let k = u32(clamp(c.a, 0.0, 1.0) * n + select(0.5, grain, n > 1.5)); if (k == 0u) { discard; }
  let turn = u32(grain * 4.0); var m = (1u << k) - 1u; if (n > 1.5) { m = ((m << turn) | (m >> (4u - turn))) & 15u; }
  return Dot(vec4f(c.rgb / max(c.a, 1e-4), 1.0), m);
}
fn surface(f: F) -> vec4f {
  var base = M.color * f.c;
  if (M.flags.x > 0.5) { base *= textureSample(color_map, smp, vec2f(f.uv.x, 1.0 - f.uv.y)); }
  if (f.sprite > 0.5 && M.flags.x < 0.5) { let r = length(f.uv - 0.5) * 2.0; base.a *= 1.0 - smoothstep(0.7, 1.0, r); }
  if (base.a < 0.004) { discard; }
  let v = normalize(S.eye.xyz - f.world);
  var n = normalize(f.n + vec3f(0.0, 0.0, 1e-9));
  if (dot(n, v) < 0.0 && M.flags.z > 0.5) { n = -n; }
  let mode = S.info.z; let kind = M.k.x;
  if (mode > 0.5) {
    if (mode < 1.5) { return vec4f(vec3f(-(S.view * vec4f(f.world, 1.0)).z), 1.0); }
    if (mode < 2.5) { return vec4f(n * 0.5 + 0.5, 1.0); }
    if (mode < 3.5) { return vec4f(f.world, 1.0); }
    return vec4f(f.uv, 0.0, 1.0);
  }
  var col = base.rgb;
  if (kind > 0.5 && kind < 1.5 || kind > 1.5 && kind < 2.5 || kind > 3.5 && kind < 4.5) {
    let rough = clamp(M.k.y, 0.04, 1.0); let metal = M.k.z; let shin = M.spec.w;
    let f0 = mix(vec3f(0.04), base.rgb, metal);
    var acc = S.ambient.rgb * base.rgb;
    for (var i = 0u; i < u32(S.info.x); i++) {
      let L = S.lights[i]; var l = -L.dir.xyz; var at = 1.0;
      if (L.pos.w > 0.5) { let d = L.pos.xyz - f.world; let r = length(d); l = d / max(r, 1e-5); if (L.extra.x > 0.0) { at = clamp(1.0 - r / L.extra.x, 0.0, 1.0); at *= at; } }
      if (L.pos.w > 1.5) { at *= smoothstep(L.extra.y, L.extra.z, dot(-l, L.dir.xyz)); }
      if (L.extra.w > 0.5) { at *= shade_shadow(f.world, n); }
      let nl = max(dot(n, l), 0.0); let h = normalize(l + v); let nh = max(dot(n, h), 0.0); let c = L.color.rgb * at;
      if (kind < 1.5) { acc += c * (base.rgb * nl + M.spec.rgb * pow(nh, max(shin, 1.0)) * step(0.0001, nl)); }
      else if (kind < 2.5) {
        let a = rough * rough; let a2 = a * a; let q = nh * nh * (a2 - 1.0) + 1.0; let D = a2 / (3.14159265 * q * q);
        let nv = max(dot(n, v), 1e-4); let k = (rough + 1.0) * (rough + 1.0) / 8.0; let G = nl / (nl * (1.0 - k) + k) * nv / (nv * (1.0 - k) + k);
        let Fr = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
        acc += c * nl * ((1.0 - Fr) * (1.0 - metal) * base.rgb + D * G * Fr / max(4.0 * nl * nv, 1e-4) * 3.14159265);
      } else { let steps = 3.0; acc += c * base.rgb * ceil(nl * steps) / steps + c * M.spec.rgb * step(0.95, nh) * step(0.0001, nl); }
    }
    let nv = max(dot(n, v), 0.0);
    if (M.flags.y > 0.5) { let fr = f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0); let r = env(reflect(-v, n)); if (kind > 1.5 && kind < 2.5) { acc += mix(r, env(n), rough) * fr + env(n) * base.rgb * (1.0 - metal) * 0.3; } else { acc += r * M.spec.rgb; } }
    if (S.res.w > 0.5) {
      if (kind > 1.5 && kind < 2.5) { let fr = f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0); acc += sky_glossy(reflect(-v, n), rough) * fr + sky_soft(n) * base.rgb * (1.0 - fr) * (1.0 - metal); }
      else { acc += sky_soft(n) * base.rgb; if (kind < 1.5) { acc += sky_glossy(reflect(-v, n), sqrt(2.0 / (max(shin, 1.0) + 2.0))) * M.spec.rgb; } }
    }
    acc += M.flags.w * pow(1.0 - nv, 3.0) * vec3f(1.0);
    col = acc;
  } else if (kind > 4.5 && kind < 5.5) { col = n * 0.5 + 0.5; }
  col += M.emit.rgb;
  var out = vec4f(col, base.a);
  //CALL
  if (S.fog.w > 0.0) { out = vec4f(mix(out.rgb, S.fog.rgb, 1.0 - exp(-length(S.eye.xyz - f.world) * S.fog.w)), out.a); }
  return vec4f(out.rgb * out.a, out.a * (1.0 - M.emit.w));
}
