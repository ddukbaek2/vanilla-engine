//==============================================================================
//! 자원의 시험. (텍스처, 샘플러, 밉맵, 버퍼, 정점 묶음, 표면과 판을 두 장치로 그려 견준다)
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::painter::*;
use common::*;
use vanilla::core::colorspace::ColorSpace;
use vanilla::core::compressedtexture::CompressedTextureFormat;
use vanilla::core::graphicsdevice::*;
use vanilla::graphics3d::stencilstate::CompareFunction;

/// 판의 한 변.
const SIZE: u32 = 32;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];

//==============================================================================
/// 규칙 있는 바이트. (0 단계의 색)
//==============================================================================
fn build_bytes(count: usize, seed: usize) -> Vec<u8> {
	(0..count).map(|index| (30 + (index * 67 + seed * 101) % 200) as u8).collect()
}

//==============================================================================
/// 가까운 텍셀로 멈추는 샘플러.
//==============================================================================
fn create_nearest() -> SamplerDescriptor {
	SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge)
}

//==============================================================================
/// 2D 텍스처 하나를 판에 펴 그려 담기.
//==============================================================================
fn paint_plane(painter: &Painter, album: &Album, name: &str, target: RenderTargetHandle, texture: TextureHandle, coordinate_transform: [f32; 4]) {
	painter.paint(&Paint { fragment_source: PLANE_SOURCE, texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("coordinateTransform", coordinate_transform)], ..painter.describe(target, [SIZE, SIZE]) });
	album.take(painter.device, name, Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
}

//==============================================================================
/// 형식마다 올린 바이트를 셰이더가 GL 과 같게 읽는다.
//==============================================================================
#[test]
fn texture_formats_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let float_bytes = |count: usize| -> Vec<u8> { (0..count).flat_map(|index| ((index * 37 % 64) as f32 / 63.0).to_le_bytes()).collect() };
		let half_bytes: Vec<u8> = (0..64).flat_map(|index| [0u16, 0x3800, 0x3C00, 0x3400, 0x2E66, 0x3A66][index % 6].to_le_bytes()).collect();
		let format_list: Vec<(&str, TextureFormat, TextureFormat, Vec<u8>)> = vec![
			("R8Unorm", TextureFormat::R8Unorm, TextureFormat::R8Unorm, build_bytes(16, 1)),
			("Rgba8Unorm", TextureFormat::Rgba8Unorm, TextureFormat::Rgba8Unorm, build_bytes(64, 2)),
			("Rgba8UnormSrgb", TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8UnormSrgb, build_bytes(64, 3)),
			("Rgb8Unorm", TextureFormat::Rgb8Unorm, TextureFormat::Rgb8Unorm, build_bytes(48, 4)),
			("Rgb10A2Unorm", TextureFormat::Rgb10A2Unorm, TextureFormat::Rgb10A2Unorm, build_bytes(64, 5)),
			("Rgba16Float", TextureFormat::Rgba16Float, TextureFormat::Rgba16Float, half_bytes[..128].to_vec()),
			("Rgba16Float 에 Rgba32Float", TextureFormat::Rgba16Float, TextureFormat::Rgba32Float, float_bytes(64)),
			("Rgb16Float", TextureFormat::Rgb16Float, TextureFormat::Rgb16Float, half_bytes[..96].to_vec()),
			("Rgb16Float 에 Rgb32Float", TextureFormat::Rgb16Float, TextureFormat::Rgb32Float, float_bytes(48)),
			("Rgba32Float", TextureFormat::Rgba32Float, TextureFormat::Rgba32Float, float_bytes(64)),
		];
		for (name, format, data_format, bytes) in &format_list {
			let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: *data_format, image_list: &[bytes] }), ..TextureDescriptor::new_plane(name, *format, [4, 4], create_nearest()) }).expect("텍스처");
			paint_plane(&painter, album, name, target, texture, [1.0, 1.0, 0.0, 0.0]);
			// 네모 하나를 행 사이에 빈틈을 두고 고친다.
			let row_byte_count = data_format.compute_row_byte_count(2);
			let padded_bytes = build_bytes((row_byte_count + 8) * 2, 9);
			let patch_bytes = if matches!(data_format, TextureFormat::Rgba32Float | TextureFormat::Rgb32Float) { (0..padded_bytes.len() / 4).flat_map(|index| (index as f32 / 20.0).to_le_bytes()).collect() } else if matches!(data_format, TextureFormat::Rgba16Float | TextureFormat::Rgb16Float) { half_bytes[..padded_bytes.len()].to_vec() } else { padded_bytes };
			device.write_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [1, 2], size: [2, 2] }, *data_format, &patch_bytes, row_byte_count + 8);
			paint_plane(&painter, album, &format!("{} 의 네모", name), target, texture, [1.0, 1.0, 0.0, 0.0]);
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 정수 텍스처와 깊이 텍스처를 셰이더가 GL 과 같게 읽는다.
//==============================================================================
#[test]
fn integer_and_depth_textures_match_opengl() {
	let integer_source = "#version 300 es
precision highp float;
precision highp usampler2D;
in vec4 color;
in vec3 coordinate;
uniform usampler2D image;
out vec4 outputColor;
void main() {
	uvec4 value = texelFetch(image, ivec2(coordinate.xy * 4.0), 0);
	outputColor = vec4(float(value.x % 251u), float(value.y % 241u), float(value.z % 239u), float(value.w % 233u)) / 255.0;
}
";
	let depth_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D image;
out vec4 outputColor;
void main() {
	outputColor = vec4(texture(image, coordinate.xy).r, 0.0, 0.0, 1.0);
}
";
	let shadow_source = "#version 300 es
precision highp float;
precision highp sampler2DShadow;
in vec4 color;
in vec3 coordinate;
uniform sampler2DShadow image;
out vec4 outputColor;
void main() {
	outputColor = vec4(texture(image, vec3(coordinate.xy, 0.5)), textureLod(image, vec3(coordinate.xy, 0.25), 0.0), 0.0, 1.0);
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		for (name, format, channel_byte_count) in [("R8Uint", TextureFormat::R8Uint, 1), ("Rg16Uint", TextureFormat::Rg16Uint, 4), ("Rgba16Uint", TextureFormat::Rgba16Uint, 8)] {
			let bytes = build_bytes(16 * channel_byte_count, 11);
			let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format, image_list: &[&bytes] }), ..TextureDescriptor::new_plane(name, format, [4, 4], create_nearest()) }).expect("텍스처");
			painter.paint(&Paint { fragment_source: integer_source, texture_list: vec![("image", Some(texture), None)], ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, name, Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		let short_bytes: Vec<u8> = (0..16u32).flat_map(|index| ((index * 4369) as u16).to_le_bytes()).collect();
		let word_bytes: Vec<u8> = (0..16u32).flat_map(|index| ((index * 0x0011_1111) << 8 | index).to_le_bytes()).collect();
		for (name, format, bytes) in [("Depth16", TextureFormat::Depth16, &short_bytes), ("Depth24", TextureFormat::Depth24, &word_bytes), ("Depth24Stencil8", TextureFormat::Depth24Stencil8, &word_bytes)] {
			for (compare, is_linear) in [(None, false), (Some(CompareFunction::LessEqual), false), (Some(CompareFunction::LessEqual), true), (Some(CompareFunction::Greater), false)] {
				let sampler = SamplerDescriptor { compare, ..SamplerDescriptor::new(is_linear, MipmapFilter::None, WrapMode::ClampToEdge) };
				let texture = device.create_texture(&TextureDescriptor { usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: false }, initial_data: Some(TextureData { format, image_list: &[bytes] }), ..TextureDescriptor::new_plane(name, format, [4, 4], sampler) }).expect("텍스처");
				painter.paint(&Paint { fragment_source: if compare.is_some() { shadow_source } else { depth_source }, texture_list: vec![("image", Some(texture), None)], ..painter.describe(target, [SIZE, SIZE]) });
				album.take(device, format!("{} {:?} 선형 {}", name, compare, is_linear), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 샘플러의 값마다 GL 과 같게 읽는다. (감싸기, 거르기, 밉 단계의 범위, 자르는 값, 이방성, 따로 거는 샘플러)
//==============================================================================
#[test]
fn samplers_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let level_list: Vec<Vec<u8>> = (0..4).map(|level| build_bytes(((8usize >> level).max(1)).pow(2) * 4, 20 + level)).collect();
		let image_list: Vec<&[u8]> = level_list.iter().map(Vec::as_slice).collect();
		let texture = device.create_texture(&TextureDescriptor { level_count: 4, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &image_list }), ..TextureDescriptor::new_plane("단계 넷", TextureFormat::Rgba8Unorm, [8, 8], create_nearest()) }).expect("텍스처");
		let base = SamplerDescriptor::new(false, MipmapFilter::Nearest, WrapMode::Repeat);
		let wide = [2.7, 2.3, -0.6, -0.8];
		let small = [9.0, 9.0, 0.0, 0.0];
		let sampler_list: Vec<(&str, SamplerDescriptor, [f32; 4])> = vec![
			("되풀이", base, wide),
			("뒤집어 되풀이", SamplerDescriptor { wrap: [WrapMode::MirroredRepeat; 3], ..base }, wide),
			("가로만 멈춤", SamplerDescriptor { wrap: [WrapMode::ClampToEdge, WrapMode::Repeat, WrapMode::Repeat], ..base }, wide),
			("늘리기만 선형", SamplerDescriptor { is_magnify_linear: true, ..base }, [1.0, 1.0, 0.0, 0.0]),
			("줄이기만 선형", SamplerDescriptor { is_minify_linear: true, ..base }, small),
			("밉 선형", SamplerDescriptor { is_minify_linear: true, mipmap: MipmapFilter::Linear, ..base }, [6.0, 6.0, 0.0, 0.0]),
			("밉 없음", SamplerDescriptor { mipmap: MipmapFilter::None, ..base }, small),
			("단계 1 부터", SamplerDescriptor { level_range: [1, u8::MAX], ..base }, [1.0, 1.0, 0.0, 0.0]),
			("단계 2 만", SamplerDescriptor { level_range: [2, 2], ..base }, small),
			("가장 작은 값 2", SamplerDescriptor { lod_range: [2.0, 1000.0], ..base }, [1.0, 1.0, 0.0, 0.0]),
			("가장 큰 값 1", SamplerDescriptor { lod_range: [-1000.0, 1.0], ..base }, [30.0, 30.0, 0.0, 0.0]),
			("단계 1 부터 가장 작은 값 1", SamplerDescriptor { level_range: [1, 3], lod_range: [1.0, 2.0], ..base }, [1.0, 1.0, 0.0, 0.0]),
		];
		for (name, sampler, transform) in &sampler_list {
			device.set_texture_sampler(texture, sampler);
			paint_plane(&painter, album, name, target, texture, *transform);
		}
		// 따로 거는 샘플러가 텍스처에 붙은 것을 이긴다.
		device.set_texture_sampler(texture, &base);
		let sampler = device.create_sampler(&SamplerDescriptor { is_magnify_linear: true, wrap: [WrapMode::MirroredRepeat; 3], ..base }).expect("샘플러");
		let paint = Paint { fragment_source: PLANE_SOURCE, texture_list: vec![("image", Some(texture), Some(sampler))], uniform_list: vec![("coordinateTransform", [2.0, 2.0, -0.5, -0.5])], ..painter.describe(target, [SIZE, SIZE]) };
		painter.paint(&paint);
		album.take(device, "따로 거는 샘플러", Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		device.delete_sampler(sampler);
		// 패스 가운데에 샘플러를 고치면 다음 그리기부터 듣는다.
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		painter.paint_in_pass(&Paint { texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("transform", [0.5, 1.0, -0.5, 0.0])], ..painter.describe(target, [SIZE, SIZE]) }.with_plane());
		device.set_texture_sampler(texture, &SamplerDescriptor { level_range: [2, 2], ..base });
		painter.paint_in_pass(&Paint { texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("transform", [0.5, 1.0, 0.5, 0.0])], ..painter.describe(target, [SIZE, SIZE]) }.with_plane());
		// 텍스처를 다시 고르지 않아도 듣는다.
		device.set_texture_sampler(texture, &SamplerDescriptor { level_range: [1, 1], is_magnify_linear: true, ..base });
		device.set_viewport([0, 0, 16, 16]);
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		device.end_pass();
		album.take(device, "패스 가운데의 샘플러", Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		device.end_frame().expect("프레임");
	});
}

/// 텍스처를 읽는 셰이더로 바꾸기.
trait WithPlane {
	fn with_plane(self) -> Self;
}

impl WithPlane for Paint<'static> {
	//==============================================================================
	/// 조각 셰이더를 2D 텍스처의 것으로.
	//==============================================================================
	fn with_plane(self) -> Paint<'static> {
		Paint { fragment_source: PLANE_SOURCE, ..self }
	}
}

//==============================================================================
/// 큐브, 배열, 3D 텍스처의 올리기와 읽기와 밉맵.
//==============================================================================
#[test]
fn layered_textures_and_mipmaps_match_opengl() {
	let cube_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform samplerCube image;
uniform vec4 choice;
out vec4 outputColor;
void main() {
	vec2 place = coordinate.xy * 2.0 - 1.0;
	vec3 direction = choice.x < 1.5 ? vec3(place, choice.x < 0.5 ? 1.0 : -1.0) : (choice.x < 3.5 ? vec3(choice.x < 2.5 ? 1.0 : -1.0, place) : vec3(place.x, choice.x < 4.5 ? 1.0 : -1.0, place.y));
	outputColor = textureLod(image, direction, choice.y);
}
";
	let array_source = "#version 300 es
precision highp float;
precision highp sampler2DArray;
in vec4 color;
in vec3 coordinate;
uniform sampler2DArray image;
uniform vec4 choice;
out vec4 outputColor;
void main() {
	outputColor = textureLod(image, vec3(coordinate.xy, choice.x), choice.y);
}
";
	let volume_source = "#version 300 es
precision highp float;
precision highp sampler3D;
in vec4 color;
in vec3 coordinate;
uniform sampler3D image;
uniform vec4 choice;
out vec4 outputColor;
void main() {
	outputColor = textureLod(image, vec3(coordinate.xy, choice.x), choice.y);
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let sampler = SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::ClampToEdge);
		let usage = TextureUsage { is_sampled: true, is_render_target: false, is_copied: false, is_mipmap_generated: true };
		for (name, format, data_format) in [("Rgba8Unorm", TextureFormat::Rgba8Unorm, TextureFormat::Rgba8Unorm), ("Rgba8UnormSrgb", TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8UnormSrgb), ("Rgb8Unorm", TextureFormat::Rgb8Unorm, TextureFormat::Rgb8Unorm), ("Rgba16Float", TextureFormat::Rgba16Float, TextureFormat::Rgba32Float)] {
			let texel_byte_count = data_format.read_block_size().2 as usize;
			let build = |texel_count: usize, seed: usize| -> Vec<u8> {
				if data_format == TextureFormat::Rgba32Float {
					return (0..texel_count * 4).flat_map(|index| (((index * 29 + seed * 7) % 50) as f32 / 49.0).to_le_bytes()).collect();
				}
				build_bytes(texel_count * texel_byte_count, seed)
			};
			let mipmapped = |shape: TextureShape| TextureDescriptor { shape, level_count: 4, usage, ..TextureDescriptor::new_plane(name, format, [8, 8], sampler) };
			let plane_bytes = build(64, 31);
			let plane = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: data_format, image_list: &[&plane_bytes] }), ..mipmapped(TextureShape::Flat) }).expect("텍스처");
			device.generate_mipmap(plane);
			for scale in [1.0, 4.1, 8.3, 17.0] {
				paint_plane(&painter, album, &format!("{} 밉 x{}", name, scale), target, plane, [scale, scale, 0.0, 0.0]);
			}
			let face_list: Vec<Vec<u8>> = (0..6).map(|face| build(64, 40 + face)).collect();
			let image_list: Vec<&[u8]> = face_list.iter().map(Vec::as_slice).collect();
			let cube = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: data_format, image_list: &image_list }), ..mipmapped(TextureShape::Cube) }).expect("텍스처");
			device.generate_mipmap(cube);
			for (face, level) in [(0.0, 0.0), (1.0, 0.0), (2.0, 1.0), (3.0, 0.0), (4.0, 0.0), (5.0, 2.0)] {
				painter.paint(&Paint { fragment_source: cube_source, texture_list: vec![("image", Some(cube), None)], uniform_list: vec![("choice", [face, level, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
				album.take(device, format!("{} 큐브 {} 단계 {}", name, face, level), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
			let layered_bytes = build(64 * 4, 50);
			for (shape_name, shape, fragment_source, choice_list) in [("배열", TextureShape::Array(4), array_source, [[2.0, 0.0, 0.0, 0.0], [3.0, 1.0, 0.0, 0.0]]), ("3D", TextureShape::Volume(4), volume_source, [[0.4, 0.0, 0.0, 0.0], [0.7, 1.0, 0.0, 0.0]])] {
				let texture = device.create_texture(&TextureDescriptor { level_count: 3, initial_data: Some(TextureData { format: data_format, image_list: &[&layered_bytes] }), ..mipmapped(shape) }).expect("텍스처");
				let patch = build(4, 60);
				device.write_texture(texture, &TextureRegion { level: 0, layer: 2, origin: [3, 1], size: [2, 2] }, data_format, &patch, data_format.compute_row_byte_count(2));
				device.generate_mipmap(texture);
				for choice in choice_list {
					painter.paint(&Paint { fragment_source, texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("choice", choice)], ..painter.describe(target, [SIZE, SIZE]) });
					album.take(device, format!("{} {} {:?}", name, shape_name, choice), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
				}
			}
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 압축 텍스처. (GL 이 받는 것만 견준다, 맥의 GL 은 BC 의 일부만 받는다)
//==============================================================================
#[test]
fn compressed_textures_match_opengl() {
	let opengl = gldevice::GlDevice::new(create_opengl());
	let metal = create_bare_metal();
	let format_list: Vec<TextureFormat> = [CompressedTextureFormat::Bc1Rgb, CompressedTextureFormat::Bc1Rgba, CompressedTextureFormat::Bc3, CompressedTextureFormat::Bc4, CompressedTextureFormat::Bc5, CompressedTextureFormat::Bc7, CompressedTextureFormat::Etc2Rgb8, CompressedTextureFormat::Etc2Rgba8, CompressedTextureFormat::Astc4x4, CompressedTextureFormat::Astc6x6, CompressedTextureFormat::Astc8x8].into_iter().flat_map(|format| [TextureFormat::Compressed(format, ColorSpace::Gamma), TextureFormat::Compressed(format, ColorSpace::Linear)]).collect();
	let shared_list: Vec<TextureFormat> = format_list.iter().copied().filter(|format| opengl.read_format_support(*format).is_sampled && metal.read_format_support(*format).is_sampled).collect();
	println!("Metal 이 받는 압축 형식 {:?}", format_list.iter().filter(|format| metal.read_format_support(**format).is_sampled).collect::<Vec<_>>());
	println!("두 장치가 받는 압축 형식 {:?}", shared_list);
	drop(opengl);
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		for format in &shared_list {
			let bytes = build_bytes(format.compute_row_byte_count(8) * format.compute_row_count(8), 70);
			let small_bytes = build_bytes(format.compute_row_byte_count(4) * format.compute_row_count(4), 71);
			let texture = device.create_texture(&TextureDescriptor { level_count: 2, initial_data: Some(TextureData { format: *format, image_list: &[&bytes, &small_bytes] }), ..TextureDescriptor::new_plane("압축", *format, [8, 8], SamplerDescriptor { level_range: [0, 1], ..SamplerDescriptor::new(false, MipmapFilter::Nearest, WrapMode::ClampToEdge) }) }).expect("텍스처");
			paint_plane(&painter, album, &format!("{:?}", format), target, texture, [1.0, 1.0, 0.0, 0.0]);
			paint_plane(&painter, album, &format!("{:?} 1 단계", format), target, texture, [8.0, 8.0, 0.0, 0.0]);
			device.write_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [4, 0], size: [4, 4] }, *format, &small_bytes, format.compute_row_byte_count(4));
			paint_plane(&painter, album, &format!("{:?} 의 네모", format), target, texture, [1.0, 1.0, 0.0, 0.0]);
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 패스 가운데의 텍스처 쓰기. (아직 쓰지 않은 텍스처, 앞선 패스가 쓴 텍스처)
//==============================================================================
#[test]
fn texture_writes_inside_passes_keep_order() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let (other_target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let create = |seed: usize| device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&build_bytes(64, seed)] }), ..TextureDescriptor::new_plane("쓰기", TextureFormat::Rgba8Unorm, [4, 4], create_nearest()) }).expect("텍스처");
		let (first, second) = (create(1), create(2));
		let region = TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] };
		for frame in 0..3usize {
			device.begin_frame([SIZE, SIZE]).expect("프레임");
			// 첫 패스가 first 를 읽고, 둘째 패스 가운데에서 first 와 second 를 고친다.
			painter.paint(&Paint { texture_list: vec![("image", Some(first), None)], ..painter.describe(other_target, [SIZE, SIZE]) }.with_plane());
			painter.begin_pass(Some(target), LoadAction::Clear, [0.1, 0.2, 0.3, 1.0]);
			painter.paint_in_pass(&Paint { uniform_list: vec![("transform", [0.3, 0.3, -0.6, -0.6])], ..painter.describe(target, [SIZE, SIZE]) });
			device.write_texture(second, &region, TextureFormat::Rgba8Unorm, &build_bytes(64, 3 + frame), 16);
			painter.paint_in_pass(&Paint { texture_list: vec![("image", Some(second), None)], uniform_list: vec![("transform", [0.4, 0.4, 0.5, 0.5])], ..painter.describe(target, [SIZE, SIZE]) }.with_plane());
			device.write_texture(first, &region, TextureFormat::Rgba8Unorm, &build_bytes(64, 13 + frame), 16);
			device.write_texture(first, &TextureRegion { origin: [1, 1], size: [1, 1], ..region }, TextureFormat::Rgba8Unorm, &[255, 0, 0, 255], 4);
			painter.paint_in_pass(&Paint { texture_list: vec![("image", Some(first), None)], uniform_list: vec![("transform", [0.4, 0.4, -0.5, 0.5])], ..painter.describe(target, [SIZE, SIZE]) }.with_plane());
			device.end_pass();
			album.take(device, format!("프레임 {} 앞 패스", frame), Some(other_target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			album.take(device, format!("프레임 {} 패스 가운데의 쓰기", frame), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			device.end_frame().expect("프레임");
		}
	});
}

//==============================================================================
/// 버퍼 쓰기. (앞서 맡긴 그리기는 쓰기 전의 내용을 읽는다, 일부 고치기와 크기 바꾸기와 되읽기)
//==============================================================================
#[test]
fn buffer_writes_between_draws_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let program = painter.open_program(VERTEX_SOURCE, COLOR_SOURCE);
		let location = device.find_uniform(program, "transform").expect("유니폼");
		let buffer_list: Vec<BufferHandle> = [BufferUpdate::Rarely, BufferUpdate::Sometimes, BufferUpdate::EveryFrame, BufferUpdate::Cycled].iter().map(|update| device.create_buffer(&BufferDescriptor::new_empty("정점", BufferKind::Vertex, *update, 28 * 6)).expect("버퍼")).collect();
		let input_list: Vec<VertexInputHandle> = buffer_list.iter().map(|buffer| {
			let mut builder = VertexInputBuilder::new();
			builder.add_buffer(*buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
			device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
		}).collect();
		for frame in 0..4usize {
			device.begin_frame([SIZE, SIZE]).expect("프레임");
			painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
			device.set_viewport(FULL_RECT);
			for (index, (buffer, vertex_input)) in buffer_list.iter().zip(&input_list).enumerate() {
				device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(*vertex_input), state: create_state(), target: device.read_target_signature(Some(target)) }).expect("파이프라인");
				device.set_vertex_input(Some(*vertex_input));
				let bottom = index as f32 * 0.5 - 0.75;
				let shade = 0.25 + frame as f32 * 0.2;
				device.write_buffer(*buffer, 0, &to_bytes(&create_quad(0.0, [shade, 0.5, 0.25, 1.0])), true);
				device.write_uniform(program, &location, UniformValue::Float(4, &[0.2, 0.2, -0.7, bottom]));
				device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
				// 같은 버퍼의 한 정점만 고친다.
				device.write_buffer(*buffer, 28 * 2 + 12, &to_bytes(&[1.0, 1.0, 1.0, 1.0]), false);
				device.write_uniform(program, &location, UniformValue::Float(4, &[0.2, 0.2, 0.0, bottom]));
				device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
				// 크기가 다른 내용으로 바꾼다. (삼각형 하나)
				device.write_buffer(*buffer, 0, &to_bytes(&create_quad(0.0, [0.0, shade, 1.0, 1.0])[..21]), true);
				device.write_uniform(program, &location, UniformValue::Float(4, &[0.2, 0.2, 0.7, bottom]));
				device.draw(&DrawCall { is_indexed: false, first: 0, count: 3, instance_count: 1 });
			}
			device.end_pass();
			album.take(device, format!("프레임 {} 의 고친 정점", frame), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			for (index, buffer) in buffer_list.iter().enumerate() {
				album.note(format!("프레임 {} 버퍼 {} 되읽기", frame, index), device.read_buffer(*buffer).iter().map(|byte| f32::from(*byte)).collect());
			}
			device.end_frame().expect("프레임");
		}
		for buffer in buffer_list {
			device.delete_buffer(buffer);
		}
	});
}

//==============================================================================
/// 정점 묶음. (형식마다, 인스턴스, 고정 값, 뒤에 더한 칸, 시작 자리 옮기기, 색인 두 폭)
//==============================================================================
#[test]
fn vertex_inputs_match_opengl() {
	let vertex_source = "#version 300 es
layout(location = 0) in vec2 vertexPosition;
layout(location = 1) in vec4 jointNumbers;
layout(location = 2) in uvec4 jointIndices;
layout(location = 3) in vec4 packedColor;
layout(location = 4) in vec2 instanceShift;
layout(location = 5) in vec4 constantColor;
flat out vec4 fragmentColor;
void main() {
	vec4 joint = vec4(jointNumbers.x == 7.0 ? 1.0 : 0.0, jointNumbers.y == 65535.0 ? 1.0 : 0.0, jointNumbers.z / 1000.0, jointNumbers.w == 0.0 ? 1.0 : 0.0);
	vec4 index = vec4(jointIndices.x == 7u ? 1.0 : 0.0, jointIndices.y == 65535u ? 1.0 : 0.0, float(jointIndices.z) / 1000.0, 1.0);
	fragmentColor = joint * 0.25 + index * 0.25 + packedColor * 0.25 + constantColor * 0.25;
	gl_Position = vec4(vertexPosition + instanceShift, 0.0, 1.0);
}
";
	let fragment_source = "#version 300 es
precision highp float;
flat in vec4 fragmentColor;
out vec4 outputColor;
void main() {
	outputColor = fragmentColor;
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let program = painter.open_program(vertex_source, fragment_source);
		assert_eq!(device.list_integer_attributes(program), ["jointIndices"]);
		let mut vertex_bytes = Vec::new();
		for [x, y] in [[-0.9f32, -0.9], [-0.4, -0.9], [-0.9, -0.4], [-0.4, -0.4]] {
			vertex_bytes.extend(to_bytes(&[x, y]));
			for value in [7u16, 65535, 500, 0] {
				vertex_bytes.extend(value.to_le_bytes());
			}
			vertex_bytes.extend([255u8, 128, 64, 255]);
		}
		let create = |kind: BufferKind, bytes: &[u8]| device.create_buffer(&BufferDescriptor::new_filled("시험", kind, BufferUpdate::Rarely, bytes)).expect("버퍼");
		let vertex_buffer = create(BufferKind::Vertex, &vertex_bytes);
		let instance_buffer = create(BufferKind::Vertex, &to_bytes(&[0.0, 0.0, 0.6, 0.0, 0.0, 0.6, 0.6, 0.6, 1.2, 1.2]));
		let short_index = create(BufferKind::Index, &[0u16, 1, 2, 2, 1, 3, 1, 3, 0].iter().flat_map(|index| index.to_le_bytes()).collect::<Vec<u8>>());
		let wide_index = create(BufferKind::Index, &[0u32, 1, 2, 2, 1, 3, 1, 3, 0].iter().flat_map(|index| index.to_le_bytes()).collect::<Vec<u8>>());
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(vertex_buffer, 20, false, [(0, VertexFormat::Float2, 0), (1, VertexFormat::Uscaled16x4, 8), (2, VertexFormat::Uint16x4, 8), (3, VertexFormat::Unorm8x4, 16)]);
		builder.set_index(short_index, IndexFormat::Uint16);
		let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		let plain_layout = device.read_vertex_layout(vertex_input);
		let draw = |name: &str, constant: Option<[f32; 4]>, draw_call: DrawCall| {
			painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
			device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: device.read_target_signature(Some(target)) }).expect("파이프라인");
			device.set_vertex_input(Some(vertex_input));
			device.set_viewport(FULL_RECT);
			if let Some(constant) = constant {
				device.set_constant_attribute(5, constant);
				device.set_constant_attribute(4, [0.3, 0.2, 0.0, 1.0]);
			}
			device.draw(&draw_call);
			device.end_pass();
			album.take(device, name, Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		};
		draw("색인 없이", Some([1.0, 0.5, 0.25, 1.0]), DrawCall { is_indexed: false, first: 1, count: 3, instance_count: 1 });
		draw("16 비트 색인", Some([0.0, 0.5, 1.0, 1.0]), DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 1 });
		draw("16 비트 색인의 뒷부분", Some([0.0, 0.5, 1.0, 1.0]), DrawCall { is_indexed: true, first: 3, count: 6, instance_count: 1 });
		device.set_index_buffer(vertex_input, Some((wide_index, IndexFormat::Uint32)));
		draw("32 비트 색인", Some([1.0, 1.0, 1.0, 1.0]), DrawCall { is_indexed: true, first: 3, count: 3, instance_count: 1 });
		device.add_vertex_attributes(vertex_input, &VertexInputDescriptor { attributes: &[VertexAttribute { location: 4, buffer_slot: 0, format: VertexFormat::Float2, offset: 0 }], layouts: &[VertexBufferLayout { stride: 8, is_per_instance: true }], buffers: &[(instance_buffer, 0)], index: None });
		assert_ne!(device.read_vertex_layout(vertex_input), plain_layout);
		draw("인스턴스 넷", Some([1.0, 1.0, 1.0, 1.0]), DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 4 });
		device.set_vertex_buffer(vertex_input, 1, instance_buffer, 16);
		draw("시작 자리를 옮긴 인스턴스", Some([1.0, 1.0, 1.0, 1.0]), DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 2 });
		draw("그리지 않음", None, DrawCall { is_indexed: true, first: 0, count: 0, instance_count: 1 });
		draw("인스턴스 없음", None, DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 0 });
		device.delete_vertex_input(vertex_input);
		assert_eq!(device.read_vertex_layout(vertex_input), 0);
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 판에 붙이는 것. (큐브의 면, 배열의 층, 3D 의 깊이, 밉 단계, 색 판 여럿과 고르기, 정수 판, 세 채널 판)
//==============================================================================
#[test]
fn render_targets_match_opengl() {
	let several_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
layout(location = 0) out vec4 firstColor;
layout(location = 1) out vec4 secondColor;
layout(location = 2) out vec4 thirdColor;
void main() {
	firstColor = vec4(coordinate.xy, 0.0, 0.5);
	secondColor = vec4(coordinate.yx * 2.0, 0.25, 0.75);
	thirdColor = vec4(1.0 - coordinate.xy, 1.0, 0.25);
}
";
	let integer_source = "#version 300 es
precision highp float;
precision highp int;
in vec4 color;
in vec3 coordinate;
layout(location = 0) out uvec4 firstColor;
layout(location = 1) out vec4 secondColor;
void main() {
	firstColor = uvec4(coordinate.xy * 60000.0, 7u, 65535u);
	secondColor = color;
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let gradient: Vec<f32> = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].iter().flat_map(|[x, y]: &[f32; 2]| [*x, *y, 0.0, x * 0.5 + 0.5, y * 0.5 + 0.5, 0.5, 0.5]).collect();
		for (name, shape, layer_count) in [("큐브", TextureShape::Cube, 6), ("배열", TextureShape::Array(3), 3), ("3D", TextureShape::Volume(4), 4)] {
			let texture = device.create_texture(&TextureDescriptor { shape, level_count: 3, ..TextureDescriptor::new_target_plane(name, TextureFormat::Rgba8Unorm, [SIZE, SIZE], create_nearest()) }).expect("텍스처");
			let target = device.create_render_target(&RenderTargetDescriptor { label: name, colors: &[Some(RenderTargetAttachment::Texture(TextureView { texture, level: 0, layer: 0 }))], depth_stencil: None, resolve_source: None }).expect("판");
			for (level, layer) in [(0, 0), (0, layer_count - 1), (1, 1), (2, 0)] {
				let size = SIZE >> level;
				device.set_render_target_view(target, 0, Some(&TextureView { texture, level, layer }));
				painter.paint(&Paint { vertex_list: gradient.clone(), uniform_list: vec![("transform", [0.8 - layer as f32 * 0.1, 0.8, 0.1, -0.1])], ..painter.describe(target, [size, size]) });
			}
			for (level, layer) in [(0, 0), (0, layer_count - 1), (1, 1), (2, 0)] {
				let size = (SIZE >> level) as i32;
				device.set_render_target_view(target, 0, Some(&TextureView { texture, level, layer }));
				album.take(device, format!("{} 단계 {} 장 {}", name, level, layer), Some(target), 0, [0, 0, size, size], TextureFormat::Rgba8Unorm);
			}
			device.set_render_target_view(target, 0, None);
			assert!(device.check_render_target(target).is_err());
			assert_eq!(device.read_target_signature(Some(target)).colors[0], None);
			device.delete_render_target(target);
			device.delete_texture(texture);
		}
		let (several, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba8UnormSrgb], None);
		for color_attachment_mask in [0b111, 0b101, 0b010] {
			painter.paint(&Paint { fragment_source: several_source, clear_color: [0.2, 0.4, 0.6, 0.8], state: RenderState { color_attachment_mask, ..create_state() }, uniform_list: vec![("transform", [0.7, 0.7, 0.0, 0.0])], ..painter.describe(several, [SIZE, SIZE]) });
			album.take(device, format!("여러 색 판 {:03b} 첫째", color_attachment_mask), Some(several), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			album.take(device, format!("여러 색 판 {:03b} 둘째", color_attachment_mask), Some(several), 1, FULL_RECT, TextureFormat::Rgba32Float);
		}
		let (integer, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba16Uint, TextureFormat::Rgba8Unorm], None);
		painter.paint(&Paint { fragment_source: integer_source, clear_color: [5.0, 6.0, 7.0, 8.0], uniform_list: vec![("transform", [0.7, 0.7, 0.0, 0.0])], ..painter.describe(integer, [SIZE, SIZE]) });
		// 정수의 화소 둘은 셰이더의 셈이 갈려 끝자리가 다를 수 있다.
		album.take(device, "정수 판", Some(integer), 0, FULL_RECT, TextureFormat::Rgba16Uint);
		album.take(device, "정수 판과 함께 그린 색 판", Some(integer), 1, FULL_RECT, TextureFormat::Rgba8Unorm);
		// 세 채널 판은 알파가 늘 1 이다. (대상 알파로 섞어도)
		let (opaque, opaque_texture_list) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgb8Unorm], None);
		let blend = BlendState { color: [BlendFactor::TargetAlpha, BlendFactor::OneMinusTargetAlpha], alpha: [BlendFactor::One, BlendFactor::Zero], operation: [BlendOperation::Add; 2] };
		painter.paint(&Paint { clear_color: [0.3, 0.6, 0.9, 0.1], state: RenderState { blend: Some(blend), ..create_state() }, vertex_list: gradient.clone(), uniform_list: vec![("transform", [0.7, 0.7, 0.0, 0.0])], ..painter.describe(opaque, [SIZE, SIZE]) });
		album.take(device, "세 채널 판", Some(opaque), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		paint_plane(&painter, album, "세 채널 판을 읽음", target, opaque_texture_list[0], [1.0, 1.0, 0.0, 0.0]);
		let signature = device.read_target_signature(Some(several));
		assert_eq!((signature.colors[..4].to_vec(), signature.depth_stencil, signature.sample_count), (vec![Some(TextureFormat::Rgba8Unorm), Some(TextureFormat::Rgba16Float), Some(TextureFormat::Rgba8UnormSrgb), None], None, 1));
		device.end_frame().expect("프레임");
	});
}
