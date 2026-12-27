# LoomenDesigner

![LoomenDesigner logo](assets/banner.png)

A real-time, node-based visual programming app written in Rust. You wire small operators together and watch every step update live. Images and 3D run on the GPU.

The workflow is inspired by tools like TouchDesigner. LoomenDesigner, called PetDesigner until version 0.11, is an independent project with its own code, design and file format, and it can't open `.toe` files.

## Status

Early (0.12), but usable: 553 operators in eight families.

| Family | What it carries |
|---|---|
| Image | GPU pictures: generators, filters, compositing, feedback, video, webcam, custom shaders, 3D renders |
| Signal | Channels of numbers and sound: LFOs, filters, triggers, timers, audio, MIDI, OSC |
| Mesh | 3D shapes: primitives, modifiers, text, metaballs, particles, cloth |
| Points | Millions of points on the GPU: generators, attributes, particles, neighbours, custom compute shaders |
| Data | Tables, text, JSON, files, web requests, UDP and event scripts |
| Material | Phong, physically based, toon, wireframe, custom shaders |
| Component | Containers, 3D objects, glTF files, physics, cameras, lights, on-screen controls, output windows |
| Grid | Modules of PetGrid, the modular synthesizer: oscillators, filters, envelopes, sequencers, echo and reverb |

React to music: add **Sound in**, turn on **Listen**, and wire it to **Music levels**. It hears everything the computer plays, one app (type part of its name, such as `spotify`), or the microphone. This needs PipeWire (`pw-record` and `pw-dump`). Sound is only measured live; nothing is recorded or sent.

Writing shaders with an AI assistant? Give it [docs/shader-prompt.md](docs/shader-prompt.md).

See every operator at work: open a page of the atlas, such as `examples/atlas/image.petd`. There is one page per family.

Cut yourself out of the background: wire **Camera in** to **Person cutout**. It finds people by itself, on your computer. **Remove background** compares with the empty room instead, so it also keeps things you hold. Try `examples/cutout.petd`. The person models are Google's MediaPipe Selfie Segmentation, Apache License 2.0; see [assets/models](assets/models/README.md).

Make sound: **File > New > Grid** opens PetGrid, a modular synthesizer that plays from the keys A to P or a MIDI keyboard. Every module shows its own wave, wires may go round in circles, and **Voices** sets how many notes sound at once. Open `examples/groove.petd` for drums, bass and a melody that never quite repeats. For sound and picture as one instrument, open `examples/resonance.petd`: the note in the air shapes a cube of grains. In a project of the kind **Both**, a PetGrid can drive pictures like any other signal, and **Outside** brings signals into it.

Turn sound into a landscape: open `examples/spectrogram.petd`. For your own music, turn on **Listen** in `live` and set **Index** in `choose` to 1.

Watch sand draw sound: open `examples/chladni_cube.petd`, where 262,000 grains gather in the quiet places of a box of sound, or `examples/chladni.petd` for the classic flat plate. Press F1 for the picture with its sliders. **Listen** in the cube follows the melody your computer plays.

Set an eye on fire: open `examples/fire_iris.petd`, press F1 and hold the mouse on the eye. A million grains of smoke, after the TouchDesigner tutorial [Fire Iris](https://www.youtube.com/watch?v=yCDIOIFbWm0) by supermarket sallad.

More demo scenes are in the Examples menu: ink, clockwork, avalanche, night drive, a million particles and a poster. The title font in `examples/fonts` is Oxanium, under the SIL Open Font License.

Known gaps:

- Not tried on real hardware yet: webcam, microphone, MIDI instruments (messages through the system's own MIDI loop work), sound output, joystick, DMX lights, serial devices.
- No NDI, Spout, Kinect, VST or multi-machine support.
- PetGrid makes its sound once per picture frame, so a played note can start up to a frame late, and more when the picture is slow.
- The script language is not full Python: no classes, generators, `with` or `match`, and it can't load Python packages.

## Run it

On NixOS or with Nix:

```sh
nix develop
cargo run --release
```

`nix build` makes a complete package with the `loomendesigner` command, menu entry and icon. The menu entry (`assets/loomendesigner.desktop`) only works once `loomendesigner` is on your PATH.

Elsewhere you need Rust 1.95 or newer, `pkg-config`, the ALSA development files, a Vulkan driver, and `ffmpeg` on your PATH for video and audio files.

```sh
loomendesigner project.petd              # open a project
loomendesigner --gpu low                 # integrated GPU (or high, or part of a name)
loomendesigner --list                    # every operator with a description
loomendesigner examples/showcase.petd                          # a 45-node demo that reacts to music
loomendesigner show.petd --render final out.png --frames 120   # render without a window
loomendesigner show.petd --render final out.mp4 --frames 600   # the same as a video
loomendesigner show.petd --shot ui.mp4 1920x1080 --frames 300  # film the editor
loomendesigner show.petd --render final out.mp4 --fps 30 --skip 60 --frames 300   # 30 fps, starting 60 frames in
loomendesigner --about noise_image                             # settings of one operator
```

The GPU in use is shown at the top right, in red if it is a software renderer.

## Getting around

| Action | How |
|---|---|
| Add an operator | Tab or double-click, then type a name |
| Pan | Two-finger swipe, hold Space and move, middle drag, or arrow keys |
| Zoom | Pinch, Ctrl + swipe, mouse wheel, or + and - |
| Show everything | F |
| Wire | Drag from one connector to another; click a wire to remove it |
| Snap nodes to the grid | Shift + Tab, or **Snap** at the bottom left. Hold Ctrl while dragging for the opposite |
| Edit a script, shader or animation curves | E |
| Use a slider, knob or button | drag it right on its node, or in the viewer (P) |
| Go into or out of a component | Enter / U |
| Full-screen output, with working controls if a panel's display flag is on | F1 |

Help > Shortcuts lists the rest.

## Expressions and scripts

Click a parameter's name to turn it into an expression. The language is a small Python dialect, not full Python: there are no classes, and the only modules are `math`, `random`, `json` and `time`.

```python
0.5 + 0.5 * sin(absTime.seconds)
op('lfo1')['chan1'] * 2
```

The console (F4) runs the same language and can build networks:

```python
n = op('/').create('noise_image', 'clouds', period=0.5)
op('/').create('blur').connect(n)
```

## Shader node

Add **Shader** and press E. Write `fn image(uv: vec2f) -> vec4f` in WGSL; it recompiles as you type and errors point at your line. Inputs are `t0(uv)` to `t3(uv)`, and parameters you add with **+ Parameter** appear as `p.name`.

## Themes

Pick one under **Theme**, or choose **Customize**. Tokyo Night is the default. See [docs/theming.md](docs/theming.md).

## Tests

`cargo test` needs a GPU and `ffmpeg`.

## Licence

Apache 2.0, see [LICENSE](LICENSE).
