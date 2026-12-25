//==============================================================================
//! 옛 겉모습 Lit 재질. (원본 graphics3d/legacylitmaterial.js, SkinnedModelRenderer 가 그려 온 화면을 공통 그리기 길에서 그리는 셰이딩 모형, 셰이더 "vanilla/legacyLit")
//! - LitMaterial 과 값, 텍스처, 빛의 셈(GGX)이 같고 겉모습만 다르다.
//!   색 공간을 바꾸지 않는다: 바탕색 그림과 빛남과 틴트를 받은 값 그대로 셈하고, 셈한 색을 그대로 내보낸다. (감마와 선형 색 공간, set_hdr_output 과 상관없다)
//!   바탕빛은 해 그림자 안에서 0.6 배다. 해 그림자의 치우침은 ShadowMap::set_bias 가 아니라 정해진 깊이(0 ~ 1 깊이로 0.0018, 거르기 Hard 는 0.0012)다.
//!   양면이고 뒷면은 보는 쪽으로 노멀을 뒤집는다. 오파시티 맵만 알파 시험에 들고, 바탕색 그림의 알파와 꼭짓점 색과 노멀 세기(normal_scale)는 읽지 않는다.
//!   안개는 LitMaterial 처럼 장면 빛(LightEnvironment::set_fog)의 것이다. (SkinnedModelRenderer 는 늘 켠다)
//! - 공통 그리기 길(ToonRenderer 의 그리기 함수, DrawQueue3D)의 그리기 꼴 mesh_material 에 준다. 툰, Lit, Unlit 과 한 장면에서 같은 빛과 그림자를 받고
//!   선의 판과 바깥선, 모서리 어둠, 디졸브, LOD 교차 페이드, 점광과 그 그림자, 라이트맵, 프로브, 스텐실, 틴트를 같이 받는다.
//! - 짓는 길은 둘이다. new_with_options 는 LitMaterial 처럼 값으로 짓고, from 은 있는 LitMaterial 의 값과 텍스처를 따라가는 재질을 준다.
//!   따라가는 재질은 값을 베끼지 않고 그릴 때마다 원본에서 읽는다. 값을 바꾸려면 원본을 바꾼다.
//!   원본에서 읽는 것은 팩터, 텍스처, 글로시니스와 알파 컷아웃, 그림자 꿰뚫음, 그리기 차례 값, 스텐실, 깊이 비교, 깊이 쓰기다. (SkinnedModelRenderer 가 재질에서 읽는 것)
//!   glTF 의 양면, 알파 모드, 알파 문턱과 그림자를 드리울지, 그림자와 안개와 간접광을 받을지는 따르지 않는다. (양면, 불투명, 모두 드리우고 받음)
//!   그림자를 드리우지 않게 하려면 줄에 담는 꼴의 casts_shadow 를 끄거나 이 재질 바탕의 set_casts_shadow(false) 를 부른다.
//! - 원본과 다른 것:
//!   - 원본은 LitMaterial 을 상속하고, 러스트는 LitMaterial 을 품고 Deref 로 그 값 함수를 부른다. 재질 바탕(get_material_base)은 원본 재질의 것과 따로다.
//!   - 원본은 면 버리기를 주지 않으면 양면이고, 러스트는 LitMaterialOptions 의 cull_mode 그대로다. (read_default_options 가 양면의 처음 값을 준다)
//==============================================================================
use crate::core::compressedtexture::is_two_channel_texture;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions, ALPHA_CUTOUT_CUTOFF};
use crate::graphics3d::lightbakescene::LightBakeMaterial;
use crate::graphics3d::materialbase::{CullMode, MaterialBase, MeshMaterial};
use crate::graphics3d::meshshaders::read_legacy_lit_shader;
use crate::graphics3d::shader::Shader;
use crate::graphics3d::toon::toonmaterial::ToonMaterialChunks;
use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

//==============================================================================
/// 옛 겉모습으로 그릴 때의 재질 상태. (LitMaterial 마다 하나, 처음 그릴 때 짓는다, 재질 블록과 프로그램의 열쇠가 되는 번호가 원본 재질과 따로다)
//==============================================================================
pub(crate) struct LegacyLitState {
	material_base: MaterialBase,
	/// 마지막으로 본 원본의 바뀜 차례 번호. (None 이면 다음에 맞춘다)
	source_version: Cell<Option<u32>>,
	/// 원본의 그리기 차례 값과 스텐실과 깊이 상태를 따라가는지. (값으로 지은 것은 제 재질 바탕의 것)
	is_following: bool,
}

impl LegacyLitState {
	//==============================================================================
	/// 원본을 따라가는 상태 짓기.
	//==============================================================================
	fn new_following(source: &LitMaterial) -> LegacyLitState {
		let material_base = MaterialBase::new(ToonMaterialChunks { name: String::from(source.get_material_base().get_name()), ..ToonMaterialChunks::default() });
		material_base.initialize_defaults(CullMode::Off, true);
		LegacyLitState { material_base, source_version: Cell::new(None), is_following: true }
	}

	//==============================================================================
	/// 원본의 바뀐 값 맞추기. (바뀜 차례 번호가 같으면 아무것도 하지 않는다)
	//==============================================================================
	fn synchronize(&self, source: &LitMaterial) {
		let source_base = source.get_material_base();
		let source_version = Some(source_base.get_version());
		if self.source_version.get() == source_version {
			return;
		}
		self.source_version.set(source_version);
		if self.is_following {
			self.material_base.set_render_queue(source_base.get_render_queue());
			self.material_base.set_stencil_state(source_base.get_stencil_state());
			self.material_base.set_depth_compare(source_base.get_depth_compare());
			self.material_base.set_depth_write(source_base.get_depth_write());
		}
		self.material_base.mark_changed();
	}
}

//==============================================================================
/// LitMaterial 을 옛 겉모습으로 보기. (같은 자리를 다른 셰이딩 모형으로 읽는다, 그리기마다 재질을 짓거나 표에 담지 않고 빌린 재질을 그리기 꼴에 그대로 준다)
//==============================================================================
#[repr(transparent)]
pub(crate) struct LegacyLitView(LitMaterial);

impl LegacyLitView {
	//==============================================================================
	/// 빌린 LitMaterial 을 옛 겉모습으로.
	//==============================================================================
	pub(crate) fn from_material(material: &LitMaterial) -> &LegacyLitView {
		// repr(transparent) 라 두 타입의 자리와 크기가 같다.
		unsafe { &*(material as *const LitMaterial as *const LegacyLitView) }
	}

	//==============================================================================
	/// 옛 겉모습의 재질 상태. (처음 볼 때 짓고 원본의 바뀐 값을 맞춘다)
	//==============================================================================
	fn read_state(&self) -> &LegacyLitState {
		let state = self.0.get_legacy_state().get_or_init(|| LegacyLitState::new_following(&self.0));
		state.synchronize(&self.0);
		state
	}
}

impl MeshMaterial for LegacyLitView {
	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기. (원본의 것)
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		self.0.read_light_bake_material()
	}

	//==============================================================================
	/// 재질 바탕 반환. (옛 겉모습의 것)
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		&self.read_state().material_base
	}

	//==============================================================================
	/// 셰이더 반환. (ShaderLibrary 의 "vanilla/legacyLit")
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		read_legacy_lit_shader()
	}

	//==============================================================================
	/// 불투명도 반환. (따라가는 재질이면 늘 1, 값으로 지은 것은 그 값)
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		if self.read_state().is_following { 1.0 } else { self.0.get_opacity() }
	}

	//==============================================================================
	/// 메시 꼴 그리기의 재질 블록에 곱할 불투명도. (get_opacity 와 같다, 알파 모드를 따르지 않는다)
	//==============================================================================
	fn read_mesh_opacity(&self) -> f64 {
		self.get_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱. (정한 문턱, 정하지 않았고 오파시티 맵으로 버리는 재질이면 0.5)
	//==============================================================================
	fn read_mesh_alpha_cutoff(&self) -> f64 {
		let alpha_cutoff = self.read_state().material_base.get_alpha_cutoff();
		if alpha_cutoff == 0.0 && self.0.get_use_alpha_cutout() { ALPHA_CUTOUT_CUTOFF } else { alpha_cutoff }
	}

	//==============================================================================
	/// 메시 꼴 그리기의 그림자 꿰뚫음 계수.
	//==============================================================================
	fn read_mesh_shadow_extinction(&self) -> f64 {
		self.0.get_shadow_extinction()
	}

	//==============================================================================
	/// 재질이 지은 텍스처의 품질 다시 걸기. (원본의 것, 텍스처를 주지 않은 자리에 묶을 1x1 텍스처도 여기서 짓는다)
	//==============================================================================
	fn apply_mesh_texture_quality(&self, gl: &GlContext) {
		self.0.apply_mesh_texture_quality(gl);
		self.0.prepare_legacy_fallback_textures(gl);
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (늘 여덟, 비운 자리는 1x1 텍스처, set_texture 로 같은 이름에 넣은 것이 먼저다)
	/// - 값으로 지은 재질의 비운 자리는 흰 것과 평평한 노멀이다. 옛 생성자로 지은 재질은 묶지 않은 유닛을 읽던 값(검정) 그대로다.
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		self.0.read_legacy_texture_list()
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기. (자리는 meshshaders.rs 의 MeshDrawMaterial, 텍스처 풀기 자리에 글로시니스 맵을 읽을지를 쓴다)
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		let base_color_factor = self.0.get_base_color_factor();
		let emissive_factor = self.0.get_emissive_factor();
		for axis in 0..3 {
			values[12 + axis] = base_color_factor[axis] as f32;
			values[16 + axis] = emissive_factor[axis] as f32;
		}
		values[15] = 1.0;
		values[19] = if is_two_channel_texture(self.0.get_normal_texture()) { 1.0 } else { 0.0 };
		values[20] = self.0.get_metallic_factor() as f32;
		values[21] = self.0.get_roughness_factor() as f32;
		values[22] = if self.0.get_use_glossiness() { 1.0 } else { 0.0 };
		values[23] = 0.0;
	}
}

//==============================================================================
/// 옛 겉모습 Lit 재질. (원본 LegacyLitMaterial, 그리기 꼴의 mesh_material 에 준다)
///
/// # 예제
/// 스킨 모형을 옛 겉모습으로 툰 모형과 같은 줄에 담기
/// ```rust,no_run
/// use vanilla::{DrawQueue3D, GlContext, LegacyLitMaterial, Matrix4, SkinnedModel, ToonDrawOptions, ToonRenderer, Vector3};
///
/// fn draw_fox(gl: &GlContext, renderer: &mut ToonRenderer, fox: &SkinnedModel) {
/// 	let material = LegacyLitMaterial::from(&fox.get_drawable_list()[0].material);
/// 	assert_eq!(vanilla::MeshMaterial::get_shader(&material).get_name(), "vanilla/legacyLit");
/// 	let mut queue = DrawQueue3D::new();
/// 	queue.add_skinned_model(fox, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() }, &[]);
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(150.0, 100.0, 250.0), Vector3::create(0.0, 40.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	queue.draw_with_matrices(gl, renderer, &view_matrix, &Matrix4::create_perspective(0.9, 2.0, 1.0, 1000.0));
/// }
/// ```
//==============================================================================
pub struct LegacyLitMaterial {
	/// 값과 텍스처. (따라가는 재질이면 원본, 값으로 지었으면 이 재질만의 것)
	lit_material: Rc<LitMaterial>,
	/// 원본을 따라가는지.
	is_following: bool,
}

impl LegacyLitMaterial {
	//==============================================================================
	/// 값으로 지을 때의 처음 값. (LitMaterialOptions 의 처음 값에서 면 버리기만 양면)
	///
	/// # 돌려줌
	/// 처음 값.
	//==============================================================================
	pub fn read_default_options() -> LitMaterialOptions {
		LitMaterialOptions { cull_mode: CullMode::Off, ..LitMaterialOptions::default() }
	}

	//==============================================================================
	/// 값으로 생성. (원본 new LegacyLitMaterial({ ...값 }))
	///
	/// # 인자
	/// - `options`: 재질 값. (주지 않은 칸은 read_default_options)
	///
	/// # 돌려줌
	/// 새 재질.
	///
	/// # 예제
	/// 붉은 것
	/// ```rust
	/// use vanilla::{CullMode, LegacyLitMaterial, LitMaterialOptions};
	///
	/// let material = LegacyLitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.8, 0.1, 0.1], ..LegacyLitMaterial::read_default_options() });
	/// assert_eq!(material.get_base_color_factor(), [0.8, 0.1, 0.1]);
	/// assert_eq!(material.get_material_base().get_cull_mode(), CullMode::Off);
	/// assert!(material.get_source_material().is_none());
	/// ```
	//==============================================================================
	pub fn new_with_options(options: LitMaterialOptions) -> LegacyLitMaterial {
		LegacyLitMaterial::create_valued(LitMaterial::new_with_options(options))
	}

	//==============================================================================
	/// 값을 쥔 LitMaterial 로 짓기. (그 재질 바탕의 상태와 조각을 옛 겉모습의 것으로 옮긴다)
	//==============================================================================
	fn create_valued(lit_material: LitMaterial) -> LegacyLitMaterial {
		let state = LegacyLitState { material_base: lit_material.get_material_base().create_copy(), source_version: Cell::new(None), is_following: false };
		let _ = lit_material.get_legacy_state().set(state);
		LegacyLitMaterial { lit_material: Rc::new(lit_material), is_following: false }
	}

	//==============================================================================
	/// 재질을 따라가는 옛 겉모습 재질 꺼내기. (원본 LegacyLitMaterial.from, 같은 재질에서 꺼낸 것은 재질 바탕의 번호가 같다)
	///
	/// # 인자
	/// - `material`: 따라갈 재질. (값으로 지은 LegacyLitMaterial 의 안쪽 재질이 아닌 것)
	///
	/// # 돌려줌
	/// 옛 겉모습 재질.
	///
	/// # 예제
	/// 원본의 값을 바꾸면 따라간다
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::{LegacyLitMaterial, LitMaterial, LitMaterialOptions};
	///
	/// let source = Rc::new(LitMaterial::new_with_options(LitMaterialOptions::default()));
	/// let material = LegacyLitMaterial::from(&source);
	/// source.set_base_color_factor([1.0, 0.0, 0.0]);
	/// assert_eq!(material.get_base_color_factor(), [1.0, 0.0, 0.0]);
	/// assert_eq!(material.get_material_base().get_id(), LegacyLitMaterial::from(&source).get_material_base().get_id());
	/// ```
	//==============================================================================
	#[allow(clippy::should_implement_trait)]
	pub fn from(material: &Rc<LitMaterial>) -> LegacyLitMaterial {
		LegacyLitMaterial { lit_material: material.clone(), is_following: true }
	}

	//==============================================================================
	/// 따라가는 재질 반환. (원본 getSourceMaterial)
	///
	/// # 돌려줌
	/// 원본 재질. (값으로 지었으면 None)
	//==============================================================================
	pub fn get_source_material(&self) -> Option<&Rc<LitMaterial>> {
		if self.is_following { Some(&self.lit_material) } else { None }
	}

	//==============================================================================
	/// 옛 겉모습의 재질 바탕 반환. (그리기 차례, 면 버리기, 깊이, 스텐실, 그림자와 안개, 따라가는 재질이면 그리기 차례 값과 스텐실과 깊이 상태는 원본이 바뀔 때 원본의 것으로 맞춘다)
	///
	/// # 돌려줌
	/// 재질 바탕.
	//==============================================================================
	pub fn get_material_base(&self) -> &MaterialBase {
		&LegacyLitView::from_material(&self.lit_material).read_state().material_base
	}

	//==============================================================================
	/// 사본 만들기. (원본 createInstance, 따라가는 재질이면 원본의 사본을 따라가는 새 재질, 값으로 지었으면 값과 텍스처를 베낀 옛 겉모습 재질)
	///
	/// # 돌려줌
	/// 값을 따로 바꿀 수 있는 사본.
	///
	/// # 예제
	/// 사본의 값만 바꾸기
	/// ```rust
	/// use vanilla::LegacyLitMaterial;
	///
	/// let material = LegacyLitMaterial::new_with_options(LegacyLitMaterial::read_default_options());
	/// let instance = material.create_instance();
	/// instance.set_roughness_factor(0.2);
	/// assert_eq!((material.get_roughness_factor() == 0.2, instance.get_roughness_factor()), (false, 0.2));
	/// ```
	//==============================================================================
	pub fn create_instance(&self) -> LegacyLitMaterial {
		if self.is_following {
			return LegacyLitMaterial::from(&Rc::new(self.lit_material.create_instance()));
		}
		let instance = self.lit_material.create_instance();
		let state = LegacyLitState { material_base: self.get_material_base().create_copy(), source_version: Cell::new(None), is_following: false };
		let _ = instance.get_legacy_state().set(state);
		LegacyLitMaterial { lit_material: Rc::new(instance), is_following: false }
	}
}

//==============================================================================
/// 값과 텍스처의 재질로 보기. (원본 상속, 팩터와 텍스처의 읽기와 쓰기를 그대로 부른다, 따라가는 재질이면 원본을 읽고 바꾼다)
//==============================================================================
impl Deref for LegacyLitMaterial {
	type Target = LitMaterial;

	//==============================================================================
	/// 값과 텍스처를 쥔 재질.
	//==============================================================================
	fn deref(&self) -> &LitMaterial {
		&self.lit_material
	}
}

impl MeshMaterial for LegacyLitMaterial {
	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기.
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		LegacyLitView::from_material(&self.lit_material).read_light_bake_material()
	}

	//==============================================================================
	/// 재질 바탕 반환.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		LegacyLitMaterial::get_material_base(self)
	}

	//==============================================================================
	/// 셰이더 반환. (ShaderLibrary 의 "vanilla/legacyLit")
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		read_legacy_lit_shader()
	}

	//==============================================================================
	/// 불투명도 반환.
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		LegacyLitView::from_material(&self.lit_material).get_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 재질 블록에 곱할 불투명도.
	//==============================================================================
	fn read_mesh_opacity(&self) -> f64 {
		LegacyLitView::from_material(&self.lit_material).get_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱.
	//==============================================================================
	fn read_mesh_alpha_cutoff(&self) -> f64 {
		LegacyLitView::from_material(&self.lit_material).read_mesh_alpha_cutoff()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 그림자 꿰뚫음 계수.
	//==============================================================================
	fn read_mesh_shadow_extinction(&self) -> f64 {
		self.lit_material.get_shadow_extinction()
	}

	//==============================================================================
	/// 재질이 지은 텍스처의 품질 다시 걸기.
	//==============================================================================
	fn apply_mesh_texture_quality(&self, gl: &GlContext) {
		LegacyLitView::from_material(&self.lit_material).apply_mesh_texture_quality(gl);
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (늘 여덟)
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		self.lit_material.read_legacy_texture_list()
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기.
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		LegacyLitView::from_material(&self.lit_material).write_mesh_material_block(values);
	}
}
