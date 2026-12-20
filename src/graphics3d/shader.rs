//==============================================================================
//! 셰이더. (vanilla.js graphics3d/shader.js)
//! - Shader: 셰이딩 모형 하나의 소스 짓기와 키워드 변형 규칙. (유니티 Shader, 고도 Shader 와 같은 자리)
//!   재질 키워드(shader_feature, 재질이 켜고 끔)와 장면 키워드(multi_compile, 렌더러가 빛과 그림자를 보고 켬)를 두 마스크로 나눠 든다.
//!   꺼진 키워드는 정의 차례(keyword_order)대로 셰이더가 글을 빼는 정의가 된다. 두 마스크가 모두 켠 것이 기본 변형이다.
//! - ShaderPass: 셰이더가 내는 패스. (유니티 LightMode 태그, forward, outline, shadow_caster, depth_normals, meta)
//!   meta 는 라이트맵 굽기 패스 자리다. 이 판에서는 어느 셰이더도 내지 않는다.
//! - IndirectMode: 간접광 길. (장면 키워드 자리, 이 판은 반구(Hemisphere)만 있다, 셰이더가 갖추지 않은 길은 Hemisphere 로 내린다)
//! - ShaderLibrary: 이름으로 셰이더 찾기. (엔진 셰이더 "vanilla/toon", "vanilla/lit", "vanilla/skin" 을 처음 찾을 때 넣는다)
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
	/// 깊이와 노멀 판. (화면 공간 바깥선과 모서리 어둠이 읽는 판, 유니티 DepthNormals)
	DepthNormals,
	/// 라이트맵 굽기 패스. (재질의 알베도와 빛남을 라이트맵 UV 공간에 그린다, 유니티 Meta)
	Meta,
}

impl ShaderPass {
	//==============================================================================
	/// 원본의 값 글. (원본 ShaderPass 의 값, 프로그램 캐시 열쇠와 알림 글)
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
			ShaderPass::DepthNormals => {
				"depthNormals"
			}
			ShaderPass::Meta => {
				"meta"
			}
		}
	}
}

//==============================================================================
/// 간접광 길. (원본 IndirectMode, 장면 키워드 자리, 유니티의 바탕빛, 라이트 프로브, 라이트맵 키워드)
/// - 이 판은 Hemisphere 만 있다. 셰이더가 갖추지 않은 길을 고르면 Hemisphere 로 내린다. (Shader::read_indirect_mode)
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

//==============================================================================
/// 셰이더의 내장 샘플러 하나. (원본 Shader 설명의 samplerList 칸)
/// - keyword 키워드가 켜져 있으면 프로그램이 쓰고, requires 가 있으면 그 키워드도 켜져야 쓴다. (재질 키워드나 장면 키워드 어느 쪽이든)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ShaderSampler<'a> {
	/// 셰이더의 샘플러 이름.
	pub name: &'a str,
	/// 켜면 이 샘플러를 쓰는 키워드.
	pub keyword: &'a str,
	/// 함께 켜져야 쓰는 키워드. (없으면 None)
	pub requires: Option<&'a str>,
}

//==============================================================================
/// 셰이더가 지은 패스 하나의 소스. (원본 readProgramSources 가 돌려주는 { vertexShader, fragmentShader, attributeLocationTable })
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
	/// 알파 시험 그림자 깊이인지. (shadow_caster 패스)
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
//==============================================================================
#[derive(Clone, Copy, Default)]
pub struct ShaderDescription<'a> {
	/// 이름. ("vanilla/toon" 꼴, ShaderLibrary 의 열쇠)
	pub name: &'a str,
	/// 내는 패스.
	pub pass_list: &'a [ShaderPass],
	/// 재질 키워드. (자리 i 가 재질 키워드 마스크의 비트 i, 31 개까지)
	pub material_keyword_list: &'a [&'a str],
	/// 장면 키워드. (자리 i 가 장면 키워드 마스크의 비트 i, 31 개까지)
	pub scene_keyword_list: &'a [&'a str],
	/// 꺼진 키워드를 정의로 넣는 차례. (소스 글의 차례, 비면 재질 키워드 다음 장면 키워드)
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
	material_bit: u32,
	scene_bit: u32,
	required_material_bit: u32,
	required_scene_bit: u32,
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
	compose_sources: Option<ShaderComposeFunction>,
}

impl Shader {
	//==============================================================================
	/// 셰이더 짓기. (원본 new Shader(description))
	/// - 키워드가 갈래마다 31 개를 넘거나, 정의 차례나 샘플러에 모르는 키워드가 있으면 패닉한다. (원본은 던진다)
	//==============================================================================
	pub fn new(description: ShaderDescription) -> Shader {
		let name = String::from(description.name);
		assert!(description.material_keyword_list.len() <= 31 && description.scene_keyword_list.len() <= 31, "Shader {}: keywords are limited to 31 per group", name);
		let material_keyword_list: Vec<String> = description.material_keyword_list.iter().map(|keyword| String::from(*keyword)).collect();
		let scene_keyword_list: Vec<String> = description.scene_keyword_list.iter().map(|keyword| String::from(*keyword)).collect();
		let keyword_order: Vec<String> = if description.keyword_order.is_empty() { material_keyword_list.iter().chain(scene_keyword_list.iter()).cloned().collect() } else { description.keyword_order.iter().map(|keyword| String::from(*keyword)).collect() };
		let full_material_keyword_mask = if material_keyword_list.is_empty() { 0 } else { (1u32 << material_keyword_list.len()) - 1 };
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
			compose_sources: description.compose_sources,
		};
		for keyword in shader.keyword_order.iter() {
			assert!(shader.read_material_keyword_bit(keyword) != 0 || shader.read_scene_keyword_bit(keyword) != 0, "Shader {}: unknown keyword {} in keyword order", shader.name, keyword);
		}
		shader.sampler_list = description.sampler_list.iter().map(|sampler| SamplerBits {
			name: String::from(sampler.name),
			material_bit: shader.read_material_keyword_bit(sampler.keyword),
			scene_bit: shader.read_scene_keyword_bit(sampler.keyword),
			required_material_bit: sampler.requires.map(|requires| shader.read_material_keyword_bit(requires)).unwrap_or(0),
			required_scene_bit: sampler.requires.map(|requires| shader.read_scene_keyword_bit(requires)).unwrap_or(0),
		}).collect();
		shader
	}

	//==============================================================================
	/// 번호. (셰이더마다 다르다, 프로그램 캐시 열쇠의 셰이더 자리)
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 이름. ("vanilla/toon" 꼴)
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 내는 패스.
	//==============================================================================
	pub fn get_pass_list(&self) -> &[ShaderPass] {
		&self.pass_list
	}

	//==============================================================================
	/// 그 패스를 내는지.
	//==============================================================================
	pub fn has_pass(&self, pass: ShaderPass) -> bool {
		self.pass_list.contains(&pass)
	}

	//==============================================================================
	/// 재질 키워드. (자리 i 가 비트 i)
	//==============================================================================
	pub fn get_material_keyword_list(&self) -> &[String] {
		&self.material_keyword_list
	}

	//==============================================================================
	/// 장면 키워드. (자리 i 가 비트 i)
	//==============================================================================
	pub fn get_scene_keyword_list(&self) -> &[String] {
		&self.scene_keyword_list
	}

	//==============================================================================
	/// 재질 키워드 하나의 비트. (모르는 이름이면 0)
	//==============================================================================
	pub fn read_material_keyword_bit(&self, name: &str) -> u32 {
		self.material_keyword_list.iter().position(|keyword| keyword == name).map(|index| 1u32 << index).unwrap_or(0)
	}

	//==============================================================================
	/// 장면 키워드 하나의 비트. (모르는 이름이면 0)
	//==============================================================================
	pub fn read_scene_keyword_bit(&self, name: &str) -> u32 {
		self.scene_keyword_list.iter().position(|keyword| keyword == name).map(|index| 1u32 << index).unwrap_or(0)
	}

	//==============================================================================
	/// 재질 키워드 이름들의 마스크. (모르는 이름이면 오류, 원본은 던진다)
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
	//==============================================================================
	pub fn get_full_material_keyword_mask(&self) -> u32 {
		self.full_material_keyword_mask
	}

	//==============================================================================
	/// 모든 장면 키워드를 켠 마스크.
	//==============================================================================
	pub fn get_full_scene_keyword_mask(&self) -> u32 {
		self.full_scene_keyword_mask
	}

	//==============================================================================
	/// 두 마스크가 모든 키워드를 켰는지. (그렇면 기본 변형, 키워드 밖 비트는 보지 않는다)
	//==============================================================================
	pub fn is_full_keyword_mask(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> bool {
		material_keyword_mask & self.full_material_keyword_mask == self.full_material_keyword_mask && scene_keyword_mask & self.full_scene_keyword_mask == self.full_scene_keyword_mask
	}

	//==============================================================================
	/// 두 마스크에서 꺼진 키워드. (keyword_order 차례, 소스 짓기가 정의로 넣는 차례)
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
		(material_keyword_mask & sampler.material_bit != 0 || scene_keyword_mask & sampler.scene_bit != 0) && material_keyword_mask & sampler.required_material_bit == sampler.required_material_bit && scene_keyword_mask & sampler.required_scene_bit == sampler.required_scene_bit
	}

	//==============================================================================
	/// 두 마스크가 쓰는 내장 샘플러 이름. (설명의 차례, 알림 글)
	//==============================================================================
	pub fn read_sampler_name_list(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> Vec<&str> {
		self.sampler_list.iter().filter(|sampler| Shader::is_sampler_used(sampler, material_keyword_mask, scene_keyword_mask)).map(|sampler| sampler.name.as_str()).collect()
	}

	//==============================================================================
	/// 두 마스크가 쓰는 내장 샘플러 수. (재질 텍스처는 빼고, SHADER_MAXIMUM_SAMPLERS 와 견준다)
	//==============================================================================
	pub fn read_sampler_count(&self, material_keyword_mask: u32, scene_keyword_mask: u32) -> usize {
		self.sampler_list.iter().filter(|sampler| Shader::is_sampler_used(sampler, material_keyword_mask, scene_keyword_mask)).count()
	}

	//==============================================================================
	/// 갖춘 간접광 길.
	//==============================================================================
	pub fn get_indirect_mode_list(&self) -> &[IndirectMode] {
		&self.indirect_mode_list
	}

	//==============================================================================
	/// 그릴 간접광 길. (갖춘 길이면 그대로, 아니면 Hemisphere)
	//==============================================================================
	pub fn read_indirect_mode(&self, indirect_mode: IndirectMode) -> IndirectMode {
		if self.indirect_mode_list.contains(&indirect_mode) { indirect_mode } else { IndirectMode::Hemisphere }
	}

	//==============================================================================
	/// 패스 하나의 소스. (원본 readProgramSources, 셰이더가 그 패스를 내지 않으면 None, GL 없이 부를 수 있다)
	/// - 간접광 길은 갖춘 길로 내려 소스 짓기에 넘긴다.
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
/// 이름으로 셰이더 찾기. (원본 ShaderLibrary, 엔진 셰이더 "vanilla/toon", "vanilla/lit", "vanilla/skin" 은 처음 쓸 때 넣는다)
/// - 같은 이름을 다시 넣으면 새 것으로 바뀐다. (이미 짓은 렌더러는 그대로 자기 셰이더를 쓴다)
///
/// # 예제
/// 엔진 셰이더 이름
/// ```rust
/// use vanilla::ShaderLibrary;
///
/// let name_list = ShaderLibrary::read_name_list();
/// for name in ["vanilla/toon", "vanilla/lit", "vanilla/skin"] {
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
		for shader in [crate::graphics3d::toon::toonrenderer::read_toon_shader(), crate::graphics3d::skinnedmodelrenderer::read_lit_shader(), crate::graphics3d::humanskinrenderer::read_skin_shader()] {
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
	//==============================================================================
	pub fn register(shader: Shader) -> Rc<Shader> {
		ShaderLibrary::ensure_builtin_shaders();
		let shader = Rc::new(shader);
		ShaderLibrary::insert(Rc::clone(&shader));
		shader
	}

	//==============================================================================
	/// 이름으로 찾기. (원본 find, 없으면 None)
	//==============================================================================
	pub fn find(name: &str) -> Option<Rc<Shader>> {
		ShaderLibrary::ensure_builtin_shaders();
		SHADER_TABLE.with(|table| table.borrow().iter().find(|shader| shader.get_name() == name).cloned())
	}

	//==============================================================================
	/// 넣은 셰이더 이름. (원본 readNameList, 넣은 차례)
	//==============================================================================
	pub fn read_name_list() -> Vec<String> {
		ShaderLibrary::ensure_builtin_shaders();
		SHADER_TABLE.with(|table| table.borrow().iter().map(|shader| String::from(shader.get_name())).collect())
	}
}
