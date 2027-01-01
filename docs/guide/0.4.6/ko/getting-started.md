# 빠른 시작

엔진을 의존성으로 넣고, 흰 사각형 하나를 그리는 씬을 데스크탑 창으로 띄운 뒤, 같은 코드를 웹으로 빌드합니다. 끝에 저장소의 예제 목록이 있습니다.

## 의존성

`Cargo.toml`:

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
```

크레이트 이름은 `vanilla-engine` 이고, 코드에서는 짧게 `vanilla` 로 씁니다. (엔진 `Cargo.toml` 의 `[lib]` 이름이 `vanilla` 입니다. 고도가 `godot`, 베비가 `bevy` 로 쓰는 것과 같은 꼴입니다)

`vanilla-engine-nativegraphics` 는 그 운영체제의 그래픽 API 를 고르는 작은 크레이트입니다. 코드에서는 `vanilla_nativegraphics` 로 씁니다. 없어도 게임은 돌고, 그때 데스크탑은 OpenGL 로 그립니다.

## 첫 씬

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

![첫 씬을 돌린 화면: 검은 바탕에 흰 사각형 하나](../images/quickstart.webp)

엔진 저장소 안에서는 같은 코드가 `examples/quickstart.rs` 에 있습니다. (`cargo run --example quickstart`, 창 제목만 다릅니다)

- `vanilla_nativegraphics::install()` 은 `Engine::new` 앞에서 한 번 부릅니다. 맥은 Metal, 윈도우는 DirectX 12, 리눅스는 Vulkan 으로 그리고, 웹은 WebGL2 그대로입니다. 부르지 않으면 데스크탑은 모두 OpenGL 입니다. ("그래픽 백엔드" 장)
- 씬은 `Scene` 트레이트를 구현합니다. 꼭 구현할 것은 씬 공통 상태(`SceneBase`)를 내주는 `get_scene_base`, `get_scene_base_mut` 둘이고, 나머지 훅(`load`, `initialize`, `tick`, `pre_draw`, `draw` 같은 것)은 필요한 것만 덮어씁니다. 훅의 이름과 인자는 원본과 같습니다. (`load(engine)`, `tick(time_delta)`, `draw(graphic)`, 엔진을 받지 않는 훅에서는 `Engine::get_engine()`)
- `pre_draw` 에서 부른 `SceneBase::draw_scene_background` 는 창 전체를 씬 배경색(처음 검정)으로 칠하고, 그다음 그리기를 뷰 좌표로 바꿉니다. 그래서 `draw` 의 `Rect::create(100.0, 100.0, 200.0, 120.0)` 은 기준 해상도 1280 x 720 안의 자리입니다.
- 기본 `draw` 는 씬의 노드 트리를 그립니다. 이 예제는 노드가 없어 덮어쓴 `draw` 에서 사각형만 그립니다. 노드를 쓰는 씬은 덮어쓴 `draw` 에서 `self.scene_base.draw(graphic)` 을 함께 부릅니다.
- `reference_resolution_size` 는 게임이 그리는 기준 해상도입니다. 창 크기가 달라도 뷰 스케일 모드(처음 `ViewScaleMode::StretchShort`)가 이 크기를 창에 맞춰 늘이고 줄입니다.
- `auto_resize_on_window_resize` 를 켜면 창 크기가 바뀔 때 캔버스를 창에 맞춥니다.
- 데스크탑 창은 `EngineConfiguration::window_size` 가 0 이면(처음 값) 기준 해상도 크기로 열립니다.
- `Engine::run` 은 데스크탑에서는 창을 닫거나 `Engine::exit_application` 을 부를 때까지 돌아오지 않고, 웹에서는 프레임 콜백을 걸어 둔 뒤 바로 돌아옵니다. 창이나 GL 컨텍스트를 만들지 못하면 `Err` 에 까닭을 담아 돌려줍니다.

## 개발할 때 까는 도구

Metal, DirectX 12, Vulkan 은 미리 옮긴 셰이더로 그립니다. 개발하는 기계에 굽는 도구를 한 번 깔아 두면, 디버그 빌드의 게임이 처음 보는 셰이더를 그 자리에서 구워 씁니다. 마지막 줄은 엔진 저장소를 받아 그 뿌리에서 부릅니다.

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

깔지 않아도 위의 예제는 돕니다. 도구가 없으면 엔진이 표준 오류에 까닭을 적고 OpenGL 로 그립니다. 게임을 낼 때는 셰이더를 구워 함께 싣습니다. ("셰이더 굽기" 장)

## 웹으로 빌드

`wasm32-unknown-unknown` 타깃과 [wasm-bindgen](https://github.com/rustwasm/wasm-bindgen) 명령줄 도구가 있으면 됩니다. 엔진 저장소에서 위 예제를 빌드하면 이렇습니다.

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

- `wasm-release` 프로필은 엔진 `Cargo.toml` 에 있습니다. 자기 게임 크레이트에서는 같은 프로필을 게임의 `Cargo.toml` 에 둡니다. ("프로젝트 시작" 장)
- 캔버스는 `EngineConfiguration::canvas_id`(처음 `mainCanvas`)로 찾고, 페이지에 없으면 엔진이 그 아이디로 만들어 `body` 끝에 붙입니다.
- 모듈 스크립트와 애셋 받기는 `file://` 로 연 페이지에서 브라우저가 막습니다. 로컬 웹 서버로 엽니다. (예: `python3 -m http.server --directory web 8000` 뒤 `http://localhost:8000`)

## 예제

모두 엔진 저장소의 `examples/` 에 소스가 있습니다.

```bash
cargo run --example uigallery
cargo run --release --example modelviewer
```

| 예제 | 내용 |
| --- | --- |
| `quickstart` | 이 장의 첫 씬과 같은 코드 |
| `nodebasics` | 노드, `Paint`, `Text`, 직접 만든 컴포넌트 |
| `uigallery`, `uigallery2` | UI 위젯 전부 |
| `inputgallery` | 입력 필드, 한글 IME 조합, 선택 영역, 리치텍스트, 게임패드 진동 시험 (패드의 A, B, X, Y) |
| `effectgallery` | 셰이더 스프라이트 49종, 화면 효과, 트레일, 파티클(렌더 모양 넷, 끌개, 흔들림, edge, 월드 공간) |
| `particleeffects` | 파티클 이펙트 열여덟(불, 분수, 눈, 비, 색종이, 폭발, 불꽃놀이, 별가루, 불씨, 거품, 소용돌이, 마법 궤적, 유성우, 번개, 은하, 군집, 화산, 워프) |
| `spriteeffects` | 스프라이트 셰이더, 화면 효과, 연출 스물다섯을 목록에서 골라 보기 |
| `uisample` | UIDocument 로 uiasset(JSON) 읽어 화면 짓기 |
| `uishowcase` | VANILLA CONSOLE 대시보드 앱(대시보드, 스토어, 설정, 컴포넌트 네 화면, 테마 바꾸기, 팝업, 토스트, 문맥 메뉴, 끌기 칩, 반응형 배치) |
| `misctour` | 카메라, 길찾기, 대화 시스템, 화면 흔들림, 플로팅 텍스트 |
| `cameratour` | Camera2D 회전 둘러보기: 천천히 도는 카메라, 끌어 팬, 커서 고정 휠 줌, 흔들림, 노드 배율 트윈, Indicator (원본 examples/cameratour) |
| `timelineshowcase` | 타임라인 문서 재생 |
| `modelviewer` | 스키닝 3D(glTF, FBX), 그림자, 블룸 |
| `ancientmountain` | 3인칭 산 오르기: 절차 지형과 3중 텍스처, 마네킹 달리기, 점프, 등반, 뛰어내리기, 여우 여섯, 정상 깃발, 섀도우 맵, 블룸, 모션 블러, 옵션 패널 |
| `neonhorizon` | 네온 그리드 지형 달리기: 별과 유성, 함대, 부스트 빛살, 먼지 파티클, 블룸, 색수차, 필름 그레인, 필믹 톤맵, 옵션 패널 |
| `oldface` | 원본 OLD FACE 장면: 사람 피부 렌더러(피부, 눈, 머리카락), 그림자, AO, SSS, 블룸, ACES, FXAA, 표정 모프와 주름 맵 (숫자 키로 표정) |
| `engineextras` | 테, 진행 고리, 부드러운 그늘, 마우스 커서, 카메라 손짓, 마우스 단추와 손가락 입력 (직접 눌러 본다) |
| `devtoolsshowcase` | 개발자 도구(F2): 하이어라키, 인스펙터, 통계, 로컬 스토리지, 설정 |
| `toonshowcase` | 툰 3D: 기본 도형과 바깥선, GLB 모형의 뼈대 움직임, 셀 셰이딩, 바위 2 천 개 인스턴싱과 화면 밖 거르기, 그림자, HDR 블룸 |
| `toonshading` | VRM 1.0 캐릭터 셀 셰이딩(MToon 꼴 램프, 얼굴 구면 노멀, 앞머리 그림자와 비침, 림 라이트, 블룸, FXAA), 표정 단추, Quaternius 동작을 VRM 뼈에 옮기기, 노드 제약, 궤도 카메라 (원본 examples/toonshading) |
| `toonview` | 노드 사각형 안 툰(ToonView3D), Camera3D 로 3D 점 위에 얹은 2D, 비치는 것 정렬, 툰 색 보정 |
| `toonfx` | 툰 화면 공간 바깥선과 GPU 효과(터짐, 연기 기둥, 흐르는 자국, 빔, 번개, 리본, 빛 점) |
| `toonpost` | 툰 HDR 마무리 세 판(기본, 멀티샘플 4 와 다단 블룸, LDR 길의 밝기와 밝힌 자리), 새 자국 꼴과 발밑 그늘 |
| `toonmaterial` | 툰 머티리얼 셰이더 조각, 바탕색 텍스처와 데칼, 점광과 정반사와 림, 반 램버트 띠, 더하기 홀로그램, 평면 거울, 영구 인스턴스 버퍼 |
| `toonstyle` | 툰 셰이딩과 바깥선 견주기: 그늘 셋, 그림자, 점광과 스포트라이트, 단단한 하이라이트, 림, 매트캡, 화면 공간 바깥선(반 크기 선의 판 TOON_STYLE_SCALE, 모형마다의 꼴 TOON_STYLE_TOGGLES), 껍데기 바깥선(TOON_STYLE_SHELL) |
| `scene3d` | 3D 씬 파일: `camp.scene3d.json` 을 `Scene3D` 로 읽어 노드 사각형에 띄우고, 누르면 씬 파일의 다음 카메라로, 낮과 저녁 바꾸기, 3D 점 위에 얹은 이름표 |
| `scenewalk` | 씬 파일 하나로 만든 맵: 씬 파일의 충돌로 걷고, 구워 둔 길 찾기 메시로 누른 자리까지 가기 |
| `audiotone` | 소리 재생, 효과음 풀, 비프 |
| `gamepadlist` | 연결된 게임패드 목록 |
| `uiscenelayout` | UIScene 과 UINode 오토레이아웃(세이프 에어리어 가이드, 여백 가이드, 같은 너비 단추, 글의 자연 크기) |
| `windowshowcase` | 창 쌓기와 긴 글 확인 창, 바깥 누르기와 모두 닫기, 화면 페이드, UI 가 받지 않은 누름만 놀이 입력으로 |
| `loadingshowcase` | AssetLoader 로 함께 받기(없는 파일은 실패 목록), 바꾼 로딩 화면, 빌드 판, FixedStepper 로 움직이는 공 |
| `asyncawait` | 원본처럼 async/await: 불러오기 작업이 아틀라스를 await 로 받는 동안 로딩 화면, 이야기 작업이 wait::seconds, wait::next_frame, fade_screen_async, Promise 로 차례로 돈다 |
| `textnodeextras` | 글자 칸 맞춤, 배율이 움직이는 글, 반투명 고리와 호와 선분, 스프라이트 아틀라스, 구운 그림을 나눠 쓰는 그림자 글 |
| `panelayout` | 화면 분할 패널(Pane): 도구 막대, 끌어서 크기를 바꾸는 패널, 오른쪽 패널의 엔진 화면 (웹은 DOM 요소, 데스크탑은 엔진 노드) |
| `blendmodes` | 블렌드 모드 26 가지를 칸마다: 반투명 그림과 도형, 글자, 나인슬라이스, 자르기, 파티클, 바꿔 끼운 셰이더, 반투명 렌더 타겟 |
| `textshaping` | 글자 모양 짓기: 오른쪽에서 왼쪽 글(아랍어 글자 잇기), 가짜 기울임과 굵게, 한중일 낱말 줄바꿈, 글자 묶음 표시 수, 그림자 글의 기울임과 밑줄, DynamicFont 글자 아틀라스 |
| `scenedocument` | UI 문서: vanilla.js 비주얼 에디터 꼴의 씬 파일(.scene.json)을 읽어 노드 트리를 짓고, 다시 내보내 견준다 |

- 예제가 읽는 자산은 모두 이 저장소의 `examples/assets` 와 `examples/oldface_assets` 에 들어 있습니다. 다른 저장소를 받아 둘 필요가 없습니다.
- 예제는 애셋 경로를 저장소 루트 기준으로 적어 두었으므로 저장소 루트에서 실행합니다.
- 무거운 3D 예제는 `--release` 로 돌립니다. (Cargo 의 dev 빌드는 최적화를 하지 않습니다)

## 관련 타입

Engine, EngineConfiguration, Scene, SceneBase, Graphic, Rect, Colors, Vector2, ViewScaleMode
