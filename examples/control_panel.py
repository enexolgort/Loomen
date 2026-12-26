# Open 'controls' in the viewer (select it, press P) and move the sliders.
r = op('/')
c = r.create('panel', 'controls', x=0, y=0, layout='column')
c.create('slider', 'hue', y=0, label='Hue', value=0.5)
c.create('slider', 'speed', y=100, label='Speed', value=0.2)
c.create('button', 'invert', y=200, label='Invert')
n = r.create('noise_image', 'pattern', x=240, y=0, kind='cells', period=0.25)
k = r.create('hsv_adjust', 'tint', x=440, y=0)
s = r.create('ramp', 'colours', x=240, y=150, resw=256, resh=8)
l = r.create('lookup', 'look', x=440, y=150)
l.connect(n, 0); l.connect(s, 1)
k.connect(l)
v = r.create('level', 'final', x=640, y=0)
v.connect(k)
n.par.speed.expr = "op('controls/speed')['value'] * 2"
k.par.hue.expr = "op('controls/hue')['value'] - 0.5"
v.par.invert.expr = "op('controls/invert')['value']"
v.display = 1
