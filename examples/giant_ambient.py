# The long night: a giant ambient patch that never repeats itself. Everything is made from scratch, no recordings.
# Go inside 'night' to change it. The first column holds one fader for each group: 0 is off and 1 is full.
# Nothing follows a beat. Random moments change the chord, strike the bells and roll the waves in,
# and each group has its own slow weather that brings it closer or lets it sink away.
r = op('/')
g = r.create('loomengrid', 'night', x=0, y=0, level=0.85)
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
groups = {}
def group(name, sound, row, fader, speed, least):
    # The way out of every group: its fader times its own slow weather.
    v = new('value', name, -2, row, value=fader)
    w = new('smooth_noise', name + '_weather', 8, row + 1, speed=speed, character=0.1, both=0)
    s = wired('range', name + '_near_far', 9, row + 1, w, inlow=0.25, inhigh=0.75, outlow=least, outhigh=1)
    groups[name] = wired('product', name + '_out', 10, row, sound, s, v)
# --- harmony: a random moment, about every twenty seconds, moves all voices to the next chord. They glide there at different speeds.
turn = new('random_gates', 'chord_change', 0, -3, rate=0.05, length=0.5, even=0.75)
low = wired('long_steps', 'roots', 1, -3, turn, notes='-22 -26 -19 -20 -17 -27 -26 -22')
root = wired('slew', 'root', 2, -3, low, rise=0.6, fall=0.6)
voices = []
for i, (line, slow) in enumerate([('-10 -10 -12 -12 -14 -12 -14 -10', 1.2), ('-3 -3 -3 -5 -3 -5 -7 -3', 2.0), ('4 2 4 2 2 2 0 2', 2.8), ('5 5 7 4 5 4 2 4', 3.6)]):
    n = str(i + 1)
    s = wired('long_steps', 'line' + n, 3 + i, -4, turn, notes=line)
    voices.append(wired('slew', 'voice' + n, 3 + i, -3, s, rise=slow, fall=slow))
# --- earth: the ground everything stands on
y = 0
drift = new('random_walk', 'earth_drift', 1, y + 2, speed=0.1, range=1)
light = new('smooth_noise', 'earth_light', 3, y + 2, speed=0.04, character=0.1)
a = wired('additive', 'bedrock', 1, y, root, partials=20, tilt=-7, stretch=0.003)
b = wired('additive', 'strata', 1, y + 1, root, partials=12, tilt=-5, balance=-0.6, stretch=0.008, semis=7)
c = wired('sub', 'magma', 2, y + 2, root, kind='sine', down=1, level=0.8)
m = wired('mixer', 'earth_mix', 3, y, a, b, g1=0.6, g2=0.2)
s = wired('freq_shift', 'turning', 4, y, m, drift, hertz=0.19, depth=0.5)
j = new('join', 'both_ways', 5, y)
j.connect(s, 0, 0)
j.connect(s, 1, 1)
f = wired('ladder', 'crust', 6, y, j, light, cutoff=300, reso=0.25, depth=1.8)
group('earth', wired('mixer', 'earth_all', 7, y, f, c, g1=1, g2=0.35), y, 0.8, 0.02, 0.6)
# --- pads: four wide voices, each opening and closing by itself
y = 4
pads = new('stereo_mixer', 'pads_mix', 6, y + 1, g1=0.6, pan1=-0.5, g2=0.5, pan2=0.5, g3=0.4, pan3=-0.2, g4=0.35, pan4=0.3)
for i in range(4):
    n = str(i + 1)
    if i % 2 == 0:
        o = wired('swarm', 'pad' + n, 1, y + i, voices[i], detune=0.16, spread=0.9)
    else:
        e = new('smooth_noise', 'pad_turn' + n, 0, y + i, speed=0.06, character=0.1, both=0)
        o = wired('wavetable', 'pad' + n, 2, y + i, voices[i], e, set='glass', position=0.1, depth=0.7, copies=3, detune=0.1, spread=0.8)
    e = new('smooth_noise', 'pad_light' + n, 3, y + i + 0.5, speed=0.05 + 0.013 * i, character=0.1)
    f = wired('ladder', 'pad_soft' + n, 4, y + i, o, e, cutoff=520 + 130 * i, reso=0.15, depth=1.5)
    pads.connect(f, i)
pad = wired('chorus', 'pads_wide', 7, y + 1, pads, speed=0.17, depth=0.7, mix=0.4)
group('pads', pad, y + 1, 0.75, 0.024, 0.25)
# --- choir: three singers without words
y = 9
sung = new('stereo_mixer', 'choir_mix', 6, y + 1, g1=0.5, pan1=-0.6, g2=0.45, pan2=0.6, g3=0.35, pan3=0, g4=0)
for i in range(3):
    n = str(i + 1)
    t = new('smooth_noise', 'tremble' + n, 1, y + i + 0.5, speed=5.0 + 0.4 * i, character=0.1, depth=0.011)
    p = wired('add', 'sung' + n, 2, y + i, voices[i + 1], t)
    v = new('smooth_noise', 'mouth' + n, 3, y + i + 0.5, speed=0.05 + 0.01 * i, character=0.1)
    o = wired('formant_osc', 'singer' + n, 4, y + i, p, v, vowel=2.4, depth=1.4, size=0.95 + 0.15 * i, focus=0.3)
    e = new('smooth_noise', 'lungs' + n, 0, y + i, speed=0.08 + 0.02 * i, character=0.1, both=0)
    sung.connect(shaped('breath' + n, o, e, 5, y + i), i)
group('choir', wired('onepole', 'choir_far', 7, y + 1, sung, cutoff=2400), y + 1, 0.6, 0.017, 0.0)
# --- strings: a bow of noise on three strings
y = 13
bow = new('noise', 'bow_hair', 0, y + 1, kind='pink')
bowed = new('stereo_mixer', 'strings_mix', 6, y + 1, g1=1.2, pan1=0.4, g2=1.2, pan2=-0.4, g3=1, pan3=0.1, g4=0)
for i in range(3):
    n = str(i + 1)
    e = new('smooth_noise', 'arm' + n, 1, y + i, speed=0.1 + 0.03 * i, character=0.12, both=0)
    x = shaped('bow' + n, bow, e, 2, y + i, gain=0.05)
    s = wired('string', 'string' + n, 3, y + i, voices[i], None, x, ring=5, bright=0.4)
    f = wired('onepole', 'wood' + n, 4, y + i, s, cutoff=1500)
    bowed.connect(f, i)
group('strings', bowed, y + 1, 0.6, 0.021, 0.0)
# --- bells: glass near, tubes further away, and a gong that marks some of the chord changes
y = 17
u = new('random_gates', 'glass_moment', 0, y, rate=0.2, length=0.1, even=0.3)
d = wired('dice', 'glass_dice', 1, y, u, depth=1.0)
q = wired('quantize', 'glass_scale', 2, y, d, scale='minor-pentatonic', root=2)
t = wired('transpose', 'glass_high', 3, y, q, octaves=1)
b1 = wired('bell', 'glass', 4, y, t, u, kind='glass', ring=4, bright=0.25)
u = new('random_gates', 'tube_moment', 0, y + 1, rate=0.09, length=0.1, even=0.4)
d = wired('dice', 'tube_dice', 1, y + 1, u, depth=0.8)
q = wired('quantize', 'tube_scale', 2, y + 1, d, scale='minor-pentatonic', root=2)
b2 = wired('bell', 'tubes', 4, y + 1, q, u, kind='tube', ring=7, bright=0.3)
c = wired('chance', 'gong_sometimes', 1, y + 2, turn, chance=0.4)
b3 = wired('bell', 'gong', 4, y + 2, root, c, kind='gong', ring=14, bright=0.2)
m = wired('stereo_mixer', 'bells_mix', 5, y + 1, b1, b2, b3, g1=0.8, pan1=0.45, g2=0.75, pan2=-0.45, g3=0.9, pan3=0, g4=0)
bells = wired('tape_echo', 'bells_echo', 6, y + 1, m, seconds=0.83, feedback=0.6, wow=0.5, dark=0.5, mix=0.4)
group('bells', bells, y + 1, 0.6, 0.03, 0.3)
# --- piano: a few soft notes that slow down, then a long silence
y = 21
u = new('random_gates', 'piano_moment', 0, y, rate=0.09, length=0.2, even=0.5)
c = wired('burst', 'phrase', 1, y, u, count=4, gap=0.62, stretch=1.22, fade=0.18, length=0.4)
d = wired('dice', 'piano_dice', 2, y, c, depth=0.75)
q = wired('quantize', 'piano_scale', 3, y, d, scale='minor-pentatonic', root=2)
o = wired('phase_mod', 'felt', 4, y, q, kind='pairs', r1=1, r2=1, r3=2, r4=5, l2=0.25, l3=0.22, l4=0.05, bright=0.7)
e = wired('pluck', 'hammer', 4, y + 1, c, attack=0.006, decay=2.2)
x = shaped('piano_note', o, e, 5, y)
piano = wired('tape_echo', 'piano_echo', 6, y, x, seconds=1.13, feedback=0.45, wow=0.4, dark=0.6, mix=0.3)
group('piano', piano, y, 0.6, 0.026, 0.35)
# --- flute: one long breath now and then
y = 24
u = new('random_gates', 'flute_moment', 0, y, rate=0.085, length=0.5, even=0.6)
z = wired('gate_length', 'one_breath', 1, y, u, seconds=5.5)
d = wired('dice', 'flute_dice', 1, y + 1, u, depth=0.6)
q = wired('quantize', 'flute_scale', 2, y + 1, d, scale='minor-pentatonic', root=2)
t = wired('slew', 'flute_glide', 3, y + 1, q, rise=0.12, fall=0.12)
v = new('lfo', 'flute_vibrato', 2, y + 2, hertz=4.6, depth=0.007)
p = wired('add', 'flute_pitch', 4, y + 1, t, v)
h = wired('pipe', 'flute', 5, y, p, z, kind='open', breath=0.45, air=0.35, bright=0.35, attack=0.7, release=1.2)
flute = wired('onepole', 'flute_soft', 6, y, h, cutoff=2600)
group('flute', flute, y, 0.26, 0.019, 0.2)
# --- stars: tiny points of sound, each in its own place
y = 28
u = new('random_gates', 'star_moment', 0, y, rate=1.1, length=0.03, even=0.1)
d = wired('dice', 'star_dice', 1, y, u, depth=1.0)
q = wired('quantize', 'star_scale', 2, y, d, scale='minor-pentatonic', root=2)
t = wired('transpose', 'star_height', 3, y, q, octaves=3)
o = wired('oscillator', 'star', 4, y, t, kind='sine')
e = wired('pluck', 'twinkle', 4, y + 1, u, attack=0.003, decay=0.3)
x = shaped('star_note', o, e, 5, y)
w = wired('dice', 'star_place', 5, y + 1, u, depth=0.9)
x = wired('pan', 'sky', 6, y, x, w, pan=0)
stars = wired('multi_tap', 'star_echo', 7, y, x, mix=0.5)
group('stars', stars, y, 0.5, 0.033, 0.1)
# --- clouds: the pads and the bells, cut into grains and scattered
y = 31
k1 = wired('grains', 'pad_cloud', 1, y, pad, size=320, density=14, position=0.4, spray=1.2, semis=12, scatter=0.04, loose=0.9, width=1, level=1)
k2 = wired('grains', 'bell_cloud', 1, y + 1, bells, size=260, density=10, position=0.5, spray=1.8, semis=-12, scatter=0.03, loose=1, width=1, level=0.6)
k3 = wired('grains', 'flute_cloud', 1, y + 2, flute, size=420, density=9, position=0.6, spray=1.5, semis=7, scatter=0.03, loose=1, width=1, level=0.6)
m = wired('mixer', 'clouds_mix', 5, y, k1, k2, k3, g1=0.6, g2=0.7, g3=0.5)
group('clouds', wired('filter', 'clouds_air', 6, y, m, kind='highpass', cutoff=260, reso=0.05), y, 0.6, 0.022, 0.1)
# --- wind, and a harp that only the wind plays
y = 35
n = new('noise', 'air', 0, y, kind='pink', wide=1)
gust = new('smooth_noise', 'gust', 0, y + 1, speed=0.11, character=0.25)
f1 = wired('filter', 'wind_low', 1, y, n, gust, kind='bandpass', cutoff=380, reso=0.45, depth=1.3)
f2 = wired('filter', 'wind_high', 1, y + 1, n, gust, kind='bandpass', cutoff=1250, reso=0.8, depth=1.1)
e = wired('range', 'gust_force', 1, y + 2, gust, inlow=-0.7, inhigh=0.7, outlow=0.1, outhigh=1)
m = wired('mixer', 'wind_mix', 2, y, f1, f2, g1=0.7, g2=0.2)
wind = shaped('wind_blows', m, e, 3, y)
harp = wired('resonators', 'wind_harp', 4, y + 1, wind, voices[0], tuning='fifths', ring=5, soft=0.5, spread=1, level=0.5)
group('wind', wired('mixer', 'wind_all', 5, y, wind, harp, g1=1.1, g2=0.9), y, 0.6, 0.027, 0.3)
# --- sea: two waves that know nothing of each other
y = 39
n = new('noise', 'foam', 0, y, kind='white', wide=1)
sea = new('stereo_mixer', 'sea_mix', 6, y, g1=1.5, pan1=-0.45, g2=1.5, pan2=0.45, g3=0, g4=0)
for i in range(2):
    k = str(i + 1)
    u = new('random_gates', 'wave_moment' + k, 1, y + 2 * i, rate=0.075 - 0.015 * i, length=0.5, even=0.45)
    e = wired('segments', 'wave' + k, 2, y + 2 * i, u, points='0:0 3.2:0.35 4.1:1 5.2:0.5 8.5:0.12 11:0')
    f = wired('filter', 'water' + k, 3, y + 2 * i, n, e, kind='lowpass', cutoff=260, reso=0.05, depth=3.6)
    sea.connect(shaped('wave_rolls' + k, f, e, 4, y + 2 * i), i)
group('sea', sea, y, 0.45, 0.02, 0.3)
# --- rain on leaves, and thunder a long way off
y = 43
d1 = new('crackle', 'drops', 0, y, density=18, size=0.4, tone=0.7, hiss=0)
l1 = wired('resonators', 'leaves', 1, y, d1, tuning='odd', cutoff=1500, ring=0.05, soft=0.4, spread=0.9, level=1, track=0)
d2 = new('crackle', 'big_drops', 0, y + 1, density=3, size=1.5, tone=0.4, hiss=0)
l2 = wired('resonators', 'hollow_log', 1, y + 1, d2, tuning='fifths', cutoff=330, ring=0.12, spread=0.5, level=1.4, track=0)
u = new('random_gates', 'storm_moment', 0, y + 2, rate=0.02, length=1, even=0.4)
e = wired('segments', 'thunder_roll', 1, y + 2, u, points='0:0 0.3:0.7 1:0.4 2:1 4:0.5 9:0')
w = new('smooth_noise', 'rumbling', 1, y + 3, speed=5, character=0.6, both=0)
n = new('noise', 'sky_noise', 2, y + 3, kind='pink', wide=1)
f = wired('steep', 'far_away', 3, y + 3, n, kind='lowpass', cutoff=130)
th = wired('product', 'thunder', 4, y + 2, f, e, w)
m = wired('mixer', 'rain_mix', 5, y, l1, l2, th, g1=0.5, g2=0.5, g3=2)
group('rain', m, y, 0.45, 0.018, 0.0)
# --- the deep: something very large, singing
y = 48
u = new('random_gates', 'whale_moment', 0, y, rate=0.045, length=1, even=0.5)
e = wired('segments', 'whale_breath', 1, y, u, points='0:0 1.2:0.8 3:1 4.5:0.6 6.5:0')
c = wired('segments', 'whale_bend', 1, y + 1, u, points='0:0 1.5:0.45 3:0.3 4.5:0.75 6.5:0.1')
p = wired('add', 'whale_pitch', 2, y + 1, voices[0], c)
o = wired('fm', 'whale', 3, y, p, e, ratio=1, index=0.2, feedback=0.1, depth=1.2)
x = shaped('whale_sings', o, e, 4, y)
f = wired('onepole', 'whale_under_water', 5, y, x, cutoff=700)
group('deep', wired('tape_echo', 'whale_answers', 6, y, f, seconds=1.7, feedback=0.6, wow=0.6, dark=0.7, mix=0.5), y, 0.5, 0.025, 0.3)
# --- three rooms: near, a cathedral, and one without walls
near = wired('mixer', 'near', 13, 8, groups['earth'], groups['piano'], groups['rain'], groups['wind'], groups['sea'], g1=0.6, g2=0.45, g3=0.5, g4=0.7, g5=0.8)
hall = wired('mixer', 'far', 13, 19, groups['pads'], groups['choir'], groups['strings'], groups['flute'], groups['deep'], groups['piano'], g1=0.5, g2=0.5, g3=0.5, g4=0.35, g5=0.5, g6=0.25)
sky = wired('mixer', 'above', 13, 30, groups['bells'], groups['stars'], groups['clouds'], groups['flute'], groups['choir'], g1=0.6, g2=0.35, g3=0.6, g4=0.15, g5=0.15)
r1 = wired('plate', 'room', 14, 8, near, before=12, seconds=2.2, size=1, soft=0.6, mix=0.15)
r2 = wired('reverb', 'cathedral', 14, 19, hall, seconds=9, size=1.7, damp=0.5, mix=0.5)
r3 = wired('shimmer', 'no_walls', 14, 30, sky, seconds=11, shimmer=0.3, soft=0.55, mix=0.5)
m = wired('mixer', 'whole_night', 15, 19, r1, r2, r3, g1=0.8, g2=0.8, g3=0.8)
c = wired('dc_block', 'clean', 16, 19, m, cutoff=20)
t = wired('peak_eq', 'warm', 17, 19, c, kind='high-shelf', cutoff=5000, gain=-3)
l = wired('limiter', 'ceiling', 18, 19, t, ceiling=-1)
wired('output', 'out', 19, 19, l, level=0.9)
