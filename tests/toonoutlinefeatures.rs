//==============================================================================
//! 툰 바깥선 갈래(꼭짓점 깊이 밀기, 굵기 텍스처, 색 텍스처, 바탕색 섞기)의 찍기 시험. (원본 tests/graphics3d/toonoutlinefeatureschrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 회색 구(#808080, 바깥선 굵기 0.08)를 화면 세 칸에 하나씩 그린다.
//!   해는 앞에서 오고 선 색은 sRGB (0.2, 0.4, 0.6) 이다. 탐침은 칸마다 구 위쪽 바깥선 테의 화소다. (감마 색 공간이라 선 색과 바탕색을 sRGB 그대로 곱한다, 해 빛색은 흰색)
//! - 끈 값은 화소가 그대로다: 깊이 밀기가 없는 모형의 outline_vertex_depth_scale, 몫 0 의 바탕색 꼴, R 255 굵기 텍스처는 주지 않은 그리기와 같다.
//! - 굵기 텍스처 R 0 은 그 칸의 선이 사라진다. (탐침이 바탕 색)
//! - 색 텍스처는 선 색에 곱한다. 바탕색 섞기: Multiply 는 선 색 x mix(1, 바탕, 몫), Replace 는 mix(선 색, 바탕 x 배, 몫), 틴트와 바탕색 텍스처도 바탕에 곱한다. 탐침을 손셈과 견준다. (반올림 차 1 까지)
//!   선형 색 공간 렌더러의 Multiply 는 선형 값으로 곱하고 sRGB 로 돌린 값이다.
//! - 꼭짓점 깊이 밀기: 큰 구 앞의 작은 구 껍데기만 0.5 밀면 큰 구 몸 위의 안쪽 선은 사라지고(탐침이 바깥선 없는 그리기의 몸 화소) 바탕 위의 바깥 선은 남는다.
//!   MeshBuilder 의 depth_offsets 로 지은 모형과 GLB(tests/assets/outlinedepthprobe.glb, 작은 구의 COLOR_0 R 1)를 outline_depth_from_vertex_color R, outline_depth_scale 0.5 로 읽은 모형은 깊이 밀기 배열과 화소가 같다.
//! - 껍데기 꼭짓점 색의 GPU 버퍼(점마다 12 바이트)는 바탕색을 섞는 바깥선을 처음 그릴 때만 올라간다. 섞지 않고 그린 동안에는 없고, 한 번 올린 뒤에는 늘지 않고, 모형을 지우면 함께 지워진다.
//!   색을 올리기 전에 인스턴스 버퍼로 그린 적이 있는 모형도 같은 색으로 그리고, 색이 다른 두 부품을 한 모형으로 지은 것과 따로 지은 것의 화소가 같다(채널마다 1 까지). 점마다 색이 다른 껍데기는 줄여 들고 있던 것과 그대로 들고 있던 것의 화소가 같다.
//! - GL 오류가 없다. 탐침 화소는 원본 시험과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonoutlinefeatures
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_sphere_geometry, read_glb_arrays, ColorSpace, Engine, EngineConfiguration, GlContext, GpuMemoryKind, InstanceLayout3D, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, ToonInstanceBuffer, ToonMesh, ToonMeshArrays, ToonOutlineBaseColorMode, ToonOutlineOptions, ToonOutlineVertexData, ToonPartOptions, ToonRenderer, ToonRendererOptions, ToonTextureOptions, ToonVertexColorChannel, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 480;
/// 찍는 높이.
const HEIGHT: usize = 200;
/// 선 색. (sRGB)
const LINE_COLOR: [f64; 3] = [0.2, 0.4, 0.6];
/// 칸마다 구 위쪽 바깥선 테의 탐침 x. (구 몸 반지름 약 37 화소, 껍데기 약 43 화소, y 는 140)
const PROBE_X_LIST: [usize; 3] = [122, 240, 358];
/// 깊이 밀기 장면의 안쪽 선 탐침. (큰 구 몸 위)
const INNER_PROBE: [usize; 2] = [264, 104];
/// 깊이 밀기 장면의 바깥 선 탐침. (바탕 위)
const OUTER_PROBE: [usize; 2] = [314, 104];

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 다른 화소 수. (RGB 가운데 하나라도 다르면)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

//==============================================================================
/// 채널 하나라도 1 보다 크게 다른 화소 수. (삼각형 차례가 달라 보간의 끝자리가 갈리는 두 모형을 견줄 때)
//==============================================================================
fn count_far_differences(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| (0..3).any(|channel| left[channel].abs_diff(right[channel]) > 1)).count()
}

//==============================================================================
/// 화소 하나. (왼쪽 아래 원점, RGB)
//==============================================================================
fn read_pixel(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> [i32; 3] {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index] as i32, pixels[index + 1] as i32, pixels[index + 2] as i32]
}

//==============================================================================
/// 칸마다 탐침. (PROBE_X_LIST, y 140)
//==============================================================================
fn read_probes(pixels: &[u8]) -> Vec<[i32; 3]> {
	PROBE_X_LIST.iter().map(|pixel_x| read_pixel(pixels, *pixel_x, 140)).collect()
}

//==============================================================================
/// 0 ~ 1 값의 바이트. (255 를 곱해 반올림)
//==============================================================================
fn to_byte(value: f64) -> i32 {
	(value.clamp(0.0, 1.0) * 255.0).round() as i32
}

//==============================================================================
/// sRGB 에서 선형으로. (표준 곡선)
//==============================================================================
fn to_linear(value: f64) -> f64 {
	if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

//==============================================================================
/// 선형에서 sRGB 로. (표준 곡선)
//==============================================================================
fn to_srgb(value: f64) -> f64 {
	if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

//==============================================================================
/// 섞기. (first + (second - first) x amount)
//==============================================================================
fn mix(first: f64, second: f64, amount: f64) -> f64 {
	first + (second - first) * amount
}

//==============================================================================
/// 화소 검사. (채널마다 1 까지 차이)
//==============================================================================
fn check_pixel(check_count: &mut u32, actual: [i32; 3], expected: [i32; 3], message: &str) {
	let is_close = actual.iter().zip(expected.iter()).all(|(left, right)| (left - right).abs() <= 1);
	check(check_count, is_close, &format!("{} ({:?} 기대 {:?})", message, actual, expected));
}

/// 그리기 하나. (모형, x 옮김, 꼴, 인스턴스 버퍼로 그리면 그 버퍼)
struct Draw<'a> {
	mesh: &'a ToonMesh,
	x: f64,
	options: ToonDrawOptions<'a>,
	instance_buffer: Option<&'a ToonInstanceBuffer>,
}

//==============================================================================
/// 한 프레임을 찍는다. (바탕 0.9 회색, rim_scale 0)
//==============================================================================
fn read_frame(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, draw_list: &[Draw]) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.9, 0.9, 0.9, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	for draw in draw_list {
		let options = ToonDrawOptions { rim_scale: 0.0, ..draw.options };
		if let Some(instance_buffer) = draw.instance_buffer {
			renderer.draw_mesh_instance_buffer(gl, draw.mesh, instance_buffer, 1, options);
		}
		else {
			renderer.draw_mesh(gl, draw.mesh, &Matrix4::create_translation(draw.x, 0.0, 0.0), options);
		}
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 회색 구 세 칸. (칸 x -1.6, 0, 1.6)
//==============================================================================
fn read_sphere_frame(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4, options_list: [ToonDrawOptions; 3]) -> Vec<u8> {
	let draw_list: Vec<Draw> = options_list.iter().enumerate().map(|(index, options)| Draw { mesh, x: -1.6 + 1.6 * index as f64, options: *options, instance_buffer: None }).collect();
	read_frame(gl, framebuffer, renderer, view_matrix, projection_matrix, &draw_list)
}

//==============================================================================
/// 큰 구 앞의 작은 구. (GLB 와 같은 f32 자리, has_depth 면 작은 구의 껍데기만 깊이 밀기 0.5)
//==============================================================================
fn create_pair_arrays(has_depth: bool) -> vanilla::ToonMeshArrays {
	let part_list: [(f64, [f64; 3], f64); 2] = [(0.6, [0.0, 0.0, 0.0], 0.0), (0.25, [0.55, 0.05, 0.75], 0.5)];
	let part_value = 0.5f64.powf(1.0 / 2.2);
	let part_color = [part_value; 3];
	let mut builder = MeshBuilder::new();
	for (radius, center, depth_offset) in part_list {
		let geometry = create_sphere_geometry(radius, 16, 12, std::f64::consts::PI);
		let positions: Vec<f64> = geometry.positions.iter().enumerate().map(|(index, value)| ((value + center[index % 3]) as f32) as f64).collect();
		let normals: Vec<f64> = geometry.normals.iter().map(|value| (*value as f32) as f64).collect();
		builder.add_triangles(&positions, &normals, &geometry.indices, &Matrix4::create_identity(), part_color, 0.0, false, None, None);
		let depth_offsets = vec![depth_offset; positions.len() / 3];
		let vertex_data = ToonOutlineVertexData { colors: Some(&part_color), uvs: None, depth_offsets: if has_depth { Some(&depth_offsets) } else { None } };
		builder.add_triangle_shell_with_vertex_data(&positions, &normals, &geometry.indices, &Matrix4::create_identity(), 0.06, None, None, None, Some(&vertex_data));
	}
	builder.read_arrays()
}

//==============================================================================
/// 구 부품들. (x 자리와 색마다 반지름 0.5 구 하나, 바깥선 굵기 0.08)
//==============================================================================
fn create_part_arrays(part_list: &[(f64, &str)]) -> ToonMeshArrays {
	let mut builder = MeshBuilder::new();
	for (x, color) in part_list {
		builder.add_part(&create_sphere_geometry(0.5, 32, 16, std::f64::consts::PI), &Matrix4::create_translation(*x, 0.0, 0.0), color, ToonPartOptions { outline_width: 0.08, ..ToonPartOptions::default() });
	}
	builder.read_arrays()
}

//==============================================================================
/// 점마다 색이 다른 껍데기의 구. (has_far_part 면 화면 밖의 큰 단색 껍데기를 앞에 더한다, 색을 줄여 들고 있는 꼴이 된다)
//==============================================================================
fn create_vertex_color_arrays(has_far_part: bool) -> ToonMeshArrays {
	let mut builder = MeshBuilder::new();
	if has_far_part {
		builder.add_part(&create_sphere_geometry(0.5, 64, 32, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.0, 100.0), "#204060", ToonPartOptions { outline_width: 0.08, ..ToonPartOptions::default() });
	}
	let geometry = create_sphere_geometry(0.5, 32, 16, std::f64::consts::PI);
	let colors: Vec<f64> = geometry.positions.iter().map(|value| value + 0.5).collect();
	builder.add_triangles(&geometry.positions, &geometry.normals, &geometry.indices, &Matrix4::create_identity(), [0.5; 3], 0.0, false, None, None);
	builder.add_triangle_shell_with_vertex_data(&geometry.positions, &geometry.normals, &geometry.indices, &Matrix4::create_identity(), 0.08, None, None, None, Some(&ToonOutlineVertexData { colors: Some(&colors), uvs: None, depth_offsets: None }));
	builder.read_arrays()
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	let (framebuffer, color_texture, depth_renderbuffer) = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);
	// 렌더러와 회색 구. (부품 색과 UV 를 껍데기 점마다 베낀다)
	let create_scene = |color_space: ColorSpace| {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("툰 렌더러");
		renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
		renderer.set_outline_color([LINE_COLOR[0], LINE_COLOR[1], LINE_COLOR[2], 1.0]);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_sphere_geometry(0.5, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#808080", ToonPartOptions { outline_width: 0.08, ..ToonPartOptions::default() });
		let sphere_mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("구 모형");
		(renderer, sphere_mesh)
	};
	let (mut renderer, sphere_mesh) = create_scene(ColorSpace::Gamma);
	let (mut linear_renderer, linear_sphere_mesh) = create_scene(ColorSpace::Linear);
	// 텍스처 짓기. (1 x 1, 거르지 않음)
	let create_texture = |texel: [u8; 4], is_color_data: bool| {
		renderer.create_texture(gl, 1, 1, &texel, ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, is_color_data, ..ToonTextureOptions::default() }).expect("텍스처")
	};
	let width_full_texture = create_texture([255, 255, 255, 255], false);
	let width_zero_texture = create_texture([0, 0, 0, 255], false);
	let color_texture_texel = create_texture([128, 255, 64, 255], true);
	let base_texture = create_texture([255, 128, 0, 255], true);
	// 큰 구 앞의 작은 구. (MeshBuilder 로 지은 것과 GLB 로 읽은 것)
	let pair_arrays = create_pair_arrays(true);
	let pair_mesh = renderer.create_mesh(gl, &pair_arrays).expect("깊이 밀기 모형");
	let pair_plain_mesh = renderer.create_mesh(gl, &create_pair_arrays(false)).expect("깊이 밀기 없는 모형");
	let glb_bytes = std::fs::read(format!("{}/tests/assets/outlinedepthprobe.glb", env!("CARGO_MANIFEST_DIR"))).expect("시험 GLB");
	let glb_options = ToonOutlineOptions { width: 0.06, added_parts: vec![String::from("big"), String::from("small")], outline_depth_from_vertex_color: Some(ToonVertexColorChannel::R), outline_depth_scale: 0.5, ..ToonOutlineOptions::default() };
	let glb_arrays = read_glb_arrays(&glb_bytes, Some(&glb_options), Some(ColorSpace::Gamma)).expect("GLB 읽기");
	let glb_mesh = renderer.create_mesh(gl, &glb_arrays).expect("GLB 모형");
	let plain_options = ToonDrawOptions::default();
	let plain = read_sphere_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, [plain_options; 3]);
	let off = read_sphere_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, [
		ToonDrawOptions { outline_vertex_depth_scale: 3.0, ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 0.0, outline_base_color_mode: ToonOutlineBaseColorMode::Replace, outline_base_color_scale: 2.0, ..plain_options },
		ToonDrawOptions { outline_width_texture: Some(width_full_texture), ..plain_options },
	]);
	let width = read_sphere_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, [
		ToonDrawOptions { outline_width_texture: Some(width_zero_texture), ..plain_options },
		ToonDrawOptions { outline_color_texture: Some(color_texture_texel), ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 1.0, outline_color_texture: Some(color_texture_texel), ..plain_options },
	]);
	let base = read_sphere_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, [
		ToonDrawOptions { outline_base_color_blend: 1.0, ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 0.5, ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 1.0, outline_base_color_mode: ToonOutlineBaseColorMode::Replace, outline_base_color_scale: 0.42, ..plain_options },
	]);
	let base_tint = read_sphere_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, [
		ToonDrawOptions { outline_base_color_blend: 1.0, tint_color: [1.0, 0.5, 0.5, 1.0], ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 1.0, base_color_texture: Some(base_texture), ..plain_options },
		ToonDrawOptions { outline_base_color_blend: 0.5, outline_base_color_mode: ToonOutlineBaseColorMode::Replace, ..plain_options },
	]);
	let linear_plain = read_sphere_frame(gl, framebuffer, &mut linear_renderer, &linear_sphere_mesh, &view_matrix, &projection_matrix, [plain_options; 3]);
	let linear_base = read_sphere_frame(gl, framebuffer, &mut linear_renderer, &linear_sphere_mesh, &view_matrix, &projection_matrix, [ToonDrawOptions { outline_base_color_blend: 1.0, ..plain_options }, plain_options, plain_options]);
	// 꼭짓점 깊이 밀기.
	let pair_plain = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &pair_plain_mesh, x: 0.0, options: plain_options, instance_buffer: None }]);
	let pair_depth_off = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &pair_mesh, x: 0.0, options: ToonDrawOptions { outline_vertex_depth_scale: 0.0, ..plain_options }, instance_buffer: None }]);
	let pair_depth = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &pair_mesh, x: 0.0, options: plain_options, instance_buffer: None }]);
	let pair_body = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &pair_mesh, x: 0.0, options: ToonDrawOptions { has_outline: false, ..plain_options }, instance_buffer: None }]);
	let glb_depth = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &glb_mesh, x: 0.0, options: plain_options, instance_buffer: None }]);
	// 껍데기 꼭짓점 색 올리기. (왼쪽 칸 회색 구와 오른쪽 칸 주황 구를 한 모형으로, 인스턴스 버퍼로 먼저 섞지 않고 그린 뒤 섞는다)
	graphic.enable_gpu_memory_tracking();
	let read_buffer_bytes = || graphic.read_gpu_memory_usage().kind_table.get(&GpuMemoryKind::Buffer).map_or(0, |usage| usage.bytes as i64);
	let left_mesh = renderer.create_mesh(gl, &create_part_arrays(&[(-1.6, "#808080")])).expect("회색 부품 모형");
	let right_mesh = renderer.create_mesh(gl, &create_part_arrays(&[(1.6, "#ff8000")])).expect("주황 부품 모형");
	let blend_options = ToonDrawOptions { outline_base_color_blend: 1.0, ..plain_options };
	let start_bytes = read_buffer_bytes();
	let color_arrays = create_part_arrays(&[(-1.6, "#808080"), (1.6, "#ff8000")]);
	let color_mesh = renderer.create_mesh(gl, &color_arrays).expect("두 색 모형");
	let instance_layout = InstanceLayout3D::new(&[("instanceMatrix", 16), ("instanceTint", 4)]).expect("인스턴스 꼴");
	let instance_data = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0];
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &instance_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
	let color_plain = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &color_mesh, x: 0.0, options: plain_options, instance_buffer: None }]);
	let color_plain_instance = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &color_mesh, x: 0.0, options: plain_options, instance_buffer: Some(&instance_buffer) }]);
	let plain_bytes = read_buffer_bytes();
	let color_instance = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &color_mesh, x: 0.0, options: blend_options, instance_buffer: Some(&instance_buffer) }]);
	let instance_blend_bytes = read_buffer_bytes();
	let color_frame = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &color_mesh, x: 0.0, options: blend_options, instance_buffer: None }]);
	let blend_bytes = read_buffer_bytes();
	renderer.delete_instance_buffer(gl, instance_buffer);
	renderer.delete_mesh(gl, color_mesh);
	let deleted_bytes = read_buffer_bytes();
	let color_parts = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &left_mesh, x: 0.0, options: blend_options, instance_buffer: None }, Draw { mesh: &right_mesh, x: 0.0, options: blend_options, instance_buffer: None }]);
	// 점마다 색이 다른 껍데기. (그대로 들고 있던 것과 줄여 들고 있던 것)
	let vertex_color_mesh = renderer.create_mesh(gl, &create_vertex_color_arrays(false)).expect("점마다 다른 색 모형");
	let vertex_color_packed_mesh = renderer.create_mesh(gl, &create_vertex_color_arrays(true)).expect("점마다 다른 색을 줄인 모형");
	let vertex_color = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &vertex_color_mesh, x: 0.0, options: blend_options, instance_buffer: None }]);
	let vertex_color_packed = read_frame(gl, framebuffer, &mut renderer, &view_matrix, &projection_matrix, &[Draw { mesh: &vertex_color_packed_mesh, x: 0.0, options: blend_options, instance_buffer: None }]);
	let color_vertex_count = (color_arrays.outline_vertex_data.len() / 3) as i64;
	let color_probes = read_probes(&color_frame);
	println!("  colorByteList {:?}, colorVertexCount {}, colorProbes {:?}", [plain_bytes, instance_blend_bytes, blend_bytes, deleted_bytes].map(|bytes| bytes - start_bytes), color_vertex_count, color_probes);
	let error = unsafe { gl.get_error() };

	let plain_probes = read_probes(&plain);
	let width_probes = read_probes(&width);
	let base_probes = read_probes(&base);
	let base_tint_probes = read_probes(&base_tint);
	let linear_plain_probes = read_probes(&linear_plain);
	let linear_base_probes = read_probes(&linear_base);
	let background = read_pixel(&plain, 5, 5);
	let depth_data_difference = if glb_arrays.outline_depth_data.len() != pair_arrays.outline_depth_data.len() { -1 } else { glb_arrays.outline_depth_data.iter().zip(pair_arrays.outline_depth_data.iter()).filter(|(left, right)| left != right).count() as i64 };
	let pair_plain_probes = [read_pixel(&pair_plain, INNER_PROBE[0], INNER_PROBE[1]), read_pixel(&pair_plain, OUTER_PROBE[0], OUTER_PROBE[1])];
	let pair_depth_probes = [read_pixel(&pair_depth, INNER_PROBE[0], INNER_PROBE[1]), read_pixel(&pair_depth, OUTER_PROBE[0], OUTER_PROBE[1])];
	let pair_body_probe = read_pixel(&pair_body, INNER_PROBE[0], INNER_PROBE[1]);
	println!("  off {}, widthVisible {}, plainProbes {:?}, widthProbes {:?}, baseProbes {:?}, baseTintProbes {:?}", count_differences(&plain, &off), count_differences(&plain, &width), plain_probes, width_probes, base_probes, base_tint_probes);
	println!("  linearPlainProbes {:?}, linearBaseProbes {:?}, background {:?}", linear_plain_probes, linear_base_probes, background);
	println!("  pairOff {}, pairDepthVisible {}, glbDifference {}, depthDataLength [{}, {}], depthDataDifference {}", count_differences(&pair_plain, &pair_depth_off), count_differences(&pair_plain, &pair_depth), count_differences(&pair_depth, &glb_depth), pair_arrays.outline_depth_data.len(), glb_arrays.outline_depth_data.len(), depth_data_difference);
	println!("  pairPlainProbes {:?}, pairDepthProbes {:?}, pairBodyProbe {:?}", pair_plain_probes, pair_depth_probes, pair_body_probe);

	// 손셈. (감마 색 공간은 sRGB 그대로 곱하고 255 를 곱해 반올림)
	let gray = 128.0 / 255.0;
	let line_bytes = LINE_COLOR.map(to_byte);
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	check(&mut check_count, count_differences(&plain, &off) == 0, &format!("끈 값은 화소가 그대로 ({} 화소 다름)", count_differences(&plain, &off)));
	for (index, probe) in plain_probes.iter().enumerate() {
		check_pixel(&mut check_count, *probe, line_bytes, &format!("칸 {} 탐침은 선 색", index));
	}
	check(&mut check_count, count_differences(&plain, &width) > 0, "굵기 텍스처, 색 텍스처, 바탕색이 화면을 바꿈");
	check_pixel(&mut check_count, width_probes[0], background, "굵기 텍스처 R 0 은 선이 사라져 바탕 색");
	let color_texel = [128.0 / 255.0, 1.0, 64.0 / 255.0];
	check_pixel(&mut check_count, width_probes[1], [0, 1, 2].map(|index| to_byte(LINE_COLOR[index] * color_texel[index])), "색 텍스처는 선 색에 곱함");
	check_pixel(&mut check_count, width_probes[2], [0, 1, 2].map(|index| to_byte(LINE_COLOR[index] * gray * color_texel[index])), "바탕색 곱하기 뒤에 색 텍스처를 곱함");
	check_pixel(&mut check_count, base_probes[0], LINE_COLOR.map(|value| to_byte(value * gray)), "Multiply 몫 1 은 선 색 x 바탕");
	check_pixel(&mut check_count, base_probes[1], LINE_COLOR.map(|value| to_byte(value * mix(1.0, gray, 0.5))), "Multiply 몫 0.5 는 선 색 x mix(1, 바탕, 0.5)");
	check_pixel(&mut check_count, base_probes[2], LINE_COLOR.map(|_| to_byte(gray * 0.42)), "Replace 몫 1 배 0.42 는 바탕 x 0.42");
	let tint = [1.0, 0.5, 0.5];
	check_pixel(&mut check_count, base_tint_probes[0], [0, 1, 2].map(|index| to_byte(LINE_COLOR[index] * gray * tint[index])), "틴트는 바탕에 곱함");
	let base_texel = [1.0, 128.0 / 255.0, 0.0];
	check_pixel(&mut check_count, base_tint_probes[1], [0, 1, 2].map(|index| to_byte(LINE_COLOR[index] * gray * base_texel[index])), "바탕색 텍스처는 바탕에 곱함");
	check_pixel(&mut check_count, base_tint_probes[2], LINE_COLOR.map(|value| to_byte(mix(value, gray, 0.5))), "Replace 몫 0.5 배 1 은 mix(선 색, 바탕, 0.5)");
	for (index, probe) in linear_plain_probes.iter().enumerate() {
		check_pixel(&mut check_count, *probe, line_bytes, &format!("선형 색 공간 칸 {} 탐침은 선 색", index));
	}
	check_pixel(&mut check_count, linear_base_probes[0], LINE_COLOR.map(|value| to_byte(to_srgb(to_linear(value) * to_linear(gray)))), "선형 색 공간 Multiply 는 선형으로 곱해 sRGB 로");
	check(&mut check_count, count_differences(&pair_plain, &pair_depth_off) == 0, &format!("깊이 밀기 배 0 은 깊이 밀기 없는 모형과 화소가 같음 ({} 화소 다름)", count_differences(&pair_plain, &pair_depth_off)));
	check(&mut check_count, count_differences(&pair_plain, &pair_depth) > 0, "깊이 밀기가 화면을 바꿈");
	check_pixel(&mut check_count, pair_plain_probes[0], line_bytes, "깊이 밀기 없으면 큰 구 몸 위에 작은 구의 안쪽 선");
	check_pixel(&mut check_count, pair_plain_probes[1], line_bytes, "깊이 밀기 없으면 바탕 위에 작은 구의 바깥 선");
	check_pixel(&mut check_count, pair_depth_probes[0], pair_body_probe, "깊이 밀기로 안쪽 선이 사라져 큰 구 몸 화소");
	check_pixel(&mut check_count, pair_depth_probes[1], line_bytes, "깊이 밀기에도 바탕 위의 바깥 선은 남음");
	check(&mut check_count, !pair_arrays.outline_depth_data.is_empty() && pair_arrays.outline_depth_data.len() == glb_arrays.outline_depth_data.len() && depth_data_difference == 0, &format!("GLB 의 꼭짓점 색 깊이 밀기 배열이 MeshBuilder 의 것과 같음 ({}, {}, 다른 값 {})", pair_arrays.outline_depth_data.len(), glb_arrays.outline_depth_data.len(), depth_data_difference));
	check(&mut check_count, count_differences(&pair_depth, &glb_depth) == 0, &format!("GLB 로 지은 모형과 MeshBuilder 로 지은 모형의 화소가 같음 ({} 화소 다름)", count_differences(&pair_depth, &glb_depth)));
	check(&mut check_count, instance_blend_bytes - plain_bytes == color_vertex_count * 12, &format!("바탕색을 처음 섞을 때 껍데기 점마다 12 바이트를 올림 ({} 바이트, 점 {} 개)", instance_blend_bytes - plain_bytes, color_vertex_count));
	check(&mut check_count, blend_bytes == instance_blend_bytes, &format!("껍데기 꼭짓점 색은 한 번만 올림 ({}, {})", instance_blend_bytes, blend_bytes));
	check(&mut check_count, deleted_bytes == start_bytes, &format!("모형과 인스턴스 버퍼를 지우면 껍데기 꼭짓점 색 버퍼도 지워짐 ({} 바이트 남음)", deleted_bytes - start_bytes));
	check_pixel(&mut check_count, color_probes[0], LINE_COLOR.map(|value| to_byte(value * gray)), "두 색 모형의 회색 부품");
	check_pixel(&mut check_count, color_probes[2], [0, 1, 2].map(|index| to_byte(LINE_COLOR[index] * base_texel[index])), "두 색 모형의 주황 부품");
	for (first, second, message) in [
		(&color_plain, &color_plain_instance, "인스턴스 버퍼로 그린 것과 화소가 같음"),
		(&color_frame, &color_instance, "색을 올리기 전에 지은 버텍스 어레이로도 같은 색"),
		(&vertex_color, &vertex_color_packed, "점마다 다른 색을 줄여 들고 있던 것과 그대로 들고 있던 것의 화소가 같음"),
	] {
		check(&mut check_count, count_differences(first, second) == 0, &format!("{} ({} 화소 다름)", message, count_differences(first, second)));
	}
	check(&mut check_count, count_far_differences(&color_frame, &color_parts) == 0, &format!("두 색 부품을 따로 지은 것과 화소가 같음 ({} 화소 다름)", count_far_differences(&color_frame, &color_parts)));
	check_pixel(&mut check_count, read_pixel(&vertex_color, PROBE_X_LIST[1], 140), [26, 101, 61], "점마다 다른 색 껍데기의 탐침");
	// 원본과 같은 탐침 값. (원본 시험이 헤드리스 크롬에서 낸 값, 반올림이 갈리는 색은 GPU 마다 1 이 다르다)
	let original_probe_list: [(&str, [i32; 3], [i32; 3]); 12] = [
		("굵기 텍스처 0", width_probes[0], [229, 229, 229]),
		("색 텍스처 1", width_probes[1], [26, 102, 38]),
		("색 텍스처 2", width_probes[2], [13, 51, 19]),
		("바탕색 0", base_probes[0], [26, 51, 77]),
		("바탕색 1", base_probes[1], [38, 77, 115]),
		("바탕색 2", base_probes[2], [54, 54, 54]),
		("틴트 0", base_tint_probes[0], [26, 26, 38]),
		("틴트 1", base_tint_probes[1], [26, 26, 0]),
		("틴트 2", base_tint_probes[2], [90, 115, 141]),
		("선형 곱하기", linear_base_probes[0], [20, 47, 74]),
		("깊이 밀기 안쪽", pair_depth_probes[0], [186, 186, 186]),
		("깊이 밀기 바깥", pair_depth_probes[1], [51, 102, 153]),
	];
	for (name, actual, expected) in original_probe_list {
		check_pixel(&mut check_count, actual, expected, &format!("탐침 화소가 원본과 같음: {}", name));
	}
	for texture in [width_full_texture, width_zero_texture, color_texture_texel, base_texture] {
		renderer.delete_texture(gl, texture);
	}
	for mesh in [sphere_mesh, pair_mesh, pair_plain_mesh, glb_mesh, left_mesh, right_mesh, vertex_color_mesh, vertex_color_packed_mesh] {
		renderer.delete_mesh(gl, mesh);
	}
	linear_renderer.delete_mesh(gl, linear_sphere_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 바깥선 갈래 찍기 시험 통과 ({} 검사)", check_count);
}
