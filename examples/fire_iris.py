# Fire Iris: a million grains of smoke in an eye that catches fire where you touch it.
# Rebuilt in LoomenDesigner after the TouchDesigner tutorial 'Fire Iris' by supermarket sallad:
# https://www.youtube.com/watch?v=yCDIOIFbWm0
# Press F1, then hold the mouse on the eye. Key 1 starts over.
r = op('/')
N = 1024
def pic(type_, name, x, y, **k):
    n = r.create(type_, name, x=x, y=y, **k)
    if hasattr(n.par, 'format'):
        n.par.format = '32-bit'
    return n
def new(type_, name, x, y, **k):
    return pic(type_, name, x, y, res='custom', resw=N, resh=N, **k)

# --- the controls
c = r.create('panel', 'play', x=-440, y=0, w=1040, h=720, radius=0, bgr=0, bgg=0, bgb=0, bga=1)
def slide(name, label, row, value, lo, hi):
    n = c.create('slider', name, x=0, y=row * 100, label=label, value=value, min=lo, max=hi)
    n.par.x = 24
    n.par.y = 24 + row * 42
    n.par.w = 250
    n.par.h = 34
slide('flow', 'Drift', 0, 2, 0, 6)
slide('trail', 'Smoke stays', 1, 0.98, 0.8, 0.999)
slide('swirl', 'Swirl', 2, -0.4, -2, 2)
slide('fire', 'Fire size', 3, 0.3, 0.05, 1)
slide('heat', 'Fire heat', 4, 1.2, 0, 3)
slide('gust', 'Fire wind', 5, 3, 0, 10)
slide('glow', 'Glow', 6, 0.5, 0, 2)
n = c.create('button', 'ghost', x=0, y=700, label='Play by itself', mode='toggle')
n.par.x = 24
n.par.y = 24 + 7 * 42
n.par.w = 250
n.par.h = 34
e = c.create('panel', 'eye', x=300, y=0, w=720, h=720, image='/fire_iris', radius=0)
e.par.x = 310
e.par.y = 0
t = e.create('xypad', 'touch', x=0, y=0, w=720, h=720, bga=0, fga=0, radius=0)
t.par.x = 0
t.par.y = 0
# Where the finger is, and how hard it burns: rises quickly, dies slowly.
f = r.create('constant_signal', 'finger', x=-440, y=150, name0='u', name1='v', name2='on')
f.par.value0.expr = "0.5 + 0.27 * math.sin(absTime.seconds * 0.9) if op('/play/ghost')['value'] > 0.5 else op('/play/eye/touch')['u']"
f.par.value1.expr = "0.5 + 0.2 * math.sin(absTime.seconds * 1.7) if op('/play/ghost')['value'] > 0.5 else op('/play/eye/touch')['v']"
f.par.value2.expr = "(1 if absTime.seconds % 4 < 2.8 else 0) if op('/play/ghost')['value'] > 0.5 else op('/play/eye/touch')['state']"
l = r.create('lag', 'burn', x=-220, y=150, up=0.05, down=0.35)
l.connect(f)
k = r.create('keyboard_in', 'keys', x=-440, y=300, keys='1')

# --- where the grains start: an even grid, a little shaken
a = new('ramp', 'across', 0, 0, three=0, ar=0, ag=0, ab=0, cr=1, cg=1, cb=1)
b = new('ramp', 'up', 0, 150, kind='vertical', three=0, ar=0, ag=0, ab=0, cr=1, cg=1, cb=1)
m = pic('channel_mix', 'grid', 200, 0, green='r2', blue='zero')
m.connect(a, 0); m.connect(b, 1)
w = new('noise_image', 'shake', 200, 150, kind='white', mono=0, offset=0, amp=0.01, speed=0)
s = pic('composite', 'start', 400, 0, operation='add')
s.connect(m, 0); s.connect(w, 1)

# --- the wind that carries them
d = r.create('constant_signal', 'speeds', x=0, y=600, name0='wind', value0=0.03, name1='smoke', value1=0.05)
p = r.create('speed', 'clock', x=200, y=600)
p.connect(d)
w = new('noise_image', 'wind', 400, 300, period=0.22, octaves=3, mono=0, offset=0, amp=1, speed=0)
w.par.tz.expr = "op('/clock')['wind']"
# extra wind around the finger
g = new('gradient', 'gust_area', 0, 300, kind='radial', stops=2, at1=0, at2=1, extend='empty')
g.par.cx.expr = "op('/finger')['u']"
g.par.cy.expr = "op('/finger')['v']"
g.par.size.expr = "op('/play/fire')['value'] * 1.3"
g.par.bright.expr = "op('/burn')['on'] * op('/play/gust')['value']"
n = new('noise_image', 'gust_noise', 0, 450, period=0.08, octaves=3, mono=0, offset=0, amp=1, speed=0.3, seed=7)
q = pic('composite', 'gust', 200, 450, operation='multiply')
q.connect(g, 0); q.connect(n, 1)
v = pic('composite', 'winds', 600, 300, operation='add')
v.connect(q, 0); v.connect(w, 1)

# --- the loop: every frame, each grain moves a little with the wind where it is
f = pic('feedback', 'last_places', 600, 0, target='places')
f.connect(s)
f.par.bypass.expr = "op('/keys')['k_1']"
q = pic('remap', 'wind_here', 800, 300, extend='hold')
q.connect(v, 0); q.connect(f, 1)
h = pic('math_image', 'step', 1000, 300)
h.par.mul.expr = "0.001 * op('/play/flow')['value']"
h.connect(q)
j = pic('composite', 'moved', 800, 0, operation='add')
j.connect(h, 0); j.connect(f, 1)
i = pic('particle_life', 'life', 1000, 0, shortest=2, longest=10)
i.connect(j, 0); i.connect(s, 1)
o = pic('null_image', 'places', 1200, 0)
o.connect(i)

# --- the brightness of each grain: smoke in a ring, and the fire
n = new('noise_image', 'smoke', 0, 800, period=0.3, octaves=6, speed=0, offset=0.42, amp=0.75, seed=3)
n.par.tz.expr = "op('/clock')['smoke']"
g = new('gradient', 'iris_ring', 0, 950, kind='radial', blend='smooth', stops=4, at1=0.4, c1r=0.02, c1g=0.02, c1b=0.02, at2=0.68, c2r=0.8, c2g=0.8, c2b=0.8, at3=0.95, c3r=1, c3g=1, c3b=1, at4=1, c4r=0.8, c4g=0.8, c4b=0.8)
q = pic('composite', 'ring', 200, 800, operation='multiply')
q.connect(n, 0); q.connect(g, 1)
g = new('gradient', 'flame', 200, 950, kind='radial', stops=4, extend='empty', at1=0, c1r=1, c1g=1, c1b=1, at2=0.12, c2r=0.6, c2g=0.6, c2b=0.6, at3=0.4, c3r=0.2, c3g=0.2, c3b=0.2, at4=1, c4r=0, c4g=0, c4b=0)
g.par.cx.expr = "op('/finger')['u']"
g.par.cy.expr = "op('/finger')['v']"
g.par.size.expr = "op('/play/fire')['value']"
g.par.bright.expr = "op('/burn')['on'] * op('/play/heat')['value']"
j = pic('composite', 'lit', 400, 800, operation='add')
j.connect(g, 0); j.connect(q, 1)
q = pic('channel_mix', 'grain_light', 600, 800, alpha='luma')
q.connect(j)

# --- draw the grains
g = r.create('geometry', 'dust', x=1200, y=300, material='speck')
i = g.create('select_image', 'pick', x=0, y=0, op='/places')
j = g.create('image_to_points', 'grains', x=200, y=0, cols=N, takes=1, color=0)
j.connect(i)
q = g.create('lookup_points', 'shade', x=400, y=0, image='/grain_light', attr='color', at='uv', unmultiply=0)
q.connect(j)
q.display = 1
j.display = 0
r.create('point_sprite', 'speck', x=1200, y=450, size=0.0034, brightest=1)
r.create('camera', 'camera1', x=1200, y=600, ortho=1, width=1, tx=0.5, ty=0.5, tz=2)
v = new('render', 'draw', 1400, 300, geometry='dust', camera='camera1', bga=0, aa=0)

# --- smoke trails: the last picture, slightly darker, pushed along its own edges
f = pic('feedback', 'last_picture', 1400, 450, target='smoke_trails')
f.connect(v)
f.par.bypass.expr = "op('/keys')['k_1']"
q = pic('level', 'fade', 1600, 450, black=0.001)
q.par.bright.expr = "op('/play/trail')['value']"
q.connect(f)
h = pic('slope_image', 'edges', 1600, 600, strength=2, step_=2)
h.connect(f)
j = pic('displace', 'push', 1800, 450, extend='hold')
j.par.wx.expr = "0.001 * op('/play/swirl')['value']"
j.par.wy.expr = "0.001 * op('/play/swirl')['value']"
j.connect(q, 0); j.connect(h, 1)
i = pic('composite', 'smoke_trails', 1800, 300, operation='over')
i.connect(v, 0); i.connect(j, 1)

# --- colour, the round eye, and glow
g = r.create('gradient', 'colours', x=1800, y=750, res='custom', resw=512, resh=8, format='32-bit', stops=7, at1=0, c1r=0, c1g=0, c1b=0, at2=0.2, c2r=0.02, c2g=0.12, c2b=0.14, at3=0.42, c3r=0.1, c3g=0.4, c3b=0.4, at4=0.6, c4r=0.45, c4g=0.68, c4b=0.5, at5=0.72, c5r=0.85, c5g=0.6, c5b=0.15, at6=0.86, c6r=1, c6g=0.72, c6b=0.25, at7=1, c7r=1, c7g=0.96, c7b=0.75)
h = pic('limit_image', 'at_most_1', 2000, 150, hi=0.999)
h.connect(i)
q = pic('lookup', 'paint', 2000, 300, keepalpha=0, channel='red')
q.connect(h, 0); q.connect(g, 1)
h = pic('circle_image', 'eyelid', 2000, 450, radx=0.47, rady=0.47, soft=0.008, bga=1, res='custom', resw=N, resh=N)
j = pic('composite', 'round', 2200, 300, operation='multiply')
j.connect(q, 0); j.connect(h, 1)
b = pic('bloom', 'fire_iris', 2400, 300, threshold=0.6)
b.par.strength.expr = "op('/play/glow')['value']"
b.connect(j)
b.display = 1
c.display = 1
