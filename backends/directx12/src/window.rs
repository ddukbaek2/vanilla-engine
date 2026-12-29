//==============================================================================
//! 창에 내기. (창에 스왑체인을 붙이고, 다 그린 화면을 그 버퍼로 옮겨 넘긴다)
//! - 엔진은 장치의 화면 텍스처에 그리고, 프레임을 닫을 때 위아래로 돌려 버퍼에 한 번 옮긴다. (copy.rs 의 draw_window_buffer) 그래서 넘기지 않는 프레임(숨기거나 접은 창)도 그대로 그려지고 읽힌다.
//! - 화면도 다른 판처럼 첫 행을 아래로 그린다. 첫 행을 위로 그리는 것은 맥의 OpenGL 창에 맞춘 것이고(backends/metal 의 pass.rs), 윈도우의 OpenGL 드라이버는 창에서도 판과 같은 화소를 덮는 것으로 본다. (메사는 창에 그릴 때 모서리 규칙까지 함께 뒤집는다)
//!   화면의 가장자리는 렌더 판에 그린 것과 같다. 다른 드라이버의 창과 견줄 때는 그쪽이 멀티샘플을 주는지부터 본다. (메사의 소프트웨어 OpenGL 은 윈도우의 창에 표본 하나만 준다) 표본 수를 맞추려면 환경 변수 VANILLA_CAPTURE_SAMPLE_COUNT=1 로 둘 다 찍는다.
//! - 스왑체인은 flip 모델이다. 창 하나에 flip 모델의 스왑체인은 하나만 붙고, 한 번 붙은 창에는 OpenGL 이 다시 그리지 못한다. 그래서 장치의 다른 것이 모두 지어진 뒤 마지막에 붙인다. 엔진은 끼운 장치로 시작하지 못하면 창을 버리고 새로 연 창에 OpenGL 로 그린다.
//!
//! # 색
//! - 형식은 sRGB 로 바꾸지 않는 R8G8B8A8_UNORM 이다. 화면 텍스처와 같아 값이 그대로 옮겨진다. OpenGL 창도 셰이더가 낸 8 비트 값을 바꾸지 않고 낸다.
//! - 색 공간은 고르지 않는다. 8 비트 스왑체인의 처음 값(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)이 바탕 화면의 다른 창과 같은 sRGB 다.
//! - 알파는 보지 않는다. (DXGI_ALPHA_MODE_IGNORE) 게임이 알파를 1 로 두지 않아도 뒤의 창이 비치지 않는다.
//!
//! # 기다리는 자리
//! - 화면의 주사를 기다리는 곳은 프레임을 닫는 끝의 wait_for_next_frame 하나다. 방금 그린 것을 넘긴 뒤, 스왑체인의 대기 객체(DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT)가 다음 것을 받을 수 있다고 알릴 때까지 선다. 그 뒤에 엔진이 창의 사건을 받고 다음 프레임을 시작하므로 입력이 기다린 만큼 낡지 않는다.
//! - 밀린 프레임은 둘까지다. 곧 앞의 것이 화면에 나가면, 방금 넘긴 것이 기다리는 동안 다음 것을 그린다. OpenGL 의 버퍼 바꾸기도 방금 넘긴 것이 나가기를 기다리지 않고 돌아오므로 그보다 늦지 않고, backends/metal 의 깊이와 같다.
//!   하나로 줄이면 CPU 와 GPU 가 겹쳐 돌지 못해, 둘의 시간을 더한 것이 주사 하나를 넘는 게임이 반의 빠르기로 떨어진다. (마이크로소프트의 'Reduce latency with DXGI 1.3 swap chains' 가 그때 2 로 두라고 한다)
//! - 대기 객체는 부를 때마다 칸을 하나씩 준다. 첫 프레임을 넘기기 앞에도 한 번 받아 두어야 깊이가 하나 더 늘지 않는다.
//! - 수직 동기를 끄면 대기 객체를 쓰지 않고, 받는 기계에서는 찢김을 허용해(ALLOW_TEARING) 바로 넘긴다.
//! - 보이지 않는 창(숨김, 접음)에는 넘기지 않는다. 그동안은 수직 동기를 껐어도 화면의 주사율만큼 쉬어 프레임의 빠르기를 지킨다.
//! - 다른 창에 가려진 창은 그대로 넘긴다. flip 모델은 가려졌다는 답(DXGI_STATUS_OCCLUDED)을 주지 않는다. 화면이 잠기거나 꺼져 칸이 0.1 초 안에 돌아오지 않으면, 그 뒤로는 서지 않고 물어보기만 하다가 돌아오면 다시 넘긴다.
//!   GPU 가 낸 프레임을 아직 그리고 있으면 칸이 늦는 까닭이 그것이므로 이 0.1 초를 세지 않는다. 세면 한 프레임이 0.1 초를 넘는 느린 GPU 에서 다 그린 것을 버리게 된다.
//!   접히는 순간에 넘긴 것의 칸을 돌려주지 않는 드라이버(와인)가 있어, 2 초 더 기다려도 오지 않으면 칸 없이 하나만 넘겨 본다. 칸이 사라진 것이 아니라 늦은 것이었으면 뒤에 하나가 남으므로 그것을 거둬 깊이를 되돌린다.
//!   칸 없이 넘기는 것은 줄이 차 있으면 빌 때까지 그 안에서 서므로, 서지 말라고(DXGI_PRESENT_DO_NOT_WAIT) 하고 아직이라는 답(DXGI_ERROR_WAS_STILL_DRAWING)이면 넘기지 않은 것으로 치고 2 초 뒤에 다시 해 본다.
//==============================================================================
use crate::memory::explain;
use crate::texture::{TargetAttachment, TextureBuilder};
use std::time::{Duration, Instant};
use vanilla::graphicsdevice::TextureFormat;
use windows::core::{Interface, BOOL, HRESULT};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};

/// 버퍼의 형식. (화면 텍스처와 같다)
pub(crate) const WINDOW_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
/// 돌아가는 버퍼의 수. (화면에 나간 것, 넘긴 것, 다음에 그릴 것)
const WINDOW_BUFFER_COUNT: u32 = 3;
/// 넘기고 아직 화면에 나가지 않은 프레임의 한도.
const MAXIMUM_FRAME_LATENCY: u32 = 2;
/// GPU 가 낸 프레임을 다 그린 뒤 칸을 기다리는 가장 긴 시간. (가장 느린 24 Hz 화면의 주사 둘보다 길다. 그보다 늦으면 화면이 잠겼거나 창이 옮겨지는 중이다)
const TURN_WAIT_DURATION: Duration = Duration::from_millis(100);
/// GPU 가 아직 그리는 동안까지 더해 칸을 기다리는 가장 긴 시간. (윈도우가 멈춘 GPU 를 떼어 내기까지의 처음 값과 같다)
const SLOW_TURN_WAIT_DURATION: Duration = Duration::from_secs(2);
/// 칸을 기다리는 동안 GPU 가 끝났는지 묻는 사이. (밀리초, 칸이 오면 이만큼을 채우지 않고 바로 깬다)
const TURN_POLL_MILLISECONDS: u32 = 10;
/// 칸이 제때 오지 않았을 때, 오지 않아도 한 번 넘겨 볼 때까지. (칸이 사라져도 화면이 영영 멈추지 않게)
const TURN_RETRY_DURATION: Duration = Duration::from_secs(2);
/// 칸 없이 넘긴 뒤 남는 칸이 있는지 볼 프레임의 수.
const EXTRA_TURN_CHECK_COUNT: u32 = 8;
/// 화면의 주사율을 모를 때의 값.
const FALLBACK_REFRESH_RATE: f64 = 60.0;

/// 창에 내는 것.
pub(crate) struct WindowOutput {
	window: HWND,
	/// 스왑체인을 지은 것. (Alt+Enter 를 가로채지 않게 한 것이 여기에 적혀 있다)
	_factory: IDXGIFactory2,
	swap_chain: IDXGISwapChain3,
	swap_chain_flags: DXGI_SWAP_CHAIN_FLAG,
	/// 버퍼마다 판에 붙은 것. (크기를 바꾸기 앞에 모두 놓는다)
	buffer_list: Vec<TargetAttachment>,
	buffer_size: [u32; 2],
	/// 다음 것을 받을 수 있을 때 켜지는 대기 객체. (수직 동기를 껐으면 None)
	turn_handle: Option<HANDLE>,
	/// 다음에 넘길 칸을 받아 두었는지.
	has_turn: bool,
	/// 칸이 없어도 넘겨 볼 때.
	retry_instant: Option<Instant>,
	/// 칸 없이 넘긴 뒤 아직 칸을 받지 못했는지. (하나만 넘겨 본다)
	is_turn_owed: bool,
	/// 남는 칸이 있는지 앞으로 볼 프레임의 수.
	extra_turn_check_count: u32,
	use_vertical_sync: bool,
	is_tearing_allowed: bool,
	/// 화면의 주사 하나의 시간. (넘기지 않는 프레임이 쉬는 만큼)
	refresh_duration: Duration,
	/// 앞 프레임을 닫은 때.
	last_frame_instant: Instant,
	/// 보이지 않는 창에도 넘기는지. (시험과 재기용, 환경 변수 VANILLA_DIRECTX12_PRESENT_HIDDEN=1)
	is_hidden_presented: bool,
	/// 넘긴 버퍼의 사본을 남기는지와 그것. (시험용)
	pub(crate) is_presented_kept: bool,
	pub(crate) presented_copy: Option<TargetAttachment>,
}

//==============================================================================
/// 찢김을 허용해 넘길 수 있는 기계인지. (윈도우 10 의 1607 부터 묻는다)
//==============================================================================
fn read_tearing_support(factory: &IDXGIFactory2) -> bool {
	let Ok(factory) = factory.cast::<IDXGIFactory5>() else {
		return false;
	};
	let mut is_allowed = BOOL(0);
	// SAFETY: 물음의 구조체와 크기가 맞다.
	let result = unsafe { factory.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, (&raw mut is_allowed).cast(), std::mem::size_of::<BOOL>() as u32) };
	result.is_ok() && is_allowed.as_bool()
}

//==============================================================================
/// 창이 있는 화면의 주사 하나의 시간.
//==============================================================================
fn read_refresh_duration(window: HWND) -> Duration {
	let mut monitor_information = MONITORINFOEXW::default();
	monitor_information.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
	let mut display_mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
	// SAFETY: 받을 구조체의 크기를 적었고, 화면의 이름은 0 으로 끝난다.
	let is_known = unsafe {
		let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
		GetMonitorInfoW(monitor, (&raw mut monitor_information).cast::<MONITORINFO>()).as_bool() && EnumDisplaySettingsW(windows::core::PCWSTR(monitor_information.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut display_mode).as_bool()
	};
	// 0 과 1 은 '기본 값' 이라는 뜻이다. (DEVMODEW 의 설명)
	let refresh_rate = if is_known && display_mode.dmDisplayFrequency > 1 { f64::from(display_mode.dmDisplayFrequency) } else { FALLBACK_REFRESH_RATE };
	Duration::from_secs_f64(1.0 / refresh_rate)
}

//==============================================================================
/// 버퍼를 새로 받아야 하는지. (크기가 다르거나, 앞서 다 받지 못했거나)
///
/// # 인자
/// - `buffer_size`: 지금 버퍼의 크기.
/// - `buffer_count`: 받아 둔 버퍼의 수.
/// - `screen_size`: 화면의 크기. (접은 창의 0 이면 받지 않는다)
//==============================================================================
fn needs_new_buffers(buffer_size: [u32; 2], buffer_count: usize, screen_size: [u32; 2]) -> bool {
	(buffer_size != screen_size || buffer_count != WINDOW_BUFFER_COUNT as usize) && !screen_size.contains(&0)
}

//==============================================================================
/// 칸 기다리기를 그만둘지. (GPU 가 그리는 동안은 느린 것이라 더 기다리고, 다 그렸는데도 오지 않을 때만 짧은 한도를 쓴다)
///
/// # 인자
/// - `total_duration`: 기다린 시간.
/// - `idle_duration`: 그 가운데 GPU 가 낸 것을 다 그린 뒤의 시간. (아직 그리고 있으면 None)
//==============================================================================
fn is_turn_wait_over(total_duration: Duration, idle_duration: Option<Duration>) -> bool {
	total_duration >= SLOW_TURN_WAIT_DURATION || idle_duration.is_some_and(|idle_duration| idle_duration >= TURN_WAIT_DURATION)
}

//==============================================================================
/// 넘기지 않은 프레임이 주사 하나만큼 쉬는지. (보이지 않는 창은 수직 동기를 껐어도 쉰다)
//==============================================================================
fn needs_rest(is_presented: bool, use_vertical_sync: bool, is_shown: bool) -> bool {
	!is_presented && (use_vertical_sync || !is_shown)
}

//==============================================================================
/// 넘긴 답 읽기.
///
/// # 인자
/// - `result`: 스왑체인의 답.
/// - `is_waiting_refused`: 서지 말라고 하고 넘겼는지.
///
/// # 돌려줌
/// 넘겼으면 true, 줄이 차 있어 넘기지 않았으면 false. 나머지 실패는 그 오류.
//==============================================================================
fn read_present_result(result: HRESULT, is_waiting_refused: bool) -> windows::core::Result<bool> {
	if is_waiting_refused && result == DXGI_ERROR_WAS_STILL_DRAWING {
		return Ok(false);
	}
	result.ok().map(|_| true)
}

impl WindowOutput {
	//==============================================================================
	/// 창에 스왑체인 붙이기.
	///
	/// # 인자
	/// - `queue`: 그리는 명령을 내는 큐.
	/// - `builder`: 버퍼의 보기를 지을 것.
	/// - `window`: 창. (HWND, 살아 있는 것)
	/// - `screen_size`: 화면의 가로와 세로. (물리 픽셀)
	/// - `use_vertical_sync`: 화면의 주사를 기다리는지.
	///
	/// # 돌려줌
	/// 창에 내는 것. 붙이지 못하면 까닭.
	//==============================================================================
	pub(crate) fn new(queue: &ID3D12CommandQueue, builder: &mut TextureBuilder, window: HWND, screen_size: [u32; 2], use_vertical_sync: bool) -> Result<WindowOutput, String> {
		if window.is_invalid() {
			return Err(String::from("DirectX 12 장치: 창의 손잡이(HWND)가 비어 있습니다."));
		}
		// SAFETY: 엔진이 준 창이고 장치보다 오래 산다. 서술자는 부르는 동안 살아 있다.
		let (factory, swap_chain, swap_chain_flags) = unsafe {
			let factory: IDXGIFactory2 = explain("DXGI 열기", CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)))?;
			let mut swap_chain_flags = DXGI_SWAP_CHAIN_FLAG(0);
			if use_vertical_sync {
				swap_chain_flags |= DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
			}
			else if read_tearing_support(&factory) {
				swap_chain_flags |= DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING;
			}
			let description = DXGI_SWAP_CHAIN_DESC1 {
				Width: screen_size[0].max(1),
				Height: screen_size[1].max(1),
				Format: DXGI_FORMAT_R8G8B8A8_UNORM,
				Stereo: false.into(),
				SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
				BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
				BufferCount: WINDOW_BUFFER_COUNT,
				// 창의 크기가 먼저 바뀐 한두 프레임에 앞의 그림을 늘이지 않는다.
				Scaling: DXGI_SCALING_NONE,
				SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
				AlphaMode: DXGI_ALPHA_MODE_IGNORE,
				Flags: swap_chain_flags.0 as u32,
			};
			let swap_chain = explain("스왑체인 짓기", factory.CreateSwapChainForHwnd(queue, window, &description, None, None))?;
			// 전체 화면은 엔진과 게임의 몫이다. 막지 않으면 DXGI 가 Alt+Enter 를 받아 독점 전체 화면으로 바꾼다.
			explain("창 잇기", factory.MakeWindowAssociation(window, DXGI_MWA_NO_WINDOW_CHANGES | DXGI_MWA_NO_ALT_ENTER))?;
			(factory, explain("스왑체인 열기", swap_chain.cast::<IDXGISwapChain3>())?, swap_chain_flags)
		};
		let mut output = WindowOutput {
			window,
			_factory: factory,
			swap_chain,
			swap_chain_flags,
			buffer_list: Vec::new(),
			buffer_size: screen_size.map(|length| length.max(1)),
			turn_handle: None,
			has_turn: false,
			retry_instant: None,
			is_turn_owed: false,
			extra_turn_check_count: 0,
			use_vertical_sync,
			is_tearing_allowed: swap_chain_flags.contains(DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING),
			refresh_duration: read_refresh_duration(window),
			last_frame_instant: Instant::now(),
			is_hidden_presented: std::env::var("VANILLA_DIRECTX12_PRESENT_HIDDEN").is_ok_and(|value| value == "1"),
			is_presented_kept: false,
			presented_copy: None,
		};
		if use_vertical_sync {
			// SAFETY: 대기 객체를 쓰게 지은 스왑체인이다. 받은 손잡이는 버릴 때 닫는다.
			unsafe {
				explain("밀릴 프레임의 수 정하기", output.swap_chain.SetMaximumFrameLatency(MAXIMUM_FRAME_LATENCY))?;
				let turn_handle = output.swap_chain.GetFrameLatencyWaitableObject();
				if turn_handle.is_invalid() {
					return Err(String::from("DirectX 12 장치: 스왑체인의 대기 객체를 받지 못했습니다."));
				}
				output.turn_handle = Some(turn_handle);
			}
			// 첫 프레임의 칸.
			output.receive_turn(0);
		}
		output.open_buffers(builder)?;
		Ok(output)
	}

	//==============================================================================
	/// 버퍼마다 판에 붙을 것 짓기. (지은 뒤와 크기를 바꾼 뒤에, 하나라도 받지 못하면 모두 비워 두어 다음 프레임이 다시 받는다)
	//==============================================================================
	pub(crate) fn open_buffers(&mut self, builder: &mut TextureBuilder) -> Result<(), String> {
		let mut buffer_list = Vec::new();
		for index in 0..WINDOW_BUFFER_COUNT {
			// SAFETY: 스왑체인을 지을 때 준 수 안의 번호다.
			let buffer: ID3D12Resource = explain("스왑체인의 버퍼 받기", unsafe { self.swap_chain.GetBuffer(index) })?;
			let resource = builder.adopt_resource(buffer);
			buffer_list.push(builder.create_attachment(&resource, WINDOW_FORMAT, self.buffer_size, 1, 0, 0, None, true)?);
		}
		self.buffer_list = buffer_list;
		Ok(())
	}

	//==============================================================================
	/// 버퍼의 크기를 바꾸거나 다시 받아야 하는지. (보이지 않는 창은 다시 보일 때 한다)
	//==============================================================================
	pub(crate) fn needs_resize(&self, screen_size: [u32; 2]) -> bool {
		needs_new_buffers(self.buffer_size, self.buffer_list.len(), screen_size) && self.is_shown()
	}

	//==============================================================================
	/// 버퍼를 놓기. (크기를 바꾸기 앞에, 이 뒤에 무덤을 비워야 스왑체인이 버퍼를 다시 지을 수 있다)
	//==============================================================================
	pub(crate) fn release_buffers(&mut self) {
		self.buffer_list.clear();
	}

	//==============================================================================
	/// 버퍼의 크기 바꾸기. (버퍼를 쓰는 명령이 모두 끝나고 release_buffers 로 놓은 것까지 사라진 뒤에 부른다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로.
	//==============================================================================
	pub(crate) fn resize_buffers(&mut self, screen_size: [u32; 2]) -> windows::core::Result<()> {
		self.refresh_duration = read_refresh_duration(self.window);
		// SAFETY: 버퍼를 쥔 것이 없다. 깃발은 지을 때와 같아야 한다.
		unsafe {
			self.swap_chain.ResizeBuffers(WINDOW_BUFFER_COUNT, screen_size[0], screen_size[1], DXGI_FORMAT_UNKNOWN, self.swap_chain_flags)?;
		}
		self.buffer_size = screen_size;
		Ok(())
	}

	//==============================================================================
	/// 넘길 수 있는 창인지. (숨기지도 접지도 않은 것)
	//==============================================================================
	fn is_shown(&self) -> bool {
		// SAFETY: 엔진이 쥔 창의 상태만 묻는다.
		self.is_hidden_presented || unsafe { IsWindowVisible(self.window).as_bool() && !IsIconic(self.window).as_bool() }
	}

	//==============================================================================
	/// 칸을 기다리기.
	///
	/// # 인자
	/// - `milliseconds`: 가장 길게 기다릴 시간. (0 이면 묻기만 한다)
	///
	/// # 돌려줌
	/// 받았으면 true.
	//==============================================================================
	fn wait_for_turn(&self, milliseconds: u32) -> bool {
		// SAFETY: 스왑체인에서 받아 아직 닫지 않은 손잡이다.
		self.turn_handle.is_none_or(|turn_handle| unsafe { WaitForSingleObject(turn_handle, milliseconds) } == WAIT_OBJECT_0)
	}

	//==============================================================================
	/// 방금 넘긴 것 다음의 칸 기다리기. (GPU 가 느려 늦는 것이면 더 기다린다)
	///
	/// # 인자
	/// - `is_gpu_busy`: 낸 프레임을 GPU 가 아직 그리는지 묻는 것.
	//==============================================================================
	fn wait_for_next_turn(&mut self, is_gpu_busy: impl Fn() -> bool) {
		let start_instant = Instant::now();
		let mut idle_instant = None;
		loop {
			self.receive_turn(TURN_POLL_MILLISECONDS);
			if self.has_turn {
				return;
			}
			if idle_instant.is_none() && !is_gpu_busy() {
				idle_instant = Some(Instant::now());
			}
			if is_turn_wait_over(start_instant.elapsed(), idle_instant.map(|idle_instant| idle_instant.elapsed())) {
				return;
			}
		}
	}

	//==============================================================================
	/// 다음에 넘길 칸 받기. (칸 없이 넘긴 적이 있으면 남는 칸을 하나 거둔다)
	///
	/// # 인자
	/// - `milliseconds`: 가장 길게 기다릴 시간.
	//==============================================================================
	fn receive_turn(&mut self, milliseconds: u32) {
		self.has_turn = self.wait_for_turn(milliseconds);
		if !self.has_turn {
			return;
		}
		self.is_turn_owed = false;
		if self.extra_turn_check_count > 0 {
			self.extra_turn_check_count = if self.wait_for_turn(0) { 0 } else { self.extra_turn_check_count - 1 };
		}
	}

	//==============================================================================
	/// 이 프레임을 넘길 버퍼. (보이지 않는 창이거나, 크기가 다르거나, 앞의 것들이 아직 나가지 않았으면 None)
	///
	/// # 인자
	/// - `screen_size`: 다 그린 화면의 크기.
	//==============================================================================
	pub(crate) fn find_next_buffer(&mut self, screen_size: [u32; 2]) -> Option<TargetAttachment> {
		if self.buffer_size != screen_size || !self.is_shown() {
			return None;
		}
		if !self.has_turn {
			self.receive_turn(0);
		}
		if !self.has_turn && !self.is_turn_owed && self.retry_instant.is_some_and(|retry_instant| Instant::now() >= retry_instant) {
			(self.has_turn, self.is_turn_owed) = (true, true);
		}
		if !self.has_turn {
			return None;
		}
		// SAFETY: 번호만 묻는다.
		let index = unsafe { self.swap_chain.GetCurrentBackBufferIndex() };
		self.buffer_list.get(index as usize).cloned()
	}

	//==============================================================================
	/// 그려 둔 버퍼 넘기기. (그린 명령을 낸 뒤에 부른다)
	///
	/// # 돌려줌
	/// 넘겼으면 true. 칸 없이 넘겨 보았는데 아직 받을 자리가 없으면 false. 장치를 잃었으면 그 오류.
	//==============================================================================
	pub(crate) fn present(&mut self) -> windows::core::Result<bool> {
		let mut flags = if self.is_tearing_allowed { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) };
		if self.is_turn_owed {
			flags |= DXGI_PRESENT_DO_NOT_WAIT;
		}
		// SAFETY: 버퍼는 넘기는 상태로 옮겼다.
		let result = unsafe { self.swap_chain.Present(u32::from(self.use_vertical_sync), flags) };
		// 실패했으면 칸을 쓰지 않은 것이라 다음 프레임이 이어 쓴다.
		let is_presented = read_present_result(result, self.is_turn_owed)?;
		self.has_turn = self.turn_handle.is_none();
		if !is_presented {
			self.is_turn_owed = false;
			self.retry_instant = Some(Instant::now() + TURN_RETRY_DURATION);
			return Ok(false);
		}
		if self.is_turn_owed {
			self.extra_turn_check_count = EXTRA_TURN_CHECK_COUNT;
		}
		self.retry_instant = None;
		Ok(true)
	}

	//==============================================================================
	/// 다음 프레임을 시작할 때까지 기다리기. (명령을 내고 넘긴 뒤에 부른다)
	/// - 넘긴 프레임이면 다음 칸을 받을 때까지 선다. (수직 동기를 껐으면 서지 않는다)
	/// - 넘기지 않은 프레임은 화면이 걸음을 맞춰 주지 않으므로 앞 프레임에서 주사 한 번만큼 쉰다. 수직 동기를 껐으면 보이지 않는 창일 때만 쉰다.
	///
	/// # 인자
	/// - `is_presented`: 이 프레임을 넘겼는지.
	/// - `is_gpu_busy`: 이 프레임을 GPU 가 아직 그리는지 묻는 것.
	//==============================================================================
	pub(crate) fn wait_for_next_frame(&mut self, is_presented: bool, is_gpu_busy: impl Fn() -> bool) {
		if self.use_vertical_sync && is_presented {
			self.wait_for_next_turn(is_gpu_busy);
			self.retry_instant = (!self.has_turn).then(|| Instant::now() + TURN_RETRY_DURATION);
		}
		let now = Instant::now();
		if !needs_rest(is_presented, self.use_vertical_sync, self.is_shown()) {
			self.last_frame_instant = now;
			return;
		}
		let next_instant = self.last_frame_instant + self.refresh_duration;
		std::thread::sleep(next_instant.saturating_duration_since(now));
		self.last_frame_instant = next_instant.max(now);
	}

	//==============================================================================
	/// 넘긴 버퍼의 사본을 남기기. (시험용, 숨긴 창에도 넘긴다)
	//==============================================================================
	pub(crate) fn keep_presented(&mut self) {
		self.is_hidden_presented = true;
		self.is_presented_kept = true;
	}

	//==============================================================================
	/// 스왑체인의 값. (시험용, 버퍼의 크기와 지금까지 넘긴 수)
	//==============================================================================
	pub(crate) fn read_values(&self) -> Option<([u32; 2], u32)> {
		// SAFETY: 값만 묻는다.
		unsafe {
			let description = self.swap_chain.GetDesc1().ok()?;
			Some(([description.Width, description.Height], self.swap_chain.GetLastPresentCount().ok()?))
		}
	}
}

impl Drop for WindowOutput {
	//==============================================================================
	/// 버리기. (낸 명령이 끝난 뒤에 부른다, 창은 엔진이 닫는다)
	//==============================================================================
	fn drop(&mut self) {
		if let Some(turn_handle) = self.turn_handle.take() {
			// SAFETY: 받은 손잡이를 한 번 닫는다.
			unsafe {
				let _ = CloseHandle(turn_handle);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use windows::Win32::Foundation::S_OK;

	//==============================================================================
	/// 크기가 같아도 버퍼를 다 받지 못했으면 다시 받는다. 접은 창의 크기로는 받지 않는다.
	//==============================================================================
	#[test]
	fn missing_buffers_are_opened_again() {
		let buffer_count = WINDOW_BUFFER_COUNT as usize;
		assert!(!needs_new_buffers([640, 480], buffer_count, [640, 480]));
		assert!(needs_new_buffers([640, 480], buffer_count, [800, 480]));
		assert!(needs_new_buffers([640, 480], 0, [640, 480]));
		assert!(!needs_new_buffers([640, 480], 0, [0, 480]));
	}

	//==============================================================================
	/// GPU 가 그리는 동안은 0.1 초를 넘겨도 기다리고, 다 그린 뒤에는 0.1 초만 기다린다. 그리는 것이 끝나지 않아도 2 초면 그만둔다.
	//==============================================================================
	#[test]
	fn slow_gpus_get_more_time() {
		let milliseconds = Duration::from_millis;
		assert!(!is_turn_wait_over(milliseconds(500), None));
		assert!(!is_turn_wait_over(milliseconds(560), Some(milliseconds(60))));
		assert!(is_turn_wait_over(milliseconds(600), Some(milliseconds(100))));
		assert!(is_turn_wait_over(milliseconds(110), Some(milliseconds(100))));
		assert!(is_turn_wait_over(milliseconds(2000), None));
	}

	//==============================================================================
	/// 보이지 않는 창은 수직 동기를 껐어도 쉰다. 넘긴 프레임은 쉬지 않는다.
	//==============================================================================
	#[test]
	fn unseen_windows_rest() {
		assert!(needs_rest(false, true, true) && needs_rest(false, true, false) && needs_rest(false, false, false));
		assert!(!needs_rest(false, false, true) && !needs_rest(true, true, true) && !needs_rest(true, false, false));
	}

	//==============================================================================
	/// 서지 말라고 한 때의 아직이라는 답만 오류가 아니다.
	//==============================================================================
	#[test]
	fn full_queues_are_not_errors() {
		assert_eq!(read_present_result(S_OK, true), Ok(true));
		assert_eq!(read_present_result(DXGI_ERROR_WAS_STILL_DRAWING, true), Ok(false));
		assert!(read_present_result(DXGI_ERROR_WAS_STILL_DRAWING, false).is_err());
		assert!(read_present_result(DXGI_ERROR_DEVICE_REMOVED, true).is_err());
	}
}
