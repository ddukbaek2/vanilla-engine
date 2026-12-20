//==============================================================================
//! 툰 후처리 캐릭터 캡슐 가림의 찍기 시험. (원본 tests/graphics3d/tooncapsuleocclusionchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 바닥 하나를 ToonDrawQueue 와 ToonPostProcess 로 160 x 100 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 그리고,
//!   바닥 위에 선 캡슐 하나로 캡슐 가림을 건다. (캡슐은 그리지 않는다)
//! - 꺼짐: 캡슐을 건 적 없음, 걸었다 None 으로 뗀 것, 빈 목록이 화소까지 같다.
//! - 캡슐만(GTAO 끔): 캡슐 가까운 바닥이 어두워지고, 최대 거리 밖의 바닥은 화소까지 그대로다. 모서리 어둠 판의 r 이 탐침 넷에서 셈 식(셈한 기대값)과 TOLERANCE 안이다.
//!   GTAO 와 캡슐: 판의 r 이 GTAO 만의 r 과 캡슐만의 r 의 곱과 1 안이고, GTAO 만 켠 트인 바닥은 거의 255 다. 세기 0.5 와 최대 거리 2 도 셈 식과 견준다.
//!   카메라 상대 렌더링(상대 보기와 렌더 원점)으로 셈한 판이 월드 보기로 셈한 판과 탐침에서 1 안이다.
//!   캡슐 8 개 한도, 세기와 반지름 자르기, 빈 목록의 끔, 품질 항목 AmbientOcclusion 을 따르는 동안 낮은 단계의 끔과 높은 단계의 켬, 따름을 끄면 늘 켬을 본다. GL 오류가 없다.
//! - 원본과 같은 탐침, 같은 기대값으로 보고 탐침 r 을 줄에 남긴다. (두 엔진 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test tooncapsuleocclusion
//==============================================================================
use vanilla::{create_box_geometry, Camera3D, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, QualityItem, QualityLevel, ToonCapsule, ToonCapsuleOcclusion, ToonDrawOptions, ToonDrawQueue, ToonLineDrawOptions, ToonMesh, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, Vector3};

/// 찍는 너비. (원본과 같다)
const WIDTH: usize = 160;
/// 찍는 높이.
const HEIGHT: usize = 100;
/// 판의 r 과 셈 식의 차이 한도. (원본과 같다, 8 비트 팔면체 노멀, 24 비트 깊이로 되돌린 자리, 32 비트 셈, 8 비트 반올림)
const TOLERANCE: i32 = 2;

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
/// 찍을 판. (RGBA8 색 텍스처, 깊이 24 렌더버퍼, MSAA 없음)
//==============================================================================
struct CaptureTarget {
	framebuffer: glow::Framebuffer,
	color_texture: glow::Texture,
	depth_renderbuffer: glow::Renderbuffer,
}

//==============================================================================
/// 찍을 판 짓기.
//==============================================================================
fn create_capture_target(gl: &GlContext) -> CaptureTarget {
	unsafe {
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
		CaptureTarget { framebuffer, color_texture, depth_renderbuffer }
	}
}

//==============================================================================
/// 판의 화소 읽기. (왼쪽 아래 원점, 원본 readPixels 와 같은 줄 차례)
//==============================================================================
fn read_target_pixels(gl: &GlContext, framebuffer: glow::Framebuffer) -> Vec<u8> {
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 모서리 어둠 판 읽기. (원본 readOcclusion)
//==============================================================================
fn read_occlusion(gl: &GlContext, post_process: &ToonPostProcess) -> Vec<u8> {
	let texture = post_process.get_ambient_occlusion_texture();
	assert!(texture.is_some(), "시험 실패: 모서리 어둠 판이 없음");
	unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, texture, 0);
		let pixels = read_target_pixels(gl, framebuffer);
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		pixels
	}
}

//==============================================================================
/// 캡슐 가림 셈 식. (원본 readExpectedVisibility, 셰이더와 같은 식, 64 비트)
//==============================================================================
fn read_expected_visibility(position: [f64; 3], normal: [f64; 3], capsule_list: &[ToonCapsule], strength: f64, maximum_distance: Option<f64>) -> f64 {
	let mut visibility = 1.0;
	for capsule in capsule_list {
		let segment = [capsule.end[0] - capsule.start[0], capsule.end[1] - capsule.start[1], capsule.end[2] - capsule.start[2]];
		let relative = [position[0] - capsule.start[0], position[1] - capsule.start[1], position[2] - capsule.start[2]];
		let segment_length_squared = segment[0] * segment[0] + segment[1] * segment[1] + segment[2] * segment[2];
		let along = ((relative[0] * segment[0] + relative[1] * segment[1] + relative[2] * segment[2]) / segment_length_squared.max(0.000001)).clamp(0.0, 1.0);
		let delta = [capsule.start[0] + segment[0] * along - position[0], capsule.start[1] + segment[1] * along - position[1], capsule.start[2] + segment[2] * along - position[2]];
		let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt().max(0.0001);
		let limit = maximum_distance.unwrap_or(capsule.radius * 4.0);
		let ratio = capsule.radius / distance;
		let edge = ((distance - limit * 0.5) / (limit - limit * 0.5)).clamp(0.0, 1.0);
		let facing = ((normal[0] * delta[0] + normal[1] * delta[1] + normal[2] * delta[2]) / distance).clamp(0.0, 1.0);
		let occlusion = facing * ratio * ratio * (1.0 - edge * edge * (3.0 - 2.0 * edge));
		visibility *= (1.0 - occlusion * strength).clamp(0.0, 1.0);
	}
	visibility
}

//==============================================================================
/// 탐침 하나. (바닥 위 점을 옮긴 화소, 그 화소 가운데의 바닥 자리)
//==============================================================================
struct Probe {
	name: &'static str,
	pixel: [i32; 2],
	position: [f64; 3],
}

//==============================================================================
/// 탐침 넷 짓기. (원본과 같다, 바닥 위 점을 화소로 옮기고 그 화소 가운데의 바닥 자리를 되돌린다)
//==============================================================================
fn create_probes(view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Vec<Probe> {
	let mut view_projection = *projection_matrix;
	view_projection.multiply(view_matrix);
	let elements = view_projection.read_elements();
	let inverse_elements = Matrix4::create_inverse(&view_projection).read_elements();
	let unproject = |x: f64, y: f64, z: f64| -> [f64; 3] {
		let out_x = inverse_elements[0] * x + inverse_elements[4] * y + inverse_elements[8] * z + inverse_elements[12];
		let out_y = inverse_elements[1] * x + inverse_elements[5] * y + inverse_elements[9] * z + inverse_elements[13];
		let out_z = inverse_elements[2] * x + inverse_elements[6] * y + inverse_elements[10] * z + inverse_elements[14];
		let out_w = inverse_elements[3] * x + inverse_elements[7] * y + inverse_elements[11] * z + inverse_elements[15];
		[out_x / out_w, out_y / out_w, out_z / out_w]
	};
	let mut probe_list = Vec::new();
	for (name, point) in [("near", [0.25, 0.0, 0.2]), ("middle", [0.55, 0.0, 0.1]), ("edge", [0.2, 0.0, 0.75]), ("far", [-1.6, 0.0, -1.4])] {
		let clip_x = elements[0] * point[0] + elements[4] * point[1] + elements[8] * point[2] + elements[12];
		let clip_y = elements[1] * point[0] + elements[5] * point[1] + elements[9] * point[2] + elements[13];
		let clip_w = elements[3] * point[0] + elements[7] * point[1] + elements[11] * point[2] + elements[15];
		let pixel = [((clip_x / clip_w * 0.5 + 0.5) * WIDTH as f64).floor() as i32, ((clip_y / clip_w * 0.5 + 0.5) * HEIGHT as f64).floor() as i32];
		let ndc_x = (pixel[0] as f64 + 0.5) / WIDTH as f64 * 2.0 - 1.0;
		let ndc_y = (pixel[1] as f64 + 0.5) / HEIGHT as f64 * 2.0 - 1.0;
		let near_point = unproject(ndc_x, ndc_y, -1.0);
		let far_point = unproject(ndc_x, ndc_y, 1.0);
		let along = near_point[1] / (near_point[1] - far_point[1]);
		probe_list.push(Probe { name, pixel, position: [near_point[0] + (far_point[0] - near_point[0]) * along, 0.0, near_point[2] + (far_point[2] - near_point[2]) * along] });
	}
	probe_list
}

//==============================================================================
/// 화소 자리의 바이트 차례.
//==============================================================================
fn read_pixel_index(pixel: [i32; 2]) -> usize {
	(pixel[1] as usize * WIDTH + pixel[0] as usize) * 4
}

//==============================================================================
/// 3 x 3 평균 밝기. (원본 readLuminance)
//==============================================================================
fn read_luminance(pixels: &[u8], pixel: [i32; 2]) -> f64 {
	let mut sum = 0.0;
	for offset_y in -1..=1 {
		for offset_x in -1..=1 {
			let index = read_pixel_index([pixel[0] + offset_x, pixel[1] + offset_y]);
			sum += pixels[index] as f64 * 0.2126 + pixels[index + 1] as f64 * 0.7152 + pixels[index + 2] as f64 * 0.0722;
		}
	}
	sum / 9.0
}

//==============================================================================
/// 다른 바이트 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.iter().zip(second.iter()).filter(|(left, right)| left != right).count()
}

//==============================================================================
/// 바닥을 그리기 줄로 그리고 화면 읽기. (원본 drawFrame)
//==============================================================================
fn draw_frame(gl: &GlContext, post_process: &mut ToonPostProcess, renderer: &mut ToonRenderer, floor_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4, target: &CaptureTarget) -> Vec<u8> {
	post_process.begin(gl, [0.1, 0.1, 0.12]);
	{
		let mut queue = ToonDrawQueue::new();
		queue.set_post_process(Some(&mut *post_process));
		queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(1), has_screen_outline: false, ..ToonDrawOptions::default() });
		queue.draw_with_matrices(gl, renderer, view_matrix, projection_matrix);
	}
	post_process.end(gl, Some(target.framebuffer), [0, 0, WIDTH as i32, HEIGHT as i32]);
	read_target_pixels(gl, target.framebuffer)
}

//==============================================================================
/// 미리 그리기로 바로 셈한 판. (원본 drawDirect, render_origin 을 주면 상대 보기로)
//==============================================================================
fn draw_direct(gl: &GlContext, post_process: &mut ToonPostProcess, floor_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>, target: &CaptureTarget) -> Vec<u8> {
	post_process.begin(gl, [0.1, 0.1, 0.12]);
	{
		let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids_with_render_origin(gl, view_matrix, projection_matrix, render_origin) {
			prepass.draw_mesh(gl, floor_mesh, &Matrix4::create_identity(), 1, ToonLineDrawOptions::default());
			prepass.end_line_ids(gl);
		}
	}
	post_process.draw_ambient_occlusion_with_prepass_and_render_origin(gl, view_matrix, projection_matrix, render_origin);
	let pixels = read_occlusion(gl, post_process);
	post_process.end(gl, Some(target.framebuffer), [0, 0, WIDTH as i32, HEIGHT as i32]);
	pixels
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	let target = create_capture_target(gl);
	let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("후처리");
	post_process.set_bloom(false, 0.0, 1.0, 2.0);
	post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(post_process.get_use_float_color());
	renderer.set_light([-0.45, -1.0, -0.35], [1.6, 1.5, 1.35], [0.55, 0.6, 0.75], [0.3, 0.27, 0.24]);
	renderer.set_band_count(3);
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#b8b0a4", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let floor_mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("모형");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.75, 0.1, 40.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(2.5, 3.0, 3.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let view_matrix = camera.get_view_matrix();
	let projection_matrix = camera.get_projection_matrix();
	let capsule = ToonCapsule { start: [0.0, 0.35, 0.0], end: [0.0, 1.25, 0.0], radius: 0.3 };
	let single = |strength: f64, maximum_distance: Option<f64>| ToonCapsuleOcclusion { capsules: vec![capsule], strength, maximum_distance };

	let off_frame = draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let is_off_enabled = post_process.is_ambient_occlusion_enabled();
	post_process.set_capsule_occlusion(Some(&single(1.0, None)));
	let is_capsule_enabled = post_process.is_ambient_occlusion_enabled();
	let capsule_frame = draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let capsule_occlusion = read_occlusion(gl, &post_process);
	// 그리기 줄의 카메라 상대 렌더링 길. (렌더 원점이 캡슐 가림까지 넘어가야 같은 자리에 걸린다)
	renderer.set_camera_relative_rendering(true);
	draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let relative_queue_occlusion = read_occlusion(gl, &post_process);
	renderer.set_camera_relative_rendering(false);
	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
	let both_frame = draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let both_occlusion = read_occlusion(gl, &post_process);
	post_process.set_capsule_occlusion(None);
	draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let gtao_occlusion = read_occlusion(gl, &post_process);
	post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
	let off_again_frame = draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	post_process.set_capsule_occlusion(Some(&ToonCapsuleOcclusion::default()));
	let is_empty_enabled = post_process.is_ambient_occlusion_enabled();
	let empty_frame = draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	post_process.set_capsule_occlusion(Some(&single(0.5, Some(2.0))));
	draw_frame(gl, &mut post_process, &mut renderer, &floor_mesh, &view_matrix, &projection_matrix, &target);
	let shaped_occlusion = read_occlusion(gl, &post_process);
	post_process.set_capsule_occlusion(Some(&single(1.0, None)));
	let direct_occlusion = draw_direct(gl, &mut post_process, &floor_mesh, &view_matrix, &projection_matrix, None, &target);
	let eye = camera.get_eye_position();
	let relative_occlusion = draw_direct(gl, &mut post_process, &floor_mesh, &camera.get_relative_view_matrix(), &projection_matrix, Some([eye.x, eye.y, eye.z]), &target);
	// 설정 자르기와 한도.
	let many_capsules: Vec<ToonCapsule> = (0..10).map(|index| ToonCapsule { start: [index as f64, 0.0, 0.0], end: [index as f64, 1.0, 0.0], radius: if index == 0 { -1.0 } else { 0.1 } }).collect();
	post_process.set_capsule_occlusion(Some(&ToonCapsuleOcclusion { capsules: many_capsules, strength: 3.0, maximum_distance: Some(0.0) }));
	let clamped = post_process.get_capsule_occlusion().clone();
	check(&mut check_count, clamped.capsules.len() == 8 && clamped.strength == 1.0 && clamped.maximum_distance == Some(0.0001) && clamped.capsules[0].radius == 0.0, &format!("8 개까지, 세기 1 로, 최대 거리 0.0001 로, 반지름 0 으로 자름 ({:?})", (clamped.capsules.len(), clamped.strength, clamped.maximum_distance, clamped.capsules[0].radius)));
	post_process.set_capsule_occlusion(Some(&single(0.7, None)));
	check(&mut check_count, post_process.get_capsule_occlusion().strength == 0.7 && post_process.get_capsule_occlusion().maximum_distance.is_none(), "읽은 설정, 최대 거리 기본 None");
	post_process.set_capsule_occlusion(None);
	check(&mut check_count, post_process.get_capsule_occlusion().capsules.is_empty() && post_process.get_capsule_occlusion().strength == 1.0 && !post_process.is_ambient_occlusion_enabled() && post_process.get_ambient_occlusion_texture().is_none(), "None 이면 끄고 기본값");
	// 품질 항목 AmbientOcclusion 을 따르는 동안. (엔진의 품질 설정)
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let mut following_post_process = ToonPostProcess::new_with_options(gl, 32, 16, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("따르는 후처리");
	following_post_process.set_capsule_occlusion(Some(&single(1.0, None)));
	following_post_process.begin(gl, [0.0, 0.0, 0.0]);
	let quality_low = following_post_process.is_capsule_occlusion_applied();
	engine.get_quality_settings_mut().set_level(QualityLevel::High);
	following_post_process.begin(gl, [0.0, 0.0, 0.0]);
	let quality_high = following_post_process.is_capsule_occlusion_applied();
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	following_post_process.begin(gl, [0.0, 0.0, 0.0]);
	let quality_medium = following_post_process.is_capsule_occlusion_applied();
	following_post_process.set_quality_following(QualityItem::AmbientOcclusion, false);
	let quality_not_following = following_post_process.is_capsule_occlusion_applied();
	following_post_process.set_quality_following(QualityItem::AmbientOcclusion, true);
	following_post_process.begin(gl, [0.0, 0.0, 0.0]);
	let quality_following_again = following_post_process.is_capsule_occlusion_applied();
	following_post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
	let quality_after_set = following_post_process.is_capsule_occlusion_applied();
	following_post_process.end(gl, Some(target.framebuffer), [0, 0, 32, 16]);
	following_post_process.destroy(gl);
	let gl_error = unsafe { gl.get_error() };
	check(&mut check_count, gl_error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", gl_error));

	// 꺼짐은 화소까지 같다.
	check(&mut check_count, !is_off_enabled && is_capsule_enabled && !is_empty_enabled, &format!("켬 여부 (꺼짐 {}, 캡슐 {}, 빈 목록 {})", is_off_enabled, is_capsule_enabled, is_empty_enabled));
	check(&mut check_count, count_different(&off_frame, &off_again_frame) == 0, &format!("캡슐을 뗀 화면이 건 적 없는 화면과 같음 ({} 바이트 다름)", count_different(&off_frame, &off_again_frame)));
	check(&mut check_count, count_different(&off_frame, &empty_frame) == 0, &format!("빈 목록 화면이 건 적 없는 화면과 같음 ({} 바이트 다름)", count_different(&off_frame, &empty_frame)));
	// 캡슐만: 가까운 바닥은 어둡고, 최대 거리 밖은 그대로.
	let probe_list = create_probes(&view_matrix, &projection_matrix);
	let near = &probe_list[0];
	let far = &probe_list[3];
	check(&mut check_count, read_luminance(&capsule_frame, near.pixel) < read_luminance(&off_frame, near.pixel) - 2.0, &format!("캡슐 가까운 바닥이 어두워짐 ({:.1} → {:.1})", read_luminance(&off_frame, near.pixel), read_luminance(&capsule_frame, near.pixel)));
	let mut far_different = 0;
	for offset_y in -4..=4 {
		for offset_x in -4..=4 {
			let index = read_pixel_index([far.pixel[0] + offset_x, far.pixel[1] + offset_y]);
			for channel in 0..4 {
				far_different += if capsule_frame[index + channel] != off_frame[index + channel] { 1 } else { 0 };
			}
		}
	}
	check(&mut check_count, far_different == 0, &format!("최대 거리 밖 바닥은 화소까지 그대로 ({} 바이트 다름)", far_different));
	// 판의 r 과 셈 식.
	let capsule_list = [capsule];
	let up = [0.0, 1.0, 0.0];
	let mut line_list = Vec::new();
	for (case_name, occlusion, strength, maximum_distance) in [("capsule", &capsule_occlusion, 1.0, None), ("shaped", &shaped_occlusion, 0.5, Some(2.0)), ("direct", &direct_occlusion, 1.0, None), ("relative", &relative_occlusion, 1.0, None)] {
		let mut value_list = Vec::new();
		for probe in probe_list.iter() {
			let actual = occlusion[read_pixel_index(probe.pixel)] as i32;
			let expected = (read_expected_visibility(probe.position, up, &capsule_list, strength, maximum_distance) * 255.0).round() as i32;
			value_list.push(format!("{} {}/{}", probe.name, actual, expected));
			check(&mut check_count, (actual - expected).abs() <= TOLERANCE, &format!("{} {} 판의 r {} 이 셈 식 {} 과 {} 안", case_name, probe.name, actual, expected, TOLERANCE));
		}
		line_list.push(format!("{}: {}", case_name, value_list.join(", ")));
	}
	check(&mut check_count, capsule_occlusion[read_pixel_index(far.pixel)] == 255, "최대 거리 밖의 판 r 은 255");
	check(&mut check_count, capsule_occlusion[read_pixel_index(near.pixel)] < 200, &format!("캡슐 가까운 판 r 이 어두움 ({})", capsule_occlusion[read_pixel_index(near.pixel)]));
	// GTAO 와 캡슐: 판 r 은 GTAO 만의 r 과 캡슐만의 r 의 곱이다. (트인 바닥의 GTAO 는 거의 1)
	for probe in probe_list.iter() {
		let index = read_pixel_index(probe.pixel);
		let product = (gtao_occlusion[index] as f64 * capsule_occlusion[index] as f64 / 255.0).round() as i32;
		check(&mut check_count, gtao_occlusion[index] >= 250, &format!("GTAO 만 켠 트인 바닥 {} 판 r 이 거의 255 ({})", probe.name, gtao_occlusion[index]));
		check(&mut check_count, (both_occlusion[index] as i32 - product).abs() <= 1, &format!("GTAO 와 캡슐 {} 판 r 이 GTAO 와 캡슐의 곱과 1 안 ({}, {})", probe.name, both_occlusion[index], product));
		check(&mut check_count, (relative_queue_occlusion[index] as i32 - capsule_occlusion[index] as i32).abs() <= 1, &format!("그리기 줄 카메라 상대 렌더링 {} 판 r 이 월드 보기와 1 안 ({}, {})", probe.name, relative_queue_occlusion[index], capsule_occlusion[index]));
		check(&mut check_count, (relative_occlusion[index] as i32 - direct_occlusion[index] as i32).abs() <= 1, &format!("카메라 상대 렌더링 {} 판 r 이 월드 보기와 1 안 ({}, {})", probe.name, relative_occlusion[index], direct_occlusion[index]));
	}
	check(&mut check_count, read_luminance(&both_frame, near.pixel) < read_luminance(&off_frame, near.pixel) - 2.0, "GTAO 와 캡슐도 가까운 바닥이 어두워짐");
	// 품질 항목 AmbientOcclusion 따름.
	check(&mut check_count, !quality_low && quality_high && !quality_medium && quality_not_following && !quality_following_again && quality_after_set, &format!("품질 단계 따름 ({:?})", (quality_low, quality_high, quality_medium, quality_not_following, quality_following_again, quality_after_set)));
	unsafe {
		gl.delete_framebuffer(target.framebuffer);
		gl.delete_texture(target.color_texture);
		gl.delete_renderbuffer(target.depth_renderbuffer);
	}
	post_process.destroy(gl);
	println!("  탐침 r (판/셈 식) {}", line_list.join(" | "));
	println!("툰 캡슐 가림 시험 통과 ({} 검사)", check_count);
}
