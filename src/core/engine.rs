//==============================================================================
//! 엔진.
//! - 원본은 캔버스를 잡고 request_animation_frame 으로 프레임을 돈다.
//!   러스트 판은 창, GL 컨텍스트, 입력 이벤트, 화면 넘기기를 플랫폼 층(crate::platform)이 맡고,
//!   여기 EngineRunner 는 플랫폼을 모른 채 씬과 프레임 흐름만 돈다. (데스크탑: platform/desktop.rs, 웹: platform/web.rs)
//! - 씬에는 &Engine 을 넘긴다. 씬은 여기서 매니저(시간, 뷰, 입력)를 꺼내 쓴다. 엔진을 받지 않는 자리는 원본 Engine.getEngine() 처럼 Engine::get_engine() 으로 전역 엔진을 꺼낸다. (core/globalengine.rs)
//! - Graphic 은 플랫폼이 GL 컨텍스트를 만든 뒤 attach_graphic 으로 넘겨받아 엔진이 든다. 원본 getGraphic 처럼 씬의 어느 훅에서나 get_graphic, get_graphic_mut 로 꺼낸다.
//!   씬의 draw 계열은 지금처럼 graphic 인자를 받는다. 그 인자는 엔진이 든 그래픽을 Option::take 로 잠깐 꺼내 넘긴 것이다. (&Engine 과 &mut Graphic 을 함께 넘기려면
//!   그래픽이 엔진 밖에 있어야 해서, 그동안 engine.get_graphic() 은 None 이고 인자의 graphic 이 곧 그 그래픽이다. with_graphic 도 같다. RefCell 도 unsafe 도 쓰지 않는다)
//! - 오디오 매니저를 원본처럼 생성할 때 만들어 든다. AudioContext(소리 장치)는 처음 쓸 때 만든다. 프레임마다 하는 오디오 일은 없다.
//!   웹은 플랫폼이 click / touchstart / keydown 에서 resume_on_user_gesture, focus / visibilitychange 에서 resume 을 부른다.
//! - 원본 SceneManager.getAllLoadedScenes 는 get_all_loaded_scenes 로, 씬 객체 대신 핸들(SceneId)을 돌려준다. (씬마다 &Engine 을 받아 도는 동안 다른 씬을 빌릴 수 없다)
//! - 원본처럼 씬을 불러오면 루트를 뷰 크기로 맞추고(create 와 load 사이), 맡긴 애셋이 다 끝난 뒤에도 로딩 화면을 0.3초 더 보이고 initialize 를 부른다.
//! - 글자 입력칸 포커스(is_text_input_focused)는 원본처럼 문서의 초점을 보고, 문서가 없는 데스크탑은 엔진 입력 필드의 포커스를 본다.
//! - 씬 하나만 내리기(unload_scene)는 원본 SceneManager.unloadScene 자리다. 원본은 씬 객체로, 러스트 판은 load_scene 이 돌려준 SceneId 로 가리키고,
//!   unload_all_scenes 처럼 이번 프레임이 끝난 뒤 내린다. 아직 create 전인(같은 프레임에 불러온) 씬이면 create 도 destroy 도 부르지 않고 뺀다.
//! - 페이지 이벤트(PageEvent): 원본은 모듈마다 document / window 에 리스너를 단다. 러스트 판은 플랫폼이 엔진에 알리고
//!   엔진이 add_page_event_listener 로 받은 리스너에 그 자리에서 넘긴다. (SoundSystem 이 가려짐과 포커스를 이것으로 받는다)
//!   웹: visibilitychange(Hidden, Visible), blur(Blurred), focus(Focused), pointerdown(PointerDown).
//!   데스크탑: 창 가림(Occluded, 맥과 X11 이 알린다), 최소화(윈도우가 이것으로 알린다), 앱 멈춤(모바일), 웨이랜드 프레임 콜백이 3 초 넘게 오지 않음은 Hidden, 포커스, 마우스 단추와 손가락 누름.
//! - 페이지 복원 훅: 원본 setupAllDocumentEvents 처럼 소리를 다시 깨우고 입력을 비운 뒤 씬마다 부른다.
//!   웹: visibilitychange 의 visible → on_page_visibility_restored, 문서 resume 과 pageshow(persisted) → on_page_process_restored.
//!   pageshow 는 resume 과 같은 복구를 한다. (원본이 정의되지 않은 dispatchPageProcessRestored 를 불러 예외가 나던 것은 원본에서도 같게 고쳤다)
//!   데스크탑: 창 가림이 풀리면 on_page_visibility_restored, 앱이 suspended 뒤 resumed 되면 on_page_process_restored.
//!   (윈도우, 맥, 리눅스의 winit 은 suspended 를 보내지 않아 데스크탑에서는 on_page_process_restored 가 불리지 않는다)
//! - async/await: 엔진이 스레드 하나짜리 실행기(core/task.rs)를 품는다. spawn_task, spawn_scene_task 는 원본 async 함수처럼 맡기는 자리에서
//!   첫 await 까지 돌리고, 남은 작업은 프레임마다 씬의 tick 앞에서 깨어난 것만 한 번씩 폴링한다. 원본에서 Promise 를 돌려주는 엔진 함수는
//!   await 할 수 있는 꼴을 같이 둔다. (load_scene_async, unload_scene_async, unload_all_scenes_async, read_clipboard_text_async, request_frame_capture_async,
//!   alert_async, confirm_async, prompt_async(원본 engine.alertAsync 들). 질문 창이 떠 있는 동안은 원본처럼 작업도 폴링하지 않는다)
//! - 씬 내리기는 원본 SceneManager.unloadScene 처럼 finalize, unload 를 부르고, unload 가 track_task 로 맡긴 작업이 끝나기를 기다린다.
//!   (그동안은 원본처럼 목록에 남아 tick 과 draw 를 받는다) 끝나면 목록에서 빼고, 그 씬의 작업이 남았으면 원본의 Promise 사슬처럼
//!   다 끝날 때까지 씬 값을 살려 둔다. (tick, draw 는 받지 않고 SceneContext::with 는 그 씬을 준다) 불러오는 도중에 내린 씬은 원본 loadScene 처럼
//!   불러오기가 끝나면 initialize 까지 받는다. 다 끝나면 destroy 를 부르고 버린다.
//!
//! 매 프레임 (update_engine):
//! 1. graphic.apply_settings()      # 뷰포트/프로젝션 갱신 + 상태 리셋 + 화면 비우기
//! 2. time_manager.update()         # time_delta 산출
//! 3. input_manager.tick()
//! 4. 깨어난 작업 폴링 (begin_poll_frame, 깨운 차례 줄이 빌 때까지 poll_woken_tasks 와 내리기 마무리)
//! 5. 씬마다 tick → pre_draw → draw → post_draw (→ draw_gizmos)
//! 6. 통계 출력(옵션) → 1회성 입력 플래그 클리어(글 입력 줄 마무리 포함) → 묶음 내보내기 → (검증용 화면 저장)
//! 화면 넘기기는 플랫폼이 update_engine 다음에 한다.
//==============================================================================
use crate::base::color::Color;
use crate::base::format::{format_fixed, number_to_string};
use crate::core::textshaping::FontFaceDescriptors;
use crate::base::pivot::Pivot;
use crate::base::platform::Platform;
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::base::version::Version;
use crate::core::asset::AssetLoadHandle;
use crate::core::audiomanager::AudioManager;
use crate::core::colorspace::ColorSpace;
use crate::core::graphic::{Graphic, TextAlign, TextBaseline};
use crate::core::image::Image;
use crate::core::inputmanager::InputManager;
use crate::core::modaldialog::{ModalDialogHandle, ModalDialogKind};
use crate::core::pointercursor::PointerCursor;
use crate::core::qualitysettings::{QualityLevel, QualitySettings, QualityValue, ScreenMsaaPath};
use crate::core::scene::{Scene, SceneId};
use crate::core::task::{self, EngineContext, Promise, PromiseResolver, SceneContext, TaskExecutor, TaskHandle};
use crate::core::timemanager::TimeManager;
use crate::core::viewmanager::{ViewManager, ViewScaleMode};
use crate::platform::service::{PlatformService, PlatformServiceError};
use crate::platform::{self, PlatformWindow};
use crate::resource::audioasset::AudioAsset;
use crate::resource::fontasset::FontLoadHandle;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::future::Future;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use web_time::Instant;

/// 엔진 판. (원본 vanilla.js 0.3.2 를 옮긴 첫 판)
const ENGINE_VERSION: Version = Version::create(0, 4, 5);

/// 설정의 기본 창 제목. (데스크탑 창 제목, 웹은 이 기본값이면 원본처럼 문서 제목을 바꾸지 않는다. 원본 기본값은 빈 글)
pub(crate) const DEFAULT_ENGINE_TITLE: &str = "vanilla-engine";

/// 씬이 맡긴 애셋이 다 끝난 뒤에도 로딩 화면을 더 보이는 시간. (초, 원본 SceneManager.loadScene 의 setTimeout 300)
const SCENE_LOAD_EXTRA_WAIT_SECONDS: f64 = 0.3;
/// 로딩 화면 동안 한 프레임에 그림을 올리는 시간 한도. (밀리초, 원본 IMAGE_UPLOAD_TIME_SLICE_MILLISECONDS, 유니티 asyncUploadTimeSlice 기본 2)
const IMAGE_UPLOAD_TIME_SLICE_MILLISECONDS: f64 = 2.0;

/// GPU 처리량 재기(measure_gpu_throughput)의 데움 프레임 수. (덩이마다 1 화소 읽기로 GPU 를 기다리고 다음 갱신으로 넘겨 한 번에 길게 막지 않는다)
const GPU_THROUGHPUT_WARMUP_FRAME_COUNT: u32 = 10;
/// GPU 처리량 재기의 한 덩이의 프레임 수.
const GPU_THROUGHPUT_CHUNK_FRAME_COUNT: u32 = 30;

/// 찍기 모드의 한 프레임 간격. (밀리초, 1/60 초. 원본 CAPTURE_FRAME_MILLISECONDS 와 같은 셈이 되게 밀리초로 두고 0.001 을 곱한다)
const CAPTURE_FRAME_MILLISECONDS: f64 = 1000.0 / 60.0;

// 찍기 모드의 엔진 난수 씨앗. (math::set_random_seed, 원본 CAPTURE_RANDOM_SEED 와 같은 값이라 두 엔진이 같은 수열을 쓴다)
const CAPTURE_RANDOM_SEED: u32 = 20260101;

// 찍기 모드의 현지 시각 기준. (에포크 초, 2026-01-01 12:00:00 을 시간대 없이 UTC 달력으로 본다. 원본과 같다)
const CAPTURE_LOCAL_TIME_EPOCH_SECONDS: i64 = 1767268800;

//==============================================================================
/// 엔진 설정.
/// - EngineConfiguration::new() 의 기본값에서 필요한 칸만 바꿔 Engine::new 에 넘긴다.
///
/// # 예제
/// 기준 해상도, 뷰 스케일 모드, 애셋 폴더 정하기
/// ```rust
/// use std::path::PathBuf;
/// use vanilla::{Engine, EngineConfiguration, Vector2, ViewScaleMode};
///
/// let mut engine_configuration = EngineConfiguration::new();
/// engine_configuration.title = String::from("My Game");
/// engine_configuration.reference_resolution_size = Vector2::create(1920.0, 1080.0);
/// engine_configuration.view_scale_mode = ViewScaleMode::StretchShortExpandLong;
/// engine_configuration.asset_directory_paths = vec![PathBuf::from("examples/assets")];
/// engine_configuration.maximum_frame_per_second = 60.0;
/// engine_configuration.antialias = true;
/// assert!(engine_configuration.use_vertical_sync);
/// let engine = Engine::new(engine_configuration);
/// assert_eq!(engine.get_engine_configuration().title, "My Game");
/// assert_eq!(engine.resolve_asset_path("atlas/icons.png"), PathBuf::from("examples/assets/atlas/icons.png"));
/// ```
//==============================================================================
pub struct EngineConfiguration {
	/// 기준 해상도. (뷰 스케일 모드가 none 이 아니면 씬은 이 좌표계로 그린다)
	pub reference_resolution_size: Vector2,
	/// 뷰 스케일 모드.
	pub view_scale_mode: ViewScaleMode,
	/// 창 제목. (데스크탑 창 제목, 웹은 비어 있지 않고 기본값이 아니면 원본처럼 시작할 때 문서 제목(document.title)에 쓴다)
	pub title: String,
	/// 처음 창 크기. (논리 크기, 0 이면 기준 해상도. is_window_size_physical 을 켜면 물리 픽셀)
	pub window_size: Vector2,
	/// window_size 를 물리 픽셀로 읽을지. (데스크탑, 기본 false. 켜면 set_window_size, read_monitor_size 와 같은 물리 픽셀로 창을 처음부터 그 크기로 짓는다. 저장해 둔 해상도로 다시 열 때 쓴다. window_size 가 0 이라 기준 해상도를 쓸 때는 늘 논리 크기)
	pub is_window_size_physical: bool,
	/// 창 크기를 바꿀 수 있는지.
	pub is_resizable: bool,
	/// 화면 왼쪽 위에 FPS / 드로우 콜 출력.
	pub use_statistics: bool,
	/// 개발자 도구(F2 하이어라키/인스펙터)를 GameSceneBase 가 만드는지. (원본 useDevTools, 기본 true)
	pub use_dev_tools: bool,
	/// 최대 FPS. 0 이면 제한하지 않는다. (수직 동기를 켜면 화면 주사율을 따른다)
	pub maximum_frame_per_second: f64,
	/// 수직 동기.
	pub use_vertical_sync: bool,
	/// 기본 글꼴 사슬의 파일. (데스크탑, 비우면(기본) 원본 SYSTEM_FONT_STRING 의 이름을 차례로 운영체제 글꼴에서 찾아 잇는다)
	/// - 주면 읽히는 파일을 모두 차례로 잇는다. 앞 글꼴에 없는 글자는 뒤 글꼴로 그린다. (원본 글꼴 목록과 같다) TTC 는 굵기로 얼굴을 고르고, 가변 글꼴은 굵기를 축 값으로 만든다.
	pub default_font_paths: Vec<PathBuf>,
	/// 기본 글꼴 사슬의 굵은 파일. (default_font_paths 와 같은 자리의 글꼴의 굵기 700 얼굴, 데스크탑)
	pub default_bold_font_paths: Vec<PathBuf>,
	/// 대체 글꼴 후보 경로. (데스크탑, 비우면(기본) 원본 브라우저처럼 어느 글꼴에도 없는 글자를 운영체제가 고른 대체 글꼴로 그린다. 맥 CoreText, 윈도우 DirectWrite, 리눅스 fontconfig)
	/// - 주면 운영체제에 묻지 않고 등록된 어느 글꼴에도 없는 글자가 나올 때 앞에서부터 읽어 대체 폰트로 쓴다.
	///   색 이모지 글꼴(색 글리프 표가 있는 파일)은 이모지 표시 글자가 나올 때 먼저 읽고, 다른 글자 때문에는 마지막에 읽는다.
	pub fallback_font_paths: Vec<PathBuf>,
	/// 애셋 폴더 후보. (resolve_asset_path 가 앞에서부터 찾는다)
	pub asset_directory_paths: Vec<PathBuf>,
	/// 창 아이콘 PNG. (애셋 폴더 기준 상대 경로, 비우면 기본 아이콘)
	pub window_icon_path: String,
	/// 기본 폰트 파일 내용. (있으면 경로 후보보다 먼저 쓴다. 파일을 못 읽는 웹에서 미리 받아 넘긴다)
	pub default_font_bytes: Option<Vec<u8>>,
	/// 굵은 기본 폰트 파일 내용.
	pub default_bold_font_bytes: Option<Vec<u8>>,
	/// 웹에서 그릴 캔버스 id. (없으면 만들어 body 에 붙인다)
	pub canvas_id: String,
	/// 웹 기본 폰트 주소. (원본 defaultFontUrl. 웹에서 default_font_bytes 가 없으면 여기서 받아 기본 폰트로 쓴다. 빈 글이면 받지 않는다)
	/// - 기본값은 빈 글이다. (원본 기본값 DOSGothic 은 넣지 않는다) 아무 글꼴도 주지 않으면 원본처럼 브라우저 시스템 글꼴로 그린다.
	/// - 게임 글꼴을 쓰려면 이 주소나 default_font_bytes, FontAsset 으로 준다.
	/// - 데스크탑은 쓰지 않고 default_font_paths(비면 운영체제가 찾은 시스템 글꼴 사슬)를 본다.
	pub default_font_url: String,
	/// 웹에서 touchend 와 pointerup 도 user gesture 로 보고 오디오를 재개한다. (원본과 같이 기본은 끔)
	pub resume_audio_on_touch_end: bool,
	/// 웹에서 애셋 주소 앞에 붙일 것. (비우면 페이지 기준 상대 주소. 데스크탑은 asset_directory_paths 를 쓴다)
	pub asset_base_url: String,
	/// 창 크기가 바뀌면 캔버스를 창에 맞춘다. (원본처럼 기본은 끔. 켜면 visualViewport 크기에 맞추고 캔버스 비 상한을 건다. 끄면 웹은 페이지가 정한 캔버스 크기를 읽는다)
	/// 데스크탑 창은 캔버스가 창을 가득 채운 페이지와 같아, 끄면 창 크기 그대로이고 화면 키보드에 줄지 않으며 캔버스 비 상한도 걸지 않는다.
	/// 웹에서 끄면 캔버스의 CSS 크기(style 의 width, height)는 게임(페이지)이 정한다. 페이지가 CSS 크기를 주지 않았으면(보이는 크기가 화소 수를 따라가면) 엔진이 처음 읽은 크기를 CSS 크기로 넣어 고정한다. (화소 수를 맞출 때마다 화면 배율만큼 자라지 않게, 원본과 같다)
	pub auto_resize_on_window_resize: bool,
	/// 프레임이 끝난 뒤에도 그린 것을 캔버스에 남긴다. (원본 WebGL 컨텍스트 옵션 preserveDrawingBuffer, 켜면 프레임 첫머리에 색을 비우지 않아 지난 프레임 그림 위에 그린다.
	/// 웹은 컨텍스트 옵션으로 넘기고, 데스크탑은 다 그린 프레임을 떠 두었다가 다음 프레임 첫머리에 되그린다. platform/nativeframe/preserveddrawingbuffer.rs)
	pub preserve_drawing_buffer: bool,
	/// 캔버스(기본 프레임 버퍼)의 멀티샘플 안티에일리어싱(MSAA)을 켤지. (원본 antialias, 기본 true, 생성 때 정한다)
	/// - 끄면 도형과 3D 의 가장자리가 계단져 보이는 대신 고해상도 모바일에서 프레임마다 드는 리졸브 비용이 빠진다.
	/// - 웹은 WebGL 컨텍스트 속성 antialias 로 켬과 끔만 고르고 표본 수는 브라우저가 정한다. 데스크탑은 켜면 표본 4, 끄면 멀티샘플 없는 GL 설정을 고른다.
	/// - 후처리(PostProcessStack)가 자기 MSAA 판에 그리므로 그걸 쓰는 게임은 캔버스 antialias 를 false 로 짓는다.
	///   true 면 캔버스 자체가 MSAA 라 화면에 옮기는 패스와 UI 가 표본마다 섞여 값이 더 든다.
	///   (맥미니 2560x1440 툰 후처리 장면 GPU 처리량 6.89 → 6.49 ms, 끈 판 6.81 → 5.22 ms, 원본 같은 장면에서 잰 값)
	/// - 예: engine_configuration.antialias = false; (PostProcessStack 을 쓰는 게임)
	/// - false 는 처음 품질 항목 screen_msaa_sample_count 를 0 으로 덮어쓴 것과 같다. (quality_values 가 준 값이 이긴다)
	pub antialias: bool,
	/// GPU 메모리 셈(개발용)을 처음부터 켤지. (원본 trackGpuMemory, 기본 false, 생성 때 정한다) 끄면 GL 짓기와 크기 정하기 호출이 깃발 하나만 보고 지나가 프레임에 드는 일이 없다.
	/// - 켜면 엔진이 처음 짓는 자원까지 센다. 나중에 켜려면 Engine::enable_gpu_memory_tracking 이고 그 뒤에 지은 것부터 센다.
	/// - 예: engine_configuration.track_gpu_memory = true; (프로파일링 때)
	pub track_gpu_memory: bool,
	/// 프레임 프로파일러(개발용)를 처음부터 켤지. (원본 useFrameProfiler, 기본 false) 끄면 프레임마다 깃발 하나만 보고 지나가 화면과 동작이 그대로다.
	/// - 켜면 최근 120 프레임의 프레임 간격, CPU 시간(update, draw 갈래), GPU 시간과 이름 붙은 GPU 범위를 모아 화면 오른쪽 위에 보이고 Engine::read_frame_profile 로 읽는다.
	/// - 데스크탑은 환경 변수 VANILLA_PROFILE, 웹은 주소의 ?profile 로도 켜진다. (값이 0 이면 켜지 않는다) 나중에 켜려면 Engine::set_frame_profiler_enabled(true).
	/// - 예: engine_configuration.use_frame_profiler = true; (기기마다 병목 재기)
	pub use_frame_profiler: bool,
	/// 화면 키보드: 글자 입력칸이 포커스된 동안 가로가 같고 세로만 줄었으면 크기를 그대로 둔다. (auto_resize_on_window_resize 일 때,
	/// 데스크탑은 크롬 윈도우처럼 터치 키보드가 visualViewport 를 줄인다. 맥과 리눅스는 크롬처럼 줄지 않는다)
	pub ignore_virtual_keyboard_resize: bool,
	/// 캔버스의 가로세로 비 상한. (창이 그보다 길쭉하면 캔버스를 줄여 창의 가운데에 둔다, 0 이면 제한 없음)
	pub max_canvas_aspect_ratio: f64,
	/// 캔버스 가로 나누기 세로의 하한. (원본 minCanvasAspectRatio, 0 이면 제한 없음, 기본 0)
	/// - auto_resize_on_window_resize 로 맞출 때 창이 그보다 세로로 길면 캔버스의 세로를 그 비까지 줄여 창의 가운데에 둔다. (남는 곳은 바탕)
	/// - max_canvas_aspect_ratio 는 긴 쪽 나누기 짧은 쪽이라 가로로 길든 세로로 길든 같은 비까지 받는다. 이 값은 세로로 긴 창만 막는다. 둘 다 정하면 둘 다 건다.
	/// - 예: engine_configuration.min_canvas_aspect_ratio = 1.0; (캔버스가 세로로 길어지지 않게, 가로 화면 게임)
	pub min_canvas_aspect_ratio: f64,
	/// 글꼴이 늦게 받아지면 그 글꼴로 구운 글자 가운데 그 글꼴의 글자 범위에 든 것만 버려 다시 굽게 할지. (원본 rebakeTextOnFontLoad, 원본처럼 기본 끔)
	/// 끄면 받기 전에 다른 글꼴로 구운 글자는 캐시에서 밀려날 때까지 그대로 남는다. (글자 범위로 나눈 글꼴 조각을 그때그때 받는 프로젝트가 켠다)
	pub rebake_text_on_font_load: bool,
	/// 문서 언어. (웹 판 index.html 의 html lang 자리, Document::get_language. 비우면 데스크탑은 빈 글이고 웹은 페이지가 적어 둔 그대로)
	pub document_language: String,
	/// 문서의 meta. ((이름, content) 목록, 웹 판 index.html 의 head 의 meta 자리. Document::get_meta_content, BuildInfo 가 build-version 을 읽는다)
	/// - 데스크탑 배포 빌드는 웹 판이 index.html 에 적는 판을 여기에 넣는다. (build.rs 의 rustc-env 를 env! 로 읽는 것 같은 것) 웹에서도 비어 있지 않으면 문서에 쓴다.
	pub document_meta_list: Vec<(String, String)>,
	/// 3D 색 공간. (원본 colorSpace, 기본 Gamma, 생성 때 정한다. Linear 면 툰 렌더러, 후처리, 화면 바깥선, GLB 읽기가 선형 공간에서 빛을 셈한다, colorspace.rs 머리말)
	/// - 2D(Graphic 의 2D 묶음, 글자, UI)는 어느 값이든 감마 공간에서 합성한다.
	pub color_space: ColorSpace,
	/// 처음 품질 단계. (원본 qualityLevel, None 이면 엔진 기본 QualityLevel::Medium 이 지금 엔진의 처음 값이다)
	/// - 엔진이 이 단계로 품질 설정(Engine::get_quality_settings)을 짓는다. 실행 중에는 품질 설정의 set_level 로 바꾼다.
	/// - 게임이 '처음 값은 최고' 를 원하면 처음 실행 때 set_level 로 고른다.
	/// - 예: engine_configuration.quality_level = Some(QualityLevel::High);
	pub quality_level: Option<QualityLevel>,
	/// 처음 덮어쓸 품질 항목. (원본 qualityValues, 처음 빈 목록) 단계 값 위에 항목만 덮어쓴다.
	/// - antialias 가 false 면 ScreenMsaaSampleCount(0) 을 덮어쓴 것과 같고, 여기에 ScreenMsaaSampleCount 를 주면 그 값이 이긴다.
	/// - 예: engine_configuration.quality_values = vec![QualityValue::RenderScale(0.75)];
	pub quality_values: Vec<QualityValue>,
	/// 화면 MSAA 길. (원본 screenMsaaPath, ScreenMsaaPath::Canvas 가 기본, 생성 때 정한다)
	/// - 기본이 Canvas 인 까닭: 안드로이드 크롬은 antialias 캔버스를 타일 안에서 싸게 풀지만 엔진 화면 판은 그 길을 못 써 더 비쌀 수 있어(짐작, 안 잼), 실기기로 재기 전에는 창과 캔버스의 속성과 동작을 지금과 같게 둔다. (두 엔진 같은 기본)
	/// - Canvas 는 처음 screen_msaa_sample_count 로 창의 멀티샘플(데스크탑 GL 설정, 웹 캔버스 antialias)을 정하고, 실행 중 바꾸면 다음 실행부터 걸린다. (Graphic::is_screen_msaa_restart_pending)
	/// - Engine 은 실행 중 바꾼 screen_msaa_sample_count 가 다음 프레임부터 걸린다. 바라는 표본 수가 창(캔버스)과 다르면 엔진이 화면 판(멀티샘플 렌더버퍼)에 그려 프레임 끝에 창으로 푼다.
	///   웹은 원본처럼 캔버스를 antialias 없이 짓고, 데스크탑은 창을 처음 표본 수로 지어 같은 수일 때는 창에 바로 그린다. (맥 GL 은 같은 4 표본이어도 창과 렌더버퍼의 가장자리 화소가 달라 기본 화면을 지키려고)
	/// - 실행 중 화면 MSAA 를 바꾸는 게임이 Engine 을 고른다. 예: engine_configuration.screen_msaa_path = ScreenMsaaPath::Engine; (설정 화면에서 MSAA 를 바로 바꾸는 게임)
	pub screen_msaa_path: ScreenMsaaPath,
}

impl EngineConfiguration {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 기본 설정. (기준 해상도 1280x720, StretchShort, 제목 vanilla-engine, 창 크기 0(기준 해상도), 크기 바꾸기 켬, 수직 동기 켬, 최대 FPS 0(제한 없음), 개발자 도구 켬, 캔버스 id mainCanvas, 안티에일리어싱 켬, 나머지는 끔이거나 빈 값)
	//==============================================================================
	pub fn new() -> EngineConfiguration {
		EngineConfiguration {
			reference_resolution_size: Vector2::create(1280.0, 720.0),
			view_scale_mode: ViewScaleMode::StretchShort,
			title: String::from(DEFAULT_ENGINE_TITLE),
			window_size: Vector2::zero(),
			is_window_size_physical: false,
			is_resizable: true,
			use_statistics: false,
			use_dev_tools: true,
			maximum_frame_per_second: 0.0,
			use_vertical_sync: true,
			default_font_paths: Vec::new(),
			default_bold_font_paths: Vec::new(),
			fallback_font_paths: Vec::new(),
			asset_directory_paths: Vec::new(),
			window_icon_path: String::new(),
			default_font_bytes: None,
			default_bold_font_bytes: None,
			canvas_id: String::from("mainCanvas"),
			default_font_url: String::new(),
			resume_audio_on_touch_end: false,
			asset_base_url: String::new(),
			auto_resize_on_window_resize: false,
			preserve_drawing_buffer: false,
			antialias: true,
			track_gpu_memory: false,
			use_frame_profiler: false,
			ignore_virtual_keyboard_resize: false,
			max_canvas_aspect_ratio: 0.0,
			min_canvas_aspect_ratio: 0.0,
			rebake_text_on_font_load: false,
			document_language: String::new(),
			document_meta_list: Vec::new(),
			color_space: ColorSpace::Gamma,
			quality_level: None,
			quality_values: Vec::new(),
			screen_msaa_path: ScreenMsaaPath::Canvas,
		}
	}
}

impl Default for EngineConfiguration {
	//==============================================================================
	/// 기본값. (EngineConfiguration::new 와 같다)
	//==============================================================================
	fn default() -> EngineConfiguration {
		EngineConfiguration::new()
	}
}

//==============================================================================
/// 페이지 이벤트. (플랫폼이 엔진에 알리고, 엔진이 리스너에 그 자리에서 넘긴다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEvent {
	/// 페이지가 가려짐. (다른 탭, 앱 전환, 창이 가려짐)
	Hidden,
	/// 페이지가 다시 보임.
	Visible,
	/// 창이 포커스를 잃음. (blur)
	Blurred,
	/// 창이 포커스를 얻음. (focus)
	Focused,
	/// 창을 누름. (pointerdown, 포커스를 알리지 않아도 누르면 창은 포커스를 가진 것이다)
	PointerDown,
	/// 포인터가 잠김. (set_pointer_locked(true) 가 받아들여짐, 커서는 숨고 멈추며 마우스 이동량만 들어온다)
	PointerLocked,
	/// 포인터 잠금이 풀림. (set_pointer_locked(false), 사용자가 Esc 로 풂, 창이 포커스를 잃음)
	PointerUnlocked,
	/// 전체 화면이 됨. (set_window_mode(WindowMode::Fullscreen) 가 받아들여짐, 운영체제가 바꾼 것도. 웹은 fullscreenchange)
	FullscreenEntered,
	/// 전체 화면에서 나옴. (set_window_mode(WindowMode::Windowed), 사용자가 Esc 나 운영체제 단추로 나감)
	FullscreenExited,
	/// 플랫폼 서비스에 로그인한 사용자가 게임 밖에서 바뀜. (로그아웃, 다른 사용자로 바뀜, PlatformService::take_user_changed. 지금 사용자는 PlatformService::get_signed_in_user)
	UserChanged,
}

/// 페이지 이벤트 리스너. (엔진은 약한 참조로 들어, 리스너를 버리면 더 부르지 않는다)
pub type PageEventListener = Rc<RefCell<dyn FnMut(PageEvent)>>;

//==============================================================================
/// 창 방식. (원본 WindowMode, Engine::set_window_mode, Engine::get_window_mode)
/// - Windowed: 창. (웹은 브라우저 창 안의 페이지)
/// - Fullscreen: 경계 없는 전체 화면. (창이 모니터를 덮는다, 모니터 해상도는 바꾸지 않는다)
/// - ExclusiveFullscreen: 배타 전체 화면. (모니터의 해상도와 주사율을 바꾸고 혼자 쓴다, 유니티 FullScreenMode.ExclusiveFullScreen. 데스크탑만, 웹은 경계 없는 전체 화면이 된다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
	/// 창.
	Windowed,
	/// 경계 없는 전체 화면.
	Fullscreen,
	/// 배타 전체 화면. (모니터의 해상도와 주사율을 바꾼다)
	ExclusiveFullscreen,
}

//==============================================================================
/// 모니터가 받는 해상도와 주사율. (Engine::read_monitor_mode_list, Engine::set_exclusive_fullscreen, 유니티 Resolution)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorMode {
	/// 너비. (물리 픽셀)
	pub width: u32,
	/// 높이. (물리 픽셀)
	pub height: u32,
	/// 주사율. (Hz, 모르면 0)
	pub refresh_rate: f64,
}

//==============================================================================
/// 그래픽 컨텍스트 이벤트. (원본 GraphicContextEvent, 엔진이 리스너에 그 자리에서 넘긴다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicContextEvent {
	/// 그래픽 컨텍스트를 잃음. (웹은 GPU 메모리 부족, 드라이버 재설정, 백그라운드 회수. 끼운 그래픽 장치로 도는 데스크탑은 드라이버를 새로 깔거나 GPU 가 재설정되거나 외장 GPU 를 뽑았을 때. 잃은 동안 엔진은 그리지 않고 씬 갱신만 한다)
	Lost,
	/// 컨텍스트가 되살아나 엔진이 기본 자원을 다시 지음. (게임이 지은 GL 객체와 3D 렌더러, 렌더 타겟은 죽었으니 이때 다시 짓는다)
	Restored,
}

/// 그래픽 컨텍스트 이벤트 리스너. (엔진은 약한 참조로 들어, 리스너를 버리면 더 부르지 않는다)
pub type GraphicContextEventListener = Rc<RefCell<dyn FnMut(GraphicContextEvent)>>;

//==============================================================================
/// 그래픽 오류 갈래. (원본 GraphicErrorKind, GraphicError 의 kind)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicErrorKind {
	/// 셰이더 프로그램을 짓지 못함. (컴파일이나 링크 실패, 같은 프로그램은 다시 알리지 않고 짓지도 않는다. 컨텍스트를 잃은 탓의 실패는 알리지 않는다)
	ShaderBuildFailed,
}

//==============================================================================
/// 그래픽 오류. (원본의 { kind, name, error })
///
/// # 예제
/// 그래픽 오류를 만들어 갈래와 이름 읽기
/// ```rust
/// use vanilla::{GraphicError, GraphicErrorKind};
///
/// let error = GraphicError {
/// 	kind: GraphicErrorKind::ShaderBuildFailed,
/// 	name: String::from("ScreenEffect.blur"),
/// 	error: String::from("link failed"),
/// };
/// assert_eq!(error.kind, GraphicErrorKind::ShaderBuildFailed);
/// assert_eq!(error.name, "ScreenEffect.blur");
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]

pub struct GraphicError {
	/// 오류 갈래.
	pub kind: GraphicErrorKind,
	/// 짓지 못한 것의 이름. (툰 렌더러는 "ToonRenderer.머티리얼 이름", 화면 효과는 "ScreenEffect.패스 이름")
	pub name: String,
	/// 실패한 까닭. (셰이더 정보 로그)
	pub error: String,
}

/// 그래픽 오류 리스너. (엔진은 약한 참조로 들어, 리스너를 버리면 더 부르지 않는다)
pub type GraphicErrorListener = Rc<RefCell<dyn FnMut(&GraphicError)>>;

/// 검증용 화면 저장을 받는 함수. (그 프레임을 다 그린 화면의 PNG 바이트, 원본은 PNG data URL)
pub type FrameCaptureHandler = Box<dyn FnOnce(&[u8])>;

//==============================================================================
/// 프레임 시작에 할 글꼴 일. (Graphic 이 있어야 한다)
//==============================================================================
enum PendingFontOperation {
	/// 이름, 얼굴 열쇠.
	Unregister(String, String),
	/// 이름, 얼굴 열쇠의 차례.
	Order(String, Vec<String>),
	ClearTextCache,
}

//==============================================================================
/// 엔진.
/// - 설정으로 만들고 run 에 첫 씬을 넘겨 돌린다. 씬의 훅은 &Engine 을 받아 매니저(시간, 뷰, 입력, 오디오, 커서)와 그래픽(get_graphic, 데스크탑 주 스레드는 Engine::new 직후부터)을 꺼내 쓴다.
///
/// # 예제
/// 첫 씬으로 엔진 돌리기 (examples/quickstart.rs)
/// ```rust,no_run
/// use vanilla::{Engine, EngineConfiguration, Scene, SceneBase, Vector2};
///
/// struct MainScene {
/// 	scene_base: SceneBase,
/// }
///
/// impl Scene for MainScene {
/// 	fn get_scene_base(&self) -> &SceneBase {
/// 		&self.scene_base
/// 	}
///
/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
/// 		&mut self.scene_base
/// 	}
/// }
///
/// let mut engine_configuration = EngineConfiguration::new();
/// engine_configuration.auto_resize_on_window_resize = true;
/// engine_configuration.reference_resolution_size = Vector2::create(1280.0, 720.0);
/// let engine = Engine::new(engine_configuration);
/// let main_scene = MainScene {
/// 	scene_base: SceneBase::new(),
/// };
/// if let Err(error) = engine.run(Box::new(main_scene)) {
/// 	eprintln!("{}", error);
/// 	std::process::exit(1);
/// }
/// ```
///
/// run 전에 엔진을 만들어 매니저와 설정 다루기 (데스크탑 주 스레드는 숨긴 창과 그래픽이 이미 있다)
/// ```rust
/// use vanilla::{Engine, EngineConfiguration};
///
/// let engine = Engine::new(EngineConfiguration::new());
/// assert_eq!(engine.get_frame_number(), 0);
/// assert!(!engine.get_version_string().is_empty());
/// engine.get_time_manager_mut().set_time_scale(0.5);
/// assert_eq!(engine.get_time_manager().get_time_scale(), 0.5);
/// engine.set_maximum_frame_per_second(30.0);
/// assert_eq!(engine.get_maximum_frame_per_second(), 30.0);
/// assert_eq!(engine.get_canvas().is_some(), engine.get_graphic().is_some());
/// ```
//==============================================================================
pub struct Engine {
	/// 3D 색 공간. (EngineConfiguration::color_space, 생성 때 정하고 바뀌지 않는다. 그래픽을 내어 준 동안에도 읽게 엔진이 따로 든다)
	color_space: ColorSpace,
	engine_configuration: RefCell<EngineConfiguration>,
	time_manager: RefCell<TimeManager>,
	view_manager: RefCell<ViewManager>,
	input_manager: RefCell<InputManager>,
	pointer_cursor: RefCell<PointerCursor>,
	audio_manager: RefCell<AudioManager>,
	pub(crate) platform_window: RefCell<Option<PlatformWindow>>,
	pub(crate) frame_number: Cell<u64>,
	version: Version,
	is_exit_requested: Cell<bool>,
	/// 플랫폼 서비스. (끼우지 않았으면 None, set_platform_service)
	platform_service: RefCell<Option<Box<dyn PlatformService>>>,
	/// 그래픽. (플랫폼이 GL 컨텍스트를 만든 뒤 attach_graphic 으로 넣는다. 그리기 함수와 with_graphic 에 내어 준 동안은 비어 있다)
	graphic: RefCell<Option<Graphic>>,
	/// 재고 있는 GPU 처리량. (없으면 None, measure_gpu_throughput)
	gpu_throughput_measurement: RefCell<Option<GpuThroughputMeasurement>>,
	/// 엔진 루프가 한 번이라도 돌았는지. (measure_gpu_throughput 은 루프가 돈 뒤에만)
	has_loop_started: Cell<bool>,
	/// 찍기 모드인지. (EngineRunner 가 찍기 요청을 읽었으면 참. 시각, 난수, 툰 몸 변형 짓기를 실행마다 같게 한다)
	is_capture_time_step_fixed: Cell<bool>,
	/// 프레임 번호마다 화면 저장을 받을 함수. (request_frame_capture)
	frame_capture_handler_map: RefCell<std::collections::HashMap<u64, Vec<FrameCaptureHandler>>>,
	/// 다음 프레임 첫머리에 캔버스와 뷰 영역을 다시 맞춰 달라고 했는지. (resize)
	pub(crate) is_resize_requested: Cell<bool>,
	pending_scene_list: RefCell<Vec<Box<dyn Scene>>>,
	is_unload_all_scenes_requested: Cell<bool>,
	pending_font_registration_list: RefCell<Vec<(String, FontFaceDescriptors, FontLoadHandle)>>,
	/// 글꼴 얼굴 지우기, 차례 정하기, 구운 글자 비우기 부탁. (Graphic 이 있는 프레임 시작에 한다)
	pending_font_operation_list: RefCell<Vec<PendingFontOperation>>,
	pending_default_font_handle: RefCell<Option<AssetLoadHandle>>,
	platform: RefCell<Platform>,
	/// 개발 정보 글이 차지한 영역. (원본 #statisticsTextRect, 배경 판은 앞 프레임의 영역으로 그린다. 너비는 늘기만 한다)
	statistics_text_rect: Cell<Rect>,
	next_scene_number: Cell<u64>,
	pending_unload_scene_id_list: RefCell<Vec<SceneId>>,
	/// 불러온(create 를 부른) 씬의 핸들. (불러온 차례, get_all_loaded_scenes)
	loaded_scene_id_list: RefCell<Vec<SceneId>>,
	is_page_hidden: Cell<bool>,
	/// 포인터가 실제로 잠겨 있는지. (PointerLocked, PointerUnlocked 페이지 이벤트가 적는다)
	is_pointer_locked: Cell<bool>,
	/// 전체 화면인지. (FullscreenEntered, FullscreenExited 페이지 이벤트가 적는다)
	is_fullscreen: Cell<bool>,
	page_event_listener_list: RefCell<Vec<Weak<RefCell<dyn FnMut(PageEvent)>>>>,
	graphic_context_event_listener_list: RefCell<Vec<Weak<RefCell<dyn FnMut(GraphicContextEvent)>>>>,
	graphic_error_listener_list: RefCell<Vec<Weak<RefCell<dyn for<'a> FnMut(&'a GraphicError)>>>>,
	/// 떠 있거나 기다리는 질문 창. (맨 앞 것이 떠 있다)
	modal_dialog_list: RefCell<std::collections::VecDeque<crate::core::modaldialog::ModalDialog>>,
	/// 개발자 도구에서 고를 노드. (크롬 문맥 메뉴의 검사 자리, 그 노드를 가진 씬의 DevTools 가 꺼낸다)
	dev_tools_inspect_request: std::cell::Cell<Option<crate::core::node::nodetree::NodeId>>,
	/// 전역 LOD 배율. (LodGroup 의 화면 높이 비율에 곱한다, 기본 1)
	lod_bias: Cell<f64>,
	/// 전역 뿌리기 밀도 배율. (Foliage3D 가 읽는다, 기본 1)
	foliage_density_scale: Cell<f64>,
	/// 전역 LOD 배율이 품질 항목 LodBias 를 따르는지. (처음 따름, set_lod_bias 를 부르면 끈다)
	is_lod_bias_quality_following: Cell<bool>,
	/// LOD 배율을 마지막으로 따른 품질 설정 바뀜 차례 번호. (None 이면 다음 프레임 머리에 다시 건다)
	applied_lod_bias_quality_change_serial: Cell<Option<u64>>,
	/// 전역 뿌리기 밀도 배율이 품질 항목 FoliageDensityScale 을 따르는지. (처음 따름, set_foliage_density_scale 을 부르면 끈다)
	is_foliage_density_quality_following: Cell<bool>,
	/// 밀도 배율을 마지막으로 따른 품질 설정의 바뀜 차례 번호.
	applied_foliage_density_quality_change_serial: Cell<Option<u64>>,
	/// async 작업의 실행기. (EngineRunner 가 프레임마다 폴링한다)
	pub(crate) task_executor: TaskExecutor,
	/// 씬 내리기가 끝나면 풀 Promise. (unload_scene_async 는 그 씬, unload_all_scenes_async 는 그때의 모든 씬)
	pending_unload_resolver_list: RefCell<Vec<(Option<SceneId>, PromiseResolver<()>)>>,
	/// 품질 설정. (EngineConfiguration 의 quality_level, quality_values 로 짓는다, 원본 #qualitySettings)
	quality_settings: RefCell<QualitySettings>,
	/// 엔진이 그래픽에 마지막으로 건 품질 설정 바뀜 차례 번호. (원본 #appliedQualityChangeSerial)
	applied_quality_change_serial: Cell<u64>,
}

impl Engine {
	//==============================================================================
	/// 생성.
	/// - 매니저(시간, 뷰, 입력, 커서, 오디오)를 만들고 문서 언어와 meta 를 설정대로 둔다.
	/// - 데스크탑 주 스레드에서는 원본 생성자처럼 그래픽도 짓는다. (이벤트 루프와 숨긴 창, GL 컨텍스트를 만들고 run 이 그 창을 보인다. GL 을 지을 수 없거나 주 스레드가 아니면 run 이 창을 열 때 짓는다) 웹은 run 이 캔버스를 잡을 때 짓는다.
	///
	/// # 인자
	/// - `engine_configuration`: 엔진 설정. (엔진이 소유한다, get_engine_configuration 으로 읽는다)
	///
	/// # 돌려줌
	/// 새 엔진. (프레임 번호 1, 씬 없음. 프로그램 끝까지 사는 자리에 두어 &'static 으로 주고, 전역 엔진이 된다)
	//==============================================================================
	pub fn new(engine_configuration: EngineConfiguration) -> &'static Engine {
		let reference_resolution_size = engine_configuration.reference_resolution_size;
		let view_scale_mode = engine_configuration.view_scale_mode;
		let color_space = engine_configuration.color_space;
		// 처음 품질 값. (antialias false 는 화면 MSAA 0 을 덮어쓴 것과 같고, quality_values 가 준 값이 이긴다)
		let mut initial_quality_value_list = Vec::new();
		if !engine_configuration.antialias {
			initial_quality_value_list.push(QualityValue::ScreenMsaaSampleCount(0));
		}
		initial_quality_value_list.extend_from_slice(&engine_configuration.quality_values);
		let quality_settings = QualitySettings::new(engine_configuration.quality_level.unwrap_or_default(), &initial_quality_value_list);
		if engine_configuration.track_gpu_memory {
			crate::core::gpumemorytracker::enable();
		}
		let is_frame_profiler_requested = engine_configuration.use_frame_profiler;
		crate::platform::document::apply_engine_configuration(&engine_configuration.document_language, &engine_configuration.document_meta_list);
		// 찍기 모드면 실행마다 같은 화면을 찍게 엔진 난수에 고정 씨앗을 준다. (씬을 만들기 전, 원본 requestFrameCapturesFromUrl 과 같다)
		let is_capture_mode = CaptureRequest::create_from_environment().is_some();
		if is_capture_mode {
			crate::base::math::set_random_seed(CAPTURE_RANDOM_SEED);
		}
		let engine = Engine {
			color_space,
			engine_configuration: RefCell::new(engine_configuration),
			time_manager: RefCell::new(TimeManager::new()),
			view_manager: RefCell::new(ViewManager::new(reference_resolution_size, view_scale_mode)),
			input_manager: RefCell::new(InputManager::new()),
			pointer_cursor: RefCell::new(PointerCursor::new()),
			audio_manager: RefCell::new(AudioManager::new()),
			platform_window: RefCell::new(None),
			graphic: RefCell::new(None),
			frame_number: Cell::new(0),
			version: ENGINE_VERSION,
			is_exit_requested: Cell::new(false),
			platform_service: RefCell::new(None),
			gpu_throughput_measurement: RefCell::new(None),
			has_loop_started: Cell::new(false),
			is_capture_time_step_fixed: Cell::new(is_capture_mode),
			frame_capture_handler_map: RefCell::new(std::collections::HashMap::new()),
			is_resize_requested: Cell::new(false),
			pending_scene_list: RefCell::new(Vec::new()),
			is_unload_all_scenes_requested: Cell::new(false),
			pending_font_registration_list: RefCell::new(Vec::new()),
			pending_font_operation_list: RefCell::new(Vec::new()),
			pending_default_font_handle: RefCell::new(None),
			platform: RefCell::new(Platform::new()),
			statistics_text_rect: Cell::new(Rect::zero()),
			next_scene_number: Cell::new(0),
			pending_unload_scene_id_list: RefCell::new(Vec::new()),
			loaded_scene_id_list: RefCell::new(Vec::new()),
			is_page_hidden: Cell::new(false),
			is_pointer_locked: Cell::new(false),
			is_fullscreen: Cell::new(false),
			page_event_listener_list: RefCell::new(Vec::new()),
			graphic_context_event_listener_list: RefCell::new(Vec::new()),
			graphic_error_listener_list: RefCell::new(Vec::new()),
			modal_dialog_list: RefCell::new(std::collections::VecDeque::new()),
			dev_tools_inspect_request: std::cell::Cell::new(None),
			lod_bias: Cell::new(1.0),
			foliage_density_scale: Cell::new(1.0),
			is_lod_bias_quality_following: Cell::new(true),
			applied_lod_bias_quality_change_serial: Cell::new(None),
			is_foliage_density_quality_following: Cell::new(true),
			applied_foliage_density_quality_change_serial: Cell::new(None),
			task_executor: TaskExecutor::new(),
			pending_unload_resolver_list: RefCell::new(Vec::new()),
			quality_settings: RefCell::new(quality_settings),
			applied_quality_change_serial: Cell::new(0),
		};
		// 데스크탑: 원본 생성자처럼 지금 그래픽을 짓는다. (주 스레드면 이벤트 루프와 숨긴 창, GL 컨텍스트를 만들고 run 은 그 창을 보인다. 못 지으면 지금처럼 run 이 짓는다)
		// 엔진은 지우지 않는다. 프로그램 끝까지 사는 자리에 두고 전역 엔진으로 적어, 만든 직후부터 Engine::get_engine 이 이 엔진을 준다.
		let engine = crate::core::globalengine::install_global_engine(engine);
		#[cfg(not(target_arch = "wasm32"))]
		if let Some(graphic) = crate::platform::prepare_graphic(engine) {
			engine.attach_graphic(graphic);
		}
		// 프레임 프로파일러. (앞 엔진이 켠 것은 잊고, 설정이나 VANILLA_PROFILE, 웹 ?profile 이 켠다. 값이 0 이면 켜지 않는다)
		crate::core::frameprofiler::reset();
		if is_frame_profiler_requested || is_frame_profiler_requested_by_environment() {
			engine.set_frame_profiler_enabled(true);
		}
		engine
	}

	//==============================================================================
	/// 전역 엔진. (원본 static Engine.getEngine(), 마지막으로 만든 엔진)
	/// - 엔진은 처음 한 번 만들고 지우지 않는다. Engine::new 가 프로그램 끝까지 사는 자리에 두므로 &'static Engine 을 준다. (언리얼 GEngine, 고도 Engine 싱글톤과 같은 꼴)
	/// - Engine::new 직후부터 어디서나 꺼낸다: 씬 함수(load, tick, draw 같은), 컴포넌트 tick 과 draw, 위젯 콜백, 페이지 이벤트 리스너, async 작업 안.
	///   씬 함수가 받은 engine 인자와 같은 엔진이다.
	/// - 엔진의 공개 함수는 모두 &self 다. (고치는 칸은 안쪽 가변성) 매니저의 get_x_mut 으로 받은 것을 쥔 채 같은 매니저를 또 빌리면 함수 이름을 적은 패닉으로 멈춘다.
	/// - 엔진을 만든 스레드가 아닌 스레드에서 부르면 Err(OtherThread), 엔진을 만든 적이 없으면 Err(NotCreated) 다.
	///
	/// # 돌려줌
	/// 꺼낸 엔진, 못 꺼내면 그 까닭.
	///
	/// # 예제
	/// 엔진을 받지 않는 함수에서 전역 엔진 꺼내기
	/// ```rust
	/// use vanilla::{Component, ComponentBase, ComponentContext, Engine, EngineConfiguration, NodeTree};
	///
	/// fn read_frame_number() -> u64 {
	/// 	let engine = Engine::get_engine().unwrap();
	/// 	engine.get_frame_number()
	/// }
	///
	/// struct FrameReader {
	/// 	component_base: ComponentBase,
	/// 	frame_number: u64,
	/// }
	///
	/// #[vanilla::reflect]
	/// impl FrameReader {}
	///
	/// #[vanilla::reflect]
	/// impl Component for FrameReader {
	/// # 	fn get_component_base(&self) -> &ComponentBase {
	/// # 		&self.component_base
	/// # 	}
	/// # 	fn get_component_base_mut(&mut self) -> &mut ComponentBase {
	/// # 		&mut self.component_base
	/// # 	}
	/// # 	fn get_component_type(&self) -> &'static str {
	/// # 		"FrameReader"
	/// # 	}
	/// 	fn tick(&mut self, _context: &mut ComponentContext, _time_delta: f64) {
	/// 		self.frame_number = read_frame_number();
	/// 	}
	/// }
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// assert!(std::ptr::eq(Engine::get_engine().unwrap(), engine));
	/// let mut node_tree = NodeTree::new();
	/// let root_id = node_tree.get_root_id();
	/// let reader_id = node_tree.create_child(root_id, "reader");
	/// node_tree[reader_id].add_component(FrameReader {
	/// 	component_base: ComponentBase::new(),
	/// 	frame_number: u64::MAX,
	/// });
	/// node_tree.tick(engine, 0.016);
	/// let frame_number = node_tree[reader_id].get_component::<FrameReader>().unwrap().frame_number;
	/// assert_eq!(frame_number, engine.get_frame_number());
	/// ```
	//==============================================================================
	pub fn get_engine() -> Result<&'static crate::core::engine::Engine, crate::core::globalengine::EngineAccessError> {
		crate::core::globalengine::get_global_engine()
	}

	//==============================================================================
	/// 이 엔진의 &'static. (엔진은 Engine::new 만 짓고, 지을 때 프로그램 끝까지 사는 자리에 두어 지우지 않는다)
	//==============================================================================
	pub(crate) fn as_static(&self) -> &'static Engine {
		// SAFETY: Engine 은 칸이 비공개라 크레이트 밖에서 지을 수 없고, 크레이트 안에서는 Engine::new 만 짓는다.
		// Engine::new 는 지은 엔진을 Box::leak 으로 놓아 지우지 않고 &'static Engine 만 내준다. &mut Engine 이나 Engine 값을 내주는 길이 없어
		// 옮기거나 바꿔치우거나 지울 수도 없다. 그래서 모든 &Engine 은 프로그램 끝까지 사는 엔진을 가리킨다.
		unsafe { &*(self as *const Engine) }
	}

	//==============================================================================
	/// 개발자 도구로 노드 검사하기 부탁. (크롬 문맥 메뉴의 검사 자리. 그 노드를 가진 씬의 DevTools 가 다음 tick 에 열고 고른다)
	///
	/// # 인자
	/// - `node_id`: 검사할 노드. (앞서 부탁한 노드는 바꾼다)
	//==============================================================================
	pub fn request_dev_tools_inspect(&self, node_id: crate::core::node::nodetree::NodeId) {
		self.dev_tools_inspect_request.set(Some(node_id));
	}

	//==============================================================================
	/// 검사 부탁 꺼내기. (그 노드가 node_tree 에 있을 때만 꺼낸다)
	//==============================================================================
	pub(crate) fn take_dev_tools_inspect_request(&self, node_tree: &crate::core::node::nodetree::NodeTree) -> Option<crate::core::node::nodetree::NodeId> {
		let node_id = self.dev_tools_inspect_request.get()?;
		if !node_tree.contains(node_id) {
			return None;
		}
		self.dev_tools_inspect_request.set(None);
		Some(node_id)
	}

	//==============================================================================
	/// 알림 창. (window.alert 자리, 원본 engine.alert 와 같다, 확인만 있다. 손잡이는 확인하면 끝난다)
	/// - 엔진이 그린 창을 띄우고, 닫힐 때까지 씬을 갱신하지 않는다. (웹과 데스크탑 같다, core/modaldialog.rs)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	///
	/// # 돌려줌
	/// 질문 창 손잡이. (확인하면 끝난다)
	//==============================================================================
	pub fn alert(&self, message: &str) -> ModalDialogHandle {
		self.show_modal_dialog(ModalDialogKind::Alert, message, "")
	}

	//==============================================================================
	/// 확인 창. (window.confirm 자리, 원본 engine.confirm 과 같다, 손잡이의 is_confirmed 가 원본 Promise 의 값)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	///
	/// # 돌려줌
	/// 질문 창 손잡이. (확인이나 취소로 답하면 끝난다)
	//==============================================================================
	pub fn confirm(&self, message: &str) -> ModalDialogHandle {
		self.show_modal_dialog(ModalDialogKind::Confirm, message, "")
	}

	//==============================================================================
	/// 입력 창. (window.prompt(message, default) 자리, 원본 engine.prompt 와 같다, 손잡이의 get_prompt_text 가 원본 Promise 의 값, 취소는 None)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	/// - `default_value`: 입력 칸에 처음 넣어 둘 글. (모두 고른 채로 초점을 받는다)
	///
	/// # 돌려줌
	/// 질문 창 손잡이. (확인이나 취소로 답하면 끝난다)
	//==============================================================================
	pub fn prompt(&self, message: &str, default_value: &str) -> ModalDialogHandle {
		self.show_modal_dialog(ModalDialogKind::Prompt, message, default_value)
	}

	//==============================================================================
	/// 알림 창을 띄우고 닫힐 때 풀리는 Promise. (원본 engine.alertAsync)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	///
	/// # 돌려줌
	/// 창이 닫히면 풀리는 Promise.
	//==============================================================================
	pub fn alert_async(&self, message: &str) -> Promise<()> {
		let (alert_promise, alert_resolver) = Promise::create();
		self.alert(message).set_callback(move |_result| {
			alert_resolver.resolve(());
		});
		alert_promise
	}

	//==============================================================================
	/// 확인 창을 띄우고 답하면 풀리는 Promise. (원본 engine.confirmAsync)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	///
	/// # 돌려줌
	/// 답하면 풀리는 Promise. (확인이면 true, 취소면 false)
	///
	/// # 예제
	/// 엔진 작업에서 물어보고 답에 따라 끝내기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn ask_exit(engine: &Engine) {
	/// 	engine.spawn_task(|mut engine_context| async move {
	/// 		let is_confirmed = engine_context.with(|engine| engine.confirm_async("Exit?")).await;
	/// 		if is_confirmed {
	/// 			engine_context.with(|engine| engine.exit_application());
	/// 		}
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn confirm_async(&self, message: &str) -> Promise<bool> {
		let (confirm_promise, confirm_resolver) = Promise::create();
		self.confirm(message).set_callback(move |result| {
			confirm_resolver.resolve(matches!(result, crate::core::modaldialog::ModalDialogResult::Confirmed(_)));
		});
		confirm_promise
	}

	//==============================================================================
	/// 입력 창을 띄우고 답하면 풀리는 Promise. (원본 engine.promptAsync, 취소는 원본 null 자리의 None)
	///
	/// # 인자
	/// - `message`: 창에 보일 글.
	/// - `default_value`: 입력 칸에 처음 넣어 둘 글.
	///
	/// # 돌려줌
	/// 답하면 풀리는 Promise. (확인이면 입력한 글, 취소면 None)
	//==============================================================================
	pub fn prompt_async(&self, message: &str, default_value: &str) -> Promise<Option<String>> {
		let (prompt_promise, prompt_resolver) = Promise::create();
		self.prompt(message, default_value).set_callback(move |result| {
			let prompt_text = match result {
				crate::core::modaldialog::ModalDialogResult::Confirmed(text) => {
					Some(text.clone())
				}
				crate::core::modaldialog::ModalDialogResult::Cancelled => {
					None
				}
			};
			prompt_resolver.resolve(prompt_text);
		});
		prompt_promise
	}

	//==============================================================================
	/// 질문 창 띄우기. (목록 끝에 더한다)
	//==============================================================================
	fn show_modal_dialog(&self, kind: ModalDialogKind, message: &str, default_value: &str) -> ModalDialogHandle {
		let handle = ModalDialogHandle::create_pending();
		self.modal_dialog_list.borrow_mut().push_back(crate::core::modaldialog::ModalDialog::new(kind, message, default_value, handle.clone()));
		handle
	}

	//==============================================================================
	/// 질문 창이 떠 있는지. (떠 있는 동안 엔진은 씬을 갱신하지 않는다)
	///
	/// # 돌려줌
	/// 떠 있거나 기다리는 질문 창이 있으면 true.
	//==============================================================================
	pub fn is_modal_dialog_open(&self) -> bool {
		!self.modal_dialog_list.borrow().is_empty()
	}

	//==============================================================================
	/// 맨 앞 질문 창 꺼내기. (갱신하는 동안 엔진을 함께 빌리려고 꺼냈다가 put_back_front_modal_dialog 로 돌려놓는다)
	//==============================================================================
	pub(crate) fn take_front_modal_dialog(&self) -> Option<crate::core::modaldialog::ModalDialog> {
		self.modal_dialog_list.borrow_mut().pop_front()
	}

	//==============================================================================
	/// 맨 앞 질문 창 돌려놓기.
	//==============================================================================
	pub(crate) fn put_back_front_modal_dialog(&self, modal_dialog: crate::core::modaldialog::ModalDialog) {
		self.modal_dialog_list.borrow_mut().push_front(modal_dialog);
	}

	//==============================================================================
	/// 맨 앞 질문 창.
	//==============================================================================
	#[track_caller]
	pub(crate) fn get_front_modal_dialog_mut(&self) -> Option<RefMut<'_, crate::core::modaldialog::ModalDialog>> {
		RefMut::filter_map(crate::core::globalengine::borrow_engine_field_mut(&self.modal_dialog_list, "Engine::get_front_modal_dialog_mut", "질문 창 목록"), |modal_dialog_list| modal_dialog_list.front_mut()).ok()
	}

	//==============================================================================
	/// 시작.
	/// - 데스크탑: 창을 닫거나 exit_application 을 부를 때까지 돌아오지 않는다.
	/// - 웹: 캔버스와 WebGL2 를 잡고 request_animation_frame 을 걸어 둔 뒤 바로 돌아온다.
	///
	/// # 인자
	/// - `scene`: 첫 씬. (load_scene 으로 불러온다)
	///
	/// # 돌려줌
	/// 정상으로 끝나면 Ok. (데스크탑은 창이 닫혀 이벤트 루프가 끝날 때, 웹은 프레임을 걸어 둔 뒤 바로) 이벤트 루프나 창, GL 컨텍스트를 만들지 못하는 등 플랫폼이 실패하면 Err(까닭).
	//==============================================================================
	pub fn run(&'static self, scene: Box<dyn Scene>) -> Result<(), String> {
		self.has_loop_started.set(true);
		platform::run(EngineRunner::new(self, scene))
	}

	//==============================================================================
	/// 씬 불러오기. (이번 프레임이 끝난 뒤 목록에 더한다. unload_scene 에 넘길 핸들을 돌려준다)
	/// - 목록에 더할 때 create 를 부르고 루트를 뷰 크기로 맞춘 뒤 load 를 부른다. 맡긴 애셋과 작업이 다 끝나고 0.3 초 뒤 initialize 를 부른다.
	///
	/// # 인자
	/// - `scene`: 불러올 씬. (엔진이 소유한다)
	///
	/// # 돌려줌
	/// 그 씬의 핸들. (1 부터 매긴다)
	//==============================================================================
	pub fn load_scene(&self, mut scene: Box<dyn Scene>) -> SceneId {
		self.next_scene_number.set(self.next_scene_number.get() + 1);
		let scene_id = SceneId(self.next_scene_number.get());
		scene.get_scene_base_mut().set_scene_id(scene_id);
		self.pending_scene_list.borrow_mut().push(scene);
		scene_id
	}

	//==============================================================================
	/// 씬 하나 내리기. (이번 프레임이 끝난 뒤 finalize, unload 를 부르고, unload 가 맡긴 작업이 끝나면 목록에서 뺀다. 없는 핸들이면 아무것도 하지 않는다)
	/// - 핸들(SceneId)이나 원본처럼 씬(씬 공통 상태 &SceneBase)을 받는다.
	/// - 그 씬의 작업이 남았으면 다 끝날 때까지 씬 값을 살려 두고, 다 끝나면 destroy 를 부르고 버린다.
	///
	/// # 인자
	/// - `scene`: 내릴 씬의 핸들(SceneId)이나 씬 공통 상태(&SceneBase).
	///
	/// # 예제
	/// 씬 스스로 내리기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene, SceneBase, Vector2};
	///
	/// struct PopupScene {
	/// 	scene_base: SceneBase,
	/// }
	///
	/// impl Scene for PopupScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn touch_release(&mut self, _view_input_position: Vector2) {
	/// 		let engine = Engine::get_engine().unwrap();
	/// 		engine.unload_scene(&self.scene_base);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn unload_scene(&self, scene: impl Into<SceneId>) {
		self.pending_unload_scene_id_list.borrow_mut().push(scene.into());
	}

	//==============================================================================
	/// 모든 씬 내리기. (이번 프레임이 끝난 뒤, load_scene 과 같이 부르면 내린 다음 불러온다)
	//==============================================================================
	pub fn unload_all_scenes(&self) {
		self.is_unload_all_scenes_requested.set(true);
	}

	//==============================================================================
	/// 씬 불러오기. (원본 await SceneManager.loadScene(scene), initialize 까지 끝나면 그 씬의 핸들로 풀리는 Promise 를 돌려준다)
	/// - 불러오기는 load_scene 과 같다. 같은 프레임에 create 전에 그 씬을 내리면 풀리지 않는다. (create 뒤에 내리면 initialize 까지 마치고 풀린다)
	///
	/// # 인자
	/// - `scene`: 불러올 씬. (엔진이 소유한다)
	///
	/// # 돌려줌
	/// initialize 가 끝나면 그 씬의 핸들로 풀리는 Promise.
	///
	/// # 예제
	/// 다음 씬을 불러 다 되면 지금 씬 내리기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene, SceneId};
	///
	/// fn change_scene(engine: &Engine, current_scene_id: SceneId, next_scene: Box<dyn Scene>) {
	/// 	engine.spawn_task(move |mut engine_context| async move {
	/// 		let next_scene_id = engine_context.with(|engine| engine.load_scene_async(next_scene)).await;
	/// 		engine_context.with(|engine| engine.unload_scene_async(current_scene_id)).await;
	/// 		println!("{:?}", next_scene_id);
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn load_scene_async(&self, mut scene: Box<dyn Scene>) -> Promise<SceneId> {
		let (load_promise, load_resolver) = Promise::create();
		scene.get_scene_base_mut().add_load_resolver(load_resolver);
		self.load_scene(scene);
		load_promise
	}

	//==============================================================================
	/// 씬 하나 내리기. (원본 await SceneManager.unloadScene(scene), 내리기가 끝나면 풀리는 Promise 를 돌려준다. 없는 핸들이어도 풀린다)
	/// - 이번 프레임 끝에 finalize, unload 를 부르고, unload 가 track_task 로 맡긴 작업까지 끝나면 목록에서 뺀 뒤 푼다.
	///
	/// # 인자
	/// - `scene`: 내릴 씬의 핸들(SceneId)이나 씬 공통 상태(&SceneBase).
	///
	/// # 돌려줌
	/// 내리기가 끝나면 풀리는 Promise.
	//==============================================================================
	pub fn unload_scene_async(&self, scene: impl Into<SceneId>) -> Promise<()> {
		let scene_id = scene.into();
		let (unload_promise, unload_resolver) = Promise::create();
		self.unload_scene(scene_id);
		self.pending_unload_resolver_list.borrow_mut().push((Some(scene_id), unload_resolver));
		unload_promise
	}

	//==============================================================================
	/// 모든 씬 내리기. (원본 await SceneManager.unloadAllScenes(), 그때의 모든 씬의 내리기가 끝나면 풀리는 Promise 를 돌려준다)
	///
	/// # 돌려줌
	/// 그때 불러와 있던 모든 씬의 내리기가 끝나면 풀리는 Promise.
	//==============================================================================
	pub fn unload_all_scenes_async(&self) -> Promise<()> {
		let (unload_promise, unload_resolver) = Promise::create();
		self.unload_all_scenes();
		self.pending_unload_resolver_list.borrow_mut().push((None, unload_resolver));
		unload_promise
	}

	//==============================================================================
	/// 엔진 작업 맡기기. (씬과 따로 사는 async 작업, 작업 함수가 받은 EngineContext 의 with 안에서 엔진을 빌린다)
	/// - 원본 async 함수를 부를 때처럼 이 자리에서 첫 await 까지 돌고, 남은 것은 깨어날 때마다 프레임의 폴링 차례에 돈다.
	/// - 돌려준 손잡이로 끝났는지 묻거나 await 한다.
	///
	/// # 인자
	/// - `task_function`: EngineContext 를 받아 퓨처를 돌려주는 함수. (보통 `|mut engine_context| async move { ... }`, 퓨처는 Send 가 아니어도 된다)
	///
	/// # 돌려줌
	/// 작업 손잡이. (첫 구간에서 끝났으면 이미 끝난 손잡이)
	///
	/// # 예제
	/// 첫 await 까지는 맡기는 자리에서 돈다
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let task_handle = engine.spawn_task(|mut engine_context| async move {
	/// 	engine_context.with(|engine| {
	/// 		engine.set_maximum_frame_per_second(30.0);
	/// 	});
	/// });
	/// assert!(task_handle.is_finished());
	/// assert_eq!(engine.get_maximum_frame_per_second(), 30.0);
	/// ```
	//==============================================================================
	pub fn spawn_task<F, TaskFuture>(&self, task_function: F) -> TaskHandle
	where
		F: FnOnce(EngineContext) -> TaskFuture,
		TaskFuture: Future<Output = ()> + 'static,
	{
		task::spawn_engine_task(self.as_static(), task_function)
	}

	//==============================================================================
	/// 씬 작업 맡기기. (그 씬의 async 작업, 작업 함수가 받은 SceneContext 의 with 안에서 그 씬(S 타입)과 엔진을 빌린다)
	/// - 원본 async 함수 안에서 this 를 쓰는 자리다. 원본처럼 이 자리에서 첫 await 까지 돌고, 남은 것은 깨어날 때마다 프레임의 폴링 차례에 돈다.
	///   (첫 구간의 with_graphic 도 엔진의 그래픽을 준다. 그리기 함수 안에서 맡기면 그 함수가 인자로 그래픽을 쥐고 있어 None 이다)
	/// - 씬을 내려도 원본처럼 이어 돈다. (씬 값은 작업이 다 끝날 때까지 산다) load_scene 전의 씬이면 첫 구간만 돌고 버린다.
	/// - 불러오기 작업이면 load 에서 씬의 track_task 로 맡겨 끝날 때까지 initialize 를 미룬다. (unload 에서 맡기면 내리기 끝을 미룬다)
	///
	/// # 인자
	/// - `scene`: 작업을 맡기는 씬. (보통 훅 안의 self)
	/// - `task_function`: `SceneContext<S>` 를 받아 퓨처를 돌려주는 함수. (보통 `|mut scene_context| async move { ... }`)
	///
	/// # 돌려줌
	/// 작업 손잡이. (track_task 에 넘기거나 await 한다)
	///
	/// # 예제
	/// 씬 작업에서 애셋을 기다려 씬에 넣기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene, SceneBase, SceneContext};
	///
	/// struct StageScene {
	/// 	scene_base: SceneBase,
	/// 	stage_bytes: Vec<u8>,
	/// }
	///
	/// impl Scene for StageScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn load(&mut self, engine: &Engine) {
	/// 		let task_handle = engine.spawn_scene_task(self, |mut scene_context: SceneContext<StageScene>| async move {
	/// 			let load_handle = scene_context.with(|_scene, engine| engine.request_asset_bytes("examples/assets/scenedocument.scene.json"));
	/// 			let stage_bytes = load_handle.await.map(|bytes| bytes.to_vec()).unwrap_or_default();
	/// 			scene_context.with(|scene, _engine| {
	/// 				scene.stage_bytes = stage_bytes;
	/// 			});
	/// 		});
	/// 		self.scene_base.track_task(&task_handle);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn spawn_scene_task<S, F, TaskFuture>(&self, scene: &mut S, task_function: F) -> TaskHandle
	where
		S: Scene + 'static,
		F: FnOnce(SceneContext<S>) -> TaskFuture,
		TaskFuture: Future<Output = ()> + 'static,
	{
		task::spawn_scene_task(self.as_static(), scene, task_function)
	}

	//==============================================================================
	/// 엔진 작업을 다음 폴링 차례로 맡기기. (&Engine 만 있는 자리, 컴포넌트 문맥처럼. 다음 프레임의 폴링 차례에 처음 돈다)
	///
	/// # 인자
	/// - `task_function`: EngineContext 를 받아 퓨처를 돌려주는 함수.
	///
	/// # 돌려줌
	/// 작업 손잡이. (다음 폴링 차례 전에는 끝나지 않은 손잡이)
	///
	/// # 예제
	/// 맡긴 자리에서는 돌지 않는다
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let task_handle = engine.spawn_deferred_task(|_engine_context| async move {});
	/// assert!(!task_handle.is_finished());
	/// ```
	//==============================================================================
	pub fn spawn_deferred_task<F, TaskFuture>(&self, task_function: F) -> TaskHandle
	where
		F: FnOnce(EngineContext) -> TaskFuture,
		TaskFuture: Future<Output = ()> + 'static,
	{
		task::spawn_deferred_engine_task(&self.task_executor, task_function)
	}

	//==============================================================================
	/// 씬 작업을 다음 폴링 차례로 맡기기. (&Engine 과 &씬만 있는 자리, 다음 프레임의 폴링 차례에 처음 돈다)
	/// - 그 씬이 다음 폴링 차례에 불러온 씬 목록에도 살려 둔 씬 목록에도 없으면 작업을 버린다.
	///
	/// # 인자
	/// - `scene`: 작업을 맡기는 씬.
	/// - `task_function`: `SceneContext<S>` 를 받아 퓨처를 돌려주는 함수.
	///
	/// # 돌려줌
	/// 작업 손잡이. (다음 폴링 차례 전에는 끝나지 않은 손잡이)
	//==============================================================================
	pub fn spawn_deferred_scene_task<S, F, TaskFuture>(&self, scene: &S, task_function: F) -> TaskHandle
	where
		S: Scene + 'static,
		F: FnOnce(SceneContext<S>) -> TaskFuture,
		TaskFuture: Future<Output = ()> + 'static,
	{
		let scene_id = SceneId::from(scene.get_scene_base());
		task::spawn_deferred_scene_task(&self.task_executor, scene_id, task_function)
	}

	//==============================================================================
	/// 불러온 모든 씬의 핸들. (원본 SceneManager.getAllLoadedScenes, 불러온 차례, 로딩 중인 씬도 든다)
	/// - 원본은 씬 객체를 돌려준다. 러스트 판은 씬마다 &Engine 을 받아 도는 동안 다른 씬을 빌릴 수 없어서 핸들을 돌려준다.
	///   load_scene 한 프레임이 끝나 create 가 불린 씬부터 들고, 내린 씬은 빠진다.
	///
	/// # 돌려줌
	/// 불러온 씬의 핸들 목록. (불러온 차례)
	//==============================================================================
	#[track_caller]
	pub fn get_all_loaded_scenes(&self) -> Ref<'_, [SceneId]> {
		Ref::map(crate::core::globalengine::borrow_engine_field(&self.loaded_scene_id_list, "Engine::get_all_loaded_scenes", "불러온 씬 목록"), |loaded_scene_id_list| loaded_scene_id_list.as_slice())
	}

	//==============================================================================
	/// 애셋 경로 찾기. (설정의 애셋 폴더 후보에서 처음 있는 것, 없으면 첫 후보 기준)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로.
	///
	/// # 돌려줌
	/// 파일이 있는 첫 후보 폴더의 경로. (어디에도 없으면 첫 후보 기준 경로, 후보가 없으면 상대 경로 그대로)
	//==============================================================================
	pub fn resolve_asset_path(&self, relative_path: &str) -> PathBuf {
		for asset_directory_path in &self.engine_configuration.borrow().asset_directory_paths {
			let candidate_path = asset_directory_path.join(relative_path);
			if crate::platform::assetfile::has_file(&candidate_path) {
				return candidate_path;
			}
		}
		match self.engine_configuration.borrow().asset_directory_paths.first() {
			Some(first_asset_directory_path) => {
				first_asset_directory_path.join(relative_path)
			}
			None => {
				PathBuf::from(relative_path)
			}
		}
	}

	//==============================================================================
	/// 이미지 애셋 읽기. (원본 new ImageAsset() + load(path), 데스크탑은 그 자리에서 읽는다)
	/// - "data:" 주소도 받는다. (주소의 형으로 푼다)
	/// - 웹은 그 자리에서 읽고 풀 수 없어 늘 Err 다. (원본처럼 브라우저가 비동기로 푼다, ImageAsset::load 나 AssetLoader 를 쓴다)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소.
	///
	/// # 돌려줌
	/// 읽은 이미지. 파일을 못 읽거나 풀지 못하면 Err(까닭).
	///
	/// # 예제
	/// 저장소의 아틀라스 그림 읽기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let image = engine.load_image("examples/assets/atlas/icons.png").unwrap();
	/// assert!(image.get_width() > 0);
	/// assert!(engine.load_image("examples/assets/missing.png").is_err());
	/// ```
	//==============================================================================
	pub fn load_image(&self, relative_path: &str) -> Result<Rc<Image>, String> {
		if crate::base::dataurl::is_data_url(relative_path) {
			let data_url = crate::base::dataurl::parse_data_url(relative_path).ok_or_else(|| String::from("이미지 읽기 실패 (data: 주소를 풀 수 없습니다)"))?;
			return Image::load_from_memory_with_mime_type(&data_url.bytes, &data_url.mime_type);
		}
		let image_path = self.resolve_asset_path(relative_path);
		Image::load(&image_path)
	}

	//==============================================================================
	/// 애셋 바이트 부탁. (애셋들의 load 가 부른다)
	/// - 데스크탑: 애셋 폴더 후보에서 파일을 찾아 그 자리에서 읽고 끝낸다.
	/// - 웹: asset_base_url + 상대 경로를 fetch 하고, 받으면 끝낸다. (그 사이 프레임은 계속 돈다)
	/// - "data:" 주소는 원본 fetch 처럼 주소 그대로 푼다. (데스크탑은 그 자리에서 base/dataurl.rs 로 풀고 형을 응답 형으로 둔다, 웹은 기준 주소를 붙이지 않고 fetch)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소.
	///
	/// # 돌려줌
	/// 읽기 손잡이. (읽히면 바이트, 실패하면 까닭을 든다. await 할 수 있다)
	///
	/// # 예제
	/// 파일과 data: 주소 읽기 (데스크탑은 그 자리에서 끝난다)
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let load_handle = engine.request_asset_bytes("examples/assets/atlas/icons.json");
	/// assert!(load_handle.is_loaded());
	/// let data_load_handle = engine.request_asset_bytes("data:text/plain,hello");
	/// assert_eq!(data_load_handle.get_bytes().unwrap().as_slice(), b"hello");
	/// assert!(engine.request_asset_bytes("examples/assets/missing.json").is_failed());
	/// ```
	//==============================================================================
	pub fn request_asset_bytes(&self, relative_path: &str) -> AssetLoadHandle {
		self.request_asset_bytes_with_cache(relative_path, false)
	}

	//==============================================================================
	/// 애셋 바이트 부탁. (is_no_cache 면 웹은 브라우저 캐시를 쓰지 않고 다시 확인한다, 원본 TextAsset.setNoCache)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소.
	/// - `is_no_cache`: true 면 웹은 브라우저 캐시를 쓰지 않는다. (데스크탑은 늘 파일을 읽어 상관없다)
	///
	/// # 돌려줌
	/// 읽기 손잡이.
	//==============================================================================
	pub fn request_asset_bytes_with_cache(&self, relative_path: &str, is_no_cache: bool) -> AssetLoadHandle {
		let load_handle = AssetLoadHandle::create_pending(relative_path);
		self.request_asset_bytes_into_with_cache(relative_path, &load_handle, is_no_cache);
		load_handle
	}

	//==============================================================================
	/// 애셋 바이트 부탁. (이미 만든 읽기 손잡이를 끝낸다. AssetLoader 가 미리 나눠 준 손잡이를 차례가 오면 채울 때 쓴다)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소.
	/// - `load_handle`: 끝낼 읽기 손잡이. (AssetLoadHandle::create_pending 으로 만든 것)
	///
	/// # 예제
	/// 미리 나눠 준 손잡이를 나중에 채우기
	/// ```rust
	/// use vanilla::{AssetLoadHandle, Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let load_handle = AssetLoadHandle::create_pending("examples/assets/atlas/icons.json");
	/// assert!(!load_handle.is_finished());
	/// engine.request_asset_bytes_into("examples/assets/atlas/icons.json", &load_handle);
	/// assert!(load_handle.is_loaded());
	/// ```
	//==============================================================================
	pub fn request_asset_bytes_into(&self, relative_path: &str, load_handle: &AssetLoadHandle) {
		self.request_asset_bytes_into_with_cache(relative_path, load_handle, false);
	}

	//==============================================================================
	/// 애셋 바이트 부탁의 몸통. (data: 주소, 데스크탑 애셋 폴더, 웹 기준 주소)
	//==============================================================================
	fn request_asset_bytes_into_with_cache(&self, relative_path: &str, load_handle: &AssetLoadHandle, is_no_cache: bool) {
		#[cfg(not(target_arch = "wasm32"))]
		{
			if crate::base::dataurl::is_data_url(relative_path) {
				match crate::base::dataurl::parse_data_url(relative_path) {
					Some(data_url) => {
						load_handle.set_content_type(Some(data_url.mime_type));
						load_handle.finish(Ok(data_url.bytes));
					}
					None => {
						load_handle.finish(Err(String::from("애셋 읽기 실패 (data: 주소를 풀 수 없습니다)")));
					}
				}
				return;
			}
			let asset_location = self.resolve_asset_path(relative_path).to_string_lossy().into_owned();
			platform::request_asset_bytes(asset_location, load_handle.clone(), is_no_cache);
		}
		#[cfg(target_arch = "wasm32")]
		{
			platform::request_asset_bytes(self.create_asset_url(relative_path), load_handle.clone(), is_no_cache);
		}
	}

	//==============================================================================
	/// 웹 애셋 주소. (asset_base_url + 상대 경로, data: 주소는 그대로)
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn create_asset_url(&self, relative_path: &str) -> String {
		if crate::base::dataurl::is_data_url(relative_path) {
			return relative_path.to_string();
		}
		format!("{}{}", self.engine_configuration.borrow().asset_base_url, relative_path)
	}

	//==============================================================================
	/// 글꼴 바이트가 오면 이름으로 등록해 달라고 맡기기. (FontAsset 이 부른다. 등록은 프레임 시작에 한다, 올리면 끝나는 손잡이를 돌려준다)
	///
	/// # 인자
	/// - `family`: 글꼴 이름. (글자를 그릴 때 쓰는 이름)
	/// - `is_bold`: true 면 굵기 700 얼굴, false 면 400 얼굴로 올린다.
	/// - `load_handle`: 글꼴 파일 바이트의 읽기 손잡이.
	///
	/// # 돌려줌
	/// 글꼴 목록에 올리면(또는 받기나 올리기에 실패하면) 끝나는 손잡이.
	//==============================================================================
	pub fn register_font_when_loaded(&self, family: &str, is_bold: bool, load_handle: AssetLoadHandle) -> FontLoadHandle {
		self.register_font_face_when_loaded(family, FontFaceDescriptors::create_with_bold(is_bold), load_handle)
	}

	//==============================================================================
	/// 글꼴 얼굴 바이트가 오면 서술자(굵기, 기울기, 글자 범위)대로 이름 아래에 올려 달라고 맡기기. (원본 new FontFace(family, url, descriptors) + document.fonts.add)
	/// - 서술자의 source_key 가 비었으면 읽기 손잡이의 경로를 쓴다.
	/// - 돌려준 손잡이는 글꼴 목록에 올리면(또는 받기나 올리기에 실패하면) 끝난다. (원본 await fontFace.load() 와 document.fonts.add 자리)
	///
	/// # 인자
	/// - `family`: 글꼴 이름.
	/// - `font_face_descriptors`: 굵기, 기울기, 글자 범위, 얼굴 열쇠. (열쇠가 비었으면 읽기 손잡이의 경로)
	/// - `load_handle`: 글꼴 파일 바이트의 읽기 손잡이.
	///
	/// # 돌려줌
	/// 글꼴 목록에 올리면(또는 받기나 올리기에 실패하면) 끝나는 손잡이.
	//==============================================================================
	pub fn register_font_face_when_loaded(&self, family: &str, mut font_face_descriptors: FontFaceDescriptors, load_handle: AssetLoadHandle) -> FontLoadHandle {
		if font_face_descriptors.source_key.is_empty() {
			font_face_descriptors.source_key = load_handle.get_asset_path().to_string();
		}
		let font_load_handle = FontLoadHandle::new(load_handle);
		self.pending_font_registration_list.borrow_mut().push((family.to_string(), font_face_descriptors, font_load_handle.clone()));
		font_load_handle
	}

	//==============================================================================
	/// 글꼴 얼굴 지우기 맡기기. (원본 document.fonts.delete, 열쇠는 등록할 때의 source_key 또는 경로)
	/// - 아직 바이트를 기다리는 같은 얼굴의 등록은 바로 뺀다. (이름은 대소문자를 가리지 않는다) 지우기는 다음 프레임 시작에 한다.
	///
	/// # 인자
	/// - `family`: 글꼴 이름.
	/// - `source_key`: 지울 얼굴의 열쇠.
	//==============================================================================
	pub fn unregister_font_face(&self, family: &str, source_key: &str) {
		self.pending_font_registration_list.borrow_mut().retain(|(pending_family, font_face_descriptors, _)| !(pending_family.eq_ignore_ascii_case(family) && font_face_descriptors.source_key == source_key));
		self.pending_font_operation_list.borrow_mut().push(PendingFontOperation::Unregister(family.to_string(), source_key.to_string()));
	}

	//==============================================================================
	/// 한 이름의 얼굴 차례 정하기 맡기기. (얼굴 열쇠 목록, 뒤가 먼저 그린다, TextStringTextureCache.set_font_face_order)
	///
	/// # 인자
	/// - `family`: 글꼴 이름.
	/// - `source_key_list`: 얼굴 열쇠 목록. (뒤의 얼굴이 먼저 그린다, 다음 프레임 시작에 건다)
	//==============================================================================
	pub fn set_font_face_order(&self, family: &str, source_key_list: Vec<String>) {
		self.pending_font_operation_list.borrow_mut().push(PendingFontOperation::Order(family.to_string(), source_key_list));
	}

	//==============================================================================
	/// 구운 글자 모두 버리기 맡기기. (원본 textStringTextureCache.clear, 다음 프레임 시작에)
	//==============================================================================
	pub fn clear_text_cache(&self) {
		self.pending_font_operation_list.borrow_mut().push(PendingFontOperation::ClearTextCache);
	}

	//==============================================================================
	/// 아직 바이트가 오지 않은 글꼴 얼굴 수. (UI 글꼴이 기다릴 때 본다)
	///
	/// # 돌려줌
	/// 등록을 기다리는 글꼴 얼굴 수. (바이트를 기다리는 것과 다음 프레임 시작에 올릴 것)
	//==============================================================================
	pub fn get_pending_font_face_count(&self) -> usize {
		self.pending_font_registration_list.borrow().len()
	}

	//==============================================================================
	/// 오디오 애셋 읽기. (원본 new AudioAsset() + load(path), 애셋 폴더 기준 경로나 "data:" 주소)
	/// - 데스크탑: 그 자리에서 읽고 디코딩한다. 실패하면 Err. data: 주소는 형을 보지 않고 바이트를 내용으로 가려 푼다. (원본 decodeAudioData 와 같다)
	/// - 웹: fetch 와 디코딩을 걸어 두고 바로 애셋을 돌려준다. 끝나면 is_loaded() 가 참이 된다. (실패는 get_load_error())
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소.
	///
	/// # 돌려줌
	/// 오디오 애셋. 데스크탑은 읽기나 디코딩에 실패하면 Err(까닭). (웹은 그 자리에서 실패한 것만 Err)
	///
	/// # 예제
	/// 소리 파일을 읽어 길이 보기 (데스크탑은 그 자리에서 디코딩한다)
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let audio_asset = engine.load_audio_asset("tests/assets/audio/wav_s16_stereo.wav").unwrap();
	/// assert!(audio_asset.is_loaded());
	/// assert!(audio_asset.get_duration() > 0.0);
	/// assert!(engine.load_audio_asset("tests/assets/audio/missing.wav").is_err());
	/// ```
	//==============================================================================
	pub fn load_audio_asset(&self, relative_path: &str) -> Result<Rc<AudioAsset>, String> {
		let audio_asset = Rc::new(AudioAsset::new());
		if let Some(load_error) = audio_asset.load_from_asset(self, relative_path).get_load_error() {
			return Err(load_error);
		}
		Ok(audio_asset)
	}

	//==============================================================================
	/// 오디오 애셋 경로 풀기. (데스크탑은 애셋 폴더 후보에서 찾은 경로, 웹은 asset_base_url + 상대 경로, 웹의 data: 주소는 그대로)
	///
	/// # 인자
	/// - `relative_path`: 애셋 폴더 기준 상대 경로.
	///
	/// # 돌려줌
	/// 읽을 경로. (웹은 주소를 경로 꼴에 담는다)
	//==============================================================================
	pub fn resolve_audio_asset_path(&self, relative_path: &str) -> PathBuf {
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.resolve_asset_path(relative_path)
		}
		#[cfg(target_arch = "wasm32")]
		{
			PathBuf::from(self.create_asset_url(relative_path))
		}
	}

	//==============================================================================
	/// 오디오 컨텍스트 재개. (focus, visibilitychange 같은 user gesture 가 아닌 복귀. gesture 전이면 아무것도 하지 않는다)
	//==============================================================================
	pub fn resume(&self) {
		let audio_manager = self.get_audio_manager();
		audio_manager.resume_context();
	}

	//==============================================================================
	/// user gesture (click / touch / keydown) 핸들러.
	/// AudioManager 에 user gesture 발생을 알리고 컨텍스트 재개를 시도한다.
	//==============================================================================
	pub fn resume_on_user_gesture(&self) {
		let audio_manager = self.get_audio_manager();
		audio_manager.mark_user_gesture();
		audio_manager.resume_context();
	}

	//==============================================================================
	/// 종료 요청. (원본 exitApplication, 데스크탑은 이번 프레임 뒤 창을 닫고, 웹은 원본처럼 Capacitor App.exitApp 이나 window.close 를 시도하고 프레임을 멈춘다)
	//==============================================================================
	pub fn exit_application(&self) {
		self.is_exit_requested.set(true);
		platform::exit_application();
	}

	//==============================================================================
	/// 플랫폼 서비스 끼우기. (출시처와 기기의 계정, 도전 과제, 클라우드 세이브)
	/// - 앞에 끼운 것이 있으면 먼저 끝낸다. 시작에 실패하면 끼우지 않고, 게임은 플랫폼 서비스 없이 그대로 돈다.
	/// - 끼운 것은 프레임마다 갱신되고, 데스크탑은 창이 닫힐 때 엔진이 끝낸다.
	///
	/// # 인자
	/// - `platform_service`: 끼울 플랫폼 서비스.
	///
	/// # 돌려줌
	/// 시작했으면 Ok(()). 못 했으면 Err(까닭).
	///
	/// # 예제
	/// 직접 지은 플랫폼 서비스 끼우기
	/// ```rust,no_run
	/// use vanilla::{Engine, PlatformService};
	///
	/// struct StorePlatformService;
	///
	/// impl PlatformService for StorePlatformService {
	/// 	fn get_name(&self) -> &str {
	/// 		"store"
	/// 	}
	/// }
	///
	/// fn attach(engine: &Engine) {
	/// 	if let Err(error) = engine.set_platform_service(Box::new(StorePlatformService)) {
	/// 		println!("{}", error);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn set_platform_service(&self, mut platform_service: Box<dyn PlatformService>) -> Result<(), PlatformServiceError> {
		self.remove_platform_service();
		platform_service.initialize()?;
		*self.platform_service.borrow_mut() = Some(platform_service);
		Ok(())
	}

	//==============================================================================
	/// 플랫폼 서비스 빼기. (끝내고 버린다, 끼운 것이 없으면 아무것도 하지 않는다)
	//==============================================================================
	pub fn remove_platform_service(&self) {
		let platform_service = self.platform_service.borrow_mut().take();
		if let Some(mut platform_service) = platform_service {
			platform_service.shutdown();
		}
	}

	//==============================================================================
	/// 플랫폼 서비스 갱신. (프레임마다 한 번. 로그인한 사용자가 게임 밖에서 바뀌었으면 PageEvent::UserChanged 를 알린다)
	//==============================================================================
	pub(crate) fn update_platform_service(&self) {
		let is_user_changed = self.with_platform_service(|platform_service| {
			platform_service.update();
			platform_service.take_user_changed()
		});
		// 리스너가 서비스를 빌릴 수 있게 놓은 뒤에 알린다.
		if is_user_changed == Some(true) {
			self.dispatch_page_event(PageEvent::UserChanged);
		}
	}

	//==============================================================================
	/// 플랫폼 서비스 쓰기. (함수 안에서는 플랫폼 서비스를 다시 꺼내지 않는다)
	///
	/// # 인자
	/// - `service_function`: 끼운 플랫폼 서비스를 받을 함수.
	///
	/// # 돌려줌
	/// 함수가 돌려준 값. (끼운 것이 없으면 None)
	///
	/// # 예제
	/// 도전 과제 풀기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn unlock(engine: &Engine) {
	/// 	engine.with_platform_service(|service| {
	/// 		service.set_achievement_progress("1", 100);
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn with_platform_service<R>(&self, service_function: impl FnOnce(&mut dyn PlatformService) -> R) -> Option<R> {
		let mut platform_service = self.platform_service.borrow_mut();
		platform_service.as_mut().map(|platform_service| service_function(platform_service.as_mut()))
	}

	//==============================================================================
	/// 바깥 주소 열기. (원본 Engine.openUrl)
	/// - 웹은 window.open(주소, "_blank", "noopener") 로 새 탭에 연다. 사용자 입력(누름, 탭, 키) 처리 안에서 부를 때만 열린다. 브라우저의 팝업 차단 규칙이다. 입력과 상관없이(타이머, 프레임) 부르면 막혀 열리지 않는다.
	/// - 데스크탑은 운영체제의 기본 프로그램으로 연다. (맥 `open`, 윈도우 ShellExecuteW, 리눅스 xdg-open)
	/// - 열 수 있는 것은 http, https, mailto, tel 뿐이다. 그 밖의 꼴(javascript:, file: 같은)은 열지 않고 false.
	///
	/// # 인자
	/// - `url`: 열 주소. (http, https, mailto, tel)
	///
	/// # 돌려줌
	/// 열기를 운영체제나 브라우저에 넘겼으면 true. (주소가 맞지 않거나 넘기지 못하면 false)
	///
	/// # 예제
	/// 열 수 없는 꼴은 false
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// assert!(!engine.open_url("javascript:alert(1)"));
	/// assert!(!engine.open_url("file:///etc/passwd"));
	/// ```
	//==============================================================================
	pub fn open_url(&self, url: &str) -> bool {
		platform::open_url(url)
	}

	//==============================================================================
	/// 현지 시각 읽기. (원본 Engine.readLocalTime, 지금에서 분 오프셋만큼 더한 때를 이 기계의 시간대로 본 달력 시각)
	/// - 웹은 Date, 맥과 리눅스는 localtime_r, 윈도우는 SystemTimeToTzSpecificLocalTime 이다. 더한 때의 일광 절약 시간까지 반영한다.
	///
	/// # 인자
	/// - `minute_offset`: 지금에 더할 분. (음수는 과거, 0 이면 지금)
	///
	/// # 돌려줌
	/// 현지 시각. (해, 달 1 에서 12, 날, 시, 분, 초, 요일 0 이 일요일)
	///
	/// # 예제
	/// 한 시간 뒤는 한 시간 앞과 두 시간 차이
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let now = engine.read_local_time(0.0);
	/// assert!(now.hour < 24 && now.minute < 60 && (1..=12).contains(&now.month));
	/// let later = engine.read_local_time(120.0);
	/// let earlier = engine.read_local_time(-120.0);
	/// assert_ne!((later.day, later.hour), (earlier.day, earlier.hour));
	/// ```
	//==============================================================================
	pub fn read_local_time(&self, minute_offset: f64) -> platform::LocalTime {
		if self.is_capture_time_step_fixed.get() {
			// 찍기 모드는 지금 대신 2026-01-01 12:00:00 에 엔진 시각(프레임 번호 x 1/60 초)을 더한 때를 시간대 없이 UTC 달력으로 본다. (원본과 같다)
			let capture_milliseconds = CAPTURE_LOCAL_TIME_EPOCH_SECONDS * 1000 + (self.frame_number.get() as f64 * CAPTURE_FRAME_MILLISECONDS + minute_offset * 60000.0).round() as i64;
			return platform::civil_from_epoch_seconds(capture_milliseconds.div_euclid(1000));
		}
		platform::read_local_time(minute_offset)
	}

	//==============================================================================
	/// 종료 요청 여부.
	///
	/// # 돌려줌
	/// exit_application 을 불렀으면 true.
	//==============================================================================
	pub fn is_exit_requested(&self) -> bool {
		self.is_exit_requested.get()
	}

	//==============================================================================
	/// 찍기 모드인지. (씬 매니저와 툰 렌더러가 읽는다. 찍기 모드면 시각, 난수, 툰 몸 변형 짓기가 실행마다 같다)
	//==============================================================================
	pub(crate) fn is_capture_time_step_fixed(&self) -> bool {
		self.is_capture_time_step_fixed.get()
	}

	//==============================================================================
	/// 커서 보이기 설정.
	///
	/// # 인자
	/// - `is_visible`: false 면 창이나 캔버스 위에서 마우스 커서를 숨긴다. (플랫폼이 붙이기 전에는 아무것도 하지 않는다)
	//==============================================================================
	pub fn set_visible_cursor(&self, is_visible: bool) {
		platform::set_cursor_visible(self.platform_window.borrow().as_ref(), is_visible);
	}

	//==============================================================================
	/// 포인터 잠금 설정. (원본 setPointerLocked, 1 인칭 둘러보기처럼 커서를 숨기고 멈춘 채 마우스 이동량만 받을 때)
	/// - 잠기면 커서는 숨고 움직이지 않으며 입력 매니저의 마우스 이동량(get_mouse_delta_x, get_mouse_delta_y)만 들어온다.
	/// - 웹은 브라우저가 사용자 입력 처리기 안에서만 잠금을 받는다. (숨긴 문서도 잠글 수 없다) 데스크탑은 보이는 창에 포커스가 있을 때만 잠근다. (찍기 모드의 숨긴 창은 잠그지 않고, 창이 보이면 그때 다시 건다) 둘 다 거절되면 다음 누름이나 키 입력 때 다시 건다.
	/// - 사용자가 Esc 로 풀거나 창이 포커스를 잃으면 풀리고 바란 상태도 거짓이 된다. 포커스가 돌아와도 저절로 다시 잠그지 않고, 게임이 다시 부를 때만 잠근다.
	/// - 잠금이 실제로 바뀌면 페이지 이벤트 PointerLocked, PointerUnlocked 로 알린다. (add_page_event_listener)
	/// - 플랫폼이 붙기 전(창이 없을 때)에는 아무것도 하지 않는다.
	///
	/// # 인자
	/// - `is_locked`: true 면 잠그고, false 면 푼다.
	///
	/// # 예제
	/// 잠금이 바뀔 때 둘러보기와 멈춤 메뉴 가르기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, PageEvent, PageEventListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let is_menu_open = Rc::new(RefCell::new(false));
	/// let is_menu_open_for_listener = is_menu_open.clone();
	/// let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
	/// 	match page_event {
	/// 		PageEvent::PointerLocked => {
	/// 			*is_menu_open_for_listener.borrow_mut() = false;
	/// 		}
	/// 		PageEvent::PointerUnlocked => {
	/// 			*is_menu_open_for_listener.borrow_mut() = true;
	/// 		}
	/// 		_ => {
	/// 		}
	/// 	}
	/// }));
	/// engine.add_page_event_listener(&page_event_listener);
	/// // Does nothing without a window.
	/// engine.set_pointer_locked(true);
	/// assert!(!engine.is_pointer_locked());
	/// assert!(!*is_menu_open.borrow());
	/// ```
	//==============================================================================
	pub fn set_pointer_locked(&self, is_locked: bool) {
		let is_pointer_locked = platform::set_pointer_locked(self.platform_window.borrow().as_ref(), is_locked);
		self.update_pointer_locked(is_pointer_locked);
	}

	//==============================================================================
	/// 포인터가 잠겨 있는지. (원본 isPointerLocked, 바란 상태가 아니라 실제 상태)
	///
	/// # 돌려줌
	/// 잠금이 받아들여진 뒤부터 풀릴 때까지 true.
	//==============================================================================
	pub fn is_pointer_locked(&self) -> bool {
		self.is_pointer_locked.get()
	}

	//==============================================================================
	/// 포인터 잠금의 실제 상태 알리기. (플랫폼이 부른다, 바뀌었을 때만 PointerLocked, PointerUnlocked 페이지 이벤트를 넘긴다)
	///
	/// # 인자
	/// - `is_locked`: 지금 실제로 잠겨 있으면 true.
	//==============================================================================
	pub(crate) fn update_pointer_locked(&self, is_locked: bool) {
		if self.is_pointer_locked.get() == is_locked {
			return;
		}
		let page_event = if is_locked {
			PageEvent::PointerLocked
		}
		else {
			PageEvent::PointerUnlocked
		};
		self.dispatch_page_event(page_event);
	}

	//==============================================================================
	/// 창 방식 설정. (원본 setWindowMode, 창과 경계 없는 전체 화면과 배타 전체 화면, 유니티 Screen.fullScreenMode 의 Windowed, FullScreenWindow, ExclusiveFullScreen)
	/// - 데스크탑은 창을 그 창이 있는 모니터의 경계 없는 전체 화면(winit Fullscreen::Borderless)으로 한다. 모니터 해상도는 바꾸지 않는다.
	/// - ExclusiveFullscreen 은 모니터의 지금 해상도로 배타 전체 화면을 한다. 해상도를 고르려면 set_exclusive_fullscreen 을 부른다.
	/// - 웹은 원본처럼 Fullscreen API 로 문서 전체(document.documentElement)를 전체 화면으로 한다. 브라우저는 사용자 동작(누름, 키) 처리기 안에서 부른 것만 받고,
	///   그 밖에서 부르면 거절되어 아무것도 바뀌지 않는다. (다시 걸지 않는다)
	/// - 전체 화면에서 나오는 것(Windowed)은 사용자 동작이 없어도 된다. 사용자는 Esc(웹)나 운영체제 단추(맥 초록 단추)로도 들어가고 나온다.
	/// - 실제로 바뀌면 페이지 이벤트 FullscreenEntered, FullscreenExited 로 알린다. (add_page_event_listener, 데스크탑은 부른 때와 창 크기가 바뀐 때 실제 상태를 읽어 알린다)
	/// - 플랫폼이 붙기 전(창이 없을 때)과 검증용 숨긴 창(VANILLA_CAPTURE_PATH)에서는 전체 화면으로 하지 않는다.
	///
	/// # 인자
	/// - `window_mode`: 바꿀 창 방식.
	///
	/// # 예제
	/// 키를 누르면 창과 전체 화면을 바꾸고, 바뀜을 받기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, PageEvent, PageEventListener, WindowMode};
	///
	/// // Toggle between a window and borderless fullscreen. (Call it from a key or button handler, the web accepts fullscreen only there)
	/// fn toggle_window_mode(engine: &Engine) {
	/// 	let window_mode = if engine.get_window_mode() == WindowMode::Fullscreen {
	/// 		WindowMode::Windowed
	/// 	}
	/// 	else {
	/// 		WindowMode::Fullscreen
	/// 	};
	/// 	engine.set_window_mode(window_mode);
	/// }
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let is_fullscreen = Rc::new(RefCell::new(false));
	/// let is_fullscreen_for_listener = is_fullscreen.clone();
	/// let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
	/// 	match page_event {
	/// 		PageEvent::FullscreenEntered => {
	/// 			*is_fullscreen_for_listener.borrow_mut() = true;
	/// 		}
	/// 		PageEvent::FullscreenExited => {
	/// 			*is_fullscreen_for_listener.borrow_mut() = false;
	/// 		}
	/// 		_ => {
	/// 		}
	/// 	}
	/// }));
	/// engine.add_page_event_listener(&page_event_listener);
	/// // Asking for a window while already in a window changes nothing.
	/// engine.set_window_mode(WindowMode::Windowed);
	/// assert_eq!(engine.get_window_mode(), WindowMode::Windowed);
	/// assert!(!*is_fullscreen.borrow());
	/// ```
	//==============================================================================
	pub fn set_window_mode(&self, window_mode: WindowMode) {
		let window_mode = platform::set_window_mode(self.platform_window.borrow().as_ref(), window_mode);
		if let Some(window_mode) = window_mode {
			self.update_window_mode(window_mode);
		}
	}

	//==============================================================================
	/// 창 방식. (원본 getWindowMode, 바란 것이 아니라 실제 상태)
	/// - 창이 있으면 그 창의 지금 상태를 읽는다. (운영체제가 바꾼 것도 맞다) 창이 없으면 마지막으로 알린 상태다.
	///
	/// # 돌려줌
	/// WindowMode::Windowed, WindowMode::Fullscreen, WindowMode::ExclusiveFullscreen 가운데 하나.
	//==============================================================================
	pub fn get_window_mode(&self) -> WindowMode {
		let window_mode = platform::get_window_mode(self.platform_window.borrow().as_ref());
		match window_mode {
			Some(window_mode) => {
				window_mode
			}
			None => {
				if self.is_fullscreen.get() {
					WindowMode::Fullscreen
				}
				else {
					WindowMode::Windowed
				}
			}
		}
	}

	//==============================================================================
	/// 창 방식의 실제 상태 알리기. (플랫폼이 부른다, 바뀌었을 때만 FullscreenEntered, FullscreenExited 페이지 이벤트를 넘긴다)
	///
	/// # 인자
	/// - `window_mode`: 지금 실제 창 방식.
	//==============================================================================
	pub(crate) fn update_window_mode(&self, window_mode: WindowMode) {
		let is_fullscreen = window_mode != WindowMode::Windowed;
		if self.is_fullscreen.get() == is_fullscreen {
			return;
		}
		let page_event = if is_fullscreen {
			PageEvent::FullscreenEntered
		}
		else {
			PageEvent::FullscreenExited
		};
		self.dispatch_page_event(page_event);
	}

	//==============================================================================
	/// 배타 전체 화면 설정. (원본 setExclusiveFullscreen, 모니터의 해상도와 주사율을 바꾸고 혼자 쓴다, 유니티 Screen.SetResolution 에 ExclusiveFullScreen 을 준 것)
	/// - 창이 있는 모니터를 read_monitor_mode_list 가 준 것 가운데 하나로 바꾼다. 너비와 높이가 같은 것이 여럿이면 주사율이 가장 가까운 것이고, 주사율이 0 이면 가장 높은 것이다.
	/// - 나올 때는 set_window_mode 에 Windowed 나 Fullscreen 을 준다. 모니터는 원래 해상도로 돌아온다. 엔진이 끝날 때도 돌려놓는다.
	/// - 다른 창으로 넘어가면(Alt+Tab, Command+Tab) 모니터를 원래대로 돌리고, 돌아오면 고른 해상도로 다시 들어간다. 그동안에도 get_window_mode 는 ExclusiveFullscreen 이다.
	///   윈도우와 X11 은 그동안 창을 접어 두고, 맥은 창을 접지 않는다.
	/// - 맥에서 다른 프로그램이 해상도를 되돌리면(원격 접속 프로그램의 가상 화면) 다투지 않고 웨이랜드처럼 고른 해상도로 그려 채운다.
	/// - 웨이랜드는 프로그램이 모니터의 해상도를 바꿀 수 없다. 그래서 고른 해상도로 그려 전체 화면 창에 비를 지켜 채운다. 게임이 보는 화면 크기와 입력 좌표는 고른 해상도의 것이고, 주사율은 모니터의 지금 것이다.
	/// - 웹에는 배타 전체 화면이 없어 경계 없는 전체 화면으로 하고 false 다. 모니터가 받지 않는 해상도, 창이 없을 때, 검증용 숨긴 창에서는 아무것도 바꾸지 않고 false 다.
	///
	/// # 인자
	/// - `monitor_mode`: 바꿀 해상도와 주사율. (None 이면 모니터의 지금 것)
	///
	/// # 돌려줌
	/// 배타 전체 화면이 되었으면 true.
	///
	/// # 예제
	/// 모니터가 받는 해상도 가운데 1920x1080 을 골라 들어가기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, WindowMode};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let monitor_mode_list = engine.read_monitor_mode_list();
	/// for monitor_mode in &monitor_mode_list {
	/// 	println!("{} x {} at {:.2} Hz", monitor_mode.width, monitor_mode.height, monitor_mode.refresh_rate);
	/// }
	///
	/// // Call this from a settings screen or a key handler.
	/// fn use_full_hd(engine: &Engine) {
	/// 	let monitor_mode = engine.read_monitor_mode_list().into_iter().find(|monitor_mode| (monitor_mode.width, monitor_mode.height) == (1920, 1080));
	/// 	if monitor_mode.is_none() || !engine.set_exclusive_fullscreen(monitor_mode) {
	/// 		// The monitor or the platform has no such mode. Borderless fullscreen works everywhere.
	/// 		engine.set_window_mode(WindowMode::Fullscreen);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn set_exclusive_fullscreen(&self, monitor_mode: Option<MonitorMode>) -> bool {
		let window_mode = platform::set_exclusive_fullscreen(self.platform_window.borrow().as_ref(), monitor_mode);
		if let Some(window_mode) = window_mode {
			self.update_window_mode(window_mode);
		}
		window_mode == Some(WindowMode::ExclusiveFullscreen)
	}

	//==============================================================================
	/// 모니터가 받는 해상도와 주사율 읽기. (원본 readMonitorModeList, 지금 창이 있는 모니터, 유니티 Screen.resolutions)
	/// - 큰 해상도부터, 같은 해상도는 높은 주사율부터다. 색 깊이만 다른 것은 하나로 합친다.
	/// - 웨이랜드는 모니터가 알려 준 크기와 흔한 해상도 가운데 모니터의 지금 크기보다 크지 않은 것이고, 주사율은 모두 지금 것이다.
	/// - 배타 전체 화면이 없는 웹과 창이 없을 때는 비어 있다. (비어 있으면 설정 화면에서 배타 전체 화면을 빼면 된다)
	///
	/// # 돌려줌
	/// 해상도와 주사율의 목록.
	//==============================================================================
	pub fn read_monitor_mode_list(&self) -> Vec<MonitorMode> {
		platform::read_monitor_mode_list(self.platform_window.borrow().as_ref())
	}

	//==============================================================================
	/// 창 안쪽 크기 설정. (원본 setWindowSize, 물리 픽셀, 유니티 Screen.SetResolution 의 창 크기)
	/// - 데스크탑은 winit request_inner_size 로 창 안쪽(제목 줄과 테두리를 뺀 곳)을 바꾼다. 운영체제가 모니터에 맞춰 줄일 수 있고, 바뀐 크기는 창 크기 바뀜(씬의 resize)으로 들어온다.
	/// - 전체 화면 중이면 바꾸지 않고 false 다. 창으로 돌아온 뒤 다시 부른다. 너비나 높이가 0 이어도 false 다.
	/// - 웹은 페이지가 브라우저 창 크기를 바꿀 수 없어 아무것도 하지 않고 false 다. 창이 없을 때도 false 다.
	///
	/// # 인자
	/// - `width`: 창 안쪽 너비. (물리 픽셀)
	/// - `height`: 창 안쪽 높이. (물리 픽셀)
	///
	/// # 돌려줌
	/// 받아들였으면 true.
	///
	/// # 예제
	/// 모니터의 4 분의 3 크기로 창을 맞춰 보기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// // The size is in physical pixels. Fullscreen, the web and a missing window refuse it.
	/// if let Some((monitor_width, monitor_height)) = engine.read_monitor_size() {
	/// 	let is_accepted = engine.set_window_size(monitor_width * 3 / 4, monitor_height * 3 / 4);
	/// 	println!("window size accepted: {}", is_accepted);
	/// }
	/// assert!(!engine.set_window_size(0, 0));
	/// ```
	//==============================================================================
	pub fn set_window_size(&self, width: u32, height: u32) -> bool {
		platform::set_window_size(self.platform_window.borrow().as_ref(), width, height)
	}

	//==============================================================================
	/// 모니터 크기 읽기. (원본 readMonitorSize, 지금 창이 있는 모니터의 물리 픽셀 크기, 유니티 Screen.currentResolution)
	/// - 데스크탑은 winit current_monitor 의 크기다. 창이 없거나 모니터를 모르면 None.
	/// - 웹은 원본처럼 screen.width, screen.height 에 devicePixelRatio 를 곱해 반올림한다. (페이지 확대도 배율에 들어 대략의 값이다)
	///
	/// # 돌려줌
	/// 모니터의 (너비, 높이). (물리 픽셀)
	//==============================================================================
	pub fn read_monitor_size(&self) -> Option<(u32, u32)> {
		platform::read_monitor_size(self.platform_window.borrow().as_ref())
	}

	//==============================================================================
	/// 해상도 다시 맞추기. (원본 resize, 설정을 바꾼 뒤 부르면 플랫폼이 다음 프레임 첫머리에 캔버스와 뷰 영역을 다시 셈하고 씬마다 resize 를 부른다)
	//==============================================================================
	pub fn resize(&self) {
		self.is_resize_requested.set(true);
	}

	//==============================================================================
	/// 캔버스. (원본 getCanvas, 웹은 그리는 캔버스 요소, 데스크탑은 창, 플랫폼이 붙이기 전에는 None)
	///
	/// # 돌려줌
	/// 플랫폼 창 손잡이. (데스크탑 주 스레드는 Engine::new 가 숨긴 채 지은 창, 그 밖에는 run 이 창이나 캔버스를 잡기 전에는 None)
	//==============================================================================
	#[track_caller]
	pub fn get_canvas(&self) -> Option<Ref<'_, PlatformWindow>> {
		Ref::filter_map(crate::core::globalengine::borrow_engine_field(&self.platform_window, "Engine::get_canvas", "캔버스"), |platform_window| platform_window.as_ref()).ok()
	}

	//==============================================================================
	/// 그래픽 넘겨받기. (데스크탑 Engine::new 나 플랫폼이 GL 컨텍스트를 만든 뒤 한 번. 기본 폰트를 읽고 엔진에 넣는다)
	//==============================================================================
	pub(crate) fn attach_graphic(&self, mut graphic: Graphic) {
		let is_rebake_text_on_font_load = self.engine_configuration.borrow().rebake_text_on_font_load;
		graphic.get_text_string_texture_cache().set_rebake_text_on_font_load(is_rebake_text_on_font_load);
		self.load_default_fonts(&mut graphic);

		// 웹: 기본 폰트가 아직 없고 default_font_url 이 있으면 거기서 받는다. (받는 동안은 시스템 글꼴로 그린다)
		#[cfg(target_arch = "wasm32")]
		{
			let default_font_url = self.engine_configuration.borrow().default_font_url.clone();
			let has_default_font = graphic.get_text_string_texture_cache().has_default_font();
			if !has_default_font && !default_font_url.is_empty() {
				let load_handle = AssetLoadHandle::create_pending(&default_font_url);
				platform::request_asset_bytes(default_font_url, load_handle.clone(), false);
				*self.pending_default_font_handle.borrow_mut() = Some(load_handle);
			}
		}
		self.quality_settings.borrow_mut().read_device_limits_from(graphic.get_gl());
		// 화면 MSAA 길과 표본 수를 그래픽에 건다. (그 뒤로는 바뀔 때마다 프레임 첫머리에서 건다, 원본 Engine 생성자)
		let screen_msaa_path = self.engine_configuration.borrow().screen_msaa_path;
		graphic.set_screen_msaa_path(screen_msaa_path);
		self.apply_screen_sample_count(&mut graphic);
		*self.graphic.borrow_mut() = Some(graphic);
	}

	//==============================================================================
	/// 품질 항목 screen_msaa_sample_count 를 그래픽에 걸기. (바뀜 차례 번호를 기억한다)
	//==============================================================================
	fn apply_screen_sample_count(&self, graphic: &mut Graphic) {
		let quality_settings = self.quality_settings.borrow();
		graphic.set_screen_sample_count(quality_settings.read_values().screen_msaa_sample_count);
		self.applied_quality_change_serial.set(quality_settings.get_change_serial());
	}

	//==============================================================================
	/// 뷰 매니저가 따르는 품질 항목 걸기. (원본 Engine.updateEngine 의 viewManager.followQualitySettings, 플랫폼이 프레임 머리의 뷰 영역 다시 셈 앞에 부른다)
	//==============================================================================
	pub(crate) fn follow_view_manager_quality_settings(&self) {
		let quality_settings = self.get_quality_settings();
		self.get_view_manager_mut().follow_quality_settings(&quality_settings);
	}

	//==============================================================================
	/// 바뀐 화면 MSAA 표본 수를 그래픽에 걸기. (원본 Engine.updateEngine, 품질 설정 바뀜 차례 번호가 달라졌을 때만)
	//==============================================================================
	fn apply_quality_changes_to_graphic(&self) {
		let change_serial = self.quality_settings.borrow().get_change_serial();
		// 그래픽(UI 뒤 흐림)과 엔진(LOD 배율, 뿌리기 밀도 배율)이 따르는 품질 항목. (바뀜 차례 번호가 달라졌을 때만)
		if let Some(mut graphic) = self.get_graphic_mut() {
			graphic.follow_quality_settings(&self.quality_settings.borrow());
		}
		if self.applied_lod_bias_quality_change_serial.get() != Some(change_serial) {
			self.applied_lod_bias_quality_change_serial.set(Some(change_serial));
			if self.is_lod_bias_quality_following.get() {
				self.lod_bias.set(self.quality_settings.borrow().read_values().lod_bias);
			}
		}
		if self.applied_foliage_density_quality_change_serial.get() != Some(change_serial) {
			self.applied_foliage_density_quality_change_serial.set(Some(change_serial));
			if self.is_foliage_density_quality_following.get() {
				self.foliage_density_scale.set(self.quality_settings.borrow().read_values().foliage_density_scale);
			}
		}
		if change_serial == self.applied_quality_change_serial.get() {
			return;
		}
		if let Some(mut graphic) = self.get_graphic_mut() {
			self.apply_screen_sample_count(&mut graphic);
		}
	}

	//==============================================================================
	/// 기본 폰트 읽기. (미리 받은 바이트, 그다음 데스크탑 시스템 글꼴 사슬과 대체 글꼴)
	/// - 데스크탑 사슬: default_font_paths 가 비었으면 원본 SYSTEM_FONT_STRING 의 이름 차례로 운영체제 글꼴에서 찾는다. (맥은 크롬처럼 -apple-system 을 모르는 이름으로 넘겨 Apple SD Gothic Neo, 윈도우 Segoe UI 와 맑은 고딕)
	///   얼굴은 그 굵기와 기울기의 글자를 처음 쓸 때 읽는다.
	/// - 대체 글꼴: fallback_font_paths 가 비었으면 운영체제가 고른다.
	//==============================================================================
	fn load_default_fonts(&self, graphic: &mut Graphic) {
		let engine_configuration = self.get_engine_configuration();
		let text_string_texture_cache = graphic.get_text_string_texture_cache();
		let font_source_list = [
			(false, &engine_configuration.default_font_bytes),
			(true, &engine_configuration.default_bold_font_bytes),
		];
		for (is_bold, font_bytes) in font_source_list {
			if let Some(font_bytes) = font_bytes {
				if let Err(error) = text_string_texture_cache.set_default_font(is_bold, font_bytes.clone()) {
					eprintln!("Engine: {} (미리 받은 폰트)", error);
				}
			}
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			use crate::core::textstringtexturecache::{parse_font_string, FontFileSource};
			if engine_configuration.default_font_paths.is_empty() && engine_configuration.default_bold_font_paths.is_empty() {
				let system_font_description = parse_font_string(&format!("10px {}", crate::base::platform::SYSTEM_FONT_STRING));
				text_string_texture_cache.set_system_font_chain(system_font_description.family_name_list);
			}
			else {
				let path_font_list = [
					(400, &engine_configuration.default_font_paths),
					(700, &engine_configuration.default_bold_font_paths),
				];
				for (weight, font_paths) in path_font_list {
					for (path_index, font_path) in font_paths.iter().enumerate() {
						if !crate::platform::assetfile::has_file(font_path) {
							continue;
						}
						let source = FontFileSource {
							path: font_path.clone(),
							face_index: None,
							post_script_name: None,
						};
						text_string_texture_cache.add_system_font_candidate(&format!("default font path {}", path_index), weight, false, source);
					}
				}
			}
			if engine_configuration.fallback_font_paths.is_empty() {
				text_string_texture_cache.set_system_font_fallback_enabled(true);
			}
			else {
				for font_path in engine_configuration.fallback_font_paths.iter() {
					if crate::platform::assetfile::has_file(font_path) {
						text_string_texture_cache.add_fallback_font_candidate(font_path.clone());
					}
				}
			}
			if !text_string_texture_cache.has_default_font() && !text_string_texture_cache.has_system_font() {
				eprintln!("Engine: 기본 폰트를 찾지 못했습니다. 글자가 보이지 않습니다.");
			}
		}
	}

	//==============================================================================
	/// GPU 메모리 셈 켜기. (원본 Engine.enableGpuMemoryTracking, 개발용)
	/// - 켠 뒤에 지은 텍스처, 렌더버퍼, 버퍼부터 센다. 이미 켰으면 아무것도 하지 않는다. 처음부터 세려면 EngineConfiguration::track_gpu_memory.
	///
	/// # 예제
	/// GPU 메모리 셈 켜기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.enable_gpu_memory_tracking();
	/// assert!(engine.is_gpu_memory_tracking_enabled());
	/// ```
	//==============================================================================
	pub fn enable_gpu_memory_tracking(&self) {
		crate::core::gpumemorytracker::enable();
	}

	//==============================================================================
	/// GPU 메모리 셈이 켜져 있는지. (원본 Engine.isGpuMemoryTrackingEnabled)
	///
	/// # 돌려줌
	/// 켜져 있으면 true.
	///
	/// # 예제
	/// 기본은 꺼져 있다
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// assert!(!engine.is_gpu_memory_tracking_enabled());
	/// ```
	//==============================================================================
	pub fn is_gpu_memory_tracking_enabled(&self) -> bool {
		crate::core::gpumemorytracker::is_enabled()
	}

	//==============================================================================
	/// GPU 메모리 읽기. (원본 Engine.readGpuMemoryUsage, 개발용, Graphic::read_gpu_memory_usage 와 같다)
	/// - 셈이 꺼져 있으면 이 호출이 켜고 그 뒤에 지은 것부터 센다. 그래픽이 아직 없으면 None.
	///
	/// # 돌려줌
	/// 합, 캔버스 몫, 종류별과 주인별 몫.
	///
	/// # 예제
	/// 그래픽이 있으면 합을 읽는다
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// if let Some(usage) = engine.read_gpu_memory_usage() {
	/// 	assert_eq!(usage.total_bytes, usage.canvas_bytes + usage.kind_table.values().map(|kind_usage| kind_usage.bytes).sum::<u64>());
	/// }
	/// assert!(engine.is_gpu_memory_tracking_enabled() || engine.get_graphic().is_none());
	/// ```
	//==============================================================================
	pub fn read_gpu_memory_usage(&self) -> Option<crate::core::gpumemorytracker::GpuMemoryUsage> {
		self.get_graphic().map(|graphic| graphic.read_gpu_memory_usage())
	}

	//==============================================================================
	/// 프레임 프로파일러 켜고 끄기. (원본 Engine.setFrameProfilerEnabled, 개발용, Graphic::set_frame_profiler_enabled 와 같다)
	/// - 다음 엔진 프레임 첫머리에 걸린다. 켜면 화면 오른쪽 위에 프레임 프로파일 창을 그리고, 웹은 window.vanillaFrameProfile 로도 읽게 한다.
	/// - 끄면 GPU 질의를 지우고 모은 값을 버린다. 다시 켜면 처음부터 센다. 처음부터 켜려면 EngineConfiguration::use_frame_profiler 나 VANILLA_PROFILE(웹은 ?profile).
	///
	/// # 인자
	/// - `enabled`: 켤지.
	///
	/// # 예제
	/// 프레임 프로파일러를 켜고 끄기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.set_frame_profiler_enabled(true);
	/// assert!(engine.is_frame_profiler_enabled());
	/// engine.set_frame_profiler_enabled(false);
	/// assert!(!engine.is_frame_profiler_enabled());
	/// ```
	//==============================================================================
	pub fn set_frame_profiler_enabled(&self, enabled: bool) {
		crate::core::frameprofiler::set_requested(enabled);
		#[cfg(target_arch = "wasm32")]
		if enabled {
			crate::core::frameprofiler::define_frame_profile_window_value();
		}
	}

	//==============================================================================
	/// 프레임 프로파일러가 켜져 있는지. (원본 Engine.isFrameProfilerEnabled)
	///
	/// # 돌려줌
	/// 켜 달라고 했으면 true.
	///
	/// # 예제
	/// 기본은 꺼져 있다
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// println!("{}", engine.is_frame_profiler_enabled());
	/// ```
	//==============================================================================
	pub fn is_frame_profiler_enabled(&self) -> bool {
		crate::core::frameprofiler::is_requested()
	}

	//==============================================================================
	/// 프레임 프로파일 읽기. (원본 Engine.readFrameProfile, 개발용)
	/// - 최근 FRAME_PROFILE_FRAME_COUNT(120) 프레임의 시간마다 FrameTimeStatistics(밀리초, 가운데값은 짝수 개면 가운데 둘의 평균, 90 % 값은 가장 가까운 순위)를 준다.
	/// - frame_time 은 프레임 시작 사이 간격이라 화면 주사율 칸으로 뭉친다. 병목은 cpu_time(그 갈래 update_time, draw_time)과 gpu_time 으로 본다.
	/// - gpu_time 은 루트 범위 frame 의 GPU 시간이고, gpu_scope_list 는 처음 연 차례의 범위들이다. (첫째가 frame)
	///   GPU 값은 2 ~ 4 프레임 늦게 들어온다. 타이머 질의가 없는 기기는 is_gpu_timer_supported 가 false, gpu_time 이 None, gpu_scope_list 가 빈 목록이다.
	/// - draw_call_count, triangle_count 는 지난 프레임의 2D 와 툰 렌더러 그리기를 더한 것이다.
	/// - 헤드리스에서 잴 때는 프레임을 세지 말고 VANILLA_PROFILE=1 로 켠 뒤 찍기 모드(VANILLA_CAPTURE_PATH, VANILLA_CAPTURE_FRAMES=600, VANILLA_CAPTURE_EXIT=1)와 함께 써서
	///   찍을 때 표준 오류에 남는 "Engine: 프레임 프로파일 ..." 줄을 읽는다. (웹은 ?profile 과 window.vanillaFrameProfile)
	///
	/// # 돌려줌
	/// 프레임 프로파일. (꺼져 있거나 켠 뒤 엔진 프레임이 아직 돌지 않았으면 None)
	///
	/// # 예제
	/// 프레임 프로파일러를 켜고 CPU 와 GPU 가운데값 읽기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let mut engine_configuration = EngineConfiguration::new();
	/// engine_configuration.use_frame_profiler = true;
	/// let engine = Engine::new(engine_configuration);
	/// if let Some(frame_profile) = engine.read_frame_profile() {
	/// 	match frame_profile.gpu_time {
	/// 		Some(gpu_time) => println!("cpu {:.2} ms, gpu {:.2} ms", frame_profile.cpu_time.median, gpu_time.median),
	/// 		None => println!("cpu {:.2} ms, gpu not supported", frame_profile.cpu_time.median),
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn read_frame_profile(&self) -> Option<crate::core::frameprofiler::FrameProfile> {
		crate::core::frameprofiler::read_profile()
	}

	//==============================================================================
	/// 그래픽. (원본 getGraphic, 씬의 load, initialize, tick 이나 컴포넌트의 tick 에서 GL 자원(텍스처, 렌더 타겟, 셰이더 프로그램, 툰 렌더러 같은)을 짓는다)
	/// - 원본 생성자처럼 데스크탑은 Engine::new 가 주 스레드에서 숨긴 창과 GL 컨텍스트를 지어 바로 있다. (run 은 그 창을 보인다)
	///   GL 을 지을 수 없는 기계(화면 없는 CI 같은)나 주 스레드가 아닌 곳(단위 시험)에서는 run 이 창을 열 때까지 None 이다. 웹은 run 이 캔버스를 잡을 때까지 None 이다.
	/// - 그리기 함수(pre_draw, draw, post_draw, draw_on_load, draw_gizmos)와 with_graphic 의 클로저 안에서는 그래픽을 인자로 내어 주어 None 이다. (그 자리에서는 인자로 받은 graphic 이 이 그래픽이다)
	///
	/// # 돌려줌
	/// 엔진의 그래픽. (붙이기 전이거나 인자로 내어 준 동안은 None)
	///
	/// # 예제
	/// 씬을 만들 때 셰이더 프로그램 짓기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene, SceneBase, ShaderProgram};
	///
	/// const VERTEX_SHADER_SOURCE: &str = "#version 300 es
	/// in vec2 vertexPosition;
	/// void main() {
	/// 	gl_Position = vec4(vertexPosition, 0.0, 1.0);
	/// }
	/// ";
	///
	/// const FRAGMENT_SHADER_SOURCE: &str = "#version 300 es
	/// precision highp float;
	/// out vec4 outputColor;
	/// void main() {
	/// 	outputColor = vec4(1.0);
	/// }
	/// ";
	///
	/// struct MainScene {
	/// 	scene_base: SceneBase,
	/// 	shader_program: Option<ShaderProgram>,
	/// }
	///
	/// impl Scene for MainScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn load(&mut self, engine: &Engine) {
	/// 		if let Some(graphic) = engine.get_graphic() {
	/// 			self.shader_program = ShaderProgram::new(graphic.get_gl(), VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).ok();
	/// 		}
	/// 	}
	/// }
	/// ```
	///
	/// 엔진을 만든 직후 run 전에 텍스처를 짓는다 (데스크탑, GL 을 지을 수 없는 기계에서는 None)
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, RenderTarget};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// if let Some(graphic) = engine.get_graphic() {
	/// 	let render_target = RenderTarget::new(graphic.get_gl(), 64, 64, false, None);
	/// 	assert!(render_target.is_ok());
	/// }
	/// ```
	//==============================================================================
	#[track_caller]
	pub fn get_graphic(&self) -> Option<Ref<'_, Graphic>> {
		Ref::filter_map(crate::core::globalengine::borrow_engine_field(&self.graphic, "Engine::get_graphic", "그래픽"), |graphic| graphic.as_ref()).ok()
	}

	//==============================================================================
	/// 빌릴 수 있을 때만 그래픽 읽기. (붙이기 전이거나, 인자로 내어 준 동안이거나, 고치려고 빌린 동안이면 None, 패닉하지 않는다)
	//==============================================================================
	pub(crate) fn read_available_graphic<R>(&self, graphic_function: impl FnOnce(&Graphic) -> R) -> Option<R> {
		self.graphic.try_borrow().ok()?.as_ref().map(graphic_function)
	}

	//==============================================================================
	/// 그래픽. (변경용, 글꼴 캐시, 기즈모 강제 표시, 묶어 그리기 같은 설정을 그리기 밖에서 바꾼다)
	/// - get_graphic 처럼 붙이기 전과 인자로 내어 준 동안은 None 이다.
	///
	/// # 돌려줌
	/// 엔진의 그래픽. (붙이기 전이거나 인자로 내어 준 동안은 None)
	///
	/// # 예제
	/// 씬의 tick 에서 모든 기즈모 보이기
	/// ```rust,no_run
	/// use vanilla::{Engine, KeyCode, Scene, SceneBase};
	///
	/// struct MainScene {
	/// 	scene_base: SceneBase,
	/// }
	///
	/// impl Scene for MainScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn tick(&mut self, time_delta: f64) {
	/// 		let engine = Engine::get_engine().unwrap();
	/// 		self.scene_base.tick(time_delta);
	/// 		let is_key_g = engine.get_input_manager().is_key_pressed(KeyCode::G);
	/// 		if let Some(mut graphic) = engine.get_graphic_mut() {
	/// 			graphic.set_force_gizmos_visible(is_key_g);
	/// 		}
	/// 	}
	/// }
	/// ```
	//==============================================================================
	#[track_caller]
	pub fn get_graphic_mut(&self) -> Option<RefMut<'_, Graphic>> {
		RefMut::filter_map(crate::core::globalengine::borrow_engine_field_mut(&self.graphic, "Engine::get_graphic_mut", "그래픽"), |graphic| graphic.as_mut()).ok()
	}

	//==============================================================================
	/// 엔진과 그래픽을 함께 빌리기. (그래픽과 엔진을 둘 다 &mut 로 받는 함수를 그리기 밖에서 부를 때)
	/// - 그래픽을 엔진에서 잠깐 꺼내(Option::take) 클로저에 넘기고, 클로저가 끝나면 돌려 넣는다. 엔진이 그리기 함수에 그래픽을 넘기는 것과 같은 길이다.
	///   클로저 안에서는 engine.get_graphic() 이 None 이고, 인자로 받은 graphic 을 쓴다.
	///
	/// # 인자
	/// - `graphic_function`: 엔진과 그래픽을 받아 일하는 클로저.
	///
	/// # 돌려줌
	/// 클로저가 돌려준 값. (그래픽이 없거나 이미 내어 준 동안이면 클로저를 부르지 않고 None)
	///
	/// # 예제
	/// 그래픽이 있을 때만 클로저를 부른다 (데스크탑은 Engine::new 직후부터, GL 을 지을 수 없는 기계에서는 None)
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let has_graphic = engine.get_graphic().is_some();
	/// let result = engine.with_graphic(|_engine, graphic| graphic.get_global_alpha());
	/// assert_eq!(result.is_some(), has_graphic);
	/// ```
	///
	/// 씬의 initialize 에서 엔진의 시계와 그래픽을 함께 쓰기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene, SceneBase};
	///
	/// struct MainScene {
	/// 	scene_base: SceneBase,
	/// }
	///
	/// impl Scene for MainScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn initialize(&mut self, engine: &Engine) {
	/// 		engine.with_graphic(|engine, graphic| {
	/// 			engine.get_time_manager_mut().set_time_scale(1.0);
	/// 			graphic.set_force_gizmos_visible(false);
	/// 		});
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn with_graphic<R>(&self, graphic_function: impl FnOnce(&Engine, &mut Graphic) -> R) -> Option<R> {
		let mut graphic = crate::core::globalengine::borrow_engine_field_mut(&self.graphic, "Engine::with_graphic", "그래픽").take()?;
		let result = graphic_function(self, &mut graphic);
		*self.graphic.borrow_mut() = Some(graphic);
		Some(result)
	}

	//==============================================================================
	/// 글자 입력칸이 포커스되어 있는지. (원본 isTextInputFocused, 웹은 문서의 초점이 글자 input, textarea, contenteditable 이면 참)
	/// - 원본의 엔진 입력 필드는 숨긴 DOM input 에 초점을 두어 여기서 참이 된다. 데스크탑에는 문서가 없어 엔진 입력 필드의 포커스를 본다.
	///   (입력 매니저의 is_typing_in_text_field 와 같다)
	///
	/// # 돌려줌
	/// 글자 입력칸에 초점이 있으면 true.
	//==============================================================================
	pub fn is_text_input_focused(&self) -> bool {
		self.input_manager.borrow().is_typing_in_text_field()
	}

	//==============================================================================
	/// 창 제목 설정.
	///
	/// # 인자
	/// - `title`: 새 창 제목. (웹은 문서 제목, 데스크탑은 창이 생기기 전에는 아무것도 하지 않는다)
	//==============================================================================
	pub fn set_title(&self, title: &str) {
		platform::set_title(self.platform_window.borrow().as_ref(), title);
	}

	//==============================================================================
	/// 시스템 클립보드에 글 쓰기. (데스크탑 arboard, 웹 navigator.clipboard.writeText. 원본 UIInputField.writeClipboard 자리)
	///
	/// # 인자
	/// - `text`: 쓸 글.
	//==============================================================================
	pub fn write_clipboard_text(&self, text: &str) {
		platform::write_clipboard_text(text);
	}

	//==============================================================================
	/// 시스템 클립보드 글 읽기. (데스크탑만 그 자리에서 읽는다. 웹은 비동기라 None 이고 read_clipboard_text_with_callback 으로 읽는다)
	///
	/// # 돌려줌
	/// 클립보드 글. (웹, 또는 클립보드를 못 읽으면 None)
	//==============================================================================
	pub fn read_clipboard_text(&self) -> Option<String> {
		platform::read_clipboard_text()
	}

	//==============================================================================
	/// 시스템 클립보드 글을 읽어 콜백에 넘기기. (원본 UIInputField.readClipboard 가 돌려주는 Promise 의 then 자리, 못 읽거나 거부되면 빈 글)
	/// - 웹은 navigator.clipboard.readText 가 끝난 뒤 부르고, 데스크탑은 그 자리에서 읽어 바로 부른다.
	///
	/// # 인자
	/// - `callback`: 읽은 글을 받는 함수. (못 읽거나 거부되면 빈 글)
	///
	/// # 예제
	/// 붙여넣을 글 읽기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn paste_text(engine: &Engine) {
	/// 	engine.read_clipboard_text_with_callback(|clipboard_text| {
	/// 		println!("{}", clipboard_text);
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn read_clipboard_text_with_callback(&self, callback: impl FnOnce(String) + 'static) {
		platform::read_clipboard_text_with_callback(Box::new(callback));
	}

	//==============================================================================
	/// 시스템 클립보드 글 읽기. (원본 await engine.readClipboardText(), 클립보드가 없거나 거부되면 원본 null 자리의 None)
	/// - 웹은 navigator.clipboard.readText 가 끝난 뒤, 데스크탑은 그 자리에서 읽어 풀린다.
	///
	/// # 돌려줌
	/// 클립보드 글로 풀리는 Promise. (클립보드가 없거나 거부되면 None)
	///
	/// # 예제
	/// 엔진 작업에서 클립보드 글 기다리기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn paste_text(engine: &Engine) {
	/// 	engine.spawn_task(|mut engine_context| async move {
	/// 		let clipboard_text = engine_context.with(|engine| engine.read_clipboard_text_async()).await;
	/// 		println!("{}", clipboard_text.unwrap_or_default());
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn read_clipboard_text_async(&self) -> Promise<Option<String>> {
		let (clipboard_promise, clipboard_resolver) = Promise::create();
		platform::read_optional_clipboard_text_with_callback(Box::new(move |clipboard_text: Option<String>| {
			clipboard_resolver.resolve(clipboard_text);
		}));
		clipboard_promise
	}

	//==============================================================================
	/// 3D 색 공간 반환. (원본 getColorSpace, EngineConfiguration::color_space, 생성 때 정한 값이라 바뀌지 않는다)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	///
	/// # 예제
	/// 선형 색 공간인 엔진에서 툰 렌더러를 지으면 렌더러도 선형
	/// ```rust,no_run
	/// use vanilla::{ColorSpace, Engine, EngineConfiguration, ToonRenderer};
	///
	/// let mut engine_configuration = EngineConfiguration::new();
	/// engine_configuration.color_space = ColorSpace::Linear;
	/// let engine = Engine::new(engine_configuration);
	/// assert_eq!(engine.get_color_space(), ColorSpace::Linear);
	/// if let Some(graphic) = engine.get_graphic() {
	/// 	assert_eq!(graphic.get_color_space(), ColorSpace::Linear);
	/// 	let renderer = ToonRenderer::new(graphic.get_gl()).unwrap();
	/// 	assert_eq!(renderer.get_color_space(), ColorSpace::Linear);
	/// }
	/// ```
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 품질 설정 반환. (원본 getQualitySettings, EngineConfiguration 의 quality_level, quality_values 로 지은 것)
	/// - 바꾸려면 get_quality_settings_mut 이다. 바뀜 알림은 다음 프레임 첫머리에 엔진이 빌림을 놓고 부르므로 알림 안에서 다시 빌려도 된다.
	///
	/// # 돌려줌
	/// 엔진의 품질 설정.
	///
	/// # 예제
	/// 처음 단계와 덮어쓴 값 읽기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, QualityItem, QualityLevel, QualityValue};
	///
	/// let mut engine_configuration = EngineConfiguration::new();
	/// engine_configuration.quality_level = Some(QualityLevel::Low);
	/// engine_configuration.quality_values = vec![QualityValue::RenderScale(0.75)];
	/// let engine = Engine::new(engine_configuration);
	/// let quality_settings = engine.get_quality_settings();
	/// assert_eq!(quality_settings.get_level(), QualityLevel::Low);
	/// assert_eq!(quality_settings.get_value(QualityItem::RenderScale), QualityValue::RenderScale(0.75));
	/// ```
	//==============================================================================
	#[track_caller]
	pub fn get_quality_settings(&self) -> Ref<'_, QualitySettings> {
		crate::core::globalengine::borrow_engine_field(&self.quality_settings, "Engine::get_quality_settings", "품질 설정")
	}

	//==============================================================================
	/// 품질 설정 반환. (변경용)
	/// - 플레이어 설정 화면에서 단계를 고르거나 항목을 바꾼다. 바꾼 값은 다음 프레임부터 걸린다.
	///   화면 MSAA(screen_msaa_sample_count)만 기본 Canvas 길에서 다음 실행부터 걸린다. (EngineConfiguration::screen_msaa_path 가 Engine 이면 다음 프레임부터)
	///
	/// # 돌려줌
	/// 엔진의 품질 설정.
	///
	/// # 예제
	/// 플레이어가 고른 단계와 화면 MSAA 걸기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, QualityLevel, QualityValue};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let mut quality_settings = engine.get_quality_settings_mut();
	/// quality_settings.set_level(QualityLevel::High);
	/// quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(2));
	/// assert_eq!(quality_settings.read_values().screen_msaa_sample_count, 2);
	/// ```
	//==============================================================================
	#[track_caller]
	pub fn get_quality_settings_mut(&self) -> RefMut<'_, QualitySettings> {
		crate::core::globalengine::borrow_engine_field_mut(&self.quality_settings, "Engine::get_quality_settings_mut", "품질 설정")
	}

	//==============================================================================
	/// 품질 설정의 모아 둔 바뀜 알리기. (프레임 첫머리, 빌림을 놓고 리스너를 부른다, 알림 중에 뺀 리스너는 부르지 않는다)
	//==============================================================================
	fn dispatch_quality_changes(&self) {
		let notification = self.quality_settings.borrow_mut().take_change_notification();
		let notification = match notification {
			Some(notification) => {
				notification
			}
			None => {
				return;
			}
		};
		for (listener_id, listener) in notification.listener_entry_list.iter() {
			if !self.quality_settings.borrow().is_listener_registered(*listener_id) {
				continue;
			}
			notification.call_listener(listener);
		}
	}

	//==============================================================================
	/// 엔진 설정 반환.
	///
	/// # 돌려줌
	/// Engine::new 에 넘긴 설정. (set_maximum_frame_per_second 가 바꾼 최대 FPS 도 여기에 있다)
	//==============================================================================
	#[track_caller]
	pub fn get_engine_configuration(&self) -> Ref<'_, EngineConfiguration> {
		crate::core::globalengine::borrow_engine_field(&self.engine_configuration, "Engine::get_engine_configuration", "설정")
	}

	//==============================================================================
	/// 최대 FPS 설정. (실행 중에 바꿀 수 있다, 0 이면 제한하지 않는다. 0 보다 작거나 유한하지 않으면 0)
	/// - EngineConfiguration.maximum_frame_per_second 에 적는다. 플랫폼이 프레임마다 그 값을 읽어 다음 프레임부터 따른다.
	///
	/// # 인자
	/// - `maximum_frame_per_second`: 초당 최대 프레임 수. (0 이면 제한 없음)
	///
	/// # 예제
	/// 실행 중에 30 FPS 로 묶고, 잘못된 값은 제한 없음으로
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.set_maximum_frame_per_second(30.0);
	/// assert_eq!(engine.get_maximum_frame_per_second(), 30.0);
	/// engine.set_maximum_frame_per_second(-5.0);
	/// assert_eq!(engine.get_maximum_frame_per_second(), 0.0);
	/// ```
	//==============================================================================
	pub fn set_maximum_frame_per_second(&self, maximum_frame_per_second: f64) {
		if !maximum_frame_per_second.is_finite() || maximum_frame_per_second < 0.0 {
			self.engine_configuration.borrow_mut().maximum_frame_per_second = 0.0;
			return;
		}
		self.engine_configuration.borrow_mut().maximum_frame_per_second = maximum_frame_per_second;
	}

	//==============================================================================
	/// 최대 FPS 반환. (0 이면 제한하지 않음)
	///
	/// # 돌려줌
	/// 초당 최대 프레임 수. (기본 0)
	//==============================================================================
	pub fn get_maximum_frame_per_second(&self) -> f64 {
		self.engine_configuration.borrow().maximum_frame_per_second
	}

	//==============================================================================
	/// 전역 LOD 배율 설정. (원본 setLodBias, 유니티 QualitySettings.lodBias, 실행 중에 바꿀 수 있다)
	/// - LodGroup 이 화면 높이 비율에 곱한다. 1 보다 크면 멀리까지 고운 단계를 쓰고, 작으면 가까이서도 거친 단계로 바꾼다.
	/// - 0 보다 크고 유한한 수가 아니면 1 로 둔다.
	/// - 부르면 품질 항목 LodBias 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `lod_bias`: LOD 배율. (기본 1)
	///
	/// # 예제
	/// 낮은 품질에서 거친 단계로 일찍 바꾸기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.set_lod_bias(0.7);
	/// assert_eq!(engine.get_lod_bias(), 0.7);
	/// engine.set_lod_bias(-1.0);
	/// assert_eq!(engine.get_lod_bias(), 1.0);
	/// ```
	//==============================================================================
	pub fn set_lod_bias(&self, lod_bias: f64) {
		self.is_lod_bias_quality_following.set(false);
		if !lod_bias.is_finite() || lod_bias <= 0.0 {
			self.lod_bias.set(1.0);
			return;
		}
		self.lod_bias.set(lod_bias);
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 엔진이 따르는 항목은 LodBias 와 FoliageDensityScale 이다. 다른 항목은 무시한다. (화면 MSAA 는 항상 품질 설정을 따른다)
	/// - true 면 다음 프레임 머리에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::LodBias, QualityItem::FoliageDensityScale)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// LOD 배율을 게임이 정했다가 다시 품질 단계에 맡기기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, QualityItem};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.set_lod_bias(0.7);
	/// assert!(!engine.is_quality_following(QualityItem::LodBias));
	/// engine.set_quality_following(QualityItem::LodBias, true);
	/// assert!(engine.is_quality_following(QualityItem::LodBias));
	/// ```
	//==============================================================================
	pub fn set_quality_following(&self, item: crate::core::qualitysettings::QualityItem, is_following: bool) {
		if item == crate::core::qualitysettings::QualityItem::FoliageDensityScale {
			self.is_foliage_density_quality_following.set(is_following);
			if is_following {
				self.applied_foliage_density_quality_change_serial.set(None);
			}
			return;
		}
		if item != crate::core::qualitysettings::QualityItem::LodBias {
			return;
		}
		self.is_lod_bias_quality_following.set(is_following);
		if is_following {
			self.applied_lod_bias_quality_change_serial.set(None);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (엔진이 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: crate::core::qualitysettings::QualityItem) -> bool {
		if item == crate::core::qualitysettings::QualityItem::FoliageDensityScale {
			return self.is_foliage_density_quality_following.get();
		}
		if item != crate::core::qualitysettings::QualityItem::LodBias {
			return false;
		}
		self.is_lod_bias_quality_following.get()
	}

	//==============================================================================
	/// 전역 LOD 배율 반환.
	///
	/// # 돌려줌
	/// LOD 배율. (기본 1)
	//==============================================================================
	pub fn get_lod_bias(&self) -> f64 {
		self.lod_bias.get()
	}

	//==============================================================================
	/// 전역 뿌리기 밀도 배율 설정. (원본 setFoliageDensityScale, 언리얼 foliage.DensityScale, 유니티 Terrain.detailObjectDensity, 실행 중에 바꿀 수 있다)
	/// - Foliage3D 가 밀도 배율을 받는 종류(FoliageType::is_density_scaled)에서 심은 것의 이만큼만 그린다. 받지 않는 종류는 그대로다. 심은 자료는 바뀌지 않는다.
	/// - 빠지는 것은 심은 자리로 정해져 카메라가 움직여도 바뀌지 않고, 배율을 올리면 그리던 것에 더해지기만 한다. 그림자와 광선에서도 함께 빠진다.
	/// - 0 과 1 사이로 자르고, 유한한 수가 아니면 1 로 둔다.
	/// - 부르면 품질 항목 FoliageDensityScale 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `foliage_density_scale`: 그리는 몫. (0 ~ 1, 기본 1)
	///
	/// # 예제
	/// 낮은 품질에서 풀을 반만 그리기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// engine.set_foliage_density_scale(0.5);
	/// assert_eq!(engine.get_foliage_density_scale(), 0.5);
	/// engine.set_foliage_density_scale(3.0);
	/// assert_eq!(engine.get_foliage_density_scale(), 1.0);
	/// assert!(!engine.is_quality_following(vanilla::QualityItem::FoliageDensityScale));
	/// ```
	//==============================================================================
	pub fn set_foliage_density_scale(&self, foliage_density_scale: f64) {
		self.is_foliage_density_quality_following.set(false);
		self.foliage_density_scale.set(if foliage_density_scale.is_finite() { foliage_density_scale.clamp(0.0, 1.0) } else { 1.0 });
	}

	//==============================================================================
	/// 전역 뿌리기 밀도 배율 반환. (원본 getFoliageDensityScale)
	///
	/// # 돌려줌
	/// 그리는 몫. (0 ~ 1, 기본 1)
	//==============================================================================
	pub fn get_foliage_density_scale(&self) -> f64 {
		self.foliage_density_scale.get()
	}

	//==============================================================================
	/// 시간 관리자.
	///
	/// # 돌려줌
	/// 엔진의 시간 관리자. (프레임 간격, 누적 시간, 초당 프레임 수)
	//==============================================================================
	#[track_caller]
	pub fn get_time_manager(&self) -> Ref<'_, TimeManager> {
		crate::core::globalengine::borrow_engine_field(&self.time_manager, "Engine::get_time_manager", "시간 매니저")
	}

	//==============================================================================
	/// 시간 관리자. (변경용)
	///
	/// # 돌려줌
	/// 엔진의 시간 관리자. (시간 배율, 프레임 간격 상한을 바꾼다)
	//==============================================================================
	#[track_caller]
	pub fn get_time_manager_mut(&self) -> RefMut<'_, TimeManager> {
		crate::core::globalengine::borrow_engine_field_mut(&self.time_manager, "Engine::get_time_manager_mut", "시간 매니저")
	}

	//==============================================================================
	/// 뷰 매니저.
	///
	/// # 돌려줌
	/// 엔진의 뷰 매니저. (뷰 크기, 뷰 영역, 세이프 에어리어)
	//==============================================================================
	#[track_caller]
	pub fn get_view_manager(&self) -> Ref<'_, ViewManager> {
		crate::core::globalengine::borrow_engine_field(&self.view_manager, "Engine::get_view_manager", "뷰 매니저")
	}

	//==============================================================================
	/// 뷰 매니저. (변경용)
	///
	/// # 돌려줌
	/// 엔진의 뷰 매니저. (뷰 스케일 모드, 렌더 배율 상한 같은 설정을 바꾼다)
	//==============================================================================
	#[track_caller]
	pub fn get_view_manager_mut(&self) -> RefMut<'_, ViewManager> {
		crate::core::globalengine::borrow_engine_field_mut(&self.view_manager, "Engine::get_view_manager_mut", "뷰 매니저")
	}

	//==============================================================================
	/// 입력 매니저.
	///
	/// # 돌려줌
	/// 엔진의 입력 매니저. (키, 마우스, 터치, 휠)
	//==============================================================================
	#[track_caller]
	pub fn get_input_manager(&self) -> Ref<'_, InputManager> {
		crate::core::globalengine::borrow_engine_field(&self.input_manager, "Engine::get_input_manager", "입력 매니저")
	}

	//==============================================================================
	/// 입력 매니저. (변경용)
	///
	/// # 돌려줌
	/// 엔진의 입력 매니저.
	//==============================================================================
	#[track_caller]
	pub fn get_input_manager_mut(&self) -> RefMut<'_, InputManager> {
		crate::core::globalengine::borrow_engine_field_mut(&self.input_manager, "Engine::get_input_manager_mut", "입력 매니저")
	}

	//==============================================================================
	/// 마우스 커서. (켜면 프레임 끝마다 창이나 캔버스의 커서를 정한다)
	///
	/// # 돌려줌
	/// 엔진의 마우스 커서. (단추는 &Engine 으로 mark_over_button 을 부른다)
	//==============================================================================
	#[track_caller]
	pub fn get_pointer_cursor(&self) -> Ref<'_, PointerCursor> {
		crate::core::globalengine::borrow_engine_field(&self.pointer_cursor, "Engine::get_pointer_cursor", "포인터 커서")
	}

	//==============================================================================
	/// 마우스 커서. (변경용)
	///
	/// # 돌려줌
	/// 엔진의 마우스 커서. (켜기, 화면 커서, 그림 커서를 정한다)
	//==============================================================================
	#[track_caller]
	pub fn get_pointer_cursor_mut(&self) -> RefMut<'_, PointerCursor> {
		crate::core::globalengine::borrow_engine_field_mut(&self.pointer_cursor, "Engine::get_pointer_cursor_mut", "포인터 커서")
	}

	//==============================================================================
	/// 주된 손이 손가락인지. (CSS 의 pointer: coarse, 데스크탑은 크로미엄처럼 윈도우 태블릿과 리눅스 터치스크린 기기에서 참)
	///
	/// # 돌려줌
	/// 주된 손이 손가락이면 true. (맥은 늘 false)
	//==============================================================================
	pub fn is_coarse_pointer(&self) -> bool {
		platform::is_coarse_pointer()
	}

	//==============================================================================
	/// 오디오 매니저. (메서드가 &self 라 컴포넌트가 받는 &Engine 으로도 플레이어를 만들 수 있다)
	///
	/// # 돌려줌
	/// 엔진의 오디오 매니저.
	//==============================================================================
	#[track_caller]
	pub fn get_audio_manager(&self) -> Ref<'_, AudioManager> {
		crate::core::globalengine::borrow_engine_field(&self.audio_manager, "Engine::get_audio_manager", "소리 매니저")
	}

	//==============================================================================
	/// 오디오 매니저. (가변)
	///
	/// # 돌려줌
	/// 엔진의 오디오 매니저.
	//==============================================================================
	#[track_caller]
	pub fn get_audio_manager_mut(&self) -> RefMut<'_, AudioManager> {
		crate::core::globalengine::borrow_engine_field_mut(&self.audio_manager, "Engine::get_audio_manager_mut", "소리 매니저")
	}

	//==============================================================================
	/// 플랫폼 정보. (원본 Platform, 운영체제와 브라우저 종류)
	///
	/// # 돌려줌
	/// 엔진을 만들 때 읽은 플랫폼 정보.
	//==============================================================================
	#[track_caller]
	pub fn get_platform(&self) -> Ref<'_, Platform> {
		crate::core::globalengine::borrow_engine_field(&self.platform, "Engine::get_platform", "플랫폼")
	}

	//==============================================================================
	/// 페이지가 가려져 있는지. (다른 탭, 앱 전환, 창이 가려짐. 데스크탑은 창 가림(맥, X11), 최소화(윈도우), 앱 멈춤, 웨이랜드 프레임 콜백이 3 초 넘게 오지 않음)
	///
	/// # 돌려줌
	/// 마지막 페이지 이벤트가 Hidden 이면 true. (Visible 이 오면 false, 처음 false)
	//==============================================================================
	pub fn is_page_hidden(&self) -> bool {
		self.is_page_hidden.get()
	}

	//==============================================================================
	/// 페이지 이벤트 리스너 더하기. (리스너를 버리면 더 부르지 않는다, &Engine 으로도 더할 수 있다)
	///
	/// # 인자
	/// - `page_event_listener`: 더할 리스너. (엔진은 약한 참조로 든다, 부른 쪽이 살려 둔다)
	///
	/// # 예제
	/// 가려짐과 포커스 이벤트 받기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, PageEvent, PageEventListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let received_list: Rc<RefCell<Vec<PageEvent>>> = Rc::new(RefCell::new(Vec::new()));
	/// let listener_received_list = received_list.clone();
	/// let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
	/// 	listener_received_list.borrow_mut().push(page_event);
	/// }));
	/// engine.add_page_event_listener(&page_event_listener);
	/// engine.dispatch_page_event(PageEvent::Hidden);
	/// assert!(engine.is_page_hidden());
	/// engine.dispatch_page_event(PageEvent::Visible);
	/// assert_eq!(*received_list.borrow(), vec![PageEvent::Hidden, PageEvent::Visible]);
	/// engine.remove_page_event_listener(&page_event_listener);
	/// engine.dispatch_page_event(PageEvent::Focused);
	/// assert_eq!(received_list.borrow().len(), 2);
	/// ```
	//==============================================================================
	pub fn add_page_event_listener(&self, page_event_listener: &PageEventListener) {
		self.page_event_listener_list.borrow_mut().push(Rc::downgrade(page_event_listener));
	}

	//==============================================================================
	/// 페이지 이벤트 리스너 빼기. (같은 리스너를 더 부르지 않는다, 버린 리스너도 빠진다)
	///
	/// # 인자
	/// - `page_event_listener`: 뺄 리스너. (add_page_event_listener 에 넘긴 것)
	//==============================================================================
	pub fn remove_page_event_listener(&self, page_event_listener: &PageEventListener) {
		let target_listener = Rc::downgrade(page_event_listener);
		self.page_event_listener_list.borrow_mut().retain(|weak_listener| weak_listener.strong_count() > 0 && !weak_listener.ptr_eq(&target_listener));
	}

	//==============================================================================
	/// 페이지 이벤트 알리기. (플랫폼이 부르고, 원본처럼 게임이 불러도 된다. 가려짐을 적고 살아 있는 리스너에 그 자리에서 넘긴다)
	/// - 리스너가 다른 일로 빌려져 있으면 그 리스너는 이번 이벤트를 건너뛴다.
	///
	/// # 인자
	/// - `page_event`: 알릴 이벤트. (Hidden 이면 가려짐을 적고 Visible 이면 지운다)
	//==============================================================================
	pub fn dispatch_page_event(&self, page_event: PageEvent) {
		match page_event {
			PageEvent::Hidden => {
				self.is_page_hidden.set(true);
			}
			PageEvent::Visible => {
				self.is_page_hidden.set(false);
			}
			PageEvent::PointerLocked => {
				self.is_pointer_locked.set(true);
			}
			PageEvent::PointerUnlocked => {
				self.is_pointer_locked.set(false);
			}
			PageEvent::FullscreenEntered => {
				self.is_fullscreen.set(true);
			}
			PageEvent::FullscreenExited => {
				self.is_fullscreen.set(false);
			}
			_ => {
			}
		}
		let listener_list: Vec<PageEventListener> = {
			let mut page_event_listener_list = self.page_event_listener_list.borrow_mut();
			page_event_listener_list.retain(|weak_listener| weak_listener.strong_count() > 0);
			page_event_listener_list.iter().filter_map(|weak_listener| weak_listener.upgrade()).collect()
		};
		for page_event_listener in listener_list {
			if let Ok(mut listener) = page_event_listener.try_borrow_mut() {
				(*listener)(page_event);
			}
		}
	}

	//==============================================================================
	/// 그래픽 컨텍스트 이벤트 리스너 더하기. (원본 addGraphicContextEventListener, 리스너를 버리면 더 부르지 않는다)
	/// - 컨텍스트를 잃으면 Lost, 되살아나 엔진이 기본 자원을 다시 지으면 Restored 를 넘긴다. 잃은 동안 엔진은 그리지 않고 씬 갱신만 한다.
	/// - 웹과, 끼운 그래픽 장치(DirectX 12, Metal, 바깥 플랫폼의 장치)로 도는 네이티브에서 같게 온다. 데스크탑은 드라이버를 새로 깔거나 GPU 가 재설정되면 잃고, 엔진이 같은 창에 새 장치를 지은 뒤 Restored 가 온다. OpenGL 로 도는 데스크탑에서는 오지 않는다.
	/// - 그림과 글자와 2D 의 효과는 엔진이 되살린다. 게임이 지은 셰이더와 렌더 타깃과 3D 렌더러와 메시는 Restored 에서 게임이 다시 짓는다. 옛것을 지우지 않아도 되고, 지워도 새것을 건드리지 않는다.
	///
	/// # 인자
	/// - `graphic_context_event_listener`: 더할 리스너. (엔진은 약한 참조로 든다, 부른 쪽이 살려 둔다)
	///
	/// # 예제
	/// 컨텍스트를 되살리면 게임의 GL 객체 다시 짓기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, GraphicContextEvent, GraphicContextEventListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let received_list: Rc<RefCell<Vec<GraphicContextEvent>>> = Rc::new(RefCell::new(Vec::new()));
	/// let listener_received_list = received_list.clone();
	/// let graphic_context_event_listener: GraphicContextEventListener = Rc::new(RefCell::new(move |graphic_context_event: GraphicContextEvent| {
	/// 	listener_received_list.borrow_mut().push(graphic_context_event);
	/// }));
	/// engine.add_graphic_context_event_listener(&graphic_context_event_listener);
	/// engine.dispatch_graphic_context_event(GraphicContextEvent::Lost);
	/// engine.dispatch_graphic_context_event(GraphicContextEvent::Restored);
	/// assert_eq!(*received_list.borrow(), vec![GraphicContextEvent::Lost, GraphicContextEvent::Restored]);
	/// ```
	//==============================================================================
	pub fn add_graphic_context_event_listener(&self, graphic_context_event_listener: &GraphicContextEventListener) {
		self.graphic_context_event_listener_list.borrow_mut().push(Rc::downgrade(graphic_context_event_listener));
	}

	//==============================================================================
	/// 그래픽 컨텍스트 이벤트 리스너 빼기. (원본 removeGraphicContextEventListener, 버린 리스너도 빠진다)
	///
	/// # 인자
	/// - `graphic_context_event_listener`: 뺄 리스너. (add_graphic_context_event_listener 에 넘긴 것)
	///
	/// # 예제
	/// 더한 리스너 빼기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, GraphicContextEvent, GraphicContextEventListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let count = Rc::new(RefCell::new(0));
	/// let listener_count = count.clone();
	/// let graphic_context_event_listener: GraphicContextEventListener = Rc::new(RefCell::new(move |_graphic_context_event: GraphicContextEvent| {
	/// 	*listener_count.borrow_mut() += 1;
	/// }));
	/// engine.add_graphic_context_event_listener(&graphic_context_event_listener);
	/// engine.remove_graphic_context_event_listener(&graphic_context_event_listener);
	/// engine.dispatch_graphic_context_event(GraphicContextEvent::Lost);
	/// assert_eq!(*count.borrow(), 0);
	/// ```
	//==============================================================================
	pub fn remove_graphic_context_event_listener(&self, graphic_context_event_listener: &GraphicContextEventListener) {
		let target_listener = Rc::downgrade(graphic_context_event_listener);
		self.graphic_context_event_listener_list.borrow_mut().retain(|weak_listener| weak_listener.strong_count() > 0 && !weak_listener.ptr_eq(&target_listener));
	}

	//==============================================================================
	/// 그래픽 컨텍스트 이벤트 알리기. (플랫폼이 부른다, 살아 있는 리스너에 그 자리에서 넘긴다)
	/// - 리스너가 다른 일로 빌려져 있으면 그 리스너는 이번 이벤트를 건너뛴다.
	///
	/// # 인자
	/// - `graphic_context_event`: 알릴 이벤트.
	//==============================================================================
	pub fn dispatch_graphic_context_event(&self, graphic_context_event: GraphicContextEvent) {
		let listener_list: Vec<GraphicContextEventListener> = {
			let mut graphic_context_event_listener_list = self.graphic_context_event_listener_list.borrow_mut();
			graphic_context_event_listener_list.retain(|weak_listener| weak_listener.strong_count() > 0);
			graphic_context_event_listener_list.iter().filter_map(|weak_listener| weak_listener.upgrade()).collect()
		};
		for graphic_context_event_listener in listener_list {
			if let Ok(mut listener) = graphic_context_event_listener.try_borrow_mut() {
				(*listener)(graphic_context_event);
			}
		}
	}

	//==============================================================================
	/// 그래픽 오류 리스너 더하기. (원본 addGraphicErrorListener, 리스너를 버리면 더 부르지 않는다)
	/// - 엔진이 셰이더 프로그램을 짓지 못했을 때(툰 렌더러의 머티리얼, 화면 효과의 패스, resolve_shader_program 의 프로그램) 한 번 알린다.
	///   짓지 못한 프로그램은 다시 짓지 않고 건너뛰어 그리므로, 게임은 이 알림으로 대체 그리기나 오류 보고를 정한다.
	///   컨텍스트를 잃은 탓의 실패는 셰이더 탓이 아니라 알리지 않고, 기억하지도 않는다.
	///
	/// # 인자
	/// - `graphic_error_listener`: 더할 리스너. (엔진은 약한 참조로 든다, 부른 쪽이 살려 둔다)
	///
	/// # 예제
	/// 셰이더 짓기 실패를 받아 기록하기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, GraphicError, GraphicErrorKind, GraphicErrorListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let failed_name_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
	/// let listener_failed_name_list = failed_name_list.clone();
	/// let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |graphic_error: &GraphicError| {
	/// 	if graphic_error.kind == GraphicErrorKind::ShaderBuildFailed {
	/// 		listener_failed_name_list.borrow_mut().push(graphic_error.name.clone());
	/// 	}
	/// }));
	/// engine.add_graphic_error_listener(&graphic_error_listener);
	/// engine.dispatch_graphic_error(&GraphicError { kind: GraphicErrorKind::ShaderBuildFailed, name: String::from("stripe"), error: String::from("compile failed") });
	/// assert_eq!(*failed_name_list.borrow(), vec![String::from("stripe")]);
	/// ```
	//==============================================================================
	pub fn add_graphic_error_listener(&self, graphic_error_listener: &GraphicErrorListener) {
		self.graphic_error_listener_list.borrow_mut().push(Rc::downgrade(graphic_error_listener));
	}

	//==============================================================================
	/// 그래픽 오류 리스너 빼기. (원본 removeGraphicErrorListener, 버린 리스너도 빠진다)
	///
	/// # 인자
	/// - `graphic_error_listener`: 뺄 리스너. (add_graphic_error_listener 에 넘긴 것)
	///
	/// # 예제
	/// 더한 오류 리스너 빼기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, GraphicError, GraphicErrorKind, GraphicErrorListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let count = Rc::new(RefCell::new(0));
	/// let listener_count = count.clone();
	/// let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |_graphic_error: &GraphicError| {
	/// 	*listener_count.borrow_mut() += 1;
	/// }));
	/// engine.add_graphic_error_listener(&graphic_error_listener);
	/// engine.remove_graphic_error_listener(&graphic_error_listener);
	/// engine.dispatch_graphic_error(&GraphicError { kind: GraphicErrorKind::ShaderBuildFailed, name: String::from("stripe"), error: String::new() });
	/// assert_eq!(*count.borrow(), 0);
	/// ```
	//==============================================================================
	pub fn remove_graphic_error_listener(&self, graphic_error_listener: &GraphicErrorListener) {
		let target_listener = Rc::downgrade(graphic_error_listener);
		self.graphic_error_listener_list.borrow_mut().retain(|weak_listener| weak_listener.strong_count() > 0 && !weak_listener.ptr_eq(&target_listener));
	}

	//==============================================================================
	/// 그래픽 오류 알리기. (엔진이 부른다, 살아 있는 리스너에 그 자리에서 넘긴다)
	/// - 리스너가 다른 일로 빌려져 있으면 그 리스너는 이번 오류를 건너뛴다.
	///
	/// # 인자
	/// - `graphic_error`: 알릴 오류. (kind, name, error)
	//==============================================================================
	pub fn dispatch_graphic_error(&self, graphic_error: &GraphicError) {
		let listener_list: Vec<GraphicErrorListener> = {
			let mut graphic_error_listener_list = self.graphic_error_listener_list.borrow_mut();
			graphic_error_listener_list.retain(|weak_listener| weak_listener.strong_count() > 0);
			graphic_error_listener_list.iter().filter_map(|weak_listener| weak_listener.upgrade()).collect()
		};
		for graphic_error_listener in listener_list {
			if let Ok(mut listener) = graphic_error_listener.try_borrow_mut() {
				(*listener)(graphic_error);
			}
		}
	}

	//==============================================================================
	/// 지금 프레임의 번호. (원본처럼 run 전에는 0 이고 첫 프레임이 1, 검증용 화면 저장의 프레임 번호도 이것)
	///
	/// # 돌려줌
	/// 지금 프레임 번호. (run 을 부르면 1 이 되고 프레임을 마칠 때마다 1 씩 는다)
	//==============================================================================
	pub fn get_frame_number(&self) -> u64 {
		self.frame_number.get()
	}

	//==============================================================================
	/// 엔진 판 글.
	///
	/// # 돌려줌
	/// 엔진 판. ("0.3.2" 꼴)
	//==============================================================================
	pub fn get_version_string(&self) -> String {
		self.version.to_string()
	}

	//==============================================================================
	/// 검증용 화면 저장 요청. (그 프레임을 다 그린 뒤 화면의 PNG 바이트를 넘긴다, 원본 requestFrameCapture 는 PNG data URL 을 프로미스로 넘긴다)
	/// - 이미 지난 번호면 이번(프레임 사이에 부르면 다음) 프레임을 저장한다.
	/// - 주소 쿼리(웹 ?capture=120,240&captureName=shot_{frame}.png&captureExit=1)와 환경 변수(데스크탑 VANILLA_CAPTURE_*)로도 건다.
	///
	/// # 인자
	/// - `frame_number`: 저장할 프레임 번호. (지난 번호면 지금 프레임)
	/// - `capture_handler`: 그 프레임 화면의 PNG 바이트를 받는 함수.
	///
	/// # 예제
	/// 120 번째 프레임을 파일로 저장하기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn capture_frame(engine: &Engine) {
	/// 	engine.request_frame_capture(120, Box::new(|png_bytes: &[u8]| {
	/// 		std::fs::write("capture_120.png", png_bytes).unwrap();
	/// 	}));
	/// }
	/// ```
	//==============================================================================
	pub fn request_frame_capture(&self, frame_number: u64, capture_handler: FrameCaptureHandler) {
		let target_frame_number = frame_number.max(self.frame_number.get());
		self.frame_capture_handler_map.borrow_mut().entry(target_frame_number).or_default().push(capture_handler);
	}

	//==============================================================================
	/// 검증용 화면 저장 요청. (원본 await engine.requestFrameCapture(번호), 그 프레임을 다 그린 화면의 PNG 바이트로 풀리는 Promise. 원본은 PNG data URL)
	///
	/// # 인자
	/// - `frame_number`: 저장할 프레임 번호. (지난 번호면 지금 프레임)
	///
	/// # 돌려줌
	/// 그 프레임 화면의 PNG 바이트로 풀리는 Promise.
	//==============================================================================
	pub fn request_frame_capture_async(&self, frame_number: u64) -> Promise<Vec<u8>> {
		let (capture_promise, capture_resolver) = Promise::create();
		self.request_frame_capture(frame_number, Box::new(move |png_bytes: &[u8]| {
			capture_resolver.resolve(png_bytes.to_vec());
		}));
		capture_promise
	}

	//==============================================================================
	/// GPU 처리량 재기. (원본 measureGpuThroughput, 지금 장면을 갱신 없이 그리기만 잇달아 하고 GPU 가 다 그리길 기다린 프레임당 시간)
	/// - 지금 장면을 씬 갱신(tick) 없이 엔진 프레임과 같은 그리기 길로 frame_count 번 잇달아 그리고, 1 화소 읽기로 GPU 가 다 그리길 기다린 벽시계 시간을 프레임 수로 나눈다.
	///   그리는 쪽(CPU 의 GL 명령 쓰기), 드라이버, GPU 실행 가운데 가장 느린 단의 몫이다. GPU 가 가장 느리면 GPU 가 실제로 한 프레임을 그리는 시간이다.
	/// - 다음 엔진 갱신부터 시작한다. 데움 10 프레임 뒤 30 프레임씩 덩이로 나눠 갱신 하나에 한 덩이를 그리고 덩이마다 GPU 를 기다린다. (한 번에 길게 막지 않는다, 덩이 사이는 재지 않는다)
	/// - 재는 동안 엔진 시간, 입력, 프레임 번호, 화면 크기 맞추기, 찍기는 서 있고 씬의 tick 을 부르지 않는다. 씬의 draw 가 게임 상태를 바꾸지 않으면 게임 상태는 그대로다. 다 재면 엔진 루프가 그대로 이어 돈다.
	/// - 같은 상태를 되풀이해 그리므로 바뀐 것만 다시 그리는 캐시(그림자 OnChange 같은)는 다시 굽지 않는다. 화면에 내는 것(합성)은 덩이마다 마지막 프레임만 한다.
	/// - 재는 중에 또 부르거나, 엔진 루프가 돌기 전이거나, frame_count 가 0 이면 Err 로 풀린다.
	///
	/// # 인자
	/// - `frame_count`: 잴 프레임 수. (1 이상, 데움은 빼고 센다)
	///
	/// # 돌려줌
	/// GpuThroughput 으로 풀리는 Promise. (실패하면 Err(까닭))
	///
	/// # 예제
	/// 지금 장면의 GPU 처리량 재기
	/// ```rust,no_run
	/// use vanilla::{Engine, GpuThroughput};
	///
	/// fn measure(engine: &'static Engine) {
	/// 	engine.spawn_task(|mut engine_context| async move {
	/// 		let result: Result<GpuThroughput, String> = engine_context.with(|engine| engine.measure_gpu_throughput(60)).await;
	/// 		if let Ok(throughput) = result {
	/// 			println!("{} frames, {} ms per frame", throughput.frame_count, throughput.milliseconds_per_frame);
	/// 		}
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn measure_gpu_throughput(&self, frame_count: u32) -> Promise<Result<GpuThroughput, String>> {
		let (promise, resolver) = Promise::create();
		if frame_count < 1 {
			resolver.resolve(Err(format!("frame_count is invalid: {}", frame_count)));
			return promise;
		}
		if self.gpu_throughput_measurement.borrow().is_some() {
			resolver.resolve(Err(String::from("measure_gpu_throughput is already running.")));
			return promise;
		}
		if !self.has_loop_started.get() {
			resolver.resolve(Err(String::from("measure_gpu_throughput needs a running engine loop. (call run first)")));
			return promise;
		}
		if self.graphic.borrow().is_none() {
			resolver.resolve(Err(String::from("measure_gpu_throughput needs a GL context.")));
			return promise;
		}
		*self.gpu_throughput_measurement.borrow_mut() = Some(GpuThroughputMeasurement {
			frame_count,
			warmup_frame_count: GPU_THROUGHPUT_WARMUP_FRAME_COUNT,
			measured_frame_count: 0,
			total_milliseconds: 0.0,
			chunk_milliseconds_per_frame: Vec::new(),
			resolver,
		});
		promise
	}
}

//==============================================================================
/// GPU 처리량 재기의 결과. (원본 measureGpuThroughput 이 돌려주는 { frameCount, chunkFrameCount, millisecondsPerFrame, chunkMillisecondsPerFrame })
///
/// # 예제
/// 덩이 시간의 합과 프레임 수로 프레임당 시간 맞춰 보기
/// ```rust
/// use vanilla::GpuThroughput;
///
/// let throughput = GpuThroughput {
/// 	frame_count: 4,
/// 	chunk_frame_count: 2,
/// 	milliseconds_per_frame: 1.5,
/// 	chunk_milliseconds_per_frame: vec![1.0, 2.0],
/// };
/// let chunk_total: f64 = throughput.chunk_milliseconds_per_frame.iter().map(|value| value * throughput.chunk_frame_count as f64).sum();
/// assert_eq!(chunk_total / throughput.frame_count as f64, throughput.milliseconds_per_frame);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]

pub struct GpuThroughput {
	/// 잰 프레임 수. (데움은 빼고 센다)
	pub frame_count: u32,
	/// 덩이 하나의 프레임 수.
	pub chunk_frame_count: u32,
	/// 프레임당 시간. (밀리초, 모든 덩이 시간의 합 / 프레임 수)
	pub milliseconds_per_frame: f64,
	/// 덩이마다 프레임당 시간. (밀리초)
	pub chunk_milliseconds_per_frame: Vec<f64>,
}

//==============================================================================
/// 재고 있는 GPU 처리량. (measure_gpu_throughput 이 걸고 엔진 루프가 덩이마다 진행한다)
//==============================================================================
struct GpuThroughputMeasurement {
	frame_count: u32,
	warmup_frame_count: u32,
	measured_frame_count: u32,
	total_milliseconds: f64,
	chunk_milliseconds_per_frame: Vec<f64>,
	resolver: PromiseResolver<Result<GpuThroughput, String>>,
}

//==============================================================================
/// 화면 저장 요청. (검증용, 데스크탑은 환경 변수, 웹은 원본처럼 주소 쿼리로 켠다)
/// - VANILLA_CAPTURE_PATH:   저장 경로. "{frame}" 은 프레임 번호로 바뀐다. 예: shots/shot_{frame}.png
/// - VANILLA_CAPTURE_FRAMES: 저장할 프레임 번호, 쉼표로 여럿. (기본 120, 프레임 번호는 1 에서 시작하고 0 은 첫 프레임으로 본다)
/// - VANILLA_CAPTURE_EXIT:   1 이면 마지막 저장 뒤 끝낸다.
/// - VANILLA_CAPTURE_SAMPLE_COUNT: 화면의 표본 수를 정한다. (1 이면 멀티샘플 없이, 드라이버가 다른 두 그림을 견줄 때)
/// - VANILLA_CAPTURE_SHOW_WINDOW: 1 이면 창을 보인다. (찍기 모드의 데스크탑 창은 기본으로 숨긴다)
/// - 찍기 모드는 표준 오류에 프레임마다 "Engine: 찍기 진행 프레임 <번호> / <마지막 번호>, <지난 초> 초" 를, 데스크탑은 처음에 GL 렌더러와 판을 남긴다.
/// - 찍기 모드는 결정적으로 찍게 TimeManager 의 시간이 실제 시각 대신 프레임마다 1/60 초씩 간다. (프레임 번호 x 1000 / 60 밀리초 x 0.001, 원본 ?capture 찍기 모드와 같은 셈)
///   씬의 로딩 뒤 0.3 초 기다림도 엔진 시계로 센다. (맡긴 애셋을 다 받은 뒤부터, 원본 ?capture 찍기 모드와 같다. 실제 시각으로 세면 씬이 처음 그려지는 프레임이 실행마다 밀린다)
/// - 웹: ?capture=120,240 (번호, 빈 값이면 120), captureName=파일 이름("{frame}" 은 번호, 기본 capture_{frame}.png), captureExit=1. 내려받기로 저장한다.
//==============================================================================
struct CaptureRequest {
	output_path: String,
	frame_numbers: Vec<u64>,
	is_exit_after_last_capture: bool,
}

impl CaptureRequest {
	//==============================================================================
	/// 환경 변수에서 읽기. (경로가 없으면 None)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn create_from_environment() -> Option<CaptureRequest> {
		let output_path = std::env::var("VANILLA_CAPTURE_PATH").ok()?;
		let frame_numbers_text = std::env::var("VANILLA_CAPTURE_FRAMES").unwrap_or_else(|_| String::from("120"));
		let frame_numbers = parse_capture_frame_numbers(&frame_numbers_text);
		let is_exit_after_last_capture = std::env::var("VANILLA_CAPTURE_EXIT").map(|value| value == "1").unwrap_or(false);
		Some(CaptureRequest {
			output_path,
			frame_numbers,
			is_exit_after_last_capture,
		})
	}

	//==============================================================================
	/// 주소 쿼리에서 읽기. (웹, capture 가 없으면 None)
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	fn create_from_environment() -> Option<CaptureRequest> {
		let frame_numbers_text = platform::read_page_query_value("capture")?;
		let frame_numbers = parse_capture_frame_numbers(&frame_numbers_text);
		let output_path = platform::read_page_query_value("captureName").filter(|capture_name| !capture_name.is_empty()).unwrap_or_else(|| String::from("capture_{frame}.png"));
		let is_exit_after_last_capture = platform::read_page_query_value("captureExit").map(|value| value == "1").unwrap_or(false);
		Some(CaptureRequest {
			output_path,
			frame_numbers,
			is_exit_after_last_capture,
		})
	}
}

//==============================================================================
/// 엔진 실행자. (엔진, 그래픽, 씬 목록을 들고 프레임을 돈다. 플랫폼이 들고 부른다)
/// - 게임 코드는 직접 만들지 않는다. Engine::run 이 엔진과 첫 씬으로 만들어 플랫폼에 넘긴다.
///
/// # 예제
/// Engine::run 이 실행자를 만들어 돈다
/// ```rust,no_run
/// use vanilla::{Engine, EngineConfiguration, Scene, SceneBase};
///
/// struct MainScene {
/// 	scene_base: SceneBase,
/// }
///
/// impl Scene for MainScene {
/// 	fn get_scene_base(&self) -> &SceneBase {
/// 		&self.scene_base
/// 	}
///
/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
/// 		&mut self.scene_base
/// 	}
/// }
///
/// let engine = Engine::new(EngineConfiguration::new());
/// engine.run(Box::new(MainScene { scene_base: SceneBase::new() })).unwrap();
/// ```
//==============================================================================
pub struct EngineRunner {
	pub(crate) engine: &'static Engine,
	scene_list: Vec<Box<dyn Scene>>,
	/// 내리는 중인 씬. (finalize, unload 를 불렀고 unload 가 맡긴 작업을 기다린다. 원본처럼 목록에 남아 tick 과 draw 를 받는다)
	unloading_scene_id_list: Vec<SceneId>,
	/// 목록에서 뺐지만 작업이 남아 살려 둔 씬. (tick, draw 는 받지 않고, 작업의 with 가 이 씬을 받는다)
	detached_scene_list: Vec<Box<dyn Scene>>,
	/// 내리기가 끝나기를 기다리는 Promise. (기다리는 씬 핸들 목록, 다 내리면 푼다)
	unload_waiting_list: Vec<(Vec<SceneId>, PromiseResolver<()>)>,
	start_instant: Instant,
	capture_request: Option<CaptureRequest>,
}

impl EngineRunner {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(engine: &'static Engine, scene: Box<dyn Scene>) -> EngineRunner {
		engine.load_scene(scene);
		// 엔진을 돌리기 시작하면 프레임 번호가 0 에서 1 이 된다. (원본 run 의 startEngine)
		engine.frame_number.set(engine.frame_number.get() + 1);
		EngineRunner {
			engine,
			scene_list: Vec::new(),
			unloading_scene_id_list: Vec::new(),
			detached_scene_list: Vec::new(),
			unload_waiting_list: Vec::new(),
			start_instant: Instant::now(),
			capture_request: CaptureRequest::create_from_environment(),
		}
	}

	//==============================================================================
	/// 그래픽 넘겨받기. (플랫폼이 GL 컨텍스트를 만든 뒤 한 번. 기본 폰트를 읽고 엔진에 넣는다)
	//==============================================================================
	pub(crate) fn attach_graphic(&mut self, graphic: Graphic) {
		self.engine.attach_graphic(graphic);
	}

	//==============================================================================
	/// 컨텍스트를 잃음. (웹 플랫폼은 webglcontextlost 에서, 네이티브는 끼운 그래픽 장치를 잃은 프레임 뒤에 부른다, 원본 Graphic 의 webglcontextlost 핸들러와 Engine 의 알림)
	/// - 잃은 깃발을 세우고(끼운 장치는 앞단이 이미 세웠다), 쌓인 묶음을 버리고, GL 상태 기억을 잊고, 엔진 오류 길(표준 오류)로 한 번 알리고, 리스너에 Lost 를 넘긴다.
	//==============================================================================
	pub(crate) fn handle_context_lost(&self) {
		#[cfg(target_arch = "wasm32")]
		crate::core::glcontext::GlContext::set_context_lost(true);
		if let Some(mut graphic) = self.engine.get_graphic_mut() {
			graphic.discard_batch_for_context_loss();
			graphic.reset_gl_state_cache();
		}
		#[cfg(target_arch = "wasm32")]
		eprintln!("Engine: WebGL2 context lost. Drawing is paused until the context is restored.");
		#[cfg(not(target_arch = "wasm32"))]
		eprintln!("Engine: 그래픽 장치를 잃었습니다. 새 장치를 지을 때까지 그리지 않습니다.");
		self.engine.dispatch_graphic_context_event(GraphicContextEvent::Lost);
	}

	//==============================================================================
	/// 잃은 그래픽 장치 버리기. (새것을 짓기 앞에, 창에 붙은 화면 판이 떨어진다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn discard_lost_device(&self) {
		if let Some(graphic) = self.engine.get_graphic() {
			graphic.get_gl().discard_lost_device();
		}
	}

	//==============================================================================
	/// 잃은 그래픽 장치를 새것으로 바꾸기. (네이티브, 웹의 handle_context_restored 자리)
	/// - 새 장치를 끼우고, 기본 자원을 다시 짓고, 기기의 한도를 다시 읽고, 리스너에 Restored 를 넘긴다.
	///
	/// # 인자
	/// - `device`: 새 장치.
	///
	/// # 돌려줌
	/// 기본 자원을 짓지 못하면 까닭. (새 장치도 버리고 잃은 채로 둔다, 부르는 쪽이 뒤에 다시 해 본다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn replace_lost_device(&self, device: Box<dyn crate::core::graphicsdevice::GraphicsDevice>) -> Result<(), String> {
		if let Some(mut graphic) = self.engine.get_graphic_mut() {
			graphic.get_gl().replace_installed_device(device);
			if let Err(error) = graphic.restore_context_resources() {
				graphic.get_gl().expect_installed().lose();
				return Err(error);
			}
			self.engine.quality_settings.borrow_mut().read_device_limits_from(graphic.get_gl());
		}
		eprintln!("Engine: 새 그래픽 장치를 끼우고 엔진의 자원을 다시 지었습니다. 게임이 지은 그래픽 자원은 게임이 다시 짓습니다.");
		self.engine.dispatch_graphic_context_event(GraphicContextEvent::Restored);
		Ok(())
	}

	//==============================================================================
	/// 컨텍스트를 되살림. (웹 플랫폼이 webglcontextrestored 에서 부른다)
	/// - 기본 자원을 다시 짓고 잃은 깃발을 내린 뒤 리스너에 Restored 를 넘긴다. 못 지으면 오류를 내고 그리기는 멈춘 채 둔다.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn handle_context_restored(&self) {
		if let Some(mut graphic) = self.engine.get_graphic_mut() {
			graphic.forget_geometry();
			if let Err(error) = graphic.restore_context_resources() {
				eprintln!("{}", error);
				eprintln!("Graphic: WebGL2 context restored, but the engine failed to rebuild its resources. Drawing stays stopped.");
				return;
			}
		}
		crate::core::glcontext::GlContext::set_context_lost(false);
		eprintln!("Engine: WebGL2 context restored. Engine resources were rebuilt, rebuild game-owned GL objects now.");
		self.engine.dispatch_graphic_context_event(GraphicContextEvent::Restored);
	}

	//==============================================================================
	/// 그래픽. (데스크탑 플랫폼이 프레임 끝에 렌더 영역을 늘일 때, 붙이기 전에는 None)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn get_graphic(&self) -> Option<Ref<'_, Graphic>> {
		self.engine.get_graphic()
	}

	//==============================================================================
	/// 요청된 프레임이면 화면을 PNG 로 저장. (화면을 넘기기 전에 부른다)
	//==============================================================================
	fn capture_frame_if_requested(&mut self) {
		let frame_number = self.engine.frame_number.get();
		// request_frame_capture 로 건 함수들. (PNG 바이트)
		if let Some(capture_handler_list) = self.engine.frame_capture_handler_map.borrow_mut().remove(&frame_number) {
			if let Some(graphic) = self.engine.get_graphic() {
				let (width, height, pixels) = graphic.read_framebuffer_pixels();
				match encode_png(&pixels, width, height) {
					Ok(png_bytes) => {
						for capture_handler in capture_handler_list {
							capture_handler(&png_bytes);
						}
					}
					Err(error) => {
						eprintln!("Engine: 화면 저장 실패: {}", error);
					}
				}
			}
		}
		let capture_request = match &mut self.capture_request {
			Some(capture_request) => {
				capture_request
			}
			None => {
				return;
			}
		};
		// 찍기 진행. (프레임마다 지난 시간을 남겨, 느린 기계와 멈춘 것을 가른다. .github/scripts/captureexamples.cjs 가 읽는다)
		if let Some(last_frame_number) = capture_request.frame_numbers.iter().max() {
			eprintln!("Engine: 찍기 진행 프레임 {} / {}, {:.2} 초", frame_number, last_frame_number, self.start_instant.elapsed().as_secs_f64());
		}
		if !capture_request.frame_numbers.contains(&frame_number) {
			return;
		}
		// GL 상태 캐시 검사 모드면 찍는 프레임마다 그때까지 견준 수를 남긴다. (VANILLA_GL_STATE_CHECK=1)
		if crate::core::glstatecache::is_check_enabled() {
			let (mismatch_count, draw_count) = crate::core::glstatecache::get_check_count();
			eprintln!("glstatecache 검사: 프레임 {} 까지 그리기 {} 번 견줌, 어긋남 {}", frame_number, draw_count, mismatch_count);
		}
		let graphic = match self.engine.get_graphic() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		let (width, height, pixels) = graphic.read_framebuffer_pixels();
		// 끼운 그래픽 장치를 검사 장치로 감쌌으면 화면을 읽은 것까지 본 수를 남긴다. (VANILLA_GRAPHICS_DEVICE_CHECK=1)
		#[cfg(not(target_arch = "wasm32"))]
		if let Some(check_summary) = crate::core::graphicsdevice::checkdevice::read_check_summary() {
			eprintln!("그래픽 장치 검사: 프레임 {} 까지 {}", frame_number, check_summary);
		}
		let output_path = capture_request.output_path.replace("{frame}", &frame_number.to_string());
		let save_result = encode_png(&pixels, width, height).and_then(|png_bytes| platform::save_capture_file(&output_path, &png_bytes));
		match save_result {
			Ok(()) => {
				eprintln!("Engine: 화면 저장 {} ({}x{})", output_path, width, height);
				// 프레임 프로파일러가 켜져 있으면 찍을 때 한 줄을 남긴다. (헤드리스 재기, 원본 콘솔 줄과 같은 꼴)
				if let Some(frame_profile) = crate::core::frameprofiler::read_profile() {
					eprintln!("Engine: 프레임 프로파일 {}", crate::core::frameprofiler::read_frame_profile_text_list(&frame_profile).join(", "));
				}
			}
			Err(error) => {
				eprintln!("Engine: 화면 저장 실패 {}: {}", output_path, error);
			}
		}
		capture_request.frame_numbers.retain(|requested_frame_number| *requested_frame_number != frame_number);
		if capture_request.frame_numbers.is_empty() && capture_request.is_exit_after_last_capture {
			self.engine.exit_application();
		}
	}


	//==============================================================================
	/// 씬마다 해상도 변경 알림.
	//==============================================================================
	pub(crate) fn notify_scene_resize(&mut self) {
		let canvas_native_size = self.engine.view_manager.borrow().get_canvas_native_size();
		let mut scene_list = std::mem::take(&mut self.scene_list);
		for scene in scene_list.iter_mut() {
			scene.resize(canvas_native_size);
		}
		self.scene_list = scene_list;
	}

	//==============================================================================
	/// 바이트가 온 글꼴을 글자 캐시에 등록. (프레임 시작에)
	//==============================================================================
	fn register_pending_fonts(&mut self) {
		self.register_pending_default_font();
		if self.engine.pending_font_registration_list.borrow().is_empty() && self.engine.pending_font_operation_list.borrow().is_empty() {
			return;
		}
		let mut graphic = match self.engine.get_graphic_mut() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		let pending_font_operation_list = self.engine.pending_font_operation_list.take();
		for pending_font_operation in pending_font_operation_list {
			let text_string_texture_cache = graphic.get_text_string_texture_cache();
			match pending_font_operation {
				PendingFontOperation::Unregister(family, source_key) => {
					text_string_texture_cache.unregister_font_face(&family, &source_key);
				}
				PendingFontOperation::Order(family, source_key_list) => {
					text_string_texture_cache.set_font_face_order(&family, &source_key_list);
				}
				PendingFontOperation::ClearTextCache => {
					text_string_texture_cache.clear();
				}
			}
		}
		let pending_font_registration_list = self.engine.pending_font_registration_list.take();
		for (family, font_face_descriptors, font_load_handle) in pending_font_registration_list {
			let load_handle = font_load_handle.get_load_handle().clone();
			if !load_handle.is_finished() {
				self.engine.pending_font_registration_list.borrow_mut().push((family, font_face_descriptors, font_load_handle));
				continue;
			}
			let font_bytes = match load_handle.get_bytes() {
				Some(font_bytes) => {
					font_bytes
				}
				None => {
					font_load_handle.finish(Err(load_handle.get_error_message().unwrap_or_default()));
					continue;
				}
			};
			let text_string_texture_cache = graphic.get_text_string_texture_cache();
			match text_string_texture_cache.register_font_face(&family, font_face_descriptors, font_bytes.to_vec()) {
				Ok(_) => {
					font_load_handle.finish(Ok(()));
				}
				Err(error) => {
					eprintln!("Engine: {} ({})", error, load_handle.get_asset_path());
					font_load_handle.finish(Err(error.to_string()));
				}
			}
		}
	}

	//==============================================================================
	/// default_font_url 에서 받은 바이트를 기본 폰트(보통, 굵게 둘 다)로 등록. (웹)
	//==============================================================================
	fn register_pending_default_font(&mut self) {
		let is_finished = match &*self.engine.pending_default_font_handle.borrow() {
			Some(load_handle) => {
				load_handle.is_finished()
			}
			None => {
				return;
			}
		};
		if !is_finished {
			return;
		}
		let load_handle = match self.engine.pending_default_font_handle.borrow_mut().take() {
			Some(load_handle) => {
				load_handle
			}
			None => {
				return;
			}
		};
		let font_bytes = match load_handle.get_bytes() {
			Some(font_bytes) => {
				font_bytes
			}
			None => {
				return;
			}
		};
		let mut graphic = match self.engine.get_graphic_mut() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		// 보통 굵기 얼굴로만 올린다. (원본 FontFace 를 서술자 없이 만든 것과 같아, 굵은 글은 가짜 굵게로 그린다)
		let text_string_texture_cache = graphic.get_text_string_texture_cache();
		if let Err(error) = text_string_texture_cache.set_default_font(false, font_bytes.to_vec()) {
			eprintln!("Engine: {} ({})", error, load_handle.get_asset_path());
		}
	}

	//==============================================================================
	/// 페이지 가시성 복원 알림. (소리를 다시 깨우고 입력을 비운 뒤 씬마다 on_page_visibility_restored)
	//==============================================================================
	pub(crate) fn notify_page_visibility_restored(&mut self) {
		self.recover_engine_state();
		let mut scene_list = std::mem::take(&mut self.scene_list);
		for scene in scene_list.iter_mut() {
			scene.on_page_visibility_restored();
		}
		scene_list.append(&mut self.scene_list);
		self.scene_list = scene_list;
	}

	//==============================================================================
	/// 페이지 프로세스 복원 알림. (소리를 다시 깨우고 입력을 비운 뒤 씬마다 on_page_process_restored)
	//==============================================================================
	pub(crate) fn notify_page_process_restored(&mut self) {
		self.recover_engine_state();
		let mut scene_list = std::mem::take(&mut self.scene_list);
		for scene in scene_list.iter_mut() {
			scene.on_page_process_restored();
		}
		scene_list.append(&mut self.scene_list);
		self.scene_list = scene_list;
	}

	//==============================================================================
	/// 엔진 복구. (백그라운드나 파기에서 돌아올 때. 멈춘 오디오 컨텍스트를 깨우고, 눌린 채 남은 키와 터치를 비운다)
	//==============================================================================
	fn recover_engine_state(&mut self) {
		self.engine.get_audio_manager().resume_context();
		self.engine.get_input_manager_mut().clear();
	}

	//==============================================================================
	/// 깨어난 작업 폴링. (시험에서 프레임 하나를 흉내 낼 때, 창 없는 시험이라 그래픽은 없다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn poll_tasks(&mut self) {
		task::begin_poll_frame(self.engine);
		loop {
			task::poll_woken_tasks(self.engine, &mut self.scene_list, &mut self.detached_scene_list);
			self.finish_scene_unloads();
			if !self.engine.task_executor.has_woken_tasks() {
				break;
			}
		}
	}

	//==============================================================================
	/// 씬 하나의 내리기 시작. (내리는 중이 아니면 finalize, unload 를 부르고 내리는 중으로 적는다)
	//==============================================================================
	fn begin_scene_unload(&mut self, scene_index: usize) {
		let scene_id = match self.scene_list[scene_index].get_scene_base().get_scene_id() {
			Some(scene_id) => {
				scene_id
			}
			None => {
				return;
			}
		};
		if self.unloading_scene_id_list.contains(&scene_id) {
			return;
		}
		self.unloading_scene_id_list.push(scene_id);
		begin_scene_instance_unload(self.engine, self.scene_list[scene_index].as_mut());
	}

	//==============================================================================
	/// 내리기 마무리. (finish_scene_unloads 를 이 실행자의 목록으로)
	//==============================================================================
	fn finish_scene_unloads(&mut self) {
		let current_time = self.start_instant.elapsed().as_secs_f64();
		finish_scene_unloads(self.engine, &mut self.scene_list, &mut self.unloading_scene_id_list, &mut self.detached_scene_list, &mut self.unload_waiting_list, current_time);
	}

	//==============================================================================
	/// 미뤄 둔 씬 내리기 / 불러오기.
	//==============================================================================
	pub(crate) fn apply_pending_scenes(&mut self) {
		if self.engine.is_unload_all_scenes_requested.get() {
			self.engine.is_unload_all_scenes_requested.set(false);
			for scene_index in 0..self.scene_list.len() {
				self.begin_scene_unload(scene_index);
			}
		}
		while !self.engine.pending_unload_scene_id_list.borrow().is_empty() {
			let pending_unload_scene_id_list = self.engine.pending_unload_scene_id_list.take();
			for scene_id in pending_unload_scene_id_list {
				self.engine.pending_scene_list.borrow_mut().retain(|pending_scene| pending_scene.get_scene_base().get_scene_id() != Some(scene_id));
				let scene_index = self.scene_list.iter().position(|scene| scene.get_scene_base().get_scene_id() == Some(scene_id));
				if let Some(scene_index) = scene_index {
					self.begin_scene_unload(scene_index);
				}
			}
		}
		for (scene_id, unload_resolver) in self.engine.pending_unload_resolver_list.take() {
			let waiting_scene_id_list = match scene_id {
				Some(scene_id) => {
					vec![scene_id]
				}
				None => {
					self.scene_list.iter().filter_map(|scene| scene.get_scene_base().get_scene_id()).collect()
				}
			};
			self.unload_waiting_list.push((waiting_scene_id_list, unload_resolver));
		}
		self.finish_scene_unloads();
		while !self.engine.pending_scene_list.borrow().is_empty() {
			let pending_scene_list = self.engine.pending_scene_list.take();
			for mut scene in pending_scene_list {
				if let Some(scene_id) = scene.get_scene_base().get_scene_id() {
					self.engine.loaded_scene_id_list.borrow_mut().push(scene_id);
				}
				scene.create();
				apply_scene_root_to_view_size(&self.engine, scene.as_mut());
				scene.load(self.engine);
				// 찍기 모드에서 첫 프레임 전(엔진 시계가 아직 0)에 맡긴 애셋이 이미 끝나 있어도 0.3 초 세기는 첫 프레임 시각부터 센다.
				// (원본은 애셋을 fetch 로 받아 첫 rAF 프레임 뒤에야 끝나므로 세기가 첫 프레임 시각에 시작한다. 데스크탑은 파일을 바로 읽어 시계 0 에서 시작하면 첫 tick 이 한 프레임 일찍 와 프레임 번호가 어긋난다)
				if !self.is_scene_load_clock_before_first_frame() {
					let current_time = self.read_scene_load_seconds();
					initialize_scene_if_ready(self.engine, scene.as_mut(), current_time);
				}
				self.scene_list.push(scene);
			}
		}
	}

	//==============================================================================
	/// 찍기 모드의 엔진 시계가 아직 첫 프레임을 지나지 않았는지. (시간 관리자가 한 번도 갱신되지 않아 0 인 동안)
	//==============================================================================
	fn is_scene_load_clock_before_first_frame(&self) -> bool {
		self.capture_request.is_some() && self.engine.time_manager.borrow().get_realtime_since_startup() == 0.0
	}

	//==============================================================================
	/// 씬 불러오기 뒤 0.3 초를 세는 시계 읽기. (초)
	/// - 찍기 모드는 엔진 시계(프레임 번호 x 1/60 초, 지난 갱신의 시각)다. 같은 예제를 두 번 찍으면 씬이 같은 프레임에 initialize 된다. (원본 찍기 모드와 같다)
	/// - 그 밖에는 엔진 시작 뒤 실제 초다. (원본 setTimeout 300 처럼)
	//==============================================================================
	fn read_scene_load_seconds(&self) -> f64 {
		if self.capture_request.is_some() {
			self.engine.time_manager.borrow().get_realtime_since_startup()
		}
		else {
			self.start_instant.elapsed().as_secs_f64()
		}
	}

	//==============================================================================
	/// 씬 갱신과 그리기. (원본 tickAndDrawScenes, 엔진 프레임과 GPU 처리량 재기가 같은 길로 그린다)
	/// - `time_delta`: 이번 프레임 간격. (초)
	/// - `is_tick_enabled`: false 면 씬을 갱신하지 않고 그리기만 한다. (질문 창이 떠 있거나 GPU 처리량을 재는 중)
	/// - `loading_time`: 로딩 중인 씬을 진행할 때의 (씬 불러오기 시계 초, 그림 올리기 시간 한도 밀리초). None 이면 로딩 화면만 그린다.
	//==============================================================================
	fn tick_and_draw_scenes(&mut self, time_delta: f64, is_tick_enabled: bool, loading_time: Option<(f64, f64)>, is_context_lost: bool, is_frame_profiled: bool) {
		// 그리기 통계. (지난 프레임 값을 넘겨 두고 이번 프레임을 새로 센다)
		if !is_context_lost {
			if let Some(mut graphic) = self.engine.get_graphic_mut() {
				graphic.begin_frame_statistics();
			}
		}

		// 씬 처리.
		// - tick 은 그래픽이 엔진에 든 채로 받고(engine.get_graphic), 그리기 함수는 엔진이 내어 준 그래픽을 인자로 받는다. (with_graphic)
		// - 씬마다 그리기 앞에 뷰 좌표를 걸어 둔다. (씬이 받는 터치 좌표와 같은 좌표, 기기 픽셀 배율이 1 이 아닌 화면에서도 같은 크기와 자리로 그린다, 원본과 같다)
		//   캔버스의 실제 픽셀로 그리려면 씬에서 graphic.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0) 을 부른다.
		let mut scene_list = std::mem::take(&mut self.scene_list);
		for scene in scene_list.iter_mut() {
			// 맡긴 애셋을 기다리는 씬은 로딩 화면만. (다 읽혔으면 이번 프레임부터 돈다, 원본처럼 내리는 중이어도 불러오기가 끝나면 initialize 한다, GPU 처리량 재기는 로딩을 진행하지 않는다)
			if let Some((scene_load_seconds, image_upload_time_limit_milliseconds)) = loading_time {
				if !scene.get_scene_base().is_loaded() {
					advance_loading_scene(self.engine, scene.as_mut(), scene_load_seconds, image_upload_time_limit_milliseconds);
				}
			}
			if !scene.get_scene_base().is_loaded() {
				if !is_context_lost {
					if is_frame_profiled {
						crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Draw);
					}
					self.engine.with_graphic(|engine, graphic| {
						engine.view_manager.borrow_mut().apply_view_rect(graphic);
						scene.draw_on_load(graphic);
					});
				}
				continue;
			}

			// 갱신. (씬의 터치 훅은 원본 Scene.tickTouch 처럼 tick 안의 터치 다음, 질문 창이 떠 있거나 GPU 처리량을 재는 프레임은 건너뛴다)
			if is_tick_enabled {
				if is_frame_profiled {
					crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Update);
				}
				scene.tick(time_delta);
				dispatch_scene_touch(self.engine, scene.as_mut());
			}

			// 출력. (컨텍스트를 잃은 동안은 건너뛴다)
			if is_context_lost {
				continue;
			}
			if is_frame_profiled {
				crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Draw);
			}
			self.engine.with_graphic(|engine, graphic| {
				engine.view_manager.borrow_mut().apply_view_rect(graphic);
				scene.pre_draw(graphic);
				scene.draw(graphic);
				scene.post_draw(graphic);

				let is_gizmo_visible = scene.get_scene_base().is_gizmo_visible();
				if is_gizmo_visible {
					scene.draw_gizmos(graphic);
				}
			});
		}
		scene_list.append(&mut self.scene_list);
		self.scene_list = scene_list;

		// 개발 정보 출력. (프레임 프로파일러가 켜져 있으면 프로파일 창도 그리고, 정보창의 GPU 시간을 statistics 범위로 잰다)
		let is_statistics_used = self.engine.get_engine_configuration().use_statistics;
		if !is_context_lost && (is_statistics_used || is_frame_profiled) {
			self.engine.with_graphic(|engine, graphic| {
				if is_frame_profiled {
					crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Draw);
					graphic.flush_batch();
					crate::core::frameprofiler::begin_gpu_scope(graphic.get_gl(), "statistics");
				}
				if is_statistics_used {
					draw_statistics(engine, graphic);
				}
				if is_frame_profiled {
					draw_frame_profile(engine, graphic);
					graphic.flush_batch();
					crate::core::frameprofiler::end_gpu_scope(graphic.get_gl());
				}
			});
		}

		// 질문 창. (모든 것 위에, 창 안쪽 논리 좌표)
		if !is_context_lost && self.engine.is_modal_dialog_open() {
			self.engine.with_graphic(|engine, graphic| {
				engine.view_manager.borrow_mut().apply_canvas_native_rect(graphic);
				crate::core::modaldialog::draw_modal_dialog(engine, graphic);
			});
		}
	}

	//==============================================================================
	/// GPU 처리량 재기의 한 덩이. (데움이 남았으면 데움 덩이, 다 재면 Promise 를 풀고 재기를 끝낸다)
	//==============================================================================
	fn run_gpu_throughput_chunk(&mut self) {
		let canvas_pixel_size = self.engine.get_view_manager().get_canvas_pixel_size();
		let time_delta = self.engine.time_manager.borrow().get_time_delta();
		let (is_warmup, chunk_frame_count) = {
			let measurement_slot = self.engine.gpu_throughput_measurement.borrow();
			let measurement = measurement_slot.as_ref().unwrap();
			let is_warmup = measurement.warmup_frame_count > 0;
			let chunk_frame_count = if is_warmup {
				measurement.warmup_frame_count
			}
			else {
				GPU_THROUGHPUT_CHUNK_FRAME_COUNT.min(measurement.frame_count - measurement.measured_frame_count)
			};
			(is_warmup, chunk_frame_count)
		};
		match self.engine.get_graphic_mut() {
			Some(mut graphic) => {
				graphic.begin_screen_frame(canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
				graphic.apply_settings(canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
			}
			None => {
				let measurement = self.engine.gpu_throughput_measurement.borrow_mut().take().unwrap();
				measurement.resolver.resolve(Err(String::from("measure_gpu_throughput needs a GL context.")));
				return;
			}
		}
		let start_instant = Instant::now();
		for frame_index in 0..chunk_frame_count {
			if frame_index > 0 {
				if let Some(mut graphic) = self.engine.get_graphic_mut() {
					graphic.begin_screen_frame(canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
				}
			}
			self.tick_and_draw_scenes(time_delta, false, None, false, false);
			if let Some(mut graphic) = self.engine.get_graphic_mut() {
				graphic.end_frame();
				graphic.end_screen_frame();
			}
		}
		if let Some(graphic) = self.engine.get_graphic() {
			graphic.wait_gpu_for_throughput();
		}
		let chunk_milliseconds = start_instant.elapsed().as_secs_f64() * 1000.0;
		let mut measurement_slot = self.engine.gpu_throughput_measurement.borrow_mut();
		let measurement = measurement_slot.as_mut().unwrap();
		if is_warmup {
			measurement.warmup_frame_count = 0;
			return;
		}
		measurement.measured_frame_count += chunk_frame_count;
		measurement.total_milliseconds += chunk_milliseconds;
		measurement.chunk_milliseconds_per_frame.push(chunk_milliseconds / chunk_frame_count as f64);
		if measurement.measured_frame_count >= measurement.frame_count {
			let measurement = measurement_slot.take().unwrap();
			drop(measurement_slot);
			measurement.resolver.resolve(Ok(GpuThroughput {
				frame_count: measurement.measured_frame_count,
				chunk_frame_count: GPU_THROUGHPUT_CHUNK_FRAME_COUNT,
				milliseconds_per_frame: measurement.total_milliseconds / measurement.measured_frame_count as f64,
				chunk_milliseconds_per_frame: measurement.chunk_milliseconds_per_frame,
			}));
		}
	}

	//==============================================================================
	/// 엔진 갱신. (한 프레임)
	//==============================================================================
	pub(crate) fn update_engine(&mut self) {
		self.engine.has_loop_started.set(true);

		// GPU 처리량을 재는 중이면 이 갱신은 씬을 갱신하지 않고 그리기만 한 덩이 잇달아 한다. (시간, 입력, 프레임 번호를 건드리지 않는다)
		if self.engine.gpu_throughput_measurement.borrow().is_some() {
			self.run_gpu_throughput_chunk();
			return;
		}

		// 프레임 프로파일러. (켜져 있을 때만 프레임을 시작한다, 꺼져 있으면 깃발만 본다, 원본 Graphic.beginFrameProfile)
		let mut is_frame_profiled = false;
		if crate::core::frameprofiler::is_active() || crate::core::frameprofiler::is_requested() {
			if let Some(graphic) = self.engine.get_graphic() {
				is_frame_profiled = crate::core::frameprofiler::begin_frame_profile(graphic.get_gl());
			}
		}

		// 바이트가 온 글꼴 등록.
		self.register_pending_fonts();

		// 품질 설정의 바뀜 알림. (지난 프레임 뒤로 바꾼 것을 프레임 첫머리에 한 번 모아 부른다, 원본 Engine.updateEngine 과 같은 자리)
		self.engine.dispatch_quality_changes();

		// 바뀐 화면 MSAA 표본 수를 그래픽에 건다. (Engine 길이면 아래 화면 프레임 시작에서 화면 판을 다시 짓는다)
		self.engine.apply_quality_changes_to_graphic();

		// 컨텍스트를 잃은 동안은 그리지 않고 씬 갱신만 한다. (원본 Engine.updateEngine 의 isContextLost)
		let is_context_lost = self.engine.get_graphic().map(|graphic| graphic.is_context_lost()).unwrap_or(false);

		// 렌더러 처리.
		let canvas_pixel_size = self.engine.get_view_manager().get_canvas_pixel_size();
		if is_frame_profiled {
			crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Draw);
		}
		match self.engine.get_graphic_mut() {
			Some(mut graphic) => {
				if !is_context_lost {
					// 화면 판을 먼저 묶어 이 프레임의 그리기가 모두 화면 판에 간다. (Engine 길)
					graphic.begin_screen_frame(canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
					graphic.apply_settings(canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
				}
			}
			None => {
				return;
			}
		}
		if is_frame_profiled {
			crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Update);
		}

		// 시간 처리.
		// 찍기 모드는 결정적으로 찍게 실제 시각 대신 프레임 번호 x 1/60 초를 쓴다. (기계 빠르기와 상관없이 같은 프레임에 같은 시간, 원본과 같은 셈)
		let seconds_since_startup = self.start_instant.elapsed().as_secs_f64();
		let engine_seconds_since_startup = if self.capture_request.is_some() {
			read_capture_seconds_since_startup(self.engine.frame_number.get())
		}
		else {
			seconds_since_startup
		};
		self.engine.time_manager.borrow_mut().update(engine_seconds_since_startup);
		let time_delta = self.engine.time_manager.borrow().get_time_delta();
		// 씬 불러오기 뒤 0.3 초를 세는 시계. (찍기 모드는 엔진 시계, 맡긴 애셋을 다 받은 뒤부터 센다. 실제 시각으로 세면 씬이 처음 그려지는 프레임이 실행마다 밀린다)
		let scene_load_seconds = if self.capture_request.is_some() {
			engine_seconds_since_startup
		}
		else {
			seconds_since_startup
		};
		// 로딩 화면 동안 한 프레임에 그림을 올리는 시간 한도. (찍기 모드는 한 번에 다 올린다, 시간 한도로 나누면 기계 빠르기에 따라 프레임 수가 달라진다, 원본과 같다)
		let image_upload_time_limit_milliseconds = if self.capture_request.is_some() {
			f64::INFINITY
		}
		else {
			IMAGE_UPLOAD_TIME_SLICE_MILLISECONDS
		};

		// 입력 처리.
		self.engine.input_manager.borrow_mut().tick(time_delta);

		// 질문 창. (떠 있으면 원본에서 엔진 루프가 멈추듯 씬과 async 작업을 갱신하지 않고 창이 입력을 받는다)
		let is_modal_dialog_open = self.engine.is_modal_dialog_open();
		if is_modal_dialog_open {
			self.engine.with_graphic(|engine, graphic| {
				let measure_graphic: &Graphic = graphic;
				crate::core::modaldialog::tick_modal_dialog(engine, &|text: &str| crate::core::modaldialog::measure_field_text_width(measure_graphic, text), time_delta);
			});
		}

		// 플랫폼 서비스. (끝난 일의 Promise 를 풀어, 기다리던 작업이 바로 아래 폴링에서 이어 간다)
		self.engine.update_platform_service();

		// 깨어난 작업 폴링. (await 다음 줄이 이번 프레임의 시간과 입력을 보고, 바꾼 것이 이번 프레임에 그려진다. 그래픽은 엔진에 있어 with_graphic 이 받는다)
		if !is_modal_dialog_open {
			// unload 가 맡긴 작업이 끝난 씬은 원본처럼 이번 프레임부터 목록에서 빠지고, 내리기를 기다리던 작업도 원본 마이크로태스크처럼 같은 차례에 이어 간다.
			task::begin_poll_frame(self.engine);
			loop {
				task::poll_woken_tasks(self.engine, &mut self.scene_list, &mut self.detached_scene_list);
				finish_scene_unloads(self.engine, &mut self.scene_list, &mut self.unloading_scene_id_list, &mut self.detached_scene_list, &mut self.unload_waiting_list, scene_load_seconds);
				if !self.engine.task_executor.has_woken_tasks() {
					break;
				}
			}
		}

		// 씬 갱신과 그리기. (엔진 프레임과 GPU 처리량 재기가 같은 길로 그린다)
		self.tick_and_draw_scenes(time_delta, !is_modal_dialog_open, Some((scene_load_seconds, image_upload_time_limit_milliseconds)), is_context_lost, is_frame_profiled);
		if is_frame_profiled {
			crate::core::frameprofiler::switch_cpu_section(crate::core::frameprofiler::FrameProfilerSection::Other);
		}

		// 마우스 커서. (켜져 있고 바뀌었을 때만 플랫폼에 넘긴다)
		let is_coarse_pointer = platform::is_coarse_pointer();
		if let Some(cursor_value) = self.engine.pointer_cursor.borrow_mut().take_cursor_change(is_coarse_pointer) {
			platform::set_cursor(self.engine.platform_window.borrow().as_ref(), &cursor_value);
		}

		// 입력 관련해서 상태 유지가 아닌, 현재 프레임이 끝난 후에는 다음 프레임에서는 상태를 유지하지 않음. (1회성)
		let mut input_manager = self.engine.get_input_manager_mut();
		input_manager.set_touch_pressed(false);
		input_manager.set_touch_released(false);
		input_manager.set_touch_cancelled(false);
		input_manager.clear_wheel_delta();
		input_manager.clear_mouse_delta();
		input_manager.update_frame_snapshot();
		input_manager.get_text_input_mut().finish_frame();
		drop(input_manager);

		// 프레임 마무리. (묶음을 내보내고, 검증용 화면 저장은 플랫폼이 화면을 넘기기 전에 한다, 잃은 동안은 내보낼 것이 없다)
		if !is_context_lost {
			if let Some(mut graphic) = self.engine.get_graphic_mut() {
				graphic.end_frame();
				// 화면 판을 창으로 푼다. (Engine 길, 화면 찍기 앞)
				graphic.end_screen_frame();
			}
		}
		// 프레임 프로파일 끝. (열린 GPU 범위를 닫고 CPU 시간을 넣는다, 화면 저장은 재지 않는다)
		if is_frame_profiled {
			if let Some(graphic) = self.engine.get_graphic() {
				crate::core::frameprofiler::end_frame(graphic.get_gl());
			}
		}
		self.capture_frame_if_requested();
		// 찍기 모드에서 실제 시간이 드는 불러오기(애셋 받기) 중인 씬이 있으면 프레임 번호를 올리지 않는다. (시계도 서고, 다 받은 뒤부터 센다. 원본 찍기 모드와 같다)
		let is_capture_frame_held = self.capture_request.is_some() && self.scene_list.iter().any(|scene| scene.get_scene_base().is_capture_frame_held());
		if !is_capture_frame_held {
			self.engine.frame_number.set(self.engine.frame_number.get() + 1);
		}

		// 씬 목록 바꾸기.
		self.apply_pending_scenes();
	}
}

//==============================================================================
/// 전역 엔진의 품질 설정 바뀜 차례 번호와 지금 값 읽기. (품질 항목을 따르는 엔진 객체가 그리기 입구에서 쓴다)
/// - 엔진이 없거나 품질 설정을 빌려 쓰는 중이면 None. (그 객체는 따르지 않고 지금 값을 쓴다)
//==============================================================================
pub(crate) fn read_global_quality_snapshot() -> Option<(u64, crate::core::qualitysettings::QualityValues)> {
	let engine = crate::core::globalengine::get_global_engine().ok()?;
	let quality_settings = engine.quality_settings.try_borrow().ok()?;
	Some((quality_settings.get_change_serial(), quality_settings.read_values()))
}

//==============================================================================
/// 전역 엔진의 품질 단계마다의 값 읽기. (셰이더 적기만 쓴다, 하는 사람이 단계를 바꾸면 가질 값, 엔진이 없거나 빌려 쓰는 중이면 빈 목록)
//==============================================================================
pub(crate) fn read_global_quality_level_values() -> Vec<crate::core::qualitysettings::QualityValues> {
	let Ok(engine) = crate::core::globalengine::get_global_engine() else {
		return Vec::new();
	};
	let Ok(quality_settings) = engine.quality_settings.try_borrow() else {
		return Vec::new();
	};
	QualityLevel::ALL.iter().map(|level| quality_settings.read_level_values(*level)).collect()
}

//==============================================================================
/// 개발 정보 출력. (원본 drawStatistics, 왼쪽 위 1.4 배에 엔진 판, 플랫폼, 화면, 입력, 시간, 그리기 수를 줄마다 16 씩)
/// - 변환을 장치 픽셀 단위 기본으로 되돌리고 1.4 배로 그린다. 배경 판(검정 60%, 둥근 모서리 12)은 앞 프레임에 쌓은 글 영역으로 그린다.
/// - 글꼴은 "16px DOSGothic"(없으면 시스템 글꼴), 왼쪽 위 기준, 흰색. 빈 글 줄은 그리지 않고 자리만 16 내린다.
//==============================================================================
fn draw_statistics(engine: &Engine, graphic: &mut Graphic) {
	let mut text_position = Vector2::create(16.0, 16.0);
	let mut next_statistics_text_rect = engine.statistics_text_rect.get();
	next_statistics_text_rect.position = text_position;

	// 배경 출력.
	// 기본 위치인 화면 좌상단으로 이동.
	graphic.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
	graphic.scale(1.4, 1.4);
	graphic.set_fill_color(Color::create(0.0, 0.0, 0.0, 0.6));
	let statistics_text_rect = next_statistics_text_rect;
	graphic.draw_round_rect(Rect::create(
		statistics_text_rect.position.x - 10.0,
		statistics_text_rect.position.y - 10.0,
		statistics_text_rect.size.x + 20.0,
		statistics_text_rect.size.y + 20.0,
	), 12.0);
	next_statistics_text_rect.size.y = 0.0;

	graphic.set_font_string("16px DOSGothic");
	graphic.set_text_align(TextAlign::Left);
	graphic.set_text_baseline(TextBaseline::Top);
	graphic.set_fill_color(Color::white());

	let mut text_list: Vec<String> = Vec::new();

	// 플랫폼 정보 출력.
	let (platform_type, browser_type) = engine.platform.borrow_mut().get_platform_info();
	text_list.push(format!("engineVersion: {}", engine.get_version_string()));
	text_list.push(format!("platformName: {}", platform_type.get_name()));
	text_list.push(format!("browserName: {}", browser_type.get_name()));
	text_list.push(String::new());

	// 화면 정보 출력.
	let view_manager = engine.get_view_manager();
	let input_manager = engine.get_input_manager();
	let time_manager = engine.get_time_manager();
	let canvas_native_size = view_manager.get_canvas_native_size();
	let view_scale_mode = view_manager.get_view_scale_mode();
	let reference_resolution_size = view_manager.get_reference_resolution_size();
	let view_native_rect = view_manager.get_view_native_rect();
	let view_size = view_manager.get_view_size();
	let canvas_native_input_position = input_manager.get_canvas_native_input_position();
	let view_input_position = input_manager.get_view_input_position();
	let format_pair = |x: f64, y: f64| -> String {
		format!("({}, {})", number_to_string(x), number_to_string(y))
	};
	text_list.push(format!("canvasNativeSize: {}", format_pair(canvas_native_size.x, canvas_native_size.y)));
	text_list.push(format!("referenceResolutionSize: {}", format_pair(reference_resolution_size.x, reference_resolution_size.y)));
	text_list.push(format!("viewScaleMode: {}", view_scale_mode.get_name()));
	text_list.push(format!("viewNativeRect: {} - {}", format_pair(view_native_rect.position.x, view_native_rect.position.y), format_pair(view_native_rect.size.x, view_native_rect.size.y)));
	text_list.push(format!("viewSize: {}", format_pair(view_size.x, view_size.y)));
	text_list.push(format!("canvasNativeInputPosition: {}", format_pair(canvas_native_input_position.x, canvas_native_input_position.y)));
	text_list.push(format!("viewInputPosition: {}", format_pair(view_input_position.x, view_input_position.y)));
	text_list.push(String::new());

	// 초당 프레임 정보 출력.
	text_list.push(format!("time: {}s", format_fixed(time_manager.get_time(), 2)));
	text_list.push(format!("framePerSecond: {}", time_manager.get_frame_per_second()));
	text_list.push(format!("timeDelta: {}s", format_fixed(time_manager.get_time_delta(), 3)));
	drop(time_manager);
	text_list.push(format!("drawCalls: {}", graphic.get_last_frame_draw_call_count()));
	text_list.push(format!("vertices: {}", graphic.get_last_frame_vertex_count()));
	text_list.push(format!("triangles: {}", graphic.get_last_frame_triangle_count()));
	text_list.push(format!("culledNodes: {}", graphic.get_last_frame_culled_node_count()));

	for text in text_list.iter() {
		if !text.is_empty() {
			graphic.draw_fill_text(text, text_position.x, text_position.y);
		}

		// 위치 증가.
		text_position.y += 16.0;

		// 영역 넓히기.
		let text_metrics = graphic.measure_text(text);
		next_statistics_text_rect.size.x = next_statistics_text_rect.size.x.max(text_metrics.width);
		next_statistics_text_rect.size.y += 16.0;
	}
	engine.statistics_text_rect.set(next_statistics_text_rect);
}

//==============================================================================
/// 프레임 프로파일 창 그리기. (원본 drawFrameProfile, 화면 오른쪽 위 1.4 배, 정보창과 같은 꼴, 시간은 가운데값 / 90 % 값 / 최대값 밀리초)
//==============================================================================
fn draw_frame_profile(engine: &Engine, graphic: &mut Graphic) {
	let frame_profile = match crate::core::frameprofiler::read_profile() {
		Some(frame_profile) => {
			frame_profile
		}
		None => {
			return;
		}
	};
	let text_list = crate::core::frameprofiler::read_frame_profile_text_list(&frame_profile);

	// 캔버스 픽셀 기본 변환에 1.4 배. (정보창과 같다)
	graphic.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
	graphic.scale(1.4, 1.4);
	graphic.set_font_string("16px DOSGothic");
	graphic.set_text_align(TextAlign::Left);
	graphic.set_text_baseline(TextBaseline::Top);

	// 가장 긴 줄로 오른쪽에 붙인다.
	let mut text_width: f64 = 0.0;
	for text in text_list.iter() {
		let text_metrics = graphic.measure_text(text);
		text_width = text_width.max(text_metrics.width);
	}
	let canvas_pixel_size = engine.get_view_manager().get_canvas_pixel_size();
	let text_x = canvas_pixel_size.x / 1.4 - 16.0 - text_width;
	let text_y = 16.0;

	// 배경과 글.
	graphic.set_fill_color(Color::create(0.0, 0.0, 0.0, 0.6));
	graphic.draw_round_rect(Rect::create(text_x - 10.0, text_y - 10.0, text_width + 20.0, text_list.len() as f64 * 16.0 + 20.0), 12.0);
	graphic.set_fill_color(Color::white());
	for (text_index, text) in text_list.iter().enumerate() {
		graphic.draw_fill_text(text, text_x, text_y + text_index as f64 * 16.0);
	}
}

//==============================================================================
/// 환경이 프레임 프로파일러를 켜는지. (데스크탑 VANILLA_PROFILE, 웹 주소 쿼리 ?profile, 값이 "0" 이면 켜지 않는다, 원본 isFrameProfilerRequestedByUrl)
//==============================================================================
fn is_frame_profiler_requested_by_environment() -> bool {
	match platform::read_page_query_value("profile") {
		Some(value) => {
			value != "0"
		}
		None => {
			false
		}
	}
}

//==============================================================================
/// 찍기 모드의 엔진 시각. (초, 프레임 번호 x 1000 / 60 밀리초 x 0.001. 원본 updateEngine 의 찍기 모드 timestamp 와 TimeManager.update 의 0.001 곱과 같은 셈)
//==============================================================================
fn read_capture_seconds_since_startup(frame_number: u64) -> f64 {
	(frame_number as f64 * CAPTURE_FRAME_MILLISECONDS) * 0.001
}

//==============================================================================
/// 화면 저장 프레임 번호 읽기. (쉼표로 여럿, 같은 번호는 한 번, 하나도 없으면 원본처럼 120)
//==============================================================================
fn parse_capture_frame_numbers(frame_numbers_text: &str) -> Vec<u64> {
	let mut frame_numbers: Vec<u64> = Vec::new();
	for part in frame_numbers_text.split(',') {
		if let Ok(parsed_frame_number) = part.trim().parse::<u64>() {
			// 프레임 번호는 1 에서 시작해 0 은 오지 않는다. (0 을 주면 첫 프레임으로 본다. 안 그러면 영영 안 찍고 끝나지 않는다)
			let frame_number = parsed_frame_number.max(1);
			if !frame_numbers.contains(&frame_number) {
				frame_numbers.push(frame_number);
			}
		}
	}
	if frame_numbers.is_empty() {
		frame_numbers.push(120);
	}
	frame_numbers.sort();
	frame_numbers
}

//==============================================================================
/// RGBA 픽셀을 PNG 바이트로. (데스크탑은 image 크레이트)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn encode_png(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
	let mut png_bytes: Vec<u8> = Vec::new();
	image::write_buffer_with_format(&mut std::io::Cursor::new(&mut png_bytes), pixels, width, height, image::ExtendedColorType::Rgba8, image::ImageFormat::Png).map_err(|error| error.to_string())?;
	Ok(png_bytes)
}

//==============================================================================
/// RGBA 픽셀을 PNG 바이트로. (웹, image 크레이트를 싣지 않고 그 밑의 png 크레이트로 쓴다)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn encode_png(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
	let mut png_bytes: Vec<u8> = Vec::new();
	{
		let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
		encoder.set_color(png::ColorType::Rgba);
		encoder.set_depth(png::BitDepth::Eight);
		let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
		writer.write_image_data(pixels).map_err(|error| error.to_string())?;
		writer.finish().map_err(|error| error.to_string())?;
	}
	Ok(png_bytes)
}

//==============================================================================
/// 내리기 마무리. (unload 가 맡긴 작업이 끝난 씬을 목록에서 빼 작업이 남았으면 살려 두고, 작업이 다 끝난 씬은 destroy 뒤 버리고, 기다리는 Promise 를 푼다)
/// - 불러오는 도중에 내린 씬은 원본 SceneManager.loadScene 처럼 불러오기가 끝나면 initialize 하고, 그때까지 살려 둔다. (current_time 은 엔진 시작 뒤 초)
//==============================================================================
fn finish_scene_unloads(engine: &Engine, scene_list: &mut Vec<Box<dyn Scene>>, unloading_scene_id_list: &mut Vec<SceneId>, detached_scene_list: &mut Vec<Box<dyn Scene>>, unload_waiting_list: &mut Vec<(Vec<SceneId>, PromiseResolver<()>)>, current_time: f64) {
	let mut unloading_index = 0;
	while unloading_index < unloading_scene_id_list.len() {
		let scene_id = unloading_scene_id_list[unloading_index];
		if let Some(scene_index) = scene_list.iter().position(|scene| scene.get_scene_base().get_scene_id() == Some(scene_id)) {
			if !scene_list[scene_index].get_scene_base().are_tracked_unloads_finished() {
				unloading_index += 1;
				continue;
			}
			let scene = scene_list.remove(scene_index);
			engine.loaded_scene_id_list.borrow_mut().retain(|loaded_scene_id| *loaded_scene_id != scene_id);
			detached_scene_list.push(scene);
		}
		unloading_scene_id_list.remove(unloading_index);
	}
	for mut scene in std::mem::take(detached_scene_list) {
		if !scene.get_scene_base().is_loaded() {
			initialize_scene_if_ready(engine, scene.as_mut(), current_time);
		}
		let is_task_left = scene.get_scene_base().get_scene_id().map(|scene_id| engine.task_executor.has_scene_tasks(scene_id)).unwrap_or(false);
		if is_task_left || !scene.get_scene_base().is_loaded() {
			detached_scene_list.push(scene);
		}
		else {
			scene.destroy();
		}
	}
	for (waiting_scene_id_list, unload_resolver) in std::mem::take(unload_waiting_list) {
		if waiting_scene_id_list.iter().any(|scene_id| unloading_scene_id_list.contains(scene_id)) {
			unload_waiting_list.push((waiting_scene_id_list, unload_resolver));
		}
		else {
			unload_resolver.resolve(());
		}
	}
}

//==============================================================================
/// 씬 하나의 내리기 시작. (원본 SceneManager.unloadScene 의 finalize, unload. 내리기 맡기기로 바꾼 뒤 unload 를 불러, unload 가 track_task 로 맡긴 것만 기다린다)
//==============================================================================
fn begin_scene_instance_unload(engine: &Engine, scene: &mut dyn Scene) {
	scene.finalize(engine);
	scene.get_scene_base_mut().begin_unload_tracking();
	scene.unload(engine);
}

//==============================================================================
/// 씬의 터치 훅 부르기. (원본 Scene.tickTouch: 누름, 그다음 뗌 또는 누르고 있음(누른 프레임 빼고) 또는 취소, 그리고 휠)
//==============================================================================
fn dispatch_scene_touch(engine: &Engine, scene: &mut dyn Scene) {
	let input_manager = engine.get_input_manager();
	let view_input_position = input_manager.get_view_input_position();
	let is_touch_pressed = input_manager.is_touch_pressed();
	let is_touch_released = input_manager.is_touch_released();
	let is_touch_moved = input_manager.is_touch_moved();
	let is_touch_cancelled = input_manager.is_touch_cancelled();
	let wheel_delta = Vector2::create(input_manager.get_wheel_delta_x(), input_manager.get_wheel_delta_y());
	let has_wheel_delta = input_manager.has_wheel_delta();
	drop(input_manager);
	if is_touch_pressed {
		scene.touch_press(view_input_position);
	}
	if is_touch_released {
		scene.touch_release(view_input_position);
	}
	else if is_touch_moved && !is_touch_pressed {
		scene.touch_move(view_input_position);
	}
	else if is_touch_cancelled {
		scene.touch_cancel(view_input_position);
	}
	if has_wheel_delta {
		scene.touch_wheel(view_input_position, wheel_delta);
	}
}

//==============================================================================
/// 씬의 루트를 뷰 크기로 맞추기. (원본 Scene.load: 자리 0, 왼쪽 위 피벗, 콘텐츠 크기는 뷰 크기. create 와 load 사이에 부른다)
//==============================================================================
fn apply_scene_root_to_view_size(engine: &Engine, scene: &mut dyn Scene) {
	let view_size = engine.view_manager.borrow().get_view_size();
	let root = scene.get_scene_base_mut().get_root_mut();
	root.set_local_position(Vector2::zero());
	root.set_pivot(Pivot::TOP_LEFT);
	root.set_content_size(view_size);
}

//==============================================================================
/// 불러오는 중인 씬의 한 프레임. (엔진이 로딩 중 프레임마다, 시간을 올린 뒤 씬 처리 앞에서 부른다. 로딩 화면 draw_on_load 앞)
/// - 로딩 문을 갱신하고, 맡긴 것이 다 끝났으면 initialize 한다.
/// - 로딩 문은 엔진 시계(시간 관리자의 실제 경과 시간, 찍기 모드는 엔진 시계)와 엔진 입력으로 로딩 시각과 터치 건너뛰기를 잡는다. (원본 GameScene.load 가 거는 엔진 프레임 함수)
///   덮어쓸 수 있는 draw_on_load 에 기대지 않아, 씬이 바탕 draw_on_load 를 부르지 않아도 최소 노출 시간 뒤 문이 열린다.
//==============================================================================
fn advance_loading_scene(engine: &Engine, scene: &mut dyn Scene, scene_load_seconds: f64, image_upload_time_limit_milliseconds: f64) {
	let current_time = engine.get_time_manager().get_realtime_since_startup();
	let is_touch_pressed = engine.get_input_manager().is_touch_pressed();
	scene.get_scene_base_mut().update_loading_gate(current_time, is_touch_pressed);

	// 맡긴 것이 다 읽혔으면 읽은 그림을 로딩 화면 동안 GPU 에 올린다. (첫 그리기 프레임에 올리기가 몰리지 않게, 유니티와 언리얼의 로딩 때 올리기, 원본 SceneManager.loadScene)
	// 0.3 초 더 보이기와 같이 센다. 다 올려야 initialize 한다.
	if !scene.get_scene_base().is_loaded() && scene.get_scene_base().are_tracked_assets_finished() {
		scene.get_scene_base_mut().mark_tracked_assets_finished(scene_load_seconds);
		let remaining_count = engine.get_graphic_mut().map(|mut graphic| graphic.prepare_loaded_images(image_upload_time_limit_milliseconds)).unwrap_or(0);
		if remaining_count > 0 {
			return;
		}
	}
	initialize_scene_if_ready(engine, scene, scene_load_seconds);
}

//==============================================================================
/// 씬이 맡긴 애셋과 작업이 다 끝났으면 initialize 하고 불러온 것으로 친다. (원본 load 다음 0.3초 더 기다리고 set_loaded, initialize, 그리고 loadScene 의 Promise 를 푼다)
/// - current_time 은 엔진 시작 뒤 지금까지의 실제 초다. (첫 프레임 전에도 맞는 시각이어야 해서 시간 관리자의 지난 값을 쓰지 않는다. 찍기 모드는 엔진 시계, read_scene_load_seconds)
//==============================================================================
fn initialize_scene_if_ready(engine: &Engine, scene: &mut dyn Scene, current_time: f64) {
	if scene.get_scene_base().is_loaded() || !scene.get_scene_base().are_tracked_assets_finished() {
		return;
	}
	let tracked_assets_finished_time = scene.get_scene_base_mut().mark_tracked_assets_finished(current_time);
	if current_time - tracked_assets_finished_time < SCENE_LOAD_EXTRA_WAIT_SECONDS {
		return;
	}
	scene.get_scene_base_mut().clear_tracked_assets();
	scene.initialize(engine);
	scene.get_scene_base_mut().set_loaded(true);
	let canvas_native_size = engine.view_manager.borrow().get_canvas_native_size();
	scene.resize(canvas_native_size);
	scene.get_scene_base_mut().resolve_load_resolvers();
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::scene::SceneBase;
	use std::cell::Cell;

	//==============================================================================
	/// LOD 배율은 처음 품질 항목을 따르고, set_lod_bias 를 부르면 따르지 않고, 다시 따르게 하면 단계 값을 건다.
	//==============================================================================
	#[test]
	fn lod_bias_follows_quality_item() {
		use crate::core::qualitysettings::QualityItem;
		let engine = Engine::new(EngineConfiguration::new());
		assert!(engine.is_quality_following(QualityItem::LodBias));
		assert!(!engine.is_quality_following(QualityItem::RenderScale));
		engine.quality_settings.borrow_mut().set_level(QualityLevel::Low);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_lod_bias(), 0.4);
		engine.set_lod_bias(1.5);
		assert!(!engine.is_quality_following(QualityItem::LodBias));
		engine.quality_settings.borrow_mut().set_level(QualityLevel::Ultra);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_lod_bias(), 1.5);
		engine.set_quality_following(QualityItem::LodBias, true);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_lod_bias(), 2.0);
	}

	//==============================================================================
	/// 뿌리기 밀도 배율은 처음 품질 항목을 따르고, set_foliage_density_scale 을 부르면 따르지 않고, 다시 따르게 하면 단계 값을 건다.
	//==============================================================================
	#[test]
	fn foliage_density_scale_follows_quality_item() {
		use crate::core::qualitysettings::QualityItem;
		let engine = Engine::new(EngineConfiguration::new());
		assert!(engine.is_quality_following(QualityItem::FoliageDensityScale));
		assert!(!engine.is_quality_following(QualityItem::RenderScale));
		engine.quality_settings.borrow_mut().set_level(QualityLevel::Low);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_foliage_density_scale(), 0.5);
		engine.set_foliage_density_scale(0.25);
		assert!(!engine.is_quality_following(QualityItem::FoliageDensityScale));
		engine.quality_settings.borrow_mut().set_level(QualityLevel::Ultra);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_foliage_density_scale(), 0.25);
		engine.set_quality_following(QualityItem::FoliageDensityScale, true);
		engine.apply_quality_changes_to_graphic();
		assert_eq!(engine.get_foliage_density_scale(), 1.0);
	}


	//==============================================================================
	/// 시험용 씬. (create, destroy, 페이지 복원 훅이 불린 수를 센다)
	//==============================================================================
	struct CountingScene {
		scene_base: SceneBase,
		create_count: Rc<Cell<u32>>,
		destroy_count: Rc<Cell<u32>>,
		restore_count: Rc<Cell<u32>>,
	}

	impl CountingScene {
		//==============================================================================
		/// 세는 칸을 나눠 들고 생성.
		//==============================================================================
		fn create_boxed(create_count: &Rc<Cell<u32>>, destroy_count: &Rc<Cell<u32>>, restore_count: &Rc<Cell<u32>>) -> Box<dyn Scene> {
			Box::new(CountingScene {
				scene_base: SceneBase::new(),
				create_count: create_count.clone(),
				destroy_count: destroy_count.clone(),
				restore_count: restore_count.clone(),
			})
		}
	}

	impl Scene for CountingScene {
		//==============================================================================
		/// 씬 공통 상태 반환.
		//==============================================================================
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		//==============================================================================
		/// 씬 공통 상태 반환. (변경용)
		//==============================================================================
		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		//==============================================================================
		/// 생성. (create 수를 센다)
		//==============================================================================
		fn load(&mut self, _engine: &Engine) {
			self.create_count.set(self.create_count.get() + 1);
		}

		//==============================================================================
		/// 해제. (destroy 수를 센다)
		//==============================================================================
		fn destroy(&mut self) {
			self.destroy_count.set(self.destroy_count.get() + 1);
		}

		//==============================================================================
		/// 페이지 프로세스 복원. (복원 수에 100 을 더한다)
		//==============================================================================
		fn on_page_process_restored(&mut self) {
			self.restore_count.set(self.restore_count.get() + 100);
		}

		//==============================================================================
		/// 페이지 가시성 복원. (복원 수에 1 을 더한다)
		//==============================================================================
		fn on_page_visibility_restored(&mut self) {
			self.restore_count.set(self.restore_count.get() + 1);
		}
	}

	//==============================================================================
	/// GameSceneBase 를 품고 Scene 을 바로 구현한 씬. (draw_on_load 를 덮어쓰고 바탕 draw_on_load 를 부르지 않는다, initialize 수를 센다)
	//==============================================================================
	struct DirectGameScene {
		game_scene_base: crate::game::gamescene::GameSceneBase,
		initialize_count: Rc<Cell<u32>>,
	}

	impl Scene for DirectGameScene {
		//==============================================================================
		/// 씬 바탕 상태를 돌려준다.
		//==============================================================================
		fn get_scene_base(&self) -> &SceneBase {
			self.game_scene_base.get_scene_base()
		}

		//==============================================================================
		/// 씬 바탕 상태를 고칠 수 있게 돌려준다.
		//==============================================================================
		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			self.game_scene_base.get_scene_base_mut()
		}

		//==============================================================================
		/// 씬을 불러올 때 부른다. (시험용 씬은 할 일이 없다)
		//==============================================================================
		fn load(&mut self, engine: &Engine) {
			self.game_scene_base.set_loading_min_duration_ms(50.0);
			self.game_scene_base.load(engine);
		}

		//==============================================================================
		/// 불러오는 동안의 그리기. (시험용 씬은 그리지 않는다)
		//==============================================================================
		fn draw_on_load(&mut self, _graphic: &mut Graphic) {
		}

		//==============================================================================
		/// 씬 시작 때 부른다. (시험용 씬은 할 일이 없다)
		//==============================================================================
		fn initialize(&mut self, _engine: &Engine) {
			self.initialize_count.set(self.initialize_count.get() + 1);
		}
	}

	//==============================================================================
	/// GameSceneBase 의 로딩 시각과 건너뛰기는 엔진이 로딩 중 프레임마다 잡는다. (원본 df379ce 의 엔진 프레임 함수)
	/// - 씬이 draw_on_load 를 덮어쓰고 바탕을 부르지 않아도 최소 노출 시간 뒤 initialize 가 불린다. (엔진 프레임의 로딩 중 씬 한 프레임 advance_loading_scene 을 돌린다)
	//==============================================================================
	#[test]
	fn game_scene_loading_gate_opens_without_base_draw_on_load() {
		let initialize_count = Rc::new(Cell::new(0));
		let scene = Box::new(DirectGameScene {
			game_scene_base: crate::game::gamescene::GameSceneBase::new(),
			initialize_count: initialize_count.clone(),
		});
		let mut scene = scene;
		let engine = Engine::new(EngineConfiguration::new());
		// 첫 프레임 전에 불러온다. (로딩 문은 첫 로딩 프레임의 시각부터 잰다)
		scene.load(engine);
		let mut current_seconds = 0.0;
		for _ in 0..120 {
			current_seconds += 1.0 / 60.0;
			engine.get_time_manager_mut().update(current_seconds);
			advance_loading_scene(engine, scene.as_mut(), current_seconds, f64::INFINITY);
			if scene.get_scene_base().is_loaded() {
				break;
			}
		}
		assert_eq!(initialize_count.get(), 1, "로딩 문이 열려 initialize 가 불린다");
		// 최소 노출 시간 50 ms 와 씬 불러오기 뒤 0.3 초를 지나서야 열린다.
		assert!(current_seconds > 0.35, "{}", current_seconds);
	}

	//==============================================================================
	/// 씬 하나 내리기: 프레임이 끝날 때 그 씬만 destroy, 다른 씬은 남고, create 전인 씬은 create 없이 빠진다.
	/// (불러오기를 마친 씬으로 본다. 불러오는 도중에 내린 씬은 scene_unloaded_while_loading_still_initializes)
	//==============================================================================
	#[test]
	fn unload_scene_removes_only_that_scene() {
		let first_counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let second_counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let third_counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&first_counts[0], &first_counts[1], &first_counts[2]));
		engine_runner.apply_pending_scenes();
		let second_scene_id = engine_runner.engine.load_scene(CountingScene::create_boxed(&second_counts[0], &second_counts[1], &second_counts[2]));
		engine_runner.apply_pending_scenes();
		assert_eq!(engine_runner.scene_list.len(), 2);
		let first_scene_id = engine_runner.scene_list[0].get_scene_base().get_scene_id().expect("핸들");
		assert_ne!(first_scene_id, second_scene_id);

		let first_scene_base_id = SceneId::from(engine_runner.scene_list[0].get_scene_base());
		assert_eq!(first_scene_base_id, first_scene_id);
		for scene in engine_runner.scene_list.iter_mut() {
			scene.get_scene_base_mut().set_loaded(true);
		}
		engine_runner.engine.unload_scene(engine_runner.scene_list[0].get_scene_base());
		assert_eq!(first_counts[1].get(), 0);
		engine_runner.apply_pending_scenes();
		assert_eq!(first_counts[1].get(), 1);
		assert_eq!(second_counts[1].get(), 0);
		assert_eq!(engine_runner.scene_list.len(), 1);
		assert_eq!(engine_runner.scene_list[0].get_scene_base().get_scene_id(), Some(second_scene_id));

		// 같은 프레임에 불러오고 내리면 create 도 destroy 도 없다. 이미 내린 핸들은 아무것도 하지 않는다.
		let third_scene_id = engine_runner.engine.load_scene(CountingScene::create_boxed(&third_counts[0], &third_counts[1], &third_counts[2]));
		engine_runner.engine.unload_scene(third_scene_id);
		engine_runner.engine.unload_scene(first_scene_id);
		engine_runner.apply_pending_scenes();
		assert_eq!(third_counts[0].get(), 0);
		assert_eq!(third_counts[1].get(), 0);
		assert_eq!(first_counts[1].get(), 1);
		assert_eq!(engine_runner.scene_list.len(), 1);
	}

	//==============================================================================
	/// 불러온 씬은 create 뒤 루트가 뷰 크기(자리 0, 왼쪽 위 피벗)가 되고, 맡긴 애셋이 끝난 뒤 0.3초 더 지나야 initialize 된다. 핸들 목록에 든다.
	//==============================================================================
	#[test]
	fn scene_root_fits_view_and_initialize_waits_extra_load_time() {
		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		engine_runner.engine.get_view_manager_mut().calculate_view_rect(640, 360, 1.0);
		engine_runner.apply_pending_scenes();
		let view_size = engine_runner.engine.get_view_manager().get_view_size();
		let root = engine_runner.scene_list[0].get_scene_base().get_root();
		assert_eq!(root.get_content_size(), view_size);
		assert_eq!(root.get_pivot(), Pivot::TOP_LEFT);
		assert_eq!(root.get_local_position(), Vector2::zero());
		assert_eq!(engine_runner.engine.get_all_loaded_scenes().len(), 1);
		assert!(!engine_runner.scene_list[0].get_scene_base().is_loaded());

		let created_time = engine_runner.scene_list[0].get_scene_base_mut().mark_tracked_assets_finished(0.0);
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), created_time + 0.25);
		assert!(!engine_runner.scene_list[0].get_scene_base().is_loaded());
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), created_time + 0.31);
		assert!(engine_runner.scene_list[0].get_scene_base().is_loaded());

		engine_runner.engine.unload_all_scenes();
		engine_runner.apply_pending_scenes();
		assert!(engine_runner.engine.get_all_loaded_scenes().is_empty());
	}

	//==============================================================================
	/// 찍기 모드에서 첫 프레임 전에 불러온 씬은 맡긴 애셋이 이미 끝나 있어도(데스크탑은 파일을 바로 읽는다) 0.3 초 세기를 첫 프레임 시각(1/60 초)부터 한다.
	/// (원본은 fetch 가 첫 프레임 뒤에 끝나 세기가 첫 프레임 시각에 시작한다. 시계 0 에서 시작하면 첫 tick 이 한 프레임 일찍 와 프레임 번호가 어긋났다)
	//==============================================================================
	#[test]
	fn capture_scene_load_wait_starts_at_first_frame_time() {
		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		engine_runner.capture_request = Some(CaptureRequest { output_path: String::from("unused_{frame}.png"), frame_numbers: vec![20], is_exit_after_last_capture: false });
		engine_runner.engine.get_view_manager_mut().calculate_view_rect(640, 360, 1.0);
		engine_runner.apply_pending_scenes();
		// 첫 프레임 전에는 세기를 시작하지 않았다. (시작 시각을 지금 처음 적으면 그 값이 그대로 돌아온다)
		assert_eq!(engine_runner.scene_list[0].get_scene_base_mut().mark_tracked_assets_finished(1.0 / 60.0), 1.0 / 60.0, "첫 프레임 전에 세기가 시계 0 에서 시작했다");
	}

	//==============================================================================
	/// 페이지 복원: 입력을 비우고 씬마다 훅을 부른다.
	//==============================================================================
	#[test]
	fn page_restore_hooks_reach_scenes_and_clear_input() {
		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		engine_runner.apply_pending_scenes();
		engine_runner.engine.get_input_manager_mut().push_key("KeyA");
		assert!(engine_runner.engine.get_input_manager().is_key_pressed("KeyA"));
		engine_runner.notify_page_visibility_restored();
		assert_eq!(counts[2].get(), 1);
		assert!(!engine_runner.engine.get_input_manager().is_key_pressed("KeyA"));
		engine_runner.notify_page_process_restored();
		assert_eq!(counts[2].get(), 101);
		assert_eq!(engine_runner.scene_list.len(), 1);
	}

	//==============================================================================
	/// 페이지 이벤트: 가려짐을 적고 리스너에 넘긴다. 버린 리스너는 더 부르지 않는다.
	//==============================================================================
	#[test]
	fn page_events_reach_listeners() {
		let engine = Engine::new(EngineConfiguration::new());
		let received_list: Rc<RefCell<Vec<PageEvent>>> = Rc::new(RefCell::new(Vec::new()));
		let received_list_for_listener = received_list.clone();
		let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
			received_list_for_listener.borrow_mut().push(page_event);
		}));
		engine.add_page_event_listener(&page_event_listener);
		assert!(!engine.is_page_hidden());
		engine.dispatch_page_event(PageEvent::Hidden);
		assert!(engine.is_page_hidden());
		engine.dispatch_page_event(PageEvent::Blurred);
		engine.dispatch_page_event(PageEvent::Visible);
		assert!(!engine.is_page_hidden());
		assert_eq!(*received_list.borrow(), vec![PageEvent::Hidden, PageEvent::Blurred, PageEvent::Visible]);
		engine.remove_page_event_listener(&page_event_listener);
		engine.dispatch_page_event(PageEvent::Focused);
		assert_eq!(received_list.borrow().len(), 3);
	}

	//==============================================================================
	/// 포인터 잠금: 실제 상태가 바뀔 때만 PointerLocked, PointerUnlocked 를 넘기고 is_pointer_locked 가 따라간다. 창이 없으면 잠그지 않는다.
	//==============================================================================
	#[test]
	fn pointer_lock_changes_reach_listeners() {
		let engine = Engine::new(EngineConfiguration::new());
		let received_list: Rc<RefCell<Vec<PageEvent>>> = Rc::new(RefCell::new(Vec::new()));
		let received_list_for_listener = received_list.clone();
		let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
			received_list_for_listener.borrow_mut().push(page_event);
		}));
		engine.add_page_event_listener(&page_event_listener);
		assert!(!engine.is_pointer_locked());
		engine.set_pointer_locked(true);
		assert!(!engine.is_pointer_locked());
		assert!(received_list.borrow().is_empty());
		engine.update_pointer_locked(true);
		engine.update_pointer_locked(true);
		assert!(engine.is_pointer_locked());
		engine.update_pointer_locked(false);
		assert!(!engine.is_pointer_locked());
		engine.dispatch_page_event(PageEvent::PointerLocked);
		assert!(engine.is_pointer_locked());
		engine.dispatch_page_event(PageEvent::PointerUnlocked);
		assert!(!engine.is_pointer_locked());
		assert_eq!(*received_list.borrow(), vec![PageEvent::PointerLocked, PageEvent::PointerUnlocked, PageEvent::PointerLocked, PageEvent::PointerUnlocked]);
	}

	//==============================================================================
	/// 창 방식: 실제 상태가 바뀔 때만 FullscreenEntered, FullscreenExited 를 넘기고 전체 화면 상태가 따라간다. 창으로 바꾸기는 창일 때 아무 일도 없다.
	/// (주 스레드에서는 Engine::new 가 숨긴 창을 지으므로 전체 화면으로 바꾸는 것은 부르지 않는다)
	//==============================================================================
	#[test]
	fn window_mode_changes_reach_listeners() {
		let engine = Engine::new(EngineConfiguration::new());
		let received_list: Rc<RefCell<Vec<PageEvent>>> = Rc::new(RefCell::new(Vec::new()));
		let received_list_for_listener = received_list.clone();
		let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
			received_list_for_listener.borrow_mut().push(page_event);
		}));
		engine.add_page_event_listener(&page_event_listener);
		assert_eq!(engine.get_window_mode(), WindowMode::Windowed);
		engine.set_window_mode(WindowMode::Windowed);
		assert!(received_list.borrow().is_empty());
		engine.update_window_mode(WindowMode::Fullscreen);
		engine.update_window_mode(WindowMode::Fullscreen);
		assert!(engine.is_fullscreen.get());
		engine.update_window_mode(WindowMode::Windowed);
		assert!(!engine.is_fullscreen.get());
		engine.dispatch_page_event(PageEvent::FullscreenEntered);
		assert!(engine.is_fullscreen.get());
		engine.dispatch_page_event(PageEvent::FullscreenExited);
		assert!(!engine.is_fullscreen.get());
		assert_eq!(*received_list.borrow(), vec![PageEvent::FullscreenEntered, PageEvent::FullscreenExited, PageEvent::FullscreenEntered, PageEvent::FullscreenExited]);
		assert!(!engine.set_window_size(0, 0));
		assert_eq!(EngineConfiguration::new().min_canvas_aspect_ratio, 0.0);
	}

	//==============================================================================
	/// 최대 FPS 는 실행 중에 바꾸고, 잘못된 값은 0(제한 없음)이다.
	//==============================================================================
	#[test]
	fn maximum_frame_per_second_changes_at_runtime() {
		let engine = Engine::new(EngineConfiguration::new());
		assert_eq!(engine.get_maximum_frame_per_second(), 0.0);
		engine.set_maximum_frame_per_second(30.0);
		assert_eq!(engine.get_engine_configuration().maximum_frame_per_second, 30.0);
		engine.set_maximum_frame_per_second(-5.0);
		assert_eq!(engine.get_maximum_frame_per_second(), 0.0);
		engine.set_maximum_frame_per_second(f64::INFINITY);
		assert_eq!(engine.get_maximum_frame_per_second(), 0.0);
	}

	//==============================================================================
	/// 차례를 적는 시험 씬. (내리기와 터치 훅)
	//==============================================================================
	struct RecordingScene {
		scene_base: SceneBase,
		record_list: Rc<RefCell<Vec<&'static str>>>,
	}

	impl Scene for RecordingScene {
		//==============================================================================
		/// 씬 공통 상태 반환.
		//==============================================================================
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		//==============================================================================
		/// 씬 공통 상태 반환. (변경용)
		//==============================================================================
		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		//==============================================================================
		/// 종료처리. (finalize 를 적는다)
		//==============================================================================
		fn finalize(&mut self, _engine: &Engine) {
			self.record_list.borrow_mut().push("finalize");
		}

		//==============================================================================
		/// 로딩 해제. (unload 를 적는다)
		//==============================================================================
		fn unload(&mut self, _engine: &Engine) {
			self.record_list.borrow_mut().push("unload");
		}

		//==============================================================================
		/// 해제. (destroy 를 적는다)
		//==============================================================================
		fn destroy(&mut self) {
			self.record_list.borrow_mut().push("destroy");
		}

		//==============================================================================
		/// 터치 누름. (press 를 적는다)
		//==============================================================================
		fn touch_press(&mut self, _view_input_position: Vector2) {
			self.record_list.borrow_mut().push("press");
		}

		//==============================================================================
		/// 터치 이동. (move 를 적는다)
		//==============================================================================
		fn touch_move(&mut self, _view_input_position: Vector2) {
			self.record_list.borrow_mut().push("move");
		}

		//==============================================================================
		/// 터치 뗌. (release 를 적는다)
		//==============================================================================
		fn touch_release(&mut self, _view_input_position: Vector2) {
			self.record_list.borrow_mut().push("release");
		}

		//==============================================================================
		/// 마우스 휠. (wheel 을 적는다)
		//==============================================================================
		fn touch_wheel(&mut self, _view_input_position: Vector2, _wheel_delta: Vector2) {
			self.record_list.borrow_mut().push("wheel");
		}
	}

	//==============================================================================
	/// 씬 터치 훅은 원본 차례(누름, 같은 프레임 뗌, 누른 프레임 빼고 누르고 있음, 휠), 내리기는 finalize, unload, destroy.
	//==============================================================================
	#[test]
	fn scene_touch_hooks_and_unload_order() {
		let engine = Engine::new(EngineConfiguration::new());
		let record_list: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
		let mut scene = RecordingScene { scene_base: SceneBase::new(), record_list: record_list.clone() };
		let mut input_manager = engine.get_input_manager_mut();
		input_manager.set_touch_pressed(true);
		input_manager.set_touch_moved(true);
		drop(input_manager);
		dispatch_scene_touch(engine, &mut scene);
		engine.get_input_manager_mut().set_touch_pressed(false);
		dispatch_scene_touch(engine, &mut scene);
		let mut input_manager = engine.get_input_manager_mut();
		input_manager.set_touch_moved(false);
		input_manager.set_touch_released(true);
		input_manager.add_wheel_delta(0.0, 10.0);
		drop(input_manager);
		dispatch_scene_touch(engine, &mut scene);
		begin_scene_instance_unload(engine, &mut scene);
		scene.destroy();
		assert_eq!(*record_list.borrow(), vec!["press", "move", "release", "wheel", "finalize", "unload", "destroy"]);
	}

	//==============================================================================
	/// 화면 저장 요청은 지난 번호면 지금 프레임으로, 번호 글은 쉼표로 여럿(같은 번호 한 번, 없으면 120), PNG 로 굽는다.
	//==============================================================================
	#[test]
	fn capture_time_step_matches_original() {
		// 찍기 모드는 프레임마다 1/60 초. 30 번째 프레임의 시간은 원본을 헤드리스 크롬 ?capture=30 으로 돌려 읽은 값과 같다.
		let mut time_manager = TimeManager::new();
		for frame_number in 1..=30 {
			time_manager.update(read_capture_seconds_since_startup(frame_number));
		}
		assert_eq!(time_manager.get_time(), 0.48333333333333345);
		assert_eq!(time_manager.get_time_delta(), 0.01666666666666672);
		assert_eq!(time_manager.get_realtime_since_startup(), 0.5000000000000001);
	}

	//==============================================================================
	/// 프레임 번호: run 전에는 0, 엔진을 돌리기 시작하면 1 이다. (원본 run 의 startEngine)
	/// (프레임을 마칠 때마다 1 씩 느는 것은 그래픽이 있어야 해서 tests/gputhroughput.rs 가 숨긴 창에서 본다)
	//==============================================================================
	#[test]
	fn frame_number_is_zero_before_run_and_one_when_running() {
		let engine = Engine::new(EngineConfiguration::new());
		assert_eq!(engine.get_frame_number(), 0, "run 전에는 0");
		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let engine_runner = EngineRunner::new(engine, CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		assert_eq!(engine_runner.engine.get_frame_number(), 1, "돌리기 시작하면 1");
	}

	//==============================================================================
	/// 프레임 찍기 요청과 프레임 번호가 맞게 오가는지 시험한다.
	//==============================================================================
	#[test]
	fn frame_capture_request_and_frame_numbers() {
		let engine = Engine::new(EngineConfiguration::new());
		assert_eq!(engine.get_frame_number(), 0);
		engine.frame_number.set(5);
		engine.request_frame_capture(2, Box::new(|_png_bytes: &[u8]| {}));
		engine.request_frame_capture(9, Box::new(|_png_bytes: &[u8]| {}));
		assert!(engine.frame_capture_handler_map.borrow().contains_key(&5));
		assert!(engine.frame_capture_handler_map.borrow().contains_key(&9));
		assert_eq!(parse_capture_frame_numbers("240, 120,240,x"), vec![120, 240]);
		assert_eq!(parse_capture_frame_numbers(""), vec![120]);
		assert_eq!(parse_capture_frame_numbers("0"), vec![1]);
		assert_eq!(parse_capture_frame_numbers("0,1,240"), vec![1, 240]);
		let png_bytes = encode_png(&[255, 0, 0, 255], 1, 1).expect("png");
		assert_eq!(&png_bytes[1..4], b"PNG");
	}

	//==============================================================================
	/// 시험용 씬. (원본 async load 처럼 load 에서 불러오기 작업을 맡기고, initialize 에서 오래 도는 작업을 맡기고, unload 에서 내리기 작업을 맡긴다)
	//==============================================================================
	struct AsyncLoadScene {
		scene_base: SceneBase,
		load_step_count: u32,
		initialize_count: u32,
		long_task_handle: Rc<RefCell<Option<TaskHandle>>>,
		long_promise: Option<Promise<()>>,
		unload_promise: Option<Promise<()>>,
		destroy_count: Rc<Cell<u32>>,
		seen_load_step_count: Rc<Cell<u32>>,
	}

	impl Scene for AsyncLoadScene {
		//==============================================================================
		/// 씬 공통 상태 반환.
		//==============================================================================
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		//==============================================================================
		/// 씬 공통 상태 반환. (변경용)
		//==============================================================================
		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		//==============================================================================
		/// 생성. (불러오기 작업을 맡겨 첫 구간에서 한 단계, 다음 프레임에 한 단계 센다)
		//==============================================================================
		fn load(&mut self, engine: &Engine) {
			let load_task_handle = engine.spawn_scene_task(self, |mut scene_context| async move {
				let load_handle = AssetLoadHandle::create_pending("stage.json");
				let task_load_handle = load_handle.clone();
				scene_context.with(move |scene: &mut AsyncLoadScene, _engine| {
					scene.load_step_count += 1;
					task_load_handle.finish(Ok(b"{}".to_vec()));
				});
				load_handle.await.expect("읽힘");
				crate::base::wait::next_frame().await;
				scene_context.with(|scene, _engine| {
					scene.load_step_count += 1;
				});
			});
			self.scene_base.track_task(&load_task_handle);
		}

		//==============================================================================
		/// 초기화. (초기화 수를 세고 오래 도는 작업을 맡긴다)
		//==============================================================================
		fn initialize(&mut self, engine: &Engine) {
			self.initialize_count += 1;
			let long_promise = self.long_promise.take().expect("기다릴 Promise");
			let seen_load_step_count = self.seen_load_step_count.clone();
			let long_task_handle = engine.spawn_scene_task(self, move |mut scene_context| async move {
				long_promise.await;
				let load_step_count = scene_context.with(|scene, _engine| scene.load_step_count);
				seen_load_step_count.set(load_step_count);
			});
			*self.long_task_handle.borrow_mut() = Some(long_task_handle);
		}

		//==============================================================================
		/// 로딩 해제. (기다릴 Promise 가 있으면 내리기 작업을 맡긴다)
		//==============================================================================
		fn unload(&mut self, engine: &Engine) {
			if let Some(unload_promise) = self.unload_promise.take() {
				let unload_task_handle = engine.spawn_scene_task(self, move |_scene_context| async move {
					unload_promise.await;
				});
				self.scene_base.track_task(&unload_task_handle);
			}
		}

		//==============================================================================
		/// 해제. (destroy 수를 센다)
		//==============================================================================
		fn destroy(&mut self) {
			self.destroy_count.set(self.destroy_count.get() + 1);
		}
	}

	//==============================================================================
	/// 시험용 async 씬 만들기. (오래 도는 작업과 내리기 작업이 기다릴 Promise 를 넣는다)
	//==============================================================================
	fn create_async_load_scene(long_promise: Promise<()>, unload_promise: Option<Promise<()>>, destroy_count: &Rc<Cell<u32>>, seen_load_step_count: &Rc<Cell<u32>>, long_task_handle: &Rc<RefCell<Option<TaskHandle>>>) -> Box<dyn Scene> {
		Box::new(AsyncLoadScene {
			scene_base: SceneBase::new(),
			load_step_count: 0,
			initialize_count: 0,
			long_task_handle: long_task_handle.clone(),
			long_promise: Some(long_promise),
			unload_promise,
			destroy_count: destroy_count.clone(),
			seen_load_step_count: seen_load_step_count.clone(),
		})
	}

	//==============================================================================
	/// 씬의 async 불러오기: load 의 작업은 그 자리에서 첫 await 까지 돌고, 끝난 뒤 0.3초에 initialize 한다.
	/// 씬을 내려도 원본처럼 작업은 이어 돌고 씬 값은 작업이 끝날 때까지 산다. (목록에서는 빠지고 with 는 그 씬을 준다) 끝나면 destroy 하고 버린다.
	//==============================================================================
	#[test]
	fn scene_load_task_delays_initialize_and_unloaded_scene_lives_until_tasks_end() {
		let long_task_handle: Rc<RefCell<Option<TaskHandle>>> = Rc::new(RefCell::new(None));
		let destroy_count = Rc::new(Cell::new(0));
		let seen_load_step_count = Rc::new(Cell::new(0));
		let (long_promise, long_resolver) = Promise::create();
		let scene = create_async_load_scene(long_promise, None, &destroy_count, &seen_load_step_count, &long_task_handle);
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), scene);
		engine_runner.apply_pending_scenes();
		let read_scene = |engine_runner: &mut EngineRunner| -> (u32, u32) {
			let scene = engine_runner.scene_list[0].as_scene_any_mut().downcast_mut::<AsyncLoadScene>().expect("시험용 씬");
			(scene.load_step_count, scene.initialize_count)
		};
		assert_eq!(read_scene(&mut engine_runner), (1, 0));
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), 10.0);
		assert!(!engine_runner.scene_list[0].get_scene_base().is_loaded());
		engine_runner.poll_tasks();
		assert_eq!(read_scene(&mut engine_runner), (2, 0));
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), 10.0);
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), 10.2);
		assert!(!engine_runner.scene_list[0].get_scene_base().is_loaded());
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[0].as_mut(), 10.31);
		assert!(engine_runner.scene_list[0].get_scene_base().is_loaded());
		assert_eq!(read_scene(&mut engine_runner), (2, 1));

		let long_task_handle = long_task_handle.borrow().clone().expect("오래 도는 작업");
		assert!(!long_task_handle.is_finished());
		engine_runner.engine.unload_all_scenes();
		engine_runner.apply_pending_scenes();
		assert!(engine_runner.scene_list.is_empty());
		assert!(engine_runner.engine.get_all_loaded_scenes().is_empty());
		assert_eq!(engine_runner.detached_scene_list.len(), 1);
		assert_eq!(destroy_count.get(), 0);
		assert!(!long_task_handle.is_finished());
		long_resolver.resolve(());
		engine_runner.poll_tasks();
		assert!(long_task_handle.is_finished());
		assert_eq!(seen_load_step_count.get(), 2);
		assert!(engine_runner.detached_scene_list.is_empty());
		assert_eq!(destroy_count.get(), 1);
		assert_eq!(engine_runner.engine.task_executor.get_task_count(), 0);
	}

	//==============================================================================
	/// 불러오는 도중에 내린 씬: 원본 SceneManager.loadScene 처럼 불러오기 작업이 끝나고 0.3초 뒤에 initialize 까지 받고,
	/// 그동안과 그 뒤의 작업이 끝날 때까지 살아 있다가 destroy 된다.
	//==============================================================================
	#[test]
	fn scene_unloaded_while_loading_still_initializes() {
		let long_task_handle: Rc<RefCell<Option<TaskHandle>>> = Rc::new(RefCell::new(None));
		let destroy_count = Rc::new(Cell::new(0));
		let seen_load_step_count = Rc::new(Cell::new(0));
		let (long_promise, long_resolver) = Promise::create();
		let scene = create_async_load_scene(long_promise, None, &destroy_count, &seen_load_step_count, &long_task_handle);
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), scene);
		engine_runner.apply_pending_scenes();
		engine_runner.engine.unload_all_scenes();
		engine_runner.apply_pending_scenes();
		assert!(engine_runner.scene_list.is_empty());
		assert_eq!(engine_runner.detached_scene_list.len(), 1);
		engine_runner.poll_tasks();
		assert_eq!(engine_runner.detached_scene_list.len(), 1);
		std::thread::sleep(std::time::Duration::from_millis(320));
		engine_runner.poll_tasks();
		let read_initialize_count = |engine_runner: &mut EngineRunner| -> u32 {
			engine_runner.detached_scene_list[0].as_scene_any_mut().downcast_mut::<AsyncLoadScene>().expect("시험용 씬").initialize_count
		};
		assert_eq!(read_initialize_count(&mut engine_runner), 1);
		assert_eq!(destroy_count.get(), 0);
		long_resolver.resolve(());
		engine_runner.poll_tasks();
		assert_eq!(seen_load_step_count.get(), 2);
		assert!(engine_runner.detached_scene_list.is_empty());
		assert_eq!(destroy_count.get(), 1);
	}

	//==============================================================================
	/// 원본 await unloadScene: unload 가 맡긴 작업이 끝날 때까지 씬은 목록에 남아(원본처럼 tick 과 draw 를 받는다) Promise 가 풀리지 않고,
	/// 끝나면 목록에서 빠지고 풀린다.
	//==============================================================================
	#[test]
	fn unload_scene_async_waits_for_unload_task() {
		let long_task_handle: Rc<RefCell<Option<TaskHandle>>> = Rc::new(RefCell::new(None));
		let destroy_count = Rc::new(Cell::new(0));
		let seen_load_step_count = Rc::new(Cell::new(0));
		let (long_promise, _long_resolver) = Promise::create();
		let (unload_promise, unload_resolver) = Promise::create();
		let scene = create_async_load_scene(long_promise, Some(unload_promise), &destroy_count, &seen_load_step_count, &long_task_handle);
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), scene);
		engine_runner.apply_pending_scenes();
		let scene_id = engine_runner.scene_list[0].get_scene_base().get_scene_id().expect("핸들");
		let record_list: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
		let task_record_list = record_list.clone();
		engine_runner.engine.spawn_task(move |mut engine_context| async move {
			engine_context.with(|engine| engine.unload_scene_async(scene_id)).await;
			task_record_list.borrow_mut().push("unloaded");
		});
		engine_runner.apply_pending_scenes();
		assert_eq!(engine_runner.scene_list.len(), 1);
		assert_eq!(engine_runner.engine.get_all_loaded_scenes().len(), 1);
		engine_runner.poll_tasks();
		engine_runner.poll_tasks();
		assert!(record_list.borrow().is_empty());
		assert_eq!(engine_runner.scene_list.len(), 1);
		unload_resolver.resolve(());
		engine_runner.poll_tasks();
		assert!(engine_runner.scene_list.is_empty());
		assert!(engine_runner.engine.get_all_loaded_scenes().is_empty());
		engine_runner.poll_tasks();
		assert_eq!(*record_list.borrow(), vec!["unloaded"]);
		// 불러오기를 마치기 전에 내린 씬이라 원본 loadScene 처럼 initialize 를 받을 때까지 살아 있다.
		assert_eq!(engine_runner.detached_scene_list.len(), 1);
		assert_eq!(destroy_count.get(), 0);
	}

	//==============================================================================
	/// 원본 await loadScene, await unloadScene: 엔진 작업에서 initialize 까지 끝나면 핸들로, 내린 뒤에 풀린다.
	//==============================================================================
	#[test]
	fn load_scene_async_and_unload_scene_async_resolve() {
		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		engine_runner.apply_pending_scenes();
		let second_counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let second_scene = CountingScene::create_boxed(&second_counts[0], &second_counts[1], &second_counts[2]);
		let record_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
		let task_record_list = record_list.clone();
		let task_handle = engine_runner.engine.spawn_task(move |mut engine_context| async move {
			let scene_id = engine_context.with(|engine| engine.load_scene_async(second_scene)).await;
			task_record_list.borrow_mut().push(String::from("loaded"));
			engine_context.with(|engine| engine.unload_scene_async(scene_id)).await;
			let loaded_count = engine_context.with(|engine| engine.get_all_loaded_scenes().len());
			task_record_list.borrow_mut().push(format!("unloaded {}", loaded_count));
		});
		engine_runner.apply_pending_scenes();
		assert_eq!(second_counts[0].get(), 1);
		// 맡긴 것이 없는 씬은 apply_pending_scenes 가 엔진 시작 뒤 실제 초로 끝난 때를 찍는다. 그 때에 견준 시각을 넘긴다. (느린 기계에서도 같은 결과)
		let created_time = engine_runner.scene_list[1].get_scene_base_mut().mark_tracked_assets_finished(0.0);
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[1].as_mut(), created_time);
		engine_runner.poll_tasks();
		assert!(record_list.borrow().is_empty());
		initialize_scene_if_ready(&mut engine_runner.engine, engine_runner.scene_list[1].as_mut(), created_time + 0.31);
		engine_runner.poll_tasks();
		assert_eq!(*record_list.borrow(), vec![String::from("loaded")]);
		engine_runner.apply_pending_scenes();
		assert_eq!(second_counts[1].get(), 1);
		engine_runner.poll_tasks();
		assert_eq!(*record_list.borrow(), vec![String::from("loaded"), String::from("unloaded 1")]);
		assert!(task_handle.is_finished());
	}

	//==============================================================================
	/// 원본 await requestFrameCapture(번호): 그 프레임의 PNG 바이트로 풀린다.
	//==============================================================================
	#[test]
	fn request_frame_capture_async_resolves_with_png_bytes() {
		let engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), Box::new(RecordingScene { scene_base: SceneBase::new(), record_list: Rc::new(RefCell::new(Vec::new())) }));
		let mut capture_promise = engine_runner.engine.request_frame_capture_async(1);
		let handler_list = engine_runner.engine.frame_capture_handler_map.borrow_mut().remove(&1).expect("요청");
		for capture_handler in handler_list {
			capture_handler(&[1, 2, 3]);
		}
		let waker = std::task::Waker::noop();
		let mut context = std::task::Context::from_waker(waker);
		assert_eq!(std::pin::Pin::new(&mut capture_promise).poll(&mut context), std::task::Poll::Ready(vec![1, 2, 3]));
	}

	//==============================================================================
	/// "data:" 주소 애셋. (데스크탑은 주소를 풀어 바이트로, 소리는 형을 보지 않고 내용으로 가린다. 원본 fetch, decodeAudioData 와 같다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	#[test]
	fn data_url_assets_load_on_desktop() {
		//==============================================================================
		/// 바이트를 base64 글로. (시험용 data: 주소를 만든다, 끝은 = 로 채운다)
		//==============================================================================
		fn encode_base64(bytes: &[u8]) -> String {
			const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
			let mut text = String::new();
			for chunk in bytes.chunks(3) {
				let value = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
				for index in 0..4 {
					if index <= chunk.len() {
						text.push(ALPHABET[(value >> (18 - 6 * index) & 63) as usize] as char);
					}
					else {
						text.push('=');
					}
				}
			}
			text
		}
		let engine = Engine::new(EngineConfiguration::new());
		// 타임라인 편집기가 넣는 꼴. (FileReader.readAsDataURL, 형은 파일 확장자에서 오고 틀려도 된다)
		let webm_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets/audio/opus_stereo.webm")).expect("webm");
		let audio_asset = engine.load_audio_asset(&format!("data:application/octet-stream;base64,{}", encode_base64(&webm_bytes))).expect("data audio");
		assert!(audio_asset.is_loaded());
		assert!((audio_asset.get_duration() - 11002.0 / 44100.0).abs() < 1e-9);
		assert!(engine.load_audio_asset("data:audio/wav;base64,@@").is_err());
		// 애셋 바이트 부탁은 그 자리에서 끝나고 형을 응답 형으로 둔다.
		let load_handle = engine.request_asset_bytes("data:text/plain;charset=utf-8,hello%20world");
		assert!(load_handle.is_loaded());
		assert_eq!(load_handle.get_bytes().expect("bytes").as_slice(), b"hello world");
		assert_eq!(load_handle.get_content_type().as_deref(), Some("text/plain;charset=utf-8"));
		assert!(engine.request_asset_bytes("data:nocomma").is_failed());
		// 그림.
		let png_bytes = encode_png(&[0, 255, 0, 255], 1, 1).expect("png");
		let image = engine.load_image(&format!("data:image/png;base64,{}", encode_base64(&png_bytes))).expect("data image");
		assert_eq!((image.get_width(), image.get_height()), (1, 1));
	}

	//==============================================================================
	/// 설정을 읽는 함수는 설정을 빌려 둔 채 불러도 된다. (창을 지을 때 설정을 쥔 채 창 아이콘 경로를 풀어도 겹쳐 빌리지 않는다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	#[test]
	fn configuration_readers_work_while_configuration_is_borrowed() {
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.window_icon_path = "icon.png".to_string();
		let engine = Engine::new(engine_configuration);
		let borrowed_configuration = engine.get_engine_configuration();
		let window_icon_path = engine.resolve_asset_path(&borrowed_configuration.window_icon_path);
		assert!(window_icon_path.ends_with("icon.png"));
		assert_eq!(engine.get_maximum_frame_per_second(), borrowed_configuration.maximum_frame_per_second);
	}

	//==============================================================================
	/// 품질 설정: antialias false 는 화면 MSAA 0, quality_values 가 이기고, 단계 기본은 보통이다.
	/// 바뀜 알림은 프레임 첫머리에 한 번 가고, 알림 안에서 품질 설정을 다시 빌려도 된다.
	//==============================================================================
	#[test]
	fn quality_settings_follow_configuration_and_notify_at_frame_start() {
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.antialias = false;
		let engine = Engine::new(engine_configuration);
		assert_eq!(engine.get_quality_settings().get_level(), QualityLevel::Medium);
		assert_eq!(engine.get_quality_settings().read_values().screen_msaa_sample_count, 0);
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.antialias = false;
		engine_configuration.quality_values = vec![QualityValue::ScreenMsaaSampleCount(2)];
		let engine = Engine::new(engine_configuration);
		assert_eq!(engine.get_quality_settings().read_values().screen_msaa_sample_count, 2);

		let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), CountingScene::create_boxed(&counts[0], &counts[1], &counts[2]));
		let engine = engine_runner.engine;
		assert_eq!(engine.get_quality_settings().read_values().screen_msaa_sample_count, 4);
		let received_list: Rc<RefCell<Vec<(QualityLevel, Vec<crate::core::qualitysettings::QualityItem>)>>> = Rc::new(RefCell::new(Vec::new()));
		let listener_received_list = received_list.clone();
		engine.get_quality_settings_mut().add_change_listener(Box::new(move |_values, changed_item_list| {
			let level = Engine::get_engine().unwrap().get_quality_settings().get_level();
			listener_received_list.borrow_mut().push((level, changed_item_list.to_vec()));
		}));
		engine_runner.update_engine();
		assert!(received_list.borrow().is_empty());
		engine.get_quality_settings_mut().set_level(QualityLevel::High);
		engine.get_quality_settings_mut().set_value(QualityValue::Fxaa(true));
		assert!(received_list.borrow().is_empty());
		engine_runner.update_engine();
		engine_runner.update_engine();
		let received_list = received_list.borrow();
		assert_eq!(received_list.len(), 1);
		assert_eq!(received_list[0].0, QualityLevel::High);
		assert!(received_list[0].1.contains(&crate::core::qualitysettings::QualityItem::Fxaa));
	}
}
