# A shape animated by hand-drawn curves. Double-click 'motion' to edit them.
r = op('/')
k = r.create('keyframe', 'motion', x=0, y=0, extend='loop')
k.text = """# channel,seconds,value,interp
x,0,-0.35,smooth
x,2,0.35,smooth
x,4,-0.35,smooth
size,0,0.12,smooth
size,1,0.3,smooth
size,2,0.12,hold
size,3,0.22,linear
size,4,0.12,smooth
"""
z = r.create('constant_image', 'empty', x=0, y=150, colora=0)
f = r.create('feedback', 'last_frame', x=200, y=150, target='final')
h = r.create('hsv_adjust', 'fade', x=400, y=150, hue=0.004, value=0.96)
g = r.create('polygon', 'star', x=200, y=0, sides=6, star=0.45, fillr=0.48, fillg=0.64, fillb=0.97)
c = r.create('composite', 'final', x=600, y=60, operation='over')
f.connect(z); h.connect(f); c.connect(g, 0); c.connect(h, 1)
g.par.cx.expr = "op('motion')['x']"
g.par.radius.expr = "op('motion')['size']"
c.display = 1
