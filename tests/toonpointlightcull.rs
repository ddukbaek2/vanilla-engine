//==============================================================================
//! 툰 물체별 빛 목록의 찍기 시험. (원본 tests/graphics3d/toonpointlightcullchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 320 x 180 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에
//!   반지름이 작은 점광 셋(감쇠 0 창 지수 1, 기본 감쇠, 스포트라이트)과 반지름 없는 점광 하나 아래에 구 셋과 바닥을 그린다.
//!   그리기 길은 넷: draw_mesh, draw_mesh_instanced, 영구 인스턴스 버퍼(draw_mesh_instance_buffer), 정점 조각으로 자리를 옮기는 머티리얼.
//! - 같은 장면을 is_culled: false (물체별 빛 목록도 끔, 모든 점광을 돈다)로 그린 것과 화소가 바이트까지 같다.
//! - 거른 수(get_frame_statistics().culled_point_light_count)가 그리기 길마다 맞다. (구마다 닿지 않는 빛, 인스턴스는 모든 인스턴스에서 닿지 않는 빛만,
//!   정점 조각 머티리얼과 is_culled: false 는 0, 반지름 없는 빛은 거르지 않는다)
//! - on_before_draw 로 닿는 빛의 비트를 억지로 켜면 화면이 바뀐다. (셰이더가 비트대로 빛을 건너뛴다)
//! - GL 오류 없음.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonpointlightcull
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ShaderProgram, ToonBufferUsage, ToonDrawOptions, ToonInstance, ToonInstanceBuffer, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonProgramKind, ToonRenderer, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 320;
/// 찍는 높이.
const HEIGHT: usize = 180;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 한 장면을 찍은 결과.
struct Capture {
	pixels: Vec<u8>,
	culled_point_light_count: u32,
}

/// 그리기 길. (원본 pathName)
#[derive(Clone, Copy, PartialEq)]
enum DrawPath {
	Mesh,
	Instanced,
	Buffer,
	VertexChunk,
}

/// 장면에 쓰는 것. (모형, 인스턴스 버퍼, 정점 조각 머티리얼, 보기와 투영)
struct Scene {
	framebuffer: GlFramebuffer,
	sphere_mesh: ToonMesh,
	ground_mesh: ToonMesh,
	instance_buffer: ToonInstanceBuffer,
	shift_material: ToonMaterial,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 장면 그리기. (원본 drawScene, options 를 모든 그리기에 건다)
//==============================================================================
fn draw_scene(gl: &GlContext, renderer: &mut ToonRenderer, scene: &Scene, draw_path: DrawPath, options: ToonDrawOptions) -> Capture {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, &scene.view_matrix, &scene.projection_matrix);
	renderer.draw_mesh(gl, &scene.ground_mesh, &Matrix4::create_identity(), options);
	match draw_path {
		DrawPath::Mesh => {
			for x in [-2.0, 0.0, 2.0] {
				renderer.draw_mesh(gl, &scene.sphere_mesh, &Matrix4::create_translation(x, 0.0, 0.0), options);
			}
		}
		DrawPath::Instanced => {
			let instance_list = [ToonInstance { model_matrix: Matrix4::create_translation(-2.4, 0.0, 0.0), ..ToonInstance::default() }, ToonInstance { model_matrix: Matrix4::create_translation(-1.6, 0.0, 0.0), ..ToonInstance::default() }];
			renderer.draw_mesh_instanced(gl, &scene.sphere_mesh, &instance_list, options);
		}
		DrawPath::Buffer => {
			renderer.draw_mesh_instance_buffer(gl, &scene.sphere_mesh, &scene.instance_buffer, 2, options);
		}
		DrawPath::VertexChunk => {
			renderer.draw_mesh(gl, &scene.sphere_mesh, &Matrix4::create_translation(-2.0, 0.0, 0.0), ToonDrawOptions { material: Some(&scene.shift_material), ..options });
		}
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	Capture { pixels, culled_point_light_count: renderer.get_frame_statistics().culled_point_light_count }
}

//==============================================================================
/// 두 그림의 다른 성분 수와 가장 큰 차이. (원본 compare, RGBA 성분마다)
//==============================================================================
fn compare(first: &[u8], second: &[u8]) -> (u32, u32) {
	let mut different_count = 0;
	let mut largest_difference = 0;
	for (value, other) in first.iter().zip(second.iter()) {
		let difference = (*value as i32 - *other as i32).unsigned_abs();
		if difference > 0 {
			different_count += 1;
			largest_difference = largest_difference.max(difference);
		}
	}
	(different_count, largest_difference)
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
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_sun_direction([-0.3, -1.0, -0.4]);
	renderer.set_light([-0.3, -1.0, -0.4], [0.35, 0.35, 0.35], [0.15, 0.15, 0.18], [0.08, 0.08, 0.08]);
	renderer.set_specular(0.5, 32.0, 0.2, [1.0, 1.0, 1.0]);
	// 점광 0 과 1 은 왼쪽과 오른쪽 구에만, 스포트라이트 2 는 가운데 구에만 닿는다. 점광 3 은 반지름이 없어 거르지 않는다.
	renderer.set_point_lights(&[
		ToonPointLight { position: [-2.0, 0.6, 0.6], color: [1.0, 0.6, 0.3], intensity: 3.0, range: 1.2, decay: 0.0, range_exponent: 1.0, ..ToonPointLight::default() },
		ToonPointLight { position: [2.0, 0.6, 0.6], color: [0.3, 0.6, 1.0], intensity: 3.0, range: 1.2, ..ToonPointLight::default() },
		ToonPointLight { position: [0.0, 0.9, 0.6], color: [0.5, 1.0, 0.5], intensity: 4.0, range: 1.1, direction: Some([0.0, -1.0, -0.4]), inner_cone_angle: 0.3, outer_cone_angle: 0.9, ..ToonPointLight::default() },
		ToonPointLight { position: [0.0, 3.0, 2.0], color: [0.3, 0.3, 0.35], intensity: 1.0, ..ToonPointLight::default() },
	]);
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(0.5, 32, 20, std::f64::consts::PI), &Matrix4::create_identity(), "#e8e0d8", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("구 모형");
	let mut ground_builder = MeshBuilder::new();
	ground_builder.add_part(&create_box_geometry(7.0, 0.1, 3.0), &Matrix4::create_translation(0.0, -0.55, 0.0), "#8890a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let ground_mesh = renderer.create_mesh(gl, &ground_builder.read_arrays()).expect("바닥 모형");
	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16)]).expect("인스턴스 꼴");
	let mut buffer_data = vec![0.0f32; 32];
	buffer_data[0..16].copy_from_slice(&Matrix4::create_translation(1.6, 0.0, 0.0).elements);
	buffer_data[16..32].copy_from_slice(&Matrix4::create_translation(2.4, 0.0, 0.0).elements);
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &buffer_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
	// 왼쪽 구를 정점 조각으로 오른쪽 점광 옆에 옮긴다. (모형의 경계 구는 왼쪽이라 경계로 거르면 오른쪽 빛을 잃는다)
	let shift_material = renderer.create_material(ToonMaterialChunks { name: String::from("pointCullShift"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.x += 4.0; }"), ..ToonMaterialChunks::default() });
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.6, 4.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.75, WIDTH as f64 / HEIGHT as f64, 0.1, 30.0);
	let scene = Scene { framebuffer, sphere_mesh, ground_mesh, instance_buffer, shift_material, view_matrix, projection_matrix };

	let path_list = [("mesh", DrawPath::Mesh), ("instanced", DrawPath::Instanced), ("buffer", DrawPath::Buffer), ("vertexChunk", DrawPath::VertexChunk)];
	let mut capture_list: Vec<(Capture, Capture)> = Vec::new();
	for (_, draw_path) in path_list {
		let culled = draw_scene(gl, &mut renderer, &scene, draw_path, ToonDrawOptions::default());
		let reference = draw_scene(gl, &mut renderer, &scene, draw_path, ToonDrawOptions { is_culled: false, ..ToonDrawOptions::default() });
		capture_list.push((culled, reference));
	}
	// 셰이더가 비트대로 건너뛰는지: 왼쪽 구에 닿는 점광 0 의 비트를 억지로 켠다. (on_before_draw 가 렌더러 뒤에 쓴다)
	let force_culled_mask = |program: &ShaderProgram, gl: &GlContext, kind: ToonProgramKind| {
		if kind == ToonProgramKind::Solid {
			unsafe {
				gl.uniform_1_i32(program.get_uniform_location(gl, "pointLightCulledMask").as_ref(), 1);
			}
		}
	};
	let forced = draw_scene(gl, &mut renderer, &scene, DrawPath::Mesh, ToonDrawOptions { on_before_draw: Some(&force_culled_mask), ..ToonDrawOptions::default() });
	let error = unsafe { gl.get_error() };

	// 그리기 길마다 거를 수. (바닥은 모든 빛이 닿아 0)
	// - mesh: 왼쪽 구는 1, 2 를, 가운데 구는 0, 1 을, 오른쪽 구는 0, 2 를 거른다. (반지름 없는 3 은 늘 돈다)
	// - instanced: 왼쪽 두 인스턴스 모두에 닿지 않는 1, 2. buffer: 오른쪽 두 인스턴스 모두에 닿지 않는 0, 2.
	// - vertexChunk: 정점 조각이 자리를 옮기니 거르지 않는다.
	let expected_list = [6, 2, 2, 0];
	for (index, (name, _)) in path_list.iter().enumerate() {
		let (culled, reference) = &capture_list[index];
		let (different_count, largest_difference) = compare(&culled.pixels, &reference.pixels);
		println!("  {}: 거른 점광 {} (끈 판 {}), 끈 판과 다른 성분 {}", name, culled.culled_point_light_count, reference.culled_point_light_count, different_count);
		check(&mut check_count, culled.culled_point_light_count == expected_list[index], &format!("{} 거른 점광 수 {} ({})", name, expected_list[index], culled.culled_point_light_count));
		check(&mut check_count, reference.culled_point_light_count == 0, &format!("{} is_culled: false 면 거르지 않음 ({})", name, reference.culled_point_light_count));
		check(&mut check_count, different_count == 0, &format!("{} 화면이 모든 빛을 돈 판과 바이트까지 같음 ({}, 가장 큰 차 {})", name, different_count, largest_difference));
	}
	let mesh_pixels = &capture_list[0].0.pixels;
	let (background_count, _) = compare(mesh_pixels, &vec![0u8; mesh_pixels.len()]);
	check(&mut check_count, background_count > 10000, &format!("장면이 그려짐 ({})", background_count));
	let (forced_count, _) = compare(&forced.pixels, mesh_pixels);
	println!("  닿는 빛의 비트를 억지로 켜면 다른 성분 {}", forced_count);
	check(&mut check_count, forced_count > 100, &format!("셰이더가 비트가 켜진 빛을 건너뜀 ({})", forced_count));
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	let Scene { sphere_mesh, ground_mesh, instance_buffer, .. } = scene;
	renderer.delete_instance_buffer(gl, instance_buffer);
	renderer.delete_mesh(gl, sphere_mesh);
	renderer.delete_mesh(gl, ground_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 물체별 빛 목록 찍기 시험 통과 ({} 검사)", check_count);
}
