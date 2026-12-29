//==============================================================================
//! 셰이더 프로그램 캐시. (vanilla.js graphics3d/shaderprogramcache.js)
//! - ShaderProgramCache: 렌더러 하나의 프로그램 짓기 바탕. (three.js WebGLPrograms 와 getProgramCacheKey 꼴)
//!   열쇠(ShaderProgramKey)는 재질 번호, 인스턴스 꼴 번호, 셰이더 번호, 모서리 어둠, 모프, 패스, 알파 시험, 키워드 마스크, 간접광 길이다.
//!   비동기 짓기: KHR_parallel_shader_compile 이 있으면 컴파일만 맡겨 두고(맡긴 짓기), 끝났는지 물어 끝낸다. 렌더러는 그동안 모든 키워드를 켠 기본 변형(같은 화면)으로 그린다.
//!   찍기 모드(엔진 is_capture_time_step_fixed)는 맡기지 않고 그 자리에서 짓는다. (병렬 컴파일이 끝나는 때는 실제 시간이라 실행마다 화면이 달라진다)
//!   샘플러 한도(SHADER_MAXIMUM_SAMPLERS)를 넘어 알린 것을 열쇠마다 한 번만 알리게 기억한다.
//!   지은 프로그램을 패스마다 어떻게 묶어 쓰는지(툰의 몸, 바깥선, 깊이 셋과 그 변형)는 렌더러가 정한다.
//!   원본은 캐시가 GL 컨텍스트를 들고, 러스트는 GL 객체를 다루는 함수가 gl 을 받는다. (3D 스택의 꼴)
//! - ShaderProgramPrewarm: 미리 짓기의 진행. (유니티 ShaderVariantCollection.WarmUp 의 진행, 걸음은 렌더러가 ShaderProgramPrewarmSource 로 한다)
//! - ShaderProgramPrewarmGroup: 장면 미리 짓기 묶음. (여러 렌더러와 후처리의 미리 짓기를 모아 프레임 시간 예산 안에서 나눠 짓고 진행률을 묻는다, 유니티 WarmUpProgressively)
//! - SHADER_PREWARM_FINISH_PER_STEP: 미리 짓기가 한 걸음에 끝내는 프로그램 수.
//! - SHADER_PREWARM_TIME_BUDGET: 미리 짓기 묶음이 프레임마다 쓰는 기본 시간 예산. (밀리초)
//!
//! # 예제
//! 툰 몸 변형 하나를 지어 맡긴 짓기에 넣고 꺼내 지우기
//! ```rust,no_run
//! use vanilla::{GlContext, ShaderLibrary, ShaderPass, ShaderPendingBuild, ShaderProgramCache, ShaderProgramRequest};
//!
//! fn build_variant(gl: &GlContext) {
//! 	let program_cache = ShaderProgramCache::new();
//! 	let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
//! 	let request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), material_keyword_mask: Some(toon_shader.read_material_keyword_mask(&["shadow"]).unwrap()), ..ShaderProgramRequest::default() };
//! 	let key = ShaderProgramCache::read_program_key(&toon_shader, &request);
//! 	let program = ShaderProgramCache::start_program(gl, &toon_shader, &request, true).unwrap();
//! 	program_cache.set_pending_build(key, ShaderPendingBuild { program_list: vec![program], name: String::from("variant") });
//! 	let pending_build = program_cache.take_pending_build(&key).unwrap();
//! 	ShaderProgramCache::delete_programs(gl, &pending_build.program_list);
//! 	assert!(!program_cache.has_pending_build(&key));
//! }
//! ```
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::pointlightlist::{self, POINT_LIGHT_LIST_KEYWORD_BIT};
use crate::graphics3d::shader::{IndirectMode, Shader, ShaderPass, ShaderPassSources, ShaderProgramRequest};
use std::cell::{Cell, Ref, RefCell};
use std::collections::{HashMap, HashSet};
use web_time::Instant;

//==============================================================================
/// 미리 짓기가 한 걸음에 끝내는 프로그램 수. (원본 SHADER_PREWARM_FINISH_PER_STEP, 끝내기의 유니폼 칸 읽기를 프레임에 나눈다)
///
/// # 예제
/// ```rust
/// assert_eq!(vanilla::SHADER_PREWARM_FINISH_PER_STEP, 3);
/// ```
//==============================================================================
pub const SHADER_PREWARM_FINISH_PER_STEP: usize = 3;

//==============================================================================
/// 미리 짓기 묶음이 프레임마다 쓰는 기본 시간 예산. (밀리초, 원본 SHADER_PREWARM_TIME_BUDGET, ShaderProgramPrewarmGroup::update 에 줄 값)
///
/// # 예제
/// ```rust
/// assert_eq!(vanilla::SHADER_PREWARM_TIME_BUDGET, 4.0);
/// ```
//==============================================================================
pub const SHADER_PREWARM_TIME_BUDGET: f64 = 4.0;

//==============================================================================
/// 프로그램 캐시 열쇠. (원본 readProgramKey 의 글, 같은 요청은 같은 열쇠)
/// - pass 가 None 이면 셰이더의 패스 묶음 하나다. (툰의 몸, 바깥선, 깊이 셋)
/// - material_keyword_mask 가 None 이면 모두 켠 기본 변형이고, 그때 scene_keyword_mask 는 0 이다.
///
/// # 예제
/// 모프 타깃을 넣은 몸은 다른 프로그램
/// ```rust
/// use vanilla::{ShaderLibrary, ShaderProgramCache, ShaderProgramKey, ShaderProgramRequest};
///
/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
/// let key: ShaderProgramKey = ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
/// assert_eq!(key.shader_id, toon_shader.get_id());
/// assert!(key.is_morphed);
/// assert_eq!(key.material_keyword_mask, None);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShaderProgramKey {
	/// 재질 번호. (0 은 재질 없음)
	pub material_id: u32,
	/// 인스턴스 꼴 번호. (0 은 인스턴스 꼴 없음)
	pub instance_layout_id: u32,
	/// 셰이더 번호.
	pub shader_id: u32,
	/// 패스. (None 이면 패스 묶음)
	pub pass: Option<ShaderPass>,
	/// 모서리 어둠 몸인지.
	pub is_ambient_occlusion: bool,
	/// 모프 타깃을 넣은 것인지.
	pub is_morphed: bool,
	/// LOD 교차 페이드 디더를 넣은 것인지. (원본 열쇠의 /lodFade)
	pub is_lod_faded: bool,
	/// 알파 시험 그림자 깊이인지.
	pub is_alpha_tested: bool,
	/// 재질 키워드 마스크. (None 이면 모두 켬)
	pub material_keyword_mask: Option<u32>,
	/// 장면 키워드 마스크. (material_keyword_mask 가 있을 때만)
	pub scene_keyword_mask: u32,
	/// 간접광 길.
	pub indirect_mode: IndirectMode,
}

impl ShaderProgramKey {
	//==============================================================================
	/// 셰이더 라이브러리 밖에서 짓는 프로그램(전체 화면 패스, 렌더러가 손수 짓는 변형)을 미리 짓기 칸으로 셀 열쇠. (셰이더 번호 0 은 라이브러리 셰이더가 아니고, 재질 번호 자리에 그 렌더러가 정한 칸 차례를 둔다)
	/// - 원본은 칸이 아무 값이나 되어 이름 글을 쓴다. 러스트는 칸이 열쇠라 이것으로 같은 뜻을 낸다.
	//==============================================================================
	pub(crate) fn create_prewarm_unit(unit_index: u32) -> ShaderProgramKey {
		ShaderProgramKey { material_id: unit_index, instance_layout_id: 0, shader_id: 0, pass: None, is_ambient_occlusion: false, is_morphed: false, is_lod_faded: false, is_alpha_tested: false, material_keyword_mask: None, scene_keyword_mask: 0, indirect_mode: IndirectMode::Hemisphere }
	}
}

//==============================================================================
/// 컴파일을 맡긴 채 아직 끝내지 않은 프로그램. (패스 묶음이면 여럿)
///
/// # 예제
/// 프로그램 없이 이름만 맡겨 보고 꺼내기
/// ```rust
/// use vanilla::{ShaderLibrary, ShaderPendingBuild, ShaderProgramCache, ShaderProgramRequest};
///
/// let program_cache = ShaderProgramCache::new();
/// let key = ShaderProgramCache::read_program_key(&ShaderLibrary::find("vanilla/toon").unwrap(), &ShaderProgramRequest::default());
/// program_cache.set_pending_build(key, ShaderPendingBuild { program_list: Vec::new(), name: String::from("body") });
/// assert_eq!(program_cache.take_pending_build(&key).map(|pending_build| pending_build.name), Some(String::from("body")));
/// assert!(!program_cache.has_pending_build(&key));
/// ```
//==============================================================================
pub struct ShaderPendingBuild {
	/// 맡긴 프로그램.
	pub program_list: Vec<ShaderProgram>,
	/// 알림 글에 쓰는 이름. (재질 이름이나 번호)
	pub name: String,
}

//==============================================================================
/// 셰이더 프로그램 캐시. (원본 ShaderProgramCache, 렌더러 하나의 맡긴 짓기, 비동기 짓기, 샘플러 한도 알림)
///
/// # 예제
/// 처음 보는 변형을 맡기지 않게 하기
/// ```rust
/// use vanilla::ShaderProgramCache;
///
/// let program_cache = ShaderProgramCache::new();
/// assert!(program_cache.is_async_build());
/// program_cache.set_async_build(false);
/// assert!(!program_cache.is_async_build_active());
/// ```
//==============================================================================
pub struct ShaderProgramCache {
	pending_build_table: RefCell<HashMap<ShaderProgramKey, ShaderPendingBuild>>,
	is_async_build: Cell<bool>,
	sampler_limit_report_set: RefCell<HashSet<ShaderProgramKey>>,
}

impl Default for ShaderProgramCache {
	//==============================================================================
	/// 기본 캐시. (new 와 같다)
	//==============================================================================
	fn default() -> ShaderProgramCache {
		ShaderProgramCache::new()
	}
}

impl ShaderProgramCache {
	//==============================================================================
	/// 빈 캐시. (처음 보는 변형을 맡기는 길이 켜져 있다)
	///
	/// # 돌려줌
	/// 빈 캐시.
	//==============================================================================
	pub fn new() -> ShaderProgramCache {
		ShaderProgramCache { pending_build_table: RefCell::new(HashMap::new()), is_async_build: Cell::new(true), sampler_limit_report_set: RefCell::new(HashSet::new()) }
	}

	//==============================================================================
	/// 프로그램 열쇠. (원본 readProgramKey, 요청의 재질, 인스턴스 꼴, 패스, 마스크와 셰이더 번호)
	/// - 마스크가 없으면(모두 켬) 장면 키워드 마스크는 열쇠에 넣지 않는다. 간접광 길은 셰이더가 갖춘 길로 내린 것을 넣는다.
	///
	/// # 인자
	/// - `shader`: 프로그램을 짓는 셰이더.
	/// - `request`: 소스 요청. (Shader::read_program_sources 에 줄 것과 같다)
	///
	/// # 돌려줌
	/// 프로그램 열쇠. (같은 요청은 같은 열쇠)
	///
	/// # 예제
	/// ```rust
	/// use vanilla::{ShaderLibrary, ShaderProgramCache, ShaderProgramRequest};
	///
	/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
	/// let morphed = ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
	/// assert_eq!(morphed, ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() }));
	/// assert_ne!(morphed, ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest::default()));
	/// let lod_faded = ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_lod_faded: true, ..ShaderProgramRequest::default() });
	/// assert!(lod_faded != morphed && lod_faded != ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest::default()));
	/// ```
	//==============================================================================
	pub fn read_program_key(shader: &Shader, request: &ShaderProgramRequest) -> ShaderProgramKey {
		ShaderProgramKey {
			material_id: request.material.map(|material| material.get_id()).unwrap_or(0),
			instance_layout_id: request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0),
			shader_id: shader.get_id(),
			pass: request.pass,
			is_ambient_occlusion: request.is_ambient_occlusion,
			is_morphed: request.is_morphed,
			is_lod_faded: request.is_lod_faded,
			is_alpha_tested: request.is_alpha_tested,
			material_keyword_mask: request.material_keyword_mask,
			scene_keyword_mask: if request.material_keyword_mask.is_some() { request.scene_keyword_mask.unwrap_or(0) } else { 0 },
			indirect_mode: shader.read_indirect_mode(request.indirect_mode),
		}
	}

	//==============================================================================
	/// 패스 하나의 프로그램 짓기 시작. (원본 startProgram, is_deferred 면 컴파일만 맡기고 ShaderProgram::finish_build 로 끝낸다)
	/// - 셰이더가 그 패스를 내지 않거나 짓지 못하면 오류.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader`: 소스를 짓는 셰이더.
	/// - `request`: 소스 요청. (패스는 꼭 준다)
	/// - `is_deferred`: 컴파일만 맡기고 끝내기는 뒤로 미룰지.
	///
	/// # 돌려줌
	/// 프로그램. (맡겼으면 ShaderProgram::finish_build 로 끝낸다, 짓지 못하면 오류 글)
	//==============================================================================
	pub fn start_program(gl: &GlContext, shader: &Shader, request: &ShaderProgramRequest, is_deferred: bool) -> Result<ShaderProgram, String> {
		let Some(sources) = ShaderProgramCache::read_request_sources(shader, request) else {
			return Err(format!("ShaderProgramCache: 셰이더 {} 는 패스 {} 를 내지 않는다", shader.get_name(), request.pass.map(|pass| pass.as_str()).unwrap_or("none")));
		};
		let attribute_locations: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
		ShaderProgram::create_named(gl, &ShaderProgramCache::describe_request(shader, request), &sources.vertex_shader, &sources.fragment_shader, &attribute_locations, is_deferred)
	}

	//==============================================================================
	/// 요청의 셰이더 글. (Shader::read_program_sources 의 글, 물체마다의 점광 번호 목록을 바라는 요청이면 그 목록을 도는 글로 바꾼 것)
	/// - 바꿔 넣을 자리가 없거나 재질 조각이 점광 유니폼을 직접 읽으면 보통 글이다. (pointlightlist.rs)
	/// - 짓는 자리(start_program)와 나중에 지을 것을 적는 자리(ReachablePrograms::add_request)가 같이 써, 적은 글과 짓는 글이 같다.
	//==============================================================================
	pub(crate) fn read_request_sources(shader: &Shader, request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
		if !pointlightlist::is_listed_request(request) {
			return shader.read_program_sources(request);
		}
		let plain_request = ShaderProgramRequest { scene_keyword_mask: request.scene_keyword_mask.map(|scene_keyword_mask| scene_keyword_mask & !POINT_LIGHT_LIST_KEYWORD_BIT), ..*request };
		let sources = shader.read_program_sources(&plain_request)?;
		Some(pointlightlist::insert_point_light_list(&sources, &plain_request).unwrap_or(sources))
	}

	//==============================================================================
	/// 요청의 이름. (셰이더와 패스, 재질의 이름, 켠 것과 키워드 마스크, 그래픽 장치의 오류 글과 디버그 도구에 나온다)
	//==============================================================================
	pub(crate) fn describe_request(shader: &Shader, request: &ShaderProgramRequest) -> String {
		let mut name = format!("{} {}", shader.get_name(), request.pass.map(|pass| pass.as_str()).unwrap_or("none"));
		if let Some(material) = request.material {
			name.push_str(&format!(" '{}'", material.get_name()));
		}
		for (is_enabled, flag_name) in [(request.is_ambient_occlusion, "ambientOcclusion"), (request.is_morphed, "morph"), (request.is_lod_faded, "lodFade"), (request.is_alpha_tested, "alphaTest")] {
			if is_enabled {
				name.push(' ');
				name.push_str(flag_name);
			}
		}
		if let Some(material_keyword_mask) = request.material_keyword_mask {
			let is_listed = pointlightlist::is_listed_request(request);
			let scene_keyword_mask = request.scene_keyword_mask.unwrap_or(0) & if is_listed { !POINT_LIGHT_LIST_KEYWORD_BIT } else { u32::MAX };
			name.push_str(&format!(" {:x}:{:x}{}", material_keyword_mask, scene_keyword_mask, if is_listed { " pointLightList" } else { "" }));
		}
		name
	}

	//==============================================================================
	/// 처음 보는 변형을 맡기고 기본 변형으로 그릴지 정하기. (원본 setAsyncBuild, 기본 true)
	///
	/// # 인자
	/// - `is_async`: 맡기고 기본 변형으로 그리려면 true, 그 자리에서 지으려면 false.
	//==============================================================================
	pub fn set_async_build(&self, is_async: bool) {
		self.is_async_build.set(is_async);
	}

	//==============================================================================
	/// 처음 보는 변형을 맡기고 기본 변형으로 그리는지. (원본 isAsyncBuild)
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_async_build(&self) -> bool {
		self.is_async_build.get()
	}

	//==============================================================================
	/// 지금 맡기는 길을 쓰는지. (원본 isAsyncBuildActive, set_async_build 가 켰고 찍기 모드가 아닐 때, 병렬 컴파일 확장은 따로 본다)
	///
	/// # 돌려줌
	/// 지금 맡기는 길을 쓰면 true.
	//==============================================================================
	pub fn is_async_build_active(&self) -> bool {
		let is_capture_time_step_fixed = crate::Engine::get_engine().map(|engine| engine.is_capture_time_step_fixed()).unwrap_or(false);
		self.is_async_build.get() && !is_capture_time_step_fixed
	}

	//==============================================================================
	/// 병렬 컴파일 확장이 있는지. (원본 isParallelCompileSupported, KHR_parallel_shader_compile)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 있으면 true.
	//==============================================================================
	pub fn is_parallel_compile_supported(&self, gl: &GlContext) -> bool {
		ShaderProgram::is_parallel_compile_supported(gl)
	}

	//==============================================================================
	/// 맡긴 짓기가 있는지. (원본 hasPendingBuild)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	///
	/// # 돌려줌
	/// 맡긴 짓기가 있으면 true.
	//==============================================================================
	pub fn has_pending_build(&self, key: &ShaderProgramKey) -> bool {
		self.pending_build_table.borrow().contains_key(key)
	}

	//==============================================================================
	/// 맡긴 짓기. (원본 getPendingBuild, 꺼내지 않는다, 돌려준 것을 든 동안 다른 맡긴 짓기 함수를 부르면 패닉한다)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	///
	/// # 돌려줌
	/// 맡긴 짓기. (없으면 None)
	//==============================================================================
	pub fn get_pending_build(&self, key: &ShaderProgramKey) -> Option<Ref<'_, ShaderPendingBuild>> {
		Ref::filter_map(self.pending_build_table.borrow(), |table| table.get(key)).ok()
	}

	//==============================================================================
	/// 맡긴 짓기 수.
	///
	/// # 돌려줌
	/// 맡긴 짓기 수. (열쇠마다 하나)
	//==============================================================================
	pub fn get_pending_build_count(&self) -> usize {
		self.pending_build_table.borrow().len()
	}

	//==============================================================================
	/// 맡긴 짓기 넣기. (원본 setPendingBuild)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	/// - `pending_build`: 맡긴 프로그램과 알림 글에 쓸 이름.
	//==============================================================================
	pub fn set_pending_build(&self, key: ShaderProgramKey, pending_build: ShaderPendingBuild) {
		self.pending_build_table.borrow_mut().insert(key, pending_build);
	}

	//==============================================================================
	/// 맡긴 짓기 꺼내기. (원본 takePendingBuild, 꺼내면 맡긴 칸에서 빠진다)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	///
	/// # 돌려줌
	/// 맡긴 짓기. (없으면 None)
	//==============================================================================
	pub fn take_pending_build(&self, key: &ShaderProgramKey) -> Option<ShaderPendingBuild> {
		self.pending_build_table.borrow_mut().remove(key)
	}

	//==============================================================================
	/// 재질의 맡긴 짓기 모두 지우기. (원본 deleteMaterialPendingBuilds, 재질을 지울 때)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `material_id`: 재질 번호.
	//==============================================================================
	pub fn delete_material_pending_builds(&self, gl: &GlContext, material_id: u32) {
		let key_list: Vec<ShaderProgramKey> = self.pending_build_table.borrow().keys().filter(|key| key.material_id == material_id).copied().collect();
		for key in key_list {
			if let Some(pending_build) = self.take_pending_build(&key) {
				ShaderProgramCache::delete_programs(gl, &pending_build.program_list);
			}
		}
	}

	//==============================================================================
	/// 프로그램 지우기. (원본 deletePrograms, 맡겨 두었다가 쓰지 않게 된 것)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `program_list`: 지울 프로그램.
	//==============================================================================
	pub fn delete_programs(gl: &GlContext, program_list: &[ShaderProgram]) {
		for program in program_list {
			program.destroy(gl);
		}
	}

	//==============================================================================
	/// 샘플러 한도를 넘어 알렸는지. (원본 isSamplerLimitReported)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	///
	/// # 돌려줌
	/// 이미 알렸으면 true.
	//==============================================================================
	pub fn is_sampler_limit_reported(&self, key: &ShaderProgramKey) -> bool {
		self.sampler_limit_report_set.borrow().contains(key)
	}

	//==============================================================================
	/// 샘플러 한도를 넘어 알린 것 기억하기. (원본 addSamplerLimitReport)
	///
	/// # 인자
	/// - `key`: 프로그램 열쇠. (ShaderProgramCache::read_program_key)
	//==============================================================================
	pub fn add_sampler_limit_report(&self, key: ShaderProgramKey) {
		self.sampler_limit_report_set.borrow_mut().insert(key);
	}

	//==============================================================================
	/// 맡긴 컴파일과 링크 명령을 GPU 로 보내기. (원본 flush, 그리지 않는 프레임에도 맡긴 짓기가 나아가게)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn flush(&self, gl: &GlContext) {
		gl.flush_device();
	}

	//==============================================================================
	/// 맡긴 짓기 모두 지우기. (원본 destroy, 렌더러를 치울 때)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		let pending_build_list: Vec<ShaderPendingBuild> = self.pending_build_table.borrow_mut().drain().map(|(_, pending_build)| pending_build).collect();
		for pending_build in pending_build_list {
			ShaderProgramCache::delete_programs(gl, &pending_build.program_list);
		}
	}
}

//==============================================================================
/// 미리 짓기의 걸음을 하는 쪽. (렌더러, 원본은 ShaderProgramPrewarm 이 걸음 함수를 받는다)
///
/// # 예제
/// 프레임마다 렌더러의 미리 짓기를 한 걸음씩 걷기
/// ```rust
/// use vanilla::{GlContext, ShaderProgramPrewarm, ShaderProgramPrewarmSource, ToonRenderer};
///
/// fn update_loading(gl: &GlContext, prewarm: &mut ShaderProgramPrewarm, renderer: &mut ToonRenderer) -> bool {
/// 	// The toon renderer is the source that takes the steps.
/// 	let source: &mut dyn ShaderProgramPrewarmSource = renderer;
/// 	prewarm.step(gl, source)
/// }
/// ```
//==============================================================================
pub trait ShaderProgramPrewarmSource {
	//==============================================================================
	/// 미리 짓기 한 걸음. (컴파일이 끝난 것을 finish_budget 개까지 끝내 칸에 넣고 unit_list 에서 뺀다, 모두 끝났으면 true)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `unit_list`: 아직 끝나지 않은 칸. (끝낸 것은 여기서 뺀다)
	/// - `finish_budget`: 이번에 끝낼 수 있는 수.
	///
	/// # 돌려줌
	/// 모두 끝났으면 true.
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool;
}

//==============================================================================
/// 프로그램 변형 미리 짓기의 진행. (원본 ShaderProgramPrewarm, 맡긴 짓기를 프레임마다 SHADER_PREWARM_FINISH_PER_STEP 개까지 끝낸다)
/// - 원본은 스스로 다음 프레임을 부르고, 러스트는 게임이 프레임마다 step 을 부른다. (ToonProgramPrewarm 과 같은 꼴)
///
/// # 예제
/// 걸음을 하는 쪽을 받아 다 지을 때까지 걷기
/// ```rust,no_run
/// use vanilla::{GlContext, ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};
///
/// struct CountdownSource;
///
/// impl ShaderProgramPrewarmSource for CountdownSource {
/// 	fn advance_prewarm(&mut self, _gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, _finish_budget: usize) -> bool {
/// 		unit_list.pop();
/// 		unit_list.is_empty()
/// 	}
/// }
///
/// fn warm(gl: &GlContext, unit_list: Vec<ShaderProgramKey>) {
/// 	let mut prewarm = ShaderProgramPrewarm::new(unit_list);
/// 	let mut source = CountdownSource;
/// 	while !prewarm.step(gl, &mut source) {}
/// 	assert!(prewarm.is_ready());
/// }
/// ```
//==============================================================================
pub struct ShaderProgramPrewarm {
	unit_list: Vec<ShaderProgramKey>,
	total_count: usize,
	is_ready: bool,
}

impl ShaderProgramPrewarm {
	//==============================================================================
	/// 맡긴 칸으로 짓기. (비면 다 지은 것)
	///
	/// # 인자
	/// - `unit_list`: 맡긴 칸의 프로그램 열쇠.
	///
	/// # 돌려줌
	/// 미리 짓기의 진행.
	//==============================================================================
	pub fn new(unit_list: Vec<ShaderProgramKey>) -> ShaderProgramPrewarm {
		let is_ready = unit_list.is_empty();
		let total_count = unit_list.len();
		ShaderProgramPrewarm { unit_list, total_count, is_ready }
	}

	//==============================================================================
	/// 맡긴 칸 수. (원본 getTotalCount, 만들 때의 수, 그 자리에서 이미 지은 것은 들지 않는다)
	///
	/// # 돌려줌
	/// 맡긴 칸 수.
	///
	/// # 예제
	/// ```rust
	/// use vanilla::{ShaderLibrary, ShaderProgramCache, ShaderProgramPrewarm, ShaderProgramRequest};
	///
	/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
	/// let key = ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest::default());
	/// let prewarm = ShaderProgramPrewarm::new(vec![key, key, key, key]);
	/// assert_eq!(prewarm.get_total_count(), 4);
	/// assert_eq!(prewarm.get_finished_count(), 0);
	/// assert_eq!(prewarm.get_progress(), 0.0);
	/// ```
	//==============================================================================
	pub fn get_total_count(&self) -> usize {
		self.total_count
	}

	//==============================================================================
	/// 끝낸 칸 수. (원본 getFinishedCount, 맡긴 칸에서 빠진 것, 다 지었으면 get_total_count 와 같다)
	///
	/// # 돌려줌
	/// 끝낸 칸 수.
	//==============================================================================
	pub fn get_finished_count(&self) -> usize {
		if self.is_ready {
			return self.total_count;
		}
		self.total_count.saturating_sub(self.unit_list.len())
	}

	//==============================================================================
	/// 진행률. (원본 getProgress, 끝낸 칸 / 맡긴 칸, 0 ~ 1, 맡긴 칸이 없으면 다 지었을 때 1)
	///
	/// # 돌려줌
	/// 진행률. (0 ~ 1)
	//==============================================================================
	pub fn get_progress(&self) -> f64 {
		if self.total_count == 0 {
			return if self.is_ready { 1.0 } else { 0.0 };
		}
		self.get_finished_count() as f64 / self.total_count as f64
	}

	//==============================================================================
	/// 한 걸음. (끝난 컴파일을 SHADER_PREWARM_FINISH_PER_STEP 개까지 끝낸다, 모두 지었으면 true)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `source`: 걸음을 하는 쪽. (맡긴 렌더러)
	///
	/// # 돌려줌
	/// 모두 지었으면 true.
	//==============================================================================
	pub fn step(&mut self, gl: &GlContext, source: &mut dyn ShaderProgramPrewarmSource) -> bool {
		if self.is_ready {
			return true;
		}
		if source.advance_prewarm(gl, &mut self.unit_list, SHADER_PREWARM_FINISH_PER_STEP) {
			self.is_ready = true;
		}
		self.is_ready
	}

	//==============================================================================
	/// 다 지었는지. (원본 isReady)
	///
	/// # 돌려줌
	/// 다 지었으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.is_ready
	}

	//==============================================================================
	/// 다 지을 때까지 기다리기. (원본 wait, 남은 것을 그 자리에서 모두 끝낸다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `source`: 걸음을 하는 쪽. (맡긴 렌더러)
	//==============================================================================
	pub fn wait(&mut self, gl: &GlContext, source: &mut dyn ShaderProgramPrewarmSource) {
		if self.is_ready {
			return;
		}
		source.advance_prewarm(gl, &mut self.unit_list, usize::MAX);
		self.is_ready = true;
	}
}

//==============================================================================
/// 장면 미리 짓기 묶음. (원본 ShaderProgramPrewarmGroup, 여러 렌더러와 후처리의 미리 짓기를 모아 프레임 시간 예산 안에서 나눠 짓고 진행률을 묻는다)
/// - 유니티 ShaderVariantCollection.WarmUpProgressively(변형 수만큼씩 나눠 짓고 끝났는지 돌려줌)와 warmedUpVariantCount, variantCount, 언리얼 PSO 미리 캐시의 남은 수와 같은 자리다.
/// - 넣는 것: ShaderProgramPrewarm 과 그것으로 바뀌는 것. (ToonRenderer::prewarm_draw_queue 의 ToonProgramPrewarm, PostProcessStack::prewarm, SkinnedModelRenderer::prewarm 의 결과)
/// - update(gl, 밀리초, 걷는 쪽 목록) 를 프레임마다 부른다. 넣은 것을 돌아가며 한 걸음씩(SHADER_PREWARM_FINISH_PER_STEP 개까지) 가고, 예산을 다 쓰거나 더 나아갈 것이 없으면(병렬 컴파일을 기다림) 돌아온다.
///   원본은 걸음 함수가 렌더러를 쥐고, 러스트는 걸음마다 그 미리 짓기를 지은 쪽(ShaderProgramPrewarmSource)을 받는다. 걷는 쪽 목록의 i 번째가 i 번째로 넣은(add 가 돌려준 차례) 미리 짓기를 지은 쪽이다.
/// - 병렬 컴파일 확장(GL_KHR_parallel_shader_compile, 웹은 KHR_parallel_shader_compile)이 있으면 컴파일은 미리 짓기를 부를 때 맡겨져 GPU 쪽에서 돌고, 예산은 끝내기와 그 자리에서 짓는 것(전체 화면 패스)에 쓴다.
///   확장이 없으면(데스크톱 GL 대부분) 툰 그리기 줄의 변형은 미리 짓기를 부를 때 그 자리에서 지어져 있고, 후처리와 다른 렌더러의 것은 update 의 예산 안에서 하나씩 짓는다.
/// - 다 짓기 전에 그려도 된다. 아직 안 지은 것은 그 렌더러가 하던 대로 한다. (그릴 때 그 자리에서 짓거나, 툰 렌더러가 set_async_program_build 로 맡기는 길이면 짓는 동안 기본 변형으로 그린다)
///
/// # 예제
/// 불러오는 동안 장면의 그리기 줄과 후처리를 미리 짓고 프레임마다 나눠 끝내기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ShaderProgramPrewarmGroup, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, PostProcessStack, PostProcessStackPrewarmOptions, ToonRenderer, SHADER_PREWARM_TIME_BUDGET};
///
/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
/// 	post_process.set_fxaa(true, 0.5);
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#c0d0ff", ToonPartOptions::default());
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
/// 	let mut queue = ToonDrawQueue::new();
/// 	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
/// 	let mut group = ShaderProgramPrewarmGroup::new();
/// 	group.add(renderer.prewarm_draw_queue(gl, &queue));
/// 	group.add(post_process.prewarm(gl, PostProcessStackPrewarmOptions::default()));
/// 	// Each frame: pass the sources in the order they were added.
/// 	while !group.update(gl, SHADER_PREWARM_TIME_BUDGET, &mut [&mut renderer, &mut post_process]) {
/// 		println!("{} / {} ({})", group.get_finished_count(), group.get_total_count(), group.get_progress());
/// 	}
/// 	assert!(group.is_ready());
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Default)]
pub struct ShaderProgramPrewarmGroup {
	prewarm_list: Vec<ShaderProgramPrewarm>,
}

impl ShaderProgramPrewarmGroup {
	//==============================================================================
	/// 빈 묶음. (비었으면 다 지은 것)
	///
	/// # 돌려줌
	/// 빈 묶음.
	//==============================================================================
	pub fn new() -> ShaderProgramPrewarmGroup {
		ShaderProgramPrewarmGroup { prewarm_list: Vec::new() }
	}

	//==============================================================================
	/// 미리 짓기 넣기. (원본 add)
	///
	/// # 인자
	/// - `prewarm`: 넣을 미리 짓기. (ShaderProgramPrewarm, ToonProgramPrewarm)
	///
	/// # 돌려줌
	/// 넣은 차례. (update 와 wait 의 걷는 쪽 목록에서 이 미리 짓기를 지은 쪽의 자리)
	///
	/// # 예제
	/// ```rust
	/// use vanilla::{ShaderProgramPrewarm, ShaderProgramPrewarmGroup};
	///
	/// let mut group = ShaderProgramPrewarmGroup::new();
	/// assert_eq!(group.add(ShaderProgramPrewarm::new(Vec::new())), 0);
	/// assert!(group.is_ready());
	/// assert_eq!(group.get_total_count(), 0);
	/// assert_eq!(group.get_progress(), 1.0);
	/// ```
	//==============================================================================
	pub fn add(&mut self, prewarm: impl Into<ShaderProgramPrewarm>) -> usize {
		self.prewarm_list.push(prewarm.into());
		self.prewarm_list.len() - 1
	}

	//==============================================================================
	/// 프레임마다 부르기. (원본 update, 시간 예산 안에서 넣은 것을 돌아가며 한 걸음씩 간다)
	/// - 예산을 넘기면 그 자리에서 멈춘다. 한 걸음은 끊지 않으니 예산은 대략이다. (한 걸음은 SHADER_PREWARM_FINISH_PER_STEP 개까지)
	/// - 한 바퀴를 돌아도 끝낸 것이 없으면(병렬 컴파일이 아직 돌고 있음) 예산이 남아도 돌아온다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `time_budget_milliseconds`: 이번 프레임에 쓸 시간. (밀리초, 보통 SHADER_PREWARM_TIME_BUDGET)
	/// - `source_list`: 걷는 쪽. (i 번째가 i 번째로 넣은 미리 짓기를 지은 렌더러나 후처리, 모자란 자리의 미리 짓기는 걷지 않는다)
	///
	/// # 돌려줌
	/// 모두 지었으면 true.
	//==============================================================================
	pub fn update(&mut self, gl: &GlContext, time_budget_milliseconds: f64, source_list: &mut [&mut dyn ShaderProgramPrewarmSource]) -> bool {
		let start_instant = Instant::now();
		let mut is_advanced = true;
		while is_advanced {
			is_advanced = false;
			for (index, prewarm) in self.prewarm_list.iter_mut().enumerate() {
				if prewarm.is_ready() {
					continue;
				}
				let Some(source) = source_list.get_mut(index) else {
					continue;
				};
				let finished_count = prewarm.get_finished_count();
				if prewarm.step(gl, &mut **source) || prewarm.get_finished_count() > finished_count {
					is_advanced = true;
				}
				if start_instant.elapsed().as_secs_f64() * 1000.0 >= time_budget_milliseconds {
					is_advanced = false;
					break;
				}
			}
		}
		self.is_ready()
	}

	//==============================================================================
	/// 다 지었는지. (원본 isReady, 넣은 것이 모두 다 지었거나 넣은 것이 없으면 true)
	///
	/// # 돌려줌
	/// 다 지었으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.prewarm_list.iter().all(|prewarm| prewarm.is_ready())
	}

	//==============================================================================
	/// 다 지을 때까지 기다리기. (원본 wait, 남은 것을 그 자리에서 모두 끝낸다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `source_list`: 걷는 쪽. (update 와 같다)
	//==============================================================================
	pub fn wait(&mut self, gl: &GlContext, source_list: &mut [&mut dyn ShaderProgramPrewarmSource]) {
		for (prewarm, source) in self.prewarm_list.iter_mut().zip(source_list.iter_mut()) {
			prewarm.wait(gl, &mut **source);
		}
	}

	//==============================================================================
	/// 넣은 것의 맡긴 칸 수 합. (원본 getTotalCount)
	///
	/// # 돌려줌
	/// 맡긴 칸 수 합.
	//==============================================================================
	pub fn get_total_count(&self) -> usize {
		self.prewarm_list.iter().map(|prewarm| prewarm.get_total_count()).sum()
	}

	//==============================================================================
	/// 넣은 것의 끝낸 칸 수 합. (원본 getFinishedCount)
	///
	/// # 돌려줌
	/// 끝낸 칸 수 합.
	//==============================================================================
	pub fn get_finished_count(&self) -> usize {
		self.prewarm_list.iter().map(|prewarm| prewarm.get_finished_count()).sum()
	}

	//==============================================================================
	/// 진행률. (원본 getProgress, 끝낸 칸 합 / 맡긴 칸 합, 0 ~ 1, 칸이 없으면 다 지었을 때 1, 로딩 막대에 쓴다)
	///
	/// # 돌려줌
	/// 진행률. (0 ~ 1)
	//==============================================================================
	pub fn get_progress(&self) -> f64 {
		let total_count = self.get_total_count();
		if total_count == 0 {
			return if self.is_ready() { 1.0 } else { 0.0 };
		}
		self.get_finished_count() as f64 / total_count as f64
	}
}
