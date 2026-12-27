# Resonance: a synthesizer and a picture that are one instrument.
# The note in the air shapes a cube of grains, the way sound shapes sand on a plate. The kick throws the grains,
# the bass colours them and the hats make them sparkle.
# Press F1 for the full picture. To play along, go inside 'synth' first (select it, press Enter), then press F1 and use the keys A to P.
r = op('/')
c = r.create('panel', 'play', x=-440, y=0, w=1280, h=720, image='/resonance', radius=0)
def place(n, row):
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 250
    n.par.h = 34
    n.par.bga = 0.6
def slide(name, label, row, value, lo, hi):
    place(c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi), row)
slide('pull', 'Sound strength', 0, 1.6, 0, 4)
slide('punch', 'Kick punch', 1, 1, 0, 2.5)
slide('push_x', 'Speaker left-right', 2, 0.5, 0, 1)
slide('push_y', 'Speaker up-down', 3, 0.5, 0, 1)
slide('push_z', 'Speaker front-back', 4, 0.5, 0, 1)
slide('cut', 'Cut open', 5, 0, 0, 1)
slide('orbit', 'Turn', 6, 0.35, 0, 1)
slide('tilt', 'Look down', 7, 1.5, -3, 3)
# --- the synthesizer
g = r.create('loomengrid', 'synth', x=-440, y=150, level=0.75, legato=1)
def new(type_, name, x, y, **k):
    return g.create(type_ + '_grid', name, x=x * 170, y=y * 130, **k)
def shaped(name, sound, shape, x, y, **k):
    v = new('multiply', name, x, y, **k)
    v.connect(sound, 0)
    v.connect(shape, 1)
    return v
# The pad walks through eight notes, one for every bar. This is the note that shapes the cube.
c = new('clock', 'bars', 0, 0, rate='1-bar', length=0.9)
n = new('steps', 'chords', 1, 0, n1=0, n2=5, n3=3, n4=10, n5=7, n6=12, n7=8, n8=-2)
n.connect(c)
a = new('swarm', 'pad', 2, 0, detune=0.18)
a.connect(n, 0)
b = new('swarm', 'fifth', 2, 1, semis=7, detune=0.22)
b.connect(n, 0)
m = new('mixer', 'pads', 3, 0, g1=0.5, g2=0.3)
m.connect(a, 0)
m.connect(b, 1)
w = new('lfo', 'breath', 3, 1, sync='2-bars')
f = new('filter', 'soft', 4, 0, cutoff=700, reso=0.25, depth=1.2)
f.connect(m, 0)
f.connect(w, 1)
e = new('adsr', 'pad_shape', 4, 1, attack=0.35, decay=1, sustain=0.8, release=0.8)
e.connect(n, 0, 1)
pad = shaped('pad_out', f, e, 5, 0)
# Kick and hats.
c = new('clock', 'beat', 0, 2, rate='1/4', length=0.3)
a = new('pluck', 'thump', 1, 2, decay=0.05)
a.connect(c)
b = new('scale', 'fall', 2, 2, mul=3, add=-2.4)
b.connect(a)
o = new('oscillator', 'kick', 3, 2)
o.connect(b, 0)
e = new('pluck', 'kick_shape', 3, 3, decay=0.32)
e.connect(c)
kick = shaped('kick_out', o, e, 5, 2)
u = new('euclid', 'pattern', 0, 4, hits=7, steps=16, turn=2)
a = new('noise', 'hiss', 1, 4)
f = new('filter', 'tin', 2, 4, kind='highpass', cutoff=7500)
f.connect(a)
e = new('pluck', 'tick', 2, 5, decay=0.06)
e.connect(u)
hats = shaped('hats', f, e, 5, 4, gain=0.5)
# The bass follows the pad, two octaves below.
u = new('euclid', 'bass_rhythm', 0, 6, hits=5, steps=8)
t = new('transpose', 'down', 1, 6, octaves=-2)
t.connect(n)
o = new('oscillator', 'bass', 2, 6, kind='saw')
o.connect(t, 0)
e = new('pluck', 'bass_shape', 2, 7, decay=0.25)
e.connect(u)
f = new('ladder', 'growl', 3, 6, cutoff=130, reso=0.5, depth=3, drive=2)
f.connect(o, 0)
f.connect(e, 1)
bass = shaped('bass_out', f, e, 5, 6)
# Your hand: any key from A to P. Its note takes over the cube.
new('notes', 'hand', 0, 8)
o = new('oscillator', 'lead', 2, 8, kind='triangle')
e = new('adsr', 'lead_shape', 2, 9, attack=0.01, decay=0.4, sustain=0.6, release=0.6)
lead = shaped('lead_out', o, e, 5, 8)
# Together, with echo and a hall on everything but the drums.
m = new('mixer', 'air', 6, 6, g1=0.45, g2=0.45)
m.connect(pad, 0)
m.connect(lead, 1)
d = new('delay', 'echo', 7, 6, sync='1/8t', feedback=0.45, mix=0.3)
d.connect(m)
h = new('reverb', 'hall', 8, 6, seconds=4, mix=0.35)
h.connect(d)
m = new('mixer', 'desk', 8, 2, g1=0.9, g2=0.22, g3=0.55, g4=0.9)
for i, part in enumerate([kick, hats, bass, h]):
    m.connect(part, i)
l = new('drive', 'glue', 9, 2, amount=1.1, level=0.85)
l.connect(m)
z = new('output', 'out', 10, 2, level=0.85)
z.connect(l)
# --- the grains
g = r.create('geometry', 'cube', x=0, y=0, material='grains')
a = g.create('grid_points', 'cloud', x=0, y=0, plane='xz', cols=64, rows=64, layers=64, sizex=2, sizey=2, sizez=2, jitter=1)
f = g.create('feedback_points', 'last_frame', x=200, y=0, target='drifting')
f.connect(a)
s = g.create('shader_points', 'drifting', x=400, y=0)
for n in ['hz', 'push_x', 'push_y', 'push_z', 'blend', 'pull', 'shake', 'cut', 'kick', 'bass', 'hats']:
    s.addParameter(n)
s.par.kick.expr = "op('/synth/kick_shape')['left'] * op('/play/punch')['value']"
s.par.bass.expr = "op('/synth/bass_shape')['left']"
s.par.hats.expr = "op('/synth/tick')['left']"
# The note in the air: yours while a key is down, else the one of the pad.
s.par.hz.expr = "clamp(261.63 * 2 ** (op('/synth/hand')['pitch'] if op('/synth/hand')['gate'] > 0.5 else op('/synth/chords')['pitch']), 90, 900)"
for n in ['push_x', 'push_y', 'push_z', 'pull', 'cut']:
    s.par[n].expr = "op('/play/" + n + "')['value']"
s.par.blend = 0.012
s.par.shake = 0.25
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
  // The kick throws the grains out from the middle.
  let out = (q - 0.5) * p.kick * p.kick * 0.035;
  var to = q * 2.0 - 1.0 + go + out + r * (p.shake + p.kick * 0.8) * (0.004 + min(strength, 2.0) * 0.012);
  to = sign(to) * (1.0 - abs(1.0 - abs(to)));   // the walls keep the grains in
  pt.pos = to;
  // Lit like a surface: the slope of the sound is the direction the surface faces.
  let face = unit(slope, vec3f(0.0, 1.0, 0.0));
  let light = 0.18 + 0.82 * pow(abs(dot(face, normalize(vec3f(0.35, 0.8, 0.45)))), 1.5);
  let warm = mix(mix(vec3f(0.35, 0.5, 1.0), vec3f(1.0, 0.35, 0.6), p.bass), vec3f(1.0, 0.82, 0.5), smoothstep(-1.0, 1.0, to.y));
  let calm = 1.0 - smoothstep(0.1, 0.9, strength);
  // Hats light up a few grains at random.
  let glint = select(0.0, 1.0, rnd(i, u32(u.frame) + 77u) < p.hats * 0.02);
  pt.color = vec4f(mix(vec3f(0.18, 0.28, 0.75), warm, calm) * light * (1.0 + p.kick * 0.7) + glint * 1.5, 1.0);
  pt.size = select(1.0, 0.0, to.z > 1.0 - 2.0 * p.cut);
}
"""
s.connect(f)
s.display = 1
a.display = 0
d = r.create('point_sprite', 'grains', x=0, y=150)
d.par.size = 0.011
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
o = r.create('bloom', 'resonance', x=660, y=0, strength=0.25, threshold=0.75)
o.connect(v)
o.display = 1
c.display = 1
