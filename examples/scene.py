# A lit field of cubes: noise drives the height of every copy.
r = op('/')
g = r.create('geometry', 'geometry1', x=0, y=0, material='gloss', instances='waves')
g.create('box', 'cube', scale=0.17)
grid = r.create('grid', 'field', x=-440, y=150, plane='xz', sizex=5, sizey=5, cols=24, rows=24)
wob = r.create('noise_mesh', 'waves', x=-220, y=150, amp=0.9, period=1.4)
wob.connect(grid)
wob.display = 0
grid.display = 0
r.create('pbr', 'gloss', x=220, y=0, colorr=0.48, colorg=0.64, colorb=0.97, rough=0.35)
r.create('camera', 'camera1', x=0, y=-150, tx=3.2, ty=3.4, tz=5, lookat='geometry1')
r.create('light', 'light1', x=220, y=-150, kind='spot', tx=3, ty=6, tz=-2, dimmer=1.0, cone=75, shadow=1, lookat='geometry1')
r.create('light', 'light2', x=440, y=-150, kind='directional', dimmer=0.3, colorr=1, colorg=0.55, colorb=0.4, tx=-4, ty=2, tz=3, lookat='geometry1')
v = r.create('render', 'picture', x=460, y=0)
b = r.create('bloom', 'glow', x=660, y=0, strength=0.4, threshold=0.7)
b.connect(v)
b.display = 1
