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
//! - SHADER_PREWARM_FINISH_PER_STEP: 미리 짓기가 한 걸음에 끝내는 프로그램 수.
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
use crate::graphics3d::shader::{IndirectMode, Shader, ShaderPass, ShaderProgramRequest};
use std::cell::{Cell, Ref, RefCell};
use std::collections::{HashMap, HashSet};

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
/// 프로그램 캐시 열쇠. (원본 readProgramKey 의 글, 같은 요청은 같은 열쇠)
/// - pass 가 None 이면 셰이더의 패스 묶음 하나다. (툰의 몸, 바깥선, 깊이 셋)
/// - material_keyword_mask 가 None 이면 모두 켠 기본 변형이고, 그때 scene_keyword_mask 는 0 이다.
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
	/// 알파 시험 그림자 깊이인지.
	pub is_alpha_tested: bool,
	/// 재질 키워드 마스크. (None 이면 모두 켬)
	pub material_keyword_mask: Option<u32>,
	/// 장면 키워드 마스크. (material_keyword_mask 가 있을 때만)
	pub scene_keyword_mask: u32,
	/// 간접광 길.
	pub indirect_mode: IndirectMode,
}

//==============================================================================
/// 컴파일을 맡긴 채 아직 끝내지 않은 프로그램. (패스 묶음이면 여럿)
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
	fn default() -> ShaderProgramCache {
		ShaderProgramCache::new()
	}
}

impl ShaderProgramCache {
	//==============================================================================
	/// 빈 캐시. (처음 보는 변형을 맡기는 길이 켜져 있다)
	//==============================================================================
	pub fn new() -> ShaderProgramCache {
		ShaderProgramCache { pending_build_table: RefCell::new(HashMap::new()), is_async_build: Cell::new(true), sampler_limit_report_set: RefCell::new(HashSet::new()) }
	}

	//==============================================================================
	/// 프로그램 열쇠. (원본 readProgramKey, 요청의 재질, 인스턴스 꼴, 패스, 마스크와 셰이더 번호)
	/// - 마스크가 없으면(모두 켬) 장면 키워드 마스크는 열쇠에 넣지 않는다. 간접광 길은 셰이더가 갖춘 길로 내린 것을 넣는다.
	///
	/// # 예제
	/// ```rust
	/// use vanilla::{ShaderLibrary, ShaderProgramCache, ShaderProgramRequest};
	///
	/// let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
	/// let morphed = ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
	/// assert_eq!(morphed, ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() }));
	/// assert_ne!(morphed, ShaderProgramCache::read_program_key(&toon_shader, &ShaderProgramRequest::default()));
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
			is_alpha_tested: request.is_alpha_tested,
			material_keyword_mask: request.material_keyword_mask,
			scene_keyword_mask: if request.material_keyword_mask.is_some() { request.scene_keyword_mask.unwrap_or(0) } else { 0 },
			indirect_mode: shader.read_indirect_mode(request.indirect_mode),
		}
	}

	//==============================================================================
	/// 패스 하나의 프로그램 짓기 시작. (원본 startProgram, is_deferred 면 컴파일만 맡기고 ShaderProgram::finish_build 로 끝낸다)
	/// - 셰이더가 그 패스를 내지 않거나 짓지 못하면 오류.
	//==============================================================================
	pub fn start_program(gl: &GlContext, shader: &Shader, request: &ShaderProgramRequest, is_deferred: bool) -> Result<ShaderProgram, String> {
		let Some(sources) = shader.read_program_sources(request) else {
			return Err(format!("ShaderProgramCache: 셰이더 {} 는 패스 {} 를 내지 않는다", shader.get_name(), request.pass.map(|pass| pass.as_str()).unwrap_or("none")));
		};
		let attribute_locations: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
		if is_deferred {
			ShaderProgram::create_deferred(gl, &sources.vertex_shader, &sources.fragment_shader, &attribute_locations)
		}
		else {
			ShaderProgram::create_with_attribute_locations(gl, &sources.vertex_shader, &sources.fragment_shader, &attribute_locations)
		}
	}

	//==============================================================================
	/// 처음 보는 변형을 맡기고 기본 변형으로 그릴지 정하기. (원본 setAsyncBuild, 기본 true)
	//==============================================================================
	pub fn set_async_build(&self, is_async: bool) {
		self.is_async_build.set(is_async);
	}

	//==============================================================================
	/// 처음 보는 변형을 맡기고 기본 변형으로 그리는지. (원본 isAsyncBuild)
	//==============================================================================
	pub fn is_async_build(&self) -> bool {
		self.is_async_build.get()
	}

	//==============================================================================
	/// 지금 맡기는 길을 쓰는지. (원본 isAsyncBuildActive, set_async_build 가 켰고 찍기 모드가 아닐 때, 병렬 컴파일 확장은 따로 본다)
	//==============================================================================
	pub fn is_async_build_active(&self) -> bool {
		let is_capture_time_step_fixed = crate::Engine::get_engine().map(|engine| engine.is_capture_time_step_fixed()).unwrap_or(false);
		self.is_async_build.get() && !is_capture_time_step_fixed
	}

	//==============================================================================
	/// 병렬 컴파일 확장이 있는지. (원본 isParallelCompileSupported, KHR_parallel_shader_compile)
	//==============================================================================
	pub fn is_parallel_compile_supported(&self, gl: &GlContext) -> bool {
		ShaderProgram::is_parallel_compile_supported(gl)
	}

	//==============================================================================
	/// 맡긴 짓기가 있는지. (원본 hasPendingBuild)
	//==============================================================================
	pub fn has_pending_build(&self, key: &ShaderProgramKey) -> bool {
		self.pending_build_table.borrow().contains_key(key)
	}

	//==============================================================================
	/// 맡긴 짓기. (원본 getPendingBuild, 꺼내지 않는다, 돌려준 것을 든 동안 다른 맡긴 짓기 함수를 부르면 패닉한다)
	//==============================================================================
	pub fn get_pending_build(&self, key: &ShaderProgramKey) -> Option<Ref<'_, ShaderPendingBuild>> {
		Ref::filter_map(self.pending_build_table.borrow(), |table| table.get(key)).ok()
	}

	//==============================================================================
	/// 맡긴 짓기 수.
	//==============================================================================
	pub fn get_pending_build_count(&self) -> usize {
		self.pending_build_table.borrow().len()
	}

	//==============================================================================
	/// 맡긴 짓기 넣기. (원본 setPendingBuild)
	//==============================================================================
	pub fn set_pending_build(&self, key: ShaderProgramKey, pending_build: ShaderPendingBuild) {
		self.pending_build_table.borrow_mut().insert(key, pending_build);
	}

	//==============================================================================
	/// 맡긴 짓기 꺼내기. (원본 takePendingBuild, 꺼내면 맡긴 칸에서 빠진다)
	//==============================================================================
	pub fn take_pending_build(&self, key: &ShaderProgramKey) -> Option<ShaderPendingBuild> {
		self.pending_build_table.borrow_mut().remove(key)
	}

	//==============================================================================
	/// 재질의 맡긴 짓기 모두 지우기. (원본 deleteMaterialPendingBuilds, 재질을 지울 때)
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
	//==============================================================================
	pub fn delete_programs(gl: &GlContext, program_list: &[ShaderProgram]) {
		for program in program_list {
			program.destroy(gl);
		}
	}

	//==============================================================================
	/// 샘플러 한도를 넘어 알렸는지. (원본 isSamplerLimitReported)
	//==============================================================================
	pub fn is_sampler_limit_reported(&self, key: &ShaderProgramKey) -> bool {
		self.sampler_limit_report_set.borrow().contains(key)
	}

	//==============================================================================
	/// 샘플러 한도를 넘어 알린 것 기억하기. (원본 addSamplerLimitReport)
	//==============================================================================
	pub fn add_sampler_limit_report(&self, key: ShaderProgramKey) {
		self.sampler_limit_report_set.borrow_mut().insert(key);
	}

	//==============================================================================
	/// 맡긴 컴파일과 링크 명령을 GPU 로 보내기. (원본 flush, 그리지 않는 프레임에도 맡긴 짓기가 나아가게)
	//==============================================================================
	pub fn flush(&self, gl: &GlContext) {
		unsafe {
			gl.flush();
		}
	}

	//==============================================================================
	/// 맡긴 짓기 모두 지우기. (원본 destroy, 렌더러를 치울 때)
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
//==============================================================================
pub trait ShaderProgramPrewarmSource {
	//==============================================================================
	/// 미리 짓기 한 걸음. (컴파일이 끝난 것을 finish_budget 개까지 끝내 칸에 넣고 unit_list 에서 뺀다, 모두 끝났으면 true)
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
	is_ready: bool,
}

impl ShaderProgramPrewarm {
	//==============================================================================
	/// 맡긴 칸으로 짓기. (비면 다 지은 것)
	//==============================================================================
	pub fn new(unit_list: Vec<ShaderProgramKey>) -> ShaderProgramPrewarm {
		let is_ready = unit_list.is_empty();
		ShaderProgramPrewarm { unit_list, is_ready }
	}

	//==============================================================================
	/// 한 걸음. (끝난 컴파일을 SHADER_PREWARM_FINISH_PER_STEP 개까지 끝낸다, 모두 지었으면 true)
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
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.is_ready
	}

	//==============================================================================
	/// 다 지을 때까지 기다리기. (원본 wait, 남은 것을 그 자리에서 모두 끝낸다)
	//==============================================================================
	pub fn wait(&mut self, gl: &GlContext, source: &mut dyn ShaderProgramPrewarmSource) {
		if self.is_ready {
			return;
		}
		source.advance_prewarm(gl, &mut self.unit_list, usize::MAX);
		self.is_ready = true;
	}
}
