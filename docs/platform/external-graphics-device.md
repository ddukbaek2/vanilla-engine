# 바깥 그래픽 장치 끼우기

엔진 저장소를 고치지 않고 OpenGL 이 아닌 그래픽 API(Metal, DirectX 12, Vulkan, 기기 전용 API)로 vanilla-engine 을 그리게 하려는 사람이 읽는 글이다. 엔진 밖의 크레이트 하나가 `GraphicsDevice` 트레이트를 구현하고, 게임의 시작 파일이나 바깥 플랫폼이 그것을 엔진에 끼운다. 게임의 코드는 그대로다.

보기가 넷 있다. 저장소의 `backends/metal` 과 `backends/directx12` 는 이 트레이트를 맥의 Metal 과 윈도우의 DirectX 12 로 모두 구현한 크레이트이고(둘 다 창에 낸다. 게임은 시작 파일에서 `vanilla_metal::install();` 이나 `vanilla_directx12::install();` 한 줄을 부른다. 운영체제에 맞는 것을 고르기만 하려면 `backends/native` 의 `vanilla_nativegraphics::install();` 이다. `backends/vulkan` 은 Vulkan 1.1 로 같은 것을 짓고 `vanilla_vulkan::install();` 로 끼운다. 리눅스에서는 메사의 소프트웨어 드라이버(lavapipe)로, 맥에서는 MoltenVK 로, 윈도우에서는 AMD 그래픽카드의 드라이버로 돌려 보았다. `backends/native` 는 리눅스에서 이것을 고른다), `tools/externalgraphicsdevice` 는 부른 수만 세는 가장 작은 장치를 두 길로 끼워 돌리는 크레이트다.

## 1. 언제 쓰는가

- 데스크탑(윈도우, 맥, 리눅스)과 웹은 엔진이 OpenGL 과 WebGL2 로 이미 그리고, 맥의 Metal 과 윈도우의 DirectX 12 와 리눅스의 Vulkan 도 저장소에 있다. 이 글은 필요 없다.
- OpenGL 이 없는 기기나, 데스크탑에서 다른 그래픽 API 를 쓰고 싶을 때 쓴다. 기기의 SDK 가 비공개 약관 아래 있어 엔진 저장소에 코드를 둘 수 없는 백엔드도 이 자리에 붙는다.
- 웹에는 끼울 수 없다.

### 판의 약속

- **백엔드는 같은 판의 엔진과 짝지어 쓴다.** 의존에 판을 딱 맞춰 적는다. (`vanilla-engine = "=0.4.5"` 나 같은 `tag`)
- `vanilla::graphicsdevice` 모듈은 판이 오르면 트레이트의 함수와 구조체의 칸과 열거의 값이 늘 수 있다. 늘거나 바뀌면 `UPDATE.md` 에 적는다. 게임이 쓰는 다른 공개 API 는 있던 꼴을 바꾸지 않지만 이 모듈은 그 약속에 들지 않는다.
- 엔진이 지어 백엔드가 읽기만 하는 구조체는 풀어 받을 때 `..` 를 붙이고, 열거를 가를 때는 나머지를 `_` 로 받는다. 백엔드가 지어 돌려주는 `DeviceLimits` 는 `..DeviceLimits::new_unknown()`, `FormatSupport` 는 `..FormatSupport::default()` 로 나머지를 채운다.

## 2. 엔진과 장치가 나누는 일

엔진과 게임은 전처럼 GL 식의 함수(`GlContext`)로 그린다. 끼운 장치가 있으면 GL 을 하나도 부르지 않고, 엔진의 앞단이 그것을 모아 트레이트의 말로 바꿔 넘긴다.

| 엔진의 앞단 | 장치 |
|---|---|
| 지금 묶인 것(판, 텍스처, 섞기, 깊이, 스텐실, 뷰포트)을 기억하고, 그리는 순간에 패스와 파이프라인으로 바꾼다. | 받은 차례대로 그린다. |
| 바뀐 것만 넘긴다. 패스를 열면 쓰는 것을 모두 다시 넘긴다. | 패스를 닫으면 고른 것을 잊는다. |
| 비우기를 패스 열기에 합치고, 읽은 텍스처에 쓰기 앞에 패스를 닫는다. | 장벽, 메모리, 동시에 도는 프레임 수, 자원을 놓는 때를 정한다. |
| 셰이더의 글(GLSL ES 3.00)을 준다. | 글의 해시로 구운 셰이더를 찾아 짓는다. |

모든 함수는 장치를 끼운 스레드 하나에서만 불린다. 받는 손은 `&self` 라 장치는 `RefCell` 같은 것으로 상태를 든다. 장치 안에서 스레드를 더 쓰는 것은 자유다.

## 3. 크레이트 준비

```toml
[package]
name = "my-backend"
version = "0.1.0"
edition = "2021"

[dependencies]
vanilla-engine = { path = "../vanilla-engine", default-features = false }
```

코드에서는 `vanilla` 로 부른다. 트레이트에 드러나는 것은 모두 `vanilla::graphicsdevice` 에 있고, 두 열거(`CompareFunction`, `StencilOperation`)와 `CompressedTextureFormat`, `ColorSpace` 는 뿌리(`vanilla::`)에 있다. 엔진이 안에서 쓰는 glow 에 기대지 않아도 된다. 손잡이는 `DeviceHandle` 과 `DeviceUniformLocation` 으로 백엔드의 번호를 담아 짓는다.

```rust
use std::num::NonZeroU32;
use vanilla::graphicsdevice::*;

let texture = TextureHandle::from_index(NonZeroU32::new(1).unwrap());
let location = UniformLocationHandle::from_index(0);
```

- 살아 있는 자원끼리 번호가 겹치면 안 된다. 지운 번호는 다시 써도 된다.
- 버퍼와 정점 묶음의 번호는 `0x8000_0000` 아래만 쓴다. 그 위는 엔진이 쓴다.

### 3.1 같이 쓰는 코드

트레이트를 구현하는 데 드는 일 가운데 그래픽 API 와 상관없는 것은 크레이트 `backends/shared`(vanilla-engine-backendshared)에 모여 있다. `backends/metal` 과 `backends/directx12` 와 `backends/vulkan` 이 이것으로 지어졌다. 쓰지 않아도 되고, 필요한 것만 골라 써도 된다. 엔진 하나에만 기대고 운영체제를 부르는 것이 없어 어느 표적에서나 지어진다.

```toml
[dependencies]
vanilla-engine = { path = "../vanilla-engine", default-features = false }
vanilla-engine-backendshared = { path = "../vanilla-engine/backends/shared" }
```

| 하는 일 | 타입과 함수 |
|---|---|
| 손잡이의 번호로 자원을 찾는 표. 살아 있는 것끼리 번호가 겹치지 않고, 지운 번호로 물으면 None 이다. | `SlotTable` |
| 파이프라인처럼 큰 열쇠를 그리기마다 찾는 표. | `QuickTable` |
| 셰이더와 파이프라인을 뒤 스레드에서 짓는 일꾼. 같은 것을 두 번 짓지 않고, 그리는 스레드가 기다리게 된 것은 스스로 짓는다. | `BuildSlot`, `WorkerPool`, `BuildPlatform` |
| 꾸러미에서 짝을 찾고, 적힌 파이프라인을 미리 짓고, 같은 꼴의 파이프라인을 나눠 쓰는 차례. (9.1 절) | `ShaderBuilder`, `ShaderBackend`, `reduce_state` |
| 프로그램의 유니폼. 이름 물음, std140 의 자리에 쓰기, 값이 달라진 블록만 다시 올리기, 맡긴 짓기의 답. | `ProgramRecord`, `Program`, `LooseBlock` |
| 정점 묶음의 꼴 번호, 셰이더의 속성과 묶음의 속성을 맞대기, 묶음에 없는 속성을 고정 값에서 읽기. | `VertexLayoutTable`, `resolve_attributes`, `match_attributes` |
| 올리고 읽는 텍셀의 꼴 바꾸기. (세 채널을 네 채널로, 24 비트 깊이를 32 비트 실수로) | `convert_upload`, `convert_read`, `split_stencil` |

백엔드가 적는 것은 `ShaderBackend` 의 함수 셋이다. 꾸러미에서 읽은 짝의 두 단계를 짓는 것, 꾸러미에 적힌 파이프라인의 꼴을 정하는 것, 그 꼴로 파이프라인을 짓는 일을 만드는 것이다. 스레드의 등급과 일을 감싸는 법과 글에 넣을 이름은 `BuildPlatform` 에 적는다. 모두 타입으로 정해져 그리는 길에 가상 호출이 늘지 않는다.

```rust
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderPackLibrary, ShaderPackPair, ShaderPipeline, ShaderTarget};
use vanilla::graphicsdevice::{ProgramDescriptor, RenderState, TargetSignature};
use vanilla_backendshared::*;

struct MyShaders;

impl BuildPlatform for MyShaders {
	const DEVICE_NAME: &'static str = "My API";
	const THREAD_NAME: &'static str = "my-shader-builder";
	const BUILD_LOG_VARIABLE: &'static str = "MY_BUILD_LOG";
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MyShape {
	state: RenderState,
	target: TargetSignature,
}

impl ShaderBackend for MyShaders {
	type Code = Arc<ShaderCode>;
	type Shape = MyShape;
	type Pipeline = Arc<MyShape>;
	type UniformSlice = (u32, usize);

	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<Arc<ShaderCode>> {
		let index = pair.code_list.iter().position(|code| code.target == ShaderTarget::Spirv).ok_or_else(|| format!("no SPIR-V for {}", label))?;
		Ok(Arc::new(pair.code_list.swap_remove(index)))
	}

	fn describe_packed_pipeline(&self, shader: &BuiltShader<Self>, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<MyShape> {
		let target = if pipeline.is_screen { *screen_target } else { pipeline.target };
		Some(MyShape { state: reduce_state(&pipeline.state, &shader.reflection, &target), target })
	}

	fn plan_pipeline(&self, _label: &str, _shader: &BuiltShader<Self>, shape: &MyShape) -> BuildResult<BuildJob<Arc<MyShape>>> {
		let shape = shape.clone();
		// Runs on any thread. Create the pipeline object here.
		Ok(Box::new(move || Ok(Arc::new(shape))))
	}
}
```

짓고 나면 트레이트의 함수가 이렇게 이어진다.

| 트레이트의 함수 | 부르는 것 |
|---|---|
| 장치를 지을 때 | `ShaderBuilder::new`, `build_ahead` |
| `create_program` | `ShaderBuilder::open_program` 이 준 `ProgramRecord` 를 `SlotTable` 에 담는다. 맡긴 것이 아니면 바로 `ProgramRecord::finish` |
| `is_program_built`, `finish_program` | `ProgramRecord::is_built`, `finish` |
| `find_uniform`, `write_uniform`, `find_attribute` | `Program` 의 같은 이름의 함수. `write_uniform` 이 참을 주면 텍스처를 다시 건다 |
| `prepare_pipeline`, `set_pipeline` | `ShaderBuilder::prepare_pipeline`, `open_pipeline` 이 준 자리를 `wait` |
| 그리기 앞 | 단계마다 `LooseBlock::find_slice` 로 올린 자리를 건다 |
| 프레임을 닫을 때 | 올린 자리가 큰 덩어리를 붙들면 `SlotTable::iter_mut` 의 프로그램마다 `Program::release_uploads`. 쉬는 프로그램이 덩어리를 쥐고 남지 않는다 |
| 장치를 버릴 때 | 짓는 일이 장치를 붙들고 있으면 안 되는 API 는 `WorkerPool::stop` |

꾸러미에 적힌 것과 그릴 때 고른 것이 같은 꼴이 되게 한다. 두 길 모두 `reduce_state` 로 뜻이 없는 상태를 지우고, 속성은 `match_attributes` 로 맞댄다. (꾸러미의 것은 `list_baked_attributes`, 그릴 때의 것은 `Program::attribute_list`) 꼴에 손잡이의 번호를 넣지 않는다. 꼴이 다르면 미리 지은 것을 두고 그릴 때 또 짓는다.

명령을 모으고 내기, 자원의 상태와 장벽, 버퍼의 자리, 패스 여닫기, 옮기기는 여기에 없다. 그래픽 API 의 생김새가 그대로 드러나는 일이라 백엔드마다 따로 짓는다.

## 4. 끼우기

### 4.1 데스크탑

`Engine::new` 보다 먼저, 같은 스레드(주 스레드)에서 `install_graphics_device` 에 장치를 짓는 함수를 맡긴다. 엔진이 창을 OpenGL 없이 연 뒤 부른다. 도는 중에 장치를 잃으면 같은 창으로 다시 부르므로, 여러 번 불려도 되는 함수라야 한다. (11.1 절)

```rust
use vanilla::{install_graphics_device, NativeWindowHandle};

install_graphics_device(|request| {
	let NativeWindowHandle::MacOs { view } = request.window_handle else {
		return Err(String::from("only macOS is supported"));
	};
	let device = my_backend::MyDevice::new(view, request.screen_size, request.sample_count, request.use_vertical_sync)?;
	Ok(Box::new(device))
});
let engine = vanilla::Engine::new(engine_configuration);
```

받는 `GraphicsDeviceRequest` 의 칸은 다음과 같다.

| 칸 | 뜻 |
|---|---|
| `window_handle` | 화면 판을 붙일 창. 맥의 NSView, 윈도우의 HWND 와 HINSTANCE, X11 과 웨이랜드의 포인터다. 창은 엔진이 쥐고 있고 장치보다 오래 산다. |
| `screen_size` | 창 안쪽의 물리 픽셀. 뒤에 바뀌면 `begin_frame` 이 새 크기를 준다. |
| `scale_factor` | 창의 배율. 맥의 레이어에 배율을 맞출 때 쓴다. |
| `use_vertical_sync` | 화면을 넘길 때 주사를 기다릴지. 실행 중에 바뀌지 않는다. |
| `sample_count` | 게임이 바라는 화면의 표본 수. 2 보다 작으면 멀티샘플을 바라지 않는 것이다. 따르지 않아도 되고, 실제로 지은 수를 `read_target_signature(None)` 으로 답한다. 잃은 장치를 다시 지을 때도 처음과 같은 값이 온다. |
| `color_space` | 3D 색 공간. 어느 쪽이든 화면 판은 sRGB 로 바꾸지 않는 8 비트 형식으로 짓는다. 셰이더가 곡선을 직접 걸어 낸다. |

환경 변수 `VANILLA_GRAPHICS_DEVICE` 가 끼운 것을 이긴다.

| 값 | 쓰는 것 |
|---|---|
| 없음 | 끼운 것이 있으면 그것, 없으면 OpenGL |
| `opengl` | OpenGL. 끼운 함수를 부르지 않는다. 그림을 견줄 때 쓴다. |
| `opengl-explicit` | 엔진의 OpenGL 장치를 끼운 장치처럼 돌린다. 앞단이 넘기는 것이 맞는지 볼 때 쓴다. 셰이더를 적을 때(`VANILLA_SHADER_RECORD_PATH`)는 OpenGL 을 고르면 저절로 이 길이다. (9.1 절) |
| `null` | 아무것도 그리지 않는 빈 장치 (10 절) |

### 4.2 바깥 플랫폼

cfg `vanilla_external_platform` 으로 짓는 기기([external-platform.md](external-platform.md))는 `create_screen` 이 장치를 돌려준다.

```rust
fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
	let device = my_backend::MyDevice::new(&self.screen, u32::from(screen_request.sample_count), screen_request.use_vertical_sync)?;
	Ok(PlatformGraphicSource::Device(Box::new(device)))
}
```

- 화면의 크기는 `read_screen_state` 가 준 것이 `begin_frame` 에 프레임마다 온다.
- 화면은 장치가 `end_frame` 에서 넘긴다. `present_screen` 은 그 뒤에 그대로 불리니, 할 일이 없으면 `Ok(())` 만 돌려준다.
- 장치를 잃으면 엔진이 그 장치를 버리고 `create_screen` 을 다시 부른다. 같은 화면에 새 장치를 지어 준다. (11.1 절)
- 멈춤(`complete_suspend`)은 프레임과 프레임 사이에 온다. 그 앞에 엔진이 `wait_idle` 을 부르지는 않는다. 멈추기 전에 GPU 를 비워야 하는 기기면 플랫폼과 장치가 같은 것을 나눠 쥐고 `complete_suspend` 안에서 비운다.

## 5. 한 프레임의 차례

판 A 를 비우고 텍스처 T 로 둘을 그린 뒤, 화면을 비우고 A 의 색으로 그리는 프레임이면 장치는 다음을 받는다.

```text
begin_frame(화면 크기)
  write_texture(T)                       T 는 아직 읽지 않았으니 패스 앞이다
  begin_pass(A, 색과 깊이 Clear)         첫 그리기가 연다
    set_pipeline, set_vertex_input, set_texture(0, T), set_uniform_buffer, set_viewport
    write_uniform(프로그램, 자리, 값)
    draw
    write_buffer(정점)                   앞의 draw 는 쓰기 전의 내용을 읽는다
    draw                                 바뀐 것이 없으면 set_* 도 없다
  end_pass
  begin_pass(화면, 색 Clear)
    set_pipeline, set_vertex_input, set_texture(0, A 의 색), set_viewport
    draw
  end_pass
end_frame                                화면의 패스를 열었으니 화면을 넘긴다
```

- 프레임은 플랫폼의 루프가 열고 닫는다. 첫 프레임 앞(게임의 `initialize`)이나 프레임 사이에 그리면 앞단이 그 자리에서 열고, 다음 프레임이 이어 쓴다. 자원을 짓고 쓰는 것은 프레임 밖에서도 온다.
- 화면에 그리거나 옮긴 프레임만 화면을 넘긴다. 크기가 바뀌면 앞단이 프레임을 닫고 새 크기로 다시 연다.
- 창을 최소화해 크기가 0 이면 앞의 크기로 온다. `begin_frame` 에 0 은 오지 않는다. 숨기거나 접어 넘기지 못하는 창이면 넘기지 않고 `Ok` 로 답하고, 화면의 주사 하나만큼 쉰다.
- 화면의 내용은 앞 프레임의 것이 남지 않는다고 본다. 비우지 않은 화면을 `Load` 로 열 수도 있다.

## 6. 함수의 표

자세한 약속은 `GraphicsDevice` 와 타입들의 rustdoc 에 있다. 아래는 언제 불리고 무엇을 돌려주는지의 모음이다. '안' 은 패스 안에서만, '밖' 은 패스 밖에서만, '둘 다' 는 어디서나 불린다는 뜻이다. 그리기, 비우기, 옮기기, 풀기, 밉맵, 읽기는 늘 프레임 안이다.

### 묻기

| 함수 | 불리는 때 | 돌려줄 것 |
|---|---|---|
| `get_name` | 오류 글, 기록 | 짧은 영문 소문자 이름. |
| `get_limits` | 자주 | 한도와 기능. 바뀌지 않는다. |
| `read_format_support` | 형식을 고를 때 | 읽기, 거르기, 그리기, 섞기가 되는지와 표본 수. 실수 판에 그리지 못한다고 답하면 엔진이 8 비트로 물러선다. |

### 자원

| 함수 | 불리는 곳 | 하는 일과 돌려줄 것 |
|---|---|---|
| `create_texture`, `delete_texture` | 둘 다 | 텍스처. 처음 바이트를 함께 줄 수 있다. 판에 붙이거나 옮겨 쓰는 텍스처의 빈 자리는 비워 둔다. 못 지으면 `Err`. |
| `write_texture` | 둘 다 | 한 네모에 바이트 쓰기. 패스 안에서 오면 그 패스 앞으로 보내도 된다. (12 절의 예외) |
| `set_texture_sampler` | 둘 다 | 텍스처에 붙은 샘플러 바꾸기. |
| `generate_mipmap` | 밖 | 0 단계로 나머지 단계 짓기. sRGB 형식은 선형에서 평균한다. |
| `create_sampler`, `delete_sampler` | 둘 다 | 유닛에 따로 묶는 샘플러. |
| `create_buffer`, `delete_buffer` | 둘 다 | 버퍼. 고치는 잦기(`BufferUpdate`)가 온다. |
| `write_buffer` | 둘 다 | 버퍼에 쓰기. 앞서 맡긴 그리기는 쓰기 전의 내용을 읽는다. |
| `read_buffer` | 밖 | 기다려 읽기. 드물다. |
| `create_vertex_input`, `delete_vertex_input` | 둘 다 | 속성과 버퍼와 색인의 묶음. (GL 의 버텍스 어레이) |
| `add_vertex_attributes`, `set_vertex_buffer`, `set_index_buffer` | 둘 다 | 지은 묶음 고치기. `set_vertex_buffer` 는 그리기마다 올 수 있어 가벼워야 한다. |
| `read_vertex_layout` | 둘 다 | 꼴 번호. 속성과 걸음이 같으면 같은 번호, 1 부터. |
| `create_surface`, `read_surface_sample_count`, `delete_surface` | 둘 다 | 셰이더가 읽지 않는 판. (멀티샘플 색과 깊이) 비워 둔다. |
| `create_render_target`, `check_render_target`, `set_render_target_view`, `delete_render_target` | 둘 다 | 색 판과 깊이 판의 묶음. |
| `read_target_signature` | 둘 다 | 판의 형식과 표본 수. `None` 이면 화면이다. |

막 지은 판의 내용은 WebGL 과 같이 색 0, 깊이 1, 스텐실 0 이다. 단계와 층과 표본 모두에 든다. 앞단과 게임은 막 지은 판을 `Load` 로 열 수 있다. 나눠 받은 메모리에는 앞서 놓인 텍스처가 남아 있으므로, 그래픽 API 가 비워 주지 않으면 백엔드가 지을 때 한 번 비운다. 표면은 늘 비우고, 텍스처는 `TextureDescriptor::needs_clear` 가 참일 때 비운다. 연 패스를 끊지 않게, 다음 명령보다 먼저 가는 명령 묶음에 적는다. 읽기만 하는 텍스처의 빈 자리는 정해지지 않은 것이라 비우지 않아도 된다. `backends/testscenes` 의 `check_fresh_targets` 가 모든 형식과 꼴로 확인한다.

### 셰이더와 파이프라인

| 함수 | 불리는 곳 | 하는 일과 돌려줄 것 |
|---|---|---|
| `create_program` | 둘 다 | 두 글로 프로그램 짓기. 맡기기만 하라는 것(`is_deferred`)이면 뒤에서 짓는다. 이름(`label`)은 부른 자리나 셰이더의 이름이다. |
| `is_program_built`, `finish_program` | 둘 다 | 맡긴 것이 끝났는지와 끝내기. |
| `set_program_uniform_block` | 둘 다 | 이름 있는 유니폼 블록을 묶는 번호에 잇기. |
| `find_attribute`, `list_integer_attributes`, `list_samplers`, `find_uniform` | 둘 다 | 되비추기 자료로 답한다. (`ShaderReflection` 에 같은 이름의 함수가 있다) |
| `write_uniform` | 둘 다 | 유니폼 쓰기. 값은 다시 쓸 때까지 그 프로그램에 남는다. |
| `delete_program` | 둘 다 | 짓는 중이어도, 쓰는 중이어도 온다. |
| `prepare_pipeline` | 밖 | 미리 짓기의 힌트. 하는 일이 없어도 된다. |

### 프레임과 그리기

| 함수 | 불리는 곳 | 하는 일과 돌려줄 것 |
|---|---|---|
| `begin_frame`, `end_frame` | 프레임의 앞뒤 | 앞 프레임을 기다리고 화면 판을 받기, 명령을 내고 화면을 넘기기. |
| `flush` | 밖 | 모아 둔 명령 내기. 기다리지 않는다. |
| `begin_pass`, `end_pass` | 하나씩 | 비우기와 버리기가 여닫을 때 함께 온다. |
| `set_pipeline` | 안 | 프로그램, 정점 꼴, 고정 상태, 판의 꼴. 못 지으면 `Err` 이고 엔진이 그 글을 담아 멈춘다. |
| `set_vertex_input`, `set_constant_attribute`, `set_texture`, `set_uniform_buffer` | 안 | 묶음 고르기. |
| `set_viewport`, `set_scissor`, `set_stencil_reference`, `set_blend_color` | 안 | 파이프라인 밖의 값. |
| `clear_rect` | 안 | 패스 가운데에 네모 비우기. 고른 가위와 마스크에 걸리지 않는다. |
| `draw` | 안 | 그리기. |
| `blit`, `copy_target_to_texture` | 밖 | 판에서 판으로, 판에서 텍스처로. |
| `resolve_target` | 원본의 패스 안이거나 밖 | 멀티샘플 풀기. 열린 패스는 이것이 닫는다. |
| `read_target` | 밖 | 기다려 읽기. |

### 재기와 기다리기

| 함수 | 불리는 곳 | 하는 일과 돌려줄 것 |
|---|---|---|
| `begin_timer`, `end_timer` | 둘 다(프레임 안) | GPU 시간 재기. 못 재는 기기면 `None` 이고 한도의 `has_timer` 가 거짓이다. |
| `read_timer`, `take_timer_disjoint`, `delete_timer` | 둘 다 | 나노초. 아직이면 `None`. |
| `wait_idle` | 밖 | 맡긴 명령이 모두 끝나기를 기다리기. |
| `prepare_exit` | 밖 | 프로그램이 끝난다고 알리기. 뒤 스레드에서 짓던 셰이더와 파이프라인을 멈추고 기다린다. 뒤에서 하는 일이 없는 장치는 구현하지 않아도 된다. |

## 7. 좌표와 깊이와 색의 약속

- 깊이는 -1 ~ 1, 텍스처와 판의 첫 행은 아래다. 뷰포트, 가위, 옮기기, 읽기의 네모도 왼쪽 아래에서 잰다. GL 과 같다.
- 구운 정점 셰이더가 깊이를 0 ~ 1 로 옮기고 y 를 뒤집어 둔다. 그래서 백엔드는 받은 네모를 그대로 쓰고, 뷰포트의 깊이를 0 ~ 1 로 두면 된다.
- 백엔드가 맞출 것은 둘이다. 앞면의 감는 방향을 반대로 걸고, 화면에 낼 때 한 번 위아래를 돌린다. 돌리지 않고 화면만 처음부터 위에서 아래로 그리는 길도 있다. (12 절 Metal)
- `Rgba8UnormSrgb` 형식의 판은 셰이더가 낸 선형 값을 sRGB 로 바꿔 담고 섞기는 선형에서 한다. Metal 과 DirectX 12 는 형식이 그렇게 한다. 화면 판에는 이 형식을 쓰지 않는다.
- 세 채널 형식과 24 비트 깊이가 없으면 네 채널(알파 1)과 32 비트 실수로 짓는다. `read_target_signature` 는 엔진이 청한 형식으로 답한다.
- 빈 유닛을 읽으면 (0, 0, 0, 1) 이다. 깊이 텍스처를 견주지 않고 읽으면 r 만 뜻이 있다.

## 8. 자원을 언제 다시 써도 되는가

앞단은 GPU 가 언제 다 썼는지 모른다. 다음이 약속이다.

- 지우면 이름은 바로 죽는다. 메모리는 그 자원을 쓴 명령이 끝난 뒤에 백엔드가 놓는다.
- `write_buffer` 는 아직 도는 그리기가 읽는 버퍼에도 온다. 백엔드는 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. `BufferUpdate::Cycled` 는 거의 언제나 다 읽은 자리라는 힌트이지 약속은 아니다.
- 유니폼은 프로그램마다의 그림자 블록에 적어 두고, 바뀐 것만 그리기 앞에 고리 버퍼로 올린다.
- 기다려도 되는 곳은 `begin_frame`, `read_target`, `read_buffer`, `finish_program`, `wait_idle` 이다. 다른 함수에서 GPU 를 기다리면 화면이 끊긴다.
- 화면의 주사는 `end_frame` 의 끝, 명령을 내고 화면을 넘긴 뒤에 기다리는 것이 좋다. 엔진은 그 뒤에 창의 사건을 받고 다음 프레임을 열므로 입력이 기다린 만큼 낡지 않는다. `begin_frame` 에서 기다리면 이미 받은 입력을 들고 기다리게 된다. (OpenGL 의 버퍼 바꾸기도 프레임의 끝에서 기다린다)

## 9. 셰이더 꾸러미

엔진과 게임의 셰이더는 GLSL ES 3.00 의 글이다. 백엔드는 글을 옮기지 않고, 미리 구운 꾸러미에서 두 글의 SHA-256 으로 옮긴 셰이더와 되비추기 자료를 찾는다. 굽는 도구는 `tools/shaderbaker` 다. ([TOOLS.md](../../tools/TOOLS.md) 의 shaderbaker 절)

1. 게임을 데스크탑에서 OpenGL 로 돌려 짓는 셰이더와 그리는 파이프라인을 모두 적는다. `VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=<글 폴더>` (백엔드를 끼운 게임은 앞의 것을 주어야 OpenGL 로 돈다) 여러 번, 여러 기계에서 돌려 모아도 된다. 품질 설정의 단계와 항목, 창의 크기와 비, 렌더 배율, 화면의 멀티샘플, 기계의 한도가 바뀌면 엔진이 지을 셰이더는 그 실행에 나오지 않아도 함께 적힌다. 게임의 내용(재질, 켠 효과, 빛의 꼴)은 그 실행에서 쓴 것만 적히므로 게임의 화면을 골고루 지나간다.
2. 굽는다. `shaderbaker <글 폴더> --output shaders.shaderpack --target dxil`
3. 장치를 지을 때 싣는다. `ShaderPackLibrary::find_installed` 는 `VANILLA_SHADER_PACK=<파일>` 이나, 실행 파일의 폴더와 맥 앱 묶음의 Resources 와 지금 폴더의 `<실행 파일의 이름>.shaderpack` 과 `shaders.shaderpack` 을 차례로 찾아 싣고, 없으면 무엇을 해야 하는지 까닭으로 준다. 꾸러미가 게임의 파일 꼴에 들어 있으면 바이트로 연다.

```rust
use vanilla::graphicsdevice::shaderpack::{ShaderPack, ShaderPackLibrary, ShaderTarget};

let mut library = ShaderPackLibrary::new(ShaderTarget::Dxil);
library.add_pack(ShaderPack::open(std::path::Path::new("game.shaderpack"))?);
```

`create_program` 은 `library.find(label, vertex_source, fragment_source)` 로 찾는다. 받은 `ShaderPackPair` 의 `code_list` 에 옮긴 셰이더(MSL 의 글, DXIL 이나 SPIR-V 의 바이트)가, `reflection` 에 유니폼과 블록과 샘플러와 속성의 자리가 있다. `ShaderReflection::write_uniform` 이 그림자 블록을 채우고, `find_uniform`, `list_samplers` 같은 함수가 트레이트의 물음에 그대로 답한다.

- 표적이 `ShaderTarget::Msl` 이면 `code_list` 에 MSL 의 글과, 구울 때 애플의 컴파일러가 있었으면 미리 컴파일한 `Metallib` 가 함께 온다. metallib 를 읽지 못하면 글로 짓는다.
- 개발 중에는 `VANILLA_SHADER_BAKER=<shaderbaker 의 경로>` 를 주면 꾸러미에 없는 짝을 그 자리에서 굽는다. 출시하는 게임에는 주지 않는다.
- 묶는 자리의 번호와 축의 약속은 `vanilla::graphicsdevice::shaderpack` 의 설명에 있는 표가 기준이다.
- 게임이 지을 때 고른 속성 자리(`ProgramDescriptor::attribute_locations`)는 꾸러미가 모른다. 백엔드가 이름으로 이어 정점 묶음의 자리를 구운 자리로 바꿔 건다.

### 9.1 파이프라인 미리 짓기

Metal 과 DirectX 12 는 파이프라인을 처음 쓸 때 드라이버가 셰이더를 GPU 의 말로 컴파일한다. 그리는 순간에 하면 그 프레임이 선다. 그래서 개발할 때 쓰인 파이프라인을 적어 두고, 게임이 켜질 때 뒤에서 미리 짓는다.

1. 적기: `VANILLA_SHADER_RECORD_PATH` 를 주면 앞단이 `set_pipeline` 을 부를 때마다 처음 보는 꼴을 파일 하나로 적는다. 앞단이 있는 길에서만 적히므로, 데스크탑에서 적기를 켜면 OpenGL 을 고른 때도 `opengl-explicit` 으로 돈다. 그 길은 그림이 OpenGL 을 바로 부른 것과 바이트까지 같고, 파이프라인을 아는 유일한 OpenGL 의 길이다.
2. 싣기: `shaderbaker` 가 셰이더의 짝마다 목록으로 꾸러미에 넣는다. 새로 적은 파이프라인만 늘었으면 `--merge` 로 셰이더를 다시 굽지 않고 더한다. 도구의 판을 올렸으면 `--merge` 없이 새로 굽는다.
3. 짓기: 백엔드가 `ShaderPackPair::pipelines` 를 받아 뒤 스레드에서 짓는다.

`ShaderPipeline` 에는 손잡이가 없다. 정점 속성은 구운 자리로, 판은 형식으로 적혀 있어 다른 실행과 다른 기계와 다른 백엔드에서 그대로 쓴다. 백엔드가 맞출 것은 셋이다.

| 칸 | 맞출 것 |
|---|---|
| `attributes` 의 `location` | 구운 자리다. 프로그램이 고른 자리를 다시 잇지 않고 바로 건다. 셰이더가 읽는데 목록에 없는 속성은 고정 값(`set_constant_attribute`)에서 읽는다. |
| `is_screen` 과 `target` | 화면에 그린 것이면 `target` 은 적은 기계의 화면이다. 이 장치의 화면의 꼴로 바꾼다. |
| `state` | 그 API 의 파이프라인에 들지 않는 칸(Metal 의 깊이, 면 버리기 같은 것)만 다른 것이 여럿 올 수 있다. 꼴을 줄인 뒤 같은 것은 한 번만 짓는다. |

백엔드가 지킬 것:

- 짓는 때는 둘이다. `ShaderPackLibrary::is_build_ahead` 가 참이면(처음 값) 장치를 지을 때 `list_packed` 의 짝을 모두 뒤에서 짓기 시작한다. 목록은 적을 때 먼저 쓰인 차례다. 적은 실행이 짓지 않고 함께 적기만 한 짝(품질이나 창의 크기가 바뀌면 쓰는 것)은 목록에 없고 `find` 로는 찾아진다. 짝 하나의 셰이더와 파이프라인을 끝내고 다음 짝으로 가야 첫 화면의 것이 먼저 끝난다. 거짓이면 `create_program` 이 온 짝만 짓는다. 게임이 `set_build_ahead` 로 고르고, 엔진과 백엔드는 기기를 보고 몰래 바꾸지 않는다.
- 다른 기계에서 적은 것에는 이 GPU 가 받지 않는 형식과 표본 수가 있을 수 있다. 짓기 앞에 능력을 보고 건너뛴다. (오류 대신 프로세스를 멈추는 API 도 있다)
- 그릴 때 이미 지어졌으면 그대로 쓴다. 다른 스레드가 짓는 중이면 그것만 기다리고, 줄에 서 있기만 하면 그리는 스레드가 스스로 짓는다. 줄이 다 돌기를 기다리지 않는다.
- 지은 파이프라인은 프로그램을 지워도 남긴다. 미리 짓기만 하고 프로그램을 지우는 게임(`ShaderWarmer`)이 뒤에 같은 셰이더를 다시 지으면 그것을 쓴다.
- `is_program_built` 는 그 프로그램의 적힌 파이프라인까지 다 지어야 참이다. `finish_program` 은 셰이더만 기다린다.
- 뒤 스레드는 그리는 스레드와 소리보다 한 단계 낮은 등급으로 돌린다. (맥의 QoS, 윈도우의 `THREAD_PRIORITY_BELOW_NORMAL`) 너무 낮추면 바쁜 기계에서 미리 짓기가 밀려, 그리는 스레드가 그만큼 스스로 짓느라 선다.

적힌 것이 모자라도 게임은 돈다. 적지 않은 파이프라인은 전처럼 그리는 순간에 짓는다. 적은 기계가 고르지 않은 형식이나 표본 수(실수 판, 멀티샘플)를 고르는 기계에서도 그렇다. 품질 단계를 바꿔 가며 적어 모으면 그만큼 준다.

## 10. 확인하는 법

### 검사 장치

`CheckDevice` 는 아무 장치나 감싸, 넘기기 앞에 약속을 본다. OpenGL 은 봐주지만 Metal 과 DirectX 12 는 받지 않는 것까지 본다. 게임을 돌릴 때는 환경 변수로 켠다.

```text
VANILLA_GRAPHICS_DEVICE_CHECK=1 <게임>
```

어긋난 것은 자원과 셰이더의 이름과 함께 표준 오류에 적히고, 끝에 센 수가 나온다. 새 백엔드를 처음 돌릴 때는 장치가 돌려준 답(정점 꼴의 번호, 판의 꼴, 겹친 손잡이)이 먼저 걸린다. 백엔드의 시험에서는 `CheckDevice::new` 로 감싸면 처음 어긋난 자리에서 멈춘다.

```rust
use vanilla::graphicsdevice::{CheckDevice, GraphicsDevice};

let device = CheckDevice::new(Box::new(my_backend::MyDevice::new_offscreen()?));
device.begin_frame([640, 360]).unwrap();
```

### 빈 장치

`NullDevice` 는 GPU 없이 모든 부름에 말이 되는 답을 준다. 그리지 않고 읽으면 0 이다. GPU 가 없는 기계에서 게임을 끝까지 돌리거나(`VANILLA_GRAPHICS_DEVICE=null`), 감싸서 부르는 차례만 보는 시험에 쓴다. `tools/externalgraphicsdevice` 가 그 보기다.

### 그림 견주기

같은 게임을 `VANILLA_GRAPHICS_DEVICE=opengl` 로 한 번, 끼운 장치로 한 번 돌려 찍는다. (`VANILLA_CAPTURE_PATH`, `VANILLA_CAPTURE_FRAMES`) 창을 여는 것 말고는 같은 코드라, 다른 것은 백엔드의 몫이다. 장치만 보는 시험은 같은 부름을 두 장치에 넣고 읽은 화소를 견준다. 그 장면들(장치에 바로 넣는 부름, 엔진의 2D 와 3D 그리기)이 `backends/testscenes` 에 있다. 맥에서는 창 없는 OpenGL(`testscenes::opengl`)로 그 자리에서 그려 견주고(`backends/metal/tests` 가 그 보기다), OpenGL 이 없는 기계에서는 맥의 OpenGL 로 미리 뜬 기준 그림과 견준다. (`backends/directx12/tests`)

다른 GPU 나 다른 드라이버의 그림과 견줄 때 맞출 것:

- 화면의 표본 수. 창에 멀티샘플을 주지 않는 드라이버가 있다. (윈도우의 메사 llvmpipe) 그대로 견주면 모든 모서리가 다르다. `VANILLA_CAPTURE_SAMPLE_COUNT=1` 로 둘 다 표본 하나로 찍는다.
- 정해지지 않은 정밀도. 텍스처 거르기의 소수 자리, 압축 텍스처를 푸는 반올림, 큐브의 이음새를 거르는 법은 GPU 마다 다르다. `backends/testscenes` 의 견주기는 `VANILLA_REFERENCE_LOOSE=1` 이면 채널마다 4 까지 봐주고, 작은 차이가 커지는 그림만 이름을 적어 비율을 준다. 섞기 하나가 틀리거나 위아래가 뒤집히거나 샘플러가 바뀐 것은 이 자로도 떨어진다.
- 시간. 애셋을 다 받은 때부터 시간이 가는 장면은 읽는 데 걸린 시간에 따라 한 프레임쯤 어긋날 수 있다.

엔진의 예제로 견주려면 `backends/runexamples.sh <백엔드>` 를 쓴다. 저장소의 `backends` 아래에 둔 크레이트면 예제를 고치지 않고 `vanilla_nativegraphics::install()` 을 그 백엔드의 `install()` 로 바꾼 사본으로 모두 짓고, `--capture <폴더> <이름표>` 를 주면 숨긴 창에서 돌려 찍는다. 같은 실행 파일을 `VANILLA_GRAPHICS_DEVICE=opengl` 로 돌리면 기준 그림이 나온다.

### 일부러 잃어 보기

`VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=30` 을 주면 서른 번째로 여는 프레임에서 장치를 잃는다. `30,120` 처럼 여러 번도 된다. 앞서 되살아난 지 5 초가 되지 않았으면 1 초를 쉬고 되살리므로(11.1 절) 그만큼 뒤의 프레임을 찍는다. 끼운 장치에만 걸린다. (`opengl-explicit` 과 `null` 도 된다) 잃게 하고 찍은 그림을 그냥 찍은 그림과 견주면, 백엔드가 같은 창에 다시 붙는지와 게임이 `Restored` 에서 제 자원을 모두 다시 짓는지가 보인다.

엔진은 트레이트의 `lose_device` 를 부른다. 장치를 진짜로 잃게 하는 물음(DirectX 12 의 `ID3D12Device5::RemoveDevice`)이 있으면 그것을 부르고, 없으면 다음 `end_frame` 이나 `begin_frame` 이 `DeviceLost` 를 주게 한다. 구현하지 않으면 엔진이 잃은 척한다.

### 엔진 저장소의 확인

`tools/checkexternalplatform.sh` 의 셋째와 넷째가 엔진 밖의 크레이트로 두 길을 모두 돌린다. 도중에 장치를 잃는 것도 든다.

## 11. 실패와 잃음

| 무엇 | 엔진이 하는 일 |
|---|---|
| 데스크탑에서 맡긴 함수가 `Err` 를 줌, 또는 지은 장치로 엔진의 기본 자원을 짓지 못함 | 까닭을 표준 오류에 적고, 창을 새로 열어 OpenGL 로 그린다. 게임은 돈다. |
| 바깥 플랫폼에서 장치로 엔진의 기본 자원을 짓지 못함 | `Engine::run` 이 한 번 더 `create_screen` 을 부르고, 그때도 실패하면 그 까닭으로 끝난다. |
| 셰이더 하나를 `create_program` 이나 `finish_program` 이 짓지 못함 | 게임이 지은 것이면 `ShaderProgram::new` 가 그 까닭을 `Err` 로 준다. 엔진의 효과면 그 효과만 빠지고 표준 오류에 적히며, 대부분 `Engine::add_graphic_error_listener` 로도 알린다. |
| `set_pipeline` 이 `Err` 를 줌 | 까닭을 담아 멈춘다. |
| `begin_frame` 이 `ScreenOutdated` 를 줌 | 같은 크기로 한 번 더 부른다. 그때 화면 판을 다시 짓는다. 두 번 이어 주면 장치를 잃은 것으로 친다. |
| `end_frame` 이 `ScreenOutdated` 를 줌 | 넘어간다. 다음 `begin_frame` 에서 다시 지으면 된다. |
| `begin_frame` 이나 `end_frame` 이 `DeviceLost` 를 줌 | 그 장치를 버리고 같은 화면에 새 장치를 짓게 한다. 게임은 웹에서 컨텍스트를 잃었을 때와 같은 알림을 받는다. (11.1 절) |

### 11.1 장치를 잃으면

드라이버를 새로 깔거나, GPU 가 멈춰 재설정되거나, 외장 GPU 를 뽑으면 장치를 잃는다. 백엔드는 까닭(DirectX 의 `GetDeviceRemovedReason`)을 스스로 기록하고, 그 프레임의 나머지는 받아 버리고, 닫을 때나 다음에 열 때 `DeviceLost` 를 준다. 그 뒤로 엔진은 그 장치를 부르지 않는다.

엔진은 다음을 프레임 사이에 한다.

1. 게임에 `GraphicContextEvent::Lost` 를 알린다. (`Engine::add_graphic_context_event_listener`)
2. 잃은 장치를 버린다. 화면 판이 창에서 떨어져야 한다. 창 하나에 화면 판을 하나만 받는 API 가 있어 새것을 짓기 앞에 버린다. 끝나지 않을 명령을 기다리며 서지 않는다.
3. 데스크탑이면 `install_graphics_device` 의 함수를, 바깥 플랫폼이면 `create_screen` 을 다시 부른다. 그 함수는 GPU 의 목록부터 새로 받는다.
4. 지어지면 기본 셰이더와 묶어 그리기, 그림 텍스처, 글자 아틀라스, 섞기와 뒤 흐림과 화면 효과의 판을 다시 짓고 `GraphicContextEvent::Restored` 를 알린다. 게임은 이때 스스로 지은 셰이더와 렌더 타깃과 3D 렌더러와 메시를 다시 짓는다. 웹에서 하는 일과 같다.
5. `Err` 면 1 초마다 다시 부른다. 드라이버를 까는 동안은 몇십 초까지 지어지지 않을 수 있다. 120 번을 넘으면 그 까닭을 담아 게임을 끝낸다. (`Engine::run` 이 `Err` 를 준다) 되살린 장치를 5 초 안에 다시 잃으면 되살아난 것으로 치지 않고, 1 초를 쉰 뒤 이어 센다. OpenGL 로 물러서지 않는다. 그때는 같은 드라이버의 OpenGL 도 되지 않고, DirectX 12 의 화면 판을 한 번 붙인 창에는 OpenGL 이 다시 그리지 못한다.

되살아날 때까지 창과 입력과 소리와 씬의 갱신은 그대로 돌고 그리지만 않는다. (`Graphic::is_context_lost` 가 참이다)

그동안과 그 뒤에 게임이 앞 장치의 손잡이를 어디에 넘겨도 백엔드에는 오지 않는다. 엔진이 걸러 버린다. 새 장치가 앞 장치와 같은 번호를 다시 주어도 된다. 엔진이 겹치지 않는 이름을 붙인다.

## 12. 그래픽 API 마다 맞출 것

### Metal

- 패스 하나가 `MTLRenderCommandEncoder` 하나다. 남기기와 버리기를 닫을 때 정하려면 `storeAction` 을 `Unknown` 으로 열어 둔다.
- 풀 텍스처를 건 채 연 패스는 닫을 때 반드시 풀어야 하는데, 앞단은 패스를 열 때 뒤에 풀지 알려 주지 못한다. 앞서 한 번 푼 판만 장치가 둔 임시 자리에 풀게 걸고, `resolve_target` 이 오면 거기서 대상으로 옮긴다.
- 멀티샘플 화면을 이어 그릴 패스에서 표본까지 남기며 풀면(`StoreAndMultisampleResolve`) 비싸다. 엔진은 섞기 모드와 배경 흐림에서 화면을 도중에 여러 번 떠 간다. 푼 그림이 있어야 하는 패스만 풀고, 크기를 바꾸지 않는 옮기기는 표본을 바로 읽어 평균한다. 어느 패스인지는 앞 프레임을 보고 고르는데, 앞 프레임에 없던 패스를 모두 풀게 열면 패스가 갑자기 는 프레임 하나가 몇 배로 길어진다. 그런 패스는 이 프레임에서 앞서 그린 패스를 따라 고른다.
- 패스 가운데의 텍스처 쓰기는 따로 연 명령 버퍼의 blit 으로 앞에 낸다. 같은 묶음의 앞선 패스가 이미 쓴 텍스처면 패스를 끊고 이어 연다.
- 점의 크기는 정점 셰이더의 `[[point_size]]` 다. 크기가 정수가 아니어도 그대로 그린다. (OpenGL ES 3.0 의 명세와 크롬과 메사의 코어 컨텍스트가 그렇다. 맥의 OpenGL 만 정수로 반올림한다) 이어진 삼각형은 가장 큰 색인에서 늘 끊긴다.
- 애플 GPU 는 색인으로 그려 꼭짓점을 나눠 쓰는 이웃한 삼각형의 모서리를 삼각형마다 따로 칠하지 않는다. 그 화소들에서 `dFdx`, `dFdy`, `fwidth` 와 저절로 고르는 밉 단계가 틀리고, 멀티샘플이면 보간한 값도 이웃 삼각형의 것이 된다. 조각 셰이더의 결과가 `[[barycentric_coord]]` 에 기대면 바르다. 구운 MSL 에는 그 글이 함수 상수와 함께 들어 있다. (`read_msl_edge_guard`) 백엔드는 `supportsFamily(Apple1)` 이고 `supportsShaderBarycentricCoordinates` 면 상수를 참으로 정해 함수를 꺼낸다.
- 새 텍스처(`newTextureWithDescriptor`)의 내용은 정해지지 않는다. 막 지은 판은 여는 일이 `Clear` 이고 그리는 것이 없는 패스로 비운다. `renderTargetArrayLength` 를 층의 수로 주면 단계마다 패스 하나로 모든 층이 비워진다.
- `Uscaled16x4` 는 `MTLVertexFormatUShort4` 를 `float4` 속성에 걸면 된다.
- 애플 실리콘은 24 비트 깊이가 없고, 시각을 명령 묶음의 처음과 끝에서만 찍는다. 재기가 패스를 끊는다.
- 틀린 값에 오류를 주지 않고 프로세스를 멈추므로 한도와 범위를 먼저 본다. 검사 층은 `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1`.
- 화면을 첫 행이 아래인 텍스처에 그려 돌려 내면, 표본의 자리와 딱 겹친 모서리에서 어느 쪽 화소를 덮는지가 맥의 OpenGL 창과 위아래로 갈린다. `backends/metal` 은 화면만 높이가 음수인 뷰포트로 첫 행을 위로 그린다. 그러면 화면의 가위와 네모와 앞면의 방향, 화면을 읽고 옮기는 자리, 그리고 조각 셰이더의 `gl_FragCoord`, `dFdy`, `gl_PointCoord` 를 뒤집어야 한다.
- CAMetalLayer 의 색 공간은 처음에 sRGB 다. OpenGL 창과 같은 색을 내려면 창의 것(`NSWindow.colorSpace`)을 적고, 창이 다른 화면으로 가면 다시 적는다.
- 보이지 않는 창(`NSWindow.occlusionState`)에서는 `nextDrawable` 이 1 초씩 설 수 있다. 그런 프레임은 넘기지 않는다.
- 화면의 표본과 깊이는 다음 프레임에 남지 않는다. 화면의 마지막 패스를 닫을 때 버리면 타일 메모리를 내려 적지 않는다. 마지막인지는 `end_frame` 에서야 알므로 끝내기를 미뤄 둔다.

### DirectX 12

- 자원의 상태와 장벽은 백엔드가 센다. 상태는 하위 자원(밉 단계, 층)마다 다르다. 앞단은 그리는 판의 텍스처를 그 패스에서 읽지 않으므로 패스마다 한 번 옮기면 된다. 깊이를 쓰지 않는 패스가 깊이 판을 읽을 때만 읽기 전용의 깊이 보기로 바꿔 건다.
- GPU 의 힙에 둔 버퍼는 낼 때마다 `COMMON` 으로 돌아온다. 한 묶음 안에서 옮겨 쓰고 읽으면 그 사이에 장벽이 있어야 한다. 올리기 힙의 버퍼는 늘 `GENERIC_READ` 라 장벽이 없다. 유니폼으로도 걸 수 있게 크기와 시작 자리를 256 의 배수로 맞춘다. 한도의 `uniform_offset_alignment` 는 256 이다.
- 텍스처로 올리는 바이트는 행을 256 바이트에, 시작 자리를 512 바이트에 맞춘 중간 버퍼를 거친다.
- 명령 목록은 자원을 붙들지 않는다. 지운 텍스처와 버퍼와 파이프라인은 마지막으로 쓴 명령의 펜스가 지난 뒤에 놓는다.
- 큰 힙에서 자리를 받은 렌더 판은 비우거나 버리거나 통째로 옮겨 쓴 뒤에야 쓸 수 있다. 지은 자리에서 `ClearRenderTargetView` 와 `ClearDepthStencilView` 로 비우면 막 지은 판의 약속까지 함께 지킨다. 단계마다 모든 층을 덮는 보기 하나면 되고, 자원을 지을 때 알린 값(`D3D12_CLEAR_VALUE`)과 같아 빠르게 비운다. `DiscardResource` 는 내용을 정하지 않으므로 백엔드가 곧바로 통째로 쓰는 판에만 쓴다.
- 밉맵과 색을 바꾸는 옮기기는 백엔드가 스스로 그린다. 단계가 둘 이상인 텍스처는 모두 그릴 수 있게 짓는다.
- 깊이와 멀티샘플은 한 장을 통째로만 옮길 수 있다. 일부만 옮기거나 쓰는 것은 그려서 한다.
- 깊이와 스텐실은 평균해 풀 수 없다. 첫 표본을 읽는 패스로 푼다. 조각 셰이더가 스텐실의 값을 정하지 못하는 GPU 가 있어, 스텐실은 비트마다 한 번씩 그려 옮긴다.
- 셰이더는 꾸러미의 DXIL 을 그대로 파이프라인에 준다. 실행 중에 컴파일하지 않는다. 뿌리 서명은 되비추기 자료로 프로그램마다 짓는다.
- 섞기의 알파 인자는 `_COLOR` 를 받지 않는다. `_ALPHA` 로 바꾼다. 색의 인자로 섞기 색의 색과 알파를 함께 읽는 것은 새 GPU 만 받는다. (WebGL 도 받지 않는다)
- 밉맵을 읽지 않는 샘플러는 가장 큰 단계를 0.25 로 둔다. 0 이면 줄일 때의 거르기가 골라지지 않는다.
- 깊이 밀기의 상수는 정수다. 0 이 아닌 작은 수가 0 이 되지 않게 올린다.
- 점은 늘 한 화소다. 꾸러미의 점 변형으로 점마다 사각형 하나를 인스턴스로 펼친다.
- `Uscaled16x4` 는 형식에 없다. `R16G16B16A16_UINT` 로 걸고, 그 속성을 정수로 받는 변형을 쓴다. 두 변형은 `ShaderCode::find_stages` 가 고른다.
- 그리기 하나의 CPU 시간은 부른 함수의 수가 정한다. 바뀐 것만 걸고, 유니폼은 값이 달라진 블록만 다시 올린다. 앞단은 같은 값도 다시 쓸 수 있다. (배열과 행렬은 그리기마다 온다) 명령 목록의 COM 참조를 그리기마다 베끼지 않는다. 베낄 때마다 참조 수를 오르내리는 부름이 둘 든다.
- 지은 파이프라인을 파일에 남기는 것(`ID3D12PipelineLibrary`)은 하지 않아도 된다. 윈도우와 드라이버가 지은 것을 디스크에 남겨 다음에 켤 때 쓴다. 처음 켤 때는 9.1 의 미리 짓기가 맡는다.
- 장치를 버릴 때는 뒤에서 짓던 스레드가 끝나기를 기다린다. 같은 GPU 의 장치는 프로세스에 하나라, 잃은 장치를 붙든 스레드가 있으면 새로 지어도 잃은 그것을 받는다.
- 명령 목록의 상태는 패스를 넘어 남는다. 패스를 열 때 제 기억을 비우고, 쓰는 것을 모두 다시 건다. 가위는 판 전체, 스텐실 기준값과 섞기 색은 0 이 처음 값이다.
- `SV_VertexID` 는 0 부터 센다. 앞단은 정점 번호를 읽는 셰이더를 첫 정점 0 으로만 그린다.
- 찍은 시각을 버퍼로 옮기는 것은 다음에 내는 묶음에서 한다. 같은 묶음에서 옮기면 값이 나오지 않는 드라이버가 있다.
- 틀린 부름을 돌려주는 값으로 알리지 않는다. 검사 층(`ID3D12Debug`)을 켜고 그 글(`ID3D12InfoQueue`)을 읽는다. `backends/directx12` 는 `VANILLA_DIRECTX12_DEBUG=1` 이면 표준 오류로 옮긴다.
- 창에는 flip 모델의 스왑체인으로 낸다. 창 하나에 하나만 붙고, 한 번 붙은 창에는 OpenGL 이 다시 그리지 못한다. 장치의 다른 것을 모두 지은 뒤 맨 뒤에 붙인다. (엔진은 물러설 때 창을 새로 연다)
- 스왑체인의 버퍼는 첫 행이 위다. 화면을 따로 둔 텍스처에 첫 행을 아래로 그리고, 넘길 때 한 번 돌려 옮긴다. 멀티샘플은 버퍼가 받지 않으므로 화면 텍스처를 멀티샘플로 짓고 풀어서 옮긴다.
- 화면의 주사는 스왑체인의 대기 객체(`FRAME_LATENCY_WAITABLE_OBJECT`)로 `end_frame` 의 끝에서 기다린다. 대기 객체는 부를 때마다 칸을 하나씩 주므로 첫 프레임 앞에서도 한 번 받아 둔다. 밀린 프레임은 둘까지 둔다. 하나면 CPU 와 GPU 가 겹쳐 돌지 못한다.
- 버퍼의 크기를 바꾸려면(`ResizeBuffers`) GPU 가 버퍼를 다 쓰고, 버퍼를 쥔 참조가 하나도 없어야 한다.
- flip 모델은 가려졌다는 답(`DXGI_STATUS_OCCLUDED`)을 주지 않는다. 숨기거나 접은 창인지는 창에 묻는다.
- `MakeWindowAssociation` 으로 DXGI 가 Alt+Enter 를 받지 않게 한다. 전체 화면은 엔진의 창 방식이 맡는다.
- GPU 를 잃으면(드라이버를 새로 깔거나 GPU 가 멈췄을 때) 모든 부름이 실패하고 펜스가 가장 큰 값이 된다. 프레임의 나머지는 받아 버리고 `end_frame` 이나 다음 `begin_frame` 에서 `DeviceLost` 를 준다. 잃은 장치를 쥔 참조를 모두 놓아야 같은 창에 새 장치를 붙일 수 있다. 윈도우는 GPU 마다 장치를 하나만 두므로, 뒤에서 파이프라인을 짓는 스레드가 잃은 장치를 붙들고 있으면 새로 지어도 잃은 그 장치가 온다. 스레드까지 끝낸 뒤 버린다.
- 드라이버를 까는 동안에는 윈도우의 소프트웨어 GPU 만 보인다. 그것으로 되살리면 끝까지 느리므로 `Err` 를 주고 진짜 GPU 가 돌아오기를 기다린다.

## 13. 처음 붙이는 차례

1. 트레이트의 함수를 모두 빈 몸으로 두고 `cargo check` 를 통과시킨다. 물음에는 `NullDevice` 의 답을 그대로 넘겨도 된다.
2. 창 없이 텍스처에 그리는 것부터 짓는다. 버퍼, 정점 묶음, 텍스처, 판, 프로그램, 파이프라인, 패스, `read_target` 의 차례다. 자원의 표와 정점 묶음의 꼴과 프로그램의 유니폼은 `backends/shared` 의 것을 쓰면 된다. (3.1 절) `CheckDevice` 로 감싸고 읽은 화소를 본다.
3. 화면 판을 붙이고 `install_graphics_device` 로 끼워 2D 예제를 돌린다. OpenGL 로 찍은 것과 견준다.
4. 옮기기, 풀기, 밉맵, 깊이 견주기 샘플러를 채우고 3D 예제를 돌린다.
5. `VANILLA_GRAPHICS_DEVICE_CHECK=1` 로 어긋남이 0 인지 본다.
6. 미리 짓기(`is_deferred`, 꾸러미에 적힌 파이프라인, 9.1 절)와 재기를 채운다. 없어도 도는 것이라 맨 뒤에 한다.
