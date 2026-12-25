//==============================================================================
//! 툰 후처리 패스를 지운 뒤 다음 프레임의 GL 오류 시험. (원본 tests/graphics3d/toonpassdestroychrome.test.mjs 와 같은 갈래, 같은 검사)
//! - GL 은 쓰는 중인 프로그램을 지워도 풀 때까지 쓰는 프로그램(CURRENT_PROGRAM)으로 남겨 두고, 다른 프로그램을 쓴 뒤 그 이름을 다시 쓰게 하면 오류다. (데스크탑 INVALID_VALUE, WebGL INVALID_OPERATION)
//!   상태를 적어 두었다 되돌리는 그리기(ToonRenderer, ToonScreenOutline, ToonVfx)가 다음 프레임에 그것을 다시 걸면 오류가 난다.
//! - 뼈 행렬 블록 버퍼(JointBlockBuffer)는 JOINT_BLOCK_BINDING 자리에 늘 버퍼가 묶여 있어야 한다. 묶인 버퍼를 지우면 GL 이 자리를 비워
//!   JointBlock 을 쓰는 다른 렌더러의 그리기가 INVALID_OPERATION 이다. (화면 바깥선, 모서리 어둠의 미리 그리기를 지운 뒤)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 패스마다 한 프레임 그리고 지운 뒤, 툰 렌더러로 한 프레임 더 그려 GL 오류가 없는지 본다.
//!   패스: 합성(FXAA 없음), FXAA, 후처리 뒤 그리기의 옮기기, FXAA 와 후처리 뒤 그리기, 블룸(BloomEffect), 다단 블룸(MultiLevelBloomEffect),
//!   모서리 어둠(GTAO 세 패스와 미리 그리기), 깊이 림(패스와 세기 표와 미리 그리기), 화면 공간 반사(패스 둘과 판과 반사 표), 화면 바깥선(ToonScreenOutline), 셰이더 프로그램 하나(ShaderProgram::destroy).
//! - 갈래 둘을 돈다. 원본은 컨텍스트 둘(툰 렌더러가 생성 때 상태 캐시를 거는 것, 렌더러보다 먼저 캐시를 건 것)에서 한다.
//!   러스트는 Graphic 이 늘 캐시를 먼저 걸어 같은 컨텍스트에서, 갈래마다 상태 캐시를 잊고(reset_gl_state_cache, 모르는 값은 GL 에 묻는다) 시작하는 것과 기억을 이어 가는 것으로 한다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonpassdestroy
//==============================================================================
use vanilla::{create_box_geometry, BloomEffect, Camera3D, Engine, EngineConfiguration, FullscreenPass, GlContext, Graphic, Matrix4, MeshBuilder, MultiLevelBloomEffect, ShaderProgram, ToonDrawOptions, ToonLineDrawOptions, ToonMesh, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonScreenOutline, ToonViewOutput, Vector2, Vector3};

/// 그리는 너비. (원본 캔버스와 같다)
const WIDTH: i32 = 160;
/// 그리는 높이.
const HEIGHT: i32 = 100;
/// 셰이더 프로그램 하나 갈래의 버텍스 셰이더. (원본 시험과 같은 글)
const PROGRAM_VERTEX_SHADER: &str = "#version 300 es\nvoid main() {\n\tgl_Position = vec4(0.0, 0.0, 0.0, 1.0);\n}\n";
/// 흰색 프래그먼트 셰이더. (원본 시험과 같은 글)
const WHITE_FRAGMENT_SHADER: &str = "#version 300 es\nprecision highp float;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = vec4(1.0);\n}\n";

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 한 갈래의 결과. (원본 caseList 의 칸)
struct CaseResult {
	name: &'static str,
	exception_message: Option<String>,
	error_before_next_frame: u32,
	error_after_next_frame: u32,
	is_current_program_valid: bool,
}

/// 갈래 장면. (렌더러, 상자, 카메라)
struct CaseScene {
	renderer: ToonRenderer,
	mesh: ToonMesh,
	camera: Camera3D,
}

impl CaseScene {
	//==============================================================================
	/// 툰 렌더러로 화면에 바로 한 프레임. (원본 drawPlainFrame, 그리기 앞에 상태를 적고 뒤에 되돌린다)
	//==============================================================================
	fn draw_plain_frame(&mut self, gl: &GlContext) {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			gl.viewport(0, 0, WIDTH, HEIGHT);
		}
		self.renderer.set_hdr_output(false);
		self.renderer.begin_frame_with_camera(gl, &self.camera);
		self.renderer.draw_mesh(gl, &self.mesh, &Matrix4::create_rotation_y(0.37), ToonDrawOptions::default());
		self.renderer.end_frame(gl);
	}

	//==============================================================================
	/// 후처리로 한 프레임. (원본 drawPostProcessFrame, is_after_pass_added 면 후처리 뒤 그리기를 넣는다)
	//==============================================================================
	fn draw_post_process_frame(&mut self, gl: &GlContext, post_process: &ToonPostProcess, is_after_pass_added: bool) {
		self.renderer.set_hdr_output(post_process.get_use_float_color());
		post_process.begin(gl, [0.15, 0.18, 0.24]);
		self.renderer.begin_frame_with_camera(gl, &self.camera);
		self.renderer.draw_mesh(gl, &self.mesh, &Matrix4::create_rotation_y(0.37), ToonDrawOptions::default());
		self.renderer.end_frame(gl);
		if is_after_pass_added {
			post_process.add_after_post_process_pass(|_pass_gl: &GlContext, _output: ToonViewOutput| {});
		}
		post_process.end(gl, None, [0, 0, WIDTH, HEIGHT]);
	}
}

//==============================================================================
/// 패스 아홉 갈래. (원본 runContext, is_cache_reset 이면 갈래마다 상태 캐시를 잊고 시작한다)
//==============================================================================
fn run_cases(graphic: &Graphic, is_cache_reset: bool) -> Vec<CaseResult> {
	let gl = graphic.get_gl();
	if is_cache_reset {
		graphic.reset_gl_state_cache();
	}
	let renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#e0a050", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("상자 모형");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.7, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(1.6, 1.1, 2.6), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut scene = CaseScene { renderer, mesh, camera };
	let mut case_list: Vec<CaseResult> = Vec::new();
	// 한 갈래: 그리고 지운 뒤(이때까지 오류 없음), 다음 프레임을 그려 오류를 읽는다.
	let mut run_case = |name: &'static str, scene: &mut CaseScene, draw_and_destroy: &mut dyn FnMut(&GlContext, &mut CaseScene)| {
		if is_cache_reset {
			graphic.reset_gl_state_cache();
		}
		unsafe {
			gl.get_error();
		}
		// 원본의 try, catch 자리. (expect 가 멈추면 그 글을 담는다)
		let exception_message = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw_and_destroy(gl, scene))) {
			Ok(()) => {
				None
			}
			Err(payload) => {
				Some(payload.downcast_ref::<String>().cloned().or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string())).unwrap_or_default())
			}
		};
		let error_before_next_frame = unsafe { gl.get_error() };
		scene.draw_plain_frame(gl);
		let error_after_next_frame = unsafe { gl.get_error() };
		let current_program = unsafe { gl.get_parameter_program(glow::CURRENT_PROGRAM) };
		let is_current_program_valid = current_program.is_none_or(|program| unsafe { gl.is_program(program) });
		case_list.push(CaseResult { name, exception_message, error_before_next_frame, error_after_next_frame, is_current_program_valid });
	};
	run_case("composite", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new(gl, WIDTH, HEIGHT).expect("후처리");
		scene.draw_post_process_frame(gl, &post_process, false);
		post_process.destroy(gl);
	});
	run_case("fxaa", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new(gl, WIDTH, HEIGHT).expect("후처리");
		post_process.set_fxaa(true, 0.3);
		scene.draw_post_process_frame(gl, &post_process, false);
		post_process.destroy(gl);
	});
	run_case("afterPostProcessCopy", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new(gl, WIDTH, HEIGHT).expect("후처리");
		scene.draw_post_process_frame(gl, &post_process, true);
		post_process.destroy(gl);
	});
	run_case("afterPostProcessFxaa", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() }).expect("후처리");
		post_process.set_fxaa(true, 0.0);
		scene.draw_post_process_frame(gl, &post_process, true);
		post_process.destroy(gl);
	});
	run_case("ambientOcclusion", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { use_depth_texture: true, ..ToonPostProcessOptions::default() }).expect("후처리");
		post_process.set_ambient_occlusion(true, 0.8, 0.5, 0.5, 0.0);
		let view_matrix = scene.camera.get_view_matrix();
		let projection_matrix = scene.camera.get_projection_matrix();
		{
			let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("모서리 어둠 미리 그리기");
			prepass.begin_line_ids(gl, &view_matrix, &projection_matrix);
			prepass.draw_mesh(gl, &scene.mesh, &Matrix4::create_rotation_y(0.37), 1, ToonLineDrawOptions::default());
			prepass.end_line_ids(gl);
		}
		post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		scene.draw_post_process_frame(gl, &post_process, false);
		post_process.destroy(gl);
	});
	run_case("depthRim", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("후처리");
		post_process.set_depth_rim(&vanilla::DepthRimSettings { is_enabled: true, ..vanilla::DepthRimSettings::default() });
		post_process.set_depth_rim_line_strength(1, 0.5);
		let view_matrix = scene.camera.get_view_matrix();
		let projection_matrix = scene.camera.get_projection_matrix();
		{
			let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("깊이 림 미리 그리기");
			prepass.begin_line_ids(gl, &view_matrix, &projection_matrix);
			prepass.draw_mesh(gl, &scene.mesh, &Matrix4::create_rotation_y(0.37), 1, ToonLineDrawOptions::default());
			prepass.end_line_ids(gl);
		}
		post_process.begin(gl, [0.1, 0.1, 0.1]);
		assert!(post_process.draw_depth_rim_with_prepass(gl, &view_matrix, &projection_matrix, None));
		post_process.end(gl, None, [0, 0, WIDTH, HEIGHT]);
		post_process.destroy(gl);
	});
	run_case("screenReflection", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("후처리");
		post_process.set_screen_reflection(&vanilla::ScreenReflectionSettings { is_enabled: true, ..vanilla::ScreenReflectionSettings::default() });
		post_process.set_screen_reflection_line_strength(1, 0.5, 0.4);
		let view_matrix = scene.camera.get_view_matrix();
		let projection_matrix = scene.camera.get_projection_matrix();
		{
			let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("화면 공간 반사 미리 그리기");
			prepass.begin_line_ids(gl, &view_matrix, &projection_matrix);
			prepass.draw_mesh(gl, &scene.mesh, &Matrix4::create_rotation_y(0.37), 1, ToonLineDrawOptions::default());
			prepass.end_line_ids(gl);
		}
		post_process.set_quality_following(vanilla::QualityItem::ScreenSpaceReflection, false);
		post_process.begin(gl, [0.1, 0.1, 0.1]);
		assert!(post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix));
		post_process.end(gl, None, [0, 0, WIDTH, HEIGHT]);
		post_process.destroy(gl);
	});
	run_case("bloomEffect", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new(gl, WIDTH, HEIGHT).expect("후처리");
		scene.draw_post_process_frame(gl, &post_process, false);
		let scene_texture = post_process.get_scene_render_target().get_color_texture(0);
		let mut bloom_effect = BloomEffect::new(gl).expect("블룸");
		bloom_effect.resize(gl, WIDTH, HEIGHT).expect("블룸 크기");
		bloom_effect.render(gl, scene_texture);
		bloom_effect.destroy(gl);
		post_process.destroy(gl);
	});
	run_case("multiLevelBloomEffect", &mut scene, &mut |gl, scene| {
		let mut post_process = ToonPostProcess::new(gl, WIDTH, HEIGHT).expect("후처리");
		scene.draw_post_process_frame(gl, &post_process, false);
		let scene_texture = post_process.get_scene_render_target().get_color_texture(0);
		let mut multi_level_bloom_effect = MultiLevelBloomEffect::new(gl, 5, true).expect("다단 블룸");
		multi_level_bloom_effect.resize(gl, WIDTH, HEIGHT).expect("다단 블룸 크기");
		multi_level_bloom_effect.render(gl, scene_texture);
		multi_level_bloom_effect.destroy(gl);
		post_process.destroy(gl);
	});
	run_case("screenOutline", &mut scene, &mut |gl, scene| {
		let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
		let view_matrix = scene.camera.get_view_matrix();
		let projection_matrix = scene.camera.get_projection_matrix();
		outline.begin_line_ids(gl, &view_matrix, &projection_matrix);
		outline.draw_mesh(gl, &scene.mesh, &Matrix4::create_rotation_y(0.37), 1, ToonLineDrawOptions::default());
		outline.end_line_ids(gl);
		// 선 판 프로그램을 쓰는 채로 지운다. (그리기 사이에 지우는 게임 코드와 같은 꼴)
		let fullscreen_pass = FullscreenPass::new(gl, WHITE_FRAGMENT_SHADER).expect("전체 화면 패스");
		fullscreen_pass.use_program(gl);
		fullscreen_pass.destroy(gl);
		outline.destroy(gl);
	});
	run_case("shaderProgram", &mut scene, &mut |gl, _scene| {
		let shader_program = ShaderProgram::new(gl, PROGRAM_VERTEX_SHADER, WHITE_FRAGMENT_SHADER).expect("셰이더 프로그램");
		shader_program.use_program(gl);
		shader_program.destroy(gl);
	});
	scene.renderer.delete_mesh(gl, scene.mesh);
	scene.renderer.destroy(gl);
	case_list
}

fn main() {
	// 숨긴 창으로 돌린다. (찍기 모드, 엔진은 돌리지 않는다)
	std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("toonpassdestroy_{frame}.png"));
	std::env::set_var("VANILLA_CAPTURE_FRAMES", "100000000");
	let mut check_count = 0u32;
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.reference_resolution_size = Vector2::create(400.0, 300.0);
	engine_configuration.default_font_url = String::new();
	engine_configuration.use_dev_tools = false;
	engine_configuration.antialias = false;
	let engine = Engine::new(engine_configuration);
	let graphic = engine.get_graphic();
	// 원본의 '크롬을 찾음' 검사 자리.
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let result_list = [("reset", run_cases(&graphic, true)), ("cached", run_cases(&graphic, false))];
	for (context_name, case_list) in result_list.iter() {
		for result in case_list.iter() {
			let label = format!("{} {}", context_name, result.name);
			check(&mut check_count, result.exception_message.is_none(), &format!("{}: 멈추지 않음 ({:?})", label, result.exception_message));
			check(&mut check_count, result.error_before_next_frame == 0, &format!("{}: 그리고 지울 때 GL 오류 없음 ({})", label, result.error_before_next_frame));
			check(&mut check_count, result.error_after_next_frame == 0, &format!("{}: 지운 뒤 다음 프레임에 GL 오류 없음 ({})", label, result.error_after_next_frame));
			check(&mut check_count, result.is_current_program_valid, &format!("{}: 다음 프레임 뒤 쓰는 프로그램이 지운 것이 아님", label));
		}
		println!("  {}: {} 갈래", context_name, case_list.len());
	}
	println!("툰 패스 지우기 시험 통과 ({} 검사)", check_count);
}
