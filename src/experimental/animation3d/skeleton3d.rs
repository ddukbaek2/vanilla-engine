//==============================================================================
//! 3D 뼈대. (관절 이름, 부모, 처음 자세, 모프 자리, 원본 src/experimental/animation3d/skeleton3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - SkinnedModel 에서 지으면 관절 번호가 모델의 노드 번호와 같다. 스킨이 쓰지 않는 노드도 관절로 친다.
//! - 원본의 관절, 모프 객체는 SkeletonJoint3D, SkeletonMorph3D, SkeletonMorphSlot3D 이고, 원본의 null 번호는 None 이다. 뼈대는 Rc 로 나눠 든다.
//==============================================================================
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::skinnedmodel::SkinnedModel;

/// 관절 하나가 자세에서 차지하는 칸 수. (이동 x y z, 회전 x y z w, 크기 x y z)
pub const POSE3D_JOINT_VALUE_COUNT: usize = 10;

//==============================================================================
/// 관절 하나의 서술. (원본 { name, parentIndex, translation, rotation, scale })
///
/// # 예제
/// 부모 위 0.3 에 놓인 관절
/// ```rust
/// use vanilla::experimental::animation3d::SkeletonJoint3D;
/// use vanilla::{Quaternion, Vector3};
///
/// let elbow = SkeletonJoint3D { name: String::from("elbow"), parent_index: Some(0), translation: Vector3::create(0.0, 0.3, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// assert_eq!(elbow.parent_index, Some(0));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct SkeletonJoint3D {
	/// 관절 이름.
	pub name: String,
	/// 부모 관절의 번호. (뿌리는 None)
	pub parent_index: Option<usize>,
	/// 처음 이동. (부모 기준)
	pub translation: Vector3,
	/// 처음 회전. (부모 기준, 단위 쿼터니언)
	pub rotation: Quaternion,
	/// 처음 크기. (부모 기준)
	pub scale: Vector3,
}

//==============================================================================
/// 모프 가중치를 가진 관절. (원본 { jointIndex, weights })
///
/// # 예제
/// 표정 둘을 가진 머리
/// ```rust
/// use vanilla::experimental::animation3d::SkeletonMorph3D;
///
/// let morph = SkeletonMorph3D { joint_index: 3, weights: vec![0.0, 0.5] };
/// assert_eq!(morph.weights.len(), 2);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct SkeletonMorph3D {
	/// 모프 타깃을 가진 메시의 관절 번호.
	pub joint_index: usize,
	/// 처음 가중치.
	pub weights: Vec<f64>,
}

//==============================================================================
/// 자세의 모프 배열에서 관절 하나가 차지하는 자리. (원본 { jointIndex, offset, count })
///
/// # 예제
/// 둘째 관절의 자리는 첫째의 뒤에 온다
/// ```rust
/// use vanilla::experimental::animation3d::{Skeleton3D, SkeletonMorph3D};
///
/// let skeleton = Skeleton3D::new(Vec::new(), vec![SkeletonMorph3D { joint_index: 0, weights: vec![0.0; 3] }, SkeletonMorph3D { joint_index: 1, weights: vec![0.0; 2] }]);
/// assert_eq!((skeleton.get_morph_slots()[1].offset, skeleton.get_morph_slots()[1].count), (3, 2));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkeletonMorphSlot3D {
	/// 관절 번호.
	pub joint_index: usize,
	/// 첫 칸.
	pub offset: usize,
	/// 칸 수.
	pub count: usize,
}

//==============================================================================
/// 3D 뼈대.
/// - 처음 자세(bind)는 지을 때의 값이다. 클립에 없는 관절은 이 값을 쓴다.
/// - 같은 자산의 모델 여럿이 뼈대 하나를 나눠 써도 된다. (자세만 따로 둔다)
///
/// # 예제
/// 관절 셋짜리 팔을 손으로 짓기
/// ```rust
/// use vanilla::experimental::animation3d::{Skeleton3D, SkeletonJoint3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>, y: f64| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, y, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Skeleton3D::new(vec![create_joint("shoulder", None, 1.4), create_joint("elbow", Some(0), 0.3), create_joint("hand", Some(1), 0.25)], Vec::new());
/// assert_eq!(skeleton.find_joint_index("elbow"), Some(1));
/// assert_eq!(skeleton.get_joint_chain(0, 2), vec![0, 1, 2]);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Skeleton3D {
	joint_name_list: Vec<String>,
	parent_index_list: Vec<Option<usize>>,
	/// 부모가 늘 먼저 오는 관절 차례.
	joint_order_list: Vec<usize>,
	/// 처음 자세. (관절마다 열 칸)
	bind_values: Vec<f64>,
	/// 모프 가중치를 가진 관절마다의 자리.
	morph_slot_list: Vec<SkeletonMorphSlot3D>,
	/// 처음 모프 가중치.
	bind_morph_weights: Vec<f64>,
}

impl Skeleton3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `joint_list`: 관절 목록. (부모가 뒤에 있어도 된다, 뿌리는 부모가 None)
	/// - `morph_list`: 모프 가중치를 가진 관절과 처음 가중치. (없으면 빈 목록)
	///
	/// # 돌려줌
	/// 새 뼈대.
	//==============================================================================
	pub fn new(joint_list: Vec<SkeletonJoint3D>, morph_list: Vec<SkeletonMorph3D>) -> Skeleton3D {
		let joint_count = joint_list.len();
		let mut joint_name_list = Vec::with_capacity(joint_count);
		let mut parent_index_list = Vec::with_capacity(joint_count);
		let mut bind_values = Vec::with_capacity(joint_count * POSE3D_JOINT_VALUE_COUNT);
		for (joint_index, joint) in joint_list.into_iter().enumerate() {
			joint_name_list.push(joint.name);
			parent_index_list.push(joint.parent_index.filter(|parent_index| *parent_index < joint_count && *parent_index != joint_index));
			bind_values.extend_from_slice(&[
				joint.translation.x,
				joint.translation.y,
				joint.translation.z,
				joint.rotation.x,
				joint.rotation.y,
				joint.rotation.z,
				joint.rotation.w,
				joint.scale.x,
				joint.scale.y,
				joint.scale.z,
			]);
		}

		// 부모가 먼저 오는 차례. (번호 차례로 보며 아직 안 넣은 조상부터 넣는다)
		let mut joint_order_list = Vec::with_capacity(joint_count);
		let mut is_added_list = vec![false; joint_count];
		for joint_index in 0..joint_count {
			let mut pending_list: Vec<usize> = Vec::new();
			let mut ancestor_index = Some(joint_index);
			while let Some(current_index) = ancestor_index.filter(|current_index| !is_added_list[*current_index]) {
				is_added_list[current_index] = true;
				pending_list.push(current_index);
				ancestor_index = parent_index_list[current_index];
			}
			if ancestor_index.is_some_and(|current_index| pending_list.contains(&current_index)) {
				// 부모가 고리를 이루면 거기서 끊어 뿌리로 본다.
				let last_index = pending_list[pending_list.len() - 1];
				parent_index_list[last_index] = None;
			}
			while let Some(pending_index) = pending_list.pop() {
				joint_order_list.push(pending_index);
			}
		}

		// 모프 자리.
		let mut morph_slot_list = Vec::with_capacity(morph_list.len());
		let mut bind_morph_weights = Vec::new();
		for morph in morph_list {
			morph_slot_list.push(SkeletonMorphSlot3D { joint_index: morph.joint_index, offset: bind_morph_weights.len(), count: morph.weights.len() });
			bind_morph_weights.extend_from_slice(&morph.weights);
		}
		Skeleton3D { joint_name_list, parent_index_list, joint_order_list, bind_values, morph_slot_list, bind_morph_weights }
	}

	//==============================================================================
	/// 모델에서 짓기. (관절 번호 = 노드 번호, 처음 자세 = 노드의 기본 포즈)
	///
	/// # 인자
	/// - `skinned_model`: 노드를 해석한 모델. (GL 없이 지은 모델도 된다. 모프 자리는 올린 드로어블에서 읽으므로 올린 뒤에 짓는다)
	///
	/// # 돌려줌
	/// 새 뼈대. (모델을 지워도 쓸 수 있다)
	///
	/// # 예제
	/// 모델에서 지은 뼈대의 관절 수는 노드 수와 같다
	/// ```rust
	/// use vanilla::experimental::animation3d::Skeleton3D;
	/// use vanilla::SkinnedModel;
	///
	/// let skinned_model = SkinnedModel::create_without_shader_program();
	/// let skeleton = Skeleton3D::create_from_model(&skinned_model);
	/// assert_eq!(skeleton.get_joint_count(), skinned_model.get_node_list().len());
	/// ```
	//==============================================================================
	pub fn create_from_model(skinned_model: &SkinnedModel) -> Skeleton3D {
		let node_list = skinned_model.get_node_list();
		let mut joint_list: Vec<SkeletonJoint3D> = node_list
			.iter()
			.map(|node| SkeletonJoint3D {
				name: node.name.clone(),
				parent_index: None,
				translation: Vector3::create(node.base_translation[0], node.base_translation[1], node.base_translation[2]),
				rotation: node.base_rotation,
				scale: Vector3::create(node.base_scale[0], node.base_scale[1], node.base_scale[2]),
			})
			.collect();
		for (node_index, node) in node_list.iter().enumerate() {
			for child_index in node.child_indices.iter() {
				if let Some(child_joint) = joint_list.get_mut(*child_index) {
					child_joint.parent_index = Some(node_index);
				}
			}
		}
		let mut morph_list: Vec<SkeletonMorph3D> = Vec::new();
		for drawable in skinned_model.get_drawable_list() {
			let node_index = match drawable.node_index {
				Some(node_index) if !drawable.morph_weights.is_empty() => {
					node_index
				}
				_ => {
					continue;
				}
			};
			if morph_list.iter().any(|morph| morph.joint_index == node_index) {
				continue;
			}
			morph_list.push(SkeletonMorph3D { joint_index: node_index, weights: drawable.morph_weights.iter().map(|weight| *weight as f64).collect() });
		}
		Skeleton3D::new(joint_list, morph_list)
	}

	//==============================================================================
	/// 관절 수 반환.
	///
	/// # 돌려줌
	/// 관절 수.
	//==============================================================================
	pub fn get_joint_count(&self) -> usize {
		self.joint_name_list.len()
	}

	//==============================================================================
	/// 관절 이름 반환.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 관절 이름. (번호가 없으면 빈 글)
	//==============================================================================
	pub fn get_joint_name(&self, joint_index: usize) -> &str {
		self.joint_name_list.get(joint_index).map(|joint_name| joint_name.as_str()).unwrap_or("")
	}

	//==============================================================================
	/// 이름으로 관절 찾기.
	///
	/// # 인자
	/// - `joint_name`: 관절 이름. (전부 같아야 한다)
	///
	/// # 돌려줌
	/// 처음 맞는 관절의 번호. (없으면 None)
	//==============================================================================
	pub fn find_joint_index(&self, joint_name: &str) -> Option<usize> {
		self.joint_name_list.iter().position(|name| name == joint_name)
	}

	//==============================================================================
	/// 부모 관절 반환.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 부모의 번호. (뿌리거나 번호가 없으면 None)
	//==============================================================================
	pub fn get_parent_index(&self, joint_index: usize) -> Option<usize> {
		self.parent_index_list.get(joint_index).copied().flatten()
	}

	//==============================================================================
	/// 부모가 먼저 오는 관절 차례 반환.
	///
	/// # 돌려줌
	/// 관절 번호 목록.
	//==============================================================================
	pub fn get_joint_order(&self) -> &[usize] {
		&self.joint_order_list
	}

	//==============================================================================
	/// 처음 자세의 값 반환.
	///
	/// # 돌려줌
	/// 관절마다 POSE3D_JOINT_VALUE_COUNT 칸. (이동, 회전, 크기 차례)
	//==============================================================================
	pub fn get_bind_values(&self) -> &[f64] {
		&self.bind_values
	}

	//==============================================================================
	/// 모프 자리 목록 반환.
	///
	/// # 돌려줌
	/// 모프 가중치를 가진 관절마다 자세의 모프 배열에서 차지하는 첫 칸과 칸 수.
	//==============================================================================
	pub fn get_morph_slots(&self) -> &[SkeletonMorphSlot3D] {
		&self.morph_slot_list
	}

	//==============================================================================
	/// 처음 모프 가중치 반환.
	///
	/// # 돌려줌
	/// 모프 자리 차례로 이은 처음 가중치.
	//==============================================================================
	pub fn get_bind_morph_weights(&self) -> &[f64] {
		&self.bind_morph_weights
	}

	//==============================================================================
	/// 조상인지 반환.
	///
	/// # 인자
	/// - `ancestor_index`: 조상으로 볼 관절 번호.
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// joint_index 의 부모를 거슬러 가면 ancestor_index 가 나오면 참. (자기 자신도 참)
	//==============================================================================
	pub fn is_ancestor(&self, ancestor_index: usize, joint_index: usize) -> bool {
		let mut current_index = Some(joint_index);
		while let Some(index) = current_index {
			if index == ancestor_index {
				return true;
			}
			current_index = self.get_parent_index(index);
		}
		false
	}

	//==============================================================================
	/// 두 관절 사이의 사슬 반환.
	///
	/// # 인자
	/// - `root_joint_index`: 사슬의 첫 관절.
	/// - `tip_joint_index`: 사슬의 끝 관절. (첫 관절의 자손)
	///
	/// # 돌려줌
	/// 첫 관절에서 끝 관절까지의 번호. (자손이 아니면 빈 목록)
	//==============================================================================
	pub fn get_joint_chain(&self, root_joint_index: usize, tip_joint_index: usize) -> Vec<usize> {
		if !self.is_ancestor(root_joint_index, tip_joint_index) {
			return Vec::new();
		}
		let mut chain_list = vec![tip_joint_index];
		let mut current_index = tip_joint_index;
		while current_index != root_joint_index {
			match self.get_parent_index(current_index) {
				Some(parent_index) => {
					chain_list.push(parent_index);
					current_index = parent_index;
				}
				None => {
					return Vec::new();
				}
			}
		}
		chain_list.reverse();
		chain_list
	}
}
