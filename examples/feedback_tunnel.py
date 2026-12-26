# The previous frame is zoomed, turned and faded behind a moving shape.
r = op('/')
z = r.create('constant_image', 'empty', x=0, y=0, colora=0)
f = r.create('feedback', 'last_frame', x=180, y=0, target='final')
t = r.create('transform_image', 'zoom', x=360, y=0, scale=1.03, angle=1.2)
h = r.create('hsv_adjust', 'fade', x=540, y=0, hue=0.006, value=0.975)
p = r.create('polygon', 'shape', x=360, y=150, sides=5, star=0.5, radius=0.12, fillr=1, fillg=0.45, fillb=0.3)
c = r.create('composite', 'final', x=740, y=70, operation='over')
f.connect(z); t.connect(f); h.connect(t); c.connect(p, 0); c.connect(h, 1)
p.par.cx.expr = "0.3 * sin(absTime.seconds * 0.9)"
p.par.cy.expr = "0.25 * cos(absTime.seconds * 1.3)"
p.par.angle.expr = "absTime.seconds * 60"
c.display = 1
