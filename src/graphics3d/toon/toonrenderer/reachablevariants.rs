//==============================================================================
//! 툰 렌더러가 나중에 지을 수 있는 변형을 셰이더 적기에 알리는 길. (core/reachableprogram.rs, 적기를 켰을 때만 돈다)
//! - 그리기마다, 하는 사람이 품질을 바꾸면 렌더러가 가질 값 한 벌(ToonQualityState)을 하나씩 걸어 보며 그리기와 같은 함수로 변형을 골라 적는다. 다 본 뒤 앞의 값으로 되돌린다.
//!   그래서 어느 품질로 적든, 적는 실행이 보여 준 재질과 빛에서 나올 수 있는 것이 다 적힌다.
//! - 품질을 따르지 않게 한 항목(set_quality_following, set_shadow_filter 같은 것)은 게임이 정한 값만 본다.
//! - 그리기의 뜨거운 길에서 부르는 것은 펴지 않고 차갑다고 적는다. (적기를 켜지 않은 게임의 그리기가 느려지지 않게)
//! - 새 품질 항목이 변형을 가르면 ToonQualityState 에 칸을 더하고 list_quality_states 와 apply_quality_state 에 넣는다.
//! - 툰의 기능을 더는 품질 항목(ToonFeatureMask)은 값이 끝없이 많다. 네 단계의 표에 든 값과 지금 값만 본다. 게임이 다른 값을 실행 중에 고르게 하면 그 값으로도 적는다.
//==============================================================================
use super::*;
use crate::core::reachableprogram::{branch_states, is_feature_reachable, is_first_note, note_once, read_reachable_feature_mask, read_switch_values, ReachableFeature};
use crate::graphics3d::lightenvironment::LightQualityState;

//==============================================================================
/// 품질이 바뀌며 렌더러가 가질 수 있는 값 한 벌. (follow_quality_settings 가 거는 것과, 받는 그림자 판과 후처리가 품질을 따라 주고 빼는 것)
//==============================================================================
#[derive(Clone, Copy)]
struct ToonQualityState {
	is_shadow_enabled: bool,
	shadow_filter: ShadowFilter,
	is_shadow_extinction_enabled: bool,
	is_local_shadow_enabled: bool,
	/// 받는 그림자 판에 캐릭터 칸이 있는지. (CharacterShadowResolution)
	has_character_shadow: bool,
	/// 덜어 낼 그리기 낱말과 빛 낱말. (ToonFeatureMask)
	quality_feature_masks: (u32, u32),
	/// 모서리 어둠을 받는지와 그 색을 받는지. (AmbientOcclusion)
	is_ambient_occlusion: bool,
	is_ambient_occlusion_colored: bool,
	/// 화면 공간 반사가 바꿀 몫을 적는지. (ScreenSpaceReflection)
	is_reflection_share_written: bool,
	light: LightQualityState,
}

//==============================================================================
/// 값을 걸어 보는 동안 치워 두는 것. (셈에는 있는지만 쓰여 값 한 벌에 담지 않는 것)
//==============================================================================
struct SavedReception {
	state: ToonQualityState,
	light_state_list: Vec<LightQualityState>,
	ambient_occlusion_input: Option<ToonAmbientOcclusionInput>,
	ambient_occlusion_color: [f64; 3],
	is_ambient_occlusion_multi_bounce: bool,
	character_input: Option<ToonCharacterShadowInput>,
}

//==============================================================================
/// 그리기 하나에서 품질이 가를 수 있는 것. (가르지 못하는 항목은 값을 걸어 보지 않는다)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct VariantScope {
	/// 셰이더를 든 재질인지. (환경 반사와 점광 그림자를 키워드로 가른다, 툰 몸은 툰의 기능을 품질이 던다)
	is_mesh: bool,
	/// 그림자 꿰뚫음을 준 그리기인지.
	has_shadow_extinction: bool,
	/// 라이트맵을 받는 그리기인지.
	has_lightmap: bool,
	/// 화면 공간 반사의 몫을 적을 수 있는 그리기인지.
	is_reflection_shared: bool,
	/// 줄 하나를 통째로 보는 미리 짓기인지. (그림자 판을 걸기 전에도 받는 것으로 보고, 준 빛 묶음과 함께 기본 빛 묶음도 본다)
	is_prewarm: bool,
}

//==============================================================================
/// 셰이더를 든 재질의 그리기 하나. (draw_mesh_material_with_count 와 미리 짓기가 넘긴다)
//==============================================================================
pub(super) struct ReachableMeshDraw<'a> {
	pub(super) mesh_material: &'a dyn MeshMaterial,
	pub(super) options: ToonDrawOptions<'a>,
	pub(super) instance_layout: Option<&'a ToonInstanceLayout>,
	pub(super) is_instanced: bool,
	pub(super) is_morphed: bool,
	/// 옛 겉모습의 꼴 없는 그리기인지.
	pub(super) is_plain: bool,
	pub(super) has_vertex_color: bool,
	/// 물체의 월드 경계 구. (반사 프로브를 고른다, 자리를 모르는 미리 짓기면 None)
	pub(super) probe_sphere: Option<[f64; 4]>,
}

impl ToonRenderer {
	//==============================================================================
	/// 지금의 품질 값 한 벌.
	//==============================================================================
	fn read_quality_state(&self, light_environment: &LightEnvironment) -> ToonQualityState {
		ToonQualityState {
			is_shadow_enabled: self.is_shadow_enabled,
			shadow_filter: self.shadow_filter,
			is_shadow_extinction_enabled: self.is_shadow_extinction_enabled,
			is_local_shadow_enabled: self.is_local_shadow_enabled,
			has_character_shadow: self.shadow_input.as_ref().is_some_and(|shadow_input| shadow_input.character_input.is_some()),
			quality_feature_masks: (self.quality_draw_feature_mask, self.quality_light_feature_mask),
			is_ambient_occlusion: self.ambient_occlusion_input.is_some(),
			is_ambient_occlusion_colored: self.is_ambient_occlusion_colored(),
			is_reflection_share_written: self.is_reflection_share_written,
			light: light_environment.read_quality_state(),
		}
	}

	//==============================================================================
	/// 품질이 바뀌며 가질 수 있는 값 한 벌의 목록.
	///
	/// # 인자
	/// - `light_set_list`: 그리기에 건 빛 묶음. (비면 기본 빛 묶음)
	/// - `scope`: 가를 수 있는 것.
	//==============================================================================
	fn list_quality_states(&self, light_set_list: &[&ToonLightSet], scope: VariantScope) -> Vec<ToonQualityState> {
		let mut light_environment_list: Vec<&LightEnvironment> = light_set_list.iter().map(|light_set| light_set.get_light_environment()).collect();
		if light_environment_list.is_empty() || scope.is_prewarm {
			light_environment_list.insert(0, self.light_set.get_light_environment());
		}
		let current = self.read_quality_state(light_environment_list[0]);
		let mut state_list = vec![current];
		if scope.is_prewarm || self.shadow_input.is_some() || self.texture_shadow_input.is_some() {
			branch_states(&mut state_list, read_switch_values(self.is_shadow_enabled_quality_following, current.is_shadow_enabled), |state, is_enabled| state.is_shadow_enabled = is_enabled);
			// Pcss32 는 Pcss16 과 같은 변형이다. (표본 수는 유니폼)
			let shadow_filter_list: &[ShadowFilter] = if self.is_shadow_filter_quality_following { &[ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16] } else { &[current.shadow_filter] };
			branch_states(&mut state_list, shadow_filter_list, |state, shadow_filter| state.shadow_filter = shadow_filter);
			if scope.has_shadow_extinction {
				branch_states(&mut state_list, read_switch_values(self.is_shadow_extinction_quality_following, current.is_shadow_extinction_enabled), |state, is_enabled| state.is_shadow_extinction_enabled = is_enabled);
			}
			if self.shadow_input.is_some() && (current.has_character_shadow || is_feature_reachable(ReachableFeature::CharacterShadow)) {
				branch_states(&mut state_list, &[true, false], |state, has_character_shadow| state.has_character_shadow = has_character_shadow);
			}
		}
		if scope.is_mesh && self.local_shadow_input.is_some() {
			branch_states(&mut state_list, read_switch_values(self.is_local_shadow_enabled_quality_following, current.is_local_shadow_enabled), |state, is_enabled| state.is_local_shadow_enabled = is_enabled);
		}
		if !scope.is_mesh && self.is_feature_mask_quality_following {
			let mut feature_masks_list = vec![current.quality_feature_masks];
			for quality_values in crate::core::engine::read_global_quality_level_values() {
				let feature_masks = read_quality_feature_masks(quality_values.toon_feature_mask);
				if !feature_masks_list.contains(&feature_masks) {
					feature_masks_list.push(feature_masks);
				}
			}
			branch_states(&mut state_list, &feature_masks_list, |state, feature_masks| state.quality_feature_masks = feature_masks);
		}
		// 모서리 어둠. (끈 것은 늘, 켠 것은 지금 받거나 후처리가 품질을 따라 켤 수 있을 때)
		if current.is_ambient_occlusion || is_feature_reachable(ReachableFeature::AmbientOcclusion) {
			let mut occlusion_list = vec![(false, false)];
			let is_colored_reachable = is_feature_reachable(ReachableFeature::AmbientOcclusionColor);
			if !is_colored_reachable || (current.is_ambient_occlusion && !current.is_ambient_occlusion_colored) {
				occlusion_list.push((true, false));
			}
			if is_colored_reachable || current.is_ambient_occlusion_colored {
				occlusion_list.push((true, true));
			}
			branch_states(&mut state_list, &occlusion_list, |state, (is_ambient_occlusion, is_colored)| {
				state.is_ambient_occlusion = is_ambient_occlusion;
				state.is_ambient_occlusion_colored = is_colored;
			});
		}
		if scope.is_reflection_shared && (current.is_reflection_share_written || is_feature_reachable(ReachableFeature::ScreenReflection)) {
			branch_states(&mut state_list, &[true, false], |state, is_written| state.is_reflection_share_written = is_written);
		}
		let mut light_state_list: Vec<LightQualityState> = Vec::new();
		for light_environment in light_environment_list {
			for light_state in light_environment.list_quality_states(scope.is_mesh, scope.has_lightmap) {
				if !light_state_list.contains(&light_state) {
					light_state_list.push(light_state);
				}
			}
		}
		branch_states(&mut state_list, &light_state_list, |state, light_state| state.light = light_state);
		state_list
	}

	//==============================================================================
	/// 품질 값 한 벌 걸기. (변형을 고르는 셈이 읽는 값만, 유니폼과 판은 건드리지 않는다)
	//==============================================================================
	fn apply_quality_state(&mut self, light_set_list: &[&ToonLightSet], state: &ToonQualityState) {
		self.is_shadow_enabled = state.is_shadow_enabled;
		self.shadow_filter = state.shadow_filter;
		self.is_shadow_extinction_enabled = state.is_shadow_extinction_enabled;
		self.is_local_shadow_enabled = state.is_local_shadow_enabled;
		(self.quality_draw_feature_mask, self.quality_light_feature_mask) = state.quality_feature_masks;
		self.is_reflection_share_written = state.is_reflection_share_written;
		if let Some(shadow_input) = self.shadow_input.as_mut() {
			shadow_input.character_input = state.has_character_shadow.then_some(ToonCharacterShadowInput { resolution: 1, bias: [0.0; 4], filter_settings: [0.0; 4], regions: [[0.0; 4]; 2] });
		}
		self.ambient_occlusion_input = state.is_ambient_occlusion.then_some(ToonAmbientOcclusionInput { texture: self.white_texture, origin: [0.0, 0.0], direct_lighting_strength: 0.0 });
		self.ambient_occlusion_color = if state.is_ambient_occlusion_colored { [1.0; 3] } else { [0.0; 3] };
		self.is_ambient_occlusion_multi_bounce = false;
		self.light_set.get_light_environment().apply_quality_state(&state.light);
		for light_set in light_set_list {
			light_set.get_light_environment().apply_quality_state(&state.light);
		}
		self.feature_light_cache.set((0, u64::MAX, 0)); // 빛 묶음의 판 번호를 올리지 않고 한도를 바꿨다.
	}

	//==============================================================================
	/// 가질 수 있는 품질 값 한 벌마다 걸고 부르기. (끝나면 앞의 값으로 되돌린다)
	//==============================================================================
	fn visit_quality_states(&mut self, light_set_list: &[&ToonLightSet], scope: VariantScope, visit: &mut dyn FnMut(&ToonRenderer)) {
		// 아직 따르지 않은 품질을 먼저 건다. (변형을 고르는 셈이 안에서 따르면 걸어 본 값을 덮고, 되돌린 값이 옛 품질이 된다)
		for light_environment in std::iter::once(&self.light_set).chain(light_set_list.iter().copied()).map(ToonLightSet::get_light_environment) {
			light_environment.follow_quality_settings();
		}
		let state_list = self.list_quality_states(light_set_list, scope);
		let saved = SavedReception {
			state: self.read_quality_state(self.light_set.get_light_environment()),
			light_state_list: light_set_list.iter().map(|light_set| light_set.get_light_environment().read_quality_state()).collect(),
			ambient_occlusion_input: self.ambient_occlusion_input.take(),
			ambient_occlusion_color: self.ambient_occlusion_color,
			is_ambient_occlusion_multi_bounce: self.is_ambient_occlusion_multi_bounce,
			character_input: self.shadow_input.as_mut().and_then(|shadow_input| shadow_input.character_input.take()),
		};
		for state in &state_list {
			self.apply_quality_state(light_set_list, state);
			visit(self);
		}
		self.apply_quality_state(&[], &saved.state);
		for (light_set, light_state) in light_set_list.iter().zip(&saved.light_state_list) {
			light_set.get_light_environment().apply_quality_state(light_state);
		}
		self.ambient_occlusion_input = saved.ambient_occlusion_input;
		self.ambient_occlusion_color = saved.ambient_occlusion_color;
		self.is_ambient_occlusion_multi_bounce = saved.is_ambient_occlusion_multi_bounce;
		if let Some(shadow_input) = self.shadow_input.as_mut() {
			shadow_input.character_input = saved.character_input;
		}
	}

	//==============================================================================
	/// 변형을 고르는 셈이 읽는 렌더러의 꼴. (빛 묶음과 그리기의 것은 빼고, 같으면 같은 변형들이 나온다)
	//==============================================================================
	fn read_variant_shape(&self) -> impl std::hash::Hash {
		(
			(self.renderer.color_space, self.applied_quality_change_serial, read_reachable_feature_mask()),
			[self.is_shadow_enabled_quality_following, self.is_shadow_filter_quality_following, self.is_shadow_extinction_quality_following, self.is_local_shadow_enabled_quality_following, self.is_feature_mask_quality_following],
			(self.is_shadow_enabled, self.shadow_filter, self.is_shadow_extinction_enabled, self.is_local_shadow_enabled, self.quality_draw_feature_mask, self.quality_light_feature_mask),
			(self.shadow_input.as_ref().map(|shadow_input| shadow_input.character_input.is_some()), self.texture_shadow_input.is_some(), self.local_shadow_input.is_some()),
			(self.ambient_occlusion_input.is_some(), self.is_ambient_occlusion_colored(), self.is_reflection_share_written),
		)
	}

	//==============================================================================
	/// 그리기가 쓸 수 있는 LOD 교차 페이드 값. (LodGroup 이 단계를 바꾸는 동안만 1 보다 작다)
	//==============================================================================
	fn list_lod_fades(options: &ToonDrawOptions) -> &'static [f64] {
		match (is_feature_reachable(ReachableFeature::LodFade), read_lod_fade(options.lod_fade) < 1.0) {
			(true, _) => &[1.0, 0.5],
			(false, true) => &[0.5],
			(false, false) => &[1.0],
		}
	}

	//==============================================================================
	/// 디더를 넣은 칸인지가 가질 수 있는 값. (프로그램의 요청에서, list_lod_fades 와 같은 뜻)
	//==============================================================================
	fn list_lod_faded(is_lod_faded: bool) -> &'static [bool] {
		read_switch_values(is_feature_reachable(ReachableFeature::LodFade), is_lod_faded)
	}

	//==============================================================================
	/// 툰 재질의 그리기 하나가 나중에 지을 수 있는 것 적기. (몸의 변형, 기본 칸, 그림자 깊이, 바깥선)
	///
	/// # 인자
	/// - `options`: 그리기 꼴.
	/// - `outline_feature_mask`: 바깥선 갈래. (켜지 않았으면 0)
	/// - `instance_layout`: 영구 인스턴스 버퍼의 꼴.
	/// - `is_morphed`: 모프 타깃을 넣은 칸인지.
	/// - `is_instanced`: 인스턴스로 그리는지.
	//==============================================================================
	#[cold]
	#[inline(never)]
	pub(super) fn note_reachable_solid(&mut self, options: &ToonDrawOptions, outline_feature_mask: u32, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool, is_instanced: bool) {
		let color_space = self.renderer.color_space;
		let material = options.material;
		let owner_key = (material.map_or(0, |material| material.get_id()), instance_layout.map_or(0, |instance_layout| instance_layout.get_id()), color_space);
		let light_set = options.light_set.unwrap_or(&self.light_set);
		let lightmap = light_set.get_light_environment().read_lightmap(options.lightmap_index).filter(|_| !is_instanced);
		let scope = VariantScope { is_mesh: false, has_shadow_extinction: read_shadow_extinction(options) > 0.0, has_lightmap: lightmap.is_some(), is_reflection_shared: false, is_prewarm: false };
		let light_response = light_set.get_light_response();
		let draw_shape = (ToonRenderer::read_content_feature_mask(options), options.receives_character_shadow, options.is_body_drawn, read_lod_fade(options.lod_fade) < 1.0, outline_feature_mask, is_morphed, is_instanced);
		let light_shape = (self.read_light_feature_mask(light_set, None, false), light_response.is_lightmap_diffuse(), light_response.is_light_probe_diffuse(), light_response.is_environment_diffuse(), lightmap.map(|lightmap| lightmap.get_direction_texture().is_some()));
		if !is_first_note(&("ToonRenderer/solid", owner_key, scope, draw_shape, light_shape, light_set.get_light_environment().read_variant_shape(), self.read_variant_shape())) {
			return;
		}
		let toon_shader = read_toon_shader();
		let full_body_sampler_count = read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT;
		let is_alpha_tested = options.alpha_cutoff > 0.0;
		let depth_variant = (if is_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | (if read_dissolve_amount(options) > 0.0 { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if is_alpha_tested && read_uv_motion(options).is_some() { DEPTH_VARIANT_UV_MOTION } else { 0 });
		let light_set_list: Vec<&ToonLightSet> = options.light_set.into_iter().collect();
		for lod_fade in ToonRenderer::list_lod_fades(options) {
			let options = ToonDrawOptions { lod_fade: *lod_fade, ..*options };
			let program_slot = read_program_slot(is_morphed, *lod_fade < 1.0);
			note_once(("ToonRenderer/set", owner_key, program_slot), |programs| {
				for request in ToonRenderer::create_program_set_requests(material, instance_layout, color_space, program_slot) {
					programs.add_request(&toon_shader, &request);
				}
			});
			if depth_variant != 0 {
				note_once(("ToonRenderer/depth", owner_key, program_slot, depth_variant), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_depth_request(material, instance_layout, color_space, program_slot, depth_variant)));
			}
			if outline_feature_mask != 0 {
				note_once(("ToonRenderer/outline", owner_key, program_slot, outline_feature_mask), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_outline_request(material, instance_layout, color_space, program_slot, outline_feature_mask)));
			}
			if !options.is_body_drawn {
				continue;
			}
			self.visit_quality_states(&light_set_list, scope, &mut |renderer| {
				let is_ambient_occlusion = renderer.ambient_occlusion_input.is_some();
				if is_ambient_occlusion && full_body_sampler_count < TOON_MAXIMUM_SOLID_SAMPLERS {
					note_once(("ToonRenderer/ao", owner_key, program_slot), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_solid_request(material, instance_layout, true, color_space, None, program_slot)));
				}
				let (feature_mask, light_feature_mask) = renderer.read_solid_feature_masks(&options, is_morphed, is_instanced);
				ToonRenderer::note_solid_variant(&toon_shader, owner_key, (material, instance_layout), is_ambient_occlusion, (feature_mask, light_feature_mask));
			});
		}
	}

	//==============================================================================
	/// 몸 변형 하나 적기. (모든 갈래를 켠 것은 기본 칸이고, 샘플러 한도를 넘으면 그리지 않거나 모서리 어둠을 뺀다, read_body_ambient_occlusion 과 같은 셈)
	//==============================================================================
	fn note_solid_variant(toon_shader: &Shader, owner_key: (u32, u32, ColorSpace), (material, instance_layout): (Option<&ToonMaterial>, Option<&ToonInstanceLayout>), is_ambient_occlusion: bool, (feature_mask, light_feature_mask): (u32, u32)) {
		let sampler_count = read_material_sampler_count(material) + read_builtin_sampler_count(feature_mask, light_feature_mask);
		if sampler_count > TOON_MAXIMUM_SOLID_SAMPLERS || is_full_feature_mask(feature_mask, light_feature_mask) {
			return;
		}
		let is_ambient_occlusion = is_ambient_occlusion && sampler_count < TOON_MAXIMUM_SOLID_SAMPLERS;
		note_once(("ToonRenderer/body", owner_key, is_ambient_occlusion, feature_mask, light_feature_mask), |programs| programs.add_request(toon_shader, &ToonRenderer::create_solid_request(material, instance_layout, is_ambient_occlusion, owner_key.2, Some((feature_mask, light_feature_mask)), feature_mask & TOON_PROGRAM_SLOT_BITS)));
	}

	//==============================================================================
	/// 셰이더를 든 재질의 그리기 하나가 나중에 지을 수 있는 것 적기. (몸의 변형과 그림자 깊이)
	//==============================================================================
	#[cold]
	#[inline(never)]
	pub(super) fn note_reachable_mesh(&mut self, draw: &ReachableMeshDraw) {
		let color_space = self.renderer.color_space;
		let mesh_material = draw.mesh_material;
		let material_base = mesh_material.get_material_base();
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		let options = &draw.options;
		let is_alpha_tested = read_draw_alpha_cutoff(options) > 0.0;
		let is_dissolved = read_dissolve_amount(options) > 0.0;
		let material_keyword_mask = table.read_draw_keyword_mask(mesh_material, color_space, is_alpha_tested, is_dissolved, is_draw_alpha_ignored(options), draw.has_vertex_color);
		let light_set = options.light_set.unwrap_or(&self.light_set);
		let light_environment = light_set.get_light_environment();
		let lightmap = light_environment.read_lightmap(options.lightmap_index).filter(|_| !draw.is_instanced);
		let scope = VariantScope { is_mesh: true, has_shadow_extinction: read_shadow_extinction(options) > 0.0, has_lightmap: lightmap.is_some(), is_reflection_shared: table.reflection_share != 0 && !is_transparent_draw(options), is_prewarm: false };
		// 프로브를 하나라도 비추는 자리인지. (섞지 않는 품질에서는 닿지 않는 물체가 환경만 받는다)
		let is_probe_reached = draw.probe_sphere.is_some_and(|probe_sphere| light_environment.get_reflection_probes().is_some_and(|reflection_probes| reflection_probes.select_probes(&probe_sphere, true).first.is_some()));
		let material_shape = (shader.get_id(), material_base.get_id(), material_keyword_mask, material_base.get_receives_shadow(), material_base.get_receives_fog(), std::mem::discriminant(&material_base.get_receives_indirect()), material_base.get_sampler_count());
		let draw_shape = ((options.receives_shadow, options.receives_character_shadow, options.is_body_drawn, is_alpha_tested, is_dissolved), read_lod_fade(options.lod_fade) < 1.0, draw.is_morphed, draw.is_plain, draw.is_instanced, draw.instance_layout.map(|instance_layout| instance_layout.get_id()), self.mesh_body_pass, draw.probe_sphere.is_some(), is_probe_reached);
		if !is_first_note(&("ToonRenderer/mesh", scope, material_shape, draw_shape, lightmap.map(|lightmap| lightmap.get_direction_texture().is_some()), light_environment.read_variant_shape(), self.read_variant_shape())) {
			return;
		}
		let light_set_list: Vec<&ToonLightSet> = options.light_set.into_iter().collect();
		let note_request = |request: &ShaderProgramRequest| note_once(("ToonRenderer/mesh request", ShaderProgramCache::read_program_key(&shader, request), color_space), |programs| programs.add_request(&shader, request));
		for lod_fade in ToonRenderer::list_lod_fades(options) {
			let options = ToonDrawOptions { lod_fade: *lod_fade, ..*options };
			let is_lod_faded = *lod_fade < 1.0;
			note_request(&self.create_mesh_program_request(material_base, draw.instance_layout, ShaderPass::ShadowCaster, draw.is_morphed, is_lod_faded, is_alpha_tested, false, table.read_depth_keyword_mask(mesh_material, color_space, is_alpha_tested, is_dissolved, draw.has_vertex_color), if draw.is_plain { table.plain_draw } else { 0 }, IndirectMode::Hemisphere));
			if !options.is_body_drawn {
				continue;
			}
			self.visit_quality_states(&light_set_list, scope, &mut |renderer| {
				let light_environment = options.light_set.unwrap_or(&renderer.light_set).get_light_environment();
				let mut scene_list: Vec<(u32, IndirectMode)> = Vec::new();
				if let Some(probe_sphere) = draw.probe_sphere {
					let body_plan = renderer.read_mesh_body_plan(&shader, &table, material_base, material_keyword_mask, &options, draw.is_plain, draw.is_instanced, &|| probe_sphere);
					scene_list.push((body_plan.scene_keyword_mask, body_plan.indirect_mode));
				}
				// 반사 큐브와 프로브는 반사를 켠 품질에서만 지어진다. 다 지어진 뒤의 것도 본다.
				let (planned_mask, planned_mode) = renderer.read_mesh_built_scene(&shader, &table, material_base, material_keyword_mask, light_environment, options.receives_shadow, read_shadow_extinction(&options) > 0.0, light_environment.read_lightmap(options.lightmap_index).filter(|_| !draw.is_instanced), true);
				let added_mask = (if draw.is_plain { table.plain_draw } else { 0 }) | (if renderer.is_reflection_share_written { table.reflection_share } else { 0 });
				scene_list.push((planned_mask | added_mask, planned_mode));
				scene_list.extend(ToonRenderer::read_probe_lit_mask(&shader, &table, material_base, material_keyword_mask, light_environment, planned_mask).map(|probe_lit_mask| (probe_lit_mask | added_mask, planned_mode)));
				for (scene_keyword_mask, indirect_mode) in scene_list {
					renderer.note_mesh_body(&note_request, &shader, material_base, (draw.instance_layout, draw.is_morphed, is_lod_faded), renderer.mesh_body_pass, material_keyword_mask, scene_keyword_mask, indirect_mode);
				}
			});
		}
	}

	//==============================================================================
	/// 셰이더를 든 재질의 몸 하나 적기. (지금 모서리 어둠을 받는지대로, 샘플러 한도를 넘으면 그리지 않거나 모서리 어둠을 뺀다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn note_mesh_body(&self, note_request: &dyn Fn(&ShaderProgramRequest), shader: &Shader, material_base: &MaterialBase, (instance_layout, is_morphed, is_lod_faded): (Option<&ToonInstanceLayout>, bool, bool), pass: ShaderPass, material_keyword_mask: u32, scene_keyword_mask: u32, indirect_mode: IndirectMode) {
		if let Some(is_ambient_occlusion) = ToonRenderer::limit_mesh_ambient_occlusion(shader, material_base, material_keyword_mask, scene_keyword_mask, self.ambient_occlusion_input.is_some()) {
			note_request(&self.create_mesh_program_request(material_base, instance_layout, pass, is_morphed, is_lod_faded, false, is_ambient_occlusion, material_keyword_mask, scene_keyword_mask, indirect_mode));
		}
	}

	//==============================================================================
	/// 그리기 줄이 담은 것 하나의 그림자 깊이와 앞머리 그림자 적기. (줄이 그릴 때마다 부른다)
	/// - 그림자를 끈 품질로 적으면 드리우기만 하는 것은 한 번도 그려지지 않는다. 앞머리 그림자의 길(FrontHairShadowPath)은 품질이 고른다.
	///
	/// # 인자
	/// - `options`, `mesh`: 담은 것.
	/// - `instance_layout`: 영구 인스턴스 버퍼의 꼴.
	/// - `is_shadow_caster`: 그림자 판에 드리우는지.
	/// - `hair_shadow_roles`: 앞머리 그림자를 드리우는지와 받는지. (그리지 않는 줄이면 둘 다 거짓)
	//==============================================================================
	pub(crate) fn note_reachable_shadows<'a>(&self, options: &ToonDrawOptions<'a>, mesh: &ToonMesh, instance_layout: Option<&'a ToonInstanceLayout>, is_shadow_caster: bool, (is_hair_cast, is_hair_received): (bool, bool)) {
		let color_space = self.renderer.color_space;
		let toon_shader = read_toon_shader();
		if is_hair_cast || is_hair_received {
			let mut request_list = Vec::new();
			FakeShadowProgramRequest::collect(options, mesh, instance_layout, false, 0, &mut request_list);
			if is_hair_received {
				FakeShadowProgramRequest::collect(options, mesh, instance_layout, false, FAKE_SHADOW_VARIANT_HAIR, &mut request_list);
			}
			for request in &request_list {
				self.note_fake_shadow(&toon_shader, request);
			}
		}
		if !is_shadow_caster && !is_hair_cast {
			return;
		}
		let is_alpha_tested = read_draw_alpha_cutoff(options) > 0.0;
		let is_dissolve_given = ToonDissolve::from_draw_options(options).read_mode_index() != 0;
		for (is_morphed, is_dissolved, lod_fade) in [false, true].into_iter().flat_map(|is_morphed| [false, true].into_iter().flat_map(move |is_dissolved| ToonRenderer::list_lod_fades(options).iter().map(move |lod_fade| (is_morphed, is_dissolved, *lod_fade)))) {
			if (is_morphed && mesh.get_morph().is_none()) || (is_dissolved && !is_dissolve_given) {
				continue;
			}
			match options.mesh_material {
				Some(mesh_material) => {
					let shader = mesh_material.get_shader();
					let table = self.read_mesh_shader_table(&shader);
					let material_keyword_mask = table.read_depth_keyword_mask(mesh_material, color_space, is_alpha_tested, is_dissolved, mesh.has_vertex_color);
					let request = self.create_mesh_program_request(mesh_material.get_material_base(), instance_layout, ShaderPass::ShadowCaster, is_morphed, lod_fade < 1.0, is_alpha_tested, false, material_keyword_mask, 0, IndirectMode::Hemisphere);
					note_once(("ToonRenderer/mesh request", ShaderProgramCache::read_program_key(&shader, &request), color_space), |programs| programs.add_request(&shader, &request));
				}
				None => {
					let owner_key = (options.material.map_or(0, |material| material.get_id()), instance_layout.map_or(0, |instance_layout| instance_layout.get_id()), color_space);
					let program_slot = read_program_slot(is_morphed, lod_fade < 1.0);
					let depth_variant = (if is_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | (if is_dissolved { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if is_alpha_tested && read_uv_motion(options).is_some() { DEPTH_VARIANT_UV_MOTION } else { 0 });
					note_once(("ToonRenderer/depth", owner_key, program_slot, depth_variant), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_depth_request(options.material, instance_layout, color_space, program_slot, depth_variant)));
				}
			}
		}
	}

	//==============================================================================
	/// 가짜 그림자나 앞머리 그림자 하나 적기. (LOD 교차 페이드를 쓰면 디더를 넣은 것도)
	//==============================================================================
	#[cold]
	#[inline(never)]
	pub(super) fn note_fake_shadow(&self, toon_shader: &Shader, request: &FakeShadowProgramRequest) {
		for is_lod_faded in ToonRenderer::list_lod_faded(request.program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0) {
			self.note_fake_shadow_slot(toon_shader, &FakeShadowProgramRequest { program_slot: read_program_slot(request.program_slot & TOON_DRAW_FEATURE_MORPH != 0, *is_lod_faded), ..*request });
		}
	}

	//==============================================================================
	/// 가짜 그림자나 앞머리 그림자의 칸 하나 적기.
	//==============================================================================
	fn note_fake_shadow_slot(&self, toon_shader: &Shader, request: &FakeShadowProgramRequest) {
		let color_space = self.renderer.color_space;
		if let Some((overlay_shader, _, program_request)) = self.create_mesh_overlay_request(request) {
			note_once(("ToonRenderer/mesh request", ShaderProgramCache::read_program_key(&overlay_shader, &program_request), color_space), |programs| programs.add_request(&overlay_shader, &program_request));
			return;
		}
		note_once(("ToonRenderer/fake shadow", ToonRenderer::read_fake_shadow_key(request), request.shadow_variant, color_space), |programs| programs.add_request(toon_shader, &ToonRenderer::create_fake_shadow_request(request, color_space)));
	}

	//==============================================================================
	/// 미리 짓기가 다른 품질에서 지을 것 적기. (품질 값 한 벌마다 목록을 다시 지어 본다)
	///
	/// # 인자
	/// - `light_set_list`: 목록이 읽는 빛 묶음. (기본 빛 묶음은 늘 본다)
	/// - `read_requests`: 지금 값으로 목록을 짓는 함수.
	//==============================================================================
	pub(super) fn note_reachable_prewarm<'x>(&mut self, light_set_list: &[&ToonLightSet], read_requests: &dyn Fn(&ToonRenderer) -> Option<ToonProgramRequests<'x>>) {
		let color_space = self.renderer.color_space;
		let toon_shader = read_toon_shader();
		let has_lightmap = std::iter::once(&self.light_set).chain(light_set_list.iter().copied()).any(|light_set| !light_set.get_light_environment().get_lightmaps().is_empty());
		let mut note_requests = |renderer: &ToonRenderer| {
			let Some(program_requests) = read_requests(renderer) else {
				return;
			};
			let is_ambient_occlusion = renderer.ambient_occlusion_input.is_some();
			for (request, is_lod_faded) in program_requests.request_list.iter().flat_map(|request| ToonRenderer::list_lod_faded(request.is_lod_faded).iter().map(move |is_lod_faded| (request, *is_lod_faded))) {
				let owner_key = (request.material.map_or(0, |material| material.get_id()), request.instance_layout.map_or(0, |instance_layout| instance_layout.get_id()), color_space);
				let program_slot = read_program_slot(request.is_morphed, is_lod_faded);
				let depth_variant = request.read_depth_variant();
				note_once(("ToonRenderer/set", owner_key, program_slot), |programs| {
					for request in ToonRenderer::create_program_set_requests(request.material, request.instance_layout, color_space, program_slot) {
						programs.add_request(&toon_shader, &request);
					}
				});
				if is_ambient_occlusion && read_material_sampler_count(request.material) + TOON_FULL_BUILTIN_SAMPLER_COUNT < TOON_MAXIMUM_SOLID_SAMPLERS {
					note_once(("ToonRenderer/ao", owner_key, program_slot), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_solid_request(request.material, request.instance_layout, true, color_space, None, program_slot)));
				}
				if depth_variant != 0 {
					note_once(("ToonRenderer/depth", owner_key, program_slot, depth_variant), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_depth_request(request.material, request.instance_layout, color_space, program_slot, depth_variant)));
				}
				if request.outline_feature_mask != 0 {
					note_once(("ToonRenderer/outline", owner_key, program_slot, request.outline_feature_mask), |programs| programs.add_request(&toon_shader, &ToonRenderer::create_outline_request(request.material, request.instance_layout, color_space, program_slot, request.outline_feature_mask)));
				}
				if let Some(feature_mask) = request.feature_mask {
					let feature_mask = feature_mask & !TOON_DRAW_FEATURE_LOD_FADE | read_program_slot(false, is_lod_faded);
					ToonRenderer::note_solid_variant(&toon_shader, owner_key, (request.material, request.instance_layout), is_ambient_occlusion, (feature_mask, request.light_feature_mask));
				}
			}
			for (request, is_lod_faded) in program_requests.mesh_request_list.iter().flat_map(|request| ToonRenderer::list_lod_faded(request.is_lod_faded).iter().map(move |is_lod_faded| (request, *is_lod_faded))) {
				let shader = request.mesh_material.get_shader();
				let material_base = request.mesh_material.get_material_base();
				let table = renderer.read_mesh_shader_table(&shader);
				let note_request = |request: &ShaderProgramRequest| note_once(("ToonRenderer/mesh request", ShaderProgramCache::read_program_key(&shader, request), color_space), |programs| programs.add_request(&shader, request));
				if request.pass == ShaderPass::ShadowCaster {
					note_request(&renderer.create_mesh_program_request(material_base, request.instance_layout, request.pass, request.is_morphed, is_lod_faded, request.is_alpha_tested, false, request.material_keyword_mask, request.scene_keyword_mask, request.indirect_mode));
					continue;
				}
				let occlusion_color_mask = if renderer.is_ambient_occlusion_colored() { table.ambient_occlusion_color } else { 0 };
				let share_mask = if renderer.is_reflection_share_written { table.reflection_share } else { 0 };
				renderer.note_mesh_body(&note_request, &shader, material_base, (request.instance_layout, request.is_morphed, is_lod_faded), request.pass, request.material_keyword_mask, request.scene_keyword_mask | occlusion_color_mask | share_mask, request.indirect_mode);
			}
			for request in &program_requests.fake_shadow_request_list {
				renderer.note_fake_shadow(&toon_shader, request);
			}
		};
		// 툰 몸과 셰이더를 든 재질은 품질이 가르는 것이 달라 따로 걸어 본다.
		for is_mesh in [false, true] {
			let scope = VariantScope { is_mesh, has_shadow_extinction: true, has_lightmap, is_reflection_shared: is_mesh, is_prewarm: true };
			self.visit_quality_states(light_set_list, scope, &mut note_requests);
		}
	}
}
