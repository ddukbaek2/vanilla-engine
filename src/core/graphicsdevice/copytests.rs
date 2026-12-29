//==============================================================================
//! 그래픽 장치의 판 복사와 읽기 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수로 부른다)
//! - 판에서 판으로: 색 판 여럿의 멀티샘플 풀기, 깊이와 스텐실, 크기가 다른 선형 거르기.
//! - 판에서 텍스처로: 2D 의 네모, 큐브의 면과 밉 단계, 배열의 층, 멀티샘플 엔진 화면 판.
//! - 읽기: 8 비트와 실수 판, 두 번째 색 판, 행 맞춤이 큰 홀수 너비, 받을 자리가 모자란 때.
//! - 끝난 뒤 읽을 색 버퍼와 그릴 색 버퍼가 처음 것인지, 묶인 판을 다시 묶지 않는지, 게임이 GL 로 지은 판과 텍스처도 되는지 본다.
//! - 부를 때마다 상태 캐시의 기억을 진짜 GL 과 견준다. (glstatecache 의 검사 모드)
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::glstatecache;
use crate::core::graphic::{GlFramebuffer, GlTexture, Graphic};
use crate::core::graphicsdevice::*;
use crate::core::qualitysettings::ScreenMsaaPath;
use glow::HasContext;
use std::rc::Rc;

/// 가까운 텍셀, 가장자리 붙임.
const NEAREST_SAMPLER: SamplerDescriptor = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
/// 시험 판의 네모.
const RECT: [i32; 4] = [0, 0, 4, 4];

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
/// 판에 붙이고 복사하는 2D 텍스처.
//==============================================================================
fn create_plane(gl: &GlContext, format: TextureFormat, size: [u32; 2]) -> GlTexture {
	gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", format, size, NEAREST_SAMPLER)).expect("텍스처")
}

//==============================================================================
/// 판 짓기.
//==============================================================================
fn create_target(gl: &GlContext, colors: &[RenderTargetAttachment], depth_stencil: Option<RenderTargetAttachment>) -> GlFramebuffer {
	let colors: Vec<Option<RenderTargetAttachment>> = colors.iter().copied().map(Some).collect();
	let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &colors, depth_stencil, resolve_source: None }).expect("판");
	assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
	framebuffer
}

//==============================================================================
/// 4 x 4 멀티샘플 표면.
//==============================================================================
fn create_surface(gl: &GlContext, format: TextureFormat) -> RenderTargetAttachment {
	RenderTargetAttachment::Surface(gl.create_device_surface(&SurfaceDescriptor { label: "시험", format, size: [4, 4], sample_count: 4 }).expect("표면"))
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
/// 색 판 하나의 네모를 8 비트로 읽기.
//==============================================================================
fn read_pixels(gl: &GlContext, framebuffer: GlFramebuffer, attachment_index: usize, rect: [i32; 4]) -> Vec<[u8; 4]> {
	let mut bytes = vec![0u8; (rect[2] * rect[3] * 4) as usize];
	gl.read_device_target(ReadSource::Target(Some(framebuffer)), attachment_index, rect, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	bytes.as_chunks::<4>().0.to_vec()
}

//==============================================================================
/// 텍스처 한 장의 텍셀을 GL 에서 바로 읽기. (RGBA8)
//==============================================================================
fn read_texels(gl: &GlContext, bind_target: u32, texture: GlTexture, image_target: u32, level: u32, texel_count: usize) -> Vec<[u8; 4]> {
	let mut bytes = vec![0u8; texel_count * 4];
	unsafe {
		gl.bind_texture(bind_target, Some(texture));
		gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
		gl.read_opengl("raw").get_tex_image(image_target, level as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
	}
	bytes.as_chunks::<4>().0.to_vec()
}

//==============================================================================
/// 판의 읽을 색 버퍼와 앞의 네 그릴 색 버퍼를 GL 에 묻기. (읽기와 그리기에 그 판을 묶는다)
//==============================================================================
fn read_buffer_selection(gl: &GlContext, framebuffer: GlFramebuffer) -> (u32, [u32; 4]) {
	let raw = gl.read_opengl("raw");
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		(raw.get_parameter_i32(glow::READ_BUFFER) as u32, [glow::DRAW_BUFFER0, glow::DRAW_BUFFER1, glow::DRAW_BUFFER2, glow::DRAW_BUFFER3].map(|parameter| raw.get_parameter_i32(parameter) as u32))
	}
}

//==============================================================================
/// 색 판 셋의 멀티샘플 판을 하나씩 푼다. (고른 판에만 들어가고, 끝나면 읽을 색 버퍼와 그릴 색 버퍼가 처음 것이다)
/// - 게임이 그사이 읽을 색 버퍼를 바꿨거나 붙인 것을 GL 로 바꿔 장치가 꼴을 잊은 판도 같다.
//==============================================================================
#[test]
fn several_multisampled_colors_resolve_one_by_one() {
	let gl = create_context();
	let surface_list: Vec<RenderTargetAttachment> = (0..3).map(|_| create_surface(&gl, TextureFormat::Rgba8Unorm)).collect();
	let source = create_target(&gl, &surface_list, None);
	let texture_list: Vec<GlTexture> = (0..3).map(|_| create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4])).collect();
	let target = create_target(&gl, &texture_list.iter().map(|texture| RenderTargetAttachment::new_plane(*texture)).collect::<Vec<_>>(), None);
	let color_list = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
	let byte_list = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
	for (attachment_index, color) in color_list.into_iter().enumerate() {
		clear_color(&gl, source, attachment_index as u32, color);
	}
	let initial_selection = (glow::COLOR_ATTACHMENT0, [glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT0 + 1, glow::COLOR_ATTACHMENT0 + 2, glow::NONE]);
	let resolve = |name: &str, order: [(usize, usize); 3]| {
		for attachment_index in 0..3 {
			clear_color(&gl, target, attachment_index, [0.0; 4]);
		}
		let mut expected = [[0u8; 4]; 3];
		for (source_attachment_index, target_attachment_index) in order {
			gl.blit_device_target(&BlitDescriptor { source_attachment_index, target_attachment_index, ..BlitDescriptor::new_color(Some(source), RECT, Some(target), RECT) });
			check_state(&gl, name);
			expected[target_attachment_index] = byte_list[source_attachment_index];
			let texel_list: Vec<[u8; 4]> = texture_list.iter().map(|texture| read_texels(&gl, glow::TEXTURE_2D, *texture, glow::TEXTURE_2D, 0, 16)[5]).collect();
			assert_eq!(texel_list, expected, "{}: {} 을 {} 로", name, source_attachment_index, target_attachment_index);
		}
		assert_eq!(read_buffer_selection(&gl, source), initial_selection, "{}: 원본", name);
		assert_eq!(read_buffer_selection(&gl, target), initial_selection, "{}: 대상", name);
	};
	resolve("차례대로", [(0, 0), (1, 1), (2, 2)]);
	resolve("엇갈려", [(2, 0), (0, 1), (1, 2)]);
	unsafe {
		gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(source));
		gl.read_buffer(glow::COLOR_ATTACHMENT0 + 2);
	}
	resolve("게임이 읽을 색 버퍼를 바꾼 판", [(0, 0), (1, 1), (2, 2)]);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture_list[0]), 0);
	}
	assert_eq!(gl.read_opengl_device("시험").find_target_signature(target), None);
	resolve("꼴을 잊은 판", [(0, 0), (1, 1), (2, 2)]);
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 깊이만 옮기면 색과 스텐실이 그대로이고, 스텐실도 고르면 같이 옮긴다. (멀티샘플에서 텍스처로, 색 판이 둘인 판에도)
//==============================================================================
#[test]
fn depth_moves_without_color() {
	let gl = create_context();
	let format = TextureFormat::Depth24Stencil8;
	let source = create_target(&gl, &[create_surface(&gl, TextureFormat::Rgba8Unorm)], Some(create_surface(&gl, format)));
	let color_list = [0, 1].map(|_| create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]));
	let depth_texture = create_plane(&gl, format, [4, 4]);
	let target = create_target(&gl, &color_list.map(RenderTargetAttachment::new_plane), Some(RenderTargetAttachment::new_plane(depth_texture)));
	unsafe {
		clear_color(&gl, source, 0, [1.0; 4]);
		gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.25, 9);
		clear_color(&gl, target, 0, [0.0, 1.0, 0.0, 1.0]);
		gl.clear_buffer_f32_slice(glow::COLOR, 1, &[0.0, 0.0, 1.0, 1.0]);
		gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 1.0, 3);
	}
	let read_depth_stencil = || {
		let mut bytes = [0u8; 16 * 4];
		unsafe {
			gl.bind_texture(glow::TEXTURE_2D, Some(depth_texture));
			gl.read_opengl("raw").get_tex_image(glow::TEXTURE_2D, 0, glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		let value = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
		(((value >> 8) as f64 / 0xFFFFFF as f64 * 100.0).round() / 100.0, value & 0xFF)
	};
	gl.blit_device_target(&BlitDescriptor::new_depth(Some(source), RECT, Some(target), RECT, false));
	check_state(&gl, "깊이만");
	assert_eq!(read_depth_stencil(), (0.25, 3));
	gl.blit_device_target(&BlitDescriptor::new_depth(Some(source), RECT, Some(target), RECT, true));
	check_state(&gl, "스텐실도");
	assert_eq!(read_depth_stencil(), (0.25, 9));
	assert_eq!([read_pixels(&gl, target, 0, RECT)[0], read_pixels(&gl, target, 1, RECT)[0]], [[0, 255, 0, 255], [0, 0, 255, 255]], "색은 그대로다");
	check_state(&gl, "색 읽기");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 크기가 다른 옮기기. (선형이면 이웃 텍셀이 섞이고, 아니면 섞이지 않고, 네모 밖은 그대로다)
//==============================================================================
#[test]
fn scaled_blits_filter_linearly() {
	let gl = create_context();
	let source_bytes: Vec<u8> = (0..16).flat_map(|index| if index % 2 == 0 { [0, 0, 0, 255] } else { [200, 100, 50, 255] }).collect();
	let source_texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&source_bytes] }), ..TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
	let source = create_target(&gl, &[RenderTargetAttachment::new_plane(source_texture)], None);
	let target_texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
	let target = create_target(&gl, &[RenderTargetAttachment::new_plane(target_texture)], None);
	for is_linear in [true, false] {
		clear_color(&gl, target, 0, [1.0; 4]);
		gl.blit_device_target(&BlitDescriptor { is_linear, ..BlitDescriptor::new_color(Some(source), RECT, Some(target), [1, 1, 3, 3]) });
		check_state(&gl, "크기가 다른 옮기기");
		let texel_list = read_texels(&gl, glow::TEXTURE_2D, target_texture, glow::TEXTURE_2D, 0, 16);
		assert_eq!([texel_list[0], texel_list[3], texel_list[15]], [[255; 4]; 3], "네모 밖");
		for index in [5, 6, 9, 10] {
			let texel = texel_list[index];
			if is_linear {
				assert!(texel.iter().zip([100u8, 50, 25, 255]).all(|(value, expected)| value.abs_diff(expected) <= 1), "{:?}", texel);
			}
			else {
				assert!(texel == [0, 0, 0, 255] || texel == [200, 100, 50, 255], "{:?}", texel);
			}
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 네모, 큐브의 면과 밉 단계, 배열의 층으로 옮긴다. (다른 자리는 그대로다, 텍스처는 활성 유닛에 묶여 있고 상태 캐시가 안다)
//==============================================================================
#[test]
fn copies_reach_faces_levels_and_layers() {
	let gl = create_context();
	let source_bytes: Vec<u8> = (0..16u8).flat_map(|index| [index * 10, 7, 255 - index, 255]).collect();
	let source_texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&source_bytes] }), ..TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
	let source = create_target(&gl, &[RenderTargetAttachment::new_plane(source_texture)], None);
	let read_source_texel = |x: usize, y: usize| [((y * 4 + x) * 10) as u8, 7, 255 - (y * 4 + x) as u8, 255];
	let empty_bytes = [0u8; 4 * 4 * 4 * 2];
	let usage = TextureUsage { is_sampled: true, is_copied: true, ..TextureUsage::default() };

	let plane = gl.create_device_texture(&TextureDescriptor { usage, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&empty_bytes[..64]] }), ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
	gl.copy_device_target_to_texture(ReadSource::Target(Some(source)), [1, 2], plane, &TextureRegion { level: 0, layer: 0, origin: [2, 0], size: [2, 2] });
	assert!(glstatecache::is_texture_bound(&gl, glow::TEXTURE1, glow::TEXTURE_2D, Some(plane)));
	check_state(&gl, "2D 의 네모");
	let texel_list = read_texels(&gl, glow::TEXTURE_2D, plane, glow::TEXTURE_2D, 0, 16);
	assert_eq!([texel_list[2], texel_list[3], texel_list[6], texel_list[7]], [read_source_texel(1, 2), read_source_texel(2, 2), read_source_texel(1, 3), read_source_texel(2, 3)]);
	assert!([0, 1, 4, 5, 8, 15].iter().all(|index| texel_list[*index] == [0; 4]), "네모 밖은 그대로다");

	let mut image_list: Vec<&[u8]> = vec![&empty_bytes[..64]; 6];
	image_list.extend([&empty_bytes[..16]; 6]);
	let cube = gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Cube, level_count: 2, usage, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &image_list }), ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("큐브");
	gl.copy_device_target_to_texture(ReadSource::Target(Some(source)), [2, 1], cube, &TextureRegion { level: 1, layer: 4, origin: [0, 0], size: [2, 2] });
	check_state(&gl, "큐브의 면");
	assert_eq!(read_texels(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_POSITIVE_X + 4, 1, 4), [read_source_texel(2, 1), read_source_texel(3, 1), read_source_texel(2, 2), read_source_texel(3, 2)]);
	assert_eq!(read_texels(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_POSITIVE_X + 5, 1, 4), [[0; 4]; 4], "옆 면");
	assert_eq!(read_texels(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_POSITIVE_X + 4, 0, 16), [[0; 4]; 16], "0 단계");

	let array = gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Array(2), usage, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&empty_bytes] }), ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("배열");
	gl.copy_device_target_to_texture(ReadSource::Current, [0, 0], array, &TextureRegion { level: 0, layer: 1, origin: [0, 0], size: [4, 4] });
	check_state(&gl, "배열의 층");
	let texel_list = read_texels(&gl, glow::TEXTURE_2D_ARRAY, array, glow::TEXTURE_2D_ARRAY, 0, 32);
	assert_eq!(texel_list[..16], [[0; 4]; 16]);
	assert_eq!(texel_list[16..].to_vec(), (0..16).map(|index| read_source_texel(index % 4, index / 4)).collect::<Vec<_>>());
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 멀티샘플 엔진 화면 판은 그 영역을 풀어 옮기고 읽는다. (None 과 지금 묶인 판이 모두 화면이다, 끝나면 화면 판이 읽기에 묶여 있다)
//==============================================================================
#[test]
fn screen_is_resolved_before_copy_and_read() {
	let gl = glstatecache::tests::create_surfaceless_opengl().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let mut graphic = Graphic::new(gl, false, ColorSpace::Gamma).expect("그래픽");
	graphic.set_screen_msaa_path(ScreenMsaaPath::Engine);
	graphic.set_screen_sample_count(4);
	graphic.begin_screen_frame(8, 8);
	let gl = graphic.get_gl();
	glstatecache::set_check_enabled(true);
	let screen_framebuffer = glstatecache::read_screen_framebuffer(gl).expect("화면 판");
	clear_color(gl, screen_framebuffer, 0, [0.0, 1.0, 0.0, 1.0]);
	let usage = TextureUsage { is_sampled: true, is_copied: true, ..TextureUsage::default() };
	for source in [ReadSource::Target(None), ReadSource::Current] {
		let texture = gl.create_device_texture(&TextureDescriptor { usage, ..TextureDescriptor::new_plane("시험", TextureFormat::Rgb8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
		gl.copy_device_target_to_texture(source, [2, 2], texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] });
		check_state(gl, "화면에서 텍스처로");
		assert_eq!(read_texels(gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, 16), [[0, 255, 0, 255]; 16]);
		let mut bytes = [0u8; 2 * 2 * 4];
		gl.read_device_target(source, 0, [3, 1, 2, 2], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		check_state(gl, "화면 읽기");
		assert_eq!(bytes.as_chunks::<4>().0, [[0, 255, 0, 255]; 4]);
		assert!(glstatecache::is_screen_framebuffer_bound(gl, glow::READ_FRAMEBUFFER));
	}
	// 화면 판에서 판으로 옮기면 바로 풀린다.
	let texture = create_plane(gl, TextureFormat::Rgba8Unorm, [8, 8]);
	let target = create_target(gl, &[RenderTargetAttachment::new_plane(texture)], None);
	let color_format = gl.read_device_target_signature(None).colors[0];
	if color_format == Some(TextureFormat::Rgba8Unorm) {
		gl.blit_device_target(&BlitDescriptor::new_color(None, [0, 0, 8, 8], Some(target), [0, 0, 8, 8]));
		assert_eq!(read_pixels(gl, target, 0, [0, 0, 8, 8]), [[0, 255, 0, 255]; 64]);
	}
	check_state(gl, "화면에서 판으로");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 8 비트와 실수 판을 읽는다. (두 번째 색 판, 네모, 첫 행이 아래, 끝나면 읽을 색 버퍼가 처음 것이다)
//==============================================================================
#[test]
fn reads_return_bytes_and_floats() {
	let gl = create_context();
	let texture_list = [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float].map(|format| create_plane(&gl, format, [4, 4]));
	let framebuffer = create_target(&gl, &texture_list.map(RenderTargetAttachment::new_plane), None);
	clear_color(&gl, framebuffer, 0, [1.0, 0.0, 0.0, 1.0]);
	clear_color(&gl, framebuffer, 1, [0.5, -2.0, 1024.0, 0.25]);
	unsafe {
		gl.enable(glow::SCISSOR_TEST);
		gl.scissor(0, 0, 4, 1);
		clear_color(&gl, framebuffer, 0, [0.0, 0.0, 1.0, 1.0]);
	}
	assert_eq!(read_pixels(&gl, framebuffer, 0, [1, 0, 1, 3]), [[0, 0, 255, 255], [255, 0, 0, 255], [255, 0, 0, 255]], "첫 행이 아래이고 가위에 걸리지 않는다");
	check_state(&gl, "8 비트");
	let mut bytes = vec![0u8; 3 * 2 * 16];
	gl.read_device_target(ReadSource::Target(Some(framebuffer)), 1, [1, 1, 3, 2], TextureFormat::Rgba32Float, &mut bytes).expect("실수");
	check_state(&gl, "실수");
	let values: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|value| f32::from_ne_bytes(*value)).collect();
	assert!(values.chunks(4).all(|texel| texel == [0.5, -2.0, 1024.0, 0.25]), "{:?}", values);
	assert_eq!(read_buffer_selection(&gl, framebuffer).0, glow::COLOR_ATTACHMENT0);
	unsafe {
		gl.disable(glow::SCISSOR_TEST);
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 행 맞춤이 8 이어도 행 사이에 빈틈이 없다. (빈틈이 생길 때만 1 로 바꾸고 상태 캐시에 알린다, 받을 자리 밖을 쓰지 않는다)
//==============================================================================
#[test]
fn pack_alignment_changes_only_when_needed() {
	let gl = create_context();
	let source_bytes: Vec<u8> = (0..16u8).flat_map(|index| [index, index + 20, index + 40, 255]).collect();
	let texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&source_bytes] }), ..TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER) }).expect("텍스처");
	let framebuffer = create_target(&gl, &[RenderTargetAttachment::new_plane(texture)], None);
	let read_alignment = || unsafe { (gl.get_parameter_i32(glow::PACK_ALIGNMENT), gl.read_opengl("raw").get_parameter_i32(glow::PACK_ALIGNMENT)) };
	unsafe {
		gl.pixel_store_i32(glow::PACK_ALIGNMENT, 8);
	}
	assert_eq!(read_pixels(&gl, framebuffer, 0, RECT).as_flattened(), source_bytes);
	assert_eq!(read_alignment(), (8, 8), "8 의 배수인 행");
	assert_eq!(read_pixels(&gl, framebuffer, 0, [0, 1, 3, 1]).as_flattened(), &source_bytes[16..28]);
	assert_eq!(read_alignment(), (8, 8), "행 하나");
	let mut bytes = [170u8; 3 * 3 * 4 + 8];
	gl.read_device_target(ReadSource::Target(Some(framebuffer)), 0, [1, 0, 3, 3], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	let expected: Vec<u8> = (0..3).flat_map(|row| source_bytes[row * 16 + 4..row * 16 + 16].to_vec()).collect();
	assert_eq!(bytes[..36], expected);
	assert_eq!(bytes[36..], [170; 8], "받을 자리 밖");
	assert_eq!(read_alignment(), (1, 1), "빈틈이 생기는 행");
	check_state(&gl, "행 맞춤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 읽지 못하는 것은 까닭을 담은 오류로 끝난다. (받을 자리와 GL 의 상태를 건드리지 않는다)
//==============================================================================
#[test]
fn impossible_reads_end_with_clear_errors() {
	let gl = create_context();
	let texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
	let framebuffer = create_target(&gl, &[RenderTargetAttachment::new_plane(texture)], None);
	clear_color(&gl, framebuffer, 0, [1.0; 4]);
	let source = ReadSource::Target(Some(framebuffer));
	let mut bytes = [170u8; 60];
	let error = gl.read_device_target(source, 0, RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect_err("자리가 모자란다");
	assert_eq!(error, "GraphicsDevice::read_target: 받을 자리가 모자랍니다. (4 x 4 의 Rgba8Unorm 에 64 바이트, 받은 것 60 바이트)");
	assert_eq!(bytes, [170; 60]);
	assert!(gl.read_device_target(source, 0, [0, 0, 1, 1], TextureFormat::Depth24, &mut bytes).is_err_and(|error| error.contains("읽지 못합니다")));
	assert!(gl.read_device_target(source, 0, [0, 0, 1, 1], TextureFormat::Compressed(CompressedTextureFormat::Bc7, ColorSpace::Gamma), &mut bytes).is_err_and(|error| error.contains("읽지 못합니다")));
	assert!(gl.read_device_target(source, 0, [0, 0, -1, 1], TextureFormat::Rgba8Unorm, &mut bytes).is_err_and(|error| error.contains("0 보다 작습니다")));
	assert_eq!(gl.read_device_target(source, 0, [0, 0, 0, 0], TextureFormat::Rgba8Unorm, &mut []), Ok(()), "빈 네모");
	check_state(&gl, "오류 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 이미 묶인 판은 다시 묶지 않는다. (상태 캐시 모르게 바꿔 묶은 판이 그대로 남아 있는 것으로 본다)
//==============================================================================
#[test]
fn bound_targets_are_not_bound_again() {
	let gl = create_context();
	let framebuffer_list = [0, 1, 2].map(|_| {
		let texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
		create_target(&gl, &[RenderTargetAttachment::new_plane(texture)], None)
	});
	glstatecache::set_check_enabled(false);
	let raw = gl.read_opengl("raw");
	unsafe {
		gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(framebuffer_list[0]));
		gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer_list[1]));
		raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(framebuffer_list[2]));
		gl.blit_device_target(&BlitDescriptor::new_color(Some(framebuffer_list[0]), RECT, Some(framebuffer_list[1]), RECT));
		gl.read_device_target(ReadSource::Target(Some(framebuffer_list[0])), 0, [0, 0, 1, 1], TextureFormat::Rgba8Unorm, &mut [0; 4]).expect("읽기");
		assert_eq!(raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), Some(framebuffer_list[2]), "읽기를 다시 묶지 않았다");
		assert_eq!(raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), Some(framebuffer_list[1]));
		// 다른 판이면 묶고, 묶은 채 둔다.
		gl.blit_device_target(&BlitDescriptor::new_color(Some(framebuffer_list[1]), RECT, Some(framebuffer_list[0]), RECT));
		assert_eq!(raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), Some(framebuffer_list[1]));
		assert_eq!(raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), Some(framebuffer_list[0]));
		assert_eq!(gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), Some(framebuffer_list[1]), "상태 캐시도 안다");
		assert_eq!(raw.get_error(), glow::NO_ERROR);
	}
}

//==============================================================================
/// 게임이 GL 로 지은 판과 텍스처도 옮기고 읽는다. (색 판이 둘인 판의 첫 색 판에 옮길 때는 게임이 고른 그릴 색 버퍼를 그대로 쓴다)
//==============================================================================
#[test]
fn outside_targets_and_textures_work() {
	let gl = create_context();
	let texture = create_plane(&gl, TextureFormat::Rgba8Unorm, [4, 4]);
	let source = create_target(&gl, &[RenderTargetAttachment::new_plane(texture)], None);
	clear_color(&gl, source, 0, [0.0, 0.0, 1.0, 1.0]);
	unsafe {
		let create_outside_texture = || {
			let outside_texture = gl.create_texture().expect("텍스처");
			gl.bind_texture(glow::TEXTURE_2D, Some(outside_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 4, 4, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			outside_texture
		};
		let outside_texture_list = [create_outside_texture(), create_outside_texture()];
		let outside_framebuffer = gl.create_framebuffer().expect("판");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(outside_framebuffer));
		for (attachment_index, outside_texture) in outside_texture_list.iter().enumerate() {
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0 + attachment_index as u32, glow::TEXTURE_2D, Some(*outside_texture), 0);
		}
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::NONE]);
		gl.clear_buffer_f32_slice(glow::COLOR, 0, &[0.0; 4]);
		gl.draw_buffers(&[glow::NONE, glow::COLOR_ATTACHMENT0 + 1]);
		gl.clear_buffer_f32_slice(glow::COLOR, 1, &[0.0; 4]);
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::NONE]);

		gl.blit_device_target(&BlitDescriptor::new_color(Some(source), RECT, Some(outside_framebuffer), RECT));
		check_state(&gl, "게임의 판으로");
		assert_eq!(read_pixels(&gl, outside_framebuffer, 0, RECT), [[0, 0, 255, 255]; 16]);
		assert_eq!(read_pixels(&gl, outside_framebuffer, 1, RECT), [[0; 4]; 16]);
		assert_eq!(read_buffer_selection(&gl, outside_framebuffer), (glow::COLOR_ATTACHMENT0, [glow::COLOR_ATTACHMENT0, glow::NONE, glow::NONE, glow::NONE]), "게임이 고른 것 그대로다");
		// 게임의 판의 두 번째 색 판에서 읽고, 게임의 텍스처로 옮긴다.
		clear_color(&gl, source, 0, [0.0, 1.0, 0.0, 1.0]);
		gl.copy_device_target_to_texture(ReadSource::Target(Some(source)), [0, 0], outside_texture_list[1], &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] });
		check_state(&gl, "게임의 텍스처로");
		assert_eq!(read_pixels(&gl, outside_framebuffer, 1, RECT), [[0, 255, 0, 255]; 16]);
		gl.blit_device_target(&BlitDescriptor { source_attachment_index: 1, ..BlitDescriptor::new_color(Some(outside_framebuffer), RECT, Some(source), RECT) });
		check_state(&gl, "게임의 판에서");
		assert_eq!(read_pixels(&gl, source, 0, RECT), [[0, 255, 0, 255]; 16]);
		gl.delete_framebuffer(outside_framebuffer);
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 트레이트로 불러도 같다. (앞단 없이 장치가 판을 스스로 묶는다)
//==============================================================================
#[test]
fn trait_calls_bind_their_targets() {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
	let texture_list = [0, 1].map(|_| device.create_texture(&TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER)).expect("텍스처"));
	let framebuffer_list = texture_list.map(|texture| device.create_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판"));
	let raw = gl.read_opengl("raw");
	unsafe {
		raw.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer_list[0]));
		raw.clear_buffer_f32_slice(glow::COLOR, 0, &[1.0, 0.0, 1.0, 1.0]);
		raw.bind_framebuffer(glow::FRAMEBUFFER, None);
	}
	device.blit(&BlitDescriptor::new_color(Some(framebuffer_list[0]), RECT, Some(framebuffer_list[1]), RECT));
	let mut bytes = [0u8; 64];
	device.read_target(Some(framebuffer_list[1]), 0, RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	assert_eq!(bytes.as_chunks::<4>().0, [[255, 0, 255, 255]; 16]);
	let copied_texture = device.create_texture(&TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], NEAREST_SAMPLER)).expect("텍스처");
	device.copy_target_to_texture(Some(framebuffer_list[0]), [0, 0], copied_texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] });
	assert_eq!(read_texels(&gl, glow::TEXTURE_2D, copied_texture, glow::TEXTURE_2D, 0, 16), [[255, 0, 255, 255]; 16]);
	assert_eq!(unsafe { raw.get_error() }, glow::NO_ERROR);
}
