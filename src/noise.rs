//! Gradient noise shared by signals, meshes and expressions.
fn h(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ (z as u32).wrapping_mul(0xcb1ab31f);
    h ^= h >> 13; h = h.wrapping_mul(0x5bd1e995); h ^ (h >> 15)
}
fn g(h: u32, x: f32, y: f32, z: f32) -> f32 {
    const G: [[f32; 3]; 12] = [[1., 1., 0.], [-1., 1., 0.], [1., -1., 0.], [-1., -1., 0.], [1., 0., 1.], [-1., 0., 1.], [1., 0., -1.], [-1., 0., -1.], [0., 1., 1.], [0., -1., 1.], [0., 1., -1.], [0., -1., -1.]];
    let v = G[(h % 12) as usize];
    v[0] * x + v[1] * y + v[2] * z
}
/// Perlin-style noise, roughly -1..1.
pub fn noise3(x: f32, y: f32, z: f32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (i, j, k) = (fx as i32, fy as i32, fz as i32);
    let (x, y, z) = (x - fx, y - fy, z - fz);
    let f = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v, w) = (f(x), f(y), f(z));
    let c = |a: i32, b: i32, d: i32| g(h(i.wrapping_add(a), j.wrapping_add(b), k.wrapping_add(d)), x - a as f32, y - b as f32, z - d as f32);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(l(l(c(0, 0, 0), c(1, 0, 0), u), l(c(0, 1, 0), c(1, 1, 0), u), v), l(l(c(0, 0, 1), c(1, 0, 1), u), l(c(0, 1, 1), c(1, 1, 1), u), v), w)
}
pub fn fbm(x: f32, y: f32, z: f32, oct: i32, gain: f32) -> f32 {
    let (mut s, mut a, mut f, mut n) = (0.0, 1.0, 1.0, 0.0);
    for _ in 0..oct.clamp(1, 12) { s += a * noise3(x * f, y * f, z * f); n += a; a *= gain; f *= 2.0; }
    s / n
}
