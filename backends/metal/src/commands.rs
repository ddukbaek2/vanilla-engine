//==============================================================================
//! 명령의 흐름. (명령 버퍼를 열고 내고 기다리기, GPU 시간 재기)
//! - 한 번에 내는 묶음은 명령 버퍼 둘까지다: 앞 명령(prelude)과 본 명령(main). 앞 명령에는 아직 본 명령이 쓰지 않은 텍스처의 올리기와 막 지은 판의 비우기만 모은다. 그래서 패스가 열린 채로 받은 텍스처 쓰기가 패스를 끊지 않는다.
//! - 낼 때마다 차례 번호(serial)가 하나 오른다. 자원은 마지막으로 쓴 차례를 기억하고, 끝난 차례(completed_serial)와 견줘 다시 써도 되는지 안다. 기다리는 곳은 프레임 열기, 되읽기, wait_idle 뿐이다.
//! - 화면의 패스를 닫으면 그 명령 묶음을 바로 끝내지 않고 쥐고 있는다(ScreenTail). 다른 명령이 이어지면 표본과 깊이를 남기며 끝내고, 그대로 프레임이 끝나면 버리며 끝낸다. 타일로 그리는 GPU 는 버리는 판을 메모리에 쓰지 않는다.
//! - 명령 버퍼는 쓰는 자원을 스스로 붙든다. 엔진이 지운 자원의 메모리는 그 자원을 쓴 명령을 GPU 가 끝낸 뒤에 놓인다.
//! - GPU 시간은 명령 버퍼의 시작과 끝으로 잰다. 이 GPU 들은 그리기 사이에서 시각을 찍지 못해(MTLCounterSamplingPointAtDrawBoundary 가 없다) 재기를 여닫을 때 묶음을 낸다.
//==============================================================================
use crate::memory::MetalDeviceObject;
use crate::texture::{read_layer_count, MetalTexture};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLBlitCommandEncoder, MTLClearColor, MTLCommandBuffer, MTLCommandBufferError, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue, MTLDevice, MTLLoadAction, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLStoreAction};
use std::collections::VecDeque;
use vanilla::graphicsdevice::{TextureFormat, TextureShape};

/// 명령 버퍼.
pub(crate) type MetalCommandBuffer = Retained<ProtocolObject<dyn MTLCommandBuffer>>;
/// 옮기기 명령을 적는 것.
pub(crate) type MetalBlitEncoder = Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>;

/// GPU 가 끝내지 않은 묶음의 한도. (큐가 받는 명령 버퍼는 64 까지다)
const MAXIMUM_SUBMISSION_COUNT: usize = 24;

/// 닫았지만 아직 끝내지 않은 화면의 그리기.
pub(crate) struct ScreenTail {
	pub(crate) encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
	/// 닫으면서 표본 하나로 푸는지.
	pub(crate) is_resolved: bool,
	/// 다른 명령이 이어질 때 남기는 일. (색, 깊이, 스텐실)
	pub(crate) store_actions: [MTLStoreAction; 3],
}

/// 낸 묶음 하나.
struct Submission {
	serial: u64,
	command_buffer_list: Vec<MetalCommandBuffer>,
}

/// GPU 시간 재기 하나.
pub(crate) struct TimerRecord {
	/// 재는 차례의 처음.
	first_serial: u64,
	/// 재지 않는 첫 차례. (아직 닫지 않았으면 None)
	end_serial: Option<u64>,
	/// 끝난 명령 버퍼가 GPU 를 쓴 구간. (초, 앞 명령 버퍼와 겹친 앞부분은 뺀 것)
	span_list: Vec<[f64; 2]>,
}

/// 명령의 흐름.
pub(crate) struct CommandStream {
	queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
	main_buffer: Option<MetalCommandBuffer>,
	main_blit: Option<MetalBlitEncoder>,
	prelude_buffer: Option<MetalCommandBuffer>,
	prelude_blit: Option<MetalBlitEncoder>,
	screen_tail: Option<ScreenTail>,
	/// 이 묶음에서 먼저 낸 앞 명령.
	committed_list: Vec<MetalCommandBuffer>,
	/// 지금 모으는 묶음의 차례. (1 부터)
	serial: u64,
	completed_serial: u64,
	submission_list: VecDeque<Submission>,
	/// 장치를 잃었는지.
	is_device_lost: bool,
	/// 이어서 실패한 묶음의 수.
	failed_submission_count: usize,
	/// 지금까지 끝난 명령 버퍼 가운데 가장 늦은 끝. (초)
	last_end_time: f64,
	/// 재는 중이거나 아직 읽지 않은 것.
	pub(crate) timer_list: Vec<(u32, TimerRecord)>,
	/// GPU 가 낸 오류의 수. (시험이 본다)
	pub(crate) error_count: usize,
}

impl CommandStream {
	//==============================================================================
	/// 큐를 짓고 시작.
	///
	/// # 돌려줌
	/// 흐름. 큐를 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn new(device: &MetalDeviceObject) -> Result<CommandStream, String> {
		let queue = device.newCommandQueue().ok_or_else(|| String::from("Metal 장치: 명령 큐를 짓지 못했습니다."))?;
		queue.setLabel(Some(&NSString::from_str("vanilla-engine")));
		Ok(CommandStream {
			queue,
			main_buffer: None,
			main_blit: None,
			prelude_buffer: None,
			prelude_blit: None,
			screen_tail: None,
			committed_list: Vec::new(),
			serial: 1,
			completed_serial: 0,
			submission_list: VecDeque::new(),
			is_device_lost: false,
			failed_submission_count: 0,
			last_end_time: 0.0,
			timer_list: Vec::new(),
			error_count: 0,
		})
	}

	//==============================================================================
	/// 지금 모으는 묶음의 차례.
	//==============================================================================
	#[inline]
	pub(crate) fn get_serial(&self) -> u64 {
		self.serial
	}

	//==============================================================================
	/// GPU 가 끝낸 마지막 차례. (collect 를 부른 때의 것)
	//==============================================================================
	#[inline]
	pub(crate) fn get_completed_serial(&self) -> u64 {
		self.completed_serial
	}

	//==============================================================================
	/// 장치를 잃었는지.
	//==============================================================================
	pub(crate) fn is_device_lost(&self) -> bool {
		self.is_device_lost
	}

	//==============================================================================
	/// 장치를 잃은 척하기. (검증용, 다음 begin_frame 이나 end_frame 이 DeviceLost 를 준다)
	//==============================================================================
	pub(crate) fn pretend_lost(&mut self) {
		self.is_device_lost = true;
	}

	//==============================================================================
	/// 새 명령 버퍼.
	//==============================================================================
	fn create_command_buffer(&self, label: &str) -> MetalCommandBuffer {
		let command_buffer = self.queue.commandBuffer().expect("Metal 의 큐는 자리가 날 때까지 기다렸다가 명령 버퍼를 준다");
		command_buffer.setLabel(Some(&NSString::from_str(label)));
		command_buffer
	}

	//==============================================================================
	/// 본 명령 버퍼. (없으면 연다, 열린 옮기기는 닫는다)
	//==============================================================================
	pub(crate) fn open_main(&mut self) -> &MetalCommandBuffer {
		self.close_main_blit();
		self.close_screen_tail(false);
		if self.main_buffer.is_none() {
			self.main_buffer = Some(self.create_command_buffer("vanilla-engine 본 명령"));
		}
		self.main_buffer.as_ref().expect("위에서 열었다")
	}

	//==============================================================================
	/// 본 명령의 옮기기. (이어서 부르면 같은 것을 쓴다)
	//==============================================================================
	pub(crate) fn open_main_blit(&mut self) -> &MetalBlitEncoder {
		if self.main_blit.is_none() {
			let blit = self.open_main().blitCommandEncoder().expect("열린 명령 버퍼는 옮기기를 받는다");
			self.main_blit = Some(blit);
		}
		self.main_blit.as_ref().expect("위에서 열었다")
	}

	//==============================================================================
	/// 앞 명령 버퍼. (없으면 연다, 열린 옮기기는 닫는다)
	//==============================================================================
	fn open_prelude(&mut self) -> &MetalCommandBuffer {
		if let Some(blit) = self.prelude_blit.take() {
			blit.endEncoding();
		}
		if self.prelude_buffer.is_none() {
			self.prelude_buffer = Some(self.create_command_buffer("vanilla-engine 앞 명령"));
		}
		self.prelude_buffer.as_ref().expect("위에서 열었다")
	}

	//==============================================================================
	/// 앞 명령의 옮기기. (본 명령이 아직 쓰지 않은 텍스처의 올리기)
	//==============================================================================
	pub(crate) fn open_prelude_blit(&mut self) -> &MetalBlitEncoder {
		if self.prelude_blit.is_none() {
			let blit = self.open_prelude().blitCommandEncoder().expect("열린 명령 버퍼는 옮기기를 받는다");
			self.prelude_blit = Some(blit);
		}
		self.prelude_blit.as_ref().expect("위에서 열었다")
	}

	//==============================================================================
	/// 막 지은 판의 모든 단계와 층을 비우기. (색 0, 깊이 1, 스텐실 0. 그리는 것이 없는 패스를 앞 명령에 단계마다 하나씩 적는다. 새 텍스처의 메모리에는 앞서 놓인 것이 남아 있다)
	///
	/// # 인자
	/// - `texture`: 판에 붙일 수 있게 지은 텍스처.
	/// - `format`: 형식.
	/// - `shape`: 꼴.
	/// - `level_count`: 밉 단계 수.
	//==============================================================================
	pub(crate) fn clear_fresh_target(&mut self, texture: &MetalTexture, format: TextureFormat, shape: TextureShape, level_count: u32) {
		autoreleasepool(|_| {
			for level in 0..level_count {
				let descriptor = MTLRenderPassDescriptor::new();
				let layer_count = read_layer_count(shape, level);
				if layer_count > 1 {
					// 여는 일은 이 수의 층 모두에 한다.
					descriptor.setRenderTargetArrayLength(layer_count as usize);
				}
				if format.is_depth() {
					let depth_descriptor = descriptor.depthAttachment();
					depth_descriptor.setTexture(Some(texture));
					depth_descriptor.setLevel(level as usize);
					depth_descriptor.setLoadAction(MTLLoadAction::Clear);
					depth_descriptor.setClearDepth(1.0);
					depth_descriptor.setStoreAction(MTLStoreAction::Store);
					if format.has_stencil() {
						let stencil_descriptor = descriptor.stencilAttachment();
						stencil_descriptor.setTexture(Some(texture));
						stencil_descriptor.setLevel(level as usize);
						stencil_descriptor.setLoadAction(MTLLoadAction::Clear);
						stencil_descriptor.setClearStencil(0);
						stencil_descriptor.setStoreAction(MTLStoreAction::Store);
					}
				}
				else {
					// SAFETY: 첫 색 판이다.
					let color_descriptor = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
					color_descriptor.setTexture(Some(texture));
					color_descriptor.setLevel(level as usize);
					color_descriptor.setLoadAction(MTLLoadAction::Clear);
					color_descriptor.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
					color_descriptor.setStoreAction(MTLStoreAction::Store);
				}
				let encoder = self.open_prelude().renderCommandEncoderWithDescriptor(&descriptor).expect("열린 명령 버퍼는 패스를 받는다");
				encoder.endEncoding();
			}
		});
	}

	//==============================================================================
	/// 본 명령의 옮기기 닫기.
	//==============================================================================
	fn close_main_blit(&mut self) {
		if let Some(blit) = self.main_blit.take() {
			blit.endEncoding();
		}
	}

	//==============================================================================
	/// 닫은 화면의 그리기를 쥐고 있기. (본 명령을 다시 열거나 낼 때 끝난다)
	//==============================================================================
	pub(crate) fn hold_screen_tail(&mut self, screen_tail: ScreenTail) {
		self.screen_tail = Some(screen_tail);
	}

	//==============================================================================
	/// 쥐고 있던 화면의 그리기 끝내기.
	///
	/// # 인자
	/// - `is_frame_end`: 이 프레임에서 화면에 더 그릴 것이 없는지. (표본과 깊이와 스텐실을 버린다, 다음 프레임의 화면은 정해지지 않은 채로 연다)
	//==============================================================================
	pub(crate) fn close_screen_tail(&mut self, is_frame_end: bool) {
		let Some(ScreenTail { encoder, is_resolved, store_actions }) = self.screen_tail.take() else {
			return;
		};
		let last_color_action = if is_resolved { MTLStoreAction::MultisampleResolve } else { MTLStoreAction::Store };
		let [color_action, depth_action, stencil_action] = if is_frame_end { [last_color_action, MTLStoreAction::DontCare, MTLStoreAction::DontCare] } else { store_actions };
		// SAFETY: 화면의 판은 색 하나와 깊이와 스텐실이고 남기는 일을 정하지 않은 채 열었다.
		unsafe {
			encoder.setColorStoreAction_atIndex(color_action, 0);
		}
		encoder.setDepthStoreAction(depth_action);
		encoder.setStencilStoreAction(stencil_action);
		encoder.endEncoding();
	}

	//==============================================================================
	/// 앞 명령을 먼저 내기. (올릴 것이 많이 쌓였을 때, 차례는 그대로다)
	//==============================================================================
	pub(crate) fn commit_prelude(&mut self) {
		if let Some(blit) = self.prelude_blit.take() {
			blit.endEncoding();
		}
		if let Some(command_buffer) = self.prelude_buffer.take() {
			command_buffer.commit();
			self.committed_list.push(command_buffer);
		}
	}

	//==============================================================================
	/// 모은 것을 내기. (그리기 명령은 모두 닫은 뒤에 부른다, 모은 것이 없으면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 낸 차례. (모은 것이 없으면 마지막으로 낸 차례)
	//==============================================================================
	pub(crate) fn submit(&mut self) -> u64 {
		self.commit_prelude();
		self.close_main_blit();
		self.close_screen_tail(false);
		if let Some(command_buffer) = self.main_buffer.take() {
			command_buffer.commit();
			self.committed_list.push(command_buffer);
		}
		if !self.committed_list.is_empty() {
			self.submission_list.push_back(Submission { serial: self.serial, command_buffer_list: std::mem::take(&mut self.committed_list) });
			self.serial += 1;
		}
		self.collect();
		if self.submission_list.len() > MAXIMUM_SUBMISSION_COUNT {
			let serial = self.submission_list[self.submission_list.len() - MAXIMUM_SUBMISSION_COUNT].serial;
			self.wait_for(serial);
		}
		self.serial - 1
	}

	//==============================================================================
	/// 낸 것이 없는 프레임의 차례 넘기기. (submit 다음에 부른다)
	/// - 차례는 명령을 내야 넘어간다. 그리는 것 없이 버퍼만 고치는 프레임이 이어지면 그 자리들이 끝나지 않은 것으로 남아 메모리가 프레임마다 는다. GPU 에 남은 일이 없으면 이번 차례는 끝난 것이다.
	/// - GPU 가 아직 앞 차례를 하고 있으면 두고, 다음 프레임에 다시 본다.
	//==============================================================================
	pub(crate) fn finish_empty_frame(&mut self) {
		if self.submission_list.is_empty() {
			self.completed_serial = self.serial;
			self.serial += 1;
		}
	}

	//==============================================================================
	/// 끝난 묶음 거두기. (기다리지 않는다, GPU 의 오류는 표준 오류에 적는다)
	//==============================================================================
	pub(crate) fn collect(&mut self) {
		while let Some(submission) = self.submission_list.front() {
			let is_completed = submission.command_buffer_list.iter().all(|command_buffer| matches!(command_buffer.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error));
			if !is_completed {
				return;
			}
			let submission = self.submission_list.pop_front().expect("위에서 보았다");
			self.completed_serial = submission.serial;
			let error_count = self.error_count;
			for command_buffer in &submission.command_buffer_list {
				self.finish_command_buffer(submission.serial, command_buffer);
			}
			self.failed_submission_count = if self.error_count > error_count { self.failed_submission_count + 1 } else { 0 };
			// 하나가 실패하면 겹쳐 낸 것들도 따라 실패한다. 그 한도를 넘게 이어지면 실패를 안 뒤에 낸 것까지 실패한 것이라 더 그려지지 않는다.
			if self.failed_submission_count > MAXIMUM_SUBMISSION_COUNT {
				self.is_device_lost = true;
			}
		}
	}

	//==============================================================================
	/// 끝난 명령 버퍼 하나의 오류와 시간 읽기.
	//==============================================================================
	fn finish_command_buffer(&mut self, serial: u64, command_buffer: &MetalCommandBuffer) {
		if command_buffer.status() == MTLCommandBufferStatus::Error {
			autoreleasepool(|_| {
				let (code, text) = command_buffer.error().map_or((0, String::from("까닭 없음")), |error| (error.code(), error.localizedDescription().to_string()));
				self.error_count += 1;
				let is_lost = [MTLCommandBufferError::DeviceRemoved, MTLCommandBufferError::AccessRevoked].iter().any(|error| error.0 as isize == code);
				self.is_device_lost |= is_lost;
				let reason = if code == MTLCommandBufferError::OutOfMemory.0 as isize { "GPU 의 메모리가 모자랍니다. " } else { "" };
				eprintln!("Metal 장치: GPU 가 명령을 끝내지 못했습니다. {}({}, 코드 {})", reason, text, code);
			});
		}
		// GPU 는 앞 명령 버퍼의 화소를 칠하면서 다음 것의 정점을 먼저 시작한다. 겹친 동안은 앞의 것이 쓴 시간으로 친다. (빼지 않으면 뒤의 재기가 앞의 재기만큼 부푼다)
		let span = [command_buffer.GPUStartTime().max(self.last_end_time), command_buffer.GPUEndTime()];
		self.last_end_time = self.last_end_time.max(span[1]);
		if span[1] <= span[0] {
			return;
		}
		for (_, timer) in &mut self.timer_list {
			if serial >= timer.first_serial && timer.end_serial.is_none_or(|end_serial| serial < end_serial) {
				timer.span_list.push(span);
			}
		}
	}

	//==============================================================================
	/// 그 차례가 끝날 때까지 기다리기. (낸 것만)
	//==============================================================================
	pub(crate) fn wait_for(&mut self, serial: u64) {
		for submission in self.submission_list.iter().take_while(|submission| submission.serial <= serial) {
			for command_buffer in &submission.command_buffer_list {
				command_buffer.waitUntilCompleted();
			}
		}
		self.collect();
	}

	//==============================================================================
	/// 재기 시작. (앞의 것을 낸 뒤에 부른다)
	//==============================================================================
	pub(crate) fn begin_timer(&mut self, timer_index: u32) {
		self.delete_timer(timer_index);
		self.timer_list.push((timer_index, TimerRecord { first_serial: self.serial, end_serial: None, span_list: Vec::new() }));
	}

	//==============================================================================
	/// 재기 끝. (재던 것을 낸 뒤에 부른다, 마지막에 연 것을 닫는다)
	//==============================================================================
	pub(crate) fn end_timer(&mut self) {
		if let Some((_, timer)) = self.timer_list.iter_mut().rev().find(|(_, timer)| timer.end_serial.is_none()) {
			timer.end_serial = Some(self.serial);
		}
	}

	//==============================================================================
	/// 잰 시간. (구간은 서로 겹치지 않는다, finish_command_buffer)
	///
	/// # 돌려줌
	/// 나노초. 아직 끝나지 않았거나 모르는 재기면 None.
	//==============================================================================
	pub(crate) fn read_timer(&mut self, timer_index: u32) -> Option<u64> {
		self.collect();
		let (_, timer) = self.timer_list.iter().find(|(index, _)| *index == timer_index)?;
		if timer.end_serial? > self.completed_serial + 1 {
			return None;
		}
		let second_count: f64 = timer.span_list.iter().map(|[start, end]| end - start).sum();
		Some((second_count * 1.0e9) as u64)
	}

	//==============================================================================
	/// 재기 지우기.
	//==============================================================================
	pub(crate) fn delete_timer(&mut self, timer_index: u32) {
		self.timer_list.retain(|(index, _)| *index != timer_index);
	}
}
