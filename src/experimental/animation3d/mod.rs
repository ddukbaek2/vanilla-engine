//==============================================================================
//! 3D 뼈대 애니메이션. (원본 src/experimental/animation3d/)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 뼈대(Skeleton3D)와 자세(Pose3D, PoseMask3D), 클립(AnimationClip3D), 블렌드 트리(BlendTree3D), 층과 상태 기계와 뿌리 옮김(Animator3D),
//!   IK(TwoBoneIk3D, LookAtIk3D, ChainIk3D), 스프링 본(SpringBoneSystem3D).
//! - 한 프레임의 차례: animator.update → 게임이 뿌리 옮김을 물체에 더함 → IK 의 solve → spring_bone_system.update → pose.apply_to(skinned_model) → 그리기.
//! - 셈은 두 엔진 모두 f64 이고 차례가 같다. 클립을 풀 때 관절마다 부르는 회전 섞기와 보기 IK 는 운영체제의 삼각 함수를 쓰고(원본과 마지막 비트가 다를 수 있다), 사슬 IK 의 각 한도와 뿌리 옮김은 base::trigonometry 다.
//!   (시험 comparison_matches_vanilla_js 가 원본이 쓴 덤프와 견준다)
//!
//! # 예제
//! 모델의 클립을 틀어 다시 모델에 걸기
//! ```rust
//! use std::rc::Rc;
//! use vanilla::experimental::animation3d::{AnimationClip3D, AnimationState3D, Animator3D, Skeleton3D};
//! use vanilla::SkinnedModel;
//!
//! fn create_animator(skinned_model: &SkinnedModel, animation_name: &str) -> Option<Animator3D> {
//! 	let skeleton = Rc::new(Skeleton3D::create_from_model(skinned_model));
//! 	let clip = AnimationClip3D::create_from_model(skeleton.clone(), skinned_model, animation_name)?;
//! 	let mut animator = Animator3D::new(skeleton);
//! 	animator.get_layer_mut(0)?.add_state(AnimationState3D::new(animation_name, Some(clip.into())));
//! 	Some(animator)
//! }
//!
//! fn animate(animator: &mut Animator3D, skinned_model: &mut SkinnedModel, delta_time: f64) {
//! 	animator.update(delta_time);
//! 	animator.get_pose().apply_to(skinned_model);
//! }
//!
//! let mut skinned_model = SkinnedModel::create_without_shader_program();
//! assert!(create_animator(&skinned_model, "Walk").is_none());
//! let mut animator = Animator3D::new(Rc::new(Skeleton3D::create_from_model(&skinned_model)));
//! animate(&mut animator, &mut skinned_model, 1.0 / 60.0);
//! ```
//==============================================================================
pub mod animationclip3d;
pub mod animator3d;
pub mod blendtree3d;
pub mod ik3d;
pub mod pose3d;
pub(crate) mod posemath3d;
pub(crate) mod rootmotion3d;
pub mod skeleton3d;
pub mod springbone3d;

#[cfg(test)]
mod tests;

pub use animationclip3d::{AnimationClip3D, AnimationClipEvent3D};
pub use animator3d::{AnimationState3D, AnimationTransition3D, Animator3D, AnimatorEvent3D, AnimatorLayer3D, AnimatorLayerBlendMode};
pub use blendtree3d::{AnimationMotion3D, BlendTree3D, BlendTreeType3D};
pub use ik3d::{ChainIk3D, LookAtIk3D, TwoBoneIk3D};
pub use pose3d::{Pose3D, PoseMask3D};
pub use skeleton3d::{Skeleton3D, SkeletonJoint3D, SkeletonMorph3D, SkeletonMorphSlot3D, POSE3D_JOINT_VALUE_COUNT};
pub use springbone3d::{SpringBoneChain3D, SpringBoneCollider3D, SpringBoneSettings3D, SpringBoneSystem3D};
