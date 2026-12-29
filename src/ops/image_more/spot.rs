//! Pictures for the small networks that look for hands and faces: turned squares are cut out of a photo and places are turned back.

pub type P = [f32; 2];
pub fn sub(a: P, b: P) -> P { [a[0] - b[0], a[1] - b[1]] }
pub fn len(a: P) -> f32 { a[0].hypot(a[1]) }

/// Red, green, blue and alpha from 0 to 255, top row first.
pub struct Photo { pub w: usize, pub h: usize, pub px: Vec<u8> }
/// A turned square of the picture, in pixels. `down` is the direction from its top to its bottom, one long: from the fingers to the wrist, from the forehead to the chin.
#[derive(Clone, Copy, Debug)] pub struct Square { pub mid: P, pub side: f32, pub down: P }
impl Square {
    pub fn right(&self) -> P { [self.down[1], -self.down[0]] }
    /// From -0.5 to 0.5 inside the square to a place in the picture.
    pub fn place(&self, u: f32, v: f32) -> P { let (r, d, s) = (self.right(), self.down, self.side); [self.mid[0] + (r[0] * u + d[0] * v) * s, self.mid[1] + (r[1] * u + d[1] * v) * s] }
}
impl Photo {
    /// The square as `n` by `n` numbers from 0 to 1: all red, then green, then blue. Outside the picture everything is black.
    pub fn cut(&self, q: &Square, n: usize) -> Vec<f32> {
        // Large squares are averaged from several places per pixel, or thin things would vanish.
        let k = (q.side / n as f32).round().clamp(1.0, 4.0) as usize; let (step, scale) = (1.0 / (n * k) as f32, 1.0 / (255 * k * k) as f32); let mut o = vec![[0.0f32; 3]; n * n]; let (wide, high) = (self.w as isize, self.h as isize); let r = q.right();
        for y in 0..n * k { let v = (y as f32 + 0.5) * step - 0.5; let start = q.place(0.5 * step - 0.5, v); let line = &mut o[y / k * n..][..n]; for x in 0..n * k {
            let along = x as f32 * step * q.side; let (px, py) = (start[0] + r[0] * along - 0.5, start[1] + r[1] * along - 0.5); let (fx, fy) = (px.floor(), py.floor()); let (ix, iy, tx, ty) = (fx as isize, fy as isize, px - fx, py - fy);
            if ix < -1 || iy < -1 || ix >= wide || iy >= high { continue; } let c = &mut line[x / k]; let (l, m) = ((1.0 - ty) * scale, ty * scale); let w = [(1.0 - tx) * l, tx * l, (1.0 - tx) * m, tx * m];
            if ix >= 0 && iy >= 0 && ix + 1 < wide && iy + 1 < high { let at = (iy as usize * self.w + ix as usize) * 4; let (a, b) = (&self.px[at..at + 8], &self.px[at + self.w * 4..][..8]); for i in 0..3 { c[i] += a[i] as f32 * w[0] + a[i + 4] as f32 * w[1] + b[i] as f32 * w[2] + b[i + 4] as f32 * w[3]; } continue; }
            for (i, w) in w.into_iter().enumerate() { let (x, y) = (ix + (i & 1) as isize, iy + (i >> 1) as isize); if x < 0 || y < 0 || x >= wide || y >= high { continue; } let p = &self.px[(y as usize * self.w + x as usize) * 4..][..3]; for i in 0..3 { c[i] += p[i] as f32 * w; } }
        } } (0..3).flat_map(|i| o.iter().map(move |c| c[i])).collect()
    }
}
/// Shared area of two boxes as a part of the area they cover together.
fn overlap(a: P, s: P, b: P, t: P) -> f32 { let side = |i: usize| ((a[i] + s[i] / 2.0).min(b[i] + t[i] / 2.0) - (a[i] - s[i] / 2.0).max(b[i] - t[i] / 2.0)).max(0.0); let both = side(0) * side(1); both / (s[0] * s[1] + t[0] * t[1] - both).max(1e-9) }

/// One round of following up to two things. First everything known is looked at where it is expected (`next`), then `search` is told
/// what is in sight and proposes new places if something is missing. `look` answers None when it is not sure enough. Also says which finds are new.
pub fn chase<L: Send>(next: &[Option<Square>; 2], most: usize, count: &mut u32, look: impl Fn(&Square) -> Option<L> + Sync, search: impl Fn(&[Option<L>; 2]) -> Vec<Square>, same: impl Fn(&L, &L) -> bool) -> ([Option<L>; 2], [bool; 2]) {
    // Two are looked at side by side.
    let mut got = match next { [Some(a), Some(b)] => std::thread::scope(|s| { let t = s.spawn(|| look(a)); let y = look(b); [t.join().ok().flatten(), y] }), [a, b] => [a.as_ref().and_then(&look), b.as_ref().and_then(&look)] };
    if let [Some(a), Some(b)] = &got && same(a, b) { got[1] = None; }
    // While one is in sight, looking for the second now and then is enough.
    let mut new = [false; 2]; let have = got.iter().flatten().count(); *count = count.wrapping_add(1);
    if have == 0 || (have < most && count.is_multiple_of(4)) { for q in search(&got).into_iter().take(4) {
        let Some(free) = (0..most).find(|i| got[*i].is_none()) else { break }; let Some(l) = look(&q) else { continue }; if got.iter().flatten().any(|g| same(g, &l)) { continue; } new[free] = true; got[free] = Some(l);
    } }
    (got, new)
}
/// The same thing is often reported many times. Of boxes that lie on each other only the first is kept.
pub fn distinct<T>(v: Vec<T>, spot: impl Fn(&T) -> (P, P)) -> Vec<T> { let mut o: Vec<T> = vec![]; for p in v { let (m, s) = spot(&p); if o.iter().all(|q| { let (n, t) = spot(q); overlap(m, s, n, t) < 0.3 }) { o.push(p); } } o }

#[cfg(test)] mod tests {
    use super::*;
    fn close(a: &[f32], b: &[f32], by: f32) { assert_eq!(a.len(), b.len()); for (a, b) in a.iter().zip(b) { assert!((a - b).abs() < by, "{a} is not {b}"); } }
    #[test] fn squares_are_cut_out_turned() {
        // Red grows to the right and green downwards.
        let im = Photo { w: 100, h: 60, px: (0..6000).flat_map(|i| [(i % 100 * 2) as u8, (i / 100 * 4) as u8, 0, 255]).collect() }; let get = |v: &[f32], n: usize, x: usize, y: usize| [v[y * n + x] * 255.0 / 2.0, v[n * n + y * n + x] * 255.0 / 4.0];
        let v = im.cut(&Square { mid: [50.0, 30.0], side: 20.0, down: [0.0, 1.0] }, 20); close(&get(&v, 20, 0, 0), &[40.0, 20.0], 0.01); close(&get(&v, 20, 19, 5), &[59.0, 25.0], 0.01);
        // Fingers point to the right: the top of the cut-out is the right side.
        let v = im.cut(&Square { mid: [50.0, 30.0], side: 20.0, down: [-1.0, 0.0] }, 20); close(&get(&v, 20, 0, 0), &[59.0, 20.0], 0.01); close(&get(&v, 20, 19, 19), &[40.0, 39.0], 0.01);
        let v = im.cut(&Square { mid: [0.0, 0.0], side: 20.0, down: [0.0, 1.0] }, 10); assert!(v[0] == 0.0 && v[99] > 0.0);
    }
}
