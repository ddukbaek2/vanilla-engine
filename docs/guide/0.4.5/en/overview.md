# vanilla-engine

**A 2D/3D game engine where the same Rust game code runs in a desktop window and in a web browser**

## Introduction

vanilla-engine is a Rust port of the web game engine [vanilla.js](https://github.com/ddukbaek2/vanilla.js). It keeps the original public API and scene structure, with names changed to Rust conventions. (The original `setFillColor` is `set_fill_color`, `Colors.white` is `Colors::WHITE`) The crate name is `vanilla-engine`, and in code it is used as `vanilla`.

![Toon 3D example (toonshowcase): outlined primitives, a walking model, instanced rocks, shadows and bloom](../images/toon-showcase.webp)

- The same game code builds a desktop executable (Windows, macOS, Linux) and a browser wasm module (WebGL2). Differences in windows, graphics APIs, input, asset loading, sound, clipboard, Korean input (IME) and system fonts are handled by the engine's platform layer
- The desktop draws with OpenGL 3.3, and one line in the start file makes macOS draw with Metal and Windows with DirectX 12. The game code stays the same
- Nodes are held by the scene's `NodeTree`, and game code points to them with `NodeId` handles. The handle of a destroyed node becomes `None`, so no dangling references occur, and nodes are created and destroyed without `Rc<RefCell>`
- It is not an ECS; like the original, components are attached to nodes. Names and flow match the original, which makes porting JavaScript games easy
- Batching and off-screen culling are on by default. Blend modes cover all 26 Canvas2D compositing modes
- The engine contains a single-threaded executor, so the original's async/await is written with the same flow. Desktop and web run the same code without an external runtime such as tokio
- The runtime reflection the original does is generated at compile time by the procedural macro `#[vanilla::reflect]`. UI document saving and the developer tools inspector use it
- The two engines keep no feature differences. What truly cannot match because of the language or platform, and the forms chosen to fit Rust, are collected in the "Architecture" chapter

## Features in Detail

- **One code base for desktop and web.** The same game code builds a desktop executable (Windows, macOS, Linux (X11, Wayland)) and browser wasm (WebGL2). The engine's platform layer handles all the differences in windows, graphics APIs, input, asset loading, audio, clipboard, Korean input (IME), and system fonts.
- **The operating system's own graphics API.** One line, `vanilla_nativegraphics::install()`, makes macOS draw with Metal and Windows with DirectX 12. On a machine that cannot use it, the game writes the reason and runs on OpenGL. Bake and ship the shaders and pipelines beforehand and the screen does not stop the moment an effect first appears, and the game goes on even if the graphics device is lost while running. ([Graphics Backends](https://vanillapunch.com/docs/vanilla-engine/guide/graphics-backends/), [Shader Baking](https://vanillapunch.com/docs/vanilla-engine/guide/shader-baking/))
- **A scene graph that does not fight the borrow checker.** Nodes are referred to by generational handles (`NodeId`). You can create and delete nodes freely without `Rc<RefCell>`, and a handle to a deleted node becomes `None`, so no dangling references appear.
- **Familiar nodes and components.** There is no new ECS to learn: you build a game by attaching components to nodes, as in Unity or Cocos. Names and flow match vanilla.js, so porting JavaScript games is easy.
- **Fast 2D by default.** Automatic batching and off-screen culling are on from the start. In a scene with 32,000 moving enemies, draw calls drop from 32,008 to 73.
- **UI widgets ready to use.** Buttons, sliders, scroll views, list views, dropdowns, dialogs, toasts, charts, progress rings, window stacking and confirm windows, button reactions and toast motion, enlarged press areas, constraint-based auto layout, and input fields and rich text that even handle Korean composition are included.
- **The same authoring tools as vanilla.js.** Files saved by the UI Editor, Timeline Editor, Particle Editor, and Visual Editor (`.uiasset.json`, `.timeline.json`, `.vfx.json`, `.scene.json`, `.prefab.json`) and the 3D scene files (`.scene3d.json`) saved by the Scene Editor are read in the same format as vanilla.js. The tools open in the browser with no install (<https://vanillapunch.com/tools/>, [authoring tools guide](https://vanillapunch.com/docs/vanilla-engine/guide/authoring-tools/)).
- **Staging tools inside the engine.** Particles, 49 shader sprite effects, 59 screen effects, trails, heat haze, and a timeline, animator, and tweens with 31 easings. Blend modes draw all 26 Canvas2D composites.
- **3D on the same screen.** Skinned glTF/GLB and FBX models (a pure Rust loader), a draw queue that holds PBR, unlit and toon materials together, environment maps and procedural skies, reflection probes and light probes, lightmaps and a baking tool, sun shadows (with a slot just for characters) and point light shadows, post-processing (bloom, tone mapping, ambient occlusion, depth rim, screen space reflections), a human skin renderer and subsurface scattering, GPU compressed textures and texture streaming. Toon 3D has shade-ramp cel shading (Step and Feather for the base and the 1st and 2nd shades, ramp textures, shadows in the shade color, hard toon highlights and rim, shade-side rim, matcap, angel ring, per-color light-color on/off, point lights and a spotlight shadow atlas) and outlines (shells that keep their width with distance and vanish when far, and screen-space outlines picked up at the immediate neighbor edge and widened with jump flooding), light sets (point lights, spotlights, rim, highlights), materials that take shader snippets, instance formats and persistent instance buffers, draw stage callbacks, HDR finishing (MSAA, multi-level bloom, color grading), and GPU effects (particles, fireballs, shock waves, marks, beams, lightning). You can place 2D UI directly over a 3D scene and draw 3D inside a node rectangle.
- **Everything else a game needs.** Path finding, 2D and 3D rigid body physics with character controllers, 3D navigation meshes, 2D collision, steering, platformer character physics, finite state machines (FSM), object pools, fixed steps, seeded random numbers (the same sequence as vanilla.js, bit for bit), localization and language packs, a dialogue system, a typewriter effect, local storage, input actions (keys, pad buttons, axis binding), gamepads and vibration, camera gestures, loading assets together with load progress, sprite atlases, a sound table and music, a sound effect bus, automatic quality adjustment, and WebSocket (including wss).
- **async/await like the original.** The engine carries a single-threaded executor. A task runs from the place that hands it over up to the first await, like an original async function, and the rest continues every frame. `await this.atlas.load(path)` becomes the single line `scene_context.with(|scene, engine| scene.atlas.load(engine, path)).await`, and `wait::seconds(1.0).await`, tasks that keep running after the scene is unloaded, and even `await unloadScene` match vanilla.js. Desktop and web run the same code without an external runtime such as tokio, and handing a handle over without an await works as it is.

## Key Features

| Area | Contents |
| --- | --- |
| Core | `Engine` (max FPS, page events, screen capture for verification), `EngineConfiguration`, `Scene` / `SceneBase`, `NodeTree` / `WorldNode` / `NodeId`, `Component` / `ComponentBase`, `TimeManager`, `InputManager`, `InputActions`, `GamepadManager`, `ViewManager` (reference resolution, safe area, render scale cap), `TouchRecognizer`, `PointerCursor` |
| Rendering | `Graphic` (sprites, baked text and distance field text, shapes, stencil clipping, 26 blend modes, run time atlas), `Paint`, `Sprite`, `Text`, `RichText`, `Mask`, `Outline`, `SoftShade`, `ShadowText`, `ShadowImage`, `Camera2D`, `CompressedTexture` (KTX2), `ShaderProgram`, `ShaderWarmer` |
| Graphics backends | OpenGL 3.3 and WebGL2 (built into the engine), Metal (`vanilla-engine-metal`), DirectX 12 (`vanilla-engine-directx12`), Vulkan (`vanilla-engine-vulkan`), `vanilla-engine-nativegraphics` that chooses by operating system, the `GraphicsDevice` trait for plugging in one from outside, shader packs (`ShaderPackLibrary`) |
| UI | `UIButton`, `UIToggleButton`, `UISlider`, `UIScrollView`, `UISnapScrollView`, `UIScrollBar`, `UIInputField`, `UIProgressView`, `UIProgressRing`, `UIListView`, `UIDropdown`, `UIContextMenu`, `UIDialog`, `UIToast`, `UISpinner`, `UILineChart`, `UIBarChart`, window stacking (`UIWindowLayer`, `UIWindow`, `UIConfirmWindow`), `ButtonMotion`, `ToastMotion`, `UIHitArea`, `UIScale`, `UIDocument`, constraint-based layout (`LayoutSolver`, `UINode`, `UIScene`) |
| Effects | `ParticleSystem`, `TrailRenderer`, `ShaderSprite` (49 effects), `ScreenEffect` (59 types), `HeatHazeEffect`, `Shaker`, `FloatingText` |
| Animation | `Timeline` (31 easings plus step and Bezier), `Animator`, `Action`, `Tween`, `SpriteAnimator` |
| 3D | `DrawQueue3D`, `LitMaterial`, `UnlitMaterial`, `SkinMaterial` (human skin), `SkinnedModel` (glTF, GLB, FBX, skinning, morph targets), `LightEnvironment`, `EnvironmentMap`, `ProceduralSky`, `ReflectionProbeGroup`, `LightProbeGroup`, `LightmapBake`, `Scene3D` (reads, edits, and saves the camera, light, post-processing, materials, and objects from one scene file `.scene3d.json`, with the Scene Editor tool), `ShadowMap`, `ShadowAtlas`, `PostProcessStack`, `ScreenOutline`, `TextureStreaming`, `LodGroup`, `SkinnedModelRenderer`, `HumanSkinRenderer`, `Camera3D`, `RenderTarget`, `FullscreenPass` |
| Toon 3D | `ToonRenderer`, `ToonLightSet`, `ToonMaterial`, `MeshBuilder`, GLB reading (`read_glb_arrays` and others), `ToonVfx`, `ToonView3D` |
| Game helpers | `FiniteStateMachine`, `PathFinder`, `Grid`, `Collision2D`, `Steering2D`, `PlatformerBody`, `ObjectPool`, `SeededRandom`, `FixedStepper`, `Localization`, `languagepack`, `uifont`, `DynamicFont`, `format`, `PersistedStore`, `LocalStorage`, `DialogueRunner`, `Typewriter`, `CameraGestures`, `FocusNavigator`, `VirtualPad`, `FrameProbe`, `GraphicsQualityGovernor`, `BuildInfo`, `SaveGameManager` (save slots), `PlatformService` (accounts, achievements, cloud saves) |
| Assets | `ImageAsset`, `TextAsset`, `JsonAsset`, `BlobAsset`, `BunchAsset`, `FontAsset`, `AudioAsset`, `VisualAsset`, `AssetLoader`, `LoadingProgress`, `SpriteAtlas` |
| Audio | `AudioPlayer`, `AudioBus`, `SoundSystem`, `SoundEffectPool`, `BeepPlayer` |
| Web | `WebSocketClient`, `Pane` |
| Rust port only | async/await (`Engine::spawn_task`, `Engine::spawn_scene_task`, `Promise`, `TaskHandle`, `wait`), the reflection macro (`#[vanilla::reflect]`), stand-ins for browser features on desktop (`Canvas2D`, `Engine::alert`, `Engine::confirm`, `Engine::prompt`, `Document`) |

## Platforms

| Target | Window and rendering | Verified on |
| --- | --- | --- |
| Desktop | winit window and a glutin OpenGL 3.3 core context (depth 24, stencil 8). With `vanilla-engine-nativegraphics`, Metal on macOS, DirectX 12 on Windows and Vulkan on Linux | macOS (Apple silicon) is run and verified on a local machine, and Windows and Linux (X11, Wayland) by a GitHub Actions run before each release |
| Web | `wasm32-unknown-unknown`, canvas and WebGL2, `requestAnimationFrame` | Run and verified in Chrome |
| Xbox PC | The same as Windows desktop. Sign-in, achievements and saves open the DLL of the Microsoft GDK at run time | The "Xbox PC" chapter |
| Other devices | A separate crate plugs in through `ExternalPlatform` | The "Attaching an External Platform" chapter. The engine's fake platform test runs on a Mac |

The Vulkan backend has been checked on an AMD graphics card on Windows, with Mesa lavapipe on Linux and with MoltenVK on macOS, and has not yet been run on a physical graphics card on Linux. On Windows, Vulkan is chosen separately. (The "Graphics Backends" chapter)

It has not yet been run on real mobile devices.

## Repository Layout

| Location | Contents |
| --- | --- |
| `src/lib.rs` | Re-exports the public names at the crate root (where the original has `import.js`) |
| `src/base/` | Base types that do not know the engine (math, color, random, timers, version, `wait`) |
| `src/core/` | The engine core (engine, scene, node tree, `Graphic`, components, input, sound, async executor) |
| `src/resource/` | Assets, `AssetLoader`, `SpriteAtlas` |
| `src/effect/` | Particles, trails, `ShaderSprite`, `ScreenEffect`, `HeatHazeEffect` |
| `src/ui/` | UI components, window stacking, auto layout, `UIDocument` |
| `src/game/` | `GameScene` (common scene for games) |
| `src/misc/` | Game helpers and developer tools |
| `src/animation/` | `Timeline`, `Animator`, `Action` |
| `src/graphics3d/` | 3D and toon 3D |
| `src/web/` | `WebSocketClient`, `Pane` |
| `src/platform/` | Desktop and web windows, GL, input, frame loop, asset loading, sound, the seam for outside platforms, platform services |
| `backends/` | The graphics backend crates (`native`, `metal`, `directx12`, `vulkan`, and `shared`, which they use together) |
| `macros/` | The reflection procedural macro (re-exported by the engine as `vanilla::reflect`) |
| `examples/` | Examples (`cargo run --example name`) |
| `tests/` | Tests and test assets |
| `tools/apidoc/` | API documentation data extraction and guide code checks |
| `tools/lightbaker/` | Baking lightmaps and light probes |
| `tools/shaderbaker/` | Baking shaders |
| `tools/gdkpackage/` | Packing Xbox PC packages |
| `docs/` | API documentation data, guides, update notes |
| `ARCHITECTURE.md` | Architecture design document |
| `UPDATE.md` | Update history |

## Development Environment

- Windows 11 Pro, macOS (Apple silicon)
- CI: GitHub Actions on Windows Server 2025 and Ubuntu 26.04, run by hand only (see the CI section of [tools/TOOLS.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md))
- Rust 1.100.0
- The crates in use are listed in [External Dependencies](https://vanillapunch.com/docs/vanilla-engine/guide/dependencies/)

## Links

- Repository: <https://github.com/ddukbaek2/vanilla-engine>
- Original engine: <https://github.com/ddukbaek2/vanilla.js>
- Engine page: <https://vanillapunch.com/tools/#vanilla-engine>
- Documentation: <https://vanillapunch.com/docs/vanilla-engine/>
- Update news: <https://vanillapunch.com/news/?kind=patch>
- Contact: <https://vanillapunch.com/support/>

## License

[MIT](https://github.com/ddukbaek2/vanilla-engine/blob/release/LICENSE) © vanillapunch

- Third-party license notices are collected in one file, [THIRD_PARTY_LICENSES.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/THIRD_PARTY_LICENSES.md). It holds the name, version, license expression, chosen license, copyright lines, and full text of the crates the engine uses (direct and indirect, for the three desktop OSes and the wasm target, normal and build dependencies). Material that is not a crate (the HRTF data, ported calculations) is written by hand in the file's "Bundled material" section. Crates used under licenses with no notice duty (CC0-1.0, Unlicense, 0BSD, MIT-0) get only one line each at the end.
- `cargo package` carries only the sources, the two license files, and the README. (The include in Cargo.toml; docs, examples, and test assets stay only in the repository)
- The 3D models and animations the examples read are in this repository, under examples/assets and examples/oldface_assets. Their sources and licenses are in the Example assets sections of THIRD_PARTY_LICENSES.md. (The mannequin and animations are Quaternius CC0, the fox is a Khronos sample CC0 and CC BY 4.0, the toonshading character is the VRM1 Constraint Twist Sample by pixiv Inc. under the VRM Public License 1.0, and the person in oldface is Epic Games' MetaHuman, demo only and not covered by the engine license. The assets are in examples/oldface_assets, https://www.metahuman.com/ , https://www.metahuman.com/en-US/license , and inquiries or removal requests go to contact@vanillapunch.com) The other example assets and the test assets (tests/assets, whose sound files carry FFmpeg and Apple encoder marks) were made for this repository and the vanilla.js repository, and the HRTF data is in THIRD_PARTY_LICENSES.md.
- When you change a dependency, rebuild the file with `cargo run -p vanilla-engine-licenses`, and check that the file matches the current dependencies with `cargo run -p vanilla-engine-licenses -- --check`. (The tool is the licenses section of [tools/TOOLS.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md))
- When you ship a game, build a notice file that gathers the game's dependencies too and ship it with the executable. The game's own license is up to the game, and this file holds only third-party notices. The sections for material the engine bundles are read from the engine crate and included as well.
  ```bash
  # Where you have the engine repository (when the game depends on the engine by path or git)
  cargo run --manifest-path <engine repository>/Cargo.toml -p vanilla-engine-licenses -- --manifest-path <game>/Cargo.toml --out <game>/dist/THIRD_PARTY_LICENSES.txt
  # Or install the tool once
  cargo install --git https://github.com/ddukbaek2/vanilla-engine vanilla-engine-licenses
  vanilla-engine-licenses --manifest-path Cargo.toml --out dist/THIRD_PARTY_LICENSES.txt
  ```
  If the extension of `--out` is `.md` it writes Markdown, otherwise a plain text file. If the game has switchable features, use `--all-features` to gather the dependencies of every feature.
- The HRTF data `src/platform/audio/hrtf/resources/Composite.flac` bundled in desktop executables is the same file Chrome ships, and the responses come from IRCAM's LISTEN HRTF database. The source, IRCAM's copyright notice, and the terms of use are in the [README.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/src/platform/audio/hrtf/resources/README.md) of that folder. IRCAM asks to be told in writing if it is used in a commercial product. (This is a request, not a condition)
- The calculations and tables ported from Chromium and Blink (BSD-3-Clause, with the BSD header for files from the WebKit era), Skia, ICU4C and CLDR, fdlibm, font-rs, Kiwi, tween.js, gl-matrix, Separable SSS, Box2D, and the drafts' libtiled are listed, with the engine file, the original file, and the notice text, in the "Bundled material" section of THIRD_PARTY_LICENSES.md. `src/platform/audio/hrtf/fdlibm.rs`, a port of fdlibm, keeps Sun Microsystems' notice in the source as well.
