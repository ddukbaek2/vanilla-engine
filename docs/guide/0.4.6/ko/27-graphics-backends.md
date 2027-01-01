# 그래픽 백엔드

데스크탑의 게임은 처음에 OpenGL 로 그립니다. 시작 파일에 한 줄을 더하면 그 운영체제의 그래픽 API(맥은 Metal, 윈도우는 DirectX 12, 리눅스는 Vulkan)로 그립니다. 이 장은 백엔드를 고르는 법, 백엔드마다 필요한 것, 쓸 수 없는 기계에서 일어나는 일, 확인할 때 쓰는 환경 변수를 다룹니다. 게임의 그리기 코드는 어느 백엔드에서나 같습니다.

## 한 줄로 고르기

의존성에 크레이트 `vanilla-engine-nativegraphics` 를 더합니다. 엔진과 같은 저장소에 있습니다.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

`main` 에서 `Engine::new` 앞에 `install` 을 한 번 부릅니다.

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

| 대상 | `install` 을 부르면 | 부르지 않으면 |
| --- | --- | --- |
| macOS | Metal | OpenGL 3.3 |
| 윈도우 | DirectX 12 | OpenGL 3.3 |
| 리눅스 | Vulkan 1.1 | OpenGL 3.3 |
| 웹 | WebGL2 | WebGL2 |

- 어느 대상에서도 컴파일되므로 `cfg` 로 가르지 않습니다. 고를 것이 없는 대상에서는 하는 일이 없습니다.
- 두 의존성은 같은 판이어야 합니다. 판을 묶을 때는 둘에 같은 `tag` 를 줍니다. ("프로젝트 시작" 장)
- `install` 은 장치를 바로 짓지 않고 짓는 법만 맡깁니다. 장치는 엔진이 창을 연 뒤에 짓습니다.

## 셰이더를 굽는 도구

OpenGL 과 웹은 셰이더의 글을 그대로 컴파일합니다. Metal, DirectX 12, Vulkan 은 미리 옮겨 둔 셰이더로 그립니다. 그래서 둘 가운데 하나가 있어야 합니다.

- 출시한 게임: 게임과 함께 실은 셰이더 꾸러미. ("셰이더 굽기" 장)
- 개발하는 기계: 굽는 도구. 디버그 빌드의 게임이 처음 보는 셰이더를 그 자리에서 구워 씁니다.

도구는 기계마다 한 번 깝니다. 마지막 줄은 엔진 저장소의 뿌리에서 부릅니다.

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

디버그 빌드는 `PATH` 에서 `shaderbaker` 를 찾습니다. `shaderbaker` 가 부르는 프로그램(glslang 과 spirv-cross, DirectX 12 면 dxc 도)까지 모두 `PATH` 에 있을 때만 씁니다. 하나라도 없고 꾸러미도 없으면 게임은 표준 오류에 까닭을 적고 OpenGL 로 돕니다. 도구를 깔지 않은 사람도 게임을 그대로 돌릴 수 있습니다.

출시 빌드(`--release`)는 `PATH` 를 보지 않습니다. 꾸러미를 싣거나, 개발 중이면 `VANILLA_SHADER_BAKER` 로 도구의 자리를 줍니다.

```bash
VANILLA_SHADER_BAKER="$(command -v shaderbaker)" cargo run --release
```

구운 셰이더는 임시 폴더의 `vanilla-shader-cache` 에 남아 다음 실행부터 바로 읽습니다. 다른 폴더에 두려면 `VANILLA_SHADER_CACHE` 로 줍니다.

## 백엔드마다 필요한 것

| 백엔드 | 크레이트 | 부르는 함수 | 운영체제 | 필요한 GPU | 굽는 표적 |
| --- | --- | --- | --- | --- | --- |
| Metal | `vanilla-engine-metal` | `vanilla_metal::install` | macOS | 맥 11 이상, Metal 을 받는 맥 | `msl`, `metallib` |
| DirectX 12 | `vanilla-engine-directx12` | `vanilla_directx12::install` | 윈도우 | 기능 단계 11_0 과 셰이더 모델 6.0 | `dxil` |
| Vulkan | `vanilla-engine-vulkan` | `vanilla_vulkan::install` | 리눅스, 윈도우 | Vulkan 1.1 | `spirv` |
| OpenGL | 엔진에 들어 있음 | 없음 | macOS, 윈도우, 리눅스 | OpenGL 3.3 코어 | 없음 |

- 창의 크기와 배율, 수직 동기, 멀티샘플은 어느 백엔드에서나 게임의 설정을 따릅니다.
- 맥에서 2D 의 그림은 OpenGL 과 Metal 이 채널마다 1 안에서 같습니다. 3D 는 크기가 정수가 아닌 점과, 이웃한 삼각형이 나눠 쓰는 모서리의 화소가 다릅니다. 그 화소는 Metal 의 것이 크롬에서 도는 vanilla.js 와 같습니다.
- DirectX 12 는 ETC2 와 ASTC 압축 텍스처를 받지 않습니다. `CompressedTexture::select_format` 에 BC 꼴을 함께 줍니다. ("3D" 장)
- DirectX 12 는 윈도우에 든 것만으로 돕니다. 게임과 함께 실을 DLL 이 없습니다.

### 백엔드를 직접 고르기

`vanilla-engine-nativegraphics` 대신 백엔드의 크레이트를 바로 쓸 수 있습니다. 백엔드의 크레이트는 다른 운영체제에서 비어 있으므로 의존성과 부르는 줄을 대상으로 가릅니다. 아래는 윈도우에서 DirectX 12 대신 Vulkan 을 고르고, 다른 곳은 그 운영체제의 것을 쓰는 보기입니다.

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

### Vulkan 을 확인한 기계

Vulkan 백엔드는 윈도우의 AMD 그래픽카드(Radeon Pro 5500M), 리눅스의 소프트웨어 드라이버인 메사 lavapipe(X11 과 웨이랜드), 맥의 MoltenVK 에서 확인했습니다. 리눅스의 실물 그래픽카드와 NVIDIA, 인텔 그래픽카드에서는 아직 돌려 보지 않았습니다. 리눅스 게임은 내기 전에 대상 기계에서 돌려 봅니다. 문제가 있으면 `VANILLA_GRAPHICS_DEVICE=opengl` 로 OpenGL 과 견줍니다.

소프트웨어 GPU 밖에 없는 기계에서는 Vulkan 대신 OpenGL 로 그립니다. 그런 기계에서 Vulkan 을 시험하려면 `VANILLA_VULKAN_ADAPTER` 로 이름을 줍니다.

```bash
VANILLA_VULKAN_ADAPTER=llvmpipe cargo run
```

## 실행할 때 바꾸기

환경 변수 `VANILLA_GRAPHICS_DEVICE` 는 코드를 고치지 않고 장치를 바꿉니다. 데스크탑에서만 읽습니다.

```bash
VANILLA_GRAPHICS_DEVICE=opengl cargo run
```

| 값 | 하는 일 |
| --- | --- |
| 없음, 빈 값 | `install` 을 부른 게임은 그 백엔드, 부르지 않은 게임은 OpenGL |
| `opengl` | `install` 을 불렀어도 OpenGL 로 그립니다. 두 백엔드의 화면을 견줄 때 씁니다 |
| `opengl-explicit` | 같은 OpenGL 을 다른 그래픽 장치처럼 돌립니다. 다른 백엔드에서 막힐 GL 코드를 미리 봅니다 |
| `null` | 창과 입력과 소리는 돌고 아무것도 그리지 않습니다. GPU 가 없는 기계에서 게임이 끝까지 도는지 봅니다 |

다른 값을 주면 받는 값을 적고 `Engine::run` 이 `Err` 로 끝납니다. 백엔드의 이름(`metal` 같은)은 받지 않습니다. 백엔드는 코드의 `install` 로 고릅니다.

## 쓸 수 없는 기계에서

백엔드가 장치를 짓지 못하면 엔진이 표준 오류에 까닭을 적고, 창을 새로 열어 OpenGL 로 그립니다. 게임이 할 일은 없습니다. 흔한 까닭은 셋입니다.

- 셰이더 꾸러미도 굽는 도구도 없습니다.
- GPU 나 드라이버가 백엔드가 필요로 하는 단계를 받지 않습니다.
- 꾸러미의 파일이 깨졌거나, `VANILLA_SHADER_PACK` 이 가리키는 파일이 없습니다.

그래서 출시한 게임이 조용히 OpenGL 로 돌고 있을 수 있습니다. 내기 전에 출시 빌드를 터미널에서 돌려 "OpenGL 로 그립니다" 가 든 줄이 없는지 봅니다. 게임 코드에서는 `GlContext::is_opengl` 로 묻습니다.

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

물러서는 것은 처음 켤 때뿐입니다. 도는 중에 장치를 잃으면 같은 백엔드로 되살립니다.

## 도는 중에 장치를 잃을 때

드라이버를 새로 깔거나, GPU 가 재설정되거나, 외장 GPU 를 뽑으면 그래픽 장치를 잃습니다. Metal, DirectX 12, Vulkan 으로 도는 게임은 멈추지 않습니다.

- 엔진이 같은 창에 새 장치를 짓고, 그림과 글자와 2D 효과처럼 엔진이 지은 것을 되살립니다.
- 지어지지 않으면 1 초마다 다시 해 봅니다. 120 번을 넘으면 `Engine::run` 이 까닭을 담은 `Err` 로 끝납니다.
- 그동안 창, 입력, 소리, 씬의 `tick` 은 그대로 돌고 그리기만 쉽니다.
- 게임이 지은 셰이더, 렌더 타겟, 3D 렌더러, 메시는 `GraphicContextEvent::Restored` 를 듣고 게임이 다시 짓습니다. 웹에서 할 일과 같고, 보기는 "3D" 장의 "장치를 잃은 뒤 다시 짓기" 에 있습니다.

일부러 잃어 볼 수 있습니다. 값은 프레임 번호이고, 쉼표로 여럿을 줍니다.

```bash
VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=120,300 cargo run
```

이 변수는 OpenGL 을 바로 부르는 실행에는 걸리지 않습니다. `install` 을 부르지 않은 게임은 `VANILLA_GRAPHICS_DEVICE=opengl-explicit` 을 함께 줍니다.

## GL 을 직접 부르는 코드

`run_external_pass` 안이나 `graphic.get_gl()` 로 GL 함수를 직접 부르는 게임은 볼 것이 있습니다. OpenGL 이 아닌 장치에서 되는 것과 되지 않는 것입니다.

| 갈래 | 다른 백엔드에서 |
| --- | --- |
| 상태 함수(`enable`, `blend_func`, `viewport` 같은 것), 비우기, 그리기, 유니폼 | 됩니다 |
| 정점과 색인(`create_buffer`, `buffer_data_u8_slice`, `create_vertex_array`, `vertex_attrib_pointer_f32`) | 됩니다. 속성은 `f32` 1 에서 4 개, `u16` 4 개, 0 에서 1 로 읽는 `u8` 4 개이고, 나눗수는 0 과 1 입니다 |
| 묶인 텍스처의 성질(`tex_parameter_i32`), 밉 단계를 두고 지은 텍스처의 `generate_mipmap` | 됩니다 |
| GPU 시간 재기(`begin_query`), 비등방 거르기 | Metal 과 DirectX 12 에서 됩니다. 전처럼 `supported_extensions` 로 있는지 봅니다 |
| 텍스처, 판, 셰이더를 GL 로 짓기(`tex_image_2d`, `framebuffer_texture_2d`, `create_shader`) | 되지 않습니다. 함수의 이름과 대신 쓸 것을 적고 멈추거나 `Err` 를 줍니다 |

되지 않는 것은 엔진의 타입으로 바꿉니다. 셰이더는 `ShaderProgram` 과 `FullscreenPass`, 판은 `RenderTarget`, 3D 의 텍스처는 `Renderer3D::create_texture` 입니다.

막히는 자리는 어느 데스크탑에서나 미리 찾습니다. 첫 줄은 되지 않는 함수에서 멈추고, 둘째 줄은 OpenGL 은 봐주지만 다른 백엔드는 받지 않는 것(그리는 판의 텍스처를 같은 그리기에서 읽기, 버퍼 밖 읽기, 셰이더와 맞지 않는 유니폼의 타입)을 자원의 이름과 함께 표준 오류에 적습니다.

```bash
VANILLA_GRAPHICS_DEVICE=opengl-explicit cargo run
VANILLA_GRAPHICS_DEVICE=opengl-explicit VANILLA_GRAPHICS_DEVICE_CHECK=1 cargo run
```

## 확인할 때 쓰는 환경 변수

| 변수 | 하는 일 |
| --- | --- |
| `VANILLA_GRAPHICS_DEVICE_CHECK=1` | 끼운 장치에 넘기는 것이 약속에 맞는지 봅니다. 느립니다 |
| `VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=<프레임>` | 그 프레임에 장치를 잃은 것으로 합니다 |
| `VANILLA_METAL_BUILD_LOG=1`, `VANILLA_DIRECTX12_BUILD_LOG=1` | 셰이더와 파이프라인을 짓느라 그리는 스레드가 멈춘 시간을 적습니다 |
| `VANILLA_VULKAN_BUILD_LOG=1` | 셰이더와 파이프라인을 짓는 데 걸린 시간을 적습니다 |
| `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1` | 애플의 Metal 검사 층을 켭니다 |
| `VANILLA_DIRECTX12_DEBUG=1` | 윈도우의 DirectX 12 검사 층을 켭니다. `2` 면 GPU 쪽 검사까지 합니다. 윈도우의 선택적 기능 '그래픽 도구' 가 있어야 합니다 |
| `VANILLA_DIRECTX12_ADAPTER=warp` | 윈도우의 소프트웨어 GPU 로 돕니다 |
| `VANILLA_VULKAN_DEBUG=1` | Vulkan 의 검사 층(`VK_LAYER_KHRONOS_validation`)을 켭니다. `2` 면 명령 사이의 차례까지 봅니다 |
| `VANILLA_VULKAN_ADAPTER=<이름의 한 부분>` | 쓸 GPU 를 이름으로 고릅니다 |
| `VANILLA_VULKAN_LIBRARY=<파일>` | Vulkan 의 로더를 그 파일에서 엽니다 |

셰이더 꾸러미의 변수는 "셰이더 굽기" 장에, 화면을 파일로 찍는 변수는 "개발자 도구" 장에 있습니다.

## 새 백엔드 짓기

엔진 저장소를 고치지 않고 다른 그래픽 API 를 잇는 것도 됩니다. `vanilla::GraphicsDevice` 트레이트를 구현하고 `install_graphics_device` 에 짓는 함수를 맡깁니다. 부르는 차례와 약속은 저장소의 [`docs/platform/external-graphics-device.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/docs/platform/external-graphics-device.md) 에 있습니다. 이 트레이트는 판이 오르면 함수가 늘 수 있으니 백엔드는 같은 판의 엔진과 짝지어 씁니다.

## 주의할 점

- `install` 은 `Engine::new` 앞에서, 주 스레드에서 한 번 부릅니다.
- `VANILLA_SHADER_BAKER` 없이 `cargo run --release` 를 하면 굽는 도구가 깔려 있어도 찾지 않습니다. 꾸러미가 없으면 OpenGL 로 돕니다.
- 엔진과 백엔드 크레이트에 다른 `tag` 를 주면 엔진이 두 벌 들어와 `install` 이 게임의 엔진에 닿지 않습니다. 둘에 같은 `tag` 나 같은 저장소의 `path` 를 줍니다.
- 게임이 GL 의 `create_shader` 로 직접 지은 프로그램은 다른 백엔드에서 돌지 않고, 셰이더 꾸러미에도 들어가지 않습니다.
- 바깥 플랫폼 갈래로 지은 게임은 `install` 을 쓰지 않습니다. 플랫폼이 장치를 줍니다. ("바깥 플랫폼 붙이기" 장)

## 관련 타입

Engine, Graphic, GlContext, GraphicContextEvent, GraphicContextEventListener, GraphicsDevice, GraphicsDeviceRequest, NativeWindowHandle, ShaderProgram, FullscreenPass, RenderTarget, Renderer3D, CompressedTexture
