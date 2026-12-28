# Loomen

![Loomen: LoomenDesigner for pictures, LoomenGrid for sound](assets/banner.png)

Loomen is a node-based app for making pictures and sound that run live, written in Rust. You wire small operators together, and every step shows you what it does. It has two halves that share one canvas:

| | For | Think of |
|---|---|---|
| **LoomenDesigner** | Pictures: images, 3D, points, shaders, live video, data | tools like TouchDesigner |
| **LoomenGrid** | Sound: a modular synthesizer | tools like Bitwig's Grid |

**File > New** asks which one you want: **Designer**, **Grid** or **Both**. The add menu then offers only what belongs to it, and the name and logo at the top left follow the open project. You can change it later under **File > Add menu shows**. All three are saved as `.petd` files.

Loomen is an independent project with its own code, design and file format. It can't open files from the tools above. Until version 0.11 it was called PetDesigner, and its synthesizer PetGrid.

Early (0.18), but usable: 758 operators, 224 of them LoomenGrid modules.

## LoomenDesigner

| Family | What it carries |
|---|---|
| Image | GPU pictures: generators, filters, compositing, feedback, video, webcam, custom shaders, 3D renders |
| Signal | Channels of numbers and sound: LFOs, filters, triggers, timers, audio, MIDI, OSC |
| Mesh | 3D shapes: primitives, modifiers, text, metaballs, particles, cloth |
| Points | Millions of points on the GPU: generators, attributes, particles, neighbours, custom compute shaders |
| Data | Tables, text, JSON, files, web requests, UDP and event scripts |
| Material | Phong, physically based, toon, wireframe, custom shaders |
| Component | Containers, 3D objects, glTF files, physics, cameras, lights, on-screen controls, output windows |

React to music: add **Sound in**, turn on **Listen**, and wire it to **Music levels**. It hears everything the computer plays, one app (type part of its name, such as `spotify`), or the microphone. This needs PipeWire (`pw-record` and `pw-dump`). Sound is only measured live; nothing is recorded or sent.

Cut yourself out of the background: wire **Camera in** to **Person cutout**. It finds people by itself, on your computer. **Remove background** compares with the empty room instead, so it also keeps things you hold. Try `examples/cutout.petd`. The person models are Google's MediaPipe Selfie Segmentation, Apache License 2.0; see [assets/models](assets/models/README.md).

Turn sound into a landscape: open `examples/spectrogram.petd`. For your own music, turn on **Listen** in `live` and set **Index** in `choose` to 1.

Watch sand draw sound: open `examples/chladni_cube.petd`, where 262,000 grains gather in the quiet places of a box of sound, or `examples/chladni.petd` for the classic flat plate. Press F1 for the picture with its sliders. **Listen** in the cube follows the melody your computer plays.

Set an eye on fire: open `examples/fire_iris.petd`, press F1 and hold the mouse on the eye. A million grains of smoke, after the TouchDesigner tutorial [Fire Iris](https://www.youtube.com/watch?v=yCDIOIFbWm0) by supermarket sallad.

Writing shaders with an AI assistant? Give it [docs/shader-prompt.md](docs/shader-prompt.md).

## LoomenGrid

A LoomenGrid is a synthesizer inside one operator. Go in with Enter and wire its 224 modules. The most useful ones:

| Group | Modules |
|---|---|
| Sound sources | oscillator, wavetable, sampler, grains, FM, sync, additive, organ, bells, electric piano, reed, brass, bowed string, gong, choir, soft pad, blown pipe, drums, vowels, plucked string, noise |
| Filters and shaping | clean, ladder, acid, vowel and comb filters, resonators, equalizer, drive, tube, fuzz, wave folder, drawn curves, lowpass gate, auto wah, instrument bodies, small speakers, warm tape |
| Modulation | ADSR, drawn and looping envelopes, LFOs, wobble, followers, random walk |
| Phase | phasors, bend, pinch, skew, split, sync, and steps, notes or drawn shapes read by a phase |
| Rhythm and notes | clock, drum patterns on a step grid, melodies and jazz chords written as text, walking bass, improviser, acid lines, drum loop slicer, euclid, arpeggio, chords, ratchets, swing, chance, scales |
| Logic | toggle, latch, counter, edges, comparisons |
| Mixing and math | mixers, crossfade, mid/side, sidechain, ranges and curves, your own formulas |
| Space | delay, tape echo, reverb, plate, shimmer, chorus, flanger, phaser, frequency and pitch shift, compressor, limiter, stutter |
| In and out | notes, outside, output |

- Play it with the keys A to P, or a MIDI keyboard. **Voices** sets how many notes sound at once.
- Large patches are shared between processor cores: up to 8, or half of what the computer has.
- **Drum steps** shows each rhythm as a row of squares: click or drag to set hits, and an outline follows the step that plays. It is still text underneath.
- For an instant jazz trio, type chords such as `Dm9 | G13 | Cmaj7` into **Chord steps**, **Walking bass** and **Improviser**.
- Every module shows its own wave, and wires may go round in circles.
- Open `examples/groove.petd` for drums, bass and a melody that never quite repeats.
- Four quiet places to rest in: `rain.petd`, `choir.petd`, `deep_space.petd` and `night_forest.petd`, also in the Examples menu.
- `giant_ambient.petd` shows how far it goes: 217 modules in one patch. `swing_band.petd` is a small jazz band.

## Both together

A LoomenGrid gives out an ordinary signal, so its sound and its modules can drive any picture setting, for example `op('/synth/kick_shape')['left']`. **Outside** brings signals the other way. Open `examples/resonance.petd`: the note in the air shapes a cube of grains, the kick throws them and the hats make them sparkle. In `examples/ocean.petd` you hear a night sea and see it: 800,000 glowing drops, and every wave that crashes is the one that breaks.

To learn how such a piece is made, open `examples/black_sun.petd`: numbered frames lead from the sound to the finished picture, with ordinary operators only. `examples/black_cathedral.petd` is its bigger sister, drawn by shaders. Press F1 in either for the picture with its sliders.

To build one yourself from an empty project, open a page from the [tutorial](tutorial/README.md) folder in your browser: `tutorial/black_sun/index.html`, or `tutorial/rose_window/index.html` for a gothic window that an organ, a harpsichord, a choir and a bell light from behind. They explain every operator, let you play with each idea and play you the sound.

## Examples and gaps

See every operator at work: open a page of the atlas, such as `examples/atlas/image.petd`. There is one page per family.

More demo scenes are in the Examples menu: ink, clockwork, avalanche, night drive, a million particles and a poster. The title font in `examples/fonts` is Oxanium, under the SIL Open Font License.

Known gaps:

- Not tried on real hardware yet: webcam, microphone, MIDI instruments (messages through the system's own MIDI loop work), sound output, joystick, DMX lights, serial devices.
- No NDI, Spout, Kinect, VST or multi-machine support.
- LoomenGrid makes its sound once per picture frame, so a played note can start up to a frame late, and more when the picture is slow.
- The script language is not full Python: no classes, generators, `with` or `match`, and it can't load Python packages.

## Run it

On NixOS or with Nix:

```sh
nix develop
cargo run --release
```

`nix build` makes a complete package with the `loomen` command, menu entry and icon. The menu entry (`assets/loomen.desktop`) only works once `loomen` is on your PATH.

Elsewhere you need Rust 1.95 or newer, `pkg-config`, the ALSA development files, a Vulkan driver, and `ffmpeg` on your PATH for video and audio files.

```sh
loomen project.petd              # open a project
loomen --gpu low                 # integrated GPU (or high, or part of a name)
loomen --list                    # every operator with a description
loomen examples/showcase.petd                          # a 45-node demo that reacts to music
loomen show.petd --render final out.png --frames 120   # render without a window
loomen show.petd --render final out.mp4 --frames 600   # the same as a video
loomen show.petd --shot ui.mp4 1920x1080 --frames 300  # film the editor
loomen show.petd --render final out.mp4 --fps 30 --skip 60 --frames 300   # 30 fps, starting 60 frames in
loomen --about noise_image                             # settings of one operator
```

The GPU in use is shown at the top right, in red if it is a software renderer.

## Getting around

| Action | How |
|---|---|
| Add an operator | Tab or double-click, then type a name |
| Pan | Two-finger swipe, hold Space and move, middle drag, or arrow keys |
| Zoom | Mouse wheel, pinch, Ctrl + swipe, or + and - |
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
