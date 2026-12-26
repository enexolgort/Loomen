# Poster: cells, mirrors and printed dots, like an old jazz record sleeve that moves.
r = op('/')
v = r.create('voronoi_image', 'cells', x=0, y=0, count=5, speed=0.5, hue=0.68, vary=0.25, sat=0.55, border=0)
k = r.create('kaleidoscope', 'mirrors', x=200, y=0, segments=10, zoom=0.8)
k.connect(v)
k.par.angle.expr = 'absTime.seconds * 14'
k.par.source.expr = 'absTime.seconds * 9'
s = r.create('shader', 'poster', x=400, y=0)
s.connect(k)
s.text = """// Two inks on dark paper: dot size follows the brightness of the picture.
fn screen(uv: vec2f, angle: f32, size: f32, v: f32) -> f32 {
  let q = rot((uv - 0.5) * vec2f(aspect(), 1.0), angle) * size; let c = fract(q) - 0.5;
  return smoothstep(0.06, -0.06, length(c) - sqrt(clamp(v, 0.0, 1.0)) * 0.62);
}
fn image(uv: vec2f) -> vec4f {
  let k = 44.0 / min(aspect(), 1.0); let c = t0(uv).rgb; let l = luma(c);
  var o = vec3f(0.06, 0.065, 0.13);
  o = mix(o, vec3f(0.35, 0.42, 0.98), screen(uv, 0.26, k, c.b * 0.75));
  o = mix(o, vec3f(0.74, 0.93, 0.26), screen(uv, 1.3, k, smoothstep(0.35, 0.75, l)));
  let q = (uv - 0.5) * vec2f(aspect(), 1.0) / min(aspect(), 1.0); let d = length(q);
  o = mix(o, vec3f(0.96, 0.94, 0.88), smoothstep(0.012, 0.004, abs(d - 0.31 - 0.015 * sin(atan2(q.y, q.x) * 10.0 + u.time * 4.0))));
  return vec4f(o, 1.0);
}
"""
s.display = 1
