//==============================================================================
//! 웹의 게임패드 읽개. (navigator.getGamepads())
//! - GamepadManager 가 쓰는 입력원이다. 원본처럼 navigator.getGamepads() 를 직접 읽어 브라우저가 주는 버튼과 축을 모두 받고,
//!   연결과 해제는 원본 engine.js 처럼 gamepadconnected / gamepaddisconnected 로 받는다. 갱신 규칙은 갈래가 같이 쓰는 core/gamepadmanager.rs 에 있다.
//! - 진동은 원본처럼 navigator.getGamepads() 의 vibrationActuator 에 dual-rumble 을 건다. (읽개를 만들지 않고도 떤다)
//==============================================================================
use crate::core::gamepadmanager::{write_log, Gamepad, GamepadButton, GamepadReadResult};

//==============================================================================
/// 브라우저 입력원. (웹, 원본처럼 navigator.getGamepads() 를 직접 읽는다)
//==============================================================================
pub(crate) struct GamepadReader {
	/// gamepadconnected / gamepaddisconnected 로 받은 패드 index 와 붙었는지. (리스너가 넣고 읽을 때 꺼낸다)
	connection_event_list: std::rc::Rc<std::cell::RefCell<Vec<(usize, bool)>>>,
}

impl GamepadReader {
	//==============================================================================
	/// 생성. (원본 engine.js 처럼 창에 gamepadconnected / gamepaddisconnected 리스너를 단다. 리스너는 페이지가 살아 있는 동안 산다)
	//==============================================================================
	pub(crate) fn create() -> Option<GamepadReader> {
		use wasm_bindgen::JsCast;
		let window = web_sys::window()?;
		let connection_event_list: std::rc::Rc<std::cell::RefCell<Vec<(usize, bool)>>> = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
		for (event_name, is_connected) in [("gamepadconnected", true), ("gamepaddisconnected", false)] {
			let connection_event_list_for_listener = connection_event_list.clone();
			let connection_listener: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)> = wasm_bindgen::closure::Closure::new(move |event: web_sys::Event| {
				let gamepad = js_sys::Reflect::get(&event, &wasm_bindgen::JsValue::from_str("gamepad")).unwrap_or(wasm_bindgen::JsValue::NULL);
				if let Some(hardware_index) = js_sys::Reflect::get(&gamepad, &wasm_bindgen::JsValue::from_str("index")).ok().and_then(|value| value.as_f64()) {
					connection_event_list_for_listener.borrow_mut().push((hardware_index as usize, is_connected));
				}
			});
			if window.add_event_listener_with_callback(event_name, connection_listener.as_ref().unchecked_ref()).is_err() {
				write_log(&format!("[GamepadManager] {} 리스너를 달지 못했습니다.", event_name));
			}
			connection_listener.forget();
		}
		Some(GamepadReader {
			connection_event_list,
		})
	}

	//==============================================================================
	/// 읽기. (연결 이벤트를 꺼내고, navigator.getGamepads() 의 패드마다 index, id, connected, 버튼 모두, 축 모두를 그대로 옮긴다)
	//==============================================================================
	pub(crate) fn read_gamepads(&mut self) -> GamepadReadResult {
		let mut read_result = GamepadReadResult::default();
		for (hardware_index, is_connected) in self.connection_event_list.borrow_mut().drain(..) {
			if is_connected {
				read_result.connected_gamepad_index_list.push(hardware_index);
			}
			else {
				read_result.disconnected_gamepad_index_list.push(hardware_index);
			}
		}
		read_result.gamepad_list = self.read_gamepad_list();
		read_result
	}

	//==============================================================================
	/// 지금 목록 읽기. (navigator.getGamepads(), 번호가 index)
	//==============================================================================
	pub(crate) fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		let mut gamepad_list: Vec<Option<Gamepad>> = Vec::new();
		for gamepad in read_browser_gamepads().into_iter().flatten() {
			let hardware_index = gamepad.index;
			if gamepad_list.len() <= hardware_index {
				gamepad_list.resize(hardware_index + 1, None);
			}
			gamepad_list[hardware_index] = Some(gamepad);
		}
		gamepad_list
	}
}

//==============================================================================
/// navigator.getGamepads() 읽기. (빈 칸은 None, 브라우저가 주는 버튼과 축을 모두 옮긴다)
//==============================================================================
fn read_browser_gamepads() -> Vec<Option<Gamepad>> {
	use wasm_bindgen::{JsCast, JsValue};
	let mut gamepad_list: Vec<Option<Gamepad>> = Vec::new();
	let navigator = match web_sys::window() {
		Some(window) => {
			window.navigator()
		}
		None => {
			return gamepad_list;
		}
	};
	let get_gamepads_function: js_sys::Function = match js_sys::Reflect::get(&navigator, &JsValue::from_str("getGamepads")).ok().and_then(|value| value.dyn_into().ok()) {
		Some(get_gamepads_function) => {
			get_gamepads_function
		}
		None => {
			return gamepad_list;
		}
	};
	let gamepad_array: js_sys::Array = match get_gamepads_function.call0(&navigator).ok().and_then(|value| js_sys::Array::try_from(value).ok()) {
		Some(gamepad_array) => {
			gamepad_array
		}
		None => {
			return gamepad_list;
		}
	};
	let read_property = |object: &JsValue, name: &str| -> JsValue {
		js_sys::Reflect::get(object, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
	};
	for browser_gamepad in gamepad_array.iter() {
		if browser_gamepad.is_null() || browser_gamepad.is_undefined() {
			gamepad_list.push(None);
			continue;
		}
		let index = read_property(&browser_gamepad, "index").as_f64().unwrap_or(0.0) as usize;
		let id = read_property(&browser_gamepad, "id").as_string().unwrap_or_default();
		let mut gamepad = Gamepad {
			index,
			id,
			connected: read_property(&browser_gamepad, "connected").as_bool().unwrap_or(false),
			buttons: Vec::new(),
			axes: Vec::new(),
		};
		if let Ok(button_array) = read_property(&browser_gamepad, "buttons").dyn_into::<js_sys::Array>() {
			for browser_button in button_array.iter() {
				gamepad.buttons.push(GamepadButton {
					pressed: read_property(&browser_button, "pressed").as_bool().unwrap_or(false),
					value: read_property(&browser_button, "value").as_f64().unwrap_or(0.0) as f64,
				});
			}
		}
		if let Ok(axis_array) = read_property(&browser_gamepad, "axes").dyn_into::<js_sys::Array>() {
			for axis_value in axis_array.iter() {
				gamepad.axes.push(axis_value.as_f64().unwrap_or(0.0) as f64);
			}
		}
		gamepad_list.push(Some(gamepad));
	}
	gamepad_list
}

//==============================================================================
/// 브라우저 패드 떨기. (원본처럼 navigator.getGamepads() 의 vibrationActuator.playEffect("dual-rumble"), 없으면 건너뛴다)
//==============================================================================
pub(crate) fn vibrate_browser_gamepads(strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
	use wasm_bindgen::{JsCast, JsValue};
	let window = match web_sys::window() {
		Some(window) => {
			window
		}
		None => {
			return;
		}
	};
	let navigator = window.navigator();
	let get_gamepads_function: js_sys::Function = match js_sys::Reflect::get(&navigator, &JsValue::from_str("getGamepads")).ok().and_then(|value| value.dyn_into().ok()) {
		Some(get_gamepads_function) => {
			get_gamepads_function
		}
		None => {
			return;
		}
	};
	let gamepad_array: js_sys::Array = match get_gamepads_function.call0(&navigator).ok().and_then(|value| js_sys::Array::try_from(value).ok()) {
		Some(gamepad_array) => {
			gamepad_array
		}
		None => {
			return;
		}
	};
	let effect_parameters = js_sys::Object::new();
	let _ = js_sys::Reflect::set(&effect_parameters, &JsValue::from_str("duration"), &JsValue::from_f64(duration_milliseconds as f64));
	let _ = js_sys::Reflect::set(&effect_parameters, &JsValue::from_str("strongMagnitude"), &JsValue::from_f64(strong_magnitude as f64));
	let _ = js_sys::Reflect::set(&effect_parameters, &JsValue::from_str("weakMagnitude"), &JsValue::from_f64(weak_magnitude as f64));
	for gamepad in gamepad_array.iter() {
		if gamepad.is_null() || gamepad.is_undefined() {
			continue;
		}
		let vibration_actuator = match js_sys::Reflect::get(&gamepad, &JsValue::from_str("vibrationActuator")) {
			Ok(vibration_actuator) => {
				vibration_actuator
			}
			Err(_) => {
				continue;
			}
		};
		if vibration_actuator.is_null() || vibration_actuator.is_undefined() {
			continue;
		}
		let play_effect_function: js_sys::Function = match js_sys::Reflect::get(&vibration_actuator, &JsValue::from_str("playEffect")).ok().and_then(|value| value.dyn_into().ok()) {
			Some(play_effect_function) => {
				play_effect_function
			}
			None => {
				continue;
			}
		};
		// 앞 진동이 끝나기 전에 부르면 앞 약속이 거절된다. 이어서 떠는 것이라 흘린다.
		if let Ok(effect_promise) = play_effect_function.call2(&vibration_actuator, &JsValue::from_str("dual-rumble"), &effect_parameters) {
			if let Ok(effect_promise) = effect_promise.dyn_into::<js_sys::Promise>() {
				let ignore_rejection: wasm_bindgen::closure::Closure<dyn FnMut(JsValue)> = wasm_bindgen::closure::Closure::new(|_: JsValue| {
				});
				let _ = effect_promise.catch(&ignore_rejection);
				ignore_rejection.forget();
			}
		}
	}
}
