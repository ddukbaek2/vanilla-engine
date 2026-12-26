//==============================================================================
//! 그래픽 장치의 텍스처와 샘플러 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수로 부른다)
//! - 형식마다 지은 바이트와 네모에 쓴 바이트를 GL 에서 되읽어 견준다. 꼴(2D, 큐브, 배열, 3D), 밉맵, 굳힌 저장소, 압축 형식도 본다.
//! - 샘플러는 GL 의 텍스처 값과 견주고, 바꿀 때 달라진 것만 거는지 본다.
//! - 부를 때마다 상태 캐시의 기억을 진짜 GL 과 견준다. (glstatecache 의 검사 모드)
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::{CompressedTexture, CompressedTextureFormat};
use crate::core::compressedtexturetests::{build_ktx2, build_solid_block, build_solid_levels, FileOptions};
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::*;
use crate::graphics3d::stencilstate::CompareFunction;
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
		gl.active_texture(glow::TEXTURE2);
		gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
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
/// 한 장의 바이트를 GL 에서 되읽기. (행 사이의 빈틈 없이)
//==============================================================================
fn read_image(gl: &GlContext, bind_target: u32, texture: GlTexture, image_target: u32, level: u32, pixel_format: (u32, u32), byte_count: usize) -> Vec<u8> {
	let mut bytes = vec![0u8; byte_count];
	unsafe {
		gl.bind_texture(bind_target, Some(texture));
		gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
		gl.read_opengl("raw").get_tex_image(image_target, level as i32, pixel_format.0, pixel_format.1, glow::PixelPackData::Slice(Some(&mut bytes)));
	}
	bytes
}

//==============================================================================
/// 묶은 텍스처의 정수 값 읽기.
//==============================================================================
fn read_parameter(gl: &GlContext, target: u32, texture: GlTexture, parameter: u32) -> u32 {
	unsafe {
		gl.bind_texture(target, Some(texture));
		gl.read_opengl("raw").get_tex_parameter_i32(target, parameter) as u32
	}
}

//==============================================================================
/// 자리마다 다른 바이트. (실수 형식은 뜻이 있는 수가 되게 짓는다)
//==============================================================================
fn build_bytes(format: TextureFormat, texel_count: usize, seed: usize) -> Vec<u8> {
	let byte_count = texel_count * format.read_block_size().2 as usize;
	match format {
		// 1.0(0x3C00) 부터 조금씩 큰 반 정밀도 실수.
		TextureFormat::Rgba16Float | TextureFormat::Rgb16Float => (0..byte_count / 2).flat_map(|index| (0x3C00u16 + ((index * 37 + seed) % 512) as u16).to_ne_bytes()).collect(),
		TextureFormat::Rgba32Float => (0..byte_count / 4).flat_map(|index| ((index * 37 + seed) as f32 * 0.25).to_ne_bytes()).collect(),
		// 맥의 GL 은 24 비트 깊이를 실수로 들어 가운데 값이 1 쯤 갈린다. (0 과 가장 큰 값은 그대로 돌아온다, 스텐실은 아래 8 비트)
		TextureFormat::Depth24 => (0..texel_count).flat_map(|index| (if (index + seed).is_multiple_of(2) { 0 } else { u32::MAX }).to_ne_bytes()).collect(),
		TextureFormat::Depth24Stencil8 => (0..texel_count).flat_map(|index| ((if (index + seed).is_multiple_of(2) { 0 } else { 0xFFFFFF00u32 }) | ((index * 37 + seed) % 251) as u32).to_ne_bytes()).collect(),
		_ => (0..byte_count).map(|index| ((index * 37 + seed) % 251) as u8).collect(),
	}
}

//==============================================================================
/// 형식마다 지으며 준 바이트와 네모에 쓴 바이트가 그대로 돌아온다. (홀수 너비, 행 사이에 빈틈이 있는 바이트)
//==============================================================================
#[test]
fn every_format_keeps_created_and_written_bytes() {
	let gl = create_context();
	let format_list = [
		(TextureFormat::R8Unorm, (glow::RED, glow::UNSIGNED_BYTE)),
		(TextureFormat::R8Uint, (glow::RED_INTEGER, glow::UNSIGNED_BYTE)),
		(TextureFormat::Rg16Uint, (glow::RG_INTEGER, glow::UNSIGNED_SHORT)),
		(TextureFormat::Rgba16Uint, (glow::RGBA_INTEGER, glow::UNSIGNED_SHORT)),
		(TextureFormat::Rgba8Unorm, (glow::RGBA, glow::UNSIGNED_BYTE)),
		(TextureFormat::Rgba8UnormSrgb, (glow::RGBA, glow::UNSIGNED_BYTE)),
		(TextureFormat::Rgb10A2Unorm, (glow::RGBA, glow::UNSIGNED_INT_2_10_10_10_REV)),
		(TextureFormat::Rgba16Float, (glow::RGBA, glow::HALF_FLOAT)),
		(TextureFormat::Rgba32Float, (glow::RGBA, glow::FLOAT)),
		(TextureFormat::Rgb8Unorm, (glow::RGB, glow::UNSIGNED_BYTE)),
		(TextureFormat::Rgb16Float, (glow::RGB, glow::HALF_FLOAT)),
		(TextureFormat::Depth16, (glow::DEPTH_COMPONENT, glow::UNSIGNED_SHORT)),
		(TextureFormat::Depth24, (glow::DEPTH_COMPONENT, glow::UNSIGNED_INT)),
		(TextureFormat::Depth24Stencil8, (glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8)),
	];
	for (format, pixel_format) in format_list {
		let name = format!("{:?}", format);
		let texel_byte_count = format.read_block_size().2 as usize;
		let mut expected = build_bytes(format, 5 * 3, 1);
		let texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format, image_list: &[&expected] }), ..TextureDescriptor::new_plane("시험", format, [5, 3], NEAREST_SAMPLER) }).expect("텍스처");
		check_state(&gl, &name);
		assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, pixel_format, expected.len()), expected, "{} 지은 바이트", name);

		// (1, 1) 의 3 x 2 네모. 행마다 텍셀 둘의 빈틈을 둔다.
		let patch = build_bytes(format, 5 * 2, 4);
		let row_byte_count = 5 * texel_byte_count;
		gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [1, 1], size: [3, 2] }, format, &patch, row_byte_count);
		check_state(&gl, &name);
		for row in 0..2 {
			let target_start = ((row + 1) * 5 + 1) * texel_byte_count;
			expected[target_start..target_start + 3 * texel_byte_count].copy_from_slice(&patch[row * row_byte_count..row * row_byte_count + 3 * texel_byte_count]);
		}
		assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, pixel_format, expected.len()), expected, "{} 네모에 쓴 바이트", name);
		gl.delete_device_texture(texture);
		check_state(&gl, &name);
		// 다음 형식은 다시 행을 4 로 맞춘 채 시작한다.
		unsafe {
			gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 행의 바이트가 4 의 배수면 행 맞춤을 건드리지 않고, 아니면 1 로 바꾸고 상태 캐시에 알린다.
//==============================================================================
#[test]
fn unpack_alignment_changes_only_when_needed() {
	let gl = create_context();
	let read_alignment = || unsafe { (gl.get_parameter_i32(glow::UNPACK_ALIGNMENT), gl.read_opengl("raw").get_parameter_i32(glow::UNPACK_ALIGNMENT)) };
	let create = |format: TextureFormat, size: [u32; 2]| {
		let bytes = build_bytes(format, (size[0] * size[1]) as usize, 0);
		gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format, image_list: &[&bytes] }), ..TextureDescriptor::new_plane("시험", format, size, NEAREST_SAMPLER) }).expect("텍스처")
	};
	create(TextureFormat::Rgba8Unorm, [5, 3]);
	assert_eq!(read_alignment(), (4, 4), "네 바이트 텍셀");
	create(TextureFormat::R8Unorm, [8, 3]);
	assert_eq!(read_alignment(), (4, 4), "4 의 배수인 행");
	create(TextureFormat::R8Unorm, [5, 1]);
	assert_eq!(read_alignment(), (4, 4), "행 하나");
	create(TextureFormat::R8Unorm, [5, 3]);
	assert_eq!(read_alignment(), (1, 1), "4 의 배수가 아닌 행");
	check_state(&gl, "행 맞춤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 반 정밀도 실수 텍스처는 32 비트 실수 바이트도 받는다. (짓기와 쓰기)
//==============================================================================
#[test]
fn half_float_texture_accepts_float_bytes() {
	let gl = create_context();
	let read_values = |texture: GlTexture| -> Vec<f32> { read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, (glow::RGBA, glow::FLOAT), 2 * 16).chunks(4).map(|bytes| f32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).collect() };
	let to_bytes = |values: &[f32]| -> Vec<u8> { values.iter().flat_map(|value| value.to_ne_bytes()).collect() };
	let texture = gl.create_device_texture(&TextureDescriptor {
		initial_data: Some(TextureData { format: TextureFormat::Rgba32Float, image_list: &[&to_bytes(&[0.5, 1.0, 2.0, 1024.0, 0.25, 3.0, -4.0, 1.0])] }),
		..TextureDescriptor::new_plane("시험", TextureFormat::Rgba16Float, [2, 1], NEAREST_SAMPLER)
	}).expect("텍스처");
	assert_eq!(read_values(texture), [0.5, 1.0, 2.0, 1024.0, 0.25, 3.0, -4.0, 1.0]);
	assert_eq!(unsafe { gl.read_opengl("raw").get_tex_level_parameter_i32(glow::TEXTURE_2D, 0, glow::TEXTURE_INTERNAL_FORMAT) } as u32, glow::RGBA16F);
	gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [1, 0], size: [1, 1] }, TextureFormat::Rgba32Float, &to_bytes(&[8.0, 0.0, 1.5, 0.125]), 16);
	assert_eq!(read_values(texture), [0.5, 1.0, 2.0, 1024.0, 8.0, 0.0, 1.5, 0.125]);
	check_state(&gl, "실수 바이트");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 큐브의 면, 배열의 층, 3D 의 깊이마다 제 바이트가 들고, 한 장만 고쳐도 다른 장은 그대로다.
//==============================================================================
#[test]
fn layered_shapes_keep_bytes_per_image() {
	let gl = create_context();
	let pixel_format = (glow::RGBA, glow::UNSIGNED_BYTE);
	let format = TextureFormat::Rgba8Unorm;
	let patch = [200u8, 201, 202, 203];

	// 큐브. (면마다 따로 주고 셋째 면의 한 텍셀을 고친다)
	let mut face_list: Vec<Vec<u8>> = (0..6).map(|face| build_bytes(format, 4, face * 10)).collect();
	let image_list: Vec<&[u8]> = face_list.iter().map(|face_bytes| face_bytes.as_slice()).collect();
	let cube = gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Cube, initial_data: Some(TextureData { format, image_list: &image_list }), ..TextureDescriptor::new_plane("큐브", format, [2, 2], NEAREST_SAMPLER) }).expect("큐브");
	check_state(&gl, "큐브 짓기");
	gl.write_device_texture(cube, &TextureRegion { level: 0, layer: 2, origin: [1, 1], size: [1, 1] }, format, &patch, 4);
	check_state(&gl, "큐브 쓰기");
	face_list[2][12..16].copy_from_slice(&patch);
	for (face, face_bytes) in face_list.iter().enumerate() {
		assert_eq!(&read_image(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_POSITIVE_X + face as u32, 0, pixel_format, 16), face_bytes, "큐브의 면 {}", face);
	}

	// 배열과 3D. (층을 이어 붙인 바이트 하나, 가운데 층의 한 텍셀을 고친다)
	for (shape, target) in [(TextureShape::Array(3), glow::TEXTURE_2D_ARRAY), (TextureShape::Volume(3), glow::TEXTURE_3D)] {
		let mut expected = build_bytes(format, 4 * 3, 5);
		let texture = gl.create_device_texture(&TextureDescriptor { shape, initial_data: Some(TextureData { format, image_list: &[&expected] }), ..TextureDescriptor::new_plane("층", format, [2, 2], NEAREST_SAMPLER) }).expect("층 텍스처");
		check_state(&gl, "층 짓기");
		gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 1, origin: [0, 1], size: [1, 1] }, format, &patch, 4);
		check_state(&gl, "층 쓰기");
		expected[16 + 8..16 + 12].copy_from_slice(&patch);
		assert_eq!(read_image(&gl, target, texture, target, 0, pixel_format, expected.len()), expected, "{:?}", shape);
		// 배열은 깊이 방향 감싸기를 걸지 않는다.
		assert_eq!(read_parameter(&gl, target, texture, glow::TEXTURE_WRAP_R), if shape == TextureShape::Array(3) { glow::REPEAT } else { glow::CLAMP_TO_EDGE });
	}
	check_state(&gl, "층마다의 바이트");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 0 단계로 지은 밉맵이 평균이고, 지을 때는 0 단계만 자리를 잡는다. 여러 단계의 바이트를 주면 그대로 든다.
//==============================================================================
#[test]
fn mipmap_levels_are_generated_or_kept() {
	let gl = create_context();
	let format = TextureFormat::Rgba8Unorm;
	let read_level_width = |texture: GlTexture, level: i32| unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.read_opengl("raw").get_tex_level_parameter_i32(glow::TEXTURE_2D, level, glow::TEXTURE_WIDTH)
	};
	// 왼쪽 반은 40, 오른쪽 반은 200.
	let pixels: Vec<u8> = (0..16).flat_map(|index| [if index % 4 < 2 { 40u8 } else { 200 }; 4]).collect();
	let sampler = SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat);
	let texture = gl.create_device_texture(&TextureDescriptor {
		level_count: 3,
		usage: TextureUsage { is_sampled: true, is_mipmap_generated: true, ..TextureUsage::default() },
		initial_data: Some(TextureData { format, image_list: &[&pixels] }),
		..TextureDescriptor::new_plane("밉맵", format, [4, 4], sampler)
	}).expect("텍스처");
	assert_eq!((read_level_width(texture, 0), read_level_width(texture, 1)), (4, 0));
	gl.generate_device_texture_mipmap(texture);
	check_state(&gl, "밉맵 짓기");
	assert_eq!((read_level_width(texture, 1), read_level_width(texture, 2)), (2, 1));
	assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 1, (glow::RGBA, glow::UNSIGNED_BYTE), 16), [[40u8; 4], [200; 4], [40; 4], [200; 4]].concat());
	assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 2, (glow::RGBA, glow::UNSIGNED_BYTE), 4), [120, 120, 120, 120]);

	// 단계마다 준 바이트. (한 채널이라 행이 4 의 배수가 아니다)
	let level_list = [vec![10u8; 36], vec![20; 9], vec![30; 1]];
	let image_list: Vec<&[u8]> = level_list.iter().map(|level_bytes| level_bytes.as_slice()).collect();
	let texture = gl.create_device_texture(&TextureDescriptor { level_count: 3, initial_data: Some(TextureData { format: TextureFormat::R8Unorm, image_list: &image_list }), ..TextureDescriptor::new_plane("단계", TextureFormat::R8Unorm, [6, 6], sampler) }).expect("텍스처");
	for (level, level_bytes) in level_list.iter().enumerate() {
		assert_eq!(&read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, level as u32, (glow::RED, glow::UNSIGNED_BYTE), level_bytes.len()), level_bytes, "{} 단계", level);
	}
	check_state(&gl, "단계마다의 바이트");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 샘플러의 값이 GL 의 텍스처 값으로 걸리고, 바꿀 때는 달라진 것만 건다.
//==============================================================================
#[test]
fn sampler_values_reach_gl_and_change_only_differences() {
	let gl = create_context();
	let sampler = SamplerDescriptor {
		is_magnify_linear: true,
		is_minify_linear: false,
		mipmap: MipmapFilter::Linear,
		wrap: [WrapMode::MirroredRepeat, WrapMode::Repeat, WrapMode::ClampToEdge],
		compare: Some(CompareFunction::GreaterEqual),
		maximum_anisotropy: 2.5,
		level_range: [1, 3],
		lod_range: [0.5, 2.25],
	};
	let texture = gl.create_device_texture(&TextureDescriptor { level_count: 5, ..TextureDescriptor::new_plane("샘플러", TextureFormat::Depth24, [16, 16], sampler) }).expect("텍스처");
	check_state(&gl, "샘플러 짓기");
	let read = |parameter: u32| read_parameter(&gl, glow::TEXTURE_2D, texture, parameter);
	let read_all = || [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER, glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T, glow::TEXTURE_WRAP_R, glow::TEXTURE_COMPARE_MODE, glow::TEXTURE_COMPARE_FUNC, glow::TEXTURE_BASE_LEVEL, glow::TEXTURE_MAX_LEVEL].map(read);
	let read_anisotropy = || unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.read_opengl("raw").get_tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT)
	};
	assert_eq!(read_all(), [glow::NEAREST_MIPMAP_LINEAR, glow::LINEAR, glow::MIRRORED_REPEAT, glow::REPEAT, glow::REPEAT, glow::COMPARE_REF_TO_TEXTURE, glow::GEQUAL, 1, 3]);
	let maximum_anisotropy = gl.get_limits().maximum_anisotropy.expect("맥의 GL 은 이방성이 있다");
	assert_eq!(read_anisotropy(), 2.5, "소수 이방성이 그대로 간다");
	let read_lods = || unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		[glow::TEXTURE_MIN_LOD, glow::TEXTURE_MAX_LOD].map(|parameter| gl.read_opengl("raw").get_tex_parameter_f32(glow::TEXTURE_2D, parameter))
	};
	assert_eq!(read_lods(), [0.5, 2.25]);

	// 게임이 GL 로 바꾼 감싸기는 엔진이 다른 값을 바꿔도 남는다.
	unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
	}
	gl.set_device_texture_sampler(texture, &SamplerDescriptor { is_minify_linear: true, mipmap: MipmapFilter::None, compare: None, maximum_anisotropy: 1000.0, level_range: SamplerDescriptor::ALL_LEVELS, lod_range: SamplerDescriptor::ALL_LODS, ..sampler });
	check_state(&gl, "샘플러 바꾸기");
	assert_eq!(read_lods(), SamplerDescriptor::ALL_LODS);
	assert_eq!(read_all(), [glow::LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE, glow::REPEAT, glow::REPEAT, glow::NONE, glow::LEQUAL, 0, 1000]);
	assert_eq!(read_anisotropy(), maximum_anisotropy, "기기 한도로 자른다");
	gl.set_device_texture_sampler(texture, &SamplerDescriptor { maximum_anisotropy: 0.0, ..NEAREST_SAMPLER });
	assert_eq!((read(glow::TEXTURE_WRAP_S), read_anisotropy()), (glow::CLAMP_TO_EDGE, 1.0), "끈 이방성은 1 이다");

	// 따로 묶는 샘플러.
	let raw = gl.read_opengl("raw");
	let sampler_handle = gl.create_device_sampler(&sampler).expect("샘플러");
	let read_sampler = |parameter: u32| unsafe { raw.get_sampler_parameter_i32(sampler_handle, parameter) } as u32;
	assert_eq!([glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER, glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T, glow::TEXTURE_WRAP_R, glow::TEXTURE_COMPARE_MODE, glow::TEXTURE_COMPARE_FUNC].map(read_sampler), [glow::NEAREST_MIPMAP_LINEAR, glow::LINEAR, glow::MIRRORED_REPEAT, glow::REPEAT, glow::CLAMP_TO_EDGE, glow::COMPARE_REF_TO_TEXTURE, glow::GEQUAL]);
	assert_eq!([glow::TEXTURE_MAX_ANISOTROPY_EXT, glow::TEXTURE_MIN_LOD, glow::TEXTURE_MAX_LOD].map(|parameter| unsafe { raw.get_sampler_parameter_f32(sampler_handle, parameter) }), [2.5, 0.5, 2.25]);
	gl.delete_device_sampler(sampler_handle);
	check_state(&gl, "샘플러 객체");
	unsafe {
		raw.bind_sampler(0, Some(sampler_handle));
		assert_eq!(raw.get_error(), glow::INVALID_OPERATION, "지운 샘플러는 묶이지 않는다");
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 게임이 GL 로 지은 텍스처는 2D 한 장으로 보고 샘플러를 모두 건다. 이름을 다시 받으면 앞의 기억이 남지 않는다.
//==============================================================================
#[test]
fn outside_textures_and_reused_names_use_the_right_target() {
	let gl = create_context();
	unsafe {
		// 게임이 지은 2D 텍스처. (알리지 않아도 2D 로 본다)
		let texture = gl.create_texture().expect("텍스처");
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 2, 2, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.set_device_texture_sampler(texture, &NEAREST_SAMPLER);
		check_state(&gl, "게임의 텍스처");
		assert_eq!([glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER, glow::TEXTURE_WRAP_S].map(|parameter| read_parameter(&gl, glow::TEXTURE_2D, texture, parameter)), [glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE]);
		gl.delete_texture(texture);
	}
	// 큐브의 밉맵.
	let image: &[u8] = &[60; 16];
	let cube = gl.create_device_texture(&TextureDescriptor {
		shape: TextureShape::Cube,
		level_count: 2,
		usage: TextureUsage { is_sampled: true, is_mipmap_generated: true, ..TextureUsage::default() },
		initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[image; 6] }),
		..TextureDescriptor::new_plane("큐브", TextureFormat::Rgba8Unorm, [2, 2], NEAREST_SAMPLER)
	}).expect("큐브");
	gl.generate_device_texture_mipmap(cube);
	check_state(&gl, "큐브의 밉맵");
	assert_eq!(read_image(&gl, glow::TEXTURE_CUBE_MAP, cube, glow::TEXTURE_CUBE_MAP_NEGATIVE_Z, 1, (glow::RGBA, glow::UNSIGNED_BYTE), 4), [60; 4]);
	gl.delete_device_texture(cube);
	// 지운 이름을 다시 받아도 새 꼴이다. (데스크탑 GL 은 지운 이름을 다시 준다)
	for shape in [TextureShape::Cube, TextureShape::Flat, TextureShape::Array(2), TextureShape::Volume(2), TextureShape::Flat] {
		let texture = gl.create_device_texture(&TextureDescriptor { shape, ..TextureDescriptor::new_plane("이름", TextureFormat::Rgba8Unorm, [2, 2], NEAREST_SAMPLER) }).expect("텍스처");
		gl.set_device_texture_sampler(texture, &SamplerDescriptor { is_magnify_linear: true, ..NEAREST_SAMPLER });
		check_state(&gl, "다시 받은 이름");
		gl.delete_device_texture(texture);
		check_state(&gl, "지운 이름");
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 활성 유닛을 모를 때도 어긋나지 않고, 짓는 동안 다른 유닛의 묶음을 건드리지 않는다.
//==============================================================================
#[test]
fn state_cache_follows_device_bindings() {
	let gl = create_context();
	let create = || gl.create_device_texture(&TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [2, 2], NEAREST_SAMPLER)).expect("텍스처");
	let first = create();
	assert!(glstatecache::is_texture_bound(&gl, glow::TEXTURE2, glow::TEXTURE_2D, Some(first)));
	unsafe {
		gl.active_texture(glow::TEXTURE5);
	}
	let second = create();
	assert!(glstatecache::is_texture_bound(&gl, glow::TEXTURE2, glow::TEXTURE_2D, Some(first)) && glstatecache::is_texture_bound(&gl, glow::TEXTURE5, glow::TEXTURE_2D, Some(second)));
	check_state(&gl, "두 유닛");
	gl.delete_device_texture(second);
	assert!(glstatecache::is_texture_bound(&gl, glow::TEXTURE5, glow::TEXTURE_2D, None));
	// 기억을 모두 잊은 뒤. (활성 유닛을 GL 에 묻지 않고 그 대상의 기억을 비운다)
	glstatecache::reset(&gl);
	let third = create();
	assert!(!glstatecache::is_texture_bound(&gl, glow::TEXTURE5, glow::TEXTURE_2D, Some(third)));
	check_state(&gl, "잊은 뒤");
	assert_eq!(unsafe { gl.get_parameter_texture(glow::TEXTURE_BINDING_2D) }, Some(third));
	gl.write_device_texture(first, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [2, 2] }, TextureFormat::Rgba8Unorm, &[7; 16], 8);
	assert_eq!(unsafe { gl.get_parameter_texture(glow::TEXTURE_BINDING_2D) }, Some(first));
	check_state(&gl, "쓴 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 굳힌 저장소는 모든 단계의 자리가 있고 온전한 텍스처다. 압축 형식도 빈 채로 짓고 단계마다 줄 띠를 쓴다.
//==============================================================================
#[test]
fn immutable_storage_holds_empty_levels() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let sampler = SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat);
	let texture = gl.create_device_texture(&TextureDescriptor { level_count: 3, is_storage_immutable: true, ..TextureDescriptor::new_plane("저장소", TextureFormat::Rgba8UnormSrgb, [16, 8], sampler) }).expect("텍스처");
	let read_size = |level: i32| unsafe { (raw.get_tex_level_parameter_i32(glow::TEXTURE_2D, level, glow::TEXTURE_WIDTH), raw.get_tex_level_parameter_i32(glow::TEXTURE_2D, level, glow::TEXTURE_HEIGHT)) };
	assert_eq!([0, 1, 2, 3].map(read_size), [(16, 8), (8, 4), (4, 2), (0, 0)]);
	// 맥의 GL 4.1 에는 glTexStorage 가 없어 읽을 끝을 알려 둔다. 처음 단계만 바꿔도 끝은 그대로다.
	assert_eq!(read_parameter(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_MAX_LEVEL), 2);
	gl.set_device_texture_sampler(texture, &SamplerDescriptor { level_range: [1, u8::MAX], ..sampler });
	assert_eq!([glow::TEXTURE_BASE_LEVEL, glow::TEXTURE_MAX_LEVEL].map(|parameter| read_parameter(&gl, glow::TEXTURE_2D, texture, parameter)), [1, 2]);
	check_state(&gl, "굳힌 저장소");

	let format = TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, ColorSpace::Gamma);
	assert!(gl.read_format_support(format).is_sampled, "맥의 GL 은 BC1 을 받는다");
	let texture = gl.create_device_texture(&TextureDescriptor { level_count: 2, is_storage_immutable: true, ..TextureDescriptor::new_plane("압축", format, [8, 8], sampler) }).expect("압축 텍스처");
	let red = build_solid_block(CompressedTextureFormat::Bc1Rgb, [255, 0, 0, 255]);
	let blue = build_solid_block(CompressedTextureFormat::Bc1Rgb, [0, 0, 255, 255]);
	gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [8, 4] }, format, &red.repeat(2), 16);
	gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 4], size: [8, 4] }, format, &blue.repeat(2), 16);
	gl.write_device_texture(texture, &TextureRegion { level: 1, layer: 0, origin: [0, 0], size: [4, 4] }, format, &blue, 8);
	check_state(&gl, "압축 띠");
	let pixels = read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 0, (glow::RGBA, glow::UNSIGNED_BYTE), 8 * 8 * 4);
	assert_eq!((&pixels[..4], &pixels[7 * 32..7 * 32 + 4]), (&[255u8, 0, 0, 255][..], &[0u8, 0, 255, 255][..]));
	assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, 1, (glow::RGBA, glow::UNSIGNED_BYTE), 4 * 4 * 4)[..4], [0, 0, 255, 255]);
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 압축 텍스처 파일의 모든 단계가 새 텍스처와 게임이 묶은 텍스처에 같게 들고, 거르기는 짓는 쪽만 건다.
//==============================================================================
#[test]
fn compressed_files_fill_new_and_bound_textures() {
	let gl = create_context();
	let format = CompressedTextureFormat::Bc1Rgb;
	let color_list = [[255, 0, 0, 255], [0, 255, 0, 255]];
	let file = build_ktx2(format, 8, 8, &build_solid_levels(format, 8, 8, &color_list), &FileOptions::default());
	let compressed_texture = CompressedTexture::create_from_bytes(&file).expect("KTX2");
	let created = compressed_texture.create_texture(&gl, false, NEAREST_SAMPLER).expect("새 텍스처");
	check_state(&gl, "새 텍스처");
	let bound = unsafe {
		let texture = gl.create_texture().expect("게임의 텍스처");
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		texture
	};
	compressed_texture.upload_to_bound_texture(&gl, true).expect("묶은 텍스처");
	check_state(&gl, "묶은 텍스처");
	for (texture, minify_filter) in [(created, glow::NEAREST), (bound, glow::NEAREST_MIPMAP_LINEAR)] {
		assert_eq!([glow::TEXTURE_MAX_LEVEL, glow::TEXTURE_MIN_FILTER].map(|parameter| read_parameter(&gl, glow::TEXTURE_2D, texture, parameter)), [1, minify_filter]);
		for (level, color) in color_list.iter().enumerate() {
			assert_eq!(read_image(&gl, glow::TEXTURE_2D, texture, glow::TEXTURE_2D, level as u32, (glow::RGBA, glow::UNSIGNED_BYTE), 256 >> (level * 2))[..4], *color, "{} 단계", level);
		}
	}
	let read_internal_format = |texture: GlTexture| unsafe {
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.read_opengl("raw").get_tex_level_parameter_i32(glow::TEXTURE_2D, 0, glow::TEXTURE_INTERNAL_FORMAT) as u32
	};
	assert_eq!((read_internal_format(created), read_internal_format(bound)), (0x83F0, 0x8C4C));
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 세 채널 반 정밀도 실수의 3D 텍스처는 세 채널 32 비트 실수 바이트를 그대로 받는다. (3D 색 조회표, GL 로 바로 올린 것과 텍셀까지 같다)
/// - 세 채널 32 비트 실수는 올리는 바이트의 형식으로만 쓴다. 그 형식의 텍스처는 짓지 않는다.
//==============================================================================
#[test]
fn volume_accepts_three_channel_float_bytes() {
	let gl = create_context();
	const SIZE: usize = 5;
	let values: Vec<f32> = (0..SIZE * SIZE * SIZE * 3).map(|index| index as f32 * 0.0137 - 0.5).collect();
	let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_ne_bytes()).collect();
	let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
	let descriptor = TextureDescriptor { shape: TextureShape::Volume(SIZE as u32), ..TextureDescriptor::new_plane("조회표", TextureFormat::Rgb16Float, [SIZE as u32; 2], sampler) };
	let texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgb32Float, image_list: &[&bytes] }), ..descriptor }).expect("텍스처");
	check_state(&gl, "세 채널 실수");
	let read_half_floats = |texture: GlTexture| read_image(&gl, glow::TEXTURE_3D, texture, glow::TEXTURE_3D, 0, (glow::RGB, glow::HALF_FLOAT), SIZE * SIZE * SIZE * 6);
	let outside_texture = unsafe {
		let outside_texture = gl.create_texture().expect("텍스처");
		gl.bind_texture(glow::TEXTURE_3D, Some(outside_texture));
		gl.tex_image_3d(glow::TEXTURE_3D, 0, glow::RGB16F as i32, SIZE as i32, SIZE as i32, SIZE as i32, 0, glow::RGB, glow::FLOAT, glow::PixelUnpackData::Slice(Some(&bytes)));
		outside_texture
	};
	assert_eq!(read_half_floats(texture), read_half_floats(outside_texture));
	assert_eq!(read_parameter(&gl, glow::TEXTURE_3D, texture, glow::TEXTURE_WRAP_R), glow::CLAMP_TO_EDGE);
	assert_eq!(unsafe { gl.read_opengl("raw").get_tex_level_parameter_i32(glow::TEXTURE_3D, 0, glow::TEXTURE_INTERNAL_FORMAT) } as u32, glow::RGB16F);
	assert!(gl.create_device_texture(&TextureDescriptor { format: TextureFormat::Rgb32Float, ..descriptor }).is_err_and(|error| error.contains("장치에 없습니다")));
	assert_eq!(gl.read_format_support(TextureFormat::Rgb32Float), FormatSupport::default());
	assert!(gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgb32Float, image_list: &[&bytes[4..]] }), ..descriptor }).is_err_and(|error| error.contains("바이트가 모자랍니다")));
	check_state(&gl, "세 채널 실수 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// GPU 메모리 셈이 지은 단계와 밉맵, 지운 것을 따라간다.
//==============================================================================
#[test]
fn memory_tracker_counts_device_textures() {
	let gl = create_context();
	crate::core::gpumemorytracker::enable();
	let read_bytes = || crate::core::gpumemorytracker::read_usage(0).total_bytes;
	let base_bytes = read_bytes();
	let pixels = vec![0u8; 8 * 8 * 4];
	let texture = gl.create_device_texture(&TextureDescriptor {
		level_count: 4,
		usage: TextureUsage { is_sampled: true, is_mipmap_generated: true, ..TextureUsage::default() },
		initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&pixels] }),
		..TextureDescriptor::new_plane("셈", TextureFormat::Rgba8Unorm, [8, 8], NEAREST_SAMPLER)
	}).expect("텍스처");
	assert_eq!(read_bytes() - base_bytes, 256);
	gl.generate_device_texture_mipmap(texture);
	assert_eq!(read_bytes() - base_bytes, 256 + 64 + 16 + 4);
	let cube = gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Cube, level_count: 2, is_storage_immutable: true, ..TextureDescriptor::new_plane("큐브", TextureFormat::Rgba16Float, [4, 4], NEAREST_SAMPLER) }).expect("큐브");
	assert_eq!(read_bytes() - base_bytes, 340 + 6 * (16 + 4) * 8);
	gl.delete_device_texture(texture);
	gl.delete_device_texture(cube);
	assert_eq!(read_bytes(), base_bytes);
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 지을 수 없는 것은 까닭을 담은 오류로 끝난다. (모자란 바이트를 GL 에 넘기지 않는다)
//==============================================================================
#[test]
fn impossible_textures_end_with_clear_errors() {
	let gl = create_context();
	let format = TextureFormat::Rgba8Unorm;
	let descriptor = TextureDescriptor::new_plane("시험", format, [4, 4], NEAREST_SAMPLER);
	let error = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format, image_list: &[&[0; 60]] }), ..descriptor }).expect_err("바이트가 모자란다");
	assert_eq!(error, "GraphicsDevice::create_texture: '시험' 의 0 단계 바이트가 모자랍니다. (4 x 4 x 1 에 64 바이트, 받은 것 60 바이트)");
	assert!(gl.create_device_texture(&TextureDescriptor { sample_count: 4, ..descriptor }).is_err_and(|error| error.contains("표본이 4 개")));
	let format = TextureFormat::Compressed(CompressedTextureFormat::Bc5, ColorSpace::Linear);
	assert!(gl.create_device_texture(&TextureDescriptor { format, ..descriptor }).is_err_and(|error| error.contains("장치에 없습니다")));
	let texture = gl.create_device_texture(&descriptor).expect("텍스처");
	let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] }, TextureFormat::Rgba8Unorm, &[0; 60], 16)));
	assert!(result.is_err(), "모자란 바이트를 쓰면 멈춘다");
	check_state(&gl, "오류 뒤");
	glstatecache::set_check_enabled(false);
}
