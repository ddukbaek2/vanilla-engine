//==============================================================================
//! 데스크탑의 창에 그래픽 장치 끼우기.
//! - 엔진 밖의 크레이트가 지은 장치(GraphicsDevice)를 OpenGL 대신 쓰게 한다. install_graphics_device 로 짓는 함수를 맡겨 두면, 엔진이 창을 연 뒤 그 창을 담은 GraphicsDeviceRequest 로 한 번 부른다.
//! - 창은 OpenGL 의 컨텍스트 없이 열린다. 화면 판을 짓고 넘기는 일은 장치가 한다. (begin_frame 이 화면의 크기를 주고, end_frame 이 넘긴다)
//! - 짓는 함수가 실패하거나 지은 장치로 엔진의 기본 자원을 짓지 못하면, 까닭을 표준 오류에 적고 창을 새로 열어 OpenGL 로 그린다.
//! - 환경 변수 VANILLA_GRAPHICS_DEVICE 가 이긴다. opengl 이면 끼운 것이 있어도 OpenGL 이고, opengl-explicit 과 null 도 끼운 것을 쓰지 않는다. 값이 없을 때 끼운 것을 쓴다.
//! - VANILLA_GRAPHICS_DEVICE_CHECK=1 이면 끼운 장치도 검사 장치(CheckDevice)로 감싼다.
//! - 자세한 것은 docs/platform/external-graphics-device.md 에 있다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::graphicsdevice::GraphicsDevice;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::cell::RefCell;
use std::ffi::c_void;
use winit::window::Window;

/// 장치를 짓는 함수. (install_graphics_device 가 맡아 두는 꼴)
type GraphicsDeviceFactory = Box<dyn FnOnce(&GraphicsDeviceRequest) -> Result<Box<dyn GraphicsDevice>, String>>;

thread_local! {
	/// 맡아 둔 함수. (끼운 스레드에서만 보이고, 한 번 부르면 비운다)
	static GRAPHICS_DEVICE_FACTORY: RefCell<Option<GraphicsDeviceFactory>> = const { RefCell::new(None) };
}

//==============================================================================
/// 운영체제의 창 손잡이. (장치가 화면 판을 창에 붙일 때 쓴다, 가공하지 않은 포인터다)
/// - 창은 엔진이 쥐고 있고, 장치가 살아 있는 동안 살아 있다. 장치는 이 손잡이를 지우거나 닫지 않는다.
/// - 새 운영체제가 늘면 값이 늘 수 있으니, 모르는 것은 `_` 로 받아 까닭을 준다.
///
/// # 예제
/// 맥의 뷰만 받는 장치
/// ```rust
/// use vanilla::NativeWindowHandle;
///
/// fn find_view(window_handle: &NativeWindowHandle) -> Result<*mut std::ffi::c_void, String> {
/// 	match window_handle {
/// 		NativeWindowHandle::MacOs { view } => Ok(*view),
/// 		other => Err(format!("unsupported window: {:?}", other)),
/// 	}
/// }
///
/// let handle = NativeWindowHandle::MacOs { view: std::ptr::null_mut() };
/// assert!(find_view(&handle).unwrap().is_null());
/// assert!(find_view(&NativeWindowHandle::Wayland { display: std::ptr::null_mut(), surface: std::ptr::null_mut() }).is_err());
/// ```
//==============================================================================
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWindowHandle {
	/// 맥. (AppKit)
	MacOs {
		/// NSView. (주 스레드에서만 만진다)
		view: *mut c_void,
	},
	/// 윈도우. (Win32)
	Windows {
		/// HWND.
		window: *mut c_void,
		/// HINSTANCE. (창을 지은 모듈, 모르면 널)
		instance: *mut c_void,
	},
	/// 리눅스와 유닉스의 X11. (Xlib)
	X11 {
		/// Display 의 포인터. (모르면 널)
		display: *mut c_void,
		/// Window. (XID)
		window: u64,
		/// 화면 번호.
		screen: i32,
	},
	/// 리눅스와 유닉스의 웨이랜드.
	Wayland {
		/// wl_display 의 포인터.
		display: *mut c_void,
		/// wl_surface 의 포인터.
		surface: *mut c_void,
	},
}

//==============================================================================
/// 끼울 장치에 바라는 것. (install_graphics_device 에 준 함수가 받는다, 엔진이 지어 준다)
/// - 칸이 늘 수 있으니 풀어 받을 때는 `..` 를 붙인다.
///
/// # 예제
/// 받은 것으로 빈 장치 짓기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice};
/// use vanilla::GraphicsDeviceRequest;
///
/// fn create_device(request: &GraphicsDeviceRequest) -> Result<Box<dyn GraphicsDevice>, String> {
/// 	let GraphicsDeviceRequest { screen_size: [width, height], sample_count, .. } = request;
/// 	if *width > 16384 || *height > 16384 {
/// 		return Err(format!("{} x {} is too large", width, height));
/// 	}
/// 	Ok(Box::new(NullDevice::new(*sample_count)))
/// }
/// ```
//==============================================================================
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicsDeviceRequest {
	/// 화면 판을 붙일 창.
	pub window_handle: NativeWindowHandle,
	/// 창 안쪽의 가로와 세로. (물리 픽셀, 1 이상, 바뀌면 begin_frame 이 새 크기를 준다)
	pub screen_size: [u32; 2],
	/// 창의 배율. (논리 좌표 1 이 차지하는 물리 픽셀)
	pub scale_factor: f64,
	/// 수직 동기를 쓸지. (EngineConfiguration::use_vertical_sync, 실행 중에 바뀌지 않는다)
	/// - 켜면 장치가 화면을 넘길 때나 다음 프레임을 열 때 화면의 주사를 기다린다. 끄면 기다리지 않는다.
	pub use_vertical_sync: bool,
	/// 바라는 화면의 표본 수. (품질 항목 screen_msaa_sample_count 의 처음 값, 2 보다 작으면 멀티샘플을 바라지 않는 것)
	/// - 그대로 따르지 않아도 된다. 실제로 지은 수는 `GraphicsDevice::read_target_signature` 에 None 을 주었을 때 답한다.
	pub sample_count: u32,
	/// 3D 색 공간. (EngineConfiguration::color_space)
	/// - 어느 쪽이든 화면 판은 sRGB 로 바꾸지 않는 8 비트 형식(Rgba8Unorm)으로 짓는다. 셰이더가 곡선을 직접 걸어 낸다.
	pub color_space: ColorSpace,
}

//==============================================================================
/// 그래픽 장치 끼우기. (Engine::new 보다 먼저, 같은 스레드에서 한 번 부른다, 데스크탑에만 있다)
/// - 맡긴 함수는 창이 지어진 뒤 한 번 불린다. 창이 주 스레드에서만 지어지므로 주 스레드에서 부른다. 앞에 맡긴 것이 있으면 그것을 버린다.
/// - 함수가 Err 를 주면 까닭을 표준 오류에 적고 OpenGL 로 그린다. 그 기계에서도 게임이 돈다.
/// - 환경 변수 VANILLA_GRAPHICS_DEVICE 가 opengl 이면 맡긴 것을 쓰지 않는다. (그림을 견줄 때)
/// - 바깥 플랫폼(cfg vanilla_external_platform)에서는 `PlatformGraphicSource::Device` 로 준다. 웹에는 없다.
///
/// # 인자
/// - `factory`: 장치를 짓는 함수. (창 손잡이와 화면의 크기를 담은 GraphicsDeviceRequest 를 받는다)
///
/// # 예제
/// 게임의 시작 파일에서 장치를 끼우고 엔진 돌리기
/// ```rust,no_run
/// use vanilla::graphicsdevice::NullDevice;
/// use vanilla::{install_graphics_device, Engine, EngineConfiguration, Scene, SceneBase};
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
/// // Replace NullDevice with the device of your backend crate.
/// install_graphics_device(|request| Ok(Box::new(NullDevice::new(request.sample_count))));
/// let engine = Engine::new(EngineConfiguration::new());
/// engine.run(Box::new(MainScene { scene_base: SceneBase::new() })).unwrap();
/// ```
//==============================================================================
pub fn install_graphics_device(factory: impl FnOnce(&GraphicsDeviceRequest) -> Result<Box<dyn GraphicsDevice>, String> + 'static) {
	GRAPHICS_DEVICE_FACTORY.with(|factory_slot| {
		*factory_slot.borrow_mut() = Some(Box::new(factory));
	});
}

//==============================================================================
/// 맡아 둔 함수가 있는지.
//==============================================================================
pub(super) fn has_graphics_device_factory() -> bool {
	GRAPHICS_DEVICE_FACTORY.with(|factory_slot| factory_slot.borrow().is_some())
}

//==============================================================================
/// 맡아 둔 함수로 장치 짓기. (한 번 부르면 함수는 사라진다)
///
/// # 인자
/// - `window`: 화면 판을 붙일 창.
/// - `use_vertical_sync`: 수직 동기를 쓸지.
/// - `sample_count`: 바라는 화면의 표본 수.
/// - `color_space`: 3D 색 공간.
///
/// # 돌려줌
/// 지은 장치. 맡아 둔 것이 없거나, 창의 손잡이를 모르거나, 함수가 짓지 못했으면 까닭.
//==============================================================================
pub(super) fn create_requested_device(window: &Window, use_vertical_sync: bool, sample_count: u32, color_space: ColorSpace) -> Result<Box<dyn GraphicsDevice>, String> {
	// 함수 안에서 다시 맡겨도 되게 먼저 꺼낸다.
	let factory = GRAPHICS_DEVICE_FACTORY.with(|factory_slot| factory_slot.borrow_mut().take()).ok_or_else(|| String::from("끼울 그래픽 장치가 없습니다. install_graphics_device 에 준 함수는 한 번만 불리므로, 엔진을 다시 지을 때는 다시 부릅니다."))?;
	let screen_size = window.inner_size();
	factory(&GraphicsDeviceRequest {
		window_handle: read_native_window_handle(window)?,
		screen_size: [screen_size.width.max(1), screen_size.height.max(1)],
		scale_factor: window.scale_factor(),
		use_vertical_sync,
		sample_count,
		color_space,
	})
}

//==============================================================================
/// 창의 손잡이를 엔진의 열거로. (모르는 창이면 까닭)
//==============================================================================
fn read_native_window_handle(window: &Window) -> Result<NativeWindowHandle, String> {
	let window_handle = window.window_handle().map_err(|error| format!("창 손잡이를 읽지 못했습니다. ({})", error))?.as_raw();
	let display_handle = window.display_handle().map_err(|error| format!("화면 손잡이를 읽지 못했습니다. ({})", error))?.as_raw();
	convert_window_handle(window_handle, display_handle)
}

//==============================================================================
/// 창 라이브러리의 손잡이를 엔진의 열거로 옮기기. (창 라이브러리의 타입은 공개 API 에 드러내지 않는다)
//==============================================================================
fn convert_window_handle(window_handle: RawWindowHandle, display_handle: RawDisplayHandle) -> Result<NativeWindowHandle, String> {
	match (window_handle, display_handle) {
		(RawWindowHandle::AppKit(handle), _) => {
			Ok(NativeWindowHandle::MacOs { view: handle.ns_view.as_ptr() })
		}
		(RawWindowHandle::Win32(handle), _) => {
			Ok(NativeWindowHandle::Windows { window: handle.hwnd.get() as *mut c_void, instance: handle.hinstance.map_or(std::ptr::null_mut(), |instance| instance.get() as *mut c_void) })
		}
		(RawWindowHandle::Xlib(handle), RawDisplayHandle::Xlib(display)) => {
			// 운영체제마다 폭이 다른 수라 옮긴다. (윈도우의 C long 은 32 비트다)
			#[allow(clippy::unnecessary_cast)]
			let window = handle.window as u64;
			Ok(NativeWindowHandle::X11 { display: display.display.map_or(std::ptr::null_mut(), |display| display.as_ptr()), window, screen: display.screen })
		}
		(RawWindowHandle::Wayland(handle), RawDisplayHandle::Wayland(display)) => {
			Ok(NativeWindowHandle::Wayland { display: display.display.as_ptr(), surface: handle.surface.as_ptr() })
		}
		(window_handle, _) => {
			Err(format!("그래픽 장치를 끼울 수 없는 창입니다. ({:?})", window_handle))
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use raw_window_handle::{AndroidNdkWindowHandle, AppKitDisplayHandle, AppKitWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, Win32WindowHandle, WindowsDisplayHandle, XlibDisplayHandle, XlibWindowHandle};
	use std::num::NonZeroIsize;
	use std::ptr::NonNull;

	//==============================================================================
	/// 창 라이브러리의 손잡이마다 같은 값을 담은 엔진의 열거가 나오고, 모르는 창은 까닭을 준다.
	//==============================================================================
	#[test]
	fn window_handles_keep_their_values() {
		let pointer = |value: usize| NonNull::new(value as *mut c_void).unwrap();
		let app_kit = convert_window_handle(RawWindowHandle::AppKit(AppKitWindowHandle::new(pointer(16))), RawDisplayHandle::AppKit(AppKitDisplayHandle::new()));
		assert_eq!(app_kit, Ok(NativeWindowHandle::MacOs { view: 16 as *mut c_void }));
		let mut win32_handle = Win32WindowHandle::new(NonZeroIsize::new(32).unwrap());
		let windows_display = RawDisplayHandle::Windows(WindowsDisplayHandle::new());
		assert_eq!(convert_window_handle(RawWindowHandle::Win32(win32_handle), windows_display), Ok(NativeWindowHandle::Windows { window: 32 as *mut c_void, instance: std::ptr::null_mut() }));
		win32_handle.hinstance = NonZeroIsize::new(48);
		assert_eq!(convert_window_handle(RawWindowHandle::Win32(win32_handle), windows_display), Ok(NativeWindowHandle::Windows { window: 32 as *mut c_void, instance: 48 as *mut c_void }));
		let x11 = convert_window_handle(RawWindowHandle::Xlib(XlibWindowHandle::new(77)), RawDisplayHandle::Xlib(XlibDisplayHandle::new(Some(pointer(64)), 1)));
		assert_eq!(x11, Ok(NativeWindowHandle::X11 { display: 64 as *mut c_void, window: 77, screen: 1 }));
		let wayland = convert_window_handle(RawWindowHandle::Wayland(WaylandWindowHandle::new(pointer(80))), RawDisplayHandle::Wayland(WaylandDisplayHandle::new(pointer(96))));
		assert_eq!(wayland, Ok(NativeWindowHandle::Wayland { display: 96 as *mut c_void, surface: 80 as *mut c_void }));
		assert!(convert_window_handle(RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(pointer(16))), windows_display).unwrap_err().contains("끼울 수 없는 창"));
	}

	//==============================================================================
	/// 맡긴 함수는 뒤에 맡긴 것이 앞의 것을 덮고, 스레드마다 따로다.
	//==============================================================================
	#[test]
	fn factories_belong_to_their_thread() {
		assert!(!has_graphics_device_factory());
		install_graphics_device(|_| Err(String::from("앞의 것")));
		install_graphics_device(|_| Err(String::from("뒤의 것")));
		assert!(has_graphics_device_factory());
		std::thread::spawn(|| assert!(!has_graphics_device_factory())).join().unwrap();
		let request = GraphicsDeviceRequest { window_handle: NativeWindowHandle::MacOs { view: std::ptr::null_mut() }, screen_size: [1, 1], scale_factor: 1.0, use_vertical_sync: true, sample_count: 0, color_space: ColorSpace::Gamma };
		let factory = GRAPHICS_DEVICE_FACTORY.with(|factory_slot| factory_slot.borrow_mut().take()).unwrap();
		assert_eq!(factory(&request).err().as_deref(), Some("뒤의 것"));
	}
}
