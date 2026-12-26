# Select 'my_shader' and press E to edit the code while it runs.
r = op('/')
s = r.create('shader', 'my_shader', x=0, y=0)
s.addParameter('zoom')
s.par.zoom = 0.3
s.text = """// Domain-warped rings. Try changing the numbers.
fn image(uv: vec2f) -> vec4f {
  var q = (uv - 0.5) * vec2f(aspect(), 1.0) * (1.0 + p.zoom * 4.0);
  let w = vec2f(perlin(vec3f(q * 1.5, u.time * 0.2)), perlin(vec3f(q * 1.5 + 9.0, u.time * 0.2)));
  q += w * 0.8;
  let rings = 0.5 + 0.5 * sin(length(q) * 14.0 - u.time * 1.5);
  let base = mix(vec3f(0.04, 0.08, 0.16), vec3f(0.2, 0.7, 0.68), rings);
  return vec4f(base + vec3f(0.9, 0.45, 0.3) * pow(rings, 8.0), 1.0);
}
"""
g = r.create('grain', 'finish', x=220, y=0, amount=0.06, vignette=0.5)
g.connect(s)
g.display = 1
