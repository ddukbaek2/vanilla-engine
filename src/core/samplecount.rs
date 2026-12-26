//==============================================================================
//! 멀티샘플 표본 수 고르기. (RenderTarget, 화면 판 ScreenFramebuffer, 품질 설정의 실제 값이 같이 쓴다, 원본 core/graphic/samplecount.js)
//! - 청한 수보다 크거나 같은 받는 수 가운데 가장 작은 것을 고르고, 그런 것이 없으면 가장 큰 받는 수를 고른다.
//!   GL 의 glRenderbufferStorageMultisample 이 RENDERBUFFER_SAMPLES 를 정하는 규칙(OpenGL ES 3.0.6 의 4.4.2.1 절, 청한 수 이상인 가장 작은 받는 수)과 같다.
//! - 2 보다 작게 청하면 멀티샘플 없음(0)이다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphicsdevice::gldevice;

//==============================================================================
/// 받는 수 목록에서 표본 수 고르기. (GL 을 부르지 않는다)
///
/// # 인자
/// - `requested_sample_count`: 청한 표본 수.
/// - `supported_sample_count_list`: 받는 표본 수 목록. (차례는 상관없다)
///
/// # 돌려줌
/// 지을 표본 수. (청한 수나 고른 수가 2 보다 작으면 0)
//==============================================================================
pub(crate) fn choose_sample_count(requested_sample_count: i32, supported_sample_count_list: &[i32]) -> i32 {
	if requested_sample_count < 2 {
		return 0;
	}
	let smallest_sample_count = supported_sample_count_list.iter().copied().filter(|supported_sample_count| *supported_sample_count >= requested_sample_count).min();
	let largest_sample_count = supported_sample_count_list.iter().copied().max();
	let sample_count = smallest_sample_count.or(largest_sample_count).unwrap_or(0);
	if sample_count >= 2 {
		sample_count
	}
	else {
		0
	}
}

//==============================================================================
/// 렌더버퍼 포맷들이 모두 받는 표본 수 목록 읽기. (한 프레임버퍼의 어태치먼트는 표본 수가 같아야 완성된다)
/// - MAX_SAMPLES 를 넘는 수는 뺀다.
/// - 엔진이 쓰는 형식의 답은 장치가 기억하지만, 목록을 새로 지으므로 프레임마다 부르는 쪽은 읽은 것을 쥐어 둔다.
///
/// # 인자
/// - `gl`: 물을 컨텍스트.
/// - `internal_format_list`: 같이 쓸 렌더버퍼 내부 포맷 목록.
///
/// # 돌려줌
/// 받는 표본 수 목록. (컨텍스트를 잃었거나 모두 받는 수가 없으면 빈 목록)
//==============================================================================
pub(crate) fn read_supported_sample_count_list(gl: &GlContext, internal_format_list: &[u32]) -> Vec<i32> {
	let maximum_sample_count = gl.get_limits().maximum_sample_count as i32;
	let mut common_sample_count_list: Option<Vec<i32>> = None;
	for internal_format in internal_format_list {
		let format_sample_count_list = read_format_sample_count_list(gl, *internal_format);
		let mut sample_count_list = common_sample_count_list.unwrap_or_else(|| format_sample_count_list.clone());
		sample_count_list.retain(|sample_count| *sample_count <= maximum_sample_count && format_sample_count_list.contains(sample_count));
		common_sample_count_list = Some(sample_count_list);
	}
	common_sample_count_list.unwrap_or_default()
}

//==============================================================================
/// 렌더버퍼 포맷 하나가 받는 표본 수. (GL 내부 형식으로)
/// - 엔진이 쓰지 않는 형식(게임이 RenderTarget::read_supported_sample_count 에 준 것)은 GL 장치에 바로 묻는다.
//==============================================================================
fn read_format_sample_count_list(gl: &GlContext, internal_format: u32) -> Vec<i32> {
	let sample_count_list = match gldevice::find_texture_format(internal_format) {
		Some(texture_format) => {
			gl.read_format_support(texture_format).sample_counts
		}
		None if !gl.is_opengl() => {
			// 끼운 장치는 엔진의 표에 있는 형식만 짓는다.
			Vec::new()
		}
		None => {
			gl.read_opengl_device("get_internal_format_i32_slice").read_sample_count_list(internal_format)
		}
	};
	sample_count_list.into_iter().map(|sample_count| sample_count as i32).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 고르는 표. (원본 tests/core/samplecount.test.mjs 와 같은 값, 청한 수 0, 1, 2, 3, 4, 8, 32)
	//==============================================================================
	#[test]
	fn choose_sample_count_matches_original() {
		let choice_table: [(&[i32], [i32; 7]); 6] = [
			(&[4], [0, 0, 4, 4, 4, 4, 4]),
			(&[8, 4, 2, 1], [0, 0, 2, 4, 4, 8, 8]),
			(&[], [0, 0, 0, 0, 0, 0, 0]),
			(&[16, 4], [0, 0, 4, 4, 4, 16, 16]),
			(&[1], [0, 0, 0, 0, 0, 0, 0]),
			(&[2, 8, 4], [0, 0, 2, 4, 4, 8, 8]),
		];
		for (supported_sample_count_list, expected) in choice_table {
			let chosen = [0, 1, 2, 3, 4, 8, 32].map(|requested_sample_count| choose_sample_count(requested_sample_count, supported_sample_count_list));
			assert_eq!(chosen, expected, "받는 수 {:?}", supported_sample_count_list);
		}
	}

	//==============================================================================
	/// 렌더 타깃과 화면 판의 포맷에서 고른 수가 GL 이 실제로 지은 수(RENDERBUFFER_SAMPLES)와 같다.
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn chosen_sample_count_matches_gl() {
		use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			panic!("창 없는 GL 컨텍스트를 짓지 못함");
		};
		crate::core::glstatecache::attach(&glow_context);
		let gl: &GlContext = &glow_context;
		let maximum_sample_count = unsafe { gl.get_parameter_i32(glow::MAX_SAMPLES) };
		for internal_format_list in [[glow::RGBA8, glow::DEPTH_COMPONENT24], [glow::RGBA16F, glow::DEPTH_COMPONENT24], [glow::RGB8, glow::DEPTH24_STENCIL8]] {
			let supported_sample_count_list = read_supported_sample_count_list(gl, &internal_format_list);
			println!("받는 수 {:?} (물을 수 있음 {}, MAX_SAMPLES {})", supported_sample_count_list, gl.read_opengl_device("get_internal_format_i32_slice").is_internal_format_query_supported(), maximum_sample_count);
			for requested_sample_count in [2, 3, 4, 8] {
				let chosen_sample_count = choose_sample_count(requested_sample_count, &supported_sample_count_list);
				unsafe {
					let renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
					gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
					gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, requested_sample_count.min(maximum_sample_count), internal_format_list[0], 8, 8);
					let built_sample_count = gl.get_renderbuffer_parameter_i32(glow::RENDERBUFFER, glow::RENDERBUFFER_SAMPLES);
					gl.bind_renderbuffer(glow::RENDERBUFFER, None);
					gl.delete_renderbuffer(renderbuffer);
					assert_eq!(chosen_sample_count, built_sample_count, "포맷 {:x?} 에서 {}", internal_format_list, requested_sample_count);
				}
			}
		}
		for (requested_sample_count, use_float_color) in [(0, false), (1, false), (2, false), (3, true), (4, true), (64, false)] {
			let options = RenderTargetOptions { sample_count: requested_sample_count, use_float_color, use_depth_texture: true, ..RenderTargetOptions::default() };
			let mut render_target = RenderTarget::new(gl, 8, 8, true, Some(options)).expect("렌더 타깃");
			let color_format = if use_float_color { glow::RGBA16F } else { glow::RGBA8 };
			assert_eq!(render_target.get_sample_count(), choose_sample_count(requested_sample_count, &read_supported_sample_count_list(gl, &[color_format, glow::DEPTH_COMPONENT24])), "렌더 타깃 {}", requested_sample_count);
			render_target.destroy(gl);
		}
		assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR);
	}
}
