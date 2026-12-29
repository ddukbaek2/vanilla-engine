//==============================================================================
//! 셰이더. (vanilla.js graphics3d/shader.js)
//! - Shader: 셰이딩 모형 하나의 소스 짓기와 키워드 변형 규칙. (유니티 Shader, 고도 Shader 와 같은 자리)
//!   재질 키워드(shader_feature, 재질이 켜고 끔)와 장면 키워드(multi_compile, 렌더러가 빛과 그림자를 보고 켬)를 두 마스크로 나눠 든다.
//!   꺼진 키워드는 정의 차례(keyword_order)대로 셰이더가 글을 빼는 정의가 된다. 두 마스크가 모두 켠 것이 기본 변형이다.
//! - ShaderPass: 셰이더가 내는 패스. (유니티 LightMode 태그, forward, outline, shadow_caster, depth_normals, subsurface, meta)
//!   meta 는 라이트맵 굽기 패스 자리다. 이 판에서는 어느 셰이더도 내지 않는다.
//! - IndirectMode: 간접광 길. (장면 키워드 자리, 이 판은 반구(Hemisphere)만 있다, 셰이더가 갖추지 않은 길은 Hemisphere 로 내린다)
//! - ShaderLibrary: 이름으로 셰이더 찾기. (엔진 셰이더 "vanilla/toon", "vanilla/lit"(스킨 모형의 PBR), "vanilla/skin"(사람 피부의 스킨 모형 꼴), "vanilla/litMesh"(LitMaterial 의 메시 꼴), "vanilla/skinMesh"(SkinMaterial 의 메시 꼴), "vanilla/unlit"(UnlitMaterial), "vanilla/legacyLit"(LegacyLitMaterial)을 처음 찾을 때 넣는다)
//!   원본은 모듈을 읽을 때 넣고, 러스트는 처음 쓸 때 넣는다. GL 객체가 아니라 스레드마다 하나다(GL 컨텍스트가 도는 스레드).
//! - 프로그램 짓기와 캐시는 ShaderProgramCache 가 한다. 셰이더는 소스만 짓는다(GL 없이 부를 수 있다).
//!
//! # 예제
//! 툰 셰이더의 키워드 변형 소스 읽기
//! ```rust
//! use vanilla::{ShaderLibrary, ShaderPass, ShaderProgramRequest};
//!
//! let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
//! let material_keyword_mask = toon_shader.read_material_keyword_mask(&["baseTexture", "shadow"]).unwrap();
//! assert_eq!(material_keyword_mask, 33);
//! let sources = toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::Forward), material_keyword_mask: Some(material_keyword_mask), ..ShaderProgramRequest::default() }).unwrap();
//! assert!(sources.fragment_shader.contains("#define TOON_NO_MATCAP"));
//! assert!(toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::Meta), ..ShaderProgramRequest::default() }).is_none());
//! ```
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::graphics3d::materialbase::MaterialBase;
use crate::graphics3d::toon::toonmaterial::ToonInstanceLayout;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

//==============================================================================
/// 셰이더가 내는 패스. (원본 ShaderPass, 유니티 LightMode 태그와 같은 자리)
///
/// # 예제
/// 툰 셰이더가 내는 패스
/// ```rust
/// use vanilla::{ShaderLibrary, ShaderPass};
///
/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
/// assert!(toon_shader.has_pass(ShaderPass::Outline));
/// assert!(!toon_shader.has_pass(ShaderPass::Meta));
/// assert_eq!(ShaderPass::ShadowCaster.as_str(), "shadowCaster");
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderPass {
	/// 화면에 그리는 몸. (유니티 UniversalForward)
	Forward,
	/// 재질이 고르는 추가 패스. (툰 바깥선 껍데기, 유니티 툰 셰이더의 Outline 패스)
	Outline,
	/// 그림자 판에 드리우는 깊이. (유니티 ShadowCaster, 알파 시험은 요청의 is_alpha_tested)
	ShadowCaster,
	/// 가짜 그림자. (모형을 해가 나아가는 쪽으로 밀어 한 색으로 곱한다, 머리카락이 얼굴에 드리우는 그림자, lilToon 의 FakeShadow 셰이더)
	FakeShadow,
	/// 화면 공간 앞머리 그림자. (얼굴을 한 번 더 그리며 머리카락 깊이 판을 읽어 한 색으로 곱한다, DrawQueue3D::set_hair_shadow)
	HairShadow,
	/// 깊이와 노멀 판. (화면 공간 바깥선과 모서리 어둠이 읽는 판, 유니티 DepthNormals)
	DepthNormals,
	/// 라이트맵 굽기 패스. (재질의 알베도와 빛남을 라이트맵 UV 공간에 그린다, 유니티 Meta)
	Meta,
	/// 표면 아래 흐림. (재질의 확산 조도와 바탕색을 나눠 그린다, 후처리가 조도를 흐려 씬에 더한다, 유니티 HDRP 의 SSS 버퍼 자리)
	Subsurface,
}

impl ShaderPass {
	//==============================================================================
	/// 원본의 값 글. (원본 ShaderPass 의 값, 프로그램 캐시 열쇠와 알림 글)
	///
	/// # 돌려줌
	/// 원본의 값 글. ("forward", "outline", "shadowCaster", "fakeShadow", "hairShadow", "depthNormals", "meta", "subsurface")
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			ShaderPass::Forward => {
				"forward"
			}
			ShaderPass::Outline => {
				"outline"
			}
			ShaderPass::ShadowCaster => {
				"shadowCaster"
			}
			ShaderPass::FakeShadow => {
				"fakeShadow"
			}
			ShaderPass::HairShadow => {
				"hairShadow"
			}
			ShaderPass::DepthNormals => {
				"depthNormals"
			}
			ShaderPass::Meta => {
				"meta"
			}
			ShaderPass::Subsurface => {
				"subsurface"
			}
		}
	}
}

//==============================================================================
/// 간접광 길. (원본 IndirectMode, 장면 키워드 자리, 유니티의 바탕빛, 라이트 프로브, 라이트맵 키워드)
/// - 툰은 Hemisphere 만, 메시 꼴 Lit 은 모두 갖췄다. (툰의 다른 바탕빛은 ToonLightResponse 에서 고른다) 셰이더가 갖추지 않은 길을 고르면 Hemisphere 로 내린다. (Shader::read_indirect_mode)
///
/// # 예제
/// 갖추지 않은 길은 반구로 내림
/// ```rust
/// use vanilla::{IndirectMode, ShaderLibrary};
///
/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
/// assert_eq!(toon_shader.read_indirect_mode(IndirectMode::Lightmap), IndirectMode::Hemisphere);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IndirectMode {
	/// 하늘과 땅 반구. (처음 값, 지금 모든 셰이더가 갖춘 길)
	#[default]
	Hemisphere,
	/// 장면 바탕빛 SH. (유니티 Environment Lighting 의 Skybox 바탕빛)
	SphericalHarmonics,
	/// 물체마다 섞은 라이트 프로브 SH. (움직이는 물체)
	LightProbe,
	/// 구운 라이트맵. (정적 물체, 두 번째 UV)
	Lightmap,
	/// 방향 라이트맵. (빛 쪽을 함께 구워 노멀 맵이 간접광에도 걸린다)
	DirectionalLightmap,
}

//==============================================================================
/// 몸 조각 셰이더가 한 프로그램에서 쓸 수 있는 샘플러 수. (원본 SHADER_MAXIMUM_SAMPLERS)
/// - GL 3.3 의 GL_MAX_TEXTURE_IMAGE_UNITS 최솟값과 WebGL2 의 MAX_TEXTURE_IMAGE_UNITS 최솟값이 16 이다. 렌더러는 기기와 상관없이 이 값으로 센다.
///
/// # 예제
/// ```rust
/// use vanilla::{SHADER_MAXIMUM_SAMPLERS, TOON_MAXIMUM_SOLID_SAMPLERS};
///
/// assert_eq!(SHADER_MAXIMUM_SAMPLERS, 16);
/// assert_eq!(TOON_MAXIMUM_SOLID_SAMPLERS, SHADER_MAXIMUM_SAMPLERS);
/// ```
//==============================================================================
pub const SHADER_MAXIMUM_SAMPLERS: usize = 16;

/// 재질 낱말에서 키워드와 남긴 비트가 쓰는 비트 수. (비트 0 ~ 30, 원본 SHADER_MATERIAL_KEYWORD_BIT_COUNT, 원본의 32 비트 정수 연산과 같게 부호 칸 31 은 쓰지 않는다)
const SHADER_MATERIAL_KEYWORD_BIT_COUNT: u32 = 31;
/// 장면 낱말에서 키워드가 쓰는 비트 수. (비트 0 ~ 21, 원본 SHADER_SCENE_KEYWORD_BIT_COUNT)
pub(crate) const SHADER_SCENE_KEYWORD_BIT_COUNT: u32 = 22;
/// 변형 열쇠에서 재질 낱말에 곱하는 수. (2^22, 원본 SHADER_VARIANT_KEY_SCALE, 재질 낱말 31 비트와 곱해 2^53 안이라 원본의 수로도 정확하다)
pub(crate) const SHADER_VARIANT_KEY_SCALE: u64 = 4194304;
/// 변형 열쇠의 가장 큰 값. (2^53 - 1, 원본 Number.MAX_SAFE_INTEGER)
const SHADER_VARIANT_KEY_MAXIMUM: u64 = 9007199254740991;

//==============================================================================
/// 셰이더의 내장 샘플러 하나. (원본 Shader 설명의 samplerList 칸)
/// - keyword 키워드가 켜져 있으면 프로그램이 쓰고, requires 가 있으면 그 키워드도 켜져야 쓴다. (재질 키워드나 장면 키워드 어느 쪽이든)
/// - 여러 키워드가 쓰는 한 샘플러는 같은 이름의 칸을 키워드마다 둔다. 셀 때는 이름마다 한 번 센다. (셰이더에 한 번 선언되니)
///
/// # 예제
/// 키워드 둘이 다 켜져야 쓰는 샘플러 세기
/// ```rust
/// use vanilla::{Shader, ShaderDescription, ShaderSampler};
///
/// let sampler_list = [ShaderSampler { name: "detailTexture", keyword: "detail", requires: Some("normalMap") }];
/// let shader = Shader::new(ShaderDescription { name: "sample/detail", material_keyword_list: &["detail", "normalMap"], sampler_list: &sampler_list, ..ShaderDescription::default() });
/// assert_eq!(shader.read_sampler_count(shader.read_material_keyword_mask(&["detail"]).unwrap(), 0), 0);
/// assert_eq!(shader.read_sampler_count(shader.read_material_keyword_mask(&["detail", "normalMap"]).unwrap(), 0), 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ShaderSampler<'a> {
	/// 셰이더의 샘플러 이름.
	pub name: &'a str,
	/// 켜면 이 샘플러를 쓰는 키워드. (빈 글이면 늘 쓴다, 원본의 null)
	pub keyword: &'a str,
	/// 함께 켜져야 쓰는 키워드. (없으면 None)
	pub requires: Option<&'a str>,
}

//==============================================================================
/// 셰이더가 지은 패스 하나의 소스. (원본 readProgramSources 가 돌려주는 { vertexShader, fragmentShader, attributeLocationTable })
///
/// # 예제
/// 툰 그림자 깊이의 알파 시험 소스 받기
/// ```rust
/// use vanilla::{ShaderLibrary, ShaderPass, ShaderPassSources, ShaderProgramRequest};
///
/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
/// let sources: ShaderPassSources = toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() }).unwrap();
/// assert!(sources.fragment_shader.contains("discard"));
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ShaderPassSources {
	/// 정점 셰이더.
	pub vertex_shader: String,
	/// 조각 셰이더.
	pub fragment_shader: String,
	/// 어트리뷰트 이름과 자리. (비면 링크가 정한다)
	pub attribute_locations: Vec<(String, u32)>,
}

//==============================================================================
/// 소스를 지을 요청. (원본 readProgramSources 의 요청)
/// - material_keyword_mask, scene_keyword_mask 가 None 이면 모두 켠 기본 변형이다.
/// - color_space 가 None 이면 엔진의 색 공간이다.
///
/// # 예제
/// 바탕 텍스처와 그림자 받기만 켠 툰 몸의 소스 받기
/// ```rust
/// use vanilla::{ShaderLibrary, ShaderPass, ShaderProgramRequest};
///
/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
/// let material_keyword_mask = toon_shader.read_material_keyword_mask(&["baseTexture", "shadow"]).unwrap();
/// let request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), material_keyword_mask: Some(material_keyword_mask), ..ShaderProgramRequest::default() };
/// let sources = toon_shader.read_program_sources(&request).unwrap();
/// assert!(sources.fragment_shader.contains("#define TOON_NO_MATCAP"));
/// ```
//==============================================================================
#[derive(Clone, Copy, Default)]
pub struct ShaderProgramRequest<'a> {
	/// 지을 패스. (None 이거나 셰이더가 내지 않는 패스면 소스가 없다)
	pub pass: Option<ShaderPass>,
	/// 재질. (셰이더 조각, None 이면 빈 조각)
	pub material: Option<&'a MaterialBase>,
	/// 인스턴스 꼴. (None 이면 인스턴스 어트리뷰트 없음)
	pub instance_layout: Option<&'a ToonInstanceLayout>,
	/// 재질 키워드 마스크. (None 이면 모두 켬)
	pub material_keyword_mask: Option<u32>,
	/// 장면 키워드 마스크. (None 이면 모두 켬)
	pub scene_keyword_mask: Option<u32>,
	/// 모프 타깃을 넣은 정점 셰이더인지.
	pub is_morphed: bool,
	/// LOD 교차 페이드 디더를 넣은 조각 셰이더인지. (원본 isLodFaded, 툰은 몸, 바깥선, 그림자 깊이 조각 셰이더에 넣는다)
	pub is_lod_faded: bool,
	/// 모서리 어둠 몸인지.
	pub is_ambient_occlusion: bool,
	/// 알파 시험을 하는지. (shadow_caster 와 depth_normals 패스)
	pub is_alpha_tested: bool,
	/// 색 공간. (None 이면 엔진의 색 공간)
	pub color_space: Option<ColorSpace>,
	/// 간접광 길. (셰이더가 갖추지 않은 길은 Hemisphere 로 내린다)
	pub indirect_mode: IndirectMode,
}

/// 셰이더의 소스 짓기. (원본 Shader 설명의 composeSources, 키워드 마스크와 간접광 길을 푼 요청을 받는다, 모르는 패스면 None)
pub type ShaderComposeFunction = fn(&ShaderProgramRequest) -> Option<ShaderPassSources>;

//==============================================================================
/// 셰이더 설명. (원본 Shader 의 생성 인자)
/// - keyword_order 가 비면 재질 키워드 다음 장면 키워드 차례다.
/// - indirect_mode_list 가 비면 Hemisphere 하나다.
///
/// # 예제
/// 키워드와 패스만 적고 나머지는 기본으로 두기
/// ```rust
/// use vanilla::{IndirectMode, Shader, ShaderDescription, ShaderPass};
///
/// let shader = Shader::new(ShaderDescription { name: "sample/plain", pass_list: &[ShaderPass::Forward], material_keyword_list: &["tint"], scene_keyword_list: &["fog"], ..ShaderDescription::default() });
/// assert_eq!(shader.read_disabled_keyword_list(0, 0), vec!["tint", "fog"]);
/// assert_eq!(shader.get_indirect_mode_list(), &[IndirectMode::Hemisphere]);
/// ```
//==============================================================================
#[derive(Clone, Copy, Default)]
pub struct ShaderDescription<'a> {
	/// 이름. ("vanilla/toon" 꼴, ShaderLibrary 의 열쇠)
	pub name: &'a str,
	/// 내는 패스.
	pub pass_list: &'a [ShaderPass],
	/// 재질 키워드. (자리 i 가 남긴 비트를 건너뛴 i 번째 비트, 남긴 비트가 없으면 비트 i, 남긴 비트와 합쳐 31 개까지)
	pub material_keyword_list: &'a [&'a str],
	/// 장면 키워드. (자리 i 가 장면 키워드 마스크의 비트 i, 22 개까지)
	pub scene_keyword_list: &'a [&'a str],
	/// 재질 낱말에서 키워드에 주지 않을 비트. (원본 reservedMaterialKeywordMask, 기본 0, 렌더러가 프로그램 칸을 고르는 비트를 재질 낱말에 같이 둘 때, 비트 31 은 쓸 수 없다)
	pub reserved_material_keyword_mask: u32,
	/// 꺼진 키워드를 정의로 넣는 차례. (소스 글의 차례, 비면 재질 키워드 다음 장면 키워드, 담지 않은 키워드는 꺼져도 read_disabled_keyword_list 에 나오지 않는다. 켤 때만 소스에 글을 더하는 키워드는 빼 둔다)
	pub keyword_order: &'a [&'a str],
	/// 내장 샘플러. (키워드가 켜면 쓰는 것, 샘플러 한도 셈)
	pub sampler_list: &'a [ShaderSampler<'a>],
	/// 갖춘 간접광 길. (비면 Hemisphere 하나)
	pub indirect_mode_list: &'a [IndirectMode],
	/// 소스 짓기. (None 이면 어느 패스도 소스가 없다)
	pub compose_sources: Option<ShaderComposeFunction>,
}

/// 다음에 지을 셰이더 번호. (프로그램 캐시 열쇠의 셰이더 자리)
static NEXT_SHADER_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 내장 샘플러의 키워드 비트. (재질 비트, 장면 비트, 함께 켜질 재질 비트, 함께 켜질 장면 비트)
//==============================================================================
#[derive(Clone, Debug)]
struct SamplerBits {
	name: String,
	/// 키워드와 상관없이 늘 쓰는지. (설명의 keyword 가 빈 글)
	is_always_enabled: bool,
	material_bit: u32,
	scene_bit: u32,
	required_material_bit: u32,
	required_scene_bit: u32,
	/// 앞 칸에 같은 이름이 있는지. (수를 셀 때 이름을 다시 견주지 않으려고)
	is_name_repeated: bool,
}

//==============================================================================
/// 셰이더. (원본 Shader, 셰이딩 모형 하나의 소스 짓기와 키워드 변형 규칙)
/// - 재질 키워드는 재질이 켜고 끄는 것(유니티 shader_feature), 장면 키워드는 렌더러가 빛, 그림자, 간접광을 보고 켜는 것(유니티 multi_compile)이다.
/// - 두 마스크가 모두 켠 것이 기본 변형이다. 꺼진 키워드는 keyword_order 차례로 소스 짓기에 넘어간다. (read_disabled_keyword_list)
/// - 셰이더는 소스만 짓는다. 프로그램 짓기, 캐시, 비동기 짓기는 ShaderProgramCache 가 한다.
///
/// # 예제
/// 키워드 둘인 작은 셰이더를 짓고 등록하기
/// ```rust
/// use vanilla::{Shader, ShaderDescription, ShaderLibrary, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShaderSampler};
///
/// fn compose(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
/// 	let has_texture = request.material_keyword_mask.map(|mask| mask & 1 != 0).unwrap_or(true);
/// 	let define = if has_texture { "" } else { "#define NO_TEXTURE\n" };
/// 	let fragment_shader = format!("#version 300 es\n{}precision mediump float;\nout vec4 color;\nvoid main() {{ color = vec4(1.0); }}\n", define);
/// 	Some(ShaderPassSources { vertex_shader: String::from("#version 300 es\nvoid main() { gl_Position = vec4(0.0); }\n"), fragment_shader, attribute_locations: Vec::new() })
/// }
///
/// let shader = Shader::new(ShaderDescription { name: "sample/flat", pass_list: &[ShaderPass::Forward], material_keyword_list: &["texture"], scene_keyword_list: &["fog"], sampler_list: &[ShaderSampler { name: "baseTexture", keyword: "texture", requires: None }], compose_sources: Some(compose), ..ShaderDescription::default() });
/// assert_eq!(shader.read_sampler_count(1, 0), 1);
/// assert_eq!(shader.read_disabled_keyword_list(0, 1), vec!["texture"]);
/// let shader = ShaderLibrary::register(shader);
/// assert!(ShaderLibrary::find("sample/flat").is_some_and(|found| found.get_id() == shader.get_id()));
/// ```
//==============================================================================
pub struct Shader {
	id: u32,
	name: String,
	pass_list: Vec<ShaderPass>,
	material_keyword_list: Vec<String>,
	scene_keyword_list: Vec<String>,
	keyword_order: Vec<String>,
	sampler_list: Vec<SamplerBits>,
	indirect_mode_list: Vec<IndirectMode>,
	full_material_keyword_mask: u32,
	full_scene_keyword_mask: u32,
	/// 재질 키워드 자리마다의 비트. (남긴 비트를 건너뛴 차례)
	material_keyword_bits: Vec<u32>,
	/// 재질 낱말에서 키워드가 받지 않는 비트. (렌더러의 프로그램 칸 비트)
	reserved_material_keyword_mask: u32,
	compose_sources: Option<ShaderComposeFunction>,
}

impl Shader {
	//==============================================================================
	/// 셰이더 짓기. (원본 new Shader(description))
	/// - 재질 키워드가 남긴 비트를 뺀 31 비트에 담기지 않거나, 장면 키워드가 22 개를 넘거나, 비트 31 을 남기거나, 정의 차례나 샘플러에 모르는 키워드가 있으면 패닉한다. (원본은 던진다)
	/// - 재질 키워드는 남긴 비트(reserved_material_keyword_mask)를 건너뛰고 낮은 비트부터 차례로 받는다.
	///
	/// # 인자
	/// - `description`: 셰이더 설명. (이름, 패스, 키워드, 샘플러, 소스 짓기)
	///
	/// # 돌려줌
	/// 지은 셰이더. (ShaderLibrary::register 로 등록하면 이름으로 찾을 수 있다)
	//==============================================================================
	pub fn new(description: ShaderDescription) -> Shader {
		let name = String::from(description.name);
		let reserved_material_keyword_mask = description.reserved_material_keyword_mask;
		assert!(reserved_material_keyword_mask >> SHADER_MATERIAL_KEYWORD_BIT_COUNT == 0, "Shader {}: reserved material bits must be within bits 0 to {}", name, SHADER_MATERIAL_KEYWORD_BIT_COUNT - 1);
		let material_keyword_bits: Vec<u32> = (0..SHADER_MATERIAL_KEYWORD_BIT_COUNT).map(|bit_index| 1u32 << bit_index).filter(|bit| reserved_material_keyword_mask & bit == 0).take(description.material_keyword_list.len()).collect();
		assert!(material_keyword_bits.len() == description.material_keyword_list.len() && description.scene_keyword_list.len() <= SHADER_SCENE_KEYWORD_BIT_COUNT as usize, "Shader {}: keywords do not fit the words (material {}, free bits {}, scene {}, scene limit {})", name, description.material_keyword_list.len(), material_keyword_bits.len(), description.scene_keyword_list.len(), SHADER_SCENE_KEYWORD_BIT_COUNT);
		let material_keyword_list: Vec<String> = description.material_keyword_list.iter().map(|keyword| String::from(*keyword)).collect();
		let scene_keyword_list: Vec<String> = description.scene_keyword_list.iter().map(|keyword| String::from(*keyword)).collect();
		let keyword_order: Vec<String> = if description.keyword_order.is_empty() { material_keyword_list.iter().chain(scene_keyword_list.iter()).cloned().collect() } else { description.keyword_order.iter().map(|keyword| String::from(*keyword)).collect() };
		let full_material_keyword_mask = material_keyword_bits.iter().fold(0u32, |mask, bit| mask | bit);
		let full_scene_keyword_mask = if scene_keyword_list.is_empty() { 0 } else { (1u32 << scene_keyword_list.len()) - 1 };
		let mut shader = Shader {
			id: NEXT_SHADER_ID.fetch_add(1, Ordering::Relaxed),
			name,
			pass_list: description.pass_list.to_vec(),
			material_keyword_list,
			scene_keyword_list,
			keyword_order,
			sampler_list: Vec::new(),
			indirect_mode_list: if description.indirect_mode_list.is_empty() { vec![IndirectMode::Hemisphere] } else { description.indirect_mode_list.to_vec() },
			full_material_keyword_mask,
			full_scene_keyword_mask,
			material_keyword_bits,
			reserved_material_keyword_mask,
			compose_sources: description.compose_sources,
		};
		for keyword in shader.keyword_order.iter() {
			assert!(shader.read_material_keyword_bit(keyword) != 0 || shader.read_scene_keyword_bit(keyword) != 0, "Shader {}: unknown keyword {} in keyword order", shader.name, keyword);
		}
		shader.sampler_list = description.sampler_list.iter().enumerate().map(|(index, sampler)| SamplerBits {
			name: String::from(sampler.name),
			is_always_enabled: sampler.keyword.is_empty(),
			material_bit: shader.read_material_keyword_bit(sampler.keyword),
			scene_bit: shader.read_scene_keyword_bit(sampler.keyword),
			required_material_bit: sampler.requires.map(|requires| shader.read_material_keyword_bit(requires)).unwrap_or(0),
			required_scene_bit: sampler.requires.map(|requires| shader.read_scene_keyword_bit(requires)).unwrap_or(0),
			is_name_repeated: description.sampler_list[..index].iter().any(|previous| previous.name == sampler.name),
		}).collect();
		shader
	}

	//==============================================================================
	/// 번호. (셰이더마다 다르다, 프로그램 캐시 열쇠의 셰이더 자리)
	///
	/// # 돌려줌
	/// 1 부터 오르는 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 이름. ("vanilla/toon" 꼴)
	///
	/// # 돌려줌
	/// 이름. (ShaderLibrary 의 이름)
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 내는 패스.
	///
	/// # 돌려줌
	/// 내는 패스. (설명의 차례)
	//==============================================================================
	pub fn get_pass_list(&self) -> &[ShaderPass] {
		&self.pass_list
	}

	//==============================================================================
	/// 그 패스를 내는지.
	///
	/// # 인자
	/// - `pass`: 볼 패스.
	///
	/// # 돌려줌
	/// 내면 true.
	//==============================================================================
	pub fn has_pass(&self, pass: ShaderPass) -> bool {
		self.pass_list.contains(&pass)
	}

	//==============================================================================
	/// 재질 키워드. (자리 i 의 비트는 read_material_keyword_bit, 남긴 비트가 없으면 비트 i)
	///
	/// # 돌려줌
	/// 재질 키워드 이름. (설명의 차례)
	//==============================================================================
	pub fn get_material_keyword_list(&self) -> &[String] {
		&self.material_keyword_list
	}

	//==============================================================================
	/// 장면 키워드. (자리 i 가 비트 i)
	///
	/// # 돌려줌
	/// 장면 키워드 이름. (자리 i 가 마스크 비트 i)
	//==============================================================================
	pub fn get_scene_keyword_list(&self) -> &[String] {
		&self.scene_keyword_list
	}

	//==============================================================================
	/// 재질 키워드 하나의 비트. (모르는 이름이면 0)
	///
	/// # 인자
	/// - `name`: 키워드 이름.
	///
	/// # 돌려줌
	/// 비트. (모르는 이름이면 0)
	//==============================================================================
	pub fn read_material_keyword_bit(&self, name: &str) -> u32 {
		self.material_keyword_list.iter().position(|keyword| keyword == name).map(|index| self.material_keyword_bits[index]).unwrap_or(0)
	}

	//==============================================================================
	/// 장면 키워드 하나의 비트. (모르는 이름이면 0)
	///
	/// # 인자
	/// - `name`: 키워드 이름.
	///
	/// # 돌려줌
	/// 비트. (모르는 이름이면 0)
	//==============================================================================
	pub fn read_scene_keyword_bit(&self, name: &str) -> u32 {
		self.scene_keyword_list.iter().position(|keyword| keyword == name).map(|index| 1u32 << index).unwrap_or(0)
	}

	//==============================================================================
	/// 재질 키워드 이름들의 마스크. (모르는 이름이면 오류, 원본은 던진다)
	///
	/// # 인자
	/// - `name_list`: 켤 키워드 이름.
	///
	/// # 돌려줌
	/// 마스크. (모르는 이름이 있으면 오류 글)
	//==============================================================================
	pub fn read_material_keyword_mask(&self, name_list: &[&str]) -> Result<u32, String> {
		let mut mask = 0;
		for name in name_list {
			let bit = self.read_material_keyword_bit(name);
			if bit == 0 {
				return Err(format!("Shader {}: 모르는 재질 키워드 {} ({})", self.name, name, self.material_keyword_list.join(", ")));
			}
			mask |= bit;
		}
		Ok(mask)
	}

	//==============================================================================
	/// 장면 키워드 이름들의 마스크. (모르는 이름이면 오류, 원본은 던진다)
	///
	/// # 인자
	/// - `name_list`: 켤 키워드 이름.
	///
	/// # 돌려줌
	/// 마스크. (모르는 이름이 있으면 오류 글)
	//==============================================================================
	pub fn read_scene_keyword_mask(&self, name_list: &[&str]) -> Result<u32, String> {
		let mut mask = 0;
		for name in name_list {
			let bit = self.read_scene_keyword_bit(name);
			if bit == 0 {
				return Err(format!("Shader {}: 모르는 장면 키워드 {} ({})", self.name, name, self.scene_keyword_list.join(", ")));
			}
			mask |= bit;
		}
		Ok(mask)
	}

	//==============================================================================
	/// 모든 재질 키워드를 켠 마스크.
	///
	/// # 돌려줌
	/// 마스크. (키워드가 없으면 0)
	//==============================================================================
	pub fn get_full_material_keyword_mask(&self) -> u32 {
		self.full_material_keyword_mask
	}

	//==============================================================================
	/// 모든 장면 키워드를 켠 마스크.
	///
	/// # 돌려줌
	/// 마스크. (키워드가 없으면 0)
	//==============================================================================
	pub fn get_full_scene_keyword_mask(&self) -> u32 {
		self.full_scene_keyword_mask
	}

	//==============================================================================
	/// 두 마스크가 모든 키워드를 켰는지. (그렇면 기본 변형, 키워드 밖 비트는 보지 않는다)
	///
	/// # 인자
	/// - `material_keyword_mask`: 재질 키워드 마스크.
	/// - `scene_keyword_mask`: 장면 키워드 마스크.
	///
	/// # 돌려줌
	/// 모두 켰으면 true.
	//==============================================================================
	pub fn is_full_keyword_mask(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> bool {
		material_keyword_mask & self.full_material_keyword_mask == self.full_material_keyword_mask && scene_keyword_mask & self.full_scene_keyword_mask == self.full_scene_keyword_mask
	}

	//==============================================================================
	/// 재질 낱말에서 키워드에 주지 않은 비트. (원본 getReservedMaterialKeywordMask, 생성 때 받은 reserved_material_keyword_mask)
	///
	/// # 돌려줌
	/// 남긴 비트. (없으면 0)
	//==============================================================================
	pub fn get_reserved_material_keyword_mask(&self) -> u32 {
		self.reserved_material_keyword_mask
	}

	//==============================================================================
	/// 두 낱말을 변형 하나의 열쇠로 엮기. (원본 Shader.readVariantKey, 재질 낱말 x 4194304 + 장면 낱말, 2^53 안의 정수)
	/// - 재질 낱말은 비트 31 개, 장면 낱말은 비트 22 개 안이어야 되풀 수 있다. 렌더러의 변형 열쇠와 품질 항목 ToonFeatureMask 의 값이 이 꼴이다.
	///
	/// # 인자
	/// - `material_keyword_mask`: 재질 낱말. (비트 31 개 안)
	/// - `scene_keyword_mask`: 장면 낱말. (비트 22 개 안)
	///
	/// # 돌려줌
	/// 열쇠.
	///
	/// # 예제
	/// 툰 몸 변형의 두 낱말을 열쇠로 엮고 되풀기
	/// ```rust
	/// use vanilla::{Shader, ShaderLibrary};
	///
	/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
	/// let material_keyword_mask = toon_shader.read_material_keyword_mask(&["baseTexture", "shadow"]).unwrap();
	/// let scene_keyword_mask = toon_shader.read_scene_keyword_mask(&["rim"]).unwrap();
	/// let variant_key = Shader::read_variant_key(material_keyword_mask, scene_keyword_mask);
	/// assert_eq!(variant_key, 33 * 4194304 + 4);
	/// assert_eq!(Shader::read_variant_keyword_masks(variant_key), (material_keyword_mask, scene_keyword_mask));
	/// ```
	//==============================================================================
	pub fn read_variant_key(material_keyword_mask: u32, scene_keyword_mask: u32) -> u64 {
		material_keyword_mask as u64 * SHADER_VARIANT_KEY_SCALE + scene_keyword_mask as u64
	}

	//==============================================================================
	/// 변형 열쇠를 두 낱말로 되풀기. (원본 Shader.readVariantKeywordMasks, read_variant_key 의 거꾸로, 2^53 - 1 을 넘으면 두 낱말 0)
	///
	/// # 인자
	/// - `variant_key`: read_variant_key 의 열쇠.
	///
	/// # 돌려줌
	/// (재질 낱말, 장면 낱말).
	//==============================================================================
	pub fn read_variant_keyword_masks(variant_key: u64) -> (u32, u32) {
		if variant_key > SHADER_VARIANT_KEY_MAXIMUM {
			return (0, 0);
		}
		((variant_key / SHADER_VARIANT_KEY_SCALE) as u32, (variant_key % SHADER_VARIANT_KEY_SCALE) as u32)
	}

	//==============================================================================
	/// 두 마스크에서 꺼진 키워드. (keyword_order 차례, 소스 짓기가 정의로 넣는 차례)
	///
	/// # 인자
	/// - `material_keyword_mask`: 재질 키워드 마스크.
	/// - `scene_keyword_mask`: 장면 키워드 마스크.
	///
	/// # 돌려줌
	/// 꺼진 키워드 이름.
	//==============================================================================
	pub fn read_disabled_keyword_list(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> Vec<&str> {
		self.keyword_order.iter().filter(|keyword| {
			let scene_bit = self.read_scene_keyword_bit(keyword);
			let is_enabled = if scene_bit != 0 { scene_keyword_mask & scene_bit != 0 } else { material_keyword_mask & self.read_material_keyword_bit(keyword) != 0 };
			!is_enabled
		}).map(|keyword| keyword.as_str()).collect()
	}

	//==============================================================================
	/// 내장 샘플러가 두 마스크에서 쓰이는지.
	//==============================================================================
	fn is_sampler_used(sampler: &SamplerBits, material_keyword_mask: u32, scene_keyword_mask: u32) -> bool {
		(sampler.is_always_enabled || material_keyword_mask & sampler.material_bit != 0 || scene_keyword_mask & sampler.scene_bit != 0) && material_keyword_mask & sampler.required_material_bit == sampler.required_material_bit && scene_keyword_mask & sampler.required_scene_bit == sampler.required_scene_bit
	}

	//==============================================================================
	/// 두 마스크가 쓰는 내장 샘플러 이름. (설명의 차례, 알림 글, 같은 이름은 한 번)
	///
	/// # 인자
	/// - `material_keyword_mask`: 재질 키워드 마스크.
	/// - `scene_keyword_mask`: 장면 키워드 마스크.
	///
	/// # 돌려줌
	/// 셰이더의 샘플러 이름.
	//==============================================================================
	pub fn read_sampler_name_list(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> Vec<&str> {
		let mut name_list: Vec<&str> = Vec::new();
		for sampler in self.sampler_list.iter() {
			if Shader::is_sampler_used(sampler, material_keyword_mask, scene_keyword_mask) && !name_list.contains(&sampler.name.as_str()) {
				name_list.push(sampler.name.as_str());
			}
		}
		name_list
	}

	//==============================================================================
	/// 두 마스크가 쓰는 내장 샘플러 수. (재질 텍스처는 빼고, SHADER_MAXIMUM_SAMPLERS 와 견준다, 같은 이름은 한 번 센다)
	///
	/// # 인자
	/// - `material_keyword_mask`: 재질 키워드 마스크.
	/// - `scene_keyword_mask`: 장면 키워드 마스크.
	///
	/// # 돌려줌
	/// 내장 샘플러 수.
	//==============================================================================
	pub fn read_sampler_count(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> usize {
		// 그리기마다 부르니 목록을 짓지 않고 센다. (앞 칸에 같은 이름이 이미 쓰였으면 세지 않는다)
		self.sampler_list.iter().enumerate().filter(|(index, sampler)| {
			Shader::is_sampler_used(sampler, material_keyword_mask, scene_keyword_mask) && !(sampler.is_name_repeated && self.sampler_list[..*index].iter().any(|previous| previous.name == sampler.name && Shader::is_sampler_used(previous, material_keyword_mask, scene_keyword_mask)))
		}).count()
	}

	//==============================================================================
	/// 갖춘 간접광 길.
	///
	/// # 돌려줌
	/// 갖춘 간접광 길. (설명의 차례)
	//==============================================================================
	pub fn get_indirect_mode_list(&self) -> &[IndirectMode] {
		&self.indirect_mode_list
	}

	//==============================================================================
	/// 그릴 간접광 길. (갖춘 길이면 그대로, 아니면 Hemisphere)
	///
	/// # 인자
	/// - `indirect_mode`: 렌더러가 고른 간접광 길.
	///
	/// # 돌려줌
	/// 셰이더가 그릴 간접광 길.
	//==============================================================================
	pub fn read_indirect_mode(&self, indirect_mode: IndirectMode) -> IndirectMode {
		if self.indirect_mode_list.contains(&indirect_mode) { indirect_mode } else { IndirectMode::Hemisphere }
	}

	//==============================================================================
	/// 패스 하나의 소스. (원본 readProgramSources, 셰이더가 그 패스를 내지 않으면 None, GL 없이 부를 수 있다)
	/// - 간접광 길은 갖춘 길로 내려 소스 짓기에 넘긴다.
	///
	/// # 인자
	/// - `request`: 소스 요청. (패스, 재질, 인스턴스 꼴, 키워드 마스크)
	///
	/// # 돌려줌
	/// 정점 셰이더, 조각 셰이더, 어트리뷰트 자리. (패스를 내지 않으면 None)
	//==============================================================================
	pub fn read_program_sources(&self, request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
		let pass = request.pass?;
		if !self.has_pass(pass) {
			return None;
		}
		let compose_sources = self.compose_sources?;
		let resolved_request = ShaderProgramRequest { indirect_mode: self.read_indirect_mode(request.indirect_mode), ..*request };
		compose_sources(&resolved_request)
	}
}

thread_local! {
	/// 등록한 셰이더. (등록 차례)
	static SHADER_TABLE: RefCell<Vec<Rc<Shader>>> = const { RefCell::new(Vec::new()) };
	/// 엔진 셰이더를 넣었는지.
	static IS_BUILTIN_REGISTERED: Cell<bool> = const { Cell::new(false) };
}

//==============================================================================
/// 이어 붙일 재질의 셰이더 조각 읽기. (없거나 비었으면 처음 글)
/// - 줄바꿈 없이 끝난 조각은 줄을 닫아 준다. 바로 뒤에 붙는 글이 #ifdef 로 시작하거나 조각이 // 주석으로 끝나면 셰이더가 지어지지 않는다.
//==============================================================================
pub(crate) fn read_material_chunk(chunk: Option<&str>, fallback: &str) -> String {
	match chunk {
		Some(chunk) if !chunk.is_empty() => {
			if chunk.ends_with('\n') { String::from(chunk) } else { format!("{}\n", chunk) }
		}
		_ => {
			String::from(fallback)
		}
	}
}

//==============================================================================
/// 이름으로 셰이더 찾기. (원본 ShaderLibrary, 엔진 셰이더 "vanilla/toon", "vanilla/lit", "vanilla/skin", "vanilla/litMesh", "vanilla/unlit", "vanilla/legacyLit" 은 처음 쓸 때 넣는다)
/// - 같은 이름을 다시 넣으면 새 것으로 바뀐다. (이미 짓은 렌더러는 그대로 자기 셰이더를 쓴다)
///
/// # 예제
/// 엔진 셰이더 이름
/// ```rust
/// use vanilla::ShaderLibrary;
///
/// let name_list = ShaderLibrary::read_name_list();
/// for name in ["vanilla/toon", "vanilla/lit", "vanilla/skin", "vanilla/litMesh", "vanilla/unlit", "vanilla/legacyLit"] {
/// 	assert!(name_list.iter().any(|registered| registered == name));
/// }
/// assert!(ShaderLibrary::find("vanilla/unknown").is_none());
/// ```
//==============================================================================
pub struct ShaderLibrary;

impl ShaderLibrary {
	//==============================================================================
	/// 엔진 셰이더 넣기. (처음 한 번)
	//==============================================================================
	fn ensure_builtin_shaders() {
		if IS_BUILTIN_REGISTERED.with(|flag| flag.replace(true)) {
			return;
		}
		for shader in [crate::graphics3d::toon::toonrenderer::read_toon_shader(), crate::graphics3d::litshader::read_lit_shader(), crate::graphics3d::skinshader::read_skin_shader(), crate::graphics3d::meshshaders::read_lit_mesh_shader(), crate::graphics3d::meshshaders::read_skin_mesh_shader(), crate::graphics3d::meshshaders::read_unlit_shader(), crate::graphics3d::meshshaders::read_legacy_lit_shader()] {
			ShaderLibrary::insert(shader);
		}
	}

	//==============================================================================
	/// 표에 넣기. (같은 이름은 바꾼다)
	//==============================================================================
	fn insert(shader: Rc<Shader>) {
		SHADER_TABLE.with(|table| {
			let mut table = table.borrow_mut();
			if let Some(index) = table.iter().position(|registered| registered.get_name() == shader.get_name()) {
				table[index] = shader;
			}
			else {
				table.push(shader);
			}
		});
	}

	//==============================================================================
	/// 셰이더 넣기. (원본 register, 같은 이름은 바꾼다, 넣은 셰이더를 돌려준다)
	///
	/// # 인자
	/// - `shader`: 등록할 셰이더.
	///
	/// # 돌려줌
	/// 등록한 셰이더. (라이브러리와 나눠 쥔다)
	//==============================================================================
	pub fn register(shader: Shader) -> Rc<Shader> {
		ShaderLibrary::ensure_builtin_shaders();
		let shader = Rc::new(shader);
		ShaderLibrary::insert(Rc::clone(&shader));
		shader
	}

	//==============================================================================
	/// 이름으로 찾기. (원본 find, 없으면 None)
	///
	/// # 인자
	/// - `name`: 셰이더 이름.
	///
	/// # 돌려줌
	/// 셰이더. (없으면 None)
	//==============================================================================
	pub fn find(name: &str) -> Option<Rc<Shader>> {
		ShaderLibrary::ensure_builtin_shaders();
		SHADER_TABLE.with(|table| table.borrow().iter().find(|shader| shader.get_name() == name).cloned())
	}

	//==============================================================================
	/// 넣은 셰이더 이름. (원본 readNameList, 넣은 차례)
	///
	/// # 돌려줌
	/// 등록한 차례의 이름.
	//==============================================================================
	pub fn read_name_list() -> Vec<String> {
		ShaderLibrary::ensure_builtin_shaders();
		SHADER_TABLE.with(|table| table.borrow().iter().map(|shader| String::from(shader.get_name())).collect())
	}
}

//==============================================================================
// 셰이더 키워드 낱말 시험. (원본 tests/graphics3d/shaderkeywordword.test.mjs 와 같은 값)
// - 재질 낱말의 남긴 비트(툰의 LOD 교차 페이드 14, 모프 30)를 키워드가 건너뛰는지, 지금 툰 그리기 갈래 24 개가 비트 0 ~ 13, 15 ~ 24 인지 본다. (더하는 갈래 shadeGrade, maximumBrightness, vertexShade, sunOverride, rampRowControl, matcapTransform, matcapNormalTexture, hatching, parallax, emissionAnimation 이 14 를 건너뜀)
// - 재질 낱말 31 비트, 장면 낱말 22 비트가 차면 셰이더를 지을 때 패닉하는지, 두 낱말을 엮은 변형 열쇠가 가장 큰 값까지 되풀리는지 본다.
//==============================================================================
#[cfg(test)]
mod keyword_word_tests {
	use super::*;
	use crate::graphics3d::toon::toonrenderer::ToonRenderer;
	use std::collections::HashSet;

	const LOD_FADE_BIT: u32 = 16384;
	const MORPH_BIT: u32 = 1073741824;

	// 소스를 내지 않는 셰이더 짓기. (이름 material0.., scene0..)
	fn create_shader(material_count: usize, scene_count: usize, reserved_mask: u32) -> Shader {
		let material_names: Vec<String> = (0..material_count).map(|index| format!("material{}", index)).collect();
		let scene_names: Vec<String> = (0..scene_count).map(|index| format!("scene{}", index)).collect();
		let material_list: Vec<&str> = material_names.iter().map(|name| name.as_str()).collect();
		let scene_list: Vec<&str> = scene_names.iter().map(|name| name.as_str()).collect();
		Shader::new(ShaderDescription { name: "test/keywordword", pass_list: &[ShaderPass::Forward], material_keyword_list: &material_list, scene_keyword_list: &scene_list, reserved_material_keyword_mask: reserved_mask, ..ShaderDescription::default() })
	}

	//==============================================================================
	/// 그 키워드 수와 남긴 비트로 셰이더를 지으면 패닉하는지.
	//==============================================================================
	fn is_panicked(material_count: usize, scene_count: usize, reserved_mask: u32) -> bool {
		std::panic::catch_unwind(|| {
			create_shader(material_count, scene_count, reserved_mask);
		}).is_err()
	}

	//==============================================================================
	/// 키워드 낱말의 한도와 남긴 비트. (재질 31 비트, 장면 22 비트, 비트 31 은 남길 수 없음)
	//==============================================================================
	#[test]
	fn keyword_words() {
		// 1. 툰 셰이더: 앞 그리기 갈래 14 개는 비트 0 ~ 13 그대로, 더하는 갈래 열다섯은 남긴 비트 14 를 건너뛴 15 ~ 29. 남긴 비트는 LOD 교차 페이드와 모프.
		let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
		let toon_draw_list = toon_shader.get_material_keyword_list().to_vec();
		assert_eq!(toon_draw_list.len(), 29);
		for (index, name) in toon_draw_list.iter().take(14).enumerate() {
			assert_eq!(toon_shader.read_material_keyword_bit(name), 1u32 << index, "{}", name);
		}
		assert_eq!(toon_draw_list[14..].join(","), "shadeGrade,maximumBrightness,vertexShade,sunOverride,rampRowControl,matcapTransform,matcapNormalTexture,hatching,parallax,emissionAnimation,dissolve,characterShadow,shadowExtinction,surfaceCoverage,uvMotion");
		assert_eq!(toon_shader.read_material_keyword_bit("shadeGrade"), 32768);
		assert_eq!(toon_shader.read_material_keyword_bit("maximumBrightness"), 65536);
		assert_eq!(toon_shader.read_material_keyword_bit("vertexShade"), 131072);
		assert_eq!(toon_shader.read_material_keyword_bit("sunOverride"), 262144);
		assert_eq!(toon_shader.read_material_keyword_bit("rampRowControl"), 524288);
		assert_eq!(toon_shader.read_material_keyword_bit("matcapTransform"), 1048576);
		assert_eq!(toon_shader.read_material_keyword_bit("matcapNormalTexture"), 2097152);
		assert_eq!(toon_shader.read_material_keyword_bit("hatching"), 4194304);
		assert_eq!(toon_shader.read_material_keyword_bit("parallax"), 8388608);
		assert_eq!(toon_shader.read_material_keyword_bit("emissionAnimation"), 16777216);
		assert_eq!(toon_shader.read_material_keyword_bit("dissolve"), 33554432);
		assert_eq!(toon_shader.read_material_keyword_bit("characterShadow"), 67108864);
		assert_eq!(toon_shader.read_material_keyword_bit("shadowExtinction"), 134217728);
		assert_eq!(toon_shader.read_material_keyword_bit("surfaceCoverage"), 268435456);
		assert_eq!(toon_shader.read_material_keyword_bit("uvMotion"), 536870912);
		assert_eq!(toon_shader.get_full_material_keyword_mask(), 16383 + 32768 + 65536 + 131072 + 262144 + 524288 + 1048576 + 2097152 + 4194304 + 8388608 + 16777216 + 33554432 + 67108864 + 134217728 + 268435456 + 536870912);
		// 툰 빛 갈래 22 개는 비트 0 ~ 21. (더하는 갈래 rampRows 12, specularRamp 13, rimShade 14, backlight 15, environmentDiffuse 16, lightProbeDiffuse 17, lightmapDiffuse 18, lightmapDirection 19, ambientOcclusionColor 20, rimLift 21)
		assert_eq!(toon_shader.get_scene_keyword_list()[12..].join(","), "rampRows,specularRamp,rimShade,backlight,environmentDiffuse,lightProbeDiffuse,lightmapDiffuse,lightmapDirection,ambientOcclusionColor,rimLift");
		assert_eq!(toon_shader.read_scene_keyword_bit("rampRows"), 4096);
		assert_eq!(toon_shader.read_scene_keyword_bit("specularRamp"), 8192);
		assert_eq!(toon_shader.read_scene_keyword_bit("rimShade"), 16384);
		assert_eq!(toon_shader.read_scene_keyword_bit("backlight"), 32768);
		assert_eq!(toon_shader.read_scene_keyword_bit("environmentDiffuse"), 65536);
		assert_eq!(toon_shader.read_scene_keyword_bit("lightProbeDiffuse"), 131072);
		assert_eq!(toon_shader.read_scene_keyword_bit("lightmapDiffuse"), 262144);
		assert_eq!(toon_shader.read_scene_keyword_bit("lightmapDirection"), 524288);
		assert_eq!(toon_shader.read_scene_keyword_bit("ambientOcclusionColor"), 1048576);
		assert_eq!(toon_shader.read_scene_keyword_bit("rimLift"), 2097152);
		assert_eq!(toon_shader.get_full_scene_keyword_mask(), 4194303);
		assert_eq!(toon_shader.get_reserved_material_keyword_mask(), LOD_FADE_BIT + MORPH_BIT);
		// 같은 이름의 샘플러 칸은 한 번 센다. (컨트롤 텍스처를 머리카락 이동과 램프 줄 고르기가 같이 쓴다)
		assert_eq!(toon_shader.read_sampler_count(u32::MAX, u32::MAX), 18);
		assert_eq!(toon_shader.read_sampler_name_list(u32::MAX, u32::MAX).iter().filter(|name| **name == "controlTexture").count(), 1);
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_bit("rampRowControl"), toon_shader.read_scene_keyword_bit("rampRows")), 1);
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_bit("rampRowControl"), 0), 0);
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_bit("matcapNormalTexture"), 0), 0);
		assert_eq!(toon_shader.read_sampler_name_list(toon_shader.read_material_keyword_bit("matcap") | toon_shader.read_material_keyword_bit("matcapNormalTexture"), 0).join(","), "matcapTexture,matcapNormalTexture");
		// 해칭 무늬와 시차의 컨트롤 텍스처, 시차와 머리카락 이동은 컨트롤 텍스처 하나, 빛남 애니메이션은 샘플러를 더하지 않음.
		assert_eq!(toon_shader.read_sampler_name_list(toon_shader.read_material_keyword_bit("hatching") | toon_shader.read_material_keyword_bit("parallax"), 0).join(","), "hatchingTexture,controlTexture");
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_bit("parallax") | toon_shader.read_material_keyword_bit("hairShiftTexture") | toon_shader.read_material_keyword_bit("hairHighlight"), 0), 1);
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_bit("emissionAnimation"), 0), 0);
		// 캐릭터 그림자 칸과 그림자 꿰뚫음은 해 그림자 샘플러 하나를 같이 쓴다.
		assert_eq!(toon_shader.read_sampler_count(toon_shader.read_material_keyword_mask(&["shadow", "characterShadow", "shadowExtinction"]).unwrap(), 0), 1);
		// 디졸브와 시차는 컨트롤 텍스처 하나.
		assert_eq!(toon_shader.read_sampler_name_list(toon_shader.read_material_keyword_bit("dissolve") | toon_shader.read_material_keyword_bit("parallax"), 0).join(","), "controlTexture");

		// 2. 남긴 비트를 건너뛴 자리: 키워드 29 개면 비트 0 ~ 13, 15 ~ 29 를 받는다.
		let wide_shader = create_shader(29, 22, LOD_FADE_BIT | MORPH_BIT);
		assert_eq!(wide_shader.read_material_keyword_bit("material13"), 8192);
		assert_eq!(wide_shader.read_material_keyword_bit("material14"), 32768);
		assert_eq!(wide_shader.read_material_keyword_bit("material28"), 536870912);
		assert_eq!(wide_shader.get_full_material_keyword_mask(), 0x7fff_ffff - LOD_FADE_BIT - MORPH_BIT);
		assert_eq!(wide_shader.get_full_material_keyword_mask() & (LOD_FADE_BIT | MORPH_BIT), 0);
		assert_eq!(wide_shader.read_scene_keyword_bit("scene21"), 2097152);
		assert_eq!(wide_shader.read_disabled_keyword_list(wide_shader.get_full_material_keyword_mask() & !32768, u32::MAX), vec!["material14"]);
		assert_eq!(wide_shader.read_disabled_keyword_list(LOD_FADE_BIT | MORPH_BIT, 0).len(), 29 + 22);

		// 3. 낱말에 담기지 않으면 지을 때 패닉한다.
		let previous_hook = std::panic::take_hook();
		std::panic::set_hook(Box::new(|_| {}));
		let panicked = [is_panicked(30, 0, LOD_FADE_BIT | MORPH_BIT), is_panicked(31, 0, 0), is_panicked(32, 0, 0), is_panicked(0, 23, 0), is_panicked(1, 0, 1u32 << 31)];
		std::panic::set_hook(previous_hook);
		assert_eq!(panicked, [true, false, true, true, true]);

		// 4. 변형 열쇠: 두 낱말을 엮고 되푼다. (가장 큰 값은 2^53 - 1)
		assert_eq!(Shader::read_variant_key(0x7fff_ffff, (1 << 22) - 1), 9007199254740991);
		let sample_list = [(0, 0), (1, 0), (0, 1), (16383, 4095), (MORPH_BIT | LOD_FADE_BIT | 16383, 4095), (wide_shader.get_full_material_keyword_mask(), (1 << 22) - 1), (0x7fff_ffff, (1 << 22) - 1), (536870912, 2097152)];
		for (material_keyword_mask, scene_keyword_mask) in sample_list {
			assert_eq!(Shader::read_variant_keyword_masks(Shader::read_variant_key(material_keyword_mask, scene_keyword_mask)), (material_keyword_mask, scene_keyword_mask));
		}
		let mut key_set = HashSet::new();
		for material_bit in 0..31 {
			for scene_bit in 0..22 {
				key_set.insert(Shader::read_variant_key(1 << material_bit, 1 << scene_bit));
			}
		}
		assert_eq!(key_set.len(), 31 * 22);
		assert_eq!(Shader::read_variant_keyword_masks(u64::MAX), (0, 0));

		// 5. 품질 덜기 값은 변형 열쇠와 같은 꼴이다.
		assert_eq!(ToonRenderer::read_feature_quality_mask(&["matcap", "rim"]).unwrap(), Shader::read_variant_key(8, 4));
		assert_eq!(ToonRenderer::read_feature_quality_mask(&["matcap", "rim"]).unwrap(), 8 * 4194304 + 4);
	}
}
