//==============================================================================
//! 맥의 창에 붙는 레이어. (Vulkan 을 Metal 로 옮기는 층이 그릴 CAMetalLayer, 시험용)
//! - 뷰의 레이어는 바꾸지 않고 그 아래에 하나를 더 붙인다. 장치를 버리면 떼어 내어, 다음 장치가 같은 창에 붙는다.
//! - 부르는 것이 몇 되지 않아 묶음 크레이트 없이 Objective-C 런타임의 함수로 부른다.
//! - 색 공간은 옮기는 층이 스왑체인을 지을 때 정한다.
//==============================================================================
use std::ffi::{c_char, c_int, c_void, CStr};

/// 창이 조금이라도 보인다는 비트. (NSWindowOcclusionStateVisible)
const OCCLUSION_STATE_VISIBLE: usize = 1 << 1;

/// 자리와 크기. (CGRect, 점)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LayerRect {
	origin: [f64; 2],
	size: [f64; 2],
}

type Object = *mut c_void;
type Selector = *const c_void;

#[link(name = "objc")]
unsafe extern "C" {
	fn objc_getClass(name: *const c_char) -> Object;
	fn sel_registerName(name: *const c_char) -> Selector;
	fn objc_msgSend();
	/// 큰 구조체를 돌려주는 부름. (인텔 맥에만 있다)
	#[cfg(target_arch = "x86_64")]
	fn objc_msgSend_stret();
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
	fn pthread_main_np() -> c_int;
}

//==============================================================================
/// 받는 것 없이 부르기. (R 은 레지스터 하나에 드는 것만)
///
/// # Safety
/// 살아 있는 것이거나 널이고, 이름의 함수가 받는 것 없이 R 을 준다.
//==============================================================================
unsafe fn send<R>(object: Object, name: &CStr) -> R {
	// SAFETY: 부르는 쪽의 약속대로다. 널에 보내면 0 이 온다.
	unsafe {
		let call: unsafe extern "C" fn(Object, Selector) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
		call(object, sel_registerName(name.as_ptr()))
	}
}

//==============================================================================
/// 하나를 주고 부르기.
///
/// # Safety
/// 살아 있는 것이거나 널이고, 이름의 함수가 A 하나를 받고 돌려주는 것이 없다.
//==============================================================================
unsafe fn send_with<A>(object: Object, name: &CStr, argument: A) {
	// SAFETY: 부르는 쪽의 약속대로다.
	unsafe {
		let call: unsafe extern "C" fn(Object, Selector, A) = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
		call(object, sel_registerName(name.as_ptr()), argument);
	}
}

//==============================================================================
/// 뷰의 자리와 크기.
///
/// # Safety
/// 살아 있는 NSView 다.
//==============================================================================
unsafe fn read_bounds(view: Object) -> LayerRect {
	// SAFETY: bounds 는 CGRect 를 준다. 인텔에서는 큰 구조체를 받는 자리를 먼저 주는 부름을 쓴다.
	unsafe {
		#[cfg(target_arch = "x86_64")]
		{
			let mut rect = LayerRect::default();
			let call: unsafe extern "C" fn(*mut LayerRect, Object, Selector) = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
			call(&mut rect, view, sel_registerName(c"bounds".as_ptr()));
			rect
		}
		#[cfg(not(target_arch = "x86_64"))]
		{
			send(view, c"bounds")
		}
	}
}

//==============================================================================
/// 레이어의 셈을 움직임 없이 고치기. (따로 붙인 레이어는 자리와 배율이 0.25 초에 걸쳐 바뀐다)
//==============================================================================
fn change_layer(change: impl FnOnce()) {
	// SAFETY: CATransaction 의 여닫기다.
	unsafe {
		let transaction = objc_getClass(c"CATransaction".as_ptr());
		send::<()>(transaction, c"begin");
		send_with(transaction, c"setDisableActions:", true);
		change();
		send::<()>(transaction, c"commit");
	}
}

/// 창의 뷰에 붙인 레이어.
pub(crate) struct MetalLayer {
	view: Object,
	/// 하나 쥐고 있는 CAMetalLayer.
	layer: Object,
}

impl MetalLayer {
	//==============================================================================
	/// 뷰에 레이어 붙이기.
	///
	/// # 인자
	/// - `view`: NSView 의 포인터. (살아 있고 널이 아닌 것, 창이 장치보다 오래 산다)
	/// - `scale_factor`: 창의 배율.
	///
	/// # 돌려줌
	/// 레이어. 주 스레드가 아니거나 뷰에 레이어가 없으면 까닭.
	//==============================================================================
	#[cfg_attr(vanilla_external_platform, allow(dead_code))]
	pub(crate) fn new(view: Object, scale_factor: f64) -> Result<MetalLayer, String> {
		// SAFETY: 엔진이 준 NSView 이고, 주 스레드인 것을 먼저 본다.
		unsafe {
			if pthread_main_np() == 0 {
				return Err(String::from("Vulkan 장치: 창에 붙이는 장치는 주 스레드에서 짓습니다."));
			}
			send_with(view, c"setWantsLayer:", true);
			let root_layer: Object = send(view, c"layer");
			if root_layer.is_null() {
				return Err(String::from("Vulkan 장치: 창의 뷰에 레이어가 없습니다."));
			}
			let layer: Object = send(objc_getClass(c"CAMetalLayer".as_ptr()), c"new");
			let _: Object = send(view, c"retain");
			let bounds = read_bounds(view);
			change_layer(|| {
				send_with(layer, c"setFrame:", bounds);
				send_with(layer, c"setContentsScale:", scale_factor);
				send_with(layer, c"setOpaque:", true);
				send_with(root_layer, c"addSublayer:", layer);
			});
			Ok(MetalLayer { view, layer })
		}
	}

	//==============================================================================
	/// CAMetalLayer 의 포인터.
	//==============================================================================
	pub(crate) fn get_layer(&self) -> *const c_void {
		self.layer
	}

	//==============================================================================
	/// 자리와 배율을 뷰에 맞추기.
	//==============================================================================
	pub(crate) fn follow_view(&self) {
		// SAFETY: 쥐고 있는 뷰와 레이어이고 주 스레드다. (장치는 지은 스레드에서만 쓴다)
		unsafe {
			let bounds = read_bounds(self.view);
			let window: Object = send(self.view, c"window");
			let scale_factor: f64 = if window.is_null() { 0.0 } else { send(window, c"backingScaleFactor") };
			change_layer(|| {
				send_with(self.layer, c"setFrame:", bounds);
				if scale_factor > 0.0 {
					send_with(self.layer, c"setContentsScale:", scale_factor);
				}
			});
		}
	}

	//==============================================================================
	/// 창이 조금이라도 보이는지. (갓 띄운 창은 보인다는 알림이 한두 프레임 늦어, 첫 프레임은 띄우기만 했으면 보인다고 친다)
	//==============================================================================
	pub(crate) fn is_shown(&self, has_presented: bool) -> bool {
		// SAFETY: 쥐고 있는 뷰의 창에 묻는다. 창이 없으면 모두 0 이다.
		unsafe {
			let window: Object = send(self.view, c"window");
			send::<usize>(window, c"occlusionState") & OCCLUSION_STATE_VISIBLE != 0 || !has_presented && send::<bool>(window, c"isVisible")
		}
	}
}

impl Drop for MetalLayer {
	//==============================================================================
	/// 떼고 놓기.
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 지을 때 쥔 것을 한 번씩 놓는다.
		unsafe {
			change_layer(|| send::<()>(self.layer, c"removeFromSuperlayer"));
			send::<()>(self.layer, c"release");
			send::<()>(self.view, c"release");
		}
	}
}
