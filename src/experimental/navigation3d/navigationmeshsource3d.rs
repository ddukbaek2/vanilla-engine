//==============================================================================
//! 내비게이션 메시의 원본. (굽는 데 쓰는 지형, 정적 모양, 구역 상자)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationmeshsource3d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 원본의 기본 인자(자리, 돌림, 구역 값)는 늘 적어 넘긴다. 없는 번호를 뜻하는 0 은 같다.
//==============================================================================
use super::navigationsettings3d::NAVIGATION3D_MAXIMUM_AREAS;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;
use crate::experimental::physics3d::geometry3d::{create_box_hull, Box3D, HeightField3D, ShapeGeometry3D};
use crate::experimental::physics3d::hullbuilder3d::HullData3D;
use crate::experimental::physics3d::physicsmath3d::{is_usable_number, is_usable_rotation, is_usable_vector, write_rotation_matrix};
use crate::experimental::spatial::aabb3d::AABB3D;
use std::f64::consts::PI;

/// 상자 하나로 묶는 삼각형 수. (타일 밖의 삼각형을 한꺼번에 건너뛴다)
pub(crate) const SOURCE_CHUNK_TRIANGLES: usize = 64;
/// 공과 캡슐의 둘레를 나누는 수.
const ROUND_SEGMENT_COUNT: usize = 16;
/// 반구 하나의 줄 수.
const ROUND_RING_COUNT: usize = 4;

//==============================================================================
/// 원본 하나의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind3D {
	/// 겉만 있는 삼각형 무리.
	Triangles,
	/// 속이 찬 볼록 모양.
	Convex,
	/// 구역 값을 바꾸는 상자.
	Volume,
}

//==============================================================================
/// 원본 하나.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationSourceEntry3D {
	pub(crate) id: u32,
	pub(crate) kind: SourceKind3D,
	pub(crate) area: u8,
	pub(crate) is_double_sided: bool,
	pub(crate) local_positions: Vec<f64>,
	pub(crate) indices: Vec<usize>,
	/// 월드로 옮긴 점.
	pub(crate) positions: Vec<f64>,
	pub(crate) chunk_bounds: Vec<f64>,
	pub(crate) bounds: AABB3D,
	/// 구역 상자의 반 크기.
	pub(crate) half_extents: [f64; 3],
	/// 구역 상자의 월드 돌림.
	pub(crate) box_matrix: [f64; 9],
	pub(crate) box_center: [f64; 3],
	pub(crate) local_box: Option<Box3D>,
}

impl NavigationSourceEntry3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	fn new(kind: SourceKind3D) -> NavigationSourceEntry3D {
		NavigationSourceEntry3D {
			id: 0,
			kind,
			area: 0,
			is_double_sided: false,
			local_positions: Vec::new(),
			indices: Vec::new(),
			positions: Vec::new(),
			chunk_bounds: Vec::new(),
			bounds: AABB3D::new(),
			half_extents: [0.0; 3],
			box_matrix: [0.0; 9],
			box_center: [0.0; 3],
			local_box: None,
		}
	}

	//==============================================================================
	/// 점을 월드로 옮기고 상자 다시 셈하기.
	//==============================================================================
	fn transform(&mut self, position: Vector3, rotation: Quaternion) {
		let mut matrix = [0.0; 9];
		write_rotation_matrix(rotation.x, rotation.y, rotation.z, rotation.w, &mut matrix, 0);
		let local = &self.local_positions;
		let mut positions = vec![0.0; local.len()];
		let mut index = 0;
		while index + 2 < local.len() {
			positions[index] = matrix[0] * local[index] + matrix[1] * local[index + 1] + matrix[2] * local[index + 2] + position.x;
			positions[index + 1] = matrix[3] * local[index] + matrix[4] * local[index + 1] + matrix[5] * local[index + 2] + position.y;
			positions[index + 2] = matrix[6] * local[index] + matrix[7] * local[index + 1] + matrix[8] * local[index + 2] + position.z;
			index += 3;
		}
		self.positions = positions;
		if let Some(local_box) = &self.local_box {
			let origin = [position.x, position.y, position.z];
			let mut box_rotation = [0.0; 9];
			write_rotation_matrix(local_box.rotation.x, local_box.rotation.y, local_box.rotation.z, local_box.rotation.w, &mut box_rotation, 0);
			for row in 0..3 {
				for column in 0..3 {
					self.box_matrix[row * 3 + column] = matrix[row * 3] * box_rotation[column] + matrix[row * 3 + 1] * box_rotation[3 + column] + matrix[row * 3 + 2] * box_rotation[6 + column];
				}
				self.box_center[row] = matrix[row * 3] * local_box.center.x + matrix[row * 3 + 1] * local_box.center.y + matrix[row * 3 + 2] * local_box.center.z + origin[row];
			}
		}
		self.compute_bounds();
	}

	//==============================================================================
	/// 삼각형 묶음마다의 상자와 전체 상자 셈하기.
	//==============================================================================
	fn compute_bounds(&mut self) {
		let triangle_count = self.indices.len() / 3;
		let chunk_count = triangle_count.div_ceil(SOURCE_CHUNK_TRIANGLES);
		let mut chunk_bounds = vec![0.0; chunk_count * 6];
		let mut bounds = AABB3D::new();
		for chunk in 0..chunk_count {
			let start = chunk * SOURCE_CHUNK_TRIANGLES * 3;
			let end = triangle_count.min((chunk + 1) * SOURCE_CHUNK_TRIANGLES) * 3;
			for axis in 0..3 {
				let mut minimum = self.positions[self.indices[start] * 3 + axis];
				let mut maximum = minimum;
				for index in start + 1..end {
					let value = self.positions[self.indices[index] * 3 + axis];
					if value < minimum {
						minimum = value;
					}
					if value > maximum {
						maximum = value;
					}
				}
				chunk_bounds[chunk * 6 + axis] = minimum;
				chunk_bounds[chunk * 6 + axis + 3] = maximum;
			}
			let chunk_box = AABB3D::create(chunk_bounds[chunk * 6], chunk_bounds[chunk * 6 + 1], chunk_bounds[chunk * 6 + 2], chunk_bounds[chunk * 6 + 3], chunk_bounds[chunk * 6 + 4], chunk_bounds[chunk * 6 + 5]);
			bounds = if chunk == 0 { chunk_box } else { AABB3D::combine(&bounds, &chunk_box) };
		}
		self.chunk_bounds = chunk_bounds;
		self.bounds = bounds;
	}
}

//==============================================================================
/// 내비게이션 메시의 원본. (굽는 데 쓰는 지형, 정적 모양, 구역 상자를 모아 둔 것)
/// - 삼각형은 앞에서 보아 반시계가 앞면이고, 앞면이 위를 보면서 비탈 한도보다 완만한 것만 걸을 수 있다. 나머지는 막기만 한다.
/// - 볼록 모양(공, 캡슐, 상자, 볼록 다면체)은 속까지 찬 것으로 넣는다. 삼각형 메시와 높이판은 겉만 있다.
/// - 넣은 것을 옮기거나 빼면 바뀐 자리가 쌓이고, take_changed_bounds 로 꺼내 NavigationMeshBuilder3D 에 넘기면 닿은 타일만 다시 굽는다.
///
/// # 예제
/// 바닥과 상자를 넣고 상자를 옮기기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshBuilder3D, NavigationMeshSettings3D, NavigationMeshSource3D};
/// use vanilla::experimental::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_triangles(&[-10.0, 0.0, -10.0, -10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 10.0, 0.0, -10.0], &[0, 1, 2, 0, 2, 3], NavigationArea3D::WALKABLE);
/// let crate_id = source.add_shape(Box3D::make_box(1.0, 1.0, 1.0), Vector3::create(0.0, 1.0, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
///
/// source.take_changed_bounds();
/// source.set_transform(crate_id, Vector3::create(4.0, 1.0, 0.0), Quaternion::identity());
/// let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
/// while !builder.step(&mut mesh, &source, 4) {
/// 	// one frame
/// }
/// assert_eq!(builder.get_progress(), 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationMeshSource3D {
	pub(crate) entry_list: Vec<NavigationSourceEntry3D>,
	next_id: u32,
	pub(crate) revision: u64,
	changed_bounds_list: Vec<AABB3D>,
}

impl Default for NavigationMeshSource3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationMeshSource3D {
		NavigationMeshSource3D::new()
	}
}

impl NavigationMeshSource3D {
	//==============================================================================
	/// 생성. (빈 원본)
	///
	/// # 돌려줌
	/// 새 원본.
	//==============================================================================
	pub fn new() -> NavigationMeshSource3D {
		NavigationMeshSource3D {
			entry_list: Vec::new(),
			next_id: 1,
			revision: 1,
			changed_bounds_list: Vec::new(),
		}
	}

	//==============================================================================
	/// 삼각형 무리 넣기. (월드 좌표, 지형과 건물 메시)
	///
	/// # 인자
	/// - `positions`: 점들. (x, y, z 세 값씩, 월드)
	/// - `indices`: 삼각형의 점 번호. (세 개씩)
	/// - `area`: 구역 값. (보통 NavigationArea3D::WALKABLE)
	///
	/// # 돌려줌
	/// 원본의 번호. (유한하지 않은 값이나 없는 점 번호가 있으면 0)
	//==============================================================================
	pub fn add_triangles(&mut self, positions: &[f64], indices: &[u32], area: u8) -> u32 {
		let vertex_count = positions.len() / 3;
		if positions.iter().any(|&value| !is_usable_number(value)) || indices.iter().any(|&index| index as usize >= vertex_count) {
			return 0;
		}
		let mut entry = NavigationSourceEntry3D::new(SourceKind3D::Triangles);
		entry.local_positions = positions.to_vec();
		entry.indices = indices.iter().map(|&index| index as usize).collect();
		self.add_entry(entry, Vector3::zero(), Quaternion::identity(), area)
	}

	//==============================================================================
	/// 물리의 모양 넣기. (PhysicsWorld3D 의 정적 몸과 같은 모양, 자리, 돌림을 그대로 준다)
	///
	/// # 인자
	/// - `geometry`: 모양.
	/// - `position`: 자리.
	/// - `rotation`: 돌림. (단위 쿼터니언)
	/// - `area`: 윗면의 구역 값. (NOT_WALKABLE 이면 막기만 한다)
	///
	/// # 돌려줌
	/// 원본의 번호.
	//==============================================================================
	pub fn add_shape(&mut self, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion, area: u8) -> u32 {
		let mut entry = NavigationSourceEntry3D::new(SourceKind3D::Convex);
		match geometry.into() {
			ShapeGeometry3D::TriangleMesh(mesh) => {
				entry.kind = SourceKind3D::Triangles;
				entry.is_double_sided = mesh.data.is_double_sided;
				entry.local_positions = mesh.data.vertices.clone();
				entry.indices = mesh.data.triangle_vertices.clone();
			}
			ShapeGeometry3D::HeightField(height_field) => {
				entry.kind = SourceKind3D::Triangles;
				write_height_field_triangles(&height_field, &mut entry);
			}
			ShapeGeometry3D::Sphere(sphere) => {
				write_capsule_triangles(sphere.center, sphere.center, sphere.radius, &mut entry);
			}
			ShapeGeometry3D::Capsule(capsule) => {
				write_capsule_triangles(capsule.center1, capsule.center2, capsule.radius, &mut entry);
			}
			ShapeGeometry3D::Box(source_box) => {
				write_hull_triangles(&create_box_hull(&source_box), &mut entry);
			}
			ShapeGeometry3D::ConvexHull(hull) => {
				write_hull_triangles(&hull.hull, &mut entry);
			}
		}
		self.add_entry(entry, position, rotation, area)
	}

	//==============================================================================
	/// 구역 상자 넣기. (상자 안에 든 면의 구역 값을 바꾼다, NOT_WALKABLE 이면 반지름만큼 떨어져 막는다)
	/// - 겹치면 나중에 넣은 것이 이긴다.
	///
	/// # 인자
	/// - `source_box`: 상자.
	/// - `position`: 자리.
	/// - `rotation`: 돌림. (단위 쿼터니언)
	/// - `area`: 새 구역 값.
	///
	/// # 돌려줌
	/// 원본의 번호.
	//==============================================================================
	pub fn add_area_volume(&mut self, source_box: &Box3D, position: Vector3, rotation: Quaternion, area: u8) -> u32 {
		let mut entry = NavigationSourceEntry3D::new(SourceKind3D::Volume);
		entry.local_box = Some(*source_box);
		entry.half_extents = [source_box.half_width, source_box.half_height, source_box.half_depth];
		write_hull_triangles(&create_box_hull(source_box), &mut entry);
		self.add_entry(entry, position, rotation, area)
	}

	//==============================================================================
	/// 자리와 돌림 바꾸기. (옛 자리와 새 자리가 모두 바뀐 자리로 쌓인다)
	///
	/// # 인자
	/// - `source_id`: 원본의 번호.
	/// - `position`: 새 자리.
	/// - `rotation`: 새 돌림. (단위 쿼터니언)
	///
	/// # 돌려줌
	/// 그 번호가 있으면 true.
	//==============================================================================
	pub fn set_transform(&mut self, source_id: u32, position: Vector3, rotation: Quaternion) -> bool {
		let Some(entry) = self.entry_list.iter_mut().find(|entry| entry.id == source_id) else {
			return false;
		};
		if !is_usable_vector(position) || !is_usable_rotation(rotation) {
			return false;
		}
		self.changed_bounds_list.push(entry.bounds);
		entry.transform(position, rotation);
		self.changed_bounds_list.push(entry.bounds);
		self.revision += 1;
		true
	}

	//==============================================================================
	/// 빼기.
	///
	/// # 인자
	/// - `source_id`: 원본의 번호.
	///
	/// # 돌려줌
	/// 뺐으면 true.
	//==============================================================================
	pub fn remove(&mut self, source_id: u32) -> bool {
		let Some(index) = self.entry_list.iter().position(|entry| entry.id == source_id) else {
			return false;
		};
		let entry = self.entry_list.remove(index);
		self.changed_bounds_list.push(entry.bounds);
		self.revision += 1;
		true
	}

	//==============================================================================
	/// 넣은 것의 수 반환.
	///
	/// # 돌려줌
	/// 원본 수.
	//==============================================================================
	pub fn get_count(&self) -> usize {
		self.entry_list.len()
	}

	//==============================================================================
	/// 모두를 감싸는 상자 반환.
	///
	/// # 돌려줌
	/// 경계 상자. (비었으면 None)
	//==============================================================================
	pub fn get_bounds(&self) -> Option<AABB3D> {
		let mut bounds: Option<AABB3D> = None;
		for entry in &self.entry_list {
			if entry.indices.is_empty() {
				continue;
			}
			bounds = Some(match bounds {
				None => entry.bounds,
				Some(known) => AABB3D::combine(&known, &entry.bounds),
			});
		}
		bounds
	}

	//==============================================================================
	/// 구울 자리의 상자들 반환. (삼각형 묶음마다 하나, 멀리 떨어진 덩이 사이의 빈 자리가 빠진다)
	/// - NavigationMeshBuilder3D 에 넘기면 원본 전체를 굽는다. 넓은 맵에서는 get_bounds 하나보다 볼 타일이 적다.
	///
	/// # 돌려줌
	/// 상자들. (걸을 면이 없는 구역 상자는 뺀다)
	///
	/// ```
	/// use vanilla_engine::*;
	/// use vanilla_engine::experimental::navigation3d::*;
	/// use vanilla_engine::experimental::physics3d::*;
	///
	/// let mut source = NavigationMeshSource3D::new();
	/// source.add_shape(Box3D::make_box(5.0, 0.5, 5.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
	/// source.add_shape(Box3D::make_box(5.0, 0.5, 5.0), Vector3::create(5000.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
	/// let mut mesh = NavigationMesh3D::new(&NavigationMeshSettings3D::new());
	/// let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.get_build_bounds());
	/// while !builder.step(&mut mesh, &source, 64) {
	/// 	// one frame
	/// }
	/// assert!(builder.get_tile_count() < 20 && mesh.get_tile_count() > 0);
	/// ```
	//==============================================================================
	pub fn get_build_bounds(&self) -> Vec<AABB3D> {
		self.entry_list
			.iter()
			.filter(|entry| entry.kind != SourceKind3D::Volume)
			.flat_map(|entry| entry.chunk_bounds.chunks_exact(6))
			.map(|bounds| AABB3D::create(bounds[0], bounds[1], bounds[2], bounds[3], bounds[4], bounds[5]))
			.collect()
	}

	//==============================================================================
	/// 바뀐 자리를 꺼내고 비우기. (지난번 꺼낸 뒤에 넣고 옮기고 뺀 것의 상자들)
	///
	/// # 돌려줌
	/// 바뀐 상자들.
	//==============================================================================
	pub fn take_changed_bounds(&mut self) -> Vec<AABB3D> {
		std::mem::take(&mut self.changed_bounds_list)
	}

	//==============================================================================
	/// 원본 하나를 목록에 넣기.
	//==============================================================================
	fn add_entry(&mut self, mut entry: NavigationSourceEntry3D, position: Vector3, rotation: Quaternion, area: u8) -> u32 {
		if !is_usable_vector(position) || !is_usable_rotation(rotation) || entry.local_positions.iter().any(|&value| !is_usable_number(value)) {
			return 0;
		}
		entry.id = self.next_id;
		entry.area = area.min(NAVIGATION3D_MAXIMUM_AREAS as u8 - 1);
		self.next_id += 1;
		entry.transform(position, rotation);
		let id = entry.id;
		self.changed_bounds_list.push(entry.bounds);
		self.entry_list.push(entry);
		self.revision += 1;
		id
	}
}

//==============================================================================
/// 높이판을 삼각형으로 쓰기. (물리와 같은 대각선)
//==============================================================================
fn write_height_field_triangles(height_field: &HeightField3D, entry: &mut NavigationSourceEntry3D) {
	let data = &height_field.data;
	let column_count = data.column_count;
	let row_count = data.row_count;
	let mut positions = Vec::with_capacity(column_count * row_count * 3);
	for row in 0..row_count {
		for column in 0..column_count {
			positions.push(column as f64 * data.cell_width);
			positions.push(data.heights[row * column_count + column]);
			positions.push(row as f64 * data.cell_depth);
		}
	}
	let mut indices = Vec::with_capacity((column_count - 1) * (row_count - 1) * 6);
	for row in 0..row_count - 1 {
		for column in 0..column_count - 1 {
			let first = row * column_count + column;
			indices.extend_from_slice(&[first, first + column_count, first + column_count + 1, first, first + column_count + 1, first + 1]);
		}
	}
	entry.local_positions = positions;
	entry.indices = indices;
}

//==============================================================================
/// 볼록 다면체의 면을 삼각형으로 쓰기.
//==============================================================================
fn write_hull_triangles(hull: &HullData3D, entry: &mut NavigationSourceEntry3D) {
	let mut index_list = Vec::new();
	for face in 0..hull.face_count {
		let start = hull.face_starts[face];
		for index in start + 1..hull.face_starts[face + 1] - 1 {
			index_list.extend_from_slice(&[hull.face_vertices[start], hull.face_vertices[index], hull.face_vertices[index + 1]]);
		}
	}
	entry.local_positions = hull.vertices.clone();
	entry.indices = index_list;
}

//==============================================================================
/// 캡슐과 공을 삼각형으로 쓰기. (두 반구의 줄을 아래에서 위로 쌓는다)
//==============================================================================
fn write_capsule_triangles(center1: Vector3, center2: Vector3, radius: f64, entry: &mut NavigationSourceEntry3D) {
	let mut axis_x = center2.x - center1.x;
	let mut axis_y = center2.y - center1.y;
	let mut axis_z = center2.z - center1.z;
	let axis_length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
	if axis_length > 0.0 {
		axis_x /= axis_length;
		axis_y /= axis_length;
		axis_z /= axis_length;
	}
	else {
		axis_x = 0.0;
		axis_y = 1.0;
		axis_z = 0.0;
	}
	// 축에 수직인 두 방향. (first x second = axis)
	let mut first_x = 0.0;
	let mut first_y = 0.0;
	let mut first_z;
	if axis_y.abs() < 0.9 {
		first_x = axis_z;
		first_z = -axis_x;
	}
	else {
		first_y = -axis_z;
		first_z = axis_y;
	}
	let first_length = (first_x * first_x + first_y * first_y + first_z * first_z).sqrt();
	first_x /= first_length;
	first_y /= first_length;
	first_z /= first_length;
	let second_x = axis_y * first_z - axis_z * first_y;
	let second_y = axis_z * first_x - axis_x * first_z;
	let second_z = axis_x * first_y - axis_y * first_x;

	let mut position_list = vec![center1.x - axis_x * radius, center1.y - axis_y * radius, center1.z - axis_z * radius];
	for ring in 0..ROUND_RING_COUNT * 2 {
		// 아래 반구는 -90 도 바로 위부터 0 도까지, 위 반구는 0 도부터 90 도 바로 아래까지.
		let is_upper = ring >= ROUND_RING_COUNT;
		let step = if is_upper { ring as f64 - ROUND_RING_COUNT as f64 } else { ring as f64 + 1.0 - ROUND_RING_COUNT as f64 };
		let latitude = PhysicsMath2D::compute_rotation(0.5 * PI * step / ROUND_RING_COUNT as f64);
		let center = if is_upper { center2 } else { center1 };
		for segment in 0..ROUND_SEGMENT_COUNT {
			let longitude = PhysicsMath2D::compute_rotation(2.0 * PI * segment as f64 / ROUND_SEGMENT_COUNT as f64);
			let along_first = radius * latitude.cosine * longitude.cosine;
			let along_second = radius * latitude.cosine * longitude.sine;
			let along_axis = radius * latitude.sine;
			position_list.push(center.x + first_x * along_first + second_x * along_second + axis_x * along_axis);
			position_list.push(center.y + first_y * along_first + second_y * along_second + axis_y * along_axis);
			position_list.push(center.z + first_z * along_first + second_z * along_second + axis_z * along_axis);
		}
	}
	position_list.push(center2.x + axis_x * radius);
	position_list.push(center2.y + axis_y * radius);
	position_list.push(center2.z + axis_z * radius);

	let mut index_list = Vec::new();
	let top_index = 1 + ROUND_RING_COUNT * 2 * ROUND_SEGMENT_COUNT;
	for segment in 0..ROUND_SEGMENT_COUNT {
		let next = (segment + 1) % ROUND_SEGMENT_COUNT;
		index_list.extend_from_slice(&[0, 1 + next, 1 + segment]);
		for ring in 0..ROUND_RING_COUNT * 2 - 1 {
			let lower = 1 + ring * ROUND_SEGMENT_COUNT;
			let upper = lower + ROUND_SEGMENT_COUNT;
			index_list.extend_from_slice(&[lower + segment, lower + next, upper + next]);
			index_list.extend_from_slice(&[lower + segment, upper + next, upper + segment]);
		}
		let last = top_index - ROUND_SEGMENT_COUNT;
		index_list.extend_from_slice(&[top_index, last + segment, last + next]);
	}
	entry.local_positions = position_list;
	entry.indices = index_list;
}
