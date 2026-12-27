# A Chladni cube: grains floating in a box of sound.
# A note makes the air in the box shake hard in some places and hardly at all in others.
# The grains drift to where it is still, so they draw the shape of the sound in 3D.
# Press F1 for the sliders over the full picture, or select 'play' and press P.
# 'Listen' follows the loudest clear note your computer plays. 'Tour' plays eight notes in turn.
r = op('/')
c = r.create('panel', 'play', x=-440, y=0, w=1280, h=720, image='/chladni_cube', radius=0)
def place(n, row):
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 250
    n.par.h = 34
    n.par.bga = 0.6
def slide(name, label, row, value, lo, hi):
    place(c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi), row)
slide('note', 'Note (Hz)', 0, 447, 90, 900)
slide('blend', 'Blend notes', 1, 0.01, 0.002, 0.15)
slide('push_x', 'Speaker left-right', 2, 0.5, 0, 1)
slide('push_y', 'Speaker up-down', 3, 0.5, 0, 1)
slide('push_z', 'Speaker front-back', 4, 0.5, 0, 1)
slide('pull', 'Sound strength', 5, 1, 0, 3)
slide('shake', 'Loose grains', 6, 0.3, 0, 2)
slide('cut', 'Cut open', 7, 0, 0, 1)
slide('grain', 'Grain size', 8, 0.011, 0.003, 0.03)
slide('orbit', 'Turn', 9, 0.2, 0, 1)
slide('tilt', 'Look down', 10, 1.5, -3, 3)
place(c.create('button', 'listen', x=0, y=1100, label='Listen', mode='toggle'), 11)
place(c.create('button', 'tour', x=0, y=1200, label='Tour', mode='toggle'), 12)
# --- the sound: a slider, a tour, or what the computer is playing
i = r.create('sound_in', 'computer', x=-440, y=150)
i.par.on.expr = "op('/play/listen')['value']"
p = r.create('audio_pitch', 'melody', x=-220, y=150, clarity=0.5)
p.connect(i)
# --- the grains
g = r.create('geometry', 'cube', x=0, y=0, material='grains')
a = g.create('grid_points', 'cloud', x=0, y=0, plane='xz', cols=64, rows=64, layers=64, sizex=2, sizey=2, sizez=2, jitter=1)
f = g.create('feedback_points', 'last_frame', x=200, y=0, target='drifting')
f.connect(a)
s = g.create('shader_points', 'drifting', x=400, y=0)
for n in ['hz', 'push_x', 'push_y', 'push_z', 'blend', 'pull', 'shake', 'cut']:
    s.addParameter(n)
s.par.hz.expr = "(clamp(op('/melody')['hz'], 90, 900) if op('/melody')['hz'] > 0 else op('/play/note')['value']) if op('/play/listen')['value'] > 0.5 else [200, 283, 346, 400, 447, 490, 566, 693][int(absTime.seconds / 7) % 8] if op('/play/tour')['value'] > 0.5 else op('/play/note')['value']"
for n in ['push_x', 'push_y', 'push_z', 'blend', 'pull', 'shake', 'cut']:
    s.par[n].expr = "op('/play/" + n + "')['value']"
s.text = """// The air in a box has its own notes, one for every three whole numbers (a, b, c), at 100 * sqrt(a*a + b*b + c*c) Hz.
// Sound at 'hz' wakes the notes nearby, each as strongly as it is close. push_x, y, z: where the speaker sits.
const N = 9u;
fn point(i: u32) {
  let q = clamp(pt.pos, vec3f(-1.0), vec3f(1.0)) * 0.5 + 0.5;
  let at = vec3f(p.push_x, p.push_y, p.push_z);
  var w = array<vec3f, 9>(); var d = array<vec3f, 9>();   // the wave along each side, and its slope
  for (var k = 0u; k < N; k++) {
    let f = f32(k) * PI; let loud = cos(f * at) * select(2.0, 1.0, k == 0u);
    w[k] = cos(f * q) * loud; d[k] = -f * sin(f * q) * loud;
  }
  var s = vec2f(0.0); var gx = vec2f(0.0); var gy = vec2f(0.0); var gz = vec2f(0.0); var power = 1e-9;
  let f2 = max(p.hz * p.hz, 1.0);
  for (var a = 0u; a < N; a++) { for (var b = 0u; b < N; b++) { for (var c = 0u; c < N; c++) {
    let own = 10000.0 * f32(a * a + b * b + c * c);
    if (own == 0.0) { continue; }
    let gap = (own - f2) / f2; let loss = max(p.blend, 0.001) * own / f2;
    let r = vec2f(gap, -loss) / (gap * gap + loss * loss);
    s += r * w[a].x * w[b].y * w[c].z;
    gx += r * d[a].x * w[b].y * w[c].z; gy += r * w[a].x * d[b].y * w[c].z; gz += r * w[a].x * w[b].y * d[c].z;
    let l = cos(PI * vec3f(f32(a), f32(b), f32(c)) * at); let e = l.x * l.y * l.z;
    power += dot(r, r) * e * e * select(2.0, 1.0, a == 0u) * select(2.0, 1.0, b == 0u) * select(2.0, 1.0, c == 0u);
  } } }
  let n = 1.0 / sqrt(power); s *= n;   // the same loudness for every note
  let strength = length(s);
  // Sound pushes small things from loud to quiet places.
  let slope = 2.0 * n * vec3f(dot(s, gx), dot(s, gy), dot(s, gz));
  var go = -slope * 0.0011 * p.pull; let far = length(go); if (far > 0.03) { go *= 0.03 / far; }
  let r = dir3(i, u32(u.frame)) * rnd(i, u32(u.frame) + 9u);
  var to = q * 2.0 - 1.0 + go + r * p.shake * (0.004 + min(strength, 2.0) * 0.012);
  to = sign(to) * (1.0 - abs(1.0 - abs(to)));   // the walls keep the grains in
  pt.pos = to;
  // Lit like a surface: the slope of the sound is the direction the surface faces.
  let face = unit(slope, vec3f(0.0, 1.0, 0.0));
  let light = 0.18 + 0.82 * pow(abs(dot(face, normalize(vec3f(0.35, 0.8, 0.45)))), 1.5);
  let warm = mix(vec3f(1.0, 0.45, 0.62), vec3f(1.0, 0.82, 0.5), smoothstep(-1.0, 1.0, to.y));
  let calm = 1.0 - smoothstep(0.1, 0.9, strength);
  pt.color = vec4f(mix(vec3f(0.18, 0.28, 0.75), warm, calm) * light, 1.0);
  pt.size = select(1.0, 0.0, to.z > 1.0 - 2.0 * p.cut);
}
"""
s.connect(f)
s.display = 1
a.display = 0
d = r.create('point_sprite', 'grains', x=0, y=150)
d.par.size.expr = "op('/play/grain')['value']"
# --- the box
b = r.create('geometry', 'glass', x=220, y=150, material='lines')
b.create('box', 'edges', x=0, y=0, sizex=2.02, sizey=2.02, sizez=2.02).display = 1
r.create('wireframe_material', 'lines', x=220, y=300, colorr=0.2, colorg=0.3, colorb=0.7)
r.create('null_object', 'middle', x=440, y=300)
o = r.create('lfo', 'around', x=0, y=300, kind='saw', amp=0.5)
o.par.freq.expr = "op('/play/orbit')['value'] * 0.2"
k = r.create('camera', 'camera1', x=440, y=150, lookat='middle')
k.par.tx.expr = "math.sin(op('/around')[0] * 6.2831853 + 0.6) * 4"
k.par.tz.expr = "math.cos(op('/around')[0] * 6.2831853 + 0.6) * 4"
k.par.ty.expr = "op('/play/tilt')['value']"
v = r.create('render', 'picture', x=440, y=0, geometry='cube glass', camera='camera1', bgr=0.008, bgg=0.01, bgb=0.022, bga=1)
o = r.create('bloom', 'chladni_cube', x=660, y=0, strength=0.25, threshold=0.75)
o.connect(v)
o.display = 1
c.display = 1
# --- the note itself, silent until 'speaker' is on
h = r.create('audio_osc', 'heard', x=-440, y=300, amp=0.15)
h.par.freq.expr = "op('/cube/drifting').par.hz"
z = r.create('audio_out', 'speaker', x=-220, y=300, on=0)
z.connect(h)
