# vanilla-engine

**한 번 짠 러스트 게임 코드가 데스크탑 창에서도, 웹 브라우저에서도 그대로 도는 2D/3D 게임 엔진**

## 소개

vanilla-engine 은 웹게임 엔진 [vanilla.js](https://github.com/ddukbaek2/vanilla.js) 를 러스트로 옮긴 엔진입니다. 원본의 공개 API 와 씬 구조를 그대로 가져오고, 이름은 러스트 규칙으로 바꿨습니다. (원본 `setFillColor` 는 `set_fill_color`, `Colors.white` 는 `Colors::WHITE`) 크레이트 이름은 `vanilla-engine` 이고, 코드에서는 `vanilla` 로 씁니다.

![툰 3D 예제(toonshowcase): 바깥선을 두른 기본 도형과 걷는 모형, 인스턴싱한 바위, 그림자와 블룸](../images/toon-showcase.webp)

- 같은 게임 코드로 데스크탑 실행 파일(윈도우, macOS, 리눅스)과 브라우저용 wasm(WebGL2)을 만듭니다. 창, 그래픽 API, 입력, 애셋 읽기, 소리, 클립보드, 한글 입력(IME), 시스템 글꼴의 차이는 엔진의 플랫폼 층이 맡습니다
- 데스크탑은 OpenGL 3.3 으로 그리고, 시작 파일에 한 줄을 더하면 맥은 Metal, 윈도우는 DirectX 12 로 그립니다. 게임 코드는 그대로입니다
- 노드는 씬의 `NodeTree` 가 들고, 게임 코드는 `NodeId` 핸들로 가리킵니다. 지운 노드의 핸들은 `None` 이 되어 댕글링 참조가 생기지 않고, `Rc<RefCell>` 없이 노드를 만들고 지웁니다
- ECS 가 아니라 원본처럼 노드에 컴포넌트를 붙이는 구조입니다. 원본과 이름과 흐름이 같아 자바스크립트 게임을 옮기기 쉽습니다
- 묶어 그리기와 화면 밖 거르기가 기본으로 켜져 있습니다. 블렌드 모드는 Canvas2D 합성 26 가지를 모두 그립니다
- 엔진이 스레드 하나짜리 실행기를 품어 원본의 async/await 를 같은 흐름으로 씁니다. tokio 같은 외부 런타임이 없어도 데스크탑과 웹이 같은 코드로 돕니다
- 원본이 실행 중에 하던 반사(리플렉션)는 절차 매크로 `#[vanilla::reflect]` 가 컴파일 때 짓습니다. UI 문서 저장과 개발자 도구 인스펙터가 이것을 씁니다
- 두 엔진은 기능 차이를 두지 않습니다. 언어나 플랫폼 때문에 정말 맞출 수 없는 것과 러스트에 맞게 정한 꼴은 "구조" 장에 모았습니다

## 특징 자세히

- **코드 하나로 데스크탑과 웹.** 같은 게임 코드로 데스크탑 실행 파일(윈도우, macOS, 리눅스(X11, 웨이랜드))과 브라우저용 wasm(WebGL2)을 만듭니다. 창, 그래픽 API, 입력, 애셋 로딩, 오디오, 클립보드, 한글 입력(IME), 시스템 글꼴의 차이는 엔진의 플랫폼 레이어가 모두 처리합니다.
- **그 운영체제의 그래픽 API.** `vanilla_nativegraphics::install()` 한 줄이면 맥은 Metal, 윈도우는 DirectX 12 로 그립니다. 쓸 수 없는 기계에서는 까닭을 적고 OpenGL 로 돕니다. 셰이더와 파이프라인을 미리 구워 실으면 효과가 처음 나오는 순간에 화면이 서지 않고, 도는 중에 그래픽 장치를 잃어도 게임이 이어집니다. ([그래픽 백엔드](https://vanillapunch.com/docs/vanilla-engine/guide/graphics-backends/), [셰이더 굽기](https://vanillapunch.com/docs/vanilla-engine/guide/shader-baking/))
- **빌림 검사기(borrow checker)와 싸우지 않는 씬 그래프.** 노드는 제너레이셔널 핸들(`NodeId`)로 가리킵니다. `Rc<RefCell>` 없이 노드를 마음껏 만들고 지우고, 지운 노드를 가리키는 핸들은 `None` 이 되어 댕글링 참조가 생기지 않습니다.
- **익숙한 노드와 컴포넌트.** ECS 를 새로 배울 필요 없이, 유니티나 코코스처럼 노드에 컴포넌트를 붙여 게임을 짭니다. vanilla.js 와 이름과 흐름이 같아서 자바스크립트 게임을 옮기기도 쉽습니다.
- **기본으로 빠른 2D.** 자동 배칭과 화면 밖 컬링이 처음부터 켜져 있습니다. 적 3만 2천 마리가 움직이는 장면에서 드로우 콜이 32,008 번에서 73 번으로 줄어듭니다.
- **바로 쓰는 UI 위젯.** 버튼, 슬라이더, 스크롤 뷰, 리스트 뷰, 드롭다운, 대화 상자, 토스트, 차트, 진행 고리, 창 쌓기와 확인 창, 단추 반응과 토스트 모션, 누름 자리 넓히기, 제약 기반 오토레이아웃, 그리고 한글 조합까지 되는 입력 필드와 리치텍스트가 들어 있습니다.
- **vanilla.js 와 같은 저작 도구.** UI Editor, Timeline Editor, Particle Editor, Visual Editor 가 저장한 파일(`.uiasset.json`, `.timeline.json`, `.vfx.json`, `.scene.json`, `.prefab.json`)과 Scene Editor 가 저장하는 3D 씬 파일(`.scene3d.json`)을 vanilla.js 와 같은 형식으로 읽습니다. 도구는 설치 없이 브라우저에서 바로 열립니다(<https://vanillapunch.com/tools/>, [저작 도구 안내](https://vanillapunch.com/docs/vanilla-engine/guide/authoring-tools/)).
- **연출 도구가 엔진 안에.** 파티클, 셰이더 스프라이트 효과 49종, 화면 효과 59종, 트레일, 아지랑이, 이징 31종을 갖춘 타임라인과 애니메이터, 트윈. 블렌드 모드는 Canvas2D 합성 26 가지를 모두 그립니다.
- **3D 도 같은 화면에서.** glTF/GLB 와 FBX(순수 러스트 로더) 스키닝 모델, PBR 과 빛을 받지 않는 재질과 툰을 섞어 담는 그리기 줄, 환경맵과 절차 하늘, 반사 프로브와 라이트 프로브, 라이트맵과 굽는 도구, 해 그림자(캐릭터 전용 칸)와 점광 그림자, 후처리(블룸, 톤매핑, 모서리 어둠, 깊이 림, 화면 공간 반사), 사람 피부 렌더러와 서브서피스 스캐터링, GPU 압축 텍스처와 텍스처 스트리밍. 툰 3D 는 그늘 램프 셀 셰이딩(바탕과 1 차, 2 차 그늘의 Step, Feather, 램프 텍스처, 그림자가 그늘 색으로, 단단한 툰 하이라이트와 림, 그늘 쪽 림, 매트캡, 천사 고리, 색마다 빛 색 켜고 끄기, 점광과 스포트라이트 그림자 아틀라스)과 바깥선(거리에 따라 굵기를 맞추고 멀면 사라지는 껍데기, 바로 이웃 경계에서 잡고 점프 플러딩으로 넓히는 화면 공간), 빛 묶음(점광, 스포트라이트, 림, 하이라이트), 셰이더 조각을 끼우는 머티리얼, 인스턴스 꼴과 영구 인스턴스 버퍼, 그리기 단계 콜백, HDR 마무리(MSAA, 다단 블룸, 색 보정), GPU 효과(파티클, 불덩이, 충격파, 자국, 빔, 번개)를 갖췄습니다. 3D 장면 위에 2D UI 를 바로 얹고, 노드 사각형 안에도 3D 를 그립니다.
- **게임 제작에 필요한 기능까지.** 길찾기, 2D 와 3D 강체 물리와 캐릭터 컨트롤러, 3D 길 찾기 메시, 2D 충돌, 스티어링, 플랫포머 캐릭터 물리, 상태 머신(FSM), 오브젝트 풀, 고정 걸음, 시드 기반 난수(vanilla.js 와 비트까지 같은 수열), 다국어와 언어 묶음, 대화 시스템, 타자기 효과, 로컬 저장소, 입력 동작(키, 패드 단추, 축 묶기), 게임패드와 진동, 카메라 손짓, 애셋 함께 받기와 로딩 진행률, 스프라이트 아틀라스, 소리 표와 음악, 효과음 버스, 화질 자동 조절, 웹소켓(wss 포함).
- **원본처럼 쓰는 async/await.** 엔진이 스레드 하나짜리 실행기를 품습니다. 작업은 원본 async 함수처럼 맡기는 자리에서 첫 await 까지 돌고, 남은 것은 매 프레임 이어 돕니다. `await this.atlas.load(path)` 는 `scene_context.with(|scene, engine| scene.atlas.load(engine, path)).await` 한 줄이고, `wait::seconds(1.0).await`, 씬을 내려도 이어 도는 작업, `await unloadScene` 까지 vanilla.js 와 같습니다. tokio 같은 외부 런타임 없이 데스크탑과 웹이 같은 코드로 돌고, await 없이 손잡이를 맡겨 두는 꼴도 그대로 됩니다.

## 주요 기능

| 갈래 | 내용 |
| --- | --- |
| 코어 | `Engine`(최대 FPS, 페이지 이벤트, 검증용 화면 저장), `EngineConfiguration`, `Scene` / `SceneBase`, `NodeTree` / `WorldNode` / `NodeId`, `Component` / `ComponentBase`, `TimeManager`, `InputManager`, `InputActions`, `GamepadManager`, `ViewManager`(기준 해상도, 세이프 에어리어, 렌더 배율 상한), `TouchRecognizer`, `PointerCursor` |
| 렌더링 | `Graphic`(스프라이트, 구운 글자와 거리장 글자, 도형, 스텐실 클립, 블렌드 모드 26 가지, 실행 중 아틀라스), `Paint`, `Sprite`, `Text`, `RichText`, `Mask`, `Outline`, `SoftShade`, `ShadowText`, `ShadowImage`, `Camera2D`, `CompressedTexture`(KTX2), `ShaderProgram`, `ShaderWarmer` |
| 그래픽 백엔드 | OpenGL 3.3 과 WebGL2(엔진에 들어 있음), Metal(`vanilla-engine-metal`), DirectX 12(`vanilla-engine-directx12`), Vulkan(`vanilla-engine-vulkan`), 운영체제에 맞춰 고르는 `vanilla-engine-nativegraphics`, 밖에서 끼우는 `GraphicsDevice` 트레이트, 셰이더 꾸러미(`ShaderPackLibrary`) |
| UI | `UIButton`, `UIToggleButton`, `UISlider`, `UIScrollView`, `UISnapScrollView`, `UIScrollBar`, `UIInputField`, `UIProgressView`, `UIProgressRing`, `UIListView`, `UIDropdown`, `UIContextMenu`, `UIDialog`, `UIToast`, `UISpinner`, `UILineChart`, `UIBarChart`, 창 쌓기(`UIWindowLayer`, `UIWindow`, `UIConfirmWindow`), `ButtonMotion`, `ToastMotion`, `UIHitArea`, `UIScale`, `UIDocument`, 제약 기반 레이아웃(`LayoutSolver`, `UINode`, `UIScene`) |
| 효과 | `ParticleSystem`, `TrailRenderer`, `ShaderSprite`(효과 49 종), `ScreenEffect`(59 종), `HeatHazeEffect`, `Shaker`, `FloatingText` |
| 애니메이션 | `Timeline`(이징 31 종과 계단, 베지어), `Animator`, `Action`, `Tween`, `SpriteAnimator` |
| 3D | `DrawQueue3D`, `LitMaterial`, `UnlitMaterial`, `SkinMaterial`(사람 피부), `SkinnedModel`(glTF, GLB, FBX, 스키닝, 모프 타깃), `LightEnvironment`, `EnvironmentMap`, `ProceduralSky`, `ReflectionProbeGroup`, `LightProbeGroup`, `LightmapBake`, `Scene3D`(씬 파일 `.scene3d.json` 하나로 카메라, 빛, 후처리, 재질, 물체를 읽고 고치고 저장, 도구 Scene Editor), `ShadowMap`, `ShadowAtlas`, `PostProcessStack`, `ScreenOutline`, `TextureStreaming`, `LodGroup`, `SkinnedModelRenderer`, `HumanSkinRenderer`, `Camera3D`, `RenderTarget`, `FullscreenPass` |
| 툰 3D | `ToonRenderer`, `ToonLightSet`, `ToonMaterial`, `MeshBuilder`, GLB 읽기(`read_glb_arrays` 등), `ToonVfx`, `ToonView3D` |
| 게임 보조 | `FiniteStateMachine`, `PathFinder`, `Grid`, `Collision2D`, `Steering2D`, `PlatformerBody`, `ObjectPool`, `SeededRandom`, `FixedStepper`, `Localization`, `languagepack`, `uifont`, `DynamicFont`, `format`, `PersistedStore`, `LocalStorage`, `DialogueRunner`, `Typewriter`, `CameraGestures`, `FocusNavigator`, `VirtualPad`, `FrameProbe`, `GraphicsQualityGovernor`, `BuildInfo`, `SaveGameManager`(세이브 슬롯), `PlatformService`(계정, 도전 과제, 클라우드 세이브) |
| 애셋 | `ImageAsset`, `TextAsset`, `JsonAsset`, `BlobAsset`, `BunchAsset`, `FontAsset`, `AudioAsset`, `VisualAsset`, `AssetLoader`, `LoadingProgress`, `SpriteAtlas` |
| 소리 | `AudioPlayer`, `AudioBus`, `SoundSystem`, `SoundEffectPool`, `BeepPlayer` |
| 웹 | `WebSocketClient`, `Pane` |
| 러스트 판만 | async/await(`Engine::spawn_task`, `Engine::spawn_scene_task`, `Promise`, `TaskHandle`, `wait`), 반사 매크로(`#[vanilla::reflect]`), 데스크탑에서 브라우저 기능을 대신하는 것(`Canvas2D`, `Engine::alert`, `Engine::confirm`, `Engine::prompt`, `Document`) |

## 플랫폼

| 대상 | 창과 그리기 | 확인한 곳 |
| --- | --- | --- |
| 데스크탑 | winit 창과 glutin 의 OpenGL 3.3 코어 컨텍스트 (깊이 24, 스텐실 8). `vanilla-engine-nativegraphics` 를 쓰면 맥은 Metal, 윈도우는 DirectX 12, 리눅스는 Vulkan | macOS(애플 실리콘)는 로컬 기계에서 돌려 확인했고, 윈도우와 리눅스(X11, 웨이랜드)는 판을 내기 전에 GitHub Actions 실행으로 확인합니다 |
| 웹 | `wasm32-unknown-unknown`, 캔버스와 WebGL2, `requestAnimationFrame` | 크롬에서 돌려 확인했습니다 |
| 엑스박스 PC | 윈도우 데스크탑과 같음. 로그인, 도전 과제, 세이브는 Microsoft GDK 의 DLL 을 실행할 때 엽니다 | "엑스박스 PC" 장 |
| 그 밖의 기기 | 따로 둔 크레이트가 `ExternalPlatform` 으로 잇습니다 | "바깥 플랫폼 붙이기" 장. 엔진의 가짜 플랫폼 시험은 맥에서 돕니다 |

Vulkan 백엔드는 윈도우의 AMD 그래픽카드, 리눅스의 메사 lavapipe, 맥의 MoltenVK 에서 확인했고, 리눅스의 실물 그래픽카드에서는 아직 돌려 보지 않았습니다. 윈도우에서 Vulkan 을 쓰려면 따로 고릅니다. ("그래픽 백엔드" 장)

실제 모바일 기기에서는 아직 돌려 보지 않았습니다.

## 저장소 구조

| 자리 | 내용 |
| --- | --- |
| `src/lib.rs` | 공개 이름을 크레이트 맨 위로 다시 내보냅니다 (원본 `import.js` 자리) |
| `src/base/` | 엔진을 모르는 기반 타입 (수학, 색, 난수, 타이머, 판, `wait`) |
| `src/core/` | 엔진 본체 (엔진, 씬, 노드 트리, `Graphic`, 컴포넌트, 입력, 소리, async 실행기) |
| `src/resource/` | 애셋과 `AssetLoader`, `SpriteAtlas` |
| `src/effect/` | 파티클, 트레일, `ShaderSprite`, `ScreenEffect`, `HeatHazeEffect` |
| `src/ui/` | UI 컴포넌트, 창 쌓기, 오토레이아웃, `UIDocument` |
| `src/game/` | `GameScene` (게임용 공통 씬) |
| `src/misc/` | 게임 보조 기능과 개발자 도구 |
| `src/animation/` | `Timeline`, `Animator`, `Action` |
| `src/graphics3d/` | 3D 와 툰 3D |
| `src/web/` | `WebSocketClient`, `Pane` |
| `src/platform/` | 데스크탑과 웹의 창, GL, 입력, 프레임 루프, 애셋 읽기, 소리, 바깥 플랫폼의 이음매, 플랫폼 서비스 |
| `backends/` | 그래픽 백엔드의 크레이트 (`native`, `metal`, `directx12`, `vulkan`, 같이 쓰는 `shared`) |
| `macros/` | 반사 절차 매크로 (엔진이 `vanilla::reflect` 로 다시 내보냅니다) |
| `examples/` | 예제 (`cargo run --example 이름`) |
| `tests/` | 시험과 시험용 애셋 |
| `tools/apidoc/` | API 문서 자료 뽑기와 가이드 코드 검사 |
| `tools/lightbaker/` | 라이트맵과 라이트 프로브 굽기 |
| `tools/shaderbaker/` | 셰이더 굽기 |
| `tools/gdkpackage/` | 엑스박스 PC 꾸러미 묶기 |
| `docs/` | API 문서 자료, 가이드, 업데이트 문서 |
| `ARCHITECTURE.md` | 구조 설계 문서 |
| `UPDATE.md` | 업데이트 기록 |

## 개발 환경

- Windows 11 Pro, macOS(애플 실리콘)
- CI: GitHub Actions 의 윈도우 서버 2025, 우분투 26.04, 손으로만 돌림 ([tools/TOOLS.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md) 의 CI 절)
- Rust 1.100.0
- 쓰는 크레이트는 [외부 의존성](https://vanillapunch.com/docs/vanilla-engine/guide/dependencies/) 에 정리했습니다

## 링크

- 저장소: <https://github.com/ddukbaek2/vanilla-engine>
- 원본 엔진: <https://github.com/ddukbaek2/vanilla.js>
- 엔진 소개: <https://vanillapunch.com/tools/#vanilla-engine>
- 문서: <https://vanillapunch.com/docs/vanilla-engine/>
- 업데이트 소식: <https://vanillapunch.com/news/?kind=patch>
- 문의: <https://vanillapunch.com/support/>

## 라이선스

[MIT](https://github.com/ddukbaek2/vanilla-engine/blob/release/LICENSE) © vanillapunch

- 제3자 라이선스 고지는 [THIRD_PARTY_LICENSES.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/THIRD_PARTY_LICENSES.md) 한 파일에 모았습니다. 엔진이 쓰는 크레이트(직접과 간접, 데스크탑 세 OS 와 wasm 대상, 일반과 빌드 의존)의 이름, 판, 라이선스 식, 고른 라이선스, 저작권 줄, 전문이 들어 있고, 크레이트가 아닌 실린 자료(HRTF 자료, 옮겨 온 셈)는 그 파일의 '실린 자료' 절에 손으로 적습니다. 표기 의무가 없는 라이선스(CC0-1.0, Unlicense, 0BSD, MIT-0)로 쓰는 크레이트는 끝에 한 줄씩만 둡니다.
- `cargo package` 에는 소스와 라이선스 두 파일, README 만 실립니다. (Cargo.toml 의 include, 문서와 예제와 시험 자산은 저장소에만 둡니다)
- 예제가 읽는 3D 모형과 애니메이션은 이 저장소의 examples/assets 와 examples/oldface_assets 에 들어 있습니다. 출처와 라이선스는 THIRD_PARTY_LICENSES.md 의 Example assets 에 있습니다. (마네킹과 애니메이션은 Quaternius CC0, 여우는 Khronos 샘플 CC0 과 CC BY 4.0, toonshading 의 캐릭터는 pixiv Inc. 의 VRM1 Constraint Twist Sample, VRM Public License 1.0, oldface 의 인물은 Epic Games 의 MetaHuman, 데모 전용이고 엔진 라이선스에 들지 않습니다. 자산은 examples/oldface_assets, https://www.metahuman.com/ , https://www.metahuman.com/en-US/license , 문의나 제외 요청은 contact@vanillapunch.com) 나머지 예제 자산과 시험 자산(tests/assets, 소리 파일에는 FFmpeg 와 애플 인코더 표시가 있다)은 이 저장소와 vanilla.js 저장소를 위해 만든 것이고, HRTF 자료는 THIRD_PARTY_LICENSES.md 에 있습니다.
- 의존을 바꾸면 `cargo run -p vanilla-engine-licenses` 로 다시 짓고, `cargo run -p vanilla-engine-licenses -- --check` 로 파일이 지금 의존과 같은지 봅니다. (도구는 [tools/TOOLS.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md) 의 licenses)
- 게임을 낼 때는 게임의 의존까지 모은 고지 파일을 지어 실행 파일과 함께 냅니다. 게임 자신의 라이선스는 게임의 몫이고, 이 파일은 제3자 고지만 담습니다. 엔진이 실은 자료의 절도 엔진 크레이트에서 읽어 함께 들어갑니다.
  ```bash
  # Where you have the engine repository (when the game depends on the engine by path or git)
  cargo run --manifest-path <engine repository>/Cargo.toml -p vanilla-engine-licenses -- --manifest-path <game>/Cargo.toml --out <game>/dist/THIRD_PARTY_LICENSES.txt
  # Or install the tool once
  cargo install --git https://github.com/ddukbaek2/vanilla-engine vanilla-engine-licenses
  vanilla-engine-licenses --manifest-path Cargo.toml --out dist/THIRD_PARTY_LICENSES.txt
  ```
  `--out` 의 확장자가 `.md` 면 마크다운, 그 밖이면 글 파일로 씁니다. 게임에 켜고 끄는 기능이 있으면 `--all-features` 로 모든 기능의 의존을 모읍니다.
- 데스크탑 실행 파일에 싣는 HRTF 자료 `src/platform/audio/hrtf/resources/Composite.flac` 은 크롬이 싣는 파일 그대로이고, IRCAM 의 LISTEN HRTF 데이터베이스에서 나온 응답입니다. 출처와 IRCAM 의 저작권 고지, 이용 조건은 그 폴더의 [README.md](https://github.com/ddukbaek2/vanilla-engine/blob/release/src/platform/audio/hrtf/resources/README.md) 에 있습니다. IRCAM 은 상업 제품에 쓰면 서면으로 알려 달라고 요청합니다. (조건이 아니라 부탁입니다)
- 크로미엄과 블링크(BSD-3-Clause, WebKit 시절 파일은 그 BSD 머리), 스키아, ICU4C 와 CLDR, fdlibm, font-rs, Kiwi, tween.js, gl-matrix, Separable SSS, Box2D, 초안의 libtiled 에서 옮긴 셈과 표는 엔진 파일과 원본 파일, 고지 원문을 THIRD_PARTY_LICENSES.md 의 실린 자료 절에 적었습니다. fdlibm 을 옮긴 `src/platform/audio/hrtf/fdlibm.rs` 는 Sun Microsystems 의 고지를 소스에도 그대로 둡니다.
