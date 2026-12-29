//==============================================================================
//! 텍스처와 샘플러와 표면과 렌더 판에 붙은 것.
//! - 텍스처와 표면은 모두 GPU 의 메모리에 둔다. 올리기와 읽기는 버퍼를 거친다.
//! - 이미지의 상태(레이아웃과 마지막으로 쓴 단계)는 하위 자원(밉 단계, 층)마다 센다. 모두 같을 때가 대부분이라 그때는 하나로 든다. 옮기는 것은 commands.rs 가 한다. 깊이와 스텐실의 면은 늘 함께 옮긴다.
//! - 셰이더에는 보기를 건다. 읽을 밉 단계의 범위(level_range)와, 세 채널 형식의 알파 1 이 보기에 들어 있다.
//! - 압축하지 않았고 밉 단계가 둘 이상인 텍스처는 모두 그릴 수 있게 짓는다. (밉맵을 그려서 짓는다)
//! - 보기는 이미지보다 먼저 놓는다. 그래서 둘을 함께 쥐는 구조체는 보기의 칸이 앞이다.
//==============================================================================
use crate::format::{read_aspects, read_compare_function, read_sample_flags, read_support, read_target_usage, supports_sample_count};
use crate::gpu::{explain, Gpu};
use crate::memory::{Graveyard, MemoryArena, MemoryKind, MemoryLease, Retired};
use ash::vk;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla::graphicsdevice::{DeviceLimits, MipmapFilter, SamplerDescriptor, SurfaceDescriptor, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, WrapMode};
use vanilla_backendshared::is_alpha_ignored;

/// 하위 자원들. (밉 단계의 처음과 수, 층의 처음과 수. 3D 는 층이 하나이고 장벽이 모든 깊이를 함께 옮긴다)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Subresources {
	pub(crate) first_level: u32,
	pub(crate) level_count: u32,
	pub(crate) first_slice: u32,
	pub(crate) slice_count: u32,
}

impl Subresources {
	//==============================================================================
	/// 한 단계의 한 층.
	//==============================================================================
	pub(crate) const fn new_single(level: u32, slice: u32) -> Subresources {
		Subresources { first_level: level, level_count: 1, first_slice: slice, slice_count: 1 }
	}
}

/// 이미지의 하위 자원 하나의 상태. (레이아웃과, 마지막으로 쓴 단계와 접근을 함께 뜻한다)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImageState {
	/// 막 지었다. (내용이 없다)
	Undefined,
	/// 판에 붙어 그려진다.
	Target,
	/// 조각 셰이더가 읽는다. (깊이는 깊이 시험도 함께 읽는다)
	Sampled,
	/// 두 셰이더가 읽는다.
	SampledInVertex,
	/// 옮기기의 원본.
	CopySource,
	/// 옮기기의 대상.
	CopyTarget,
	/// 스왑체인에서 막 받은 버퍼. (내용은 버린다)
	Acquired,
	/// 창에 넘길 수 있는 버퍼.
	Present,
}

impl ImageState {
	//==============================================================================
	/// 레이아웃과 단계와 접근.
	///
	/// # 인자
	/// - `is_depth`: 깊이 형식인지.
	//==============================================================================
	pub(crate) fn read_access(self, is_depth: bool) -> (vk::ImageLayout, vk::PipelineStageFlags, vk::AccessFlags) {
		use vk::{AccessFlags as Access, ImageLayout as Layout, PipelineStageFlags as Stage};
		let depth_stages = Stage::EARLY_FRAGMENT_TESTS | Stage::LATE_FRAGMENT_TESTS;
		match (self, is_depth) {
			(ImageState::Undefined, _) => (Layout::UNDEFINED, Stage::TOP_OF_PIPE, Access::empty()),
			(ImageState::Target, false) => (Layout::COLOR_ATTACHMENT_OPTIMAL, Stage::COLOR_ATTACHMENT_OUTPUT, Access::COLOR_ATTACHMENT_READ | Access::COLOR_ATTACHMENT_WRITE),
			(ImageState::Target, true) => (Layout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL, depth_stages, Access::DEPTH_STENCIL_ATTACHMENT_READ | Access::DEPTH_STENCIL_ATTACHMENT_WRITE),
			(ImageState::Sampled, false) => (Layout::SHADER_READ_ONLY_OPTIMAL, Stage::FRAGMENT_SHADER, Access::SHADER_READ),
			(ImageState::SampledInVertex, false) => (Layout::SHADER_READ_ONLY_OPTIMAL, Stage::VERTEX_SHADER | Stage::FRAGMENT_SHADER, Access::SHADER_READ),
			(ImageState::Sampled, true) => (Layout::DEPTH_STENCIL_READ_ONLY_OPTIMAL, Stage::FRAGMENT_SHADER | depth_stages, Access::SHADER_READ | Access::DEPTH_STENCIL_ATTACHMENT_READ),
			(ImageState::SampledInVertex, true) => (Layout::DEPTH_STENCIL_READ_ONLY_OPTIMAL, Stage::VERTEX_SHADER | Stage::FRAGMENT_SHADER | depth_stages, Access::SHADER_READ | Access::DEPTH_STENCIL_ATTACHMENT_READ),
			(ImageState::CopySource, _) => (Layout::TRANSFER_SRC_OPTIMAL, Stage::TRANSFER, Access::TRANSFER_READ),
			(ImageState::CopyTarget, _) => (Layout::TRANSFER_DST_OPTIMAL, Stage::TRANSFER, Access::TRANSFER_WRITE),
			// 받은 신호를 색 판의 단계에서 기다리므로 장벽도 그 단계에서 이어야 차례가 끊기지 않는다.
			(ImageState::Acquired, _) => (Layout::UNDEFINED, Stage::COLOR_ATTACHMENT_OUTPUT, Access::empty()),
			(ImageState::Present, _) => (Layout::PRESENT_SRC_KHR, Stage::BOTTOM_OF_PIPE, Access::empty()),
		}
	}

	//==============================================================================
	/// 이 상태면 바라는 것도 되는지.
	//==============================================================================
	pub(crate) fn covers(self, wanted: ImageState) -> bool {
		self == wanted || self == ImageState::SampledInVertex && wanted == ImageState::Sampled
	}
}

/// 하위 자원마다의 상태.
pub(crate) struct StateTable {
	/// 모두 같으면 그 상태.
	pub(crate) uniform: Option<ImageState>,
	/// 하나하나의 상태. (uniform 이 None 일 때만 뜻이 있다)
	pub(crate) state_list: Vec<ImageState>,
}

/// 이미지 하나. (여러 판과 기억이 나눠 쥔다, 마지막으로 놓이면 GPU 가 다 쓴 뒤에 메모리가 빈다)
pub(crate) struct TextureResource {
	pub(crate) image: vk::Image,
	lease: Cell<Option<MemoryLease>>,
	pub(crate) format: vk::Format,
	/// 면 모두.
	pub(crate) aspects: vk::ImageAspectFlags,
	pub(crate) is_depth: bool,
	pub(crate) is_volume: bool,
	level_count: u32,
	slice_count: u32,
	pub(crate) state_table: RefCell<StateTable>,
	/// 마지막으로 쓴 차례. (앞 명령까지, 메모리와 보기를 놓는 때)
	pub(crate) last_use_serial: Rc<Cell<u64>>,
	/// 본 명령이 마지막으로 쓴 차례. (올리기와 장벽을 앞 명령에 적어도 되는지)
	pub(crate) main_use_serial: Cell<u64>,
	graveyard: Rc<Graveyard>,
}

impl TextureResource {
	//==============================================================================
	/// 하위 자원의 수.
	//==============================================================================
	pub(crate) fn count_subresources(&self) -> u32 {
		self.level_count * self.slice_count
	}

	//==============================================================================
	/// 하위 자원 모두.
	//==============================================================================
	pub(crate) fn select_all(&self) -> Subresources {
		Subresources { first_level: 0, level_count: self.level_count, first_slice: 0, slice_count: self.slice_count }
	}

	//==============================================================================
	/// 모두를 고른 것인지.
	//==============================================================================
	pub(crate) fn is_whole(&self, selection: Subresources) -> bool {
		selection.level_count == self.level_count && selection.slice_count == self.slice_count
	}

	//==============================================================================
	/// 하위 자원 하나의 번호.
	//==============================================================================
	pub(crate) fn read_subresource(&self, level: u32, slice: u32) -> usize {
		(level + slice * self.level_count) as usize
	}

	//==============================================================================
	/// 고른 것이 모두 그 상태로 되는지.
	//==============================================================================
	pub(crate) fn is_ready(&self, selection: Subresources, state: ImageState) -> bool {
		let state_table = self.state_table.borrow();
		match state_table.uniform {
			Some(current) => {
				current.covers(state)
			}
			None => {
				(selection.first_slice..selection.first_slice + selection.slice_count).all(|slice| (selection.first_level..selection.first_level + selection.level_count).all(|level| state_table.state_list[self.read_subresource(level, slice)].covers(state)))
			}
		}
	}
}

impl Drop for TextureResource {
	//==============================================================================
	/// 버리기. (GPU 가 다 쓴 뒤에 놓는다)
	//==============================================================================
	fn drop(&mut self) {
		if let Some(lease) = self.lease.take() {
			self.graveyard.bury(self.last_use_serial.get(), Retired::Image(self.image, lease));
		}
	}
}

/// 이미지의 보기 하나.
pub(crate) struct ImageView {
	pub(crate) view: vk::ImageView,
	/// 겹치지 않는 번호. (지운 번호를 다시 쓰지 않는다, 서술자와 프레임버퍼의 기억이 열쇠로 쓴다)
	pub(crate) number: u32,
	/// 이미지를 마지막으로 쓴 차례.
	last_use_serial: Rc<Cell<u64>>,
	graveyard: Rc<Graveyard>,
}

impl Drop for ImageView {
	//==============================================================================
	/// 버리기. (GPU 가 다 쓴 뒤에 놓는다)
	//==============================================================================
	fn drop(&mut self) {
		self.graveyard.bury(self.last_use_serial.get(), Retired::View(self.view));
	}
}

/// 샘플러 하나. (값마다 하나이고 장치가 사는 동안 남는다)
pub(crate) struct Sampler {
	pub(crate) sampler: vk::Sampler,
	pub(crate) number: u32,
}

/// 텍스처의 이미지와 보기를 짓는 것.
pub(crate) struct TextureBuilder {
	pub(crate) gpu: Arc<Gpu>,
	memory: Rc<MemoryArena>,
	graveyard: Rc<Graveyard>,
	next_number: u32,
	sampler_table: HashMap<SamplerKey, Rc<Sampler>>,
	/// 판에 붙일 수 있는 형식인지의 기억.
	target_table: HashMap<TextureFormat, bool>,
}

/// 지을 이미지.
#[derive(Clone, Copy)]
pub(crate) struct ResourcePlan {
	pub(crate) format: TextureFormat,
	pub(crate) shape: TextureShape,
	pub(crate) size: [u32; 2],
	pub(crate) level_count: u32,
	pub(crate) sample_count: u32,
	/// 색 판이나 깊이 판에 붙일 수 있게.
	pub(crate) is_target: bool,
	/// 엔진의 형식 대신 쓸 것. (엔진에 없는 것: 부호 있는 정수의 샘플러에 거는 빈 텍스처, 창의 버퍼의 사본)
	pub(crate) own_format: Option<vk::Format>,
}

/// 샘플러의 열쇠. (읽을 밉 단계의 범위는 보기의 것이라 뺀다)
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SamplerKey {
	is_magnify_linear: bool,
	is_minify_linear: bool,
	mipmap: MipmapFilter,
	wrap: [WrapMode; 3],
	compare: Option<CompareFunction>,
	anisotropy: u8,
	lod_range_bits: [u32; 2],
}

/// 밉맵을 읽지 않는 샘플러의 가장 큰 단계 값. (가장 가까운 단계는 0 인 채로 줄이는 거르기가 골라지게 0 보다 크게 둔다, Vulkan 의 명세가 GL 을 흉내 내는 값이다)
const UNMIPPED_MAXIMUM_LOD: f32 = 0.25;

//==============================================================================
/// 알파를 1 로 읽는 성분 고르기.
//==============================================================================
fn read_component_mapping(is_opaque: bool) -> vk::ComponentMapping {
	vk::ComponentMapping { a: if is_opaque { vk::ComponentSwizzle::ONE } else { vk::ComponentSwizzle::IDENTITY }, ..Default::default() }
}

impl TextureBuilder {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, memory: Rc<MemoryArena>, graveyard: Rc<Graveyard>) -> TextureBuilder {
		TextureBuilder { gpu, memory, graveyard, next_number: 0, sampler_table: HashMap::new(), target_table: HashMap::new() }
	}

	//==============================================================================
	/// 겹치지 않는 번호 하나. (1 부터)
	//==============================================================================
	fn create_number(&mut self) -> u32 {
		self.next_number += 1;
		self.next_number
	}

	//==============================================================================
	/// 판에 붙일 수 있는 형식인지.
	//==============================================================================
	fn is_target_format(&mut self, format: TextureFormat) -> bool {
		*self.target_table.entry(format).or_insert_with(|| read_support(&self.gpu.instance, self.gpu.physical_device, &self.gpu.formats, format).is_render_target)
	}

	//==============================================================================
	/// 이미지 짓기. (내용은 정해지지 않는다)
	//==============================================================================
	pub(crate) fn create_resource(&mut self, label: &str, plan: &ResourcePlan) -> Result<Rc<TextureResource>, String> {
		let known_format = self.gpu.formats.find(plan.format).ok_or_else(|| format!("Vulkan 장치: '{}' 의 형식 {:?} 이 없습니다.", label, plan.format))?;
		let format = plan.own_format.unwrap_or(known_format);
		let (slice_count, depth, image_type, mut flags) = match plan.shape {
			TextureShape::Flat => (1, 1, vk::ImageType::TYPE_2D, vk::ImageCreateFlags::empty()),
			TextureShape::Cube => (6, 1, vk::ImageType::TYPE_2D, vk::ImageCreateFlags::CUBE_COMPATIBLE),
			TextureShape::Array(layer_count) => (layer_count.max(1), 1, vk::ImageType::TYPE_2D, vk::ImageCreateFlags::empty()),
			TextureShape::Volume(depth) => (1, depth.max(1), vk::ImageType::TYPE_3D, vk::ImageCreateFlags::empty()),
		};
		let is_depth = plan.format.is_depth();
		if plan.is_target && image_type == vk::ImageType::TYPE_3D && self.gpu.features.has_volume_targets {
			flags |= vk::ImageCreateFlags::TYPE_2D_ARRAY_COMPATIBLE;
		}
		let usage = if plan.is_target { read_target_usage(is_depth, plan.sample_count > 1) } else { vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST };
		let information = vk::ImageCreateInfo::default()
			.flags(flags)
			.image_type(image_type)
			.format(format)
			.extent(vk::Extent3D { width: plan.size[0].max(1), height: plan.size[1].max(1), depth })
			.mip_levels(plan.level_count)
			.array_layers(slice_count)
			.samples(read_sample_flags(plan.sample_count))
			.tiling(vk::ImageTiling::OPTIMAL)
			.usage(usage)
			.sharing_mode(vk::SharingMode::EXCLUSIVE)
			.initial_layout(vk::ImageLayout::UNDEFINED);
		let what = format!("'{}' 의 텍스처 {} x {} x {} (단계 {}, 표본 {})", label, plan.size[0], plan.size[1], slice_count.max(depth), plan.level_count, plan.sample_count.max(1));
		let device = &self.gpu.device;
		// SAFETY: 이 장치의 이미지이고, 메모리를 묶지 못하면 바로 버린다.
		let (image, lease) = unsafe {
			let image = explain(&format!("{} 짓기", what), device.create_image(&information, None))?;
			let lease = self.memory.allocate(&what, &device.get_image_memory_requirements(image), MemoryKind::Local, true).and_then(|lease| {
				let (memory, start) = lease.read_place();
				explain(&format!("{} 에 메모리 묶기", what), device.bind_image_memory(image, memory, start))?;
				Ok(lease)
			});
			(image, lease.inspect_err(|_| device.destroy_image(image, None))?)
		};
		self.gpu.set_label(image, label);
		Ok(Rc::new(TextureResource {
			image,
			lease: Cell::new(Some(lease)),
			format,
			aspects: read_aspects(plan.format),
			is_depth,
			is_volume: matches!(plan.shape, TextureShape::Volume(_)),
			level_count: plan.level_count,
			slice_count,
			state_table: RefCell::new(StateTable { uniform: Some(ImageState::Undefined), state_list: Vec::new() }),
			last_use_serial: Rc::new(Cell::new(0)),
			main_use_serial: Cell::new(0),
			graveyard: self.graveyard.clone(),
		}))
	}

	//==============================================================================
	/// 스왑체인의 이미지 하나를 자원으로. (이미지는 스왑체인의 것이라 버릴 때 놓지 않는다)
	///
	/// # 인자
	/// - `image`: 이미지.
	/// - `format`: 스왑체인의 형식.
	//==============================================================================
	pub(crate) fn adopt_image(&self, image: vk::Image, format: vk::Format) -> Rc<TextureResource> {
		self.gpu.set_label(image, "vanilla-engine 창의 버퍼");
		Rc::new(TextureResource {
			image,
			lease: Cell::new(None),
			format,
			aspects: vk::ImageAspectFlags::COLOR,
			is_depth: false,
			is_volume: false,
			level_count: 1,
			slice_count: 1,
			state_table: RefCell::new(StateTable { uniform: Some(ImageState::Acquired), state_list: Vec::new() }),
			last_use_serial: Rc::new(Cell::new(0)),
			main_use_serial: Cell::new(0),
			graveyard: self.graveyard.clone(),
		})
	}

	//==============================================================================
	/// 보기 하나 짓기.
	//==============================================================================
	fn create_view(&mut self, resource: &TextureResource, view_type: vk::ImageViewType, aspects: vk::ImageAspectFlags, selection: Subresources, components: vk::ComponentMapping) -> Result<Rc<ImageView>, String> {
		let range = vk::ImageSubresourceRange { aspect_mask: aspects, base_mip_level: selection.first_level, level_count: selection.level_count, base_array_layer: selection.first_slice, layer_count: selection.slice_count };
		let information = vk::ImageViewCreateInfo::default().image(resource.image).view_type(view_type).format(resource.format).components(components).subresource_range(range);
		// SAFETY: 이 이미지의 단계와 층 안이다.
		let view = explain("이미지의 보기 짓기", unsafe { self.gpu.device.create_image_view(&information, None) })?;
		Ok(Rc::new(ImageView { view, number: self.create_number(), last_use_serial: resource.last_use_serial.clone(), graveyard: self.graveyard.clone() }))
	}

	//==============================================================================
	/// 셰이더에 걸 보기 짓기.
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 형식.
	/// - `shape`: 꼴.
	/// - `selection`: 읽을 단계와 층.
	//==============================================================================
	pub(crate) fn create_sampled_view(&mut self, resource: &TextureResource, format: TextureFormat, shape: TextureShape, selection: Subresources) -> Result<Rc<ImageView>, String> {
		let view_type = match shape {
			TextureShape::Flat => vk::ImageViewType::TYPE_2D,
			TextureShape::Cube => vk::ImageViewType::CUBE,
			TextureShape::Array(_) => vk::ImageViewType::TYPE_2D_ARRAY,
			TextureShape::Volume(_) => vk::ImageViewType::TYPE_3D,
		};
		let aspects = if format.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
		self.create_view(resource, view_type, aspects, selection, read_component_mapping(is_alpha_ignored(format)))
	}

	//==============================================================================
	/// 한 장을 읽는 보기 짓기. (장치가 네모를 그릴 때 읽는다)
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 형식.
	/// - `selection`: 단계 하나와 층 하나.
	/// - `is_stencil`: 스텐실의 면을 읽는지.
	//==============================================================================
	pub(crate) fn create_plane_view(&mut self, resource: &TextureResource, format: TextureFormat, selection: Subresources, is_stencil: bool) -> Result<Rc<ImageView>, String> {
		let aspects = match (format.is_depth(), is_stencil) {
			(true, true) => vk::ImageAspectFlags::STENCIL,
			(true, false) => vk::ImageAspectFlags::DEPTH,
			(false, _) => vk::ImageAspectFlags::COLOR,
		};
		self.create_view(resource, vk::ImageViewType::TYPE_2D, aspects, selection, read_component_mapping(is_alpha_ignored(format)))
	}

	//==============================================================================
	/// 판에 붙은 것 짓기. (붙일 수 없는 텍스처면 보기가 없고, 옮기고 읽는 데만 쓴다)
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 형식.
	/// - `size`: 그 장의 크기.
	/// - `sample_count`: 표본 수.
	/// - `level`, `slice`, `volume_plane`: 단계와 층과 3D 의 깊이.
	/// - `is_target`: 판에 붙일 수 있게 지은 것인지.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn create_attachment(&mut self, resource: &Rc<TextureResource>, format: TextureFormat, size: [u32; 2], sample_count: u32, level: u32, slice: u32, volume_plane: Option<u32>, is_target: bool) -> Result<TargetAttachment, String> {
		let mut attachment = TargetAttachment { view: None, resource: resource.clone(), format, size, sample_count, level, slice, depth_plane: volume_plane.unwrap_or(0), is_volume: volume_plane.is_some() };
		if is_target && (volume_plane.is_none() || self.gpu.features.has_volume_targets) {
			// 3D 의 깊이는 그릴 때 층의 번호로 고른다.
			let selection = Subresources::new_single(level, volume_plane.unwrap_or(slice));
			attachment.view = Some(self.create_view(resource, vk::ImageViewType::TYPE_2D, read_aspects(format), selection, vk::ComponentMapping::default())?);
		}
		Ok(attachment)
	}

	//==============================================================================
	/// 값에 맞는 샘플러. (없으면 짓는다)
	/// - 이방성은 늘릴 때와 줄일 때가 모두 선형일 때만 건다. (DirectX 12 의 장치와 같다)
	//==============================================================================
	pub(crate) fn find_sampler(&mut self, sampler: &SamplerDescriptor) -> Result<Rc<Sampler>, String> {
		let maximum_anisotropy = self.gpu.features.maximum_anisotropy.unwrap_or(1.0).min(16.0);
		let is_all_linear = sampler.is_magnify_linear && sampler.is_minify_linear;
		let key = SamplerKey {
			is_magnify_linear: sampler.is_magnify_linear,
			is_minify_linear: sampler.is_minify_linear,
			mipmap: sampler.mipmap,
			wrap: sampler.wrap,
			compare: sampler.compare,
			anisotropy: if is_all_linear { sampler.maximum_anisotropy.clamp(1.0, maximum_anisotropy.max(1.0)) as u8 } else { 1 },
			lod_range_bits: sampler.lod_range.map(|lod| lod.max(0.0).to_bits()),
		};
		if let Some(sampler) = self.sampler_table.get(&key) {
			return Ok(sampler.clone());
		}
		let read_filter = |is_linear: bool| if is_linear { vk::Filter::LINEAR } else { vk::Filter::NEAREST };
		let read_wrap = |wrap: WrapMode| match wrap {
			WrapMode::ClampToEdge => vk::SamplerAddressMode::CLAMP_TO_EDGE,
			WrapMode::Repeat => vk::SamplerAddressMode::REPEAT,
			WrapMode::MirroredRepeat => vk::SamplerAddressMode::MIRRORED_REPEAT,
		};
		let [minimum_lod, maximum_lod] = if key.mipmap == MipmapFilter::None { [0.0, UNMIPPED_MAXIMUM_LOD] } else { key.lod_range_bits.map(f32::from_bits) };
		let information = vk::SamplerCreateInfo::default()
			.mag_filter(read_filter(key.is_magnify_linear))
			.min_filter(read_filter(key.is_minify_linear))
			.mipmap_mode(if key.mipmap == MipmapFilter::Linear { vk::SamplerMipmapMode::LINEAR } else { vk::SamplerMipmapMode::NEAREST })
			.address_mode_u(read_wrap(key.wrap[0]))
			.address_mode_v(read_wrap(key.wrap[1]))
			.address_mode_w(read_wrap(key.wrap[2]))
			.anisotropy_enable(key.anisotropy > 1)
			.max_anisotropy(f32::from(key.anisotropy))
			.compare_enable(key.compare.is_some())
			.compare_op(key.compare.map_or(vk::CompareOp::NEVER, read_compare_function))
			.min_lod(minimum_lod)
			.max_lod(maximum_lod.max(minimum_lod));
		// SAFETY: 이 장치의 샘플러다.
		let sampler = explain("샘플러 짓기", unsafe { self.gpu.device.create_sampler(&information, None) })?;
		let sampler = Rc::new(Sampler { sampler, number: self.create_number() });
		self.sampler_table.insert(key, sampler.clone());
		Ok(sampler)
	}
}

impl Drop for TextureBuilder {
	//==============================================================================
	/// 버리기. (GPU 가 쉬고 있을 때, 샘플러는 이 표가 끝까지 든다)
	//==============================================================================
	fn drop(&mut self) {
		for sampler in self.sampler_table.values() {
			// SAFETY: 이 장치의 샘플러를 한 번 버린다.
			unsafe {
				self.gpu.device.destroy_sampler(sampler.sampler, None);
			}
		}
	}
}

/// 텍스처 하나의 기억.
pub(crate) struct TextureRecord {
	pub(crate) label: String,
	/// 셰이더에 거는 보기와 그것이 읽는 하위 자원.
	pub(crate) sampled_view: Rc<ImageView>,
	pub(crate) sampled_selection: Subresources,
	/// 앞서 지은 보기. (밉 단계의 처음과 수마다)
	view_list: Vec<([u32; 2], Rc<ImageView>)>,
	pub(crate) resource: Rc<TextureResource>,
	pub(crate) format: TextureFormat,
	pub(crate) shape: TextureShape,
	pub(crate) size: [u32; 2],
	pub(crate) level_count: u32,
	/// 판에 붙일 수 있게 지었는지.
	pub(crate) is_target: bool,
	pub(crate) sampler: SamplerDescriptor,
	/// 텍스처에 붙은 샘플러.
	pub(crate) sampler_state: Rc<Sampler>,
	/// 이 묶음에서 옮겨 쓴 네모와 그 차례. (겹쳐 쓰는 옮기기의 차례를 지키는 데 쓴다)
	written_region_list: RefCell<(u64, Vec<TextureRegion>)>,
}

//==============================================================================
/// 밉 단계 하나의 크기.
//==============================================================================
pub(crate) fn read_level_size(size: [u32; 2], level: u32) -> [u32; 2] {
	size.map(|length| (length >> level).max(1))
}

//==============================================================================
/// 밉 단계 하나의 장 수. (큐브는 면, 배열은 층, 3D 는 그 단계의 깊이)
//==============================================================================
pub(crate) fn read_layer_count(shape: TextureShape, level: u32) -> u32 {
	match shape {
		TextureShape::Flat => 1,
		TextureShape::Cube => 6,
		TextureShape::Array(layer_count) => layer_count,
		TextureShape::Volume(depth) => (depth >> level).max(1),
	}
}

//==============================================================================
/// 지을 텍스처의 값이 이 장치에 맞는지.
//==============================================================================
fn check_descriptor(descriptor: &TextureDescriptor, limits: &DeviceLimits, is_known_format: bool) -> Result<(), String> {
	if descriptor.sample_count > 1 {
		return Err(format!("GraphicsDevice::create_texture: '{}' 은 표본이 {} 개인 판이라 텍스처로 짓지 않습니다. GraphicsDevice::create_surface 로 짓습니다.", descriptor.label, descriptor.sample_count));
	}
	if !is_known_format {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 형식 {:?} 은 'vulkan' 장치에 없습니다.", descriptor.label, descriptor.format));
	}
	let (maximum_size, maximum_layer_count) = match descriptor.shape {
		TextureShape::Flat => (limits.maximum_texture_size, 1),
		TextureShape::Cube => (limits.maximum_cube_size, 6),
		TextureShape::Array(_) => (limits.maximum_texture_size, limits.maximum_array_layers),
		TextureShape::Volume(_) => (limits.maximum_volume_size, limits.maximum_volume_size),
	};
	let layer_count = read_layer_count(descriptor.shape, 0);
	if descriptor.size.iter().any(|length| *length > maximum_size) || layer_count > maximum_layer_count {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 크기 {} x {} x {} 은 'vulkan' 장치의 한도({} x {} x {})를 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], layer_count, maximum_size, maximum_size, maximum_layer_count));
	}
	let Some(initial_data) = descriptor.initial_data else {
		return Ok(());
	};
	let level_image_count = if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
	for (image_index, image_bytes) in initial_data.image_list.iter().enumerate() {
		let level = image_index as u32 / level_image_count;
		let [width, height] = read_level_size(descriptor.size, level);
		let depth = if level_image_count == 6 { 1 } else { read_layer_count(descriptor.shape, level) };
		let byte_count = initial_data.format.compute_row_byte_count(width) * initial_data.format.compute_row_count(height) * depth as usize;
		if image_bytes.len() < byte_count {
			return Err(format!("GraphicsDevice::create_texture: '{}' 의 {} 단계 바이트가 모자랍니다. ({} x {} x {} 에 {} 바이트, 받은 것 {} 바이트)", descriptor.label, level, width, height, depth, byte_count, image_bytes.len()));
		}
	}
	Ok(())
}

impl TextureRecord {
	//==============================================================================
	/// 텍스처 짓기. (바이트는 부르는 쪽이 올린다)
	//==============================================================================
	pub(crate) fn new(builder: &mut TextureBuilder, descriptor: &TextureDescriptor, limits: &DeviceLimits) -> Result<TextureRecord, String> {
		let is_known_format = read_support(&builder.gpu.instance, builder.gpu.physical_device, &builder.gpu.formats, descriptor.format).is_sampled;
		check_descriptor(descriptor, limits, is_known_format)?;
		let is_compressed = matches!(descriptor.format, TextureFormat::Compressed(_, _));
		let maximum_length = descriptor.size[0].max(descriptor.size[1]).max(if let TextureShape::Volume(depth) = descriptor.shape { depth } else { 1 }).max(1);
		let level_count = descriptor.level_count.clamp(1, 32 - maximum_length.leading_zeros());
		let is_target_wanted = !is_compressed && (descriptor.usage.is_render_target || descriptor.usage.is_copied || level_count > 1 || descriptor.format.is_depth());
		let is_target = is_target_wanted && builder.is_target_format(descriptor.format);
		let resource = builder.create_resource(descriptor.label, &ResourcePlan { format: descriptor.format, shape: descriptor.shape, size: descriptor.size, level_count, sample_count: 1, is_target, own_format: None })?;
		let selection = resource.select_all();
		let sampled_view = builder.create_sampled_view(&resource, descriptor.format, descriptor.shape, selection)?;
		let mut record = TextureRecord {
			label: String::from(descriptor.label),
			view_list: vec![([0, level_count], sampled_view.clone())],
			sampled_view,
			sampled_selection: selection,
			resource,
			format: descriptor.format,
			shape: descriptor.shape,
			size: descriptor.size.map(|length| length.max(1)),
			level_count,
			is_target,
			sampler: descriptor.sampler,
			sampler_state: builder.find_sampler(&descriptor.sampler)?,
			written_region_list: RefCell::default(),
		};
		record.select_view(builder, descriptor.sampler.level_range)?;
		Ok(record)
	}

	//==============================================================================
	/// 붙은 샘플러 바꾸기.
	//==============================================================================
	pub(crate) fn set_sampler(&mut self, builder: &mut TextureBuilder, sampler: &SamplerDescriptor) -> Result<(), String> {
		self.sampler_state = builder.find_sampler(sampler)?;
		if self.sampler.level_range != sampler.level_range {
			self.select_view(builder, sampler.level_range)?;
		}
		self.sampler = *sampler;
		Ok(())
	}

	//==============================================================================
	/// 읽을 단계에 맞는 보기 고르기. (없으면 짓는다)
	//==============================================================================
	fn select_view(&mut self, builder: &mut TextureBuilder, level_range: [u8; 2]) -> Result<(), String> {
		let last_level = self.level_count - 1;
		let first = u32::from(level_range[0]).min(last_level);
		let count = u32::from(level_range[1]).min(last_level).max(first) - first + 1;
		let selection = Subresources { first_level: first, level_count: count, ..self.resource.select_all() };
		let view = match self.view_list.iter().find(|(range, _)| *range == [first, count]) {
			Some((_, view)) => {
				view.clone()
			}
			None => {
				let view = builder.create_sampled_view(&self.resource, self.format, self.shape, selection)?;
				self.view_list.push(([first, count], view.clone()));
				view
			}
		};
		self.sampled_view = view;
		self.sampled_selection = selection;
		Ok(())
	}

	//==============================================================================
	/// 이 묶음에서 앞서 옮겨 쓴 네모와 겹치는지. (겹치면 장벽으로 차례를 지킨다) 새 네모를 적어 둔다.
	//==============================================================================
	pub(crate) fn remember_write(&self, serial: u64, region: &TextureRegion) -> bool {
		let (known_serial, region_list) = &mut *self.written_region_list.borrow_mut();
		if *known_serial != serial {
			*known_serial = serial;
			region_list.clear();
			region_list.push(*region);
			// 앞 묶음이 남긴 옮기기와도 차례를 지킨다.
			return true;
		}
		let is_overlapped = region_list.len() >= 16 || region_list.iter().any(|written| {
			written.level == region.level && written.layer == region.layer && (0..2).all(|axis| written.origin[axis] < region.origin[axis] + region.size[axis] && region.origin[axis] < written.origin[axis] + written.size[axis])
		});
		if is_overlapped {
			region_list.clear();
		}
		region_list.push(*region);
		is_overlapped
	}
}

/// 표면 하나의 기억.
pub(crate) struct SurfaceRecord {
	pub(crate) attachment: TargetAttachment,
}

impl SurfaceRecord {
	//==============================================================================
	/// 표면 짓기. (표본 수는 이 GPU 가 받는 수 가운데 청한 것 이상)
	//==============================================================================
	pub(crate) fn new(builder: &mut TextureBuilder, descriptor: &SurfaceDescriptor, limits: &DeviceLimits) -> Result<SurfaceRecord, String> {
		let format = builder.gpu.formats.find(descriptor.format).filter(|_| builder.is_target_format(descriptor.format)).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 형식 {:?} 은 표면으로 짓지 못합니다.", descriptor.label, descriptor.format))?;
		if descriptor.size.iter().any(|length| *length > limits.maximum_texture_size) {
			return Err(format!("GraphicsDevice::create_surface: '{}' 의 크기 {} x {} 은 'vulkan' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], limits.maximum_texture_size));
		}
		let supports = |sample_count: u32| sample_count == 1 || sample_count.is_power_of_two() && supports_sample_count(&builder.gpu.instance, builder.gpu.physical_device, format, descriptor.format.is_depth(), sample_count);
		let sample_count = (descriptor.sample_count.max(1)..=limits.maximum_sample_count.max(1)).find(|sample_count| supports(*sample_count)).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 표본 수 {} 은 'vulkan' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.sample_count, limits.maximum_sample_count))?;
		let size = descriptor.size.map(|length| length.max(1));
		let resource = builder.create_resource(descriptor.label, &ResourcePlan { format: descriptor.format, shape: TextureShape::Flat, size, level_count: 1, sample_count, is_target: true, own_format: None })?;
		Ok(SurfaceRecord { attachment: builder.create_attachment(&resource, descriptor.format, size, sample_count, 0, 0, None, true)? })
	}
}

/// 판에 붙은 것 하나. (이미지를 쥔다, 엔진이 그 텍스처를 지워도 판이 살아 있으면 남는다)
#[derive(Clone)]
pub(crate) struct TargetAttachment {
	/// 판에 쓰는 보기. (판에 붙일 수 없게 지은 텍스처면 None)
	pub(crate) view: Option<Rc<ImageView>>,
	pub(crate) resource: Rc<TextureResource>,
	pub(crate) format: TextureFormat,
	/// 이 장의 가로와 세로.
	pub(crate) size: [u32; 2],
	pub(crate) sample_count: u32,
	pub(crate) level: u32,
	/// 큐브의 면이나 배열의 층.
	pub(crate) slice: u32,
	/// 3D 의 깊이.
	pub(crate) depth_plane: u32,
	pub(crate) is_volume: bool,
}

impl TargetAttachment {
	//==============================================================================
	/// 이 장의 하위 자원.
	//==============================================================================
	pub(crate) const fn select(&self) -> Subresources {
		Subresources::new_single(self.level, self.slice)
	}

	//==============================================================================
	/// 옮기는 명령이 보는 자리. (면을 골라)
	//==============================================================================
	pub(crate) const fn read_layers(&self, aspects: vk::ImageAspectFlags) -> vk::ImageSubresourceLayers {
		vk::ImageSubresourceLayers { aspect_mask: aspects, mip_level: self.level, base_array_layer: self.slice, layer_count: 1 }
	}
}
