# Puts a person in front of a moving background, first with a sample photo. For yourself: turn on 'webcam' and set 'source' to 1.
# Nothing is recorded or sent. examples/cutout.petd is the same as a project.
# 'method' 0 finds people by itself. 'method' 1 compares with the empty room: press 'learn', step out of the picture for a few seconds,
# and step back in. That one also keeps things you hold. 'new_background' can be any image.
r = op('/')
r.create('movie_in', 'photo', x=-220, y=0, file='../assets/models/test_person.jpg')
r.create('camera_in', 'webcam', x=-220, y=160)
s = r.create('switch_image', 'source', x=0, y=0, index=0)
s.connect(op('photo'), 0)
s.connect(op('webcam'), 1)
b = r.create('button', 'learn', x=0, y=160, label='Learn background')
p = r.create('person_cutout', 'people', x=220, y=0)
p.connect(s)
k = r.create('remove_background', 'anything', x=220, y=160)
k.connect(s)
k.par.learn.expr = "op('learn')['value']"
m = r.create('switch_image', 'method', x=440, y=0, index=0)
m.connect(p, 0)
m.connect(k, 1)
n = r.create('noise_image', 'clouds', x=220, y=320, speed=0.2, period=0.6)
c = r.create('ramp', 'colours', x=220, y=460, resw=256, resh=8)
l = r.create('lookup', 'new_background', x=440, y=320)
l.connect(n, 0)
l.connect(c, 1)
o = r.create('composite', 'cut_final', x=660, y=100)
o.connect(m, 0)
o.connect(l, 1)
o.display = 1
