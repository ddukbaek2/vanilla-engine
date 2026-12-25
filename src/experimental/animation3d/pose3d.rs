//==============================================================================
//! 3D 자세와 뼈 마스크. (관절마다의 이동, 회전, 크기와 모프 가중치, 섞기와 더하기, 원본 src/experimental/animation3d/pose3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 섞기는 이동과 크기는 선형, 회전은 가까운 쪽으로 도는 정규화 선형이다. (유니티, 언리얼의 블렌드 트리와 같은 꼴)
//! - 배열을 지을 때 한 번만 할당하고, 섞고 얹고 푸는 동안에는 새로 할당하지 않는다.
//==============================================================================
use super::posemath3d::{lerp_quaternion, multiply_conjugate_quaternion, multiply_quaternion, normalize_quaternion, read_quaternion, rotate_vector, write_values};
use super::skeleton3d::{Skeleton3D, POSE3D_JOINT_VALUE_COUNT};
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use crate::graphics3d::skinnedmodel::SkinnedModel;
use std::rc::Rc;

//==============================================================================
/// 뼈 마스크. (관절마다의 몫 0 ~ 1, 층이나 섞기가 닿는 뼈를 고른다)
/// - 유니티의 아바타 마스크, 언리얼의 블렌드 마스크 자리다. 몫이 0 인 관절은 섞어도 그대로다.
///
/// # 예제
/// 상체만 고르기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{PoseMask3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 0.2, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("hips", None), create_joint("leg", Some(0)), create_joint("spine", Some(0)), create_joint("arm", Some(2))], Vec::new()));
/// let mut upper_body_mask = PoseMask3D::new(skeleton.clone(), 0.0);
/// upper_body_mask.set_branch_weight(skeleton.find_joint_index("spine").expect("spine"), 1.0);
/// assert_eq!(upper_body_mask.get_weights(), &[0.0, 0.0, 1.0, 1.0]);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct PoseMask3D {
	skeleton: Rc<Skeleton3D>,
	/// 관절마다의 몫.
	weights: Vec<f64>,
}

impl PoseMask3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `default_weight`: 모든 관절의 처음 몫. (0 ~ 1)
	///
	/// # 돌려줌
	/// 새 마스크.
	//==============================================================================
	pub fn new(skeleton: Rc<Skeleton3D>, default_weight: f64) -> PoseMask3D {
		let weights = vec![js_min(js_max(default_weight, 0.0), 1.0); skeleton.get_joint_count()];
		PoseMask3D { skeleton, weights }
	}

	//==============================================================================
	/// 관절 하나의 몫 설정.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호. (없는 번호면 무시한다)
	/// - `weight`: 몫. (0 ~ 1 로 자른다)
	//==============================================================================
	pub fn set_joint_weight(&mut self, joint_index: usize, weight: f64) {
		if let Some(joint_weight) = self.weights.get_mut(joint_index) {
			*joint_weight = js_min(js_max(weight, 0.0), 1.0);
		}
	}

	//==============================================================================
	/// 관절과 그 자손의 몫 설정.
	///
	/// # 인자
	/// - `joint_index`: 가지의 첫 관절 번호.
	/// - `weight`: 몫. (0 ~ 1 로 자른다)
	//==============================================================================
	pub fn set_branch_weight(&mut self, joint_index: usize, weight: f64) {
		for index in 0..self.weights.len() {
			if self.skeleton.is_ancestor(joint_index, index) {
				self.set_joint_weight(index, weight);
			}
		}
	}

	//==============================================================================
	/// 관절 하나의 몫 반환.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 몫. (없는 번호면 0)
	//==============================================================================
	pub fn get_joint_weight(&self, joint_index: usize) -> f64 {
		self.weights.get(joint_index).copied().unwrap_or(0.0)
	}

	//==============================================================================
	/// 모든 몫 반환.
	///
	/// # 돌려줌
	/// 관절마다의 몫.
	//==============================================================================
	pub fn get_weights(&self) -> &[f64] {
		&self.weights
	}
}

//==============================================================================
/// 3D 자세. (뼈대 하나의 관절마다 부모 기준 이동, 회전, 크기)
/// - 지으면 뼈대의 처음 자세다. SkinnedModel 에는 apply_to 로 건다.
/// - 더하기(additive) 자세는 기준 자세와의 차이다. 이동은 뺀 값, 회전은 기준을 거꾸로 돌린 것에 곱한 값, 크기는 나눈 값이고,
///   차이가 없는 자세(set_to_additive_identity)를 얹으면 아무것도 바뀌지 않는다.
/// - 모델 공간 자리와 돌림은 get_model_position, get_model_rotation 이 부모를 거슬러 그때 셈한다.
///   부모의 크기가 축마다 다르고 돌아가 있을 때 생기는 기울임(shear)은 담지 않는다.
///
/// # 예제
/// 두 자세를 반씩 섞고 그 위에 더하기 자세 얹기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{Pose3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 1.0, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("body", None), create_joint("head", Some(0))], Vec::new()));
/// let stand_pose = Pose3D::new(skeleton.clone());
/// let mut lean_pose = Pose3D::new(skeleton.clone());
/// lean_pose.set_joint_rotation(0, Quaternion::create_from_euler(0.0, 0.0, 0.8));
///
/// let mut nod_pose = Pose3D::new(skeleton.clone());
/// nod_pose.set_joint_rotation(1, Quaternion::create_from_euler(0.3, 0.0, 0.0));
/// nod_pose.make_additive(&stand_pose);
///
/// let mut pose = Pose3D::new(skeleton);
/// pose.blend(&lean_pose, 0.5, None);
/// pose.add_additive(&nod_pose, 1.0, None);
/// let head_position = pose.get_model_position(1);
/// assert!((head_position.y - (1.0 + 0.4f64.cos())).abs() < 1.0e-9);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Pose3D {
	skeleton: Rc<Skeleton3D>,
	/// 관절마다 열 칸. (부모 기준)
	values: Vec<f64>,
	/// 관절마다 열 칸. (모델 공간, update_model_transform 이 채운다)
	model_values: Vec<f64>,
	/// 모프 가중치.
	morph_weights: Vec<f64>,
	/// 모프 자리마다 클립이 움직였는지. (움직인 자리만 모델에 건다)
	is_morph_driven_list: Vec<bool>,
	/// 쌓은 무게의 합.
	accumulated_weight: f64,
}

impl Pose3D {
	//==============================================================================
	/// 생성. (처음 자세)
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	///
	/// # 돌려줌
	/// 뼈대의 처음 자세.
	//==============================================================================
	pub fn new(skeleton: Rc<Skeleton3D>) -> Pose3D {
		let values = skeleton.get_bind_values().to_vec();
		let model_values = vec![0.0; values.len()];
		let morph_weights = skeleton.get_bind_morph_weights().to_vec();
		let is_morph_driven_list = vec![false; skeleton.get_morph_slots().len()];
		Pose3D { skeleton, values, model_values, morph_weights, is_morph_driven_list, accumulated_weight: 0.0 }
	}

	//==============================================================================
	/// 뼈대 반환.
	///
	/// # 돌려줌
	/// 뼈대.
	//==============================================================================
	pub fn get_skeleton(&self) -> &Rc<Skeleton3D> {
		&self.skeleton
	}

	//==============================================================================
	/// 값 배열 반환.
	///
	/// # 돌려줌
	/// 관절마다 POSE3D_JOINT_VALUE_COUNT 칸. (이동 x y z, 회전 x y z w, 크기 x y z)
	//==============================================================================
	pub fn get_values(&self) -> &[f64] {
		&self.values
	}

	//==============================================================================
	/// 값 배열 반환. (변경용, 원본은 살아 있는 배열을 내준다)
	///
	/// # 돌려줌
	/// 고치면 자세가 바뀌는 배열.
	//==============================================================================
	pub fn get_values_mut(&mut self) -> &mut [f64] {
		&mut self.values
	}

	//==============================================================================
	/// 모프 가중치 배열 반환.
	///
	/// # 돌려줌
	/// Skeleton3D::get_morph_slots 의 자리 차례.
	//==============================================================================
	pub fn get_morph_weights(&self) -> &[f64] {
		&self.morph_weights
	}

	//==============================================================================
	/// 모프 가중치 배열 반환. (변경용)
	///
	/// # 돌려줌
	/// 고치면 자세가 바뀌는 배열.
	//==============================================================================
	pub fn get_morph_weights_mut(&mut self) -> &mut [f64] {
		&mut self.morph_weights
	}

	//==============================================================================
	/// 모프 자리를 움직였는지 설정. (참인 자리만 섞기와 apply_to 에 든다)
	///
	/// # 인자
	/// - `slot_index`: 모프 자리 번호. (Skeleton3D::get_morph_slots 의 차례)
	/// - `is_driven`: 움직였으면 참.
	//==============================================================================
	pub fn set_morph_driven(&mut self, slot_index: usize, is_driven: bool) {
		if let Some(is_morph_driven) = self.is_morph_driven_list.get_mut(slot_index) {
			*is_morph_driven = is_driven;
		}
	}

	//==============================================================================
	/// 모프 자리를 움직였는지 반환.
	///
	/// # 인자
	/// - `slot_index`: 모프 자리 번호.
	///
	/// # 돌려줌
	/// 클립이나 set_morph_driven 이 움직인 자리면 참.
	//==============================================================================
	pub fn is_morph_driven(&self, slot_index: usize) -> bool {
		self.is_morph_driven_list.get(slot_index).copied().unwrap_or(false)
	}

	//==============================================================================
	/// 처음 자세로 되돌리기.
	//==============================================================================
	pub fn set_to_bind(&mut self) {
		self.values.copy_from_slice(self.skeleton.get_bind_values());
		self.morph_weights.copy_from_slice(self.skeleton.get_bind_morph_weights());
		self.is_morph_driven_list.fill(false);
	}

	//==============================================================================
	/// 차이가 없는 더하기 자세로 되돌리기. (이동 0, 회전 없음, 크기 1, 모프 0)
	//==============================================================================
	pub fn set_to_additive_identity(&mut self) {
		for joint_values in self.values.chunks_exact_mut(POSE3D_JOINT_VALUE_COUNT) {
			joint_values.copy_from_slice(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
		}
		self.morph_weights.fill(0.0);
		self.is_morph_driven_list.fill(false);
	}

	//==============================================================================
	/// 다른 자세 베끼기.
	///
	/// # 인자
	/// - `other`: 같은 뼈대의 자세.
	//==============================================================================
	pub fn copy_from(&mut self, other: &Pose3D) {
		self.values.copy_from_slice(&other.values);
		self.morph_weights.copy_from_slice(&other.morph_weights);
		self.is_morph_driven_list.copy_from_slice(&other.is_morph_driven_list);
	}

	//==============================================================================
	/// 관절 이동 반환. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 이동.
	//==============================================================================
	pub fn get_joint_translation(&self, joint_index: usize) -> Vector3 {
		let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
		Vector3::create(self.values[offset], self.values[offset + 1], self.values[offset + 2])
	}

	//==============================================================================
	/// 관절 이동 설정. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	/// - `translation`: 이동.
	//==============================================================================
	pub fn set_joint_translation(&mut self, joint_index: usize, translation: Vector3) {
		write_values(&mut self.values, joint_index * POSE3D_JOINT_VALUE_COUNT, &[translation.x, translation.y, translation.z]);
	}

	//==============================================================================
	/// 관절 회전 반환. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 회전.
	//==============================================================================
	pub fn get_joint_rotation(&self, joint_index: usize) -> Quaternion {
		let [x, y, z, w] = read_quaternion(&self.values, joint_index * POSE3D_JOINT_VALUE_COUNT + 3);
		Quaternion::create(x, y, z, w)
	}

	//==============================================================================
	/// 관절 회전 설정. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	/// - `rotation`: 회전. (단위 쿼터니언)
	//==============================================================================
	pub fn set_joint_rotation(&mut self, joint_index: usize, rotation: Quaternion) {
		write_values(&mut self.values, joint_index * POSE3D_JOINT_VALUE_COUNT + 3, &[rotation.x, rotation.y, rotation.z, rotation.w]);
	}

	//==============================================================================
	/// 관절 크기 반환. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 크기.
	//==============================================================================
	pub fn get_joint_scale(&self, joint_index: usize) -> Vector3 {
		let offset = joint_index * POSE3D_JOINT_VALUE_COUNT + 7;
		Vector3::create(self.values[offset], self.values[offset + 1], self.values[offset + 2])
	}

	//==============================================================================
	/// 관절 크기 설정. (부모 기준)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	/// - `scale`: 크기.
	//==============================================================================
	pub fn set_joint_scale(&mut self, joint_index: usize, scale: Vector3) {
		write_values(&mut self.values, joint_index * POSE3D_JOINT_VALUE_COUNT + 7, &[scale.x, scale.y, scale.z]);
	}

	//==============================================================================
	/// 다른 자세로 섞어 가기.
	///
	/// # 인자
	/// - `other`: 같은 뼈대의 자세.
	/// - `weight`: 다른 자세의 몫. (0 이면 그대로, 1 이면 다른 자세, 밖이면 자른다)
	/// - `mask`: 관절마다 곱할 몫. (None 이면 모든 관절)
	//==============================================================================
	pub fn blend(&mut self, other: &Pose3D, weight: f64, mask: Option<&PoseMask3D>) {
		let mask_weights = mask.map(|mask| mask.get_weights());
		let joint_count = self.values.len() / POSE3D_JOINT_VALUE_COUNT;
		for joint_index in 0..joint_count {
			let joint_weight = calculate_masked_weight(weight, mask_weights, joint_index);
			if !(joint_weight > 0.0) {
				continue;
			}
			let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
			let other_values = &other.values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
			let values = &mut self.values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
			if joint_weight >= 1.0 {
				values.copy_from_slice(other_values);
				continue;
			}
			for component_index in 0..3 {
				let scale_index = 7 + component_index;
				values[component_index] += (other_values[component_index] - values[component_index]) * joint_weight;
				values[scale_index] += (other_values[scale_index] - values[scale_index]) * joint_weight;
			}
			let rotation = lerp_quaternion(read_quaternion(values, 3), read_quaternion(other_values, 3), joint_weight);
			write_values(values, 3, &rotation);
		}
		for (slot_index, morph_slot) in self.skeleton.get_morph_slots().iter().enumerate() {
			let slot_weight = js_min(calculate_masked_weight(weight, mask_weights, morph_slot.joint_index), 1.0);
			if !(slot_weight > 0.0) || !other.is_morph_driven_list[slot_index] {
				continue;
			}
			self.is_morph_driven_list[slot_index] = true;
			for morph_index in morph_slot.offset..morph_slot.offset + morph_slot.count {
				self.morph_weights[morph_index] += (other.morph_weights[morph_index] - self.morph_weights[morph_index]) * slot_weight;
			}
		}
	}

	//==============================================================================
	/// 기준 자세와의 차이로 바꾸기. (더하기 자세)
	///
	/// # 인자
	/// - `reference`: 기준 자세. (같은 뼈대)
	//==============================================================================
	pub fn make_additive(&mut self, reference: &Pose3D) {
		for (values, reference_values) in self.values.chunks_exact_mut(POSE3D_JOINT_VALUE_COUNT).zip(reference.values.chunks_exact(POSE3D_JOINT_VALUE_COUNT)) {
			for component_index in 0..3 {
				let scale_index = 7 + component_index;
				let reference_scale = reference_values[scale_index];
				values[component_index] -= reference_values[component_index];
				values[scale_index] = if reference_scale != 0.0 {
					values[scale_index] / reference_scale
				}
				else {
					1.0
				};
			}
			let rotation = normalize_quaternion(multiply_conjugate_quaternion(read_quaternion(reference_values, 3), read_quaternion(values, 3)));
			write_values(values, 3, &rotation);
		}
		for (morph_weight, reference_weight) in self.morph_weights.iter_mut().zip(reference.morph_weights.iter()) {
			*morph_weight -= *reference_weight;
		}
	}

	//==============================================================================
	/// 더하기 자세 얹기.
	///
	/// # 인자
	/// - `additive`: 더하기 자세. (make_additive 나 더하기 클립이 낸 것)
	/// - `weight`: 얹는 몫. (0 이면 그대로, 1 이면 차이만큼, 1 을 넘으면 더 크게)
	/// - `mask`: 관절마다 곱할 몫. (None 이면 모든 관절)
	//==============================================================================
	pub fn add_additive(&mut self, additive: &Pose3D, weight: f64, mask: Option<&PoseMask3D>) {
		let mask_weights = mask.map(|mask| mask.get_weights());
		let joint_count = self.values.len() / POSE3D_JOINT_VALUE_COUNT;
		for joint_index in 0..joint_count {
			let joint_weight = calculate_masked_weight(weight, mask_weights, joint_index);
			if !(joint_weight > 0.0) {
				continue;
			}
			let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
			let additive_values = &additive.values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
			let values = &mut self.values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
			for component_index in 0..3 {
				let scale_index = 7 + component_index;
				values[component_index] += additive_values[component_index] * joint_weight;
				values[scale_index] *= 1.0 + (additive_values[scale_index] - 1.0) * joint_weight;
			}

			// 돌림의 차이를 몫만큼 줄인다. (단위 쿼터니언과 섞는다, w 가 음수면 가까운 쪽으로 뒤집는다)
			let direction = if additive_values[6] < 0.0 {
				-1.0
			}
			else {
				1.0
			};
			let difference = [
				additive_values[3] * direction * joint_weight,
				additive_values[4] * direction * joint_weight,
				additive_values[5] * direction * joint_weight,
				1.0 + (additive_values[6] * direction - 1.0) * joint_weight,
			];
			if difference[0] == 0.0 && difference[1] == 0.0 && difference[2] == 0.0 {
				continue;
			}
			let rotation = normalize_quaternion(multiply_quaternion(read_quaternion(values, 3), normalize_quaternion(difference)));
			write_values(values, 3, &rotation);
		}
		for (slot_index, morph_slot) in self.skeleton.get_morph_slots().iter().enumerate() {
			let slot_weight = calculate_masked_weight(weight, mask_weights, morph_slot.joint_index);
			if !(slot_weight > 0.0) || !additive.is_morph_driven_list[slot_index] {
				continue;
			}
			self.is_morph_driven_list[slot_index] = true;
			for morph_index in morph_slot.offset..morph_slot.offset + morph_slot.count {
				self.morph_weights[morph_index] += additive.morph_weights[morph_index] * slot_weight;
			}
		}
	}

	//==============================================================================
	/// 여럿 섞기 시작. (0 으로 비운다, accumulate 를 부른 뒤 finish_accumulation 으로 끝낸다)
	///
	/// # 예제
	/// 세 자세를 2 : 1 : 1 로 섞기
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::experimental::animation3d::{Pose3D, Skeleton3D, SkeletonJoint3D};
	/// use vanilla::{Quaternion, Vector3};
	///
	/// let root = SkeletonJoint3D { name: String::from("root"), parent_index: None, translation: Vector3::zero(), rotation: Quaternion::identity(), scale: Vector3::one() };
	/// let skeleton = Rc::new(Skeleton3D::new(vec![root], Vec::new()));
	/// let create_pose = |x: f64| {
	/// 	let mut pose = Pose3D::new(skeleton.clone());
	/// 	pose.set_joint_translation(0, Vector3::create(x, 0.0, 0.0));
	/// 	pose
	/// };
	/// let mut blended_pose = Pose3D::new(skeleton.clone());
	/// blended_pose.begin_accumulation();
	/// blended_pose.accumulate(&create_pose(0.0), 2.0);
	/// blended_pose.accumulate(&create_pose(4.0), 1.0);
	/// blended_pose.accumulate(&create_pose(8.0), 1.0);
	/// assert!(blended_pose.finish_accumulation());
	/// assert_eq!(blended_pose.get_joint_translation(0).x, 3.0);
	/// ```
	//==============================================================================
	pub fn begin_accumulation(&mut self) {
		self.values.fill(0.0);
		self.morph_weights.fill(0.0);
		self.is_morph_driven_list.fill(false);
		self.accumulated_weight = 0.0;
	}

	//==============================================================================
	/// 자세 하나를 무게만큼 쌓기.
	///
	/// # 인자
	/// - `other`: 같은 뼈대의 자세.
	/// - `weight`: 무게. (0 이하면 무시한다)
	//==============================================================================
	pub fn accumulate(&mut self, other: &Pose3D, weight: f64) {
		if !(weight > 0.0) {
			return;
		}
		for (values, other_values) in self.values.chunks_exact_mut(POSE3D_JOINT_VALUE_COUNT).zip(other.values.chunks_exact(POSE3D_JOINT_VALUE_COUNT)) {
			let dot_product = values[3] * other_values[3] + values[4] * other_values[4] + values[5] * other_values[5] + values[6] * other_values[6];
			let rotation_weight = if dot_product < 0.0 {
				-weight
			}
			else {
				weight
			};
			for component_index in 0..3 {
				values[component_index] += other_values[component_index] * weight;
				values[7 + component_index] += other_values[7 + component_index] * weight;
			}
			for component_index in 3..7 {
				values[component_index] += other_values[component_index] * rotation_weight;
			}
		}
		for (morph_weight, other_weight) in self.morph_weights.iter_mut().zip(other.morph_weights.iter()) {
			*morph_weight += *other_weight * weight;
		}
		for (is_morph_driven, is_other_driven) in self.is_morph_driven_list.iter_mut().zip(other.is_morph_driven_list.iter()) {
			*is_morph_driven = *is_morph_driven || *is_other_driven;
		}
		self.accumulated_weight += weight;
	}

	//==============================================================================
	/// 여럿 섞기 끝내기. (쌓은 무게의 합으로 나누고 회전을 정규화한다)
	///
	/// # 돌려줌
	/// 쌓은 것이 있으면 참. (없으면 처음 자세로 되돌리고 거짓)
	//==============================================================================
	pub fn finish_accumulation(&mut self) -> bool {
		let total_weight = self.accumulated_weight;
		if !(total_weight > 0.0) {
			self.set_to_bind();
			return false;
		}
		for values in self.values.chunks_exact_mut(POSE3D_JOINT_VALUE_COUNT) {
			for component_index in 0..3 {
				values[component_index] /= total_weight;
				values[7 + component_index] /= total_weight;
			}
			let rotation = normalize_quaternion(read_quaternion(values, 3));
			write_values(values, 3, &rotation);
		}
		for morph_weight in self.morph_weights.iter_mut() {
			*morph_weight /= total_weight;
		}
		true
	}

	//==============================================================================
	/// 모델에 걸기. (노드 자세, 월드 행렬, 관절 행렬, 움직인 모프 가중치)
	///
	/// # 인자
	/// - `skinned_model`: 뼈대를 지은 모델이나 같은 자산의 인스턴스. (이 모델의 update 는 부르지 않는다, 부르면 클립 자세로 덮인다)
	//==============================================================================
	pub fn apply_to(&self, skinned_model: &mut SkinnedModel) {
		for (slot_index, morph_slot) in self.skeleton.get_morph_slots().iter().enumerate() {
			if !self.is_morph_driven_list[slot_index] {
				continue;
			}
			for drawable in skinned_model.get_drawable_list_mut() {
				if drawable.node_index != Some(morph_slot.joint_index) {
					continue;
				}
				let weight_count = drawable.morph_weights.len().min(morph_slot.count);
				for weight_index in 0..weight_count {
					drawable.morph_weights[weight_index] = self.morph_weights[morph_slot.offset + weight_index] as f32;
				}
			}
		}
		skinned_model.apply_pose(&self.values);
	}

	//==============================================================================
	/// 모델 공간 값 배열 반환. (update_model_transforms 가 채운다)
	///
	/// # 돌려줌
	/// 관절마다 POSE3D_JOINT_VALUE_COUNT 칸. (모델 공간 자리, 돌림, 크기)
	//==============================================================================
	pub fn get_model_values(&self) -> &[f64] {
		&self.model_values
	}

	//==============================================================================
	/// 관절 하나의 모델 공간 값 셈하기. (부모의 모델 공간 값은 맞다고 본다)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	//==============================================================================
	pub fn update_model_transform(&mut self, joint_index: usize) {
		let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
		let parent_index = match self.skeleton.get_parent_index(joint_index) {
			Some(parent_index) => {
				parent_index
			}
			None => {
				self.model_values[offset..offset + POSE3D_JOINT_VALUE_COUNT].copy_from_slice(&self.values[offset..offset + POSE3D_JOINT_VALUE_COUNT]);
				return;
			}
		};
		let parent_offset = parent_index * POSE3D_JOINT_VALUE_COUNT;
		let mut parent_values = [0.0; POSE3D_JOINT_VALUE_COUNT];
		parent_values.copy_from_slice(&self.model_values[parent_offset..parent_offset + POSE3D_JOINT_VALUE_COUNT]);
		let values = &self.values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
		let parent_rotation = read_quaternion(&parent_values, 3);
		let position = rotate_vector(parent_rotation, [parent_values[7] * values[0], parent_values[8] * values[1], parent_values[9] * values[2]]);
		let rotation = multiply_quaternion(parent_rotation, read_quaternion(values, 3));
		let model_values = &mut self.model_values[offset..offset + POSE3D_JOINT_VALUE_COUNT];
		for component_index in 0..3 {
			model_values[component_index] = parent_values[component_index] + position[component_index];
			model_values[7 + component_index] = parent_values[7 + component_index] * values[7 + component_index];
		}
		write_values(model_values, 3, &rotation);
	}

	//==============================================================================
	/// 모든 관절의 모델 공간 값 셈하기.
	//==============================================================================
	pub fn update_model_transforms(&mut self) {
		let skeleton = self.skeleton.clone();
		for joint_index in skeleton.get_joint_order() {
			self.update_model_transform(*joint_index);
		}
	}

	//==============================================================================
	/// 뿌리에서 관절까지의 모델 공간 값 셈하기.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호. (그 조상과 자신만 셈한다)
	//==============================================================================
	pub fn update_model_transform_path(&mut self, joint_index: usize) {
		if let Some(parent_index) = self.skeleton.get_parent_index(joint_index) {
			self.update_model_transform_path(parent_index);
		}
		self.update_model_transform(joint_index);
	}

	//==============================================================================
	/// 관절의 모델 공간 자리 반환. (그때 셈한다)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 모델 공간 자리. (렌더러의 모델 행렬을 곱하면 월드 자리)
	//==============================================================================
	pub fn get_model_position(&mut self, joint_index: usize) -> Vector3 {
		self.update_model_transform_path(joint_index);
		let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
		Vector3::create(self.model_values[offset], self.model_values[offset + 1], self.model_values[offset + 2])
	}

	//==============================================================================
	/// 관절의 모델 공간 돌림 반환. (그때 셈한다)
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 모델 공간 돌림.
	//==============================================================================
	pub fn get_model_rotation(&mut self, joint_index: usize) -> Quaternion {
		self.update_model_transform_path(joint_index);
		let [x, y, z, w] = read_quaternion(&self.model_values, joint_index * POSE3D_JOINT_VALUE_COUNT + 3);
		Quaternion::create(x, y, z, w)
	}

	//==============================================================================
	/// 모델 공간 돌림이 되게 관절 회전 설정.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	/// - `rotation`: 바라는 모델 공간 돌림. (단위 쿼터니언)
	//==============================================================================
	pub fn set_model_rotation(&mut self, joint_index: usize, rotation: Quaternion) {
		if let Some(parent_index) = self.skeleton.get_parent_index(joint_index) {
			self.update_model_transform_path(parent_index);
		}
		self.write_model_rotation(joint_index, [rotation.x, rotation.y, rotation.z, rotation.w]);
	}

	//==============================================================================
	/// 모델 공간 돌림으로 관절 회전 적기. (안쪽용, 부모의 모델 공간 값은 맞다고 본다, 이 관절의 모델 공간 값도 고친다)
	//==============================================================================
	pub(crate) fn write_model_rotation(&mut self, joint_index: usize, rotation: [f64; 4]) {
		let offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
		let local_rotation = match self.skeleton.get_parent_index(joint_index) {
			Some(parent_index) => {
				multiply_conjugate_quaternion(read_quaternion(&self.model_values, parent_index * POSE3D_JOINT_VALUE_COUNT + 3), rotation)
			}
			None => {
				rotation
			}
		};
		write_values(&mut self.values, offset + 3, &normalize_quaternion(local_rotation));
		self.update_model_transform(joint_index);
	}
}

//==============================================================================
/// 마스크를 곱한 몫.
//==============================================================================
#[inline]
fn calculate_masked_weight(weight: f64, mask_weights: Option<&[f64]>, joint_index: usize) -> f64 {
	match mask_weights {
		Some(mask_weights) => {
			weight * mask_weights[joint_index]
		}
		None => {
			weight
		}
	}
}
