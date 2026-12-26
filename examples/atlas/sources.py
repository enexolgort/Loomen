# Things to feed the operators of an atlas page.
r = op('/')
n = r.create('noise_image', 'clouds', x=-1500, y=0, speed=0.15)
c = r.create('ramp', 'slope', x=-1500, y=140)
k = r.create('lookup', 'picture', x=-1320, y=0)
k.connect(n, 0)
k.connect(c, 1)
r.create('circle_image', 'shapes', x=-1500, y=280)
r.create('lfo', 'waves', x=-1140, y=0, freq=0.5, chans=3, spread=0.33)
r.create('noise_signal', 'steps', x=-1140, y=140, speed=0.6)
r.create('torus', 'solid', x=-960, y=0, thick=0.4, cols=32, rows=16)
r.create('box', 'small', x=-960, y=140)
r.create('sphere_points', 'dots', x=-780, y=0, count=4000)
r.create('grid_points', 'few', x=-780, y=140, cols=12, rows=12)
t = r.create('table', 'cells', x=-600, y=0)
t.text = """name,value,colour
circle,1,red
square,4,green
star,5,blue
"""
w = r.create('text', 'words', x=-600, y=140)
w.text = "Wire it. Watch it. Change it."
r.create('phong', 'paint', x=-420, y=0, colorr=0.48, colorg=0.64, colorb=0.97)
r.create('audio_osc', 'tone', x=-1140, y=280)
r.create('camera', 'camera1', x=-420, y=140, tz=5)
r.create('light', 'light1', x=-420, y=280)
g = r.create('geometry', 'model', x=-240, y=0, material='paint')
g.create('torus', 'ring')
r.create('render', 'scene', x=-240, y=140, geometry='model')
p = r.create('panel', 'controls', x=-240, y=280)
p.create('slider', 'amount', value=0.6)
r.create('movie_in', 'film', x=-1500, y=420, file='picture.png')
j = r.create('text', 'json', x=-600, y=280)
j.text = '{"name": "circle", "size": 3, "colours": ["red", "blue"]}'
m = r.create('text', 'xml', x=-600, y=420)
m.text = '<shapes><shape name="circle" size="3"/><shape name="square" size="5"/></shapes>'
r.create('file_in', 'spiral', x=-420, y=420, file='spiral.csv')
b = r.create('blob_track', 'blobs', x=-1320, y=280)
b.connect(op('/shapes'))
r.create('line', 'stick', x=-960, y=280)
r.create('grid', 'sheet', x=-960, y=420)
