//==============================================================================
//! 셰이더와 파이프라인 짓기의 차례. (꾸러미에서 찾기, 켤 때부터 미리 짓기)
//! - 두 글의 해시로 꾸러미(ShaderPackLibrary)에서 옮긴 셰이더와 되비추기 자료와 그 짝으로 그린 파이프라인의 꼴을 찾는다.
//! - 짝을 지으면 꾸러미에 적힌 파이프라인을 바로 일꾼에게 맡긴다. 그 프로그램을 처음 그릴 때 이미 지어져 있게 한다.
//! - 지은 것(셰이더, 파이프라인)은 장치가 살아 있는 동안 남는다. 프로그램을 지우고 같은 글로 다시 지으면 그것을 쓴다.
//! - 그래픽 API 마다 다른 것(두 단계를 짓는 법, 파이프라인의 꼴, 상태 객체를 짓는 법)은 ShaderBackend 가 준다. 부르는 것이 모두 타입으로 정해져 가상 호출이 없다.
//==============================================================================
use crate::program::ProgramRecord;
use crate::worker::{lock, log_build, BuildJob, BuildPlatform, BuildPriority, BuildResult, BuildSlot, WorkerPool};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{read_sha256, ShaderPackLibrary, ShaderPackPair, ShaderPipeline, ShaderReflection, SourceHash, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::{ProgramDescriptor, RenderState, TargetSignature, TextureFormat, MAXIMUM_COLOR_ATTACHMENT_COUNT};

//==============================================================================
/// 셰이더와 파이프라인을 짓는 데서 그래픽 API 마다 다른 것. (여러 스레드가 나눠 쓴다)
///
/// # 예제
/// 백엔드 하나의 몫을 적고 프로그램을 짓는 데 쓰기
/// ```rust
/// use std::sync::Arc;
/// use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderPackLibrary, ShaderPackPair, ShaderPipeline, ShaderTarget};
/// use vanilla::graphicsdevice::{ProgramDescriptor, RenderState, TargetSignature};
/// use vanilla_backendshared::*;
///
/// struct MyShaders;
///
/// impl BuildPlatform for MyShaders {
/// 	const DEVICE_NAME: &'static str = "My API";
/// 	const THREAD_NAME: &'static str = "my-shader-builder";
/// 	const BUILD_LOG_VARIABLE: &'static str = "MY_BUILD_LOG";
/// }
///
/// #[derive(Clone, PartialEq, Eq, Hash)]
/// struct MyShape {
/// 	state: RenderState,
/// 	target: TargetSignature,
/// }
///
/// impl ShaderBackend for MyShaders {
/// 	type Code = Arc<ShaderCode>;
/// 	type Shape = MyShape;
/// 	type Pipeline = Arc<MyShape>;
/// 	type UniformSlice = (u32, usize);
///
/// 	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<Arc<ShaderCode>> {
/// 		let index = pair.code_list.iter().position(|code| code.target == ShaderTarget::Spirv).ok_or_else(|| format!("no SPIR-V for {}", label))?;
/// 		Ok(Arc::new(pair.code_list.swap_remove(index)))
/// 	}
///
/// 	fn describe_packed_pipeline(&self, shader: &BuiltShader<Self>, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<MyShape> {
/// 		let target = if pipeline.is_screen { *screen_target } else { pipeline.target };
/// 		Some(MyShape { state: reduce_state(&pipeline.state, &shader.reflection, &target), target })
/// 	}
///
/// 	fn plan_pipeline(&self, _label: &str, _shader: &BuiltShader<Self>, shape: &MyShape) -> BuildResult<BuildJob<Arc<MyShape>>> {
/// 		let shape = shape.clone();
/// 		// Runs on any thread. Create the pipeline object here.
/// 		Ok(Box::new(move || Ok(Arc::new(shape))))
/// 	}
/// }
///
/// // When the device is created.
/// let library = ShaderPackLibrary::new(ShaderTarget::Spirv);
/// let builder = ShaderBuilder::new(MyShaders, library, TargetSignature::EMPTY);
/// builder.build_ahead();
/// let mut program_table: SlotTable<ProgramRecord<MyShaders>> = SlotTable::new();
///
/// // In GraphicsDevice::create_program. The pack has no such shader here, so this gives a reason.
/// let descriptor = ProgramDescriptor { label: "example", vertex_source: "", fragment_source: "", attribute_locations: &[], uniform_blocks: &[], is_deferred: false };
/// let index = builder.open_program(&descriptor).map(|record| program_table.insert(record));
/// assert!(index.is_err());
/// ```
//==============================================================================
pub trait ShaderBackend: BuildPlatform + Sized + Send + Sync {
	/// 지은 두 단계. (Metal 은 함수, DirectX 12 는 DXIL. 파이프라인을 짓는 데 쓴다)
	type Code: Clone + Send + 'static;

	/// 파이프라인의 꼴. (같으면 상태 객체 하나를 나눠 쓴다)
	/// - 번호(손잡이)를 넣지 않는다. 그래야 프로그램을 지우고 다시 지어도, 꾸러미를 보고 프로그램보다 먼저 지은 것도 같은 꼴이다.
	type Shape: Clone + Eq + Hash + Send + 'static;

	/// 파이프라인의 상태 객체. (참조 수를 세는 손잡이)
	type Pipeline: Clone + Send + 'static;

	/// 느슨한 유니폼을 올린 자리. (한 번 쓰고 버리는 버퍼의 한 도막)
	type UniformSlice;

	//==============================================================================
	/// 꾸러미에서 읽은 짝의 두 단계 짓기. (어느 스레드에서나)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `pair`: 짝. (표적의 코드를 꺼내 가도 된다, 나머지는 그대로 둔다)
	///
	/// # 돌려줌
	/// 지은 것. 표적의 코드가 없거나 짓지 못하면 까닭.
	//==============================================================================
	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<Self::Code>;

	//==============================================================================
	/// 꾸러미에 적힌 파이프라인의 꼴. (그릴 때 고른 것과 같은 꼴이 나와야 미리 지은 것을 쓴다)
	///
	/// # 인자
	/// - `shader`: 지은 셰이더.
	/// - `pipeline`: 적힌 것. (속성의 자리가 구운 자리다)
	/// - `screen_target`: 이 장치의 화면의 꼴. (화면으로 적힌 것에 쓴다)
	///
	/// # 돌려줌
	/// 꼴. 이 GPU 가 받지 않는 형식이나 표본 수면 None. (다른 기계에서 적은 것에는 그런 것이 있을 수 있다)
	//==============================================================================
	fn describe_packed_pipeline(&self, shader: &BuiltShader<Self>, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<Self::Shape>;

	//==============================================================================
	/// 파이프라인을 짓는 일. (이 함수는 부른 스레드에서, 돌려준 일은 어느 스레드에서나 돈다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `shader`: 지은 셰이더.
	/// - `shape`: 꼴.
	///
	/// # 돌려줌
	/// 일. 맡길 것도 없이 틀렸으면 까닭.
	//==============================================================================
	fn plan_pipeline(&self, label: &str, shader: &BuiltShader<Self>, shape: &Self::Shape) -> BuildResult<BuildJob<Self::Pipeline>>;
}

/// 파이프라인의 자리.
pub type PipelineSlot<B> = Arc<BuildSlot<<B as ShaderBackend>::Pipeline, B>>;

/// 지은 셰이더. (뒤 스레드에서 넘어온다)
pub struct BuiltShader<B: ShaderBackend> {
	/// 정점과 조각 글의 해시. (같으면 같은 셰이더다)
	pub hashes: [SourceHash; 2],
	/// 되비추기 자료.
	pub reflection: Arc<ShaderReflection>,
	/// 지은 두 단계.
	pub code: B::Code,
	/// 꾸러미에 적힌 파이프라인. (일꾼에게 맡겨 둔 것)
	pipeline_list: Arc<[PipelineSlot<B>]>,
}

impl<B: ShaderBackend> Clone for BuiltShader<B> {
	//==============================================================================
	/// 베끼기. (손잡이만 는다)
	//==============================================================================
	fn clone(&self) -> BuiltShader<B> {
		BuiltShader { hashes: self.hashes, reflection: self.reflection.clone(), code: self.code.clone(), pipeline_list: self.pipeline_list.clone() }
	}
}

impl<B: ShaderBackend> BuiltShader<B> {
	//==============================================================================
	/// 꾸러미에 적힌 파이프라인이 없는 셰이더.
	///
	/// # 인자
	/// - `hashes`: 정점과 조각 글의 해시.
	/// - `reflection`: 되비추기 자료.
	/// - `code`: 지은 두 단계.
	//==============================================================================
	pub fn new(hashes: [SourceHash; 2], reflection: ShaderReflection, code: B::Code) -> BuiltShader<B> {
		BuiltShader { hashes, reflection: Arc::new(reflection), code, pipeline_list: Arc::default() }
	}

	//==============================================================================
	/// 꾸러미에 적힌 파이프라인까지 다 지었는지. (짓지 못한 것도 끝난 것이다, 그릴 때 까닭을 준다)
	//==============================================================================
	pub(crate) fn has_pipelines(&self) -> bool {
		self.pipeline_list.iter().all(|pipeline| pipeline.is_finished())
	}
}

/// 같은 열쇠의 것을 한 번만 짓는 표.
pub type BuildTable<K, T, B> = Mutex<HashMap<K, Arc<BuildSlot<T, B>>>>;

//==============================================================================
/// 고정 상태에서 이 판과 셰이더에 뜻이 없는 것 지우기. (같은 그림이 되는 상태가 같은 파이프라인의 꼴이 되게)
/// - 셰이더가 내지 않는 색 판의 비트, 없는 깊이와 스텐실 판의 시험, 멀티샘플이 아닌 판의 알파로 표본 덮기를 지운다.
///
/// # 인자
/// - `state`: 고정 상태.
/// - `reflection`: 되비추기 자료.
/// - `target`: 판의 꼴.
//==============================================================================
pub fn reduce_state(state: &RenderState, reflection: &ShaderReflection, target: &TargetSignature) -> RenderState {
	let maximum_count = MAXIMUM_COLOR_ATTACHMENT_COUNT as u32;
	let output_mask = reflection.outputs.iter().fold(0u32, |mask, output| mask | ((1u32 << output.count.min(maximum_count)) - 1) << output.location.min(maximum_count)) as u8;
	let has_stencil = target.depth_stencil.is_some_and(TextureFormat::has_stencil);
	RenderState {
		color_attachment_mask: state.color_attachment_mask & output_mask,
		depth: state.depth.filter(|_| target.depth_stencil.is_some()),
		stencil: state.stencil.filter(|_| has_stencil),
		is_alpha_to_coverage: state.is_alpha_to_coverage && target.sample_count > 1,
		..*state
	}
}

/// 셰이더와 파이프라인을 찾고 짓는 것. (여러 스레드가 나눠 쓴다)
pub struct ShaderBuilder<B: ShaderBackend> {
	backend: B,
	library: ShaderPackLibrary,
	workers: WorkerPool<B>,
	/// 화면의 꼴. (꾸러미에 화면으로 적힌 파이프라인을 이 꼴로 짓는다)
	screen_target: TargetSignature,
	/// 두 글의 해시마다의 셰이더.
	pair_table: BuildTable<[SourceHash; 2], BuiltShader<B>, B>,
	/// 꼴마다의 파이프라인.
	pipeline_table: BuildTable<B::Shape, B::Pipeline, B>,
}

impl<B: ShaderBackend> ShaderBuilder<B> {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `backend`: 그래픽 API 마다 다른 것.
	/// - `library`: 셰이더를 찾을 곳.
	/// - `screen_target`: 화면의 꼴.
	//==============================================================================
	pub fn new(backend: B, library: ShaderPackLibrary, screen_target: TargetSignature) -> Arc<ShaderBuilder<B>> {
		Arc::new(ShaderBuilder { backend, library, workers: WorkerPool::default(), screen_target, pair_table: Mutex::default(), pipeline_table: Mutex::default() })
	}

	//==============================================================================
	/// 그래픽 API 마다 다른 것.
	//==============================================================================
	#[inline]
	pub fn get_backend(&self) -> &B {
		&self.backend
	}

	//==============================================================================
	/// 일꾼. (장치가 스스로 쓰는 파이프라인도 여기에 맡긴다)
	//==============================================================================
	pub fn get_workers(&self) -> &WorkerPool<B> {
		&self.workers
	}

	//==============================================================================
	/// 화면의 꼴.
	//==============================================================================
	pub fn get_screen_target(&self) -> &TargetSignature {
		&self.screen_target
	}

	//==============================================================================
	/// 꾸러미에 든 것을 모두 뒤에서 짓기 시작하기. (게임이 프로그램을 짓기 전에, 적을 때 먼저 쓰인 것부터, 부르고 바로 돌아온다)
	/// - 모음이 끄게 했으면(ShaderPackLibrary::set_build_ahead) 하는 일이 없다.
	//==============================================================================
	pub fn build_ahead(self: &Arc<Self>) {
		if !self.library.is_build_ahead() {
			return;
		}
		for hashes in self.library.list_packed() {
			// 줄에 남은 채 장치를 버릴 수 있어 약하게 쥔다.
			let builder = Arc::downgrade(self);
			let slot = BuildSlot::new(move || {
				let builder = builder.upgrade().ok_or("장치를 버렸습니다.")?;
				let pair = builder.library.find_packed(&hashes[VERTEX_STAGE], &hashes[FRAGMENT_STAGE])?.ok_or("꾸러미에 짝이 없습니다.")?;
				let name = pair.name.clone();
				builder.build_pair(&name, pair, BuildPriority::Ahead)
			});
			lock(&self.pair_table).insert(hashes, slot.clone());
			self.workers.add(slot, BuildPriority::Ahead);
		}
	}

	//==============================================================================
	/// 맡긴 것을 모두 짓기. (이 스레드도 함께 짓는다, 시험과 재기에 쓴다)
	//==============================================================================
	pub fn wait_for_builds(&self) {
		// 짝을 지으면 파이프라인이 생기므로 짝이 먼저다.
		let pair_list: Vec<_> = lock(&self.pair_table).values().cloned().collect();
		pair_list.iter().for_each(|pair| drop(pair.wait()));
		let pipeline_list: Vec<_> = lock(&self.pipeline_table).values().cloned().collect();
		pipeline_list.iter().for_each(|pipeline| drop(pipeline.wait()));
	}

	//==============================================================================
	/// 다 지은 파이프라인의 수.
	//==============================================================================
	pub fn read_pipeline_count(&self) -> usize {
		lock(&self.pipeline_table).values().filter(|pipeline| pipeline.is_finished()).count()
	}

	//==============================================================================
	/// 프로그램의 기억 짓기. (GraphicsDevice::create_program 이 부른다)
	/// - 바로 지을 것이면 셰이더를 짓고 돌아온다. 맡길 것(is_deferred)이면 일꾼에게 맡기고 바로 돌아온다.
	/// - 받은 것은 아직 표가 서지 않은 것이다. ProgramRecord::finish 로 끝낸다.
	///
	/// # 인자
	/// - `descriptor`: 지을 프로그램.
	///
	/// # 돌려줌
	/// 프로그램의 기억. 바로 지을 것을 짓지 못했으면 까닭.
	//==============================================================================
	pub fn open_program(self: &Arc<Self>, descriptor: &ProgramDescriptor) -> BuildResult<ProgramRecord<B>> {
		if !descriptor.is_deferred {
			let start_instant = Instant::now();
			let (shader, is_ready) = B::run(|| self.build(descriptor.label, descriptor.vertex_source, descriptor.fragment_source))?;
			if !is_ready {
				log_build::<B>("셰이더", descriptor.label, start_instant);
			}
			return Ok(ProgramRecord::new(descriptor, BuildSlot::new_done(shader)));
		}
		// 줄에 남은 채 장치를 버릴 수 있어 약하게 쥔다.
		let builder = Arc::downgrade(self);
		let [label, vertex_source, fragment_source] = [descriptor.label, descriptor.vertex_source, descriptor.fragment_source].map(String::from);
		let slot = BuildSlot::new(move || builder.upgrade().ok_or("장치를 버렸습니다.")?.build(&label, &vertex_source, &fragment_source).map(|(shader, _)| shader));
		self.workers.add(slot.clone(), BuildPriority::Requested);
		Ok(ProgramRecord::new(descriptor, slot))
	}

	//==============================================================================
	/// 두 글로 짓기. (끝날 때까지 기다린다. 미리 짓기가 이미 지었으면 바로 돌아온다. 파이프라인은 기다리지 않는다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `vertex_source`: 정점 셰이더의 글. (GLSL ES 3.00)
	/// - `fragment_source`: 조각 셰이더의 글.
	///
	/// # 돌려줌
	/// 지은 셰이더와, 이미 지어져 있었는지. 꾸러미에 없거나 짓지 못하면 까닭.
	//==============================================================================
	pub fn build(&self, label: &str, vertex_source: &str, fragment_source: &str) -> BuildResult<(BuiltShader<B>, bool)> {
		let hashes = [vertex_source, fragment_source].map(|source| read_sha256(source.as_bytes()));
		let known_slot = lock(&self.pair_table).get(&hashes).cloned();
		if let Some(slot) = known_slot {
			let is_ready = slot.is_finished();
			// 미리 짓다가 실패한 것은 아래에서 제 이름으로 다시 지어 까닭을 준다.
			if let Ok(shader) = slot.wait() {
				// 곧 그릴 것이라 줄의 앞으로 옮긴다.
				for pipeline in shader.pipeline_list.iter().filter(|pipeline| !pipeline.is_finished()) {
					self.workers.add(pipeline.clone(), BuildPriority::Requested);
				}
				return Ok((shader, is_ready));
			}
		}
		let pair = match self.library.find_packed(&hashes[VERTEX_STAGE], &hashes[FRAGMENT_STAGE])? {
			Some(pair) => pair,
			None => self.library.find(label, vertex_source, fragment_source)?,
		};
		let shader = self.build_pair(label, pair, BuildPriority::Requested)?;
		lock(&self.pair_table).insert(hashes, BuildSlot::new_done(shader.clone()));
		Ok((shader, false))
	}

	//==============================================================================
	/// 꾸러미에서 읽은 짝 짓기. (두 단계를 짓고, 적힌 파이프라인 가운데 이 GPU 가 받는 것을 일꾼에게 맡긴다)
	//==============================================================================
	fn build_pair(&self, label: &str, mut pair: ShaderPackPair, priority: BuildPriority) -> BuildResult<BuiltShader<B>> {
		let code = self.backend.build_code(label, &mut pair)?;
		let mut shader = BuiltShader::new([pair.vertex_hash, pair.fragment_hash], pair.reflection, code);
		let shape_list = pair.pipelines.iter().filter_map(|pipeline| self.backend.describe_packed_pipeline(&shader, pipeline, &self.screen_target));
		// 짓기도 전에 틀린 것은 그릴 때 까닭을 준다.
		let pipeline_list: Arc<[_]> = shape_list.filter_map(|shape| self.open_pipeline(label, &shader, shape).ok()).collect();
		match priority {
			BuildPriority::Requested => pipeline_list.iter().for_each(|pipeline| self.workers.add(pipeline.clone(), BuildPriority::Requested)),
			// 뒤에 선 짝들보다 먼저 짓는다. 짝은 쓰인 차례로 서 있어, 첫 화면에 쓰는 것이 끝까지 먼저 지어진다.
			BuildPriority::Ahead => pipeline_list.iter().rev().for_each(|pipeline| self.workers.add_next(pipeline.clone())),
		}
		shader.pipeline_list = pipeline_list;
		Ok(shader)
	}

	//==============================================================================
	/// 파이프라인의 자리. (처음 보는 꼴이면 더한다, 짓기는 자리를 기다리거나 일꾼에게 맡길 때 시작한다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `shader`: 셰이더.
	/// - `shape`: 꼴.
	///
	/// # 돌려줌
	/// 자리. 맡길 것도 없이 틀렸으면 까닭.
	//==============================================================================
	pub fn open_pipeline(&self, label: &str, shader: &BuiltShader<B>, shape: B::Shape) -> BuildResult<PipelineSlot<B>> {
		let known_slot = lock(&self.pipeline_table).get(&shape).cloned();
		if let Some(slot) = known_slot {
			return Ok(slot);
		}
		let slot = BuildSlot::new(self.backend.plan_pipeline(label, shader, &shape)?);
		// 그사이 다른 스레드가 더했으면 그것을 쓴다.
		Ok(lock(&self.pipeline_table).entry(shape).or_insert(slot).clone())
	}

	//==============================================================================
	/// 파이프라인 짓기를 일꾼에게 맡기기. (GraphicsDevice::prepare_pipeline 이 부른다, 짓지 못한 까닭은 고를 때 준다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `shader`: 셰이더.
	/// - `shape`: 꼴.
	//==============================================================================
	pub fn prepare_pipeline(&self, label: &str, shader: &BuiltShader<B>, shape: B::Shape) {
		if let Ok(slot) = self.open_pipeline(label, shader, shape) {
			self.workers.add(slot, BuildPriority::Requested);
		}
	}
}
