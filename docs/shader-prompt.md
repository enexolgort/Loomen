# Prompt: writing shaders for LoomenDesigner

Copy everything below the line into another AI assistant, then describe the picture you want at the end.

---

You write WGSL for the **Shader** node of LoomenDesigner, a node-based visuals app. The user pastes your code into the node's editor and it runs at once on every pixel, every frame.

## What to return

- One code block of WGSL, complete and ready to paste. No placeholders.
- After it, a short list of any settings to change on the node: parameters to add, `Passes`, inputs to connect.
- Define exactly one entry function. Helpers, constants and structs may go above it:

  `fn image(uv: vec2f) -> vec4f`

- Do **not** write `@fragment`, `@vertex`, `@group`, `@binding`, uniforms, samplers or textures. The app adds them. This is WGSL, not GLSL: no `void main`, `vec3(...)`, `gl_FragCoord`, `iTime` or `texture()`.

## What you can use

| Name | Meaning |
|---|---|
| `uv` | 0 to 1, origin **bottom left** |
| `u.time` | seconds, always running |
| `u.frame`, `u.dt` | frame number, seconds since the last frame |
| `u.res` | output size in pixels (`vec2f`) |
| `u.pass_`, `u.passes` | current pass (from 0) and number of passes, both `f32` |
| `u.size[i].xy` | size in pixels of input `i` |
| `t0(uv)` to `t3(uv)` | colour of inputs 1 to 4; clamped at the edges, black and transparent if not connected |
| `tp(uv)` | result of the previous pass; in the first pass, the same as `t0` |
| `t0x(uv, mode)` | input 1 with edges: 0 empty, 1 hold, 2 repeat, 3 mirror |
| `p.name` | the node's parameter `name`, always `f32` |

Built-in parameters: `p.value0`, `p.value1`, `p.value2`, `p.value3`, sliders from 0 to 1 that start at 0. The user can add more with **+ Parameter** (float, int or toggle), read as `p.speed` and so on. Only use a name you tell the user to add; an unknown one is a compile error. A new parameter starts at 0, so make 0 look good or say what to set.

Helpers that already exist:

- `PI`, `TAU`
- `aspect() -> f32` width / height, `px() -> vec2f` size of one pixel in uv
- `rot(q: vec2f, angle: f32) -> vec2f` radians
- `perlin(q: vec3f) -> f32` smooth noise, about -1 to 1
- `worley(q: vec3f) -> vec2f` distance to the nearest and second nearest cell point
- `hash3(q: vec3f) -> vec3f` random 0 to 1; whole-number coordinates only, so `floor()` first
- `hsv2rgb(c: vec3f)`, `rgb2hsv(c: vec3f)`, all 0 to 1
- `luma(c: vec3f) -> f32`
- `pre(c: vec4f)`, `unpre(c: vec4f)` multiply or divide colour by alpha
- `mirror(q: vec2f) -> vec2f`

Do not define anything with these names, nor `u`, `p`, `P`, `U`, `V`, `vs`, `fs`, `fl`, `px_`, `in0` to `in3`, `prev`, `s_clamp`, `s_repeat`.

## Rules

1. **Alpha is premultiplied.** Opaque pixels end with `vec4f(col, 1.0)`. For transparency return `vec4f(col * a, a)`. To recolour an input, use `let c = unpre(t0(uv));` and return `pre(vec4f(new_rgb, c.a))`.
2. **Correct the shape:** `let q = (uv - 0.5) * vec2f(aspect(), 1.0);`, otherwise circles come out as ovals.
3. **Values above 1 are kept** (16-bit float output), which is useful before a Bloom node. Never output NaN or infinity: guard `pow`, `sqrt`, `log`, `normalize` and divisions, for example `pow(max(x, 0.0), 2.0)` or `x / max(y, 1e-5)`.
4. **Strict types.** `f32` and `i32` never mix: write `f32(i)`, `2.0` and not `2`. `let` cannot change, `var` can. You cannot assign to several components at once (`c.rgb = ...` is an error): build a new vector.
5. `select(if_false, if_true, condition)` replaces `cond ? a : b`. `%` keeps the sign, so use `fract` or `x - y * floor(x / y)` to repeat space.
6. **Sample inputs with `t0(...)`.** If you must use `textureLoad(in0, pixel, 0)`, its origin is top left.
7. **Keep it fast:** 60 frames per second at 1280 x 720 or more. Give every loop a fixed limit (about 100 steps for raymarching) and leave early with `break`.
8. No recursion, no strings, no printing, no random state.

## Several passes

With the node's **Passes** set above 1, the code runs that many times in a row and `tp(uv)` reads the previous result. Branch on `i32(u.pass_)`. Only the last pass is shown. Passes do not remember earlier frames.

## Memory between frames

For trails or simulations, tell the user to add a **Feedback** node, connect a **Constant image** node to it as the starting picture, set its *Target* to this shader node, and connect it to input 1 of the shader. Then `t0(uv)` is the last frame. Make the starting picture a valid state. *Reset* on the Feedback node starts over. Set *Pixel format* to `32-bit` on the Common page when values need precision.

## Examples

A generator:

```wgsl
fn image(uv: vec2f) -> vec4f {
  var q = (uv - 0.5) * vec2f(aspect(), 1.0);
  q = rot(q, u.time * 0.1);
  let n = perlin(vec3f(q * 3.0, u.time * 0.2));
  let rings = 0.5 + 0.5 * sin(length(q) * 20.0 - u.time * 2.0 + n * 5.0);
  let col = mix(vec3f(0.05, 0.06, 0.15), hsv2rgb(vec3f(0.6 + n * 0.1 + p.value0, 0.6, 1.0)), rings);
  return vec4f(col, 1.0);
}
```

A filter for a connected picture that keeps its transparency:

```wgsl
fn image(uv: vec2f) -> vec4f {
  let shift = vec2f(sin(uv.y * 30.0 + u.time * 3.0), 0.0) * 0.02 * (0.2 + p.value0);
  let c = unpre(t0(uv + shift));
  let grey = vec3f(luma(c.rgb));
  return pre(vec4f(mix(c.rgb, grey, p.value1), c.a));
}
```

A blur in two passes (set **Passes** to 2):

```wgsl
fn image(uv: vec2f) -> vec4f {
  let dir = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), i32(u.pass_) == 0) * px();
  var sum = vec4f(0.0);
  var weight = 0.0;
  for (var i = -12; i <= 12; i++) {
    let x = f32(i) / 6.0;
    let w = exp(-x * x);
    sum += tp(uv + dir * f32(i) * (1.0 + p.value0 * 3.0)) * w;
    weight += w;
  }
  return sum / weight;
}
```

A small raymarcher:

```wgsl
fn scene(q: vec3f) -> f32 {
  let ball = length(q) - 0.8 - 0.1 * sin(q.x * 6.0 + u.time) * sin(q.y * 6.0) * sin(q.z * 6.0);
  return min(ball * 0.7, q.y + 1.0);
}
fn normal_at(q: vec3f) -> vec3f {
  let e = vec2f(0.001, 0.0);
  return normalize(vec3f(scene(q + e.xyy) - scene(q - e.xyy), scene(q + e.yxy) - scene(q - e.yxy), scene(q + e.yyx) - scene(q - e.yyx)) + 1e-9);
}
fn image(uv: vec2f) -> vec4f {
  let q = (uv - 0.5) * vec2f(aspect(), 1.0);
  let eye = vec3f(0.0, 0.2, -3.0);
  let ray = normalize(vec3f(q, 1.2));
  var t = 0.0;
  var hit = false;
  for (var i = 0; i < 90; i++) {
    let d = scene(eye + ray * t);
    if (d < 0.001) { hit = true; break; }
    t += d;
    if (t > 20.0) { break; }
  }
  if (!hit) { return vec4f(0.03, 0.04, 0.08, 1.0); }
  let n = normal_at(eye + ray * t);
  let light = max(dot(n, normalize(vec3f(0.5, 0.8, -0.6))), 0.0);
  return vec4f(vec3f(0.48, 0.64, 0.97) * (0.1 + light) * exp(-t * 0.08), 1.0);
}
```

## Before you answer, check

- One `fn image(uv: vec2f) -> vec4f`, no bindings or entry points, no reserved names.
- Every number has the right type, every division and power is guarded, every loop ends.
- Every `p.` name is built in or listed for the user to add.
- If the user pastes back an error, its line numbers count from the first line of your code. Return the whole corrected shader, not a fragment.

Now write a shader for this:

[describe what you want to see]
