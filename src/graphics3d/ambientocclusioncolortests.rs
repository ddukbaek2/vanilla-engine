//==============================================================================
//! 모서리 어둠의 색(PostProcessStack::set_ambient_occlusion_color, set_ambient_occlusion_multi_bounce) 시험. (원본 tests/graphics3d/ambientocclusioncolorchrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 160 x 100 판에 바닥 하나를 그리고, 바닥 위에 선 캡슐 하나로 어둡힌다. (캡슐은 그리지 않는다)
//! - 툰 몸과 LitMaterial 로 같은 바닥을 그린다. 바탕빛 1 만 비춘 화면의 값을 선형으로 되돌린 것이 바탕색 ρ 이고, 모서리 어둠 판의 r 이 보임 A 다.
//! - 처음 값(검정, 끔)을 건 것은 건 적 없는 것과 바이트까지 같다. 트인 곳은 무엇을 걸어도 그대로다.
//! - 고정 색 ρ x mix(색, 1, A), 다중 반사 ρ x max(A, G(A, ρ)), 둘 다 주면 다중 반사, 직접 빛 몫 해 x ρ x (1 - 몫 x (1 - o)) 이 탐침 넷에서 손셈과 TOLERANCE 안이다.
//! - 가장 어두운 탐침의 값은 원본 시험이 찍은 값(PROBE_TABLE)과 채널마다 1 안이다.
//! - 그린 뒤 렌더러의 색이 처음 값으로 돌아온다. 미리 지으면 첫 그리기가 프로그램을 짓지 않는다. GL 오류가 없다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::shaderprogram::BUILT_SOURCE_LOG;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::{create_box_geometry, Camera3D, CapsuleOcclusion, DrawQueue3D, GlTexture, LitMaterial, LitMaterialOptions, MeshBuilder, OcclusionCapsule, PostProcessStack, PostProcessStackOptions, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonPostProcessPrewarmOptions, ToonRenderer, Vector3};

const WIDTH: usize = 160;
const HEIGHT: usize = 100;
/// 화면 값과 손셈의 차이 한도. (바탕색을 8 비트 화면에서 되돌린 오차와 끝의 8 비트 반올림)
const TOLERANCE: f64 = 1.5;
/// 탐침. (캡슐 가까이에서 멀리로, 끝은 트인 곳, 아래 줄부터)
const PROBE_LIST: [(usize, usize); 4] = [(82, 46), (92, 42), (100, 40), (20, 20)];
/// 고정 색과 검정.
const COLOR: [f64; 3] = [0.3, 0.1, 0.5];
const DARK: [f64; 3] = [0.0; 3];
/// 첫 탐침의 색. (몸마다 검정, 고정 색, 다중 반사, 직접 빛 몫 0.6, 원본 시험의 --print 가 찍은 값)
const PROBE_TABLE: [(&str, [[u8; 3]; 4]); 2] = [
	("툰", [[168, 116, 65], [181, 119, 73], [190, 122, 65], [192, 130, 76]]),
	("Lit", [[168, 116, 65], [181, 119, 73], [190, 122, 65], [191, 130, 80]]),
];

//==============================================================================
/// 그리는 데 쓰는 것 묶음.
//==============================================================================
struct FloorScene {
	renderer: ToonRenderer,
	floor: ToonMesh,
	post_process: PostProcessStack,
	output: RenderTarget,
	camera: Camera3D,
}

//==============================================================================
/// 바닥 위에 선 캡슐 하나.
//==============================================================================
fn read_capsule_occlusion() -> CapsuleOcclusion {
	CapsuleOcclusion { capsules: vec![OcclusionCapsule { start: [0.0, 0.35, 0.0], end: [0.0, 1.25, 0.0], radius: 0.3 }], ..CapsuleOcclusion::default() }
}

impl FloorScene {
	//==============================================================================
	/// 렌더러, 바닥, 후처리 짓기. (LDR 길, 블룸 끔, 캡슐 가림 켬)
	//==============================================================================
	fn new(gl: &GlContext) -> FloorScene {
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_hdr_output(false);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#d09050", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let floor = renderer.create_mesh(gl, &builder.read_arrays()).expect("바닥");
		let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, use_float_color: false, ..PostProcessStackOptions::default() }).expect("후처리");
		post_process.set_bloom(false, 0.0, 1.0, 2.0);
		post_process.set_capsule_occlusion(Some(&read_capsule_occlusion()));
		let output = RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, false, None).expect("출력 판");
		let mut camera = Camera3D::new();
		camera.set_perspective(0.75, 0.1, 40.0);
		camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		camera.look_at(Vector3::create(2.5, 3.0, 3.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		FloorScene { renderer, floor, post_process, output, camera }
	}

	//==============================================================================
	/// 바닥을 그리기 줄로 그려 출력 판의 화소를 읽는다. (material 이 None 이면 툰 몸)
	//==============================================================================
	fn draw_frame(&mut self, gl: &GlContext, material: Option<&LitMaterial>) -> Vec<u8> {
		self.output.bind(gl);
		self.post_process.begin(gl, [0.0; 3]);
		{
			let mut queue = DrawQueue3D::new();
			queue.set_post_process(Some(&mut self.post_process));
			queue.add_mesh(&self.floor, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: material.map(|material| material as &dyn crate::MeshMaterial), ..ToonDrawOptions::default() });
			queue.draw(gl, &mut self.renderer, &self.camera);
		}
		self.post_process.end(gl, self.output.get_framebuffer(), [0, 0, WIDTH as i32, HEIGHT as i32]);
		self.output.bind(gl);
		read_framebuffer_pixels(gl)
	}

	//==============================================================================
	/// 모서리 어둠 판의 화소.
	//==============================================================================
	fn read_occlusion_pixels(&self, gl: &GlContext) -> Vec<u8> {
		read_texture_pixels(gl, self.post_process.get_ambient_occlusion_texture().expect("모서리 어둠 판"))
	}
}

//==============================================================================
/// 묶인 판의 화소. (아래 줄부터 RGBA)
//==============================================================================
fn read_framebuffer_pixels(gl: &GlContext) -> Vec<u8> {
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 텍스처의 화소.
//==============================================================================
fn read_texture_pixels(gl: &GlContext, texture: GlTexture) -> Vec<u8> {
	unsafe {
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).expect("프레임버퍼");
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		let pixels = read_framebuffer_pixels(gl);
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, None);
		crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
		pixels
	}
}

//==============================================================================
/// 화소의 RGB.
//==============================================================================
fn read_pixel(pixels: &[u8], probe: (usize, usize)) -> [u8; 3] {
	let index = (probe.1 * WIDTH + probe.0) * 4;
	[pixels[index], pixels[index + 1], pixels[index + 2]]
}

//==============================================================================
/// 화면 값을 선형으로. (감마 2.2)
//==============================================================================
fn to_linear(value: u8) -> f64 {
	(value as f64 / 255.0).powf(2.2)
}

//==============================================================================
/// 선형을 화면 값으로. (감마 2.2)
//==============================================================================
fn to_screen(value: f64) -> f64 {
	value.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0
}

//==============================================================================
/// 다중 반사의 손셈. (Jimenez 외 2016 식 33)
//==============================================================================
fn read_multi_bounce(visibility: f64, albedo: f64) -> f64 {
	let cubic_term = 2.0404 * albedo - 0.3324;
	let square_term = 4.7951 * albedo - 0.6417;
	let linear_term = 2.7552 * albedo + 0.6903;
	(((visibility * cubic_term - square_term) * visibility + linear_term) * visibility).max(visibility).min(1.0)
}

//==============================================================================
/// 탐침의 색이 손셈과 한도 안인지.
//==============================================================================
fn assert_near(name: &str, probe: (usize, usize), actual: [u8; 3], expected: [f64; 3]) {
	println!("{} {:?}: {:?} (손셈 {:.1?})", name, probe, actual, expected);
	assert!((0..3).all(|channel| (actual[channel] as f64 - expected[channel]).abs() <= TOLERANCE), "{} {:?}: {:?} (손셈 {:.1?})", name, probe, actual, expected);
}

//==============================================================================
/// 고정 색, 다중 반사, 직접 빛 몫이 손셈과 원본의 값에 맞고, 처음 값이면 바이트까지 그대로다.
//==============================================================================
#[test]
fn occlusion_color_matches_hand_calculation() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = FloorScene::new(gl);
	assert_eq!((scene.post_process.get_ambient_occlusion_color(), scene.post_process.is_ambient_occlusion_multi_bounce()), (DARK, false), "처음 값");
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("floor"), ..LitMaterialOptions::default() });
	for ((body_name, first_probe_colors), material) in PROBE_TABLE.into_iter().zip([None, Some(&lit_material)]) {
		// 바탕빛만. (하늘과 땅이 모두 1 이라 화면의 선형 값이 바탕색이다)
		scene.renderer.set_light([0.0, -1.0, 0.0], DARK, [1.0; 3], [1.0; 3]);
		scene.post_process.set_ambient_occlusion_color(DARK);
		scene.post_process.set_ambient_occlusion_multi_bounce(false);
		scene.post_process.set_capsule_occlusion(None);
		let open_pixels = scene.draw_frame(gl, material);
		scene.post_process.set_capsule_occlusion(Some(&read_capsule_occlusion()));
		let plain_pixels = scene.draw_frame(gl, material);
		let occlusion_pixels = scene.read_occlusion_pixels(gl);
		let visibility_list = PROBE_LIST.map(|probe| read_pixel(&occlusion_pixels, probe)[0] as f64 / 255.0);
		let albedo_list = PROBE_LIST.map(|probe| read_pixel(&open_pixels, probe).map(to_linear));
		assert!(visibility_list[0] < 0.75 && visibility_list[1] > visibility_list[0] && visibility_list[2] < 1.0 && visibility_list[3] == 1.0, "{}: 탐침의 보임 {:?}", body_name, visibility_list);
		let check_probes = |pixels: &[u8], name: &str, first_expected: [u8; 3], read_expected: &dyn Fn(f64, f64, usize) -> f64| {
			for (index, probe) in PROBE_LIST.into_iter().enumerate() {
				let expected = std::array::from_fn(|channel| to_screen(read_expected(albedo_list[index][channel], visibility_list[index], channel)));
				assert_near(&format!("{} {}", body_name, name), probe, read_pixel(pixels, probe), expected);
			}
			let first_color = read_pixel(pixels, PROBE_LIST[0]);
			assert!((0..3).all(|channel| first_color[channel].abs_diff(first_expected[channel]) <= 1), "{} {}: {:?} (원본 {:?})", body_name, name, first_color, first_expected);
		};
		check_probes(&plain_pixels, "검정", first_probe_colors[0], &|albedo, visibility, _channel| albedo * visibility);
		scene.post_process.set_ambient_occlusion_color(COLOR);
		let colored_pixels = scene.draw_frame(gl, material);
		check_probes(&colored_pixels, "고정 색", first_probe_colors[1], &|albedo, visibility, channel| albedo * (COLOR[channel] + (1.0 - COLOR[channel]) * visibility));
		scene.post_process.set_ambient_occlusion_multi_bounce(true);
		let bounced_pixels = scene.draw_frame(gl, material);
		check_probes(&bounced_pixels, "다중 반사", first_probe_colors[2], &|albedo, visibility, _channel| albedo * read_multi_bounce(visibility, albedo));
		scene.post_process.set_ambient_occlusion_color(DARK);
		assert!(scene.draw_frame(gl, material) == bounced_pixels, "{}: 다중 반사를 켜면 색을 쓰지 않음", body_name);
		let open_color = read_pixel(&open_pixels, PROBE_LIST[3]);
		assert_eq!((read_pixel(&colored_pixels, PROBE_LIST[3]), read_pixel(&bounced_pixels, PROBE_LIST[3])), (open_color, open_color), "{}: 트인 곳은 그대로", body_name);
		scene.post_process.set_ambient_occlusion_multi_bounce(false);
		assert!(scene.draw_frame(gl, material) == plain_pixels, "{}: 처음 값으로 돌리면 바이트까지 같음", body_name);
		assert!(scene.renderer.get_ambient_occlusion_color() == DARK && !scene.renderer.is_ambient_occlusion_multi_bounce() && scene.renderer.get_ambient_occlusion_texture().is_none(), "{}: 그린 뒤 렌더러의 값이 돌아옴", body_name);

		// 직접 빛만. (해가 바로 위라 램프와 N.L 이 1, 직접 빛 몫 0.6)
		scene.renderer.set_light([0.0, -1.0, 0.0], [1.0; 3], DARK, DARK);
		scene.post_process.set_ambient_occlusion_parameters(0.5, 0.5, 0.6);
		scene.post_process.set_ambient_occlusion_color(COLOR);
		scene.post_process.set_capsule_occlusion(None);
		let sun_pixels = scene.draw_frame(gl, material);
		scene.post_process.set_capsule_occlusion(Some(&read_capsule_occlusion()));
		let sun_colored_pixels = scene.draw_frame(gl, material);
		for (index, probe) in PROBE_LIST.into_iter().enumerate() {
			let sun_color = read_pixel(&sun_pixels, probe);
			let expected = std::array::from_fn(|channel| {
				let occlusion = COLOR[channel] + (1.0 - COLOR[channel]) * visibility_list[index];
				to_screen(to_linear(sun_color[channel]) * (1.0 - 0.6 * (1.0 - occlusion)))
			});
			assert_near(&format!("{} 직접 빛", body_name), probe, read_pixel(&sun_colored_pixels, probe), expected);
		}
		let first_color = read_pixel(&sun_colored_pixels, PROBE_LIST[0]);
		assert!((0..3).all(|channel| first_color[channel].abs_diff(first_probe_colors[3][channel]) <= 1), "{} 직접 빛: {:?} (원본 {:?})", body_name, first_color, first_probe_colors[3]);
		scene.post_process.set_ambient_occlusion_parameters(0.5, 0.5, 0.0);
	}
	// 값 다듬기와 렌더러에 바로 걸기.
	scene.post_process.set_ambient_occlusion_color([-1.0, 0.5, 3.0]);
	assert_eq!(scene.post_process.get_ambient_occlusion_color(), [0.0, 0.5, 1.0], "색은 0 ~ 1 로 자름");
	scene.renderer.set_ambient_occlusion_texture(scene.post_process.get_ambient_occlusion_texture(), 0.0);
	scene.renderer.set_ambient_occlusion_color(COLOR, true);
	assert_eq!((scene.renderer.get_ambient_occlusion_color(), scene.renderer.is_ambient_occlusion_multi_bounce()), (COLOR, true), "렌더러에 바로 건 색");
	scene.renderer.set_ambient_occlusion_texture(None, 0.0);
	assert_eq!((scene.renderer.get_ambient_occlusion_color(), scene.renderer.is_ambient_occlusion_multi_bounce()), (DARK, false), "텍스처를 풀면 처음 값");
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}

//==============================================================================
/// 색을 건 후처리의 줄을 미리 지으면 첫 그리기에서 프로그램을 짓지 않는다.
//==============================================================================
#[test]
fn prewarm_builds_colored_variants() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut scene = FloorScene::new(gl);
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("floor"), ..LitMaterialOptions::default() });
	scene.renderer.set_light([0.0, -1.0, 0.0], [1.0; 3], [0.4; 3], [0.2; 3]);
	scene.post_process.set_ambient_occlusion_color(COLOR);
	scene.post_process.prewarm(gl, ToonPostProcessPrewarmOptions { is_ambient_occlusion_prepass_drawn: true, ..ToonPostProcessPrewarmOptions::default() }).wait(gl, &mut scene.post_process);
	let mut built_count_list = Vec::new();
	for is_prewarmed in [true, false] {
		scene.output.bind(gl);
		if !is_prewarmed {
			scene.post_process.begin(gl, [0.0; 3]);
		}
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		{
			let mut queue = DrawQueue3D::new();
			queue.set_post_process(Some(&mut scene.post_process));
			queue.add_mesh(&scene.floor, &Matrix4::create_identity(), ToonDrawOptions::default());
			queue.add_mesh(&scene.floor, &Matrix4::create_translation(0.0, -1.0, 0.0), ToonDrawOptions { mesh_material: Some(&lit_material), ..ToonDrawOptions::default() });
			if is_prewarmed {
				scene.renderer.prewarm_draw_queue(gl, &queue).wait(gl, &mut scene.renderer);
			}
			else {
				queue.draw(gl, &mut scene.renderer, &scene.camera);
			}
		}
		built_count_list.push(BUILT_SOURCE_LOG.with(|log| log.borrow().len()));
	}
	scene.post_process.end(gl, scene.output.get_framebuffer(), [0, 0, WIDTH as i32, HEIGHT as i32]);
	assert!(built_count_list[0] > 0 && built_count_list[1] == 0, "미리 지으면 첫 그리기에서 짓지 않음 ({:?})", built_count_list);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}
