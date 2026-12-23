//==============================================================================
//! 자세 셈의 바탕 함수. (안쪽용, 원본 src/experimental/animation3d/posemath3d.js)
//! - 쿼터니언은 [x, y, z, w], 벡터는 [x, y, z] 다. 원본은 배열과 첫 칸을 받아 제자리에 적고, 여기서는 값으로 주고받는다.
//! - 원본과 셈의 차례가 같다. (두 엔진이 같은 비트를 내게, 삼각 함수는 base::trigonometry)
//==============================================================================
use crate::base::trigonometry;

// slerp 대신 선형으로 섞는 문턱. (Quaternion::slerp 와 같다)
const SLERP_LINEAR_THRESHOLD: f64 = 0.9995;

// 길이나 1 + 내적이 이보다 작으면 0 으로 본다.
pub(crate) const POSE_MATH_EPSILON: f64 = 1e-9;

//==============================================================================
/// 배열에서 벡터 읽기.
//==============================================================================
#[inline]
pub(crate) fn read_vector(values: &[f64], offset: usize) -> [f64; 3] {
	[values[offset], values[offset + 1], values[offset + 2]]
}

//==============================================================================
/// 배열에서 쿼터니언 읽기.
//==============================================================================
#[inline]
pub(crate) fn read_quaternion(values: &[f64], offset: usize) -> [f64; 4] {
	[values[offset], values[offset + 1], values[offset + 2], values[offset + 3]]
}

//==============================================================================
/// 배열에 값 적기.
//==============================================================================
#[inline]
pub(crate) fn write_values(values: &mut [f64], offset: usize, source: &[f64]) {
	values[offset..offset + source.len()].copy_from_slice(source);
}

//==============================================================================
/// 쿼터니언 곱. (left x right, 오른쪽 돌림을 먼저 건다)
//==============================================================================
#[inline]
pub(crate) fn multiply_quaternion(left: [f64; 4], right: [f64; 4]) -> [f64; 4] {
	let [left_x, left_y, left_z, left_w] = left;
	let [right_x, right_y, right_z, right_w] = right;
	[
		left_w * right_x + left_x * right_w + left_y * right_z - left_z * right_y,
		left_w * right_y - left_x * right_z + left_y * right_w + left_z * right_x,
		left_w * right_z + left_x * right_y - left_y * right_x + left_z * right_w,
		left_w * right_w - left_x * right_x - left_y * right_y - left_z * right_z,
	]
}

//==============================================================================
/// 켤레를 왼쪽에 곱하기. (left 의 거꾸로 돌림 x right, 단위 쿼터니언일 때 역과 같다)
//==============================================================================
#[inline]
pub(crate) fn multiply_conjugate_quaternion(left: [f64; 4], right: [f64; 4]) -> [f64; 4] {
	multiply_quaternion([-left[0], -left[1], -left[2], left[3]], right)
}

//==============================================================================
/// 쿼터니언 정규화. (길이가 0 이면 단위 쿼터니언)
//==============================================================================
#[inline]
pub(crate) fn normalize_quaternion(value: [f64; 4]) -> [f64; 4] {
	let [x, y, z, w] = value;
	let length = (x * x + y * y + z * z + w * w).sqrt();
	if length > 0.0 {
		return [x / length, y / length, z / length, w / length];
	}
	[0.0, 0.0, 0.0, 1.0]
}

//==============================================================================
/// 정규화 선형 섞기. (가까운 쪽으로 돈다)
//==============================================================================
#[inline]
pub(crate) fn lerp_quaternion(from: [f64; 4], to: [f64; 4], ratio: f64) -> [f64; 4] {
	let dot_product = from[0] * to[0] + from[1] * to[1] + from[2] * to[2] + from[3] * to[3];
	let from_weight = 1.0 - ratio;
	let to_weight = if dot_product < 0.0 {
		-ratio
	}
	else {
		ratio
	};
	normalize_quaternion([from[0] * from_weight + to[0] * to_weight, from[1] * from_weight + to[1] * to_weight, from[2] * from_weight + to[2] * to_weight, from[3] * from_weight + to[3] * to_weight])
}

//==============================================================================
/// 구면 선형 섞기. (Quaternion::slerp 와 같은 셈)
//==============================================================================
pub(crate) fn slerp_quaternion(from: [f64; 4], to: [f64; 4], ratio: f64) -> [f64; 4] {
	let mut to = to;
	let mut dot_product = from[0] * to[0] + from[1] * to[1] + from[2] * to[2] + from[3] * to[3];
	if dot_product < 0.0 {
		dot_product = -dot_product;
		to = [-to[0], -to[1], -to[2], -to[3]];
	}
	let mut from_weight = 1.0 - ratio;
	let mut to_weight = ratio;
	if dot_product < SLERP_LINEAR_THRESHOLD {
		let angle = trigonometry::acos(dot_product);
		let sine_angle = trigonometry::sin(angle);
		from_weight = trigonometry::sin((1.0 - ratio) * angle) / sine_angle;
		to_weight = trigonometry::sin(ratio * angle) / sine_angle;
	}
	normalize_quaternion([from[0] * from_weight + to[0] * to_weight, from[1] * from_weight + to[1] * to_weight, from[2] * from_weight + to[2] * to_weight, from[3] * from_weight + to[3] * to_weight])
}

//==============================================================================
/// 벡터 돌리기.
//==============================================================================
#[inline]
pub(crate) fn rotate_vector(rotation: [f64; 4], vector: [f64; 3]) -> [f64; 3] {
	let [rotation_x, rotation_y, rotation_z, rotation_w] = rotation;
	let [x, y, z] = vector;
	let cross_x = 2.0 * (rotation_y * z - rotation_z * y);
	let cross_y = 2.0 * (rotation_z * x - rotation_x * z);
	let cross_z = 2.0 * (rotation_x * y - rotation_y * x);
	[
		x + rotation_w * cross_x + (rotation_y * cross_z - rotation_z * cross_y),
		y + rotation_w * cross_y + (rotation_z * cross_x - rotation_x * cross_z),
		z + rotation_w * cross_z + (rotation_x * cross_y - rotation_y * cross_x),
	]
}

//==============================================================================
/// 벡터 거꾸로 돌리기. (단위 쿼터니언)
//==============================================================================
#[inline]
pub(crate) fn rotate_vector_inverse(rotation: [f64; 4], vector: [f64; 3]) -> [f64; 3] {
	rotate_vector([-rotation[0], -rotation[1], -rotation[2], rotation[3]], vector)
}

//==============================================================================
/// 벡터 정규화. (단위 벡터와 정규화하기 전의 길이, 길이가 0 이면 그대로 두고 0)
//==============================================================================
#[inline]
pub(crate) fn normalize_vector(vector: [f64; 3]) -> ([f64; 3], f64) {
	let [x, y, z] = vector;
	let length = (x * x + y * y + z * z).sqrt();
	if length > 0.0 {
		return ([x / length, y / length, z / length], length);
	}
	(vector, length)
}

//==============================================================================
/// 수직인 단위 벡터. (가장 짧은 칸의 축과 외적한다, 늘 같은 답)
//==============================================================================
pub(crate) fn calculate_perpendicular_vector(vector: [f64; 3]) -> [f64; 3] {
	let [x, y, z] = vector;
	let absolute_x = x.abs();
	let absolute_y = y.abs();
	let absolute_z = z.abs();
	let perpendicular = if absolute_x <= absolute_y && absolute_x <= absolute_z {
		[0.0, z, -y]
	}
	else if absolute_y <= absolute_z {
		[-z, 0.0, x]
	}
	else {
		[y, -x, 0.0]
	};
	normalize_vector(perpendicular).0
}

//==============================================================================
/// 한 방향을 다른 방향으로 옮기는 가장 짧은 돌림. (정반대면 받은 축의 수직인 몫으로 반 바퀴, 축이 없으면 아무 수직 축)
//==============================================================================
pub(crate) fn calculate_rotation_between(from: [f64; 3], to: [f64; 3], fallback_axis: Option<[f64; 3]>) -> [f64; 4] {
	let [from_x, from_y, from_z] = from;
	let [to_x, to_y, to_z] = to;
	let w = 1.0 + (from_x * to_x + from_y * to_y + from_z * to_z);
	if w >= POSE_MATH_EPSILON {
		return normalize_quaternion([from_y * to_z - from_z * to_y, from_z * to_x - from_x * to_z, from_x * to_y - from_y * to_x, w]);
	}
	if let Some([axis_x, axis_y, axis_z]) = fallback_axis {
		let along = axis_x * from_x + axis_y * from_y + axis_z * from_z;
		let (axis, axis_length) = normalize_vector([axis_x - from_x * along, axis_y - from_y * along, axis_z - from_z * along]);
		if axis_length >= POSE_MATH_EPSILON {
			return [axis[0], axis[1], axis[2], 0.0];
		}
	}
	let axis = calculate_perpendicular_vector(from);
	[axis[0], axis[1], axis[2], 0.0]
}
