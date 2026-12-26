# Ink: coloured smoke that never stops flowing. The picture bends itself: each frame is pushed along by noise and fed back.
r = op('/')
n = r.create('noise_image', 'currents', x=0, y=0, period=0.45, octaves=3, speed=0.25, mono=0)
z = r.create('constant_image', 'empty', x=0, y=150, colora=0)
f = r.create('feedback', 'last_frame', x=200, y=150, target='flow')
f.connect(z)
d = r.create('displace', 'push', x=400, y=100, wx=0.022, wy=0.022, extend='mirror')
d.connect(f, 0)
d.connect(n, 1)
e = r.create('level', 'fade', x=600, y=100, opacity=0.9985)
e.connect(d)
s = r.create('shader', 'drops', x=400, y=280)
s.text = """// Three drops of ink circling each other.
fn image(uv: vec2f) -> vec4f {
  let q = (uv - 0.5) * vec2f(aspect(), 1.0) / min(aspect(), 1.0); var c = vec3f(0.0); var a = 0.0;
  let ink = array<vec3f, 3>(vec3f(0.73, 0.92, 0.28), vec3f(0.48, 0.64, 0.97), vec3f(0.73, 0.6, 0.97));
  for (var i = 0; i < 3; i++) {
    let t = u.time * (0.9 + 0.25 * f32(i)) + f32(i) * 2.1;
    let k = smoothstep(0.1, 0.02, length(q - vec2f(cos(t), sin(t * 1.3)) * 0.3));
    c = mix(c, ink[i], k); a = max(a, k);
  }
  return vec4f(c * a, a);
}
"""
m = r.create('composite', 'flow', x=800, y=150)
m.connect(s, 0)
m.connect(e, 1)
g = r.create('bloom', 'glow', x=1000, y=150, strength=0.35, threshold=0.55, size=24)
g.connect(m)
b = r.create('ramp', 'night', x=1000, y=300, kind='radial', ar=0.12, ag=0.13, ab=0.24, br=0.06, bg=0.065, bb=0.12, cr=0.03, cg=0.03, cb=0.06)
o = r.create('composite', 'ink', x=1200, y=200)
o.connect(g, 0)
o.connect(b, 1)
o.display = 1
