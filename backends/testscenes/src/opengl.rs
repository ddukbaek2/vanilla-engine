//==============================================================================
//! 창 없는 OpenGL. (맥, 기준을 뜨는 도구와 맥에서 도는 백엔드의 시험이 견줄 그림을 그린다)
//==============================================================================
use std::ffi::{c_char, c_void};

#[link(name = "OpenGL", kind = "framework")]
extern "C" {
	fn CGLChoosePixelFormat(attribute_list: *const i32, pixel_format: *mut *mut c_void, pixel_format_count: *mut i32) -> i32;
	fn CGLCreateContext(pixel_format: *mut c_void, shared_context: *mut c_void, context: *mut *mut c_void) -> i32;
	fn CGLSetCurrentContext(context: *mut c_void) -> i32;
}

extern "C" {
	fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

//==============================================================================
/// 창 없는 GL 컨텍스트. (이 스레드의 것으로 건다, 4.1 코어)
///
/// # 돌려줌
/// 컨텍스트. (짓지 못하면 멈춘다, 프로그램이 끝날 때까지 남는다)
//==============================================================================
pub fn create_opengl() -> glow::Context {
	// kCGLPFAOpenGLProfile, kCGLOGLPVersion_3_2_Core, kCGLPFAAccelerated.
	let attribute_list: [i32; 4] = [99, 0x3200, 73, 0];
	let (mut pixel_format, mut pixel_format_count, mut context) = (std::ptr::null_mut(), 0, std::ptr::null_mut());
	// SAFETY: 결과의 자리를 주고, 컨텍스트는 프로그램이 끝날 때까지 이 스레드에 걸어 둔다.
	unsafe {
		assert_eq!(CGLChoosePixelFormat(attribute_list.as_ptr(), &mut pixel_format, &mut pixel_format_count), 0, "픽셀 형식");
		assert_eq!(CGLCreateContext(pixel_format, std::ptr::null_mut(), &mut context), 0, "컨텍스트");
		assert_eq!(CGLSetCurrentContext(context), 0, "컨텍스트 걸기");
		// RTLD_DEFAULT 는 맥에서 -2.
		glow::Context::from_loader_function_cstr(|symbol_name| dlsym(-2isize as *mut c_void, symbol_name.as_ptr()) as *const _)
	}
}
