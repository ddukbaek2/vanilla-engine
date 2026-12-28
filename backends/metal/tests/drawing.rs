//==============================================================================
//! 이 장치에만 있는 그리기의 시험. (표본을 바로 읽는 옮기기, 나눠 쓰는 모서리, 판의 밖에 걸친 옮기기)
//! - 두 장치가 같이 받는 장면은 scenes.rs 와 graphics.rs 가 backends/testscenes 의 것으로 본다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::*;
use testscenes::opengl::create_opengl;
use testscenes::painter::*;
use testscenes::{check_fresh_targets, compare_albums, create_state, to_bytes, Album, NumberSequence};
use vanilla::graphicsdevice::*;

//==============================================================================
/// 멀티샘플 판의 네모만 옮긴 것은 통째로 푼 것의 그 네모와 바이트까지 같다. (장치가 셰이더로 표본을 평균한다, 크기를 바꾸는 옮기기는 통째로 풀어서 한다)
//==============================================================================
#[test]
fn copied_samples_match_the_resolve() {
	if !has_shader_tools() {
		return;
	}
	const PLANE_SIZE: u32 = 128;
	let device = create_metal();
	let painter = Painter::new(&device);
	let mut sequence = NumberSequence(3);
	device.begin_frame([PLANE_SIZE; 2]).expect("프레임");
	for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba16Float] {
		for sample_count in [2, 4] {
			let surface = device.create_surface(&SurfaceDescriptor { label: "표본", format, size: [PLANE_SIZE; 2], sample_count }).expect("표면");
			let source = device.create_render_target(&RenderTargetDescriptor { label: "멀티샘플", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).expect("판");
			let [(resolved, _), (copied, _)] = [0, 1].map(|_| painter.create_target([PLANE_SIZE; 2], &[format], None));
			// 표본마다 색이 다른 화소가 많게, 작은 삼각형을 겹쳐 그린다.
			let vertex_list = (0..1500).flat_map(|_| {
				let [x, y] = [0, 1].map(|_| sequence.read_ratio() * 2.0 - 1.0);
				let color = [0; 4].map(|_| sequence.read_ratio());
				[0; 3].map(|_| [x + sequence.read_ratio() * 0.2 - 0.1, y + sequence.read_ratio() * 0.2 - 0.1, 0.0, color[0], color[1], color[2], color[3]]).into_iter().flatten()
			}).collect();
			painter.begin_pass(Some(source), LoadAction::Clear, [0.1, 0.2, 0.3, 0.4]);
			painter.paint_in_pass(&Paint { vertex_list, ..painter.describe(source, [PLANE_SIZE; 2]) });
			device.end_pass();
			painter.begin_pass(Some(copied), LoadAction::Clear, [0.0; 4]);
			device.end_pass();
			device.resolve_target(&ResolveDescriptor::new_color(source, Some(resolved), [PLANE_SIZE; 2]));
			let rect = [3, 5, 120, 111];
			device.blit(&BlitDescriptor::new_color(Some(source), rect, Some(copied), rect));
			let read_format = if format == TextureFormat::Rgba16Float { TextureFormat::Rgba32Float } else { TextureFormat::Rgba8Unorm };
			let read = |target: RenderTargetHandle, rect: [i32; 4]| {
				let mut bytes = vec![0; read_format.compute_row_byte_count(rect[2] as u32) * rect[3] as usize];
				device.read_target(Some(target), 0, rect, read_format, &mut bytes).expect("읽기");
				bytes
			};
			let inner_rect = [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]];
			let pixel_byte_count = read_format.compute_row_byte_count(1);
			let (resolved_bytes, copied_bytes) = (read(resolved, inner_rect), read(copied, inner_rect));
			let different_list: Vec<_> = resolved_bytes.chunks_exact(pixel_byte_count).zip(copied_bytes.chunks_exact(pixel_byte_count)).filter(|(left, right)| left != right).collect();
			println!("표본의 평균 | {:?} | 표본 {} | 다른 화소 {}", format, sample_count, different_list.len());
			assert!(different_list.is_empty(), "{:?} 표본 {}: 다른 화소 {}, 처음 것 {:?}", format, sample_count, different_list.len(), different_list[0]);
			// 네모의 밖은 그대로다.
			assert!(read(copied, [0, 0, PLANE_SIZE as i32, rect[1]]).iter().all(|byte| *byte == 0));
		}
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 색인으로 그려 꼭짓점을 나눠 쓰는 삼각형도 따로 그린 삼각형과 바이트까지 같게 칠한다. (꼭짓점마다 값이 다른 그물, 기울기를 내는 셰이더와 보간한 값을 내는 셰이더, 표본 하나와 넷)
/// - 애플 GPU 는 그런 모서리의 화소를 묶어 칠한다. 굽는 도구가 넣은 글로 막지 않으면 기울기는 화소 넷에 하나가, 멀티샘플의 보간한 값은 아홉에 하나가 다르다. 맥의 OpenGL 도 묶어 칠해 견주지 않는다. (shaderpack.rs 의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더')
//==============================================================================
#[test]
fn shared_vertices_are_shaded_like_separate_ones() {
	if !has_shader_tools() {
		return;
	}
	const PLANE_SIZE: u32 = 64;
	const PLANE_RECT: [i32; 4] = [0, 0, PLANE_SIZE as i32, PLANE_SIZE as i32];
	const CELL_COUNT: usize = 8;
	let write_fragment = |expression: &str| format!("#version 300 es\nprecision highp float;\nin vec4 color;\nin vec3 coordinate;\nout vec4 outputColor;\nvoid main() {{\n\toutputColor = vec4({}, coordinate.x, 1.0);\n}}\n", expression);
	let mut sequence = NumberSequence(7);
	let mut point_list: Vec<[f32; 7]> = Vec::new();
	for index in 0..(CELL_COUNT + 1) * (CELL_COUNT + 1) {
		let [x, y] = [index % (CELL_COUNT + 1), index / (CELL_COUNT + 1)].map(|place| (place as f32 + (sequence.read_ratio() - 0.5) * 0.6) / CELL_COUNT as f32 * 2.0 - 1.0);
		point_list.push([x, y, 0.0, sequence.read_ratio(), 0.0, 0.0, 1.0]);
	}
	let index_list: Vec<u16> = (0..CELL_COUNT * CELL_COUNT).flat_map(|cell| {
		let corner = (cell / CELL_COUNT * (CELL_COUNT + 1) + cell % CELL_COUNT) as u16;
		let above = corner + CELL_COUNT as u16 + 1;
		[corner, corner + 1, above, above, corner + 1, above + 1]
	}).collect();
	let shared_bytes = to_bytes(point_list.as_flattened());
	let separate_bytes = to_bytes(&index_list.iter().flat_map(|index| point_list[usize::from(*index)]).collect::<Vec<f32>>());
	let index_bytes: Vec<u8> = index_list.iter().flat_map(|index| index.to_le_bytes()).collect();

	let device = create_metal();
	let painter = Painter::new(&device);
	device.begin_frame([PLANE_SIZE; 2]).expect("프레임");
	let index_buffer = device.create_buffer(&BufferDescriptor::new_filled("색인", BufferKind::Index, BufferUpdate::Rarely, &index_bytes)).expect("버퍼");
	let vertex_input_list = [false, true].map(|is_indexed| {
		let buffer = device.create_buffer(&BufferDescriptor::new_filled("그물", BufferKind::Vertex, BufferUpdate::Rarely, if is_indexed { &shared_bytes } else { &separate_bytes })).expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		if is_indexed {
			builder.set_index(index_buffer, IndexFormat::Uint16);
		}
		device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
	});
	let (target, _) = painter.create_target([PLANE_SIZE; 2], &[TextureFormat::Rgba8Unorm], None);
	for (name, expression) in [("기울기", "vec2(dFdx(color.r), dFdy(color.r)) * 4.0 + 0.5"), ("보간한 값", "color.r, 0.0")] {
		let program = painter.open_program(VERTEX_SOURCE, &write_fragment(expression));
		let transform = device.find_uniform(program, "transform").expect("유니폼");
		device.write_uniform(program, &transform, UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
		for sample_count in [1, 4] {
			let surface = device.create_surface(&SurfaceDescriptor { label: "그물의 색", format: TextureFormat::Rgba8Unorm, size: [PLANE_SIZE; 2], sample_count }).expect("표면");
			let source = device.create_render_target(&RenderTargetDescriptor { label: "그물", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).expect("판");
			let picture_list = [false, true].map(|is_indexed| {
				let vertex_input = vertex_input_list[usize::from(is_indexed)];
				painter.begin_pass(Some(source), LoadAction::Clear, [0.0; 4]);
				device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: device.read_target_signature(Some(source)) }).expect("파이프라인");
				device.set_vertex_input(Some(vertex_input));
				device.set_viewport(PLANE_RECT);
				device.draw(&DrawCall { is_indexed, first: 0, count: index_list.len() as u32, instance_count: 1 });
				device.end_pass();
				if sample_count > 1 {
					device.resolve_target(&ResolveDescriptor::new_color(source, Some(target), [PLANE_SIZE; 2]));
				}
				let mut bytes = vec![0; (PLANE_SIZE * PLANE_SIZE * 4) as usize];
				device.read_target(Some(if sample_count > 1 { target } else { source }), 0, PLANE_RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
				bytes
			});
			let different_count = picture_list[0].chunks_exact(4).zip(picture_list[1].chunks_exact(4)).filter(|(separate, shared)| separate != shared).count();
			println!("나눠 쓰는 꼭짓점 | {} | 표본 {} | 다른 화소 {}", name, sample_count, different_count);
			assert_eq!(different_count, 0, "{}, 표본 {}", name, sample_count);
		}
	}
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 판의 밖에 걸친 옮기기는 GL 처럼 겹친 데만 옮기고 멈추지 않는다. (약속에는 판 안만 주게 되어 있어 같이 쓰는 장면에는 없다)
//==============================================================================
#[test]
fn copies_across_the_edges_match_opengl() {
	if !has_shader_tools() {
		return;
	}
	const SIZE: u32 = 32;
	const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];
	let pattern = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
void main() {
	vec2 cell = floor(coordinate.xy * 8.0);
	outputColor = vec4(cell / 8.0, mod(cell.x + cell.y, 2.0), 0.25 + coordinate.x * 0.5);
}
";
	let draw = |device: &dyn GraphicsDevice| -> Album {
		let album = Album::default();
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		for source_format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgba32Float, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba8UnormSrgb] {
			let (source, _) = painter.create_target([SIZE, SIZE], &[source_format], None);
			painter.paint(&Paint { fragment_source: pattern, ..painter.describe(source, [SIZE, SIZE]) });
			// sRGB 판에서 다른 형식으로 옮길 때 맥의 GL 은 값을 풀지 않는다. (GL 과 웹의 규격은 푼다, 이 장치는 규격대로다)
			let target_format_list: &[TextureFormat] = if source_format == TextureFormat::Rgba8UnormSrgb { &[TextureFormat::Rgba8UnormSrgb] } else { &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm] };
			for target_format in target_format_list {
				let (target, _) = painter.create_target([SIZE, SIZE], &[*target_format], None);
				painter.begin_pass(Some(target), LoadAction::Clear, [0.0, 0.0, 0.0, 1.0]);
				device.end_pass();
				device.blit(&BlitDescriptor::new_color(Some(source), FULL_RECT, Some(target), [-8, -8, 24, 24]));
				album.take(device, format!("{:?} 에서 {:?} 왼쪽 밖", source_format, target_format), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
		}
		let (source, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		painter.paint(&Paint { fragment_source: pattern, ..painter.describe(source, [SIZE, SIZE]) });
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		for (name, shape) in [("2D", TextureShape::Flat), ("큐브", TextureShape::Cube), ("배열", TextureShape::Array(6)), ("3D", TextureShape::Volume(8))] {
			let texture = device.create_texture(&TextureDescriptor { shape, level_count: 2, ..TextureDescriptor::new_target_plane(name, TextureFormat::Rgba8Unorm, [SIZE, SIZE], sampler) }).expect("텍스처");
			let layer = if shape == TextureShape::Flat { 0 } else { 3 };
			let target = device.create_render_target(&RenderTargetDescriptor { label: name, colors: &[Some(RenderTargetAttachment::Texture(TextureView { texture, level: 1, layer }))], depth_stencil: None, resolve_source: None }).expect("판");
			painter.begin_pass(Some(target), LoadAction::Clear, [0.5; 4]);
			device.end_pass();
			device.copy_target_to_texture(Some(source), [-4, 28], texture, &TextureRegion { level: 1, layer, origin: [8, 0], size: [8, 8] });
			album.take(device, format!("{} 로 판 밖에서 옮기기", name), Some(target), 0, [0, 0, 16, 16], TextureFormat::Rgba8Unorm);
		}
		device.end_frame().expect("프레임");
		album
	};
	let reference = draw(&gldevice::GlDevice::new(create_opengl()));
	let device = create_metal();
	let album = draw(&device);
	device.wait_idle();
	assert_eq!(device.read_error_count(), 0, "GPU 의 오류");
	let failure_list = compare_albums("판의 밖", &reference, &album);
	assert!(failure_list.is_empty(), "\n{}", failure_list.join("\n"));
}

//==============================================================================
/// 막 지은 렌더 판의 처음 내용은 WebGL 과 같다. (색 0, 깊이 1, 스텐실 0, 모든 단계와 층과 표본)
//==============================================================================
#[test]
fn fresh_targets_are_cleared() {
	if !has_shader_tools() {
		return;
	}
	let device = create_metal();
	let failure_list = check_fresh_targets(&device);
	assert_eq!(device.read_error_count(), 0, "GPU 의 오류");
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}

//==============================================================================
/// 견주는 기준인 OpenGL 도 같다. (데스크탑의 GL 은 규격으로 정하지 않아 장치가 비운다)
//==============================================================================
#[test]
fn fresh_opengl_targets_are_cleared() {
	let failure_list = check_fresh_targets(&vanilla::graphicsdevice::gldevice::GlDevice::new(create_opengl()));
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}
