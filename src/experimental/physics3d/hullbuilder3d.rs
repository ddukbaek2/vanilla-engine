//==============================================================================
//! 볼록 껍질 자료와 짓기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/hullbuilder3d.js 와 같은 셈, 같은 차례다.
//! - 껍질은 바깥에서 가장 먼 점을 하나씩 더해 가며 짓는다. (퀵헐: 점마다 보이는 면을 지우고 지평선 모서리에서 새 면을 세운다, Barber 1996)
//!   다 지은 뒤 한 평면에 놓인 삼각형을 다각형 면으로 합치고, 면 둘에만 걸친 꼭짓점(곧은 모서리 위의 점)은 뺀다.
//==============================================================================
use crate::experimental::jsmath::js_max;
use crate::experimental::physics2d::body2d::NO_INDEX;

//==============================================================================
/// 볼록 다면체 자료. (꼭짓점, 면, 모서리)
/// - 면의 꼭짓점은 바깥에서 보아 반시계다. 모서리 e 는 edge_vertices[2e] 에서 [2e + 1] 로 가고, 그 방향으로 도는 면이 edge_faces[2e], 거꾸로 도는 면이 [2e + 1] 이다.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct HullData3D {
	pub(crate) vertex_count: usize,
	pub(crate) vertices: Vec<f64>,
	pub(crate) face_count: usize,
	pub(crate) face_normals: Vec<f64>,
	pub(crate) face_offsets: Vec<f64>,
	pub(crate) face_starts: Vec<usize>,
	pub(crate) face_vertices: Vec<usize>,
	pub(crate) edge_count: usize,
	pub(crate) edge_vertices: Vec<usize>,
	pub(crate) edge_faces: Vec<usize>,
}

//==============================================================================
/// 짓는 동안의 삼각형 면 묶음.
//==============================================================================
#[derive(Clone, Debug, Default)]
struct HullBuildState {
	/// 면마다 세 점.
	triangle_vertices: Vec<usize>,
	/// 면마다 세 이웃. (i 번째 모서리 건너편)
	triangle_neighbors: Vec<usize>,
	/// 면마다 세 값.
	triangle_normals: Vec<f64>,
	triangle_offsets: Vec<f64>,
	triangle_areas: Vec<f64>,
	triangle_alive: Vec<bool>,
}

//==============================================================================
/// 꼭짓점과 면 고리로 다면체 자료 채우기. (면 법선, 평면, 모서리를 셈한다)
//==============================================================================
pub(crate) fn create_hull_data(vertices: &[f64], face_starts: &[usize], face_vertices: &[usize]) -> HullData3D {
	let mut hull = HullData3D::default();
	let vertex_count = vertices.len() / 3;
	let face_count = face_starts.len() - 1;
	hull.vertex_count = vertex_count;
	hull.vertices = vertices.to_vec();
	hull.face_count = face_count;
	hull.face_normals = vec![0.0; face_count * 3];
	hull.face_offsets = vec![0.0; face_count];
	hull.face_starts = face_starts.to_vec();
	hull.face_vertices = face_vertices.to_vec();
	for face_index in 0..face_count {
		let start = face_starts[face_index];
		let end = face_starts[face_index + 1];
		// 고리의 법선. (뉴웰의 셈, 넓이의 두 배 길이)
		let mut normal_x = 0.0;
		let mut normal_y = 0.0;
		let mut normal_z = 0.0;
		let base = face_vertices[start] * 3;
		for index in start + 1..(end - 1) {
			let second = face_vertices[index] * 3;
			let third = face_vertices[index + 1] * 3;
			let edge1_x = vertices[second] - vertices[base];
			let edge1_y = vertices[second + 1] - vertices[base + 1];
			let edge1_z = vertices[second + 2] - vertices[base + 2];
			let edge2_x = vertices[third] - vertices[base];
			let edge2_y = vertices[third + 1] - vertices[base + 1];
			let edge2_z = vertices[third + 2] - vertices[base + 2];
			normal_x += edge1_y * edge2_z - edge1_z * edge2_y;
			normal_y += edge1_z * edge2_x - edge1_x * edge2_z;
			normal_z += edge1_x * edge2_y - edge1_y * edge2_x;
		}
		let length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
		if length > 0.0 {
			normal_x = normal_x / length;
			normal_y = normal_y / length;
			normal_z = normal_z / length;
		}
		let mut plane_offset = -f64::MAX;
		for index in start..end {
			let vertex = face_vertices[index] * 3;
			plane_offset = js_max(plane_offset, normal_x * vertices[vertex] + normal_y * vertices[vertex + 1] + normal_z * vertices[vertex + 2]);
		}
		hull.face_normals[face_index * 3] = normal_x;
		hull.face_normals[face_index * 3 + 1] = normal_y;
		hull.face_normals[face_index * 3 + 2] = normal_z;
		hull.face_offsets[face_index] = plane_offset;
	}

	// 모서리. (면마다 도는 방향의 모서리를 보고, 거꾸로 도는 짝 면을 찾는다)
	let mut edge_vertex_list = Vec::new();
	let mut edge_face_list = Vec::new();
	for face_index in 0..face_count {
		let start = face_starts[face_index];
		let end = face_starts[face_index + 1];
		for index in start..end {
			let vertex1 = face_vertices[index];
			let vertex2 = face_vertices[if index + 1 < end { index + 1 } else { start }];
			if vertex1 > vertex2 {
				continue;
			}
			let twin_face = find_face_with_edge(face_starts, face_vertices, face_count, vertex2, vertex1);
			if twin_face == NO_INDEX {
				continue;
			}
			edge_vertex_list.push(vertex1);
			edge_vertex_list.push(vertex2);
			edge_face_list.push(face_index);
			edge_face_list.push(twin_face);
		}
	}
	hull.edge_count = edge_vertex_list.len() / 2;
	hull.edge_vertices = edge_vertex_list;
	hull.edge_faces = edge_face_list;
	hull
}

//==============================================================================
/// 그 방향의 모서리를 가진 면 찾기. (없으면 -1)
//==============================================================================
fn find_face_with_edge(face_starts: &[usize], face_vertices: &[usize], face_count: usize, vertex1: usize, vertex2: usize) -> usize {
	for face_index in 0..face_count {
		let start = face_starts[face_index];
		let end = face_starts[face_index + 1];
		for index in start..end {
			if face_vertices[index] == vertex1 && face_vertices[if index + 1 < end { index + 1 } else { start }] == vertex2 {
				return face_index;
			}
		}
	}
	NO_INDEX
}

//==============================================================================
/// 삼각형 면 더하기. (번호를 돌려준다)
//==============================================================================
fn add_triangle(state: &mut HullBuildState, points: &[f64], vertex1: usize, vertex2: usize, vertex3: usize) -> usize {
	let first = vertex1 * 3;
	let second = vertex2 * 3;
	let third = vertex3 * 3;
	let edge1_x = points[second] - points[first];
	let edge1_y = points[second + 1] - points[first + 1];
	let edge1_z = points[second + 2] - points[first + 2];
	let edge2_x = points[third] - points[first];
	let edge2_y = points[third + 1] - points[first + 1];
	let edge2_z = points[third + 2] - points[first + 2];
	let mut normal_x = edge1_y * edge2_z - edge1_z * edge2_y;
	let mut normal_y = edge1_z * edge2_x - edge1_x * edge2_z;
	let mut normal_z = edge1_x * edge2_y - edge1_y * edge2_x;
	let length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
	if length > 0.0 {
		normal_x = normal_x / length;
		normal_y = normal_y / length;
		normal_z = normal_z / length;
	}
	state.triangle_vertices.push(vertex1);
	state.triangle_vertices.push(vertex2);
	state.triangle_vertices.push(vertex3);
	state.triangle_neighbors.push(NO_INDEX);
	state.triangle_neighbors.push(NO_INDEX);
	state.triangle_neighbors.push(NO_INDEX);
	state.triangle_normals.push(normal_x);
	state.triangle_normals.push(normal_y);
	state.triangle_normals.push(normal_z);
	state.triangle_offsets.push(normal_x * points[first] + normal_y * points[first + 1] + normal_z * points[first + 2]);
	state.triangle_areas.push(length);
	state.triangle_alive.push(true);
	state.triangle_alive.len() - 1
}

//==============================================================================
/// 점에서 삼각형 면까지의 거리. (바깥이 양수)
//==============================================================================
fn compute_plane_distance(state: &HullBuildState, points: &[f64], triangle: usize, point: usize) -> f64 {
	let normal = triangle * 3;
	let position = point * 3;
	state.triangle_normals[normal] * points[position] + state.triangle_normals[normal + 1] * points[position + 1] + state.triangle_normals[normal + 2] * points[position + 2] - state.triangle_offsets[triangle]
}

//==============================================================================
/// 점 무리에서 볼록 껍질 짓기. (점이 넷보다 적거나 한 평면에 놓였으면 null)
//==============================================================================
pub(crate) fn build_convex_hull(points: &[f64], maximum_vertices: usize) -> Option<HullData3D> {
	let point_count = points.len() / 3;
	if point_count < 4 {
		return None;
	}

	// 점 무리의 크기와 허용 오차.
	let mut extent = 0.0;
	let mut extreme_list = [0; 6];
	for axis in 0..3 {
		let mut minimum_point = 0;
		let mut maximum_point = 0;
		for point in 1..point_count {
			if points[point * 3 + axis] < points[minimum_point * 3 + axis] {
				minimum_point = point;
			}
			if points[point * 3 + axis] > points[maximum_point * 3 + axis] {
				maximum_point = point;
			}
		}
		extreme_list[axis * 2] = minimum_point;
		extreme_list[axis * 2 + 1] = maximum_point;
		extent = js_max(extent, points[maximum_point * 3 + axis] - points[minimum_point * 3 + axis]);
	}
	if !(extent > 0.0) {
		return None;
	}
	let outside_tolerance = 0.000001 * extent;
	let coplanar_tolerance = 0.000004 * extent;

	// 처음 사면체: 가장 먼 두 점, 그 선에서 가장 먼 점, 그 면에서 가장 먼 점.
	let mut vertex1 = 0;
	let mut vertex2 = 0;
	let mut best_distance = -1.0;
	for first in 0..6 {
		for second in first + 1..6 {
			let offset_x = points[extreme_list[second] * 3] - points[extreme_list[first] * 3];
			let offset_y = points[extreme_list[second] * 3 + 1] - points[extreme_list[first] * 3 + 1];
			let offset_z = points[extreme_list[second] * 3 + 2] - points[extreme_list[first] * 3 + 2];
			let distance_squared = offset_x * offset_x + offset_y * offset_y + offset_z * offset_z;
			if distance_squared > best_distance {
				best_distance = distance_squared;
				vertex1 = extreme_list[first];
				vertex2 = extreme_list[second];
			}
		}
	}
	let line_length = best_distance.sqrt();
	let line_x = (points[vertex2 * 3] - points[vertex1 * 3]) / line_length;
	let line_y = (points[vertex2 * 3 + 1] - points[vertex1 * 3 + 1]) / line_length;
	let line_z = (points[vertex2 * 3 + 2] - points[vertex1 * 3 + 2]) / line_length;
	let mut vertex3 = NO_INDEX;
	let mut best_line_distance = outside_tolerance * outside_tolerance;
	for point in 0..point_count {
		let offset_x = points[point * 3] - points[vertex1 * 3];
		let offset_y = points[point * 3 + 1] - points[vertex1 * 3 + 1];
		let offset_z = points[point * 3 + 2] - points[vertex1 * 3 + 2];
		let cross_x = offset_y * line_z - offset_z * line_y;
		let cross_y = offset_z * line_x - offset_x * line_z;
		let cross_z = offset_x * line_y - offset_y * line_x;
		let distance_squared = cross_x * cross_x + cross_y * cross_y + cross_z * cross_z;
		if distance_squared > best_line_distance {
			best_line_distance = distance_squared;
			vertex3 = point;
		}
	}
	if vertex3 == NO_INDEX {
		return None;
	}
	let mut state = HullBuildState::default();
	add_triangle(&mut state, points, vertex1, vertex2, vertex3);
	let mut vertex4 = NO_INDEX;
	let mut best_plane_distance = coplanar_tolerance;
	let mut is_in_front = false;
	for point in 0..point_count {
		let distance = compute_plane_distance(&state, points, 0, point);
		if distance.abs() > best_plane_distance {
			best_plane_distance = distance.abs();
			vertex4 = point;
			is_in_front = distance > 0.0;
		}
	}
	if vertex4 == NO_INDEX {
		return None;
	}
	if is_in_front {
		// 넷째 점이 첫 면의 뒤에 놓이게 두 점을 바꾼다.
		let swapped = vertex2;
		vertex2 = vertex3;
		vertex3 = swapped;
	}
	state.triangle_vertices.clear();
	state.triangle_neighbors.clear();
	state.triangle_normals.clear();
	state.triangle_offsets.clear();
	state.triangle_areas.clear();
	state.triangle_alive.clear();
	add_triangle(&mut state, points, vertex1, vertex2, vertex3);
	add_triangle(&mut state, points, vertex2, vertex1, vertex4);
	add_triangle(&mut state, points, vertex3, vertex2, vertex4);
	add_triangle(&mut state, points, vertex1, vertex3, vertex4);
	let initial_neighbor_list = [1, 2, 3, 0, 3, 2, 0, 1, 3, 0, 2, 1];
	for index in 0..12 {
		state.triangle_neighbors[index] = initial_neighbor_list[index];
	}

	// 점마다 가장 멀리 바깥인 면을 적는다.
	let mut point_triangle = vec![NO_INDEX; point_count];
	let mut point_distance = vec![0.0; point_count];
	let mut is_used = vec![false; point_count];
	is_used[vertex1] = true;
	is_used[vertex2] = true;
	is_used[vertex3] = true;
	is_used[vertex4] = true;
	for point in 0..point_count {
		assign_point(&state, points, point, 0, 4, outside_tolerance, &is_used, &mut point_triangle, &mut point_distance);
	}

	// 가장 먼 점을 하나씩 더한다.
	let mut vertex_count = 4;
	let mut horizon_start = vec![NO_INDEX; point_count];
	let mut visible_mark: Vec<bool> = Vec::new();
	while vertex_count < maximum_vertices {
		let mut farthest_point = NO_INDEX;
		let mut farthest_distance = outside_tolerance;
		for point in 0..point_count {
			if point_triangle[point] != NO_INDEX && point_distance[point] > farthest_distance {
				farthest_distance = point_distance[point];
				farthest_point = point;
			}
		}
		if farthest_point == NO_INDEX {
			break;
		}

		// 보이는 면 모으기.
		while visible_mark.len() < state.triangle_alive.len() {
			visible_mark.push(false);
		}
		let mut visible_list = vec![point_triangle[farthest_point]];
		visible_mark[visible_list[0]] = true;
		let mut cursor = 0;
		while cursor < visible_list.len() {
			for side in 0..3 {
				let neighbor = state.triangle_neighbors[visible_list[cursor] * 3 + side];
				if !visible_mark[neighbor] && compute_plane_distance(&state, points, neighbor, farthest_point) > 0.1 * outside_tolerance {
					visible_mark[neighbor] = true;
					visible_list.push(neighbor);
				}
			}
			cursor += 1;
		}

		// 지평선 모서리. (시작점마다 하나여야 고리다)
		let mut horizon_list = Vec::new();
		let mut is_simple = true;
		for cursor in 0..visible_list.len() {
			let triangle = visible_list[cursor];
			for side in 0..3 {
				let neighbor = state.triangle_neighbors[triangle * 3 + side];
				if visible_mark[neighbor] {
					continue;
				}
				let start_vertex = state.triangle_vertices[triangle * 3 + side];
				let end_vertex = state.triangle_vertices[triangle * 3 + (side + 1) % 3];
				if horizon_start[start_vertex] != NO_INDEX {
					is_simple = false;
				}
				horizon_start[start_vertex] = horizon_list.len() / 3;
				horizon_list.push(start_vertex);
				horizon_list.push(end_vertex);
				horizon_list.push(neighbor);
			}
		}
		let horizon_count = horizon_list.len() / 3;
		for index in 0..horizon_count {
			if horizon_start[horizon_list[index * 3 + 1]] == NO_INDEX {
				is_simple = false;
			}
		}
		if !is_simple || horizon_count < 3 {
			// 수의 끝자리 탓에 고리가 깨졌으면 그 점을 버린다.
			for index in 0..horizon_count {
				horizon_start[horizon_list[index * 3]] = NO_INDEX;
			}
			for cursor in 0..visible_list.len() {
				visible_mark[visible_list[cursor]] = false;
			}
			is_used[farthest_point] = true;
			point_triangle[farthest_point] = NO_INDEX;
			continue;
		}

		// 새 면.
		let first_triangle = state.triangle_alive.len();
		for index in 0..horizon_count {
			add_triangle(&mut state, points, horizon_list[index * 3], horizon_list[index * 3 + 1], farthest_point);
		}
		for index in 0..horizon_count {
			let triangle = first_triangle + index;
			let start_vertex = horizon_list[index * 3];
			let end_vertex = horizon_list[index * 3 + 1];
			let neighbor = horizon_list[index * 3 + 2];
			let next_triangle = first_triangle + horizon_start[end_vertex];
			state.triangle_neighbors[triangle * 3] = neighbor;
			state.triangle_neighbors[triangle * 3 + 1] = next_triangle;
			state.triangle_neighbors[next_triangle * 3 + 2] = triangle;
			for side in 0..3 {
				if state.triangle_vertices[neighbor * 3 + side] == end_vertex && state.triangle_vertices[neighbor * 3 + (side + 1) % 3] == start_vertex {
					state.triangle_neighbors[neighbor * 3 + side] = triangle;
				}
			}
		}
		for index in 0..horizon_count {
			horizon_start[horizon_list[index * 3]] = NO_INDEX;
		}
		for cursor in 0..visible_list.len() {
			visible_mark[visible_list[cursor]] = false;
			state.triangle_alive[visible_list[cursor]] = false;
		}
		is_used[farthest_point] = true;
		point_triangle[farthest_point] = NO_INDEX;
		vertex_count += 1;
		for point in 0..point_count {
			if point_triangle[point] != NO_INDEX && !state.triangle_alive[point_triangle[point]] {
				assign_point(&state, points, point, first_triangle, state.triangle_alive.len(), outside_tolerance, &is_used, &mut point_triangle, &mut point_distance);
			}
		}
	}
	merge_triangles(&state, points, coplanar_tolerance)
}

//==============================================================================
/// 점을 [firstTriangle, endTriangle) 가운데 가장 멀리 바깥인 면에 맡기기. (안이면 맡기지 않는다)
//==============================================================================
fn assign_point(state: &HullBuildState, points: &[f64], point: usize, first_triangle: usize, end_triangle: usize, tolerance: f64, is_used: &[bool], point_triangle: &mut [usize], point_distance: &mut [f64]) {
	point_triangle[point] = NO_INDEX;
	point_distance[point] = 0.0;
	if is_used[point] {
		return;
	}
	let mut best_distance = tolerance;
	for triangle in first_triangle..end_triangle {
		let distance = compute_plane_distance(state, points, triangle, point);
		if distance > best_distance {
			best_distance = distance;
			point_triangle[point] = triangle;
			point_distance[point] = distance;
		}
	}
}

//==============================================================================
/// 한 평면의 삼각형을 다각형 면으로 합쳐 다면체 자료로. (넓은 면부터 씨앗으로 삼는다)
//==============================================================================
fn merge_triangles(state: &HullBuildState, points: &[f64], coplanar_tolerance: f64) -> Option<HullData3D> {
	let mut order_list = Vec::new();
	for triangle in 0..state.triangle_alive.len() {
		if state.triangle_alive[triangle] {
			order_list.push(triangle);
		}
	}
	order_list.sort_by(|&first, &second| {
		if state.triangle_areas[first] != state.triangle_areas[second] {
			return state.triangle_areas[second].total_cmp(&state.triangle_areas[first]);
		}
		first.cmp(&second)
	});
	let mut group_of = vec![NO_INDEX; state.triangle_alive.len()];
	let point_count = points.len() / 3;
	let mut next_vertex = vec![NO_INDEX; point_count];
	let mut loop_list: Vec<Vec<usize>> = Vec::new();
	let mut group_count = 0;
	for &seed in order_list.iter() {
		if group_of[seed] != NO_INDEX {
			continue;
		}
		let mut member_list = vec![seed];
		group_of[seed] = group_count;
		let mut cursor = 0;
		while cursor < member_list.len() {
			for side in 0..3 {
				let neighbor = state.triangle_neighbors[member_list[cursor] * 3 + side];
				if group_of[neighbor] != NO_INDEX {
					continue;
				}
				let alignment = state.triangle_normals[neighbor * 3] * state.triangle_normals[seed * 3] + state.triangle_normals[neighbor * 3 + 1] * state.triangle_normals[seed * 3 + 1] + state.triangle_normals[neighbor * 3 + 2] * state.triangle_normals[seed * 3 + 2];
				if alignment < 0.99 {
					continue;
				}
				let mut is_coplanar = true;
				for corner in 0..3 {
					let distance = compute_plane_distance(state, points, seed, state.triangle_vertices[neighbor * 3 + corner]);
					if distance.abs() > coplanar_tolerance {
						is_coplanar = false;
					}
				}
				if is_coplanar {
					group_of[neighbor] = group_count;
					member_list.push(neighbor);
				}
			}
			cursor += 1;
		}

		// 무리의 바깥 고리.
		let mut boundary_list = Vec::new();
		let mut is_simple = true;
		for &triangle in member_list.iter() {
			for side in 0..3 {
				if group_of[state.triangle_neighbors[triangle * 3 + side]] == group_count {
					continue;
				}
				let start_vertex = state.triangle_vertices[triangle * 3 + side];
				if next_vertex[start_vertex] != NO_INDEX {
					is_simple = false;
				}
				next_vertex[start_vertex] = state.triangle_vertices[triangle * 3 + (side + 1) % 3];
				boundary_list.push(start_vertex);
			}
		}
		let mut face_loop = Vec::new();
		if is_simple {
			let mut start_vertex = boundary_list[0];
			for &vertex in boundary_list.iter() {
				start_vertex = start_vertex.min(vertex);
			}
			let mut vertex = start_vertex;
			while face_loop.len() < boundary_list.len() && vertex != NO_INDEX {
				face_loop.push(vertex);
				vertex = next_vertex[vertex];
			}
			is_simple = vertex == start_vertex && face_loop.len() == boundary_list.len();
		}
		for &vertex in boundary_list.iter() {
			next_vertex[vertex] = NO_INDEX;
		}
		if is_simple {
			loop_list.push(face_loop);
			group_count += 1;
		}
		else {
			// 고리가 하나로 이어지지 않으면 씨앗만 한 면으로 두고 나머지는 저마다 다시 본다.
			for &triangle in member_list.iter() {
				group_of[triangle] = NO_INDEX;
			}
			group_of[seed] = group_count;
			loop_list.push(vec![state.triangle_vertices[seed * 3], state.triangle_vertices[seed * 3 + 1], state.triangle_vertices[seed * 3 + 2]]);
			group_count += 1;
		}
	}

	// 면 둘에만 걸친 꼭짓점을 뺀다.
	let mut use_count = vec![0; point_count];
	for face_loop in &loop_list {
		for &vertex in face_loop {
			use_count[vertex] += 1;
		}
	}
	let mut new_index = vec![NO_INDEX; point_count];
	let mut vertex_list = Vec::new();
	let mut vertex_count = 0;
	for point in 0..point_count {
		if use_count[point] >= 3 {
			new_index[point] = vertex_count;
			vertex_count += 1;
			vertex_list.push(points[point * 3]);
			vertex_list.push(points[point * 3 + 1]);
			vertex_list.push(points[point * 3 + 2]);
		}
	}
	let mut face_start_list = vec![0];
	let mut face_vertex_list = Vec::new();
	for face_loop in &loop_list {
		let loop_start = face_vertex_list.len();
		for &vertex in face_loop {
			if new_index[vertex] != NO_INDEX {
				face_vertex_list.push(new_index[vertex]);
			}
		}
		if face_vertex_list.len() - loop_start < 3 {
			face_vertex_list.truncate(loop_start);
			continue;
		}
		face_start_list.push(face_vertex_list.len());
	}
	if vertex_count < 4 || face_start_list.len() < 5 {
		return None;
	}
	Some(create_hull_data(&vertex_list, &face_start_list, &face_vertex_list))
}

//==============================================================================
/// 다면체의 부피, 무게 중심, 관성. ([부피, 중심 xyz, 중심에 대한 xx yy zz xy xz yz], 밀도 1)
//==============================================================================
pub(crate) fn compute_hull_mass(hull: &HullData3D) -> [f64; 10] {
	let vertices = &hull.vertices;
	let origin_x = vertices[0];
	let origin_y = vertices[1];
	let origin_z = vertices[2];
	let mut volume = 0.0;
	let mut center_x = 0.0;
	let mut center_y = 0.0;
	let mut center_z = 0.0;
	let mut square_x = 0.0;
	let mut square_y = 0.0;
	let mut square_z = 0.0;
	let mut product_xy = 0.0;
	let mut product_xz = 0.0;
	let mut product_yz = 0.0;
	for face_index in 0..hull.face_count {
		let start = hull.face_starts[face_index];
		let end = hull.face_starts[face_index + 1];
		let first = hull.face_vertices[start] * 3;
		let a_x = vertices[first] - origin_x;
		let a_y = vertices[first + 1] - origin_y;
		let a_z = vertices[first + 2] - origin_z;
		for index in start + 1..(end - 1) {
			let second = hull.face_vertices[index] * 3;
			let third = hull.face_vertices[index + 1] * 3;
			let b_x = vertices[second] - origin_x;
			let b_y = vertices[second + 1] - origin_y;
			let b_z = vertices[second + 2] - origin_z;
			let c_x = vertices[third] - origin_x;
			let c_y = vertices[third + 1] - origin_y;
			let c_z = vertices[third + 2] - origin_z;
			let determinant = a_x * (b_y * c_z - b_z * c_y) + a_y * (b_z * c_x - b_x * c_z) + a_z * (b_x * c_y - b_y * c_x);
			volume += determinant;
			center_x += determinant * (a_x + b_x + c_x);
			center_y += determinant * (a_y + b_y + c_y);
			center_z += determinant * (a_z + b_z + c_z);
			square_x += determinant * (a_x * a_x + b_x * b_x + c_x * c_x + a_x * b_x + b_x * c_x + c_x * a_x);
			square_y += determinant * (a_y * a_y + b_y * b_y + c_y * c_y + a_y * b_y + b_y * c_y + c_y * a_y);
			square_z += determinant * (a_z * a_z + b_z * b_z + c_z * c_z + a_z * b_z + b_z * c_z + c_z * a_z);
			product_xy += determinant * (2.0 * (a_x * a_y + b_x * b_y + c_x * c_y) + a_x * b_y + a_y * b_x + b_x * c_y + b_y * c_x + c_x * a_y + c_y * a_x);
			product_xz += determinant * (2.0 * (a_x * a_z + b_x * b_z + c_x * c_z) + a_x * b_z + a_z * b_x + b_x * c_z + b_z * c_x + c_x * a_z + c_z * a_x);
			product_yz += determinant * (2.0 * (a_y * a_z + b_y * b_z + c_y * c_z) + a_y * b_z + a_z * b_y + b_y * c_z + b_z * c_y + c_y * a_z + c_z * a_y);
		}
	}
	volume = volume / 6.0;
	if !(volume > 0.0) {
		return [0.0, origin_x, origin_y, origin_z, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
	}
	center_x = center_x / (24.0 * volume);
	center_y = center_y / (24.0 * volume);
	center_z = center_z / (24.0 * volume);
	// 원점 기준 적분을 무게 중심 기준으로. (평행축)
	let integral_xx = square_x / 60.0 - volume * center_x * center_x;
	let integral_yy = square_y / 60.0 - volume * center_y * center_y;
	let integral_zz = square_z / 60.0 - volume * center_z * center_z;
	let integral_xy = product_xy / 120.0 - volume * center_x * center_y;
	let integral_xz = product_xz / 120.0 - volume * center_x * center_z;
	let integral_yz = product_yz / 120.0 - volume * center_y * center_z;
	[volume, center_x + origin_x, center_y + origin_y, center_z + origin_z, integral_yy + integral_zz, integral_xx + integral_zz, integral_xx + integral_yy, -integral_xy, -integral_xz, -integral_yz]
}
