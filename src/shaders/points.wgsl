struct U { time: f32, frame: f32, dt: f32, cap: u32, row: u32, pass_: u32, b: u32, c: u32 }
@group(0) @binding(0) var<uniform> u: U;
const PI = 3.14159265359;
const TAU = 6.28318530718;
fn fin(x: f32) -> bool { return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u; }
fn fin3(q: vec3f) -> bool { return fin(q.x) && fin(q.y) && fin(q.z); }
fn pcg(x: u32) -> u32 { let s = x * 747796405u + 2891336453u; let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u; return (w >> 22u) ^ w; }
// Random numbers 0..1: the same i and k always give the same value.
fn rnd(i: u32, k: u32) -> f32 { return f32(pcg(i ^ pcg(k)) >> 8u) / 16777216.0; }
fn rnd3(i: u32, k: u32) -> vec3f { let h = pcg(i ^ pcg(k)); return vec3f(f32(h >> 8u), f32(pcg(h) >> 8u), f32(pcg(h + 77u) >> 8u)) / 16777216.0; }
// Random direction, and random spot inside the unit ball.
fn dir3(i: u32, k: u32) -> vec3f { let r = rnd3(i, k); let z = r.x * 2.0 - 1.0; let s = sqrt(max(0.0, 1.0 - z * z)); return vec3f(s * cos(r.y * TAU), s * sin(r.y * TAU), z); }
fn ball3(i: u32, k: u32) -> vec3f { return dir3(i, k) * pow(rnd(i, k + 501u), 1.0 / 3.0); }
fn unit(q: vec3f, other: vec3f) -> vec3f { let l = length(q); if (l > 1e-12 && fin(l)) { return q / l; } return other; }
// Smooth noise with its slopes. The lattice values swing with t, so it changes in place.
struct Field { v: vec3f, dx: vec3f, dy: vec3f, dz: vec3f }
fn field(q: vec3f, t: f32) -> Field {
  let i = floor(q); let f = q - i; let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0); let d = 30.0 * f * f * (f * (f - 2.0) + 1.0);
  var c = array<vec3f, 8>();
  for (var k = 0u; k < 8u; k++) { let h = hash3(i + vec3f(f32(k & 1u), f32((k >> 1u) & 1u), f32((k >> 2u) & 1u))); c[k] = sin(TAU * h + t * (1.0 + h.yzx)); }
  let a0 = c[1] - c[0]; let a1 = c[3] - c[2]; let a2 = c[5] - c[4]; let a3 = c[7] - c[6];
  let x0 = c[0] + a0 * w.x; let x1 = c[2] + a1 * w.x; let x2 = c[4] + a2 * w.x; let x3 = c[6] + a3 * w.x;
  let y0 = mix(x0, x1, w.y); let y1 = mix(x2, x3, w.y);
  return Field(mix(y0, y1, w.z), mix(mix(a0, a1, w.y), mix(a2, a3, w.y), w.z) * d.x, mix(x1 - x0, x3 - x2, w.z) * d.y, (y1 - y0) * d.z);
}
// Swirling flow that never bunches points together.
fn curl(q: vec3f, t: f32) -> vec3f { let f = field(q, t); return vec3f(f.dy.z - f.dz.y, f.dz.x - f.dx.z, f.dx.y - f.dy.x) * 0.5; }
