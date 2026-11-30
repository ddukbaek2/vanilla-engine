//==============================================================================
//! 툰 모프 타깃의 찍기 시험. (원본 tests/graphics3d/toonmorphchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 240 x 240 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에
//!   구 둘 가운데 왼쪽 구만 위로 올리는 모프 타깃을 지어 그림자, 껍데기 바깥선, 화면 공간 바깥선과 함께 그린다.
//!   가중치 0 이나 가중치를 주지 않은 그리기는 모프 타깃이 없는 모형과 화소가 바이트까지 같다. (모프를 넣기 전과 같은 프로그램)
//!   가중치 1 은 처음부터 올린 자리에 지은 모형과 같다. 몸, 껍데기 바깥선만, 그림자만, 화면 공간 바깥선만, 인스턴스 그리기, 그리기 줄(자동 인스턴싱과 그림자 캐시)을 따로 견준다.
//!   화면 공간 바깥선을 맡긴 그리기 줄에 같은 모형 둘을 다른 가중치로 담아 선의 판 자동 인스턴싱이 첫 모형의 가중치로 둘을 묶지 않는지 본다.
//!   바뀐 화소는 왼쪽 구 쪽에만 있다. (오른쪽 구 쪽은 그대로)
//! - 원본은 그리기 줄에 준 가중치 배열을 그 자리에서 고친다. 러스트 판은 그리기 줄이 꼴의 조각을 빌려 두므로 같은 모형, 같은 행렬에 값만 다른 조각(0 다음 1)을 준다. (드리우개 기록은 값으로 견주니 같은 검사)
//! - 예제 toonshading 의 VRM 을 read_glb_arrays 로 읽은 툰 모형과, 예제처럼 SkinnedModel 로 읽은 모형에 같은 표정(VRM preset 의 바인딩) 가중치를 주고,
//!   툰 몸 정점 셰이더(TOON_MORPH_GLSL)와 예제의 MORPH_GLSL 이 낸 꼭짓점 자리와 노멀을 변환 피드백으로 받아 견준다.
//!   VRM 은 원본 저장소(VANILLA_JS_PATH, 없으면 이 저장소 옆 ../vanilla.js)의 examples/toonshading/assets 에서 읽는다. 없으면 그 검사만 건너뛰고 알린다.
//!   툰 쪽 꼭짓점은 지은 배열(vertex_data)로 올린 버텍스 어레이로 읽는다. (원본은 모형의 bodyVertexArray, 같은 꼭짓점 자료)
//! - GL 오류 없음. SCREEN_DUMP_PATH 를 주면 찍은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonmorph
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{compose_toon_program_sources, create_box_geometry, create_sphere_geometry, read_glb_arrays, Camera3D, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, MorphTarget, ShadowMap, SkinnedModel, SkinnedModelRenderer, ToonDrawOptions, ToonDrawQueue, ToonGeometry, ToonInstance, ToonLineDrawOptions, ToonMeshArrays, ToonMesh, ToonOutlineWidthUnit, ToonPartOptions, ToonRenderer, ToonScreenOutline, Vector3, MORPH_GLSL, TOON_ATTRIBUTE_LOCATIONS, VERTEX_FLOAT_COUNT};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 240;
/// 찍는 높이.
const HEIGHT: usize = 240;
/// 해 방향. (원본과 같다)
const SUN_DIRECTION: [f64; 3] = [-0.3, -1.0, -0.5];
/// 툰 렌더러의 모프 텍스처 유닛. (원본 시험이 22 로 묶는다)
const TOON_MORPH_TEXTURE_UNIT: u32 = 22;
/// 엔진 SkinnedModelRenderer 의 모프 텍스처 유닛.
const SKINNED_MORPH_TEXTURE_UNIT: u32 = 15;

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
/// 다른 화소 수와 가장 큰 차이. (RGB, minimum_x 부터 오른쪽만 볼 수 있다)
//==============================================================================
fn compare(first: &[u8], second: &[u8], minimum_x: usize) -> (u32, u8) {
	let mut different_count = 0;
	let mut largest_difference = 0;
	for pixel_y in 0..HEIGHT {
		for pixel_x in minimum_x..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let difference = first[index].abs_diff(second[index]).max(first[index + 1].abs_diff(second[index + 1])).max(first[index + 2].abs_diff(second[index + 2]));
			if difference > 0 {
				different_count += 1;
				largest_difference = largest_difference.max(difference);
			}
		}
	}
	(different_count, largest_difference)
}

//==============================================================================
/// 견준 결과 글. (원본 describe)
//==============================================================================
fn describe(result: (u32, u8)) -> String {
	format!("{} 화소, 가장 큰 차이 {}", result.0, result.1)
}

/// 구 장면. (렌더러, 화면 공간 바깥선, 그림자 맵, 바닥, 카메라)
struct Scene<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	renderer: ToonRenderer,
	screen_outline: ToonScreenOutline,
	shadow_map: ShadowMap,
	floor_mesh: ToonMesh,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Scene<'_> {
	//==============================================================================
	/// 화소 읽기.
	//==============================================================================
	fn read_pixels(&self) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 지우기. (원본 clear 와 같은 색)
	//==============================================================================
	fn clear(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.85, 0.88, 0.92, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 그림자 깊이 그리고 받기. (바닥과 모형)
	//==============================================================================
	fn draw_shadows(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) {
		let gl = self.gl;
		self.shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2]), 2.5, 0.5, 20.0);
		self.renderer.begin_shadow_pass(gl, &self.shadow_map);
		self.renderer.draw_mesh(gl, &self.floor_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		self.renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), options);
		self.renderer.end_shadow_pass(gl);
		self.renderer.set_shadow(Some(&self.shadow_map), 0.8);
	}

	//==============================================================================
	/// 그림자, 화면 공간 바깥선, 몸과 껍데기를 모두 그린 한 장.
	//==============================================================================
	fn read_full_frame(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let gl = self.gl;
		self.clear();
		self.draw_shadows(mesh, options);
		if self.screen_outline.begin_line_ids(gl, &self.view_matrix, &self.projection_matrix) {
			self.screen_outline.draw_mesh(gl, &self.floor_mesh, &Matrix4::create_identity(), 2, ToonLineDrawOptions { has_screen_outline: false, ..ToonLineDrawOptions::default() });
			self.screen_outline.draw_mesh(gl, mesh, &Matrix4::create_identity(), 1, ToonLineDrawOptions { morph_weights: options.morph_weights, ..ToonLineDrawOptions::default() });
			self.screen_outline.end_line_ids(gl);
		}
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		self.renderer.draw_mesh(gl, &self.floor_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		self.renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), options);
		self.renderer.end_frame(gl);
		self.screen_outline.draw_outline(gl);
		self.read_pixels()
	}

	//==============================================================================
	/// 껍데기 바깥선만.
	//==============================================================================
	fn read_outline_frame(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let gl = self.gl;
		self.clear();
		self.renderer.set_shadow(None, 0.0);
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		self.renderer.draw_mesh_outline(gl, mesh, &Matrix4::create_identity(), options);
		self.renderer.end_frame(gl);
		self.read_pixels()
	}

	//==============================================================================
	/// 바닥이 받는 그림자만.
	//==============================================================================
	fn read_shadow_frame(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let gl = self.gl;
		self.clear();
		self.draw_shadows(mesh, options);
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		self.renderer.draw_mesh(gl, &self.floor_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		self.renderer.end_frame(gl);
		self.read_pixels()
	}

	//==============================================================================
	/// 화면 공간 바깥선만. (몸은 그리지 않고 선만 섞는다)
	//==============================================================================
	fn read_screen_outline_frame(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let gl = self.gl;
		self.clear();
		if self.screen_outline.begin_line_ids(gl, &self.view_matrix, &self.projection_matrix) {
			self.screen_outline.draw_mesh(gl, mesh, &Matrix4::create_identity(), 1, ToonLineDrawOptions { morph_weights: options.morph_weights, ..ToonLineDrawOptions::default() });
			self.screen_outline.end_line_ids(gl);
		}
		self.screen_outline.draw_outline(gl);
		self.read_pixels()
	}

	//==============================================================================
	/// 인스턴스 그리기 둘. (앞과 뒤)
	//==============================================================================
	fn read_instanced_frame(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let gl = self.gl;
		self.clear();
		self.renderer.set_shadow(None, 0.0);
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		let instance_list = [ToonInstance { model_matrix: Matrix4::create_identity(), ..ToonInstance::default() }, ToonInstance { model_matrix: Matrix4::create_translation(0.0, 0.0, -1.2), ..ToonInstance::default() }];
		self.renderer.draw_mesh_instanced(gl, mesh, &instance_list, options);
		self.renderer.end_frame(gl);
		self.read_pixels()
	}
}

//==============================================================================
/// 그리기 줄 한 장. (같은 모형 둘을 다른 가중치로, 그림자 캐시의 드리우개 기록과 자동 인스턴싱을 거친다)
//==============================================================================
fn read_queue_frame<'a>(scene: &mut Scene, queue: &mut ToonDrawQueue<'a>, camera: &Camera3D, floor_mesh: &'a ToonMesh, front_mesh: &'a ToonMesh, front_options: ToonDrawOptions<'a>, back_mesh: &'a ToonMesh, back_options: ToonDrawOptions<'a>) -> Vec<u8> {
	let gl = scene.gl;
	scene.clear();
	queue.clear();
	queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	queue.add_mesh(front_mesh, &Matrix4::create_identity(), front_options);
	queue.add_mesh(back_mesh, &Matrix4::create_translation(0.0, 0.0, -1.2), back_options);
	scene.shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2]), 2.5, 0.5, 20.0);
	queue.draw_shadows(gl, &mut scene.renderer, &scene.shadow_map);
	scene.renderer.set_shadow(Some(&scene.shadow_map), 0.8);
	queue.draw(gl, &mut scene.renderer, camera);
	scene.read_pixels()
}

//==============================================================================
/// 화면 공간 바깥선을 맡긴 그리기 줄 한 장. (같은 모형 둘을 다른 가중치로, 그림자 없이, 원본 readLineQueueFrame)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn read_line_queue_frame<'a>(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, queue: &mut ToonDrawQueue<'a>, camera: &Camera3D, front_mesh: &'a ToonMesh, front_options: ToonDrawOptions<'a>, back_mesh: &'a ToonMesh, back_options: ToonDrawOptions<'a>) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.85, 0.88, 0.92, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	queue.clear();
	queue.add_mesh(front_mesh, &Matrix4::create_identity(), front_options);
	queue.add_mesh(back_mesh, &Matrix4::create_translation(0.0, 0.0, -1.2), back_options);
	renderer.set_shadow(None, 0.0);
	queue.draw(gl, renderer, camera);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 모프 가중치만 준 그리기 꼴.
//==============================================================================
fn with_weights(weights: &[f32]) -> ToonDrawOptions<'_> {
	ToonDrawOptions { morph_weights: Some(weights), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 구 둘 짓기. (왼쪽 구를 left_y 에, is_morphed 면 왼쪽 구만 lift 로 올리는 모프 타깃, 원본 buildSpheres)
//==============================================================================
fn build_spheres(sphere: &ToonGeometry, left_y: f64, is_morphed: bool, lift: f64) -> (ToonMeshArrays, usize, usize) {
	let mut builder = MeshBuilder::new();
	let left_matrix = Matrix4::create_translation(-0.55, left_y, 0.0);
	let first_vertex = builder.get_vertex_count();
	let first_outline_vertex = builder.get_outline_vertex_count();
	builder.add_part(sphere, &left_matrix, "#f0d0b0", ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
	let left_vertex_count = builder.get_vertex_count() - first_vertex;
	let left_outline_count = builder.get_outline_vertex_count() - first_outline_vertex;
	builder.add_part(sphere, &Matrix4::create_translation(0.55, 0.5, 0.0), "#b0d0f0", ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
	if is_morphed {
		let mut position_deltas = vec![0.0; left_vertex_count * 3];
		for vertex_index in 0..left_vertex_count {
			position_deltas[vertex_index * 3 + 1] = (lift as f32) as f64;
		}
		let mut outline_deltas = vec![0.0; left_outline_count * 3];
		for vertex_index in 0..left_outline_count {
			outline_deltas[vertex_index * 3 + 1] = (lift as f32) as f64;
		}
		builder.add_morph_targets(first_vertex, &[MorphTarget { name: String::from("lift"), position_deltas, normal_deltas: None }], &left_matrix, None).expect("몸 모프 타깃");
		builder.add_outline_morph_targets(first_outline_vertex, &[MorphTarget { name: String::from("lift"), position_deltas: outline_deltas, normal_deltas: None }], &left_matrix).expect("껍데기 모프 타깃");
	}
	(builder.read_arrays(), left_vertex_count, left_outline_count)
}

//==============================================================================
/// GLSL ES 3.00 머리를 데스크탑 GLSL 3.30 으로 바꾸기. (엔진 ShaderProgram 이 컴파일 앞에 하는 것과 같다)
//==============================================================================
fn convert_to_desktop_source(source: &str) -> String {
	source.replacen("#version 300 es", "#version 330 core", 1)
}

//==============================================================================
/// 변환 피드백으로 정점 셰이더의 두 출력을 받는 프로그램 짓기. (조각 셰이더는 빈 것, 머리는 엔진처럼 데스크탑 판으로 바꾼다)
//==============================================================================
fn create_capture_program(gl: &GlContext, vertex_source: &str, varyings: &[&str], attribute_locations: &[(&str, u32)]) -> glow::Program {
	unsafe {
		let program = gl.create_program().expect("프로그램");
		let vertex_shader = gl.create_shader(glow::VERTEX_SHADER).expect("정점 셰이더");
		gl.shader_source(vertex_shader, &convert_to_desktop_source(vertex_source));
		gl.compile_shader(vertex_shader);
		assert!(gl.get_shader_compile_status(vertex_shader), "시험 실패: 정점 셰이더 컴파일 {}", gl.get_shader_info_log(vertex_shader));
		let fragment_shader = gl.create_shader(glow::FRAGMENT_SHADER).expect("조각 셰이더");
		gl.shader_source(fragment_shader, &convert_to_desktop_source("#version 300 es\nprecision highp float;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = vec4(1.0);\n}\n"));
		gl.compile_shader(fragment_shader);
		gl.attach_shader(program, vertex_shader);
		gl.attach_shader(program, fragment_shader);
		for (name, location) in attribute_locations {
			gl.bind_attrib_location(program, *location, name);
		}
		gl.transform_feedback_varyings(program, varyings, glow::INTERLEAVED_ATTRIBS);
		gl.link_program(program);
		assert!(gl.get_program_link_status(program), "시험 실패: 프로그램 링크 {}", gl.get_program_info_log(program));
		gl.delete_shader(vertex_shader);
		gl.delete_shader(fragment_shader);
		program
	}
}

//==============================================================================
/// 점마다 두 출력(vec3 둘)을 변환 피드백으로 받기.
//==============================================================================
fn capture(gl: &GlContext, program: glow::Program, vertex_array: glow::VertexArray, vertex_count: usize) -> Vec<f32> {
	unsafe {
		gl.use_program(Some(program));
		let buffer = gl.create_buffer().expect("버퍼");
		gl.bind_buffer(glow::TRANSFORM_FEEDBACK_BUFFER, Some(buffer));
		gl.buffer_data_size(glow::TRANSFORM_FEEDBACK_BUFFER, (vertex_count * 6 * 4) as i32, glow::STATIC_READ);
		let transform_feedback = gl.create_transform_feedback().expect("변환 피드백");
		gl.bind_transform_feedback(glow::TRANSFORM_FEEDBACK, Some(transform_feedback));
		gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, Some(buffer));
		gl.enable(glow::RASTERIZER_DISCARD);
		gl.bind_vertex_array(Some(vertex_array));
		gl.begin_transform_feedback(glow::POINTS);
		gl.draw_arrays(glow::POINTS, 0, vertex_count as i32);
		gl.end_transform_feedback();
		gl.disable(glow::RASTERIZER_DISCARD);
		gl.bind_transform_feedback(glow::TRANSFORM_FEEDBACK, None);
		gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, None);
		gl.bind_vertex_array(None);
		let mut bytes = vec![0u8; vertex_count * 6 * 4];
		gl.bind_buffer(glow::TRANSFORM_FEEDBACK_BUFFER, Some(buffer));
		gl.get_buffer_sub_data(glow::TRANSFORM_FEEDBACK_BUFFER, 0, &mut bytes);
		gl.bind_buffer(glow::TRANSFORM_FEEDBACK_BUFFER, None);
		gl.delete_buffer(buffer);
		gl.delete_transform_feedback(transform_feedback);
		bytes.chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect()
	}
}

//==============================================================================
/// 툰 몸 꼭짓점의 버텍스 어레이. (지은 배열의 vertex_data 를 툰 렌더러와 같은 어트리뷰트 자리로, 원본 시험은 모형의 bodyVertexArray)
//==============================================================================
fn create_body_vertex_array(gl: &GlContext, vertex_data: &[f32]) -> (glow::VertexArray, glow::Buffer) {
	unsafe {
		let vertex_array = gl.create_vertex_array().expect("버텍스 어레이");
		gl.bind_vertex_array(Some(vertex_array));
		let buffer = gl.create_buffer().expect("버퍼");
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
		let bytes: Vec<u8> = vertex_data.iter().flat_map(|value| value.to_ne_bytes()).collect();
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
		let stride = (VERTEX_FLOAT_COUNT * 4) as i32;
		for (location, size, offset) in [(0u32, 3i32, 0i32), (1, 3, 12), (2, 3, 24), (3, 2, 36), (4, 4, 44)] {
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, offset);
		}
		gl.bind_vertex_array(None);
		(vertex_array, buffer)
	}
}

/// VRM 맞대기 결과.
#[derive(Default)]
struct VrmResult {
	load_error: u32,
	capture_error: u32,
	vrm_clear_error: u32,
	vrm_shadow_pass_error: u32,
	vrm_shadow_error: u32,
	vrm_error: u32,
	vrm_weight_count: usize,
	vrm_target_count: usize,
	vrm_morph_vertex_range: (usize, usize),
	face_drawable_count: usize,
	example_vertex_count: usize,
	rest_difference: f64,
	position_difference: f64,
	normal_difference: f64,
	moved_count: usize,
	largest_move: f64,
	outside_move_count: usize,
}

//==============================================================================
/// 예제 toonshading 의 VRM 맞대기. (같은 표정 가중치로 툰 몸 셰이더와 예제의 MORPH_GLSL 을 맞대 본다, 원본 시험의 2 절)
//==============================================================================
fn read_vrm_result(scene: &mut Scene, bytes: &[u8]) -> VrmResult {
	let gl = scene.gl;
	let mut result = VrmResult::default();
	let arrays = read_glb_arrays(bytes, None, None).expect("VRM 툰 배열");
	let vrm_mesh = scene.renderer.create_mesh(gl, &arrays).expect("VRM 툰 모형");
	let skinned_model_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스키닝 렌더러");
	let mut skinned_model = SkinnedModel::new(skinned_model_renderer.get_shader_program());
	skinned_model.parse_binary(gl, bytes).expect("VRM 스키닝 모형");
	skinned_model.update(0.0);
	result.load_error = unsafe { gl.get_error() };
	// 예제처럼 VRM preset 의 바인딩에서 타깃 이름과 가중치를 읽는다. (happy 1, blink 0.5, aa 0.35)
	let json_length = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
	let document: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_length]).expect("VRM JSON");
	let preset_table = &document["extensions"]["VRMC_vrm"]["expressions"]["preset"];
	let mut weight_table: Vec<(String, f64)> = Vec::new();
	for (preset_name, preset_weight) in [("happy", 1.0), ("blink", 0.5), ("aa", 0.35)] {
		for bind in preset_table[preset_name]["morphTargetBinds"].as_array().cloned().unwrap_or_default() {
			let mesh_index = document["nodes"][bind["node"].as_u64().unwrap_or(0) as usize]["mesh"].as_u64().unwrap_or(0) as usize;
			let target_name = String::from(document["meshes"][mesh_index]["extras"]["targetNames"][bind["index"].as_u64().unwrap_or(0) as usize].as_str().unwrap_or(""));
			let bind_weight = bind["weight"].as_f64().unwrap_or(1.0);
			match weight_table.iter_mut().find(|(name, _)| *name == target_name) {
				Some((_, weight)) => {
					*weight += preset_weight * bind_weight;
				}
				None => {
					weight_table.push((target_name, preset_weight * bind_weight));
				}
			}
		}
	}
	let mut vrm_weights = vec![0.0f32; vrm_mesh.get_morph_target_names().len()];
	for (target_name, weight) in weight_table.iter() {
		skinned_model.set_morph_weight(target_name, *weight);
		if let Some(target_index) = scene.renderer.get_morph_target_index(&vrm_mesh, target_name) {
			vrm_weights[target_index] = *weight as f32;
		}
	}
	skinned_model.upload_pending_morph_targets(gl);
	result.vrm_weight_count = weight_table.len();
	result.vrm_target_count = vrm_mesh.get_morph_target_names().len();
	let morph = *vrm_mesh.get_morph().expect("VRM 모프 텍스처");
	result.vrm_morph_vertex_range = (morph.first_vertex, morph.vertex_count);
	// 툰 쪽: 엔진이 짓는 모프 몸 정점 셰이더 그대로. (모형 행렬 단위, 뼈대 없음, 월드 자리 = 모프한 자리)
	let toon_sources = compose_toon_program_sources(None, None, false, scene.renderer.get_color_space(), &[], true);
	let toon_program = create_capture_program(gl, &toon_sources.solid_vertex_shader, &["worldPosition", "worldNormal"], &TOON_ATTRIBUTE_LOCATIONS);
	let mut block_buffers = Vec::new();
	unsafe {
		gl.use_program(Some(toon_program));
		let block_count = gl.get_program_parameter_i32(toon_program, glow::ACTIVE_UNIFORM_BLOCKS).max(0) as u32;
		for block_index in 0..block_count {
			let block_buffer = gl.create_buffer().expect("블록 버퍼");
			gl.bind_buffer(glow::UNIFORM_BUFFER, Some(block_buffer));
			gl.buffer_data_size(glow::UNIFORM_BUFFER, gl.get_active_uniform_block_parameter_i32(toon_program, block_index, glow::UNIFORM_BLOCK_DATA_SIZE), glow::STATIC_DRAW);
			gl.uniform_block_binding(toon_program, block_index, 10 + block_index);
			gl.bind_buffer_base(glow::UNIFORM_BUFFER, 10 + block_index, Some(block_buffer));
			block_buffers.push(block_buffer);
		}
		gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(toon_program, "modelMatrix").as_ref(), false, Matrix4::create_identity().get_elements());
		gl.uniform_1_f32(gl.get_uniform_location(toon_program, "skinned").as_ref(), 0.0);
		gl.uniform_1_f32(gl.get_uniform_location(toon_program, "instanced").as_ref(), 0.0);
	}
	let write_toon_morph = |weights: &[f32]| unsafe {
		gl.use_program(Some(toon_program));
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphTargetCount").as_ref(), morph.target_count as i32);
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphRowsPerTarget").as_ref(), morph.rows_per_target as i32);
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphTextureWidth").as_ref(), morph.texture_width as i32);
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphFirstVertex").as_ref(), morph.first_vertex as i32);
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphVertexCount").as_ref(), morph.vertex_count as i32);
		let mut weight_values = [0.0f32; 96];
		let count = weights.len().min(96);
		weight_values[..count].copy_from_slice(&weights[..count]);
		gl.uniform_4_f32_slice(gl.get_uniform_location(toon_program, "morphWeights[0]").as_ref(), &weight_values);
		gl.uniform_1_i32(gl.get_uniform_location(toon_program, "morphTexture").as_ref(), TOON_MORPH_TEXTURE_UNIT as i32);
		gl.active_texture(glow::TEXTURE0 + TOON_MORPH_TEXTURE_UNIT);
		gl.bind_texture(glow::TEXTURE_2D, Some(morph.texture));
		gl.active_texture(glow::TEXTURE0);
	};
	let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
	let (body_vertex_array, body_buffer) = create_body_vertex_array(gl, &arrays.vertex_data);
	write_toon_morph(&vec![0.0f32; vrm_weights.len()]);
	let toon_rest = capture(gl, toon_program, body_vertex_array, vertex_count);
	write_toon_morph(&vrm_weights);
	let toon_morphed = capture(gl, toon_program, body_vertex_array, vertex_count);
	// 예제 쪽: 예제가 SkinnedModelRenderer 와 같이 넣는 MORPH_GLSL 그대로. (모프한 자리와 노멀을 그대로 받는다)
	let example_source = format!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec3 vertexNormal;
out vec3 capturedPosition;
out vec3 capturedNormal;
{}
void main() {{
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vertexNormal;
	applyMorphTargets(morphedPosition, morphedNormal);
	capturedPosition = morphedPosition;
	capturedNormal = morphedNormal;
	gl_Position = vec4(0.0);
}}
", MORPH_GLSL);
	let example_program = create_capture_program(gl, &example_source, &["capturedPosition", "capturedNormal"], &[]);
	let mut example_capture_list: Vec<Vec<f32>> = Vec::new();
	let face_drawable_list: Vec<_> = skinned_model.get_drawable_list().iter().filter(|drawable| drawable.morph_texture.is_some() && !drawable.morph_target_list.is_empty()).collect();
	for drawable in face_drawable_list.iter() {
		// SkinnedModelRenderer::apply_morph_uniforms 와 같은 값. (원본 시험은 그 함수를 가짜 셰이더 객체로 부른다)
		unsafe {
			gl.use_program(Some(example_program));
			gl.uniform_1_i32(gl.get_uniform_location(example_program, "morphTargetCount").as_ref(), drawable.morph_target_list.len() as i32);
			gl.uniform_1_i32(gl.get_uniform_location(example_program, "morphRowsPerTarget").as_ref(), drawable.morph_rows_per_target);
			gl.uniform_1_i32(gl.get_uniform_location(example_program, "morphTextureWidth").as_ref(), drawable.morph_texture_width);
			let mut weight_values = [0.0f32; 96];
			let count = drawable.morph_weights.len().min(96);
			weight_values[..count].copy_from_slice(&drawable.morph_weights[..count]);
			gl.uniform_4_f32_slice(gl.get_uniform_location(example_program, "morphWeights[0]").as_ref(), &weight_values);
			gl.uniform_1_i32(gl.get_uniform_location(example_program, "morphTexture").as_ref(), SKINNED_MORPH_TEXTURE_UNIT as i32);
			gl.active_texture(glow::TEXTURE0 + SKINNED_MORPH_TEXTURE_UNIT);
			gl.bind_texture(glow::TEXTURE_2D, drawable.morph_texture);
			gl.active_texture(glow::TEXTURE0);
		}
		example_capture_list.push(capture(gl, example_program, drawable.vertex_array, drawable.vertex_count));
	}
	result.face_drawable_count = face_drawable_list.len();
	result.capture_error = unsafe { gl.get_error() };
	// 예제 판의 꼭짓점을 차례로 이어 툰 모형의 모프 범위와 맞댄다. (둘 다 GLB 프리미티브 차례, 쉬는 자리가 같은지 먼저 본다)
	result.example_vertex_count = example_capture_list.iter().map(|values| values.len() / 6).sum();
	let first_vertex = morph.first_vertex;
	let mut example_vertex = 0;
	for values in example_capture_list.iter() {
		for local_index in 0..values.len() / 6 {
			let toon_index = first_vertex + example_vertex;
			example_vertex += 1;
			let vertex_offset = toon_index * VERTEX_FLOAT_COUNT;
			for axis in 0..3 {
				result.rest_difference = result.rest_difference.max((arrays.vertex_data[vertex_offset + axis] as f64 - toon_rest[toon_index * 6 + axis] as f64).abs());
				result.position_difference = result.position_difference.max((values[local_index * 6 + axis] as f64 - toon_morphed[toon_index * 6 + axis] as f64).abs());
			}
			let normal_x = values[local_index * 6 + 3] as f64;
			let normal_y = values[local_index * 6 + 4] as f64;
			let normal_z = values[local_index * 6 + 5] as f64;
			let normal_length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
			result.normal_difference = result.normal_difference.max((normal_x / normal_length - toon_morphed[toon_index * 6 + 3] as f64).abs()).max((normal_y / normal_length - toon_morphed[toon_index * 6 + 4] as f64).abs()).max((normal_z / normal_length - toon_morphed[toon_index * 6 + 5] as f64).abs());
			let move_x = toon_morphed[toon_index * 6] as f64 - toon_rest[toon_index * 6] as f64;
			let move_y = toon_morphed[toon_index * 6 + 1] as f64 - toon_rest[toon_index * 6 + 1] as f64;
			let move_z = toon_morphed[toon_index * 6 + 2] as f64 - toon_rest[toon_index * 6 + 2] as f64;
			let move_length = (move_x * move_x + move_y * move_y + move_z * move_z).sqrt();
			result.largest_move = result.largest_move.max(move_length);
			result.moved_count += if move_length > 1e-6 { 1 } else { 0 };
		}
	}
	// 모프 범위 밖 꼭짓점(몸, 머리카락)은 움직이지 않는다.
	for vertex_index in 0..vertex_count {
		if vertex_index >= first_vertex && vertex_index < first_vertex + morph.vertex_count {
			continue;
		}
		if (0..3).any(|axis| toon_morphed[vertex_index * 6 + axis] != toon_rest[vertex_index * 6 + axis]) {
			result.outside_move_count += 1;
		}
	}
	unsafe {
		for block_buffer in block_buffers {
			gl.delete_buffer(block_buffer);
		}
		gl.delete_vertex_array(body_vertex_array);
		gl.delete_buffer(body_buffer);
		gl.use_program(None);
		gl.delete_program(toon_program);
		gl.delete_program(example_program);
	}
	// VRM 을 툰 렌더러로 그려 GL 오류가 없는지. (몸, 껍데기 없음, 그림자, 화면 공간 바깥선)
	scene.clear();
	result.vrm_clear_error = unsafe { gl.get_error() };
	let vrm_options = ToonDrawOptions { morph_weights: Some(&vrm_weights), ..ToonDrawOptions::default() };
	scene.draw_shadows(&vrm_mesh, vrm_options);
	result.vrm_shadow_pass_error = unsafe { gl.get_error() };
	if scene.screen_outline.begin_line_ids(gl, &scene.view_matrix, &scene.projection_matrix) {
		scene.screen_outline.draw_mesh(gl, &vrm_mesh, &Matrix4::create_identity(), 1, ToonLineDrawOptions { morph_weights: Some(&vrm_weights), ..ToonLineDrawOptions::default() });
		scene.screen_outline.end_line_ids(gl);
	}
	result.vrm_shadow_error = unsafe { gl.get_error() };
	scene.renderer.begin_frame_with_matrices(gl, &scene.view_matrix, &scene.projection_matrix);
	scene.renderer.draw_mesh(gl, &vrm_mesh, &Matrix4::create_identity(), vrm_options);
	scene.renderer.end_frame(gl);
	scene.screen_outline.draw_outline(gl);
	result.vrm_error = unsafe { gl.get_error() };
	scene.renderer.delete_mesh(gl, vrm_mesh);
	skinned_model.destroy(gl);
	result
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	// 원본의 '크롬을 찾음' 검사 자리.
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

	// 1. 구 둘. (왼쪽 구만 모프 타깃 lift 로 0.25 올린다, 자리를 1/1024 칸에 맞춰 올린 자리가 실수로 꼭 맞게)
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_sun_direction(SUN_DIRECTION);
	renderer.set_outline_color([0.1, 0.05, 0.1, 1.0]);
	let mut screen_outline = ToonScreenOutline::new(gl).expect("화면 공간 바깥선");
	screen_outline.set_width(2.0, ToonOutlineWidthUnit::Pixel);
	screen_outline.set_crease(50.0, 1.0, 0.8);
	let shadow_map = ShadowMap::new(gl, 512).expect("그림자 맵");
	let source_sphere = create_sphere_geometry(0.35, 32, 20, std::f64::consts::PI);
	let sphere = ToonGeometry { positions: source_sphere.positions.iter().map(|value| (value * 1024.0).round() / 1024.0).collect(), normals: source_sphere.normals.clone(), indices: source_sphere.indices.clone(), ..ToonGeometry::default() };
	let lift = 0.25;
	let (morph_arrays, left_vertex_count, left_outline_count) = build_spheres(&sphere, 0.5, true, lift);
	let morph_vertex_range = morph_arrays.morph_vertex_range;
	let outline_morph_vertex_range = morph_arrays.outline_morph_vertex_range;
	let mut morph_mesh = renderer.create_mesh(gl, &morph_arrays).expect("모프 모형");
	let plain_mesh = renderer.create_mesh(gl, &build_spheres(&sphere, 0.5, false, lift).0).expect("모프 없는 모형");
	let baked_mesh = renderer.create_mesh(gl, &build_spheres(&sphere, 0.5 + lift, false, lift).0).expect("올려 지은 모형");
	let morph_target_names: Vec<String> = morph_mesh.get_morph_target_names().to_vec();
	let lift_index = renderer.get_morph_target_index(&morph_mesh, "lift");
	let missing_index = renderer.get_morph_target_index(&morph_mesh, "missing");
	let mut floor_builder = MeshBuilder::new();
	floor_builder.add_part(&create_box_geometry(4.0, 0.1, 4.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#a8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let floor_mesh = renderer.create_mesh(gl, &floor_builder.read_arrays()).expect("바닥 모형");
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.6, 3.2), Vector3::create(0.0, 0.45, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.75, WIDTH as f64 / HEIGHT as f64, 0.1, 30.0);
	// 그리기 줄의 바닥. (줄이 빌려 두는 모형이라 장면 밖에 따로 짓는다)
	let mut queue_floor_builder = MeshBuilder::new();
	queue_floor_builder.add_part(&create_box_geometry(4.0, 0.1, 4.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#a8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let queue_floor_mesh = renderer.create_mesh(gl, &queue_floor_builder.read_arrays()).expect("그리기 줄 바닥 모형");
	let mut scene = Scene { gl, framebuffer, renderer, screen_outline, shadow_map, floor_mesh, view_matrix, projection_matrix };
	let mut camera = Camera3D::new();
	camera.set_matrices(&view_matrix, &projection_matrix);
	let weight_one = [1.0f32];
	let weight_zero = [0.0f32];
	let weight_half = [0.5f32];
	let plain = scene.read_full_frame(&plain_mesh, ToonDrawOptions::default());
	let morph_zero = scene.read_full_frame(&morph_mesh, with_weights(&weight_zero));
	let morph_default = scene.read_full_frame(&morph_mesh, ToonDrawOptions::default());
	let morph_one = scene.read_full_frame(&morph_mesh, with_weights(&weight_one));
	let baked = scene.read_full_frame(&baked_mesh, ToonDrawOptions::default());
	let morph_half = scene.read_full_frame(&morph_mesh, with_weights(&weight_half));
	let outline_morph_zero = scene.read_outline_frame(&morph_mesh, with_weights(&weight_zero));
	let outline_morph_one = scene.read_outline_frame(&morph_mesh, with_weights(&weight_one));
	let outline_baked = scene.read_outline_frame(&baked_mesh, ToonDrawOptions::default());
	let shadow_morph_zero = scene.read_shadow_frame(&morph_mesh, with_weights(&weight_zero));
	let shadow_morph_one = scene.read_shadow_frame(&morph_mesh, with_weights(&weight_one));
	let shadow_baked = scene.read_shadow_frame(&baked_mesh, ToonDrawOptions::default());
	let screen_morph_zero = scene.read_screen_outline_frame(&morph_mesh, with_weights(&weight_zero));
	let screen_morph_one = scene.read_screen_outline_frame(&morph_mesh, with_weights(&weight_one));
	let screen_baked = scene.read_screen_outline_frame(&baked_mesh, ToonDrawOptions::default());
	let instanced_morph_one = scene.read_instanced_frame(&morph_mesh, with_weights(&weight_one));
	let instanced_baked = scene.read_instanced_frame(&baked_mesh, ToonDrawOptions::default());
	let (queue_morph, queue_baked, line_queue_morph, line_queue_baked, queue_changed, queue_changed_baked) = {
		let mut queue = ToonDrawQueue::new();
		let queue_morph = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &morph_mesh, with_weights(&weight_one), &morph_mesh, with_weights(&weight_zero));
		let queue_baked = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &baked_mesh, ToonDrawOptions::default(), &plain_mesh, ToonDrawOptions::default());
		// 화면 공간 바깥선을 맡긴 그리기 줄. (같은 모형 둘을 다른 가중치로, 선의 판 자동 인스턴싱이 첫 모형의 가중치로 둘을 묶지 않는다)
		let (line_queue_morph, line_queue_baked) = {
			let Scene { gl, framebuffer, renderer, screen_outline, .. } = &mut scene;
			let mut line_queue = ToonDrawQueue::new();
			line_queue.set_screen_outline(Some(screen_outline));
			let line_queue_morph = read_line_queue_frame(gl, *framebuffer, renderer, &mut line_queue, &camera, &morph_mesh, with_weights(&weight_zero), &morph_mesh, with_weights(&weight_one));
			let line_queue_baked = read_line_queue_frame(gl, *framebuffer, renderer, &mut line_queue, &camera, &plain_mesh, ToonDrawOptions::default(), &baked_mesh, ToonDrawOptions::default());
			(line_queue_morph, line_queue_baked)
		};
		// 가중치를 바꾼 다음 그리기에도 걸린다. (그림자 캐시 기록이 가중치를 본다)
		read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &morph_mesh, with_weights(&weight_zero), &plain_mesh, ToonDrawOptions::default());
		let queue_changed = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &morph_mesh, with_weights(&weight_one), &plain_mesh, ToonDrawOptions::default());
		let queue_changed_baked = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &baked_mesh, ToonDrawOptions::default(), &plain_mesh, ToonDrawOptions::default());
		(queue_morph, queue_baked, line_queue_morph, line_queue_baked, queue_changed, queue_changed_baked)
	};
	// 모형의 기본 가중치. (꼴에 주지 않으면 이것, 그리기 줄은 같은 모형 둘을 묶는다)
	morph_mesh.get_morph_weights_mut()[0] = 1.0;
	let default_one = scene.read_full_frame(&morph_mesh, ToonDrawOptions::default());
	let (queue_default, queue_default_baked) = {
		let mut queue = ToonDrawQueue::new();
		let queue_default = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &morph_mesh, ToonDrawOptions::default(), &morph_mesh, ToonDrawOptions::default());
		let queue_default_baked = read_queue_frame(&mut scene, &mut queue, &camera, &queue_floor_mesh, &baked_mesh, ToonDrawOptions::default(), &baked_mesh, ToonDrawOptions::default());
		(queue_default, queue_default_baked)
	};
	morph_mesh.get_morph_weights_mut()[0] = 0.0;
	let restored = scene.read_full_frame(&morph_mesh, ToonDrawOptions::default());
	let scene_error = unsafe { gl.get_error() };

	// 2. 예제 toonshading 의 VRM.
	let vanilla_js_path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
	let vrm_path = std::path::Path::new(&vanilla_js_path).join("examples").join("toonshading").join("assets").join("VRM1_Constraint_Twist_Sample.vrm");
	let vrm_result = match std::fs::read(&vrm_path) {
		Ok(bytes) => {
			Some(read_vrm_result(&mut scene, &bytes))
		}
		Err(_) => {
			println!("(원본 저장소의 예제 VRM 이 없어 VRM 맞대기는 건너뜀: {})", vrm_path.display());
			None
		}
	};
	let gl = scene.gl;
	scene.renderer.delete_mesh(gl, morph_mesh);
	scene.renderer.delete_mesh(gl, plain_mesh);
	scene.renderer.delete_mesh(gl, baked_mesh);
	scene.renderer.delete_mesh(gl, queue_floor_mesh);
	let Scene { renderer, mut screen_outline, floor_mesh, .. } = scene;
	renderer.delete_mesh(gl, floor_mesh);
	screen_outline.destroy(gl);
	let final_error = unsafe { gl.get_error() };

	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		for (name, pixels) in [("plain", &plain), ("morphOne", &morph_one), ("baked", &baked), ("morphHalf", &morph_half), ("outlineMorphOne", &outline_morph_one), ("shadowMorphOne", &shadow_morph_one), ("screenMorphOne", &screen_morph_one), ("queueMorph", &queue_morph)] {
			std::fs::write(std::path::Path::new(&dump_path).join(format!("toonmorph_{}.rgba", name)), pixels).unwrap();
		}
	}
	check(&mut check_count, scene_error == 0, &format!("구 장면 GL 오류 없음 ({})", scene_error));
	if let Some(vrm_result) = vrm_result.as_ref() {
		check(&mut check_count, vrm_result.load_error == 0 && vrm_result.capture_error == 0 && vrm_result.vrm_clear_error == 0 && vrm_result.vrm_shadow_pass_error == 0 && vrm_result.vrm_shadow_error == 0 && vrm_result.vrm_error == 0 && final_error == 0, &format!("VRM 읽기, 맞대기, 화면 비우기, 그림자, 선의 판, 몸 그리기, 지우기 GL 오류 없음 ({}, {}, {}, {}, {}, {}, {})", vrm_result.load_error, vrm_result.capture_error, vrm_result.vrm_clear_error, vrm_result.vrm_shadow_pass_error, vrm_result.vrm_shadow_error, vrm_result.vrm_error, final_error));
	}
	check(&mut check_count, lift_index == Some(0) && missing_index.is_none() && morph_target_names.join(",") == "lift", "타깃 이름과 차례");
	check(&mut check_count, morph_vertex_range.0 == 0 && morph_vertex_range.1 == left_vertex_count, &format!("몸 모프 범위가 왼쪽 구 꼭짓점 ({:?})", morph_vertex_range));
	check(&mut check_count, outline_morph_vertex_range.0 == 0 && outline_morph_vertex_range.1 == left_outline_count, &format!("껍데기 모프 범위가 왼쪽 구 껍데기 ({:?})", outline_morph_vertex_range));
	// 끄면 바이트 그대로.
	let zero_result = compare(&morph_zero, &plain, 0);
	check(&mut check_count, zero_result.0 == 0, &format!("가중치 0 은 모프 없는 모형과 바이트까지 같음 ({})", describe(zero_result)));
	let default_result = compare(&morph_default, &plain, 0);
	check(&mut check_count, default_result.0 == 0, &format!("가중치를 주지 않으면(기본 0) 모프 없는 모형과 바이트까지 같음 ({})", describe(default_result)));
	let restored_result = compare(&restored, &plain, 0);
	check(&mut check_count, restored_result.0 == 0, &format!("기본 가중치를 0 으로 되돌리면 바이트까지 같음 ({})", describe(restored_result)));
	// 켜면 올린 모형과 같다. (몸, 그림자, 껍데기, 화면 공간 바깥선을 모두 그린 장)
	let one_result = compare(&morph_one, &baked, 0);
	check(&mut check_count, one_result.0 == 0, &format!("가중치 1 은 처음부터 올려 지은 모형과 같음 ({})", describe(one_result)));
	let moved_result = compare(&morph_one, &plain, 0);
	check(&mut check_count, moved_result.0 > 500, &format!("가중치 1 은 화면이 바뀜 ({})", describe(moved_result)));
	let right_result = compare(&morph_one, &plain, (WIDTH as f64 * 0.6).floor() as usize);
	check(&mut check_count, right_result.0 == 0, &format!("바뀐 화소는 왼쪽 구 쪽에만 (오른쪽 40 %: {})", describe(right_result)));
	let half_result = compare(&morph_half, &plain, 0);
	let half_to_one_result = compare(&morph_half, &morph_one, 0);
	check(&mut check_count, half_result.0 > 0 && half_to_one_result.0 > 0, &format!("가중치 0.5 는 0 과 1 사이 ({}, {})", describe(half_result), describe(half_to_one_result)));
	// 패스마다 따라감.
	let outline_result = compare(&outline_morph_one, &outline_baked, 0);
	let outline_moved_result = compare(&outline_morph_one, &outline_morph_zero, 0);
	check(&mut check_count, outline_result.0 == 0 && outline_moved_result.0 > 100, &format!("껍데기 바깥선이 모프를 따라감 (올려 지은 것과 {}, 가중치 0 과 {})", describe(outline_result), describe(outline_moved_result)));
	let shadow_result = compare(&shadow_morph_one, &shadow_baked, 0);
	let shadow_moved_result = compare(&shadow_morph_one, &shadow_morph_zero, 0);
	check(&mut check_count, shadow_result.0 == 0 && shadow_moved_result.0 > 50, &format!("그림자가 모프를 따라감 (올려 지은 것과 {}, 가중치 0 과 {})", describe(shadow_result), describe(shadow_moved_result)));
	let screen_result = compare(&screen_morph_one, &screen_baked, 0);
	let screen_moved_result = compare(&screen_morph_one, &screen_morph_zero, 0);
	check(&mut check_count, screen_result.0 == 0 && screen_moved_result.0 > 50, &format!("화면 공간 바깥선(선의 판)이 모프를 따라감 (올려 지은 것과 {}, 가중치 0 과 {})", describe(screen_result), describe(screen_moved_result)));
	let instanced_result = compare(&instanced_morph_one, &instanced_baked, 0);
	check(&mut check_count, instanced_result.0 == 0, &format!("인스턴스 그리기도 같은 가중치 ({})", describe(instanced_result)));
	let queue_result = compare(&queue_morph, &queue_baked, 0);
	check(&mut check_count, queue_result.0 == 0, &format!("그리기 줄의 같은 모형 둘이 제 가중치로 그려짐 (묶지 않음, {})", describe(queue_result)));
	let line_queue_result = compare(&line_queue_morph, &line_queue_baked, 0);
	check(&mut check_count, line_queue_result.0 == 0, &format!("화면 공간 바깥선을 맡긴 그리기 줄의 같은 모형 둘이 선의 판에도 제 가중치로 그려짐 (묶지 않음, {})", describe(line_queue_result)));
	let queue_changed_result = compare(&queue_changed, &queue_changed_baked, 0);
	check(&mut check_count, queue_changed_result.0 == 0, &format!("바꾼 가중치가 그림자 캐시와 몸에 걸림 ({})", describe(queue_changed_result)));
	let default_one_result = compare(&default_one, &baked, 0);
	check(&mut check_count, default_one_result.0 == 0, &format!("모형의 기본 가중치 1 은 올려 지은 모형과 같음 ({})", describe(default_one_result)));
	let queue_default_result = compare(&queue_default, &queue_default_baked, 0);
	check(&mut check_count, queue_default_result.0 == 0, &format!("기본 가중치는 그리기 줄이 묶어 그려도 같음 ({})", describe(queue_default_result)));
	// 예제 VRM 맞대기.
	let mut vrm_summary = String::from("VRM 건너뜀");
	if let Some(vrm_result) = vrm_result.as_ref() {
		check(&mut check_count, vrm_result.vrm_target_count == 57 && vrm_result.vrm_weight_count >= 3, &format!("VRM 타깃 수 57, 표정 바인딩 타깃 ({}, {})", vrm_result.vrm_target_count, vrm_result.vrm_weight_count));
		check(&mut check_count, vrm_result.face_drawable_count > 0 && vrm_result.example_vertex_count == vrm_result.vrm_morph_vertex_range.1, &format!("예제 모프 판의 꼭짓점 수가 툰 모프 범위와 같음 ({}, {:?})", vrm_result.example_vertex_count, vrm_result.vrm_morph_vertex_range));
		check(&mut check_count, vrm_result.rest_difference == 0.0, &format!("쉬는 자리가 같음 (가장 큰 차이 {})", vrm_result.rest_difference));
		check(&mut check_count, vrm_result.position_difference == 0.0, &format!("표정 건 꼭짓점 자리가 예제 MORPH_GLSL 과 같음 (가장 큰 차이 {})", vrm_result.position_difference));
		check(&mut check_count, vrm_result.normal_difference < 1e-6, &format!("표정 건 노멀이 예제 MORPH_GLSL 과 같음 (가장 큰 차이 {})", vrm_result.normal_difference));
		check(&mut check_count, vrm_result.moved_count > 1000 && vrm_result.largest_move > 0.001, &format!("표정으로 꼭짓점이 움직임 ({} 개, 가장 큰 {:.5})", vrm_result.moved_count, vrm_result.largest_move));
		check(&mut check_count, vrm_result.outside_move_count == 0, &format!("모프 범위 밖 꼭짓점은 그대로 ({})", vrm_result.outside_move_count));
		vrm_summary = format!("VRM 꼭짓점 {} 개 예제와 자리 차이 {} 노멀 차이 {:.2e}, 움직인 꼭짓점 {} 개", vrm_result.example_vertex_count, vrm_result.position_difference, vrm_result.normal_difference, vrm_result.moved_count);
	}
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
	println!("툰 모프 타깃 찍기 시험 통과 (끔 바이트 같음, 켬 {} 화소 바뀜 왼쪽만, 껍데기, 그림자, 화면 바깥선, 인스턴스, 그리기 줄이 올려 지은 모형과 같음, {}, {} 개 확인)", moved_result.0, vrm_summary, check_count);
}
