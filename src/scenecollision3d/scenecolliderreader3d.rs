//==============================================================================
//! 씬의 충돌 칸 읽기. (안에서 쓴다, 원본 src/scenecollision3d/scenecolliderreader3d.js, ScenePhysics3D 와 SceneNavigation3D 가 같은 모양을 얻는다)
//! - read 는 물체마다(뿌리기는 심은 칸마다) 무리 하나를 돌려준다. 무리의 열쇠가 같고 모양의 글이 같으면 바뀌지 않은 것이라, 부르는 쪽이 바뀐 무리만 다시 짓는다.
//! - 물리의 몸은 자리와 돌림만 가진다. 배율, 기울임, 뒤집힘은 모양에 굳힌다. 사칙과 제곱근만 써서 두 엔진이 비트까지 같다.
//==============================================================================
use super::scenehash3d::SceneHash3D;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::foliagedata::{read_foliage_rotation, FoliageData, FOLIAGE_VALUE_COUNT};
use crate::graphics3d::scene3d::{Scene3D, SceneCollisionRecord, SceneObject3D};
use crate::graphics3d::scene3dbounds::{read_fit_transform, SceneBounds3D};
use crate::graphics3d::scene3ddocument::{read_foliage_types, read_given, read_scene_name};
use crate::graphics3d::scene3dsettings::{create_scene_geometry, read_boolean, read_group, read_number, read_text, read_vector};
use crate::graphics3d::terraindata::TerrainData;
use crate::physics3d::{Box3D, Capsule3D, ConvexHull3D, HeightField3D, ShapeGeometry3D, Sphere3D, TriangleMesh3D};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 볼록 다면체의 꼭짓점 한도의 처음 값.
const DEFAULT_HULL_VERTICES: usize = 32;
/// 이보다 작은 배율은 0 으로 본다.
const MINIMUM_SCALE: f64 = 1e-6;
/// 세 축이 이보다 납작하게 눌리면 부피가 없는 것으로 본다.
const MINIMUM_FLATNESS: f64 = 1e-6;
/// 배율의 눈금. (가장 큰 배율에 대한 비, 32 비트 행렬의 잔차를 지운다)
const SCALE_STEP: f64 = 1.0 / 1048576.0;
/// 이보다 작은 기울임은 없는 것으로 본다. (가장 큰 배율에 대한 비)
const SHEAR_TOLERANCE: f64 = 1e-5;
/// 두 축의 배율이 같다고 볼 한도. (비)
const UNIFORM_TOLERANCE: f64 = 0.001;
/// 모형에서 잰 상자의 가장 얇은 반 두께. (납작한 판)
const MINIMUM_HALF_EXTENT: f64 = 0.01;
/// 돌리지 않은 사원수.
const IDENTITY_ROTATION: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

//==============================================================================
/// 꼭짓점의 원본. (기본 도형이나 모형, 32 비트로 맞춰 두 엔진이 같다)
//==============================================================================
pub(crate) struct ColliderSource {
	key: String,
	positions: Vec<f32>,
	indices: Vec<u32>,
	bounds: Option<SceneBounds3D>,
	hash: SceneHash3D,
}

//==============================================================================
/// 꼭짓점을 쓰는 모양. (볼록 다면체와 삼각형 메시)
//==============================================================================
#[derive(Clone)]
pub(crate) struct VertexRecipe {
	is_hull: bool,
	source: Rc<ColliderSource>,
	/// 몸에 굳힐 배율. (열 셋을 이은 3x3)
	scale: [f64; 9],
	fit_scale: f64,
	fit_translation: [f64; 3],
	maximum_vertices: usize,
	is_double_sided: bool,
}

//==============================================================================
/// 충돌의 모양. (몸의 좌표)
//==============================================================================
#[derive(Clone)]
pub(crate) enum ColliderRecipe {
	Box { half_extents: [f64; 3], center: [f64; 3], rotation: [f64; 4] },
	Sphere { center: [f64; 3], radius: f64 },
	Capsule { center1: [f64; 3], center2: [f64; 3], radius: f64 },
	Vertices(VertexRecipe),
	HeightField(Rc<RefCell<TerrainData>>),
}

impl ColliderRecipe {
	//==============================================================================
	/// 지문에 담기. (모양의 종류와 값, 꼭짓점을 쓰는 것은 그 꼭짓점의 지문까지)
	//==============================================================================
	pub(crate) fn write_hash(&self, hash: &mut SceneHash3D) {
		match self {
			ColliderRecipe::Box { half_extents, center, rotation } => {
				hash.add_integer(0);
				hash.add_numbers(half_extents);
				hash.add_numbers(center);
				hash.add_numbers(rotation);
			}
			ColliderRecipe::Sphere { center, radius } => {
				hash.add_integer(1);
				hash.add_numbers(center);
				hash.add_number(*radius);
			}
			ColliderRecipe::Capsule { center1, center2, radius } => {
				hash.add_integer(2);
				hash.add_numbers(center1);
				hash.add_numbers(center2);
				hash.add_number(*radius);
			}
			ColliderRecipe::Vertices(recipe) => {
				hash.add_integer(if recipe.is_hull { 3 } else { 4 });
				hash.add_hash(recipe.source.hash);
				hash.add_numbers(&recipe.scale);
				hash.add_number(recipe.fit_scale);
				hash.add_numbers(&recipe.fit_translation);
				hash.add_integer(if recipe.is_hull { recipe.maximum_vertices as u32 } else { u32::from(recipe.is_double_sided) });
			}
			ColliderRecipe::HeightField(data) => {
				let data = data.borrow();
				hash.add_integer(5);
				hash.add_integer(data.get_resolution() as u32);
				hash.add_number(data.get_cell_width());
				hash.add_number(data.get_cell_depth());
				hash.add_floats(data.get_heights());
			}
		}
	}

	//==============================================================================
	/// 모양의 글. (같으면 같은 모양이다)
	//==============================================================================
	fn read_key(&self) -> String {
		match self {
			ColliderRecipe::Box { half_extents, center, .. } => format!("box|{:?}|{:?}", half_extents, center),
			ColliderRecipe::Sphere { center, radius } => format!("sphere|{:?}|{:?}", center, radius),
			ColliderRecipe::Capsule { center1, center2, radius } => format!("capsule|{:?}|{:?}|{:?}", center1, center2, radius),
			ColliderRecipe::Vertices(recipe) => format!("vertices|{}|{}|{:?}|{:?}|{:?}|{}|{}", recipe.is_hull, recipe.source.key, recipe.scale, recipe.fit_scale, recipe.fit_translation, recipe.maximum_vertices, recipe.is_double_sided),
			ColliderRecipe::HeightField(_) => String::from("heightField"),
		}
	}
}

//==============================================================================
/// 충돌 칸의 재질과 거르기. (처음 값은 ShapeDefinition3D 와 같다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColliderSettings {
	pub(crate) friction: f64,
	pub(crate) restitution: f64,
	pub(crate) category_bits: u32,
	pub(crate) mask_bits: u32,
	pub(crate) group_index: i32,
	pub(crate) is_sensor: bool,
}

impl ColliderSettings {
	//==============================================================================
	/// 충돌 칸에서 읽기.
	//==============================================================================
	fn read(collider: &Value) -> ColliderSettings {
		ColliderSettings {
			friction: read_number(collider, "friction").unwrap_or(0.6),
			restitution: read_number(collider, "restitution").unwrap_or(0.0),
			category_bits: read_number(collider, "categoryBits").map_or(1, |value| value as u32),
			mask_bits: read_number(collider, "maskBits").map_or(u32::MAX, |value| value as u32),
			group_index: read_number(collider, "groupIndex").map_or(0, |value| value as i32),
			is_sensor: read_boolean(collider, "isSensor") == Some(true),
		}
	}
}

//==============================================================================
/// 뿌리기의 종류에 적은 충돌.
//==============================================================================
#[derive(Clone, Copy, Debug)]
enum FoliageCollider {
	Box { size: [f64; 3], center: [f64; 3] },
	Sphere { radius: f64, center: [f64; 3] },
	Capsule { radius: f64, height: f64, center: [f64; 3] },
}

impl FoliageCollider {
	//==============================================================================
	/// 충돌 칸에서 읽기. (가운데를 적지 않으면 뿌리에서 선다, 충돌이 없으면 None)
	//==============================================================================
	fn read(collider: &Value) -> Option<FoliageCollider> {
		let radius = read_number(collider, "radius").unwrap_or(0.0);
		let height = read_number(collider, "height").unwrap_or(0.0);
		let read_center = |half_height: f64| read_vector::<3>(collider, "center").unwrap_or([0.0, half_height, 0.0]);
		match read_text(collider, "type") {
			Some("box") => {
				let size = read_vector::<3>(collider, "size")?;
				Some(FoliageCollider::Box { size, center: read_center(size[1] / 2.0) })
			}
			Some("sphere") => Some(FoliageCollider::Sphere { radius, center: read_center(radius) }),
			Some("capsule") => Some(FoliageCollider::Capsule { radius, height, center: read_center(height / 2.0) }),
			_ => None,
		}
	}

	//==============================================================================
	/// 심은 것 하나의 모양. (뿌리기의 좌표, 배율은 너비와 높이로 나눠 건다)
	//==============================================================================
	fn create_recipe(&self, values: &[f32]) -> ColliderRecipe {
		let rotation = read_foliage_rotation(values);
		let (width_scale, height_scale) = (f64::from(values[3]), f64::from(values[7]));
		let turn = |point: [f64; 3]| {
			// v + 2w(q x v) + 2 q x (q x v)
			let cross_x = 2.0 * (rotation[1] * point[2] - rotation[2] * point[1]);
			let cross_y = 2.0 * (rotation[2] * point[0] - rotation[0] * point[2]);
			let cross_z = 2.0 * (rotation[0] * point[1] - rotation[1] * point[0]);
			[
				point[0] + rotation[3] * cross_x + (rotation[1] * cross_z - rotation[2] * cross_y),
				point[1] + rotation[3] * cross_y + (rotation[2] * cross_x - rotation[0] * cross_z),
				point[2] + rotation[3] * cross_z + (rotation[0] * cross_y - rotation[1] * cross_x),
			]
		};
		let read_place = |center: [f64; 3]| {
			let turned = turn([center[0] * width_scale, center[1] * height_scale, center[2] * width_scale]);
			std::array::from_fn(|axis| f64::from(values[axis]) + turned[axis])
		};
		match *self {
			FoliageCollider::Box { size, center } => {
				ColliderRecipe::Box { half_extents: [size[0] * width_scale / 2.0, size[1] * height_scale / 2.0, size[2] * width_scale / 2.0], center: read_place(center), rotation }
			}
			FoliageCollider::Sphere { radius, center } => {
				ColliderRecipe::Sphere { center: read_place(center), radius: radius * width_scale.max(height_scale) }
			}
			FoliageCollider::Capsule { radius, height, center } => {
				let scaled_radius = radius * width_scale;
				create_capsule_recipe(read_place(center), turn([0.0, 1.0, 0.0]), height * height_scale / 2.0 - scaled_radius, scaled_radius)
			}
		}
	}
}

//==============================================================================
/// 무리가 든 모양.
//==============================================================================
enum ColliderGroupBody {
	/// 물체 하나의 모양.
	Recipe(ColliderRecipe),
	/// 심은 칸 하나. (하나마다 모양 하나)
	Cell { data: Rc<RefCell<FoliageData>>, type_index: usize, cell_key: i64, collider: FoliageCollider },
}

//==============================================================================
/// 충돌 무리. (정적 몸 하나가 된다)
//==============================================================================
pub(crate) struct ColliderGroup {
	pub(crate) key: String,
	pub(crate) object: SceneObject3D,
	/// 모양의 글. (같으면 바뀌지 않은 것)
	pub(crate) shape_key: String,
	pub(crate) position: Vector3,
	pub(crate) rotation: Quaternion,
	pub(crate) settings: ColliderSettings,
	pub(crate) area: u8,
	/// 길 찾기에서 뺐는지.
	pub(crate) is_ignored: bool,
	body: ColliderGroupBody,
}

impl ColliderGroup {
	//==============================================================================
	/// 무리의 모양들. (심은 칸이면 하나마다 번호와 함께, 그 밖에는 하나)
	//==============================================================================
	pub(crate) fn read_recipes(&self) -> Vec<(ColliderRecipe, Option<u32>)> {
		match &self.body {
			ColliderGroupBody::Recipe(recipe) => vec![(recipe.clone(), None)],
			ColliderGroupBody::Cell { data, type_index, cell_key, collider } => {
				let data = data.borrow();
				data.read_type_cells(*type_index).get(cell_key).map_or(Vec::new(), |cell| {
					cell.ids.iter().zip(cell.values.chunks_exact(FOLIAGE_VALUE_COUNT)).map(|(id, values)| (collider.create_recipe(values), Some(*id))).collect()
				})
			}
		}
	}
}

//==============================================================================
/// 구역 상자.
//==============================================================================
pub(crate) struct ColliderVolume {
	pub(crate) half_extents: [f64; 3],
	pub(crate) center: [f64; 3],
	pub(crate) position: Vector3,
	pub(crate) rotation: Quaternion,
	pub(crate) area: u8,
}

impl ColliderVolume {
	//==============================================================================
	/// 지문에 담기.
	//==============================================================================
	pub(crate) fn write_hash(&self, hash: &mut SceneHash3D) {
		hash.add_integer(6);
		hash.add_numbers(&self.half_extents);
		hash.add_numbers(&self.center);
		hash.add_numbers(&IDENTITY_ROTATION);
	}
}

//==============================================================================
/// 월드 행렬을 나눈 것.
//==============================================================================
struct ColliderFrame {
	position: Vector3,
	rotation: Quaternion,
	/// 남은 배율. (열 셋을 이은 3x3)
	scale: [f64; 9],
	is_sheared: bool,
}

//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 3x3 행렬(열 셋을 이어 담은 아홉 수)로 자리 옮기기.
//==============================================================================
fn transform_point(matrix: &[f64; 9], point: [f64; 3]) -> [f64; 3] {
	std::array::from_fn(|row| matrix[row] * point[0] + matrix[3 + row] * point[1] + matrix[6 + row] * point[2])
}

//==============================================================================
/// 열 하나의 길이.
//==============================================================================
fn read_column_length(matrix: &[f64; 9], column: usize) -> f64 {
	let (x, y, z) = (matrix[column * 3], matrix[column * 3 + 1], matrix[column * 3 + 2]);
	(x * x + y * y + z * z).sqrt()
}

//==============================================================================
/// 배율을 눈금에 맞추기. (가장 큰 값보다 큰 2 의 거듭제곱의 1048576 분의 1, 돌림마다 다른 32 비트 잔차를 지워 같은 배율의 모양을 나눠 쓴다)
//==============================================================================
fn snap_scale(matrix: [f64; 9]) -> [f64; 9] {
	let largest = matrix.iter().fold(0.0f64, |largest, value| largest.max(value.abs()));
	let mut power = 1.0;
	while power < largest {
		power *= 2.0;
	}
	while power * 0.5 >= largest {
		power *= 0.5;
	}
	let step = power * SCALE_STEP;
	std::array::from_fn(|index| {
		// 기울임의 자리(대각이 아닌 칸)는 부모를 여러 번 곱한 잔차까지 지운다.
		let is_shearing = index % 4 != 0;
		if is_shearing && matrix[index].abs() < power * SHEAR_TOLERANCE { 0.0 } else { (matrix[index] / step + 0.5).floor() * step + 0.0 }
	})
}

//==============================================================================
/// 돌림 행렬(열 셋)에서 사원수. (가장 큰 성분부터 구한다)
//==============================================================================
fn create_rotation(x: [f64; 3], y: [f64; 3], z: [f64; 3]) -> Quaternion {
	let trace = x[0] + y[1] + z[2];
	let values = if trace > 0.0 {
		let scale = (trace + 1.0).sqrt() * 2.0;
		[(y[2] - z[1]) / scale, (z[0] - x[2]) / scale, (x[1] - y[0]) / scale, scale / 4.0]
	}
	else if x[0] > y[1] && x[0] > z[2] {
		let scale = (1.0 + x[0] - y[1] - z[2]).sqrt() * 2.0;
		[scale / 4.0, (y[0] + x[1]) / scale, (z[0] + x[2]) / scale, (y[2] - z[1]) / scale]
	}
	else if y[1] > z[2] {
		let scale = (1.0 + y[1] - x[0] - z[2]).sqrt() * 2.0;
		[(y[0] + x[1]) / scale, scale / 4.0, (z[1] + y[2]) / scale, (z[0] - x[2]) / scale]
	}
	else {
		let scale = (1.0 + z[2] - x[0] - y[1]).sqrt() * 2.0;
		[(z[0] + x[2]) / scale, (z[1] + y[2]) / scale, scale / 4.0, (x[1] - y[0]) / scale]
	};
	let length = (values[0] * values[0] + values[1] * values[1] + values[2] * values[2] + values[3] * values[3]).sqrt();
	Quaternion::create(values[0] / length, values[1] / length, values[2] / length, values[3] / length)
}

//==============================================================================
/// 월드 행렬을 자리, 돌림, 남은 배율로 나누기. (물리의 몸은 자리와 돌림만 가지니 배율과 기울임과 뒤집힘은 모양에 굳힌다, 배율이 0 인 축이 있으면 None)
//==============================================================================
fn read_frame(elements: &[f32; 16]) -> Option<ColliderFrame> {
	let columns: [[f64; 3]; 3] = std::array::from_fn(|column| std::array::from_fn(|row| f64::from(elements[column * 4 + row])));
	let dot = |first: [f64; 3], second: [f64; 3]| first[0] * second[0] + first[1] * second[1] + first[2] * second[2];
	let lengths = columns.map(|column| dot(column, column).sqrt());
	if !lengths.iter().all(|length| *length > MINIMUM_SCALE) {
		return None;
	}
	let x = columns[0].map(|value| value / lengths[0]);
	let along = dot(x, columns[1]);
	let side: [f64; 3] = std::array::from_fn(|axis| columns[1][axis] - x[axis] * along);
	let side_length = dot(side, side).sqrt();
	if !(side_length > lengths[1] * MINIMUM_FLATNESS) {
		return None;
	}
	let y = side.map(|value| value / side_length);
	let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
	let depth = dot(z, columns[2]);
	if !(depth.abs() > lengths[2] * MINIMUM_FLATNESS) {
		return None;
	}
	let scale = snap_scale([lengths[0], 0.0, 0.0, along, side_length, 0.0, dot(x, columns[2]), dot(y, columns[2]), depth]);
	Some(ColliderFrame { position: read_translation(elements), rotation: create_rotation(x, y, z), scale, is_sheared: scale[3] != 0.0 || scale[6] != 0.0 || scale[7] != 0.0 })
}

//==============================================================================
/// 월드 행렬의 옮김.
//==============================================================================
fn read_translation(elements: &[f32; 16]) -> Vector3 {
	Vector3::create(f64::from(elements[12]) + 0.0, f64::from(elements[13]) + 0.0, f64::from(elements[14]) + 0.0)
}

//==============================================================================
/// 세모를 노멀 쪽으로 감기. (부딪히는 쪽은 감는 방향이 정하고 그리는 쪽은 노멀이 정해서, 감는 방향이 거꾸로인 도형을 바로잡는다)
//==============================================================================
fn orient_triangles(positions: &[f32], normals: &[f32], mut indices: Vec<u32>) -> Vec<u32> {
	for triangle in indices.chunks_exact_mut(3) {
		let [a, b, c] = [triangle[0] as usize * 3, triangle[1] as usize * 3, triangle[2] as usize * 3];
		let read_side = |start: usize, end: usize| -> [f64; 3] { std::array::from_fn(|axis| f64::from(positions[end + axis]) - f64::from(positions[start + axis])) };
		let (first, second) = (read_side(a, b), read_side(a, c));
		let cross = [first[1] * second[2] - first[2] * second[1], first[2] * second[0] - first[0] * second[2], first[0] * second[1] - first[1] * second[0]];
		let side: [f64; 3] = std::array::from_fn(|axis| f64::from(normals[a + axis]) + f64::from(normals[b + axis]) + f64::from(normals[c + axis]));
		if cross[0] * side[0] + cross[1] * side[1] + cross[2] * side[2] < 0.0 {
			triangle.swap(1, 2);
		}
	}
	indices
}

//==============================================================================
/// 세로로 선 캡슐이나 축을 따라 누운 캡슐의 모양. (두 끝의 사이가 없으면 공)
//==============================================================================
fn create_capsule_recipe(center: [f64; 3], direction: [f64; 3], half_length: f64, radius: f64) -> ColliderRecipe {
	if !(half_length > radius * 1e-6) {
		return ColliderRecipe::Sphere { center, radius };
	}
	ColliderRecipe::Capsule {
		center1: std::array::from_fn(|axis| center[axis] - direction[axis] * half_length),
		center2: std::array::from_fn(|axis| center[axis] + direction[axis] * half_length),
		radius,
	}
}

//==============================================================================
/// 기본 도형의 값. (적지 않은 칸은 처음 값, 모양과 상관없는 칸은 뺀다)
//==============================================================================
fn read_mesh_settings(mesh: &Value) -> Value {
	let mesh_type = read_text(mesh, "type").unwrap_or("box");
	let parameter_list: &[(&str, f64)] = match mesh_type {
		"roundedBox" => &[("width", 1.0), ("height", 1.0), ("depth", 1.0), ("segments", 4.0), ("radius", 0.1)],
		"sphere" => &[("radius", 0.5), ("widthSegments", 48.0), ("heightSegments", 32.0)],
		"cylinder" => &[("radiusTop", 0.5), ("radiusBottom", 0.5), ("height", 1.0), ("radialSegments", 48.0)],
		"capsule" => &[("radius", 0.25), ("length", 0.5), ("capSegments", 12.0), ("radialSegments", 32.0)],
		"torus" => &[("radius", 0.4), ("tube", 0.1), ("radialSegments", 20.0), ("tubularSegments", 48.0)],
		"plane" => &[("width", 1.0), ("depth", 1.0)],
		_ => &[("width", 1.0), ("height", 1.0), ("depth", 1.0)],
	};
	let mut settings = Map::new();
	settings.insert(String::from("type"), Value::from(mesh_type));
	for (name, default_value) in parameter_list {
		settings.insert(String::from(*name), Value::from(read_number(mesh, name).unwrap_or(*default_value)));
	}
	Value::Object(settings)
}

//==============================================================================
/// 충돌을 짓지 못한 까닭의 글.
//==============================================================================
fn create_frame_error(name: &str) -> String {
	format!("Scene3D: 물체 \"{}\" 의 충돌을 짓지 못했다. (배율이 0 인 축이 있거나 부모의 배율에 납작하게 눌렸다)", name)
}

//==============================================================================
/// 프리팹의 충돌을 놓은 자리에서 껐는지. (놓은 물체의 collider 가 none)
//==============================================================================
fn is_collider_disabled(record: &SceneCollisionRecord, record_table: &HashMap<&str, &SceneCollisionRecord>) -> bool {
	let Some(root) = record.root else {
		return false;
	};
	let mut current = record;
	while !std::ptr::eq(current.data, root) {
		let Some(parent) = read_text(current.data, "parent").and_then(|name| record_table.get(name)) else {
			return false;
		};
		current = parent;
		if read_given(current.data, "prefab").is_some() && read_text(read_group(current.data, "collider"), "type") == Some("none") {
			return true;
		}
	}
	false
}

//==============================================================================
/// 물체의 길 찾기 값. (구역과 뺐는지, 적지 않은 칸은 가장 가까운 부모의 것, 유니티의 NavMeshModifier 처럼 딸린 것에도 걸린다)
//==============================================================================
fn read_navigation<'a>(record: &SceneCollisionRecord<'a>, record_table: &HashMap<&'a str, &SceneCollisionRecord<'a>>, navigation_table: &mut HashMap<&'a str, (u8, bool)>) -> (u8, bool) {
	let mut chain_list: Vec<&'a Value> = Vec::new();
	let mut result = (1u8, false);
	let mut current = Some(record.data);
	while let Some(data) = current {
		if let Some(known) = navigation_table.get(read_scene_name(data)) {
			result = *known;
			break;
		}
		chain_list.push(data);
		current = read_text(data, "parent").and_then(|name| record_table.get(name)).map(|parent| parent.data);
	}
	for data in chain_list.into_iter().rev() {
		let navigation = read_group(data, "navigation");
		result = (read_number(navigation, "area").map_or(result.0, |area| area as u8), read_boolean(navigation, "isIgnored").unwrap_or(result.1));
		navigation_table.insert(read_scene_name(data), result);
	}
	result
}

//==============================================================================
/// 충돌 칸 읽는 것. (꼭짓점과 지은 모양을 쥐어 다시 쓴다)
//==============================================================================
pub(crate) struct SceneColliderReader3D {
	scene: Scene3D,
	/// 원본의 열쇠 → 꼭짓점.
	source_table: HashMap<String, Rc<ColliderSource>>,
	/// 모양의 글 → 물리의 모양. (같은 모형과 배율은 하나를 나눠 쓴다)
	geometry_table: HashMap<String, ShapeGeometry3D>,
}

impl SceneColliderReader3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(scene: &Scene3D) -> SceneColliderReader3D {
		SceneColliderReader3D { scene: scene.clone(), source_table: HashMap::new(), geometry_table: HashMap::new() }
	}

	//==============================================================================
	/// 읽는 씬.
	//==============================================================================
	pub(crate) fn get_scene(&self) -> &Scene3D {
		&self.scene
	}

	//==============================================================================
	/// 충돌 무리와 구역 상자 읽기. (짓지 못하는 물체가 있으면 그 이름을 적은 Err)
	//==============================================================================
	pub(crate) fn read(&mut self) -> Result<(Vec<ColliderGroup>, Vec<ColliderVolume>), String> {
		let scene = self.scene.clone();
		scene.read_collision(|record_list| {
			let record_table: HashMap<&str, &SceneCollisionRecord> = record_list.iter().map(|record| (read_scene_name(record.data), record)).collect();
			let mut navigation_table: HashMap<&str, (u8, bool)> = HashMap::new();
			let mut used_source_set: HashSet<String> = HashSet::new();
			let mut group_list: Vec<ColliderGroup> = Vec::new();
			let mut volume_list: Vec<ColliderVolume> = Vec::new();
			for record in record_list {
				if let Some(volume) = read_given(record.data, "navigationVolume") {
					let frame = read_frame(record.world_matrix.get_elements()).ok_or_else(|| create_frame_error(read_scene_name(record.data)))?;
					let size = read_vector::<3>(volume, "size").unwrap_or([0.0; 3]);
					volume_list.push(ColliderVolume {
						half_extents: std::array::from_fn(|axis| size[axis] * read_column_length(&frame.scale, axis) / 2.0),
						center: transform_point(&frame.scale, read_vector::<3>(volume, "center").unwrap_or([0.0; 3])),
						position: frame.position,
						rotation: frame.rotation,
						area: read_number(volume, "area").map_or(0, |area| area as u8),
					});
				}
				let collider = read_given(record.data, "collider");
				if (collider.is_none() && record.foliage.is_none()) || is_collider_disabled(record, &record_table) {
					continue;
				}
				if record.foliage.is_some() {
					add_foliage_groups(record, read_navigation(record, &record_table, &mut navigation_table), &mut group_list);
					continue;
				}
				let Some(collider) = collider.filter(|collider| read_text(collider, "type") != Some("none")) else {
					continue;
				};
				if let Some((shape_key, position, rotation, recipe)) = self.create_group_shape(record, collider, &mut used_source_set)? {
					let (area, is_ignored) = read_navigation(record, &record_table, &mut navigation_table);
					group_list.push(ColliderGroup { key: String::from(read_scene_name(record.data)), object: record.object.clone(), shape_key, position, rotation, settings: ColliderSettings::read(collider), area, is_ignored, body: ColliderGroupBody::Recipe(recipe) });
				}
			}
			self.source_table.retain(|key, _| used_source_set.contains(key));
			Ok((group_list, volume_list))
		})
	}

	//==============================================================================
	/// 모양을 물리의 모양으로 짓기. (지을 수 없으면 물체의 이름을 적은 Err)
	//==============================================================================
	pub(crate) fn create_geometry(&mut self, group: &ColliderGroup, recipe: &ColliderRecipe) -> Result<ShapeGeometry3D, String> {
		let create_vector = |values: &[f64; 3]| Vector3::create(values[0], values[1], values[2]);
		Ok(match recipe {
			ColliderRecipe::Box { half_extents, center, rotation } => {
				Box3D::make_offset_box(half_extents[0], half_extents[1], half_extents[2], create_vector(center), Quaternion::create(rotation[0], rotation[1], rotation[2], rotation[3])).into()
			}
			ColliderRecipe::Sphere { center, radius } => {
				Sphere3D::create(create_vector(center), *radius).into()
			}
			ColliderRecipe::Capsule { center1, center2, radius } => {
				Capsule3D::create(create_vector(center1), create_vector(center2), *radius).into()
			}
			ColliderRecipe::HeightField(data) => {
				HeightField3D::create_from_terrain(&data.borrow()).into()
			}
			ColliderRecipe::Vertices(recipe) => {
				if let Some(geometry) = self.geometry_table.get(&group.shape_key) {
					return Ok(geometry.clone());
				}
				let geometry = create_vertex_geometry(group.object.get_name(), recipe)?;
				self.geometry_table.insert(group.shape_key.clone(), geometry.clone());
				geometry
			}
		})
	}

	//==============================================================================
	/// 쓰지 않는 모양 놓기. (맞추기를 마친 뒤에 부른다)
	//==============================================================================
	pub(crate) fn release_geometries(&mut self, used_key_set: &HashSet<&str>) {
		self.geometry_table.retain(|key, _| used_key_set.contains(key.as_str()));
	}

	//==============================================================================
	/// 물체 하나의 모양의 글, 자리, 돌림, 모양. (모형을 아직 읽지 않았으면 None)
	//==============================================================================
	fn create_group_shape(&mut self, record: &SceneCollisionRecord, collider: &Value, used_source_set: &mut HashSet<String>) -> Result<Option<(String, Vector3, Quaternion, ColliderRecipe)>, String> {
		let elements = record.world_matrix.get_elements();
		if read_given(record.data, "terrain").is_some() {
			return Ok(record.terrain.as_ref().map(|(key, data, height_revision)| (format!("{}|{}", key, height_revision), read_translation(elements), Quaternion::create(0.0, 0.0, 0.0, 1.0), ColliderRecipe::HeightField(data.clone()))));
		}
		if read_given(record.data, "model").is_some() && record.model.is_none() {
			return Ok(None);
		}
		let has_radius = read_number(collider, "radius").is_some();
		let is_sized = match read_text(collider, "type") {
			Some("box") => read_given(collider, "size").is_some(),
			Some("sphere") => has_radius,
			Some("capsule") => has_radius && read_number(collider, "height").is_some(),
			_ => false,
		};
		if record.model.is_none() && read_given(record.data, "mesh").is_none() && !is_sized {
			return Ok(None); // 모형을 기다리는 빈 자리.
		}
		let frame = read_frame(elements).ok_or_else(|| create_frame_error(read_scene_name(record.data)))?;
		let collider_type = read_text(collider, "type").unwrap_or_else(|| choose_type(record.data, &frame));
		let recipe = if collider_type == "convexHull" || collider_type == "triangleMesh" {
			self.create_vertex_recipe(record, collider, collider_type == "convexHull", &frame, used_source_set)
		}
		else {
			self.create_solid_recipe(record, collider, collider_type, &frame, used_source_set)?
		};
		Ok(Some((recipe.read_key(), frame.position, frame.rotation, recipe)))
	}

	//==============================================================================
	/// 원본의 꼭짓점 얻기. (있으면 그대로)
	//==============================================================================
	fn acquire_source(&mut self, key: String, used_source_set: &mut HashSet<String>, create_source: impl FnOnce() -> (Vec<f32>, Vec<u32>)) -> Rc<ColliderSource> {
		used_source_set.insert(key.clone());
		self.source_table.entry(key).or_insert_with_key(|key| {
			let (positions, indices) = create_source();
			let mut hash = SceneHash3D::new();
			hash.add_floats(&positions);
			hash.add_integers(&indices);
			let bounds = SceneBounds3D::from_points(positions.chunks_exact(3).map(|point| [f64::from(point[0]), f64::from(point[1]), f64::from(point[2])]));
			Rc::new(ColliderSource { key: key.clone(), positions, indices, bounds, hash })
		}).clone()
	}

	//==============================================================================
	/// 물체의 꼭짓점 꺼내기. (settings 는 기본 도형의 값, 모형이면 보지 않는다)
	//==============================================================================
	fn read_source(&mut self, record: &SceneCollisionRecord, settings: &Value, used_source_set: &mut HashSet<String>) -> Rc<ColliderSource> {
		match record.model {
			Some((model_key, _)) => self.acquire_source(String::from(model_key), used_source_set, || record.read_model_vertices()),
			None => self.acquire_source(format!("mesh|{}", settings), used_source_set, || {
				let geometry = create_scene_geometry(settings);
				let positions: Vec<f32> = geometry.positions.iter().map(|value| *value as f32).collect();
				let normals: Vec<f32> = geometry.normals.iter().map(|value| *value as f32).collect();
				let indices = orient_triangles(&positions, &normals, geometry.indices);
				(positions, indices)
			}),
		}
	}

	//==============================================================================
	/// 볼록 다면체와 삼각형 메시의 모양.
	//==============================================================================
	fn create_vertex_recipe(&mut self, record: &SceneCollisionRecord, collider: &Value, is_hull: bool, frame: &ColliderFrame, used_source_set: &mut HashSet<String>) -> ColliderRecipe {
		let maximum_vertices = read_number(collider, "maximumVertices").map_or(DEFAULT_HULL_VERTICES, |value| value as usize);
		let mut settings = Value::Null;
		if let Some(mesh) = read_given(record.data, "mesh") {
			settings = read_mesh_settings(mesh);
			let mesh_type = String::from(read_text(&settings, "type").unwrap_or("box"));
			let mut limit = |name: &str, maximum: usize| {
				let value = read_number(&settings, name).unwrap_or(0.0).min(maximum as f64);
				settings[name] = Value::from(value);
			};
			// 둥근 도형은 꼭짓점 한도에 맞춰 고르게 나눈다. (촘촘한 것에서 골라내면 옆면이 비틀린다)
			if is_hull && mesh_type == "cylinder" {
				limit("radialSegments", (maximum_vertices / 2).max(3));
			}
			else if is_hull && mesh_type == "sphere" {
				let height_segments = if maximum_vertices >= 62 { 6 } else { 4 };
				limit("heightSegments", height_segments);
				limit("widthSegments", ((maximum_vertices - 2) / (height_segments - 1)).max(4));
			}
		}
		let source = self.read_source(record, &settings, used_source_set);
		let (fit_scale, fit_translation) = read_fit(record.data, &source);
		ColliderRecipe::Vertices(VertexRecipe { is_hull, source, scale: frame.scale, fit_scale, fit_translation, maximum_vertices, is_double_sided: read_boolean(collider, "isDoubleSided") == Some(true) })
	}

	//==============================================================================
	/// 물체 좌표의 가운데와 크기. (기본 도형은 값에서, 모형은 꼭짓점의 상자에서)
	//==============================================================================
	fn read_extents(&mut self, record: &SceneCollisionRecord, used_source_set: &mut HashSet<String>) -> Result<([f64; 3], [f64; 3]), String> {
		let mut settings = Value::Null;
		if let Some(mesh) = read_given(record.data, "mesh") {
			settings = read_mesh_settings(mesh);
			let read_size = |name: &str| read_number(&settings, name).unwrap_or(0.0);
			match read_text(&settings, "type") {
				Some("box" | "roundedBox") => {
					return Ok(([0.0; 3], [read_size("width"), read_size("height"), read_size("depth")]));
				}
				Some("sphere") => {
					return Ok(([0.0; 3], [read_size("radius") * 2.0; 3]));
				}
				Some("capsule") => {
					let width = read_size("radius") * 2.0;
					return Ok(([0.0; 3], [width, read_size("length") + width, width]));
				}
				_ => {}
			}
		}
		else if record.model.is_none() {
			return Ok(([0.0; 3], [0.0; 3]));
		}
		let source = self.read_source(record, &settings, used_source_set);
		let Some(bounds) = source.bounds else {
			return Err(format!("Scene3D: 물체 \"{}\" 의 모형에 메시가 없어 충돌의 크기를 재지 못했다. (collider 에 크기를 적는다)", read_scene_name(record.data)));
		};
		let (fit_scale, fit_translation) = read_fit(record.data, &source);
		Ok((
			std::array::from_fn(|axis| (bounds.minimum[axis] + bounds.maximum[axis]) / 2.0 * fit_scale + fit_translation[axis]),
			std::array::from_fn(|axis| (bounds.maximum[axis] - bounds.minimum[axis]) * fit_scale),
		))
	}

	//==============================================================================
	/// 상자와 공과 캡슐의 모양. (배율은 유니티의 규칙: 공은 가장 큰 축, 캡슐은 길이에 그 축과 반지름에 나머지 가운데 큰 축, 기울어진 상자는 여덟 귀의 볼록 다면체)
	//==============================================================================
	fn create_solid_recipe(&mut self, record: &SceneCollisionRecord, collider: &Value, collider_type: &str, frame: &ColliderFrame, used_source_set: &mut HashSet<String>) -> Result<ColliderRecipe, String> {
		let given_center = read_vector::<3>(collider, "center");
		let given_size = read_vector::<3>(collider, "size");
		let given_radius = read_number(collider, "radius");
		let given_height = read_number(collider, "height");
		let is_every_given = given_center.is_some() && match collider_type {
			"box" => given_size.is_some(),
			"sphere" => given_radius.is_some(),
			_ => given_radius.is_some() && given_height.is_some(),
		};
		let extents = if is_every_given { None } else { Some(self.read_extents(record, used_source_set)?) };
		let (extent_center, extent_size) = extents.unwrap_or(([0.0; 3], [0.0; 3]));
		let center = given_center.unwrap_or(extent_center);
		let place = transform_point(&frame.scale, center);
		let lengths: [f64; 3] = std::array::from_fn(|column| read_column_length(&frame.scale, column));
		if collider_type == "box" {
			let size = given_size.unwrap_or(extent_size.map(|length| length.max(MINIMUM_HALF_EXTENT * 2.0)));
			if !frame.is_sheared {
				return Ok(ColliderRecipe::Box { half_extents: std::array::from_fn(|axis| size[axis] * lengths[axis] / 2.0), center: place, rotation: IDENTITY_ROTATION });
			}
			let source = self.acquire_source(format!("corners|{:?}|{:?}", size, center), used_source_set, || {
				let positions = (0..24).map(|index| {
					let (corner, axis) = (index / 3, index % 3);
					(center[axis] + (if (corner >> axis) & 1 == 1 { 0.5 } else { -0.5 }) * size[axis]) as f32
				}).collect();
				(positions, Vec::new())
			});
			return Ok(ColliderRecipe::Vertices(VertexRecipe { is_hull: true, source, scale: frame.scale, fit_scale: 1.0, fit_translation: [0.0; 3], maximum_vertices: 8, is_double_sided: false }));
		}
		if collider_type == "sphere" {
			let radius = given_radius.unwrap_or(extent_size[0].max(extent_size[1]).max(extent_size[2]) / 2.0);
			return Ok(ColliderRecipe::Sphere { center: place, radius: radius * lengths[0].max(lengths[1]).max(lengths[2]) });
		}
		let mut axis = match read_text(collider, "axis") {
			Some("x") => 0,
			Some("z") => 2,
			_ => 1,
		};
		if read_text(collider, "axis").is_none() && extents.is_some() {
			// 가장 긴 쪽으로 눕힌다. (같으면 세로)
			for candidate in [0, 2] {
				axis = if extent_size[candidate] > extent_size[axis] { candidate } else { axis };
			}
		}
		let (first_side, second_side) = ((axis + 1) % 3, (axis + 2) % 3);
		let radius = given_radius.unwrap_or(extent_size[first_side].max(extent_size[second_side]) / 2.0);
		let height = given_height.unwrap_or(extent_size[axis]);
		let scaled_radius = radius * lengths[first_side].max(lengths[second_side]);
		let direction: [f64; 3] = std::array::from_fn(|row| frame.scale[axis * 3 + row] / lengths[axis]);
		Ok(create_capsule_recipe(place, direction, height * lengths[axis] / 2.0 - scaled_radius, scaled_radius))
	}
}

//==============================================================================
/// 꼭짓점을 쓰는 모양 짓기. (볼록 다면체와 삼각형 메시)
//==============================================================================
fn create_vertex_geometry(name: &str, recipe: &VertexRecipe) -> Result<ShapeGeometry3D, String> {
	let points: Vec<f64> = recipe.source.positions.chunks_exact(3).flat_map(|point| {
		transform_point(&recipe.scale, std::array::from_fn(|axis| f64::from(point[axis]) * recipe.fit_scale + recipe.fit_translation[axis]))
	}).collect();
	if recipe.is_hull {
		return ConvexHull3D::make_hull_from_positions(&points, recipe.maximum_vertices).map(ShapeGeometry3D::from).ok_or_else(|| {
			format!("Scene3D: 물체 \"{}\" 의 볼록 다면체를 짓지 못했다. (부피가 없거나 수가 너무 크다, 납작한 것은 triangleMesh 나 box 로 적는다)", name)
		});
	}
	let geometry = if recipe.scale[8] < 0.0 {
		// 뒤집힌 배율은 세모의 앞뒤를 바꾼다. (감는 쪽을 되돌린다)
		let mut indices = recipe.source.indices.clone();
		indices.chunks_exact_mut(3).for_each(|triangle| triangle.swap(1, 2));
		TriangleMesh3D::create(&points, &indices, recipe.is_double_sided)
	}
	else {
		TriangleMesh3D::create(&points, &recipe.source.indices, recipe.is_double_sided)
	};
	geometry.map(ShapeGeometry3D::from).ok_or_else(|| format!("Scene3D: 물체 \"{}\" 의 충돌 메시를 짓지 못했다. (쓸 수 있는 세모가 없거나 수가 너무 크다)", name))
}

//==============================================================================
/// 뿌리기의 무리들. (종류마다 심은 칸 하나가 무리 하나, 심거나 지운 칸만 다시 짓는다)
//==============================================================================
fn add_foliage_groups(record: &SceneCollisionRecord, navigation: (u8, bool), group_list: &mut Vec<ColliderGroup>) {
	let Some((data_key, data)) = &record.foliage else {
		return;
	};
	let name = read_scene_name(record.data);
	let position = read_translation(record.world_matrix.get_elements());
	let field_data = data.borrow();
	for (type_index, foliage_type) in read_foliage_types(read_group(record.data, "foliage")).iter().enumerate().take(field_data.get_type_count()) {
		let collider_value = read_group(foliage_type, "collider");
		let Some(collider) = FoliageCollider::read(collider_value) else {
			continue;
		};
		let settings = ColliderSettings::read(collider_value);
		for (cell_key, cell) in field_data.read_type_cells(type_index) {
			if cell.ids.is_empty() {
				continue;
			}
			group_list.push(ColliderGroup {
				key: format!("{}#{}#{}", name, type_index, cell_key),
				object: record.object.clone(),
				shape_key: format!("{}|{}|{}|{}|{}|{:?}", data_key, field_data.get_identity(), type_index, cell_key, cell.generation, collider),
				position,
				rotation: Quaternion::create(0.0, 0.0, 0.0, 1.0),
				settings,
				area: navigation.0,
				is_ignored: navigation.1,
				body: ColliderGroupBody::Cell { data: data.clone(), type_index, cell_key: *cell_key, collider },
			});
		}
	}
}

//==============================================================================
/// 종류를 적지 않은 충돌의 모양 고르기. (기본 도형은 같은 꼴, 고르지 않게 늘린 공과 캡슐과 원기둥은 볼록 다면체, 모형과 그 밖의 도형은 메시)
//==============================================================================
fn choose_type(data: &Value, frame: &ColliderFrame) -> &'static str {
	let Some(mesh) = read_given(data, "mesh") else {
		return "triangleMesh";
	};
	let [x, y, z]: [f64; 3] = std::array::from_fn(|column| read_column_length(&frame.scale, column));
	let is_near = |first: f64, second: f64| (first - second).abs() <= UNIFORM_TOLERANCE * first.max(second);
	match read_text(mesh, "type").unwrap_or("box") {
		"box" | "roundedBox" => "box",
		"sphere" if !frame.is_sheared && is_near(x, y) && is_near(x, z) && is_near(y, z) => "sphere",
		"capsule" if !frame.is_sheared && is_near(x, z) => "capsule",
		"sphere" | "capsule" | "cylinder" => "convexHull",
		_ => "triangleMesh",
	}
}

//==============================================================================
/// 물체의 fit. (모형 좌표에서 물체 좌표로, 배율과 옮김)
//==============================================================================
fn read_fit(data: &Value, source: &ColliderSource) -> (f64, [f64; 3]) {
	match (read_given(data, "fit"), &source.bounds) {
		(Some(fit), Some(bounds)) => {
			let (scale, translation) = read_fit_transform(bounds, read_number(fit, "size").unwrap_or(1.0), read_text(fit, "axis") == Some("height"));
			(scale, translation.map(|value| value + 0.0))
		}
		_ => (1.0, [0.0; 3]),
	}
}
