//==============================================================================
//! 스킨 모형 렌더러(SkinnedModelRenderer, HumanSkinRenderer)의 캐릭터 그림자 칸, 그림자 꿰뚫음, 재질의 렌더 상태 찍기 시험. (원본 tests/graphics3d/skinnedshadowstatechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 320 x 240 판에 그린다. (직교, 월드 1 이 80 화소, 스킨 모형은 코드로 지은 GLB 의 네모 판들)
//!   스킨 PBR 은 바탕빛을 끈 해 하나라 화소가 해를 받는 몫에 비례하고, 사람 피부는 확산 조도 판(출력 0)을 읽는다. 그림자는 45 도로 비껴 오른쪽으로 0.6 옮겨 진다.
//! - 칸을 켜지 않은 판: set_shadow 로 준 화면이 set_shadow_map 으로 준 화면과 같고, 캐릭터 칸 받기를 켜도 그대로다.
//! - 칸을 켠 판: 장면 칸의 그림자가 칸을 켜지 않은 판과 같은 자리에 나온다. (거르기 셋 x 두 렌더러, 대체 조각 소스와 옛 꼭짓점 꼴의 정점 소스도)
//! - 캐릭터 칸에만 드리운 것은 set_receives_character_shadow(true) 로 그린 모형에만 나온다. 두 칸이 겹친 곳은 한 번만 어둡다. 칸 경계에서 옆 칸을 읽지 않는다.
//! - 그림자 꿰뚫음(LitMaterial::set_shadow_extinction): 벽이 받는 몫이 exp(-k x 가린 것까지의 거리) 와 맞다. (스킨 PBR, 사람 피부, 메시 꼴 Lit) 아주 큰 k 는 보통 그림자와 같다.
//! - 재질의 스텐실, 깊이 비교, 깊이 쓰기 끔, 그리기 차례 값: 스텐실로 가른 화소 수가 손셈과 같다. 그린 뒤 GL 상태가 앞과 같다. (알림과 처음 값인 재질의 GL 부름은 src/graphics3d/stencilstatetests.rs)
//! - 그리기 줄: add_shadow_caster 로 드리운 스킨 모형이 툰 땅에 그림자를 만들고, 바뀔 때만 그리는 판에서도 매 프레임 그린 것과 같다. 줄 안의 단계 콜백에서 그린 스킨 모형이 툰이 쓴 스텐실로 갈린다.
//! - 카메라 상대(set_render_origin)의 화면이 같다. GL 오류가 없다. 탐침 값(끝에 찍는 줄)은 원본 시험과 같은 장면이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test skinnedshadowstate
//==============================================================================
mod plateglb;

use std::cell::RefCell;
use std::rc::Rc;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	CharacterShadowBounds, CompareFunction, DrawQueue3D, DrawStage3D, Engine, EngineConfiguration, GlContext, HumanSkinRenderer, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ShadowAtlas, ShadowCasterOptions, ShadowFilter, ShadowMap, ShadowUpdateMode, SkinnedModel, SkinnedModelRenderer, StencilOperation,
	StencilState, ToonDrawOptions, ToonGeometry, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3, JOINT_BLOCK_GLSL, MORPH_GLSL,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const FILTER_LIST: [ShadowFilter; 3] = [ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16];
const RED: [f64; 3] = [1.0, 0.0, 0.0];
const GREEN: [f64; 3] = [0.0, 1.0, 0.0];
const BLUE: [f64; 3] = [0.0, 0.0, 1.0];

/// 받기 글이 없는 대체 조각 소스.
const CUSTOM_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 lightSpacePosition;
uniform highp sampler2DShadow shadowMapTexture;
uniform float shadowStrength;
uniform float shadowTexelSize;
out vec4 outputColor;
void main() {
	vec3 projected = lightSpacePosition.xyz / lightSpacePosition.w * 0.5 + 0.5;
	float lit = texture(shadowMapTexture, vec3(projected.xy + vec2(shadowTexelSize * 0.25), projected.z - 0.002));
	outputColor = vec4(vec3(mix(1.0, lit, shadowStrength)), 1.0);
}";

//==============================================================================
/// 옛 꼭짓점 꼴의 정점 소스. (0.4.2 의 자리)
//==============================================================================
fn read_old_vertex_source() -> String {
	format!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec3 vertexNormal;
layout(location = 2) in vec2 vertexTextureCoordinate;
layout(location = 3) in uvec4 vertexJoints;
layout(location = 4) in vec4 vertexWeights;
uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
uniform mat4 lightViewProjectionMatrix;
{}
out vec3 worldPosition;
out vec3 worldNormal;
out vec2 fragmentTextureCoordinate;
out vec4 lightSpacePosition;
{}
void main() {{
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vertexNormal;
	applyMorphTargets(morphedPosition, morphedNormal);
	mat4 skinMatrix = vertexWeights.x * jointMatrices[vertexJoints.x] + vertexWeights.y * jointMatrices[vertexJoints.y] + vertexWeights.z * jointMatrices[vertexJoints.z] + vertexWeights.w * jointMatrices[vertexJoints.w];
	worldPosition = (modelMatrix * skinMatrix * vec4(morphedPosition, 1.0)).xyz;
	worldNormal = normalize(mat3(modelMatrix) * mat3(skinMatrix) * normalize(morphedNormal));
	fragmentTextureCoordinate = vertexTextureCoordinate;
	lightSpacePosition = lightViewProjectionMatrix * vec4(worldPosition, 1.0);
	gl_Position = viewProjectionMatrix * vec4(worldPosition, 1.0);
}}", JOINT_BLOCK_GLSL, MORPH_GLSL)
}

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
/// 값이 기대와 허용 폭 안인지.
//==============================================================================
fn is_near(value: f64, expected: f64, tolerance: f64) -> bool {
	(value - expected).abs() <= tolerance
}

//==============================================================================
/// 화소 하나의 빨강. (왼쪽 아래 원점)
//==============================================================================
fn read_red(pixels: &[u8], x: usize, y: usize) -> i32 {
	pixels[(y * WIDTH + x) * 4] as i32
}

//==============================================================================
/// 두 화면의 가장 큰 채널 차이.
//==============================================================================
fn read_largest_difference(first: &[u8], second: &[u8]) -> i32 {
	first.iter().zip(second).map(|(left, right)| (*left as i32 - *right as i32).abs()).max().unwrap_or(0)
}

//==============================================================================
/// 빨강이 두 단계 넘게 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| (left[0] as i32 - right[0] as i32).abs() > 2).count()
}

//==============================================================================
/// 문턱보다 어두운 화소 수. (y 는 bottom 이상 top 미만)
//==============================================================================
fn count_dark(pixels: &[u8], bottom: usize, top: usize, threshold: f64) -> i32 {
	(bottom..top).map(|y| (0..WIDTH).filter(|x| (read_red(pixels, *x, y) as f64) < threshold).count() as i32).sum()
}

//==============================================================================
/// 가장 어두운 빨강.
//==============================================================================
fn read_minimum(pixels: &[u8]) -> i32 {
	pixels.chunks(4).map(|pixel| pixel[0] as i32).min().unwrap_or(255)
}

//==============================================================================
/// 빨강, 초록, 파랑 화소 수.
//==============================================================================
fn read_colors(pixels: &[u8]) -> [usize; 3] {
	std::array::from_fn(|channel| pixels.chunks(4).filter(|pixel| pixel[channel] > 200 && pixel[(channel + 1) % 3] < 50 && pixel[(channel + 2) % 3] < 50).count())
}

//==============================================================================
/// 시험할 두 렌더러. (사람 피부 렌더러의 draw 와 draw_depth 는 제 것을 부른다)
//==============================================================================
enum TestRenderer {
	Pbr(SkinnedModelRenderer),
	Skin(HumanSkinRenderer),
}

impl TestRenderer {
	//==============================================================================
	/// 이름.
	//==============================================================================
	fn get_name(&self) -> &'static str {
		match self {
			TestRenderer::Pbr(_) => "pbr",
			TestRenderer::Skin(_) => "skin",
		}
	}

	//==============================================================================
	/// 바탕 렌더러.
	//==============================================================================
	fn get_base(&mut self) -> &mut SkinnedModelRenderer {
		match self {
			TestRenderer::Pbr(renderer) => renderer,
			TestRenderer::Skin(renderer) => &mut *renderer,
		}
	}

	//==============================================================================
	/// 빛. (면에서 해 쪽 (-1, 0, 1), 스킨 PBR 은 바탕빛 없음, 사람 피부는 키 라이트 하나)
	//==============================================================================
	fn prepare(&mut self) {
		let base = self.get_base();
		base.set_sun_direction(-1.0, 0.0, 1.0);
		base.set_fog_range(1000.0, 2000.0);
		base.get_light_environment_mut().set_light([1.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
		if let TestRenderer::Skin(renderer) = self {
			renderer.set_light(0, -1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0);
			renderer.set_light(1, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
			renderer.set_light(2, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
			renderer.set_ambient_colors([0.0; 3], [0.0; 3], [0.0; 3]);
		}
	}

	//==============================================================================
	/// 깊이 텍스처와 행렬로 그림자 받기.
	//==============================================================================
	fn set_raw_shadow(&mut self, shadow_map: &ShadowMap, strength: f64) {
		let elements = shadow_map.get_light_view_projection_matrix().elements;
		let texel_size = 1.0 / shadow_map.get_resolution() as f64;
		match self {
			TestRenderer::Pbr(renderer) => {
				renderer.set_shadow_map_with_light_angular_radius(Some(shadow_map.get_depth_texture()), Some(&elements), texel_size, shadow_map.get_light_angular_radius());
				renderer.set_shadow_strength(strength);
			}
			TestRenderer::Skin(renderer) => {
				renderer.set_shadow_map_with_light_angular_radius(Some(shadow_map.get_depth_texture()), Some(&elements), texel_size, shadow_map.get_light_angular_radius());
				renderer.set_shadow_strength(strength);
			}
		}
	}

	//==============================================================================
	/// 모형 하나 그리기.
	//==============================================================================
	fn draw(&self, gl: &GlContext, model: &mut SkinnedModel, view_projection_elements: &[f32; 16]) {
		let identity_elements = Matrix4::create_identity().elements;
		match self {
			TestRenderer::Pbr(renderer) => renderer.draw(gl, model, view_projection_elements, &identity_elements, 0.0, 0.0, 10.0),
			TestRenderer::Skin(renderer) => renderer.draw(gl, model, view_projection_elements, &identity_elements, 0.0, 0.0, 10.0),
		}
	}

	//==============================================================================
	/// 모형 하나의 깊이 그리기.
	//==============================================================================
	fn draw_depth(&self, gl: &GlContext, model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16]) {
		let identity_elements = Matrix4::create_identity().elements;
		match self {
			TestRenderer::Pbr(renderer) => renderer.draw_depth(gl, model, light_view_projection_elements, &identity_elements),
			TestRenderer::Skin(renderer) => renderer.draw_depth(gl, model, light_view_projection_elements, &identity_elements),
		}
	}
}

//==============================================================================
/// 색 판과 깊이 판을 붙인 프레임버퍼. (사람 피부는 색 판 넷)
//==============================================================================
fn create_target(gl: &GlContext, color_count: u32, depth_format: u32, depth_attachment: u32) -> GlFramebuffer {
	unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		let mut buffer_list = Vec::new();
		for index in 0..color_count {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, WIDTH as i32, HEIGHT as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0 + index, glow::RENDERBUFFER, Some(renderbuffer));
			buffer_list.push(glow::COLOR_ATTACHMENT0 + index);
		}
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, depth_format, WIDTH as i32, HEIGHT as i32);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, depth_attachment, glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.draw_buffers(&buffer_list);
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	}
}

/// 그리는 자리. (컨텍스트, 판 셋, 보기와 투영)
struct Stage<'g> {
	gl: &'g GlContext,
	color_target: GlFramebuffer,
	skin_target: GlFramebuffer,
	plain_depth_target: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	view_projection_elements: [f32; 16],
}

impl Stage<'_> {
	//==============================================================================
	/// 판을 묶고 비우기. (깊이 시험 LEQUAL 과 쓰기, 면 가리기와 섞기 끔)
	//==============================================================================
	fn begin_target(&self, framebuffer: GlFramebuffer) {
		let color_count = if framebuffer == self.skin_target { 4 } else { 1 };
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.enable(glow::DEPTH_TEST);
			self.gl.depth_func(glow::LEQUAL);
			self.gl.depth_mask(true);
			self.gl.disable(glow::CULL_FACE);
			self.gl.disable(glow::BLEND);
			for index in 0..color_count {
				self.gl.clear_buffer_f32_slice(glow::COLOR, index, &[0.0, 0.0, 0.0, 1.0]);
			}
			if framebuffer == self.plain_depth_target {
				self.gl.clear_buffer_f32_slice(glow::DEPTH, 0, &[1.0]);
			}
			else {
				self.gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 1.0, 0);
			}
		}
	}

	//==============================================================================
	/// 지금 판의 첫 색 판 읽기.
	//==============================================================================
	fn read_pixels(&self) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.read_buffer(glow::COLOR_ATTACHMENT0);
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 스킨 모형 목록 그리기. (모형과 캐릭터 칸을 받을지)
	//==============================================================================
	fn draw_models(&self, renderer: &mut TestRenderer, draw_list: &[(&RefCell<SkinnedModel>, bool)]) -> Vec<u8> {
		self.begin_target(if matches!(renderer, TestRenderer::Skin(_)) { self.skin_target } else { self.color_target });
		for (model, receives_character_shadow) in draw_list {
			renderer.get_base().set_receives_character_shadow(*receives_character_shadow);
			renderer.draw(self.gl, &mut model.borrow_mut(), &self.view_projection_elements);
		}
		self.read_pixels()
	}

	//==============================================================================
	/// 그림자 판 짓기. (장면 칸은 원점 둘레 4, 캐릭터 칸은 원점 둘레 1.2, 빛은 45 도로 비낀다)
	//==============================================================================
	fn create_map(&self, resolution: i32, character_resolution: i32) -> ShadowMap {
		let side_direction = Vector3::create(1.0, 0.0, -1.0);
		let mut shadow_map = ShadowMap::new(self.gl, resolution).expect("그림자 판");
		if character_resolution > 0 {
			shadow_map.set_character_shadow_enabled(self.gl, true);
			shadow_map.set_character_resolution(self.gl, character_resolution);
		}
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), side_direction, 4.0, 0.1, 20.0);
		shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.0, 0.3], radius: 1.2 }], side_direction, 0.1);
		shadow_map
	}

	//==============================================================================
	/// 판에 드리우기. (장면 칸과 캐릭터 칸에 저마다 드리울 모형, 드리우지 않아도 칸은 비운다)
	//==============================================================================
	fn cast_shadows(&self, renderer: &TestRenderer, shadow_map: &ShadowMap, scene_model_list: &[&RefCell<SkinnedModel>], character_model_list: &[&RefCell<SkinnedModel>]) {
		unsafe {
			self.gl.disable(glow::CULL_FACE);
		}
		shadow_map.begin_render(self.gl);
		for model in scene_model_list {
			renderer.draw_depth(self.gl, &mut model.borrow_mut(), &shadow_map.get_light_view_projection_matrix().elements);
		}
		if shadow_map.begin_character_render(self.gl) {
			for model in character_model_list {
				renderer.draw_depth(self.gl, &mut model.borrow_mut(), &shadow_map.get_character_light_view_projection_matrix().elements);
			}
		}
	}
}

//==============================================================================
/// 빛남 색으로만 그리는 재질. (바탕색 검정)
//==============================================================================
fn create_glow(color: [f64; 3], stencil_state: Option<StencilState>, depth_compare: CompareFunction, is_depth_written: bool, render_queue: i32) -> Rc<LitMaterial> {
	let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.0; 3], emissive_factor: color, ..LitMaterialOptions::default() });
	let material_base = material.get_material_base();
	material_base.set_stencil_state(stencil_state);
	material_base.set_depth_compare(depth_compare);
	material_base.set_depth_write(is_depth_written);
	material_base.set_render_queue(render_queue);
	Rc::new(material)
}

//==============================================================================
/// 기준값을 남기는 스텐실.
//==============================================================================
fn replace_stencil(reference: u8) -> Option<StencilState> {
	Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() })
}

//==============================================================================
/// 견주기만 하는 스텐실.
//==============================================================================
fn compare_stencil(reference: u8, compare: CompareFunction) -> Option<StencilState> {
	Some(StencilState { reference, compare, ..StencilState::default() })
}

fn main() {
	let check_count = RefCell::new(0u32);
	let check = |condition: bool, message: &str| check(&mut check_count.borrow_mut(), condition, message);
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let identity = Matrix4::create_identity();
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0);
	let mut view_projection_matrix = projection_matrix;
	view_projection_matrix.multiply(&view_matrix);
	let stage = Stage {
		gl,
		color_target: create_target(gl, 1, glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT),
		skin_target: create_target(gl, 4, glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT),
		plain_depth_target: create_target(gl, 1, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
		view_matrix,
		projection_matrix,
		view_projection_elements: view_projection_matrix.elements,
	};
	let caster_renderer = TestRenderer::Pbr(SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러"));
	let mut renderer_list = [TestRenderer::Pbr(SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러")), TestRenderer::Skin(HumanSkinRenderer::new(gl).expect("사람 피부 렌더러"))];
	for renderer in renderer_list.iter_mut() {
		renderer.prepare();
	}
	let load_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let create_model = |plate_list: &[[f32; 5]], material_list: &[Rc<LitMaterial>]| {
		let mut model = SkinnedModel::load_from_bytes(gl, &plateglb::build_plate_glb(plate_list), &load_renderer).expect("네모 모형");
		for (index, material) in material_list.iter().enumerate() {
			model.set_material(index, material.clone()).expect("재질 걸기");
		}
		model.update(0.0);
		RefCell::new(model)
	};
	let create_material = |shadow_extinction: f64| Rc::new(LitMaterial::new_with_options(LitMaterialOptions { shadow_extinction, ..LitMaterialOptions::default() }));
	let white_material = create_material(0.0);
	let wall = create_model(&[[-2.0, -1.5, 2.0, 1.5, 0.0]], &[white_material.clone()]);
	let top_wall = create_model(&[[-2.0, 0.0, 2.0, 1.5, 0.0]], &[white_material.clone()]);
	let bottom_wall = create_model(&[[-2.0, -1.5, 2.0, 0.0, 0.0]], &[white_material.clone()]);
	let caster = create_model(&[[-0.9, -1.0, -0.3, 1.0, 0.6]], &[white_material.clone()]);
	let plain_map = stage.create_map(256, 0);
	let region_map = stage.create_map(256, 256);
	let wide_map = stage.create_map(256, 512);
	for shadow_map in [&plain_map, &region_map, &wide_map] {
		stage.cast_shadows(&caster_renderer, shadow_map, &[&caster], &[]);
	}
	let mut probe_list: Vec<String> = Vec::new();

	// 1. 칸을 켜지 않은 판과 켠 판의 장면 칸.
	let mut probe_text_list = Vec::new();
	for renderer in renderer_list.iter_mut() {
		for filter in FILTER_LIST {
			let name = format!("{} {:?}", renderer.get_name(), filter);
			renderer.get_base().set_shadow_filter(filter);
			renderer.set_raw_shadow(&plain_map, 0.8);
			let raw_pixels = stage.draw_models(renderer, &[(&wall, false)]);
			renderer.get_base().set_shadow(Some(&plain_map), 0.8);
			let object_pixels = stage.draw_models(renderer, &[(&wall, false)]);
			let object_received_pixels = stage.draw_models(renderer, &[(&wall, true)]);
			let active_program = renderer.get_base().get_active_shader_program(gl);
			renderer.set_raw_shadow(&plain_map, 0.8);
			let is_same_program = Rc::ptr_eq(&active_program, &renderer.get_base().get_active_shader_program(gl));
			renderer.get_base().set_shadow(Some(&region_map), 0.8);
			let region_pixels = stage.draw_models(renderer, &[(&wall, false)]);
			renderer.get_base().set_shadow(Some(&wide_map), 0.8);
			let wide_pixels = stage.draw_models(renderer, &[(&wall, false)]);
			let (inside, outside) = (read_red(&region_pixels, 160, 120), read_red(&region_pixels, 280, 120));
			let dark = count_dark(&region_pixels, 0, HEIGHT, outside as f64 * 0.6);
			check(read_largest_difference(&raw_pixels, &object_pixels) == 0, &format!("{} 칸을 켜지 않은 판은 set_shadow 와 set_shadow_map 의 화면이 같음", name));
			check(read_largest_difference(&raw_pixels, &object_received_pixels) == 0, &format!("{} 칸을 켜지 않은 판에서 캐릭터 칸 받기를 켜도 그대로", name));
			check(is_same_program, &format!("{} 칸을 켜지 않은 판은 같은 프로그램", name));
			check(read_largest_difference(&raw_pixels, &region_pixels) <= 1, &format!("{} 칸을 켠 판의 장면 칸 그림자가 켜지 않은 판과 같음 {}", name, read_largest_difference(&raw_pixels, &region_pixels)));
			check(read_largest_difference(&raw_pixels, &wide_pixels) <= 1, &format!("{} 캐릭터 칸이 더 큰 판의 장면 칸도 같음 {}", name, read_largest_difference(&raw_pixels, &wide_pixels)));
			check(is_near(inside as f64, outside as f64 * 0.2, 1.5), &format!("{} 그림자 안 {} / {}", name, inside, outside));
			check(is_near(dark as f64, 48.0 * 160.0, 500.0), &format!("{} 그림자 화소 {}", name, dark));
			probe_text_list.push(format!("{}/{}/{}", inside, outside, dark));
		}
		renderer.get_base().set_shadow_filter(ShadowFilter::Pcf3x3);
	}
	probe_list.push(format!("장면 {}", probe_text_list.join(" ")));

	// 2. 대체 조각 소스와 옛 꼭짓점 꼴의 정점 소스. (받기 글이 없는 소스는 장면 칸만, 덮는 자리 안에서는 같은 자리)
	let old_vertex_source = read_old_vertex_source();
	for (name, replaced_renderer) in [("fragment", SkinnedModelRenderer::new(gl, Some(CUSTOM_FRAGMENT_SOURCE), None)), ("vertex", SkinnedModelRenderer::new(gl, None, Some(&old_vertex_source)))] {
		let mut renderer = TestRenderer::Pbr(replaced_renderer.expect("대체 소스 렌더러"));
		renderer.prepare();
		renderer.set_raw_shadow(&plain_map, 0.8);
		let raw_pixels = stage.draw_models(&mut renderer, &[(&wall, false)]);
		renderer.get_base().set_shadow(Some(&plain_map), 0.8);
		let object_pixels = stage.draw_models(&mut renderer, &[(&wall, false)]);
		renderer.get_base().set_shadow(Some(&region_map), 0.8);
		let is_program_kept = Rc::ptr_eq(&renderer.get_base().get_active_shader_program(gl), &renderer.get_base().get_shader_program());
		let region_pixels = stage.draw_models(&mut renderer, &[(&wall, true)]);
		let threshold = read_red(&raw_pixels, 280, 120) as f64 * 0.6;
		let (raw_dark, region_dark) = (count_dark(&raw_pixels, 0, HEIGHT, threshold), count_dark(&region_pixels, 0, HEIGHT, threshold));
		check(read_largest_difference(&raw_pixels, &object_pixels) == 0, &format!("{} 대체 소스는 칸을 켜지 않은 판에서 그대로", name));
		check(is_program_kept, &format!("{} 대체 소스의 프로그램 그대로", name));
		check(is_near(region_dark as f64, raw_dark as f64, 200.0) && raw_dark > 7000, &format!("{} 대체 소스도 칸을 켠 판의 장면 칸을 같은 자리로 읽음 {} / {}", name, region_dark, raw_dark));
		check((read_red(&region_pixels, 160, 120) - read_red(&raw_pixels, 160, 120)).abs() <= 1, &format!("{} 대체 소스의 그림자 안", name));
	}

	// 3. 캐릭터 칸에만 드리우기, 두 칸에 모두 드리우기. (그림자는 0.6 x 2 월드라 위아래 반이 48 x 80 화소)
	let mut probe_text_list = Vec::new();
	for renderer in renderer_list.iter_mut() {
		for filter in FILTER_LIST {
			let name = format!("{} {:?}", renderer.get_name(), filter);
			renderer.get_base().set_shadow_filter(filter);
			renderer.get_base().set_shadow(Some(&region_map), 0.8);
			stage.cast_shadows(renderer, &region_map, &[], &[&caster]);
			let split_pixels = stage.draw_models(renderer, &[(&top_wall, true), (&bottom_wall, false)]);
			stage.cast_shadows(renderer, &region_map, &[&caster], &[&caster]);
			let both_pixels = stage.draw_models(renderer, &[(&wall, true)]);
			let outside = read_red(&split_pixels, 280, 150) as f64;
			let top_dark = count_dark(&split_pixels, HEIGHT / 2, HEIGHT, outside * 0.6);
			let (top_inside, bottom_inside, both_inside) = (read_red(&split_pixels, 160, 150), read_red(&split_pixels, 160, 90), read_red(&both_pixels, 160, 120));
			check(is_near(top_dark as f64, 48.0 * 80.0, 250.0), &format!("{} 캐릭터 칸을 받는 모형의 그림자 화소 {}", name, top_dark));
			check(count_dark(&split_pixels, 0, HEIGHT / 2, outside * 0.95) == 0, &format!("{} 받지 않는 모형에는 캐릭터 칸의 그림자가 없음", name));
			check(is_near(top_inside as f64, outside * 0.2, 1.5), &format!("{} 캐릭터 칸 그림자 안 {} / {}", name, top_inside, outside));
			check(is_near(bottom_inside as f64, outside, 1.0), &format!("{} 받지 않는 모형의 같은 자리 {}", name, bottom_inside));
			check(is_near(both_inside as f64, outside * 0.2, 1.5), &format!("{} 두 칸이 겹친 곳은 한 번만 어두움 {}", name, both_inside));
			probe_text_list.push(format!("{}/{}/{}", top_inside, both_inside, top_dark));
		}
		renderer.get_base().set_shadow_filter(ShadowFilter::Pcf3x3);
	}
	probe_list.push(format!("캐릭터 {}", probe_text_list.join(" ")));

	// 4. 칸 경계. (한 칸을 가리개로 채우고 빈 칸만 받는 벽을 본다, 작은 칸이라 텍셀 하나가 5 화소)
	let cover = create_model(&[[37.0, -3.0, 43.0, 3.0, 5.0]], &[white_material.clone()]);
	let forward = Vector3::create(0.0, 0.0, -1.0);
	for renderer in renderer_list.iter_mut() {
		renderer.get_base().set_shadow(None, 1.0);
		let lit_minimum = read_minimum(&stage.draw_models(renderer, &[(&wall, false)]));
		for filter in FILTER_LIST {
			renderer.get_base().set_shadow_filter(filter);
			for is_scene_filled in [true, false] {
				let mut border_map = stage.create_map(32, 32);
				border_map.update_light_matrix(Vector3::create(if is_scene_filled { 40.0 } else { 0.0 }, 0.0, 0.0), forward, 1.0, 0.1, 20.0);
				border_map.update_character_light_matrix(Vector3::create(if is_scene_filled { 0.0 } else { 40.0 }, 0.0, 0.0), forward, 1.0, 0.1, 20.0);
				let cover_list = [&cover];
				let (scene_model_list, character_model_list) = if is_scene_filled { (&cover_list[..], &cover_list[..0]) } else { (&cover_list[..0], &cover_list[..]) };
				stage.cast_shadows(&caster_renderer, &border_map, scene_model_list, character_model_list);
				renderer.get_base().set_shadow(Some(&border_map), 1.0);
				let minimum = read_minimum(&stage.draw_models(renderer, &[(&wall, true)]));
				check(minimum >= lit_minimum - 1, &format!("{} {:?} 칸을 채워도({}) 빈 칸이 어두워지지 않음 {} / {}", renderer.get_name(), filter, is_scene_filled, minimum, lit_minimum));
				border_map.destroy(gl);
			}
		}
		renderer.get_base().set_shadow_filter(ShadowFilter::Pcf3x3);
	}

	// 5. 그림자 꿰뚫음. (벽에서 드리우개까지 빛 쪽으로 0.6 x √2)
	let extinction_wall = create_model(&[[-2.0, -1.5, 2.0, 1.5, 0.0]], &[create_material(1.0)]);
	let opaque_wall = create_model(&[[-2.0, -1.5, 2.0, 1.5, 0.0]], &[create_material(1e7)]);
	let mixed_wall = create_model(&[[-2.0, 0.0, 2.0, 1.5, 0.0], [-2.0, -1.5, 2.0, 0.0, 0.0]], &[create_material(1.0), white_material.clone()]);
	stage.cast_shadows(&caster_renderer, &region_map, &[&caster], &[]);
	let character_only_map = stage.create_map(256, 256);
	stage.cast_shadows(&caster_renderer, &character_only_map, &[], &[&caster]);
	let expected_share = (-0.6 * std::f64::consts::SQRT_2).exp();
	let read_share = |pixels: &[u8], y: usize| read_red(pixels, 160, y) as f64 / read_red(pixels, 280, y) as f64;
	let map_list = [("plain", &plain_map), ("scene", &region_map), ("character", &character_only_map)];
	let mut probe_text_list = Vec::new();
	for renderer in renderer_list.iter_mut() {
		for filter in FILTER_LIST {
			renderer.get_base().set_shadow_filter(filter);
			for (region, shadow_map) in map_list {
				let name = format!("{} {:?} {}", renderer.get_name(), filter, region);
				renderer.get_base().set_shadow(Some(shadow_map), 1.0);
				let share = read_share(&stage.draw_models(renderer, &[(&extinction_wall, true)]), 120);
				let plain_pixels = stage.draw_models(renderer, &[(&wall, true)]);
				let opaque_pixels = stage.draw_models(renderer, &[(&opaque_wall, true)]);
				check(is_near(share, expected_share, 0.02), &format!("{} 꿰뚫음 1 의 받는 몫 {:.4} (기대 {:.4})", name, share, expected_share));
				check((read_red(&opaque_pixels, 160, 120) - read_red(&plain_pixels, 160, 120)).abs() <= 1, &format!("{} 아주 큰 꿰뚫음은 보통 그림자", name));
				// 문턱은 3x3 PCF 의 가장자리 값에서 떨어진 것. (스킨 PBR 은 83, 99, 100 을 피한다, 비교를 쌍선형으로 섞지 않는 드라이버에서도 두 판이 같은 열을 가른다)
				let threshold = if renderer.get_name() == "pbr" { 92.0 } else { 100.0 };
				let (opaque_dark, plain_dark) = (count_dark(&opaque_pixels, 0, HEIGHT, threshold), count_dark(&plain_pixels, 0, HEIGHT, threshold));
				check(is_near(opaque_dark as f64, plain_dark as f64, 60.0), &format!("{} 아주 큰 꿰뚫음의 그림자 화소 {} / {}", name, opaque_dark, plain_dark));
				probe_text_list.push(format!("{:.3}", share));
			}
		}
		let name = renderer.get_name();
		renderer.get_base().set_shadow_filter(ShadowFilter::Pcf3x3);
		renderer.get_base().set_shadow(Some(&plain_map), 1.0);
		let mixed_pixels = stage.draw_models(renderer, &[(&mixed_wall, false)]);
		renderer.get_base().set_shadow_extinction_enabled(false);
		let disabled_pixels = stage.draw_models(renderer, &[(&extinction_wall, false)]);
		renderer.get_base().set_shadow_extinction_enabled(true);
		check(is_near(read_share(&mixed_pixels, 180), expected_share, 0.02), &format!("{} 한 모형에서 꿰뚫음을 켠 재질 {:.4}", name, read_share(&mixed_pixels, 180)));
		check(read_red(&mixed_pixels, 160, 60) <= 1, &format!("{} 한 모형에서 꿰뚫음을 켜지 않은 재질은 보통 그림자", name));
		check(read_red(&disabled_pixels, 160, 120) <= 1, &format!("{} 꿰뚫음을 끄면 보통 그림자", name));
	}
	probe_list.push(format!("꿰뚫음 {}", probe_text_list.join(" ")));

	// 6. 메시 꼴 Lit 의 그림자 꿰뚫음. (재질 값, 그리기 꼴이 먼저, 끄기, 감마 출력을 되돌려 몫을 읽는다)
	let mut toon = ToonRenderer::new(gl).expect("툰 렌더러");
	toon.set_async_program_build(false);
	toon.set_light([1.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
	let create_plate = |toon: &mut ToonRenderer, left: f64, bottom: f64, right: f64, top: f64, z: f64| -> ToonMesh {
		let geometry = ToonGeometry {
			positions: vec![left, bottom, z, right, bottom, z, right, top, z, left, top, z],
			normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
			indices: vec![0, 1, 2, 0, 2, 3],
			uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
			uvs1: Vec::new(),
		};
		let mut builder = MeshBuilder::new();
		builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		toon.create_mesh(gl, &builder.read_arrays()).expect("판")
	};
	let wall_mesh = create_plate(&mut toon, -2.0, -1.5, 2.0, 1.5, 0.0);
	let extinction_material = LitMaterial::new_with_options(LitMaterialOptions { shadow_extinction: 1.0, base_color_factor: [0.9; 3], ..LitMaterialOptions::default() });
	let mut probe_text_list = Vec::new();
	for filter in FILTER_LIST {
		toon.set_shadow_filter(filter);
		for (region, shadow_map) in map_list {
			let name = format!("메시 꼴 Lit {:?} {}", filter, region);
			toon.set_shadow(Some(shadow_map), 1.0);
			let read_mesh_share = |toon: &mut ToonRenderer, shadow_extinction: f64| {
				stage.begin_target(stage.color_target);
				toon.begin_frame_with_matrices(gl, &stage.view_matrix, &stage.projection_matrix);
				toon.draw_mesh(gl, &wall_mesh, &identity, ToonDrawOptions { mesh_material: Some(&extinction_material), has_outline: false, receives_character_shadow: true, shadow_extinction, ..ToonDrawOptions::default() });
				toon.end_frame(gl);
				read_share(&stage.read_pixels(), 120).powf(2.2)
			};
			let material_share = read_mesh_share(&mut toon, 0.0);
			let option_share = read_mesh_share(&mut toon, 2.0);
			toon.set_shadow_extinction_enabled(false);
			let disabled_share = read_mesh_share(&mut toon, 0.0);
			toon.set_shadow_extinction_enabled(true);
			check(is_near(material_share, expected_share, 0.025), &format!("{} 재질 값의 받는 몫 {:.4}", name, material_share));
			check(is_near(option_share, expected_share * expected_share, 0.025), &format!("{} 그리기 꼴이 먼저 {:.4}", name, option_share));
			check(disabled_share <= 0.01, &format!("{} 끄면 보통 그림자 {:.4}", name, disabled_share));
			probe_text_list.push(format!("{:.3}/{:.3}", material_share, option_share));
		}
	}
	probe_list.push(format!("메시 꿰뚫음 {}", probe_text_list.join(" ")));
	toon.set_shadow_filter(ShadowFilter::Pcf3x3);

	// 7. 재질의 렌더 상태. (해를 끄고 빛남 색으로만 그린다, 자리는 화소로 손셈)
	let mut state_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	state_renderer.set_fog_range(1000.0, 2000.0);
	state_renderer.get_light_environment_mut().set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let state_renderer = state_renderer;
	let draw_state = |model: &RefCell<SkinnedModel>, framebuffer: GlFramebuffer, prepare: &dyn Fn()| {
		stage.begin_target(framebuffer);
		prepare();
		state_renderer.draw(gl, &mut model.borrow_mut(), &stage.view_projection_elements, &identity.elements, 0.0, 0.0, 10.0);
		stage.read_pixels()
	};
	// 파란 큰 판(값 5 와 같은 자리만), 초록 큰 판(값 5 가 아닌 자리만), 빨간 1 x 1 판(값 5 를 쓴다)의 차례로 담고 차례 값으로 빨강부터 그린다.
	let mask_model = create_model(&[[-1.5, -1.0, 1.5, 1.0, -0.5], [-1.5, -1.0, 1.5, 1.0, -0.4], [0.0, 0.0, 1.0, 1.0, 0.0]], &[
		create_glow(BLUE, compare_stencil(5, CompareFunction::Equal), CompareFunction::Always, true, -1),
		create_glow(GREEN, compare_stencil(5, CompareFunction::NotEqual), CompareFunction::LessEqual, true, -1),
		create_glow(RED, replace_stencil(5), CompareFunction::LessEqual, true, 1000),
	]);
	let mask_colors = read_colors(&draw_state(&mask_model, stage.color_target, &|| {}));
	check(mask_colors == [0, 240 * 160 - 80 * 80, 80 * 80], &format!("스텐실로 가른 화소 수 {:?}", mask_colors));
	let hidden_model = create_model(&[[-0.5, -0.5, 0.5, 0.5, 0.0], [-1.0, -0.25, 1.0, 0.25, -1.0]], &[create_glow(RED, None, CompareFunction::LessEqual, true, -1), create_glow(GREEN, None, CompareFunction::Greater, true, -1)]);
	let hidden_colors = read_colors(&draw_state(&hidden_model, stage.color_target, &|| {}));
	check(hidden_colors == [80 * 80 - 80 * 40, 80 * 40, 0], &format!("가려진 자리만 그린 화소 수 {:?}", hidden_colors));
	let unwritten_model = create_model(&[[-1.0, -0.25, 1.0, 0.25, -1.0], [-0.5, -0.5, 0.5, 0.5, 0.0]], &[create_glow(GREEN, None, CompareFunction::LessEqual, true, 2100), create_glow(RED, None, CompareFunction::LessEqual, false, -1)]);
	let unwritten_colors = read_colors(&draw_state(&unwritten_model, stage.color_target, &|| {}));
	check(unwritten_colors == [80 * 80 - 80 * 40, 160 * 40, 0], &format!("깊이를 쓰지 않은 앞 판을 뒤 판이 덮음 {:?}", unwritten_colors));
	let read_gl_state = || unsafe {
		let value_list: Vec<i32> = [glow::DEPTH_FUNC, glow::STENCIL_FUNC, glow::STENCIL_REF, glow::STENCIL_VALUE_MASK, glow::STENCIL_FAIL, glow::STENCIL_PASS_DEPTH_FAIL, glow::STENCIL_PASS_DEPTH_PASS, glow::STENCIL_WRITEMASK].iter().map(|parameter| gl.get_parameter_i32(*parameter)).collect();
		(gl.is_enabled(glow::STENCIL_TEST), gl.get_parameter_bool(glow::DEPTH_WRITEMASK), value_list)
	};
	let state_before = RefCell::new(None);
	draw_state(&mask_model, stage.color_target, &|| {
		unsafe {
			gl.depth_func(glow::LESS);
			gl.stencil_func(glow::GREATER, 9, 0x3F);
			gl.stencil_op(glow::INCR, glow::DECR, glow::INVERT);
			gl.stencil_mask(0x0F);
		}
		*state_before.borrow_mut() = Some(read_gl_state());
	});
	check(*state_before.borrow() == Some(read_gl_state()), "그린 뒤 부르는 쪽의 깊이와 스텐실 상태로 돌아옴");
	unsafe {
		gl.stencil_mask(0xFF);
	}
	let default_model = create_model(&[[-1.0, -1.0, 1.0, 1.0, 0.0]], &[create_glow(RED, None, CompareFunction::LessEqual, true, -1)]);
	check(read_colors(&draw_state(&default_model, stage.color_target, &|| {})) == [160 * 160, 0, 0], "처음 값인 재질의 화소");
	check(read_colors(&draw_state(&mask_model, stage.plain_depth_target, &|| {})) == [0, 240 * 160, 0], "스텐실이 없는 판은 스텐실 없이 그림");
	// 사람 피부의 스텐실. (확산 조도 판의 받은 자리 수, 1 x 1 자리에 5 를 쓰고 큰 판은 그 자리만)
	let skin_mask_material = create_material(0.0);
	skin_mask_material.get_material_base().set_stencil_state(replace_stencil(5));
	skin_mask_material.get_material_base().set_render_queue(1000);
	let skin_inside_material = create_material(0.0);
	skin_inside_material.get_material_base().set_stencil_state(compare_stencil(5, CompareFunction::Equal));
	let skin_mask_model = create_model(&[[-1.5, -1.0, 1.5, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0, 0.0]], &[skin_inside_material, skin_mask_material]);
	renderer_list[1].get_base().set_shadow(None, 1.0);
	let skin_mask_count = stage.draw_models(&mut renderer_list[1], &[(&skin_mask_model, false)]).chunks(4).filter(|pixel| pixel[0] > 100).count();
	check(skin_mask_count == 80 * 80, &format!("사람 피부도 스텐실로 가름 {}", skin_mask_count));
	probe_list.push(format!("상태 {}", mask_colors.iter().chain(&hidden_colors).chain(&unwritten_colors).chain([&skin_mask_count]).map(|count| count.to_string()).collect::<Vec<String>>().join(" ")));

	// 8. 그리기 줄. (툰 벽에 스킨 모형이 드리우고, 바뀔 때만 그리는 판, 단계 콜백의 스킨 모형이 툰이 쓴 스텐실로 갈린다)
	let read_material = ToonMaterial::new(ToonMaterialChunks {
		name: String::from("shadowread"),
		surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor = vec3(1.0); }"),
		light_chunk: String::from("void applyLight(ToonSurface surface, inout ToonLighting lighting) { lighting.irradiance = pow(vec3(lighting.shadow), vec3(2.2)); lighting.specular = vec3(0.0); lighting.rim = vec3(0.0); }"),
		..ToonMaterialChunks::default()
	});
	let read_options = ToonDrawOptions { material: Some(&read_material), has_outline: false, casts_shadow: false, receives_character_shadow: true, ..ToonDrawOptions::default() };
	let caster_base = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let draw_queue_frame = |toon: &mut ToonRenderer, shadow_map: &ShadowMap, caster_shift: f64, is_caster_added: bool| {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&wall_mesh, &identity, read_options);
		if is_caster_added {
			queue.add_shadow_caster(ShadowCasterOptions { casts_shadow: false, casts_character_shadow: true }, |gl, _renderer, light_view_projection_elements| {
				caster_base.draw_depth(gl, &mut caster.borrow_mut(), light_view_projection_elements, &Matrix4::create_translation(caster_shift, 0.0, 0.0).elements);
			});
		}
		toon.set_shadow(Some(shadow_map), 0.8);
		queue.draw_shadows(gl, toon, shadow_map);
		stage.begin_target(stage.color_target);
		queue.draw_with_matrices(gl, toon, &stage.view_matrix, &stage.projection_matrix);
		stage.read_pixels()
	};
	let queue_map = stage.create_map(256, 256);
	let mut every_frame_map = stage.create_map(256, 256);
	every_frame_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	for _ in 0..40 {
		draw_queue_frame(&mut toon, &queue_map, 0.0, true);
	}
	let still_pixels = draw_queue_frame(&mut toon, &queue_map, 0.0, true);
	let moved_pixels = draw_queue_frame(&mut toon, &queue_map, 0.4, true);
	let removed_pixels = draw_queue_frame(&mut toon, &queue_map, 0.4, false);
	let (still_dark, still_inside, moved_inside) = (count_dark(&still_pixels, 0, HEIGHT, 128.0), read_red(&still_pixels, 160, 120), read_red(&moved_pixels, 192, 120));
	check(is_near(still_dark as f64, 48.0 * 160.0, 400.0), &format!("줄 밖 드리우개의 그림자 화소 {}", still_dark));
	check(is_near(still_inside as f64, 51.0, 1.0), &format!("줄 밖 드리우개의 그림자 안 {}", still_inside));
	check(read_largest_difference(&still_pixels, &draw_queue_frame(&mut toon, &every_frame_map, 0.0, true)) == 0, "바뀔 때만 그리는 판이 매 프레임 그린 판과 같음");
	check(read_largest_difference(&moved_pixels, &draw_queue_frame(&mut toon, &every_frame_map, 0.4, true)) == 0, "줄 밖 드리우개가 움직인 프레임도 같음");
	check(is_near(moved_inside as f64, 51.0, 1.0), &format!("움직인 그림자 안 {}", moved_inside));
	check(count_dark(&removed_pixels, 0, HEIGHT, 254.0) == 0, "줄 밖 드리우개를 빼면 그림자가 없어짐");
	// 카메라 상대 렌더링의 줄 밖 드리우개. (콜백이 그 칸의 렌더 원점을 스킨 모형 렌더러에 건다)
	toon.set_camera_relative_rendering(true);
	let relative_caster = RefCell::new(SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러"));
	let relative_queue_pixels = {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&wall_mesh, &identity, read_options);
		queue.add_shadow_caster(ShadowCasterOptions { casts_shadow: false, casts_character_shadow: true }, |gl, renderer, light_view_projection_elements| {
			let mut relative_caster = relative_caster.borrow_mut();
			relative_caster.set_render_origin(Some(renderer.get_render_origin()));
			relative_caster.draw_depth(gl, &mut caster.borrow_mut(), light_view_projection_elements, &identity.elements);
		});
		toon.set_shadow(Some(&every_frame_map), 0.8);
		queue.draw_shadows(gl, &mut toon, &every_frame_map);
		stage.begin_target(stage.color_target);
		queue.draw_with_matrices(gl, &mut toon, &stage.view_matrix, &stage.projection_matrix);
		stage.read_pixels()
	};
	toon.set_camera_relative_rendering(false);
	let relative_queue_difference = count_different(&still_pixels, &relative_queue_pixels);
	check(relative_queue_difference <= 60, &format!("카메라 상대 렌더링의 줄 밖 드리우개 {}", relative_queue_difference));
	// 점광 아틀라스. (점광 하나가 벽 앞 3 에서 비추고 드리우개의 그림자가 벽 왼쪽에 진다)
	toon.set_shadow(None, 1.0);
	toon.set_light([1.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	toon.set_point_lights(&[ToonPointLight { position: [-0.6, 0.0, 3.0], color: [1.0; 3], intensity: 4.0, range: 12.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let mut shadow_atlas = ShadowAtlas::new(gl, 512, 128).expect("그림자 아틀라스");
	shadow_atlas.update_lights(&toon.get_light_set().read_shadow_light_sources());
	toon.set_local_shadows(Some(&shadow_atlas), 1.0);
	let local_pixel_list = [false, true].map(|is_caster_added| {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&wall_mesh, &identity, ToonDrawOptions { mesh_material: Some(&*white_material), has_outline: false, casts_shadow: false, ..ToonDrawOptions::default() });
		if is_caster_added {
			queue.add_shadow_caster(ShadowCasterOptions::default(), |gl, _renderer, light_view_projection_elements| {
				caster_base.draw_depth(gl, &mut caster.borrow_mut(), light_view_projection_elements, &identity.elements);
			});
		}
		queue.draw_local_shadows(gl, &mut toon, &shadow_atlas);
		stage.begin_target(stage.color_target);
		queue.draw_with_matrices(gl, &mut toon, &stage.view_matrix, &stage.projection_matrix);
		stage.read_pixels()
	});
	check(read_red(&local_pixel_list[0], 112, 120) > 100 && read_red(&local_pixel_list[1], 112, 120) <= 1 && read_red(&local_pixel_list[0], 280, 120) == read_red(&local_pixel_list[1], 280, 120), "점광 아틀라스에도 줄 밖 드리우개가 드리움");
	toon.set_local_shadows(None, 1.0);
	toon.set_point_lights(&[]);
	// 툰 1 x 1 판이 7 을 쓰고, 단계 콜백의 스킨 판이 그 자리만 그린다. 뒤의 툰 판은 상태가 돌아와 다 그려진다.
	let toon_mask_mesh = create_plate(&mut toon, 0.0, 0.0, 1.0, 1.0, 0.0);
	let toon_tail_mesh = create_plate(&mut toon, -1.5, -1.25, -0.5, -0.75, 0.5);
	let stage_model = create_model(&[[-1.5, -1.0, 1.5, 1.0, 1.0]], &[create_glow(BLUE, compare_stencil(7, CompareFunction::Equal), CompareFunction::LessEqual, true, -1)]);
	let stage_pixels = {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&toon_mask_mesh, &identity, ToonDrawOptions { material: Some(&read_material), has_outline: false, stencil_state: replace_stencil(7), ..ToonDrawOptions::default() });
		queue.add_pass(DrawStage3D::AfterOpaque, |gl, _renderer| {
			state_renderer.draw(gl, &mut stage_model.borrow_mut(), &stage.view_projection_elements, &identity.elements, 0.0, 0.0, 10.0);
		});
		queue.add_mesh(&toon_tail_mesh, &identity, ToonDrawOptions { material: Some(&read_material), has_outline: false, alpha: 0.99, ..ToonDrawOptions::default() });
		stage.begin_target(stage.color_target);
		queue.draw_with_matrices(gl, &mut toon, &stage.view_matrix, &stage.projection_matrix);
		stage.read_pixels()
	};
	let stage_blue = read_colors(&stage_pixels)[2];
	let stage_tail = stage_pixels.chunks(4).filter(|pixel| pixel[0] > 240).count();
	check(stage_blue == 80 * 80, &format!("단계 콜백의 스킨 모형이 툰이 쓴 스텐실로 갈림 {}", stage_blue));
	check(stage_tail == 80 * 40, &format!("그 뒤의 툰은 다 그려짐 {}", stage_tail));
	probe_list.push(format!("줄 {} {} {} {} {}", still_dark, still_inside, moved_inside, stage_blue, stage_tail));

	// 9. 카메라 상대. (판은 월드 행렬로 드리우고, 그리기는 렌더 원점을 뺀 값으로, 행렬은 set_shadow 가 판에서 짓는다)
	stage.cast_shadows(&caster_renderer, &region_map, &[&caster], &[&caster]);
	let mut relative_matrix = projection_matrix;
	relative_matrix.multiply(&Matrix4::create_look_at(Vector3::create(-0.5, -0.25, 0.0), Vector3::create(-0.5, -0.25, -10.0), Vector3::create(0.0, 1.0, 0.0)));
	let mut probe_text_list = Vec::new();
	for renderer in renderer_list.iter_mut() {
		renderer.get_base().set_shadow(Some(&region_map), 1.0);
		let world_pixels = stage.draw_models(renderer, &[(&extinction_wall, true)]);
		renderer.get_base().set_render_origin(Some([0.5, 0.25, 10.0]));
		stage.begin_target(if matches!(renderer, TestRenderer::Skin(_)) { stage.skin_target } else { stage.color_target });
		renderer.draw(gl, &mut extinction_wall.borrow_mut(), &relative_matrix.elements);
		let relative_pixels = stage.read_pixels();
		renderer.get_base().set_render_origin(None);
		let difference_count = count_different(&world_pixels, &relative_pixels);
		let (relative_inside, world_inside) = (read_red(&relative_pixels, 160, 120), read_red(&world_pixels, 160, 120));
		check(difference_count <= 60, &format!("{} 카메라 상대의 화면이 같음 {}", renderer.get_name(), difference_count));
		check((relative_inside - world_inside).abs() <= 2, &format!("{} 카메라 상대의 그림자 안 {} / {}", renderer.get_name(), relative_inside, world_inside));
		probe_text_list.push(format!("{}/{}", relative_inside, difference_count));
	}
	probe_list.push(format!("상대 {}", probe_text_list.join(" ")));

	let (is_sampler_released, error) = unsafe {
		gl.active_texture(glow::TEXTURE1);
		let sampler_binding = gl.get_parameter_i32(glow::SAMPLER_BINDING);
		gl.active_texture(glow::TEXTURE0);
		(sampler_binding == 0, gl.get_error())
	};
	check(is_sampler_released, "그림자 유닛의 샘플러 객체를 풂");
	check(error == 0, &format!("GL 오류 없음 ({})", error));
	println!("탐침 {}", probe_list.join(" | "));
	println!("skinnedshadowstate 통과 ({} 건 확인)", check_count.borrow());
}
