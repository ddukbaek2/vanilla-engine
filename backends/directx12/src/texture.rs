//==============================================================================
//! 텍스처와 샘플러와 표면과 렌더 판.
//! - 텍스처와 표면은 모두 GPU 만 보는 힙(DEFAULT)에 둔다. 올리기와 읽기는 버퍼를 거친다.
//! - 자원의 상태는 하위 자원(밉 단계, 층, 깊이와 스텐실의 면)마다 센다. 모두 같을 때가 대부분이라 그때는 하나로 든다. 옮기는 것은 commands.rs 가 한다.
//! - 셰이더에는 보기(SRV)를 건다. 읽을 밉 단계의 범위(level_range)와, 세 채널 형식의 알파 1 이 보기에 들어 있다.
//! - 압축하지 않았고 밉 단계가 둘 이상인 텍스처는 모두 그릴 수 있게 짓는다. (밉맵을 그려서 짓는다)
//==============================================================================
use crate::descriptors::{Descriptor, DescriptorPool};
use crate::format::{find_format_set, read_compare_function, supports_sample_count, FormatSet};
use crate::memory::{Graveyard, HeapLease, Retired, TextureArena};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla::graphicsdevice::{DeviceLimits, MipmapFilter, SamplerDescriptor, SurfaceDescriptor, TextureDescriptor, TextureFormat, TextureHandle, TextureRegion, TextureShape, WrapMode};
use vanilla_backendshared::is_alpha_ignored;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// 하위 자원들. (밉 단계의 처음과 수, 층의 처음과 수. 깊이와 스텐실의 면은 늘 함께 센다)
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

/// 하위 자원마다의 상태.
pub(crate) struct StateTable {
	/// 모두 같으면 그 상태.
	pub(crate) uniform: Option<D3D12_RESOURCE_STATES>,
	/// 하나하나의 상태. (uniform 이 None 일 때만 뜻이 있다)
	pub(crate) state_list: Vec<D3D12_RESOURCE_STATES>,
}

/// 텍스처 자원 하나. (여러 판과 기억이 나눠 쥔다, 마지막으로 놓이면 GPU 가 다 쓴 뒤에 메모리가 빈다)
pub(crate) struct TextureResource {
	resource: ID3D12Resource,
	lease: Cell<Option<HeapLease>>,
	is_placed: bool,
	level_count: u32,
	slice_count: u32,
	plane_count: u32,
	pub(crate) state_table: RefCell<StateTable>,
	/// 마지막으로 쓴 차례. (앞 명령까지, 메모리를 놓는 때)
	pub(crate) last_use_serial: Cell<u64>,
	/// 본 명령이 마지막으로 쓴 차례. (올리기를 앞 명령에 적어도 되는지)
	pub(crate) main_use_serial: Cell<u64>,
	graveyard: Rc<Graveyard>,
}

impl TextureResource {
	//==============================================================================
	/// 자원.
	//==============================================================================
	#[inline]
	pub(crate) fn get_resource(&self) -> &ID3D12Resource {
		&self.resource
	}

	//==============================================================================
	/// 큰 힙의 한 자리를 받은 것인지.
	//==============================================================================
	pub(crate) fn is_placed(&self) -> bool {
		self.is_placed
	}

	//==============================================================================
	/// 면의 수. (스텐실이 붙은 깊이는 둘)
	//==============================================================================
	pub(crate) fn plane_count(&self) -> u32 {
		self.plane_count
	}

	//==============================================================================
	/// 하위 자원의 수.
	//==============================================================================
	pub(crate) fn count_subresources(&self) -> u32 {
		self.level_count * self.slice_count * self.plane_count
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
	/// 고른 하위 자원의 번호들. (면마다, 층마다, 단계마다)
	//==============================================================================
	pub(crate) fn list_subresources(&self, selection: Subresources) -> impl Iterator<Item = u32> + '_ {
		(0..self.plane_count).flat_map(move |plane| (selection.first_slice..selection.first_slice + selection.slice_count).flat_map(move |slice| (selection.first_level..selection.first_level + selection.level_count).map(move |level| self.read_subresource(level, slice, plane))))
	}

	//==============================================================================
	/// 하위 자원 하나의 번호.
	//==============================================================================
	pub(crate) fn read_subresource(&self, level: u32, slice: u32, plane: u32) -> u32 {
		level + (slice + plane * self.slice_count) * self.level_count
	}
}

impl Drop for TextureResource {
	//==============================================================================
	/// 버리기. (GPU 가 다 쓴 뒤에 놓는다)
	//==============================================================================
	fn drop(&mut self) {
		self.graveyard.bury(self.last_use_serial.get(), Retired::Resource(self.resource.clone(), self.lease.take()));
	}
}

/// 읽을 면.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aspect {
	/// 색이나 깊이.
	Main,
	/// 스텐실. (값은 둘째 성분에 있다)
	Stencil,
}

/// 텍스처의 자원과 보기를 짓는 것.
pub(crate) struct TextureBuilder {
	device: ID3D12Device,
	pub(crate) arena: TextureArena,
	view_pool: DescriptorPool,
	target_pool: DescriptorPool,
	depth_pool: DescriptorPool,
	sampler_pool: DescriptorPool,
	sampler_table: HashMap<SamplerKey, Rc<Descriptor>>,
	graveyard: Rc<Graveyard>,
	has_unaligned_block_texture: bool,
}

/// 지을 자원.
#[derive(Clone, Copy)]
pub(crate) struct ResourcePlan {
	pub(crate) format: TextureFormat,
	pub(crate) shape: TextureShape,
	pub(crate) size: [u32; 2],
	pub(crate) level_count: u32,
	pub(crate) sample_count: u32,
	/// 색 판이나 깊이 판에 붙일 수 있게.
	pub(crate) is_target: bool,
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

/// 밉맵을 읽지 않는 샘플러의 가장 큰 단계 값. (가장 가까운 단계는 0 인 채로 줄이는 거르기가 골라지게 0 보다 크게 둔다)
const UNMIPPED_MAXIMUM_LOD: f32 = 0.25;

//==============================================================================
/// 보기의 성분 고르기. (알파를 1 로 읽을지)
//==============================================================================
const fn read_component_mapping(is_opaque: bool) -> u32 {
	let alpha = if is_opaque { D3D12_SHADER_COMPONENT_MAPPING_FORCE_VALUE_1.0 as u32 } else { 3 };
	1 << 3 | 2 << 6 | alpha << 9 | 1 << 12
}

//==============================================================================
/// 꼴과 읽을 하위 자원의 서술자. (형식과 성분은 부르는 쪽이 채운다)
//==============================================================================
fn describe_view(shape: TextureShape, selection: Subresources) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
	let Subresources { first_level: most_detailed_level, level_count, first_slice, slice_count } = selection;
	let (dimension, anonymous) = match shape {
		TextureShape::Flat => (D3D12_SRV_DIMENSION_TEXTURE2D, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: most_detailed_level, MipLevels: level_count, PlaneSlice: 0, ResourceMinLODClamp: 0.0 } }),
		TextureShape::Cube => (D3D12_SRV_DIMENSION_TEXTURECUBE, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { TextureCube: D3D12_TEXCUBE_SRV { MostDetailedMip: most_detailed_level, MipLevels: level_count, ResourceMinLODClamp: 0.0 } }),
		TextureShape::Array(_) => (D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_SRV { MostDetailedMip: most_detailed_level, MipLevels: level_count, FirstArraySlice: first_slice, ArraySize: slice_count, PlaneSlice: 0, ResourceMinLODClamp: 0.0 } }),
		TextureShape::Volume(_) => (D3D12_SRV_DIMENSION_TEXTURE3D, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_SRV { MostDetailedMip: most_detailed_level, MipLevels: level_count, ResourceMinLODClamp: 0.0 } }),
	};
	D3D12_SHADER_RESOURCE_VIEW_DESC { ViewDimension: dimension, Anonymous: anonymous, ..Default::default() }
}

impl TextureBuilder {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device, graveyard: Rc<Graveyard>) -> TextureBuilder {
		let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS8::default();
		// SAFETY: 물음의 구조체와 크기가 맞다. (모르는 물음이면 실패한다)
		let result = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS8, (&raw mut options).cast(), std::mem::size_of_val(&options) as u32) };
		TextureBuilder {
			arena: TextureArena::new(device.clone()),
			view_pool: DescriptorPool::new(device.clone(), D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
			target_pool: DescriptorPool::new(device.clone(), D3D12_DESCRIPTOR_HEAP_TYPE_RTV),
			depth_pool: DescriptorPool::new(device.clone(), D3D12_DESCRIPTOR_HEAP_TYPE_DSV),
			sampler_pool: DescriptorPool::new(device.clone(), D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER),
			sampler_table: HashMap::new(),
			graveyard,
			has_unaligned_block_texture: result.is_ok() && options.UnalignedBlockTexturesSupported.as_bool(),
			device: device.clone(),
		}
	}

	//==============================================================================
	/// 자원 짓기. (색 판은 RENDER_TARGET, 깊이 판은 DEPTH_WRITE, 나머지는 COPY_DEST 상태로 시작한다)
	//==============================================================================
	pub(crate) fn create_resource(&mut self, label: &str, plan: &ResourcePlan) -> Result<Rc<TextureResource>, String> {
		self.create_formatted_resource(label, plan, None)
	}

	//==============================================================================
	/// 부호 있는 네 정수의 자원 짓기. (엔진의 형식에는 없는 것이라 계획은 부호 없는 Rgba16Uint 로 적는다, create_signed_view 로 읽는다)
	/// - 바이트는 부호 없는 형식으로 옮긴다. 비트의 배치가 같은 형식끼리는 그대로 옮겨진다.
	//==============================================================================
	pub(crate) fn create_signed_resource(&mut self, label: &str, plan: &ResourcePlan) -> Result<Rc<TextureResource>, String> {
		self.create_formatted_resource(label, plan, Some(DXGI_FORMAT_R16G16B16A16_SINT))
	}

	//==============================================================================
	/// 자원 짓기. (자원의 형식을 주지 않으면 계획의 형식의 것)
	//==============================================================================
	fn create_formatted_resource(&mut self, label: &str, plan: &ResourcePlan, resource_format: Option<DXGI_FORMAT>) -> Result<Rc<TextureResource>, String> {
		let format_set = find_format_set(plan.format).ok_or_else(|| format!("DirectX 12 장치: '{}' 의 형식 {:?} 이 없습니다.", label, plan.format))?;
		let slice_count = match plan.shape {
			TextureShape::Flat => 1,
			TextureShape::Cube => 6,
			TextureShape::Array(layer_count) => layer_count.max(1),
			TextureShape::Volume(_) => 1,
		};
		let (dimension, depth_or_array_size) = match plan.shape {
			TextureShape::Volume(depth) => (D3D12_RESOURCE_DIMENSION_TEXTURE3D, depth.max(1)),
			_ => (D3D12_RESOURCE_DIMENSION_TEXTURE2D, slice_count),
		};
		let (flags, state) = match (plan.is_target, plan.format.is_depth()) {
			(true, true) => (D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE),
			(true, false) => (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET),
			(false, _) => (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST),
		};
		let description = D3D12_RESOURCE_DESC {
			Dimension: dimension,
			Alignment: 0,
			Width: u64::from(plan.size[0].max(1)),
			Height: plan.size[1].max(1),
			DepthOrArraySize: depth_or_array_size as u16,
			MipLevels: plan.level_count as u16,
			Format: resource_format.unwrap_or(format_set.resource),
			SampleDesc: DXGI_SAMPLE_DESC { Count: plan.sample_count.max(1), Quality: 0 },
			Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
			Flags: flags,
		};
		// 자주 비우는 값. (다른 값으로 비워도 되고 느릴 수만 있다)
		let clear_value = plan.is_target.then(|| D3D12_CLEAR_VALUE { Format: format_set.target, Anonymous: if plan.format.is_depth() { D3D12_CLEAR_VALUE_0 { DepthStencil: D3D12_DEPTH_STENCIL_VALUE { Depth: 1.0, Stencil: 0 } } } else { D3D12_CLEAR_VALUE_0 { Color: [0.0; 4] } } });
		let (resource, lease) = self.arena.create(label, &description, plan.format.read_block_size(), state, clear_value.as_ref())?;
		Ok(Rc::new(TextureResource {
			resource,
			is_placed: lease.is_some(),
			lease: Cell::new(lease),
			level_count: plan.level_count,
			slice_count,
			plane_count: if plan.format.has_stencil() { 2 } else { 1 },
			state_table: RefCell::new(StateTable { uniform: Some(state), state_list: Vec::new() }),
			last_use_serial: Cell::new(0),
			main_use_serial: Cell::new(0),
			graveyard: self.graveyard.clone(),
		}))
	}

	//==============================================================================
	/// 밖에서 지은 자원을 받아 쥐기. (스왑체인의 버퍼, 색 한 장이고 지금 COMMON 상태인 것)
	//==============================================================================
	pub(crate) fn adopt_resource(&self, resource: ID3D12Resource) -> Rc<TextureResource> {
		Rc::new(TextureResource {
			resource,
			is_placed: false,
			lease: Cell::new(None),
			level_count: 1,
			slice_count: 1,
			plane_count: 1,
			state_table: RefCell::new(StateTable { uniform: Some(D3D12_RESOURCE_STATE_COMMON), state_list: Vec::new() }),
			last_use_serial: Cell::new(0),
			main_use_serial: Cell::new(0),
			graveyard: self.graveyard.clone(),
		})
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
	pub(crate) fn create_sampled_view(&mut self, resource: &TextureResource, format: TextureFormat, shape: TextureShape, selection: Subresources) -> Result<Rc<Descriptor>, String> {
		let format_set = find_format_set(format).ok_or_else(|| format!("DirectX 12 장치: 형식 {:?} 이 없습니다.", format))?;
		self.write_view(resource, D3D12_SHADER_RESOURCE_VIEW_DESC { Format: format_set.sampled, Shader4ComponentMapping: read_component_mapping(is_alpha_ignored(format)), ..describe_view(shape, selection) })
	}

	//==============================================================================
	/// create_signed_resource 로 지은 텍스처를 읽는 보기 짓기. (부호 있는 정수의 샘플러에 거는 빈 텍스처)
	//==============================================================================
	pub(crate) fn create_signed_view(&mut self, resource: &TextureResource, shape: TextureShape, selection: Subresources) -> Result<Rc<Descriptor>, String> {
		let description = D3D12_SHADER_RESOURCE_VIEW_DESC { Format: DXGI_FORMAT_R16G16B16A16_SINT, ..describe_view(shape, selection) };
		self.write_view(resource, D3D12_SHADER_RESOURCE_VIEW_DESC { Shader4ComponentMapping: read_component_mapping(false), ..description })
	}

	//==============================================================================
	/// 한 장을 읽는 보기 짓기. (층 하나의 배열, 멀티샘플이면 그 꼴, 장치가 네모를 그릴 때 읽는다)
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 형식.
	/// - `level`, `slice`: 단계와 층.
	/// - `is_multisampled`: 멀티샘플인지.
	/// - `aspect`: 읽을 면.
	//==============================================================================
	pub(crate) fn create_plane_view(&mut self, resource: &TextureResource, format: TextureFormat, level: u32, slice: u32, is_multisampled: bool, aspect: Aspect) -> Result<Rc<Descriptor>, String> {
		let format_set = find_format_set(format).ok_or_else(|| format!("DirectX 12 장치: 형식 {:?} 이 없습니다.", format))?;
		let (view_format, plane_slice, mapping) = match (aspect, format.has_stencil()) {
			(Aspect::Main, _) => (format_set.sampled, 0, read_component_mapping(is_alpha_ignored(format))),
			(Aspect::Stencil, true) => (DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, 1, read_component_mapping(false)),
			// 스텐실만 따로 올린 정수 한 채널. (둘째 성분으로 읽게 옮긴다)
			(Aspect::Stencil, false) => (format_set.sampled, 0, 2 << 6 | 3 << 9 | 1 << 12),
		};
		let (dimension, anonymous) = if is_multisampled {
			(D3D12_SRV_DIMENSION_TEXTURE2DMS, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DMS: D3D12_TEX2DMS_SRV::default() })
		}
		else {
			(D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_SRV { MostDetailedMip: level, MipLevels: 1, FirstArraySlice: slice, ArraySize: 1, PlaneSlice: plane_slice, ResourceMinLODClamp: 0.0 } })
		};
		self.write_view(resource, D3D12_SHADER_RESOURCE_VIEW_DESC { Format: view_format, ViewDimension: dimension, Shader4ComponentMapping: mapping, Anonymous: anonymous })
	}

	//==============================================================================
	/// 보기 하나 적기.
	//==============================================================================
	fn write_view(&mut self, resource: &TextureResource, description: D3D12_SHADER_RESOURCE_VIEW_DESC) -> Result<Rc<Descriptor>, String> {
		// SAFETY: 서술자는 이 자원의 단계와 층 안이고, 칸은 막 받은 것이다.
		self.view_pool.create(|device, handle| unsafe { device.CreateShaderResourceView(resource.get_resource(), Some(&description), handle) })
	}

	//==============================================================================
	/// 판에 붙은 것 짓기. (붙일 수 없는 텍스처면 보기가 없고, 옮기고 읽는 데만 쓴다)
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 형식.
	/// - `size`: 그 장의 크기.
	/// - `sample_count`: 표본 수.
	/// - `level`, `slice`, `depth_plane`: 단계와 층과 3D 의 깊이.
	/// - `is_target`: 판에 붙일 수 있게 지은 것인지.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn create_attachment(&mut self, resource: &Rc<TextureResource>, format: TextureFormat, size: [u32; 2], sample_count: u32, level: u32, slice: u32, volume_plane: Option<u32>, is_target: bool) -> Result<TargetAttachment, String> {
		let mut attachment = TargetAttachment { resource: resource.clone(), handle: None, format, size, sample_count, level, slice, depth_plane: volume_plane.unwrap_or(0), is_volume: volume_plane.is_some(), view: None, read_only_view: None };
		if !is_target {
			return Ok(attachment);
		}
		let format_set: FormatSet = find_format_set(format).ok_or_else(|| format!("DirectX 12 장치: 형식 {:?} 이 없습니다.", format))?;
		if format.is_depth() {
			let describe = |flags: D3D12_DSV_FLAGS| {
				let (dimension, anonymous) = if sample_count > 1 {
					(D3D12_DSV_DIMENSION_TEXTURE2DMS, D3D12_DEPTH_STENCIL_VIEW_DESC_0::default())
				}
				else {
					(D3D12_DSV_DIMENSION_TEXTURE2DARRAY, D3D12_DEPTH_STENCIL_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_DSV { MipSlice: level, FirstArraySlice: slice, ArraySize: 1 } })
				};
				D3D12_DEPTH_STENCIL_VIEW_DESC { Format: format_set.target, ViewDimension: dimension, Flags: flags, Anonymous: anonymous }
			};
			let read_only_flags = if format.has_stencil() { D3D12_DSV_FLAG_READ_ONLY_DEPTH | D3D12_DSV_FLAG_READ_ONLY_STENCIL } else { D3D12_DSV_FLAG_READ_ONLY_DEPTH };
			// SAFETY: 서술자는 이 자원의 단계와 층 안이고, 칸은 막 받은 것이다.
			attachment.view = Some(self.depth_pool.create(|device, handle| unsafe { device.CreateDepthStencilView(resource.get_resource(), Some(&describe(D3D12_DSV_FLAG_NONE)), handle) })?);
			// SAFETY: 위와 같다.
			attachment.read_only_view = Some(self.depth_pool.create(|device, handle| unsafe { device.CreateDepthStencilView(resource.get_resource(), Some(&describe(read_only_flags)), handle) })?);
			return Ok(attachment);
		}
		let (dimension, anonymous) = match (sample_count > 1, volume_plane) {
			(true, _) => (D3D12_RTV_DIMENSION_TEXTURE2DMS, D3D12_RENDER_TARGET_VIEW_DESC_0::default()),
			(false, Some(depth_plane)) => (D3D12_RTV_DIMENSION_TEXTURE3D, D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_RTV { MipSlice: level, FirstWSlice: depth_plane, WSize: 1 } }),
			(false, None) => (D3D12_RTV_DIMENSION_TEXTURE2DARRAY, D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_RTV { MipSlice: level, FirstArraySlice: slice, ArraySize: 1, PlaneSlice: 0 } }),
		};
		let description = D3D12_RENDER_TARGET_VIEW_DESC { Format: format_set.target, ViewDimension: dimension, Anonymous: anonymous };
		// SAFETY: 위와 같다.
		attachment.view = Some(self.target_pool.create(|device, handle| unsafe { device.CreateRenderTargetView(resource.get_resource(), Some(&description), handle) })?);
		Ok(attachment)
	}

	//==============================================================================
	/// 막 지은 판을 비울 때 쓰는 보기들. (단계마다 그 단계의 모든 층을 덮는 것 하나. 명령을 적는 순간에 읽히므로 적은 뒤에 버린다)
	///
	/// # 인자
	/// - `resource`: 판에 붙일 수 있게 지은 텍스처.
	/// - `format`: 형식.
	/// - `shape`: 꼴.
	/// - `level_count`: 밉 단계 수.
	/// - `sample_count`: 표본 수.
	//==============================================================================
	pub(crate) fn create_clear_views(&mut self, resource: &TextureResource, format: TextureFormat, shape: TextureShape, level_count: u32, sample_count: u32) -> Result<Vec<Rc<Descriptor>>, String> {
		let format_set: FormatSet = find_format_set(format).ok_or_else(|| format!("DirectX 12 장치: 형식 {:?} 이 없습니다.", format))?;
		(0..level_count).map(|level| {
			let layer_count = read_layer_count(shape, level);
			if format.is_depth() {
				let (dimension, anonymous) = if sample_count > 1 {
					(D3D12_DSV_DIMENSION_TEXTURE2DMS, D3D12_DEPTH_STENCIL_VIEW_DESC_0::default())
				}
				else {
					(D3D12_DSV_DIMENSION_TEXTURE2DARRAY, D3D12_DEPTH_STENCIL_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_DSV { MipSlice: level, FirstArraySlice: 0, ArraySize: layer_count } })
				};
				let description = D3D12_DEPTH_STENCIL_VIEW_DESC { Format: format_set.target, ViewDimension: dimension, Flags: D3D12_DSV_FLAG_NONE, Anonymous: anonymous };
				// SAFETY: 서술자는 이 자원의 단계와 층 안이고, 칸은 막 받은 것이다.
				return self.depth_pool.create(|device, handle| unsafe { device.CreateDepthStencilView(resource.get_resource(), Some(&description), handle) });
			}
			let (dimension, anonymous) = match (sample_count > 1, shape) {
				(true, _) => (D3D12_RTV_DIMENSION_TEXTURE2DMS, D3D12_RENDER_TARGET_VIEW_DESC_0::default()),
				(false, TextureShape::Volume(_)) => (D3D12_RTV_DIMENSION_TEXTURE3D, D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_RTV { MipSlice: level, FirstWSlice: 0, WSize: layer_count } }),
				(false, _) => (D3D12_RTV_DIMENSION_TEXTURE2DARRAY, D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_RTV { MipSlice: level, FirstArraySlice: 0, ArraySize: layer_count, PlaneSlice: 0 } }),
			};
			let description = D3D12_RENDER_TARGET_VIEW_DESC { Format: format_set.target, ViewDimension: dimension, Anonymous: anonymous };
			// SAFETY: 위와 같다.
			self.target_pool.create(|device, handle| unsafe { device.CreateRenderTargetView(resource.get_resource(), Some(&description), handle) })
		}).collect()
	}

	//==============================================================================
	/// 붙은 것이 없는 색 판 자리에 거는 빈 보기.
	//==============================================================================
	pub(crate) fn create_empty_target_view(&mut self) -> Result<Rc<Descriptor>, String> {
		let description = D3D12_RENDER_TARGET_VIEW_DESC { Format: DXGI_FORMAT_R8G8B8A8_UNORM, ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
		// SAFETY: 자원이 없는 보기는 형식과 꼴을 주면 지을 수 있다.
		self.target_pool.create(|device, handle| unsafe { device.CreateRenderTargetView(None, Some(&description), handle) })
	}

	//==============================================================================
	/// 값에 맞는 샘플러. (없으면 짓는다)
	/// - 이방성은 늘릴 때와 줄일 때가 모두 선형일 때만 건다. (Direct3D 의 이방성은 셋을 모두 선형으로 거른다)
	//==============================================================================
	pub(crate) fn find_sampler(&mut self, sampler: &SamplerDescriptor) -> Result<Rc<Descriptor>, String> {
		let key = SamplerKey {
			is_magnify_linear: sampler.is_magnify_linear,
			is_minify_linear: sampler.is_minify_linear,
			mipmap: sampler.mipmap,
			wrap: sampler.wrap,
			compare: sampler.compare,
			anisotropy: sampler.maximum_anisotropy.clamp(1.0, 16.0) as u8,
			lod_range_bits: sampler.lod_range.map(|lod| lod.max(0.0).to_bits()),
		};
		if let Some(descriptor) = self.sampler_table.get(&key) {
			return Ok(descriptor.clone());
		}
		let is_anisotropic = key.anisotropy > 1 && key.is_magnify_linear && key.is_minify_linear;
		let read_filter = |is_linear: bool| i32::from(is_linear);
		// D3D12_ENCODE_BASIC_FILTER: 비트 4 는 줄일 때, 2 는 늘릴 때, 0 은 밉, 6 은 이방성, 7 은 견주기.
		let filter = if is_anisotropic { 0x55 } else { read_filter(key.is_minify_linear) << 4 | read_filter(key.is_magnify_linear) << 2 | read_filter(key.mipmap == MipmapFilter::Linear) } | read_filter(key.compare.is_some()) << 7;
		let [minimum_lod, maximum_lod] = key.lod_range_bits.map(f32::from_bits);
		let [minimum_lod, maximum_lod] = match key.mipmap {
			MipmapFilter::None if is_anisotropic => [0.0, 0.0],
			MipmapFilter::None => [minimum_lod.min(UNMIPPED_MAXIMUM_LOD), maximum_lod.min(UNMIPPED_MAXIMUM_LOD)],
			_ => [minimum_lod, maximum_lod.max(minimum_lod)],
		};
		let [horizontal, vertical, depth] = key.wrap.map(|wrap| match wrap {
			WrapMode::ClampToEdge => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
			WrapMode::Repeat => D3D12_TEXTURE_ADDRESS_MODE_WRAP,
			WrapMode::MirroredRepeat => D3D12_TEXTURE_ADDRESS_MODE_MIRROR,
		});
		let description = D3D12_SAMPLER_DESC {
			Filter: D3D12_FILTER(filter),
			AddressU: horizontal,
			AddressV: vertical,
			AddressW: depth,
			MipLODBias: 0.0,
			MaxAnisotropy: if is_anisotropic { u32::from(key.anisotropy) } else { 1 },
			ComparisonFunc: key.compare.map_or(D3D12_COMPARISON_FUNC_NEVER, read_compare_function),
			BorderColor: [0.0; 4],
			MinLOD: minimum_lod,
			MaxLOD: maximum_lod,
		};
		// SAFETY: 서술자는 부르는 동안 살아 있고, 칸은 막 받은 것이다.
		let descriptor = self.sampler_pool.create(|device, handle| unsafe { device.CreateSampler(&description, handle) })?;
		self.sampler_table.insert(key, descriptor.clone());
		Ok(descriptor)
	}
}

/// 텍스처 하나의 기억.
pub(crate) struct TextureRecord {
	pub(crate) label: String,
	pub(crate) resource: Rc<TextureResource>,
	pub(crate) format: TextureFormat,
	pub(crate) shape: TextureShape,
	pub(crate) size: [u32; 2],
	pub(crate) level_count: u32,
	/// 판에 붙일 수 있게 지었는지.
	pub(crate) is_target: bool,
	pub(crate) sampler: SamplerDescriptor,
	/// 텍스처에 붙은 샘플러.
	pub(crate) sampler_state: Rc<Descriptor>,
	/// 셰이더에 거는 보기와 그것이 읽는 하위 자원.
	pub(crate) sampled_view: Rc<Descriptor>,
	pub(crate) sampled_selection: Subresources,
	/// 앞서 지은 보기. (밉 단계의 처음과 수마다)
	view_list: Vec<([u32; 2], Rc<Descriptor>)>,
	/// 이 묶음에서 옮겨 쓴 네모와 그 차례. (겹쳐 쓰는 옮기기의 차례를 지키는 데 쓴다)
	pub(crate) written_region_list: RefCell<(u64, Vec<TextureRegion>)>,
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
fn check_descriptor(descriptor: &TextureDescriptor, limits: &DeviceLimits, has_unaligned_block_texture: bool) -> Result<(), String> {
	if descriptor.sample_count > 1 {
		return Err(format!("GraphicsDevice::create_texture: '{}' 은 표본이 {} 개인 판이라 텍스처로 짓지 않습니다. GraphicsDevice::create_surface 로 짓습니다.", descriptor.label, descriptor.sample_count));
	}
	if find_format_set(descriptor.format).is_none() {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 형식 {:?} 은 'directx12' 장치에 없습니다.", descriptor.label, descriptor.format));
	}
	let (block_width, block_height, _) = descriptor.format.read_block_size();
	if !has_unaligned_block_texture && (descriptor.size[0] % block_width != 0 || descriptor.size[1] % block_height != 0) {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 크기 {} x {} 이 압축 블록({} x {})의 배수가 아닙니다. 이 GPU 는 그런 압축 텍스처를 받지 않습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], block_width, block_height));
	}
	let (maximum_size, maximum_layer_count) = match descriptor.shape {
		TextureShape::Flat => (limits.maximum_texture_size, 1),
		TextureShape::Cube => (limits.maximum_cube_size, 6),
		TextureShape::Array(_) => (limits.maximum_texture_size, limits.maximum_array_layers),
		TextureShape::Volume(_) => (limits.maximum_volume_size, limits.maximum_volume_size),
	};
	let layer_count = read_layer_count(descriptor.shape, 0);
	if descriptor.size.iter().any(|length| *length > maximum_size) || layer_count > maximum_layer_count {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 크기 {} x {} x {} 은 'directx12' 장치의 한도({} x {} x {})를 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], layer_count, maximum_size, maximum_size, maximum_layer_count));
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
		check_descriptor(descriptor, limits, builder.has_unaligned_block_texture)?;
		let is_compressed = matches!(descriptor.format, TextureFormat::Compressed(_, _));
		let maximum_length = descriptor.size[0].max(descriptor.size[1]).max(if let TextureShape::Volume(depth) = descriptor.shape { depth } else { 1 }).max(1);
		let level_count = descriptor.level_count.clamp(1, 32 - maximum_length.leading_zeros());
		let is_target = !is_compressed && (descriptor.usage.is_render_target || descriptor.usage.is_copied || level_count > 1 || descriptor.format.is_depth());
		let resource = builder.create_resource(descriptor.label, &ResourcePlan { format: descriptor.format, shape: descriptor.shape, size: descriptor.size, level_count, sample_count: 1, is_target })?;
		let selection = resource.select_all();
		let sampled_view = builder.create_sampled_view(&resource, descriptor.format, descriptor.shape, selection)?;
		let mut record = TextureRecord {
			label: String::from(descriptor.label),
			resource,
			format: descriptor.format,
			shape: descriptor.shape,
			size: descriptor.size.map(|length| length.max(1)),
			level_count,
			is_target,
			sampler: descriptor.sampler,
			sampler_state: builder.find_sampler(&descriptor.sampler)?,
			view_list: vec![([0, level_count], sampled_view.clone())],
			sampled_view,
			sampled_selection: selection,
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
	/// 표면 짓기. (청한 표본 수가 없으면 그보다 큰 것 가운데 가장 작은 것)
	//==============================================================================
	pub(crate) fn new(builder: &mut TextureBuilder, descriptor: &SurfaceDescriptor, limits: &DeviceLimits) -> Result<SurfaceRecord, String> {
		let format_set = find_format_set(descriptor.format).filter(|_| !matches!(descriptor.format, TextureFormat::Compressed(_, _))).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 형식 {:?} 은 표면으로 짓지 못합니다.", descriptor.label, descriptor.format))?;
		if descriptor.size.iter().any(|length| *length > limits.maximum_texture_size) {
			return Err(format!("GraphicsDevice::create_surface: '{}' 의 크기 {} x {} 은 'directx12' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], limits.maximum_texture_size));
		}
		let sample_count = (descriptor.sample_count.max(1)..=limits.maximum_sample_count.max(1)).find(|sample_count| *sample_count == 1 || supports_sample_count(&builder.device, format_set.target, *sample_count)).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 표본 수 {} 은 'directx12' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.sample_count, limits.maximum_sample_count))?;
		let size = descriptor.size.map(|length| length.max(1));
		let resource = builder.create_resource(descriptor.label, &ResourcePlan { format: descriptor.format, shape: TextureShape::Flat, size, level_count: 1, sample_count, is_target: true })?;
		Ok(SurfaceRecord { attachment: builder.create_attachment(&resource, descriptor.format, size, sample_count, 0, 0, None, true)? })
	}
}

/// 판에 붙은 것 하나. (자원을 쥔다, 엔진이 그 텍스처를 지워도 판이 살아 있으면 남는다)
#[derive(Clone)]
pub(crate) struct TargetAttachment {
	pub(crate) resource: Rc<TextureResource>,
	/// 엔진의 텍스처. (표면이나 화면이면 None)
	pub(crate) handle: Option<TextureHandle>,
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
	/// 판에 쓰는 보기. (판에 붙일 수 없게 지은 텍스처면 None)
	pub(crate) view: Option<Rc<Descriptor>>,
	/// 깊이를 읽기만 하는 보기.
	pub(crate) read_only_view: Option<Rc<Descriptor>>,
}

impl TargetAttachment {
	//==============================================================================
	/// 이 장의 하위 자원.
	//==============================================================================
	pub(crate) const fn select(&self) -> Subresources {
		Subresources::new_single(self.level, self.slice)
	}

	//==============================================================================
	/// 이 장의 하위 자원 번호. (색이나 깊이의 면)
	//==============================================================================
	pub(crate) fn read_subresource(&self) -> u32 {
		self.resource.read_subresource(self.level, self.slice, 0)
	}
}
