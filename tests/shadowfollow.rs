//==============================================================================
//! 한 번 건 그림자 판을 받는 렌더러가 스스로 따라가는지 보는 찍기 시험. (원본 tests/graphics3d/shadowfollowchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 160 x 120 판에 벽과 그 앞의 드리우개 둘(장면 칸에 드리우는 것, 캐릭터 칸에만 드리우는 것)을 그린다. (드리우개의 몸은 그리지 않는다)
//!   받는 쪽은 툰, 메시 꼴 Lit, 스킨 PBR(SkinnedModelRenderer), 사람 피부(HumanSkinRenderer) 넷이다. 점광과 스포트라이트는 사람 피부가 받지 않아 셋이다.
//! - 해 그림자: 빛 방향, 초점, 치우침, 캐릭터 칸 켬과 옮김과 크기와 끔, 해상도, 빛 각반지름, 덮는 너비를 프레임마다 하나씩 바꾼다.
//!   처음에 한 번만 건 화면이, 프레임마다 다시 건 화면과, 프레임마다 판을 새로 지어 건 화면과 바이트까지 같다. (월드 원점, 카메라 상대, PCSS, 장면 빛에 건 것)
//! - 점광과 스포트라이트: 빛을 옮기고, 드리우지 않는 빛을 앞에 끼워 차례를 밀고, 빛을 빼고 넣고, 아틀라스와 칸의 크기를 바꾼다. 같은 세 화면이 같다.
//! - 깊이를 다시 그리지 않은 프레임: 빛만 옮기고 드리우기를 건너뛴 프레임, Interval 의 사이 프레임, 그린 뒤에 드리우는 차례에서도 받는 행렬이 깊이를 그린 행렬이다. (깊이를 그린 때의 화면과 같다)
//! - 드리우개를 구운 뒤(OnChange) 빛이 움직였다 멈추는 차례도 매 프레임 그려 다시 건 화면과 같다.
//! - 상자(0.9 x 0.9 x 0.05)를 뒤에서 비추면 앞면이 다 그늘이다. (빛을 돌린 뒤 다시 걸지 않는다)
//! - 바뀐 것이 없는 프레임의 GL 부름 수는 src/graphics3d/toon/toonshadowqualitytests.rs 가 센다. (원본은 이 시험이 컨텍스트의 함수를 센다)
//! - 끝에 찍는 탐침 값은 원본 시험과 같은 장면이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test shadowfollow
//==============================================================================
mod plateglb;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	create_box_geometry, Camera3D, CharacterShadowBounds, DrawQueue3D, Engine, EngineConfiguration, GlContext, HumanSkinRenderer, LightEnvironment, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ShadowAtlas, ShadowFilter, ShadowMap, ShadowUpdateMode, SkinnedModel, SkinnedModelRenderer, ToonDrawOptions, ToonGeometry,
	ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3,
};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;
/// 카메라의 눈.
const EYE_ORIGIN: [f64; 3] = [0.3, 0.2, 6.0];
/// 판의 자리. ([왼쪽, 아래, 오른쪽, 위, z], 벽, 장면 칸의 드리우개, 캐릭터 칸의 드리우개)
const WALL_PLATE: [f32; 5] = [-3.0, -2.5, 3.0, 2.5, 0.0];
const SCENE_PLATE: [f32; 5] = [-0.75, -0.35, 0.15, 0.55, 0.6];
const CHARACTER_PLATE: [f32; 5] = [0.45, -0.2, 0.75, 0.6, 0.5];

//==============================================================================
/// 받는 쪽.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
	Toon,
	Lit,
	Pbr,
	Skin,
}

impl Kind {
	//==============================================================================
	/// 툰 렌더러로 그리는지.
	//==============================================================================
	fn is_mesh(self) -> bool {
		matches!(self, Kind::Toon | Kind::Lit)
	}

	//==============================================================================
	/// 원본 시험의 이름.
	//==============================================================================
	fn get_name(self) -> &'static str {
		match self {
			Kind::Toon => "toon",
			Kind::Lit => "lit",
			Kind::Pbr => "pbr",
			Kind::Skin => "skin",
		}
	}
}

//==============================================================================
/// 거는 방식.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
	/// 처음에 한 번만 건다.
	Once,
	/// 프레임마다 다시 건다.
	Reset,
	/// 프레임마다 판을 새로 지어 건다.
	Fresh,
}

//==============================================================================
/// 해 그림자의 걸음. (바꾸는 것만, 나머지는 앞 걸음 그대로)
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
struct SunStep {
	direction: Option<[f64; 3]>,
	focus: Option<[f64; 3]>,
	extent: Option<f64>,
	bias: Option<[f64; 2]>,
	character_resolution: Option<i32>,
	character_bounds: Option<([f64; 3], f64)>,
	resolution: Option<i32>,
	light_angular_radius: Option<f64>,
}

//==============================================================================
/// 해 그림자의 지금 값.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct SunState {
	direction: [f64; 3],
	focus: [f64; 3],
	extent: f64,
	bias: [f64; 2],
	character_resolution: i32,
	character_bounds: ([f64; 3], f64),
	resolution: i32,
	light_angular_radius: f64,
}

impl SunState {
	//==============================================================================
	/// 처음 값.
	//==============================================================================
	fn new() -> SunState {
		SunState { direction: [0.35, 0.2, -1.0], focus: [0.0; 3], extent: 3.0, bias: [1.0, 1.0], character_resolution: 0, character_bounds: ([0.6, 0.2, 0.2], 1.5), resolution: 256, light_angular_radius: 0.02 }
	}

	//==============================================================================
	/// 걸음을 더한 값.
	//==============================================================================
	fn merge(&mut self, step: &SunStep) {
		self.direction = step.direction.unwrap_or(self.direction);
		self.focus = step.focus.unwrap_or(self.focus);
		self.extent = step.extent.unwrap_or(self.extent);
		self.bias = step.bias.unwrap_or(self.bias);
		self.character_resolution = step.character_resolution.unwrap_or(self.character_resolution);
		self.character_bounds = step.character_bounds.unwrap_or(self.character_bounds);
		self.resolution = step.resolution.unwrap_or(self.resolution);
		self.light_angular_radius = step.light_angular_radius.unwrap_or(self.light_angular_radius);
	}

	//==============================================================================
	/// 지금 값을 모두 바꾸는 걸음. (새로 지은 판에 건다)
	//==============================================================================
	fn to_step(self) -> SunStep {
		SunStep { direction: Some(self.direction), focus: Some(self.focus), extent: Some(self.extent), bias: Some(self.bias), character_resolution: Some(self.character_resolution), character_bounds: Some(self.character_bounds), resolution: Some(self.resolution), light_angular_radius: Some(self.light_angular_radius) }
	}
}

//==============================================================================
/// 판에 걸음 걸기. (빛 행렬은 걸음이 바꾸지 않아도 프레임마다 다시 정한다)
//==============================================================================
fn apply_sun_step(gl: &GlContext, shadow_map: &mut ShadowMap, state: &mut SunState, step: &SunStep) {
	state.merge(step);
	if step.bias.is_some() {
		shadow_map.set_bias(state.bias[0], state.bias[1]);
	}
	if step.light_angular_radius.is_some() {
		shadow_map.set_light_angular_radius(state.light_angular_radius);
	}
	if step.resolution.is_some() {
		shadow_map.set_resolution(gl, state.resolution);
	}
	if step.character_resolution.is_some() {
		shadow_map.set_character_shadow_enabled(gl, state.character_resolution > 0);
		shadow_map.set_character_resolution(gl, state.character_resolution);
	}
	let direction = Vector3::create(state.direction[0], state.direction[1], state.direction[2]);
	shadow_map.update_light_matrix(Vector3::create(state.focus[0], state.focus[1], state.focus[2]), direction, state.extent, 0.5, 20.0);
	shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: state.character_bounds.0, radius: state.character_bounds.1 }], direction, 0.1);
}

//==============================================================================
/// 점광과 스포트라이트의 걸음. (바꾸는 것만)
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
struct LocalStep {
	point: Option<[f64; 3]>,
	spot: Option<[f64; 3]>,
	spot_direction: Option<[f64; 3]>,
	is_point_cast: Option<bool>,
	is_spot_cast: Option<bool>,
	has_filler: Option<bool>,
	resolution: Option<i32>,
	tile_resolution: Option<i32>,
}

//==============================================================================
/// 점광과 스포트라이트의 지금 값.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct LocalState {
	point: [f64; 3],
	spot: [f64; 3],
	spot_direction: [f64; 3],
	is_point_cast: bool,
	is_spot_cast: bool,
	has_filler: bool,
	resolution: i32,
	tile_resolution: i32,
}

impl LocalState {
	//==============================================================================
	/// 처음 값.
	//==============================================================================
	fn new() -> LocalState {
		LocalState { point: [-0.9, 0.7, 1.6], spot: [0.9, 0.5, 2.2], spot_direction: [-0.35, -0.2, -1.0], is_point_cast: true, is_spot_cast: true, has_filler: false, resolution: 512, tile_resolution: 256 }
	}

	//==============================================================================
	/// 걸음을 더한 값.
	//==============================================================================
	fn merge(&mut self, step: &LocalStep) {
		self.point = step.point.unwrap_or(self.point);
		self.spot = step.spot.unwrap_or(self.spot);
		self.spot_direction = step.spot_direction.unwrap_or(self.spot_direction);
		self.is_point_cast = step.is_point_cast.unwrap_or(self.is_point_cast);
		self.is_spot_cast = step.is_spot_cast.unwrap_or(self.is_spot_cast);
		self.has_filler = step.has_filler.unwrap_or(self.has_filler);
		self.resolution = step.resolution.unwrap_or(self.resolution);
		self.tile_resolution = step.tile_resolution.unwrap_or(self.tile_resolution);
	}

	//==============================================================================
	/// 빛 목록. (드리우지 않는 빛을 앞에 끼우면 나머지의 차례가 밀린다)
	//==============================================================================
	fn create_lights(&self) -> Vec<ToonPointLight> {
		let mut light_list = Vec::new();
		if self.has_filler {
			light_list.push(ToonPointLight { position: [0.0, 0.0, 3.0], color: [1.0; 3], intensity: 0.05, range: 8.0, casts_shadow: false, ..ToonPointLight::default() });
		}
		light_list.push(ToonPointLight { position: self.point, color: [1.0, 0.6, 0.4], intensity: 1.2, range: 8.0, casts_shadow: self.is_point_cast, ..ToonPointLight::default() });
		light_list.push(ToonPointLight { position: self.spot, direction: Some(self.spot_direction), inner_cone_angle: 0.5, outer_cone_angle: 0.7, color: [0.4, 0.7, 1.0], intensity: 1.6, range: 8.0, casts_shadow: self.is_spot_cast, ..ToonPointLight::default() });
		light_list
	}
}

//==============================================================================
/// 걸음을 그리는 꼴.
//==============================================================================
#[derive(Clone, Copy)]
struct RunOptions {
	/// 카메라 상대 렌더링으로 그릴지.
	is_relative: bool,
	filter: ShadowFilter,
	/// 렌더러 대신 장면 빛에 걸지.
	is_environment: bool,
	update_mode: (ShadowUpdateMode, u32),
	/// 그린 뒤에 드리울지.
	is_cast_after: bool,
	/// 드리울 프레임인지. (None 이면 모두)
	cast_list: Option<&'static [bool]>,
	/// 셰이딩의 빛은 처음 자리에 두고 아틀라스의 빛만 옮길지.
	is_light_fixed: bool,
}

/// 처음 꼴.
const DEFAULT_OPTIONS: RunOptions = RunOptions { is_relative: false, filter: ShadowFilter::Pcf3x3, is_environment: false, update_mode: (ShadowUpdateMode::OnChange, 1), is_cast_after: false, cast_list: None, is_light_fixed: false };

//==============================================================================
/// 시험 장면. (렌더러 셋, 모형, 판 둘, 카메라)
//==============================================================================
struct Scene<'g> {
	gl: &'g GlContext,
	color_target: GlFramebuffer,
	skin_target: GlFramebuffer,
	camera: Camera3D,
	toon_renderer: RefCell<ToonRenderer>,
	skinned_renderer: RefCell<SkinnedModelRenderer>,
	skin_renderer: RefCell<HumanSkinRenderer>,
	read_material: ToonMaterial,
	lit_material: LitMaterial,
	/// 벽, 장면 칸의 드리우개, 캐릭터 칸의 드리우개.
	mesh_list: [ToonMesh; 3],
	model_list: [RefCell<SkinnedModel>; 3],
}

impl Scene<'_> {
	//==============================================================================
	/// 스킨 렌더러의 바탕 고치기.
	//==============================================================================
	fn edit_skinned(&self, kind: Kind, edit: impl FnOnce(&mut SkinnedModelRenderer)) {
		if kind == Kind::Skin {
			edit(&mut self.skin_renderer.borrow_mut());
		}
		else {
			edit(&mut self.skinned_renderer.borrow_mut());
		}
	}

	//==============================================================================
	/// 렌더러가 읽는 장면 빛 고치기.
	//==============================================================================
	fn edit_light_environment(&self, kind: Kind, edit: impl FnOnce(&mut LightEnvironment)) {
		if kind.is_mesh() {
			edit(self.toon_renderer.borrow_mut().get_light_set_mut().get_light_environment_mut());
		}
		else {
			self.edit_skinned(kind, |renderer| edit(renderer.get_light_environment_mut()));
		}
	}

	//==============================================================================
	/// 해의 색. (점광 시험은 해를 끈다)
	//==============================================================================
	fn set_sun_color(&self, kind: Kind, value: f64) {
		self.edit_light_environment(kind, |light_environment| light_environment.set_light([0.0, 0.0, -1.0], [value; 3], [0.02; 3], [0.02; 3]));
	}

	//==============================================================================
	/// 해 그림자 거르기.
	//==============================================================================
	fn set_filter(&self, kind: Kind, filter: ShadowFilter) {
		if kind.is_mesh() {
			self.toon_renderer.borrow_mut().set_shadow_filter(filter);
		}
		else {
			self.edit_skinned(kind, |renderer| renderer.set_shadow_filter(filter));
		}
	}

	//==============================================================================
	/// 그리기 줄. (벽과 드리우개 둘, 해 시험의 툰은 받는 몫을 그대로 내는 재질, 점광 시험은 엔진 툰 그대로)
	//==============================================================================
	fn create_queue(&self, kind: Kind, is_local: bool) -> DrawQueue3D<'_> {
		let mut base = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };
		if kind == Kind::Lit {
			base.mesh_material = Some(&self.lit_material);
		}
		else if !is_local {
			base.material = Some(&self.read_material);
		}
		let identity = Matrix4::create_identity();
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&self.mesh_list[0], &identity, ToonDrawOptions { casts_shadow: false, receives_character_shadow: true, ..base });
		queue.add_mesh(&self.mesh_list[1], &identity, ToonDrawOptions { is_body_drawn: false, ..base });
		queue.add_mesh(&self.mesh_list[2], &identity, ToonDrawOptions { is_body_drawn: false, casts_shadow: is_local, casts_character_shadow: true, ..base });
		queue
	}

	//==============================================================================
	/// 스킨 렌더러로 그리기 전의 GL 상태.
	//==============================================================================
	fn begin_skinned_state(&self) {
		unsafe {
			self.gl.enable(glow::DEPTH_TEST);
			self.gl.depth_func(glow::LEQUAL);
			self.gl.depth_mask(true);
			self.gl.disable(glow::CULL_FACE);
			self.gl.disable(glow::BLEND);
		}
	}

	//==============================================================================
	/// 판을 묶고 비우기.
	//==============================================================================
	fn begin_target(&self, framebuffer: GlFramebuffer, clear_color: [f32; 4]) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.depth_mask(true);
			self.gl.clear_color(clear_color[0], clear_color[1], clear_color[2], clear_color[3]);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 판의 첫 색 판 읽기.
	//==============================================================================
	fn read_pixels(&self, framebuffer: GlFramebuffer) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 벽 그리고 읽기.
	//==============================================================================
	fn draw_receivers(&self, kind: Kind, is_local: bool, is_relative: bool) -> Vec<u8> {
		let framebuffer = if kind == Kind::Skin { self.skin_target } else { self.color_target };
		self.begin_target(framebuffer, [0.0, 0.0, 0.0, 1.0]);
		if kind.is_mesh() {
			let mut renderer = self.toon_renderer.borrow_mut();
			renderer.set_camera_relative_rendering(is_relative);
			self.create_queue(kind, is_local).draw(self.gl, &mut renderer, &self.camera);
		}
		else {
			self.begin_skinned_state();
			self.edit_skinned(kind, |renderer| renderer.set_render_origin(if is_relative { Some(EYE_ORIGIN) } else { None }));
			let view_projection_elements = if is_relative { self.camera.get_relative_view_projection_matrix().elements } else { self.camera.get_view_projection_matrix().elements };
			let identity_elements = Matrix4::create_identity().elements;
			let mut wall_model = self.model_list[0].borrow_mut();
			if kind == Kind::Skin {
				self.skin_renderer.borrow().draw(self.gl, &mut wall_model, &view_projection_elements, &identity_elements, EYE_ORIGIN[0], EYE_ORIGIN[1], EYE_ORIGIN[2]);
			}
			else {
				self.skinned_renderer.borrow().draw(self.gl, &mut wall_model, &view_projection_elements, &identity_elements, EYE_ORIGIN[0], EYE_ORIGIN[1], EYE_ORIGIN[2]);
			}
		}
		self.read_pixels(framebuffer)
	}

	//==============================================================================
	/// 스킨 모형 하나의 깊이 그리기. (render_origin 을 주면 그 원점을 뺀 점을 받는 행렬)
	//==============================================================================
	fn draw_skinned_depth(&self, kind: Kind, model_index: usize, light_elements: &[f32; 16], render_origin: Option<[f64; 3]>) {
		self.edit_skinned(kind, |renderer| renderer.set_render_origin(render_origin));
		let identity_elements = Matrix4::create_identity().elements;
		let mut model = self.model_list[model_index].borrow_mut();
		if kind == Kind::Skin {
			self.skin_renderer.borrow().draw_depth(self.gl, &mut model, light_elements, &identity_elements);
		}
		else {
			self.skinned_renderer.borrow().draw_depth(self.gl, &mut model, light_elements, &identity_elements);
		}
	}

	//==============================================================================
	/// 해 그림자 드리우기. (툰과 Lit 은 그리기 줄, 스킨은 판에 바로)
	//==============================================================================
	fn cast_sun(&self, kind: Kind, is_relative: bool, shadow_map: &ShadowMap) {
		if kind.is_mesh() {
			let mut renderer = self.toon_renderer.borrow_mut();
			renderer.set_camera_relative_rendering(is_relative);
			self.create_queue(kind, false).draw_shadows(self.gl, &mut renderer, shadow_map);
			return;
		}
		self.begin_skinned_state();
		shadow_map.begin_render(self.gl);
		let focus_position = shadow_map.get_focus_position();
		if is_relative {
			self.draw_skinned_depth(kind, 1, &shadow_map.get_relative_light_view_projection_matrix(focus_position).elements, Some(focus_position));
		}
		else {
			self.draw_skinned_depth(kind, 1, &shadow_map.get_light_view_projection_matrix().elements, None);
		}
		if shadow_map.begin_character_render(self.gl) {
			let character_focus_position = shadow_map.get_character_focus_position();
			if is_relative {
				self.draw_skinned_depth(kind, 2, &shadow_map.get_relative_character_light_view_projection_matrix(character_focus_position).elements, Some(character_focus_position));
			}
			else {
				self.draw_skinned_depth(kind, 2, &shadow_map.get_character_light_view_projection_matrix().elements, None);
			}
		}
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 드리우기.
	//==============================================================================
	fn cast_local(&self, kind: Kind, is_relative: bool, shadow_atlas: &ShadowAtlas) {
		if kind.is_mesh() {
			let mut renderer = self.toon_renderer.borrow_mut();
			renderer.set_camera_relative_rendering(is_relative);
			self.create_queue(kind, true).draw_local_shadows(self.gl, &mut renderer, shadow_atlas);
			return;
		}
		self.begin_skinned_state();
		shadow_atlas.begin_render(self.gl);
		for tile_index in 0..shadow_atlas.get_tile_count() {
			let tile = shadow_atlas.get_tile(tile_index);
			shadow_atlas.begin_tile(self.gl, tile_index);
			for model_index in [1, 2] {
				if is_relative {
					self.draw_skinned_depth(kind, model_index, &tile.relative_view_projection_matrix.elements, Some(tile.position));
				}
				else {
					self.draw_skinned_depth(kind, model_index, &tile.view_projection_matrix.elements, None);
				}
			}
		}
	}

	//==============================================================================
	/// 해 그림자 판 걸기.
	//==============================================================================
	fn receive_sun(&self, kind: Kind, shadow_map: Option<&ShadowMap>, is_environment: bool) {
		if !kind.is_mesh() {
			self.edit_skinned(kind, |renderer| renderer.set_shadow(shadow_map, 0.8));
		}
		else if is_environment {
			self.edit_light_environment(kind, |light_environment| light_environment.set_shadow_map(shadow_map, 0.8));
		}
		else {
			self.toon_renderer.borrow_mut().set_shadow(shadow_map, 0.8);
		}
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 아틀라스 걸기.
	//==============================================================================
	fn receive_local(&self, kind: Kind, shadow_atlas: Option<&ShadowAtlas>, is_environment: bool) {
		if !kind.is_mesh() || is_environment {
			self.edit_light_environment(kind, |light_environment| light_environment.set_shadow_atlas(shadow_atlas, 0.8));
		}
		else {
			self.toon_renderer.borrow_mut().set_local_shadows(shadow_atlas, 0.8);
		}
	}

	//==============================================================================
	/// 해 그림자의 걸음을 차례로 그리기.
	///
	/// # 돌려줌
	/// 걸음마다의 화소.
	//==============================================================================
	fn run_sun(&self, kind: Kind, mode: Mode, step_list: &[SunStep], options: &RunOptions) -> Vec<Vec<u8>> {
		self.set_sun_color(kind, 1.0);
		self.set_filter(kind, options.filter);
		let create_map = || {
			let mut shadow_map = ShadowMap::new(self.gl, SunState::new().resolution).expect("그림자 판");
			shadow_map.set_update_mode(options.update_mode.0, options.update_mode.1);
			shadow_map
		};
		let mut state = SunState::new();
		let mut shadow_map = create_map();
		if mode == Mode::Once {
			self.receive_sun(kind, Some(&shadow_map), options.is_environment);
		}
		let mut frame_list = Vec::new();
		for (index, step) in step_list.iter().enumerate() {
			if mode == Mode::Fresh {
				state.merge(step);
				shadow_map.destroy(self.gl);
				shadow_map = create_map();
				let whole_step = state.to_step();
				apply_sun_step(self.gl, &mut shadow_map, &mut state, &whole_step);
			}
			else {
				apply_sun_step(self.gl, &mut shadow_map, &mut state, step);
			}
			let is_cast = options.cast_list.is_none_or(|cast_list| cast_list[index]);
			if is_cast && !options.is_cast_after {
				self.cast_sun(kind, options.is_relative, &shadow_map);
			}
			if mode != Mode::Once {
				self.receive_sun(kind, Some(&shadow_map), options.is_environment);
			}
			frame_list.push(self.draw_receivers(kind, false, options.is_relative));
			if is_cast && options.is_cast_after {
				self.cast_sun(kind, options.is_relative, &shadow_map);
			}
		}
		self.receive_sun(kind, None, false);
		shadow_map.destroy(self.gl);
		self.set_filter(kind, ShadowFilter::Pcf3x3);
		frame_list
	}

	//==============================================================================
	/// 점광과 스포트라이트의 걸음을 차례로 그리기.
	///
	/// # 돌려줌
	/// 걸음마다의 화소.
	//==============================================================================
	fn run_local(&self, kind: Kind, mode: Mode, step_list: &[LocalStep], options: &RunOptions) -> Vec<Vec<u8>> {
		self.set_sun_color(kind, 0.0);
		let create_atlas = |state: &LocalState| {
			let mut shadow_atlas = ShadowAtlas::new(self.gl, state.resolution, state.tile_resolution).expect("그림자 아틀라스");
			shadow_atlas.set_update_mode(options.update_mode.0, options.update_mode.1);
			shadow_atlas
		};
		let mut state = LocalState::new();
		self.edit_light_environment(kind, |light_environment| light_environment.set_point_lights(&state.create_lights()));
		let mut shadow_atlas = create_atlas(&state);
		if mode == Mode::Once {
			self.receive_local(kind, Some(&shadow_atlas), options.is_environment);
		}
		let mut frame_list = Vec::new();
		for (index, step) in step_list.iter().enumerate() {
			state.merge(step);
			if mode == Mode::Fresh {
				shadow_atlas.destroy(self.gl);
				shadow_atlas = create_atlas(&state);
			}
			else if step.resolution.is_some() || step.tile_resolution.is_some() {
				shadow_atlas.set_resolution(self.gl, state.resolution, state.tile_resolution);
			}
			if !options.is_light_fixed {
				self.edit_light_environment(kind, |light_environment| light_environment.set_point_lights(&state.create_lights()));
			}
			let mut source_environment = LightEnvironment::new();
			source_environment.set_point_lights(&state.create_lights());
			shadow_atlas.update_lights(&source_environment.read_shadow_light_sources());
			let is_cast = options.cast_list.is_none_or(|cast_list| cast_list[index]);
			if is_cast && !options.is_cast_after {
				self.cast_local(kind, options.is_relative, &shadow_atlas);
			}
			if mode != Mode::Once {
				self.receive_local(kind, Some(&shadow_atlas), options.is_environment);
			}
			frame_list.push(self.draw_receivers(kind, true, options.is_relative));
			if is_cast && options.is_cast_after {
				self.cast_local(kind, options.is_relative, &shadow_atlas);
			}
		}
		self.receive_local(kind, None, false);
		shadow_atlas.destroy(self.gl);
		self.edit_light_environment(kind, |light_environment| light_environment.set_point_lights(&[]));
		frame_list
	}
}

//==============================================================================
/// 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

//==============================================================================
/// 두 차례의 프레임마다 다른 화소 수.
//==============================================================================
fn compare_frames(first_list: &[Vec<u8>], second_list: &[Vec<u8>]) -> Vec<usize> {
	first_list.iter().zip(second_list).map(|(first, second)| count_different(first, second)).collect()
}

//==============================================================================
/// 앞 프레임과 다른 화소 수. (첫 프레임은 뺀다)
//==============================================================================
fn read_changes(frame_list: &[Vec<u8>]) -> Vec<usize> {
	frame_list.windows(2).map(|pair| count_different(&pair[0], &pair[1])).collect()
}

//==============================================================================
/// 색 판과 깊이 판을 붙인 프레임버퍼. (사람 피부는 색 판 넷)
//==============================================================================
fn create_target(gl: &GlContext, color_count: u32) -> GlFramebuffer {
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
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.draw_buffers(&buffer_list);
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	}
}

//==============================================================================
/// +z 를 보는 네모 판. (UV 0 ~ 1)
//==============================================================================
fn create_plate_geometry([left, bottom, right, top, z]: [f32; 5]) -> ToonGeometry {
	let [left, bottom, right, top, z] = [left as f64, bottom as f64, right as f64, top as f64, z as f64];
	ToonGeometry {
		positions: vec![left, bottom, z, right, bottom, z, right, top, z, left, top, z],
		normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
		indices: vec![0, 1, 2, 0, 2, 3],
		uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
		uvs1: Vec::new(),
	}
}

fn main() {
	let check_count = Cell::new(0u32);
	let check = |condition: bool, message: &str| {
		check_count.set(check_count.get() + 1);
		if !condition {
			panic!("시험 실패: {}", message);
		}
	};
	let check_zero = |difference_list: &[usize], message: &str| check(difference_list.iter().all(|count| *count == 0), &format!("{} (다른 화소 {:?})", message, difference_list));
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let identity = Matrix4::create_identity();

	// 장면.
	let mut camera = Camera3D::new();
	camera.set_perspective(0.6, 0.1, 30.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(EYE_ORIGIN[0], EYE_ORIGIN[1], EYE_ORIGIN[2]), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut toon_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	toon_renderer.set_async_program_build(false);
	let create_mesh = |renderer: &mut ToonRenderer, geometry: &ToonGeometry| {
		let mut builder = MeshBuilder::new();
		builder.add_part(geometry, &identity, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
	};
	let mesh_list = [WALL_PLATE, SCENE_PLATE, CHARACTER_PLATE].map(|plate| create_mesh(&mut toon_renderer, &create_plate_geometry(plate)));
	let box_mesh = create_mesh(&mut toon_renderer, &create_box_geometry(0.9, 0.9, 0.05));
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	let model_list = [WALL_PLATE, SCENE_PLATE, CHARACTER_PLATE].map(|plate| {
		let mut model = SkinnedModel::load_from_bytes(gl, &plateglb::build_plate_glb(&[plate]), &skinned_renderer).expect("네모 모형");
		model.set_material(0, Rc::new(LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 1.0, ..LitMaterialOptions::default() }))).expect("재질 걸기");
		model.update(0.0);
		RefCell::new(model)
	});
	for renderer in [&mut skinned_renderer, &mut *skin_renderer] {
		renderer.set_sun_direction(0.0, 0.0, 1.0);
		renderer.set_fog_range(1000.0, 2000.0);
		renderer.set_receives_character_shadow(true);
	}
	skin_renderer.set_light(0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0);
	skin_renderer.set_light(1, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
	skin_renderer.set_light(2, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
	skin_renderer.set_ambient_colors([0.0; 3], [0.0; 3], [0.0; 3]);
	let scene = Scene {
		gl,
		color_target: create_target(gl, 1),
		skin_target: create_target(gl, 4),
		camera,
		toon_renderer: RefCell::new(toon_renderer),
		skinned_renderer: RefCell::new(skinned_renderer),
		skin_renderer: RefCell::new(skin_renderer),
		// 받는 몫을 그대로 내는 재질. (감마 색 공간의 출력 pow(1 / 2.2) 를 미리 되돌려 화소 = 받는 몫 x 255)
		read_material: ToonMaterial::new(ToonMaterialChunks {
			name: String::from("shadowread"),
			surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor = vec3(1.0); }"),
			light_chunk: String::from("void applyLight(ToonSurface surface, inout ToonLighting lighting) { lighting.irradiance = pow(vec3(lighting.shadow), vec3(2.2)); lighting.specular = vec3(0.0); lighting.rim = vec3(0.0); }"),
			..ToonMaterialChunks::default()
		}),
		lit_material: LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 1.0, ..LitMaterialOptions::default() }),
		mesh_list,
		model_list,
	};
	let mut probe_list: Vec<String> = Vec::new();
	let relative = RunOptions { is_relative: true, ..DEFAULT_OPTIONS };
	let environment = RunOptions { is_environment: true, ..DEFAULT_OPTIONS };
	let every_frame = RunOptions { update_mode: (ShadowUpdateMode::EveryFrame, 1), ..DEFAULT_OPTIONS };
	let is_moved = |change_list: &[usize]| change_list.iter().all(|count| *count > 20);

	// 1. 해 그림자: 한 번 건 화면이 다시 건 화면, 새로 지어 건 화면과 같다.
	let sun_step_list = [
		SunStep::default(),
		SunStep { direction: Some([-0.35, -0.25, -1.0]), ..SunStep::default() },
		SunStep::default(),
		SunStep { focus: Some([2.7, 0.4, 0.0]), ..SunStep::default() },
		SunStep { focus: Some([0.1, 0.0, 0.0]), ..SunStep::default() },
		SunStep { bias: Some([0.5, 2.5]), ..SunStep::default() },
		SunStep { character_resolution: Some(256), ..SunStep::default() },
		SunStep { character_bounds: Some(([0.8, 0.5, 0.1], 1.9)), ..SunStep::default() },
		SunStep { character_resolution: Some(64), ..SunStep::default() },
		SunStep { character_resolution: Some(0), ..SunStep::default() },
		SunStep { resolution: Some(64), ..SunStep::default() },
		SunStep { light_angular_radius: Some(0.4), ..SunStep::default() },
		SunStep { extent: Some(2.0), ..SunStep::default() },
	];
	let sun_move_list = [
		SunStep::default(),
		SunStep { direction: Some([0.1, -0.3, -1.0]), ..SunStep::default() },
		SunStep { focus: Some([2.7, 0.4, 0.0]), direction: Some([-0.2, 0.1, -1.0]), ..SunStep::default() },
		SunStep { focus: Some([0.0; 3]), direction: Some([-0.35, -0.25, -1.0]), ..SunStep::default() },
		SunStep { direction: Some([0.3, 0.3, -1.0]), ..SunStep::default() },
	];
	// 깊이를 0 과 3 프레임에만 그릴 때 프레임마다 보일 화면. (그린 때의 것)
	let drawn_index_list = [0usize, 0, 0, 3, 3];
	let skipped_cast_list: &'static [bool] = &[true, false, false, true, false];
	for kind in [Kind::Toon, Kind::Lit, Kind::Pbr, Kind::Skin] {
		let mut variant_list = vec![("월드", DEFAULT_OPTIONS), ("카메라 상대", relative), ("PCSS", RunOptions { filter: ShadowFilter::Pcss16, ..DEFAULT_OPTIONS })];
		if kind.is_mesh() {
			variant_list.push(("장면 빛", environment));
			variant_list.push(("매 프레임", every_frame));
		}
		for (variant_name, options) in &variant_list {
			let name = format!("해 {} {}", kind.get_name(), variant_name);
			let once = scene.run_sun(kind, Mode::Once, &sun_step_list, options);
			let reset = scene.run_sun(kind, Mode::Reset, &sun_step_list, options);
			let fresh = scene.run_sun(kind, Mode::Fresh, &sun_step_list, options);
			check_zero(&compare_frames(&once, &reset), &format!("{}: 한 번 건 화면이 프레임마다 다시 건 화면과 같음", name));
			check_zero(&compare_frames(&once, &fresh), &format!("{}: 한 번 건 화면이 판을 새로 지어 건 화면과 같음", name));
			// 걸음이 화면을 바꾸는지. (스킨 렌더러의 장면 칸은 ShadowMap::set_bias 를 읽지 않아 치우침 걸음을 빼고, 빛 각반지름은 PCSS 에서만 본다)
			let change_list = read_changes(&fresh);
			for step in 1..sun_step_list.len() {
				if step == 2 || (step == 5 && !kind.is_mesh()) || (step == 11 && *variant_name != "PCSS") {
					continue;
				}
				check(change_list[step - 1] > 20, &format!("{}: 걸음 {} 이 화면을 바꿈 ({:?})", name, step, change_list));
			}
			check(change_list[1] == 0, &format!("{}: 그대로인 걸음은 화면도 그대로", name));
			probe_list.push(format!("탐침 {} {} 걸음마다 바뀐 화소 {:?}", kind.get_name(), variant_name, change_list));
		}
		// 깊이를 다시 그리지 않은 프레임. (빛 방향과 초점만 바꾼다)
		for (variant_name, options) in [("월드", DEFAULT_OPTIONS), ("카메라 상대", relative)] {
			let drawn = scene.run_sun(kind, Mode::Fresh, &sun_move_list, &options);
			let kept: Vec<Vec<u8>> = drawn_index_list.iter().map(|index| drawn[*index].clone()).collect();
			check(is_moved(&read_changes(&drawn)), &format!("해 {} {} 움직임이 화면을 바꿈", kind.get_name(), variant_name));
			for mode in [Mode::Once, Mode::Reset] {
				let name = format!("해 {} {} {:?}", kind.get_name(), variant_name, mode);
				let skipped = scene.run_sun(kind, mode, &sun_move_list, &RunOptions { cast_list: Some(skipped_cast_list), ..options });
				check_zero(&compare_frames(&skipped, &kept), &format!("{}: 드리우기를 건너뛴 프레임은 깊이를 그린 때의 빛으로 받음", name));
				let after = scene.run_sun(kind, mode, &sun_move_list, &RunOptions { is_cast_after: true, ..options });
				check_zero(&compare_frames(&after[1..], &drawn), &format!("{}: 그린 뒤에 드리우는 차례는 앞 프레임의 빛으로 받음", name));
				if kind.is_mesh() {
					let interval = scene.run_sun(kind, mode, &sun_move_list, &RunOptions { update_mode: (ShadowUpdateMode::Interval, 3), ..options });
					check_zero(&compare_frames(&interval, &kept), &format!("{}: Interval 3 의 사이 프레임은 깊이를 그린 때의 빛으로 받음", name));
				}
			}
		}
	}

	// 2. 점광과 스포트라이트.
	let local_step_list = [
		LocalStep::default(),
		LocalStep { point: Some([-0.2, 1.1, 1.4]), ..LocalStep::default() },
		LocalStep::default(),
		LocalStep { spot: Some([0.2, -0.8, 2.0]), spot_direction: Some([-0.1, 0.4, -1.0]), ..LocalStep::default() },
		LocalStep { has_filler: Some(true), ..LocalStep::default() },
		LocalStep { is_spot_cast: Some(false), ..LocalStep::default() },
		LocalStep { is_spot_cast: Some(true), is_point_cast: Some(false), ..LocalStep::default() },
		LocalStep { resolution: Some(256), tile_resolution: Some(128), ..LocalStep::default() },
		LocalStep { is_point_cast: Some(true), has_filler: Some(false), ..LocalStep::default() },
		LocalStep { tile_resolution: Some(32), ..LocalStep::default() },
	];
	let local_move_list = [
		LocalStep::default(),
		LocalStep { point: Some([-0.2, 1.1, 1.4]), ..LocalStep::default() },
		LocalStep { spot: Some([0.2, -0.8, 2.0]), spot_direction: Some([-0.1, 0.4, -1.0]), ..LocalStep::default() },
		LocalStep { point: Some([0.6, -0.4, 1.8]), ..LocalStep::default() },
		LocalStep { spot: Some([-0.4, 0.4, 2.4]), ..LocalStep::default() },
	];
	for kind in [Kind::Toon, Kind::Lit, Kind::Pbr] {
		let mut variant_list = vec![("월드", DEFAULT_OPTIONS), ("카메라 상대", relative)];
		if kind.is_mesh() {
			variant_list.push(("장면 빛", environment));
			variant_list.push(("매 프레임", every_frame));
		}
		for (variant_name, options) in &variant_list {
			let name = format!("점광 {} {}", kind.get_name(), variant_name);
			let once = scene.run_local(kind, Mode::Once, &local_step_list, options);
			let reset = scene.run_local(kind, Mode::Reset, &local_step_list, options);
			let fresh = scene.run_local(kind, Mode::Fresh, &local_step_list, options);
			check_zero(&compare_frames(&once, &reset), &format!("{}: 한 번 건 화면이 프레임마다 다시 건 화면과 같음", name));
			check_zero(&compare_frames(&once, &fresh), &format!("{}: 한 번 건 화면이 판을 새로 지어 건 화면과 같음", name));
			let change_list = read_changes(&fresh);
			for step in [1usize, 3, 5, 6, 7, 8, 9] {
				check(change_list[step - 1] > 20, &format!("{}: 걸음 {} 이 화면을 바꿈 ({:?})", name, step, change_list));
			}
			check(change_list[1] == 0, &format!("{}: 그대로인 걸음은 화면도 그대로", name));
			probe_list.push(format!("탐침 {} {} 걸음마다 바뀐 화소 {:?}", kind.get_name(), variant_name, change_list));
		}
		// 깊이를 다시 그리지 않은 프레임. (셰이딩의 빛은 그대로 두고 아틀라스의 빛만 옮긴다)
		for (variant_name, options) in [("월드", RunOptions { is_light_fixed: true, ..DEFAULT_OPTIONS }), ("카메라 상대", RunOptions { is_light_fixed: true, ..relative })] {
			let drawn = scene.run_local(kind, Mode::Fresh, &local_move_list, &options);
			let kept: Vec<Vec<u8>> = drawn_index_list.iter().map(|index| drawn[*index].clone()).collect();
			check(is_moved(&read_changes(&drawn)), &format!("점광 {} {} 움직임이 화면을 바꿈", kind.get_name(), variant_name));
			for mode in [Mode::Once, Mode::Reset] {
				let name = format!("점광 {} {} {:?}", kind.get_name(), variant_name, mode);
				let skipped = scene.run_local(kind, mode, &local_move_list, &RunOptions { cast_list: Some(skipped_cast_list), ..options });
				check_zero(&compare_frames(&skipped, &kept), &format!("{}: 드리우기를 건너뛴 프레임은 깊이를 그린 때의 빛으로 받음", name));
				let after = scene.run_local(kind, mode, &local_move_list, &RunOptions { is_cast_after: true, ..options });
				check_zero(&compare_frames(&after[1..], &drawn), &format!("{}: 그린 뒤에 드리우는 차례는 앞 프레임의 빛으로 받음", name));
				if kind.is_mesh() {
					let interval = scene.run_local(kind, mode, &local_move_list, &RunOptions { update_mode: (ShadowUpdateMode::Interval, 3), ..options });
					check_zero(&compare_frames(&interval, &kept), &format!("{}: Interval 3 의 사이 프레임은 깊이를 그린 때의 빛으로 받음", name));
				}
			}
		}
		// 빛 목록만 바뀌고 자리는 그대로인 프레임은 깊이를 다시 그리지 않아도 맞는 빛에 붙는다. (드리우지 않는 빛을 끼움, 스포트라이트를 뺌, 모두 뺌)
		let list_step_list = [LocalStep::default(), LocalStep { has_filler: Some(true), ..LocalStep::default() }, LocalStep { is_spot_cast: Some(false), ..LocalStep::default() }, LocalStep { is_point_cast: Some(false), ..LocalStep::default() }];
		let list_drawn = scene.run_local(kind, Mode::Fresh, &list_step_list, &DEFAULT_OPTIONS);
		for mode in [Mode::Once, Mode::Reset] {
			let kept = scene.run_local(kind, mode, &list_step_list, &RunOptions { cast_list: Some(&[true, false, false, false]), ..DEFAULT_OPTIONS });
			check_zero(&compare_frames(&kept, &list_drawn), &format!("점광 {} {:?}: 빛 목록만 바뀐 프레임은 맞는 빛에 붙음", kind.get_name(), mode));
		}
		if kind.is_mesh() {
			// 칸 나눔이 바뀌면 Interval 이어도 바로 다시 그린다.
			let layout_step_list = [LocalStep::default(), LocalStep { is_point_cast: Some(false), ..LocalStep::default() }, LocalStep { is_point_cast: Some(true), ..LocalStep::default() }];
			let interval = scene.run_local(kind, Mode::Once, &layout_step_list, &RunOptions { update_mode: (ShadowUpdateMode::Interval, 100), ..DEFAULT_OPTIONS });
			check_zero(&compare_frames(&interval, &scene.run_local(kind, Mode::Fresh, &layout_step_list, &DEFAULT_OPTIONS)), &format!("점광 {}: 칸 나눔이 바뀌면 Interval 100 이어도 바로 다시 그림", kind.get_name()));
			// 깊이를 한 번도 그리지 않은 아틀라스의 칸 크기만 바꿔도 따라간다.
			let tile_step_list = [LocalStep::default(), LocalStep { tile_resolution: Some(64), ..LocalStep::default() }];
			let late = scene.run_local(kind, Mode::Once, &tile_step_list, &RunOptions { cast_list: Some(&[false, true]), ..DEFAULT_OPTIONS });
			check_zero(&compare_frames(&late[1..], &scene.run_local(kind, Mode::Fresh, &tile_step_list, &DEFAULT_OPTIONS)[1..]), &format!("점광 {}: 깊이를 그리기 전에 바꾼 칸 크기도 따라감", kind.get_name()));
		}
	}

	// 3. 드리우개를 구운 뒤(움직이지 않은 지 30 프레임) 빛이 움직였다 멈추는 차례. (OnChange 를 한 번 건 화면이 EveryFrame 을 다시 건 화면과 같다)
	let mut baked_sun_step_list = vec![SunStep::default(); 36];
	baked_sun_step_list.extend([
		SunStep { direction: Some([-0.35, -0.25, -1.0]), ..SunStep::default() },
		SunStep::default(),
		SunStep::default(),
		SunStep { focus: Some([2.7, 0.4, 0.0]), ..SunStep::default() },
		SunStep { character_resolution: Some(128), ..SunStep::default() },
		SunStep::default(),
		SunStep { character_bounds: Some(([0.8, 0.5, 0.1], 1.5)), ..SunStep::default() },
	]);
	check_zero(&compare_frames(&scene.run_sun(Kind::Toon, Mode::Once, &baked_sun_step_list, &DEFAULT_OPTIONS), &scene.run_sun(Kind::Toon, Mode::Reset, &baked_sun_step_list, &every_frame)), "해: 드리우개를 구운 뒤 빛이 움직여도 매 프레임 그린 화면과 같음");
	let mut baked_local_step_list = vec![LocalStep::default(); 36];
	baked_local_step_list.extend([
		LocalStep { point: Some([-0.2, 1.1, 1.4]), ..LocalStep::default() },
		LocalStep::default(),
		LocalStep::default(),
		LocalStep { is_spot_cast: Some(false), ..LocalStep::default() },
		LocalStep { is_spot_cast: Some(true), ..LocalStep::default() },
		LocalStep::default(),
		LocalStep { has_filler: Some(true), ..LocalStep::default() },
	]);
	check_zero(&compare_frames(&scene.run_local(Kind::Toon, Mode::Once, &baked_local_step_list, &DEFAULT_OPTIONS), &scene.run_local(Kind::Toon, Mode::Reset, &baked_local_step_list, &every_frame)), "점광: 드리우개를 구운 뒤 빛이 움직여도 매 프레임 그린 화면과 같음");

	// 4. 뒤에서 비춘 얇은 상자. (앞면이 다 그늘인지, 빛을 돌린 뒤 다시 걸지 않는다)
	scene.set_sun_color(Kind::Toon, 1.0);
	let mut box_shadow_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	box_shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(-0.5, -1.0, -0.4), 1.5, 0.5, 20.0);
	{
		let mut renderer = scene.toon_renderer.borrow_mut();
		renderer.set_camera_relative_rendering(false);
		renderer.set_shadow(Some(&box_shadow_map), 1.0);
		box_shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(0.0, 0.0, 1.0), 1.5, 0.5, 20.0);
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&box_mesh, &identity, ToonDrawOptions { has_outline: false, material: Some(&scene.read_material), ..ToonDrawOptions::default() });
		queue.draw_shadows(gl, &mut renderer, &box_shadow_map);
		let mut front_camera = Camera3D::new(); // 가운데에서 보아 상자의 옆면이 보이지 않는다.
		front_camera.set_perspective(0.6, 0.1, 30.0);
		front_camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		front_camera.look_at(Vector3::create(0.0, 0.0, 6.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		scene.begin_target(scene.color_target, [0.0, 0.0, 1.0, 1.0]);
		queue.draw(gl, &mut renderer, &front_camera);
		renderer.set_shadow(None, 0.6);
	}
	let box_pixels = scene.read_pixels(scene.color_target);
	let body_count = box_pixels.chunks(4).filter(|pixel| pixel[0..3] != [0, 0, 255]).count();
	let dark_count = box_pixels.chunks(4).filter(|pixel| pixel[0..3] != [0, 0, 255] && pixel[0] < 8).count();
	check(body_count > 700 && dark_count == body_count, &format!("뒤에서 비춘 상자의 앞면이 다 그늘 ({} / {})", dark_count, body_count));
	box_shadow_map.destroy(gl);
	check(unsafe { gl.get_error() } == glow::NO_ERROR, "GL 오류 없음");

	println!("탐침 상자 {} / {}", dark_count, body_count);
	for probe in &probe_list {
		println!("{}", probe);
	}
	println!("한 번 건 그림자 판 따라가기 시험 통과 ({} 개 확인)", check_count.get());
}
