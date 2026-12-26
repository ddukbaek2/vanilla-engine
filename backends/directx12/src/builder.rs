//==============================================================================
//! 셰이더 짓기. (DXIL 꺼내기, 뿌리 서명, 짓는 차례에 끼울 것)
//! - 꾸러미에서 짝을 찾고, 파이프라인을 미리 짓고, 같은 것을 한 번만 짓는 차례는 backends/shared 의 ShaderBuilder 다. 여기는 그 차례가 부르는 DirectX 12 의 몫(DirectX12Shaders)이다.
//! - DXIL 은 이미 지은 것이라 여기서 컴파일하는 것이 없다. 시간이 드는 것은 파이프라인 상태다. (드라이버가 DXIL 을 GPU 의 명령으로 옮긴다)
//! - 파이프라인을 파일에 남겨 두지(ID3D12PipelineLibrary, GetCachedBlob) 않는다. 지은 것을 디스크에 남겨 다음에 켤 때 쓰는 것은 윈도우와 드라이버가 스스로 한다(D3D12_SHADER_CACHE_SUPPORT_AUTOMATIC_DISK_CACHE, OS-managed shader cache). 두 번째 켤 때 줄어드는 몫이 겹치고, 그 파일은 GPU 와 드라이버의 버전이 바뀔 때마다 버리고 새로 써야 한다.
//!   처음 켤 때의 값은 어느 쪽도 줄이지 못한다. 그것은 미리 짓기가 맡는다.
//! - 일꾼의 등급은 그리는 스레드보다 한 단계 낮다. (THREAD_PRIORITY_BELOW_NORMAL, 그리는 스레드의 몫을 빼앗지 않는다)
//! - 짓는 일은 장치를 붙들고 있다. 윈도우는 같은 GPU 의 장치를 하나만 두므로, 잃은 장치를 붙든 일이 남아 있으면 새로 지어도 잃은 그 장치를 다시 받는다. 그래서 장치를 버릴 때는 WorkerPool::stop 으로 줄을 비우고 하던 일이 끝나기까지 기다린다. (게임을 끄는 때에 드라이버 안에서 짓던 스레드가 끊기지도 않는다)
//==============================================================================
use crate::format::read_support;
use crate::memory::BufferSlice;
use crate::pipeline::{build_pipeline, describe_packed_pipeline, PipelinePlan, PipelineShape, RootKey, RootLayout};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderPackPair, ShaderPipeline, ShaderTarget};
use vanilla::graphicsdevice::TargetSignature;
use vanilla_backendshared::{lock, BuildJob, BuildPlatform, BuildResult, ShaderBackend};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12PipelineState};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// 백엔드가 같이 쓰는 타입에 DirectX 12 의 것을 끼운 이름들.
pub(crate) type BuildSlot<T> = vanilla_backendshared::BuildSlot<T, DirectX12Shaders>;
pub(crate) type WorkerPool = vanilla_backendshared::WorkerPool<DirectX12Shaders>;
pub(crate) type ShaderBuilder = vanilla_backendshared::ShaderBuilder<DirectX12Shaders>;
pub(crate) type BuiltShader = vanilla_backendshared::BuiltShader<DirectX12Shaders>;
pub(crate) type Program = vanilla_backendshared::Program<DirectX12Shaders>;
pub(crate) type ProgramRecord = vanilla_backendshared::ProgramRecord<DirectX12Shaders>;

/// DXIL 을 담은 꾸러미(DXBC 컨테이너)의 표시.
const CONTAINER_MARK: &[u8; 4] = b"DXBC";

/// 짓는 차례에 끼우는 DirectX 12 의 몫. (여러 스레드가 나눠 쓴다)
pub(crate) struct DirectX12Shaders {
	device: ID3D12Device,
	/// 색의 섞기 인자로 섞기 색의 알파를 바로 받는지.
	pub(crate) has_alpha_factor: bool,
	/// 꼴마다의 뿌리 서명.
	root_table: Mutex<HashMap<RootKey, Arc<RootLayout>>>,
}

impl DirectX12Shaders {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `has_alpha_factor`: 색의 섞기 인자로 섞기 색의 알파를 바로 받는지.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, has_alpha_factor: bool) -> DirectX12Shaders {
		DirectX12Shaders { device, has_alpha_factor, root_table: Mutex::default() }
	}

	//==============================================================================
	/// 이 장치가 지을 수 있는 꼴인지. (다른 기계에서 적은 파이프라인에는 이 GPU 가 받지 않는 형식과 표본 수와 섞기가 있을 수 있다)
	//==============================================================================
	fn is_supported(&self, shape: &PipelineShape) -> bool {
		let target = shape.get_target();
		let sample_count = u32::from(target.sample_count);
		let is_target_supported = target.colors.iter().chain([&target.depth_stencil]).flatten().all(|format| {
			let support = read_support(&self.device, *format);
			support.is_render_target && (sample_count <= 1 || support.sample_counts.contains(&sample_count))
		});
		is_target_supported && (self.has_alpha_factor || !shape.mixes_constant_factors())
	}

	//==============================================================================
	/// 셰이더의 뿌리 서명. (같은 꼴이 있으면 그것)
	//==============================================================================
	pub(crate) fn find_root(&self, shader: &BuiltShader, is_point: bool) -> BuildResult<Arc<RootLayout>> {
		let key = RootKey::new(&shader.reflection, is_point);
		let mut root_table = lock(&self.root_table);
		if let Some(root) = root_table.get(&key) {
			return Ok(root.clone());
		}
		let root = Arc::new(RootLayout::new(&self.device, &key)?);
		root_table.insert(key, root.clone());
		Ok(root)
	}
}

impl BuildPlatform for DirectX12Shaders {
	const DEVICE_NAME: &'static str = "DirectX 12";
	const THREAD_NAME: &'static str = "vanilla-engine-directx12";
	const BUILD_LOG_VARIABLE: &'static str = "VANILLA_DIRECTX12_BUILD_LOG";

	//==============================================================================
	/// 스레드의 등급 정하기.
	//==============================================================================
	fn prepare_thread() {
		// SAFETY: 이 스레드의 등급만 바꾼다. 받지 않으면 보통 등급으로 돈다.
		unsafe {
			let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
		}
	}
}

impl ShaderBackend for DirectX12Shaders {
	type Code = Arc<ShaderCode>;
	type Shape = PipelineShape;
	type Pipeline = ID3D12PipelineState;
	type UniformSlice = BufferSlice;

	//==============================================================================
	/// 짝에서 DXIL 꺼내기. (없거나 검증된 것이 아니면 까닭)
	//==============================================================================
	fn build_code(&self, label: &str, pair: &mut ShaderPackPair) -> BuildResult<Arc<ShaderCode>> {
		let code_index = pair.code_list.iter().position(|code| code.target == ShaderTarget::Dxil).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 DXIL 이 없습니다.", label))?;
		let code = pair.code_list.swap_remove(code_index);
		for (stage_name, bytes) in [("정점", &code.vertex), ("조각", &code.fragment)] {
			// 컨테이너의 앞 20 바이트가 표시와 검증기의 해시다. 해시가 0 이면 윈도우가 받지 않는다.
			if !bytes.starts_with(CONTAINER_MARK) || bytes.get(4..20).is_none_or(|hash| hash.iter().all(|byte| *byte == 0)) {
				return Err(format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더가 검증된 DXIL 이 아닙니다. tools/shaderbaker 로 꾸러미를 다시 굽습니다.", label, stage_name));
			}
		}
		Ok(Arc::new(code))
	}

	//==============================================================================
	/// 꾸러미에 적힌 파이프라인의 꼴.
	//==============================================================================
	fn describe_packed_pipeline(&self, shader: &BuiltShader, pipeline: &ShaderPipeline, screen_target: &TargetSignature) -> Option<PipelineShape> {
		Some(describe_packed_pipeline(shader, pipeline, screen_target)).filter(|shape| self.is_supported(shape))
	}

	//==============================================================================
	/// 파이프라인을 짓는 일. (뿌리 서명은 여기서 짓는다)
	//==============================================================================
	fn plan_pipeline(&self, label: &str, shader: &BuiltShader, shape: &PipelineShape) -> BuildResult<BuildJob<ID3D12PipelineState>> {
		let signature = self.find_root(shader, shape.is_point())?.signature.clone();
		let (device, plan) = (self.device.clone(), PipelinePlan { label: String::from(label), signature, code: shader.code.clone(), shape: shape.clone(), has_alpha_factor: self.has_alpha_factor });
		Ok(Box::new(move || build_pipeline(&device, &plan)))
	}
}
