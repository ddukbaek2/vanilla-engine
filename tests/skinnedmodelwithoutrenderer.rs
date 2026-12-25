//==============================================================================
//! 렌더러 없이 읽은 스킨 모형과, 벡터와 배열 바꾸기의 찍기 시험. (원본 tests/graphics3d/skinnedmodelwithoutrendererchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)의 160 x 120 프레임버퍼에 예제 ancientmountain 의 fox.glb (걷기 0.4 초)와 mannequin.fbx 를 그린다.
//!   렌더러를 주고 읽은 것과 렌더러 없이 읽은 것을 공통 길 둘(ToonRenderer::draw_skinned_model, 그림자를 받는 땅과 함께 DrawQueue3D::add_skinned_model)과
//!   옛 렌더러 둘(SkinnedModelRenderer, HumanSkinRenderer)로 그려 바이트까지 같은지 본다. 받기 손잡이, 퓨처, 바이트로 읽기 모두 본다.
//! - 자산 캐시: 렌더러 없이 읽은 뒤 렌더러로 읽거나 그 반대거나 함께 읽어도 자산 하나를 나눠 쓴다. (올린 수와 컨텍스트를 잃은 뒤는 src/graphics3d/skinnedmodel.rs 의 단위 시험)
//! - 그림자 행렬 셋이 Vector3 와 `into()` 로 바꾼 [x, y, z] 배열에 같은 값을 내고, 원본과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test skinnedmodelwithoutrenderer
//==============================================================================
use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use vanilla::{
	create_box_geometry, Camera3D, CharacterShadowBounds, DrawQueue3D, Engine, EngineConfiguration, GlContext, HumanSkinRenderer, LightEnvironment, Matrix4, MeshBuilder, ShadowMap, SkinnedModel, SkinnedModelAsset, SkinnedModelRenderer, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, Vector3,
};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;
const FOX_PATH: &str = "examples/assets/ancientmountain/fox.glb";
const MANNEQUIN_PATH: &str = "examples/assets/ancientmountain/mannequin.fbx";
/// 원본 시험이 찍은 장면 칸의 그림자 행렬. (초점 [12.3, 1.7, -4.9], 방향 [-0.4, -1, -0.3], 덮기 30, 0.5 ~ 200, 해상도 256)
const SHADOW_ELEMENTS: [f64; 16] = [0.020000001415610313, -0.023851394653320312, -0.0035866755060851574, 0.0, 0.0, 0.01490712072700262, -0.008966688066720963, 0.0, -0.0266666691750288, -0.017888544127345085, -0.0026900065131485462, 0.0, -0.3750000298023224, 0.1796875149011612, 0.046178463846445084, 1.0];

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 그릴 파일. (원본 fileList)
struct ModelFile {
	name: &'static str,
	path: &'static str,
	animation_name: Option<&'static str>,
	scale: f64,
	eye: [f64; 3],
	target: [f64; 3],
	is_fbx: bool,
}

/// 그리는 길 넷의 렌더러. (원본 createStage)
struct Stage {
	framebuffer: glow::Framebuffer,
	toon_renderer: ToonRenderer,
	ground: ToonMesh,
	shadow_map: ShadowMap,
	skinned_model_renderer: SkinnedModelRenderer,
	human_skin_renderer: HumanSkinRenderer,
}

impl Stage {
	//==============================================================================
	/// 짓기. (색 텍스처와 깊이 렌더버퍼를 단 프레임버퍼와 렌더러 셋)
	//==============================================================================
	fn new(gl: &GlContext) -> Stage {
		let framebuffer = unsafe {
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
			framebuffer
		};
		let mut toon_renderer = ToonRenderer::new(gl).expect("시험 실패: 툰 렌더러");
		toon_renderer.set_light([-0.45, -0.76, -0.47], [1.0, 0.95, 0.9], [0.35, 0.4, 0.5], [0.2, 0.2, 0.15]);
		let mut ground_builder = MeshBuilder::new();
		ground_builder.add_part(&create_box_geometry(400.0, 2.0, 400.0), &Matrix4::create_translation(0.0, -1.0, 0.0), "#a0b0a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let ground = toon_renderer.create_mesh(gl, &ground_builder.read_arrays()).expect("시험 실패: 땅");
		Stage {
			framebuffer,
			toon_renderer,
			ground,
			shadow_map: ShadowMap::new(gl, 512).expect("시험 실패: 그림자 판"),
			skinned_model_renderer: SkinnedModelRenderer::new(gl, None, None).expect("시험 실패: 스킨 모형 렌더러"),
			human_skin_renderer: HumanSkinRenderer::new(gl).expect("시험 실패: 사람 피부 렌더러"),
		}
	}

	//==============================================================================
	/// 판을 묶고 비우기. (바탕 (41, 51, 66))
	//==============================================================================
	fn clear(&self, gl: &GlContext) {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.enable(glow::DEPTH_TEST);
			gl.disable(glow::CULL_FACE);
			gl.clear_color(0.16, 0.2, 0.26, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 그린 것 읽기. (GL 오류가 있으면 멈춘다)
	//==============================================================================
	fn read(&self, gl: &GlContext) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
			assert_eq!(gl.get_error(), glow::NO_ERROR, "시험 실패: GL 오류");
		}
		pixels
	}

	//==============================================================================
	/// 네 길로 그리기. (원본 drawAll)
	//==============================================================================
	fn draw_all(&mut self, gl: &GlContext, model: &mut SkinnedModel, file: &ModelFile) -> Vec<(&'static str, Vec<u8>)> {
		let mut camera = Camera3D::new();
		camera.set_perspective(std::f64::consts::PI / 3.0, 1.0, 2000.0);
		camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		camera.look_at(file.eye.into(), file.target.into(), Vector3::up());
		let view_projection_matrix = camera.get_view_projection_matrix();
		let model_matrix = Matrix4::create_scale(file.scale, file.scale, file.scale);
		let mut picture_list = Vec::new();

		self.toon_renderer.set_shadow(None, 0.8);
		self.clear(gl);
		self.toon_renderer.begin_frame_with_matrices(gl, &camera.get_view_matrix(), &camera.get_projection_matrix());
		self.toon_renderer.draw_skinned_model(gl, model, &model_matrix, ToonDrawOptions::default(), &[]);
		self.toon_renderer.end_frame(gl);
		picture_list.push(("direct", self.read(gl)));

		self.shadow_map.update_light_matrix(file.target.into(), self.toon_renderer.get_sun_direction().into(), 200.0, 1.0, 800.0);
		self.toon_renderer.set_shadow(Some(&self.shadow_map), 0.8);
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&self.ground, &Matrix4::create_identity(), ToonDrawOptions::default());
		queue.add_skinned_model(model, &model_matrix, ToonDrawOptions::default(), &[]);
		queue.draw_shadows(gl, &mut self.toon_renderer, &self.shadow_map);
		self.clear(gl);
		queue.draw(gl, &mut self.toon_renderer, &camera);
		drop(queue);
		picture_list.push(("queue", self.read(gl)));

		self.clear(gl);
		self.skinned_model_renderer.set_sun_direction(0.45, 0.76, 0.47);
		self.skinned_model_renderer.set_fog_range(300.0, 800.0);
		self.skinned_model_renderer.draw(gl, model, view_projection_matrix.get_elements(), model_matrix.get_elements(), file.eye[0], file.eye[1], file.eye[2]);
		picture_list.push(("skinned", self.read(gl)));

		self.clear(gl);
		self.human_skin_renderer.draw(gl, model, view_projection_matrix.get_elements(), model_matrix.get_elements(), file.eye[0], file.eye[1], file.eye[2]);
		picture_list.push(("human", self.read(gl)));
		picture_list
	}
}

//==============================================================================
/// 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks_exact(4).zip(second.chunks_exact(4)).filter(|(first_pixel, second_pixel)| first_pixel != second_pixel).count()
}

//==============================================================================
/// 바탕색이 아닌 화소 수. (바탕 (41, 51, 66))
//==============================================================================
fn count_lit(pixels: &[u8]) -> usize {
	pixels.chunks_exact(4).filter(|pixel| pixel[0] != 41 || pixel[1] != 51 || pixel[2] != 66).count()
}

//==============================================================================
/// 자세 걸기. (클립을 틀고 0.4 초)
//==============================================================================
fn pose_model(mut model: SkinnedModel, animation_name: Option<&str>) -> SkinnedModel {
	if let Some(animation_name) = animation_name {
		model.play_animation(animation_name, 0.0);
	}
	model.update(0.4);
	model
}

//==============================================================================
/// 퓨처를 엔진 작업으로 끝내기. (데스크탑 파일 읽기는 맡기는 자리의 첫 폴링에 끝난다, 그래픽을 빌리지 않은 동안 부른다)
//==============================================================================
fn finish_load(engine: &Engine, model_future: impl Future<Output = Result<SkinnedModel, String>> + 'static) -> SkinnedModel {
	let model_slot = Rc::new(RefCell::new(None));
	let task_model_slot = model_slot.clone();
	engine.spawn_task(move |_engine_context| async move {
		*task_model_slot.borrow_mut() = Some(model_future.await);
	});
	let model_result = model_slot.borrow_mut().take();
	model_result.expect("시험 실패: 퓨처가 끝나지 않음").expect("시험 실패: 퓨처의 모형")
}

//==============================================================================
/// 자산 하나를 나눠 쓰는지.
//==============================================================================
fn is_same_asset(first: &SkinnedModel, second: &SkinnedModel) -> bool {
	Rc::ptr_eq(first.get_asset().expect("자산"), second.get_asset().expect("자산"))
}

//==============================================================================
/// 그림자 행렬 셋. (원본 readShadow, 자리와 방향을 convert 로 바꿔 준다)
//==============================================================================
fn read_shadow(gl: &GlContext, convert: fn([f64; 3]) -> Vector3, focus_step: f64) -> Vec<f64> {
	let mut shadow_map = ShadowMap::new(gl, 256).expect("시험 실패: 그림자 판");
	shadow_map.set_focus_step(focus_step);
	shadow_map.update_light_matrix(convert([12.3, 1.7, -4.9]), convert([-0.4, -1.0, -0.3]), 30.0, 0.5, 200.0);
	shadow_map.update_character_light_matrix(convert([2.1, 0.9, 1.3]), convert([-0.2, -1.0, 0.35]), 1.2, 0.1, 20.0);
	let mut values: Vec<f64> = shadow_map.get_light_view_projection_matrix().get_elements().iter().map(|value| *value as f64).collect();
	values.extend(shadow_map.get_character_light_view_projection_matrix().get_elements().iter().map(|value| *value as f64));
	values.extend(shadow_map.get_focus_position());
	values.extend(shadow_map.get_character_focus_position());
	shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.9, 0.0], radius: 1.0 }, CharacterShadowBounds { center: [1.5, 0.9, 0.4], radius: 1.0 }], convert([-0.4, -1.0, -0.3]), 0.1);
	values.extend(shadow_map.get_character_light_view_projection_matrix().get_elements().iter().map(|value| *value as f64));
	values.extend(shadow_map.get_character_focus_position());
	shadow_map.destroy(gl);
	values
}

//==============================================================================
fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let mut check_count = 0u32;
	let mut stage = Stage::new(engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)").get_gl());

	// 1. 렌더러를 주고 읽은 것과 렌더러 없이 읽은 것. (퓨처와 바이트, GLB 와 FBX, 캐시를 비워 저마다 따로 올린다)
	let file_list = [
		ModelFile { name: "fox.glb", path: FOX_PATH, animation_name: Some("Walk"), scale: 1.0, eye: [110.0, 50.0, 60.0], target: [0.0, 40.0, 0.0], is_fbx: false },
		ModelFile { name: "mannequin.fbx", path: MANNEQUIN_PATH, animation_name: None, scale: 50.0, eye: [70.0, 60.0, 100.0], target: [0.0, 45.0, 0.0], is_fbx: true },
	];
	for file in &file_list {
		SkinnedModelAsset::clear_cache();
		let renderer = &stage.skinned_model_renderer;
		let given_model = if file.is_fbx { finish_load(&engine, SkinnedModel::load_from_fbx_url_async(&engine, file.path, renderer)) } else { finish_load(&engine, SkinnedModel::load_from_url_async(&engine, file.path, renderer)) };
		let mut given_model = pose_model(given_model, file.animation_name);
		SkinnedModelAsset::clear_cache();
		let plain_model = if file.is_fbx { finish_load(&engine, SkinnedModel::load_from_fbx_url_async_without_renderer(&engine, file.path)) } else { finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, file.path)) };
		let mut plain_model = pose_model(plain_model, file.animation_name);
		let load_handle = if file.is_fbx { SkinnedModel::load_from_fbx_url(&engine, file.path) } else { SkinnedModel::load_from_url(&engine, file.path) };
		let graphic = engine.get_graphic().expect("그래픽");
		let gl = graphic.get_gl();
		SkinnedModelAsset::clear_cache();
		let mut plain_handle_model = pose_model(load_handle.create_model_without_renderer(gl).expect("시험 실패: 받기가 끝나지 않음").expect("시험 실패: 손잡이의 모형"), file.animation_name);
		let bytes = std::fs::read(file.path).expect("시험 실패: 모형 파일");
		let plain_bytes_model = if file.is_fbx { SkinnedModel::load_from_fbx_bytes_without_renderer(gl, &bytes) } else { SkinnedModel::load_from_bytes_without_renderer(gl, &bytes) };
		let mut plain_bytes_model = pose_model(plain_bytes_model.expect("시험 실패: 바이트의 모형"), file.animation_name);

		check(&mut check_count, !is_same_asset(&given_model, &plain_model) && !is_same_asset(&plain_handle_model, &plain_model) && !is_same_asset(&plain_bytes_model, &plain_handle_model), &format!("{}: 견주는 넷이 저마다 따로 올린 자산", file.name));
		check(&mut check_count, given_model.get_shader_program().is_some_and(|shader_program| Rc::ptr_eq(shader_program, &stage.skinned_model_renderer.get_shader_program())), &format!("{}: 준 렌더러의 프로그램을 쥠", file.name));
		check(&mut check_count, plain_model.get_shader_program().is_none() && plain_handle_model.get_shader_program().is_none() && plain_bytes_model.get_shader_program().is_none(), &format!("{}: 렌더러 없이 읽으면 None", file.name));
		let byte_counts: Vec<usize> = [&given_model, &plain_model, &plain_handle_model, &plain_bytes_model].iter().map(|model| model.get_asset().expect("자산").get_gpu_byte_count()).collect();
		check(&mut check_count, byte_counts[0] > 0 && byte_counts.iter().all(|byte_count| *byte_count == byte_counts[0]), &format!("{}: 올린 바이트가 같음 ({:?})", file.name, byte_counts));
		let given_pictures = stage.draw_all(gl, &mut given_model, file);
		for (label, model) in [("퓨처", &mut plain_model), ("손잡이", &mut plain_handle_model), ("바이트", &mut plain_bytes_model)] {
			for ((name, given_pixels), (_, plain_pixels)) in given_pictures.iter().zip(stage.draw_all(gl, model, file)) {
				let (lit_count, different_count) = (count_lit(given_pixels), count_different(given_pixels, &plain_pixels));
				check(&mut check_count, lit_count > 500, &format!("{} {}: 그려짐 ({})", file.name, name, lit_count));
				check(&mut check_count, different_count == 0, &format!("{} {}: {}로 렌더러 없이 읽은 것이 바이트까지 같음 (다른 화소 {})", file.name, name, label, different_count));
			}
		}
		println!("{} 그려진 화소 {:?}", file.name, given_pictures.iter().map(|(name, pixels)| (*name, count_lit(pixels))).collect::<Vec<_>>());
		for model in [&mut given_model, &mut plain_model, &mut plain_handle_model, &mut plain_bytes_model] {
			model.destroy(gl);
		}
	}

	// 2. 자산 나눠 쓰기. (렌더러 없이 읽은 뒤 렌더러로, 렌더러로 읽은 뒤 렌더러 없이, 함께 받기)
	let skinned_program = stage.skinned_model_renderer.get_shader_program();
	SkinnedModelAsset::clear_cache();
	let mut plain_first = finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	let mut given_second = finish_load(&engine, SkinnedModel::load_from_url_async(&engine, FOX_PATH, &stage.skinned_model_renderer));
	let mut plain_third = finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	check(&mut check_count, is_same_asset(&plain_first, &given_second) && is_same_asset(&plain_first, &plain_third) && SkinnedModelAsset::get_cached_count() == 1, "렌더러 없이 읽은 뒤 렌더러로 읽어도 자산 하나");
	check(&mut check_count, given_second.get_shader_program().is_some_and(|shader_program| Rc::ptr_eq(shader_program, &skinned_program)) && Rc::ptr_eq(given_second.get_shared_material(0).expect("머티리얼").get_shader_program(), &skinned_program), "머티리얼이 그 렌더러의 프로그램을 참조함");
	let destroy_all = |model_list: &mut [&mut SkinnedModel]| {
		let graphic = engine.get_graphic().expect("그래픽");
		for model in model_list.iter_mut() {
			model.destroy(graphic.get_gl());
		}
	};
	destroy_all(&mut [&mut plain_first, &mut given_second, &mut plain_third]);
	check(&mut check_count, SkinnedModelAsset::get_cached_count() == 0, "마지막 모델을 지우면 캐시에서 빠짐");

	let mut given_first = finish_load(&engine, SkinnedModel::load_from_url_async(&engine, FOX_PATH, &stage.skinned_model_renderer));
	let mut plain_second = finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	check(&mut check_count, is_same_asset(&given_first, &plain_second), "렌더러로 읽은 뒤 렌더러 없이 읽어도 나눠 씀");
	destroy_all(&mut [&mut given_first, &mut plain_second]);

	let together_futures = (SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH), SkinnedModel::load_from_url_async(&engine, "examples/assets/./ancientmountain/fox.glb", &stage.skinned_model_renderer), SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	let mut together_first = finish_load(&engine, together_futures.0);
	let mut together_second = finish_load(&engine, together_futures.1);
	let mut together_third = finish_load(&engine, together_futures.2);
	check(&mut check_count, is_same_asset(&together_first, &together_second) && is_same_asset(&together_first, &together_third) && SkinnedModelAsset::get_cached_count() == 1, "함께 받아도 자산 하나");
	destroy_all(&mut [&mut together_first, &mut together_second, &mut together_third]);

	let mut first_renderer_model = finish_load(&engine, SkinnedModel::load_from_url_async(&engine, FOX_PATH, &stage.human_skin_renderer));
	let mut second_renderer_model = finish_load(&engine, SkinnedModel::load_from_url_async(&engine, FOX_PATH, &stage.skinned_model_renderer));
	let mut any_renderer_model = finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	check(&mut check_count, !is_same_asset(&first_renderer_model, &second_renderer_model) && is_same_asset(&any_renderer_model, &first_renderer_model), "렌더러마다의 자산은 전처럼 따로, 렌더러 없이는 먼저 넣은 것");
	destroy_all(&mut [&mut first_renderer_model, &mut second_renderer_model, &mut any_renderer_model]);

	// 그래픽을 고치려고 빌린 동안 부탁해도 패닉하지 않고, 다 받은 뒤에 찾아 나눠 쓴다.
	let mut held_first = finish_load(&engine, SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH));
	let held_graphic = engine.get_graphic_mut();
	let held_future = SkinnedModel::load_from_url_async_without_renderer(&engine, FOX_PATH);
	drop(held_graphic);
	let mut held_second = finish_load(&engine, held_future);
	check(&mut check_count, is_same_asset(&held_first, &held_second), "그래픽을 빌린 동안 부탁해도 나눠 씀");
	destroy_all(&mut [&mut held_first, &mut held_second]);

	// 3. 벡터와 배열.
	let graphic = engine.get_graphic().expect("그래픽");
	let gl = graphic.get_gl();
	let create_vector = |values: [f64; 3]| Vector3::create(values[0], values[1], values[2]);
	for focus_step in [0.0, 0.5] {
		check(&mut check_count, read_shadow(gl, create_vector, focus_step) == read_shadow(gl, <[f64; 3]>::into, focus_step), "그림자 행렬 셋이 Vector3 와 배열에 같음");
	}
	let shadow_values = read_shadow(gl, Vector3::from, 0.0);
	check(&mut check_count, SHADOW_ELEMENTS.iter().zip(&shadow_values).all(|(expected, value)| (expected - value).abs() < 1e-6), &format!("그림자 행렬이 원본과 같은 값 ({:?})", &shadow_values[..16]));
	let mut light_environment = LightEnvironment::new();
	light_environment.set_sun_direction(Vector3::create(-0.4, -1.0, -0.3).into());
	check(&mut check_count, light_environment.get_sun_direction() == [-0.4, -1.0, -0.3], "벡터를 배열로 바꿔 장면 빛에");
	stage.skinned_model_renderer.set_sun_direction(0.4, 1.0, 0.3);
	check(&mut check_count, stage.skinned_model_renderer.get_light_environment().get_sun_direction() == light_environment.get_sun_direction(), "SkinnedModelRenderer::set_sun_direction 은 장면 빛과 부호가 반대");
	println!("skinnedmodelwithoutrenderer 시험 {} 개 통과", check_count);
}
