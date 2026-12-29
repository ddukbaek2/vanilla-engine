//==============================================================================
//! 창의 표면. (운영체제마다의 창 손잡이를 Vulkan 의 표면으로, 창에 묻는 것)
//! - 리눅스는 Xlib 과 웨이랜드, 윈도우는 Win32, 맥은 창의 뷰에 붙인 CAMetalLayer 다. (맥은 시험용)
//! - 손잡이만 넘기면 드라이버가 창과 이야기한다. 이 크레이트는 창 라이브러리에 의존하지 않고, 꼭 물어야 하는 것(보이는지, 주사율)만 운영체제의 함수로 묻는다.
//! - 리눅스에서는 창이 보이는지 묻지 않는다. 가려진 창의 버퍼는 늦게 오므로 기다리는 자리에서 알게 된다. (window.rs)
//==============================================================================
use crate::gpu::explain;
#[cfg(target_os = "macos")]
use crate::metallayer::MetalLayer;
use ash::vk;
use std::ffi::{c_void, CStr};
use std::time::Duration;

/// 화면의 주사율을 모를 때의 값.
const FALLBACK_REFRESH_RATE: f64 = 60.0;

/// 붙일 창. (운영체제마다 짓는 것이 다르다)
#[allow(dead_code)]
pub(crate) enum WindowTarget {
	/// 윈도우의 HWND 와 HINSTANCE.
	Win32 { window: *mut c_void, instance: *mut c_void },
	/// Xlib 의 Display 와 Window.
	Xlib { display: *mut c_void, window: u64 },
	/// wl_display 와 wl_surface.
	Wayland { display: *mut c_void, surface: *mut c_void },
	/// 맥의 뷰에 붙인 레이어.
	#[cfg(target_os = "macos")]
	Metal(MetalLayer),
}

#[cfg(target_os = "windows")]
#[link(name = "user32")]
unsafe extern "system" {
	fn IsWindowVisible(window: *mut c_void) -> i32;
	fn IsIconic(window: *mut c_void) -> i32;
	fn GetDC(window: *mut c_void) -> *mut c_void;
	fn ReleaseDC(window: *mut c_void, device_context: *mut c_void) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "gdi32")]
unsafe extern "system" {
	fn GetDeviceCaps(device_context: *mut c_void, index: i32) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
	fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

/// 주사율을 묻는 번호. (GetDeviceCaps 의 VREFRESH)
#[cfg(target_os = "windows")]
const VERTICAL_REFRESH_INDEX: i32 = 116;

impl WindowTarget {
	//==============================================================================
	/// 엔진이 준 창에서.
	///
	/// # 인자
	/// - `request`: 엔진의 요청.
	///
	/// # 돌려줌
	/// 붙일 창. 손잡이가 비었거나 모르는 창이면 까닭.
	//==============================================================================
	#[cfg(not(vanilla_external_platform))]
	pub(crate) fn new(request: &vanilla::GraphicsDeviceRequest) -> Result<WindowTarget, String> {
		use vanilla::NativeWindowHandle;
		let has_null = match request.window_handle {
			NativeWindowHandle::Windows { window, .. } => window.is_null(),
			NativeWindowHandle::X11 { display, window, .. } => display.is_null() || window == 0,
			NativeWindowHandle::Wayland { display, surface } => display.is_null() || surface.is_null(),
			NativeWindowHandle::MacOs { view } => view.is_null(),
			_ => false,
		};
		if has_null {
			return Err(format!("Vulkan 장치: 창의 손잡이가 비어 있습니다. ({:?})", request.window_handle));
		}
		match request.window_handle {
			#[cfg(target_os = "windows")]
			NativeWindowHandle::Windows { window, instance } => {
				// SAFETY: 이름을 비우면 이 실행 파일의 손잡이를 준다.
				let instance = if instance.is_null() { unsafe { GetModuleHandleW(std::ptr::null()) } } else { instance };
				Ok(WindowTarget::Win32 { window, instance })
			}
			#[cfg(target_os = "linux")]
			NativeWindowHandle::X11 { display, window, .. } => Ok(WindowTarget::Xlib { display, window }),
			#[cfg(target_os = "linux")]
			NativeWindowHandle::Wayland { display, surface } => Ok(WindowTarget::Wayland { display, surface }),
			#[cfg(target_os = "macos")]
			NativeWindowHandle::MacOs { view } => Ok(WindowTarget::Metal(MetalLayer::new(view, request.scale_factor)?)),
			other => Err(format!("Vulkan 장치: 이 운영체제의 창이 아닙니다. ({:?})", other)),
		}
	}

	//==============================================================================
	/// 이 창의 표면을 짓는 인스턴스의 확장.
	//==============================================================================
	pub(crate) fn get_extension_name(&self) -> &'static CStr {
		match self {
			WindowTarget::Win32 { .. } => ash::khr::win32_surface::NAME,
			WindowTarget::Xlib { .. } => ash::khr::xlib_surface::NAME,
			WindowTarget::Wayland { .. } => ash::khr::wayland_surface::NAME,
			#[cfg(target_os = "macos")]
			WindowTarget::Metal(_) => ash::ext::metal_surface::NAME,
		}
	}

	//==============================================================================
	/// 표면 짓기.
	//==============================================================================
	fn create_surface(&self, entry: &ash::Entry, instance: &ash::Instance) -> Result<vk::SurfaceKHR, vk::Result> {
		// SAFETY: 엔진이 준 창이고 장치보다 오래 산다. 이 확장을 켠 인스턴스다.
		unsafe {
			match self {
				WindowTarget::Win32 { window, instance: module } => {
					ash::khr::win32_surface::Instance::new(entry, instance).create_win32_surface(&vk::Win32SurfaceCreateInfoKHR::default().hinstance(*module as vk::HINSTANCE).hwnd(*window as vk::HWND), None)
				}
				WindowTarget::Xlib { display, window } => {
					ash::khr::xlib_surface::Instance::new(entry, instance).create_xlib_surface(&vk::XlibSurfaceCreateInfoKHR::default().dpy(display.cast()).window(*window as vk::Window), None)
				}
				WindowTarget::Wayland { display, surface } => {
					ash::khr::wayland_surface::Instance::new(entry, instance).create_wayland_surface(&vk::WaylandSurfaceCreateInfoKHR::default().display(display.cast()).surface(surface.cast()), None)
				}
				#[cfg(target_os = "macos")]
				WindowTarget::Metal(layer) => {
					ash::ext::metal_surface::Instance::new(entry, instance).create_metal_surface(&vk::MetalSurfaceCreateInfoEXT::default().layer(layer.get_layer()), None)
				}
			}
		}
	}

	//==============================================================================
	/// 숨기지도 접지도 않은 창인지. (리눅스는 묻지 않고 보인다고 친다)
	///
	/// # 인자
	/// - `has_presented`: 한 번이라도 넘겼는지.
	//==============================================================================
	#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
	pub(crate) fn is_shown(&self, has_presented: bool) -> bool {
		match self {
			// SAFETY: 엔진이 쥔 창의 상태만 묻는다.
			#[cfg(target_os = "windows")]
			WindowTarget::Win32 { window, .. } => unsafe { IsWindowVisible(*window) != 0 && IsIconic(*window) == 0 },
			#[cfg(target_os = "macos")]
			WindowTarget::Metal(layer) => layer.is_shown(has_presented),
			_ => true,
		}
	}

	//==============================================================================
	/// 표면의 자리와 배율을 창에 맞추기. (스왑체인을 다시 짓기 앞에, 맥의 레이어만 스스로 따라가지 않는다)
	//==============================================================================
	pub(crate) fn follow_window(&self) {
		#[cfg(target_os = "macos")]
		if let WindowTarget::Metal(layer) = self {
			layer.follow_view();
		}
	}

	//==============================================================================
	/// 화면의 걸음을 엔진이 맞추는 창인지. (웨이랜드, 엔진이 프레임 콜백을 기다린다)
	//==============================================================================
	pub(crate) fn is_paced_by_engine(&self) -> bool {
		matches!(self, WindowTarget::Wayland { .. })
	}

	//==============================================================================
	/// 화면의 주사 하나의 시간. (넘기지 않는 프레임이 쉬는 만큼, 윈도우가 아니면 60 Hz 로 친다)
	//==============================================================================
	pub(crate) fn read_refresh_duration(&self) -> Duration {
		#[cfg(target_os = "windows")]
		if let WindowTarget::Win32 { window, .. } = self {
			// SAFETY: 엔진이 쥔 창이고, 받은 것은 바로 돌려준다.
			let refresh_rate = unsafe {
				let device_context = GetDC(*window);
				let refresh_rate = GetDeviceCaps(device_context, VERTICAL_REFRESH_INDEX);
				ReleaseDC(*window, device_context);
				refresh_rate
			};
			// 0 과 1 은 '기본 값' 이라는 뜻이다.
			if refresh_rate > 1 {
				return Duration::from_secs_f64(1.0 / f64::from(refresh_rate));
			}
		}
		Duration::from_secs_f64(1.0 / FALLBACK_REFRESH_RATE)
	}
}

/// 창의 표면. (인스턴스보다 먼저 놓는다)
pub(crate) struct WindowSurface {
	loader: ash::khr::surface::Instance,
	pub(crate) surface: vk::SurfaceKHR,
	/// 표면을 버린 뒤에 놓인다.
	pub(crate) target: WindowTarget,
}

impl WindowSurface {
	//==============================================================================
	/// 표면 짓기.
	///
	/// # 인자
	/// - `entry`: 로더.
	/// - `instance`: 이 창의 확장을 켠 인스턴스.
	/// - `target`: 붙일 창.
	//==============================================================================
	pub(crate) fn new(entry: &ash::Entry, instance: &ash::Instance, target: WindowTarget) -> Result<WindowSurface, String> {
		let surface = explain("창의 표면 짓기", target.create_surface(entry, instance))?;
		Ok(WindowSurface { loader: ash::khr::surface::Instance::new(entry, instance), surface, target })
	}

	//==============================================================================
	/// 잃은 표면을 버리고 새로 짓기. (스왑체인을 먼저 버린 뒤에)
	/// - 짓지 못하면 표면은 널이다. 그동안에는 표면에 묻지 않고, 이것부터 다시 부른다.
	///
	/// # 인자
	/// - `entry`: 로더.
	/// - `instance`: 이 창의 확장을 켠 인스턴스.
	/// - `physical_device`: 쓰고 있는 GPU.
	/// - `queue_family`: 넘기는 큐의 번호.
	///
	/// # 돌려줌
	/// 지었으면 Ok. 짓지 못했거나 그 큐가 새 표면에 넘길 수 없으면 오류.
	//==============================================================================
	pub(crate) fn renew(&mut self, entry: &ash::Entry, instance: &ash::Instance, physical_device: vk::PhysicalDevice, queue_family: u32) -> Result<(), vk::Result> {
		self.destroy();
		self.surface = self.target.create_surface(entry, instance)?;
		if !self.supports_queue(physical_device, queue_family) {
			self.destroy();
			return Err(vk::Result::ERROR_INITIALIZATION_FAILED);
		}
		Ok(())
	}

	//==============================================================================
	/// 표면 버리기.
	//==============================================================================
	fn destroy(&mut self) {
		// SAFETY: 이 표면의 스왑체인은 없다. 널이면 하는 일이 없다.
		unsafe {
			self.loader.destroy_surface(std::mem::take(&mut self.surface), None);
		}
	}

	//==============================================================================
	/// 그 큐가 이 창에 넘길 수 있는지.
	//==============================================================================
	pub(crate) fn supports_queue(&self, physical_device: vk::PhysicalDevice, queue_family: u32) -> bool {
		// SAFETY: 이 인스턴스의 GPU 와 큐의 번호다.
		unsafe { self.loader.get_physical_device_surface_support(physical_device, queue_family, self.surface) }.unwrap_or(false)
	}

	//==============================================================================
	/// 지금의 크기와 받는 것들.
	//==============================================================================
	pub(crate) fn read_capabilities(&self, physical_device: vk::PhysicalDevice) -> Result<vk::SurfaceCapabilitiesKHR, vk::Result> {
		// SAFETY: 이 인스턴스의 GPU 다.
		unsafe { self.loader.get_physical_device_surface_capabilities(physical_device, self.surface) }
	}

	//==============================================================================
	/// 받는 형식.
	//==============================================================================
	pub(crate) fn read_formats(&self, physical_device: vk::PhysicalDevice) -> Result<Vec<vk::SurfaceFormatKHR>, vk::Result> {
		// SAFETY: 위와 같다.
		unsafe { self.loader.get_physical_device_surface_formats(physical_device, self.surface) }
	}

	//==============================================================================
	/// 받는 넘기는 법.
	//==============================================================================
	pub(crate) fn read_present_modes(&self, physical_device: vk::PhysicalDevice) -> Result<Vec<vk::PresentModeKHR>, vk::Result> {
		// SAFETY: 위와 같다.
		unsafe { self.loader.get_physical_device_surface_present_modes(physical_device, self.surface) }
	}
}

impl Drop for WindowSurface {
	//==============================================================================
	/// 버리기. (창은 엔진이 닫는다)
	//==============================================================================
	fn drop(&mut self) {
		self.destroy();
	}
}
