//==============================================================================
//! 텍스처와 샘플러와 표면과 렌더 판.
//! - 텍스처와 표면은 모두 GPU 만 보는 메모리(Private)에 둔다. 올리기와 읽기는 버퍼를 거친다.
//! - 셰이더에는 보기(view)를 건다. 읽을 밉 단계의 범위(level_range)와, 세 채널 형식의 알파 1 이 보기에 들어 있다. 둘 다 필요 없으면 텍스처 그대로다.
//! - 샘플러의 상태 객체는 값이 같으면 나눠 쓴다. (장치마다 지을 수 있는 수에 한도가 있다)
//==============================================================================
use crate::format::{find_pixel_format, read_compare_function};
use crate::memory::MetalDeviceObject;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{MTLCompareFunction, MTLDevice, MTLPixelFormat, MTLResource, MTLSamplerAddressMode, MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState, MTLStorageMode, MTLTexture, MTLTextureDescriptor, MTLTextureSwizzle, MTLTextureSwizzleChannels, MTLTextureType, MTLTextureUsage};
use std::cell::Cell;
use std::collections::HashMap;
use vanilla::graphicsdevice::{DeviceLimits, MipmapFilter, SamplerDescriptor, SurfaceDescriptor, TextureDescriptor, TextureFormat, TextureHandle, TextureShape, WrapMode};
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla_backendshared::is_alpha_ignored;

/// Metal 의 텍스처.
pub(crate) type MetalTexture = Retained<ProtocolObject<dyn MTLTexture>>;
/// Metal 의 샘플러.
pub(crate) type MetalSampler = Retained<ProtocolObject<dyn MTLSamplerState>>;

/// 샘플러 상태의 열쇠. (읽을 밉 단계의 범위는 보기의 것이라 뺀다)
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

/// 샘플러 상태의 모음.
pub(crate) struct SamplerCache {
	device: MetalDeviceObject,
	state_table: HashMap<SamplerKey, MetalSampler>,
}

impl SamplerCache {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject) -> SamplerCache {
		SamplerCache { device, state_table: HashMap::new() }
	}

	//==============================================================================
	/// 값에 맞는 상태. (없으면 짓는다)
	/// - GL 의 테두리 색은 트레이트에 없다. (WrapMode 는 셋뿐이다)
	///
	/// # 돌려줌
	/// 상태. 장치가 더 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn find(&mut self, sampler: &SamplerDescriptor) -> Result<MetalSampler, String> {
		let key = SamplerKey {
			is_magnify_linear: sampler.is_magnify_linear,
			is_minify_linear: sampler.is_minify_linear,
			mipmap: sampler.mipmap,
			wrap: sampler.wrap,
			compare: sampler.compare,
			anisotropy: sampler.maximum_anisotropy.clamp(1.0, 16.0) as u8,
			lod_range_bits: sampler.lod_range.map(|lod| lod.max(0.0).to_bits()),
		};
		if let Some(state) = self.state_table.get(&key) {
			return Ok(state.clone());
		}
		let read_filter = |is_linear: bool| if is_linear { MTLSamplerMinMagFilter::Linear } else { MTLSamplerMinMagFilter::Nearest };
		let descriptor = MTLSamplerDescriptor::new();
		descriptor.setMagFilter(read_filter(key.is_magnify_linear));
		descriptor.setMinFilter(read_filter(key.is_minify_linear));
		descriptor.setMipFilter(match key.mipmap {
			MipmapFilter::None => MTLSamplerMipFilter::NotMipmapped,
			MipmapFilter::Nearest => MTLSamplerMipFilter::Nearest,
			MipmapFilter::Linear => MTLSamplerMipFilter::Linear,
		});
		let [horizontal, vertical, depth] = key.wrap.map(|wrap| match wrap {
			WrapMode::ClampToEdge => MTLSamplerAddressMode::ClampToEdge,
			WrapMode::Repeat => MTLSamplerAddressMode::Repeat,
			WrapMode::MirroredRepeat => MTLSamplerAddressMode::MirrorRepeat,
		});
		descriptor.setSAddressMode(horizontal);
		descriptor.setTAddressMode(vertical);
		descriptor.setRAddressMode(depth);
		descriptor.setMaxAnisotropy(usize::from(key.anisotropy));
		let [minimum_lod, maximum_lod] = key.lod_range_bits.map(f32::from_bits);
		descriptor.setLodMinClamp(minimum_lod);
		descriptor.setLodMaxClamp(maximum_lod.max(minimum_lod));
		descriptor.setCompareFunction(key.compare.map_or(MTLCompareFunction::Never, read_compare_function));
		let state = self.device.newSamplerStateWithDescriptor(&descriptor).ok_or_else(|| format!("Metal 장치: 샘플러를 짓지 못했습니다. (서로 다른 샘플러 {} 개)", self.state_table.len()))?;
		self.state_table.insert(key, state.clone());
		Ok(state)
	}
}

/// 텍스처 하나의 기억.
pub(crate) struct TextureRecord {
	pub(crate) label: String,
	pub(crate) texture: MetalTexture,
	pub(crate) format: TextureFormat,
	pub(crate) shape: TextureShape,
	pub(crate) size: [u32; 2],
	pub(crate) level_count: u32,
	pub(crate) sampler: SamplerDescriptor,
	/// 텍스처에 붙은 샘플러의 상태.
	pub(crate) sampler_state: MetalSampler,
	/// 셰이더에 거는 것.
	pub(crate) sampled_view: MetalTexture,
	/// 앞서 지은 보기. (밉 단계의 처음과 수마다)
	view_list: Vec<([u32; 2], MetalTexture)>,
	/// 본 명령이 마지막으로 쓴 차례.
	pub(crate) last_use_serial: Cell<u64>,
}

//==============================================================================
/// 텍스처의 Metal 꼴.
//==============================================================================
pub(crate) fn read_texture_type(shape: TextureShape) -> MTLTextureType {
	match shape {
		TextureShape::Flat => MTLTextureType::Type2D,
		TextureShape::Cube => MTLTextureType::TypeCube,
		TextureShape::Array(_) => MTLTextureType::Type2DArray,
		TextureShape::Volume(_) => MTLTextureType::Type3D,
	}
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
/// 지을 텍스처의 값이 이 장치에 맞는지. (Metal 은 틀린 값에 오류를 주지 않고 멈춘다)
//==============================================================================
fn check_descriptor(descriptor: &TextureDescriptor, limits: &DeviceLimits) -> Result<MTLPixelFormat, String> {
	if descriptor.sample_count > 1 {
		return Err(format!("GraphicsDevice::create_texture: '{}' 은 표본이 {} 개인 판이라 텍스처로 짓지 않습니다. GraphicsDevice::create_surface 로 짓습니다.", descriptor.label, descriptor.sample_count));
	}
	let Some(pixel_format) = find_pixel_format(descriptor.format) else {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 형식 {:?} 은 'metal' 장치에 없습니다.", descriptor.label, descriptor.format));
	};
	let (maximum_size, maximum_layer_count) = match descriptor.shape {
		TextureShape::Flat => (limits.maximum_texture_size, 1),
		TextureShape::Cube => (limits.maximum_cube_size, 6),
		TextureShape::Array(_) => (limits.maximum_texture_size, limits.maximum_array_layers),
		TextureShape::Volume(_) => (limits.maximum_volume_size, limits.maximum_volume_size),
	};
	let layer_count = read_layer_count(descriptor.shape, 0);
	if descriptor.size.iter().any(|length| *length > maximum_size) || layer_count > maximum_layer_count {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 크기 {} x {} x {} 은 'metal' 장치의 한도({} x {} x {})를 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], layer_count, maximum_size, maximum_size, maximum_layer_count));
	}
	let Some(initial_data) = descriptor.initial_data else {
		return Ok(pixel_format);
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
	Ok(pixel_format)
}

//==============================================================================
/// 장치에 텍스처 하나 청하기.
//==============================================================================
pub(crate) fn allocate_texture(device: &ProtocolObject<dyn MTLDevice>, label: &str, descriptor: &MTLTextureDescriptor) -> Result<MetalTexture, String> {
	let Some(texture) = device.newTextureWithDescriptor(descriptor) else {
		return Err(format!("Metal 장치: '{}' 의 텍스처 {} x {} x {} (단계 {}, 표본 {}) 을 잡지 못했습니다. 메모리가 모자랍니다. (이 장치가 이미 잡은 것 {} 바이트)", label, descriptor.width(), descriptor.height(), descriptor.depth().max(descriptor.arrayLength()), descriptor.mipmapLevelCount(), descriptor.sampleCount(), device.currentAllocatedSize()));
	};
	texture.setLabel(Some(&NSString::from_str(label)));
	Ok(texture)
}

//==============================================================================
/// 2D 한 장의 서술자.
//==============================================================================
pub(crate) fn describe_plane(pixel_format: MTLPixelFormat, size: [u32; 2], sample_count: u32, usage: MTLTextureUsage, storage_mode: MTLStorageMode) -> Retained<MTLTextureDescriptor> {
	let descriptor = MTLTextureDescriptor::new();
	descriptor.setTextureType(if sample_count > 1 { MTLTextureType::Type2DMultisample } else { MTLTextureType::Type2D });
	descriptor.setPixelFormat(pixel_format);
	// SAFETY: 크기와 표본 수는 부르는 쪽이 장치의 한도 안으로 본 것이다.
	unsafe {
		descriptor.setWidth(size[0].max(1) as usize);
		descriptor.setHeight(size[1].max(1) as usize);
		descriptor.setSampleCount(sample_count.max(1) as usize);
	}
	descriptor.setUsage(usage);
	descriptor.setStorageMode(storage_mode);
	descriptor
}

impl TextureRecord {
	//==============================================================================
	/// 텍스처 짓기. (바이트는 부르는 쪽이 올린다)
	/// - 색 텍스처는 판에 붙이거나 옮겨 받는 쓰임이 있을 때만 그릴 수 있게 짓는다.
	//==============================================================================
	pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>, sampler_cache: &mut SamplerCache, descriptor: &TextureDescriptor, limits: &DeviceLimits) -> Result<TextureRecord, String> {
		let pixel_format = check_descriptor(descriptor, limits)?;
		let is_compressed = matches!(descriptor.format, TextureFormat::Compressed(_, _));
		let mut usage = MTLTextureUsage::ShaderRead;
		if (descriptor.usage.is_render_target || descriptor.usage.is_copied) && !is_compressed {
			usage |= MTLTextureUsage::RenderTarget;
		}
		let metal_descriptor = describe_plane(pixel_format, descriptor.size, 1, usage, MTLStorageMode::Private);
		metal_descriptor.setTextureType(read_texture_type(descriptor.shape));
		let maximum_length = descriptor.size[0].max(descriptor.size[1]).max(if let TextureShape::Volume(depth) = descriptor.shape { depth } else { 1 }).max(1);
		let level_count = descriptor.level_count.clamp(1, 32 - maximum_length.leading_zeros());
		// SAFETY: 단계 수는 크기가 받는 만큼으로 잘랐고, 층과 깊이는 한도 안이다.
		unsafe {
			metal_descriptor.setMipmapLevelCount(level_count as usize);
			match descriptor.shape {
				TextureShape::Array(layer_count) => metal_descriptor.setArrayLength(layer_count.max(1) as usize),
				TextureShape::Volume(depth) => metal_descriptor.setDepth(depth.max(1) as usize),
				_ => (),
			}
		}
		let texture = allocate_texture(device, descriptor.label, &metal_descriptor)?;
		let mut record = TextureRecord {
			label: String::from(descriptor.label),
			sampled_view: texture.clone(),
			texture,
			format: descriptor.format,
			shape: descriptor.shape,
			size: descriptor.size.map(|length| length.max(1)),
			level_count,
			sampler: descriptor.sampler,
			sampler_state: sampler_cache.find(&descriptor.sampler)?,
			view_list: Vec::new(),
			last_use_serial: Cell::new(0),
		};
		record.sampled_view = record.find_sampled_view(descriptor.sampler.level_range)?;
		Ok(record)
	}

	//==============================================================================
	/// 붙은 샘플러 바꾸기.
	//==============================================================================
	pub(crate) fn set_sampler(&mut self, sampler_cache: &mut SamplerCache, sampler: &SamplerDescriptor) -> Result<(), String> {
		self.sampler_state = sampler_cache.find(sampler)?;
		if self.sampler.level_range != sampler.level_range {
			self.sampled_view = self.find_sampled_view(sampler.level_range)?;
		}
		self.sampler = *sampler;
		Ok(())
	}

	//==============================================================================
	/// 셰이더에 걸 보기. (밉 단계의 범위가 전부가 아니거나 알파를 1 로 읽어야 하면 따로 짓는다)
	//==============================================================================
	fn find_sampled_view(&mut self, level_range: [u8; 2]) -> Result<MetalTexture, String> {
		let last_level = self.level_count - 1;
		let first = u32::from(level_range[0]).min(last_level);
		let count = u32::from(level_range[1]).min(last_level).max(first) - first + 1;
		if first == 0 && count == self.level_count && !is_alpha_ignored(self.format) {
			return Ok(self.texture.clone());
		}
		if let Some((_, view)) = self.view_list.iter().find(|(range, _)| *range == [first, count]) {
			return Ok(view.clone());
		}
		let slice_count = if matches!(self.shape, TextureShape::Volume(_)) { 1 } else { read_layer_count(self.shape, 0) };
		let view = self.create_view(read_texture_type(self.shape), [first, count], [0, slice_count])?;
		self.view_list.push(([first, count], view.clone()));
		Ok(view)
	}

	//==============================================================================
	/// 보기 짓기.
	///
	/// # 인자
	/// - `texture_type`: 꼴.
	/// - `level_range`: 밉 단계의 처음과 수.
	/// - `slice_range`: 층의 처음과 수.
	//==============================================================================
	pub(crate) fn create_view(&self, texture_type: MTLTextureType, level_range: [u32; 2], slice_range: [u32; 2]) -> Result<MetalTexture, String> {
		let to_range = |range: [u32; 2]| NSRange { location: range[0] as usize, length: range[1] as usize };
		let alpha = if is_alpha_ignored(self.format) { MTLTextureSwizzle::One } else { MTLTextureSwizzle::Alpha };
		let swizzle = MTLTextureSwizzleChannels { red: MTLTextureSwizzle::Red, green: MTLTextureSwizzle::Green, blue: MTLTextureSwizzle::Blue, alpha };
		// SAFETY: 단계와 층은 이 텍스처의 수 안이고 꼴은 그 층 수에 맞는다.
		let view = unsafe {
			if is_alpha_ignored(self.format) {
				self.texture.newTextureViewWithPixelFormat_textureType_levels_slices_swizzle(self.texture.pixelFormat(), texture_type, to_range(level_range), to_range(slice_range), swizzle)
			}
			else {
				self.texture.newTextureViewWithPixelFormat_textureType_levels_slices(self.texture.pixelFormat(), texture_type, to_range(level_range), to_range(slice_range))
			}
		};
		view.ok_or_else(|| format!("Metal 장치: 텍스처 '{}' 의 보기를 짓지 못했습니다. (단계 {:?}, 층 {:?})", self.label, level_range, slice_range))
	}
}

/// 표면 하나의 기억.
pub(crate) struct SurfaceRecord {
	pub(crate) texture: MetalTexture,
	pub(crate) format: TextureFormat,
	pub(crate) size: [u32; 2],
	pub(crate) sample_count: u32,
}

impl SurfaceRecord {
	//==============================================================================
	/// 표면 짓기. (청한 표본 수가 없으면 그보다 큰 것 가운데 가장 작은 것)
	/// - 옮길 때 그림으로 그려 옮기는 길이 있어 셰이더가 읽을 수 있게도 짓는다.
	//==============================================================================
	pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>, descriptor: &SurfaceDescriptor, limits: &DeviceLimits) -> Result<SurfaceRecord, String> {
		let pixel_format = find_pixel_format(descriptor.format).filter(|_| !matches!(descriptor.format, TextureFormat::Compressed(_, _))).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 형식 {:?} 은 표면으로 짓지 못합니다.", descriptor.label, descriptor.format))?;
		if descriptor.size.iter().any(|length| *length > limits.maximum_texture_size) {
			return Err(format!("GraphicsDevice::create_surface: '{}' 의 크기 {} x {} 은 'metal' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.size[0], descriptor.size[1], limits.maximum_texture_size));
		}
		let sample_count = (descriptor.sample_count.max(1)..=limits.maximum_sample_count.max(1)).find(|sample_count| device.supportsTextureSampleCount(*sample_count as usize)).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 표본 수 {} 은 'metal' 장치의 한도 {} 을 넘습니다.", descriptor.label, descriptor.sample_count, limits.maximum_sample_count))?;
		let metal_descriptor = describe_plane(pixel_format, descriptor.size, sample_count, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
		Ok(SurfaceRecord { texture: allocate_texture(device, descriptor.label, &metal_descriptor)?, format: descriptor.format, size: descriptor.size.map(|length| length.max(1)), sample_count })
	}
}

/// 판에 붙은 것 하나. (지은 때의 Metal 텍스처를 쥔다, 엔진이 그 텍스처를 지워도 판이 살아 있으면 남는다)
#[derive(Clone)]
pub(crate) struct TargetAttachment {
	pub(crate) texture: MetalTexture,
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
}
