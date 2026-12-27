<div align="center">

# vanilla-engine

**한 번 짠 러스트 게임 코드가 데스크탑 창에서도, 웹 브라우저에서도 그대로 돕니다.**

[![version](https://img.shields.io/badge/version-0.4.4-d4b06a?style=flat-square)](UPDATE.md)
[![license](https://img.shields.io/badge/license-MIT-3f3f46?style=flat-square)](LICENSE)
[![rust](https://img.shields.io/badge/rust-2021-3f3f46?style=flat-square)](Cargo.toml)
[![renderer](https://img.shields.io/badge/renderer-Metal%20%2F%20DirectX%2012%20%2F%20Vulkan%20%2F%20OpenGL%203.3%20%2F%20WebGL2-3f3f46?style=flat-square)](src/core/graphic.rs)
[![platform](https://img.shields.io/badge/platform-desktop%20%2F%20web%20%28wasm%29-3f3f46?style=flat-square)](src/platform)

[소개](#소개) / [장점](#장점) / [설치와 빠른 시작](#설치와-빠른-시작) / [샘플](#샘플) / [문서](#문서) / [업데이트 기록](UPDATE.md)

<img src="docs/images/hero.jpg" alt="vanilla-engine 예제 화면: 3D 모델, 셰이더 효과, UI 위젯, 한글 입력 필드" width="100%">

</div>

---

## 소개

vanilla-engine 은 실제 게임을 만들며 다듬어 온 웹게임 엔진 [vanilla.js](https://github.com/ddukbaek2/vanilla.js) 를 러스트로 옮긴 2D/3D 게임 엔진입니다. 검증된 API 와 씬 구조는 그대로 가져오고, 러스트의 속도와 안전함, 네이티브 실행을 더했습니다.

## 장점

- **코드 하나로 데스크탑과 웹.** 같은 게임 코드로 데스크탑 실행 파일(윈도우, macOS, 리눅스)과 브라우저용 wasm(WebGL2)을 만듭니다
- **빌림 검사기와 싸우지 않는 씬 그래프.** 노드는 제너레이셔널 핸들(`NodeId`)로 가리키고, `Rc<RefCell>` 없이 노드를 만들고 지웁니다
- **익숙한 노드와 컴포넌트.** vanilla.js 와 이름과 흐름이 같아서 자바스크립트 게임을 옮기기도 쉽습니다
- **기본으로 빠른 2D.** 자동 배칭과 화면 밖 컬링이 처음부터 켜져 있습니다
- **바로 쓰는 UI 위젯, 파티클, 타임라인, 3D, 툰 셰이딩** 을 한 엔진에 갖췄고, vanilla.js 와 같은 저작 도구가 만든 파일을 같은 형식으로 읽습니다
- **원본처럼 쓰는 async/await.** 외부 런타임 없이 데스크탑과 웹이 같은 코드로 돕니다

## 설치와 빠른 시작

`Cargo.toml`:

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

크레이트 이름은 `vanilla-engine` 이고, 코드에서는 짧게 `vanilla` 로 씁니다. (고도가 `godot`, 베비가 `bevy` 로 쓰는 것과 같은 꼴입니다)

`src/main.rs`:

```rust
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
	engine_configuration.title = String::from("바닐라엔진");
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
cargo run --example quickstart
```

`vanilla_nativegraphics::install()` 한 줄이 그 운영체제의 그래픽 API 를 고릅니다. 맥은 Metal(맥 11 부터, 그 앞의 맥은 OpenGL), 윈도우는 DirectX 12, 리눅스는 Vulkan, 웹은 WebGL2 입니다. Metal 과 DirectX 12 와 Vulkan 은 미리 구운 셰이더로 그리므로 개발 기계에는 굽는 도구를 한 번 깝니다. 깔지 않아도 게임은 OpenGL 로 돕니다. (출시할 때 셰이더를 굽는 법은 [TOOLS.md](tools/TOOLS.md) 의 shaderbaker 절)

```bash
brew install glslang spirv-cross                                          # 맥
winget install KhronosGroup.VulkanSDK Microsoft.DirectX.ShaderCompiler    # 윈도우
sudo apt install glslang-tools spirv-cross                                # 리눅스 (우분투, 데비안)
cargo install --path tools/shaderbaker
```

## 샘플

| UI 위젯 | 한글 입력 필드와 리치텍스트 |
| --- | --- |
| <img src="docs/images/uigallery.jpg" alt="UI 위젯 갤러리"> | <img src="docs/images/inputgallery.jpg" alt="입력 필드와 리치텍스트"> |
| **셰이더 스프라이트 49종, 화면 효과, 트레일** | **스키닝 3D, 그림자, 블룸** |
| <img src="docs/images/effectgallery.jpg" alt="효과 갤러리"> | <img src="docs/images/modelviewer.jpg" alt="3D 모델 보기"> |
| **타임라인** | **같은 UI 갤러리를 크롬(wasm)에서** |
| <img src="docs/images/timelineshowcase.jpg" alt="타임라인 쇼케이스"> | <img src="docs/images/web_uigallery.jpg" alt="웹에서 돌린 UI 갤러리"> |
| **리스트, 스냅 스크롤, 차트, 대화 상자** | **카메라, 길찾기, 대화 시스템, 플로팅 텍스트** |
| <img src="docs/images/uigallery2.jpg" alt="UI 위젯 갤러리 2"> | <img src="docs/images/misctour.jpg" alt="misc 도구 둘러보기"> |

예제는 `examples/` 에 있고 `cargo run --example <이름>` 으로 돌립니다. 이름과 내용의 목록은 문서의 빠른 시작에 있습니다.

```bash
cargo run --example uigallery
cargo run --release --example modelviewer
```

## 문서

사용법(씬 생명주기, 노드와 컴포넌트, 애셋 로딩, 웹으로 빌드, 기능 플래그), 검증용 화면 저장, 기술 노트, 성능, 외부 의존성, 진행 상황, 코드 스타일, 개발 환경, 저장소 구조는 사이트 문서에 있습니다.

- 문서 첫 화면: <https://vanillapunch.com/docs/vanilla-engine/>
- 프로젝트 시작(의존성, 기능 플래그, 웹 빌드): <https://vanillapunch.com/docs/vanilla-engine/guide/project-setup/>
- 빠른 시작과 예제 목록: <https://vanillapunch.com/docs/vanilla-engine/guide/getting-started/>
- 기술 노트와 성능: <https://vanillapunch.com/docs/vanilla-engine/guide/technical-notes/>
- 외부 의존성: <https://vanillapunch.com/docs/vanilla-engine/guide/dependencies/>
- 구조 설계: <https://vanillapunch.com/docs/vanilla-engine/guide/architecture/> 와 [ARCHITECTURE.md](ARCHITECTURE.md)
- 엔진 밖에서 끼우기: [새 기기의 플랫폼](docs/platform/external-platform.md), [OpenGL 이 아닌 그래픽 장치](docs/platform/external-graphics-device.md)
- 업데이트 기록: [UPDATE.md](UPDATE.md)

## 링크

- 원본 엔진: <https://github.com/ddukbaek2/vanilla.js>
- 엔진 소개: <https://vanillapunch.com/tools/#vanilla-engine>
- 문서: <https://vanillapunch.com/docs/vanilla-engine/>
- 저작 도구: <https://vanillapunch.com/tools/>
- 업데이트 소식: <https://vanillapunch.com/news/?kind=patch>
- 문의: <https://vanillapunch.com/support/>

## 라이선스

[MIT](LICENSE) © vanillapunch

- 제3자 라이선스 고지는 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) 한 파일에 모았습니다. 자세한 것은 [문서](https://vanillapunch.com/docs/vanilla-engine/guide/overview/) 의 라이선스 절에 있습니다.
- 예제가 읽는 3D 모형과 애니메이션은 vanilla.js 저장소의 것입니다. oldface 의 인물은 Epic Games 의 MetaHuman(데모 전용, https://www.metahuman.com/ , https://www.metahuman.com/en-US/license)이고 엔진 라이선스에 들지 않습니다. 문의나 제외 요청은 contact@vanillapunch.com 으로 보내 주세요.
