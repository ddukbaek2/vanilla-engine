//==============================================================================
//! 맥의 배타 전체 화면. (macOS 만, Engine::set_exclusive_fullscreen)
//! - winit 의 Fullscreen::Exclusive 를 쓰지 않는다. 그 길은 CGDisplayCapture 로 모니터를 통째로 잡아 배타 전체 화면인 동안 다른 앱으로 넘어갈 수 없다.
//!   여기서는 모니터를 잡지 않고 해상도만 CGDisplaySetDisplayMode 로 바꾸고, 창은 테두리 없이 화면을 덮는다.
//! - 창에서 들어가면 winit 의 set_simple_fullscreen 으로 덮는다. (넘어가는 그림 없이 바로 된다) 경계 없는 전체 화면(맥의 전체 화면 공간)에서 들어가면 그 공간에 둔 채 해상도만 바꾼다.
//! - 다른 앱으로 넘어가면 모니터를 원래 해상도로 돌려놓고, 돌아오면 고른 해상도로 다시 바꾼다. 창은 접지 않는다. (맥은 앱을 바꿔도 접은 창을 펴지 않는다)
//! - 모니터의 크기가 바뀐 것은 다음 이벤트에 알려진다. 그래서 창은 프레임마다 모니터에 맞는지 보고 맞춘다. (follow)
//! - 바꾼 해상도는 프로그램이 끝나면, 패닉이나 강제 종료여도 운영체제가 되돌린다. (CGDisplaySetDisplayMode 의 약속)
//==============================================================================
use crate::core::engine::MonitorMode;
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_core_graphics::{CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode, CGDisplayMode, CGDisplaySetDisplayMode, CGError};
use std::cell::RefCell;
use winit::dpi::LogicalSize;
use winit::platform::macos::{MonitorHandleExtMacOS, WindowExtMacOS};
use winit::window::Window;

/// 해상도를 바꾼 뒤 창을 모니터에 맞춰 보는 프레임 수의 끝. (운영체제가 창의 자리를 받지 않을 때 끝없이 다투지 않게)
const FOLLOW_FRAME_LIMIT: u32 = 600;

thread_local! {
	/// 지금의 배타 전체 화면. (아니면 None)
	static EXCLUSIVE_FULLSCREEN: RefCell<Option<MacExclusiveFullscreen>> = const { RefCell::new(None) };
}

//==============================================================================
/// 배타 전체 화면 하나.
//==============================================================================
struct MacExclusiveFullscreen {
	/// 해상도를 바꾼 모니터.
	display_identifier: u32,
	/// 고른 해상도.
	display_mode: CFRetained<CGDisplayMode>,
	/// 들어가기 앞의 해상도.
	original_display_mode: CFRetained<CGDisplayMode>,
	/// 맥의 전체 화면 공간에 있는 창인지. (경계 없는 전체 화면에서 들어온 것, 아니면 창이 스스로 화면을 덮는다)
	is_fullscreen_space: bool,
	/// 다른 앱으로 넘어가 모니터를 돌려놓은 동안인지.
	is_suspended: bool,
	/// 해상도를 바꾼 뒤 창을 맞춰 본 프레임 수.
	follow_frame_count: u32,
}

impl MacExclusiveFullscreen {
	//==============================================================================
	/// 모니터의 해상도 바꾸기.
	///
	/// # 돌려줌
	/// 바뀌었으면 true.
	//==============================================================================
	fn apply(&mut self, is_suspended: bool) -> bool {
		let display_mode = if is_suspended { &self.original_display_mode } else { &self.display_mode };
		// SAFETY: 살아 있는 해상도 객체를 넘기고 options 는 문서대로 비운다.
		let is_applied = unsafe { CGDisplaySetDisplayMode(self.display_identifier, Some(display_mode), None) } == CGError::Success;
		if is_applied {
			self.is_suspended = is_suspended;
			self.follow_frame_count = 0;
		}
		is_applied
	}
}

//==============================================================================
/// 모니터의 해상도 가운데 고른 것 찾기. (픽셀 크기가 같은 것 가운데 주사율이 가장 가까운 것, 같으면 화면 배율이 지금과 가까운 것)
/// - 고른 주사율이 0 이면 가장 높은 것이다. 주사율을 0 으로 주는 모니터는 주사율이 하나라 어느 것이든 맞는 것으로 친다.
//==============================================================================
fn find_display_mode(display_identifier: u32, monitor_mode: MonitorMode, original_display_mode: &CGDisplayMode) -> Option<CFRetained<CGDisplayMode>> {
	let read_scale = |display_mode: &CGDisplayMode| CGDisplayMode::pixel_width(Some(display_mode)) as f64 / CGDisplayMode::width(Some(display_mode)).max(1) as f64;
	let original_scale = read_scale(original_display_mode);
	// SAFETY: options 는 비워도 된다. 돌려주는 배열의 원소는 문서대로 모두 CGDisplayMode 다.
	let display_mode_list = unsafe { CFRetained::cast_unchecked::<CFArray<CGDisplayMode>>(CGDisplayCopyAllDisplayModes(display_identifier, None)?) };
	let rate = |display_mode: &CGDisplayMode| {
		let refresh_rate = CGDisplayMode::refresh_rate(Some(display_mode));
		let refresh_rate_difference = if monitor_mode.refresh_rate <= 0.0 {
			-refresh_rate
		}
		else if refresh_rate > 0.0 {
			(refresh_rate - monitor_mode.refresh_rate).abs()
		}
		else {
			0.0
		};
		(refresh_rate_difference, (read_scale(display_mode) - original_scale).abs())
	};
	display_mode_list
		.iter()
		.filter(|display_mode| (CGDisplayMode::pixel_width(Some(display_mode)), CGDisplayMode::pixel_height(Some(display_mode))) == (monitor_mode.width as usize, monitor_mode.height as usize))
		.min_by(|left, right| rate(left).partial_cmp(&rate(right)).unwrap_or(std::cmp::Ordering::Equal))
}

//==============================================================================
/// 들어가기. (이미 배타 전체 화면이면 해상도만 바꾼다)
///
/// # 인자
/// - `window`: 창.
/// - `monitor_mode`: 바꿀 해상도와 주사율. (모니터가 주는 목록의 것)
///
/// # 돌려줌
/// 되었으면 true. 맞는 해상도가 없거나 운영체제가 받지 않으면 아무것도 바꾸지 않고 false.
//==============================================================================
pub(super) fn enter(window: &Window, monitor_mode: MonitorMode) -> bool {
	EXCLUSIVE_FULLSCREEN.with(|exclusive_fullscreen| {
		let mut exclusive_fullscreen = exclusive_fullscreen.borrow_mut();
		if let Some(present) = exclusive_fullscreen.as_mut() {
			let Some(display_mode) = find_display_mode(present.display_identifier, monitor_mode, &present.original_display_mode) else {
				return false;
			};
			let previous_display_mode = std::mem::replace(&mut present.display_mode, display_mode);
			if present.is_suspended || present.apply(false) {
				return true;
			}
			present.display_mode = previous_display_mode;
			return false;
		}
		let Some(display_identifier) = window.current_monitor().map(|monitor| monitor.native_id()) else {
			return false;
		};
		let Some(original_display_mode) = CGDisplayCopyDisplayMode(display_identifier) else {
			return false;
		};
		let Some(display_mode) = find_display_mode(display_identifier, monitor_mode, &original_display_mode) else {
			return false;
		};
		let is_fullscreen_space = window.fullscreen().is_some();
		let mut entered = MacExclusiveFullscreen { display_identifier, display_mode, original_display_mode, is_fullscreen_space, is_suspended: false, follow_frame_count: 0 };
		// 창의 자리는 해상도를 바꾸기 앞에 기억되어야 한다. (나올 때 그 자리로 돌아온다)
		if !is_fullscreen_space {
			window.set_borderless_game(true);
			window.set_simple_fullscreen(true);
		}
		if !entered.apply(false) {
			release_window(window, is_fullscreen_space);
			return false;
		}
		*exclusive_fullscreen = Some(entered);
		true
	})
}

//==============================================================================
/// 화면을 덮던 창 돌려놓기. (전체 화면 공간의 창은 그대로 둔다)
//==============================================================================
fn release_window(window: &Window, is_fullscreen_space: bool) {
	if !is_fullscreen_space {
		window.set_simple_fullscreen(false);
		window.set_borderless_game(false);
	}
}

//==============================================================================
/// 나오기. (모니터를 원래 해상도로 돌리고 창을 들어가기 앞으로 되돌린다, 배타 전체 화면이 아니면 아무것도 하지 않는다)
/// - 경계 없는 전체 화면에서 들어왔으면 경계 없는 전체 화면으로 나온다.
//==============================================================================
pub(super) fn leave(window: &Window) {
	let Some(mut left) = EXCLUSIVE_FULLSCREEN.with(|exclusive_fullscreen| exclusive_fullscreen.borrow_mut().take()) else {
		return;
	};
	if !left.is_suspended {
		left.apply(true);
	}
	release_window(window, left.is_fullscreen_space);
}

//==============================================================================
/// 배타 전체 화면인지. (다른 앱으로 넘어가 모니터를 돌려놓은 동안도 그렇다)
//==============================================================================
pub(super) fn is_active() -> bool {
	EXCLUSIVE_FULLSCREEN.with(|exclusive_fullscreen| exclusive_fullscreen.borrow().is_some())
}

//==============================================================================
/// 앱의 포커스가 바뀜. (잃으면 모니터를 돌려놓고, 돌아오면 고른 해상도로 다시 바꾼다)
//==============================================================================
pub(super) fn handle_focus(is_focused: bool) {
	EXCLUSIVE_FULLSCREEN.with(|exclusive_fullscreen| {
		if let Some(present) = exclusive_fullscreen.borrow_mut().as_mut().filter(|present| present.is_suspended == is_focused) {
			present.apply(!is_focused);
		}
	});
}

//==============================================================================
/// 프레임마다 창을 모니터에 맞추기.
/// - 전체 화면 공간에서 사용자가 스스로 나왔으면(초록 단추) 해상도도 돌려놓고 끝낸다.
//==============================================================================
pub(super) fn follow(window: &Window) {
	let is_space_left = EXCLUSIVE_FULLSCREEN.with(|exclusive_fullscreen| {
		let mut exclusive_fullscreen = exclusive_fullscreen.borrow_mut();
		let Some(present) = exclusive_fullscreen.as_mut() else {
			return false;
		};
		if present.is_fullscreen_space {
			return window.fullscreen().is_none();
		}
		if present.follow_frame_count >= FOLLOW_FRAME_LIMIT {
			return false;
		}
		present.follow_frame_count += 1;
		let display_mode = if present.is_suspended { &present.original_display_mode } else { &present.display_mode };
		let monitor_size = LogicalSize::new(CGDisplayMode::width(Some(display_mode)) as f64, CGDisplayMode::height(Some(display_mode)) as f64);
		let Some(monitor) = window.available_monitors().find(|monitor| monitor.native_id() == present.display_identifier) else {
			return false;
		};
		if window.inner_size().to_logical::<f64>(window.scale_factor()) != monitor_size {
			let _ = window.request_inner_size(monitor_size);
		}
		if window.outer_position().is_ok_and(|position| position != monitor.position()) {
			window.set_outer_position(monitor.position());
		}
		false
	});
	if is_space_left {
		leave(window);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use objc2_core_graphics::CGMainDisplayID;

	//==============================================================================
	/// 모니터의 목록에서 고른 해상도를 찾는지. (읽기만 하고 모니터를 바꾸지 않는다, 모니터가 없는 기계에서는 볼 것이 없다)
	//==============================================================================
	#[test]
	fn display_mode_is_found_in_monitor_list() {
		let display_identifier = CGMainDisplayID();
		let Some(present) = CGDisplayCopyDisplayMode(display_identifier) else {
			return;
		};
		let read_size = |display_mode: &CGDisplayMode| (CGDisplayMode::pixel_width(Some(display_mode)) as u32, CGDisplayMode::pixel_height(Some(display_mode)) as u32);
		let (width, height) = read_size(&present);
		let refresh_rate = CGDisplayMode::refresh_rate(Some(&present));
		let found = find_display_mode(display_identifier, MonitorMode { width, height, refresh_rate }, &present).expect("지금 해상도");
		assert_eq!(read_size(&found), (width, height));
		assert_eq!(CGDisplayMode::refresh_rate(Some(&found)), refresh_rate);
		let fastest = find_display_mode(display_identifier, MonitorMode { width, height, refresh_rate: 0.0 }, &present).expect("가장 높은 주사율");
		assert_eq!(read_size(&fastest), (width, height));
		assert!(CGDisplayMode::refresh_rate(Some(&fastest)) >= refresh_rate);
		assert!(find_display_mode(display_identifier, MonitorMode { width: 123, height: 45, refresh_rate: 0.0 }, &present).is_none());
	}
}
