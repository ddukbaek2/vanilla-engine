//==============================================================================
//! 3D 물리의 모양. (공, 캡슐, 상자, 볼록 다면체, 삼각형 메시, 높이판)
//! - 원본 src/physics3d/geometry3d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: createShape 가 받는 모양 하나를 ShapeGeometry3D 열거로 묶었다. (원본은 여섯 클래스 가운데 하나) 원본의 기본 인자(꼭짓점 한도 32, 한쪽 면)는 늘 적어 넘긴다.
//==============================================================================
use super::hullbuilder3d::{build_convex_hull, compute_hull_mass, create_hull_data, HullData3D};
use super::physicsmath3d::{is_usable_number, write_rotation_matrix};
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::base::jsmath::{js_max, js_min};
use crate::physics3d::body3d::NO_INDEX;
use crate::graphics3d::terraindata::TerrainData;
use std::cmp::Ordering;
use std::rc::Rc;

/// 볼록 다면체의 꼭짓점 한도.
pub const PHYSICS3D_MAXIMUM_HULL_VERTICES: usize = 64;
/// 메시 나무 잎 하나에 담는 삼각형 수.
const MESH_LEAF_TRIANGLES: usize = 4;
/// 이보다 얕게 꺾인 모서리는 평평한 것으로 본다. (꺾인 각의 사인)
const FLAT_EDGE_SINE: f64 = 0.002;

//==============================================================================
/// 모양의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShapeType3D {
	/// 공.
	Sphere = 0,
	/// 캡슐.
	Capsule = 1,
	/// 상자.
	Box = 2,
	/// 볼록 다면체.
	ConvexHull = 3,
	/// 삼각형 메시. (동적 몸에는 붙이지 못한다)
	TriangleMesh = 4,
	/// 높이판. (동적 몸에는 붙이지 못한다)
	HeightField = 5,
}

//==============================================================================
/// 공. (몸 기준 중심과 반지름)
///
/// # 예제
/// 반지름 0.5 인 공
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::Sphere3D;
///
/// let sphere = Sphere3D::create(Vector3::zero(), 0.5);
/// assert_eq!(sphere.radius, 0.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere3D {
	/// 중심. (몸 기준)
	pub center: Vector3,
	/// 반지름.
	pub radius: f64,
}

impl Default for Sphere3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> Sphere3D {
		Sphere3D::new()
	}
}

impl Sphere3D {
	//==============================================================================
	/// 생성. (원점, 반지름 0.5)
	///
	/// # 돌려줌
	/// 새 공.
	//==============================================================================
	pub fn new() -> Sphere3D {
		Sphere3D::create(Vector3::zero(), 0.5)
	}

	//==============================================================================
	/// 만들기.
	///
	/// # 인자
	/// - `center`: 중심. (몸 기준)
	/// - `radius`: 반지름. (0 보다 커야 한다)
	///
	/// # 돌려줌
	/// 새 공.
	//==============================================================================
	pub fn create(center: Vector3, radius: f64) -> Sphere3D {
		Sphere3D {
			center,
			radius,
		}
	}
}

//==============================================================================
/// 캡슐. (두 중심을 잇는 선분에 반지름을 두른 것)
///
/// # 예제
/// 서 있는 캡슐
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::Capsule3D;
///
/// let capsule = Capsule3D::create(Vector3::create(0.0, -0.5, 0.0), Vector3::create(0.0, 0.5, 0.0), 0.3);
/// assert_eq!(capsule.center2.y, 0.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule3D {
	/// 첫 반구의 중심. (몸 기준)
	pub center1: Vector3,
	/// 둘째 반구의 중심. (몸 기준)
	pub center2: Vector3,
	/// 반지름.
	pub radius: f64,
}

impl Default for Capsule3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> Capsule3D {
		Capsule3D::new()
	}
}

impl Capsule3D {
	//==============================================================================
	/// 생성. (세로로 선 길이 2, 반지름 0.5)
	///
	/// # 돌려줌
	/// 새 캡슐.
	//==============================================================================
	pub fn new() -> Capsule3D {
		Capsule3D::create(Vector3::create(0.0, -0.5, 0.0), Vector3::create(0.0, 0.5, 0.0), 0.5)
	}

	//==============================================================================
	/// 만들기.
	///
	/// # 인자
	/// - `center1`: 첫 반구의 중심.
	/// - `center2`: 둘째 반구의 중심. (첫 중심과 같으면 공으로 만든다)
	/// - `radius`: 반지름. (0 보다 커야 한다)
	///
	/// # 돌려줌
	/// 새 캡슐.
	//==============================================================================
	pub fn create(center1: Vector3, center2: Vector3, radius: f64) -> Capsule3D {
		Capsule3D {
			center1,
			center2,
			radius,
		}
	}
}

//==============================================================================
/// 상자. (몸 기준 중심, 돌림, 반 크기)
///
/// # 예제
/// 정육면체와 비켜 놓은 상자
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::physics3d::Box3D;
///
/// let cube = Box3D::make_box(0.5, 0.5, 0.5);
/// let arm = Box3D::make_offset_box(1.0, 0.1, 0.1, Vector3::create(1.0, 0.0, 0.0), Quaternion::identity());
/// assert_eq!((cube.half_width, arm.center.x), (0.5, 1.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box3D {
	/// 중심. (몸 기준)
	pub center: Vector3,
	/// 돌림. (몸 기준)
	pub rotation: Quaternion,
	/// x 반 크기.
	pub half_width: f64,
	/// y 반 크기.
	pub half_height: f64,
	/// z 반 크기.
	pub half_depth: f64,
}

impl Default for Box3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> Box3D {
		Box3D::new()
	}
}

impl Box3D {
	//==============================================================================
	/// 생성. (한 변이 1 인 정육면체)
	///
	/// # 돌려줌
	/// 새 상자.
	//==============================================================================
	pub fn new() -> Box3D {
		Box3D::make_box(0.5, 0.5, 0.5)
	}

	//==============================================================================
	/// 몸 원점에 놓인 상자 만들기.
	///
	/// # 인자
	/// - `half_width`: x 반 크기.
	/// - `half_height`: y 반 크기.
	/// - `half_depth`: z 반 크기.
	///
	/// # 돌려줌
	/// 새 상자.
	//==============================================================================
	pub fn make_box(half_width: f64, half_height: f64, half_depth: f64) -> Box3D {
		Box3D::make_offset_box(half_width, half_height, half_depth, Vector3::zero(), Quaternion::identity())
	}

	//==============================================================================
	/// 비켜 놓고 돌린 상자 만들기.
	///
	/// # 인자
	/// - `half_width`: x 반 크기.
	/// - `half_height`: y 반 크기.
	/// - `half_depth`: z 반 크기.
	/// - `center`: 중심. (몸 기준)
	/// - `rotation`: 돌림. (몸 기준, 단위 쿼터니언)
	///
	/// # 돌려줌
	/// 새 상자.
	//==============================================================================
	pub fn make_offset_box(half_width: f64, half_height: f64, half_depth: f64, center: Vector3, rotation: Quaternion) -> Box3D {
		Box3D {
			center,
			rotation,
			half_width,
			half_height,
			half_depth,
		}
	}
}

//==============================================================================
/// 볼록 다면체. (점 무리를 감싼 껍질)
/// - 꼭짓점이 한도보다 많으면 바깥에서 먼 점부터 채운 어림 껍질이 된다. (원래 껍질 안에 든다)
///
/// # 예제
/// 점 무리에서 팔면체 만들기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::ConvexHull3D;
///
/// let points = [Vector3::create(1.0, 0.0, 0.0), Vector3::create(-1.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, -1.0, 0.0), Vector3::create(0.0, 0.0, 1.0), Vector3::create(0.0, 0.0, -1.0), Vector3::zero()];
/// let hull = ConvexHull3D::make_hull(&points, 32).expect("hull");
/// assert_eq!((hull.get_vertex_count(), hull.get_face_count()), (6, 8));
/// assert!((hull.get_volume() - 4.0 / 3.0).abs() < 1e-12);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ConvexHull3D {
	pub(crate) hull: Rc<HullData3D>,
}

impl ConvexHull3D {
	//==============================================================================
	/// 점 무리를 감싼 볼록 다면체 만들기.
	///
	/// # 인자
	/// - `points`: 점들. (몸 기준)
	/// - `maximum_vertices`: 꼭짓점 한도. (4 이상 PHYSICS3D_MAXIMUM_HULL_VERTICES 이하, 원본의 기본값은 32)
	///
	/// # 돌려줌
	/// 새 다면체. (점이 넷보다 적거나 한 평면에 놓였으면 None)
	//==============================================================================
	pub fn make_hull(points: &[Vector3], maximum_vertices: usize) -> Option<ConvexHull3D> {
		let mut positions = Vec::with_capacity(points.len() * 3);
		for point in points {
			positions.push(point.x);
			positions.push(point.y);
			positions.push(point.z);
		}
		ConvexHull3D::make_hull_from_positions(&positions, maximum_vertices)
	}

	//==============================================================================
	/// 수 목록에서 볼록 다면체 만들기. (메시 정점 그대로)
	///
	/// # 인자
	/// - `positions`: 점들. (x, y, z 세 값씩)
	/// - `maximum_vertices`: 꼭짓점 한도.
	///
	/// # 돌려줌
	/// 새 다면체. (만들 수 없으면 None)
	//==============================================================================
	pub fn make_hull_from_positions(positions: &[f64], maximum_vertices: usize) -> Option<ConvexHull3D> {
		let limit = maximum_vertices.clamp(4, PHYSICS3D_MAXIMUM_HULL_VERTICES);
		if positions.iter().any(|&value| !is_usable_number(value)) {
			return None;
		}
		let hull = build_convex_hull(positions, limit)?;
		Some(ConvexHull3D {
			hull: Rc::new(hull),
		})
	}

	//==============================================================================
	/// 꼭짓점 수 반환.
	///
	/// # 돌려줌
	/// 꼭짓점 수.
	//==============================================================================
	pub fn get_vertex_count(&self) -> usize {
		self.hull.vertex_count
	}

	//==============================================================================
	/// 면 수 반환.
	///
	/// # 돌려줌
	/// 다각형 면 수.
	//==============================================================================
	pub fn get_face_count(&self) -> usize {
		self.hull.face_count
	}

	//==============================================================================
	/// 꼭짓점 목록 반환. (복사본)
	///
	/// # 돌려줌
	/// 꼭짓점. (몸 기준)
	//==============================================================================
	pub fn get_vertices(&self) -> Vec<Vector3> {
		self.hull.vertices.chunks_exact(3).map(|vertex| Vector3::create(vertex[0], vertex[1], vertex[2])).collect()
	}

	//==============================================================================
	/// 부피 반환.
	///
	/// # 돌려줌
	/// 부피.
	//==============================================================================
	pub fn get_volume(&self) -> f64 {
		compute_hull_mass(&self.hull)[0]
	}
}

/// 삼각형 모서리의 종류. (이웃이 없다)
pub(crate) const TRIANGLE_EDGE_BOUNDARY: u8 = 0;
/// 볼록하게 꺾였다.
pub(crate) const TRIANGLE_EDGE_CONVEX: u8 = 1;
/// 평평하거나 오목하다. (걸리지 않아야 하는 모서리)
pub(crate) const TRIANGLE_EDGE_FLAT: u8 = 2;

//==============================================================================
/// 삼각형 메시. (정적이거나 운동학인 몸에만 붙인다)
/// - 앞면은 앞에서 보아 반시계로 도는 쪽이다. 앞면 쪽에서 온 것만 막는다. (is_double_sided 면 두 쪽 다)
/// - 같은 자리의 점은 하나로 합쳐 이웃 삼각형을 찾고, 평평하거나 오목한 모서리에는 걸리지 않게 한다.
///
/// # 예제
/// 두 삼각형으로 바닥 만들기
/// ```rust
/// use vanilla::physics3d::TriangleMesh3D;
///
/// let positions = [-5.0, 0.0, -5.0, -5.0, 0.0, 5.0, 5.0, 0.0, 5.0, 5.0, 0.0, -5.0];
/// let mesh = TriangleMesh3D::create(&positions, &[0, 1, 2, 0, 2, 3], false).expect("mesh");
/// assert_eq!(mesh.get_triangle_count(), 2);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct TriangleMesh3D {
	pub(crate) data: Rc<TriangleMeshData3D>,
}

impl TriangleMesh3D {
	//==============================================================================
	/// 만들기.
	///
	/// # 인자
	/// - `positions`: 점들. (x, y, z 세 값씩, 몸 기준)
	/// - `indices`: 삼각형의 점 번호. (세 개씩)
	/// - `is_double_sided`: 두 쪽 다 막을지. (원본의 기본값은 false)
	///
	/// # 돌려줌
	/// 새 메시. (쓸 수 있는 삼각형이 없으면 None)
	//==============================================================================
	pub fn create(positions: &[f64], indices: &[u32], is_double_sided: bool) -> Option<TriangleMesh3D> {
		let index_list: Vec<usize> = indices.iter().map(|&index| index as usize).collect();
		let data = build_triangle_mesh(positions, &index_list, is_double_sided)?;
		Some(TriangleMesh3D {
			data: Rc::new(data),
		})
	}

	//==============================================================================
	/// 삼각형 수 반환.
	///
	/// # 돌려줌
	/// 삼각형 수. (넓이가 없는 것은 뺀 수)
	//==============================================================================
	pub fn get_triangle_count(&self) -> usize {
		self.data.triangle_count
	}

	//==============================================================================
	/// 두 쪽 다 막는지.
	///
	/// # 돌려줌
	/// 두 쪽 다 막으면 true.
	//==============================================================================
	pub fn is_double_sided(&self) -> bool {
		self.data.is_double_sided
	}
}

//==============================================================================
/// 삼각형 메시 자료.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct TriangleMeshData3D {
	pub(crate) is_double_sided: bool,
	pub(crate) triangle_count: usize,
	/// 점. (세 값씩)
	pub(crate) vertices: Vec<f64>,
	/// 삼각형의 점 번호. (나무 잎 차례)
	pub(crate) triangle_vertices: Vec<usize>,
	/// 면 법선.
	pub(crate) normals: Vec<f64>,
	/// 모서리 종류. (삼각형마다 셋)
	pub(crate) edge_kinds: Vec<u8>,
	/// 모서리 건너 이웃의 법선. (삼각형마다 아홉)
	pub(crate) neighbor_normals: Vec<f64>,
	/// 나무. (잎이면 node_count 가 삼각형 수고 node_left 가 첫 삼각형, 안쪽 노드면 node_count 가 0)
	pub(crate) node_bounds: Vec<f64>,
	pub(crate) node_left: Vec<usize>,
	pub(crate) node_right: Vec<usize>,
	pub(crate) node_count: Vec<usize>,
}

//==============================================================================
/// 높이판. (격자의 높이로 된 땅, 정적이거나 운동학인 몸에만 붙인다)
/// - 몸 원점이 첫 점 자리고 칸은 +x 와 +z 로 이어진다. 높이 (column, row) 는 heights[row * column_count + column] 이고 y 다. 위에서 온 것만 막는다.
/// - 칸 하나는 (column, row) 와 (column + 1, row + 1) 을 잇는 대각선으로 나눈 삼각형 둘이다.
///
/// # 예제
/// 가운데가 솟은 땅
/// ```rust
/// use vanilla::physics3d::HeightField3D;
///
/// let heights = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
/// let height_field = HeightField3D::create(3, 3, &heights, 2.0, 2.0).expect("height field");
/// assert_eq!(height_field.get_height(1, 1), 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct HeightField3D {
	pub(crate) data: Rc<HeightFieldData3D>,
}

impl HeightField3D {
	//==============================================================================
	/// 만들기.
	///
	/// # 인자
	/// - `column_count`: x 쪽 점 수. (2 이상)
	/// - `row_count`: z 쪽 점 수. (2 이상)
	/// - `heights`: 높이. (column_count x row_count 개)
	/// - `cell_width`: x 쪽 점 사이 거리. (0 보다 커야 한다)
	/// - `cell_depth`: z 쪽 점 사이 거리. (0 보다 커야 한다)
	///
	/// # 돌려줌
	/// 새 높이판. (값이 맞지 않으면 None)
	//==============================================================================
	pub fn create(column_count: usize, row_count: usize, heights: &[f64], cell_width: f64, cell_depth: f64) -> Option<HeightField3D> {
		if column_count < 2 || row_count < 2 || column_count.checked_mul(row_count).is_none_or(|count| heights.len() < count) || !(cell_width > 0.0) || !(cell_depth > 0.0) {
			return None;
		}
		if !is_usable_number((column_count - 1) as f64 * cell_width) || !is_usable_number((row_count - 1) as f64 * cell_depth) {
			return None;
		}
		let mut minimum_height = heights[0];
		let mut maximum_height = heights[0];
		for &height in &heights[..column_count * row_count] {
			if !is_usable_number(height) {
				return None;
			}
			minimum_height = js_min(minimum_height, height);
			maximum_height = js_max(maximum_height, height);
		}
		Some(HeightField3D {
			data: Rc::new(HeightFieldData3D {
				column_count,
				row_count,
				cell_width,
				cell_depth,
				heights: heights.to_vec(),
				holes: None,
				minimum_height,
				maximum_height,
			}),
		})
	}

	//==============================================================================
	/// 지형 자료로 만들기. (원본 createFromTerrain, 충돌과 길 찾기가 그리는 땅과 같은 면을 쓴다)
	/// - 원본은 높이 배열을 나눠 쓰고 이쪽은 베낀다. (지형은 f32, 높이판은 f64 다) 지형을 고친 뒤에는 어느 쪽이든 다시 만들어 모양을 바꿔 붙인다.
	/// - 뚫린 칸(TerrainData::paint_holes)에는 부딪히지 않고 길 찾기의 면도 없다.
	/// - 몸은 지형의 첫 점(Terrain3D::get_position)에 둔다. 길 찾기는 NavigationMeshSource3D::add_shape 에 같은 자리로 넣는다.
	///
	/// # 인자
	/// - `terrain_data`: 지형 자료.
	///
	/// # 돌려줌
	/// 새 높이판.
	///
	/// # 예제
	/// 지형을 충돌 모양으로
	/// ```rust
	/// use vanilla::physics3d::HeightField3D;
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut options = TerrainDataOptions::default();
	/// options.resolution = 33;
	/// options.width = 32.0;
	/// options.depth = 32.0;
	/// let mut terrain_data = TerrainData::create(&options).unwrap();
	/// let mut brush = TerrainBrush::default();
	/// brush.x = 16.0;
	/// brush.z = 16.0;
	/// brush.radius = 8.0;
	/// brush.strength = 3.0;
	/// terrain_data.raise_heights(&brush);
	/// let height_field = HeightField3D::create_from_terrain(&terrain_data);
	/// assert_eq!(height_field.get_column_count(), 33);
	/// assert_eq!(height_field.get_height(16, 16), 3.0);
	/// ```
	//==============================================================================
	pub fn create_from_terrain(terrain_data: &TerrainData) -> HeightField3D {
		let heights: Vec<f64> = terrain_data.get_heights().iter().map(|&height| f64::from(height)).collect();
		let minimum_height = heights.iter().copied().fold(f64::INFINITY, f64::min);
		let maximum_height = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
		HeightField3D {
			data: Rc::new(HeightFieldData3D {
				column_count: terrain_data.get_resolution(),
				row_count: terrain_data.get_resolution(),
				cell_width: terrain_data.get_cell_width(),
				cell_depth: terrain_data.get_cell_depth(),
				heights,
				holes: terrain_data.get_holes().map(<[u8]>::to_vec),
				minimum_height,
				maximum_height,
			}),
		}
	}

	//==============================================================================
	/// x 쪽 점 수 반환.
	///
	/// # 돌려줌
	/// x 쪽 점 수.
	//==============================================================================
	pub fn get_column_count(&self) -> usize {
		self.data.column_count
	}

	//==============================================================================
	/// z 쪽 점 수 반환.
	///
	/// # 돌려줌
	/// z 쪽 점 수.
	//==============================================================================
	pub fn get_row_count(&self) -> usize {
		self.data.row_count
	}

	//==============================================================================
	/// 점의 높이 반환.
	///
	/// # 인자
	/// - `column`: x 쪽 번호.
	/// - `row`: z 쪽 번호.
	///
	/// # 돌려줌
	/// 높이. (밖이면 0)
	//==============================================================================
	pub fn get_height(&self, column: usize, row: usize) -> f64 {
		if column >= self.data.column_count || row >= self.data.row_count {
			return 0.0;
		}
		self.data.heights[row * self.data.column_count + column]
	}

	//==============================================================================
	/// 칸이 뚫렸는지. (create_from_terrain 으로 지은 것만 뚫릴 수 있다)
	///
	/// # 인자
	/// - `column`: x 쪽 칸 번호. (0 ~ get_column_count() - 2)
	/// - `row`: z 쪽 칸 번호.
	///
	/// # 돌려줌
	/// 뚫렸으면 true. (밖이면 false)
	//==============================================================================
	pub fn is_hole(&self, column: usize, row: usize) -> bool {
		let cell_column_count = self.data.column_count - 1;
		column < cell_column_count && row < self.data.row_count - 1 && self.data.is_hole(row * cell_column_count + column)
	}
}

//==============================================================================
/// 높이판 자료.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct HeightFieldData3D {
	pub(crate) column_count: usize,
	pub(crate) row_count: usize,
	pub(crate) cell_width: f64,
	pub(crate) cell_depth: f64,
	pub(crate) heights: Vec<f64>,
	/// 칸마다 하나, 뚫렸으면 1. (뚫린 칸이 없으면 None)
	pub(crate) holes: Option<Vec<u8>>,
	pub(crate) minimum_height: f64,
	pub(crate) maximum_height: f64,
}

impl HeightFieldData3D {
	//==============================================================================
	/// 칸이 뚫렸는지. (칸 번호는 줄 차례)
	//==============================================================================
	pub(crate) fn is_hole(&self, cell: usize) -> bool {
		self.holes.as_ref().is_some_and(|holes| holes[cell] != 0)
	}
}

//==============================================================================
/// 모양 하나. (create_shape 가 받는 여섯 가지)
///
/// # 예제
/// 모양을 열거로 바꾸기
/// ```rust
/// use vanilla::physics3d::{Box3D, ShapeGeometry3D, ShapeType3D};
///
/// let geometry: ShapeGeometry3D = Box3D::make_box(1.0, 1.0, 1.0).into();
/// assert_eq!(geometry.get_type(), ShapeType3D::Box);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub enum ShapeGeometry3D {
	/// 공.
	Sphere(Sphere3D),
	/// 캡슐.
	Capsule(Capsule3D),
	/// 상자.
	Box(Box3D),
	/// 볼록 다면체.
	ConvexHull(ConvexHull3D),
	/// 삼각형 메시.
	TriangleMesh(TriangleMesh3D),
	/// 높이판.
	HeightField(HeightField3D),
}

impl ShapeGeometry3D {
	//==============================================================================
	/// 모양의 종류.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> ShapeType3D {
		match self {
			ShapeGeometry3D::Sphere(_) => ShapeType3D::Sphere,
			ShapeGeometry3D::Capsule(_) => ShapeType3D::Capsule,
			ShapeGeometry3D::Box(_) => ShapeType3D::Box,
			ShapeGeometry3D::ConvexHull(_) => ShapeType3D::ConvexHull,
			ShapeGeometry3D::TriangleMesh(_) => ShapeType3D::TriangleMesh,
			ShapeGeometry3D::HeightField(_) => ShapeType3D::HeightField,
		}
	}
}

impl From<Sphere3D> for ShapeGeometry3D {
	//==============================================================================
	/// 공에서 바꾸기.
	//==============================================================================
	fn from(geometry: Sphere3D) -> ShapeGeometry3D {
		ShapeGeometry3D::Sphere(geometry)
	}
}

impl From<Capsule3D> for ShapeGeometry3D {
	//==============================================================================
	/// 캡슐에서 바꾸기.
	//==============================================================================
	fn from(geometry: Capsule3D) -> ShapeGeometry3D {
		ShapeGeometry3D::Capsule(geometry)
	}
}

impl From<Box3D> for ShapeGeometry3D {
	//==============================================================================
	/// 상자에서 바꾸기.
	//==============================================================================
	fn from(geometry: Box3D) -> ShapeGeometry3D {
		ShapeGeometry3D::Box(geometry)
	}
}

impl From<ConvexHull3D> for ShapeGeometry3D {
	//==============================================================================
	/// 볼록 다면체에서 바꾸기.
	//==============================================================================
	fn from(geometry: ConvexHull3D) -> ShapeGeometry3D {
		ShapeGeometry3D::ConvexHull(geometry)
	}
}

impl From<TriangleMesh3D> for ShapeGeometry3D {
	//==============================================================================
	/// 삼각형 메시에서 바꾸기.
	//==============================================================================
	fn from(geometry: TriangleMesh3D) -> ShapeGeometry3D {
		ShapeGeometry3D::TriangleMesh(geometry)
	}
}

impl From<HeightField3D> for ShapeGeometry3D {
	//==============================================================================
	/// 높이판에서 바꾸기.
	//==============================================================================
	fn from(geometry: HeightField3D) -> ShapeGeometry3D {
		ShapeGeometry3D::HeightField(geometry)
	}
}

//==============================================================================
/// 차이의 부호로 차례 정하기. (음수면 앞, 줄 세우기에 쓴다)
//==============================================================================
fn compare_sign(difference: f64) -> Ordering {
	if difference < 0.0 {
		Ordering::Less
	}
	else {
		Ordering::Greater
	}
}

//==============================================================================
/// 상자의 다면체 자료. (꼭짓점 번호의 비트가 축의 부호, 면은 +x -x +y -y +z -z 차례)
//==============================================================================
pub(crate) fn create_box_hull(source: &Box3D) -> HullData3D {
	let mut matrix = vec![0.0; 9];
	write_rotation_matrix(source.rotation.x, source.rotation.y, source.rotation.z, source.rotation.w, &mut matrix, 0);
	let mut vertices = vec![0.0; 24];
	for index in 0..8 {
		let x = if (index & 1) != 0 {
			source.half_width
		}
		else {
			-source.half_width
		};
		let y = if (index & 2) != 0 {
			source.half_height
		}
		else {
			-source.half_height
		};
		let z = if (index & 4) != 0 {
			source.half_depth
		}
		else {
			-source.half_depth
		};
		vertices[index * 3] = matrix[0] * x + matrix[1] * y + matrix[2] * z + source.center.x;
		vertices[index * 3 + 1] = matrix[3] * x + matrix[4] * y + matrix[5] * z + source.center.y;
		vertices[index * 3 + 2] = matrix[6] * x + matrix[7] * y + matrix[8] * z + source.center.z;
	}
	let face_starts = [0, 4, 8, 12, 16, 20, 24];
	let face_vertices = [1, 3, 7, 5, 0, 4, 6, 2, 2, 6, 7, 3, 0, 1, 5, 4, 4, 5, 7, 6, 0, 2, 3, 1];
	create_hull_data(&vertices, &face_starts, &face_vertices)
}

//==============================================================================
/// 메시 자료 짓기. (점 합치기, 법선, 이웃, 나무)
//==============================================================================
fn build_triangle_mesh(positions: &[f64], indices: &[usize], is_double_sided: bool) -> Option<TriangleMeshData3D> {
	let source_vertex_count = positions.len() / 3;
	let source_triangle_count = indices.len() / 3;

	// 자리가 같은 점 합치기. (정렬해 이웃한 것끼리 견준다)
	let mut order_list = Vec::new();
	for index in 0..source_vertex_count {
		if !is_usable_number(positions[index * 3]) || !is_usable_number(positions[index * 3 + 1]) || !is_usable_number(positions[index * 3 + 2]) {
			return None;
		}
		order_list.push(index);
	}
	order_list.sort_by(|&first: &usize, &second: &usize| {
		for axis in 0..3 {
			let difference = positions[first * 3 + axis] - positions[second * 3 + axis];
			if difference != 0.0 {
				return compare_sign(difference);
			}
		}
		first.cmp(&second)
	});
	let mut welded_index = vec![0; source_vertex_count];
	for order in 0..source_vertex_count {
		let vertex = order_list[order];
		welded_index[vertex] = vertex;
		if order > 0 {
			let previous = order_list[order - 1];
			if positions[previous * 3] == positions[vertex * 3] && positions[previous * 3 + 1] == positions[vertex * 3 + 1] && positions[previous * 3 + 2] == positions[vertex * 3 + 2] {
				welded_index[vertex] = welded_index[previous];
			}
		}
	}

	// 넓이가 있는 삼각형만 모은다.
	let mut triangle_list = Vec::new();
	let mut normal_list = Vec::new();
	for triangle in 0..source_triangle_count {
		let index1 = indices[triangle * 3];
		let index2 = indices[triangle * 3 + 1];
		let index3 = indices[triangle * 3 + 2];
		if !(index1 < source_vertex_count && index2 < source_vertex_count && index3 < source_vertex_count) {
			return None;
		}
		let vertex1 = welded_index[index1];
		let vertex2 = welded_index[index2];
		let vertex3 = welded_index[index3];
		if vertex1 == vertex2 || vertex2 == vertex3 || vertex3 == vertex1 {
			continue;
		}
		let edge1_x = positions[vertex2 * 3] - positions[vertex1 * 3];
		let edge1_y = positions[vertex2 * 3 + 1] - positions[vertex1 * 3 + 1];
		let edge1_z = positions[vertex2 * 3 + 2] - positions[vertex1 * 3 + 2];
		let edge2_x = positions[vertex3 * 3] - positions[vertex1 * 3];
		let edge2_y = positions[vertex3 * 3 + 1] - positions[vertex1 * 3 + 1];
		let edge2_z = positions[vertex3 * 3 + 2] - positions[vertex1 * 3 + 2];
		let normal_x = edge1_y * edge2_z - edge1_z * edge2_y;
		let normal_y = edge1_z * edge2_x - edge1_x * edge2_z;
		let normal_z = edge1_x * edge2_y - edge1_y * edge2_x;
		let length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
		let edge_length1 = edge1_x * edge1_x + edge1_y * edge1_y + edge1_z * edge1_z;
		let edge_length2 = edge2_x * edge2_x + edge2_y * edge2_y + edge2_z * edge2_z;
		if !(length > 0.000000001 * (edge_length1 + edge_length2)) {
			continue;
		}
		triangle_list.push(vertex1);
		triangle_list.push(vertex2);
		triangle_list.push(vertex3);
		normal_list.push(normal_x / length);
		normal_list.push(normal_y / length);
		normal_list.push(normal_z / length);
	}
	let triangle_count = triangle_list.len() / 3;
	if triangle_count == 0 {
		return None;
	}

	// 모서리를 (작은 점, 큰 점, 삼각형, 변) 차례로 줄 세워 이웃을 찾는다.
	let mut edge_order_list = Vec::new();
	for edge in 0..triangle_count * 3 {
		edge_order_list.push(edge);
	}
	let mut edge_low = vec![0; triangle_count * 3];
	let mut edge_high = vec![0; triangle_count * 3];
	for triangle in 0..triangle_count {
		for side in 0..3 {
			let start_vertex = triangle_list[triangle * 3 + side];
			let end_vertex = triangle_list[triangle * 3 + (side + 1) % 3];
			edge_low[triangle * 3 + side] = if start_vertex < end_vertex {
				start_vertex
			}
			else {
				end_vertex
			};
			edge_high[triangle * 3 + side] = if start_vertex < end_vertex {
				end_vertex
			}
			else {
				start_vertex
			};
		}
	}
	edge_order_list.sort_by(|&first: &usize, &second: &usize| {
		if edge_low[first] != edge_low[second] {
			return edge_low[first].cmp(&edge_low[second]);
		}
		if edge_high[first] != edge_high[second] {
			return edge_high[first].cmp(&edge_high[second]);
		}
		first.cmp(&second)
	});
	let mut neighbor_edge = vec![NO_INDEX; triangle_count * 3];
	let mut run_start = 0;
	while run_start < edge_order_list.len() {
		let mut run_end = run_start + 1;
		while run_end < edge_order_list.len() && edge_low[edge_order_list[run_end]] == edge_low[edge_order_list[run_start]] && edge_high[edge_order_list[run_end]] == edge_high[edge_order_list[run_start]] {
			run_end += 1;
		}
		// 도는 방향이 서로 거꾸로인 첫 짝끼리 잇는다.
		for first in run_start..run_end {
			let first_edge = edge_order_list[first];
			if neighbor_edge[first_edge] != NO_INDEX {
				continue;
			}
			for second in first + 1..run_end {
				let second_edge = edge_order_list[second];
				if neighbor_edge[second_edge] == NO_INDEX && triangle_list[first_edge] != triangle_list[second_edge] {
					neighbor_edge[first_edge] = second_edge;
					neighbor_edge[second_edge] = first_edge;
					break;
				}
			}
		}
		run_start = run_end;
	}

	// 나무. (가운데로 나누기: 상자의 가장 긴 축에서 삼각형 중심 차례로 반씩)
	let mut triangle_order = Vec::new();
	let mut centroids = vec![0.0; triangle_count * 3];
	for triangle in 0..triangle_count {
		triangle_order.push(triangle);
		for axis in 0..3 {
			centroids[triangle * 3 + axis] = (positions[triangle_list[triangle * 3] * 3 + axis] + positions[triangle_list[triangle * 3 + 1] * 3 + axis] + positions[triangle_list[triangle * 3 + 2] * 3 + axis]) / 3.0;
		}
	}
	let mut bounds_list = Vec::new();
	let mut left_list = Vec::new();
	let mut right_list = Vec::new();
	let mut count_list = Vec::new();
	let mut task_list = vec![(0, triangle_count, NO_INDEX)];
	while let Some((start, end, parent_link)) = task_list.pop() {
		let node = left_list.len();
		if parent_link != NO_INDEX {
			right_list[parent_link] = node;
		}
		let mut bounds = [f64::MAX, f64::MAX, f64::MAX, -f64::MAX, -f64::MAX, -f64::MAX];
		let mut center_bounds = [f64::MAX, f64::MAX, f64::MAX, -f64::MAX, -f64::MAX, -f64::MAX];
		for order in start..end {
			let triangle = triangle_order[order];
			for axis in 0..3 {
				for corner in 0..3 {
					let value = positions[triangle_list[triangle * 3 + corner] * 3 + axis];
					bounds[axis] = js_min(bounds[axis], value);
					bounds[axis + 3] = js_max(bounds[axis + 3], value);
				}
				center_bounds[axis] = js_min(center_bounds[axis], centroids[triangle * 3 + axis]);
				center_bounds[axis + 3] = js_max(center_bounds[axis + 3], centroids[triangle * 3 + axis]);
			}
		}
		for index in 0..6 {
			bounds_list.push(bounds[index]);
		}
		left_list.push(start);
		right_list.push(NO_INDEX);
		count_list.push(end - start);
		if end - start <= MESH_LEAF_TRIANGLES {
			continue;
		}
		let mut split_axis = 0;
		for axis in 1..3 {
			if center_bounds[axis + 3] - center_bounds[axis] > center_bounds[split_axis + 3] - center_bounds[split_axis] {
				split_axis = axis;
			}
		}
		let range_list = &mut triangle_order[start..end];
		range_list.sort_by(|&first: &usize, &second: &usize| {
			let difference = centroids[first * 3 + split_axis] - centroids[second * 3 + split_axis];
			if difference != 0.0 {
				return compare_sign(difference);
			}
			first.cmp(&second)
		});
		// 왼쪽 자식은 바로 다음 번호, 오른쪽 자식은 뒤에 이어 준다.
		let middle = start + ((end - start) / 2);
		left_list[node] = node + 1;
		count_list[node] = 0;
		task_list.push((middle, end, node));
		task_list.push((start, middle, NO_INDEX));
	}

	// 나무 잎 차례로 옮겨 적는다.
	let mut data = TriangleMeshData3D {
		is_double_sided,
		triangle_count,
		vertices: positions.to_vec(),
		triangle_vertices: vec![0; triangle_count * 3],
		normals: vec![0.0; triangle_count * 3],
		edge_kinds: vec![0; triangle_count * 3],
		neighbor_normals: vec![0.0; triangle_count * 9],
		..TriangleMeshData3D::default()
	};
	for order in 0..triangle_count {
		let triangle = triangle_order[order];
		for side in 0..3 {
			data.triangle_vertices[order * 3 + side] = triangle_list[triangle * 3 + side];
			data.normals[order * 3 + side] = normal_list[triangle * 3 + side];
			let neighbor = neighbor_edge[triangle * 3 + side];
			if neighbor == NO_INDEX {
				data.edge_kinds[order * 3 + side] = TRIANGLE_EDGE_BOUNDARY;
				continue;
			}
			let neighbor_triangle = neighbor / 3;
			let neighbor_corner = triangle_list[neighbor_triangle * 3 + (neighbor % 3 + 2) % 3];
			let base = triangle_list[triangle * 3 + side];
			for axis in 0..3 {
				data.neighbor_normals[order * 9 + side * 3 + axis] = normal_list[neighbor_triangle * 3 + axis];
			}
			data.edge_kinds[order * 3 + side] = classify_triangle_edge(
				normal_list[triangle * 3], normal_list[triangle * 3 + 1], normal_list[triangle * 3 + 2],
				normal_list[neighbor_triangle * 3], normal_list[neighbor_triangle * 3 + 1], normal_list[neighbor_triangle * 3 + 2],
				positions[neighbor_corner * 3] - positions[base * 3], positions[neighbor_corner * 3 + 1] - positions[base * 3 + 1], positions[neighbor_corner * 3 + 2] - positions[base * 3 + 2]
			);
		}
	}
	data.node_bounds = bounds_list;
	data.node_left = left_list;
	data.node_right = right_list;
	data.node_count = count_list;
	Some(data)
}

//==============================================================================
/// 두 삼각형이 만나는 모서리의 종류. (이웃의 맞은편 점이 면보다 아래고 꺾인 각이 뚜렷하면 볼록)
//==============================================================================
pub(crate) fn classify_triangle_edge(normal_x: f64, normal_y: f64, normal_z: f64, neighbor_x: f64, neighbor_y: f64, neighbor_z: f64, offset_x: f64, offset_y: f64, offset_z: f64) -> u8 {
	let cross_x = normal_y * neighbor_z - normal_z * neighbor_y;
	let cross_y = normal_z * neighbor_x - normal_x * neighbor_z;
	let cross_z = normal_x * neighbor_y - normal_y * neighbor_x;
	let sine_squared = cross_x * cross_x + cross_y * cross_y + cross_z * cross_z;
	let alignment = normal_x * neighbor_x + normal_y * neighbor_y + normal_z * neighbor_z;
	if alignment > 0.0 && sine_squared < FLAT_EDGE_SINE * FLAT_EDGE_SINE {
		return TRIANGLE_EDGE_FLAT;
	}
	let height = normal_x * offset_x + normal_y * offset_y + normal_z * offset_z;
	if height < 0.0 {
		TRIANGLE_EDGE_CONVEX
	}
	else {
		TRIANGLE_EDGE_FLAT
	}
}
