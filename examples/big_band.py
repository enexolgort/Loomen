# Big band: 64 bars in a ring dance to a sound file. Put your own music in 'music', or replace it with a Sound in operator.
r = op('/')
r.create('audio_file_in', 'music', x=0, y=0, file='atlas/loop.flac')
s = r.create('spectrum', 'bands', x=200, y=0, bands=32, smooth=0.75, gain=3)
s.connect(op('music'))
l = r.create('music_levels', 'levels', x=200, y=150)
l.connect(op('music'))
g = r.create('geometry', 'geometry1', x=600, y=0, material='bars', instances='places')
g.create('box', 'bar', sizex=0.13, sizey=1, sizez=0.13, ty=0.5)
d = r.create('script_signal', 'places', x=400, y=0)
d.connect(s)
d.text = """def cook(me):
    v = op('bands')[0].vals
    n = 64
    out = {'tx': [], 'tz': [], 'ry': [], 'sy': [], 'r': [], 'g': [], 'b': []}
    for i in range(n):
        a = i / n * 2 * math.pi
        k = i if i < 32 else 63 - i
        h = min(2.4, v[k] * (1 + k * 0.12))
        out['tx'].append(math.sin(a) * 2)
        out['tz'].append(math.cos(a) * 2)
        out['ry'].append(a * 57.2958)
        out['sy'].append(0.06 + h)
        t = min(1, h / 1.4)
        out['r'].append(0.3 + 0.45 * t)
        out['g'].append(0.42 + 0.5 * t)
        out['b'].append(1 - 0.75 * t)
    return out
"""
r.create('pbr', 'bars', x=600, y=300, colorr=1, colorg=1, colorb=1, rough=0.35, rim=0.5)
q = r.create('geometry', 'geometry2', x=600, y=150, material='core', ty=0.75)
b = q.create('sphere', 'ball', kind='ico', level=5, radx=0.6, rady=0.6, radz=0.6)
w = q.create('noise_mesh', 'shake', period=0.6, speed=0.8)
w.connect(b)
b.display = 0
w.display = 1
w.par.amp.expr = "0.08 + 0.5 * op('/levels')['bass']"
r.create('pbr', 'core', x=760, y=300, colorr=0.72, colorg=0.5, colorb=0.97, metal=0.4, rough=0.25, rim=0.7)
r.create('light', 'light1', x=0, y=300, tx=3, ty=5, tz=4, dimmer=1.5)
r.create('light', 'light2', x=200, y=300, tx=-4, ty=2, tz=-3, colorr=0.5, colorg=0.6, colorb=1)
r.create('null_object', 'middle', x=400, y=300, ty=0.55)
k = r.create('camera', 'camera1', x=400, y=450, lookat='middle', fov=45)
k.par.tx.expr = 'math.sin(absTime.seconds * 0.5) * 5.4'
k.par.tz.expr = 'math.cos(absTime.seconds * 0.5) * 5.4'
k.par.ty = 2.7
v = r.create('render', 'picture', x=800, y=0, bgr=0.05, bgg=0.055, bgb=0.11, bga=1)
o = r.create('bloom', 'big_band', x=1000, y=0, strength=0.5, threshold=0.6)
o.connect(v)
o.display = 1
