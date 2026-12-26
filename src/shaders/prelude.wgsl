struct U { time: f32, frame: f32, dt: f32, pass_: f32, res: vec2f, passes: f32, count: f32, size: array<vec4f, 5> }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var s_clamp: sampler;
@group(0) @binding(3) var s_repeat: sampler;
@group(0) @binding(4) var in0: texture_2d<f32>;
@group(0) @binding(5) var in1: texture_2d<f32>;
@group(0) @binding(6) var in2: texture_2d<f32>;
@group(0) @binding(7) var in3: texture_2d<f32>;
@group(0) @binding(8) var prev: texture_2d<f32>;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return V(vec4f(p * 2.0 - 1.0, 0.0, 1.0), p);
}
const PI = 3.14159265359;
const TAU = 6.28318530718;
fn fl(q: vec2f) -> vec2f { return vec2f(q.x, 1.0 - q.y); }
fn t0(q: vec2f) -> vec4f { return textureSampleLevel(in0, s_clamp, fl(q), 0.0); }
fn t1(q: vec2f) -> vec4f { return textureSampleLevel(in1, s_clamp, fl(q), 0.0); }
fn t2(q: vec2f) -> vec4f { return textureSampleLevel(in2, s_clamp, fl(q), 0.0); }
fn t3(q: vec2f) -> vec4f { return textureSampleLevel(in3, s_clamp, fl(q), 0.0); }
fn tp(q: vec2f) -> vec4f { return textureSampleLevel(prev, s_clamp, fl(q), 0.0); }
fn mirror(q: vec2f) -> vec2f { return 1.0 - abs(fract(q * 0.5) * 2.0 - 1.0); }
// extend: 0 zero, 1 hold, 2 repeat, 3 mirror
fn t0x(q: vec2f, ext: f32) -> vec4f {
  if (ext < 0.5) { if (any(q < vec2f(0.0)) || any(q > vec2f(1.0))) { return vec4f(0.0); } return t0(q); }
  if (ext < 1.5) { return t0(q); }
  if (ext < 2.5) { return textureSampleLevel(in0, s_repeat, fl(q), 0.0); }
  return t0(mirror(q));
}
fn px() -> vec2f { return 1.0 / u.res; }
fn aspect() -> f32 { return u.res.x / u.res.y; }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }
fn unpre(c: vec4f) -> vec4f { return vec4f(c.rgb / max(c.a, 1e-5), c.a); }
fn pre(c: vec4f) -> vec4f { return vec4f(c.rgb * c.a, c.a); }
fn rot(q: vec2f, a: f32) -> vec2f { let c = cos(a); let s = sin(a); return vec2f(c * q.x - s * q.y, s * q.x + c * q.y); }
fn hsv2rgb(c: vec3f) -> vec3f { let k = abs(fract(c.xxx + vec3f(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0); return c.z * mix(vec3f(1.0), clamp(k - 1.0, vec3f(0.0), vec3f(1.0)), c.y); }
fn rgb2hsv(c: vec3f) -> vec3f {
  let mx = max(c.r, max(c.g, c.b)); let mn = min(c.r, min(c.g, c.b)); let d = mx - mn;
  var h = 0.0;
  if (d > 1e-6) { if (mx == c.r) { h = (c.g - c.b) / d; } else if (mx == c.g) { h = 2.0 + (c.b - c.r) / d; } else { h = 4.0 + (c.r - c.g) / d; } }
  return vec3f(fract(h / 6.0 + 1.0), select(0.0, d / mx, mx > 1e-6), mx);
}
fn hash3(q: vec3f) -> vec3f {
  var v = vec3u(bitcast<vec3u>(vec3i(q))) * vec3u(1664525u, 1013904223u, 2654435769u) + 1013904223u;
  v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; v ^= v >> vec3u(16u); v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
  return vec3f(v & vec3u(0xffffffu)) / 16777215.0;
}
fn perlin(q: vec3f) -> f32 {
  let i = floor(q); let f = fract(q); let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  var r = array<f32, 8>();
  for (var k = 0; k < 8; k++) { let o = vec3f(f32(k & 1), f32((k >> 1) & 1), f32((k >> 2) & 1)); r[k] = dot(normalize(hash3(i + o) * 2.0 - 1.0 + 1e-4), f - o); }
  return 1.2 * mix(mix(mix(r[0], r[1], w.x), mix(r[2], r[3], w.x), w.y), mix(mix(r[4], r[5], w.x), mix(r[6], r[7], w.x), w.y), w.z);
}
fn worley(q: vec3f) -> vec2f {
  let i = floor(q); let f = fract(q); var d = vec2f(9.0);
  for (var z = -1; z <= 1; z++) { for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
    let o = vec3f(f32(x), f32(y), f32(z)); let e = o + hash3(i + o) - f; let l = dot(e, e);
    if (l < d.x) { d = vec2f(l, d.x); } else if (l < d.y) { d.y = l; }
  } } }
  return sqrt(d);
}
