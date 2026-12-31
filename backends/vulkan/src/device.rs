//==============================================================================
//! Vulkan 장치. (자원의 표와 GraphicsDevice 의 구현)
//! - 트레이트의 함수는 &self 를 받으므로 안의 것은 RefCell 하나(DeviceState)에 담는다. 장치는 지은 스레드에서만 쓴다.
//! - 실제 일은 pass.rs(패스와 그리기), copy.rs(올리기와 옮기기), texture.rs, vertexinput.rs, builder.rs, pipeline.rs 가 나눠 한다.
//==============================================================================
use crate::builder::{ProgramRecord, ShaderBuilder, VulkanShaders};
use crate::commands::CommandStream;
use crate::descriptors::DescriptorTables;
use crate::format::{read_support, supports_sample_count};
use crate::gpu::Gpu;
use crate::memory::{BufferChunk, BufferSlice, BufferSource, Graveyard, GraveyardCloser, MemoryArena, MemoryKind};
use crate::monitor::{MonitorCounts, VulkanMonitor};
use crate::pass::{PassState, CHANGED_BLOCK, CHANGED_PIPELINE, CHANGED_TEXTURE, CHANGED_VERTEX_INPUT};
use crate::pipeline::PipelineCache;
use crate::quads::{Quad, QuadKind, QuadRenderer};
use crate::renderpass::FramebufferTable;
use crate::texture::{read_layer_count, read_level_size, ImageState, ImageView, ResourcePlan, Sampler, SurfaceRecord, TargetAttachment, TextureBuilder, TextureRecord, TextureResource};
use crate::vertexinput::{BufferMemory, BufferRecord};
use crate::window::{WindowOutput, WINDOW_FORMAT};
use crate::windowtarget::{WindowSurface, WindowTarget};
use ash::vk;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use vanilla::core::graphic::GlUniformLocation;
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderPack, ShaderPackLibrary, ShaderTarget};
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{check_vertex_input_descriptor, EmptyTextureKey, SamplerBinding, SlotTable, VertexInputRecord, VertexLayout, VertexLayoutTable};

/// 겹쳐 도는 프레임의 수. (CPU 가 적는 하나와 GPU 가 그리는 둘)
const FRAME_COUNT_IN_FLIGHT: usize = 3;
/// 비어 있는 유니폼 블록과 정점 버퍼에 거는 0 의 바이트. (유니폼 블록 하나의 한도)
const ZERO_BYTE_COUNT: usize = 64 * 1024;
/// 화면으로 그리는 판의 색 형식.
const SCREEN_COLOR_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
/// 화면으로 그리는 판의 깊이 형식.
const SCREEN_DEPTH_FORMAT: TextureFormat = TextureFormat::Depth24Stencil8;

/// 묶은 것이 없는 샘플러에 거는 것 하나.
pub(crate) struct EmptyTexture {
	pub(crate) resource: Rc<TextureResource>,
	pub(crate) view: Rc<ImageView>,
	pub(crate) sampler: Rc<Sampler>,
}

/// 묶은 것이 없는 샘플러에 거는 텍스처. (GL 처럼 검은 불투명으로 읽힌다)
#[derive(Default)]
pub(crate) struct EmptyTextures {
	texture_table: HashMap<EmptyTextureKey, EmptyTexture>,
}

impl EmptyTextures {
	//==============================================================================
	/// 샘플러에 맞는 것. (프로그램을 다 지을 때 미리 지어 둔다)
	//==============================================================================
	#[inline]
	pub(crate) fn find(&self, binding: &SamplerBinding) -> &EmptyTexture {
		&self.texture_table[&binding.read_empty_texture_key()]
	}
}

/// 렌더 판 하나의 기억.
#[derive(Clone)]
pub(crate) struct TargetRecord {
	pub(crate) color_list: Vec<Option<TargetAttachment>>,
	pub(crate) depth_stencil: Option<TargetAttachment>,
	pub(crate) signature: TargetSignature,
	pub(crate) size: [u32; 2],
}

impl TargetRecord {
	//==============================================================================
	/// 붙은 것으로 꼴과 크기 셈하기. (크기는 붙은 것 가운데 가장 작은 것)
	//==============================================================================
	fn new(color_list: Vec<Option<TargetAttachment>>, depth_stencil: Option<TargetAttachment>) -> TargetRecord {
		let mut record = TargetRecord { color_list, depth_stencil, signature: TargetSignature::EMPTY, size: [0, 0] };
		record.update();
		record
	}

	//==============================================================================
	/// 붙은 것이 바뀐 뒤 꼴과 크기 다시 셈하기.
	//==============================================================================
	fn update(&mut self) {
		let mut signature = TargetSignature::EMPTY;
		let mut size = [u32::MAX; 2];
		for (index, attachment) in self.color_list.iter().enumerate() {
			if let Some(attachment) = attachment {
				signature.colors[index] = Some(attachment.format);
			}
		}
		signature.depth_stencil = self.depth_stencil.as_ref().map(|attachment| attachment.format);
		for attachment in self.color_list.iter().flatten().chain(&self.depth_stencil) {
			signature.sample_count = signature.sample_count.max(attachment.sample_count as u8);
			size = [size[0].min(attachment.size[0]), size[1].min(attachment.size[1])];
		}
		self.signature = signature;
		self.size = if size[0] == u32::MAX { [0, 0] } else { size };
	}
}

/// 장치의 안.
pub(crate) struct DeviceState {
	pub(crate) commands: CommandStream,
	pub(crate) shader_builder: Arc<ShaderBuilder>,
	/// 고를 때 아직 지어지지 않은 파이프라인의 수.
	pub(crate) stall_count: usize,
	pub(crate) buffers: BufferMemory,
	pub(crate) staged_byte_count: usize,
	pub(crate) builder: TextureBuilder,
	pub(crate) descriptor_tables: DescriptorTables,
	pub(crate) pipelines: PipelineCache,
	pub(crate) quads: QuadRenderer,
	/// 네모를 그리느라 연 렌더 패스의 번호와 그 보기의 번호.
	pub(crate) quad_rendering: Option<(u64, u32)>,
	pub(crate) framebuffers: FramebufferTable,
	pub(crate) empty_textures: EmptyTextures,
	pub(crate) zero_slice: BufferSlice,
	pub(crate) texture_table: SlotTable<TextureRecord>,
	pub(crate) sampler_table: SlotTable<Rc<Sampler>>,
	pub(crate) buffer_table: SlotTable<BufferRecord>,
	pub(crate) vertex_input_table: SlotTable<VertexInputRecord>,
	pub(crate) vertex_layouts: VertexLayoutTable,
	surface_table: SlotTable<SurfaceRecord>,
	pub(crate) target_table: SlotTable<TargetRecord>,
	pub(crate) program_table: SlotTable<ProgramRecord>,
	timer_table: SlotTable<()>,
	/// 화면으로 그리는 판. (첫 행이 아래다)
	screen: Option<TargetRecord>,
	/// 화면의 표본 수.
	screen_sample_count: u32,
	/// 화면이 멀티샘플일 때 표본 하나로 푼 색.
	screen_resolve: Option<TargetAttachment>,
	/// 푼 색이 지금의 화면과 같은지.
	pub(crate) is_screen_resolved: bool,
	/// 이 프레임에 화면을 쓴 적이 있는지. (앞 프레임의 화면은 남지 않아, 처음 여는 패스가 비운다)
	pub(crate) is_screen_used: bool,
	/// 낸 프레임마다의 마지막 차례.
	frame_serial_list: VecDeque<u64>,
	/// 창에 내는 것. (창 없이 지었으면 None)
	window: Option<WindowOutput>,
	pub(crate) pass: PassState,
	/// 위의 자원을 모두 놓은 뒤에 무덤을 비운다. (칸은 적은 차례대로 놓인다)
	_graveyard_closer: GraveyardCloser,
	/// 자원의 메모리.
	memory: Rc<MemoryArena>,
	pub(crate) gpu: Arc<Gpu>,
}

impl DeviceState {
	//==============================================================================
	/// 판의 기억. (None 이면 화면, 지웠거나 화면이 없으면 None)
	//==============================================================================
	pub(crate) fn find_target(&self, target: Option<RenderTargetHandle>) -> Option<TargetRecord> {
		match target {
			Some(target) => {
				self.target_table.get(target.read_index()).cloned()
			}
			None => {
				self.screen.clone()
			}
		}
	}

	//==============================================================================
	/// 모은 명령 내기. (열린 패스는 다음 그리기에서 이어 건다)
	///
	/// # 돌려줌
	/// 낸 차례.
	//==============================================================================
	pub(crate) fn submit_commands(&mut self) -> u64 {
		self.staged_byte_count = 0;
		self.commands.submit()
	}

	//==============================================================================
	/// 맡긴 프로그램 끝내기. (끝날 때까지 기다린다, 짓지 못했으면 지우고 까닭을 준다)
	//==============================================================================
	pub(crate) fn finish_program_build(&mut self, program: ProgramHandle) -> Result<(), String> {
		let index = program.read_index();
		let Some(record) = self.program_table.get_mut(index) else {
			return Err(String::from("GraphicsDevice::finish_program: 짓지 못했거나 지운 프로그램입니다."));
		};
		if record.find_ready().is_some() {
			return Ok(());
		}
		if let Err(error) = record.finish() {
			self.program_table.remove(index);
			return Err(error);
		}
		let binding_list: Vec<SamplerBinding> = record.find_ready().map(|program| program.sampler_list.clone()).unwrap_or_default();
		let pipeline_list = std::mem::take(&mut record.waiting_pipeline_list);
		for binding in &binding_list {
			self.prepare_empty_texture(binding)?;
		}
		for descriptor in &pipeline_list {
			self.prepare_program_pipeline(descriptor);
		}
		Ok(())
	}

	//==============================================================================
	/// 파이프라인 짓기를 일꾼에게 맡기기. (프로그램이 맡긴 채면 다 지은 뒤로 미룬다)
	//==============================================================================
	fn prepare_program_pipeline(&mut self, descriptor: &PipelineDescriptor) {
		let empty_layout = VertexLayout::default();
		let layout = self.vertex_layouts.get(descriptor.vertex_layout).unwrap_or(&empty_layout);
		let Some(record) = self.program_table.get_mut(descriptor.program.read_index()) else {
			return;
		};
		if record.find_ready().is_none() {
			record.waiting_pipeline_list.push(*descriptor);
			return;
		}
		if let Some(program) = record.find_ready() {
			self.pipelines.prepare(descriptor, &record.label, program, layout);
		}
	}

	//==============================================================================
	/// 묶은 것이 없는 샘플러에 걸 텍스처 짓기. (한 텍셀, 0 과 알파 1)
	//==============================================================================
	fn prepare_empty_texture(&mut self, binding: &SamplerBinding) -> Result<(), String> {
		let key = binding.read_empty_texture_key();
		if self.empty_textures.texture_table.contains_key(&key) {
			return Ok(());
		}
		let shape = match binding.shape {
			TextureShape::Array(_) => TextureShape::Array(1),
			TextureShape::Volume(_) => TextureShape::Volume(1),
			_ => binding.shape,
		};
		let (format, bytes) = match (binding.is_compare, binding.component) {
			(true, _) => (TextureFormat::Depth16, &[0u8, 0][..]),
			(false, ShaderComponent::Int | ShaderComponent::Uint) => (TextureFormat::Rgba16Uint, &[0, 0, 0, 0, 0, 0, 1, 0][..]),
			(false, _) => (TextureFormat::Rgba8Unorm, &[0, 0, 0, 255][..]),
		};
		let resource = self.builder.create_resource("vanilla-engine 빈 텍스처", &ResourcePlan { format, shape, size: [1, 1], level_count: 1, sample_count: 1, is_target: false, own_format: (binding.component == ShaderComponent::Int).then_some(vk::Format::R16G16B16A16_SINT) })?;
		self.fill_texel(&resource, format, bytes)?;
		let selection = resource.select_all();
		let view = self.builder.create_sampled_view(&resource, format, shape, selection)?;
		let sampler = self.builder.find_sampler(&SamplerDescriptor { compare: binding.is_compare.then_some(CompareFunction::LessEqual), ..SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge) })?;
		self.empty_textures.texture_table.insert(key, EmptyTexture { resource, view, sampler });
		Ok(())
	}

	//==============================================================================
	/// 화면으로 그리는 판 짓기. (크기가 같으면 그대로)
	//==============================================================================
	fn prepare_screen(&mut self, screen_size: [u32; 2]) -> Result<(), String> {
		if screen_size.contains(&0) {
			(self.screen, self.screen_resolve) = (None, None);
			return Ok(());
		}
		if self.screen.as_ref().is_some_and(|screen| screen.size == screen_size) {
			return Ok(());
		}
		// 앞 크기의 것을 먼저 놓는다. (크기를 바꾸는 동안 두 벌을 쥐지 않게)
		(self.screen, self.screen_resolve) = (None, None);
		let mut create = |label: &str, format: TextureFormat, sample_count: u32| {
			let resource = self.builder.create_resource(label, &ResourcePlan { format, shape: TextureShape::Flat, size: screen_size, level_count: 1, sample_count, is_target: true, own_format: None })?;
			self.builder.create_attachment(&resource, format, screen_size, sample_count, 0, 0, None, true)
		};
		let sample_count = self.screen_sample_count;
		let color = create("vanilla-engine 화면", SCREEN_COLOR_FORMAT, sample_count)?;
		let depth_stencil = create("vanilla-engine 화면의 깊이", SCREEN_DEPTH_FORMAT, sample_count)?;
		if sample_count > 1 {
			self.screen_resolve = Some(create("vanilla-engine 푼 화면", SCREEN_COLOR_FORMAT, 1)?);
			self.is_screen_resolved = false;
		}
		self.screen = Some(TargetRecord::new(vec![Some(color)], Some(depth_stencil)));
		Ok(())
	}

	//==============================================================================
	/// 화면의 색. (표본 하나, 멀티샘플이면 푼 것이고 앞서 푼 뒤에 그린 것이 있으면 지금 푼다)
	//==============================================================================
	pub(crate) fn find_screen_color(&mut self) -> Option<TargetAttachment> {
		let color = self.screen.as_ref()?.color_list.first().cloned().flatten()?;
		let Some(resolved_color) = self.screen_resolve.clone() else {
			return Some(color);
		};
		if !self.is_screen_resolved {
			self.is_screen_resolved = true;
			self.resolve_color(&color, &resolved_color);
		}
		Some(resolved_color)
	}

	//==============================================================================
	/// 창의 버퍼를 화면의 크기에 맞추기. (프레임 머리에서, GPU 가 버퍼를 다 쓸 때까지 기다린다)
	/// - 짓지 못해도 프레임은 그린다. 잠시 뒤에 다시 지을 때까지 넘기지 않을 뿐이다.
	//==============================================================================
	fn follow_window(&mut self, screen_size: [u32; 2]) {
		let Some(mut window) = self.window.take_if(|window| window.needs_rebuild(screen_size)) else {
			return;
		};
		// 놓은 버퍼의 보기는 무덤에 들어가 있어, 기다린 뒤에 놓고 한 번 더 거둔다.
		self.staged_byte_count = 0;
		self.commands.drain();
		window.release_buffers();
		self.commands.collect();
		let result = window.rebuild(&mut self.builder, screen_size);
		self.commands.check_result("스왑체인의 크기 바꾸기", result);
		self.window = Some(window);
	}

	//==============================================================================
	/// 다 그린 화면을 창의 버퍼에 옮기는 명령 적기.
	///
	/// # 돌려줌
	/// 옮겼으면 그 명령에 붙일 신호. (명령을 낸 뒤에 넘긴다) 창 없이 지었거나 넘길 수 없는 창이면 None.
	//==============================================================================
	fn draw_to_window(&mut self) -> Result<Option<[vk::Semaphore; 2]>, String> {
		let Some(screen_size) = self.screen.as_ref().map(|screen| screen.size) else {
			return Ok(None);
		};
		if self.commands.is_device_lost() {
			return Ok(None);
		}
		let [_, completed_serial] = self.commands.read_serials();
		let result = self.window.as_mut().map_or(Ok(None), |window| window.find_next_buffer(screen_size, completed_serial));
		let Some((window_buffer, is_kept)) = self.commands.check_result("창의 버퍼 받기", result).flatten() else {
			return Ok(None);
		};
		let Some(screen_color) = self.find_screen_color() else {
			return Ok(None);
		};
		let presented_copy = self.draw_window_buffer(&screen_color, &window_buffer, is_kept)?;
		Ok(self.window.as_mut().and_then(|window| {
			window.presented_copy = presented_copy;
			window.read_semaphores()
		}))
	}

	//==============================================================================
	/// 옮겨 둔 버퍼를 창에 넘기기.
	///
	/// # 인자
	/// - `serial`: 그 버퍼에 그린 명령의 차례.
	//==============================================================================
	fn present_window(&mut self, serial: u64) -> bool {
		// 명령을 내지 못했으면 다 그렸다는 신호가 오지 않는다.
		if self.commands.is_device_lost() {
			return false;
		}
		let Some(window) = &mut self.window else {
			return false;
		};
		let result = window.present(serial);
		self.commands.check_result("화면 넘기기", result).unwrap_or(false)
	}

	//==============================================================================
	/// 붙일 것을 자원과 보기로 풀기.
	//==============================================================================
	fn resolve_attachment(&mut self, label: &str, attachment: &RenderTargetAttachment) -> Result<TargetAttachment, String> {
		match attachment {
			RenderTargetAttachment::Texture(view) => {
				let record = self.texture_table.get(view.texture.read_index()).ok_or_else(|| format!("GraphicsDevice::create_render_target: '{}' 에 붙일 텍스처를 모릅니다.", label))?;
				if view.level >= record.level_count || view.layer >= read_layer_count(record.shape, view.level) {
					return Err(format!("GraphicsDevice::create_render_target: '{}' 에 붙일 텍스처 '{}' 에 단계 {} 의 {} 번 장이 없습니다.", label, record.label, view.level, view.layer));
				}
				self.create_texture_attachment(view.texture, view.level, view.layer)?.ok_or_else(|| format!("GraphicsDevice::create_render_target: '{}' 에 붙일 텍스처를 모릅니다.", label))
			}
			RenderTargetAttachment::Surface(surface) => {
				let record = self.surface_table.get(surface.read_index()).ok_or_else(|| format!("GraphicsDevice::create_render_target: '{}' 에 붙일 표면을 모릅니다.", label))?;
				Ok(record.attachment.clone())
			}
		}
	}
}

//==============================================================================
/// Vulkan 그래픽 장치.
/// - 게임은 `install` 로 끼운다. `new_for_window` 가 엔진의 창에 붙이고, `new` 는 창 없이 짓는다. 창 없이 지으면 화면(target 이 None)에 그린 것은 안의 텍스처에만 남고 read_target 으로 읽는다.
///
/// # 예제
/// ```rust,no_run
/// use vanilla::graphicsdevice::GraphicsDevice;
/// use vanilla_vulkan::VulkanDevice;
///
/// let device = VulkanDevice::new(Vec::new()).expect("Vulkan");
/// println!("{} {}", device.get_name(), device.get_adapter_name());
/// ```
//==============================================================================
pub struct VulkanDevice {
	limits: DeviceLimits,
	/// 물은 형식의 기억.
	support_table: RefCell<HashMap<TextureFormat, FormatSupport>>,
	state: RefCell<DeviceState>,
	gpu: Arc<Gpu>,
}

//==============================================================================
/// 화면의 꼴. (멀티샘플이면 표본 여럿인 판에 그리고, 창에 낼 때 표본 하나로 푼다)
//==============================================================================
fn read_screen_signature(sample_count: u32) -> TargetSignature {
	let mut signature = TargetSignature { depth_stencil: Some(SCREEN_DEPTH_FORMAT), sample_count: sample_count as u8, ..TargetSignature::EMPTY };
	signature.colors[0] = Some(SCREEN_COLOR_FORMAT);
	signature
}

//==============================================================================
/// 색과 깊이가 모두 받는 가장 큰 표본 수. (바라는 수를 넘지 않는 것)
//==============================================================================
fn read_sample_count(gpu: &Gpu, sample_count: u32) -> u32 {
	let supports = |sample_count: u32| [SCREEN_COLOR_FORMAT, SCREEN_DEPTH_FORMAT].into_iter().all(|format| gpu.formats.find(format).is_some_and(|vk_format| supports_sample_count(&gpu.instance, gpu.physical_device, vk_format, format.is_depth(), sample_count)));
	[8, 4, 2].into_iter().find(|supported_count| *supported_count <= sample_count && supports(*supported_count)).unwrap_or(1)
}

//==============================================================================
/// 한도 읽기. (GPU 의 값에서, 엔진이 묻는 수는 다른 장치와 같게 자른다)
//==============================================================================
fn read_limits(gpu: &Gpu, has_timer: bool) -> DeviceLimits {
	let limits = &gpu.limits;
	let read_samplers = |sampler_count: u32| sampler_count.min(16);
	let stage_sampler_count = limits.max_per_stage_descriptor_samplers.min(limits.max_per_stage_descriptor_sampled_images);
	DeviceLimits {
		maximum_texture_size: limits.max_image_dimension2_d,
		maximum_cube_size: limits.max_image_dimension_cube,
		maximum_array_layers: limits.max_image_array_layers,
		maximum_volume_size: limits.max_image_dimension3_d,
		maximum_viewport_size: limits.max_viewport_dimensions,
		maximum_fragment_samplers: read_samplers(stage_sampler_count),
		maximum_vertex_samplers: read_samplers(stage_sampler_count),
		maximum_texture_units: 32,
		maximum_color_attachments: limits.max_color_attachments.min(MAXIMUM_COLOR_ATTACHMENT_COUNT as u32),
		// 고정 정점 속성의 칸을 남기고, 엔진이 묻는 GL 의 값과 같게 둔다.
		maximum_vertex_attributes: 16,
		maximum_uniform_block_bytes: limits.max_uniform_buffer_range.min(ZERO_BYTE_COUNT as u32),
		uniform_offset_alignment: limits.min_uniform_buffer_offset_alignment.max(4) as u32,
		maximum_sample_count: read_sample_count(gpu, 8),
		maximum_anisotropy: gpu.features.maximum_anisotropy,
		has_timer,
		has_parallel_program_build: true,
	}
}

impl VulkanDevice {
	//==============================================================================
	/// 성능이 가장 높은 GPU 로 생성.
	/// - Vulkan 의 로더는 실행할 때 찾는다. 환경 변수 VANILLA_VULKAN_LIBRARY 로 정할 수 있다.
	/// - 꾸러미에 없는 셰이더는 환경 변수 VANILLA_SHADER_BAKER 가 가리키는 도구로 그 자리에서 굽는다. (개발할 때, shaderpack/library.rs)
	///
	/// # 인자
	/// - `shader_pack_list`: 구운 셰이더 꾸러미. (SPIR-V 를 담은 것, 뒤의 것을 먼저 본다)
	///
	/// # 돌려줌
	/// 장치. Vulkan 1.1 을 받는 GPU 나 로더가 없으면 까닭.
	//==============================================================================
	pub fn new(shader_pack_list: Vec<ShaderPack>) -> Result<VulkanDevice, String> {
		let mut library = ShaderPackLibrary::new(ShaderTarget::Spirv);
		for shader_pack in shader_pack_list {
			library.add_pack(shader_pack);
		}
		VulkanDevice::new_with_library(library)
	}

	//==============================================================================
	/// 셰이더를 찾을 곳을 정해 생성. (꾸러미에 든 것은 모두 뒤에서 미리 짓기 시작한다, ShaderPackLibrary::set_build_ahead 로 끈다)
	///
	/// # 인자
	/// - `library`: 셰이더를 찾을 곳. (표적은 SPIR-V)
	///
	/// # 돌려줌
	/// 장치. Vulkan 1.1 을 받는 GPU 나 로더가 없으면 까닭.
	//==============================================================================
	pub fn new_with_library(library: ShaderPackLibrary) -> Result<VulkanDevice, String> {
		let (device, _) = VulkanDevice::create(library, 1, None)?;
		device.state.borrow().shader_builder.build_ahead();
		Ok(device)
	}

	//==============================================================================
	/// 장치 짓기. (미리 짓기는 부르는 쪽이 시작한다)
	///
	/// # 인자
	/// - `library`: 셰이더를 찾을 곳.
	/// - `sample_count`: 바라는 화면의 표본 수. (넘지 않는 가장 큰 받는 수로 짓는다)
	/// - `window_target`: 붙일 창. (창 없이 지으면 None)
	///
	/// # 돌려줌
	/// 장치와, 창을 주었으면 그 표면. 짓지 못하면 까닭.
	//==============================================================================
	fn create(library: ShaderPackLibrary, sample_count: u32, window_target: Option<WindowTarget>) -> Result<(VulkanDevice, Option<WindowSurface>), String> {
		let (gpu, surface) = Gpu::open(window_target)?;
		let screen_sample_count = read_sample_count(&gpu, sample_count);
		let shader_builder = ShaderBuilder::new(VulkanShaders::new(gpu.clone()), library, read_screen_signature(screen_sample_count));
		let memory = Rc::new(MemoryArena::new(gpu.clone()));
		let graveyard = Rc::new(Graveyard::new(gpu.clone()));
		let monitor = Rc::new(MonitorCounts::default());
		let buffer_source = BufferSource::new(gpu.clone(), memory.clone(), graveyard.clone());
		let zero_slice = BufferSlice::new_whole(BufferChunk::new(&buffer_source, "vanilla-engine 빈 버퍼", ZERO_BYTE_COUNT, MemoryKind::Upload)?);
		zero_slice.write(0, &vec![0; ZERO_BYTE_COUNT]);
		let state = DeviceState {
			commands: CommandStream::new(gpu.clone(), graveyard.clone(), monitor.clone())?,
			pipelines: PipelineCache::new(shader_builder.clone(), gpu.features.has_scaled_attributes),
			quads: QuadRenderer::new(gpu.clone(), shader_builder.get_backend())?,
			quad_rendering: None,
			framebuffers: FramebufferTable::new(gpu.clone(), graveyard.clone()),
			shader_builder,
			stall_count: 0,
			buffers: BufferMemory::new(buffer_source),
			staged_byte_count: 0,
			builder: TextureBuilder::new(gpu.clone(), memory.clone(), graveyard.clone()),
			descriptor_tables: DescriptorTables::new(gpu.clone(), monitor),
			empty_textures: EmptyTextures::default(),
			zero_slice,
			texture_table: SlotTable::new(),
			sampler_table: SlotTable::new(),
			buffer_table: SlotTable::new(),
			vertex_input_table: SlotTable::new(),
			vertex_layouts: VertexLayoutTable::default(),
			surface_table: SlotTable::new(),
			target_table: SlotTable::new(),
			program_table: SlotTable::new(),
			timer_table: SlotTable::new(),
			screen: None,
			screen_sample_count,
			screen_resolve: None,
			is_screen_resolved: false,
			is_screen_used: false,
			frame_serial_list: VecDeque::new(),
			window: None,
			pass: PassState::new(),
			_graveyard_closer: GraveyardCloser(graveyard),
			memory,
			gpu: gpu.clone(),
		};
		Ok((VulkanDevice { limits: read_limits(&gpu, state.commands.has_timer()), gpu, support_table: RefCell::default(), state: RefCell::new(state) }, surface))
	}

	//==============================================================================
	/// 창에 내는 장치 생성. (install_graphics_device 에 준 함수가 받은 것으로)
	/// - 셰이더는 `ShaderPackLibrary::find_installed` 가 찾는 꾸러미의 것이다. (환경 변수 VANILLA_SHADER_PACK, 실행 파일 옆과 지금 폴더의 shaders.shaderpack)
	///
	/// # 인자
	/// - `request`: 엔진이 준 창과 바라는 것.
	///
	/// # 돌려줌
	/// 장치. 이 운영체제의 창이 아니거나, 꾸러미도 굽는 도구도 없거나, 이 창에 넘길 수 있는 Vulkan 1.1 의 GPU 가 없으면 까닭. (엔진이 OpenGL 로 그린다)
	///
	/// # 예제
	/// 게임의 시작 파일에서 (한 줄로 하는 것은 `vanilla_vulkan::install`)
	/// ```rust,no_run
	/// use vanilla_vulkan::VulkanDevice;
	///
	/// vanilla::install_graphics_device(|request| Ok(Box::new(VulkanDevice::new_for_window(request)?)));
	/// ```
	//==============================================================================
	#[cfg(not(vanilla_external_platform))]
	pub fn new_for_window(request: &vanilla::GraphicsDeviceRequest) -> Result<VulkanDevice, String> {
		VulkanDevice::new_for_window_with_library(request, ShaderPackLibrary::find_installed(ShaderTarget::Spirv)?)
	}

	//==============================================================================
	/// 셰이더를 찾을 곳을 정해 창에 내는 장치 생성. (꾸러미를 게임의 파일 꼴에 넣어 두었을 때)
	///
	/// # 인자
	/// - `request`: 엔진이 준 창과 바라는 것.
	/// - `library`: 셰이더를 찾을 곳. (표적은 SPIR-V)
	///
	/// # 돌려줌
	/// 장치. 이 운영체제의 창이 아니거나 이 창에 넘길 수 있는 Vulkan 1.1 의 GPU 가 없으면 까닭.
	//==============================================================================
	#[cfg(not(vanilla_external_platform))]
	pub fn new_for_window_with_library(request: &vanilla::GraphicsDeviceRequest, library: ShaderPackLibrary) -> Result<VulkanDevice, String> {
		let (mut device, surface) = VulkanDevice::create(library, request.sample_count, Some(WindowTarget::new(request)?))?;
		device.attach_window(surface, request.screen_size, request.use_vertical_sync)?;
		Ok(device)
	}

	//==============================================================================
	/// 창에 스왑체인을 붙이고 미리 짓기 시작하기.
	//==============================================================================
	#[cfg_attr(vanilla_external_platform, allow(dead_code))]
	fn attach_window(&mut self, surface: Option<WindowSurface>, screen_size: [u32; 2], use_vertical_sync: bool) -> Result<(), String> {
		let state = self.state.get_mut();
		if let Some(surface) = surface {
			let window = WindowOutput::new(self.gpu.clone(), surface, &mut state.builder, screen_size, use_vertical_sync)?;
			// 프레임마다 쓰는 네모(화면을 창의 버퍼로)가 먼저이고 꾸러미에 든 것이 뒤다.
			let mut window_target = TargetSignature::EMPTY;
			window_target.colors[0] = Some(WINDOW_FORMAT);
			state.quads.prepare(&Quad { window_format: Some(window.get_format()), ..Quad::new(QuadKind::Float, window_target, [1, 1]) }, state.shader_builder.get_workers());
			state.window = Some(window);
		}
		state.shader_builder.build_ahead();
		Ok(())
	}

	//==============================================================================
	/// 넘긴 화면의 사본을 남기기. (시험용, 숨긴 창에도 넘긴다, 다음에 여는 프레임부터)
	//==============================================================================
	#[doc(hidden)]
	pub fn keep_presented_screen(&self) {
		if let Some(window) = &mut self.state.borrow_mut().window {
			window.keep_presented();
		}
	}

	//==============================================================================
	/// 마지막에 창에 넘긴 버퍼의 바이트. (시험용, 첫 행이 위, RGBA 의 차례, keep_presented_screen 뒤에 넘긴 것만)
	///
	/// # 돌려줌
	/// 가로와 세로와 바이트. 넘긴 것이 없거나 버퍼를 읽지 못하는 창이면 None.
	//==============================================================================
	#[doc(hidden)]
	pub fn read_presented_screen(&self) -> Option<([u32; 2], Vec<u8>)> {
		let state = &mut *self.state.borrow_mut();
		let window = state.window.as_ref()?;
		let (presented_copy, is_blue_first) = (window.presented_copy.clone()?, window.get_format() == vk::Format::B8G8R8A8_UNORM);
		let size = presented_copy.size;
		let mut bytes = vec![0; size[0] as usize * size[1] as usize * 4];
		state.read_attachment_bytes(&presented_copy, [0, 0, size[0] as i32, size[1] as i32], TextureFormat::Rgba8Unorm, &mut bytes).unwrap_or_else(|error| panic!("{}", error));
		if is_blue_first {
			bytes.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
		}
		Some((size, bytes))
	}

	//==============================================================================
	/// 창의 스왑체인의 값. (시험용, 버퍼의 크기와 지금까지 넘긴 수, 창 없이 지었거나 접은 창이면 None)
	//==============================================================================
	#[doc(hidden)]
	pub fn read_window_values(&self) -> Option<([u32; 2], u32)> {
		self.state.borrow().window.as_ref().and_then(WindowOutput::read_values)
	}

	//==============================================================================
	/// GPU 의 이름.
	///
	/// # 돌려줌
	/// 이름.
	//==============================================================================
	pub fn get_adapter_name(&self) -> &str {
		&self.gpu.name
	}

	//==============================================================================
	/// 살아 있는 자원의 수. (재기와 시험용)
	///
	/// # 돌려줌
	/// 텍스처, 샘플러, 버퍼, 정점 묶음, 표면, 판, 프로그램의 차례.
	//==============================================================================
	pub fn read_resource_counts(&self) -> [usize; 7] {
		let state = self.state.borrow();
		[state.texture_table.count(), state.sampler_table.count(), state.buffer_table.count(), state.vertex_input_table.count(), state.surface_table.count(), state.target_table.count(), state.program_table.count()]
	}

	//==============================================================================
	/// 큰 덩어리의 수. (재기와 시험용, 자원을 짓고 지워도 늘지 않아야 한다)
	///
	/// # 돌려줌
	/// 메모리의 덩어리, 버퍼, GPU 가 다 쓰기를 기다리는 것의 차례.
	//==============================================================================
	pub fn read_memory_counts(&self) -> [usize; 3] {
		let state = self.state.borrow();
		[state.memory.count_blocks(), state.buffers.count_chunks(), state.commands.graveyard.count()]
	}

	//==============================================================================
	/// 맡긴 셰이더와 파이프라인을 모두 짓기를 기다리기. (시험과 재기용, 부른 스레드도 함께 짓는다)
	//==============================================================================
	#[doc(hidden)]
	pub fn wait_for_builds(&self) {
		let shader_builder = self.state.borrow().shader_builder.clone();
		shader_builder.wait_for_builds();
	}

	//==============================================================================
	/// 다 지은 파이프라인의 수. (시험과 재기용)
	//==============================================================================
	#[doc(hidden)]
	pub fn read_pipeline_count(&self) -> usize {
		self.state.borrow().shader_builder.read_pipeline_count()
	}

	//==============================================================================
	/// 고를 때 아직 지어지지 않아 그리는 스레드가 짓거나 기다린 파이프라인의 수. (시험과 재기용)
	//==============================================================================
	#[doc(hidden)]
	pub fn read_stall_count(&self) -> usize {
		self.state.borrow().stall_count
	}

	//==============================================================================
	/// 부름과 오류의 수를 읽는 손잡이. (엔진에 끼우기 앞에 받아 둔다)
	///
	/// # 돌려줌
	/// 손잡이.
	//==============================================================================
	pub fn get_monitor(&self) -> VulkanMonitor {
		VulkanMonitor { counts: self.state.borrow().commands.monitor.clone(), gpu: self.gpu.clone() }
	}
}

impl Drop for VulkanDevice {
	//==============================================================================
	/// 버리기. (낸 명령이 끝나기를 기다린다, 잃은 장치면 끝나지 않을 것을 오래 기다리지 않는다)
	//==============================================================================
	fn drop(&mut self) {
		let state = self.state.get_mut();
		// 남은 짓기는 버리고 하던 것만 끝낸다.
		state.shader_builder.get_workers().stop();
		let serial = state.submit_commands();
		state.commands.wait_for(serial);
		// 넘긴 것까지 끝나고 버퍼를 쥔 것이 없어야 스왑체인이 창에서 떨어진다. 그래야 다음 장치가 같은 창에 붙는다.
		if let Some(mut window) = state.window.take() {
			state.commands.drain();
			window.release_buffers();
			state.commands.collect();
		}
	}
}

impl GraphicsDevice for VulkanDevice {
	//==============================================================================
	/// 장치의 이름.
	//==============================================================================
	fn get_name(&self) -> &str {
		"vulkan"
	}

	//==============================================================================
	/// 한도와 기능.
	//==============================================================================
	fn get_limits(&self) -> &DeviceLimits {
		&self.limits
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일.
	//==============================================================================
	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		self.support_table.borrow_mut().entry(format).or_insert_with(|| read_support(&self.gpu.instance, self.gpu.physical_device, &self.gpu.formats, format)).clone()
	}

	//==============================================================================
	/// 텍스처 짓기. (처음 바이트는 고리 버퍼를 거쳐 올린다, 판에 붙이는 텍스처는 먼저 비운다)
	//==============================================================================
	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let record = TextureRecord::new(&mut state.builder, descriptor, &self.limits)?;
		let level_count = record.level_count;
		if descriptor.needs_clear() {
			state.commands.clear_fresh_target(&record.resource, if record.is_target { ImageState::Target } else { ImageState::Sampled });
		}
		let texture = TextureHandle::from_index(state.texture_table.insert(record));
		let Some(initial_data) = descriptor.initial_data else {
			return Ok(texture);
		};
		let image_count = if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
		for (image_index, image_bytes) in initial_data.image_list.iter().enumerate() {
			let level = image_index as u32 / image_count;
			if level >= level_count {
				break;
			}
			let size = read_level_size(descriptor.size, level);
			let row_byte_count = initial_data.format.compute_row_byte_count(size[0]);
			let layer_byte_count = row_byte_count * initial_data.format.compute_row_count(size[1]);
			if image_count == 6 {
				state.upload_texture(texture, &TextureRegion { level, layer: image_index as u32 % 6, origin: [0, 0], size }, initial_data.format, image_bytes, row_byte_count);
				continue;
			}
			for (layer, layer_bytes) in image_bytes.chunks_exact(layer_byte_count.max(1)).take(read_layer_count(descriptor.shape, level) as usize).enumerate() {
				state.upload_texture(texture, &TextureRegion { level, layer: layer as u32, origin: [0, 0], size }, initial_data.format, layer_bytes, row_byte_count);
			}
		}
		Ok(texture)
	}

	//==============================================================================
	/// 텍스처의 한 네모에 바이트 쓰기.
	//==============================================================================
	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		self.state.borrow_mut().upload_texture(texture, region, format, bytes, row_byte_count);
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러 바꾸기.
	//==============================================================================
	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) {
		let state = &mut *self.state.borrow_mut();
		if let Some(record) = state.texture_table.get_mut(texture.read_index()) {
			record.set_sampler(&mut state.builder, sampler).unwrap_or_else(|error| panic!("{}", error));
			state.pass.changed_mask |= CHANGED_TEXTURE;
		}
	}

	//==============================================================================
	/// 0 단계로 나머지 밉 단계 짓기.
	//==============================================================================
	fn generate_mipmap(&self, texture: TextureHandle) {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::generate_mipmap: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		state.build_mipmap(texture).unwrap_or_else(|error| panic!("{}", error));
	}

	//==============================================================================
	/// 텍스처 지우기. (메모리는 이 텍스처를 쓴 명령이 끝난 뒤 놓인다)
	//==============================================================================
	fn delete_texture(&self, texture: TextureHandle) {
		let state = &mut *self.state.borrow_mut();
		state.texture_table.remove(texture.read_index());
		state.pass.changed_mask |= CHANGED_TEXTURE;
	}

	//==============================================================================
	/// 유닛에 따로 묶을 샘플러 짓기.
	//==============================================================================
	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let sampler_state = state.builder.find_sampler(sampler)?;
		Ok(SamplerHandle::from_index(state.sampler_table.insert(sampler_state)))
	}

	//==============================================================================
	/// 샘플러 지우기.
	//==============================================================================
	fn delete_sampler(&self, sampler: SamplerHandle) {
		let state = &mut *self.state.borrow_mut();
		state.sampler_table.remove(sampler.read_index());
		state.pass.changed_mask |= CHANGED_TEXTURE;
	}

	//==============================================================================
	/// 버퍼 짓기.
	//==============================================================================
	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let record = BufferRecord::new(&mut state.buffers, &mut state.commands, descriptor)?;
		Ok(BufferHandle::from_index(state.buffer_table.insert(record)))
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기.
	//==============================================================================
	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		assert!(!is_rest_discarded || byte_offset == 0, "GraphicsDevice::write_buffer: 나머지를 버리는 쓰기는 버퍼의 처음부터 합니다. (받은 자리 {} 바이트)", byte_offset);
		let state = &mut *self.state.borrow_mut();
		if let Some(record) = state.buffer_table.get_mut(buffer.read_index()) {
			let is_moved = record.write(&mut state.buffers, &mut state.commands, byte_offset, bytes, is_rest_discarded).unwrap_or_else(|error| panic!("{}", error));
			if is_moved {
				state.pass.changed_mask |= CHANGED_VERTEX_INPUT | CHANGED_BLOCK;
			}
		}
	}

	//==============================================================================
	/// 버퍼의 모든 내용 읽기. (GPU 의 메모리에 있으면 기다린다)
	//==============================================================================
	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		self.state.borrow_mut().read_buffer_bytes(buffer)
	}

	//==============================================================================
	/// 버퍼 지우기.
	//==============================================================================
	fn delete_buffer(&self, buffer: BufferHandle) {
		let state = &mut *self.state.borrow_mut();
		state.buffer_table.remove(buffer.read_index());
		state.pass.changed_mask |= CHANGED_VERTEX_INPUT | CHANGED_BLOCK;
	}

	//==============================================================================
	/// 정점 묶음 짓기.
	//==============================================================================
	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		check_vertex_input_descriptor(descriptor)?;
		let state = &mut *self.state.borrow_mut();
		Ok(VertexInputHandle::from_index(state.vertex_input_table.insert(state.vertex_layouts.create_record(descriptor))))
	}

	//==============================================================================
	/// 지은 묶음에 칸과 속성 더하기.
	//==============================================================================
	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		if let Err(error) = check_vertex_input_descriptor(descriptor) {
			panic!("{}", error);
		}
		let state = &mut *self.state.borrow_mut();
		let Some(record) = state.vertex_input_table.get_mut(vertex_input.read_index()) else {
			return;
		};
		state.vertex_layouts.extend_record(record, descriptor);
		state.pass.changed_mask |= CHANGED_VERTEX_INPUT;
	}

	//==============================================================================
	/// 묶음의 칸 하나가 읽을 버퍼와 시작 자리 바꾸기.
	//==============================================================================
	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize) {
		let state = &mut *self.state.borrow_mut();
		let Some(slot) = state.vertex_input_table.get_mut(vertex_input.read_index()).and_then(|record| record.buffer_list.get_mut(buffer_slot as usize)) else {
			panic!("GraphicsDevice::set_vertex_buffer: {:?} 은 이 장치가 지은 묶음이 아니거나 칸 {} 이 없습니다.", vertex_input, buffer_slot);
		};
		*slot = (buffer, byte_offset);
		state.pass.changed_mask |= CHANGED_VERTEX_INPUT;
	}

	//==============================================================================
	/// 묶음의 색인 버퍼 바꾸기. (그리기마다 읽으므로 바뀐 갈래를 적지 않는다)
	//==============================================================================
	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		if let Some(record) = self.state.borrow_mut().vertex_input_table.get_mut(vertex_input.read_index()) {
			record.index = index;
		}
	}

	//==============================================================================
	/// 정점 묶음의 꼴 번호.
	//==============================================================================
	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		self.state.borrow().vertex_input_table.get(vertex_input.read_index()).map_or(0, |record| record.layout_number)
	}

	//==============================================================================
	/// 정점 묶음 지우기.
	//==============================================================================
	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		self.state.borrow_mut().vertex_input_table.remove(vertex_input.read_index());
	}

	//==============================================================================
	/// 표면 짓기. (비워 둔다)
	//==============================================================================
	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let record = SurfaceRecord::new(&mut state.builder, descriptor, &self.limits)?;
		state.commands.clear_fresh_target(&record.attachment.resource, ImageState::Target);
		Ok(SurfaceHandle::from_index(state.surface_table.insert(record)))
	}

	//==============================================================================
	/// 표면의 실제 표본 수.
	//==============================================================================
	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		self.state.borrow().surface_table.get(surface.read_index()).map_or(1, |record| record.attachment.sample_count)
	}

	//==============================================================================
	/// 표면 지우기. (붙은 판이 살아 있으면 그 판이 메모리를 쥔다)
	//==============================================================================
	fn delete_surface(&self, surface: SurfaceHandle) {
		self.state.borrow_mut().surface_table.remove(surface.read_index());
	}

	//==============================================================================
	/// 렌더 판 짓기. (미리 알린 resolve_source 는 보지 않는다, 풀 것은 원본 판이 앞서 푼 것으로 안다)
	//==============================================================================
	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		if descriptor.colors.is_empty() && descriptor.depth_stencil.is_none() {
			return Err(format!("GraphicsDevice::create_render_target: '{}' 에 붙일 것이 없습니다.", descriptor.label));
		}
		if descriptor.colors.len() > MAXIMUM_COLOR_ATTACHMENT_COUNT {
			return Err(format!("GraphicsDevice::create_render_target: '{}' 의 색 판 {} 개는 'vulkan' 장치의 한도 {} 개를 넘습니다.", descriptor.label, descriptor.colors.len(), MAXIMUM_COLOR_ATTACHMENT_COUNT));
		}
		let state = &mut *self.state.borrow_mut();
		let mut resolve = |attachment: &Option<RenderTargetAttachment>, is_color: bool| {
			let Some(attachment) = attachment else {
				return Ok(None);
			};
			let attachment = state.resolve_attachment(descriptor.label, attachment)?;
			if attachment.format.is_depth() == is_color {
				return Err(format!("GraphicsDevice::create_render_target: '{}' 의 {} 자리에 {:?} 을 붙일 수 없습니다.", descriptor.label, if is_color { "색" } else { "깊이" }, attachment.format));
			}
			Ok(Some(attachment))
		};
		let color_list = descriptor.colors.iter().map(|attachment| resolve(attachment, true)).collect::<Result<Vec<Option<TargetAttachment>>, String>>()?;
		let depth_stencil = resolve(&descriptor.depth_stencil, false)?;
		Ok(RenderTargetHandle::from_index(state.target_table.insert(TargetRecord::new(color_list, depth_stencil))))
	}

	//==============================================================================
	/// 기기가 그 판에 그릴 수 있는지. (표본 수가 모두 같고 그릴 수 있게 지은 것인지)
	//==============================================================================
	fn check_render_target(&self, render_target: RenderTargetHandle) -> Result<(), String> {
		let target = self.state.borrow().find_target(Some(render_target)).ok_or_else(|| String::from("GraphicsDevice::check_render_target: 모르는 판입니다."))?;
		let mut attachment_list = target.color_list.iter().flatten().chain(&target.depth_stencil);
		let Some(first) = attachment_list.next() else {
			return Err(String::from("붙인 것이 없습니다."));
		};
		for attachment in std::iter::once(first).chain(attachment_list) {
			if attachment.sample_count != first.sample_count {
				return Err(format!("표본 수가 다릅니다. ({} 과 {})", first.sample_count, attachment.sample_count));
			}
			if attachment.view.is_none() {
				return Err(format!("{:?} 은 판에 붙이는 쓰임(is_render_target) 없이 지은 텍스처입니다.", attachment.format));
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 색 판에 붙은 텍스처의 단계와 면 바꾸기.
	//==============================================================================
	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		let state = &mut *self.state.borrow_mut();
		let attachment = view.map(|view| state.resolve_attachment("set_render_target_view", &RenderTargetAttachment::Texture(*view)).unwrap_or_else(|error| panic!("{}", error)));
		if let Some(record) = state.target_table.get_mut(render_target.read_index()) {
			if record.color_list.len() <= attachment_index {
				record.color_list.resize(attachment_index + 1, None);
			}
			record.color_list[attachment_index] = attachment;
			record.update();
		}
	}

	//==============================================================================
	/// 판의 꼴.
	//==============================================================================
	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		let state = self.state.borrow();
		match render_target {
			Some(render_target) => {
				state.target_table.get(render_target.read_index()).map_or(TargetSignature::EMPTY, |record| record.signature)
			}
			None => {
				*state.shader_builder.get_screen_target()
			}
		}
	}

	//==============================================================================
	/// 렌더 판 지우기.
	//==============================================================================
	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		self.state.borrow_mut().target_table.remove(render_target.read_index());
	}

	//==============================================================================
	/// 프로그램 짓기.
	//==============================================================================
	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let program = ProgramHandle::from_index(state.program_table.insert(state.shader_builder.open_program(descriptor)?));
		if !descriptor.is_deferred {
			state.finish_program_build(program)?;
		}
		Ok(program)
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (꾸러미에 적힌 파이프라인까지)
	//==============================================================================
	fn is_program_built(&self, program: ProgramHandle) -> bool {
		self.state.borrow().program_table.get(program.read_index()).is_none_or(ProgramRecord::is_built)
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기.
	//==============================================================================
	fn finish_program(&self, program: ProgramHandle) -> Result<(), String> {
		self.state.borrow_mut().finish_program_build(program)
	}

	//==============================================================================
	/// 유니폼 블록 하나를 묶는 번호에 잇기.
	//==============================================================================
	fn set_program_uniform_block(&self, program: ProgramHandle, block_name: &str, block_binding: u32) {
		let state = &mut *self.state.borrow_mut();
		if let Some(program) = state.program_table.get_mut(program.read_index()).and_then(|record| record.find_ready_mut()) {
			if program.set_uniform_block(block_name, block_binding) {
				state.pass.changed_mask |= CHANGED_BLOCK;
			}
		}
	}

	//==============================================================================
	/// 정점 속성의 자리 찾기.
	//==============================================================================
	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32> {
		self.state.borrow().program_table.get(program.read_index())?.find_ready()?.find_attribute(name)
	}

	//==============================================================================
	/// 셰이더가 정수로 읽는 정점 속성의 이름.
	//==============================================================================
	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String> {
		self.state.borrow().program_table.get(program.read_index()).and_then(|record| record.find_ready()).map_or_else(Vec::new, |program| program.shader.reflection.list_integer_attributes())
	}

	//==============================================================================
	/// 셰이더가 읽는 샘플러의 이름과 텍스처의 꼴.
	//==============================================================================
	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		self.state.borrow().program_table.get(program.read_index()).and_then(|record| record.find_ready()).map_or_else(Vec::new, |program| program.shader.reflection.list_samplers())
	}

	//==============================================================================
	/// 유니폼의 자리 찾기.
	//==============================================================================
	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		let location = self.state.borrow().program_table.get(program.read_index())?.find_ready()?.find_uniform(name)?;
		Some(GlUniformLocation { 0: location })
	}

	//==============================================================================
	/// 유니폼 하나 쓰기.
	//==============================================================================
	fn write_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		if let UniformValue::Float(component_count, _) | UniformValue::Int(component_count, _) | UniformValue::Uint(component_count, _) = value {
			assert!((1..=4).contains(&component_count), "GraphicsDevice::write_uniform: 유니폼의 성분 수는 1 ~ 4 입니다. (받은 것 {})", component_count);
		}
		let state = &mut *self.state.borrow_mut();
		if let Some(program) = state.program_table.get_mut(program.read_index()).and_then(|record| record.find_ready_mut()) {
			if program.write_uniform(location.0, value) {
				state.pass.changed_mask |= CHANGED_TEXTURE;
			}
		}
	}

	//==============================================================================
	/// 프로그램 지우기. (짓던 것은 뒤 스레드가 끝낸 뒤 놓인다)
	//==============================================================================
	fn delete_program(&self, program: ProgramHandle) {
		let state = &mut *self.state.borrow_mut();
		if state.program_table.remove(program.read_index()).is_some() {
			state.pipelines.forget_program(program);
		}
		state.pass.changed_mask |= CHANGED_PIPELINE;
	}

	//==============================================================================
	/// 파이프라인 미리 짓기. (맡긴 채인 프로그램이면 다 지은 뒤 짓는다)
	//==============================================================================
	fn prepare_pipeline(&self, descriptor: &PipelineDescriptor) {
		self.state.borrow_mut().prepare_program_pipeline(descriptor);
	}

	//==============================================================================
	/// 프레임 열기. (겹쳐 도는 프레임이 한도면 가장 오래된 것을 기다린다)
	//==============================================================================
	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError> {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::begin_frame: 앞 프레임의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		while state.frame_serial_list.len() >= FRAME_COUNT_IN_FLIGHT {
			let serial = state.frame_serial_list.pop_front().unwrap_or(0);
			state.commands.wait_for(serial);
		}
		state.commands.collect();
		state.is_screen_used = false;
		if state.commands.is_device_lost() {
			return Err(DeviceError::DeviceLost);
		}
		if let Err(error) = state.prepare_screen(screen_size) {
			eprintln!("{}", error);
			return Err(DeviceError::DeviceLost);
		}
		state.follow_window(screen_size);
		if state.commands.is_device_lost() { Err(DeviceError::DeviceLost) } else { Ok(()) }
	}

	//==============================================================================
	/// 프레임 닫기. (화면에 그린 것이 있으면 창의 버퍼에 옮기고, 모은 명령을 내고, 창에 넘기고, 오래 쉰 것을 놓고, 다음 프레임을 시작할 때까지 화면의 주사를 기다린다)
	//==============================================================================
	fn end_frame(&self) -> Result<(), DeviceError> {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::end_frame: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		let window_semaphores = if state.is_screen_used {
			state.draw_to_window().unwrap_or_else(|error| {
				eprintln!("{}", error);
				None
			})
		}
		else {
			None
		};
		state.staged_byte_count = 0;
		let first_serial = state.commands.get_serial();
		let serial = state.commands.submit_with_semaphores(window_semaphores);
		if state.commands.get_serial() == first_serial {
			state.commands.finish_empty_frame();
		}
		state.frame_serial_list.push_back(serial);
		let is_presented = window_semaphores.is_some() && state.present_window(serial);
		let serials = state.commands.read_serials();
		// 쉬는 프로그램이 앞 프레임에 올린 자리를 쥐고 있으면 그 덩어리를 다시 쓰지 못한다.
		for program in state.program_table.iter_mut().filter_map(ProgramRecord::find_ready_mut) {
			program.release_uploads(serials[0]);
		}
		state.buffers.trim(serials);
		state.descriptor_tables.trim(serials);
		state.framebuffers.sweep();
		state.memory.trim();
		if let Some(window) = state.window.as_mut().filter(|_| !state.commands.is_device_lost()) {
			let result = window.wait_for_next_frame(is_presented);
			state.commands.check_result("다음 버퍼 기다리기", result);
		}
		if state.commands.is_device_lost() { Err(DeviceError::DeviceLost) } else { Ok(()) }
	}

	//==============================================================================
	/// 장치를 일부러 잃게 하기. (Vulkan 에는 정말로 잃게 하는 물음이 없어 잃은 척한다)
	//==============================================================================
	fn lose_device(&self) -> bool {
		self.state.borrow_mut().commands.note_lost();
		true
	}

	//==============================================================================
	/// 맡긴 명령을 GPU 로 보내기.
	//==============================================================================
	fn flush(&self) {
		self.state.borrow_mut().submit_commands();
	}

	//==============================================================================
	/// 패스 열기.
	//==============================================================================
	fn begin_pass(&self, descriptor: &PassDescriptor) {
		self.state.borrow_mut().open_pass(descriptor);
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	fn end_pass(&self) {
		self.state.borrow_mut().close_pass();
	}

	//==============================================================================
	/// 파이프라인 고르기.
	//==============================================================================
	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.state.borrow_mut().select_pipeline(descriptor)
	}

	//==============================================================================
	/// 정점 묶음 고르기.
	//==============================================================================
	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		self.state.borrow_mut().select_vertex_input(vertex_input);
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값.
	//==============================================================================
	fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		self.state.borrow_mut().select_constant_attribute(location, value);
	}

	//==============================================================================
	/// 유닛의 텍스처와 샘플러 고르기.
	//==============================================================================
	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		self.state.borrow_mut().select_texture(texture_unit, texture, sampler);
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기.
	//==============================================================================
	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		self.state.borrow_mut().select_uniform_buffer(block_binding, buffer, byte_range);
	}

	//==============================================================================
	/// 뷰포트.
	//==============================================================================
	fn set_viewport(&self, rect: [i32; 4]) {
		self.state.borrow_mut().select_viewport(rect);
	}

	//==============================================================================
	/// 가위.
	//==============================================================================
	fn set_scissor(&self, rect: Option<[i32; 4]>) {
		self.state.borrow_mut().select_scissor(rect);
	}

	//==============================================================================
	/// 스텐실 기준값.
	//==============================================================================
	fn set_stencil_reference(&self, reference: u8) {
		self.state.borrow_mut().select_stencil_reference(reference);
	}

	//==============================================================================
	/// 섞기 색.
	//==============================================================================
	fn set_blend_color(&self, color: [f32; 4]) {
		self.state.borrow_mut().select_blend_color(color);
	}

	//==============================================================================
	/// 패스 가운데에 네모 비우기.
	//==============================================================================
	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.state.borrow_mut().clear_pass_rect(rect, colors, color_write, depth, stencil);
	}

	//==============================================================================
	/// 그리기.
	//==============================================================================
	fn draw(&self, draw_call: &DrawCall) {
		self.state.borrow_mut().draw_in_pass(draw_call);
	}

	//==============================================================================
	/// 판에서 판으로 옮기기.
	//==============================================================================
	fn blit(&self, descriptor: &BlitDescriptor) {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::blit: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		state.blit_targets(descriptor);
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기.
	//==============================================================================
	fn resolve_target(&self, descriptor: &ResolveDescriptor) {
		self.state.borrow_mut().resolve_targets(descriptor);
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기.
	//==============================================================================
	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::copy_target_to_texture: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		state.copy_target(source, source_origin, texture, region);
	}

	//==============================================================================
	/// 판의 네모를 기다려 읽기.
	//==============================================================================
	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::read_target: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		state.read_target_bytes(source, attachment_index, rect, format, bytes)
	}

	//==============================================================================
	/// GPU 시간 재기 시작. (명령 가운데에 시각을 찍는다, 칸이 모자라면 None)
	//==============================================================================
	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		let state = &mut *self.state.borrow_mut();
		let is_known = previous_timer.is_some_and(|timer| state.timer_table.get(timer.read_index()).is_some());
		let timer = previous_timer.filter(|timer| state.timer_table.get(timer.read_index()).is_some()).unwrap_or_else(|| TimerHandle::from_index(state.timer_table.insert(())));
		if !state.commands.has_timer() || !state.commands.begin_timer(timer.read_index().get()) {
			if !is_known {
				state.timer_table.remove(timer.read_index());
			}
			return None;
		}
		Some(timer)
	}

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	fn end_timer(&self) {
		self.state.borrow_mut().commands.end_timer();
	}

	//==============================================================================
	/// 잰 시간.
	//==============================================================================
	fn read_timer(&self, timer: TimerHandle) -> Option<u64> {
		self.state.borrow_mut().commands.read_timer(timer.read_index().get())
	}

	//==============================================================================
	/// GPU 시계가 끊겼는지. (Vulkan 의 시각은 끊기지 않는다)
	//==============================================================================
	fn take_timer_disjoint(&self) -> bool {
		false
	}

	//==============================================================================
	/// 재기 지우기.
	//==============================================================================
	fn delete_timer(&self, timer: TimerHandle) {
		let state = &mut *self.state.borrow_mut();
		state.commands.delete_timer(timer.read_index().get());
		state.timer_table.remove(timer.read_index());
	}

	//==============================================================================
	/// 맡긴 명령이 모두 끝나기를 기다리기.
	//==============================================================================
	fn wait_idle(&self) {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::wait_idle: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		let serial = state.submit_commands();
		state.commands.wait_for(serial);
	}

	//==============================================================================
	/// 프로그램이 끝난다고 알리기. (남은 짓기는 버리고 하던 것만 끝낸다)
	//==============================================================================
	fn prepare_exit(&self) {
		self.state.borrow().shader_builder.get_workers().stop();
	}
}
