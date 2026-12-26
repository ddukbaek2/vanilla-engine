//==============================================================================
//! 백엔드가 따로 길을 내야 하는 부름의 장면. (점의 인스턴스와 색인, 깊이 텍스처의 일부 쓰기, 견주면서 읽는 깊이 판)
//==============================================================================
use crate::painter::*;
use crate::*;
use vanilla::graphics3d::stencilstate::CompareFunction;

/// 판의 한 변.
const SIZE: u32 = 32;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];

/// 샘플러 열여섯의 배열에서 셋(0, 1, 5)을 더한 색.
pub const IMAGE_LIST_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D imageList[16];
out vec4 outputColor;
void main() {
	outputColor = texture(imageList[0], coordinate.xy) + texture(imageList[1], coordinate.xy) + texture(imageList[5], coordinate.xy);
}
";

/// 정점 셰이더도 텍스처를 읽는다. (shiftImage 의 빨강과 초록만큼 자리를 옮긴다)
pub const SHIFTED_VERTEX_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
uniform vec4 transform;
uniform sampler2D shiftImage;
out vec4 color;
out vec3 coordinate;
void main() {
	color = vertexColor;
	coordinate = vertexPosition * 0.5 + 0.5;
	vec2 shift = textureLod(shiftImage, vec2(0.5), 0.0).xy;
	gl_Position = vec4(vertexPosition.xy * transform.xy + transform.zw + shift, vertexPosition.z, 1.0);
}
";

/// 유닛 0 의 깊이 텍스처를 빨강으로.
const DEPTH_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D image;
out vec4 outputColor;
void main() {
	outputColor = vec4(texture(image, coordinate.xy).r, color.gb, 1.0);
}
";

//==============================================================================
/// 점을 인스턴스로 여러 번, 처음 번호를 옮겨, 색인으로 그린다. (점의 크기는 정수다. 데스크탑의 GL 은 정수로 반올림한다)
//==============================================================================
pub(crate) fn instanced_and_indexed_points(device: &dyn GraphicsDevice, album: &Album) {
	let vertex_source = "#version 300 es
layout(location = 0) in vec3 vertexPlace;
layout(location = 1) in vec2 instanceShift;
layout(location = 2) in vec4 constantColor;
flat out vec4 color;
void main() {
	color = vec4(vertexPlace.x / 16.0, float(gl_InstanceID) / 4.0, 0.0, 0.0) + constantColor;
	gl_PointSize = vertexPlace.z;
	gl_Position = vec4((vertexPlace.xy + instanceShift) / 16.0 - 1.0, 0.0, 1.0);
}
";
	let fragment_source = "#version 300 es
precision highp float;
flat in vec4 color;
out vec4 outputColor;
void main() {
	outputColor = vec4(color.rg, gl_FrontFacing ? 1.0 : 0.25, color.a);
}
";
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let program = painter.open_program(vertex_source, fragment_source);
	let create = |kind: BufferKind, update: BufferUpdate, bytes: &[u8]| device.create_buffer(&BufferDescriptor::new_filled("점", kind, update, bytes)).expect("버퍼");
	let place_buffer = create(BufferKind::Vertex, BufferUpdate::Rarely, &to_bytes(&[2.5, 2.5, 1.0, 5.5, 3.5, 3.0, 10.5, 2.5, 5.0, 4.0, 10.0, 4.0, 11.0, 11.0, 6.0, 1.5, 6.5, 1.0]));
	let shift_buffer = create(BufferKind::Vertex, BufferUpdate::EveryFrame, &to_bytes(&[0.0, 0.0, 16.0, 0.0, 0.0, 16.0, 16.0, 16.0]));
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(place_buffer, 12, false, [(0, VertexFormat::Float3, 0)]);
	builder.add_buffer(shift_buffer, 8, true, [(1, VertexFormat::Float2, 0)]);
	let index_bytes: Vec<u8> = [9u16, 9, 4, 0, 2, 2].iter().flat_map(|index| index.to_le_bytes()).collect();
	builder.set_index(create(BufferKind::Index, BufferUpdate::Rarely, &index_bytes), IndexFormat::Uint16);
	let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
	let wide_bytes: Vec<u8> = [3u32, 1, 5].iter().flat_map(|index| index.to_le_bytes()).collect();
	let wide_index = create(BufferKind::Index, BufferUpdate::EveryFrame, &wide_bytes);
	for (name, draw_call, is_wide) in [
		("한 번", DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 }, false), ("넷째 점부터 세 번", DrawCall { is_indexed: false, first: 3, count: 3, instance_count: 3 }, false), ("16 비트 색인으로 네 번", DrawCall { is_indexed: true, first: 2, count: 3, instance_count: 4 }, false),
		("32 비트 색인", DrawCall { is_indexed: true, first: 0, count: 3, instance_count: 2 }, true),
	] {
		device.set_index_buffer(vertex_input, Some(if is_wide { (wide_index, IndexFormat::Uint32) } else { builder.get_descriptor().index.expect("색인") }));
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		let state = RenderState { topology: Topology::Points, ..create_state() };
		select_pipeline(device, program, vertex_input, state, Some(target));
		device.set_vertex_input(Some(vertex_input));
		device.set_viewport(FULL_RECT);
		device.set_constant_attribute(2, [0.0, 0.1, 0.0, 1.0]);
		device.draw(&draw_call);
		// 같은 고르기로 한 번 더. (앞의 그리기가 걸어 둔 것이 남아 틀어지지 않는지)
		device.set_viewport([0, 0, 16, 16]);
		device.draw(&DrawCall { is_indexed: false, first: 5, count: 1, instance_count: 1 });
		device.end_pass();
		album.take(device, format!("점 {}", name), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 깊이 텍스처의 일부에 쓴다. (패스 밖과 가운데, 스텐실이 있는 것도)
//==============================================================================
pub(crate) fn partial_depth_writes(device: &dyn GraphicsDevice, album: &Album) {
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	for (format, texel_byte_count) in [(TextureFormat::Depth16, 2), (TextureFormat::Depth24, 4), (TextureFormat::Depth24Stencil8, 4)] {
		let build = |count: u32, seed: u32| -> Vec<u8> {
			(0..count).flat_map(|index| {
				let value = (index * 3 + seed) % 16;
				if texel_byte_count == 2 { ((value * 4369) as u16).to_le_bytes().to_vec() } else { ((value * 0x0011_1111) << 8).to_le_bytes().to_vec() }
			}).collect()
		};
		let texture = device.create_texture(&TextureDescriptor { usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: false }, initial_data: Some(TextureData { format, image_list: &[&build(64, 0)] }), ..TextureDescriptor::new_plane("깊이", format, [8, 8], sampler) }).expect("텍스처");
		device.write_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [2, 1], size: [3, 5] }, format, &build(15, 7), 3 * texel_byte_count);
		painter.paint(&Paint { fragment_source: DEPTH_SOURCE, texture_list: vec![("image", Some(texture), None)], ..painter.describe(target, [SIZE, SIZE]) });
		album.take(device, format!("{:?} 의 네모", format), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		painter.paint_in_pass(&Paint { uniform_list: vec![("transform", [0.5, 1.0, -0.5, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
		device.write_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 6], size: [8, 2] }, format, &build(16, 3), 8 * texel_byte_count);
		painter.paint_in_pass(&Paint { fragment_source: DEPTH_SOURCE, texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("transform", [0.5, 1.0, 0.5, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
		device.end_pass();
		album.take(device, format!("{:?} 의 네모를 패스 가운데에", format), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 깊이를 쓰지 않는 패스에서 깊이 판을 견주면서 셰이더로도 읽는다.
//==============================================================================
pub(crate) fn reading_the_tested_depth(device: &dyn GraphicsDevice, album: &Album) {
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	for format in [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8] {
		let color = device.create_texture(&TextureDescriptor::new_target_plane("색", TextureFormat::Rgba8Unorm, [SIZE, SIZE], sampler)).expect("텍스처");
		let depth = device.create_texture(&TextureDescriptor::new_target_plane("깊이", format, [SIZE, SIZE], sampler)).expect("텍스처");
		let target = device.create_render_target(&RenderTargetDescriptor { label: "깊이를 읽는 판", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::new_plane(depth)), resolve_source: None }).expect("판");
		// 기울어진 면. (왼쪽이 가깝다)
		let slope_list: Vec<f32> = [[-1.0, -1.0, -0.8], [1.0, -1.0, 0.8], [-1.0, 1.0, -0.8], [-1.0, 1.0, -0.8], [1.0, -1.0, 0.8], [1.0, 1.0, 0.8]].iter().flat_map(|[x, y, z]: &[f32; 3]| [*x, *y, *z, 0.0, 0.2, 0.0, 1.0]).collect();
		painter.paint(&Paint { state: RenderState { depth: Some((CompareFunction::Always, true)), ..create_state() }, vertex_list: slope_list, ..painter.describe(target, [SIZE, SIZE]) });
		painter.begin_pass(Some(target), LoadAction::Load, [0.0; 4]);
		painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Less, false)), ..create_state() }, vertex_list: create_quad(0.3, [0.5, 0.5, 0.5, 1.0]), uniform_list: vec![("transform", [1.0, 0.2, 0.0, 0.6])], ..painter.describe(target, [SIZE, SIZE]) });
		painter.paint_in_pass(&Paint { fragment_source: DEPTH_SOURCE, state: RenderState { depth: Some((CompareFunction::Less, false)), ..create_state() }, texture_list: vec![("image", Some(depth), None)], vertex_list: create_quad(0.05, [0.0, 0.0, 1.0, 1.0]), uniform_list: vec![("transform", [1.0, 0.5, 0.0, -0.3])], ..painter.describe(target, [SIZE, SIZE]) });
		device.end_pass();
		album.take(device, format!("{:?} 을 견주면서 읽기", format), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		// 뒤이어 다시 쓴다.
		painter.paint(&Paint { load_action: LoadAction::Load, state: RenderState { depth: Some((CompareFunction::Less, true)), ..create_state() }, vertex_list: create_quad(-0.5, [1.0, 1.0, 0.0, 1.0]), uniform_list: vec![("transform", [1.0, 0.3, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
		album.take(device, format!("{:?} 에 다시 쓰기", format), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 밉 단계를 보정하며 읽는다. (texture 의 셋째 인자, 엔진의 2D 셰이더가 쓴다)
//==============================================================================
pub(crate) fn biased_mipmap_reads(device: &dyn GraphicsDevice, album: &Album) {
	let bias_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D image;
uniform vec4 coordinateTransform;
uniform vec4 bias;
out vec4 outputColor;
void main() {
	outputColor = texture(image, coordinate.xy * coordinateTransform.xy + coordinateTransform.zw, bias.x);
}
";
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	// 단계마다 한 색. (고른 단계가 색으로 바로 보인다)
	let level_list: Vec<Vec<u8>> = [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255]].iter().enumerate().map(|(level, color)| color.repeat((16usize >> level).pow(2))).collect();
	let image_list: Vec<&[u8]> = level_list.iter().map(Vec::as_slice).collect();
	let texture = device.create_texture(&TextureDescriptor { level_count: 5, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &image_list }), ..TextureDescriptor::new_plane("단계 다섯", TextureFormat::Rgba8Unorm, [16, 16], SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat)) }).expect("텍스처");
	for scale in [1.0, 6.0, 10.0] {
		for bias in [0.0, 0.5, -0.75, 2.0] {
			painter.paint(&Paint { fragment_source: bias_source, texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("coordinateTransform", [scale, scale, 0.0, 0.0]), ("bias", [bias, 0.0, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, format!("배율 {} 보정 {}", scale, bias), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 여러 크기의 밉맵을 지어 단계마다 읽는다. (판의 한 텍셀이 한 화소가 되게, 네모난 것과 긴 것)
//==============================================================================
pub(crate) fn generated_mipmaps(device: &dyn GraphicsDevice, album: &Album) {
	let level_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D image;
uniform vec4 level;
out vec4 outputColor;
void main() {
	outputColor = textureLod(image, coordinate.xy, level.x);
}
";
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	// 앞선 그리기가 가까운 텍셀의 샘플러를 여러 칸에 걸어 둔다. (장치가 밉맵을 그리는 데 쓰는 칸에 남지 않는지)
	for size in [[64u32, 64u32], [128, 16], [16, 256]] {
		let bytes: Vec<u8> = (0..size[0] * size[1]).flat_map(|index| {
			let (x, y) = (index % size[0], index / size[0]);
			[(x * 255 / size[0]) as u8, (y * 255 / size[1]) as u8, ((x + y) % 16 * 16) as u8, if (x / 8 + y / 8) % 2 == 0 { 255 } else { 90 }]
		}).collect();
		let level_count = 32 - size[0].max(size[1]).leading_zeros();
		let texture = device.create_texture(&TextureDescriptor { level_count, usage: TextureUsage { is_sampled: true, is_render_target: false, is_copied: true, is_mipmap_generated: true }, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&bytes] }), ..TextureDescriptor::new_plane("큰 밉맵", TextureFormat::Rgba8Unorm, size, SamplerDescriptor::new(false, MipmapFilter::Nearest, WrapMode::ClampToEdge)) }).expect("텍스처");
		device.generate_mipmap(texture);
		for level in 1..level_count {
			let [width, height] = size.map(|length| (length >> level).clamp(1, SIZE) as i32);
			painter.paint(&Paint { fragment_source: level_source, texture_list: vec![("image", Some(texture), None)], uniform_list: vec![("level", [level as f32, 0.0, 0.0, 0.0])], viewport: [0, 0, width, height], ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, format!("{} x {} 의 {} 단계", size[0], size[1], level), Some(target), 0, [0, 0, width, height], TextureFormat::Rgba8Unorm);
		}
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 한 패스에서 같은 텍스처를 샘플러만 바꿔 여러 번 읽는다. (텍스처의 표는 그대로고 샘플러의 표만 바뀐다)
//==============================================================================
pub(crate) fn sampler_changes_alone(device: &dyn GraphicsDevice, album: &Album) {
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let bytes: Vec<u8> = (0..64u32).map(|index| (30 + index * 67 % 200) as u8).collect();
	let nearest = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&bytes] }), ..TextureDescriptor::new_plane("샘플러만", TextureFormat::Rgba8Unorm, [4, 4], nearest) }).expect("텍스처");
	let linear = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
	let own_sampler = device.create_sampler(&SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat)).expect("샘플러");
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	for (index, sampler) in [None, Some(own_sampler), None, Some(own_sampler)].into_iter().enumerate() {
		if index == 2 {
			device.set_texture_sampler(texture, &linear);
		}
		let place = [(index % 2) as f32 - 0.5, (index / 2) as f32 - 0.5];
		painter.paint_in_pass(&Paint { fragment_source: PLANE_SOURCE, texture_list: vec![("image", Some(texture), sampler)], uniform_list: vec![("transform", [0.5, 0.5, place[0], place[1]])], ..painter.describe(target, [SIZE, SIZE]) });
	}
	device.end_pass();
	album.take(device, "샘플러만 바꾸기", Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 정점 셰이더와 조각 셰이더가 함께 텍스처를 읽는다. (조각 쪽은 열여섯의 배열, 한 쪽만 바꾸기도 한다)
//==============================================================================
pub(crate) fn textures_in_both_stages(device: &dyn GraphicsDevice, album: &Album) {
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let nearest = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let create = |color: [u8; 4]| device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&color] }), ..TextureDescriptor::new_plane("한 텍셀", TextureFormat::Rgba8Unorm, [1, 1], nearest) }).expect("텍스처");
	let shift_list = [[0, 0, 0, 255], [128, 0, 0, 255], [0, 255, 0, 255], [255, 128, 0, 255]].map(create);
	let color_list = [[70, 0, 0, 85], [0, 60, 0, 85], [0, 0, 50, 85], [40, 40, 0, 85]].map(create);
	let program = painter.open_program(SHIFTED_VERTEX_SOURCE, IMAGE_LIST_SOURCE);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0; 4]));
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	select_pipeline(device, program, vertex_input, create_state(), Some(target));
	device.set_vertex_input(Some(vertex_input));
	device.set_viewport(FULL_RECT);
	device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[0.25, 0.25, -0.75, -0.75]));
	device.write_uniform(program, &device.find_uniform(program, "imageList").expect("유니폼"), UniformValue::Int(1, &(0..16).collect::<Vec<i32>>()));
	device.write_uniform(program, &device.find_uniform(program, "shiftImage").expect("유니폼"), UniformValue::Int(1, &[16]));
	// 자리와 색의 고르기. (두 번째는 자리만, 세 번째는 색만 바뀐 뒤 그 자리에 덮는다)
	for (shift, colors) in [(0, [0, 1, 2]), (1, [0, 1, 2]), (1, [3, 1, 3]), (2, [2, 2, 0]), (3, [1, 3, 0])] {
		device.set_texture(16, Some(shift_list[shift]), None);
		for (unit, color) in [0, 1, 5].into_iter().zip(colors) {
			device.set_texture(unit, Some(color_list[color]), None);
		}
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
	}
	device.end_pass();
	album.take(device, "두 단계의 텍스처", Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	device.end_frame().expect("프레임");
}
