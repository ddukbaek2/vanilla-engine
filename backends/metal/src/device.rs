//==============================================================================
//! Metal 장치. (자원의 표와 GraphicsDevice 의 구현)
//! - 트레이트의 함수는 &self 를 받으므로 안의 것은 RefCell 하나(DeviceState)에 담는다. 장치는 지은 스레드에서만 쓴다.
//! - 실제 일은 pass.rs(패스와 그리기), copy.rs(올리기와 옮기기), texture.rs, vertexinput.rs, program.rs, pipeline.rs 가 나눠 한다.
//==============================================================================
use crate::commands::CommandStream;
use crate::copy::create_texture_attachment;
use crate::format::{find_pixel_format, read_support};
use crate::memory::{BufferArena, BufferChunk, BufferSlice, MetalDeviceObject};
use crate::pass::{PassState, CHANGED_BLOCK, CHANGED_PIPELINE, CHANGED_TEXTURE, CHANGED_VERTEX_INPUT};
use crate::pipeline::PipelineCache;
use crate::program::{open_own_library, MetalLibrary, ProgramRecord, ProgramState, SamplerBinding, ShaderBuilder};
use crate::quads::QuadRenderer;
use crate::slottable::SlotTable;
use crate::texture::{allocate_texture, describe_plane, read_layer_count, read_level_size, read_texture_type, MetalSampler, MetalTexture, SamplerCache, SurfaceRecord, TargetAttachment, TextureRecord};
use crate::vertexinput::{check_vertex_input_descriptor, BufferRecord, VertexInputRecord, VertexLayout, VertexLayoutTable};
use crate::window::WindowOutput;
use crate::worker::{log_build, BuildPriority, BuildSlot};
use objc2::rc::autoreleasepool;
use objc2_metal::{MTLBlitCommandEncoder, MTLCreateSystemDefaultDevice, MTLDevice, MTLGPUFamily, MTLOrigin, MTLPixelFormat, MTLSize, MTLStorageMode, MTLTextureUsage};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;
use vanilla::core::graphic::GlUniformLocation;
use vanilla::graphicsdevice::shaderpack::ShaderPackLibrary;
use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderPack, ShaderTarget};
use vanilla::graphicsdevice::*;
use vanilla::graphics3d::stencilstate::CompareFunction;

// MTLCreateSystemDefaultDevice 는 CoreGraphics 가 붙어 있어야 장치를 준다. (Metal 의 설명)
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {}

/// 겹쳐 도는 프레임의 수. (CPU 가 적는 하나와 GPU 가 그리는 둘)
const FRAME_COUNT_IN_FLIGHT: usize = 3;
/// 비어 있는 유니폼 블록과 정점 버퍼에 거는 0 의 바이트. (유니폼 블록 하나의 한도)
const ZERO_BYTE_COUNT: usize = 64 * 1024;

/// 묶은 것이 없는 샘플러에 거는 것의 열쇠. (꼴의 번호, 값의 타입, 깊이 견주기)
type EmptyTextureKey = (u8, ShaderComponent, bool);

/// 묶은 것이 없는 샘플러에 거는 텍스처. (GL 처럼 검은 불투명으로 읽힌다)
#[derive(Default)]
pub(crate) struct EmptyTextures {
	texture_table: HashMap<EmptyTextureKey, (MetalTexture, MetalSampler)>,
}

impl EmptyTextures {
	//==============================================================================
	/// 샘플러의 열쇠.
	//==============================================================================
	fn read_key(binding: &SamplerBinding) -> EmptyTextureKey {
		let shape_index = match binding.shape {
			TextureShape::Flat => 0,
			TextureShape::Cube => 1,
			TextureShape::Array(_) => 2,
			TextureShape::Volume(_) => 3,
		};
		(shape_index, binding.component, binding.is_compare)
	}

	//==============================================================================
	/// 샘플러에 맞는 것. (프로그램을 다 지을 때 미리 지어 둔다)
	//==============================================================================
	#[inline]
	pub(crate) fn find(&self, binding: &SamplerBinding) -> &(MetalTexture, MetalSampler) {
		&self.texture_table[&EmptyTextures::read_key(binding)]
	}
}

/// 풀 것. (색 판의 비트, 깊이, 스텐실)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ResolveSet {
	pub(crate) color_mask: u8,
	pub(crate) is_depth: bool,
	pub(crate) is_stencil: bool,
}

/// 렌더 판 하나의 기억.
#[derive(Clone)]
pub(crate) struct TargetRecord {
	pub(crate) color_list: Vec<Option<TargetAttachment>>,
	pub(crate) depth_stencil: Option<TargetAttachment>,
	/// 앞서 이 판의 패스를 닫으면서 푼 것. (다음 패스는 이것을 풀 자리를 걸고 연다)
	pub(crate) resolve_habit: ResolveSet,
	/// 닫으면서 풀어 둘 자리. (색 판의 차례, 마지막은 깊이)
	pub(crate) resolve_scratch_list: Vec<Option<TargetAttachment>>,
	/// 깊이를 쓰는 셰이더가 온 적이 있는 깊이 없는 판. (패스를 열 때부터 버리는 깊이 판을 붙인다)
	pub(crate) has_placeholder_depth: bool,
	pub(crate) signature: TargetSignature,
	pub(crate) size: [u32; 2],
}

impl TargetRecord {
	//==============================================================================
	/// 붙은 것으로 꼴과 크기 셈하기. (크기는 붙은 것 가운데 가장 작은 것)
	//==============================================================================
	fn new(color_list: Vec<Option<TargetAttachment>>, depth_stencil: Option<TargetAttachment>) -> TargetRecord {
		let mut record = TargetRecord { color_list, depth_stencil, resolve_habit: ResolveSet::default(), resolve_scratch_list: Vec::new(), has_placeholder_depth: false, signature: TargetSignature::EMPTY, size: [0, 0] };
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

	//==============================================================================
	/// 그릴 수 있게 지은 것만 붙었고 표본 수가 모두 같은지.
	//==============================================================================
	fn is_drawable(&self) -> bool {
		self.color_list.iter().flatten().chain(&self.depth_stencil).all(|attachment| u32::from(self.signature.sample_count) == attachment.sample_count && objc2_metal::MTLTexture::usage(&*attachment.texture).contains(MTLTextureUsage::RenderTarget))
	}
}

/// 장치의 안.
pub(crate) struct DeviceState {
	pub(crate) device: MetalDeviceObject,
	pub(crate) commands: CommandStream,
	shader_builder: Arc<ShaderBuilder>,
	/// 꾸러미에 든 것을 뒤에서 모두 미리 짓는지. (ShaderPackLibrary::set_build_ahead)
	is_built_ahead: bool,
	/// 고를 때 아직 지어지지 않은 파이프라인의 수.
	pub(crate) stall_count: usize,
	/// 한 번 쓰고 버리는 자리. (유니폼, 고정 정점 속성, 올릴 바이트)
	pub(crate) transient: BufferArena,
	/// 고칠 때마다 새로 받는 버퍼의 자리.
	versioned: BufferArena,
	pub(crate) staged_byte_count: usize,
	samplers: SamplerCache,
	pub(crate) pipelines: PipelineCache,
	/// 장치가 스스로 쓰는 셰이더. (ownshaders.metal)
	own_library: Arc<BuildSlot<MetalLibrary>>,
	pub(crate) quads: QuadRenderer,
	pub(crate) empty_textures: EmptyTextures,
	pub(crate) zero_slice: BufferSlice,
	pub(crate) texture_table: SlotTable<TextureRecord>,
	pub(crate) sampler_table: SlotTable<MetalSampler>,
	pub(crate) buffer_table: SlotTable<BufferRecord>,
	pub(crate) vertex_input_table: SlotTable<VertexInputRecord>,
	pub(crate) vertex_layouts: VertexLayoutTable,
	surface_table: SlotTable<SurfaceRecord>,
	pub(crate) target_table: SlotTable<TargetRecord>,
	pub(crate) program_table: SlotTable<ProgramRecord>,
	timer_table: SlotTable<()>,
	/// 화면으로 그리는 판. (렌더 판과 달리 첫 행이 위다, 멀티샘플이면 패스를 닫을 때마다 풀어 둘 자리가 resolve_scratch_list 에 있다)
	screen: Option<TargetRecord>,
	/// 화면의 표본 수.
	screen_sample_count: u32,
	/// 이 프레임에 화면의 패스를 열었거나 화면으로 옮겼는지. (그런 프레임만 창에 넘긴다)
	pub(crate) is_screen_changed: bool,
	/// 창. (창 없이 지은 장치면 None)
	window: Option<WindowOutput>,
	/// 낸 프레임마다의 마지막 차례.
	frame_serial_list: VecDeque<u64>,
	pub(crate) pass: PassState,
	/// 버리는 깊이 판. (크기와 표본 수마다)
	placeholder_depth_list: Vec<([u32; 2], u32, MetalTexture)>,
}

impl DeviceState {
	//==============================================================================
	/// 뒤에서 미리 짓기 시작하기. (장치가 스스로 쓰는 것이 먼저이고 꾸러미에 든 것이 뒤다, 부르고 바로 돌아온다)
	//==============================================================================
	fn build_ahead(&mut self) {
		let workers = &self.shader_builder.workers;
		if let Some(window) = &self.window {
			workers.add(window.get_pipeline_slot().clone(), BuildPriority::Requested);
			// 화면을 렌더 판으로 옮길 때는 위아래를 뒤집느라 늘 네모를 그린다.
			let screen_signature = read_screen_signature(self.screen_sample_count);
			self.quads.prepare_clear(workers, &screen_signature);
			screen_signature.colors.iter().flatten().for_each(|format| self.quads.prepare_copy(workers, *format));
		}
		if self.is_built_ahead {
			self.shader_builder.build_ahead();
		}
	}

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
	/// 버리는 깊이 판. (같은 크기면 다시 쓴다)
	//==============================================================================
	pub(crate) fn find_placeholder_depth(&mut self, size: [u32; 2], sample_count: u32) -> Result<MetalTexture, String> {
		if let Some((_, _, texture)) = self.placeholder_depth_list.iter().find(|(known_size, known_sample_count, _)| *known_size == size && *known_sample_count == sample_count) {
			return Ok(texture.clone());
		}
		// 타일 메모리에만 두는 판은 애플 GPU 만 받는다.
		let storage_mode = if self.device.supportsFamily(MTLGPUFamily::Apple1) { MTLStorageMode::Memoryless } else { MTLStorageMode::Private };
		let pixel_format = find_pixel_format(TextureFormat::Depth24).unwrap_or(MTLPixelFormat::Depth32Float);
		let texture = allocate_texture(&self.device, "vanilla-engine 버리는 깊이", &describe_plane(pixel_format, size, sample_count, MTLTextureUsage::RenderTarget, storage_mode))?;
		if self.placeholder_depth_list.len() >= 8 {
			self.placeholder_depth_list.remove(0);
		}
		self.placeholder_depth_list.push((size, sample_count, texture.clone()));
		Ok(texture)
	}

	//==============================================================================
	/// 모은 명령 내기. (열린 명령 묶음은 끊는다)
	///
	/// # 돌려줌
	/// 낸 차례.
	//==============================================================================
	pub(crate) fn submit_commands(&mut self) -> u64 {
		self.suspend_pass();
		self.staged_byte_count = 0;
		autoreleasepool(|_| self.commands.submit())
	}

	//==============================================================================
	/// 맡긴 프로그램 끝내기. (끝날 때까지 기다린다, 짓지 못했으면 지우고 까닭을 준다)
	//==============================================================================
	pub(crate) fn finish_program_build(&mut self, program: ProgramHandle) -> Result<(), String> {
		let index = program.read_index();
		let Some(record) = self.program_table.get_mut(index) else {
			return Err(String::from("GraphicsDevice::finish_program: 짓지 못했거나 지운 프로그램입니다."));
		};
		if matches!(record.state, ProgramState::Ready(_)) {
			return Ok(());
		}
		let start_instant = Instant::now();
		if let Err(error) = record.finish() {
			self.program_table.remove(index);
			return Err(error);
		}
		if start_instant.elapsed().as_micros() > 100 {
			log_build("맡긴 셰이더", &record.label, start_instant);
		}
		let Some(record) = self.program_table.get_mut(index) else {
			return Ok(());
		};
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
			let screen_target = read_screen_signature(self.screen_sample_count);
			autoreleasepool(|_| self.pipelines.prepare(descriptor, &record.label, program, layout, &screen_target));
		}
	}

	//==============================================================================
	/// 묶은 것이 없는 샘플러에 걸 텍스처 짓기. (한 텍셀, 0 과 알파 1)
	//==============================================================================
	fn prepare_empty_texture(&mut self, binding: &SamplerBinding) -> Result<(), String> {
		let key = EmptyTextures::read_key(binding);
		if self.empty_textures.texture_table.contains_key(&key) {
			return Ok(());
		}
		let shape = match binding.shape {
			TextureShape::Array(_) => TextureShape::Array(1),
			TextureShape::Volume(_) => TextureShape::Volume(1),
			_ => binding.shape,
		};
		let (pixel_format, bytes) = match (binding.is_compare, binding.component) {
			(true, _) => (MTLPixelFormat::Depth16Unorm, &[0u8, 0][..]),
			(false, ShaderComponent::Int) => (MTLPixelFormat::RGBA8Sint, &[0, 0, 0, 1][..]),
			(false, ShaderComponent::Uint) => (MTLPixelFormat::RGBA8Uint, &[0, 0, 0, 1][..]),
			(false, _) => (MTLPixelFormat::RGBA8Unorm, &[0, 0, 0, 255][..]),
		};
		let descriptor = describe_plane(pixel_format, [1, 1], 1, MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
		descriptor.setTextureType(read_texture_type(shape));
		let texture = allocate_texture(&self.device, "vanilla-engine 빈 텍스처", &descriptor)?;
		let slice = self.transient.upload(bytes, self.commands.get_serial(), self.commands.get_completed_serial())?;
		autoreleasepool(|_| {
			let blit = self.commands.open_prelude_blit();
			for slice_index in 0..if shape == TextureShape::Cube { 6 } else { 1 } {
				// SAFETY: 한 텍셀을 한 텍셀짜리 텍스처로 옮긴다.
				unsafe {
					blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(&slice.chunk.buffer, slice.byte_offset, bytes.len(), bytes.len(), MTLSize { width: 1, height: 1, depth: 1 }, &texture, slice_index, 0, MTLOrigin { x: 0, y: 0, z: 0 });
				}
			}
		});
		let sampler = self.samplers.find(&SamplerDescriptor { compare: binding.is_compare.then_some(CompareFunction::LessEqual), ..SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge) })?;
		self.empty_textures.texture_table.insert(key, (texture, sampler));
		Ok(())
	}

	//==============================================================================
	/// 화면의 색. (표본 하나, 멀티샘플이면 풀어 둔 것)
	//==============================================================================
	pub(crate) fn find_screen_color(&self) -> Option<TargetAttachment> {
		let screen = self.screen.as_ref()?;
		screen.resolve_scratch_list.first().or_else(|| screen.color_list.first()).cloned().flatten()
	}

	//==============================================================================
	/// 화면으로 그리는 판 짓기. (크기가 같으면 그대로)
	//==============================================================================
	fn prepare_screen(&mut self, screen_size: [u32; 2]) -> Result<(), String> {
		if screen_size.contains(&0) {
			self.screen = None;
			return Ok(());
		}
		if self.screen.as_ref().is_some_and(|screen| screen.size == screen_size) {
			return Ok(());
		}
		// 앞 크기의 것을 먼저 놓는다. (크기를 바꾸는 동안 두 벌을 쥐지 않게)
		self.screen = None;
		let create = |label: &str, format: TextureFormat, sample_count: u32| {
			let pixel_format = find_pixel_format(format).expect("화면의 형식은 Metal 에 있다");
			let texture = allocate_texture(&self.device, label, &describe_plane(pixel_format, screen_size, sample_count, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private))?;
			Ok::<TargetAttachment, String>(TargetAttachment { texture, handle: None, format, size: screen_size, sample_count, level: 0, slice: 0, depth_plane: 0 })
		};
		let sample_count = self.screen_sample_count;
		let color = create("vanilla-engine 화면", SCREEN_COLOR_FORMAT, sample_count)?;
		let depth_stencil = create("vanilla-engine 화면의 깊이", SCREEN_DEPTH_FORMAT, sample_count)?;
		let mut screen = TargetRecord::new(vec![Some(color)], Some(depth_stencil));
		if sample_count > 1 {
			screen.resolve_habit = ResolveSet { color_mask: 1, ..ResolveSet::default() };
			screen.resolve_scratch_list = vec![Some(create("vanilla-engine 푼 화면", SCREEN_COLOR_FORMAT, 1)?)];
		}
		self.screen = Some(screen);
		Ok(())
	}

	//==============================================================================
	/// 화면을 창에 넘기는 명령 적기.
	///
	/// # 돌려줌
	/// 넘겼으면 true. 창 없이 지었거나 창이 보이지 않으면 false.
	//==============================================================================
	fn present_screen(&mut self) -> bool {
		let Some(screen_color) = self.find_screen_color() else {
			return false;
		};
		self.window.as_mut().is_some_and(|window| window.present(&mut self.commands, &screen_color))
	}

	//==============================================================================
	/// 붙일 것을 Metal 의 텍스처로 풀기.
	//==============================================================================
	fn resolve_attachment(&self, label: &str, attachment: &RenderTargetAttachment) -> Result<TargetAttachment, String> {
		match attachment {
			RenderTargetAttachment::Texture(view) => {
				let record = self.texture_table.get(view.texture.read_index()).ok_or_else(|| format!("GraphicsDevice::create_render_target: '{}' 에 붙일 텍스처를 모릅니다.", label))?;
				if view.level >= record.level_count || view.layer >= read_layer_count(record.shape, view.level) {
					return Err(format!("GraphicsDevice::create_render_target: '{}' 에 붙일 텍스처 '{}' 에 단계 {} 의 {} 번 장이 없습니다.", label, record.label, view.level, view.layer));
				}
				Ok(create_texture_attachment(record, view.texture, view.level, view.layer))
			}
			RenderTargetAttachment::Surface(surface) => {
				let record = self.surface_table.get(surface.read_index()).ok_or_else(|| format!("GraphicsDevice::create_render_target: '{}' 에 붙일 표면을 모릅니다.", label))?;
				Ok(TargetAttachment { texture: record.texture.clone(), handle: None, format: record.format, size: record.size, sample_count: record.sample_count, level: 0, slice: 0, depth_plane: 0 })
			}
		}
	}
}

/// 화면으로 그리는 판의 색 형식.
const SCREEN_COLOR_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
/// 화면으로 그리는 판의 깊이 형식.
const SCREEN_DEPTH_FORMAT: TextureFormat = TextureFormat::Depth24Stencil8;

//==============================================================================
/// Metal 그래픽 장치.
/// - 게임은 보통 `install` 을 부르고, 스스로 짓지 않는다. `new_for_window` 로 지으면 화면(target 이 None)에 그린 것을 프레임마다 창에 낸다.
/// - `new` 로 지으면 창이 없다. 화면에 그린 것은 안의 텍스처에 남고 read_target 으로 읽는다.
///
/// # 예제
/// 창 없이 짓기
/// ```rust,no_run
/// use vanilla_metal::MetalDevice;
/// use vanilla::graphicsdevice::GraphicsDevice;
///
/// let device = MetalDevice::new(Vec::new()).expect("Metal");
/// println!("{} {}", device.get_name(), device.get_adapter_name());
/// ```
//==============================================================================
pub struct MetalDevice {
	limits: DeviceLimits,
	adapter_name: String,
	/// 받는 표본 수. (큰 것부터, 1 은 뺀다)
	sample_count_list: Vec<u32>,
	metal_device: MetalDeviceObject,
	state: RefCell<DeviceState>,
}

//==============================================================================
/// 한도 읽기. (Metal Feature Set Tables 의 Apple3 이상과 Mac2 의 값, 물을 수 있는 것은 묻는다)
//==============================================================================
fn read_limits(device: &MetalDeviceObject, sample_count_list: &[u32]) -> DeviceLimits {
	DeviceLimits {
		maximum_texture_size: 16384,
		maximum_cube_size: 16384,
		maximum_array_layers: 2048,
		maximum_volume_size: 2048,
		maximum_viewport_size: [16384, 16384],
		maximum_fragment_samplers: 16,
		maximum_vertex_samplers: 16,
		maximum_texture_units: 32,
		maximum_color_attachments: MAXIMUM_COLOR_ATTACHMENT_COUNT as u32,
		// 고정 정점 속성의 버퍼와 유니폼 블록의 번호를 남기고, 엔진이 묻는 GL 의 값과 같게 둔다.
		maximum_vertex_attributes: 16,
		maximum_uniform_block_bytes: ZERO_BYTE_COUNT as u32,
		uniform_offset_alignment: read_uniform_alignment(device) as u32,
		maximum_sample_count: sample_count_list.first().copied().unwrap_or(1),
		maximum_anisotropy: Some(16.0),
		has_timer: true,
		has_parallel_program_build: true,
	}
}

//==============================================================================
/// 유니폼 버퍼의 시작 자리가 맞출 배수. (애플 GPU 는 32, 그 밖의 맥 GPU 는 256)
//==============================================================================
fn read_uniform_alignment(device: &MetalDeviceObject) -> usize {
	if device.supportsFamily(MTLGPUFamily::Apple1) { 32 } else { 256 }
}

//==============================================================================
/// 화면의 꼴.
//==============================================================================
fn read_screen_signature(sample_count: u32) -> TargetSignature {
	let mut signature = TargetSignature { depth_stencil: Some(SCREEN_DEPTH_FORMAT), sample_count: sample_count as u8, ..TargetSignature::EMPTY };
	signature.colors[0] = Some(SCREEN_COLOR_FORMAT);
	signature
}

impl MetalDevice {
	//==============================================================================
	/// 기본 GPU 로 생성.
	/// - 꾸러미에 없는 셰이더는 환경 변수 VANILLA_SHADER_BAKER 가 가리키는 도구로 그 자리에서 굽는다. (개발할 때, shaderpack/library.rs)
	///
	/// # 인자
	/// - `shader_pack_list`: 구운 셰이더 꾸러미. (뒤의 것을 먼저 본다)
	///
	/// # 돌려줌
	/// 장치. Metal 을 쓸 수 없는 기계면 까닭.
	//==============================================================================
	pub fn new(shader_pack_list: Vec<ShaderPack>) -> Result<MetalDevice, String> {
		let mut library = ShaderPackLibrary::new(ShaderTarget::Msl);
		for shader_pack in shader_pack_list {
			library.add_pack(shader_pack);
		}
		MetalDevice::new_with_library(library)
	}

	//==============================================================================
	/// 셰이더를 찾을 곳을 정해 생성. (꾸러미에 든 것은 모두 뒤에서 미리 짓기 시작한다, ShaderPackLibrary::set_build_ahead 로 끈다)
	///
	/// # 인자
	/// - `library`: 셰이더를 찾을 곳. (표적은 MSL)
	///
	/// # 돌려줌
	/// 장치. Metal 을 쓸 수 없는 기계면 까닭.
	//==============================================================================
	pub fn new_with_library(library: ShaderPackLibrary) -> Result<MetalDevice, String> {
		let device = MetalDevice::create(library, 1)?;
		device.state.borrow_mut().build_ahead();
		Ok(device)
	}

	//==============================================================================
	/// 장치 짓기. (미리 짓기는 부르는 쪽이 시작한다)
	///
	/// # 인자
	/// - `library`: 셰이더를 찾을 곳.
	/// - `sample_count`: 바라는 화면의 표본 수. (넘지 않는 가장 큰 받는 수로 짓는다)
	//==============================================================================
	fn create(library: ShaderPackLibrary, sample_count: u32) -> Result<MetalDevice, String> {
		autoreleasepool(|_| {
			let metal_device = MTLCreateSystemDefaultDevice().ok_or_else(|| String::from("Metal 장치: 이 기계에는 Metal 을 쓸 수 있는 GPU 가 없습니다."))?;
			let sample_count_list: Vec<u32> = [8, 4, 2].into_iter().filter(|sample_count| metal_device.supportsTextureSampleCount(*sample_count)).map(|sample_count| sample_count as u32).collect();
			let screen_sample_count = sample_count_list.iter().copied().find(|supported_count| *supported_count <= sample_count).unwrap_or(1);
			let alignment = read_uniform_alignment(&metal_device);
			let is_built_ahead = library.is_build_ahead();
			let own_device = metal_device.clone();
			let own_library = BuildSlot::new(move || open_own_library(&own_device));
			let shader_builder = ShaderBuilder::new(metal_device.clone(), library, read_screen_signature(screen_sample_count), sample_count_list.clone());
			let zero_slice = BufferSlice::new_whole(BufferChunk::new(&metal_device, "vanilla-engine 빈 버퍼", ZERO_BYTE_COUNT)?);
			zero_slice.write(0, &vec![0; ZERO_BYTE_COUNT]);
			let state = DeviceState {
				commands: CommandStream::new(&metal_device)?,
				transient: BufferArena::new(metal_device.clone(), "vanilla-engine 고리 버퍼", alignment),
				versioned: BufferArena::new(metal_device.clone(), "vanilla-engine 고치는 버퍼", alignment),
				staged_byte_count: 0,
				samplers: SamplerCache::new(metal_device.clone()),
				pipelines: PipelineCache::new(metal_device.clone(), shader_builder.clone()),
				shader_builder,
				is_built_ahead,
				stall_count: 0,
				quads: QuadRenderer::new(metal_device.clone(), own_library.clone()),
				own_library,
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
				is_screen_changed: false,
				window: None,
				frame_serial_list: VecDeque::new(),
				pass: PassState::new(),
				placeholder_depth_list: Vec::new(),
				device: metal_device.clone(),
			};
			Ok(MetalDevice { limits: read_limits(&metal_device, &sample_count_list), adapter_name: metal_device.name().to_string(), sample_count_list, metal_device, state: RefCell::new(state) })
		})
	}

	//==============================================================================
	/// 창에 내는 장치 생성. (install 이 이것을 부른다, 주 스레드에서만 된다)
	/// - 셰이더는 게임과 함께 실린 꾸러미에서 찾는다. (ShaderPackLibrary::find_installed)
	/// - 화면의 표본 수는 청한 수를 넘지 않는 가장 큰 받는 수다.
	///
	/// # 인자
	/// - `request`: 엔진이 준 창과 바라는 것.
	///
	/// # 돌려줌
	/// 장치. 맥의 창이 아니거나, Metal 을 쓸 수 없거나, 셰이더의 꾸러미도 굽는 도구도 없으면 까닭. (엔진은 까닭을 적고 OpenGL 로 그린다)
	///
	/// # 예제
	/// 장치를 스스로 지어 끼우기
	/// ```rust,no_run
	/// use vanilla_metal::MetalDevice;
	///
	/// vanilla::install_graphics_device(|request| {
	/// 	let device = MetalDevice::new_for_window(request)?;
	/// 	println!("{}", device.get_adapter_name());
	/// 	Ok(Box::new(device))
	/// });
	/// ```
	//==============================================================================
	#[cfg(not(vanilla_external_platform))]
	pub fn new_for_window(request: &vanilla::GraphicsDeviceRequest) -> Result<MetalDevice, String> {
		MetalDevice::new_for_window_with_library(request, ShaderPackLibrary::find_installed(ShaderTarget::Msl)?)
	}

	//==============================================================================
	/// 셰이더를 찾을 곳을 정해 창에 내는 장치 생성. (꾸러미를 게임의 파일 꼴에 넣어 두었을 때)
	///
	/// # 인자
	/// - `request`: 엔진이 준 창과 바라는 것.
	/// - `library`: 셰이더를 찾을 곳. (표적은 MSL)
	///
	/// # 돌려줌
	/// 장치. 맥의 창이 아니거나 Metal 을 쓸 수 없으면 까닭.
	//==============================================================================
	#[cfg(not(vanilla_external_platform))]
	pub fn new_for_window_with_library(request: &vanilla::GraphicsDeviceRequest, library: ShaderPackLibrary) -> Result<MetalDevice, String> {
		let vanilla::NativeWindowHandle::MacOs { view } = request.window_handle else {
			return Err(format!("Metal 장치: 맥의 창이 아닙니다. ({:?})", request.window_handle));
		};
		let mut device = MetalDevice::create(library, request.sample_count)?;
		let state = device.state.get_mut();
		let window = autoreleasepool(|_| WindowOutput::new(&device.metal_device, state.own_library.clone(), view, request.scale_factor, request.use_vertical_sync))?;
		state.window = Some(window);
		state.build_ahead();
		Ok(device)
	}

	//==============================================================================
	/// 넘긴 화면을 쥐어 두기. (시험용, 숨긴 창에도 넘긴다)
	//==============================================================================
	#[doc(hidden)]
	pub fn keep_presented_screen(&self) {
		if let Some(window) = &mut self.state.borrow_mut().window {
			window.keep_presented();
		}
	}

	//==============================================================================
	/// 마지막에 창에 넘긴 드로어블의 바이트. (시험용, 첫 행이 위, BGRA 의 차례, keep_presented_screen 뒤에 넘긴 것만)
	///
	/// # 돌려줌
	/// 가로와 세로와 바이트. 넘긴 것이 없으면 None.
	//==============================================================================
	#[doc(hidden)]
	pub fn read_presented_screen(&self) -> Option<([u32; 2], Vec<u8>)> {
		let state = &mut *self.state.borrow_mut();
		let texture = state.window.as_ref()?.find_presented_texture()?;
		Some(autoreleasepool(|_| state.read_plain_texture(&texture)))
	}

	//==============================================================================
	/// 창의 레이어에 적은 값. (시험용, 드로어블의 크기, 배율, 자리, 색 공간이 창의 것인지)
	//==============================================================================
	#[doc(hidden)]
	pub fn read_layer_values(&self) -> Option<([f64; 2], f64, [f64; 4], bool)> {
		self.state.borrow().window.as_ref().map(WindowOutput::read_layer_values)
	}

	//==============================================================================
	/// GPU 의 이름.
	///
	/// # 돌려줌
	/// 이름. ("Apple M2 Pro" 같은 것)
	//==============================================================================
	pub fn get_adapter_name(&self) -> &str {
		&self.adapter_name
	}

	//==============================================================================
	/// 장치가 잡은 메모리. (재기와 시험용)
	///
	/// # 돌려줌
	/// 바이트.
	//==============================================================================
	pub fn read_allocated_byte_count(&self) -> usize {
		self.metal_device.currentAllocatedSize()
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
	/// GPU 가 끝내지 못한 명령의 수. (재기와 시험용, 까닭은 표준 오류에 적힌다)
	///
	/// # 돌려줌
	/// 수.
	//==============================================================================
	pub fn read_error_count(&self) -> usize {
		self.state.borrow().commands.error_count
	}
}

impl Drop for MetalDevice {
	//==============================================================================
	/// 버리기. (낸 명령이 끝나기를 기다린다. 잃은 장치의 명령은 오류로 끝나 있어 서지 않는다. 창의 레이어가 떨어져, 다음 장치가 같은 뷰에 새것을 붙인다)
	//==============================================================================
	fn drop(&mut self) {
		let state = self.state.get_mut();
		let serial = state.submit_commands();
		state.commands.wait_for(serial);
	}
}

impl GraphicsDevice for MetalDevice {
	//==============================================================================
	/// 장치의 이름.
	//==============================================================================
	fn get_name(&self) -> &str {
		"metal"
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
		read_support(&self.metal_device, format, &self.sample_count_list)
	}

	//==============================================================================
	/// 텍스처 짓기. (처음 바이트는 고리 버퍼를 거쳐 올린다)
	//==============================================================================
	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let record = autoreleasepool(|_| TextureRecord::new(&self.metal_device, &mut state.samplers, descriptor, &self.limits))?;
		let level_count = record.level_count;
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
		autoreleasepool(|_| self.state.borrow_mut().upload_texture(texture, region, format, bytes, row_byte_count));
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러 바꾸기.
	//==============================================================================
	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) {
		let state = &mut *self.state.borrow_mut();
		if let Some(record) = state.texture_table.get_mut(texture.read_index()) {
			autoreleasepool(|_| record.set_sampler(&mut state.samplers, sampler)).unwrap_or_else(|error| panic!("{}", error));
			state.pass.changed_mask |= CHANGED_TEXTURE;
		}
	}

	//==============================================================================
	/// 0 단계로 나머지 밉 단계 짓기.
	//==============================================================================
	fn generate_mipmap(&self, texture: TextureHandle) {
		self.state.borrow_mut().build_mipmap(texture);
	}

	//==============================================================================
	/// 텍스처 지우기. (메모리는 이 텍스처를 쓴 명령이 끝난 뒤 놓인다)
	//==============================================================================
	fn delete_texture(&self, texture: TextureHandle) {
		let state = &mut *self.state.borrow_mut();
		autoreleasepool(|_| state.texture_table.remove(texture.read_index()).is_some());
		state.pass.changed_mask |= CHANGED_TEXTURE;
	}

	//==============================================================================
	/// 유닛에 따로 묶을 샘플러 짓기.
	//==============================================================================
	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		let state = &mut *self.state.borrow_mut();
		let sampler_state = autoreleasepool(|_| state.samplers.find(sampler))?;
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
		let record = autoreleasepool(|_| BufferRecord::new(&self.metal_device, descriptor))?;
		Ok(BufferHandle::from_index(state.buffer_table.insert(record)))
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기.
	//==============================================================================
	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		assert!(!is_rest_discarded || byte_offset == 0, "GraphicsDevice::write_buffer: 나머지를 버리는 쓰기는 버퍼의 처음부터 합니다. (받은 자리 {} 바이트)", byte_offset);
		let state = &mut *self.state.borrow_mut();
		let serials = [state.commands.get_serial(), state.commands.get_completed_serial()];
		if let Some(record) = state.buffer_table.get_mut(buffer.read_index()) {
			let is_moved = autoreleasepool(|_| record.write(&self.metal_device, &mut state.versioned, serials, byte_offset, bytes, is_rest_discarded)).unwrap_or_else(|error| panic!("{}", error));
			if is_moved {
				state.pass.changed_mask |= CHANGED_VERTEX_INPUT | CHANGED_BLOCK;
			}
		}
	}

	//==============================================================================
	/// 버퍼의 모든 내용 읽기. (GPU 는 버퍼에 쓰지 않아 기다릴 것이 없다)
	//==============================================================================
	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		let state = self.state.borrow();
		state.buffer_table.get(buffer.read_index()).and_then(|record| record.slice.as_ref().map(|slice| slice.read(record.byte_count).to_vec())).unwrap_or_default()
	}

	//==============================================================================
	/// 버퍼 지우기.
	//==============================================================================
	fn delete_buffer(&self, buffer: BufferHandle) {
		let state = &mut *self.state.borrow_mut();
		autoreleasepool(|_| state.buffer_table.remove(buffer.read_index()).is_some());
		state.pass.changed_mask |= CHANGED_VERTEX_INPUT | CHANGED_BLOCK;
	}

	//==============================================================================
	/// 정점 묶음 짓기.
	//==============================================================================
	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		check_vertex_input_descriptor(descriptor)?;
		let state = &mut *self.state.borrow_mut();
		let layout_number = state.vertex_layouts.find_number(VertexLayout { attribute_list: descriptor.attributes.to_vec(), buffer_layout_list: descriptor.layouts.to_vec() });
		Ok(VertexInputHandle::from_index(state.vertex_input_table.insert(VertexInputRecord { layout_number, buffer_list: descriptor.buffers.to_vec(), index: descriptor.index })))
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
		let mut layout = state.vertex_layouts.get(record.layout_number).cloned().unwrap_or_default();
		let buffer_slot_count = layout.buffer_layout_list.len() as u32;
		layout.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added_attribute| added_attribute.location != attribute.location));
		layout.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: buffer_slot_count + attribute.buffer_slot, ..*attribute }));
		layout.buffer_layout_list.extend_from_slice(descriptor.layouts);
		record.layout_number = state.vertex_layouts.find_number(layout);
		record.buffer_list.extend_from_slice(descriptor.buffers);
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
	/// 표면 짓기.
	//==============================================================================
	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		let record = autoreleasepool(|_| SurfaceRecord::new(&self.metal_device, descriptor, &self.limits))?;
		Ok(SurfaceHandle::from_index(self.state.borrow_mut().surface_table.insert(record)))
	}

	//==============================================================================
	/// 표면의 실제 표본 수.
	//==============================================================================
	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		self.state.borrow().surface_table.get(surface.read_index()).map_or(1, |record| record.sample_count)
	}

	//==============================================================================
	/// 표면 지우기. (붙은 판이 살아 있으면 그 판이 메모리를 쥔다)
	//==============================================================================
	fn delete_surface(&self, surface: SurfaceHandle) {
		autoreleasepool(|_| self.state.borrow_mut().surface_table.remove(surface.read_index()).is_some());
	}

	//==============================================================================
	/// 렌더 판 짓기. (미리 알린 resolve_source 는 보지 않는다, 풀 것은 원본 판이 앞서 푼 것으로 안다)
	//==============================================================================
	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		if descriptor.colors.is_empty() && descriptor.depth_stencil.is_none() {
			return Err(format!("GraphicsDevice::create_render_target: '{}' 에 붙일 것이 없습니다.", descriptor.label));
		}
		if descriptor.colors.len() > MAXIMUM_COLOR_ATTACHMENT_COUNT {
			return Err(format!("GraphicsDevice::create_render_target: '{}' 의 색 판 {} 개는 'metal' 장치의 한도 {} 개를 넘습니다.", descriptor.label, descriptor.colors.len(), MAXIMUM_COLOR_ATTACHMENT_COUNT));
		}
		let state = &mut *self.state.borrow_mut();
		let resolve = |attachment: &Option<RenderTargetAttachment>, is_color: bool| {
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
		let target = TargetRecord::new(color_list, depth_stencil);
		if target.is_drawable() {
			let workers = &state.shader_builder.workers;
			state.quads.prepare_clear(workers, &target.signature);
			target.color_list.iter().flatten().for_each(|attachment| state.quads.prepare_copy(workers, attachment.format));
		}
		Ok(RenderTargetHandle::from_index(state.target_table.insert(target)))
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
			if !objc2_metal::MTLTexture::usage(&*attachment.texture).contains(MTLTextureUsage::RenderTarget) {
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
				read_screen_signature(state.screen_sample_count)
			}
		}
	}

	//==============================================================================
	/// 렌더 판 지우기.
	//==============================================================================
	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		autoreleasepool(|_| self.state.borrow_mut().target_table.remove(render_target.read_index()).is_some());
	}

	//==============================================================================
	/// 프로그램 짓기.
	//==============================================================================
	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		let state = &mut *self.state.borrow_mut();
		if !descriptor.is_deferred {
			let start_instant = Instant::now();
			let (shader, is_ready) = autoreleasepool(|_| state.shader_builder.build(descriptor.label, descriptor.vertex_source, descriptor.fragment_source))?;
			if !is_ready {
				log_build("셰이더", descriptor.label, start_instant);
			}
			let program = ProgramHandle::from_index(state.program_table.insert(ProgramRecord::new(descriptor, BuildSlot::new_done(shader))));
			state.finish_program_build(program)?;
			return Ok(program);
		}
		// 줄에 남은 채 장치를 버릴 수 있어 약하게 쥔다.
		let shader_builder = Arc::downgrade(&state.shader_builder);
		let [label, vertex_source, fragment_source] = [descriptor.label, descriptor.vertex_source, descriptor.fragment_source].map(String::from);
		let slot = BuildSlot::new(move || shader_builder.upgrade().ok_or("장치를 버렸습니다.")?.build(&label, &vertex_source, &fragment_source).map(|(shader, _)| shader));
		state.shader_builder.workers.add(slot.clone(), BuildPriority::Requested);
		Ok(ProgramHandle::from_index(state.program_table.insert(ProgramRecord::new(descriptor, slot))))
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
		autoreleasepool(|_| {
			if state.program_table.remove(program.read_index()).is_some() {
				state.pipelines.forget_program(program);
			}
		});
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
		autoreleasepool(|_| {
			while state.frame_serial_list.len() >= FRAME_COUNT_IN_FLIGHT {
				let serial = state.frame_serial_list.pop_front().unwrap_or(0);
				state.commands.wait_for(serial);
			}
			state.commands.collect();
			if state.commands.is_device_lost() {
				return Err(DeviceError::DeviceLost);
			}
			if let Err(error) = state.prepare_screen(screen_size) {
				eprintln!("{}", error);
				return Err(DeviceError::DeviceLost);
			}
			if let Some(window) = &mut state.window {
				window.follow_window(screen_size);
			}
			Ok(())
		})
	}

	//==============================================================================
	/// 프레임 닫기. (화면에 그린 것이 있으면 창에 넘기고, 모은 명령을 내고, 다음 프레임을 시작할 때까지 화면의 주사를 기다린다)
	//==============================================================================
	fn end_frame(&self) -> Result<(), DeviceError> {
		let state = &mut *self.state.borrow_mut();
		assert!(!state.pass.is_open(), "GraphicsDevice::end_frame: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		state.commands.close_screen_tail(true);
		let is_presented = std::mem::take(&mut state.is_screen_changed) && autoreleasepool(|_| state.present_screen());
		let serial = state.submit_commands();
		state.frame_serial_list.push_back(serial);
		let (serial, completed_serial) = (state.commands.get_serial(), state.commands.get_completed_serial());
		state.transient.trim(serial, completed_serial);
		state.versioned.trim(serial, completed_serial);
		if state.commands.is_device_lost() {
			return Err(DeviceError::DeviceLost);
		}
		if let Some(window) = &mut state.window {
			autoreleasepool(|_| window.wait_for_next_frame(is_presented));
		}
		Ok(())
	}

	//==============================================================================
	/// 장치를 일부러 잃게 하기. (Metal 에는 장치를 떼는 물음이 없어 잃은 척한다)
	//==============================================================================
	fn lose_device(&self) -> bool {
		self.state.borrow_mut().commands.pretend_lost();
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
		autoreleasepool(|_| self.state.borrow_mut().open_pass(descriptor));
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	fn end_pass(&self) {
		autoreleasepool(|_| self.state.borrow_mut().close_pass());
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
		autoreleasepool(|_| self.state.borrow_mut().clear_pass_rect(rect, colors, color_write, depth, stencil));
	}

	//==============================================================================
	/// 그리기.
	//==============================================================================
	fn draw(&self, draw_call: &DrawCall) {
		autoreleasepool(|_| self.state.borrow_mut().draw_in_pass(draw_call));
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
	/// GPU 시간 재기 시작. (앞의 명령을 내고 그 뒤부터 잰다)
	//==============================================================================
	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		let state = &mut *self.state.borrow_mut();
		state.submit_commands();
		let timer = previous_timer.filter(|timer| state.timer_table.get(timer.read_index()).is_some()).unwrap_or_else(|| TimerHandle::from_index(state.timer_table.insert(())));
		state.commands.begin_timer(timer.read_index().get());
		Some(timer)
	}

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	fn end_timer(&self) {
		let state = &mut *self.state.borrow_mut();
		state.submit_commands();
		state.commands.end_timer();
	}

	//==============================================================================
	/// 잰 시간.
	//==============================================================================
	fn read_timer(&self, timer: TimerHandle) -> Option<u64> {
		autoreleasepool(|_| self.state.borrow_mut().commands.read_timer(timer.read_index().get()))
	}

	//==============================================================================
	/// GPU 시계가 끊겼는지. (Metal 의 명령 버퍼 시각은 끊기지 않는다)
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
		autoreleasepool(|_| state.commands.wait_for(serial));
	}
}
