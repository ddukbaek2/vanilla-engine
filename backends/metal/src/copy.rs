//==============================================================================
//! 올리기, 옮기기, 풀기, 읽기, 밉맵.
//! - 올리기는 고리 버퍼에 바이트를 담고 GPU 가 텍스처로 옮긴다. 이 묶음의 본 명령이 아직 쓰지 않은 텍스처면 앞 명령에 적어 연 패스를 끊지 않는다. 이미 쓴 텍스처면 본 명령에 차례대로 적고, 패스가 열려 있으면 끊는다.
//! - 옮기기는 형식과 크기가 같으면 GPU 의 옮기기로, 다르면 네모를 그려 한다. 멀티샘플 원본에서 크기를 바꾸지 않고 옮기면 그 네모의 표본만 읽어 평균하고, 아니면 먼저 통째로 푼다.
//! - 화면은 첫 행이 위라(pass.rs), 화면과 렌더 판 사이의 옮기기는 화면 쪽 네모를 뒤집어 늘 그려서 한다. 화면 읽기는 행의 차례를 돌려 담는다.
//==============================================================================
use crate::device::{DeviceState, ResolveSet};
use crate::format::find_pixel_format;
use crate::memory::{BufferChunk, BufferSlice};
use crate::pass::{clip_rect, flip_clipped_rect};
use crate::quads::{CopyKind, CopySource};
use crate::texture::{allocate_texture, describe_plane, read_layer_count, read_level_size, TargetAttachment, TextureRecord};
use objc2::rc::autoreleasepool;
use objc2_metal::{MTLBlitCommandEncoder, MTLBlitOption, MTLCommandBuffer, MTLCommandEncoder, MTLLoadAction, MTLMultisampleDepthResolveFilter, MTLOrigin, MTLRenderPassDescriptor, MTLSize, MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureType, MTLTextureUsage};
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{convert_read, convert_upload, is_alpha_ignored, split_stencil};

/// 앞 명령에 쌓인 올리기를 먼저 내는 바이트. (올리기가 몰려도 메모리가 끝없이 쌓이지 않게)
const MAXIMUM_STAGED_BYTE_COUNT: usize = 64 * 1024 * 1024;

//==============================================================================
/// 깊이까지 셋인 자리.
//==============================================================================
const fn new_origin(x: u32, y: u32, z: u32) -> MTLOrigin {
	MTLOrigin { x: x as usize, y: y as usize, z: z as usize }
}

//==============================================================================
/// 한 장의 크기.
//==============================================================================
const fn new_size(width: u32, height: u32) -> MTLSize {
	MTLSize { width: width as usize, height: height as usize, depth: 1 }
}

//==============================================================================
/// 텍스처의 층 번호를 Metal 의 층과 깊이로. (3D 만 깊이다)
//==============================================================================
fn split_layer(shape: TextureShape, layer: u32) -> (u32, u32) {
	if matches!(shape, TextureShape::Volume(_)) { (0, layer) } else { (layer, 0) }
}

//==============================================================================
/// 화면 쪽 네모를 위아래로 뒤집기. (왼쪽, 아래, 오른쪽, 위 를 왼쪽, 위, 오른쪽, 아래 의 행으로, 위아래가 뒤집힌 네모가 된다)
//==============================================================================
fn flip_edge_rect([left, bottom, right, top]: [i32; 4], screen_height: u32) -> [i32; 4] {
	[left, screen_height as i32 - bottom, right, screen_height as i32 - top]
}

//==============================================================================
/// 옮기기의 두 네모를 텍스처의 행으로. (화면인 쪽만 뒤집는다, 둘 다 화면이면 함께 뒤집히므로 그대로 둔 것과 같다)
//==============================================================================
fn read_blit_rects(descriptor: &BlitDescriptor, source: &TargetAttachment, target: &TargetAttachment) -> ([i32; 4], [i32; 4]) {
	let source_rect = if descriptor.source.is_none() { flip_edge_rect(descriptor.source_rect, source.size[1]) } else { descriptor.source_rect };
	let target_rect = if descriptor.target.is_none() { flip_edge_rect(descriptor.target_rect, target.size[1]) } else { descriptor.target_rect };
	(source_rect, target_rect)
}

/// 멀티샘플 화면을 언제 푸는지. (푼 그림이 있어야 했던 패스를 적어, 다음 프레임에서 그 패스만 닫으면서 푼다)
/// - 풀 자리를 걸고 연 패스는 닫을 때 늘 풀어야 하고, 이어 그릴 패스면 표본까지 남겨 두 배로 비싸다. 걸지 않고 연 패스가 마지막이면 뒤에 따로 푸는 패스가 하나 는다. 프레임의 패스는 대개 앞 프레임과 같아 둘 다 드물다.
/// - 앞 프레임에 없던 차례의 패스는 이 프레임에서 앞서 그린 패스의 푼 그림이 쓰였는지를 따른다. 화면이 바뀌어 패스가 갑자기 는 프레임이 그것이다. 모두 걸고 열면 쓰지 않을 그림을 패스마다 풀어, 섞기 모드 예순여덟을 한꺼번에 그리기 시작한 프레임 하나의 GPU 시간이 86 ms 였다. (그 뒤의 프레임은 24 ms, 이렇게 고르면 첫 프레임도 24 ms)
#[derive(Default)]
pub(crate) struct ScreenResolves {
	/// 이 프레임에서 연 화면 패스의 수.
	pass_count: usize,
	/// 앞 프레임에서 연 수.
	previous_pass_count: usize,
	/// 이 프레임에서 마지막으로 그린 패스의 번호. (열기만 하고 그리지 않은 것은 뺀다)
	drawn_index: Option<usize>,
	/// 이 프레임에서 뒤에 푼 그림이 있어야 했던 패스의 번호. (작은 것부터)
	needed_list: Vec<usize>,
	previous_needed_list: Vec<usize>,
	/// 푼 그림이 화면의 지금 그림인지.
	is_resolved: bool,
}

impl ScreenResolves {
	//==============================================================================
	/// 화면의 패스를 하나 열기.
	///
	/// # 돌려줌
	/// 풀 자리를 걸고 열지. (앞 프레임에 있던 차례면 그때처럼, 없던 차례면 이 프레임에서 마지막으로 그린 패스처럼 한다. 아직 그린 것이 없으면 건다)
	//==============================================================================
	pub(crate) fn open_pass(&mut self) -> bool {
		let index = self.pass_count;
		self.pass_count += 1;
		if index < self.previous_pass_count {
			return self.previous_needed_list.binary_search(&index).is_ok();
		}
		self.drawn_index.is_none_or(|drawn_index| self.needed_list.last() == Some(&drawn_index))
	}

	//==============================================================================
	/// 화면에 그린 패스를 닫기.
	///
	/// # 인자
	/// - `is_resolved`: 닫으면서 푸는지.
	//==============================================================================
	pub(crate) fn close_pass(&mut self, is_resolved: bool) {
		self.drawn_index = self.pass_count.checked_sub(1);
		self.is_resolved = is_resolved;
	}

	//==============================================================================
	/// 패스가 아닌 것으로 화면을 고쳤다고 적기. (푼 그림이 낡았다)
	//==============================================================================
	fn mark_stale(&mut self) {
		self.is_resolved = false;
	}

	//==============================================================================
	/// 푼 그림이 있어야 한다고 적기.
	///
	/// # 돌려줌
	/// 지금 풀어야 하는지. (이미 풀었으면 거짓)
	//==============================================================================
	fn note_need(&mut self) -> bool {
		if let Some(index) = self.drawn_index.filter(|index| self.needed_list.last() != Some(index)) {
			self.needed_list.push(index);
		}
		!std::mem::replace(&mut self.is_resolved, true)
	}

	//==============================================================================
	/// 프레임 닫기.
	//==============================================================================
	pub(crate) fn end_frame(&mut self) {
		self.previous_pass_count = std::mem::take(&mut self.pass_count);
		self.drawn_index = None;
		std::mem::swap(&mut self.previous_needed_list, &mut self.needed_list);
		self.needed_list.clear();
	}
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
	/// 멀티샘플 원본의 표본을 셰이더로 평균해 옮길 수 있는지. (0 ~ 1 색을 형식과 크기를 바꾸지 않고, 뒤집는 것은 된다)
	/// - 반 정밀도와 sRGB 는 셰이더가 낸 값을 담는 반올림이 GPU 가 푸는 것과 갈려 뺀다.
	//==============================================================================
	fn can_read_samples(&self) -> bool {
		let read_lengths = |[left, bottom, right, top]: [i32; 4]| [(right - left).abs(), (top - bottom).abs()];
		let is_supported = matches!(self.source.format, TextureFormat::Rgba8Unorm | TextureFormat::Rgb8Unorm | TextureFormat::R8Unorm | TextureFormat::Rgb10A2Unorm) && self.source.format == self.target.format;
		self.source.sample_count > 1 && self.target.sample_count == 1 && is_supported && read_lengths(self.source_rect) == read_lengths(self.target_rect)
	}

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
		let [level_width, level_height] = read_level_size(record.size, region.level);
		assert!(region.level < record.level_count && region.layer < read_layer_count(record.shape, region.level) && region.origin[0] + region.size[0] <= level_width.next_multiple_of(format.read_block_size().0) && region.origin[1] + region.size[1] <= level_height.next_multiple_of(format.read_block_size().1), "GraphicsDevice::write_texture: '{}' 의 밖에 쓰려고 합니다. ({:?}, 텍스처 {} x {}, 단계 {}, {:?})", record.label, region, record.size[0], record.size[1], record.level_count, record.shape);
		let (serial, completed_serial) = (self.commands.get_serial(), self.commands.get_completed_serial());
		let texture_format = record.format;
		let (upload_bytes, upload_row_byte_count) = convert_upload(texture_format, format, bytes, region.size[0], row_byte_count, row_count);
		let slice = self.transient.upload(&upload_bytes, serial, completed_serial).unwrap_or_else(|error| panic!("{}", error));
		self.staged_byte_count += upload_bytes.len();
		let stencil_slice = (texture_format.has_stencil() && format.has_stencil()).then(|| self.transient.upload(&split_stencil(bytes, region.size[0], row_byte_count, row_count), serial, completed_serial).unwrap_or_else(|error| panic!("{}", error)));
		let is_used = record.last_use_serial.get() == serial;
		if is_used {
			self.suspend_pass();
		}
		let Some(record) = self.texture_table.get(texture.read_index()) else {
			return;
		};
		autoreleasepool(|_| {
			let blit = if is_used { self.commands.open_main_blit() } else { self.commands.open_prelude_blit() };
			let (slice_index, depth_plane) = split_layer(record.shape, region.layer);
			// 압축 텍스처의 끝 블록은 텍스처의 크기까지만 옮긴다.
			let size = new_size(region.size[0].min(level_width - region.origin[0]), region.size[1].min(level_height - region.origin[1]));
			let copy = |slice: &BufferSlice, row_byte_count: usize, option: MTLBlitOption| {
				// SAFETY: 네모가 텍스처 안인 것을 위에서 보았고, 고리 버퍼는 이 명령이 끝날 때까지 다시 쓰지 않는다.
				unsafe {
					blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin_options(&slice.chunk.buffer, slice.byte_offset, row_byte_count, row_byte_count * row_count, size, &record.texture, slice_index as usize, region.level as usize, new_origin(region.origin[0], region.origin[1], depth_plane), option);
				}
			};
			if texture_format.has_stencil() {
				copy(&slice, upload_row_byte_count, MTLBlitOption::DepthFromDepthStencil);
				if let Some(stencil_slice) = &stencil_slice {
					copy(stencil_slice, region.size[0] as usize, MTLBlitOption::StencilFromDepthStencil);
				}
			}
			else {
				copy(&slice, upload_row_byte_count, MTLBlitOption::empty());
			}
		});
		if self.staged_byte_count > MAXIMUM_STAGED_BYTE_COUNT {
			self.staged_byte_count = 0;
			self.commands.commit_prelude();
			if !self.pass.has_encoder() && !self.pass.is_open() {
				self.commands.submit();
			}
		}
	}

	//==============================================================================
	/// 밉 단계 짓기. (읽을 첫 단계부터 끝 단계까지)
	//==============================================================================
	pub(crate) fn build_mipmap(&mut self, texture: TextureHandle) {
		let serial = self.commands.get_serial();
		let Some(record) = self.texture_table.get(texture.read_index()) else {
			return;
		};
		let first_level = u32::from(record.sampler.level_range[0]).min(record.level_count - 1);
		if record.level_count - first_level < 2 {
			return;
		}
		assert!(!record.format.is_depth() && !record.format.is_integer() && !matches!(record.format, TextureFormat::Compressed(_, _)), "GraphicsDevice::generate_mipmap: '{}' 의 형식 {:?} 은 밉맵을 짓지 못합니다.", record.label, record.format);
		record.last_use_serial.set(serial);
		autoreleasepool(|_| {
			let blit = self.commands.open_main_blit();
			if first_level == 0 {
				blit.generateMipmapsForTexture(&record.texture);
				return;
			}
			let slice_count = if matches!(record.shape, TextureShape::Volume(_)) { 1 } else { read_layer_count(record.shape, 0) };
			let view = record.create_view(crate::texture::read_texture_type(record.shape), [first_level, record.level_count - first_level], [0, slice_count]).unwrap_or_else(|error| panic!("{}", error));
			blit.generateMipmapsForTexture(&view);
		});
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
	/// 읽을 색 한 장. (화면이 멀티샘플이면 풀어 둔 색, 풀지 않았으면 여기서 푼다)
	//==============================================================================
	fn open_source_color(&mut self, source: Option<RenderTargetHandle>, color_index: usize) -> Option<TargetAttachment> {
		if source.is_none() && color_index == 0 { self.open_screen_color() } else { self.find_attachment(source, Some(color_index)) }
	}

	//==============================================================================
	/// 화면을 표본 하나로 푼 색. (멀티샘플이 아니면 화면 그대로)
	/// - 화면의 마지막 패스가 닫으면서 풀었으면 그대로 쓰고, 아니면 여기서 푼다. 어느 패스 뒤에 풀 것이 있었는지 적어 두어, 다음 프레임은 그 패스만 풀 자리를 걸고 연다. (ScreenResolves)
	//==============================================================================
	pub(crate) fn open_screen_color(&mut self) -> Option<TargetAttachment> {
		let screen = self.find_target(None)?;
		let color = screen.color_list.first().cloned().flatten()?;
		let Some(resolved_color) = screen.resolve_scratch_list.first().cloned().flatten() else {
			return Some(color);
		};
		if self.screen_resolves.note_need() {
			self.resolve_plane(&color, &resolved_color, true, false, false);
		}
		Some(resolved_color)
	}

	//==============================================================================
	/// 붙은 텍스처를 이 묶음에서 쓴다고 적기.
	//==============================================================================
	fn mark_plane_used(&self, attachment: &TargetAttachment) {
		if let Some(record) = attachment.handle.and_then(|handle| self.texture_table.get(handle.read_index())) {
			record.last_use_serial.set(self.commands.get_serial());
		}
	}

	//==============================================================================
	/// 판에서 판으로 옮기기.
	//==============================================================================
	pub(crate) fn blit_targets(&mut self, descriptor: &BlitDescriptor) {
		self.is_screen_changed |= descriptor.target.is_none();
		if descriptor.is_color {
			let source = self.find_attachment(descriptor.source, Some(descriptor.source_attachment_index));
			let target = self.find_attachment(descriptor.target, Some(descriptor.target_attachment_index));
			if let (Some(source), Some(target)) = (source, target) {
				let (source_rect, target_rect) = read_blit_rects(descriptor, &source, &target);
				let copy = PlaneCopy { source, source_rect, target, target_rect, is_linear: descriptor.is_linear };
				self.copy_color(copy, descriptor.source.is_none());
			}
			if descriptor.target.is_none() {
				self.screen_resolves.mark_stale();
			}
		}
		if descriptor.is_depth || descriptor.is_stencil {
			if let (Some(source), Some(target)) = (self.find_attachment(descriptor.source, None), self.find_attachment(descriptor.target, None)) {
				let has_stencil = source.format.has_stencil() && target.format.has_stencil();
				let (source_rect, target_rect) = read_blit_rects(descriptor, &source, &target);
				self.copy_plane(PlaneCopy { source, source_rect, target, target_rect, is_linear: false }, descriptor.is_depth, descriptor.is_stencil && has_stencil);
			}
		}
	}

	//==============================================================================
	/// 색 한 장 옮기기.
	/// - 멀티샘플 원본에서 크기를 바꾸지 않고 옮길 때는 그 네모의 표본만 읽는다. 통째로 푸는 것보다 싸다. (화면에서 작은 네모를 예순여덟 번 떠 오는 프레임의 GPU 시간이 31.7 ms 에서 11.4 ms)
	///
	/// # 인자
	/// - `copy`: 옮길 것. (원본은 풀지 않은 것)
	/// - `is_screen_source`: 원본이 화면인지.
	//==============================================================================
	fn copy_color(&mut self, mut copy: PlaneCopy, is_screen_source: bool) {
		if copy.can_read_samples() {
			self.mark_plane_used(&copy.source);
			self.mark_plane_used(&copy.target);
			self.draw_plane_copy(&copy, false);
			return;
		}
		if is_screen_source && copy.source.sample_count > 1 {
			match self.open_screen_color() {
				Some(resolved_color) => copy.source = resolved_color,
				None => return,
			}
		}
		self.copy_plane(copy, true, false);
	}

	//==============================================================================
	/// 한 장 옮기기.
	///
	/// # 인자
	/// - `copy`: 옮길 것.
	/// - `is_main_aspect`: 색이나 깊이를 옮긴다.
	/// - `is_stencil`: 스텐실을 옮긴다.
	//==============================================================================
	fn copy_plane(&mut self, mut copy: PlaneCopy, is_main_aspect: bool, is_stencil: bool) {
		if !is_main_aspect && !is_stencil {
			return;
		}
		if copy.source.sample_count > 1 && copy.target.sample_count == 1 {
			// 판의 일부만 풀거나 형식이 다르다. 임시 판에 통째로 풀고 거기서 옮긴다.
			copy.source = self.resolve_to_scratch(&copy.source);
		}
		self.mark_plane_used(&copy.source);
		self.mark_plane_used(&copy.target);
		let is_same_format = find_pixel_format(copy.source.format) == find_pixel_format(copy.target.format) && is_alpha_ignored(copy.source.format) == is_alpha_ignored(copy.target.format) && copy.source.sample_count == copy.target.sample_count;
		let is_whole_aspect = is_main_aspect && (is_stencil || !copy.target.format.has_stencil());
		if is_same_format && is_whole_aspect && copy.is_direct() {
			let [left, bottom, right, top] = copy.source_rect;
			// SAFETY: 두 네모가 두 텍스처 안인 것을 is_direct 가 보았다.
			autoreleasepool(|_| unsafe {
				self.commands.open_main_blit().copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
					&copy.source.texture, copy.source.slice as usize, copy.source.level as usize, new_origin(left as u32, bottom as u32, copy.source.depth_plane), new_size((right - left) as u32, (top - bottom) as u32),
					&copy.target.texture, copy.target.slice as usize, copy.target.level as usize, new_origin(copy.target_rect[0] as u32, copy.target_rect[1] as u32, copy.target.depth_plane),
				);
			});
			return;
		}
		assert!(copy.source.sample_count == 1 && copy.target.sample_count == 1, "GraphicsDevice::blit: 멀티샘플 판끼리는 크기와 형식이 같고 통째일 때만 옮깁니다. ({:?} 에서 {:?})", copy.source.format, copy.target.format);
		if is_main_aspect {
			self.draw_plane_copy(&copy, false);
		}
		if is_stencil {
			self.draw_plane_copy(&copy, true);
		}
	}

	//==============================================================================
	/// 네모를 그려 한 장 옮기기.
	//==============================================================================
	fn draw_plane_copy(&mut self, copy: &PlaneCopy, is_stencil: bool) {
		autoreleasepool(|_| {
			let source = &copy.source;
			let stencil_slice = is_stencil.then(|| self.extract_stencil(source));
			let kind = match (is_stencil, source.format.is_depth(), source.format.is_integer()) {
				(true, _, _) => CopyKind::Stencil,
				(false, true, _) => CopyKind::Depth,
				(false, false, true) => CopyKind::Integer,
				(false, false, false) if source.sample_count > 1 => CopyKind::Samples,
				(false, false, false) => CopyKind::Float,
			};
			let view = (!is_stencil).then(|| self.create_plane_view(source));
			// 대상이 그릴 수 있게 지은 텍스처가 아니면 임시 판에 그려 옮긴다.
			let is_drawable = copy.target.texture.usage().contains(MTLTextureUsage::RenderTarget);
			let target = if is_drawable { copy.target.clone() } else { self.create_scratch(copy.target.format, copy.target.size) };
			if !is_drawable {
				self.copy_whole(&copy.target, &target);
			}
			let descriptor = MTLRenderPassDescriptor::new();
			let mut signature = TargetSignature::EMPTY;
			if target.format.is_depth() {
				signature.depth_stencil = Some(target.format);
				let depth_descriptor = descriptor.depthAttachment();
				depth_descriptor.setTexture(Some(&target.texture));
				depth_descriptor.setLevel(target.level as usize);
				depth_descriptor.setSlice(target.slice as usize);
				depth_descriptor.setLoadAction(MTLLoadAction::Load);
				depth_descriptor.setStoreAction(MTLStoreAction::Store);
				if target.format.has_stencil() {
					let stencil_descriptor = descriptor.stencilAttachment();
					stencil_descriptor.setTexture(Some(&target.texture));
					stencil_descriptor.setLevel(target.level as usize);
					stencil_descriptor.setSlice(target.slice as usize);
					stencil_descriptor.setLoadAction(MTLLoadAction::Load);
					stencil_descriptor.setStoreAction(MTLStoreAction::Store);
				}
			}
			else {
				signature.colors[0] = Some(target.format);
				// SAFETY: 첫 색 판이다.
				let color_descriptor = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
				color_descriptor.setTexture(Some(&target.texture));
				color_descriptor.setLevel(target.level as usize);
				color_descriptor.setSlice(target.slice as usize);
				color_descriptor.setDepthPlane(target.depth_plane as usize);
				color_descriptor.setLoadAction(MTLLoadAction::Load);
				color_descriptor.setStoreAction(MTLStoreAction::Store);
			}
			let encoder = self.commands.open_main().renderCommandEncoderWithDescriptor(&descriptor).expect("열린 명령 버퍼는 그리기 명령을 받는다");
			let copy_source = match (&stencil_slice, &view) {
				(Some(slice), _) => CopySource::Stencil(&slice.chunk.buffer, slice.byte_offset, source.size[0]),
				(None, Some(view)) => CopySource::Texture(view),
				(None, None) => unreachable!("스텐실이 아니면 보기가 있다"),
			};
			let to_float = |rect: [i32; 4]| rect.map(|length| length as f32);
			let result = self.quads.draw_copy(&mut self.pipelines, &encoder, kind, &signature, target.size, copy_source, to_float(copy.source_rect), to_float(copy.target_rect), copy.is_linear);
			encoder.endEncoding();
			result.unwrap_or_else(|error| panic!("{}", error));
			if !is_drawable {
				self.copy_whole(&target, &copy.target);
			}
		});
	}

	//==============================================================================
	/// 붙은 한 장을 2D 텍스처로 보기. (3D 의 한 깊이는 보기를 지을 수 없어 임시 판으로 옮긴다)
	//==============================================================================
	fn create_plane_view(&mut self, attachment: &TargetAttachment) -> crate::texture::MetalTexture {
		let record = attachment.handle.and_then(|handle| self.texture_table.get(handle.read_index()));
		match record {
			Some(record) if matches!(record.shape, TextureShape::Volume(_)) => {
				let scratch = self.create_scratch(attachment.format, attachment.size);
				self.copy_whole(attachment, &scratch);
				scratch.texture
			}
			Some(record) if record.shape != TextureShape::Flat || record.level_count > 1 || is_alpha_ignored(record.format) => {
				record.create_view(MTLTextureType::Type2D, [attachment.level, 1], [attachment.slice, 1]).unwrap_or_else(|error| panic!("{}", error))
			}
			_ => {
				attachment.texture.clone()
			}
		}
	}

	//==============================================================================
	/// 같은 형식과 크기의 임시 판. (이 명령이 끝나면 놓인다)
	//==============================================================================
	fn create_scratch(&self, format: TextureFormat, size: [u32; 2]) -> TargetAttachment {
		let pixel_format = find_pixel_format(format).expect("판의 형식은 Metal 에 있다");
		let descriptor = describe_plane(pixel_format, size, 1, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
		let texture = allocate_texture(&self.device, "vanilla-engine 옮기기", &descriptor).unwrap_or_else(|error| panic!("{}", error));
		TargetAttachment { texture, handle: None, format, size, sample_count: 1, level: 0, slice: 0, depth_plane: 0 }
	}

	//==============================================================================
	/// 크기와 형식이 같은 한 장을 통째로 옮기기.
	//==============================================================================
	fn copy_whole(&mut self, source: &TargetAttachment, target: &TargetAttachment) {
		// SAFETY: 두 장의 크기와 형식이 같다.
		autoreleasepool(|_| unsafe {
			self.commands.open_main_blit().copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
				&source.texture, source.slice as usize, source.level as usize, new_origin(0, 0, source.depth_plane), new_size(source.size[0], source.size[1]),
				&target.texture, target.slice as usize, target.level as usize, new_origin(0, 0, target.depth_plane),
			);
		});
	}

	//==============================================================================
	/// 깊이와 스텐실 판의 스텐실을 버퍼로 뽑기. (행 사이의 빈틈 없음)
	//==============================================================================
	fn extract_stencil(&mut self, source: &TargetAttachment) -> BufferSlice {
		let byte_count = source.size[0] as usize * source.size[1] as usize;
		let slice = BufferSlice::new_whole(BufferChunk::new_tracked(&self.device, "vanilla-engine 스텐실", byte_count).unwrap_or_else(|error| panic!("{}", error)));
		// SAFETY: 자리의 크기가 한 장의 스텐실과 같다.
		unsafe {
			self.commands.open_main_blit().copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage_options(
				&source.texture, source.slice as usize, source.level as usize, new_origin(0, 0, 0), new_size(source.size[0], source.size[1]), &slice.chunk.buffer, slice.byte_offset, source.size[0] as usize, byte_count, MTLBlitOption::StencilFromDepthStencil,
			);
		}
		slice
	}

	//==============================================================================
	/// 멀티샘플 한 장을 임시 판에 풀기.
	//==============================================================================
	fn resolve_to_scratch(&mut self, source: &TargetAttachment) -> TargetAttachment {
		let scratch = self.create_scratch(source.format, source.size);
		self.resolve_plane(source, &scratch, true, source.format.has_stencil(), false);
		scratch
	}

	//==============================================================================
	/// 멀티샘플 한 장을 크기와 형식이 같은 한 장에 풀기. (그리는 것 없는 패스 하나)
	///
	/// # 인자
	/// - `source`: 멀티샘플 한 장.
	/// - `target`: 받을 한 장.
	/// - `is_main_aspect`: 색이나 깊이를 푼다.
	/// - `is_stencil`: 스텐실을 푼다.
	/// - `is_source_discarded`: 푼 것을 원본에서 버려도 되는지.
	//==============================================================================
	fn resolve_plane(&mut self, source: &TargetAttachment, target: &TargetAttachment, is_main_aspect: bool, is_stencil: bool, is_source_discarded: bool) {
		self.mark_plane_used(source);
		self.mark_plane_used(target);
		let store_action = if is_source_discarded { MTLStoreAction::MultisampleResolve } else { MTLStoreAction::StoreAndMultisampleResolve };
		autoreleasepool(|_| {
			let descriptor = MTLRenderPassDescriptor::new();
			let describe = |attachment_descriptor: &objc2_metal::MTLRenderPassAttachmentDescriptor| {
				attachment_descriptor.setTexture(Some(&source.texture));
				attachment_descriptor.setLoadAction(MTLLoadAction::Load);
				attachment_descriptor.setStoreAction(store_action);
				attachment_descriptor.setResolveTexture(Some(&target.texture));
				attachment_descriptor.setResolveLevel(target.level as usize);
				attachment_descriptor.setResolveSlice(target.slice as usize);
				attachment_descriptor.setResolveDepthPlane(target.depth_plane as usize);
			};
			if source.format.is_depth() {
				if is_main_aspect {
					let depth_descriptor = descriptor.depthAttachment();
					describe(&depth_descriptor);
					depth_descriptor.setDepthResolveFilter(MTLMultisampleDepthResolveFilter::Sample0);
				}
				if is_stencil {
					describe(&descriptor.stencilAttachment());
				}
			}
			else {
				// SAFETY: 첫 색 판이다.
				let color_descriptor = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
				describe(&color_descriptor);
			}
			let encoder = self.commands.open_main().renderCommandEncoderWithDescriptor(&descriptor).expect("열린 명령 버퍼는 그리기 명령을 받는다");
			encoder.endEncoding();
		});
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (그 판의 패스가 열려 있으면 닫으면서)
	//==============================================================================
	pub(crate) fn resolve_targets(&mut self, descriptor: &ResolveDescriptor) {
		self.is_screen_changed |= descriptor.target.is_none();
		let is_pass_closed = self.pass.is_open();
		let resolved_set = if is_pass_closed { self.resolve_open_pass(descriptor) } else { ResolveSet::default() };
		let scratch_list = self.target_table.get(descriptor.source.read_index()).map(|record| record.resolve_scratch_list.clone()).unwrap_or_default();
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
			let target_rect = if descriptor.target.is_none() { flip_edge_rect(rect, target.size[1]) } else { rect };
			// 닫으면서 임시 자리에 푼 것은 거기서 옮긴다.
			let (is_main_resolved, is_stencil_resolved) = match color_index {
				Some(index) => (resolved_set.color_mask & 1 << index != 0, false),
				None => (resolved_set.is_depth, resolved_set.is_stencil),
			};
			if let Some(scratch) = scratch_list.get(color_index.unwrap_or(MAXIMUM_COLOR_ATTACHMENT_COUNT)).cloned().flatten() {
				self.copy_plane(PlaneCopy { source: scratch, source_rect: rect, target: target.clone(), target_rect, is_linear: false }, is_main_aspect && is_main_resolved, is_stencil && is_stencil_resolved);
			}
			let (is_main_aspect, is_stencil) = (is_main_aspect && !is_main_resolved, is_stencil && !is_stencil_resolved);
			if !is_main_aspect && !is_stencil {
				continue;
			}
			// 푸는 것은 행을 뒤집지 못한다. 화면이면 임시 판에 풀고 그려서 옮긴다.
			let is_same_shape = descriptor.target.is_some() && source.size == target.size && find_pixel_format(source.format) == find_pixel_format(target.format);
			if source.sample_count > 1 && is_same_shape {
				self.resolve_plane(&source, &target, is_main_aspect, is_stencil, descriptor.is_source_discarded);
				continue;
			}
			self.copy_plane(PlaneCopy { source, source_rect: rect, target, target_rect, is_linear: false }, is_main_aspect, is_stencil);
		}
		if is_pass_closed {
			self.remember_resolve(descriptor);
		}
	}

	//==============================================================================
	/// 패스를 닫으면서 푼 것 기억하기. (다음 패스는 임시 자리를 걸고 연다)
	//==============================================================================
	fn remember_resolve(&mut self, descriptor: &ResolveDescriptor) {
		let Some(record) = self.target_table.get(descriptor.source.read_index()) else {
			return;
		};
		let is_multisample = |attachment: &TargetAttachment| attachment.sample_count > 1;
		let color_mask = (0..record.color_list.len()).filter(|index| descriptor.color_attachment_mask & 1 << index != 0 && record.color_list[*index].as_ref().is_some_and(is_multisample)).fold(0u8, |mask, index| mask | 1 << index);
		let depth_stencil = record.depth_stencil.as_ref().filter(|attachment| is_multisample(attachment));
		let resolve_habit = ResolveSet { color_mask, is_depth: descriptor.is_depth && depth_stencil.is_some(), is_stencil: descriptor.is_stencil && depth_stencil.is_some_and(|attachment| attachment.format.has_stencil()) };
		let needed_list: Vec<Option<(TextureFormat, [u32; 2])>> = (0..=MAXIMUM_COLOR_ATTACHMENT_COUNT).map(|index| {
			if index == MAXIMUM_COLOR_ATTACHMENT_COUNT {
				return depth_stencil.filter(|_| resolve_habit.is_depth || resolve_habit.is_stencil).map(|attachment| (attachment.format, attachment.size));
			}
			record.color_list.get(index).and_then(Option::as_ref).filter(|_| resolve_habit.color_mask & 1 << index != 0).map(|attachment| (attachment.format, attachment.size))
		}).collect();
		let mut scratch_list = record.resolve_scratch_list.clone();
		scratch_list.resize(MAXIMUM_COLOR_ATTACHMENT_COUNT + 1, None);
		for (slot, needed) in scratch_list.iter_mut().zip(needed_list) {
			let Some((format, size)) = needed else {
				continue;
			};
			if slot.as_ref().is_none_or(|scratch| scratch.format != format || scratch.size != size) {
				*slot = Some(self.create_scratch(format, size));
			}
		}
		if let Some(record) = self.target_table.get_mut(descriptor.source.read_index()) {
			record.resolve_habit = resolve_habit;
			record.resolve_scratch_list = scratch_list;
		}
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기. (판 밖은 옮기지 않는다)
	//==============================================================================
	pub(crate) fn copy_target(&mut self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		let is_screen = source.is_none();
		let Some(source) = self.find_attachment(source, Some(0)) else {
			return;
		};
		let Some(target) = self.texture_table.get(texture.read_index()).map(|record| create_texture_attachment(record, texture, region.level, region.layer)) else {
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
		let source_rect = if is_screen { flip_edge_rect(source_rect, source.size[1]) } else { source_rect };
		self.copy_color(PlaneCopy { source, source_rect, target, target_rect, is_linear: false }, is_screen);
	}

	//==============================================================================
	/// 판의 네모를 기다려 읽기.
	//==============================================================================
	pub(crate) fn read_target_bytes(&mut self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let [left, bottom, width, height] = rect;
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
		let Some(attachment) = self.open_source_color(source, attachment_index) else {
			return Err(format!("GraphicsDevice::read_target: 판에 {} 번 색 판이 없습니다.", attachment_index));
		};
		if attachment.sample_count > 1 {
			return Err(String::from("GraphicsDevice::read_target: 멀티샘플 판은 바로 읽지 못합니다. 풀어서 읽습니다."));
		}
		if attachment.format.is_integer() != format.is_integer() {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 판을 {:?} 의 바이트로는 읽지 못합니다.", attachment.format, format));
		}
		// 판 밖의 자리는 그대로 둔다.
		let Some([clipped_left, clipped_bottom, clipped_width, clipped_height]) = clip_rect(rect, attachment.size) else {
			return Ok(());
		};
		let is_screen = source.is_none();
		let first_row = if is_screen { flip_clipped_rect([clipped_left, clipped_bottom, clipped_width, clipped_height], attachment.size[1])[1] } else { clipped_bottom };
		self.mark_plane_used(&attachment);
		let stored_format = if attachment.format == TextureFormat::Rgb8Unorm { TextureFormat::Rgba8Unorm } else if attachment.format == TextureFormat::Rgb16Float { TextureFormat::Rgba16Float } else { attachment.format };
		let stored_row_byte_count = stored_format.compute_row_byte_count(clipped_width);
		let stored_byte_count = stored_row_byte_count * clipped_height as usize;
		let chunk = BufferChunk::new(&self.device, "vanilla-engine 읽기", stored_byte_count)?;
		// SAFETY: 네모를 판 안으로 잘랐고 버퍼의 크기가 그 바이트와 같다.
		autoreleasepool(|_| unsafe {
			self.commands.open_main_blit().copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
				&attachment.texture, attachment.slice as usize, attachment.level as usize, new_origin(clipped_left, first_row, attachment.depth_plane), new_size(clipped_width, clipped_height), &chunk.buffer, 0, stored_row_byte_count, stored_byte_count,
			);
		});
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		let slice = BufferSlice::new_whole(chunk);
		let stored_bytes = slice.read(stored_byte_count);
		let (skipped_left, skipped_bottom) = ((clipped_left as i32 - left) as usize, (clipped_bottom as i32 - bottom) as usize);
		let texel_byte_count = format.read_block_size().2 as usize;
		for (row_index, stored_row) in stored_bytes.chunks_exact(stored_row_byte_count).enumerate() {
			let row_index = if is_screen { clipped_height as usize - 1 - row_index } else { row_index };
			let start = (row_index + skipped_bottom) * row_byte_count + skipped_left * texel_byte_count;
			convert_read(attachment.format, stored_row, format, &mut bytes[start..start + clipped_width as usize * texel_byte_count]);
		}
		Ok(())
	}

	//==============================================================================
	/// 여덟 비트 네 채널 텍스처를 통째로 읽기. (시험용, 첫 행부터 빈틈 없이)
	//==============================================================================
	pub(crate) fn read_plain_texture(&mut self, texture: &crate::texture::MetalTexture) -> ([u32; 2], Vec<u8>) {
		let size = [texture.width() as u32, texture.height() as u32];
		let row_byte_count = size[0] as usize * 4;
		let byte_count = row_byte_count * size[1] as usize;
		let chunk = BufferChunk::new(&self.device, "vanilla-engine 읽기", byte_count).unwrap_or_else(|error| panic!("{}", error));
		// SAFETY: 버퍼의 크기가 텍스처의 바이트와 같다.
		unsafe {
			self.commands.open_main_blit().copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(texture, 0, 0, new_origin(0, 0, 0), new_size(size[0], size[1]), &chunk.buffer, 0, row_byte_count, byte_count);
		}
		let serial = self.submit_commands();
		self.commands.wait_for(serial);
		(size, BufferSlice::new_whole(chunk).read(byte_count).to_vec())
	}
}

//==============================================================================
/// 텍스처의 한 장을 판에 붙은 것의 꼴로.
//==============================================================================
pub(crate) fn create_texture_attachment(record: &TextureRecord, handle: TextureHandle, level: u32, layer: u32) -> TargetAttachment {
	let (slice, depth_plane) = split_layer(record.shape, layer);
	TargetAttachment { texture: record.texture.clone(), handle: Some(handle), format: record.format, size: read_level_size(record.size, level), sample_count: 1, level, slice, depth_plane }
}

#[cfg(test)]
mod tests {
	use super::ScreenResolves;

	//==============================================================================
	/// 한 프레임의 화면 패스들.
	///
	/// # 인자
	/// - `resolves`: 적는 것.
	/// - `need_list`: 패스마다, 닫은 뒤에 푼 그림이 있어야 하는지.
	///
	/// # 돌려줌
	/// 닫으면서 푼 패스의 수와, 뒤에 따로 푼 수.
	//==============================================================================
	fn run_frame(resolves: &mut ScreenResolves, need_list: &[bool]) -> [usize; 2] {
		let mut counts = [0; 2];
		for is_needed in need_list {
			let is_resolved = resolves.open_pass();
			resolves.close_pass(is_resolved);
			counts[0] += usize::from(is_resolved);
			counts[1] += usize::from(*is_needed && resolves.note_need());
		}
		resolves.end_frame();
		counts
	}

	//==============================================================================
	/// 패스가 갑자기 늘어도 쓰지 않을 그림을 풀지 않고, 프레임마다 푸는 화면은 첫 프레임부터 닫으면서 푼다. 다음 프레임부터는 쓰는 것만 푼다.
	//==============================================================================
	#[test]
	fn sudden_passes_are_not_resolved_in_vain() {
		let mut resolves = ScreenResolves::default();
		assert_eq!([run_frame(&mut resolves, &[true]), run_frame(&mut resolves, &[true])], [[1, 0]; 2], "패스 하나인 화면");
		// 화면을 표본에서 바로 떠 가는 패스들. 창에 넘기느라 마지막만 푼다.
		let mut need_list = [false; 69];
		need_list[68] = true;
		assert_eq!([run_frame(&mut resolves, &need_list), run_frame(&mut resolves, &need_list)], [[1, 1], [1, 0]]);
		assert_eq!([run_frame(&mut resolves, &[true]), run_frame(&mut resolves, &[true])], [[0, 1], [1, 0]]);
		// 패스마다 푼 그림을 읽는 화면. (배경 흐림)
		assert_eq!([run_frame(&mut resolves, &[true; 9]), run_frame(&mut resolves, &[true; 9])], [[9, 0]; 2]);
	}
}
