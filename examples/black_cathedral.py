# Black cathedral: a march through a dead cathedral towards a burning black sun. The sound and the picture are one machine.
# War drums shake the light, the horn feeds the fire of the sun, the choir opens the eyes of the statues,
# and every toll of the bell sends a cold wave of light through the stone.
# Press F1 for the full picture and its sliders. Go inside 'dirge' to change the sound.
r = op('/')
c = r.create('panel', 'play', x=-440, y=0, w=1280, h=720, image='/cathedral', radius=0)
def slide(name, label, row, value, lo, hi):
    n = c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi)
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 230
    n.par.h = 34
    n.par.bga = 0.5
slide('march', 'March', 0, 0.45, 0, 1)
slide('sun', 'Black sun', 1, 1, 0, 2)
slide('fog', 'Fog', 2, 1, 0.3, 2)
slide('ash', 'Ash and embers', 3, 1, 0, 2)
slide('dread', 'Dread', 4, 0.5, 0, 1)
slide('drums', 'War drums', 5, 0.8, 0, 1)
slide('choir', 'Choir', 6, 0.8, 0, 1)

# ---------------------------------------------------------------- the sound
g = r.create('loomengrid', 'dirge', x=-440, y=150, level=0.85)
timeline.bpm = 54
def new(type_, name, x, y, **k):
    return g.create(type_ + '_grid', name, x=x * 170, y=y * 130, **k)
def wired(type_, name, x, y, *sources, **k):
    n = new(type_, name, x, y, **k)
    for i, s in enumerate(sources):
        if s != None:
            n.connect(s, i)
    return n
def shaped(name, sound, shape, x, y, **k):
    return wired('multiply', name, x, y, sound, shape, **k)
def slider(name, x, y):
    v = new('value', name + '_slider', x, y)
    v.par.value.expr = "op('/play/" + name + "')['value']"
    return v
dread = slider('dread', 0, -2)
walk = wired('integrate', 'steps_taken', 1, -1, slider('march', 0, -1), speed=1, limit=1000)
# --- the ground: a low drone that growls, with a second one that is almost, but not quite, in tune
bars = new('clock', 'bars', 0, 0, rate='2-bars', length=0.9)
low = wired('long_steps', 'doom', 1, 0, bars, notes='-34 -34 -33 -34 -34 -28 -33 -34')
root = wired('slew', 'root', 2, 0, low, rise=1.5, fall=1.5)
o1 = wired('swarm', 'drone', 3, 0, root, detune=0.22, spread=0.8)
o2 = wired('swarm', 'wrong_drone', 3, 1, root, semis=12.35, detune=0.3, spread=1)
sub = wired('sub', 'abyss', 3, 2, root, kind='sine', down=0 + 1, level=0.7)
m = wired('mixer', 'drones', 4, 0, o1, o2, g1=0.7, g2=0.25)
t = new('smooth_noise', 'growl', 4, 1, speed=0.13, character=0.3)
a = wired('add', 'how_dark', 5, 1, t, dread)
f = wired('ladder', 'throat', 5, 0, m, a, cutoff=95, reso=0.35, depth=2.2, drive=3)
f = wired('drive', 'rust', 6, 0, f, kind='fold', amount=1.6, level=0.5)
ground = wired('mixer', 'ground', 7, 0, f, sub, g1=0.8, g2=0.45)
# --- war drums: a slow march, and rolls that come when they like
p = wired('drum_steps', 'march_pattern', 1, 4, new('clock', 'sixteenths', 0, 4, rate='1/16', length=0.4), a='x.....x.x.......x.....x.x...x.x.', b='........x...............x.......', c='............x.x.............xxxx')
k1 = new('drum', 'war_drum', 2, 4, kind='kick', tune=-7, tone=0.5, decay=1.3, snap=0.45)
k1.connect(p, 0, 0)
k2 = new('drum', 'war_tom', 2, 5, kind='tom', tune=-9, tone=0.6, decay=0.8, snap=0.5)
k2.connect(p, 0, 2)
k3 = new('drum', 'iron_plate', 2, 6, kind='snare', tune=-12, tone=0.25, decay=0.9, snap=0.35)
k3.connect(p, 0, 1)
b = new('bell', 'anvil', 3, 7, kind='gong', ring=1.6, bright=0.8, stretch=0.2, semis=-5)
b.connect(p, 1, 1)
m = wired('mixer', 'war_mix', 4, 4, k1, k2, k3, b, g1=0.95, g2=0.5, g3=0.35, g4=0.22)
d = wired('drive', 'war_skin', 5, 4, m, kind='soft', amount=2.2, level=0.6)
war = shaped('war', d, slider('drums', 5, 5), 6, 4)
hit = new('pluck', 'drum_hit', 2, 3, attack=0.004, decay=0.7)
hit.connect(p, 0, 0)
strike = new('pluck', 'iron_hit', 3, 3, attack=0.002, decay=0.5)
strike.connect(p, 0, 1)
# --- the choir: deep voices a half step apart, swelling and sinking
u = new('smooth_noise', 'swell', 1, 9, speed=0.09, character=0.1, both=0)
swell = wired('range', 'choir_swell', 2, 9, u, inlow=0.35, inhigh=0.75, outlow=0, outhigh=1)
voices = new('stereo_mixer', 'choir_mix', 6, 10, g1=0.55, pan1=-0.6, g2=0.5, pan2=0.6, g3=0.45, pan3=0.1, g4=0.3, pan4=-0.2)
for i, (semis, size, vowel) in enumerate([(12, 0.7, 3.2), (13, 0.75, 3.5), (19, 0.85, 2.8), (24, 1.0, 3.0)]):
    n = str(i + 1)
    v = new('smooth_noise', 'tremble' + n, 2, 10 + i, speed=4.3 + 0.5 * i, character=0.15, depth=0.014)
    q = wired('add', 'monk_pitch' + n, 3, 10 + i, root, v)
    o = wired('formant_osc', 'monk' + n, 4, 10 + i, q, u, semis=semis, vowel=vowel, depth=-1.2, size=size, focus=0.35)
    voices.connect(o, i)
ch = shaped('choir_sings', voices, swell, 7, 10)
ch = shaped('choir', ch, slider('choir', 7, 11), 8, 10)
# --- the horn: something calls from behind the sun
u = new('random_gates', 'horn_moment', 0, 15, rate=0.06, length=1, even=0.7)
e = wired('segments', 'horn_breath', 1, 15, u, points='0:0 0.5:0.6 1.6:1 3.6:0.85 6:0')
b = wired('segments', 'horn_bend', 1, 16, u, points='0:-0.08 0.6:0 3.4:0 6:-0.17')
q = wired('add', 'horn_pitch', 2, 16, root, b)
o1 = wired('swarm', 'horn_low', 3, 15, q, semis=12, detune=0.12, spread=0.5)
o2 = wired('swarm', 'horn_high', 3, 16, q, semis=19, detune=0.16, spread=0.9)
m = wired('mixer', 'horns', 4, 15, o1, o2, g1=0.7, g2=0.4)
f = wired('ladder', 'horn_mouth', 5, 15, m, e, cutoff=110, reso=0.2, depth=3.4, drive=2.5)
horn = shaped('horn', f, e, 6, 15)
# --- the bell of the dead: seldom, and a little flat
u = new('random_gates', 'toll_moment', 0, 18, rate=0.085, length=0.2, even=0.6)
q = wired('transpose', 'toll_pitch', 1, 18, root, octaves=1, semis=1)
bell = wired('bell', 'toll', 2, 18, q, u, kind='church', ring=10, bright=0.35, stretch=0.03)
toll = wired('pluck', 'toll_light', 2, 19, u, attack=0.02, decay=4)
# --- voices behind the stone, and strings that should not be bowed like that
n = new('noise', 'dead_air', 0, 21, kind='pink', wide=1)
t = new('smooth_noise', 'mutter', 0, 22, speed=3.5, character=0.7)
w = wired('vowel', 'whisper', 1, 21, n, t, vowel=2, sharp=0.7, depth=1.5, level=1.5)
e = new('smooth_noise', 'they_come_near', 1, 22, speed=0.17, character=0.3, both=0)
e = wired('power', 'mostly_silent', 2, 22, e, power=3)
whisper = shaped('whispers', w, e, 3, 21)
u = new('random_gates', 'scrape_moment', 0, 24, rate=0.05, length=1, even=0.5)
e = wired('segments', 'scrape_breath', 1, 24, u, points='0:0 3.5:1 4:0.2 5:0')
z = wired('segments', 'scrape_rise', 1, 25, u, points='0:0 3.6:0.5 5:0.45')
q = wired('add', 'scrape_pitch', 2, 25, root, z)
o = wired('fm', 'scrape', 3, 24, q, e, semis=36, ratio=1.414, index=1, depth=3.5, feedback=0.5)
scrape = shaped('scrapes', o, e, 4, 24)
# --- the nave
m1 = wired('mixer', 'before_the_altar', 9, 6, ground, war, g1=0.62, g2=1.15)
m2 = wired('mixer', 'echoing', 9, 12, ch, horn, bell, whisper, scrape, war, g1=0.52, g2=0.42, g3=0.5, g4=0.75, g5=0.06, g6=0.4)
r1 = wired('reverb', 'nave', 10, 12, m2, seconds=8, size=1.8, damp=0.6, mix=0.6)
m = wired('mixer', 'cathedral_mix', 11, 9, m1, r1, g1=0.8, g2=0.9)
m = wired('dc_block', 'clean', 12, 9, m, cutoff=22)
m = wired('limiter', 'ceiling', 13, 9, m, ceiling=-1)
wired('output', 'out', 14, 9, m, level=0.9)

# ---------------------------------------------------------------- the picture
s = r.create('shader', 'nave', x=0, y=0, res='custom', resw=1280, resh=720)
for n in ['walk', 'sun', 'fog', 'ash', 'hit', 'iron', 'choir', 'horn', 'toll', 'growl']:
    s.addParameter(n)
for n, e in [('walk', "op('/dirge/steps_taken')['left'] * 3"), ('sun', "op('/play/sun')['value']"), ('fog', "op('/play/fog')['value']"), ('ash', "op('/play/ash')['value']"), ('hit', "op('/dirge/drum_hit')['left'] * op('/play/drums')['value']"), ('iron', "op('/dirge/iron_hit')['left'] * op('/play/drums')['value']"), ('choir', "op('/dirge/choir_swell')['left'] * op('/play/choir')['value']"), ('horn', "op('/dirge/horn_breath')[0]"), ('toll', "op('/dirge/toll_light')['left']"), ('growl', "op('/dirge/growl')['left']")]:
    s.par[n].expr = e
s.text = """// A cathedral without end, drawn by walking along each ray until it meets stone.
// x: sideways, y: up, z: the way we march. The stone repeats every STEP.
const STEP = 6.0;
const FAR = 22.0;
const EMBER = vec3f(1.0, 0.24, 0.05);
const COLD = vec3f(0.45, 0.62, 0.85);
fn smin(a: f32, b: f32, k: f32) -> f32 { let h = max(k - abs(a - b), 0.0) / k; return min(a, b) - h * h * k * 0.25; }
fn box(q: vec3f, b: vec3f) -> f32 { let d = abs(q) - b; return length(max(d, vec3f(0.0))) + min(max(d.x, max(d.y, d.z)), 0.0); }
// How far a point is outside a pointed arch: half as wide as w, straight up to h.
fn arch(x: f32, y: f32, w: f32, h: f32, c: f32) -> f32 { return select(length(vec2f(x + c, y - h)) - w - c, x - w, y < h); }
fn cell(z: f32) -> f32 { return z - STEP * round(z / STEP); }
// A hooded figure that leans on its sword. It looks at whoever comes.
fn statue(q: vec3f) -> f32 {
  let r = length(q.xz); let a = atan2(q.z, q.x);
  let w = mix(0.62, 0.27, smoothstep(0.0, 2.5, q.y)) + 0.025 * sin(a * 11.0 + sin(q.y * 2.0)) * smoothstep(2.4, 1.0, q.y);
  var d = max((r - w) * 0.8, max(q.y - 2.55, -q.y));
  let h = q - vec3f(0.0, 2.72, -0.05);
  d = smin(d, length(h * vec3f(1.0, 0.8, 0.95)) - 0.31, 0.22);
  d = smin(d, length(q - vec3f(0.0, 3.05, 0.06)) - 0.06, 0.25);
  d = max(d, 0.23 - length((h - vec3f(0.0, -0.06, -0.28)) * vec3f(1.35, 0.72, 0.9)));
  d = smin(d, length((q - vec3f(0.0, 1.75, -0.38)) * vec3f(0.6, 1.0, 1.0)) - 0.10, 0.2);
  let blade = box(q - vec3f(0.0, 0.8, -0.6), vec3f(0.075, 0.9, 0.02));
  let guard = box(q - vec3f(0.0, 1.62, -0.6), vec3f(0.34, 0.045, 0.04));
  return min(d, min(blade, guard));
}
fn map(q: vec3f, end: f32) -> f32 {
  let sx = abs(q.x); let z = cell(q.z); let y = q.y;
  var d = y;
  // Bundled pillars with a foot and a head.
  let a = atan2(z, sx - 4.0); let r = length(vec2f(sx - 4.0, z));
  let wide = 0.42 + 0.07 * abs(cos(a * 4.0)) + 0.22 * smoothstep(0.7, 0.2, y) + 0.2 * smoothstep(0.45, 0.0, abs(y - 5.0));
  d = min(d, (r - wide) * 0.75);
  // The wall between nave and aisle, open in pointed arches.
  let gap = arch(STEP * 0.5 - abs(z), y, 2.35, 5.0, 1.4);
  d = min(d, max(abs(sx - 4.05) - 0.3, -gap));
  // The vault, with a rib over every pillar.
  let rib = 0.3 * smoothstep(0.32, 0.18, abs(z)) + 0.12 * smoothstep(0.16, 0.08, sx);
  d = min(d, max((6.2 - length(vec2f(sx + 2.3, max(y - 9.2, 0.0))) - rib) * 0.8, 7.6 - y));
  d = min(d, min(max(8.2 - y, 4.0 - sx), 8.6 - sx));
  if (sx < 4.2 && y < 3.6) { d = min(d, statue(vec3f(sx - 2.95, y, z))); } else { d = min(d, max(sx - 3.9, max(y - 3.2, 0.3) ) + 0.3); }
  return max(d, q.z - end);
}
fn stone(q: vec3f) -> f32 { return perlin(q * 2.1) * 0.5 + perlin(q * 6.3) * 0.3 + perlin(q * 17.0) * 0.2; }
// The black sun: a dark disc, a ring of fire, and flames that lean outwards.
fn sun(d: vec3f) -> vec3f {
  let q = vec2f(d.x, d.y - 0.155) / d.z; let r = length(q); let a = atan2(q.y, q.x); let t = u.time;
  let size = 0.115 + 0.006 * p.hit; let e = r - size;
  let way = vec2f(cos(a), sin(a));
  let n = perlin(vec3f(way * 2.6, r * 7.0 - t * 0.55)) + 0.55 * perlin(vec3f(way * 7.0, r * 16.0 - t * 1.1)) + 0.3 * perlin(vec3f(way * 17.0, r * 30.0 - t * 1.9));
  let power = p.sun * (0.55 + 0.9 * p.horn + 0.35 * p.hit);
  let ring = exp(-abs(e) * 95.0) * 2.6;
  let flames = smoothstep(0.0, 0.012, e) * exp(-max(e, 0.0) * (15.0 - 8.0 * min(p.horn, 1.0))) * max(0.5 + 1.25 * n, 0.0);
  // Thin black spikes, like a crown.
  let spikes = pow(abs(cos(a * 8.0)), 60.0) * smoothstep(0.27, 0.115, r) * step(0.0, e);
  let sky = exp(-r * 3.4) * 0.34;
  let hot = ring + flames * 1.5;
  let fire = mix(EMBER, vec3f(1.0, 0.72, 0.4), clamp(hot * 0.35, 0.0, 1.0)) * hot + vec3f(0.75, 0.10, 0.035) * sky;
  return fire * power * smoothstep(-0.012, 0.0, e) * (1.0 - 0.75 * spikes);
}
fn light(q: vec3f, n: vec3f, rd: vec3f, ro: vec3f, end: f32) -> vec3f {
  let s = stone(q); let occ = clamp(map(q + n * 0.35, end) / 0.35, 0.0, 1.0) * 0.7 + 0.3;
  let rough = 0.45 + 0.75 * clamp(s + 0.4, 0.0, 1.0);
  let to = normalize(vec3f(0.0, 5.0, end + 6.0) - q); let back = max(dot(n, to), 0.0);
  let shine = pow(max(dot(reflect(rd, n), to), 0.0), 18.0);
  let far = exp(-(end - q.z) * 0.07);
  var c = vec3f(0.85, 0.16, 0.05) * (back * 0.9 + shine * 1.7) * far * p.sun * (0.8 + 1.1 * p.horn + 0.9 * p.hit);
  // Fire bowls hang in the arches. Every drum makes them flare.
  for (var k = -1; k <= 1; k++) {
    let z = (floor(q.z / STEP) + 0.5 + f32(k)) * STEP; let l = vec3f(sign(q.x) * 4.05, 3.3, z) - q; let r2 = dot(l, l);
    let flick = 0.75 + 0.35 * perlin(vec3f(z * 1.7, sign(q.x) * 5.0, u.time * 5.0));
    c += EMBER * max(dot(n, l / sqrt(r2)) * 0.8 + 0.2, 0.0) / (0.6 + r2) * flick * (3.6 + 13.0 * p.hit);
  }
  // The bell: a cold ring of light that runs down the nave.
  let front = (1.0 - p.toll) * 46.0; let wave = exp(-abs(q.z - ro.z - front) * 0.45) * smoothstep(0.02, 0.4, p.toll);
  c += COLD * wave * (0.25 + 0.75 * max(-dot(n, rd), 0.0)) * 1.1;
  // A breath of moonlight from above, so that black is not flat.
  c += COLD * 0.075 * (0.5 + 0.5 * n.y);
  c += vec3f(0.9, 0.85, 0.8) * p.iron * 0.3 * max(-dot(n, rd), 0.0);
  return c * rough * occ * mix(0.55, 0.17, smoothstep(4.3, 6.5, abs(q.x)));
}
fn dice(q: vec2f) -> vec2f { return fract(sin(vec2f(dot(q, vec2f(127.1, 311.7)), dot(q, vec2f(269.5, 183.3)))) * 43758.547); }
fn image(uv: vec2f) -> vec4f {
  var q = (uv - 0.5) * vec2f(aspect(), 1.0) * 2.0; let t = u.time;
  // Footsteps, and a shudder with each drum.
  let shake = p.hit * p.hit * 0.010 * vec2f(sin(t * 61.0), cos(t * 53.0)); q += shake;
  let ro = vec3f(0.18 * sin(p.walk * 0.55), 1.75 + 0.05 * sin(p.walk * 2.2), p.walk); let end = ro.z + FAR;
  let rd = normalize(vec3f(q.x + 0.02 * sin(t * 0.21), q.y + 0.20, 1.45));
  var d = 0.05; var hit = false; var eyes = 0.0; var bowls = 0.0;
  for (var i = 0; i < 170; i++) {
    let w = ro + rd * d; let m = map(w, end);
    let z = cell(w.z); let sx = abs(w.x); let ey = vec3f(sx - 2.95, w.y - 2.70, z + 0.20);
    let near = length(vec3f(abs(ey.x) - 0.075, ey.y, ey.z));
    let b = vec3f(sx - 4.05, (w.y - 3.35) * 0.62, STEP * 0.5 - abs(z)); let br = dot(b, b);
    // Small steps near a flame or an eye, so that none is stepped over.
    let step_ = clamp(min(m * 0.85, 0.02 + 0.45 * min(near, sqrt(br))), 0.012, 1.1);
    eyes += step_ * 0.00035 / (near * near * near + 0.00025);
    bowls += step_ * 0.006 / (br + 0.012) * exp(-d * 0.05);
    if (m < 0.0012 * d + 0.001) { hit = true; break; }
    d += step_; if (d > FAR + 14.0) { break; }
  }
  let glow = sun(rd); var c = glow; let w = ro + rd * d;
  if (hit) {
    let e = vec2f(0.0015 * d + 0.002, 0.0); var n = normalize(vec3f(map(w + e.xyy, end) - map(w - e.xyy, end), map(w + e.yxy, end) - map(w - e.yxy, end), map(w + e.yyx, end) - map(w - e.yyx, end)));
    let k = 0.10; n = normalize(n + k * vec3f(perlin(w * 5.0), perlin(w * 5.0 + 9.0), perlin(w * 5.0 + 21.0)));
    c = light(w, n, rd, ro, end);
    if (w.y < 0.03) {
      // Wet flagstones hold the light of the sun.
      let tile = min(abs(fract(w.x * 0.8) - 0.5), abs(fract(w.z * 0.8) - 0.5)); let wet = smoothstep(-0.25, 0.35, perlin(w * vec3f(0.9, 1.0, 0.5)));
      let ripple = vec2f(perlin(vec3f(w.xz * 2.6, t * 0.25)), perlin(vec3f(w.xz * 2.6 + 7.0, t * 0.25))) * 0.035;
      let up = normalize(vec3f(rd.x + ripple.x, abs(rd.y) + ripple.y * 0.5, rd.z));
      let open = smoothstep(4.0, 2.4, abs(w.x + up.x / up.z * (end - w.z)));
      c = c * mix(0.5, 1.0, smoothstep(0.012, 0.03, tile)) + (sun(up) * 0.75 + vec3f(0.35, 0.05, 0.02) * p.hit * 0.25) * open * (0.25 + 0.75 * wet) * pow(1.0 - abs(rd.y), 4.0);
    }
  } else { d = FAR + 10.0; }
  // Fog: red from the sun, thicker near the floor, drifting.
  let toward = pow(max(dot(rd, normalize(vec3f(0.0, 0.155, 1.0))), 0.0), 7.0);
  let drift = 0.75 + 0.5 * perlin(vec3f(w.xy * 0.35, w.z * 0.25 - t * 0.12)) + 0.3 * perlin(vec3f(q * 1.8, t * 0.1));
  let thick = 1.0 - exp(-d * 0.036 * p.fog * drift * (1.0 + 0.7 * exp(-max(w.y, 0.0) * 0.8)));
  let haze = (vec3f(0.36, 0.055, 0.022) * toward * p.sun * (0.55 + 0.7 * p.horn + 0.5 * p.hit) + vec3f(0.016, 0.017, 0.024)) + COLD * 0.07 * p.toll * p.toll;
  let disc = smoothstep(0.125, 0.105, length(vec2f(rd.x, rd.y - 0.155) / rd.z));
  c = mix(c, haze * (1.0 - 0.93 * disc * select(1.0, 0.0, hit)), thick * select(0.45, 1.0, hit));
  c += EMBER * bowls * (1.9 + 3.2 * p.hit) + vec3f(1.0, 0.03, 0.015) * eyes * (0.5 + 9.0 * p.choir);
  // Ash sinks, embers climb.
  for (var k = 0; k < 5; k++) {
    let f = f32(k); let z = 3.0 + f * 2.3; let up = select(-0.16, 0.3, k > 2);
    var g = q * z + vec2f(sin(t * 0.3 + f * 2.0) * 0.4 + f * 7.3, -t * up * (1.0 + 0.2 * f)); g.x += 0.22 * sin(g.y * 1.7 + t * 0.6);
    let id = floor(g); let o = dice(id + f * 31.0); let l = length((fract(g) - 0.2 - 0.6 * o) * vec2f(1.0, 1.0 + 0.6 * sin(t * 2.0 + o.x * 40.0)));
    let dot_ = smoothstep(0.045 + 0.02 * o.x, 0.0, l) * step(0.62, o.y) * p.ash;
    if (k > 2) { c += EMBER * dot_ * (1.0 + 2.5 * p.hit) * (0.6 + 0.5 * sin(t * 6.0 + o.x * 60.0)); } else { c += vec3f(0.17, 0.13, 0.12) * dot_ * (0.5 + 2.0 * toward); }
  }
  return vec4f(max(c, vec3f(0.0)), 1.0);
}
"""
b = r.create('bloom', 'burning', x=220, y=0, threshold=0.45, strength=0.7, size=26)
b.connect(s)
f = r.create('shader', 'cathedral', x=440, y=0)
f.addParameter('hit')
f.par.hit.expr = "op('/dirge/drum_hit')['left']"
f.text = """// Old film: crushed blacks, a dark rim, grain, and colours that part a little with every drum.
fn image(uv: vec2f) -> vec4f {
  let q = uv - 0.5; let k = q * dot(q, q) * (0.006 + 0.022 * p.hit);
  var c = vec3f(t0(uv + k).r, t0(uv).g, t0(uv - k).b);
  c = c * 1.25; c = c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14);
  c = mix(vec3f(luma(c)), c, 0.86) * (1.0 - 1.25 * dot(q, q));
  let g = hash3(vec3f(floor(uv * u.res * 0.7), u.frame)).x - 0.5;
  return vec4f(max(c + g * 0.035, vec3f(0.0)), 1.0);
}
"""
f.connect(b)
f.display = 1
