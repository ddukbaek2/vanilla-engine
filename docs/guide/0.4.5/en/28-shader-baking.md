# Shader Baking

A game that draws with Metal, DirectX 12 or Vulkan ships with its shaders translated beforehand, in a single file (`.shaderpack`). This chapter goes through the steps: run the game to record its shaders, bake them with the tool, ship the pack, and find missing shaders. A game that ships only for OpenGL and the web has nothing to do here.

## Why bake

The shaders of the game and the engine are written in one language, GLSL ES 3.00. OpenGL and the web compile that source at run time. The other backends each take a format of their own, so `shaderbaker` translates the source into those formats and puts them in a pack. The game's shader code does not change.

| Target | Read by | Programs needed to bake |
| --- | --- | --- |
| `msl` | Metal | glslang, spirv-cross |
| `metallib` | Metal (compiled beforehand; `msl` is included as well) | The two above and Apple's Metal compiler |
| `dxil` | DirectX 12 | glslang, spirv-cross, dxc |
| `spirv` | Vulkan | glslang, spirv-cross |

The pack also holds the state each shader is drawn with (the pipeline). When the game starts, background threads build those too, so the screen does not stop the moment an effect first appears. On a Mac with an M2 Pro, on the first launch after installing, the longest frame of an example that draws about sixty effects at once (`effectgallery`) went from 1,401 ms down to 118 ms.

You do not have to bake during development. With the tools installed, a debug build bakes a shader it has not seen on the spot. (The "Graphics Backends" chapter)

## Installing the tools

How to install glslang, spirv-cross and `shaderbaker` is in "The tools that bake shaders" in the "Graphics Backends" chapter. Some targets need more.

| Target | Machine | How to install |
| --- | --- | --- |
| `dxil` | Windows | `winget install Microsoft.DirectX.ShaderCompiler` |
| `dxil` | macOS | The dxc in the [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) |
| `dxil` | Linux | The same SDK, or the `linux_dxc` archive from [DirectXShaderCompiler](https://github.com/microsoft/DirectXShaderCompiler/releases) |
| `metallib` | macOS | Install Xcode and run `xcodebuild -downloadComponent MetalToolchain` |

- Use dxc 1.8.2505 or newer. Older versions can produce files that Windows does not accept, and then the tool writes the reason and does not bake.
- The `dxil` for Windows can be baked on macOS or Linux. `metallib` is baked only on macOS.
- The programs used for baking do not ship with the game.

## 1. Recording shaders

Run the game on desktop with OpenGL and give it a folder. The shaders the engine builds and the pipelines it draws with are written to that folder.

```bash
VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=out/shaders cargo run
```

A game that calls `install` must also be given `VANILLA_GRAPHICS_DEVICE=opengl`. That makes it run on OpenGL instead of the backend while it records. The screen while recording is the same as before, byte for byte.

Some things the engine records by itself, and some are recorded only when the game runs them.

| What makes shaders differ | What is recorded |
| --- | --- |
| Window size and aspect, render scale, screen multisampling, machine limits | Recorded even if they do not come up in that run |
| Quality levels and quality items | Everything that can come from the renderers, materials and lights used in that run. You can record at any quality |
| The game's content (materials, effects turned on, kinds of lights, the `ShaderProgram` and `FullscreenPass` the game built) | Only what was used in that run |
| Pipelines | Only what was drawn in that run |

So go through the game's screens and effects broadly while recording. You do not have to cover everything in one run. Run several times with the same folder and only new things are added, with no duplicates. Folders recorded on other machines can be passed together when you bake.

- For the quality item `ToonFeatureMask`, which takes toon features away, only the values of the four levels and the current value are recorded. If the game lets the player choose other values, run it with those values too.
- If the game does not change the quality or the window size, add `VANILLA_SHADER_RECORD_UNBUILT=0` to make the pack smaller. Shaders that were not used in that run are not recorded.
- A program that the game built itself with GL's `create_shader` is not recorded. Change it to `ShaderProgram`.
- The folder gets a `.vert`, a `.frag` and a `.label` with the name for each shader, and a `.pipeline` for each pipeline. The file names are computed from the source, so do not change them.

## 2. Baking

Choose the target for the operating system you ship to.

```bash
shaderbaker out/shaders --output dist/macos/shaders.shaderpack --target metallib
shaderbaker out/shaders --output dist/windows/shaders.shaderpack --target dxil
shaderbaker out/shaders --output dist/linux/shaders.shaderpack --target spirv
```

You can also run the tool from the engine repository without installing it.

```bash
cargo run --release -p vanilla-engine-shaderbaker -- ../mygame/out/shaders --output ../mygame/dist/macos/shaders.shaderpack --target metallib
```

| Argument | Meaning |
| --- | --- |
| `<folder>...` | Folders where shaders were recorded. You can give several |
| `--output <file>` | The pack to write. Required |
| `--target <target,...>` | Targets to bake, separated by commas. Without it, `msl`, `dxil` and `spirv` are baked, and `metallib` too if Apple's compiler is there |
| `--merge <pack>` | Merges a pack baked earlier without baking what it already has |
| `--integer-attribute <name>` | The name of a vertex attribute that reads 16-bit integers as floats. `vertexJoints` does not need to be given |
| `--hlsl-folder <folder>` | Writes the translated HLSL source to a folder, for looking into it |
| `--glslang`, `--spirv-cross`, `--dxc`, `--metal` | The path of a program that is not in `PATH` |
| `--threads <count>` | How many to bake at once. Without it, the number of cores of the machine |
| `--quiet` | Does not print progress |

- If some shaders cannot be translated, their names, the line numbers in the original source and the reasons are all written, and the exit code is 1. The rest go into the pack. Check the exit code in build scripts.
- The same source gives the same pack, byte for byte, however many times you bake.
- If you updated only spirv-cross, bake from the start without `--merge`. That program does not tell its version, so the tool cannot know it changed.

Use `inspect` to see what is in a pack. Give a name or the start of a hash and it shows one shader down to its uniforms, samplers, attributes and pipelines.

```bash
shaderbaker inspect dist/macos/shaders.shaderpack
shaderbaker inspect dist/macos/shaders.shaderpack stage.rs:42
```

The name of a shader the game built is the place that called `ShaderProgram::new` or `FullscreenPass::new` (file name and line number).

## 3. Shipping the pack

Name the file `shaders.shaderpack` and put it next to the executable. There is nothing to load in code. The backend finds it when it builds the device.

```text
mygame-windows/
	mygame.exe
	shaders.shaderpack
	assets/

MyGame.app/
	Contents/
		MacOS/
			mygame
		Resources/
			shaders.shaderpack
```

It is searched for in the folder of the executable, then `Contents/Resources` of a macOS app bundle, then the current working directory. In each folder a pack with the same name as the executable (`mygame.shaderpack`) is looked for first, and then `shaders.shaderpack`. Only the first one found is loaded. If several executables share a folder, give each one a pack with its own name.

To run with a pack in another place, use `VANILLA_SHADER_PACK`. When this variable is set, only that file is looked at.

```bash
VANILLA_SHADER_PACK=dist/macos/shaders.shaderpack cargo run --release
```

## 4. Finding missing shaders

This is what happens when the game builds a shader that is not in the pack.

- Functions the game called, such as `ShaderProgram::new` and `FullscreenPass::new`, return `Err`. The error text holds the name of the shader and what to do.
- For an engine effect, only that effect is not drawn, and the reason is written to standard error. Most of them also reach the listeners of `Engine::add_graphic_error_listener`.

A debug build fills the gap by baking on the spot with the installed tools, so nothing looks missing. To find missing shaders, give a release build the pack and run it without `VANILLA_SHADER_BAKER`. Go through the game's screens broadly and look at standard error.

```bash
VANILLA_SHADER_PACK=dist/macos/shaders.shaderpack cargo run --release 2> out/shader-errors.txt
```

Collect them with a listener and you will not miss them on testers' machines either.

```rust
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::{Engine, EngineConfiguration, GraphicError, GraphicErrorKind, GraphicErrorListener};

let engine = Engine::new(EngineConfiguration::new());
let failed_shader_names: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
let listener_names = failed_shader_names.clone();
// The engine keeps a weak reference, so hold the listener for as long as you need it.
let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |graphic_error: &GraphicError| {
	if graphic_error.kind == GraphicErrorKind::ShaderBuildFailed {
		listener_names.borrow_mut().push(graphic_error.name.clone());
	}
}));
engine.add_graphic_error_listener(&graphic_error_listener);
```

When something is missing, go through that screen while recording to the same folder, and add it to the earlier pack with `--merge`.

```bash
VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=out/shaders cargo run
shaderbaker out/shaders --output dist/macos/shaders.shaderpack --target metallib --merge dist/macos/shaders.shaderpack
```

It is not an error when the shader is there but the pipeline was not recorded. It is built the moment it is first drawn, so that frame gets longer. Run with `VANILLA_METAL_BUILD_LOG=1` (`VANILLA_DIRECTX12_BUILD_LOG=1` on Windows) to see how long the drawing thread stopped.

## Building ahead

Background threads build the shaders and pipelines recorded in the pack from the moment the window opens, starting with what was used first when recording. A game that uses `ShaderWarmer`, or the `prewarm` of the renderers and post-processing, on its loading screen is told it is finished only after the pipelines are done.

If there are a great many shaders and you want to save CPU and memory at startup, turn building ahead off. Then only the programs the game builds are built in the background, when it builds them. The example below turns it off on macOS and needs `vanilla-engine-metal` in the dependencies. Call it instead of `vanilla_metal::install`.

```rust,ignore
use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
use vanilla_metal::MetalDevice;

fn install_without_building_ahead() {
	vanilla::install_graphics_device(|request| {
		let mut library = ShaderPackLibrary::find_installed(ShaderTarget::Msl)?;
		library.set_build_ahead(false);
		Ok(Box::new(MetalDevice::new_for_window_with_library(request, library)?))
	});
}
```

To compare on and off without changing the code, set `VANILLA_SHADER_BUILD_AHEAD=0`.

## Writing shaders that build everywhere

These are the rules for shaders the game writes itself.

- Inside a loop, read textures without mipmaps (shadow maps, depth targets, screen targets) with `textureLod(..., 0.0)` instead of `texture()`. With `texture()`, the shader compiler on Windows may take a long time unrolling the loop or fail to build it.
- One shader stage can use up to 16 samplers.
- Arrays of uniform blocks are not accepted.
- Put a `vec2` inside a uniform struct at a position aligned to 8 bytes. If it is not aligned, the tool writes the reason and does not bake. Uniforms outside structs are not affected.
- If you feed 16-bit integers to a float attribute, give its name with `--integer-attribute`.

Bake once when you write a shader rather than just before release, and you will know early about anything that cannot be translated.

## Before you release

1. Shaders were recorded while going through all the game's screens and effects. If you added a screen, material or effect, record again.
2. If you moved to a new engine version, record again and bake without `--merge`. When the engine's shaders change, they are not found in the earlier pack.
3. The exit code of `shaderbaker` is 0.
4. When you run the release build from the exact folder you will distribute, standard error has no line saying it fell back to OpenGL.
5. In the same run, there is no line saying a shader could not be built.
6. Each operating system has the pack with the right target: `metallib` for macOS and `dxil` for Windows.

## Environment variables

| Variable | What it does |
| --- | --- |
| `VANILLA_SHADER_RECORD_PATH=<folder>` | Writes the shaders being built and the pipelines being drawn to the folder |
| `VANILLA_SHADER_RECORD_UNBUILT=0` | Does not record engine shaders that were not used in that run |
| `VANILLA_SHADER_PACK=<file>` | Uses only that pack |
| `VANILLA_SHADER_BAKER=<path>` | The tool that bakes shaders missing from the pack. It also works in release builds |
| `VANILLA_SHADER_CACHE=<folder>` | The folder for shaders baked on the spot |
| `VANILLA_SHADER_BUILD_AHEAD=0` | Does not build ahead at startup |

## Cautions

- Shaders are found in the pack by the hash of their source. If you change even one character of a shader, record and bake again.
- Without a pack the game runs on OpenGL, but with a pack that lacks one shader, only that effect does not appear. The second case does not fall back to OpenGL, so find it before you release.
- A debug build that shows everything does not mean the pack is complete. The tools may have filled the gaps.
- Keep the folder of recorded shaders and you can go on using it for the next release. When you move to a new engine version, empty it and record again so that unused shaders are not shipped.
- Putting environment variables in front of a command is for macOS and Linux shells. In PowerShell, set them first, as in `$env:VANILLA_SHADER_RECORD_PATH = "out/shaders"`, and then run the game.

## Related Types

ShaderProgram, FullscreenPass, ShaderWarmer, ShaderPackLibrary, ShaderPack, ShaderTarget, Engine, GraphicError, GraphicErrorKind, GraphicErrorListener
