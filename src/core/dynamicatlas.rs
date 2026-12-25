//==============================================================================
//! 실행 중 아틀라스. (원본 core/graphic/dynamicatlas.js)
//! - 따로따로 읽은 작은 그림들을 텍스처 몇 장에 모아 그리기 묶음을 잇는다. (Graphic::set_dynamic_atlas_enabled 가 켠다)
//!   코코스의 Dynamic Atlas, 유니티 UI Toolkit 의 동적 아틀라스와 같은 자리다.
//! - 그림은 처음 그릴 때 들어온다. CPU 픽셀 둘레에 가장자리 화소를 늘려 붙여 한 번에 올린다. (옆 그림이 새지 않게)
//!   원본은 브라우저 그림이라 따로 올린 텍스처에서 GPU 로 옮긴다. 화소는 두 엔진 모두 따로 올린 것과 같다.
//! - 모은 그림의 CPU 픽셀은 놓지 않는다. (자리를 놓은 뒤 다시 올릴 수 있게)
//! - 자리가 모자라면 사라진 그림과 한동안 그리지 않은 그림을 놓고, 그래도 모자라면 새 장을 짓고, 장도 다 찼으면 모으지 않는다. (그 그림은 지금처럼 따로 그린다)
//! - 자리를 놓으면 부르는 쪽(Graphic)이 쌓인 묶음을 먼저 그리고 옛 자리를 적어 둔 기하 캐시를 잊는다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::image::Image;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// 선반 높이를 맞추는 눈금. (높이가 조금 다른 그림이 같은 선반을 다시 쓰게)
const SHELF_HEIGHT_STEP: u32 = 8;
/// 선반 높이가 그림 높이의 이 배를 넘으면 먼저 고르지 않는다.
const SHELF_WASTE_RATIO: f64 = 1.5;
/// 그림 둘레에 늘려 붙이는 가장자리의 가장 얇은 두께. (화소)
const MINIMUM_PADDING: u32 = 2;
/// 가장 두꺼운 두께.
const MAXIMUM_PADDING: u32 = 8;
/// 그림의 긴 쪽 이만큼마다 가장자리 한 화소.
const PADDING_SIZE_RATIO: u32 = 32;
/// 멀티샘플 화면의 가장자리 화소가 그림 밖을 읽는 가장 먼 거리. (화면 화소, 화소 가운데에서 모서리까지)
const OUTSIDE_SAMPLE_DISTANCE: f64 = 0.71;
/// 장 수 한도.
const MAXIMUM_PAGE_COUNT: usize = 4;
/// 이 프레임 수 동안 그리지 않은 그림은 자리가 모자랄 때 놓는다.
const UNUSED_FRAME_COUNT: u64 = 60;
/// 한 장의 가장 작은 크기.
const MINIMUM_PAGE_SIZE: u32 = 64;

//==============================================================================
/// 그림 둘레에 늘려 붙이는 가장자리 두께. (큰 그림일수록 크게 줄여 그리므로 두껍게)
//==============================================================================
pub(crate) fn read_atlas_padding(width: u32, height: u32) -> u32 {
	width.max(height).div_ceil(PADDING_SIZE_RATIO).clamp(MINIMUM_PADDING, MAXIMUM_PADDING)
}

//==============================================================================
/// 그 두께로 옆 그림이 새지 않는 가장 작은 배율. (이보다 줄여 그리면 멀티샘플 화면의 가장자리 화소가 둘레 밖을 읽는다)
//==============================================================================
pub(crate) fn read_atlas_minimum_scale(padding: u32) -> f64 {
	OUTSIDE_SAMPLE_DISTANCE / (padding as f64 - 0.5)
}

//==============================================================================
/// 선반의 빈 칸 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct ShelfSpan {
	x: u32,
	width: u32,
}

//==============================================================================
/// 선반 하나. (빈 칸은 왼쪽부터)
//==============================================================================
#[derive(Clone, Debug)]
struct AtlasShelf {
	y: u32,
	height: u32,
	item_count: usize,
	span_list: Vec<ShelfSpan>,
}

//==============================================================================
/// 선반 배치. (한 장 안에서 사각형 자리를 나눠 주고 돌려받는다, 원본 AtlasShelfPacker 와 같은 차례로 같은 자리를 준다)
/// - 높이를 눈금에 맞춘 선반을 위에서부터 쌓고, 선반마다 빈 칸 목록을 왼쪽부터 둔다.
/// - 고르는 차례: 높이가 맞는 쓰는 선반(가장 낮은 것), 빈 선반(남는 높이는 떼어 새 빈 선반으로), 새 선반, 높이가 되는 아무 선반.
/// - 돌려받으면 이웃 빈 칸과 합치고, 다 빈 선반은 이웃 빈 선반과 합치고, 맨 아래면 걷는다.
//==============================================================================
#[derive(Debug)]
pub(crate) struct AtlasShelfPacker {
	width: u32,
	height: u32,
	/// 선반이 쌓인 높이.
	used_height: u32,
	/// 위에서부터.
	shelf_list: Vec<AtlasShelf>,
}

impl AtlasShelfPacker {
	//==============================================================================
	/// 생성. (장의 너비와 높이, 화소)
	//==============================================================================
	pub(crate) fn new(width: u32, height: u32) -> AtlasShelfPacker {
		AtlasShelfPacker { width, height, used_height: 0, shelf_list: Vec::new() }
	}

	//==============================================================================
	/// 자리 하나 받기.
	///
	/// # 돌려줌
	/// 왼쪽 위 (x, y). 자리가 없으면 None.
	//==============================================================================
	pub(crate) fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
		if width == 0 || height == 0 || width > self.width || height > self.height {
			return None;
		}
		let shelf_index = self.find_shelf(width, height, true, SHELF_WASTE_RATIO).or_else(|| self.split_empty_shelf(height)).or_else(|| self.push_shelf(height)).or_else(|| self.find_shelf(width, height, false, f64::INFINITY))?;
		let shelf = &mut self.shelf_list[shelf_index];
		let span_index = shelf.span_list.iter().position(|span| span.width >= width)?;
		let span = &mut shelf.span_list[span_index];
		let position = (span.x, shelf.y);
		span.x += width;
		span.width -= width;
		if span.width == 0 {
			shelf.span_list.remove(span_index);
		}
		shelf.item_count += 1;
		Some(position)
	}

	//==============================================================================
	/// 자리 돌려주기. (받을 때의 왼쪽 위와 너비)
	//==============================================================================
	pub(crate) fn release(&mut self, x: u32, y: u32, width: u32) {
		let Some(shelf_index) = self.shelf_list.iter().position(|shelf| shelf.y == y)
		else {
			return;
		};
		let shelf = &mut self.shelf_list[shelf_index];
		let span_list = &mut shelf.span_list;
		let span_index = span_list.iter().position(|span| span.x > x).unwrap_or(span_list.len());
		span_list.insert(span_index, ShelfSpan { x, width });
		// 오른쪽, 왼쪽 이웃과 잇는다.
		for left_index in [Some(span_index), span_index.checked_sub(1)].into_iter().flatten() {
			if left_index + 1 < span_list.len() && span_list[left_index].x + span_list[left_index].width == span_list[left_index + 1].x {
				span_list[left_index].width += span_list[left_index + 1].width;
				span_list.remove(left_index + 1);
			}
		}
		shelf.item_count -= 1;
		if shelf.item_count == 0 {
			self.merge_empty_shelf(shelf_index);
		}
	}

	//==============================================================================
	/// 아무것도 들지 않았는지.
	//==============================================================================
	pub(crate) fn is_empty(&self) -> bool {
		self.shelf_list.is_empty()
	}

	//==============================================================================
	/// 자리가 있는 가장 낮은 선반 찾기. (높이가 같으면 위의 것, waste_ratio 배보다 높은 선반은 보지 않는다)
	//==============================================================================
	fn find_shelf(&self, width: u32, height: u32, is_used_only: bool, waste_ratio: f64) -> Option<usize> {
		let mut best_index: Option<usize> = None;
		let height_limit = (height as f64 * waste_ratio).max((height + SHELF_HEIGHT_STEP) as f64);
		for (shelf_index, shelf) in self.shelf_list.iter().enumerate() {
			if shelf.height < height || shelf.height as f64 > height_limit || (is_used_only && shelf.item_count == 0) {
				continue;
			}
			if best_index.is_some_and(|best_index| self.shelf_list[best_index].height <= shelf.height) {
				continue;
			}
			if shelf.span_list.iter().any(|span| span.width >= width) {
				best_index = Some(shelf_index);
			}
		}
		best_index
	}

	//==============================================================================
	/// 빈 선반을 그 높이로 줄여 쓰기. (남는 높이는 떼어 아래의 새 빈 선반으로 둔다)
	//==============================================================================
	fn split_empty_shelf(&mut self, height: u32) -> Option<usize> {
		let mut best_index: Option<usize> = None;
		for (shelf_index, shelf) in self.shelf_list.iter().enumerate() {
			if shelf.item_count == 0 && shelf.height >= height && best_index.is_none_or(|best_index| shelf.height < self.shelf_list[best_index].height) {
				best_index = Some(shelf_index);
			}
		}
		let best_index = best_index?;
		let shelf = &mut self.shelf_list[best_index];
		let shelf_height = height.next_multiple_of(SHELF_HEIGHT_STEP).min(shelf.height);
		if shelf_height < shelf.height {
			let rest = AtlasShelf { y: shelf.y + shelf_height, height: shelf.height - shelf_height, item_count: 0, span_list: vec![ShelfSpan { x: 0, width: self.width }] };
			shelf.height = shelf_height;
			self.shelf_list.insert(best_index + 1, rest);
		}
		Some(best_index)
	}

	//==============================================================================
	/// 맨 아래에 새 선반 쌓기. (높이가 모자라면 None)
	//==============================================================================
	fn push_shelf(&mut self, height: u32) -> Option<usize> {
		let remaining_height = self.height - self.used_height;
		if height > remaining_height {
			return None;
		}
		let shelf_height = height.next_multiple_of(SHELF_HEIGHT_STEP).min(remaining_height);
		self.shelf_list.push(AtlasShelf { y: self.used_height, height: shelf_height, item_count: 0, span_list: vec![ShelfSpan { x: 0, width: self.width }] });
		self.used_height += shelf_height;
		Some(self.shelf_list.len() - 1)
	}

	//==============================================================================
	/// 다 빈 선반을 이웃 빈 선반과 잇기. (맨 아래면 걷는다)
	//==============================================================================
	fn merge_empty_shelf(&mut self, shelf_index: usize) {
		for upper_index in [Some(shelf_index), shelf_index.checked_sub(1)].into_iter().flatten() {
			if upper_index + 1 < self.shelf_list.len() && self.shelf_list[upper_index].item_count == 0 && self.shelf_list[upper_index + 1].item_count == 0 {
				let lower_height = self.shelf_list.remove(upper_index + 1).height;
				self.shelf_list[upper_index].height += lower_height;
			}
		}
		if self.shelf_list.last().is_some_and(|shelf| shelf.item_count == 0) {
			if let Some(shelf) = self.shelf_list.pop() {
				self.used_height = shelf.y;
			}
		}
	}
}

//==============================================================================
/// 모은 그림 하나의 자리. (기하 캐시가 함께 쥐고, 다시 그릴 때 쓴 프레임을 적는다)
//==============================================================================
#[derive(Debug)]
pub(crate) struct DynamicAtlasEntry {
	image: Weak<Image>,
	page_id: u64,
	/// 장의 텍스처.
	pub(crate) texture: GlTexture,
	/// 그림의 왼쪽. (둘레 안쪽, 화소)
	pub(crate) x: u32,
	/// 그림의 위.
	pub(crate) y: u32,
	width: u32,
	padding: u32,
	/// 마지막으로 그린 프레임 번호.
	pub(crate) last_used_frame: Cell<u64>,
}

//==============================================================================
/// 받은 자리. (올리기 전)
//==============================================================================
pub(crate) struct DynamicAtlasSlot {
	page_index: usize,
	x: u32,
	y: u32,
}

//==============================================================================
/// 장 하나.
//==============================================================================
struct DynamicAtlasPage {
	page_id: u64,
	texture: GlTexture,
	packer: AtlasShelfPacker,
}

//==============================================================================
/// 실행 중 아틀라스. (장과 자리, 머리말)
//==============================================================================
pub(crate) struct DynamicAtlas {
	page_size: u32,
	page_list: Vec<DynamicAtlasPage>,
	last_page_id: u64,
	/// 그림 번호 -> 자리.
	entry_table: HashMap<u64, Rc<DynamicAtlasEntry>>,
	/// 자리가 없던 뒤로 다시 해 볼 프레임. (프레임마다 헛되이 찾지 않게)
	retry_frame: u64,
}

impl DynamicAtlas {
	//==============================================================================
	/// 생성. (한 장의 크기는 기기 한도로 자른다)
	//==============================================================================
	pub(crate) fn new(gl: &GlContext, page_size: u32) -> DynamicAtlas {
		let maximum_texture_size = unsafe { crate::core::glstatecache::get_parameter_i32(gl, glow::MAX_TEXTURE_SIZE) }.max(MINIMUM_PAGE_SIZE as i32) as u32;
		DynamicAtlas { page_size: page_size.clamp(MINIMUM_PAGE_SIZE, maximum_texture_size), page_list: Vec::new(), last_page_id: 0, entry_table: HashMap::new(), retry_frame: 0 }
	}

	//==============================================================================
	/// 모을 수 있는 그림인지. (캔버스가 준 그림은 내용이 자주 바뀌고, 렌더 타깃 그림과 압축 그림은 제 텍스처가 있다)
	//==============================================================================
	pub(crate) fn is_atlas_image(image: &Image, maximum_image_size: u32) -> bool {
		let width = image.get_width();
		let height = image.get_height();
		width > 0 && height > 0 && width <= maximum_image_size && height <= maximum_image_size && !image.is_render_target_image() && !image.is_compressed_image() && !image.is_canvas_image()
	}

	//==============================================================================
	/// 그림의 자리 찾기. (쓴 프레임을 적는다)
	//==============================================================================
	pub(crate) fn find_entry(&self, image: &Image, frame_number: u64) -> Option<Rc<DynamicAtlasEntry>> {
		let entry = self.entry_table.get(&image.get_instance_id())?;
		entry.last_used_frame.set(frame_number);
		Some(entry.clone())
	}

	//==============================================================================
	/// 지금 모아 볼 만한지. (자리가 없던 뒤로 쉬는 중이거나 둘레까지 한 장보다 크면 false)
	//==============================================================================
	pub(crate) fn is_insertable(&self, image: &Image, frame_number: u64) -> bool {
		let padding = read_atlas_padding(image.get_width(), image.get_height());
		frame_number >= self.retry_frame && image.get_width() + padding * 2 <= self.page_size && image.get_height() + padding * 2 <= self.page_size
	}

	//==============================================================================
	/// 자리 받기. (있는 장, 안 쓰는 그림을 놓은 뒤의 있는 장, 새 장 차례)
	///
	/// # 돌려줌
	/// (자리, 놓은 것이 있는지). 놓은 것이 있으면 부르는 쪽이 올리기 전에 쌓인 묶음을 그리고 기하 캐시를 잊는다.
	//==============================================================================
	pub(crate) fn allocate_slot(&mut self, gl: &GlContext, image: &Image, frame_number: u64) -> (Option<DynamicAtlasSlot>, bool) {
		let padding = read_atlas_padding(image.get_width(), image.get_height());
		let width = image.get_width() + padding * 2;
		let height = image.get_height() + padding * 2;
		let mut is_released = false;
		let mut slot = self.find_slot(width, height);
		if slot.is_none() {
			is_released = self.release_entries(|entry| entry.last_used_frame.get() + UNUSED_FRAME_COUNT < frame_number || entry.image.strong_count() == 0);
			if is_released {
				slot = self.find_slot(width, height);
			}
		}
		if slot.is_none() && self.page_list.len() < MAXIMUM_PAGE_COUNT && self.create_page(gl) {
			slot = self.find_slot(width, height);
		}
		if slot.is_none() {
			self.retry_frame = frame_number + UNUSED_FRAME_COUNT;
		}
		(slot, is_released)
	}

	//==============================================================================
	/// 그림을 받은 자리에 올리기. (둘레는 가장자리 화소를 늘린다)
	//==============================================================================
	pub(crate) fn upload(&mut self, gl: &GlContext, slot: DynamicAtlasSlot, image: &Rc<Image>, frame_number: u64) -> Rc<DynamicAtlasEntry> {
		let width = image.get_width();
		let height = image.get_height();
		let padding = read_atlas_padding(width, height);
		let page = &self.page_list[slot.page_index];
		let padded_pixels = build_padded_pixels(&image.get_pixels(), width as usize, height as usize, padding as usize);
		unsafe {
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(page.texture));
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 1);
			gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, slot.x as i32, slot.y as i32, (width + padding * 2) as i32, (height + padding * 2) as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&padded_pixels)));
		}
		let entry = Rc::new(DynamicAtlasEntry { image: Rc::downgrade(image), page_id: page.page_id, texture: page.texture, x: slot.x + padding, y: slot.y + padding, width, padding, last_used_frame: Cell::new(frame_number) });
		self.entry_table.insert(image.get_instance_id(), entry.clone());
		entry
	}

	//==============================================================================
	/// 사라진 그림의 자리를 놓고 빈 장 지우기. (Graphic 이 가끔 부른다)
	///
	/// # 돌려줌
	/// 놓은 것이 있으면 true.
	//==============================================================================
	pub(crate) fn sweep(&mut self, gl: &GlContext) -> bool {
		let is_released = self.release_entries(|entry| entry.image.strong_count() == 0);
		if is_released {
			self.page_list.retain(|page| {
				if page.packer.is_empty() {
					unsafe {
						crate::core::glstatecache::delete_texture(gl, page.texture);
					}
				}
				!page.packer.is_empty()
			});
		}
		is_released
	}

	//==============================================================================
	/// 모두 지우기.
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &GlContext) {
		for page in self.page_list.drain(..) {
			unsafe {
				crate::core::glstatecache::delete_texture(gl, page.texture);
			}
		}
		self.entry_table.clear();
	}

	//==============================================================================
	/// 한 장의 크기. (기기 한도로 자른 값)
	//==============================================================================
	pub(crate) fn get_page_size(&self) -> u32 {
		self.page_size
	}

	//==============================================================================
	/// 장 수.
	//==============================================================================
	pub(crate) fn get_page_count(&self) -> usize {
		self.page_list.len()
	}

	//==============================================================================
	/// 모은 그림 수.
	//==============================================================================
	pub(crate) fn get_image_count(&self) -> usize {
		self.entry_table.len()
	}

	//==============================================================================
	/// 있는 장에서 자리 찾기.
	//==============================================================================
	fn find_slot(&mut self, width: u32, height: u32) -> Option<DynamicAtlasSlot> {
		self.page_list.iter_mut().enumerate().find_map(|(page_index, page)| page.packer.allocate(width, height).map(|(x, y)| DynamicAtlasSlot { page_index, x, y }))
	}

	//==============================================================================
	/// 고른 자리들 놓기. (하나라도 놓았으면 true)
	//==============================================================================
	fn release_entries(&mut self, is_releasable: impl Fn(&DynamicAtlasEntry) -> bool) -> bool {
		let page_list = &mut self.page_list;
		let previous_count = self.entry_table.len();
		self.entry_table.retain(|_, entry| {
			if !is_releasable(entry) {
				return true;
			}
			if let Some(page) = page_list.iter_mut().find(|page| page.page_id == entry.page_id) {
				page.packer.release(entry.x - entry.padding, entry.y - entry.padding, entry.width + entry.padding * 2);
			}
			false
		});
		self.entry_table.len() < previous_count
	}

	//==============================================================================
	/// 새 장 짓기. (텍스처를 짓지 못하면 false)
	//==============================================================================
	fn create_page(&mut self, gl: &GlContext) -> bool {
		let page_size = self.page_size as i32;
		let texture = unsafe {
			let Ok(texture) = crate::core::glstatecache::create_texture(gl)
			else {
				return false;
			};
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, page_size, page_size, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			texture
		};
		self.last_page_id += 1;
		self.page_list.push(DynamicAtlasPage { page_id: self.last_page_id, texture, packer: AtlasShelfPacker::new(self.page_size, self.page_size) });
		true
	}
}

//==============================================================================
/// 둘레에 가장자리 화소를 늘려 붙인 픽셀 짓기. (RGBA)
//==============================================================================
fn build_padded_pixels(pixels: &[u8], width: usize, height: usize, padding: usize) -> Vec<u8> {
	let mut padded_pixels = Vec::with_capacity((width + padding * 2) * (height + padding * 2) * 4);
	for padded_y in 0..height + padding * 2 {
		let source_y = padded_y.saturating_sub(padding).min(height - 1);
		let row = &pixels[source_y * width * 4..(source_y + 1) * width * 4];
		for _ in 0..padding {
			padded_pixels.extend_from_slice(&row[..4]);
		}
		padded_pixels.extend_from_slice(row);
		for _ in 0..padding {
			padded_pixels.extend_from_slice(&row[(width - 1) * 4..]);
		}
	}
	padded_pixels
}
