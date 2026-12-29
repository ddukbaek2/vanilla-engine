//==============================================================================
//! 그래픽 장치의 표면과 렌더 판 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수로 부른다)
//! - 색 판 여럿, 깊이만 있는 판, 깊이와 스텐실, 멀티샘플 표면을 짓고 비운 값이 붙인 것에 들어가는지 본다.
//! - 큐브의 면과 밉 단계, 배열의 층을 바꿔 붙이며 그린 자리만 바뀌는지, 묶인 판을 다시 묶지 않는지 본다.
//! - 판의 꼴은 장치의 기억이 GL 에 물은 답과 같은지, 게임이 GL 로 지은 판과 바꿔 붙인 판도 맞는지 본다.
//! - 부를 때마다 상태 캐시의 기억을 진짜 GL 과 견준다. (glstatecache 의 검사 모드)
//==============================================================================
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::{GlFramebuffer, GlTexture};
use crate::core::graphicsdevice::*;
use glow::HasContext;
use std::rc::Rc;

/// 가까운 텍셀, 가장자리 붙임.
const NEAREST_SAMPLER: SamplerDescriptor = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);

//==============================================================================
/// 상태 캐시를 걸고 검사 모드를 켠 컨텍스트.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	glstatecache::attach(&gl);
	glstatecache::set_check_enabled(true);
	unsafe {
		gl.active_texture(glow::TEXTURE1);
	}
	gl
}

//==============================================================================
/// 상태 캐시의 기억이 진짜 GL 과 같고 GL 오류가 없는지 보기.
//==============================================================================
fn check_state(gl: &GlContext, name: &str) {
	glstatecache::check_before_draw(gl, name);
	assert_eq!(glstatecache::get_check_count().0, 0, "{}: 상태 캐시가 어긋났다", name);
	assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR, "{}: GL 오류", name);
}

//==============================================================================
/// 판에 붙일 2D 텍스처.
//==============================================================================
fn create_plane(gl: &GlContext, format: TextureFormat, size: [u32; 2]) -> GlTexture {
	gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", format, size, NEAREST_SAMPLER)).expect("텍스처")
}

//==============================================================================
/// 표면.
//==============================================================================
fn create_surface(gl: &GlContext, format: TextureFormat, sample_count: u32) -> SurfaceHandle {
	gl.create_device_surface(&SurfaceDescriptor { label: "시험", format, size: [4, 4], sample_count }).expect("표면")
}

//==============================================================================
/// 판 짓기.
//==============================================================================
fn create_target(gl: &GlContext, colors: &[Option<RenderTargetAttachment>], depth_stencil: Option<RenderTargetAttachment>) -> GlFramebuffer {
	gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors, depth_stencil, resolve_source: None }).expect("판")
}

//==============================================================================
/// 색 판 하나를 비우기.
//==============================================================================
fn clear_color(gl: &GlContext, framebuffer: GlFramebuffer, attachment_index: u32, color: [f32; 4]) {
	unsafe {
		gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
		gl.clear_buffer_f32_slice(glow::COLOR, attachment_index, &color);
	}
}

//==============================================================================
/// 텍스처 한 장의 첫 텍셀. (RGBA8)
//==============================================================================
fn read_first_texel(gl: &GlContext, bind_target: u32, texture: GlTexture, image_target: u32, level: u32, texel_count: usize) -> [u8; 4] {
	let mut bytes = vec![0u8; texel_count * 4];
	unsafe {
		gl.bind_texture(bind_target, Some(texture));
		gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
		gl.read_opengl("raw").get_tex_image(image_target, level as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
	}
	[bytes[0], bytes[1], bytes[2], bytes[3]]
}

//==============================================================================
/// 형식의 목록을 색 판의 꼴로.
//==============================================================================
fn build_colors(format_list: &[TextureFormat]) -> [Option<TextureFormat>; MAXIMUM_COLOR_ATTACHMENT_COUNT] {
	std::array::from_fn(|index| format_list.get(index).copied())
}

//==============================================================================
/// 색 판 여럿과 깊이 스텐실 텍스처. (비운 색이 저마다의 텍스처에 들어가고, 색 판이 하나면 그릴 색 버퍼 목록을 건드리지 않는다)
//==============================================================================
#[test]
fn several_colors_are_attached_in_order() {
	let gl = create_context();
	let format_list = [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba8UnormSrgb];
	let texture_list = format_list.map(|format| create_plane(&gl, format, [4, 4]));
	let depth_texture = create_plane(&gl, TextureFormat::Depth24Stencil8, [4, 4]);
	let color_list = texture_list.map(|texture| Some(RenderTargetAttachment::new_plane(texture)));
	let framebuffer = create_target(&gl, &color_list, Some(RenderTargetAttachment::new_plane(depth_texture)));
	check_state(&gl, "지은 뒤");
	assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
	check_state(&gl, "살핀 뒤");
	for (attachment_index, color) in [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]].into_iter().enumerate() {
		clear_color(&gl, framebuffer, attachment_index as u32, color);
	}
	unsafe {
		gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.5, 7);
	}
	assert_eq!(texture_list.map(|texture| read_first_texel(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, 16)), [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
	let mut depth_bytes = [0u8; 16 * 4];
	unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(depth_texture));
		gl.read_opengl("raw").get_tex_image(glow::TEXTURE_2D, 0, glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8, glow::PixelPackData::Slice(Some(&mut depth_bytes)));
	}
	let depth_stencil = u32::from_ne_bytes([depth_bytes[0], depth_bytes[1], depth_bytes[2], depth_bytes[3]]);
	assert_eq!(depth_stencil & 0xFF, 7, "스텐실도 붙는다");
	assert!(((depth_stencil >> 8) as f64 / 0xFFFFFF as f64 - 0.5).abs() < 0.001);
	assert_eq!(gl.read_device_target_signature(Some(framebuffer)), TargetSignature { colors: build_colors(&format_list), depth_stencil: Some(TextureFormat::Depth24Stencil8), sample_count: 1 });

	// 색 판 하나는 GL 의 처음 값(COLOR_ATTACHMENT0)대로 그린다.
	let single = create_target(&gl, &color_list[1..2], None);
	clear_color(&gl, single, 0, [1.0, 1.0, 0.0, 1.0]);
	assert_eq!(read_first_texel(&gl, glow::TEXTURE_2D, texture_list[1], glow::TEXTURE_2D, 0, 16), [255, 255, 0, 255]);
	check_state(&gl, "색 판 하나");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 깊이만 있는 판은 색 버퍼를 끄고 온전하다. 스텐실이 없는 깊이는 DEPTH_ATTACHMENT, 있는 것은 DEPTH_STENCIL_ATTACHMENT 에 붙는다.
//==============================================================================
#[test]
fn depth_only_targets_are_complete() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	for format in [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8] {
		for is_surface in [false, true] {
			let name = format!("{:?} 표면 {}", format, is_surface);
			let attachment = if is_surface { RenderTargetAttachment::Surface(create_surface(&gl, format, 1)) } else { RenderTargetAttachment::new_plane(create_plane(&gl, format, [4, 4])) };
			let framebuffer = create_target(&gl, &[], Some(attachment));
			check_state(&gl, &name);
			assert_eq!(gl.check_device_render_target(framebuffer), Ok(()), "{}", name);
			let read_object_type = |attachment_point: u32| unsafe { raw.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, attachment_point, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) as u32 };
			let object_type = if is_surface { glow::RENDERBUFFER } else { glow::TEXTURE };
			assert_eq!([glow::DEPTH_ATTACHMENT, glow::STENCIL_ATTACHMENT, glow::COLOR_ATTACHMENT0].map(read_object_type), [object_type, if format.has_stencil() { object_type } else { glow::NONE }, glow::NONE], "{}", name);
			assert_eq!(unsafe { [raw.get_parameter_i32(glow::DRAW_BUFFER0), raw.get_parameter_i32(glow::READ_BUFFER)] }, [glow::NONE as i32; 2], "{}", name);
			assert_eq!(gl.read_device_target_signature(Some(framebuffer)), TargetSignature { depth_stencil: Some(format), ..TargetSignature::EMPTY }, "{}", name);
			unsafe {
				gl.clear_buffer_f32_slice(glow::DEPTH, 0, &[0.25]);
			}
			check_state(&gl, &name);
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 큐브의 면과 밉 단계, 배열의 층을 바꿔 붙이면 그 자리에만 그려진다. 비워 둔 판에 처음 붙여도 되고 떼도 된다.
//==============================================================================
#[test]
fn views_move_between_faces_levels_and_layers() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let create_layered = |shape: TextureShape| gl.create_device_texture(&TextureDescriptor { shape, level_count: 3, usage: TextureUsage { is_mipmap_generated: shape == TextureShape::Cube, ..TextureDescriptor::new_target_plane("", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER).usage }, ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
	let cube = create_layered(TextureShape::Cube);
	let array = create_layered(TextureShape::Array(3));
	let framebuffer = create_target(&gl, &[None], None);
	check_state(&gl, "비운 판");
	assert_eq!(gl.read_device_target_signature(Some(framebuffer)), TargetSignature::EMPTY);

	// 밉맵을 짓는 텍스처라도 판에 붙이면 아래 단계의 자리까지 잡는다.
	let read_color = |face: u32, level: u32| [40 * (face as u8 + 1), 80 * (level as u8 + 1), 0, 255];
	for level in 0..3 {
		for face in 0..6 {
			gl.set_device_render_target_view(framebuffer, 0, Some(&TextureView { texture: cube, level, layer: face }));
			assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
			clear_color(&gl, framebuffer, 0, read_color(face, level).map(|value| value as f32 / 255.0));
		}
	}
	check_state(&gl, "큐브");
	for level in 0..3 {
		for face in 0..6 {
			assert_eq!(read_first_texel(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_POSITIVE_X + face, level, 16 >> (level * 2)), read_color(face, level), "면 {} 단계 {}", face, level);
		}
	}
	for layer in 0..3 {
		gl.set_device_render_target_view(framebuffer, 0, Some(&TextureView { texture: array, level: 1, layer }));
		assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
		clear_color(&gl, framebuffer, 0, read_color(layer, 1).map(|value| value as f32 / 255.0));
	}
	let mut bytes = vec![0u8; 2 * 2 * 3 * 4];
	unsafe {
		gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(array));
		raw.get_tex_image(glow::TEXTURE_2D_ARRAY, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
	}
	assert_eq!([0, 1, 2].map(|layer| bytes[layer * 16..layer * 16 + 4].to_vec()), [0, 1, 2].map(|layer| read_color(layer, 1).to_vec()));
	assert_eq!(gl.read_device_target_signature(Some(framebuffer)).colors, build_colors(&[TextureFormat::Rgba8Unorm]));

	// 떼면 붙은 것이 없다. (지운 텍스처를 판이 붙들지 않게)
	gl.set_device_render_target_view(framebuffer, 0, None);
	assert_eq!(unsafe { raw.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) } as u32, glow::NONE);
	assert_eq!(gl.read_device_target_signature(Some(framebuffer)), TargetSignature::EMPTY);
	check_state(&gl, "뗀 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 멀티샘플 표면에 그려 텍스처의 판으로 푼다. 실제 표본 수는 GL 이 지은 수이고 처음에 한 번만 묻는다.
//==============================================================================
#[test]
fn multisample_surfaces_resolve_into_textures() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let sample_count_list = gl.read_format_support(TextureFormat::Rgba16Float).sample_counts;
	assert!(sample_count_list.contains(&4), "{:?}", sample_count_list);
	for sample_count in [2, 4] {
		let color_surface = create_surface(&gl, TextureFormat::Rgba16Float, sample_count);
		let depth_surface = create_surface(&gl, TextureFormat::Depth24, sample_count);
		let multisample = create_target(&gl, &[Some(RenderTargetAttachment::Surface(color_surface))], Some(RenderTargetAttachment::Surface(depth_surface)));
		assert_eq!(gl.check_device_render_target(multisample), Ok(()));
		check_state(&gl, "멀티샘플 판");
		let built_sample_count = unsafe { gl.get_parameter_i32(glow::SAMPLES) } as u32;
		assert!(built_sample_count >= sample_count);
		assert_eq!([gl.read_device_surface_sample_count(color_surface), gl.read_device_surface_sample_count(depth_surface)], [built_sample_count; 2]);
		assert_eq!(gl.read_device_target_signature(Some(multisample)), TargetSignature { colors: build_colors(&[TextureFormat::Rgba16Float]), depth_stencil: Some(TextureFormat::Depth24), sample_count: built_sample_count as u8 });
		assert_eq!(gl.read_current_sample_count(Some(multisample)) as u32, built_sample_count);

		let texture = create_plane(&gl, TextureFormat::Rgba16Float, [4, 4]);
		let resolved = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(texture))], None);
		clear_color(&gl, multisample, 0, [1.0, 0.0, 1.0, 1.0]);
		unsafe {
			gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(multisample));
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(resolved));
			gl.blit_framebuffer(0, 0, 4, 4, 0, 0, 4, 4, glow::COLOR_BUFFER_BIT, glow::NEAREST);
		}
		assert_eq!(read_first_texel(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, 16), [255, 0, 255, 255]);
		check_state(&gl, "푼 뒤");
	}
	// 멀티샘플이 아닌 표면은 묻지 않고 1 이다. 표면을 지은 뒤 RENDERBUFFER 의 묶음은 비어 있다.
	let surface = create_surface(&gl, TextureFormat::Rgba8Unorm, 1);
	assert_eq!(gl.read_device_surface_sample_count(surface), 1);
	assert_eq!(unsafe { raw.get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING) }, None);
	gl.delete_device_surface(surface);
	assert!(!unsafe { raw.is_renderbuffer(surface) });
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 표본 수가 다른 표면을 섞은 판은 기기가 받지 않는다고 답한다. (패닉하지 않고 까닭을 준다, 물러서기는 부르는 쪽이 한다)
//==============================================================================
#[test]
fn mismatched_samples_are_reported_as_incomplete() {
	let gl = create_context();
	let color_surface = create_surface(&gl, TextureFormat::Rgba8Unorm, 4);
	let depth_surface = create_surface(&gl, TextureFormat::Depth24, 1);
	let framebuffer = create_target(&gl, &[Some(RenderTargetAttachment::Surface(color_surface))], Some(RenderTargetAttachment::Surface(depth_surface)));
	assert_eq!(gl.check_device_render_target(framebuffer), Err(format!("framebuffer status 0x{:X}", glow::FRAMEBUFFER_INCOMPLETE_MULTISAMPLE)));
	check_state(&gl, "받지 않는 짝");
	gl.delete_device_render_target(framebuffer);
	check_state(&gl, "지운 뒤");
	assert_eq!(crate::core::graphic::read_framebuffer_binding(&gl), None);
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 장치가 기억한 판의 꼴은 GL 에 물은 답과 같다. (그릴 수 있는 형식 모두, 텍스처와 표면)
//==============================================================================
#[test]
fn remembered_signatures_match_gl() {
	let gl = create_context();
	let color_format_list = [TextureFormat::R8Unorm, TextureFormat::R8Uint, TextureFormat::Rg16Uint, TextureFormat::Rgba16Uint, TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba16Float, TextureFormat::Rgba32Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgb16Float];
	for (format_index, format) in color_format_list.into_iter().enumerate() {
		let depth_format = [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8][format_index % 3];
		for is_surface in [false, true] {
			let create = |format: TextureFormat| if is_surface { RenderTargetAttachment::Surface(create_surface(&gl, format, 1)) } else { RenderTargetAttachment::new_plane(create_plane(&gl, format, [4, 4])) };
			let framebuffer = create_target(&gl, &[Some(create(format)), Some(create(TextureFormat::Rgba8Unorm))], Some(create(depth_format)));
			let name = format!("{:?} {:?} 표면 {}", format, depth_format, is_surface);
			if gl.check_device_render_target(framebuffer).is_err() {
				// 맥의 GL 은 세 채널 판에 그리지 못하는 것이 있다.
				println!("그리지 못함 {}", name);
				continue;
			}
			let signature = gl.read_device_target_signature(Some(framebuffer));
			assert_eq!(signature, TargetSignature { colors: build_colors(&[format, TextureFormat::Rgba8Unorm]), depth_stencil: Some(depth_format), sample_count: 1 }, "{}", name);
			unsafe {
				gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			}
			let device = gl.read_opengl_device("시험");
			device.forget_target_signature(Some(framebuffer));
			assert_eq!(device.find_target_signature(framebuffer), None);
			assert_eq!(gl.read_device_target_signature(Some(framebuffer)), signature, "{} 물은 답", name);
			// 물은 뒤 그리기 묶음이 그대로다.
			check_state(&gl, &name);
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 게임이 GL 로 지은 판과, 엔진의 판에 GL 로 다른 것을 붙인 판의 꼴은 GL 에 물어 답한다.
//==============================================================================
#[test]
fn outside_targets_are_asked_from_gl() {
	let gl = create_context();
	let engine_texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
	let engine_target = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(engine_texture))], None);
	unsafe {
		let texture = gl.create_texture().expect("텍스처");
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, 4, 4, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
		let renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, 4, 4);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().expect("판");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
		let expected = TargetSignature { colors: build_colors(&[TextureFormat::Rgba16Float]), depth_stencil: Some(TextureFormat::Depth24Stencil8), sample_count: 1 };
		assert_eq!(gl.read_device_target_signature(Some(framebuffer)), expected);
		assert_eq!((gl.read_current_color_format(Some(framebuffer)), gl.read_current_sample_count(Some(framebuffer))), (TextureFormat::Rgba16Float, 1));
		check_state(&gl, "게임의 판");

		// 게임의 텍스처를 장치의 판에 붙여도 그려지고, 꼴은 GL 에 묻는다.
		let mixed = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(texture))], Some(RenderTargetAttachment::Surface(create_surface(&gl, TextureFormat::Depth24Stencil8, 1))));
		assert_eq!(gl.check_device_render_target(mixed), Ok(()));
		assert_eq!(gl.read_device_target_signature(Some(mixed)), expected);

		// 엔진의 판에 게임이 GL 로 다른 텍스처를 붙이면 앞의 기억을 쓰지 않는다. 상태 캐시가 묶인 판을 모를 때도 같다.
		for is_known in [true, false] {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(engine_target));
			gl.set_device_render_target_view(engine_target, 0, Some(&TextureView { texture: engine_texture, level: 0, layer: 0 }));
			if !is_known {
				glstatecache::reset(&gl);
			}
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
			assert_eq!(gl.read_current_color_format(Some(engine_target)), TextureFormat::Rgba16Float, "묶인 판을 앎 {}", is_known);
			assert_eq!(gl.read_device_target_signature(Some(engine_target)).colors, build_colors(&[TextureFormat::Rgba16Float]));
			check_state(&gl, "바꿔 붙인 판");
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 짓기와 바꿔 붙이기는 READ_FRAMEBUFFER 를 건드리지 않고, 색이 없는 판만 둘 다 묶는다. 이미 묶인 판은 다시 묶지 않는다.
//==============================================================================
#[test]
fn building_keeps_the_read_binding() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
	let first = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(texture))], None);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(first));
	}
	let read_bindings = || unsafe { [raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING)] };
	let second = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(texture))], None);
	assert_eq!(read_bindings(), [Some(second), Some(first)]);
	assert!(glstatecache::is_draw_framebuffer_bound(&gl, second) && !glstatecache::is_draw_framebuffer_bound(&gl, first));
	check_state(&gl, "지은 뒤");
	let empty = create_target(&gl, &[None], None);
	assert_eq!(read_bindings(), [Some(second), Some(first)], "붙일 것이 없으면 묶지 않는다");
	gl.set_device_render_target_view(empty, 0, Some(&TextureView { texture, level: 0, layer: 0 }));
	assert_eq!(read_bindings(), [Some(empty), Some(first)]);
	check_state(&gl, "바꿔 붙인 뒤");
	// 상태 캐시를 거치지 않고 다른 판을 묶어 두면, 묶인 것으로 아는 판에는 다시 묶지 않아 그 판에 붙는다.
	unsafe {
		raw.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(second));
		gl.set_device_render_target_view(empty, 0, None);
		assert_eq!(read_bindings()[0], Some(second));
		assert_eq!(raw.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) as u32, glow::NONE);
		raw.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(empty));
	}
	let depth_only = create_target(&gl, &[], Some(RenderTargetAttachment::Surface(create_surface(&gl, TextureFormat::Depth16, 1))));
	assert_eq!(read_bindings(), [Some(depth_only); 2]);
	check_state(&gl, "깊이만 있는 판");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 지운 뒤 다시 지으면 이름을 다시 받아도 앞의 꼴이 남지 않는다. (게임이 GL 로 지운 엔진의 판도)
//==============================================================================
#[test]
fn deleted_targets_leave_no_memory() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	for is_deleted_by_game in [false, true] {
		let mut name_list = Vec::new();
		for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba8Unorm] {
			let surface = create_surface(&gl, format, 1);
			let framebuffer = create_target(&gl, &[Some(RenderTargetAttachment::Surface(surface))], None);
			assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
			assert_eq!(gl.read_device_target_signature(Some(framebuffer)).colors, build_colors(&[format]));
			name_list.push((framebuffer, surface));
			if is_deleted_by_game {
				unsafe {
					gl.delete_framebuffer(framebuffer);
					gl.delete_renderbuffer(surface);
				}
			}
			else {
				gl.delete_device_render_target(framebuffer);
				gl.delete_device_surface(surface);
			}
			check_state(&gl, "지운 뒤");
			let device = gl.read_opengl_device("시험");
			assert_eq!(device.find_target_signature(framebuffer), None);
			assert!(!unsafe { raw.is_framebuffer(framebuffer) || raw.is_renderbuffer(surface) });
			assert_eq!(crate::core::graphic::read_framebuffer_binding(&gl), None, "묶여 있던 자리는 기본 프레임버퍼다");
		}
		println!("다시 받은 이름 {:?}", name_list);
	}
	// 지운 이름을 게임이 다시 받아도 앞의 꼴로 답하지 않는다.
	unsafe {
		let framebuffer = gl.create_framebuffer().expect("판");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		assert_eq!(gl.read_device_target_signature(Some(framebuffer)).colors, build_colors(&[]));
	}
	check_state(&gl, "다시 받은 이름");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 맞지 않는 설명은 까닭을 담은 오류로 끝나고 GL 의 객체를 남기지 않는다.
//==============================================================================
#[test]
fn impossible_targets_end_with_clear_errors() {
	let gl = create_context();
	let color = Some(RenderTargetAttachment::new_plane(create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4])));
	let depth = Some(RenderTargetAttachment::Surface(create_surface(&gl, TextureFormat::Depth24, 1)));
	let create = |colors: &[Option<RenderTargetAttachment>], depth_stencil: Option<RenderTargetAttachment>| gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors, depth_stencil, resolve_source: None }).expect_err("지을 수 없다");
	assert_eq!(create(&[], None), "GraphicsDevice::create_render_target: '시험' 에 붙일 것이 없습니다.");
	assert_eq!(create(&[depth], None), "GraphicsDevice::create_render_target: '시험' 의 색 자리에 Depth24 을 붙일 수 없습니다.");
	assert_eq!(create(&[color], color), "GraphicsDevice::create_render_target: '시험' 의 깊이 자리에 Rgba8Unorm 을 붙일 수 없습니다.");
	let format = TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, ColorSpace::Gamma);
	assert!(gl.create_device_surface(&SurfaceDescriptor { label: "시험", format, size: [4, 4], sample_count: 1 }).is_err_and(|error| error.contains("표면으로 짓지 못합니다")));
	check_state(&gl, "오류 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 색 판이 여덟인 판까지 꼴을 기억한다. (렌더 타겟의 옵션이 넷보다 많은 색 판도 받는다)
//==============================================================================
#[test]
fn eight_colors_are_remembered() {
	let gl = create_context();
	assert!(gl.get_limits().maximum_color_attachments as usize >= MAXIMUM_COLOR_ATTACHMENT_COUNT);
	let texture_list: [GlTexture; MAXIMUM_COLOR_ATTACHMENT_COUNT] = std::array::from_fn(|_| create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]));
	let framebuffer = create_target(&gl, &texture_list.map(|texture| Some(RenderTargetAttachment::new_plane(texture))), None);
	assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
	assert_eq!(gl.read_device_target_signature(Some(framebuffer)).colors, [Some(TextureFormat::Rgba8Unorm); MAXIMUM_COLOR_ATTACHMENT_COUNT]);
	clear_color(&gl, framebuffer, 7, [0.0, 1.0, 1.0, 1.0]);
	assert_eq!(read_first_texel(&gl, glow::TEXTURE_2D, texture_list[7], glow::TEXTURE_2D, 0, 16), [0, 255, 255, 255]);
	check_state(&gl, "색 판 여덟");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// GPU 메모리 셈이 표면을 표본 수까지 세고, 지우면 뺀다. 크기 0 은 0 바이트다.
//==============================================================================
#[test]
fn memory_tracker_counts_surfaces() {
	let gl = create_context();
	crate::core::gpumemorytracker::enable();
	let read_bytes = || crate::core::gpumemorytracker::read_usage(0).total_bytes;
	let base_bytes = read_bytes();
	let color_surface = create_surface(&gl, TextureFormat::Rgba16Float, 4);
	assert_eq!(read_bytes() - base_bytes, 4 * 4 * 8 * 4);
	let depth_surface = create_surface(&gl, TextureFormat::Depth24Stencil8, 1);
	assert_eq!(read_bytes() - base_bytes, 4 * 4 * 8 * 4 + 4 * 4 * 4);
	gl.delete_device_surface(color_surface);
	unsafe {
		gl.delete_renderbuffer(depth_surface);
	}
	assert_eq!(read_bytes(), base_bytes);
	let empty_surface = gl.create_device_surface(&SurfaceDescriptor { label: "시험", format: TextureFormat::Rgba8Unorm, size: [0, 4], sample_count: 1 }).expect("크기 0");
	let empty_texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [0, 4]);
	assert_eq!(read_bytes(), base_bytes);
	// 창을 접어 크기가 0 이 된 판은 전처럼 그릴 수 없는 판이다. (지을 때는 오류가 아니다)
	let framebuffer = create_target(&gl, &[Some(RenderTargetAttachment::new_plane(empty_texture))], None);
	assert!(gl.check_device_render_target(framebuffer).is_err());
	gl.delete_device_render_target(framebuffer);
	gl.delete_device_surface(empty_surface);
	gl.delete_device_texture(empty_texture);
	check_state(&gl, "크기 0");
	glstatecache::set_check_enabled(false);
}
