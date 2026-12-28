//==============================================================================
//! 씬의 경계 상자와 저절로 맞추기. (안쪽용, Scene3D 가 부른다, GL 없음, 원본 src/graphics3d/scene3dbounds.js 와 같은 셈)
//! - 스킨 모형의 상자는 꼭짓점을 지금 자세로 옮겨 잰다. 관절마다의 구(SkinnedModel::get_bounding_sphere)는 넉넉해서 바닥에 세우거나 화면에 맞추면 뜨거나 작아진다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::trigonometry::{hypot_list, tan};
use crate::graphics3d::skinnedmodel::SkinnedModel;

//==============================================================================
/// 축에 나란한 경계 상자. (원본 { minimum, maximum }, Scene3D::get_bounds, SceneObject3D::get_bounds 와 get_model_bounds 가 준다)
///
/// # 예제
/// 상자의 높이
/// ```rust
/// use vanilla::SceneBounds3D;
///
/// let bounds = SceneBounds3D { minimum: [-1.0, 0.0, -1.0], maximum: [1.0, 1.8, 1.0] };
/// assert_eq!(bounds.maximum[1] - bounds.minimum[1], 1.8);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneBounds3D {
	/// 작은 쪽 구석. ([x, y, z])
	pub minimum: [f64; 3],
	/// 큰 쪽 구석. ([x, y, z])
	pub maximum: [f64; 3],
}

impl SceneBounds3D {
	//==============================================================================
	/// 점들의 상자. (점이 없으면 None)
	//==============================================================================
	pub(crate) fn from_points(points: impl Iterator<Item = [f64; 3]>) -> Option<SceneBounds3D> {
		points.fold(None, |bounds: Option<SceneBounds3D>, point| match bounds {
			Some(bounds) => {
				Some(SceneBounds3D { minimum: std::array::from_fn(|axis| bounds.minimum[axis].min(point[axis])), maximum: std::array::from_fn(|axis| bounds.maximum[axis].max(point[axis])) })
			}
			None => {
				Some(SceneBounds3D { minimum: point, maximum: point })
			}
		})
	}

	//==============================================================================
	/// 상자의 가운데.
	//==============================================================================
	pub(crate) fn read_center(&self) -> [f64; 3] {
		std::array::from_fn(|axis| (self.minimum[axis] + self.maximum[axis]) * 0.5)
	}

	//==============================================================================
	/// 상자를 두르는 구의 반지름. (반 대각선)
	//==============================================================================
	pub(crate) fn read_radius(&self) -> f64 {
		let half_extents: [f64; 3] = std::array::from_fn(|axis| (self.maximum[axis] - self.minimum[axis]) * 0.5);
		hypot_list(&half_extents)
	}

	//==============================================================================
	/// 상자의 여덟 귀.
	//==============================================================================
	fn read_corners(&self) -> [[f64; 3]; 8] {
		std::array::from_fn(|index| std::array::from_fn(|axis| if (index >> axis) & 1 == 0 { self.minimum[axis] } else { self.maximum[axis] }))
	}

	//==============================================================================
	/// 행렬로 옮긴 상자. (여덟 귀를 옮겨 두른다)
	//==============================================================================
	pub(crate) fn transform(&self, matrix: &Matrix4) -> SceneBounds3D {
		SceneBounds3D::from_points(self.read_corners().into_iter().map(|corner| {
			let point = matrix.transform_point(corner[0], corner[1], corner[2]);
			[point.x, point.y, point.z]
		})).unwrap_or(*self)
	}
}

//==============================================================================
/// 카메라 자리 맞추기의 결과. (원본 readFitView 가 주는 것, 원근이면 보이는 높이는 0)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct FitView {
	pub(crate) eye_position: [f64; 3],
	pub(crate) target_position: [f64; 3],
	pub(crate) orthographic_height: f64,
}

//==============================================================================
/// 맞출 카메라. (원본 readFitView 의 view)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct FitViewSource {
	pub(crate) eye_position: [f64; 3],
	pub(crate) target_position: [f64; 3],
	pub(crate) up_direction: [f64; 3],
	pub(crate) is_orthographic: bool,
	pub(crate) field_of_view: f64,
	pub(crate) aspect_ratio: f64,
	pub(crate) margin: f64,
}

//==============================================================================
/// 해 그림자 판이 덮을 자리. (ShadowMap::update_light_matrix 의 인자)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct FitShadow {
	pub(crate) focus_position: [f64; 3],
	pub(crate) extent: f64,
	pub(crate) near_distance: f64,
	pub(crate) far_distance: f64,
}

//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 상자 둘을 두르는 상자. (하나가 None 이면 다른 것)
//==============================================================================
pub(crate) fn unite_bounds(bounds: Option<SceneBounds3D>, other: Option<SceneBounds3D>) -> Option<SceneBounds3D> {
	match (bounds, other) {
		(Some(bounds), Some(other)) => {
			Some(SceneBounds3D { minimum: std::array::from_fn(|axis| bounds.minimum[axis].min(other.minimum[axis])), maximum: std::array::from_fn(|axis| bounds.maximum[axis].max(other.maximum[axis])) })
		}
		_ => {
			bounds.or(other)
		}
	}
}

//==============================================================================
/// 행렬로 옮긴 자리.
//==============================================================================
pub(crate) fn transform_position(matrix: &Matrix4, position: [f64; 3]) -> [f64; 3] {
	let point = matrix.transform_point(position[0], position[1], position[2]);
	[point.x, point.y, point.z]
}

//==============================================================================
/// 행렬로 돌리고 늘인 쪽. (길이를 맞추지 않는다)
//==============================================================================
pub(crate) fn transform_direction(matrix: &Matrix4, direction: [f64; 3]) -> [f64; 3] {
	let vector = matrix.transform_direction(direction[0], direction[1], direction[2]);
	[vector.x, vector.y, vector.z]
}

//==============================================================================
/// 스킨 모형의 지금 자세의 상자. (꼭짓점마다 관절 넷을 섞어 옮긴다, 모프는 보지 않는다)
///
/// # 인자
/// - `skinned_model`: 자세를 셈한 모형. (update 나 apply_pose 뒤)
///
/// # 돌려줌
/// 모형 좌표의 상자. (꼭짓점이 없으면 None)
//==============================================================================
pub(crate) fn read_skinned_bounds(skinned_model: &SkinnedModel) -> Option<SceneBounds3D> {
	let skin_list = skinned_model.get_skin_list();
	SceneBounds3D::from_points(skinned_model.get_drawable_list().iter().flat_map(|drawable| {
		let mesh_description = &drawable.mesh_description;
		let matrices = &skin_list[drawable.skin_index].joint_matrix_array;
		(0..mesh_description.positions.len() / 3).filter_map(move |vertex_index| {
			let position = &mesh_description.positions[vertex_index * 3..vertex_index * 3 + 3];
			let mut weight_sum = 0.0;
			let mut result = [0.0; 3];
			for slot in 0..4 {
				let weight = mesh_description.weights[vertex_index * 4 + slot];
				let offset = mesh_description.joints[vertex_index * 4 + slot] as usize * 16;
				if weight <= 0.0 || offset + 16 > matrices.len() {
					continue;
				}
				weight_sum += weight;
				for (axis, value) in result.iter_mut().enumerate() {
					*value += weight * (matrices[offset + axis] as f64 * position[0] + matrices[offset + axis + 4] as f64 * position[1] + matrices[offset + axis + 8] as f64 * position[2] + matrices[offset + axis + 12] as f64);
				}
			}
			(weight_sum > 0.0).then(|| result.map(|value| value / weight_sum))
		})
	}))
}

//==============================================================================
/// 물체의 fit 셈. (상자를 size 로 키우거나 줄이고 바닥 가운데를 원점에 놓는 배율과 옮김)
///
/// # 인자
/// - `bounds`: 모형의 기본 자세의 상자.
/// - `size`: 맞출 크기.
/// - `is_height`: 참이면 높이, 거짓이면 가장 긴 변. (씬 파일의 fit.axis 가 "height" 인지)
///
/// # 돌려줌
/// (배율, 배율을 건 뒤에 더할 옮김).
//==============================================================================
pub(crate) fn read_fit_transform(bounds: &SceneBounds3D, size: f64, is_height: bool) -> (f64, [f64; 3]) {
	let extents: [f64; 3] = std::array::from_fn(|axis| bounds.maximum[axis] - bounds.minimum[axis]);
	let extent = if is_height { extents[1] } else { extents[0].max(extents[1]).max(extents[2]) };
	let scale = if extent > 0.0 { size / extent } else { 1.0 };
	let center = bounds.read_center();
	(scale, [-center[0] * scale, -bounds.minimum[1] * scale, -center[2] * scale])
}

//==============================================================================
/// 상자가 화면에 다 들도록 카메라 자리 셈하기. (보는 쪽은 그대로, 보는 곳은 상자의 가운데)
/// - 원근은 여덟 귀가 모두 절두체 안에 드는 가장 가까운 거리다. 직교는 여덟 귀가 드는 보이는 높이다.
///
/// # 인자
/// - `bounds`: 월드의 상자.
/// - `view`: 맞출 카메라.
///
/// # 돌려줌
/// 맞춘 자리와 보이는 높이.
//==============================================================================
pub(crate) fn read_fit_view(bounds: &SceneBounds3D, view: &FitViewSource) -> FitView {
	let offset: [f64; 3] = std::array::from_fn(|axis| view.target_position[axis] - view.eye_position[axis]);
	let eye_distance = hypot_list(&offset);
	let forward = if eye_distance > 0.0 { offset.map(|value| value / eye_distance) } else { [0.0, 0.0, -1.0] };
	let right = read_normalized_cross(forward, view.up_direction, [1.0, 0.0, 0.0]);
	let up = read_normalized_cross(right, forward, [0.0, 1.0, 0.0]);
	let center = bounds.read_center();
	let radius = bounds.read_radius();
	let tangent_y = tan(view.field_of_view * 0.5);
	let tangent_x = tangent_y * view.aspect_ratio;
	let mut distance = 0.0f64;
	let mut height = 0.0f64;
	for corner in bounds.read_corners() {
		let relative: [f64; 3] = std::array::from_fn(|axis| corner[axis] - center[axis]);
		let horizontal = read_dot(relative, right).abs() * view.margin;
		let vertical = read_dot(relative, up).abs() * view.margin;
		let depth = read_dot(relative, forward);
		distance = distance.max(horizontal / tangent_x - depth).max(vertical / tangent_y - depth);
		height = height.max(vertical * 2.0).max(horizontal * 2.0 / view.aspect_ratio);
	}
	if view.is_orthographic {
		distance = eye_distance.max(radius * 2.0);
	}
	FitView { eye_position: std::array::from_fn(|axis| center[axis] - forward[axis] * distance), target_position: center, orthographic_height: if view.is_orthographic { height } else { 0.0 } }
}

//==============================================================================
/// 안쪽 곱.
//==============================================================================
fn read_dot(vector: [f64; 3], other: [f64; 3]) -> f64 {
	vector[0] * other[0] + vector[1] * other[1] + vector[2] * other[2]
}

//==============================================================================
/// 길이 1 로 맞춘 바깥 곱. (나란하면 대신 쓸 쪽)
//==============================================================================
fn read_normalized_cross(vector: [f64; 3], other: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
	let cross = [vector[1] * other[2] - vector[2] * other[1], vector[2] * other[0] - vector[0] * other[2], vector[0] * other[1] - vector[1] * other[0]];
	let length = hypot_list(&cross);
	if length > 0.000001 { cross.map(|value| value / length) } else { fallback }
}

//==============================================================================
/// 해 그림자 판이 덮을 자리 셈하기. (가로와 세로는 드리우는 것의 구, 깊이는 받는 것까지)
/// - 드리운 그림자는 빛에서 볼 때 드리우는 것과 같은 자리에 지므로 덮는 폭은 드리우는 것만 보면 된다. 앞뒤 깊이는 장면 전체가 들게 둔다. (뒤의 바닥이 그림자를 받게)
/// - 구로 덮으면 해를 돌려도 텍셀의 크기가 그대로다.
///
/// # 인자
/// - `caster_bounds`: 드리우는 것의 상자.
/// - `scene_bounds`: 장면 전체의 상자.
/// - `margin`: 반지름에 더할 여유의 비율.
///
/// # 돌려줌
/// ShadowMap::update_light_matrix 의 인자.
//==============================================================================
pub(crate) fn read_fit_shadow(caster_bounds: &SceneBounds3D, scene_bounds: &SceneBounds3D, margin: f64) -> FitShadow {
	let focus_position = caster_bounds.read_center();
	let extent = (caster_bounds.read_radius() * (1.0 + margin)).max(0.0001);
	let scene_center = scene_bounds.read_center();
	let center_offset: [f64; 3] = std::array::from_fn(|axis| scene_center[axis] - focus_position[axis]);
	let scene_distance = hypot_list(&center_offset);
	let half_depth = extent.max(scene_distance + scene_bounds.read_radius()) * 1.01;
	let near_distance = half_depth * 0.01;
	FitShadow { focus_position, extent, near_distance, far_distance: half_depth * 2.0 + near_distance }
}
