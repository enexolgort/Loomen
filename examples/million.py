# A million particles, born on a ring and stirred by turbulence, all on the graphics card.
r = op('/')
g = r.create('geometry', 'cloud', x=0, y=0, material='dots')
g.create('torus_points', 'ring', x=0, y=0, count=60000, kind='surface', radius=1.2, tube=0.15)
s = g.create('particles_points', 'swarm', x=200, y=0, birth=260000, life=5, most=1000000, spread=0.2, vy=0, turb=2.2, tperiod=0.7, drag=0.8, swirl=1.6, pull=0.8, along=0.3)
s.par.sizex = 0
s.par.sizey = 0
s.par.sizez = 0
s.connect(op('cloud/ring'))
c = g.create('color_points', 'tint', x=400, y=0, mode='blend', by='vel', lo=0, hi=1.7, ar=0.3, ag=0.4, ab=1, br=0.75, bg=0.95, bb=0.25)
c.connect(s)
op('cloud/ring').display = 0
c.display = 1
r.create('point_sprite', 'dots', x=200, y=0, size=0.008, additive=1, colorr=0.11, colorg=0.11, colorb=0.11)
k = r.create('camera', 'camera1', x=0, y=-150, lookat='cloud')
k.par.tx.expr = 'math.sin(absTime.seconds * 0.35) * 4.4'
k.par.tz.expr = 'math.cos(absTime.seconds * 0.35) * 4.4'
k.par.ty.expr = '1.8 + 0.6 * math.sin(absTime.seconds * 0.4)'
v = r.create('render', 'picture', x=440, y=0, bgr=0.02, bgg=0.022, bgb=0.05, bga=1, geometry='cloud', camera='camera1')
b = r.create('bloom', 'million', x=660, y=0, strength=0.5, threshold=0.5)
b.connect(v)
b.display = 1
