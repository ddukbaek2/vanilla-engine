//==============================================================================
//! 다각형의 높이 메시. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationdetail3d.js 와 같은 셈, 같은 차례다.
//! - 다각형의 변과 안쪽을 일정한 간격으로 재어, 지금 면과 실제 높이가 한도보다 다른 점을 가장 큰 것부터 넣고 델로네로 다시 뒤집는다.
//!   변의 점은 두 다각형이 같은 방향에서 재므로 이웃한 두 면의 변이 같다.
//==============================================================================
use super::navigationcontour3d::NavigationContourSet3D;
use super::navigationpolygon3d::{compute_in_circle, flip_edge, NavigationHeightBoard3D};
use super::navigationtile3d::NavigationTileData3D;
use super::navigationtilebuilder3d::NavigationTileWork3D;
use crate::experimental::jsmath::{js_max, js_min};

/// 이보다 납작한 삼각형은 만들지 않는다. (넓이의 두 배, 칸 단위)
const FLAT_AREA: f64 = 0.000001;
/// 외접원 견주기의 봐주는 폭. (실수 좌표라 둔다)
const CIRCLE_TOLERANCE: f64 = 0.0000001;
/// 다각형 하나에 더하는 점의 한도.
const MAXIMUM_DETAIL_POINTS: usize = 256;

//==============================================================================
/// 다각형 하나의 삼각형 그물.
//==============================================================================
#[derive(Default)]
struct NavigationDetailMesh3D {
	x: Vec<f64>,
	z: Vec<f64>,
	height: Vec<f64>,
	triangles: Vec<usize>,
	neighbors: Vec<i32>,
	stack: Vec<usize>,
}

impl NavigationDetailMesh3D {
	//==============================================================================
	/// 점 더하기.
	//==============================================================================
	fn add_point(&mut self, x: f64, z: f64, height: f64) -> usize {
		self.x.push(x);
		self.z.push(z);
		self.height.push(height);
		self.x.len() - 1
	}

	//==============================================================================
	/// 세 점의 넓이의 두 배. (반시계면 양수)
	//==============================================================================
	fn area(&self, first: usize, second: usize, third: usize) -> f64 {
		(self.x[second] - self.x[first]) * (self.z[third] - self.z[first]) - (self.z[second] - self.z[first]) * (self.x[third] - self.x[first])
	}

	//==============================================================================
	/// 두 변을 이웃으로 잇기. (음수면 바깥)
	//==============================================================================
	fn link(&mut self, edge: usize, other: i32) {
		self.neighbors[edge] = other;
		if other >= 0 {
			self.neighbors[other as usize] = edge as i32;
		}
	}

	//==============================================================================
	/// 새 삼각형. (이웃은 부르는 쪽이 잇는다, 첫 변의 번호를 돌려준다)
	//==============================================================================
	fn add_triangle(&mut self, a: usize, b: usize, c: usize) -> usize {
		let base = self.triangles.len();
		self.triangles.extend_from_slice(&[a, b, c]);
		self.neighbors.extend_from_slice(&[-1, -1, -1]);
		base
	}

	//==============================================================================
	/// 변 위의 점으로 변을 나누기. (이웃이 있으면 두 삼각형 다)
	//==============================================================================
	fn split_edge(&mut self, edge: usize, point: usize) {
		let other = self.neighbors[edge];
		let first = edge - edge % 3;
		let a = self.triangles[edge];
		let b = self.triangles[first + (edge + 1) % 3];
		let c = self.triangles[first + (edge + 2) % 3];
		let neighbor_bc = self.neighbors[first + (edge + 1) % 3];
		let neighbor_ca = self.neighbors[first + (edge + 2) % 3];
		let second = self.add_triangle(point, b, c);
		self.triangles[first..first + 3].copy_from_slice(&[a, point, c]);
		self.neighbors[first] = -1;
		self.link(first + 1, second as i32 + 2);
		self.link(first + 2, neighbor_ca);
		self.link(second + 1, neighbor_bc);
		self.stack.push(first + 2);
		self.stack.push(second + 1);
		if other >= 0 {
			let other = other as usize;
			let third = other - other % 3;
			let d = self.triangles[third + (other + 2) % 3];
			let neighbor_ad = self.neighbors[third + (other + 1) % 3];
			let neighbor_db = self.neighbors[third + (other + 2) % 3];
			let fourth = self.add_triangle(point, a, d);
			self.triangles[third..third + 3].copy_from_slice(&[b, point, d]);
			self.link(third + 1, fourth as i32 + 2);
			self.link(third + 2, neighbor_db);
			self.link(fourth + 1, neighbor_ad);
			self.link(first, fourth as i32);
			self.link(second, third as i32);
			self.stack.push(third + 2);
			self.stack.push(fourth + 1);
		}
		self.legalize();
	}

	//==============================================================================
	/// 삼각형 안의 점으로 셋으로 나누기.
	//==============================================================================
	fn split_triangle(&mut self, triangle: usize, point: usize) {
		let first = triangle * 3;
		let a = self.triangles[first];
		let b = self.triangles[first + 1];
		let c = self.triangles[first + 2];
		let neighbor_bc = self.neighbors[first + 1];
		let neighbor_ca = self.neighbors[first + 2];
		let second = self.add_triangle(b, c, point);
		let third = self.add_triangle(c, a, point);
		self.triangles[first + 2] = point;
		self.link(second, neighbor_bc);
		self.link(third, neighbor_ca);
		self.link(first + 1, second as i32 + 2);
		self.link(second + 1, third as i32 + 2);
		self.link(third + 1, first as i32 + 2);
		self.stack.extend_from_slice(&[first, second, third]);
		self.legalize();
	}

	//==============================================================================
	/// 쌓인 변을 델로네가 되게 뒤집기.
	//==============================================================================
	fn legalize(&mut self) {
		let mut budget = 64 + self.triangles.len() * 4;
		while budget > 0 {
			let Some(edge) = self.stack.pop() else {
				break;
			};
			budget -= 1;
			if self.neighbors[edge] < 0 {
				continue;
			}
			let other = self.neighbors[edge] as usize;
			let first = edge - edge % 3;
			let second = other - other % 3;
			let a = self.triangles[edge];
			let b = self.triangles[first + (edge + 1) % 3];
			let c = self.triangles[first + (edge + 2) % 3];
			let d = self.triangles[second + (other + 2) % 3];
			if compute_in_circle(&self.x, &self.z, a, b, c, d) > CIRCLE_TOLERANCE && self.area(c, a, d) > FLAT_AREA && self.area(d, b, c) > FLAT_AREA {
				flip_edge(&mut self.triangles, &mut self.neighbors, edge, &mut self.stack);
			}
		}
		self.stack.clear();
	}

	//==============================================================================
	/// 자리를 담은 삼각형.
	//==============================================================================
	fn find_triangle(&self, x: f64, z: f64) -> Option<usize> {
		(0..self.triangles.len() / 3).find(|triangle| {
			(0..3).all(|side| {
				let from = self.triangles[triangle * 3 + side];
				let to = self.triangles[triangle * 3 + (side + 1) % 3];
				(self.x[to] - self.x[from]) * (z - self.z[from]) - (self.z[to] - self.z[from]) * (x - self.x[from]) >= -FLAT_AREA
			})
		})
	}

	//==============================================================================
	/// 삼각형 위의 높이.
	//==============================================================================
	fn interpolate_height(&self, triangle: usize, x: f64, z: f64) -> f64 {
		let a = self.triangles[triangle * 3];
		let b = self.triangles[triangle * 3 + 1];
		let c = self.triangles[triangle * 3 + 2];
		let total = self.area(a, b, c);
		let weight_b = ((x - self.x[a]) * (self.z[c] - self.z[a]) - (z - self.z[a]) * (self.x[c] - self.x[a])) / total;
		let weight_c = ((self.x[b] - self.x[a]) * (z - self.z[a]) - (self.z[b] - self.z[a]) * (x - self.x[a])) / total;
		self.height[a] + (self.height[b] - self.height[a]) * weight_b + (self.height[c] - self.height[a]) * weight_c
	}
}

//==============================================================================
/// 변의 높이 점 넣기. (sample_step 은 점의 간격, 칸)
//==============================================================================
fn sample_edge(mesh: &mut NavigationDetailMesh3D, height_board: &NavigationHeightBoard3D, start: usize, end: usize, sample_step: f64, maximum_error: f64) {
	// 두 다각형이 같은 점을 재도록 앞선 끝에서 잰다.
	let is_swapped = mesh.x[start] > mesh.x[end] || (mesh.x[start] == mesh.x[end] && mesh.z[start] > mesh.z[end]);
	let (from, to) = if is_swapped { (end, start) } else { (start, end) };
	let offset_x = mesh.x[to] - mesh.x[from];
	let offset_z = mesh.z[to] - mesh.z[from];
	let count = ((offset_x * offset_x + offset_z * offset_z).sqrt() / sample_step).ceil() as usize;
	if count < 2 {
		return;
	}
	let mut height_list = vec![mesh.height[from]];
	for index in 1..count {
		let amount = index as f64 / count as f64;
		height_list.push(height_board.sample(mesh.x[from] + offset_x * amount, mesh.z[from] + offset_z * amount));
	}
	height_list.push(mesh.height[to]);
	let mut is_chosen = vec![false; count + 1];
	let mut stack = vec![(0, count)];
	let mut chosen_count = 0;
	while let Some((first, last)) = stack.pop() {
		let mut farthest = None;
		let mut farthest_error = maximum_error;
		for index in first + 1..last {
			let expected = height_list[first] + (height_list[last] - height_list[first]) * ((index - first) as f64 / (last - first) as f64);
			let error = (height_list[index] - expected).abs();
			if error > farthest_error {
				farthest = Some(index);
				farthest_error = error;
			}
		}
		if let Some(farthest) = farthest {
			is_chosen[farthest] = true;
			chosen_count += 1;
			stack.push((farthest, last));
			stack.push((first, farthest));
		}
	}
	if chosen_count == 0 {
		return;
	}
	let mut previous = start;
	for step in 1..count {
		let index = if is_swapped { count - step } else { step };
		if !is_chosen[index] {
			continue;
		}
		let edge = (0..mesh.triangles.len()).find(|&candidate| mesh.neighbors[candidate] < 0 && mesh.triangles[candidate] == previous && mesh.triangles[candidate - candidate % 3 + (candidate + 1) % 3] == end);
		let Some(edge) = edge else {
			return;
		};
		let amount = index as f64 / count as f64;
		let point = mesh.add_point(mesh.x[from] + offset_x * amount, mesh.z[from] + offset_z * amount, height_list[index]);
		mesh.split_edge(edge, point);
		previous = point;
	}
}

//==============================================================================
/// 안쪽의 높이 점 넣기. (차이가 가장 큰 것부터)
//==============================================================================
fn sample_inside(mesh: &mut NavigationDetailMesh3D, height_board: &NavigationHeightBoard3D, vertex_count: usize, sample_step: f64, maximum_error: f64) {
	let mut minimum_x = mesh.x[0];
	let mut maximum_x = mesh.x[0];
	let mut minimum_z = mesh.z[0];
	let mut maximum_z = mesh.z[0];
	for index in 1..vertex_count {
		minimum_x = js_min(minimum_x, mesh.x[index]);
		maximum_x = js_max(maximum_x, mesh.x[index]);
		minimum_z = js_min(minimum_z, mesh.z[index]);
		maximum_z = js_max(maximum_z, mesh.z[index]);
	}
	let mut sample_list: Vec<(f64, f64, f64)> = Vec::new();
	let mut row = (minimum_z / sample_step).ceil();
	while row * sample_step < maximum_z {
		let mut column = (minimum_x / sample_step).ceil();
		while column * sample_step < maximum_x {
			let x = column * sample_step;
			let z = row * sample_step;
			let is_inside = (0..vertex_count).all(|index| {
				let next = (index + 1) % vertex_count;
				let edge_x = mesh.x[next] - mesh.x[index];
				let edge_z = mesh.z[next] - mesh.z[index];
				let cross = edge_x * (z - mesh.z[index]) - edge_z * (x - mesh.x[index]);
				cross > 0.5 * sample_step * (edge_x * edge_x + edge_z * edge_z).sqrt()
			});
			if is_inside {
				let height = height_board.sample(x, z);
				if !height.is_nan() {
					sample_list.push((x, z, height));
				}
			}
			column += 1.0;
		}
		row += 1.0;
	}
	let mut is_used = vec![false; sample_list.len()];
	while mesh.x.len() < MAXIMUM_DETAIL_POINTS {
		let mut best = None;
		let mut best_error = maximum_error;
		for (sample, &(x, z, height)) in sample_list.iter().enumerate() {
			if is_used[sample] {
				continue;
			}
			let Some(triangle) = mesh.find_triangle(x, z) else {
				continue;
			};
			let error = (height - mesh.interpolate_height(triangle, x, z)).abs();
			if error > best_error {
				best = Some((sample, triangle));
				best_error = error;
			}
		}
		let Some((best, best_triangle)) = best else {
			return;
		};
		is_used[best] = true;
		let (x, z, height) = sample_list[best];
		let point = mesh.add_point(x, z, height);
		let mut flat_edge = None;
		for side in 0..3 {
			let edge = best_triangle * 3 + side;
			if mesh.area(mesh.triangles[edge], mesh.triangles[best_triangle * 3 + (side + 1) % 3], point) <= FLAT_AREA {
				flat_edge = Some(edge);
			}
		}
		match flat_edge {
			Some(edge) => mesh.split_edge(edge, point),
			None => mesh.split_triangle(best_triangle, point),
		}
	}
}

//==============================================================================
/// 다각형 하나의 높이 메시를 지어 타일 자료에 붙이기. (triangle_list 는 다각형을 이루는 삼각형, 꼭짓점 번호 셋씩)
//==============================================================================
pub(crate) fn build_polygon_detail(work: &NavigationTileWork3D, contours: &NavigationContourSet3D, height_board: &NavigationHeightBoard3D, vertices: &[usize], triangle_list: &[usize], tile_data: &mut NavigationTileData3D) {
	let settings = &work.settings;
	let mut mesh = NavigationDetailMesh3D::default();
	let vertex_count = vertices.len();
	for &vertex in vertices {
		mesh.add_point(contours.vertex_x[vertex], contours.vertex_z[vertex], contours.vertex_height[vertex]);
	}
	for vertex in triangle_list {
		mesh.triangles.push(vertices.iter().position(|other| other == vertex).expect("다각형의 꼭짓점"));
		mesh.neighbors.push(-1);
	}
	if settings.detail_sample_distance > 0.0 {
		for edge in 0..mesh.triangles.len() {
			let from = mesh.triangles[edge];
			let to = mesh.triangles[edge - edge % 3 + (edge + 1) % 3];
			for other in 0..edge {
				if mesh.triangles[other] == to && mesh.triangles[other - other % 3 + (other + 1) % 3] == from {
					mesh.link(edge, other as i32);
				}
			}
		}
		let sample_step = js_max(1.0, (settings.detail_sample_distance / settings.cell_size + 0.5).floor());
		for index in 0..vertex_count {
			sample_edge(&mut mesh, height_board, index, (index + 1) % vertex_count, sample_step, settings.detail_maximum_error);
		}
		sample_inside(&mut mesh, height_board, vertex_count, sample_step, settings.detail_maximum_error);
	}
	for point in vertex_count..mesh.x.len() {
		tile_data.detail_vertices.extend_from_slice(&[mesh.x[point] as f32 as f64, mesh.z[point] as f32 as f64, mesh.height[point] as f32 as f64]);
	}
	tile_data.detail_triangles.extend(mesh.triangles.iter().map(|&point| point as u16));
	tile_data.detail_vertex_starts.push(tile_data.detail_vertices.len() / 3);
	tile_data.detail_triangle_starts.push(tile_data.detail_triangles.len() / 3);
}
