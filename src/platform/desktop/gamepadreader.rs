//==============================================================================
//! 데스크탑의 게임패드 읽개. (gilrs)
//! - GamepadManager 가 쓰는 입력원이다. gilrs 가 OS 입력(윈도우는 Windows.Gaming.Input)을 읽고, 원본의 navigator.getGamepads() 가 주는 것과 같은
//!   W3C Standard Gamepad 꼴(버튼 0~16, 축 0~3, 축 Y 는 아래가 양수)의 Gamepad 목록으로 바꾼다. 갱신 규칙은 갈래가 같이 쓰는 core/gamepadmanager.rs 에 있다.
//! - gilrs 기본 필터(데드존, 떨림 거르기)는 끈다. 브라우저처럼 날값을 받고, 데드존은 원본처럼 게임이 건다.
//! - 아날로그 버튼(트리거)의 눌림은 크로미엄과 같이 값이 30/255 를 넘을 때다. (gilrs 기본은 0.75 에 눌림, 0.65 에 뗌)
//! - 축(햇 스위치)으로 오는 십자키는 버튼 12~15 로 바꾼다. (브라우저가 하는 일)
//! - 버튼은 표준 17개 뒤에 gilrs 가 표준 버튼으로 잇지 못한 단추(매핑에 없는 단추, gilrs 의 C, Z)를, 축은 표준 4개 뒤에
//!   매핑에 없는 축을 처음 움직인 차례로 붙인다. gilrs 가 장치의 단추 목록을 내주지 않고 한 번이라도 움직인 단추만 알려서, 그 단추를 처음 누른 뒤에야 생긴다.
//! - 플레이스테이션 패드(소니 054c 의 듀얼쇼크4 05c4, 09cc, 0ba0 와 듀얼센스 0ce6, 0df2, 0e5f)는 크롬(device/gamepad 의 MapperDualshock4, MapperDualSense)처럼
//!   버튼 18개이고 원시 단추 13번(HID 단추 14)이 TOUCHPAD(17)다. 누르기 전에도 늘 있고, 그 밖의 단추(듀얼센스 마이크 단추)와 축은 붙이지 않는다.
//!   gilrs 가 SDL 매핑의 touchpad:b13 을 이름 없는 단추(Button::Unknown, misc1 과 같은 이름)로 잇기만 해서, 그 단추의 원시 코드를 플랫폼마다 정해 찾는다.
//!   (맥 IOKit 단추 쪽의 쓰임 14, 윈도우 Windows.Gaming.Input 의 단추 13번, 리눅스 hid-generic 의 BTN_GAMEPAD + 13)
//!   리눅스의 hid-sony(커널 4.10 부터), hid-playstation(5.12 부터) 드라이버는 터치패드를 따로 장치로 내고 bcdHID 에 0x8000 을 붙인다.
//!   그때는 크롬(MapperPs4Ps5)처럼 버튼 17개다. (gilrs 의 uuid 13, 14번째 바이트가 그 판 번호다)
//!   맥 GameController 의 GCDualSenseGamepad.touchpadButton 도 있지만, GameController 는 패드의 제조사, 제품 번호를 내주지 않아 gilrs 패드와 짝짓지 못해 쓰지 않는다.
//! - Gamepad.index 는 gilrs 의 GamepadId 번호다. (처음 붙은 순서로 0 부터, 브라우저 index 와 같은 쓰임)
//! - Gamepad.id 는 크롬 꼴 "이름 (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)" 로 만든다.
//! - 진동은 gilrs force feedback(리눅스 evdev, 윈도우 XInput 과 Windows.Gaming.Input)으로 떨고, gilrs 가 진동을 대지 않는 macOS 는
//!   gamepadhaptics.rs 가 GameController 와 CoreHaptics 로 gilrs 패드와 짝인 컨트롤러를 떤다. 그래서 gilrs 를 진동을 켠 채 만든다. (gilrs 의 진동 스레드 하나가 돈다)
//==============================================================================
use crate::core::gamepadmanager::{write_log, zero_if_falsy, Gamepad, GamepadButton, GamepadButtonCode, GamepadReadResult, STANDARD_AXIS_COUNT, STANDARD_BUTTON_COUNT};
use gilrs::{Axis, Button, GilrsBuilder};
use std::collections::HashMap;

/// 아날로그 버튼을 눌림으로 보는 값. (크로미엄 GamepadButton::kDefaultButtonPressedThreshold, XInput 트리거 데드존과 같다)
const BUTTON_PRESSED_THRESHOLD: f64 = 30.0 / 255.0;
/// 축(햇 스위치)으로 오는 십자키를 눌림으로 보는 값.
const DIRECTIONAL_PAD_AXIS_THRESHOLD: f64 = 0.5;
/// 플레이스테이션 패드의 USB 제조사 번호. (소니)
const PLAYSTATION_VENDOR_ID: u16 = 0x054c;
/// 터치패드 단추를 TOUCHPAD(17) 에 두는 플레이스테이션 패드의 제품 번호. (크롬 gamepad_standard_mappings 가 MapperDualshock4, MapperDualSense 로 잇는 것)
const PLAYSTATION_TOUCHPAD_PRODUCT_ID_LIST: [u16; 6] = [0x05c4, 0x09cc, 0x0ba0, 0x0ce6, 0x0df2, 0x0e5f];
/// 패드의 원시 단추 목록에서 터치패드의 자리. (크롬 `input.buttons[13]`, SDL 매핑 touchpad:b13)
const PLAYSTATION_TOUCHPAD_RAW_BUTTON_INDEX: u32 = 13;
/// 맥 IOKit 의 단추 쪽 번호. (kHIDPage_Button, gilrs 의 맥 원시 코드는 쪽 << 16 | 쓰임)
const HID_BUTTON_USAGE_PAGE: u32 = 0x09;
/// 리눅스 evdev 의 키 사건 종류와 첫 게임패드 단추. (EV_KEY, BTN_GAMEPAD. gilrs 의 리눅스 원시 코드는 종류 << 16 | 코드)
const LINUX_EVENT_KEY_TYPE: u32 = 0x01;
const LINUX_FIRST_GAMEPAD_BUTTON_CODE: u32 = 0x130;
/// 리눅스 드라이버가 플레이스테이션 패드를 고쳐 잡았다는 표시. (hid-sony, hid-playstation 이 bcdHID 에 붙이는 것, 크롬 kDualshockPatchedBcdHidMask)
const LINUX_PATCHED_HID_VERSION_MASK: u16 = 0x8000;

/// W3C Standard Gamepad 버튼 순서의 gilrs 버튼. (배열 번호가 GamepadButtonCode)
const STANDARD_BUTTON_LIST: [Button; STANDARD_BUTTON_COUNT] = [
	Button::South,
	Button::East,
	Button::West,
	Button::North,
	Button::LeftTrigger,
	Button::RightTrigger,
	Button::LeftTrigger2,
	Button::RightTrigger2,
	Button::Select,
	Button::Start,
	Button::LeftThumb,
	Button::RightThumb,
	Button::DPadUp,
	Button::DPadDown,
	Button::DPadLeft,
	Button::DPadRight,
	Button::Mode,
];

/// W3C Standard Gamepad 축 순서의 gilrs 축과 곱할 부호. (gilrs 의 Y 는 위가 양수, W3C 는 아래가 양수라 뒤집는다)
const STANDARD_AXIS_LIST: [(Axis, f64); STANDARD_AXIS_COUNT] = [
	(Axis::LeftStickX, 1.0),
	(Axis::LeftStickY, -1.0),
	(Axis::RightStickX, 1.0),
	(Axis::RightStickY, -1.0),
];

//==============================================================================
/// 패드 하나에서 버튼과 축을 읽는 것. (gilrs 패드, 시험용 가짜 패드)
//==============================================================================
trait GamepadElementReader {
	/// 버튼의 눌림과 값.
	fn read_button(&self, button: Button) -> GamepadButton;
	/// 축의 값. (gilrs 꼴, Y 는 위가 양수)
	fn read_axis(&self, axis: Axis) -> f64;
}

impl GamepadElementReader for gilrs::Gamepad<'_> {
	//==============================================================================
	/// 버튼 읽기. (gilrs 가 모르는 버튼은 뗀 상태)
	//==============================================================================
	fn read_button(&self, button: Button) -> GamepadButton {
		match self.button_data(button) {
			Some(button_data) => {
				GamepadButton {
					pressed: button_data.is_pressed(),
					value: button_data.value() as f64,
				}
			}
			None => {
				GamepadButton {
					pressed: false,
					value: 0.0,
				}
			}
		}
	}

	//==============================================================================
	/// 축 읽기. (gilrs 가 모르는 축은 0)
	//==============================================================================
	fn read_axis(&self, axis: Axis) -> f64 {
		self.value(axis) as f64
	}
}

//==============================================================================
/// 십자키 버튼에 겹쳐 읽을 축과 방향. (햇 스위치를 축으로 주는 패드. gilrs DPadX 는 오른쪽, DPadY 는 위가 양수)
//==============================================================================
fn get_directional_pad_axis(button_index: usize) -> Option<(Axis, f64)> {
	match button_index {
		GamepadButtonCode::DPAD_UP => {
			Some((Axis::DPadY, 1.0))
		}
		GamepadButtonCode::DPAD_DOWN => {
			Some((Axis::DPadY, -1.0))
		}
		GamepadButtonCode::DPAD_LEFT => {
			Some((Axis::DPadX, -1.0))
		}
		GamepadButtonCode::DPAD_RIGHT => {
			Some((Axis::DPadX, 1.0))
		}
		_ => {
			None
		}
	}
}

//==============================================================================
/// 패드 하나를 W3C Standard Gamepad 꼴로 읽는다.
/// - 아날로그 버튼은 값이 30/255 를 넘으면 눌림. 눌린 디지털 버튼의 값은 1.
/// - 축은 Y 를 뒤집어 아래가 양수가 되게 한다.
//==============================================================================
fn create_standard_gamepad(index: usize, id: &str, element_reader: &impl GamepadElementReader) -> Gamepad {
	let mut gamepad = Gamepad::create(index, id);
	for (button_index, standard_button) in STANDARD_BUTTON_LIST.iter().enumerate() {
		let raw_button = element_reader.read_button(*standard_button);
		let mut is_pressed = raw_button.pressed || raw_button.value > BUTTON_PRESSED_THRESHOLD;
		let mut button_value = raw_button.value.clamp(0.0, 1.0);
		if let Some((directional_pad_axis, direction)) = get_directional_pad_axis(button_index) {
			let directional_pad_axis_value = element_reader.read_axis(directional_pad_axis);
			if directional_pad_axis_value * direction > DIRECTIONAL_PAD_AXIS_THRESHOLD {
				is_pressed = true;
			}
		}
		if is_pressed && button_value <= 0.0 {
			button_value = 1.0;
		}
		gamepad.buttons[button_index] = GamepadButton {
			pressed: is_pressed,
			value: button_value,
		};
	}
	for (axis_index, (standard_axis, direction)) in STANDARD_AXIS_LIST.iter().enumerate() {
		let axis_value = element_reader.read_axis(*standard_axis) * direction;
		gamepad.axes[axis_index] = zero_if_falsy(axis_value);
	}
	gamepad
}

//==============================================================================
/// 데스크탑 패드 이름. (크롬 id 꼴. 게임이 "054c" 같은 제조사 번호로 패드 종류를 가른다)
//==============================================================================
fn create_desktop_gamepad_identifier(gamepad_name: &str, vendor_id: Option<u16>, product_id: Option<u16>) -> String {
	match (vendor_id, product_id) {
		(Some(vendor_id), Some(product_id)) => {
			format!("{} (STANDARD GAMEPAD Vendor: {:04x} Product: {:04x})", gamepad_name, vendor_id, product_id)
		}
		_ => {
			format!("{} (STANDARD GAMEPAD)", gamepad_name)
		}
	}
}

//==============================================================================
/// gilrs 패드를 Gamepad 로. (표준 17 버튼, 4 축)
//==============================================================================
fn create_gamepad_from_gilrs(gamepad_id: gilrs::GamepadId, gilrs_gamepad: &gilrs::Gamepad) -> Gamepad {
	let index = usize::from(gamepad_id);
	let vendor_id = gilrs_gamepad.vendor_id();
	let product_id = gilrs_gamepad.product_id();
	let id = create_desktop_gamepad_identifier(gilrs_gamepad.name(), vendor_id, product_id);
	let mut gamepad = create_standard_gamepad(index, &id, gilrs_gamepad);
	gamepad.connected = gilrs_gamepad.is_connected();
	gamepad
}

//==============================================================================
/// gilrs 의 단추 코드가 표준 버튼 뒤에 붙일 단추인지. (매핑에 없거나 표준 17 개가 아닌 gilrs 단추, 축으로 매핑된 것은 아니다)
//==============================================================================
fn is_extra_button_code(gilrs_gamepad: &gilrs::Gamepad, code: gilrs::ev::Code) -> bool {
	match gilrs_gamepad.axis_or_btn_name(code) {
		None => {
			true
		}
		Some(gilrs::ev::AxisOrBtn::Btn(button)) => {
			!STANDARD_BUTTON_LIST.contains(&button)
		}
		Some(gilrs::ev::AxisOrBtn::Axis(_)) => {
			false
		}
	}
}

//==============================================================================
/// gilrs 의 축 코드가 표준 축 뒤에 붙일 축인지. (매핑에 없는 축, 트리거와 십자키 축은 버튼으로 읽으므로 아니다)
//==============================================================================
fn is_extra_axis_code(gilrs_gamepad: &gilrs::Gamepad, code: gilrs::ev::Code) -> bool {
	match gilrs_gamepad.axis_or_btn_name(code) {
		None => {
			true
		}
		Some(gilrs::ev::AxisOrBtn::Axis(axis)) => {
			axis == Axis::Unknown
		}
		Some(gilrs::ev::AxisOrBtn::Btn(_)) => {
			false
		}
	}
}

//==============================================================================
/// gilrs 입력원. (데스크탑, gilrs 를 들고 W3C 꼴 목록을 만든다)
//==============================================================================
pub(crate) struct GamepadReader {
	gilrs: gilrs::Gilrs,
	/// 떨고 있는 진동과 끝나는 때. (gilrs 는 효과 손잡이를 놓으면 바로 멈추므로 끝날 때까지 든다)
	vibration_effect_list: Vec<(gilrs::ff::Effect, web_time::Instant)>,
	/// 패드 index 마다 표준 버튼 뒤에 붙인 단추 코드. (처음 움직인 차례, 번호가 17 부터의 버튼 번호)
	extra_button_code_table: HashMap<usize, Vec<gilrs::ev::Code>>,
	/// 패드 index 마다 표준 축 뒤에 붙인 축 코드. (처음 움직인 차례, 번호가 4 부터의 축 번호)
	extra_axis_code_table: HashMap<usize, Vec<gilrs::ev::Code>>,
	/// 다음 갱신에 넘길 연결과 해제. (목록을 그 자리에서 읽을 때 비운 사건)
	pending_read_result: GamepadReadResult,
}

impl GamepadReader {
	//==============================================================================
	/// 생성. (기본 필터는 끄고 진동은 켠다. 게임패드를 모르는 플랫폼이면 패드가 없는 것처럼 돈다)
	//==============================================================================
	pub(crate) fn create() -> Option<GamepadReader> {
		let gilrs_builder = GilrsBuilder::new().with_default_filters(false).with_force_feedback(true);
		match gilrs_builder.build() {
			Ok(gilrs) => {
				Some(GamepadReader::from_gilrs(gilrs))
			}
			Err(gilrs::Error::NotImplemented(gilrs)) => {
				write_log("[GamepadManager] 이 플랫폼은 게임패드를 지원하지 않습니다.");
				Some(GamepadReader::from_gilrs(gilrs))
			}
			Err(error) => {
				write_log(&format!("[GamepadManager] gilrs 를 만들지 못했습니다: {}", error));
				None
			}
		}
	}

	//==============================================================================
	/// gilrs 로 만들기.
	//==============================================================================
	fn from_gilrs(gilrs: gilrs::Gilrs) -> GamepadReader {
		GamepadReader {
			gilrs,
			vibration_effect_list: Vec::new(),
			extra_button_code_table: HashMap::new(),
			extra_axis_code_table: HashMap::new(),
			pending_read_result: GamepadReadResult::default(),
		}
	}

	//==============================================================================
	/// 연결된 패드를 모두 떨기. (macOS: gilrs 패드의 OS 이름을 연결 차례로 넘겨 플랫폼 층이 짝인 GCController 를 떤다)
	//==============================================================================
	#[cfg(target_os = "macos")]
	pub(crate) fn vibrate(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		let gamepad_name_list: Vec<String> = self.gilrs.gamepads().map(|(_, gilrs_gamepad)| gilrs_gamepad.os_name().to_string()).collect();
		crate::platform::vibrate_gamepads(&gamepad_name_list, strong_magnitude, weak_magnitude, duration_milliseconds);
	}

	//==============================================================================
	/// 진동을 대는 연결된 패드를 모두 떨기. (gilrs force feedback, 무거운 모터 Strong 과 가벼운 모터 Weak)
	//==============================================================================
	#[cfg(not(target_os = "macos"))]
	pub(crate) fn vibrate(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Repeat, Replay, Ticks};
		let gamepad_id_list: Vec<gilrs::GamepadId> = self.gilrs.gamepads().filter(|(_, gilrs_gamepad)| gilrs_gamepad.is_ff_supported()).map(|(gamepad_id, _)| gamepad_id).collect();
		if gamepad_id_list.is_empty() || duration_milliseconds == 0 {
			return;
		}
		let play_ticks = Ticks::from_ms(duration_milliseconds);
		let scheduling = Replay {
			play_for: play_ticks,
			..Default::default()
		};
		let strong_effect = BaseEffect {
			kind: BaseEffectType::Strong { magnitude: (strong_magnitude * u16::MAX as f64) as u16 },
			scheduling,
			..Default::default()
		};
		let weak_effect = BaseEffect {
			kind: BaseEffectType::Weak { magnitude: (weak_magnitude * u16::MAX as f64) as u16 },
			scheduling,
			..Default::default()
		};
		let effect_result = EffectBuilder::new().add_effect(strong_effect).add_effect(weak_effect).gamepads(&gamepad_id_list).repeat(Repeat::For(play_ticks)).finish(&mut self.gilrs);
		match effect_result {
			Ok(effect) => {
				if effect.play().is_ok() {
					let end_instant = web_time::Instant::now() + std::time::Duration::from_millis(duration_milliseconds as u64);
					self.vibration_effect_list.push((effect, end_instant));
				}
			}
			Err(error) => {
				write_log(&format!("[GamepadManager] 진동을 만들지 못했습니다: {}", error));
			}
		}
	}

	//==============================================================================
	/// 지금 목록 읽기. (이벤트를 비워야 gilrs 의 상태가 갱신된다, 연결과 해제는 다음 read_gamepads 에 넘긴다, 끝난 진동은 놓는다)
	//==============================================================================
	pub(crate) fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		let now = web_time::Instant::now();
		self.vibration_effect_list.retain(|(_, end_instant)| *end_instant > now);
		while let Some(event) = self.gilrs.next_event() {
			let hardware_index = usize::from(event.id);
			match event.event {
				gilrs::EventType::Connected => {
					self.pending_read_result.connected_gamepad_index_list.push(hardware_index);
				}
				gilrs::EventType::Disconnected => {
					self.pending_read_result.disconnected_gamepad_index_list.push(hardware_index);
					self.extra_button_code_table.remove(&hardware_index);
					self.extra_axis_code_table.remove(&hardware_index);
					#[cfg(target_os = "macos")]
					{
						crate::platform::release_disconnected_gamepad_haptics();
					}
				}
				_ => {
				}
			}
		}
		let mut gamepad_list: Vec<Option<Gamepad>> = Vec::new();
		for (gamepad_id, gilrs_gamepad) in self.gilrs.gamepads() {
			let mut gamepad = create_gamepad_from_gilrs(gamepad_id, &gilrs_gamepad);
			let hardware_index = gamepad.index;
			append_extra_elements(&mut self.extra_button_code_table, &mut self.extra_axis_code_table, &mut gamepad, &gilrs_gamepad);
			if gamepad_list.len() <= hardware_index {
				gamepad_list.resize(hardware_index + 1, None);
			}
			gamepad_list[hardware_index] = Some(gamepad);
		}
		gamepad_list
	}

	//==============================================================================
	/// 갱신 읽기. (지금 목록과, 지난 갱신 뒤의 연결과 해제)
	//==============================================================================
	pub(crate) fn read_gamepads(&mut self) -> GamepadReadResult {
		let gamepad_list = self.read_gamepad_list();
		let mut read_result = std::mem::take(&mut self.pending_read_result);
		read_result.gamepad_list = gamepad_list;
		read_result
	}
}

//==============================================================================
/// 플레이스테이션 패드의 터치패드 단추 자리. (크롬 MapperDualshock4, MapperDualSense, MapperPs4Ps5)
/// - 플레이스테이션 패드가 아니면 None. 맞으면 Some 이고, 안의 값은 터치패드 단추의 gilrs 원시 코드(Code::into_u32)다. 터치패드 단추가 없는 장치면 Some(None).
/// - operating_system 은 std::env::consts::OS 꼴이다. (시험이 플랫폼마다 부른다) hid_version 은 gilrs uuid 의 판 번호(리눅스 input_id.version, bcdHID)다.
//==============================================================================
fn find_playstation_touchpad_code(operating_system: &str, vendor_id: Option<u16>, product_id: Option<u16>, hid_version: u16) -> Option<Option<u32>> {
	if vendor_id != Some(PLAYSTATION_VENDOR_ID) {
		return None;
	}
	if !product_id.map(|product_id| PLAYSTATION_TOUCHPAD_PRODUCT_ID_LIST.contains(&product_id)).unwrap_or(false) {
		return None;
	}
	match operating_system {
		"macos" => {
			// IOKit 단추 쪽의 쓰임은 1 부터다. (gilrs 가 쓰임 차례로 단추 목록을 지어 b13 이 쓰임 14)
			Some(Some((HID_BUTTON_USAGE_PAGE << 16) | (PLAYSTATION_TOUCHPAD_RAW_BUTTON_INDEX + 1)))
		}
		"windows" => {
			// Windows.Gaming.Input RawGameController 의 단추 번호. (gilrs 의 단추 종류는 0)
			Some(Some(PLAYSTATION_TOUCHPAD_RAW_BUTTON_INDEX))
		}
		"linux" => {
			if (hid_version & LINUX_PATCHED_HID_VERSION_MASK) != 0 {
				return Some(None);
			}
			// hid-generic 은 게임패드 HID 단추 n 을 BTN_GAMEPAD + n - 1 로 낸다. (gilrs 와 joydev 가 코드 차례로 단추 목록을 지어 b13 이 BTN_GAMEPAD + 13)
			Some(Some((LINUX_EVENT_KEY_TYPE << 16) | (LINUX_FIRST_GAMEPAD_BUTTON_CODE + PLAYSTATION_TOUCHPAD_RAW_BUTTON_INDEX)))
		}
		_ => {
			None
		}
	}
}

//==============================================================================
/// gilrs uuid 의 판 번호. (SDL GUID 꼴, 13, 14번째 바이트가 작은 쪽부터의 판 번호)
//==============================================================================
fn read_uuid_version(uuid: &[u8; 16]) -> u16 {
	u16::from_le_bytes([uuid[12], uuid[13]])
}

//==============================================================================
/// gilrs 단추 상태를 W3C 버튼으로. (표준 버튼처럼 값이 30/255 를 넘으면 눌림, 눌린 디지털 단추의 값은 1)
//==============================================================================
fn convert_button_data(button_data: Option<&gilrs::ev::state::ButtonData>) -> GamepadButton {
	let (raw_pressed, raw_value) = match button_data {
		Some(button_data) => {
			(button_data.is_pressed(), button_data.value())
		}
		None => {
			(false, 0.0)
		}
	};
	let is_pressed = raw_pressed || raw_value > BUTTON_PRESSED_THRESHOLD as f32;
	let mut button_value = raw_value.clamp(0.0, 1.0);
	if is_pressed && button_value <= 0.0 {
		button_value = 1.0;
	}
	GamepadButton {
		pressed: is_pressed,
		value: button_value as f64,
	}
}

//==============================================================================
/// 표준 버튼과 축 뒤에 gilrs 가 알린 나머지 단추와 축 붙이기. (처음 움직인 차례로 번호를 매겨 그 뒤로는 번호가 바뀌지 않는다)
/// - 단추는 표준 버튼처럼 값이 30/255 를 넘으면 눌림, 눌린 디지털 단추의 값은 1 이다.
/// - 플레이스테이션 패드는 크롬처럼 터치패드 단추 하나만 TOUCHPAD(17) 에 붙인다. (누른 적이 없으면 뗀 상태, 터치패드가 없는 장치면 붙이지 않는다)
//==============================================================================
fn append_extra_elements(extra_button_code_table: &mut HashMap<usize, Vec<gilrs::ev::Code>>, extra_axis_code_table: &mut HashMap<usize, Vec<gilrs::ev::Code>>, gamepad: &mut Gamepad, gilrs_gamepad: &gilrs::Gamepad) {
	let gamepad_state = gilrs_gamepad.state();
	let hid_version = read_uuid_version(&gilrs_gamepad.uuid());
	if let Some(touchpad_code_value) = find_playstation_touchpad_code(std::env::consts::OS, gilrs_gamepad.vendor_id(), gilrs_gamepad.product_id(), hid_version) {
		if let Some(touchpad_code_value) = touchpad_code_value {
			let touchpad_button_data = gamepad_state.buttons().find(|(code, _)| code.into_u32() == touchpad_code_value).map(|(_, button_data)| button_data);
			gamepad.buttons.push(convert_button_data(touchpad_button_data));
		}
		return;
	}
	let extra_button_code_list = extra_button_code_table.entry(gamepad.index).or_default();
	let mut new_button_code_list: Vec<gilrs::ev::Code> = gamepad_state.buttons().map(|(code, _)| code).filter(|code| is_extra_button_code(gilrs_gamepad, *code) && !extra_button_code_list.contains(code)).collect();
	new_button_code_list.sort_by_key(|code| code.into_u32());
	extra_button_code_list.extend(new_button_code_list);
	for code in extra_button_code_list.iter() {
		gamepad.buttons.push(convert_button_data(gamepad_state.button_data(*code)));
	}
	let extra_axis_code_list = extra_axis_code_table.entry(gamepad.index).or_default();
	let mut new_axis_code_list: Vec<gilrs::ev::Code> = gamepad_state.axes().map(|(code, _)| code).filter(|code| is_extra_axis_code(gilrs_gamepad, *code) && !extra_axis_code_list.contains(code)).collect();
	new_axis_code_list.sort_by_key(|code| code.into_u32());
	extra_axis_code_list.extend(new_axis_code_list);
	for code in extra_axis_code_list.iter() {
		let axis_value = gamepad_state.axis_data(*code).map(|axis_data| axis_data.value()).unwrap_or(0.0);
		gamepad.axes.push(zero_if_falsy(axis_value as f64));
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::gamepadmanager::{GamepadAnalogStickCode, GamepadTriggerCode};

	//==============================================================================
	/// 시험용 가짜 패드. (눌린 버튼과 값, 축 값을 직접 준다)
	//==============================================================================
	struct TestElementReader {
		button_list: Vec<(Button, GamepadButton)>,
		axis_list: Vec<(Axis, f64)>,
	}

	impl GamepadElementReader for TestElementReader {
		//==============================================================================
		/// 버튼 읽기.
		//==============================================================================
		fn read_button(&self, button: Button) -> GamepadButton {
			for (listed_button, listed_state) in self.button_list.iter() {
				if *listed_button == button {
					return *listed_state;
				}
			}
			GamepadButton {
				pressed: false,
				value: 0.0,
			}
		}

		//==============================================================================
		/// 축 읽기.
		//==============================================================================
		fn read_axis(&self, axis: Axis) -> f64 {
			for (listed_axis, listed_value) in self.axis_list.iter() {
				if *listed_axis == axis {
					return *listed_value;
				}
			}
			0.0
		}
	}

	//==============================================================================
	/// 가짜 패드에서 버튼 하나만 디지털로 눌러 읽는다.
	//==============================================================================
	fn read_with_pressed_button(button: Button) -> Gamepad {
		let element_reader = TestElementReader {
			button_list: vec![(button, GamepadButton { pressed: true, value: 1.0 })],
			axis_list: Vec::new(),
		};
		create_standard_gamepad(0, "test", &element_reader)
	}

	//==============================================================================
	/// gilrs 버튼이 W3C 번호(원본 GamepadButtonCode)로 간다.
	//==============================================================================
	#[test]
	fn button_index_mapping() {
		let expected_mapping_list = [
			(Button::South, GamepadButtonCode::A_CROSS),
			(Button::East, GamepadButtonCode::B_CIRCLE),
			(Button::West, GamepadButtonCode::X_SQUARE),
			(Button::North, GamepadButtonCode::Y_TRIANGLE),
			(Button::LeftTrigger, GamepadButtonCode::L1),
			(Button::RightTrigger, GamepadButtonCode::R1),
			(Button::LeftTrigger2, GamepadButtonCode::L2),
			(Button::RightTrigger2, GamepadButtonCode::R2),
			(Button::Select, GamepadButtonCode::SHARE_VIEW),
			(Button::Start, GamepadButtonCode::OPTIONS_MENU),
			(Button::LeftThumb, GamepadButtonCode::L3),
			(Button::RightThumb, GamepadButtonCode::R3),
			(Button::DPadUp, GamepadButtonCode::DPAD_UP),
			(Button::DPadDown, GamepadButtonCode::DPAD_DOWN),
			(Button::DPadLeft, GamepadButtonCode::DPAD_LEFT),
			(Button::DPadRight, GamepadButtonCode::DPAD_RIGHT),
			(Button::Mode, GamepadButtonCode::HOME_PS),
		];
		assert_eq!(expected_mapping_list.len(), STANDARD_BUTTON_COUNT);
		for (button, expected_button_index) in expected_mapping_list {
			let gamepad = read_with_pressed_button(button);
			assert_eq!(gamepad.buttons.len(), STANDARD_BUTTON_COUNT);
			for (button_index, gamepad_button) in gamepad.buttons.iter().enumerate() {
				let is_expected_pressed = button_index == expected_button_index;
				assert_eq!(gamepad_button.pressed, is_expected_pressed, "{:?} -> {}", button, button_index);
			}
		}
		assert_eq!(GamepadTriggerCode::L2, GamepadButtonCode::L2);
		assert_eq!(GamepadTriggerCode::R2, GamepadButtonCode::R2);
	}

	//==============================================================================
	/// 축은 W3C 순서이고 Y 는 아래가 양수다.
	//==============================================================================
	#[test]
	fn axis_index_mapping() {
		let element_reader = TestElementReader {
			button_list: Vec::new(),
			axis_list: vec![(Axis::LeftStickX, -0.25), (Axis::LeftStickY, 0.5), (Axis::RightStickX, 0.75), (Axis::RightStickY, -1.0)],
		};
		let gamepad = create_standard_gamepad(3, "test", &element_reader);
		assert_eq!(gamepad.index, 3);
		assert_eq!(gamepad.axes.len(), STANDARD_AXIS_COUNT);
		assert_eq!(gamepad.axes[GamepadAnalogStickCode::LEFT_X], -0.25);
		assert_eq!(gamepad.axes[GamepadAnalogStickCode::LEFT_Y], -0.5);
		assert_eq!(gamepad.axes[GamepadAnalogStickCode::RIGHT_X], 0.75);
		assert_eq!(gamepad.axes[GamepadAnalogStickCode::RIGHT_Y], 1.0);

		// 가만히 있는 Y 축은 -0 이 아니라 0.
		let resting_reader = TestElementReader {
			button_list: Vec::new(),
			axis_list: Vec::new(),
		};
		let resting_gamepad = create_standard_gamepad(0, "test", &resting_reader);
		assert!(resting_gamepad.axes[GamepadAnalogStickCode::LEFT_Y].is_sign_positive());
	}

	//==============================================================================
	/// 트리거는 값이 30/255 를 넘으면 눌림이고 값은 그대로 간다.
	//==============================================================================
	#[test]
	fn trigger_pressed_threshold() {
		let element_reader = TestElementReader {
			button_list: vec![
				(Button::LeftTrigger2, GamepadButton { pressed: false, value: 0.1 }),
				(Button::RightTrigger2, GamepadButton { pressed: false, value: 0.2 }),
			],
			axis_list: Vec::new(),
		};
		let gamepad = create_standard_gamepad(0, "test", &element_reader);
		let left_trigger = gamepad.buttons[GamepadButtonCode::L2];
		let right_trigger = gamepad.buttons[GamepadButtonCode::R2];
		assert!(!left_trigger.pressed);
		assert_eq!(left_trigger.value, 0.1);
		assert!(right_trigger.pressed);
		assert_eq!(right_trigger.value, 0.2);
	}

	//==============================================================================
	/// 축(햇 스위치)으로 오는 십자키는 버튼 12~15 가 된다.
	//==============================================================================
	#[test]
	fn directional_pad_from_hat_axis() {
		let element_reader = TestElementReader {
			button_list: Vec::new(),
			axis_list: vec![(Axis::DPadX, -1.0), (Axis::DPadY, 1.0)],
		};
		let gamepad = create_standard_gamepad(0, "test", &element_reader);
		assert!(gamepad.buttons[GamepadButtonCode::DPAD_LEFT].pressed);
		assert_eq!(gamepad.buttons[GamepadButtonCode::DPAD_LEFT].value, 1.0);
		assert!(gamepad.buttons[GamepadButtonCode::DPAD_UP].pressed);
		assert!(!gamepad.buttons[GamepadButtonCode::DPAD_RIGHT].pressed);
		assert!(!gamepad.buttons[GamepadButtonCode::DPAD_DOWN].pressed);
	}

	//==============================================================================
	/// 데스크탑 패드 이름은 크롬 id 꼴이다.
	//==============================================================================
	#[test]
	fn desktop_gamepad_identifier() {
		let play_station_identifier = create_desktop_gamepad_identifier("Wireless Controller", Some(0x054c), Some(0x09cc));
		assert_eq!(play_station_identifier, "Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 09cc)");
		let unknown_identifier = create_desktop_gamepad_identifier("Pad", None, None);
		assert_eq!(unknown_identifier, "Pad (STANDARD GAMEPAD)");
	}

	//==============================================================================
	/// 플레이스테이션 패드의 터치패드 단추 자리. (크롬 MapperDualshock4, MapperDualSense 의 `input.buttons[13]`, 리눅스 고친 드라이버는 MapperPs4Ps5 라 없음)
	//==============================================================================
	#[test]
	fn playstation_touchpad_code() {
		let dual_sense_product_id = Some(0x0ce6);
		let sony_vendor_id = Some(0x054c);
		assert_eq!(find_playstation_touchpad_code("macos", sony_vendor_id, dual_sense_product_id, 0), Some(Some(0x0009_000e)));
		assert_eq!(find_playstation_touchpad_code("windows", sony_vendor_id, Some(0x09cc), 0), Some(Some(13)));
		assert_eq!(find_playstation_touchpad_code("linux", sony_vendor_id, Some(0x05c4), 0x0111), Some(Some(0x0001_013d)));
		assert_eq!(find_playstation_touchpad_code("linux", sony_vendor_id, dual_sense_product_id, 0x8111), Some(None));
		// 듀얼쇼크3, 다른 제조사, 번호를 모르는 패드, 다른 OS 는 그대로 둔다.
		assert_eq!(find_playstation_touchpad_code("macos", sony_vendor_id, Some(0x0268), 0), None);
		assert_eq!(find_playstation_touchpad_code("windows", Some(0x045e), Some(0x0ce6), 0), None);
		assert_eq!(find_playstation_touchpad_code("macos", None, None, 0), None);
		assert_eq!(find_playstation_touchpad_code("freebsd", sony_vendor_id, dual_sense_product_id, 0), None);
		// SDL GUID 꼴 uuid 의 판 번호. (리눅스 PS5 고친 드라이버 030000004c050000e60c000011810000)
		let uuid: [u8; 16] = [0x03, 0x00, 0x00, 0x00, 0x4c, 0x05, 0x00, 0x00, 0xe6, 0x0c, 0x00, 0x00, 0x11, 0x81, 0x00, 0x00];
		assert_eq!(read_uuid_version(&uuid), 0x8111);
	}
}
