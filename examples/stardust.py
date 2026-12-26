# Stardust: 130,000 points fly together into a picture and drift apart again.
r = op('/')
p = r.create('movie_in', 'picture', x=0, y=0, file='atlas/picture.png')
i = r.create('image_to_points', 'logo', x=200, y=0, cols=360, width=2.6, depth=0.25)
i.connect(p)
s = r.create('sphere_points', 'cloud', x=200, y=150, count=129600, kind='volume', radx=5, rady=5, radz=5)
n = r.create('noise_points', 'swirl', x=400, y=150, amp=1.4, period=1.6, speed=0.4, kind='swirl')
n.connect(s)
b = r.create('blend_points', 'gather', x=600, y=50, stagger=1.2)
b.connect(n, 0)
b.connect(i, 1)
b.par.blend.expr = '0.5 - 0.5 * math.cos(min(absTime.seconds, 1e9) * 0.9)'
g = r.create('geometry', 'geometry1', x=0, y=300, material='spark')
f = g.create('select_points', 'points', op='/gather')
f.display = 1
g.par.ry.expr = '12 * math.sin(absTime.seconds * 0.6)'
r.create('point_sprite', 'spark', x=200, y=300, size=0.013, additive=1, colorr=0.7, colorg=0.7, colorb=0.7)
r.create('camera', 'camera1', x=400, y=300, tz=4.2)
v = r.create('render', 'render1', x=600, y=300, bgr=0.02, bgg=0.022, bgb=0.05, bga=1)
o = r.create('bloom', 'stardust', x=800, y=300, strength=0.7, threshold=0.45, size=14)
o.connect(v)
o.display = 1
