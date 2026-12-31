//==============================================================================
//! 뿌리기 그리기. (vanilla.js graphics3d/foliage3d.js 의 Foliage3D, FoliageData 의 나무, 풀, 바위를 칸 단위로 골라 종류와 단계마다 인스턴스 그리기 한 번으로, 유니티 Terrain 의 나무와 디테일, 언리얼 Foliage 자리)
//! - 고르기: 칸마다 절두체와 단계의 거리로 거른다. 심은 것 하나하나는 정점 셰이더가 거리로 단계를 고르고 바람을 준다. 매 프레임 CPU 가 심은 것마다 돌지 않는다.
//! - 올리기: 보이는 칸의 목록이나 칸의 내용이 바뀐 단계만, 바뀐 칸부터 뒤로 다시 올린다. 카메라가 멈춰 있으면 아무것도 올리지 않는다.
//! - 단계: set_type_levels 가 종류의 단계마다 메시와 재질을 준다. 거리는 FoliageData 의 단계 end_distance 이고 엔진 전역 LOD 배율(Engine::set_lod_bias)이 곱해진다.
//!   단계 사이와 끝 거리에서는 fade_ratio 만큼의 폭에서 엇갈린 디더로 바뀐다. (LodGroup 의 교차 페이드와 같은 디더, 그림자와 선의 판도 같이)
//! - 밀도 배율: is_density_scaled 를 켠 종류는 엔진 전역 밀도 배율(Engine::set_foliage_density_scale)만큼만 올려 그린다. 빠지는 것은 심은 자리로 정해져 카메라가 움직여도 같다.
//! - 그림자: 종류의 shadow_distance 안의 것만, 화면 밖의 칸도 드리운다. 그리기 줄에는 그림자만 드리우는 항목으로 따로 담는다. (is_shadow_only)
//! - 점광: 장면의 점광과 스포트라이트가 여덟보다 많으면 칸마다 그 칸에 닿는 센 여덟을 고른다. 그리기 수는 늘지 않는다. (LightEnvironment 의 설명)
//!   한 칸에 닿는 빛이 여덟보다 많으면 FoliageData 의 cell_size 를 줄인다.
//! - 재질: LitMaterial, UnlitMaterial, 툰 재질을 모두 받는다. 부분마다의 꼴은 DrawQueue3D::add_mesh 와 같다. (바깥선, 알파 시험, 양면, 스텐실) 심은 것의 틴트는 바탕색에 곱한다.
//! - 바람: set_wind 로 방향과 세기와 빠르기를 준다. 종류의 wind_influence 를 곱하고, 바람이 없거나 0 인 종류는 셈이 셰이더에 없다.
//! - 자리: 심은 것의 자리는 set_position 이 정한 원점에서 잰다. Terrain3D::set_position 과 같은 값을 주면 지형 자료의 좌표로 심은 것이 지형 위에 놓인다.
//! - 칸은 update 에 준 카메라로 고른다. 반사 프로브나 거울처럼 다른 카메라로 그리는 것에는 그 칸만 보인다.
//! - 원본과 다른 것: GL 컨텍스트와 렌더러를 함수마다 받는다. 메시와 재질은 Rc 로 나눠 쥔다. (메시는 부른 쪽이 지운다) 부분은 구조체(FoliagePart)이고 원본의 material 칸은 툰 재질(material)과 셰이더를 든 재질(mesh_material)로 나뉜다.
//==============================================================================
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::base::matrix4::Matrix4;
use crate::base::trigonometry::hypot_list;
use crate::base::vector3::Vector3;
use crate::core::engine::Engine;
use crate::core::glcontext::GlContext;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::drawqueue3d::DrawQueue3D;
use crate::graphics3d::foliagedata::{read_density_threshold, read_foliage_rotation, FoliageCell, FoliageData, FoliageType, FOLIAGE_VALUE_COUNT};
use crate::graphics3d::materialbase::MeshMaterial;
use crate::graphics3d::pointlightlist::{PointLightCell, PointLightCells};
use crate::graphics3d::renderer3d::{extract_frustum_planes, InstanceLayout3D, Renderer3D, ToonInstanceBounds, ToonInstanceBuffer, ToonMesh};
use crate::graphics3d::skinnedmodel::{MeshDescription, SkinnedModel};
use crate::graphics3d::skinnedmodelmesh::encode_vertex_colors;
use crate::graphics3d::toon::meshbuilder::MeshBuilder;
use crate::graphics3d::toon::toonmaterial::{ToonBufferUsage, ToonMaterial};
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer};

/// 인스턴스 하나의 어트리뷰트. (FoliageData 의 심은 것 하나의 값 그대로라 칸째 베껴 올린다)
const FOLIAGE_ATTRIBUTES: [(&str, usize); 3] = [("instancePlacement", 4), ("instanceTurn", 4), ("instanceTint", 4)];
/// 유니폼 값의 수. (바람이 없을 때, vec4 단위)
const PLAIN_VECTOR_COUNT: usize = 2;
/// 유니폼 값의 수. (바람이 있을 때, vec4 단위)
const WIND_VECTOR_COUNT: usize = 4;
/// 버퍼의 가장 작은 인스턴스 수.
const MINIMUM_CAPACITY: usize = 64;
/// 버퍼를 늘릴 때의 여유.
const CAPACITY_MARGIN: f64 = 1.25;
/// 그림자를 고르는 눈 자리를 끊는 칸. (그림자 거리의 이만큼마다, 카메라가 조금 움직일 때 구운 그림자를 다시 굽지 않게)
const SHADOW_EYE_STEP_COUNT: f64 = 64.0;
/// 바람의 물결의 빠르기. (돌풍, 좌우 흔들림, 잔떨림 둘, 초마다 라디안)
const WIND_RATES: [f64; 4] = [1.0, 1.7, 2.3, 4.1];

/// 바람의 셈. (compose_matrix_chunk 가 바람이 있을 때만 넣는다)
const WIND_GLSL: &str = "	float windHeight = max(localPosition.y, 0.0) * instanceTurn.w;
	float windRatio = clamp(localPosition.y * instanceValues[2].w, 0.0, 1.0);
	float windPhase = dot(placement.xz, instanceValues[2].xy) * 0.25;
	float windOffset = dot(placement.xz, vec2(1.7, 2.3));
	float windAlong = 0.35 + 0.45 * (0.5 + 0.5 * sin(instanceValues[3].x - windPhase)) + 0.14 * sin(instanceValues[3].z + windOffset) + 0.06 * sin(instanceValues[3].w + windOffset * 1.3 + localPosition.x * 2.0);
	float windAcross = 0.18 * sin(instanceValues[3].y + windOffset * 0.7);
	float windReach = min(windHeight * windRatio * instanceValues[2].z, windHeight * 0.9);
	vec2 windShift = (instanceValues[2].xy * windAlong + vec2(-instanceValues[2].y, instanceValues[2].x) * windAcross) * windReach;
	placement += vec3(windShift.x, sqrt(max(windHeight * windHeight - dot(windShift, windShift), 0.0)) - windHeight, windShift.y);
";

/// 자리와 교차 페이드의 셈. (바람의 셈 앞)
const FADE_GLSL: &str = "mat4 readInstanceMatrix(mat4 objectMatrix, vec3 localPosition) {
	vec3 placement = instancePlacement.xyz;
	float eyeDistance = distance(placement, instanceValues[0].xyz) * instanceValues[0].w;
	vec4 fadeRange = instanceValues[1];
	float outgoing = clamp((fadeRange.z - eyeDistance) / max(fadeRange.w, 0.0001), 0.0, 1.0);
	float incoming = fadeRange.x > 0.0 ? clamp((fadeRange.x - eyeDistance) / max(fadeRange.y, 0.0001), 0.0, 1.0) : 0.0;
	instanceFade = incoming > 0.0 ? -incoming : outgoing;
";

/// 돌림과 배율로 행렬을 짓는 셈. (바람의 셈 뒤)
const TURN_GLSL: &str = "	if (outgoing <= 0.0 || incoming >= 1.0) {
		placement.y -= 1000000.0;
	}
	vec3 turn = instanceTurn.xyz;
	float turnW = sqrt(max(1.0 - dot(turn, turn), 0.0));
	vec3 doubled = turn * 2.0;
	vec3 squared = turn * doubled;
	float xy = turn.x * doubled.y;
	float xz = turn.x * doubled.z;
	float yz = turn.y * doubled.z;
	vec3 turnedW = turnW * doubled;
	float widthScale = instancePlacement.w;
	return mat4(
		vec4(vec3(1.0 - squared.y - squared.z, xy + turnedW.z, xz - turnedW.y) * widthScale, 0.0),
		vec4(vec3(xy - turnedW.z, 1.0 - squared.x - squared.z, yz + turnedW.x) * instanceTurn.w, 0.0),
		vec4(vec3(xz + turnedW.y, yz - turnedW.x, 1.0 - squared.x - squared.y) * widthScale, 0.0),
		vec4(objectMatrix[3].xyz + placement, 1.0)
	);
}
";

//==============================================================================
/// 심은 것 하나의 모형 행렬을 짓는 정점 조각. (insert_instance_matrix 머리말의 꼴, 원본과 글이 같다)
/// - instanceValues: [0] 눈의 자리와 거리 배율, [1] (시작 거리, 시작 폭, 끝 거리, 끝 폭), [2] (바람의 방향 x, z, 세기, 1 / 메시 높이), [3] 물결 넷의 위상.
/// - 교차 페이드: 끝 폭 안에서는 1 에서 0 으로 사라지고(instanceFade 양수), 시작 폭 안에서는 앞 단계와 엇갈린 화소로 나타난다. (음수, LodGroup 의 lodFade 와 같은 디더)
///   다 사라진 것은 화면 밖 아주 아래로 옮긴다. (화소를 그리지 않는다)
/// - 바람: 뿌리(메시의 y 0)는 그대로 두고 높이의 제곱에 비례해 눕힌다. 누운 만큼 아래로 내려 길이가 늘지 않는다. 위상은 심은 자리로 어긋나 물결이 들판을 지난다.
//==============================================================================
fn compose_matrix_chunk(is_windy: bool) -> String {
	format!("uniform highp vec4 instanceValues[{}];\n{}{}{}", if is_windy { WIND_VECTOR_COUNT } else { PLAIN_VECTOR_COUNT }, FADE_GLSL, if is_windy { WIND_GLSL } else { "" }, TURN_GLSL)
}

//==============================================================================
/// 인스턴스 꼴 반환. (바람 없음, 있음 둘, 처음 쓸 때 짓고 모든 Foliage3D 가 같이 써서 프로그램을 나눠 쓴다)
//==============================================================================
fn read_foliage_layout(is_windy: bool) -> &'static InstanceLayout3D {
	static FOLIAGE_LAYOUTS: [OnceLock<InstanceLayout3D>; 2] = [OnceLock::new(), OnceLock::new()];
	FOLIAGE_LAYOUTS[usize::from(is_windy)].get_or_init(|| InstanceLayout3D::new_with_matrix_chunk(&FOLIAGE_ATTRIBUTES, compose_matrix_chunk(is_windy)).expect("foliage instance layout"))
}

//==============================================================================
/// 칸의 상자를 넓힌 것이 절두체에 닿는지. (면마다 가장 안쪽 모서리)
//==============================================================================
fn is_cell_in_frustum(planes: &[[f64; 4]; 6], cell: &FoliageCell, margin: f64) -> bool {
	planes.iter().all(|plane| {
		let mut distance = plane[3];
		for axis in 0..3 {
			distance += plane[axis] * if plane[axis] >= 0.0 { cell.maximum[axis] + margin } else { cell.minimum[axis] - margin };
		}
		distance >= 0.0
	})
}

//==============================================================================
/// 자리와 칸의 상자 사이의 가장 가까운 거리와 가장 먼 거리.
//==============================================================================
fn read_cell_distances(point: [f64; 3], cell: &FoliageCell) -> (f64, f64) {
	let mut nearest = 0.0;
	let mut farthest = 0.0;
	for axis in 0..3 {
		let below = cell.minimum[axis] - point[axis];
		let above = point[axis] - cell.maximum[axis];
		let near = below.max(above).max(0.0);
		let far = (-below).max(-above);
		nearest += near * near;
		farthest += far * far;
	}
	(f64::sqrt(nearest), f64::sqrt(farthest))
}

//==============================================================================
/// 칸들의 경계. (심은 자리들의 상자를 두른 구와 가장 큰 배율)
//==============================================================================
fn read_cell_bounds<'c>(cells: impl Iterator<Item = &'c FoliageCell>) -> ToonInstanceBounds {
	let mut minimum = [f64::INFINITY; 3];
	let mut maximum = [f64::NEG_INFINITY; 3];
	let mut scale = 0.0f64;
	for cell in cells {
		for axis in 0..3 {
			minimum[axis] = minimum[axis].min(cell.minimum[axis]);
			maximum[axis] = maximum[axis].max(cell.maximum[axis]);
		}
		scale = scale.max(cell.maximum_scale);
	}
	let radius = hypot_list(&[maximum[0] - minimum[0], maximum[1] - minimum[1], maximum[2] - minimum[2]]) * 0.5;
	ToonInstanceBounds { center: std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5), radius, scale }
}

//==============================================================================
/// 심은 것 하나의 모형 행렬. (심은 좌표, 정점 조각과 같은 셈)
//==============================================================================
fn create_instance_matrix(values: &[f32]) -> Matrix4 {
	let [x, y, z, w] = read_foliage_rotation(values);
	let width = f64::from(values[3]);
	let height = f64::from(values[7]);
	let mut matrix = Matrix4::create_identity();
	matrix.elements = [
		((1.0 - 2.0 * (y * y + z * z)) * width) as f32, (2.0 * (x * y + z * w) * width) as f32, (2.0 * (x * z - y * w) * width) as f32, 0.0,
		(2.0 * (x * y - z * w) * height) as f32, ((1.0 - 2.0 * (x * x + z * z)) * height) as f32, (2.0 * (y * z + x * w) * height) as f32, 0.0,
		(2.0 * (x * z + y * w) * width) as f32, (2.0 * (y * z - x * w) * width) as f32, ((1.0 - 2.0 * (x * x + y * y)) * width) as f32, 0.0,
		values[0], values[1], values[2], 1.0,
	];
	matrix
}

//==============================================================================
/// 메시 서술의 꼭짓점을 지금 자세로 굳히기. (정점 셰이더의 스키닝과 같은 셈)
///
/// # 돌려줌
/// 굳힌 자리와 노멀.
//==============================================================================
pub(crate) fn bake_vertices(description: &MeshDescription, joint_matrix_array: &[f32]) -> (Vec<f64>, Vec<f64>) {
	let mut positions = description.positions.clone();
	let mut normals = description.normals.clone().filter(|normals| normals.len() == positions.len()).unwrap_or_else(|| SkinnedModel::generate_smooth_normals(&description.positions, description.indices.as_ref()));
	let vertex_count = positions.len() / 3;
	if joint_matrix_array.is_empty() || description.joints.len() < vertex_count * 4 || description.weights.len() < vertex_count * 4 {
		return (positions, normals);
	}
	for vertex_index in 0..vertex_count {
		// 왼쪽 위 3x3 과 옮김. (열 차례)
		let mut matrix = [0.0f64; 12];
		for influence in 0..4 {
			let weight = description.weights[vertex_index * 4 + influence];
			let joint_offset = usize::from(description.joints[vertex_index * 4 + influence]) * 16;
			let Some(joint_matrix) = joint_matrix_array.get(joint_offset..joint_offset + 16).filter(|_| weight != 0.0) else {
				continue;
			};
			for column in 0..4 {
				for row in 0..3 {
					matrix[column * 3 + row] += f64::from(joint_matrix[column * 4 + row]) * weight;
				}
			}
		}
		let offset = vertex_index * 3;
		let position = [positions[offset], positions[offset + 1], positions[offset + 2]];
		let normal = [normals[offset], normals[offset + 1], normals[offset + 2]];
		// 노멀은 여인수 행렬로. (역의 전치에 행렬식을 곱한 것, 뒤집는 행렬이면 부호가 바뀌니 행렬식의 부호를 곱한다)
		let cofactors = [
			matrix[4] * matrix[8] - matrix[5] * matrix[7], matrix[5] * matrix[6] - matrix[3] * matrix[8], matrix[3] * matrix[7] - matrix[4] * matrix[6],
			matrix[7] * matrix[2] - matrix[8] * matrix[1], matrix[8] * matrix[0] - matrix[6] * matrix[2], matrix[6] * matrix[1] - matrix[7] * matrix[0],
			matrix[1] * matrix[5] - matrix[2] * matrix[4], matrix[2] * matrix[3] - matrix[0] * matrix[5], matrix[0] * matrix[4] - matrix[1] * matrix[3],
		];
		let sign = if matrix[0] * cofactors[0] + matrix[1] * cofactors[1] + matrix[2] * cofactors[2] < 0.0 { -1.0 } else { 1.0 };
		let turned: [f64; 3] = std::array::from_fn(|row| (cofactors[row] * normal[0] + cofactors[3 + row] * normal[1] + cofactors[6 + row] * normal[2]) * sign);
		let turned_length = (turned[0] * turned[0] + turned[1] * turned[1] + turned[2] * turned[2]).sqrt();
		for row in 0..3 {
			positions[offset + row] = matrix[row] * position[0] + matrix[3 + row] * position[1] + matrix[6 + row] * position[2] + matrix[9 + row];
			normals[offset + row] = if turned_length > 0.0 { turned[row] / turned_length } else { normal[row] };
		}
	}
	(positions, normals)
}

//==============================================================================
/// 메시 서술의 세모 번호. (번호가 없으면 꼭짓점 차례)
//==============================================================================
pub(crate) fn read_triangle_indices(description: &MeshDescription) -> Vec<u32> {
	match &description.indices {
		Some(indices) => {
			(0..indices.len()).map(|position| indices.get(position) as u32).collect()
		}
		None => {
			(0..(description.positions.len() / 3) as u32).collect()
		}
	}
}

//==============================================================================
/// 단계 하나의 부분. (줄기와 잎처럼 재질이 다른 메시마다 하나, 부분마다 그리기 한 번이다)
/// - 메시의 y 0 이 뿌리다. (바람이 그 위를 눕힌다)
///
/// # 예제
/// 그림자를 드리우지 않는 풀
/// ```rust
/// use std::rc::Rc;
/// use vanilla::{FoliagePart, LitMaterial, ToonMesh};
///
/// fn create_grass_part(mesh: Rc<ToonMesh>, material: Rc<LitMaterial>) -> FoliagePart {
/// 	let mut part = FoliagePart::new(mesh);
/// 	part.mesh_material = Some(material);
/// 	part.options.casts_shadow = false;
/// 	part
/// }
/// ```
//==============================================================================
#[derive(Clone)]
#[non_exhaustive]
pub struct FoliagePart {
	/// 그릴 메시. (부른 쪽이 지운다)
	pub mesh: Rc<ToonMesh>,
	/// 셰이더를 든 재질. (LitMaterial, UnlitMaterial 같은 것, None 이면 툰)
	pub mesh_material: Option<Rc<dyn MeshMaterial>>,
	/// 툰 재질. (mesh_material 이 None 일 때, 둘 다 None 이면 툰 기본 재질)
	pub material: Option<Rc<ToonMaterial>>,
	/// 그리기 꼴. (DrawQueue3D::add_mesh 와 같다, casts_shadow 가 false 면 그림자를 드리우지 않는다, 재질 칸은 위의 둘이 먼저다)
	pub options: ToonDrawOptions<'static>,
}

impl FoliagePart {
	//==============================================================================
	/// 부분 짓기. (툰 기본 재질과 기본 꼴)
	///
	/// # 인자
	/// - `mesh`: 그릴 메시.
	///
	/// # 돌려줌
	/// 부분.
	//==============================================================================
	pub fn new(mesh: Rc<ToonMesh>) -> Self {
		FoliagePart { mesh, mesh_material: None, material: None, options: ToonDrawOptions::default() }
	}
}

//==============================================================================
/// 바람. (Foliage3D::set_wind 가 읽는다)
///
/// # 예제
/// 약한 옆바람
/// ```rust
/// use vanilla::FoliageWind;
///
/// let mut wind = FoliageWind::default();
/// wind.direction = std::f64::consts::FRAC_PI_2;
/// wind.strength = 0.15;
/// assert_eq!(wind.speed, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageWind {
	/// 부는 쪽의 각도. (라디안, 0 이면 +x 이고 늘면 +z 쪽, 기본 0)
	pub direction: f64,
	/// 끝이 눕는 정도. (1 이면 키만큼, 1 까지, 0 이하면 바람이 없다, 기본 0.3)
	pub strength: f64,
	/// 물결의 빠르기. (기본 1)
	pub speed: f64,
}

impl Default for FoliageWind {
	//==============================================================================
	/// 기본값.
	//==============================================================================
	fn default() -> Self {
		FoliageWind { direction: 0.0, strength: 0.3, speed: 1.0 }
	}
}

//==============================================================================
/// 마지막 update 의 통계.
///
/// # 예제
/// 그릴 것이 없을 때
/// ```rust
/// use vanilla::Foliage3D;
///
/// let statistics = Foliage3D::new().get_statistics();
/// assert_eq!((statistics.instance_count, statistics.draw_count), (0, 0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FoliageStatistics {
	/// 화면에 담은 심은 것의 수. (단계 사이에 걸친 칸은 두 단계에서 센다)
	pub instance_count: usize,
	/// 그림자에 담은 심은 것의 수.
	pub shadow_instance_count: usize,
	/// 그리기 수. (부분마다 하나, 그림자까지)
	pub draw_count: usize,
	/// 화면에 담은 세모의 수.
	pub triangle_count: usize,
	/// 이번에 올린 심은 것의 수.
	pub uploaded_instance_count: usize,
}

//==============================================================================
/// 광선에 맞은 심은 것. (Foliage3D::raycast 의 결과)
///
/// # 예제
/// 집은 것을 지우기
/// ```rust
/// use vanilla::{FoliageChange, FoliageData, FoliageRaycastHit};
///
/// fn remove_picked(foliage_data: &mut FoliageData, hit: &FoliageRaycastHit) -> Option<FoliageChange> {
/// 	foliage_data.remove_instances(&[hit.id])
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageRaycastHit {
	/// 심은 것의 번호.
	pub id: u32,
	/// 종류 번호.
	pub type_index: usize,
	/// 경계 구에 닿는 거리. (미터, 구 안에서 시작하면 0)
	pub distance: f64,
}

//==============================================================================
/// 광선이 경계 구에 닿은 심은 것. (elements 는 심은 좌표의 모형 행렬)
//==============================================================================
pub(crate) struct FoliageRayInstance {
	pub(crate) id: u32,
	pub(crate) type_index: usize,
	pub(crate) distance: f64,
	pub(crate) elements: [f64; 16],
}

//==============================================================================
/// 단계 하나의 인스턴스 자리. (버퍼는 처음 보일 때 짓는다)
//==============================================================================
#[derive(Default)]
struct FoliageSlot {
	buffer: Option<ToonInstanceBuffer>,
	/// 올린 값의 사본. (버퍼와 같은 크기)
	scratch: Vec<f32>,
	/// 담은 칸의 열쇠와 차례 번호.
	keys: Vec<(i64, u64)>,
	count: usize,
	is_windy: bool,
	/// 바람을 더하기 전의 경계 반지름.
	placement_radius: f64,
}

impl FoliageSlot {
	//==============================================================================
	/// 담은 칸 잊기.
	//==============================================================================
	fn forget(&mut self) {
		self.keys.clear();
		self.count = 0;
	}

	//==============================================================================
	/// 고른 칸을 버퍼에 이어 담기. (앞의 프레임과 같은 앞쪽 칸은 두고 달라진 칸부터 뒤로 올린다)
	///
	/// # 인자
	/// - `cells`: 고른 칸.
	/// - `is_windy`: 바람을 넣은 꼴로 그릴지.
	/// - `wind_reach`: 배율 1 인 것이 바람에 옮겨질 수 있는 거리.
	///
	/// # 돌려줌
	/// 올린 심은 것의 수. 버퍼를 짓거나 고치지 못하면 Err.
	//==============================================================================
	fn write_cells(&mut self, gl: &GlContext, renderer: &ToonRenderer, cells: &[(i64, &FoliageCell)], is_windy: bool, wind_reach: f64) -> Result<usize, String> {
		let same_count = self.keys.iter().zip(cells).take_while(|((key, generation), (cell_key, cell))| key == cell_key && *generation == cell.generation).count();
		let first_instance: usize = cells[..same_count].iter().map(|(_, cell)| cell.ids.len()).sum();
		let count = first_instance + cells[same_count..].iter().map(|(_, cell)| cell.ids.len()).sum::<usize>();
		let is_changed = same_count < cells.len() || cells.len() != self.keys.len();
		let mut uploaded_count = 0;
		if is_changed {
			self.count = count;
			if count > first_instance {
				// 올리지 못하면 달라진 칸은 담지 않은 것으로 둔다. (다음에 다시 올린다)
				self.keys.truncate(same_count);
				uploaded_count = self.upload(gl, renderer, &cells[same_count..], first_instance).inspect_err(|_| self.count = 0)?;
			}
			self.keys.truncate(same_count);
			self.keys.extend(cells[same_count..].iter().map(|(key, cell)| (*key, cell.generation)));
		}
		let Some(buffer) = self.buffer.as_mut() else {
			return Ok(uploaded_count);
		};
		if self.is_windy != is_windy {
			self.is_windy = is_windy;
			buffer.layout = read_foliage_layout(is_windy).clone();
			buffer.generation.set(buffer.generation.get() + 1);
		}
		if is_changed && count > 0 {
			let bounds = read_cell_bounds(cells.iter().map(|(_, cell)| *cell));
			self.placement_radius = bounds.radius;
			buffer.bounds.set(Some(bounds));
		}
		if let Some(bounds) = buffer.bounds.get() {
			buffer.bounds.set(Some(ToonInstanceBounds { radius: self.placement_radius + bounds.scale * wind_reach, ..bounds }));
		}
		Ok(uploaded_count)
	}

	//==============================================================================
	/// 몸을 그릴 버퍼에 칸마다의 경계 구와 심은 수 적기. (장면의 점광이 많을 때 렌더러가 칸마다 빛을 고른다, 달라졌을 때만 다시 적는다)
	///
	/// # 인자
	/// - `cells`: 버퍼에 담은 차례의 칸.
	/// - `reach`: 배율 1 인 것이 심은 자리에서 닿는 거리. (바람에 옮겨지는 거리까지)
	//==============================================================================
	fn write_light_cells(&mut self, cells: &[(i64, &FoliageCell)], reach: f64) {
		let Some(buffer) = self.buffer.as_mut() else {
			return;
		};
		let light_cells = buffer.point_light_cells.get_or_insert_with(PointLightCells::default);
		let read_light_cell = |cell: &FoliageCell| {
			let bounds = read_cell_bounds(std::iter::once(cell));
			PointLightCell { center: bounds.center, radius: bounds.radius + bounds.scale * reach, instance_count: cell.ids.len() }
		};
		let is_same = light_cells.cell_list.len() == cells.len() && light_cells.cell_list.iter().zip(cells).all(|(light_cell, (_, cell))| *light_cell == read_light_cell(cell));
		if !is_same {
			light_cells.cell_list.clear();
			light_cells.cell_list.extend(cells.iter().map(|(_, cell)| read_light_cell(cell)));
			light_cells.generation += 1;
		}
	}

	//==============================================================================
	/// 달라진 칸부터 버퍼에 올리기. (모자라면 늘려 전부, 절반이 넘게 바뀌어도 전부, 아니면 그 구간만)
	//==============================================================================
	fn upload(&mut self, gl: &GlContext, renderer: &ToonRenderer, cells: &[(i64, &FoliageCell)], first_instance: usize) -> Result<usize, String> {
		let float_count = self.count * FOLIAGE_VALUE_COUNT;
		let is_grown = self.scratch.len() < float_count;
		if is_grown {
			let capacity = MINIMUM_CAPACITY.max((self.count as f64 * CAPACITY_MARGIN).ceil() as usize);
			self.scratch.resize(capacity * FOLIAGE_VALUE_COUNT, 0.0);
		}
		let first_float = first_instance * FOLIAGE_VALUE_COUNT;
		let mut offset = first_float;
		for (_, cell) in cells {
			self.scratch[offset..offset + cell.values.len()].copy_from_slice(&cell.values);
			offset += cell.values.len();
		}
		match &self.buffer {
			None => {
				self.buffer = Some(renderer.create_instance_buffer(gl, read_foliage_layout(self.is_windy), &self.scratch, ToonBufferUsage::Dynamic)?);
				Ok(self.count)
			}
			Some(buffer) if is_grown || first_instance * 2 < self.count => {
				renderer.update_instance_buffer(gl, buffer, &self.scratch);
				Ok(self.count)
			}
			Some(buffer) => {
				renderer.update_instance_buffer_range(gl, buffer, first_instance, &self.scratch[first_float..float_count])?;
				Ok(self.count - first_instance)
			}
		}
	}

	//==============================================================================
	/// 단계의 유니폼 값 쓰기. (달라졌으면 버퍼의 고친 횟수도 올려 구운 그림자가 안다)
	//==============================================================================
	fn write_values(&mut self, values: &[f64]) {
		let Some(buffer) = self.buffer.as_mut() else {
			return;
		};
		let is_same = buffer.uniform_values.len() == values.len() && buffer.uniform_values.iter().zip(values).all(|(written, value)| *written == *value as f32);
		if !is_same {
			buffer.uniform_values.clear();
			buffer.uniform_values.extend(values.iter().map(|value| *value as f32));
			buffer.generation.set(buffer.generation.get() + 1);
		}
	}
}

//==============================================================================
/// 종류의 단계 하나.
//==============================================================================
struct FoliageLevelSlots {
	parts: Vec<FoliagePart>,
	view: FoliageSlot,
	shadow: FoliageSlot,
}

//==============================================================================
/// 그릴 종류 하나.
//==============================================================================
struct FoliageTypeSlots {
	levels: Vec<FoliageLevelSlots>,
	/// 원점에서 메시의 가장 먼 곳까지의 거리.
	reach: f64,
	/// 가장 고운 단계의 높이.
	height: f64,
	/// 밀도 배율로 솎은 칸들. (배율이 1 이면 None)
	thinning: Option<FoliageThinning>,
}

//==============================================================================
/// 밀도 배율로 솎은 칸들. (자료나 배율이 바뀐 때만 다시 솎는다)
//==============================================================================
struct FoliageThinning {
	density_scale: f64,
	/// 솎은 때의 자료의 차례 번호.
	generation: Option<u64>,
	/// 솎은 칸. (열쇠의 차례, 솎아서 빈 칸도 든다)
	cells: BTreeMap<i64, FoliageCell>,
}

//==============================================================================
/// 프레임 하나의 보기. (심은 자리의 좌표)
//==============================================================================
struct FoliageView {
	eye: [f64; 3],
	planes: [[f64; 4]; 6],
	distance_scale: f64,
	/// 바람의 방향 x, z 와 세기.
	wind: Option<[f64; 3]>,
	/// 물결 넷의 위상.
	wind_phases: [f64; 4],
}

//==============================================================================
/// 종류가 받는 밀도 배율. (받지 않는 종류와 엔진이 없는 곳은 1)
//==============================================================================
fn read_density_scale(settings: &FoliageType) -> f64 {
	if !settings.is_density_scaled {
		return 1.0;
	}
	Engine::get_engine().map_or(1.0, |engine| engine.get_foliage_density_scale())
}

//==============================================================================
/// 칸 하나 솎기. (경계는 자료의 칸 것 그대로)
//==============================================================================
fn create_thinned_cell(cell: &FoliageCell, density_scale: f64) -> FoliageCell {
	let mut thinned_cell = FoliageCell { ids: Vec::new(), values: Vec::new(), ..*cell };
	for (index, id) in cell.ids.iter().enumerate() {
		let values = cell.read_values(index);
		if read_density_threshold(values) < density_scale {
			thinned_cell.ids.push(*id);
			thinned_cell.values.extend_from_slice(values);
		}
	}
	thinned_cell
}

impl FoliageTypeSlots {
	//==============================================================================
	/// 담은 칸 모두 잊기.
	//==============================================================================
	fn forget(&mut self) {
		for level in &mut self.levels {
			level.view.forget();
			level.shadow.forget();
		}
	}

	//==============================================================================
	/// 밀도 배율대로 솎기. (배율이 달라졌으면 담은 칸도 잊는다)
	//==============================================================================
	fn refresh_thinning(&mut self, foliage_data: &FoliageData, type_index: usize, density_scale: f64) {
		if self.thinning.as_ref().map_or(1.0, |thinning| thinning.density_scale) != density_scale {
			self.thinning = (density_scale < 1.0).then(|| FoliageThinning { density_scale, generation: None, cells: BTreeMap::new() });
			self.forget();
		}
		let Some(thinning) = self.thinning.as_mut().filter(|thinning| thinning.generation != Some(foliage_data.get_generation())) else {
			return;
		};
		thinning.generation = Some(foliage_data.get_generation());
		let mut previous_cells = std::mem::take(&mut thinning.cells);
		for (key, cell) in foliage_data.read_type_cells(type_index) {
			// 내용이 그대로인 칸은 앞에 솎은 것을 쓴다.
			let thinned_cell = previous_cells.remove(key).filter(|thinned_cell| thinned_cell.generation == cell.generation).unwrap_or_else(|| create_thinned_cell(cell, density_scale));
			thinning.cells.insert(*key, thinned_cell);
		}
	}

	//==============================================================================
	/// 종류 하나의 칸 고르고 올리기.
	///
	/// # 돌려줌
	/// 올린 심은 것의 수. 버퍼를 짓거나 고치지 못하면 Err.
	//==============================================================================
	fn update(&mut self, gl: &GlContext, renderer: &ToonRenderer, settings: Option<&FoliageType>, foliage_data: &FoliageData, type_index: usize, view: &FoliageView) -> Result<usize, String> {
		let shadow_distance = settings.map_or(0.0, |settings| settings.shadow_distance);
		let [wind_x, wind_z, wind_strength] = view.wind.unwrap_or([0.0; 3]);
		let wind_influence = settings.map_or(0.0, |settings| settings.wind_influence * wind_strength);
		let is_windy = wind_influence > 0.0;
		let shadow_step = shadow_distance / SHADOW_EYE_STEP_COUNT;
		let shadow_eye = if shadow_step > 0.0 { view.eye.map(|value| (value / shadow_step + 0.5).floor() * shadow_step) } else { view.eye };
		let mut uploaded_count = 0;
		if let Some(settings) = settings {
			self.refresh_thinning(foliage_data, type_index, read_density_scale(settings));
		}
		let thinning = self.thinning.take(); // 올리지 못하고 나가면 다음에 새로 솎아 모두 올린다.
		for level_index in 0..self.levels.len() {
			let level = &mut self.levels[level_index];
			let Some(settings) = settings.filter(|settings| level_index < settings.levels.len() && !level.parts.is_empty()) else {
				level.view.forget();
				level.shadow.forget();
				continue;
			};
			let start_distance = if level_index > 0 { settings.levels[level_index - 1].end_distance } else { 0.0 };
			let start_width = start_distance * settings.fade_ratio;
			let end_distance = settings.levels[level_index].end_distance;
			let shadow_end_distance = end_distance.min(shadow_distance);
			let is_shadowed = shadow_end_distance > start_distance - start_width && shadow_end_distance > 0.0 && level.parts.iter().any(|part| part.options.casts_shadow);
			let mut view_cells: Vec<(i64, &FoliageCell)> = Vec::new();
			let mut shadow_cells: Vec<(i64, &FoliageCell)> = Vec::new();
			let cells = thinning.as_ref().map_or_else(|| foliage_data.read_type_cells(type_index), |thinning| &thinning.cells);
			for (key, cell) in cells.iter().filter(|(_, cell)| !cell.ids.is_empty()) {
				let is_in_range = |eye: [f64; 3], end_distance: f64| {
					let (nearest, farthest) = read_cell_distances(eye, cell);
					nearest * view.distance_scale < end_distance && farthest * view.distance_scale > start_distance - start_width
				};
				if is_in_range(view.eye, end_distance) && is_cell_in_frustum(&view.planes, cell, self.reach * cell.maximum_scale * (1.0 + wind_influence)) {
					view_cells.push((*key, cell));
				}
				if is_shadowed && is_in_range(shadow_eye, shadow_end_distance) {
					shadow_cells.push((*key, cell));
				}
			}
			for (slot, cells, eye, end_distance) in [(&mut level.view, &view_cells, view.eye, end_distance), (&mut level.shadow, &shadow_cells, shadow_eye, shadow_end_distance)] {
				uploaded_count += slot.write_cells(gl, renderer, cells, is_windy, self.reach * wind_influence)?;
				let phases = view.wind_phases;
				let values = [
					eye[0], eye[1], eye[2], view.distance_scale,
					start_distance, start_width, end_distance, end_distance * settings.fade_ratio,
					wind_x, wind_z, wind_influence, 1.0 / self.height,
					phases[0], phases[1], phases[2], phases[3],
				];
				slot.write_values(&values[..if is_windy { WIND_VECTOR_COUNT } else { PLAIN_VECTOR_COUNT } * 4]);
			}
			level.view.write_light_cells(&view_cells, self.reach + self.reach * wind_influence);
		}
		self.thinning = thinning;
		Ok(uploaded_count)
	}

	//==============================================================================
	/// 버퍼 지우기.
	//==============================================================================
	fn destroy(self, gl: &GlContext) {
		for level in self.levels {
			for buffer in [level.view.buffer, level.shadow.buffer].into_iter().flatten() {
				Renderer3D::delete_instance_buffer_objects(gl, buffer);
			}
		}
	}
}

//==============================================================================
/// 뿌리기 그리기. (모듈 머리말)
///
/// # 예제
/// 지형 없이 땅 하나에 풀 뿌리기
/// ```rust,no_run
/// use std::rc::Rc;
/// use vanilla::{create_grass_tuft_arrays, Camera3D, DrawQueue3D, Foliage3D, FoliageBrush, FoliageData, FoliageLevel, FoliagePart, FoliageSurfacePoint, FoliageType, FoliageWind, GrassTuftOptions, LitMaterial, LitMaterialOptions, ToonRenderer, Vector3};
///
/// fn draw_grass(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, camera: &Camera3D) -> Result<(), String> {
/// 	let mut foliage_data = FoliageData::create(16.0).ok_or("cell size")?;
/// 	let mut grass = FoliageType::new("Grass");
/// 	grass.levels = vec![FoliageLevel::new("", 40.0)];
/// 	grass.density = 4.0;
/// 	grass.wind_influence = 1.0;
/// 	let grass_index = foliage_data.add_type(&grass).ok_or("grass type")?;
/// 	foliage_data.scatter(grass_index, &FoliageBrush::new(0.0, 0.0, 10.0), &|_: f64, _: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::up())));
/// 	let mesh = Rc::new(renderer.create_mesh(gl, &create_grass_tuft_arrays(&GrassTuftOptions::default())).ok_or("grass mesh")?);
/// 	let mut part = FoliagePart::new(mesh);
/// 	part.mesh_material = Some(Rc::new(LitMaterial::new_with_options(LitMaterialOptions::default())));
/// 	let mut foliage = Foliage3D::new();
/// 	foliage.set_type_levels(gl, grass_index, Some(vec![vec![part]]));
/// 	foliage.set_wind(Some(FoliageWind::default()));
/// 	foliage.update(gl, renderer, &foliage_data, camera)?;
/// 	let mut draw_queue = DrawQueue3D::new();
/// 	foliage.add_to_draw_queue(&mut draw_queue);
/// 	draw_queue.draw(gl, renderer, camera);
/// 	drop(draw_queue);
/// 	foliage.destroy(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Default)]
pub struct Foliage3D {
	/// 종류마다의 단계. (단계를 주지 않은 종류는 None)
	type_list: Vec<Option<FoliageTypeSlots>>,
	/// 심은 자리의 원점.
	position: [f64; 3],
	/// 바람의 방향 x, z 와 세기와 빠르기.
	wind: Option<[f64; 4]>,
	/// set_time 이 준 시각. (None 이면 엔진의 시각)
	time: Option<f64>,
	/// 마지막으로 읽은 자료의 번호.
	data_identity: Option<u64>,
	uploaded_instance_count: usize,
}

impl Foliage3D {
	//==============================================================================
	/// 생성. (종류의 메시는 set_type_levels 로 준다)
	///
	/// # 돌려줌
	/// 빈 뿌리기 그리기.
	//==============================================================================
	pub fn new() -> Self {
		Foliage3D::default()
	}

	//==============================================================================
	/// 종류의 단계마다 그릴 메시 정하기. (자료의 단계와 같은 차례, 모자란 단계는 그리지 않는다)
	/// - 단계 하나는 부분의 배열이다. (줄기와 잎처럼 재질이 다른 메시들) 부분마다 그리기 한 번이다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (앞서 준 단계의 버퍼를 지운다)
	/// - `type_index`: 종류 번호. (FOLIAGE_MAXIMUM_TYPES 이상이면 아무것도 하지 않는다)
	/// - `levels`: 단계마다 부분의 배열. (None 이면 그 종류를 그리지 않는다)
	///
	/// # 예제
	/// 가까운 바위와 먼 바위
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Foliage3D, FoliagePart, ToonMesh};
	///
	/// fn set_rock_levels(gl: &vanilla::GlContext, foliage: &mut Foliage3D, near_mesh: Rc<ToonMesh>, far_mesh: Rc<ToonMesh>) {
	/// 	foliage.set_type_levels(gl, 0, Some(vec![vec![FoliagePart::new(near_mesh)], vec![FoliagePart::new(far_mesh)]]));
	/// }
	/// ```
	//==============================================================================
	pub fn set_type_levels(&mut self, gl: &GlContext, type_index: usize, levels: Option<Vec<Vec<FoliagePart>>>) {
		if type_index >= crate::graphics3d::foliagedata::FOLIAGE_MAXIMUM_TYPES {
			return;
		}
		if self.type_list.len() <= type_index {
			self.type_list.resize_with(type_index + 1, || None);
		}
		if let Some(previous_type) = self.type_list[type_index].take() {
			previous_type.destroy(gl);
		}
		let Some(levels) = levels else {
			return;
		};
		let mut reach = 0.0f64;
		let mut height = 0.0001f64;
		for (level_index, parts) in levels.iter().enumerate() {
			for part in parts {
				let (center, radius) = part.mesh.get_bounding_sphere();
				reach = reach.max(hypot_list(&center) + radius);
				if level_index == 0 {
					height = height.max(center[1] + radius);
				}
			}
		}
		let levels = levels.into_iter().map(|parts| FoliageLevelSlots { parts, view: FoliageSlot::default(), shadow: FoliageSlot::default() }).collect();
		self.type_list[type_index] = Some(FoliageTypeSlots { levels, reach, height, thinning: None });
	}

	//==============================================================================
	/// 심은 자리의 원점 바꾸기.
	///
	/// # 인자
	/// - `x`, `y`, `z`: 월드 자리.
	//==============================================================================
	pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
		self.position = [x, y, z];
	}

	//==============================================================================
	/// 심은 자리의 원점 반환.
	///
	/// # 돌려줌
	/// 월드 자리.
	//==============================================================================
	pub fn get_position(&self) -> Vector3 {
		Vector3::create(self.position[0], self.position[1], self.position[2])
	}

	//==============================================================================
	/// 바람 바꾸기.
	///
	/// # 인자
	/// - `wind`: 바람. (None 이거나 세기가 0 이하면 바람이 없다)
	//==============================================================================
	pub fn set_wind(&mut self, wind: Option<FoliageWind>) {
		self.wind = wind.and_then(|wind| {
			let defaults = FoliageWind::default();
			let read_number = |value: f64, default_value: f64| if value.is_finite() { value } else { default_value };
			let strength = read_number(wind.strength, defaults.strength).min(1.0);
			let direction = read_number(wind.direction, defaults.direction);
			(strength > 0.0).then(|| [crate::base::trigonometry::cos(direction), crate::base::trigonometry::sin(direction), strength, read_number(wind.speed, defaults.speed)])
		});
	}

	//==============================================================================
	/// 바람의 시각 바꾸기. (주지 않으면 엔진의 시각)
	///
	/// # 인자
	/// - `time`: 초. (None 이면 다시 엔진의 시각)
	//==============================================================================
	pub fn set_time(&mut self, time: Option<f64>) {
		self.time = time;
	}

	//==============================================================================
	/// 이번 프레임에 그릴 칸 고르고 올리기. (프레임마다 한 번, add_to_draw_queue 앞에)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러.
	/// - `foliage_data`: 뿌리기 자료.
	/// - `camera`: 주 카메라. (그림자의 거리도 이 카메라로 잰다)
	///
	/// # 돌려줌
	/// 버퍼를 짓거나 고치지 못하면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn update(&mut self, gl: &GlContext, renderer: &ToonRenderer, foliage_data: &FoliageData, camera: &Camera3D) -> Result<(), String> {
		let engine = Engine::get_engine();
		let distance_scale = 1.0 / engine.as_ref().map_or(1.0, |engine| engine.get_lod_bias()).max(0.0001);
		let time = self.time.unwrap_or_else(|| engine.as_ref().map_or(0.0, |engine| engine.get_time_manager().get_time()));
		let eye_position = camera.get_eye_position();
		let position = self.position;
		// 심은 자리의 좌표로 옮긴 절두체.
		let planes = extract_frustum_planes(&camera.get_view_projection_matrix()).map(|plane| [plane[0], plane[1], plane[2], plane[3] + plane[0] * position[0] + plane[1] * position[1] + plane[2] * position[2]]);
		if self.data_identity != Some(foliage_data.get_identity()) {
			self.data_identity = Some(foliage_data.get_identity());
			for foliage_type in self.type_list.iter_mut().flatten() {
				foliage_type.thinning = None;
				foliage_type.forget();
			}
		}
		let view = FoliageView {
			eye: [eye_position.x - position[0], eye_position.y - position[1], eye_position.z - position[2]],
			planes,
			distance_scale,
			wind: self.wind.map(|wind| [wind[0], wind[1], wind[2]]),
			wind_phases: WIND_RATES.map(|rate| Some(self.wind.map_or(0.0, |wind| (time * wind[3] * rate) % std::f64::consts::TAU)).filter(|phase| phase.is_finite()).unwrap_or(0.0)),
		};
		self.uploaded_instance_count = 0;
		for (type_index, foliage_type) in self.type_list.iter_mut().enumerate() {
			if let Some(foliage_type) = foliage_type {
				self.uploaded_instance_count += foliage_type.update(gl, renderer, foliage_data.get_type(type_index), foliage_data, type_index, &view)?;
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 그리기 줄에 담기. (update 가 고른 것, 종류와 단계와 부분마다 하나, 그림자는 따로 하나)
	///
	/// # 인자
	/// - `draw_queue`: 그리기 줄. (clear 뒤)
	//==============================================================================
	pub fn add_to_draw_queue<'a>(&'a self, draw_queue: &mut DrawQueue3D<'a>) {
		for level in self.type_list.iter().flatten().flat_map(|foliage_type| foliage_type.levels.iter()) {
			for part in &level.parts {
				let options = ToonDrawOptions {
					mesh_material: part.mesh_material.as_deref().or(part.options.mesh_material),
					material: part.material.as_deref().or(part.options.material),
					world_offset: Some(self.position),
					..part.options
				};
				if let Some(buffer) = level.view.buffer.as_ref().filter(|_| level.view.count > 0) {
					if let Some(light_cells) = &buffer.point_light_cells {
						light_cells.offset.set(self.position);
					}
					draw_queue.add_mesh_instance_buffer(&part.mesh, buffer, level.view.count, ToonDrawOptions { casts_shadow: false, ..options });
				}
				if let Some(buffer) = level.shadow.buffer.as_ref().filter(|_| level.shadow.count > 0 && part.options.casts_shadow) {
					draw_queue.add_mesh_instance_buffer(&part.mesh, buffer, level.shadow.count, ToonDrawOptions { is_shadow_only: true, ..options });
				}
			}
		}
	}

	//==============================================================================
	/// 마지막 update 의 통계.
	///
	/// # 돌려줌
	/// 화면과 그림자에 담은 수, 그리기 수, 화면의 세모 수, 이번에 올린 수.
	//==============================================================================
	pub fn get_statistics(&self) -> FoliageStatistics {
		let mut statistics = FoliageStatistics { uploaded_instance_count: self.uploaded_instance_count, ..FoliageStatistics::default() };
		for level in self.type_list.iter().flatten().flat_map(|foliage_type| foliage_type.levels.iter()) {
			statistics.instance_count += level.view.count;
			statistics.shadow_instance_count += level.shadow.count;
			statistics.draw_count += if level.view.count > 0 { level.parts.len() } else { 0 };
			statistics.triangle_count += level.parts.iter().map(|part| part.mesh.get_index_counts().0 / 3).sum::<usize>() * level.view.count;
			statistics.draw_count += if level.shadow.count > 0 { level.parts.iter().filter(|part| part.options.casts_shadow).count() } else { 0 };
		}
		statistics
	}

	//==============================================================================
	/// 월드의 광선으로 심은 것 고르기. (가장 고운 단계 메시의 경계 구로 맞힌다, 편집기에서 하나를 집을 때)
	///
	/// # 인자
	/// - `foliage_data`: 뿌리기 자료.
	/// - `origin`: 월드 시작 자리.
	/// - `direction`: 방향. (길이는 상관없다)
	/// - `maximum_distance`: 볼 거리. (미터, 끝없이 보려면 f64::INFINITY)
	///
	/// # 돌려줌
	/// 가장 가까운 것. (맞지 않으면 None)
	///
	/// # 예제
	/// 화면의 광선에 맞은 것의 번호
	/// ```rust
	/// use vanilla::{Foliage3D, FoliageData, Vector3};
	///
	/// fn pick(foliage: &Foliage3D, foliage_data: &FoliageData, origin: Vector3, direction: Vector3) -> Option<u32> {
	/// 	foliage.raycast(foliage_data, origin, direction, 200.0).map(|hit| hit.id)
	/// }
	/// ```
	//==============================================================================
	pub fn raycast(&self, foliage_data: &FoliageData, origin: Vector3, direction: Vector3, maximum_distance: f64) -> Option<FoliageRaycastHit> {
		let mut nearest: Option<FoliageRayInstance> = None;
		for instance in self.read_ray_instances(foliage_data, origin, direction, maximum_distance) {
			if nearest.as_ref().is_none_or(|nearest| instance.distance < nearest.distance) {
				nearest = Some(instance);
			}
		}
		nearest.map(|instance| FoliageRaycastHit { id: instance.id, type_index: instance.type_index, distance: instance.distance })
	}

	//==============================================================================
	/// 월드의 광선이 경계 구에 닿는 심은 것 모두. (raycast 와 Scene3D 의 광선이 함께 쓴다, 차례는 정하지 않는다)
	//==============================================================================
	pub(crate) fn read_ray_instances(&self, foliage_data: &FoliageData, origin: Vector3, direction: Vector3, maximum_distance: f64) -> Vec<FoliageRayInstance> {
		let mut instance_list = Vec::new();
		let length = hypot_list(&[direction.x, direction.y, direction.z]);
		if !(length > 0.0) {
			return instance_list;
		}
		let ray = [direction.x / length, direction.y / length, direction.z / length];
		let start = [origin.x - self.position[0], origin.y - self.position[1], origin.z - self.position[2]];
		// 구에 닿는 거리. (안에서 시작하면 0, 닿지 않으면 끝없음)
		let read_sphere_distance = |center: [f64; 3], radius: f64| -> f64 {
			let offset = [start[0] - center[0], start[1] - center[1], start[2] - center[2]];
			let along = offset[0] * ray[0] + offset[1] * ray[1] + offset[2] * ray[2];
			let outside = offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2] - radius * radius;
			let discriminant = along * along - outside;
			if outside <= 0.0 {
				return 0.0;
			}
			if along > 0.0 || discriminant < 0.0 { f64::INFINITY } else { -along - discriminant.sqrt() }
		};
		for (type_index, foliage_type) in self.type_list.iter().enumerate() {
			let Some((foliage_type, level)) = foliage_type.as_ref().and_then(|foliage_type| foliage_type.levels.first().map(|level| (foliage_type, level))) else {
				continue;
			};
			let Some(settings) = foliage_data.get_type(type_index) else {
				continue;
			};
			let density_scale = read_density_scale(settings);
			for cell in foliage_data.read_type_cells(type_index).values() {
				let cell_bounds = read_cell_bounds(std::iter::once(cell));
				if read_sphere_distance(cell_bounds.center, cell_bounds.radius + cell_bounds.scale * foliage_type.reach) > maximum_distance {
					continue;
				}
				for (index, id) in cell.ids.iter().enumerate() {
					let values = cell.read_values(index);
					if density_scale < 1.0 && read_density_threshold(values) >= density_scale {
						continue; // 밀도 배율로 그리지 않는 것.
					}
					let elements = create_instance_matrix(values).elements.map(f64::from);
					let scale = f64::from(values[3].max(values[7]));
					let mut nearest_distance = f64::INFINITY;
					for part in &level.parts {
						let (mesh_center, mesh_radius) = part.mesh.get_bounding_sphere();
						let center = std::array::from_fn(|axis| elements[axis] * mesh_center[0] + elements[4 + axis] * mesh_center[1] + elements[8 + axis] * mesh_center[2] + elements[12 + axis]);
						nearest_distance = nearest_distance.min(read_sphere_distance(center, mesh_radius * scale));
					}
					if nearest_distance < maximum_distance {
						instance_list.push(FoliageRayInstance { id: *id, type_index, distance: nearest_distance, elements });
					}
				}
			}
		}
		instance_list
	}

	//==============================================================================
	/// 스킨 없는 모형에서 단계의 부분 만들기. (불러온 GLB 와 FBX 를 뿌릴 메시로, 드로어블마다 부분 하나)
	/// - 지금 자세의 꼭짓점을 굳혀 새 메시를 짓는다. 재질은 드로어블의 것을 그대로 쓴다. 꼭짓점 색은 rgb 만 옮긴다. (뼈와 모프는 움직이지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 메시를 지을 렌더러.
	/// - `model`: 불러온 모형.
	///
	/// # 돌려줌
	/// set_type_levels 에 줄 단계 하나. (메시는 부른 쪽이 delete_mesh 로 지운다) 메시를 짓지 못하면 Err.
	///
	/// # 예제
	/// 모형 파일을 나무로 쓰기
	/// ```rust,no_run
	/// use vanilla::{Foliage3D, SkinnedModel, ToonRenderer};
	///
	/// fn set_tree(gl: &vanilla::GlContext, renderer: &ToonRenderer, foliage: &mut Foliage3D, tree_model: &SkinnedModel) -> Result<(), String> {
	/// 	let parts = Foliage3D::create_model_parts(gl, renderer, tree_model)?;
	/// 	foliage.set_type_levels(gl, 0, Some(vec![parts]));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn create_model_parts(gl: &GlContext, renderer: &ToonRenderer, model: &SkinnedModel) -> Result<Vec<FoliagePart>, String> {
		let skin_list = model.get_skin_list();
		let mut parts = Vec::new();
		for drawable in model.get_drawable_list() {
			let description = &drawable.mesh_description;
			let (positions, normals) = bake_vertices(description, skin_list.get(description.skin_index).map_or(&[], |skin| skin.joint_matrix_array.as_slice()));
			let vertex_count = positions.len() / 3;
			let indices = read_triangle_indices(description);
			let mut builder = MeshBuilder::new();
			builder.add_triangles_with_uvs(&positions, &normals, &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, description.texture_coordinates.as_deref(), description.second_texture_coordinates.as_deref());
			if let Some(vertex_colors) = description.vertex_colors.as_ref().filter(|vertex_colors| vertex_colors.len() == vertex_count * 4) {
				let bytes = encode_vertex_colors(vertex_colors, renderer.get_color_space());
				let colors: Vec<f64> = bytes.chunks_exact(4).flat_map(|color| [color[0], color[1], color[2]]).map(|value| f64::from(f32::from(value) / 255.0)).collect();
				builder.write_vertex_colors(0, &colors);
			}
			let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("Foliage3D: the model mesh could not be created.")?;
			let mut part = FoliagePart::new(Rc::new(mesh));
			part.mesh_material = Some(Rc::clone(&drawable.material) as Rc<dyn MeshMaterial>);
			parts.push(part);
		}
		Ok(parts)
	}

	//==============================================================================
	/// 파괴. (인스턴스 버퍼를 지운다, 메시와 재질은 남긴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(self, gl: &GlContext) {
		for foliage_type in self.type_list.into_iter().flatten() {
			foliage_type.destroy(gl);
		}
	}
}

#[cfg(all(test, target_os = "macos"))]
mod gltests {
	use super::*;
	use crate::graphics3d::foliagedata::{FoliageBrush, FoliageInstance, FoliageLevel, FoliageSurfacePoint};
	use crate::graphics3d::foliagegeometry::{create_cross_plane_arrays, create_grass_tuft_arrays, CrossPlaneOptions, GrassTuftOptions};
	use crate::graphics3d::lightenvironment::ToonPointLight;
	use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
	use crate::graphics3d::pointlightlist::tests::CELL_UPLOADS;
	use crate::graphics3d::renderer3d::ToonTextureOptions;
	use crate::graphics3d::screenoutline::{OutlineWidthUnit, ScreenOutline};
	use crate::graphics3d::shadowmap::ShadowMap;
	use crate::graphics3d::terrain3d::gltests::Screen;
	use crate::graphics3d::toon::meshbuilder::{create_box_geometry, create_faceted_chunk_geometry, ToonPartOptions};
	use crate::graphics3d::toon::toonmaterial::ToonMaterialChunks;
	use crate::graphics3d::unlitmaterial::{UnlitMaterial, UnlitMaterialOptions};

	const WIDTH: i32 = 320;
	const HEIGHT: i32 = 240;

	//==============================================================================
	/// 두 그림에서 색이 tolerance 넘게 다른 화소의 수.
	//==============================================================================
	fn count_different(first: &[u8], second: &[u8], tolerance: u8) -> usize {
		first.chunks_exact(4).zip(second.chunks_exact(4)).filter(|(first_texel, second_texel)| (0..3).any(|channel| first_texel[channel].abs_diff(second_texel[channel]) > tolerance)).count()
	}

	//==============================================================================
	/// 바탕(자홍)이 아닌 화소의 수.
	//==============================================================================
	fn count_drawn(pixels: &[u8]) -> usize {
		pixels.chunks_exact(4).filter(|texel| texel[..3] != [255, 0, 255]).count()
	}

	//==============================================================================
	/// 60 도 원근 카메라.
	//==============================================================================
	fn create_camera(eye: [f64; 3], look: [f64; 3]) -> Camera3D {
		let mut camera = Camera3D::new();
		camera.set_perspective(std::f64::consts::FRAC_PI_3, 0.1, 1000.0);
		camera.set_aspect_ratio(f64::from(WIDTH) / f64::from(HEIGHT));
		camera.look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(look[0], look[1], look[2]), Vector3::up());
		camera
	}

	//==============================================================================
	/// 바깥선이 있는 울퉁불퉁한 바위. (가운데가 뿌리 위로 비켜 있다)
	//==============================================================================
	fn create_rock_mesh(gl: &GlContext, renderer: &ToonRenderer) -> Rc<ToonMesh> {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_faceted_chunk_geometry(0.6, &[1.0, 0.8, 1.1, 0.9], [1.3, 1.8, 0.8]), &Matrix4::create_translation(0.2, 0.7, 0.0), "#a08060", ToonPartOptions::default());
		Rc::new(renderer.create_mesh(gl, &builder.read_arrays()).unwrap())
	}

	//==============================================================================
	/// 돌리고 기울이고 늘이고 물들인 여덟. (원본 시험의 smallData)
	//==============================================================================
	fn create_small_data(shadow_distance: f64) -> FoliageData {
		let mut foliage_data = FoliageData::create(4.0).unwrap();
		let mut settings = FoliageType::new("a");
		settings.levels = vec![FoliageLevel::new("", 500.0)];
		settings.fade_ratio = 0.0;
		settings.shadow_distance = shadow_distance;
		foliage_data.add_type(&settings);
		let rotation_list = [[0.0, 0.0, 0.0, 1.0], [0.0, 0.6, 0.0, 0.8], [0.36, 0.48, 0.0, 0.8], [0.0, 0.0, 0.6, 0.8]];
		for index in 0..8usize {
			let mut instance = FoliageInstance::new(Vector3::create((index % 4) as f64 * 2.2 - 3.3, 0.0, (index / 4) as f64 * -3.0));
			let rotation = rotation_list[index % 4];
			instance.rotation = crate::base::quaternion::Quaternion::create(rotation[0], rotation[1], rotation[2], rotation[3]);
			instance.width_scale = 1.0 + index as f64 * 0.1;
			instance.height_scale = 1.3 - index as f64 * 0.08;
			instance.tint = if index % 2 == 0 { [1.0; 4] } else { [0.6, 1.0, 0.4, 1.0] };
			foliage_data.add_instance(0, &instance).unwrap();
		}
		foliage_data
	}

	//==============================================================================
	/// 심은 것 하나하나의 행렬과 틴트. (offset 만큼 옮긴 월드)
	//==============================================================================
	fn read_single_list(foliage_data: &FoliageData, offset: [f32; 3]) -> Vec<(Matrix4, [f64; 4])> {
		let mut single_list = Vec::new();
		for cell in foliage_data.read_type_cells(0).values() {
			for index in 0..cell.ids.len() {
				let values = cell.read_values(index);
				let mut matrix = create_instance_matrix(values);
				for axis in 0..3 {
					matrix.elements[12 + axis] += offset[axis];
				}
				single_list.push((matrix, [f64::from(values[8]), f64::from(values[9]), f64::from(values[10]), 1.0]));
			}
		}
		single_list
	}

	//==============================================================================
	/// 재질을 준 부분.
	//==============================================================================
	fn create_part(mesh: &Rc<ToonMesh>, mesh_material: Option<Rc<dyn MeshMaterial>>, options: ToonDrawOptions<'static>) -> FoliagePart {
		FoliagePart { mesh_material, options, ..FoliagePart::new(Rc::clone(mesh)) }
	}

	#[test]
	fn matrix_chunk_has_wind_only_when_windy() {
		assert!(!compose_matrix_chunk(false).contains("wind") && compose_matrix_chunk(false).contains("instanceValues[2];"));
		assert!(compose_matrix_chunk(true).contains("windShift") && compose_matrix_chunk(true).contains("instanceValues[4];"));
	}

	#[test]
	fn one_draw_matches_single_draws() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_light([-0.5, -0.7, -0.4], [0.8; 3], [0.35, 0.35, 0.4], [0.2; 3]);
		let rock_mesh = create_rock_mesh(gl, &renderer);
		let mut plane_options = CrossPlaneOptions::default();
		plane_options.width = 1.2;
		plane_options.height = 1.4;
		plane_options.segment_count = 4;
		let plane_mesh = Rc::new(renderer.create_mesh(gl, &create_cross_plane_arrays(&plane_options)).unwrap());
		let pixels: Vec<u8> = (0..32 * 32).flat_map(|index| if (4..14).contains(&(index % 32)) || (20..28).contains(&(index % 32)) { [112, 192, 64, 255] } else { [0; 4] }).collect();
		let cutout_texture = renderer.create_texture(gl, 32, 32, &pixels, ToonTextureOptions::default()).unwrap();
		let foliage_data = create_small_data(100.0);
		let camera = create_camera([13.0, 4.0, 27.0], [10.0, 0.6, 19.0]);
		let cutout_lit = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(cutout_texture), ..LitMaterialOptions::default() });
		cutout_lit.get_material_base().set_alpha_cutoff(0.5);
		let cutout_unlit = UnlitMaterial::new(UnlitMaterialOptions { base_color_texture: Some(cutout_texture), ..UnlitMaterialOptions::default() });
		cutout_unlit.get_material_base().set_alpha_cutoff(0.5);
		let options = ToonDrawOptions::default();
		let case_list = [
			("toon", create_part(&rock_mesh, None, options)),
			("lit", create_part(&rock_mesh, Some(Rc::new(LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.6, ..LitMaterialOptions::default() }))), options)),
			("unlit", create_part(&rock_mesh, Some(Rc::new(UnlitMaterial::new(UnlitMaterialOptions::default()))), options)),
			("cutout lit", create_part(&plane_mesh, Some(Rc::new(cutout_lit)), options)),
			("cutout unlit", create_part(&plane_mesh, Some(Rc::new(cutout_unlit)), options)),
			("cutout toon", create_part(&plane_mesh, None, ToonDrawOptions { base_color_texture: Some(cutout_texture), alpha_cutoff: 0.5, ..options })),
		];
		for (name, part) in case_list {
			let mut foliage = Foliage3D::new();
			foliage.set_type_levels(gl, 0, Some(vec![vec![part.clone()]]));
			foliage.set_position(10.0, 0.5, 20.0);
			foliage.update(gl, &renderer, &foliage_data, &camera).unwrap();
			let foliage_pixels = {
				let mut draw_queue = DrawQueue3D::new();
				foliage.add_to_draw_queue(&mut draw_queue);
				screen.draw(&mut renderer, &camera, &draw_queue)
			};
			assert_eq!(renderer.get_frame_statistics().draw_call_count, if name == "toon" { 2 } else { 1 }, "그리기 한 번(바깥선은 하나 더) {name}");
			let mut draw_queue = DrawQueue3D::new();
			for (matrix, tint_color) in read_single_list(&foliage_data, [10.0, 0.5, 20.0]) {
				draw_queue.add_mesh(&part.mesh, &matrix, ToonDrawOptions { mesh_material: part.mesh_material.as_deref(), tint_color, ..part.options });
			}
			let single_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
			assert!(count_drawn(&foliage_pixels) > 1000, "보인다 {name}");
			assert_eq!(count_different(&foliage_pixels, &single_pixels, 2), 0, "낱개로 그린 것과 같은 화면 {name}");
			drop(draw_queue);
			foliage.destroy(gl);
		}

		// 화면 공간 바깥선의 선의 판도 낱개로 그은 것과 같다.
		let camera = create_camera([3.0, 4.0, 9.0], [0.0, 0.6, -1.0]);
		let mut outline = ScreenOutline::new(gl).unwrap();
		outline.set_width(2.0, OutlineWidthUnit::Pixel);
		let line_options = ToonDrawOptions { line_id: Some(7), ..options };
		let mut foliage = Foliage3D::new();
		foliage.set_type_levels(gl, 0, Some(vec![vec![create_part(&rock_mesh, None, line_options)]]));
		foliage.set_position(0.5, 0.0, 0.0);
		foliage.update(gl, &renderer, &foliage_data, &camera).unwrap();
		let mut draw_queue = DrawQueue3D::new();
		foliage.add_to_draw_queue(&mut draw_queue);
		let plain_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
		draw_queue.set_screen_outline(Some(&mut outline));
		let line_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
		drop(draw_queue);
		let mut draw_queue = DrawQueue3D::new();
		for (matrix, tint_color) in read_single_list(&foliage_data, [0.5, 0.0, 0.0]) {
			draw_queue.add_mesh(&rock_mesh, &matrix, ToonDrawOptions { tint_color, ..line_options });
		}
		draw_queue.set_screen_outline(Some(&mut outline));
		let single_line_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
		assert!(count_different(&plain_pixels, &line_pixels, 2) > 500, "화면 공간 바깥선");
		assert_eq!(count_different(&line_pixels, &single_line_pixels, 2), 0, "낱개로 그은 것과 같은 선");
	}

	#[test]
	fn levels_fade_without_holes_and_wind_keeps_roots() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let rock_mesh = create_rock_mesh(gl, &renderer);
		let unlit: Rc<dyn MeshMaterial> = Rc::new(UnlitMaterial::new(UnlitMaterialOptions::default()));
		let mut draw = |foliage: &Foliage3D, camera: &Camera3D| {
			let mut draw_queue = DrawQueue3D::new();
			foliage.add_to_draw_queue(&mut draw_queue);
			screen.draw(&mut renderer, camera, &draw_queue)
		};

		// 단계의 교차 페이드.
		let update_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let mut fade_data = FoliageData::create(32.0).unwrap();
		let mut settings = FoliageType::new("a");
		settings.levels = vec![FoliageLevel::new("", 20.0), FoliageLevel::new("", 40.0)];
		settings.fade_ratio = 0.25;
		settings.shadow_distance = 0.0;
		fade_data.add_type(&settings);
		fade_data.add_instance(0, &FoliageInstance::new(Vector3::create(0.0, 0.0, 0.0)));
		let part = create_part(&rock_mesh, Some(Rc::clone(&unlit)), ToonDrawOptions::default());
		let mut fade_foliage = Foliage3D::new();
		fade_foliage.set_type_levels(gl, 0, Some(vec![vec![part.clone()], vec![part.clone()]]));
		let mut full_data = FoliageData::create(32.0).unwrap();
		settings.levels = vec![FoliageLevel::new("", 900.0)];
		full_data.add_type(&settings);
		full_data.add_instance(0, &FoliageInstance::new(Vector3::create(0.0, 0.0, 0.0)));
		let mut full_foliage = Foliage3D::new();
		full_foliage.set_type_levels(gl, 0, Some(vec![vec![part]]));
		let mut last_ratio = 1.0;
		for distance in [5.0, 14.9, 16.0, 17.5, 19.0, 20.5, 29.0, 32.5, 35.0, 38.0, 41.0] {
			let camera = create_camera([0.0, 0.7, distance], [0.0, 0.7, 0.0]);
			fade_foliage.update(gl, &update_renderer, &fade_data, &camera).unwrap();
			full_foliage.update(gl, &update_renderer, &full_data, &camera).unwrap();
			let ratio = count_drawn(&draw(&fade_foliage, &camera)) as f64 / count_drawn(&draw(&full_foliage, &camera)) as f64;
			if distance <= 30.0 {
				assert_eq!(ratio, 1.0, "단계 사이에 빈 화소가 없다 {distance}");
			}
			else {
				assert!(ratio < last_ratio, "끝 거리에서 차츰 준다 {distance}");
			}
			last_ratio = ratio;
		}
		assert_eq!(fade_foliage.get_statistics().draw_count, 0, "끝 거리 밖이면 그리지 않는다");

		// 밉맵이 있는 알파 시험 그림도 빈 화소가 없다. (디더가 텍스처를 읽기 전에 버리면 밉 단계가 틀어져 화소가 빠진다)
		let stripe_pixels: Vec<u8> = (0..64 * 64).flat_map(|index| [200, 200, 200, if index % 8 < 3 { 255 } else { 0 }]).collect();
		let stripe_texture = update_renderer.create_texture(gl, 64, 64, &stripe_pixels, ToonTextureOptions::default()).unwrap();
		let stripe_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_texture: Some(stripe_texture), ..UnlitMaterialOptions::default() });
		stripe_material.get_material_base().set_alpha_cutoff(0.5);
		let mut plane_options = CrossPlaneOptions::default();
		plane_options.width = 1.2;
		plane_options.height = 1.4;
		let plane_mesh = Rc::new(update_renderer.create_mesh(gl, &create_cross_plane_arrays(&plane_options)).unwrap());
		let stripe_part = create_part(&plane_mesh, Some(Rc::new(stripe_material)), ToonDrawOptions::default());
		fade_foliage.set_type_levels(gl, 0, Some(vec![vec![stripe_part.clone()], vec![stripe_part.clone()]]));
		full_foliage.set_type_levels(gl, 0, Some(vec![vec![stripe_part]]));
		for distance in [16.0, 17.5, 19.0] {
			let camera = create_camera([0.0, 0.7, distance], [0.0, 0.7, 0.0]);
			fade_foliage.update(gl, &update_renderer, &fade_data, &camera).unwrap();
			full_foliage.update(gl, &update_renderer, &full_data, &camera).unwrap();
			let full_count = count_drawn(&draw(&full_foliage, &camera));
			let fade_count = count_drawn(&draw(&fade_foliage, &camera));
			assert!(full_count > 30 && fade_count == full_count, "알파 시험 그림의 단계 사이 {distance}: {fade_count} / {full_count}");
		}

		// 바람.
		let mut tuft_options = GrassTuftOptions::default();
		tuft_options.blade_width = 0.08;
		tuft_options.height = 1.4;
		let tuft_mesh = Rc::new(update_renderer.create_mesh(gl, &create_grass_tuft_arrays(&tuft_options)).unwrap());
		let mut wind_data = FoliageData::create(32.0).unwrap();
		settings.levels = vec![FoliageLevel::new("", 100.0)];
		for (type_index, wind_influence) in [1.0, 0.0].into_iter().enumerate() {
			settings.wind_influence = wind_influence;
			wind_data.add_type(&settings);
			wind_data.add_instance(type_index, &FoliageInstance::new(Vector3::create(type_index as f64 * 2.0, 0.0, 0.0)));
		}
		let mut wind_foliage = Foliage3D::new();
		for type_index in 0..2 {
			wind_foliage.set_type_levels(gl, type_index, Some(vec![vec![create_part(&tuft_mesh, Some(Rc::clone(&unlit)), ToonDrawOptions::default())]]));
		}
		let camera = create_camera([1.0, 0.8, 4.0], [1.0, 0.8, 0.0]);
		let mut draw_wind = |strength: f64, time: f64| {
			wind_foliage.set_wind(Some(FoliageWind { strength, ..FoliageWind::default() }));
			wind_foliage.set_time(Some(time));
			wind_foliage.update(gl, &update_renderer, &wind_data, &camera).unwrap();
			draw(&wind_foliage, &camera)
		};
		let still_pixels = draw_wind(0.0, 1.0);
		let wind_pixels = draw_wind(0.6, 1.0);
		// 화면의 반쪽만. (왼쪽이 흔들리는 종류)
		let read_side = |pixels: &[u8], is_left: bool| -> Vec<u8> { pixels.chunks_exact(4).enumerate().filter(|(index, _)| (index % (WIDTH as usize) < WIDTH as usize / 2) == is_left).flat_map(|(_, texel)| texel.to_vec()).collect() };
		assert!(count_different(&read_side(&still_pixels, true), &read_side(&wind_pixels, true), 2) > 100, "바람에 눕는다");
		assert_eq!(count_different(&read_side(&still_pixels, false), &read_side(&wind_pixels, false), 0), 0, "wind_influence 0 인 종류는 그대로");
		assert_eq!(count_different(&wind_pixels, &draw_wind(0.6, 1.0), 0), 0, "같은 시각은 같은 화면");
		assert!(count_different(&wind_pixels, &draw_wind(0.6, 2.5), 2) > 100, "시각이 지나면 흔들린다");
		assert_eq!(count_different(&still_pixels, &draw_wind(0.0, 1.0), 0), 0, "바람을 끄면 처음 화면");
		// 뿌리 줄(땅 바로 위)은 바람에도 그대로다.
		let root = camera.get_view_projection_matrix().read_elements();
		let root_y = (root[1] * 0.0 + root[5] * 0.01 + root[13]) / (root[3] * 0.0 + root[7] * 0.01 + root[15]);
		let row = ((root_y * 0.5 + 0.5) * f64::from(HEIGHT)) as usize * WIDTH as usize * 4;
		let row_range = row..row + WIDTH as usize * 4;
		assert!(count_different(&still_pixels[row_range.clone()], &wind_pixels[row_range], 40) <= 3, "뿌리는 그대로");
	}

	/// 전역 밀도 배율은 받는 종류만 솎고, 남은 것만 심은 자료와 화면이 바이트까지 같다.
	#[test]
	fn density_scale_draws_only_the_kept_instances() {
		let engine = Engine::new(crate::EngineConfiguration::new());
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let tuft_mesh = Rc::new(renderer.create_mesh(gl, &create_grass_tuft_arrays(&GrassTuftOptions::default())).unwrap());
		let rock_mesh = create_rock_mesh(gl, &renderer);
		let mut foliage_data = FoliageData::create(16.0).unwrap();
		let mut grass = FoliageType::new("grass");
		(grass.levels, grass.density, grass.shadow_distance) = (vec![FoliageLevel::new("", 400.0)], 0.35, 30.0);
		foliage_data.add_type(&grass);
		let mut tree = FoliageType::new("tree");
		(tree.levels, tree.density) = (vec![FoliageLevel::new("", 400.0)], 0.02);
		foliage_data.add_type(&tree);
		for type_index in 0..2 {
			let mut brush = FoliageBrush::new(0.0, 0.0, 80.0);
			brush.seed = 5 + type_index as u32;
			foliage_data.scatter(type_index, &brush, &|_: f64, _: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::up()))).unwrap();
		}
		let mut foliage = Foliage3D::new();
		foliage.set_type_levels(gl, 0, Some(vec![vec![FoliagePart::new(tuft_mesh)]]));
		foliage.set_type_levels(gl, 1, Some(vec![vec![FoliagePart::new(rock_mesh)]]));
		let camera = create_camera([0.0, 5.0, 0.0], [0.0, 4.0, -40.0]);
		let mut draw = |foliage: &mut Foliage3D, foliage_data: &FoliageData| {
			foliage.update(gl, &renderer, foliage_data, &camera).unwrap();
			let mut draw_queue = DrawQueue3D::new();
			foliage.add_to_draw_queue(&mut draw_queue);
			(screen.draw(&mut renderer, &camera, &draw_queue), foliage.get_statistics())
		};
		let (plain_pixels, plain_statistics) = draw(&mut foliage, &foliage_data);
		engine.set_foliage_density_scale(0.5);
		assert_eq!(count_different(&plain_pixels, &draw(&mut foliage, &foliage_data).0, 0), 0, "받지 않는 종류는 그대로");
		grass.is_density_scaled = true;
		foliage_data.set_type(0, &grass);
		let (half_pixels, half_statistics) = draw(&mut foliage, &foliage_data);
		assert!(half_statistics.instance_count < plain_statistics.instance_count * 65 / 100 && half_statistics.shadow_instance_count < plain_statistics.shadow_instance_count, "{half_statistics:?} / {plain_statistics:?}");
		assert_eq!(draw(&mut foliage, &foliage_data).1.uploaded_instance_count, 0, "배율이 그대로면 다시 올리지 않는다");
		let mut kept_data = FoliageData::create_from_bytes(&foliage_data.write_bytes()).unwrap();
		let dropped_ids: Vec<u32> = kept_data.read_type_cells(0).values().flat_map(|cell| (0..cell.ids.len()).filter(|index| read_density_threshold(cell.read_values(*index)) >= 0.5).map(|index| cell.ids[index])).collect();
		let dropped_position = kept_data.get_instance(dropped_ids[0]).unwrap().position;
		kept_data.remove_instances(&dropped_ids).unwrap();
		engine.set_foliage_density_scale(1.0);
		assert_eq!(count_different(&half_pixels, &draw(&mut foliage, &kept_data).0, 0), 0, "남은 것만 심은 자료와 같다");
		assert_eq!(count_different(&plain_pixels, &draw(&mut foliage, &foliage_data).0, 0), 0, "배율 1 은 그대로");
		let cast_down = |foliage: &Foliage3D| foliage.raycast(&foliage_data, Vector3::create(dropped_position.x, 100.0, dropped_position.z), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY).map(|hit| hit.type_index);
		assert_eq!(cast_down(&foliage), Some(0));
		engine.set_foliage_density_scale(0.0);
		assert_ne!(cast_down(&foliage), Some(0), "그리지 않는 것은 광선도 지나간다");
		foliage.destroy(gl);
	}

	#[test]
	fn only_visible_and_changed_cells_are_uploaded() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let tuft_mesh = Rc::new(renderer.create_mesh(gl, &create_grass_tuft_arrays(&GrassTuftOptions::default())).unwrap());
		let mut foliage_data = FoliageData::create(16.0).unwrap();
		let mut settings = FoliageType::new("grass");
		settings.levels = vec![FoliageLevel::new("", 60.0), FoliageLevel::new("", 400.0)];
		settings.density = 0.35;
		settings.shadow_distance = 30.0;
		foliage_data.add_type(&settings);
		let mut brush = FoliageBrush::new(0.0, 0.0, 140.0);
		brush.seed = 5;
		foliage_data.scatter(0, &brush, &|_: f64, _: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::up()))).unwrap();
		let mut far_part = FoliagePart::new(Rc::clone(&tuft_mesh));
		far_part.options.casts_shadow = false;
		let levels = vec![vec![FoliagePart::new(Rc::clone(&tuft_mesh))], vec![far_part]];
		let mut foliage = Foliage3D::new();
		foliage.set_type_levels(gl, 0, Some(levels.clone()));
		let camera = create_camera([0.0, 5.0, 0.0], [0.0, 4.0, -40.0]);
		foliage.update(gl, &renderer, &foliage_data, &camera).unwrap();
		let first_statistics = foliage.get_statistics();
		let instance_count = foliage_data.get_instance_count(None);
		assert!(instance_count > 20000 && first_statistics.instance_count < instance_count / 2, "화면 밖의 칸은 그리지 않는다 {first_statistics:?} / {instance_count}");
		assert_eq!(first_statistics.draw_count, 3, "단계마다 한 번과 그림자 한 번");
		foliage.update(gl, &renderer, &foliage_data, &camera).unwrap();
		assert_eq!(foliage.get_statistics().uploaded_instance_count, 0, "멈춘 카메라는 아무것도 올리지 않는다");
		assert_eq!(foliage.get_statistics().instance_count, first_statistics.instance_count);
		let removed_id = foliage_data.read_type_cells(0).values().rfind(|cell| cell.maximum[2] < -20.0 && cell.minimum[0] > -10.0 && cell.maximum[0] < 40.0).unwrap().ids[0];
		foliage_data.remove_instances(&[removed_id]).unwrap();
		foliage.update(gl, &renderer, &foliage_data, &camera).unwrap();
		let edited_count = foliage.get_statistics().uploaded_instance_count;
		assert!(edited_count > 0 && edited_count < first_statistics.uploaded_instance_count / 4, "고친 칸부터만 올린다 {edited_count}");
		let mut draw = |foliage: &Foliage3D| {
			let mut draw_queue = DrawQueue3D::new();
			foliage.add_to_draw_queue(&mut draw_queue);
			screen.draw(&mut renderer, &camera, &draw_queue)
		};
		let edited_pixels = draw(&foliage);
		let update_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let mut fresh_foliage = Foliage3D::new();
		fresh_foliage.set_type_levels(gl, 0, Some(levels));
		fresh_foliage.update(gl, &update_renderer, &foliage_data, &camera).unwrap();
		assert_eq!(count_different(&edited_pixels, &draw(&fresh_foliage), 0), 0, "고친 뒤의 화면은 새로 지은 화면과 같다");
		foliage.update(gl, &update_renderer, &foliage_data, &create_camera([0.0, 5.0, 200.0], [0.0, 5.0, 400.0])).unwrap();
		assert_eq!(foliage.get_statistics().draw_count, 0, "등지면 그리지 않는다");
		foliage.update(gl, &update_renderer, &FoliageData::create_from_bytes(&foliage_data.write_bytes()).unwrap(), &camera).unwrap();
		assert!(foliage.get_statistics().uploaded_instance_count > 0, "자료를 바꾸면 다시 올린다");
		foliage.update(gl, &update_renderer, &FoliageData::create(32.0).unwrap(), &camera).unwrap();
		assert_eq!(foliage.get_statistics(), FoliageStatistics::default(), "빈 자료");
		foliage.destroy(gl);
	}

	#[test]
	fn shadows_models_and_rays() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_light([-0.5, -0.7, -0.4], [0.8; 3], [0.35, 0.35, 0.4], [0.2; 3]);
		let rock_mesh = create_rock_mesh(gl, &renderer);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(60.0, 0.2, 60.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#d0d0d0", ToonPartOptions::default());
		let ground_mesh = renderer.create_mesh(gl, &builder.read_arrays()).unwrap();
		let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.5, -0.7, -0.4), 20.0, 0.1, 80.0);
		renderer.set_shadow(Some(&shadow_map), 1.0);
		let mut draw = |shadow_distance: f64, part: FoliagePart, camera: &Camera3D| {
			let foliage_data = create_small_data(shadow_distance);
			let mut foliage = Foliage3D::new();
			foliage.set_type_levels(gl, 0, Some(vec![vec![part]]));
			foliage.update(gl, &renderer, &foliage_data, camera).unwrap();
			let statistics = foliage.get_statistics();
			let mut draw_queue = DrawQueue3D::new();
			draw_queue.add_mesh(&ground_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
			foliage.add_to_draw_queue(&mut draw_queue);
			draw_queue.draw_shadows(gl, &mut renderer, &shadow_map);
			let pixels = screen.draw(&mut renderer, camera, &draw_queue);
			drop(draw_queue);
			foliage.destroy(gl);
			(pixels, statistics)
		};
		let camera = create_camera([0.0, 14.0, 8.0], [0.0, 0.0, -1.0]);
		let material_list: [(&str, Option<Rc<dyn MeshMaterial>>); 3] = [("toon", None), ("lit", Some(Rc::new(LitMaterial::new_with_options(LitMaterialOptions::default())))), ("unlit", Some(Rc::new(UnlitMaterial::new(UnlitMaterialOptions::default()))))];
		for (name, material) in material_list {
			let part = create_part(&rock_mesh, material, ToonDrawOptions::default());
			let mut blocked_part = part.clone();
			blocked_part.options.casts_shadow = false;
			let (shadowed_pixels, _) = draw(100.0, part.clone(), &camera);
			let (plain_pixels, plain_statistics) = draw(0.0, part, &camera);
			let (blocked_pixels, _) = draw(100.0, blocked_part, &camera);
			assert!(count_different(&shadowed_pixels, &plain_pixels, 2) > 100, "그림자가 진다 {name}");
			assert_eq!(count_different(&blocked_pixels, &plain_pixels, 0), 0, "casts_shadow false 면 그림자가 없다 {name}");
			assert_eq!(plain_statistics.shadow_instance_count, 0, "그림자 거리 0 이면 담지 않는다 {name}");
		}
		let (_, outside_statistics) = draw(100.0, FoliagePart::new(Rc::clone(&rock_mesh)), &create_camera([-3.0, 1.2, -6.0], [-3.0, 0.0, -7.2]));
		assert!(outside_statistics.shadow_instance_count > outside_statistics.instance_count, "화면 밖의 것도 그림자를 드리운다");
		renderer.set_shadow(None, 1.0);

		// 모형 파일의 부분. (굳힌 메시가 모형을 그대로 그린 것과 같은 화면)
		let fox_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb")).expect("모형 파일");
		let mut model = SkinnedModel::load_from_bytes_without_renderer(gl, &fox_bytes).unwrap();
		model.update(0.0);
		let parts = Foliage3D::create_model_parts(gl, &renderer, &model).unwrap();
		let camera = create_camera([120.0, 90.0, 160.0], [0.0, 40.0, 0.0]);
		let mut draw_queue = DrawQueue3D::new();
		draw_queue.add_skinned_model(&model, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]);
		let model_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
		draw_queue.clear();
		for part in &parts {
			draw_queue.add_mesh(&part.mesh, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: part.mesh_material.as_deref(), ..ToonDrawOptions::default() });
		}
		let part_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
		assert!(!parts.is_empty() && count_drawn(&model_pixels) > 1000, "모형 파일의 부분");
		assert_eq!(count_different(&model_pixels, &part_pixels, 8), 0, "모형을 그대로 그린 것과 같은 화면");

		// 광선. (경계 구로 집기, 옮긴 뿌리기, 닿지 않으면 None)
		let foliage_data = create_small_data(0.0);
		let mut foliage = Foliage3D::new();
		foliage.set_type_levels(gl, 0, Some(vec![vec![FoliagePart::new(Rc::clone(&rock_mesh))]]));
		foliage.set_position(100.0, 0.0, 0.0);
		let origin = Vector3::create(101.2, 30.0, 0.0);
		let hit = foliage.raycast(&foliage_data, origin, Vector3::create(0.0, -2.0, 0.0), f64::INFINITY).unwrap();
		assert_eq!(hit.id, foliage_data.find_instances(1.1, 0.0, 0.1, None)[0]);
		assert!(hit.distance > 20.0 && hit.distance < 30.0);
		assert_eq!(foliage.raycast(&foliage_data, Vector3::create(150.0, 30.0, 0.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY), None);
		assert_eq!(foliage.raycast(&foliage_data, origin, Vector3::create(0.0, -1.0, 0.0), 5.0), None);
		assert_eq!(foliage.raycast(&foliage_data, origin, Vector3::create(0.0, 0.0, 0.0), f64::INFINITY), None);
	}

	//==============================================================================
	/// 등불 7 x 7. (6 미터마다, 넷에 하나는 내려 비추는 스포트라이트, 원본 시험의 createLamps)
	//==============================================================================
	fn create_lamps(offset: [f64; 3]) -> Vec<ToonPointLight> {
		(0..49usize)
			.map(|index| {
				let lamp = ToonPointLight { position: [(index % 7 * 6) as f64 - 18.0 + offset[0], 1.6 + offset[1], (index / 7 * 6) as f64 - 18.0 + offset[2]], color: [1.0, 0.9 - (index % 3) as f64 * 0.1, 0.6], intensity: 3.0, range: 2.8, ..ToonPointLight::default() };
				if index % 4 == 1 { ToonPointLight { direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.5, outer_cone_angle: 0.9, ..lamp } } else { lamp }
			})
			.collect()
	}

	//==============================================================================
	/// 풀밭 40 x 40. (1 미터마다 하나, 칸은 8 미터, 원본 시험의 foliageData)
	//==============================================================================
	fn create_field_data() -> FoliageData {
		let mut foliage_data = FoliageData::create(8.0).unwrap();
		let mut settings = FoliageType::new("a");
		settings.levels = vec![FoliageLevel::new("", 500.0)];
		settings.fade_ratio = 0.0;
		settings.shadow_distance = 0.0;
		settings.wind_influence = 1.0;
		foliage_data.add_type(&settings);
		for index in 0..1600usize {
			let mut instance = FoliageInstance::new(Vector3::create((index % 40) as f64 - 19.5, 0.0, (index / 40) as f64 - 19.5));
			instance.width_scale = 1.0 + (index % 3) as f64 * 0.1;
			foliage_data.add_instance(0, &instance).unwrap();
		}
		foliage_data
	}

	//==============================================================================
	/// 위에서 곧게 내려다보는 카메라. (화면의 위가 -z)
	//==============================================================================
	fn create_top_camera(center: [f64; 3]) -> Camera3D {
		let mut camera = create_camera([0.0, 0.0, 1.0], [0.0; 3]);
		camera.look_at(Vector3::create(center[0], center[1] + 38.0, center[2]), Vector3::create(center[0], center[1], center[2]), Vector3::create(0.0, 0.0, -1.0));
		camera
	}

	//==============================================================================
	/// 그 아래가 어두운 등불의 수. (등불 둘레 화소의 가장 밝은 초록으로 본다)
	//==============================================================================
	fn count_dark_lamps(pixels: &[u8], camera: &Camera3D, lamp_list: &[ToonPointLight]) -> usize {
		let clip = camera.get_view_projection_matrix().elements.map(f64::from);
		let is_dark = |lamp: &&ToonPointLight| {
			let (x, z) = (lamp.position[0], lamp.position[2]);
			let w = clip[3] * x + clip[11] * z + clip[15];
			let column = (((clip[0] * x + clip[8] * z + clip[12]) / w * 0.5 + 0.5) * f64::from(WIDTH)).round() as i32;
			let row = (((clip[1] * x + clip[9] * z + clip[13]) / w * 0.5 + 0.5) * f64::from(HEIGHT)).round() as i32;
			(-2..=2).flat_map(|offset_y| (-2..=2).map(move |offset_x| (((row + offset_y) * WIDTH + column + offset_x) * 4 + 1) as usize)).map(|offset| pixels[offset]).max().unwrap() < 60
		};
		lamp_list.iter().filter(is_dark).count()
	}

	//==============================================================================
	/// 뿌리기를 고르고 그리기. (화소와 칸마다의 번호를 올린 것들)
	//==============================================================================
	fn draw_field(screen: &Screen, renderer: &mut ToonRenderer, foliage: &mut Foliage3D, foliage_data: &FoliageData, camera: &Camera3D) -> (Vec<u8>, Vec<Vec<f32>>) {
		foliage.update(screen.gl, renderer, foliage_data, camera).unwrap();
		let mut draw_queue = DrawQueue3D::new();
		foliage.add_to_draw_queue(&mut draw_queue);
		CELL_UPLOADS.with(|uploads| uploads.borrow_mut().clear());
		let pixels = screen.draw(renderer, camera, &draw_queue);
		(pixels, CELL_UPLOADS.with(|uploads| uploads.borrow_mut().split_off(0)))
	}

	//==============================================================================
	/// 심은 것을 하나씩 담아 그리기. (저마다 고른 빛을 받는다)
	//==============================================================================
	fn draw_field_singles(screen: &Screen, renderer: &mut ToonRenderer, parts: &[FoliagePart], foliage_data: &FoliageData, camera: &Camera3D, offset: [f32; 3]) -> Vec<u8> {
		let mut draw_queue = DrawQueue3D::new();
		for (matrix, tint_color) in read_single_list(foliage_data, offset) {
			for part in parts {
				draw_queue.add_mesh(&part.mesh, &matrix, ToonDrawOptions { mesh_material: part.mesh_material.as_deref(), material: part.material.as_deref(), tint_color, ..part.options });
			}
		}
		screen.draw(renderer, camera, &draw_queue)
	}

	//==============================================================================
	/// 돌밭 40 x 40 의 행렬. (줄 차례로 담아 구역의 차례와 다르다, 원본 시험의 createData)
	//==============================================================================
	fn create_stone_data(count: usize, line_values: &[f32]) -> Vec<f32> {
		let mut data = Vec::new();
		for index in 0..count {
			data.extend_from_slice(create_stone_matrix(index, [0.0; 3]).get_elements());
			data.extend_from_slice(line_values);
		}
		data
	}

	//==============================================================================
	/// 돌밭의 돌 하나의 행렬.
	//==============================================================================
	fn create_stone_matrix(index: usize, offset: [f64; 3]) -> Matrix4 {
		Matrix4::create_translation((index % 40) as f64 - 19.5 + offset[0], offset[1], (index / 40) as f64 - 19.5 + offset[2])
	}

	// 원본 tests/graphics3d/instancebufferlightschrome.test.mjs 와 같은 장면, 같은 기준.
	#[test]
	fn instance_buffers_choose_point_lights_by_cell() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		renderer.set_light([-0.3, -1.0, -0.4], [0.0; 3], [0.03; 3], [0.03; 3]);
		let mut builder = MeshBuilder::new();
		let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
		builder.add_part(&create_faceted_chunk_geometry(0.45, &[1.0, 0.8, 1.1, 0.9], [1.3, 0.8, 0.8]), &Matrix4::create_translation(0.0, 0.3, 0.0), "#ffffff", part_options);
		let mesh = renderer.create_mesh(gl, &builder.read_arrays()).unwrap();
		let lit_material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.8, ..LitMaterialOptions::default() });
		let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("instanceLightToon"), ..ToonMaterialChunks::default() });
		let lit_options = ToonDrawOptions { mesh_material: Some(&lit_material), ..ToonDrawOptions::default() };
		let toon_options = ToonDrawOptions { material: Some(&toon_material), ..ToonDrawOptions::default() };
		let layout = renderer.create_instance_layout(&[("instanceMatrix", 16)]).unwrap();
		let line_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1)]).unwrap();
		let camera = create_top_camera([0.0; 3]);
		const COUNT: usize = 1600;
		let draw_buffer = |renderer: &mut ToonRenderer, camera: &Camera3D, buffer: &ToonInstanceBuffer, options: ToonDrawOptions, count: usize| {
			let mut draw_queue = DrawQueue3D::new();
			draw_queue.add_mesh_instance_buffer(&mesh, buffer, count, options);
			CELL_UPLOADS.with(|uploads| uploads.borrow_mut().clear());
			let pixels = screen.draw(renderer, camera, &draw_queue);
			(pixels, CELL_UPLOADS.with(|uploads| uploads.borrow_mut().split_off(0)).iter().map(Vec::len).collect::<Vec<usize>>())
		};
		let draw_singles = |renderer: &mut ToonRenderer, options: ToonDrawOptions, count: usize| {
			let mut draw_queue = DrawQueue3D::new();
			for index in 0..count {
				draw_queue.add_mesh(&mesh, &create_stone_matrix(index, [0.0; 3]), options);
			}
			screen.draw(renderer, &camera, &draw_queue)
		};
		let lamp_list = create_lamps([0.0; 3]);
		renderer.set_point_lights(&lamp_list);

		// 1. 낱개와 같은 화면.
		for (name, options, instance_layout, line_values) in [("lit", lit_options, &layout, &[] as &[f32]), ("toon", toon_options, &layout, &[]), ("line", lit_options, &line_layout, &[1.0, 1.0, 1.0, 1.0, 7.0])] {
			let buffer = renderer.create_instance_buffer(gl, instance_layout, &create_stone_data(COUNT, line_values), ToonBufferUsage::Static).unwrap();
			let singles = draw_singles(&mut renderer, options, COUNT);
			let (whole, whole_uploads) = draw_buffer(&mut renderer, &camera, &buffer, options, COUNT);
			assert!(whole_uploads.is_empty() && count_different(&whole, &singles, 2) > 1000, "구역을 정하지 않으면 버퍼 전체로 고른다 {name}");
			renderer.set_instance_buffer_point_light_cell_size(&buffer, 8.0).unwrap();
			let (cells, _) = draw_buffer(&mut renderer, &camera, &buffer, options, COUNT);
			assert_eq!(count_different(&cells, &singles, 2), 0, "낱개로 그린 것과 같은 화면 {name}");
			assert_eq!(count_dark_lamps(&cells, &camera, &lamp_list), 0, "등불마다 그 아래가 밝다 {name}");
			assert_eq!(renderer.get_frame_statistics().draw_call_count, 1, "그리기 한 번 {name}");
			renderer.set_instance_buffer_point_light_cell_size(&buffer, 0.0).unwrap();
			assert_eq!(count_different(&draw_buffer(&mut renderer, &camera, &buffer, options, COUNT).0, &whole, 0), 0, "0 이면 다시 버퍼 전체로 고른다 {name}");
			renderer.delete_instance_buffer(gl, buffer);
		}

		// 2. 올리기.
		let buffer = renderer.create_instance_buffer(gl, &layout, &create_stone_data(COUNT, &[]), ToonBufferUsage::Dynamic).unwrap();
		renderer.set_instance_buffer_point_light_cell_size(&buffer, 8.0).unwrap();
		let (reference, first_uploads) = draw_buffer(&mut renderer, &camera, &buffer, lit_options, COUNT);
		assert_eq!(first_uploads, [COUNT * 4], "인스턴스마다 번호 넷을 한 번 올린다");
		assert!(draw_buffer(&mut renderer, &camera, &buffer, lit_options, COUNT).1.is_empty(), "그대로면 올리지 않는다");
		renderer.set_point_lights(&lamp_list.iter().map(|lamp| ToonPointLight { intensity: 1.5, ..*lamp }).collect::<Vec<_>>());
		assert!(draw_buffer(&mut renderer, &camera, &buffer, lit_options, COUNT).1.is_empty(), "밝기만 바뀌면 올리지 않는다");
		renderer.set_point_lights(&create_lamps([3.0, 0.0, 0.0]));
		let (moved, moved_uploads) = draw_buffer(&mut renderer, &camera, &buffer, lit_options, COUNT);
		assert_eq!(moved_uploads, [COUNT * 4], "빛이 옮겨지면 올린다");
		assert_eq!(count_different(&moved, &draw_singles(&mut renderer, lit_options, COUNT), 2), 0, "옮긴 빛도 낱개와 같은 화면");
		renderer.set_point_lights(&lamp_list);
		renderer.update_instance_buffer_range(gl, &buffer, 0, create_stone_matrix(COUNT - 1, [0.0; 3]).get_elements()).unwrap();
		renderer.update_instance_buffer_range(gl, &buffer, COUNT - 1, create_stone_matrix(0, [0.0; 3]).get_elements()).unwrap();
		let (swapped, swapped_uploads) = draw_buffer(&mut renderer, &camera, &buffer, lit_options, COUNT);
		assert_eq!((count_different(&swapped, &reference, 2), swapped_uploads), (0, vec![COUNT * 4]), "맞바꾼 인스턴스도 같은 화면");

		// 3. 옮김, 카메라 상대, 늘어난 버퍼, 껐다 켠 버퍼, 여덟 이하.
		let far_offset = [64.0, 4.0, -32.0];
		let far_options = ToonDrawOptions { world_offset: Some(far_offset), ..lit_options };
		renderer.set_point_lights(&create_lamps(far_offset));
		assert_eq!(count_different(&draw_buffer(&mut renderer, &create_top_camera(far_offset), &buffer, far_options, COUNT).0, &reference, 2), 0, "world_offset 으로 옮긴 버퍼");
		renderer.set_camera_relative_rendering(true);
		assert_eq!(count_different(&draw_buffer(&mut renderer, &create_top_camera(far_offset), &buffer, far_options, COUNT).0, &reference, 2), 0, "카메라 상대 그리기");
		assert!(draw_buffer(&mut renderer, &create_top_camera([far_offset[0] + 0.25, far_offset[1], far_offset[2]]), &buffer, far_options, COUNT).1.is_empty(), "렌더 원점만 옮기면 올리지 않는다");
		renderer.set_camera_relative_rendering(false);
		renderer.set_point_lights(&lamp_list);
		let grow_buffer = renderer.create_instance_buffer(gl, &layout, &create_stone_data(400, &[]), ToonBufferUsage::Dynamic).unwrap();
		renderer.set_instance_buffer_point_light_cell_size(&grow_buffer, 8.0).unwrap();
		assert_eq!(count_different(&draw_buffer(&mut renderer, &camera, &grow_buffer, lit_options, 400).0, &draw_singles(&mut renderer, lit_options, 400), 2), 0, "작은 버퍼");
		renderer.set_instance_buffer_point_light_cell_size(&grow_buffer, 0.0).unwrap();
		renderer.update_instance_buffer(gl, &grow_buffer, &create_stone_data(COUNT, &[]));
		draw_buffer(&mut renderer, &camera, &grow_buffer, lit_options, COUNT);
		renderer.set_instance_buffer_point_light_cell_size(&grow_buffer, 4.0).unwrap();
		assert_eq!(count_different(&draw_buffer(&mut renderer, &camera, &grow_buffer, lit_options, COUNT).0, &reference, 2), 0, "늘리고 다시 켠 버퍼");
		renderer.set_point_lights(&lamp_list[..8]);
		assert_eq!(count_different(&draw_buffer(&mut renderer, &camera, &grow_buffer, lit_options, COUNT).0, &draw_singles(&mut renderer, lit_options, COUNT), 2), 0, "여덟 이하의 빛");

		// 4. 맞지 않는 꼴과 크기.
		let offset_layout = renderer.create_instance_layout(&[("instanceOffset", 3)]).unwrap();
		let offset_buffer = renderer.create_instance_buffer(gl, &offset_layout, &[0.0; 3], ToonBufferUsage::Static).unwrap();
		let full_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("first", 1), ("second", 1), ("third", 1)]).unwrap();
		let full_buffer = renderer.create_instance_buffer(gl, &full_layout, &[0.0; 19], ToonBufferUsage::Static).unwrap();
		for (instance_buffer, cell_size) in [(&buffer, -1.0), (&buffer, f64::NAN), (&offset_buffer, 4.0), (&full_buffer, 4.0)] {
			assert!(renderer.set_instance_buffer_point_light_cell_size(instance_buffer, cell_size).is_err(), "맞지 않는 꼴과 크기 {cell_size}");
		}
		assert!(renderer.set_instance_buffer_point_light_cell_size(&full_buffer, 0.0).is_ok(), "0 은 어느 꼴이나 받는다");
	}

	// 원본 tests/graphics3d/foliagelightschrome.test.mjs 와 같은 장면, 같은 차례, 같은 번호 표. (testdata/foliagelights.json 은 원본의 같은 이름 파일을 베낀 것)
	#[test]
	fn cells_receive_their_own_point_lights() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, WIDTH, HEIGHT);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		renderer.set_light([-0.3, -1.0, -0.4], [0.0; 3], [0.03; 3], [0.03; 3]);
		let mut builder = MeshBuilder::new();
		let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
		builder.add_part(&create_faceted_chunk_geometry(0.45, &[1.0, 0.8, 1.1, 0.9], [1.3, 0.8, 0.8]), &Matrix4::create_translation(0.0, 0.3, 0.0), "#ffffff", part_options);
		let rock_mesh = Rc::new(renderer.create_mesh(gl, &builder.read_arrays()).unwrap());
		let mut tuft_options = GrassTuftOptions::default();
		tuft_options.blade_width = 0.12;
		tuft_options.height = 0.7;
		let tuft_mesh = Rc::new(renderer.create_mesh(gl, &create_grass_tuft_arrays(&tuft_options)).unwrap());
		let foliage_data = create_field_data();
		let lamp_list = create_lamps([0.0; 3]);
		let camera = create_top_camera([0.0; 3]);
		let lit_part = create_part(&rock_mesh, Some(Rc::new(LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.8, ..LitMaterialOptions::default() }))), ToonDrawOptions::default());
		let toon_part = FoliagePart { material: Some(Rc::new(ToonMaterial::new(ToonMaterialChunks { name: String::from("foliageLightToon"), ..ToonMaterialChunks::default() }))), ..FoliagePart::new(Rc::clone(&rock_mesh)) };
		let chunk_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("foliageLightChunk"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.y *= 1.0; }"), ..ToonMaterialChunks::default() });
		let chunk_part = FoliagePart { material: Some(Rc::new(chunk_material)), ..FoliagePart::new(Rc::clone(&rock_mesh)) };
		let unlit_part = create_part(&rock_mesh, Some(Rc::new(UnlitMaterial::new(UnlitMaterialOptions::default()))), ToonDrawOptions::default());
		let create_foliage = |parts: &[FoliagePart]| {
			let mut foliage = Foliage3D::new();
			foliage.set_type_levels(gl, 0, Some(vec![parts.to_vec()]));
			foliage
		};

		// 여덟 이하면 번호 버퍼가 없다.
		let lit_parts = [lit_part.clone()];
		let mut lit_foliage = create_foliage(&lit_parts);
		renderer.set_point_lights(&lamp_list[..8]);
		let (few_pixels, few_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera);
		assert!(few_uploads.is_empty() && lit_foliage.type_list[0].as_ref().unwrap().levels[0].view.buffer.as_ref().unwrap().point_light_lists.borrow().is_empty(), "여덟 이하면 번호 버퍼가 없다");
		assert_eq!(count_different(&few_pixels, &draw_field_singles(&screen, &mut renderer, &lit_parts, &foliage_data, &camera, [0.0; 3]), 2), 0, "여덟 이하는 낱개와 같은 화면");

		// 등불 49 개. 낱개로 그린 것과 같고, 드로우콜 수가 그대로고, 등불마다 그 아래가 밝다.
		for (name, part) in [("lit", lit_part.clone()), ("toon", toon_part.clone()), ("toon chunk", chunk_part), ("unlit", unlit_part)] {
			let parts = [part];
			let mut foliage = create_foliage(&parts);
			renderer.set_point_lights(&lamp_list[..1]);
			draw_field(&screen, &mut renderer, &mut foliage, &foliage_data, &camera);
			let single_draw_call_count = renderer.get_frame_statistics().draw_call_count;
			renderer.set_point_lights(&lamp_list);
			let (pixels, _) = draw_field(&screen, &mut renderer, &mut foliage, &foliage_data, &camera);
			assert_eq!(renderer.get_frame_statistics().draw_call_count, single_draw_call_count, "드로우콜 수가 그대로 {name}");
			assert_eq!(count_dark_lamps(&pixels, &camera, &lamp_list), 0, "등불마다 그 아래가 밝다 {name}");
			assert_eq!(count_different(&pixels, &draw_field_singles(&screen, &mut renderer, &parts, &foliage_data, &camera, [0.0; 3]), 2), 0, "낱개로 그린 것과 같은 화면 {name}");
			foliage.destroy(gl);
		}

		// 부분 둘이 번호 버퍼 하나를 한 번 올린다.
		let two_parts = [lit_part, FoliagePart { mesh: Rc::clone(&tuft_mesh), ..toon_part }];
		let mut parts_foliage = create_foliage(&two_parts);
		let (parts_pixels, parts_uploads) = draw_field(&screen, &mut renderer, &mut parts_foliage, &foliage_data, &camera);
		assert_eq!((renderer.get_frame_statistics().draw_call_count, parts_uploads.len(), parts_uploads[0].len()), (2, 1, 1600 * 4), "부분 둘이 번호 버퍼 하나");
		assert_eq!(count_different(&parts_pixels, &draw_field_singles(&screen, &mut renderer, &two_parts, &foliage_data, &camera, [0.0; 3]), 2), 0, "부분 둘도 낱개와 같은 화면");
		parts_foliage.destroy(gl);

		// 올리기와 원본의 번호 표.
		let (first_pixels, first_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera);
		assert!(renderer.get_frame_statistics().culled_point_light_count >= 41, "거른 점광 수");
		assert_eq!(first_uploads.len(), 1);
		let mut table = Vec::new();
		let mut value_offset = 0;
		for cell in foliage_data.read_type_cells(0).values() {
			let list = &first_uploads[0][value_offset..value_offset + 4];
			assert!(first_uploads[0][value_offset..value_offset + cell.ids.len() * 4].chunks_exact(4).all(|values| values == list), "한 칸은 같은 번호");
			table.push(list.iter().flat_map(|value| [*value as u32 % 4096, *value as u32 / 4096]).filter(|index| *index != 4095).collect::<Vec<u32>>());
			value_offset += cell.ids.len() * 4;
		}
		assert_eq!(table, serde_json::from_str::<Vec<Vec<u32>>>(include_str!("testdata/foliagelights.json")).unwrap(), "원본과 같은 번호");
		assert!(draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera).1.is_empty(), "가만히 있으면 올리지 않는다");
		renderer.set_point_lights(&lamp_list.iter().map(|lamp| ToonPointLight { intensity: lamp.intensity * 0.5, ..lamp.clone() }).collect::<Vec<_>>());
		let (dim_pixels, dim_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera);
		assert!(dim_uploads.is_empty() && count_different(&dim_pixels, &first_pixels, 2) > 0, "밝기만 바뀌면 올리지 않는다");
		renderer.set_point_lights(&lamp_list.iter().map(|lamp| ToonPointLight { position: [lamp.position[0] + 3.0, lamp.position[1], lamp.position[2]], ..lamp.clone() }).collect::<Vec<_>>());
		let (moved_pixels, moved_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera);
		assert_eq!(moved_uploads.len(), 1, "빛이 옮겨지면 올린다");
		assert_eq!(count_different(&moved_pixels, &draw_field_singles(&screen, &mut renderer, &lit_parts, &foliage_data, &camera, [0.0; 3]), 2), 0, "옮긴 뒤의 화면");
		renderer.set_point_lights(&lamp_list);
		let near_camera = create_camera([0.0, 5.0, 14.0], [0.0, 0.0, 2.0]);
		let (near_pixels, near_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &near_camera);
		let near_count = lit_foliage.get_statistics().instance_count;
		assert!(near_count < 1600 && near_uploads.len() == 1 && near_uploads[0].len() == near_count * 4, "칸이 달라지면 그 수만큼 올린다");
		assert_eq!(count_different(&near_pixels, &draw_field_singles(&screen, &mut renderer, &lit_parts, &foliage_data, &near_camera, [0.0; 3]), 2), 0, "칸이 달라진 뒤의 화면");

		// 옮긴 뿌리기와 카메라 상대 그리기.
		let reference = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera).0;
		let far_offset = [64.0, 4.0, -32.0];
		lit_foliage.set_position(far_offset[0], far_offset[1], far_offset[2]);
		renderer.set_point_lights(&create_lamps(far_offset));
		let far_camera = create_top_camera(far_offset);
		let far_pixels = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &far_camera).0;
		let far_single_pixels = draw_field_singles(&screen, &mut renderer, &lit_parts, &foliage_data, &far_camera, far_offset.map(|value| value as f32));
		assert_eq!(count_different(&far_pixels, &far_single_pixels, 2), 0, "옮긴 뿌리기");
		renderer.set_camera_relative_rendering(true);
		assert_eq!(count_different(&draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &far_camera).0, &reference, 2), 0, "카메라 상대 그리기");
		let shifted_camera = create_top_camera([far_offset[0] + 0.25, far_offset[1], far_offset[2]]);
		let (shifted_pixels, shifted_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &shifted_camera);
		assert!(shifted_uploads.is_empty(), "렌더 원점만 옮기면 올리지 않는다");
		assert_eq!(count_different(&shifted_pixels, &draw_field_singles(&screen, &mut renderer, &lit_parts, &foliage_data, &shifted_camera, far_offset.map(|value| value as f32)), 2), 0, "카메라 상대 그리기에서 옮긴 카메라");
		renderer.set_camera_relative_rendering(false);
		lit_foliage.set_position(0.0, 0.0, 0.0);
		renderer.set_point_lights(&lamp_list);

		// 바람. (시각은 번호를 바꾸지 않는다)
		let mut wind = FoliageWind::default();
		wind.strength = 0.4;
		lit_foliage.set_wind(Some(wind));
		lit_foliage.set_time(Some(1.0));
		assert_eq!(count_dark_lamps(&draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera).0, &camera, &lamp_list), 0, "바람이 불어도 등불마다 밝다");
		lit_foliage.set_time(Some(2.0));
		assert!(draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera).1.is_empty(), "바람의 시각은 번호를 올리지 않는다");
		lit_foliage.set_wind(None);

		// 빛 수 한도.
		renderer.set_point_light_limit(1);
		let (_, limited_uploads) = draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera);
		assert!(limited_uploads.len() == 1 && limited_uploads[0].chunks_exact(4).all(|values| values[1..].iter().all(|value| *value == 4095.0 + 4095.0 * 4096.0)), "한도 1 이면 칸마다 하나");
		renderer.set_point_light_limit(8);
		assert_eq!(count_different(&draw_field(&screen, &mut renderer, &mut lit_foliage, &foliage_data, &camera).0, &reference, 0), 0, "되돌리면 처음 화면");
		lit_foliage.destroy(gl);

		// 프로그램을 맡겨 짓는 동안에도 그린다. (그때는 뿌리기 전체가 같은 여덟을 받는다) 다 지으면 모두 밝다.
		renderer.set_async_program_build(true);
		let async_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("foliageLightAsync"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.99; }"), ..ToonMaterialChunks::default() });
		let mut async_foliage = create_foliage(&[FoliagePart { material: Some(Rc::new(async_material)), ..FoliagePart::new(Rc::clone(&rock_mesh)) }]);
		let mut dark_count = usize::MAX;
		for _ in 0..300 {
			let pixels = draw_field(&screen, &mut renderer, &mut async_foliage, &foliage_data, &camera).0;
			assert!(count_drawn(&pixels) > 1000, "짓는 동안에도 보인다");
			dark_count = count_dark_lamps(&pixels, &camera, &lamp_list);
			if dark_count == 0 {
				break;
			}
			std::thread::sleep(std::time::Duration::from_millis(10));
		}
		assert_eq!(dark_count, 0, "다 지으면 등불마다 밝다");
		async_foliage.destroy(gl);
	}
}
