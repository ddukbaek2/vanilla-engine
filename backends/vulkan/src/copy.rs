//==============================================================================
//! 올리기, 옮기기, 풀기, 읽기, 밉맵.
//! - 올리기는 고리 버퍼에 담고 GPU 가 텍스처로 옮긴다. 이 묶음의 본 명령이 아직 쓰지 않은 텍스처면 앞 명령에 적고, 이미 썼으면 렌더 패스를 끊고 본 명령에 차례대로 적는다. (다음 그리기가 판을 남기기로 다시 연다)
//! - 같은 자리에 겹쳐 올리면 그 사이에 장벽을 둔다. 옮기기끼리는 저절로 차례를 지키지 않는다.
//! - 깊이와 스텐실은 면마다 따로 옮긴다. 네모의 일부만 옮겨도 된다. (Direct3D 12 와 다르다)
//! - 옮기기는 형식과 크기가 같으면 GPU 의 옮기기로, 다르면 네모를 그려 한다.
//! - 멀티샘플 색은 vkCmdResolveImage 로 푼다. 형식이나 크기가 다르면 임시 판을 거친다. 깊이와 스텐실은 첫 표본을 읽는 셰이더로 푼다. (깊이를 푸는 렌더 패스는 1.2 부터다)
//==============================================================================
use crate::device::DeviceState;
use crate::format::pack_integer_depth;
use crate::memory::{BufferChunk, BufferSlice, MemoryKind};
use crate::pass::{clip_rect, CHANGED_TEXTURE};
use crate::quads::{Quad, QuadKind};
use crate::texture::{read_layer_count, read_level_size, ImageState, ImageView, ResourcePlan, Subresources, TargetAttachment, TextureResource};
use ash::vk;
use std::rc::Rc;
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{convert_read, convert_upload, is_alpha_ignored, split_stencil};

/// 앞 명령에 쌓인 올리기를 먼저 내는 바이트. (올리기가 몰려도 메모리가 끝없이 쌓이지 않게)
const MAXIMUM_STAGED_BYTE_COUNT: usize = 64 * 1024 * 1024;

//==============================================================================
/// 텍스처의 층 번호를 이미지의 층과 깊이로. (3D 만 깊이다)
//==============================================================================
pub(crate) fn split_layer(shape: TextureShape, layer: u32) -> (u32, u32) {
	if matches!(shape, TextureShape::Volume(_)) { (0, layer) } else { (layer, 0) }
}

//==============================================================================
/// 네모의 세 자리. (깊이까지)
//==============================================================================
const fn to_offset(origin: [u32; 2], depth: u32) -> vk::Offset3D {
	vk::Offset3D { x: origin[0] as i32, y: origin[1] as i32, z: depth as i32 }
}

//==============================================================================
/// 네모의 크기. (한 장)
//==============================================================================
const fn to_extent(size: [u32; 2]) -> vk::Extent3D {
	vk::Extent3D { width: size[0], height: size[1], depth: 1 }
}

/// 판 사이의 옮기기 하나. (색 한 장이나 깊이)
struct PlaneCopy {
	source: TargetAttachment,
	source_rect: [i32; 4],
	target: TargetAttachment,
	target_rect: [i32; 4],
	is_linear: bool,
}

impl PlaneCopy {
	//==============================================================================
	/// 같은 크기로 뒤집지 않고 두 판의 안에서만 옮기는지.
	//==============================================================================
	fn is_direct(&self) -> bool {
		let [source_left, source_bottom, source_right, source_top] = self.source_rect;
		let [target_left, target_bottom, target_right, target_top] = self.target_rect;
		let is_inside = |[left, bottom, right, top]: [i32; 4], size: [u32; 2]| left >= 0 && bottom >= 0 && right > left && top > bottom && right as u32 <= size[0] && top as u32 <= size[1];
		source_right - source_left == target_right - target_left && source_top - source_bottom == target_top - target_bottom && is_inside(self.source_rect, self.source.size) && is_inside(self.target_rect, self.target.size)
	}
}

/// 올릴 네모 하나. (바이트는 행 사이에 빈틈이 없다)
struct PlaneUpload<'a> {
	resource: &'a TextureResource,
	/// 올릴 면.
	aspects: vk::ImageAspectFlags,
	/// 하위 자원 하나.
	selection: Subresources,
	/// 대상의 자리.
	origin: vk::Offset3D,
	size: [u32; 2],
	bytes: &'a [u8],
}

impl DeviceState {
	//==============================================================================
	/// 텍스처의 한 네모 올리기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `region`: 네모.
	/// - `format`: 바이트의 형식.
	/// - `bytes`: 바이트.
	/// - `row_byte_count`: 행 하나의 바이트.
	//==============================================================================
	pub(crate) fn upload_texture(&mut self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		let row_count = format.compute_row_count(region.size[1]);
		let packed_row_byte_count = format.compute_row_byte_count(region.size[0]);
		if row_count == 0 || packed_row_byte_count == 0 {
			return;
		}
		assert!(row_byte_count >= packed_row_byte_count && bytes.len() >= row_byte_count * (row_count - 1) + packed_row_byte_count, "GraphicsDevice::write_texture: 바이트가 모자랍니다. ({:?} 에 {:?}, 받은 것 {} 바이트, 행 {} 바이트)", region, format, bytes.len(), row_byte_count);
		let Some(record) = self.texture_table.get(texture.read_index()) else {
			return;
		};
		let level_size = read_level_size(record.size, region.level);
		let (block_width, block_height, _) = format.read_block_size();
		assert!(region.level < record.level_count && region.layer < read_layer_count(record.shape, region.level) && region.origin[0] + region.size[0] <= level_size[0].next_multiple_of(block_width) && region.origin[1] + region.size[1] <= level_size[1].next_multiple_of(block_height), "GraphicsDevice::write_texture: '{}' 의 밖에 쓰려고 합니다. ({:?}, 텍스처 {} x {}, 단계 {}, {:?})", record.label, region, record.size[0], record.size[1], record.level_count, record.shape);
		let serial = self.commands.get_serial();
		let (resource, texture_format) = (record.resource.clone(), record.format);
		let is_ordered = record.remember_write(serial, region);
		let (slice_index, depth_plane) = split_layer(record.shape, region.layer);
		let is_prelude = resource.main_use_serial.get() != serial;
		let (upload_bytes, _) = convert_upload(texture_format, format, bytes, region.size[0], row_byte_count, row_count);
		let is_packed_depth = self.gpu.formats.is_integer_depth(texture_format);
		let plane_bytes = if is_packed_depth { std::borrow::Cow::Owned(pack_integer_depth(&upload_bytes)) } else { upload_bytes };
		let stencil_bytes = (texture_format.has_stencil() && format.has_stencil()).then(|| split_stencil(bytes, region.size[0], row_byte_count, row_count));
		let selection = Subresources::new_single(region.level, slice_index);
		self.commands.transition(&resource, selection, ImageState::CopyTarget, is_prelude, is_ordered);
		// 압축 형식의 끝은 텍스처의 끝에 맞춘다. (블록의 배수로 넘기면 텍스처 밖이다)
		let size = [0, 1].map(|axis| region.size[axis].min(level_size[axis] - region.origin[axis]));
		let aspects = if texture_format.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
		let origin = to_offset(region.origin, depth_plane);
		let mut result = self.upload_plane(&PlaneUpload { resource: &resource, aspects, selection, origin, size, bytes: &plane_bytes }, is_prelude);
		if let (Ok(()), Some(stencil_bytes)) = (&result, stencil_bytes) {
			result = self.upload_plane(&PlaneUpload { resource: &resource, aspects: vk::ImageAspectFlags::STENCIL, selection, origin, size, bytes: &stencil_bytes }, is_prelude);
		}
		result.unwrap_or_else(|error| panic!("{}", error));
		if !is_prelude {
			// 옮기는 상태가 됐다. 이 텍스처를 다시 읽는 그리기가 상태를 되돌린다.
			self.pass.changed_mask |= CHANGED_TEXTURE;
		}
		if self.staged_byte_count > MAXIMUM_STAGED_BYTE_COUNT {
			self.staged_byte_count = 0;
			self.commands.commit_prelude();
			if !self.pass.is_open() {
				self.commands.submit();
			}
		}
	}

	//==============================================================================
	/// 바꿔 둔 바이트를 한 하위 자원의 한 면으로 옮기기. (옮겨 쓰는 상태로 바꾼 뒤에)
	///
	/// # 인자
	/// - `upload`: 올릴 것.
	/// - `is_prelude`: 앞 명령에 적는지.
	//==============================================================================
	fn upload_plane(&mut self, upload: &PlaneUpload, is_prelude: bool) -> Result<(), String> {
		let slice = self.buffers.transient.upload(upload.bytes, self.commands.read_serials())?;
		self.staged_byte_count += upload.bytes.len();
		let buffer = if is_prelude { self.commands.open_ready_prelude() } else { self.commands.open_ready_main() };
		let region = vk::BufferImageCopy {
			buffer_offset: slice.byte_offset as u64,
			buffer_row_length: 0,
			buffer_image_height: 0,
			image_subresource: vk::ImageSubresourceLayers { aspect_mask: upload.aspects, mip_level: upload.selection.first_level, base_array_layer: upload.selection.first_slice, layer_count: 1 },
			image_offset: upload.origin,
			image_extent: to_extent(upload.size),
		};
		// SAFETY: 네모가 텍스처 안인 것을 부르는 쪽이 보았고, 고리 버퍼는 이 명령이 끝날 때까지 다시 쓰지 않는다.
		unsafe {
			self.gpu.device.cmd_copy_buffer_to_image(buffer, slice.chunk.buffer, upload.resource.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
		}
		Ok(())
	}

	//==============================================================================
	/// 한 텍셀짜리 텍스처의 모든 층을 같은 바이트로 채우기.
	//==============================================================================
	pub(crate) fn fill_texel(&mut self, resource: &TextureResource, format: TextureFormat, bytes: &[u8]) -> Result<(), String> {
		self.commands.transition(resource, resource.select_all(), ImageState::CopyTarget, true, false);
		let aspects = if format.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
		for slice in 0..resource.select_all().slice_count {
			self.upload_plane(&PlaneUpload { resource, aspects, selection: Subresources::new_single(0, slice), origin: vk::Offset3D::default(), size: [1, 1], bytes }, true)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 밉 단계 짓기. (읽을 첫 단계부터 끝 단계까지, 앞 단계를 선형으로 읽어 다음 단계에 그린다)
	//==============================================================================
	pub(crate) fn build_mipmap(&mut self, texture: TextureHandle) -> Result<(), String> {
		let Some(record) = self.texture_table.get(texture.read_index()) else {
			return Ok(());
		};
		let first_level = u32::from(record.sampler.level_range[0]).min(record.level_count - 1);
		if record.level_count - first_level < 2 {
			return Ok(());
		}
		assert!(!record.format.is_depth() && !record.format.is_integer() && !matches!(record.format, TextureFormat::Compressed(_, _)), "GraphicsDevice::generate_mipmap: '{}' 의 형식 {:?} 은 밉맵을 짓지 못합니다.", record.label, record.format);
		let (resource, format, shape, size, level_count) = (record.resource.clone(), record.format, record.shape, record.size, record.level_count);
		let is_volume = matches!(shape, TextureShape::Volume(_));
		let mut target_signature = TargetSignature::EMPTY;
		target_signature.colors[0] = Some(format);
		for level in first_level + 1..level_count {
			let (source_size, target_size) = (read_level_size(size, level - 1), read_level_size(size, level));
			let source_selection = Subresources { first_level: level - 1, level_count: 1, ..resource.select_all() };
			let layer_count = read_layer_count(shape, level);
			for layer in 0..layer_count {
				let (slice, depth_plane) = split_layer(shape, layer);
				let view = if is_volume { self.builder.create_sampled_view(&resource, format, shape, source_selection)? } else { self.builder.create_plane_view(&resource, format, Subresources::new_single(level - 1, slice), false)? };
				let attachment = self.builder.create_attachment(&resource, format, target_size, 1, level, slice, is_volume.then_some(depth_plane), true)?;
				let quad = Quad {
					source_rect: [0.0, 0.0, source_size[0] as f32, source_size[1] as f32],
					depth: if is_volume { (depth_plane as f32 + 0.5) / layer_count as f32 } else { 0.0 },
					..Quad::new(if is_volume { QuadKind::Volume } else { QuadKind::Float }, target_signature, target_size)
				};
				self.commands.prepare_use(&resource, source_selection, ImageState::Sampled);
				self.draw_quad(&attachment, &quad, Some((&view, true)))?;
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 판의 색 한 장이나 깊이. (없으면 None)
	//==============================================================================
	fn find_attachment(&self, target: Option<RenderTargetHandle>, color_index: Option<usize>) -> Option<TargetAttachment> {
		let target_record = self.find_target(target)?;
		match color_index {
			Some(color_index) => {
				target_record.color_list.get(color_index).cloned().flatten()
			}
			None => {
				target_record.depth_stencil.clone()
			}
		}
	}

	//==============================================================================
	/// 읽을 한 장. (화면이 멀티샘플이면 표본 하나로 푼 색)
	//==============================================================================
	fn find_source_attachment(&mut self, source: Option<RenderTargetHandle>, color_index: Option<usize>) -> Option<TargetAttachment> {
		match (source, color_index) {
			(None, Some(0)) => {
				self.find_screen_color()
			}
			_ => {
				self.find_attachment(source, color_index)
			}
		}
	}

	//==============================================================================
	/// 텍스처의 한 장을 판에 붙은 것의 꼴로. (모르는 텍스처면 None)
	//==============================================================================
	pub(crate) fn create_texture_attachment(&mut self, texture: TextureHandle, level: u32, layer: u32) -> Result<Option<TargetAttachment>, String> {
		let Some(record) = self.texture_table.get(texture.read_index()) else {
			return Ok(None);
		};
		let (slice, depth_plane) = split_layer(record.shape, layer);
		let volume_plane = matches!(record.shape, TextureShape::Volume(_)).then_some(depth_plane);
		let attachment = self.builder.create_attachment(&record.resource, record.format, read_level_size(record.size, level), 1, level, slice, volume_plane, record.is_target)?;
		Ok(Some(attachment))
	}

	//==============================================================================
	/// 판에서 판으로 옮기기.
	//==============================================================================
	pub(crate) fn blit_targets(&mut self, descriptor: &BlitDescriptor) {
		if descriptor.target.is_none() {
			self.is_screen_used = true;
		}
		if descriptor.is_color {
			let source = self.find_source_attachment(descriptor.source, Some(descriptor.source_attachment_index));
			let target = self.find_attachment(descriptor.target, Some(descriptor.target_attachment_index));
			if let (Some(source), Some(target)) = (source, target) {
				self.copy_plane(PlaneCopy { source, source_rect: descriptor.source_rect, target, target_rect: descriptor.target_rect, is_linear: descriptor.is_linear }, true, false);
			}
		}
		if descriptor.is_depth || descriptor.is_stencil {
			if let (Some(source), Some(target)) = (self.find_attachment(descriptor.source, None), self.find_attachment(descriptor.target, None)) {
				let has_stencil = source.format.has_stencil() && target.format.has_stencil();
				self.copy_plane(PlaneCopy { source, source_rect: descriptor.source_rect, target, target_rect: descriptor.target_rect, is_linear: false }, descriptor.is_depth, descriptor.is_stencil && has_stencil);
			}
		}
	}

	//==============================================================================
	/// 한 장 옮기기.
	///
	/// # 인자
	/// - `copy`: 옮길 것.
	/// - `is_main_aspect`: 색이나 깊이를 옮긴다.
	/// - `is_stencil`: 스텐실을 옮긴다.
	//==============================================================================
	fn copy_plane(&mut self, copy: PlaneCopy, is_main_aspect: bool, is_stencil: bool) {
		self.try_copy_plane(copy, is_main_aspect, is_stencil).unwrap_or_else(|error| panic!("{}", error));
	}

	//==============================================================================
	/// 한 장 옮기기. (짓지 못하면 까닭)
	//==============================================================================
	fn try_copy_plane(&mut self, mut copy: PlaneCopy, is_main_aspect: bool, is_stencil: bool) -> Result<(), String> {
		if !is_main_aspect && !is_stencil {
			return Ok(());
		}
		let is_depth = copy.source.format.is_depth();
		let is_same_format = self.gpu.formats.find(copy.source.format) == self.gpu.formats.find(copy.target.format) && is_alpha_ignored(copy.source.format) == is_alpha_ignored(copy.target.format);
		if copy.source.sample_count > 1 && copy.target.sample_count == 1 && !is_depth {
			if is_same_format && copy.is_direct() && !copy.target.is_volume {
				self.resolve_region(&copy.source, copy.source_rect, &copy.target, [copy.target_rect[0] as u32, copy.target_rect[1] as u32]);
				return Ok(());
			}
			// 형식이나 크기가 다르다. 임시 판에 통째로 풀고 거기서 옮긴다.
			let scratch = self.create_scratch(copy.source.format, copy.source.size)?;
			self.resolve_color(&copy.source, &scratch);
			copy.source = scratch;
		}
		// 깊이와 스텐실이 한 이미지인 것의 한 면만 옮기라고 해도 두 면을 다 옮기는 드라이버가 있다. (메사의 lavapipe 와 맥의 MoltenVK) 표본이 하나면 네모를 그려 그 면만 옮긴다.
		let is_single_aspect = is_depth && is_main_aspect != is_stencil && copy.target.format.has_stencil();
		if is_same_format && copy.source.sample_count == copy.target.sample_count && copy.is_direct() && !self.is_same_plane(&copy) && (!is_single_aspect || copy.target.sample_count > 1) {
			let aspects = match (is_depth, is_main_aspect, is_stencil) {
				(false, _, _) => vk::ImageAspectFlags::COLOR,
				(true, true, true) => vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL,
				(true, true, false) => vk::ImageAspectFlags::DEPTH,
				(true, false, _) => vk::ImageAspectFlags::STENCIL,
			};
			self.copy_region(&copy.source, copy.source_rect, &copy.target, [copy.target_rect[0] as u32, copy.target_rect[1] as u32], aspects);
			return Ok(());
		}
		assert!(copy.target.sample_count == 1 && (copy.source.sample_count == 1 || is_depth), "GraphicsDevice::blit: 멀티샘플 판끼리는 크기와 형식이 같을 때만 옮깁니다. ({:?} 에서 {:?})", copy.source.format, copy.target.format);
		if copy.source.is_volume || self.is_same_plane(&copy) {
			// 3D 의 한 깊이는 읽는 보기로 고르지 못하고, 같은 장은 읽으면서 그리지 못한다. 임시 판으로 옮겨 읽는다.
			let scratch = self.create_scratch(copy.source.format, copy.source.size)?;
			self.copy_whole(&copy.source, &scratch);
			copy.source = scratch;
		}
		if is_main_aspect {
			self.draw_plane_copy(&copy)?;
		}
		if is_stencil {
			self.draw_stencil_copy(&copy)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 원본과 대상이 같은 하위 자원인지.
	//==============================================================================
	fn is_same_plane(&self, copy: &PlaneCopy) -> bool {
		Rc::ptr_eq(&copy.source.resource, &copy.target.resource) && copy.source.select() == copy.target.select()
	}

	//==============================================================================
	/// 크기와 형식이 같은 두 장을 통째로 옮기기. (면 모두)
	//==============================================================================
	pub(crate) fn copy_whole(&mut self, source: &TargetAttachment, target: &TargetAttachment) {
		self.copy_region(source, [0, 0, source.size[0] as i32, source.size[1] as i32], target, [0, 0], source.resource.aspects);
	}

	//==============================================================================
	/// 같은 형식의 네모를 GPU 의 옮기기로.
	///
	/// # 인자
	/// - `source`: 원본.
	/// - `source_rect`: 원본의 네모. (왼쪽, 아래, 오른쪽, 위)
	/// - `target`: 대상.
	/// - `target_origin`: 대상의 자리.
	/// - `aspects`: 옮길 면.
	//==============================================================================
	fn copy_region(&mut self, source: &TargetAttachment, source_rect: [i32; 4], target: &TargetAttachment, target_origin: [u32; 2], aspects: vk::ImageAspectFlags) {
		self.commands.transition(&source.resource, source.select(), ImageState::CopySource, false, false);
		self.commands.transition(&target.resource, target.select(), ImageState::CopyTarget, false, true);
		let buffer = self.commands.open_ready_main();
		let [left, bottom, right, top] = source_rect.map(|place| place as u32);
		let region = vk::ImageCopy { src_subresource: source.read_layers(aspects), src_offset: to_offset([left, bottom], source.depth_plane), dst_subresource: target.read_layers(aspects), dst_offset: to_offset(target_origin, target.depth_plane), extent: to_extent([right - left, top - bottom]) };
		// SAFETY: 두 네모가 두 텍스처 안인 것을 부르는 쪽이 보았다.
		unsafe {
			self.gpu.device.cmd_copy_image(buffer, source.resource.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, target.resource.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
		}
	}

	//==============================================================================
	/// 색 한 장을 통째로 풀기. (크기와 형식이 같은 한 장에)
	//==============================================================================
	pub(crate) fn resolve_color(&mut self, source: &TargetAttachment, target: &TargetAttachment) {
		self.resolve_region(source, [0, 0, source.size[0] as i32, source.size[1] as i32], target, [0, 0]);
	}

	//==============================================================================
	/// 색의 네모 풀기. (형식이 같은 표본 하나인 판에)
	//==============================================================================
	fn resolve_region(&mut self, source: &TargetAttachment, source_rect: [i32; 4], target: &TargetAttachment, target_origin: [u32; 2]) {
		self.commands.transition(&source.resource, source.select(), ImageState::CopySource, false, false);
		self.commands.transition(&target.resource, target.select(), ImageState::CopyTarget, false, true);
		let buffer = self.commands.open_ready_main();
		let [left, bottom, right, top] = source_rect.map(|place| place as u32);
		let aspects = vk::ImageAspectFlags::COLOR;
		let region = vk::ImageResolve { src_subresource: source.read_layers(aspects), src_offset: to_offset([left, bottom], 0), dst_subresource: target.read_layers(aspects), dst_offset: to_offset(target_origin, 0), extent: to_extent([right - left, top - bottom]) };
		// SAFETY: 두 네모가 두 판 안이고 형식이 같다.
		unsafe {
			self.gpu.device.cmd_resolve_image(buffer, source.resource.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, target.resource.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
		}
	}

	//==============================================================================
	/// 원본의 한 장을 셰이더가 읽는 보기로.
	//==============================================================================
	fn open_source_view(&mut self, source: &TargetAttachment, is_stencil: bool) -> Result<Rc<ImageView>, String> {
		self.commands.prepare_use(&source.resource, source.select(), ImageState::Sampled);
		self.builder.create_plane_view(&source.resource, source.format, source.select(), is_stencil)
	}

	//==============================================================================
	/// 색이나 깊이 한 장을 네모로 그려 옮기기.
	//==============================================================================
	fn draw_plane_copy(&mut self, copy: &PlaneCopy) -> Result<(), String> {
		let kind = match (copy.source.format.is_depth(), copy.source.format.is_integer(), copy.source.sample_count > 1) {
			(true, _, true) => QuadKind::MultisampleDepth,
			(true, _, false) => QuadKind::Depth,
			(false, true, _) => QuadKind::Integer,
			(false, false, _) => QuadKind::Float,
		};
		let view = self.open_source_view(&copy.source, false)?;
		let quad = Quad { target_rect: copy.target_rect.map(|place| place as f32), source_rect: copy.source_rect.map(|place| place as f32), ..Quad::new(kind, describe_plane(&copy.target), copy.target.size) };
		self.draw_quad(&copy.target, &quad, Some((&view, copy.is_linear)))
	}

	//==============================================================================
	/// 다 그린 화면을 위아래로 돌려 창의 버퍼에 그리고, 버퍼를 넘길 수 있는 상태로 두기.
	/// - 화면은 첫 행이 아래이고 창의 버퍼는 첫 행이 위다. 화소마다 그대로 옮긴다.
	///
	/// # 인자
	/// - `screen`: 화면의 색. (표본 하나, 버퍼와 같은 크기)
	/// - `window_buffer`: 창의 버퍼.
	/// - `is_kept`: 그린 버퍼의 사본을 남기는지. (시험용, 바이트의 차례는 버퍼의 형식대로다)
	///
	/// # 돌려줌
	/// 남긴 사본. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn draw_window_buffer(&mut self, screen: &TargetAttachment, window_buffer: &TargetAttachment, is_kept: bool) -> Result<Option<TargetAttachment>, String> {
		let [width, height] = screen.size.map(|length| length as f32);
		let view = self.open_source_view(screen, false)?;
		let quad = Quad { source_rect: [0.0, height, width, 0.0], window_format: Some(window_buffer.resource.format), ..Quad::new(QuadKind::Float, describe_plane(window_buffer), window_buffer.size) };
		self.draw_quad(window_buffer, &quad, Some((&view, false)))?;
		let mut kept_copy = None;
		if is_kept {
			let resource = self.builder.create_resource("vanilla-engine 넘긴 화면", &ResourcePlan { format: window_buffer.format, shape: TextureShape::Flat, size: window_buffer.size, level_count: 1, sample_count: 1, is_target: false, own_format: Some(window_buffer.resource.format) })?;
			let copy = self.builder.create_attachment(&resource, window_buffer.format, window_buffer.size, 1, 0, 0, None, false)?;
			self.copy_whole(window_buffer, &copy);
			kept_copy = Some(copy);
		}
		self.commands.suspend_rendering();
		self.commands.transition(&window_buffer.resource, window_buffer.select(), ImageState::Present, false, false);
		Ok(kept_copy)
	}

	//==============================================================================
	/// 스텐실 한 장을 네모로 그려 옮기기. (네모를 0 으로 비우고 비트마다 한 번씩)
	//==============================================================================
	fn draw_stencil_copy(&mut self, copy: &PlaneCopy) -> Result<(), String> {
		let kind = if copy.source.sample_count > 1 { QuadKind::MultisampleStencilBit } else { QuadKind::StencilBit };
		let view = self.open_source_view(&copy.source, true)?;
		let target_rect = copy.target_rect.map(|place| place as f32);
		let clear_quad = Quad { target_rect, stencil_reference: 0, stencil_write_mask: u8::MAX, ..Quad::new(QuadKind::ClearStencil, describe_plane(&copy.target), copy.target.size) };
		self.draw_quad(&copy.target, &clear_quad, None)?;
		for bit in 0..8 {
			let quad = Quad { target_rect, source_rect: copy.source_rect.map(|place| place as f32), choice: 1 << bit, stencil_reference: u8::MAX, stencil_write_mask: 1 << bit, ..Quad::new(kind, describe_plane(&copy.target), copy.target.size) };
			self.draw_quad(&copy.target, &quad, Some((&view, false)))?;
		}
		Ok(())
	}

	//==============================================================================
	/// 같은 형식과 크기의 임시 판. (이 명령이 끝나면 놓인다)
	//==============================================================================
	pub(crate) fn create_scratch(&mut self, format: TextureFormat, size: [u32; 2]) -> Result<TargetAttachment, String> {
		let resource = self.builder.create_resource("vanilla-engine 옮기기", &ResourcePlan { format, shape: TextureShape::Flat, size, level_count: 1, sample_count: 1, is_target: true, own_format: None })?;
		self.builder.create_attachment(&resource, format, size, 1, 0, 0, None, true)
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (그 판의 패스가 열려 있으면 닫으면서)
	//==============================================================================
	pub(crate) fn resolve_targets(&mut self, descriptor: &ResolveDescriptor) {
		if descriptor.target.is_none() {
			self.is_screen_used = true;
		}
		if self.pass.is_open() {
			self.close_pass_to_resolve(descriptor);
		}
		let color_index_list = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).filter(|index| descriptor.color_attachment_mask & 1 << index != 0).map(Some);
		let depth_index = (descriptor.is_depth || descriptor.is_stencil).then_some(None);
		let rect = [0, 0, descriptor.size[0] as i32, descriptor.size[1] as i32];
		for color_index in color_index_list.chain(depth_index) {
			let (Some(source), Some(target)) = (self.find_attachment(Some(descriptor.source), color_index), self.find_attachment(descriptor.target, color_index)) else {
				continue;
			};
			let (is_main_aspect, is_stencil) = match color_index {
				Some(_) => (true, false),
				None => (descriptor.is_depth, descriptor.is_stencil && source.format.has_stencil() && target.format.has_stencil()),
			};
			self.copy_plane(PlaneCopy { source, source_rect: rect, target, target_rect: rect, is_linear: false }, is_main_aspect, is_stencil);
		}
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기. (판 밖은 옮기지 않는다)
	//==============================================================================
	pub(crate) fn copy_target(&mut self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		let Some(source) = self.find_source_attachment(source, Some(0)) else {
			return;
		};
		let Some(target) = self.create_texture_attachment(texture, region.level, region.layer).unwrap_or_else(|error| panic!("{}", error)) else {
			return;
		};
		// 판 밖으로 나간 만큼 두 네모를 같이 줄인다.
		let mut source_rect = [source_origin[0], source_origin[1], source_origin[0] + region.size[0] as i32, source_origin[1] + region.size[1] as i32];
		let mut target_rect = [region.origin[0] as i32, region.origin[1] as i32, (region.origin[0] + region.size[0]) as i32, (region.origin[1] + region.size[1]) as i32];
		for axis in 0..2 {
			let low = (-source_rect[axis]).max(0);
			let high = (source_rect[axis + 2] - source.size[axis] as i32).max(0);
			source_rect[axis] += low;
			target_rect[axis] += low;
			source_rect[axis + 2] -= high;
			target_rect[axis + 2] -= high;
			if source_rect[axis + 2] <= source_rect[axis] {
				return;
			}
		}
		self.copy_plane(PlaneCopy { source, source_rect, target, target_rect, is_linear: false }, true, false);
	}

	//==============================================================================
	/// 버퍼의 모든 내용. (GPU 의 힙에 있으면 되읽는 버퍼로 옮기고 기다린다)
	//==============================================================================
	pub(crate) fn read_buffer_bytes(&mut self, buffer: BufferHandle) -> Vec<u8> {
		let Some((slice, byte_count)) = self.buffer_table.get(buffer.read_index()).and_then(|record| record.slice.clone().map(|slice| (slice, record.byte_count))) else {
			return Vec::new();
		};
		if !slice.chunk.is_static() {
			return slice.read(byte_count).to_vec();
		}
		let target = self.create_read_slice(byte_count);
		// 앞 명령이 쓴 것을 읽는다. (버퍼에는 앞 명령만 쓴다)
		self.commands.copy_buffer(&slice, &target, 0, byte_count, true);
		let buffer = self.commands.open_ready_prelude();
		self.commands.publish_to_host(buffer);
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		target.read(byte_count).to_vec()
	}

	//==============================================================================
	/// 되읽는 버퍼 하나. (지금 모으는 묶음이 쓴다)
	//==============================================================================
	fn create_read_slice(&mut self, byte_count: usize) -> BufferSlice {
		let chunk = BufferChunk::new(&self.buffers.source, "vanilla-engine 읽기", byte_count, MemoryKind::Readback).unwrap_or_else(|error| panic!("{}", error));
		let slice = BufferSlice::new_whole(chunk);
		slice.mark_used(self.commands.get_serial());
		slice
	}

	//==============================================================================
	/// 판의 네모를 기다려 읽기.
	//==============================================================================
	pub(crate) fn read_target_bytes(&mut self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let [_, _, width, height] = rect;
		if format.is_depth() || matches!(format, TextureFormat::Compressed(_, _)) {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 바이트로는 읽지 못합니다.", format));
		}
		if width < 0 || height < 0 {
			return Err(format!("GraphicsDevice::read_target: 크기가 0 보다 작습니다. ({} x {})", width, height));
		}
		let row_byte_count = format.compute_row_byte_count(width as u32);
		let byte_count = row_byte_count * height as usize;
		if bytes.len() < byte_count {
			return Err(format!("GraphicsDevice::read_target: 받을 자리가 모자랍니다. ({} x {} 의 {:?} 에 {} 바이트, 받은 것 {} 바이트)", width, height, format, byte_count, bytes.len()));
		}
		let Some(attachment) = self.find_source_attachment(source, Some(attachment_index)) else {
			return Err(format!("GraphicsDevice::read_target: 판에 {} 번 색 판이 없습니다.", attachment_index));
		};
		self.read_attachment_bytes(&attachment, rect, format, bytes)
	}

	//==============================================================================
	/// 한 장의 네모를 기다려 읽기. (네모와 받을 자리는 부르는 쪽이 보았다)
	//==============================================================================
	pub(crate) fn read_attachment_bytes(&mut self, attachment: &TargetAttachment, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let [left, bottom, width, _] = rect;
		let row_byte_count = format.compute_row_byte_count(width as u32);
		if attachment.sample_count > 1 {
			return Err(String::from("GraphicsDevice::read_target: 멀티샘플 판은 바로 읽지 못합니다. 풀어서 읽습니다."));
		}
		if attachment.format.is_integer() != format.is_integer() {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 판을 {:?} 의 바이트로는 읽지 못합니다.", attachment.format, format));
		}
		if matches!(attachment.format, TextureFormat::Compressed(_, _)) {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 판은 읽지 못합니다.", attachment.format));
		}
		// 판 밖의 자리는 그대로 둔다.
		let Some([clipped_left, clipped_bottom, clipped_width, clipped_height]) = clip_rect(rect, attachment.size) else {
			return Ok(());
		};
		let stored_format = match attachment.format {
			TextureFormat::Rgb8Unorm => TextureFormat::Rgba8Unorm,
			TextureFormat::Rgb16Float => TextureFormat::Rgba16Float,
			_ => attachment.format,
		};
		let stored_row_byte_count = stored_format.compute_row_byte_count(clipped_width);
		let slice = self.create_read_slice(stored_row_byte_count * clipped_height as usize);
		self.commands.transition(&attachment.resource, attachment.select(), ImageState::CopySource, false, false);
		let buffer = self.commands.open_ready_main();
		let region = vk::BufferImageCopy { buffer_offset: 0, buffer_row_length: 0, buffer_image_height: 0, image_subresource: attachment.read_layers(vk::ImageAspectFlags::COLOR), image_offset: to_offset([clipped_left, clipped_bottom], attachment.depth_plane), image_extent: to_extent([clipped_width, clipped_height]) };
		// SAFETY: 네모를 판 안으로 잘랐고 버퍼의 크기가 그 행들과 같다.
		unsafe {
			self.gpu.device.cmd_copy_image_to_buffer(buffer, attachment.resource.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, slice.chunk.buffer, &[region]);
		}
		self.commands.publish_to_host(buffer);
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		let stored_bytes = slice.read(stored_row_byte_count * clipped_height as usize);
		let (skipped_left, skipped_bottom) = ((clipped_left as i32 - left) as usize, (clipped_bottom as i32 - bottom) as usize);
		let texel_byte_count = format.read_block_size().2 as usize;
		for (row_index, stored_row) in stored_bytes.chunks_exact(stored_row_byte_count).enumerate() {
			let start = (row_index + skipped_bottom) * row_byte_count + skipped_left * texel_byte_count;
			convert_read(attachment.format, stored_row, format, &mut bytes[start..start + clipped_width as usize * texel_byte_count]);
		}
		Ok(())
	}
}

//==============================================================================
/// 한 장만 붙인 판의 꼴.
//==============================================================================
fn describe_plane(attachment: &TargetAttachment) -> TargetSignature {
	let mut signature = TargetSignature { sample_count: attachment.sample_count as u8, ..TargetSignature::EMPTY };
	if attachment.format.is_depth() {
		signature.depth_stencil = Some(attachment.format);
	}
	else {
		signature.colors[0] = Some(attachment.format);
	}
	signature
}
