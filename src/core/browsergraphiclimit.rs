//==============================================================================
//! 브라우저와 GPU 의 한계 살피기. (안쪽용, 원본 src/core/graphic/browsergraphiclimit.js, 규격대로 부르면 오류 없이 다른 결과를 내는 기기를 실제로 한 번 그려 보고 가른다)
//! - 데스크탑은 살필 것이 없다. 웹에서만 살핀다.
//! - 비교 깊이 텍스처의 선형 거르기: 애플 모바일 GPU 는 깊이 24 비트를 32 비트 실수로 지어 비교 거르기(2x2 PCF)를 하지 않고 가장 가까운 텍셀만 견준다. 그림자 가장자리가 계단으로 각진다. 16 비트는 거른다.
//!   (Metal Feature Set Tables, Depth32Float 의 Filter 는 Mac2 만, Depth16Unorm 은 모두. 아이폰 SE2, 아이패드 미니 6 의 iOS 27 에서 확인)
//! - 곧은 알파 그림: 사파리의 createImageBitmap 은 premultiplyAlpha 를 none 으로 주어도 알파를 곱했다가 되나눈 색을 준다. 알파가 작은 텍셀의 색이 뭉개진다. 그림 요소를 올리면 파일 그대로다. (같은 기기에서 확인)
//==============================================================================

//==============================================================================
/// 그림자 깊이 판의 깊이 비트 수. (24, 비교 거르기를 24 비트에 하지 않는 기기의 웹이면 16, 원본 readFilterableDepthBits)
/// - 32 비트 실수 텍스처를 선형으로 거르는 GPU 는 깊이도 거르므로 살피지 않는다. (데스크톱과 대부분의 안드로이드)
///
/// # 인자
/// - `gl`: 그림자 판을 지을 컨텍스트.
///
/// # 돌려줌
/// 깊이 비트 수. (24 나 16)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_filterable_depth_bits(_gl: &crate::GlContext) -> i32 {
	24
}

#[cfg(target_arch = "wasm32")]
pub(crate) use web::{is_straight_bitmap_unreliable, read_filterable_depth_bits};

#[cfg(target_arch = "wasm32")]
mod web {
	use glow::HasContext;
	use wasm_bindgen::{JsCast, JsValue};

	/// 비교 깊이 거르기를 살피는 셰이더. (깊이 0 과 1 인 두 텍셀의 한가운데를 0.5 와 견준다. 거르면 0.5, 거르지 않으면 0 이나 1)
	const PROBE_VERTEX_SHADER: &str = "#version 300 es
void main() {
	gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
";
	const PROBE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
uniform highp sampler2DShadow depthTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(textureLod(depthTexture, vec3(0.5, 0.5, 0.5), 0.0));
}
";

	thread_local! {
		/// 24 비트 깊이의 비교 거르기 결과. (살피기 전이면 None)
		static IS_PRECISE_DEPTH_FILTERABLE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
	}

	//==============================================================================
	/// 그림자 깊이 판의 깊이 비트 수. (원본 readFilterableDepthBits)
	//==============================================================================
	pub(crate) fn read_filterable_depth_bits(gl: &crate::GlContext) -> i32 {
		let is_filterable = IS_PRECISE_DEPTH_FILTERABLE.get().unwrap_or_else(|| {
			let is_filterable = gl.supported_extensions().contains("OES_texture_float_linear") || probe_depth_filter().unwrap_or(true);
			IS_PRECISE_DEPTH_FILTERABLE.set(Some(is_filterable));
			is_filterable
		});
		if is_filterable { 24 } else { 16 }
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처의 비교 읽기가 선형으로 걸러지는지 그려 보기. (잠깐 짓는 1 화소 캔버스에서 한다, 부르는 쪽 컨텍스트의 상태는 건드리지 않는다, 짓지 못하면 None)
	//==============================================================================
	fn probe_depth_filter() -> Option<bool> {
		let canvas = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into::<web_sys::HtmlCanvasElement>().ok()?;
		canvas.set_width(1);
		canvas.set_height(1);
		let context = canvas.get_context("webgl2").ok()??.dyn_into::<web_sys::WebGl2RenderingContext>().ok()?;
		let gl = glow::Context::from_webgl2_context(context.clone());
		let mut pixel = [0u8; 4];
		unsafe {
			let program = gl.create_program().ok()?;
			for (shader_type, source) in [(glow::VERTEX_SHADER, PROBE_VERTEX_SHADER), (glow::FRAGMENT_SHADER, PROBE_FRAGMENT_SHADER)] {
				let shader = gl.create_shader(shader_type).ok()?;
				gl.shader_source(shader, source);
				gl.compile_shader(shader);
				gl.attach_shader(program, shader);
			}
			gl.link_program(program);
			gl.use_program(Some(program));
			gl.bind_texture(glow::TEXTURE_2D, Some(gl.create_texture().ok()?));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, 2, 1, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 0, 255, 255, 255, 255])));
			for (parameter, value) in [
				(glow::TEXTURE_MIN_FILTER, glow::LINEAR),
				(glow::TEXTURE_MAG_FILTER, glow::LINEAR),
				(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE),
				(glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL),
			] {
				gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
			}
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
			gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
		}
		// 살피고 나면 컨텍스트를 바로 놓는다. (브라우저가 동시에 갖는 컨텍스트 수에 끝이 있다)
		if let Ok(Some(extension)) = context.get_extension("WEBGL_lose_context") {
			if let Some(lose_context) = js_sys::Reflect::get(&extension, &JsValue::from_str("loseContext")).ok().and_then(|value| value.dyn_into::<js_sys::Function>().ok()) {
				let _ = lose_context.call0(&extension);
			}
		}
		Some(pixel[0] > 32 && pixel[0] < 224)
	}

	//==============================================================================
	/// 곧은 알파 ImageBitmap 의 색이 뭉개질 수 있는 그림인지. (사파리에서 알파가 있을 수 있는 그림)
	/// - 원본은 1 화소 그림으로 한 번 살펴 가른다. 어느 길이든 화소는 파일 그대로라, 여기서는 사파리면 살피지 않고 그림 요소로 푼다.
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	///
	/// # 돌려줌
	/// 그림 요소로 풀어야 하면 true.
	//==============================================================================
	pub(crate) fn is_straight_bitmap_unreliable(bytes: &[u8]) -> bool {
		let is_safari = web_sys::window().is_some_and(|window| {
			let vendor = js_sys::Reflect::get(&window.navigator(), &JsValue::from_str("vendor")).ok().and_then(|value| value.as_string());
			vendor.as_deref() == Some("Apple Computer, Inc.")
		});
		is_safari && super::is_alpha_possible(bytes)
	}
}

//==============================================================================
/// 그림 파일에 알파가 있을 수 있는지. (앞 바이트만 본다, 모르는 꼴이면 있다고 본다, 원본 isAlphaPossible)
///
/// # 인자
/// - `bytes`: 그림 파일의 바이트.
///
/// # 돌려줌
/// 알파가 없다고 확실하면 false.
//==============================================================================
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn is_alpha_possible(bytes: &[u8]) -> bool {
	if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
		return false;
	}
	if bytes.len() >= 30 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
		return &bytes[12..16] != b"VP8 ";
	}
	if bytes.len() >= 33 && bytes.starts_with(b"\x89PNG\r") && &bytes[12..16] == b"IHDR" {
		if bytes[25] == 4 || bytes[25] == 6 {
			return true;
		}
		// 팔레트와 색 PNG 는 IDAT 앞에 tRNS 가 있으면 알파가 있다.
		let mut offset = 33;
		while offset + 8 <= bytes.len() {
			match &bytes[offset + 4..offset + 8] {
				b"IDAT" => {
					return false;
				}
				b"tRNS" => {
					return true;
				}
				_ => {
					offset += 12 + u32::from_be_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]) as usize;
				}
			}
		}
	}
	true
}

#[cfg(test)]
mod tests {
	use super::is_alpha_possible;

	//==============================================================================
	/// 알파가 있을 수 있는 그림 가르기. (원본 tests/core/browsergraphiclimitchrome.test.mjs 와 같은 경우)
	//==============================================================================
	#[test]
	fn alpha_possible_follows_file_header() {
		let png = |color_type: u8, chunk_name: &[u8; 4]| {
			let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08".to_vec();
			bytes.push(color_type);
			bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
			// 색 PNG 의 다른 조각 하나(gAMA, 4 바이트)를 지나 살필 조각.
			bytes.extend_from_slice(b"\x00\x00\x00\x04gAMA\x00\x00\xb1\x8f\x00\x00\x00\x00");
			bytes.extend_from_slice(&[0, 0, 0, 1]);
			bytes.extend_from_slice(chunk_name);
			bytes.extend_from_slice(&[0; 8]);
			bytes
		};
		let webp = |chunk_name: &[u8; 4]| {
			let mut bytes = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
			bytes.extend_from_slice(chunk_name);
			bytes.extend_from_slice(&[0; 20]);
			bytes
		};
		assert!(!is_alpha_possible(&[0xff, 0xd8, 0xff, 0xe0]));
		assert!(is_alpha_possible(&png(6, b"IDAT")));
		assert!(is_alpha_possible(&png(4, b"IDAT")));
		assert!(!is_alpha_possible(&png(2, b"IDAT")));
		assert!(!is_alpha_possible(&png(3, b"IDAT")));
		assert!(is_alpha_possible(&png(3, b"tRNS")));
		assert!(!is_alpha_possible(&webp(b"VP8 ")));
		assert!(is_alpha_possible(&webp(b"VP8L")));
		assert!(is_alpha_possible(&webp(b"VP8X")));
		assert!(is_alpha_possible(b"GIF89a"));
	}
}
