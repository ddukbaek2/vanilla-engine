//==============================================================================
//! 뿌리 옮김 꺼내기. (안쪽용, 뿌리 관절의 옮김과 위 축 돌림을 클립에서 떼어 낸다, 원본 src/experimental/animation3d/rootmotion3d.js)
//! - 클립의 자취는 첫 자세를 기준으로 한 변환 C(t) = (위 축 돌림, 옮김)이다. 자세에서는 C(t) 를 거꾸로 걸어 몸을 제자리에 두고,
//!   프레임마다의 옮김은 C(앞 시각)의 역 x C(지금 시각)이다. 다 이으면 클립의 자취와 같다.
//! - 돌림은 반각의 사인과 코사인으로 들어, 잇고 뒤집는 데 삼각 함수를 쓰지 않는다.
//==============================================================================
use super::animationclip3d::AnimationClip3D;
use super::pose3d::Pose3D;
use super::posemath3d::{multiply_conjugate_quaternion, multiply_quaternion, normalize_quaternion, read_quaternion, rotate_vector, rotate_vector_inverse, write_values};
use super::skeleton3d::POSE3D_JOINT_VALUE_COUNT;
use crate::base::trigonometry;

//==============================================================================
/// 자취 변환 하나. (옮김과 위 축 돌림의 반각 사인, 코사인)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct RootTrace {
	/// 옮김.
	translation: [f64; 3],
	/// 반각의 사인.
	sine: f64,
	/// 반각의 코사인.
	cosine: f64,
}

impl RootTrace {
	//==============================================================================
	/// 단위 변환.
	//==============================================================================
	fn identity() -> RootTrace {
		RootTrace { translation: [0.0, 0.0, 0.0], sine: 0.0, cosine: 1.0 }
	}

	//==============================================================================
	/// 자취 변환 잇기. (결과 = 자신 x 오른쪽)
	//==============================================================================
	fn multiply(&self, right: &RootTrace) -> RootTrace {
		let turn_cosine = self.cosine * self.cosine - self.sine * self.sine;
		let turn_sine = 2.0 * self.sine * self.cosine;
		RootTrace {
			translation: [
				self.translation[0] + (right.translation[0] * turn_cosine + right.translation[2] * turn_sine),
				self.translation[1] + right.translation[1],
				self.translation[2] + (right.translation[2] * turn_cosine - right.translation[0] * turn_sine),
			],
			sine: self.sine * right.cosine + self.cosine * right.sine,
			cosine: self.cosine * right.cosine - self.sine * right.sine,
		}
	}

	//==============================================================================
	/// 자취 변환 뒤집기.
	//==============================================================================
	fn invert(&self) -> RootTrace {
		let sine = -self.sine;
		let cosine = self.cosine;
		let turn_cosine = cosine * cosine - sine * sine;
		let turn_sine = 2.0 * sine * cosine;
		let x = -self.translation[0];
		let z = -self.translation[2];
		RootTrace { translation: [x * turn_cosine + z * turn_sine, -self.translation[1], z * turn_cosine - x * turn_sine], sine, cosine }
	}
}

//==============================================================================
/// 뿌리 관절의 모델 공간 자리와 돌림.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct RootTransform {
	/// 자리.
	position: [f64; 3],
	/// 돌림.
	rotation: [f64; 4],
}

//==============================================================================
/// 뿌리 옮김 꺼내기.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct RootMotionExtractor3D {
	joint_index: usize,
	/// 뿌리 관절 부모의 모델 공간 값. (처음 자세)
	parent_values: [f64; POSE3D_JOINT_VALUE_COUNT],
	/// 가로(xz)를 꺼내는지.
	pub(crate) is_horizontal: bool,
	/// 세로(y)를 꺼내는지.
	pub(crate) is_vertical: bool,
	/// 위 축 돌림을 꺼내는지.
	pub(crate) is_rotation: bool,
}

impl RootMotionExtractor3D {
	//==============================================================================
	/// 생성. (처음 자세에서 부모의 모델 공간 값을 읽는다)
	//==============================================================================
	pub(crate) fn new(bind_pose: &mut Pose3D, joint_index: usize) -> RootMotionExtractor3D {
		let mut parent_values = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
		if let Some(parent_index) = bind_pose.get_skeleton().get_parent_index(joint_index) {
			bind_pose.update_model_transform_path(parent_index);
			let parent_offset = parent_index * POSE3D_JOINT_VALUE_COUNT;
			parent_values.copy_from_slice(&bind_pose.get_model_values()[parent_offset..parent_offset + POSE3D_JOINT_VALUE_COUNT]);
		}
		RootMotionExtractor3D { joint_index, parent_values, is_horizontal: true, is_vertical: false, is_rotation: true }
	}

	//==============================================================================
	/// 부모 기준 값을 모델 공간으로.
	//==============================================================================
	fn calculate_root_transform(&self, values: &[f64]) -> RootTransform {
		let parent_values = &self.parent_values;
		let parent_rotation = read_quaternion(parent_values, 3);
		let offset = rotate_vector(parent_rotation, [parent_values[7] * values[0], parent_values[8] * values[1], parent_values[9] * values[2]]);
		RootTransform {
			position: [parent_values[0] + offset[0], parent_values[1] + offset[1], parent_values[2] + offset[2]],
			rotation: multiply_quaternion(parent_rotation, read_quaternion(values, 3)),
		}
	}

	//==============================================================================
	/// 지금 모델 공간 값에서 자취 변환 셈하기.
	//==============================================================================
	fn calculate_trace(&self, start: &RootTransform, current: &RootTransform) -> RootTrace {
		// 첫 자세에서 지금 자세로 가는 돌림의 위 축 비틀림.
		let mut sine = 0.0;
		let mut cosine = 1.0;
		if self.is_rotation {
			let [start_x, start_y, start_z, start_w] = start.rotation;
			let [current_x, current_y, current_z, current_w] = current.rotation;
			sine = current_y * start_w - current_w * start_y + current_x * start_z - current_z * start_x;
			cosine = current_w * start_w + current_x * start_x + current_y * start_y + current_z * start_z;
			let length = (sine * sine + cosine * cosine).sqrt();
			if length > 0.0 {
				sine /= length;
				cosine /= length;
			}
			else {
				sine = 0.0;
				cosine = 1.0;
			}
		}
		let mut translation = [0.0, 0.0, 0.0];
		if self.is_horizontal {
			let turn_cosine = cosine * cosine - sine * sine;
			let turn_sine = 2.0 * sine * cosine;
			translation[0] = current.position[0] - (start.position[0] * turn_cosine + start.position[2] * turn_sine);
			translation[2] = current.position[2] - (start.position[2] * turn_cosine - start.position[0] * turn_sine);
		}
		if self.is_vertical {
			translation[1] = current.position[1] - start.position[1];
		}
		RootTrace { translation, sine, cosine }
	}

	//==============================================================================
	/// 클립 안의 몫에서 자취 변환 읽기.
	//==============================================================================
	fn read_trace(&self, clip: &AnimationClip3D, start: &RootTransform, cycle_ratio: f64) -> RootTrace {
		self.calculate_trace(start, &self.calculate_root_transform(&clip.sample_joint(cycle_ratio, self.joint_index)))
	}

	//==============================================================================
	/// 두 정규화 시간 사이의 옮김 셈하기. (옮김 x y z 와 위 축 돌림 라디안, 앞 시각의 몸 방향이 기준)
	//==============================================================================
	pub(crate) fn calculate_motion(&self, clip: &AnimationClip3D, previous_time: f64, current_time: f64) -> [f64; 4] {
		let start = self.calculate_root_transform(&clip.sample_joint(0.0, self.joint_index));
		let previous_trace = self.read_trace(clip, &start, clip.calculate_cycle_ratio(previous_time));
		let current_trace = self.read_trace(clip, &start, clip.calculate_cycle_ratio(current_time));

		// 넘은 바퀴 수만큼 한 바퀴의 변환을 곱한다.
		let loop_count = if clip.is_loop() {
			(current_time + clip.get_cycle_offset()).floor() - (previous_time + clip.get_cycle_offset()).floor()
		}
		else {
			0.0
		};
		let mut loop_trace = RootTrace::identity();
		if loop_count != 0.0 {
			let mut power_trace = self.read_trace(clip, &start, 1.0);
			if loop_count < 0.0 {
				power_trace = power_trace.invert();
			}

			// 두 배씩 곱한다.
			let mut remaining_count = loop_count.abs();
			while remaining_count >= 1.0 {
				if remaining_count % 2.0 >= 1.0 {
					loop_trace = loop_trace.multiply(&power_trace);
				}
				remaining_count = (remaining_count / 2.0).floor();
				power_trace = power_trace.multiply(&power_trace);
			}
		}
		let result = previous_trace.invert().multiply(&loop_trace).multiply(&current_trace);
		let angle = if result.cosine < 0.0 {
			2.0 * trigonometry::atan2(-result.sine, -result.cosine)
		}
		else {
			2.0 * trigonometry::atan2(result.sine, result.cosine)
		};
		[result.translation[0], result.translation[1], result.translation[2], angle]
	}

	//==============================================================================
	/// 푼 자세에서 옮김을 빼 제자리에 두기. (그 클립에서 막 푼 자세, 뿌리 관절만 고친다)
	//==============================================================================
	pub(crate) fn remove_motion(&self, clip: &AnimationClip3D, pose: &mut Pose3D) {
		let offset = self.joint_index * POSE3D_JOINT_VALUE_COUNT;
		let parent_values = &self.parent_values;
		let start = self.calculate_root_transform(&clip.sample_joint(0.0, self.joint_index));
		let current = self.calculate_root_transform(&pose.get_values()[offset..offset + POSE3D_JOINT_VALUE_COUNT]);
		let trace = self.calculate_trace(&start, &current);

		// 자취를 거꾸로 건 모델 공간 자리와 돌림.
		let sine = -trace.sine;
		let cosine = trace.cosine;
		let turn_cosine = cosine * cosine - sine * sine;
		let turn_sine = 2.0 * sine * cosine;
		let x = current.position[0] - trace.translation[0];
		let y = current.position[1] - trace.translation[1];
		let z = current.position[2] - trace.translation[2];
		let rotation = multiply_quaternion([0.0, sine, 0.0, cosine], current.rotation);

		// 부모 기준으로 되돌린다.
		let parent_rotation = read_quaternion(parent_values, 3);
		let position = rotate_vector_inverse(parent_rotation, [x * turn_cosine + z * turn_sine - parent_values[0], y - parent_values[1], z * turn_cosine - x * turn_sine - parent_values[2]]);
		let values = &mut pose.get_values_mut()[offset..offset + POSE3D_JOINT_VALUE_COUNT];
		for component_index in 0..3 {
			let parent_scale = parent_values[7 + component_index];
			values[component_index] = if parent_scale != 0.0 {
				position[component_index] / parent_scale
			}
			else {
				0.0
			};
		}
		write_values(values, 3, &normalize_quaternion(multiply_conjugate_quaternion(parent_rotation, rotation)));
	}
}
