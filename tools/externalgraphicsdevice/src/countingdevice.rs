//==============================================================================
//! 부른 수를 세는 그래픽 장치. (하는 일은 엔진의 빈 장치가 한다)
//! - 다른 장치를 감싸는 백엔드의 본보기이기도 하다. 엔진의 공개된 이름만 쓰고 glow 에 기대지 않는다.
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::graphicsdevice::*;

//==============================================================================
/// 장치가 받은 것.
//==============================================================================
#[derive(Default)]
pub struct CallRecord {
	/// 부른 차례대로의 큰 걸음. (프레임, 패스, 화면 넘기기)
	pub step_list: Vec<String>,
	/// 그리기의 수.
	pub draw_count: usize,
	/// 지은 프로그램의 이름.
	pub program_name_list: Vec<String>,
	/// 장치를 지은 수. (잃으면 엔진이 하나 더 청한다)
	pub device_count: usize,
	/// 화면의 패스를 연 프레임인지.
	is_screen_drawn: bool,
}

/// 게임과 나눠 보는 기록.
pub type SharedCallRecord = Rc<RefCell<CallRecord>>;

//==============================================================================
/// 부른 수를 세고 빈 장치에 넘기는 장치.
//==============================================================================
pub struct CountingDevice {
	inner: NullDevice,
	record: SharedCallRecord,
}

impl CountingDevice {
	//==============================================================================
	/// 짓기.
	///
	/// # 인자
	/// - `screen_sample_count`: 화면의 표본 수.
	/// - `record`: 적을 곳.
	//==============================================================================
	pub fn new(screen_sample_count: u32, record: SharedCallRecord) -> CountingDevice {
		record.borrow_mut().device_count += 1;
		CountingDevice { inner: NullDevice::new(screen_sample_count), record }
	}

	//==============================================================================
	/// 걸음 하나 적기.
	//==============================================================================
	fn note(&self, step: String) {
		self.record.borrow_mut().step_list.push(step);
	}
}

/// 안의 장치에 그대로 넘기는 함수들.
macro_rules! forward_calls {
	($($name:ident($($argument:ident: $argument_type:ty),*) $(-> $return_type:ty)?;)*) => {
		$(
			fn $name(&self, $($argument: $argument_type),*) $(-> $return_type)? {
				self.inner.$name($($argument),*)
			}
		)*
	};
}

impl GraphicsDevice for CountingDevice {
	forward_calls! {
		get_limits() -> &DeviceLimits;
		read_format_support(format: TextureFormat) -> FormatSupport;
		create_texture(descriptor: &TextureDescriptor) -> Result<TextureHandle, String>;
		write_texture(texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize);
		set_texture_sampler(texture: TextureHandle, sampler: &SamplerDescriptor);
		generate_mipmap(texture: TextureHandle);
		delete_texture(texture: TextureHandle);
		create_sampler(sampler: &SamplerDescriptor) -> Result<SamplerHandle, String>;
		delete_sampler(sampler: SamplerHandle);
		create_buffer(descriptor: &BufferDescriptor) -> Result<BufferHandle, String>;
		write_buffer(buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool);
		read_buffer(buffer: BufferHandle) -> Vec<u8>;
		delete_buffer(buffer: BufferHandle);
		create_vertex_input(descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String>;
		add_vertex_attributes(vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor);
		set_vertex_buffer(vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize);
		set_index_buffer(vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>);
		read_vertex_layout(vertex_input: VertexInputHandle) -> u32;
		delete_vertex_input(vertex_input: VertexInputHandle);
		create_surface(descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String>;
		read_surface_sample_count(surface: SurfaceHandle) -> u32;
		delete_surface(surface: SurfaceHandle);
		create_render_target(descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String>;
		check_render_target(render_target: RenderTargetHandle) -> Result<(), String>;
		set_render_target_view(render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>);
		read_target_signature(render_target: Option<RenderTargetHandle>) -> TargetSignature;
		delete_render_target(render_target: RenderTargetHandle);
		is_program_built(program: ProgramHandle) -> bool;
		finish_program(program: ProgramHandle) -> Result<(), String>;
		set_program_uniform_block(program: ProgramHandle, block_name: &str, block_binding: u32);
		find_attribute(program: ProgramHandle, name: &str) -> Option<u32>;
		list_integer_attributes(program: ProgramHandle) -> Vec<String>;
		list_samplers(program: ProgramHandle) -> Vec<ProgramSampler>;
		write_uniform(program: ProgramHandle, location: &UniformLocationHandle, value: UniformValue);
		delete_program(program: ProgramHandle);
		prepare_pipeline(descriptor: &PipelineDescriptor);
		flush();
		set_pipeline(descriptor: &PipelineDescriptor) -> Result<(), String>;
		set_vertex_input(vertex_input: Option<VertexInputHandle>);
		set_constant_attribute(location: u32, value: [f32; 4]);
		set_texture(texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>);
		set_uniform_buffer(block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>);
		set_viewport(rect: [i32; 4]);
		set_scissor(rect: Option<[i32; 4]>);
		set_stencil_reference(reference: u8);
		set_blend_color(color: [f32; 4]);
		clear_rect(rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>);
		blit(descriptor: &BlitDescriptor);
		resolve_target(descriptor: &ResolveDescriptor);
		copy_target_to_texture(source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion);
		read_target(source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String>;
		begin_timer(previous_timer: Option<TimerHandle>) -> Option<TimerHandle>;
		end_timer();
		read_timer(timer: TimerHandle) -> Option<u64>;
		take_timer_disjoint() -> bool;
		delete_timer(timer: TimerHandle);
		wait_idle();
	}

	fn get_name(&self) -> &str {
		"counting"
	}

	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		self.record.borrow_mut().program_name_list.push(String::from(descriptor.label));
		self.inner.create_program(descriptor)
	}

	//==============================================================================
	/// 유니폼의 자리. (제 번호로 짓고 되읽는 길이 엔진에 있는지 보려고 한 번 옮겨 담는다)
	//==============================================================================
	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<UniformLocationHandle> {
		self.inner.find_uniform(program, name).map(|location| UniformLocationHandle::from_index(location.read_index()))
	}

	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError> {
		self.note(format!("begin_frame {}x{}", screen_size[0], screen_size[1]));
		self.inner.begin_frame(screen_size)
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		// 화면에 그린 프레임만 화면을 넘긴다. (트레이트의 약속)
		let is_screen_drawn = std::mem::take(&mut self.record.borrow_mut().is_screen_drawn);
		self.note(String::from(if is_screen_drawn { "end_frame present" } else { "end_frame" }));
		self.inner.end_frame()
	}

	fn begin_pass(&self, descriptor: &PassDescriptor) {
		if descriptor.target.is_none() {
			self.record.borrow_mut().is_screen_drawn = true;
		}
		self.note(format!("begin_pass {}", descriptor.label));
		self.inner.begin_pass(descriptor);
	}

	fn end_pass(&self) {
		self.note(String::from("end_pass"));
		self.inner.end_pass();
	}

	fn draw(&self, draw_call: &DrawCall) {
		self.record.borrow_mut().draw_count += 1;
		self.inner.draw(draw_call);
	}
}
