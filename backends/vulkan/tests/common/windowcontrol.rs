//==============================================================================
//! 창을 밖에서 만지기. (크기, 접기와 되돌리기, 가장 크게, 닫기)
//! - X11 은 화면 서버에 따로 이어 엔진이 지은 창을 만진다. 엔진의 이음은 건드리지 않으므로 다른 스레드에서도 쓴다.
//! - 웨이랜드에는 남의 창을 만지는 길이 없다. 크기는 그리는 쪽이 정하므로 화면의 크기를 바꾸는 것이 곧 창의 크기를 바꾸는 것이고, 접기는 부탁할 수만 있고 되돌리지 못한다.
//! - 맥과 윈도우에서는 만지지 않는다.
//==============================================================================
use vanilla::NativeWindowHandle;

/// 밖에서 만지는 창.
#[cfg(target_os = "linux")]
pub struct WindowControl {
	xlib: x11_dl::xlib::Xlib,
	display: *mut x11_dl::xlib::Display,
	window: x11_dl::xlib::Window,
}

/// 밖에서 만지는 창. (이 운영체제에서는 짓지 않는다)
#[cfg(not(target_os = "linux"))]
pub struct WindowControl(());

#[cfg(target_os = "linux")]
impl WindowControl {
	//==============================================================================
	/// 창에 붙기. (X11 의 창이 아니면 None)
	//==============================================================================
	pub fn open(handle: NativeWindowHandle) -> Option<WindowControl> {
		let NativeWindowHandle::X11 { window, .. } = handle else {
			return None;
		};
		let xlib = x11_dl::xlib::Xlib::open().expect("libX11");
		// SAFETY: 환경 변수 DISPLAY 의 화면 서버에 새로 잇는다.
		let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
		assert!(!display.is_null(), "화면 서버에 잇지 못했다");
		Some(WindowControl { xlib, display, window: window as x11_dl::xlib::Window })
	}

	//==============================================================================
	/// 이름의 번호.
	//==============================================================================
	fn find_atom(&self, name: &std::ffi::CStr) -> x11_dl::xlib::Atom {
		// SAFETY: 이 이음의 물음이고 글은 부르는 동안 산다.
		unsafe { (self.xlib.XInternAtom)(self.display, name.as_ptr(), 0) }
	}

	//==============================================================================
	/// 바탕 창. (첫 화면의 것)
	//==============================================================================
	fn read_root(&self) -> x11_dl::xlib::Window {
		// SAFETY: 이 이음의 물음이다.
		unsafe { (self.xlib.XDefaultRootWindow)(self.display) }
	}

	//==============================================================================
	/// 창 관리자가 있는지. (_NET_SUPPORTING_WM_CHECK, 없으면 접기와 가장 크게가 되지 않는다)
	//==============================================================================
	pub fn has_window_manager(&self) -> bool {
		let atom = self.find_atom(c"_NET_SUPPORTING_WM_CHECK");
		let (mut kind, mut bit_count, mut item_count, mut rest_byte_count, mut bytes) = (0, 0, 0, 0, std::ptr::null_mut());
		// SAFETY: 결과의 자리를 주고, 받은 것은 바로 놓는다.
		unsafe {
			(self.xlib.XGetWindowProperty)(self.display, self.read_root(), atom, 0, 1, 0, 0, &mut kind, &mut bit_count, &mut item_count, &mut rest_byte_count, &mut bytes);
			if !bytes.is_null() {
				(self.xlib.XFree)(bytes.cast());
			}
		}
		item_count > 0
	}

	//==============================================================================
	/// 지금의 크기와 보이는지. (화면 서버에 묻는다, 창이 사라졌으면 멈춘다)
	//==============================================================================
	fn read_attributes(&self) -> ([u32; 2], bool) {
		// SAFETY: 정수만 든 구조체라 0 으로 채워도 되고, 창은 엔진이 쥐고 있다.
		let attributes = unsafe {
			let mut attributes: x11_dl::xlib::XWindowAttributes = std::mem::zeroed();
			assert!((self.xlib.XGetWindowAttributes)(self.display, self.window, &mut attributes) != 0, "창의 크기를 묻지 못했다");
			attributes
		};
		([attributes.width as u32, attributes.height as u32], attributes.map_state == x11_dl::xlib::IsViewable)
	}

	//==============================================================================
	/// 창 안쪽의 크기.
	//==============================================================================
	pub fn read_size(&self) -> [u32; 2] {
		self.read_attributes().0
	}

	//==============================================================================
	/// 화면 서버가 부탁을 다 받을 때까지 기다리기.
	//==============================================================================
	fn finish(&self) {
		// SAFETY: 이 이음의 것이다.
		unsafe {
			(self.xlib.XSync)(self.display, 0);
		}
	}

	//==============================================================================
	/// 크기를 바꾸라고 하기. (창 관리자가 있으면 조금 뒤에 바뀐다)
	//==============================================================================
	pub fn request_size(&self, size: [u32; 2]) {
		// SAFETY: 창은 엔진이 쥐고 있다.
		unsafe {
			(self.xlib.XResizeWindow)(self.display, self.window, size[0], size[1]);
		}
		self.finish();
	}

	//==============================================================================
	/// 그 꼴이 될 때까지 기다리기. (2 초까지)
	///
	/// # 돌려줌
	/// 되었으면 true.
	//==============================================================================
	fn wait_until(&self, is_done: impl Fn([u32; 2], bool) -> bool) -> bool {
		for _ in 0..200 {
			let (size, is_viewable) = self.read_attributes();
			if is_done(size, is_viewable) {
				return true;
			}
			std::thread::sleep(std::time::Duration::from_millis(10));
		}
		false
	}

	//==============================================================================
	/// 크기를 바꾸고 바뀔 때까지 기다리기.
	//==============================================================================
	pub fn resize(&self, size: [u32; 2]) {
		self.request_size(size);
		assert!(self.wait_until(|now_size, _| now_size == size), "창의 크기가 {:?} 로 바뀌지 않았다. ({:?})", size, self.read_size());
	}

	//==============================================================================
	/// 접기. (창 관리자가 접는다)
	///
	/// # 돌려줌
	/// 접혔으면 true.
	//==============================================================================
	pub fn minimize(&self) -> bool {
		// SAFETY: 창은 엔진이 쥐고 있다.
		unsafe {
			(self.xlib.XIconifyWindow)(self.display, self.window, (self.xlib.XDefaultScreen)(self.display));
		}
		self.finish();
		self.wait_until(|_, is_viewable| !is_viewable)
	}

	//==============================================================================
	/// 접은 것을 되돌리기.
	//==============================================================================
	pub fn restore(&self) -> bool {
		// SAFETY: 위와 같다.
		unsafe {
			(self.xlib.XMapWindow)(self.display, self.window);
		}
		self.finish();
		self.wait_until(|_, is_viewable| is_viewable)
	}

	//==============================================================================
	/// 창에 관한 부탁 보내기.
	//==============================================================================
	fn send_message(&self, receiver: x11_dl::xlib::Window, message_type: x11_dl::xlib::Atom, values: [std::os::raw::c_long; 5], event_mask: std::os::raw::c_long) {
		let mut data = x11_dl::xlib::ClientMessageData::new();
		values.into_iter().enumerate().for_each(|(index, value)| data.set_long(index, value));
		let message = x11_dl::xlib::XClientMessageEvent { type_: x11_dl::xlib::ClientMessage, serial: 0, send_event: 1, display: self.display, window: self.window, message_type, format: 32, data };
		// SAFETY: 사건은 부르는 동안 살아 있다.
		unsafe {
			(self.xlib.XSendEvent)(self.display, receiver, 0, event_mask, &mut x11_dl::xlib::XEvent { client_message: message });
		}
		self.finish();
	}

	//==============================================================================
	/// 가장 크게 하거나 되돌리기. (창 관리자에게 부탁한다)
	//==============================================================================
	pub fn set_maximized(&self, is_maximized: bool) {
		let [horizontal, vertical] = [c"_NET_WM_STATE_MAXIMIZED_HORZ", c"_NET_WM_STATE_MAXIMIZED_VERT"].map(|name| self.find_atom(name) as std::os::raw::c_long);
		self.send_message(self.read_root(), self.find_atom(c"_NET_WM_STATE"), [is_maximized.into(), horizontal, vertical, 1, 0], x11_dl::xlib::SubstructureRedirectMask | x11_dl::xlib::SubstructureNotifyMask);
	}

	//==============================================================================
	/// 닫으라고 하기. (닫기 단추를 누른 것과 같다)
	//==============================================================================
	pub fn close(&self) {
		let delete_atom = self.find_atom(c"WM_DELETE_WINDOW") as std::os::raw::c_long;
		self.send_message(self.window, self.find_atom(c"WM_PROTOCOLS"), [delete_atom, 0, 0, 0, 0], 0);
	}
}

#[cfg(target_os = "linux")]
impl Drop for WindowControl {
	//==============================================================================
	/// 이음 끊기.
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 한 번 닫는다.
		unsafe {
			(self.xlib.XCloseDisplay)(self.display);
		}
	}
}

#[cfg(not(target_os = "linux"))]
impl WindowControl {
	pub fn open(_: NativeWindowHandle) -> Option<WindowControl> {
		None
	}

	pub fn has_window_manager(&self) -> bool {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn read_size(&self) -> [u32; 2] {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn request_size(&self, _: [u32; 2]) {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn resize(&self, _: [u32; 2]) {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn minimize(&self) -> bool {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn restore(&self) -> bool {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn set_maximized(&self, _: bool) {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}

	pub fn close(&self) {
		unreachable!("이 운영체제의 창은 밖에서 만지지 않는다")
	}
}
