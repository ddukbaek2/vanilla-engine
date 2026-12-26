//==============================================================================
//! 패스와 그리기의 시험. (고정 상태, 비우기, 멀티샘플, 옮기기와 읽기를 두 장치로 그려 견준다)
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::painter::*;
use common::*;
use vanilla::graphicsdevice::*;
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};

/// 판의 한 변.
const SIZE: u32 = 32;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];
/// 견주기 여덟.
const COMPARE_LIST: [CompareFunction; 8] = [CompareFunction::Never, CompareFunction::Less, CompareFunction::Equal, CompareFunction::LessEqual, CompareFunction::Greater, CompareFunction::NotEqual, CompareFunction::GreaterEqual, CompareFunction::Always];

//==============================================================================
/// 네모 하나의 정점. (왼쪽, 아래, 오른쪽, 위, 시계 반대 방향)
//==============================================================================
fn create_rect(rect: [f32; 4], depth: f32, color: [f32; 4]) -> Vec<f32> {
	let [left, bottom, right, top] = rect;
	[[left, bottom], [right, bottom], [left, top], [left, top], [right, bottom], [right, top]].iter().flat_map(|[x, y]| [*x, *y, depth, color[0], color[1], color[2], color[3]]).collect()
}

//==============================================================================
/// 꼭짓점마다 색이 다른 판 전체의 네모.
//==============================================================================
fn create_gradient(depth: f32) -> Vec<f32> {
	[[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].iter().flat_map(|[x, y]: &[f32; 2]| [*x, *y, depth, x * 0.5 + 0.5, y * 0.5 + 0.5, 0.3, 0.2 + (x * 0.25 + 0.25)]).collect()
}

//==============================================================================
/// 섞기의 인자와 식 모두.
//==============================================================================
#[test]
fn blending_matches_opengl() {
	let factor_list = [
		BlendFactor::Zero, BlendFactor::One, BlendFactor::SourceColor, BlendFactor::OneMinusSourceColor, BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha, BlendFactor::TargetColor, BlendFactor::OneMinusTargetColor, BlendFactor::TargetAlpha, BlendFactor::OneMinusTargetAlpha,
		BlendFactor::ConstantColor, BlendFactor::OneMinusConstantColor, BlendFactor::ConstantAlpha, BlendFactor::OneMinusConstantAlpha, BlendFactor::SourceAlphaSaturate,
	];
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgba8UnormSrgb] {
			let (target, _) = painter.create_target([SIZE, SIZE], &[format], None);
			let paint = |blend: BlendState| Paint { clear_color: [0.8, 0.3, 0.55, 0.65], state: RenderState { blend: Some(blend), ..create_state() }, vertex_list: create_gradient(0.0), blend_color: [0.2, 0.9, 0.4, 0.7], ..painter.describe(target, [SIZE, SIZE]) };
			for (index, factor) in factor_list.iter().enumerate() {
				let other_factor = factor_list[(index * 7 + 3) % (factor_list.len() - 1)];
				painter.paint(&paint(BlendState { color: [*factor, other_factor], alpha: [other_factor, BlendFactor::OneMinusSourceAlpha], operation: [BlendOperation::Add; 2] }));
				album.take(device, format!("{:?} 인자 {:?} {:?}", format, factor, other_factor), Some(target), 0, [0, 0, 32, 32], TextureFormat::Rgba8Unorm);
			}
			for operation in [BlendOperation::Subtract, BlendOperation::ReverseSubtract, BlendOperation::Minimum, BlendOperation::Maximum] {
				painter.paint(&paint(BlendState { color: [BlendFactor::One, BlendFactor::One], alpha: [BlendFactor::One, BlendFactor::One], operation: [operation, BlendOperation::Maximum] }));
				album.take(device, format!("{:?} 식 {:?}", format, operation), Some(target), 0, [0, 0, 32, 32], TextureFormat::Rgba8Unorm);
			}
		}
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		for color_write in [[true, false, false, false], [false, true, true, false], [false, false, false, true]] {
			painter.paint(&Paint { clear_color: [0.1, 0.2, 0.3, 0.4], state: RenderState { color_write, ..create_state() }, vertex_list: create_gradient(0.0), ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, format!("쓰는 채널 {:?}", color_write), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 깊이와 스텐실. (견주기와 연산 모두, 앞뒤 면, 마스크, 깊이 밀기, 면 버리기와 앞면의 방향)
//==============================================================================
#[test]
fn depth_and_stencil_match_opengl() {
	let facing_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
void main() {
	outputColor = gl_FrontFacing ? color : color.bgra;
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		for depth_format in [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8] {
			let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], Some(depth_format));
			// 왼쪽은 깊이 0.2, 가운데는 0.5, 오른쪽은 비운 1 이다.
			let mut base_list = create_rect([-1.0, -1.0, -0.4, 1.0], -0.6, [1.0, 0.0, 0.0, 1.0]);
			base_list.extend(create_rect([-0.4, -1.0, 0.3, 1.0], 0.0, [0.0, 1.0, 0.0, 1.0]));
			for compare in COMPARE_LIST {
				painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Always, true)), ..create_state() }, vertex_list: base_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((compare, false)), ..create_state() }, vertex_list: create_rect([-0.9, -0.8, 0.9, 0.0], 0.0, [0.0, 0.0, 1.0, 1.0]), ..painter.describe(target, [SIZE, SIZE]) });
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((compare, true)), ..create_state() }, vertex_list: create_rect([-0.9, 0.2, 0.9, 0.8], 0.999, [1.0, 1.0, 1.0, 1.0]), ..painter.describe(target, [SIZE, SIZE]) });
				device.end_pass();
				album.take(device, format!("{:?} {:?}", depth_format, compare), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
			// 기울어진 두 면을 겹치고 한쪽을 민다.
			let slope_list: Vec<f32> = [[-1.0, -1.0, -0.5], [1.0, -1.0, 0.5], [-1.0, 1.0, -0.5], [-1.0, 1.0, -0.5], [1.0, -1.0, 0.5], [1.0, 1.0, 0.5]].iter().flat_map(|[x, y, z]: &[f32; 3]| [*x, *y, *z, 1.0, 0.5, 0.0, 1.0]).collect();
			for (factor, units) in [(0.0f32, 0.0f32), (1.0, 1.0), (-1.0, -1.0), (0.0, 2.0), (2.0, 0.0)] {
				painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Always, true)), ..create_state() }, vertex_list: slope_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
				painter.paint_in_pass(&Paint { fragment_source: facing_source, state: RenderState { depth: Some((CompareFunction::Less, true)), depth_bias: Some([factor.to_bits(), units.to_bits()]), ..create_state() }, vertex_list: slope_list.clone(), uniform_list: vec![("transform", [1.0, 0.5, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
				device.end_pass();
				album.take(device, format!("{:?} 깊이 밀기 {} {}", depth_format, factor, units), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
			// 조금(깊이 0.004) 앞에 둔 면이 밀려 숨는지로 민 크기를 본다. (기울기 몫 1 은 0.0156, 상수 몫은 형식마다 다르다)
			let near_list: Vec<f32> = slope_list.chunks_exact(7).flat_map(|vertex| [vertex[0], vertex[1], vertex[2] - 0.008, 0.0, 0.5, 1.0, 1.0]).collect();
			for (factor, units) in [(1.0f32, 0.0f32), (0.1, 0.0), (0.0, 1.0), (0.0, 100.0), (0.0, 1000.0), (0.0, 32768.0), (0.0, 262144.0)] {
				painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Always, true)), ..create_state() }, vertex_list: slope_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Less, true)), depth_bias: Some([factor.to_bits(), units.to_bits()]), ..create_state() }, vertex_list: near_list.clone(), uniform_list: vec![("transform", [1.0, 0.5, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
				device.end_pass();
				album.take(device, format!("{:?} 앞의 면 밀기 {} {}", depth_format, factor, units), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
		}
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], Some(TextureFormat::Depth24Stencil8));
		let face = |compare: CompareFunction, operations: [StencilOperation; 3]| StencilFace { compare, operations };
		let operation_list = [StencilOperation::Keep, StencilOperation::Zero, StencilOperation::Replace, StencilOperation::Increment, StencilOperation::Decrement, StencilOperation::Invert, StencilOperation::IncrementWrap, StencilOperation::DecrementWrap];
		// 스텐실의 값을 색으로 읽는다. (값마다 같은 것만 그려 더한다)
		let read_stencil = |name: String| {
			painter.begin_pass(Some(target), LoadAction::Load, [0.0; 4]);
			painter.paint_in_pass(&Paint { vertex_list: create_quad(0.0, [0.0; 4]), ..painter.describe(target, [SIZE, SIZE]) });
			for bit in 0..8u8 {
				let color = [f32::from(bit < 3) * f32::from(1u8 << bit) / 7.0, f32::from((3..6).contains(&bit)) * f32::from(1u8 << (bit % 3)) / 7.0, f32::from(bit > 5) * f32::from(1u8 << (bit % 3)) / 7.0, 0.0];
				let equal = face(CompareFunction::Equal, [StencilOperation::Keep; 3]);
				let blend = BlendState { color: [BlendFactor::One; 2], alpha: [BlendFactor::One; 2], operation: [BlendOperation::Add; 2] };
				painter.paint_in_pass(&Paint { state: RenderState { blend: Some(blend), stencil: Some(StencilFaces { front: equal, back: equal, read_mask: 1 << bit, write_mask: 0 }), ..create_state() }, stencil_reference: 1 << bit, vertex_list: create_quad(0.0, color), ..painter.describe(target, [SIZE, SIZE]) });
			}
			device.end_pass();
			album.take(device, name, Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		};
		for (index, operation) in operation_list.iter().enumerate() {
			let other_operation = operation_list[(index * 3 + 2) % 8];
			painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
			let replace = face(CompareFunction::Always, [StencilOperation::Replace; 3]);
			painter.paint_in_pass(&Paint { state: RenderState { stencil: Some(StencilFaces { front: replace, back: replace, read_mask: 255, write_mask: 255 }), ..create_state() }, stencil_reference: 255, vertex_list: create_rect([-1.0, -1.0, 0.0, 1.0], 0.0, [1.0; 4]), ..painter.describe(target, [SIZE, SIZE]) });
			// 앞면은 고른 연산, 뒷면은 다른 연산이다. 위쪽 절반은 깊이에서 떨어지고 왼쪽 일부는 스텐실에서 떨어진다.
			let mut both_list = create_rect([-0.9, -0.9, 0.9, -0.1], 0.5, [1.0; 4]);
			both_list.extend(create_rect([-0.9, 0.9, 0.9, 0.1], 0.5, [1.0; 4]));
			let faces = StencilFaces { front: face(CompareFunction::NotEqual, [other_operation, StencilOperation::Keep, *operation]), back: face(CompareFunction::Always, [StencilOperation::Keep, *operation, other_operation]), read_mask: 0x0F, write_mask: 0x7F };
			for depth in [None, Some((CompareFunction::Greater, false))] {
				painter.paint_in_pass(&Paint { state: RenderState { depth, stencil: Some(faces), ..create_state() }, stencil_reference: 0x35, vertex_list: both_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
			}
			device.end_pass();
			read_stencil(format!("스텐실 {:?} {:?}", operation, other_operation));
		}
		let mut winding_list = create_rect([-0.9, -0.9, 0.9, -0.1], 0.0, [1.0, 0.5, 0.0, 1.0]);
		winding_list.extend(create_rect([-0.9, 0.9, 0.9, 0.1], 0.0, [1.0, 0.5, 0.0, 1.0]));
		for cull in [None, Some(Face::Front), Some(Face::Back)] {
			for is_front_counter_clockwise in [true, false] {
				painter.paint(&Paint { fragment_source: facing_source, state: RenderState { cull, is_front_counter_clockwise, ..create_state() }, vertex_list: winding_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
				album.take(device, format!("면 버리기 {:?} 시계 반대가 앞 {}", cull, is_front_counter_clockwise), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			}
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 도형, 뷰포트, 가위. (판 밖으로 나간 것과 빈 것까지)
//==============================================================================
#[test]
fn topology_viewport_and_scissor_match_opengl() {
	let point_vertex_source = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
out vec4 color;
void main() {
	color = vertexColor;
	gl_PointSize = vertexPosition.z;
	gl_Position = vec4(vertexPosition.xy, 0.0, 1.0);
}
";
	let point_fragment_source = "#version 300 es
precision highp float;
in vec4 color;
out vec4 outputColor;
void main() {
	outputColor = vec4(gl_PointCoord, color.b, 1.0);
}
";
	let place_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
void main() {
	outputColor = vec4(gl_FragCoord.xy / 32.0, dFdy(coordinate.y) * 8.0 + 0.5, 1.0);
}
";
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let vertex_list: Vec<f32> = [[-0.8, -0.7], [0.7, -0.6], [-0.6, 0.5], [0.8, 0.9], [0.1, 0.0], [-0.3, 0.75]].iter().enumerate().flat_map(|(index, [x, y]): (usize, &[f32; 2])| [*x, *y, index as f32 * 0.05, 1.0, index as f32 / 5.0, 1.0 - index as f32 / 5.0, 1.0]).collect();
		for topology in [Topology::Triangles, Topology::TriangleStrip, Topology::Lines] {
			painter.paint(&Paint { state: RenderState { topology, ..create_state() }, vertex_list: vertex_list.clone(), ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, format!("{:?}", topology), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		// 데스크탑 GL 은 점의 크기와 가운데를 화소에 맞춰 반올림한다. (웹과 Metal 은 그대로 그린다) 두 규칙이 같은 자리만 견준다.
		let point_list: Vec<f32> = [[4.5, 5.5, 5.0], [20.0, 6.0, 6.0], [10.5, 20.5, 7.0], [26.0, 25.0, 4.0], [16.5, 14.5, 1.0], [31.0, 1.0, 8.0]].iter().enumerate().flat_map(|(index, [x, y, size]): (usize, &[f32; 3])| [x / 16.0 - 1.0, y / 16.0 - 1.0, *size, 1.0, 1.0, index as f32 / 5.0, 1.0]).collect();
		painter.paint(&Paint { vertex_source: point_vertex_source, fragment_source: point_fragment_source, state: RenderState { topology: Topology::Points, ..create_state() }, vertex_list: point_list, ..painter.describe(target, [SIZE, SIZE]) });
		album.take(device, "Points", Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		for (viewport, scissor) in [
			([4, 6, 20, 14], None), ([-8, -4, 32, 32], None), ([10, 12, 40, 40], None), ([0, 0, 0, 8], None), (FULL_RECT, Some([5, 3, 9, 21])), (FULL_RECT, Some([-6, 20, 18, 30])), (FULL_RECT, Some([40, 4, 8, 8])), (FULL_RECT, Some([4, 4, 0, 8])), ([2, 2, 28, 20], Some([0, 0, 17, 13])),
		] {
			painter.paint(&Paint { fragment_source: place_source, viewport, scissor, clear_color: [0.0, 0.0, 0.0, 0.25], ..painter.describe(target, [SIZE, SIZE]) });
			album.take(device, format!("뷰포트 {:?} 가위 {:?}", viewport, scissor), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 패스 가운데의 비우기와 패스를 여닫을 때의 일.
//==============================================================================
#[test]
fn clears_and_pass_actions_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Uint, TextureFormat::Rgba16Float], Some(TextureFormat::Depth24Stencil8));
		let take = |name: &str| {
			album.take(device, format!("{} 첫째", name), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			album.take(device, format!("{} 정수", name), Some(target), 1, FULL_RECT, TextureFormat::Rgba16Uint);
			album.take(device, format!("{} 실수", name), Some(target), 2, FULL_RECT, TextureFormat::Rgba32Float);
		};
		// 그리지 않고 비우기만 하는 패스. (색 판마다 제 색)
		let mut clear_colors = [[0.0; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		clear_colors[..3].copy_from_slice(&[[0.25, 0.5, 0.75, 1.0], [3.0, 500.0, 65535.0, 9.0], [2.5, -1.0, 0.125, 7.0]]);
		let pass = PassDescriptor { label: "비우기", target: Some(target), color_actions: [(LoadAction::Clear, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], clear_colors, depth_actions: (LoadAction::Clear, StoreAction::Store), stencil_actions: (LoadAction::Clear, StoreAction::Store), clear_depth: 0.5, clear_stencil: 3 };
		device.begin_pass(&pass);
		device.end_pass();
		take("비우기만");
		// 네모 비우기. (가위에 걸리지 않고, 채널과 색 판을 골라, 판 밖은 잘린다)
		device.begin_pass(&PassDescriptor { color_actions: [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], ..pass });
		device.set_viewport(FULL_RECT);
		device.set_scissor(Some([0, 0, 1, 1]));
		device.clear_rect([4, 6, 12, 9], &[Some([1.0, 0.0, 0.0, 0.5]), Some([7.0, 8.0, 9.0, 10.0]), None], [true; 4], None, None);
		device.clear_rect([-5, 20, 20, 40], &[Some([0.0, 1.0, 0.0, 0.0]), None, Some([0.5, 0.25, 0.75, 1.0])], [true, true, false, false], None, None);
		device.clear_rect([10, 0, 10, 32], &[], [true; 4], Some(0.1), Some((0x5A, 0x3C)));
		device.clear_rect([0, 0, 0, 0], &[Some([1.0; 4])], [true; 4], Some(0.0), Some((0, 255)));
		// 비운 깊이와 스텐실을 시험으로 읽는다.
		let equal = StencilFace { compare: CompareFunction::Equal, operations: [StencilOperation::Keep; 3] };
		painter.paint_in_pass(&Paint { state: RenderState { color_attachment_mask: 1, depth: Some((CompareFunction::Greater, false)), ..create_state() }, vertex_list: create_rect([-1.0, -1.0, 1.0, -0.5], -0.4, [1.0, 1.0, 0.0, 1.0]), ..painter.describe(target, [SIZE, SIZE]) });
		painter.paint_in_pass(&Paint { state: RenderState { color_attachment_mask: 1, stencil: Some(StencilFaces { front: equal, back: equal, read_mask: 255, write_mask: 0 }), ..create_state() }, stencil_reference: 0x1B, vertex_list: create_rect([-1.0, 0.5, 1.0, 1.0], 0.0, [0.0, 1.0, 1.0, 1.0]), ..painter.describe(target, [SIZE, SIZE]) });
		device.end_pass();
		take("네모 비우기");
		// 버리고 연 패스는 다 덮어 그린다.
		painter.begin_pass(Some(target), LoadAction::Discard, [0.0; 4]);
		device.clear_rect(FULL_RECT, &[Some([0.1; 4]), Some([1.0; 4]), Some([0.2; 4])], [true; 4], Some(1.0), Some((0, 255)));
		device.end_pass();
		take("버리고 덮기");
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 멀티샘플. (패스를 닫으면서 풀기, 패스 밖에서 풀기, 미리 알리지 않은 판, 깊이, 일부만 풀기)
//==============================================================================
#[test]
fn multisample_resolves_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		for (name, color_format) in [("Rgba8Unorm", TextureFormat::Rgba8Unorm), ("Rgba16Float", TextureFormat::Rgba16Float), ("Rgb8Unorm", TextureFormat::Rgb8Unorm)] {
			let surface = |format: TextureFormat| {
				let surface = device.create_surface(&SurfaceDescriptor { label: "표본 넷", format, size: [SIZE, SIZE], sample_count: 4 }).expect("표면");
				assert_eq!(device.read_surface_sample_count(surface), 4);
				RenderTargetAttachment::Surface(surface)
			};
			let source = device.create_render_target(&RenderTargetDescriptor { label: "멀티샘플", colors: &[Some(surface(color_format))], depth_stencil: Some(surface(TextureFormat::Depth24Stencil8)), resolve_source: None }).expect("판");
			assert_eq!(device.read_target_signature(Some(source)).sample_count, 4);
			let color = device.create_texture(&TextureDescriptor::new_target_plane("푼 색", color_format, [SIZE, SIZE], sampler)).expect("텍스처");
			let depth = device.create_texture(&TextureDescriptor::new_target_plane("푼 깊이", TextureFormat::Depth24Stencil8, [SIZE, SIZE], sampler)).expect("텍스처");
			let resolve = device.create_render_target(&RenderTargetDescriptor { label: "풀 판", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::new_plane(depth)), resolve_source: Some(source) }).expect("판");
			let (other, _) = painter.create_target([SIZE, SIZE], &[color_format], None);
			let (view, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
			let vertex_list: Vec<f32> = [[-0.9, -0.8, -0.5], [0.85, -0.3, 0.2], [-0.2, 0.95, 0.6]].iter().flat_map(|[x, y, z]: &[f32; 3]| [*x, *y, *z, 1.0, 0.6, 0.2, 0.8]).collect();
			let draw = || {
				painter.begin_pass(Some(source), LoadAction::Clear, [0.1, 0.2, 0.3, 0.4]);
				painter.paint_in_pass(&Paint { state: RenderState { depth: Some((CompareFunction::Less, true)), ..create_state() }, vertex_list: vertex_list.clone(), ..painter.describe(source, [SIZE, SIZE]) });
			};
			// 연 패스를 닫으면서 색과 깊이를 푼다. (두 번째부터는 풀 자리를 미리 걸고 연다)
			for turn in 0..3 {
				painter.begin_pass(Some(resolve), LoadAction::Clear, [0.9; 4]);
				device.end_pass();
				draw();
				device.resolve_target(&ResolveDescriptor { is_depth: true, is_stencil: true, is_source_discarded: turn != 1, ..ResolveDescriptor::new_color(source, Some(resolve), [SIZE, SIZE]) });
				album.take(device, format!("{} 닫으면서 풀기 {}", name, turn), Some(resolve), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
				painter.paint(&Paint { fragment_source: PLANE_SOURCE, texture_list: vec![("image", Some(depth), None)], state: RenderState { color_write: [true, false, false, false], ..create_state() }, ..painter.describe(view, [SIZE, SIZE]) });
				// 어느 표본을 고르는지는 장치마다 다르다. 가장자리의 화소는 견주지 않는다.
				album.take_loose(device, format!("{} 푼 깊이 {}", name, turn), Some(view), 0, FULL_RECT, TextureFormat::Rgba8Unorm, 96);
			}
			// 색만 닫으면서, 깊이는 뒤에 따로.
			draw();
			device.resolve_target(&ResolveDescriptor::new_color(source, Some(resolve), [SIZE, SIZE]));
			device.resolve_target(&ResolveDescriptor::new_depth(source, Some(resolve), [SIZE, SIZE], false));
			album.take(device, format!("{} 색을 닫으면서", name), Some(resolve), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			// 미리 알리지 않은 판에.
			draw();
			device.resolve_target(&ResolveDescriptor::new_color(source, Some(other), [SIZE, SIZE]));
			album.take(device, format!("{} 모르던 판에", name), Some(other), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			// 풀지 않고 닫은 뒤 일부만 옮긴다.
			draw();
			device.end_pass();
			painter.begin_pass(Some(other), LoadAction::Clear, [0.0; 4]);
			device.end_pass();
			device.blit(&BlitDescriptor::new_color(Some(source), [4, 5, 25, 29], Some(other), [4, 5, 25, 29]));
			album.take(device, format!("{} 일부만", name), Some(other), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			// 그리지 않은 패스도 비운 것을 푼다.
			painter.begin_pass(Some(source), LoadAction::Clear, [0.6, 0.5, 0.4, 0.3]);
			device.resolve_target(&ResolveDescriptor::new_color(source, Some(resolve), [SIZE, SIZE]));
			album.take(device, format!("{} 비우고 풀기", name), Some(resolve), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		device.end_frame().expect("프레임");
	});
}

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
/// 알파로 표본 덮기. (무늬는 장치마다 다르니 평균만 본다)
//==============================================================================
#[test]
fn alpha_to_coverage_covers_the_same_ratio() {
	if !has_shader_tools() {
		return;
	}
	let run = |device: &dyn GraphicsDevice| -> Vec<f32> {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let surface = device.create_surface(&SurfaceDescriptor { label: "표본 넷", format: TextureFormat::Rgba8Unorm, size: [SIZE, SIZE], sample_count: 4 }).expect("표면");
		let source = device.create_render_target(&RenderTargetDescriptor { label: "멀티샘플", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).expect("판");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let mean_list = [0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|alpha| {
			painter.begin_pass(Some(source), LoadAction::Clear, [0.0; 4]);
			painter.paint_in_pass(&Paint { state: RenderState { is_alpha_to_coverage: true, ..create_state() }, vertex_list: create_quad(0.0, [1.0, 1.0, 1.0, *alpha]), ..painter.describe(source, [SIZE, SIZE]) });
			device.resolve_target(&ResolveDescriptor::new_color(source, Some(target), [SIZE, SIZE]));
			let mut bytes = vec![0; (SIZE * SIZE * 4) as usize];
			device.read_target(Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
			bytes.chunks_exact(4).map(|pixel| f32::from(pixel[0])).sum::<f32>() / (SIZE * SIZE) as f32 / 255.0
		}).collect();
		device.end_frame().expect("프레임");
		mean_list
	};
	let opengl_list = run(&gldevice::GlDevice::new(create_opengl()));
	let metal_list = run(&create_metal());
	println!("알파로 덮은 몫: GL {:?}, Metal {:?}", opengl_list, metal_list);
	for (left, right) in opengl_list.iter().zip(&metal_list) {
		assert!((left - right).abs() < 0.02, "{} {}", left, right);
	}
}

//==============================================================================
/// 옮기기와 읽기. (크기 바꾸기, 뒤집기, 판 밖, 형식 바꾸기, 깊이와 스텐실, 큐브의 면과 층으로)
//==============================================================================
#[test]
fn copies_and_reads_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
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
		let format_list = [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgba32Float, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba8UnormSrgb];
		for source_format in format_list {
			let (source, _) = painter.create_target([SIZE, SIZE], &[source_format], None);
			painter.paint(&Paint { fragment_source: pattern, ..painter.describe(source, [SIZE, SIZE]) });
			album.take(device, format!("{:?} 를 Rgba8Unorm 로 읽기", source_format), Some(source), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
			album.take(device, format!("{:?} 를 Rgba32Float 로 읽기", source_format), Some(source), 0, [3, 5, 11, 7], TextureFormat::Rgba32Float);
			// sRGB 판에서 다른 형식으로 옮길 때 맥의 GL 은 값을 풀지 않는다. (GL 과 웹의 규격은 푼다, 이 장치는 규격대로다)
			let target_format_list: &[TextureFormat] = if source_format == TextureFormat::Rgba8UnormSrgb { &[TextureFormat::Rgba8UnormSrgb] } else { &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm] };
			for target_format in target_format_list.iter().copied() {
				let (target, _) = painter.create_target([SIZE, SIZE], &[target_format], None);
				for (name, source_rect, target_rect, is_linear) in [
					("통째", [0, 0, 32, 32], [0, 0, 32, 32], false), ("일부", [3, 4, 20, 22], [8, 1, 25, 19], false), ("늘리기", [4, 4, 12, 12], [0, 0, 32, 32], false), ("선형으로 줄이기", [0, 0, 32, 32], [2, 3, 18, 19], true), ("뒤집기", [0, 0, 32, 32], [0, 32, 32, 0], false), ("왼쪽 밖", [0, 0, 32, 32], [-8, -8, 24, 24], false),
				] {
					painter.begin_pass(Some(target), LoadAction::Clear, [0.0, 0.0, 0.0, 1.0]);
					device.end_pass();
					device.blit(&BlitDescriptor { is_linear, ..BlitDescriptor::new_color(Some(source), source_rect, Some(target), target_rect) });
					album.take(device, format!("{:?} 에서 {:?} {}", source_format, target_format, name), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
				}
			}
		}
		// 판을 텍스처로. (면, 층, 밉 단계, 판 밖)
		let (source, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		painter.paint(&Paint { fragment_source: pattern, ..painter.describe(source, [SIZE, SIZE]) });
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		for (name, shape) in [("2D", TextureShape::Flat), ("큐브", TextureShape::Cube), ("배열", TextureShape::Array(6)), ("3D", TextureShape::Volume(8))] {
			let texture = device.create_texture(&TextureDescriptor { shape, level_count: 2, ..TextureDescriptor::new_target_plane(name, TextureFormat::Rgba8Unorm, [SIZE, SIZE], sampler) }).expect("텍스처");
			let layer = if shape == TextureShape::Flat { 0 } else { 3 };
			let target = device.create_render_target(&RenderTargetDescriptor { label: name, colors: &[Some(RenderTargetAttachment::Texture(TextureView { texture, level: 1, layer }))], depth_stencil: None, resolve_source: None }).expect("판");
			painter.begin_pass(Some(target), LoadAction::Clear, [0.5; 4]);
			device.end_pass();
			device.copy_target_to_texture(Some(source), [2, 7], texture, &TextureRegion { level: 1, layer, origin: [3, 1], size: [12, 14] });
			device.copy_target_to_texture(Some(source), [-4, 28], texture, &TextureRegion { level: 1, layer, origin: [8, 0], size: [8, 8] });
			album.take(device, format!("{} 로 옮기기", name), Some(target), 0, [0, 0, 16, 16], TextureFormat::Rgba8Unorm);
		}
		// 깊이와 스텐실을 옮긴 뒤 시험으로 읽는다.
		let (depth_source, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], Some(TextureFormat::Depth24Stencil8));
		let replace = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Replace; 3] };
		painter.paint(&Paint { state: RenderState { depth: Some((CompareFunction::Always, true)), stencil: Some(StencilFaces { front: replace, back: replace, read_mask: 255, write_mask: 255 }), ..create_state() }, stencil_reference: 9, vertex_list: create_rect([-0.5, -0.75, 0.75, 0.25], -0.5, [1.0; 4]), ..painter.describe(depth_source, [SIZE, SIZE]) });
		for (name, is_depth, is_stencil, target_rect) in [("깊이와 스텐실", true, true, [0, 0, 32, 32]), ("깊이만", true, false, [0, 0, 32, 32]), ("스텐실만", false, true, [0, 0, 32, 32]), ("깊이 줄이기", true, false, [4, 4, 20, 20])] {
			let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], Some(TextureFormat::Depth24Stencil8));
			painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
			device.end_pass();
			device.blit(&BlitDescriptor { is_depth, is_stencil, ..BlitDescriptor::new_depth(Some(depth_source), FULL_RECT, Some(target), target_rect, is_stencil) });
			let equal = StencilFace { compare: CompareFunction::Equal, operations: [StencilOperation::Keep; 3] };
			painter.begin_pass(Some(target), LoadAction::Load, [0.0; 4]);
			let add = BlendState { color: [BlendFactor::One; 2], alpha: [BlendFactor::One; 2], operation: [BlendOperation::Add; 2] };
			painter.paint_in_pass(&Paint { state: RenderState { blend: Some(add), depth: Some((CompareFunction::Greater, false)), ..create_state() }, vertex_list: create_quad(0.0, [1.0, 0.0, 0.0, 0.0]), ..painter.describe(target, [SIZE, SIZE]) });
			painter.paint_in_pass(&Paint { state: RenderState { blend: Some(add), stencil: Some(StencilFaces { front: equal, back: equal, read_mask: 255, write_mask: 0 }), ..create_state() }, stencil_reference: 9, vertex_list: create_quad(0.0, [0.0, 1.0, 0.0, 0.0]), ..painter.describe(target, [SIZE, SIZE]) });
			device.end_pass();
			album.take(device, format!("{} 옮기기", name), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
		device.end_frame().expect("프레임");
	});
}

//==============================================================================
/// 되풀이되는 난수로 고른 부름의 줄. (고르기, 그리기, 비우기, 쓰기, 옮기기, 풀기를 섞는다)
//==============================================================================
#[test]
fn random_calls_match_opengl() {
	let block_vertex_source = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
layout(std140) uniform TestBlock {
	vec4 blockTint;
	vec4 blockShift;
};
uniform vec4 transform;
out vec4 color;
out vec3 coordinate;
void main() {
	color = vertexColor * blockTint;
	coordinate = vertexPosition * 0.5 + 0.5;
	gl_Position = vec4(vertexPosition.xy * transform.xy + transform.zw + blockShift.xy, vertexPosition.z, 1.0);
}
";
	let step_count: usize = std::env::var("VANILLA_RANDOM_STEP_COUNT").ok().and_then(|text| text.parse().ok()).unwrap_or(260);
	let seed_count: u64 = std::env::var("VANILLA_RANDOM_SEED_COUNT").ok().and_then(|text| text.parse().ok()).unwrap_or(6);
	for seed in 1..=seed_count {
		println!("씨앗 {}", seed);
		compare_devices(|device, album| {
			let painter = Painter::new(device);
			let mut sequence = NumberSequence(seed);
			device.begin_frame([SIZE, SIZE]).expect("프레임");
			let mut target_list = Vec::new();
			let mut texture_list = Vec::new();
			for formats in [&[TextureFormat::Rgba8Unorm][..], &[TextureFormat::Rgba16Float], &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba8Unorm]] {
				let (target, textures) = painter.create_target([SIZE, SIZE], formats, Some(TextureFormat::Depth24Stencil8));
				painter.begin_pass(Some(target), LoadAction::Clear, [0.2, 0.3, 0.4, 0.5]);
				device.end_pass();
				target_list.push((target, formats.len()));
				texture_list.extend(textures);
			}
			let own_texture_list: Vec<Vec<TextureHandle>> = vec![vec![texture_list[0]], vec![texture_list[1]], vec![texture_list[2], texture_list[3]]];
			let plain_list: Vec<TextureHandle> = (0..3).map(|index| device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&(0..64).map(|byte| (byte * 37 + index * 50) as u8).collect::<Vec<u8>>()] }), ..TextureDescriptor::new_plane("무늬", TextureFormat::Rgba8Unorm, [4, 4], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat)) }).expect("텍스처")).collect();
			let program_list: Vec<ProgramHandle> = [COLOR_SOURCE, PLANE_SOURCE].iter().map(|fragment_source| {
				let program = painter.open_program(block_vertex_source, fragment_source);
				device.set_program_uniform_block(program, "TestBlock", 3);
				program
			}).collect();
			let vertex_buffer = device.create_buffer(&BufferDescriptor::new_filled("정점", BufferKind::Vertex, BufferUpdate::EveryFrame, &to_bytes(&create_quad(0.0, [1.0; 4])))).expect("버퍼");
			let uniform_buffer = device.create_buffer(&BufferDescriptor::new_filled("블록", BufferKind::Uniform, BufferUpdate::EveryFrame, &to_bytes(&[1.0; 256]))).expect("버퍼");
			let mut builder = VertexInputBuilder::new();
			builder.add_buffer(vertex_buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
			let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
			let mut open_target: Option<usize> = None;
			let mut read_set: Vec<TextureHandle> = Vec::new();
			for step in 0..step_count {
				match sequence.read(16) {
					0 | 1 => {
						if open_target.take().is_some() {
							device.end_pass();
						}
						let target_index = sequence.read(3);
						let load_action = sequence.pick(&[LoadAction::Load, LoadAction::Load, LoadAction::Clear]);
						painter.begin_pass(Some(target_list[target_index].0), load_action, [sequence.read_ratio(), sequence.read_ratio(), 0.5, 1.0]);
						device.set_vertex_input(Some(vertex_input));
						device.set_viewport(FULL_RECT);
						device.set_uniform_buffer(3, uniform_buffer, None);
						open_target = Some(target_index);
						read_set.clear();
					}
					2 => {
						if let Some(target_index) = open_target {
							let color = [sequence.read_ratio(), sequence.read_ratio(), sequence.read_ratio(), 1.0];
							let rect = [sequence.read(30) as i32 - 5, sequence.read(30) as i32 - 5, sequence.read(20) as i32, sequence.read(20) as i32];
							let color_list = vec![Some(color); target_list[target_index].1];
							let depth = (sequence.read(2) == 0).then_some(0.4);
							let stencil = (sequence.read(2) == 0).then_some((sequence.read(4) as u8, 255));
							device.clear_rect(rect, &color_list, [true, true, sequence.read(2) == 0, true], depth, stencil);
						}
					}
					3 => {
						// 정점을 통째로 바꾸거나 일부만 고친다.
						if sequence.read(2) == 0 {
							// 모서리를 화소의 배수에 둔다. (옮김이 0.2 ~ 0.4 화소를 더해, 모서리가 화소의 가운데에 걸리지 않는다)
							let (left, bottom) = (sequence.read(22) as f32 / 16.0 - 1.0, sequence.read(22) as f32 / 16.0 - 1.0);
							let color = [sequence.read_ratio(), sequence.read_ratio(), sequence.read_ratio(), sequence.read_ratio()];
							let depth = sequence.read_ratio() - 0.5;
							device.write_buffer(vertex_buffer, 0, &to_bytes(&create_rect([left, bottom, left + 0.875, bottom + 0.75], depth, color)), true);
						}
						else {
							device.write_buffer(vertex_buffer, 12 + 28 * sequence.read(6), &to_bytes(&[sequence.read_ratio(), 1.0]), false);
						}
					}
					4 => {
						device.write_buffer(uniform_buffer, sequence.read(4) * 256, &to_bytes(&[sequence.read_ratio(), sequence.read_ratio(), 1.0, 1.0]), false);
					}
					5 => {
						// 패스가 읽은 텍스처에 쓰는 것은 앞단이 패스를 닫고 한다.
						let texture = sequence.pick(&plain_list);
						if read_set.contains(&texture) && open_target.take().is_some() {
							device.end_pass();
							read_set.clear();
						}
						let region = TextureRegion { level: 0, layer: 0, origin: [sequence.read(3) as u32, sequence.read(3) as u32], size: [2, 2] };
						let region = TextureRegion { origin: region.origin.map(|place| place.min(2)), ..region };
						let bytes: Vec<u8> = (0..16).map(|_| sequence.read(256) as u8).collect();
						device.write_texture(texture, &region, TextureFormat::Rgba8Unorm, &bytes, 8);
					}
					6 => {
						if open_target.take().is_some() {
							device.end_pass();
						}
						let (source, target) = (sequence.read(3), sequence.read(3));
						if source != target {
							// 원본의 가로와 세로를 홀수로 둔다. (짝수면 두 텍셀의 경계를 딱 읽는 화소가 생기고, 어느 쪽인지는 정해져 있지 않다)
							let left = sequence.read(4) as i32 * 2 + 1;
							device.blit(&BlitDescriptor::new_color(Some(target_list[source].0), [left, 2, 28, 29], Some(target_list[target].0), [1, sequence.read(8) as i32, 30, 26]));
						}
					}
					7 => {
						if step % 3 == 0 {
							if open_target.take().is_some() {
								device.end_pass();
							}
							device.end_frame().expect("프레임");
							device.begin_frame([SIZE, SIZE]).expect("프레임");
						}
					}
					_ => {
						let Some(target_index) = open_target else {
							continue;
						};
						let is_textured = sequence.read(2) == 1;
						let program = program_list[usize::from(is_textured)];
						let blend = (sequence.read(2) == 0).then_some(BlendState { color: [BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha], alpha: [BlendFactor::One, BlendFactor::OneMinusSourceAlpha], operation: [BlendOperation::Add; 2] });
						let depth = (sequence.read(2) == 0).then_some((sequence.pick(&COMPARE_LIST), sequence.read(2) == 0));
						let face = StencilFace { compare: sequence.pick(&COMPARE_LIST), operations: [StencilOperation::Keep, StencilOperation::Increment, sequence.pick(&[StencilOperation::Replace, StencilOperation::Invert, StencilOperation::Zero])] };
						let stencil = (sequence.read(3) == 0).then_some(StencilFaces { front: face, back: face, read_mask: 255, write_mask: 0x3F });
						// 붙은 색 판과 하나도 겹치지 않는 비트는 앞단이 색 쓰기까지 끄고 넘긴다. 여기서는 늘 하나는 겹치게 고른다.
						let color_attachment_mask = if target_list[target_index].1 == 1 { sequence.pick(&[0xFF, 1]) } else { sequence.pick(&[0xFF, 0xFF, 1, 2]) };
						let state = RenderState { blend, depth, stencil, color_attachment_mask, cull: sequence.pick(&[None, None, Some(Face::Back)]), color_write: sequence.pick(&[[true; 4], [true; 4], [true, false, true, false]]), ..create_state() };
						device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state, target: device.read_target_signature(Some(target_list[target_index].0)) }).expect("파이프라인");
						device.set_stencil_reference(sequence.read(4) as u8);
						if is_textured {
							let mut choice_list = plain_list.clone();
							choice_list.extend(texture_list.iter().filter(|texture| !own_texture_list[target_index].contains(texture)));
							let texture = sequence.pick(&choice_list);
							read_set.push(texture);
							device.set_texture(1, Some(texture), None);
							let location = device.find_uniform(program, "image").expect("유니폼");
							device.write_uniform(program, &location, UniformValue::Int(1, &[1]));
							let location = device.find_uniform(program, "coordinateTransform").expect("유니폼");
							device.write_uniform(program, &location, UniformValue::Float(4, &[1.0 + sequence.read(3) as f32, 1.0, 0.0, 0.0]));
						}
						if sequence.read(3) == 0 {
							device.set_uniform_buffer(3, uniform_buffer, Some((sequence.read(4) * 256, 32)));
						}
						if sequence.read(3) == 0 {
							let scissor = [sequence.read(20) as i32 - 3, sequence.read(20) as i32 - 3, sequence.read(30) as i32, sequence.read(30) as i32];
							device.set_scissor((sequence.read(3) != 0).then_some(scissor));
						}
						let location = device.find_uniform(program, "transform").expect("유니폼");
						// 화소의 가운데를 지나는 모서리를 피한다. (어느 쪽이 덮는지는 정해져 있지 않다)
						device.write_uniform(program, &location, UniformValue::Float(4, &[1.0, 1.0, (sequence.read(9) as f32 - 4.0) / 16.0 - 1.0 + 0.0137, (sequence.read(9) as f32 - 4.0) / 16.0 - 1.0 + 0.0213]));
						device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
					}
				}
			}
			if open_target.is_some() {
				device.end_pass();
			}
			for (index, (target, color_count)) in target_list.iter().enumerate() {
				for attachment_index in 0..*color_count {
					album.take(device, format!("씨앗 {} 판 {} 색 {}", seed, index, attachment_index), Some(*target), attachment_index, FULL_RECT, TextureFormat::Rgba32Float);
				}
			}
			device.end_frame().expect("프레임");
		});
	}
}
