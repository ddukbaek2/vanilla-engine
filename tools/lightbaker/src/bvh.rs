//==============================================================================
//! 경계 상자 나무(BVH)와 광선.
//! - 짓기: 축마다 칸 열여섯으로 나눠 보고 표면적 셈(SAH)이 가장 싼 자리에서 가른다. (왈드 2007 "On fast Construction of SAH-based Bounding Volume Hierarchies" 의 칸 나누기)
//! - 세모 맞히기: 이웃한 세모의 모서리로 광선이 새지 않는 셈이다. (우프, 벤틴, 왈드 2013 "Watertight Ray/Triangle Intersection", JCGT 2-1)
//==============================================================================
use crate::vector::Vector;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 가를 자리를 고르는 칸 수.
const BIN_COUNT: usize = 16;
/// 잎 하나의 세모 수. (이 수까지는 가르는 편이 비싸면 잎으로 둔다)
const LEAF_TRIANGLE_COUNT: usize = 4;
/// 내려가는 길의 깊이 상한. (나무는 반씩 갈라져 이보다 훨씬 얕다)
const STACK_SIZE: usize = 96;

//==============================================================================
/// 광선.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Ray {
	pub origin: Vector,
	/// 길이 1.
	pub direction: Vector,
	/// 이 거리까지만 본다.
	pub maximum_distance: f32,
}

//==============================================================================
/// 맞은 자리.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Hit {
	pub distance: f32,
	pub triangle_index: u32,
	/// 둘째와 셋째 꼭짓점의 몫. (첫째는 1 - 둘의 합)
	pub weights: [f32; 2],
}

/// 상자 하나. (count 가 0 보다 크면 잎, 아니면 first 가 왼쪽 자식이고 그 다음이 오른쪽)
#[derive(Clone, Copy, Debug)]
struct Node {
	minimum: Vector,
	maximum: Vector,
	first: u32,
	count: u32,
}

/// 광선의 축 바꿈. (가장 긴 축을 z 로)
struct Shear {
	axis_x: usize,
	axis_y: usize,
	axis_z: usize,
	scale_x: f32,
	scale_y: f32,
	scale_z: f32,
}

//==============================================================================
/// 경계 상자 나무.
//==============================================================================
pub struct BoundingVolumeTree {
	node_list: Vec<Node>,
	/// 잎 차례로 늘어놓은 세모의 꼭짓점 셋.
	triangle_list: Vec<[Vector; 3]>,
	/// 그 세모의 원래 번호.
	triangle_index_list: Vec<u32>,
}

//==============================================================================
/// 상자의 겉넓이 절반.
//==============================================================================
fn read_half_area(minimum: Vector, maximum: Vector) -> f32 {
	let extent = maximum - minimum;
	if extent.x < 0.0 {
		return 0.0;
	}
	extent.x * extent.y + extent.y * extent.z + extent.z * extent.x
}

impl BoundingVolumeTree {
	//==============================================================================
	/// 짓기. (세모마다 꼭짓점 셋)
	//==============================================================================
	pub fn new(source_triangles: &[[Vector; 3]]) -> BoundingVolumeTree {
		let mut index_list: Vec<u32> = (0..source_triangles.len() as u32).collect();
		let bounds_list: Vec<(Vector, Vector)> = source_triangles.iter().map(|triangle| (triangle[0].minimum(triangle[1]).minimum(triangle[2]), triangle[0].maximum(triangle[1]).maximum(triangle[2]))).collect();
		let mut node_list = vec![Node { minimum: Vector::ZERO, maximum: Vector::ZERO, first: 0, count: 0 }];
		let mut pending_list = vec![(0usize, 0usize, source_triangles.len())];
		while let Some((node_index, start, end)) = pending_list.pop() {
			let (minimum, maximum) = BoundingVolumeTree::read_bounds(&bounds_list, &index_list[start..end]);
			node_list[node_index] = Node { minimum, maximum, first: start as u32, count: (end - start) as u32 };
			let Some(middle) = BoundingVolumeTree::split(&bounds_list, &mut index_list[start..end], minimum, maximum) else {
				continue;
			};
			let child_index = node_list.len();
			node_list[node_index].first = child_index as u32;
			node_list[node_index].count = 0;
			node_list.push(node_list[node_index]);
			node_list.push(node_list[node_index]);
			pending_list.push((child_index, start, start + middle));
			pending_list.push((child_index + 1, start + middle, end));
		}
		let triangle_list = index_list.iter().map(|index| source_triangles[*index as usize]).collect();
		BoundingVolumeTree { node_list, triangle_list, triangle_index_list: index_list }
	}

	//==============================================================================
	/// 세모들의 경계 상자.
	//==============================================================================
	fn read_bounds(bounds_list: &[(Vector, Vector)], index_list: &[u32]) -> (Vector, Vector) {
		let empty = (Vector::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vector::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY));
		index_list.iter().fold(empty, |(minimum, maximum), index| (minimum.minimum(bounds_list[*index as usize].0), maximum.maximum(bounds_list[*index as usize].1)))
	}

	//==============================================================================
	/// 두 쪽으로 가르기. (왼쪽 수를 돌려준다, 잎으로 두는 편이 싸면 None)
	//==============================================================================
	fn split(bounds_list: &[(Vector, Vector)], index_list: &mut [u32], minimum: Vector, maximum: Vector) -> Option<usize> {
		let count = index_list.len();
		if count <= 1 {
			return None;
		}
		let read_center = |index: u32, axis: usize| (bounds_list[index as usize].0.axis(axis) + bounds_list[index as usize].1.axis(axis)) * 0.5;
		let mut best: Option<(f32, usize, f32, f32, usize)> = None; // 값, 축, 가운데의 시작, 칸의 배, 칸.
		for axis in 0..3 {
			let (low, high) = index_list.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), index| (low.min(read_center(*index, axis)), high.max(read_center(*index, axis))));
			if high <= low {
				continue;
			}
			let scale = BIN_COUNT as f32 / (high - low);
			let empty = (Vector::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vector::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY));
			let mut bin_bounds = [empty; BIN_COUNT];
			let mut bin_counts = [0usize; BIN_COUNT];
			for index in index_list.iter() {
				let bin = (((read_center(*index, axis) - low) * scale) as usize).min(BIN_COUNT - 1);
				bin_counts[bin] += 1;
				bin_bounds[bin] = (bin_bounds[bin].0.minimum(bounds_list[*index as usize].0), bin_bounds[bin].1.maximum(bounds_list[*index as usize].1));
			}
			let mut right_cost = [0.0f32; BIN_COUNT];
			let mut right = empty;
			let mut right_count = 0;
			for bin in (1..BIN_COUNT).rev() {
				right = (right.0.minimum(bin_bounds[bin].0), right.1.maximum(bin_bounds[bin].1));
				right_count += bin_counts[bin];
				right_cost[bin] = read_half_area(right.0, right.1) * right_count as f32;
			}
			let mut left = empty;
			let mut left_count = 0;
			for bin in 1..BIN_COUNT {
				left = (left.0.minimum(bin_bounds[bin - 1].0), left.1.maximum(bin_bounds[bin - 1].1));
				left_count += bin_counts[bin - 1];
				if left_count == 0 || left_count == count {
					continue;
				}
				let cost = read_half_area(left.0, left.1) * left_count as f32 + right_cost[bin];
				if best.is_none_or(|(best_cost, ..)| cost < best_cost) {
					best = Some((cost, axis, low, scale, bin));
				}
			}
		}
		let Some((cost, axis, low, scale, bin)) = best else {
			// 가운데가 모두 겹친 세모. (수가 많으면 반으로만 나눈다)
			return if count > LEAF_TRIANGLE_COUNT { Some(count / 2) } else { None };
		};
		let leaf_cost = read_half_area(minimum, maximum) * count as f32;
		if count <= LEAF_TRIANGLE_COUNT && cost + read_half_area(minimum, maximum) >= leaf_cost {
			return None;
		}
		let mut middle = 0;
		for position in 0..count {
			let position_bin = (((read_center(index_list[position], axis) - low) * scale) as usize).min(BIN_COUNT - 1);
			if position_bin < bin {
				index_list.swap(position, middle);
				middle += 1;
			}
		}
		Some(middle)
	}

	//==============================================================================
	/// 광선의 축 바꿈 짓기.
	//==============================================================================
	fn create_shear(direction: Vector) -> Shear {
		let (x, y, z) = (direction.x.abs(), direction.y.abs(), direction.z.abs());
		let axis_z = if x > y && x > z { 0 } else if y > z { 1 } else { 2 };
		let mut axis_x = (axis_z + 1) % 3;
		let mut axis_y = (axis_x + 1) % 3;
		if direction.axis(axis_z) < 0.0 {
			std::mem::swap(&mut axis_x, &mut axis_y);
		}
		let scale_z = 1.0 / direction.axis(axis_z);
		Shear { axis_x, axis_y, axis_z, scale_x: direction.axis(axis_x) * scale_z, scale_y: direction.axis(axis_y) * scale_z, scale_z }
	}

	//==============================================================================
	/// 광선이 세모에 맞는지. (맞으면 거리와 둘째, 셋째 꼭짓점의 몫)
	//==============================================================================
	fn intersect_triangle(triangle: &[Vector; 3], origin: Vector, shear: &Shear, maximum_distance: f32) -> Option<(f32, [f32; 2])> {
		let relative = triangle.map(|vertex| vertex - origin);
		let project = |vertex: Vector| {
			let depth = vertex.axis(shear.axis_z);
			(vertex.axis(shear.axis_x) - shear.scale_x * depth, vertex.axis(shear.axis_y) - shear.scale_y * depth, shear.scale_z * depth)
		};
		let (first_x, first_y, first_z) = project(relative[0]);
		let (second_x, second_y, second_z) = project(relative[1]);
		let (third_x, third_y, third_z) = project(relative[2]);
		let mut first = third_x * second_y - third_y * second_x;
		let mut second = first_x * third_y - first_y * third_x;
		let mut third = second_x * first_y - second_y * first_x;
		if first == 0.0 || second == 0.0 || third == 0.0 {
			// 모서리에 걸친 것은 64 비트로 다시 셈한다.
			first = (third_x as f64 * second_y as f64 - third_y as f64 * second_x as f64) as f32;
			second = (first_x as f64 * third_y as f64 - first_y as f64 * third_x as f64) as f32;
			third = (second_x as f64 * first_y as f64 - second_y as f64 * first_x as f64) as f32;
		}
		if (first < 0.0 || second < 0.0 || third < 0.0) && (first > 0.0 || second > 0.0 || third > 0.0) {
			return None;
		}
		let determinant = first + second + third;
		if determinant == 0.0 {
			return None;
		}
		let inverse = 1.0 / determinant;
		let distance = (first * first_z + second * second_z + third * third_z) * inverse;
		if !(distance > 0.0 && distance < maximum_distance) {
			return None;
		}
		Some((distance, [second * inverse, third * inverse]))
	}

	//==============================================================================
	/// 광선이 상자에 드는 거리. (들지 않으면 무한대)
	//==============================================================================
	fn read_entry_distance(node: &Node, origin: Vector, inverse_direction: Vector, maximum_distance: f32) -> f32 {
		let first_x = (node.minimum.x - origin.x) * inverse_direction.x;
		let second_x = (node.maximum.x - origin.x) * inverse_direction.x;
		let first_y = (node.minimum.y - origin.y) * inverse_direction.y;
		let second_y = (node.maximum.y - origin.y) * inverse_direction.y;
		let first_z = (node.minimum.z - origin.z) * inverse_direction.z;
		let second_z = (node.maximum.z - origin.z) * inverse_direction.z;
		let near = first_x.min(second_x).max(first_y.min(second_y)).max(first_z.min(second_z)).max(0.0);
		// 나오는 거리는 반올림 몫만큼 넉넉히 본다. (얇은 상자를 놓치지 않게)
		let far = first_x.max(second_x).min(first_y.max(second_y)).min(first_z.max(second_z)) * 1.000_000_5;
		if near <= far && near < maximum_distance { near } else { f32::INFINITY }
	}

	//==============================================================================
	/// 나무를 걸으며 맞는 세모마다 부르기. (is_any 면 처음 맞은 것에서 멈춘다)
	//==============================================================================
	fn traverse(&self, ray: &Ray, is_any: bool) -> Option<Hit> {
		if self.triangle_list.is_empty() {
			return None;
		}
		let shear = BoundingVolumeTree::create_shear(ray.direction);
		let read_inverse = |value: f32| if value.abs() > 1e-30 { 1.0 / value } else { 1e30f32.copysign(value) };
		let inverse_direction = Vector::new(read_inverse(ray.direction.x), read_inverse(ray.direction.y), read_inverse(ray.direction.z));
		let mut maximum_distance = ray.maximum_distance;
		let mut closest = None;
		let mut stack = [(0u32, 0.0f32); STACK_SIZE];
		let mut stack_count = 0;
		let mut node_index = 0u32;
		if BoundingVolumeTree::read_entry_distance(&self.node_list[0], ray.origin, inverse_direction, maximum_distance) == f32::INFINITY {
			return None;
		}
		loop {
			let node = &self.node_list[node_index as usize];
			if node.count > 0 {
				for position in node.first as usize..(node.first + node.count) as usize {
					if let Some((distance, weights)) = BoundingVolumeTree::intersect_triangle(&self.triangle_list[position], ray.origin, &shear, maximum_distance) {
						maximum_distance = distance;
						closest = Some(Hit { distance, triangle_index: self.triangle_index_list[position], weights });
						if is_any {
							return closest;
						}
					}
				}
			}
			else {
				let first_distance = BoundingVolumeTree::read_entry_distance(&self.node_list[node.first as usize], ray.origin, inverse_direction, maximum_distance);
				let second_distance = BoundingVolumeTree::read_entry_distance(&self.node_list[node.first as usize + 1], ray.origin, inverse_direction, maximum_distance);
				let (near_index, near_distance, far_index, far_distance) = if first_distance <= second_distance { (node.first, first_distance, node.first + 1, second_distance) } else { (node.first + 1, second_distance, node.first, first_distance) };
				if near_distance < f32::INFINITY {
					if far_distance < f32::INFINITY && stack_count < STACK_SIZE {
						stack[stack_count] = (far_index, far_distance);
						stack_count += 1;
					}
					node_index = near_index;
					continue;
				}
			}
			loop {
				if stack_count == 0 {
					return closest;
				}
				stack_count -= 1;
				if stack[stack_count].1 < maximum_distance {
					node_index = stack[stack_count].0;
					break;
				}
			}
		}
	}

	//==============================================================================
	/// 가장 가까운 맞은 자리.
	//==============================================================================
	pub fn find_closest(&self, ray: &Ray) -> Option<Hit> {
		self.traverse(ray, false)
	}

	//==============================================================================
	/// 무엇이든 맞는지. (그림자)
	//==============================================================================
	pub fn is_blocked(&self, ray: &Ray) -> bool {
		self.traverse(ray, true).is_some()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::sampling::{sample_sphere, Random};

	//==============================================================================
	/// 하나씩 다 본 것과 같은 답.
	//==============================================================================
	#[test]
	fn tree_matches_brute_force() {
		let mut random = Random::new(3);
		let triangle_list: Vec<[Vector; 3]> = (0..500).map(|_| {
			let center = Vector::new(random.next(), random.next(), random.next()) * 10.0;
			[0, 1, 2].map(|_| center + Vector::new(random.next(), random.next(), random.next()))
		}).collect();
		let tree = BoundingVolumeTree::new(&triangle_list);
		let mut hit_count = 0;
		for _ in 0..2000 {
			let ray = Ray { origin: Vector::new(random.next(), random.next(), random.next()) * 11.0, direction: sample_sphere([random.next(), random.next()]), maximum_distance: f32::INFINITY };
			let shear = BoundingVolumeTree::create_shear(ray.direction);
			let expected = triangle_list.iter().filter_map(|triangle| BoundingVolumeTree::intersect_triangle(triangle, ray.origin, &shear, f32::INFINITY)).map(|(distance, _)| distance).fold(f32::INFINITY, f32::min);
			let distance = tree.find_closest(&ray).map_or(f32::INFINITY, |hit| hit.distance);
			assert_eq!(distance, expected);
			assert_eq!(tree.is_blocked(&ray), expected < f32::INFINITY);
			hit_count += u32::from(expected < f32::INFINITY);
		}
		assert!(hit_count > 200, "{}", hit_count);
	}

	//==============================================================================
	/// 닫힌 상자 안의 광선은 하나도 새지 않는다. (모서리와 구석 쪽까지)
	//==============================================================================
	#[test]
	fn closed_box_does_not_leak() {
		let corner = |index: usize| Vector::new((index & 1) as f32 * 3.1 - 1.3, (index >> 1 & 1) as f32 * 2.7 - 0.9, (index >> 2 & 1) as f32 * 3.7 - 1.7);
		let face_list = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
		let triangle_list: Vec<[Vector; 3]> = face_list.iter().flat_map(|face| [[corner(face[0]), corner(face[1]), corner(face[2])], [corner(face[0]), corner(face[2]), corner(face[3])]]).collect();
		let tree = BoundingVolumeTree::new(&triangle_list);
		let mut random = Random::new(11);
		for _ in 0..200_000 {
			assert!(tree.is_blocked(&Ray { origin: Vector::new(0.1, 0.2, 0.3), direction: sample_sphere([random.next(), random.next()]), maximum_distance: f32::INFINITY }));
		}
		for index in 0..8 {
			for (first, second) in [(index, index ^ 1), (index, index ^ 2), (index, index ^ 4), (index, index)] {
				for step in 0..=1000 {
					let target = corner(first) + (corner(second) - corner(first)) * (step as f32 / 1000.0);
					assert!(tree.is_blocked(&Ray { origin: Vector::new(0.1, 0.2, 0.3), direction: (target - Vector::new(0.1, 0.2, 0.3)).normalize(), maximum_distance: f32::INFINITY }));
				}
			}
		}
	}
}
