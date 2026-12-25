//==============================================================================
//! 옛 겉모습 Lit 재질과 스킨 모형 렌더러의 공통 그리기 길 찍기 시험. (원본 tests/graphics3d/legacylitmaterialchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 320 x 240 판에 같은 장면을 두 렌더러로 그려 견준다.
//!   전용 셰이더: "vanilla/lit" 을 준 SkinnedModelRenderer(유니폼을 걸어 그린다), 공통 길: 셰이더를 주지 않은 SkinnedModelRenderer(옛 겉모습 재질로 그린다).
//! - 1. 같음: 여우(노멀 없음), 마네킹(텍스처와 노멀 맵), 모프와 재질 둘인 모형을 그림자 거르기 셋, 추가 빛과 점광 그림자, 캐릭터 칸과 그림자 꿰뚫음, 환경맵과 프로브와 라이트맵, 카메라 상대, 재질의 스텐실과 차례와 컷아웃까지 그려 화면이 바이트까지 같다.
//!   전용 셰이더의 길이 읽지 않는 재질 값(그림자 드리우기와 받기, 간접광, 안개, 면 버리기, 깊이 시험, 알파 문턱, 섞기)을 정해 두어도 같다. 그리고 난 뒤의 GL 상태도 같다.
//! - 2. 더 받는 것: 꼴로 준 디졸브, LOD 교차 페이드, 틴트, 모서리 어둠이 걸리고, 빈 꼴은 꼴 없는 것과 차이 1 안이고, 끄면 처음 화면으로 돌아온다. 디졸브는 그림자 깊이에도 걸린다. 콜백(on_before_draw)이 불린다.
//! - 3. 그리기 줄: add_to_draw_queue 로 담아 get_renderer_3d 로 그린 화면이 바로 그린 것과 차이 1 안이고, 화면 공간 바깥선과 그림자 드리우기와 툰 모형이 같이 든다. 툰의 그리기 뒤에도 전용 깊이가 거부되지 않는다.
//! - 4. 재질: LegacyLitMaterial::from 은 재질마다 하나이고 원본을 따라간다. 대체 소스와 셰이더를 준 렌더러는 줄에 담기지 않는다.
//! - 5. 미리 지은 거르기는 다시 짓지 않는다. (prepare_mesh_material 이 첫 그리기의 변형을 짓는지는 lib 시험 prepared_mesh_material_builds_the_drawn_program 이 센다)
//! - 6. 참조 프로그램(get_shader_program 들)을 게임이 직접 쓴 렌더러는 그 프로그램으로 그려 1 의 모든 장면이 같고, 유니폼 블록 자리를 바꾼 것이 전용 셰이더의 렌더러와 같게 화면과 그림자에 나온다. 참조로 넘기기만 한 렌더러는 공통 길에 남는다.
//! - 원본의 Unlit 재질을 쥔 드로어블과 apply 를 덮어쓴 재질과 프로그램 함수를 덮어쓴 파생 렌더러는 러스트에 없다. (드로어블의 재질은 LitMaterial 이고 상속이 없다)
//! - VANILLA_BENCH_LEGACY_LIT=<모형 수> 를 주면 시험 대신 그 수의 마네킹을 두 길로 그리는 CPU 시간을 찍는다. (--release 로 잰다)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test legacylitmaterial
//==============================================================================
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	create_box_geometry, CharacterShadowBounds, CompareFunction, CullMode, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, GlContext, IndirectSource, LegacyLitMaterial, LineDrawOptions, LightProbeGroup, LightProbeGroupOptions, Lightmap,
	LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MeshMaterial, OutlineWidthUnit, PostProcessStack, PostProcessStackOptions, ProceduralSky, ReflectionProbeGroup, ReflectionProbeOptions, ScreenOutline, ShaderLibrary, ShaderProgram, ShadowAtlas, ShadowFilter, ShadowMap, SkinnedModel, SkinnedModelRenderer,
	SphericalHarmonics, StencilOperation, StencilState, ToonBlendMode, ToonDissolveMode, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const EYE_LIST: [[f64; 3]; 2] = [[2.1, 1.7, 3.6], [-2.7, 1.1, 2.4]];
const CLEAR_PIXEL: [u8; 3] = [51, 64, 89];

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &Cell<u32>, condition: bool, message: &str) {
	check_count.set(check_count.get() + 1);
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 두 화면의 다른 화소 수와 가장 큰 채널 차이.
//==============================================================================
fn compare(first: &[u8], second: &[u8]) -> (usize, i32) {
	first.chunks(4).zip(second.chunks(4)).fold((0, 0), |(different_count, maximum), (left, right)| {
		let difference = (0..4).map(|channel| (left[channel] as i32 - right[channel] as i32).abs()).max().unwrap_or(0);
		(different_count + usize::from(difference > 0), maximum.max(difference))
	})
}

//==============================================================================
/// 비운 색이 아닌 화소 수.
//==============================================================================
fn count_covered(pixels: &[u8]) -> usize {
	pixels.chunks(4).filter(|pixel| pixel[..3] != CLEAR_PIXEL).count()
}

//==============================================================================
/// 모형 하나의 자리. (가로 돌림과 배)
//==============================================================================
fn create_placed_matrix(x: f64, z: f64, angle: f64, scale: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, 0.0, z);
	matrix.multiply(&Matrix4::create_rotation_y(angle));
	matrix.multiply(&Matrix4::create_scale(scale, scale, scale));
	matrix
}

/// 장면 하나. (받을 그림자 판, 그리기 앞의 설정)
struct Scene<'s> {
	shadow_map: Option<&'s RefCell<ShadowMap>>,
	has_character_shadow: bool,
	is_double_sided: bool,
	/// 렌더 원점. (카메라 상대로 그린다)
	origin: Option<[f64; 3]>,
	/// 그림자를 드리운 뒤 그리기 앞에 부른다.
	set_up: &'s dyn Fn(&mut SkinnedModelRenderer),
	/// 모형마다 그리기 앞에 부른다. (모형 번호)
	before_model: &'s dyn Fn(&mut SkinnedModelRenderer, usize),
}

impl Default for Scene<'_> {
	//==============================================================================
	/// 그림자 없는 장면.
	//==============================================================================
	fn default() -> Self {
		Scene { shadow_map: None, has_character_shadow: false, is_double_sided: false, origin: None, set_up: &|_renderer| {}, before_model: &|_renderer, _index| {} }
	}
}

/// 그리는 자리.
struct Stage<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	sun_direction: Vector3,
	model_list: RefCell<Vec<(SkinnedModel, Matrix4)>>,
}

impl Stage<'_> {
	//==============================================================================
	/// 판을 묶고 비우기.
	//==============================================================================
	fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.2, 0.25, 0.35, 1.0);
			self.gl.depth_mask(true);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 지금 판의 화소.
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
	/// 그린 뒤의 GL 상태.
	//==============================================================================
	fn read_state(&self) -> Vec<i32> {
		let mut state = Vec::new();
		unsafe {
			for name in [glow::DEPTH_FUNC, glow::CULL_FACE_MODE, glow::FRONT_FACE, glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::STENCIL_FUNC, glow::STENCIL_REF, glow::STENCIL_WRITEMASK, glow::STENCIL_PASS_DEPTH_PASS, glow::ACTIVE_TEXTURE, glow::FRAMEBUFFER_BINDING, glow::VERTEX_ARRAY_BINDING, glow::DEPTH_WRITEMASK] {
				state.push(self.gl.get_parameter_i32(name));
			}
			for name in [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::SCISSOR_TEST, glow::STENCIL_TEST] {
				state.push(self.gl.is_enabled(name) as i32);
			}
			let mut viewport = [0i32; 4];
			self.gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
			state.extend(viewport);
		}
		state
	}

	//==============================================================================
	/// 보기와 투영.
	//==============================================================================
	fn read_view(&self, eye: [f64; 3], is_relative: bool) -> (Matrix4, Matrix4) {
		let target = Vector3::create(0.0, 0.7, 0.0);
		let up = Vector3::create(0.0, 1.0, 0.0);
		let view_matrix = if is_relative { Matrix4::create_look_at(Vector3::create(0.0, 0.0, 0.0), Vector3::create(target.x - eye[0], target.y - eye[1], target.z - eye[2]), up) } else { Matrix4::create_look_at(Vector3::create(eye[0], eye[1], eye[2]), target, up) };
		(view_matrix, Matrix4::create_perspective(0.75, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0))
	}

	//==============================================================================
	/// 장면 하나를 그린다. (그림자 깊이는 그 렌더러의 draw_depth 로, 부르는 쪽이 건 상태는 두 렌더러에 같다)
	//==============================================================================
	fn draw_scene(&self, renderer: &mut SkinnedModelRenderer, scene: &Scene, eye: [f64; 3], options: Option<ToonDrawOptions>, depth_options: Option<ToonDrawOptions>) -> (Vec<u8>, Vec<i32>) {
		let gl = self.gl;
		let mut model_list = self.model_list.borrow_mut();
		if let Some(shadow_map) = scene.shadow_map {
			let light_direction = self.sun_direction.multiply_scalar(-1.0);
			shadow_map.borrow_mut().update_light_matrix(Vector3::create(0.0, 0.6, 0.0), light_direction, 4.0, 0.5, 30.0);
			let light_elements = shadow_map.borrow().get_light_view_projection_matrix().elements;
			shadow_map.borrow().begin_render(gl);
			unsafe {
				gl.disable(glow::BLEND);
				gl.disable(glow::CULL_FACE);
			}
			for (model, matrix) in model_list.iter_mut() {
				match depth_options {
					Some(depth_options) => {
						renderer.draw_depth_with_options(gl, model, &light_elements, &matrix.elements, depth_options, &[]);
					}
					None => {
						renderer.draw_depth(gl, model, &light_elements, &matrix.elements);
					}
				}
			}
			if scene.has_character_shadow {
				shadow_map.borrow_mut().fit_character_light_matrix(&[CharacterShadowBounds { center: [0.7, 0.9, -0.2], radius: 1.1 }], light_direction, 0.1);
				let character_elements = shadow_map.borrow().get_character_light_view_projection_matrix().elements;
				shadow_map.borrow().begin_character_render(gl);
				let (model, matrix) = &mut model_list[1];
				renderer.draw_depth(gl, model, &character_elements, &matrix.elements);
			}
		}
		renderer.set_sun_direction(self.sun_direction.x, self.sun_direction.y, self.sun_direction.z);
		renderer.set_fog_color(0.62, 0.72, 0.86);
		renderer.set_fog_range(3.0, 9.0);
		(scene.set_up)(renderer);
		self.bind();
		unsafe {
			gl.enable(glow::DEPTH_TEST);
			gl.depth_func(glow::LEQUAL);
			if scene.is_double_sided {
				gl.disable(glow::CULL_FACE);
			}
			else {
				gl.enable(glow::CULL_FACE);
			}
		}
		let world_eye: [f64; 3] = std::array::from_fn(|axis| eye[axis] + scene.origin.map_or(0.0, |origin| origin[axis]));
		let (view_matrix, mut view_projection_matrix) = self.read_view(eye, scene.origin.is_some());
		view_projection_matrix.multiply(&view_matrix);
		renderer.set_render_origin(scene.origin.map(|_| world_eye));
		for (index, (model, matrix)) in model_list.iter_mut().enumerate() {
			(scene.before_model)(renderer, index);
			match options {
				Some(options) => {
					renderer.draw_with_options(gl, model, &view_projection_matrix.elements, &matrix.elements, world_eye[0], world_eye[1], world_eye[2], options, &[]);
				}
				None => {
					renderer.draw_with_world_offset(gl, model, &view_projection_matrix.elements, &matrix.elements, world_eye[0], world_eye[1], world_eye[2], scene.origin);
				}
			}
		}
		renderer.set_render_origin(None);
		let state = self.read_state();
		unsafe {
			gl.disable(glow::CULL_FACE);
		}
		(self.read_pixels(), state)
	}

	//==============================================================================
	/// 지금 쓰는 프로그램 번호.
	//==============================================================================
	fn read_current_program(&self) -> i32 {
		unsafe { self.gl.get_parameter_i32(glow::CURRENT_PROGRAM) }
	}
}

//==============================================================================
/// 전용 셰이더로 그리는 렌더러. (유니폼을 걸어 그린다)
//==============================================================================
fn create_uniform_renderer(gl: &GlContext) -> SkinnedModelRenderer {
	SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").expect("vanilla/lit")).expect("전용 셰이더 렌더러")
}

//==============================================================================
/// 셰이더를 주지 않은 렌더러. (공통 길)
//==============================================================================
fn create_common_renderer(gl: &GlContext) -> SkinnedModelRenderer {
	SkinnedModelRenderer::new(gl, None, None).expect("공통 길 렌더러")
}

//==============================================================================
/// 프로그램 객체의 번호.
//==============================================================================
fn read_program_name(shader_program: &ShaderProgram) -> i32 {
	shader_program.get_program().0.get() as i32
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	if let Some(model_count) = std::env::var("VANILLA_BENCH_LEGACY_LIT").ok().and_then(|value| value.parse::<usize>().ok()) {
		run_bench(gl, model_count);
		return;
	}
	let check_count = Cell::new(0u32);
	let check = |condition: bool, message: &str| check(&check_count, condition, message);
	let framebuffer = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, WIDTH as i32, HEIGHT as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		framebuffer
	};
	let asset_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
	let load_model = |path: &str| SkinnedModel::load_from_bytes_without_renderer(gl, &std::fs::read(asset_path.join(path)).expect("모형 파일")).expect("모형");
	let mut fox = load_model("examples/assets/ancientmountain/fox.glb");
	fox.play_animation("Walk", 0.0);
	fox.update(0.3);
	let mut mannequin = load_model("examples/assets/ancientmountain/mannequin_female.glb");
	let clip_name = mannequin.get_animation_name_list()[0].clone();
	mannequin.play_animation(&clip_name, 0.0);
	mannequin.update(0.4);
	let mut morph_model = load_model("tests/assets/skinnedqueue.glb");
	morph_model.update(0.0);
	let stage = Stage {
		gl,
		framebuffer,
		sun_direction: Vector3::create(0.5, 0.8, 0.35).normalize(),
		model_list: RefCell::new(vec![(fox, create_placed_matrix(-0.9, 0.6, 0.5, 0.0123)), (mannequin, create_placed_matrix(0.7, -0.2, -0.4, 0.93)), (morph_model, create_placed_matrix(0.1, -1.4, 0.3, 0.37))]),
	};
	let read_error = || unsafe { gl.get_error() };

	// 1. 같은 장면.
	let scene_count = Cell::new(0);
	let compare_scene = |name: &str, scene: &Scene| {
		let mut uniform_renderer = create_uniform_renderer(gl);
		let mut common_renderer = create_common_renderer(gl);
		// 참조 프로그램을 직접 쓴 렌더러. (유니폼까지 걸어 본다)
		let mut touched_renderer = create_common_renderer(gl);
		let touched_program = touched_renderer.get_shader_program();
		touched_program.use_program(gl);
		unsafe {
			gl.uniform_3_f32(touched_program.get_uniform_location(gl, "baseColorFactor").as_ref(), 0.9, 0.1, 0.1);
		}
		let (mut different_count, mut maximum, mut touched_different_count, mut drawn_count, mut is_state_same) = (0, 0, 0, 0, true);
		for eye in EYE_LIST {
			let (uniform_pixels, uniform_state) = stage.draw_scene(&mut uniform_renderer, scene, eye, None, None);
			let (common_pixels, common_state) = stage.draw_scene(&mut common_renderer, scene, eye, None, None);
			let difference = compare(&uniform_pixels, &common_pixels);
			different_count += difference.0;
			maximum = maximum.max(difference.1);
			is_state_same &= uniform_state == common_state;
			touched_different_count += compare(&uniform_pixels, &stage.draw_scene(&mut touched_renderer, scene, eye, None, None).0).0;
			drawn_count += count_covered(&uniform_pixels);
		}
		let error = read_error();
		println!("  {}: 다른 화소 {}, 가장 큰 차이 {}, 그린 화소 {}, 참조 프로그램을 쓴 렌더러 {}, GL 오류 {}", name, different_count, maximum, drawn_count, touched_different_count, error);
		check(drawn_count > 8000, &format!("{}: 모형이 그려짐 ({})", name, drawn_count));
		// 두 프로그램의 셈이 같아도 묶는 꼴은 GPU 컴파일러가 정한다. 맥에서는 바이트까지 같고, 다른 기계는 끝자리와 윤곽의 화소 몇을 봐준다.
		check(if cfg!(target_os = "macos") { different_count == 0 } else { different_count as f64 <= drawn_count as f64 * 0.002 }, &format!("{}: 전용 셰이더와 같은 화면 (다른 화소 {}, 가장 큰 차이 {})", name, different_count, maximum));
		check(is_state_same, &format!("{}: 그린 뒤의 GL 상태가 같음", name));
		check(touched_different_count == 0, &format!("{}: 참조 프로그램을 쓴 렌더러의 화면 ({})", name, touched_different_count));
		check(error == 0, &format!("{}: GL 오류 없음 ({})", name, error));
		common_renderer.destroy(gl);
		touched_renderer.destroy(gl);
		scene_count.set(scene_count.get() + 1);
	};
	let shadow_map = RefCell::new(ShadowMap::new(gl, 512).expect("그림자 판"));
	let set_raw_shadow = |renderer: &mut SkinnedModelRenderer| {
		let shadow_map = shadow_map.borrow();
		renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(&shadow_map.get_light_view_projection_matrix().elements), 1.0 / 512.0);
		renderer.set_shadow_strength(0.85);
	};
	compare_scene("그림자 없음", &Scene::default());
	compare_scene("3x3 그림자", &Scene { shadow_map: Some(&shadow_map), set_up: &set_raw_shadow, ..Scene::default() });
	for (name, shadow_filter) in [("hard 그림자", ShadowFilter::Hard), ("PCSS 그림자", ShadowFilter::Pcss16)] {
		compare_scene(name, &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
			renderer.set_shadow_filter(shadow_filter);
			set_raw_shadow(renderer);
		}, ..Scene::default() });
	}
	compare_scene("끈 그림자", &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
		set_raw_shadow(renderer);
		renderer.set_shadow_enabled(false);
	}, ..Scene::default() });
	let shadow_atlas = RefCell::new(ShadowAtlas::new(gl, 512, 256).expect("아틀라스"));
	let point_light_list = [
		ToonPointLight { position: [0.2, 1.6, 1.4], color: [1.0, 0.7, 0.4], intensity: 2.4, range: 5.0, casts_shadow: true, ..ToonPointLight::default() },
		ToonPointLight { position: [-1.4, 2.2, 0.4], color: [0.3, 0.6, 1.0], intensity: 3.0, range: 6.0, direction: Some([0.5, -1.0, 0.0]), inner_cone_angle: 0.3, outer_cone_angle: 0.7, ..ToonPointLight::default() },
	];
	// 아틀라스에 드리우는 모형. (그리기 앞이라 draw_scene 이 쥔 목록과 겹치지 않게 따로 읽는다)
	let atlas_model_list = RefCell::new(vec![(load_model("examples/assets/ancientmountain/fox.glb"), create_placed_matrix(-0.9, 0.6, 0.5, 0.0123)), (load_model("examples/assets/ancientmountain/mannequin_female.glb"), create_placed_matrix(0.7, -0.2, -0.4, 0.93))]);
	for (model, _) in atlas_model_list.borrow_mut().iter_mut() {
		model.update(0.0);
	}
	compare_scene("추가 빛과 점광 그림자", &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
		set_raw_shadow(renderer);
		let light_source_list = {
			let light_environment = renderer.get_light_environment_mut();
			light_environment.set_fill_light([0.4, -0.2, 0.7], [0.1, 0.12, 0.18]);
			light_environment.set_point_lights(&point_light_list);
			light_environment.read_shadow_light_sources()
		};
		shadow_atlas.borrow_mut().update_lights(&light_source_list);
		let shadow_atlas = shadow_atlas.borrow();
		shadow_atlas.begin_render(gl);
		for tile_index in 0..shadow_atlas.get_tile_count() {
			shadow_atlas.begin_tile(gl, tile_index);
			for (model, matrix) in atlas_model_list.borrow_mut().iter_mut() {
				renderer.draw_depth(gl, model, &shadow_atlas.get_tile(tile_index).view_projection_matrix.elements, &matrix.elements);
			}
		}
		renderer.get_light_environment_mut().set_shadow_atlas(Some(&shadow_atlas), 0.9);
	}, ..Scene::default() });
	let character_shadow_map = RefCell::new(ShadowMap::new(gl, 512).expect("캐릭터 칸 판"));
	character_shadow_map.borrow_mut().set_character_shadow_enabled(gl, true);
	character_shadow_map.borrow_mut().set_character_resolution(gl, 256);
	let set_character_shadow = |renderer: &mut SkinnedModelRenderer| renderer.set_shadow(Some(&character_shadow_map.borrow()), 0.9);
	let receive_character = |renderer: &mut SkinnedModelRenderer, index: usize| renderer.set_receives_character_shadow(index == 1);
	let character_scene = Scene { shadow_map: Some(&character_shadow_map), has_character_shadow: true, set_up: &set_character_shadow, before_model: &receive_character, ..Scene::default() };
	compare_scene("캐릭터 칸", &character_scene);
	let mannequin_material = stage.model_list.borrow().get(1).map(|(model, _)| model.get_drawable_list()[0].material.clone()).expect("마네킹 재질");
	mannequin_material.set_shadow_extinction(2.0);
	compare_scene("그림자 꿰뚫음", &character_scene);
	mannequin_material.set_shadow_extinction(0.0);
	let environment_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() }).expect("환경맵");
	environment_map.build(gl);
	compare_scene("환경맵", &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
		set_raw_shadow(renderer);
		renderer.get_light_environment_mut().set_environment_map(Some(&environment_map));
	}, ..Scene::default() });
	let reflection_probes = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브");
	let reflection_probe = reflection_probes.add_probe(ReflectionProbeOptions { position: [0.0, 1.0, 0.0], minimum: [-1.5, 0.0, -1.5], maximum: [1.5, 2.0, 1.5], blend_distance: 0.4, ..ReflectionProbeOptions::default() });
	let face_list: Vec<Vec<f32>> = [[4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0], [3.0, 3.0, 0.0], [0.0, 3.0, 3.0], [3.0, 0.0, 3.0]].iter().map(|color: &[f32; 3]| vec![color[0], color[1], color[2], 1.0]).collect();
	reflection_probes.set_probe_faces(gl, &reflection_probe, &face_list, 1).expect("프로브 채우기");
	let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-2.0, 0.0, -2.0], maximum: [2.0, 2.0, 2.0], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
	for index in 0..light_probes.get_probe_count() {
		let harmonics = SphericalHarmonics::create_from_function(|direction| [0.4 + 0.01 * (index % 3) as f64 + 0.2 * direction[1], 0.4, 0.5 - 0.02 * index as f64], 64, 32);
		light_probes.set_probe_harmonics(index, Some(&harmonics));
	}
	compare_scene("프로브", &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
		set_raw_shadow(renderer);
		let light_environment = renderer.get_light_environment_mut();
		light_environment.set_environment_map(Some(&environment_map));
		light_environment.set_reflection_probes(Some(&reflection_probes));
		light_environment.set_light_probes(Some(&light_probes));
	}, ..Scene::default() });
	let lightmap = Lightmap::create_from_pixels(gl, 2, 2, &[0.3, 0.4, 0.5, 1.0, 0.8, 0.6, 0.4, 1.0, 0.2, 0.7, 0.3, 1.0, 0.5, 0.5, 0.9, 1.0], None).expect("라이트맵");
	compare_scene("라이트맵", &Scene { shadow_map: Some(&shadow_map), set_up: &|renderer| {
		set_raw_shadow(renderer);
		renderer.get_light_environment_mut().set_lightmaps(std::slice::from_ref(&lightmap));
		renderer.set_lightmap(Some(0), [0.5, 0.5, 0.25, 0.25]);
	}, ..Scene::default() });
	// 첫 모형을 그린 뒤에 켠 라이트맵 쌍삼차 읽기. (바뀜 차례 번호를 올리지 않는 설정도 다음 그리기에 걸린다)
	let set_plain_lightmap = |renderer: &mut SkinnedModelRenderer| {
		renderer.get_light_environment_mut().set_lightmaps(std::slice::from_ref(&lightmap));
		renderer.get_light_environment_mut().set_lightmap_bicubic(false);
		renderer.set_lightmap(Some(0), [1.0, 1.0, 0.0, 0.0]);
	};
	let set_bicubic_after_first = |renderer: &mut SkinnedModelRenderer, index: usize| {
		if index == 1 {
			renderer.get_light_environment_mut().set_lightmap_bicubic(true);
		}
	};
	let plain_lightmap_pixels = stage.draw_scene(&mut create_common_renderer(gl), &Scene { set_up: &set_plain_lightmap, ..Scene::default() }, EYE_LIST[0], None, None).0;
	let bicubic_scene = Scene { set_up: &set_plain_lightmap, before_model: &set_bicubic_after_first, ..Scene::default() };
	let bicubic_change = compare(&plain_lightmap_pixels, &stage.draw_scene(&mut create_common_renderer(gl), &bicubic_scene, EYE_LIST[0], None, None).0).0;
	check(bicubic_change > 300, &format!("그리는 사이에 켠 쌍삼차 읽기 ({})", bicubic_change));
	compare_scene("그리는 사이에 켠 쌍삼차 읽기", &bicubic_scene);
	compare_scene("카메라 상대", &Scene { origin: Some([100000.0, 0.0, -250000.0]), ..Scene::default() });
	// 모프: 표정을 움직인 모형.
	for drawable in stage.model_list.borrow_mut()[2].0.get_drawable_list_mut().iter_mut() {
		drawable.morph_weights.fill(0.6);
	}
	let shadow_scene = Scene { shadow_map: Some(&shadow_map), set_up: &set_raw_shadow, ..Scene::default() };
	compare_scene("모프", &shadow_scene);
	// 재질: 차례, 스텐실, 깊이 비교, 깊이 쓰기, 값으로 지은 것, 오파시티 맵으로 버리는 것, 비운 자리가 있는 옛 생성자.
	let pattern = {
		let renderer = ToonRenderer::new(gl).expect("텍스처를 지을 렌더러");
		renderer.create_texture(gl, 2, 2, &[255, 255, 255, 255, 40, 200, 90, 120, 90, 60, 220, 0, 255, 180, 20, 255], ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("무늬")
	};
	let read_materials = |model_index: usize| -> Vec<Rc<LitMaterial>> { stage.model_list.borrow()[model_index].0.get_drawable_list().iter().map(|drawable| drawable.material.clone()).collect() };
	let set_material = |model_index: usize, drawable_index: usize, material: Rc<LitMaterial>| stage.model_list.borrow_mut()[model_index].0.set_material(drawable_index, material).expect("재질 걸기");
	let saved_material_list = read_materials(2);
	let cutout = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.5, 0.3], roughness_factor: 0.4, base_color_texture: Some(pattern), ..LitMaterialOptions::default() });
	cutout.set_texture("opacityTexture", 8, Some(pattern));
	cutout.set_use_alpha_cutout(true);
	cutout.get_material_base().set_stencil_state(Some(StencilState { reference: 3, compare: CompareFunction::Always, pass_operation: StencilOperation::Replace, ..StencilState::default() }));
	let late = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.2, 0.5, 0.9], metallic_factor: 0.6, roughness_factor: 0.3, emissive_factor: [0.05, 0.0, 0.1], ..LitMaterialOptions::default() });
	late.get_material_base().set_render_queue(1900);
	late.get_material_base().set_depth_write(false);
	late.get_material_base().set_depth_compare(CompareFunction::Less);
	set_material(2, 0, Rc::new(cutout));
	set_material(2, 1, Rc::new(late));
	compare_scene("재질의 상태", &shadow_scene);
	let reference_renderer = create_uniform_renderer(gl);
	let unbound = LitMaterial::new(reference_renderer.get_shader_program());
	unbound.set_base_color_factor([0.7, 0.8, 0.2]);
	unbound.set_base_color_texture(Some(pattern));
	set_material(2, 0, Rc::new(unbound));
	compare_scene("비운 자리", &shadow_scene);
	for (index, material) in saved_material_list.iter().enumerate() {
		set_material(2, index, material.clone());
	}
	// 전용 셰이더의 길이 읽지 않는 재질 값: 정해 두어도 화면과 그림자가 그대로다.
	let original_material_table: Vec<Vec<Rc<LitMaterial>>> = (0..3).map(read_materials).collect();
	let ignored_value_list: [(&str, &dyn Fn(&LitMaterial)); 8] = [
		("casts_shadow", &|material| material.get_material_base().set_casts_shadow(false)),
		("receives_shadow", &|material| material.get_material_base().set_receives_shadow(false)),
		("receives_indirect", &|material| material.get_material_base().set_receives_indirect(IndirectSource::Hemisphere)),
		("receives_fog", &|material| material.get_material_base().set_receives_fog(false)),
		("cull_mode", &|material| material.get_material_base().set_cull_mode(CullMode::Front)),
		("depth_test", &|material| material.get_material_base().set_depth_test(false)),
		("alpha_cutoff", &|material| material.get_material_base().set_alpha_cutoff(0.9)),
		("blend_mode", &|material| {
			material.get_material_base().set_blend_mode(Some(ToonBlendMode::Alpha));
			material.set_opacity(0.5);
		}),
	];
	for (name, apply_value) in ignored_value_list {
		for (model_index, material_list) in original_material_table.iter().enumerate() {
			for (index, material) in material_list.iter().enumerate() {
				let changed_material = material.create_instance();
				apply_value(&changed_material);
				set_material(model_index, index, Rc::new(changed_material));
			}
		}
		compare_scene(&format!("읽지 않는 값 {}", name), &shadow_scene);
	}
	for (model_index, material_list) in original_material_table.iter().enumerate() {
		for (index, material) in material_list.iter().enumerate() {
			set_material(model_index, index, material.clone());
		}
	}
	check(scene_count.get() == 24, "견준 장면 수");

	// 2. 꼴로 켜는 공통 기능.
	let eye = EYE_LIST[0];
	let mut feature_renderer = create_common_renderer(gl);
	let base = stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, None, None).0;
	let base_count = count_covered(&base);
	let empty = compare(&base, &stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(ToonDrawOptions::default()), None).0);
	check(empty.1 <= 1, &format!("빈 꼴은 꼴 없는 것과 차이 1 안 ({:?})", empty));
	let dissolve_options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.5, ..ToonDrawOptions::default() };
	let gone_options = ToonDrawOptions { dissolve_amount: 1.0, ..dissolve_options };
	let dissolved = stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(dissolve_options), None).0;
	let dissolved_count = count_covered(&dissolved);
	check((dissolved_count as f64) < base_count as f64 * 0.9 && dissolved_count as f64 > base_count as f64 * 0.1, &format!("디졸브가 모형의 한쪽을 녹임 ({} / {})", dissolved_count, base_count));
	check(count_covered(&stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(gone_options), None).0) == 0, "디졸브 1 은 모두 녹음");
	let depth_dissolve = compare(&base, &stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, None, Some(gone_options)).0).0;
	check(depth_dissolve > 50, &format!("디졸브한 그림자는 지지 않음 ({})", depth_dissolve));
	let lod_count = count_covered(&stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(ToonDrawOptions { lod_fade: 0.5, ..ToonDrawOptions::default() }), None).0);
	check((lod_count as f64 - base_count as f64 * 0.5).abs() < base_count as f64 * 0.08, &format!("LOD 교차 페이드 0.5 는 화소 절반 ({} / {})", lod_count, base_count));
	let read_average = |pixels: &[u8]| -> [f64; 3] { std::array::from_fn(|channel| pixels.chunks(4).map(|pixel| pixel[channel] as f64).sum::<f64>() / (WIDTH * HEIGHT) as f64) };
	let base_average = read_average(&base);
	let tint_average = read_average(&stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(ToonDrawOptions { tint_color: [1.0, 0.2, 0.2, 1.0], ..ToonDrawOptions::default() }), None).0);
	check(tint_average[1] < base_average[1] - 1.0 && tint_average[2] < base_average[2] - 1.0, "틴트가 초록과 파랑을 줄임");
	// 모서리 어둠: 드로어블을 선의 판에 그려 셈한 텍스처를 걸고 바로 그린다.
	let mut occlusion_stack = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, sample_count: 1, ..PostProcessStackOptions::default() }).expect("후처리");
	occlusion_stack.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
	let (occlusion_view, occlusion_projection) = stage.read_view(eye, false);
	stage.bind();
	{
		let prepass = occlusion_stack.get_ambient_occlusion_prepass(gl).expect("선의 판");
		prepass.begin_line_ids(gl, &occlusion_view, &occlusion_projection);
		for (index, (model, matrix)) in stage.model_list.borrow().iter().enumerate() {
			for (drawable_index, drawable) in model.get_drawable_list().iter().enumerate() {
				let options = LineDrawOptions { joint_matrices: Some(&model.get_skin_list()[drawable.skin_index].joint_matrix_array), mesh_material: Some(&*drawable.material), ..LineDrawOptions::default() };
				prepass.draw_mesh(gl, model.get_drawable_mesh(drawable_index).expect("드로어블"), matrix, index as u32 + 1, options);
			}
		}
		prepass.end_line_ids(gl);
	}
	let occlusion_texture = occlusion_stack.draw_ambient_occlusion_with_prepass(gl, &occlusion_view, &occlusion_projection).expect("모서리 어둠");
	feature_renderer.set_ambient_occlusion_texture(Some(occlusion_texture), 0.5);
	let occluded = stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, None, None).0;
	feature_renderer.set_ambient_occlusion_texture(None, 0.0);
	let darker_count = base.chunks(4).zip(occluded.chunks(4)).filter(|(left, right)| (right[1] as i32) < left[1] as i32 - 3).count();
	let brighter_count = base.chunks(4).zip(occluded.chunks(4)).filter(|(left, right)| right[1] as i32 > left[1] as i32 + 1).count();
	check(darker_count > 200 && brighter_count == 0, &format!("모서리 어둠이 구석을 어둡게 함 ({}, 밝아진 화소 {})", darker_count, brighter_count));
	check(compare(&base, &stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, None, None).0).0 == 0, "꼴과 모서리 어둠을 빼면 처음 화면");
	let red_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [1.0, 0.0, 0.0], ..UnlitMaterialOptions::default() });
	let unlit_pixels = stage.draw_scene(&mut feature_renderer, &Scene::default(), eye, Some(ToonDrawOptions { mesh_material: Some(&red_material), ..ToonDrawOptions::default() }), None).0;
	check(unlit_pixels.chunks(4).any(|pixel| pixel[0] > 200 && pixel[1] < 120), "꼴로 준 Unlit 재질의 셰이딩 모형으로 그림");
	// 드로어블의 LitMaterial 을 꼴로 주면 새 겉모습이고, 그것을 따라가는 옛 겉모습 재질을 주면 처음 화면과 차이 1 안이다.
	let fox_material = stage.model_list.borrow()[0].0.get_drawable_list()[0].material.clone();
	let fox_legacy_material = LegacyLitMaterial::from(&fox_material);
	let draw_fox = |mesh_material: Option<&dyn MeshMaterial>| {
		stage.bind();
		let (fox_view, mut fox_view_projection) = stage.read_view(eye, false);
		fox_view_projection.multiply(&fox_view);
		unsafe {
			gl.enable(glow::DEPTH_TEST);
		}
		let (model, matrix) = &mut stage.model_list.borrow_mut()[0];
		feature_renderer.draw_with_options(gl, model, &fox_view_projection.elements, &matrix.elements, eye[0], eye[1], eye[2], ToonDrawOptions { mesh_material, ..ToonDrawOptions::default() }, &[]);
		stage.read_pixels()
	};
	let own_pixels = draw_fox(None);
	let (new_look, legacy_look) = (compare(&own_pixels, &draw_fox(Some(&*fox_material))), compare(&own_pixels, &draw_fox(Some(&fox_legacy_material))));
	check(new_look.0 > 500 && legacy_look.1 <= 1, &format!("드로어블의 재질을 주면 새 겉모습, 옛 겉모습 재질을 주면 처음 화면 ({:?}, {:?})", new_look, legacy_look));
	// 콜백: 몸과 그림자 깊이마다 불리고, 콜백이 건 유니폼이 다음 그리기에 남지 않는다.
	let callback_count = Cell::new([0u32; 2]);
	let count_draw = |_program: &ShaderProgram, _gl: &GlContext, kind: vanilla::ToonProgramKind| {
		let mut counts = callback_count.get();
		counts[usize::from(kind == vanilla::ToonProgramKind::Depth)] += 1;
		callback_count.set(counts);
	};
	let callback_options = ToonDrawOptions { on_before_draw: Some(&count_draw), ..ToonDrawOptions::default() };
	stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, Some(callback_options), Some(callback_options));
	let drawable_count: usize = stage.model_list.borrow().iter().map(|(model, _)| model.get_drawable_list().len()).sum();
	check(callback_count.get() == [drawable_count as u32; 2], &format!("그리기 콜백이 드로어블마다 불림 ({:?} / {})", callback_count.get(), drawable_count));
	check(compare(&base, &stage.draw_scene(&mut feature_renderer, &shadow_scene, eye, None, None).0).0 == 0, "콜백 뒤의 그리기가 처음 화면");
	let error = read_error();
	check(error == 0, &format!("꼴의 GL 오류 없음 ({})", error));

	// 3. 그리기 줄. (바로 그린 것과 견주고, 바깥선과 툰 모형을 더한다)
	let mut queue_renderer = create_common_renderer(gl);
	let direct = stage.draw_scene(&mut queue_renderer, &Scene { is_double_sided: true, ..Scene { shadow_map: Some(&shadow_map), set_up: &set_raw_shadow, ..Scene::default() } }, eye, None, None).0; // 줄의 옛 겉모습은 양면이다.
	let (view_matrix, projection_matrix) = stage.read_view(eye, false);
	let floor_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(6.0, 0.1, 6.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#c0b0a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		queue_renderer.get_renderer_3d(gl).expect("공통 길의 렌더러").create_mesh(gl, &builder.read_arrays()).expect("바닥")
	};
	let floor_options = ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() };
	// floor_caster 를 주면 툰 바닥을 함께 담고, 모형을 드리우거나(true) 드리우지 않은(false) 그림자를 받게 한다.
	let draw_queue = |renderer: &SkinnedModelRenderer, screen_outline: Option<&mut ScreenOutline>, floor_caster: Option<bool>| -> (bool, Vec<u8>) {
		let model_list = stage.model_list.borrow();
		if let Some(has_caster) = floor_caster {
			let mut shadow_queue = DrawQueue3D::new();
			for (model, matrix) in model_list.iter().filter(|_| has_caster) {
				renderer.add_to_draw_queue(&mut shadow_queue, model, matrix, ToonDrawOptions::default(), &[]);
			}
			shadow_queue.add_mesh(&floor_mesh, &Matrix4::create_identity(), floor_options);
			shadow_queue.draw_shadows(gl, &mut renderer.get_renderer_3d(gl).expect("공통 길의 렌더러"), &shadow_map.borrow());
		}
		let mut queue = DrawQueue3D::new();
		let mut is_added = true;
		for (model, matrix) in model_list.iter() {
			is_added &= renderer.add_to_draw_queue(&mut queue, model, matrix, ToonDrawOptions::default(), &[]);
		}
		if floor_caster.is_some() {
			queue.add_mesh(&floor_mesh, &Matrix4::create_identity(), floor_options);
		}
		queue.set_screen_outline(screen_outline);
		let mut renderer_3d = renderer.get_renderer_3d(gl).expect("공통 길의 렌더러");
		stage.bind();
		queue.draw_with_matrices(gl, &mut renderer_3d, &view_matrix, &projection_matrix);
		(is_added, stage.read_pixels())
	};
	let (is_added, queued) = draw_queue(&queue_renderer, None, None);
	check(is_added, "그리기 줄에 담김");
	let versus_direct = compare(&direct, &queued);
	check(versus_direct.1 <= 1, &format!("줄로 그린 것과 바로 그린 것의 차이 1 안 ({:?})", versus_direct));
	let mut screen_outline = ScreenOutline::new(gl).expect("바깥선");
	screen_outline.set_width(2.0, OutlineWidthUnit::Pixel);
	screen_outline.set_color([1.0, 0.0, 1.0, 1.0]);
	let count_magenta = |pixels: &[u8]| pixels.chunks(4).filter(|pixel| pixel[0] > 200 && pixel[1] < 60 && pixel[2] > 200).count();
	let outline_counts = [count_magenta(&queued), count_magenta(&draw_queue(&queue_renderer, Some(&mut screen_outline), None).1)];
	check(outline_counts[0] == 0 && outline_counts[1] > 300, &format!("화면 공간 바깥선 ({:?})", outline_counts));
	queue_renderer.set_shadow(Some(&shadow_map.borrow()), 0.9);
	let floor_shadow = compare(&draw_queue(&queue_renderer, None, Some(false)).1, &draw_queue(&queue_renderer, None, Some(true)).1).0;
	check(floor_shadow > 300, &format!("툰 바닥에 그림자를 드리움 ({})", floor_shadow));
	// 줄의 렌더러를 빌린 동안의 그리기는 참조 프로그램으로 하고 화면은 같다.
	queue_renderer.set_shadow(None, 0.0);
	let plain_pixels = stage.draw_scene(&mut queue_renderer, &Scene::default(), eye, None, None).0;
	let borrowed_pixels = {
		let _renderer_3d = queue_renderer.get_renderer_3d(gl).expect("공통 길의 렌더러");
		check(queue_renderer.get_renderer_3d(gl).is_none(), "두 번 빌리지 못함");
		stage.bind();
		let mut view_projection_matrix = projection_matrix;
		view_projection_matrix.multiply(&view_matrix);
		unsafe {
			gl.enable(glow::DEPTH_TEST);
			gl.depth_func(glow::LEQUAL);
			gl.enable(glow::CULL_FACE);
		}
		for (model, matrix) in stage.model_list.borrow_mut().iter_mut() {
			queue_renderer.draw(gl, model, &view_projection_matrix.elements, &matrix.elements, eye[0], eye[1], eye[2]);
		}
		unsafe {
			gl.disable(glow::CULL_FACE);
		}
		stage.read_pixels()
	};
	check(compare(&plain_pixels, &borrowed_pixels).0 == 0, "렌더러를 빌린 동안 그린 화면");
	// 툰 재질을 준 바로 그리기 뒤에도 유닛 0 에 비교 깊이가 남지 않아 전용 깊이가 거부되지 않는다.
	let toon_material = vanilla::ToonMaterial::new(vanilla::ToonMaterialChunks::default());
	let first_unit_texture = unsafe {
		gl.active_texture(glow::TEXTURE0);
		gl.bind_texture(glow::TEXTURE_2D, Some(pattern));
		gl.get_parameter_i32(glow::TEXTURE_BINDING_2D)
	};
	stage.draw_scene(&mut queue_renderer, &Scene::default(), eye, Some(ToonDrawOptions { material: Some(&toon_material), ..ToonDrawOptions::default() }), None);
	let kept_texture = unsafe { gl.get_parameter_i32(glow::TEXTURE_BINDING_2D) };
	check(kept_texture == first_unit_texture, "툰 재질을 그린 뒤 유닛 0 의 텍스처가 그대로");
	let error = read_error();
	check(error == 0, &format!("그리기 줄의 GL 오류 없음 ({})", error));

	// 4. 재질.
	let source = Rc::new(LitMaterial::new_with_options(LitMaterialOptions { name: String::from("source"), base_color_factor: [0.5, 0.6, 0.7], ..LitMaterialOptions::default() }));
	let following = LegacyLitMaterial::from(&source);
	check(following.get_material_base().get_id() == LegacyLitMaterial::from(&source).get_material_base().get_id(), "from 은 재질마다 하나");
	check(following.get_shader().get_name() == "vanilla/legacyLit", "셰이더");
	let first_version = following.get_material_base().get_version();
	check(following.get_material_base().get_version() == first_version, "바뀌지 않으면 번호 그대로");
	source.set_base_color_factor([0.9, 0.6, 0.7]);
	let second_version = following.get_material_base().get_version();
	check(second_version > first_version, "원본이 바뀌면 바뀜 차례 번호가 오름");
	source.set_roughness_factor(0.2);
	source.get_material_base().set_stencil_state(Some(StencilState { reference: 5, ..StencilState::default() }));
	check(following.get_material_base().get_version() > second_version && following.get_base_color_factor()[0] == 0.9 && following.get_roughness_factor() == 0.2, "원본을 따라감");
	check(following.get_material_base().get_stencil_state().is_some_and(|stencil_state| stencil_state.reference == 5), "원본의 스텐실을 따라감");
	let instance = following.create_instance();
	instance.get_source_material().expect("사본의 원본").set_base_color_factor([0.0; 3]);
	check(instance.get_base_color_factor() == [0.0; 3] && following.get_base_color_factor()[0] == 0.9, "사본의 원본은 따로");
	let valued = LegacyLitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.1, 0.2, 0.3], opacity: 0.5, ..LegacyLitMaterial::read_default_options() });
	let valued_copy = valued.create_instance();
	check(MeshMaterial::get_opacity(&valued_copy) == 0.5 && valued_copy.get_base_color_factor()[2] == 0.3 && valued_copy.get_source_material().is_none() && valued_copy.get_material_base().get_cull_mode() == CullMode::Off, "값으로 지은 재질의 사본");
	let model_list = stage.model_list.borrow();
	check(!create_uniform_renderer(gl).add_to_draw_queue(&mut DrawQueue3D::new(), &model_list[0].0, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]) && create_uniform_renderer(gl).get_renderer_3d(gl).is_none(), "유니폼을 거는 길은 줄에 담기지 않음");
	drop(model_list);

	// 5. 미리 짓기.
	let mut program_renderer = create_common_renderer(gl);
	program_renderer.set_shadow_filter(ShadowFilter::Hard);
	program_renderer.get_light_environment_mut().set_point_lights(&point_light_list);
	let mut prewarm = program_renderer.prewarm(&[ShadowFilter::Pcss16]);
	check(prewarm.get_total_count() == 2, &format!("미리 짓기 칸 ({})", prewarm.get_total_count()));
	prewarm.wait(gl, &mut program_renderer);
	check(prewarm.is_ready() && program_renderer.prewarm(&[ShadowFilter::Pcss16]).get_total_count() == 0, "미리 지은 거르기는 다시 짓지 않음");
	check(program_renderer.get_shader().map(|shader| shader.get_name()) == Some("vanilla/lit"), "참조 셰이더");

	// 6. 참조 프로그램의 쓰임. (그린 뒤 쓰는 프로그램이 참조 프로그램인지, 프로그램 객체는 그린 뒤에 받는다, 받는 것이 쓰는 것이다)
	let read_is_reference_used = |renderer: &mut SkinnedModelRenderer, options: Option<ToonDrawOptions>| -> bool {
		stage.draw_scene(renderer, &shadow_scene, eye, options, options);
		let current_program = stage.read_current_program();
		current_program == read_program_name(&renderer.get_shader_program())
	};
	let mut passed_renderer = create_common_renderer(gl);
	let passed_material = LitMaterial::new(passed_renderer.get_shader_program());
	let passed_model = SkinnedModel::load_from_bytes(gl, &std::fs::read(asset_path.join("examples/assets/ancientmountain/fox.glb")).expect("여우 파일"), &passed_renderer).expect("여우");
	check(Rc::ptr_eq(passed_material.get_shader_program(), &passed_renderer.get_shader_program()) && passed_model.get_shader_program().is_some_and(|shader_program| Rc::ptr_eq(shader_program, &passed_renderer.get_shader_program())), "참조로 쥔 프로그램");
	check(!read_is_reference_used(&mut passed_renderer, None), "참조로 넘기기만 한 렌더러는 공통 길");
	let touch_list: [(&str, &dyn Fn(&SkinnedModelRenderer)); 4] = [
		("use_program", &|renderer| renderer.get_shader_program().use_program(gl)),
		("get_uniform_location", &|renderer| {
			renderer.get_shader_program().get_uniform_location(gl, "fogColor");
		}),
		("get_active_shader_program", &|renderer| {
			renderer.get_active_shader_program(gl).get_program();
		}),
		("get_depth_shader_program", &|renderer| {
			renderer.get_depth_shader_program().get_program();
		}),
	];
	for (name, touch) in touch_list {
		let mut renderer = create_common_renderer(gl);
		touch(&renderer);
		check(read_is_reference_used(&mut renderer, None), &format!("참조 프로그램을 쓴 렌더러는 그 프로그램으로 그림 ({})", name));
		check(!read_is_reference_used(&mut renderer, Some(dissolve_options)), &format!("꼴을 준 그리기는 공통 길 ({})", name));
		check(compare(&dissolved, &stage.draw_scene(&mut renderer, &shadow_scene, eye, Some(dissolve_options), None).0).0 == 0, &format!("참조 프로그램을 쓴 렌더러의 디졸브 ({})", name));
	}
	// 유니폼 블록 자리: 뼈 행렬 블록을 게임의 버퍼로 돌린다. (몸만, 그림자 깊이만)
	let joint_elements: Vec<f32> = (0..96).flat_map(|_| [0.6f32, 0.0, 0.0, 0.0, 0.0, 0.6, 0.0, 0.0, 0.0, 0.0, 0.6, 0.0, 0.0, 0.3, 0.0, 1.0]).collect();
	let joint_buffer = unsafe {
		let joint_buffer = gl.create_buffer().unwrap();
		gl.bind_buffer(glow::UNIFORM_BUFFER, Some(joint_buffer));
		gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, std::slice::from_raw_parts(joint_elements.as_ptr() as *const u8, joint_elements.len() * 4), glow::STATIC_DRAW);
		gl.bind_buffer_base(glow::UNIFORM_BUFFER, 11, Some(joint_buffer));
		joint_buffer
	};
	for is_depth in [false, true] {
		let name = if is_depth { "그림자 깊이" } else { "몸" };
		let draw_rebound = |mut renderer: SkinnedModelRenderer| {
			let program = if is_depth { renderer.get_depth_shader_program().get_program() } else { renderer.get_shader_program().get_program() };
			unsafe {
				let block_index = gl.get_uniform_block_index(program, "JointBlock").expect("뼈 행렬 블록");
				gl.uniform_block_binding(program, block_index, 11);
			}
			stage.draw_scene(&mut renderer, &shadow_scene, eye, None, None).0
		};
		let uniform_block_pixels = draw_rebound(create_uniform_renderer(gl));
		let common_block_pixels = draw_rebound(create_common_renderer(gl));
		let (changed, different) = (compare(&base, &uniform_block_pixels).0, compare(&uniform_block_pixels, &common_block_pixels).0);
		check(changed > 200 && different == 0, &format!("{}의 유니폼 블록 자리가 전용 셰이더와 같게 나옴 ({}, {})", name, changed, different));
	}
	unsafe {
		gl.bind_buffer_base(glow::UNIFORM_BUFFER, 11, None);
		gl.delete_buffer(joint_buffer);
	}
	let error = read_error();
	check(error == 0, &format!("GL 오류 없음 ({})", error));
	println!("  꼴: 처음 {}, 빈 꼴 {:?}, 디졸브 {}, 그림자 디졸브 {}, LOD {}, 모서리 어둠 {}, 줄 {:?}, 바깥선 {:?}, 바닥 그림자 {}", base_count, empty, dissolved_count, depth_dissolve, lod_count, darker_count, versus_direct, outline_counts, floor_shadow);
	println!("legacylitmaterial 통과 ({} 건 확인)", check_count.get());
}

//==============================================================================
/// 마네킹 여럿을 전용 셰이더의 길과 공통 길로 그리는 CPU 시간 재기. (원본 skinnedmodelqueuebench.mjs 의 옛 길 견주기, 프레임마다 자세를 새로 셈하고 gl.finish 는 재는 사이 밖에서 부른다)
//==============================================================================
fn run_bench(gl: &GlContext, model_count: usize) {
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/mannequin_female.glb")).expect("마네킹 파일");
	let source_model = SkinnedModel::load_from_bytes_without_renderer(gl, &glb_bytes).expect("마네킹");
	let clip_name_list = source_model.get_animation_name_list();
	let mut model_list: Vec<SkinnedModel> = (0..model_count).map(|_| source_model.create_instance().expect("인스턴스")).collect();
	for (index, model) in model_list.iter_mut().enumerate() {
		model.play_animation(&clip_name_list[index % clip_name_list.len()], 0.0);
		model.update(index as f64 * 0.05);
	}
	let matrix_list: Vec<Matrix4> = (0..model_count).map(|index| Matrix4::create_translation((index % 10) as f64, 0.0, 0.0)).collect();
	let mut view_projection_matrix = Matrix4::create_perspective(1.0, 1.0, 0.1, 100.0);
	view_projection_matrix.multiply(&Matrix4::create_look_at(Vector3::create(0.0, 2.0, 6.0), Vector3::create(0.0, 1.0, 0.0), Vector3::up()));
	let mut shadow_map = ShadowMap::new(gl, 64).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 8.0, 0.5, 40.0);
	let light_elements = shadow_map.get_light_view_projection_matrix().elements;
	let framebuffer = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, 64, 64);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		framebuffer
	};
	let create_start = std::time::Instant::now();
	let mut uniform_renderer = create_uniform_renderer(gl);
	let uniform_create_time = create_start.elapsed();
	let create_start = std::time::Instant::now();
	let mut common_renderer = create_common_renderer(gl);
	println!("렌더러 생성: 전용 {:.2} ms, 공통 {:.2} ms", uniform_create_time.as_secs_f64() * 1000.0, create_start.elapsed().as_secs_f64() * 1000.0);
	for renderer in [&mut uniform_renderer, &mut common_renderer] {
		renderer.set_shadow(Some(&shadow_map), 0.8);
	}
	let mut measure = |renderer: &SkinnedModelRenderer, is_depth: bool, frame_count: usize| -> f64 {
		let mut draw_time = 0.0;
		for _ in 0..frame_count {
			for model in model_list.iter_mut() {
				model.update(0.01);
			}
			if is_depth {
				shadow_map.begin_render(gl);
			}
			else {
				unsafe {
					gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
					gl.viewport(0, 0, 64, 64);
				}
			}
			let start = std::time::Instant::now();
			for (model, matrix) in model_list.iter_mut().zip(matrix_list.iter()) {
				if is_depth {
					renderer.draw_depth(gl, model, &light_elements, &matrix.elements);
				}
				else {
					renderer.draw(gl, model, &view_projection_matrix.elements, &matrix.elements, 0.0, 2.0, 6.0);
				}
			}
			draw_time += start.elapsed().as_secs_f64() * 1000.0;
			unsafe {
				gl.finish();
			}
		}
		draw_time / frame_count as f64
	};
	for renderer in [&uniform_renderer, &common_renderer] {
		measure(renderer, true, 60);
		measure(renderer, false, 60);
	}
	for _ in 0..6 {
		println!("전용 깊이 {:.4} 몸 {:.4}  |  공통 깊이 {:.4} 몸 {:.4}", measure(&uniform_renderer, true, 200), measure(&uniform_renderer, false, 200), measure(&common_renderer, true, 200), measure(&common_renderer, false, 200));
	}
}
