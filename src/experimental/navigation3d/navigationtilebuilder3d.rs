//==============================================================================
//! 타일 하나 굽기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationtilebuilder3d.js 와 같은 셈, 같은 차례다.
//! - 복셀로 걸을 수 있는 면을 뽑아 다각형으로 되돌리는 큰 흐름은 Recast(Mikko Mononen)가 알린 방식이다. 코드를 옮기지 않고 이 엔진의 셈으로 짰다.
//!   다른 점: 세로를 양자화하지 않고 높이 구간을 f64 로 둔다. 깎기는 유클리드 거리다. 구역은 물 채우기로 잘게 나누지 않고 겹치지 않는 덩이째로 쓴다.
//==============================================================================
use super::navigationcontour3d::{build_contours, NavigationContourSet3D};
use super::navigationmeshsource3d::{NavigationMeshSource3D, NavigationSourceEntry3D, SourceKind3D, SOURCE_CHUNK_TRIANGLES};
use super::navigationpolygon3d::build_tile_polygons;
use super::navigationsettings3d::NavigationMeshSettings3D;
use super::navigationtile3d::NavigationTileData3D;
use crate::experimental::jsmath::{js_max, js_min};
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;

/// 방향의 x 칸 차이. (0 -x, 1 +z, 2 +x, 3 -z)
pub(crate) const DIRECTION_X: [i32; 4] = [-1, 0, 1, 0];
/// 방향의 z 칸 차이.
pub(crate) const DIRECTION_Z: [i32; 4] = [0, 1, 0, -1];
/// 한 번에 칸으로 자르는 삼각형 수.
const RASTER_TRIANGLES_PER_STEP: i64 = 2048;
/// 칸 경계에 딱 맞춘 모양이 옆 칸에 걸치지 않게 봐주는 폭. (칸 수)
const CELL_SNAP: f64 = 0.000001;
/// 구역을 겹치지 않게 나누는 씨 늘리기의 최대 되풀이.
const MAXIMUM_LAYER_PASS_COUNT: usize = 64;
/// 비어 있는 위와 아래.
const FAR_HEIGHT: f64 = f64::MAX;
/// 막힌 칸을 아직 못 찾은 거리.
const FAR_OFFSET: i32 = 16384;

/// 자른 조각 하나. (점마다 x, y, z)
type ClipBuffer = [f64; 48];

//==============================================================================
/// 막힌 구간 하나. (칸마다 아래에서 위로 이은 목록)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct SolidSpan {
	next: i32,
	area: u8,
	bottom: f64,
	top: f64,
	/// 걸을 수 있는 면의 가장 낮은 높이.
	low: f64,
	/// 걸을 수 있는 면의 가장 높은 높이.
	high: f64,
	/// 걸을 수 있는 면이 칸을 덮은 비.
	coverage: f64,
}

//==============================================================================
/// 굽는 동안의 자료.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationTileWork3D {
	pub(crate) settings: NavigationMeshSettings3D,
	tile_x: i32,
	tile_z: i32,
	pub(crate) size: usize,
	pub(crate) border: usize,
	pub(crate) width: usize,
	origin_cell_x: i64,
	origin_cell_z: i64,
	slope_cosine: f64,
	tolerance: f64,
	climb: f64,
	merge_gap: f64,
	pub(crate) phase: usize,
	entry_index: usize,
	chunk_index: usize,
	pub(crate) source_revision: Option<u64>,
	is_empty: bool,
	contours: NavigationContourSet3D,
	pub(crate) tile_data: Option<NavigationTileData3D>,
	column_head: Vec<i32>,
	span_list: Vec<SolidSpan>,
	free_span: i32,
	// 속이 찬 모양 하나를 모으는 판. (칸마다 아래, 위, 면의 낮은 높이, 높은 높이, 덮은 비)
	solid_board: Vec<[f64; 5]>,
	solid_stamp: Vec<u32>,
	solid_stamp_value: u32,
	solid_column_list: Vec<usize>,
	// 설 수 있는 자리.
	pub(crate) open_count: usize,
	pub(crate) open_start: Vec<usize>,
	pub(crate) open_column: Vec<usize>,
	open_low: Vec<f64>,
	pub(crate) open_high: Vec<f64>,
	open_ceiling: Vec<f64>,
	pub(crate) open_area: Vec<u8>,
	/// 이웃. (자리마다 넷, 없으면 -1)
	pub(crate) open_link: Vec<i32>,
	/// 구역. (타일 안의 걸을 수 있는 자리만 1 부터)
	pub(crate) open_region: Vec<i32>,
	pub(crate) region_count: usize,
	pub(crate) region_area: Vec<u8>,
	pub(crate) region_first: Vec<usize>,
}

impl NavigationTileWork3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(settings: &NavigationMeshSettings3D, tile_x: i32, tile_z: i32) -> NavigationTileWork3D {
		let size = settings.tile_size;
		let border = settings.get_border_size();
		let width = size + 2 * border;
		let tolerance = 0.001 * settings.cell_size;
		let climb = settings.step_height + tolerance;
		let column_count = width * width;
		NavigationTileWork3D {
			settings: *settings,
			tile_x,
			tile_z,
			size,
			border,
			width,
			origin_cell_x: tile_x as i64 * size as i64 - border as i64,
			origin_cell_z: tile_z as i64 * size as i64 - border as i64,
			slope_cosine: PhysicsMath2D::compute_rotation(settings.slope_limit).cosine,
			tolerance,
			climb,
			merge_gap: js_max(settings.agent_height * 0.5, climb),
			phase: 0,
			entry_index: 0,
			chunk_index: 0,
			source_revision: None,
			is_empty: true,
			contours: NavigationContourSet3D::new(),
			tile_data: None,
			column_head: vec![-1; column_count],
			span_list: Vec::with_capacity(column_count * 2),
			free_span: -1,
			solid_board: vec![[0.0; 5]; column_count],
			solid_stamp: vec![0; column_count],
			solid_stamp_value: 0,
			solid_column_list: Vec::new(),
			open_count: 0,
			open_start: vec![0; column_count + 1],
			open_column: Vec::new(),
			open_low: Vec::new(),
			open_high: Vec::new(),
			open_ceiling: Vec::new(),
			open_area: Vec::new(),
			open_link: Vec::new(),
			open_region: Vec::new(),
			region_count: 0,
			region_area: vec![0],
			region_first: vec![0],
		}
	}

	//==============================================================================
	/// 한 토막 굽기. (삼각형 자르기는 여러 번, 나머지는 단계마다 한 번. 다 구웠으면 true, tile_data 가 결과고 빈 타일이면 None)
	//==============================================================================
	pub(crate) fn step(&mut self, source: &NavigationMeshSource3D) -> bool {
		match self.phase {
			0 => {
				self.source_revision = Some(source.revision);
				if !self.rasterize(&source.entry_list) {
					return false;
				}
				if self.is_empty {
					return true;
				}
			}
			1 => {
				self.build_open_spans();
				self.mark_area_volumes(&source.entry_list);
			}
			2 => {
				self.erode_open_spans();
				self.build_regions();
			}
			3 => {
				if self.region_count == 0 {
					return true;
				}
				let mut contours = NavigationContourSet3D::new();
				build_contours(self, &mut contours);
				self.contours = contours;
			}
			_ => {
				let mut tile_data = NavigationTileData3D::new(self.tile_x, self.tile_z);
				build_tile_polygons(self, &self.contours, &mut tile_data);
				self.tile_data = if tile_data.polygon_count > 0 {
					Some(tile_data)
				}
				else {
					None
				};
				return true;
			}
		}
		self.phase += 1;
		false
	}

	//==============================================================================
	/// 원본의 삼각형을 칸으로 자르기. (다 했으면 true)
	//==============================================================================
	fn rasterize(&mut self, entry_list: &[NavigationSourceEntry3D]) -> bool {
		let cell_size = self.settings.cell_size;
		let minimum_x = self.origin_cell_x as f64 * cell_size;
		let minimum_z = self.origin_cell_z as f64 * cell_size;
		let maximum_x = (self.origin_cell_x + self.width as i64) as f64 * cell_size;
		let maximum_z = (self.origin_cell_z + self.width as i64) as f64 * cell_size;
		let mut budget = RASTER_TRIANGLES_PER_STEP;
		while self.entry_index < entry_list.len() {
			let entry = &entry_list[self.entry_index];
			let bounds = &entry.bounds;
			if entry.kind == SourceKind3D::Volume || entry.indices.is_empty() || bounds.max_x < minimum_x || bounds.min_x > maximum_x || bounds.max_z < minimum_z || bounds.min_z > maximum_z {
				self.entry_index += 1;
				self.chunk_index = 0;
				continue;
			}
			let is_solid = entry.kind == SourceKind3D::Convex;
			let triangle_count = entry.indices.len() / 3;
			let chunk_count = triangle_count.div_ceil(SOURCE_CHUNK_TRIANGLES);
			while self.chunk_index < chunk_count {
				// 속이 찬 모양은 하나를 끊지 않고 끝낸다.
				if budget <= 0 && !is_solid {
					return false;
				}
				let chunk = self.chunk_index;
				self.chunk_index += 1;
				let chunk_bounds = &entry.chunk_bounds[chunk * 6..chunk * 6 + 6];
				if chunk_bounds[3] < minimum_x || chunk_bounds[0] > maximum_x || chunk_bounds[5] < minimum_z || chunk_bounds[2] > maximum_z {
					continue;
				}
				let start = chunk * SOURCE_CHUNK_TRIANGLES;
				let end = triangle_count.min(start + SOURCE_CHUNK_TRIANGLES);
				for triangle in start..end {
					self.rasterize_triangle(entry, triangle, is_solid);
				}
				budget -= (end - start) as i64;
			}
			if is_solid {
				self.flush_solid(entry.area);
			}
			self.entry_index += 1;
			self.chunk_index = 0;
			if budget <= 0 && self.entry_index < entry_list.len() {
				return false;
			}
		}
		true
	}

	//==============================================================================
	/// 삼각형 하나를 칸으로 자르기.
	//==============================================================================
	fn rasterize_triangle(&mut self, entry: &NavigationSourceEntry3D, triangle: usize, is_solid: bool) {
		let cell_size = self.settings.cell_size;
		let width = self.width as i64;
		let mut polygon: ClipBuffer = [0.0; 48];
		for corner in 0..3 {
			let vertex = entry.indices[triangle * 3 + corner] * 3;
			polygon[corner * 3..corner * 3 + 3].copy_from_slice(&entry.positions[vertex..vertex + 3]);
		}

		// 칸 범위.
		let minimum_x = js_min(polygon[0], js_min(polygon[3], polygon[6]));
		let maximum_x = js_max(polygon[0], js_max(polygon[3], polygon[6]));
		let minimum_z = js_min(polygon[2], js_min(polygon[5], polygon[8]));
		let maximum_z = js_max(polygon[2], js_max(polygon[5], polygon[8]));
		let first_row = (minimum_z / cell_size + CELL_SNAP).floor() as i64 - self.origin_cell_z;
		let first_column = (minimum_x / cell_size + CELL_SNAP).floor() as i64 - self.origin_cell_x;
		let mut last_row = (maximum_z / cell_size - CELL_SNAP).ceil() as i64 - 1 - self.origin_cell_z;
		let mut last_column = (maximum_x / cell_size - CELL_SNAP).ceil() as i64 - 1 - self.origin_cell_x;
		if last_row < first_row || last_column < first_column {
			// 칸 경계에 딱 맞춰 선 면. 속이 찬 모양은 윗면과 아랫면이 이미 덮으니 바깥 칸까지 막지 않는다.
			if is_solid {
				return;
			}
			last_row = first_row.max(last_row);
			last_column = first_column.max(last_column);
		}
		if last_row < 0 || first_row >= width || last_column < 0 || first_column >= width {
			return;
		}
		self.is_empty = false;

		// 걸을 수 있는 기울기인지.
		let edge1_x = polygon[3] - polygon[0];
		let edge1_y = polygon[4] - polygon[1];
		let edge1_z = polygon[5] - polygon[2];
		let edge2_x = polygon[6] - polygon[0];
		let edge2_y = polygon[7] - polygon[1];
		let edge2_z = polygon[8] - polygon[2];
		let normal_x = edge1_y * edge2_z - edge1_z * edge2_y;
		let normal_y = edge1_z * edge2_x - edge1_x * edge2_z;
		let normal_z = edge1_x * edge2_y - edge1_y * edge2_x;
		let normal_length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
		let upward = if entry.is_double_sided && normal_y < 0.0 {
			-normal_y
		}
		else {
			normal_y
		};
		let is_walkable = entry.area != 0 && upward > 0.0 && upward >= (self.slope_cosine - 0.000001) * normal_length;
		let area = if is_walkable {
			entry.area
		}
		else {
			0
		};

		let mut polygon_count = 3;
		let mut rest: ClipBuffer = [0.0; 48];
		let mut row_buffer: ClipBuffer = [0.0; 48];
		if first_row < 0 {
			polygon_count = split_polygon(&polygon, polygon_count, 2, self.origin_cell_z as f64 * cell_size, &mut row_buffer, &mut rest).1;
			std::mem::swap(&mut polygon, &mut rest);
		}
		for row in first_row.max(0)..=last_row.min(width - 1) {
			if polygon_count < 3 {
				break;
			}
			if row < last_row {
				let (row_count, rest_count) = split_polygon(&polygon, polygon_count, 2, (self.origin_cell_z + row + 1) as f64 * cell_size, &mut row_buffer, &mut rest);
				std::mem::swap(&mut polygon, &mut rest);
				polygon_count = rest_count;
				if row_count >= 3 {
					self.rasterize_row(&mut row_buffer, row_count, row as usize, area, is_solid);
				}
			}
			else {
				self.rasterize_row(&mut polygon, polygon_count, row as usize, area, is_solid);
			}
		}
	}

	//==============================================================================
	/// 한 줄로 자른 조각을 칸마다 자르기.
	//==============================================================================
	fn rasterize_row(&mut self, polygon: &mut ClipBuffer, row_count: usize, row: usize, area: u8, is_solid: bool) {
		let cell_size = self.settings.cell_size;
		let width = self.width as i64;
		let mut minimum_x = polygon[0];
		let mut maximum_x = polygon[0];
		for index in 1..row_count {
			let value = polygon[index * 3];
			if value < minimum_x {
				minimum_x = value;
			}
			if value > maximum_x {
				maximum_x = value;
			}
		}
		let first_column = (minimum_x / cell_size + CELL_SNAP).floor() as i64 - self.origin_cell_x;
		let last_column = first_column.max((maximum_x / cell_size - CELL_SNAP).ceil() as i64 - 1 - self.origin_cell_x);
		if last_column < 0 || first_column >= width {
			return;
		}
		let mut polygon_count = row_count;
		let mut rest: ClipBuffer = [0.0; 48];
		let mut cell_buffer: ClipBuffer = [0.0; 48];
		if first_column < 0 {
			polygon_count = split_polygon(polygon, polygon_count, 0, self.origin_cell_x as f64 * cell_size, &mut cell_buffer, &mut rest).1;
			std::mem::swap(polygon, &mut rest);
		}
		for column in first_column.max(0)..=last_column.min(width - 1) {
			if polygon_count < 3 {
				break;
			}
			let cell = row * self.width + column as usize;
			if column < last_column {
				let (cell_count, rest_count) = split_polygon(polygon, polygon_count, 0, (self.origin_cell_x + column + 1) as f64 * cell_size, &mut cell_buffer, &mut rest);
				std::mem::swap(polygon, &mut rest);
				polygon_count = rest_count;
				if cell_count >= 3 {
					self.add_piece(&cell_buffer, cell_count, cell, area, is_solid);
				}
			}
			else {
				self.add_piece(polygon, polygon_count, cell, area, is_solid);
			}
		}
	}

	//==============================================================================
	/// 칸 하나에 든 조각을 구간으로 넣기.
	//==============================================================================
	fn add_piece(&mut self, piece: &ClipBuffer, piece_count: usize, cell: usize, area: u8, is_solid: bool) {
		let mut low = piece[1];
		let mut high = piece[1];
		for index in 1..piece_count {
			let value = piece[index * 3 + 1];
			if value < low {
				low = value;
			}
			if value > high {
				high = value;
			}
		}
		let mut coverage = 0.0;
		if area != 0 {
			let cell_size = self.settings.cell_size;
			for index in 1..piece_count - 1 {
				let ax = piece[index * 3] - piece[0];
				let az = piece[index * 3 + 2] - piece[2];
				let bx = piece[index * 3 + 3] - piece[0];
				let bz = piece[index * 3 + 5] - piece[2];
				coverage += ax * bz - az * bx;
			}
			coverage = coverage.abs() * 0.5 / (cell_size * cell_size);
		}
		if is_solid {
			self.add_solid(cell, low, high, area, coverage);
		}
		else {
			self.add_span(cell, low, high, low, high, area, coverage);
		}
	}

	//==============================================================================
	/// 속이 찬 모양의 조각을 판에 모으기.
	//==============================================================================
	fn add_solid(&mut self, cell: usize, low: f64, high: f64, area: u8, coverage: f64) {
		if self.solid_stamp[cell] != self.solid_stamp_value + 1 {
			self.solid_stamp[cell] = self.solid_stamp_value + 1;
			self.solid_column_list.push(cell);
			self.solid_board[cell] = [low, high, FAR_HEIGHT, -FAR_HEIGHT, 0.0];
		}
		let board = &mut self.solid_board[cell];
		if low < board[0] {
			board[0] = low;
		}
		if high > board[1] {
			board[1] = high;
		}
		if area != 0 {
			if low < board[2] {
				board[2] = low;
			}
			if high > board[3] {
				board[3] = high;
			}
			board[4] += coverage;
		}
	}

	//==============================================================================
	/// 모은 속이 찬 모양을 구간으로 넣기.
	//==============================================================================
	fn flush_solid(&mut self, area: u8) {
		let column_list = std::mem::take(&mut self.solid_column_list);
		for cell in column_list {
			let [bottom, top, low, high, coverage] = self.solid_board[cell];
			let span_area = if high >= low {
				area
			}
			else {
				0
			};
			self.add_span(cell, bottom, top, low, high, span_area, coverage);
		}
		self.solid_stamp_value += 1;
	}

	//==============================================================================
	/// 구간 하나 넣기. (겹치거나 사이가 좁은 것은 합친다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn add_span(&mut self, cell: usize, mut bottom: f64, mut top: f64, mut low: f64, mut high: f64, mut area: u8, mut coverage: f64) {
		let gap = self.merge_gap;
		let climb = self.climb;
		let mut previous = -1i32;
		let mut current = self.column_head[cell];
		while current >= 0 {
			let span = self.span_list[current as usize];
			if span.bottom > top + gap {
				break;
			}
			let next = span.next;
			if span.top + gap < bottom {
				previous = current;
				current = next;
				continue;
			}
			// 걸을 수 있는 면은 위의 것이 이기고, 턱보다 가까우면 한 면으로 묶는다.
			if span.area != 0 {
				if area == 0 || span.high - high > climb {
					low = span.low;
					high = span.high;
					area = span.area;
					coverage = span.coverage;
				}
				else if high - span.high <= climb {
					if span.high > high {
						area = span.area;
						high = span.high;
					}
					if span.low < low {
						low = span.low;
					}
					coverage += span.coverage;
				}
			}
			if span.bottom < bottom {
				bottom = span.bottom;
			}
			if span.top > top {
				top = span.top;
			}
			if previous < 0 {
				self.column_head[cell] = next;
			}
			else {
				self.span_list[previous as usize].next = next;
			}
			self.span_list[current as usize].next = self.free_span;
			self.free_span = current;
			current = next;
		}
		let span = SolidSpan {
			next: current,
			area,
			bottom,
			top,
			low,
			high,
			coverage,
		};
		let mut index = self.free_span;
		if index >= 0 {
			self.free_span = self.span_list[index as usize].next;
			self.span_list[index as usize] = span;
		}
		else {
			index = self.span_list.len() as i32;
			self.span_list.push(span);
		}
		if previous < 0 {
			self.column_head[cell] = index;
		}
		else {
			self.span_list[previous as usize].next = index;
		}
	}

	//==============================================================================
	/// 구간 위에 설 수 있는지.
	//==============================================================================
	fn is_standable(&self, span: &SolidSpan, height: f64, climb: f64) -> bool {
		if span.area == 0 || span.top - span.high > climb {
			return false;
		}
		span.next < 0 || self.span_list[span.next as usize].bottom - span.high >= height
	}

	//==============================================================================
	/// 설 수 있는 자리를 뽑고 이웃을 잇고 낭떠러지에 걸친 칸을 막기.
	//==============================================================================
	fn build_open_spans(&mut self) {
		let width = self.width;
		let height = self.settings.agent_height - self.tolerance;
		let climb = self.climb;

		// 뽑기. (위가 키만큼 비었고, 걸을 수 있는 면이 막힌 위끝에서 턱 안에 있는 것)
		let mut is_partial = Vec::new();
		for cell in 0..width * width {
			self.open_start[cell] = self.open_column.len();
			let mut current = self.column_head[cell];
			while current >= 0 {
				let span = self.span_list[current as usize];
				if self.is_standable(&span, height, climb) {
					self.open_column.push(cell);
					self.open_low.push(span.low);
					self.open_high.push(span.high);
					self.open_ceiling.push(if span.next < 0 {
						FAR_HEIGHT
					}
					else {
						self.span_list[span.next as usize].bottom
					});
					self.open_area.push(span.area);
					is_partial.push(span.coverage < 1.0 - 0.0001);
				}
				current = span.next;
			}
		}
		self.open_count = self.open_column.len();
		self.open_start[width * width] = self.open_count;
		self.open_link = vec![-1; self.open_count * 4];
		self.open_region = vec![0; self.open_count];

		// 이웃 잇기. (+z 와 +x 만 보고 두 쪽에 함께 적는다)
		for row in 0..width {
			for column in 0..width {
				let cell = row * width + column;
				for index in self.open_start[cell]..self.open_start[cell + 1] {
					for direction in 1..=2usize {
						let neighbor_column = column + DIRECTION_X[direction] as usize;
						let neighbor_row = row + DIRECTION_Z[direction] as usize;
						if neighbor_column >= width || neighbor_row >= width {
							continue;
						}
						let neighbor_cell = neighbor_row * width + neighbor_column;
						for neighbor in self.open_start[neighbor_cell]..self.open_start[neighbor_cell + 1] {
							if self.open_link[neighbor * 4 + ((direction + 2) & 3)] >= 0 {
								continue;
							}
							let rise_gap = self.open_low[neighbor] - self.open_high[index];
							let drop_gap = self.open_low[index] - self.open_high[neighbor];
							if rise_gap > climb || drop_gap > climb {
								continue;
							}
							let ceiling = js_min(self.open_ceiling[index], self.open_ceiling[neighbor]);
							let floor = js_max(self.open_high[index], self.open_high[neighbor]);
							if ceiling - floor < height {
								continue;
							}
							self.open_link[index * 4 + direction] = neighbor as i32;
							self.open_link[neighbor * 4 + ((direction + 2) & 3)] = index as i32;
							break;
						}
					}
				}
			}
		}

		// 낭떠러지. (칸을 덜 덮은 면은 모서리가 칸 안에 있으니 뺀다)
		for row in 0..width as i32 {
			for column in 0..width as i32 {
				let cell = row as usize * width + column as usize;
				for index in self.open_start[cell]..self.open_start[cell + 1] {
					if !is_partial[index] {
						continue;
					}
					for direction in 0..4 {
						let neighbor_column = column + DIRECTION_X[direction];
						let neighbor_row = row + DIRECTION_Z[direction];
						if self.open_link[index * 4 + direction] >= 0 || neighbor_column < 0 || neighbor_row < 0 || neighbor_column >= width as i32 || neighbor_row >= width as i32 {
							continue;
						}
						if self.is_drop(index, neighbor_row as usize * width + neighbor_column as usize, height, climb) {
							self.open_area[index] = 0;
							break;
						}
					}
				}
			}
		}
	}

	//==============================================================================
	/// 옆 칸으로 몸이 나갈 수 있는데 바닥이 턱보다 낮은지. (낭떠러지)
	//==============================================================================
	fn is_drop(&self, index: usize, neighbor_cell: usize, height: f64, climb: f64) -> bool {
		let mut floor = -FAR_HEIGHT;
		let mut current = self.column_head[neighbor_cell];
		loop {
			let ceiling = if current < 0 {
				FAR_HEIGHT
			}
			else {
				self.span_list[current as usize].bottom
			};
			let top = js_min(ceiling, self.open_ceiling[index]);
			let bottom = js_max(floor, self.open_high[index]);
			if top - bottom >= height && self.open_low[index] - floor > climb {
				return true;
			}
			if current < 0 {
				return false;
			}
			floor = self.span_list[current as usize].top;
			current = self.span_list[current as usize].next;
		}
	}

	//==============================================================================
	/// 구역 상자 칠하기. (칸 가운데의 면이 상자 안에 들면 값을 바꾼다)
	//==============================================================================
	fn mark_area_volumes(&mut self, entry_list: &[NavigationSourceEntry3D]) {
		let cell_size = self.settings.cell_size;
		let width = self.width as i64;
		for entry in entry_list {
			if entry.kind != SourceKind3D::Volume {
				continue;
			}
			let bounds = &entry.bounds;
			let first_column = ((bounds.min_x / cell_size).floor() as i64 - self.origin_cell_x - 1).max(0);
			let last_column = ((bounds.max_x / cell_size).floor() as i64 - self.origin_cell_x + 1).min(width - 1);
			let first_row = ((bounds.min_z / cell_size).floor() as i64 - self.origin_cell_z - 1).max(0);
			let last_row = ((bounds.max_z / cell_size).floor() as i64 - self.origin_cell_z + 1).min(width - 1);
			for row in first_row..=last_row {
				for column in first_column..=last_column {
					let cell = (row * width + column) as usize;
					let offset_x = ((self.origin_cell_x + column) as f64 + 0.5) * cell_size - entry.box_center[0];
					let offset_z = ((self.origin_cell_z + row) as f64 + 0.5) * cell_size - entry.box_center[2];
					for index in self.open_start[cell]..self.open_start[cell + 1] {
						let offset_y = self.open_high[index] - entry.box_center[1];
						let mut is_inside = self.open_area[index] != 0;
						for axis in 0..3 {
							if !is_inside {
								break;
							}
							let local = entry.box_matrix[axis] * offset_x + entry.box_matrix[3 + axis] * offset_y + entry.box_matrix[6 + axis] * offset_z;
							is_inside = local.abs() <= entry.half_extents[axis] + self.tolerance;
						}
						if is_inside {
							self.open_area[index] = entry.area;
						}
					}
				}
			}
		}
	}

	//==============================================================================
	/// 막힌 칸에서 반지름보다 가까운 자리 깎기.
	/// - 자리마다 가장 가까운 막힌 칸까지의 칸 차이를 이웃에서 이어받는다. (앞으로 한 번, 뒤로 한 번)
	//==============================================================================
	fn erode_open_spans(&mut self) {
		let radius = self.settings.agent_radius;
		if radius <= 0.0 {
			return;
		}
		let width = self.width;
		let mut offset_list = vec![[FAR_OFFSET, FAR_OFFSET]; self.open_count];
		for index in 0..self.open_count {
			if self.open_area[index] == 0 {
				offset_list[index] = [0, 0];
				continue;
			}
			for direction in 0..4 {
				if self.open_link[index * 4 + direction] < 0 {
					offset_list[index] = [DIRECTION_X[direction], DIRECTION_Z[direction]];
					break;
				}
			}
		}
		for row in 0..width {
			let row_start = self.open_start[row * width];
			let row_end = self.open_start[(row + 1) * width];
			for index in row_start..row_end {
				relax_offset(&self.open_link, &mut offset_list, index, 0, 3);
				relax_offset(&self.open_link, &mut offset_list, index, 3, 2);
			}
			for index in (row_start..row_end).rev() {
				relax_offset(&self.open_link, &mut offset_list, index, 2, 3);
			}
		}
		for row in (0..width).rev() {
			let row_start = self.open_start[row * width];
			let row_end = self.open_start[(row + 1) * width];
			for index in (row_start..row_end).rev() {
				relax_offset(&self.open_link, &mut offset_list, index, 2, 1);
				relax_offset(&self.open_link, &mut offset_list, index, 1, 0);
			}
			for index in row_start..row_end {
				relax_offset(&self.open_link, &mut offset_list, index, 0, 1);
			}
		}
		let limit = radius / self.settings.cell_size - 0.000001;
		for (area, offset) in self.open_area.iter_mut().zip(&offset_list) {
			let gap_x = (offset[0].abs() - 1).max(0) as f64;
			let gap_z = (offset[1].abs() - 1).max(0) as f64;
			if *offset == [0, 0] || gap_x * gap_x + gap_z * gap_z < limit * limit {
				*area = 0;
			}
		}
	}

	//==============================================================================
	/// 자리가 타일 안에 있는지. (둘레로 더 구운 칸이 아닌지)
	//==============================================================================
	fn is_inside_tile(&self, index: usize) -> bool {
		let cell = self.open_column[index];
		let column = cell % self.width;
		let row = cell / self.width;
		column >= self.border && row >= self.border && column < self.border + self.size && row < self.border + self.size
	}

	//==============================================================================
	/// 구역 나누기. (같은 값으로 이어지고, 위에서 보아 겹치지 않는 덩이)
	//==============================================================================
	fn build_regions(&mut self) {
		let open_count = self.open_count;
		let mut is_inside: Vec<bool> = (0..open_count).map(|index| self.open_area[index] != 0 && self.is_inside_tile(index)).collect();

		// 작은 외딴 덩이 빼기. (값이 달라도 이어졌으면 한 덩이, 타일 밖으로 이어졌으면 남긴다)
		let mut is_visited = vec![false; open_count];
		let cell_area = self.settings.cell_size * self.settings.cell_size;
		for start in 0..open_count {
			if !is_inside[start] || is_visited[start] {
				continue;
			}
			let mut is_border_touched = false;
			let mut queue = vec![start];
			is_visited[start] = true;
			let mut order = 0;
			while order < queue.len() {
				let index = queue[order];
				for direction in 0..4 {
					let neighbor = self.open_link[index * 4 + direction];
					if neighbor < 0 || self.open_area[neighbor as usize] == 0 {
						continue;
					}
					let neighbor = neighbor as usize;
					if !is_inside[neighbor] {
						is_border_touched = true;
					}
					else if !is_visited[neighbor] {
						is_visited[neighbor] = true;
						queue.push(neighbor);
					}
				}
				order += 1;
			}
			if !is_border_touched && queue.len() as f64 * cell_area < self.settings.minimum_region_area {
				for index in queue {
					self.open_area[index] = 0;
					is_inside[index] = false;
				}
			}
		}

		// 같은 값으로 이어진 덩이마다 겹치지 않게 나눈다.
		is_visited.fill(false);
		let mut column_stamp = vec![0u32; self.width * self.width];
		let mut stamp = 0;
		for start in 0..open_count {
			if !is_inside[start] || is_visited[start] {
				continue;
			}
			let area = self.open_area[start];
			let mut is_overlapped = false;
			let mut queue = vec![start];
			is_visited[start] = true;
			stamp += 1;
			let mut order = 0;
			while order < queue.len() {
				let index = queue[order];
				let cell = self.open_column[index];
				if column_stamp[cell] == stamp {
					is_overlapped = true;
				}
				column_stamp[cell] = stamp;
				for direction in 0..4 {
					let neighbor = self.open_link[index * 4 + direction];
					if neighbor >= 0 && is_inside[neighbor as usize] && !is_visited[neighbor as usize] && self.open_area[neighbor as usize] == area {
						is_visited[neighbor as usize] = true;
						queue.push(neighbor as usize);
					}
				}
				order += 1;
			}
			if !is_overlapped {
				let region = self.add_region(area, start);
				for index in queue {
					self.open_region[index] = region;
				}
				continue;
			}
			self.split_layers(&queue, area, &is_inside);
		}
	}

	//==============================================================================
	/// 구역 하나 더하기. (first 는 구역에 드는 자리 하나, 구역 번호를 돌려준다)
	//==============================================================================
	fn add_region(&mut self, area: u8, first: usize) -> i32 {
		self.region_count += 1;
		self.region_area.push(area);
		self.region_first.push(first);
		self.region_count as i32
	}

	//==============================================================================
	/// 위에서 보아 겹치는 덩이를 겹치지 않는 구역들로 나누기.
	/// - 씨에서 한꺼번에 넓혀 가까운 씨가 갖는다. 같은 칸을 이미 가진 구역은 그 자리를 거절하고, 끝까지 임자가 없으면 거절된 첫 자리가 새 씨가 된다.
	///   (계단으로 이어진 두 층은 위층의 첫 겹친 자리가 씨가 되어 계단 중간에서 나뉜다)
	//==============================================================================
	fn split_layers(&mut self, component_list: &[usize], area: u8, is_inside: &[bool]) {
		let mut seed_list = vec![component_list[0]];
		let first_region = self.region_count as i32 + 1;
		let mut is_marked = vec![false; self.open_count];
		let mut pass = 0;
		loop {
			for &index in component_list {
				self.open_region[index] = 0;
			}
			let mut queue = Vec::with_capacity(component_list.len());
			for (seed, &index) in seed_list.iter().enumerate() {
				if self.open_region[index] == 0 {
					self.open_region[index] = first_region + seed as i32;
					queue.push(index);
				}
			}
			let mut refused_list = Vec::new();
			let mut order = 0;
			while order < queue.len() {
				let index = queue[order];
				let region = self.open_region[index];
				order += 1;
				for direction in 0..4 {
					let neighbor = self.open_link[index * 4 + direction];
					if neighbor < 0 {
						continue;
					}
					let neighbor = neighbor as usize;
					if !is_inside[neighbor] || self.open_area[neighbor] != area || self.open_region[neighbor] != 0 {
						continue;
					}
					let cell = self.open_column[neighbor];
					if (self.open_start[cell]..self.open_start[cell + 1]).any(|other| self.open_region[other] == region) {
						refused_list.push(neighbor);
						continue;
					}
					self.open_region[neighbor] = region;
					queue.push(neighbor);
				}
			}
			if queue.len() == component_list.len() {
				break;
			}
			// 임자 없는 덩이마다 거절된 첫 자리를 씨로 더한다. (되풀이가 너무 길면 남은 덩이를 따로 다시 나눈다)
			let is_last_pass = pass + 1 >= MAXIMUM_LAYER_PASS_COUNT;
			let mut leftover_list = Vec::new();
			is_marked.fill(false);
			for &seed in &refused_list {
				if self.open_region[seed] != 0 || is_marked[seed] {
					continue;
				}
				let mut leftover = vec![seed];
				is_marked[seed] = true;
				let mut position = 0;
				while position < leftover.len() {
					for direction in 0..4 {
						let neighbor = self.open_link[leftover[position] * 4 + direction];
						if neighbor < 0 {
							continue;
						}
						let neighbor = neighbor as usize;
						if is_inside[neighbor] && self.open_area[neighbor] == area && self.open_region[neighbor] == 0 && !is_marked[neighbor] {
							is_marked[neighbor] = true;
							leftover.push(neighbor);
						}
					}
					position += 1;
				}
				if is_last_pass {
					leftover_list.push(leftover);
				}
				else {
					seed_list.push(seed);
				}
			}
			if is_last_pass {
				for &seed in &seed_list {
					self.add_region(area, seed);
				}
				for leftover in &leftover_list {
					self.split_layers(leftover, area, is_inside);
				}
				return;
			}
			pass += 1;
		}
		for &seed in &seed_list {
			self.add_region(area, seed);
		}
	}
}

//==============================================================================
/// 볼록 조각을 축에 수직인 선에서 둘로 자르기. (선 위의 점은 두 쪽에 다 든다, 아래쪽과 위쪽의 점 수를 돌려준다)
//==============================================================================
fn split_polygon(source: &ClipBuffer, count: usize, axis: usize, position: f64, lower: &mut ClipBuffer, upper: &mut ClipBuffer) -> (usize, usize) {
	let mut lower_count = 0;
	let mut upper_count = 0;
	let mut previous = (count - 1) * 3;
	let mut previous_side = position - source[previous + axis];
	for index in 0..count {
		let current = index * 3;
		let side = position - source[current + axis];
		if (previous_side > 0.0 && side < 0.0) || (previous_side < 0.0 && side > 0.0) {
			let amount = previous_side / (previous_side - side);
			for component in 0..3 {
				let value = if component == axis {
					position
				}
				else {
					source[previous + component] + (source[current + component] - source[previous + component]) * amount
				};
				lower[lower_count * 3 + component] = value;
				upper[upper_count * 3 + component] = value;
			}
			lower_count += 1;
			upper_count += 1;
		}
		if side >= 0.0 {
			lower[lower_count * 3..lower_count * 3 + 3].copy_from_slice(&source[current..current + 3]);
			lower_count += 1;
		}
		if side <= 0.0 {
			upper[upper_count * 3..upper_count * 3 + 3].copy_from_slice(&source[current..current + 3]);
			upper_count += 1;
		}
		previous = current;
		previous_side = side;
	}
	(lower_count, upper_count)
}

//==============================================================================
/// 한 방향의 이웃과 그 옆 이웃에서 막힌 칸까지의 차이 이어받기. (second_direction 은 대각선으로 한 번 더 갈 방향)
//==============================================================================
fn relax_offset(open_link: &[i32], offset_list: &mut [[i32; 2]], index: usize, direction: usize, second_direction: usize) {
	let neighbor = open_link[index * 4 + direction];
	if neighbor < 0 {
		return;
	}
	let source = offset_list[neighbor as usize];
	let candidate = [source[0] + DIRECTION_X[direction], source[1] + DIRECTION_Z[direction]];
	let mut current = offset_list[index];
	if candidate[0] * candidate[0] + candidate[1] * candidate[1] < current[0] * current[0] + current[1] * current[1] {
		current = candidate;
	}
	let diagonal = open_link[neighbor as usize * 4 + second_direction];
	if diagonal >= 0 {
		let source = offset_list[diagonal as usize];
		let candidate = [source[0] + DIRECTION_X[direction] + DIRECTION_X[second_direction], source[1] + DIRECTION_Z[direction] + DIRECTION_Z[second_direction]];
		if candidate[0] * candidate[0] + candidate[1] * candidate[1] < current[0] * current[0] + current[1] * current[1] {
			current = candidate;
		}
	}
	offset_list[index] = current;
}
