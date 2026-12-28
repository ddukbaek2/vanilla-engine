# 셰이더 굽기

Metal, DirectX 12, Vulkan 으로 그리는 게임은 미리 옮겨 둔 셰이더를 파일 하나(`.shaderpack`)에 담아 함께 냅니다. 이 장은 게임을 돌려 셰이더를 적고, 도구로 굽고, 꾸러미를 싣고, 빠진 셰이더를 찾는 차례를 다룹니다. OpenGL 과 웹으로만 내는 게임은 할 일이 없습니다.

## 왜 굽는가

게임과 엔진의 셰이더는 GLSL ES 3.00 한 가지로 적습니다. OpenGL 과 웹은 그 글을 실행 중에 컴파일합니다. 다른 백엔드는 제 꼴을 따로 받으므로, `shaderbaker` 가 글을 그 꼴로 옮겨 꾸러미에 담습니다. 게임의 셰이더 코드는 바뀌지 않습니다.

| 표적 | 읽는 백엔드 | 구울 때 드는 프로그램 |
| --- | --- | --- |
| `msl` | Metal | glslang, spirv-cross |
| `metallib` | Metal (미리 컴파일한 것, `msl` 도 함께 실립니다) | 위의 둘과 애플의 Metal 컴파일러 |
| `dxil` | DirectX 12 | glslang, spirv-cross, dxc |
| `spirv` | Vulkan | glslang, spirv-cross |

꾸러미에는 셰이더로 그릴 때의 상태(파이프라인)도 함께 담깁니다. 게임이 켜질 때 뒤 스레드가 그것까지 미리 지어, 효과가 처음 나오는 순간에 화면이 서지 않습니다. 맥 M2 Pro 에서 설치하고 처음 켰을 때, 효과 예순 남짓을 한꺼번에 그리는 예제(`effectgallery`)의 가장 긴 프레임이 1,401 ms 에서 118 ms 로 줄었습니다.

개발하는 동안에는 굽지 않아도 됩니다. 도구를 깔아 두면 디버그 빌드가 처음 보는 셰이더를 그 자리에서 굽습니다. ("그래픽 백엔드" 장)

## 도구 깔기

glslang 과 spirv-cross, `shaderbaker` 를 까는 법은 "그래픽 백엔드" 장의 "셰이더를 굽는 도구" 에 있습니다. 표적에 따라 더 드는 것이 있습니다.

| 표적 | 기계 | 까는 법 |
| --- | --- | --- |
| `dxil` | 윈도우 | `winget install Microsoft.DirectX.ShaderCompiler` |
| `dxil` | macOS | [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) 에 든 dxc |
| `dxil` | 리눅스 | 같은 SDK, 또는 [DirectXShaderCompiler](https://github.com/microsoft/DirectXShaderCompiler/releases) 의 `linux_dxc` 묶음 |
| `metallib` | macOS | Xcode 를 깔고 `xcodebuild -downloadComponent MetalToolchain` |

- dxc 는 1.8.2505 부터의 판을 씁니다. 앞의 판은 윈도우가 받지 않는 파일을 낼 수 있고, 그러면 도구가 까닭을 적고 굽지 않습니다.
- 윈도우용 `dxil` 은 맥이나 리눅스에서 구워도 됩니다. `metallib` 는 맥에서만 굽습니다.
- 굽는 프로그램은 게임에 실리지 않습니다.

## 1. 셰이더 적기

게임을 데스크탑에서 OpenGL 로 돌리면서 폴더 하나를 줍니다. 엔진이 짓는 셰이더와 그리는 파이프라인이 그 폴더에 적힙니다.

```bash
VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=out/shaders cargo run
```

`install` 을 부른 게임은 `VANILLA_GRAPHICS_DEVICE=opengl` 을 꼭 함께 줍니다. 그래야 백엔드 대신 OpenGL 로 돌며 적습니다. 적는 동안의 화면은 바이트까지 전과 같습니다.

엔진이 알아서 적는 것과 게임을 돌려야 적히는 것이 있습니다.

| 셰이더를 가르는 것 | 적히는 것 |
| --- | --- |
| 창의 크기와 비, 렌더 배율, 화면의 멀티샘플, 기계의 한도 | 그 실행에 나오지 않아도 적힙니다 |
| 품질 단계와 품질 항목 | 그 실행이 쓴 렌더러와 재질과 빛에서 나올 수 있는 것이 모두 적힙니다. 어느 품질로 적어도 됩니다 |
| 게임의 내용(재질, 켠 효과, 빛의 종류, 게임이 지은 `ShaderProgram`, `FullscreenPass`) | 그 실행에서 쓴 것만 적힙니다 |
| 파이프라인 | 그 실행에서 그린 것만 적힙니다 |

그래서 게임의 화면과 효과를 골고루 지나가며 적습니다. 한 번에 다 돌지 않아도 됩니다. 같은 폴더로 여러 번 돌리면 새것만 더해지고 겹치지 않습니다. 다른 기계에서 적은 폴더는 구울 때 함께 줍니다.

- 툰의 기능을 더는 품질 항목 `ToonFeatureMask` 는 네 단계의 값과 지금 값만 적힙니다. 게임이 다른 값을 고르게 하면 그 값으로도 돌립니다.
- 게임이 품질과 창의 크기를 바꾸지 않으면 `VANILLA_SHADER_RECORD_UNBUILT=0` 을 함께 주어 꾸러미를 줄입니다. 그 실행에서 쓰지 않은 것은 적지 않습니다.
- 게임이 GL 의 `create_shader` 로 직접 지은 프로그램은 적히지 않습니다. `ShaderProgram` 으로 바꿉니다.
- 폴더에는 셰이더마다 `.vert`, `.frag`, 이름을 담은 `.label` 이, 파이프라인마다 `.pipeline` 이 생깁니다. 이름은 글에서 셈한 것이라 고치지 않습니다.

## 2. 굽기

내는 운영체제에 맞춰 표적을 고릅니다.

```bash
shaderbaker out/shaders --output dist/macos/shaders.shaderpack --target metallib
shaderbaker out/shaders --output dist/windows/shaders.shaderpack --target dxil
shaderbaker out/shaders --output dist/linux/shaders.shaderpack --target spirv
```

도구를 깔지 않고 엔진 저장소에서 바로 부를 수도 있습니다.

```bash
cargo run --release -p vanilla-engine-shaderbaker -- ../mygame/out/shaders --output ../mygame/dist/macos/shaders.shaderpack --target metallib
```

| 인자 | 뜻 |
| --- | --- |
| `<폴더>...` | 셰이더를 적은 폴더. 여럿을 줄 수 있습니다 |
| `--output <파일>` | 쓸 꾸러미. 꼭 줍니다 |
| `--target <표적,...>` | 굽는 표적. 쉼표로 여럿을 줍니다. 주지 않으면 `msl`, `dxil`, `spirv` 이고, 애플의 컴파일러가 있으면 `metallib` 도 굽습니다 |
| `--merge <꾸러미>` | 앞서 구운 꾸러미에 있는 것은 다시 굽지 않고 합칩니다 |
| `--integer-attribute <이름>` | 16 비트 정수를 실수로 읽는 정점 속성의 이름. `vertexJoints` 는 주지 않아도 됩니다 |
| `--hlsl-folder <폴더>` | 옮긴 HLSL 글을 폴더에 씁니다. 들여다볼 때 씁니다 |
| `--glslang`, `--spirv-cross`, `--dxc`, `--metal` | 프로그램이 `PATH` 에 없을 때 그 경로 |
| `--threads <수>` | 함께 굽는 수. 주지 않으면 기계의 코어 수입니다 |
| `--quiet` | 진행을 찍지 않습니다 |

- 옮기지 못한 셰이더가 있으면 그 이름과 원래 글의 줄 번호, 까닭을 모두 적고 끝 코드가 1 입니다. 나머지는 꾸러미에 담깁니다. 빌드 스크립트에서는 끝 코드를 봅니다.
- 같은 글이면 몇 번을 구워도 바이트까지 같은 꾸러미가 나옵니다.
- spirv-cross 만 새 판으로 올렸을 때는 `--merge` 없이 처음부터 굽습니다. 그 프로그램은 제 판을 말하지 않아 도구가 바뀐 것을 모릅니다.

꾸러미에 든 것은 `inspect` 로 봅니다. 이름이나 해시의 앞자리를 주면 셰이더 하나의 유니폼, 샘플러, 속성, 파이프라인까지 나옵니다.

```bash
shaderbaker inspect dist/macos/shaders.shaderpack
shaderbaker inspect dist/macos/shaders.shaderpack stage.rs:42
```

게임이 지은 셰이더의 이름은 `ShaderProgram::new` 나 `FullscreenPass::new` 를 부른 자리(파일 이름과 줄 번호)입니다.

## 3. 꾸러미 싣기

파일 이름을 `shaders.shaderpack` 으로 하고 실행 파일 옆에 둡니다. 코드로 읽을 것은 없습니다. 백엔드가 장치를 지을 때 찾습니다.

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

찾는 차례는 실행 파일의 폴더, 맥 앱 묶음의 `Contents/Resources`, 지금 작업 폴더입니다. 폴더마다 실행 파일과 이름이 같은 꾸러미(`mygame.shaderpack`)를 먼저 보고, 없으면 `shaders.shaderpack` 을 봅니다. 처음 찾은 하나만 싣습니다. 실행 파일 여럿을 한 폴더에 두면 저마다 이름이 같은 꾸러미를 둡니다.

다른 자리의 꾸러미로 돌려 보려면 `VANILLA_SHADER_PACK` 으로 줍니다. 이 변수가 있으면 그 파일만 봅니다.

```bash
VANILLA_SHADER_PACK=dist/macos/shaders.shaderpack cargo run --release
```

## 4. 빠진 셰이더 찾기

꾸러미에 없는 셰이더를 게임이 지으면 이렇게 됩니다.

- `ShaderProgram::new`, `FullscreenPass::new` 처럼 게임이 부른 함수는 `Err` 를 줍니다. 오류 글에 셰이더의 이름과 할 일이 있습니다.
- 엔진의 효과는 그 효과만 그려지지 않고, 표준 오류에 까닭이 적힙니다. 대부분은 `Engine::add_graphic_error_listener` 의 리스너에도 옵니다.

디버그 빌드는 깔아 둔 도구로 그 자리에서 구워 메우므로 빠진 것이 보이지 않습니다. 찾을 때는 출시 빌드에 꾸러미를 주고, `VANILLA_SHADER_BAKER` 를 주지 않고 돌립니다. 게임의 화면을 골고루 지나가며 표준 오류를 봅니다.

```bash
VANILLA_SHADER_PACK=dist/macos/shaders.shaderpack cargo run --release 2> out/shader-errors.txt
```

리스너로 모으면 시험하는 사람의 기계에서도 놓치지 않습니다.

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

빠진 것이 나오면 그 화면을 지나가며 같은 폴더에 다시 적고, `--merge` 로 앞 꾸러미에 더합니다.

```bash
VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=out/shaders cargo run
shaderbaker out/shaders --output dist/macos/shaders.shaderpack --target metallib --merge dist/macos/shaders.shaderpack
```

셰이더는 있는데 파이프라인이 적히지 않은 것은 오류가 아닙니다. 처음 그리는 순간에 지으므로 그 프레임이 길어집니다. `VANILLA_METAL_BUILD_LOG=1`(윈도우는 `VANILLA_DIRECTX12_BUILD_LOG=1`)로 돌리면 그리는 스레드가 멈춘 시간이 적힙니다.

## 미리 짓기

꾸러미에 적힌 셰이더와 파이프라인은 창을 연 때부터 뒤 스레드가 짓습니다. 적을 때 먼저 쓰인 것부터 짓습니다. 로딩 화면에서 `ShaderWarmer` 나 렌더러와 후처리의 `prewarm` 을 쓰는 게임은 파이프라인까지 끝난 뒤에 다 됐다는 답을 받습니다.

셰이더가 아주 많아 처음의 CPU 와 메모리를 아끼려면 미리 짓기를 끕니다. 그러면 게임이 프로그램을 지을 때 그것만 뒤에서 짓습니다. 아래는 맥에서 끄는 보기이고, 의존성에 `vanilla-engine-metal` 이 있어야 합니다. `vanilla_metal::install` 대신 부릅니다.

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

코드를 고치지 않고 켬과 끔을 견줄 때는 `VANILLA_SHADER_BUILD_AHEAD=0` 을 줍니다.

## 어디서나 지어지는 셰이더 쓰기

게임이 직접 쓰는 셰이더가 지킬 것입니다.

- 반복문 안에서 밉맵이 없는 텍스처(그림자 지도, 깊이 판, 화면 판)는 `texture()` 대신 `textureLod(..., 0.0)` 으로 읽습니다. `texture()` 면 윈도우의 셰이더 컴파일러가 반복문을 펼치느라 오래 걸리거나 짓지 못할 수 있습니다.
- 셰이더 단계 하나에 샘플러는 16 개까지입니다.
- 유니폼 블록의 배열은 받지 않습니다.
- 유니폼 구조체 안의 `vec2` 는 8 바이트에 맞는 자리에 둡니다. 맞지 않으면 도구가 까닭을 적고 굽지 않습니다. 구조체 밖의 유니폼은 상관없습니다.
- 16 비트 정수를 실수 속성으로 넣으면 그 이름을 `--integer-attribute` 로 줍니다.

내기 직전이 아니라 셰이더를 쓴 때에 한 번 구워 보면 옮기지 못하는 것을 일찍 압니다.

## 내기 전에 볼 것

1. 게임의 화면과 효과를 모두 지나가며 셰이더를 적었습니다. 새 화면, 재질, 효과를 더했으면 다시 적습니다.
2. 엔진의 판을 올렸으면 다시 적고 `--merge` 없이 굽습니다. 엔진의 셰이더가 바뀌면 앞 꾸러미에서 찾지 못합니다.
3. `shaderbaker` 의 끝 코드가 0 입니다.
4. 배포할 폴더 그대로 출시 빌드를 돌렸을 때 OpenGL 로 물러섰다는 줄이 표준 오류에 없습니다.
5. 같은 실행에서 셰이더를 짓지 못했다는 줄이 없습니다.
6. 운영체제마다 맞는 표적의 꾸러미가 실렸습니다. 맥은 `metallib`, 윈도우는 `dxil` 입니다.

## 환경 변수

| 변수 | 하는 일 |
| --- | --- |
| `VANILLA_SHADER_RECORD_PATH=<폴더>` | 짓는 셰이더와 그리는 파이프라인을 폴더에 적습니다 |
| `VANILLA_SHADER_RECORD_UNBUILT=0` | 그 실행에서 쓰지 않은 엔진 셰이더는 적지 않습니다 |
| `VANILLA_SHADER_PACK=<파일>` | 그 꾸러미만 씁니다 |
| `VANILLA_SHADER_BAKER=<경로>` | 꾸러미에 없는 셰이더를 구울 도구. 출시 빌드에서도 듣습니다 |
| `VANILLA_SHADER_CACHE=<폴더>` | 그 자리에서 구운 셰이더를 둘 폴더 |
| `VANILLA_SHADER_BUILD_AHEAD=0` | 켤 때 미리 짓지 않습니다 |

## 주의할 점

- 꾸러미는 셰이더 글의 해시로 찾습니다. 셰이더를 한 글자라도 고치면 다시 적고 굽습니다.
- 꾸러미가 없으면 게임은 OpenGL 로 돌고, 꾸러미는 있는데 셰이더 하나가 빠지면 그 효과만 나오지 않습니다. 뒤의 것은 OpenGL 로 물러서지 않으니 내기 전에 찾습니다.
- 디버그 빌드의 화면이 다 나온다고 꾸러미가 온전한 것은 아닙니다. 도구가 메운 것일 수 있습니다.
- 셰이더를 적은 폴더는 지우지 않고 두면 다음 판에 이어 씁니다. 엔진의 판을 올렸을 때는 비우고 다시 적어, 쓰지 않는 셰이더가 실리지 않게 합니다.
- 환경 변수를 앞에 붙이는 꼴은 맥과 리눅스의 셸입니다. 파워셸에서는 `$env:VANILLA_SHADER_RECORD_PATH = "out/shaders"` 처럼 먼저 정하고 게임을 돌립니다.

## 관련 타입

ShaderProgram, FullscreenPass, ShaderWarmer, ShaderPackLibrary, ShaderPack, ShaderTarget, Engine, GraphicError, GraphicErrorKind, GraphicErrorListener
