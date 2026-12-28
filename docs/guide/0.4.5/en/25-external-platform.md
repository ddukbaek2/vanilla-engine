# Attaching an External Platform

This is how someone who wants to put vanilla-engine on a device with no standard windowing library can attach a new platform without editing the engine repository. One crate outside the engine implements the `ExternalPlatform` trait, and the game's start file plugs it into the engine. All the code in this chapter is taken from a crate that really compiles, and the same crate was changed to a windowless screen and run for a few frames to check it.

## When to use it

- The engine already supports desktop (Windows, macOS, Linux) and the web. You do not need this chapter for them.
- Use it for a device that has no standard library that makes windows for you (a place winit or glutin reaches), and where you must handle the screen, input, sound and files directly with the device's SDK. The same goes for a device whose operating system SDK is under confidential terms. Code that calls such an SDK cannot live in the engine repository, so it goes in a separate crate.
- The engine runs the loop itself. The platform only answers "give me the events" and "hand over the screen". So the order of a frame, the maximum FPS, the render scale, the canvas aspect limit and the order of suspending do not differ from device to device.

## What the engine and the platform each do

One frame runs in this order. Every function is called on the thread that plugged in the platform (the main thread), except that filling sound is called on the sound thread.

| Step | Who | What |
| --- | --- | --- |
| 1 | Engine | Waits until the turn set by the maximum FPS comes. |
| 2 | Platform | Hands over the events since the last frame with `poll_events`. |
| 3 | Engine | Tells the game the events. (input, focus, hidden, suspend, exit, screen change) |
| 4 | Engine | Runs the game's frame and draws. |
| 5 | Platform | Hands over the finished screen with `present_screen`. Vertical sync waits here. |

Do not call the engine from inside a platform function. During that time the engine is borrowing the platform, so an engine function that asks the platform back (such as `Engine::read_local_time`, `Engine::open_url` or `Engine::is_coarse_pointer`) answers with its default when called from inside.

Some things do not belong on the platform. Accounts, achievements and cloud saves belong to `PlatformService`. There are no system fonts.

## Preparing the crates

### Folders

Put the platform crate and the game crate in one workspace. Keep the engine repository checked out next to this folder. (With a git dependency, write the repository address instead of a path.)

```text
my-device/
	Cargo.toml          the workspace
	.cargo/config.toml  turns on the cfg
	myplatform/         the crate that implements ExternalPlatform
		Cargo.toml
		src/lib.rs
		src/device.rs   where the device's SDK is called. What differs per device is collected in this file
	mygame/             the game's start file
		Cargo.toml
		src/main.rs
```

### Turning on the cfg

The external branch is turned on by the cfg `vanilla_external_platform`, not by a feature. Which machine you build for has to apply once to the whole build. (A feature gets mixed in even when only one dependent crate turns it on.) With this cfg on, the desktop branch and its dependencies (winit, glutin, arboard, gilrs, cpal, sys-locale and the operating system font crates) drop out and the external branch comes in. A build without it has only the trait and the types, and has no `install_external_platform`.

`.cargo/config.toml` at the workspace root:

```toml
[build]
rustflags = ["--cfg", "vanilla_external_platform"]
```

To turn it on only for that device's target, put the same `rustflags` under `[target.<target name>]`. You can also pass it with the environment variable `RUSTFLAGS`.

Workspace `Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["myplatform", "mygame"]
```

### The platform crate's Cargo.toml

```toml
[package]
name = "my-platform"
version = "0.1.0"
edition = "2021"

[lib]
name = "my_platform"

[dependencies]
vanilla-engine = { path = "../../vanilla-engine", default-features = false }
```

- The engine crate's package name is `vanilla-engine`, and in code it is called `vanilla`.
- `default-features = false` is for building on a device with no C compiler. The engine's `tls` feature (desktop wss://) uses a cryptography library built from C. If you do not need wss:// on the device, turn it off.
- The platform crate compiles without the cfg. The only function that needs the cfg is `install_external_platform` on the game side.

### The game crate's Cargo.toml

```toml
[package]
name = "my-game"
version = "0.1.0"
edition = "2021"

[dependencies]
vanilla-engine = { path = "../../vanilla-engine", default-features = false }
my-platform = { path = "../myplatform" }

[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(vanilla_external_platform)'] }
```

The `[lints.rust]` lines tell the compiler about this cfg and stop the `unexpected_cfgs` warning. You need them only when the game's start file uses `#[cfg(vanilla_external_platform)]`.

## The functions of the ExternalPlatform trait

Implement the first five without fail. Anything else you leave out runs with the default written in the last column.

| Function | Required | When it is called | What to return | If left out |
| --- | --- | --- | --- | --- |
| `get_name` | Yes | Logs and diagnostics | The platform name. | |
| `create_screen` | Yes | Inside `Engine::new`. If it fails, `Engine::run` tries once more | The `PlatformGraphicSource` to draw with. `Err(reason text)` if it cannot be made. | |
| `read_screen_state` | Yes | After `create_screen`, when `ScreenChanged` is received, and after returning from suspend | The screen width, height, scale, safe area, and whether the finger is the primary hand. | |
| `poll_events` | Yes | Once a frame, before the engine's frame | No return value. Put the events into `event_list` in the order they arrived. Do not wait. | |
| `present_screen` | Yes | Once a frame, after drawing | `Ok(())` if handed over. On failure `Err(reason text)`, and the engine only logs it and draws the next frame. | |
| `complete_suspend` | No | After a suspend event was received and told to the game | Nothing. Tells the operating system it may suspend, and returns after the game runs again. | Returns at once. |
| `shutdown` | No | Once, after the loop ends and the platform service and sound have ended | Nothing. | Does nothing. |
| `read_gamepad_list` | No | Once a frame | The current state of the pads connected now. | An empty list. |
| `vibrate_gamepads` | No | `GamepadManager::vibrate` | Nothing. | No vibration. |
| `start_audio` | No | When the engine first uses sound, and when it becomes visible again after being hidden | `Ok(())` if sound started. | `Err`, and the game runs without sound. |
| `stop_audio` | No | Once after `start_audio` succeeded, after the loop ends and before `shutdown` | Nothing. | Does nothing. |
| `get_asset_source` | No | Once, when the platform is plugged in | The `Arc<dyn PlatformAssetSource>` that reads assets. | Files of the standard library (`StandardAssetSource`). |
| `get_storage_directory` | No | When `LocalStorage` is first read, and on every write | The save folder. | `None`, and it keeps data in memory only. |
| `read_language_tag_list` | No | Every time the language is read | The list of languages, the most preferred first. (as in `"en-US"`) | An empty list, which means the game's default language. |
| `read_local_time` | No | `Engine::read_local_time` | The `LocalTime` of that time seen in this device's time zone. | `None`, and it is read as UTC. |
| `open_url` | No | `Engine::open_url` (only http, https, mailto and tel arrive) | `true` if it handed the opening over. | `false`. |

## The body of the platform crate

Below is a `src/lib.rs` that fills in the whole table above. Everything that differs from device to device is collected in functions of the `device` module. The functions in `device.rs` are left with empty bodies here (below), and on a real device you fill them with that device's SDK.

```rust,ignore
mod device;

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vanilla::{
	ExternalPlatform, Gamepad, LocalTime, PlatformAssetFile, PlatformAssetSource, PlatformAudioRenderer, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformService,
};

use device::RawEvent;

const AUDIO_CHANNEL_COUNT: usize = 2;

pub struct MyPlatform {
	known_screen_size: (u32, u32),
	is_audio_open: bool,
}

impl MyPlatform {
	pub fn new() -> MyPlatform {
		MyPlatform {
			known_screen_size: (0, 0),
			is_audio_open: false,
		}
	}
}

impl Default for MyPlatform {
	fn default() -> MyPlatform {
		MyPlatform::new()
	}
}

impl ExternalPlatform for MyPlatform {
	fn get_name(&self) -> &str {
		"my-platform"
	}

	fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
		device::open_screen(screen_request.preferred_width, screen_request.preferred_height)?;
		self.known_screen_size = device::read_screen_size();
		Ok(PlatformGraphicSource::OpenGl(Box::new(device::find_function)))
	}

	fn read_screen_state(&self) -> PlatformScreenState {
		let (width, height) = device::read_screen_size();
		PlatformScreenState { width, height, ..PlatformScreenState::default() }
	}

	fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
		while let Some(raw_event) = device::take_raw_event() {
			match raw_event {
				RawEvent::Key { code, is_pressed } => {
					event_list.push(PlatformEvent::KeyChanged { code, is_pressed });
				}
				RawEvent::Resized => {
					event_list.push(PlatformEvent::ScreenChanged);
				}
				RawEvent::Suspend => {
					event_list.push(PlatformEvent::SuspendRequested);
				}
				RawEvent::Quit => {
					event_list.push(PlatformEvent::ExitRequested);
				}
			}
		}
		let screen_size = device::read_screen_size();
		if screen_size != self.known_screen_size {
			self.known_screen_size = screen_size;
			event_list.push(PlatformEvent::ScreenChanged);
		}
	}

	fn present_screen(&mut self) -> Result<(), String> {
		device::swap_buffers()
	}

	fn complete_suspend(&mut self) {
		device::acknowledge_suspend();
	}

	fn shutdown(&mut self) {
	}

	fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		device::read_gamepads()
	}

	fn vibrate_gamepads(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		device::vibrate(strong_magnitude, weak_magnitude, duration_milliseconds);
	}

	fn start_audio(&mut self, audio_renderer: PlatformAudioRenderer) -> Result<(), String> {
		let fill_renderer = audio_renderer.clone();
		let sample_rate = device::open_audio(Box::new(move |output: &mut [f32]| {
			fill_renderer.render_interleaved(output, AUDIO_CHANNEL_COUNT);
		}))?;
		audio_renderer.set_sample_rate(sample_rate);
		self.is_audio_open = true;
		Ok(())
	}

	fn stop_audio(&mut self) {
		if self.is_audio_open {
			self.is_audio_open = false;
			device::close_audio();
		}
	}

	fn get_asset_source(&self) -> Arc<dyn PlatformAssetSource> {
		Arc::new(PackAssetSource)
	}

	fn get_storage_directory(&self) -> Option<PathBuf> {
		device::read_save_directory()
	}

	fn read_language_tag_list(&self) -> Vec<String> {
		device::read_languages()
	}

	fn read_local_time(&self, epoch_seconds: i64) -> Option<LocalTime> {
		device::convert_local_time(epoch_seconds)
	}

	fn open_url(&mut self, _url: &str) -> bool {
		false
	}
}

struct PackAssetSource;

impl PlatformAssetSource for PackAssetSource {
	fn has_file(&self, path: &Path) -> bool {
		device::read_pack_file(path).is_some()
	}

	fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
		device::read_pack_file(path).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
	}

	fn open_file(&self, path: &Path) -> std::io::Result<Box<dyn PlatformAssetFile>> {
		let bytes = self.read_file(path)?;
		Ok(Box::new(PackAssetFile(Cursor::new(bytes))))
	}
}

struct PackAssetFile(Cursor<Vec<u8>>);

impl Read for PackAssetFile {
	fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
		self.0.read(buffer)
	}
}

impl Seek for PackAssetFile {
	fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
		self.0.seek(position)
	}
}

impl PlatformAssetFile for PackAssetFile {
	fn get_byte_length(&self) -> Option<u64> {
		Some(self.0.get_ref().len() as u64)
	}
}

pub struct MyPlatformService;

impl PlatformService for MyPlatformService {
	fn get_name(&self) -> &str {
		"my-platform-service"
	}

	fn take_user_changed(&mut self) -> bool {
		device::take_user_changed()
	}
}
```

### The empty body of device.rs

```rust,ignore
use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};
use vanilla::{Gamepad, LocalTime};

pub enum RawEvent {
	Key { code: &'static str, is_pressed: bool },
	Resized,
	Suspend,
	Quit,
}

pub fn open_screen(width: u32, height: u32) -> Result<(), String> {
	let _ = (width, height);
	Err(String::from("open_screen is not written yet"))
}

pub fn find_function(name: &CStr) -> *const c_void {
	let _ = name;
	std::ptr::null()
}

pub fn read_screen_size() -> (u32, u32) {
	(1920, 1080)
}

pub fn swap_buffers() -> Result<(), String> {
	Ok(())
}

pub fn take_raw_event() -> Option<RawEvent> {
	None
}

pub fn acknowledge_suspend() {
}

pub fn read_gamepads() -> Vec<Option<Gamepad>> {
	Vec::new()
}

pub fn vibrate(strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
	let _ = (strong_magnitude, weak_magnitude, duration_milliseconds);
}

pub fn open_audio(fill_buffer: Box<dyn FnMut(&mut [f32]) + Send>) -> Result<f64, String> {
	let _ = fill_buffer;
	Err(String::from("open_audio is not written yet"))
}

pub fn close_audio() {
}

pub fn read_pack_file(path: &Path) -> Option<Vec<u8>> {
	let _ = path;
	None
}

pub fn read_languages() -> Vec<String> {
	vec![String::from("en-US")]
}

pub fn read_save_directory() -> Option<PathBuf> {
	None
}

pub fn convert_local_time(epoch_seconds: i64) -> Option<LocalTime> {
	let _ = epoch_seconds;
	None
}

pub fn take_user_changed() -> bool {
	false
}
```

What each `device` function does:

| Function | What it does |
| --- | --- |
| `open_screen` | Creates the screen and an OpenGL 3.3 core context and makes it current on this thread. |
| `find_function` | Gives the address for an OpenGL function name. Null for a function that does not exist. |
| `read_screen_size` | The size of the screen to draw to. (physical pixels) |
| `swap_buffers` | Hands over the finished screen. |
| `take_raw_event` | Takes one event the device has stored up. |
| `acknowledge_suspend` | Tells the operating system it may suspend, and waits until the game runs again. |
| `read_gamepads`, `vibrate` | Reading pads and vibrating. |
| `open_audio`, `close_audio` | Opens and closes the sound device. Once opened, it keeps calling the fill function on the sound thread. |
| `read_pack_file` | Reads a file from the device's asset bundle. |
| `read_languages`, `read_save_directory`, `convert_local_time`, `take_user_changed` | Languages, the save folder, the time zone and a user change. |

## The screen

`create_screen` returns a function finder wrapped in `PlatformGraphicSource::OpenGl`. It is a function that returns an address when given a name, and gives null for a function that does not exist. The engine asks only once, when it builds the graphics.

A machine without OpenGL returns a device that implements `vanilla::GraphicsDevice` in `PlatformGraphicSource::Device`. The device presents the screen when it closes a frame, so `present_screen` returns only `Ok` if it has nothing to present. If the device is lost, the engine drops it and calls `create_screen` again. The rules the device must keep are in [`docs/platform/external-graphics-device.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/docs/platform/external-graphics-device.md).

What to keep in mind for the screen. The first three are for machines that draw with OpenGL:

- When the function returns, an OpenGL 3.3 core or newer context must be current on this thread. If it is not 3.3 core, the engine logs an error and `Engine::run` ends with `Err`.
- The engine draws assuming framebuffer 0 is the screen. It needs 24 bits of depth and 8 bits of stencil.
- On a device where framebuffer 0 is not the screen (a device whose screen is a separately made framebuffer), wrap only `glBindFramebuffer`, `glGetIntegerv` and `glGetFramebufferAttachmentParameteriv` when giving out function addresses, and turn 0 into your own framebuffer. The `offscreenscreen` module of `tests/externalplatform.rs` is the model for it.
- `PlatformScreenRequest` is the screen the game settings want. It holds `preferred_width`, `preferred_height`, `sample_count` (the multisample count, 0 for none) and `use_vertical_sync` (when on, `present_screen` waits). If the device fixes the size, you do not have to follow it. The real size comes from `read_screen_state`.
- `scale_factor` of `PlatformScreenState` is the number of physical pixels that one logical unit takes. For a television it is 1. A value of 0 or less, or one that is not finite, is treated as 1. `safe_area_insets` are logical coordinates in the order top, right, bottom, left, and `is_touch_first` is whether the primary hand is a finger. (`Engine::is_coarse_pointer`)
- When the size or the scale changes, raise `PlatformEvent::ScreenChanged`. The engine reads `read_screen_state` again and calls the scene's `resize`.

## Events

`poll_events` is called once a frame. `event_list` always comes in empty, so put in the events since the last call in the order they arrived. Do not wait. Coordinates are physical pixels of the screen with the origin at the top left.

| Event | When to raise it | What the engine does |
| --- | --- | --- |
| `ScreenChanged` | The size, scale or safe area changed | Reads the screen state again and calls the scene's `resize`. |
| `VisibilityChanged { is_visible }` | The screen was hidden or shown again | `PageEvent::Hidden`, `Visible` and the scene's `on_page_visibility_restored`. Raised only when it changes. |
| `FocusChanged { is_focused }` | Input focus was gained or lost | `PageEvent::Focused`, `Blurred`. On loss, held inputs are passed on as released. |
| `SuspendRequested` | The operating system is about to suspend | Runs the steps in "Suspending and resuming" below. |
| `ExitRequested` | An exit is wanted | The same as `Engine::exit_application`. |
| `KeyChanged { code, is_pressed }` | A key was pressed or released | `code` is a W3C `KeyboardEvent.code` name. (`"KeyA"`, `"Enter"`, `"ArrowLeft"`) |
| `MouseMoved { x, y }` | The mouse cursor moved | Changes only the position. The amount of movement is raised separately. |
| `MouseDelta { x, y }` | Relative mouse movement | In physical pixels, with right and down positive. The engine divides by the scale and accumulates it. |
| `MouseButtonChanged { button, is_pressed }` | A mouse button | Passes on to touch as well, as the original does. |
| `MouseWheel { x, y }` | The wheel | Values in the same direction as the browser's `WheelEvent`. |
| `TouchChanged { identifier, phase, x, y }` | A finger | `identifier` stays the same while it is touching. `phase` is `Started`, `Moved`, `Ended` or `Cancelled`. |

`PlatformEvent` is an enum that can gain values (`#[non_exhaustive]`). The platform only builds and pushes events, and when you `match` on one that comes back, take the remaining variants with `_`.

## Gamepads

`read_gamepad_list` is called once a frame. It gives only the current state of the pads connected now. The engine knows connections and disconnections by comparing with the previous list.

- The index in the returned list is the pad's slot. An empty slot is `None`. A pad's slot does not change while it stays connected.
- One pad is a `Gamepad`. Build it with `Gamepad::create(index, id)` and fill in `buttons` and `axes`. The buttons and axes follow the order of the W3C Standard Gamepad (17 buttons, 4 axes).
- Axis values run from -1.0 to 1.0, and the `value` of a button from 0.0 to 1.0.
- `vibrate_gamepads` vibrates every connected pad. When `duration_milliseconds` is 0, it stops the previous vibration.

## Sound

The engine mixes the sound, and the platform only fills samples through the handle it receives.

1. When the engine first uses sound, it calls `start_audio(audio_renderer)`. It also calls it to wake the sound when the screen becomes visible again after being hidden.
2. The platform opens the device and reports the device's sample rate with `audio_renderer.set_sample_rate(sample_rate)`. Report it before this function returns. If you do not, it is taken as 48000.
3. Every time the device asks for samples on the sound thread, call `audio_renderer.render_interleaved(output, channel_count)`. `output` is `f32` samples with the channels interleaved. This function does not wait, and if the engine is holding it for a moment it fills quiet sound.
4. When the loop ends, `stop_audio` is called once before `shutdown`. After it returns, do not call `render_interleaved`.

`PlatformAudioRenderer` can be cloned and handed to the sound thread. The platform decides the priority of the sound thread. If you do not implement `start_audio`, it is an `Err` and the game runs without sound. If you start again while sound is already playing, the engine blocks it.

## Fonts, languages, files and saves

### Fonts

There are no system fonts. The game supplies fonts: `default_font_bytes` (bytes) and `default_font_paths` (paths read through the asset source) of `EngineConfiguration`, and fonts uploaded with `FontAsset`. Text with a font name that was not uploaded is drawn with the default font, and if there is no default font, with the first font uploaded. If there is no font at all, it tells you once and does not crash.

### Languages

The order `read_language_tag_list` gives is the engine's system language. It is called every time the language is read, so do not do heavy work in it. If you leave it out, it is an empty list, and then the game's default language is used.

### Asset files

Everything that is read by path, from images, fonts, text, sounds and streaming sounds to checking whether a file exists, goes through the `PlatformAssetSource` that `get_asset_source` gave. If the assets live somewhere that is not a file (the device's bundle file, memory), implement all three: `has_file`, `read_file` and `open_file`. If you implement only one, the others run on files of the standard library. The `PlatformAssetFile` that `open_file` returns is `Read`, `Seek`, `Send` and `Sync`, and gives its length with `get_byte_length` if it knows it. The sound streaming thread calls it too, so build `PlatformAssetSource` so that it may be called from several threads.

### Saves

`LocalStorage` writes to `localstorage.json` directly under the folder of `get_storage_directory`. If the folder does not exist, it makes it. If the game set a folder with `LocalStorage::set_storage_directory`, that comes first. If you give `None`, it keeps data in memory only and loses it at the end, and `LocalStorage::is_memory_fallback` becomes `true`. The game finishes saving inside `Hidden`, so the folder must be a place you can write to.

### Time and addresses

`read_local_time(epoch_seconds)` takes the seconds since 1970-01-01 0:00 (UTC) and gives the `LocalTime` seen in this device's time zone. If `None`, it is read as UTC. `open_url` gives `false` on a device that cannot open outside addresses.

## Suspending and resuming

When the operating system is about to suspend the game, the platform raises `SuspendRequested`. The engine suspends only between frames, and runs these steps.

1. Tells the game `PageEvent::Hidden`. The game finishes saving here. No frame runs after this.
2. Stops the mixer.
3. Calls the platform's `complete_suspend`. The platform tells the operating system it may suspend, and returns after the game runs again. During this time the engine does not call the drawing functions, and fills the sound handle with quiet sound. So do not call GL either until you return from `complete_suspend`.
4. On return, tells the game `PageEvent::Visible` and the scene's two restore functions (`on_page_visibility_restored`, `on_page_process_restored`), and reads the screen state again. A size that changed during the suspend does not need to raise `ScreenChanged`.

For a device whose screen state can change between suspending and resuming, it is enough for `read_screen_state` to always give the current value.

## User changes (PlatformService)

When the user signed in on the device changes outside the game (signed out, or changed to another user), it is `PlatformService`, not `ExternalPlatform`, that announces it. `ExternalPlatform` handles the screen, input and sound, and `PlatformService` is a separately plugged in trait that handles accounts, achievements and cloud saves. You may implement the two in the same crate or split them.

When `PlatformService::take_user_changed` gives `true`, the engine tells the game `PageEvent::UserChanged`. Implement it so that reading it clears it, and `get_signed_in_user` gives the current user. `MyPlatformService` above is the smallest implementation. The place where the service is plugged in is the start file in the next section. How a game uses it is in "Platform services" in the "Storage" chapter.

## The game's start file

```rust,ignore
#[cfg(vanilla_external_platform)]
use vanilla::{install_external_platform, Color, Engine, EngineConfiguration, Graphic, Rect, Scene, SceneBase};

#[cfg(vanilla_external_platform)]
struct GameScene {
	scene_base: SceneBase,
}

#[cfg(vanilla_external_platform)]
impl Scene for GameScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn pre_draw(&mut self, graphic: &mut Graphic) {
		let view_manager = Engine::get_engine().unwrap().get_view_manager();
		let canvas_native_size = view_manager.get_canvas_native_size();
		view_manager.apply_canvas_native_rect(graphic);
		graphic.set_fill_color(Color::create(0.1, 0.2, 0.4, 1.0));
		graphic.draw_rect(Rect::create(0.0, 0.0, canvas_native_size.x, canvas_native_size.y));
	}
}

#[cfg(vanilla_external_platform)]
fn main() {
	// 1. Install the platform first, once, on this thread.
	install_external_platform(Box::new(my_platform::MyPlatform::new()));
	// 2. Create the engine. create_screen is called inside.
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("My Game");
	let engine = Engine::new(engine_configuration);
	// 3. Optional: install the service that owns accounts and achievements.
	if let Err(error) = engine.set_platform_service(Box::new(my_platform::MyPlatformService)) {
		eprintln!("{}", error);
	}
	// 4. Run the loop. A failure comes back as Err.
	if let Err(error) = engine.run(Box::new(GameScene { scene_base: SceneBase::new() })) {
		eprintln!("{}", error);
	}
}

#[cfg(not(vanilla_external_platform))]
fn main() {
	eprintln!("build with --cfg vanilla_external_platform");
}
```

- Call `install_external_platform` once, on the same thread, before `Engine::new`. If something was plugged in before, it is discarded. If you call `Engine::run` without plugging one in, it ends with `Err`, and the reason text contains `install_external_platform`.
- The platform's `get_asset_source` is asked once at this time.
- `create_screen` is called inside `Engine::new`. If it cannot be made, the reason is left in the engine log, and `Engine::run` calls it once more. If it still cannot be made, `run` ends with that reason.
- Plug the service in with `Engine::set_platform_service`. When the loop ends, the engine removes the service.
- A build with this cfg on has `install_external_platform`, and a build without it does not. For a game that is built for desktop and the web as well, split it with `#[cfg(vanilla_external_platform)]` in the start file.

## How to check

### Compile

Call it at the workspace root. The cfg is turned on by `.cargo/config.toml`.

```text
cargo check --workspace
```

Both crates must have 0 errors. Called without the cfg (`--config 'build.rustflags=[]'`), the platform crate compiles as it is, and the game crate keeps only the notice line of its start file.

### The fake platform test

`tests/externalplatform.rs` in the engine repository checks the external branch with a fake platform that runs without a window. It gives a macOS windowless OpenGL context (CGL) as the screen, and raises events every frame as a written script says. It runs only on macOS, and on other operating systems and in builds without the cfg it is an empty `main`.

```text
cargo test --test externalplatform --config 'build.rustflags=["--cfg","vanilla_external_platform"]' --target-dir <separate folder>
```

The script makes keys, mouse, fingers, wheel, focus, hidden, suspending and resuming, screen changes and exit reach the game in order, runs twice, and checks that the log and the screen are the same down to the byte. It also checks gamepads, sound, text, languages, files and saves, suspending and the maximum FPS. The engine is one per process, so each scenario starts itself as a child process.

To run the same test on your own platform, put your platform in the place of `FakePlatform` in this file. If you change `open_screen`, `find_function` and `swap_buffers` of `device.rs` to a windowless context and make `take_raw_event` give events as the script says, you can run this chapter's crate on a Mac as it is. The crate of this chapter was changed that way too, a `Quit` event was given on the seventh call, five frames were drawn and handed over, and it ended with no error.

### Compile and dependency checks of the engine repository

Run `tools/checkexternalplatform.sh` in the engine repository. It checks two things.

1. It compiles for a Windows target with the external cfg. (`cargo check --target x86_64-pc-windows-msvc --no-default-features`; a Windows target is used as a sample because desktop Windows code easily comes along with it)
2. The dependency list (`cargo tree`) of the external cfg has none of winit, glutin, gilrs, cpal, arboard, sys-locale, objc2 and windows. It is checked on the three targets macOS, Windows and Linux. On a Mac without the cfg those dependencies must be there, or the check was empty.

On your own crate's side too, check with `cargo tree --workspace` that the same dependencies do not leak in. If the platform crate pulls in a crate such as winit, there is no point in using the external branch.

## The order for attaching it the first time

Do not do everything at once. If you attach it in this order, you know right away where you got stuck.

1. Make the workspace and the two crates, leave `device.rs` as the empty body, and get `cargo check --workspace` to pass. (You may also start by taking this chapter's crate as it is.)
2. Fill in `open_screen`, `find_function` and `swap_buffers`. When the one color the game's scene paints appears on screen, attaching the screen is done.
3. Fill in `read_screen_size` and `ScreenChanged`. Check that the screen is right even when the size changes.
4. Pass keys and exit with `take_raw_event`. Check that the loop ends with the exit event.
5. Add the inputs one at a time. (mouse, fingers, gamepads)
6. Fill in asset reading and the save folder. Check that images and fonts appear and that saving works.
7. Fill in sound. Check that nothing waits on the sound thread.
8. Fill in suspending and resuming. Check that after suspending and coming back, the screen, sound and saves carry on.
9. Fill in user changes, languages and time.

## Common symptoms and their causes

| Symptom | Cause | Where to fix |
| --- | --- | --- |
| `Engine::run` ends with `Err` and the reason has `install_external_platform` | The platform was not plugged in, or was plugged in on a different thread from `Engine::new` | In the start file, plug it in before `Engine::new`, on the same thread. |
| A compile error saying `install_external_platform` does not exist | This is a build without the cfg `vanilla_external_platform` | Look at `rustflags` in `.cargo/config.toml`. Delete the target folder and build again. |
| The error text says "the platform ... could not make the screen" | `create_screen` returned `Err` | The reason text of the `Err` is attached as it is. Look at why making the context failed. |
| "There is no OpenGL 3.3 core" | The context you made current is below 3.3 core | Ask for a 3.3 core profile in `open_screen`. |
| The screen is black, or shows only in one corner | Framebuffer 0 is not the screen | The wrapping of the three functions in the "The screen" section, or the size from `read_screen_state` differs from the real screen. |
| The front and back of 3D objects are wrong, or masks do not work | The screen has no depth or stencil buffer, or too little | Make it with 24 bits of depth and 8 bits of stencil. |
| The game is always drawn at the same size | The size changed but `ScreenChanged` was not raised | Compare sizes in `poll_events` and raise it, or raise it from the device event. |
| Input is one beat late | `poll_events` waits or stores events up | Do not wait, and put in everything that has piled up now. |
| A key stays pressed | `FocusChanged { is_focused: false }` was not raised when focus was lost | Raise this event when focus is lost. The engine releases the held inputs. |
| There is no sound | `start_audio` is not implemented or returned `Err` | Check that `start_audio` gives `Ok`. |
| The pitch or speed of sound is wrong | The sample rate was not reported with `set_sample_rate` (it is taken as 48000) | Report the device's real sample rate. |
| Sound breaks up or has noise | Something that waits (files, locks, allocation) is done on the sound thread | Inside the fill function, call only `render_interleaved`. |
| No text appears | The game did not supply a font | Supply a font with `default_font_bytes` or `FontAsset`. |
| Saves are not there on the next run | `get_storage_directory` is `None` | Check whether `LocalStorage::is_memory_fallback` is `true`. Give a folder you can write to. |
| The game dies when coming back from suspend | GL was called before `complete_suspend` returned | Do not call GL in between. After returning, check that the context is alive. |
| An engine function called inside a platform function (such as `Engine::read_local_time`) answers with its default | While the engine is borrowing the platform, functions that ask the platform back give defaults | Do not call the engine inside platform functions. The platform reads the values it needs directly. |
