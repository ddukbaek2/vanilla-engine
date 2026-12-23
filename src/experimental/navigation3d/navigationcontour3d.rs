//==============================================================================
//! 구역의 경계를 사슬로 뽑고 줄이기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationcontour3d.js 와 같은 셈, 같은 차례다.
//! - 구역의 둘레를 칸 모서리를 따라 돌며 고리로 뽑고, 건너편이 바뀌는 곳과 세 구역이 만나는 곳에서 끊어 사슬로 나눈다.
//!   두 구역 사이의 사슬은 하나만 두고 나눠 가지므로, 한 번 줄이면 두 쪽의 선이 늘 같다.
//! - 줄인 고리가 서로 닿거나 뒤집히면 그 선만 원래 점을 되살린다. (다 되살리면 원래 고리라 늘 끝난다)
//! - 칸 (x, z) 의 모서리 번호: 3 (x, z), 2 (x + 1, z), 1 (x + 1, z + 1), 0 (x, z + 1). 변 d 는 방향 d 쪽의 변이고 모서리 d 에서 시작한다. (xz 평면에서 반시계)
//==============================================================================
use super::navigationtilebuilder3d::NavigationTileWork3D;
use std::collections::HashMap;

//==============================================================================
/// 고리 하나. (사슬들의 이음)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct NavigationRing3D {
	/// 사슬 번호와 거꾸로 지나는지.
	chain_list: Vec<(usize, bool)>,
	is_hole: bool,
}

//==============================================================================
/// 타일 하나의 경계.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct NavigationContourSet3D {
	/// 사슬의 건너편. (0 벽, 양수 구역 번호, 음수 타일 밖으로 이어진 -(방향 + 1))
	chain_label: Vec<i32>,
	/// 점 목록의 시작. (사슬 수 + 1)
	chain_start: Vec<usize>,
	point_x: Vec<i64>,
	point_z: Vec<i64>,
	point_open: Vec<usize>,
	point_corner: Vec<usize>,
	is_kept: Vec<bool>,
	region_rings: Vec<Vec<NavigationRing3D>>,
	/// 사슬마다 첫 선분 번호. (사슬 수 + 1)
	segment_start: Vec<usize>,
	pub(crate) segment_label: Vec<i32>,
	pub(crate) vertex_x: Vec<f64>,
	pub(crate) vertex_z: Vec<f64>,
	pub(crate) vertex_height: Vec<f64>,
	/// 남은 점의 꼭짓점 번호.
	point_vertex: Vec<usize>,
}

impl NavigationContourSet3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> NavigationContourSet3D {
		NavigationContourSet3D {
			chain_start: vec![0],
			segment_start: vec![0],
			..Default::default()
		}
	}
}

//==============================================================================
/// 한 모서리를 둘러싼 이어진 자리들.
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NavigationFan3D {
	count: usize,
	open_indices: [usize; 8],
	corners: [usize; 8],
}

impl NavigationFan3D {
	//==============================================================================
	/// 자리 더하기.
	//==============================================================================
	fn push(&mut self, open: usize, corner: usize) {
		self.open_indices[self.count] = open;
		self.corners[self.count] = corner;
		self.count += 1;
	}
}

//==============================================================================
/// 모서리를 둘러싼 자리 모으기. (이어진 쪽으로만, 양쪽으로 돈다)
//==============================================================================
pub(crate) fn collect_fan(work: &NavigationTileWork3D, start: usize, corner: usize) -> NavigationFan3D {
	let mut fan = NavigationFan3D::default();
	fan.push(start, corner);
	let mut current = start;
	let mut current_corner = corner;
	for _ in 0..3 {
		let next = work.open_link[current * 4 + current_corner];
		if next < 0 {
			break;
		}
		current = next as usize;
		current_corner = (current_corner + 1) & 3;
		fan.push(current, current_corner);
	}
	current = start;
	current_corner = corner;
	let forward_count = fan.count;
	for _ in 0..3 {
		let next = work.open_link[current * 4 + ((current_corner + 1) & 3)];
		if next < 0 {
			break;
		}
		current = next as usize;
		current_corner = (current_corner + 3) & 3;
		if fan.open_indices[..forward_count].contains(&current) {
			break;
		}
		fan.push(current, current_corner);
	}
	fan
}

//==============================================================================
/// 모서리의 높이. (둘러싼 칸들의 가장 높은 면 가운데 가장 낮은 것)
/// - 칸의 가장 높은 면은 모서리의 실제 높이보다 낮을 수 없고, 평평한 비탈에서는 내리막 쪽 칸의 값이 바로 모서리의 높이다.
//==============================================================================
pub(crate) fn get_fan_height(work: &NavigationTileWork3D, fan: &NavigationFan3D) -> f64 {
	let mut height = work.open_high[fan.open_indices[0]];
	for index in 1..fan.count {
		let value = work.open_high[fan.open_indices[index]];
		if value < height {
			height = value;
		}
	}
	height
}

//==============================================================================
/// 사슬이 끊겨야 하는 모서리인지. (구역의 경계가 셋 이상 모이거나 두 층이 갈라지는 곳)
//==============================================================================
fn is_junction(work: &NavigationTileWork3D, start: usize, corner: usize) -> bool {
	let mut quadrant = [start as i32, -1, -1, -1];
	let mut current = start as i32;
	for step in 1..4 {
		current = work.open_link[current as usize * 4 + ((corner + step - 1) & 3)];
		if current < 0 {
			break;
		}
		quadrant[step] = current;
	}
	current = start as i32;
	for step in (1..4).rev() {
		current = work.open_link[current as usize * 4 + ((corner + step + 2) & 3)];
		if current < 0 {
			break;
		}
		if quadrant[step] >= 0 && quadrant[step] != current {
			return true;
		}
		quadrant[step] = current;
	}
	let mut spoke_count = 0;
	for step in 0..4 {
		let first = quadrant[step];
		let second = quadrant[(step + 1) & 3];
		let first_region = if first < 0 { 0 } else { work.open_region[first as usize] };
		let second_region = if second < 0 { 0 } else { work.open_region[second as usize] };
		if first_region != second_region || (first_region > 0 && work.open_link[first as usize * 4 + ((corner + step) & 3)] != second) {
			spoke_count += 1;
		}
	}
	spoke_count != 2
}

//==============================================================================
/// 변 건너편의 이름. (0 벽, 양수 구역, 음수 타일 밖)
//==============================================================================
fn get_edge_label(work: &NavigationTileWork3D, index: usize, direction: usize) -> i32 {
	let neighbor = work.open_link[index * 4 + direction];
	if neighbor < 0 || work.open_area[neighbor as usize] == 0 {
		return 0;
	}
	let region = work.open_region[neighbor as usize];
	if region > 0 {
		region
	}
	else {
		-(direction as i32 + 1)
	}
}

//==============================================================================
/// 자리의 모서리. (타일 안의 칸 좌표 x, z)
//==============================================================================
fn get_corner(work: &NavigationTileWork3D, index: usize, corner: usize) -> (i64, i64) {
	let column = (work.open_column[index] % work.width) as i64 - work.border as i64;
	let row = (work.open_column[index] / work.width) as i64 - work.border as i64;
	(column + i64::from(corner == 1 || corner == 2), row + i64::from(corner == 0 || corner == 1))
}

//==============================================================================
/// 경계 뽑고 줄이기.
//==============================================================================
pub(crate) fn build_contours(work: &NavigationTileWork3D, contours: &mut NavigationContourSet3D) {
	let mut chain_of_edge = vec![-1i32; work.open_count * 4];
	let mut is_visited = vec![false; work.open_count * 4];
	contours.region_rings = vec![Vec::new(); work.region_count + 1];
	for start in 0..work.open_count {
		let region = work.open_region[start];
		if region == 0 {
			continue;
		}
		for start_direction in 0..4 {
			let across = work.open_link[start * 4 + start_direction];
			if is_visited[start * 4 + start_direction] || (across >= 0 && work.open_region[across as usize] == region) {
				continue;
			}
			// 구역을 왼쪽에 두고 한 바퀴 돈다.
			let mut edge_list = Vec::new();
			let mut index = start;
			let mut direction = start_direction;
			let mut area = 0;
			loop {
				is_visited[index * 4 + direction] = true;
				edge_list.push(index * 4 + direction);
				let (x, z) = get_corner(work, index, direction);
				let (end_x, end_z) = get_corner(work, index, (direction + 3) & 3);
				area += x * end_z - z * end_x;
				direction = (direction + 3) & 3;
				loop {
					let neighbor = work.open_link[index * 4 + direction];
					if neighbor < 0 || work.open_region[neighbor as usize] != region {
						break;
					}
					index = neighbor as usize;
					direction = (direction + 1) & 3;
				}
				if index == start && direction == start_direction {
					break;
				}
			}
			let mut ring = create_ring(work, contours, &edge_list, &mut chain_of_edge);
			// 이어지지 않은 턱이 구역 안에 선으로 놓이면 넓이가 0 인 구멍이다.
			ring.is_hole = area <= 0;
			contours.region_rings[region as usize].push(ring);
		}
	}
	for chain in 0..contours.chain_label.len() {
		simplify_chain(work, contours, chain);
	}
	let region_rings = std::mem::take(&mut contours.region_rings);
	loop {
		let mut is_changed = false;
		for ring_list in &region_rings[1..] {
			if repair_region(contours, ring_list) {
				is_changed = true;
			}
		}
		if !is_changed {
			break;
		}
	}
	contours.region_rings = region_rings;
	create_vertices(work, contours);
}

//==============================================================================
/// 변의 고리를 사슬로 나누기. (건너편 구역이 먼저 만든 사슬은 거꾸로 쓴다, 변은 자리 x 4 + 방향)
//==============================================================================
fn create_ring(work: &NavigationTileWork3D, contours: &mut NavigationContourSet3D, edge_list: &[usize], chain_of_edge: &mut [i32]) -> NavigationRing3D {
	let mut ring = NavigationRing3D::default();
	let edge_count = edge_list.len();
	let label_list: Vec<i32> = edge_list.iter().map(|&edge| get_edge_label(work, edge >> 2, edge & 3)).collect();
	let mut break_list = Vec::new();
	for edge in 0..edge_count {
		let label = label_list[edge];
		if label_list[(edge + edge_count - 1) % edge_count] != label || (label > 0 && is_junction(work, edge_list[edge] >> 2, edge_list[edge] & 3)) {
			break_list.push(edge);
		}
	}
	if break_list.is_empty() {
		// 끊길 곳이 없는 고리는 가장 앞선 모서리에서 시작한다.
		let mut first = 0;
		let mut first_corner = get_corner(work, edge_list[0] >> 2, edge_list[0] & 3);
		for (edge, &code) in edge_list.iter().enumerate().skip(1) {
			let corner = get_corner(work, code >> 2, code & 3);
			if corner < first_corner {
				first = edge;
				first_corner = corner;
			}
		}
		break_list.push(first);
	}
	for run in 0..break_list.len() {
		let start = break_list[run];
		let end = if run + 1 < break_list.len() { break_list[run + 1] } else { break_list[0] + edge_count };
		let known = chain_of_edge[edge_list[start]];
		if known >= 0 {
			ring.chain_list.push((known as usize, true));
			continue;
		}
		let chain = contours.chain_label.len();
		let label = label_list[start];
		contours.chain_label.push(label);
		for edge in start..end {
			let code = edge_list[edge % edge_count];
			let index = code >> 2;
			let direction = code & 3;
			chain_of_edge[code] = chain as i32;
			if label > 0 {
				chain_of_edge[work.open_link[code] as usize * 4 + ((direction + 2) & 3)] = chain as i32;
			}
			add_chain_point(work, contours, index, direction);
			if edge + 1 == end {
				add_chain_point(work, contours, index, (direction + 3) & 3);
			}
		}
		contours.chain_start.push(contours.point_x.len());
		ring.chain_list.push((chain, false));
	}
	ring
}

//==============================================================================
/// 사슬의 점 하나 더하기.
//==============================================================================
fn add_chain_point(work: &NavigationTileWork3D, contours: &mut NavigationContourSet3D, index: usize, corner: usize) {
	let (x, z) = get_corner(work, index, corner);
	contours.point_x.push(x);
	contours.point_z.push(z);
	contours.point_open.push(index);
	contours.point_corner.push(corner);
	contours.is_kept.push(false);
}

//==============================================================================
/// 사슬의 점과, 사슬의 두 점을 이은 선분의 거리 제곱.
//==============================================================================
fn compute_segment_distance_squared(contours: &NavigationContourSet3D, point: usize, from: usize, to: usize) -> f64 {
	let direction_x = contours.point_x[to] - contours.point_x[from];
	let direction_z = contours.point_z[to] - contours.point_z[from];
	let offset_x = contours.point_x[point] - contours.point_x[from];
	let offset_z = contours.point_z[point] - contours.point_z[from];
	let length_squared = direction_x * direction_x + direction_z * direction_z;
	let along = offset_x * direction_x + offset_z * direction_z;
	if along <= 0 || length_squared == 0 {
		return (offset_x * offset_x + offset_z * offset_z) as f64;
	}
	if along >= length_squared {
		let end_x = contours.point_x[point] - contours.point_x[to];
		let end_z = contours.point_z[point] - contours.point_z[to];
		return (end_x * end_x + end_z * end_z) as f64;
	}
	let cross = (direction_x * offset_z - direction_z * offset_x) as f64;
	cross * cross / length_squared as f64
}

//==============================================================================
/// 사슬 한 토막에서 선분과 가장 먼 점과 그 거리 제곱 찾기.
//==============================================================================
fn find_farthest_point(contours: &NavigationContourSet3D, from: usize, to: usize) -> Option<(usize, f64)> {
	let mut farthest: Option<(usize, f64)> = None;
	for point in from + 1..to {
		let distance = compute_segment_distance_squared(contours, point, from, to);
		if farthest.is_none_or(|(_, known)| distance > known) {
			farthest = Some((point, distance));
		}
	}
	farthest
}

//==============================================================================
/// 사슬 줄이기. (더글러스 포이커, 타일 밖으로 이어진 곧은 사슬은 높이로 줄인다)
//==============================================================================
fn simplify_chain(work: &NavigationTileWork3D, contours: &mut NavigationContourSet3D, chain: usize) {
	let start = contours.chain_start[chain];
	let end = contours.chain_start[chain + 1] - 1;
	contours.is_kept[start] = true;
	contours.is_kept[end] = true;
	let mut stack = Vec::new();
	if contours.point_x[start] == contours.point_x[end] && contours.point_z[start] == contours.point_z[end] {
		if let Some((farthest, _)) = find_farthest_point(contours, start, end) {
			contours.is_kept[farthest] = true;
			stack.push((farthest, end));
			stack.push((start, farthest));
		}
	}
	else {
		stack.push((start, end));
	}
	if contours.chain_label[chain] < 0 {
		let limit = work.settings.agent_height * 0.125;
		let height_list: Vec<f64> = (start..=end).map(|point| get_fan_height(work, &collect_fan(work, contours.point_open[point], contours.point_corner[point]))).collect();
		while let Some((from, to)) = stack.pop() {
			let mut farthest = None;
			let mut farthest_error = limit;
			for point in from + 1..to {
				let amount = (point - from) as f64 / (to - from) as f64;
				let expected = height_list[from - start] + (height_list[to - start] - height_list[from - start]) * amount;
				let error = (height_list[point - start] - expected).abs();
				if error > farthest_error {
					farthest = Some(point);
					farthest_error = error;
				}
			}
			if let Some(farthest) = farthest {
				contours.is_kept[farthest] = true;
				stack.push((farthest, to));
				stack.push((from, farthest));
			}
		}
		return;
	}
	let limit = work.settings.edge_maximum_error * work.settings.edge_maximum_error;
	while let Some((from, to)) = stack.pop() {
		if let Some((farthest, distance)) = find_farthest_point(contours, from, to) {
			if distance > limit {
				contours.is_kept[farthest] = true;
				stack.push((farthest, to));
				stack.push((from, farthest));
			}
		}
	}
}

//==============================================================================
/// 세 점이 도는 쪽. (양수면 xz 평면에서 반시계, 정수라 정확하다)
//==============================================================================
pub(crate) fn compute_turn(first: (f64, f64), second: (f64, f64), third: (f64, f64)) -> f64 {
	(second.0 - first.0) * (third.1 - first.1) - (second.1 - first.1) * (third.0 - first.0)
}

//==============================================================================
/// 두 선분이 함께 쓰는 끝점 말고 다른 데서 닿는지.
//==============================================================================
pub(crate) fn are_segments_conflicting(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
	if a.0.max(b.0) < c.0.min(d.0) || c.0.max(d.0) < a.0.min(b.0) || a.1.max(b.1) < c.1.min(d.1) || c.1.max(d.1) < a.1.min(b.1) {
		return false;
	}
	let is_start_shared = a == c || a == d;
	let is_end_shared = b == c || b == d;
	if is_start_shared && is_end_shared {
		return true;
	}
	if is_start_shared || is_end_shared {
		// 함께 쓰는 점에서 같은 쪽으로 겹쳐 뻗는지.
		let shared = if is_start_shared { a } else { b };
		let first_end = if is_start_shared { b } else { a };
		let second_end = if c == shared { d } else { c };
		let first = (first_end.0 - shared.0, first_end.1 - shared.1);
		let second = (second_end.0 - shared.0, second_end.1 - shared.1);
		return first.0 * second.1 - first.1 * second.0 == 0.0 && first.0 * second.0 + first.1 * second.1 > 0.0;
	}
	let turn1 = compute_turn(a, b, c);
	let turn2 = compute_turn(a, b, d);
	if (turn1 > 0.0 && turn2 > 0.0) || (turn1 < 0.0 && turn2 < 0.0) {
		return false;
	}
	let turn3 = compute_turn(c, d, a);
	let turn4 = compute_turn(c, d, b);
	!((turn3 > 0.0 && turn4 > 0.0) || (turn3 < 0.0 && turn4 < 0.0))
}

//==============================================================================
/// 고리의 점 하나.
//==============================================================================
struct RingNode {
	point: usize,
	/// 다음 점으로 가는 선.
	segment: usize,
	next: usize,
	previous: usize,
}

impl RingNode {
	//==============================================================================
	/// 생성. (앞뒤 점은 고리를 다 모은 뒤 잇는다)
	//==============================================================================
	fn new(point: usize, segment: usize) -> RingNode {
		RingNode {
			point,
			segment,
			next: 0,
			previous: 0,
		}
	}
}

//==============================================================================
/// 구역의 줄인 고리가 바른지 보고 틀린 선의 점 되살리기. (되살렸으면 true)
//==============================================================================
fn repair_region(contours: &mut NavigationContourSet3D, ring_list: &[NavigationRing3D]) -> bool {
	let mut segment_list: Vec<(usize, usize)> = Vec::new();
	let mut ring_start = vec![0];
	let mut ring_area = Vec::new();
	// 고리의 점. (지나는 차례, 점마다 다음 점으로 가는 선과 앞뒤 점)
	let mut node_list: Vec<RingNode> = Vec::new();
	for ring in ring_list {
		let first_node = node_list.len();
		let mut area = 0;
		for &(chain, is_reversed) in &ring.chain_list {
			let end = contours.chain_start[chain + 1] - 1;
			let first_segment = segment_list.len();
			let mut from = contours.chain_start[chain];
			let mut chain_area = 0;
			while from < end {
				let mut to = from + 1;
				while !contours.is_kept[to] {
					to += 1;
				}
				segment_list.push((from, to));
				chain_area += contours.point_x[from] * contours.point_z[to] - contours.point_z[from] * contours.point_x[to];
				from = to;
			}
			if !is_reversed {
				area += chain_area;
				node_list.extend((first_segment..segment_list.len()).map(|segment| RingNode::new(segment_list[segment].0, segment)));
			}
			else {
				area -= chain_area;
				node_list.extend((first_segment..segment_list.len()).rev().map(|segment| RingNode::new(segment_list[segment].1, segment)));
			}
		}
		let end_node = node_list.len();
		for node in first_node..end_node {
			node_list[node].next = if node + 1 < end_node { node + 1 } else { first_node };
			node_list[node].previous = if node > first_node { node - 1 } else { end_node - 1 };
		}
		ring_start.push(segment_list.len());
		ring_area.push(area);
	}
	let place = |contours: &NavigationContourSet3D, point: usize| (contours.point_x[point] as f64, contours.point_z[point] as f64);
	let segment_count = segment_list.len();
	let mut is_refined = vec![false; segment_count];
	let mut is_changed = false;

	// 서로 닿는 선.
	for first in 0..segment_count {
		let (a, b) = segment_list[first];
		for second in first + 1..segment_count {
			if is_refined[first] {
				break;
			}
			if is_refined[second] {
				continue;
			}
			let (c, d) = segment_list[second];
			if !are_segments_conflicting(place(contours, a), place(contours, b), place(contours, c), place(contours, d)) {
				continue;
			}
			if let Some((middle, _)) = find_farthest_point(contours, a, b) {
				contours.is_kept[middle] = true;
				is_refined[first] = true;
				is_changed = true;
			}
			if let Some((middle, _)) = find_farthest_point(contours, c, d) {
				contours.is_kept[middle] = true;
				is_refined[second] = true;
				is_changed = true;
			}
		}
	}
	if is_changed {
		return true;
	}

	// 같은 자리를 두 번 지나며 그 점에서 엇갈리는 선. (넓이 없는 틈의 두 쪽을 따로 줄이면 생긴다)
	let mut nodes_of_place: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
	for node in 0..node_list.len() {
		let point = node_list[node].point;
		let other_list = nodes_of_place.entry((contours.point_x[point], contours.point_z[point])).or_default();
		for &other in other_list.iter() {
			let is_crossed = [(node, other), (other, node)].iter().any(|&(first, second)| {
				let before = node_list[node_list[first].previous].point;
				let after = node_list[node_list[first].next].point;
				[node_list[second].previous, node_list[second].next].iter().any(|&neighbor| !is_inside_closed_cone(contours, before, node_list[first].point, after, node_list[neighbor].point))
			});
			if !is_crossed {
				continue;
			}
			for segment in [node_list[node_list[node].previous].segment, node_list[node].segment, node_list[node_list[other].previous].segment, node_list[other].segment] {
				let (from, to) = segment_list[segment];
				if let Some((middle, _)) = find_farthest_point(contours, from, to) {
					contours.is_kept[middle] = true;
					is_changed = true;
				}
			}
		}
		other_list.push(node);
	}
	if is_changed {
		return true;
	}

	// 뒤집힌 고리와 바깥 고리 밖으로 나간 구멍.
	let outer = ring_list.iter().rposition(|ring| !ring.is_hole).unwrap_or(0);
	for ring in 0..ring_list.len() {
		let is_hole = ring_list[ring].is_hole;
		let is_flipped = if is_hole { ring_area[ring] > 0 } else { ring_area[ring] <= 0 };
		let broken_ring = if is_flipped {
			ring
		}
		else if is_hole && !is_point_in_segments(contours, &segment_list[ring_start[outer]..ring_start[outer + 1]], segment_list[ring_start[ring]].0) {
			outer
		}
		else {
			continue;
		};
		let mut farthest: Option<(usize, f64)> = None;
		for &(from, to) in &segment_list[ring_start[broken_ring]..ring_start[broken_ring + 1]] {
			if let Some((point, distance)) = find_farthest_point(contours, from, to) {
				if farthest.is_none_or(|(_, known)| distance > known) {
					farthest = Some((point, distance));
				}
			}
		}
		if let Some((point, _)) = farthest {
			contours.is_kept[point] = true;
			is_changed = true;
		}
	}
	is_changed
}

//==============================================================================
/// 고리의 한 점에서 다른 점이 안쪽(왼쪽)으로 놓였는지. (두 변 위도 안으로 친다)
//==============================================================================
fn is_inside_closed_cone(contours: &NavigationContourSet3D, before: usize, place: usize, after: usize, point: usize) -> bool {
	let turn = |first: usize, second: usize, third: usize| {
		(contours.point_x[second] - contours.point_x[first]) * (contours.point_z[third] - contours.point_z[first]) - (contours.point_z[second] - contours.point_z[first]) * (contours.point_x[third] - contours.point_x[first])
	};
	let turn_after = turn(place, after, point);
	let turn_before = turn(before, place, point);
	if turn(before, place, after) > 0 {
		return turn_after >= 0 && turn_before >= 0;
	}
	turn_after >= 0 || turn_before >= 0
}

//==============================================================================
/// 점이 선분들로 둘러싸인 안에 있는지. (선 위도 안으로 친다)
//==============================================================================
fn is_point_in_segments(contours: &NavigationContourSet3D, segment_list: &[(usize, usize)], point: usize) -> bool {
	let x = contours.point_x[point];
	let z = contours.point_z[point];
	let mut is_inside = false;
	for &(from, to) in segment_list {
		let (from_x, from_z) = (contours.point_x[from], contours.point_z[from]);
		let (to_x, to_z) = (contours.point_x[to], contours.point_z[to]);
		let turn = (to_x - from_x) * (z - from_z) - (to_z - from_z) * (x - from_x);
		if turn == 0 && from_x.min(to_x) <= x && x <= from_x.max(to_x) && from_z.min(to_z) <= z && z <= from_z.max(to_z) {
			return true;
		}
		if (from_z > z) != (to_z > z) {
			// 오른쪽으로 뻗은 반직선과 만나는지. (위로 가는 선은 왼쪽에, 아래로 가는 선은 오른쪽에 점이 있어야 한다)
			let is_crossed = if to_z > from_z { turn > 0 } else { turn < 0 };
			if is_crossed {
				is_inside = !is_inside;
			}
		}
	}
	is_inside
}

//==============================================================================
/// 남은 점에 꼭짓점을, 남은 선에 번호를 매기기.
//==============================================================================
fn create_vertices(work: &NavigationTileWork3D, contours: &mut NavigationContourSet3D) {
	let mut vertex_of_corner = vec![-1i32; work.open_count * 4];
	for point in 0..contours.point_x.len() {
		if !contours.is_kept[point] {
			contours.point_vertex.push(usize::MAX);
			continue;
		}
		let fan = collect_fan(work, contours.point_open[point], contours.point_corner[point]);
		let mut key = fan.open_indices[0] * 4 + fan.corners[0];
		for index in 1..fan.count {
			key = key.min(fan.open_indices[index] * 4 + fan.corners[index]);
		}
		if vertex_of_corner[key] < 0 {
			vertex_of_corner[key] = contours.vertex_x.len() as i32;
			contours.vertex_x.push(contours.point_x[point] as f64);
			contours.vertex_z.push(contours.point_z[point] as f64);
			contours.vertex_height.push(get_fan_height(work, &fan));
		}
		contours.point_vertex.push(vertex_of_corner[key] as usize);
	}
	for chain in 0..contours.chain_label.len() {
		for point in contours.chain_start[chain] + 1..contours.chain_start[chain + 1] {
			if contours.is_kept[point] {
				contours.segment_label.push(contours.chain_label[chain]);
			}
		}
		contours.segment_start.push(contours.segment_label.len());
	}
}

//==============================================================================
/// 구역 하나의 줄인 고리들. (바깥 고리가 먼저, 점마다 꼭짓점 번호와 다음 점으로 가는 선: 선분 번호 x 2 + 거꾸로 지나는지)
//==============================================================================
pub(crate) fn collect_region_rings(contours: &NavigationContourSet3D, region: usize) -> Vec<Vec<(usize, usize)>> {
	let ring_list = &contours.region_rings[region];
	let mut result = Vec::with_capacity(ring_list.len());
	for is_hole_pass in [false, true] {
		for ring in ring_list {
			if ring.is_hole != is_hole_pass {
				continue;
			}
			let mut point_list = Vec::new();
			for &(chain, is_reversed) in &ring.chain_list {
				let start = contours.chain_start[chain];
				let end = contours.chain_start[chain + 1] - 1;
				if !is_reversed {
					let mut segment = contours.segment_start[chain];
					for point in start..end {
						if contours.is_kept[point] {
							point_list.push((contours.point_vertex[point], segment * 2));
							segment += 1;
						}
					}
				}
				else {
					let mut segment = contours.segment_start[chain + 1];
					for point in (start + 1..=end).rev() {
						if contours.is_kept[point] {
							segment -= 1;
							point_list.push((contours.point_vertex[point], segment * 2 + 1));
						}
					}
				}
			}
			result.push(point_list);
		}
	}
	result
}
