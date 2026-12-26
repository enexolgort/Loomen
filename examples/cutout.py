# Foreground cut-out: remembers the empty background, then keeps only what is new in front of it.
# Turn on 'webcam', step out of the picture, press 'learn', and step back in. 'new_background' can be any image.
r = op('/')
r.create('camera_in', 'webcam', x=0, y=0)
b = r.create('button', 'learn', x=0, y=160, label='Learn background')
r.create('constant_image', 'nothing', x=0, y=320, colora=0)
f = r.create('feedback', 'remembered', x=220, y=320, target='memory')
f.connect(op('nothing'))
m = r.create('shader', 'memory', x=440, y=160)
m.connect(op('webcam'), 0)
m.connect(f, 1)
m.par.value0.expr = "op('learn')['value']"
m.text = """// Keeps the last learned background. Value 0 is the Learn button.
fn image(uv: vec2f) -> vec4f {
  return select(t1(uv), vec4f(t0(uv).rgb, 1.0), p.value0 > 0.5);
}
"""
c = r.create('shader', 'cutout', x=660, y=0, passes=3, value0=0.12, value1=0.1, value2=0.3)
c.connect(op('webcam'), 0)
c.connect(m, 1)
c.text = """// Value 0: how different counts as foreground.  Value 1: edge softness.  Value 2: smoothing.
fn different(uv: vec2f) -> f32 {
  let a = t0(uv).rgb; let b = t1(uv).rgb;
  let la = dot(a, vec3f(0.3, 0.59, 0.11)); let lb = dot(b, vec3f(0.3, 0.59, 0.11));
  // Colour counts more than brightness, so soft shadows stay in the background.
  return length((a - la) - (b - lb)) * 1.6 + abs(la - lb) * 0.7;
}
fn image(uv: vec2f) -> vec4f {
  let pass_no = i32(u.pass_);
  if (pass_no == 0) { return vec4f(different(uv), 0.0, 0.0, 1.0); }
  let dir = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), pass_no == 1);
  var sum = 0.0; var weight = 0.0;
  for (var i = -8; i <= 8; i++) {
    let x = f32(i) / 8.0; let g = exp(-x * x * 3.0);
    sum += tp(uv + dir * x * p.value2 * 20.0 * px()).r * g; weight += g;
  }
  let d = sum / weight;
  if (pass_no == 1) { return vec4f(d, 0.0, 0.0, 1.0); }
  // Nothing learned yet: show the whole picture.
  let known = t1(uv).a;
  let k = mix(1.0, smoothstep(p.value0, p.value0 + p.value1 + 0.001, d), known);
  return vec4f(t0(uv).rgb * k, k);
}
"""
r.create('noise_image', 'new_background', x=660, y=200, speed=0.2)
o = r.create('composite', 'cut_final', x=880, y=60)
o.connect(c, 0)
o.connect(op('new_background'), 1)
o.display = 1
