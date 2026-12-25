//==============================================================================
//! 후처리의 깊이 림(PostProcessStack::set_depth_rim) 시험. (원본 tests/graphics3d/depthrimchrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 128 x 128 판에 검은 물체를 LDR 길로 그리고, 테를 빨강으로 두어 폭과 세기를 화소로 잰다.
//! - 끔: 기본 설정, 켰다 끔, 폭 0, 세기 0 이 바이트까지 같다.
//! - 폭: 크기와 거리가 다른 공 셋의 왼쪽, 오른쪽, 위, 아래에서 준 픽셀과 1 안이다. 직교 투영과 해상도 배율 0.5, 화면 사각형 안에서도 같다.
//! - 이음매: 비스듬한 벽에서 0.06 뜬 판(문턱 0.1 밑)의 끝에는 테가 없고 0.3 뜨면 있다. 비스듬히 보는 먼 바닥에는 지평선 말고 테가 없다.
//! - 빛 쪽: 해 쪽 몫 1 이면 해 쪽 반만, 준 빛 방향이 없으면 렌더러의 해를 쓴다.
//! - 그리기마다의 세기: 꼴 depth_rim_strength 0 과 0.5, 인스턴스마다의 번호, LOD 교차 페이드로 혼자 사라지는 것과 짝이 있는 것. 그린 뒤 선 번호의 세기가 처음으로 돌아온다.
//! - 가림: 선의 판에 없는 앞의 불투명한 것과 후처리 뒤 그리기는 테를 가리고, 반 비치는 것은 반만 비친다. 화면 바깥선의 선 위에는 테가 없다.
//! - 알파 출력: 알파는 끈 것과 같고 빈 곳에는 색이 없다. 카메라 상대 렌더링은 같은 그림이다. 그리기 줄 없이 부른 것도 같은 그림이다.
//! - 노멀과 깊이의 판이 없으면 그리지 않고 한 번만 알린다. 품질 항목 DepthRim 이 거짓이면 그리지 않는다. GL 오류가 없다.
//! - 두 엔진이 같은 값을 내는지는 빛을 받는 장면(HDR, ACES)의 정한 자리 색을 표(PROBE_TABLE)와 견준다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::{create_box_geometry, create_sphere_geometry, Camera3D, DepthRimSettings, DrawQueue3D, DrawStage3D, MeshBuilder, OutlineWidthUnit, PostProcessStack, PostProcessStackOptions, ScreenOutline, ToonBlendMode, ToonDrawOptions, ToonGeometry, ToonInstance, ToonMesh, ToonPartOptions, ToonRenderer, Vector3};
use std::rc::Rc;

/// 판 한 변. (픽셀)
const SIZE: usize = 128;
/// 정한 자리. (공의 오른쪽 테, 공의 왼쪽 테, 공 가운데, 상자의 위 테, 바닥, 아래 줄부터)
const PROBE_POSITION_LIST: [(usize, usize); 5] = [(72, 66), (26, 66), (52, 66), (94, 75), (64, 12)];
/// 정한 자리의 색. (꼴마다, 원본 시험의 PROBE_TABLE 과 같은 표)
const PROBE_TABLE: [(&str, [[u8; 4]; 5]); 2] = [
	("둘레", [[241, 229, 209, 255], [241, 229, 209, 255], [228, 207, 183, 255], [209, 212, 221, 255], [138, 183, 214, 255]]),
	("빛 쪽", [[237, 238, 241, 255], [231, 218, 211, 255], [228, 207, 183, 255], [195, 225, 238, 255], [138, 183, 214, 255]]),
];
/// 빨간 테. (폭 2, 문턱 0.1, 세기 1, 둘레 모두)
const RIM: DepthRimSettings = DepthRimSettings { is_enabled: true, width: 2.0, threshold: 0.1, color: [1.0, 0.0, 0.0], strength: 1.0, light_direction_amount: 0.0, light_direction: None };

//==============================================================================
/// 창 없는 컨텍스트. (전역 GL 상태 셈에 붙인다)
//==============================================================================
fn create_context() -> Rc<glow::Context> {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	glow_context
}

//==============================================================================
/// 그리는 데 쓰는 것 묶음. (검은 공과 상자, 화면을 채우는 카메라, 출력 판)
//==============================================================================
struct RimScene {
	renderer: ToonRenderer,
	ball: ToonMesh,
	wall: ToonMesh,
	camera: Camera3D,
	output: RenderTarget,
}

//==============================================================================
/// 자리와 크기.
//==============================================================================
fn read_placement(x: f64, y: f64, z: f64, scale: [f64; 3]) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, y, z);
	matrix.multiply(&Matrix4::create_scale(scale[0], scale[1], scale[2]));
	matrix
}

//==============================================================================
/// 고른 크기로 놓은 공 하나의 담을 것.
//==============================================================================
fn read_ball_placement(x: f64, y: f64, z: f64, radius: f64) -> Matrix4 {
	read_placement(x, y, z, [radius; 3])
}

//==============================================================================
/// 한 색 모형.
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, color: &str) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 원근 카메라.
//==============================================================================
fn create_camera(eye: [f64; 3], target: [f64; 3]) -> Camera3D {
	let mut camera = Camera3D::new();
	camera.set_perspective(0.8, 0.1, 100.0);
	camera.set_aspect_ratio(1.0);
	camera.look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(target[0], target[1], target[2]), Vector3::create(0.0, 1.0, 0.0));
	camera
}

//==============================================================================
/// 블룸을 끈 후처리.
//==============================================================================
fn create_post_process(gl: &GlContext, sample_count: i32, use_float_color: bool) -> PostProcessStack {
	let mut post_process = PostProcessStack::new_with_options(gl, SIZE as i32, SIZE as i32, PostProcessStackOptions { sample_count, use_float_color, depth_bits: 24, ..PostProcessStackOptions::default() }).expect("후처리");
	post_process.set_bloom(false, 0.0, 1.0, 2.0);
	post_process
}

impl RimScene {
	//==============================================================================
	/// 렌더러, 모형, 출력 판 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> RimScene {
		let renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let ball = create_mesh(gl, &renderer, &create_sphere_geometry(1.0, 96, 64, std::f64::consts::PI), "#000000");
		let wall = create_mesh(gl, &renderer, &create_box_geometry(1.0, 1.0, 1.0), "#000000");
		let output = RenderTarget::new(gl, SIZE as i32, SIZE as i32, false, None).expect("출력 판");
		RimScene { renderer, ball, wall, camera: create_camera([0.0; 3], [0.0, 0.0, -1.0]), output }
	}

	//==============================================================================
	/// 출력 판의 화소. (아래 줄부터 RGBA)
	//==============================================================================
	fn read_output_pixels(&self, gl: &GlContext) -> Vec<u8> {
		self.output.bind(gl);
		let mut pixels = vec![0u8; SIZE * SIZE * 4];
		unsafe {
			gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}
}

//==============================================================================
/// 그리기 줄에 담아 그려 출력 판의 화소를 읽는다. (담는 것은 fill, 카메라와 바탕색과 화면 바깥선을 준다)
//==============================================================================
fn draw_frame<'a>(gl: &GlContext, renderer: &mut ToonRenderer, output: &RenderTarget, post_process: &'a mut PostProcessStack, screen_outline: Option<&'a mut ScreenOutline>, camera: &Camera3D, background: [f64; 3], fill: impl FnOnce(&mut DrawQueue3D<'a>)) {
	output.bind(gl);
	unsafe {
		gl.clear_color(0.0, 0.0, 0.0, 0.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}
	renderer.set_hdr_output(post_process.get_use_float_color());
	post_process.begin(gl, background);
	let mut queue = DrawQueue3D::new();
	queue.set_post_process(Some(post_process));
	queue.set_screen_outline(screen_outline);
	fill(&mut queue);
	queue.draw(gl, renderer, camera);
	queue.end_post_process(gl, renderer, output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
}

//==============================================================================
/// 공 하나를 그린 화소.
//==============================================================================
fn draw_ball(gl: &GlContext, scene: &mut RimScene, post_process: &mut PostProcessStack, matrix: &Matrix4, options: ToonDrawOptions) -> Vec<u8> {
	let camera = scene.camera.clone();
	draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| queue.add_mesh(&scene.ball, matrix, options));
	scene.read_output_pixels(gl)
}

//==============================================================================
/// 가운데 공. (반지름 0.8, 거리 5)
//==============================================================================
fn draw_middle_ball(gl: &GlContext, scene: &mut RimScene, post_process: &mut PostProcessStack) -> Vec<u8> {
	draw_ball(gl, scene, post_process, &read_ball_placement(0.0, 0.0, -5.0, 0.8), ToonDrawOptions::default())
}

//==============================================================================
/// 한 줄에서 이어진 테 화소의 길이 목록. (빨강이 반을 넘는 화소, is_column 이면 세로 줄)
//==============================================================================
fn read_runs(pixels: &[u8], line: usize, is_column: bool) -> Vec<usize> {
	let mut run_list = Vec::new();
	let mut length = 0;
	for index in 0..=SIZE {
		let is_rim = index < SIZE && pixels[(if is_column { index * SIZE + line } else { line * SIZE + index }) * 4] > 127;
		if is_rim {
			length += 1;
		}
		else if length > 0 {
			run_list.push(length);
			length = 0;
		}
	}
	run_list
}

//==============================================================================
/// 사각형 안에서 빨강이 남은 화소 수. (왼쪽, 아래, 오른쪽, 위)
//==============================================================================
fn read_red_count_in(pixels: &[u8], left: usize, bottom: usize, right: usize, top: usize) -> usize {
	(bottom..top).map(|y| (left..right).filter(|x| pixels[(y * SIZE + x) * 4] > 0).count()).sum()
}

//==============================================================================
/// 빨강이 남은 화소 수.
//==============================================================================
fn read_red_count(pixels: &[u8]) -> usize {
	read_red_count_in(pixels, 0, 0, SIZE, SIZE)
}

//==============================================================================
/// 가장 큰 빨강.
//==============================================================================
fn read_maximum_red(pixels: &[u8]) -> u8 {
	pixels.chunks(4).map(|pixel| pixel[0]).max().unwrap_or(0)
}

//==============================================================================
/// 테 둘의 폭이 준 폭과 1 안인지.
//==============================================================================
fn is_width_near(run_list: &[usize], width: usize) -> bool {
	run_list.len() == 2 && run_list.iter().all(|length| length.abs_diff(width) <= 1)
}

//==============================================================================
/// GL 오류가 없는지.
//==============================================================================
fn assert_no_gl_error(gl: &GlContext) {
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}

//==============================================================================
/// 끈 것은 바이트까지 같고 값을 다듬는다.
//==============================================================================
#[test]
fn off_settings_keep_pixels() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	assert_eq!((post_process.get_depth_rim(), post_process.is_depth_rim_enabled()), (DepthRimSettings::default(), false), "처음 값");
	let off_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
	assert_eq!(read_red_count(&off_pixels), 0, "끄면 테가 없음");
	post_process.set_depth_rim(&RIM);
	assert!(post_process.is_depth_rim_enabled(), "켜면 켜짐");
	assert!(read_red_count(&draw_middle_ball(gl, &mut scene, &mut post_process)) > 100, "켜면 테가 있음");
	for (name, settings) in [("기본", DepthRimSettings::default()), ("켰다 끔", DepthRimSettings { is_enabled: false, ..RIM }), ("폭 0", DepthRimSettings { width: 0.0, ..RIM }), ("세기 0", DepthRimSettings { strength: 0.0, ..RIM })] {
		post_process.set_depth_rim(&settings);
		assert!(!post_process.is_depth_rim_enabled() && draw_middle_ball(gl, &mut scene, &mut post_process) == off_pixels, "끔 ({}) 이 바이트까지 같음", name);
	}
	post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, width: -3.0, threshold: -1.0, strength: -2.0, light_direction_amount: 7.0, ..DepthRimSettings::default() });
	let clamped = post_process.get_depth_rim();
	assert_eq!((clamped.width, clamped.threshold, clamped.strength, clamped.light_direction_amount), (0.0, 0.0001, 0.0, 1.0), "값 다듬기");
	post_process.set_depth_rim(&DepthRimSettings { width: f64::NAN, threshold: f64::INFINITY, ..RIM });
	assert_eq!(post_process.get_depth_rim(), RIM, "수가 아닌 칸은 기본값");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 테의 폭이 준 픽셀과 맞고 물체의 크기, 거리, 투영, 화면 사각형, 해상도 배율에 바뀌지 않는다.
//==============================================================================
#[test]
fn rim_width_is_constant_on_screen() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	for (name, matrix) in [("작은 공", read_ball_placement(0.0, 0.0, -3.0, 0.3)), ("먼 공", read_ball_placement(0.0, 0.0, -9.0, 1.0)), ("큰 공", read_ball_placement(0.0, 0.0, -7.0, 2.0))] {
		for width in [1usize, 2, 4, 8] {
			post_process.set_depth_rim(&DepthRimSettings { width: width as f64, ..RIM });
			let pixels = draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions::default());
			let (row_runs, column_runs) = (read_runs(&pixels, SIZE / 2, false), read_runs(&pixels, SIZE / 2, true));
			println!("{} 폭 {}: 가로 {:?}, 세로 {:?}", name, width, row_runs, column_runs);
			assert!(is_width_near(&row_runs, width) && is_width_near(&column_runs, width), "{} 폭 {} (가로 {:?}, 세로 {:?})", name, width, row_runs, column_runs);
		}
	}
	post_process.set_depth_rim(&DepthRimSettings { width: 3.0, ..RIM });
	let mut orthographic_camera = Camera3D::new();
	orthographic_camera.set_orthographic(4.0, 0.1, 50.0);
	orthographic_camera.set_aspect_ratio(1.0);
	orthographic_camera.look_at(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), Vector3::create(0.0, 1.0, 0.0));
	let perspective_camera = std::mem::replace(&mut scene.camera, orthographic_camera);
	let orthographic_runs = read_runs(&draw_ball(gl, &mut scene, &mut post_process, &read_ball_placement(0.0, 0.0, -9.0, 1.0), ToonDrawOptions::default()), SIZE / 2, false);
	scene.camera = perspective_camera;
	assert!(is_width_near(&orthographic_runs, 3), "직교 투영의 폭 3 ({:?})", orthographic_runs);
	scene.renderer.set_screen_rect(32.0, 16.0, 64.0, 64.0);
	let rect_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
	scene.renderer.clear_screen_rect();
	let rect_runs = read_runs(&rect_pixels, SIZE - 16 - 32, false);
	assert!(is_width_near(&rect_runs, 3), "화면 사각형 안의 폭 3 ({:?})", rect_runs);
	assert_eq!(read_red_count(&rect_pixels), read_red_count_in(&rect_pixels, 32, SIZE - 80, 96, SIZE - 16), "화면 사각형 밖에는 테가 없음");
	post_process.set_resolution_scale(gl, 0.5).expect("해상도 배율");
	post_process.set_depth_rim(&DepthRimSettings { width: 4.0, ..RIM });
	let scaled_runs = read_runs(&draw_middle_ball(gl, &mut scene, &mut post_process), SIZE / 2, false);
	assert!(scaled_runs.len() == 2 && scaled_runs.iter().all(|length| length.abs_diff(4) <= 2), "해상도 배율 0.5 에서도 출력 픽셀 4 ({:?})", scaled_runs);
	assert_no_gl_error(gl);
}

//==============================================================================
/// 문턱보다 낮은 이음매와 비스듬히 보는 먼 바닥에는 테가 없다.
//==============================================================================
#[test]
fn seams_and_grazing_floor_have_no_rim() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	post_process.set_depth_rim(&RIM);
	let mut read_boxes = |matrix_list: &[Matrix4]| {
		let camera = scene.camera.clone();
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
			for matrix in matrix_list {
				queue.add_mesh(&scene.wall, matrix, ToonDrawOptions::default());
			}
		});
		scene.read_output_pixels(gl)
	};
	// 비스듬히 돌린 벽 위에 같은 쪽을 보는 판을 height 만큼 띄운다. (판의 오른쪽 끝이 벽을 가린다)
	let read_seam = |height: f64| {
		let mut wall_matrix = Matrix4::create_translation(0.0, 0.0, -5.0);
		wall_matrix.multiply(&Matrix4::create_rotation_y(0.9));
		let mut plate_matrix = wall_matrix;
		wall_matrix.multiply(&Matrix4::create_scale(30.0, 30.0, 1.0));
		plate_matrix.multiply(&read_placement(0.0, 0.0, height, [1.2, 1.2, 1.0]));
		[wall_matrix, plate_matrix]
	};
	let near_pixels = read_boxes(&read_seam(0.06));
	assert_eq!(read_red_count(&near_pixels), 0, "문턱보다 낮은 이음매에는 테가 없음");
	let far_runs = read_runs(&read_boxes(&read_seam(0.3)), SIZE / 2, false);
	assert!(far_runs.len() == 1 && far_runs[0].abs_diff(2) <= 1, "문턱보다 높은 턱에는 테가 있음 ({:?})", far_runs);
	let floor_pixels = read_boxes(&[read_placement(0.0, -2.0, 0.0, [180.0, 1.0, 180.0])]);
	let floor_count = read_red_count_in(&floor_pixels, 0, 0, SIZE, 54);
	let horizon_count = read_red_count_in(&floor_pixels, 0, 54, SIZE, 64);
	assert!(floor_count == 0 && horizon_count > 0, "먼 바닥에는 지평선 말고 테가 없음 (바닥 {}, 지평선 {})", floor_count, horizon_count);
	assert_no_gl_error(gl);
}

//==============================================================================
/// 빛 쪽 몫 1 이면 빛 쪽 반만, 빛 방향을 주지 않으면 렌더러의 해.
//==============================================================================
#[test]
fn light_side_limits_rim() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	let read_sides = |pixels: &[u8]| (read_red_count_in(pixels, 0, 0, SIZE / 2 - 2, SIZE), read_red_count_in(pixels, SIZE / 2 + 2, 0, SIZE, SIZE));
	post_process.set_depth_rim(&DepthRimSettings { light_direction_amount: 1.0, light_direction: Some([-1.0, 0.0, -0.5]), ..RIM });
	let pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
	let (left_count, right_count) = read_sides(&pixels);
	let run_list = read_runs(&pixels, SIZE / 2, false);
	assert!(left_count == 0 && right_count > 50 && run_list.len() == 1 && run_list[0].abs_diff(2) <= 1, "빛 쪽에만 테 (왼쪽 {}, 오른쪽 {}, {:?})", left_count, right_count, run_list);
	scene.renderer.set_light([1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]);
	post_process.set_depth_rim(&DepthRimSettings { light_direction_amount: 1.0, ..RIM });
	let (left_count, right_count) = read_sides(&draw_middle_ball(gl, &mut scene, &mut post_process));
	assert!(left_count > 50 && right_count == 0, "빛 방향을 주지 않으면 렌더러의 해 (왼쪽 {}, 오른쪽 {})", left_count, right_count);
	post_process.set_depth_rim(&DepthRimSettings { light_direction_amount: 0.5, ..RIM });
	let half_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
	let half_red = (SIZE / 2..SIZE).map(|x| half_pixels[(SIZE / 2 * SIZE + x) * 4]).max().unwrap_or(0);
	assert!(half_red.abs_diff(128) <= 1, "몫 0.5 면 그늘 쪽은 반 ({})", half_red);
	assert_no_gl_error(gl);
}

//==============================================================================
/// 그리기마다의 세기. (꼴, 인스턴스마다의 번호, LOD 교차 페이드, 번호에 바로 준 세기)
//==============================================================================
#[test]
fn draw_strength_scales_rim() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	post_process.set_depth_rim(&RIM);
	let matrix = read_ball_placement(0.0, 0.0, -5.0, 0.8);
	let plain_pixels = draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions::default());
	assert_eq!(read_red_count(&draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions { depth_rim_strength: 0.0, ..ToonDrawOptions::default() })), 0, "세기 0 인 그리기에는 테가 없음");
	let half_red = read_maximum_red(&draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions { depth_rim_strength: 0.5, line_id: Some(300), ..ToonDrawOptions::default() }));
	assert!(half_red.abs_diff(128) <= 1, "세기 0.5 ({})", half_red);
	assert_eq!((post_process.get_depth_rim_line_strength(1), post_process.get_depth_rim_line_strength(300)), (1.0, 1.0), "그린 뒤 번호의 세기가 돌아옴");
	let faded_red = read_maximum_red(&draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions { lod_fade: 0.25, ..ToonDrawOptions::default() }));
	assert!(faded_red.abs_diff(64) <= 1, "혼자 사라지는 것은 보이는 몫만큼 ({})", faded_red);
	let entering_red = read_maximum_red(&draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions { lod_fade: -0.25, ..ToonDrawOptions::default() }));
	assert!(entering_red.abs_diff(191) <= 1, "혼자 나타나는 것은 보이는 몫만큼 ({})", entering_red);
	let camera = scene.camera.clone();
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.ball, &matrix, ToonDrawOptions { lod_fade: 0.25, ..ToonDrawOptions::default() });
		queue.add_mesh(&scene.ball, &matrix, ToonDrawOptions { lod_fade: -0.25, ..ToonDrawOptions::default() });
	});
	assert!(scene.read_output_pixels(gl) == plain_pixels, "두 단계가 바뀌는 동안은 테가 그대로");
	let instance_list = [ToonInstance { model_matrix: read_ball_placement(-1.0, 0.0, -5.0, 0.5), line_id: Some(40), ..ToonInstance::default() }, ToonInstance { model_matrix: read_ball_placement(1.0, 0.0, -5.0, 0.5), ..ToonInstance::default() }];
	let mut read_instances = |depth_rim_strength: f64| {
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| queue.add_mesh_instanced(&scene.ball, &instance_list, ToonDrawOptions { depth_rim_strength, ..ToonDrawOptions::default() }));
		read_red_count(&scene.read_output_pixels(gl))
	};
	assert!(read_instances(0.0) == 0 && read_instances(1.0) > 100, "인스턴스마다의 번호에도 세기");
	post_process.set_depth_rim_line_strength(1, 0.0);
	assert!(post_process.get_depth_rim_line_strength(1) == 0.0 && read_red_count(&draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions::default())) == 0, "번호에 바로 준 세기");
	post_process.clear_depth_rim_line_strengths();
	assert!(post_process.get_depth_rim_line_strength(1) == 1.0 && draw_ball(gl, &mut scene, &mut post_process, &matrix, ToonDrawOptions::default()) == plain_pixels, "세기 비우기");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 앞에 있는 것이 테를 가리고 바깥선 위에는 테가 없다.
//==============================================================================
#[test]
fn rim_is_occluded_and_below_lines() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 4, false);
	post_process.set_depth_rim(&RIM);
	let camera = scene.camera.clone();
	let ball_matrix = read_ball_placement(0.0, 0.0, -5.0, 0.8);
	let lower_wall = read_placement(0.0, -0.65, -3.5, [3.0, 1.0, 0.1]);
	let open_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
	assert!(read_red_count_in(&open_pixels, 0, 0, SIZE, 50) > 20, "가리기 전에는 아래에도 테가 있음");
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.ball, &ball_matrix, ToonDrawOptions::default());
		queue.add_pass(DrawStage3D::BeforeOpaque, |pass_gl: &GlContext, pass_renderer: &mut ToonRenderer| pass_renderer.draw_mesh(pass_gl, &scene.wall, &lower_wall, ToonDrawOptions::default()));
	});
	let pass_pixels = scene.read_output_pixels(gl);
	assert!(read_red_count_in(&pass_pixels, 0, 0, SIZE, 50) == 0 && read_red_count_in(&pass_pixels, 0, 70, SIZE, SIZE) == read_red_count_in(&open_pixels, 0, 70, SIZE, SIZE), "판에 없는 앞의 것이 테를 가림");
	let mut draw_behind = |options: ToonDrawOptions<'static>| {
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.ball, &ball_matrix, ToonDrawOptions::default());
			queue.add_mesh(&scene.wall, &lower_wall, options);
		});
		scene.read_output_pixels(gl)
	};
	let after_pixels = draw_behind(ToonDrawOptions { is_drawn_after_post_process: true, ..ToonDrawOptions::default() });
	assert_eq!(read_red_count_in(&after_pixels, 0, 0, SIZE, 50), 0, "후처리 뒤 그리기가 테를 가림");
	let glass_pixels = draw_behind(ToonDrawOptions { blend_mode: ToonBlendMode::Alpha, alpha: 0.5, ..ToonDrawOptions::default() });
	let glass_red = read_maximum_red(&glass_pixels[0..50 * SIZE * 4]);
	assert!(glass_red.abs_diff(128) <= 1, "반 비치는 것 뒤의 테는 반 ({})", glass_red);
	let mut screen_outline = ScreenOutline::new(gl).expect("화면 바깥선");
	screen_outline.set_width(3.0, OutlineWidthUnit::Pixel);
	screen_outline.set_color([0.0, 0.0, 1.0, 1.0]);
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, Some(&mut screen_outline), &camera, [0.0; 3], |queue| queue.add_mesh(&scene.ball, &ball_matrix, ToonDrawOptions::default()));
	let line_pixels = scene.read_output_pixels(gl);
	let line_red_list: Vec<u8> = line_pixels.chunks(4).filter(|pixel| pixel[2] == 255).map(|pixel| pixel[0]).collect();
	assert!(line_red_list.len() > 100 && line_red_list.iter().all(|red| *red == 0) && read_red_count(&line_pixels) > 20, "바깥선 위에는 테가 없음 (선 화소 {})", line_red_list.len());
	assert_no_gl_error(gl);
}

//==============================================================================
/// 알파 출력에서 알파는 그대로이고 빈 곳에는 테가 없다.
//==============================================================================
#[test]
fn alpha_output_keeps_coverage() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	for sample_count in [0, 4] {
		let mut post_process = create_post_process(gl, sample_count, false);
		post_process.set_alpha_output(true, 0.0);
		let off_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
		post_process.set_depth_rim(&DepthRimSettings { width: 3.0, ..RIM });
		let on_pixels = draw_middle_ball(gl, &mut scene, &mut post_process);
		assert!(on_pixels.chunks(4).zip(off_pixels.chunks(4)).all(|(on_pixel, off_pixel)| on_pixel[3] == off_pixel[3]), "알파는 그대로 (표본 {})", sample_count);
		assert!(on_pixels.chunks(4).all(|pixel| (pixel[3] > 0 || pixel[0] == 0) && pixel[0] as i32 <= pixel[3] as i32 + 1) && read_red_count(&on_pixels) > 100, "빈 곳에는 테가 없음 (표본 {})", sample_count);
		post_process.destroy(gl);
	}
	assert_no_gl_error(gl);
}

//==============================================================================
/// 카메라 상대 렌더링과 그리기 줄 없이 그린 것도 같은 그림이고, 부르기 전의 GL 상태로 돌아온다.
//==============================================================================
#[test]
fn camera_relative_and_direct_calls_match_queue() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	post_process.set_depth_rim(&DepthRimSettings { width: 3.0, light_direction_amount: 0.5, ..RIM });
	let camera = create_camera([32.0, 8.0, 4.0], [32.0, 7.0, -1.0]);
	let ball_matrix = read_ball_placement(32.0, 7.0, -1.0, 0.8);
	let floor_matrix = read_placement(32.0, 5.5, -1.0, [8.0, 1.0, 8.0]);
	let draw_queue = |scene: &mut RimScene, post_process: &mut PostProcessStack| {
		draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.ball, &ball_matrix, ToonDrawOptions::default());
			queue.add_mesh(&scene.wall, &floor_matrix, ToonDrawOptions { depth_rim_strength: 0.0, ..ToonDrawOptions::default() });
		});
		scene.read_output_pixels(gl)
	};
	let world_pixels = draw_queue(&mut scene, &mut post_process);
	scene.renderer.set_camera_relative_rendering(true);
	let relative_pixels = draw_queue(&mut scene, &mut post_process);
	scene.renderer.set_camera_relative_rendering(false);
	let different_count = world_pixels.chunks(4).zip(relative_pixels.chunks(4)).filter(|(world_pixel, relative_pixel)| world_pixel[0].abs_diff(relative_pixel[0]) > 2).count();
	assert!(read_red_count(&world_pixels) > 100 && different_count <= 4, "카메라 상대 렌더링도 같은 그림 (다른 화소 {})", different_count);

	let (view_matrix, projection_matrix) = (camera.get_view_matrix(), camera.get_projection_matrix());
	scene.renderer.set_hdr_output(false);
	scene.output.bind(gl);
	post_process.set_depth_rim_line_strength(2, 0.0);
	post_process.begin(gl, [0.0; 3]);
	let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
	assert!(prepass.begin_line_ids(gl, &view_matrix, &projection_matrix));
	prepass.draw_mesh(gl, &scene.ball, &ball_matrix, 1, Default::default());
	prepass.draw_mesh(gl, &scene.wall, &floor_matrix, 2, Default::default());
	prepass.end_line_ids(gl);
	scene.renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
	scene.renderer.draw_mesh(gl, &scene.ball, &ball_matrix, ToonDrawOptions::default());
	scene.renderer.draw_mesh(gl, &scene.wall, &floor_matrix, ToonDrawOptions::default());
	scene.renderer.end_frame(gl);
	let read_state = || unsafe {
		let number_list: Vec<i32> = [glow::DEPTH_FUNC, glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA, glow::CURRENT_PROGRAM, glow::VERTEX_ARRAY_BINDING, glow::ACTIVE_TEXTURE, glow::DRAW_FRAMEBUFFER_BINDING].iter().map(|name| gl.get_parameter_i32(*name)).collect();
		let flag_list: Vec<bool> = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE].iter().map(|name| gl.is_enabled(*name)).collect();
		(number_list, flag_list, gl.get_parameter_bool(glow::DEPTH_WRITEMASK))
	};
	let state_before = read_state();
	let sun_direction = Some(scene.renderer.get_light_set().get_light_environment().get_sun_direction());
	assert!(!post_process.draw_depth_rim(gl, None, &view_matrix, &projection_matrix, None), "판이 없으면 그리지 않음");
	assert!(post_process.draw_depth_rim_with_prepass(gl, &view_matrix, &projection_matrix, sun_direction), "판이 있으면 그림");
	assert_eq!(read_state(), state_before, "부르기 전의 GL 상태로 돌아옴");
	post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
	assert!(scene.read_output_pixels(gl) == world_pixels, "그리기 줄 없이 그린 것도 같은 그림");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 노멀과 깊이의 판이 없으면 그리지 않고 알린다. 그리기 줄에 맡기면 알리지 않는다.
//==============================================================================
#[test]
fn missing_line_target_is_reported() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	let mut post_process = create_post_process(gl, 0, false);
	let draw_without_queue = |scene: &mut RimScene, post_process: &PostProcessStack| {
		scene.renderer.set_hdr_output(false);
		post_process.begin(gl, [0.0; 3]);
		scene.renderer.begin_frame_with_camera(gl, &scene.camera);
		scene.renderer.draw_mesh(gl, &scene.ball, &read_ball_placement(0.0, 0.0, -5.0, 0.8), ToonDrawOptions::default());
		scene.renderer.end_frame(gl);
		post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
		scene.read_output_pixels(gl)
	};
	let off_pixels = draw_without_queue(&mut scene, &post_process);
	assert!(!post_process.is_depth_rim_target_reported(), "끄면 알리지 않음");
	post_process.set_depth_rim(&RIM);
	let missing_pixels = draw_without_queue(&mut scene, &post_process);
	assert!(post_process.is_depth_rim_target_reported(), "판이 없으면 알림");
	assert!(missing_pixels == off_pixels, "판이 없으면 그리지 않음");
	let mut quiet_post_process = create_post_process(gl, 0, false);
	quiet_post_process.set_depth_rim(&RIM);
	draw_middle_ball(gl, &mut scene, &mut quiet_post_process);
	assert!(!quiet_post_process.is_depth_rim_target_reported(), "그리기 줄에 맡기면 알리지 않음");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 품질 항목 DepthRim 이 거짓인 단계에서는 그리지 않고, 따름을 끄면 늘 그린다.
//==============================================================================
#[test]
fn quality_level_gates_rim() {
	use crate::core::engine::{Engine, EngineConfiguration};
	use crate::core::qualitysettings::{QualityItem, QualityLevel};
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let engine = Engine::new(EngineConfiguration::new());
	let scene = RimScene::new(gl);
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let mut post_process = create_post_process(gl, 0, false);
	post_process.set_depth_rim(&RIM);
	let read_is_enabled = |post_process: &PostProcessStack| {
		post_process.begin(gl, [0.0; 3]);
		post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
		post_process.is_depth_rim_enabled()
	};
	let mut enabled_list = vec![read_is_enabled(&post_process)];
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	enabled_list.push(read_is_enabled(&post_process));
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	enabled_list.push(read_is_enabled(&post_process));
	post_process.set_quality_following(QualityItem::DepthRim, false);
	enabled_list.push(read_is_enabled(&post_process));
	assert_eq!(enabled_list, [false, true, false, true], "낮음은 그리지 않고, 따름을 끄면 늘 그림");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 빛을 받는 장면(HDR, ACES)의 정한 자리 색이 원본 시험의 표와 같다.
//==============================================================================
#[test]
fn lit_scene_matches_original_colors() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = RimScene::new(gl);
	scene.renderer.set_light([-0.5, -0.8, -0.6], [1.4, 1.3, 1.1], [0.5, 0.55, 0.7], [0.3, 0.27, 0.24]);
	let ball = create_mesh(gl, &scene.renderer, &create_sphere_geometry(1.0, 96, 64, std::f64::consts::PI), "#d0a080");
	let cube = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#6080a0");
	let camera = create_camera([0.0, 1.2, 4.0], [0.0; 3]);
	let settings_list = [DepthRimSettings { width: 6.0, color: [0.9, 0.6, 0.3], strength: 0.7, ..RIM }, DepthRimSettings { width: 6.0, color: [0.4, 0.8, 1.2], light_direction_amount: 0.8, ..RIM }];
	for ((name, expected_list), settings) in PROBE_TABLE.into_iter().zip(settings_list) {
		let mut post_process = create_post_process(gl, 0, true);
		post_process.set_depth_rim(&settings);
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.1, 0.12, 0.2], |queue| {
			queue.add_mesh(&ball, &read_ball_placement(-0.4, 0.0, 0.0, 0.7), ToonDrawOptions::default());
			queue.add_mesh(&cube, &read_placement(0.9, -0.2, -0.6, [0.8; 3]), ToonDrawOptions { depth_rim_strength: 0.6, ..ToonDrawOptions::default() });
			queue.add_mesh(&cube, &read_placement(0.0, -1.2, 0.0, [12.0, 1.0, 12.0]), ToonDrawOptions { depth_rim_strength: 0.0, ..ToonDrawOptions::default() });
		});
		let pixels = scene.read_output_pixels(gl);
		for ((x, y), expected) in PROBE_POSITION_LIST.into_iter().zip(expected_list) {
			let index = (y * SIZE + x) * 4;
			let color = &pixels[index..index + 4];
			println!("{} ({}, {}): {:?}", name, x, y, color);
			assert!(color.iter().zip(expected).all(|(value, expected_value)| value.abs_diff(expected_value) <= 1), "{} ({}, {}): {:?} (기대 {:?})", name, x, y, color, expected);
		}
	}
	assert_no_gl_error(gl);
}
