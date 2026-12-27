# A Chladni plate: sand on a square metal plate that is shaken from below.
# The sand jumps wherever the plate moves and comes to rest where it stands still, so it draws the sound.
# Drag 'Bend the plate' to see its motion in 3D, thousands of times slower than a real plate, with the sand riding on it.
# Press F1 for the sliders over the full picture, or select 'play' and press P. 'Tour' plays eight notes in turn.
r = op('/')
c = r.create('panel', 'play', x=-220, y=0, w=1280, h=720, image='/chladni', radius=0)
def slide(name, label, row, value, lo, hi):
    c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi)
    n = op('play/' + name)
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 250
    n.par.h = 34
    n.par.bga = 0.6
slide('note', 'Note (Hz)', 0, 800, 60, 2400)
slide('height', 'Bend the plate', 1, 0, 0, 0.25)
slide('speed', 'Wave speed', 2, 0.35, 0, 2)
slide('shake', 'Sand jumps', 3, 1, 0, 3)
slide('push_x', 'Shaker left-right', 4, 0.5, 0, 1)
slide('push_y', 'Shaker front-back', 5, 0.5, 0, 1)
slide('damping', 'Blend notes', 6, 0.015, 0.002, 0.2)
slide('orbit', 'Turn', 7, 0.1, 0, 1)
slide('tilt', 'Look down', 8, 2.2, 0.6, 3.6)
n = c.create('button', 'tour', x=0, y=900, label='Tour', mode='toggle')
n.par.x = 24
n.par.y = 24 + 9 * 42
n.par.w = 250
n.par.h = 34
n.par.bga = 0.6
w = r.create('lfo', 'slow_motion', x=-220, y=150, kind='saw', amp=0.5)
w.par.freq.expr = "op('/play/speed')['value']"
m = r.create('shader', 'plate_motion', x=0, y=0, res='custom', resw=384, resh=384, format='32-bit')
for n in ['hz', 'push_x', 'push_y', 'damping', 'height', 'swing']:
    m.addParameter(n)
m.par.hz.expr = "[160, 400, 800, 1040, 640, 1360, 1600, 2000][int(absTime.seconds / 7) % 8] if op('/play/tour')['value'] > 0.5 else op('/play/note')['value']"
for n in ['push_x', 'push_y', 'damping', 'height']:
    m.par[n].expr = "op('/play/" + n + "')['value']"
m.par.swing.expr = "op('/slow_motion')[0]"
m.text = """// How much each spot of the plate shakes: red = strength, green = its height at this moment, in slow motion.
// A plate has its own notes, one for every pair of whole numbers (a, b), at 20 * (a*a + b*b) Hz here.
// Shaking it at 'hz' wakes the notes nearby, each as strongly as it is close.
// push_x, push_y: where the shaker touches, 0.5 0.5 is the middle.  damping: higher blurs the notes together.
const N = 13u;
fn image(uv: vec2f) -> vec4f {
  var x = array<f32, 13>(); var y = array<f32, 13>(); var px = array<f32, 13>(); var py = array<f32, 13>();
  for (var k = 0u; k < N; k++) {
    let w = f32(k) * 3.14159265;
    x[k] = cos(w * uv.x); y[k] = cos(w * uv.y); px[k] = cos(w * p.push_x); py[k] = cos(w * p.push_y);
  }
  let f2 = p.hz * p.hz;
  var move_ = vec2f(0.0); var power = 1e-9;
  for (var a = 0u; a < N; a++) { for (var b = 0u; b < N; b++) {
    if (a + b == 0u) { continue; }
    let own = 20.0 * f32(a * a + b * b);
    let size = select(1.414, 1.0, a == 0u) * select(1.414, 1.0, b == 0u);
    let gap = (own * own - f2) / f2; let loss = max(p.damping, 0.001) * own * own / f2;
    let c = size * px[a] * py[b] * vec2f(gap, -loss) / (gap * gap + loss * loss) * size;
    move_ += c * x[a] * y[b]; power += dot(c, c) / (size * size);
  } }
  let v = move_ / sqrt(power);  // the same average strength for every note
  let t = p.swing * 6.2831853;
  let h = dot(v, vec2f(cos(t), sin(t)));
  return vec4f(length(v), tanh(h / 3.0) * 3.0 * p.height, 0.0, 1.0);  // tanh keeps loud spots from spiking
}
"""
# --- the sand
g = r.create('geometry', 'sand', x=600, y=0, material='grains')
a = g.create('grid_points', 'handful', x=0, y=0, plane='xz', cols=400, rows=400, sizex=2, sizey=2, sizez=2, jitter=1)
f = g.create('feedback_points', 'last_frame', x=200, y=0, target='moving')
f.connect(a)
s = g.create('shader_points', 'moving', x=400, y=0, image='/plate_motion')
s.addParameter('shake')
s.par.shake.expr = "op('/play/shake')['value']"
s.text = """// Each grain: hop in a random direction, further where the plate shakes more.
fn shaking(q: vec2f) -> f32 { return img(q * 0.5 + 0.5).r; }
fn point(i: u32) {
  var q = pt.pos.xz;
  let k = u32(u.frame) * 2u;
  let r = rnd3(i, k);
  let s = min(shaking(q), 2.5);
  // Slopes push the grains toward the still lines.
  let e = 0.008;
  let slope = vec2f(shaking(q + vec2f(e, 0.0)) - shaking(q - vec2f(e, 0.0)), shaking(q + vec2f(0.0, e)) - shaking(q - vec2f(0.0, e))) / (2.0 * e);
  let turn = r.x * 6.2831853;
  q += p.shake * (vec2f(cos(turn), sin(turn)) * s * 0.011 - slope * s * 0.00035);
  // The rim keeps the sand on the plate.
  q = sign(q) * (1.0 - abs(1.0 - abs(q)));
  let ground = img(q * 0.5 + 0.5).g;
  pt.pos = vec3f(q.x, ground + 0.008 + r.y * r.y * s * 0.05 * p.shake, q.y);
  let calm = 1.0 - smoothstep(0.0, 0.8, s);
  pt.color = vec4f(mix(vec3f(0.9, 0.42, 0.2), vec3f(1.0, 0.86, 0.6), calm) * (0.65 + 0.35 * rnd(i, 7u)), 1.0);
}
"""
s.connect(f)
s.display = 1
a.display = 0
r.create('point_sprite', 'grains', x=600, y=150, size=0.007)
# --- the plate: a sheet bent by the motion, brighter where it shakes
c = r.create('shader', 'steel', x=200, y=150, res='custom', resw=384, resh=384)
c.text = """fn image(uv: vec2f) -> vec4f {
  let m = t0(vec2f(uv.x, 1.0 - uv.y));  // the picture runs the other way on the plate
  let s = min(m.r, 2.5) / 2.5;
  return vec4f(mix(vec3f(0.05, 0.06, 0.10), vec3f(0.10, 0.22, 0.62), s), 1.0);
}
"""
c.connect(m)
e = r.create('shader', 'relief', x=200, y=0, res='custom', resw=161, resh=161, format='32-bit')
e.text = """// One pixel for every corner of the sheet.
fn image(uv: vec2f) -> vec4f {
  let q = floor(uv * u.res.xy) / (u.res.xy - 1.0);
  return vec4f(vec3f(t0(vec2f(q.x, 1.0 - q.y)).g), 1.0);
}
"""
e.connect(m)
b = r.create('geometry', 'plate', x=400, y=0, material='metal')
i = b.create('select_image', 'heights', x=0, y=0, op='/relief')
q = b.create('image_to_mesh', 'sheet', x=200, y=0, cols=160, rows=160, width=2, height=1, color=0)
q.connect(i)
q.display = 1
r.create('pbr', 'metal', x=400, y=150, map='steel', rough=0.38, metal=0.35, rim=0.25, colorr=1, colorg=1, colorb=1)
r.create('light', 'lamp', x=800, y=300, tx=-2.5, ty=4, tz=2, dimmer=1.3)
r.create('null_object', 'middle', x=800, y=450, ty=-0.08)
k = r.create('camera', 'camera1', x=800, y=150, lookat='middle')
k.par.ty.expr = "op('/play/tilt')['value']"
o = r.create('lfo', 'around', x=600, y=300, kind='saw', amp=0.5)
o.par.freq.expr = "op('/play/orbit')['value'] * 0.2"
k.par.tx.expr = "math.sin(op('/around')[0] * 6.2831853 + 0.6) * 2.2"
k.par.tz.expr = "math.cos(op('/around')[0] * 6.2831853 + 0.6) * 2.2"
v = r.create('render', 'picture', x=800, y=0, geometry='sand plate', camera='camera1', bgr=0.012, bgg=0.014, bgb=0.026, bga=1)
o = r.create('bloom', 'chladni', x=1000, y=0, strength=0.25, threshold=0.8)
o.connect(v)
o.display = 1
op('/play').display = 1
# --- the note itself, silent until 'speaker' is on
h = r.create('audio_osc', 'heard', x=0, y=300, amp=0.15)
h.par.freq.expr = "op('/plate_motion').par.hz"
z = r.create('audio_out', 'speaker', x=200, y=300, on=0)
z.connect(h)
