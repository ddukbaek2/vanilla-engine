//==============================================================================
//! 데스크탑 플랫폼. (윈도우, 맥, 리눅스)
//! - 창(winit)과 GL 3.3 코어 컨텍스트(glutin)를 만들고, 창의 다시 그리기 요청마다 엔진 프레임을 하나 돈다.
//! - 창 이벤트를 입력 관리자 꼴로 바꿔 넣는다. (키는 W3C KeyboardEvent.code 와 같은 이름, 마우스 단추는 원본처럼 어느 것이든 터치, 왼쪽만으로 바꿀 수 있다)
//! - 엔진 본체(EngineRunner)는 창을 모른다. 여기서 프레임을 부르고, 그린 뒤 화면을 넘긴다.
//! - 창을 모르는 프레임 코드(크기 맞추기, 화면 남기기와 늘이기, 최대 FPS 차례, 입력 넣기)는 바깥 갈래와 같이 쓴다. (platform/nativeframe.rs)
//! - 글 입력(키 글자, 편집 키, IME 조합)과 클립보드는 desktop/textinput.rs 가 맡는다. 오른쪽 단추는 입력 필드 문맥 메뉴 요청이다.
//! - 맥의 게임패드 진동은 desktop/gamepadhaptics.rs 가 맡는다. (GameController 와 CoreHaptics, 다른 OS 는 gilrs 가 떤다)
//! - 마지막으로 쓴 장치를 키, 마우스, 손가락 이벤트마다 적는다. 막을 키(set_prevented_keys)와 오른쪽 클릭 메뉴 막기는 창에 막을 브라우저 기본 동작이 없어 쓰지 않는다.
//!   (크롬에서 막은 것과 같은 결과다. winit 은 윈도우에서 메뉴가 없는 창의 WM_SYSKEYUP 을 DefWindowProc 에 넘기지 않아 Alt, F10 도 시스템 메뉴로 들어가지 않는다)
//! - 페이지 이벤트: 창이 가려짐(Occluded, 맥과 X11 이 알린다), 최소화(크기 0 이나 is_minimized, 윈도우가 이것으로 알린다), 앱 멈춤(suspended, 모바일),
//!   웨이랜드 프레임 콜백이 3 초 넘게 오지 않음(크롬 리눅스 웨이랜드의 가려짐, desktop/waylandframecallback.rs)
//!   가운데 하나라도 맞으면 Hidden, 모두 풀리면 Visible 과 on_page_visibility_restored. 포커스는 Focused / Blurred, 마우스 단추와 손가락 누름은 PointerDown.
//!   웨이랜드의 xdg_toplevel suspended 상태는 winit 이 쥐고 알리지 않아 받지 못한다.
//! - 웨이랜드 수직 동기: EGL 스왑 간격을 0 으로 두고 넘기기 전에 지난 프레임 콜백을 1/20 초까지 기다린다. (메사는 간격 1 이면 가려진 창에서 스왑 안에 멈춘다)
//! - 캔버스 크기(auto_resize_on_window_resize): 창은 캔버스가 창을 가득 채운 페이지와 같다. 켜면 원본처럼 visualViewport(창에서 화면 키보드가 가린 아래를 뺀 것)에
//!   맞추고 ignore_virtual_keyboard_resize 와 캔버스 비 상한을 건다. 끄면 창 크기 그대로다.
//! - 화면 키보드: 윈도우는 크롬처럼 손가락으로 플랫폼 입력 필드에 포커스하면 터치 키보드(InputPane)를 띄우고 가린 영역을 visualViewport 에서 뺀다. (desktop/windowsinputpane.rs)
//!   맥과 리눅스는 크롬처럼 뷰포트를 줄이지 않는다.
//! - 드로잉 버퍼 남기기(preserve_drawing_buffer): 다 그린 프레임을 떠 두고 다음 프레임 첫머리에 되그린다. (nativeframe/preserveddrawingbuffer.rs)
//! - 페이지 프로세스 복원(on_page_process_restored, 원본 Chromium freeze 뒤 resume 과 bfcache): suspended 뒤 resumed, 그리고 시스템 잠자기에서 깬 것.
//!   윈도우는 창을 서브클래싱해 WM_POWERBROADCAST 의 PBT_APMRESUMEAUTOMATIC 을 받는다. (desktop/windowsplatform.rs, 윈도우의 단조 시계는 잠든 동안에도 흘러 시계로는 못 가린다)
//!   맥과 리눅스는 두 프레임 사이에 벽시계(SystemTime)가 단조 시계(Instant)보다 SYSTEM_SLEEP_GAP_SECONDS 넘게 더 흘렀으면 깬 것으로 본다.
//!   (러스트 Instant 는 맥에서 CLOCK_UPTIME_RAW, 리눅스에서 CLOCK_MONOTONIC 이라 잠든 동안 멈춘다. 러스트는 이것을 보장하지 않는다고 적어 두었다)
//! - 주된 손이 손가락인지(is_coarse_pointer): 윈도우는 크로미엄의 (pointer: coarse) 판정을 옮겨 태블릿 모드나 마우스 없는 터치 기기면 참이다.
//!   맥은 크로미엄도 늘 마우스로 보아 거짓이다. 리눅스와 그 밖의 유닉스는 크로미엄처럼 화면 서버(웨이랜드 wl_seat 능력, X11 XInput 장치 목록)에서 터치스크린과
//!   마우스, 터치패드를 읽어 터치스크린만 있으면 참이다. (desktop/linuxplatform.rs, 읽은 값은 2 초 동안 쓴다)
//! - 키 이름: winit 의 SuperLeft, SuperRight 는 W3C 의 MetaLeft, MetaRight, winit 의 Meta 는 W3C 의 Super 로 바꿔 넣는다.
//! - 그림 커서(PointerCursor.register_image_cursor): 그림 파일을 읽어 winit 의 CustomCursor 로 만든다. 맥은 그림 크기가 그대로 포인트 크기라 1 배 그림을,
//!   윈도우와 리눅스는 물리 픽셀이라 창 배율에 맞춰(2 배 그림이 있으면 그것을) 늘인 그림과 핫스팟을 쓴다. 만드는 동안과 못 만들면 함께 준 CSS 커서다.
//! - 렌더 배율 상한(ViewManager.set_max_render_pixel_ratio): 그 배율로 줄인 크기로 그리고 프레임 끝에 창 크기로 늘인다. (nativeframe/renderscaler.rs)
//!   입력 좌표는 창의 배율로 논리 좌표로 바꾸므로 렌더 크기와 상관없다.
//! - 캔버스 비 상한(EngineConfiguration.max_canvas_aspect_ratio): 창이 그보다 길쭉하면 캔버스(그리는 영역)를 원본처럼 줄여 창 가운데에 두고 나머지는 검다.
//!   하한(min_canvas_aspect_ratio)도 같은 길로, 창이 그보다 세로로 길면 세로를 줄인다. (platform::fit_canvas_aspect_ratio)
//! - 창 방식(Engine::set_window_mode): 전체 화면은 경계 없는 전체 화면(winit Fullscreen::Borderless), 운영체제가 바꾼 것은 창 크기가 바뀔 때 읽어 알린다. 배타 전체 화면(Engine::set_exclusive_fullscreen)은 윈도우와 X11 은 winit Fullscreen::Exclusive 이고 다른 창으로 넘어가면 모니터를 돌려놓고 접어 둔다.
//!   맥은 모니터를 잡지 않고 해상도만 바꾼다. (desktop/macexclusivefullscreen.rs, 다른 프로그램이 해상도를 되돌리면 웨이랜드의 길로 간다) 웨이랜드는 프로그램이 모니터의 해상도를 바꿀 수 없어, 고른 해상도로 그린 화면을 전체 화면 창에 비를 지켜 채운다. (SDL 과 같은 길)
//!   입력 좌표에서 캔버스의 왼쪽 위를 빼고, read_canvas_client_position 이 그 자리를 돌려준다.
//! - 페이지 주소의 쿼리 값(read_page_query_value)은 환경 변수 VANILLA_ 뒤에 이름을 대문자 뱀꼴로 붙인 것으로 읽는다. (safeArea → VANILLA_SAFE_AREA)
//! - 찍기 모드(VANILLA_CAPTURE_PATH)는 창을 숨기고 돈다. 숨긴 창은 다시 그리기 요청과 수직 동기가 없어 about_to_wait 에서 프레임을 바로 돌고 주사율로 빠르기를 맞춘다.
//!   가려짐 알림은 받지 않는다. 맥은 독 아이콘과 포커스도 가져가지 않는다. 창을 보려면 VANILLA_CAPTURE_SHOW_WINDOW=1.
//! - 그래픽 장치(VANILLA_GRAPHICS_DEVICE): 없거나 opengl 이면 OpenGL 을 바로 부른다. opengl-explicit 이면 같은 GL 컨텍스트의 OpenGL 장치를 끼운 장치로 넣어, OpenGL 이 아닌 백엔드와 같은 길(앞단이 패스와 파이프라인으로 바꿔 넘기는 길)로 돈다.
//!   null 이면 GL 컨텍스트를 짓지 않고 아무것도 그리지 않는 빈 장치를 끼운다. (GPU 가 없는 기계에서 게임의 흐름을 끝까지 돌릴 때, 창과 입력과 소리는 그대로다)
//!   값이 없고 install_graphics_device 로 맡긴 함수가 있으면 그 장치를 끼운다. (desktop/graphicsdevicerequest.rs) 짓지 못하면 까닭을 적고 창을 새로 열어 OpenGL 로 그린다.
//!   창에 화면을 내는 길은 WindowOutput 이 가른다. OpenGL 이 아닌 장치는 창 손잡이로 제 화면 판을 짓고 프레임을 닫을 때 스스로 넘긴다. 이때 엔진은 화면을 넘기지도 수직 동기를 기다리지도 않는다.
//!   셰이더 적기(VANILLA_SHADER_RECORD_PATH)를 켜면 OpenGL 을 고른 때도 opengl-explicit 으로 돈다. 그 길만 파이프라인을 알아 같이 적고, 그림은 바이트까지 같다. GL 식으로 자원을 짓는 게임 코드는 이 길에서 멈추는데, 그런 게임은 꾸러미를 쓰는 장치로도 돌지 못한다.
//!   끼운 장치를 도중에 잃으면(DeviceError::DeviceLost) 웹에서 컨텍스트를 잃었을 때와 같다. 게임에 GraphicContextEvent::Lost 를 알리고, 프레임 사이에 같은 창으로 장치를 다시 짓고, 엔진의 자원을 다시 지은 뒤 Restored 를 알린다. 지어지지 않으면 1 초마다 다시 해 보고, 2 분 남짓 되지 않으면 까닭을 담아 게임을 끝낸다. (platform/nativeframe.rs 의 recover_device)
//!   OpenGL 로 도는 창은 잃음을 알 길이 없어 그대로다. 일부러 잃어 보는 것은 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=<프레임> 이다. (core/graphicsdevice/replaceabledevice.rs, 끼운 장치에만 걸린다)
//! - 끼운 장치의 약속 검사(VANILLA_GRAPHICS_DEVICE_CHECK=1): 끼운 장치를 검사 장치로 감싸, 앞단이 부르는 차례와 넘기는 값이 약속에 맞는지 보고 어긋난 것을 표준 오류에 적는다.
//!   검증용이다. 그림은 같고 조금 느리며, GL 식으로 자원을 짓는 게임 코드는 멈춘다. 다른 값이면 받는 값을 담은 오류를 낸다.
//!
//! # 예제
//! 페이지 쿼리 값, 세이프 에어리어, 주된 손 읽기 (데스크탑은 환경 변수, 0, 페이지 없음)
//! ```rust
//! use vanilla::platform;
//!
//! let quality = platform::read_page_query_value("quality").unwrap_or_else(|| String::from("high"));
//! let safe_area_insets = platform::read_safe_area_insets();
//! let is_touch_first = platform::is_coarse_pointer();
//! println!("{} {:?} {}", quality, safe_area_insets, is_touch_first);
//! assert_eq!(safe_area_insets, [0.0, 0.0, 0.0, 0.0]);
//! assert_eq!(platform::read_client_native_size(), None);
//! assert!(!platform::is_text_field_focused());
//! ```
//==============================================================================
use crate::base::vector2::Vector2;
use crate::core::asset::AssetLoadHandle;
use crate::core::engine::{Engine, EngineRunner, MonitorMode, PageEvent, WindowMode};
use crate::core::graphic::Graphic;
use crate::core::graphicsdevice::gldevice::GlDevice;
use crate::core::graphicsdevice::shaderpack::record;
use crate::core::graphicsdevice::{GraphicsDevice, NullDevice};
use crate::platform::external::PlatformTouchPhase;
use crate::platform::nativeframe::{self, NativeFrame};
use glutin::config::{Config, ConfigTemplateBuilder, GlConfig};
use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, NotCurrentGlContext, PossiblyCurrentContext, Version as GlVersion};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow};
use raw_window_handle::HasWindowHandle;
use std::num::NonZeroU32;
use std::rc::Rc;
#[cfg(not(target_os = "windows"))]
use web_time::{Instant, SystemTime};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::window::CursorGrabMode;
use crate::core::inputmanager::{InputDevice, MouseButton as EngineMouseButton};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorIcon, CustomCursor};
use crate::core::pointercursor::CursorValue;
use std::cell::RefCell;
use std::collections::HashMap;
use winit::keyboard::PhysicalKey;
use winit::window::{Icon, Window, WindowAttributes, WindowId};

mod graphicsdevicerequest;
mod textinput;
#[cfg(target_os = "windows")]
mod windowsinputpane;
#[cfg(target_os = "windows")]
mod windowswindowplacement;
#[cfg(target_os = "windows")]
mod windowsplatform;
#[cfg(any(test, all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
mod linuxplatform;
#[cfg(any(test, all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
mod waylandframecallback;
pub use graphicsdevicerequest::{install_graphics_device, GraphicsDeviceRequest, NativeWindowHandle};
pub use textinput::{read_clipboard_text, read_clipboard_text_with_callback, read_optional_clipboard_text_with_callback, write_clipboard_text};
pub(crate) mod gamepadreader;
#[cfg(target_os = "macos")]
mod macexclusivefullscreen;
#[cfg(target_os = "macos")]
pub mod gamepadhaptics;
pub mod systemfont;
#[cfg(target_os = "macos")]
pub mod coretextglyph;
#[cfg(target_os = "windows")]
pub mod directwriteglyph;
pub mod emojipanel;

/// 엔진이 들고 있는 창 손잡이. (커서, 제목을 바꿀 때)
pub type PlatformWindow = Rc<Window>;

/// 휠 한 줄을 픽셀로 볼 때의 값. (브라우저 deltaMode 줄 단위 환산과 같은 자리)
const WHEEL_LINE_PIXEL_SIZE: f64 = 40.0;
/// 두 프레임 사이에 벽시계가 단조 시계보다 이만큼 넘게 더 흐르면 시스템이 잠들었다 깬 것으로 본다. (초, 맥과 리눅스)
#[cfg(not(target_os = "windows"))]
const SYSTEM_SLEEP_GAP_SECONDS: f64 = 2.0;

thread_local! {
	/// 만든 그림 커서. (열쇠는 그림 주소, 2 배 그림 주소, 핫스팟, 창 배율. 못 만든 것은 None 으로 두어 다시 읽지 않는다)
	static CUSTOM_CURSOR_TABLE: RefCell<HashMap<String, Option<CustomCursor>>> = RefCell::new(HashMap::new());
	/// 아직 만들지 않은 그림 커서. (set_cursor 가 넣고, 이벤트 루프가 프레임 뒤에 만들어 건다)
	static PENDING_CUSTOM_CURSOR: RefCell<Option<CursorValue>> = const { RefCell::new(None) };
	/// 포인터 잠금 상태. (set_pointer_locked 가 걸고, 이벤트 루프가 이동량을 세고 포커스를 잃으면 푼다)
	static POINTER_LOCK_STATE: RefCell<PointerLockState> = RefCell::new(PointerLockState::new());
	/// 투명 커서. (가운데로 되돌리는 잠금에서 커서를 숨길 때 쓴다. winit 윈도우는 커서를 숨긴 채 가두면 창 가운데 1 픽셀에 묶어 움직임을 잃는다)
	static TRANSPARENT_CURSOR: RefCell<Option<CustomCursor>> = const { RefCell::new(None) };
}

/// 가운데로 되돌리는 잠금에서 커서가 이만큼(창 크기의 백분율) 가장자리에 다가가면 가운데로 옮긴다. (크로미엄 render_widget_host_view_event_handler.cc 의 kMouseLockBorderPercentage)
const POINTER_LOCK_BORDER_PERCENTAGE: f64 = 15.0;

//==============================================================================
/// 포인터 잠금을 거는 길. (운영체제마다 데스크탑 크롬과 같은 이동량이 나오는 길을 고른다)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PointerLockMode {
	/// 잠기지 않음.
	Unlocked,
	/// 운영체제가 커서를 묶고 상대 이동량을 준다. (맥은 winit Locked 가 CGAssociateMouseAndMouseCursorPosition 으로 묶고 DeviceEvent::MouseMotion 이 NSEvent deltaX/deltaY, 웨이랜드는 잠금 포인터와 상대 포인터)
	Relative,
	/// 커서를 창 안에 가두고 가장자리에 다가가면 가운데로 되돌린다. (윈도우, X11. 크로미엄 aura 의 길이고 위치 차이로 이동량을 센다)
	Recenter,
}

//==============================================================================
/// 포인터 잠금 상태와 마우스 이동량 세기. (크로미엄과 같게: 이동량은 화면 좌표(논리 픽셀)를 정수로 자른 차이, blink mouse_event_manager.cc 의 UpdateMouseMovementXY)
//==============================================================================
struct PointerLockState {
	/// 게임이 잠금을 바라는지. (창이 숨었거나 포커스가 없어 못 걸면 창이 보일 때와 다음 누름이나 키 입력에서 다시 건다, 풀리면 false)
	is_requested: bool,
	/// 엔진이 창을 보였는지. (create_window 가 적는다, 찍기 모드의 숨긴 창은 false. 숨긴 창은 포커스를 쥐어도 잠그지 않는다)
	is_window_shown: bool,
	/// 지금 건 길.
	mode: PointerLockMode,
	/// 커서를 보이기로 한 값. (잠긴 동안 set_cursor_visible, set_cursor 가 바꾼 것을 적어 두고 풀 때 되돌린다)
	is_cursor_visible: bool,
	/// 마지막으로 받은 커서 모양. (가운데로 되돌리는 잠금이 투명 커서로 바꾼 것을 풀 때 되돌린다)
	last_cursor_value: Option<CursorValue>,
	/// 마지막 커서 위치. (창 안 논리 좌표, 창을 벗어나면 None)
	last_cursor_position: Option<(f64, f64)>,
	/// 가운데로 옮긴 자리. (그 자리로 오는 이동은 이동량에 넣지 않는다, 크로미엄 synthetic_move_position_)
	synthetic_move_position: Option<(f64, f64)>,
	/// 잠글 때 커서 자리. (가운데로 되돌리는 잠금을 풀 때 커서를 되돌린다, 크로미엄 pointer_lock_restore_position_)
	lock_start_position: Option<(f64, f64)>,
	/// 상대 이동량을 더해 가는 가상 위치. (크로미엄 맥이 잠긴 동안 화면 위치를 movement 만큼 늘려 가는 것과 같다, 논리 좌표)
	virtual_position: (f64, f64),
	/// 잠글 때 커서를 가운데로 옮겼으면 첫 상대 이동을 버린다. (옮긴 거리가 섞여 오므로, 크로미엄 맥 _suppressNextLockedMouseMoveForRecenter)
	is_next_relative_motion_suppressed: bool,
}

impl PointerLockState {
	//==============================================================================
	/// 생성. (잠기지 않고 커서는 보이며, 창은 아직 보이지 않았다)
	//==============================================================================
	fn new() -> PointerLockState {
		PointerLockState {
			is_requested: false,
			is_window_shown: false,
			mode: PointerLockMode::Unlocked,
			is_cursor_visible: true,
			last_cursor_value: None,
			last_cursor_position: None,
			synthetic_move_position: None,
			lock_start_position: None,
			virtual_position: (0.0, 0.0),
			is_next_relative_motion_suppressed: false,
		}
	}

	//==============================================================================
	/// 잠겨 있는지.
	//==============================================================================
	fn is_locked(&self) -> bool {
		self.mode != PointerLockMode::Unlocked
	}

	//==============================================================================
	/// 커서 이동(CursorMoved) 받기.
	///
	/// # 인자
	/// - `position`: 창 안 논리 좌표.
	/// - `window_size`: 창 안쪽 논리 크기.
	/// - `tolerance`: 가운데로 옮긴 자리와 같다고 볼 거리. (논리 픽셀, 배율이 소수면 2, 아니면 반올림해 같은 0.5. 크로미엄 MatchesSynthesizedMovePosition)
	///
	/// # 돌려줌
	/// (더할 이동량, 커서를 가운데로 옮겨야 하는지). 잠기지 않았으면 위치 차이, 가운데로 되돌리는 잠금이면 가운데로 옮긴 사건을 빼고 위치 차이, 상대 잠금이면 없음.
	//==============================================================================
	fn take_cursor_motion(&mut self, position: (f64, f64), window_size: (f64, f64), tolerance: f64) -> (Option<(f64, f64)>, bool) {
		match self.mode {
			PointerLockMode::Relative => {
				self.last_cursor_position = Some(position);
				(None, false)
			}
			PointerLockMode::Recenter => {
				if let Some(synthetic_move_position) = self.synthetic_move_position {
					if (position.0 - synthetic_move_position.0).abs() <= tolerance && (position.1 - synthetic_move_position.1).abs() <= tolerance {
						self.synthetic_move_position = None;
						self.last_cursor_position = Some(position);
						return (None, false);
					}
				}
				let movement = self.last_cursor_position.map(|last_cursor_position| compute_truncated_movement(last_cursor_position, position));
				self.last_cursor_position = Some(position);
				(movement, is_near_window_border(position, window_size))
			}
			PointerLockMode::Unlocked => {
				let movement = self.last_cursor_position.map(|last_cursor_position| compute_truncated_movement(last_cursor_position, position));
				self.last_cursor_position = Some(position);
				(movement, false)
			}
		}
	}

	//==============================================================================
	/// 상대 이동(DeviceEvent::MouseMotion) 받기. (상대 잠금일 때만 쓴다)
	///
	/// # 인자
	/// - `delta`: 운영체제가 준 이동량. (맥은 NSEvent deltaX/deltaY 로 논리 포인트)
	///
	/// # 돌려줌
	/// 더할 이동량. 상대 잠금이 아니거나 버릴 이동이면 None.
	//==============================================================================
	fn take_relative_motion(&mut self, delta: (f64, f64)) -> Option<(f64, f64)> {
		if self.mode != PointerLockMode::Relative {
			return None;
		}
		if self.is_next_relative_motion_suppressed {
			self.is_next_relative_motion_suppressed = false;
			return None;
		}
		let previous_position = self.virtual_position;
		self.virtual_position = (previous_position.0 + delta.0, previous_position.1 + delta.1);
		Some(compute_truncated_movement(previous_position, self.virtual_position))
	}
}

//==============================================================================
/// 포인터 잠금을 걸어도 되는지. (브라우저처럼 보이는 창이 포커스를 쥐었을 때만, 숨긴 문서가 잠글 수 없는 것과 같다)
/// - 숨긴 창(찍기 모드)은 포커스를 쥐어도 걸지 않는다. 보이지 않는 창이 진짜 마우스를 가두지 않게 한다.
///
/// # 인자
/// - `is_window_shown`: 엔진이 창을 보였는지. (찍기 모드의 숨긴 창은 false)
/// - `window_visibility`: 운영체제가 알려 준 창 보임. (winit Window::is_visible, 모르면 None 이고 그때는 엔진 값만 본다)
/// - `has_focus`: 창에 포커스가 있는지.
///
/// # 돌려줌
/// 걸어도 되면 true.
//==============================================================================
fn is_pointer_lock_allowed(is_window_shown: bool, window_visibility: Option<bool>, has_focus: bool) -> bool {
	is_window_shown && window_visibility != Some(false) && has_focus
}

//==============================================================================
/// 정수로 자른 두 위치의 차이. (크로미엄 blink 는 movementX 를 saturated_cast<int>(지금) - saturated_cast<int>(앞) 으로 셈한다)
//==============================================================================
fn compute_truncated_movement(previous_position: (f64, f64), position: (f64, f64)) -> (f64, f64) {
	(position.0.trunc() - previous_position.0.trunc(), position.1.trunc() - previous_position.1.trunc())
}

//==============================================================================
/// 커서가 창 가장자리 띠(크기의 15 퍼센트) 안에 있는지. (크로미엄 ShouldMoveToCenter)
//==============================================================================
fn is_near_window_border(position: (f64, f64), window_size: (f64, f64)) -> bool {
	let border_x = window_size.0 * POINTER_LOCK_BORDER_PERCENTAGE / 100.0;
	let border_y = window_size.1 * POINTER_LOCK_BORDER_PERCENTAGE / 100.0;
	position.0 < border_x || position.0 > window_size.0 - border_x || position.1 < border_y || position.1 > window_size.1 - border_y
}

//==============================================================================
/// 창 안쪽 논리 크기.
//==============================================================================
fn read_window_logical_size(window: &Window) -> (f64, f64) {
	let scale_factor = window.scale_factor();
	let physical_size = window.inner_size();
	(physical_size.width as f64 / scale_factor, physical_size.height as f64 / scale_factor)
}

//==============================================================================
/// 커서를 창 가운데로 옮기기. (크로미엄 MoveCursorToCenter: 가운데는 창 크기의 정수 가운데)
/// - 윈도우는 크로미엄처럼 옮긴 자리를 바로 마지막 위치로 삼고, 다른 운영체제는 그 자리로 오는 사건을 기다려 이동량에서 뺀다.
//==============================================================================
fn move_cursor_to_center(window: &Window) {
	let window_size = read_window_logical_size(window);
	let center_position = ((window_size.0 / 2.0).floor(), (window_size.1 / 2.0).floor());
	if window.set_cursor_position(LogicalPosition::new(center_position.0, center_position.1)).is_err() {
		return;
	}
	POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let mut pointer_lock_state = pointer_lock_state.borrow_mut();
		if cfg!(target_os = "windows") {
			pointer_lock_state.last_cursor_position = Some(center_position);
		}
		else {
			pointer_lock_state.synthetic_move_position = Some(center_position);
		}
	});
}

//==============================================================================
/// 포인터 잠그기. (창이 보이지 않거나 포커스가 없으면 걸지 않는다. 맥과 웨이랜드는 상대 잠금, 윈도우와 X11 은 가두고 가운데로 되돌리는 잠금)
///
/// # 돌려줌
/// 잠겼으면 true.
//==============================================================================
fn lock_pointer(window: &PlatformWindow) -> bool {
	let (is_locked, last_cursor_position, is_window_shown) = POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let pointer_lock_state = pointer_lock_state.borrow();
		(pointer_lock_state.is_locked(), pointer_lock_state.last_cursor_position, pointer_lock_state.is_window_shown)
	});
	if is_locked {
		return true;
	}
	// 브라우저처럼 보이는 창이 포커스를 쥐었을 때만 잠근다. (맥의 잠금은 화면 전체 커서를 묶어서, 숨긴 창이 잠그면 보이지 않는 창이 진짜 마우스를 가둔다)
	let window_visibility = window.is_visible();
	let has_focus = window.has_focus();
	if !is_pointer_lock_allowed(is_window_shown, window_visibility, has_focus) {
		return false;
	}
	let window_size = read_window_logical_size(window);
	let is_cursor_inside = last_cursor_position.is_some_and(|position| position.0 >= 0.0 && position.1 >= 0.0 && position.0 < window_size.0 && position.1 < window_size.1);

	// 운영체제가 커서를 묶는 상대 잠금. (윈도우는 winit Locked 가 날 마우스 이동량(가속 없음)만 줘서 크롬과 다르므로 쓰지 않는다)
	if !cfg!(target_os = "windows") {
		// 크로미엄 맥처럼 커서가 창 밖이면 먼저 가운데로 옮기고 첫 상대 이동을 버린다.
		let center_position = ((window_size.0 / 2.0).floor(), (window_size.1 / 2.0).floor());
		let is_warped = !is_cursor_inside && window.set_cursor_position(LogicalPosition::new(center_position.0, center_position.1)).is_ok();
		if window.set_cursor_grab(CursorGrabMode::Locked).is_ok() {
			window.set_cursor_visible(false);
			POINTER_LOCK_STATE.with(|pointer_lock_state| {
				let mut pointer_lock_state = pointer_lock_state.borrow_mut();
				pointer_lock_state.mode = PointerLockMode::Relative;
				pointer_lock_state.virtual_position = last_cursor_position.filter(|_| is_cursor_inside).unwrap_or(center_position);
				pointer_lock_state.is_next_relative_motion_suppressed = is_warped;
				pointer_lock_state.lock_start_position = None;
			});
			return true;
		}
	}

	// 가두고 가운데로 되돌리는 잠금. (투명 커서로 숨겨야 winit 윈도우가 창 안 전체에 가둔다, 투명 커서가 없으면 그냥 숨긴다)
	let transparent_cursor = TRANSPARENT_CURSOR.with(|transparent_cursor| transparent_cursor.borrow().clone());
	match transparent_cursor {
		Some(transparent_cursor) => {
			window.set_cursor(transparent_cursor);
			window.set_cursor_visible(true);
		}
		None => {
			window.set_cursor_visible(false);
		}
	}
	let _ = window.set_cursor_grab(CursorGrabMode::Confined);
	POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let mut pointer_lock_state = pointer_lock_state.borrow_mut();
		pointer_lock_state.mode = PointerLockMode::Recenter;
		pointer_lock_state.synthetic_move_position = None;
		pointer_lock_state.lock_start_position = last_cursor_position.filter(|_| is_cursor_inside);
	});
	if !is_cursor_inside || last_cursor_position.is_some_and(|position| is_near_window_border(position, window_size)) {
		move_cursor_to_center(window);
	}
	true
}

//==============================================================================
/// 포인터 풀기. (묶음을 풀고 커서 모양과 보이기를 잠그기 전으로 되돌린다, 가운데로 되돌리던 잠금은 커서를 잠근 자리로 옮긴다)
//==============================================================================
fn unlock_pointer(window: &PlatformWindow) {
	let (mode, lock_start_position, last_cursor_value, is_cursor_visible) = POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let mut pointer_lock_state = pointer_lock_state.borrow_mut();
		let mode = pointer_lock_state.mode;
		pointer_lock_state.mode = PointerLockMode::Unlocked;
		pointer_lock_state.synthetic_move_position = None;
		pointer_lock_state.is_next_relative_motion_suppressed = false;
		(mode, pointer_lock_state.lock_start_position.take(), pointer_lock_state.last_cursor_value.clone(), pointer_lock_state.is_cursor_visible)
	});
	if mode == PointerLockMode::Unlocked {
		return;
	}
	let _ = window.set_cursor_grab(CursorGrabMode::None);
	// 잠긴 동안 걸지 않은 커서 모양을 건다. (가운데로 되돌리던 잠금은 투명 커서를 걷어 낸다)
	match &last_cursor_value {
		Some(cursor_value) => {
			set_cursor(Some(window), cursor_value);
		}
		None => {
			if mode == PointerLockMode::Recenter {
				window.set_cursor(CursorIcon::Default);
			}
		}
	}
	if mode == PointerLockMode::Recenter {
		if let Some(lock_start_position) = lock_start_position {
			if window.set_cursor_position(LogicalPosition::new(lock_start_position.0, lock_start_position.1)).is_ok() {
				POINTER_LOCK_STATE.with(|pointer_lock_state| {
					pointer_lock_state.borrow_mut().last_cursor_position = Some(lock_start_position);
				});
			}
		}
	}
	window.set_cursor_visible(is_cursor_visible);
	POINTER_LOCK_STATE.with(|pointer_lock_state| {
		pointer_lock_state.borrow_mut().is_cursor_visible = is_cursor_visible;
	});
}

//==============================================================================
/// 포인터 잠금 설정. (원본 Engine.setPointerLocked, 창이 숨었거나 포커스가 없으면 바란 상태만 적고 창이 보일 때와 다음 누름이나 키 입력에서 다시 건다)
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `is_locked`: true 면 잠그고, false 면 푼다.
///
/// # 돌려줌
/// 부른 뒤 실제로 잠겨 있으면 true.
//==============================================================================
pub fn set_pointer_locked(platform_window: Option<&PlatformWindow>, is_locked: bool) -> bool {
	let window = match platform_window {
		Some(window) => {
			window
		}
		None => {
			return false;
		}
	};
	POINTER_LOCK_STATE.with(|pointer_lock_state| {
		pointer_lock_state.borrow_mut().is_requested = is_locked;
	});
	if is_locked {
		return lock_pointer(window);
	}
	unlock_pointer(window);
	false
}

//==============================================================================
/// 시작. (창을 닫거나 exit_application 을 부를 때까지 돌아오지 않는다)
///
/// # 인자
/// - `engine_runner`: 엔진 실행자. (Engine::run 이 엔진과 첫 씬으로 만들어 넘긴다)
///
/// # 돌려줌
/// 창이 닫히고 이벤트 루프가 끝나면 Ok. 이벤트 루프를 만들거나 돌리지 못했거나 창, GL 컨텍스트를 만들다 실패했으면 Err(까닭 글).
//==============================================================================
pub fn run(engine_runner: EngineRunner) -> Result<(), String> {
	let is_window_hidden = is_capture_window_hidden();
	// Engine::new 가 지어 둔 이벤트 루프와 숨긴 창이 있으면 그것을 쓴다. (이벤트 루프는 프로세스에 하나만 지을 수 있다)
	let (event_loop, prepared_window_state) = match PREPARED_DESKTOP.with(|prepared_desktop| prepared_desktop.borrow_mut().take()) {
		Some(prepared_desktop) => {
			let prepared_desktop = std::mem::ManuallyDrop::into_inner(prepared_desktop);
			(prepared_desktop.event_loop, prepared_desktop.window_state)
		}
		None => {
			(build_event_loop(is_window_hidden)?, None)
		}
	};
	event_loop.set_control_flow(ControlFlow::Poll);
	let mut desktop_application = DesktopApplication {
		engine_runner,
		window_state: None,
		prepared_window_state,
		native_frame: NativeFrame::new(),
		fatal_error: None,
		text_input_state: textinput::DesktopTextInputState::new(),
		is_suspended: false,
		is_occluded: false,
		is_minimized: false,
		is_frame_callback_occluded: false,
		is_page_hidden: false,
		is_window_hidden,
		virtual_keyboard_inset: 0.0,
		applied_screen_size: [0, 0],
		#[cfg(target_os = "windows")]
		virtual_keyboard_controller: None,
		#[cfg(target_os = "windows")]
		touch_started_position: None,
		#[cfg(not(target_os = "windows"))]
		last_frame_clock: None,
	};
	event_loop.run_app(&mut desktop_application).map_err(|error| format!("이벤트 루프 실행 실패: {}", error))?;
	match desktop_application.fatal_error.take() {
		Some(fatal_error) => {
			Err(fatal_error)
		}
		None => {
			Ok(())
		}
	}
}

//==============================================================================
/// 이벤트 루프 짓기. (찍기 모드에서 숨긴 창이면 맥은 독 아이콘과 포커스를 가져가지 않는다)
//==============================================================================
fn build_event_loop(is_window_hidden: bool) -> Result<EventLoop<()>, String> {
	let mut event_loop_builder = EventLoop::builder();
	#[cfg(target_os = "macos")]
	if is_window_hidden {
		use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
		event_loop_builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
	}
	#[cfg(not(target_os = "macos"))]
	let _ = is_window_hidden;
	event_loop_builder.build().map_err(|error| format!("이벤트 루프 생성 실패: {}", error))
}

//==============================================================================
/// Engine::new 가 지어 run 에 넘기는 것. (주 스레드의 이벤트 루프와 숨긴 창, GL 컨텍스트)
//==============================================================================
struct PreparedDesktop {
	event_loop: EventLoop<()>,
	window_state: Option<WindowState>,
}

thread_local! {
	/// Engine::new 가 지은 이벤트 루프와 창. (run 이 꺼낸다. winit 이벤트 루프는 프로세스에 하나라 엔진을 버려도 남겨 다음 엔진이 쓴다)
	/// - run 없이 끝나는 프로세스(문서 예제 같은)에서 스레드 지역 값을 버릴 때 winit 과 AppKit 정리가 이미 버린 값을 만져 멈추므로 버리지 않는다. (ManuallyDrop, 프로세스가 끝나며 운영체제가 거둔다)
	static PREPARED_DESKTOP: RefCell<Option<std::mem::ManuallyDrop<PreparedDesktop>>> = const { RefCell::new(None) };
}

//==============================================================================
/// 엔진을 만들 때 그래픽 짓기. (원본 Engine 생성자의 Graphic, Engine::new 가 부른다)
/// - 주 스레드에서만 짓는다. 이벤트 루프를 짓고, 그 루프로 창을 숨긴 채 만들어 GL 컨텍스트와 Graphic 을 짓는다. run 은 같은 창을 보이고 그대로 그린다.
///   (창 없는 컨텍스트를 따로 짓고 넘기는 길보다 네 갈래가 같다: 윈도우 WGL 은 확장을 읽으려면 창이 있어야 하고, 리눅스 EGL 은 winit 연결과 같은 디스플레이여야 창에 붙는다)
/// - 주 스레드가 아니거나(단위 시험은 이름 붙은 스레드에서 돈다) 이벤트 루프나 GL 을 지을 수 없으면(화면 없는 CI) None 이고, run 이 지금처럼 창을 열 때 짓는다.
///
/// # 인자
/// - `engine`: 갓 만든 엔진. (설정과 애셋 자리를 읽고, 창 손잡이를 넣는다)
///
/// # 돌려줌
/// 지은 그래픽. (못 지으면 None)
//==============================================================================
pub(crate) fn prepare_graphic(engine: &Engine) -> Option<Graphic> {
	if std::thread::current().name() != Some("main") {
		return None;
	}
	let is_window_hidden = is_capture_window_hidden();
	PREPARED_DESKTOP.with(|prepared_desktop| {
		let mut prepared_desktop = prepared_desktop.borrow_mut();
		if prepared_desktop.is_none() {
			let event_loop = build_event_loop(is_window_hidden).ok()?;
			*prepared_desktop = Some(std::mem::ManuallyDrop::new(PreparedDesktop {
				event_loop,
				window_state: None,
			}));
		}
		let prepared_desktop = prepared_desktop.as_mut()?;
		match &prepared_desktop.window_state {
			// 앞서 버린 엔진이 지은 창이 남았으면 그 컨텍스트에 그래픽만 새로 짓는다.
			Some(window_state) => {
				let graphic = create_graphic(&window_state.output, &window_state.window, engine).ok()?;
				*engine.platform_window.borrow_mut() = Some(window_state.window.clone());
				Some(graphic)
			}
			None => {
				let (window_state, graphic) = create_window_state(WindowEventLoop::EventLoop(&prepared_desktop.event_loop), engine, false).ok()?;
				*engine.platform_window.borrow_mut() = Some(window_state.window.clone());
				prepared_desktop.window_state = Some(window_state);
				Some(graphic)
			}
		}
	})
}

//==============================================================================
/// 창을 지을 이벤트 루프. (Engine::new 의 돌기 전 루프, run 안의 ActiveEventLoop)
//==============================================================================
enum WindowEventLoop<'a> {
	EventLoop(&'a EventLoop<()>),
	ActiveEventLoop(&'a ActiveEventLoop),
}

//==============================================================================
/// 처음 창 안쪽 크기 만들기. (설정의 window_size 가 있으면 그것을, 없으면 기준 해상도를 논리 크기로)
///
/// # 인자
/// - `window_size`: 설정의 처음 창 크기. (0 이면 없음)
/// - `is_window_size_physical`: window_size 를 물리 픽셀로 읽을지.
/// - `reference_resolution_size`: 기준 해상도. (늘 논리 크기)
///
/// # 돌려줌
/// winit 창 안쪽 크기. (물리 픽셀이면 반올림한 정수)
//==============================================================================
fn create_window_inner_size(window_size: Vector2, is_window_size_physical: bool, reference_resolution_size: Vector2) -> winit::dpi::Size {
	if window_size.x > 0.0 && window_size.y > 0.0 {
		if is_window_size_physical {
			return winit::dpi::PhysicalSize::new(window_size.x.round() as u32, window_size.y.round() as u32).into();
		}
		return LogicalSize::new(window_size.x, window_size.y).into();
	}
	LogicalSize::new(reference_resolution_size.x, reference_resolution_size.y).into()
}

//==============================================================================
/// 창과 화면을 내는 길, 그래픽 짓기. (Engine::new 는 숨긴 채, run 은 찍기 모드가 아니면 보이게)
//==============================================================================
fn create_window_state(window_event_loop: WindowEventLoop<'_>, engine: &Engine, is_visible: bool) -> Result<(WindowState, Graphic), String> {
	let device_choice = choose_device()?;
	let engine_configuration = engine.get_engine_configuration();
	let window_inner_size = create_window_inner_size(engine_configuration.window_size, engine_configuration.is_window_size_physical, engine_configuration.reference_resolution_size);
	let mut window_attributes = Window::default_attributes()
		.with_title(engine_configuration.title.clone())
		.with_inner_size(window_inner_size)
		.with_resizable(engine_configuration.is_resizable)
		.with_visible(is_visible)
		.with_active(is_visible);
	// 검증용: VANILLA_WINDOW_POSITION=x,y 면 창을 그 자리(물리 픽셀)에 띄운다. (화면 밖에 두고 잴 때)
	if let Ok(window_position_text) = std::env::var("VANILLA_WINDOW_POSITION") {
		let position_list: Vec<i32> = window_position_text.split(',').filter_map(|part| part.trim().parse::<i32>().ok()).collect();
		if position_list.len() == 2 {
			window_attributes = window_attributes.with_position(winit::dpi::PhysicalPosition::new(position_list[0], position_list[1]));
		}
	}
	if !engine_configuration.window_icon_path.is_empty() {
		let window_icon_path = engine.resolve_asset_path(&engine_configuration.window_icon_path);
		match load_window_icon(&window_icon_path) {
			Ok(window_icon) => {
				window_attributes = window_attributes.with_window_icon(Some(window_icon));
			}
			Err(error) => {
				eprintln!("Engine: {}", error);
			}
		}
	}

	if matches!(device_choice, DeviceChoice::Null | DeviceChoice::Installed) {
		match create_device_window_state(&window_event_loop, window_attributes.clone(), engine, is_visible) {
			Err(error) if device_choice == DeviceChoice::Installed => {
				// 그 기계에서도 게임이 돌게 물러선다. (장치 없이 연 창은 버렸고, OpenGL 은 제 설정을 고른 창을 새로 연다)
				eprintln!("Engine: 끼운 그래픽 장치로 시작하지 못해 OpenGL 로 그립니다. {}", error);
				graphicsdevicerequest::forget_graphics_device_factory();
			}
			result => {
				return result;
			}
		}
	}

	// 깊이 24 / 스텐실 8 비트 설정. (원본 WebGL 컨텍스트의 기본 depth: true, 깊이는 3D 가 쓴다)
	// - 창은 처음 품질 항목 screen_msaa_sample_count 표본으로 짓는다. (원본 antialias 캔버스, 크롬은 min(4, GL_MAX_SAMPLES) 표본으로 칠한다)
	//   화면 MSAA 길이 Engine 이면 실행 중 바꾼 표본 수가 창과 다를 때만 엔진 화면 판이 맡고, 같으면 창에 바로 그린다. (Canvas(기본)면 창 그대로, 바꾼 값은 다음 실행부터)
	//   (맥 GL 은 같은 4 표본이어도 창과 멀티샘플 렌더버퍼의 가장자리 화소가 달라, 원본처럼 창을 멀티샘플 없이 지으면 기본 화면이 바뀐다)
	//   멀티샘플을 묻지 않으면 맥 CGL 은 멀티샘플 없는 설정 하나만 주어 도형 가장자리가 계단이 된다. 그래서 먼저 그 수를 묻고,
	//   그만한 설정이 없으면 묻지 않고 다시 골라 그 수에 가까운 것을 쓴다. (크롬도 기기 최대가 4 보다 작으면 그 수로 칠한다)
	// - 표본 수가 2 보다 작으면(엔진 설정 antialias 를 끈 것 포함) 멀티샘플을 묻지 않고 표본이 가장 적은 설정을 고른다.
	let window_sample_count = nativeframe::read_screen_sample_count(engine);
	let is_antialias = window_sample_count >= 2;
	let config_template_builder = ConfigTemplateBuilder::new().with_alpha_size(8).with_depth_size(24).with_stencil_size(8);
	let build_display = |window_attributes: WindowAttributes, config_template_builder: ConfigTemplateBuilder| {
		let display_builder = DisplayBuilder::new().with_window_attributes(Some(window_attributes));
		let picker = |configs: Box<dyn Iterator<Item = Config> + '_>| pick_config(configs, window_sample_count);
		match window_event_loop {
			WindowEventLoop::EventLoop(event_loop) => {
				display_builder.build(event_loop, config_template_builder, picker)
			}
			WindowEventLoop::ActiveEventLoop(event_loop) => {
				display_builder.build(event_loop, config_template_builder, picker)
			}
		}
	};
	let multisampled_built = if is_antialias {
		build_display(window_attributes.clone(), config_template_builder.clone().with_multisampling(window_sample_count)).ok()
	}
	else {
		None
	};
	let (window, gl_config) = match multisampled_built {
		Some(built) => {
			built
		}
		None => {
			build_display(window_attributes, config_template_builder).map_err(|error| format!("GL 설정 고르기 실패: {}", error))?
		}
	};
	let window = window.ok_or_else(|| String::from("창 생성 실패"))?;

	let raw_window_handle = window.window_handle().ok().map(|window_handle| window_handle.as_raw());
	let gl_display = gl_config.display();
	let context_attributes = ContextAttributesBuilder::new()
		.with_context_api(ContextApi::OpenGl(Some(GlVersion::new(3, 3))))
		.with_profile(GlProfile::Core)
		.build(raw_window_handle);
	let not_current_context = unsafe {
		gl_display.create_context(&gl_config, &context_attributes)
	}.map_err(|error| format!("GL 3.3 코어 컨텍스트 생성 실패: {}", error))?;
	let surface_attributes = window.build_surface_attributes(SurfaceAttributesBuilder::<WindowSurface>::new()).map_err(|error| format!("서피스 속성 실패: {}", error))?;
	let surface = unsafe {
		gl_display.create_window_surface(&gl_config, &surface_attributes)
	}.map_err(|error| format!("서피스 생성 실패: {}", error))?;
	let context = not_current_context.make_current(&surface).map_err(|error| format!("컨텍스트 활성화 실패: {}", error))?;

	// 웨이랜드는 EGL 스왑 간격을 0 으로 두고 수직 동기를 프레임 콜백 맞추개가 맡는다. (메사가 가려진 창에서 스왑 안에 멈추지 않게)
	#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
	let wayland_frame_pacer = waylandframecallback::WaylandFramePacer::new(&window);
	#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
	let is_vertical_sync_paced = wayland_frame_pacer.is_some();
	#[cfg(not(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
	let is_vertical_sync_paced = false;
	let use_vertical_sync = engine_configuration.use_vertical_sync && !is_vertical_sync_paced;
	let swap_interval = if use_vertical_sync {
		SwapInterval::Wait(NonZeroU32::new(1).expect("one"))
	}
	else {
		SwapInterval::DontWait
	};
	if let Err(error) = surface.set_swap_interval(&context, swap_interval) {
		eprintln!("Engine: 수직 동기 설정 실패: {}", error);
	}
	let output = WindowOutput::OpenGl { surface, context };
	let graphic = create_graphic(&output, &window, engine)?;
	let window_state = WindowState {
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		wayland_frame_pacer,
		window: Rc::new(window),
		output,
	};
	Ok((window_state, graphic))
}

//==============================================================================
/// 끼운 장치가 화면을 내는 창과 그래픽 짓기. (GL 설정을 고르지 않는 창이다)
/// - 장치를 짓지 못하면 창을 버리므로, 다 지은 뒤에 보인다.
//==============================================================================
fn create_device_window_state(window_event_loop: &WindowEventLoop<'_>, window_attributes: WindowAttributes, engine: &Engine, is_visible: bool) -> Result<(WindowState, Graphic), String> {
	let window_attributes = window_attributes.with_visible(false);
	let window = match window_event_loop {
		#[allow(deprecated)] // 돌기 전의 루프에서 창을 짓는 길은 이것뿐이다. (glutin-winit 도 같은 것을 부른다)
		WindowEventLoop::EventLoop(event_loop) => {
			event_loop.create_window(window_attributes)
		}
		WindowEventLoop::ActiveEventLoop(event_loop) => {
			event_loop.create_window(window_attributes)
		}
	}.map_err(|error| format!("창 생성 실패: {}", error))?;
	let output = WindowOutput::Device { sample_count: u32::from(nativeframe::read_screen_sample_count(engine)) };
	let graphic = create_graphic(&output, &window, engine)?;
	if is_visible {
		window.set_visible(true);
		window.focus_window();
	}
	let window_state = WindowState {
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		wayland_frame_pacer: waylandframecallback::WaylandFramePacer::new(&window),
		window: Rc::new(window),
		output,
	};
	Ok((window_state, graphic))
}

//==============================================================================
/// 고를 수 있는 그래픽 장치.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceChoice {
	/// OpenGL 을 바로 부른다.
	OpenGl,
	/// OpenGL 장치를 끼운 장치로 넣는다.
	ExplicitOpenGl,
	/// 그리지 않는 빈 장치. (GL 컨텍스트를 짓지 않는다)
	Null,
	/// install_graphics_device 로 맡긴 함수가 짓는 장치. (GL 컨텍스트를 짓지 않는다)
	Installed,
}

//==============================================================================
/// 이 실행의 그래픽 장치. (환경 변수가 먼저이고, 없으면 맡긴 함수가 있을 때 그 장치, 없으면 OpenGL)
//==============================================================================
fn choose_device() -> Result<DeviceChoice, String> {
	let device_choice = read_device_choice(std::env::var("VANILLA_GRAPHICS_DEVICE").ok().as_deref(), graphicsdevicerequest::has_graphics_device_factory())?;
	Ok(read_recorded_choice(device_choice, record::is_recording()))
}

//==============================================================================
/// 그래픽 장치 고르기. (환경 변수 VANILLA_GRAPHICS_DEVICE 의 값)
///
/// # 인자
/// - `device_name`: 환경 변수의 값. (없으면 None)
/// - `is_installed`: install_graphics_device 로 맡긴 함수가 있는지. (환경 변수가 이긴다)
///
/// # 돌려줌
/// 장치. 모르는 값이면 받는 값을 담은 까닭.
//==============================================================================
fn read_device_choice(device_name: Option<&str>, is_installed: bool) -> Result<DeviceChoice, String> {
	match device_name {
		None | Some("") if is_installed => {
			Ok(DeviceChoice::Installed)
		}
		None | Some("" | "opengl") => {
			Ok(DeviceChoice::OpenGl)
		}
		Some("opengl-explicit") => {
			Ok(DeviceChoice::ExplicitOpenGl)
		}
		Some("null") => {
			Ok(DeviceChoice::Null)
		}
		Some(device_name) => {
			Err(format!("VANILLA_GRAPHICS_DEVICE 의 값 '{}' 을 모릅니다. 받는 값은 opengl, opengl-explicit, null 입니다.", device_name))
		}
	}
}

//==============================================================================
/// 셰이더를 적으며 돌 때의 그래픽 장치. (OpenGL 을 바로 부르는 길은 파이프라인을 몰라, 같은 GL 의 장치를 끼워 돈다)
///
/// # 인자
/// - `device_choice`: 고른 장치.
/// - `is_recording`: 적기를 켰는지. (환경 변수 VANILLA_SHADER_RECORD_PATH)
//==============================================================================
fn read_recorded_choice(device_choice: DeviceChoice, is_recording: bool) -> DeviceChoice {
	if is_recording && device_choice == DeviceChoice::OpenGl { DeviceChoice::ExplicitOpenGl } else { device_choice }
}

//==============================================================================
/// 창에 그래픽 짓기. (GL 3.3 코어가 아니거나, 끼울 장치를 짓지 못하거나, VANILLA_GRAPHICS_DEVICE 의 값을 모르면 실패)
///
/// # 인자
/// - `output`: 창에 화면을 내는 길. (OpenGL 이면 그 컨텍스트가 지금 컨텍스트여야 한다)
/// - `window`: 창.
/// - `engine`: 엔진. (설정을 읽는다)
//==============================================================================
fn create_graphic(output: &WindowOutput, window: &Window, engine: &Engine) -> Result<Graphic, String> {
	let screen_size = window.inner_size();
	let screen_size = [screen_size.width, screen_size.height];
	let preserve_drawing_buffer = engine.get_engine_configuration().preserve_drawing_buffer;
	let color_space = engine.get_color_space();
	match output {
		WindowOutput::OpenGl { context, .. } => {
			let is_explicit = choose_device()? == DeviceChoice::ExplicitOpenGl;
			nativeframe::create_graphic(load_opengl(context), is_explicit.then_some(screen_size), preserve_drawing_buffer, color_space)
		}
		WindowOutput::Device { .. } => {
			nativeframe::create_device_graphic(create_device(output, window, engine)?, screen_size, preserve_drawing_buffer, color_space)
		}
	}
}

//==============================================================================
/// 지금 GL 컨텍스트의 함수 싣기.
//==============================================================================
fn load_opengl(context: &PossiblyCurrentContext) -> glow::Context {
	let gl_display = context.display();
	unsafe {
		glow::Context::from_loader_function_cstr(|symbol_name| gl_display.get_proc_address(symbol_name) as *const _)
	}
}

//==============================================================================
/// 창에 끼울 장치 짓기. (처음과, 잃은 장치를 되살릴 때)
///
/// # 인자
/// - `output`: 창에 화면을 내는 길. (OpenGL 이면 같은 컨텍스트로 OpenGL 장치를 짓는다)
/// - `window`: 창.
/// - `engine`: 엔진. (설정을 읽는다)
//==============================================================================
fn create_device(output: &WindowOutput, window: &Window, engine: &Engine) -> Result<Box<dyn GraphicsDevice>, String> {
	match output {
		WindowOutput::OpenGl { context, .. } => {
			Ok(Box::new(GlDevice::new(load_opengl(context))))
		}
		WindowOutput::Device { sample_count } => {
			if choose_device()? == DeviceChoice::Null {
				return Ok(Box::new(NullDevice::new(*sample_count)));
			}
			let use_vertical_sync = engine.get_engine_configuration().use_vertical_sync;
			graphicsdevicerequest::create_requested_device(window, use_vertical_sync, *sample_count, engine.get_color_space())
		}
	}
}

//==============================================================================
/// 커서 보이기 설정.
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `is_visible`: 보이려면 true.
//==============================================================================
pub fn set_cursor_visible(platform_window: Option<&PlatformWindow>, is_visible: bool) {
	// 포인터가 잠긴 동안은 숨긴 채 두고, 바란 값만 적어 풀 때 되돌린다.
	let is_pointer_locked = POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let mut pointer_lock_state = pointer_lock_state.borrow_mut();
		pointer_lock_state.is_cursor_visible = is_visible;
		pointer_lock_state.is_locked()
	});
	if is_pointer_locked {
		return;
	}
	if let Some(window) = platform_window {
		window.set_cursor_visible(is_visible);
	}
}

//==============================================================================
/// 커서 모양 설정. (CSS 커서 이름을 winit 커서 아이콘으로, none 이면 감춤, 모르는 이름은 기본 화살표)
/// - 그림 커서는 만들어 둔 것이 있으면 그것을 건다. 아직 없으면 이벤트 루프가 만들도록 부탁해 두고 그동안은 함께 준 CSS 커서를 쓴다.
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `cursor_value`: 커서 값. (image_url 이 있으면 그림 커서, 아니면 fallback_name 의 CSS 커서 이름)
//==============================================================================
pub fn set_cursor(platform_window: Option<&PlatformWindow>, cursor_value: &CursorValue) {
	let window = match platform_window {
		Some(window) => {
			window
		}
		None => {
			return;
		}
	};
	// 포인터가 잠긴 동안은 숨긴 채 두고, 받은 모양만 적어 풀 때 되돌린다.
	let is_pointer_locked = POINTER_LOCK_STATE.with(|pointer_lock_state| {
		let mut pointer_lock_state = pointer_lock_state.borrow_mut();
		pointer_lock_state.last_cursor_value = Some(cursor_value.clone());
		pointer_lock_state.is_cursor_visible = cursor_value.fallback_name != "none" || !cursor_value.image_url.is_empty();
		pointer_lock_state.is_locked()
	});
	if is_pointer_locked {
		return;
	}
	if !cursor_value.image_url.is_empty() {
		let custom_cursor_key = create_custom_cursor_key(cursor_value, window.scale_factor());
		let custom_cursor = CUSTOM_CURSOR_TABLE.with(|custom_cursor_table| custom_cursor_table.borrow().get(&custom_cursor_key).cloned());
		match custom_cursor {
			Some(Some(custom_cursor)) => {
				window.set_cursor_visible(true);
				window.set_cursor(custom_cursor);
				return;
			}
			Some(None) => {
			}
			None => {
				PENDING_CUSTOM_CURSOR.with(|pending_custom_cursor| {
					*pending_custom_cursor.borrow_mut() = Some(cursor_value.clone());
				});
			}
		}
	}
	else {
		PENDING_CUSTOM_CURSOR.with(|pending_custom_cursor| {
			*pending_custom_cursor.borrow_mut() = None;
		});
	}
	let cursor_name = cursor_value.fallback_name.as_str();
	if cursor_name == "none" {
		window.set_cursor_visible(false);
		return;
	}
	window.set_cursor_visible(true);
	let cursor_icon = match cursor_name {
		"pointer" => {
			CursorIcon::Pointer
		}
		"crosshair" => {
			CursorIcon::Crosshair
		}
		"not-allowed" => {
			CursorIcon::NotAllowed
		}
		"grab" => {
			CursorIcon::Grab
		}
		"grabbing" => {
			CursorIcon::Grabbing
		}
		"text" => {
			CursorIcon::Text
		}
		"move" => {
			CursorIcon::Move
		}
		"help" => {
			CursorIcon::Help
		}
		"wait" => {
			CursorIcon::Wait
		}
		"progress" => {
			CursorIcon::Progress
		}
		"col-resize" => {
			CursorIcon::ColResize
		}
		"row-resize" => {
			CursorIcon::RowResize
		}
		_ => {
			CursorIcon::Default
		}
	};
	window.set_cursor(cursor_icon);
}

//==============================================================================
/// 주된 손이 손가락인지. (윈도우는 크로미엄처럼 태블릿 모드나 마우스 없는 터치 기기면 참, 리눅스는 크로미엄처럼 마우스, 터치패드 없이 터치스크린만 있으면 참, 맥은 마우스가 주된 손으로 본다)
///
/// # 돌려줌
/// 주된 손이 손가락이면 true. (맥은 늘 false)
//==============================================================================
pub fn is_coarse_pointer() -> bool {
	#[cfg(target_os = "windows")]
	{
		windowsplatform::is_coarse_pointer()
	}
	#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
	{
		linuxplatform::is_coarse_pointer()
	}
	#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))))]
	{
		false
	}
}

//==============================================================================
/// 문서의 초점이 글자 입력칸에 있는지. (데스크탑에는 문서가 없어 늘 false, 엔진 입력 필드는 입력 매니저가 따로 본다)
///
/// # 돌려줌
/// 늘 false.
//==============================================================================
pub fn is_text_field_focused() -> bool {
	false
}

//==============================================================================
/// 페이지 주소의 쿼리 값. (데스크탑에는 주소가 없어 환경 변수 VANILLA_ 뒤에 이름을 대문자 뱀꼴로 붙인 것을 읽는다, 없으면 None)
/// - safeArea → VANILLA_SAFE_AREA, quality → VANILLA_QUALITY
///
/// # 인자
/// - `name`: 쿼리 이름. (낙타꼴, safeArea 같은)
///
/// # 돌려줌
/// 그 환경 변수의 값. 없거나 유니코드가 아니면 None.
//==============================================================================
pub fn read_page_query_value(name: &str) -> Option<String> {
	nativeframe::read_query_variable(name)
}

//==============================================================================
/// 화면(client) 좌표에서 캔버스의 왼쪽 위. (데스크탑은 창의 논리 좌표가 client 좌표다, 캔버스 비 상한으로 가운데에 둘 때만 0 이 아니다)
///
/// # 돌려줌
/// 창 안에서 캔버스의 왼쪽 위 자리. (논리 픽셀, 처음은 0, 0)
//==============================================================================
pub fn read_canvas_client_position() -> Vector2 {
	nativeframe::read_canvas_client_position()
}

//==============================================================================
/// 검증용 화면 저장. (파일로 쓴다)
///
/// # 인자
/// - `output_path`: 쓸 파일 경로. (VANILLA_CAPTURE_PATH, 있으면 덮어쓴다)
/// - `png_bytes`: PNG 파일 바이트.
///
/// # 돌려줌
/// 썼으면 Ok. 파일을 쓰지 못했으면 Err(입출력 오류 글).
//==============================================================================
pub fn save_capture_file(output_path: &str, png_bytes: &[u8]) -> Result<(), String> {
	std::fs::write(output_path, png_bytes).map_err(|error| error.to_string())
}

//==============================================================================
/// 페이지 전체 크기. (원본 window.innerWidth, innerHeight, 데스크탑에는 페이지가 없어 None 이고 ViewManager 가 창 안쪽 크기를 쓴다)
///
/// # 돌려줌
/// 늘 None.
//==============================================================================
pub fn read_client_native_size() -> Option<Vector2> {
	None
}

//==============================================================================
/// 화면 키보드가 가린 창 아래. (논리 좌표, visualViewport 아래 인셋)
/// - 윈도우는 크롬처럼 터치 키보드(InputPane)가 가린 영역의 세로다. (desktop/windowsinputpane.rs)
/// - 맥과 리눅스는 0 이다. 크롬 맥은 화면 키보드를 띄우지 않고 보이는 뷰포트가 늘 창 크기다. (render_widget_host_view_base.cc GetVisibleViewportSize)
///   크롬 리눅스 웨이랜드는 text-input 으로 입력판을 띄우기만 하고 그 영역을 받지 않아 뷰포트를 줄이지 않는다. (wayland_input_method_context.cc OnInputPanelState)
///   엔진도 winit 의 IME 켜기(웨이랜드 text-input-v3 enable)로 같은 신호를 낸다.
//==============================================================================
fn read_virtual_keyboard_inset() -> f64 {
	#[cfg(target_os = "windows")]
	{
		windowsinputpane::read_occluded_height()
	}
	#[cfg(not(target_os = "windows"))]
	{
		0.0
	}
}

//==============================================================================
/// CSS env(safe-area-inset-*) 세이프 에어리어 인셋. (데스크탑은 0)
/// - 크롬 데스크탑도 0 이다. 0 이 아닌 인셋은 WebContentsImpl::SetDisplayCutoutSafeArea 로만 들어오는데, 이 함수는 #if BUILDFLAG(IS_ANDROID) 안에 있고
///   안드로이드(web_contents_android.cc)만 부른다. 그 밖에는 블링크 기본값 "0px" 이다. (style_environment_variables.cc, 노치가 있는 맥북의 전체 화면도 같다)
///
/// # 돌려줌
/// 늘 [0, 0, 0, 0]. (웹과 같은 차례 위, 오른쪽, 아래, 왼쪽)
//==============================================================================
pub fn read_safe_area_insets() -> [f64; 4] {
	[0.0, 0.0, 0.0, 0.0]
}

//==============================================================================
/// 힙 사용량. (바이트, (쓰는 중, 잡아 둔 것), 못 읽으면 None. 개발자 도구의 메모리 칸, 원본 performance.memory 의 usedJSHeapSize, totalJSHeapSize 자리)
/// - 데스크탑에는 자바스크립트 힙이 없어 러스트가 쓰는 시스템 할당자의 힙을 읽는다. (러스트 System 할당자는 맥과 리눅스는 malloc, 윈도우는 프로세스 힙의 HeapAlloc)
/// - 맥: malloc_zone_statistics(모든 영역)의 size_in_use, size_allocated.
/// - 윈도우: 프로세스 힙의 HeapSummary 의 cbAllocated, cbCommitted.
/// - 리눅스(glibc): mallinfo2 의 uordblks + hblkhd(쓰는 중, mmap 으로 잡은 큰 덩어리 포함), arena + hblkhd(잡아 둔 것). glibc 2.33 부터라 실행할 때 찾고, 없으면 None.
/// - 그 밖의 OS 는 None 이다.
///
/// # 돌려줌
/// (쓰는 중인 바이트, 잡아 둔 바이트). 윈도우에서 HeapSummary 가 실패했거나, 리눅스에 mallinfo2 가 없거나, 그 밖의 OS 면 None.
///
/// # 예제
/// 힙 사용량을 메가바이트로 찍기
/// ```rust
/// use vanilla::platform::desktop::read_heap_usage;
///
/// if let Some((used_bytes, reserved_bytes)) = read_heap_usage() {
/// 	assert!(used_bytes > 0.0);
/// 	println!("{:.1} / {:.1} MB", used_bytes / 1048576.0, reserved_bytes / 1048576.0);
/// }
/// ```
//==============================================================================
pub fn read_heap_usage() -> Option<(f64, f64)> {
	#[cfg(target_os = "macos")]
	{
		#[repr(C)]
		struct MallocStatistics {
			blocks_in_use: std::os::raw::c_uint,
			size_in_use: usize,
			max_size_in_use: usize,
			size_allocated: usize,
		}
		extern "C" {
			fn malloc_zone_statistics(zone: *mut std::ffi::c_void, statistics: *mut MallocStatistics);
		}
		let mut statistics = MallocStatistics {
			blocks_in_use: 0,
			size_in_use: 0,
			max_size_in_use: 0,
			size_allocated: 0,
		};
		unsafe {
			malloc_zone_statistics(std::ptr::null_mut(), &mut statistics);
		}
		Some((statistics.size_in_use as f64, statistics.size_allocated as f64))
	}
	#[cfg(target_os = "windows")]
	{
		use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapSummary, HEAP_SUMMARY};
		let mut heap_summary = HEAP_SUMMARY {
			cb: std::mem::size_of::<HEAP_SUMMARY>() as u32,
			cbAllocated: 0,
			cbCommitted: 0,
			cbReserved: 0,
			cbMaxReserve: 0,
		};
		let is_read = unsafe {
			HeapSummary(GetProcessHeap(), 0, &mut heap_summary)
		};
		if is_read == 0 {
			return None;
		}
		Some((heap_summary.cbAllocated as f64, heap_summary.cbCommitted as f64))
	}
	#[cfg(all(target_os = "linux", target_env = "gnu"))]
	{
		#[repr(C)]
		struct MallocInformation {
			arena: usize,
			ordblks: usize,
			smblks: usize,
			hblks: usize,
			hblkhd: usize,
			usmblks: usize,
			fsmblks: usize,
			uordblks: usize,
			fordblks: usize,
			keepcost: usize,
		}
		extern "C" {
			fn dlsym(handle: *mut std::ffi::c_void, symbol: *const std::os::raw::c_char) -> *mut std::ffi::c_void;
		}
		// RTLD_DEFAULT 는 glibc 에서 널이다.
		let mallinfo2_pointer = unsafe {
			dlsym(std::ptr::null_mut(), c"mallinfo2".as_ptr())
		};
		if mallinfo2_pointer.is_null() {
			return None;
		}
		let mallinfo2: extern "C" fn() -> MallocInformation = unsafe {
			std::mem::transmute(mallinfo2_pointer)
		};
		let malloc_information = mallinfo2();
		Some(((malloc_information.uordblks + malloc_information.hblkhd) as f64, (malloc_information.arena + malloc_information.hblkhd) as f64))
	}
	#[cfg(not(any(target_os = "macos", target_os = "windows", all(target_os = "linux", target_env = "gnu"))))]
	{
		None
	}
}

//==============================================================================
/// 힙 한도. (바이트, 힙이 자랄 수 있는 상한, 못 읽으면 None. 개발자 도구의 메모리 칸, 원본 performance.memory 의 jsHeapSizeLimit 자리)
/// - 데스크탑에는 자바스크립트 힙의 상한이 없어 운영체제가 이 프로세스의 힙에 허락하는 상한을 읽는다.
/// - 맥, 리눅스: 프로세스 자료 영역 한도(getrlimit RLIMIT_DATA 의 rlim_cur)가 정해져 있으면 그것, 없으면(무한) 물리 메모리 크기.
///   (맥은 sysctl hw.memsize, 리눅스는 sysconf 의 _SC_PHYS_PAGES 곱하기 _SC_PAGESIZE)
/// - 윈도우: GlobalMemoryStatusEx 의 물리 메모리 크기(ullTotalPhys)와 이 프로세스가 쓸 수 있는 가상 주소 크기(ullTotalVirtual) 가운데 작은 것.
/// - 그 밖의 OS 는 None 이다.
///
/// # 돌려줌
/// 힙 한도 바이트. 운영체제 함수가 실패했거나 그 밖의 OS 면 None.
///
/// # 예제
/// 힙 한도를 메가바이트로 찍기
/// ```rust
/// use vanilla::platform::desktop::read_heap_size_limit;
///
/// if let Some(limit_bytes) = read_heap_size_limit() {
/// 	assert!(limit_bytes > 0.0);
/// 	println!("{:.1} MB", limit_bytes / 1048576.0);
/// }
/// ```
//==============================================================================
pub fn read_heap_size_limit() -> Option<f64> {
	#[cfg(any(target_os = "macos", target_os = "linux"))]
	{
		#[repr(C)]
		struct ResourceLimit {
			current_limit: u64,
			maximum_limit: u64,
		}
		extern "C" {
			fn getrlimit(resource: std::os::raw::c_int, resource_limit: *mut ResourceLimit) -> std::os::raw::c_int;
		}
		// RLIMIT_DATA 는 맥과 리눅스 모두 2 다. 무한(RLIM_INFINITY)은 맥 2^63 - 1, 리눅스 2^64 - 1 이라 2^62 이상을 무한으로 본다.
		const RESOURCE_LIMIT_DATA: std::os::raw::c_int = 2;
		const INFINITE_LIMIT_FLOOR: u64 = 1 << 62;
		let mut resource_limit = ResourceLimit {
			current_limit: 0,
			maximum_limit: 0,
		};
		let result = unsafe {
			getrlimit(RESOURCE_LIMIT_DATA, &mut resource_limit)
		};
		if result == 0 && resource_limit.current_limit > 0 && resource_limit.current_limit < INFINITE_LIMIT_FLOOR {
			return Some(resource_limit.current_limit as f64);
		}
		read_physical_memory_size()
	}
	#[cfg(target_os = "windows")]
	{
		use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
		let mut memory_status: MEMORYSTATUSEX = unsafe {
			std::mem::zeroed()
		};
		memory_status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
		let is_read = unsafe {
			GlobalMemoryStatusEx(&mut memory_status)
		};
		if is_read == 0 {
			return None;
		}
		Some(memory_status.ullTotalPhys.min(memory_status.ullTotalVirtual) as f64)
	}
	#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
	{
		None
	}
}

//==============================================================================
/// 물리 메모리 크기. (바이트, 못 읽으면 None)
//==============================================================================
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn read_physical_memory_size() -> Option<f64> {
	#[cfg(target_os = "macos")]
	{
		extern "C" {
			fn sysctlbyname(name: *const std::os::raw::c_char, old_value: *mut std::ffi::c_void, old_length: *mut usize, new_value: *mut std::ffi::c_void, new_length: usize) -> std::os::raw::c_int;
		}
		let mut memory_size: u64 = 0;
		let mut memory_size_length = std::mem::size_of::<u64>();
		let result = unsafe {
			sysctlbyname(c"hw.memsize".as_ptr(), (&mut memory_size as *mut u64).cast(), &mut memory_size_length, std::ptr::null_mut(), 0)
		};
		if result != 0 || memory_size == 0 {
			return None;
		}
		Some(memory_size as f64)
	}
	#[cfg(target_os = "linux")]
	{
		extern "C" {
			fn sysconf(name: std::os::raw::c_int) -> std::os::raw::c_long;
		}
		// 리눅스의 _SC_PAGESIZE 는 30, _SC_PHYS_PAGES 는 85 다.
		const SYSTEM_CONFIGURATION_PAGE_SIZE: std::os::raw::c_int = 30;
		const SYSTEM_CONFIGURATION_PHYSICAL_PAGES: std::os::raw::c_int = 85;
		let (page_size, page_count) = unsafe {
			(sysconf(SYSTEM_CONFIGURATION_PAGE_SIZE), sysconf(SYSTEM_CONFIGURATION_PHYSICAL_PAGES))
		};
		if page_size <= 0 || page_count <= 0 {
			return None;
		}
		Some(page_size as f64 * page_count as f64)
	}
}

//==============================================================================
/// 응용 프로그램 종료. (데스크탑은 엔진의 종료 요청을 보고 이벤트 루프가 끝나므로 따로 할 일이 없다)
//==============================================================================
pub fn exit_application() {
}

//==============================================================================
/// 바깥 주소 열기. (원본 Engine.openUrl, 운영체제의 기본 프로그램으로 연다)
/// - 맥은 LaunchServices 를 쓰는 `open`, 윈도우는 ShellExecuteW, 그 밖의 유닉스는 xdg-open 이다.
/// - 열 수 있는 것은 http, https, mailto, tel 뿐이다. (is_openable_url) 그 밖의 꼴은 열지 않고 false.
///
/// # 인자
/// - `url`: 열 주소. (http, https, mailto, tel 꼴)
///
/// # 돌려줌
/// 운영체제에 열기를 넘겼으면 true.
//==============================================================================
pub fn open_url(url: &str) -> bool {
	if !crate::platform::is_openable_url(url) {
		return false;
	}
	#[cfg(target_os = "windows")]
	{
		use windows_sys::Win32::UI::Shell::ShellExecuteW;
		use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
		let operation_text: Vec<u16> = "open\0".encode_utf16().collect();
		let url_text: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
		// ShellExecuteW 는 성공하면 32 보다 큰 값을 돌려준다.
		let result = unsafe { ShellExecuteW(0, operation_text.as_ptr(), url_text.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
		return result as isize > 32;
	}
	#[cfg(not(target_os = "windows"))]
	{
		#[cfg(target_os = "macos")]
		let program = "open";
		#[cfg(not(target_os = "macos"))]
		let program = "xdg-open";
		return std::process::Command::new(program).arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok();
	}
}

//==============================================================================
/// 현지 시각 읽기. (원본 Engine.readLocalTime, 지금에서 분 오프셋만큼 더한 때를 이 기계의 시간대로 본 달력 시각)
/// - 맥과 리눅스는 localtime_r, 윈도우는 SystemTimeToTzSpecificLocalTime 이다. 더한 때의 일광 절약 시간까지 반영한다. (원본 new Date(Date.now() + 오프셋) 과 같다)
///
/// # 인자
/// - `minute_offset`: 지금에 더할 분. (음수는 과거, 0 이면 지금)
///
/// # 돌려줌
/// 더한 때를 이 기계의 시간대로 본 달력 시각.
//==============================================================================
pub fn read_local_time(minute_offset: f64) -> crate::platform::LocalTime {
	let now_milliseconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_millis() as i64).unwrap_or(0);
	let epoch_seconds = (now_milliseconds + (minute_offset * 60000.0).round() as i64).div_euclid(1000);
	#[cfg(target_os = "windows")]
	{
		#[repr(C)]
		struct SystemTime {
			year: u16,
			month: u16,
			day_of_week: u16,
			day: u16,
			hour: u16,
			minute: u16,
			second: u16,
			milliseconds: u16,
		}
		#[link(name = "kernel32")]
		extern "system" {
			fn SystemTimeToTzSpecificLocalTime(time_zone: *const u8, universal_time: *const SystemTime, local_time: *mut SystemTime) -> i32;
		}
		let universal = crate::platform::civil_from_epoch_seconds(epoch_seconds);
		let universal_time = SystemTime { year: universal.year as u16, month: universal.month as u16, day_of_week: universal.weekday as u16, day: universal.day as u16, hour: universal.hour as u16, minute: universal.minute as u16, second: universal.second as u16, milliseconds: 0 };
		let mut local_time = SystemTime { year: 0, month: 0, day_of_week: 0, day: 0, hour: 0, minute: 0, second: 0, milliseconds: 0 };
		if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &universal_time, &mut local_time) } != 0 {
			return crate::platform::LocalTime { year: local_time.year as i32, month: local_time.month as u32, day: local_time.day as u32, hour: local_time.hour as u32, minute: local_time.minute as u32, second: local_time.second as u32, weekday: local_time.day_of_week as u32 };
		}
		return universal;
	}
	#[cfg(not(target_os = "windows"))]
	{
		#[repr(C)]
		struct Tm {
			tm_sec: i32,
			tm_min: i32,
			tm_hour: i32,
			tm_mday: i32,
			tm_mon: i32,
			tm_year: i32,
			tm_wday: i32,
			tm_yday: i32,
			tm_isdst: i32,
			tm_gmtoff: i64,
			tm_zone: *const u8,
		}
		extern "C" {
			fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
		}
		let mut local_time = Tm { tm_sec: 0, tm_min: 0, tm_hour: 0, tm_mday: 1, tm_mon: 0, tm_year: 70, tm_wday: 4, tm_yday: 0, tm_isdst: 0, tm_gmtoff: 0, tm_zone: std::ptr::null() };
		unsafe {
			localtime_r(&epoch_seconds, &mut local_time);
		}
		return crate::platform::LocalTime { year: local_time.tm_year + 1900, month: (local_time.tm_mon + 1) as u32, day: local_time.tm_mday as u32, hour: local_time.tm_hour as u32, minute: local_time.tm_min as u32, second: local_time.tm_sec as u32, weekday: local_time.tm_wday as u32 };
	}
}

//==============================================================================
/// 창 제목 설정.
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `title`: 제목 글.
//==============================================================================
pub fn set_title(platform_window: Option<&PlatformWindow>, title: &str) {
	if let Some(window) = platform_window {
		window.set_title(title);
	}
}

//==============================================================================
/// 창 방식 설정. (원본 Engine.setWindowMode, 전체 화면은 그 창이 있는 모니터의 경계 없는 전체 화면 winit Fullscreen::Borderless(None))
/// - 이미 그 방식이면 아무것도 하지 않는다. 검증용 숨긴 창(VANILLA_CAPTURE_PATH)은 화면에 나오지 않게 전체 화면으로 하지 않는다.
/// - 배타 전체 화면은 모니터의 지금 해상도로 한다. (set_exclusive_fullscreen)
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `window_mode`: 바꿀 창 방식.
///
/// # 돌려줌
/// 부른 뒤의 실제 창 방식. (창이 없으면 None, 맥은 전체 화면 넘어가기가 끝난 뒤 창 크기 바뀜에서 다시 읽는다)
//==============================================================================
pub fn set_window_mode(platform_window: Option<&PlatformWindow>, window_mode: WindowMode) -> Option<WindowMode> {
	let window = match platform_window {
		Some(window) => {
			window
		}
		None => {
			return None;
		}
	};
	let present_window_mode = get_window_mode(Some(window));
	match window_mode {
		WindowMode::ExclusiveFullscreen => {
			if present_window_mode != Some(WindowMode::ExclusiveFullscreen) {
				return set_exclusive_fullscreen(Some(window), None);
			}
		}
		WindowMode::Fullscreen => {
			if present_window_mode != Some(WindowMode::Fullscreen) && !is_capture_window_hidden() {
				leave_exclusive_fullscreen(window);
				if window.fullscreen().is_none() {
					set_window_fullscreen(window, Some(winit::window::Fullscreen::Borderless(None)));
				}
			}
		}
		WindowMode::Windowed => {
			if present_window_mode != Some(WindowMode::Windowed) {
				leave_exclusive_fullscreen(window);
				if window.fullscreen().is_some() || is_wayland_window(window) {
					set_window_fullscreen(window, None);
				}
				if window.fullscreen().is_some() {
					FULLSCREEN_LEAVING.with(|leaving| leaving.set(Some(leaving.get().flatten())));
				}
			}
		}
	}
	get_window_mode(Some(window))
}

//==============================================================================
/// 창 방식. (창의 지금 상태, 맥 초록 단추처럼 운영체제가 바꾼 것도 winit 이 적어 맞다)
/// - 배타 전체 화면에서 다른 창으로 넘어가 접어 둔 동안도 배타 전체 화면이다.
///
/// # 인자
/// - `platform_window`: 창 손잡이.
///
/// # 돌려줌
/// 창이 없으면 None.
//==============================================================================
pub fn get_window_mode(platform_window: Option<&PlatformWindow>) -> Option<WindowMode> {
	platform_window.map(|window| {
		#[cfg(target_os = "macos")]
		if macexclusivefullscreen::is_active() {
			return WindowMode::ExclusiveFullscreen;
		}
		if read_emulated_monitor_mode().is_some() {
			return WindowMode::ExclusiveFullscreen;
		}
		match window.fullscreen() {
			Some(winit::window::Fullscreen::Exclusive(_)) => {
				WindowMode::ExclusiveFullscreen
			}
			_ if is_exclusive_fullscreen_suspended() => {
				WindowMode::ExclusiveFullscreen
			}
			Some(winit::window::Fullscreen::Borderless(_)) => {
				WindowMode::Fullscreen
			}
			None => {
				WindowMode::Windowed
			}
		}
	})
}

thread_local! {
	/// 다른 창으로 넘어가 모니터를 돌려놓은 동안 기억하는 배타 전체 화면. (돌아오면 다시 건다, 윈도우와 X11)
	static SUSPENDED_EXCLUSIVE_FULLSCREEN: RefCell<Option<winit::monitor::VideoModeHandle>> = const { RefCell::new(None) };
	/// 흉내 내는 배타 전체 화면. (웨이랜드)
	static EMULATED_EXCLUSIVE_FULLSCREEN: std::cell::Cell<Option<EmulatedExclusiveFullscreen>> = const { std::cell::Cell::new(None) };
	/// 창으로 바꾸기를 부탁했지만 아직 전체 화면인 동안, 풀리면 줄 창 안쪽 크기. (바깥 None 은 푸는 중이 아님, 웨이랜드는 화면 서버가 답한 뒤에 풀린다)
	static FULLSCREEN_LEAVING: std::cell::Cell<Option<Option<winit::dpi::PhysicalSize<u32>>>> = const { std::cell::Cell::new(None) };
	/// 전체 화면에서 나올 때 돌아올 창 자리. (X11, 창으로 돌아와 자리가 잡히면 비운다)
	#[cfg(all(unix, not(target_os = "macos")))]
	static X11_WINDOW_POSITION: std::cell::Cell<Option<X11WindowPosition>> = const { std::cell::Cell::new(None) };
}

/// 돌아온 창이 제자리에 이만큼 머무르면 잡힌 것으로 본다. (초)
#[cfg(all(unix, not(target_os = "macos")))]
const X11_POSITION_SETTLE_SECONDS: f64 = 0.25;
/// 돌아온 창의 자리를 맞춰 보는 시간의 끝. (초, 창 관리자가 자리를 받지 않을 때 끝없이 다투지 않게)
#[cfg(all(unix, not(target_os = "macos")))]
const X11_POSITION_LIMIT_SECONDS: f64 = 2.0;

//==============================================================================
/// 전체 화면에서 나올 때 돌아올 창 자리. (X11)
//==============================================================================
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Clone, Copy)]
struct X11WindowPosition {
	/// 들어가기 앞의 자리. (물리 픽셀)
	position: winit::dpi::PhysicalPosition<i32>,
	/// 창으로 돌아온 때.
	restored_time: Option<Instant>,
	/// 제자리에 있는 것을 처음 본 때.
	settled_time: Option<Instant>,
}

//==============================================================================
/// 흉내 내는 배타 전체 화면. (모니터의 해상도를 바꾸지 않고, 고른 해상도로 그려 전체 화면 창에 채운다)
//==============================================================================
#[derive(Clone, Copy)]
struct EmulatedExclusiveFullscreen {
	/// 고른 해상도.
	monitor_mode: MonitorMode,
	/// 창이 전체 화면이 된 것을 보았는지. (웨이랜드는 부탁한 뒤에 된다. 본 뒤에 풀렸으면 화면 서버가 푼 것이다)
	is_entered: bool,
}

/// 흉내 낼 때 모니터의 크기에 더해 고를 수 있게 하는 흔한 해상도. (웨이랜드의 화면 서버는 지금 해상도만 알려 주는 일이 많다. 지금보다 큰 것은 빼고 준다)
const COMMON_MONITOR_SIZE_LIST: &[(u32, u32)] = &[
	(5120, 2880), (5120, 1440), (3840, 2160), (3840, 1600), (3440, 1440), (3200, 1800), (2880, 1620), (2560, 1600), (2560, 1440), (2560, 1080), (1920, 1200), (1920, 1080), (1680, 1050),
	(1600, 1200), (1600, 900), (1440, 900), (1366, 768), (1280, 960), (1280, 800), (1280, 720), (1024, 768), (800, 600), (640, 480),
];

//==============================================================================
/// 흉내 내는 해상도. (흉내 내지 않으면 None)
//==============================================================================
fn read_emulated_monitor_mode() -> Option<MonitorMode> {
	EMULATED_EXCLUSIVE_FULLSCREEN.with(|emulated| emulated.get()).map(|emulated| emulated.monitor_mode)
}

//==============================================================================
/// 흉내 낼 수 있는 해상도의 목록. (너비, 높이, 주사율 밀리헤르츠, 색 깊이)
/// - 모니터가 알려 준 것과 흔한 것 가운데 지금보다 크지 않은 것이다. 주사율은 바꿀 수 없어 모두 지금의 것이다.
///
/// # 인자
/// - `current_mode`: 모니터의 지금 크기와 주사율.
/// - `monitor_size_list`: 모니터가 알려 준 크기들.
//==============================================================================
fn create_emulated_mode_list(current_mode: (u32, u32, u32), monitor_size_list: impl Iterator<Item = (u32, u32)>) -> Vec<(u32, u32, u32, u16)> {
	let (current_width, current_height, refresh_rate) = current_mode;
	let size_list = monitor_size_list.chain(COMMON_MONITOR_SIZE_LIST.iter().copied()).filter(|(width, height)| *width <= current_width && *height <= current_height);
	std::iter::once((current_width, current_height)).chain(size_list).filter(|(width, height)| *width > 0 && *height > 0).map(|(width, height)| (width, height, refresh_rate, 32)).collect()
}

//==============================================================================
/// 창이 있는 모니터가 받는 해상도의 목록. (너비, 높이, 주사율 밀리헤르츠, 색 깊이. 웨이랜드는 흉내 낼 수 있는 것)
//==============================================================================
fn read_video_mode_list(window: &Window) -> Vec<(u32, u32, u32, u16)> {
	let Some(monitor) = read_window_monitor(window) else {
		return Vec::new();
	};
	if is_wayland_window(window) {
		let size = monitor.size();
		return create_emulated_mode_list((size.width, size.height, monitor.refresh_rate_millihertz().unwrap_or(0)), monitor.video_modes().map(|video_mode| (video_mode.size().width, video_mode.size().height)));
	}
	monitor.video_modes().map(|video_mode| read_video_mode(&video_mode)).collect()
}

//==============================================================================
/// 엔진의 화면 크기. (물리 픽셀, 창 안쪽 크기이고 해상도를 흉내 내는 동안은 고른 해상도. 창보다 크게는 그리지 않는다)
//==============================================================================
fn read_screen_size(window: &Window) -> [u32; 2] {
	let window_size = window.inner_size();
	match read_emulated_monitor_mode() {
		Some(monitor_mode) => {
			[monitor_mode.width.min(window_size.width), monitor_mode.height.min(window_size.height)]
		}
		None => {
			[window_size.width, window_size.height]
		}
	}
}

//==============================================================================
/// 창이 있는 모니터. (웨이랜드는 창이 화면에 나온 뒤에야 어느 모니터인지 알려 준다. 그 앞에는 첫째 모니터로 본다)
//==============================================================================
fn read_window_monitor(window: &Window) -> Option<winit::monitor::MonitorHandle> {
	window.current_monitor().or_else(|| window.available_monitors().next())
}

//==============================================================================
/// 창이 있는 모니터의 지금 크기와 주사율 읽기. (물리 픽셀, 밀리헤르츠. 주사율을 모르면 0)
/// - winit 의 X11 갈래는 모니터를 한 번 읽어 두고 해상도가 바뀌어도 그대로 준다. 그래서 배타 전체 화면이면 건 해상도를 읽는다.
/// - 해상도를 흉내 내는 동안은 고른 해상도다.
//==============================================================================
fn read_current_monitor_mode(window: &Window) -> Option<(u32, u32, u32)> {
	if let Some(monitor_mode) = read_emulated_monitor_mode() {
		return Some((monitor_mode.width, monitor_mode.height, (monitor_mode.refresh_rate * 1000.0).round() as u32));
	}
	if cfg!(all(unix, not(target_vendor = "apple"))) {
		if let Some(winit::window::Fullscreen::Exclusive(video_mode)) = window.fullscreen() {
			let size = video_mode.size();
			return Some((size.width, size.height, video_mode.refresh_rate_millihertz()));
		}
	}
	let monitor = read_window_monitor(window)?;
	let size = monitor.size();
	Some((size.width, size.height, monitor.refresh_rate_millihertz().unwrap_or(0)))
}

//==============================================================================
/// 창에 전체 화면 걸기와 풀기. (winit set_fullscreen)
/// - winit 의 윈도우 갈래는 접힌 창이 WM_SYSCOMMAND 로 펴질 때만 접힘 표시를 지운다. 다른 프로그램이나 ShowWindow 가 펴면 표시가 남아, 전체 화면을 걸어도 창의 테두리를 지우지 않는다.
///   set_minimized 는 표시를 실제 상태로 맞춘 뒤 바꾸므로, 펴진 창에 false 를 주면 표시만 맞는다.
//==============================================================================
fn set_window_fullscreen(window: &Window, fullscreen: Option<winit::window::Fullscreen>) {
	if fullscreen.is_some() {
		FULLSCREEN_LEAVING.with(|leaving| leaving.set(None));
	}
	#[cfg(target_os = "windows")]
	if window.is_minimized() == Some(false) {
		window.set_minimized(false);
	}
	#[cfg(all(unix, not(target_os = "macos")))]
	if fullscreen.is_some() {
		remember_x11_window_position(window);
	}
	#[cfg(target_os = "windows")]
	if fullscreen.is_some() {
		windowswindowplacement::remember(window);
	}
	window.set_fullscreen(fullscreen);
	#[cfg(target_os = "windows")]
	windowswindowplacement::restore(window);
}

//==============================================================================
/// 전체 화면으로 들어가기 앞의 창 자리를 기억하기. (X11)
/// - winit 의 X11 갈래도 기억하지만 들어갈 때마다 그 순간의 자리로 덮어쓴다. 창 관리자는 뒤늦게 옮기므로, 해상도를 이어 바꾸면 전체 화면이나 옮기던 도중의 자리가 남는다.
/// - 아직 돌아오는 중이면 먼저 기억한 자리를 그대로 둔다.
//==============================================================================
#[cfg(all(unix, not(target_os = "macos")))]
fn remember_x11_window_position(window: &Window) {
	if is_wayland_window(window) || window.fullscreen().is_some() {
		return;
	}
	X11_WINDOW_POSITION.with(|present| {
		let position = present.get().map(|remembered| remembered.position).or_else(|| window.outer_position().ok());
		present.set(position.map(|position| X11WindowPosition { position, restored_time: None, settled_time: None }));
	});
}

//==============================================================================
/// 창으로 돌아온 창을 기억한 자리에 두기. (X11, 프레임 사이마다. 창 관리자가 뒤늦게 옮기므로 잠시 제자리에 머무를 때까지 본다)
//==============================================================================
#[cfg(all(unix, not(target_os = "macos")))]
fn restore_x11_window_position(window: &Window) {
	let Some(mut remembered) = X11_WINDOW_POSITION.with(std::cell::Cell::get) else {
		return;
	};
	if window.fullscreen().is_some() || window.is_minimized().unwrap_or(false) || is_exclusive_fullscreen_suspended() {
		return;
	}
	let now_time = Instant::now();
	let restored_time = *remembered.restored_time.get_or_insert(now_time);
	if window.outer_position().is_ok_and(|position| position == remembered.position) {
		remembered.settled_time.get_or_insert(now_time);
	}
	else {
		remembered.settled_time = None;
		window.set_outer_position(remembered.position);
	}
	let is_settled = remembered.settled_time.is_some_and(|settled_time| (now_time - settled_time).as_secs_f64() >= X11_POSITION_SETTLE_SECONDS);
	let is_finished = is_settled || (now_time - restored_time).as_secs_f64() >= X11_POSITION_LIMIT_SECONDS;
	X11_WINDOW_POSITION.with(|present| present.set((!is_finished).then_some(remembered)));
}

//==============================================================================
/// 배타 전체 화면을 잠시 돌려놓은 동안인지.
//==============================================================================
fn is_exclusive_fullscreen_suspended() -> bool {
	SUSPENDED_EXCLUSIVE_FULLSCREEN.with(|suspended| suspended.borrow().is_some())
}

//==============================================================================
/// 웨이랜드의 창인지. (모니터의 해상도를 바꾸는 길이 없어 배타 전체 화면을 흉내 낸다)
//==============================================================================
fn is_wayland_window(window: &Window) -> bool {
	matches!(window.window_handle().map(|handle| handle.as_raw()), Ok(raw_window_handle::RawWindowHandle::Wayland(_)))
}

//==============================================================================
/// 배타 전체 화면에서 나와 모니터를 원래 해상도로 돌리기. (배타 전체 화면이 아니면 아무것도 하지 않는다)
/// - 흉내 내던 것이면 흉내만 그치고 창은 전체 화면으로 남는다. 맥에서 경계 없는 전체 화면에서 들어온 것도 그리로 나온다.
/// - 경계 없는 전체 화면으로 갈 때도 창을 거친다. 모니터를 원래 해상도로 돌려놓은 뒤의 크기로 채우기 위해서다.
//==============================================================================
fn leave_exclusive_fullscreen(window: &Window) {
	#[cfg(target_os = "macos")]
	macexclusivefullscreen::leave(window);
	EMULATED_EXCLUSIVE_FULLSCREEN.with(|emulated| emulated.set(None));
	SUSPENDED_EXCLUSIVE_FULLSCREEN.with(|suspended| suspended.borrow_mut().take());
	if matches!(window.fullscreen(), Some(winit::window::Fullscreen::Exclusive(_))) {
		set_window_fullscreen(window, None);
	}
}

//==============================================================================
/// 모니터가 그 해상도를 지금 받는지. (윈도우는 받지 않는 것을 winit 이 패닉으로 알리므로 걸기 전에 운영체제에 묻는다)
//==============================================================================
#[cfg(target_os = "windows")]
fn is_video_mode_accepted(video_mode: &winit::monitor::VideoModeHandle) -> bool {
	use windows_sys::Win32::Graphics::Gdi::{ChangeDisplaySettingsExW, CDS_TEST, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH};
	let device_name: Vec<u16> = video_mode.monitor().name().unwrap_or_default().encode_utf16().chain([0]).collect();
	let size = video_mode.size();
	// SAFETY: 0 으로 채운 DEVMODEW 에 크기와 쓰는 칸을 적었고, 이름은 0 으로 끝난다. CDS_TEST 는 화면을 바꾸지 않는다.
	unsafe {
		let mut display_mode: DEVMODEW = std::mem::zeroed();
		display_mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
		display_mode.dmFields = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
		display_mode.dmBitsPerPel = u32::from(video_mode.bit_depth());
		display_mode.dmPelsWidth = size.width;
		display_mode.dmPelsHeight = size.height;
		display_mode.dmDisplayFrequency = video_mode.refresh_rate_millihertz() / 1000;
		ChangeDisplaySettingsExW(device_name.as_ptr(), &display_mode, 0, CDS_TEST, std::ptr::null()) == DISP_CHANGE_SUCCESSFUL
	}
}

//==============================================================================
/// 모니터가 그 해상도를 지금 받는지. (맥과 리눅스는 모니터가 준 목록을 그대로 믿는다)
//==============================================================================
#[cfg(not(target_os = "windows"))]
fn is_video_mode_accepted(_video_mode: &winit::monitor::VideoModeHandle) -> bool {
	true
}

//==============================================================================
/// 고른 해상도에 맞는 것 찾기. (너비와 높이가 같은 것 가운데 주사율이 가장 가까운 것, 같으면 색 깊이가 큰 것)
///
/// # 인자
/// - `mode_list`: (너비, 높이, 주사율 밀리헤르츠, 색 깊이) 의 목록.
/// - `monitor_mode`: 고른 해상도와 주사율. (주사율이 0 이면 가장 높은 것)
///
/// # 돌려줌
/// 목록에서의 자리. 없으면 None. (맥은 macexclusivefullscreen.rs 가 스스로 찾는다)
//==============================================================================
#[cfg(any(test, not(target_os = "macos")))]
fn find_monitor_mode(mode_list: &[(u32, u32, u32, u16)], monitor_mode: MonitorMode) -> Option<usize> {
	let wanted_refresh_rate = if monitor_mode.refresh_rate > 0.0 {
		(monitor_mode.refresh_rate * 1000.0).round() as i64
	}
	else {
		i64::from(u32::MAX)
	};
	(0..mode_list.len()).filter(|index| (mode_list[*index].0, mode_list[*index].1) == (monitor_mode.width, monitor_mode.height)).min_by_key(|index| {
		let (_, _, refresh_rate, bit_depth) = mode_list[*index];
		((i64::from(refresh_rate) - wanted_refresh_rate).abs(), std::cmp::Reverse(bit_depth))
	})
}

//==============================================================================
/// 배타 전체 화면 설정. (원본 Engine.setExclusiveFullscreen, 창이 있는 모니터의 해상도를 바꾼다, winit Fullscreen::Exclusive)
/// - 맥은 desktop/macexclusivefullscreen.rs 의 길로, 웨이랜드는 전체 화면 창에 고른 해상도로 그려 채우는 길로 한다. 맞는 해상도가 없거나 검증용 숨긴 창이면 아무것도 하지 않는다.
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 아무것도 하지 않는다)
/// - `monitor_mode`: 바꿀 해상도와 주사율. (None 이면 모니터의 지금 것)
///
/// # 돌려줌
/// 부른 뒤의 실제 창 방식. (창이 없으면 None)
//==============================================================================
pub fn set_exclusive_fullscreen(platform_window: Option<&PlatformWindow>, monitor_mode: Option<MonitorMode>) -> Option<WindowMode> {
	let window = platform_window?;
	if is_capture_window_hidden() {
		return get_window_mode(Some(window));
	}
	let monitor = read_window_monitor(window)?;
	let (width, height, refresh_rate) = read_current_monitor_mode(window)?;
	let monitor_mode = monitor_mode.unwrap_or(MonitorMode { width, height, refresh_rate: f64::from(refresh_rate) / 1000.0 });
	enter_exclusive_fullscreen(window, &monitor, monitor_mode);
	get_window_mode(Some(window))
}

//==============================================================================
/// 고른 해상도로 배타 전체 화면에 들어가기. (맥, 맞는 해상도가 없으면 아무것도 하지 않는다)
//==============================================================================
#[cfg(target_os = "macos")]
fn enter_exclusive_fullscreen(window: &Window, _monitor: &winit::monitor::MonitorHandle, monitor_mode: MonitorMode) {
	macexclusivefullscreen::enter(window, monitor_mode);
}

//==============================================================================
/// 고른 해상도로 배타 전체 화면에 들어가기. (윈도우와 X11 은 winit, 웨이랜드는 흉내, 맞는 해상도가 없으면 아무것도 하지 않는다)
//==============================================================================
#[cfg(not(target_os = "macos"))]
fn enter_exclusive_fullscreen(window: &Window, monitor: &winit::monitor::MonitorHandle, monitor_mode: MonitorMode) {
	if is_wayland_window(window) {
		let mode_list = read_video_mode_list(window);
		let Some(index) = find_monitor_mode(&mode_list, monitor_mode) else {
			return;
		};
		let (width, height, refresh_rate, _) = mode_list[index];
		let is_entered = window.fullscreen().is_some();
		EMULATED_EXCLUSIVE_FULLSCREEN.with(|emulated| emulated.set(Some(EmulatedExclusiveFullscreen { monitor_mode: MonitorMode { width, height, refresh_rate: f64::from(refresh_rate) / 1000.0 }, is_entered })));
		if !is_entered {
			set_window_fullscreen(window, Some(winit::window::Fullscreen::Borderless(None)));
		}
		return;
	}
	let video_mode_list: Vec<_> = monitor.video_modes().collect();
	let mode_list: Vec<_> = video_mode_list.iter().map(read_video_mode).collect();
	let video_mode = find_monitor_mode(&mode_list, monitor_mode).map(|index| &video_mode_list[index]).filter(|video_mode| is_video_mode_accepted(video_mode));
	if let Some(video_mode) = video_mode {
		SUSPENDED_EXCLUSIVE_FULLSCREEN.with(|suspended| suspended.borrow_mut().take());
		// 경계 없는 전체 화면이나 다른 해상도의 배타 전체 화면에서도 바로 건너가 모니터를 한 번만 바꾼다. (돌아올 창 자리는 엔진이 기억한다)
		set_window_fullscreen(window, Some(winit::window::Fullscreen::Exclusive(video_mode.clone())));
	}
}

//==============================================================================
/// winit 의 해상도를 (너비, 높이, 주사율 밀리헤르츠, 색 깊이) 로 읽기.
//==============================================================================
fn read_video_mode(video_mode: &winit::monitor::VideoModeHandle) -> (u32, u32, u32, u16) {
	let size = video_mode.size();
	(size.width, size.height, video_mode.refresh_rate_millihertz(), video_mode.bit_depth())
}

//==============================================================================
/// 모니터가 받는 해상도와 주사율. (원본 Engine.readMonitorModeList, 창이 있는 모니터, winit video_modes)
///
/// # 인자
/// - `platform_window`: 창 손잡이.
///
/// # 돌려줌
/// 큰 해상도부터, 같은 해상도는 높은 주사율부터. 창이 없으면 빈 목록.
//==============================================================================
pub fn read_monitor_mode_list(platform_window: Option<&PlatformWindow>) -> Vec<MonitorMode> {
	sort_monitor_modes(platform_window.map(|window| read_video_mode_list(window)).unwrap_or_default())
}

//==============================================================================
/// 해상도 목록을 차례대로 세우고 색 깊이만 다른 것을 합치기.
//==============================================================================
fn sort_monitor_modes(mode_list: Vec<(u32, u32, u32, u16)>) -> Vec<MonitorMode> {
	let mut size_list: Vec<(u32, u32, u32)> = mode_list.into_iter().map(|(width, height, refresh_rate, _)| (width, height, refresh_rate)).collect();
	size_list.sort_unstable_by(|left, right| right.cmp(left));
	size_list.dedup();
	size_list.into_iter().map(|(width, height, refresh_rate)| MonitorMode { width, height, refresh_rate: f64::from(refresh_rate) / 1000.0 }).collect()
}

//==============================================================================
/// 다른 창으로 넘어가면 배타 전체 화면을 잠시 돌려놓기. (윈도우와 X11, 모니터를 원래 해상도로 돌리고 창을 접는다)
/// - winit 의 배타 전체 화면 창은 늘 맨 위라, 두지 않으면 넘어간 창이 가려지고 바꾼 해상도도 그대로 남는다.
/// - 포커스를 잃은 알림은 밀렸다가 온다. 해상도를 바꾸는 동안 잠깐 잃었다가 그사이 되찾은 창이면 넘어간 것이 아니라서 그대로 둔다.
//==============================================================================
fn suspend_exclusive_fullscreen(window: &Window) {
	if window.has_focus() {
		return;
	}
	if let Some(winit::window::Fullscreen::Exclusive(video_mode)) = window.fullscreen() {
		SUSPENDED_EXCLUSIVE_FULLSCREEN.with(|suspended| *suspended.borrow_mut() = Some(video_mode));
		set_window_fullscreen(window, None);
		window.set_minimized(true);
		#[cfg(target_os = "windows")]
		windowswindowplacement::handle_suspended();
	}
}

//==============================================================================
/// 돌아오면 배타 전체 화면을 다시 걸기. (윈도우와 X11, 창이 펴지고 포커스가 있을 때만. 그사이 모니터가 그 해상도를 받지 않게 됐으면 창으로 둔다)
//==============================================================================
fn resume_exclusive_fullscreen(window: &Window) {
	if !is_exclusive_fullscreen_suspended() || !window.has_focus() || window.is_minimized().unwrap_or(false) {
		return;
	}
	let video_mode = SUSPENDED_EXCLUSIVE_FULLSCREEN.with(|suspended| suspended.borrow_mut().take());
	if let Some(video_mode) = video_mode.filter(is_video_mode_accepted) {
		set_window_fullscreen(window, Some(winit::window::Fullscreen::Exclusive(video_mode)));
	}
}

//==============================================================================
/// 배타 전체 화면을 지금의 창에 맞추기. (프레임 사이마다)
/// - 다른 창에서 돌아온 창은 다시 건다. 포커스와 접힘은 따로 알려져서 둘이 다 맞을 때까지 본다.
/// - 맥의 창은 바뀐 모니터의 크기에 맞추고, 윈도우와 X11 에서 창으로 돌아온 창은 들어가기 앞의 자리에 둔다. 흉내 내던 창을 화면 서버가 전체 화면에서 풀었으면 흉내도 그친다.
//==============================================================================
fn follow_exclusive_fullscreen(window: &Window) {
	#[cfg(target_os = "macos")]
	macexclusivefullscreen::follow(window);
	resume_exclusive_fullscreen(window);
	if window.fullscreen().is_none() {
		if let Some(Some(window_size)) = FULLSCREEN_LEAVING.with(std::cell::Cell::take) {
			let _ = window.request_inner_size(window_size);
		}
	}
	#[cfg(all(unix, not(target_os = "macos")))]
	restore_x11_window_position(window);
	#[cfg(target_os = "windows")]
	if !is_exclusive_fullscreen_suspended() {
		windowswindowplacement::restore(window);
	}
	EMULATED_EXCLUSIVE_FULLSCREEN.with(|present| {
		if let Some(emulated) = present.get() {
			let is_fullscreen = window.fullscreen().is_some();
			present.set((is_fullscreen || !emulated.is_entered).then_some(EmulatedExclusiveFullscreen { is_entered: emulated.is_entered || is_fullscreen, ..emulated }));
		}
	});
}

//==============================================================================
/// 창 안쪽 크기 설정. (원본 Engine.setWindowSize, 물리 픽셀, winit request_inner_size)
/// - 전체 화면 중이거나 너비나 높이가 0 이면 바꾸지 않는다. 바뀐 크기는 WindowEvent::Resized 로 들어온다.
/// - 창으로 바꾸기를 부탁했는데 아직 풀리지 않았으면(웨이랜드) 풀린 뒤에 바꾼다.
///
/// # 인자
/// - `platform_window`: 창 손잡이. (None 이면 false)
/// - `width`: 창 안쪽 너비. (물리 픽셀)
/// - `height`: 창 안쪽 높이. (물리 픽셀)
///
/// # 돌려줌
/// 요청을 넘겼으면 true.
//==============================================================================
pub fn set_window_size(platform_window: Option<&PlatformWindow>, width: u32, height: u32) -> bool {
	let window = match platform_window {
		Some(window) => {
			window
		}
		None => {
			return false;
		}
	};
	if width == 0 || height == 0 {
		return false;
	}
	if window.fullscreen().is_some() && FULLSCREEN_LEAVING.with(|leaving| leaving.get().is_some()) {
		FULLSCREEN_LEAVING.with(|leaving| leaving.set(Some(Some(winit::dpi::PhysicalSize::new(width, height)))));
		return true;
	}
	if window.fullscreen().is_some() || get_window_mode(Some(window)) != Some(WindowMode::Windowed) {
		return false;
	}
	#[cfg(target_os = "windows")]
	windowswindowplacement::handle_size_requested(winit::dpi::PhysicalSize::new(width, height));
	let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
	true
}

//==============================================================================
/// 모니터 크기 읽기. (원본 Engine.readMonitorSize, 창이 있는 모니터의 물리 픽셀 크기, winit current_monitor)
///
/// # 인자
/// - `platform_window`: 창 손잡이.
///
/// # 돌려줌
/// (너비, 높이). 창이 없거나 모니터를 모르면 None.
//==============================================================================
pub fn read_monitor_size(platform_window: Option<&PlatformWindow>) -> Option<(u32, u32)> {
	let (width, height, _) = read_current_monitor_mode(platform_window?)?;
	if width == 0 || height == 0 {
		return None;
	}
	Some((width, height))
}

//==============================================================================
/// 애셋 바이트 읽기. (파일을 그 자리에서 읽고 끝낸다. 엔진 캐시 없이 늘 새로 읽어 is_no_cache 를 켠 웹 fetch 처럼 지금 내용이다. 읽은 파일은 리소스 사용량에 적는다)
///
/// # 인자
/// - `asset_location`: 읽을 파일 경로. (엔진이 애셋 경로로 만든 것)
/// - `load_handle`: 다 읽으면 바이트나 오류 글로 끝낼 손잡이.
/// - `_is_no_cache`: 캐시를 거르지 않고 읽을지. (데스크탑은 늘 거르지 않아 보지 않아도 같다)
//==============================================================================
pub fn request_asset_bytes(asset_location: String, load_handle: AssetLoadHandle, _is_no_cache: bool) {
	let result = std::fs::read(&asset_location).map_err(|error| format!("애셋 읽기 실패 ({}): {}", asset_location, error));
	if let Ok(bytes) = &result {
		crate::base::platform::record_loaded_file(&asset_location, bytes.len() as u64);
	}
	load_handle.finish(result);
}

//==============================================================================
/// 창에 화면을 내는 길.
//==============================================================================
enum WindowOutput {
	/// OpenGL 의 서피스와 컨텍스트. (엔진이 프레임 끝에 swap_buffers 를 부른다)
	OpenGl { surface: Surface<WindowSurface>, context: PossiblyCurrentContext },
	/// 끼운 장치가 스스로 낸다. (지을 때 창에 붙고, begin_frame 이 받은 크기로 화면 판을 맞추고, end_frame 에서 넘긴다)
	Device {
		/// 바라는 화면의 표본 수. (창을 연 때의 값, 잃은 장치를 다시 지을 때도 이것이다)
		sample_count: u32,
	},
}

//==============================================================================
/// 창과 그 창에 화면을 내는 길.
/// - 필드 차례대로 버린다. 웨이랜드 프레임 콜백 맞추개는 winit 창의 표면과 wl_display 를 빌려 쓰므로 창보다 먼저 버린다.
//==============================================================================
struct WindowState {
	/// 웨이랜드 창이면 프레임 콜백 맞추개. (가려짐과 수직 동기, desktop/waylandframecallback.rs)
	#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
	wayland_frame_pacer: Option<waylandframecallback::WaylandFramePacer>,
	window: Rc<Window>,
	output: WindowOutput,
}

impl Drop for WindowState {
	//==============================================================================
	/// 버리기. (게임이 패닉으로 끝날 때도 배타 전체 화면이 바꾼 해상도를 돌려놓는다. X11 은 프로그램이 끝나도 그대로 둔다)
	//==============================================================================
	fn drop(&mut self) {
		leave_exclusive_fullscreen(&self.window);
	}
}

//==============================================================================
/// 이벤트 루프에 물리는 데스크탑 실행자.
//==============================================================================
struct DesktopApplication {
	engine_runner: EngineRunner,
	window_state: Option<WindowState>,
	/// Engine::new 가 숨긴 채 지은 창. (run 의 처음 resumed 에서 보이고 window_state 로 옮긴다)
	prepared_window_state: Option<WindowState>,
	/// 창을 모르는 프레임 코드의 상태. (배율, 캔버스 자리, 화면 늘이개와 남기개, 다음 프레임 때)
	native_frame: NativeFrame,
	fatal_error: Option<String>,
	text_input_state: textinput::DesktopTextInputState,
	/// 앱이 suspended 되었는지. (다시 resumed 되면 페이지 프로세스 복원으로 알린다)
	is_suspended: bool,
	/// 창이 가려졌는지. (Occluded)
	is_occluded: bool,
	/// 창이 최소화되었는지.
	is_minimized: bool,
	/// 웨이랜드 프레임 콜백이 3 초 넘게 오지 않아 가려진 것으로 보는지. (크롬 리눅스 웨이랜드의 가려짐)
	is_frame_callback_occluded: bool,
	/// 엔진에 알린 페이지 가려짐. (가려짐, 최소화, 앱 멈춤, 웨이랜드 프레임 콜백 가려짐 가운데 하나)
	is_page_hidden: bool,
	/// 화면 키보드가 가린 창 아래. (논리 좌표, visualViewport 아래 인셋, 윈도우 터치 키보드만 0 이 아니다)
	virtual_keyboard_inset: f64,
	/// 마지막 resize 에 넘긴 엔진의 화면 크기. (물리 픽셀)
	applied_screen_size: [u32; 2],
	/// 윈도우 터치 키보드 제어. (창을 만들 때 만든다)
	#[cfg(target_os = "windows")]
	virtual_keyboard_controller: Option<windowsinputpane::VirtualKeyboardController>,
	/// 지난 프레임 뒤에 손가락을 댄 자리. (창 안쪽 논리 좌표, 윈도우 터치 키보드 띄우기)
	#[cfg(target_os = "windows")]
	touch_started_position: Option<Vector2>,
	/// 창을 숨기고 도는지. (찍기 모드, is_capture_window_hidden)
	is_window_hidden: bool,
	/// 지난 프레임의 단조 시계와 벽시계. (맥과 리눅스의 잠자기 판정)
	#[cfg(not(target_os = "windows"))]
	last_frame_clock: Option<(Instant, SystemTime)>,
}

impl DesktopApplication {
	//==============================================================================
	/// 창과 GL 컨텍스트, 그래픽 만들기.
	//==============================================================================
	fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
		let window_state = match self.prepared_window_state.take() {
			// Engine::new 가 지은 숨긴 창: 보이고(찍기 모드는 숨긴 채), 엔진에 그래픽이 없으면(앞 엔진이 지은 창) 그 컨텍스트로 짓는다.
			Some(window_state) => {
				if !self.is_window_hidden {
					window_state.window.set_visible(true);
					window_state.window.focus_window();
				}
				if self.engine_runner.get_graphic().is_none() {
					let graphic = create_graphic(&window_state.output, &window_state.window, self.engine_runner.engine)?;
					self.engine_runner.attach_graphic(graphic);
				}
				window_state
			}
			None => {
				let (window_state, graphic) = create_window_state(WindowEventLoop::ActiveEventLoop(event_loop), &self.engine_runner.engine, !self.is_window_hidden)?;
				self.engine_runner.attach_graphic(graphic);
				window_state
			}
		};
		let window = window_state.window.clone();
		// 포인터 잠금에 쓸 투명 커서. (가두고 가운데로 되돌리는 잠금만 쓴다, 맥은 상대 잠금이라 만들지 않는다)
		if !cfg!(target_os = "macos") {
			if let Ok(transparent_cursor_source) = CustomCursor::from_rgba(vec![0_u8; 16 * 16 * 4], 16, 16, 0, 0) {
				let transparent_cursor = event_loop.create_custom_cursor(transparent_cursor_source);
				TRANSPARENT_CURSOR.with(|cursor| {
					*cursor.borrow_mut() = Some(transparent_cursor);
				});
			}
		}
		#[cfg(target_os = "windows")]
		{
			windowsplatform::install_power_broadcast_hook(&window);
			self.virtual_keyboard_controller = windowsinputpane::VirtualKeyboardController::new(&window);
		}
		*self.engine_runner.engine.platform_window.borrow_mut() = Some(window);
		self.window_state = Some(window_state);
		// 창이 보이는지 적고, 보이면 그때 바라던 포인터 잠금을 건다. (숨긴 창은 잠그지 않는다)
		let is_window_shown = !self.is_window_hidden;
		POINTER_LOCK_STATE.with(|pointer_lock_state| {
			pointer_lock_state.borrow_mut().is_window_shown = is_window_shown;
		});
		self.resize();
		if is_window_shown {
			self.retry_pointer_lock();
		}
		Ok(())
	}

	//==============================================================================
	/// 해상도 변경됨. (서피스 크기를 맞추고 뷰 영역을 다시 계산한 뒤 씬에 알린다)
	//==============================================================================
	fn resize(&mut self) {
		let window_state = match &self.window_state {
			Some(window_state) => {
				window_state
			}
			None => {
				return;
			}
		};
		let physical_size = window_state.window.inner_size();
		let scale_factor = window_state.window.scale_factor();
		// 끼운 장치는 다음 begin_frame 이 받은 크기로 화면 판을 맞춘다.
		if let (WindowOutput::OpenGl { surface, context }, Some(width), Some(height)) = (&window_state.output, NonZeroU32::new(physical_size.width), NonZeroU32::new(physical_size.height)) {
			surface.resize(context, width, height);
		}
		let screen_size = read_screen_size(&window_state.window);
		nativeframe::place_screen(screen_size, [physical_size.width, physical_size.height]);
		self.applied_screen_size = screen_size;
		self.native_frame.resize(&mut self.engine_runner, screen_size[0], screen_size[1], scale_factor, self.virtual_keyboard_inset);
	}

	//==============================================================================
	/// 페이지 가려짐 알리기. (가려짐, 최소화, 앱 멈춤, 웨이랜드 프레임 콜백 가려짐 가운데 하나라도 맞으면 Hidden, 모두 풀리면 Visible 과 on_page_visibility_restored, 바뀔 때만)
	//==============================================================================
	fn update_page_visibility(&mut self) {
		let is_page_hidden = self.is_occluded || self.is_minimized || self.is_suspended || self.is_frame_callback_occluded;
		if is_page_hidden == self.is_page_hidden {
			return;
		}
		self.is_page_hidden = is_page_hidden;
		if is_page_hidden {
			self.engine_runner.engine.dispatch_page_event(PageEvent::Hidden);
		}
		else {
			self.engine_runner.engine.dispatch_page_event(PageEvent::Visible);
			self.engine_runner.notify_page_visibility_restored();
		}
	}

	//==============================================================================
	/// 웨이랜드 프레임 콜백으로 본 가려짐 알리기. (크롬 리눅스 웨이랜드처럼 보낸 콜백이 3 초 넘게 오지 않으면 가려짐, 찍기 모드는 받지 않는다)
	/// - 끼운 장치의 창에서는 보지 않는다. 장치가 넘기지 않은 프레임에는 콜백이 실리지 않아, 보이는 창도 가려진 것으로 읽힌다.
	//==============================================================================
	#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
	fn update_frame_callback_occlusion(&mut self) {
		if self.is_window_hidden {
			return;
		}
		let is_frame_callback_occluded = match self.window_state.as_mut().filter(|window_state| matches!(window_state.output, WindowOutput::OpenGl { .. })).and_then(|window_state| window_state.wayland_frame_pacer.as_mut()) {
			Some(wayland_frame_pacer) => {
				wayland_frame_pacer.is_occluded()
			}
			None => {
				return;
			}
		};
		if is_frame_callback_occluded != self.is_frame_callback_occluded {
			self.is_frame_callback_occluded = is_frame_callback_occluded;
			self.update_page_visibility();
		}
	}

	//==============================================================================
	/// 윈도우 터치 키보드 띄우고 내리기. (크롬 윈도우처럼 손가락으로 글자 입력칸에 포커스하거나 그 입력칸을 누르면 띄우고, 포커스가 떠나면 내린다. desktop/windowsinputpane.rs)
	//==============================================================================
	#[cfg(target_os = "windows")]
	fn update_virtual_keyboard(&mut self) {
		let touch_started_position = self.touch_started_position.take();
		let input_manager = self.engine_runner.engine.get_input_manager();
		let (focused_field_id, is_field_touched) = match input_manager.get_text_input().get_active_field_state() {
			Some(field_state) if field_state.use_dominput => {
				(field_state.field_id, touch_started_position.map(|position| field_state.field_rect.contains(position)).unwrap_or(false))
			}
			_ => {
				(0, false)
			}
		};
		let is_last_pointer_touch = input_manager.get_last_input_device() == InputDevice::Touch;
		if let Some(virtual_keyboard_controller) = &mut self.virtual_keyboard_controller {
			virtual_keyboard_controller.update(focused_field_id, is_field_touched, is_last_pointer_touch);
		}
	}

	//==============================================================================
	/// 시스템 잠자기에서 깼는지 보고 알리기. (윈도우는 WM_POWERBROADCAST 의 깸 알림을 받았으면)
	//==============================================================================
	#[cfg(target_os = "windows")]
	fn check_system_sleep(&mut self) {
		if windowsplatform::take_system_resumed() {
			self.engine_runner.notify_page_process_restored();
		}
	}

	//==============================================================================
	/// 시스템 잠자기에서 깼는지 보고 알리기. (맥과 리눅스는 두 프레임 사이에 벽시계가 단조 시계보다 SYSTEM_SLEEP_GAP_SECONDS 넘게 더 흘렀으면)
	//==============================================================================
	#[cfg(not(target_os = "windows"))]
	fn check_system_sleep(&mut self) {
		let now_instant = Instant::now();
		let now_system_time = SystemTime::now();
		if let Some((last_instant, last_system_time)) = self.last_frame_clock {
			let monotonic_seconds = now_instant.duration_since(last_instant).as_secs_f64();
			let wall_seconds = now_system_time.duration_since(last_system_time).map(|duration| duration.as_secs_f64()).unwrap_or(0.0);
			if wall_seconds - monotonic_seconds > SYSTEM_SLEEP_GAP_SECONDS {
				self.engine_runner.notify_page_process_restored();
			}
		}
		self.last_frame_clock = Some((now_instant, now_system_time));
	}

	//==============================================================================
	/// 거절된 포인터 잠금 다시 걸기. (게임이 바라는데 잠기지 않았으면 창이 보일 때와 누름이나 키 입력 때 다시 걸고, 잠기면 엔진에 알린다)
	//==============================================================================
	fn retry_pointer_lock(&mut self) {
		let is_retry_needed = POINTER_LOCK_STATE.with(|pointer_lock_state| {
			let pointer_lock_state = pointer_lock_state.borrow();
			pointer_lock_state.is_requested && !pointer_lock_state.is_locked()
		});
		if !is_retry_needed {
			return;
		}
		let window = match &self.window_state {
			Some(window_state) => {
				window_state.window.clone()
			}
			None => {
				return;
			}
		};
		let is_pointer_locked = lock_pointer(&window);
		self.engine_runner.engine.update_pointer_locked(is_pointer_locked);
	}

	//==============================================================================
	/// 잠근 포인터 풀기. (Esc 와 포커스 잃음, 바란 상태도 false 로 돌리고 엔진에 PointerUnlocked 로 알린다)
	//==============================================================================
	fn release_pointer_lock(&mut self) {
		let is_pointer_locked = POINTER_LOCK_STATE.with(|pointer_lock_state| pointer_lock_state.borrow().is_locked());
		if !is_pointer_locked {
			return;
		}
		POINTER_LOCK_STATE.with(|pointer_lock_state| {
			pointer_lock_state.borrow_mut().is_requested = false;
		});
		if let Some(window_state) = &self.window_state {
			let window = window_state.window.clone();
			unlock_pointer(&window);
		}
		self.engine_runner.engine.update_pointer_locked(false);
	}

	//==============================================================================
	/// 손가락. (손가락마다 닿음, 움직임, 뗌을 적고, 첫 손가락은 마우스 왼쪽 단추처럼 터치로 넘긴다)
	//==============================================================================
	fn handle_touch(&mut self, touch: winit::event::Touch) {
		#[cfg(target_os = "windows")]
		if touch.phase == TouchPhase::Started {
			let window_scale_factor = self.native_frame.get_screen_scale_factor();
			self.touch_started_position = Some(Vector2::create(touch.location.x as f64 / window_scale_factor, touch.location.y as f64 / window_scale_factor));
		}
		let touch_phase = match touch.phase {
			TouchPhase::Started => {
				PlatformTouchPhase::Started
			}
			TouchPhase::Moved => {
				PlatformTouchPhase::Moved
			}
			TouchPhase::Ended => {
				PlatformTouchPhase::Ended
			}
			TouchPhase::Cancelled => {
				PlatformTouchPhase::Cancelled
			}
		};
		self.native_frame.handle_touch(self.engine_runner.engine, touch.id as i64, touch_phase, touch.location.x, touch.location.y);
	}

	//==============================================================================
	/// 잃은 그래픽 장치를 같은 창으로 되살리기. (잃지 않았으면 하는 일이 없다, 끝내 되지 않으면 까닭을 담아 게임을 끝낸다)
	//==============================================================================
	fn recover_graphics_device(&mut self) {
		let Some(window_state) = &self.window_state else {
			return;
		};
		let engine = self.engine_runner.engine;
		if let Err(error) = self.native_frame.recover_device(&self.engine_runner, || create_device(&window_state.output, &window_state.window, engine)) {
			eprintln!("Engine: {}", error);
			self.fatal_error = Some(error);
			engine.exit_application();
		}
	}

	//==============================================================================
	/// 한 프레임 돌고 화면 넘기기.
	//==============================================================================
	fn update_frame(&mut self) {
		if self.window_state.is_none() {
			return;
		}
		self.check_system_sleep();
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		self.update_frame_callback_occlusion();
		// 화면 키보드가 가린 아래가 바뀌면 다시 맞춘다. (원본은 visualViewport 의 resize 이벤트로 engine.resize 를 부른다)
		let virtual_keyboard_inset = read_virtual_keyboard_inset();
		if virtual_keyboard_inset != self.virtual_keyboard_inset {
			self.virtual_keyboard_inset = virtual_keyboard_inset;
			self.engine_runner.engine.is_resize_requested.set(true);
		}
		// 해상도를 흉내 내기 시작하거나 그치면 창의 크기는 그대로인 채 엔진의 화면 크기만 바뀐다.
		if self.window_state.as_ref().is_some_and(|window_state| read_screen_size(&window_state.window) != self.applied_screen_size) {
			self.engine_runner.engine.is_resize_requested.set(true);
		}
		// 뷰 매니저가 따르는 품질 항목이나 렌더 배율 상한, 화면 키보드가 바뀌었으면 프레임 머리에서 다시 맞춘다.
		if self.native_frame.take_resize_request(self.engine_runner.engine) {
			self.resize();
		}
		self.recover_graphics_device();
		if let Some(window_state) = &self.window_state {
			let window_size = window_state.window.inner_size();
			self.native_frame.begin_device_frame(&self.engine_runner, window_size.width, window_size.height);
		}
		self.native_frame.update_engine(&mut self.engine_runner);
		if let Some(window_state) = &self.window_state {
			let window_size = window_state.window.inner_size();
			self.native_frame.present_render_scaled(&self.engine_runner, window_size.width, window_size.height);
		}
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		let use_vertical_sync = self.engine_runner.engine.get_engine_configuration().use_vertical_sync;
		// 끼운 장치는 프레임을 닫으면서 넘긴다. 프레임 콜백은 그 앞에 부탁해야 넘기는 것에 실리고, 기다리는 것은 넘긴 뒤에 한다.
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		let is_device_window = self.window_state.as_ref().is_some_and(|window_state| matches!(window_state.output, WindowOutput::Device { .. }));
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		if let Some(wayland_frame_pacer) = self.window_state.as_mut().and_then(|window_state| window_state.wayland_frame_pacer.as_mut()).filter(|_| is_device_window) {
			wayland_frame_pacer.prepare_swap(false);
		}
		self.native_frame.end_device_frame(&self.engine_runner);
		#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
		if let Some(wayland_frame_pacer) = self.window_state.as_mut().and_then(|window_state| window_state.wayland_frame_pacer.as_mut()).filter(|_| is_device_window) {
			wayland_frame_pacer.finish_swap();
			wayland_frame_pacer.wait_swap(use_vertical_sync);
		}
		#[cfg(target_os = "windows")]
		self.update_virtual_keyboard();
		if let Some(window_state) = &mut self.window_state {
			self.text_input_state.apply_active_field(&window_state.window, self.engine_runner.engine.get_input_manager().get_text_input());
			#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
			if let Some(wayland_frame_pacer) = window_state.wayland_frame_pacer.as_mut().filter(|_| !is_device_window) {
				wayland_frame_pacer.prepare_swap(use_vertical_sync);
			}
			if let WindowOutput::OpenGl { surface, context } = &window_state.output {
				if let Err(error) = surface.swap_buffers(context) {
					eprintln!("Engine: 화면 넘기기 실패: {}", error);
				}
			}
			#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
			if let Some(wayland_frame_pacer) = window_state.wayland_frame_pacer.as_mut().filter(|_| !is_device_window) {
				wayland_frame_pacer.finish_swap();
			}
		}
	}
}

impl DesktopApplication {
	//==============================================================================
	/// 부탁받은 그림 커서를 만들어 걸기. (그림 파일을 애셋 폴더에서 읽어 winit 커서로 만든다, 못 만들면 CSS 커서를 그대로 둔다)
	//==============================================================================
	fn apply_pending_custom_cursor(&mut self, event_loop: &ActiveEventLoop) {
		let cursor_value = match PENDING_CUSTOM_CURSOR.with(|pending_custom_cursor| pending_custom_cursor.borrow_mut().take()) {
			Some(cursor_value) => {
				cursor_value
			}
			None => {
				return;
			}
		};
		let window = match &self.window_state {
			Some(window_state) => {
				window_state.window.clone()
			}
			None => {
				return;
			}
		};
		let scale_factor = window.scale_factor();
		let custom_cursor_key = create_custom_cursor_key(&cursor_value, scale_factor);
		let engine = &self.engine_runner.engine;
		let image_path = engine.resolve_asset_path(&cursor_value.image_url);
		let image_path_2x = if cursor_value.image_url_2x.is_empty() {
			None
		}
		else {
			Some(engine.resolve_asset_path(&cursor_value.image_url_2x))
		};
		let custom_cursor = match create_custom_cursor_source(&image_path, image_path_2x.as_deref(), cursor_value.hotspot_x, cursor_value.hotspot_y, scale_factor) {
			Ok(custom_cursor_source) => {
				Some(event_loop.create_custom_cursor(custom_cursor_source))
			}
			Err(error) => {
				eprintln!("Engine: 그림 커서를 만들지 못했습니다: {}", error);
				None
			}
		};
		CUSTOM_CURSOR_TABLE.with(|custom_cursor_table| {
			custom_cursor_table.borrow_mut().insert(custom_cursor_key, custom_cursor.clone());
		});
		// 포인터가 잠긴 동안은 걸지 않는다. (풀 때 set_cursor 가 만들어 둔 것을 건다)
		let is_pointer_locked = POINTER_LOCK_STATE.with(|pointer_lock_state| pointer_lock_state.borrow().is_locked());
		if is_pointer_locked {
			return;
		}
		if let Some(custom_cursor) = custom_cursor {
			window.set_cursor_visible(true);
			window.set_cursor(custom_cursor);
		}
	}
}

impl ApplicationHandler for DesktopApplication {
	//==============================================================================
	/// 창 만들 차례. (데스크탑에서는 시작할 때 한 번)
	//==============================================================================
	fn resumed(&mut self, event_loop: &ActiveEventLoop) {
		if self.window_state.is_some() {
			if self.is_suspended {
				self.is_suspended = false;
				self.update_page_visibility();
				self.engine_runner.notify_page_process_restored();
			}
			return;
		}
		if let Err(error) = self.create_window(event_loop) {
			eprintln!("Engine: {}", error);
			self.fatal_error = Some(error);
			event_loop.exit();
			return;
		}
		self.engine_runner.apply_pending_scenes();
	}

	//==============================================================================
	/// 앱이 멈춤. (모바일의 앱 전환, 윈도우, 맥, 리눅스에서는 오지 않는다)
	//==============================================================================
	fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
		self.is_suspended = true;
		self.update_page_visibility();
	}

	//==============================================================================
	/// 창 이벤트.
	//==============================================================================
	fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, window_event: WindowEvent) {
		// 마우스 단추와 손가락 누름은 페이지 이벤트로도 알린다. (원본 window 의 pointerdown)
		let is_pointer_down = matches!(window_event, WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::Touch(winit::event::Touch { phase: TouchPhase::Started, .. }));
		if is_pointer_down {
			self.engine_runner.engine.dispatch_page_event(PageEvent::PointerDown);
		}
		// 포인터 잠금: 잠긴 동안 Esc 는 크롬처럼 잠금을 풀고 게임에 넘기지 않는다. (크로미엄 ExclusiveAccessManager::HandleUserKeyEvent)
		// 누름이나 Esc 가 아닌 키 입력이면 거절된 잠금을 다시 건다. (브라우저가 사용자 입력 안에서만 잠금을 받는 것과 같다)
		let is_escape_pressed = matches!(&window_event, WindowEvent::KeyboardInput { event: winit::event::KeyEvent { physical_key: PhysicalKey::Code(winit::keyboard::KeyCode::Escape), state: ElementState::Pressed, .. }, .. });
		if is_escape_pressed && POINTER_LOCK_STATE.with(|pointer_lock_state| pointer_lock_state.borrow().is_locked()) {
			self.release_pointer_lock();
			return;
		}
		let is_key_pressed = matches!(&window_event, WindowEvent::KeyboardInput { event: winit::event::KeyEvent { state: ElementState::Pressed, .. }, .. });
		let is_mouse_pressed = matches!(&window_event, WindowEvent::MouseInput { state: ElementState::Pressed, .. });
		if is_mouse_pressed || (is_key_pressed && !is_escape_pressed) {
			self.retry_pointer_lock();
		}
		match window_event {
			WindowEvent::CloseRequested => {
				event_loop.exit();
			}
			WindowEvent::Resized(physical_size) => {
				let is_window_minimized = self.window_state.as_ref().and_then(|window_state| window_state.window.is_minimized()).unwrap_or(false);
				self.is_minimized = physical_size.width == 0 || physical_size.height == 0 || is_window_minimized;
				self.update_page_visibility();
				self.resize();
				if let Some(window_state) = &self.window_state {
					follow_exclusive_fullscreen(&window_state.window);
				}
				// 전체 화면이 바뀌면 창 크기도 바뀌어 여기로 온다. (맥 초록 단추처럼 운영체제가 바꾼 것도) 실제 상태를 읽어 바뀌었으면 알린다.
				if let Some(window_mode) = get_window_mode(self.window_state.as_ref().map(|window_state| &window_state.window)) {
					self.engine_runner.engine.update_window_mode(window_mode);
				}
			}
			#[cfg(target_os = "windows")]
			WindowEvent::ScaleFactorChanged { inner_size_writer, .. } => {
				if let Some(window_state) = &self.window_state {
					windowswindowplacement::hold_size(&window_state.window, inner_size_writer);
				}
				self.resize();
			}
			#[cfg(not(target_os = "windows"))]
			WindowEvent::ScaleFactorChanged { .. } => {
				self.resize();
			}
			WindowEvent::Focused(is_focused) => {
				// 원본처럼 창이 포커스를 잃으면 누르던 것을 뗀 것으로 넘긴다.
				if !is_focused {
					self.native_frame.release_pressed_input(self.engine_runner.engine);
					// 브라우저처럼 포인터 잠금도 푼다. (포커스가 돌아와도 저절로 다시 잠그지 않는다)
					self.release_pointer_lock();
				}
				#[cfg(target_os = "macos")]
				macexclusivefullscreen::handle_focus(is_focused);
				if let Some(window_state) = &self.window_state {
					if is_focused {
						resume_exclusive_fullscreen(&window_state.window);
					}
					else {
						suspend_exclusive_fullscreen(&window_state.window);
					}
				}
				let page_event = if is_focused {
					PageEvent::Focused
				}
				else {
					PageEvent::Blurred
				};
				self.engine_runner.engine.dispatch_page_event(page_event);
			}
			WindowEvent::Occluded(is_occluded) => {
				if self.is_window_hidden {
					return;
				}
				self.is_occluded = is_occluded;
				self.update_page_visibility();
			}

			WindowEvent::KeyboardInput { event: key_event, .. } => {
				if let PhysicalKey::Code(key_code) = key_event.physical_key {
					let key = convert_key_code_to_code_name(key_code);
					self.native_frame.handle_key(self.engine_runner.engine, &key, key_event.state == ElementState::Pressed);
				}
				self.text_input_state.handle_key_event(&key_event, self.engine_runner.engine.get_input_manager_mut().get_text_input_mut());
			}
			WindowEvent::ModifiersChanged(modifiers) => {
				self.text_input_state.set_modifiers(modifiers.state());
			}
			WindowEvent::Ime(ime) => {
				self.text_input_state.handle_ime_event(ime, self.engine_runner.engine.get_input_manager_mut().get_text_input_mut());
			}
			WindowEvent::CursorMoved { position, .. } => {
				// 마우스 상대 이동량. (크롬처럼 논리 좌표를 정수로 자른 차이, 가운데로 되돌리는 잠금이면 가운데로 옮긴 사건은 빼고 가장자리에 다가가면 다시 옮긴다)
				let window = self.window_state.as_ref().map(|window_state| window_state.window.clone());
				let window_size = window.as_ref().map(|window| read_window_logical_size(window)).unwrap_or((0.0, 0.0));
				let window_scale_factor = window.as_ref().map(|window| window.scale_factor()).unwrap_or(1.0);
				let tolerance = if window_scale_factor.fract() != 0.0 {
					2.0
				}
				else {
					0.5
				};
				let logical_position = (position.x / window_scale_factor, position.y / window_scale_factor);
				let (movement, is_recenter_needed, is_pointer_locked) = POINTER_LOCK_STATE.with(|pointer_lock_state| {
					let mut pointer_lock_state = pointer_lock_state.borrow_mut();
					let (movement, is_recenter_needed) = pointer_lock_state.take_cursor_motion(logical_position, window_size, tolerance);
					(movement, is_recenter_needed, pointer_lock_state.is_locked())
				});
				// 잠긴 동안 입력 위치는 잠근 때 자리에 둔다. (브라우저의 clientX/Y 와 같다)
				if !is_pointer_locked {
					self.native_frame.update_input_position(self.engine_runner.engine, position.x, position.y);
				}
				let mut input_manager = self.engine_runner.engine.get_input_manager_mut();
				if let Some(movement) = movement {
					input_manager.add_mouse_delta(movement.0, movement.1);
				}
				input_manager.set_touch_input(false);
				input_manager.set_last_input_device(InputDevice::Mouse);
				drop(input_manager);
				if is_recenter_needed {
					if let Some(window) = window {
						move_cursor_to_center(&window);
					}
				}
			}
			WindowEvent::CursorLeft { .. } => {
				// 창을 벗어났다 돌아온 첫 이동은 이동량에 넣지 않는다.
				POINTER_LOCK_STATE.with(|pointer_lock_state| {
					pointer_lock_state.borrow_mut().last_cursor_position = None;
				});
			}
			WindowEvent::MouseInput { state, button, .. } => {
				let engine_mouse_button = match button {
					MouseButton::Left => {
						EngineMouseButton::Left
					}
					MouseButton::Right => {
						EngineMouseButton::Right
					}
					MouseButton::Middle => {
						EngineMouseButton::Middle
					}
					_ => {
						return;
					}
				};
				self.native_frame.handle_mouse_button(self.engine_runner.engine, engine_mouse_button, state == ElementState::Pressed);
			}
			WindowEvent::Touch(touch) => {
				self.handle_touch(touch);
			}
			WindowEvent::MouseWheel { delta, .. } => {
				let (delta_x, delta_y) = match delta {
					MouseScrollDelta::LineDelta(line_x, line_y) => {
						(-line_x as f64 * WHEEL_LINE_PIXEL_SIZE, -line_y as f64 * WHEEL_LINE_PIXEL_SIZE)
					}
					MouseScrollDelta::PixelDelta(pixel_delta) => {
						(-pixel_delta.x, -pixel_delta.y)
					}
				};
				self.native_frame.handle_mouse_wheel(self.engine_runner.engine, delta_x, delta_y);
			}
			WindowEvent::RedrawRequested => {
				self.update_frame();
				self.apply_pending_custom_cursor(event_loop);
				if self.engine_runner.engine.is_exit_requested() {
					event_loop.exit();
				}
			}
			_ => {
			}
		}
	}

	//==============================================================================
	/// 장치 이벤트. (상대 잠금 동안 마우스 상대 이동량을 받는다, 맥은 NSEvent deltaX/deltaY 로 크롬 맥과 같은 값)
	//==============================================================================
	fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device_id: DeviceId, device_event: DeviceEvent) {
		if let DeviceEvent::MouseMotion { delta } = device_event {
			let movement = POINTER_LOCK_STATE.with(|pointer_lock_state| pointer_lock_state.borrow_mut().take_relative_motion(delta));
			if let Some(movement) = movement {
				self.engine_runner.engine.get_input_manager_mut().add_mouse_delta(movement.0, movement.1);
			}
		}
	}

	//==============================================================================
	/// 이벤트 루프가 끝남. (플랫폼 서비스와 그래픽 장치가 뒤에서 하던 일을 끝내고, 잠근 포인터를 풀어 둔다, 맥의 잠금은 화면 전체 커서를 묶는다)
	//==============================================================================
	fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
		self.engine_runner.engine.remove_platform_service();
		self.native_frame.prepare_device_exit(&self.engine_runner);
		if let Some(window_state) = &self.window_state {
			let window = window_state.window.clone();
			unlock_pointer(&window);
			leave_exclusive_fullscreen(&window); // X11 은 프로그램이 끝나도 모니터의 해상도를 돌려놓지 않는다.
		}
	}

	//==============================================================================
	/// 이벤트를 다 처리한 뒤. (다음 프레임 요청, 최대 FPS 제한)
	//==============================================================================
	fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
		if self.engine_runner.engine.is_exit_requested() {
			event_loop.exit();
			return;
		}
		let window_state = match &self.window_state {
			Some(window_state) => {
				window_state
			}
			None => {
				return;
			}
		};
		follow_exclusive_fullscreen(&window_state.window);
		// 숨긴 창은 다시 그리기 요청이 오지 않고 수직 동기로 기다리지도 않는다.
		// 그래서 여기서 바로 프레임을 돌고, 최대 FPS 가 없으면 모니터 주사율(모르면 60)로 보일 때와 같은 빠르기를 맞춘다.
		let mut maximum_frame_per_second = self.engine_runner.engine.get_engine_configuration().maximum_frame_per_second;
		if maximum_frame_per_second <= 0.0 {
			if !self.is_window_hidden {
				event_loop.set_control_flow(ControlFlow::Poll);
				window_state.window.request_redraw();
				return;
			}
			let refresh_rate_millihertz = read_current_monitor_mode(&window_state.window).map(|(_, _, refresh_rate)| refresh_rate).filter(|refresh_rate| *refresh_rate > 0).unwrap_or(60000);
			maximum_frame_per_second = refresh_rate_millihertz as f64 / 1000.0;
		}

		// 차례가 된 프레임만 그린다.
		if self.native_frame.take_frame_turn(maximum_frame_per_second) {
			if self.is_window_hidden {
				self.update_frame();
				if self.engine_runner.engine.is_exit_requested() {
					event_loop.exit();
					return;
				}
			}
			else {
				window_state.window.request_redraw();
			}
		}
		event_loop.set_control_flow(ControlFlow::WaitUntil(self.native_frame.get_next_frame_instant()));
	}
}

//==============================================================================
/// 그림 커서 열쇠. (그림 주소, 2 배 그림 주소, 핫스팟, 창 배율이 같으면 같은 커서)
//==============================================================================
fn create_custom_cursor_key(cursor_value: &CursorValue, scale_factor: f64) -> String {
	format!("{}|{}|{}|{}|{}", cursor_value.image_url, cursor_value.image_url_2x, cursor_value.hotspot_x, cursor_value.hotspot_y, scale_factor)
}

//==============================================================================
/// 그림 파일로 winit 커서 원본 만들기. (1 배 그림 기준 핫스팟)
/// - 맥: winit 이 그림의 픽셀 수를 그대로 포인트 크기로 쓰므로 1 배 그림 그대로.
/// - 윈도우, 리눅스: 그림의 픽셀 수가 화면 픽셀 수라 창 배율만큼 늘인다. 배율이 1 보다 크고 2 배 그림이 있으면 그것을 맞춰 쓰고 핫스팟도 배율만큼 옮긴다.
///   (브라우저가 그림 커서를 기기 배율로 늘이는 것과 같은 크기)
//==============================================================================
fn create_custom_cursor_source(image_path: &std::path::Path, image_path_2x: Option<&std::path::Path>, hotspot_x: f64, hotspot_y: f64, scale_factor: f64) -> Result<winit::window::CustomCursorSource, String> {
	let cursor_scale = if cfg!(target_os = "macos") {
		1.0
	}
	else {
		scale_factor.max(1.0)
	};
	let (source_path, source_scale) = match image_path_2x {
		Some(image_path_2x) if cursor_scale > 1.0 => {
			(image_path_2x, 2.0)
		}
		_ => {
			(image_path, 1.0)
		}
	};
	let image_bytes = std::fs::read(source_path).map_err(|error| format!("{} ({})", error, source_path.display()))?;
	crate::base::platform::record_loaded_file(&source_path.to_string_lossy(), image_bytes.len() as u64);
	let (source_width, source_height, source_pixels) = crate::core::image::Image::decode_straight_pixels(&image_bytes).map_err(|error| format!("{} ({})", error, source_path.display()))?;
	let source_image = image::RgbaImage::from_raw(source_width, source_height, source_pixels).ok_or_else(|| format!("그림 크기가 틀렸다 ({})", source_path.display()))?;
	let base_width = source_image.width() as f64 / source_scale;
	let base_height = source_image.height() as f64 / source_scale;
	let cursor_width = ((base_width * cursor_scale).round() as u32).max(1);
	let cursor_height = ((base_height * cursor_scale).round() as u32).max(1);
	let cursor_image = if cursor_width == source_image.width() && cursor_height == source_image.height() {
		source_image
	}
	else {
		image::imageops::resize(&source_image, cursor_width, cursor_height, image::imageops::FilterType::Triangle)
	};
	let cursor_hotspot_x = ((hotspot_x * cursor_scale).round().max(0.0) as u32).min(cursor_width - 1);
	let cursor_hotspot_y = ((hotspot_y * cursor_scale).round().max(0.0) as u32).min(cursor_height - 1);
	CustomCursor::from_rgba(cursor_image.into_raw(), cursor_width as u16, cursor_height as u16, cursor_hotspot_x as u16, cursor_hotspot_y as u16).map_err(|error| error.to_string())
}

//==============================================================================
/// winit 키를 원본 KeyboardEvent.code 이름으로. (winit 이름이 W3C 와 같아 그대로 쓰고, 다른 셋만 바꾼다)
/// - 윈도우 키(커맨드 키): winit SuperLeft, SuperRight → W3C MetaLeft, MetaRight
/// - W3C 의 옛 Super 키: winit Meta → Super
//==============================================================================
fn convert_key_code_to_code_name(key_code: winit::keyboard::KeyCode) -> String {
	match key_code {
		winit::keyboard::KeyCode::SuperLeft => {
			String::from("MetaLeft")
		}
		winit::keyboard::KeyCode::SuperRight => {
			String::from("MetaRight")
		}
		winit::keyboard::KeyCode::Meta => {
			String::from("Super")
		}
		_ => {
			format!("{:?}", key_code)
		}
	}
}

//==============================================================================
/// 창을 숨기고 돌지. (찍기 모드 VANILLA_CAPTURE_PATH 면 숨긴다. VANILLA_CAPTURE_SHOW_WINDOW=1 이면 보인다)
/// - 검증 도구가 예제를 찍을 때 사용자 화면에 창이 뜨지 않게 한다. 맥은 독 아이콘과 포커스도 가져가지 않는다.
//==============================================================================
fn is_capture_window_hidden() -> bool {
	if std::env::var("VANILLA_CAPTURE_PATH").is_err() {
		return false;
	}
	std::env::var("VANILLA_CAPTURE_SHOW_WINDOW").map(|value| value != "1").unwrap_or(true)
}

//==============================================================================
/// GL 설정 고르기. (스텐실 8 비트 이상, 멀티샘플은 바라는 수에 가까운 것, 그 수를 넘으면 작은 쪽. 바라는 수가 2 보다 작으면 표본이 가장 적은 것)
//==============================================================================
fn pick_config(configs: Box<dyn Iterator<Item = Config> + '_>, window_sample_count: u8) -> Config {
	let is_antialias = window_sample_count >= 2;
	let config_list: Vec<Config> = configs.collect();
	let mut best_config: Option<Config> = None;
	for config in config_list.iter() {
		if config.stencil_size() < 8 {
			continue;
		}
		let sample_count = config.num_samples();
		let is_better = match &best_config {
			None => {
				true
			}
			Some(current_config) => {
				let current_sample_count = current_config.num_samples();
				if !is_antialias {
					sample_count < current_sample_count
				}
				else if sample_count <= window_sample_count {
					current_sample_count > window_sample_count || sample_count > current_sample_count
				}
				else {
					current_sample_count > window_sample_count && sample_count < current_sample_count
				}
			}
		};
		if is_better {
			best_config = Some(config.clone());
		}
	}
	match best_config {
		Some(best_config) => {
			best_config
		}
		None => {
			config_list.into_iter().next().expect("GL 설정이 하나도 없습니다")
		}
	}
}

//==============================================================================
/// 창 아이콘 읽기. (PNG, 스트레이트 알파)
//==============================================================================
fn load_window_icon(icon_path: &std::path::Path) -> Result<Icon, String> {
	let icon_bytes = std::fs::read(icon_path).map_err(|error| format!("창 아이콘 읽기 실패 ({}): {}", icon_path.display(), error))?;
	let icon_image = image::load_from_memory(&icon_bytes).map_err(|error| format!("창 아이콘 해석 실패: {}", error))?.to_rgba8();
	let icon_width = icon_image.width();
	let icon_height = icon_image.height();
	Icon::from_rgba(icon_image.into_raw(), icon_width, icon_height).map_err(|error| format!("창 아이콘 생성 실패: {}", error))
}


//==============================================================================
/// 사용자가 선호하는 언어 목록. (앞선 것부터, sys-locale)
/// - 윈도우 GetUserPreferredUILanguages, 맥 CFLocaleCopyPreferredLanguages, 리눅스 LANGUAGE(콜론으로 여럿) → LC_ALL → LC_MESSAGES → LANG.
//==============================================================================
pub(crate) fn read_language_tag_list() -> Vec<String> {
	sys_locale::get_locales().collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 모니터의 해상도 목록이 차례대로이고, 고른 것에 맞는 것을 찾는지.
	//==============================================================================
	#[test]
	fn monitor_modes_are_sorted_and_found() {
		let mode_list = vec![(1280, 720, 60000, 32), (1920, 1080, 59940, 32), (1920, 1080, 144000, 16), (1920, 1080, 144000, 32), (1920, 1080, 60000, 32), (1920, 1200, 60000, 32)];
		let sorted_list: Vec<_> = sort_monitor_modes(mode_list.clone()).into_iter().map(|monitor_mode| (monitor_mode.width, monitor_mode.height, monitor_mode.refresh_rate)).collect();
		assert_eq!(sorted_list, [(1920, 1200, 60.0), (1920, 1080, 144.0), (1920, 1080, 60.0), (1920, 1080, 59.94), (1280, 720, 60.0)]);
		let find = |width, height, refresh_rate| find_monitor_mode(&mode_list, MonitorMode { width, height, refresh_rate });
		assert_eq!(find(1920, 1080, 60.0), Some(4));
		assert_eq!(find(1920, 1080, 59.94), Some(1));
		assert_eq!(find(1920, 1080, 0.0), Some(3));
		assert_eq!(find(1920, 1080, 120.0), Some(3));
		assert_eq!(find(1600, 900, 60.0), None);
		// 흉내 내는 목록: 모니터가 알려 준 것과 흔한 것 가운데 지금보다 크지 않은 것, 주사율은 지금의 것.
		let emulated_list = sort_monitor_modes(create_emulated_mode_list((1920, 1200, 59950), [(1920, 1200), (2560, 1600), (1500, 1000)].into_iter()));
		assert!(emulated_list.iter().all(|monitor_mode| monitor_mode.width <= 1920 && monitor_mode.height <= 1200 && monitor_mode.refresh_rate == 59.95));
		assert_eq!((emulated_list[0].width, emulated_list[0].height), (1920, 1200));
		for size in [(1920, 1080), (1500, 1000), (1280, 720)] {
			assert_eq!(emulated_list.iter().filter(|monitor_mode| (monitor_mode.width, monitor_mode.height) == size).count(), 1);
		}
	}

	//==============================================================================
	/// 그래픽 장치의 이름: 없거나 opengl 이면 바로 부르고, 이름이 없고 맡긴 장치가 있으면 그것이고, 모르는 이름이면 받는 값을 말한다.
	//==============================================================================
	#[test]
	fn graphics_device_names_are_checked() {
		assert_eq!([None, Some(""), Some("opengl")].map(|name| read_device_choice(name, false)), [Ok(DeviceChoice::OpenGl), Ok(DeviceChoice::OpenGl), Ok(DeviceChoice::OpenGl)]);
		assert_eq!([None, Some(""), Some("opengl")].map(|name| read_device_choice(name, true)), [Ok(DeviceChoice::Installed), Ok(DeviceChoice::Installed), Ok(DeviceChoice::OpenGl)]);
		for is_installed in [false, true] {
			assert_eq!(read_device_choice(Some("opengl-explicit"), is_installed), Ok(DeviceChoice::ExplicitOpenGl));
			assert_eq!(read_device_choice(Some("null"), is_installed), Ok(DeviceChoice::Null));
		}
		// 셰이더를 적을 때는 OpenGL 만 끼운 길로 옮긴다.
		for device_choice in [DeviceChoice::OpenGl, DeviceChoice::ExplicitOpenGl, DeviceChoice::Null, DeviceChoice::Installed] {
			assert_eq!(read_recorded_choice(device_choice, false), device_choice);
			assert_eq!(read_recorded_choice(device_choice, true), if device_choice == DeviceChoice::OpenGl { DeviceChoice::ExplicitOpenGl } else { device_choice });
		}
		assert_eq!(read_device_choice(Some("metal"), true), Err(String::from("VANILLA_GRAPHICS_DEVICE 의 값 'metal' 을 모릅니다. 받는 값은 opengl, opengl-explicit, null 입니다.")));
	}

	//==============================================================================
	/// 포인터 잠금 걸기: 보이는 창이 포커스를 쥐었을 때만 건다. 숨긴 창은 포커스를 쥐어도, 운영체제가 숨었다고 알리면 엔진이 보였어도 걸지 않는다.
	//==============================================================================
	#[test]
	fn pointer_lock_requires_shown_focused_window() {
		assert!(!PointerLockState::new().is_window_shown);
		assert!(is_pointer_lock_allowed(true, Some(true), true));
		assert!(is_pointer_lock_allowed(true, None, true));
		assert!(!is_pointer_lock_allowed(false, Some(true), true));
		assert!(!is_pointer_lock_allowed(false, None, true));
		assert!(!is_pointer_lock_allowed(true, Some(false), true));
		assert!(!is_pointer_lock_allowed(true, Some(true), false));
		assert!(!is_pointer_lock_allowed(false, Some(false), false));
	}

	//==============================================================================
	/// 마우스 이동량: 잠기지 않았으면 크롬처럼 논리 좌표를 정수로 자른 차이, 첫 이동과 창을 벗어났다 돌아온 첫 이동은 없음.
	//==============================================================================
	#[test]
	fn pointer_lock_unlocked_motion_is_truncated_difference() {
		let mut pointer_lock_state = PointerLockState::new();
		let window_size = (800.0, 600.0);
		assert_eq!(pointer_lock_state.take_cursor_motion((100.7, 50.2), window_size, 0.5), (None, false));
		assert_eq!(pointer_lock_state.take_cursor_motion((103.2, 49.9), window_size, 0.5), (Some((3.0, -1.0)), false));
		assert_eq!(pointer_lock_state.take_cursor_motion((103.9, 49.1), window_size, 0.5), (Some((0.0, 0.0)), false));
		pointer_lock_state.last_cursor_position = None;
		assert_eq!(pointer_lock_state.take_cursor_motion((10.0, 10.0), window_size, 0.5), (None, false));
		assert_eq!(pointer_lock_state.take_relative_motion((5.0, 5.0)), None);
	}

	//==============================================================================
	/// 가운데로 되돌리는 잠금: 가장자리 띠(15 퍼센트)에 들면 옮기라 하고, 옮긴 자리로 오는 사건은 빼며, 그 앞에 쌓인 사건은 앞 위치와의 차이다.
	//==============================================================================
	#[test]
	fn pointer_lock_recenter_skips_synthetic_move() {
		let mut pointer_lock_state = PointerLockState::new();
		pointer_lock_state.mode = PointerLockMode::Recenter;
		let window_size = (800.0, 600.0);
		pointer_lock_state.last_cursor_position = Some((400.0, 300.0));
		assert_eq!(pointer_lock_state.take_cursor_motion((500.0, 310.0), window_size, 0.5), (Some((100.0, 10.0)), false));
		assert_eq!(pointer_lock_state.take_cursor_motion((690.0, 310.0), window_size, 0.5), (Some((190.0, 0.0)), true));
		pointer_lock_state.synthetic_move_position = Some((400.0, 300.0));
		assert_eq!(pointer_lock_state.take_cursor_motion((695.0, 312.0), window_size, 0.5), (Some((5.0, 2.0)), true));
		assert_eq!(pointer_lock_state.take_cursor_motion((400.0, 300.0), window_size, 0.5), (None, false));
		assert_eq!(pointer_lock_state.synthetic_move_position, None);
		assert_eq!(pointer_lock_state.take_cursor_motion((398.0, 301.0), window_size, 0.5), (Some((-2.0, 1.0)), false));
		pointer_lock_state.synthetic_move_position = Some((400.0, 300.0));
		assert_eq!(pointer_lock_state.take_cursor_motion((401.5, 298.5), window_size, 2.0), (None, false));
		assert!(is_near_window_border((50.0, 300.0), window_size));
		assert!(is_near_window_border((400.0, 590.0), window_size));
		assert!(!is_near_window_border((400.0, 300.0), window_size));
	}

	//==============================================================================
	/// 상대 잠금: 운영체제 이동량을 가상 위치에 더해 정수로 자른 차이를 넘기고(크롬 맥), 잠글 때 커서를 옮겼으면 첫 이동을 버린다. 커서 이동은 이동량에 넣지 않는다.
	//==============================================================================
	#[test]
	fn pointer_lock_relative_motion_accumulates_like_chrome() {
		let mut pointer_lock_state = PointerLockState::new();
		pointer_lock_state.mode = PointerLockMode::Relative;
		pointer_lock_state.virtual_position = (100.0, 100.0);
		pointer_lock_state.is_next_relative_motion_suppressed = true;
		assert_eq!(pointer_lock_state.take_relative_motion((250.0, 0.0)), None);
		assert_eq!(pointer_lock_state.take_relative_motion((0.4, -0.4)), Some((0.0, -1.0)));
		assert_eq!(pointer_lock_state.take_relative_motion((0.4, -0.4)), Some((0.0, 0.0)));
		assert_eq!(pointer_lock_state.take_relative_motion((0.4, -0.4)), Some((1.0, -1.0)));
		assert_eq!(pointer_lock_state.take_relative_motion((-3.0, 2.0)), Some((-3.0, 2.0)));
		assert_eq!(pointer_lock_state.take_cursor_motion((300.0, 300.0), (800.0, 600.0), 0.5), (None, false));
		assert!(pointer_lock_state.is_locked());
	}

	//==============================================================================
	/// 그림 커서 원본은 그림 파일로 만들고(창 배율과 2 배 그림, 핫스팟은 그림 안으로), 없는 파일은 오류다.
	//==============================================================================
	#[test]
	fn custom_cursor_source_from_image_file() {
		let image_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/atlas/icons.png");
		assert!(create_custom_cursor_source(&image_path, None, 4.0, 4.0, 1.0).is_ok());
		assert!(create_custom_cursor_source(&image_path, Some(&image_path), 4000.0, 4.0, 1.5).is_ok());
		let missing_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/missing_cursor.png");
		assert!(create_custom_cursor_source(&missing_path, None, 0.0, 0.0, 1.0).is_err());
		let cursor_value = CursorValue {
			css_value: String::new(),
			fallback_name: String::from("pointer"),
			image_url: String::from("cursor.png"),
			image_url_2x: String::new(),
			hotspot_x: 1.0,
			hotspot_y: 2.0,
		};
		assert_ne!(create_custom_cursor_key(&cursor_value, 1.0), create_custom_cursor_key(&cursor_value, 2.0));
	}

	//==============================================================================
	/// winit 키는 W3C code 이름으로 넣는다. (윈도우 키는 MetaLeft, MetaRight)
	//==============================================================================
	#[test]
	fn key_code_becomes_code_name() {
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::SuperLeft), crate::core::inputmanager::KeyCode::META);
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::SuperRight), "MetaRight");
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::NumpadAdd), crate::core::inputmanager::KeyCode::NUMPAD_ADD);
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::Backquote), crate::core::inputmanager::KeyCode::BACKQUOTE);
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::AudioVolumeUp), crate::core::inputmanager::KeyCode::AUDIOVOLUMEUP);
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::AudioVolumeMute), crate::core::inputmanager::KeyCode::AUDIOMUTE);
		assert_eq!(convert_key_code_to_code_name(winit::keyboard::KeyCode::MediaPlayPause), crate::core::inputmanager::KeyCode::AUDIOPLAY);
	}

	//==============================================================================
	/// 힙 사용량은 맥, 윈도우, 리눅스(glibc)에서 읽히고, 쓰는 중인 것이 잡아 둔 것보다 크지 않다.
	//==============================================================================
	#[test]
	#[cfg(any(target_os = "macos", target_os = "windows", all(target_os = "linux", target_env = "gnu")))]
	fn heap_usage_is_read() {
		let held_bytes = vec![7u8; 1 << 20];
		let (used_heap_size, total_heap_size) = read_heap_usage().expect("heap usage");
		assert!(used_heap_size >= held_bytes.len() as f64);
		assert!(used_heap_size <= total_heap_size);
	}

	//==============================================================================
	/// 처음 창 크기: window_size 가 있으면 켠 단위대로(물리 픽셀은 반올림), 없으면 기준 해상도를 늘 논리 크기로.
	//==============================================================================
	#[test]
	fn window_inner_size_follows_configured_unit() {
		let reference_resolution_size = Vector2::create(1280.0, 720.0);
		assert_eq!(create_window_inner_size(Vector2::create(1600.0, 900.0), false, reference_resolution_size), winit::dpi::Size::Logical(LogicalSize::new(1600.0, 900.0)));
		assert_eq!(create_window_inner_size(Vector2::create(2560.4, 1439.6), true, reference_resolution_size), winit::dpi::Size::Physical(winit::dpi::PhysicalSize::new(2560, 1440)));
		assert_eq!(create_window_inner_size(Vector2::zero(), true, reference_resolution_size), winit::dpi::Size::Logical(LogicalSize::new(1280.0, 720.0)));
	}
}
