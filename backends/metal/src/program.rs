//==============================================================================
//! 프로그램. (구운 셰이더를 찾아 짓기, 유니폼의 그림자 블록, 이름 물음)
//! - 두 글의 해시로 꾸러미(ShaderPackLibrary)에서 옮긴 셰이더와 되비추기 자료와 그 짝으로 그린 파이프라인의 꼴을 찾는다. 셰이더는 미리 컴파일한 metallib 이고, 없거나 읽지 못하면 MSL 글을 짓는다. 같은 MSL 은 한 번만 짓고 함수를 나눠 쓴다.
//! - 셰이더를 지으면 꾸러미에 적힌 파이프라인을 바로 일꾼에게 맡긴다. 그 프로그램을 처음 그릴 때 이미 지어져 있게 한다.
//! - 맡기기(is_deferred)는 찾기부터 짓기까지 모두 일꾼이 한다. 그래서 개발 때 그 자리에서 굽는 시간도 그리는 스레드를 막지 않는다.
//! - 지은 것(셰이더, 파이프라인)은 장치가 살아 있는 동안 남는다. 프로그램을 지우고 같은 글로 다시 지으면 그것을 쓴다.
//! - 느슨한 유니폼은 단계마다의 블록 바이트에 적어 두고, 바뀐 블록만 그리기 앞에 고리 버퍼로 올린다.
//==============================================================================
use crate::memory::{BufferSlice, MetalDeviceObject};
use crate::pipeline::{build_pipeline, describe_packed_pipeline, MetalPipeline, PipelinePlan, PipelineShape};
use crate::worker::{lock, BuildPriority, BuildResult, BuildSlot, WorkerPool};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_foundation::{NSError, NSString};
use objc2_metal::{MTLCompileOptions, MTLDataType, MTLDevice, MTLFunction, MTLFunctionConstantValues, MTLGPUFamily, MTLLanguageVersion, MTLLibrary};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use vanilla::graphicsdevice::shaderpack::{read_msl_build_options, read_msl_edge_guard, read_msl_screen_axis, read_sha256, MslBuildOptions, ShaderComponent, ShaderPackLibrary, ShaderPackPair, ShaderReflection, ShaderTarget, ShaderUniformLocation, ShaderUniformPlace, ShaderValueType, SourceHash, FRAGMENT_STAGE, MSL_EDGE_CONSTANT_INDEX, MSL_SCREEN_CONSTANT_INDEX, VERTEX_STAGE};
use vanilla::graphicsdevice::{PipelineDescriptor, ProgramDescriptor, TargetSignature, TextureShape, UniformValue};

/// Metal 의 셰이더 함수.
pub(crate) type MetalFunction = Retained<ProtocolObject<dyn MTLFunction>>;
/// Metal 의 셰이더 라이브러리.
pub(crate) type MetalLibrary = Retained<ProtocolObject<dyn MTLLibrary>>;

/// 유니폼 자리의 번호에서 샘플러를 가르는 비트.
const SAMPLER_LOCATION_BIT: u32 = 1 << 31;
/// 유니폼 자리의 번호에서 배열의 원소가 차지하는 비트 수.
const LOCATION_ELEMENT_BIT_COUNT: u32 = 16;
/// 단계의 이름. (정점, 조각, 오류 글과 이름표에 쓴다)
const STAGE_NAME_LIST: [&str; 2] = ["정점", "조각"];

/// 읽지 못한 metallib 를 알렸는지. (프로세스에 한 번만 알린다)
static IS_LIBRARY_ERROR_TOLD: AtomicBool = AtomicBool::new(false);

extern "C" {
	/// 바이트를 베껴 담은 dispatch_data 짓기. (libSystem, 놓는 법이 비면 베낀다)
	fn dispatch_data_create(buffer: *const c_void, byte_count: usize, queue: *mut c_void, destructor: *mut c_void) -> *mut AnyObject;
}

/// 다 지은 셰이더. (뒤 스레드에서 넘어온다)
#[derive(Clone)]
pub(crate) struct BuiltShader {
	pub(crate) reflection: Arc<ShaderReflection>,
	/// 정점과 조각.
	pub(crate) stages: [BuiltStage; 2],
	/// 꾸러미에 적힌 파이프라인. (일꾼에게 맡겨 둔 것)
	pipeline_list: Arc<[Arc<BuildSlot<MetalPipeline>>]>,
}

impl BuiltShader {
	//==============================================================================
	/// 꾸러미에 적힌 파이프라인까지 다 지었는지. (짓지 못한 것도 끝난 것이다, 그릴 때 까닭을 준다)
	//==============================================================================
	fn has_pipelines(&self) -> bool {
		self.pipeline_list.iter().all(|pipeline| pipeline.is_finished())
	}
}

/// 지은 셰이더의 한 단계.
#[derive(Clone)]
pub(crate) struct BuiltStage {
	/// 구운 글의 해시. (같으면 같은 함수다)
	pub(crate) source_hash: SourceHash,
	/// 렌더 판에 그릴 때의 함수.
	pub(crate) function: MetalFunction,
	/// 화면에 그릴 때의 함수. (y 의 방향을 읽는 조각 셰이더만 따로 있다, shaderpack.rs 의 '화면에 바로 그리는 Metal 의 조각 셰이더')
	pub(crate) screen_function: Option<MetalFunction>,
	/// 화면의 함수가 화면의 높이를 읽는지.
	pub(crate) reads_screen_height: bool,
}

/// 같은 열쇠의 것을 한 번만 짓는 표.
type BuildTable<K, T> = Mutex<HashMap<K, Arc<BuildSlot<T>>>>;

/// 셰이더와 파이프라인을 찾고 짓는 것. (여러 스레드가 나눠 쓴다)
pub(crate) struct ShaderBuilder {
	device: MetalDeviceObject,
	library: ShaderPackLibrary,
	pub(crate) workers: WorkerPool,
	/// 화면의 꼴. (꾸러미에 화면으로 적힌 파이프라인을 이 꼴로 짓는다)
	screen_target: TargetSignature,
	/// 장치가 받는 표본 수.
	sample_count_list: Vec<u32>,
	/// 두 글의 해시마다의 셰이더.
	pair_table: BuildTable<[SourceHash; 2], BuiltShader>,
	/// 단계마다, 구운 글의 해시마다의 함수.
	stage_tables: [BuildTable<SourceHash, BuiltStage>; 2],
	/// 꼴마다의 파이프라인.
	pipeline_table: BuildTable<PipelineShape, MetalPipeline>,
}

impl ShaderBuilder {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `library`: 셰이더를 찾을 곳.
	/// - `screen_target`: 화면의 꼴.
	/// - `sample_count_list`: 장치가 받는 표본 수.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject, library: ShaderPackLibrary, screen_target: TargetSignature, sample_count_list: Vec<u32>) -> Arc<ShaderBuilder> {
		Arc::new(ShaderBuilder { device, library, workers: WorkerPool::default(), screen_target, sample_count_list, pair_table: Mutex::default(), stage_tables: Default::default(), pipeline_table: Mutex::default() })
	}

	//==============================================================================
	/// 꾸러미에 든 것을 모두 뒤에서 짓기 시작하기. (게임이 프로그램을 짓기 전에, 적을 때 먼저 쓰인 것부터, 부르고 바로 돌아온다)
	//==============================================================================
	pub(crate) fn build_ahead(self: &Arc<Self>) {
		for hashes in self.library.list_packed() {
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
	/// 맡긴 것을 모두 짓기. (이 스레드도 함께 짓는다)
	//==============================================================================
	pub(crate) fn wait_for_builds(&self) {
		// 짝을 지으면 파이프라인이 생기므로 짝이 먼저다.
		let pair_list: Vec<_> = lock(&self.pair_table).values().cloned().collect();
		pair_list.iter().for_each(|pair| drop(pair.wait()));
		let pipeline_list: Vec<_> = lock(&self.pipeline_table).values().cloned().collect();
		pipeline_list.iter().for_each(|pipeline| drop(pipeline.wait()));
	}

	//==============================================================================
	/// 다 지은 파이프라인의 수.
	//==============================================================================
	pub(crate) fn read_pipeline_count(&self) -> usize {
		lock(&self.pipeline_table).values().filter(|pipeline| pipeline.is_finished()).count()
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
	/// 지은 셰이더와, 이미 지어져 있었는지. 꾸러미에 없거나 MSL 을 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn build(&self, label: &str, vertex_source: &str, fragment_source: &str) -> BuildResult<(BuiltShader, bool)> {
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
	fn build_pair(&self, label: &str, mut pair: ShaderPackPair, priority: BuildPriority) -> BuildResult<BuiltShader> {
		let mut take_code = |target: ShaderTarget| pair.code_list.iter().position(|code| code.target == target).map(|index| pair.code_list.swap_remove(index));
		let code = take_code(ShaderTarget::Msl).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 MSL 이 없습니다.", label))?;
		let (vertex_library, fragment_library) = take_code(ShaderTarget::Metallib).map(|code| (code.vertex, code.fragment)).unzip();
		let stages = [self.build_stage(label, VERTEX_STAGE, code.vertex, vertex_library)?, self.build_stage(label, FRAGMENT_STAGE, code.fragment, fragment_library)?];
		let shape_list = pair.pipelines.iter().map(|pipeline| describe_packed_pipeline(&pair.reflection, &stages, pipeline, &self.screen_target)).filter(|shape| shape.is_target_supported(&self.device, &self.sample_count_list));
		let pipeline_list: Arc<[_]> = shape_list.map(|shape| self.open_pipeline(label, &stages, shape)).collect();
		match priority {
			BuildPriority::Requested => pipeline_list.iter().for_each(|pipeline| self.workers.add(pipeline.clone(), BuildPriority::Requested)),
			// 뒤에 선 짝들보다 먼저 짓는다. 짝은 쓰인 차례로 서 있어, 첫 화면에 쓰는 것이 끝까지 먼저 지어진다.
			BuildPriority::Ahead => pipeline_list.iter().rev().for_each(|pipeline| self.workers.add_next(pipeline.clone())),
		}
		Ok(BuiltShader { reflection: Arc::new(pair.reflection), stages, pipeline_list })
	}

	//==============================================================================
	/// 셰이더의 한 단계 짓기. (같은 글을 다른 스레드가 짓는 중이면 그것을 기다린다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `stage`: 단계.
	/// - `source`: 구운 MSL.
	/// - `library_bytes`: 미리 컴파일한 것. (없으면 None)
	//==============================================================================
	fn build_stage(&self, label: &str, stage: usize, source: Vec<u8>, library_bytes: Option<Vec<u8>>) -> BuildResult<BuiltStage> {
		let source_hash = read_sha256(&source);
		let input = StageInput { device: self.device.clone(), label: String::from(label), stage, source_hash, source, library_bytes };
		let mut stage_table = lock(&self.stage_tables[stage]);
		if let Some(slot) = stage_table.get(&source_hash).cloned() {
			drop(stage_table);
			// 다른 이름으로 짓다가 실패한 것은 제 이름으로 다시 지어 까닭을 준다.
			return slot.wait().or_else(|_| input.build());
		}
		let slot = BuildSlot::new(move || input.build());
		stage_table.insert(source_hash, slot.clone());
		drop(stage_table);
		slot.wait()
	}

	//==============================================================================
	/// 파이프라인의 자리. (처음 보는 꼴이면 더한다, 짓기는 자리를 기다리거나 일꾼에게 맡길 때 시작한다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `stages`: 정점과 조각.
	/// - `shape`: 꼴.
	//==============================================================================
	pub(crate) fn open_pipeline(&self, label: &str, stages: &[BuiltStage; 2], shape: PipelineShape) -> Arc<BuildSlot<MetalPipeline>> {
		let mut pipeline_table = lock(&self.pipeline_table);
		if let Some(slot) = pipeline_table.get(&shape) {
			return slot.clone();
		}
		let (device, plan) = (self.device.clone(), PipelinePlan::new(label, stages, shape.clone()));
		let slot = BuildSlot::new(move || build_pipeline(&device, &plan));
		pipeline_table.insert(shape, slot.clone());
		slot
	}
}

/// 구운 글에 든 함수 상수.
#[derive(Clone, Copy)]
struct SourceConstants {
	/// 화면의 축을 더한 글인지와, 화면의 높이를 읽는지. (read_msl_screen_axis 의 답)
	screen_axis: Option<bool>,
	/// 나눠 쓰는 모서리를 바르게 칠하는 글인지. (read_msl_edge_guard 의 답)
	has_edge_guard: bool,
}

//==============================================================================
/// 이웃한 삼각형이 나눠 쓰는 모서리의 화소를 삼각형마다 칠하지 않는 GPU 인지. (애플 GPU, 무게중심 자리를 읽으면 바르다, shaderpack.rs 의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더')
//==============================================================================
fn merges_shared_edges(device: &ProtocolObject<dyn MTLDevice>) -> bool {
	device.supportsFamily(MTLGPUFamily::Apple1) && device.supportsShaderBarycentricCoordinates()
}

/// 단계 하나를 짓는 데 드는 것.
struct StageInput {
	device: MetalDeviceObject,
	label: String,
	stage: usize,
	source_hash: SourceHash,
	/// 구운 MSL.
	source: Vec<u8>,
	/// 미리 컴파일한 것.
	library_bytes: Option<Vec<u8>>,
}

impl StageInput {
	//==============================================================================
	/// 짓기. (미리 컴파일한 것을 싣고, 없거나 싣지 못하면 글을 짓는다)
	//==============================================================================
	fn build(self) -> BuildResult<BuiltStage> {
		let stage_name = STAGE_NAME_LIST[self.stage];
		let source = std::str::from_utf8(&self.source).map_err(|_| format!("프로그램 '{}' 의 {} 셰이더가 글이 아닙니다.", self.label, stage_name))?;
		let constants = SourceConstants { screen_axis: read_msl_screen_axis(source), has_edge_guard: read_msl_edge_guard(source) };
		if let Some(library_bytes) = &self.library_bytes {
			match load_library(&self.device, library_bytes).and_then(|library| self.take_functions(&library, constants)) {
				Ok(built_stage) => {
					return Ok(built_stage);
				}
				Err(error) => {
					if !IS_LIBRARY_ERROR_TOLD.swap(true, Ordering::Relaxed) {
						eprintln!("Metal 장치: 미리 컴파일한 셰이더를 읽지 못해 글로 짓습니다. (처음 것 '{}' 의 {} 셰이더, {})", self.label, stage_name, error);
					}
				}
			}
		}
		let library = build_library(&self.device, source, read_msl_build_options(self.stage, source)).map_err(|error| format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더 (MSL)\n{}", self.label, stage_name, error))?;
		self.take_functions(&library, constants)
	}

	//==============================================================================
	/// 라이브러리에서 판의 함수와 화면의 함수 꺼내기.
	///
	/// # 인자
	/// - `library`: 라이브러리.
	/// - `constants`: 글에 든 함수 상수.
	//==============================================================================
	fn take_functions(&self, library: &ProtocolObject<dyn MTLLibrary>, constants: SourceConstants) -> BuildResult<BuiltStage> {
		let function = self.take_function(library, constants, false)?;
		let screen_function = constants.screen_axis.map(|_| self.take_function(library, constants, true)).transpose()?;
		Ok(BuiltStage { source_hash: self.source_hash, function, screen_function, reads_screen_height: constants.screen_axis == Some(true) })
	}

	//==============================================================================
	/// 라이브러리에서 함수 꺼내기.
	///
	/// # 인자
	/// - `library`: 라이브러리.
	/// - `constants`: 글에 든 함수 상수.
	/// - `is_screen`: 화면에 그리는 함수인지. (화면의 축을 더하지 않은 글이면 거짓)
	//==============================================================================
	fn take_function(&self, library: &ProtocolObject<dyn MTLLibrary>, constants: SourceConstants, mut is_screen: bool) -> BuildResult<MetalFunction> {
		let stage_name = STAGE_NAME_LIST[self.stage];
		let entry_name = NSString::from_str(ShaderTarget::Msl.get_entry_name());
		let write_missing = || format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더에 함수 {} 이 없습니다.", self.label, stage_name, ShaderTarget::Msl.get_entry_name());
		let function = if constants.screen_axis.is_some() || constants.has_edge_guard {
			let values = MTLFunctionConstantValues::new();
			let mut is_edge_guarded = merges_shared_edges(&self.device);
			// SAFETY: 두 번호의 상수는 저마다 bool 하나다. (shaderpack.rs 의 약속)
			unsafe {
				values.setConstantValue_type_atIndex(NonNull::from(&mut is_screen).cast(), MTLDataType::Bool, MSL_SCREEN_CONSTANT_INDEX as usize);
				values.setConstantValue_type_atIndex(NonNull::from(&mut is_edge_guarded).cast(), MTLDataType::Bool, MSL_EDGE_CONSTANT_INDEX as usize);
			}
			library.newFunctionWithName_constantValues_error(&entry_name, &values).map_err(|error| format!("{} {}", write_missing(), error.localizedDescription()))?
		}
		else {
			library.newFunctionWithName(&entry_name).ok_or_else(write_missing)?
		};
		function.setLabel(Some(&NSString::from_str(&format!("{} {}{}", self.label, stage_name, if is_screen { " (화면)" } else { "" }))));
		Ok(function)
	}
}

//==============================================================================
/// MSL 글로 라이브러리 짓기. (MSL 2.3)
///
/// # 인자
/// - `device`: 장치.
/// - `source`: 글.
/// - `build_options`: 컴파일하는 선택. (셈의 빠르기는 setMathMode 가 새 운영체제에만 있어 어디에나 있는 옛 이름으로 정한다)
//==============================================================================
pub(crate) fn build_library(device: &ProtocolObject<dyn MTLDevice>, source: &str, build_options: MslBuildOptions) -> BuildResult<MetalLibrary> {
	let options = MTLCompileOptions::new();
	options.setLanguageVersion(MTLLanguageVersion::Version2_3);
	options.setPreserveInvariance(build_options.preserves_invariance);
	#[allow(deprecated)]
	options.setFastMathEnabled(!build_options.is_math_strict);
	device.newLibraryWithSource_options_error(&NSString::from_str(source), Some(&options)).map_err(|error| error.localizedDescription().to_string())
}

//==============================================================================
/// 장치가 스스로 쓰는 셰이더 읽기. (ownshaders.metal 을 미리 컴파일해 둔 것, 읽지 못하면 글을 짓는다)
/// - 설치하고 처음 켠 게임에서 MSL 의 컴파일러를 깨우는 데만 0.2 초 넘게 걸린다. 꾸러미가 metallib 면 그것을 한 번도 부르지 않는다.
//==============================================================================
pub(crate) fn open_own_library(device: &ProtocolObject<dyn MTLDevice>) -> BuildResult<MetalLibrary> {
	load_library(device, include_bytes!("ownshaders.metallib")).or_else(|_| build_own_library(device, include_str!("ownshaders.metal")))
}

//==============================================================================
/// 장치가 스스로 쓰는 MSL 짓기. (빠른 셈으로)
//==============================================================================
pub(crate) fn build_own_library(device: &ProtocolObject<dyn MTLDevice>, source: &str) -> BuildResult<MetalLibrary> {
	build_library(device, source, MslBuildOptions { is_math_strict: false, preserves_invariance: false })
}

//==============================================================================
/// 미리 컴파일한 metallib 의 바이트에서 라이브러리 읽기.
///
/// # 인자
/// - `device`: 장치.
/// - `bytes`: metallib 파일의 내용.
///
/// # 돌려줌
/// 라이브러리. 깨졌거나 이 운영체제가 모르는 판이면 까닭.
//==============================================================================
fn load_library(device: &ProtocolObject<dyn MTLDevice>, bytes: &[u8]) -> BuildResult<MetalLibrary> {
	// 애플의 표시로 시작하지 않는 것은 넘기지 않는다. (검사 층은 오류 대신 멈춘다)
	if !bytes.starts_with(b"MTLB") {
		return Err(String::from("metallib 가 아닙니다."));
	}
	// SAFETY: 바이트는 베껴지고, 받은 것은 새로 지은 것 하나다. (dispatch_data 는 Objective-C 의 물건이다)
	unsafe {
		let data = dispatch_data_create(bytes.as_ptr().cast(), bytes.len(), std::ptr::null_mut(), std::ptr::null_mut());
		let data: Retained<AnyObject> = Retained::from_raw(data).ok_or("바이트를 담지 못했습니다.")?;
		let library: Result<MetalLibrary, Retained<NSError>> = msg_send![device, newLibraryWithData: &*data, error: _];
		library.map_err(|error| error.localizedDescription().to_string())
	}
}

/// 프로그램의 샘플러 하나. (배열은 원소마다 하나)
#[derive(Clone, Copy)]
pub(crate) struct SamplerBinding {
	pub(crate) shape: TextureShape,
	pub(crate) component: ShaderComponent,
	pub(crate) is_compare: bool,
	/// 정점과 조각의 자리.
	pub(crate) slots: [Option<u32>; 2],
	/// 읽을 텍스처 유닛. (GL 처럼 처음 값은 0)
	pub(crate) unit: u32,
}

/// 이름 있는 유니폼 블록 하나.
#[derive(Clone, Copy)]
pub(crate) struct BlockBinding {
	pub(crate) byte_count: u32,
	/// 정점과 조각의 자리.
	pub(crate) bindings: [Option<u32>; 2],
	/// 읽을 묶는 번호. (GL 처럼 처음 값은 0)
	pub(crate) block_binding: u32,
}

/// 느슨한 유니폼을 모은 블록 하나.
pub(crate) struct LooseBlock {
	pub(crate) binding: u32,
	bytes: Vec<u8>,
	/// 마지막으로 올린 자리와 그 차례. (값이 바뀌면 None)
	pub(crate) uploaded: Option<(BufferSlice, u64)>,
}

impl LooseBlock {
	//==============================================================================
	/// 블록의 내용.
	//==============================================================================
	#[inline]
	pub(crate) fn get_bytes(&self) -> &[u8] {
		&self.bytes
	}

	//==============================================================================
	/// 원소 하나 쓰기. (열마다 자리에 옮기고, 값이 달라졌을 때만 다시 올리게 한다)
	///
	/// # 인자
	/// - `place`: 유니폼의 자리.
	/// - `element`: 배열의 원소.
	/// - `element_bytes`: 원소의 바이트. (열이 빈틈없이 이어진다)
	/// - `column_byte_count`: 열 하나의 바이트.
	//==============================================================================
	#[inline]
	fn store(&mut self, place: &ShaderUniformPlace, element: usize, element_bytes: &[u8], column_byte_count: usize) {
		let element_offset = place.byte_offset as usize + element * place.array_stride as usize;
		for (column, column_bytes) in element_bytes.chunks_exact(column_byte_count).enumerate() {
			let column_offset = element_offset + column * place.matrix_stride as usize;
			let target = &mut self.bytes[column_offset..column_offset + column_byte_count];
			if target != column_bytes {
				target.copy_from_slice(column_bytes);
				self.uploaded = None;
			}
		}
	}
}

/// 정점 속성 하나.
#[derive(Clone, Copy)]
pub(crate) struct AttributeBinding {
	/// 정점 묶음에서 읽을 자리. (프로그램을 지을 때 고른 자리)
	pub(crate) location: u32,
	/// 구운 셰이더의 자리.
	pub(crate) baked_location: u32,
	pub(crate) component: ShaderComponent,
}

/// 다 지은 프로그램.
pub(crate) struct Program {
	pub(crate) shader: BuiltShader,
	pub(crate) sampler_list: Vec<SamplerBinding>,
	/// 샘플러의 번호마다 sampler_list 의 첫 칸.
	sampler_first_list: Vec<u32>,
	pub(crate) block_list: Vec<BlockBinding>,
	pub(crate) loose_block_list: [Option<LooseBlock>; 2],
	pub(crate) attribute_list: Vec<AttributeBinding>,
}

/// 프로그램의 상태.
pub(crate) enum ProgramState {
	/// 맡긴 채다.
	Building(Arc<BuildSlot<BuiltShader>>),
	/// 다 지었다.
	Ready(Box<Program>),
}

/// 프로그램 하나의 기억.
pub(crate) struct ProgramRecord {
	pub(crate) label: String,
	pub(crate) state: ProgramState,
	/// 지을 때 준 속성의 자리.
	attribute_location_list: Vec<(String, u32)>,
	/// 지을 때 준 유니폼 블록.
	uniform_block_list: Vec<(String, u32)>,
	/// 다 지은 뒤 미리 지을 파이프라인.
	pub(crate) waiting_pipeline_list: Vec<PipelineDescriptor>,
}

impl ProgramRecord {
	//==============================================================================
	/// 짓기 시작한 프로그램의 기억.
	//==============================================================================
	pub(crate) fn new(descriptor: &ProgramDescriptor, slot: Arc<BuildSlot<BuiltShader>>) -> ProgramRecord {
		let copy_list = |list: &[(&str, u32)]| list.iter().map(|(name, number)| (String::from(*name), *number)).collect();
		ProgramRecord { label: String::from(descriptor.label), state: ProgramState::Building(slot), attribute_location_list: copy_list(descriptor.attribute_locations), uniform_block_list: copy_list(descriptor.uniform_blocks), waiting_pipeline_list: Vec::new() }
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (끝날 때까지 기다린다, 이미 끝냈으면 하는 일이 없다)
	//==============================================================================
	pub(crate) fn finish(&mut self) -> Result<(), String> {
		let ProgramState::Building(slot) = &self.state else {
			return Ok(());
		};
		let mut program = Program::new(slot.wait()?, &self.attribute_location_list);
		for (block_name, block_binding) in &self.uniform_block_list {
			program.set_uniform_block(block_name, *block_binding);
		}
		self.state = ProgramState::Ready(Box::new(program));
		Ok(())
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (기다리지 않는다)
	/// - 꾸러미에 적힌 파이프라인까지 다 지어야 끝난 것이다. 그래서 로딩 동안 끝나기를 기다린 게임은 처음 그릴 때 서지 않는다. 먼저 끝내면(finish) 셰이더만 기다리고 나머지는 뒤에서 이어 짓는다.
	//==============================================================================
	pub(crate) fn is_built(&self) -> bool {
		match &self.state {
			ProgramState::Building(slot) => {
				slot.find_result().is_some_and(|result| result.map_or(true, |shader| shader.has_pipelines()))
			}
			ProgramState::Ready(_) => {
				true
			}
		}
	}

	//==============================================================================
	/// 다 지은 프로그램. (맡긴 채면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_ready(&self) -> Option<&Program> {
		match &self.state {
			ProgramState::Building(_) => {
				None
			}
			ProgramState::Ready(program) => {
				Some(program)
			}
		}
	}

	//==============================================================================
	/// 다 지은 프로그램 고치기. (맡긴 채면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_ready_mut(&mut self) -> Option<&mut Program> {
		match &mut self.state {
			ProgramState::Building(_) => {
				None
			}
			ProgramState::Ready(program) => {
				Some(program)
			}
		}
	}
}

//==============================================================================
/// 속성마다 읽을 자리 정하기. (글에 적힌 자리, 지을 때 준 자리, 나머지는 구운 자리이고 그 자리를 남이 쓰면 빈 자리)
//==============================================================================
fn resolve_attributes(reflection: &ShaderReflection, attribute_location_list: &[(String, u32)]) -> Vec<AttributeBinding> {
	let mut binding_list = Vec::new();
	let mut used_mask = 0u64;
	let mut pending_list = Vec::new();
	for attribute in &reflection.attributes {
		let chosen_location = attribute.source_location.or_else(|| attribute_location_list.iter().find(|(name, _)| *name == attribute.name).map(|(_, location)| *location));
		let column_count = u32::from(attribute.value_type.column_count);
		match chosen_location {
			Some(location) => {
				for column in 0..column_count {
					used_mask |= 1u64 << (location + column).min(63);
					binding_list.push(AttributeBinding { location: location + column, baked_location: attribute.location + column, component: attribute.value_type.component });
				}
			}
			None => {
				pending_list.push(attribute);
			}
		}
	}
	for attribute in pending_list {
		let column_count = u32::from(attribute.value_type.column_count);
		let column_mask = (1u64 << column_count) - 1;
		let location = std::iter::once(attribute.location).chain(0..32).find(|location| used_mask & column_mask << location == 0).unwrap_or(attribute.location);
		used_mask |= column_mask << location;
		binding_list.extend((0..column_count).map(|column| AttributeBinding { location: location + column, baked_location: attribute.location + column, component: attribute.value_type.component }));
	}
	binding_list
}

impl Program {
	//==============================================================================
	/// 지은 셰이더로 프로그램의 표 세우기.
	//==============================================================================
	fn new(shader: BuiltShader, attribute_location_list: &[(String, u32)]) -> Program {
		let reflection = &shader.reflection;
		let mut sampler_list = Vec::new();
		let mut sampler_first_list = Vec::new();
		for sampler in &reflection.samplers {
			sampler_first_list.push(sampler_list.len() as u32);
			sampler_list.extend((0..sampler.count).map(|element| SamplerBinding { shape: sampler.shape, component: sampler.component, is_compare: sampler.is_compare, slots: sampler.slots.map(|slot| slot.map(|slot| slot + element)), unit: 0 }));
		}
		let block_list = reflection.blocks.iter().map(|block| BlockBinding { byte_count: block.byte_count, bindings: block.bindings, block_binding: 0 }).collect();
		let loose_block_list = [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.loose_blocks[stage].map(|block| LooseBlock { binding: block.binding, bytes: vec![0; block.byte_count as usize], uploaded: None }));
		let attribute_list = resolve_attributes(reflection, attribute_location_list);
		Program { sampler_list, sampler_first_list, block_list, loose_block_list, attribute_list, shader }
	}

	//==============================================================================
	/// 유니폼 블록 하나를 묶는 번호에 잇기. (없는 이름이면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 이었으면 true.
	//==============================================================================
	pub(crate) fn set_uniform_block(&mut self, block_name: &str, block_binding: u32) -> bool {
		let block_index = self.shader.reflection.blocks.iter().position(|block| block.name == block_name);
		if let Some(block_index) = block_index {
			self.block_list[block_index].block_binding = block_binding;
		}
		block_index.is_some()
	}

	//==============================================================================
	/// 정점 속성의 자리.
	//==============================================================================
	pub(crate) fn find_attribute(&self, name: &str) -> Option<u32> {
		let baked_location = self.shader.reflection.find_attribute(name)?;
		self.attribute_list.iter().find(|attribute| attribute.baked_location == baked_location).map(|attribute| attribute.location)
	}

	//==============================================================================
	/// 유니폼의 자리 번호. (맨 위 비트가 샘플러, 그 아래 15 비트가 목록의 번호, 아래 16 비트가 배열의 원소)
	//==============================================================================
	pub(crate) fn find_uniform(&self, name: &str) -> Option<u32> {
		let (kind_bit, index, element) = match self.shader.reflection.find_uniform(name)? {
			ShaderUniformLocation::Value { index, element } => (0, index, element),
			ShaderUniformLocation::Sampler { index, element } => (SAMPLER_LOCATION_BIT, index, element),
		};
		Some(kind_bit | index << LOCATION_ELEMENT_BIT_COUNT | element)
	}

	//==============================================================================
	/// 유니폼 쓰기.
	///
	/// # 인자
	/// - `location`: find_uniform 이 준 번호.
	/// - `value`: 값.
	///
	/// # 돌려줌
	/// 샘플러의 유닛이 바뀌었으면 true.
	//==============================================================================
	pub(crate) fn write_uniform(&mut self, location: u32, value: UniformValue) -> bool {
		let element = location & ((1 << LOCATION_ELEMENT_BIT_COUNT) - 1);
		let index = (location & !SAMPLER_LOCATION_BIT) >> LOCATION_ELEMENT_BIT_COUNT;
		if location & SAMPLER_LOCATION_BIT != 0 {
			return self.write_sampler_unit(index as usize, element as usize, value);
		}
		let Some(uniform) = self.shader.reflection.uniforms.get(index as usize) else {
			return false;
		};
		// 타입이 딱 맞는 것은 바로 옮긴다. (그리기마다 쓰는 색과 행렬과 그 배열이 모두 여기다)
		let value_type = uniform.value_type;
		let is_vector = |component: ShaderComponent, count: u8| value_type == ShaderValueType { component, column_count: 1, row_count: count };
		let is_matrix = |length: u8| value_type == ShaderValueType { component: ShaderComponent::Float, column_count: length, row_count: length };
		let word_bytes = match value {
			UniformValue::Float(count, values) if is_vector(ShaderComponent::Float, count) => Some(read_word_bytes(values)),
			UniformValue::Int(count, values) if is_vector(ShaderComponent::Int, count) => Some(read_word_bytes(values)),
			UniformValue::Uint(count, values) if is_vector(ShaderComponent::Uint, count) => Some(read_word_bytes(values)),
			UniformValue::Matrix3(values) if is_matrix(3) => Some(read_word_bytes(values)),
			UniformValue::Matrix4(values) if is_matrix(4) => Some(read_word_bytes(values)),
			_ => None,
		};
		if let Some(word_bytes) = word_bytes {
			let element_byte_count = usize::from(value_type.column_count) * usize::from(value_type.row_count) * 4;
			let element_list = word_bytes.chunks_exact(element_byte_count).take(uniform.count.saturating_sub(element) as usize);
			for (place, block) in uniform.places.iter().zip(&mut self.loose_block_list) {
				if let (Some(place), Some(block)) = (place, block) {
					for (offset, element_bytes) in element_list.clone().enumerate() {
						block.store(place, element as usize + offset, element_bytes, usize::from(value_type.row_count) * 4);
					}
				}
			}
			return false;
		}
		let [vertex_block, fragment_block] = &mut self.loose_block_list;
		let block_bytes = [vertex_block, fragment_block].map(|block| block.as_mut().map_or(&mut [][..], |block| {
			block.uploaded = None;
			&mut block.bytes[..]
		}));
		self.shader.reflection.write_uniform(block_bytes, ShaderUniformLocation::Value { index, element }, value);
		false
	}

	//==============================================================================
	/// 샘플러가 읽을 유닛 쓰기.
	//==============================================================================
	fn write_sampler_unit(&mut self, sampler_index: usize, element: usize, value: UniformValue) -> bool {
		let (UniformValue::Int(1, unit_list), Some(sampler), Some(first)) = (value, self.shader.reflection.samplers.get(sampler_index), self.sampler_first_list.get(sampler_index)) else {
			return false;
		};
		let mut is_changed = false;
		for (binding, unit) in self.sampler_list[*first as usize..(*first + sampler.count) as usize].iter_mut().skip(element).zip(unit_list) {
			is_changed |= binding.unit != *unit as u32;
			binding.unit = *unit as u32;
		}
		is_changed
	}
}

//==============================================================================
/// 32 비트 낱말들의 바이트.
//==============================================================================
#[inline]
fn read_word_bytes<T: Copy>(values: &[T]) -> &[u8] {
	const { assert!(std::mem::size_of::<T>() == 4) };
	// SAFETY: 부르는 쪽은 f32 와 i32 뿐이라 빈틈이 없고, 바이트는 맞춤을 가리지 않는다.
	unsafe { std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), std::mem::size_of_val(values)) }
}
