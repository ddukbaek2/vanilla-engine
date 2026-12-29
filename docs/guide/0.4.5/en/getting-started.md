# Getting Started

Add the engine as a dependency, open a scene that draws one white rectangle in a desktop window, then build the same code for the web. A list of the repository's examples follows at the end.

## Dependency

`Cargo.toml`:

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

The crate name is `vanilla-engine`, and in code it is shortened to `vanilla`. (The `[lib]` name in the engine's `Cargo.toml` is `vanilla`, the same pattern as Godot using `godot` and Bevy using `bevy`)

`vanilla-engine-nativegraphics` is a small crate that chooses the graphics API of the operating system. In code it is `vanilla_nativegraphics`. The game runs without it too, and then the desktop draws with OpenGL.

## First Scene

`src/main.rs`:

```rust,no_run
use vanilla::{Colors, Engine, EngineConfiguration, Graphic, Rect, Scene, SceneBase, Vector2};

struct MainScene {
	scene_base: SceneBase,
}

impl Scene for MainScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn pre_draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw_scene_background(graphic);
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		graphic.set_fill_color(Colors::WHITE);
		graphic.draw_rect(Rect::create(100.0, 100.0, 200.0, 120.0));
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("My Game");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(1280.0, 720.0);
	let engine = Engine::new(engine_configuration);
	let main_scene = MainScene {
		scene_base: SceneBase::new(),
	};
	if let Err(error) = engine.run(Box::new(main_scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
```

```bash
cargo run
```

![The first scene running: one white rectangle on a black background](../images/quickstart.webp)

Inside the engine repository the same code is in `examples/quickstart.rs`. (`cargo run --example quickstart`, only the window title differs)

- Call `vanilla_nativegraphics::install()` once, before `Engine::new`. macOS draws with Metal, Windows with DirectX 12 and Linux with Vulkan, while the web stays on WebGL2. Without the call, every desktop uses OpenGL. (The "Graphics Backends" chapter)
- A scene implements the `Scene` trait. The only required functions are `get_scene_base` and `get_scene_base_mut`, which hand out the shared scene state (`SceneBase`); override only the other hooks you need (`load`, `initialize`, `tick`, `pre_draw`, `draw` and so on). Hook names and arguments are the same as the original (`load(engine)`, `tick(time_delta)`, `draw(graphic)`; in hooks that do not receive the engine, use `Engine::get_engine()`).
- `SceneBase::draw_scene_background`, called in `pre_draw`, fills the whole window with the scene background color (black at first) and switches the following drawing to view coordinates. So `Rect::create(100.0, 100.0, 200.0, 120.0)` in `draw` is a position inside the 1280 x 720 reference resolution.
- The default `draw` draws the scene's node tree. This example has no nodes, so the overridden `draw` only draws the rectangle. A scene that uses nodes also calls `self.scene_base.draw(graphic)` in its overridden `draw`.
- `reference_resolution_size` is the reference resolution the game draws in. Whatever the window size, the view scale mode (`ViewScaleMode::StretchShort` at first) stretches and shrinks this size to fit the window.
- With `auto_resize_on_window_resize` on, the canvas follows the window when the window is resized.
- The desktop window opens at the reference resolution size when `EngineConfiguration::window_size` is 0 (the default).
- On desktop `Engine::run` does not return until the window is closed or `Engine::exit_application` is called; on the web it registers the frame callback and returns right away. If it cannot create the window or GL context, it returns `Err` with the reason.

## Tools to install for development

Metal, DirectX 12 and Vulkan draw with shaders translated beforehand. Install the baking tools once on your development machine, and a debug build of the game bakes a shader it has not seen on the spot. Get the engine repository and run the last line at its root.

```bash
# macOS
brew install glslang spirv-cross
# Windows
winget install KhronosGroup.VulkanSDK Microsoft.DirectX.ShaderCompiler
# Linux (Ubuntu, Debian)
sudo apt install glslang-tools spirv-cross
# Every system, from the engine repository
cargo install --path tools/shaderbaker
```

The example above runs without them. If the tools are missing, the engine writes the reason to standard error and draws with OpenGL. When you release a game, bake its shaders and ship them with it. (The "Shader Baking" chapter)

## Building for the Web

You need the `wasm32-unknown-unknown` target and the [wasm-bindgen](https://github.com/rustwasm/wasm-bindgen) command-line tool. Building the example above in the engine repository looks like this.

```bash
rustup target add wasm32-unknown-unknown
cargo build --profile wasm-release --example quickstart --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir web target/wasm32-unknown-unknown/wasm-release/examples/quickstart.wasm
```

`web/index.html`:

```html
<!doctype html>
<html>
<head><meta charset="utf-8"><style>html, body { margin: 0; overflow: hidden; background: #000; }</style></head>
<body>
<script type="module">
import init from "./quickstart.js";
init();
</script>
</body>
</html>
```

- The `wasm-release` profile is defined in the engine's `Cargo.toml`. In your own game crate, put the same profile in the game's `Cargo.toml`. (See the "Project Setup" chapter)
- The canvas is looked up by `EngineConfiguration::canvas_id` (`mainCanvas` at first); if the page has none, the engine creates one with that id and appends it to the end of `body`.
- Browsers block module scripts and asset fetches on a page opened from `file://`. Open it through a local web server. (For example `python3 -m http.server --directory web 8000`, then `http://localhost:8000`)

## Examples

All sources are in `examples/` of the engine repository.

```bash
cargo run --example uigallery
cargo run --release --example modelviewer
```

| Example | Contents |
| --- | --- |
| `quickstart` | Same code as this chapter's first scene |
| `nodebasics` | Nodes, `Paint`, `Text`, a custom component |
| `uigallery`, `uigallery2` | Every UI widget |
| `inputgallery` | Input fields, Korean IME composition, selection, rich text, gamepad vibration test (pad A, B, X, Y) |
| `effectgallery` | 49 shader sprite effects, screen effects, trails, particles (four render shapes, attractors, shake, edge, world space) |
| `particleeffects` | Eighteen particle effects (fire, fountain, snow, rain, confetti, explosion, fireworks, stardust, embers, bubbles, vortex, magic trail, meteor shower, lightning, galaxy, swarm, volcano, warp) |
| `spriteeffects` | Sprite shaders, screen effects, and twenty-five staging effects to pick from a list |
| `uisample` | Build a screen by loading a uiasset (JSON) with UIDocument |
| `uishowcase` | VANILLA CONSOLE dashboard app (dashboard, store, settings, four component screens, theme switching, popups, toasts, context menu, drag chips, responsive layout) |
| `misctour` | Camera, path finding, dialogue system, screen shake, floating text |
| `cameratour` | Camera2D rotation tour: a slowly turning camera, drag to pan, wheel zoom around the cursor, shake, node scale tween, Indicator (the original examples/cameratour) |
| `timelineshowcase` | Timeline document playback |
| `modelviewer` | Skinned 3D (glTF, FBX), shadows, bloom |
| `ancientmountain` | Third-person mountain climb: procedural terrain with three-way texture blending, mannequin run, jump, climb and drop, six foxes, summit flags, shadow map, bloom, motion blur, option panel |
| `neonhorizon` | Neon grid terrain run: stars and meteors, a fleet, boost streaks, dust particles, bloom, chromatic aberration, film grain, filmic tone map, option panel |
| `oldface` | The original OLD FACE scene: human skin renderer (skin, eyes, hair), shadows, AO, SSS, bloom, ACES, FXAA, expression morphs and wrinkle maps (number keys for expressions) |
| `engineextras` | Outlines, progress ring, soft shade, mouse cursor, camera gestures, mouse buttons and finger input (try it by pressing) |
| `devtoolsshowcase` | Developer tools (F2): hierarchy, inspector, statistics, local storage, settings |
| `toonshowcase` | Toon 3D: basic shapes and outlines, skeletal animation of a GLB model, cel shading, 2,000 instanced rocks with off-screen culling, shadows, HDR bloom |
| `toonshading` | Cel shading of a VRM 1.0 character (MToon-style ramp, spherical face normals, bangs shadow and see-through, rim light, bloom, FXAA), expression buttons, moving Quaternius animations onto VRM bones, node constraints, orbit camera (the original examples/toonshading) |
| `toonview` | Toon inside a node rectangle (ToonView3D), 2D placed on 3D points with Camera3D, sorting of see-through parts, toon color grading |
| `toonfx` | Toon screen-space outlines and GPU effects (bursts, smoke columns, flowing marks, beams, lightning, ribbons, light points) |
| `toonpost` | Three variants of toon HDR finishing (default, multisample 4 with multi-level bloom, brightness and lit areas on the LDR path), new mark shapes and foot shade |
| `toonmaterial` | Toon material shader snippets, base color textures and decals, point lights with specular and rim, half-Lambert bands, additive hologram, planar mirror, persistent instance buffers |
| `toonstyle` | Comparing toon shading and outlines: three shades, shadows, point lights and spotlights, hard highlights, rim, matcap, screen-space outlines (half-size line variant TOON_STYLE_SCALE, per-model forms TOON_STYLE_TOGGLES), shell outlines (TOON_STYLE_SHELL) |
| `scene3d` | 3D scene file: reads `camp.scene3d.json` with `Scene3D` and shows it in a node rectangle, switches to the next camera of the scene file on a press, changes between day and evening, and puts name labels over 3D points |
| `scenewalk` | A map made of one scene file: walks on the collision in the scene file and follows a baked navigation mesh to the place you click |
| `audiotone` | Sound playback, sound effect pool, beeps |
| `gamepadlist` | List of connected gamepads |
| `uiscenelayout` | UIScene and UINode auto layout (safe area guides, margin guides, equal-width buttons, natural text size) |
| `windowshowcase` | Window stacking and a long-text confirm window, outside press and close all, screen fade, only presses the UI did not take go to play input |
| `loadingshowcase` | Loading together with AssetLoader (missing files go to the failure list), a customized loading screen, build version, a ball moved by FixedStepper |
| `asyncawait` | async/await like the original: a loading screen while the load task awaits the atlas, a story task runs in turn through wait::seconds, wait::next_frame, fade_screen_async, Promise |
| `textnodeextras` | Fitting text to a box, text with animated scale, translucent rings, arcs and segments, sprite atlas, shadow text that shares a baked image |
| `panelayout` | Split panes (Pane): toolbar, panes resized by dragging, the engine view in the right pane (a DOM element on the web, an engine node on desktop) |
| `blendmodes` | All 26 blend modes per cell: translucent images and shapes, text, nine-slice, clipping, particles, swapped shaders, translucent render targets |
| `textshaping` | Text shaping: right-to-left text (Arabic joining), synthetic italic and bold, CJK word wrapping, grapheme cluster display count, italic and underline of shadow text, DynamicFont glyph atlas |
| `scenedocument` | UI document: reads a scene file (.scene.json) in the vanilla.js visual editor format to build a node tree, then exports it again and compares |

- All assets the examples read are in this repository, under `examples/assets` and `examples/oldface_assets`. You do not need to clone another repository.
- The examples write asset paths relative to the repository root, so run them from the repository root.
- Run heavy 3D examples with `--release`. (Cargo's dev build does not optimize)

## Related Types

Engine, EngineConfiguration, Scene, SceneBase, Graphic, Rect, Colors, Vector2, ViewScaleMode
