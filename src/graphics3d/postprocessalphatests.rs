//==============================================================================
//! 후처리의 알파 출력(PostProcessStack::set_alpha_output) 시험. (원본 tests/graphics3d/postprocessalphachrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 96 x 96 판에 공(바깥선), 빛나는 상자, 납작한 판, 검은 상자를 그려 끈 것과 켠 것을 견준다.
//! - 꼴: 기본(블룸), 색 보정, FXAA 와 샤픈, 다단 블룸과 글레어, 화면 바깥선과 모서리 어둠과 FXAA, 후처리 뒤 그리기, 해상도 배율, LDR 과 색 표, 톤매핑 곡선과 선형 색 공간.
//!   꼴마다 켰다 끈 뒤에도 끈 그림이 바이트까지 같고, 켠 그림은 물체 안의 알파가 255 이고 색이 끈 것과 같으며, 먼 구석은 알파와 색이 0 이다.
//! - 가장자리: 한 색 판의 가장자리 화소를 알파로 나누면 판의 색이다(검은 테도 흰 테도 없다). 멀티샘플과 FXAA 둘 다, 검은 상자는 FXAA 가 알파를 고르게 푼다.
//! - 색 보정(대비, 안개빛)을 켜도 빈 곳은 0 이고, 빛나는 상자 둘레의 빈 곳에는 알파 0 인 빛이 남는다.
//! - 칠한 화면에 바로 내면 미리 곱한 알파로 얹혀 바탕이 비친다. 바탕 알파 1 은 끈 것과 같고, 0.5 는 바탕의 알파가 반이다.
//! - RenderTarget::bake_image 로 구운 그림의 빈 곳이 비친다. 두 엔진이 같은 값을 내는지는 정한 자리의 색을 표(PROBE_TABLE)와 견준다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::graphic::Graphic;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::{create_box_geometry, create_sphere_geometry, Camera3D, ColorLookup, DrawQueue3D, GlareSettings, MeshBuilder, PostProcessStack, PostProcessStackOptions, ScreenOutline, ToneMapping, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, ToonRendererOptions, Vector3};
use std::rc::Rc;

/// 판 한 변. (픽셀)
const SIZE: i32 = 96;
/// 정한 자리. (구석, 공 가운데, 빛나는 상자 가운데, 빛나는 상자 둘레의 빈 곳, 판 가운데, 아래 줄부터)
const PROBE_POSITION_LIST: [(usize, usize); 5] = [(1, 1), (29, 32), (72, 72), (72, 82), (70, 25)];
/// 정한 자리의 켠 그림 색. (꼴마다, 원본 시험의 PROBE_TABLE 과 같은 표)
const PROBE_TABLE: [(&str, [[u8; 4]; 5]); 12] = [
	("기본", [[0, 0, 0, 0], [229, 210, 157, 255], [194, 243, 250, 255], [38, 81, 83, 0], [211, 62, 39, 255]]),
	("색 보정", [[0, 0, 0, 0], [216, 196, 150, 255], [182, 219, 219, 255], [0, 0, 0, 0], [199, 79, 61, 255]]),
	("색 보정과 블룸과 가장자리 어둡게", [[0, 0, 0, 0], [215, 196, 150, 255], [174, 204, 203, 255], [17, 48, 46, 0], [189, 75, 58, 255]]),
	("FXAA 와 샤픈", [[0, 0, 0, 0], [229, 210, 156, 255], [186, 242, 250, 255], [0, 0, 0, 0], [211, 62, 39, 255]]),
	("다단 블룸과 글레어", [[0, 0, 0, 0], [236, 220, 173, 255], [218, 250, 254, 255], [48, 132, 175, 0], [212, 75, 64, 255]]),
	("바깥선과 모서리 어둠과 FXAA", [[0, 0, 0, 0], [229, 210, 157, 255], [192, 243, 250, 255], [29, 67, 69, 0], [211, 62, 39, 255]]),
	("후처리 뒤 그리기", [[0, 0, 0, 0], [248, 196, 130, 255], [194, 243, 250, 255], [38, 81, 83, 0], [211, 62, 39, 255]]),
	("후처리 뒤 그리기와 FXAA", [[0, 0, 0, 0], [248, 196, 130, 255], [195, 243, 250, 255], [40, 88, 91, 0], [211, 62, 39, 255]]),
	("해상도 배율", [[0, 0, 0, 0], [229, 210, 156, 255], [186, 242, 250, 255], [0, 0, 0, 0], [211, 62, 39, 255]]),
	("LDR 과 색 표", [[0, 0, 0, 0], [174, 200, 213, 255], [227, 255, 195, 255], [0, 0, 0, 0], [108, 78, 157, 255]]),
	("neutral 곡선과 색 표", [[0, 0, 0, 0], [163, 190, 202, 255], [223, 213, 190, 255], [49, 62, 34, 0], [90, 64, 147, 255]]),
	("선형 색 공간과 hable", [[0, 0, 0, 0], [183, 155, 110, 255], [140, 214, 238, 255], [38, 66, 68, 0], [156, 57, 42, 255]]),
];

//==============================================================================
/// 색 공간 하나의 렌더러와 모형 넷.
//==============================================================================
struct SceneMeshes {
	renderer: ToonRenderer,
	ball: ToonMesh,
	lamp: ToonMesh,
	plate: ToonMesh,
	dark: ToonMesh,
}

impl SceneMeshes {
	//==============================================================================
	/// 렌더러와 모형을 짓는다.
	//==============================================================================
	fn new(gl: &GlContext, color_space: ColorSpace) -> SceneMeshes {
		let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space, ..ToonRendererOptions::default() }).expect("툰 렌더러");
		let create_mesh = |geometry: &crate::ToonGeometry, color: &str, options: ToonPartOptions| {
			let mut builder = MeshBuilder::new();
			builder.add_part(geometry, &Matrix4::create_identity(), color, options);
			renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
		};
		let ball = create_mesh(&create_sphere_geometry(0.6, 32, 20, std::f64::consts::PI), "#f0c080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
		let lamp = create_mesh(&create_box_geometry(0.35, 0.35, 0.35), "#60c0ff", ToonPartOptions { has_outline: false, glow: 2.0, ..ToonPartOptions::default() });
		let plate = create_mesh(&create_box_geometry(0.7, 0.7, 0.1), "#c04030", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let dark = create_mesh(&create_box_geometry(0.5, 0.5, 0.1), "#000000", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		SceneMeshes { renderer, ball, lamp, plate, dark }
	}
}

//==============================================================================
/// 꼴 하나.
//==============================================================================
struct CaseOptions {
	name: &'static str,
	options: PostProcessStackOptions,
	/// 안쪽 화소로 치는 둘레.
	inner_radius: i32,
	/// 블룸을 꺼 빈 곳에 빛이 없는지.
	is_lightless: bool,
	is_screen_outline_drawn: bool,
	is_ball_after_post_process: bool,
	apply: fn(&GlContext, &mut PostProcessStack),
}

//==============================================================================
/// 그리는 데 쓰는 것 묶음.
//==============================================================================
struct TestScene {
	graphic: Graphic,
	camera: Camera3D,
	gamma_meshes: SceneMeshes,
	linear_meshes: SceneMeshes,
	screen_outline: ScreenOutline,
	output: RenderTarget,
}

//==============================================================================
/// 자리와 화면 안 회전.
//==============================================================================
fn read_placement(x: f64, y: f64, angle: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, y, 0.0);
	matrix.rotate_z(angle);
	matrix
}

impl TestScene {
	//==============================================================================
	/// 창 없는 컨텍스트에 렌더러와 판을 짓는다.
	//==============================================================================
	fn new() -> TestScene {
		let gl = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
		let gl = Rc::try_unwrap(gl).ok().expect("컨텍스트");
		let graphic = Graphic::new(gl, false, ColorSpace::Gamma).expect("그래픽");
		let mut camera = Camera3D::new();
		camera.set_orthographic(3.0, 0.1, 20.0);
		camera.set_aspect_ratio(1.0);
		camera.look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let gamma_meshes = SceneMeshes::new(graphic.get_tracked_gl(), ColorSpace::Gamma);
		let linear_meshes = SceneMeshes::new(graphic.get_tracked_gl(), ColorSpace::Linear);
		let screen_outline = ScreenOutline::new(graphic.get_tracked_gl()).expect("화면 바깥선");
		let output = RenderTarget::new(graphic.get_tracked_gl(), SIZE, SIZE, false, None).expect("출력 판");
		TestScene { graphic, camera, gamma_meshes, linear_meshes, screen_outline, output }
	}

	//==============================================================================
	/// 한 꼴로 장면을 그려 출력 판의 화소를 읽는다. (아래 줄부터 RGBA, clear_color 로 비운 판에 낸다)
	//==============================================================================
	fn draw_frame(&mut self, post_process: &mut PostProcessStack, is_screen_outline_drawn: bool, is_ball_after_post_process: bool, background: [f64; 3], clear_color: [f32; 4]) -> Vec<u8> {
		let gl = self.graphic.get_tracked_gl();
		let meshes = if post_process.get_color_space() == ColorSpace::Linear { &mut self.linear_meshes } else { &mut self.gamma_meshes };
		self.output.bind(gl);
		unsafe {
			gl.clear_color(clear_color[0], clear_color[1], clear_color[2], clear_color[3]);
			gl.clear(glow::COLOR_BUFFER_BIT);
		}
		meshes.renderer.set_hdr_output(post_process.get_use_float_color());
		self.screen_outline.set_hdr_output(post_process.get_use_float_color());
		post_process.begin(gl, background);
		let mut queue = DrawQueue3D::new();
		queue.set_post_process(Some(post_process));
		if is_screen_outline_drawn {
			queue.set_screen_outline(Some(&mut self.screen_outline));
		}
		queue.add_mesh(&meshes.ball, &read_placement(-0.6, -0.5, 0.0), ToonDrawOptions { is_drawn_after_post_process: is_ball_after_post_process, ..ToonDrawOptions::default() });
		queue.add_mesh(&meshes.lamp, &read_placement(0.75, 0.75, 0.35), ToonDrawOptions::default());
		queue.add_mesh(&meshes.plate, &read_placement(0.7, -0.7, 0.35), ToonDrawOptions::default());
		queue.add_mesh(&meshes.dark, &read_placement(-0.8, 0.9, 0.35), ToonDrawOptions::default());
		queue.draw(gl, &mut meshes.renderer, &self.camera);
		queue.end_post_process(gl, &mut meshes.renderer, self.output.get_framebuffer(), [0, 0, SIZE, SIZE]);
		self.output.bind(gl);
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			gl.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}
}

//==============================================================================
/// 화소의 RGBA. (아래 줄부터)
//==============================================================================
fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
	let index = (y * SIZE as usize + x) * 4;
	[pixels[index], pixels[index + 1], pixels[index + 2], pixels[index + 3]]
}

//==============================================================================
/// 두 화면의 가장 큰 값 차이.
//==============================================================================
fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
	first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value)).max().unwrap_or(0)
}

//==============================================================================
/// 둘레 radius 안이 모두 덮인 화소에서 색 차이의 최댓값과 그 화소 수.
//==============================================================================
fn read_inner_difference(alpha_pixels: &[u8], opaque_pixels: &[u8], radius: i32) -> (u8, usize) {
	let mut maximum_difference = 0;
	let mut pixel_count = 0;
	for y in radius..SIZE - radius {
		for x in radius..SIZE - radius {
			let is_inner = (-radius..=radius).all(|offset_y| (-radius..=radius).all(|offset_x| read_pixel(alpha_pixels, (x + offset_x) as usize, (y + offset_y) as usize)[3] == 255));
			if is_inner {
				pixel_count += 1;
				let first = read_pixel(alpha_pixels, x as usize, y as usize);
				let second = read_pixel(opaque_pixels, x as usize, y as usize);
				maximum_difference = maximum_difference.max(read_maximum_difference(&first, &second));
			}
		}
	}
	(maximum_difference, pixel_count)
}

//==============================================================================
/// 판 둘레의 가장자리 화소를 알파로 나눈 색과 판 가운데 색의 차이와 화소 수. (8 비트 반올림이 나눗셈으로 커지는 몫 1.5 x 255 / 알파 를 뺀 것의 최댓값)
//==============================================================================
fn read_edge_error(pixels: &[u8]) -> (f64, usize) {
	let inner = read_pixel(pixels, 70, 25);
	let mut maximum_error = 0.0f64;
	let mut edge_count = 0;
	for y in 8..44 {
		for x in 54..88 {
			let pixel = read_pixel(pixels, x, y);
			if pixel[3] >= 16 && pixel[3] < 255 {
				edge_count += 1;
				let alpha = pixel[3] as f64;
				for channel in 0..3 {
					maximum_error = maximum_error.max((pixel[channel] as f64 * 255.0 / alpha - inner[channel] as f64).abs() - 1.5 * 255.0 / alpha);
				}
			}
		}
	}
	(maximum_error, edge_count)
}

//==============================================================================
/// 빨강과 파랑을 바꾸고 검정을 들어 올린 2 x 2 x 2 색 표를 건다.
//==============================================================================
fn apply_color_lookup(gl: &GlContext, post_process: &mut PostProcessStack) {
	let mut data = Vec::new();
	for index in 0..8 {
		data.push(0.1 + 0.9 * ((index >> 2) & 1) as f32);
		data.push(0.1 + 0.9 * ((index >> 1) & 1) as f32);
		data.push(0.1 + 0.9 * (index & 1) as f32);
	}
	let color_lookup = ColorLookup { size: 2, data, domain_minimum: [0.0; 3], domain_maximum: [1.0; 3], title: None };
	let texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("색 표 텍스처");
	post_process.set_color_lookup(Some(texture), 0.7, None).expect("색 표");
}

//==============================================================================
/// 노출, 색 보정, 가장자리 어둡게.
//==============================================================================
fn apply_grade(_gl: &GlContext, post_process: &mut PostProcessStack) {
	post_process.set_exposure(1.3);
	post_process.set_color_grade(1.2, 0.8, [1.0, 0.9, 0.8], 0.3, [0.2, 0.25, 0.35], 0.3);
	post_process.set_vignette(0.4);
}

//==============================================================================
/// 꼴 목록.
//==============================================================================
fn read_case_list() -> Vec<CaseOptions> {
	let multisample_options = PostProcessStackOptions { sample_count: 4, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() };
	let plain_options = PostProcessStackOptions { sample_count: 0, ..multisample_options };
	let create_case = |name: &'static str, options: PostProcessStackOptions, inner_radius: i32, is_lightless: bool, apply: fn(&GlContext, &mut PostProcessStack)| CaseOptions { name, options, inner_radius, is_lightless, is_screen_outline_drawn: false, is_ball_after_post_process: false, apply };
	vec![
		create_case("기본", multisample_options, 1, false, |_gl, _post_process| {}),
		create_case("색 보정", multisample_options, 1, true, |gl, post_process| {
			apply_grade(gl, post_process);
			post_process.set_vignette(0.0);
			post_process.set_bloom(false, 0.0, 0.9, 1.6);
		}),
		create_case("색 보정과 블룸과 가장자리 어둡게", multisample_options, 1, false, apply_grade),
		create_case("FXAA 와 샤픈", plain_options, 5, true, |_gl, post_process| {
			post_process.set_fxaa(true, 0.5);
			post_process.set_bloom(false, 0.0, 0.9, 1.6);
		}),
		create_case("다단 블룸과 글레어", multisample_options, 1, false, |gl, post_process| {
			post_process.set_bloom_levels(gl, 3, 0.8, 0.25).expect("다단 블룸");
			post_process.set_glare(GlareSettings { is_enabled: true, strength: 1.0, ..GlareSettings::default() });
		}),
		CaseOptions {
			is_screen_outline_drawn: true,
			..create_case("바깥선과 모서리 어둠과 FXAA", PostProcessStackOptions { depth_bits: 24, ..plain_options }, 5, false, |_gl, post_process| {
				post_process.set_ambient_occlusion(true, 0.8, 0.5, 0.5, 0.0);
				post_process.set_fxaa(true, 0.0);
			})
		},
		CaseOptions { is_ball_after_post_process: true, ..create_case("후처리 뒤 그리기", multisample_options, 1, false, |_gl, _post_process| {}) },
		CaseOptions {
			is_ball_after_post_process: true,
			..create_case("후처리 뒤 그리기와 FXAA", plain_options, 5, false, |_gl, post_process| {
				post_process.set_fxaa(true, 0.0);
			})
		},
		create_case("해상도 배율", multisample_options, 2, true, |gl, post_process| {
			post_process.set_resolution_scale(gl, 0.5).expect("해상도 배율");
			post_process.set_bloom(false, 0.0, 0.9, 1.6);
		}),
		create_case("LDR 과 색 표", PostProcessStackOptions { use_float_color: false, ..multisample_options }, 1, true, |gl, post_process| {
			apply_color_lookup(gl, post_process);
			post_process.set_bloom(false, 0.0, 0.9, 1.6);
		}),
		create_case("neutral 곡선과 색 표", multisample_options, 1, false, |gl, post_process| {
			post_process.set_tone_mapping(ToneMapping::Neutral, None);
			apply_color_lookup(gl, post_process);
		}),
		create_case("선형 색 공간과 hable", PostProcessStackOptions { color_space: ColorSpace::Linear, ..multisample_options }, 1, false, |_gl, post_process| {
			post_process.set_tone_mapping(ToneMapping::Hable, None);
		}),
	]
}

//==============================================================================
/// 꼴마다 끈 것과 켠 것, 가장자리, 빈 곳, 칠한 화면에 얹기, 바탕 알파, 정한 자리의 색.
//==============================================================================
#[test]
fn alpha_output_keeps_color_and_coverage() {
	let mut scene = TestScene::new();
	for (case_options, (probe_name, probe_color_list)) in read_case_list().into_iter().zip(PROBE_TABLE) {
		let name = case_options.name;
		assert_eq!(name, probe_name);
		let (is_outlined, is_after) = (case_options.is_screen_outline_drawn, case_options.is_ball_after_post_process);
		let mut post_process = PostProcessStack::new_with_options(scene.graphic.get_tracked_gl(), SIZE, SIZE, case_options.options).expect("후처리");
		(case_options.apply)(scene.graphic.get_tracked_gl(), &mut post_process);
		assert_eq!((post_process.is_alpha_output_enabled(), post_process.get_background_alpha()), (false, 0.0), "{}: 처음은 꺼짐", name);
		let opaque_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.0; 3], [0.0; 4]);
		assert!(opaque_pixels.chunks(4).all(|pixel| pixel[3] == 255), "{}: 끄면 알파가 모두 255", name);
		post_process.set_alpha_output(true, 0.0);
		let alpha_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.0; 3], [0.0; 4]);
		assert!(!unsafe { scene.graphic.get_tracked_gl().is_enabled(glow::BLEND) }, "{}: 끝나면 섞기가 꺼져 있음", name);
		let (inner_difference, inner_count) = read_inner_difference(&alpha_pixels, &opaque_pixels, case_options.inner_radius);
		assert!(inner_count > 200 && inner_difference == 0, "{}: 물체 안은 끈 것과 같은 색 (화소 {}, 차이 {})", name, inner_count, inner_difference);
		for (x, y) in [(29, 32), (72, 72), (70, 25), (22, 77)] {
			assert_eq!(read_pixel(&alpha_pixels, x, y)[3], 255, "{}: 물체 안의 알파 255 ({}, {})", name, x, y);
		}
		if case_options.is_lightless {
			let mut empty_count = 0;
			for (index, pixel) in alpha_pixels.chunks(4).enumerate() {
				let brightest = pixel[0].max(pixel[1]).max(pixel[2]);
				if pixel[3] == 0 {
					empty_count += 1;
					assert_eq!(brightest, 0, "{}: 빛이 없으면 빈 곳은 색도 0", name);
				}
				// 빛나는 상자는 밝기가 1 을 넘어 가장자리에도 빛이 남으므로 뺀다.
				let is_lamp = index % SIZE as usize > 56 && index / SIZE as usize > 56;
				assert!(is_lamp || brightest as i32 <= pixel[3] as i32 + 1, "{}: 색이 알파를 넘지 않음 {:?}", name, pixel);
			}
			assert!(empty_count > 4000, "{}: 빈 곳 {}", name, empty_count);
			let (edge_error, edge_count) = read_edge_error(&alpha_pixels);
			assert!(edge_count > 40 && edge_error <= 1.0, "{}: 가장자리를 알파로 나누면 판의 색 (화소 {}, 넘는 차이 {})", name, edge_count, edge_error);
		}
		else {
			let halo = read_pixel(&alpha_pixels, 72, 82);
			assert!(halo[3] == 0 && halo[0].max(halo[1]).max(halo[2]) > 0, "{}: 빛나는 상자 둘레의 빈 곳에 알파 0 인 빛 {:?}", name, halo);
		}
		let color_list = PROBE_POSITION_LIST.map(|(x, y)| read_pixel(&alpha_pixels, x, y));
		println!("{}: {:?}", name, color_list);
		assert_eq!(color_list[0], [0; 4], "{}: 먼 구석은 알파와 색이 0", name);
		for (color, expected_color) in color_list.iter().zip(probe_color_list) {
			assert!(read_maximum_difference(color, &expected_color) <= 2, "{}: 정한 자리의 색 {:?} (기대 {:?})", name, color_list, probe_color_list);
		}

		// 칠한 화면에 바로 내기. (미리 곱한 알파로 얹은 것과 같다)
		let over_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.0; 3], [64.0 / 255.0, 96.0 / 255.0, 128.0 / 255.0, 1.0]);
		let mut over_error = 0.0f64;
		for (over_pixel, alpha_pixel) in over_pixels.chunks(4).zip(alpha_pixels.chunks(4)) {
			for (channel, background) in [64.0, 96.0, 128.0, 255.0].into_iter().enumerate() {
				let expected = (alpha_pixel[channel] as f64 + background * (1.0 - alpha_pixel[3] as f64 / 255.0)).min(255.0);
				over_error = over_error.max((over_pixel[channel] as f64 - expected).abs());
			}
		}
		assert!(over_error <= 1.5, "{}: 칠한 화면에 얹으면 바탕이 비침 (차이 {})", name, over_error);

		// 바탕 알파와 다시 끄기.
		post_process.set_alpha_output(true, 1.0);
		assert_eq!(post_process.get_background_alpha(), 1.0);
		let solid_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.1, 0.2, 0.3], [0.0; 4]);
		post_process.set_alpha_output(false, 0.0);
		let background_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.1, 0.2, 0.3], [0.0; 4]);
		let solid_difference = read_maximum_difference(&solid_pixels, &background_pixels);
		assert!(solid_difference == 0 || (case_options.options.sample_count != 4 && solid_difference <= 1), "{}: 바탕 알파 1 은 끈 것과 같음 (차이 {})", name, solid_difference);
		let restored_pixels = scene.draw_frame(&mut post_process, is_outlined, is_after, [0.0; 3], [0.0; 4]);
		assert_eq!(read_maximum_difference(&restored_pixels, &opaque_pixels), 0, "{}: 다시 끄면 처음 끈 그림과 바이트까지 같음", name);
		post_process.destroy(scene.graphic.get_tracked_gl());
	}
	assert_eq!(unsafe { scene.graphic.get_tracked_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
}

//==============================================================================
/// 바탕 알파 0.5, 검은 상자의 윤곽, 구운 그림.
//==============================================================================
#[test]
fn alpha_output_background_and_bake() {
	let mut scene = TestScene::new();
	let multisample_options = PostProcessStackOptions { sample_count: 4, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() };

	// 바탕 알파 0.5. (바탕 색을 톤매핑한 뒤 알파를 곱한다)
	let mut post_process = PostProcessStack::new_with_options(scene.graphic.get_tracked_gl(), SIZE, SIZE, multisample_options).expect("후처리");
	let opaque_corner = read_pixel(&scene.draw_frame(&mut post_process, false, false, [0.1, 0.2, 0.3], [0.0; 4]), 1, 1);
	post_process.set_alpha_output(true, 0.5);
	let half_corner = read_pixel(&scene.draw_frame(&mut post_process, false, false, [0.1, 0.2, 0.3], [0.0; 4]), 1, 1);
	assert!(half_corner[3] == 128 && (0..3).all(|channel| (half_corner[channel] as f64 - opaque_corner[channel] as f64 * 0.5).abs() <= 1.0), "바탕 알파 0.5 {:?} (끈 것 {:?})", half_corner, opaque_corner);
	post_process.set_alpha_output(true, 7.0);
	assert_eq!(post_process.get_background_alpha(), 1.0, "바탕 알파는 0 ~ 1 로 자름");
	post_process.destroy(scene.graphic.get_tracked_gl());

	// 검은 상자의 윤곽. (멀티샘플 없이 FXAA 만, 색이 검어도 알파의 계단이 풀린다)
	let mut partial_count_list = Vec::new();
	for is_fxaa_enabled in [false, true] {
		let mut post_process = PostProcessStack::new_with_options(scene.graphic.get_tracked_gl(), SIZE, SIZE, PostProcessStackOptions { sample_count: 0, ..multisample_options }).expect("후처리");
		post_process.set_bloom(false, 0.0, 0.9, 1.6);
		post_process.set_fxaa(is_fxaa_enabled, 0.0);
		post_process.set_alpha_output(true, 0.0);
		let pixels = scene.draw_frame(&mut post_process, false, false, [0.0; 3], [0.0; 4]);
		post_process.destroy(scene.graphic.get_tracked_gl());
		partial_count_list.push((64..92).flat_map(|y| (8..38).map(move |x| (x, y))).filter(|(x, y)| (1..255).contains(&read_pixel(&pixels, *x, *y)[3])).count());
	}
	assert!(partial_count_list[0] == 0 && partial_count_list[1] > 20, "검은 윤곽의 알파도 FXAA 가 품 {:?}", partial_count_list);

	// 구운 그림. (빈 곳이 비친다, 끄면 비치지 않는다)
	let mut post_process = PostProcessStack::new_with_options(scene.graphic.get_tracked_gl(), SIZE, SIZE, multisample_options).expect("후처리");
	post_process.set_bloom(false, 0.0, 0.9, 1.6);
	let mut baked_list = Vec::new();
	for is_alpha_output_enabled in [false, true] {
		post_process.set_alpha_output(is_alpha_output_enabled, 0.0);
		let meshes = &mut scene.gamma_meshes;
		let camera = &scene.camera;
		let image = RenderTarget::bake_image(&mut scene.graphic, SIZE, SIZE, None, |gl| {
			let output_framebuffer = unsafe { gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) };
			meshes.renderer.set_hdr_output(post_process.get_use_float_color());
			post_process.begin(gl, [0.0; 3]);
			meshes.renderer.begin_frame_with_camera(gl, camera);
			meshes.renderer.draw_mesh(gl, &meshes.plate, &Matrix4::create_identity(), ToonDrawOptions::default());
			meshes.renderer.end_frame(gl);
			post_process.end(gl, output_framebuffer, [0, 0, SIZE, SIZE]);
		})
		.expect("구운 그림");
		let pixels = image.get_pixels();
		baked_list.push([read_pixel(&pixels, 2, 2), read_pixel(&pixels, 48, 48)]);
	}
	assert_eq!(baked_list[0][0], [0, 0, 0, 255], "끄고 구우면 빈 곳이 검정");
	assert_eq!(baked_list[1][0], [0; 4], "켜고 구우면 빈 곳이 비침");
	assert!(baked_list[1][1][3] == 255 && baked_list[1][1] == baked_list[0][1], "구운 물체 색이 같음 {:?}", baked_list);
	post_process.destroy(scene.graphic.get_tracked_gl());
	assert_eq!(unsafe { scene.graphic.get_tracked_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
}
