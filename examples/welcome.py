# Flowing noise, recoloured, with a glow and a title.
r = op('/')
n = r.create('noise_image', 'clouds', x=0, y=0, period=0.45, octaves=4, speed=0.15, exponent=1.3)
w = r.create('noise_image', 'warp', x=0, y=150, mono=0, period=0.7, speed=0.08)
d = r.create('displace', 'flow', x=200, y=40, wx=0.35, wy=0.35, extend='mirror')
d.connect(n, 0); d.connect(w, 1)
g = r.create('ramp', 'palette', x=200, y=190, resw=256, resh=8, ar=0.03, ag=0.05, ab=0.12, br=0.12, bg=0.42, bb=0.5, cr=0.98, cg=0.72, cb=0.5)
l = r.create('lookup', 'colour', x=400, y=60)
l.connect(d, 0); l.connect(g, 1)
b = r.create('bloom', 'glow', x=600, y=60, threshold=0.55, strength=0.7)
b.connect(l)
t = r.create('text_image', 'title', x=600, y=210, text='LoomenDesigner', size=130)
c = r.create('composite', 'final', x=800, y=110, operation='over')
c.connect(t, 0); c.connect(b, 1)
c.display = 1
t.par.offy.expr = "0.02 * sin(absTime.seconds)"
