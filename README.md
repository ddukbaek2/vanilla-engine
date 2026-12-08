<div align="center">

# 바닐라엔진

**한 번 짠 러스트 게임 코드가 데스크탑 창에서도, 웹 브라우저에서도 그대로 돕니다.**

[![version](https://img.shields.io/badge/version-0.4.2-d4b06a?style=flat-square)](UPDATE.md)
[![license](https://img.shields.io/badge/license-MIT-3f3f46?style=flat-square)](LICENSE)
[![rust](https://img.shields.io/badge/rust-2021-3f3f46?style=flat-square)](Cargo.toml)
[![renderer](https://img.shields.io/badge/renderer-OpenGL%203.3%20%2F%20WebGL2-3f3f46?style=flat-square)](src/core/graphic.rs)
[![platform](https://img.shields.io/badge/platform-desktop%20%2F%20web%20%28wasm%29-3f3f46?style=flat-square)](src/platform)

[왜 바닐라엔진인가](#왜-바닐라엔진인가) / [빠른 시작](#빠른-시작) / [사용법](#사용법) / [예제](#예제) / [기술 노트](#기술-노트) / [성능](#성능) / [외부 의존성](#외부-의존성) / [업데이트 기록](UPDATE.md)

<img src="docs/images/hero.jpg" alt="바닐라엔진 예제 화면: 3D 모델, 셰이더 효과, UI 위젯, 한글 입력 필드" width="100%">

</div>

---

## 왜 바닐라엔진인가

바닐라엔진은 실제 게임을 만들며 다듬어 온 웹게임 엔진 [vanilla.js](https://github.com/ddukbaek2/vanilla.js) 를 러스트로 옮긴 2D/3D 게임 엔진입니다. 검증된 API 와 씬 구조는 그대로 가져오고, 러스트의 속도와 안전함, 네이티브 실행을 더했습니다.

- **코드 하나로 데스크탑과 웹.** 같은 게임 코드로 데스크탑 실행 파일(윈도우, macOS, 리눅스(X11, 웨이랜드), OpenGL 3.3)과 브라우저용 wasm(WebGL2)을 만듭니다. 창, GL, 입력, 애셋 로딩, 오디오, 클립보드, 한글 입력(IME), 시스템 글꼴의 차이는 엔진의 플랫폼 레이어가 모두 처리합니다.
- **빌림 검사기(borrow checker)와 싸우지 않는 씬 그래프.** 노드는 제너레이셔널 핸들(`NodeId`)로 가리킵니다. `Rc<RefCell>` 없이 노드를 마음껏 만들고 지우고, 지운 노드를 가리키는 핸들은 `None` 이 되어 댕글링 참조가 생기지 않습니다.
- **익숙한 노드와 컴포넌트.** ECS 를 새로 배울 필요 없이, 유니티나 코코스처럼 노드에 컴포넌트를 붙여 게임을 짭니다. vanilla.js 와 이름과 흐름이 같아서 자바스크립트 게임을 옮기기도 쉽습니다.
- **기본으로 빠른 2D.** 자동 배칭과 화면 밖 컬링이 처음부터 켜져 있습니다. 적 3만 2천 마리가 움직이는 장면에서 드로우 콜이 32,008 번에서 73 번으로 줄어듭니다.
- **바로 쓰는 UI 위젯.** 버튼, 슬라이더, 스크롤 뷰, 리스트 뷰, 드롭다운, 대화 상자, 토스트, 차트, 진행 고리, 창 쌓기와 확인 창, 단추 반응과 토스트 모션, 누름 자리 넓히기, 제약 기반 오토레이아웃, 그리고 한글 조합까지 되는 입력 필드와 리치텍스트가 들어 있습니다.
- **vanilla.js 와 같은 저작 도구.** UI Editor, Timeline Editor, Particle Editor, Visual Editor 가 저장한 파일(`.uiasset.json`, `.timeline.json`, `.vfx.json`, `.scene.json`, `.prefab.json`)을 vanilla.js 와 같은 형식으로 읽습니다. 도구는 설치 없이 브라우저에서 바로 열립니다(<https://vanillapunch.com/tools/>, [저작 도구 안내](docs/guide/0.4.0/ko/19-authoring-tools.md)).
- **연출 도구가 엔진 안에.** 파티클, 셰이더 스프라이트 효과 49종, 화면 효과 59종, 트레일, 아지랑이, 이징 31종을 갖춘 타임라인과 애니메이터, 트윈. 블렌드 모드는 Canvas2D 합성 26 가지를 모두 그립니다.
- **3D 도 같은 화면에서.** glTF/GLB 와 FBX(순수 러스트 로더) 스키닝 모델, PBR 머티리얼, 사람 피부 렌더러, 그림자, 블룸과 다단 블룸, 멀티샘플 렌더 타겟, 앰비언트 오클루전, 서브서피스 스캐터링. 툰 3D 는 그늘 램프 셀 셰이딩(바탕과 1 차, 2 차 그늘의 Step, Feather, 램프 텍스처, 그림자가 그늘 색으로, 단단한 툰 하이라이트와 림, 그늘 쪽 림, 매트캡, 천사 고리, 색마다 빛 색 켜고 끄기, 점광과 스포트라이트 그림자 아틀라스)과 바깥선(거리에 따라 굵기를 맞추고 멀면 사라지는 껍데기, 바로 이웃 경계에서 잡고 점프 플러딩으로 넓히는 화면 공간), 빛 묶음(점광, 스포트라이트, 림, 하이라이트), 셰이더 조각을 끼우는 머티리얼, 인스턴스 꼴과 영구 인스턴스 버퍼, 그리기 단계 콜백, HDR 마무리(MSAA, 다단 블룸, 색 보정), GPU 효과(파티클, 불덩이, 충격파, 자국, 빔, 번개)를 갖췄습니다. 3D 장면 위에 2D UI 를 바로 얹고, 노드 사각형 안에도 3D 를 그립니다.
- **게임 제작에 필요한 기능까지.** 길찾기, 2D 충돌, 스티어링, 플랫포머 캐릭터 물리, 상태 머신(FSM), 오브젝트 풀, 고정 걸음, 시드 기반 난수(vanilla.js 와 비트까지 같은 수열), 다국어와 언어 묶음, 대화 시스템, 타자기 효과, 로컬 저장소, 입력 동작(키, 패드 단추, 축 묶기), 게임패드와 진동, 카메라 손짓, 애셋 함께 받기와 로딩 진행률, 스프라이트 아틀라스, 소리 표와 음악, 효과음 버스, 화질 자동 조절, 웹소켓(wss 포함).
- **원본처럼 쓰는 async/await.** 엔진이 스레드 하나짜리 실행기를 품습니다. 작업은 원본 async 함수처럼 맡기는 자리에서 첫 await 까지 돌고, 남은 것은 매 프레임 이어 돕니다. `await this.atlas.load(path)` 는 `scene_context.with(|scene, engine| scene.atlas.load(engine, path)).await` 한 줄이고, `wait::seconds(1.0).await`, 씬을 내려도 이어 도는 작업, `await unloadScene` 까지 vanilla.js 와 같습니다. tokio 같은 외부 런타임 없이 데스크탑과 웹이 같은 코드로 돌고, await 없이 손잡이를 맡겨 두는 꼴도 그대로 됩니다.

| UI 위젯 | 한글 입력 필드와 리치텍스트 |
| --- | --- |
| <img src="docs/images/uigallery.jpg" alt="UI 위젯 갤러리"> | <img src="docs/images/inputgallery.jpg" alt="입력 필드와 리치텍스트"> |
| **셰이더 스프라이트 49종, 화면 효과, 트레일** | **스키닝 3D, 그림자, 블룸** |
| <img src="docs/images/effectgallery.jpg" alt="효과 갤러리"> | <img src="docs/images/modelviewer.jpg" alt="3D 모델 보기"> |
| **타임라인** | **같은 UI 갤러리를 크롬(wasm)에서** |
| <img src="docs/images/timelineshowcase.jpg" alt="타임라인 쇼케이스"> | <img src="docs/images/web_uigallery.jpg" alt="웹에서 돌린 UI 갤러리"> |
| **리스트, 스냅 스크롤, 차트, 대화 상자** | **카메라, 길찾기, 대화 시스템, 플로팅 텍스트** |
| <img src="docs/images/uigallery2.jpg" alt="UI 위젯 갤러리 2"> | <img src="docs/images/misctour.jpg" alt="misc 도구 둘러보기"> |

## 빠른 시작

`Cargo.toml`:

```toml
[dependencies]
vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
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

`reference_resolution_size` 는 게임이 그리는 기준 해상도입니다. 창이나 브라우저 크기가 달라도 엔진이 그 크기에 맞춰 늘리고 줄입니다.

## 사용법

### 씬 생명주기

| 단계 | 하는 일 |
| --- | --- |
| `create()` | 씬을 불러올 때 맨 먼저 한 번. 엔진이 필요 없는 칸을 채웁니다 (원본 `create`) |
| `load(engine)` | 애셋 로딩을 요청하고 `scene_base.track_asset` 으로 등록합니다. 원본 `async load(engine)` 처럼 await 로 불러오려면 `engine.spawn_scene_task` 로 작업을 맡기고 `scene_base.track_task` 로 등록합니다 |
| `draw_on_load` | 등록한 애셋과 작업이 끝날 때까지 매 프레임 호출됩니다. 로딩 화면을 그립니다 |
| `initialize` | 로딩이 끝난 뒤 한 번 호출됩니다. 노드 트리를 만듭니다 |
| `tick(time_delta)` | 매 프레임 업데이트. 기본 구현이 노드와 컴포넌트, 터치, 트윈을 업데이트합니다 |
| `pre_draw`, `draw`, `post_draw` | 매 프레임 렌더링. 기본 `draw` 가 노드 트리를 그립니다 |
| `unload` | 씬을 내릴 때 `finalize` 다음. 원본 `async unload` 처럼 여기서 `track_task` 로 맡긴 작업이 끝나야 내리기가 끝납니다 (그동안 씬은 목록에 남습니다) |
| `destroy` | 씬 값을 버리기 직전. 그 씬의 작업이 남았으면 원본처럼 작업이 다 끝난 뒤입니다 |

훅의 이름과 인자는 원본 vanilla.js 와 같습니다. 원본이 엔진을 받는 `load`, `initialize`, `finalize`, `unload` 만 `engine: &Engine` 을 받고, `tick(time_delta)`, `draw(graphic)`, `touch_press(view_input_position)` 같은 나머지 훅에서 엔진이 필요하면 `Engine::get_engine()` 으로 꺼냅니다.

### 노드와 컴포넌트

노드를 만들고 컴포넌트를 붙입니다. 직접 만든 컴포넌트는 `tick` 에서 자기 노드를 움직입니다. ([`examples/nodebasics.rs`](examples/nodebasics.rs))

<img src="docs/images/nodebasics.jpg" alt="nodebasics 예제: 도는 사각형 셋" width="480">

```rust
struct Spin {
	component_base: ComponentBase,
	degrees_per_second: f64,
}

impl Component for Spin {
	fn get_component_base(&self) -> &ComponentBase {
		&self.component_base
	}

	fn get_component_base_mut(&mut self) -> &mut ComponentBase {
		&mut self.component_base
	}

	fn get_component_type(&self) -> &'static str {
		"Spin"
	}

	fn tick(&mut self, context: &mut ComponentContext, time_delta: f64) {
		let transform = context.get_transform_mut();
		let local_rotation = transform.get_local_rotation();
		transform.set_local_rotation(local_rotation + self.degrees_per_second * time_delta);
	}
}

// 씬의 initialize 에서
let root_id = self.scene_base.get_root_id();
let node_tree = self.scene_base.get_node_tree_mut();
let square_id = node_tree.create_child(root_id, "square");
let square_node = &mut node_tree[square_id];
square_node.set_local_position(Vector2::create(640.0, 360.0));
square_node.set_content_size(Vector2::create(160.0, 160.0));
square_node.set_pivot(Pivot::MIDDLE_CENTER);
square_node.add_component(Paint::create_with_color("#f3e5ab"));
square_node.add_component(Spin {
	component_base: ComponentBase::new(),
	degrees_per_second: 90.0,
});
```

- `ComponentContext` 로 자기 노드와 트랜스폼, 트리 전체(다른 노드 찾기, 만들기, 지우기), 엔진(입력, 시간, 뷰, 오디오)에 접근합니다.
- 같은 노드의 다른 컴포넌트는 `context.get_node_mut().get_component_mut::<T>()` 로 찾습니다.
- 씬 코드에서 컴포넌트와 트리를 함께 수정할 때는 `node_tree.with_component_mut::<T, _>(node_id, |component, tree| ...)` 를 씁니다.
- `node_tree.destroy_node(node_id)` 는 자식 노드까지 삭제합니다. tick 이나 터치 처리 도중에 호출해도 순회가 끝난 뒤에 안전하게 삭제합니다.

컴포넌트의 `impl` 블록과 `impl Component` 블록에 `#[vanilla::reflect]` 를 붙이면 vanilla.js 의 실행 중 반사처럼 get, is, set 함수를 찾아 씁니다. UI 문서(`UIDocument`)가 등록 한 줄로 그 컴포넌트를 vanilla.js 와 같은 키로 저장하고 읽으며, 개발자 도구 인스펙터가 게터를 모두 불러 보입니다. ([`examples/devtoolsshowcase.rs`](examples/devtoolsshowcase.rs))

```rust
#[vanilla::reflect]
impl Spin {
	pub fn set_degrees_per_second(&mut self, degrees_per_second: f64) {
		self.degrees_per_second = degrees_per_second;
	}

	pub fn get_degrees_per_second(&self) -> f64 {
		self.degrees_per_second
	}
}

#[vanilla::reflect]
impl Component for Spin {
	// 위와 같다
}

// UI 문서에 등록하면 { "DegreesPerSecond": 90, ..., "type": "Spin" } 으로 저장하고 읽습니다
ui_document.register_component_type("Spin", || Spin {
	component_base: ComponentBase::new(),
	degrees_per_second: 0.0,
});
```

- `Reflect` 가 `Component` 의 상위 트레이트라 vanilla.js 처럼 모든 컴포넌트가 반사됩니다. 두 블록 가운데 어느 쪽을 빠뜨려도 컴파일 에러가 붙일 자리를 알려 줍니다. 게터가 없는 타입은 빈 블록 `#[vanilla::reflect] impl 타입 {}` 에 붙입니다.
- 게터는 인자 없는 `pub fn get_*`, `pub fn is_*` 이고, 같은 이름의 `set_*` 이 있으면 저장 속성입니다. 키는 접두어를 뗀 vanilla.js 이름(`get_line_width` → `LineWidth`)입니다.
- 저장할 수 없는 꼴의 게터(그림, 콜백 같은 것)도 컴파일 에러 없이 저장에서 빠지고 인스펙터에는 `[종류 이름]` 으로 보입니다.
- 트리를 받는 게터(`fn get_leader_name<'a>(&self, node_tree: &'a NodeTree) -> &'a str`)는 인스펙터가 트리를 넘겨 부르고, `&mut self` 게터는 인스펙터가 tick 에서, 문서는 `to_json_text_mut` 가 부릅니다. 트리와 값을 받는 세터(`fn set_slot(&mut self, node_tree: &mut NodeTree, slot: usize)`)는 문서를 읽을 때 vanilla.js 처럼 그 자리에서 부릅니다.
- 함수에 `#[reflect(skip)]`(반사에서 빼기), `#[reflect(transient)]`(인스펙터에만 보이기), `#[reflect(unsaved)]`(속성 목록에는 두고 저장에서 빼기), `#[reflect(name = "UIScale")]`(키 이름 정하기), `#[reflect(after = "getScreenRect")]`(`impl Component` 블록의 게터를 vanilla.js 클래스 몸통의 자리에 두기)를, 블록에 `#[vanilla::reflect(base = 필드)]`(품은 컴포넌트를 vanilla.js 의 상위 클래스처럼 잇기)를 붙일 수 있습니다.
- 매크로를 빠뜨리면 한쪽만 붙였을 때는 컴파일 에러가, 둘 다 빠뜨렸을 때는 UI 문서 쓰기 경고와 인스펙터의 "반사 없음" 줄이 알려 줍니다.
- `ui_document.register_editor_types()` 한 줄이 vanilla.js UI 에디터가 등록하는 종류(컴포넌트 35, `UIWindow`, `UIDialog`, `UIDropdown`, `UIToast`, `UIInputField`, `UIScrollBar` 같은 노드 종류 12)를 모두 등록해 에디터가 저장한 문서를 그대로 읽고 씁니다.

### 애셋 로딩

```rust
struct GameScene {
	scene_base: SceneBase,
	logo_asset: ImageAsset,
}

impl Scene for GameScene {
	// ...

	fn load(&mut self, engine: &Engine) {
		self.logo_asset.load(engine, "images/logo.png");
		self.scene_base.track_asset(&self.logo_asset);
	}

	fn initialize(&mut self, _engine: &Engine) {
		let root_id = self.scene_base.get_root_id();
		let logo_image = self.logo_asset.get_image();
		let node_tree = self.scene_base.get_node_tree_mut();
		if let Some(logo_image) = logo_image {
			let logo_id = node_tree.create_child(root_id, "logo");
			node_tree[logo_id].add_component(Sprite::create_with_image(logo_image));
		}
	}
}
```

vanilla.js 의 `async load(engine) { await this.logoAsset.load("images/logo.png"); }` 를 await 로 그대로 옮기면 이렇습니다. 작업은 원본 async 함수처럼 맡기는 자리에서 첫 await 까지 돌고, `with` 클로저 안에서만 씬과 엔진을 빌립니다. `load` 가 돌려준 손잡이는 애셋을 빌리지 않아 클로저 밖에서 await 합니다.

```rust
impl Scene for TitleScene {
	// ...

	fn load(&mut self, engine: &Engine) {
		let load_task = engine.spawn_scene_task(self, |mut scene_context| async move {
			// 원본: await this.logoAsset.load("images/logo.png");
			scene_context.with(|scene, engine| scene.logo_asset.load(engine, "images/logo.png")).await.ok();
			// 원본: await Wait.seconds(0.5);
			wait::seconds(0.5).await;
			scene_context.with(|scene, _engine| scene.is_intro_ready = true);
		});
		// 원본 SceneManager 가 await scene.load() 를 기다린 뒤 initialize 를 부르는 자리
		self.scene_base.track_task(&load_task);
	}
}
```

| 원본 (vanilla.js) | 바닐라엔진 |
| --- | --- |
| `await asset.load(경로)` | `scene_context.with(\|scene, engine\| scene.asset.load(engine, 경로)).await` (Image, Text, Json, Blob, Bunch, Visual, Font 의 `load_font`, Audio 의 `load_from_asset`, AssetLoader, SpriteAtlas, BuildInfo, SoundSystem 의 `load_sounds`, languagepack, uifont 모두 load 가 await 할 수 있는 손잡이를 돌려줍니다) |
| `await FbxLoader.loadFromUrl(url)`, `await Material.loadImageDescription(url)` | 돌려준 손잡이를 그대로 `.await` |
| `await Timeline.loadFromUrl(url)`, `await SkinnedModel.loadFromUrl(gl, url, renderer)` | `Timeline::load_from_url(engine, 경로).await`, `SkinnedModel::load_from_url_async(engine, 경로, &renderer).await` |
| `await Wait.seconds(1)`, `await Wait.nextFrame()` | `wait::seconds(1.0).await`, `wait::next_frame().await` |
| `await engine.readClipboardText()`, `await engine.requestFrameCapture(n)` | `engine.read_clipboard_text_async().await`, `engine.request_frame_capture_async(n).await` |
| `await sceneManager.loadScene(scene)` | `engine.load_scene_async(scene).await` (`unload_scene_async`, `unload_all_scenes_async`) |
| `this.fadeScreen(async () => { ... })` | `scene.fade_screen_async(\|scene_context\| async move { ... })` (다 어두워진 tick 에서 그 자리에서 첫 await 까지 돕니다) |
| `await model.addAnimationsFromFbxUrl(url, name)` | `scene_context.with(\|scene, engine\| scene.model.add_animations_from_fbx_url(engine, 경로, 이름, false)).await` (끝나면 클립이 더해져 있습니다) |
| `new Promise((resolve, reject) => ...)` | `let (promise, resolver) = Promise::create();` (실패는 `Promise<Result<T, E>>` 와 `resolver.reject(까닭)`) |

- 데스크탑은 `EngineConfiguration.asset_directory_paths` 폴더에서 바로 읽고, 웹은 `asset_base_url + 경로` 를 fetch 합니다. 게임 코드는 같습니다.
- 이미지(png, jpg, webp, gif 첫 장, bmp, ico, svg, avif), 텍스트, JSON, 바이너리, 폰트(ttf, otf, woff, woff2), 오디오(webm, ogg 의 Opus 와 Vorbis, mp3, wav, flac, m4a 와 aac 의 AAC)를 지원합니다. 데스크탑은 엔진이 풀고, 웹은 원본처럼 브라우저가 풉니다. 데스크탑 그림은 박힌 색 프로필(PNG 의 cICP, iCCP, gAMA 와 cHRM, JPEG 의 ICC, WebP 의 ICCP, AVIF 의 ICC 와 nclx)을 크롬처럼 sRGB 로 바꾸고(PNG, WebP, AVIF, JPEG 은 크롬 158 과 비트까지 같습니다), JPEG 은 엔진에 짠 해독기(크롬의 libjpeg-turbo 와 같은 정수 셈, 기준선, 프로그레시브, 무손실, CMYK 와 YCCK, EXIF 방향)로 풀고, 움직이는 AVIF 는 크롬처럼 첫 장을 씁니다. 데스크탑 소리는 크롬 decodeAudioData 와 같은 해석기(FLAC, MP3, PCM, Vorbis 는 크롬이 쓰는 symphonia)로 풀고 앞뒤 다듬기, 44100Hz 로 바꾸기(크로미엄 SincResampler 를 옮긴 것)까지 같게 해 길이와 표본이 크롬과 같습니다. (`tests/assets/audio` 의 27 파일을 크롬 158 의 결과와 견줍니다. HE-AAC v1, v2 와 5.1 AAC 도 풉니다)
- 여러 애셋을 함께 받을 때는 `AssetLoader` 가 동시 수만큼 요청하고 진행률과 실패 목록을 셉니다.
- 로딩에 실패한 애셋도 완료로 처리해서 씬이 멈추지 않습니다.

### 웹으로 빌드

wasm32 타깃과 [wasm-bindgen](https://github.com/rustwasm/wasm-bindgen) CLI 가 있으면 됩니다.

```bash
rustup target add wasm32-unknown-unknown
cargo build --profile wasm-release --example uigallery --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir web target/wasm32-unknown-unknown/wasm-release/examples/uigallery.wasm
```

`web/index.html`:

```html
<!doctype html>
<html>
<head><meta charset="utf-8"><style>html, body { margin: 0; overflow: hidden; background: #000; }</style></head>
<body>
<script type="module">
import init from "./uigallery.js";
init();
</script>
</body>
</html>
```

캔버스는 `EngineConfiguration.canvas_id`(기본 `mainCanvas`)로 찾고, 없으면 엔진이 만듭니다.

### 기능 플래그와 빌드 메모

- 기능 `tls`(기본 켬): 데스크탑 `WebSocketClient` 가 `wss://` 를 엽니다. (ewebsock 의 tls, rustls 와 암호 공급자 ring) `default-features = false` 로 쓰면 데스크탑은 `ws://` 만 열립니다. 웹은 브라우저 WebSocket 이라 상관없습니다.
- 맥에서 윈도우 대상 검사: ring 이 C 를 빌드해서 윈도우 C 헤더가 없는 맥에서는 `tls` 를 끄고 검사합니다.

  ```bash
  rustup target add x86_64-pc-windows-msvc
  cargo check --target x86_64-pc-windows-msvc --no-default-features
  ```

- 리눅스 대상 검사: cpal 의 alsa-sys 와 gilrs 의 libudev-sys 가 pkg-config 를 부릅니다. 맥에서는 빈 플래그를 내는 pkg-config 를 `PKG_CONFIG` 로 주고 `PKG_CONFIG_ALLOW_CROSS=1` 로 검사합니다.
- 데스크탑 AVIF 는 [rav1d](https://crates.io/crates/rav1d) 로 풉니다. rav1d 는 opt-level 0 이면 느려서(1600 x 1200 한 장이 dev 빌드 2.9 초, rav1d 만 opt-level 3 이면 0.9 초) 게임의 `Cargo.toml` 에 아래를 두기를 권합니다.

  ```toml
  [profile.dev.package.rav1d]
  opt-level = 3
  ```

### 검증용 화면 저장

데스크탑은 환경 변수, 웹은 주소 쿼리로 정한 프레임을 PNG 로 저장합니다. (게임 코드에서는 `engine.request_frame_capture`, 작업 안에서는 `engine.request_frame_capture_async(번호).await`)

| 데스크탑 | 웹 | 하는 일 |
| --- | --- | --- |
| `VANILLA_CAPTURE_PATH` | `captureName` | 저장 경로. `{frame}` 은 프레임 번호로 바뀝니다. 데스크탑은 이 변수가 있으면 찍기 모드이고, 웹은 파일 이름(기본 `capture_{frame}.png`)으로 내려받습니다 |
| `VANILLA_CAPTURE_FRAMES` | `capture=120,240` | 저장할 프레임 번호, 쉼표로 여럿 (기본 120). 웹은 `capture` 가 있으면 찍기 모드입니다 |
| `VANILLA_CAPTURE_EXIT=1` | `captureExit=1` | 마지막 저장 뒤 끝냅니다 |
| `VANILLA_CAPTURE_SHOW_WINDOW=1` | | 찍기 모드의 데스크탑 창은 기본으로 숨기고 돕니다. 창을 보려면 켭니다 |

```bash
VANILLA_CAPTURE_PATH=shots/uigallery_{frame}.png VANILLA_CAPTURE_FRAMES=60 VANILLA_CAPTURE_EXIT=1 cargo run --example uigallery
```

## 예제

| 예제 | 내용 |
| --- | --- |
| `quickstart` | 빠른 시작과 같은 코드 |
| `nodebasics` | 노드, Paint, Text, 직접 만든 컴포넌트 |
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
| `toonview` | 노드 사각형 안 툰(ToonView3D), Camera3D 로 3D 점 위에 얹은 2D, 비치는 것 정렬, 툰 색 보정 |
| `toonshading` | VRM 1.0 캐릭터 셀 셰이딩(MToon 꼴 램프, 얼굴 구면 노멀, 앞머리 그림자와 비침, 림 라이트, 블룸, FXAA), 표정 단추, Quaternius 동작을 VRM 뼈에 옮기기, 노드 제약, 궤도 카메라 (원본 examples/toonshading) |
| `toonfx` | 툰 화면 공간 바깥선과 GPU 효과(터짐, 연기 기둥, 흐르는 자국, 빔, 번개, 리본, 빛 점) |
| `toonpost` | 툰 HDR 마무리 세 판(기본, 멀티샘플 4 와 다단 블룸, LDR 길의 밝기와 밝힌 자리), 새 자국 꼴과 발밑 그늘 |
| `toonmaterial` | 툰 머티리얼 셰이더 조각, 바탕색 텍스처와 데칼, 점광과 정반사와 림, 반 램버트 띠, 더하기 홀로그램, 평면 거울, 영구 인스턴스 버퍼 |
| `toonstyle` | 툰 셰이딩과 바깥선 견주기: 그늘 셋, 그림자, 점광과 스포트라이트, 단단한 하이라이트, 림, 매트캡, 화면 공간 바깥선(반 크기 선의 판 TOON_STYLE_SCALE, 모형마다의 꼴 TOON_STYLE_TOGGLES), 껍데기 바깥선(TOON_STYLE_SHELL) |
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

```bash
cargo run --example uigallery
cargo run --release --example modelviewer
```

`modelviewer`, `ancientmountain`, `oldface`, `toonshowcase`, `toonshading`, `timelineshowcase`, `loadingshowcase`, `scenedocument` 는 vanilla.js 의 예제 애셋을 씁니다. vanilla.js 저장소를 이 저장소 옆에 받아 두면 됩니다. (`Github/vanilla.js`, `Github/vanilla-engine`)

## 기술 노트

러스트로 게임 엔진을 만들 때 부딪히는 문제를 바닐라엔진은 이렇게 풀었습니다. 자세한 구조는 [ARCHITECTURE.md](ARCHITECTURE.md) 에 있습니다.

**제너레이셔널 핸들 기반 노드 트리.** 씬의 `NodeTree` 가 모든 노드를 [slotmap](https://crates.io/crates/slotmap) 하나에 담고, 부모와 자식을 `NodeId`(슬롯 인덱스 + 세대 번호)로 연결합니다. 노드를 지운 뒤 같은 슬롯이 재사용되어도 세대 번호가 달라서 예전 핸들은 `None` 을 반환합니다. 순회 도중의 삭제는 비활성으로 표시해 두었다가 순회가 끝난 뒤에 처리합니다.

**컴포넌트가 자기 노드와 트리에 동시에 접근하는 방법.** 컴포넌트의 `tick` 을 호출할 때는 그 컴포넌트 하나만 노드에서 잠시 꺼내고 플레이스홀더로 바꿔 둡니다. 그래서 컴포넌트는 `&mut self` 를 가진 채로 자기 노드, 트리 전체, 같은 노드의 형제 컴포넌트, 엔진에 빌림 충돌 없이 접근할 수 있습니다.

**하나의 경로로 모이는 2D 렌더링.** 스프라이트, 도형, 텍스트, 파티클이 모두 `Graphic.draw_vertices` 하나를 거칩니다. 버텍스를 CPU 에서 변환해 모아 두었다가 같은 텍스처가 이어지는 동안 드로우 콜 한 번으로 그리고, 블렌드 모드가 바뀌거나 클리핑이 걸릴 때, 프레임이 끝날 때 플러시합니다. 정점마다 색과 틴트를 싣는 배치 셰이더라서 색이나 틴트가 다른 그리기도 같은 배치에 들어갑니다. 벤치 장면에서 배칭을 켠 화면과 끈 화면을 비교하면 픽셀까지 같습니다. 블렌드 모드는 Canvas2D 합성 26 가지를 모두 그립니다. overlay, soft-light, hue 같은 13 가지와 렌더 타겟에 그리는 multiply 는 그릴 영역 아래를 떠 와 W3C Compositing and Blending 공식대로 셰이더로 섞습니다. (이 모드에서는 배칭하지 않습니다)

**컬링과 업데이트 생략.** 영역 안에만 그리는 컴포넌트(Paint, Sprite, Mask)와 글(Text, UILabel, ShadowText), 그림자 그림(ShadowImage)만 붙은 노드는 화면 밖이면 그리지 않습니다. 글은 정렬, 넘침, 줄바꿈 결과로 실제로 그리는 사각형을 셈해 판정합니다. 그리기만 하는 컴포넌트만 붙은 노드는 업데이트에서 아예 건너뜁니다.

**프레임 루프 안의 async/await.** 엔진이 스레드 하나짜리 실행기를 품습니다. `spawn_task`, `spawn_scene_task` 는 받은 `&mut` 엔진과 씬으로 그 자리에서 첫 await 까지 폴링하고(원본 async 함수를 부를 때처럼), 남은 퓨처는 매 프레임 시간과 입력을 갱신한 뒤 씬의 `tick` 앞에서, 원본 마이크로태스크 줄처럼 깨운 차례대로 줄이 빌 때까지 폴링합니다. (한 작업이 Promise 를 풀면 기다리던 작업이 같은 프레임에 이어 가고, 스스로를 깨운 퓨처는 다음 프레임에 다시 봅니다) 씬을 내려도 그 씬의 작업은 원본의 Promise 사슬처럼 이어 돌고, 엔진은 작업이 끝날 때까지 씬 값을 살려 둡니다. 깨우기는 `std::task::Wake` 로 만든 Waker 가 작업 번호를 줄(`Arc` 와 `Mutex`)에 넣는 꼴입니다. 퓨처는 `&mut` 를 await 너머로 쥘 수 없으므로, 작업은 컨텍스트의 `with(|scene, engine| ...)` 클로저 안에서만 씬과 엔진을 빌립니다. 폴링하는 동안만 스레드 지역 칸에 둔 포인터를 `with` 가 꺼내 쓰고 되돌리므로 두 번째 `&mut` 가 생기는 길이 없고, 클로저 인자의 수명이 클로저마다 새로 매겨져 참조가 밖으로 새지 않습니다. 퓨처는 `Send` 가 아니어도 되고, 웹 Promise 는 wasm-bindgen-futures 의 `JsFuture` 가 깨웁니다. await 없이 손잡이를 `track_asset` 으로 맡기는 꼴도 그대로 되어, 데스크탑은 파일을 바로 읽고 웹은 fetch 가 끝나는 프레임까지 `draw_on_load` 로 로딩 화면을 그립니다. 다 읽힌 뒤에는 원본처럼 0.3초 더 로딩 화면을 보이고 `initialize` 를 부릅니다.

**텍스트 렌더링.** 문자열 하나를 텍스처 한 장으로 베이크하고, 최근에 쓴 512 개를 LRU 캐시에 둡니다. 데스크탑은 [rustybuzz](https://crates.io/crates/rustybuzz) 로 글자 모양을 짓고(양방향 정렬, 아랍어 글자 잇기, 합자, 커닝) [fontdue](https://crates.io/crates/fontdue) 로, 가변 글꼴은 [skrifa](https://crates.io/crates/skrifa) 윤곽으로 래스터라이즈합니다. 맥은 크롬처럼 CoreText 로 칠하고, 크롬 Canvas2D 와 같은 글꼴 부드럽게, 감마 전보정, 1/4 픽셀 서브픽셀 자리를 써서 글자 픽셀이 크롬과 같습니다. 기본 글꼴은 원본의 시스템 글꼴 목록을 운영체제 글꼴에서 찾아 잇고, 글꼴에 없는 글자는 운영체제가 고른 대체 글꼴(맥 CoreText, 윈도우 DirectWrite, 리눅스 fontconfig)로 그립니다. 일반 이름(serif, monospace 같은 것)의 기본 글꼴, 폰트 문자열의 CSS 단위와 `calc()`, 맥 시스템 UI 글꼴의 광학 크기와 자간, 가짜 기울임과 굵게까지 크롬 Canvas2D 와 맞췄습니다. 웹은 원본처럼 브라우저 Canvas2D 로 굽고, 받은 글꼴(WOFF, WOFF2 포함)은 FontFace 로 올립니다. 밑줄, 취소선, 낱말 단위와 글자 단위 줄바꿈(공백 없는 한중일과 태국어는 사전으로 낱말을 나눕니다)을 지원하고, 도트 폰트용으로 글자 안티앨리어싱을 끌 수 있습니다(`set_text_antialias_enabled`). 색 이모지는 글꼴의 색 글리프(sbix, CBDT, COLR v0/v1)를 직접 그려 브라우저처럼 제 색으로 나옵니다.

**GL 컨텍스트 하나에 2D 와 3D.** 씬의 `pre_draw` 에서 그림자, 3D 장면, 블룸 패스를 그리고 `graphic.restore_render_state()` 로 2D 상태를 되살린 뒤 UI 를 그립니다. 2D 그리기 사이에 끼우는 3D 는 `graphic.run_external_pass` 로 감싸고, `ToonView3D` 는 이 길로 노드 사각형 안에 툰 3D 를 그립니다. 화면 효과는 화면(또는 영역)을 텍스처로 캡처해 풀스크린 패스를 체인으로 연결합니다.

**웹에서도 제대로 되는 한글 입력.** 웹에서는 입력 필드마다 숨겨진 DOM `<input>` 을 두고 IME 조합 이벤트를 받아 캔버스에 그립니다. iOS 처럼 사용자 입력 안에서만 키보드가 뜨는 브라우저를 위해 터치 핸들러 안에서 포커스를 줍니다. 데스크탑은 winit 의 IME 이벤트를 쓰고, 브라우저 DOM 입력 칸이 해 주던 되돌리기(블링크와 같은 묶음)와 직접 누르는 칸의 크롬 편집 칸 메뉴(크로미엄 번역 82 로케일, 같은 차례와 단축키 글), 손가락 길게 누르기의 낱말 고르기와 터치 손잡이, 빠른 메뉴를 엔진이 합니다. `UIInputField::set_multiline` 은 크롬 textarea 같은 여러 줄 입력입니다. (블링크의 줄 이동, page 이동, 유니코드 줄 나누기)

**브라우저가 해 주던 것을 데스크탑에서도.** 원본은 크롬 위에서 돌아 브라우저 기능을 그대로 씁니다. 러스트 웹판은 같은 브라우저 기능을 쓰고, 데스크탑은 엔진이 같은 API 로 같은 일을 합니다. 게임이 그리는 2D 캔버스는 `Canvas2D`(데스크탑은 크롬 Skia 의 CPU 래스터라이저를 옮긴 [tiny-skia](https://crates.io/crates/tiny-skia)), `window.prompt`, `confirm`, `alert` 는 `Engine::prompt`, `confirm`, `alert`(데스크탑은 엔진이 그린 크롬 탭 모달 같은 창, await 꼴도 있습니다), html lang 과 meta 는 `Document`, 도구 창의 DOM 분할 패널은 엔진 노드 `Pane`(원본 도구가 쓰는 flex 배치와 overflow 스크롤, textarea 는 여러 줄 입력 필드) 입니다. `Canvas2D` 의 원호와 둥근 사각형은 크롬처럼 스키아 원뿔 곡선입니다. `LocalStorage` 와 `PersistedStore` 는 원본이 저장한 JS 글의 짝 없는 서로게이트를 원래 단위 그대로 지킵니다.

**컴파일 때 짓는 반사(리플렉션).** vanilla.js 는 실행 중에 객체의 프로토타입을 훑어 get, is, set 함수를 찾아 UI 문서 저장과 인스펙터에 씁니다. 러스트에는 실행 중 반사가 없어, 언리얼의 UHT 나 Qt 의 moc 처럼 컴파일 때 코드를 짓습니다. 절차 매크로 `#[vanilla::reflect]` 가 impl 블록의 함수 목록과 그 함수를 부르는 코드를 만들고, 값으로 바꿀 수 없는 꼴의 게터는 자동 참조 특수화(autoref specialization)로 골라내 건너뜁니다. 저장 결과는 vanilla.js 가 쓰는 JSON 과 키, 차례, 값까지 같습니다.

**플랫폼 레이어 분리.** 창, GL, 입력, 메인 루프, 파일 읽기, 오디오는 `platform/desktop` 과 `platform/web` 에만 있고, 엔진 코어는 플랫폼에 의존하지 않습니다. 새 플랫폼은 이 레이어에 모듈을 추가하면 됩니다.

## 성능

둥근 사각형 적과 사각형 탄환이 노드 하나씩으로 움직이는 벤치 장면의 결과입니다. 적 하나, 탄환 하나가 모두 노드 하나와 Paint 컴포넌트 하나입니다. (데스크탑 네이티브, RTX 2070 SUPER, 수직 동기 끔)

(0.3.2 무렵 값, 0.4.0 에서 다시 잼)

| 적 수 | 배칭 끔 | 배칭 켬 | 드로우 콜 (배칭 전 → 켬) |
| --- | --- | --- | --- |
| 4,000 | 125.5 fps | **153.1 fps** | 4,165 → 15 |
| 8,000 | 59.8 fps | **86.6 fps** | 8,097 → 23 |
| 16,000 | 26.2 fps | **36.8 fps** | 16,015 → 40 |
| 32,000 | 10.4 fps | **15.5 fps** | 32,008 → 73 |

웹(wasm, 크롬, 배칭 켬)에서는 적 1만 6천 마리 장면이 배칭 전 24.5 fps 에서 40.4 fps 가 되었습니다.

## 외부 의존성

엔진이 직접 쓰는 크레이트입니다. (반사 매크로 크레이트 `macros/` 가 쓰는 것 포함) 버전은 `Cargo.lock` 기준이고, 라이선스는 각 크레이트의 `Cargo.toml` 에 적힌 것입니다. 직접 의존성은 symphonia 를 빼고 모두 MIT, Apache-2.0, Zlib, BSD, ISC, Unicode-3.0 같은 허용적 라이선스입니다. (self_cell 은 Apache-2.0 과 GPL-2.0 가운데 하나를 고르는 이중 라이선스입니다) 데스크탑 소리 해석의 symphonia 는 파일 단위 약한 카피레프트인 MPL-2.0 입니다. 원본이 쓰는 크롬도 decodeAudioData 의 FLAC, MP3, PCM, Vorbis 를 같은 symphonia 0.6 으로 풀어 MPL-2.0 그대로 싣고, 엔진은 크롬과 같은 해석기를 쓰려고 이것을 골랐습니다.

**데스크탑, 웹 공통**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [glow](https://crates.io/crates/glow) | 0.18.0 | `core/graphic.rs`, `graphics3d/`, `effect/` | OpenGL 3.3 과 WebGL2 를 같은 API 로 감싼 GL 바인딩. 모든 렌더링이 이 위에서 돕니다 | MIT / Apache-2.0 / Zlib |
| [fontdue](https://crates.io/crates/fontdue) | 0.9.5 | `core/textshaping.rs`, `core/textstringtexturecache.rs` | 데스크탑 글리프 래스터라이즈. (맥은 크롬처럼 CoreText 가, 웹은 브라우저 Canvas2D 가 굽습니다) | MIT / Apache-2.0 / Zlib |
| [skrifa](https://crates.io/crates/skrifa) | 0.50.0 | `core/textshaping.rs` | 가변 글꼴의 축 값을 건 글리프 윤곽. fontdue 와 ttf-parser 가 그리지 못하는 맥 SFNS 같은 글꼴을 그립니다 (크롬도 skrifa 를 씁니다) | MIT / Apache-2.0 |
| [self_cell](https://crates.io/crates/self_cell) | 1.3.0 | `core/textshaping.rs` | 글꼴 바이트와 그 바이트를 빌리는 rustybuzz 얼굴을 한 값에 들어, 글꼴을 내리면 바이트도 돌려줍니다 | Apache-2.0 / GPL-2.0 |
| [wuff](https://crates.io/crates/wuff) | 0.2.10 | `core/textstringtexturecache.rs` | WOFF, WOFF2 웹 폰트 디코딩 | MIT |
| [rustybuzz](https://crates.io/crates/rustybuzz) | 0.20.1 | `core/textshaping.rs`, `core/colorglyph.rs` | 글자 모양 짓기(HarfBuzz 를 옮긴 것). 아랍어 글자 잇기, 합자, 커닝, 결합 부호 자리를 브라우저처럼 잡습니다. 크롬처럼 16.16 배율에서 자리를 셈하려고 배율과 축 값 정규화를 더한 판을 저장소의 `third_party/rustybuzz` 에 두고, 그 판이 쓰는 ttf-parser 0.25.1 도 짝 커닝 장치 표를 바로잡아 `third_party/ttf-parser` 에 둡니다(MIT, ttf-parser 는 MIT / Apache-2.0). 다시 내보내는 ttf-parser 로 색 글리프 표(sbix, CBDT, COLR)를 읽습니다 | MIT |
| [unicode-bidi](https://crates.io/crates/unicode-bidi) | 0.3.18 | `core/textshaping.rs` | 양방향 정렬(UAX #9). 오른쪽에서 왼쪽 글과 섞인 글의 그리는 차례 | MIT / Apache-2.0 |
| [unicode-properties](https://crates.io/crates/unicode-properties) | 0.1.5 | `core/textshaping.rs` | 이모지 성질(UTS #51 Emoji_Presentation)과 일반 범주. 글자 묶음을 색 이모지 글꼴로 그릴지 가리고, 크롬 캔버스처럼 낱말마다 모양 지을 때 결합 부호를 앞 글자에 붙입니다 | MIT / Apache-2.0, Unicode-3.0 |
| [unicode-script](https://crates.io/crates/unicode-script) | 0.5.9 | `core/textshaping.rs` | 글자의 문자(Script). 크롬 캔버스처럼 낱말을 나눌 때 씁니다 | MIT / Apache-2.0 |
| [unicode-segmentation](https://crates.io/crates/unicode-segmentation) | 1.13.3 | `core/component/text.rs`, `core/textshaping.rs`, `misc/typewriter.rs`, `misc/dynamicfont.rs` | 글자 묶음 나누기(UAX #29). 줄바꿈과 표시 글자 수가 받침, 결합 부호, 이모지 묶음을 쪼개지 않습니다 | MIT / Apache-2.0 |
| [image](https://crates.io/crates/image) | 0.25.10 | `core/image.rs`, `graphics3d/material.rs`, `graphics3d/toon/glbmeshreader.rs`, `core/colorglyph.rs`, 창 아이콘, 화면 저장 | png, webp, gif, bmp, ico 디코딩과 PNG 저장 (이 다섯 형식만 켭니다. JPEG 은 엔진 해독기 `core/jpegimage.rs`). 색 이모지 글꼴(sbix, CBDT)의 PNG 글리프도 풉니다 | MIT / Apache-2.0 |
| [png](https://crates.io/crates/png) | 0.18.1 | `core/colorprofile.rs` | PNG 의 색 청크(cICP, iCCP, sRGB, gAMA, cHRM) 읽기. image 가 이미 쓰는 같은 판이고, 크롬의 스키아 SkPngRustCodec 도 같은 png 0.18 로 읽습니다 | MIT / Apache-2.0 |
| [slotmap](https://crates.io/crates/slotmap) | 1.1.1 | `core/node/nodetree.rs` | 노드 저장소. 제너레이셔널 핸들 `NodeId` 를 만듭니다 | Zlib |
| [serde_json](https://crates.io/crates/serde_json) | 1.0.154 | JSON 애셋, 타임라인, 애니메이터, 파티클 설정, 다국어, 로컬 저장소, 애니메이션 클립, 아틀라스, 웹소켓 메시지, UI 문서(씬 파일) | JSON 파싱과 저장. 객체 키는 적힌 차례를 지킵니다 (preserve_order) | MIT / Apache-2.0 |
| [flate2](https://crates.io/crates/flate2) | 1.1.11 | `graphics3d/fbxloader.rs` | FBX 의 압축 배열(zlib) 해제. 순수 러스트 백엔드라 wasm 에서도 돕니다 | MIT / Apache-2.0 |
| [web-time](https://crates.io/crates/web-time) | 1.1.0 | `core/engine.rs`, `base/math.rs` 외 | 프레임 시계와 난수 시드. 데스크탑은 `std::time`, 웹은 `performance.now()` 를 같은 API 로 씁니다 | MIT / Apache-2.0 |
| [ewebsock](https://crates.io/crates/ewebsock) | 0.8.0 | `web/websocketclient.rs` | 웹소켓. 데스크탑은 tungstenite(`tls` 기능이면 rustls 로 wss), 웹은 브라우저 WebSocket 을 씁니다 | MIT / Apache-2.0 |

**반사 매크로 (`macros/`, 컴파일할 때만 돌고 게임 실행 파일에는 들지 않습니다)**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [syn](https://crates.io/crates/syn) | 2.0.119 | `macros/src/lib.rs` | `#[reflect]` 를 붙인 impl 블록과 함수 꼴을 읽습니다 (full, visit, visit-mut 기능) | MIT / Apache-2.0 |
| [quote](https://crates.io/crates/quote) | 1.0.47 | `macros/src/lib.rs` | 반사 구현 코드를 씁니다 | MIT / Apache-2.0 |
| [proc-macro2](https://crates.io/crates/proc-macro2) | 1.0.107 | `macros/src/lib.rs` | syn 과 quote 가 쓰는 토큰 흐름 | MIT / Apache-2.0 |

**데스크탑만**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [winit](https://crates.io/crates/winit) | 0.30.13 | `platform/desktop.rs` | 창, 키보드, 마우스, 터치, IME 이벤트와 이벤트 루프 | Apache-2.0 |
| [glutin](https://crates.io/crates/glutin), [glutin-winit](https://crates.io/crates/glutin-winit) | 0.32.3, 0.5.0 | `platform/desktop.rs` | OpenGL 3.3 코어 컨텍스트 생성 (깊이 24, 스텐실 8) | Apache-2.0, MIT |
| [raw-window-handle](https://crates.io/crates/raw-window-handle) | 0.6.2 | `platform/desktop.rs`, `platform/desktop/windowsplatform.rs` | winit 창을 glutin 과 윈도우 창 서브클래싱에 넘깁니다 | MIT / Apache-2.0 / Zlib |
| [gilrs](https://crates.io/crates/gilrs) | 0.11.2 | `core/gamepadmanager.rs` | 게임패드 입력과 진동(리눅스, 윈도우). OS 입력을 W3C Standard Gamepad 꼴로 바꿉니다. 웹은 원본처럼 `navigator.getGamepads()` 를 직접 읽습니다 | MIT / Apache-2.0 |
| [cpal](https://crates.io/crates/cpal) | 0.18.2 | `platform/audio/desktop.rs` | 기본 출력 장치. 그 위의 믹서(소스, GainNode, StereoPannerNode, 버스, 비프의 OscillatorNode)는 엔진이 크롬 WebAudio 와 같은 셈으로 짓습니다 (`platform/audio/mixer.rs`, `oscillator.rs`). 소리 스레드 우선순위는 realtime 기능(audio_thread_priority, MPL-2.0) 대신 엔진이 크롬처럼 운영체제 API 로 겁니다 (`platform/audio/threadpriority.rs`) | Apache-2.0 |
| [rustfft](https://crates.io/crates/rustfft) | 6.4.1 | `platform/audio/hrtf/fftframe.rs` | 공간 소리 PannerNode 의 HRTF 합성곱과 커널 보간의 FFT. 크롬 158 의 FFTFrame 도 같은 판을 같은 기능(avx, sse, neon)으로 불러 값이 같습니다. symphonia 가 이미 받던 판이라 더 받는 크레이트가 없습니다 | MIT / Apache-2.0 |
| [symphonia](https://crates.io/crates/symphonia) | 0.6.1 | `platform/audio/decode/` | 소리 해석. 크롬 decodeAudioData 와 같은 해석기로 FLAC, MP3, PCM, Vorbis 를 풀고(크롬이 켜는 기능과 같게), AAC 와 컨테이너(wav, ogg, mkv(webm), isomp4(m4a), flac, mp3, adts)도 풉니다 | MPL-2.0 |
| [oxideav-aac](https://github.com/OxideAV/oxideav-aac) | 0.1.7 (저장소 eac68f3) | `platform/audio/decode/aac.rs` | HE-AAC(SBR, PS)와 3 채널 이상 AAC 해석. ISO/IEC 14496-3 명세로 짠 순수 러스트 해석기로, symphonia 의 AAC 가 받지 않는 것을 크롬처럼 풉니다. 정수로 반올림하기 전 실수 출력이 아직 crates.io 판에 없어 저장소 커밋으로 묶습니다 (oxideav-core 0.1.43 을 함께 받습니다) | MIT |
| [opus-pure](https://crates.io/crates/opus-pure) | 0.2.5 | `platform/audio/decode/opus.rs` | Opus 해석. libopus 를 러스트로 옮긴 것으로 symphonia 코덱 등록표에 엔진 해석기로 넣습니다 (크롬은 libopus 로 풉니다). C 빌드가 없어 맥에서 윈도우 대상 검사가 됩니다 | BSD-3-Clause |
| [resvg](https://crates.io/crates/resvg) | 0.50.0 | `core/image.rs`, `animation/timeline.rs` | SVG 그림을 usvg 로 읽고 tiny-skia 로 그립니다 | MIT / Apache-2.0 |
| [tiny-skia](https://crates.io/crates/tiny-skia) | 0.12.0 | `core/canvas2d/desktop_canvas.rs` | 데스크탑 Canvas2D 의 경로, 선, 그라데이션, 패턴, 자르기, 합치기를 칠합니다. 크롬이 쓰는 Skia 의 CPU 래스터라이저를 옮긴 것이고 resvg 가 쓰는 같은 판이라 더 받는 크레이트가 없습니다 | BSD-3-Clause |
| [rav1d](https://crates.io/crates/rav1d) | 1.1.0 | `core/avifimage.rs` | AVIF 의 AV1 해석(dav1d 를 러스트로 옮긴 것). asm 을 꺼 nasm 이나 C 컴파일러 없이 빌드합니다. HEIF 상자는 엔진이 읽습니다 | BSD-2-Clause |
| [icu_segmenter](https://crates.io/crates/icu_segmenter), [icu_provider](https://crates.io/crates/icu_provider), [icu_collections](https://crates.io/crates/icu_collections) | 2.4.0 | `core/component/text.rs` | 낱말 나누기. 공백 없이 쓰는 한중일과 태국어 같은 동남아 글자를 사전으로 나누고, 한중일은 사전(cjdict)의 낱말 값으로 크롬 ICU4C 처럼 값의 합이 가장 작은 나누기를 고릅니다. 웹은 원본처럼 브라우저 Intl.Segmenter 를 씁니다 | Unicode-3.0 |
| [unicode-normalization](https://crates.io/crates/unicode-normalization) | 0.1.26 | `core/component/text.rs` | 한중일 사전을 찾기 전에 NFKC 로 바꿉니다 (ICU4C CjkBreakEngine 과 같게) | MIT / Apache-2.0, Unicode-3.0 |
| [arboard](https://crates.io/crates/arboard) | 3.7.0 | `platform/desktop/textinput.rs` | 시스템 클립보드. 입력 필드의 복사, 잘라내기, 붙여넣기 | MIT / Apache-2.0 |
| [sys-locale](https://crates.io/crates/sys-locale) | 0.3.2 | `misc/localization.rs` | 시스템 선호 언어 목록 (원본 navigator.languages 자리) | MIT / Apache-2.0 |
| [rustls](https://crates.io/crates/rustls) | 0.23.46 | `web/websocketclient.rs` | `tls` 기능일 때만. ewebsock 의 wss 에 쓰는 TLS 의 암호 공급자를 ring 0.17.14 로 정합니다 | MIT / Apache-2.0 / ISC (ring 은 Apache-2.0 과 ISC) |

**윈도우만**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [windows-sys](https://crates.io/crates/windows-sys) | 0.52.0 | `platform/desktop/windowsplatform.rs`, `platform/desktop/systemfont.rs`, `platform/desktop/windowsinputpane.rs`, `platform/desktop.rs`, `platform/audio/threadpriority.rs` | 잠자기에서 깸(WM_POWERBROADCAST)을 받는 창 서브클래싱, 크롬처럼 소리 스레드를 올리는 SetThreadPriority 와 MMCSS(AvSetMmThreadCharacteristicsW "Pro Audio"), 주된 손이 손가락인지, system-ui 의 메뉴 글꼴과 ClearType 켜짐, 대체 글꼴을 고를 사용자 기본 언어, 터치 키보드 스레드의 메시지 큐, 개발자 도구의 힙 사용량(HeapSummary), 크롬처럼 SendInput 으로 윈도우 키 + '.' 을 보내 이모티콘 창 띄우기. 켜는 기능은 Win32_Foundation, Win32_Devices_Display, Win32_Globalization, Win32_Graphics_Gdi, Win32_System_Memory, Win32_System_Power, Win32_System_Threading, Win32_UI_Input_KeyboardAndMouse, Win32_UI_Shell, Win32_UI_WindowsAndMessaging 뿐입니다 | MIT / Apache-2.0 |
| [windows](https://crates.io/crates/windows), [windows-core](https://crates.io/crates/windows-core) | 0.62.2 | `platform/desktop/systemfont.rs`, `platform/desktop/windowsinputpane.rs` | DirectWrite 로 글꼴 이름의 파일을 찾고, 글꼴에 없는 글자의 대체 글꼴을 IDWriteFontFallback 으로 고릅니다. 크롬 윈도우처럼 창에 묶은 WinRT InputPane 으로 터치 키보드를 띄우고 내리며 가린 영역을 받습니다 (cpal, gilrs 가 쓰는 같은 판) | MIT / Apache-2.0 |

**macOS 만**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [objc2-core-text](https://crates.io/crates/objc2-core-text), [objc2-core-foundation](https://crates.io/crates/objc2-core-foundation) | 0.3.2, 0.3.2 | `platform/desktop/systemfont.rs`, `platform/desktop/coretextglyph.rs` | CoreText 로 글꼴 이름과 시스템 UI 글꼴의 파일을 찾고, 글꼴에 없는 글자의 대체 글꼴을 CTFontCreateForString 으로 고릅니다 | Zlib / Apache-2.0 / MIT |
| [objc2-core-graphics](https://crates.io/crates/objc2-core-graphics) | 0.3.2 | `platform/desktop/coretextglyph.rs` | 색 이모지와 열린 해석기가 없는 글꼴(PingFang 의 hvgl)의 글리프를 CoreText 로 그립니다 | Zlib / Apache-2.0 / MIT |
| [objc2-game-controller](https://crates.io/crates/objc2-game-controller), [objc2-core-haptics](https://crates.io/crates/objc2-core-haptics) | 0.3.2, 0.3.2 | `platform/desktop/gamepadhaptics.rs` | 게임패드 진동. gilrs 가 맥에서 진동을 대지 않아 GameController 의 컨트롤러 햅틱으로 CoreHaptics 엔진을 지어 떱니다 (쓰는 기능만 켭니다) | Zlib / Apache-2.0 / MIT |
| [objc2](https://crates.io/crates/objc2), [objc2-foundation](https://crates.io/crates/objc2-foundation), [block2](https://crates.io/crates/block2) | 0.6.5, 0.3.2, 0.6.2 | `platform/desktop/gamepadhaptics.rs`, `platform/desktop/emojipanel.rs` | 오브젝티브 C 메시지, NSArray 같은 기본 타입, 햅틱 엔진의 멈춤과 리셋 처리기(블록), 크롬처럼 NSApp 의 orderFrontCharacterPalette 로 문자 팔레트 띄우기 | MIT |

**리눅스와 그 밖의 유닉스만**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [yeslogic-fontconfig-sys](https://crates.io/crates/yeslogic-fontconfig-sys) | 6.0.1 | `platform/desktop/systemfont.rs` | fontconfig 로 글꼴 이름과 대체 글꼴을 고릅니다. 라이브러리는 빌드할 때 잇지 않고 실행할 때 엽니다 (dlopen) | MIT |
| [x11-dl](https://crates.io/crates/x11-dl), [wayland-client](https://crates.io/crates/wayland-client) | 2.21.0, 0.31.15 | `platform/desktop/linuxplatform.rs`, `platform/desktop/waylandframecallback.rs` | 주된 손이 손가락인지 화면 서버의 입력 장치로 읽습니다 (X11 XInput, 웨이랜드 wl_seat). 웨이랜드 창의 가려짐과 수직 동기는 winit 의 wl_display 에 손님으로 붙어 wl_surface.frame 콜백으로 봅니다 (libwayland 를 쓰는 system 백엔드). glutin, winit 이 쓰는 같은 판입니다 | MIT |

**웹(wasm)만**

| 크레이트 | 버전 | 쓰는 곳 | 하는 일 | 라이선스 |
| --- | --- | --- | --- | --- |
| [wasm-bindgen](https://crates.io/crates/wasm-bindgen), [js-sys](https://crates.io/crates/js-sys) | 0.2.130, 0.3.107 | `platform/web.rs` 외 | 러스트와 자바스크립트 연결 | MIT / Apache-2.0 |
| [web-sys](https://crates.io/crates/web-sys) | 0.3.107 | `platform/web.rs`, `platform/web/`, `platform/audio/web.rs`, `platform/document.rs`, `core/canvas2d/web_canvas.rs`, `web/pane/dompane.rs`, 입력 필드, 로컬 저장소 | 캔버스, WebGL2, DOM 이벤트, WebAudio, fetch, localStorage, Canvas2D 글자 굽기와 Canvas2D(Path2D, CanvasGradient, CanvasPattern), html lang 과 meta, window.alert, confirm, prompt, HTMLImageElement 그림 풀기 | MIT / Apache-2.0 |
| [wasm-bindgen-futures](https://crates.io/crates/wasm-bindgen-futures) | 0.4.80 | `platform/web.rs`, `platform/audio/web.rs` | fetch, 오디오 디코딩, 그림 풀기, 클립보드 같은 브라우저 Promise 를 러스트 퓨처(`JsFuture`)로 바꿔 기다립니다. 게임 코드의 async 작업은 이 크레이트가 아니라 엔진의 실행기(`core/task.rs`)가 돌립니다 | MIT / Apache-2.0 |

## 진행 상황

- 버전 0.3.2. 버전 번호는 vanilla.js 0.3.2 에서 이어 받았습니다.
- vanilla.js 의 원본 200 파일 가운데 182 파일을 옮겼습니다. (같은 이름 176, 다른 파일에 합친 것 6) 18 파일은 빈 파일, 죽은 코드, 러스트 표준이 맡는 것(컬렉션, 객체 모델 도우미)이라 일부러 옮기지 않았습니다. 목록과 까닭은 [ARCHITECTURE.md](ARCHITECTURE.md) 9장에 있습니다.
- `vanilla::experimental` 은 0.4.0 뒤 기능의 초안 자리입니다. (vanilla.js 의 `Experimental` 이름 공간과 같은 자리, API 가 바뀔 수 있습니다) 다 자란 기능은 제자리 모듈로 옮겨 바로 내보냅니다. 지금 초안은 2D 물리, 타일맵, 2D 뼈대, 공간 소리, 세이브, 공간 분할(spatial) 여섯입니다.
- 두 엔진은 기능 차이를 두지 않습니다. 언어나 플랫폼 때문에 정말 맞출 수 없는 것과 러스트에 맞게 정한 꼴은 [ARCHITECTURE.md](ARCHITECTURE.md) 10장에 모았습니다.
- macOS(애플 실리콘) 데스크탑과 크롬은 이 저장소의 로컬 기계에서 돌려 확인했습니다. 윈도우와 리눅스(X11, 웨이랜드)는 2026-11-27 GitHub Actions 실행으로 확인했고, 그 뒤 이 확인은 손으로만(workflow_dispatch) 돌립니다.
- GitHub Actions 의 플랫폼 확인(`.github/workflows/platforms.yml`)이 윈도우 서버 2025, 우분투 26.04(X11 은 Xvfb, 웨이랜드는 weston headless)에서 시험을 돌리고 예제를 찍습니다. 손으로만 돌립니다(workflow_dispatch). 맥은 로컬 기계로 확인하므로 맥 러너는 쓰지 않습니다. GPU 가 없는 기계라 윈도우와 리눅스는 메사 llvmpipe 소프트웨어 GL 로 그리고, 소리는 가상 장치(PulseAudio, VB-CABLE, Background Music)로 냅니다. 견주는 것은 모두 같은 기계의 크롬입니다.
  - 시스템 글꼴과 대체 글꼴(DirectWrite, fontconfig, CoreText): 크롬 Canvas2D measureText 의 전진폭과 위아래 길이 (`tests/desktopplatform.rs`)
  - 소리 해석, 믹서, 비프, PannerNode(HRTF 포함): 크롬 OfflineAudioContext
  - 원본 예제 다섯(toonstyle, toonmaterial, skeleton2d, physics2d, tilemapshowcase): 헤드리스 크롬 그림과의 화소 차이
  - 남은 차이는 대체 글꼴 고르기입니다. ([ARCHITECTURE.md](ARCHITECTURE.md) 9장)
- 윈도우 터치 키보드(InputPane)와 리눅스 손가락 판정의 터치스크린 갈래는 터치 장치가 없어 돌려 보지 못했습니다. 실제 모바일 기기도 아직입니다.

## 코드 스타일

이름은 러스트 규칙([Rust API Guidelines C-CASE](https://rust-lang.github.io/api-guidelines/naming.html))을 따르고, 나머지는 vanilla.js 와 같은 스타일을 씁니다.

- 함수, 메서드, 변수, 필드, 모듈은 snake_case, 타입과 트레이트와 열거 값은 UpperCamelCase, 상수는 SCREAMING_SNAKE_CASE 입니다. 그래서 vanilla.js 의 `setFillColor` 는 `set_fill_color`, `Colors.white` 는 `Colors::WHITE` 입니다. 줄임말을 쓰지 않습니다.
- 중괄호를 늘 쓰고, `else` 는 새 줄에서 시작합니다. 들여쓰기는 탭입니다.
- 함수마다 `//====` 머리 주석을 달고, 파일 머리에 원본의 어느 파일을 옮겼는지 적습니다.
- rustfmt 는 쓰지 않습니다.

## 개발 환경

- Windows 11 Pro, macOS(애플 실리콘)
- CI: GitHub Actions 의 윈도우 서버 2025, 우분투 26.04, 손으로만 돌림 ([tools/TOOLS.md](tools/TOOLS.md) 의 CI 절)
- Rust 1.100.0
- 쓰는 크레이트는 [외부 의존성](#외부-의존성) 에 정리했습니다

## 링크

- 원본 엔진: <https://github.com/ddukbaek2/vanilla.js>
- 엔진 소개: <https://vanillapunch.com/tools/#vanilla-engine>
- 문서: <https://vanillapunch.com/docs/vanilla-engine/>
- 저작 도구: <https://vanillapunch.com/tools/>
- 업데이트 소식: <https://vanillapunch.com/news/?kind=patch>
- 문의: <https://vanillapunch.com/support/>

## 라이선스

[MIT](LICENSE) © vanillapunch

- 제3자 라이선스 고지는 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) 한 파일에 모았습니다. 엔진이 쓰는 크레이트(직접과 간접, 데스크탑 세 OS 와 wasm 대상, 일반과 빌드 의존)의 이름, 판, 라이선스 식, 고른 라이선스, 저작권 줄, 전문이 들어 있고, 크레이트가 아닌 실린 자료(HRTF 자료, 옮겨 온 셈)는 그 파일의 '실린 자료' 절에 손으로 적습니다. 표기 의무가 없는 라이선스(CC0-1.0, Unlicense, 0BSD, MIT-0)로 쓰는 크레이트는 끝에 한 줄씩만 둡니다.
- `cargo package` 에는 소스와 라이선스 두 파일, README 만 실립니다. (Cargo.toml 의 include, 문서와 예제와 시험 자산은 저장소에만 둡니다)
- 예제가 읽는 3D 모형과 애니메이션은 vanilla.js 저장소의 것입니다. 출처와 라이선스는 그 저장소 THIRD_PARTY_LICENSES.md 의 Example Assets 에 있습니다. (마네킹과 애니메이션은 Quaternius CC0, 여우는 Khronos 샘플 CC0 과 CC BY 4.0, toonshading 의 캐릭터는 pixiv Inc. 의 VRM1 Constraint Twist Sample, VRM Public License 1.0, oldface 의 인물은 Epic Games 의 MetaHuman, 데모 전용이고 엔진 라이선스에 들지 않습니다. 자산은 examples/oldface_assets, https://www.metahuman.com/ , https://www.metahuman.com/en-US/license , 문의나 제외 요청은 contact@vanillapunch.com) 이 저장소의 예제 자산(examples/assets)과 시험 자산(tests/assets, 소리 파일에는 FFmpeg 와 애플 인코더 표시가 있다)은 이 저장소를 위해 만든 것이고, HRTF 자료는 THIRD_PARTY_LICENSES.md 에 있습니다.
- 의존을 바꾸면 `cargo run -p vanilla-engine-licenses` 로 다시 짓고, `cargo run -p vanilla-engine-licenses -- --check` 로 파일이 지금 의존과 같은지 봅니다. (도구는 [tools/TOOLS.md](tools/TOOLS.md) 의 licenses)
- 게임을 낼 때는 게임의 의존까지 모은 고지 파일을 지어 실행 파일과 함께 냅니다. 게임 자신의 라이선스는 게임의 몫이고, 이 파일은 제3자 고지만 담습니다. 엔진이 실은 자료의 절도 엔진 크레이트에서 읽어 함께 들어갑니다.
  ```bash
  # 엔진 저장소를 받아 둔 자리에서 (게임이 엔진을 경로나 git 으로 의존할 때)
  cargo run --manifest-path <엔진 저장소>/Cargo.toml -p vanilla-engine-licenses -- --manifest-path <게임>/Cargo.toml --out <게임>/dist/THIRD_PARTY_LICENSES.txt
  # 또는 도구를 한 번 깔아 두고
  cargo install --git https://github.com/ddukbaek2/vanilla-engine vanilla-engine-licenses
  vanilla-engine-licenses --manifest-path Cargo.toml --out dist/THIRD_PARTY_LICENSES.txt
  ```
  `--out` 의 확장자가 `.md` 면 마크다운, 그 밖이면 글 파일로 씁니다. 게임에 켜고 끄는 기능이 있으면 `--all-features` 로 모든 기능의 의존을 모읍니다.
- 데스크탑 실행 파일에 싣는 HRTF 자료 `src/platform/audio/hrtf/resources/Composite.flac` 은 크롬이 싣는 파일 그대로이고, IRCAM 의 LISTEN HRTF 데이터베이스에서 나온 응답입니다. 출처와 IRCAM 의 저작권 고지, 이용 조건은 그 폴더의 [README.md](src/platform/audio/hrtf/resources/README.md) 에 있습니다. IRCAM 은 상업 제품에 쓰면 서면으로 알려 달라고 요청합니다. (조건이 아니라 부탁입니다)
- 크로미엄과 블링크(BSD-3-Clause, WebKit 시절 파일은 그 BSD 머리), 스키아, ICU4C 와 CLDR, fdlibm, font-rs, Kiwi, tween.js, gl-matrix, Separable SSS, 초안의 libtiled 와 Box2D 에서 옮긴 셈과 표는 엔진 파일과 원본 파일, 고지 원문을 THIRD_PARTY_LICENSES.md 의 실린 자료 절에 적었습니다. fdlibm 을 옮긴 `src/platform/audio/hrtf/fdlibm.rs` 는 Sun Microsystems 의 고지를 소스에도 그대로 둡니다.
