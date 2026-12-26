//==============================================================================
//! 올리기, 옮기기, 풀기, 읽기, 밉맵.
//! - 올리기는 고리 버퍼에 행마다 256 바이트에 맞춰 담고 GPU 가 텍스처로 옮긴다. 이 묶음의 본 명령이 아직 쓰지 않은 텍스처면 앞 명령에 적고, 이미 썼으면 본 명령에 차례대로 적는다. (패스 가운데여도 판은 걸린 채라 끊을 것이 없다)
//! - 같은 자리에 겹쳐 올리면 그 사이에 장벽을 둔다. 옮기기끼리는 저절로 차례를 지키지 않는 드라이버가 있다.
//! - 옮기기는 형식과 크기가 같으면 GPU 의 옮기기로, 다르면 네모를 그려 한다. 깊이와 멀티샘플은 한 장을 통째로 옮길 때만 GPU 의 옮기기를 쓴다. (Direct3D 12 의 규칙)
//! - 멀티샘플 색은 통째면 ResolveSubresource 로, 일부면 임시 판을 거쳐 푼다. 깊이와 스텐실은 첫 표본을 읽는 셰이더로 푼다.
//==============================================================================
use crate::descriptors::Descriptor;
use crate::device::DeviceState;
use crate::format::find_format_set;
use crate::memory::{BufferChunk, BufferSlice};
use crate::pass::{clip_rect, CHANGED_TEXTURE, SAMPLED_STATE};
use crate::quads::{Quad, QuadKind};
use crate::texture::{read_layer_count, read_level_size, Aspect, ResourcePlan, Subresources, TargetAttachment, TextureResource};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{convert_read, convert_upload, is_alpha_ignored, split_stencil};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// 앞 명령에 쌓인 올리기를 먼저 내는 바이트. (올리기가 몰려도 메모리가 끝없이 쌓이지 않게)
const MAXIMUM_STAGED_BYTE_COUNT: usize = 64 * 1024 * 1024;
/// 버퍼에 담는 텍스처의 행이 맞출 배수.
const ROW_ALIGNMENT: usize = D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize;
/// 버퍼에 담는 텍스처의 시작 자리가 맞출 배수.
const PLACEMENT_ALIGNMENT: usize = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as usize;

//==============================================================================
/// 텍스처의 층 번호를 Direct3D 의 층과 깊이로. (3D 만 깊이다)
//==============================================================================
pub(crate) fn split_layer(shape: TextureShape, layer: u32) -> (u32, u32) {
	if matches!(shape, TextureShape::Volume(_)) { (0, layer) } else { (layer, 0) }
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

	//==============================================================================
	/// 크기가 같은 두 장을 통째로 옮기는지.
	//==============================================================================
	fn is_whole(&self) -> bool {
		let whole_rect = [0, 0, self.source.size[0] as i32, self.source.size[1] as i32];
		self.source.size == self.target.size && self.source_rect == whole_rect && self.target_rect == whole_rect
	}
}

/// 버퍼에 담은 한 장의 배치.
#[derive(Clone, Copy)]
struct Footprint {
	format: DXGI_FORMAT,
	size: [u32; 2],
	row_byte_count: usize,
}

//==============================================================================
/// 옮기기의 텍스처 쪽 자리. (자원을 빌리기만 한다)
//==============================================================================
fn locate_texture(resource: &TextureResource, subresource: u32) -> D3D12_TEXTURE_COPY_LOCATION {
	// SAFETY: 참조 수를 올리지 않고 포인터만 옮긴다. ManuallyDrop 이라 내리지도 않는다.
	D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy(resource.get_resource()) }, Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: subresource } }
}

//==============================================================================
/// 옮기기의 버퍼 쪽 자리. (자원을 빌리기만 한다)
//==============================================================================
fn locate_buffer(slice: &BufferSlice, footprint: Footprint) -> D3D12_TEXTURE_COPY_LOCATION {
	let placed_footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: slice.byte_offset as u64, Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: footprint.format, Width: footprint.size[0], Height: footprint.size[1], Depth: 1, RowPitch: footprint.row_byte_count as u32 } };
	// SAFETY: 위와 같다.
	D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy::<_, ManuallyDrop<Option<ID3D12Resource>>>(slice.chunk.get_resource()) }, Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: placed_footprint } }
}

impl DeviceState {
	//==============================================================================
	/// 행마다 빈틈을 두고 고리 버퍼에 담기.
	//==============================================================================
	fn stage_rows(&mut self, bytes: &[u8], row_byte_count: usize) -> Result<(BufferSlice, usize), String> {
		let row_count = bytes.len() / row_byte_count.max(1);
		let pitch = row_byte_count.next_multiple_of(ROW_ALIGNMENT);
		let slice = self.buffers.transient.allocate(pitch * row_count, PLACEMENT_ALIGNMENT, self.commands.read_serials())?;
		if pitch == row_byte_count {
			slice.write(0, bytes);
		}
		else {
			for (row_index, row) in bytes.chunks_exact(row_byte_count).enumerate() {
				slice.write(row_index * pitch, row);
			}
		}
		self.staged_byte_count += pitch * row_count;
		Ok((slice, pitch))
	}

	//==============================================================================
	/// 앞선 옮기기와 겹치는 자리에 쓰기 앞에 차례 지키기.
	//==============================================================================
	fn order_copies(&mut self, resource: &TextureResource, selection: Subresources, is_prelude: bool) {
		self.commands.transition(resource, selection, D3D12_RESOURCE_STATE_COPY_SOURCE, is_prelude);
		if !is_prelude {
			self.commands.flush_barriers();
		}
		self.commands.transition(resource, selection, D3D12_RESOURCE_STATE_COPY_DEST, is_prelude);
	}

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
		let (upload_bytes, upload_row_byte_count) = convert_upload(texture_format, format, bytes, region.size[0], row_byte_count, row_count);
		let stencil_bytes = (texture_format.has_stencil() && format.has_stencil()).then(|| split_stencil(bytes, region.size[0], row_byte_count, row_count));
		let result = if texture_format.has_stencil() || texture_format.is_depth() && (region.origin != [0, 0] || region.size != level_size) {
			self.upload_drawn_depth(texture, region, &upload_bytes, stencil_bytes.as_deref())
		}
		else {
			let selection = Subresources::new_single(region.level, slice_index);
			if is_ordered {
				self.order_copies(&resource, selection, is_prelude);
			}
			let size = [region.size[0].next_multiple_of(block_width), region.size[1].next_multiple_of(block_height)];
			self.upload_plane(&resource, texture_format, selection, [region.origin[0], region.origin[1], depth_plane], size, &upload_bytes, upload_row_byte_count, is_prelude)
		};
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
	/// 바꿔 둔 바이트를 한 하위 자원으로 옮기기. (스텐실이 없는 형식만)
	///
	/// # 인자
	/// - `resource`: 텍스처.
	/// - `format`: 텍스처의 형식.
	/// - `selection`: 하위 자원 하나.
	/// - `origin`: 대상의 자리. (가로, 세로, 깊이)
	/// - `size`: 네모의 크기. (블록의 배수)
	/// - `bytes`: 바이트. (행 사이에 빈틈이 없다)
	/// - `row_byte_count`: 행 하나의 바이트.
	/// - `is_prelude`: 앞 명령에 적는지.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn upload_plane(&mut self, resource: &TextureResource, format: TextureFormat, selection: Subresources, origin: [u32; 3], size: [u32; 2], bytes: &[u8], row_byte_count: usize, is_prelude: bool) -> Result<(), String> {
		let format_set = find_format_set(format).ok_or_else(|| format!("DirectX 12 장치: 형식 {:?} 이 없습니다.", format))?;
		self.commands.transition(resource, selection, D3D12_RESOURCE_STATE_COPY_DEST, is_prelude);
		let (slice, pitch) = self.stage_rows(bytes, row_byte_count)?;
		let list = if is_prelude { self.commands.open_prelude() } else { self.commands.open_ready_main() };
		let source = locate_buffer(&slice, Footprint { format: format_set.copied, size, row_byte_count: pitch });
		let target = locate_texture(resource, resource.read_subresource(selection.first_level, selection.first_slice, 0));
		// SAFETY: 네모가 텍스처 안인 것을 부르는 쪽이 보았고, 고리 버퍼는 이 명령이 끝날 때까지 다시 쓰지 않는다.
		unsafe {
			list.open().CopyTextureRegion(&target, origin[0], origin[1], origin[2], &source, None);
		}
		Ok(())
	}

	//==============================================================================
	/// 한 텍셀짜리 텍스처의 모든 층을 같은 바이트로 채우기.
	//==============================================================================
	pub(crate) fn fill_texel(&mut self, resource: &TextureResource, format: TextureFormat, bytes: &[u8]) -> Result<(), String> {
		for slice in 0..resource.select_all().slice_count {
			self.upload_plane(resource, format, Subresources::new_single(0, slice), [0, 0, 0], [1, 1], bytes, bytes.len(), true)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 깊이 텍스처에 그려서 쓰기. (임시 텍스처 둘에 올린 뒤 깊이와 스텐실을 네모로 그린다)
	/// - 깊이는 버퍼에서 한 장을 통째로만 옮길 수 있고, 스텐실이 있는 깊이는 면 하나만 버퍼에서 옮기면 다른 면이 망가지는 드라이버가 있다.
	//==============================================================================
	fn upload_drawn_depth(&mut self, texture: TextureHandle, region: &TextureRegion, bytes: &[u8], stencil_bytes: Option<&[u8]>) -> Result<(), String> {
		let Some(target) = self.create_texture_attachment(texture, region.level, region.layer)? else {
			return Ok(());
		};
		let [width, height] = region.size.map(|length| length as i32);
		let [left, bottom] = region.origin.map(|place| place as i32);
		let (source_rect, target_rect) = ([0, 0, width, height], [left, bottom, left + width, bottom + height]);
		// 스텐실이 없는 같은 크기의 깊이 형식. (24 비트 깊이는 둘 다 32 비트 실수로 놓인다)
		let depth_format = if target.format.has_stencil() { TextureFormat::Depth24 } else { target.format };
		let row_count = region.size[1] as usize;
		let source = self.create_filled_scratch(depth_format, region.size, bytes, bytes.len() / row_count)?;
		self.draw_plane_copy(&PlaneCopy { source, source_rect, target: target.clone(), target_rect, is_linear: false })?;
		if let Some(stencil_bytes) = stencil_bytes {
			let source = self.create_filled_scratch(TextureFormat::R8Uint, region.size, stencil_bytes, region.size[0] as usize)?;
			self.draw_stencil_copy(&PlaneCopy { source, source_rect, target, target_rect, is_linear: false })?;
		}
		if self.pass.is_open() {
			// 네모를 그려 판이 바뀌었다.
			self.pass.forget_targets();
		}
		Ok(())
	}

	//==============================================================================
	/// 바이트를 채운 임시 텍스처.
	//==============================================================================
	fn create_filled_scratch(&mut self, format: TextureFormat, size: [u32; 2], bytes: &[u8], row_byte_count: usize) -> Result<TargetAttachment, String> {
		let scratch = self.create_scratch(format, size)?;
		self.upload_plane(&scratch.resource, format, scratch.select(), [0, 0, 0], size, bytes, row_byte_count, true)?;
		Ok(scratch)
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
			self.commands.transition(&resource, source_selection, SAMPLED_STATE, false);
			let layer_count = read_layer_count(shape, level);
			for layer in 0..layer_count {
				let (slice, depth_plane) = split_layer(shape, layer);
				let view = if is_volume { self.builder.create_sampled_view(&resource, format, shape, source_selection)? } else { self.builder.create_plane_view(&resource, format, level - 1, slice, false, Aspect::Main)? };
				let attachment = self.builder.create_attachment(&resource, format, target_size, 1, level, slice, is_volume.then_some(depth_plane), true)?;
				let quad = Quad {
					source_rect: [0.0, 0.0, source_size[0] as f32, source_size[1] as f32],
					depth: if is_volume { (depth_plane as f32 + 0.5) / layer_count as f32 } else { 0.0 },
					choice: 1,
					..Quad::new(if is_volume { QuadKind::Volume } else { QuadKind::Float }, target_signature, target_size)
				};
				self.draw_quad(&attachment, &quad, Some(&view))?;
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
		let mut attachment = self.builder.create_attachment(&record.resource, record.format, read_level_size(record.size, level), 1, level, slice, volume_plane, record.is_target)?;
		attachment.handle = Some(texture);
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
		let is_same_format = find_format_set(copy.source.format) == find_format_set(copy.target.format) && is_alpha_ignored(copy.source.format) == is_alpha_ignored(copy.target.format);
		if copy.source.sample_count > 1 && copy.target.sample_count == 1 && !is_depth {
			if is_same_format && copy.is_whole() && !copy.target.is_volume {
				self.resolve_color(&copy.source, &copy.target);
				return Ok(());
			}
			// 판의 일부만 풀거나 형식이 다르다. 임시 판에 통째로 풀고 거기서 옮긴다.
			let scratch = self.create_scratch(copy.source.format, copy.source.size)?;
			self.resolve_color(&copy.source, &scratch);
			copy.source = scratch;
		}
		if is_same_format && copy.source.sample_count == copy.target.sample_count && copy.is_direct() && !self.is_same_plane(&copy) {
			let is_stencil_format = copy.target.format.has_stencil();
			if is_stencil_format && is_main_aspect && is_stencil && copy.is_whole() && copy.source.resource.count_subresources() == 2 && copy.target.resource.count_subresources() == 2 {
				self.copy_resource(&copy.source, &copy.target);
				return Ok(());
			}
			// 스텐실이 있는 깊이의 면 하나만 옮기는 것은 그려서 한다. (면을 가리지 않고 둘 다 옮기는 드라이버가 있다)
			if !is_stencil_format && (copy.is_whole() || !is_depth && copy.source.sample_count == 1) {
				self.copy_region(&copy.source, copy.source_rect, &copy.target, [copy.target_rect[0] as u32, copy.target_rect[1] as u32]);
				return Ok(());
			}
		}
		assert!(copy.target.sample_count == 1 && (copy.source.sample_count == 1 || is_depth), "GraphicsDevice::blit: 멀티샘플 판끼리는 크기와 형식이 같고 통째일 때만 옮깁니다. ({:?} 에서 {:?})", copy.source.format, copy.target.format);
		if copy.source.is_volume || self.is_same_plane(&copy) {
			// 3D 의 한 깊이는 보기로 읽지 못하고, 같은 장은 읽으면서 그리지 못한다. 임시 판으로 옮겨 읽는다.
			let scratch = self.create_scratch(copy.source.format, copy.source.size)?;
			if copy.source.format.has_stencil() {
				self.copy_resource(&copy.source, &scratch);
			}
			else {
				self.copy_region(&copy.source, [0, 0, copy.source.size[0] as i32, copy.source.size[1] as i32], &scratch, [0, 0]);
			}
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
	/// 하위 자원의 수와 크기와 형식이 같은 자원을 통째로 옮기기. (깊이와 스텐실이 함께 간다)
	//==============================================================================
	fn copy_resource(&mut self, source: &TargetAttachment, target: &TargetAttachment) {
		self.commands.transition(&source.resource, source.resource.select_all(), D3D12_RESOURCE_STATE_COPY_SOURCE, false);
		self.commands.transition(&target.resource, target.resource.select_all(), D3D12_RESOURCE_STATE_COPY_DEST, false);
		let list = self.commands.open_ready_main();
		// SAFETY: 두 자원의 꼴이 같다.
		unsafe {
			list.open().CopyResource(target.resource.get_resource(), source.resource.get_resource());
		}
	}

	//==============================================================================
	/// 같은 형식의 네모를 GPU 의 옮기기로. (스텐실이 없는 형식만, 깊이와 멀티샘플은 통째로만 부른다)
	//==============================================================================
	fn copy_region(&mut self, source: &TargetAttachment, source_rect: [i32; 4], target: &TargetAttachment, target_origin: [u32; 2]) {
		self.commands.transition(&source.resource, source.select(), D3D12_RESOURCE_STATE_COPY_SOURCE, false);
		self.commands.transition(&target.resource, target.select(), D3D12_RESOURCE_STATE_COPY_DEST, false);
		let list = self.commands.open_ready_main();
		let [left, bottom, right, top] = source_rect.map(|place| place as u32);
		let source_box = D3D12_BOX { left, top: bottom, front: source.depth_plane, right, bottom: top, back: source.depth_plane + 1 };
		let is_whole_only = source.format.is_depth() || source.sample_count > 1;
		let (source_location, target_location) = (locate_texture(&source.resource, source.read_subresource()), locate_texture(&target.resource, target.read_subresource()));
		// SAFETY: 두 네모가 두 텍스처 안인 것을 부르는 쪽이 보았다.
		unsafe {
			list.open().CopyTextureRegion(&target_location, target_origin[0], target_origin[1], target.depth_plane, &source_location, (!is_whole_only).then_some(&raw const source_box));
		}
	}

	//==============================================================================
	/// 색 한 장을 통째로 풀기. (크기와 형식이 같은 한 장에)
	//==============================================================================
	pub(crate) fn resolve_color(&mut self, source: &TargetAttachment, target: &TargetAttachment) {
		self.commands.transition(&source.resource, source.select(), D3D12_RESOURCE_STATE_RESOLVE_SOURCE, false);
		self.commands.transition(&target.resource, target.select(), D3D12_RESOURCE_STATE_RESOLVE_DEST, false);
		let list = self.commands.open_ready_main();
		let format = find_format_set(target.format).map_or(DXGI_FORMAT_UNKNOWN, |format_set| format_set.target);
		// SAFETY: 두 장의 크기와 형식이 같다.
		unsafe {
			list.open().ResolveSubresource(target.resource.get_resource(), target.read_subresource(), source.resource.get_resource(), source.read_subresource(), format);
		}
	}

	//==============================================================================
	/// 원본의 한 장을 셰이더가 읽는 보기로.
	//==============================================================================
	fn open_source_view(&mut self, source: &TargetAttachment, aspect: Aspect) -> Result<Rc<Descriptor>, String> {
		self.commands.transition(&source.resource, source.select(), SAMPLED_STATE, false);
		self.builder.create_plane_view(&source.resource, source.format, source.level, source.slice, source.sample_count > 1, aspect)
	}

	//==============================================================================
	/// 색이나 깊이 한 장을 네모로 그려 옮기기.
	//==============================================================================
	fn draw_plane_copy(&mut self, copy: &PlaneCopy) -> Result<(), String> {
		// 대상이 판에 붙일 수 있게 지은 텍스처가 아니면 임시 판에 그려 옮긴다.
		let is_drawable = copy.target.view.is_some();
		let whole_rect = [0, 0, copy.target.size[0] as i32, copy.target.size[1] as i32];
		let target = if is_drawable { copy.target.clone() } else { self.create_scratch(copy.target.format, copy.target.size)? };
		if !is_drawable {
			self.copy_region(&copy.target, whole_rect, &target, [0, 0]);
		}
		let kind = match (copy.source.format.is_depth(), copy.source.format.is_integer(), copy.source.sample_count > 1) {
			(true, _, true) => QuadKind::MultisampleDepth,
			(true, _, false) => QuadKind::Depth,
			(false, true, _) => QuadKind::Integer,
			(false, false, _) => QuadKind::Float,
		};
		let view = self.open_source_view(&copy.source, Aspect::Main)?;
		let quad = Quad { target_rect: copy.target_rect.map(|place| place as f32), source_rect: copy.source_rect.map(|place| place as f32), choice: u32::from(copy.is_linear), ..Quad::new(kind, describe_plane(&target), target.size) };
		self.draw_quad(&target, &quad, Some(&view))?;
		if !is_drawable {
			self.copy_region(&target, whole_rect, &copy.target, [0, 0]);
		}
		Ok(())
	}

	//==============================================================================
	/// 다 그린 화면을 위아래로 돌려 창의 버퍼에 그리고, 버퍼를 넘길 수 있는 상태로 두기.
	/// - 화면은 첫 행이 아래이고 창의 버퍼는 첫 행이 위다. 화소마다 그대로 옮긴다.
	///
	/// # 인자
	/// - `screen`: 화면의 색. (표본 하나, 버퍼와 같은 크기)
	/// - `window_buffer`: 창의 버퍼.
	/// - `is_kept`: 그린 버퍼의 사본을 남기는지. (시험용)
	///
	/// # 돌려줌
	/// 남긴 사본. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn draw_window_buffer(&mut self, screen: TargetAttachment, window_buffer: &TargetAttachment, is_kept: bool) -> Result<Option<TargetAttachment>, String> {
		let [width, height] = screen.size.map(|length| length as i32);
		self.draw_plane_copy(&PlaneCopy { source: screen, source_rect: [0, height, width, 0], target: window_buffer.clone(), target_rect: [0, 0, width, height], is_linear: false })?;
		let kept_copy = if is_kept { Some(self.create_scratch(window_buffer.format, window_buffer.size)?) } else { None };
		if let Some(kept_copy) = &kept_copy {
			self.copy_region(window_buffer, [0, 0, width, height], kept_copy, [0, 0]);
		}
		self.commands.transition(&window_buffer.resource, window_buffer.select(), D3D12_RESOURCE_STATE_PRESENT, false);
		Ok(kept_copy)
	}

	//==============================================================================
	/// 스텐실 한 장을 네모로 그려 옮기기. (네모를 0 으로 비우고 비트마다 한 번씩)
	//==============================================================================
	fn draw_stencil_copy(&mut self, copy: &PlaneCopy) -> Result<(), String> {
		let kind = if copy.source.sample_count > 1 { QuadKind::MultisampleStencilBit } else { QuadKind::StencilBit };
		let view = self.open_source_view(&copy.source, Aspect::Stencil)?;
		let target_rect = copy.target_rect.map(|place| place as f32);
		let clear_quad = Quad { target_rect, stencil_reference: 0, stencil_write_mask: u8::MAX, ..Quad::new(QuadKind::ClearStencil, describe_plane(&copy.target), copy.target.size) };
		self.draw_quad(&copy.target, &clear_quad, None)?;
		for bit in 0..8 {
			let quad = Quad { target_rect, source_rect: copy.source_rect.map(|place| place as f32), choice: 1 << bit, stencil_reference: u8::MAX, stencil_write_mask: 1 << bit, ..Quad::new(kind, describe_plane(&copy.target), copy.target.size) };
			self.draw_quad(&copy.target, &quad, Some(&view))?;
		}
		Ok(())
	}

	//==============================================================================
	/// 같은 형식과 크기의 임시 판. (이 명령이 끝나면 놓인다)
	//==============================================================================
	fn create_scratch(&mut self, format: TextureFormat, size: [u32; 2]) -> Result<TargetAttachment, String> {
		let resource = self.builder.create_resource("vanilla-engine 옮기기", &ResourcePlan { format, shape: TextureShape::Flat, size, level_count: 1, sample_count: 1, is_target: true })?;
		self.commands.initialize_target(&resource);
		self.builder.create_attachment(&resource, format, size, 1, 0, 0, None, true)
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (그 판의 패스가 열려 있으면 닫으면서)
	//==============================================================================
	pub(crate) fn resolve_targets(&mut self, descriptor: &ResolveDescriptor) {
		if descriptor.target.is_none() {
			self.is_screen_used = true;
		}
		let mut discarded_list = if self.pass.is_open() { self.close_pass_to_resolve(descriptor) } else { Vec::new() };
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
			let is_all_resolved = is_main_aspect && (is_stencil || !source.format.has_stencil());
			if descriptor.is_source_discarded && is_all_resolved && discarded_list.iter().all(|attachment| !Rc::ptr_eq(&attachment.resource, &source.resource)) {
				discarded_list.push(source.clone());
			}
			self.copy_plane(PlaneCopy { source, source_rect: rect, target, target_rect: rect, is_linear: false }, is_main_aspect, is_stencil);
		}
		for attachment in discarded_list {
			self.discard_contents(&attachment);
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
		let chunk = BufferChunk::new(&self.device, &self.commands.graveyard, "vanilla-engine 읽기", byte_count, D3D12_HEAP_TYPE_READBACK).unwrap_or_else(|error| panic!("{}", error));
		// 앞 명령이 쓴 것을 읽는다. (버퍼에는 앞 명령만 쓴다)
		slice.mark_used(self.commands.get_serial());
		chunk.last_use_serial.set(self.commands.get_serial());
		self.commands.transition_static(&slice.chunk, D3D12_RESOURCE_STATE_COPY_SOURCE, false);
		// SAFETY: 두 자리 모두 버퍼 안이다.
		unsafe {
			self.commands.open_prelude().open().CopyBufferRegion(chunk.get_resource(), 0, slice.chunk.get_resource(), slice.byte_offset as u64, byte_count as u64);
		}
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		BufferSlice::new_whole(chunk).read(byte_count).to_vec()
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
		let Some(format_set) = find_format_set(attachment.format).filter(|_| !matches!(attachment.format, TextureFormat::Compressed(_, _))) else {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 판은 읽지 못합니다.", attachment.format));
		};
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
		let pitch = stored_row_byte_count.next_multiple_of(ROW_ALIGNMENT);
		let chunk = BufferChunk::new(&self.device, &self.commands.graveyard, "vanilla-engine 읽기", pitch * clipped_height as usize, D3D12_HEAP_TYPE_READBACK)?;
		chunk.last_use_serial.set(self.commands.get_serial());
		let slice = BufferSlice::new_whole(chunk);
		self.commands.transition(&attachment.resource, attachment.select(), D3D12_RESOURCE_STATE_COPY_SOURCE, false);
		let list = self.commands.open_ready_main();
		let source_box = D3D12_BOX { left: clipped_left, top: clipped_bottom, front: attachment.depth_plane, right: clipped_left + clipped_width, bottom: clipped_bottom + clipped_height, back: attachment.depth_plane + 1 };
		let target_location = locate_buffer(&slice, Footprint { format: format_set.copied, size: [clipped_width, clipped_height], row_byte_count: pitch });
		let source_location = locate_texture(&attachment.resource, attachment.read_subresource());
		// SAFETY: 네모를 판 안으로 잘랐고 버퍼의 크기가 그 행들과 같다.
		unsafe {
			list.open().CopyTextureRegion(&target_location, 0, 0, 0, &source_location, Some(&source_box));
		}
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		let stored_bytes = slice.read(pitch * clipped_height as usize);
		let (skipped_left, skipped_bottom) = ((clipped_left as i32 - left) as usize, (clipped_bottom as i32 - bottom) as usize);
		let texel_byte_count = format.read_block_size().2 as usize;
		for (row_index, stored_row) in stored_bytes.chunks_exact(pitch).enumerate() {
			let start = (row_index + skipped_bottom) * row_byte_count + skipped_left * texel_byte_count;
			convert_read(attachment.format, &stored_row[..stored_row_byte_count], format, &mut bytes[start..start + clipped_width as usize * texel_byte_count]);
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
