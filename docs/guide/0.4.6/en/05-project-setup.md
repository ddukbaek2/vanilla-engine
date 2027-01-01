# Project Setup

This chapter covers adding the engine to a game crate as a dependency, feature flags and build profiles, the project folder layout and asset folders, the smallest `main.rs`, and running on desktop and building for the web. It ends with a section on moving a game to a new engine version.

## Engine Dependency

The engine is a single crate, used together with a small crate that chooses the graphics API of the operating system. Add them to the game's `Cargo.toml`.

```toml
[package]
name = "mygame"
version = "0.1.0"
edition = "2021"

[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

- The crate name is `vanilla-engine`, and the name used in code is `vanilla`. (`use vanilla::{Engine, Scene};`)
- `vanilla-engine-nativegraphics` provides the one line `vanilla_nativegraphics::install()` for the start file. It brings in the Metal backend on macOS and the DirectX 12 backend on Windows. A game that will only draw with OpenGL can leave it out. (The "Graphics Backends" chapter)
- The reflection macro is in a separate crate (`vanilla-engine-macros`), but the engine re-exports it as `vanilla::reflect`. A game does not add it separately.
- A git dependency fetches the repository's default branch. To pin a version, use Cargo's `branch`, `tag` or `rev` keys. Give the same one to both dependencies.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine", tag = "v0.4.6" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine", tag = "v0.4.6" }
```

To use an engine repository cloned next to your game while changing it, point to it with `path`.

```toml
[dependencies]
vanilla-engine = { path = "../vanilla-engine" }
vanilla-engine-nativegraphics = { path = "../vanilla-engine/backends/native" }
```

## New Project Template (tools/projecttemplate)

Copy `tools/projecttemplate` from the engine repository and you have a game crate that runs right away.

```bash
cp -R tools/projecttemplate ../mygame
cargo run --manifest-path ../mygame/Cargo.toml
```

- After copying, change `name` in `Cargo.toml` to the name of your game. To pin the engine version, add `tag = "v0.4.6"` to both dependencies.
- `main.rs` is one empty scene and contains one line that chooses the graphics API (`vanilla_nativegraphics::install`) and one line for the initial quality level (`quality_level`). The "Engine and Scene Lifecycle" chapter covers quality levels.

## Feature Flags

| Feature | Default | What it does |
| --- | --- | --- |
| `tls` | On | The desktop `WebSocketClient` opens `wss://`. (ewebsock's tls, rustls with the ring crypto provider) The web uses the browser's WebSocket, so it is unaffected |

Turned off with `default-features = false`, the desktop opens only `ws://`. Because ring builds C code, also turn it off when checking the Windows target on a Mac without Windows C headers.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine", default-features = false }
```

```bash
rustup target add x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc --no-default-features
```

## Build Profiles

The `[profile.release]` and `[profile.wasm-release]` in the engine's `Cargo.toml` apply only when the engine repository itself is the top-level build. Cargo does not read the profiles of dependency crates, so to use the same settings, copy them into the game's `Cargo.toml`.

```toml
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"

[profile.wasm-release]
inherits = "release"
strip = false
```

- `release` optimizes everything as one unit and strips debug symbols.
- `wasm-release` is the same as `release` but keeps symbols so wasm-bindgen can read the wasm feature information. wasm-bindgen does the size reduction. (`--remove-name-section` drops the function name section and `--remove-producers-section` drops the producers section. To see function names in browser error stacks, build without these two flags)
- Desktop AVIF images are decoded with rav1d. rav1d is slow at opt-level 0 (one 1600 x 1200 image takes 2.9 seconds in a dev build, 0.9 seconds with only rav1d at opt-level 3), so optimizing just rav1d is recommended even in dev builds.

```toml
[profile.dev.package.rav1d]
opt-level = 3
```

## Project Folder Layout

The engine does not impose a layout. Below is one example.

```text
mygame/
	Cargo.toml
	src/
		main.rs
	assets/
		images/
			logo.png
	web/
		index.html
```

| Location | Use |
| --- | --- |
| `src/main.rs` | Entry file. Creates the engine configuration and calls `Engine::run` with the first scene |
| `assets/` | Asset folder. Desktop points to it with `EngineConfiguration::asset_directory_paths`, the web with `asset_base_url` |
| `web/` | Output location of the web build. Put `index.html` next to the `.js` and `.wasm` produced by wasm-bindgen |

## Asset Folders

Assets are requested by paths relative to the asset folder (such as `"images/logo.png"`). The same game code finds them like this on each platform.

| Platform | How it finds them |
| --- | --- |
| Desktop | Checks the candidates in `asset_directory_paths` from the front and reads from the first candidate that has the file. If none has it, the path is based on the first candidate; with no candidates, the relative path is used as is |
| Web | Fetches the URL made by joining `asset_base_url` and the relative path. When empty (the default), it is a URL relative to the page |

Relative candidates on desktop are based on the working directory at run time. `cargo run` keeps the directory it was called from as the working directory, so to cover opening the executable from elsewhere you can also add the folder next to the executable as a candidate.

```rust
use std::path::PathBuf;
use vanilla::{Engine, EngineConfiguration};

let mut engine_configuration = EngineConfiguration::new();
let mut asset_directory_paths = vec![PathBuf::from("assets")];
if let Ok(executable_path) = std::env::current_exe() {
	if let Some(executable_directory) = executable_path.parent() {
		asset_directory_paths.push(executable_directory.join("assets"));
	}
}
engine_configuration.asset_directory_paths = asset_directory_paths;
let engine = Engine::new(engine_configuration);
assert_eq!(engine.resolve_asset_path("images/logo.png"), PathBuf::from("assets/images/logo.png"));
```

`Engine::resolve_asset_path` returns the path actually read on desktop. In this example no candidate has the file, so the path based on the first candidate comes out.

## The Smallest main.rs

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
		let engine = Engine::get_engine().unwrap();
		engine.get_view_manager().apply_view_rect(graphic);
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw(graphic);
		graphic.set_fill_color(Colors::VANILLA);
		graphic.draw_rect(Rect::create(40.0, 40.0, 240.0, 120.0));
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("My Game");
	engine_configuration.reference_resolution_size = Vector2::create(1280.0, 720.0);
	engine_configuration.auto_resize_on_window_resize = true;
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

- Call `vanilla_nativegraphics::install` once, before `Engine::new`, on the main thread. Without this line, the desktop draws with OpenGL.
- `Graphic`'s transform returns to identity at the start of every frame. Drawn as is, coordinates are actual pixels of the drawing buffer.
- Calling `ViewManager::apply_view_rect` in `pre_draw` switches the following drawing to view coordinates. (0, 0) is the top left of the view, and the bottom right is `ViewManager::get_view_size`.
- This example paints no background, so the screen stays the black cleared at the start of the frame. To fill the background color to the window edges, call `SceneBase::draw_scene_background`. (It sets view coordinates after filling)
- Calling `self.scene_base.draw(graphic)` in the overridden `draw` also draws the scene's node tree.
- Reference resolution, view scale modes and the order of scene hooks are in the "Engine and Scene Lifecycle" chapter.

## The tools that bake shaders

To develop with Metal and DirectX 12, install the tools once per machine. Run the last line at the root of the engine repository.

```bash
# macOS
brew install glslang spirv-cross
# Windows
winget install KhronosGroup.VulkanSDK Microsoft.DirectX.ShaderCompiler
# Both, from the engine repository
cargo install --path tools/shaderbaker
```

- A debug build (`cargo run`) finds the tools in `PATH` and bakes a shader it has not seen on the spot. What it bakes stays in the temporary folder and is read directly from the next run.
- If any of the tools is missing and there is no shader pack, the engine writes the reason to standard error and draws with OpenGL. The game still runs.
- A release build (`cargo run --release`) does not look at `PATH`. Ship a shader pack, or give the location of the tool with `VANILLA_SHADER_BAKER`. (The "Graphics Backends" chapter)
- Linux and the web have nothing to install.

## Running and Shipping on Desktop

```bash
cargo run
cargo run --release
cargo build --release
```

- The release executable is created in `target/release/`. Ship the asset folder along with the executable and make `asset_directory_paths` point to it.
- A game that calls `vanilla_nativegraphics::install` ships the shader pack `shaders.shaderpack` with it on macOS and Windows. Put it next to the executable or in `Contents/Resources` of a macOS app bundle. Without it, the game runs on OpenGL. (The "Shader Baking" chapter)
- Window settings are fields of `EngineConfiguration`.

| Field | Default | Meaning |
| --- | --- | --- |
| `title` | The engine's Korean name | Window title |
| `window_size` | `Vector2::zero()` | Initial window size (logical size, 0 means the reference resolution) |
| `is_resizable` | `true` | Whether the window can be resized |
| `use_vertical_sync` | `true` | Vertical sync |
| `window_icon_path` | `""` | Window icon PNG (relative to the asset folder, empty means the default icon) |
| `default_font_paths` | Empty list | Default font files. When empty, operating system fonts are searched in the order of the original's system font names |

## Web Build

You need the `wasm32-unknown-unknown` target and the wasm-bindgen command-line tool. The version of the wasm-bindgen command-line tool must match the `wasm-bindgen` crate version locked in `Cargo.lock`.

```bash
rustup target add wasm32-unknown-unknown
cargo build --profile wasm-release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir web target/wasm32-unknown-unknown/wasm-release/mygame.wasm
```

`web/index.html`:

```html
<!doctype html>
<html>
<head><meta charset="utf-8"><style>html, body { margin: 0; overflow: hidden; background: #000; }</style></head>
<body>
<script type="module">
import init from "./mygame.js";
init();
</script>
</body>
</html>
```

- Place assets where the page reaches them at the URL joined with `asset_base_url`. To use the same paths in game code (`"images/logo.png"`) on both platforms, set `asset_directory_paths` to `assets` on desktop and `asset_base_url` to `"assets/"` on the web, and copy the assets into `web/assets/`.
- The canvas is looked up by `canvas_id` (`mainCanvas` at first); if missing, the engine creates one with that id and appends it to the end of `body`. To use a canvas already in the page, give it the same id.
- Browsers block module scripts and asset fetches on a page opened from `file://`, so open it through a local web server.

Fields used only on the web:

| Field | Default | Meaning |
| --- | --- | --- |
| `canvas_id` | `"mainCanvas"` | Id of the canvas to draw in |
| `asset_base_url` | `""` | Prefix for asset URLs |
| `default_font_url` | `""` | Default font URL. Fetched when `default_font_bytes` is not set. When empty, nothing is fetched and the browser's system font is used |
| `resume_audio_on_touch_end` | `false` | Whether `touchend` and `pointerup` also count as user gestures that wake the audio |

## Moving to a New Engine Version

When you switch to a new engine version, go through this section in order. The full list of changes for each version is in [`UPDATE.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/UPDATE.md) in the repository.

1. In the engine dependency in your game's `Cargo.toml`, change `tag` to the new version and run `cargo update -p vanilla-engine`. Change the `tag` of `vanilla-engine-nativegraphics` as well.
2. Compile. Most of what needs fixing shows up as compile errors. Find the type named in the error in the tables below.
3. Look at what compiles but can change the picture.
4. Capture the same screen on both versions and compare. How to capture is in "Frame capture for verification" in the "Developer Tools" chapter.
5. If the game ships a shader pack, record and bake its shaders again. (The "Shader Baking" chapter)

Two habits make moving up easier. Import names from the top of the crate, as in `vanilla::LitMaterial`. Module paths (`vanilla::graphics3d::...`) can move from version to version. For option structs, write only the fields you use and end with `..Type::default()`. Then adding fields leaves nothing to fix.

### Moving to 0.4.6

Most 0.4.5 games have nothing to change. These are the places where added fields or variants can cause a compile error.

| Type | What to do |
| --- | --- |
| `QualityValues` | If you wrote every field, add `..QualityValues::default()` |
| `QualityItem`, `QualityValue` | Add `FoliageDensityScale` or a catch-all arm (`_`) to an exhaustive `match` |
| `JointType2D`, `JointType3D` | Add `Motor` and `Mouse` to an exhaustive `match` |

These compile but behave differently.

- The low quality level draws only half of the foliage that takes the density scale.
- Exclusive fullscreen returns `true` on Wayland too, and on macOS you can switch to another app.
- The scene error code `asciiFbx` is gone, and FBX older than 7.0 is `oldFbx`.

### Moving to 0.4.5

A 0.4.4 game has nothing to change in order to move. The desktop draws with OpenGL as before. To switch to the graphics API of the operating system, do three things.

1. Add `vanilla-engine-nativegraphics` to the dependencies and call `vanilla_nativegraphics::install()` before `Engine::new`.
2. If the game calls GL functions directly, run it with `VANILLA_GRAPHICS_DEVICE=opengl-explicit` to find the places that will be refused. ("Code that calls GL directly" in the "Graphics Backends" chapter)
3. Rebuild the renderers, meshes, shaders and render targets the game built on `GraphicContextEvent::Restored`. ("Rebuilding after the device is lost" in the "3D" chapter) A game that also ships for the web should already be doing this.

Some places can look different from 0.4.4 because they were fixed to be correct.

- 3D that was not drawn with AMD drivers on Windows is now drawn. The precision written on samplers is removed from the shaders handed to desktop OpenGL. This covers shaders the game wrote too.
- On the web, images, uploaded fonts, `ScreenEffect`, `HeatHazeEffect` and `ToonView3D` no longer disappear or break after a WebGL context is lost and restored. In return, memory on the web grows by the size of the image files.
- On desktop machines that cannot draw to float color targets, the light of environment maps and probes is no longer dark.

### Moving to 0.4.4

These are the types that gained fields or variants and can cause compile errors. Code that built them by writing every field behaves as before once you add the right-hand column.

| Struct that gained fields | What to add |
| --- | --- |
| `ToonDrawOptions` | `..ToonDrawOptions::default()` |
| `LineDrawOptions` (old name `ToonLineDrawOptions`) | `..LineDrawOptions::default()` |
| `ToonTextureOptions`, `ToonPointLight` | `..ToonTextureOptions::default()`, `..ToonPointLight::default()` |
| `ToonMeshArrays`, `ToonOutlineOptions`, `ToonMaterialRange` | `default()` of that type, as in `..ToonMeshArrays::default()` |
| `ToonGlbReadOptions` | `..ToonGlbReadOptions::default()`. Code that built it as a constant writes `is_material_followed: false` |
| `ToonProgramPrewarmOptions`, `PostProcessStackPrewarmOptions` | `default()` of that type |
| `RenderTargetOptions`, `PostProcessStackOptions` | `default()` of that type |
| `QualityValues` | `..QualityValues::default()` |
| `MaterialDescription` | `..LitMaterial::create_default_description()` |
| `MeshDescription`, `FbxMaterial` | `vertex_colors: None`, `opacity: 1.0` |
| `AnimationChannel`, `ToonAnimationChannel` | `interpolation: AnimationInterpolation::Linear`, `is_cubic_spline: false` |

| Enum that gained variants | New ones |
| --- | --- |
| `PageEvent`, `PlatformType` | `UserChanged`, `Console` |
| `QualityItem`, `QualityValue` | Nine items: environment reflections, probes, lightmaps, the method of ambient occlusion, depth rim |
| `ToonProgramKind`, `ShaderPass` | `FakeShadow`, `HairShadow`. `ShaderPass` also gets `Subsurface` |
| `IndirectSource` | `Environment` |

Add the new variants, or a catch-all arm (`_`), to any `match` that must cover every variant. The length of `QualityItem::ALL` also grew to 46. If you wrote that length in an array type, take it as `&[QualityItem]` instead.

These changed in name or meaning.

| What you used | What to do |
| --- | --- |
| Names under `vanilla::experimental::savegame` | Removed. Use them from the top of the crate, as in `vanilla::SaveGameManager` |
| The name `Material` for the PBR material | Change it to `LitMaterial`. Both names are still the same type, so leaving it works. In a later version `Material` becomes the name of the base of all materials (today's `MaterialBase`) |
| `set_depth_write(false)` and `set_render_queue` written on a skinned model's material | 0.4.3 only stored them. `SkinnedModelRenderer` and `HumanSkinRenderer` now follow them. Check the values |
| `set_cull_mode` written on a `ToonMaterial` | Toon drawing now follows it. If you wrote `Front` or `Off`, back faces show |
| Code that draws shadow depth by hand | Call `ShadowMap::update_light_matrix` and `ShadowAtlas::update_lights` before `begin_render`. The receiving side reads the lights as they were when `begin_render` was called |

Some places can also look different from 0.4.3 because they were fixed to be correct.

- The edges and joined lines of translucent colors no longer paint over themselves at the bends, and the outside of a bend over 90 degrees is pointed.
- The seams of translucent nine-slice images are not painted twice.
- On desktop, joined full-width marks (such as "）。") are narrowed by half a cell, as on the web. The width and line breaks of such text change.
- On macOS the font weight is read from the value in the font file. Regular Hiragino Sans becomes one step heavier.
- The glTF `STEP` and `CUBICSPLINE` animations move as the file says. 0.4.3 joined everything with straight lines.
- In draws that use two-sided materials and an alpha cutoff, a scene with the screen space outline or ambient occlusion on draws the lines and the darkening in the same shape as the body.

## Cautions

- Profiles in the engine's `Cargo.toml` do not carry over to the game build. Put the release settings and `wasm-release` in the game's `Cargo.toml`.
- The engine and `vanilla-engine-nativegraphics` must be the same version. If you change only one `tag`, two copies of the engine come in and `install` does not reach the one the game uses.
- Relative desktop asset folder paths are based on the working directory at run time. Opening the executable from another location may fail to find assets.
- The engine ships and fetches no font of its own. The default of `default_font_url` is an empty string (same as the original `defaultFontUrl`). Give a game font with one of `default_font_url`, `default_font_bytes` or `FontAsset`.
- `title` is the desktop window title. On the web this field is not written to the document title at startup, so set it with `<title>` in `index.html` or call `Engine::set_title` at run time.
- When checking the Linux target, cpal's alsa-sys and gilrs's libudev-sys call pkg-config. To check on a Mac, pass a pkg-config that prints empty flags through `PKG_CONFIG` and check with `PKG_CONFIG_ALLOW_CROSS=1`.

## Related Types

Engine, EngineConfiguration, Scene, SceneBase, ViewManager, Graphic, Colors
