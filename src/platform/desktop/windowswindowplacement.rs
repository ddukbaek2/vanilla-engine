//==============================================================================
//! 윈도우의 전체 화면에서 나올 때 돌아올 창 자리. (desktop.rs 가 쓴다)
//! - winit 도 전체 화면에 들어갈 때 창 자리를 기억하지만 모니터의 해상도를 바꾼 뒤의 것이다. 해상도마다 배율이 다른 모니터에서는
//!   바꾸는 도중에 배율 바뀜(WM_DPICHANGED)이 와서 창이 이미 모니터를 채운 뒤라, 창으로 돌아오면 전체 화면 크기의 창이 된다.
//!   해상도를 이어 바꿔도 앞 해상도의 자리로 덮어쓴다. 그래서 들어가기 앞의 자리를 엔진이 기억했다가 돌아온 창에 다시 준다.
//! - 배율 바뀜은 해상도를 되돌린 뒤 늦게 오기도 하고, 그때 winit 은 창을 배율만큼 키우거나 줄인다. 돌아온 뒤 잠시는 배율이 바뀌어도 기억한 크기를 지킨다.
//==============================================================================

use std::cell::Cell;
use web_time::Instant;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, GetWindowRect, SetWindowPlacement, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED};
use winit::dpi::PhysicalSize;
use winit::event::InnerSizeWriter;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// 돌아온 뒤 이만큼은 늦게 오는 배율 바뀜을 기다린다. (초)
const SETTLE_SECONDS: f64 = 2.0;
/// 배율이 처음과 달라도 여기까지만 기다린다. (초, 그사이 사용자가 배율을 바꾼 것이다)
const LIMIT_SECONDS: f64 = 10.0;

//==============================================================================
/// 들어가기 앞의 창 자리.
//==============================================================================
#[derive(Clone, Copy)]
struct RememberedPlacement {
	/// 운영체제가 아는 창 자리. (최대화한 창이면 되돌렸을 때의 자리까지)
	placement: WINDOWPLACEMENT,
	/// 창의 바깥 네모. (화면 옆에 붙인 창은 placement 의 자리와 다르다. 최대화했거나 접힌 창이면 None)
	outer_rect: Option<RECT>,
	/// 창의 안쪽 크기. (돌아온 뒤 게임이 크기를 정하면 그 크기. 접힌 창이면 None)
	inner_size: Option<PhysicalSize<u32>>,
	scale_factor: f64,
	/// 창으로 돌아와 자리를 준 때. (전체 화면이거나 접어 둔 동안은 None)
	restored_time: Option<Instant>,
	/// 배율이 바뀌어 자리를 다시 줄지.
	is_stale: bool,
	/// 돌아온 뒤 게임이 크기를 정했는지. (자리를 더 주지 않는다)
	is_released: bool,
}

thread_local! {
	static REMEMBERED_PLACEMENT: Cell<Option<RememberedPlacement>> = const { Cell::new(None) };
}

//==============================================================================
/// 창의 Win32 손잡이.
//==============================================================================
fn read_window_handle(window: &Window) -> Option<HWND> {
	match window.window_handle().ok()?.as_raw() {
		RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
		_ => None,
	}
}

//==============================================================================
/// 전체 화면으로 들어가기 앞에 창 자리를 기억하기. (이미 전체 화면이면 앞서 기억한 것을 지킨다)
/// - 돌아온 자리가 아직 잡히는 중이거나 접어 두었다 다시 들어가는 것이면, 지금 자리는 도중의 것이라 앞서 기억한 것을 지킨다.
//==============================================================================
pub fn remember(window: &Window) {
	if window.fullscreen().is_some() {
		return;
	}
	let remembered = REMEMBERED_PLACEMENT.with(Cell::get).filter(|remembered| !remembered.is_released).or_else(|| read_placement(window));
	REMEMBERED_PLACEMENT.with(|present| present.set(remembered.map(|remembered| RememberedPlacement { restored_time: None, is_stale: false, ..remembered })));
}

//==============================================================================
/// 창의 지금 자리 읽기.
//==============================================================================
fn read_placement(window: &Window) -> Option<RememberedPlacement> {
	let window_handle = read_window_handle(window)?;
	// SAFETY: 살아 있는 창의 손잡이이고, 둘 다 크기를 아는 구조체에 적는다.
	let (mut placement, outer_rect) = unsafe {
		let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
		placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
		let mut outer_rect: RECT = std::mem::zeroed();
		if GetWindowPlacement(window_handle, &mut placement) == 0 || GetWindowRect(window_handle, &mut outer_rect) == 0 {
			return None;
		}
		(placement, outer_rect)
	};
	let is_minimized = placement.showCmd == SW_SHOWMINIMIZED as u32;
	let is_maximized = placement.showCmd == SW_SHOWMAXIMIZED as u32 || (is_minimized && placement.flags & WPF_RESTORETOMAXIMIZED != 0);
	// 접힌 채 들어간 창도 돌아올 때는 펴고, 자리를 주면서 포커스를 가져오지 않는다.
	placement.showCmd = if is_maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE } as u32;
	Some(RememberedPlacement { placement, outer_rect: (!is_minimized && !is_maximized).then_some(outer_rect), inner_size: (!is_minimized).then(|| window.inner_size()), scale_factor: window.scale_factor(), restored_time: None, is_stale: false, is_released: false })
}

//==============================================================================
/// 창으로 돌아온 창에 기억한 자리를 주기. (전체 화면을 푼 바로 뒤와 프레임 사이마다)
/// - 접힌 창은 펴진 뒤에 준다. 자리가 잡히고 배율이 처음과 같아지면 잊는다.
//==============================================================================
pub fn restore(window: &Window) {
	let Some(mut remembered) = REMEMBERED_PLACEMENT.with(Cell::get) else {
		return;
	};
	if window.fullscreen().is_some() || window.is_minimized().unwrap_or(false) {
		return;
	}
	let now_time = Instant::now();
	let restored_time = *remembered.restored_time.get_or_insert_with(|| {
		remembered.is_stale = true;
		now_time
	});
	if std::mem::take(&mut remembered.is_stale) && !remembered.is_released {
		// 자리를 주는 동안에도 배율 바뀜이 들어와 hold_size 가 기억을 고칠 수 있어, 주기 전에 적어 둔다.
		REMEMBERED_PLACEMENT.with(|present| present.set(Some(remembered)));
		write_placement(window, &remembered);
		return;
	}
	let elapsed_seconds = (now_time - restored_time).as_secs_f64();
	let is_finished = elapsed_seconds >= LIMIT_SECONDS || (elapsed_seconds >= SETTLE_SECONDS && window.scale_factor() == remembered.scale_factor);
	REMEMBERED_PLACEMENT.with(|present| present.set((!is_finished).then_some(remembered)));
}

//==============================================================================
/// 창에 자리 주기.
//==============================================================================
fn write_placement(window: &Window, remembered: &RememberedPlacement) {
	let Some(window_handle) = read_window_handle(window) else {
		return;
	};
	// SAFETY: 살아 있는 창의 손잡이이고, 자리는 같은 창에서 읽은 것이다.
	unsafe {
		SetWindowPlacement(window_handle, &remembered.placement);
		if let Some(RECT { left, top, right, bottom }) = remembered.outer_rect {
			SetWindowPos(window_handle, 0, left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE);
		}
	}
}

//==============================================================================
/// 배타 전체 화면을 잠시 돌려놓고 창을 접었을 때. (펴진 뒤에 자리를 다시 준다)
//==============================================================================
pub fn handle_suspended() {
	REMEMBERED_PLACEMENT.with(|present| present.set(present.get().map(|remembered| RememberedPlacement { restored_time: None, ..remembered })));
}

//==============================================================================
/// 배율이 바뀌었을 때 돌아온 창의 크기를 지키기. (winit 은 창을 배율만큼 키우거나 줄인다. 돌아오는 중이 아니면 그대로 둔다)
//==============================================================================
pub fn hold_size(window: &Window, mut inner_size_writer: InnerSizeWriter) {
	let Some(remembered) = REMEMBERED_PLACEMENT.with(Cell::get) else {
		return;
	};
	if window.fullscreen().is_some() || remembered.restored_time.is_none() {
		return;
	}
	if let Some(inner_size) = remembered.inner_size {
		let _ = inner_size_writer.request_inner_size(inner_size);
	}
	REMEMBERED_PLACEMENT.with(|present| present.set(Some(RememberedPlacement { is_stale: true, ..remembered })));
}

//==============================================================================
/// 게임이 창 크기를 정했을 때. (돌아온 창에 기억한 자리를 더 주지 않고, 늦게 오는 배율 바뀜에는 이 크기를 지킨다)
//==============================================================================
pub fn handle_size_requested(inner_size: PhysicalSize<u32>) {
	REMEMBERED_PLACEMENT.with(|present| present.set(present.get().map(|remembered| RememberedPlacement { inner_size: Some(inner_size), is_released: true, ..remembered })));
}
