# Avalanche: solid objects that fall, bounce and pile up. Press 'reset' on 'world' to drop them again.
r = op('/')
r.create('physics_world', 'world', x=0, y=0, floor_y=-1.6, floor_bounce=0.3)
mats = [('lime', 0.62, 0.86, 0.16), ('blue', 0.35, 0.52, 0.97), ('violet', 0.62, 0.45, 0.95), ('white', 0.85, 0.86, 0.9)]
for i, (n, a, b, c) in enumerate(mats):
    r.create('pbr', n, x=i * 160, y=600, colorr=a, colorg=b, colorb=c, rough=0.35, rim=0.3)
for i in range(60):
    kind = 'ball' if i % 3 == 0 else 'box'
    g = r.create('geometry_body', 'geometry_body' + str(i + 1), x=(i % 10) * 150, y=750 + (i // 10) * 120, shape=kind, material=mats[i % 4][0], bounce=0.45)
    g.par.tx = math.sin(i * 2.4) * 1.1
    g.par.tz = math.cos(i * 2.4) * 0.9
    g.par.ty = 2 + i * 0.32
    g.par.rx = i * 37 % 90
    g.par.rz = i * 53 % 90
    if kind == 'box':
        g.create('box', 'body', sizex=0.55, sizey=0.55, sizez=0.55)
    else:
        g.create('sphere', 'body', radx=0.32, rady=0.32, radz=0.32)
f = r.create('geometry', 'geometry_floor', x=200, y=0, ty=-1.6, material='ground')
f.create('grid', 'floor', sizex=10, sizey=10, plane='xz')
f.par.scale = 4
r.create('pbr', 'ground', x=640, y=600, colorr=0.09, colorg=0.1, colorb=0.18, rough=0.5)
r.create('light', 'light1', x=400, y=0, kind='spot', tx=4, ty=8, tz=5, lookat='middle', shadow=1, dimmer=1.6, cone=50)
r.create('light', 'light2', x=600, y=0, tx=-5, ty=3, tz=2, colorr=0.4, colorg=0.5, colorb=1, dimmer=0.7)
r.create('null_object', 'middle', x=800, y=0, ty=-0.3)
k = r.create('camera', 'camera1', x=1000, y=0, lookat='middle', fov=42)
k.par.tx.expr = 'math.sin(absTime.seconds * 0.4 + 0.4) * 7'
k.par.tz.expr = 'math.cos(absTime.seconds * 0.4 + 0.4) * 7'
k.par.ty = 1.8
v = r.create('render', 'picture', x=1200, y=0, bgr=0.05, bgg=0.055, bgb=0.11, bga=1, fogcolorr=0.05, fogcolorg=0.055, fogcolorb=0.11, fog=0.05)
b = r.create('bloom', 'avalanche', x=1400, y=0, strength=0.25, threshold=0.75)
b.connect(v)
b.display = 1
