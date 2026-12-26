# Clockwork: gears that mesh, lit by a studio made of colour gradients. Every tooth is geometry.
r = op('/')
n = r.create('noise_image', 'softboxes', x=0, y=300, period=0.35, octaves=1, speed=0.05, amp=1.6, offset=0.45, res='custom', resw=512, resh=256)
c = r.create('ramp', 'tint', x=0, y=450, ar=0.02, ag=0.03, ab=0.08, br=0.45, bg=0.5, bb=0.9, cr=1, cg=1, cb=0.95, middle=0.6)
s = r.create('lookup', 'studio', x=160, y=300)
s.connect(n, 0)
s.connect(c, 1)
r.create('light_environment', 'light_studio', x=320, y=300, image='studio', dimmer=0.55)
mats = [('lime', 0.6, 0.85, 0.12), ('steel', 0.6, 0.62, 0.72), ('blue', 0.25, 0.42, 0.95)]
for i, (n, a, b, c) in enumerate(mats):
    r.create('pbr', n, x=200 + i * 160, y=450, colorr=a, colorg=b, colorb=c, metal=0.55, rough=0.3)
# name, teeth, x, y, z, first angle, material. Radius follows the teeth, so neighbours fit.
wheels = [('big', 32, 0, 0, 0, 0, 'steel'), ('left', 16, -2.4, 0.0, 0, 11.25, 'lime'), ('top', 12, 1.05, 1.82, 0, 0, 'blue'), ('low', 20, 1.6, -2.03, 0, 4, 'lime'), ('far', 24, -1.4, 2.6, -0.5, 0, 'blue'), ('back', 40, 2.9, 0.9, -0.8, 0, 'steel')]
for i, (n, teeth, x, y, z, a, m) in enumerate(wheels):
    g = r.create('geometry', 'gear_' + n, x=i * 160, y=0, tx=x, ty=y, tz=z, material=m)
    g.create('gear', 'wheel', teeth=teeth, radius=teeth * 0.05, deep=0.16, depth=0.35, hole=teeth * 0.014)
    way = 1 if i in (0, 4, 5) else -1
    g.par.rz.expr = str(a) + ' + absTime.seconds * ' + str(way * 32 * 14 / teeth)
r.create('light', 'light1', x=400, y=300, tx=3, ty=5, tz=6, dimmer=0.55)
r.create('light', 'light2', x=500, y=300, tx=-5, ty=-2, tz=5, dimmer=0.35, colorr=0.6, colorg=0.7, colorb=1)
k = r.create('camera', 'camera1', x=600, y=300, lookat='middle', fov=42)
k.par.tx.expr = 'math.sin(absTime.seconds * 0.5) * 3.5'
k.par.ty.expr = '1 + math.sin(absTime.seconds * 0.33)'
k.par.tz = 6.5
r.create('null_object', 'middle', x=800, y=300)
v = r.create('render', 'picture', x=1000, y=0, geometry='gear_*', bgr=0.05, bgg=0.055, bgb=0.1, bga=1)
s = r.create('ssao', 'contact', x=1200, y=0, render='picture', radius=0.5)
s.connect(v)
b = r.create('bloom', 'clockwork', x=1400, y=0, strength=0.3, threshold=0.8)
b.connect(s)
b.display = 1
