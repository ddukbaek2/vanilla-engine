# Graphics Backends

A desktop game draws with OpenGL at first. Add one line to the start file and it draws with the operating system's own graphics API: Metal on macOS, DirectX 12 on Windows and Vulkan on Linux. This chapter covers choosing a backend, what each backend needs, what happens on machines that cannot use it, and the environment variables for checking. The game's drawing code is the same on every backend.

## Choosing with one line

Add the crate `vanilla-engine-nativegraphics` to the dependencies. It is in the same repository as the engine.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

Call `install` once in `main`, before `Engine::new`.

```rust,no_run
use vanilla::{Engine, EngineConfiguration, Scene, SceneBase};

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
}

fn main() {
	vanilla_nativegraphics::install();
	let engine = Engine::new(EngineConfiguration::new());
	let main_scene = MainScene {
		scene_base: SceneBase::new(),
	};
	if let Err(error) = engine.run(Box::new(main_scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
```

| Target | With `install` | Without it |
| --- | --- | --- |
| macOS | Metal | OpenGL 3.3 |
| Windows | DirectX 12 | OpenGL 3.3 |
| Linux | Vulkan 1.1 | OpenGL 3.3 |
| Web | WebGL2 | WebGL2 |

- It compiles on every target, so there is no need for `cfg`. On a target with nothing to choose, it does nothing.
- The two dependencies must be the same version. When you pin a version, give both the same `tag`. (The "Project Setup" chapter)
- `install` does not build the device right away. It only hands over how to build it, and the engine builds the device after it opens the window.

## The tools that bake shaders

OpenGL and the web compile the shader source as it is. Metal, DirectX 12 and Vulkan draw with shaders translated beforehand. So one of these two has to be there.

- A released game: a shader pack shipped with the game. (The "Shader Baking" chapter)
- A development machine: the baking tools. A debug build of the game bakes a shader it has not seen on the spot and uses it.

Install the tools once per machine. Run the last line at the root of the engine repository.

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

A debug build looks for `shaderbaker` in `PATH`. It is used only when every program that `shaderbaker` calls (glslang and spirv-cross, and dxc too for DirectX 12) is also in `PATH`. If any of them is missing and there is no pack, the game writes the reason to standard error and runs on OpenGL. People who have not installed the tools can still run the game.

A release build (`--release`) does not look at `PATH`. Ship a pack, or during development give the location of the tool with `VANILLA_SHADER_BAKER`.

```bash
VANILLA_SHADER_BAKER="$(command -v shaderbaker)" cargo run --release
```

Baked shaders stay in `vanilla-shader-cache` in the temporary folder and are read directly from the next run. To keep them in another folder, set `VANILLA_SHADER_CACHE`.

## What each backend needs

| Backend | Crate | Function to call | Operating system | GPU required | Bake target |
| --- | --- | --- | --- | --- | --- |
| Metal | `vanilla-engine-metal` | `vanilla_metal::install` | macOS | macOS 11 or later, on a Mac that supports Metal | `msl`, `metallib` |
| DirectX 12 | `vanilla-engine-directx12` | `vanilla_directx12::install` | Windows | Feature level 11_0 and shader model 6.0 | `dxil` |
| Vulkan | `vanilla-engine-vulkan` | `vanilla_vulkan::install` | Linux, Windows | Vulkan 1.1 | `spirv` |
| OpenGL | Built into the engine | None | macOS, Windows, Linux | OpenGL 3.3 core | None |

- Window size and scale, vertical sync and multisampling follow the game's settings on every backend.
- On macOS, 2D images match between OpenGL and Metal within 1 per channel. In 3D, points whose size is not a whole number and the pixels on edges shared by neighboring triangles differ. For those pixels, Metal matches vanilla.js running in Chrome.
- DirectX 12 does not accept ETC2 and ASTC compressed textures. Give `CompressedTexture::select_format` the BC formats as well. (The "3D" chapter)
- DirectX 12 runs on what Windows already has. There is no DLL to ship with the game.

### Choosing a backend directly

You can use a backend's crate directly instead of `vanilla-engine-nativegraphics`. A backend's crate is empty on other operating systems, so split both the dependency and the call by target. The example below chooses Vulkan instead of DirectX 12 on Windows, and the operating system's own API elsewhere.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }

[target.'cfg(target_os = "windows")'.dependencies]
vanilla-engine-vulkan = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

```rust,ignore
fn install_graphics() {
	#[cfg(target_os = "windows")]
	vanilla_vulkan::install();
	#[cfg(not(target_os = "windows"))]
	vanilla_nativegraphics::install();
}
```

### Where Vulkan has been checked

The Vulkan backend has been checked on an AMD graphics card on Windows (Radeon Pro 5500M), with Mesa lavapipe, a software driver, on Linux (X11 and Wayland), and with MoltenVK on macOS. It has not yet been run on a physical graphics card on Linux, or on NVIDIA and Intel cards. Run a Linux game on the target machines before you release it. If something looks wrong, compare with OpenGL by setting `VANILLA_GRAPHICS_DEVICE=opengl`.

On a machine that has only a software GPU, the game draws with OpenGL instead of Vulkan. To test Vulkan on such a machine, give the name with `VANILLA_VULKAN_ADAPTER`.

```bash
VANILLA_VULKAN_ADAPTER=llvmpipe cargo run
```

## Switching at run time

The environment variable `VANILLA_GRAPHICS_DEVICE` changes the device without touching the code. It is read only on desktop.

```bash
VANILLA_GRAPHICS_DEVICE=opengl cargo run
```

| Value | What it does |
| --- | --- |
| Not set, or empty | A game that called `install` uses that backend, and a game that did not uses OpenGL |
| `opengl` | Draws with OpenGL even if `install` was called. Use it to compare the screens of two backends |
| `opengl-explicit` | Runs the same OpenGL as if it were another graphics device. Use it to find GL code that other backends will refuse |
| `null` | The window, input and sound run and nothing is drawn. Use it to see whether the game runs to the end on a machine without a GPU |

Any other value prints the accepted values and `Engine::run` ends with `Err`. Backend names (such as `metal`) are not accepted. Choose the backend with `install` in the code.

## On machines that cannot use it

If the backend cannot build its device, the engine writes the reason to standard error, opens the window again and draws with OpenGL. The game has nothing to do. There are three common reasons.

- There is neither a shader pack nor the baking tools.
- The GPU or driver does not support the level the backend needs.
- The pack file is damaged, or the file that `VANILLA_SHADER_PACK` points to does not exist.

So a released game may be running on OpenGL without anyone noticing. Before you release, run the release build from a terminal and make sure there is no line starting with `Engine:` that says it draws with OpenGL. In game code, ask with `GlContext::is_opengl`.

```rust,no_run
use vanilla::Graphic;

fn describe_graphics(graphic: &Graphic) -> &'static str {
	if graphic.get_gl().is_opengl() {
		"OpenGL"
	}
	else {
		"native graphics API"
	}
}
```

Falling back happens only at startup. If the device is lost while the game is running, it is brought back with the same backend.

## When the device is lost while running

Installing a new driver, a GPU reset or unplugging an external GPU loses the graphics device. A game running on Metal, DirectX 12 or Vulkan does not stop.

- The engine builds a new device on the same window and restores what the engine built, such as images, text and 2D effects.
- If it cannot be built, the engine tries again every second. After more than 120 tries `Engine::run` ends with an `Err` that holds the reason.
- In the meantime the window, input, sound and the scene's `tick` keep running, and only drawing pauses.
- The game rebuilds the shaders, render targets, 3D renderers and meshes it built itself when it hears `GraphicContextEvent::Restored`. It is the same work as on the web, and "Rebuilding after the device is lost" in the "3D" chapter has an example.

You can lose the device on purpose. The value is a frame number, and commas separate several.

```bash
VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=120,300 cargo run
```

This variable has no effect on a run that calls OpenGL directly. For a game that does not call `install`, also set `VANILLA_GRAPHICS_DEVICE=opengl-explicit`.

## Code that calls GL directly

A game that calls GL functions itself, inside `run_external_pass` or through `graphic.get_gl()`, has something to check: what works and what does not on a device that is not OpenGL.

| Kind | On other backends |
| --- | --- |
| State functions (`enable`, `blend_func`, `viewport` and so on), clearing, drawing, uniforms | Work |
| Vertices and indices (`create_buffer`, `buffer_data_u8_slice`, `create_vertex_array`, `vertex_attrib_pointer_f32`) | Work. Attributes can be 1 to 4 `f32`, 4 `u16`, or 4 `u8` read as 0 to 1, with a divisor of 0 or 1 |
| Properties of the bound texture (`tex_parameter_i32`), and `generate_mipmap` on a texture built with mip levels | Work |
| GPU timing (`begin_query`), anisotropic filtering | Work on Metal and DirectX 12. As before, look in `supported_extensions` to see if they are there |
| Building textures, framebuffers and shaders with GL (`tex_image_2d`, `framebuffer_texture_2d`, `create_shader`) | Do not work. They stop or return `Err`, with the name of the function and what to use instead |

Replace what does not work with the engine's types: `ShaderProgram` and `FullscreenPass` for shaders, `RenderTarget` for framebuffers, and `Renderer3D::create_texture` for 3D textures.

You can find the places that will be refused beforehand on any desktop. The first line stops at a function that does not work. The second writes to standard error, with the names of the resources, the things that OpenGL forgives and other backends do not: reading a texture of the target being drawn to, reading outside a buffer, a uniform type that does not match the shader.

```bash
VANILLA_GRAPHICS_DEVICE=opengl-explicit cargo run
VANILLA_GRAPHICS_DEVICE=opengl-explicit VANILLA_GRAPHICS_DEVICE_CHECK=1 cargo run
```

## Environment variables for checking

| Variable | What it does |
| --- | --- |
| `VANILLA_GRAPHICS_DEVICE_CHECK=1` | Checks that what is passed to the plugged-in device keeps the rules. It is slow |
| `VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=<frame>` | Treats the device as lost on that frame |
| `VANILLA_METAL_BUILD_LOG=1`, `VANILLA_DIRECTX12_BUILD_LOG=1` | Writes how long the drawing thread stopped to build shaders and pipelines |
| `VANILLA_VULKAN_BUILD_LOG=1` | Writes how long building shaders and pipelines took |
| `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1` | Turns on Apple's Metal validation layer |
| `VANILLA_DIRECTX12_DEBUG=1` | Turns on the DirectX 12 debug layer of Windows. `2` also turns on GPU-based validation. It needs the Windows optional feature "Graphics Tools" |
| `VANILLA_DIRECTX12_ADAPTER=warp` | Runs on the software GPU of Windows |
| `VANILLA_VULKAN_DEBUG=1` | Turns on the Vulkan validation layer (`VK_LAYER_KHRONOS_validation`). `2` also checks the order between commands |
| `VANILLA_VULKAN_ADAPTER=<part of a name>` | Chooses the GPU by name |
| `VANILLA_VULKAN_LIBRARY=<file>` | Opens the Vulkan loader from that file |

The variables for shader packs are in the "Shader Baking" chapter, and the ones that save the screen to a file are in the "Developer Tools" chapter.

## Building a new backend

You can also connect another graphics API without changing the engine repository. Implement the `vanilla::GraphicsDevice` trait and hand the function that builds it to `install_graphics_device`. The calling order and the rules are in [`docs/platform/external-graphics-device.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/docs/platform/external-graphics-device.md) in the repository. This trait can gain functions from version to version, so pair a backend with the engine of the same version.

## Cautions

- Call `install` once, before `Engine::new`, on the main thread.
- `cargo run --release` without `VANILLA_SHADER_BAKER` does not find the baking tools even if they are installed. Without a pack, the game runs on OpenGL.
- If the engine and the backend crate have different `tag` values, two copies of the engine come in and `install` does not reach the one the game uses. Give both the same `tag`, or a `path` into the same repository.
- A program that the game built itself with GL's `create_shader` does not run on other backends and does not go into the shader pack either.
- A game built for the external platform branch does not use `install`. The platform provides the device. (The "Attaching an External Platform" chapter)

## Related Types

Engine, Graphic, GlContext, GraphicContextEvent, GraphicContextEventListener, GraphicsDevice, GraphicsDeviceRequest, NativeWindowHandle, ShaderProgram, FullscreenPass, RenderTarget, Renderer3D, CompressedTexture
