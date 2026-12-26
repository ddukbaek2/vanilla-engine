//==============================================================================
//! sRGB 형식의 판에 그린 색의 시험. (맥, 창 없는 진짜 GL 컨텍스트, GL 을 바로 부르는 길과 OpenGL 장치를 끼운 길)
//! - 셰이더가 낸 선형 값이 sRGB 로 바뀌어 담기고, 섞기는 선형에서 하는지. 실수 판에 그린 것을 기준으로 견준다.
//! - sRGB 판이 묶인 동안만 FRAMEBUFFER_SRGB 가 켜지는지. (창과 다른 판의 색이 바뀌면 안 된다)
//! - 실수 판에 그리지 못하는 기기의 길(프로브 찍기와 큐브맵 거르기의 SRGB8_ALPHA8)이 실수 판과 같은 빛을 담는지.
//==============================================================================
use super::drawcontexttests::{create_direct, create_installed};
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::glstatecache;
use crate::core::graphicsdevice::*;
use glow::HasContext;

/// 판의 한 변. (픽셀)
const SIZE: u32 = 8;
/// 판 전체.
const RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];
/// 가까운 텍셀, 가장자리 붙임.
const NEAREST_SAMPLER: SamplerDescriptor = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);

//==============================================================================
/// 선형 값을 sRGB 의 0 ~ 255 로.
//==============================================================================
fn encode(value: f64) -> f64 {
	let value = value.clamp(0.0, 1.0);
	255.0 * if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

//==============================================================================
/// 색 판 하나의 판.
//==============================================================================
fn create_target(gl: &GlContext, format: TextureFormat) -> (TextureHandle, RenderTargetHandle) {
	let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", format, [SIZE, SIZE], NEAREST_SAMPLER)).expect("텍스처");
	let target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
	(texture, target)
}

//==============================================================================
/// 판의 첫 화소를 바이트로.
//==============================================================================
fn read_byte_color(gl: &GlContext, target: RenderTargetHandle) -> [u8; 4] {
	let mut bytes = [0u8; (SIZE * SIZE * 4) as usize];
	gl.read_device_target(ReadSource::Target(Some(target)), 0, RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	assert!(bytes.chunks_exact(4).all(|pixel| pixel == &bytes[..4]), "판이 한 색이 아니다");
	[bytes[0], bytes[1], bytes[2], bytes[3]]
}

//==============================================================================
/// 판의 첫 화소를 실수로.
//==============================================================================
fn read_float_color(gl: &GlContext, target: RenderTargetHandle) -> [f32; 4] {
	let mut bytes = [0u8; (SIZE * SIZE * 16) as usize];
	gl.read_device_target(ReadSource::Target(Some(target)), 0, RECT, TextureFormat::Rgba32Float, &mut bytes).expect("읽기");
	std::array::from_fn(|channel| f32::from_ne_bytes(std::array::from_fn(|index| bytes[channel * 4 + index])))
}

//==============================================================================
/// 바이트의 색이 선형 색을 바꾼 것인지. (채널마다 1 까지 봐준다, 알파는 바꾸지 않는다)
//==============================================================================
fn assert_encoded(bytes: [u8; 4], color: [f32; 4], message: &str) {
	let expected: [f64; 4] = std::array::from_fn(|channel| if channel == 3 { color[3] as f64 * 255.0 } else { encode(color[channel] as f64) });
	assert!((0..4).all(|channel| (f64::from(bytes[channel]) - expected[channel]).abs() <= 1.0), "{}: {:?}, 기대 {:?}", message, bytes, expected);
}

/// 유니폼의 색을 그대로 내는 두 글. (정점 번호로 판을 덮는 삼각형 하나)
const COVER_VERTEX_SOURCE: &str = "#version 300 es\nvoid main() {\n\tgl_Position = vec4(float((gl_VertexID << 1) & 2) * 2.0 - 1.0, float(gl_VertexID & 2) * 2.0 - 1.0, 0.0, 1.0);\n}\n";
const COVER_FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nuniform vec4 color;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = color;\n}\n";

//==============================================================================
/// 판을 비우고 반투명한 색을 섞어 그리기.
//==============================================================================
fn paint(gl: &GlContext, program: ProgramHandle, vertex_input: VertexInputHandle, target: RenderTargetHandle) {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		gl.viewport(0, 0, SIZE as i32, SIZE as i32);
		gl.clear_color(0.05, 0.5, 0.9, 0.6);
		gl.clear(glow::COLOR_BUFFER_BIT);
		gl.use_program(Some(program));
		gl.bind_vertex_array(Some(vertex_input));
		gl.uniform_4_f32(gl.find_device_uniform(program, "color").as_ref(), 0.7, 0.2, 0.01, 0.25);
		gl.enable(glow::BLEND);
		gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		gl.disable(glow::BLEND);
	}
}

//==============================================================================
/// 비우기와 섞어 그리기가 선형에서 되고 sRGB 로 담긴다. 다른 판의 바이트는 그대로다. (두 길 모두)
//==============================================================================
#[test]
fn srgb_targets_encode_linear_colors() {
	for (route, gl) in [("바로", create_direct()), ("끼운", create_installed())] {
		let gl: &GlContext = &gl;
		let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: COVER_VERTEX_SOURCE, fragment_source: COVER_FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램");
		let vertex_input = gl.create_device_vertex_input(&VertexInputDescriptor::default()).expect("정점 묶음");
		let [(_, float_target), (_, srgb_target), (_, plain_target)] = [TextureFormat::Rgba32Float, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm].map(|format| create_target(gl, format));
		// 한 판에서 다른 판으로 오가도 판마다 제 약속대로다.
		for step in 0..2 {
			for target in [float_target, plain_target, srgb_target] {
				paint(gl, program, vertex_input, target);
			}
			let color = read_float_color(gl, float_target);
			assert_encoded(read_byte_color(gl, srgb_target), color, &format!("{} 길의 {} 번째 sRGB 판", route, step));
			let plain = read_byte_color(gl, plain_target);
			assert!((0..4).all(|channel| (plain[channel] as f32 - color[channel] * 255.0).abs() <= 1.0), "{} 길의 8 비트 판: {:?}, {:?}", route, plain, color);
		}
	}
}

//==============================================================================
/// FRAMEBUFFER_SRGB 는 장치가 지은 sRGB 판이 그리기에 묶인 동안만 켜져 있다.
//==============================================================================
#[test]
fn srgb_write_is_enabled_only_for_srgb_targets() {
	let gl = create_direct();
	let raw = glstatecache::tests::load_current_opengl();
	let is_enabled = || unsafe { raw.is_enabled(glow::FRAMEBUFFER_SRGB) };
	let (_, plain_target) = create_target(&gl, TextureFormat::Rgba8Unorm);
	assert!(!is_enabled());
	// 짓는 것도 판을 묶은 채 둔다.
	let (_, srgb_target) = create_target(&gl, TextureFormat::Rgba8UnormSrgb);
	assert!(is_enabled(), "지으며 묶은 sRGB 판");
	unsafe {
		for (target, framebuffer, expected) in [(glow::FRAMEBUFFER, Some(plain_target), false), (glow::DRAW_FRAMEBUFFER, Some(srgb_target), true), (glow::READ_FRAMEBUFFER, Some(plain_target), true), (glow::FRAMEBUFFER, None, false), (glow::READ_FRAMEBUFFER, Some(srgb_target), false), (glow::FRAMEBUFFER, Some(srgb_target), true)] {
			gl.bind_framebuffer(target, framebuffer);
			assert_eq!(is_enabled(), expected, "0x{:X} 에 {:?}", target, framebuffer);
		}
	}
	// 붙은 것을 바꾸면 따라 바뀐다. (큐브맵 거르기가 이렇게 쓴다)
	let shared_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[None], depth_stencil: None, resolve_source: None }).expect("판");
	let [srgb_texture, float_texture] = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba16Float].map(|format| gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Cube, ..TextureDescriptor::new_target_plane("시험", format, [SIZE, SIZE], NEAREST_SAMPLER) }).expect("큐브"));
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(shared_target));
	}
	assert!(!is_enabled());
	for (view, expected) in [(Some(srgb_texture), true), (Some(float_texture), false), (Some(srgb_texture), true), (None, false), (Some(srgb_texture), true)] {
		gl.set_device_render_target_view(shared_target, 0, view.map(|texture| TextureView { texture, level: 0, layer: 3 }).as_ref());
		assert_eq!(is_enabled(), expected, "{:?}", view);
	}
	// 묶인 판을 지우면 창으로 돌아간다.
	gl.delete_device_render_target(shared_target);
	assert!(!is_enabled(), "묶인 채 지운 판");
	gl.delete_device_render_target(srgb_target);
	let (_, last_target) = create_target(&gl, TextureFormat::Rgba8UnormSrgb);
	assert!(is_enabled());
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
	}
	gl.delete_device_render_target(last_target);
	assert!(!is_enabled());

	// 게임이 스스로 켜 둔 것은 그대로 둔다.
	unsafe {
		gl.enable(glow::FRAMEBUFFER_SRGB);
		create_target(&gl, TextureFormat::Rgba8UnormSrgb);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(plain_target));
		assert!(is_enabled(), "게임이 켠 것");
	}
}

//==============================================================================
/// 옮기기와 읽기는 어느 판이 묶여 있든 sRGB 의 바이트 그대로고, 밉맵은 선형에서 평균한다.
//==============================================================================
#[test]
fn srgb_copies_and_mipmaps_keep_the_promise() {
	for (route, gl) in [("바로", create_direct()), ("끼운", create_installed())] {
		let gl: &GlContext = &gl;
		let [(_, first_target), (_, second_target), (_, plain_target), (copied_texture, copied_target)] = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb].map(|format| create_target(gl, format));
		let clear = |target: RenderTargetHandle, color: [f32; 4]| unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			gl.clear_color(color[0], color[1], color[2], color[3]);
			gl.clear(glow::COLOR_BUFFER_BIT);
		};
		let color = [0.02, 0.3, 0.75, 0.4];
		clear(first_target, color);
		let bytes = read_byte_color(gl, first_target);
		assert_encoded(bytes, color, route);

		// 묶인 판이 sRGB 든 아니든 옮긴 바이트가 같다.
		for bound_target in [first_target, plain_target] {
			clear(second_target, [0.0; 4]);
			clear(copied_target, [0.0; 4]);
			gl.blit_device_target(&BlitDescriptor::new_color(Some(first_target), RECT, Some(second_target), RECT));
			assert_eq!(read_byte_color(gl, second_target), bytes, "{} 길의 sRGB 판끼리", route);
			unsafe {
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(bound_target));
			}
			gl.copy_device_target_to_texture(ReadSource::Target(Some(first_target)), [0, 0], copied_texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [SIZE, SIZE] });
			unsafe {
				gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(bound_target));
			}
			assert_eq!(read_byte_color(gl, copied_target), bytes, "{} 길의 텍스처로 옮기기", route);
		}

		// 밉맵. (검정과 하양이 반씩인 0 단계)
		let checker: Vec<u8> = (0..16).flat_map(|index| [if (index % 4 + index / 4) % 2 == 0 { 0 } else { 255 }; 4]).collect();
		let mipmapped_texture = gl
			.create_device_texture(&TextureDescriptor {
				level_count: 3,
				usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: true },
				initial_data: Some(TextureData { format: TextureFormat::Rgba8UnormSrgb, image_list: &[&checker] }),
				..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8UnormSrgb, [4, 4], NEAREST_SAMPLER)
			})
			.expect("텍스처");
		for bound_target in [first_target, plain_target] {
			unsafe {
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(bound_target));
			}
			gl.generate_device_texture_mipmap(mipmapped_texture);
			let level_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::Texture(TextureView { texture: mipmapped_texture, level: 2, layer: 0 }))], depth_stencil: None, resolve_source: None }).expect("판");
			let mut texel = [0u8; 4];
			gl.read_device_target(ReadSource::Target(Some(level_target)), 0, [0, 0, 1, 1], TextureFormat::Rgba8Unorm, &mut texel).expect("읽기");
			assert_encoded(texel, [0.5; 4], &format!("{} 길의 밉맵", route));
			gl.delete_device_render_target(level_target);
		}
	}
}

//==============================================================================
/// 실수 판에 그리지 못하는 기기의 길: 프로브가 찍은 면과 큐브에 그린 하늘이 실수 판에 담은 것과 같은 밝기다. (1 을 넘는 빛은 잘린다)
//==============================================================================
#[test]
fn fallback_probe_targets_match_float_targets() {
	use crate::graphics3d::cubemapfilter::{CubeFaceTarget, CubeMapFilter};
	use crate::graphics3d::probecapture::{ProbeCaptureTarget, ProbeCaptureView};
	use crate::graphics3d::proceduralsky::PROCEDURAL_SKY_VECTOR_COUNT;
	use crate::graphics3d::toon::toonrenderer::ToonRenderer;
	for (route, gl) in [("바로", create_direct()), ("끼운", create_installed())] {
		let gl: &GlContext = &gl;
		let mut renderer = ToonRenderer::new(gl).expect("렌더러");
		let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: COVER_VERTEX_SOURCE, fragment_source: COVER_FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램");
		let vertex_input = gl.create_device_vertex_input(&VertexInputDescriptor::default()).expect("정점 묶음");
		let [float_faces, srgb_faces] = [true, false].map(|is_float| {
			let capture_target = ProbeCaptureTarget::new(gl, SIZE as i32, false, is_float).expect("찍을 판");
			capture_target.begin_pass(gl);
			for face in 0..6 {
				capture_target.draw_face(gl, &mut renderer, &ProbeCaptureView::new([0.0; 3], face, SIZE as i32, 0.1, 10.0, false), &mut |_, _| unsafe {
					// 면마다 다른 밝기로 덮는다.
					let value = 0.06 + 0.17 * face as f32;
					gl.use_program(Some(program));
					gl.bind_vertex_array(Some(vertex_input));
					gl.uniform_4_f32(gl.find_device_uniform(program, "color").as_ref(), value, value * 0.5, 1.0 - value, 1.0);
					gl.disable(glow::DEPTH_TEST);
					gl.disable(glow::CULL_FACE);
					gl.draw_arrays(glow::TRIANGLES, 0, 3);
				});
			}
			let face_list = capture_target.read_faces(gl);
			capture_target.end_pass(gl);
			capture_target.destroy(gl);
			face_list
		});
		compare_faces(&format!("{} 길의 프로브", route), &float_faces, &srgb_faces);

		// 큐브의 면. (하늘을 그리고 다시 읽는다)
		let filter = CubeMapFilter::new(gl).expect("거르개");
		let mut sky_vectors = [0.0; PROCEDURAL_SKY_VECTOR_COUNT * 4];
		sky_vectors.iter_mut().enumerate().for_each(|(index, value)| *value = 0.05 + 0.03 * (index % 11) as f32);
		let [float_faces, srgb_faces] = [true, false].map(|is_float| {
			let texture = CubeMapFilter::create_cube_texture(gl, SIZE as i32, 1, is_float).expect("큐브");
			filter.begin_pass(gl);
			for face in 0..6 {
				filter.draw_sky(gl, &sky_vectors, &CubeFaceTarget { texture, size: SIZE as i32, level: 0, face }).expect("하늘");
			}
			let face_list = filter.read_faces(gl, texture, SIZE as i32, 0, is_float);
			filter.end_pass(gl);
			gl.delete_device_texture(texture);
			face_list
		});
		filter.destroy(gl);
		compare_faces(&format!("{} 길의 하늘", route), &float_faces, &srgb_faces);
	}
}

//==============================================================================
/// 실수 판과 sRGB 판에서 읽은 면(선형 값)을 sRGB 의 0 ~ 255 로 견주기. (채널마다 1 까지)
//==============================================================================
fn compare_faces(name: &str, float_faces: &[Vec<f32>], srgb_faces: &[Vec<f32>]) {
	let mut largest = (0.0, String::new());
	for (face, (float_face, srgb_face)) in float_faces.iter().zip(srgb_faces).enumerate() {
		assert!(float_face.iter().any(|value| *value > 0.05 && *value < 0.95), "{}: 견줄 빛이 없다", name);
		for (index, (float_value, srgb_value)) in float_face.iter().zip(srgb_face).enumerate().filter(|(index, _)| index % 4 != 3) {
			let difference = (encode(*float_value as f64) - encode(*srgb_value as f64)).abs();
			if difference > largest.0 {
				largest = (difference, format!("면 {} 의 {} 번째: 실수 판 {}, sRGB 판 {}", face, index, float_value, srgb_value));
			}
		}
	}
	assert!(largest.0 <= 1.01, "{}: {} 만큼 다르다. {}", name, largest.0, largest.1);
}
