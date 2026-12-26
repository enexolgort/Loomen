# 3D spectrogram: sound becomes a landscape. Low notes left, high notes right, and time runs away from you.
r = op('/')
# 1. Sound. For the music your computer plays: turn on 'live', then set 'choose' to 1.
r.create('audio_file_in', 'music', x=0, y=0, file='atlas/loop.flac')
r.create('sound_in', 'live', x=0, y=150, on=0)
w = r.create('switch_signal', 'choose', x=200, y=0, index=0)
w.connect(op('music'), 0)
w.connect(op('live'), 1)
# 2. How loud each note range is, right now.
s = r.create('spectrum', 'notes', x=400, y=0, bands=96, smooth=0.6, gain=4)
s.connect(w)
i = r.create('signal_to_image', 'now', x=600, y=0)
i.connect(s)
# 3. Memory: every frame the picture moves up one line and the newest sound is written at the bottom.
f = r.create('feedback', 'last_frame', x=600, y=150, target='history')
h = r.create('shader', 'history', x=800, y=0, res='custom', resw=96, resh=180, format='32-bit')
h.connect(i, 0)
h.connect(f, 1)
h.text = """fn image(uv: vec2f) -> vec4f {
  let line = 1.0 / u.res.y;
  if (uv.y < line) {
    let v = t0(vec2f(uv.x, 0.25)).r * exp(uv.x * 3.4);
    return vec4f(vec3f(1.0 - exp(-v * 1.6)), 1.0);
  }
  return vec4f(t1(uv - vec2f(0.0, line)).rgb, 1.0);
}
"""
z = r.create('constant_image', 'silence', x=400, y=150, colorr=0, colorg=0, colorb=0, res='custom', resw=96, resh=180)
f.connect(z)
# 4. Colour: quiet is dark blue, loud is lime.
c = r.create('ramp', 'colours', x=800, y=150, ar=0.03, ag=0.04, ab=0.12, br=0.42, bg=0.36, bb=0.95, cr=0.78, cg=1, cb=0.3, middle=0.3)
p = r.create('lookup', 'paint', x=1000, y=0)
p.connect(h, 0)
p.connect(c, 1)
# 5. Brightness becomes height.
g = r.create('geometry', 'landscape', x=1200, y=0, material='surface')
q = g.create('select_image', 'picture', x=0, y=0, op='/paint')
m = g.create('image_to_mesh', 'hills', x=200, y=0, cols=96, rows=180, width=4, height=1.1)
m.connect(q)
m.display = 1
r.create('pbr', 'surface', x=1200, y=150, colorr=1, colorg=1, colorb=1, rough=0.45, rim=0.3)
r.create('light', 'light1', x=1200, y=300, tx=-3, ty=5, tz=1, dimmer=1.1)
r.create('null_object', 'middle', x=1000, y=300, ty=0.1)
k = r.create('camera', 'camera1', x=1400, y=300, lookat='middle', fov=45, ty=2.7)
k.par.tx.expr = 'math.sin(absTime.seconds * 0.3) * 1.6'
k.par.tz = 5.2
v = r.create('render', 'picture', x=1400, y=0, geometry='landscape', bgr=0.03, bgg=0.035, bgb=0.08, bga=1)
b = r.create('bloom', 'spectrogram', x=1600, y=0, strength=0.4, threshold=0.6)
b.connect(v)
b.display = 1
