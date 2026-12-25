//==============================================================================
//! 게임패드 관리자.
//! - 원본 core/gamepadmanager.js 를 옮겼다. 공개 이름(GamepadButtonCode, GamepadAnalogStickCode, GamepadTriggerCode,
//!   connect, disconnect, set_callback, update_all_gamepads, is_button_pressed, get_button_value, get_axis_value,
//!   get_all_connected_gamepads, get_connected_gamepad_count, get_connected_gamepad)과 갱신 규칙은 원본 그대로다.
//!   (값은 소수점 둘째 자리로 반올림, 축은 0.01 넘게 바뀔 때만 받기, 아날로그 값은 0 보다 클 때만 알리기, 로그 문구)
//! - 원본은 navigator.getGamepads() 를 읽는다. 여기서는 갈래마다 읽개 하나(platform::gamepadreader)가 같은 W3C Standard Gamepad 꼴
//!   (버튼 0~16, 축 0~3, 축 Y 는 아래가 양수)의 Gamepad 목록을 주고, 갱신 규칙은 이 파일이 같이 돌린다.
//!   - 웹(platform/web/gamepadreader.rs): 원본처럼 navigator.getGamepads() 를 직접 읽는다. 연결과 해제는 gamepadconnected / gamepaddisconnected 로 받는다.
//!   - 데스크탑(platform/desktop/gamepadreader.rs): gilrs 가 OS 입력을 읽는다. 표준에 없는 단추와 축은 처음 움직인 뒤에 표준 뒤로 붙고, 그러면 그 패드의 상태 칸도 늘린다.
//!     플레이스테이션 패드의 터치패드 단추, 장치 이름 꼴, 맥의 진동도 거기 적었다.
//!   - 바깥(platform/external/gamepadreader.rs): 끼운 플랫폼의 read_gamepad_list 를 읽는다.
//! - 원본과 다른 점:
//!   - Gamepad.index 는 데스크탑에서는 처음 붙은 순서로 0 부터이고, 웹은 브라우저 index, 바깥은 플랫폼이 준 목록의 자리다.
//!   - Gamepad.id 는 웹에서는 브라우저 id 그대로, 데스크탑에서는 크롬 꼴 "이름 (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)" 이고, 바깥은 플랫폼이 준 이름이다.
//!   - 콜백의 button 값은 bool 대신 1.0(눌림) / 0.0(뗌) 이다.
//!   - 읽개(데스크탑은 gilrs, 웹은 연결 리스너)는 처음 부를 때(갱신, 진동, 패드 목록 읽기) 만든다. (부르지 않는 엔진과 시험에서는 장치를 열지 않는다)
//! - get_all_connected_gamepads / get_connected_gamepad 는 원본 navigator.getGamepads() 처럼 부를 때 그 자리에서 읽은 사본을 돌려준다(&self). (데스크탑은 gilrs 사건을 비워 지금 상태,
//!   그 사이의 연결과 해제는 다음 갱신이 받는다) update_all_gamepads_with_list 로 목록을 넣은 관리자(시험, 다른 입력원)는 넣은 목록을 돌려준다.
//!   - 더한 것: set_log_enabled (로그 켜고 끄기),
//!     update_all_gamepads_with_list (장치 없이 목록을 넣는 길. 시험이나 다른 입력원)
//!   - 배터리 정보는 원본에 없어 옮기지 않는다.
//!   - 단추와 축이 바뀔 때마다 찍는 로그는 원본처럼 set_input_log_enabled 로 켜고, 기본은 끔이다. set_log_enabled 는 연결과 해제를 포함한 모든 로그의 큰 스위치다.
//!   - GamepadKind, read_gamepad_kind: 패드 이름으로 종류(엑스박스, 플레이스테이션, 닌텐도, 그 밖)를 가른다. get_active_gamepad_id 는 마지막 갱신에 단추를 누르거나 축을 크게 기울인 패드다.
//!   - vibrate(strong_magnitude, weak_magnitude, seconds): 연결된 패드를 모두 떤다. 데스크탑은 gilrs force feedback 과 맥의 CoreHaptics, 웹은 vibrationActuator 의 dual-rumble,
//!     바깥은 플랫폼의 vibrate_gamepads 다. (macOS 는 길이나 세기가 0 이면 앞 진동을 멈춘다) 첫 갱신(tick) 전에 불러도 그 자리에서 읽개를 만들어 떤다. (원본처럼)
//==============================================================================
use crate::platform::gamepadreader::GamepadReader;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// W3C Standard Gamepad 의 버튼 수. (0~16)
pub(crate) const STANDARD_BUTTON_COUNT: usize = 17;
/// W3C Standard Gamepad 의 축 수. (0~3)
pub(crate) const STANDARD_AXIS_COUNT: usize = 4;
/// 축 변화를 받는 최소 폭. (원본: 미세한 떨림을 거르려 0.01 넘는 변화만 받는다)
const AXIS_CHANGE_THRESHOLD: f64 = 0.01;

//==============================================================================
/// 게임패드 아날로그 스틱 식별자. (W3C Standard Gamepad 매핑 규격)
/// - 값은 Gamepad.axes 의 번호이고 get_axis_value 의 axis_index 로 쓴다.
///
/// # 예제
/// 왼쪽 스틱 축 읽기
/// ```rust
/// use vanilla::{Gamepad, GamepadAnalogStickCode, GamepadManager};
///
/// let mut gamepad_manager = GamepadManager::new();
/// gamepad_manager.set_log_enabled(false);
/// let mut gamepad = Gamepad::create(0, "Test Pad");
/// gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.75;
/// gamepad.axes[GamepadAnalogStickCode::LEFT_Y] = -1.0;
/// gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad)]);
/// assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_X), 0.75);
/// assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_Y), -1.0);
/// assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::RIGHT_X), 0.0);
/// ```
//==============================================================================
pub struct GamepadAnalogStickCode;

impl GamepadAnalogStickCode {
	/// 왼쪽 스틱 가로 축. (-1 왼쪽 ~ 1 오른쪽)
	pub const LEFT_X: usize = 0;
	/// 왼쪽 스틱 세로 축. (-1 위 ~ 1 아래)
	pub const LEFT_Y: usize = 1;
	/// 오른쪽 스틱 가로 축. (-1 왼쪽 ~ 1 오른쪽)
	pub const RIGHT_X: usize = 2;
	/// 오른쪽 스틱 세로 축. (-1 위 ~ 1 아래)
	pub const RIGHT_Y: usize = 3;
}

//==============================================================================
/// 게임패드 트리거 식별자. (W3C Standard Gamepad 매핑 규격)
/// - 값은 버튼 번호다. (GamepadButtonCode::L2, R2 와 같다) 아날로그 값은 get_button_value 로 읽는다.
///
/// # 예제
/// 오른쪽 트리거를 반쯤 당긴 값 읽기
/// ```rust
/// use vanilla::{Gamepad, GamepadButton, GamepadButtonCode, GamepadManager, GamepadTriggerCode};
///
/// let mut gamepad_manager = GamepadManager::new();
/// gamepad_manager.set_log_enabled(false);
/// let mut gamepad = Gamepad::create(0, "Test Pad");
/// gamepad.buttons[GamepadTriggerCode::R2] = GamepadButton { pressed: true, value: 0.5 };
/// gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad)]);
/// assert!(gamepad_manager.is_button_pressed(0, GamepadTriggerCode::R2));
/// assert_eq!(gamepad_manager.get_button_value(0, GamepadTriggerCode::R2), 0.5);
/// assert_eq!(GamepadTriggerCode::L2, GamepadButtonCode::L2);
/// ```
//==============================================================================
pub struct GamepadTriggerCode;

impl GamepadTriggerCode {
	/// 왼쪽 트리거. (버튼 6번, 값 0 ~ 1)
	pub const L2: usize = 6;
	/// 오른쪽 트리거. (버튼 7번, 값 0 ~ 1)
	pub const R2: usize = 7;
}

//==============================================================================
/// 게임패드 버튼 식별자. (W3C Standard Gamepad 매핑 규격)
/// - 값은 Gamepad.buttons 의 번호이고 is_button_pressed 들의 button_index 로 쓴다. 앞면 버튼은 자리로 정한다. (아래 0, 오른쪽 1, 왼쪽 2, 위 3)
///
/// # 예제
/// 두 번 갱신하며 방금 눌림과 눌린 채 가르기
/// ```rust
/// use vanilla::{Gamepad, GamepadButton, GamepadButtonCode, GamepadManager};
///
/// let mut gamepad_manager = GamepadManager::new();
/// gamepad_manager.set_log_enabled(false);
/// let mut gamepad = Gamepad::create(0, "Test Pad");
/// gamepad.buttons[GamepadButtonCode::A_CROSS] = GamepadButton { pressed: true, value: 1.0 };
/// gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
/// assert!(gamepad_manager.is_button_just_pressed(0, GamepadButtonCode::A_CROSS));
/// gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad)]);
/// assert!(gamepad_manager.is_button_pressed(0, GamepadButtonCode::A_CROSS));
/// assert!(!gamepad_manager.is_button_just_pressed(0, GamepadButtonCode::A_CROSS));
/// assert!(!gamepad_manager.is_button_pressed(0, GamepadButtonCode::B_CIRCLE));
/// ```
//==============================================================================
pub struct GamepadButtonCode;

impl GamepadButtonCode {
	/// 앞면 버튼.
	pub const A_CROSS: usize = 0;
	/// 앞면 오른쪽 버튼. (엑스박스 B, 플레이스테이션 동그라미)
	pub const B_CIRCLE: usize = 1;
	/// 앞면 왼쪽 버튼. (엑스박스 X, 플레이스테이션 네모)
	pub const X_SQUARE: usize = 2;
	/// 앞면 위쪽 버튼. (엑스박스 Y, 플레이스테이션 세모)
	pub const Y_TRIANGLE: usize = 3;

	/// 범퍼.
	pub const L1: usize = 4;
	/// 오른쪽 범퍼.
	pub const R1: usize = 5;

	/// 트리거. (버튼으로도 인식됨)
	pub const L2: usize = 6;
	/// 오른쪽 트리거. (값 0 ~ 1)
	pub const R2: usize = 7;

	/// 시스템.
	pub const SHARE_VIEW: usize = 8;
	/// 오른쪽 시스템 버튼. (엑스박스 메뉴, 플레이스테이션 옵션)
	pub const OPTIONS_MENU: usize = 9;

	/// 스틱 누름.
	pub const L3: usize = 10;
	/// 오른쪽 스틱 누름.
	pub const R3: usize = 11;

	/// 십자키.
	pub const DPAD_UP: usize = 12;
	/// 십자키 아래.
	pub const DPAD_DOWN: usize = 13;
	/// 십자키 왼쪽.
	pub const DPAD_LEFT: usize = 14;
	/// 십자키 오른쪽.
	pub const DPAD_RIGHT: usize = 15;

	/// 가운데.
	pub const HOME_PS: usize = 16;
	/// 플레이스테이션 터치패드 누름. (표준 17개 뒤의 버튼, 듀얼쇼크4와 듀얼센스만)
	pub const TOUCHPAD: usize = 17;
}

//==============================================================================
/// 게임패드 종류. (단추 안내를 그 패드의 표기로 보일 때 쓴다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadKind {
	/// 엑스박스 패드. (이름에 045e, xbox, xinput, microsoft)
	Xbox,
	/// 플레이스테이션 패드. (이름에 054c, playstation, dualshock, dualsense, sony)
	PlayStation,
	/// 닌텐도 패드. (이름에 057e, nintendo, joy-con, pro controller)
	Nintendo,
	/// 그 밖. (이름으로 가르지 못한 패드)
	Other,
}

/// 패드 이름(Gamepad.id)에 이것이 있으면 그 종류다. (소문자, 브라우저와 데스크탑 id 의 USB 제조사 번호와 흔한 이름)
const PLAYSTATION_GAMEPAD_ID_PARTS: [&str; 5] = ["054c", "playstation", "dualshock", "dualsense", "sony"];
const NINTENDO_GAMEPAD_ID_PARTS: [&str; 4] = ["057e", "nintendo", "joy-con", "pro controller"];
const XBOX_GAMEPAD_ID_PARTS: [&str; 4] = ["045e", "xbox", "xinput", "microsoft"];
/// 축이 이만큼 넘게 기울면 그 패드를 쓴 것으로 본다. (가운데의 떨림으로 마지막 장치가 바뀌지 않게)
const GAMEPAD_ACTIVE_AXIS_THRESHOLD: f64 = 0.5;

//==============================================================================
/// 패드 이름으로 종류 가르기. (플레이스테이션 054c, 닌텐도 057e, 엑스박스 045e 와 이름, 모르면 Other)
/// - 대소문자를 가리지 않고 플레이스테이션, 닌텐도, 엑스박스 차례로 본다.
///
/// # 인자
/// - `gamepad_id`: 패드 이름. (Gamepad.id)
///
/// # 돌려줌
/// 이름에 든 제조사 번호나 흔한 이름으로 가른 종류. 맞는 것이 없으면 Other.
///
/// # 예제
/// 브라우저와 데스크탑 꼴 이름 가르기
/// ```rust
/// use vanilla::{read_gamepad_kind, GamepadKind};
///
/// let dual_sense_id = "DualSense Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)";
/// assert_eq!(read_gamepad_kind(dual_sense_id), GamepadKind::PlayStation);
/// assert_eq!(read_gamepad_kind("Xbox 360 Controller (XInput STANDARD GAMEPAD)"), GamepadKind::Xbox);
/// assert_eq!(read_gamepad_kind("Steam Virtual Gamepad"), GamepadKind::Other);
/// ```
//==============================================================================
pub fn read_gamepad_kind(gamepad_id: &str) -> GamepadKind {
	let lower_case_id = gamepad_id.to_lowercase();
	let kind_part_list: [(GamepadKind, &[&str]); 3] = [
		(GamepadKind::PlayStation, &PLAYSTATION_GAMEPAD_ID_PARTS),
		(GamepadKind::Nintendo, &NINTENDO_GAMEPAD_ID_PARTS),
		(GamepadKind::Xbox, &XBOX_GAMEPAD_ID_PARTS),
	];
	for (gamepad_kind, id_parts) in kind_part_list.iter() {
		for id_part in id_parts.iter() {
			if lower_case_id.contains(id_part) {
				return *gamepad_kind;
			}
		}
	}
	GamepadKind::Other
}

//==============================================================================
/// 입력 종류. (원본 콜백의 input_type 문자열 "button" / "value" / "axis")
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadInputType {
	/// 눌림 변화. (값은 1.0 눌림, 0.0 뗌)
	Button,
	/// 버튼 아날로그 값 변화. (0 보다 클 때만 온다)
	Value,
	/// 스틱 축 값 변화.
	Axis,
}

/// 입력 콜백. (gamepad_index, input_type, input_index, value)
pub type GamepadInputCallback = Box<dyn FnMut(usize, GamepadInputType, usize, f64)>;

//==============================================================================
/// 게임패드 버튼 하나. (W3C GamepadButton)
///
/// # 예제
/// 패드 사본의 버튼 바꾸기
/// ```rust
/// use vanilla::{Gamepad, GamepadButton, GamepadButtonCode};
///
/// let mut gamepad = Gamepad::create(0, "Test Pad");
/// assert!(!gamepad.buttons[GamepadButtonCode::L2].pressed);
/// gamepad.buttons[GamepadButtonCode::L2] = GamepadButton { pressed: true, value: 0.4 };
/// assert_eq!(gamepad.buttons[GamepadButtonCode::L2].value, 0.4);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadButton {
	/// 눌렸는지.
	pub pressed: bool,
	/// 값. (0.0 ~ 1.0, 트리거는 아날로그)
	pub value: f64,
}

//==============================================================================
/// 게임패드 하나의 사본. (W3C Gamepad, navigator.getGamepads() 가 주는 것과 같은 꼴)
///
/// # 예제
/// 패드를 만들어 연결된 패드 목록에서 읽기
/// ```rust
/// use vanilla::{read_gamepad_kind, Gamepad, GamepadKind, GamepadManager};
///
/// let gamepad = Gamepad::create(1, "Xbox Wireless Controller");
/// assert_eq!(gamepad.buttons.len(), 17);
/// assert_eq!(gamepad.axes.len(), 4);
/// assert!(gamepad.connected);
/// assert_eq!(read_gamepad_kind(&gamepad.id), GamepadKind::Xbox);
///
/// let mut gamepad_manager = GamepadManager::new();
/// gamepad_manager.set_log_enabled(false);
/// gamepad_manager.update_all_gamepads_with_list(vec![None, Some(gamepad)]);
/// let connected_gamepad = gamepad_manager.get_connected_gamepad(0);
/// assert_eq!(connected_gamepad.map(|gamepad| gamepad.index), Some(1));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct Gamepad {
	/// 하드웨어 식별 번호. (is_button_pressed 들의 gamepad_index)
	pub index: usize,
	/// 장치 이름.
	pub id: String,
	/// 연결되어 있는지.
	pub connected: bool,
	/// 버튼 목록. (GamepadButtonCode 순서)
	pub buttons: Vec<GamepadButton>,
	/// 축 목록. (GamepadAnalogStickCode 순서, -1.0 ~ 1.0)
	pub axes: Vec<f64>,
}

impl Gamepad {
	//==============================================================================
	/// 생성. (버튼 17개는 뗀 상태, 축 4개는 0)
	///
	/// # 인자
	/// - `index`: 하드웨어 식별 번호. (update_all_gamepads_with_list 에 넘기는 목록의 번호와 같게)
	/// - `id`: 장치 이름.
	///
	/// # 돌려줌
	/// 연결된(connected 가 true) 패드 사본.
	//==============================================================================
	pub fn create(index: usize, id: &str) -> Gamepad {
		Gamepad {
			index,
			id: id.to_string(),
			connected: true,
			buttons: vec![GamepadButton { pressed: false, value: 0.0 }; STANDARD_BUTTON_COUNT],
			axes: vec![0.0; STANDARD_AXIS_COUNT],
		}
	}
}

//==============================================================================
/// 버튼 하나의 마지막 상태. (원본 { pressed, value })
//==============================================================================
#[derive(Clone, Copy)]
struct GamepadButtonState {
	pressed: bool,
	value: f64,
	/// 지난 갱신의 눌림. (러스트 판에서 더한 Just 판정용)
	previous_pressed: bool,
}

//==============================================================================
/// 게임패드 하나의 마지막 상태. (원본 { buttons: Map, axes: Map })
//==============================================================================
struct GamepadState {
	buttons: Vec<GamepadButtonState>,
	axes: Vec<f64>,
}

//==============================================================================
/// 게임패드 관리자.
/// - InputManager 가 하나 들고 tick 에서 폴링한다. 씬은 engine.get_input_manager().get_gamepad_manager() 로 읽는다. (패드 목록 읽기는 그 자리에서 읽어 get_gamepad_manager_mut)
///
/// # 예제
/// 콜백으로 버튼 변화 받기
/// ```rust
/// use std::cell::RefCell;
/// use std::rc::Rc;
/// use vanilla::{Gamepad, GamepadButton, GamepadButtonCode, GamepadInputType, GamepadManager};
///
/// let event_list = Rc::new(RefCell::new(Vec::new()));
/// let callback_event_list = event_list.clone();
/// let mut gamepad_manager = GamepadManager::new();
/// gamepad_manager.set_log_enabled(false);
/// gamepad_manager.set_callback(Some(Box::new(move |gamepad_index, input_type, input_index, value| {
/// 	callback_event_list.borrow_mut().push((gamepad_index, input_type, input_index, value));
/// })));
/// let mut gamepad = Gamepad::create(0, "Test Pad");
/// gamepad.buttons[GamepadButtonCode::A_CROSS] = GamepadButton { pressed: true, value: 1.0 };
/// gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad)]);
/// assert_eq!(gamepad_manager.get_connected_gamepad_count(), 1);
/// assert_eq!(event_list.borrow()[0], (0, GamepadInputType::Button, GamepadButtonCode::A_CROSS, 1.0));
/// ```
///
/// 씬에서 첫 패드의 단추와 스틱 읽기
/// ```rust,no_run
/// use vanilla::{Engine, GamepadAnalogStickCode, GamepadButtonCode};
///
/// fn read_first_gamepad(engine: &Engine) {
/// 	let mut input_manager = engine.get_input_manager_mut();
/// 	let mut gamepad_manager = input_manager.get_gamepad_manager_mut();
/// 	let gamepad_index = match gamepad_manager.get_connected_gamepad(0) {
/// 		Some(gamepad) => {
/// 			gamepad.index
/// 		}
/// 		None => {
/// 			return;
/// 		}
/// 	};
/// 	if gamepad_manager.is_button_just_pressed(gamepad_index, GamepadButtonCode::A_CROSS) {
/// 		println!("confirm");
/// 	}
/// 	let stick_x = gamepad_manager.get_axis_value(gamepad_index, GamepadAnalogStickCode::LEFT_X);
/// 	println!("{}", stick_x);
/// }
/// ```
//==============================================================================
pub struct GamepadManager {
	/// 연결된 게임패드 식별자(index) 목록.
	connected_gamepad_indices: Vec<usize>,
	/// key: index, value: 마지막 상태.
	connected_gamepad_states: HashMap<usize, GamepadState>,
	/// 입력 콜백 함수.
	input_event_callback: Option<GamepadInputCallback>,
	/// 마지막 갱신에 읽은 목록. (navigator.getGamepads() 자리, 번호가 index)
	gamepad_list: Vec<Option<Gamepad>>,
	/// 갈래의 입력원. (처음 부를 때 만든다. 패드 목록 읽기가 &self 라 RefCell)
	gamepad_reader: RefCell<Option<GamepadReader>>,
	/// 입력원을 만들어 봤는지.
	is_gamepad_reader_creation_tried: Cell<bool>,
	/// update_all_gamepads_with_list 로 목록을 넣었는지. (그러면 장치 대신 넣은 목록을 읽는다)
	is_external_list_used: bool,
	/// 로그를 내는지.
	is_log_enabled: bool,
	/// 단추와 축이 바뀔 때마다 로그를 내는지.
	is_input_log_enabled: bool,
	/// 마지막 갱신에 단추를 누르거나 축을 크게 기울인 패드의 이름.
	active_gamepad_id: Option<String>,
}

impl GamepadManager {
	//==============================================================================
	/// 생성.
	/// - 로그는 켜고 입력 로그는 끈 채 시작한다. 장치는 처음 부를 때 연다.
	///
	/// # 돌려줌
	/// 연결된 패드가 없는 관리자.
	//==============================================================================
	pub fn new() -> GamepadManager {
		GamepadManager {
			connected_gamepad_indices: Vec::new(),
			connected_gamepad_states: HashMap::new(),
			input_event_callback: None,
			gamepad_list: Vec::new(),
			gamepad_reader: RefCell::new(None),
			is_gamepad_reader_creation_tried: Cell::new(false),
			is_external_list_used: false,
			is_log_enabled: true,
			is_input_log_enabled: false,
			active_gamepad_id: None,
		}
	}

	//==============================================================================
	/// 갱신.
	/// - update_all_gamepads 를 부른다.
	///
	/// # 인자
	/// - `_time_delta`: 지난 프레임 뒤로 흐른 초. (쓰지 않는다)
	//==============================================================================
	pub fn tick(&mut self, _time_delta: f64) {
		self.update_all_gamepads();
	}

	//==============================================================================
	/// 게임패드 연결.
	/// - 상태 칸을 그 패드의 버튼, 축 수만큼 뗀 상태와 0 으로 만든다. 로그가 켜져 있으면 연결 로그를 낸다.
	///
	/// # 인자
	/// - `gamepad`: 붙일 패드. (같은 index 가 이미 붙어 있으면 건너뛴다)
	//==============================================================================
	pub fn connect(&mut self, gamepad: &Gamepad) {
		if self.connected_gamepad_indices.contains(&gamepad.index) {
			return;
		}

		// 버튼, 축 초기화.
		let button_count = gamepad.buttons.len();
		let axis_count = gamepad.axes.len();
		let button_state_list = vec![GamepadButtonState { pressed: false, value: 0.0, previous_pressed: false }; button_count];
		let axis_value_list = vec![0.0; axis_count];
		let state = GamepadState {
			buttons: button_state_list,
			axes: axis_value_list,
		};

		self.connected_gamepad_indices.push(gamepad.index);
		self.connected_gamepad_states.insert(gamepad.index, state);
		if self.is_log_enabled {
			write_log(&format!("[GamepadManager] Connected: {} at index {}", gamepad.id, gamepad.index));
		}
	}

	//==============================================================================
	/// 게임패드 연결 해제.
	///
	/// # 인자
	/// - `gamepad`: 뗄 패드. (index 로 찾는다, 붙어 있지 않으면 건너뛴다)
	//==============================================================================
	pub fn disconnect(&mut self, gamepad: &Gamepad) {
		let list_index = match self.connected_gamepad_indices.iter().position(|connected_gamepad_index| *connected_gamepad_index == gamepad.index) {
			Some(list_index) => {
				list_index
			}
			None => {
				return;
			}
		};

		self.connected_gamepad_indices.remove(list_index);
		self.connected_gamepad_states.remove(&gamepad.index);
		if self.is_log_enabled {
			write_log(&format!("[GamepadManager] Disconnected: index {}", gamepad.index));
		}
	}

	//==============================================================================
	/// 콜백 설정. (None 이면 끈다)
	///
	/// # 인자
	/// - `callback`: 갱신 중 입력이 바뀔 때마다 부를 함수. (gamepad_index 는 Gamepad.index, 버튼 눌림은 Button 과 1.0 / 0.0, 아날로그 값은 Value, 축은 Axis)
	//==============================================================================
	pub fn set_callback(&mut self, callback: Option<GamepadInputCallback>) {
		self.input_event_callback = callback;
	}

	//==============================================================================
	/// 로그 켜고 끄기. (러스트 판에서 더한 것. 기본은 원본처럼 켜짐)
	///
	/// # 인자
	/// - `is_enabled`: 연결, 해제, 입력 로그를 모두 내려면 true.
	//==============================================================================
	pub fn set_log_enabled(&mut self, is_enabled: bool) {
		self.is_log_enabled = is_enabled;
	}

	//==============================================================================
	/// 단추와 축이 바뀔 때마다 로그를 낼지. (기본은 끔, set_log_enabled 가 꺼져 있으면 켜도 내지 않는다)
	///
	/// # 인자
	/// - `is_enabled`: 입력 로그를 내려면 true.
	//==============================================================================
	pub fn set_input_log_enabled(&mut self, is_enabled: bool) {
		self.is_input_log_enabled = is_enabled;
	}

	//==============================================================================
	/// 단추와 축이 바뀔 때마다 로그를 내는지.
	///
	/// # 돌려줌
	/// 입력 로그를 켰으면 true. (set_log_enabled 는 보지 않는다)
	//==============================================================================
	pub fn is_input_log_enabled(&self) -> bool {
		self.is_input_log_enabled
	}

	//==============================================================================
	/// 마지막 갱신에 단추를 누르거나 축을 0.5 넘게 기울인 패드의 이름. (없으면 None, 마지막으로 쓴 장치를 가릴 때)
	///
	/// # 돌려줌
	/// 그 패드의 Gamepad.id. 마지막 갱신에 새로 누른 단추나 0.5 를 새로 넘긴 축이 없으면 None. (누른 채 두면 다음 갱신에 None)
	//==============================================================================
	pub fn get_active_gamepad_id(&self) -> Option<&str> {
		self.active_gamepad_id.as_deref()
	}

	//==============================================================================
	/// 연결된 패드를 모두 떨기. (세기는 0 ~ 1, 무거운 모터와 가벼운 모터, 초)
	/// - 데스크탑은 gilrs force feedback(macOS 는 GameController 와 CoreHaptics), 웹은 Gamepad.vibrationActuator 의 dual-rumble, 바깥은 ExternalPlatform::vibrate_gamepads. 진동을 대지 않는 패드는 건너뛴다.
	///
	/// # 인자
	/// - `strong_magnitude`: 무거운(낮은 주파수) 모터 세기. (0 ~ 1 로 자르고, 수가 아니면 0)
	/// - `weak_magnitude`: 가벼운(높은 주파수) 모터 세기. (0 ~ 1 로 자르고, 수가 아니면 0)
	/// - `seconds`: 떠는 길이. (초, 음수나 수가 아니면 0, 밀리초로 반올림한다)
	///
	/// # 예제
	/// 맞았을 때 0.2 초 떨기
	/// ```rust,no_run
	/// use vanilla::Engine;
	///
	/// fn shake_on_hit(engine: &Engine) {
	/// 	let mut input_manager = engine.get_input_manager_mut();
	/// 	let mut gamepad_manager = input_manager.get_gamepad_manager_mut();
	/// 	gamepad_manager.vibrate(1.0, 0.5, 0.2);
	/// }
	/// ```
	//==============================================================================
	pub fn vibrate(&mut self, strong_magnitude: f64, weak_magnitude: f64, seconds: f64) {
		let clamped_strong_magnitude = if strong_magnitude.is_finite() {
			strong_magnitude.clamp(0.0, 1.0)
		}
		else {
			0.0
		};
		let clamped_weak_magnitude = if weak_magnitude.is_finite() {
			weak_magnitude.clamp(0.0, 1.0)
		}
		else {
			0.0
		};
		let duration_milliseconds = if seconds.is_finite() {
			(seconds.max(0.0) * 1000.0).round() as u32
		}
		else {
			0
		};
		#[cfg(target_arch = "wasm32")]
		{
			crate::platform::gamepadreader::vibrate_browser_gamepads(clamped_strong_magnitude, clamped_weak_magnitude, duration_milliseconds);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.ensure_gamepad_reader();
			if let Some(gamepad_reader) = self.gamepad_reader.borrow_mut().as_mut() {
				gamepad_reader.vibrate(clamped_strong_magnitude, clamped_weak_magnitude, duration_milliseconds);
			}
		}
	}

	//==============================================================================
	/// 모든 게임패드 갱신. (입력원을 읽어 update_all_gamepads_with_list 와 같은 본문으로 넘긴다)
	//==============================================================================
	pub fn update_all_gamepads(&mut self) {
		self.ensure_gamepad_reader();
		let read_result = match self.gamepad_reader.get_mut().as_mut() {
			Some(gamepad_reader) => {
				gamepad_reader.read_gamepads()
			}
			None => {
				GamepadReadResult::default()
			}
		};

		// 연결이 풀린 패드. (원본 engine.js 의 gamepaddisconnected 처리 자리, 이름은 지난 사본에서 찾는다)
		for hardware_index in read_result.disconnected_gamepad_index_list.iter() {
			let previous_gamepad = self.gamepad_list.get(*hardware_index).and_then(|gamepad| gamepad.clone());
			let gamepad = match previous_gamepad {
				Some(previous_gamepad) => {
					previous_gamepad
				}
				None => {
					Gamepad::create(*hardware_index, "")
				}
			};
			self.disconnect(&gamepad);
			if self.is_log_enabled {
				write_log(&format!("gamepaddisconnected: {}", gamepad.id));
			}
		}

		// 새로 붙은 패드. (원본 engine.js 의 gamepadconnected 처리 자리)
		for hardware_index in read_result.connected_gamepad_index_list.iter() {
			if let Some(Some(gamepad)) = read_result.gamepad_list.get(*hardware_index) {
				self.connect(gamepad);
				if self.is_log_enabled {
					write_log(&format!("gamepadconnected: {}", gamepad.id));
				}
			}
		}

		self.apply_gamepad_list(read_result.gamepad_list);
	}

	//==============================================================================
	/// 장치 입력원(데스크탑은 gilrs, 웹은 연결 리스너)을 처음 부를 때 만든다.
	//==============================================================================
	fn ensure_gamepad_reader(&self) {
		if !self.is_gamepad_reader_creation_tried.get() {
			self.is_gamepad_reader_creation_tried.set(true);
			*self.gamepad_reader.borrow_mut() = GamepadReader::create();
		}
	}

	//==============================================================================
	/// 패드 목록을 그 자리에서 읽은 사본. (원본 navigator.getGamepads(), 목록을 넣은 관리자는 넣은 목록의 사본)
	//==============================================================================
	fn read_current_gamepad_list(&self) -> Vec<Option<Gamepad>> {
		if self.is_external_list_used {
			return self.gamepad_list.clone();
		}
		self.ensure_gamepad_reader();
		match self.gamepad_reader.borrow_mut().as_mut() {
			Some(gamepad_reader) => {
				gamepad_reader.read_gamepad_list()
			}
			None => {
				self.gamepad_list.clone()
			}
		}
	}

	//==============================================================================
	/// 주어진 목록으로 모든 게임패드 갱신. (원본 updateAllGamepads 의 본문, 목록 번호가 index)
	/// - 장치 없이 상태를 넣을 때 쓴다. (시험, 다른 입력원)
	/// - 목록에 새로 나타난 패드는 붙이고 사라진 패드는 놓는다. 값은 소수점 둘째 자리로 반올림하고 바뀐 것만 콜백에 알린다.
	///
	/// # 인자
	/// - `gamepad_list`: 패드 목록. (번호가 Gamepad.index, 빈 자리는 None, navigator.getGamepads() 와 같은 꼴)
	///
	/// # 예제
	/// 둘째 자리에 패드를 넣었다가 빼기
	/// ```rust
	/// use vanilla::{Gamepad, GamepadManager};
	///
	/// let mut gamepad_manager = GamepadManager::new();
	/// gamepad_manager.set_log_enabled(false);
	/// let gamepad = Gamepad::create(1, "Second Pad");
	/// gamepad_manager.update_all_gamepads_with_list(vec![None, Some(gamepad)]);
	/// assert_eq!(gamepad_manager.get_connected_gamepad_count(), 1);
	/// assert_eq!(gamepad_manager.get_all_connected_gamepads()[0].id, "Second Pad");
	/// gamepad_manager.update_all_gamepads_with_list(Vec::new());
	/// assert_eq!(gamepad_manager.get_connected_gamepad_count(), 0);
	/// ```
	//==============================================================================
	pub fn update_all_gamepads_with_list(&mut self, gamepad_list: Vec<Option<Gamepad>>) {
		self.is_external_list_used = true;
		self.apply_gamepad_list(gamepad_list);
	}

	//==============================================================================
	/// 목록으로 갱신하는 본문. (원본 updateAllGamepads 의 본문)
	//==============================================================================
	fn apply_gamepad_list(&mut self, gamepad_list: Vec<Option<Gamepad>>) {
		// 목록에 있는데 아직 맞이하지 않은 패드를 여기서 붙인다.
		// (원본: gamepadconnected 이벤트를 놓쳐도 매 갱신마다 훑어 보완한다)
		for gamepad in gamepad_list.iter().flatten() {
			if self.connected_gamepad_indices.contains(&gamepad.index) {
				continue;
			}
			self.connect(gamepad);
		}

		// 뽑힌 패드를 놓아준다. (disconnect 이벤트도 같은 이유로 놓칠 수 있다)
		for list_index in (0..self.connected_gamepad_indices.len()).rev() {
			let hardware_index = self.connected_gamepad_indices[list_index];
			let is_gamepad_present = matches!(gamepad_list.get(hardware_index), Some(Some(_)));
			if is_gamepad_present {
				continue;
			}
			self.connected_gamepad_indices.remove(list_index);
			self.connected_gamepad_states.remove(&hardware_index);
		}

		let is_input_log_enabled = self.is_log_enabled && self.is_input_log_enabled;
		let mut active_gamepad_id: Option<String> = None;
		for hardware_index in self.connected_gamepad_indices.iter() {
			let hardware_index = *hardware_index;
			let gamepad = match gamepad_list.get(hardware_index) {
				Some(Some(gamepad)) => {
					gamepad
				}
				_ => {
					continue;
				}
			};

			let state = match self.connected_gamepad_states.get_mut(&hardware_index) {
				Some(state) => {
					state
				}
				None => {
					continue;
				}
			};

			// 버튼이나 축 수가 늘었으면 상태 칸을 늘린다. (데스크탑의 gilrs 는 처음 움직인 뒤에야 매핑에 없는 단추와 축을 알린다)
			if state.buttons.len() < gamepad.buttons.len() {
				state.buttons.resize(gamepad.buttons.len(), GamepadButtonState { pressed: false, value: 0.0, previous_pressed: false });
			}
			if state.axes.len() < gamepad.axes.len() {
				state.axes.resize(gamepad.axes.len(), 0.0);
			}

			// 버튼 및 트리거 상태 확인.
			for (button_index, current_button) in gamepad.buttons.iter().enumerate() {
				let last_button_state = match state.buttons.get_mut(button_index) {
					Some(last_button_state) => {
						last_button_state
					}
					None => {
						continue;
					}
				};
				last_button_state.previous_pressed = last_button_state.pressed;

				// 눌림 상태 변화 감지.
				if last_button_state.pressed != current_button.pressed {
					last_button_state.pressed = current_button.pressed;
					let input_text = get_button_input_text(button_index);
					if current_button.pressed {
						active_gamepad_id = Some(gamepad.id.clone());
					}

					// 로그 출력.
					if is_input_log_enabled {
						let pressed_text = if current_button.pressed {
							"Pressed"
						}
						else {
							"Released"
						};
						write_log(&format!("[GamepadManager] Pad {} {} {} {}", hardware_index, input_text, button_index, pressed_text));
					}

					// 콜백 호출.
					if let Some(input_event_callback) = self.input_event_callback.as_mut() {
						let pressed_value = if current_button.pressed {
							1.0
						}
						else {
							0.0
						};
						input_event_callback(hardware_index, GamepadInputType::Button, button_index, pressed_value);
					}
				}

				// 아날로그 값(트리거 등) 변화 감지. (소수점 2자리까지)
				let current_value = round_to_hundredths(current_button.value);
				if last_button_state.value != current_value {
					last_button_state.value = current_value;

					// 트리거 등 값이 유의미할 때만 처리.
					if current_value > 0.0 {
						let input_text = get_button_input_text(button_index);

						// 로그 출력.
						if is_input_log_enabled {
							write_log(&format!("[GamepadManager] Pad {} {} {} Value: {}", hardware_index, input_text, button_index, current_value));
						}

						// 콜백 호출.
						if let Some(input_event_callback) = self.input_event_callback.as_mut() {
							input_event_callback(hardware_index, GamepadInputType::Value, button_index, current_value);
						}
					}
				}
			}

			// 아날로그 스틱(축) 상태 확인.
			for (axis_index, axis_value) in gamepad.axes.iter().enumerate() {
				let current_axis_value = round_to_hundredths(*axis_value);
				let last_axis_value = match state.axes.get_mut(axis_index) {
					Some(last_axis_value) => {
						last_axis_value
					}
					None => {
						continue;
					}
				};

				// 미세한 떨림(Deadzone) 고려하여 0.01 넘는 변화만 감지.
				if (*last_axis_value - current_axis_value).abs() > AXIS_CHANGE_THRESHOLD {
					let is_last_axis_beyond = last_axis_value.abs() >= GAMEPAD_ACTIVE_AXIS_THRESHOLD;
					let is_current_axis_beyond = current_axis_value.abs() >= GAMEPAD_ACTIVE_AXIS_THRESHOLD;
					if is_current_axis_beyond && !is_last_axis_beyond {
						active_gamepad_id = Some(gamepad.id.clone());
					}
					*last_axis_value = current_axis_value;

					// 로그 출력.
					if is_input_log_enabled {
						write_log(&format!("[GamepadManager] Pad {} Axis {} Value: {}", hardware_index, axis_index, current_axis_value));
					}

					// 콜백 호출.
					if let Some(input_event_callback) = self.input_event_callback.as_mut() {
						input_event_callback(hardware_index, GamepadInputType::Axis, axis_index, current_axis_value);
					}
				}
			}
		}

		self.gamepad_list = gamepad_list;
		self.active_gamepad_id = active_gamepad_id;
	}

	//==============================================================================
	/// 버튼 눌림 상태 반환.
	///
	/// # 인자
	/// - `gamepad_index`: 패드의 하드웨어 식별 번호. (Gamepad.index, 연결 목록의 순번이 아니다)
	/// - `button_index`: 버튼 번호. (GamepadButtonCode)
	///
	/// # 돌려줌
	/// 눌린 채면 true. 패드가 붙어 있지 않거나 버튼 번호가 없으면 false.
	//==============================================================================
	pub fn is_button_pressed(&self, gamepad_index: usize, button_index: usize) -> bool {
		match self.find_button_state(gamepad_index, button_index) {
			Some(button_state) => {
				button_state.pressed
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 이번 갱신에 방금 눌린 버튼인지. (원본 isButtonJustPressed, 키보드 is_key_just_pressed 와 같은 쓰임)
	///
	/// # 인자
	/// - `gamepad_index`: 패드의 하드웨어 식별 번호. (Gamepad.index, 연결 목록의 순번이 아니다)
	/// - `button_index`: 버튼 번호. (GamepadButtonCode)
	///
	/// # 돌려줌
	/// 지난 갱신에 떼어 있다가 이번 갱신에 눌렸으면 true. 패드나 버튼이 없으면 false.
	//==============================================================================
	pub fn is_button_just_pressed(&self, gamepad_index: usize, button_index: usize) -> bool {
		match self.find_button_state(gamepad_index, button_index) {
			Some(button_state) => {
				button_state.pressed && !button_state.previous_pressed
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 이번 갱신에 방금 떼어진 버튼인지. (원본 isButtonJustReleased)
	///
	/// # 인자
	/// - `gamepad_index`: 패드의 하드웨어 식별 번호. (Gamepad.index, 연결 목록의 순번이 아니다)
	/// - `button_index`: 버튼 번호. (GamepadButtonCode)
	///
	/// # 돌려줌
	/// 지난 갱신에 눌려 있다가 이번 갱신에 떼어졌으면 true. 패드나 버튼이 없으면 false.
	//==============================================================================
	pub fn is_button_just_released(&self, gamepad_index: usize, button_index: usize) -> bool {
		match self.find_button_state(gamepad_index, button_index) {
			Some(button_state) => {
				!button_state.pressed && button_state.previous_pressed
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 버튼/트리거 아날로그 값 반환. (0.0 ~ 1.0)
	///
	/// # 인자
	/// - `gamepad_index`: 패드의 하드웨어 식별 번호. (Gamepad.index, 연결 목록의 순번이 아니다)
	/// - `button_index`: 버튼 번호. (GamepadButtonCode)
	///
	/// # 돌려줌
	/// 소수점 둘째 자리로 반올림한 값. 패드나 버튼이 없으면 0.0.
	//==============================================================================
	pub fn get_button_value(&self, gamepad_index: usize, button_index: usize) -> f64 {
		match self.find_button_state(gamepad_index, button_index) {
			Some(button_state) => {
				button_state.value
			}
			None => {
				0.0
			}
		}
	}

	//==============================================================================
	/// 아날로그 스틱 축 값 반환. (-1.0 ~ 1.0)
	/// - 0.01 넘게 바뀐 때만 새 값을 받는다. 죽은 구역은 빼지 않는다. (InputActions 가 뺀다)
	///
	/// # 인자
	/// - `gamepad_index`: 패드의 하드웨어 식별 번호. (Gamepad.index)
	/// - `axis_index`: 축 번호. (GamepadAnalogStickCode, 세로 축은 아래가 양수)
	///
	/// # 돌려줌
	/// 소수점 둘째 자리로 반올림한 값. 패드나 축이 없거나 NaN 이면 0.0.
	//==============================================================================
	pub fn get_axis_value(&self, gamepad_index: usize, axis_index: usize) -> f64 {
		let state = match self.connected_gamepad_states.get(&gamepad_index) {
			Some(state) => {
				state
			}
			None => {
				return 0.0;
			}
		};
		match state.axes.get(axis_index) {
			Some(axis_value) => {
				zero_if_falsy(*axis_value)
			}
			None => {
				0.0
			}
		}
	}

	//==============================================================================
	/// 연결된 모든 게임패드 반환. (원본 navigator.getGamepads() 처럼 그 자리에서 읽은 지금 상태의 사본)
	///
	/// # 돌려줌
	/// 붙은 차례의 패드 사본 목록. 없으면 빈 목록.
	//==============================================================================
	pub fn get_all_connected_gamepads(&self) -> Vec<Gamepad> {
		let mut current_gamepad_list = self.read_current_gamepad_list();
		let mut connected_gamepad_list = Vec::new();
		for hardware_index in self.connected_gamepad_indices.iter() {
			if let Some(gamepad_slot) = current_gamepad_list.get_mut(*hardware_index) {
				if let Some(gamepad) = gamepad_slot.take() {
					connected_gamepad_list.push(gamepad);
				}
			}
		}
		connected_gamepad_list
	}

	//==============================================================================
	/// 연결된 게임패드 수 반환.
	///
	/// # 돌려줌
	/// 붙어 있는 패드 수.
	//==============================================================================
	pub fn get_connected_gamepad_count(&self) -> usize {
		self.connected_gamepad_indices.len()
	}

	//==============================================================================
	/// 연결된 게임패드 반환. (gamepad_index 는 연결 목록의 순번, 0 ~ get_connected_gamepad_count() - 1)
	///
	/// # 인자
	/// - `gamepad_index`: 연결 목록의 순번. (붙은 차례, Gamepad.index 가 아니다)
	///
	/// # 돌려줌
	/// 그 자리에서 읽은 패드의 사본. 순번이 범위를 넘거나 그 패드가 지금 목록에 없으면 None.
	//==============================================================================
	pub fn get_connected_gamepad(&self, gamepad_index: usize) -> Option<Gamepad> {
		if gamepad_index >= self.connected_gamepad_indices.len() {
			return None;
		}
		let hardware_index = *self.connected_gamepad_indices.get(gamepad_index)?;
		let mut current_gamepad_list = self.read_current_gamepad_list();
		current_gamepad_list.get_mut(hardware_index).and_then(|gamepad_slot| gamepad_slot.take())
	}

	//==============================================================================
	/// 버튼 상태 찾기.
	//==============================================================================
	fn find_button_state(&self, gamepad_index: usize, button_index: usize) -> Option<&GamepadButtonState> {
		let state = self.connected_gamepad_states.get(&gamepad_index)?;
		state.buttons.get(button_index)
	}
}

impl Default for GamepadManager {
	//==============================================================================
	/// 기본값. (GamepadManager::new 와 같다)
	//==============================================================================
	fn default() -> GamepadManager {
		GamepadManager::new()
	}
}

//==============================================================================
/// 로그 문구의 입력 이름. (L2, R2 는 Trigger)
//==============================================================================
fn get_button_input_text(button_index: usize) -> &'static str {
	if button_index == GamepadButtonCode::L2 || button_index == GamepadButtonCode::R2 {
		"Trigger"
	}
	else {
		"Button"
	}
}

//==============================================================================
/// 소수점 둘째 자리로 반올림. (원본 parseFloat(value.toFixed(2)) 자리)
//==============================================================================
fn round_to_hundredths(value: f64) -> f64 {
	(value * 100.0).round() / 100.0
}

//==============================================================================
/// 0, -0, NaN 을 0 으로 바꾼다. (원본 `value || 0` 자리)
//==============================================================================
pub(crate) fn zero_if_falsy(value: f64) -> f64 {
	if value == 0.0 || value.is_nan() {
		0.0
	}
	else {
		value
	}
}

//==============================================================================
/// 로그 출력. (원본 console.log 자리. 웹은 브라우저 콘솔, 데스크탑은 표준 오류)
//==============================================================================
pub(crate) fn write_log(message: &str) {
	#[cfg(target_arch = "wasm32")]
	{
		let message_value = wasm_bindgen::JsValue::from_str(message);
		web_sys::console::log_1(&message_value);
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		eprintln!("{}", message);
	}
}

//==============================================================================
/// 입력원에서 이번 갱신에 읽은 것.
//==============================================================================
#[derive(Default)]
pub(crate) struct GamepadReadResult {
	/// 이번에 붙은 패드 index.
	pub(crate) connected_gamepad_index_list: Vec<usize>,
	/// 이번에 떨어진 패드 index.
	pub(crate) disconnected_gamepad_index_list: Vec<usize>,
	/// 연결된 패드 목록. (번호가 index, 빈 칸은 None)
	pub(crate) gamepad_list: Vec<Option<Gamepad>>,
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::cell::RefCell;
	use std::rc::Rc;

	/// 콜백으로 받은 입력 하나. (gamepad_index, input_type, input_index, value)
	type ReceivedInputEvent = (usize, GamepadInputType, usize, f64);

	//==============================================================================
	/// 시험용 관리자. (장치 없이, 로그 끔)
	//==============================================================================
	fn create_test_manager() -> GamepadManager {
		let mut gamepad_manager = GamepadManager::new();
		gamepad_manager.set_log_enabled(false);
		gamepad_manager
	}

	//==============================================================================
	/// 축은 소수점 둘째 자리로 반올림하고 0.01 넘게 바뀔 때만 받는다. (원본 데드존)
	//==============================================================================
	#[test]
	fn axis_dead_zone() {
		let mut gamepad_manager = create_test_manager();
		let mut gamepad = Gamepad::create(0, "test");

		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.004;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_X), 0.0);

		// 반올림하면 0.01, 바뀐 폭이 0.01 을 넘지 않아 그대로.
		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.011;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_X), 0.0);

		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.456;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_X), 0.46);

		// 반올림하면 같은 0.46.
		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.462;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_X), 0.46);

		gamepad.axes[GamepadAnalogStickCode::LEFT_Y] = -1.0;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_axis_value(0, GamepadAnalogStickCode::LEFT_Y), -1.0);

		// 없는 패드, 없는 축은 0.
		assert_eq!(gamepad_manager.get_axis_value(5, GamepadAnalogStickCode::LEFT_X), 0.0);
		assert_eq!(gamepad_manager.get_axis_value(0, 9), 0.0);
	}

	//==============================================================================
	/// 방금 눌림 / 방금 뗌은 갱신 하나 동안만 켜진다.
	//==============================================================================
	#[test]
	fn button_edges_across_ticks() {
		let mut gamepad_manager = create_test_manager();
		let mut gamepad = Gamepad::create(0, "test");
		let button_index = GamepadButtonCode::A_CROSS;

		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(!gamepad_manager.is_button_pressed(0, button_index));
		assert!(!gamepad_manager.is_button_just_pressed(0, button_index));

		gamepad.buttons[button_index] = GamepadButton { pressed: true, value: 1.0 };
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(gamepad_manager.is_button_pressed(0, button_index));
		assert!(gamepad_manager.is_button_just_pressed(0, button_index));
		assert!(!gamepad_manager.is_button_just_released(0, button_index));

		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(gamepad_manager.is_button_pressed(0, button_index));
		assert!(!gamepad_manager.is_button_just_pressed(0, button_index));

		gamepad.buttons[button_index] = GamepadButton { pressed: false, value: 0.0 };
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(!gamepad_manager.is_button_pressed(0, button_index));
		assert!(gamepad_manager.is_button_just_released(0, button_index));

		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(!gamepad_manager.is_button_just_released(0, button_index));

		// 붙는 갱신에 이미 눌려 있으면 그 갱신에 방금 눌림.
		let mut other_gamepad = Gamepad::create(1, "other");
		other_gamepad.buttons[button_index] = GamepadButton { pressed: true, value: 1.0 };
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone()), Some(other_gamepad)]);
		assert!(gamepad_manager.is_button_just_pressed(1, button_index));
	}

	//==============================================================================
	/// 표준 뒤의 단추와 축(터치패드 17, 다섯째 축)도 받고, 붙은 뒤에 늘어나도 상태 칸을 늘려 받는다.
	//==============================================================================
	#[test]
	fn extra_buttons_and_axes_grow_state() {
		let mut gamepad_manager = create_test_manager();
		let mut gamepad = Gamepad::create(0, "test");
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(!gamepad_manager.is_button_pressed(0, GamepadButtonCode::TOUCHPAD));

		gamepad.buttons.push(GamepadButton { pressed: true, value: 1.0 });
		gamepad.axes.push(0.5);
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert!(gamepad_manager.is_button_pressed(0, GamepadButtonCode::TOUCHPAD));
		assert!(gamepad_manager.is_button_just_pressed(0, GamepadButtonCode::TOUCHPAD));
		assert_eq!(gamepad_manager.get_axis_value(0, 4), 0.5);
	}

	//==============================================================================
	/// 콜백: 눌림 변화는 button, 0 보다 큰 값 변화만 value, 축은 axis.
	//==============================================================================
	#[test]
	fn input_callback() {
		let mut gamepad_manager = create_test_manager();
		let received_event_list: Rc<RefCell<Vec<ReceivedInputEvent>>> = Rc::new(RefCell::new(Vec::new()));
		let received_event_list_for_callback = received_event_list.clone();
		gamepad_manager.set_callback(Some(Box::new(move |gamepad_index, input_type, input_index, value| {
			received_event_list_for_callback.borrow_mut().push((gamepad_index, input_type, input_index, value));
		})));

		let mut gamepad = Gamepad::create(2, "test");
		let mut gamepad_list = vec![None, None, Some(gamepad.clone())];
		gamepad_manager.update_all_gamepads_with_list(gamepad_list.clone());
		assert!(received_event_list.borrow().is_empty());

		gamepad.buttons[GamepadButtonCode::R2] = GamepadButton { pressed: true, value: 0.5 };
		gamepad.axes[GamepadAnalogStickCode::RIGHT_X] = 0.3;
		gamepad_list[2] = Some(gamepad.clone());
		gamepad_manager.update_all_gamepads_with_list(gamepad_list.clone());
		let expected_press_event_list = vec![
			(2, GamepadInputType::Button, GamepadButtonCode::R2, 1.0),
			(2, GamepadInputType::Value, GamepadButtonCode::R2, 0.5),
			(2, GamepadInputType::Axis, GamepadAnalogStickCode::RIGHT_X, 0.3),
		];
		assert_eq!(*received_event_list.borrow(), expected_press_event_list);
		assert_eq!(gamepad_manager.get_button_value(2, GamepadButtonCode::R2), 0.5);
		received_event_list.borrow_mut().clear();

		// 값이 0 으로 내려가면 value 는 알리지 않지만 상태는 0.
		gamepad.buttons[GamepadButtonCode::R2] = GamepadButton { pressed: false, value: 0.0 };
		gamepad_list[2] = Some(gamepad.clone());
		gamepad_manager.update_all_gamepads_with_list(gamepad_list.clone());
		let expected_release_event_list = vec![(2, GamepadInputType::Button, GamepadButtonCode::R2, 0.0)];
		assert_eq!(*received_event_list.borrow(), expected_release_event_list);
		assert_eq!(gamepad_manager.get_button_value(2, GamepadButtonCode::R2), 0.0);
	}

	//==============================================================================
	/// 목록에 나타나면 붙고, 사라지면 놓는다. (원본 updateAllGamepads 의 보완 훑기)
	//==============================================================================
	#[test]
	fn connect_and_disconnect_by_list() {
		let mut gamepad_manager = create_test_manager();
		let gamepad = Gamepad::create(1, "second slot");
		gamepad_manager.update_all_gamepads_with_list(vec![None, Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_connected_gamepad_count(), 1);
		let connected_gamepad = gamepad_manager.get_connected_gamepad(0);
		assert_eq!(connected_gamepad.map(|gamepad| gamepad.index), Some(1));
		assert!(gamepad_manager.get_connected_gamepad(1).is_none());
		let all_connected_gamepads = gamepad_manager.get_all_connected_gamepads();
		assert_eq!(all_connected_gamepads.len(), 1);
		assert_eq!(all_connected_gamepads[0].id, "second slot");

		gamepad_manager.update_all_gamepads_with_list(Vec::new());
		assert_eq!(gamepad_manager.get_connected_gamepad_count(), 0);
		assert!(gamepad_manager.get_connected_gamepad(0).is_none());
		assert!(gamepad_manager.get_all_connected_gamepads().is_empty());
		assert!(!gamepad_manager.is_button_pressed(1, GamepadButtonCode::A_CROSS));
	}

	//==============================================================================
	/// connect 는 같은 패드를 두 번 붙이지 않고, disconnect 는 붙은 패드만 뗀다.
	//==============================================================================
	#[test]
	fn connect_ignores_duplicate() {
		let mut gamepad_manager = create_test_manager();
		let gamepad = Gamepad::create(0, "test");
		gamepad_manager.connect(&gamepad);
		gamepad_manager.connect(&gamepad);
		assert_eq!(gamepad_manager.get_connected_gamepad_count(), 1);
		let other_gamepad = Gamepad::create(4, "other");
		gamepad_manager.disconnect(&other_gamepad);
		assert_eq!(gamepad_manager.get_connected_gamepad_count(), 1);
		gamepad_manager.disconnect(&gamepad);
		assert_eq!(gamepad_manager.get_connected_gamepad_count(), 0);
	}

	//==============================================================================
	/// 패드 이름으로 종류를 가른다.
	//==============================================================================
	#[test]
	fn gamepad_kind_from_identifier() {
		assert_eq!(read_gamepad_kind("DualSense Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)"), GamepadKind::PlayStation);
		assert_eq!(read_gamepad_kind("Xbox 360 Controller (XInput STANDARD GAMEPAD)"), GamepadKind::Xbox);
		assert_eq!(read_gamepad_kind("045e-02fd-Xbox Wireless Controller"), GamepadKind::Xbox);
		assert_eq!(read_gamepad_kind("Pro Controller (STANDARD GAMEPAD Vendor: 057e Product: 2009)"), GamepadKind::Nintendo);
		assert_eq!(read_gamepad_kind("Steam Virtual Gamepad"), GamepadKind::Other);
	}

	//==============================================================================
	/// 패드 목록 읽기: 범위 밖은 장치를 열지 않고 None, 목록을 넣은 관리자는 넣은 목록.
	//==============================================================================
	#[test]
	fn connected_gamepad_reads_given_list_without_device() {
		let mut gamepad_manager = GamepadManager::new();
		gamepad_manager.set_log_enabled(false);
		// 연결 목록 밖의 순번은 장치를 열지 않고 None. (원본 getConnectedGamepad 의 범위 검사)
		assert!(gamepad_manager.get_connected_gamepad(0).is_none());
		assert!(!gamepad_manager.is_gamepad_reader_creation_tried.get());
		// 목록을 넣은 관리자는 그 자리에서 읽어도 넣은 목록을 돌려준다.
		let mut gamepad = Gamepad::create(0, "Pad");
		gamepad.axes = vec![0.25, 0.0, 0.0, 0.0];
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		gamepad.axes[0] = 0.5;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad)]);
		assert_eq!(gamepad_manager.get_connected_gamepad(0).map(|gamepad| gamepad.axes[0]), Some(0.5));
		assert_eq!(gamepad_manager.get_all_connected_gamepads().len(), 1);
		assert!(!gamepad_manager.is_gamepad_reader_creation_tried.get());
	}

	//==============================================================================
	/// 단추를 누르거나 축을 0.5 넘게 기울인 갱신에만 그 패드가 활동한 패드다.
	//==============================================================================
	#[test]
	fn active_gamepad_identifier() {
		let mut gamepad_manager = create_test_manager();
		let mut gamepad = Gamepad::create(0, "Wireless Controller 054c");
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_active_gamepad_id(), None);
		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.3;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_active_gamepad_id(), None);
		gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.7;
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_active_gamepad_id(), Some("Wireless Controller 054c"));
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_active_gamepad_id(), None);
		gamepad.buttons[GamepadButtonCode::A_CROSS] = GamepadButton { pressed: true, value: 1.0 };
		gamepad_manager.update_all_gamepads_with_list(vec![Some(gamepad.clone())]);
		assert_eq!(gamepad_manager.get_active_gamepad_id(), Some("Wireless Controller 054c"));
		assert!(!gamepad_manager.is_input_log_enabled());
	}

	//==============================================================================
	/// 반올림은 원본 toFixed(2) 와 같은 값을 낸다.
	//==============================================================================
	#[test]
	fn round_to_hundredths_matches_to_fixed() {
		assert_eq!(round_to_hundredths(0.123), 0.12);
		assert_eq!(round_to_hundredths(0.125), 0.13);
		assert_eq!(round_to_hundredths(-0.456), -0.46);
		assert_eq!(round_to_hundredths(1.0), 1.0);
		assert_eq!(round_to_hundredths(0.29f32 as f64), 0.29);
	}
}
