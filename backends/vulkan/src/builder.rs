//==============================================================================
//! 셰이더 짓기. (SPIR-V 꺼내기, 파이프라인의 배치, 짓는 차례에 끼울 것)
//! - 꾸러미에서 짝을 찾고, 파이프라인을 미리 짓고, 같은 것을 한 번만 짓는 차례는 backends/shared 의 ShaderBuilder 다. 여기는 그 차례가 부르는 Vulkan 의 몫(VulkanShaders)이다.
//! - 시간이 드는 것은 파이프라인이다. (드라이버가 SPIR-V 를 GPU 의 명령으로 옮긴다)
//! - 지은 파이프라인을 파일에 남겨 두지 않는다. 다음에 켤 때 쓰는 것은 드라이버가 스스로 남긴다. 실행하는 동안의 것은 VkPipelineCache 하나를 모든 스레드가 나눠 쓴다. (안에서 잠근다)
//! - 일꾼의 등급은 윈도우에서만 그리는 스레드보다 한 단계 낮다. (THREAD_PRIORITY_BELOW_NORMAL, 그리는 스레드의 몫을 빼앗지 않는다) 리눅스의 스레드 등급은 표준 라이브러리로 정하지 못해 그대로 둔다.
//==============================================================================
use crate::descriptors::{LayoutKey, LayoutObject};
use crate::format::read_support;
use crate::gpu::Gpu;
use crate::memory::BufferSlice;
use crate::pipeline::{build_pipeline, describe_packed_pipeline, PipelineObject, PipelinePlan, PipelineShape};
use crate::renderpass::RenderPassTable;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderPackPair, ShaderPipeline, ShaderTarget};
use vanilla::graphicsdevice::TargetSignature;
use vanilla_backendshared::{lock, BuildJob, BuildPlatform, BuildResult, ShaderBackend};

/// 백엔드가 같이 쓰는 타입에 Vulkan 의 것을 끼운 이름들.
pub(crate) type BuildSlot<T> = vanilla_backendshared::BuildSlot<T, VulkanShaders>;
pub(crate) type WorkerPool = vanilla_backendshared::WorkerPool<VulkanShaders>;
pub(crate) type ShaderBuilder = vanilla_backendshared::ShaderBuilder<VulkanShaders>;
pub(crate) type BuiltShader = vanilla_backendshared::BuiltShader<VulkanShaders>;
pub(crate) type Program = vanilla_backendshared::Program<VulkanShaders>;
pub(crate) type ProgramRecord = vanilla_backendshared::ProgramRecord<VulkanShaders>;

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
	fn GetCurrentThread() -> *mut std::ffi::c_void;
	fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
}

/// 보통보다 한 단계 낮은 등급. (SetThreadPriority 의 THREAD_PRIORITY_BELOW_NORMAL)
#[cfg(target_os = "windows")]
const BELOW_NORMAL_PRIORITY: i32 = -1;

/// SPIR-V 의 첫 낱말. (리틀 엔디언)
const SPIRV_MARK: [u8; 4] = 0x0723_0203_u32.to_le_bytes();

/// 짓는 차례에 끼우는 Vulkan 의 몫. (여러 스레드가 나눠 쓴다)
pub(crate) struct VulkanShaders {
	gpu: Arc<Gpu>,
	pub(crate) render_passes: Arc<RenderPassTable>,
	/// 꼴마다의 배치.
	layout_table: Mutex<HashMap<LayoutKey, Arc<LayoutObject>>>,
}

impl VulkanShaders {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>) -> VulkanShaders {
		VulkanShaders { render_passes: Arc::new(RenderPassTable::new(gpu.clone())), gpu, layout_table: Mutex::default() }
	}

	//==============================================================================
	/// 이 장치가 지을 수 있는 꼴인지. (다른 기계에서 적은 파이프라인에는 이 GPU 가 받지 않는 형식과 표본 수와 섞기가 있을 수 있다)
	//==============================================================================
	fn is_supported(&self, shape: &PipelineShape) -> bool {
		let target = shape.get_target();
		let sample_count = u32::from(target.sample_count);
		let is_target_supported = target.colors.iter().chain([&target.depth_stencil]).flatten().all(|format| {
			let support = read_support(&self.gpu.instance, self.gpu.physical_device, &self.gpu.formats, *format);
			support.is_render_target && (sample_count <= 1 || support.sample_counts.contains(&sample_count))
		});
		is_target_supported && (self.gpu.features.has_independent_blend || !shape.mixes_blend_states())
	}

	//==============================================================================
	/// 꼴에 맞는 배치. (같은 꼴이 있으면 그것)
	//==============================================================================
	pub(crate) fn find_layout(&self, key: LayoutKey) -> BuildResult<Arc<LayoutObject>> {
		let mut layout_table = lock(&self.layout_table);
		if let Some(layout) = layout_table.get(&key) {
			return Ok(layout.clone());
		}
		let layout = Arc::new(LayoutObject::new(&self.gpu, &key, layout_table.len())?);
		layout_table.insert(key, layout.clone());
		Ok(layout)
	}
}

impl BuildPlatform for VulkanShaders {
	const DEVICE_NAME: &'static str = "Vulkan";
	const THREAD_NAME: &'static str = "vanilla-engine-vulkan";
	const BUILD_LOG_VARIABLE: &'static str = "VANILLA_VULKAN_BUILD_LOG";

	//==============================================================================
	/// 스레드의 등급 정하기.
	//==============================================================================
	#[cfg(target_os = "windows")]
	fn prepare_thread() {
		// SAFETY: 이 스레드의 등급만 바꾼다. 받지 않으면 보통 등급으로 돈다.
		unsafe {
			SetThreadPriority(GetCurrentThread(), BELOW_NORMAL_PRIORITY);
		}
	}
}

impl ShaderBackend for VulkanShaders {
	type Code = Arc<ShaderCode>;
	type Shape = PipelineShape;
	type Pipeline = Arc<PipelineObject>;
	type UniformSlice = BufferSlice;

	//==============================================================================
	/// 짝에서 SPIR-V 꺼내기. (없거나 SPIR-V 가 아니면 까닭)
	//==============================================================================
	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<Arc<ShaderCode>> {
		let code_index = pair.code_list.iter().position(|code| code.target == ShaderTarget::Spirv).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 SPIR-V 가 없습니다.", label))?;
		let code = pair.code_list.swap_remove(code_index);
		for (stage_name, bytes) in [("정점", &code.vertex), ("조각", &code.fragment)] {
			if !bytes.starts_with(&SPIRV_MARK) || bytes.len() % 4 != 0 {
				return Err(format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더가 SPIR-V 가 아닙니다. tools/shaderbaker 로 꾸러미를 다시 굽습니다.", label, stage_name));
			}
		}
		Ok(Arc::new(code))
	}

	//==============================================================================
	/// 꾸러미에 적힌 파이프라인의 꼴.
	//==============================================================================
	fn describe_packed_pipeline(&self, shader: &BuiltShader, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<PipelineShape> {
		Some(describe_packed_pipeline(shader, pipeline, screen_target, self.gpu.features.has_scaled_attributes)).filter(|shape| self.is_supported(shape))
	}

	//==============================================================================
	/// 파이프라인을 짓는 일. (배치는 여기서 짓는다)
	//==============================================================================
	fn plan_pipeline(&self, label: &str, shader: &BuiltShader, shape: &PipelineShape) -> BuildResult<BuildJob<Arc<PipelineObject>>> {
		let layout = self.find_layout(LayoutKey::new(&shader.reflection))?;
		let plan = PipelinePlan { gpu: self.gpu.clone(), render_passes: self.render_passes.clone(), label: String::from(label), layout, code: shader.code.clone(), shape: shape.clone() };
		Ok(Box::new(move || build_pipeline(&plan)))
	}
}
