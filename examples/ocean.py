# Night sea: an ambient piece where the waves you hear are the waves you see.
# In 'sea', three slow phases each roll one wave in: a rumble far out, the crash, then the hiss as it runs up the sand.
# A wave rests until a random moment sets it off, then rolls in once. Dice decide how fast it comes and how big it gets.
# The same phases move 800,000 particles in 'water'. The pad colours the sky, and every bell lights up the stars.
# Press F1 for the full picture and its sliders.
r = op('/')
c = r.create('panel', 'play', x=-440, y=0, w=1280, h=720, image='/ocean', radius=0)
def slide(name, label, row, value, lo, hi):
    n = c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi)
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 230
    n.par.h = 34
    n.par.bga = 0.5
slide('storm', 'Storm', 0, 1, 0.2, 2)
slide('often', 'Waves per minute', 1, 3, 0.5, 15)
slide('glow', 'Glowing plankton', 2, 1, 0, 2.5)
slide('waves', 'Waves', 3, 1, 0, 1.5)
slide('music', 'Music', 4, 1, 0, 1.5)
slide('look', 'Look up', 5, 0, -0.15, 0.3)

# ---------------------------------------------------------------- the sound
g = r.create('loomengrid', 'sea', x=-440, y=150, level=0.85)
def new(type_, name, x, y, **k):
    return g.create(type_ + '_grid', name, x=x * 170, y=y * 130, **k)
def shaped(name, sound, shape, x, y, **k):
    v = new('multiply', name, x, y, **k)
    v.connect(sound, 0)
    v.connect(shape, 1)
    return v
# One hiss for all waves, different on each side.
hiss = new('noise', 'hiss', 0, 0, kind='pink')
white = new('noise', 'spray', 0, 1, kind='white')
sums = []
# Three waves that know nothing of each other. The crash is always in the middle of the phase.
tide = new('value', 'one', -7, 0, value=1)
awake = new('integrate', 'since_start', -6, 0, speed=0.05)
awake.connect(tide)
for i, (pan, low) in enumerate([(-0.35, 1.0), (0.4, 0.8), (0.05, 1.3)]):
    n = 'abc'[i]
    y = 2 + i * 6
    # A random moment counts only while this wave rests. The second and third stay out for the first seconds.
    b = new('random_gates', 'moment_' + n, -7, y, length=0.05)
    b.par.rate.expr = "op('/play/often')['value'] / 180"
    late = new('compare', 'awake_' + n, -6, y + 1, level=[-0.5, 0.35, 0.75][i])
    late.connect(awake)
    ok = new('logic', 'maybe_' + n, -5, y)
    ok.connect(b, 0)
    ok.connect(late, 1)
    rest = new('logic', 'resting_' + n, -4, y + 1, kind='not')
    go = new('logic', 'go_' + n, -4, y)
    go.connect(ok, 0)
    go.connect(rest, 1)
    # From the go until the phase is full, the wave is on its way.
    p = new('integrate', 'roll_' + n, 0, y)
    full = new('compare', 'landed_' + n, -2, y + 1, level=0.9999)
    full.connect(p)
    on = new('latch', 'rolling_' + n, -3, y)
    on.connect(go, 0)
    on.connect(full, 1)
    rest.connect(on)
    d = new('dice', 'pace_' + n, -2, y)
    d.connect(go)
    rate = new('scale', 'speed_' + n, -1, y, mul=0.035, add=0.085)
    rate.connect(d)
    m = shaped('step_' + n, rate, on, -1, y + 1)
    p.connect(m, 0)
    p.connect(go, 1)
    d = new('dice', 'dice_' + n, -2, y + 2, depth=0.75, both=0)
    d.connect(go)
    big = new('scale', 'size_' + n, -1, y + 2, mul=1, add=0.35)
    big.connect(d)
    # Far out: a low rumble that grows.
    s = new('phase_curve', 'swell_' + n, 1, y, points='0:0 0.2:0.12 0.4:0.5 0.49:0.9 0.56:1 0.7:0.3 0.85:0.05 1:0', lines='smooth')
    s.connect(p)
    f = new('ladder', 'rumble_' + n, 2, y, cutoff=110 * low, reso=0.15, depth=2.2, drive=1.4)
    f.connect(hiss, 0)
    f.connect(s, 1)
    rumble = shaped('far_' + n, f, s, 3, y, gain=2.2)
    # The crash: everything at once, then darker.
    k = new('phase_curve', 'crash_' + n, 1, y + 1, points='0:0 0.44:0 0.49:0.5 0.505:1 0.54:0.75 0.62:0.35 0.75:0.08 0.9:0 1:0', lines='smooth')
    k.connect(p)
    f = new('filter', 'break_' + n, 2, y + 1, cutoff=420 * low, reso=0.1, depth=4.2)
    f.connect(hiss, 0)
    f.connect(k, 1)
    crash = shaped('crash_out_' + n, f, k, 3, y + 1, gain=1.6)
    # The wash: thousands of bubbles running up the sand and back.
    w = new('phase_curve', 'wash_' + n, 1, y + 2, points='0:0.04 0.1:0 0.5:0 0.56:0.7 0.64:1 0.78:0.6 0.92:0.22 1:0.04', lines='smooth')
    w.connect(p)
    f = new('filter', 'foam_' + n, 2, y + 2, kind='bandpass', cutoff=3400, reso=0.05, depth=1.1)
    f.connect(white, 0)
    f.connect(w, 1)
    e = new('smooth_noise', 'bubbles_' + n, 1, y + 3, speed=11, character=0.7, depth=0.5, both=0, wide=1)
    e2 = new('scale', 'fizz_' + n, 2, y + 3, mul=1, add=0.55)
    e2.connect(e)
    f2 = shaped('sparkle_' + n, f, e2, 3, y + 3)
    wash = shaped('wash_out_' + n, f2, w, 4, y + 2, gain=0.55)
    m = new('mixer', 'wave_' + n, 5, y + 1, g1=0.85, g2=0.9, g3=0.5)
    m.connect(rumble, 0)
    m.connect(crash, 1)
    m.connect(wash, 2)
    m = shaped('sized_' + n, m, big, 6, y + 1)
    q = new('pan', 'place_' + n, 7, y + 1, pan=pan)
    q.connect(m)
    sums.append(q)
# Wind, always there, never the same.
wind = new('filter', 'wind', 2, 21, kind='bandpass', cutoff=420, reso=0.55, depth=1.3)
wind.connect(hiss, 0)
b = new('smooth_noise', 'gusts', 1, 21, speed=0.12, character=0.2, both=0)
wind.connect(b, 1)
air = shaped('wind_out', wind, b, 3, 21, gain=0.35)
m = new('mixer', 'shore', 8, 9, g1=1, g2=0.85, g3=0.7, g4=0.6)
for i, x in enumerate(sums + [air]):
    m.connect(x, i)
v = new('value', 'waves_level', 8, 10)
v.par.value.expr = "op('/play/waves')['value']"
shore = shaped('shore_out', m, v, 9, 9)
# The pad: four slow chords.
t = new('clock', 'slow', 0, 23, rate='4-bars', length=0.97)
n = new('long_steps', 'harmony', 1, 23, notes='-3 1 -7 -5 -3 -8 -10 -5')
n.connect(t)
h = new('chord', 'chord', 2, 23, kind='minor')
h.connect(n)
tones = new('mixer', 'tones', 4, 23, g1=0.45, g2=0.35, g3=0.35)
for i in range(3):
    a = new('swarm', 'pad' + str(i + 1), 3, 23 + i, semis=-12 if i == 0 else 0, detune=0.14, spread=0.9)
    a.connect(h, 0, i)
    tones.connect(a, i)
e = new('adsr', 'pad_shape', 4, 24, attack=2.5, decay=2, sustain=0.8, release=3)
e.connect(t)
l = new('lfo', 'breath', 4, 25, sync='4-bars')
f = new('filter', 'soft', 5, 23, cutoff=520, reso=0.12, depth=1)
f.connect(tones, 0)
f.connect(l, 1)
pad = shaped('pad_out', f, e, 6, 23, gain=0.6)
# Bells, now and then, in the same key.
u = new('random_gates', 'moments', 0, 27, rate=0.3, length=0.2, even=0.5)
d = new('dice', 'any', 1, 27, depth=1.2)
d.connect(u)
w = new('quantize', 'in_key', 2, 27, scale='minor-pentatonic', root=9)
w.connect(d)
o = new('transpose', 'high', 3, 27, octaves=1)
o.connect(w)
bell = new('bell', 'bell', 4, 27, kind='glass', ring=5, bright=0.35)
bell.connect(o, 0)
bell.connect(u, 1)
light = new('pluck', 'twinkle', 1, 28, decay=2.2)
light.connect(u)
m = new('mixer', 'music', 7, 23, g1=0.7, g2=0.16)
m.connect(pad, 0)
m.connect(bell, 1)
s = new('shimmer', 'sky', 8, 23)
s.connect(m)
v = new('value', 'music_level', 8, 24)
v.par.value.expr = "op('/play/music')['value']"
music = shaped('music_out', s, v, 9, 23)
m = new('mixer', 'desk', 10, 10, g1=0.75, g2=0.55)
m.connect(shore, 0)
m.connect(music, 1)
x = new('limiter', 'ceiling', 11, 10)
x.connect(m)
z = new('output', 'out', 12, 10, level=0.9)
z.connect(x)

# ---------------------------------------------------------------- the picture
s = r.create('shader', 'night', x=0, y=0)
for n in ['look', 'pad', 'bell']:
    s.addParameter(n)
s.par.look.expr = "op('/play/look')['value']"
s.par.pad.expr = "op('/sea/pad_shape')['left']"
s.par.bell.expr = "op('/sea/twinkle')['left']"
s.text = """// Sky, moon and stars.
fn dice(q: vec2f, k: f32) -> f32 { return fract(sin(dot(q, vec2f(127.1, 311.7)) + k * 74.7) * 43758.547); }
fn stars(d: vec3f) -> f32 {
  var sum = 0.0;
  for (var layer = 0; layer < 2; layer++) {
    let size = 26.0 + 30.0 * f32(layer); let q = (d.xy / max(d.z, 0.05) + f32(layer) * 3.7) * size; let c = floor(q); let r = dice(c, 1.0); if (r > 0.22) { continue; }
    let at = c + 0.15 + 0.7 * vec2f(dice(c, 2.0), dice(c, 3.0)); let bright = 0.15 + 0.85 * pow(dice(c, 4.0), 4.0); let tw = 0.65 + 0.35 * sin(u.time * (1.0 + 4.0 * r) + r * 90.0);
    sum += smoothstep(0.05 + 0.07 * bright + 0.05 * p.bell, 0.0, length(q - at)) * tw * bright * (1.0 + 5.0 * p.bell * step(0.5, dice(c, 5.0)));
  }
  return sum;
}
fn sky(d: vec3f) -> vec3f {
  let h = clamp(d.y, 0.0, 1.0); var c = mix(vec3f(0.075, 0.07, 0.16), vec3f(0.008, 0.012, 0.035), smoothstep(0.0, 0.45, h));
  // The pad breathes colour into the horizon.
  c += (vec3f(0.55, 0.16, 0.32) * exp(-h * 13.0) + vec3f(0.1, 0.1, 0.35) * exp(-h * 5.0)) * (0.12 + 0.55 * p.pad);
  let m = normalize(vec3f(0.30, 0.30, 1.0)); let a = acos(clamp(dot(d, m), -1.0, 1.0));
  c += vec3f(1.25, 1.18, 1.0) * smoothstep(0.047, 0.043, a) * (0.85 + 0.15 * perlin(d * 30.0)); c += vec3f(0.35, 0.38, 0.5) * exp(-a * 9.0) * 0.5; return c;
}
// Lace: thin bright threads around holes, finer inside.
fn image(uv: vec2f) -> vec4f {
  let s = (uv - 0.5) * vec2f(aspect(), 1.0); let d = normalize(vec3f(s.x, s.y - 0.07 + p.look, 1.05)); if (d.y < -0.012) { return vec4f(0.004, 0.012, 0.028, 1.0); }
  return vec4f(sky(d) + vec3f(0.8, 0.88, 1.0) * stars(d) * step(0.0, d.y), 1.0);
}
"""
g = r.create('geometry', 'water', x=0, y=150, material='drops')
s = g.create('shader_points', 'sea', x=0, y=0, count=800000)
for n in ['ra', 'rb', 'rc', 'ka', 'kb', 'kc', 'wa', 'wb', 'wc', 'sa', 'sb', 'sc', 'storm', 'glow', 'pad']:
    s.addParameter(n)
for n in 'abc':
    s.par['r' + n].expr = "op('/sea/roll_" + n + "')['left']"
    s.par['k' + n].expr = "op('/sea/crash_" + n + "')['left']"
    s.par['w' + n].expr = "op('/sea/wash_" + n + "')['left']"
    s.par['s' + n].expr = "op('/sea/size_" + n + "')['left']"
for n in ['storm', 'glow']:
    s.par[n].expr = "op('/play/" + n + "')['value']"
s.par.pad.expr = "op('/sea/pad_shape')['left']"
s.text = """// Every particle is a drop of the sea. A wave has a phase: it rolls in from 0 to 0.5, breaks, runs up the sand and slides back.
// r = phase, k = crash, w = wash, s = size of the waves a, b and c.
fn dice(q: vec2f, k: f32) -> f32 { return fract(sin(dot(q, vec2f(127.1, 311.7)) + k * 74.7) * 43758.547); }
fn ease3(t: f32) -> f32 { let x = clamp(t, 0.0, 1.0); return x * x * (3.0 - 2.0 * x); }
fn sand(z: f32) -> f32 { return 0.085 * (9.0 - z); }
fn place(t: f32) -> f32 { return mix(58.0, 11.0, pow(clamp(t / 0.5, 0.0, 1.0), 0.8)) - 4.0 * ease3((t - 0.5) / 0.12); }
fn tall(t: f32, k: f32) -> f32 { return 2.1 * p.storm * vec3f(p.sa, p.sb, p.sc)[u32(k)] * ease3(t / 0.46) * (1.0 - ease3((t - 0.485) / 0.1)); }
fn reach(t: f32) -> f32 { if (t < 0.5) { return 12.0; } return mix(12.0, 3.4, ease3((t - 0.5) / 0.17)) + 9.0 * ease3((t - 0.7) / 0.3); }
fn bend(x: f32, k: f32) -> f32 { return sin(x * 0.061 + k * 2.1 + u.time * 0.05) * 1.7 + sin(x * 0.143 + k * 4.7 - u.time * 0.07) * 0.8 + sin(x * 0.37 + k) * 0.25; }
fn roller(q: vec2f, t: f32, k: f32) -> f32 {
  let d = q.y - place(t) - bend(q.x, k); if (abs(d) > 16.0) { return 0.0; } let along = 0.8 + 0.22 * sin(q.x * 0.09 + k * 3.0) + 0.1 * sin(q.x * 0.27 + k * 5.0);
  let lean = mix(3.6, 1.3, ease3(t / 0.5)); let w = select(5.0, lean, d < 0.0); return tall(t, k) * along * exp(-d * d / (w * w));
}
fn swell(q: vec2f) -> f32 {
  let t = u.time; let far = smoothstep(6.0, 26.0, q.y); var h = 0.0;
  h += 0.16 * sin(q.y * 0.45 + t * 0.9 + sin(q.x * 0.11) * 1.4); h += 0.09 * sin(q.y * 0.9 + q.x * 0.35 + t * 1.3); h += 0.07 * sin(q.x * 0.8 - q.y * 0.5 + t * 1.1);
  h += 0.05 * sin(q.x * 1.7 + q.y * 1.1 + t * 1.7 + sin(q.y * 0.6)); h += 0.04 * sin(q.y * 2.3 - q.x * 0.9 + t * 2.0); return h * far * (0.5 + 0.6 * p.storm);
}
fn sea(q: vec2f) -> f32 { return swell(q) + roller(q, p.ra, 0.0) + roller(q, p.rb, 1.0) + roller(q, p.rc, 2.0); }
fn edge(q: vec2f, t: f32, k: f32) -> f32 { return reach(t) + bend(q.x, k + 4.0) * 0.35 + 0.25 * perlin(vec3f(q.x * 0.9, k, t * 2.0)); }
// Lace: thin bright threads around holes, finer inside.
fn thread(q: vec3f, w: f32) -> f32 { return pow(clamp(1.0 - abs(perlin(q)) * w, 0.0, 1.0), 3.0); }
fn foam(q: vec2f) -> f32 { let t = u.time; let warp = vec2f(perlin(vec3f(q * 0.9, t * 0.2)), perlin(vec3f(q * 0.9 + 7.0, t * 0.2))) * 0.7; let a = q + warp; return thread(vec3f(a * vec2f(1.3, 1.9), t * 0.18), 4.5) * 0.75 + thread(vec3f(a * vec2f(3.4, 4.6), t * 0.3), 4.0) * 0.55 + thread(vec3f(a * vec2f(8.0, 11.0), t * 0.5), 3.0) * 0.22; }
fn level(q: vec2f) -> f32 { return max(sea(q), sand(q.y)); }
fn point(i: u32) {
  let a = rnd3(i, 1u); let b = rnd3(i, 2u); let ph = vec3f(p.ra, p.rb, p.rc); let k = vec3f(p.ka, p.kb, p.kc) * vec3f(p.sa, p.sb, p.sc); let w = vec3f(p.wa, p.wb, p.wc) * vec3f(p.sa, p.sb, p.sc);
  // As many drops near as far, seen from the beach. They circle a little, as water does.
  var g = vec2f(0.0, 2.7 * pow(60.0, a.y)); g.x = (a.x - 0.5) * 2.0 * (g.y * 0.98 + 2.5); let turn = u.time * (0.7 + b.x) + b.y * TAU; g += vec2f(cos(turn), sin(turn)) * 0.05 * smoothstep(5.0, 12.0, g.y);
  let e = 0.05 + g.y * 0.004; let y = level(g); let slope = vec2f(level(g + vec2f(e, 0.0)) - y, level(g + vec2f(0.0, e)) - y) / e; let n = normalize(vec3f(-slope.x, 1.0, -slope.y));
  var crest = 0.0; var body = 0.0; var rim = 0.0; var run = 0.0;
  for (var j = 0; j < 3; j++) {
    let z = g.y - edge(g, ph[j], f32(j)); if (ph[j] > 0.5) { run = max(run, smoothstep(0.0, 0.25, z)); rim += exp(-abs(z) * 6.0) * w[j]; body += exp(-max(z, 0.0) * 0.28) * smoothstep(-0.05, 0.3, z) * w[j]; }
    let f = g.y - place(ph[j]) - bend(g.x, f32(j)); crest += exp(-(f + 0.35) * (f + 0.35) / 0.9) * smoothstep(0.3, 0.49, ph[j]) * (1.0 - smoothstep(0.62, 0.72, ph[j])) * (0.2 + 2.2 * k[j]); body += exp(-max(f, 0.0) * 0.35) * smoothstep(-1.2, 0.2, f) * k[j] * 1.5;
  }
  let water = max(run, step(sand(g.y), sea(g))); let lace = foam(g); let grain = 0.55 + 0.9 * b.z;
  // Dark water that mirrors the sky at a flat angle, and the moon where a drop faces it.
  let away = normalize(vec3f(g.x, y - 2.7, g.y)); let back = reflect(away, n); let shine = pow(1.0 - max(dot(-away, n), 0.0), 4.0);
  let moon = pow(max(dot(back, normalize(vec3f(0.30, 0.30, 1.0))), 0.0), 220.0) * (0.4 + 0.6 * a.z);
  var c = vec3f(0.006, 0.035, 0.075) * grain + (vec3f(0.10, 0.06, 0.17) + vec3f(0.42, 0.14, 0.30) * p.pad) * shine * 0.5 * grain + vec3f(0.0, 0.05, 0.08) * clamp(y * 0.4, 0.0, 1.0) + vec3f(1.0, 0.95, 0.8) * moon;
  c = mix(vec3f(0.035, 0.031, 0.040) * (0.4 + a.z), c, water);
  let glow = p.glow * (crest * (0.22 + 1.9 * lace) + rim * (0.5 + 1.3 * lace) + body * (0.06 + 1.5 * lace)) * grain;
  c += vec3f(0.0, 0.42, 1.0) * glow * 0.8 + vec3f(0.12, 0.75, 0.85) * glow * glow * 0.4 + vec3f(0.55, 0.6, 0.7) * lace * (crest * 0.16 + body * 0.1);
  c += vec3f(0.0, 0.45, 1.0) * step(0.985, b.x) * pow(0.5 + 0.5 * sin(u.time * 1.7 + b.y * 60.0), 6.0) * water * p.glow * 0.9;
  var at = vec3f(g.x, y + (b.x - 0.3) * 0.10 * min(crest + body, 2.0), g.y); var fat = 1.0 + 0.7 * min(glow, 1.5);
  // One drop in eight becomes spray when its wave breaks: thrown up from the crest, blown to the shore, falling back.
  if (a.z < 0.125) {
    let j = i % 3u; let t = (ph[j] - 0.47 - 0.09 * b.x) * 9.0; let power = clamp(vec3f(p.sa, p.sb, p.sc)[j] * p.storm, 0.0, 1.6);
    if (t > 0.0 && t < 2.2) {
      let x = (a.x - 0.5) * 34.0; let z0 = place(0.49) + bend(x, f32(j)) + (rnd(i, 8u) - 0.5) * 1.6; let throw_ = dir3(i, 5u); let up = (0.8 + 5.2 * b.z * b.z * b.z) * power * (0.55 + 0.45 * sin(x * 0.31 + f32(j) * 2.0) + 0.3 * sin(x * 0.83));
      let q = vec3f(x + throw_.x * t * 0.9, tall(0.47, f32(j)) * 0.95 + up * t - 4.0 * t * t, z0 - t * (1.6 + 1.7 * b.y) + throw_.z * t * 0.7);
      if (q.y > level(q.xz) && q.z > 1.5) { at = q; let fade = 1.0 - t / 2.2; c = (vec3f(0.05, 0.5, 1.0) * p.glow + vec3f(0.25, 0.32, 0.4)) * (0.12 + 1.1 * b.x * b.x) * fade; fat = (0.45 + 0.7 * b.y) * sqrt(fade); }
    }
  }
  let mist = 1.0 - exp(-at.z * at.z * 0.00016); c = mix(c, vec3f(0.075, 0.07, 0.16) + vec3f(0.30, 0.09, 0.2) * (0.12 + 0.55 * p.pad), mist);
  pt.pos = vec3f(at.x, at.y, -at.z); pt.size = at.z * fat; pt.color = vec4f(max(c, vec3f(0.0)), 1.0);
}
"""
r.create('point_sprite', 'drops', x=0, y=300, size=0.0029)
k = r.create('camera', 'eye', x=220, y=300, ty=2.7, tz=0, fov=50.9, near=0.1)
k.par.rx.expr = "math.degrees(math.atan((op('/play/look')['value'] - 0.07) / 1.05))"
v = r.create('render', 'drawn', x=220, y=150, geometry='water', camera='eye', bga=0)
o = r.create('composite', 'both', x=440, y=0, operation='over')
o.connect(v, 0)
o.connect(op('/night'), 1)
b = r.create('bloom', 'glow', x=660, y=0, threshold=0.5, strength=0.6, size=22)
b.connect(o)
t = r.create('level', 'ocean', x=880, y=0, gamma=1.12, bright=1.12)
t.connect(b)
t.display = 1
c.display = 1
