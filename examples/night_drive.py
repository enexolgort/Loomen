# Night drive: endless hills made of light, under a striped sun.
r = op('/')
for n, m in [('hills', 'ground'), ('lines', 'neon')]:
    g = r.create('geometry', n, x=0 if n == 'hills' else 200, y=0, material=m, ty=-0.55 if n == 'hills' else -0.54)
    t = g.create('terrain', 'land', sizex=14, sizey=14, height=1.5, cols=90, rows=90, period=2.2, octaves=3)
    t.par.offy.expr = '-absTime.seconds * 1.5'
r.create('pbr', 'ground', x=0, y=200, colorr=0.02, colorg=0.02, colorb=0.05, rough=0.9)
r.create('wireframe_material', 'neon', x=200, y=200, colorr=0.45, colorg=0.5, colorb=1, width=1.6)
r.create('null_object', 'ahead', x=400, y=200, ty=0.75, tz=-8)
k = r.create('camera', 'camera1', x=600, y=200, ty=1.25, tz=6, lookat='ahead', fov=55)
k.par.tx.expr = 'math.sin(absTime.seconds * 0.5) * 0.8'
v = r.create('render', 'picture', x=400, y=0, geometry='hills lines', fog=0.12, fogcolorr=0.06, fogcolorg=0.05, fogcolorb=0.14)
s = r.create('shader', 'sky', x=400, y=350)
s.text = """// Sun, stars and dusk.
fn image(uv: vec2f) -> vec4f {
  let q = (uv - vec2f(0.5, 0.62)) * vec2f(aspect(), 1.0) / min(aspect(), 1.0);
  var c = mix(vec3f(0.22, 0.1, 0.36), vec3f(0.03, 0.035, 0.09), smoothstep(-0.15, 0.4, q.y));
  let cell = floor(uv * u.res / 5.0); let star = step(0.985, hash3(vec3f(cell, 1.0)).x) * (0.5 + 0.5 * sin(u.time * 3.0 + cell.x));
  c += star * smoothstep(0.0, 0.3, q.y);
  let d = length(q); let bar = step(0.0, sin(q.y * 120.0 + u.time * 2.0) + 1.2 + q.y * 9.0);
  let sun = mix(vec3f(0.98, 0.35, 0.55), vec3f(0.76, 0.95, 0.3), smoothstep(-0.24, 0.24, q.y));
  c = mix(c, sun, smoothstep(0.25, 0.246, d) * bar); c += sun * exp(-max(d - 0.24, 0.0) * 7.0) * 0.3;
  return vec4f(c, 1.0);
}
"""
o = r.create('composite', 'scene', x=600, y=0)
o.connect(v, 0)
o.connect(s, 1)
b = r.create('bloom', 'night_drive', x=800, y=0, strength=0.6, threshold=0.5, size=20)
b.connect(o)
b.display = 1
