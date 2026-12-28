//==============================================================================
//! 씬의 광선 고르기. (안쪽용, Scene3D::raycast 가 부른다, GL 없음, 원본 src/graphics3d/scene3draycast.js 와 같은 셈)
//! - 방향의 길이가 1 이면 거리는 미터다. 물체의 좌표로 옮긴 광선은 길이를 맞추지 않아 거리가 월드의 거리 그대로다.
//==============================================================================
use crate::base::trigonometry::hypot_list;
use crate::graphics3d::foliage3d::read_triangle_indices;
use crate::graphics3d::scene3dbounds::SceneBounds3D;
use crate::graphics3d::skinnedmodel::{MeshDescription, SkinnedModel};
use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, VERTEX_FLOAT_COUNT};

/// 상자를 크기의 이만큼 넉넉히 본다. (32 비트 행렬로 셈한 상자가 세모보다 조금 작을 수 있다)
const BOUNDS_MARGIN_RATIO: f64 = 0.0001;
/// 가장 긴 변의 제곱에 견준 넓이가 이보다 작으면 맞지 않는 세모로 본다.
const FLAT_TRIANGLE_RATIO: f64 = 1e-10;

//==============================================================================
/// 광선.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneRay {
	pub(crate) origin: [f64; 3],
	pub(crate) direction: [f64; 3],
}

//==============================================================================
/// 세모를 볼 모양 하나.
//==============================================================================
pub(crate) struct SceneRayPart {
	pub(crate) positions: Vec<f64>,
	pub(crate) indices: Vec<u32>,
}

//==============================================================================
/// 맞은 자리.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneRayHit {
	pub(crate) distance: f64,
	pub(crate) normal: [f64; 3],
	/// 맞은 심은 것의 번호. (뿌리기만)
	pub(crate) foliage_instance_id: Option<u32>,
}

//==============================================================================
/// 자세를 셈한 모양. (관절 행렬이 그대로면 다시 셈하지 않는다)
//==============================================================================
pub(crate) struct ScenePosedParts {
	matrices_list: Vec<Vec<f32>>,
	pub(crate) part_list: std::rc::Rc<Vec<SceneRayPart>>,
}

//==============================================================================
/// 안쪽 곱.
//==============================================================================
fn read_dot(vector: [f64; 3], other: [f64; 3]) -> f64 {
	vector[0] * other[0] + vector[1] * other[1] + vector[2] * other[2]
}

//==============================================================================
/// 바깥 곱.
//==============================================================================
fn read_cross(vector: [f64; 3], other: [f64; 3]) -> [f64; 3] {
	[vector[1] * other[2] - vector[2] * other[1], vector[2] * other[0] - vector[0] * other[2], vector[0] * other[1] - vector[1] * other[0]]
}

//==============================================================================
/// 광선과 상자. (닿는 거리, 빗나가면 None, 안에서 쏘면 0)
//==============================================================================
pub(crate) fn intersect_ray_bounds(ray: &SceneRay, bounds: &SceneBounds3D) -> Option<f64> {
	let margin = (0..3).map(|axis| bounds.maximum[axis] - bounds.minimum[axis]).fold(0.0, f64::max) * BOUNDS_MARGIN_RATIO;
	let mut nearest = 0.0_f64;
	let mut farthest = f64::INFINITY;
	for axis in 0..3 {
		let direction = ray.direction[axis];
		let minimum = bounds.minimum[axis] - margin;
		let maximum = bounds.maximum[axis] + margin;
		if direction.abs() < 1e-12 {
			if ray.origin[axis] < minimum || ray.origin[axis] > maximum {
				return None;
			}
			continue;
		}
		let first = (minimum - ray.origin[axis]) / direction;
		let second = (maximum - ray.origin[axis]) / direction;
		nearest = nearest.max(first.min(second));
		farthest = farthest.min(first.max(second));
		if nearest > farthest {
			return None;
		}
	}
	Some(nearest)
}

//==============================================================================
/// 광선과 구. (방향의 길이가 1, 닿는 거리, 빗나가면 None, 안에서 쏘면 0)
//==============================================================================
pub(crate) fn intersect_ray_sphere(ray: &SceneRay, center: [f64; 3], radius: f64) -> Option<f64> {
	let offset: [f64; 3] = std::array::from_fn(|axis| center[axis] - ray.origin[axis]);
	let along = read_dot(offset, ray.direction);
	let outside = read_dot(offset, offset) - radius * radius;
	if outside <= 0.0 {
		return Some(0.0);
	}
	let discriminant = along * along - outside;
	if along < 0.0 || discriminant < 0.0 { None } else { Some(along - discriminant.sqrt()) }
}

//==============================================================================
/// 광선과 세모들. (가장 가까운 것, 앞뒤를 가리지 않는다)
///
/// # 돌려줌
/// 맞은 거리와 면의 노멀. (길이를 맞추지 않은 것, 빗나가면 None)
//==============================================================================
fn intersect_ray_triangles(ray: &SceneRay, part: &SceneRayPart, maximum_distance: f64) -> Option<(f64, [f64; 3])> {
	let minimum_ratio = hypot_list(&ray.direction) * FLAT_TRIANGLE_RATIO;
	let mut nearest = maximum_distance;
	let mut normal = None;
	for corners in part.indices.chunks_exact(3) {
		let [first, second, third]: [&[f64]; 3] = std::array::from_fn(|corner| {
			let offset = corners[corner] as usize * 3;
			part.positions.get(offset..offset + 3).unwrap_or(&[])
		});
		if first.is_empty() || second.is_empty() || third.is_empty() {
			continue;
		}
		let edge: [f64; 3] = std::array::from_fn(|axis| second[axis] - first[axis]);
		let other: [f64; 3] = std::array::from_fn(|axis| third[axis] - first[axis]);
		let cross = read_cross(ray.direction, other);
		let determinant = read_dot(edge, cross);
		let edge_square = read_dot(edge, edge).max(read_dot(other, other));
		if !(determinant.abs() > edge_square * minimum_ratio) {
			continue; // 넓이가 없거나(공의 꼭대기의 겹친 꼭짓점) 광선과 나란한 세모.
		}
		let scale = 1.0 / determinant;
		let offset: [f64; 3] = std::array::from_fn(|axis| ray.origin[axis] - first[axis]);
		let u = read_dot(offset, cross) * scale;
		if !(0.0..=1.0).contains(&u) {
			continue;
		}
		let turn = read_cross(offset, edge);
		let v = read_dot(ray.direction, turn) * scale;
		if v < 0.0 || u + v > 1.0 {
			continue;
		}
		let distance = read_dot(other, turn) * scale;
		if distance >= 0.0 && (distance < nearest || (normal.is_none() && distance <= nearest)) {
			nearest = distance;
			normal = Some(read_cross(edge, other));
		}
	}
	normal.map(|normal| (nearest, normal))
}

//==============================================================================
/// 행렬로 놓은 모양에 월드의 광선 쏘기.
///
/// # 인자
/// - `ray`: 월드의 광선.
/// - `parts`: 모양들.
/// - `elements`: 모양을 놓은 월드 행렬. (열 차례)
/// - `maximum_distance`: 볼 거리.
///
/// # 돌려줌
/// 맞은 거리와 월드의 노멀. (광선이 온 쪽을 보게 돌린다)
//==============================================================================
pub(crate) fn raycast_parts<'a>(ray: &SceneRay, parts: impl Iterator<Item = &'a SceneRayPart>, elements: &[f64; 16], maximum_distance: f64) -> Option<SceneRayHit> {
	// 왼쪽 위 3x3 의 여인수. (행렬식으로 나누면 역행렬의 전치라 노멀을 옮기는 데도 쓴다)
	let columns: [[f64; 3]; 3] = std::array::from_fn(|column| std::array::from_fn(|row| elements[column * 4 + row]));
	let cofactors = [read_cross(columns[1], columns[2]), read_cross(columns[2], columns[0]), read_cross(columns[0], columns[1])];
	let determinant = read_dot(columns[0], cofactors[0]);
	if !(determinant.abs() > 1e-30) {
		return None; // 납작하게 눌린 물체.
	}
	let transform = |vector: [f64; 3]| -> [f64; 3] { std::array::from_fn(|axis| read_dot(cofactors[axis], vector) / determinant) };
	let local_ray = SceneRay { origin: transform(std::array::from_fn(|axis| ray.origin[axis] - elements[12 + axis])), direction: transform(ray.direction) };
	let mut nearest: Option<(f64, [f64; 3])> = None;
	for part in parts {
		nearest = intersect_ray_triangles(&local_ray, part, nearest.map_or(maximum_distance, |(distance, _)| distance)).or(nearest);
	}
	let (distance, local_normal) = nearest?;
	let normal: [f64; 3] = std::array::from_fn(|row| cofactors[0][row] * local_normal[0] + cofactors[1][row] * local_normal[1] + cofactors[2][row] * local_normal[2]);
	let length = hypot_list(&normal);
	let sign = if read_dot(normal, ray.direction) > 0.0 { -1.0 } else { 1.0 };
	let scale = if length > 0.0 { sign / length } else { 0.0 };
	Some(SceneRayHit { distance, normal: normal.map(|value| value * scale), foliage_instance_id: None })
}

//==============================================================================
/// 모형의 지금 자세의 모양. (드로어블마다 하나, 모프는 보지 않는다, 관절 행렬이 그대로면 앞에 셈한 것을 쓴다)
//==============================================================================
pub(crate) fn read_model_parts(model: &SkinnedModel, cached: Option<ScenePosedParts>) -> ScenePosedParts {
	let skin_list = model.get_skin_list();
	if let Some(cached) = cached.filter(|cached| cached.matrices_list.len() == skin_list.len() && cached.matrices_list.iter().zip(skin_list).all(|(matrices, skin)| *matrices == skin.joint_matrix_array)) {
		return cached;
	}
	let part_list = model.get_drawable_list().iter().map(|drawable| {
		let description = &drawable.mesh_description;
		let positions = skin_list.get(description.skin_index).map_or_else(|| description.positions.clone(), |skin| pose_vertices(description, &skin.joint_matrix_array));
		SceneRayPart { positions, indices: read_triangle_indices(description) }
	}).collect();
	ScenePosedParts { matrices_list: skin_list.iter().map(|skin| skin.joint_matrix_array.clone()).collect(), part_list: std::rc::Rc::new(part_list) }
}

//==============================================================================
/// 꼭짓점을 관절 행렬로 옮기기. (정점 셰이더처럼 관절 넷을 가중치로 섞는다)
//==============================================================================
fn pose_vertices(description: &MeshDescription, matrices: &[f32]) -> Vec<f64> {
	let mut result = vec![0.0_f32; description.positions.len()];
	for (vertex_index, (position, target)) in description.positions.chunks_exact(3).zip(result.chunks_exact_mut(3)).enumerate() {
		for slot in vertex_index * 4..vertex_index * 4 + 4 {
			let weight = description.weights.get(slot).copied().unwrap_or(0.0);
			let offset = description.joints.get(slot).map_or(usize::MAX, |joint| usize::from(*joint) * 16);
			let Some(matrix) = matrices.get(offset..offset.saturating_add(16)).filter(|_| weight > 0.0) else {
				continue;
			};
			for row in 0..3 {
				target[row] += (weight * (f64::from(matrix[row]) * position[0] + f64::from(matrix[4 + row]) * position[1] + f64::from(matrix[8 + row]) * position[2] + f64::from(matrix[12 + row]))) as f32;
			}
		}
	}
	result.into_iter().map(f64::from).collect()
}

//==============================================================================
/// 지은 메시의 배열에서 모양 읽기. (풀과 판)
//==============================================================================
pub(crate) fn read_array_part(arrays: &ToonMeshArrays) -> SceneRayPart {
	SceneRayPart { positions: arrays.vertex_data.chunks_exact(VERTEX_FLOAT_COUNT).flat_map(|vertex| [vertex[0], vertex[1], vertex[2]]).map(f64::from).collect(), indices: arrays.index_data.clone() }
}
