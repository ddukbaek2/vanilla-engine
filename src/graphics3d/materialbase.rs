//==============================================================================
//! 재질 바탕. (vanilla.js graphics3d/materialbase.js)
//! - MaterialBase: 모든 셰이딩 모형의 재질이 같이 드는 상태. LitMaterial, UnlitMaterial, ToonMaterial 이 하나씩 들고 get_material_base 로 내준다.
//!   (원본은 MaterialBase 를 상속한다. 러스트는 컴포넌트의 ComponentBase 와 get_component_base 처럼 담아서 내준다)
//! - 그리기 차례(render_queue), 섞는 방식, 면 버리기, 깊이 시험과 비교와 쓰기, 스텐실, 알파 시험 문턱, 재질 키워드, 셰이더 조각, 그림자 드리움과 받음, 간접광 받는 길, 안개 받음, 번호와 바뀜 차례 번호를 든다.
//!   유니티 Material(renderQueue, EnableKeyword), 언리얼 Blend Mode 와 Two Sided, 고도 BaseMaterial3D, three.js Material(side, depthTest, depthWrite, alphaTest) 의 공통 칸과 같은 자리다.
//! - 그리기 줄(DrawQueue3D)이 그리기 차례 값(render_queue)과 그림자 드리움(casts_shadow)을 읽는다.
//!   셰이더를 든 재질(MeshMaterial 인 LitMaterial, UnlitMaterial)은 나머지 값(섞는 방식, 면 버리기, 깊이 시험과 쓰기, 알파 시험 문턱, 키워드, 그림자 받음, 안개 받음)도 렌더러가 읽는다. 그리기 꼴이 준 blend_mode, alpha_cutoff, cull_mode 가 재질 값보다 먼저다.
//!   스텐실(set_stencil_state)과 깊이 비교(set_depth_compare)와 면 버리기(set_cull_mode)는 ToonMaterial 도 렌더러가 읽는다. 그리기 꼴의 stencil_state, depth_compare, render_queue, depth_write, cull_mode 가 재질 값보다 먼저다.
//!   스킨 모형 렌더러(SkinnedModelRenderer, HumanSkinRenderer)는 그리기 차례(모델 안의 차례), 스텐실, 깊이 비교, 깊이 쓰기 끔을 읽는다.
//!   ToonMaterial 의 나머지 값은 담아 두기만 한다. (툰 그리기는 렌더러와 그리기 꼴(그리기 옵션)이 정한다)
//! - MeshMaterial: 셰이더를 든 재질의 트레이트. (원본은 MaterialBase 의 getShader 와 그 형제 함수를 덮어쓴다)
//! - 셰이더 조각과 이름은 생성 때 받고 바뀌지 않는다. (ToonMaterial 이 몸 셰이더에 끼운다, 렌더러가 번호로 프로그램을 캐시한다)
//! - 값을 바꾸는 함수는 &self 로 받고(Cell, RefCell), 값이 실제로 바뀔 때만 바뀜 차례 번호(get_version)를 하나 올린다.
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::graphics3d::lightbakescene::LightBakeMaterial;
use crate::graphics3d::shader::Shader;
use crate::graphics3d::stencilstate::{CompareFunction, StencilState};
use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonMaterialChunks};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

/// 그리기 차례 값의 범위. (-1 은 셰이딩 모형과 그리기 꼴이 정함, 유니티 Material.renderQueue 와 같은 범위)
const RENDER_QUEUE_FROM_SHADER: i32 = -1;
const RENDER_QUEUE_MAXIMUM: i32 = 5000;

/// 재질마다 다른 번호를 주는 셈. (렌더러의 프로그램 캐시 열쇠, 0 은 재질 없음)
static NEXT_MATERIAL_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 면 버리기. (Back 은 뒷면을 버림, Front 는 앞면을 버림, Off 는 양면을 그림)
/// - 유니티 셰이더의 Cull Back, Front, Off 와 같다. (three.js 의 side FrontSide, BackSide, DoubleSide 와 거꾸로 짝이다)
///
/// # 예제
/// 양면으로 그릴 재질
/// ```rust
/// use vanilla::{CullMode, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("leaf"), ..ToonMaterialChunks::default() });
/// material.get_material_base().set_cull_mode(CullMode::Off);
/// assert_eq!(material.get_material_base().get_cull_mode(), CullMode::Off);
/// ```
///
/// 재질을 바꾸지 않고 그리기 하나만 양면으로
/// ```rust,no_run
/// use vanilla::{create_lathe_geometry, CullMode, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_bowl(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_lathe_geometry(&[[0.1, 0.0], [0.4, 0.1], [0.5, 0.4]], 32), &Matrix4::create_identity(), "#80c0e0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// 	let bowl_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.5, 2.0), Vector3::create(0.0, 0.2, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &bowl_mesh, &Matrix4::create_identity(), ToonDrawOptions { cull_mode: Some(CullMode::Off), ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CullMode {
	/// 뒷면을 버린다. (툰 재질의 처음 값)
	#[default]
	Back,
	/// 앞면을 버린다. (뒷면만 그린다)
	Front,
	/// 버리지 않고 양면을 그린다. (서술로 지은 LitMaterial 의 처음 값)
	Off,
}

//==============================================================================
/// 간접광(바탕빛)을 받는 길. (Auto 는 렌더러가 정함, Hemisphere 는 하늘과 땅 반구, Environment 는 환경맵, Probe 는 라이트 프로브, Lightmap 은 구운 라이트맵)
/// Auto 는 그리기가 라이트맵 자리(꼴의 lightmap_index)를 가졌으면 라이트맵을, 아니면 장면 빛의 라이트 프로브를, 없으면 환경맵을, 그것도 없으면 반구를 받는다. Lightmap 도 같고, Probe 는 라이트맵을 건너뛴다. Environment 는 라이트 프로브를 건너뛴다. (격자가 닿지 않는 먼 배경, 유니티 Light Probes Off)
/// - 유니티 MeshRenderer 의 Receive Global Illumination(Light Probes, Lightmaps) 자리다. 반구 밖의 길은 렌더러가 그 길을 갖춘 판부터 읽는다.
///
/// # 예제
/// 정적 배경 재질이 라이트맵을 받게 하기
/// ```rust
/// use vanilla::{IndirectSource, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks::default());
/// material.get_material_base().set_receives_indirect(IndirectSource::Lightmap);
/// assert_eq!(material.get_material_base().get_receives_indirect(), IndirectSource::Lightmap);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndirectSource {
	/// 렌더러가 정한다. (처음 값)
	#[default]
	Auto,
	/// 하늘과 땅 반구 바탕빛.
	Hemisphere,
	/// 장면 빛의 환경맵. (라이트 프로브는 받지 않는다, 환경맵이 없으면 반구)
	Environment,
	/// 라이트 프로브.
	Probe,
	/// 구운 라이트맵.
	Lightmap,
}

//==============================================================================
/// 재질 바탕. (모든 셰이딩 모형의 재질이 같이 드는 상태, 원본 MaterialBase)
///
/// # 예제
/// 재질의 그리기 상태를 정하고 바뀜 차례 번호로 다시 올릴지 가르기
/// ```rust
/// use vanilla::{CullMode, ToonBlendMode, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("glass"), ..ToonMaterialChunks::default() });
/// let material_base = material.get_material_base();
/// let version = material_base.get_version();
/// material_base.set_blend_mode(Some(ToonBlendMode::Premultiplied));
/// material_base.set_render_queue(3000);
/// material_base.set_depth_write(false);
/// material_base.set_cull_mode(CullMode::Off);
/// material_base.enable_keyword("rimLight");
/// assert_ne!(material_base.get_version(), version);
/// assert!(material_base.is_keyword_enabled("rimLight"));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct MaterialBase {
	id: u32,
	version: Cell<u32>,
	chunks: ToonMaterialChunks,
	/// 그리기 차례 값. (-1 이면 셰이딩 모형과 그리기 꼴이 정함)
	render_queue: Cell<i32>,
	/// 섞는 방식. (None 이면 섞지 않음, 불투명)
	blend_mode: Cell<Option<ToonBlendMode>>,
	cull_mode: Cell<CullMode>,
	depth_test: Cell<bool>,
	depth_write: Cell<bool>,
	/// 깊이 비교.
	depth_compare: Cell<CompareFunction>,
	/// 스텐실 상태. (None 이면 스텐실을 쓰지 않음)
	stencil_state: Cell<Option<StencilState>>,
	/// 알파 시험 문턱. (0 이면 끔)
	alpha_cutoff: Cell<f64>,
	keyword_set: RefCell<BTreeSet<String>>,
	/// 셰이더 번호와, 켠 키워드를 그 셰이더의 낱말로 옮긴 것. (렌더러가 그리기마다 묻는다, 키워드가 바뀌면 None)
	keyword_mask_memo: Cell<Option<(u32, u32)>>,
	casts_shadow: Cell<bool>,
	receives_shadow: Cell<bool>,
	receives_indirect: Cell<IndirectSource>,
	receives_fog: Cell<bool>,
	/// 유니폼 조각의 샘플러 수. (원본 #samplerCount, 조각이 바뀌지 않아 지을 때 센다)
	sampler_count: usize,
}

//==============================================================================
/// 셰이더를 든 재질을 이름과 번호로 찍기. (재질 참조를 담은 꼴의 Debug)
//==============================================================================
impl std::fmt::Debug for dyn MeshMaterial + '_ {
	//==============================================================================
	/// 이름과 번호를 쓴다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let material_base = self.get_material_base();
		write!(formatter, "MeshMaterial({:?}, {})", material_base.get_name(), material_base.get_id())
	}
}

//==============================================================================
/// 셰이더를 든 재질. (메시 꼴 그리기에서 자기 셰이더로 그리는 재질, 그리기 꼴의 mesh_material 에 준다)
/// - LitMaterial("vanilla/litMesh"), SkinMaterial("vanilla/skinMesh"), UnlitMaterial("vanilla/unlit")이 이것이다. 원본은 MaterialBase 가 이 함수들을 들고 재질이 덮어쓴다. (getShader 가 null 이면 렌더러의 셰이더)
/// - 게임 재질은 LitMaterial 을 담고 이 함수들을 그 재질로 넘기면 값과 셰이더를 그대로 물려받는다. 새 셰이딩 모형은 자기 Shader 와 재질 블록 칸, 텍스처를 준다.
///
/// # 예제
/// LitMaterial 을 넓힌 게임 재질 (빛남이 시간에 따라 바뀐다)
/// ```rust
/// use std::rc::Rc;
/// use vanilla::{LitMaterial, LitMaterialOptions, MaterialBase, MeshMaterial, Shader};
///
/// struct PulseMaterial {
/// 	lit: LitMaterial,
/// }
///
/// impl PulseMaterial {
/// 	fn update(&self, seconds: f64) {
/// 		self.lit.set_emissive_factor([seconds.sin().abs(), 0.0, 0.0]);
/// 	}
/// }
///
/// impl MeshMaterial for PulseMaterial {
/// 	fn get_material_base(&self) -> &MaterialBase {
/// 		self.lit.get_material_base()
/// 	}
/// 	fn get_shader(&self) -> Rc<Shader> {
/// 		self.lit.get_shader()
/// 	}
/// 	fn write_mesh_material_block(&self, values: &mut [f32]) {
/// 		self.lit.write_mesh_material_block(values);
/// 	}
/// }
///
/// let material = PulseMaterial { lit: LitMaterial::new_with_options(LitMaterialOptions::default()) };
/// material.update(1.0);
/// assert_eq!(material.get_shader().get_name(), "vanilla/litMesh");
/// ```
//==============================================================================
pub trait MeshMaterial {
	//==============================================================================
	/// 재질 바탕 반환. (그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 안개, 번호와 바뀜 차례 번호)
	///
	/// # 돌려줌
	/// 이 재질의 재질 바탕.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase;

	//==============================================================================
	/// 재질이 든 셰이더 반환. (원본 getShader)
	///
	/// # 돌려줌
	/// 이 재질을 그리는 셰이더.
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader>;

	//==============================================================================
	/// 불투명도 반환. (그리기 꼴의 alpha 에 곱한다)
	///
	/// # 돌려줌
	/// 불투명도. (0 ~ 1, 기본 1)
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		1.0
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱. (그리기 꼴이 alpha_cutoff 를 주지 않았을 때)
	///
	/// # 돌려줌
	/// 알파 시험 문턱. (0 이면 끔, 기본은 재질 바탕의 값)
	//==============================================================================
	fn read_mesh_alpha_cutoff(&self) -> f64 {
		self.get_material_base().get_alpha_cutoff()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 재질 블록에 곱할 불투명도. (원본 readMeshOpacity, LitMaterial 이 덮어쓴다, 비치는 것인지는 get_opacity 로 가른다)
	///
	/// # 돌려줌
	/// 불투명도. (0 ~ 1, 바탕은 get_opacity 와 같다)
	//==============================================================================
	#[doc(hidden)]
	fn read_mesh_opacity(&self) -> f64 {
		self.get_opacity()
	}

	//==============================================================================
	/// 메시 꼴 그리기가 바탕색 텍스처와 꼭짓점 색의 알파를 읽지 않는지. (원본 isMeshAlphaIgnored, LitMaterial 이 덮어쓴다, 모형 파일이 불투명으로 정한 재질)
	///
	/// # 돌려줌
	/// 읽지 않으면 true. (기본 false)
	//==============================================================================
	#[doc(hidden)]
	fn is_mesh_alpha_ignored(&self) -> bool {
		false
	}

	//==============================================================================
	/// 메시 꼴 그리기의 그림자 꿰뚫음 계수. (그리기 꼴의 shadow_extinction 이 0 일 때, LitMaterial 이 자기 값을 준다)
	///
	/// # 돌려줌
	/// 계수. (1 / 월드 거리, 기본은 0 이고 끔)
	//==============================================================================
	fn read_mesh_shadow_extinction(&self) -> f64 {
		0.0
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (셰이더의 내장 샘플러가 아닌 이름은 유니폼 조각이 선언한 것으로 보고 빈 유닛에 묶는다)
	///
	/// # 돌려줌
	/// (유니폼 이름, 텍스처) 의 목록. (기본은 없음)
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		Vec::new()
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기. (자리는 meshshaders.rs 의 MeshDrawMaterial, 그리기 꼴이 정하는 칸은 렌더러가 쓴다)
	///
	/// # 인자
	/// - `values`: 재질 블록 값.
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		let _ = values;
	}

	//==============================================================================
	/// 메시 꼴이 선형 색 공간에서도 풀어야 할 색 텍스처가 있는지. (LitMaterial 이 덮어쓴다, 모형 파일의 그림을 값 그대로 올린 것, 엔진 안쪽)
	///
	/// # 돌려줌
	/// 있으면 true. (기본 false)
	//==============================================================================
	#[doc(hidden)]
	fn has_mesh_encoded_color_texture(&self) -> bool {
		false
	}

	//==============================================================================
	/// 재질이 지은 텍스처의 품질 다시 걸기. (LitMaterial 이 덮어쓴다, 메시 꼴 그리기 앞에 렌더러가 부른다, 엔진 안쪽)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	#[doc(hidden)]
	fn apply_mesh_texture_quality(&self, gl: &crate::GlContext) {
		let _ = gl;
	}

	//==============================================================================
	/// 재질 블록에 담지 못하는 재질의 유니폼 올리기. (원본 uploadMeshUniforms, 메시 꼴 몸 그리기마다 렌더러가 텍스처를 묶은 뒤 부른다, 셰이더를 든 재질이 덮어쓴다, 엔진 안쪽)
	/// - 렌더러가 쓰는 이름(빛, 그림자, 행렬)은 여기서 쓰지 않는다. (렌더러는 그 값을 기억해 두고 같으면 다시 올리지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 지금 쓰는 프로그램.
	//==============================================================================
	#[doc(hidden)]
	fn upload_mesh_uniforms(&self, gl: &crate::GlContext, shader_program: &crate::ShaderProgram) {
		let _ = (gl, shader_program);
	}

	//==============================================================================
	/// 같은 모형을 섞는 패스에 한 번 더 그릴 재질. (원본 readBlendedPassMaterial, 그리기 줄의 add_skinned_model 이 비치는 것으로 같이 담는다, SkinMaterial 의 머리카락이 덮어쓴다, 엔진 안쪽)
	///
	/// # 돌려줌
	/// 재질. (없으면 None, 바탕은 늘 None)
	//==============================================================================
	#[doc(hidden)]
	fn read_blended_pass_material(&self) -> Option<&dyn MeshMaterial> {
		None
	}

	//==============================================================================
	/// 표면 아래 흐림을 받는 재질인지. (원본 isSubsurfaceScattered, 셰이더가 ShaderPass::Subsurface 를 내는 재질이 덮어쓴다, 그리기 줄이 그 패스에 그릴 것을 고른다, 엔진 안쪽)
	///
	/// # 돌려줌
	/// 받으면 true. (바탕은 늘 false)
	//==============================================================================
	#[doc(hidden)]
	fn is_subsurface_scattered(&self) -> bool {
		false
	}

	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기. (원본 readLightBakeMaterial, LightBakeScene 이 부른다, 처음은 바탕색 흰색을 그대로 튕기는 면이다)
	/// - 게임이 넓힌 재질은 이 함수를 덮어써 조각이 바꾸는 색과 빛남을 굽기에도 전한다. (유니티 셰이더의 Meta 패스 자리)
	///
	/// # 돌려줌
	/// 굽는 값.
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		LightBakeMaterial::default()
	}
}

impl MaterialBase {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `chunks`: 이름과 셰이더 조각. (빈 글인 칸은 엔진의 빈 함수, 툰 밖의 재질은 ToonMaterialChunks::default())
	///
	/// # 돌려줌
	/// 새 재질 바탕. (번호는 재질마다 다르다, 그리기 차례 -1, 섞지 않음, 면 버리기 Back, 깊이 시험과 쓰기 켬, 깊이 비교 LessEqual, 스텐실 없음, 알파 시험 꺼짐, 키워드 없음, 그림자 드리움과 받음 켬, 간접광 Auto, 안개 받음 켬)
	//==============================================================================
	pub fn new(chunks: ToonMaterialChunks) -> MaterialBase {
		let sampler_count = read_sampler_count(&chunks.uniform_chunk);
		MaterialBase {
			id: NEXT_MATERIAL_ID.fetch_add(1, Ordering::Relaxed),
			version: Cell::new(0),
			chunks,
			render_queue: Cell::new(RENDER_QUEUE_FROM_SHADER),
			blend_mode: Cell::new(None),
			cull_mode: Cell::new(CullMode::Back),
			depth_test: Cell::new(true),
			depth_write: Cell::new(true),
			depth_compare: Cell::new(CompareFunction::LessEqual),
			stencil_state: Cell::new(None),
			alpha_cutoff: Cell::new(0.0),
			keyword_set: RefCell::new(BTreeSet::new()),
			keyword_mask_memo: Cell::new(None),
			casts_shadow: Cell::new(true),
			receives_shadow: Cell::new(true),
			receives_indirect: Cell::new(IndirectSource::Auto),
			receives_fog: Cell::new(true),
			sampler_count,
		}
	}

	//==============================================================================
	/// 셰이딩 모형마다의 처음 값 넣기. (원본 initializeDefaults, 담는 재질의 생성이 부른다, 바뀜 차례 번호를 올리지 않는다)
	//==============================================================================
	pub(crate) fn initialize_defaults(&self, cull_mode: CullMode, receives_fog: bool) {
		self.cull_mode.set(cull_mode);
		self.receives_fog.set(receives_fog);
	}

	//==============================================================================
	/// 같은 상태의 새 재질 바탕 만들기. (원본 copyMaterialBaseFrom, 새 번호, 바뀜 차례 번호 0, 사본을 만드는 재질이 부른다)
	//==============================================================================
	pub(crate) fn create_copy(&self) -> MaterialBase {
		let mut material_base = self.clone();
		material_base.id = NEXT_MATERIAL_ID.fetch_add(1, Ordering::Relaxed);
		material_base.version = Cell::new(0);
		material_base
	}

	//==============================================================================
	/// 다른 재질 바탕의 상태 베끼기. (번호와 셰이더 조각은 그대로, 바뀜 차례 번호는 올린다, 원본 재질의 값을 따라가는 사본이 다시 맞출 때 부른다)
	//==============================================================================
	pub(crate) fn copy_state_from(&self, source: &MaterialBase) {
		self.render_queue.set(source.render_queue.get());
		self.blend_mode.set(source.blend_mode.get());
		self.cull_mode.set(source.cull_mode.get());
		self.depth_test.set(source.depth_test.get());
		self.depth_write.set(source.depth_write.get());
		self.depth_compare.set(source.depth_compare.get());
		self.stencil_state.set(source.stencil_state.get());
		self.alpha_cutoff.set(source.alpha_cutoff.get());
		self.keyword_set.replace(source.keyword_set.borrow().clone());
		self.keyword_mask_memo.set(None);
		self.casts_shadow.set(source.casts_shadow.get());
		self.receives_shadow.set(source.receives_shadow.get());
		self.receives_indirect.set(source.receives_indirect.get());
		self.receives_fog.set(source.receives_fog.get());
		self.mark_changed();
	}

	//==============================================================================
	/// 값이 바뀜. (바뀜 차례 번호를 하나 올린다)
	//==============================================================================
	pub(crate) fn mark_changed(&self) {
		self.version.set(self.version.get().wrapping_add(1));
	}

	//==============================================================================
	/// 번호 반환. (재질마다 다르다, 1 부터)
	///
	/// # 돌려줌
	/// 재질 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 바뀜 차례 번호 반환. (생성 때 0, 값을 바꾸는 함수가 값을 바꿀 때마다 하나 커진다)
	/// - 렌더러가 재질 블록을 다시 올릴지 가를 때 쓴다. (지난번에 본 번호와 다르면 다시 올린다)
	///
	/// # 돌려줌
	/// 바뀜 차례 번호.
	///
	/// # 예제
	/// 같은 값을 두 번 넣으면 한 번만 바뀐다
	/// ```rust
	/// use vanilla::{ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks::default());
	/// material.get_material_base().set_alpha_cutoff(0.5);
	/// material.get_material_base().set_alpha_cutoff(0.5);
	/// assert_eq!(material.get_material_base().get_version(), 1);
	/// ```
	//==============================================================================
	pub fn get_version(&self) -> u32 {
		self.version.get()
	}

	//==============================================================================
	/// 이름 반환. (알림 글에 쓴다)
	///
	/// # 돌려줌
	/// 이름. (주지 않았으면 빈 글)
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.chunks.name
	}

	//==============================================================================
	/// 유니폼 조각 반환.
	///
	/// # 돌려줌
	/// 유니폼 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_uniform_chunk(&self) -> &str {
		&self.chunks.uniform_chunk
	}

	//==============================================================================
	/// 표면 조각 반환.
	///
	/// # 돌려줌
	/// 표면 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_surface_chunk(&self) -> &str {
		&self.chunks.surface_chunk
	}

	//==============================================================================
	/// 빛 조각 반환.
	///
	/// # 돌려줌
	/// 빛 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_light_chunk(&self) -> &str {
		&self.chunks.light_chunk
	}

	//==============================================================================
	/// 정점 조각 반환.
	///
	/// # 돌려줌
	/// 정점 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_vertex_chunk(&self) -> &str {
		&self.chunks.vertex_chunk
	}

	//==============================================================================
	/// 유니폼 조각이 선언한 샘플러 수. (원본 getSamplerCount, 렌더러가 몸 조각 셰이더의 샘플러 한도를 셀 때 쓴다, 툰은 TOON_MAXIMUM_SOLID_SAMPLERS)
	/// - 주석을 빼고 uniform 선언 가운데 형식이 sampler 인 것(sampler2D, samplerCube, isampler2D 같은 것)을 센다. 배열은 원소 수다.
	/// - 쓰지 않는 선언도 센다. (셰이더 컴파일러가 빼 줄지는 기기마다 달라 어느 기기에서나 같게 센다)
	///
	/// # 돌려줌
	/// 샘플러 수. (없으면 0)
	///
	/// # 예제
	/// 배열과 값 유니폼이 섞인 조각의 샘플러 세기
	/// ```rust
	/// use vanilla::{MaterialBase, ToonMaterialChunks};
	///
	/// let material_base = MaterialBase::new(ToonMaterialChunks { name: String::from("stripes"), uniform_chunk: String::from("uniform sampler2D stripeTexture;\nuniform sampler2D noiseTextures[2];\nuniform float stripeShift;\n"), ..ToonMaterialChunks::default() });
	/// assert_eq!(material_base.get_sampler_count(), 3);
	/// ```
	//==============================================================================
	pub fn get_sampler_count(&self) -> usize {
		self.sampler_count
	}

	//==============================================================================
	/// 그리기 차례 값 설정. (-1 이면 셰이딩 모형과 그리기 꼴이 정함)
	/// - 유니티 Material.renderQueue 와 같은 값이다. 배경 1000, 불투명 2000, 알파 시험 2450, 비치는 것 3000, 겹쳐 그리기 4000 꼴로 쓴다.
	/// - -1 ~ 5000 안으로 넣는다.
	///
	/// # 인자
	/// - `render_queue`: 그리기 차례 값.
	///
	/// # 예제
	/// 범위 밖의 값은 끝으로 넣는다
	/// ```rust
	/// use vanilla::{ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks::default());
	/// material.get_material_base().set_render_queue(9000);
	/// assert_eq!(material.get_material_base().get_render_queue(), 5000);
	/// ```
	//==============================================================================
	pub fn set_render_queue(&self, render_queue: i32) {
		let safe_render_queue = read_render_queue_value(render_queue);
		if safe_render_queue == self.render_queue.get() {
			return;
		}
		self.render_queue.set(safe_render_queue);
		self.mark_changed();
	}

	//==============================================================================
	/// 그리기 차례 값 반환.
	///
	/// # 돌려줌
	/// 그리기 차례 값. (-1 이면 셰이딩 모형과 그리기 꼴이 정함)
	//==============================================================================
	pub fn get_render_queue(&self) -> i32 {
		self.render_queue.get()
	}

	//==============================================================================
	/// 섞는 방식 설정. (None 이면 섞지 않음, 불투명)
	///
	/// # 인자
	/// - `blend_mode`: 섞는 방식.
	//==============================================================================
	pub fn set_blend_mode(&self, blend_mode: Option<ToonBlendMode>) {
		if blend_mode == self.blend_mode.get() {
			return;
		}
		self.blend_mode.set(blend_mode);
		self.mark_changed();
	}

	//==============================================================================
	/// 섞는 방식 반환.
	///
	/// # 돌려줌
	/// 섞는 방식. (섞지 않으면 None)
	//==============================================================================
	pub fn get_blend_mode(&self) -> Option<ToonBlendMode> {
		self.blend_mode.get()
	}

	//==============================================================================
	/// 면 버리기 설정.
	///
	/// # 인자
	/// - `cull_mode`: 면 버리기.
	//==============================================================================
	pub fn set_cull_mode(&self, cull_mode: CullMode) {
		if cull_mode == self.cull_mode.get() {
			return;
		}
		self.cull_mode.set(cull_mode);
		self.mark_changed();
	}

	//==============================================================================
	/// 면 버리기 반환.
	///
	/// # 돌려줌
	/// 면 버리기. (처음 값은 ToonMaterial 이 Back, Material 이 Off)
	//==============================================================================
	pub fn get_cull_mode(&self) -> CullMode {
		self.cull_mode.get()
	}

	//==============================================================================
	/// 깊이 시험 설정. (처음 true)
	///
	/// # 인자
	/// - `depth_test`: 깊이 시험을 할지.
	//==============================================================================
	pub fn set_depth_test(&self, depth_test: bool) {
		if depth_test == self.depth_test.get() {
			return;
		}
		self.depth_test.set(depth_test);
		self.mark_changed();
	}

	//==============================================================================
	/// 깊이 시험 반환.
	///
	/// # 돌려줌
	/// 깊이 시험을 하는지.
	//==============================================================================
	pub fn get_depth_test(&self) -> bool {
		self.depth_test.get()
	}

	//==============================================================================
	/// 깊이 쓰기 설정. (처음 true, 비치는 재질은 흔히 끈다)
	///
	/// # 인자
	/// - `depth_write`: 깊이를 쓸지.
	//==============================================================================
	pub fn set_depth_write(&self, depth_write: bool) {
		if depth_write == self.depth_write.get() {
			return;
		}
		self.depth_write.set(depth_write);
		self.mark_changed();
	}

	//==============================================================================
	/// 깊이 쓰기 반환.
	///
	/// # 돌려줌
	/// 깊이를 쓰는지.
	//==============================================================================
	pub fn get_depth_write(&self) -> bool {
		self.depth_write.get()
	}

	//==============================================================================
	/// 깊이 비교 설정. (처음 LessEqual)
	/// - 그리는 화소의 깊이를 판의 깊이와 견준다. Greater 는 가려진 자리만, Always 는 늘 그린다. (유니티 ZTest)
	/// - 깊이 시험을 끄면(set_depth_test(false)) 보지 않는다. 그림자 깊이 판과 선의 판에는 걸지 않는다.
	/// - ToonMaterial 도 렌더러가 읽는다. 그리기 꼴의 depth_compare 가 먼저다.
	///
	/// # 인자
	/// - `depth_compare`: 깊이 비교.
	///
	/// # 예제
	/// 가려진 자리에만 비치는 실루엣 재질
	/// ```rust
	/// use vanilla::{CompareFunction, ToonBlendMode, ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("silhouette"), ..ToonMaterialChunks::default() });
	/// let material_base = material.get_material_base();
	/// material_base.set_blend_mode(Some(ToonBlendMode::Alpha));
	/// material_base.set_depth_compare(CompareFunction::Greater);
	/// let version = material_base.get_version();
	/// material_base.set_depth_compare(CompareFunction::Greater);
	/// assert_eq!(material_base.get_depth_compare(), CompareFunction::Greater);
	/// assert_eq!(material_base.get_version(), version);
	/// ```
	//==============================================================================
	pub fn set_depth_compare(&self, depth_compare: CompareFunction) {
		if depth_compare == self.depth_compare.get() {
			return;
		}
		self.depth_compare.set(depth_compare);
		self.mark_changed();
	}

	//==============================================================================
	/// 깊이 비교 반환.
	///
	/// # 돌려줌
	/// 깊이 비교. (처음 LessEqual)
	//==============================================================================
	pub fn get_depth_compare(&self) -> CompareFunction {
		self.depth_compare.get()
	}

	//==============================================================================
	/// 스텐실 상태 설정. (처음 None, None 이면 스텐실을 견주지도 바꾸지도 않는다)
	/// - 몸과 바깥선 껍데기에 같이 걸린다. 그리기 꼴의 stencil_state 가 먼저다. 판에 스텐실이 있어야 한다. (StencilState 머리말)
	/// - ToonMaterial 도 렌더러가 읽는다. 유니티 재질의 _StencilRef, _StencilComp 칸과 같은 자리다.
	///
	/// # 인자
	/// - `stencil_state`: 스텐실 상태.
	///
	/// # 예제
	/// 그린 자리에 스텐실 7 을 남기는 재질
	/// ```rust
	/// use vanilla::{StencilOperation, StencilState, ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("portal"), ..ToonMaterialChunks::default() });
	/// material.get_material_base().set_stencil_state(Some(StencilState { reference: 7, pass_operation: StencilOperation::Replace, ..StencilState::default() }));
	/// assert_eq!(material.get_material_base().get_stencil_state().map(|stencil_state| stencil_state.reference), Some(7));
	/// material.get_material_base().set_stencil_state(None);
	/// ```
	//==============================================================================
	pub fn set_stencil_state(&self, stencil_state: Option<StencilState>) {
		if stencil_state == self.stencil_state.get() {
			return;
		}
		self.stencil_state.set(stencil_state);
		self.mark_changed();
	}

	//==============================================================================
	/// 스텐실 상태 반환.
	///
	/// # 돌려줌
	/// 스텐실 상태. (처음 None)
	//==============================================================================
	pub fn get_stencil_state(&self) -> Option<StencilState> {
		self.stencil_state.get()
	}

	//==============================================================================
	/// 알파 시험 문턱 설정. (0 이면 끔, 알파가 문턱보다 작은 조각을 버린다)
	/// - 0 ~ 1 안으로 넣는다. 수가 아니면(NaN) 0 이다. (유니티 _ALPHATEST_ON 과 _Cutoff, 언리얼 Masked 의 Opacity Mask Clip Value 자리)
	///
	/// # 인자
	/// - `alpha_cutoff`: 알파 시험 문턱. (0 ~ 1)
	//==============================================================================
	pub fn set_alpha_cutoff(&self, alpha_cutoff: f64) {
		let safe_alpha_cutoff = if alpha_cutoff.is_nan() { 0.0 } else { alpha_cutoff.clamp(0.0, 1.0) };
		if safe_alpha_cutoff == self.alpha_cutoff.get() {
			return;
		}
		self.alpha_cutoff.set(safe_alpha_cutoff);
		self.mark_changed();
	}

	//==============================================================================
	/// 알파 시험 문턱 반환.
	///
	/// # 돌려줌
	/// 알파 시험 문턱. (0 이면 끔)
	//==============================================================================
	pub fn get_alpha_cutoff(&self) -> f64 {
		self.alpha_cutoff.get()
	}

	//==============================================================================
	/// 재질 키워드 켜기. (셰이딩 모형의 셰이더 변형을 고르는 이름, 유니티 Material.EnableKeyword 와 같다)
	/// - 빈 글은 받지 않는다.
	///
	/// # 인자
	/// - `keyword`: 켤 키워드.
	///
	/// # 예제
	/// 키워드를 켜고 끄고 목록 읽기
	/// ```rust
	/// use vanilla::{ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks::default());
	/// let material_base = material.get_material_base();
	/// material_base.enable_keyword("normalMap");
	/// material_base.enable_keyword("alphaTest");
	/// material_base.disable_keyword("normalMap");
	/// assert_eq!(material_base.read_keyword_list(), vec![String::from("alphaTest")]);
	/// ```
	//==============================================================================
	pub fn enable_keyword(&self, keyword: &str) {
		if keyword.is_empty() || self.keyword_set.borrow().contains(keyword) {
			return;
		}
		self.keyword_set.borrow_mut().insert(String::from(keyword));
		self.keyword_mask_memo.set(None);
		self.mark_changed();
	}

	//==============================================================================
	/// 재질 키워드 끄기. (켜지 않은 키워드면 아무것도 하지 않는다)
	///
	/// # 인자
	/// - `keyword`: 끌 키워드.
	//==============================================================================
	pub fn disable_keyword(&self, keyword: &str) {
		if !self.keyword_set.borrow_mut().remove(keyword) {
			return;
		}
		self.keyword_mask_memo.set(None);
		self.mark_changed();
	}

	//==============================================================================
	/// 재질 키워드가 켜졌는지 반환.
	///
	/// # 인자
	/// - `keyword`: 볼 키워드.
	///
	/// # 돌려줌
	/// 켜졌으면 true.
	//==============================================================================
	pub fn is_keyword_enabled(&self, keyword: &str) -> bool {
		self.keyword_set.borrow().contains(keyword)
	}

	//==============================================================================
	/// 켠 키워드를 셰이더의 낱말로 옮긴 것 읽기. (키워드가 그대로면 앞서 옮긴 것, 그리기마다 이름을 견주지 않는다)
	///
	/// # 인자
	/// - `shader_id`: 셰이더의 번호.
	/// - `create_mask`: 처음이거나 다른 셰이더일 때 옮기는 함수.
	//==============================================================================
	pub(crate) fn read_keyword_mask(&self, shader_id: u32, create_mask: impl FnOnce() -> u32) -> u32 {
		if let Some((_, keyword_mask)) = self.keyword_mask_memo.get().filter(|(memo_shader_id, _)| *memo_shader_id == shader_id) {
			return keyword_mask;
		}
		let keyword_mask = create_mask();
		self.keyword_mask_memo.set(Some((shader_id, keyword_mask)));
		keyword_mask
	}

	//==============================================================================
	/// 켠 재질 키워드 목록 읽기. (이름 차례로 늘어놓은 새 목록)
	///
	/// # 돌려줌
	/// 켠 키워드. (없으면 빈 목록)
	//==============================================================================
	pub fn read_keyword_list(&self) -> Vec<String> {
		self.keyword_set.borrow().iter().cloned().collect()
	}

	//==============================================================================
	/// 그림자 드리움 설정. (처음 true)
	///
	/// # 인자
	/// - `casts_shadow`: 그림자 판에 그릴지.
	//==============================================================================
	pub fn set_casts_shadow(&self, casts_shadow: bool) {
		if casts_shadow == self.casts_shadow.get() {
			return;
		}
		self.casts_shadow.set(casts_shadow);
		self.mark_changed();
	}

	//==============================================================================
	/// 그림자 드리움 반환.
	///
	/// # 돌려줌
	/// 그림자 판에 그리는지.
	//==============================================================================
	pub fn get_casts_shadow(&self) -> bool {
		self.casts_shadow.get()
	}

	//==============================================================================
	/// 그림자 받음 설정. (처음 true)
	///
	/// # 인자
	/// - `receives_shadow`: 그림자를 받을지.
	//==============================================================================
	pub fn set_receives_shadow(&self, receives_shadow: bool) {
		if receives_shadow == self.receives_shadow.get() {
			return;
		}
		self.receives_shadow.set(receives_shadow);
		self.mark_changed();
	}

	//==============================================================================
	/// 그림자 받음 반환.
	///
	/// # 돌려줌
	/// 그림자를 받는지.
	//==============================================================================
	pub fn get_receives_shadow(&self) -> bool {
		self.receives_shadow.get()
	}

	//==============================================================================
	/// 간접광 받는 길 설정.
	///
	/// # 인자
	/// - `receives_indirect`: 간접광 받는 길.
	//==============================================================================
	pub fn set_receives_indirect(&self, receives_indirect: IndirectSource) {
		if receives_indirect == self.receives_indirect.get() {
			return;
		}
		self.receives_indirect.set(receives_indirect);
		self.mark_changed();
	}

	//==============================================================================
	/// 간접광 받는 길 반환.
	///
	/// # 돌려줌
	/// 간접광 받는 길. (처음 Auto)
	//==============================================================================
	pub fn get_receives_indirect(&self) -> IndirectSource {
		self.receives_indirect.get()
	}

	//==============================================================================
	/// 안개 받음 설정.
	///
	/// # 인자
	/// - `receives_fog`: 안개를 받을지.
	//==============================================================================
	pub fn set_receives_fog(&self, receives_fog: bool) {
		if receives_fog == self.receives_fog.get() {
			return;
		}
		self.receives_fog.set(receives_fog);
		self.mark_changed();
	}

	//==============================================================================
	/// 안개 받음 반환.
	///
	/// # 돌려줌
	/// 안개를 받는지. (처음 값은 Material 이 true, ToonMaterial 이 false)
	//==============================================================================
	pub fn get_receives_fog(&self) -> bool {
		self.receives_fog.get()
	}
}

//==============================================================================
/// 그리기 차례 값 맞추기. (원본 readRenderQueueValue, -1 ~ 5000 안으로, 재질의 set_render_queue 와 그리기 꼴의 render_queue 가 같이 쓴다)
//==============================================================================
pub(crate) fn read_render_queue_value(render_queue: i32) -> i32 {
	render_queue.clamp(RENDER_QUEUE_FROM_SHADER, RENDER_QUEUE_MAXIMUM)
}

//==============================================================================
/// GLSL 글의 sampler 유니폼 수 세기. (원본 readSamplerCount, MaterialBase::get_sampler_count)
/// - 원본 정규식과 같은 꼴을 읽는다: 블록 주석, 줄 주석을 빈칸으로 바꾼 뒤 `\buniform\s+(?:(?:lowp|mediump|highp)\s+)?(\w+)\s+([^;{]+);`.
///   형식이 `^[iu]?sampler` 로 시작하는 것만 세고, 선언자를 쉼표로 나눠 `[숫자]` 가 있으면 그 수, 없으면 하나.
//==============================================================================
fn read_sampler_count(source: &str) -> usize {
	let text = remove_line_comments(&remove_block_comments(source));
	let bytes = text.as_bytes();
	let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
	let is_space = |byte: u8| byte.is_ascii_whitespace() || byte == 0x0b;
	// 낱말(\w+) 끝 자리.
	let read_word_end = |start: usize| {
		let mut end = start;
		while end < bytes.len() && is_word(bytes[end]) {
			end += 1;
		}
		end
	};
	// 빈칸(\s+) 끝 자리. (빈칸이 없으면 start 그대로)
	let read_space_end = |start: usize| {
		let mut end = start;
		while end < bytes.len() && is_space(bytes[end]) {
			end += 1;
		}
		end
	};
	let mut count = 0;
	let mut position = 0;
	while let Some(found) = text[position..].find("uniform") {
		let start = position + found;
		position = start + 1;
		if start > 0 && is_word(bytes[start - 1]) {
			continue;
		}
		let mut cursor = read_space_end(start + "uniform".len());
		if cursor == start + "uniform".len() {
			continue;
		}
		// 정밀도는 있어도 되고 없어도 된다. (정밀도 뒤에 빈칸이 없으면 정밀도를 형식으로 본다)
		let precision_end = read_word_end(cursor);
		if matches!(&text[cursor..precision_end], "lowp" | "mediump" | "highp") {
			let after_precision = read_space_end(precision_end);
			if after_precision > precision_end && read_word_end(after_precision) > after_precision {
				cursor = after_precision;
			}
		}
		let type_end = read_word_end(cursor);
		if type_end == cursor {
			continue;
		}
		let declarator_start = read_space_end(type_end);
		if declarator_start == type_end {
			continue;
		}
		let Some(declarator_length) = text[declarator_start..].find([';', '{']) else {
			continue;
		};
		if declarator_length == 0 || bytes[declarator_start + declarator_length] == b'{' {
			continue;
		}
		let type_name = &text[cursor..type_end];
		position = declarator_start + declarator_length + 1;
		if !(type_name.starts_with("sampler") || type_name.starts_with("isampler") || type_name.starts_with("usampler")) {
			continue;
		}
		for declarator in text[declarator_start..declarator_start + declarator_length].split(',') {
			count += read_array_size(declarator).unwrap_or(1);
		}
	}
	count
}

//==============================================================================
/// 선언자의 배열 크기. (원본 /\[\s*(\d+)\s*\]/, 처음 맞는 것, 없으면 None)
//==============================================================================
fn read_array_size(declarator: &str) -> Option<usize> {
	let mut rest = declarator;
	while let Some(open) = rest.find('[') {
		let inside = &rest[open + 1..];
		let trimmed = inside.trim_start_matches(|character: char| character.is_ascii_whitespace() || character == '\u{b}');
		let digit_length = trimmed.bytes().take_while(|byte| byte.is_ascii_digit()).count();
		if digit_length > 0 && trimmed[digit_length..].trim_start_matches(|character: char| character.is_ascii_whitespace() || character == '\u{b}').starts_with(']') {
			return trimmed[..digit_length].parse().ok();
		}
		rest = inside;
	}
	None
}

//==============================================================================
/// 블록 주석을 빈칸 하나로. (원본 /\/\*[\s\S]*?\*\//g, 닫지 않은 주석은 그대로)
//==============================================================================
fn remove_block_comments(source: &str) -> String {
	let mut result = String::with_capacity(source.len());
	let mut rest = source;
	while let Some(open) = rest.find("/*") {
		let Some(close) = rest[open + 2..].find("*/") else {
			break;
		};
		result.push_str(&rest[..open]);
		result.push(' ');
		rest = &rest[open + 2 + close + 2..];
	}
	result.push_str(rest);
	result
}

//==============================================================================
/// 줄 주석을 빈칸 하나로. (원본 /\/\/[^\n]*/g, 줄바꿈은 남긴다)
//==============================================================================
fn remove_line_comments(source: &str) -> String {
	let mut result = String::with_capacity(source.len());
	let mut rest = source;
	while let Some(open) = rest.find("//") {
		result.push_str(&rest[..open]);
		result.push(' ');
		rest = &rest[open + 2..];
		rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
	}
	result.push_str(rest);
	result
}
