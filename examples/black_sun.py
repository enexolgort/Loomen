# Black sun: a dark star that throws out a burst of particles on every beat of the war drum, like solar wind.
# Only built-in operators: no 3D models, no imported files, no shader code. Follow the frames from 1 to 6.
r = op('/')
c = r.create('panel', 'play', x=0, y=130, w=1280, h=720, image='/picture', radius=0)
def slide(name, label, row, value, lo, hi):
    n = c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi)
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 230
    n.par.h = 34
    n.par.bga = 0.5
slide('march', 'Swirl', 0, 0.45, 0, 1)
slide('sun', 'Corona', 1, 1, 0, 2)
slide('trails', 'Trails', 2, 1, 0, 1)
slide('wind', 'Solar wind', 3, 1, 0, 2)
slide('dread', 'Dread', 4, 0.5, 0, 1)
slide('drums', 'War drums', 5, 0.8, 0, 1)
slide('choir', 'Choir', 6, 0.8, 0, 1)

# ------------------------------------------------ 1. the sound: the dirge of the black cathedral
g = r.create('loomengrid', 'dirge', x=0, y=0, level=0.85)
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
m1 = wired('mixer', 'before_the_altar', 9, 6, ground, war, g1=0.62, g2=0.8)
m2 = wired('mixer', 'echoing', 9, 12, ch, horn, bell, whisper, scrape, war, g1=0.75, g2=0.6, g3=0.35, g4=0.35, g5=0.05, g6=0.3)
r1 = wired('reverb', 'nave', 10, 12, m2, seconds=8, size=1.8, damp=0.6, mix=0.6)
m = wired('mixer', 'cathedral_mix', 11, 9, m1, r1, g1=0.8, g2=0.9)
m = wired('dc_block', 'clean', 12, 9, m, cutoff=22)
m = wired('limiter', 'ceiling', 13, 9, m, ceiling=-1)
wired('output', 'out', 14, 9, m, level=0.9)


def pic(type_, name, x, y, *sources, **k):
    n = r.create(type_, name, x=x, y=y, **k)
    for i, s in enumerate(sources):
        n.connect(s, i)
    return n
# 'drum_hit' jumps to 1 on every stroke of the war drum and sinks slowly. Its fourth power is a short, sharp burst.
BEAT = "math.pow(op('/dirge/drum_hit')['left'], 4)"

# ------------------------------------------------ 2. the solar wind: particles born on a ring, pushed away from the middle
n = r.create('geometry', 'solar_wind', x=300, y=0, material='sparks', rx=90)
p = n.create('particles_points', 'burst', shape='ring', sizex=1.22, sizey=0.02, sizez=1.22, life=3.2, lifevar=0.7, most=400000, vy=0, spread=0.45, drag=0.5, turb=1.3, tperiod=0.6, tspeed=0.4, pull=-2.2, swirl=0.4, shrink=0.6)
for s, v in [('ar', 1), ('ag', 0.62), ('ab', 0.25), ('br', 1), ('bg', 0.16), ('bb', 0.05), ('ba', 0)]:
    p.par[s] = v
# few births between the beats, very many on the beat
p.par.birth.expr = "(4000 + 900000 * " + BEAT + ") * op('/play/wind')['value']"
p.par.swirl.expr = "0.9 * op('/play/march')['value']"
p.display = 1
r.create('point_sprite', 'sparks', x=300, y=130, size=0.014, additive=1)
r.create('camera', 'camera1', x=460, y=130, tz=5, fov=45)
v = r.create('render', 'particles', x=460, y=0, geometry='solar_wind', camera='camera1', ambientr=0, ambientg=0, ambientb=0, bga=1)  # solid black: transparent pixels would leave no trails

# ------------------------------------------------ 3. trails: last frame, a little larger and darker, under the new one
back = pic('feedback', 'last_frame', 700, 130, v, target='trails')
grow = pic('transform_image', 'a_little_larger', 860, 130, back, scale=1.012)
fade = pic('level', 'a_little_darker', 1020, 130, grow)
fade.par.bright.expr = "0.88 * op('/play/trails')['value']"
trails = pic('composite', 'trails', 1020, 0, v, fade, operation='lighten')

# ------------------------------------------------ 4. the corona: a bright circle, torn by noise, with rays
fire = pic('circle_image', 'fire', 300, 370, radx=0.158, rady=0.158, soft=0.05, fillr=1, fillg=0.42, fillb=0.12)
noise = pic('noise_image', 'fire_noise', 300, 500, period=0.06, octaves=4, speed=0.8, mono=0, res='half')
torn = pic('displace', 'flames', 460, 370, fire, noise, wx=0.09, wy=0.09)
rays = pic('light_rays', 'rays', 620, 370, torn, threshold=0.1, decay=0.975, length_=0.5)
rays.par.strength.expr = "(0.9 + 1.4 * op('/dirge/horn_breath')[0]) * op('/play/sun')['value']"

# ------------------------------------------------ 5. the black sun: a dark disc over everything
disc = pic('circle_image', 'black_disc', 860, 370, radx=0.146, rady=0.146, soft=0.003, fillr=0, fillg=0, fillb=0)
night = pic('ramp', 'night', 860, 500, kind='radial', ar=0.16, ag=0.03, ab=0.015, br=0.04, bg=0.008, bb=0.01, cr=0.006, cg=0.004, cb=0.01, middle=0.4)
light = pic('composite', 'all_light', 1180, 0, trails, rays, operation='add')
space = pic('composite', 'with_night', 1340, 0, light, night, operation='add')

# ------------------------------------------------ 6. the film look: the disc goes on after the glow, so it stays black
b = pic('bloom', 'glow', 1580, 0, space, threshold=0.55, strength=0.5, size=20)
sun = pic('composite', 'black_sun', 1740, 0, disc, b)
t = pic('tonemap', 'film', 1900, 0, sun, curve='filmic', exposure=0)
f = pic('grain', 'picture', 2060, 0, t, amount=0.035, vignette=0.4)
f.display = 1
