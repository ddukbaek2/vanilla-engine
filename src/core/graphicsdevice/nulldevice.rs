//==============================================================================
//! 빈 장치. (GL 도 GPU 도 없이 모든 부름에 말이 되는 답을 준다, 네이티브만)
//! - 그리지 않는다. 자원의 꼴만 기억하고 내용은 들지 않는다. 읽기(read_target, read_buffer)는 0 이다.
//! - GPU 가 없는 기계에서 게임의 흐름을 끝까지 돌리는 데 쓴다. 데스크탑에서 VANILLA_GRAPHICS_DEVICE=null 로 고른다. 이때 창은 있어도 GL 컨텍스트는 짓지 않는다.
//! - 한도와 형식은 흔한 데스크탑 GPU 의 값이다. 한도가 0 이거나 표본 수가 비면 엔진이 다른 길로 가서 돌려 보는 뜻이 줄어든다.
//! - 셰이더는 짓지 않고 글의 선언만 읽는다. (shadertext.rs) 유니폼의 자리, 속성의 자리, 샘플러의 목록이 거기서 나온다. 글이 틀려도 대개 모른다. 셰이더가 맞는지는 OpenGL 장치로 본다.
//! - 그리기마다 묻는 것은 가벼운 표에서 바로 답한다. 이 장치로 재면 엔진만의 CPU 시간이 나온다.
//! - 부르는 차례의 약속은 보지 않는다. 그것은 검사 장치(checkdevice.rs)를 겹쳐 본다.
//==============================================================================
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::graphic::GlUniformLocation;
use crate::core::graphicsdevice::gldevice::HandleTable;
use crate::core::graphicsdevice::shaderpack::{ShaderReflection, ShaderUniformLocation};
use crate::core::graphicsdevice::shadertext;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::num::NonZeroU32;

/// 받는 표본 수. (멀티샘플 판과 화면)
const SAMPLE_COUNT_LIST: [u32; 2] = [4, 2];

//==============================================================================
/// 지은 프로그램 하나.
//==============================================================================
struct NullProgram {
	reflection: ShaderReflection,
	/// 속성의 이름과 자리. (지을 때 고른 것, 글에 적힌 것, 남은 자리의 차례)
	attribute_list: Vec<(String, u32)>,
	/// 유니폼 자리마다의 유니폼. (자리의 번호가 곧 차례다)
	location_list: Vec<ShaderUniformLocation>,
}

//==============================================================================
/// 정점 묶음의 꼴.
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct NullLayout {
	attribute_list: Vec<VertexAttribute>,
	layout_list: Vec<VertexBufferLayout>,
}

//==============================================================================
/// 살아 있는 자원의 꼴.
//==============================================================================
#[derive(Default)]
struct NullMemory {
	/// 지금까지 준 번호의 수. (자원의 종류를 가리지 않고 하나씩 는다, 지운 번호는 다시 주지 않는다)
	handle_count: u32,
	texture_table: HandleTable<TextureHandle, TextureFormat>,
	/// 표면마다의 형식과 표본 수.
	surface_table: HandleTable<SurfaceHandle, (TextureFormat, u32)>,
	target_table: HandleTable<RenderTargetHandle, TargetSignature>,
	/// 버퍼마다의 바이트 수.
	buffer_table: HandleTable<BufferHandle, usize>,
	/// 정점 묶음마다의 꼴과 그 번호.
	vertex_input_table: HandleTable<VertexInputHandle, (NullLayout, u32)>,
	/// 꼴마다의 번호. (1 부터)
	layout_number_table: HashMap<NullLayout, u32>,
	program_table: HandleTable<ProgramHandle, NullProgram>,
}

impl NullMemory {
	//==============================================================================
	/// 새 손잡이.
	//==============================================================================
	fn create_handle<T: DeviceHandle>(&mut self) -> T {
		self.handle_count += 1;
		T::from_index(NonZeroU32::new(self.handle_count).expect("하나 늘린 뒤라 0 이 아니다"))
	}

	//==============================================================================
	/// 붙인 것의 형식과 표본 수. (모르는 것이면 None)
	//==============================================================================
	fn read_attachment(&self, attachment: &RenderTargetAttachment) -> (Option<TextureFormat>, u32) {
		match attachment {
			RenderTargetAttachment::Texture(view) => (self.texture_table.get(&view.texture).copied(), 1),
			RenderTargetAttachment::Surface(surface) => self.surface_table.get(surface).map_or((None, 1), |(format, sample_count)| (Some(*format), *sample_count)),
		}
	}

	//==============================================================================
	/// 정점 묶음의 꼴을 기억하기. (처음 보는 꼴이면 번호를 준다)
	//==============================================================================
	fn remember_layout(&mut self, vertex_input: VertexInputHandle, mut layout: NullLayout) {
		// 속성의 차례는 꼴에 들지 않는다.
		layout.attribute_list.sort_by_key(|attribute| attribute.location);
		let next_number = self.layout_number_table.len() as u32 + 1;
		let number = *self.layout_number_table.entry(layout.clone()).or_insert(next_number);
		self.vertex_input_table.insert(vertex_input, (layout, number));
	}
}

//==============================================================================
/// 빈 장치. (GPU 없이 모든 부름에 말이 되는 답을 준다, 그리지 않고 읽으면 0 이다)
/// - 백엔드가 없는 기계에서 게임의 흐름을 돌리거나, 감싸서 부르는 차례를 보는 시험을 지을 때 쓴다.
///
/// # 예제
/// GPU 없이 자원의 꼴을 묻기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice, TextureFormat};
///
/// let device = NullDevice::new(4);
/// assert_eq!(device.get_name(), "null");
/// assert!(device.read_format_support(TextureFormat::Rgba16Float).is_render_target);
/// let mut pixels = [9u8; 16];
/// device.begin_frame([2, 2]).unwrap();
/// device.read_target(None, 0, [0, 0, 2, 2], TextureFormat::Rgba8Unorm, &mut pixels).unwrap();
/// assert_eq!(pixels, [0; 16]);
/// ```
//==============================================================================
pub struct NullDevice {
	limits: DeviceLimits,
	screen_signature: TargetSignature,
	memory: RefCell<NullMemory>,
	/// 일부러 잃게 했는지. (lose_device, 되살리는 길을 GPU 없이 돌려 볼 때)
	is_lost: Cell<bool>,
}

impl NullDevice {
	//==============================================================================
	/// 한도 고치기. (한도가 다른 기계를 흉내 내는 시험)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn set_limits_for_test(&mut self, change: impl FnOnce(&mut DeviceLimits)) {
		change(&mut self.limits);
	}

	//==============================================================================
	/// 짓기.
	///
	/// # 인자
	/// - `screen_sample_count`: 화면의 표본 수. (받는 수 가운데 이것을 넘지 않는 것, 2 보다 작으면 1)
	///
	/// # 돌려줌
	/// 빈 장치. (한도와 형식은 흔한 데스크탑 GPU 의 값이다)
	//==============================================================================
	pub fn new(screen_sample_count: u32) -> NullDevice {
		let sample_count = SAMPLE_COUNT_LIST.into_iter().find(|sample_count| *sample_count <= screen_sample_count).unwrap_or(1);
		let mut screen_signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24Stencil8), sample_count: sample_count as u8, ..TargetSignature::EMPTY };
		screen_signature.colors[0] = Some(TextureFormat::Rgba8Unorm);
		NullDevice {
			limits: DeviceLimits {
				maximum_texture_size: 16384,
				maximum_cube_size: 16384,
				maximum_array_layers: 2048,
				maximum_volume_size: 2048,
				maximum_viewport_size: [16384, 16384],
				maximum_fragment_samplers: 16,
				maximum_vertex_samplers: 16,
				maximum_texture_units: 32,
				maximum_color_attachments: MAXIMUM_COLOR_ATTACHMENT_COUNT as u32,
				maximum_vertex_attributes: 16,
				maximum_uniform_block_bytes: 65536,
				uniform_offset_alignment: 256,
				maximum_sample_count: SAMPLE_COUNT_LIST[0],
				maximum_anisotropy: Some(16.0),
				has_timer: false,
				has_parallel_program_build: false,
			},
			screen_signature,
			memory: RefCell::new(NullMemory::default()),
			is_lost: Cell::new(false),
		}
	}
}

//==============================================================================
/// 속성마다의 자리 정하기. (지을 때 고른 것이 먼저이고, 글에 적힌 것, 나머지는 빈 자리의 차례다)
//==============================================================================
fn assign_attribute_locations(reflection: &ShaderReflection, chosen_list: &[(&str, u32)]) -> Vec<(String, u32)> {
	let find_chosen = |name: &str| chosen_list.iter().find(|(chosen_name, _)| *chosen_name == name).map(|(_, location)| *location);
	let mut attribute_list: Vec<(String, u32)> = Vec::new();
	let mut free_list = Vec::new();
	let mut used_mask: u64 = 0;
	for attribute in &reflection.attributes {
		// 행렬은 열마다 자리 하나를 이어 쓴다.
		let column_mask = (1u64 << attribute.value_type.column_count) - 1;
		match attribute.source_location.or_else(|| find_chosen(&attribute.name)) {
			Some(location) => {
				used_mask |= column_mask << location;
				attribute_list.push((attribute.name.clone(), location));
			}
			None => {
				free_list.push((attribute.name.clone(), column_mask));
			}
		}
	}
	for (name, column_mask) in free_list {
		let location = (0..32).find(|location| used_mask & (column_mask << location) == 0).unwrap_or(0);
		used_mask |= column_mask << location;
		attribute_list.push((name, location));
	}
	attribute_list
}

impl GraphicsDevice for NullDevice {
	fn get_name(&self) -> &str {
		"null"
	}

	fn get_limits(&self) -> &DeviceLimits {
		&self.limits
	}

	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		// 압축 형식은 데스크탑 GPU 의 것만 받는다. (BC 계열과 누르지 않은 실수)
		if let TextureFormat::Compressed(compressed_format, _) = format {
			let is_sampled = matches!(compressed_format, CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba | CompressedTextureFormat::Bc3 | CompressedTextureFormat::Bc4 | CompressedTextureFormat::Bc5 | CompressedTextureFormat::Bc7 | CompressedTextureFormat::Rgba16Float);
			return FormatSupport { is_sampled, is_filtered: is_sampled, ..FormatSupport::default() };
		}
		let is_integer = format.is_integer();
		// 세 채널 형식은 읽기만 한다. 세 채널 8 비트는 GL 이 판으로도 받는다.
		let is_render_target = !matches!(format, TextureFormat::Rgb16Float | TextureFormat::Rgb32Float);
		FormatSupport {
			is_sampled: true,
			is_filtered: !is_integer,
			is_compare_filtered: format.is_depth(),
			is_render_target,
			is_blended: is_render_target && !is_integer && !format.is_depth(),
			sample_counts: if is_render_target && !is_integer { SAMPLE_COUNT_LIST.to_vec() } else { Vec::new() },
		}
	}

	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		let mut memory = self.memory.borrow_mut();
		let texture = memory.create_handle();
		memory.texture_table.insert(texture, descriptor.format);
		Ok(texture)
	}

	fn write_texture(&self, _texture: TextureHandle, _region: &TextureRegion, _format: TextureFormat, _bytes: &[u8], _row_byte_count: usize) {
	}

	fn set_texture_sampler(&self, _texture: TextureHandle, _sampler: &SamplerDescriptor) {
	}

	fn generate_mipmap(&self, _texture: TextureHandle) {
	}

	fn delete_texture(&self, texture: TextureHandle) {
		self.memory.borrow_mut().texture_table.remove(&texture);
	}

	fn create_sampler(&self, _sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		Ok(self.memory.borrow_mut().create_handle())
	}

	fn delete_sampler(&self, _sampler: SamplerHandle) {
	}

	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		let mut memory = self.memory.borrow_mut();
		let buffer = memory.create_handle();
		memory.buffer_table.insert(buffer, descriptor.byte_count);
		Ok(buffer)
	}

	fn write_buffer(&self, buffer: BufferHandle, _byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		if is_rest_discarded {
			self.memory.borrow_mut().buffer_table.insert(buffer, bytes.len());
		}
	}

	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		vec![0; self.memory.borrow().buffer_table.get(&buffer).copied().unwrap_or(0)]
	}

	fn delete_buffer(&self, buffer: BufferHandle) {
		self.memory.borrow_mut().buffer_table.remove(&buffer);
	}

	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		let mut memory = self.memory.borrow_mut();
		let vertex_input = memory.create_handle();
		memory.remember_layout(vertex_input, NullLayout { attribute_list: descriptor.attributes.to_vec(), layout_list: descriptor.layouts.to_vec() });
		Ok(vertex_input)
	}

	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		let mut memory = self.memory.borrow_mut();
		let mut layout = memory.vertex_input_table.get(&vertex_input).map(|(layout, _)| layout.clone()).unwrap_or_default();
		let slot_count = layout.layout_list.len() as u32;
		layout.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added| added.location != attribute.location));
		layout.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: attribute.buffer_slot + slot_count, ..*attribute }));
		layout.layout_list.extend_from_slice(descriptor.layouts);
		memory.remember_layout(vertex_input, layout);
	}

	fn set_vertex_buffer(&self, _vertex_input: VertexInputHandle, _buffer_slot: u32, _buffer: BufferHandle, _byte_offset: usize) {
	}

	fn set_index_buffer(&self, _vertex_input: VertexInputHandle, _index: Option<(BufferHandle, IndexFormat)>) {
	}

	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		let memory = self.memory.borrow();
		memory.vertex_input_table.get(&vertex_input).map_or(0, |(_, number)| *number)
	}

	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		self.memory.borrow_mut().vertex_input_table.remove(&vertex_input);
	}

	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		let mut memory = self.memory.borrow_mut();
		let surface = memory.create_handle();
		memory.surface_table.insert(surface, (descriptor.format, descriptor.sample_count.max(1)));
		Ok(surface)
	}

	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		self.memory.borrow().surface_table.get(&surface).map_or(1, |(_, sample_count)| *sample_count)
	}

	fn delete_surface(&self, surface: SurfaceHandle) {
		self.memory.borrow_mut().surface_table.remove(&surface);
	}

	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		let mut memory = self.memory.borrow_mut();
		let mut signature = TargetSignature::EMPTY;
		for (slot, color) in signature.colors.iter_mut().zip(descriptor.colors) {
			if let Some(color) = color {
				let (format, sample_count) = memory.read_attachment(color);
				*slot = format;
				signature.sample_count = signature.sample_count.max(sample_count as u8);
			}
		}
		if let Some(depth_stencil) = &descriptor.depth_stencil {
			let (format, sample_count) = memory.read_attachment(depth_stencil);
			signature.depth_stencil = format;
			signature.sample_count = signature.sample_count.max(sample_count as u8);
		}
		let render_target = memory.create_handle();
		memory.target_table.insert(render_target, signature);
		Ok(render_target)
	}

	fn check_render_target(&self, _render_target: RenderTargetHandle) -> Result<(), String> {
		Ok(())
	}

	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		let mut memory = self.memory.borrow_mut();
		let format = view.and_then(|view| memory.texture_table.get(&view.texture).copied());
		if let Some(slot) = memory.target_table.get_mut(&render_target).and_then(|signature| signature.colors.get_mut(attachment_index)) {
			*slot = format;
		}
	}

	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		render_target.map_or(self.screen_signature, |render_target| self.memory.borrow().target_table.get(&render_target).copied().unwrap_or(TargetSignature::EMPTY))
	}

	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		self.memory.borrow_mut().target_table.remove(&render_target);
	}

	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		let reflection = shadertext::read_reflection(descriptor.vertex_source, descriptor.fragment_source)?;
		let attribute_list = assign_attribute_locations(&reflection, descriptor.attribute_locations);
		let value_list = reflection.uniforms.iter().enumerate().flat_map(|(index, uniform)| (0..uniform.count).map(move |element| ShaderUniformLocation::Value { index: index as u32, element }));
		let sampler_list = reflection.samplers.iter().enumerate().flat_map(|(index, sampler)| (0..sampler.count).map(move |element| ShaderUniformLocation::Sampler { index: index as u32, element }));
		let location_list = value_list.chain(sampler_list).collect();
		let mut memory = self.memory.borrow_mut();
		let program = memory.create_handle();
		memory.program_table.insert(program, NullProgram { reflection, attribute_list, location_list });
		Ok(program)
	}

	fn is_program_built(&self, _program: ProgramHandle) -> bool {
		true
	}

	fn finish_program(&self, _program: ProgramHandle) -> Result<(), String> {
		Ok(())
	}

	fn set_program_uniform_block(&self, _program: ProgramHandle, _block_name: &str, _block_binding: u32) {
	}

	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32> {
		self.memory.borrow().program_table.get(&program)?.attribute_list.iter().find(|(attribute_name, _)| attribute_name == name).map(|(_, location)| *location)
	}

	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String> {
		self.memory.borrow().program_table.get(&program).map_or_else(Vec::new, |record| record.reflection.list_integer_attributes())
	}

	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		self.memory.borrow().program_table.get(&program).map_or_else(Vec::new, |record| record.reflection.list_samplers())
	}

	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		let memory = self.memory.borrow();
		let record = memory.program_table.get(&program)?;
		let location = record.reflection.find_uniform(name)?;
		record.location_list.iter().position(|known_location| *known_location == location).map(|index| glow::NativeUniformLocation(index as u32))
	}

	fn write_uniform(&self, _program: ProgramHandle, _location: &GlUniformLocation, _value: UniformValue) {
	}

	fn delete_program(&self, program: ProgramHandle) {
		self.memory.borrow_mut().program_table.remove(&program);
	}

	fn prepare_pipeline(&self, _descriptor: &PipelineDescriptor) {
	}

	fn begin_frame(&self, _screen_size: [u32; 2]) -> Result<(), DeviceError> {
		if self.is_lost.get() { Err(DeviceError::DeviceLost) } else { Ok(()) }
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		if self.is_lost.get() { Err(DeviceError::DeviceLost) } else { Ok(()) }
	}

	fn lose_device(&self) -> bool {
		self.is_lost.set(true);
		true
	}

	fn flush(&self) {
	}

	fn begin_pass(&self, _descriptor: &PassDescriptor) {
	}

	fn end_pass(&self) {
	}

	fn set_pipeline(&self, _descriptor: &PipelineDescriptor) -> Result<(), String> {
		Ok(())
	}

	fn set_vertex_input(&self, _vertex_input: Option<VertexInputHandle>) {
	}

	fn set_constant_attribute(&self, _location: u32, _value: [f32; 4]) {
	}

	fn set_texture(&self, _texture_unit: u32, _texture: Option<TextureHandle>, _sampler: Option<SamplerHandle>) {
	}

	fn set_uniform_buffer(&self, _block_binding: u32, _buffer: BufferHandle, _byte_range: Option<(usize, usize)>) {
	}

	fn set_viewport(&self, _rect: [i32; 4]) {
	}

	fn set_scissor(&self, _rect: Option<[i32; 4]>) {
	}

	fn set_stencil_reference(&self, _reference: u8) {
	}

	fn set_blend_color(&self, _color: [f32; 4]) {
	}

	fn clear_rect(&self, _rect: [i32; 4], _colors: &[Option<[f32; 4]>], _color_write: [bool; 4], _depth: Option<f32>, _stencil: Option<(u8, u8)>) {
	}

	fn draw(&self, _draw_call: &DrawCall) {
	}

	fn blit(&self, _descriptor: &BlitDescriptor) {
	}

	fn resolve_target(&self, _descriptor: &ResolveDescriptor) {
	}

	fn copy_target_to_texture(&self, _source: Option<RenderTargetHandle>, _source_origin: [i32; 2], _texture: TextureHandle, _region: &TextureRegion) {
	}

	fn read_target(&self, _source: Option<RenderTargetHandle>, _attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let [width, height] = [rect[2], rect[3]].map(|size| size.max(0) as u32);
		let byte_count = format.compute_row_byte_count(width) * height as usize;
		if bytes.len() < byte_count {
			return Err(format!("GraphicsDevice::read_target: 받을 자리가 모자랍니다. ({} x {} 에 {} 바이트, 받은 자리 {} 바이트)", width, height, byte_count, bytes.len()));
		}
		bytes[..byte_count].fill(0);
		Ok(())
	}

	fn begin_timer(&self, _previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		None
	}

	fn end_timer(&self) {
	}

	fn read_timer(&self, _timer: TimerHandle) -> Option<u64> {
		None
	}

	fn take_timer_disjoint(&self) -> bool {
		false
	}

	fn delete_timer(&self, _timer: TimerHandle) {
	}

	fn wait_idle(&self) {
	}
}
