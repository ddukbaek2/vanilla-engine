//==============================================================================
//! 그래픽 장치의 GPU 시간 재기 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수로 부른다)
//! - 잰 시간이 나오고, 다 읽은 재기를 다시 쓰고, 나오지 않은 재기는 기다리지 않는지 본다.
//! - 잴 수 없는 기기에서는 GL 을 부르지 않고 None 인지 본다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphicsdevice::*;
use crate::core::imagetexturecache::fake_gl;
use glow::HasContext;
use std::rc::Rc;

//==============================================================================
/// 상태 캐시를 건 컨텍스트와 비울 판.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	glstatecache::attach(&gl);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba16Float, [512, 512], sampler)).expect("텍스처");
	gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
	gl
}

//==============================================================================
/// 판을 여러 번 비우고 끝나기를 기다리기.
//==============================================================================
fn draw_and_wait(gl: &GlContext) {
	unsafe {
		for index in 0..16 {
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &[index as f32, 0.0, 0.0, 1.0]);
		}
	}
	gl.end_device_timer();
	unsafe {
		gl.finish();
	}
}

//==============================================================================
/// 재기를 열고 닫으면 시간이 나오고, 다 읽은 재기는 새로 짓지 않고 다시 쓴다. 나중 것이 나왔으면 앞의 것도 나와 있다.
//==============================================================================
#[test]
fn timers_return_time_and_are_reused() {
	let gl = create_context();
	let first = gl.begin_device_timer(None).expect("재기");
	draw_and_wait(&gl);
	let second = gl.begin_device_timer(None).expect("재기");
	draw_and_wait(&gl);
	assert_ne!(first, second);
	assert!(gl.read_device_timer(second).is_some());
	assert!(gl.read_device_timer(first).is_some());
	// 읽은 값은 다시 읽어도 같다.
	assert_eq!(gl.read_device_timer(first), gl.read_device_timer(first));
	let reused = gl.begin_device_timer(Some(first)).expect("재기");
	assert_eq!(reused, first);
	draw_and_wait(&gl);
	assert!(gl.read_device_timer(reused).is_some());
	assert!(!gl.take_device_timer_disjoint(), "데스크탑의 시계는 끊기지 않는다");
	for timer in [first, second] {
		gl.delete_device_timer(timer);
	}
	assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 시간 질의가 없는 기기에서는 재지 않는다. (GL 을 부르지 않는다, 다시 쓸 재기를 주어도 같다)
//==============================================================================
#[test]
fn devices_without_timers_answer_none() {
	let gl = fake_gl::create_context();
	gl.read_opengl_device("시험").set_limits_for_test(DeviceLimits { has_timer: false, ..DeviceLimits::new_unknown() });
	assert_eq!(gl.begin_device_timer(None), None);
	assert_eq!(gl.begin_device_timer(Some(TimerHandle::from_index(std::num::NonZeroU32::new(3).expect("번호")))), None);
}
