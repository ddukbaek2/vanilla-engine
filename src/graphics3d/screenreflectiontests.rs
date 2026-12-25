//==============================================================================
//! 후처리의 화면 공간 반사(PostProcessStack::set_screen_reflection) 시험. (원본 tests/graphics3d/screenreflectionchrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 128 x 128 판에 빛을 받지 않는 색 상자와 거울 바닥을 LDR 길로 그려 화소로 잰다.
//! - 손셈: 카메라가 높이 1 에서 수평을 보고(화각의 반의 탄젠트 0.5) 바닥이 y = 0 이면, 점 (x, y, z) 의 거울상은 (x, -y, z) 를 그대로 투영한 자리에 비친다. 앞면이 거리 4 인 너비 1, 높이 1 의 상자는 화면 x 48 ~ 80, 아래 32 줄에 비친다.
//! - 끔: 기본 설정, 켰다 끔, 길이 0, 반사하는 그리기 없음, 세기 0 이 바이트까지 같다.
//! - 자리와 세기: 상자의 색이 그 자리에만 비치고, 세기 0, 0.5, 1 이 손셈과 같다. 화면 끝에서는 smoothstep 만큼 옅어지고, 광선 길이의 반부터 옅어진다. 계단 수를 주면 밝기가 그 단 수로 끊긴다.
//! - 닿은 선과 윤곽: 상자가 바닥에 닿는 선에 다른 색 줄이 남지 않고(멀티샘플 4 와 0), 줄인 판에서 걸어도 비친 윤곽이 온 해상도의 화소를 따른다.
//! - 두께: 앞에 뜬 판의 뒤로 지나가는 광선은 두께 밖이면 맞지 않고, 두께를 크게 주면 맞는다.
//! - LitMaterial: 금속과 거칠기로 정한 반사율과 덮는 몫이 식과 같다. 비친 자리에서는 환경 반사가 빠지고 확산 빛이 남아 두 번 비치지 않는다. 거칠면 흐리고, maximum_roughness 에서 사라진다.
//! - LitMaterial 의 텍스처: 고른 텍스처는 같은 값의 팩터와 같다. 거칠기, 금속, 바탕색 텍스처가 반씩 다르면 반씩 다르게 비치고, 거칠어 비추지 않는 쪽은 켜지 않은 화면과 같다. 세기를 준 그리기는 흐림만 따른다. 같은 모형도 재질마다 제 텍스처를 읽는다.
//! - 함께 켠 것: 비치는 그리기, 후처리 뒤 그리기, 판에 없는 앞의 것, 화면 바깥선, 안개, 라이트맵, 알파 출력, 스텐실이 있는 판, 멀티샘플, 해상도 배율, 화면 사각형, 카메라 상대 렌더링, 직교 투영, 인스턴스, LOD 교차 페이드.
//! - 미리 지으면 첫 프레임에 새로 짓는 프로그램이 없다. 노멀과 깊이의 판이 없으면 그리지 않고 한 번만 알린다. 품질 항목 셋을 따른다. GL 상태가 돌아오고 GL 오류가 없다.
//! - 두 엔진이 같은 값을 내는지는 빛을 받는 장면(HDR, ACES)의 정한 자리 색을 표(PROBE_TABLE)와 견준다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::{create_box_geometry, create_sphere_geometry, Camera3D, DepthRimSettings, DrawQueue3D, DrawStage3D, EnvironmentMap, EnvironmentMapOptions, Lightmap, LitMaterial, LitMaterialOptions, MeshBuilder, OutlineWidthUnit, PostProcessStack, PostProcessStackOptions, PostProcessStackPrewarmOptions, ScreenOutline, ScreenReflectionSettings, ToneMapping, ToonBlendMode, ToonDrawOptions, ToonGeometry, ToonInstance, ToonMesh, ToonPartOptions, ToonRenderer, Vector3};
use std::rc::Rc;

/// 판 한 변. (픽셀)
const SIZE: usize = 128;
/// 상자와 바닥의 색.
const BOX: [f64; 3] = [204.0, 102.0, 0.0];
const FLOOR: [f64; 3] = [0.0, 0.0, 204.0];
/// 온 해상도의 거울.
const MIRROR: ScreenReflectionSettings = ScreenReflectionSettings { is_enabled: true, resolution_scale: 1.0, maximum_steps: 64, thickness: 0.1, maximum_distance: 10.0, quantize_steps: 0, edge_fade: 0.1, maximum_roughness: 0.6 };
/// 정한 자리. (바닥에 비친 상자의 앞면, 그 왼쪽 끝 가까이, 바닥에 비친 금속 공 둘, 비친 것이 없는 바닥, 금속 공에 비친 바닥, 아래 줄부터)
const PROBE_POSITION_LIST: [(usize, usize); 6] = [(44, 36), (34, 40), (84, 36), (84, 28), (110, 20), (84, 56)];
/// 정한 자리의 색. (꼴마다, 원본 시험의 PROBE_TABLE 과 같은 표)
const PROBE_TABLE: [(&str, [[u8; 4]; 6]); 5] = [
	("온 해상도", [[218, 165, 128, 255], [218, 165, 128, 255], [166, 160, 155, 255], [174, 170, 165, 255], [110, 140, 170, 255], [111, 125, 122, 255]]),
	("기본값", [[218, 165, 128, 255], [218, 165, 128, 255], [166, 160, 155, 255], [174, 170, 165, 255], [110, 140, 170, 255], [111, 125, 122, 255]]),
	("계단 6", [[222, 170, 131, 255], [222, 170, 131, 255], [174, 167, 160, 255], [172, 168, 163, 255], [110, 140, 170, 255], [108, 122, 119, 255]]),
	("Lit 바닥", [[182, 131, 116, 255], [185, 133, 117, 255], [120, 127, 136, 255], [123, 132, 142, 255], [55, 83, 117, 255], [56, 72, 76, 255]]),
	("Lit 바닥과 안개", [[185, 137, 124, 255], [190, 145, 131, 255], [129, 138, 148, 255], [127, 137, 148, 255], [55, 83, 118, 255], [93, 99, 94, 255]]),
];

//==============================================================================
/// 창 없는 컨텍스트. (전역 GL 상태 셈에 붙인다)
//==============================================================================
fn create_context() -> Rc<glow::Context> {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	glow_context
}

//==============================================================================
/// 그리는 데 쓰는 것 묶음. (상자와 바닥 모형, 수평을 보는 카메라, 출력 판)
//==============================================================================
struct MirrorScene {
	renderer: ToonRenderer,
	cube: ToonMesh,
	floor: ToonMesh,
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
/// 바닥의 자리. (윗면이 y = 0)
//==============================================================================
fn read_floor_matrix() -> Matrix4 {
	read_placement(0.0, -0.5, 0.0, [40.0, 1.0, 40.0])
}

//==============================================================================
/// 상자의 자리. (앞면이 z = 0, 바닥에 선 너비와 높이 1)
//==============================================================================
fn read_box_matrix() -> Matrix4 {
	read_placement(0.0, 0.5, -0.5, [1.0; 3])
}

//==============================================================================
/// 한 색 모형.
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, color: &str, is_unlit: bool) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions { has_outline: false, is_unlit, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 화각의 반의 탄젠트가 0.5 인 원근 카메라.
//==============================================================================
fn create_camera(eye: [f64; 3], target: [f64; 3]) -> Camera3D {
	let mut camera = Camera3D::new();
	camera.set_perspective(2.0 * 0.5f64.atan(), 0.1, 100.0);
	camera.set_aspect_ratio(1.0);
	camera.look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(target[0], target[1], target[2]), Vector3::create(0.0, 1.0, 0.0));
	camera
}

//==============================================================================
/// 블룸을 끈 후처리.
//==============================================================================
fn create_post_process(gl: &GlContext, options: PostProcessStackOptions) -> PostProcessStack {
	let mut post_process = PostProcessStack::new_with_options(gl, SIZE as i32, SIZE as i32, options).expect("후처리");
	post_process.set_bloom(false, 0.0, 1.0, 2.0);
	post_process
}

//==============================================================================
/// LDR 길의 후처리 옵션.
//==============================================================================
fn read_ldr_options() -> PostProcessStackOptions {
	PostProcessStackOptions { use_float_color: false, depth_bits: 24, ..PostProcessStackOptions::default() }
}

//==============================================================================
/// 세기를 준 꼴.
//==============================================================================
fn read_mirror_options(strength: f64) -> ToonDrawOptions<'static> {
	ToonDrawOptions { screen_reflection: Some(strength), ..ToonDrawOptions::default() }
}

impl MirrorScene {
	//==============================================================================
	/// 렌더러, 모형, 출력 판 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> MirrorScene {
		let renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let cube = create_mesh(gl, &renderer, &create_box_geometry(1.0, 1.0, 1.0), "#cc6600", true);
		let floor = create_mesh(gl, &renderer, &create_box_geometry(1.0, 1.0, 1.0), "#0000cc", true);
		let output = RenderTarget::new(gl, SIZE as i32, SIZE as i32, false, None).expect("출력 판");
		MirrorScene { renderer, cube, floor, camera: create_camera([0.0, 1.0, 4.0], [0.0, 1.0, 0.0]), output }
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
/// 거울 바닥과 상자를 그린 화소.
//==============================================================================
fn draw_mirror(gl: &GlContext, scene: &mut MirrorScene, post_process: &mut PostProcessStack, floor_options: ToonDrawOptions) -> Vec<u8> {
	let camera = scene.camera.clone();
	draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.floor, &read_floor_matrix(), floor_options);
		queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	});
	scene.read_output_pixels(gl)
}

//==============================================================================
/// 화소 하나.
//==============================================================================
fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
	let index = (y * SIZE + x) * 4;
	[pixels[index], pixels[index + 1], pixels[index + 2], pixels[index + 3]]
}

//==============================================================================
/// 색이 채널마다 tolerance 안인지.
//==============================================================================
fn is_near(pixel: [u8; 4], color: [f64; 3], tolerance: f64) -> bool {
	color.iter().zip(pixel).all(|(value, channel)| (value - channel as f64).abs() <= tolerance)
}

//==============================================================================
/// 두 색 섞기.
//==============================================================================
fn mix_color(first: [f64; 3], second: [f64; 3], ratio: f64) -> [f64; 3] {
	std::array::from_fn(|channel| first[channel] + (second[channel] - first[channel]) * ratio)
}

//==============================================================================
/// GLSL smoothstep.
//==============================================================================
fn read_smoothstep(minimum: f64, maximum: f64, value: f64) -> f64 {
	let ratio = ((value - minimum) / (maximum - minimum)).clamp(0.0, 1.0);
	ratio * ratio * (3.0 - 2.0 * ratio)
}

//==============================================================================
/// 사각형 안에서 빨강이 바닥보다 오른 화소 수. (바닥에 무엇이 비친 화소, 왼쪽, 아래, 오른쪽, 위)
//==============================================================================
fn read_red_count(pixels: &[u8], left: usize, bottom: usize, right: usize, top: usize) -> usize {
	(bottom..top).map(|y| (left..right).filter(|x| pixels[(y * SIZE + x) * 4] > 2).count()).sum()
}

//==============================================================================
/// 색이 tolerance 보다 다른 화소 수.
//==============================================================================
fn read_different_count(first: &[u8], second: &[u8], tolerance: u8) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(first_pixel, second_pixel)| (0..3).any(|channel| first_pixel[channel].abs_diff(second_pixel[channel]) > tolerance)).count()
}

//==============================================================================
/// 화소 줄 y 에 보이는 바닥까지의 수평 거리. (카메라 높이 1)
//==============================================================================
fn read_floor_distance(y: usize) -> f64 {
	-1.0 / (((y as f64 + 0.5) / 64.0 - 1.0) * 0.5)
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
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	assert_eq!((post_process.get_screen_reflection(), post_process.is_screen_reflection_enabled()), (ScreenReflectionSettings::default(), false), "처음 값");
	let off_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	assert_eq!(read_red_count(&off_pixels, 0, 0, SIZE, 32), 0, "끄면 비친 것이 없음");
	post_process.set_screen_reflection(&MIRROR);
	assert!(post_process.is_screen_reflection_enabled(), "켜면 켜짐");
	assert!(read_red_count(&draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0)), 0, 0, SIZE, 32) > 800, "켜면 비침");
	for (name, settings, floor_options) in [("기본", ScreenReflectionSettings::default(), read_mirror_options(1.0)), ("켰다 끔", ScreenReflectionSettings { is_enabled: false, ..MIRROR }, read_mirror_options(1.0)), ("길이 0", ScreenReflectionSettings { maximum_distance: 0.0, ..MIRROR }, read_mirror_options(1.0)), ("반사하는 그리기 없음", MIRROR, ToonDrawOptions::default()), ("세기 0", MIRROR, read_mirror_options(0.0))] {
		post_process.set_screen_reflection(&settings);
		assert!(draw_mirror(gl, &mut scene, &mut post_process, floor_options) == off_pixels, "끔 ({}) 이 바이트까지 같음", name);
	}
	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, resolution_scale: 9.0, maximum_steps: 1000, thickness: -1.0, maximum_distance: -1.0, quantize_steps: -2, edge_fade: 3.0, maximum_roughness: 2.0 });
	assert_eq!(post_process.get_screen_reflection(), ScreenReflectionSettings { is_enabled: true, resolution_scale: 1.0, maximum_steps: 256, thickness: 0.0, maximum_distance: 0.0, quantize_steps: 0, edge_fade: 0.5, maximum_roughness: 1.0 }, "값 다듬기");
	post_process.set_screen_reflection(&ScreenReflectionSettings { resolution_scale: f64::NAN, thickness: f64::INFINITY, edge_fade: f64::NAN, ..ScreenReflectionSettings::default() });
	assert_eq!(post_process.get_screen_reflection(), ScreenReflectionSettings::default(), "수가 아닌 칸은 기본값");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 상자가 손으로 셈한 자리에만 비치고, 세기와 계단 수와 옅어짐이 손셈과 같다.
//==============================================================================
#[test]
fn box_reflects_at_computed_place() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	for resolution_scale in [1.0, 0.5] {
		post_process.set_screen_reflection(&ScreenReflectionSettings { resolution_scale, ..MIRROR });
		let pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
		let inside_count: usize = (2..30).map(|y| (50..78).filter(|x| is_near(read_pixel(&pixels, *x, y), BOX, 1.0)).count()).sum();
		let outside_count: usize = (0..58usize).map(|y| (0..SIZE).filter(|x| (if y < 32 { *x < 46 || *x >= 82 } else { *x < 47 || *x >= 81 }) && !is_near(read_pixel(&pixels, *x, y), FLOOR, 1.0)).count()).sum();
		assert_eq!(inside_count, 28 * 28, "셈한 자리에 상자 색 (배율 {})", resolution_scale);
		assert_eq!(outside_count, 0, "그 밖의 바닥에는 없음 (배율 {})", resolution_scale);
		let width = (0..SIZE).filter(|x| read_pixel(&pixels, *x, 16)[0] > 102).count();
		assert!(width.abs_diff(32) <= 2, "비친 너비 32 (배율 {}, {})", resolution_scale, width);
	}
	post_process.set_screen_reflection(&MIRROR);
	for strength in [0.25, 0.5, 1.0f64] {
		let pixel = read_pixel(&draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(strength)), 64, 12);
		let expected = mix_color(FLOOR, BOX, (strength * 255.0).round() / 255.0);
		println!("세기 {}: {:?}, 손셈 {:?}", strength, pixel, expected);
		assert!(is_near(pixel, expected, 1.0), "세기 {} ({:?}, 손셈 {:?})", strength, pixel, expected);
	}
	// 계단 수. (밝기 0.456 이 네 단에서 0.5)
	post_process.set_screen_reflection(&ScreenReflectionSettings { quantize_steps: 4, ..MIRROR });
	let luminance = (0.2126 * BOX[0] + 0.7152 * BOX[1]) / 255.0;
	let quantized = BOX.map(|value| value * (luminance * 4.0 + 0.5).floor() / 4.0 / luminance);
	let quantized_pixel = read_pixel(&draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0)), 64, 12);
	assert!(is_near(quantized_pixel, quantized, 1.0), "계단 수 4 ({:?}, 손셈 {:?})", quantized_pixel, quantized);
	// 밝기가 이어진 벽은 계단 수만큼의 밝기만 남는다.
	let shade_mesh_list: Vec<ToonMesh> = (0..32).map(|index| create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), &format!("#{0:02x}{0:02x}{0:02x}", index * 8), true)).collect();
	let camera = scene.camera.clone();
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
		for (index, shade_mesh) in shade_mesh_list.iter().enumerate() {
			queue.add_mesh(shade_mesh, &read_placement(-1.55 + index as f64 * 0.1, 0.5, -0.5, [0.1, 1.0, 1.0]), ToonDrawOptions::default());
		}
	});
	let shade_pixels = scene.read_output_pixels(gl);
	let shade_list: Vec<f64> = (16..112).map(|x| read_pixel(&shade_pixels, x, 12)).filter(|pixel| pixel[0] == pixel[2]).map(|pixel| pixel[0] as f64 / 255.0 * 4.0).collect();
	assert!(shade_list.iter().all(|shade| (shade - shade.round()).abs() <= 0.05) && (0..=4).all(|value| shade_list.iter().any(|shade| (shade - value as f64).abs() <= 0.05)), "이어진 밝기가 다섯 값으로 끊김 ({:?})", shade_list);
	// 화면 끝.
	let wall_matrix = read_placement(0.0, 0.5, -0.5, [30.0, 1.0, 1.0]);
	let mut draw_wall = |post_process: &mut PostProcessStack| {
		draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
			queue.add_mesh(&scene.cube, &wall_matrix, ToonDrawOptions::default());
		});
		scene.read_output_pixels(gl)
	};
	post_process.set_screen_reflection(&MIRROR);
	let wall_pixels = draw_wall(&mut post_process);
	for x in [1usize, 4, 8, 12, 20, 64, 116, 123, 126] {
		let coordinate = (x as f64 + 0.5) / SIZE as f64;
		let expected = mix_color(FLOOR, BOX, read_smoothstep(0.0, 0.1, coordinate.min(1.0 - coordinate)));
		assert!(is_near(read_pixel(&wall_pixels, x, 12), expected, 2.0), "화면 끝에서 옅어짐 (열 {}, {:?}, 손셈 {:?})", x, read_pixel(&wall_pixels, x, 12), expected);
	}
	post_process.set_screen_reflection(&ScreenReflectionSettings { edge_fade: 0.0, ..MIRROR });
	let sharp_pixels = draw_wall(&mut post_process);
	assert!(is_near(read_pixel(&sharp_pixels, 0, 12), BOX, 1.0) && is_near(read_pixel(&sharp_pixels, SIZE - 1, 12), BOX, 1.0), "옅어짐 0 이면 끝까지 비침");
	// 광선 길이와 걸음 수.
	post_process.set_screen_reflection(&ScreenReflectionSettings { maximum_distance: 3.0, ..MIRROR });
	let distance_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	for y in [2usize, 8, 14, 20, 28] {
		let floor_distance = read_floor_distance(y);
		let hit_distance = (4.0 - floor_distance) * (1.0 + 1.0 / (floor_distance * floor_distance)).sqrt();
		let expected = mix_color(FLOOR, BOX, 1.0 - read_smoothstep(0.5, 1.0, hit_distance / 3.0));
		assert!(is_near(read_pixel(&distance_pixels, 64, y), expected, 4.0), "광선 길이에서 옅어짐 (줄 {}, {:?}, 손셈 {:?})", y, read_pixel(&distance_pixels, 64, y), expected);
	}
	post_process.set_screen_reflection(&ScreenReflectionSettings { maximum_steps: 8, ..MIRROR });
	let few_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	assert!(is_near(read_pixel(&few_pixels, 64, 12), BOX, 1.0) && is_near(read_pixel(&few_pixels, 40, 12), FLOOR, 1.0), "걸음 8 에서도 상자가 비침");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 상자가 바닥에 닿는 선에 다른 색 줄이 남지 않고, 비친 윤곽이 화소를 따른다. (비스듬히 돌린 상자, 닿는 선과 비친 모서리가 화소 사이를 지난다)
//==============================================================================
#[test]
fn contact_lines_and_outlines_follow_pixels() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let white = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#ffffff", false);
	let mut turned_matrix = Matrix4::create_translation(0.0, 0.5, -0.5);
	turned_matrix.multiply(&Matrix4::create_rotation_y(0.35));
	let environment_map = create_solid_environment(gl, [200, 200, 200, 255]);
	let draw_turned = |scene: &mut MirrorScene, sample_count: i32, resolution_scale: f64, floor_options: &ToonDrawOptions| {
		let mut post_process = create_post_process(gl, PostProcessStackOptions { sample_count, ..read_ldr_options() });
		post_process.set_screen_reflection(&ScreenReflectionSettings { resolution_scale, ..MIRROR });
		let MirrorScene { renderer, cube, floor, camera, output } = scene;
		let floor = if floor_options.mesh_material.is_some() { &white } else { &*floor };
		draw_frame(gl, renderer, output, &mut post_process, None, camera, [0.0; 3], |queue| {
			queue.add_mesh(floor, &read_floor_matrix(), floor_options.clone());
			queue.add_mesh(cube, &turned_matrix, ToonDrawOptions::default());
		});
		post_process.destroy(gl);
		scene.read_output_pixels(gl)
	};
	// 위아래 두 화소 떨어진 색의 사이를 벗어난 만큼의 가장 큰 값. (상자의 두 모퉁이 사이 아랫변 둘레, 두 면이 섞인 화소는 사이에 있다)
	let read_line_excess = |pixels: &[u8]| {
		let mut largest = 0i32;
		for y in 26..40 {
			for x in 50..80 {
				let (color, above, below) = (read_pixel(pixels, x, y), read_pixel(pixels, x, y + 2), read_pixel(pixels, x, y - 2));
				for channel in 0..3 {
					largest = largest.max(color[channel] as i32 - above[channel].max(below[channel]) as i32).max(above[channel].min(below[channel]) as i32 - color[channel] as i32);
				}
			}
		}
		largest
	};
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(Some(&environment_map));
	scene.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let steel = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.8; 3], metallic_factor: 1.0, roughness_factor: 0.0, ..LitMaterialOptions::default() });
	let gloss = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.2; 3], metallic_factor: 0.0, roughness_factor: 0.0, ..LitMaterialOptions::default() });
	for (name, floor_options) in [("세기 0.5", read_mirror_options(0.5)), ("세기 1", read_mirror_options(1.0)), ("금속", ToonDrawOptions { mesh_material: Some(&steel), ..ToonDrawOptions::default() }), ("비금속", ToonDrawOptions { mesh_material: Some(&gloss), ..ToonDrawOptions::default() })] {
		for resolution_scale in [1.0, 0.5] {
			let excess_list = [4, 0].map(|sample_count| read_line_excess(&draw_turned(&mut scene, sample_count, resolution_scale, &floor_options)));
			println!("닿은 선이 둘레 색을 벗어난 값 ({}, 배율 {}, 멀티샘플 4 와 0): {:?}", name, resolution_scale, excess_list);
			assert!(excess_list.iter().all(|excess| *excess <= 8), "닿은 선에 다른 색 줄이 없음 ({}, 배율 {}, {:?})", name, resolution_scale, excess_list);
		}
	}
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(None);
	// 비친 윤곽. (줄인 판에서 걸어도 온 해상도로 걸은 것과 화소마다 같은 자리)
	let full_pixels = draw_turned(&mut scene, 0, 1.0, &read_mirror_options(1.0));
	for resolution_scale in [0.5, 0.25] {
		let count = read_different_count(&full_pixels, &draw_turned(&mut scene, 0, resolution_scale, &read_mirror_options(1.0)), 24);
		println!("온 해상도와 다른 화소 (배율 {}): {}", resolution_scale, count);
		assert!(count <= 24, "비친 윤곽이 칸이 아니라 화소를 따름 (배율 {}, 온 해상도와 다른 화소 {})", resolution_scale, count);
	}
	assert_no_gl_error(gl);
}

//==============================================================================
/// 앞에 뜬 판의 뒤로 지나가는 광선은 두께 밖이면 맞지 않는다. (거리 2 의 얇은 판이 화면 가운데를 가리고, 거리 6 의 바닥에서 떠난 광선이 그 뒤로 지나간다)
//==============================================================================
#[test]
fn rays_behind_objects_miss() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	let camera = scene.camera.clone();
	let mut read_plate = |thickness: f64| {
		post_process.set_screen_reflection(&ScreenReflectionSettings { maximum_distance: 40.0, thickness, ..MIRROR });
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
			queue.add_mesh(&scene.cube, &read_placement(0.0, 1.0, 1.95, [4.0, 0.2, 0.1]), ToonDrawOptions::default());
		});
		read_pixel(&scene.read_output_pixels(gl), 64, 42)
	};
	let thin_pixel = read_plate(0.1);
	assert!(is_near(thin_pixel, FLOOR, 1.0), "두께 밖이면 뒤로 지나감 ({:?})", thin_pixel);
	let thick_pixel = read_plate(100.0);
	assert!(is_near(thick_pixel, BOX, 24.0), "두께가 크면 맞음 ({:?})", thick_pixel);
	assert_no_gl_error(gl);
}

//==============================================================================
/// 같은 색의 여섯 면으로 지은 환경맵.
//==============================================================================
fn create_solid_environment(gl: &GlContext, color: [u8; 4]) -> EnvironmentMap {
	let face = color.repeat(16);
	EnvironmentMap::create_from_cube_images(gl, 4, &[&face, &face, &face, &face, &face, &face], EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() }).expect("환경맵")
}

//==============================================================================
/// 재질의 금속과 거칠기로 정한 반사가 식과 같고, 환경 반사가 비친 것으로 바뀌고 확산 빛은 남는다.
//==============================================================================
#[test]
fn lit_material_reflects_by_surface() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&MIRROR);
	scene.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let white = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#ffffff", false);
	let camera = scene.camera.clone();
	let wide_matrix = read_placement(0.0, 3.0, -0.5, [30.0, 6.0, 1.0]);
	let draw_floor_with_options = |scene: &mut MirrorScene, post_process: &mut PostProcessStack, options: ToonDrawOptions, box_matrix: &Matrix4| {
		draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&white, &read_floor_matrix(), options);
			queue.add_mesh(&scene.cube, box_matrix, ToonDrawOptions::default());
		});
		scene.read_output_pixels(gl)
	};
	let draw_floor = |scene: &mut MirrorScene, post_process: &mut PostProcessStack, material: &LitMaterial, screen_reflection: Option<f64>, box_matrix: &Matrix4| draw_floor_with_options(scene, post_process, ToonDrawOptions { mesh_material: Some(material), screen_reflection, ..ToonDrawOptions::default() }, box_matrix);
	let create_material = |base_color_factor: [f64; 3], metallic_factor: f64, roughness_factor: f64| LitMaterial::new_with_options(LitMaterialOptions { base_color_factor, metallic_factor, roughness_factor, ..LitMaterialOptions::default() });
	// 반사율 셈. (빛이 없어 바닥은 검다, 비친 것만 남는다)
	let read_fresnel = |y: usize| {
		let distance = read_floor_distance(y);
		(1.0 - 1.0 / (1.0 + distance * distance).sqrt()).powi(5)
	};
	let read_expected = |base_color: [f64; 3], metallic: f64, roughness: f64, y: usize| -> [f64; 3] {
		let fade = (2.0f64 - 2.0 * roughness / 0.6).clamp(0.0, 1.0);
		let read_byte = |value: f64| (value * 255.0).round() / 255.0;
		let reflectance = base_color.map(|value| (0.04 + (value - 0.04) * metallic) * fade);
		let grazing = read_byte(((1.0 - roughness) * fade).max(reflectance[0]).max(reflectance[1]).max(reflectance[2]));
		std::array::from_fn(|channel| BOX[channel] * (read_byte(reflectance[channel]) + (grazing - read_byte(reflectance[channel])) * read_fresnel(y)))
	};
	for (name, base_color, metallic, roughness, y) in [("비금속", [1.0; 3], 0.0, 0.0, 12), ("비금속, 비스듬히", [1.0; 3], 0.0, 0.0, 28), ("물든 금속", [1.0, 0.5, 0.25], 1.0, 0.0, 12), ("조금 거친 금속", [0.9; 3], 1.0, 0.4, 12)] {
		let box_matrix = if roughness > 0.0 { wide_matrix } else { read_box_matrix() };
		let pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &create_material(base_color, metallic, roughness), None, &box_matrix), 64, y);
		let expected = read_expected(base_color, metallic, roughness, y);
		println!("LitMaterial {}: {:?}, 손셈 {:?}", name, pixel, expected);
		assert!(is_near(pixel, expected, 2.0), "LitMaterial {} ({:?}, 손셈 {:?})", name, pixel, expected);
	}
	let box_matrix = read_box_matrix();
	assert!(is_near(read_pixel(&draw_floor(&mut scene, &mut post_process, &create_material([1.0; 3], 1.0, 0.6), None, &box_matrix), 64, 12), [0.0; 3], 1.0), "maximum_roughness 에서 사라짐");
	assert!(is_near(read_pixel(&draw_floor(&mut scene, &mut post_process, &create_material([1.0; 3], 1.0, 0.0), Some(0.0), &box_matrix), 64, 12), [0.0; 3], 1.0), "세기 0 을 주면 재질과 상관없이 없음");
	let given_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &create_material([1.0; 3], 0.0, 1.0), Some(0.5), &wide_matrix), 64, 24);
	assert!(given_pixel[0] > 40 && given_pixel[0] <= 103, "세기를 주면 거칠기 1 인 재질에도 흐리게 비침 ({:?})", given_pixel);
	// 거칠기의 흐림. (비친 상자의 옆 모서리에서 옮겨 가는 화소 수, 상자에서 먼 줄이 가까운 줄보다 넓다)
	let tall_matrix = read_placement(0.0, 1.0, -0.5, [1.0, 2.0, 1.0]);
	let mut read_edge_width = |roughness: f64, y: usize| {
		let pixels = draw_floor(&mut scene, &mut post_process, &create_material([1.0; 3], 1.0, roughness), None, &tall_matrix);
		let maximum_red = read_pixel(&pixels, 64, y)[0] as f64;
		(0..64).map(|x| read_pixel(&pixels, x, y)[0] as f64).filter(|red| *red > maximum_red * 0.1 && *red < maximum_red * 0.9).count()
	};
	let edge_width_list = [read_edge_width(0.0, 4), read_edge_width(0.3, 28), read_edge_width(0.3, 4)];
	println!("모서리가 옮겨 가는 화소 (매끈, 거칠고 가까움, 거칠고 멂): {:?}", edge_width_list);
	assert!(edge_width_list[0] <= 1 && edge_width_list[2] >= 4 && edge_width_list[2] > edge_width_list[1], "거칠수록, 멀수록 흐림 ({:?})", edge_width_list);

	// 환경 반사. (밝은 하늘을 비추는 바닥, 상자가 비친 자리에는 하늘이 남지 않는다)
	let green_environment = create_solid_environment(gl, [0, 200, 0, 255]);
	let gray_environment = create_solid_environment(gl, [200, 200, 200, 255]);
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(Some(&green_environment));
	let mirror_material = create_material([1.0; 3], 1.0, 0.0);
	let black_material = create_material([0.0; 3], 0.0, 0.0);
	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: false, ..MIRROR });
	let metal_off_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &mirror_material, None, &box_matrix), 64, 12);
	let black_off_pixels = draw_floor(&mut scene, &mut post_process, &black_material, None, &box_matrix);
	post_process.set_screen_reflection(&MIRROR);
	let metal_on_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &mirror_material, None, &box_matrix), 64, 12);
	let black_on_pixels = draw_floor(&mut scene, &mut post_process, &black_material, None, &box_matrix);
	assert!(metal_off_pixel[1] > 150 && is_near(metal_on_pixel, BOX, 2.0), "거울 금속은 환경 반사가 상자로 다 바뀜 (하늘 {:?}, 상자 {:?})", metal_off_pixel, metal_on_pixel);
	for y in [12, 28] {
		let (off_pixel, on_pixel) = (read_pixel(&black_off_pixels, 64, y), read_pixel(&black_on_pixels, 64, y));
		let expected = read_expected([0.0; 3], 0.0, 0.0, y);
		println!("비금속의 환경 반사 (줄 {}): 끔 {:?}, 켬 {:?}, 손셈 {:?}", y, off_pixel, on_pixel, expected);
		assert!(off_pixel[1] > 60 && is_near(on_pixel, expected, 2.0), "비금속도 비친 자리에는 하늘이 남지 않음 (줄 {}, 끔 {:?}, 켬 {:?}, 손셈 {:?})", y, off_pixel, on_pixel, expected);
	}
	// 확산 빛이 남는지. (HDR 판과 자르기만 하는 톤매핑으로, 켠 것 = 환경 반사를 끈 것 + 상자 x 반사율, 켜지 않은 곳은 그대로)
	// 알파는 밝기의 몫 하나라 하늘빛의 색이 진하면 확산 빛의 색이 조금 옮겨 간다. 회색이면 정확하다.
	let lightmap = Lightmap::create_from_pixels(gl, 1, 1, &[0.6, 0.6, 0.6, 1.0], None).expect("라이트맵");
	scene.renderer.set_light([0.3, -1.0, -0.2], [0.6; 3], [0.2; 3], [0.2; 3]);
	let mut hdr_post_process = create_post_process(gl, PostProcessStackOptions { depth_bits: 24, ..PostProcessStackOptions::default() });
	hdr_post_process.set_tone_mapping(ToneMapping::Linear, None);
	let gray_material = create_material([0.3; 3], 0.0, 0.1);
	let to_linear = |value: f64| (value / 255.0).powf(2.2);
	for (name, lightmap_index) in [("환경 반사", None), ("라이트맵의 반사", Some(0))] {
		let light_environment = scene.renderer.get_light_set_mut().get_light_environment_mut();
		light_environment.set_environment_map(if lightmap_index.is_none() { Some(&gray_environment) } else { None });
		if lightmap_index.is_some() {
			light_environment.set_lightmaps(std::slice::from_ref(&lightmap));
		}
		let mut draw_hdr_floor = |is_enabled: bool, reflection_intensity: f64| {
			hdr_post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled, ..MIRROR });
			scene.renderer.get_light_set_mut().get_light_environment_mut().set_reflection_intensity(reflection_intensity);
			draw_floor_with_options(&mut scene, &mut hdr_post_process, ToonDrawOptions { mesh_material: Some(&gray_material), lightmap_index, ..ToonDrawOptions::default() }, &box_matrix)
		};
		let on_pixels = draw_hdr_floor(true, 1.0);
		let sky_pixels = draw_hdr_floor(false, 1.0);
		let plain_pixels = draw_hdr_floor(false, 0.0);
		for y in [12, 28] {
			let reflectance = 0.04 + (0.9 - 0.04) * read_fresnel(y);
			let plain_pixel = read_pixel(&plain_pixels, 64, y);
			let expected: [f64; 3] = std::array::from_fn(|channel| (to_linear(plain_pixel[channel] as f64) + to_linear(BOX[channel]) * reflectance).powf(1.0 / 2.2) * 255.0);
			let (pixel, sky_pixel) = (read_pixel(&on_pixels, 64, y), read_pixel(&sky_pixels, 30, y));
			println!("{}만 바뀌고 확산 빛은 남음 (줄 {}): {:?}, 손셈 {:?}, 그것을 비춘 것 {:?}", name, y, pixel, expected, read_pixel(&sky_pixels, 64, y));
			assert!(is_near(pixel, expected, 4.0), "{}만 바뀌고 확산 빛은 남음 (줄 {}, {:?}, 손셈 {:?})", name, y, pixel, expected);
			assert!(is_near(read_pixel(&on_pixels, 30, y), [sky_pixel[0] as f64, sky_pixel[1] as f64, sky_pixel[2] as f64], 1.0) && sky_pixel[0] > read_pixel(&plain_pixels, 30, y)[0], "비친 것이 없는 자리는 {} 그대로 (줄 {})", name, y);
		}
	}
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[]);
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_reflection_intensity(1.0);
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(Some(&green_environment));
	scene.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	// 알파 출력은 알파가 덮은 몫이라 덮기로 섞는다. (비금속은 환경 반사가 반사율만큼만 지워진다, 금속은 그대로 다 바뀐다)
	post_process.set_alpha_output(true, 0.0);
	let alpha_metal_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &mirror_material, None, &box_matrix), 64, 12);
	let alpha_black_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &black_material, None, &box_matrix), 64, 12);
	println!("알파 출력의 비금속: {:?}", alpha_black_pixel);
	assert!(is_near(alpha_metal_pixel, BOX, 2.0) && alpha_metal_pixel[3] == 255 && alpha_black_pixel[3] == 255 && alpha_black_pixel[0] > 20, "알파 출력의 LitMaterial ({:?}, {:?})", alpha_metal_pixel, alpha_black_pixel);
	assert_no_gl_error(gl);
}

//==============================================================================
/// 비치는 것, 후처리 뒤 그리기, 판에 없는 것, 바깥선, 안개, 직교 투영, 카메라 상대 렌더링, 화면 사각형과 함께.
//==============================================================================
#[test]
fn reflection_works_with_other_stages() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&MIRROR);
	let camera = scene.camera.clone();
	let base_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	// 바닥 앞의 판. (거리 1.5 에서 아래 반을 가린다)
	let front_matrix = read_placement(0.0, 0.5, 2.5, [3.0, 0.8, 0.02]);
	let mut draw_front = |options: Option<ToonDrawOptions<'static>>| {
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
			queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
			match options {
				Some(options) => {
					queue.add_mesh(&scene.floor, &front_matrix, options);
				}
				None => {
					queue.add_pass(DrawStage3D::BeforeOpaque, |pass_gl: &GlContext, pass_renderer: &mut ToonRenderer| pass_renderer.draw_mesh(pass_gl, &scene.floor, &front_matrix, ToonDrawOptions::default()));
				}
			}
		});
		scene.read_output_pixels(gl)
	};
	let glass_pixel = read_pixel(&draw_front(Some(ToonDrawOptions { blend_mode: ToonBlendMode::Alpha, alpha: 0.5, ..ToonDrawOptions::default() })), 64, 12);
	assert!(is_near(glass_pixel, mix_color(BOX, FLOOR, 0.5), 2.0), "반 비치는 것 뒤의 반사는 반 ({:?})", glass_pixel);
	let after_pixel = read_pixel(&draw_front(Some(ToonDrawOptions { is_drawn_after_post_process: true, ..ToonDrawOptions::default() })), 64, 12);
	assert!(is_near(after_pixel, FLOOR, 1.0), "후처리 뒤 그리기가 반사를 가림 ({:?})", after_pixel);
	let pass_pixels = draw_front(None);
	assert_eq!(read_red_count(&pass_pixels, 0, 0, SIZE, 24), 0, "판에 없는 앞의 것에 덮이지 않음");
	let mut screen_outline = ScreenOutline::new(gl).expect("화면 바깥선");
	screen_outline.set_width(3.0, OutlineWidthUnit::Pixel);
	screen_outline.set_color([0.0, 1.0, 0.0, 1.0]);
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, Some(&mut screen_outline), &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
		queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	});
	let line_pixels = scene.read_output_pixels(gl);
	let line_count = line_pixels.chunks(4).filter(|pixel| pixel[0] == 0 && pixel[1] == 255 && pixel[2] == 0).count();
	assert!(line_count > 100 && is_near(read_pixel(&line_pixels, 64, 12), BOX, 1.0), "화면 바깥선은 반사 위에 그어짐 (선 화소 {})", line_count);
	// 안개. (바닥도 비친 상자도 안개를 받은 색이라 비친 자리는 안개를 받은 상자와 같은 색)
	let lit_box = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#cc6600", false);
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.2, 0.8, 0.4], 2.0, 8.0);
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.floor, &read_floor_matrix(), read_mirror_options(1.0));
		queue.add_mesh(&lit_box, &read_box_matrix(), ToonDrawOptions::default());
	});
	let fog_pixels = scene.read_output_pixels(gl);
	scene.renderer.get_light_set_mut().get_light_environment_mut().clear_fog();
	let (fog_pixel, fog_box_pixel) = (read_pixel(&fog_pixels, 64, 12), read_pixel(&fog_pixels, 64, 51));
	assert!(is_near(fog_pixel, [fog_box_pixel[0] as f64, fog_box_pixel[1] as f64, fog_box_pixel[2] as f64], 6.0), "안개가 두 번 걸리지 않음 (비친 상자 {:?}, 상자 {:?})", fog_pixel, fog_box_pixel);
	// 직교 투영. (45 도로 내려다보면 비친 것이 상자 바로 아래에 이어진다)
	let mut orthographic_camera = Camera3D::new();
	orthographic_camera.set_orthographic(4.0, 0.1, 50.0);
	orthographic_camera.set_aspect_ratio(1.0);
	orthographic_camera.look_at(Vector3::create(0.0, 4.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	scene.camera = orthographic_camera;
	let orthographic_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	let orthographic_list = [58, 46, 36].map(|y| read_pixel(&orthographic_pixels, 64, y));
	assert!(is_near(orthographic_list[0], BOX, 1.0) && is_near(orthographic_list[1], BOX, 1.0) && is_near(orthographic_list[2], FLOOR, 1.0), "직교 투영 ({:?})", orthographic_list);
	// 카메라 상대 렌더링.
	let far_camera = create_camera([32.0, 1.0, 4.0], [32.0, 1.0, 0.0]);
	let mut draw_far = |is_relative: bool| {
		scene.renderer.set_camera_relative_rendering(is_relative);
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &far_camera, [0.0; 3], |queue| {
			queue.add_mesh(&scene.floor, &read_placement(32.0, -0.5, 0.0, [40.0, 1.0, 40.0]), read_mirror_options(1.0));
			queue.add_mesh(&scene.cube, &read_placement(32.0, 0.5, -0.5, [1.0; 3]), ToonDrawOptions::default());
		});
		scene.renderer.set_camera_relative_rendering(false);
		scene.read_output_pixels(gl)
	};
	let (world_pixels, relative_pixels) = (draw_far(false), draw_far(true));
	let different_count_list = [read_different_count(&world_pixels, &base_pixels, 2), read_different_count(&world_pixels, &relative_pixels, 2)];
	assert!(different_count_list.iter().all(|count| *count <= 64), "카메라 상대 렌더링도 같은 그림 (다른 화소 {:?})", different_count_list);
	// 화면 사각형. (그 안에 같은 그림이 반 크기로)
	scene.camera = camera;
	scene.renderer.set_screen_rect(32.0, 16.0, 64.0, 64.0);
	let rect_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	scene.renderer.clear_screen_rect();
	let rect_bottom = SIZE - 16 - 64;
	assert!(is_near(read_pixel(&rect_pixels, 64, rect_bottom + 6), BOX, 1.0) && is_near(read_pixel(&rect_pixels, 40, rect_bottom + 6), FLOOR, 1.0), "화면 사각형 안의 반사 ({:?})", read_pixel(&rect_pixels, 64, rect_bottom + 6));
	assert_eq!(read_red_count(&rect_pixels, 0, 0, SIZE, SIZE), read_red_count(&rect_pixels, 32, rect_bottom, 96, rect_bottom + 64), "화면 사각형 밖에는 없음");
	// 깊이 림, 모서리 어둠과 함께.
	post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, width: 2.0, color: [0.0, 1.0, 0.0], ..DepthRimSettings::default() });
	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
	let ball = create_mesh(gl, &scene.renderer, &create_sphere_geometry(1.0, 48, 32, std::f64::consts::PI), "#000000", true);
	let camera = scene.camera.clone();
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh(&scene.floor, &read_floor_matrix(), ToonDrawOptions { depth_rim_strength: 0.0, ..read_mirror_options(1.0) });
		queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
		queue.add_mesh(&ball, &read_placement(-1.3, 0.6, 0.0, [0.4; 3]), ToonDrawOptions::default());
	});
	let rim_pixels = scene.read_output_pixels(gl);
	let rim_count = rim_pixels[32 * SIZE * 4..].chunks(4).filter(|pixel| pixel[1] == 255).count();
	assert!(is_near(read_pixel(&rim_pixels, 64, 12), BOX, 1.0) && rim_count > 40, "깊이 림, 모서리 어둠과 함께 ({:?}, 테 {})", read_pixel(&rim_pixels, 64, 12), rim_count);
	// 판의 꼴. (멀티샘플, 스텐실, 깊이 텍스처, 16 비트 깊이, 해상도 배율)
	for (name, options, resolution_scale) in [("멀티샘플 4", PostProcessStackOptions { sample_count: 4, ..read_ldr_options() }, 1.0), ("스텐실이 있는 판", PostProcessStackOptions { use_stencil: true, ..read_ldr_options() }, 1.0), ("스텐실과 멀티샘플", PostProcessStackOptions { use_stencil: true, sample_count: 4, ..read_ldr_options() }, 1.0), ("깊이 텍스처", PostProcessStackOptions { use_depth_texture: true, sample_count: 4, ..read_ldr_options() }, 1.0), ("16 비트 깊이", PostProcessStackOptions { depth_bits: 16, ..read_ldr_options() }, 1.0), ("해상도 배율 0.5", read_ldr_options(), 0.5)] {
		let mut variant_post_process = create_post_process(gl, options);
		variant_post_process.set_resolution_scale(gl, resolution_scale).expect("해상도 배율");
		variant_post_process.set_screen_reflection(&MIRROR);
		let pixels = draw_mirror(gl, &mut scene, &mut variant_post_process, read_mirror_options(1.0));
		let different_count = read_different_count(&pixels, &base_pixels, 2);
		println!("{}: 다른 화소 {}", name, different_count);
		assert!(is_near(read_pixel(&pixels, 64, 12), BOX, 1.0) && is_near(read_pixel(&pixels, 40, 12), FLOOR, 1.0) && different_count <= 800, "{} (다른 화소 {})", name, different_count);
		variant_post_process.destroy(gl);
	}
	assert_no_gl_error(gl);
}

//==============================================================================
/// 그리기마다의 세기. (인스턴스마다의 번호, LOD 교차 페이드, 번호에 바로 준 세기)
//==============================================================================
#[test]
fn draw_strength_follows_lines() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&MIRROR);
	let camera = scene.camera.clone();
	let base_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	let floor_instances = [ToonInstance { model_matrix: read_placement(-10.0, -0.5, 0.0, [20.0, 1.0, 40.0]), line_id: Some(40), ..ToonInstance::default() }, ToonInstance { model_matrix: read_placement(10.0, -0.5, 0.0, [20.0, 1.0, 40.0]), ..ToonInstance::default() }];
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		queue.add_mesh_instanced(&scene.floor, &floor_instances, read_mirror_options(1.0));
		queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	});
	let instance_pixels = scene.read_output_pixels(gl);
	assert!(is_near(read_pixel(&instance_pixels, 54, 12), BOX, 1.0) && is_near(read_pixel(&instance_pixels, 74, 12), BOX, 1.0), "인스턴스마다의 번호에도 세기");
	let faded_pixels = draw_mirror(gl, &mut scene, &mut post_process, ToonDrawOptions { lod_fade: 0.5, ..read_mirror_options(1.0) });
	let faded_red = (62..66).flat_map(|x| (10..14).map(move |y| (x, y))).map(|(x, y)| read_pixel(&faded_pixels, x, y)[0]).max().unwrap_or(0);
	assert!(faded_red.abs_diff(102) <= 2, "혼자 사라지는 것은 보이는 몫만큼 ({})", faded_red);
	assert_eq!((post_process.get_screen_reflection_line_strength(1), post_process.get_screen_reflection_line_strength(40)), (0.0, 0.0), "그린 뒤 번호의 세기가 돌아옴");
	post_process.set_screen_reflection_line_strength(1, 1.0, 0.0);
	assert!(post_process.get_screen_reflection_line_strength(1) == 1.0 && draw_mirror(gl, &mut scene, &mut post_process, ToonDrawOptions::default()) == base_pixels, "번호에 바로 준 세기");
	assert!(read_red_count(&draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(0.0)), 0, 0, SIZE, 30) == 0 && post_process.get_screen_reflection_line_strength(1) == 1.0, "0 을 준 그리기는 번호의 세기를 덮음");
	post_process.clear_screen_reflection_line_strengths();
	assert!(post_process.get_screen_reflection_line_strength(1) == 0.0 && read_red_count(&draw_mirror(gl, &mut scene, &mut post_process, ToonDrawOptions::default()), 0, 0, SIZE, 30) == 0, "세기 비우기");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 알파 출력에서 알파는 그대로이고 빈 곳에는 반사가 없다.
//==============================================================================
#[test]
fn alpha_output_keeps_coverage() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let camera = scene.camera.clone();
	for sample_count in [0, 4] {
		let mut post_process = create_post_process(gl, PostProcessStackOptions { sample_count, ..read_ldr_options() });
		post_process.set_alpha_output(true, 0.0);
		// 바닥이 화면을 다 덮지 않게 좁게. (비친 상자가 바닥 끝에 걸린다)
		let mut draw_narrow = |post_process: &mut PostProcessStack| {
			draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
				queue.add_mesh(&scene.floor, &read_placement(0.2, -0.5, 1.2, [0.8, 1.0, 2.4]), read_mirror_options(1.0));
				queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
			});
			scene.read_output_pixels(gl)
		};
		let off_pixels = draw_narrow(&mut post_process);
		post_process.set_screen_reflection(&MIRROR);
		let on_pixels = draw_narrow(&mut post_process);
		assert!(on_pixels.chunks(4).zip(off_pixels.chunks(4)).all(|(on_pixel, off_pixel)| on_pixel[3] == off_pixel[3]), "알파는 그대로 (표본 {})", sample_count);
		let empty_count = on_pixels.chunks(4).filter(|pixel| pixel[3] == 0).count();
		assert!(on_pixels.chunks(4).all(|pixel| (pixel[3] > 0 || pixel[0..3] == [0, 0, 0]) && pixel[0] as i32 <= pixel[3] as i32 + 1) && empty_count > 4000, "빈 곳에는 반사가 없음 (표본 {}, 빈 화소 {})", sample_count, empty_count);
		assert!(is_near(read_pixel(&on_pixels, 64, 12), BOX, 1.0) && read_pixel(&on_pixels, 64, 12)[3] == 255, "덮인 곳에는 반사 (표본 {}, {:?})", sample_count, read_pixel(&on_pixels, 64, 12));
		post_process.destroy(gl);
	}
	assert_no_gl_error(gl);
}

//==============================================================================
/// 그리기 줄 없이 그린 것도 같은 그림이고 부르기 전의 GL 상태로 돌아온다. 판이 없으면 그리지 않고 한 번 알린다.
//==============================================================================
#[test]
fn direct_calls_match_queue_and_report() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&MIRROR);
	let queue_pixels = draw_mirror(gl, &mut scene, &mut post_process, read_mirror_options(1.0));
	let (view_matrix, projection_matrix) = (scene.camera.get_view_matrix(), scene.camera.get_projection_matrix());
	let (floor_matrix, box_matrix) = (read_floor_matrix(), read_box_matrix());
	scene.renderer.set_hdr_output(false);
	scene.output.bind(gl);
	post_process.begin(gl, [0.0; 3]);
	let prepass = post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
	assert!(prepass.begin_line_ids(gl, &view_matrix, &projection_matrix));
	prepass.draw_mesh(gl, &scene.floor, &floor_matrix, 1, Default::default());
	prepass.draw_mesh(gl, &scene.cube, &box_matrix, 2, Default::default());
	prepass.end_line_ids(gl);
	scene.renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
	scene.renderer.draw_mesh(gl, &scene.floor, &floor_matrix, ToonDrawOptions::default());
	scene.renderer.draw_mesh(gl, &scene.cube, &box_matrix, ToonDrawOptions::default());
	scene.renderer.end_frame(gl);
	let read_state = || unsafe {
		let number_list: Vec<i32> = [glow::DEPTH_FUNC, glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA, glow::CURRENT_PROGRAM, glow::VERTEX_ARRAY_BINDING, glow::ACTIVE_TEXTURE, glow::DRAW_FRAMEBUFFER_BINDING, glow::READ_FRAMEBUFFER_BINDING].iter().map(|name| gl.get_parameter_i32(*name)).collect();
		let flag_list: Vec<bool> = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE, glow::SCISSOR_TEST].iter().map(|name| gl.is_enabled(*name)).collect();
		let mut viewport = [0i32; 4];
		gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
		(number_list, flag_list, viewport, gl.get_parameter_bool(glow::DEPTH_WRITEMASK))
	};
	assert!(!post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix), "반사하는 번호가 없으면 그리지 않음");
	post_process.set_screen_reflection_line_strength(1, 1.0, 0.0);
	let state_before = read_state();
	assert!(post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix), "판이 있으면 그림");
	assert_eq!(read_state(), state_before, "부르기 전의 GL 상태로 돌아옴");
	post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
	assert!(scene.read_output_pixels(gl) == queue_pixels, "그리기 줄 없이 그린 것도 같은 그림");

	let mut missing_post_process = create_post_process(gl, read_ldr_options());
	let draw_without_queue = |scene: &mut MirrorScene, post_process: &PostProcessStack| {
		post_process.begin(gl, [0.0; 3]);
		scene.renderer.begin_frame_with_camera(gl, &scene.camera);
		scene.renderer.draw_mesh(gl, &scene.cube, &box_matrix, ToonDrawOptions::default());
		scene.renderer.end_frame(gl);
		post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
		scene.read_output_pixels(gl)
	};
	let off_pixels = draw_without_queue(&mut scene, &missing_post_process);
	missing_post_process.set_screen_reflection(&MIRROR);
	draw_without_queue(&mut scene, &missing_post_process);
	assert!(!missing_post_process.is_screen_reflection_target_reported(), "반사하는 번호가 없으면 알리지 않음");
	missing_post_process.set_screen_reflection_line_strength(1, 1.0, 0.0);
	let missing_pixels = draw_without_queue(&mut scene, &missing_post_process);
	assert!(missing_post_process.is_screen_reflection_target_reported(), "판이 없으면 알림");
	assert!(missing_pixels == off_pixels && !missing_post_process.draw_screen_reflection(gl, None, &view_matrix, &projection_matrix), "판이 없으면 그리지 않음");
	assert!(!post_process.is_screen_reflection_target_reported(), "그린 프레임에는 알리지 않음");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 두 칸 텍스처. (1 x 2, 가까운 텍셀, 바닥의 v 는 월드 x 의 반대쪽으로 자라 첫 칸이 화면 오른쪽이다)
//==============================================================================
fn create_split_texture(gl: &GlContext, left: [u8; 3], right: [u8; 3]) -> GlTexture {
	let pixels = [right[0], right[1], right[2], 255, left[0], left[1], left[2], 255];
	unsafe {
		let texture = crate::core::glstatecache::create_texture(gl).expect("텍스처");
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 2, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&pixels)));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		texture
	}
}

//==============================================================================
/// 두 그림의 가장 큰 채널 차. (x 의 범위 안에서)
//==============================================================================
fn read_largest_difference(first: &[u8], second: &[u8], left: usize, right: usize) -> u8 {
	(0..SIZE).flat_map(|y| (y * SIZE + left) * 4..(y * SIZE + right) * 4).map(|index| first[index].abs_diff(second[index])).max().unwrap_or(0)
}

//==============================================================================
/// 재질의 텍스처를 화소마다 따른다. (바닥의 텍스처는 화면 가운데에서 왼쪽과 오른쪽으로 갈린다)
//==============================================================================
#[test]
fn lit_material_textures_shape_reflection() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	scene.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let white = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#ffffff", false);
	let camera = scene.camera.clone();
	let wide_matrix = read_placement(0.0, 3.0, -0.5, [30.0, 6.0, 1.0]);
	let mut post_process = create_post_process(gl, read_ldr_options());
	let draw_floor = |scene: &mut MirrorScene, post_process: &mut PostProcessStack, material_options: &LitMaterialOptions, settings: &ScreenReflectionSettings, screen_reflection: Option<f64>, box_matrix: &Matrix4| {
		post_process.set_screen_reflection(settings);
		let material = LitMaterial::new_with_options(material_options.clone());
		draw_frame(gl, &mut scene.renderer, &scene.output, post_process, None, &camera, [0.0; 3], |queue| {
			queue.add_mesh(&white, &read_floor_matrix(), ToonDrawOptions { mesh_material: Some(&material), screen_reflection, ..ToonDrawOptions::default() });
			queue.add_mesh(&scene.cube, box_matrix, ToonDrawOptions::default());
		});
		scene.read_output_pixels(gl)
	};
	let off = ScreenReflectionSettings { is_enabled: false, ..MIRROR };
	let read_factor_options = |metallic_factor: f64, roughness_factor: f64, metallic_roughness_texture: Option<GlTexture>| LitMaterialOptions { metallic_factor, roughness_factor, metallic_roughness_texture, ..LitMaterialOptions::default() };
	// 고른 텍스처. (텍스처의 G 와 B 를 곱한 값이 팩터와 같은 재질끼리, 거칠기는 7 비트로 담아 흐림이 조금 다르다)
	for (name, factor_options, texture_options) in [
		("금속과 거칠기", read_factor_options(1.0, 0.4, None), read_factor_options(1.0, 0.8, Some(create_split_texture(gl, [0, 128, 255], [0, 128, 255])))),
		("비금속", read_factor_options(0.0, 0.1, None), read_factor_options(1.0, 0.1, Some(create_split_texture(gl, [0, 255, 0], [0, 255, 0])))),
	] {
		let texture_pixels = draw_floor(&mut scene, &mut post_process, &texture_options, &MIRROR, None, &wide_matrix);
		let factor_pixels = draw_floor(&mut scene, &mut post_process, &factor_options, &MIRROR, None, &wide_matrix);
		let difference = read_largest_difference(&texture_pixels, &factor_pixels, 0, SIZE);
		println!("고른 텍스처 {} 와 팩터의 가장 큰 차: {}", name, difference);
		assert!(difference <= 3, "고른 {} 텍스처는 같은 값의 팩터와 같음 (가장 큰 차 {})", name, difference);
	}
	// 거칠기가 반씩 다른 거울. (왼쪽은 매끈, 오른쪽은 거칠기 1 이라 비추지 않는다, 회색 하늘을 비추고 있어 몸이 알파에 적은 몫이 남으면 어긋난다)
	let environment_map = create_solid_environment(gl, [120, 120, 120, 255]);
	let roughness_texture = create_split_texture(gl, [0, 0, 255], [0, 255, 255]);
	let rough_options = read_factor_options(1.0, 1.0, Some(roughness_texture));
	for is_environment_lit in [false, true] {
		scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(if is_environment_lit { Some(&environment_map) } else { None });
		for (resolution_scale, sample_count) in [(1.0, 0), (0.5, 0), (1.0, 4)] {
			let mut target = create_post_process(gl, PostProcessStackOptions { sample_count, ..read_ldr_options() });
			let settings = ScreenReflectionSettings { resolution_scale, ..MIRROR };
			let pixels = draw_floor(&mut scene, &mut target, &rough_options, &settings, None, &read_box_matrix());
			let smooth_pixels = draw_floor(&mut scene, &mut target, &read_factor_options(1.0, 0.0, None), &settings, None, &read_box_matrix());
			let off_pixels = draw_floor(&mut scene, &mut target, &rough_options, &off, None, &read_box_matrix());
			let left_difference = read_largest_difference(&pixels, &smooth_pixels, 0, 63);
			let right_difference = read_largest_difference(&pixels, &off_pixels, 65, SIZE);
			assert!(left_difference <= 2 && right_difference <= 1 && is_near(read_pixel(&pixels, 56, 12), BOX, 2.0), "거칠기 텍스처: 매끈한 쪽은 거울이고 거친 쪽은 켜지 않은 화면과 같음 (하늘 {}, 배율 {}, 표본 {}, 차 {}, {})", is_environment_lit, resolution_scale, sample_count, left_difference, right_difference);
			target.destroy(gl);
		}
	}
	// 금속이 반씩 다른 바닥. (왼쪽 금속, 오른쪽 비금속, 회색 하늘 위에서 비친 자리에는 하늘이 남지 않는다, 알파 출력의 덮기 길에서도 금속은 다 바뀐다)
	let metal_options = read_factor_options(1.0, 0.0, Some(create_split_texture(gl, [0, 0, 255], [0, 0, 0])));
	let read_reflected = |reflectance: [f64; 3], y: usize| {
		let distance = read_floor_distance(y);
		let fresnel = (1.0 - 1.0 / (1.0 + distance * distance).sqrt()).powi(5);
		std::array::from_fn::<f64, 3, _>(|channel| BOX[channel] * (reflectance[channel] + (1.0 - reflectance[channel]) * fresnel))
	};
	for y in [12, 28] {
		let metal_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &LitMaterialOptions { base_color_factor: [0.5, 0.25, 0.1], ..metal_options.clone() }, &MIRROR, None, &read_box_matrix()), 56, y);
		let dielectric_pixel = read_pixel(&draw_floor(&mut scene, &mut post_process, &LitMaterialOptions { base_color_factor: [0.0; 3], ..metal_options.clone() }, &MIRROR, None, &read_box_matrix()), 72, y);
		assert!(is_near(metal_pixel, read_reflected([0.5, 0.25, 0.1], y), 2.0) && is_near(dielectric_pixel, read_reflected([0.04; 3], y), 3.0), "금속 텍스처: 금속은 바탕색, 비금속은 0.04 로 비춤 (줄 {}, {:?}, {:?})", y, metal_pixel, dielectric_pixel);
	}
	post_process.set_alpha_output(true, 0.0);
	let alpha_pixels = draw_floor(&mut scene, &mut post_process, &metal_options, &MIRROR, None, &read_box_matrix());
	let (alpha_metal_pixel, alpha_dielectric_pixel) = (read_pixel(&alpha_pixels, 56, 12), read_pixel(&alpha_pixels, 72, 12));
	assert!(is_near(alpha_metal_pixel, BOX, 2.0) && alpha_metal_pixel[3] == 255 && alpha_dielectric_pixel[3] == 255 && alpha_dielectric_pixel[0] > 20 && alpha_dielectric_pixel[0] < 160, "금속 텍스처의 알파 출력 ({:?}, {:?})", alpha_metal_pixel, alpha_dielectric_pixel);
	post_process.set_alpha_output(false, 0.0);
	scene.renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(None);
	// 금속의 바탕색 텍스처. (감마로 담은 색을 풀어 곱한다)
	let tint_options = LitMaterialOptions { base_color_texture: Some(create_split_texture(gl, [255, 128, 64], [64, 255, 128])), ..read_factor_options(1.0, 0.0, None) };
	let tint_pixels = draw_floor(&mut scene, &mut post_process, &tint_options, &MIRROR, None, &read_box_matrix());
	let read_linear = |value: f64| (value / 255.0).powf(2.2);
	assert!(is_near(read_pixel(&tint_pixels, 56, 12), read_reflected([1.0, read_linear(128.0), read_linear(64.0)], 12), 2.0) && is_near(read_pixel(&tint_pixels, 72, 12), read_reflected([read_linear(64.0), 1.0, read_linear(128.0)], 12), 2.0), "바탕색 텍스처: 금속은 그 색으로 비춤 ({:?}, {:?})", read_pixel(&tint_pixels, 56, 12), read_pixel(&tint_pixels, 72, 12));
	// 세기를 준 그리기. (세기는 그대로이고 비친 그림의 흐림만 거칠기 텍스처를 따른다, 비친 상자의 두 옆 모서리에서 옮겨 가는 화소 수)
	let given_pixels = draw_floor(&mut scene, &mut post_process, &read_factor_options(0.0, 0.3, Some(roughness_texture)), &MIRROR, Some(0.5), &read_placement(0.0, 1.0, -0.5, [1.0, 2.0, 1.0]));
	let maximum_red = read_pixel(&given_pixels, 60, 4)[0] as f64;
	let read_edge_width = |left: usize, right: usize| (left..right).map(|x| read_pixel(&given_pixels, x, 4)[0] as f64).filter(|value| *value > maximum_red * 0.1 && *value < maximum_red * 0.9).count();
	let edge_width_list = [read_edge_width(0, 60), read_edge_width(68, SIZE)];
	println!("세기를 준 그리기의 모서리 (매끈한 쪽, 거친 쪽): {:?}", edge_width_list);
	assert!(edge_width_list[0] <= 1 && edge_width_list[1] >= 4 && is_near(read_pixel(&given_pixels, 60, 4), mix_color([0.0; 3], BOX, 0.5), 2.0), "세기를 준 그리기는 흐림만 거칠기 텍스처를 따름 ({:?}, {:?})", edge_width_list, read_pixel(&given_pixels, 60, 4));
	// 같은 모형의 두 바닥이 재질마다 제 텍스처를 읽는지. (자동 인스턴싱의 묶음이 재질로 갈린다) 반사하지 않는 것과 텍스처가 없는 거울도 같이 그린다.
	let smooth_material = LitMaterial::new_with_options(read_factor_options(1.0, 1.0, Some(create_split_texture(gl, [0, 0, 255], [0, 0, 255]))));
	let dark_material = LitMaterial::new_with_options(read_factor_options(1.0, 1.0, Some(create_split_texture(gl, [0, 255, 255], [0, 255, 255]))));
	let mirror_material = LitMaterial::new_with_options(read_factor_options(1.0, 0.0, None));
	post_process.set_screen_reflection(&MIRROR);
	draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.0; 3], |queue| {
		for (x, material) in [(-0.125, &smooth_material), (0.125, &dark_material), (-0.375, &mirror_material)] {
			queue.add_mesh(&white, &read_placement(x, -0.5, 0.0, [0.25, 1.0, 40.0]), ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() });
		}
		queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	});
	let batch_pixels = scene.read_output_pixels(gl);
	let batch_reds = [52, 60, 68].map(|x| read_pixel(&batch_pixels, x, 4)[0]);
	assert!(batch_reds[0] > 195 && batch_reds[1] > 195 && batch_reds[2] < 3, "같은 모형도 재질마다 제 텍스처를 따름 ({:?})", batch_reds);
	// 재질 판은 텍스처를 따르는 프레임에만 그린다. 다시 텍스처 없는 장면으로 돌아오면 처음과 같다.
	let mut plain_post_process = create_post_process(gl, read_ldr_options());
	let plain_options = read_factor_options(1.0, 0.2, None);
	let read_material_state = |post_process: &mut PostProcessStack| {
		let line_target = post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기").get_line_target().expect("선의 판");
		(line_target.material_texture.is_some(), line_target.is_material_drawn)
	};
	let plain_pixels = draw_floor(&mut scene, &mut plain_post_process, &plain_options, &MIRROR, None, &read_box_matrix());
	assert_eq!(read_material_state(&mut plain_post_process), (false, false));
	draw_floor(&mut scene, &mut plain_post_process, &rough_options, &MIRROR, None, &read_box_matrix());
	assert_eq!(read_material_state(&mut plain_post_process), (true, true));
	let returned_pixels = draw_floor(&mut scene, &mut plain_post_process, &plain_options, &MIRROR, None, &read_box_matrix());
	assert_eq!(read_material_state(&mut plain_post_process), (true, false));
	assert!(plain_pixels == returned_pixels, "텍스처 없는 장면은 그대로");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 재질의 텍스처를 따르는 갈래도 미리 지으면 첫 프레임에 새로 짓는 프로그램이 없다.
//==============================================================================
#[test]
fn prewarm_builds_textured_reflection_programs() {
	use crate::core::shaderprogram::BUILT_SOURCE_LOG;
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, ..ScreenReflectionSettings::default() });
	let mut post_process_prewarm = post_process.prewarm(gl, PostProcessStackPrewarmOptions { is_ambient_occlusion_prepass_drawn: true, is_screen_reflection_textured: true, ..PostProcessStackPrewarmOptions::default() });
	post_process_prewarm.wait(gl, &mut post_process);
	let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, metallic_roughness_texture: Some(create_split_texture(gl, [0, 0, 255], [0, 255, 255])), ..LitMaterialOptions::default() });
	let camera = scene.camera.clone();
	scene.output.bind(gl);
	scene.renderer.set_hdr_output(false);
	post_process.begin(gl, [0.0; 3]);
	let mut queue = DrawQueue3D::new();
	queue.set_post_process(Some(&mut post_process));
	queue.add_mesh(&scene.floor, &read_floor_matrix(), ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() });
	queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	let mut queue_prewarm = scene.renderer.prewarm_draw_queue(gl, &queue);
	queue_prewarm.wait(gl, &mut scene.renderer);
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	queue.draw(gl, &mut scene.renderer, &camera);
	queue.end_post_process(gl, &mut scene.renderer, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
	assert_eq!(BUILT_SOURCE_LOG.with(|log| log.borrow().len()), 0, "텍스처를 따르는 갈래도 미리 지음");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 후처리와 그리기 줄을 미리 지으면 첫 프레임에 새로 짓는 프로그램이 없다. (환경 반사의 몫을 적는 Lit 갈래까지)
//==============================================================================
#[test]
fn prewarm_builds_reflection_programs() {
	use crate::core::shaderprogram::BUILT_SOURCE_LOG;
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&MIRROR);
	let mut post_process_prewarm = post_process.prewarm(gl, PostProcessStackPrewarmOptions { is_ambient_occlusion_prepass_drawn: true, ..PostProcessStackPrewarmOptions::default() });
	post_process_prewarm.wait(gl, &mut post_process);
	let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 0.2, ..LitMaterialOptions::default() });
	let camera = scene.camera.clone();
	scene.output.bind(gl);
	scene.renderer.set_hdr_output(false);
	post_process.begin(gl, [0.0; 3]);
	let mut queue = DrawQueue3D::new();
	queue.set_post_process(Some(&mut post_process));
	queue.add_mesh(&scene.floor, &read_floor_matrix(), ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() });
	queue.add_mesh(&scene.cube, &read_box_matrix(), ToonDrawOptions::default());
	let mut queue_prewarm = scene.renderer.prewarm_draw_queue(gl, &queue);
	queue_prewarm.wait(gl, &mut scene.renderer);
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	queue.draw(gl, &mut scene.renderer, &camera);
	queue.end_post_process(gl, &mut scene.renderer, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
	assert_eq!(BUILT_SOURCE_LOG.with(|log| log.borrow().len()), 0, "미리 지으면 첫 프레임에 새로 짓지 않음");
	drop(queue);
	assert!(is_near(read_pixel(&scene.read_output_pixels(gl), 64, 12), BOX, 60.0), "미리 지은 프레임에도 비침");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 품질 항목 셋을 따르고, 준 칸은 따르지 않는다.
//==============================================================================
#[test]
fn quality_levels_apply() {
	use crate::core::engine::{Engine, EngineConfiguration};
	use crate::core::qualitysettings::{QualityItem, QualityLevel};
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let engine = Engine::new(EngineConfiguration::new());
	let scene = MirrorScene::new(gl);
	let mut post_process = create_post_process(gl, read_ldr_options());
	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, ..post_process.get_screen_reflection() });
	let read_state = |post_process: &PostProcessStack| {
		post_process.begin(gl, [0.0; 3]);
		post_process.end(gl, scene.output.get_framebuffer(), [0, 0, SIZE as i32, SIZE as i32]);
		let settings = post_process.get_screen_reflection();
		(post_process.is_screen_reflection_enabled(), settings.resolution_scale, settings.maximum_steps)
	};
	let state_list = [QualityLevel::Medium, QualityLevel::Low, QualityLevel::High, QualityLevel::Ultra].map(|level| {
		engine.get_quality_settings_mut().set_level(level);
		read_state(&post_process)
	});
	assert_eq!(state_list, [(false, 0.5, 48), (false, 0.5, 48), (true, 0.5, 48), (true, 1.0, 96)], "낮음과 보통은 그리지 않고 높음과 최고는 단계의 값");
	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, resolution_scale: 0.25, maximum_steps: 20, ..ScreenReflectionSettings::default() });
	assert_eq!((read_state(&post_process), post_process.is_quality_following(QualityItem::ScreenSpaceReflectionStepCount)), ((true, 0.25, 20), false), "준 칸은 품질을 따르지 않음");
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	post_process.set_quality_following(QualityItem::ScreenSpaceReflection, false);
	assert_eq!(read_state(&post_process), (true, 0.25, 20), "따름을 끄면 늘 그림");
	assert_no_gl_error(gl);
}

//==============================================================================
/// 빛을 받는 장면(HDR, ACES)의 정한 자리 색이 원본 시험의 표와 같다.
//==============================================================================
#[test]
fn lit_scene_matches_original_colors() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = MirrorScene::new(gl);
	scene.renderer.set_light([-0.5, -0.8, -0.6], [1.4, 1.3, 1.1], [0.5, 0.55, 0.7], [0.3, 0.27, 0.24]);
	let floor = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#506070", false);
	let cube = create_mesh(gl, &scene.renderer, &create_box_geometry(1.0, 1.0, 1.0), "#e08040", false);
	let ball = create_mesh(gl, &scene.renderer, &create_sphere_geometry(1.0, 96, 64, std::f64::consts::PI), "#ffffff", false);
	let camera = create_camera([0.0, 1.4, 5.0], [0.0, 0.6, 0.0]);
	let metal = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [1.0, 0.8, 0.5], metallic_factor: 1.0, roughness_factor: 0.2, ..LitMaterialOptions::default() });
	let polished = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.5, 0.6, 0.7], metallic_factor: 0.4, roughness_factor: 0.2, ..LitMaterialOptions::default() });
	let default_settings = ScreenReflectionSettings { is_enabled: true, ..ScreenReflectionSettings::default() };
	let setup_list = [(ScreenReflectionSettings { resolution_scale: 1.0, maximum_steps: 96, ..default_settings }, false, false), (default_settings, false, false), (ScreenReflectionSettings { quantize_steps: 6, ..default_settings }, false, false), (default_settings, true, false), (default_settings, true, true)];
	for ((name, expected_list), (settings, is_lit_floor, is_fogged)) in PROBE_TABLE.into_iter().zip(setup_list) {
		if is_fogged {
			scene.renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.6, 0.65, 0.7], 3.0, 12.0);
		}
		let mut post_process = create_post_process(gl, PostProcessStackOptions { depth_bits: 24, ..PostProcessStackOptions::default() });
		post_process.set_screen_reflection(&settings);
		draw_frame(gl, &mut scene.renderer, &scene.output, &mut post_process, None, &camera, [0.1, 0.12, 0.2], |queue| {
			queue.add_mesh(&floor, &read_floor_matrix(), if is_lit_floor { ToonDrawOptions { mesh_material: Some(&polished), ..ToonDrawOptions::default() } } else { read_mirror_options(0.6) });
			queue.add_mesh(&cube, &read_placement(-0.8, 0.5, -0.5, [1.0; 3]), ToonDrawOptions::default());
			queue.add_mesh(&ball, &read_placement(0.7, 0.6, 0.0, [0.6; 3]), ToonDrawOptions { mesh_material: Some(&metal), ..ToonDrawOptions::default() });
		});
		let pixels = scene.read_output_pixels(gl);
		for ((x, y), expected) in PROBE_POSITION_LIST.into_iter().zip(expected_list) {
			let color = read_pixel(&pixels, x, y);
			println!("{} ({}, {}): {:?}", name, x, y, color);
			assert!(color.iter().zip(expected).all(|(value, expected_value)| value.abs_diff(expected_value) <= 1), "{} ({}, {}): {:?} (기대 {:?})", name, x, y, color, expected);
		}
	}
	assert_no_gl_error(gl);
}
