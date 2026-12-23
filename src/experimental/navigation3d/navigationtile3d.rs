//==============================================================================
//! 구운 타일. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationtile3d.js 와 같은 셈, 같은 차례다.
//! - 다각형의 꼭짓점은 xz 평면에서 반시계다. (변의 왼쪽이 안)
//! - 이웃 값: 0 이상 같은 타일의 다각형, -1 벽, -2 이하는 -(방향 + 2) 로 그 방향의 타일과 이어진 변.
//==============================================================================
use super::navigationsettings3d::NavigationMeshSettings3D;
use crate::experimental::jsmath::{js_max, js_min};

/// 다각형 번호에서 다각형이 차지하는 수.
pub(crate) const POLYGON_RANGE: u64 = 65536;
/// 다각형 번호에서 타일 칸이 차지하는 수.
pub(crate) const SLOT_RANGE: u64 = 1048576;

//==============================================================================
/// 구운 결과. (저장하는 자료 그대로)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationTileData3D {
	pub(crate) x: i32,
	pub(crate) z: i32,
	/// 꼭짓점의 칸 모서리. (타일 안)
	pub(crate) corner_x: Vec<u16>,
	pub(crate) corner_z: Vec<u16>,
	/// 꼭짓점의 높이. (f32 로 반올림한 값)
	pub(crate) heights: Vec<f64>,
	pub(crate) polygon_count: usize,
	pub(crate) polygon_starts: Vec<usize>,
	pub(crate) polygon_vertices: Vec<u16>,
	pub(crate) polygon_neighbors: Vec<i32>,
	pub(crate) polygon_areas: Vec<u8>,
	pub(crate) detail_vertex_starts: Vec<usize>,
	/// 더한 높이 점. (칸 단위 x, z, 월드 높이)
	pub(crate) detail_vertices: Vec<f64>,
	pub(crate) detail_triangle_starts: Vec<usize>,
	/// 다각형 꼭짓점 수보다 작으면 꼭짓점, 아니면 더한 높이 점.
	pub(crate) detail_triangles: Vec<u16>,
	/// 온전히 나누지 못한 구역 수. (시험용)
	pub(crate) failure_count: usize,
}

impl NavigationTileData3D {
	//==============================================================================
	/// 생성. (빈 타일)
	//==============================================================================
	pub(crate) fn new(x: i32, z: i32) -> NavigationTileData3D {
		NavigationTileData3D {
			x,
			z,
			corner_x: Vec::new(),
			corner_z: Vec::new(),
			heights: Vec::new(),
			polygon_count: 0,
			polygon_starts: vec![0],
			polygon_vertices: Vec::new(),
			polygon_neighbors: Vec::new(),
			polygon_areas: Vec::new(),
			detail_vertex_starts: vec![0],
			detail_vertices: Vec::new(),
			detail_triangle_starts: vec![0],
			detail_triangles: Vec::new(),
			failure_count: 0,
		}
	}
}

//==============================================================================
/// 다각형에서 나가는 이음 하나. (변의 어느 토막이 어느 다각형으로 가는지)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct NavigationTileLink3D {
	/// 다음 이음. (없으면 -1)
	pub(crate) next: i32,
	pub(crate) target: u64,
	pub(crate) edge: usize,
	pub(crate) low: f64,
	pub(crate) high: f64,
}

//==============================================================================
/// 메시에 놓인 타일.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationTile3D {
	pub(crate) data: NavigationTileData3D,
	pub(crate) reference_base: u64,
	pub(crate) vertices: Vec<f64>,
	pub(crate) detail_vertices: Vec<f64>,
	/// 다각형마다의 상자. (높이 메시까지)
	pub(crate) bounds: Vec<[f64; 6]>,
	/// 타일 끝의 변. (방향마다 다각형과 변 번호)
	pub(crate) border_edges: [Vec<(usize, usize)>; 4],
	/// 다각형마다 첫 이음. (없으면 -1)
	pub(crate) link_first: Vec<i32>,
	pub(crate) link_list: Vec<NavigationTileLink3D>,
}

impl NavigationTile3D {
	//==============================================================================
	/// 생성. (월드 좌표를 셈해 둔다)
	//==============================================================================
	pub(crate) fn new(data: NavigationTileData3D, settings: &NavigationMeshSettings3D, slot: usize, salt: u64) -> NavigationTile3D {
		let cell_size = settings.cell_size;
		let origin_x = data.x as f64 * settings.tile_size as f64;
		let origin_z = data.z as f64 * settings.tile_size as f64;
		let mut vertices = Vec::with_capacity(data.corner_x.len() * 3);
		for vertex in 0..data.corner_x.len() {
			vertices.push((origin_x + data.corner_x[vertex] as f64) * cell_size);
			vertices.push(data.heights[vertex]);
			vertices.push((origin_z + data.corner_z[vertex] as f64) * cell_size);
		}
		let mut detail_vertices = Vec::with_capacity(data.detail_vertices.len());
		for point in data.detail_vertices.chunks_exact(3) {
			detail_vertices.push((origin_x + point[0]) * cell_size);
			detail_vertices.push(point[2]);
			detail_vertices.push((origin_z + point[1]) * cell_size);
		}

		let mut bounds = Vec::with_capacity(data.polygon_count);
		let mut border_edges: [Vec<(usize, usize)>; 4] = Default::default();
		for polygon in 0..data.polygon_count {
			let mut polygon_bounds = [0.0; 6];
			for axis in 0..3 {
				let mut minimum = f64::MAX;
				let mut maximum = -f64::MAX;
				for index in data.polygon_starts[polygon]..data.polygon_starts[polygon + 1] {
					let value = vertices[data.polygon_vertices[index] as usize * 3 + axis];
					minimum = js_min(minimum, value);
					maximum = js_max(maximum, value);
				}
				for index in data.detail_vertex_starts[polygon]..data.detail_vertex_starts[polygon + 1] {
					let value = detail_vertices[index * 3 + axis];
					minimum = js_min(minimum, value);
					maximum = js_max(maximum, value);
				}
				polygon_bounds[axis] = minimum;
				polygon_bounds[axis + 3] = maximum;
			}
			bounds.push(polygon_bounds);
			for index in data.polygon_starts[polygon]..data.polygon_starts[polygon + 1] {
				if data.polygon_neighbors[index] <= -2 {
					border_edges[(-2 - data.polygon_neighbors[index]) as usize].push((polygon, index));
				}
			}
		}
		NavigationTile3D {
			reference_base: (salt * SLOT_RANGE + slot as u64) * POLYGON_RANGE,
			vertices,
			detail_vertices,
			bounds,
			border_edges,
			link_first: vec![-1; data.polygon_count],
			link_list: Vec::new(),
			data,
		}
	}

	//==============================================================================
	/// 다각형 번호. (메시 전체에서 하나)
	//==============================================================================
	pub(crate) fn get_reference(&self, polygon: usize) -> u64 {
		self.reference_base + polygon as u64
	}

	//==============================================================================
	/// 다각형의 변 번호들. (polygon_vertices 의 자리)
	//==============================================================================
	pub(crate) fn get_edges(&self, polygon: usize) -> std::ops::Range<usize> {
		self.data.polygon_starts[polygon]..self.data.polygon_starts[polygon + 1]
	}

	//==============================================================================
	/// 변의 다음 꼭짓점의 자리.
	//==============================================================================
	pub(crate) fn get_next_index(&self, polygon: usize, edge: usize) -> usize {
		if edge + 1 < self.data.polygon_starts[polygon + 1] { edge + 1 } else { self.data.polygon_starts[polygon] }
	}

	//==============================================================================
	/// 변의 두 끝. (월드 x, y, z)
	//==============================================================================
	pub(crate) fn get_edge_points(&self, polygon: usize, edge: usize) -> ([f64; 3], [f64; 3]) {
		let from = self.data.polygon_vertices[edge] as usize * 3;
		let to = self.data.polygon_vertices[self.get_next_index(polygon, edge)] as usize * 3;
		([self.vertices[from], self.vertices[from + 1], self.vertices[from + 2]], [self.vertices[to], self.vertices[to + 1], self.vertices[to + 2]])
	}

	//==============================================================================
	/// 다각형의 이음들.
	//==============================================================================
	pub(crate) fn get_links(&self, polygon: usize) -> NavigationTileLinkIterator3D<'_> {
		NavigationTileLinkIterator3D {
			link_list: &self.link_list,
			next: self.link_first[polygon],
		}
	}

	//==============================================================================
	/// 이음의 문턱. (오른쪽 끝 x y z, 왼쪽 끝 x y z)
	//==============================================================================
	pub(crate) fn get_portal(&self, polygon: usize, link: &NavigationTileLink3D) -> [f64; 6] {
		let (from, to) = self.get_edge_points(polygon, link.edge);
		let mut portal = [0.0; 6];
		for axis in 0..3 {
			portal[axis] = if link.low <= 0.0 { from[axis] } else { from[axis] + (to[axis] - from[axis]) * link.low };
			portal[axis + 3] = if link.high >= 1.0 { to[axis] } else { from[axis] + (to[axis] - from[axis]) * link.high };
		}
		portal
	}

	//==============================================================================
	/// 위에서 보아 점이 다각형 안에 있는지. (tolerance 만큼 밖도 안으로 친다)
	//==============================================================================
	pub(crate) fn contains_point(&self, polygon: usize, x: f64, z: f64, tolerance: f64) -> bool {
		self.get_edges(polygon).all(|edge| {
			let (from, to) = self.get_edge_points(polygon, edge);
			let edge_x = to[0] - from[0];
			let edge_z = to[2] - from[2];
			let cross = edge_x * (z - from[2]) - edge_z * (x - from[0]);
			!(cross < 0.0 && cross * cross > tolerance * tolerance * (edge_x * edge_x + edge_z * edge_z))
		})
	}

	//==============================================================================
	/// 위에서 보아 다각형 둘레에서 점과 가장 가까운 자리. (x, z 와 거리의 제곱)
	//==============================================================================
	pub(crate) fn find_boundary_point(&self, polygon: usize, x: f64, z: f64) -> (f64, f64, f64) {
		let mut best = (0.0, 0.0, f64::MAX);
		for edge in self.get_edges(polygon) {
			let (from, to) = self.get_edge_points(polygon, edge);
			let amount = compute_segment_amount(x, z, from[0], from[2], to[0], to[2]);
			let point_x = if amount >= 1.0 { to[0] } else { from[0] + (to[0] - from[0]) * amount };
			let point_z = if amount >= 1.0 { to[2] } else { from[2] + (to[2] - from[2]) * amount };
			let distance = (point_x - x) * (point_x - x) + (point_z - z) * (point_z - z);
			if distance < best.2 {
				best = (point_x, point_z, distance);
			}
		}
		best
	}

	//==============================================================================
	/// 높이 메시의 점. (월드 x, y, z)
	//==============================================================================
	pub(crate) fn get_detail_point(&self, polygon: usize, point: usize) -> [f64; 3] {
		let start = self.data.polygon_starts[polygon];
		let vertex_count = self.data.polygon_starts[polygon + 1] - start;
		if point < vertex_count {
			let vertex = self.data.polygon_vertices[start + point] as usize * 3;
			return [self.vertices[vertex], self.vertices[vertex + 1], self.vertices[vertex + 2]];
		}
		let vertex = (self.data.detail_vertex_starts[polygon] + point - vertex_count) * 3;
		[self.detail_vertices[vertex], self.detail_vertices[vertex + 1], self.detail_vertices[vertex + 2]]
	}

	//==============================================================================
	/// 다각형 위의 높이. (높이 메시에서, 밖이면 가장 가까운 삼각형의 값)
	//==============================================================================
	pub(crate) fn get_height(&self, polygon: usize, x: f64, z: f64) -> f64 {
		let mut best_inside = -f64::MAX;
		let mut best_height = 0.0;
		for triangle in self.data.detail_triangle_starts[polygon]..self.data.detail_triangle_starts[polygon + 1] {
			let first = self.get_detail_point(polygon, self.data.detail_triangles[triangle * 3] as usize);
			let second = self.get_detail_point(polygon, self.data.detail_triangles[triangle * 3 + 1] as usize);
			let third = self.get_detail_point(polygon, self.data.detail_triangles[triangle * 3 + 2] as usize);
			let edge1_x = second[0] - first[0];
			let edge1_z = second[2] - first[2];
			let edge2_x = third[0] - first[0];
			let edge2_z = third[2] - first[2];
			let total = edge1_x * edge2_z - edge1_z * edge2_x;
			if total <= 0.0 {
				continue;
			}
			let mut weight2 = ((x - first[0]) * edge2_z - (z - first[2]) * edge2_x) / total;
			let mut weight3 = (edge1_x * (z - first[2]) - edge1_z * (x - first[0])) / total;
			let mut weight1 = 1.0 - weight2 - weight3;
			let inside = js_min(weight1, js_min(weight2, weight3));
			if inside <= best_inside {
				continue;
			}
			best_inside = inside;
			if inside < 0.0 {
				weight1 = js_max(0.0, weight1);
				weight2 = js_max(0.0, weight2);
				weight3 = js_max(0.0, weight3);
				let sum = weight1 + weight2 + weight3;
				weight2 /= sum;
				weight3 /= sum;
			}
			best_height = first[1] + (second[1] - first[1]) * weight2 + (third[1] - first[1]) * weight3;
			if inside >= 0.0 {
				break;
			}
		}
		best_height
	}

	//==============================================================================
	/// 이음 비우기.
	//==============================================================================
	pub(crate) fn clear_links(&mut self) {
		self.link_first.fill(-1);
		self.link_list.clear();
	}

	//==============================================================================
	/// 이음 하나 더하기. (previous 는 앞 이음, 없으면 -1. 새 이음의 번호를 돌려준다)
	//==============================================================================
	pub(crate) fn add_link(&mut self, polygon: usize, previous: i32, target: u64, edge: usize, low: f64, high: f64) -> i32 {
		let link = self.link_list.len() as i32;
		self.link_list.push(NavigationTileLink3D {
			next: -1,
			target,
			edge,
			low,
			high,
		});
		if previous < 0 {
			self.link_first[polygon] = link;
		}
		else {
			self.link_list[previous as usize].next = link;
		}
		link
	}
}

//==============================================================================
/// 다각형의 이음을 차례로 도는 것.
//==============================================================================
pub(crate) struct NavigationTileLinkIterator3D<'a> {
	link_list: &'a [NavigationTileLink3D],
	next: i32,
}

impl Iterator for NavigationTileLinkIterator3D<'_> {
	type Item = NavigationTileLink3D;

	//==============================================================================
	/// 다음 이음.
	//==============================================================================
	fn next(&mut self) -> Option<NavigationTileLink3D> {
		if self.next < 0 {
			return None;
		}
		let link = self.link_list[self.next as usize];
		self.next = link.next;
		Some(link)
	}
}

//==============================================================================
/// 위에서 보아 선분에서 점과 가장 가까운 자리의 비. (0 부터 1)
//==============================================================================
pub(crate) fn compute_segment_amount(x: f64, z: f64, start_x: f64, start_z: f64, end_x: f64, end_z: f64) -> f64 {
	let direction_x = end_x - start_x;
	let direction_z = end_z - start_z;
	let length_squared = direction_x * direction_x + direction_z * direction_z;
	if length_squared <= 0.0 {
		return 0.0;
	}
	let amount = ((x - start_x) * direction_x + (z - start_z) * direction_z) / length_squared;
	if amount <= 0.0 {
		return 0.0;
	}
	if amount >= 1.0 { 1.0 } else { amount }
}
