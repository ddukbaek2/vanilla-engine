//==============================================================================
//! 셰이더 짓기. (metallib 읽기, MSL 짓기, 함수 상수, 짓는 차례에 끼울 것)
//! - 꾸러미에서 짝을 찾고, 파이프라인을 미리 짓고, 같은 것을 한 번만 짓는 차례는 backends/shared 의 ShaderBuilder 다. 여기는 그 차례가 부르는 Metal 의 몫(MetalShaders)이다.
//! - 셰이더는 미리 컴파일한 metallib 이고, 없거나 읽지 못하면 MSL 글을 짓는다. 같은 MSL 은 한 번만 짓고 함수를 나눠 쓴다.
//! - 일꾼의 운영체제 등급은 그리는 스레드(user interactive)와 소리의 바로 아래(user initiated)다. 그래서 둘의 몫은 빼앗지 않고, 다른 프로그램이 코어를 모두 쓰는 때에도 밀리지 않는다.
//!   더 낮은 등급(utility)으로 하면 바쁜 기계에서 미리 짓기가 늦어져, 그리는 스레드가 파이프라인 서른여섯을 짓느라 167 ms 섰다. (이 등급이면 0)
//==============================================================================
use crate::format::read_support;
use crate::memory::{BufferSlice, MetalDeviceObject};
use crate::pipeline::{build_pipeline, describe_packed_pipeline, MetalPipeline, PipelinePlan, PipelineShape};
use objc2::msg_send;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_foundation::{NSError, NSString};
use objc2_metal::{MTLCompileOptions, MTLDataType, MTLDevice, MTLFunction, MTLFunctionConstantValues, MTLGPUFamily, MTLLanguageVersion, MTLLibrary};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use vanilla::graphicsdevice::shaderpack::{read_msl_build_options, read_msl_edge_guard, read_msl_screen_axis, read_sha256, MslBuildOptions, ShaderPackPair, ShaderPipeline, ShaderTarget, SourceHash, FRAGMENT_STAGE, MSL_EDGE_CONSTANT_INDEX, MSL_SCREEN_CONSTANT_INDEX, VERTEX_STAGE};
use vanilla::graphicsdevice::TargetSignature;
use vanilla_backendshared::{lock, BuildJob, BuildPlatform, BuildResult, BuildTable, ShaderBackend};

/// Metal 의 셰이더 함수.
pub(crate) type MetalFunction = Retained<ProtocolObject<dyn MTLFunction>>;
/// Metal 의 셰이더 라이브러리.
pub(crate) type MetalLibrary = Retained<ProtocolObject<dyn MTLLibrary>>;

/// 백엔드가 같이 쓰는 타입에 Metal 의 것을 끼운 이름들.
pub(crate) type BuildSlot<T> = vanilla_backendshared::BuildSlot<T, MetalShaders>;
pub(crate) type WorkerPool = vanilla_backendshared::WorkerPool<MetalShaders>;
pub(crate) type ShaderBuilder = vanilla_backendshared::ShaderBuilder<MetalShaders>;
pub(crate) type BuiltShader = vanilla_backendshared::BuiltShader<MetalShaders>;
pub(crate) type Program = vanilla_backendshared::Program<MetalShaders>;
pub(crate) type ProgramRecord = vanilla_backendshared::ProgramRecord<MetalShaders>;

/// 일꾼의 등급. (qos_class_t 의 QOS_CLASS_USER_INITIATED)
const WORKER_QUALITY_CLASS: u32 = 0x19;
/// 그리는 스레드가 기다리는 스레드의 등급. (qos_class_t 의 QOS_CLASS_USER_INTERACTIVE, 주 스레드와 같다)
const FRAME_QUALITY_CLASS: u32 = 0x21;
/// 단계의 이름. (정점, 조각, 오류 글과 이름표에 쓴다)
const STAGE_NAME_LIST: [&str; 2] = ["정점", "조각"];

/// 읽지 못한 metallib 를 알렸는지. (프로세스에 한 번만 알린다)
static IS_LIBRARY_ERROR_TOLD: AtomicBool = AtomicBool::new(false);

extern "C" {
	/// 바이트를 베껴 담은 dispatch_data 짓기. (libSystem, 놓는 법이 비면 베낀다)
	fn dispatch_data_create(buffer: *const c_void, byte_count: usize, queue: *mut c_void, destructor: *mut c_void) -> *mut AnyObject;
	/// 지금 스레드의 등급 정하기. (libSystem 의 pthread/qos.h)
	fn pthread_set_qos_class_self_np(quality_class: u32, relative_priority: i32) -> i32;
}

//==============================================================================
/// 지금 스레드를 그리는 스레드와 같은 등급으로 올리기. (그리는 스레드가 기다리는 일을 맡은 스레드, 창이 없는 표적에서는 부르지 않는다)
//==============================================================================
pub(crate) fn raise_frame_thread() {
	// SAFETY: 지금 스레드의 등급만 바꾸는 부름이다.
	unsafe {
		pthread_set_qos_class_self_np(FRAME_QUALITY_CLASS, 0);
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

/// 짓는 차례에 끼우는 Metal 의 몫. (여러 스레드가 나눠 쓴다)
pub(crate) struct MetalShaders {
	device: MetalDeviceObject,
	/// 장치가 받는 표본 수.
	sample_count_list: Vec<u32>,
	/// 단계마다, 구운 글의 해시마다의 함수.
	stage_tables: [BuildTable<SourceHash, BuiltStage, MetalShaders>; 2],
}

impl MetalShaders {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `sample_count_list`: 장치가 받는 표본 수.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject, sample_count_list: Vec<u32>) -> MetalShaders {
		MetalShaders { device, sample_count_list, stage_tables: Default::default() }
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
	/// 이 장치가 그릴 수 있는 판인지. (다른 기계에서 적은 파이프라인에는 이 GPU 가 받지 않는 형식과 표본 수가 있을 수 있고, Metal 은 그런 값에 오류 대신 프로세스를 멈출 수 있다)
	//==============================================================================
	fn is_target_supported(&self, target: &TargetSignature) -> bool {
		let sample_count = u32::from(target.sample_count);
		target.colors.iter().chain([&target.depth_stencil]).flatten().all(|format| {
			let support = read_support(&self.device, *format, &self.sample_count_list);
			support.is_render_target && (sample_count <= 1 || support.sample_counts.contains(&sample_count))
		})
	}
}

impl BuildPlatform for MetalShaders {
	const DEVICE_NAME: &'static str = "Metal";
	const THREAD_NAME: &'static str = "vanilla-engine-metal";
	const BUILD_LOG_VARIABLE: &'static str = "VANILLA_METAL_BUILD_LOG";

	//==============================================================================
	/// 스레드의 등급 정하기.
	//==============================================================================
	fn prepare_thread() {
		// SAFETY: 이 스레드의 등급만 바꾼다. 받지 않으면 앞의 등급으로 돈다.
		unsafe {
			pthread_set_qos_class_self_np(WORKER_QUALITY_CLASS, 0);
		}
	}

	//==============================================================================
	/// 자동 해제 풀을 두르고 하기.
	//==============================================================================
	fn run<T>(job: impl FnOnce() -> T) -> T {
		autoreleasepool(|_| job())
	}
}

impl ShaderBackend for MetalShaders {
	/// 정점과 조각.
	type Code = [BuiltStage; 2];
	type Shape = PipelineShape;
	type Pipeline = MetalPipeline;
	type UniformSlice = BufferSlice;

	//==============================================================================
	/// 두 단계 짓기.
	//==============================================================================
	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<[BuiltStage; 2]> {
		let mut take_code = |target: ShaderTarget| pair.code_list.iter().position(|code| code.target == target).map(|index| pair.code_list.swap_remove(index));
		let code = take_code(ShaderTarget::Msl).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 MSL 이 없습니다.", label))?;
		let (vertex_library, fragment_library) = take_code(ShaderTarget::Metallib).map(|code| (code.vertex, code.fragment)).unzip();
		Ok([self.build_stage(label, VERTEX_STAGE, code.vertex, vertex_library)?, self.build_stage(label, FRAGMENT_STAGE, code.fragment, fragment_library)?])
	}

	//==============================================================================
	/// 꾸러미에 적힌 파이프라인의 꼴.
	//==============================================================================
	fn describe_packed_pipeline(&self, shader: &BuiltShader, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<PipelineShape> {
		Some(describe_packed_pipeline(shader, pipeline, screen_target)).filter(|shape| self.is_target_supported(shape.get_target()))
	}

	//==============================================================================
	/// 파이프라인을 짓는 일.
	//==============================================================================
	fn plan_pipeline(&self, label: &str, shader: &BuiltShader, shape: &PipelineShape) -> BuildResult<BuildJob<MetalPipeline>> {
		let (device, plan) = (self.device.clone(), PipelinePlan::new(label, &shader.code, shape.clone()));
		Ok(Box::new(move || build_pipeline(&device, &plan)))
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
