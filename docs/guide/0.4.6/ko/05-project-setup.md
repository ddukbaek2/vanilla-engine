# 프로젝트 시작

게임 크레이트에 엔진을 의존성으로 넣는 법, 기능 플래그와 빌드 프로필, 프로젝트 폴더 꼴과 애셋 폴더, 가장 작은 `main.rs`, 데스크탑 실행과 웹 빌드를 차례로 보고, 끝에 엔진 판을 올리는 법을 모았습니다.

## 엔진 의존성

엔진은 크레이트 하나이고, 그 운영체제의 그래픽 API 를 고르는 작은 크레이트를 함께 씁니다. 게임의 `Cargo.toml` 에 넣습니다.

```toml
[package]
name = "mygame"
version = "0.1.0"
edition = "2021"

[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

- 크레이트 이름은 `vanilla-engine`, 코드에서 쓰는 이름은 `vanilla` 입니다. (`use vanilla::{Engine, Scene};`)
- `vanilla-engine-nativegraphics` 는 시작 파일에서 부르는 `vanilla_nativegraphics::install()` 한 줄을 줍니다. 맥은 Metal, 윈도우는 DirectX 12 의 백엔드가 딸려 옵니다. OpenGL 로만 그릴 게임은 넣지 않아도 됩니다. ("그래픽 백엔드" 장)
- 반사 매크로는 따로 된 크레이트(`vanilla-engine-macros`)에 있지만 엔진이 `vanilla::reflect` 로 다시 내보냅니다. 게임은 따로 넣지 않습니다.
- git 의존성은 저장소의 기본 브랜치를 받습니다. 판을 묶으려면 Cargo 의 `branch`, `tag`, `rev` 키를 씁니다. 두 의존성에 같은 것을 줍니다.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine", tag = "v0.4.6" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine", tag = "v0.4.6" }
```

엔진 저장소를 옆에 받아 두고 고치면서 쓸 때는 `path` 로 가리킵니다.

```toml
[dependencies]
vanilla-engine = { path = "../vanilla-engine" }
vanilla-engine-nativegraphics = { path = "../vanilla-engine/backends/native" }
```

## 새 프로젝트 틀 (tools/projecttemplate)

엔진 저장소의 `tools/projecttemplate` 을 복사하면 바로 도는 게임 크레이트가 됩니다.

```bash
cp -R tools/projecttemplate ../mygame
cargo run --manifest-path ../mygame/Cargo.toml
```

- 복사한 뒤 `Cargo.toml` 의 `name` 을 게임 이름으로 바꿉니다. 엔진 판을 묶으려면 두 의존성에 `tag = "v0.4.6"` 를 더합니다.
- `main.rs` 는 빈 씬 하나이고, 그래픽 API 를 고르는 한 줄(`vanilla_nativegraphics::install`)과 처음 품질 단계 한 줄(`quality_level`)이 들어 있습니다. 품질 단계는 "엔진과 씬 생명 주기" 장에서 봅니다.

## 기능 플래그

| 기능 | 처음 | 하는 일 |
| --- | --- | --- |
| `tls` | 켬 | 데스크탑 `WebSocketClient` 가 `wss://` 를 엽니다. (ewebsock 의 tls, rustls 와 암호 공급자 ring) 웹은 브라우저 WebSocket 이라 상관없습니다 |

`default-features = false` 로 끄면 데스크탑은 `ws://` 만 열립니다. ring 이 C 를 빌드하므로, 윈도우 C 헤더가 없는 맥에서 윈도우 대상을 검사할 때도 끕니다.

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine", default-features = false }
```

```bash
rustup target add x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc --no-default-features
```

## 빌드 프로필

엔진 `Cargo.toml` 에 적힌 `[profile.release]` 와 `[profile.wasm-release]` 는 엔진 저장소를 맨 위로 빌드할 때만 쓰입니다. Cargo 는 의존성 크레이트의 프로필을 읽지 않으므로, 같은 설정을 쓰려면 게임의 `Cargo.toml` 에 옮겨 둡니다.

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

- `release` 는 한 덩어리로 묶어 최적화하고 디버그 기호를 뺍니다.
- `wasm-release` 는 `release` 와 같되 기호를 남겨 wasm-bindgen 이 wasm 기능 정보를 읽게 합니다. 크기를 줄이는 것은 wasm-bindgen 이 합니다. (`--remove-name-section` 은 함수 이름 절을, `--remove-producers-section` 은 만든 도구 절을 뺍니다. 브라우저 오류 자리에서 함수 이름을 보려면 이 둘을 빼고 짓습니다)
- 데스크탑 AVIF 그림은 rav1d 로 풉니다. rav1d 는 opt-level 0 이면 느려서(1600 x 1200 한 장이 dev 빌드에서 2.9 초, rav1d 만 opt-level 3 이면 0.9 초) dev 빌드에서도 rav1d 만 최적화하기를 권합니다.

```toml
[profile.dev.package.rav1d]
opt-level = 3
```

## 프로젝트 폴더 꼴

엔진이 정한 꼴은 없습니다. 아래는 한 예입니다.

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

| 자리 | 쓰임 |
| --- | --- |
| `src/main.rs` | 진입 파일. 엔진 설정을 만들고 첫 씬으로 `Engine::run` 을 부릅니다 |
| `assets/` | 애셋 폴더. 데스크탑은 `EngineConfiguration::asset_directory_paths` 로, 웹은 `asset_base_url` 로 가리킵니다 |
| `web/` | 웹 빌드의 출력 자리. wasm-bindgen 이 낸 `.js` 와 `.wasm` 옆에 `index.html` 을 둡니다 |

## 애셋 폴더

애셋은 애셋 폴더 기준 상대 경로(`"images/logo.png"` 같은)로 요청합니다. 같은 게임 코드가 두 플랫폼에서 이렇게 찾습니다.

| 플랫폼 | 찾는 법 |
| --- | --- |
| 데스크탑 | `asset_directory_paths` 의 후보를 앞에서부터 보고 파일이 있는 첫 후보에서 읽습니다. 어디에도 없으면 첫 후보 기준 경로이고, 후보가 없으면 상대 경로 그대로입니다 |
| 웹 | `asset_base_url` 과 상대 경로를 이은 주소를 fetch 합니다. 비우면(처음 값) 페이지 기준 상대 주소입니다 |

데스크탑의 상대 경로 후보는 실행할 때의 작업 폴더 기준입니다. `cargo run` 은 부른 자리를 작업 폴더로 두므로, 실행 파일을 다른 자리에서 열 때를 위해 실행 파일 옆 폴더도 후보에 넣을 수 있습니다.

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

`Engine::resolve_asset_path` 는 데스크탑에서 실제로 읽을 경로를 돌려줍니다. 이 예제는 어느 후보에도 파일이 없어 첫 후보 기준 경로가 나옵니다.

## 가장 작은 main.rs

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

- `vanilla_nativegraphics::install` 은 `Engine::new` 보다 먼저, 주 스레드에서 한 번 부릅니다. 이 줄을 빼면 데스크탑은 OpenGL 로 그립니다.
- `Graphic` 의 변환은 매 프레임 처음에 단위 행렬로 돌아갑니다. 그대로 그리면 좌표가 그리기 버퍼의 실제 픽셀입니다.
- `pre_draw` 에서 `ViewManager::apply_view_rect` 를 부르면 그다음 그리기가 뷰 좌표로 바뀝니다. (0, 0) 이 뷰의 왼쪽 위이고, 오른쪽 아래가 `ViewManager::get_view_size` 입니다.
- 이 예제는 바탕을 칠하지 않아 화면이 프레임 처음에 비운 검정으로 남습니다. 창 끝까지 바탕색을 칠하려면 `SceneBase::draw_scene_background` 를 부릅니다. (칠한 뒤 뷰 좌표를 겁니다)
- 덮어쓴 `draw` 에서 `self.scene_base.draw(graphic)` 을 부르면 씬의 노드 트리도 그립니다.
- 기준 해상도, 뷰 스케일 모드, 씬의 훅 차례는 "엔진과 씬 생명 주기" 장에서 봅니다.

## 셰이더를 굽는 도구

Metal 과 DirectX 12 로 개발하려면 기계마다 도구를 한 번 깝니다. 마지막 줄은 엔진 저장소의 뿌리에서 부릅니다.

```bash
# macOS
brew install glslang spirv-cross
# Windows
winget install KhronosGroup.VulkanSDK Microsoft.DirectX.ShaderCompiler
# Both, from the engine repository
cargo install --path tools/shaderbaker
```

- 디버그 빌드(`cargo run`)는 `PATH` 에서 도구를 찾아, 처음 보는 셰이더를 그 자리에서 굽습니다. 구운 것은 임시 폴더에 남아 다음 실행부터 바로 읽습니다.
- 도구가 하나라도 없고 셰이더 꾸러미도 없으면 엔진이 표준 오류에 까닭을 적고 OpenGL 로 그립니다. 게임은 그대로 돕니다.
- 출시 빌드(`cargo run --release`)는 `PATH` 를 보지 않습니다. 셰이더 꾸러미를 싣거나 `VANILLA_SHADER_BAKER` 로 도구의 자리를 줍니다. ("그래픽 백엔드" 장)
- 리눅스와 웹은 깔 것이 없습니다.

## 데스크탑 실행과 배포

```bash
cargo run
cargo run --release
cargo build --release
```

- 출시 빌드의 실행 파일은 `target/release/` 에 생깁니다. 애셋 폴더를 실행 파일과 함께 옮기고, `asset_directory_paths` 가 그 자리를 가리키게 합니다.
- `vanilla_nativegraphics::install` 을 부르는 게임은 맥과 윈도우에 셰이더 꾸러미 `shaders.shaderpack` 을 함께 싣습니다. 실행 파일 옆이나 맥 앱 묶음의 `Contents/Resources` 에 둡니다. 없으면 OpenGL 로 돕니다. ("셰이더 굽기" 장)
- 창 설정은 `EngineConfiguration` 의 칸으로 정합니다.

| 칸 | 처음 값 | 뜻 |
| --- | --- | --- |
| `title` | 엔진의 한글 이름 | 창 제목 |
| `window_size` | `Vector2::zero()` | 처음 창 크기 (논리 크기, 0 이면 기준 해상도) |
| `is_resizable` | `true` | 창 크기를 바꿀 수 있는지 |
| `use_vertical_sync` | `true` | 수직 동기 |
| `window_icon_path` | `""` | 창 아이콘 PNG (애셋 폴더 기준 상대 경로, 비우면 기본 아이콘) |
| `default_font_paths` | 빈 목록 | 기본 글꼴 파일. 비우면 운영체제 글꼴에서 원본의 시스템 글꼴 이름 차례로 찾습니다 |

## 웹 빌드

`wasm32-unknown-unknown` 타깃과 wasm-bindgen 명령줄 도구가 있어야 합니다. wasm-bindgen 명령줄 도구의 판은 `Cargo.lock` 에 묶인 `wasm-bindgen` 크레이트 판과 같아야 합니다.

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

- 애셋은 페이지에서 `asset_base_url` 과 이은 주소로 닿는 자리에 둡니다. 게임 코드의 경로(`"images/logo.png"`)를 두 플랫폼에서 같게 쓰려면 데스크탑은 `asset_directory_paths` 를 `assets` 로, 웹은 `asset_base_url` 을 `"assets/"` 로 두고 애셋을 `web/assets/` 에 옮깁니다.
- 캔버스는 `canvas_id`(처음 `mainCanvas`)로 찾고, 없으면 엔진이 그 아이디로 만들어 `body` 끝에 붙입니다. 페이지에 미리 둔 캔버스를 쓰려면 같은 아이디를 줍니다.
- 모듈 스크립트와 애셋 받기는 `file://` 로 연 페이지에서 브라우저가 막으므로 로컬 웹 서버로 엽니다.

웹에서만 쓰는 칸입니다.

| 칸 | 처음 값 | 뜻 |
| --- | --- | --- |
| `canvas_id` | `"mainCanvas"` | 그릴 캔버스의 아이디 |
| `asset_base_url` | `""` | 애셋 주소 앞에 붙일 것 |
| `default_font_url` | `""` | 기본 글꼴 주소. `default_font_bytes` 가 없으면 여기서 받습니다. 비우면 받지 않고 브라우저 시스템 글꼴로 그립니다 |
| `resume_audio_on_touch_end` | `false` | `touchend` 와 `pointerup` 도 사용자 동작으로 보고 오디오를 깨울지 |

## 엔진 판 올리기

엔진의 새 판으로 바꿀 때는 이 절을 차례로 봅니다. 판마다 바뀐 것의 전체 목록은 저장소의 [`UPDATE.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/UPDATE.md) 에 있습니다.

1. 게임 `Cargo.toml` 의 엔진 의존성에서 `tag` 를 새 판으로 바꾸고 `cargo update -p vanilla-engine` 을 부릅니다. `vanilla-engine-nativegraphics` 의 `tag` 도 같이 바꿉니다.
2. 컴파일합니다. 고칠 곳은 대부분 컴파일 오류로 나옵니다. 아래 표에서 오류에 나온 타입을 찾습니다.
3. 컴파일은 되지만 화면이 달라질 수 있는 것을 봅니다.
4. 같은 화면을 두 판에서 찍어 견줍니다. 찍는 법은 "개발자 도구" 장의 "검증용 화면 저장" 에 있습니다.
5. 셰이더 꾸러미를 싣는 게임은 셰이더를 다시 적고 굽습니다. ("셰이더 굽기" 장)

판을 올리기 쉽게 하는 버릇이 둘 있습니다. 이름은 `vanilla::LitMaterial` 처럼 크레이트 맨 위에서 불러옵니다. 모듈 길(`vanilla::graphics3d::...`)은 판마다 옮겨질 수 있습니다. 옵션 구조체는 쓰는 칸만 적고 끝에 `..타입::default()` 를 붙입니다. 그러면 칸이 늘어도 고칠 것이 없습니다.

### 0.4.6 으로 옮기기

0.4.5 의 게임은 대부분 고칠 것이 없습니다. 칸이나 갈래가 늘어 컴파일 오류가 날 수 있는 곳입니다.

| 타입 | 할 일 |
| --- | --- |
| `QualityValues` | 칸을 모두 적어 지었으면 `..QualityValues::default()` 를 붙입니다 |
| `QualityItem`, `QualityValue` | 빠짐없이 가르는 `match` 에 `FoliageDensityScale` 이나 나머지 갈래(`_`)를 더합니다 |
| `JointType2D`, `JointType3D` | 빠짐없이 가르는 `match` 에 `Motor`, `Mouse` 를 더합니다 |

컴파일은 되지만 달라지는 곳입니다.

- 품질 낮음 단계에서는 밀도 배율을 받는 풀을 반만 그립니다.
- 배타 전체 화면이 웨이랜드에서도 `true` 를 돌려주고, 맥에서는 다른 앱으로 넘어갈 수 있습니다.
- 씬 오류의 코드 `asciiFbx` 는 없고, 7.0 보다 옛 FBX 는 `oldFbx` 입니다.

### 0.4.5 로 옮기기

0.4.4 의 게임이 옮기려고 고칠 것은 없습니다. 데스크탑은 전처럼 OpenGL 로 그립니다. 그 운영체제의 그래픽 API 로 바꾸려면 셋을 합니다.

1. 의존성에 `vanilla-engine-nativegraphics` 를 더하고, `Engine::new` 앞에서 `vanilla_nativegraphics::install()` 을 부릅니다.
2. GL 함수를 직접 부르는 게임은 `VANILLA_GRAPHICS_DEVICE=opengl-explicit` 로 돌려 막히는 자리를 찾습니다. ("그래픽 백엔드" 장의 "GL 을 직접 부르는 코드")
3. 게임이 지은 렌더러, 메시, 셰이더, 렌더 타겟을 `GraphicContextEvent::Restored` 에서 다시 짓습니다. ("3D" 장의 "장치를 잃은 뒤 다시 짓기") 웹에도 내는 게임은 이미 하고 있을 일입니다.

화면이 바르게 고쳐져 0.4.4 와 달라 보일 수 있는 곳입니다.

- 윈도우의 AMD 드라이버에서 그려지지 않던 3D 가 그려집니다. 데스크탑 OpenGL 에 넘기는 셰이더에서 샘플러에 붙은 정밀도를 뺍니다. 게임이 쓴 셰이더에도 듭니다.
- 웹에서 WebGL 컨텍스트를 잃었다가 되살린 뒤 그림, 올린 글꼴, `ScreenEffect`, `HeatHazeEffect`, `ToonView3D` 가 사라지거나 깨지지 않습니다. 그 대신 웹의 메모리가 그림 파일의 크기만큼 늡니다.
- 실수 색 판에 그리지 못하는 데스크탑 기기에서 환경맵과 프로브의 빛이 어둡지 않습니다.

### 0.4.4 로 옮기기

칸이나 갈래가 늘어 컴파일 오류가 날 수 있는 타입입니다. 칸을 모두 적어 짓던 코드는 표의 오른쪽을 붙이면 전과 같습니다.

| 칸이 는 구조체 | 붙일 것 |
| --- | --- |
| `ToonDrawOptions` | `..ToonDrawOptions::default()` |
| `LineDrawOptions`(옛 이름 `ToonLineDrawOptions`) | `..LineDrawOptions::default()` |
| `ToonTextureOptions`, `ToonPointLight` | `..ToonTextureOptions::default()`, `..ToonPointLight::default()` |
| `ToonMeshArrays`, `ToonOutlineOptions`, `ToonMaterialRange` | `..ToonMeshArrays::default()` 처럼 그 타입의 `default()` |
| `ToonGlbReadOptions` | `..ToonGlbReadOptions::default()`. 상수로 짓던 것은 `is_material_followed: false` 를 적습니다 |
| `ToonProgramPrewarmOptions`, `PostProcessStackPrewarmOptions` | 그 타입의 `default()` |
| `RenderTargetOptions`, `PostProcessStackOptions` | 그 타입의 `default()` |
| `QualityValues` | `..QualityValues::default()` |
| `MaterialDescription` | `..LitMaterial::create_default_description()` |
| `MeshDescription`, `FbxMaterial` | `vertex_colors: None`, `opacity: 1.0` |
| `AnimationChannel`, `ToonAnimationChannel` | `interpolation: AnimationInterpolation::Linear`, `is_cubic_spline: false` |

| 갈래가 는 열거 | 는 것 |
| --- | --- |
| `PageEvent`, `PlatformType` | `UserChanged`, `Console` |
| `QualityItem`, `QualityValue` | 환경 반사, 프로브, 라이트맵, 모서리 어둠의 방식, 깊이 림의 항목 아홉 |
| `ToonProgramKind`, `ShaderPass` | `FakeShadow`, `HairShadow`. `ShaderPass` 에는 `Subsurface` 도 |
| `IndirectSource` | `Environment` |

빠짐없이 가르는 `match` 에는 그 갈래나 나머지 갈래(`_`)를 더합니다. `QualityItem::ALL` 의 길이도 46 으로 늘었습니다. 배열 타입에 길이를 적어 두었으면 `&[QualityItem]` 로 받습니다.

이름과 뜻이 바뀐 것입니다.

| 쓰던 것 | 할 일 |
| --- | --- |
| `vanilla::experimental::savegame` 의 이름들 | 뺐습니다. `vanilla::SaveGameManager` 처럼 크레이트 맨 위에서 씁니다 |
| PBR 재질의 이름 `Material` | `LitMaterial` 로 바꿔 둡니다. 지금은 두 이름이 같은 타입이라 그대로도 됩니다. 뒤의 판에서 `Material` 은 모든 재질의 바탕(지금의 `MaterialBase`) 이름이 됩니다 |
| 스킨 모형의 재질에 적어 둔 `set_depth_write(false)`, `set_render_queue` | 0.4.3 은 담아 두기만 했고 이제 `SkinnedModelRenderer` 와 `HumanSkinRenderer` 가 따릅니다. 값을 확인합니다 |
| `ToonMaterial` 에 적어 둔 `set_cull_mode` | 이제 툰 그리기가 따릅니다. `Front` 나 `Off` 를 적어 두었으면 뒷면이 보입니다 |
| 그림자 깊이를 직접 그리는 코드 | `ShadowMap::update_light_matrix` 와 `ShadowAtlas::update_lights` 를 `begin_render` 앞에서 부릅니다. 받는 쪽은 `begin_render` 를 부른 때의 빛으로 읽습니다 |

화면이 바르게 고쳐져 0.4.3 과 달라 보일 수 있는 곳도 있습니다.

- 비치는 색의 테두리와 이어진 선은 꺾인 곳이 겹쳐 칠해지지 않고, 90 도 넘게 꺾인 곳의 바깥이 뾰족합니다.
- 비치는 나인 슬라이스 그림의 이음매가 두 번 칠해지지 않습니다.
- 데스크탑은 이어진 전각 부호("）。" 같은)를 웹처럼 반 칸 줄입니다. 그런 글의 너비와 줄바꿈이 달라집니다.
- 맥의 글꼴 굵기를 글꼴 파일의 값으로 읽습니다. 보통 굵기의 Hiragino Sans 가 한 단계 굵어집니다.
- glTF 의 `STEP`, `CUBICSPLINE` 애니메이션이 파일의 뜻대로 움직입니다. 0.4.3 은 모두 직선으로 이었습니다.
- 양면 재질과 알파 문턱을 쓰는 그리기에 화면 공간 바깥선이나 모서리 어둠을 켠 장면은, 선과 어둠이 몸과 같은 모양으로 그려집니다.

## 주의할 점

- 엔진 `Cargo.toml` 의 프로필은 게임 빌드에 이어지지 않습니다. 출시 설정과 `wasm-release` 는 게임 `Cargo.toml` 에 둡니다.
- 엔진과 `vanilla-engine-nativegraphics` 는 같은 판이어야 합니다. `tag` 를 하나만 바꾸면 엔진이 두 벌 들어와 `install` 이 게임의 엔진에 닿지 않습니다.
- 데스크탑 애셋 폴더의 상대 경로는 실행할 때의 작업 폴더 기준입니다. 다른 자리에서 실행 파일을 열면 애셋을 못 찾을 수 있습니다.
- 엔진은 글꼴을 따로 넣거나 받지 않습니다. `default_font_url` 의 처음 값은 빈 글입니다(원본 `defaultFontUrl` 과 같다). 게임 글꼴은 `default_font_url`, `default_font_bytes`, `FontAsset` 가운데 하나로 줍니다.
- `title` 은 데스크탑 창 제목입니다. 웹은 시작할 때 이 칸을 문서 제목에 쓰지 않으므로 `index.html` 의 `<title>` 로 정하거나, 실행 중에 `Engine::set_title` 을 부릅니다.
- 리눅스 대상 검사는 cpal 의 alsa-sys 와 gilrs 의 libudev-sys 가 pkg-config 를 부릅니다. 맥에서 검사할 때는 빈 플래그를 내는 pkg-config 를 `PKG_CONFIG` 로 주고 `PKG_CONFIG_ALLOW_CROSS=1` 로 검사합니다.

## 관련 타입

Engine, EngineConfiguration, Scene, SceneBase, ViewManager, Graphic, Colors
