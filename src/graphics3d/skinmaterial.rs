//==============================================================================
//! 사람 피부 머티리얼. (원본 graphics3d/skinmaterial.js, 피부, 눈, 머리카락, 차폐, 유체, 얼굴 털, 언리얼 Subsurface Profile 과 Eye 와 Hair, 유니티 HDRP 의 Subsurface Scattering 과 Eye 와 Hair 셰이더 자리)
//! - LitMaterial 위에 선다. 바탕색, 노멀 맵, 러프니스, 가림, 스펙큘러, 오파시티 텍스처와 재질 상태(그리기 차례, 면 버리기, 그림자, 간접광, 안개)는 그대로 받고, 금속과 글로시니스와 빛남 텍스처는 읽지 않는다. (빛남 팩터는 더한다)
//! - 부위 하나가 재질 하나다. (set_shading) 부위마다 켠 셈만 셰이더에 들어간다. 부위를 정하면 면 버리기와 섞는 방식과 그림자 드리움과 안개 받음을 그 부위의 처음 값으로 놓는다.
//!   피부와 눈은 불투명하고 뒷면을 버린다. 머리카락과 얼굴 털은 바탕색 텍스처의 알파로 자르고(문턱 0.5) 양면이다. 차폐(눈꺼풀 그늘)는 어둡게 섞고 유체(눈물선, 침)는 반짝임만 더하며, 둘은 그림자를 드리우지 않고 안개를 받지 않는다.
//! - 두 길로 그린다. 값과 셈(skinshader.rs)은 두 길이 같다.
//!   메시 꼴: ToonRenderer 의 draw_mesh, DrawQueue3D 의 add_mesh 와 add_skinned_model. 셰이더 "vanilla/skinMesh" 로 그려 툰, Lit 재질과 한 장면에서 같은 빛(LightEnvironment 의 해, 채움 빛, 점광과 스포트라이트), 같은 그림자, 같은 환경맵과 프로브와 라이트맵과 안개를 받는다.
//!     환경맵이 없으면 하늘과 땅 반구를 비춘다. 표면 아래 흐림은 후처리가 한다. (PostProcessStack::set_subsurface_scattering, 그리기 줄에 맡긴 후처리에서 피부 부위만)
//!   스킨 모형: HumanSkinRenderer 가 방향광 셋과 절차 스튜디오 반사로 그려 판 넷에 나눠 낸다. SkinMaterial 은 이 재질의 값으로, 다른 머티리얼은 그 렌더러의 값으로 그린다.
//! - 텍스처를 주면 그 셈을 스스로 켠다. 주름은 텍스처 셋(마스크, 노멀, 색)을 모두 주고 set_wrinkle_maps 로 켠다.
//! - 머리카락은 섞는 패스에서 한 번 더 그린다. (문턱보다 옅은 가장자리, set_hair_fringe) DrawQueue3D::add_skinned_model 은 스스로 담고, add_mesh 로 그리면 get_fringe_material 의 재질로 한 번 더 담는다.
//! - 흔들림의 시각은 렌더러의 프레임 시각이다. (Renderer3D::set_frame_time, 엔진 안에서는 스스로 들어간다)
//! - 원본과 다른 것: 원본은 SkinMaterial 이 LitMaterial 을 상속한다. 러스트는 피부 값을 든 LitMaterial(Rc)을 쥐고 Deref 로 LitMaterial 의 함수를 그대로 부르게 한다. 모형에 입힐 때는 그 LitMaterial(get_lit_material)을 준다.
//!   SkinnedModel 의 드로어블이 Rc<LitMaterial> 을 들기 때문이고, 입힌 재질은 피부로 그려진다. 모형에서 꺼낸 재질은 try_from_lit_material 로 다시 SkinMaterial 로 쓴다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::gluniform::GlUniformF64;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::lightbakescene::LightBakeMaterial;
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions, MaterialDescription};
use crate::graphics3d::materialbase::{CullMode, MaterialBase, MeshMaterial};
use crate::graphics3d::shader::Shader;
use crate::graphics3d::skinshader::{is_skin_hair_shading, is_skin_overlay_shading, read_skin_shading_keyword, SKIN_FRINGE_KEYWORD, SKIN_SHADING_EYE, SKIN_SHADING_FLUID, SKIN_SHADING_SKIN, SKIN_TEXTURE_UNIT_DETAILHEIGHT, SKIN_TEXTURE_UNIT_LAYERCOLOR, SKIN_TEXTURE_UNIT_LAYERNORMAL, SKIN_TEXTURE_UNIT_MASKATLAS, SKIN_TEXTURE_UNIT_MICRO, WRINKLE_CHANNEL_COUNT};
use crate::graphics3d::toon::toonmaterial::ToonBlendMode;
use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 머리카락 컷아웃의 처음 문턱. (바탕색 텍스처의 알파, 문턱보다 옅은 가장자리는 섞는 패스가 그린다)
const HAIR_CUTOUT_CUTOFF: f64 = 0.5;

/// 부위의 추가 텍스처. (셰이더의 샘플러 이름, 스킨 모형 꼴의 텍스처 유닛, 켜는 재질 키워드)
const SKIN_TEXTURE_TABLE: [(&str, u32, &str); 5] = [("detailHeightTexture", SKIN_TEXTURE_UNIT_DETAILHEIGHT, "skinDetail"), ("microTexture", SKIN_TEXTURE_UNIT_MICRO, "skinMicro"), ("maskAtlasTexture", SKIN_TEXTURE_UNIT_MASKATLAS, "skinWrinkle"), ("layerNormalTexture", SKIN_TEXTURE_UNIT_LAYERNORMAL, "skinLayerNormal"), ("layerColorTexture", SKIN_TEXTURE_UNIT_LAYERCOLOR, "skinLayerColor")];
/// 위 표의 자리.
const DETAIL_HEIGHT_INDEX: usize = 0;
const MICRO_INDEX: usize = 1;
const MASK_ATLAS_INDEX: usize = 2;
const LAYER_NORMAL_INDEX: usize = 3;
const LAYER_COLOR_INDEX: usize = 4;

/// 메시 꼴 재질 블록의 값 수. (이보다 짧은 칸을 받으면 바탕 재질의 칸만 쓴다)
const SKIN_BLOCK_VALUE_COUNT: usize = 76;

//==============================================================================
/// 주름 채널 가중치로 타일 비트마스크 만들기. (가중치가 있는 타일만, 원본 finishWrinkleChannelWeights 의 셈)
//==============================================================================
pub(crate) fn build_wrinkle_tile_mask(weights: &[f32; WRINKLE_CHANNEL_COUNT * 3]) -> i32 {
	let mut tile_mask = 0;
	for (channel_index, channel_weights) in weights.chunks_exact(3).enumerate() {
		let weight_sum = channel_weights.iter().map(|weight| *weight as f64).sum::<f64>();
		if weight_sum > 0.002 {
			tile_mask |= 1 << (channel_index >> 2);
		}
	}
	tile_mask
}

//==============================================================================
/// 피부 값. (SkinMaterial 과 그 LitMaterial 이 같이 쥔다, 원본 SkinMaterial 의 멤버)
//==============================================================================
pub(crate) struct SkinValues {
	/// 부위. (SKIN_SHADING_*)
	shading_mode: Cell<i32>,
	/// 머리카락의 옅은 가장자리를 섞는 재질인지. (get_fringe_material 이 지은 것)
	is_fringe: bool,
	/// 옅은 가장자리를 섞는 패스를 그릴지.
	is_hair_fringe_used: Cell<bool>,
	/// 옅은 가장자리를 섞는 재질. (처음 쓸 때 짓는다)
	fringe_material: OnceCell<SkinMaterial>,
	/// 그 재질에 마지막으로 베낀 바뀜 차례 번호.
	fringe_version: Cell<Option<u32>>,
	/// 부위의 추가 텍스처. (SKIN_TEXTURE_TABLE 의 차례)
	skin_texture_list: Cell<[Option<GlTexture>; 5]>,
	detail_strength: Cell<f64>,
	detail_texel_size: Cell<f64>,
	cavity_strength: Cell<f64>,
	roughness_range: Cell<[f64; 2]>,
	specular_strength: Cell<f64>,
	sheen_strength: Cell<f64>,
	subsurface_amount: Cell<f64>,
	micro_tiling: Cell<f64>,
	micro_strength: Cell<f64>,
	is_wrinkle_used: Cell<bool>,
	wrinkle_channel_weights: RefCell<[f32; WRINKLE_CHANNEL_COUNT * 3]>,
	wrinkle_tile_mask: Cell<i32>,
	wrinkle_normal_strength: Cell<f64>,
	wrinkle_color_strength: Cell<f64>,
	eye_iris_radius: Cell<f64>,
	eye_pupil_radius: Cell<f64>,
	eye_iris_depth: Cell<f64>,
	eye_closure: Cell<f64>,
	hair_specular_shift: Cell<[f64; 2]>,
	hair_specular_power: Cell<[f64; 2]>,
	hair_specular_intensity: Cell<[f64; 3]>,
	hair_root_shade: Cell<f64>,
	hair_sway_amplitude: Cell<f64>,
	hair_sway_frequency: Cell<f64>,
}

impl SkinValues {
	//==============================================================================
	/// 생성. (원본 멤버의 처음 값)
	//==============================================================================
	fn new(is_fringe: bool) -> SkinValues {
		SkinValues {
			shading_mode: Cell::new(SKIN_SHADING_SKIN),
			is_fringe,
			is_hair_fringe_used: Cell::new(true),
			fringe_material: OnceCell::new(),
			fringe_version: Cell::new(None),
			skin_texture_list: Cell::new([None; 5]),
			detail_strength: Cell::new(6.0),
			detail_texel_size: Cell::new(1.0 / 4096.0),
			cavity_strength: Cell::new(6.0),
			roughness_range: Cell::new([0.32, 0.62]),
			specular_strength: Cell::new(1.0),
			sheen_strength: Cell::new(0.35),
			subsurface_amount: Cell::new(1.0),
			micro_tiling: Cell::new(0.0),
			micro_strength: Cell::new(0.0),
			is_wrinkle_used: Cell::new(false),
			wrinkle_channel_weights: RefCell::new([0.0; WRINKLE_CHANNEL_COUNT * 3]),
			wrinkle_tile_mask: Cell::new(0),
			wrinkle_normal_strength: Cell::new(1.0),
			wrinkle_color_strength: Cell::new(1.0),
			eye_iris_radius: Cell::new(0.133),
			eye_pupil_radius: Cell::new(0.04),
			eye_iris_depth: Cell::new(0.05),
			eye_closure: Cell::new(0.0),
			hair_specular_shift: Cell::new([-0.12, 0.14]),
			hair_specular_power: Cell::new([180.0, 28.0]),
			hair_specular_intensity: Cell::new([0.35, 0.5, 0.25]),
			hair_root_shade: Cell::new(0.45),
			hair_sway_amplitude: Cell::new(0.0),
			hair_sway_frequency: Cell::new(1.5),
		}
	}

	//==============================================================================
	/// 같은 값의 사본. (LitMaterial::create_instance 가 부른다, 옅은 가장자리 재질은 사본이 스스로 짓는다)
	//==============================================================================
	pub(crate) fn create_copy(&self) -> SkinValues {
		let skin_values = SkinValues::new(self.is_fringe);
		skin_values.copy_from(self);
		skin_values
	}

	//==============================================================================
	/// 다른 피부 값 베끼기. (원본 copySkinValuesFrom)
	//==============================================================================
	fn copy_from(&self, source: &SkinValues) {
		self.shading_mode.set(source.shading_mode.get());
		self.is_hair_fringe_used.set(source.is_hair_fringe_used.get());
		self.skin_texture_list.set(source.skin_texture_list.get());
		self.detail_strength.set(source.detail_strength.get());
		self.detail_texel_size.set(source.detail_texel_size.get());
		self.cavity_strength.set(source.cavity_strength.get());
		self.roughness_range.set(source.roughness_range.get());
		self.specular_strength.set(source.specular_strength.get());
		self.sheen_strength.set(source.sheen_strength.get());
		self.subsurface_amount.set(source.subsurface_amount.get());
		self.micro_tiling.set(source.micro_tiling.get());
		self.micro_strength.set(source.micro_strength.get());
		self.is_wrinkle_used.set(source.is_wrinkle_used.get());
		*self.wrinkle_channel_weights.borrow_mut() = *source.wrinkle_channel_weights.borrow();
		self.wrinkle_tile_mask.set(source.wrinkle_tile_mask.get());
		self.wrinkle_normal_strength.set(source.wrinkle_normal_strength.get());
		self.wrinkle_color_strength.set(source.wrinkle_color_strength.get());
		self.eye_iris_radius.set(source.eye_iris_radius.get());
		self.eye_pupil_radius.set(source.eye_pupil_radius.get());
		self.eye_iris_depth.set(source.eye_iris_depth.get());
		self.eye_closure.set(source.eye_closure.get());
		self.hair_specular_shift.set(source.hair_specular_shift.get());
		self.hair_specular_power.set(source.hair_specular_power.get());
		self.hair_specular_intensity.set(source.hair_specular_intensity.get());
		self.hair_root_shade.set(source.hair_root_shade.get());
		self.hair_sway_amplitude.set(source.hair_sway_amplitude.get());
		self.hair_sway_frequency.set(source.hair_sway_frequency.get());
	}

	//==============================================================================
	/// 부위 반환.
	//==============================================================================
	pub(crate) fn get_shading(&self) -> i32 {
		self.shading_mode.get()
	}

	//==============================================================================
	/// 부위의 추가 텍스처 넣기. (LitMaterial::set_texture 가 부른다, 피부 셰이더의 이름이면 그 셈의 키워드도 켠다)
	//==============================================================================
	pub(crate) fn set_texture(&self, lit_material: &LitMaterial, uniform_name: &str, texture: Option<GlTexture>) {
		let Some(texture_index) = SKIN_TEXTURE_TABLE.iter().position(|(listed_name, _, _)| *listed_name == uniform_name) else {
			return;
		};
		let mut skin_texture_list = self.skin_texture_list.get();
		skin_texture_list[texture_index] = texture;
		self.skin_texture_list.set(skin_texture_list);
		self.refresh_texture_keywords(lit_material);
	}

	//==============================================================================
	/// 추가 텍스처의 재질 키워드 맞추기. (원본 refreshTextureKeywords, 부위가 읽고 텍스처가 있는 것만 켠다)
	//==============================================================================
	fn refresh_texture_keywords(&self, lit_material: &LitMaterial) {
		let skin_texture_list = self.skin_texture_list.get();
		let has_texture = |texture_index: usize| skin_texture_list[texture_index].is_some();
		let shading_mode = self.shading_mode.get();
		let is_skin = shading_mode == SKIN_SHADING_SKIN;
		let is_eye = shading_mode == SKIN_SHADING_EYE;
		let is_wrinkled = is_skin && self.is_wrinkle_used.get() && has_texture(MASK_ATLAS_INDEX) && has_texture(LAYER_NORMAL_INDEX) && has_texture(LAYER_COLOR_INDEX);
		let state_list = [
			is_skin && has_texture(DETAIL_HEIGHT_INDEX),
			is_skin && has_texture(MICRO_INDEX),
			is_wrinkled,
			is_wrinkled || ((is_eye || is_skin_hair_shading(shading_mode)) && has_texture(LAYER_NORMAL_INDEX)),
			is_wrinkled || (is_eye && has_texture(LAYER_COLOR_INDEX)),
		];
		let material_base = lit_material.get_material_base();
		for ((_, _, keyword), is_enabled) in SKIN_TEXTURE_TABLE.iter().zip(state_list) {
			if is_enabled {
				material_base.enable_keyword(keyword);
			}
			else {
				material_base.disable_keyword(keyword);
			}
		}
	}

	//==============================================================================
	/// 주지 않은 추가 텍스처의 유닛에 1x1 텍스처 묶기. (원본 apply 의 덮어쓴 몫, 앞의 재질이 묶은 것을 읽지 않게, LitMaterial::apply_with_program 의 끝에서)
	//==============================================================================
	pub(crate) fn bind_missing_textures(&self, gl: &GlContext, shader_program: &ShaderProgram, lit_material: &LitMaterial) {
		for ((uniform_name, texture_unit, _), texture) in SKIN_TEXTURE_TABLE.iter().zip(self.skin_texture_list.get()) {
			if texture.is_some() {
				continue;
			}
			let Some(uniform_location) = shader_program.get_uniform_location(gl, uniform_name) else {
				continue;
			};
			let fallback_texture = lit_material.read_fallback_texture(gl, *uniform_name == "microTexture" || *uniform_name == "layerNormalTexture");
			unsafe {
				gl.uniform_1_i32(Some(&uniform_location), *texture_unit as i32);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + *texture_unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, fallback_texture);
			}
		}
	}

	//==============================================================================
	/// 스킨 모형 꼴의 피부 유니폼 올리기. (원본 uploadSkinUniforms, HumanSkinRenderer 가 프로그램이나 재질이 바뀔 때 부른다, 빛과 흔들림의 시각은 그 렌더러가 넣는다)
	//==============================================================================
	pub(crate) fn upload_skin_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, lit_material: &LitMaterial) {
		let read_location = |name: &str| shader_program.get_uniform_location(gl, name);
		let roughness_range = self.roughness_range.get();
		let hair_specular_shift = self.hair_specular_shift.get();
		let hair_specular_power = self.hair_specular_power.get();
		let hair_specular_intensity = self.hair_specular_intensity.get();
		let float_value_list = [
			("normalStrength", lit_material.get_normal_scale()),
			("detailStrength", self.detail_strength.get()),
			("detailTexelSize", self.detail_texel_size.get()),
			("cavityStrength", self.cavity_strength.get()),
			("specularStrength", self.specular_strength.get()),
			("sheenStrength", self.sheen_strength.get()),
			("subsurfaceAmount", self.subsurface_amount.get()),
			("microTiling", self.micro_tiling.get()),
			("microStrength", self.micro_strength.get()),
			("wrinkleNormalStrength", self.wrinkle_normal_strength.get()),
			("wrinkleColorStrength", self.wrinkle_color_strength.get()),
			("eyeIrisRadius", self.eye_iris_radius.get()),
			("eyePupilRadius", self.eye_pupil_radius.get()),
			("eyeIrisDepth", self.eye_iris_depth.get()),
			("eyeClosure", self.eye_closure.get()),
			("hairRootShade", self.hair_root_shade.get()),
		];
		unsafe {
			for (name, value) in float_value_list {
				gl.uniform_1_f64(read_location(name).as_ref(), value);
			}
			gl.uniform_2_f64(read_location("roughnessRange").as_ref(), roughness_range[0], roughness_range[1]);
			gl.uniform_1_i32(read_location("useWrinkleMaps").as_ref(), i32::from(self.is_wrinkle_used.get()));
			if let Some(uniform_location) = read_location("wrinkleChannelWeights[0]") {
				gl.uniform_3_f32_slice(Some(&uniform_location), &*self.wrinkle_channel_weights.borrow());
			}
			gl.uniform_1_i32(read_location("wrinkleTileMask").as_ref(), self.wrinkle_tile_mask.get());
			gl.uniform_3_f64(read_location("hairSpecularShift").as_ref(), hair_specular_shift[0], hair_specular_shift[1], 0.0);
			gl.uniform_3_f64(read_location("hairSpecularPower").as_ref(), hair_specular_power[0], hair_specular_power[1], 0.0);
			gl.uniform_3_f64(read_location("hairSpecularIntensity").as_ref(), hair_specular_intensity[0], hair_specular_intensity[1], hair_specular_intensity[2]);
		}
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱. (원본 readMeshAlphaCutoff, 머리카락은 정하지 않으면 0.5, 섞는 패스 전용이면 0, lit_alpha_cutoff 는 바탕 재질의 문턱)
	//==============================================================================
	pub(crate) fn read_mesh_alpha_cutoff(&self, lit_alpha_cutoff: f64) -> f64 {
		if self.is_fringe || is_skin_overlay_shading(self.shading_mode.get()) {
			return 0.0;
		}
		if lit_alpha_cutoff == 0.0 && is_skin_hair_shading(self.shading_mode.get()) { HAIR_CUTOUT_CUTOFF } else { lit_alpha_cutoff }
	}

	//==============================================================================
	/// 메시 꼴 그리기가 바탕색 텍스처의 알파를 늘 읽는 부위인지. (원본 isMeshAlphaIgnored, 머리카락과 섞는 패스 전용 부위)
	//==============================================================================
	pub(crate) fn is_mesh_alpha_read(&self) -> bool {
		is_skin_hair_shading(self.shading_mode.get()) || is_skin_overlay_shading(self.shading_mode.get())
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (원본 readMeshTextureList, 바탕 재질의 것 가운데 피부 셰이더가 읽는 것과 부위의 추가 텍스처)
	//==============================================================================
	pub(crate) fn read_mesh_texture_list(&self, lit_material: &LitMaterial, lit_texture_list: Vec<(Cow<'static, str>, Option<GlTexture>)>) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		let mut texture_list: Vec<(Cow<'static, str>, Option<GlTexture>)> = Vec::with_capacity(lit_texture_list.len());
		for (uniform_name, texture) in lit_texture_list {
			// 부위의 추가 텍스처는 켠 키워드의 것만 아래에서 넣고, 피부가 읽지 않는 것은 뺀다. 나머지는 이름이 같거나 재질 조각이 선언한 텍스처다.
			if SKIN_TEXTURE_TABLE.iter().any(|(listed_name, _, _)| *listed_name == uniform_name) || uniform_name == "glossinessTexture" || uniform_name == "emissiveTexture" {
				continue;
			}
			texture_list.push((if uniform_name == "opacityTexture" { Cow::Borrowed("opacityAlphaTexture") } else { uniform_name }, texture));
		}
		let material_base = lit_material.get_material_base();
		for ((uniform_name, _, keyword), texture) in SKIN_TEXTURE_TABLE.iter().zip(self.skin_texture_list.get()) {
			if material_base.is_keyword_enabled(keyword) {
				texture_list.push((Cow::Borrowed(uniform_name), texture));
			}
		}
		texture_list
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 피부 칸 쓰기. (원본 writeMeshMaterialBlock, meshshaders.rs 의 피부 재질 블록, 앞의 열한 줄은 LitMaterial 과 같고 뒤의 여덟 줄이 피부 값이다)
	//==============================================================================
	pub(crate) fn write_mesh_material_block(&self, lit_material: &LitMaterial, values: &mut [f32]) {
		if values.len() < SKIN_BLOCK_VALUE_COUNT {
			return;
		}
		let roughness_range = self.roughness_range.get();
		let hair_specular_shift = self.hair_specular_shift.get();
		let hair_specular_power = self.hair_specular_power.get();
		let hair_specular_intensity = self.hair_specular_intensity.get();
		let skin_value_list = [
			self.detail_strength.get(),
			self.detail_texel_size.get(),
			self.cavity_strength.get(),
			self.subsurface_amount.get() * lit_material.get_subsurface_factor(),
			roughness_range[0],
			roughness_range[1],
			self.specular_strength.get(),
			self.sheen_strength.get(),
			self.micro_tiling.get(),
			self.micro_strength.get(),
			self.wrinkle_normal_strength.get(),
			self.wrinkle_color_strength.get(),
			self.eye_iris_radius.get(),
			self.eye_pupil_radius.get(),
			self.eye_iris_depth.get(),
			self.eye_closure.get(),
			hair_specular_shift[0],
			hair_specular_shift[1],
			hair_specular_power[0],
			hair_specular_power[1],
			hair_specular_intensity[0],
			hair_specular_intensity[1],
			hair_specular_intensity[2],
			self.hair_root_shade.get(),
			self.hair_sway_amplitude.get(),
			self.hair_sway_frequency.get(),
			f64::from(self.wrinkle_tile_mask.get()),
			0.0,
			0.0,
			0.0,
			0.0,
			0.0,
		];
		for (value, skin_value) in values[SKIN_BLOCK_VALUE_COUNT - skin_value_list.len()..SKIN_BLOCK_VALUE_COUNT].iter_mut().zip(skin_value_list) {
			*value = skin_value as f32;
		}
	}

	//==============================================================================
	/// 재질 블록에 담지 못하는 유니폼 올리기. (원본 uploadMeshUniforms, 주름 채널 가중치 64 개)
	//==============================================================================
	pub(crate) fn upload_mesh_uniforms(&self, lit_material: &LitMaterial, gl: &GlContext, shader_program: &ShaderProgram) {
		if self.wrinkle_tile_mask.get() != 0 && lit_material.get_material_base().is_keyword_enabled(SKIN_TEXTURE_TABLE[MASK_ATLAS_INDEX].2) {
			unsafe {
				gl.uniform_3_f32_slice(shader_program.get_uniform_location(gl, "wrinkleChannelWeights[0]").as_ref(), &*self.wrinkle_channel_weights.borrow());
			}
		}
	}

	//==============================================================================
	/// 표면 아래 흐림을 받는지. (원본 isSubsurfaceScattered, 피부 부위이고 흐림의 몫이 0 보다 큰 것)
	//==============================================================================
	pub(crate) fn is_subsurface_scattered(&self, lit_material: &LitMaterial) -> bool {
		self.shading_mode.get() == SKIN_SHADING_SKIN && self.subsurface_amount.get() * lit_material.get_subsurface_factor() > 0.0
	}

	//==============================================================================
	/// 머리카락의 옅은 가장자리를 섞는 재질. (원본 getFringeMaterial, 부를 때 바뀐 값을 베낀다)
	//==============================================================================
	pub(crate) fn read_fringe_material<'values>(&'values self, lit_material: &LitMaterial) -> Option<&'values SkinMaterial> {
		if self.is_fringe || !self.is_hair_fringe_used.get() || !is_skin_hair_shading(self.shading_mode.get()) {
			return None;
		}
		let fringe_material = self.fringe_material.get_or_init(|| SkinMaterial::create(lit_material.create_instance(), SkinValues::new(true)));
		let version = lit_material.get_material_base().get_version();
		if self.fringe_version.get() != Some(version) {
			self.fringe_version.set(Some(version));
			fringe_material.lit_material.copy_lit_material_from(lit_material);
			fringe_material.values.copy_from(self);
			let material_base = fringe_material.lit_material.get_material_base();
			material_base.enable_keyword(SKIN_FRINGE_KEYWORD);
			material_base.set_blend_mode(Some(ToonBlendMode::Alpha));
			material_base.set_alpha_cutoff(0.0);
			material_base.set_render_queue(-1);
			material_base.set_casts_shadow(false);
			material_base.mark_changed();
		}
		Some(fringe_material)
	}
}

//==============================================================================
/// 값으로 짓는 피부 머티리얼의 재질 값. (원본 생성자의 options)
/// - 피부 셰이더가 읽지 않는 금속과 빛남 텍스처의 칸은 없다.
///
/// # 예제
/// 눈의 값
/// ```rust
/// use vanilla::{SkinMaterialOptions, SKIN_SHADING_EYE};
///
/// let options = SkinMaterialOptions { name: String::from("eye"), shading: SKIN_SHADING_EYE, ..SkinMaterialOptions::default() };
/// assert_eq!(options.specular_strength, 1.0);
/// assert!(options.cull_mode.is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct SkinMaterialOptions {
	/// 이름. (알림 글에 쓴다)
	pub name: String,
	/// 부위. (SKIN_SHADING_*, 기본 SKIN_SHADING_SKIN)
	pub shading: i32,
	/// 바탕색. (선형 rgb, 기본 흰색, 차폐와 유체는 빨강이 짙기다)
	pub base_color_factor: [f64; 3],
	/// 불투명도. (0 ~ 1, 기본 1)
	pub opacity: f64,
	/// 러프니스 배율. (roughness_range 에 곱한다, 기본 1)
	pub roughness_factor: f64,
	/// 빛남. (선형 rgb, 기본 검정)
	pub emissive_factor: [f64; 3],
	/// 노멀 맵의 xy 배. (기본 1)
	pub normal_scale: f64,
	/// 그림자 꿰뚫음 계수. (1 / 월드 거리, 기본 0 이면 끔, LitMaterial::set_shadow_extinction)
	pub shadow_extinction: f64,
	/// 바탕색 텍스처. (머리카락과 얼굴 털과 차폐와 유체는 알파가 덮는 몫이다, 눈은 공막)
	pub base_color_texture: Option<GlTexture>,
	/// 노멀 맵. (눈은 공막 정맥)
	pub normal_texture: Option<GlTexture>,
	/// 메탈릭 러프니스 텍스처. (G 거칠기만 읽는다)
	pub metallic_roughness_texture: Option<GlTexture>,
	/// 가림 텍스처. (R)
	pub occlusion_texture: Option<GlTexture>,
	/// 스펙큘러 텍스처. (R, 매끈한 정도)
	pub specular_texture: Option<GlTexture>,
	/// 오파시티 맵. (A, 주면 알파 컷아웃을 켠다)
	pub opacity_texture: Option<GlTexture>,
	/// 높이 디테일 텍스처. (모공의 높이 R, 밝을수록 높다)
	pub detail_texture: Option<GlTexture>,
	/// 높이 미분 디테일 배율. (기본 6)
	pub detail_strength: f64,
	/// 높이 맵 한 텍셀의 UV 크기. (기본 1 / 4096)
	pub detail_texel_size: f64,
	/// 캐비티 배율. (기본 6)
	pub cavity_strength: f64,
	/// 러프니스 범위. ([스펙큘러 텍스처 1 인 곳, 0 인 곳], 기본 [0.32, 0.62])
	pub roughness_range: [f64; 2],
	/// 피부 F0 배율. (기본 1)
	pub specular_strength: f64,
	/// 잔털 산란 세기. (기본 0.35)
	pub sheen_strength: f64,
	/// 표면 아래 흐림의 몫. (0 ~ 1, 기본 1)
	pub subsurface_amount: f64,
	/// 마이크로 텍스처. (rgb 노멀, a 캐비티)
	pub micro_texture: Option<GlTexture>,
	/// 마이크로 텍스처의 되풀이 횟수. (기본 0)
	pub micro_tiling: f64,
	/// 마이크로 노멀과 캐비티 세기. (기본 0)
	pub micro_strength: f64,
	/// 홍채 색. (눈)
	pub iris_color_texture: Option<GlTexture>,
	/// 홍채 노멀. (눈)
	pub iris_normal_texture: Option<GlTexture>,
	/// 머리카락 카드 탄젠트 텍스처. (rgb 가닥 방향, a 가닥 좌표)
	pub hair_tangent_texture: Option<GlTexture>,
	/// 흔들림 진폭. (모형 공간의 길이, 기본 0)
	pub hair_sway_amplitude: f64,
	/// 흔들림 주파수. (기본 1.5)
	pub hair_sway_frequency: f64,
	/// 면 버리기. (기본 None 이면 부위의 처음 값, 머리카락과 얼굴 털과 차폐와 유체는 Off, 나머지는 Back)
	pub cull_mode: Option<CullMode>,
	/// 유니폼 조각. (유니폼, 상수, 함수)
	pub uniform_chunk: String,
	/// 표면 조각. (void applySurface(inout Surface surface) 를 정의한다)
	pub surface_chunk: String,
	/// 빛 조각. (void applyLight(Surface surface, inout Lighting lighting) 를 정의한다)
	pub light_chunk: String,
	/// 정점 조각. (void applyVertex(inout ToonVertex vertex) 를 정의한다)
	pub vertex_chunk: String,
}

impl Default for SkinMaterialOptions {
	//==============================================================================
	/// 기본값. (흰 피부, 텍스처 없음, 원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		SkinMaterialOptions {
			name: String::new(),
			shading: SKIN_SHADING_SKIN,
			base_color_factor: [1.0; 3],
			opacity: 1.0,
			roughness_factor: 1.0,
			emissive_factor: [0.0; 3],
			normal_scale: 1.0,
			shadow_extinction: 0.0,
			base_color_texture: None,
			normal_texture: None,
			metallic_roughness_texture: None,
			occlusion_texture: None,
			specular_texture: None,
			opacity_texture: None,
			detail_texture: None,
			detail_strength: 6.0,
			detail_texel_size: 1.0 / 4096.0,
			cavity_strength: 6.0,
			roughness_range: [0.32, 0.62],
			specular_strength: 1.0,
			sheen_strength: 0.35,
			subsurface_amount: 1.0,
			micro_texture: None,
			micro_tiling: 0.0,
			micro_strength: 0.0,
			iris_color_texture: None,
			iris_normal_texture: None,
			hair_tangent_texture: None,
			hair_sway_amplitude: 0.0,
			hair_sway_frequency: 1.5,
			cull_mode: None,
			uniform_chunk: String::new(),
			surface_chunk: String::new(),
			light_chunk: String::new(),
			vertex_chunk: String::new(),
		}
	}
}

//==============================================================================
/// 사람 피부 머티리얼. (머리말 참고)
/// - 손잡이다. 베끼면(clone) 같은 재질을 가리키고, 값을 따로 바꿀 사본은 create_instance 로 만든다.
///
/// # 예제
/// 피부 공과 툰 상자를 같은 해와 그림자 아래 그리기
/// ```rust,no_run
/// use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, DrawQueue3D, GlContext, Matrix4, MeshBuilder, ShadowMap, SkinMaterial, SkinMaterialOptions, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_face(gl: &GlContext, renderer: &mut ToonRenderer, shadow_map: &mut ShadowMap, camera: &Camera3D) {
/// 	let mut sphere_builder = MeshBuilder::new();
/// 	sphere_builder.add_part(&create_sphere_geometry(0.5, 48, 32, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.5, 0.0), "#ffffff", ToonPartOptions::default());
/// 	let sphere = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("mesh");
/// 	let mut floor_builder = MeshBuilder::new();
/// 	floor_builder.add_part(&create_box_geometry(4.0, 0.1, 4.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#90a0b0", ToonPartOptions::default());
/// 	let floor = renderer.create_mesh(gl, &floor_builder.read_arrays()).expect("mesh");
/// 	let skin_material = SkinMaterial::new(SkinMaterialOptions { name: String::from("face"), base_color_factor: [0.72, 0.46, 0.36], roughness_range: [0.35, 0.6], ..SkinMaterialOptions::default() });
/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 3.0, 0.1, 20.0);
/// 	renderer.set_sun_direction([-0.4, -1.0, -0.3]);
/// 	renderer.set_shadow(Some(shadow_map), 0.8);
/// 	let mut queue = DrawQueue3D::new();
/// 	queue.add_mesh(&floor, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	queue.add_mesh(&sphere, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&skin_material), ..ToonDrawOptions::default() });
/// 	queue.draw_shadows(gl, renderer, shadow_map);
/// 	queue.draw(gl, renderer, camera);
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct SkinMaterial {
	/// 바탕 재질. (피부 값을 같이 든다)
	lit_material: Rc<LitMaterial>,
	/// 피부 값. (바탕 재질이 든 것과 같은 것)
	values: Rc<SkinValues>,
}

impl SkinMaterial {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `options`: 재질 값. (주지 않은 칸은 SkinMaterialOptions::default())
	///
	/// # 돌려줌
	/// 새 머티리얼. (텍스처는 넣은 쪽 것이라 destroy 가 지우지 않는다)
	//==============================================================================
	pub fn new(options: SkinMaterialOptions) -> SkinMaterial {
		let lit_material = LitMaterial::new_with_options(LitMaterialOptions {
			name: options.name,
			base_color_factor: options.base_color_factor,
			opacity: options.opacity,
			roughness_factor: options.roughness_factor,
			emissive_factor: options.emissive_factor,
			normal_scale: options.normal_scale,
			shadow_extinction: options.shadow_extinction,
			base_color_texture: options.base_color_texture,
			normal_texture: options.normal_texture,
			metallic_roughness_texture: options.metallic_roughness_texture,
			occlusion_texture: options.occlusion_texture,
			uniform_chunk: options.uniform_chunk,
			surface_chunk: options.surface_chunk,
			light_chunk: options.light_chunk,
			vertex_chunk: options.vertex_chunk,
			..LitMaterialOptions::default()
		});
		let material = SkinMaterial::create(lit_material, SkinValues::new(false));
		material.set_shading(options.shading);
		if let Some(cull_mode) = options.cull_mode {
			material.get_material_base().set_cull_mode(cull_mode);
		}
		if options.specular_texture.is_some() {
			material.set_specular_texture(options.specular_texture);
		}
		if options.opacity_texture.is_some() {
			material.set_opacity_texture(options.opacity_texture);
		}
		if options.detail_texture.is_some() {
			material.set_detail_texture(options.detail_texture);
		}
		material.set_detail(options.detail_strength, options.detail_texel_size, options.cavity_strength);
		material.set_roughness_range(options.roughness_range[0], options.roughness_range[1]);
		material.set_specular_strength(options.specular_strength);
		material.set_sheen_strength(options.sheen_strength);
		material.set_subsurface_amount(options.subsurface_amount);
		if options.micro_texture.is_some() {
			material.set_micro_texture(options.micro_texture);
		}
		material.set_micro_detail(options.micro_tiling, options.micro_strength);
		if options.iris_color_texture.is_some() || options.iris_normal_texture.is_some() {
			material.set_iris_textures(options.iris_color_texture, options.iris_normal_texture);
		}
		if options.hair_tangent_texture.is_some() {
			material.set_hair_tangent_texture(options.hair_tangent_texture);
		}
		material.set_hair_sway(options.hair_sway_amplitude, options.hair_sway_frequency);
		material
	}

	//==============================================================================
	/// 바탕 재질과 피부 값을 묶어 짓기.
	//==============================================================================
	fn create(lit_material: LitMaterial, skin_values: SkinValues) -> SkinMaterial {
		let values = Rc::new(skin_values);
		SkinMaterial { lit_material: Rc::new(lit_material.attach_skin_values(Rc::clone(&values))), values }
	}

	//==============================================================================
	/// 중립 머티리얼 서술로부터 생성. (이미지 바이트 → GL 텍스처, LitMaterial::create_from_description 과 같은 서술)
	/// - 바탕색 이미지는 값 그대로 올린 sRGB(is_color_data 거짓)를 기본으로 본다. 셰이더가 푼다. (HumanSkinRenderer 가 읽는 꼴과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	/// - `shader_program`: 참조할 셰이더 프로그램. (None 이면 렌더러 없이 짓는다)
	/// - `description`: 중립 머티리얼 서술. (LitMaterial::create_default_description 꼴)
	///
	/// # 돌려줌
	/// 텍스처까지 올린 머티리얼. 이미지를 못 풀거나 텍스처를 못 만들면 Err(오류 글).
	///
	/// # 예제
	/// 그림 파일로 피부 머티리얼 짓기
	/// ```rust,no_run
	/// use vanilla::{ImageDescriptionOptions, LitMaterial, SkinMaterial};
	///
	/// fn create_face(gl: &vanilla::GlContext, bytes: Vec<u8>) -> Result<SkinMaterial, String> {
	/// 	let mut description = LitMaterial::create_default_description();
	/// 	description.base_color_image = Some(LitMaterial::create_image_description(bytes, None, Some(ImageDescriptionOptions::default())));
	/// 	let material = SkinMaterial::create_from_description(gl, None, &description)?;
	/// 	material.set_roughness_range(0.4, 0.7);
	/// 	Ok(material)
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_description(gl: &GlContext, shader_program: Option<Rc<ShaderProgram>>, description: &MaterialDescription) -> Result<SkinMaterial, String> {
		let lit_material = LitMaterial::create_from_description_with_reference(gl, shader_program, description)?;
		lit_material.mark_encoded_color_textures(description.base_color_image.as_ref().is_some_and(|image_description| !image_description.is_color_data), false);
		Ok(SkinMaterial::create(lit_material, SkinValues::new(false)))
	}

	//==============================================================================
	/// Lit 머티리얼로부터 생성. (모형 파일이 지은 재질의 값과 텍스처를 빌려 피부로 그린다)
	/// - 텍스처는 원본 것을 빌린다. 원본을 지우기 전에 다 쓴다. (LitMaterial::create_instance 와 같다)
	///
	/// # 인자
	/// - `lit_material`: 값을 가져올 머티리얼. (SkinnedModel::get_material 의 것)
	/// - `shading`: 부위. (SKIN_SHADING_*)
	///
	/// # 돌려줌
	/// 피부 머티리얼. (팩터, 텍스처, 재질 상태는 원본의 사본, 부위가 정하는 상태는 그 부위의 처음 값, SKIN_SHADING_SKIN 이면 원본의 상태 그대로)
	///
	/// # 예제
	/// 모형 파일의 재질을 피부로 바꿔 그리기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Camera3D, DrawQueue3D, GlContext, Matrix4, SkinMaterial, SkinnedModel, ToonDrawOptions, ToonRenderer, SKIN_SHADING_SKIN};
	///
	/// fn draw_skin_model(gl: &GlContext, renderer: &mut ToonRenderer, skinned_model: &mut SkinnedModel, camera: &Camera3D) -> Result<(), String> {
	/// 	let skin_material = SkinMaterial::create_from_lit_material(&*skinned_model.get_shared_material(0)?, SKIN_SHADING_SKIN);
	/// 	skinned_model.set_material(0, Rc::clone(skin_material.get_lit_material()))?;
	/// 	skinned_model.update(0.0);
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.add_skinned_model(skinned_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]);
	/// 	queue.draw(gl, renderer, camera);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_lit_material(lit_material: &LitMaterial, shading: i32) -> SkinMaterial {
		let material = SkinMaterial::create(lit_material.create_instance(), SkinValues::new(false));
		for (uniform_name, texture_unit, texture) in lit_material.get_texture_bindings() {
			if SKIN_TEXTURE_TABLE.iter().any(|(listed_name, _, _)| *listed_name == uniform_name) {
				// HumanSkinRenderer 의 머티리얼에 set_texture 로 넣은 부위의 추가 텍스처.
				material.set_texture(&uniform_name, texture_unit, texture);
			}
		}
		if shading != SKIN_SHADING_SKIN {
			material.set_shading(shading);
		}
		material
	}

	//==============================================================================
	/// 모형에서 꺼낸 재질을 피부 머티리얼로 받기. (원본 instanceof SkinMaterial 자리, 같은 재질을 가리킨다)
	///
	/// # 인자
	/// - `lit_material`: 재질. (SkinnedModel::get_material 이나 get_shared_material 의 것)
	///
	/// # 돌려줌
	/// 같은 재질을 가리키는 피부 머티리얼. (피부 머티리얼이 아니면 None)
	///
	/// # 예제
	/// 모형에 입힌 피부 머티리얼의 사본을 꺼내 값 바꾸기
	/// ```rust,no_run
	/// use vanilla::{SkinMaterial, SkinnedModel};
	///
	/// fn soften_skin(skinned_model: &mut SkinnedModel) -> Result<(), String> {
	/// 	if let Some(skin_material) = SkinMaterial::try_from_lit_material(&skinned_model.get_material(0)?) {
	/// 		skin_material.set_roughness_range(0.5, 0.8);
	/// 	}
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn try_from_lit_material(lit_material: &Rc<LitMaterial>) -> Option<SkinMaterial> {
		lit_material.get_skin_values().map(|skin_values| SkinMaterial { lit_material: Rc::clone(lit_material), values: Rc::clone(skin_values) })
	}

	//==============================================================================
	/// 바탕 재질 반환. (SkinnedModel::set_material 이나 HumanSkinRenderer::set_material_shading 에 주면 피부로 그린다)
	///
	/// # 돌려줌
	/// 바탕 재질. (이 머티리얼과 같은 재질)
	//==============================================================================
	pub fn get_lit_material(&self) -> &Rc<LitMaterial> {
		&self.lit_material
	}

	//==============================================================================
	/// 피부 값 반환. (HumanSkinRenderer 가 스킨 모형 꼴의 유니폼을 올릴 때 읽는다)
	//==============================================================================
	pub(crate) fn get_values(&self) -> &Rc<SkinValues> {
		&self.values
	}

	//==============================================================================
	/// 바뀜 차례 번호 올리기.
	//==============================================================================
	fn mark_changed(&self) {
		self.lit_material.get_material_base().mark_changed();
	}

	//==============================================================================
	/// 머티리얼 사본 만들기. (값만 갈라지고 텍스처는 원본 것을 빌려 쓴다, LitMaterial::create_instance)
	///
	/// # 돌려줌
	/// 같은 텍스처를 쓰고 값은 따로 바꿀 수 있는 사본.
	///
	/// # 예제
	/// 사본에만 더 매끈한 살갗 주기
	/// ```rust
	/// use vanilla::{SkinMaterial, SkinMaterialOptions};
	///
	/// let material = SkinMaterial::new(SkinMaterialOptions::default());
	/// let wet_material = material.create_instance();
	/// wet_material.set_roughness_range(0.2, 0.3);
	/// assert_eq!(material.get_roughness_range(), [0.32, 0.62]);
	/// assert_ne!(material.get_material_base().get_id(), wet_material.get_material_base().get_id());
	/// ```
	//==============================================================================
	pub fn create_instance(&self) -> SkinMaterial {
		SkinMaterial::create(self.lit_material.create_instance(), self.values.create_copy())
	}

	//==============================================================================
	/// 부위 설정. (그 부위의 셈만 셰이더에 넣는다, 면 버리기와 섞는 방식과 그림자 드리움과 안개 받음도 그 부위의 처음 값으로 놓는다, 머리말)
	///
	/// # 인자
	/// - `shading`: 부위. (SKIN_SHADING_SKIN, SKIN_SHADING_EYE, SKIN_SHADING_HAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_FLUID, SKIN_SHADING_FACIALHAIR, 모르는 값이면 SKIN)
	///
	/// # 예제
	/// 머리카락은 양면이고 피부는 뒷면을 버린다
	/// ```rust
	/// use vanilla::{CullMode, SkinMaterial, SkinMaterialOptions, SKIN_SHADING_HAIR, SKIN_SHADING_SKIN};
	///
	/// let material = SkinMaterial::new(SkinMaterialOptions::default());
	/// material.set_shading(SKIN_SHADING_HAIR);
	/// assert_eq!(material.get_material_base().get_cull_mode(), CullMode::Off);
	/// assert!(material.get_fringe_material().is_some());
	/// material.set_shading(SKIN_SHADING_SKIN);
	/// assert_eq!(material.get_material_base().get_cull_mode(), CullMode::Back);
	/// ```
	//==============================================================================
	pub fn set_shading(&self, shading: i32) {
		let material_base = self.lit_material.get_material_base();
		let keyword = read_skin_shading_keyword(shading);
		let shading_mode = if keyword.is_some() { shading } else { SKIN_SHADING_SKIN };
		if let Some(previous_keyword) = read_skin_shading_keyword(self.values.shading_mode.get()) {
			material_base.disable_keyword(previous_keyword);
		}
		self.values.shading_mode.set(shading_mode);
		if let Some(keyword) = keyword {
			material_base.enable_keyword(keyword);
		}
		let is_overlay = is_skin_overlay_shading(shading_mode);
		material_base.set_cull_mode(if is_overlay || is_skin_hair_shading(shading_mode) { CullMode::Off } else { CullMode::Back });
		material_base.set_blend_mode(if !is_overlay { None } else if shading_mode == SKIN_SHADING_FLUID { Some(ToonBlendMode::Additive) } else { Some(ToonBlendMode::Alpha) });
		material_base.set_casts_shadow(!is_overlay);
		material_base.set_receives_fog(!is_overlay);
		self.values.refresh_texture_keywords(&self.lit_material);
		self.mark_changed();
	}

	//==============================================================================
	/// 부위 반환.
	///
	/// # 돌려줌
	/// 부위. (SKIN_SHADING_*)
	//==============================================================================
	pub fn get_shading(&self) -> i32 {
		self.values.shading_mode.get()
	}

	//==============================================================================
	/// 피부 셰이더의 추가 텍스처 하나 넣기. (None 이면 뺀다)
	//==============================================================================
	fn set_skin_texture(&self, texture_index: usize, texture: Option<GlTexture>) {
		let (uniform_name, texture_unit, _) = SKIN_TEXTURE_TABLE[texture_index];
		self.lit_material.set_texture(uniform_name, texture_unit, texture);
	}

	//==============================================================================
	/// 높이 디테일 텍스처 설정. (모공의 높이 R, 밝을수록 높다, None 이면 뺀다)
	///
	/// # 인자
	/// - `detail_texture`: 높이 텍스처. (밉맵이 있어야 골의 차폐가 난다)
	//==============================================================================
	pub fn set_detail_texture(&self, detail_texture: Option<GlTexture>) {
		self.set_skin_texture(DETAIL_HEIGHT_INDEX, detail_texture);
	}

	//==============================================================================
	/// 높이 디테일의 세기 설정. (높이 텍스처가 있을 때만 닿는다)
	///
	/// # 인자
	/// - `detail_strength`: 높이 미분 디테일 배율. (0 이면 디테일 노멀 없음, 처음 6)
	/// - `detail_texel_size`: 높이 맵 한 텍셀의 UV 크기. (1 / 높이 맵 해상도, 처음 1 / 4096)
	/// - `cavity_strength`: 캐비티 배율. (높이와 저역 높이의 차에 곱한다, 0 이면 골의 차폐 없음, 처음 6)
	//==============================================================================
	pub fn set_detail(&self, detail_strength: f64, detail_texel_size: f64, cavity_strength: f64) {
		self.values.detail_strength.set(detail_strength);
		self.values.detail_texel_size.set(detail_texel_size);
		self.values.cavity_strength.set(cavity_strength);
		self.mark_changed();
	}

	//==============================================================================
	/// 높이 디테일의 세기 반환.
	///
	/// # 돌려줌
	/// (높이 미분 디테일 배율, 한 텍셀의 UV 크기, 캐비티 배율).
	//==============================================================================
	pub fn get_detail(&self) -> (f64, f64, f64) {
		(self.values.detail_strength.get(), self.values.detail_texel_size.get(), self.values.cavity_strength.get())
	}

	//==============================================================================
	/// 러프니스 범위 설정. (스펙큘러 텍스처 1 → 최소, 0 → 최대, 러프니스 팩터와 텍스처를 더 곱한다)
	///
	/// # 인자
	/// - `minimum_roughness`: 스펙큘러 텍스처가 1 인 곳(없으면 모든 곳)의 러프니스. (처음 0.32)
	/// - `maximum_roughness`: 스펙큘러 텍스처가 0 인 곳의 러프니스. (처음 0.62)
	//==============================================================================
	pub fn set_roughness_range(&self, minimum_roughness: f64, maximum_roughness: f64) {
		self.values.roughness_range.set([minimum_roughness, maximum_roughness]);
		self.mark_changed();
	}

	//==============================================================================
	/// 러프니스 범위 반환.
	///
	/// # 돌려줌
	/// [최소, 최대].
	//==============================================================================
	pub fn get_roughness_range(&self) -> [f64; 2] {
		self.values.roughness_range.get()
	}

	//==============================================================================
	/// 스펙큘러 강도 설정. (피부 F0 0.028 의 배율)
	///
	/// # 인자
	/// - `specular_strength`: 피부 F0 배율. (처음 1)
	//==============================================================================
	pub fn set_specular_strength(&self, specular_strength: f64) {
		self.values.specular_strength.set(specular_strength);
		self.mark_changed();
	}

	//==============================================================================
	/// 스펙큘러 강도 반환.
	///
	/// # 돌려줌
	/// 피부 F0 배율.
	//==============================================================================
	pub fn get_specular_strength(&self) -> f64 {
		self.values.specular_strength.get()
	}

	//==============================================================================
	/// 잔털 산란 강도 설정. (비스듬히 본 살갗의 옅은 테)
	///
	/// # 인자
	/// - `sheen_strength`: 잔털 산란 세기. (처음 0.35)
	//==============================================================================
	pub fn set_sheen_strength(&self, sheen_strength: f64) {
		self.values.sheen_strength.set(sheen_strength);
		self.mark_changed();
	}

	//==============================================================================
	/// 잔털 산란 강도 반환.
	///
	/// # 돌려줌
	/// 잔털 산란 세기.
	//==============================================================================
	pub fn get_sheen_strength(&self) -> f64 {
		self.values.sheen_strength.get()
	}

	//==============================================================================
	/// 표면 아래 흐림의 몫 설정. (set_subsurface_factor 와 곱한 것이 흐림의 몫이다, 0 이면 흐리지 않는다, 피부 부위만)
	///
	/// # 인자
	/// - `subsurface_amount`: 흐림의 몫. (0 ~ 1, 처음 1)
	//==============================================================================
	pub fn set_subsurface_amount(&self, subsurface_amount: f64) {
		self.values.subsurface_amount.set(subsurface_amount);
		self.mark_changed();
	}

	//==============================================================================
	/// 표면 아래 흐림의 몫 반환.
	///
	/// # 돌려줌
	/// 흐림의 몫.
	//==============================================================================
	pub fn get_subsurface_amount(&self) -> f64 {
		self.values.subsurface_amount.get()
	}

	//==============================================================================
	/// 마이크로 텍스처 설정. (rgb 노멀, a 캐비티, 작은 무늬를 되풀이해 붙인다, None 이면 뺀다)
	///
	/// # 인자
	/// - `micro_texture`: 마이크로 텍스처.
	//==============================================================================
	pub fn set_micro_texture(&self, micro_texture: Option<GlTexture>) {
		self.set_skin_texture(MICRO_INDEX, micro_texture);
	}

	//==============================================================================
	/// 마이크로 노멀의 되풀이와 세기 설정.
	///
	/// # 인자
	/// - `micro_tiling`: 되풀이 횟수. (UV 에 곱한다, 처음 0)
	/// - `micro_strength`: 노멀과 캐비티 세기. (처음 0, 0 이면 없음)
	//==============================================================================
	pub fn set_micro_detail(&self, micro_tiling: f64, micro_strength: f64) {
		self.values.micro_tiling.set(micro_tiling);
		self.values.micro_strength.set(micro_strength);
		self.mark_changed();
	}

	//==============================================================================
	/// 마이크로 노멀의 되풀이와 세기 반환.
	///
	/// # 돌려줌
	/// (되풀이 횟수, 세기).
	//==============================================================================
	pub fn get_micro_detail(&self) -> (f64, f64) {
		(self.values.micro_tiling.get(), self.values.micro_strength.get())
	}

	//==============================================================================
	/// 주름 텍스처 설정. (표정마다 접히는 자리, None 이면 뺀다, 셋을 모두 주어야 주름이 선다)
	///
	/// # 인자
	/// - `mask_texture`: 마스크 아틀라스. (4x4 타일 x RGBA, 채널 64 개)
	/// - `normal_texture`: 주름 노멀 아틀라스. (2x2 타일에 셋)
	/// - `color_texture`: 주름 색 아틀라스. (2x2 타일에 셋, 회색 0.5 가 그대로)
	//==============================================================================
	pub fn set_wrinkle_textures(&self, mask_texture: Option<GlTexture>, normal_texture: Option<GlTexture>, color_texture: Option<GlTexture>) {
		self.set_skin_texture(MASK_ATLAS_INDEX, mask_texture);
		self.set_skin_texture(LAYER_NORMAL_INDEX, normal_texture);
		self.set_skin_texture(LAYER_COLOR_INDEX, color_texture);
	}

	//==============================================================================
	/// 주름 사용과 세기 설정.
	///
	/// # 인자
	/// - `is_wrinkle_used`: 참이면 주름을 쓴다. (처음 거짓)
	/// - `normal_strength`: 주름 노멀 배율. (처음 1)
	/// - `color_strength`: 주름 색 배율. (처음 1)
	//==============================================================================
	pub fn set_wrinkle_maps(&self, is_wrinkle_used: bool, normal_strength: f64, color_strength: f64) {
		self.values.is_wrinkle_used.set(is_wrinkle_used);
		self.values.wrinkle_normal_strength.set(normal_strength);
		self.values.wrinkle_color_strength.set(color_strength);
		self.values.refresh_texture_keywords(&self.lit_material);
		self.mark_changed();
	}

	//==============================================================================
	/// 주름 채널 가중치 설정. (채널 = 마스크 아틀라스 타일 x 4 + RGBA 차례, 다 넣은 뒤 finish_wrinkle_channel_weights)
	///
	/// # 인자
	/// - `channel_index`: 채널 번호. (0 ~ 63, 넘으면 넣지 않는다)
	/// - `weight1`: 주름 맵 1 기여.
	/// - `weight2`: 주름 맵 2 기여.
	/// - `weight3`: 주름 맵 3 기여.
	///
	/// # 예제
	/// 표정 채널 가중치를 넣고 마무리하기
	/// ```rust
	/// use vanilla::{SkinMaterial, SkinMaterialOptions};
	///
	/// let material = SkinMaterial::new(SkinMaterialOptions { name: String::from("face"), ..SkinMaterialOptions::default() });
	/// material.set_wrinkle_maps(true, 1.0, 0.8);
	/// material.set_wrinkle_channel_weight(0, 0.7, 0.0, 0.0);
	/// material.set_wrinkle_channel_weight(5, 0.0, 0.4, 0.0);
	/// material.finish_wrinkle_channel_weights();
	/// ```
	//==============================================================================
	pub fn set_wrinkle_channel_weight(&self, channel_index: usize, weight1: f64, weight2: f64, weight3: f64) {
		if let Some(channel_weights) = self.values.wrinkle_channel_weights.borrow_mut().get_mut(channel_index * 3..channel_index * 3 + 3) {
			channel_weights.copy_from_slice(&[weight1 as f32, weight2 as f32, weight3 as f32]);
		}
	}

	//==============================================================================
	/// 주름 채널 가중치 마무리. (가중치가 있는 타일만 골라 셰이더가 빈 타일을 건너뛰게 한다)
	//==============================================================================
	pub fn finish_wrinkle_channel_weights(&self) {
		let tile_mask = build_wrinkle_tile_mask(&self.values.wrinkle_channel_weights.borrow());
		if tile_mask != self.values.wrinkle_tile_mask.get() {
			self.values.wrinkle_tile_mask.set(tile_mask);
			self.mark_changed();
		}
	}

	//==============================================================================
	/// 홍채 텍스처 설정. (눈 부위, 바탕색 텍스처는 공막이고 UV 의 가운데가 동공이다, None 이면 뺀다)
	///
	/// # 인자
	/// - `color_texture`: 홍채 색. (색 텍스처, 색 공간은 set_base_color_texture 와 같다)
	/// - `normal_texture`: 홍채 노멀.
	//==============================================================================
	pub fn set_iris_textures(&self, color_texture: Option<GlTexture>, normal_texture: Option<GlTexture>) {
		self.set_skin_texture(LAYER_COLOR_INDEX, color_texture);
		self.set_skin_texture(LAYER_NORMAL_INDEX, normal_texture);
	}

	//==============================================================================
	/// 눈의 크기 설정. (UV 단위)
	///
	/// # 인자
	/// - `iris_radius`: 홍채 반경. (처음 0.133)
	/// - `pupil_radius`: 동공 반경. (처음 0.04)
	/// - `iris_depth`: 홍채 평면 깊이. (각막 굴절 시차의 세기, 처음 0.05)
	//==============================================================================
	pub fn set_eye_parameters(&self, iris_radius: f64, pupil_radius: f64, iris_depth: f64) {
		self.values.eye_iris_radius.set(iris_radius);
		self.values.eye_pupil_radius.set(pupil_radius);
		self.values.eye_iris_depth.set(iris_depth);
		self.mark_changed();
	}

	//==============================================================================
	/// 눈의 크기 반환.
	///
	/// # 돌려줌
	/// (홍채 반경, 동공 반경, 홍채 평면 깊이).
	//==============================================================================
	pub fn get_eye_parameters(&self) -> (f64, f64, f64) {
		(self.values.eye_iris_radius.get(), self.values.eye_pupil_radius.get(), self.values.eye_iris_depth.get())
	}

	//==============================================================================
	/// 눈꺼풀 감김 정도 설정. (눈알을 눈꺼풀 그늘만큼 어둡게)
	///
	/// # 인자
	/// - `eye_closure`: 감긴 정도. (0 뜬 눈 ~ 1 감은 눈)
	//==============================================================================
	pub fn set_eye_closure(&self, eye_closure: f64) {
		let safe_eye_closure = eye_closure.clamp(0.0, 1.0);
		if safe_eye_closure != self.values.eye_closure.get() {
			self.values.eye_closure.set(safe_eye_closure);
			self.mark_changed();
		}
	}

	//==============================================================================
	/// 눈꺼풀 감김 정도 반환.
	///
	/// # 돌려줌
	/// 감긴 정도. (0 ~ 1)
	//==============================================================================
	pub fn get_eye_closure(&self) -> f64 {
		self.values.eye_closure.get()
	}

	//==============================================================================
	/// 머리카락 카드 탄젠트 텍스처 설정. (rgb 카드 안의 가닥 방향, a 가닥 좌표 0 뿌리 ~ 1 끝, None 이면 빼고 UV 의 아래쪽을 가닥 방향으로 본다)
	///
	/// # 인자
	/// - `tangent_texture`: 카드 탄젠트 텍스처.
	//==============================================================================
	pub fn set_hair_tangent_texture(&self, tangent_texture: Option<GlTexture>) {
		self.set_skin_texture(LAYER_NORMAL_INDEX, tangent_texture);
	}

	//==============================================================================
	/// 머리카락의 반짝임 설정. (1차 백색 로브와 2차 색 로브)
	///
	/// # 인자
	/// - `specular_shift`: 가닥을 따라 민 정도 [1차, 2차]. (처음 [-0.12, 0.14])
	/// - `specular_power`: 지수 [1차, 2차]. (처음 [180, 28])
	/// - `specular_intensity`: 세기 [1차, 2차, 투과 역광]. (처음 [0.35, 0.5, 0.25])
	/// - `root_shade`: 뿌리 차폐 세기. (0 이면 없음, 처음 0.45)
	//==============================================================================
	pub fn set_hair_parameters(&self, specular_shift: [f64; 2], specular_power: [f64; 2], specular_intensity: [f64; 3], root_shade: f64) {
		self.values.hair_specular_shift.set(specular_shift);
		self.values.hair_specular_power.set(specular_power);
		self.values.hair_specular_intensity.set(specular_intensity);
		self.values.hair_root_shade.set(root_shade);
		self.mark_changed();
	}

	//==============================================================================
	/// 머리카락의 반짝임 반환.
	///
	/// # 돌려줌
	/// (가닥을 따라 민 정도, 지수, 세기, 뿌리 차폐 세기).
	//==============================================================================
	pub fn get_hair_parameters(&self) -> ([f64; 2], [f64; 2], [f64; 3], f64) {
		(self.values.hair_specular_shift.get(), self.values.hair_specular_power.get(), self.values.hair_specular_intensity.get(), self.values.hair_root_shade.get())
	}

	//==============================================================================
	/// 머리카락 흔들림 설정. (메시 꼴, 머리카락 부위만, 시각은 렌더러의 프레임 시각, 그림자도 같이 흔들린다)
	///
	/// # 인자
	/// - `amplitude`: 흔들림 진폭. (모형 공간의 길이, 가닥 끝일수록 크고 0 이면 없음, 처음 0)
	/// - `frequency`: 흔들림 주파수. (시각에 곱하는 배율, 처음 1.5)
	//==============================================================================
	pub fn set_hair_sway(&self, amplitude: f64, frequency: f64) {
		self.values.hair_sway_amplitude.set(amplitude);
		self.values.hair_sway_frequency.set(frequency);
		self.mark_changed();
	}

	//==============================================================================
	/// 머리카락 흔들림 반환.
	///
	/// # 돌려줌
	/// (진폭, 주파수).
	//==============================================================================
	pub fn get_hair_sway(&self) -> (f64, f64) {
		(self.values.hair_sway_amplitude.get(), self.values.hair_sway_frequency.get())
	}

	//==============================================================================
	/// 머리카락의 옅은 가장자리를 섞는 패스를 그릴지 설정. (거짓이면 컷아웃만, 성능 위주)
	///
	/// # 인자
	/// - `is_hair_fringe_used`: 참이면 섞는 패스에 한 번 더 그린다. (처음 참)
	//==============================================================================
	pub fn set_hair_fringe(&self, is_hair_fringe_used: bool) {
		self.values.is_hair_fringe_used.set(is_hair_fringe_used);
		self.mark_changed();
	}

	//==============================================================================
	/// 머리카락의 옅은 가장자리를 섞는 재질 반환. (머리카락과 얼굴 털 부위만, 컷아웃이 버린 알파 0.03 ~ 0.5 를 비치는 것으로 그린다)
	/// - 이 재질의 값과 텍스처를 그대로 따른다. (부를 때 바뀐 값을 베낀다) 지우지 않는다.
	///
	/// # 돌려줌
	/// 재질. (머리카락 부위가 아니거나 set_hair_fringe(false) 면 None)
	///
	/// # 예제
	/// 머리카락 카드를 컷아웃과 옅은 가장자리로 두 번 담기
	/// ```rust,no_run
	/// use vanilla::{DrawQueue3D, Matrix4, SkinMaterial, ToonDrawOptions, ToonMesh};
	///
	/// fn add_hair<'a>(queue: &mut DrawQueue3D<'a>, card: &'a ToonMesh, hair_material: &'a SkinMaterial) {
	/// 	queue.add_mesh(card, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(hair_material), ..ToonDrawOptions::default() });
	/// 	if let Some(fringe_material) = hair_material.get_fringe_material() {
	/// 		queue.add_mesh(card, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(fringe_material), casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn get_fringe_material(&self) -> Option<&SkinMaterial> {
		self.values.read_fringe_material(&self.lit_material)
	}
}

impl Deref for SkinMaterial {
	type Target = LitMaterial;

	//==============================================================================
	/// 바탕 재질로 보기. (LitMaterial 의 함수를 그대로 부른다, 원본의 상속 자리)
	//==============================================================================
	fn deref(&self) -> &LitMaterial {
		&self.lit_material
	}
}

impl MeshMaterial for SkinMaterial {
	//==============================================================================
	/// 재질 바탕 반환.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		self.lit_material.get_material_base()
	}

	//==============================================================================
	/// 메시 꼴로 그리는 셰이더 반환. (ShaderLibrary 의 "vanilla/skinMesh")
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		self.lit_material.get_shader()
	}

	//==============================================================================
	/// 불투명도 반환.
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		self.lit_material.get_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱. (머리카락은 정하지 않으면 0.5, 섞는 패스 전용이면 0)
	//==============================================================================
	fn read_mesh_alpha_cutoff(&self) -> f64 {
		self.lit_material.read_mesh_alpha_cutoff()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 재질 블록에 곱할 불투명도.
	//==============================================================================
	fn read_mesh_opacity(&self) -> f64 {
		self.lit_material.read_mesh_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기가 바탕색 텍스처의 알파를 읽지 않는지.
	//==============================================================================
	fn is_mesh_alpha_ignored(&self) -> bool {
		self.lit_material.is_mesh_alpha_ignored()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 그림자 꿰뚫음 계수.
	//==============================================================================
	fn read_mesh_shadow_extinction(&self) -> f64 {
		self.lit_material.read_mesh_shadow_extinction()
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록.
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		self.lit_material.read_mesh_texture_list()
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기.
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		self.lit_material.write_mesh_material_block(values);
	}

	//==============================================================================
	/// 메시 꼴이 선형 색 공간에서도 풀어야 할 색 텍스처가 있는지.
	//==============================================================================
	fn has_mesh_encoded_color_texture(&self) -> bool {
		self.lit_material.has_mesh_encoded_color_texture()
	}

	//==============================================================================
	/// 기본 슬롯 텍스처의 품질 다시 걸기.
	//==============================================================================
	fn apply_mesh_texture_quality(&self, gl: &GlContext) {
		self.lit_material.apply_mesh_texture_quality(gl);
	}

	//==============================================================================
	/// 재질 블록에 담지 못하는 유니폼 올리기.
	//==============================================================================
	fn upload_mesh_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		self.lit_material.upload_mesh_uniforms(gl, shader_program);
	}

	//==============================================================================
	/// 같은 모형을 섞는 패스에 한 번 더 그릴 재질. (get_fringe_material 과 같다)
	//==============================================================================
	fn read_blended_pass_material(&self) -> Option<&dyn MeshMaterial> {
		self.lit_material.read_blended_pass_material()
	}

	//==============================================================================
	/// 표면 아래 흐림을 받는 재질인지.
	//==============================================================================
	fn is_subsurface_scattered(&self) -> bool {
		self.lit_material.is_subsurface_scattered()
	}

	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기.
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		self.lit_material.read_light_bake_material()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 주름 타일 비트마스크. (가중치가 있는 채널의 타일만, 0.002 이하는 빈 타일)
	//==============================================================================
	#[test]
	fn wrinkle_tile_mask_marks_weighted_tiles() {
		let mut weights = [0.0f32; WRINKLE_CHANNEL_COUNT * 3];
		assert_eq!(build_wrinkle_tile_mask(&weights), 0);
		weights[0] = 0.5;
		weights[5 * 3 + 2] = 0.3;
		weights[63 * 3 + 1] = 1.0;
		weights[40 * 3] = 0.001;
		assert_eq!(build_wrinkle_tile_mask(&weights), (1 << 0) | (1 << 1) | (1 << 15));
	}
}
