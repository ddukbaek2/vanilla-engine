//==============================================================================
//! 3D 물리의 결정론 수학. (회전, 관성 텐서)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/physicsmath3d.js 와 같은 API, 같은 셈이다.
//! - 엔진 Quaternion::create_from_euler 는 f64::sin, cos 를 써서 끝자리가 운영체제마다 다르다. 물리에 넣을 회전은 여기 것으로 만들면
//!   원본의 같은 함수와 비트까지 같다. (코사인과 사인은 PhysicsMath2D 의 셈)
//==============================================================================
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;

//==============================================================================
/// 3D 물리의 결정론 수학.
///
/// # 예제
/// 축과 각도로 회전을 만들어 벡터 돌리기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::PhysicsMath3D;
///
/// let rotation = PhysicsMath3D::compute_rotation(Vector3::create(0.0, 1.0, 0.0), 0.5 * std::f64::consts::PI);
/// let rotated = PhysicsMath3D::rotate_vector(rotation, Vector3::create(1.0, 0.0, 0.0));
/// assert!((rotated.z + 1.0).abs() < 1e-15);
/// ```
//==============================================================================
pub struct PhysicsMath3D;

impl PhysicsMath3D {
	//==============================================================================
	/// 축과 각도의 회전 반환. (오른손 방향)
	///
	/// # 인자
	/// - `axis`: 도는 축. (길이는 맞추지 않아도 된다, 길이가 0 이면 회전 없음)
	/// - `angle`: 각도. (라디안)
	///
	/// # 돌려줌
	/// 단위 쿼터니언.
	//==============================================================================
	pub fn compute_rotation(axis: Vector3, angle: f64) -> Quaternion {
		let length = (axis.x * axis.x + axis.y * axis.y + axis.z * axis.z).sqrt();
		if !(length > 0.0) {
			return Quaternion::create(0.0, 0.0, 0.0, 1.0);
		}
		let half = PhysicsMath2D::compute_rotation(0.5 * angle);
		let scale = half.sine / length;
		Quaternion::create(axis.x * scale, axis.y * scale, axis.z * scale, half.cosine)
	}

	//==============================================================================
	/// 오일러 각의 회전 반환. (엔진 Quaternion::create_from_euler 와 같은 차례)
	///
	/// # 인자
	/// - `x_radian`: X 축 회전. (라디안)
	/// - `y_radian`: Y 축 회전. (라디안)
	/// - `z_radian`: Z 축 회전. (라디안)
	///
	/// # 돌려줌
	/// 단위 쿼터니언.
	//==============================================================================
	pub fn compute_euler_rotation(x_radian: f64, y_radian: f64, z_radian: f64) -> Quaternion {
		let half_x = PhysicsMath2D::compute_rotation(0.5 * x_radian);
		let half_y = PhysicsMath2D::compute_rotation(0.5 * y_radian);
		let half_z = PhysicsMath2D::compute_rotation(0.5 * z_radian);
		Quaternion::create(
			half_x.sine * half_y.cosine * half_z.cosine + half_x.cosine * half_y.sine * half_z.sine,
			half_x.cosine * half_y.sine * half_z.cosine - half_x.sine * half_y.cosine * half_z.sine,
			half_x.cosine * half_y.cosine * half_z.sine + half_x.sine * half_y.sine * half_z.cosine,
			half_x.cosine * half_y.cosine * half_z.cosine - half_x.sine * half_y.sine * half_z.sine,
		)
	}

	//==============================================================================
	/// 벡터 돌리기.
	///
	/// # 인자
	/// - `rotation`: 단위 쿼터니언.
	/// - `vector`: 돌릴 벡터.
	///
	/// # 돌려줌
	/// 돌린 벡터.
	//==============================================================================
	pub fn rotate_vector(rotation: Quaternion, vector: Vector3) -> Vector3 {
		let cross_x = 2.0 * (rotation.y * vector.z - rotation.z * vector.y);
		let cross_y = 2.0 * (rotation.z * vector.x - rotation.x * vector.z);
		let cross_z = 2.0 * (rotation.x * vector.y - rotation.y * vector.x);
		Vector3::create(
			vector.x + rotation.w * cross_x + (rotation.y * cross_z - rotation.z * cross_y),
			vector.y + rotation.w * cross_y + (rotation.z * cross_x - rotation.x * cross_z),
			vector.z + rotation.w * cross_z + (rotation.x * cross_y - rotation.y * cross_x),
		)
	}

	//==============================================================================
	/// 벡터를 거꾸로 돌리기. (rotate_vector 의 되돌림)
	///
	/// # 인자
	/// - `rotation`: 단위 쿼터니언.
	/// - `vector`: 돌릴 벡터.
	///
	/// # 돌려줌
	/// 거꾸로 돌린 벡터.
	//==============================================================================
	pub fn inverse_rotate_vector(rotation: Quaternion, vector: Vector3) -> Vector3 {
		let inverse = Quaternion::create(-rotation.x, -rotation.y, -rotation.z, rotation.w);
		PhysicsMath3D::rotate_vector(inverse, vector)
	}

	//==============================================================================
	/// 기준에서 본 상대 돌림 반환. (기준의 되돌림 x 돌림, 기준 뒤에 이것을 로컬로 이으면 rotation 이 된다)
	///
	/// # 인자
	/// - `base`: 기준 돌림. (단위 쿼터니언)
	/// - `rotation`: 돌림. (단위 쿼터니언)
	///
	/// # 돌려줌
	/// 상대 돌림.
	//==============================================================================
	pub fn compute_relative_rotation(base: Quaternion, rotation: Quaternion) -> Quaternion {
		Quaternion::create(
			base.w * rotation.x - base.x * rotation.w - base.y * rotation.z + base.z * rotation.y,
			base.w * rotation.y + base.x * rotation.z - base.y * rotation.w - base.z * rotation.x,
			base.w * rotation.z - base.x * rotation.y + base.y * rotation.x - base.z * rotation.w,
			base.w * rotation.w + base.x * rotation.x + base.y * rotation.y + base.z * rotation.z,
		)
	}

	//==============================================================================
	/// x 축을 axis 로, z 축을 second_axis 에 가장 가깝게 두는 회전 반환. (이음매 틀을 만들 때)
	///
	/// # 인자
	/// - `axis`: x 축이 갈 방향. (길이는 맞추지 않아도 된다, 길이가 0 이면 회전 없음)
	/// - `second_axis`: z 축이 갈 방향. (axis 와 나란하거나 None 이면 가장 짧은 회전 그대로)
	///
	/// # 돌려줌
	/// 단위 쿼터니언.
	//==============================================================================
	pub fn compute_frame_rotation(axis: Vector3, second_axis: Option<Vector3>) -> Quaternion {
		let length = (axis.x * axis.x + axis.y * axis.y + axis.z * axis.z).sqrt();
		if !(length > 0.0) {
			return Quaternion::create(0.0, 0.0, 0.0, 1.0);
		}
		let unit = Vector3::create(axis.x / length, axis.y / length, axis.z / length);
		// x 축에서 axis 까지 가장 짧은 회전. (거꾸로면 y 축 둘레 반 바퀴)
		let mut swing = Quaternion::create(0.0, 1.0, 0.0, 0.0);
		if unit.x > -0.999999 {
			let scale = 1.0 / (unit.y * unit.y + unit.z * unit.z + (1.0 + unit.x) * (1.0 + unit.x)).sqrt();
			swing = Quaternion::create(0.0, -unit.z * scale, unit.y * scale, (1.0 + unit.x) * scale);
		}
		let Some(second_axis) = second_axis else {
			return swing;
		};
		let side_y = PhysicsMath3D::rotate_vector(swing, Vector3::create(0.0, 1.0, 0.0));
		let side_z = PhysicsMath3D::rotate_vector(swing, Vector3::create(0.0, 0.0, 1.0));
		let along_y = second_axis.x * side_y.x + second_axis.y * side_y.y + second_axis.z * side_y.z;
		let along_z = second_axis.x * side_z.x + second_axis.y * side_z.y + second_axis.z * side_z.z;
		let twist = PhysicsMath3D::compute_rotation(unit, PhysicsMath2D::compute_atan2(-along_y, along_z));
		Quaternion::create(
			twist.w * swing.x + twist.x * swing.w + twist.y * swing.z - twist.z * swing.y,
			twist.w * swing.y - twist.x * swing.z + twist.y * swing.w + twist.z * swing.x,
			twist.w * swing.z + twist.x * swing.y - twist.y * swing.x + twist.z * swing.w,
			twist.w * swing.w - twist.x * swing.x - twist.y * swing.y - twist.z * swing.z,
		)
	}
}

//==============================================================================
/// 관성 텐서. (대칭 3x3, 여섯 값, 바깥 값은 부호를 넣은 행렬 값 그대로)
///
/// # 예제
/// 상자의 관성으로 각운동량 셈하기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::InertiaTensor3D;
///
/// let tensor = InertiaTensor3D::create(2.0, 3.0, 4.0, 0.0, 0.0, 0.0);
/// let momentum = tensor.multiply_vector(Vector3::create(1.0, 1.0, 1.0));
/// assert_eq!(momentum, Vector3::create(2.0, 3.0, 4.0));
/// assert!((tensor.inverse().yy - 1.0 / 3.0).abs() < 1e-15);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InertiaTensor3D {
	/// x 축 관성.
	pub xx: f64,
	/// y 축 관성.
	pub yy: f64,
	/// z 축 관성.
	pub zz: f64,
	/// xy 칸.
	pub xy: f64,
	/// xz 칸.
	pub xz: f64,
	/// yz 칸.
	pub yz: f64,
}

impl InertiaTensor3D {
	//==============================================================================
	/// 생성. (모두 0)
	///
	/// # 돌려줌
	/// 여섯 값이 0 인 텐서.
	//==============================================================================
	pub fn new() -> InertiaTensor3D {
		InertiaTensor3D::default()
	}

	//==============================================================================
	/// 여섯 값으로 만들기.
	///
	/// # 인자
	/// - `xx`: x 축 관성.
	/// - `yy`: y 축 관성.
	/// - `zz`: z 축 관성.
	/// - `xy`: xy 칸.
	/// - `xz`: xz 칸.
	/// - `yz`: yz 칸.
	///
	/// # 돌려줌
	/// 새 텐서.
	//==============================================================================
	pub fn create(xx: f64, yy: f64, zz: f64, xy: f64, xz: f64, yz: f64) -> InertiaTensor3D {
		InertiaTensor3D {
			xx,
			yy,
			zz,
			xy,
			xz,
			yz,
		}
	}

	//==============================================================================
	/// 여섯 칸 배열로. (xx yy zz xy xz yz)
	//==============================================================================
	fn to_array(self) -> [f64; 6] {
		[self.xx, self.yy, self.zz, self.xy, self.xz, self.yz]
	}

	//==============================================================================
	/// 벡터 곱하기.
	///
	/// # 인자
	/// - `vector`: 곱할 벡터. (각속도)
	///
	/// # 돌려줌
	/// 텐서 x 벡터. (각운동량)
	//==============================================================================
	pub fn multiply_vector(&self, vector: Vector3) -> Vector3 {
		Vector3::create(
			self.xx * vector.x + self.xy * vector.y + self.xz * vector.z,
			self.xy * vector.x + self.yy * vector.y + self.yz * vector.z,
			self.xz * vector.x + self.yz * vector.y + self.zz * vector.z,
		)
	}

	//==============================================================================
	/// 역텐서 반환.
	///
	/// # 돌려줌
	/// 역텐서. (뒤집을 수 없으면 모두 0)
	//==============================================================================
	pub fn inverse(&self) -> InertiaTensor3D {
		let mut target = [0.0; 6];
		invert_symmetric(&self.to_array(), &mut target);
		InertiaTensor3D::create(target[0], target[1], target[2], target[3], target[4], target[5])
	}

	//==============================================================================
	/// 돌린 텐서 반환. (회전 x 텐서 x 회전의 전치)
	///
	/// # 인자
	/// - `rotation`: 단위 쿼터니언.
	///
	/// # 돌려줌
	/// 돌린 텐서.
	//==============================================================================
	pub fn rotate(&self, rotation: Quaternion) -> InertiaTensor3D {
		let mut target = [0.0; 6];
		let mut matrix = [0.0; 9];
		write_rotation_matrix(rotation.x, rotation.y, rotation.z, rotation.w, &mut matrix, 0);
		rotate_symmetric(&matrix, 0, &self.to_array(), &mut target, 0);
		InertiaTensor3D::create(target[0], target[1], target[2], target[3], target[4], target[5])
	}
}

//==============================================================================
/// 쿼터니언의 회전 행렬 쓰기. (줄 먼저 아홉 값)
//==============================================================================
pub(crate) fn write_rotation_matrix(x: f64, y: f64, z: f64, w: f64, target: &mut [f64], offset: usize) {
	let x2 = x + x;
	let y2 = y + y;
	let z2 = z + z;
	let xx = x * x2;
	let yy = y * y2;
	let zz = z * z2;
	let xy = x * y2;
	let xz = x * z2;
	let yz = y * z2;
	let wx = w * x2;
	let wy = w * y2;
	let wz = w * z2;
	target[offset] = 1.0 - (yy + zz);
	target[offset + 1] = xy - wz;
	target[offset + 2] = xz + wy;
	target[offset + 3] = xy + wz;
	target[offset + 4] = 1.0 - (xx + zz);
	target[offset + 5] = yz - wx;
	target[offset + 6] = xz - wy;
	target[offset + 7] = yz + wx;
	target[offset + 8] = 1.0 - (xx + yy);
}

//==============================================================================
/// 대칭 행렬 돌리기. (행렬 x 대칭 x 행렬의 전치, 대칭은 xx yy zz xy xz yz 차례)
//==============================================================================
pub(crate) fn rotate_symmetric(matrix: &[f64], matrix_offset: usize, source: &[f64], target: &mut [f64], target_offset: usize) {
	let m00 = matrix[matrix_offset];
	let m01 = matrix[matrix_offset + 1];
	let m02 = matrix[matrix_offset + 2];
	let m10 = matrix[matrix_offset + 3];
	let m11 = matrix[matrix_offset + 4];
	let m12 = matrix[matrix_offset + 5];
	let m20 = matrix[matrix_offset + 6];
	let m21 = matrix[matrix_offset + 7];
	let m22 = matrix[matrix_offset + 8];
	let xx = source[0];
	let yy = source[1];
	let zz = source[2];
	let xy = source[3];
	let xz = source[4];
	let yz = source[5];
	let t00 = m00 * xx + m01 * xy + m02 * xz;
	let t01 = m00 * xy + m01 * yy + m02 * yz;
	let t02 = m00 * xz + m01 * yz + m02 * zz;
	let t10 = m10 * xx + m11 * xy + m12 * xz;
	let t11 = m10 * xy + m11 * yy + m12 * yz;
	let t12 = m10 * xz + m11 * yz + m12 * zz;
	let t20 = m20 * xx + m21 * xy + m22 * xz;
	let t21 = m20 * xy + m21 * yy + m22 * yz;
	let t22 = m20 * xz + m21 * yz + m22 * zz;
	target[target_offset] = t00 * m00 + t01 * m01 + t02 * m02;
	target[target_offset + 1] = t10 * m10 + t11 * m11 + t12 * m12;
	target[target_offset + 2] = t20 * m20 + t21 * m21 + t22 * m22;
	target[target_offset + 3] = t00 * m10 + t01 * m11 + t02 * m12;
	target[target_offset + 4] = t00 * m20 + t01 * m21 + t02 * m22;
	target[target_offset + 5] = t10 * m20 + t11 * m21 + t12 * m22;
}

//==============================================================================
/// 대칭 행렬 뒤집기. (뒤집을 수 없으면 모두 0 을 쓰고 거짓)
//==============================================================================
pub(crate) fn invert_symmetric(source: &[f64], target: &mut [f64]) -> bool {
	let xx = source[0];
	let yy = source[1];
	let zz = source[2];
	let xy = source[3];
	let xz = source[4];
	let yz = source[5];
	let cofactor_xx = yy * zz - yz * yz;
	let cofactor_xy = xz * yz - xy * zz;
	let cofactor_xz = xy * yz - xz * yy;
	let determinant = xx * cofactor_xx + xy * cofactor_xy + xz * cofactor_xz;
	if !(determinant > 0.0) {
		for index in 0..6 {
			target[index] = 0.0;
		}
		return false;
	}
	let inverse_determinant = 1.0 / determinant;
	target[0] = cofactor_xx * inverse_determinant;
	target[1] = (xx * zz - xz * xz) * inverse_determinant;
	target[2] = (xx * yy - xy * xy) * inverse_determinant;
	target[3] = cofactor_xy * inverse_determinant;
	target[4] = cofactor_xz * inverse_determinant;
	target[5] = (xy * xz - xx * yz) * inverse_determinant;
	true
}

//==============================================================================
/// 셈에 넣어도 되는 수의 한도. (제곱하고 곱해도 넘치지 않는 크기)
//==============================================================================
const MAXIMUM_USABLE_NUMBER: f64 = 1000000000000000.0;

//==============================================================================
/// 셈에 넣어도 되는 수인지. (NaN, 무한, 한도보다 큰 수가 아닌지)
//==============================================================================
#[inline]
pub(crate) fn is_usable_number(value: f64) -> bool {
	value >= -MAXIMUM_USABLE_NUMBER && value <= MAXIMUM_USABLE_NUMBER
}

//==============================================================================
/// 셈에 넣어도 되는 벡터인지.
//==============================================================================
#[inline]
pub(crate) fn is_usable_vector(vector: Vector3) -> bool {
	is_usable_number(vector.x) && is_usable_number(vector.y) && is_usable_number(vector.z)
}

//==============================================================================
/// 셈에 넣어도 되는 돌림인지. (길이가 0 이어도 받는다)
//==============================================================================
#[inline]
pub(crate) fn is_usable_rotation(rotation: Quaternion) -> bool {
	is_usable_number(rotation.x) && is_usable_number(rotation.y) && is_usable_number(rotation.z) && is_usable_number(rotation.w)
}

//==============================================================================
/// 셈에 넣어도 되는 수면 그대로, 아니면 대신할 수.
//==============================================================================
#[inline]
pub(crate) fn choose_usable_number(value: f64, fallback: f64) -> f64 {
	if is_usable_number(value) {
		value
	}
	else {
		fallback
	}
}

//==============================================================================
/// NaN 이 아니면 그대로, NaN 이면 대신할 수. (무한이어도 되는 한도 값에)
//==============================================================================
#[inline]
pub(crate) fn choose_number(value: f64, fallback: f64) -> f64 {
	if value.is_nan() {
		fallback
	}
	else {
		value
	}
}
