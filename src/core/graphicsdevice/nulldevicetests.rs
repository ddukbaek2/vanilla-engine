//==============================================================================
//! 빈 장치의 시험. (GL 컨텍스트를 짓지 않으므로 GPU 가 없는 기계에서도 돈다)
//! - 장치의 답이 서로 맞는지 본다. 유니폼의 자리와 샘플러의 목록, 속성의 자리, 정점 꼴의 번호, 판의 꼴이다.
//! - 엔진의 조각을 검사 장치로 감싼 빈 장치에서 끝까지 돌린다. 읽은 값으로 갈라지는 자리(판 읽기, 그림 되읽기, 정점 되읽기, 큐브 찍기와 거르기)가 0 으로도 도는지 본다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphicsdevice::checkdevice::CheckDevice;
use crate::core::graphicsdevice::nulldevice::NullDevice;
use crate::core::graphicsdevice::*;
use std::rc::Rc;

/// 화면의 한 변. (픽셀)
const SIZE: u32 = 64;

const VERTEX_SOURCE: &str = "#version 300 es
in vec4 vertexColor;
in uvec4 vertexNumbers;
layout(location = 0) in vec3 vertexPosition;
in mat4 instanceMatrix;
in vec4 instanceTint;
uniform vec2 shifts[3];
void main() {
	gl_Position = instanceMatrix * (vec4(vertexPosition, 1.0) + vertexColor * float(vertexNumbers.x) + shifts[2].xyxy) * instanceTint;
}
";
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
uniform sampler2D planes[2];
uniform samplerCube sky;
uniform float unusedValue;
out vec4 colorOutput;
void main() {
	colorOutput = texture(planes[1], vec2(0.0)) * texture(sky, vec3(1.0));
}
";

//==============================================================================
/// 검사 장치로 감싼 빈 장치를 끼운 컨텍스트. (앞단이 약속을 어기면 멈춘다)
//==============================================================================
fn create_context() -> Rc<GlContext> {
	GlContext::new_installed(Box::new(CheckDevice::new(Box::new(NullDevice::new(4)))), [SIZE, SIZE])
}

//==============================================================================
/// 프로그램의 물음에 셰이더 글의 선언대로 답한다. (배열의 원소마다의 자리, 고른 속성 자리, 비켜 놓은 속성 자리)
//==============================================================================
#[test]
fn program_answers_follow_the_source() {
	let device = NullDevice::new(1);
	let create_program = |fragment_source: &str| device.create_program(&ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[("vertexColor", 2), ("vertexPosition", 9)], uniform_blocks: &[], is_deferred: false });
	let program = create_program(FRAGMENT_SOURCE).unwrap();
	let find_uniform = |name: &str| device.find_uniform(program, name).map(|location| location.0);
	assert_eq!(find_uniform("shifts"), find_uniform("shifts[0]"));
	let location_list: Vec<u32> = ["shifts[0]", "shifts[1]", "shifts[2]", "planes[0]", "planes[1]", "sky"].iter().map(|name| find_uniform(name).unwrap()).collect();
	assert_eq!(location_list.iter().collect::<std::collections::HashSet<_>>().len(), 6, "원소마다 자리가 다르다: {:?}", location_list);
	assert_eq!(["shifts[3]", "planes[2]", "sky[0]", "unusedValue", "missing"].map(find_uniform), [None; 5]);
	for sampler in device.list_samplers(program) {
		assert!((0..sampler.count).all(|index| sampler.count == 1 || find_uniform(&format!("{}[{}]", sampler.name, index)).is_some()), "{:?}", sampler);
		assert!(find_uniform(&sampler.name).is_some());
	}
	// 글에 적힌 자리가 고른 자리보다 먼저이고, 행렬은 빈 자리 넷을 이어 쓴다.
	let attribute_list = ["vertexPosition", "vertexColor", "vertexNumbers", "instanceMatrix", "instanceTint", "missing"].map(|name| device.find_attribute(program, name));
	assert_eq!(attribute_list, [Some(0), Some(2), Some(1), Some(3), Some(7), None]);
	assert_eq!(device.list_integer_attributes(program), ["vertexNumbers"]);
	assert!(create_program("#version 300 es\n").unwrap_err().contains("main 이 없습니다"));
	device.delete_program(program);
	assert_eq!(device.find_uniform(program, "sky"), None);
}

//==============================================================================
/// 한도와 형식과 판의 꼴과 정점 꼴의 번호가 엔진이 기대는 대로다.
//==============================================================================
#[test]
fn resource_answers_are_consistent() {
	let device = NullDevice::new(4);
	let limits = device.get_limits();
	assert!(limits.maximum_viewport_size[0] > 0 && limits.maximum_texture_units > 0 && limits.maximum_vertex_attributes > 0 && limits.maximum_color_attachments > 0 && limits.uniform_offset_alignment > 0);
	for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Depth24Stencil8] {
		assert!(!device.read_format_support(format).sample_counts.is_empty(), "{:?}", format);
	}
	assert!(device.read_format_support(TextureFormat::R8Uint).sample_counts.is_empty());
	let screen = device.read_target_signature(None);
	assert_eq!((screen.colors[0], screen.colors[1], screen.depth_stencil, screen.sample_count), (Some(TextureFormat::Rgba8Unorm), None, Some(TextureFormat::Depth24Stencil8), 4));
	assert_eq!([0, 1, 2, 3, 9].map(|sample_count| NullDevice::new(sample_count).read_target_signature(None).sample_count), [1, 1, 2, 2, 4]);

	// 판의 꼴은 지을 때의 것이고, 붙인 것을 바꾸면 따라간다.
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let [color, float] = [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float].map(|format| device.create_texture(&TextureDescriptor::new_target_plane("색", format, [4, 4], sampler)).unwrap());
	let depth = device.create_surface(&SurfaceDescriptor { label: "깊이", format: TextureFormat::Depth24, size: [4, 4], sample_count: 4 }).unwrap();
	let target = device.create_render_target(&RenderTargetDescriptor { label: "판", colors: &[None, Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::Surface(depth)), resolve_source: None }).unwrap();
	let signature = device.read_target_signature(Some(target));
	assert_eq!((signature.colors[0], signature.colors[1], signature.depth_stencil, signature.sample_count), (None, Some(TextureFormat::Rgba8Unorm), Some(TextureFormat::Depth24), 4));
	device.set_render_target_view(target, 0, Some(&TextureView { texture: float, level: 0, layer: 0 }));
	device.set_render_target_view(target, 1, None);
	assert_eq!(device.read_target_signature(Some(target)).colors[..2], [Some(TextureFormat::Rgba16Float), None]);

	// 정점 꼴의 번호는 0 이 아니고, 속성의 차례가 달라도 꼴이 같으면 같다.
	let buffer = device.create_buffer(&BufferDescriptor::new_empty("정점", BufferKind::Vertex, BufferUpdate::Rarely, 64)).unwrap();
	let attributes = [VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float2, offset: 0 }, VertexAttribute { location: 1, buffer_slot: 0, format: VertexFormat::Float2, offset: 8 }];
	let layouts = [VertexBufferLayout { stride: 16, is_per_instance: false }];
	let create_vertex_input = |attributes: &[VertexAttribute]| device.create_vertex_input(&VertexInputDescriptor { attributes, layouts: &layouts, buffers: &[(buffer, 0)], index: None }).unwrap();
	let [first, same, other] = [create_vertex_input(&attributes), create_vertex_input(&[attributes[1], attributes[0]]), create_vertex_input(&attributes[..1])];
	let empty = device.create_vertex_input(&VertexInputDescriptor::default()).unwrap();
	let [first_number, same_number, other_number, empty_number] = [first, same, other, empty].map(|vertex_input| device.read_vertex_layout(vertex_input));
	assert!(first_number == same_number && first_number != other_number && empty_number != 0 && ![first_number, other_number].contains(&empty_number));
	device.add_vertex_attributes(other, &VertexInputDescriptor { attributes: &attributes[1..], layouts: &layouts, buffers: &[(buffer, 0)], index: None });
	assert!(![0, first_number, other_number].contains(&device.read_vertex_layout(other)));
	device.delete_vertex_input(first);
	assert_eq!(device.read_vertex_layout(first), 0);

	// 읽기는 0 이고, 자리가 모자라면 까닭을 준다.
	device.write_buffer(buffer, 0, &[1; 32], true);
	assert_eq!(device.read_buffer(buffer), [0; 32]);
	let mut bytes = [9; 20];
	device.read_target(Some(target), 0, [0, 0, 2, 2], TextureFormat::Rgba8Unorm, &mut bytes).unwrap();
	assert_eq!(bytes, [[0; 16].as_slice(), &[9; 4]].concat()[..]);
	assert!(device.read_target(Some(target), 0, [0, 0, 3, 2], TextureFormat::Rgba8Unorm, &mut bytes).unwrap_err().contains("24 바이트"));
}

//==============================================================================
/// 2D 그리기와 그림 되읽기와 판 읽기가 GL 없이 끝까지 돌고, 읽은 것은 0 이다.
//==============================================================================
#[test]
fn drawing_runs_without_opengl() {
	use crate::base::color::Color;
	use crate::base::rect::Rect;
	use crate::base::vector2::Vector2;
	use crate::core::graphic::{BlendMode, Graphic};
	use crate::core::image::Image;
	use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	let gl = create_context();
	let mut graphic = Graphic::new_with_context(gl.clone(), false, crate::core::colorspace::ColorSpace::Gamma).expect("그래픽");
	let gl: &GlContext = &gl;
	let render_target = RenderTarget::new(gl, SIZE as i32, SIZE as i32, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
	for _ in 0..2 {
		let image = Image::create_from_pixels(4, 4, vec![200; 64]);
		gl.begin_device_frame([SIZE, SIZE]);
		render_target.bind(gl);
		graphic.apply_settings(SIZE as i32, SIZE as i32);
		graphic.set_fill_color(Color::create_from_bytes(40, 80, 160, 255));
		graphic.draw_rect(Rect::create(0.0, 0.0, 64.0, 64.0));
		graphic.begin_clip_rect(Rect::create(8.0, 8.0, 40.0, 44.0), 6.0);
		graphic.set_blend_mode(BlendMode::Overlay);
		graphic.draw_circle(Vector2::create(20.0, 20.0), 12.0);
		graphic.set_blend_mode(BlendMode::Normal);
		graphic.end_clip_rect();
		graphic.begin_opacity_layer();
		graphic.draw_image(&image, Vector2::create(4.0, 4.0), Vector2::create(16.0, 16.0));
		// 한 화소짜리 그림은 밉 단계가 하나라, 앞단이 밉맵 짓기를 장치에 넘기지 않는다.
		graphic.draw_image(&Image::create_from_pixels(1, 1, vec![200; 4]), Vector2::create(24.0, 4.0), Vector2::create(16.0, 16.0));
		graphic.end_opacity_layer();
		graphic.draw_backdrop_blur(Rect::create(4.0, 30.0, 40.0, 24.0), 5.0, 4.0);
		graphic.draw_fill_text("ab", 10.0, 50.0);
		// 올리며 놓은 그림의 픽셀을 되읽는다.
		assert!(!image.has_pixels() && graphic.restore_image_pixels(&image));
		assert_eq!(*image.get_pixels(), [0; 64]);
		graphic.end_frame();
		assert_eq!(render_target.read_pixels(gl, 0), (SIZE, SIZE, vec![0; (SIZE * SIZE * 4) as usize]));
		gl.end_device_frame();
	}
}

//==============================================================================
/// 정점 되읽기와 프로브 찍기와 큐브 거르기가 GL 없이 끝까지 돌고, 읽은 것은 0 이다.
//==============================================================================
#[test]
fn readbacks_run_without_opengl() {
	use crate::graphics3d::cubemapfilter::{CubeFaceTarget, CubeMapFilter};
	use crate::graphics3d::probecapture::{ProbeCaptureTarget, ProbeCaptureView};
	use crate::graphics3d::proceduralsky::PROCEDURAL_SKY_VECTOR_COUNT;
	use crate::graphics3d::toon::meshbuilder::{create_box_geometry, MeshBuilder, ToonPartOptions, VERTEX_FLOAT_COUNT};
	use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer};
	use crate::Matrix4;
	let gl = create_context();
	crate::core::glstatecache::attach(&gl);
	let gl: &GlContext = &gl;
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#ffffff", ToonPartOptions::default());
	let arrays = builder.read_arrays();
	let mesh = renderer.create_mesh(gl, &arrays).expect("모형");
	let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
	gl.begin_device_frame([SIZE, SIZE]);

	// 노멀을 고치려면 정점을 되읽는다.
	renderer.update_mesh_normals(gl, &mesh, &vec![1.0; vertex_count * 3], 0).expect("노멀");
	assert!(renderer.update_mesh_normals(gl, &mesh, &vec![1.0; vertex_count * 3 + 3], 0).is_err(), "읽은 길이로 정점 수를 안다");

	for is_float in [false, true] {
		// 프로브의 여섯 면.
		let capture_target = ProbeCaptureTarget::new(gl, 8, false, is_float).expect("찍을 판");
		capture_target.begin_pass(gl);
		for face in 0..6 {
			capture_target.draw_face(gl, &mut renderer, &ProbeCaptureView::new([0.0; 3], face, 8, 0.1, 10.0, false), &mut |renderer, _| renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default()));
		}
		let face_list = capture_target.read_faces(gl);
		capture_target.end_pass(gl);
		assert!(face_list.len() == 6 && face_list.iter().all(|face| *face == [0.0; 256]));
		capture_target.destroy(gl);

		// 큐브의 여섯 면.
		let filter = CubeMapFilter::new(gl).expect("거르개");
		let texture = CubeMapFilter::create_cube_texture(gl, 8, 1, is_float).expect("큐브");
		filter.begin_pass(gl);
		for face in 0..6 {
			filter.draw_sky(gl, &[0.5; PROCEDURAL_SKY_VECTOR_COUNT * 4], &CubeFaceTarget { texture, size: 8, level: 0, face }).expect("하늘");
		}
		let face_list = filter.read_faces(gl, texture, 8, 0, is_float);
		filter.end_pass(gl);
		assert!(face_list.len() == 6 && face_list.iter().all(|face| *face == [0.0; 256]));
		gl.delete_device_texture(texture);
		filter.destroy(gl);
	}
	gl.end_device_frame();
}
