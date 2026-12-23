//==============================================================================
//! 구역의 고리를 볼록 다각형으로 나누기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationpolygon3d.js 와 같은 셈, 같은 차례다.
//! - 구멍을 다리로 바깥 고리에 잇고 귀를 잘라 삼각형으로 나눈 뒤, 뒤집기로 델로네 삼각형을 만들고, 긴 변부터 지워 볼록 다각형으로 합친다.
//!   점은 칸 모서리의 정수라 도는 쪽과 외접원 견주기가 정확하다.
//==============================================================================
use super::navigationcontour3d::{are_segments_conflicting, collect_fan, collect_region_rings, compute_turn, get_fan_height, NavigationContourSet3D};
use super::navigationdetail3d::build_polygon_detail;
use super::navigationtile3d::NavigationTileData3D;
use super::navigationtilebuilder3d::NavigationTileWork3D;
use std::collections::HashMap;

/// 다각형 하나의 꼭짓점 한도.
const MAXIMUM_POLYGON_VERTICES: usize = 8;
/// 이웃이 없는 변. (다 이으면 남지 않는다)
const NO_NEIGHBOR: i32 = -1073741824;

//==============================================================================
/// 점 고리. (두 방향으로 이은 목록)
//==============================================================================
#[derive(Default)]
struct NavigationNodeList3D {
	place: Vec<(f64, f64)>,
	vertex: Vec<usize>,
	next: Vec<usize>,
	previous: Vec<usize>,
}

impl NavigationNodeList3D {
	//==============================================================================
	/// 점 더하기.
	//==============================================================================
	fn add(&mut self, place: (f64, f64), vertex: usize) -> usize {
		self.place.push(place);
		self.vertex.push(vertex);
		self.next.push(0);
		self.previous.push(0);
		self.place.len() - 1
	}

	//==============================================================================
	/// 두 점을 잇기.
	//==============================================================================
	fn link(&mut self, first: usize, second: usize) {
		self.next[first] = second;
		self.previous[second] = first;
	}

	//==============================================================================
	/// 세 점이 도는 쪽.
	//==============================================================================
	fn turn(&self, first: usize, second: usize, third: usize) -> f64 {
		compute_turn(self.place[first], self.place[second], self.place[third])
	}

	//==============================================================================
	/// 점에서 다른 점으로 가는 선이 고리 안쪽으로 뻗는지.
	//==============================================================================
	fn is_inside_cone(&self, node: usize, target: usize) -> bool {
		let previous = self.previous[node];
		let next = self.next[node];
		if self.place[previous] == self.place[next] {
			// 틈의 끝은 온 둘레가 안쪽이다. (틈을 따라 되돌아가는 쪽만 빼고)
			let origin = self.place[node];
			let along = (self.place[target].0 - origin.0) * (self.place[next].0 - origin.0) + (self.place[target].1 - origin.1) * (self.place[next].1 - origin.1);
			return self.turn(node, target, next) != 0.0 || along < 0.0;
		}
		if self.turn(previous, node, next) >= 0.0 {
			return self.turn(node, target, previous) > 0.0 && self.turn(target, node, next) > 0.0;
		}
		!(self.turn(node, target, next) >= 0.0 && self.turn(target, node, previous) >= 0.0)
	}

	//==============================================================================
	/// 귀인지. (볼록하고 안에 다른 점이 없는 모퉁이)
	//==============================================================================
	fn is_ear(&self, node: usize) -> bool {
		let previous = self.previous[node];
		let next = self.next[node];
		if self.turn(previous, node, next) <= 0.0 || !self.is_inside_cone(previous, next) || !self.is_inside_cone(next, previous) {
			return false;
		}
		let mut other = self.next[next];
		while other != previous {
			let place = self.place[other];
			if place != self.place[previous] && place != self.place[node] && place != self.place[next] && self.turn(previous, node, other) >= 0.0 && self.turn(node, next, other) >= 0.0 && self.turn(next, previous, other) >= 0.0 {
				return false;
			}
			other = self.next[other];
		}
		true
	}
}

//==============================================================================
/// 구멍 하나를 바깥 고리에 잇기. (outer 는 바깥 고리의 점 하나, hole 은 구멍의 가장 왼쪽 점, 잇지 못하면 false)
//==============================================================================
fn connect_hole(nodes: &mut NavigationNodeList3D, outer: usize, hole: usize) -> bool {
	let mut best = None;
	let mut best_distance = f64::MAX;
	let mut candidate = outer;
	loop {
		let offset_x = nodes.place[candidate].0 - nodes.place[hole].0;
		let offset_z = nodes.place[candidate].1 - nodes.place[hole].1;
		let distance = offset_x * offset_x + offset_z * offset_z;
		if distance == 0.0 {
			// 같은 자리에서 닿았으면 다리 없이 고리를 바꿔 잇는다.
			let next = nodes.next[candidate];
			nodes.link(candidate, nodes.next[hole]);
			nodes.link(hole, next);
			return true;
		}
		if distance < best_distance && nodes.is_inside_cone(candidate, hole) && nodes.is_inside_cone(hole, candidate) {
			let is_clear = (0..nodes.place.len()).all(|edge| !are_segments_conflicting(nodes.place[candidate], nodes.place[hole], nodes.place[edge], nodes.place[nodes.next[edge]]));
			if is_clear {
				best = Some(candidate);
				best_distance = distance;
			}
		}
		candidate = nodes.next[candidate];
		if candidate == outer {
			break;
		}
	}
	let Some(best) = best else {
		return false;
	};
	let outer_copy = nodes.add(nodes.place[best], nodes.vertex[best]);
	let hole_copy = nodes.add(nodes.place[hole], nodes.vertex[hole]);
	let outer_next = nodes.next[best];
	let hole_previous = nodes.previous[hole];
	nodes.link(best, hole);
	nodes.link(hole_previous, hole_copy);
	nodes.link(hole_copy, outer_copy);
	nodes.link(outer_copy, outer_next);
	true
}

//==============================================================================
/// 귀를 잘라 삼각형으로 나누기. (꼭짓점 번호로 셋씩, 온전히 나눴으면 true)
//==============================================================================
fn clip_ears(nodes: &mut NavigationNodeList3D, start: usize, triangle_list: &mut Vec<usize>) -> bool {
	let mut is_complete = true;
	let mut remaining = 1;
	let mut node = nodes.next[start];
	while node != start {
		remaining += 1;
		node = nodes.next[node];
	}
	while remaining > 3 {
		let mut ear = None;
		let mut candidate = node;
		for _ in 0..remaining {
			if nodes.is_ear(candidate) {
				ear = Some(candidate);
				break;
			}
			candidate = nodes.next[candidate];
		}
		let ear = match ear {
			Some(ear) => ear,
			None => {
				// 바른 고리에는 늘 귀가 있다. 그래도 없으면 볼록한 모퉁이를 억지로 자른다.
				is_complete = false;
				let mut forced = node;
				for _ in 0..remaining {
					if nodes.turn(nodes.previous[candidate], candidate, nodes.next[candidate]) > 0.0 {
						forced = candidate;
						break;
					}
					candidate = nodes.next[candidate];
				}
				forced
			}
		};
		let previous = nodes.previous[ear];
		let next = nodes.next[ear];
		if nodes.turn(previous, ear, next) > 0.0 {
			triangle_list.extend_from_slice(&[nodes.vertex[previous], nodes.vertex[ear], nodes.vertex[next]]);
		}
		nodes.link(previous, next);
		remaining -= 1;
		node = nodes.next[next];
	}
	let previous = nodes.previous[node];
	let next = nodes.next[node];
	if nodes.turn(previous, node, next) > 0.0 {
		triangle_list.extend_from_slice(&[nodes.vertex[previous], nodes.vertex[node], nodes.vertex[next]]);
	}
	else {
		is_complete = false;
	}
	is_complete
}

//==============================================================================
/// 넷째 점이 세 점의 외접원 안에 있는지. (양수면 안, 정수라 정확하다)
//==============================================================================
pub(crate) fn compute_in_circle(x: &[f64], z: &[f64], a: usize, b: usize, c: usize, d: usize) -> f64 {
	let ax = x[a] - x[d];
	let az = z[a] - z[d];
	let bx = x[b] - x[d];
	let bz = z[b] - z[d];
	let cx = x[c] - x[d];
	let cz = z[c] - z[d];
	let a_squared = ax * ax + az * az;
	let b_squared = bx * bx + bz * bz;
	let c_squared = cx * cx + cz * cz;
	ax * (bz * c_squared - b_squared * cz) - az * (bx * c_squared - b_squared * cx) + a_squared * (bx * cz - bz * cx)
}

//==============================================================================
/// 삼각형 그물의 변 뒤집기. (변 번호는 삼각형 x 3 + 변, 두 삼각형의 맞은편 점을 잇는 대각선으로 바꾸고 다시 볼 변을 쌓는다)
//==============================================================================
pub(crate) fn flip_edge(triangles: &mut [usize], neighbors: &mut [i32], edge: usize, stack: &mut Vec<usize>) {
	let other = neighbors[edge] as usize;
	let first = edge - edge % 3;
	let second = other - other % 3;
	let edge_next = first + (edge + 1) % 3;
	let edge_previous = first + (edge + 2) % 3;
	let other_next = second + (other + 1) % 3;
	let other_previous = second + (other + 2) % 3;
	let a = triangles[edge];
	let b = triangles[edge_next];
	let c = triangles[edge_previous];
	let d = triangles[other_previous];
	let neighbor_bc = neighbors[edge_next];
	let neighbor_ca = neighbors[edge_previous];
	let neighbor_ad = neighbors[other_next];
	let neighbor_db = neighbors[other_previous];
	triangles[first..first + 3].copy_from_slice(&[c, a, d]);
	triangles[second..second + 3].copy_from_slice(&[d, b, c]);
	neighbors[first..first + 3].copy_from_slice(&[neighbor_ca, neighbor_ad, second as i32 + 2]);
	neighbors[second..second + 3].copy_from_slice(&[neighbor_db, neighbor_bc, first as i32 + 2]);
	for outer in [first, first + 1, second, second + 1] {
		if neighbors[outer] >= 0 {
			neighbors[neighbors[outer] as usize] = outer as i32;
			stack.push(outer);
		}
	}
}

//==============================================================================
/// 델로네가 될 때까지 뒤집기.
//==============================================================================
fn flip_to_delaunay(contours: &NavigationContourSet3D, triangles: &mut [usize], neighbors: &mut [i32]) {
	let mut stack: Vec<usize> = (0..triangles.len()).rev().filter(|&edge| neighbors[edge] > edge as i32).collect();
	while let Some(edge) = stack.pop() {
		if neighbors[edge] < 0 {
			continue;
		}
		let other = neighbors[edge] as usize;
		let first = edge - edge % 3;
		let second = other - other % 3;
		let a = triangles[edge];
		let b = triangles[first + (edge + 1) % 3];
		let c = triangles[first + (edge + 2) % 3];
		let d = triangles[second + (other + 2) % 3];
		if compute_in_circle(&contours.vertex_x, &contours.vertex_z, a, b, c, d) > 0.0 {
			flip_edge(triangles, neighbors, edge, &mut stack);
		}
	}
}

//==============================================================================
/// 타일의 다각형 목록. (모으는 동안)
//==============================================================================
#[derive(Default)]
struct NavigationPolygonList3D {
	/// 다각형마다 꼭짓점 번호.
	vertex_lists: Vec<Vec<usize>>,
	/// 변마다 이웃 다각형, 또는 -1 - 선분 번호.
	edge_lists: Vec<Vec<i32>>,
	/// 다각형마다 삼각형. (꼭짓점 번호 셋씩)
	triangle_lists: Vec<Vec<usize>>,
	area_list: Vec<u8>,
	region_list: Vec<usize>,
}

//==============================================================================
/// 구역 하나를 볼록 다각형들로. (결과는 다각형 목록에 붙인다, 온전히 나눴으면 true)
//==============================================================================
fn polygonize_region(contours: &NavigationContourSet3D, region: usize, area: u8, polygons: &mut NavigationPolygonList3D) -> bool {
	let ring_list = collect_region_rings(contours, region);
	let mut nodes = NavigationNodeList3D::default();
	let mut segment_of_edge = HashMap::new();
	let mut hole_list: Vec<usize> = Vec::new();
	for (ring, point_list) in ring_list.iter().enumerate() {
		let start = nodes.place.len();
		let end = start + point_list.len();
		let mut leftmost = start;
		for &(vertex, _) in point_list {
			let index = nodes.add((contours.vertex_x[vertex], contours.vertex_z[vertex]), vertex);
			if nodes.place[index] < nodes.place[leftmost] {
				leftmost = index;
			}
		}
		for (order, &(vertex, segment)) in point_list.iter().enumerate() {
			let index = start + order;
			let next = if index + 1 < end { index + 1 } else { start };
			nodes.link(index, next);
			segment_of_edge.insert((vertex, nodes.vertex[next]), segment);
		}
		if ring > 0 {
			hole_list.push(leftmost);
		}
	}
	hole_list.sort_by(|&first, &second| nodes.place[first].partial_cmp(&nodes.place[second]).expect("정수 좌표").then(first.cmp(&second)));
	let mut is_complete = true;
	for hole in hole_list {
		if !connect_hole(&mut nodes, 0, hole) {
			is_complete = false;
		}
	}
	let mut triangles = Vec::new();
	if !clip_ears(&mut nodes, 0, &mut triangles) {
		is_complete = false;
	}

	// 이웃 잇기. (구역 경계의 변은 -1 - 선분 번호)
	let mut neighbors: Vec<i32> = Vec::with_capacity(triangles.len());
	let mut edge_of_pair: HashMap<(usize, usize), usize> = HashMap::new();
	for edge in 0..triangles.len() {
		let from = triangles[edge];
		let to = triangles[edge - edge % 3 + (edge + 1) % 3];
		if let Some(&segment) = segment_of_edge.get(&(from, to)) {
			neighbors.push(-1 - segment as i32);
			continue;
		}
		neighbors.push(NO_NEIGHBOR);
		if let Some(&other) = edge_of_pair.get(&(to, from)) {
			neighbors[edge] = other as i32;
			neighbors[other] = edge as i32;
		}
		edge_of_pair.insert((from, to), edge);
	}
	flip_to_delaunay(contours, &mut triangles, &mut neighbors);
	merge_triangles(contours, &triangles, &neighbors, area, polygons);
	is_complete
}

//==============================================================================
/// 삼각형을 볼록 다각형으로 합치기. (긴 변부터 한 번씩)
//==============================================================================
fn merge_triangles(contours: &NavigationContourSet3D, triangles: &[usize], neighbors: &[i32], area: u8, polygons: &mut NavigationPolygonList3D) {
	let place = |vertex: usize| (contours.vertex_x[vertex], contours.vertex_z[vertex]);
	let triangle_count = triangles.len() / 3;
	let mut root: Vec<usize> = (0..triangle_count).collect();
	let mut vertex_lists: Vec<Vec<usize>> = Vec::with_capacity(triangle_count);
	let mut edge_lists: Vec<Vec<i32>> = Vec::with_capacity(triangle_count);
	let mut order_list = Vec::new();
	let mut length_list = Vec::with_capacity(triangles.len());
	for triangle in 0..triangle_count {
		let base = triangle * 3;
		vertex_lists.push(triangles[base..base + 3].to_vec());
		let mut edges = Vec::with_capacity(3);
		for side in 0..3 {
			let edge = base + side;
			let other = neighbors[edge];
			let from = place(triangles[edge]);
			let to = place(triangles[base + (side + 1) % 3]);
			let offset_x = to.0 - from.0;
			let offset_z = to.1 - from.1;
			length_list.push(offset_x * offset_x + offset_z * offset_z);
			edges.push(if other >= 0 { other.min(edge as i32) } else { other });
			if other > edge as i32 {
				order_list.push(edge);
			}
		}
		edge_lists.push(edges);
	}
	order_list.sort_by(|&first, &second| length_list[second].partial_cmp(&length_list[first]).expect("정수 길이").then(first.cmp(&second)));
	for edge in order_list {
		let first = find_root(&mut root, edge / 3);
		let second = find_root(&mut root, neighbors[edge] as usize / 3);
		if first == second {
			continue;
		}
		let first_vertices = &vertex_lists[first];
		let second_vertices = &vertex_lists[second];
		let first_count = first_vertices.len();
		let second_count = second_vertices.len();
		if first_count + second_count - 2 > MAXIMUM_POLYGON_VERTICES {
			continue;
		}
		let first_side = edge_lists[first].iter().position(|&tag| tag == edge as i32).expect("합칠 변");
		let second_side = edge_lists[second].iter().position(|&tag| tag == edge as i32).expect("합칠 변");
		let start = place(first_vertices[first_side]);
		let end = place(first_vertices[(first_side + 1) % first_count]);
		let before_start = place(first_vertices[(first_side + first_count - 1) % first_count]);
		let after_end = place(first_vertices[(first_side + 2) % first_count]);
		let after_start = place(second_vertices[(second_side + 2) % second_count]);
		let before_end = place(second_vertices[(second_side + second_count - 1) % second_count]);
		if compute_turn(before_start, start, after_start) < 0.0 || compute_turn(before_end, end, after_end) < 0.0 {
			continue;
		}
		let mut merged_vertices = Vec::with_capacity(first_count + second_count - 2);
		let mut merged_edges = Vec::with_capacity(first_count + second_count - 2);
		for step in 1..first_count {
			merged_vertices.push(first_vertices[(first_side + step) % first_count]);
			merged_edges.push(edge_lists[first][(first_side + step) % first_count]);
		}
		for step in 1..second_count {
			merged_vertices.push(second_vertices[(second_side + step) % second_count]);
			merged_edges.push(edge_lists[second][(second_side + step) % second_count]);
		}
		let target = first.min(second);
		root[first.max(second)] = target;
		vertex_lists[target] = merged_vertices;
		edge_lists[target] = merged_edges;
	}
	let mut polygon_of_root = vec![usize::MAX; triangle_count];
	let first_polygon = polygons.vertex_lists.len();
	for triangle in 0..triangle_count {
		if root[triangle] == triangle {
			polygon_of_root[triangle] = polygons.vertex_lists.len();
			polygons.vertex_lists.push(std::mem::take(&mut vertex_lists[triangle]));
			polygons.edge_lists.push(std::mem::take(&mut edge_lists[triangle]));
			polygons.triangle_lists.push(Vec::new());
			polygons.area_list.push(area);
		}
	}
	for triangle in 0..triangle_count {
		let polygon = polygon_of_root[find_root(&mut root, triangle)];
		polygons.triangle_lists[polygon].extend_from_slice(&triangles[triangle * 3..triangle * 3 + 3]);
	}
	for polygon in first_polygon..polygons.edge_lists.len() {
		for tag in polygons.edge_lists[polygon].iter_mut() {
			if *tag >= 0 {
				let first = polygon_of_root[find_root(&mut root, *tag as usize / 3)];
				let second = polygon_of_root[find_root(&mut root, neighbors[*tag as usize] as usize / 3)];
				*tag = if first == polygon { second as i32 } else { first as i32 };
			}
		}
	}
}

//==============================================================================
/// 합친 다각형의 대표 삼각형.
//==============================================================================
fn find_root(root: &mut [usize], triangle: usize) -> usize {
	let mut current = triangle;
	while root[current] != current {
		root[current] = root[root[current]];
		current = root[current];
	}
	current
}

//==============================================================================
/// 타일의 다각형 모두 짓기.
//==============================================================================
pub(crate) fn build_tile_polygons(work: &NavigationTileWork3D, contours: &NavigationContourSet3D, tile_data: &mut NavigationTileData3D) {
	let mut polygons = NavigationPolygonList3D::default();
	for region in 1..=work.region_count {
		if !polygonize_region(contours, region, work.region_area[region], &mut polygons) {
			tile_data.failure_count += 1;
		}
		polygons.region_list.resize(polygons.vertex_lists.len(), region);
	}
	let polygon_count = polygons.vertex_lists.len();

	// 구역 경계의 변을 건너편 다각형으로 바꾼다.
	let mut segment_polygon = vec![-1i32; contours.segment_label.len() * 2];
	for (polygon, edges) in polygons.edge_lists.iter().enumerate() {
		for &edge in edges {
			if edge < 0 && edge != NO_NEIGHBOR {
				segment_polygon[(-1 - edge) as usize] = polygon as i32;
			}
		}
	}

	for vertex in 0..contours.vertex_x.len() {
		tile_data.corner_x.push(contours.vertex_x[vertex] as u16);
		tile_data.corner_z.push(contours.vertex_z[vertex] as u16);
		tile_data.heights.push(contours.vertex_height[vertex] as f32 as f64);
	}
	let mut height_board = NavigationHeightBoard3D::new(work);
	let mut board_region = 0;
	for polygon in 0..polygon_count {
		let vertices = &polygons.vertex_lists[polygon];
		for (side, &vertex) in vertices.iter().enumerate() {
			let mut neighbor = polygons.edge_lists[polygon][side];
			if neighbor == NO_NEIGHBOR {
				neighbor = -1;
			}
			else if neighbor < 0 {
				let segment = (-1 - neighbor) as usize;
				let label = contours.segment_label[segment >> 1];
				neighbor = if label > 0 {
					segment_polygon[segment ^ 1]
				}
				else if label == 0 {
					-1
				}
				else {
					label - 1
				};
			}
			tile_data.polygon_vertices.push(vertex as u16);
			tile_data.polygon_neighbors.push(neighbor);
		}
		tile_data.polygon_starts.push(tile_data.polygon_vertices.len());
		tile_data.polygon_areas.push(polygons.area_list[polygon]);
		if work.settings.detail_sample_distance > 0.0 && board_region != polygons.region_list[polygon] {
			board_region = polygons.region_list[polygon];
			height_board.fill(board_region);
		}
		build_polygon_detail(work, contours, &height_board, vertices, &polygons.triangle_lists[polygon], tile_data);
	}
	tile_data.polygon_count = polygon_count;
}

//==============================================================================
/// 구역 하나의 모서리 높이판. (구역의 칸과, 이어진 둘레 두 칸)
//==============================================================================
pub(crate) struct NavigationHeightBoard3D<'a> {
	work: &'a NavigationTileWork3D,
	stride: usize,
	heights: Vec<f64>,
	touched_list: Vec<usize>,
	stamp: Vec<i32>,
}

impl<'a> NavigationHeightBoard3D<'a> {
	//==============================================================================
	/// 생성.
	//==============================================================================
	fn new(work: &'a NavigationTileWork3D) -> NavigationHeightBoard3D<'a> {
		let stride = work.size + 1;
		NavigationHeightBoard3D {
			work,
			stride,
			heights: vec![f64::NAN; stride * stride],
			touched_list: Vec::new(),
			stamp: vec![0; work.open_count],
		}
	}

	//==============================================================================
	/// 구역의 높이 채우기.
	//==============================================================================
	fn fill(&mut self, region: usize) {
		let work = self.work;
		let region_value = region as i32;
		for corner in std::mem::take(&mut self.touched_list) {
			self.heights[corner] = f64::NAN;
		}
		let mut front_list = vec![work.region_first[region]];
		self.stamp[front_list[0]] = region_value;
		let mut order = 0;
		while order < front_list.len() {
			let index = front_list[order];
			self.write(index);
			for direction in 0..4 {
				let neighbor = work.open_link[index * 4 + direction];
				if neighbor >= 0 && work.open_region[neighbor as usize] == region_value && self.stamp[neighbor as usize] != region_value {
					self.stamp[neighbor as usize] = region_value;
					front_list.push(neighbor as usize);
				}
			}
			order += 1;
		}
		// 줄인 외곽선이 구역 밖으로 조금 나가므로 둘레로 두 칸 더 채운다.
		for _ in 0..2 {
			let mut next_list = Vec::new();
			for &index in &front_list {
				for direction in 0..4 {
					let neighbor = work.open_link[index * 4 + direction];
					if neighbor >= 0 && self.stamp[neighbor as usize] != region_value {
						self.stamp[neighbor as usize] = region_value;
						self.write(neighbor as usize);
						next_list.push(neighbor as usize);
					}
				}
			}
			front_list = next_list;
		}
	}

	//==============================================================================
	/// 칸 하나의 네 모서리 적기. (이미 적힌 모서리는 둔다)
	//==============================================================================
	fn write(&mut self, index: usize) {
		let work = self.work;
		let cell_column = work.open_column[index] % work.width;
		let cell_row = work.open_column[index] / work.width;
		if cell_column < work.border || cell_row < work.border || cell_column >= work.border + work.size || cell_row >= work.border + work.size {
			return;
		}
		let column = cell_column - work.border;
		let row = cell_row - work.border;
		for corner in 0..4 {
			let x = column + usize::from(corner == 1 || corner == 2);
			let z = row + usize::from(corner == 0 || corner == 1);
			let place = z * self.stride + x;
			if self.heights[place].is_nan() {
				self.heights[place] = get_fan_height(work, &collect_fan(work, index, corner));
				self.touched_list.push(place);
			}
		}
	}

	//==============================================================================
	/// 자리의 높이. (네 모서리의 겹선형 보간, 아는 모서리가 없으면 NaN)
	//==============================================================================
	pub(crate) fn sample(&self, x: f64, z: f64) -> f64 {
		let column = (x.floor() as usize).min(self.stride - 2);
		let row = (z.floor() as usize).min(self.stride - 2);
		let amount_x = x - column as f64;
		let amount_z = z - row as f64;
		let mut sum = 0.0;
		let mut weight_sum = 0.0;
		for corner in 0..4 {
			let is_right = corner == 1 || corner == 3;
			let is_far = corner >= 2;
			let height = self.heights[(row + usize::from(is_far)) * self.stride + column + usize::from(is_right)];
			let weight = (if is_right { amount_x } else { 1.0 - amount_x }) * (if is_far { amount_z } else { 1.0 - amount_z });
			if weight > 0.0 && !height.is_nan() {
				sum += height * weight;
				weight_sum += weight;
			}
		}
		if weight_sum > 0.000001 {
			sum / weight_sum
		}
		else {
			f64::NAN
		}
	}
}
