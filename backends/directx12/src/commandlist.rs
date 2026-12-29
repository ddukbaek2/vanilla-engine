//==============================================================================
//! 명령 목록 하나. (Direct3D 의 함수를 부르는 자리)
//! - 이 크레이트가 명령 목록의 함수를 부르는 길은 여기뿐이다. 그래서 부른 수가 모두 세어지고, 재기(benches/drawcost.rs)가 갈래를 골라 부르지 않게 하면 남는 시간이 우리 코드의 몫이다.
//! - 목록은 나눠 쥐는 것(Rc)으로 돌린다. COM 의 물건을 베끼면 참조 수를 올리고 내리는 부름이 그리기마다 열 번 넘게 든다.
//==============================================================================
use crate::monitor::{add_count, MonitorCounts, SKIPPED_ARGUMENTS, SKIPPED_DRAWS, SKIPPED_PIPELINES, SKIPPED_STATES, SKIPPED_VERTICES};
use std::rc::Rc;
use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
use windows::Win32::Graphics::Direct3D12::*;

/// 명령 목록 하나.
pub(crate) struct CommandList {
	list: ID3D12GraphicsCommandList,
	monitor: Rc<MonitorCounts>,
}

impl CommandList {
	//==============================================================================
	/// 지은 목록을 감싸기.
	//==============================================================================
	pub(crate) fn new(list: ID3D12GraphicsCommandList, monitor: Rc<MonitorCounts>) -> CommandList {
		CommandList { list, monitor }
	}

	//==============================================================================
	/// 하위 자원이 지금 그 상태인지 검사 층에 묻기. (검사 층을 켰을 때만 답한다, 세지 않는다)
	/// - 이 목록에서 상태를 옮긴 자원이면 바로 견준다. 이 목록에서 처음 쓰는 자원이면 그 상태로 알고 있다가, 목록을 큐에 낼 때 검사 층이 견준다.
	///
	/// # 돌려줌
	/// 다르면 false. 검사 층이 없으면 true.
	//==============================================================================
	pub(crate) fn has_state(&self, resource: &ID3D12Resource, subresource: u32, state: D3D12_RESOURCE_STATES) -> bool {
		// SAFETY: 물음뿐이고, 자원은 부르는 동안 살아 있다.
		self.list.cast::<ID3D12DebugCommandList>().map_or(true, |debug_list| unsafe { debug_list.AssertResourceState(resource, subresource, state.0 as u32) }.as_bool())
	}

	//==============================================================================
	/// 부름 하나를 세고 목록 주기. (그리기마다 부르지 않는 함수: 비우기, 옮기기, 장벽, 판 걸기, 여닫기)
	//==============================================================================
	#[inline]
	pub(crate) fn open(&self) -> &ID3D12GraphicsCommandList {
		add_count(&self.monitor.function_count, 1);
		&self.list
	}

	//==============================================================================
	/// 부름 하나를 세고, 재느라 뺀 갈래면 None.
	//==============================================================================
	#[inline]
	fn open_kind(&self, kind: u32) -> Option<&ID3D12GraphicsCommandList> {
		add_count(&self.monitor.function_count, 1);
		(self.monitor.skipped_mask.get() & kind == 0).then_some(&self.list)
	}

	//==============================================================================
	/// 두 서술자 더미 걸기.
	///
	/// # Safety
	/// 갈래가 다른 셰이더가 보는 더미 둘이고, 이 목록이 끝날 때까지 산다.
	//==============================================================================
	pub(crate) unsafe fn set_descriptor_heaps(&self, heaps: &[Option<ID3D12DescriptorHeap>; 2]) {
		if let Some(list) = self.open_kind(SKIPPED_STATES) {
			unsafe { list.SetDescriptorHeaps(heaps) }
		}
	}

	//==============================================================================
	/// 뿌리 서명 걸기. (건 인자가 모두 풀린다)
	///
	/// # Safety
	/// 서명은 이 목록이 끝날 때까지 산다.
	//==============================================================================
	pub(crate) unsafe fn set_root_signature(&self, signature: &ID3D12RootSignature) {
		if let Some(list) = self.open_kind(SKIPPED_ARGUMENTS) {
			unsafe { list.SetGraphicsRootSignature(signature) }
		}
	}

	//==============================================================================
	/// 파이프라인 상태 걸기.
	///
	/// # Safety
	/// 상태 객체는 이 목록이 끝날 때까지 산다.
	//==============================================================================
	pub(crate) unsafe fn set_pipeline_state(&self, pipeline: &ID3D12PipelineState) {
		if let Some(list) = self.open_kind(SKIPPED_PIPELINES) {
			unsafe { list.SetPipelineState(pipeline) }
		}
	}

	//==============================================================================
	/// 도형의 이어짐 정하기.
	//==============================================================================
	pub(crate) fn set_topology(&self, topology: D3D_PRIMITIVE_TOPOLOGY) {
		if let Some(list) = self.open_kind(SKIPPED_PIPELINES) {
			// SAFETY: 값만 넘긴다.
			unsafe { list.IASetPrimitiveTopology(topology) }
		}
	}

	//==============================================================================
	/// 유니폼 블록의 주소 걸기.
	///
	/// # Safety
	/// 인자는 건 뿌리 서명의 것이고, 주소의 버퍼는 이 목록이 끝날 때까지 산다.
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn set_constant_buffer(&self, parameter: u32, address: u64) {
		if let Some(list) = self.open_kind(SKIPPED_ARGUMENTS) {
			unsafe { list.SetGraphicsRootConstantBufferView(parameter, address) }
		}
	}

	//==============================================================================
	/// 서술자의 표 걸기.
	///
	/// # Safety
	/// 인자는 건 뿌리 서명의 것이고, 표는 지금 건 더미 안이다.
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn set_table(&self, parameter: u32, table: D3D12_GPU_DESCRIPTOR_HANDLE) {
		if let Some(list) = self.open_kind(SKIPPED_ARGUMENTS) {
			unsafe { list.SetGraphicsRootDescriptorTable(parameter, table) }
		}
	}

	//==============================================================================
	/// 뿌리에 바로 담는 상수 적기.
	///
	/// # Safety
	/// 인자는 건 뿌리 서명의 상수이고 그 수가 값의 수보다 작지 않다.
	//==============================================================================
	pub(crate) unsafe fn set_constants(&self, parameter: u32, values: &[u32]) {
		if let Some(list) = self.open_kind(SKIPPED_ARGUMENTS) {
			unsafe { list.SetGraphicsRoot32BitConstants(parameter, values.len() as u32, values.as_ptr().cast(), 0) }
		}
	}

	//==============================================================================
	/// 정점 버퍼들 걸기. (첫 칸부터)
	///
	/// # Safety
	/// 보기의 버퍼는 이 목록이 끝날 때까지 산다.
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn set_vertex_buffers(&self, first_slot: u32, view_list: &[D3D12_VERTEX_BUFFER_VIEW]) {
		if let Some(list) = self.open_kind(SKIPPED_VERTICES) {
			unsafe { list.IASetVertexBuffers(first_slot, Some(view_list)) }
		}
	}

	//==============================================================================
	/// 색인 버퍼 걸기.
	///
	/// # Safety
	/// 보기의 버퍼는 이 목록이 끝날 때까지 산다.
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn set_index_buffer(&self, view: &D3D12_INDEX_BUFFER_VIEW) {
		if let Some(list) = self.open_kind(SKIPPED_VERTICES) {
			unsafe { list.IASetIndexBuffer(Some(view)) }
		}
	}

	//==============================================================================
	/// 뷰포트 정하기.
	//==============================================================================
	pub(crate) fn set_viewport(&self, viewport: &D3D12_VIEWPORT) {
		if let Some(list) = self.open_kind(SKIPPED_STATES) {
			// SAFETY: 값만 넘긴다.
			unsafe { list.RSSetViewports(std::slice::from_ref(viewport)) }
		}
	}

	//==============================================================================
	/// 가위 정하기.
	//==============================================================================
	pub(crate) fn set_scissor(&self, rect: &RECT) {
		if let Some(list) = self.open_kind(SKIPPED_STATES) {
			// SAFETY: 값만 넘긴다.
			unsafe { list.RSSetScissorRects(std::slice::from_ref(rect)) }
		}
	}

	//==============================================================================
	/// 스텐실의 기준값 정하기.
	//==============================================================================
	pub(crate) fn set_stencil_reference(&self, reference: u32) {
		if let Some(list) = self.open_kind(SKIPPED_STATES) {
			// SAFETY: 값만 넘긴다.
			unsafe { list.OMSetStencilRef(reference) }
		}
	}

	//==============================================================================
	/// 섞기 색 정하기.
	//==============================================================================
	pub(crate) fn set_blend_factor(&self, color: &[f32; 4]) {
		if let Some(list) = self.open_kind(SKIPPED_STATES) {
			// SAFETY: 값만 넘긴다.
			unsafe { list.OMSetBlendFactor(Some(color)) }
		}
	}

	//==============================================================================
	/// 정점의 차례로 그리기.
	///
	/// # Safety
	/// 파이프라인과 그것이 읽는 것이 모두 걸려 있다. 정점의 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다. (버퍼 보기의 밖은 0 으로 읽힌다)
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn draw(&self, vertex_count: u32, instance_count: u32, first_vertex: u32, first_instance: u32) {
		add_count(&self.monitor.draw_count, 1);
		if let Some(list) = self.open_kind(SKIPPED_DRAWS) {
			unsafe { list.DrawInstanced(vertex_count, instance_count, first_vertex, first_instance) }
		}
	}

	//==============================================================================
	/// 색인의 차례로 그리기.
	///
	/// # Safety
	/// draw 와 같다.
	//==============================================================================
	#[inline]
	pub(crate) unsafe fn draw_indexed(&self, index_count: u32, instance_count: u32, first_index: u32) {
		add_count(&self.monitor.draw_count, 1);
		if let Some(list) = self.open_kind(SKIPPED_DRAWS) {
			unsafe { list.DrawIndexedInstanced(index_count, instance_count, first_index, 0, 0) }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::commands::enable_debug_layer;
	use crate::device::create_device;
	use std::mem::ManuallyDrop;
	use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

	//==============================================================================
	/// 상태를 묻는 것이 맞으면 참, 틀리면 거짓을 준다. (검사 층이 없는 기계면 건너뛴다. VANILLA_REQUIRE_DEBUG_LAYER=1 이면 없는 것도 실패다)
	//==============================================================================
	#[test]
	fn debug_layer_answers_the_state() {
		if let Err(error) = enable_debug_layer(false) {
			assert!(std::env::var("VANILLA_REQUIRE_DEBUG_LAYER").is_err(), "{}", error);
			eprintln!("건너뜀: {}", error);
			return;
		}
		let (device, _) = create_device().expect("장치");
		// SAFETY: 서술자는 부르는 동안 살아 있고, 목록은 내지 않고 버린다.
		unsafe {
			let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("메모리");
			let raw_list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("목록");
			let list = CommandList::new(raw_list, Rc::default());
			let mut texture: Option<ID3D12Resource> = None;
			let description = D3D12_RESOURCE_DESC { Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, Width: 4, Height: 4, DepthOrArraySize: 1, MipLevels: 2, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, ..Default::default() };
			device.CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &description, D3D12_RESOURCE_STATE_RENDER_TARGET, None, &mut texture).expect("텍스처");
			let texture = texture.expect("텍스처");
			let mut barrier = D3D12_RESOURCE_BARRIER {
				Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
				Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
				Anonymous: D3D12_RESOURCE_BARRIER_0 { Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER { pResource: ManuallyDrop::new(Some(texture.clone())), Subresource: 1, StateBefore: D3D12_RESOURCE_STATE_RENDER_TARGET, StateAfter: D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE }) },
			};
			list.open().ResourceBarrier(std::slice::from_ref(&barrier));
			ManuallyDrop::drop(&mut (*barrier.Anonymous.Transition).pResource);
			if list.open().cast::<ID3D12DebugCommandList>().is_err() {
				assert!(std::env::var("VANILLA_REQUIRE_DEBUG_LAYER").is_err(), "검사 층의 명령 목록이 아니다");
				eprintln!("건너뜀: 검사 층의 명령 목록이 아니다");
				return;
			}
			assert!(list.has_state(&texture, 1, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE), "옮긴 상태가 맞다고 한다");
			assert!(!list.has_state(&texture, 1, D3D12_RESOURCE_STATE_RENDER_TARGET), "옮기기 앞의 상태는 틀렸다고 한다");
			list.open().Close().expect("닫기");
		}
	}
}
