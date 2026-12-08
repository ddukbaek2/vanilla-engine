//==============================================================================
//! 툰 후처리 뒤 그리기 자리의 찍기 시험. (원본 tests/graphics3d/toonafterpostprocesschrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 상자를 ToonPostProcess(노출 1.6, 블룸)로 320 x 200 프레임버퍼(RGBA8, 깊이 24)에 그리고,
//!   add_after_post_process_pass 로 색 사각형 둘을 그린다. 뒤 사각형은 NDC 깊이 0.999(상자 뒤, 바탕 앞), 앞 사각형은 -0.5 다. 색은 k / 255 라 톤매핑을 거치지 않으면 바이트가 정확히 k 다.
//! - 넣지 않은 프레임과 빈 콜백을 넣은 프레임은 해상도 배율 1 에서 화소가 같다. (깊이 렌더버퍼, 멀티샘플 푼 깊이, 깊이 텍스처와 FXAA)
//! - 깊이 시험을 켜면 뒤 사각형은 상자에 가리고 바탕 위에는 보인다. 끄면 상자 위에도 보인다. 같은 색을 씬에 그리면 톤매핑으로 바이트가 달라진다.
//! - FXAA, 멀티샘플(4), 해상도 배율 0.5, 출력 사각형, ToonView3D 렌더 스케일 0.5 와 함께 맞다. GL 오류가 없다.
//! - 그리기 줄: 꼴 is_drawn_after_post_process 로 보낸 공은 장면에서 빠지고(블룸, 깊이에 닿지 않음), 후처리 없이 화면 색으로 바로 그린 것과 화소가 같다.
//!   단계 AfterPostProcess 에서 깊이를 비우면 상자 뒤의 공도 위에 보인다. 후처리를 맡기지 않으면 같은 프레임 끝에 그린다.
//!   러스트 판의 줄은 후처리를 빌려 쥐므로 end_post_process 로 마치고, 넣은 수는 get_post_process 로 읽는다. (원본은 postProcess.end 와 getAfterPostProcessPassCount)
//! - ToonView3D 렌더 스케일은 Engine::run 이 도는 숨긴 창(찍기 모드 환경 변수)에서 같은 뷰를 배율 1 로 12 프레임째, 0.5 로 바꿔 24 프레임째 찍는다. (원본은 페이지 둘에서 12 프레임째)
//!   SCREEN_DUMP_PATH 를 주면 찍은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonafterpostprocess
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, Engine, EngineConfiguration, GlContext, Graphic, Matrix4, MeshBuilder, NodeId, Pivot, Scene, SceneBase, ShaderProgram, ToonDrawOptions, ToonDrawQueue, ToonDrawStage, ToonMesh, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonView3D, ToonViewOutput, Vector2, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 320;
/// 찍는 높이.
const HEIGHT: usize = 200;
/// 뒤 사각형. (클립 좌표 [왼, 아래, 오른, 위])
const BACK_RECT: [f32; 4] = [-0.8, -0.1, 0.8, 0.1];
/// 뒤 사각형 색.
const BACK_COLOR: [u8; 3] = [204, 64, 128];
/// 앞 사각형.
const FRONT_RECT: [f32; 4] = [0.5, 0.5, 0.9, 0.9];
/// 앞 사각형 색.
const FRONT_COLOR: [u8; 3] = [26, 230, 77];
/// 색 사각형 버텍스 셰이더. (원본 시험과 같은 글)
const RECT_VERTEX_SHADER: &str = "#version 300 es\nuniform vec4 rect;\nuniform float depth;\nvoid main() {\n\tvec2 corners[6] = vec2[6](vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));\n\tgl_Position = vec4(mix(rect.xy, rect.zw, corners[gl_VertexID]), depth, 1.0);\n}\n";
/// 색 사각형 프래그먼트 셰이더.
const RECT_FRAGMENT_SHADER: &str = "#version 300 es\nprecision highp float;\nuniform vec4 color;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = color;\n}\n";
/// ToonView3D 의 앞 사각형 버텍스 셰이더. (원본 시험과 같은 글)
const VIEW_RECT_VERTEX_SHADER: &str = "#version 300 es\nvoid main() {\n\tvec2 corners[6] = vec2[6](vec2(0.5, 0.5), vec2(0.9, 0.5), vec2(0.9, 0.9), vec2(0.5, 0.5), vec2(0.9, 0.9), vec2(0.5, 0.9));\n\tgl_Position = vec4(corners[gl_VertexID], -0.5, 1.0);\n}\n";
/// ToonView3D 의 앞 사각형 프래그먼트 셰이더.
const VIEW_RECT_FRAGMENT_SHADER: &str = "#version 300 es\nprecision highp float;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = vec4(26.0 / 255.0, 230.0 / 255.0, 77.0 / 255.0, 1.0);\n}\n";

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
/// RGB 가 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> u32 {
	let mut count = 0;
	for index in (0..first.len()).step_by(4) {
		if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
			count += 1;
		}
	}
	count
}

//==============================================================================
/// NDC 자리의 화소. (GL 은 아래 줄부터, viewport 는 [x, y, 너비, 높이])
//==============================================================================
fn read_ndc_pixel(pixels: &[u8], ndc_x: f64, ndc_y: f64, viewport: [f64; 4]) -> [u8; 3] {
	let pixel_x = (viewport[0] + (ndc_x * 0.5 + 0.5) * viewport[2]).floor() as usize;
	let pixel_y = (viewport[1] + (ndc_y * 0.5 + 0.5) * viewport[3]).floor() as usize;
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index], pixels[index + 1], pixels[index + 2]]
}

//==============================================================================
/// 사각형 안이거나 가장자리에서 두 화소 안쪽인지. (FXAA, 배율이 가장자리를 섞는 곳)
//==============================================================================
fn is_near_rect(pixel_x: usize, pixel_y: usize, rect: [f64; 4]) -> bool {
	let left = (rect[0] * 0.5 + 0.5) * WIDTH as f64 - 2.0;
	let right = (rect[2] * 0.5 + 0.5) * WIDTH as f64 + 2.0;
	let bottom = (rect[1] * 0.5 + 0.5) * HEIGHT as f64 - 2.0;
	let top = (rect[3] * 0.5 + 0.5) * HEIGHT as f64 + 2.0;
	let (pixel_x, pixel_y) = (pixel_x as f64, pixel_y as f64);
	pixel_x >= left && pixel_x <= right && pixel_y >= bottom && pixel_y <= top
}

//==============================================================================
/// 색 사각형 그리개. (클립 좌표의 사각형, NDC 깊이, 단색)
//==============================================================================
#[derive(Clone, Copy)]
struct RectPainter {
	program: glow::Program,
	vertex_array: glow::VertexArray,
}

impl RectPainter {
	//==============================================================================
	/// 사각형 하나 그리기.
	//==============================================================================
	fn draw(&self, gl: &GlContext, rect: [f32; 4], depth: f32, color: [u8; 3]) {
		unsafe {
			gl.use_program(Some(self.program));
			gl.bind_vertex_array(Some(self.vertex_array));
			gl.uniform_4_f32(gl.get_uniform_location(self.program, "rect").as_ref(), rect[0], rect[1], rect[2], rect[3]);
			gl.uniform_1_f32(gl.get_uniform_location(self.program, "depth").as_ref(), depth);
			gl.uniform_4_f32(gl.get_uniform_location(self.program, "color").as_ref(), (color[0] as f64 / 255.0) as f32, (color[1] as f64 / 255.0) as f32, (color[2] as f64 / 255.0) as f32, 1.0);
			gl.draw_arrays(glow::TRIANGLES, 0, 6);
			gl.bind_vertex_array(None);
		}
	}
}

/// 콜백이 불릴 때의 상태. (원본 passStates)
#[derive(Clone, Copy, Debug)]
struct PassState {
	is_same_framebuffer: bool,
	viewport: [i32; 4],
	output_viewport: [i32; 4],
	is_depth_test_enabled: bool,
	is_blend_enabled: bool,
}

/// 프레임에 넣는 것. (원본 mode: none 넣지 않음, empty 빈 콜백, rects 깊이 시험 켜고 사각형, rectsOnTop 깊이 시험 끄고, sceneRect 같은 색을 씬에)
#[derive(Clone, Copy, PartialEq, Debug)]
enum FrameMode {
	None,
	Empty,
	Rects,
	RectsOnTop,
	SceneRect,
}

/// 한 프레임의 결과.
struct FrameResult {
	pixels: Vec<u8>,
	pass_count_before_end: usize,
	pass_count_after_end: usize,
}

/// 시험 장면. (낼 프레임버퍼, 상자, 공, 카메라, 사각형 그리개, 콜백 상태, 오류)
struct TestScene {
	framebuffer: GlFramebuffer,
	box_mesh: ToonMesh,
	ball_mesh: ToonMesh,
	camera: Camera3D,
	painter: RectPainter,
	pass_state_list: Rc<RefCell<Vec<PassState>>>,
	error_list: Vec<String>,
}

//==============================================================================
/// 낼 판의 화소 읽기.
//==============================================================================
fn read_pixels(gl: &GlContext, framebuffer: GlFramebuffer) -> Vec<u8> {
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 낼 판을 자홍으로 비우기. (깊이는 그대로, 원본 clearCanvas)
//==============================================================================
fn clear_canvas(gl: &GlContext, framebuffer: GlFramebuffer) {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(1.0, 0.0, 1.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}
}

//==============================================================================
/// 사각형 둘을 그리는 후처리 뒤 콜백. (부를 때의 묶인 프레임버퍼와 뷰포트, 깊이 시험, 섞기를 적는다)
//==============================================================================
fn create_rect_pass(painter: RectPainter, pass_state_list: Rc<RefCell<Vec<PassState>>>, is_depth_tested: bool) -> impl FnOnce(&GlContext, ToonViewOutput) + 'static {
	move |pass_gl: &GlContext, output: ToonViewOutput| {
		let mut viewport = [0i32; 4];
		let pass_state = unsafe {
			pass_gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
			PassState { is_same_framebuffer: pass_gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING) == output.output_framebuffer, viewport, output_viewport: output.output_viewport, is_depth_test_enabled: pass_gl.is_enabled(glow::DEPTH_TEST), is_blend_enabled: pass_gl.is_enabled(glow::BLEND) }
		};
		pass_state_list.borrow_mut().push(pass_state);
		unsafe {
			if is_depth_tested {
				pass_gl.enable(glow::DEPTH_TEST);
				pass_gl.depth_func(glow::LEQUAL);
			}
		}
		painter.draw(pass_gl, BACK_RECT, 0.999, BACK_COLOR);
		painter.draw(pass_gl, FRONT_RECT, -0.5, FRONT_COLOR);
		unsafe {
			pass_gl.disable(glow::DEPTH_TEST);
		}
	}
}

//==============================================================================
/// 한 프레임 찍기. (원본 readFrame, 낼 판을 비우고 상자를 후처리로 그린 뒤 mode 대로 넣고 viewport 에 낸다)
//==============================================================================
fn read_frame(gl: &GlContext, renderer: &mut ToonRenderer, scene: &mut TestScene, post_process: &ToonPostProcess, mode: FrameMode, viewport: [i32; 4]) -> FrameResult {
	clear_canvas(gl, scene.framebuffer);
	renderer.set_hdr_output(post_process.get_use_float_color());
	post_process.begin(gl, [0.05, 0.06, 0.08]);
	renderer.begin_frame_with_camera(gl, &scene.camera);
	renderer.draw_mesh(gl, &scene.box_mesh, &Matrix4::create_rotation_y(0.0), ToonDrawOptions::default());
	renderer.end_frame(gl);
	if mode == FrameMode::SceneRect {
		unsafe {
			gl.disable(glow::DEPTH_TEST);
		}
		scene.painter.draw(gl, FRONT_RECT, -0.5, FRONT_COLOR);
	}
	match mode {
		FrameMode::Empty => {
			post_process.add_after_post_process_pass(|_pass_gl: &GlContext, _output: ToonViewOutput| {
			});
		}
		FrameMode::Rects => {
			post_process.add_after_post_process_pass(create_rect_pass(scene.painter, scene.pass_state_list.clone(), true));
		}
		FrameMode::RectsOnTop => {
			post_process.add_after_post_process_pass(create_rect_pass(scene.painter, scene.pass_state_list.clone(), false));
		}
		FrameMode::None | FrameMode::SceneRect => {
		}
	}
	let pass_count_before_end = post_process.get_after_post_process_pass_count();
	post_process.end(gl, Some(scene.framebuffer), viewport);
	let pass_count_after_end = post_process.get_after_post_process_pass_count();
	let error = unsafe { gl.get_error() };
	if error != 0 {
		scene.error_list.push(format!("{:?} {:?} {}", mode, viewport, error));
	}
	FrameResult { pixels: read_pixels(gl, scene.framebuffer), pass_count_before_end, pass_count_after_end }
}

/// 후처리 설정 하나의 찍은 것. (원본 result.configurations 의 칸)
struct ConfigurationCapture {
	name: &'static str,
	sample_count: i32,
	none: Vec<u8>,
	empty: Vec<u8>,
	rects: Vec<u8>,
	rects_on_top: Vec<u8>,
	none_again: Vec<u8>,
	scene_rect: Vec<u8>,
	pass_counts: [usize; 3],
	scene_size: [i32; 2],
}

/// ToonView3D 의 찍은 것. (원본 captureView 의 결과)
struct ViewCapture {
	name: &'static str,
	width: usize,
	height: usize,
	pixels: Vec<u8>,
	error: u32,
}

/// ToonView3D 그리기 함수가 처음 그릴 때 짓는 것.
struct ViewDrawState {
	mesh: ToonMesh,
	post_process: ToonPostProcess,
	program: ShaderProgram,
	vertex_array: glow::VertexArray,
}

/// ToonView3D 렌더 스케일 장면. (노드 사각형 안에 후처리와 후처리 뒤 사각형을 그린다, 12 프레임째 배율 1, 24 프레임째 배율 0.5 를 찍는다)
struct ViewScene {
	scene_base: SceneBase,
	view_id: Option<NodeId>,
	frame: u32,
	capture_list: Rc<RefCell<Vec<ViewCapture>>>,
}

impl Scene for ViewScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	/// 뷰 노드 짓기. (원본 MainScene.initialize)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_id = node_tree.create_child(root_id, "view");
		let node = &mut node_tree[view_id];
		node.set_pivot(Pivot::TOP_LEFT);
		node.set_local_position(Vector2::create(0.0, 0.0));
		node.set_content_size_xy(400.0, 300.0);
		let view = node.add_component(ToonView3D::new());
		view.set_render_scale(1.0);
		view.get_camera_mut().set_perspective(0.8, 0.1, 50.0);
		view.get_camera_mut().look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#f0c080", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let arrays = builder.read_arrays();
		let mut draw_state: Option<ViewDrawState> = None;
		view.set_draw_callback(Some(Box::new(move |renderer: &mut ToonRenderer, camera: &Camera3D, screen_rect: vanilla::Rect, gl: &GlContext, output: ToonViewOutput| {
			let width = screen_rect.size.x.round() as i32;
			let height = screen_rect.size.y.round() as i32;
			if draw_state.is_none() {
				let mesh = renderer.create_mesh(gl, &arrays).expect("상자 모형");
				let mut post_process = ToonPostProcess::new_with_options(gl, width, height, ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() }).expect("후처리");
				post_process.set_fxaa(true, 0.0);
				let program = ShaderProgram::new(gl, VIEW_RECT_VERTEX_SHADER, VIEW_RECT_FRAGMENT_SHADER).expect("사각형 프로그램");
				let vertex_array = unsafe { gl.create_vertex_array() }.expect("버텍스 어레이");
				draw_state = Some(ViewDrawState { mesh, post_process, program, vertex_array });
			}
			let Some(state) = draw_state.as_mut() else {
				return;
			};
			renderer.set_hdr_output(state.post_process.get_use_float_color());
			renderer.clear_screen_rect();
			state.post_process.resize(gl, width, height).expect("후처리 크기");
			state.post_process.begin(gl, [0.05, 0.06, 0.08]);
			renderer.begin_frame_with_camera(gl, camera);
			renderer.draw_mesh(gl, &state.mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
			renderer.end_frame(gl);
			let program = state.program.get_program();
			let vertex_array = state.vertex_array;
			state.post_process.add_after_post_process_pass(move |pass_gl: &GlContext, _output: ToonViewOutput| {
				unsafe {
					pass_gl.use_program(Some(program));
					pass_gl.bind_vertex_array(Some(vertex_array));
					pass_gl.draw_arrays(glow::TRIANGLES, 0, 6);
					pass_gl.bind_vertex_array(None);
				}
			});
			state.post_process.end(gl, output.output_framebuffer, output.output_viewport);
		})));
		self.view_id = Some(view_id);
	}

	//==============================================================================
	/// 노드를 그리고 12, 24 프레임째 드로잉 버퍼를 읽는다. (12 프레임 뒤 배율 0.5 로 바꾸고, 24 프레임 뒤 끝낸다)
	//==============================================================================
	fn draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw(graphic);
		self.frame += 1;
		if self.frame != 12 && self.frame != 24 {
			return;
		}
		graphic.flush_batch();
		let width = graphic.get_drawing_buffer_width() as usize;
		let height = graphic.get_drawing_buffer_height() as usize;
		let gl = graphic.get_gl();
		let mut pixels = vec![0u8; width * height * 4];
		let error = unsafe {
			gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
			gl.get_error()
		};
		let name = if self.frame == 12 {
			"full"
		}
		else {
			"half"
		};
		self.capture_list.borrow_mut().push(ViewCapture { name, width, height, pixels, error });
		if self.frame == 12 {
			if let Some(view_id) = self.view_id {
				if let Some(view) = self.scene_base.get_node_tree_mut()[view_id].get_component_mut::<ToonView3D>() {
					view.set_render_scale(0.5);
				}
			}
		}
		else {
			Engine::get_engine().unwrap().exit_application();
		}
	}
}

/// 후처리 쪽 찍은 것. (원본 captures)
struct PostProcessCaptures {
	capture_list: Vec<ConfigurationCapture>,
	pass_state_list: Vec<PassState>,
	viewport_pixels: Vec<u8>,
	box_only: (Vec<u8>, usize, bool),
	ball_front: (Vec<u8>, usize, bool),
	ball_behind: (Vec<u8>, usize, bool),
	ball_behind_on_top: (Vec<u8>, usize, bool),
	reference_front: Vec<u8>,
	reference_behind: Vec<u8>,
	plain_normal: Vec<u8>,
	plain_after: Vec<u8>,
	error: u32,
	error_list: Vec<String>,
}

//==============================================================================
/// 후처리와 그리기 줄 찍기. (원본 첫 페이지의 page.evaluate, Engine::new 의 GL 컨텍스트에서 낼 판 하나에)
//==============================================================================
fn capture_post_process(gl: &GlContext) -> PostProcessCaptures {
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
	let mut box_builder = MeshBuilder::new();
	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#f0c080", ToonPartOptions { has_outline: false, glow: 1.5, ..ToonPartOptions::default() });
	let box_mesh = renderer.create_mesh(gl, &box_builder.read_arrays()).expect("상자 모형");
	let mut ball_builder = MeshBuilder::new();
	ball_builder.add_part(&create_sphere_geometry(0.18, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#40d0ff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let ball_mesh = renderer.create_mesh(gl, &ball_builder.read_arrays()).expect("공 모형");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.8, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let rect_program = ShaderProgram::new(gl, RECT_VERTEX_SHADER, RECT_FRAGMENT_SHADER).expect("사각형 프로그램");
	let painter = RectPainter { program: rect_program.get_program(), vertex_array: unsafe { gl.create_vertex_array() }.expect("버텍스 어레이") };
	let mut scene = TestScene { framebuffer, box_mesh, ball_mesh, camera, painter, pass_state_list: Rc::new(RefCell::new(Vec::new())), error_list: Vec::new() };
	let full = [0, 0, WIDTH as i32, HEIGHT as i32];

	// 후처리 설정 다섯. (원본 configurationList)
	let configuration_list = [
		("renderbuffer", ToonPostProcessOptions { sample_count: 0, ..ToonPostProcessOptions::default() }, false, 1.0),
		("multisample", ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() }, false, 1.0),
		("depthTextureFxaa", ToonPostProcessOptions { sample_count: 4, use_depth_texture: true, depth_bits: 24, ..ToonPostProcessOptions::default() }, true, 1.0),
		("halfScale", ToonPostProcessOptions { sample_count: 0, ..ToonPostProcessOptions::default() }, false, 0.5),
		("halfScaleFxaaMultisample", ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() }, true, 0.5),
	];
	let mut capture_list: Vec<ConfigurationCapture> = Vec::new();
	for (name, options, is_fxaa_enabled, resolution_scale) in configuration_list.iter() {
		scene.error_list.push(format!("configuration {}", name));
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, *options).expect("후처리");
		post_process.set_exposure(1.6);
		post_process.set_bloom(true, 0.6, 0.9, 1.6);
		post_process.set_resolution_scale(gl, *resolution_scale).expect("해상도 배율");
		post_process.set_fxaa(*is_fxaa_enabled, 0.0);
		let none = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::None, full);
		let empty = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::Empty, full);
		let rects = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::Rects, full);
		let rects_on_top = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::RectsOnTop, full);
		let none_again = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::None, full);
		let scene_rect = read_frame(gl, &mut renderer, &mut scene, &post_process, FrameMode::SceneRect, full);
		let scene_render_target = post_process.get_scene_render_target();
		capture_list.push(ConfigurationCapture {
			name,
			sample_count: post_process.get_sample_count(),
			pass_counts: [rects.pass_count_before_end, rects.pass_count_after_end, none.pass_count_before_end],
			scene_size: [scene_render_target.get_width(), scene_render_target.get_height()],
			none: none.pixels,
			empty: empty.pixels,
			rects: rects.pixels,
			rects_on_top: rects_on_top.pixels,
			none_again: none_again.pixels,
			scene_rect: scene_rect.pixels,
		});
		// 지우는 패스의 프로그램이 묶인 채면 렌더러가 다음 프레임에 지운 프로그램을 되돌려 묶는다. (시험이 같은 컨텍스트에서 후처리를 바꿔 쓰므로 풀고 지운다)
		unsafe {
			gl.use_program(None);
		}
		post_process.destroy(gl);
	}
	let pass_state_list: Vec<PassState> = scene.pass_state_list.borrow().clone();

	// 출력 사각형. (160 x 100 을 [80, 50] 에)
	let mut small_post_process = ToonPostProcess::new_with_options(gl, 160, 100, ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() }).expect("작은 후처리");
	small_post_process.set_exposure(1.6);
	small_post_process.set_fxaa(true, 0.0);
	let viewport_pixels = read_frame(gl, &mut renderer, &mut scene, &small_post_process, FrameMode::Rects, [80, 50, 160, 100]).pixels;
	unsafe {
		gl.use_program(None);
	}
	small_post_process.destroy(gl);

	// 그리기 줄. (상자는 장면, 공은 후처리 뒤 자리)
	let mut queue_post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, ToonPostProcessOptions { sample_count: 0, ..ToonPostProcessOptions::default() }).expect("그리기 줄 후처리");
	queue_post_process.set_exposure(1.6);
	queue_post_process.set_bloom(true, 0.6, 0.9, 1.6);
	let ball_front_matrix = Matrix4::create_translation(0.25, 0.15, 0.7);
	let ball_behind_matrix = Matrix4::create_translation(0.0, 0.0, -0.9);
	let after_options = ToonDrawOptions { is_drawn_after_post_process: true, ..ToonDrawOptions::default() };
	let mut read_queue_frame = |ball: Option<(&Matrix4, ToonDrawOptions)>, is_depth_cleared: bool| -> (Vec<u8>, usize, bool) {
		clear_canvas(gl, scene.framebuffer);
		renderer.set_hdr_output(true);
		queue_post_process.begin(gl, [0.05, 0.06, 0.08]);
		let after_pass_count = {
			let mut queue = ToonDrawQueue::new();
			queue.set_post_process(Some(&mut queue_post_process));
			queue.add_mesh(&scene.box_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
			if let Some((ball_matrix, ball_options)) = ball {
				queue.add_mesh(&scene.ball_mesh, ball_matrix, ball_options);
			}
			if is_depth_cleared {
				queue.add_pass(ToonDrawStage::AfterPostProcess, |pass_gl: &GlContext, _pass_renderer: &mut ToonRenderer| {
					unsafe {
						pass_gl.clear(glow::DEPTH_BUFFER_BIT);
					}
				});
			}
			queue.draw(gl, &mut renderer, &scene.camera);
			let after_pass_count = queue.get_post_process().map_or(usize::MAX, |post_process| post_process.get_after_post_process_pass_count());
			queue.end_post_process(gl, &mut renderer, Some(scene.framebuffer), full);
			after_pass_count
		};
		(read_pixels(gl, scene.framebuffer), after_pass_count, renderer.is_hdr_output())
	};
	let box_only = read_queue_frame(None, false);
	let ball_front = read_queue_frame(Some((&ball_front_matrix, after_options)), false);
	let ball_behind = read_queue_frame(Some((&ball_behind_matrix, after_options)), false);
	let ball_behind_on_top = read_queue_frame(Some((&ball_behind_matrix, after_options)), true);
	let read_reference = |renderer: &mut ToonRenderer, scene: &TestScene, ball_matrix: &Matrix4| -> Vec<u8> {
		clear_canvas(gl, scene.framebuffer);
		renderer.set_hdr_output(false);
		unsafe {
			gl.clear(glow::DEPTH_BUFFER_BIT);
		}
		renderer.begin_frame_with_camera(gl, &scene.camera);
		renderer.draw_mesh(gl, &scene.ball_mesh, ball_matrix, ToonDrawOptions::default());
		renderer.end_frame(gl);
		renderer.set_hdr_output(true);
		read_pixels(gl, scene.framebuffer)
	};
	let reference_front = read_reference(&mut renderer, &scene, &ball_front_matrix);
	let reference_behind = read_reference(&mut renderer, &scene, &ball_behind_matrix);
	// 후처리를 맡기지 않은 줄은 같은 프레임 끝에 그린다. (보낸 것과 보내지 않은 것이 같은 화면)
	let read_plain_frame = |renderer: &mut ToonRenderer, scene: &TestScene, ball_options: ToonDrawOptions| -> Vec<u8> {
		clear_canvas(gl, scene.framebuffer);
		renderer.set_hdr_output(false);
		unsafe {
			gl.clear(glow::DEPTH_BUFFER_BIT);
		}
		let mut plain_queue = ToonDrawQueue::new();
		plain_queue.add_mesh(&scene.box_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		plain_queue.add_mesh(&scene.ball_mesh, &ball_front_matrix, ball_options);
		plain_queue.draw(gl, renderer, &scene.camera);
		renderer.set_hdr_output(true);
		read_pixels(gl, scene.framebuffer)
	};
	let plain_normal = read_plain_frame(&mut renderer, &scene, ToonDrawOptions::default());
	let plain_after = read_plain_frame(&mut renderer, &scene, after_options);
	unsafe {
		gl.use_program(None);
	}
	queue_post_process.destroy(gl);
	let error = unsafe { gl.get_error() };
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
	PostProcessCaptures { capture_list, pass_state_list, viewport_pixels, box_only, ball_front, ball_behind, ball_behind_on_top, reference_front, reference_behind, plain_normal, plain_after, error, error_list: scene.error_list }
}

fn main() {
	// 숨긴 창으로 돌린다. (찍기 모드, 저장할 프레임은 닿지 않는 번호, ToonView3D 는 Engine::run 으로 찍는다)
	std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("toonafterpostprocess_{frame}.png"));
	std::env::set_var("VANILLA_CAPTURE_FRAMES", "100000000");
	let mut check_count = 0u32;
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.reference_resolution_size = Vector2::create(400.0, 300.0);
	engine_configuration.default_font_url = String::new();
	engine_configuration.use_dev_tools = false;
	engine_configuration.antialias = false;
	let engine = Engine::new(engine_configuration);
	// 그래픽 빌림은 Engine::run 앞에 놓는다.
	let captures = {
		let graphic = engine.get_graphic();
		check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
		capture_post_process(graphic.unwrap().get_gl())
	};
	let PostProcessCaptures { capture_list, pass_state_list, viewport_pixels, box_only, ball_front, ball_behind, ball_behind_on_top, reference_front, reference_behind, plain_normal, plain_after, error, error_list } = captures;

	// ToonView3D 렌더 스케일. (엔진을 돌려 노드 사각형 안에 후처리와 후처리 뒤 사각형을 그린다)
	let view_capture_list = Rc::new(RefCell::new(Vec::new()));
	engine.run(Box::new(ViewScene { scene_base: SceneBase::new(), view_id: None, frame: 0, capture_list: view_capture_list.clone() })).expect("엔진 실행");

	check(&mut check_count, error == 0 && error_list.iter().all(|line| line.starts_with("configuration ")), &format!("GL 오류 없음 ({}, {})", error, error_list.join(" / ")));
	let full_viewport = [0.0, 0.0, WIDTH as f64, HEIGHT as f64];
	let back_outside_box = [-0.6, 0.0];
	let box_center = [0.0, 0.0];
	let front_center = [0.7, 0.7];
	for capture in capture_list.iter() {
		let name = capture.name;
		let is_full_scale = !name.starts_with("halfScale");
		println!("  {}: 표본 {}, 씬 판 {}x{}", name, capture.sample_count, capture.scene_size[0], capture.scene_size[1]);
		check(&mut check_count, capture.pass_counts[0] == 1 && capture.pass_counts[1] == 0 && capture.pass_counts[2] == 0, &format!("{}: end 가 넣은 콜백을 부르고 비움 ({:?})", name, capture.pass_counts));
		check(&mut check_count, count_different(&capture.none, &capture.none_again) == 0, &format!("{}: 넣은 프레임 뒤 넣지 않은 프레임은 처음과 같음", name));
		if is_full_scale {
			let different_count = count_different(&capture.none, &capture.empty);
			check(&mut check_count, different_count == 0, &format!("{}: 배율 1 에서 빈 콜백을 넣어도 화소가 같음 ({})", name, different_count));
		}
		let back_pixel = read_ndc_pixel(&capture.rects, back_outside_box[0], back_outside_box[1], full_viewport);
		check(&mut check_count, back_pixel == BACK_COLOR, &format!("{}: 바탕 위 뒤 사각형은 톤매핑 없는 색 {:?}", name, back_pixel));
		let front_pixel = read_ndc_pixel(&capture.rects, front_center[0], front_center[1], full_viewport);
		check(&mut check_count, front_pixel == FRONT_COLOR, &format!("{}: 앞 사각형은 톤매핑 없는 색 {:?}", name, front_pixel));
		check(&mut check_count, read_ndc_pixel(&capture.rects, box_center[0], box_center[1], full_viewport) == read_ndc_pixel(&capture.none, box_center[0], box_center[1], full_viewport), &format!("{}: 깊이 시험을 켜면 뒤 사각형은 상자에 가림", name));
		check(&mut check_count, read_ndc_pixel(&capture.rects_on_top, box_center[0], box_center[1], full_viewport) == BACK_COLOR, &format!("{}: 깊이 시험을 끄면 상자 위에도 보임", name));
		let scene_rect_pixel = read_ndc_pixel(&capture.scene_rect, front_center[0], front_center[1], full_viewport);
		check(&mut check_count, scene_rect_pixel != FRONT_COLOR, &format!("{}: 같은 색을 씬에 그리면 톤매핑으로 바이트가 다름 {:?}", name, scene_rect_pixel));
		if is_full_scale && name != "depthTextureFxaa" {
			// FXAA 없이 배율 1 이면 사각형 밖 화소는 넣지 않은 프레임과 같다.
			let mut outside_changed = 0;
			for pixel_y in 0..HEIGHT {
				for pixel_x in 0..WIDTH {
					if is_near_rect(pixel_x, pixel_y, [-0.8, -0.1, 0.8, 0.1]) || is_near_rect(pixel_x, pixel_y, [0.5, 0.5, 0.9, 0.9]) {
						continue;
					}
					let index = (pixel_y * WIDTH + pixel_x) * 4;
					if capture.none[index..index + 3] != capture.rects[index..index + 3] {
						outside_changed += 1;
					}
				}
			}
			check(&mut check_count, outside_changed == 0, &format!("{}: 사각형 밖은 그대로 ({})", name, outside_changed));
		}
	}
	let find_capture = |name: &str| capture_list.iter().find(|capture| capture.name == name).unwrap();
	check(&mut check_count, find_capture("multisample").sample_count >= 2 && find_capture("depthTextureFxaa").sample_count >= 2, "멀티샘플 판으로 지음");
	check(&mut check_count, find_capture("halfScale").scene_size == [160, 100], "배율 0.5 의 씬 판 160x100");
	let first_pass_state = pass_state_list[0];
	check(&mut check_count, first_pass_state.is_same_framebuffer && first_pass_state.viewport == [0, 0, 320, 200] && first_pass_state.output_viewport == [0, 0, 320, 200], &format!("콜백에 묶인 프레임버퍼와 뷰포트가 output 과 같음 ({:?})", first_pass_state));
	check(&mut check_count, !first_pass_state.is_depth_test_enabled && !first_pass_state.is_blend_enabled, "깊이 시험과 섞기는 꺼진 채로 부름");
	let half_pass_state = pass_state_list.iter().find(|pass_state| pass_state.viewport[2] == 160 && pass_state.viewport[3] == 100);
	check(&mut check_count, half_pass_state.is_some_and(|pass_state| pass_state.output_viewport == [0, 0, 160, 100]), "배율 0.5 의 콜백 뷰포트는 씬 판 크기");

	// 출력 사각형.
	let mut outside_touched = 0;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let is_magenta = viewport_pixels[index] == 255 && viewport_pixels[index + 1] == 0 && viewport_pixels[index + 2] == 255;
			let is_inside = (80..240).contains(&pixel_x) && (50..150).contains(&pixel_y);
			if !is_inside && !is_magenta {
				outside_touched += 1;
			}
		}
	}
	check(&mut check_count, outside_touched == 0, &format!("출력 사각형 밖은 그대로 ({})", outside_touched));
	check(&mut check_count, read_ndc_pixel(&viewport_pixels, front_center[0], front_center[1], [80.0, 50.0, 160.0, 100.0]) == FRONT_COLOR, "출력 사각형 안의 앞 사각형 색");

	// 그리기 줄.
	let after_pass_counts = [box_only.1, ball_front.1, ball_behind_on_top.1];
	check(&mut check_count, after_pass_counts == [0, 1, 1], &format!("보낸 것이나 단계 콜백이 있을 때만 후처리에 넣음 ({:?})", after_pass_counts));
	check(&mut check_count, ball_front.2, "후처리 뒤 그리기 뒤 렌더러 HDR 출력을 되돌림");
	let reference_background = [255u8, 0, 255];
	let mut ball_pixel_count = 0;
	let mut ball_mismatch = 0;
	let mut scene_changed = 0;
	for index in (0..reference_front.len()).step_by(4) {
		let is_ball = reference_front[index..index + 3] != reference_background;
		if is_ball {
			ball_pixel_count += 1;
			if ball_front.0[index..index + 3] != reference_front[index..index + 3] {
				ball_mismatch += 1;
			}
		}
		else if ball_front.0[index..index + 3] != box_only.0[index..index + 3] {
			scene_changed += 1;
		}
	}
	println!("  그리기 줄: 공 화소 {}, 다른 화소 {}, 공 밖에서 바뀐 화소 {}", ball_pixel_count, ball_mismatch, scene_changed);
	check(&mut check_count, ball_pixel_count > 300, &format!("공을 그림 ({})", ball_pixel_count));
	check(&mut check_count, ball_mismatch == 0, &format!("보낸 공은 후처리 없이 화면 색으로 그린 것과 화소가 같음 ({})", ball_mismatch));
	check(&mut check_count, scene_changed == 0, &format!("보낸 공은 장면에서 빠짐 (블룸, 깊이에 닿지 않아 공 밖은 그대로, {})", scene_changed));
	check(&mut check_count, count_different(&ball_behind.0, &box_only.0) == 0, "상자 뒤의 보낸 공은 씬 깊이에 가림");
	let mut behind_ball_pixel_count = 0;
	let mut behind_mismatch = 0;
	for index in (0..reference_behind.len()).step_by(4) {
		let is_ball = reference_behind[index..index + 3] != reference_background;
		if is_ball {
			behind_ball_pixel_count += 1;
			if ball_behind_on_top.0[index..index + 3] != reference_behind[index..index + 3] {
				behind_mismatch += 1;
			}
		}
	}
	check(&mut check_count, behind_ball_pixel_count > 100 && behind_mismatch == 0, &format!("단계 AfterPostProcess 에서 깊이를 비우면 상자 뒤의 공도 위에 보임 ({}, {})", behind_ball_pixel_count, behind_mismatch));
	check(&mut check_count, count_different(&plain_normal, &plain_after) == 0, "후처리를 맡기지 않으면 같은 프레임 끝에 그려 화면이 같음");

	// ToonView3D 렌더 스케일.
	let view_capture_list = view_capture_list.borrow();
	assert_eq!(view_capture_list.len(), 2, "시험 실패: ToonView3D 를 두 번 찍지 못함");
	for capture in view_capture_list.iter() {
		let name = capture.name;
		check(&mut check_count, capture.error == 0, &format!("ToonView3D {}: GL 오류 없음 ({})", name, capture.error));
		let view_width = capture.width;
		let view_height = capture.height;
		// 뷰가 그린 자리. (캔버스는 레터박스로 남는 곳이 검다, 검지 않은 화소를 감싸는 사각형)
		let mut view_left = view_width as i64;
		let mut view_right = -1i64;
		let mut view_bottom = view_height as i64;
		let mut view_top = -1i64;
		for pixel_y in 0..view_height {
			for pixel_x in 0..view_width {
				let index = (pixel_y * view_width + pixel_x) * 4;
				if capture.pixels[index] != 0 || capture.pixels[index + 1] != 0 || capture.pixels[index + 2] != 0 {
					view_left = view_left.min(pixel_x as i64);
					view_right = view_right.max(pixel_x as i64);
					view_bottom = view_bottom.min(pixel_y as i64);
					view_top = view_top.max(pixel_y as i64);
				}
			}
		}
		let read_view_pixel = |ndc_x: f64, ndc_y: f64| -> [u8; 3] {
			let pixel_x = (view_left as f64 + (ndc_x * 0.5 + 0.5) * (view_right + 1 - view_left) as f64).floor() as usize;
			let pixel_y = (view_bottom as f64 + (ndc_y * 0.5 + 0.5) * (view_top + 1 - view_bottom) as f64).floor() as usize;
			let index = (pixel_y * view_width + pixel_x) * 4;
			[capture.pixels[index], capture.pixels[index + 1], capture.pixels[index + 2]]
		};
		check(&mut check_count, view_right - view_left > 100 && view_top - view_bottom > 50, &format!("ToonView3D {}: 뷰 자리 {}, {} ~ {}, {}", name, view_left, view_bottom, view_right, view_top));
		let box_pixel = read_view_pixel(0.0, 0.0);
		let background_pixel = read_view_pixel(-0.8, -0.8);
		let front_pixel = read_view_pixel(0.7, 0.7);
		println!("  ToonView3D {}: 드로잉 버퍼 {}x{}, 앞 사각형 {:?}, 상자 {:?}, 바탕 {:?}", name, view_width, view_height, front_pixel, box_pixel, background_pixel);
		check(&mut check_count, front_pixel == FRONT_COLOR, &format!("ToonView3D {}: 후처리 뒤 사각형은 톤매핑 없는 색", name));
		check(&mut check_count, box_pixel != background_pixel, &format!("ToonView3D {}: 상자를 그림", name));
	}
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		let multisample_capture = find_capture("multisample");
		for (name, pixels) in [("none", &multisample_capture.none), ("rects", &multisample_capture.rects), ("rectsOnTop", &multisample_capture.rects_on_top), ("queue", &ball_front.0)] {
			std::fs::write(format!("{}_{}.rgba", dump_path, name), pixels).expect("찍은 그림 쓰기");
		}
	}
	println!("툰 후처리 뒤 그리기 찍기 시험 통과 ({} 검사)", check_count);
}
