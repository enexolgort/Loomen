# A swarm of points living on the graphics card, orbiting a glowing ring.
# Select 'swarm' and raise 'Births per second' or 'Most particles': a million is fine on a good card.
r = op('/')
g = r.create('geometry', 'cloud', x=0, y=0, material='dots')
g.create('torus_points', 'ring', x=0, y=0, count=20000, kind='surface', radius=1.1, tube=0.12)
s = g.create('particles_points', 'swarm', x=200, y=0, birth=40000, life=5, most=200000, spread=0.15, vy=0, turb=1.6, tperiod=0.6, drag=0.8, swirl=1.2, pull=0.9, along=0.25)
s.par.sizex = 0
s.par.sizey = 0
s.par.sizez = 0
s.par.shrink = 0.7
s.connect(op('cloud/ring'))
c = g.create('color_points', 'tint', x=400, y=0, mode='rainbow', by='vel', lo=0, hi=1.6, hue=0.52, range=0.42, saturation=0.65)
c.connect(s)
op('cloud/ring').display = 0
c.display = 1
r.create('point_sprite', 'dots', x=200, y=0, size=0.014, additive=1, colorr=0.35, colorg=0.35, colorb=0.35)
k = r.create('camera', 'camera1', x=0, y=-150, lookat='cloud')
k.par.tx.expr = 'math.sin(absTime.seconds * 0.15) * 4.2'
k.par.tz.expr = 'math.cos(absTime.seconds * 0.15) * 4.2'
k.par.ty = 1.6
v = r.create('render', 'picture', x=440, y=0, geometry='cloud', camera='camera1')
b = r.create('bloom', 'glow', x=660, y=0, strength=0.5, threshold=0.5)
b.connect(v)
b.display = 1
