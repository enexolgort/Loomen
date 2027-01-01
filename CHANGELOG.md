# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.26.2] - 2027-01-01

### Added
- New interactive tutorial, Rust: a slow, sad black metal piece with a detuned piano, heavily distorted tremolo guitars, drums and screams, built from scratch in 16 chapters, with its finished project

## [0.26.1] - 2026-12-31

### Added
- Two new interactive tutorials in the tutorial folder, each with its finished project: Brønn, the view from the bottom of a stone well with tremolo picked guitars and screams, and Glitch mirror, a webcam mirror that finds your face and hands and glitches only there

## [0.26.0] - 2026-12-29

### Added
- Draw faces can show a net of small triangles over the whole face: set Draw to net
- New example, Face on fire: your webcam with your face hidden behind a burning mask, flames and sparks

### Removed
- The example Ink from two hands

## [0.25.0] - 2026-12-29

### Added
- Face tracking: follows up to two faces in a webcam picture, a film or a photo, with position, turn, nod, tilt, mouth, smile, blinks and eyebrows, and all 478 points if you like. It runs on this computer, sends nothing anywhere and does not recognise who someone is
- Draw faces: shows the outlines of the faces that were found
- New example, A moon with your face: a moon that moves, blinks, smiles and sings with you
- New example, Ink from two hands: each hand paints in its own colour and plays its own sound

### Changed
- Hand tracking and Person cutout share faster calculations with Face tracking

## [0.24.0] - 2026-12-29

### Added
- Hand tracking: follows up to two hands in a webcam picture, a film or a photo, with position, fingertips, pinch, open hand, size and angle, and all 21 points if you like. It runs on this computer and sends nothing anywhere
- Draw hands: shows the hands that were found
- New example, Ink from your hand: paint and play a soft piano with your hand

### Changed
- Person cutout shares faster calculations with Hand tracking

## [0.23.0] - 2026-12-29

### Added
- File > Make a video...: choose a picture, length, frame rate and size, and get a finished video with sound while you go on working. It can also save only the sound
- Videos made with --render have sound; --sound saves only the sound
- Dotted and triplet note lengths (1/8d, 1/16t and others) wherever a module follows the tempo
- Formula has six inputs, a to f
- Scripts can set the size of a frame (w and h) and the kind of project (kit)

### Changed
- Double-clicking an operator opens it in a separate window instead of one inside the app; several can be open at once

### Fixed
- Adding two solid pictures gave an opacity of 2, which could turn later layers black

## [0.22.0] - 2026-12-28

### Added
- Twelve new examples in File > Examples: Ink and water, Old television, Little weather, Tide pool and Galaxies for pictures; First beat, Your first synth, Jazz trio, Tape and slices and Temple garden for sound; Rain window and Bouncing bells for both. Titled frames explain each step

### Changed
- Text and finished coral are only drawn again when something changes, which makes projects with typed text or coral much faster
- The help of Outside says that it hears the first two channels of a signal

## [0.21.0] - 2026-12-28

### Added
- Ten space and time modules for LoomenGrid: looper, beat slicer, reverse, tape stop, freeze, spectral blur, harmonizer, vocoder, rotary speaker, and Convolve, which puts a sound into a real place from a recording

## [0.20.0] - 2026-12-28

### Added
- Five point operators: gravity with colliding galaxies, forked lightning, springs that wobble back, threads between neighbours, and even spacing
- Five data and text operators: typewriter, word mixer that invents names in the style of yours, colour palettes from one colour, totals per group, and find text by example

## [0.19.0] - 2026-12-28

### Added
- Ten living image operators that remember what happened before: smoke, water surface, wet paint, slime, falling sand, automaton, frost, burn, slit scan and afterglow
- Ten mesh operators: roots, seashell, supershape, coral, strange surfaces such as the Moebius strip, stones, crystal, maze, chain and knitting

### Changed
- Started without a file, Loomen asks what you want to make

### Removed
- All example projects, the Examples menu and the --example option, to be made again later. The operator catalogue in examples/atlas stays

## [0.18.0] - 2026-12-28

### Added
- Drum steps has a step grid: click or drag squares to set hits, change the length, shift, repeat or spread a lane, and see which step is playing
- Ten instruments for LoomenGrid: electric piano, bowed string, reed, brass, gong, singing bowl, choir, soft pad, pulsar and water drops
- Ten filters and tone modules for LoomenGrid: lowpass gate, morphing filter, auto wah, band split, note comb, instrument bodies, small speakers, air, warm tape and auto level
- Ten note makers for LoomenGrid, among them Chord steps, Walking bass and Improviser, which play jazz from chord names, and Break steps, which reorders a drum loop
- Ten modulation and mixing modules for LoomenGrid, among them Song sections, which switches parts on for bars you write as text, such as 1-8 17-32
- Ten image operators: letters, woven maze, contour lines, pen strokes, old TV, pixel sort, cloth, pool light, banknote lines and endless palettes
- Ten signal operators: pendulum, bouncing ball, heartbeat, fireflies, sun and moon, weather, polyrhythm, wandering states, snap to beat and predict

## [0.17.0] - 2026-12-28

### Added
- Rose window in phone format, 1080 by 1920, and a tutorial chapter on turning a finished piece upright

### Fixed
- Loomen no longer crashes when you close its window

## [0.16.0] - 2026-12-28

### Added
- Two interactive tutorials in the tutorial folder, for your browser: Black sun and Rose window. Each builds a whole piece from an empty project and explains every operator
- Rose window, a gothic stained glass window lit by organ, harpsichord, choir, bell and heartbeat, made with ordinary operators only

## [0.15.1] - 2026-12-28

### Changed
- The picture behind the network fills the height of the window, so tall pictures show in full

### Fixed
- Sound and signals keep playing when the window is hidden, on another workspace or behind a full-screen window
- The mouse wheel always zooms. Wheels with fine steps used to switch between zooming and moving. Two fingers on a trackpad still move the view
- The particles in the Black sun example leave trails again

## [0.15.0] - 2026-12-28

### Added
- Black sun, an example with sound and picture: a dark star throws out particles on every beat of a war drum. Numbered frames show how it is built, from ordinary operators only
- Black cathedral, an example with sound and picture: a march through a dark nave, with sliders for the sound and the light
- Giant ambient, a LoomenGrid patch of 217 modules, and Swing band, a small jazz band
- All four are in the Examples menu

### Changed
- LoomenGrid now shares its work between processor cores, so very large patches play without falling behind. Patches sound exactly the same as before

## [0.14.0] - 2026-12-27

### Added
- 145 new LoomenGrid modules, 184 in all: phase signals, wavetables, a sampler, grains, FM, organ, bells and drums, drawn envelopes, sidechain, many filters and distortions, tape echo, shimmer and other effects, arpeggios, chords, text melodies and drum patterns, logic, and your own formulas
- Night sea, an example with sound and 800,000 glowing particles, where waves come at random and break when you hear them
- Four ambient patches: rain on a window, a cathedral choir, deep space and a forest at night
- A message when a new video gets a number because the file name is taken

### Fixed
- Saving a picture of a heavy project no longer runs out of graphics memory

## [0.13.0] - 2026-12-27

### Changed
- The whole app is now called Loomen. LoomenDesigner is its picture half and LoomenGrid, formerly PetGrid, its sound half. The command is loomen
- New logos for all three, and a new banner
- The README explains the two halves separately
- Older projects, settings and themes keep working: PetGrid nodes open as LoomenGrid, and settings are copied on the first start
- OSC output starts its addresses with /loomen unless another prefix is set

## [0.12.0] - 2026-12-27

### Added
- The three logos as vector files in assets: icon-loomen.svg, icon-grid.svg and icon-both.svg

### Changed
- PetDesigner is now called LoomenDesigner, and the command is loomendesigner. Projects are still .petd files and open as before
- Settings and themes move along: the first start copies ~/.config/petdesigner to ~/.config/loomendesigner
- OSC output starts its addresses with /loomendesigner unless another prefix is set. Receivers that listen for /petdesigner need the new address, or the old prefix in the operator

## [0.11.0] - 2026-12-27

### Added
- Resonance, an example where a synthesizer shapes a cube of grains: every note has its own form
- The name and logo in the top bar follow the open project: PetDesigner, PetGrid or both

### Changed
- Projects from before 0.10 count as Designer, Grid or Both depending on what is in them

## [0.10.0] - 2026-12-27

### Added
- PetGrid, a modular synthesizer inside one node: 39 modules, up to 16 voices, played from the computer keys or a MIDI keyboard
- New asks whether to make a Designer, a Grid or Both, and the add menu then shows only the matching nodes. File > Add menu shows changes it later
- Groove, a sound demo with drums, bass and a melody that changes by itself
- Names on the connectors of modules with several inputs or outputs

## [0.9.0] - 2026-12-27

### Added
- Snap to grid for moving, resizing and adding nodes: the Snap button, Shift+Tab, or View > Snap to grid. Hold Ctrl while dragging for the opposite
- Fire iris, an example with a million grains of smoke that catch fire under the mouse
- gradient, an image operator with up to eight colours, a movable centre and several shapes
- particle_life, which gives every particle of a picture of positions its own lifetime
- Keep brightest on materials, so that overlapping grains do not blow out

## [0.8.0] - 2026-12-27

### Added
- A Chladni cube, examples/chladni_cube.petd: grains in a box of sound gather where the air is still. With sliders, and it can follow the music your computer plays
- A Chladni plate, examples/chladni.petd: the classic sand figures, flat or bending in 3D
- Full screen (F1) shows a panel with working sliders and buttons when its display flag is on; --full does the same for --shot
- Scripts understand assert, *args and **kwargs, starred unpacking, try with else and finally, nonlocal, from ... import, getattr, setattr and hasattr, and binary numbers
- The json and time modules, and shuffle and sample in random
- flake.lock, so that Nix builds always use the same packages

### Fixed
- Functions inside functions remember the variables of every function around them, not only the nearest
- Calling a script function with an unknown or repeated argument gives a clear error

## [0.7.0] - 2026-12-26

### Added
- Person cutout, which cuts people out of a camera picture, film or photo without an empty view or a green wall. It runs on your computer and sends nothing anywhere
- A 3D spectrogram demo, examples/spectrogram.petd, and six new scenes in the Examples menu
- A cut-out demo that works as soon as it is opened, examples/cutout.petd
- --fps and --skip for videos, and a list of failing operators after a render

### Changed
- Remove background copes with camera grain, automatic brightness and soft shadows, fills small holes and follows real edges
- Remove background waits 3 seconds after Learn so that you can step out of the view; set Seconds to step out to 0 for the old behaviour

### Fixed
- Lookup coloured pure black with the end of the gradient instead of the start
- Long videos no longer run out of graphics memory while skipping frames

## [0.6.0] - 2026-12-26

### Added
- remove_background, an image operator that cuts out whatever stands in front of a still background
- An atlas in examples/atlas: one project per family with every operator at work
- Video export: --render and --shot can write .mp4 files, with --view for camera moves over the network, --scale and --size
- --about, which prints the settings of an operator

### Changed
- 3D previews on operators fill their box
- Command line renders use the fast graphics card unless --gpu low is given
- The showcase has an extra outline and shader step

## [0.5.0] - 2026-12-26

### Added
- Points, a new family that keeps up to millions of points on the graphics card: generators, attributes, particles, neighbours and custom WGSL programs
- Components for glTF files, physics, environment light, camera blends, path followers and animation players
- On-screen controls: lists, tables, dropdowns, tabs, range sliders, colour pickers, meters, plots and more
- Titled frames (annotation) to group and explain operators in the network
- A real code editor for shaders and scripts, with syntax colours, suggestions, find and replace, several cursors and VS Code style shortcuts
- examples/cutout.py, which cuts a person out of a webcam picture by learning the empty background

## [0.4.1] - 2026-12-26

### Added
- The petDesigner logo as app icon, in the top bar and in the README
- A desktop menu entry, installed by the Nix package

### Fixed
- Running several headless instances of the GPU engine at once no longer crashes in the Vulkan loader

## [0.4.0] - 2026-12-26

### Added
- 48 image and material operators, including voronoi, halftone, optical flow, blob tracking, panoramas, SSAO and video streaming
- 46 signal operators, including a step sequencer, tap tempo, musical scales, easing and inverse kinematics
- 42 audio, device, network and data operators, including EQ, reverb, recording to WAV, joystick, DMX lights, web server, WebSocket and MQTT
- 46 mesh operators, including boolean, fracture, isosurface, lattice, trace, gear and terrain
- docs/shader-prompt.md, a prompt that teaches an AI assistant to write shaders for the Shader node

### Fixed
- Copy, cut and paste work with other apps and in the shader editor
- Spheres and superquads no longer show a dot at each pole

## [0.3.0] - 2026-12-26

### Added
- Sound in: live sound from everything the computer plays, from one app such as Spotify, or from the microphone (needs PipeWire)
- Music levels: level, bass, mid, high and beat, adapting to the volume

### Changed
- The Showcase demo reacts to music, with a slider for how strongly

## [0.2.1] - 2026-12-26

### Fixed
- Sliders, knobs, buttons and pads can be used right on their node, not only in the viewer
- A knob, slider or button outside a panel shows as a control instead of a bar graph

## [0.2.0] - 2026-12-26

### Added
- Curve editor for Keyframe operators: draw, drag, box-select and shape keys, with a playhead you can scrub (press E)
- Showcase demo with 41 operators, and a Keyframes example
- --edit opens an operator's editor at start, --save writes a project or example to a file

### Changed
- The parameter pane hides when nothing is selected
- Keyframe channels keep their order when keys move

## [0.1.0] - 2026-12-26

### Added
- Node editor with live previews on every operator, undo, copy and paste, components, and project files
- 238 operators for images, signals and sound, 3D meshes, data, materials and components
- Shader node for writing WGSL shaders live, with errors that point at your line
- 3D rendering with instancing, lights, shadows and materials
- Python-style expressions, scripts and a console
- On-screen controls and separate output windows
- Frosted-glass interface with nine themes (Tokyo Night by default) and a theme editor
- Trackpad navigation: swipe to pan, pinch to zoom
- Choice of graphics card with --gpu, and rendering without a window with --render
