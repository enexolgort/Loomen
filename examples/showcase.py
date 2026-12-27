# Showcase: a breathing sculpture in a ring of cubes, with trails, a colour backdrop, curves and live controls.
r = op('/')

# Controls. Select 'controls' and press P to open the sliders.
c = r.create('panel', 'controls', x=-70, y=-348, layout='column')
c.create('slider', 'glow', y=0, label='Glow', value=0.45)
c.create('slider', 'trails', y=100, label='Trails', value=0.7)
c.create('slider', 'cubes', y=200, label='Cube size', value=0.4)
c.create('slider', 'colour', y=300, label='Colour', value=0.5)
c.create('slider', 'music', y=350, label='Music', value=0.7)
c.create('button', 'mirror', y=400, label='Mirror', mode='toggle')

# Music. 'listen' hears everything this computer plays. Set it to an app (type spotify) or the microphone instead.
snd = r.create('sound_in', 'listen', x=220, y=-600, on=1)
lv0 = r.create('music_levels', 'levels', x=440, y=-600)
lv0.connect(snd)
mus = r.create('math_signal', 'music', x=660, y=-600)
mus.connect(lv0)
mus.par.mul.expr = "op('controls/music')['value']"

# Movement: hand-drawn curves, a slow orbit and a little noise.
k = r.create('keyframe', 'pulse', x=220, y=-420, extend='loop')
k.text = """# channel,seconds,value,interp
swell,0,0.12,smooth
swell,1,0.5,smooth
swell,1.6,0.25,smooth
swell,4,0.12,smooth
tilt,0,-20,smooth
tilt,2,20,smooth
tilt,4,-20,smooth
"""
r.create('lfo', 'orbit', x=440, y=-420, freq=0.05, chans=2, spread=0.25, amp=4.2)
w = r.create('noise_signal', 'wander', x=660, y=-420, speed=0.4, amp=0.6)
lg = r.create('lag', 'smooth', x=880, y=-420, up=0.5, down=0.5)
lg.connect(w)

# The sculpture.
g = r.create('geometry', 'geometry1', x=220, y=-210, material='metal')
s = g.create('sphere', 'ball', x=0, y=0, kind='ico', level=5, radx=1.1, rady=1.1, radz=1.1)
n = g.create('noise_mesh', 'wobble', x=200, y=0, period=0.7, speed=0.5)
n.connect(s)
s.display = 0
n.display = 1
n.par.amp.expr = "0.6 * op('/pulse')['swell'] + 0.7 * op('/music')['bass']"
g.par.rx.expr = "op('pulse')['tilt']"

# The ring: one cube for every point scattered on a torus.
t = r.create('torus', 'ring', x=0, y=-60, radius=2.3, thick=0.35)
p = r.create('scatter', 'spots', x=0, y=90, count=600)
p.connect(t)
t.display = 0
p.display = 0
h = r.create('geometry', 'geometry2', x=220, y=-60, material='neon', instances='spots')
h.create('box', 'cube')
h.op('cube').par.scale.expr = "0.04 + 0.16 * op('/controls/cubes')['value'] + 0.12 * op('/music')['mid']"
h.par.scale.expr = "1 + 0.16 * op('music')['beat']"
h.par.ry.expr = "absTime.seconds * 12"

r.create('pbr', 'metal', x=440, y=-210, colorr=0.75, colorg=0.8, colorb=1, metal=0.55, rough=0.3, rim=0.6)
neon = r.create('phong', 'neon', x=440, y=-60, colorr=0.73, colorg=0.6, colorb=0.97, rim=0.5)
for ch, amt in [('r', 0.9), ('g', 0.35), ('b', 0.8)]:
    neon.par['emit' + ch].expr = str(amt) + " * op('music')['high']"
cam = r.create('camera', 'camera1', x=660, y=-210, ty=1.8, lookat='geometry1')
cam.par.tx.expr = "op('orbit')[0]"
cam.par.tz.expr = "op('orbit')[1]"
cam.par.ty.expr = "1.8 + op('smooth')[0]"
r.create('light', 'light1', x=880, y=-210, kind='spot', tx=3, ty=5, tz=3, dimmer=0.9, cone=70, shadow=1, lookat='geometry1')
r.create('light', 'light2', x=880, y=-60, kind='directional', tx=-4, ty=1, tz=-2, dimmer=0.6, colorr=1, colorg=0.45, colorb=0.55, lookat='geometry1')

# Picture: render, then trails.
v = r.create('render', 'picture', x=660, y=90, bga=0)
z = r.create('constant_image', 'empty', x=220, y=240, colora=0)
f = r.create('feedback', 'last_frame', x=440, y=240, target='trails')
d = r.create('transform_image', 'drift', x=660, y=240, scale=1.015, angle=0.4)
a = r.create('hsv_adjust', 'fade', x=880, y=240, hue=0.004)
lv = r.create('level', 'dissolve', x=1100, y=330)
m = r.create('composite', 'trails', x=1100, y=140, operation='over')
f.connect(z); d.connect(f); a.connect(d); m.connect(v, 0); lv.connect(a); m.connect(lv, 1)
d.par.scale.expr = "1.012 + 0.03 * op('music')['bass']"
lv.par.opacity.expr = "0.6 + 0.36 * op('controls/trails')['value']"

# Backdrop: soft clouds through a palette.
b = r.create('noise_image', 'clouds', x=440, y=420, period=0.8, octaves=3, speed=0.08)
q = r.create('ramp', 'palette', x=440, y=570, resw=256, resh=8, ar=0.02, ag=0.02, ab=0.05, br=0.08, bg=0.09, bb=0.22, cr=0.3, cg=0.2, cb=0.45)
l = r.create('lookup', 'backdrop', x=660, y=420)
l.connect(b, 0); l.connect(q, 1)

# Put it together.
j = r.create('composite', 'layers', x=1320, y=240, operation='over')
j.connect(m, 0); j.connect(l, 1)
e = r.create('bloom', 'glow', x=1540, y=240, threshold=0.75)
e.connect(j)
e.par.strength.expr = "op('controls/glow')['value'] * 1.5 + 0.7 * op('music')['beat']"
y = r.create('kaleidoscope', 'mirror', x=1540, y=420, segments=6)
y.connect(e)
u = r.create('switch_image', 'choose', x=1760, y=300)
u.connect(e, 0); u.connect(y, 1)
u.par.index.expr = "op('controls/mirror')['value']"
x = r.create('hsv_adjust', 'tint', x=1980, y=300)
x.connect(u)
x.par.hue.expr = "op('controls/colour')['value'] - 0.5"
i = r.create('text_image', 'title', x=1980, y=120, text='LoomenDesigner', size=64, valign='bottom', offy=0.05, tracking=12)
o = r.create('composite', 'titled', x=2200, y=240, operation='over')
o.connect(i, 0); o.connect(x, 1)
last = r.create('grain', 'final', x=2420, y=240, amount=0.05, lines=0, vignette=0.4)
last.connect(o)
last.display = 1
