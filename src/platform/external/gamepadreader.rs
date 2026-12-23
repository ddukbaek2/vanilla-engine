//==============================================================================
//! 바깥 갈래의 게임패드 읽개.
//! - GamepadManager 가 쓰는 입력원이다. 끼운 플랫폼의 read_gamepad_list 를 읽는다. 갱신 규칙은 갈래가 같이 쓰는 core/gamepadmanager.rs 에 있다.
//! - 플랫폼은 지금 상태만 준다. 연결과 해제는 지난 갱신의 목록과 견줘 여기서 낸다. (같은 자리의 이름이 바뀌면 떨어졌다가 붙은 것이다)
//==============================================================================
use super::runner::with_external_platform;
use crate::core::gamepadmanager::{Gamepad, GamepadReadResult};

//==============================================================================
/// 플랫폼 입력원.
//==============================================================================
pub(crate) struct GamepadReader {
	/// 지난 갱신에 있던 패드의 이름. (번호가 자리)
	previous_gamepad_id_list: Vec<Option<String>>,
}

impl GamepadReader {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn create() -> Option<GamepadReader> {
		Some(GamepadReader {
			previous_gamepad_id_list: Vec::new(),
		})
	}

	//==============================================================================
	/// 연결된 패드를 모두 떨기.
	//==============================================================================
	pub(crate) fn vibrate(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		with_external_platform(|external_platform| external_platform.vibrate_gamepads(strong_magnitude, weak_magnitude, duration_milliseconds));
	}

	//==============================================================================
	/// 지금 목록 읽기. (패드의 index 는 목록의 자리로 맞추고, connected 가 거짓인 자리는 비운다)
	//==============================================================================
	pub(crate) fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		let mut gamepad_list = with_external_platform(|external_platform| external_platform.read_gamepad_list()).unwrap_or_default();
		for (gamepad_index, gamepad_slot) in gamepad_list.iter_mut().enumerate() {
			if !gamepad_slot.as_ref().map(|gamepad| gamepad.connected).unwrap_or(false) {
				*gamepad_slot = None;
			}
			if let Some(gamepad) = gamepad_slot {
				gamepad.index = gamepad_index;
			}
		}
		gamepad_list
	}

	//==============================================================================
	/// 갱신 읽기. (지금 목록과, 지난 갱신 뒤의 연결과 해제)
	//==============================================================================
	pub(crate) fn read_gamepads(&mut self) -> GamepadReadResult {
		let gamepad_list = self.read_gamepad_list();
		let gamepad_id_list: Vec<Option<String>> = gamepad_list.iter().map(|gamepad_slot| gamepad_slot.as_ref().map(|gamepad| gamepad.id.clone())).collect();
		let mut read_result = GamepadReadResult::default();
		for gamepad_index in 0..gamepad_id_list.len().max(self.previous_gamepad_id_list.len()) {
			let gamepad_id = gamepad_id_list.get(gamepad_index).cloned().flatten();
			let previous_gamepad_id = self.previous_gamepad_id_list.get(gamepad_index).cloned().flatten();
			if gamepad_id == previous_gamepad_id {
				continue;
			}
			if previous_gamepad_id.is_some() {
				read_result.disconnected_gamepad_index_list.push(gamepad_index);
			}
			if gamepad_id.is_some() {
				read_result.connected_gamepad_index_list.push(gamepad_index);
			}
		}
		self.previous_gamepad_id_list = gamepad_id_list;
		read_result.gamepad_list = gamepad_list;
		read_result
	}
}
