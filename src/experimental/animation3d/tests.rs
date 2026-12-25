//==============================================================================
//! 3D 뼈대 애니메이션 초안 시험. (cargo test animation3d)
//! - 원본 tests/experimental/animation3d.test.mjs 와 같은 장면, 같은 기준을 본다.
//! - comparison_matches_vanilla_js: 원본 vanilla.js 의 tools/animation3dcompare.mjs 와 같은 장면을 돌려, 원본이 쓴 덤프(comparison.txt)와 견준다.
//!   회전 섞기(slerp_quaternion)와 보기 IK 가 든 줄은 수마다 1e-6 안(원본 도구의 --check 와 같다), 들지 않는 줄은 비트까지다.
//!   (덤프를 다시 쓰려면 원본 저장소에서 node tools/animation3dcompare.mjs --write <이 폴더>/comparison.txt)
//==============================================================================
use super::*;
use crate::animation::animator::AnimationConditionMode;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::skinnedmodel::{AnimationChannel, AnimationInterpolation, AnimationPath, SkinnedModel};
use std::f64::consts::PI;
use std::rc::Rc;

// 원본 덤프와 견줄 때 수마다의 허용 오차. (원본 tools/animation3dcompare.mjs 의 --check 와 같다)
const COMPARISON_TOLERANCE: f64 = 1e-6;

//==============================================================================
/// 허용 오차 안에서 같은 값인지.
//==============================================================================
#[track_caller]
fn assert_near(actual: f64, expected: f64, tolerance: f64, message: &str) {
	assert!((actual - expected).abs() <= tolerance, "{}: {} (기대 {})", message, actual, expected);
}

//==============================================================================
/// 허용 오차 안에서 같은 목록인지.
//==============================================================================
#[track_caller]
fn assert_list_near(actual: &[f64], expected: &[f64], tolerance: f64, message: &str) {
	assert_eq!(actual.len(), expected.len(), "{}: 길이", message);
	for (index, (actual_value, expected_value)) in actual.iter().zip(expected.iter()).enumerate() {
		assert!((actual_value - expected_value).abs() <= tolerance, "{}[{}]: {} (기대 {}, 전체 {:?})", message, index, actual_value, expected_value, actual);
	}
}

//==============================================================================
/// 관절 서술 하나. (회전 없음)
//==============================================================================
fn create_joint(name: &str, parent_index: Option<usize>, x: f64, y: f64, z: f64) -> SkeletonJoint3D {
	SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(x, y, z), rotation: Quaternion::identity(), scale: Vector3::one() }
}

//==============================================================================
/// 관절 목록으로 뼈대 짓기.
//==============================================================================
fn create_skeleton(joint_list: Vec<SkeletonJoint3D>) -> Rc<Skeleton3D> {
	Rc::new(Skeleton3D::new(joint_list, Vec::new()))
}

//==============================================================================
/// 몸통, 척추, 머리, 다리의 작은 뼈대.
//==============================================================================
fn create_body_skeleton() -> Rc<Skeleton3D> {
	create_skeleton(vec![
		create_joint("root", None, 0.0, 0.0, 0.0),
		create_joint("hips", Some(0), 0.0, 1.0, 0.0),
		create_joint("spine", Some(1), 0.0, 0.3, 0.0),
		create_joint("head", Some(2), 0.0, 0.4, 0.0),
		create_joint("leg", Some(1), 0.1, 0.0, 0.0),
	])
}

//==============================================================================
/// 채널 하나.
//==============================================================================
fn create_channel(node_index: usize, path: AnimationPath, times: &[f64], values: &[f64]) -> AnimationChannel {
	AnimationChannel { node_index, path, times: times.to_vec(), values: values.to_vec(), interpolation: AnimationInterpolation::Linear, cursor: 0 }
}

//==============================================================================
/// 관절 하나를 한 자리에 두는 1 초 클립.
//==============================================================================
fn create_place_clip(skeleton: &Rc<Skeleton3D>, name: &str, duration: f64, x: f64) -> AnimationClip3D {
	AnimationClip3D::new(skeleton.clone(), name, duration, vec![create_channel(0, AnimationPath::Translation, &[0.0], &[x, 0.0, 0.0])])
}

//==============================================================================
/// 여우 모델 읽기. (GL 없이)
//==============================================================================
fn load_fox_model() -> SkinnedModel {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb");
	let bytes = std::fs::read(path).expect("fox.glb");
	let (json, binary_buffer) = SkinnedModel::read_glb_chunks(&bytes).expect("glb");
	let mut skinned_model = SkinnedModel::create_without_shader_program();
	skinned_model.interpret_content(&json, &binary_buffer).expect("content");
	skinned_model
}

//==============================================================================
/// 모델 공간 자리를 목록으로.
//==============================================================================
fn read_model_position(pose: &mut Pose3D, joint_index: usize) -> [f64; 3] {
	let position = pose.get_model_position(joint_index);
	[position.x, position.y, position.z]
}

//==============================================================================
/// 상태 하나 더하기. (바탕 층)
//==============================================================================
fn add_base_state(animator: &mut Animator3D, name: &str, motion: impl Into<AnimationMotion3D>) -> usize {
	animator.get_layer_mut(0).expect("base").add_state(AnimationState3D::new(name, Some(motion.into())))
}

//==============================================================================
/// 바탕 층 빌리기.
//==============================================================================
fn base_layer(animator: &Animator3D) -> &AnimatorLayer3D {
	animator.get_layer(0).expect("base")
}

//==============================================================================
/// 뿌리 관절의 x 읽기.
//==============================================================================
fn read_root_x(animator: &Animator3D) -> f64 {
	animator.get_pose().get_joint_translation(0).x
}

//==============================================================================
/// 뼈대: 부모가 먼저 오는 차례, 사슬, 고리 끊기.
//==============================================================================
#[test]
fn skeleton_order_and_chain() {
	let skeleton = Skeleton3D::new(vec![create_joint("tip", Some(2), 0.0, 1.0, 0.0), create_joint("root", None, 0.0, 0.0, 0.0), create_joint("middle", Some(1), 0.0, 1.0, 0.0)], Vec::new());
	assert_eq!(skeleton.get_joint_order(), &[1, 2, 0]);
	assert_eq!(skeleton.get_joint_chain(1, 0), vec![1, 2, 0]);
	assert!(skeleton.get_joint_chain(0, 1).is_empty());
	assert_eq!(skeleton.find_joint_index("none"), None);
	let loop_skeleton = Skeleton3D::new(vec![create_joint("a", Some(1), 0.0, 0.0, 0.0), create_joint("b", Some(0), 0.0, 0.0, 0.0)], Vec::new());
	assert_eq!(loop_skeleton.get_joint_order().len(), 2);
	assert!(loop_skeleton.get_parent_index(0).is_none() || loop_skeleton.get_parent_index(1).is_none());
	let mut pose = Pose3D::new(create_body_skeleton());
	assert_list_near(&read_model_position(&mut pose, 3), &[0.0, 1.7, 0.0], 1e-12, "머리의 모델 공간 자리");
	pose.set_joint_rotation(1, Quaternion::create_from_euler(0.0, 0.0, PI / 2.0));
	assert_list_near(&read_model_position(&mut pose, 3), &[-0.7, 1.0, 0.0], 1e-12, "돌린 뒤의 자리");
	pose.set_model_rotation(3, Quaternion::identity());
	let head_rotation = pose.get_model_rotation(3);
	assert_list_near(&[head_rotation.x, head_rotation.y, head_rotation.z, head_rotation.w.abs()], &[0.0, 0.0, 0.0, 1.0], 1e-12, "모델 공간 돌림으로 설정");
}

//==============================================================================
/// 클립 풀기는 SkinnedModel 재생과 같다.
//==============================================================================
#[test]
fn clip_sampling_matches_skinned_model_playback() {
	let mut skinned_model = load_fox_model();
	let mut pose_model = load_fox_model();
	let skeleton = Rc::new(Skeleton3D::create_from_model(&skinned_model));
	for clip_name in ["Survey", "Walk", "Run"] {
		let clip = AnimationClip3D::create_from_model(skeleton.clone(), &skinned_model, clip_name).expect("clip");
		skinned_model.play_animation(clip_name, 0.0);
		let mut pose = Pose3D::new(skeleton.clone());
		let mut time = 0.0;
		for frame_index in 0..90 {
			skinned_model.update(1.0 / 24.0);
			time += 1.0 / 24.0;
			clip.sample(time / clip.get_duration(), &mut pose);
			pose.apply_to(&mut pose_model);
			for (actual, expected) in pose_model.get_skin_list()[0].joint_matrix_array.iter().zip(skinned_model.get_skin_list()[0].joint_matrix_array.iter()) {
				assert!((actual - expected).abs() <= 2e-4, "{} {}: {} (기대 {})", clip_name, frame_index, actual, expected);
			}
		}
	}
	assert!(AnimationClip3D::create_from_model(skeleton, &skinned_model, "none").is_none());
	pose_model.apply_pose(&[]);
	assert_eq!(pose_model.get_node_list()[4].current_translation, pose_model.get_node_list()[4].base_translation);
}

//==============================================================================
/// 섞기의 양 끝과 가까운 쪽 회전.
//==============================================================================
#[test]
fn blending_ends_and_shortest_rotation() {
	let skeleton = create_body_skeleton();
	let first_pose = Pose3D::new(skeleton.clone());
	let mut second_pose = Pose3D::new(skeleton.clone());
	let turn = Quaternion::create_from_euler(0.0, 0.9, 0.0);
	second_pose.set_joint_translation(1, Vector3::create(1.0, 3.0, -2.0));
	second_pose.set_joint_rotation(2, Quaternion::create(-turn.x, -turn.y, -turn.z, -turn.w));
	second_pose.set_joint_scale(3, Vector3::create(2.0, 2.0, 2.0));
	let mut pose = Pose3D::new(skeleton.clone());
	pose.blend(&second_pose, 0.0, None);
	assert_eq!(pose.get_values(), first_pose.get_values());
	pose.blend(&second_pose, 1.0, None);
	assert_eq!(pose.get_values(), second_pose.get_values());
	pose.copy_from(&first_pose);
	pose.blend(&second_pose, 0.5, None);
	let half_rotation = pose.get_joint_rotation(2);
	assert_list_near(&[half_rotation.y, half_rotation.w], &[0.225f64.sin(), 0.225f64.cos()], 1e-12, "부호가 반대여도 가까운 쪽의 반");
	assert_near(pose.get_joint_scale(3).x, 1.5, 1e-12, "크기의 반");
	assert_near(pose.get_joint_translation(1).y, 2.0, 1e-12, "이동의 반");

	let mut third_pose = Pose3D::new(skeleton);
	third_pose.set_joint_translation(1, Vector3::create(-4.0, 0.0, 6.0));
	pose.begin_accumulation();
	pose.accumulate(&first_pose, 0.5);
	pose.accumulate(&second_pose, 0.25);
	pose.accumulate(&third_pose, 0.25);
	assert!(pose.finish_accumulation());
	let translation = pose.get_joint_translation(1);
	assert_list_near(&[translation.x, translation.y, translation.z], &[-0.75, 1.25, 1.0], 1e-12, "무게 평균");
	let average = [0.25 * 0.45f64.sin(), 0.75 + 0.25 * 0.45f64.cos()];
	let average_length = average[0].hypot(average[1]);
	let rotation = pose.get_joint_rotation(2);
	assert_list_near(&[rotation.y, rotation.w], &[average[0] / average_length, average[1] / average_length], 1e-12, "부호가 반대인 회전도 가까운 쪽으로 쌓는다");
}

//==============================================================================
/// 마스크 밖의 뼈는 그대로다.
//==============================================================================
#[test]
fn masked_joints_stay_unchanged() {
	let skeleton = create_body_skeleton();
	let mut mask = PoseMask3D::new(skeleton.clone(), 0.0);
	mask.set_branch_weight(skeleton.find_joint_index("spine").expect("spine"), 1.0);
	mask.set_joint_weight(skeleton.find_joint_index("head").expect("head"), 0.5);
	assert_eq!(mask.get_weights(), &[0.0, 0.0, 1.0, 0.5, 0.0]);
	let base_pose = Pose3D::new(skeleton.clone());
	let mut upper_pose = Pose3D::new(skeleton.clone());
	for joint_index in 0..5 {
		upper_pose.set_joint_translation(joint_index, Vector3::create(5.0, 5.0, 5.0));
		upper_pose.set_joint_rotation(joint_index, Quaternion::create_from_euler(1.0, 0.3, -0.4));
	}
	let mut pose = Pose3D::new(skeleton);
	pose.blend(&upper_pose, 1.0, Some(&mask));
	for joint_index in [0, 1, 4] {
		assert_eq!(&pose.get_values()[joint_index * 10..joint_index * 10 + 10], &base_pose.get_values()[joint_index * 10..joint_index * 10 + 10]);
	}
	assert_eq!(&pose.get_values()[20..30], &upper_pose.get_values()[20..30]);
	assert_near(pose.get_joint_translation(3).x, 2.5, 1e-12, "반만 든 뼈");
	let mut additive_pose = upper_pose.clone();
	additive_pose.make_additive(&base_pose);
	pose.set_to_bind();
	pose.add_additive(&additive_pose, 1.0, Some(&mask));
	assert_eq!(&pose.get_values()[0..20], &base_pose.get_values()[0..20]);
}

//==============================================================================
/// 더하기 자세와 더하기 클립.
//==============================================================================
#[test]
fn additive_pose_and_clip() {
	let skeleton = create_body_skeleton();
	let mut pose = Pose3D::new(skeleton.clone());
	for joint_index in 0..5 {
		pose.set_joint_translation(joint_index, Vector3::create(0.1 * joint_index as f64, 1.7, -0.3));
		pose.set_joint_rotation(joint_index, Quaternion::create_from_euler(0.2 * joint_index as f64, -0.7, 0.4));
		pose.set_joint_scale(joint_index, Vector3::create(1.1, 0.9, 1.3));
	}
	let original_pose = pose.clone();
	let mut zero_pose = Pose3D::new(skeleton.clone());
	zero_pose.set_to_additive_identity();
	pose.add_additive(&zero_pose, 1.0, None);
	assert_eq!(pose.get_values(), original_pose.get_values());
	let mut target_pose = Pose3D::new(skeleton.clone());
	target_pose.set_joint_rotation(1, Quaternion::create_from_euler(-0.5, 1.2, 0.1));
	target_pose.set_joint_translation(2, Vector3::create(3.0, 2.0, 1.0));
	let mut difference_pose = target_pose.clone();
	difference_pose.make_additive(&original_pose);
	pose.add_additive(&difference_pose, 0.0, None);
	assert_eq!(pose.get_values(), original_pose.get_values());
	pose.add_additive(&difference_pose, 1.0, None);
	assert_list_near(pose.get_values(), target_pose.get_values(), 1e-12, "차이를 다 얹으면 바란 자세");

	let clip = AnimationClip3D::new(
		skeleton.clone(),
		"wave",
		1.0,
		vec![
			create_channel(2, AnimationPath::Rotation, &[0.0, 0.4, 1.0], &[0.0, 0.0, 0.0, 1.0, 0.6f64.sin(), 0.0, 0.0, 0.6f64.cos(), 0.0, 0.2f64.sin(), 0.0, 0.2f64.cos()]),
			create_channel(2, AnimationPath::Translation, &[0.0, 1.0], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
			create_channel(3, AnimationPath::Scale, &[0.0, 1.0], &[1.0, 2.0, 1.0, 3.0, 1.0, 1.0]),
		],
	);
	let additive_clip = clip.create_additive(&clip, 0.3);
	assert!(additive_clip.is_additive() && !clip.is_additive());
	let mut reference_pose = Pose3D::new(skeleton.clone());
	let mut additive_pose = Pose3D::new(skeleton.clone());
	let mut expected_pose = Pose3D::new(skeleton);
	for ratio in [0.0, 0.2, 0.4, 0.77] {
		clip.sample(0.3, &mut reference_pose);
		additive_clip.sample(ratio, &mut additive_pose);
		reference_pose.add_additive(&additive_pose, 1.0, None);
		clip.sample(ratio, &mut expected_pose);
		assert_list_near(reference_pose.get_values(), expected_pose.get_values(), 1e-12, "기준 + 차이");
	}
}

//==============================================================================
/// 모프 가중치: 클립이 움직인 자리만 섞인다.
//==============================================================================
#[test]
fn morph_weights_blend_only_driven_slots() {
	// 얼굴(관절 1, 타깃 둘)과 귀(관절 2, 타깃 하나).
	let joint_list = vec![create_joint("body", None, 0.0, 0.0, 0.0), create_joint("face", Some(0), 0.0, 1.0, 0.0), create_joint("ear", Some(1), 0.0, 0.1, 0.0)];
	let skeleton = Rc::new(Skeleton3D::new(joint_list, vec![SkeletonMorph3D { joint_index: 1, weights: vec![0.25, 0.0] }, SkeletonMorph3D { joint_index: 2, weights: vec![0.5] }]));
	let smile_clip = AnimationClip3D::new(skeleton.clone(), "smile", 1.0, vec![create_channel(1, AnimationPath::Weights, &[0.0, 1.0], &[0.0, 0.0, 1.0, 0.5])]);
	let mut pose = Pose3D::new(skeleton.clone());
	smile_clip.sample(0.5, &mut pose);
	assert_list_near(pose.get_morph_weights(), &[0.5, 0.25, 0.5], 1e-12, "클립의 가중치, 없는 자리는 처음 값");
	assert!(pose.is_morph_driven(0) && !pose.is_morph_driven(1));
	let mut blended_pose = Pose3D::new(skeleton.clone());
	blended_pose.blend(&pose, 0.5, None);
	assert_list_near(blended_pose.get_morph_weights(), &[0.375, 0.125, 0.5], 1e-12, "반만 섞기");
	blended_pose.blend(&pose, 1.0, Some(&PoseMask3D::new(skeleton.clone(), 0.0)));
	assert_eq!(blended_pose.get_morph_weights(), &[0.375, 0.125, 0.5]);
	let mut additive_pose = Pose3D::new(skeleton.clone());
	smile_clip.get_additive_clip().sample(0.5, &mut additive_pose);
	let mut base_pose = Pose3D::new(skeleton.clone());
	base_pose.add_additive(&additive_pose, 0.5, None);
	assert_list_near(base_pose.get_morph_weights(), &[0.5, 0.125, 0.5], 1e-12, "첫 자세와의 차이를 반만 얹기");
	base_pose.begin_accumulation();
	base_pose.accumulate(&Pose3D::new(skeleton), 1.0);
	base_pose.accumulate(&pose, 1.0);
	assert!(base_pose.finish_accumulation());
	assert_list_near(base_pose.get_morph_weights(), &[0.375, 0.125, 0.5], 1e-12, "여럿 섞기");
	assert!(base_pose.is_morph_driven(0) && !base_pose.is_morph_driven(1));
}

//==============================================================================
/// 1 차원 무게.
//==============================================================================
#[test]
fn one_dimensional_weights() {
	let skeleton = create_body_skeleton();
	let mut tree = BlendTree3D::new(BlendTreeType3D::OneDimensional);
	tree.add_child(AnimationClip3D::new(skeleton.clone(), "run", 0.8, Vec::new()), 4.0, 0.0);
	tree.add_child(AnimationClip3D::new(skeleton.clone(), "idle", 2.0, Vec::new()), 0.0, 0.0);
	tree.add_child(AnimationClip3D::new(skeleton, "walk", 1.2, Vec::new()), 1.0, 0.0);
	assert_eq!(tree.calculate_weights(&[-3.0]), vec![0.0, 1.0, 0.0]);
	assert_eq!(tree.calculate_weights(&[9.0]), vec![1.0, 0.0, 0.0]);
	assert_eq!(tree.calculate_weights(&[1.0]), vec![0.0, 0.0, 1.0]);
	assert_list_near(&tree.calculate_weights(&[2.5]), &[0.5, 0.0, 0.5], 1e-12, "사이");
	for step in 0..=100 {
		assert_near(tree.calculate_weights(&[step as f64 * 0.05]).iter().sum(), 1.0, 1e-12, "합은 1");
	}
}

//==============================================================================
/// 2 차원 무게의 합, 점 위, 이어짐.
//==============================================================================
#[test]
fn two_dimensional_weights_are_continuous() {
	let skeleton = create_body_skeleton();
	let create_clip = |name: &str| AnimationClip3D::new(skeleton.clone(), name, 1.0, Vec::new());
	let mut direction_point_list = vec![[0.0, 0.0]];
	for index in 0..8 {
		direction_point_list.push([(index as f64 * PI / 4.0).cos(), (index as f64 * PI / 4.0).sin()]);
	}
	let mut grid_point_list = Vec::new();
	for row in -1..=1 {
		for column in -1..=1 {
			grid_point_list.push([column as f64, row as f64]);
		}
	}
	let scattered_point_list = vec![[0.0, 0.0], [2.0, 0.3], [-1.1, 0.8], [0.4, 1.9], [-0.5, -1.7], [1.3, -0.9], [0.6, 0.7]];
	for point_list in [&direction_point_list, &grid_point_list, &scattered_point_list] {
		let mut tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
		for point in point_list.iter() {
			tree.add_child(create_clip("clip"), point[0], point[1]);
		}
		for (point_index, point) in point_list.iter().enumerate() {
			assert_near(tree.calculate_weights(point)[point_index], 1.0, 1e-9, "점 위에서는 그 자식만");
		}
		let mut previous_weight_list: Option<Vec<f64>> = None;
		let mut largest_jump = 0.0f64;
		for step in 0..=6000 {
			let angle = step as f64 * 0.013;
			let radius = 2.6 * step as f64 / 6000.0;
			let weight_list = tree.calculate_weights(&[angle.cos() * radius, angle.sin() * radius]);
			assert_near(weight_list.iter().sum(), 1.0, 1e-9, "합은 1");
			assert!(weight_list.iter().filter(|weight| **weight > 0.0).count() <= 3);
			assert!(weight_list.iter().all(|weight| *weight >= 0.0));
			if let Some(previous_weight_list) = previous_weight_list.as_ref() {
				for (weight, previous_weight) in weight_list.iter().zip(previous_weight_list.iter()) {
					largest_jump = largest_jump.max((weight - previous_weight).abs());
				}
			}
			previous_weight_list = Some(weight_list);
		}
		assert!(largest_jump < 0.09, "무게가 이어진다: {}", largest_jump);
	}
	let mut scattered_tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
	for point in scattered_point_list.iter() {
		scattered_tree.add_child(create_clip("clip"), point[0], point[1]);
	}
	let weight_list = scattered_tree.calculate_weights(&[0.31, 0.42]);
	let average_x: f64 = weight_list.iter().zip(scattered_point_list.iter()).map(|(weight, point)| weight * point[0]).sum();
	let average_y: f64 = weight_list.iter().zip(scattered_point_list.iter()).map(|(weight, point)| weight * point[1]).sum();
	assert_list_near(&[average_x, average_y], &[0.31, 0.42], 1e-12, "무게중심 좌표");

	// 한 줄에 놓인 점과 점 하나.
	let mut line_tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
	line_tree.add_child(create_clip("only"), 3.0, 3.0);
	assert_eq!(line_tree.calculate_weights(&[0.0, 0.0]), vec![1.0]);
	line_tree.add_child(create_clip("back"), 0.0, -1.0);
	line_tree.add_child(create_clip("same"), 3.0, 3.0);
	assert_list_near(&line_tree.calculate_weights(&[1.5, 1.0]), &[0.5, 0.5, 0.0], 1e-12, "한 줄, 겹친 점은 먼저 것");
	let mut vertical_tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
	for y in [1.0, -1.0, 0.0] {
		vertical_tree.add_child(create_clip("line"), 0.0, y);
	}
	assert_list_near(&vertical_tree.calculate_weights(&[4.0, 0.25]), &[0.25, 0.0, 0.75], 1e-12, "세로 한 줄은 이웃 둘");
}

//==============================================================================
/// 직접 무게와 겹친 트리.
//==============================================================================
#[test]
fn direct_weights_and_nested_tree() {
	let skeleton = create_body_skeleton();
	let mut direct_tree = BlendTree3D::new(BlendTreeType3D::Direct);
	direct_tree.add_direct_child(create_place_clip(&skeleton, "a", 1.0, 10.0), "a");
	direct_tree.add_direct_child(create_place_clip(&skeleton, "b", 3.0, 20.0), "b");
	assert_list_near(&direct_tree.calculate_weights(&[2.0, 6.0]), &[0.25, 0.75], 1e-12, "합이 1 이 되게");
	assert_eq!(direct_tree.calculate_weights(&[-1.0, 0.0]), vec![0.0, 0.0]);
	let mut speed_tree = BlendTree3D::new(BlendTreeType3D::OneDimensional);
	speed_tree.set_parameter_names("speed", "");
	speed_tree.add_child(create_place_clip(&skeleton, "slow", 2.0, 100.0), 0.0, 0.0);
	let direct_index = speed_tree.add_child(direct_tree, 1.0, 0.0);
	speed_tree.set_child_speed(direct_index, 2.0);
	let mut animator = Animator3D::new(skeleton);
	add_base_state(&mut animator, "move", speed_tree);
	animator.set_float("speed", 0.5);
	animator.set_float("a", 1.0);
	animator.set_float("b", 1.0);
	animator.update(0.75);
	assert_near(read_root_x(&animator), 0.5 * 100.0 + 0.25 * 10.0 + 0.25 * 20.0, 1e-12, "겹친 트리의 무게는 곱");
	assert_near(base_layer(&animator).get_current_normalized_time(), 0.75 / (0.5 * 2.0 + 0.25 * 0.5 + 0.25 * 1.5), 1e-12, "한 바퀴 길이는 (길이 / 속도) 의 무게 평균");
}

//==============================================================================
/// 길이가 다른 클립의 발 맞춤.
//==============================================================================
#[test]
fn clips_of_different_length_stay_in_step() {
	let skeleton = create_body_skeleton();
	let create_step_clip = |name: &str, duration: f64| {
		let channel = create_channel(4, AnimationPath::Translation, &[0.0, duration / 2.0, duration], &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
		AnimationClip3D::new(skeleton.clone(), name, duration, vec![channel])
	};
	let mut tree = BlendTree3D::new(BlendTreeType3D::OneDimensional);
	tree.set_parameter_names("speed", "");
	tree.add_child(create_step_clip("walk", 1.2), 0.0, 0.0);
	tree.add_child(create_step_clip("run", 0.6), 1.0, 0.0);
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "move", tree);
	for frame_index in 0..400 {
		animator.set_float("speed", 0.5 + 0.5 * (frame_index as f64 * 0.05).sin());
		animator.update(1.0 / 60.0);
		let normalized_time = base_layer(&animator).get_current_normalized_time();
		let cycle = normalized_time - normalized_time.floor();
		let expected = if cycle < 0.5 {
			cycle * 2.0
		}
		else {
			2.0 - cycle * 2.0
		};
		assert_near(animator.get_pose().get_joint_translation(4).y, expected, 1e-9, "섞어도 발 높이는 한 클립과 같다");
	}
	let mut offset_clip = create_step_clip("offset", 1.0);
	offset_clip.set_cycle_offset(0.5);
	let mut pose = Pose3D::new(skeleton.clone());
	offset_clip.sample(0.0, &mut pose);
	assert_near(pose.get_joint_translation(4).y, 1.0, 1e-12, "시작 어긋남");
}

//==============================================================================
/// 전이의 조건, 종료 시각, 겹치는 시간.
//==============================================================================
#[test]
fn transitions_follow_conditions_and_exit_time() {
	let skeleton = create_body_skeleton();
	let mut animator = Animator3D::new(skeleton.clone());
	let idle_index = add_base_state(&mut animator, "idle", create_place_clip(&skeleton, "idle", 1.0, 0.0));
	let run_index = add_base_state(&mut animator, "run", create_place_clip(&skeleton, "run", 0.5, 8.0));
	let mut hit_clip = create_place_clip(&skeleton, "hit", 0.4, -8.0);
	hit_clip.set_loop(false);
	let hit_index = add_base_state(&mut animator, "hit", hit_clip);
	assert_eq!(base_layer(&animator).find_state_index("hit"), Some(hit_index));
	let mut to_run = AnimationTransition3D::new(Some(idle_index), Some(run_index));
	to_run.set_duration(0.2);
	to_run.add_condition("speed", AnimationConditionMode::Greater, 1.0);
	let mut to_hit = AnimationTransition3D::new(None, Some(hit_index));
	to_hit.add_condition("hit", AnimationConditionMode::If, 0.0);
	let mut to_idle = AnimationTransition3D::new(Some(hit_index), Some(idle_index));
	to_idle.set_exit_time(Some(1.0));
	to_idle.set_duration(0.1);
	for transition in [to_run, to_hit, to_idle] {
		animator.get_layer_mut(0).expect("base").add_transition(transition);
	}

	animator.update(0.1);
	assert!(!base_layer(&animator).is_in_transition());
	animator.set_float("speed", 2.0);
	animator.update(0.1);
	assert_eq!((base_layer(&animator).get_next_state_index(), base_layer(&animator).get_transition_weight()), (Some(run_index), 0.0));
	assert_near(read_root_x(&animator), 0.0, 1e-12, "막 탔을 때는 앞 상태");
	animator.update(0.05);
	assert_near(read_root_x(&animator), 2.0, 1e-12, "겹치는 시간의 4 분의 1");
	animator.set_trigger("hit");
	animator.update(0.05);
	assert_eq!(base_layer(&animator).get_next_state_index(), Some(run_index));
	assert!(animator.get_trigger("hit"));
	animator.update(0.1);
	assert_eq!(base_layer(&animator).get_current_state_index(), Some(hit_index));
	assert!(!animator.get_trigger("hit"));
	animator.update(0.3);
	assert_eq!(base_layer(&animator).get_current_state_index(), Some(hit_index));
	animator.update(0.2);
	assert_eq!(base_layer(&animator).get_next_state_index(), Some(idle_index));
	animator.play(0, run_index, 0.25);
	assert_eq!(base_layer(&animator).get_current_normalized_time(), 0.25);
	assert!(!base_layer(&animator).is_in_transition());
}

//==============================================================================
/// 끼어들기는 얼린 자세에서 이어진다.
//==============================================================================
#[test]
fn interruption_continues_from_frozen_pose() {
	let skeleton = create_body_skeleton();
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "idle", create_place_clip(&skeleton, "idle", 1.0, 0.0));
	add_base_state(&mut animator, "run", create_place_clip(&skeleton, "run", 1.0, 10.0));
	add_base_state(&mut animator, "jump", create_place_clip(&skeleton, "jump", 1.0, 50.0));
	let mut to_run = AnimationTransition3D::new(Some(0), Some(1));
	to_run.set_duration(0.4);
	to_run.set_interruptible(true);
	to_run.add_condition("run", AnimationConditionMode::If, 0.0);
	let mut to_jump = AnimationTransition3D::new(Some(1), Some(2));
	to_jump.set_duration(0.2);
	to_jump.add_condition("jump", AnimationConditionMode::If, 0.0);
	for transition in [to_run, to_jump] {
		animator.get_layer_mut(0).expect("base").add_transition(transition);
	}
	animator.set_bool("run", true);
	animator.update(0.1);
	animator.update(0.1);
	assert_near(read_root_x(&animator), 2.5, 1e-12, "끊기 앞");
	animator.set_trigger("jump");
	animator.update(0.1);
	assert_eq!(base_layer(&animator).get_current_state_index(), Some(1));
	assert_eq!(base_layer(&animator).get_next_state_index(), Some(2));
	assert_near(read_root_x(&animator), 5.0, 1e-12, "끊긴 순간의 자세 그대로");
	animator.update(0.1);
	assert_near(read_root_x(&animator), 27.5, 1e-12, "얼린 자세와 새 상태의 반");
	animator.cross_fade(0, 0, 0.1, 0.0);
	animator.update(0.05);
	assert_near(read_root_x(&animator), 13.75, 1e-12, "얼린 자세를 다시 얼려 섞는다");
	animator.update(0.05);
	assert_near(read_root_x(&animator), 0.0, 1e-12, "섞기가 끝나면 새 상태만");
	assert_eq!(base_layer(&animator).get_current_state_index(), Some(0));
}

//==============================================================================
/// 층: 마스크, 더하기, 비치는 상태.
//==============================================================================
#[test]
fn layers_override_add_and_pass_through() {
	let skeleton = create_body_skeleton();
	let create_clip = |name: &str, value_list: &[f64]| {
		let times: Vec<f64> = (0..value_list.len()).map(|index| index as f64).collect();
		let values: Vec<f64> = value_list.iter().flat_map(|value| [*value, 0.0, 0.0]).collect();
		AnimationClip3D::new(skeleton.clone(), name, 1.0, (0..5).map(|joint_index| create_channel(joint_index, AnimationPath::Translation, &times, &values)).collect())
	};
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "base", create_clip("base", &[1.0]));
	let mut upper_layer = AnimatorLayer3D::new("upper");
	let mut mask = PoseMask3D::new(skeleton.clone(), 0.0);
	mask.set_branch_weight(2, 1.0);
	upper_layer.set_mask(Some(Rc::new(mask)));
	upper_layer.add_state(AnimationState3D::new("none", None));
	upper_layer.add_state(AnimationState3D::new("aim", Some(create_clip("aim", &[9.0]).into())));
	assert_eq!(animator.add_layer(upper_layer), 1);
	let mut breathe_layer = AnimatorLayer3D::new("breathe");
	breathe_layer.set_blend_mode(AnimatorLayerBlendMode::Additive);
	breathe_layer.set_weight(0.5);
	breathe_layer.add_state(AnimationState3D::new("breathe", Some(create_clip("breathe", &[100.0, 104.0]).into())));
	animator.add_layer(breathe_layer);
	let read_x = |animator: &Animator3D, joint_index: usize| animator.get_pose().get_joint_translation(joint_index).x;
	animator.update(0.25);
	assert_list_near(&[read_x(&animator, 0), read_x(&animator, 2)], &[1.5, 1.5], 1e-12, "없음 상태는 비치고, 더하기는 첫 자세와의 차이만 반");
	animator.cross_fade(1, 1, 0.5, 0.0);
	animator.update(0.25);
	assert_list_near(&[read_x(&animator, 0), read_x(&animator, 4), read_x(&animator, 2), read_x(&animator, 3)], &[2.0, 2.0, 6.0, 6.0], 1e-12, "나타나는 상체는 반만, 하체는 그대로");
	animator.update(0.25);
	assert_list_near(&[read_x(&animator, 1), read_x(&animator, 2)], &[2.5, 10.5], 1e-12, "다 나타난 상체");
	animator.get_layer_mut(1).expect("upper").set_weight(0.0);
	animator.get_layer_mut(2).expect("breathe").set_weight(0.0);
	animator.update(0.1);
	assert_list_near(&[read_x(&animator, 0), read_x(&animator, 2)], &[1.0, 1.0], 1e-12, "무게 0 인 층은 없는 것");
}

//==============================================================================
/// 모인 사건의 이름을 쉼표로 이은 글.
//==============================================================================
fn take_event_names(animator: &mut Animator3D) -> String {
	animator.take_events().iter().map(|event| event.get_name()).collect::<Vec<&str>>().join(",")
}

//==============================================================================
/// 사건의 차례와 되풀이 경계.
//==============================================================================
#[test]
fn events_fire_in_order_across_loops() {
	let skeleton = create_body_skeleton();
	let mut clip = AnimationClip3D::new(skeleton.clone(), "walk", 1.0, Vec::new());
	clip.add_event("middle", 0.5);
	clip.add_event("start", 0.0);
	clip.add_event("end", 1.0);
	clip.add_event("middleSecond", 0.5);
	let clip = Rc::new(clip);
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "walk", clip.clone());
	animator.update(0.0);
	assert_eq!(take_event_names(&mut animator), "");
	animator.update(0.25);
	assert_eq!(take_event_names(&mut animator), "start");
	animator.update(0.25);
	assert_eq!(take_event_names(&mut animator), "middle,middleSecond");
	animator.update(0.25);
	assert_eq!(take_event_names(&mut animator), "");
	animator.update(0.25);
	assert_eq!(take_event_names(&mut animator), "end,start");
	animator.update(2.5);
	assert_eq!(take_event_names(&mut animator), "middle,middleSecond,end,start,middle,middleSecond,end,start,middle,middleSecond");
	animator.get_layer_mut(0).expect("base").get_states_mut()[0].set_speed(-1.0);
	animator.update(1.0);
	assert_eq!(take_event_names(&mut animator), "start,end,middleSecond,middle");

	// 되풀이하지 않는 클립은 끝 사건을 한 번만 낸다.
	let mut once_clip = AnimationClip3D::new(skeleton.clone(), "once", 0.5, Vec::new());
	once_clip.set_loop(false);
	once_clip.add_event("end", 0.5);
	let mut once_animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut once_animator, "once", once_clip);
	let mut event_count = 0;
	for _frame_index in 0..100 {
		once_animator.update(1.0 / 30.0);
		event_count += once_animator.take_events().len();
	}
	assert_eq!(event_count, 1);

	// 작은 걸음으로 60 초를 돌아도 바퀴마다 정확히 한 번씩.
	let mut long_animator = Animator3D::new(skeleton);
	add_base_state(&mut long_animator, "walk", clip);
	let mut middle_count = 0;
	for _frame_index in 0..60 * 144 {
		long_animator.update(1.0 / 144.0);
		middle_count += long_animator.take_events().iter().filter(|event| event.get_name() == "middle").count();
	}
	assert_eq!(middle_count, 60);
}

//==============================================================================
/// 섞는 상태의 사건은 몫을 달고 난다.
//==============================================================================
#[test]
fn events_carry_blend_weight() {
	let skeleton = create_body_skeleton();
	let create_clip = |name: &str| {
		let mut clip = AnimationClip3D::new(skeleton.clone(), name, 1.0, Vec::new());
		clip.add_event("foot", 0.5);
		clip
	};
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "walk", create_clip("walk"));
	add_base_state(&mut animator, "run", create_clip("run"));
	animator.update(0.4);
	animator.cross_fade(0, 1, 0.4, 0.4);
	animator.update(0.1);
	let event_list = animator.take_events();
	assert_eq!(event_list.iter().map(|event| event.get_clip_name()).collect::<Vec<&str>>(), vec!["walk", "run"]);
	assert_list_near(&event_list.iter().map(|event| event.get_weight()).collect::<Vec<f64>>(), &[0.75, 0.25], 1e-12, "몫");
	assert_eq!(event_list[0].get_layer_index(), 0);
}

//==============================================================================
/// 트리거 하나로 두 층이 함께 넘어간다.
//==============================================================================
#[test]
fn one_trigger_moves_every_layer() {
	let mut animator = Animator3D::new(create_body_skeleton());
	animator.add_layer(AnimatorLayer3D::new("upper"));
	for layer_index in 0..2 {
		let layer = animator.get_layer_mut(layer_index).expect("layer");
		layer.add_state(AnimationState3D::new("none", None));
		layer.add_state(AnimationState3D::new("attack", None));
		let mut to_attack = AnimationTransition3D::new(Some(0), Some(1));
		to_attack.add_condition("attack", AnimationConditionMode::If, 0.0);
		layer.add_transition(to_attack);
	}
	animator.set_trigger("attack");
	animator.update(0.1);
	assert_eq!(animator.get_layer(0).expect("base").get_current_state_index(), Some(1));
	assert_eq!(animator.get_layer(1).expect("upper").get_current_state_index(), Some(1));
	assert!(!animator.get_trigger("attack"));
}

//==============================================================================
/// 뿌리 옮김의 합은 클립의 옮김과 같다.
//==============================================================================
#[test]
fn root_motion_sum_matches_clip() {
	for is_armature in [false, true] {
		// 부모가 돌아가 있고(블렌더의 위 축 z) 크기가 0.01 인 뼈대에서도 모델 공간으로 나온다.
		let (skeleton, translation_list) = if is_armature {
			let mut armature = create_joint("armature", None, 0.0, 0.0, 0.0);
			armature.rotation = Quaternion::create_from_euler(-PI / 2.0, 0.0, 0.0);
			armature.scale = Vector3::create(0.01, 0.01, 0.01);
			(create_skeleton(vec![armature, create_joint("root", Some(0), 0.0, 0.0, 0.0), create_joint("hips", Some(1), 0.0, 0.0, 100.0)]), [0.0, 0.0, 0.0, 50.0, -150.0, 20.0, 0.0, -300.0, 0.0])
		}
		else {
			(create_skeleton(vec![create_joint("armature", None, 0.0, 0.0, 0.0), create_joint("root", Some(0), 0.0, 0.0, 0.0), create_joint("hips", Some(1), 0.0, 1.0, 0.0)]), [0.0, 0.0, 0.0, 0.5, 0.2, 1.5, 0.0, 0.0, 3.0])
		};
		let clip = Rc::new(AnimationClip3D::new(skeleton.clone(), "walk", 2.0, vec![create_channel(1, AnimationPath::Translation, &[0.0, 1.0, 2.0], &translation_list)]));
		for frame_rate in [30, 60, 144] {
			let mut animator = Animator3D::new(skeleton.clone());
			add_base_state(&mut animator, "walk", clip.clone());
			animator.set_root_motion_joint(Some(1));
			let mut position = [0.0; 3];
			for _frame_index in 0..frame_rate * 5 {
				animator.update(1.0 / frame_rate as f64);
				let translation = animator.get_root_motion_translation();
				position[0] += translation.x;
				position[1] += translation.y;
				position[2] += translation.z;
				let root_position = read_model_position(animator.get_pose_mut(), 1);
				assert_list_near(&[root_position[0], root_position[2]], &[0.0, 0.0], 1e-9, "몸은 제자리");
			}
			assert_list_near(&position, &[0.5, 0.0, 7.5], 1e-9, "5 초 = 두 바퀴 반의 옮김");
			let time = base_layer(&animator).get_current_normalized_time();
			assert_near(read_model_position(animator.get_pose_mut(), 1)[1], (time - time.floor()) * 0.4, 1e-9, "세로는 자세에 남는다");
		}
	}
}

//==============================================================================
/// 돌면서 가는 뿌리 옮김.
//==============================================================================
#[test]
fn root_motion_with_turning() {
	let skeleton = create_skeleton(vec![create_joint("root", None, 0.0, 0.0, 0.0)]);
	let mut times = Vec::new();
	let mut translation_list = Vec::new();
	let mut rotation_list = Vec::new();
	for key_index in 0..=30 {
		let angle = key_index as f64 / 30.0 * PI / 2.0;
		times.push(key_index as f64 / 30.0);
		translation_list.extend_from_slice(&[1.0 - angle.cos(), 0.0, angle.sin()]);
		rotation_list.extend_from_slice(&[0.0, (angle / 2.0).sin(), 0.0, (angle / 2.0).cos()]);
	}
	let clip = AnimationClip3D::new(skeleton.clone(), "turn", 1.0, vec![create_channel(0, AnimationPath::Translation, &times, &translation_list), create_channel(0, AnimationPath::Rotation, &times, &rotation_list)]);
	let mut animator = Animator3D::new(skeleton);
	add_base_state(&mut animator, "turn", clip);
	animator.set_root_motion_joint(Some(0));
	let mut heading = Quaternion::identity();
	let mut position = [0.0, 0.0];
	let mut advance = |animator: &mut Animator3D, delta_time: f64| {
		animator.update(delta_time);
		let translation = animator.get_root_motion_translation();
		let angle = 2.0 * heading.y.atan2(heading.w);
		position[0] += translation.x * angle.cos() + translation.z * angle.sin();
		position[1] += translation.z * angle.cos() - translation.x * angle.sin();
		heading = heading.multiply(animator.get_root_motion_rotation());
		(position, heading)
	};
	let mut result = ([0.0, 0.0], Quaternion::identity());
	for _frame_index in 0..60 {
		result = advance(&mut animator, 1.0 / 60.0);
		assert_near(animator.get_pose().get_joint_rotation(0).y, 0.0, 1e-9, "도는 동안 몸의 돌림은 빠져 있다");
	}
	assert_list_near(&result.0, &[1.0, 1.0], 1e-9, "네 바퀴의 1");
	assert_list_near(&[result.1.y, result.1.w], &[(PI / 4.0).sin(), (PI / 4.0).cos()], 1e-9, "90 도");
	let root_rotation = animator.get_pose().get_joint_rotation(0);
	assert_list_near(&[root_rotation.y, root_rotation.w.abs()], &[0.0, 1.0], 1e-9, "몸의 돌림은 빠진다");
	result = advance(&mut animator, 3.0);
	assert_list_near(&result.0, &[0.0, 0.0], 1e-9, "한 갱신에 세 바퀴를 더 돌면 제자리");
	animator.get_layer_mut(0).expect("base").get_states_mut()[0].set_speed(-1.0);
	result = advance(&mut animator, 2.5);
	let angle = -2.5 * PI / 2.0;
	assert_list_near(&result.0, &[1.0 - angle.cos(), angle.sin()], 1e-9, "거꾸로 두 바퀴 반");

	// 돌림을 끄면 자세에 남는다.
	animator.set_root_motion_parts(true, true, false);
	animator.play(0, 0, 0.0);
	animator.get_layer_mut(0).expect("base").get_states_mut()[0].set_speed(1.0);
	animator.update(0.5);
	assert_near(animator.get_root_motion_rotation().y, 0.0, 1e-12, "돌림을 껐다");
	assert_near(animator.get_pose().get_joint_rotation(0).y, (PI / 8.0).sin(), 1e-9, "자세에 남은 돌림");
}

//==============================================================================
/// 전이와 트리의 뿌리 옮김은 무게로 섞인다.
//==============================================================================
#[test]
fn root_motion_blends_by_weight() {
	let skeleton = create_skeleton(vec![create_joint("root", None, 0.0, 0.0, 0.0)]);
	let create_clip = |name: &str, duration: f64, z: f64| AnimationClip3D::new(skeleton.clone(), name, duration, vec![create_channel(0, AnimationPath::Translation, &[0.0, duration], &[0.0, 0.0, 0.0, 0.0, 0.0, z])]);
	let mut tree = BlendTree3D::new(BlendTreeType3D::OneDimensional);
	tree.set_parameter_names("speed", "");
	tree.add_child(create_clip("walk", 1.0, 1.0), 0.0, 0.0);
	tree.add_child(create_clip("run", 0.5, 2.0), 1.0, 0.0);
	let mut animator = Animator3D::new(skeleton.clone());
	add_base_state(&mut animator, "move", tree);
	add_base_state(&mut animator, "stand", create_clip("stand", 1.0, 0.0));
	animator.set_root_motion_joint(Some(0));
	animator.set_float("speed", 0.5);
	animator.update(0.1);
	assert_near(animator.get_root_motion_translation().z, 0.1 / 0.75 * 1.5, 1e-12, "한 바퀴에 보폭의 평균만큼");
	animator.cross_fade(0, 1, 0.4, 0.0);
	animator.update(0.1);
	assert_near(animator.get_root_motion_translation().z, 0.75 * 0.1 / 0.75 * 1.5, 1e-12, "나가는 상태의 몫만큼");
}

//==============================================================================
/// 두 자리의 거리.
//==============================================================================
fn measure_distance(left: Vector3, right: Vector3) -> f64 {
	left.distance(right)
}

//==============================================================================
/// 두 돌림의 내적의 크기. (같은 돌림이면 1)
//==============================================================================
fn measure_rotation_match(left: Quaternion, right: Quaternion) -> f64 {
	(left.x * right.x + left.y * right.y + left.z * right.z + left.w * right.w).abs()
}

//==============================================================================
/// 벡터를 돌림으로 돌리기.
//==============================================================================
fn rotate_by(rotation: Quaternion, x: f64, y: f64, z: f64) -> Vector3 {
	let rotated = rotation.multiply(Quaternion::create(x, y, z, 0.0)).multiply(Quaternion::create(-rotation.x, -rotation.y, -rotation.z, rotation.w));
	Vector3::create(rotated.x, rotated.y, rotated.z)
}

//==============================================================================
/// 돌림이 있는 관절 서술 하나.
//==============================================================================
fn create_rotated_joint(name: &str, parent_index: Option<usize>, translation: [f64; 3], rotation: Quaternion) -> SkeletonJoint3D {
	SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(translation[0], translation[1], translation[2]), rotation, scale: Vector3::one() }
}

//==============================================================================
/// 두 뼈 IK 는 닿는 목표에 닿고 뼈 길이를 지킨다.
//==============================================================================
#[test]
fn two_bone_ik_reaches_and_keeps_lengths() {
	// 어깨에 비틀림 뼈가 있고 부모가 돌아가고 크기가 2 인 팔. (윗뼈 0.6, 아랫뼈 0.5)
	let mut chest = create_rotated_joint("chest", None, [0.1, 1.2, -0.2], Quaternion::create_from_euler(0.3, -0.8, 0.2));
	chest.scale = Vector3::create(2.0, 2.0, 2.0);
	let skeleton = create_skeleton(vec![
		chest,
		create_rotated_joint("shoulder", Some(0), [0.1, 0.0, 0.0], Quaternion::create_from_euler(0.0, 0.0, -0.5)),
		create_joint("twist", Some(1), 0.15, 0.0, 0.0),
		create_rotated_joint("elbow", Some(2), [0.15, 0.0, 0.0], Quaternion::create_from_euler(0.0, 0.4, 0.0)),
		create_rotated_joint("hand", Some(3), [0.25, 0.0, 0.0], Quaternion::create_from_euler(0.2, 0.1, 0.0)),
	]);
	let mut arm_ik = TwoBoneIk3D::new(&skeleton, 1, 3, 4);
	let mut pose = Pose3D::new(skeleton.clone());
	let shoulder = pose.get_model_position(1);
	let rest_rotation = pose.get_model_rotation(4);
	let rest_position = pose.get_model_position(4);
	let pole_direction = Vector3::create(0.2, -1.0, 0.1);
	let mut reached_count = 0;
	for index in 0..400 {
		let height = 1.0 - 2.0 * ((index as f64 * 0.618034) % 1.0);
		let angle = index as f64 * 2.4;
		let radius = 0.02 + 1.38 * ((index as f64 * 0.7548777) % 1.0);
		let horizontal = (1.0 - height * height).sqrt();
		let axis = Vector3::create(angle.cos() * horizontal, height, angle.sin() * horizontal);
		let target = shoulder.add(axis.multiply_scalar(radius));
		pose.set_to_bind();
		arm_ik.set_target_position(target);
		arm_ik.set_pole_direction(if index % 2 == 0 {
			Some(pole_direction)
		}
		else {
			None
		});
		let is_reached = arm_ik.solve(&mut pose);
		assert_eq!(is_reached, (0.1..=1.1).contains(&radius), "닿는 거리인지 {}", radius);
		let elbow = pose.get_model_position(3);
		let hand = pose.get_model_position(4);
		assert_near(measure_distance(pose.get_model_position(1), shoulder), 0.0, 1e-12, "어깨는 제자리");
		assert_list_near(&[measure_distance(shoulder, elbow), measure_distance(elbow, hand)], &[0.6, 0.5], 1e-9, "뼈 길이");
		if is_reached {
			reached_count += 1;
			assert_near(measure_distance(hand, target), 0.0, 1e-7, "목표에 닿는다");
			if index % 2 == 0 {
				// 팔꿈치는 목표 축에 수직인 극 방향 쪽에 있다.
				let bend = elbow.subtract(shoulder);
				let bend_side = bend.subtract(axis.multiply_scalar(bend.dot(axis)));
				let pole_side = pole_direction.subtract(axis.multiply_scalar(pole_direction.dot(axis)));
				if bend_side.length() > 1e-4 {
					assert_near(bend_side.dot(pole_side) / bend_side.length() / pole_side.length(), 1.0, 1e-6, "극 방향");
				}
			}
		}
		else if radius > 1.1 {
			assert_near(measure_distance(shoulder, hand), 1.1, 1e-7, "닿지 않으면 곧게");
			assert_near(measure_distance(hand, target), radius - 1.1, 1e-7, "목표를 가리킨다");
		}
		assert_near(measure_rotation_match(pose.get_model_rotation(4), rest_rotation), 1.0, 1e-9, "손의 돌림은 그대로");
	}
	assert!(reached_count > 200);

	// 무게: 0 이면 그대로, 반이면 반만 간다. 목표 돌림도 맞춘다.
	pose.set_to_bind();
	arm_ik.set_pole_direction(None);
	let target = Vector3::create(shoulder.x + 0.3, shoulder.y - 0.5, shoulder.z + 0.2);
	arm_ik.set_target_position(target);
	arm_ik.set_weight(0.0);
	assert!(!arm_ik.solve(&mut pose));
	assert_eq!(pose.get_values(), skeleton.get_bind_values());
	arm_ik.set_weight(0.5);
	let target_rotation = Quaternion::create_from_euler(1.0, 0.5, -0.3);
	arm_ik.set_target_rotation(Some(target_rotation));
	arm_ik.solve(&mut pose);
	assert_near(measure_distance(pose.get_model_position(4), rest_position.add(target).multiply_scalar(0.5)), 0.0, 1e-9, "반만 간다");
	arm_ik.set_weight(1.0);
	arm_ik.solve(&mut pose);
	assert_near(measure_rotation_match(pose.get_model_rotation(4), target_rotation), 1.0, 1e-12, "목표 돌림");
	assert!(!TwoBoneIk3D::new(&skeleton, 3, 1, 4).solve(&mut pose));
}

//==============================================================================
/// 곧은 다리도 극 방향으로 굽는다.
//==============================================================================
#[test]
fn straight_leg_bends_towards_pole() {
	let skeleton = create_skeleton(vec![create_joint("hip", None, 0.0, 1.0, 0.0), create_joint("knee", Some(0), 0.0, -0.5, 0.0), create_joint("foot", Some(1), 0.0, -0.5, 0.0)]);
	let mut leg_ik = TwoBoneIk3D::new(&skeleton, 0, 1, 2);
	leg_ik.set_target_position(Vector3::create(0.0, 0.3, 0.0));
	leg_ik.set_pole_direction(Some(Vector3::create(0.0, 0.0, 1.0)));
	let mut pose = Pose3D::new(skeleton);
	assert!(leg_ik.solve(&mut pose));
	assert_list_near(&read_model_position(&mut pose, 1), &[0.0, 0.65, (0.25f64 - 0.35 * 0.35).sqrt()], 1e-9, "무릎은 앞으로");
}

//==============================================================================
/// 보기 IK 는 목표를 정확히 보고 몫을 나눈다.
//==============================================================================
#[test]
fn look_at_ik_aims_and_shares_turn() {
	let skeleton = create_skeleton(vec![
		create_rotated_joint("spine", None, [0.0, 1.0, 0.0], Quaternion::create_from_euler(-PI / 2.0, 0.0, 0.0)),
		create_rotated_joint("neck", Some(0), [0.0, 0.0, 0.4], Quaternion::create_from_euler(0.1, 0.0, 0.0)),
		create_rotated_joint("head", Some(1), [0.0, 0.0, 0.1], Quaternion::create_from_euler(0.2, 0.0, 0.3)),
	]);
	let mut look_at = LookAtIk3D::new(skeleton.clone(), &[0, 1, 2], Some(&[1.0, 1.0, 2.0]));
	let mut pose = Pose3D::new(skeleton.clone());
	let bind_rotation = pose.get_model_rotation(2);
	let conjugate = Quaternion::create(-bind_rotation.x, -bind_rotation.y, -bind_rotation.z, bind_rotation.w);
	for target in [[3.0, 1.5, 3.0], [-2.0, 0.2, 1.0], [0.5, 4.0, 0.2], [0.0, 1.6, -5.0]] {
		pose.set_to_bind();
		let target = Vector3::create(target[0], target[1], target[2]);
		look_at.set_target_position(target);
		assert!(look_at.solve(&mut pose));
		let direction = target.subtract(pose.get_model_position(2)).normalize();
		let turn = pose.get_model_rotation(2).multiply(conjugate);
		let forward = rotate_by(turn, 0.0, 0.0, 1.0);
		assert_list_near(&[forward.x, forward.y, forward.z], &[direction.x, direction.y, direction.z], 1e-9, "앞 방향이 목표를 본다");
		assert_near(rotate_by(turn, 1.0, 0.0, 0.0).y, 0.0, 1e-9, "고개가 옆으로 기울지 않는다");
	}

	// 좌우로 80 도 떨어진 목표는 1 : 1 : 2 로 나뉜다.
	pose.set_to_bind();
	let angle = 80.0f64.to_radians();
	look_at.set_target_position(Vector3::create(angle.sin() * 1e6, 1.5, angle.cos() * 1e6));
	look_at.solve(&mut pose);
	let mut bind_pose = Pose3D::new(skeleton);
	let mut measure_turn = |pose: &mut Pose3D, joint_index: usize| (2.0 * measure_rotation_match(pose.get_model_rotation(joint_index), bind_pose.get_model_rotation(joint_index)).min(1.0).acos()).to_degrees();
	let turn_list = [measure_turn(&mut pose, 0), measure_turn(&mut pose, 1), measure_turn(&mut pose, 2)];
	assert_list_near(&turn_list, &[20.0, 40.0, 80.0], 1e-3, "나눈 몫");

	// 한도와 무게.
	look_at.set_maximum_angle(30.0f64.to_radians());
	pose.set_to_bind();
	assert!(!look_at.solve(&mut pose));
	assert_near(measure_turn(&mut pose, 2), 30.0, 1e-3, "한도까지만");
	look_at.set_maximum_angle(PI);
	look_at.set_weight(0.25);
	pose.set_to_bind();
	look_at.solve(&mut pose);
	assert_near(measure_turn(&mut pose, 2), 20.0, 1e-3, "무게만큼만");
}

//==============================================================================
/// 사슬 IK: 닿음, 곧게 펴짐, 한도.
//==============================================================================
#[test]
fn chain_ik_reaches_straightens_and_respects_limits() {
	let mut joint_list = vec![create_joint("tail0", None, 0.0, 0.0, 0.0)];
	for index in 1..=5 {
		joint_list.push(create_rotated_joint("tail", Some(index - 1), [0.0, 0.1, 0.4], Quaternion::create_from_euler(0.2, 0.1 * index as f64, 0.0)));
	}
	let skeleton = create_skeleton(joint_list);
	let bone_length = (0.1f64 * 0.1 + 0.4 * 0.4).sqrt();
	let mut chain_ik = ChainIk3D::new(&skeleton, 0, 5);
	chain_ik.set_iteration(64, 1e-4);
	let mut pose = Pose3D::new(skeleton.clone());
	let check_lengths = |pose: &mut Pose3D| {
		for index in 0..5 {
			assert_near(measure_distance(pose.get_model_position(index), pose.get_model_position(index + 1)), bone_length, 1e-9, "뼈 길이");
		}
	};
	for index in 0..100 {
		let height = 1.0 - 2.0 * ((index as f64 * 0.618034) % 1.0);
		let radius = 0.3 + 1.6 * ((index as f64 * 0.7548777) % 1.0);
		let horizontal = (1.0 - height * height).sqrt();
		let angle = index as f64 * 2.4;
		let target = Vector3::create(angle.cos() * horizontal * radius, height * radius, angle.sin() * horizontal * radius);
		pose.set_to_bind();
		chain_ik.set_target_position(target);
		assert!(chain_ik.solve(&mut pose), "닿는다 {}", index);
		assert_near(measure_distance(pose.get_model_position(5), target), 0.0, 5.0 * bone_length * 1e-4 + 1e-9, "목표에 닿는다");
		check_lengths(&mut pose);
	}

	// 닿을 수 없는 목표로 곧게.
	pose.set_to_bind();
	chain_ik.set_target_position(Vector3::create(6.0, 8.0, 0.0));
	assert!(!chain_ik.solve(&mut pose));
	for index in 1..=5 {
		assert_list_near(&read_model_position(&mut pose, index), &[0.6 * bone_length * index as f64, 0.8 * bone_length * index as f64, 0.0], 1e-9, "곧은 줄 위");
	}

	// 곧은 사슬이 제 줄 위의 가까운 목표를 받아도 굽는다.
	let straight_skeleton = create_skeleton(vec![create_joint("a", None, 0.0, 0.0, 0.0), create_joint("b", Some(0), 0.0, 0.0, 1.0), create_joint("c", Some(1), 0.0, 0.0, 1.0), create_joint("d", Some(2), 0.0, 0.0, 1.0)]);
	let mut straight_ik = ChainIk3D::new(&straight_skeleton, 0, 3);
	straight_ik.set_iteration(64, 1e-4);
	straight_ik.set_target_position(Vector3::create(0.0, 0.0, 1.7));
	assert!(straight_ik.solve(&mut Pose3D::new(straight_skeleton)));

	// 관절 한도: 어느 관절도 들어온 자세에서 20 도 넘게 벗어나지 않는다.
	let limit = 20.0f64.to_radians();
	for index in 0..5 {
		chain_ik.set_joint_limit(index, limit);
	}
	let bind_pose = Pose3D::new(skeleton.clone());
	for target in [[1.0, 1.0, 1.0], [-1.0, 0.5, 0.2], [0.0, -1.5, 0.5]] {
		pose.set_to_bind();
		chain_ik.set_target_position(Vector3::create(target[0], target[1], target[2]));
		chain_ik.solve(&mut pose);
		check_lengths(&mut pose);
		for index in 0..5 {
			let turn = 2.0 * measure_rotation_match(pose.get_joint_rotation(index), bind_pose.get_joint_rotation(index)).min(1.0).acos();
			assert!(turn <= limit + 1e-6, "한도 안 {}", index);
		}
	}
	pose.set_to_bind();
	chain_ik.set_weight(0.0);
	chain_ik.solve(&mut pose);
	assert_eq!(pose.get_values(), skeleton.get_bind_values());
}

//==============================================================================
/// 옆으로 뻗은 관절 다섯의 사슬이 달린 머리.
//==============================================================================
fn create_hair_skeleton() -> Rc<Skeleton3D> {
	let mut joint_list = vec![create_joint("head", None, 0.0, 1.5, 0.0), create_joint("hair0", Some(0), 0.0, 0.12, 0.0)];
	for index in 1..=4 {
		joint_list.push(create_joint("hair", Some(index), 0.1, 0.0, 0.0));
	}
	create_skeleton(joint_list)
}

//==============================================================================
/// 스프링 본 값 하나.
//==============================================================================
fn create_spring_settings(stiffness: f64, gravity_power: f64, drag_force: f64, hit_radius: f64) -> SpringBoneSettings3D {
	SpringBoneSettings3D { stiffness, gravity_power, drag_force, hit_radius, ..SpringBoneSettings3D::default() }
}

//==============================================================================
/// 머리카락 사슬 하나가 든 모음.
//==============================================================================
fn create_hair_system(skeleton: &Rc<Skeleton3D>, settings: SpringBoneSettings3D) -> SpringBoneSystem3D {
	let mut chain = SpringBoneChain3D::new(skeleton, &skeleton.get_joint_chain(1, 5));
	chain.set_settings(settings);
	let mut system = SpringBoneSystem3D::new(skeleton);
	system.add_chain(chain);
	system
}

//==============================================================================
/// 스프링 본의 한 걸음은 명세의 셈과 같다.
//==============================================================================
#[test]
fn spring_bone_step_matches_specification() {
	let skeleton = create_skeleton(vec![create_joint("root", None, 0.0, 1.0, 0.0), create_joint("bone", Some(0), 0.2, 0.0, 0.0), create_joint("tip", Some(1), 0.3, 0.1, 0.0)]);
	let mut system = SpringBoneSystem3D::new(&skeleton);
	let mut chain = SpringBoneChain3D::new(&skeleton, &[1, 2]);
	chain.set_settings(create_spring_settings(0.8, 0.6, 0.35, 0.0));
	system.add_chain(chain);
	let mut pose = Pose3D::new(skeleton);
	let length = (0.3f64 * 0.3 + 0.1 * 0.1).sqrt();
	let mut tails: Option<([f64; 2], [f64; 2])> = None;
	for frame_index in 0..120 {
		let angle = 0.5 * (frame_index as f64 * 0.12).sin();
		pose.set_to_bind();
		pose.set_joint_rotation(0, Quaternion::create_from_euler(0.0, 0.0, angle));
		system.update(&mut pose, 1.0 / 60.0);
		let rotate = |x: f64, y: f64| [x * angle.cos() - y * angle.sin(), x * angle.sin() + y * angle.cos()];
		let head = [rotate(0.2, 0.0)[0], 1.0 + rotate(0.2, 0.0)[1]];
		let rest = rotate(0.3 / length, 0.1 / length);
		let (previous_tail, current_tail) = tails.unwrap_or_else(|| {
			let tail = [head[0] + rest[0] * length, head[1] + rest[1] * length];
			(tail, tail)
		});
		let gravity = [0.0, -0.6 / 60.0];
		let mut next_tail = [0.0; 2];
		for axis in 0..2 {
			next_tail[axis] = current_tail[axis] + (current_tail[axis] - previous_tail[axis]) * (1.0 - 0.35) + rest[axis] * 0.8 / 60.0 + gravity[axis];
		}
		let distance = ((next_tail[0] - head[0]).powi(2) + (next_tail[1] - head[1]).powi(2)).sqrt();
		for axis in 0..2 {
			next_tail[axis] = head[axis] + (next_tail[axis] - head[axis]) / distance * length;
		}
		tails = Some((current_tail, next_tail));
		assert_list_near(&read_model_position(&mut pose, 2), &[next_tail[0], next_tail[1], 0.0], 1e-9, "명세와 같은 끝자리");
	}
}

//==============================================================================
/// 중력으로 처지고 뼈 길이를 지키고 뻣뻣하면 돌아온다.
//==============================================================================
#[test]
fn spring_bone_hangs_and_returns() {
	let skeleton = create_hair_skeleton();
	let mut system = create_hair_system(&skeleton, create_spring_settings(0.02, 1.0, 0.3, 0.0));
	let mut pose = Pose3D::new(skeleton);
	let run = |system: &mut SpringBoneSystem3D, pose: &mut Pose3D| {
		for _frame_index in 0..600 {
			pose.set_to_bind();
			system.update(pose, 1.0 / 60.0);
			for joint_index in 1..5 {
				assert_near(measure_distance(pose.get_model_position(joint_index), pose.get_model_position(joint_index + 1)), 0.1, 1e-9, "뼈 길이");
			}
		}
		pose.get_model_position(5)
	};
	let hanging = run(&mut system, &mut pose);
	assert!(hanging.y < 1.62 - 0.39 && hanging.x.abs() < 0.05, "거의 아래로 처진다: {:?}", hanging);
	assert_near(measure_distance(pose.get_model_position(1), Vector3::create(0.0, 1.62, 0.0)), 0.0, 1e-12, "첫 관절은 제자리");
	system.get_chain_mut(0).expect("chain").set_settings(create_spring_settings(4.0, 0.0, 0.5, 0.0));
	let returned = run(&mut system, &mut pose);
	assert_list_near(&[returned.x, returned.y], &[0.4, 1.62], 1e-6, "뻣뻣하면 원래 자세로");
}

//==============================================================================
/// 스프링 본은 공과 캡슐을 뚫지 않는다.
//==============================================================================
#[test]
fn spring_bone_does_not_penetrate_colliders() {
	let skeleton = create_hair_skeleton();
	let hit_radius = 0.015;
	let mut system = create_hair_system(&skeleton, create_spring_settings(0.05, 1.5, 0.2, hit_radius));
	system.add_collider(SpringBoneCollider3D::create_sphere(0, Vector3::create(0.12, 0.02, 0.01), 0.08));
	system.add_collider(SpringBoneCollider3D::create_capsule(0, Vector3::create(-0.2, -0.2, 0.03), Vector3::create(0.4, -0.16, 0.03), 0.06));
	let mut pose = Pose3D::new(skeleton);
	let mut smallest_gap = f64::INFINITY;
	let mut touch_count = 0;
	for frame_index in 0..1440 {
		// 144 프레임으로 머리를 흔든다.
		pose.set_to_bind();
		pose.set_joint_rotation(0, Quaternion::create_from_euler(0.0, 0.6 * (frame_index as f64 * 0.02).sin(), 0.25 * (frame_index as f64 * 0.031).sin()));
		system.update(&mut pose, 1.0 / 144.0);
		let head = pose.get_model_position(0);
		let head_rotation = pose.get_model_rotation(0);
		let place = |x: f64, y: f64, z: f64| head.add(rotate_by(head_rotation, x, y, z));
		let sphere = place(0.12, 0.02, 0.01);
		let start = place(-0.2, -0.2, 0.03);
		let end = place(0.4, -0.16, 0.03);
		for joint_index in 2..=5 {
			let tail = pose.get_model_position(joint_index);
			let sphere_gap = measure_distance(tail, sphere) - 0.08 - hit_radius;
			let direction = end.subtract(start);
			let along = (tail.subtract(start).dot(direction) / direction.dot(direction)).clamp(0.0, 1.0);
			let capsule_gap = measure_distance(tail, start.add(direction.multiply_scalar(along))) - 0.06 - hit_radius;
			smallest_gap = smallest_gap.min(sphere_gap).min(capsule_gap);
			if sphere_gap < 1e-6 || capsule_gap < 1e-6 {
				touch_count += 1;
			}
		}
	}
	assert!(touch_count > 100, "실제로 닿았다 {}", touch_count);
	assert!(smallest_gap > -1e-6, "뚫지 않는다: {}", smallest_gap);
}

//==============================================================================
/// 스프링 본은 30, 60, 144 프레임에서 비슷하다.
//==============================================================================
#[test]
fn spring_bone_is_frame_rate_independent() {
	let skeleton = create_hair_skeleton();
	let simulate = |frame_rate: usize| {
		let mut system = create_hair_system(&skeleton, create_spring_settings(0.3, 0.8, 0.25, 0.0));
		let mut pose = Pose3D::new(skeleton.clone());
		let mut tip_list = Vec::new();
		for frame_index in 1..=frame_rate * 4 {
			let time = frame_index as f64 / frame_rate as f64;
			pose.set_to_bind();
			pose.set_joint_rotation(0, Quaternion::create_from_euler(0.0, 0.0, 0.6 * (time * 5.0).sin()));
			system.set_model_transform(Vector3::create((time * 2.0).sin(), 0.0, 0.0), Quaternion::create_from_euler(0.0, time, 0.0), 1.0);
			system.update(&mut pose, 1.0 / frame_rate as f64);
			if frame_index % (frame_rate / 6) == 0 {
				tip_list.push(pose.get_model_position(5));
			}
		}
		tip_list
	};
	let tip_list_30 = simulate(30);
	let tip_list_60 = simulate(60);
	let tip_list_144 = simulate(144);
	let find_largest = |other_list: &[Vector3]| other_list.iter().zip(tip_list_60.iter()).map(|(other, tip)| measure_distance(*other, *tip)).fold(0.0, f64::max);
	let travel = tip_list_60.iter().map(|tip| measure_distance(*tip, tip_list_60[0])).fold(0.0, f64::max);
	assert!(travel > 0.2, "많이 흔들린다: {}", travel);
	assert!(find_largest(&tip_list_144) < 0.02, "144 와 60 의 차이 (사슬 0.4): {}", find_largest(&tip_list_144));
	assert!(find_largest(&tip_list_30) < 0.05, "30 과 60 의 차이 (사슬 0.4): {}", find_largest(&tip_list_30));
}

//==============================================================================
/// 물체의 움직임, 가운데 관절, 다시 시작, 끝 길이.
//==============================================================================
#[test]
fn spring_bone_model_motion_center_reset_and_end_length() {
	let skeleton = create_hair_skeleton();
	let create_system = |center_joint_index: Option<usize>| {
		let mut system = create_hair_system(&skeleton, create_spring_settings(0.2, 0.0, 0.2, 0.0));
		system.get_chain_mut(0).expect("chain").set_center_joint(center_joint_index);
		system.set_model_transform(Vector3::create(100.0, 0.0, -50.0), Quaternion::identity(), 2.0);
		system
	};
	let mut pose = Pose3D::new(skeleton.clone());
	let run = |system: &mut SpringBoneSystem3D, pose: &mut Pose3D| {
		for frame_index in 0..30 {
			pose.set_to_bind();
			system.set_model_transform(Vector3::create(100.0, 0.0, -50.0 + 0.1 * (frame_index + 1) as f64), Quaternion::identity(), 2.0);
			system.update(pose, 1.0 / 60.0);
		}
		pose.get_model_position(5).z
	};
	let mut move_system = create_system(None);
	assert!(run(&mut move_system, &mut pose) < -0.2, "앞으로 달리면 뒤로 쏠린다");
	assert_near(run(&mut create_system(Some(0)), &mut pose), 0.0, 1e-9, "가운데 관절을 두면 물체의 움직임은 들지 않는다");
	move_system.reset();
	pose.set_to_bind();
	move_system.set_model_transform(Vector3::create(-500.0, 0.0, 0.0), Quaternion::identity(), 2.0);
	move_system.update(&mut pose, 0.0);
	assert_near(pose.get_model_position(5).z, 0.0, 1e-12, "다시 시작하면 받은 자세에서");

	// 끝 길이: 마지막 관절도 돈다. 길이가 없으면 마지막 관절의 회전은 그대로다.
	let mut system = create_hair_system(&skeleton, create_spring_settings(0.05, 1.0, 0.5, 0.0));
	let run_bind = |system: &mut SpringBoneSystem3D, pose: &mut Pose3D| {
		for _frame_index in 0..120 {
			pose.set_to_bind();
			system.update(pose, 1.0 / 60.0);
		}
	};
	run_bind(&mut system, &mut pose);
	assert_eq!(pose.get_joint_rotation(5).w, 1.0);
	assert_eq!(system.get_chains()[0].get_joint_settings(0).expect("settings").stiffness, 0.05);
	assert!(system.get_chains()[0].get_joint_settings(5).is_none());
	system.get_chain_mut(0).expect("chain").set_end_length(0.07);
	run_bind(&mut system, &mut pose);
	assert!(rotate_by(pose.get_model_rotation(5), 1.0, 0.0, 0.0).y < -0.9, "마지막 관절도 아래를 본다");
}

//==============================================================================
/// 다른 사슬 끝에 매달린 사슬은 조상 쪽이 돈 뒤에 돈다.
//==============================================================================
#[test]
fn nested_spring_chains_run_from_ancestors() {
	let skeleton = create_skeleton(vec![
		create_joint("head", None, 0.0, 1.5, 0.0),
		create_joint("hair0", Some(0), 0.0, 0.12, 0.0),
		create_joint("hair1", Some(1), 0.2, 0.0, 0.0),
		create_joint("ribbon0", Some(2), 0.0, 0.05, 0.0),
		create_joint("ribbon1", Some(3), 0.0, 0.1, 0.02),
	]);
	let mut system = SpringBoneSystem3D::new(&skeleton);
	// 매달린 쪽을 먼저 더한다.
	for joint_index_list in [[3, 4], [1, 2]] {
		let mut chain = SpringBoneChain3D::new(&skeleton, &joint_index_list);
		chain.set_settings(create_spring_settings(0.0, 1.0, 0.5, 0.0));
		system.add_chain(chain);
	}
	let mut pose = Pose3D::new(skeleton);
	for _frame_index in 0..600 {
		pose.set_to_bind();
		system.update(&mut pose, 1.0 / 60.0);
	}
	let hair_direction = pose.get_model_position(2).subtract(pose.get_model_position(1)).normalize();
	let ribbon_direction = pose.get_model_position(4).subtract(pose.get_model_position(3)).normalize();
	assert_list_near(&[hair_direction.y, ribbon_direction.y], &[-1.0, -1.0], 1e-6, "둘 다 똑바로 아래");
}

//==============================================================================
/// VRM 의 스프링 본 읽기.
//==============================================================================
#[test]
fn spring_bone_reads_vrm_extension() {
	let skeleton = create_hair_skeleton();
	let json = serde_json::json!({
		"extensions": { "VRMC_springBone": {
			"specVersion": "1.0",
			"colliders": [{ "node": 0, "shape": { "sphere": { "offset": [0, 0.02, 0], "radius": 0.11 } } }, { "node": 0, "shape": { "capsule": { "offset": [0, 0, 0], "radius": 0.05, "tail": [0, -0.3, 0] } } }],
			"colliderGroups": [{ "name": "head", "colliders": [0] }, { "name": "neck", "colliders": [1, 0] }],
			"springs": [{ "joints": [{ "node": 1, "stiffness": 0.1, "gravityPower": 1, "dragForce": 0.4, "hitRadius": 0.01 }, { "node": 3, "gravityDir": [0, 0, 1] }, { "node": 5 }], "colliderGroups": [0, 1], "center": 0 }]
		} }
	});
	assert!(SpringBoneSystem3D::create_from_vrm_json(&skeleton, &serde_json::json!({})).is_none());
	let mut system = SpringBoneSystem3D::create_from_vrm_json(&skeleton, &json).expect("system");
	assert_eq!(system.get_colliders().len(), 2);
	assert!(!system.get_colliders()[0].is_capsule() && system.get_colliders()[1].is_capsule());
	let chain = &system.get_chains()[0];
	assert_eq!(chain.get_joint_indices(), &[1, 3, 5]);
	let (first_settings, second_settings) = (chain.get_joint_settings(0).expect("first"), chain.get_joint_settings(1).expect("second"));
	assert_eq!([first_settings.stiffness, first_settings.hit_radius, second_settings.stiffness, second_settings.drag_force, second_settings.gravity_direction.z], [0.1, 0.01, 1.0, 0.5, 1.0]);
	let mut pose = Pose3D::new(skeleton);
	for _frame_index in 0..300 {
		pose.set_to_bind();
		system.update(&mut pose, 1.0 / 60.0);
	}
	assert_near(measure_distance(pose.get_model_position(1), pose.get_model_position(3)), 0.2, 1e-9, "건너뛴 뼈도 길이가 그대로");
	assert_eq!(pose.get_joint_rotation(2).w, 1.0);
	assert!(pose.get_model_position(3).y < 1.6);
	assert!(measure_distance(pose.get_model_position(3), Vector3::create(0.0, 1.52, 0.0)) >= 0.12 - 1e-6);
}

//==============================================================================
/// 두 엔진이 같은 난수를 내는 나머지 셈. (-1 ~ 1)
//==============================================================================
struct ComparisonRandom {
	/// 지금 씨앗.
	seed: f64,
}

impl ComparisonRandom {
	//==============================================================================
	/// 난수 하나.
	//==============================================================================
	fn create_random(&mut self) -> f64 {
		self.seed = (self.seed * 16807.0) % 2147483647.0;
		self.seed / 2147483647.0 * 2.0 - 1.0
	}

	//==============================================================================
	/// 처음에서 조금 벗어난 돌림 하나.
	//==============================================================================
	fn create_random_rotation(&mut self, amount: f64) -> Quaternion {
		let x = self.create_random() * amount;
		let y = self.create_random() * amount;
		let z = self.create_random() * amount;
		Quaternion::create(x, y, z, 1.0).normalize()
	}

	//==============================================================================
	/// 난수로 채운 클립 하나.
	//==============================================================================
	fn create_random_clip(&mut self, skeleton: &Rc<Skeleton3D>, name: &str, duration: f64, key_count: usize) -> AnimationClip3D {
		let mut channel_list = Vec::new();
		for joint_index in 0..skeleton.get_joint_count() {
			let mut times = Vec::new();
			let mut rotation_values = Vec::new();
			let mut translation_values = Vec::new();
			for key_index in 0..key_count {
				times.push(duration * key_index as f64 / (key_count - 1) as f64);
				let rotation = self.create_random_rotation(0.6);
				rotation_values.extend_from_slice(&[rotation.x, rotation.y, rotation.z, rotation.w]);
				for component_index in 0..3 {
					let amount = if joint_index == 1 {
						0.8
					}
					else {
						0.02
					};
					translation_values.push(skeleton.get_bind_values()[joint_index * 10 + component_index] + self.create_random() * amount);
				}
			}
			channel_list.push(create_channel(joint_index, AnimationPath::Rotation, &times, &rotation_values));
			channel_list.push(create_channel(joint_index, AnimationPath::Translation, &times, &translation_values));
		}
		AnimationClip3D::new(skeleton.clone(), name, duration, channel_list)
	}
}

//==============================================================================
/// f64 를 16 진수 비트로.
//==============================================================================
fn to_bits(value: f64) -> String {
	format!("{:016x}", value.to_bits())
}

//==============================================================================
/// 원본 tools/animation3dcompare.mjs 의 장면을 돌려 덤프 글을 낸다.
//==============================================================================
fn run_comparison_scene() -> String {
	let mut random = ComparisonRandom { seed: 20261223.0 };
	let mut dump_text = String::new();
	let parent_index_list = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(3), Some(6), Some(7), Some(2), Some(9), Some(10), Some(11), Some(12)];
	let mut joint_list = Vec::new();
	for (joint_index, parent_index) in parent_index_list.into_iter().enumerate() {
		let x = random.create_random() * 0.1;
		let y = 0.2 + random.create_random() * 0.1;
		let z = random.create_random() * 0.1;
		let rotation = random.create_random_rotation(0.3);
		let mut joint = create_rotated_joint("joint", parent_index, [x, y, z], rotation);
		if joint_index == 0 {
			joint.scale = Vector3::create(1.5, 1.5, 1.5);
		}
		joint_list.push(joint);
	}
	let skeleton = create_skeleton(joint_list);
	let mut walk_clip = random.create_random_clip(&skeleton, "walk", 1.1, 9);
	walk_clip.add_event("left", 0.2);
	walk_clip.add_event("right", 0.75);
	let mut run_clip = random.create_random_clip(&skeleton, "run", 0.7, 6);
	run_clip.set_cycle_offset(0.25);
	run_clip.add_event("dash", 0.35);
	let run_clip = Rc::new(run_clip);
	let side_clip = Rc::new(random.create_random_clip(&skeleton, "side", 0.9, 7));
	let mut action_clip = random.create_random_clip(&skeleton, "action", 0.6, 5);
	action_clip.set_loop(false);
	action_clip.add_event("hit", 0.3);

	let mut move_tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
	move_tree.set_parameter_names("moveX", "moveZ");
	move_tree.add_child(walk_clip, 0.0, 0.5);
	move_tree.add_child(run_clip.clone(), 0.0, 2.0);
	move_tree.add_child(side_clip.clone(), 1.0, 0.3);
	let left_index = move_tree.add_child(side_clip.clone(), -1.0, 0.3);
	move_tree.set_child_speed(left_index, 1.25);

	let mut animator = Animator3D::new(skeleton.clone());
	let move_index = add_base_state(&mut animator, "move", move_tree);
	let action_index = add_base_state(&mut animator, "action", action_clip);
	let mut to_action = AnimationTransition3D::new(Some(move_index), Some(action_index));
	to_action.set_duration(0.3);
	to_action.set_interruptible(true);
	to_action.add_condition("action", AnimationConditionMode::If, 0.0);
	let mut to_move = AnimationTransition3D::new(Some(action_index), Some(move_index));
	to_move.set_exit_time(Some(0.35));
	to_move.set_duration(0.2);
	to_move.set_offset(0.1);
	for transition in [to_action, to_move] {
		animator.get_layer_mut(0).expect("base").add_transition(transition);
	}
	let mut mask = PoseMask3D::new(skeleton.clone(), 0.0);
	mask.set_branch_weight(3, 0.8);
	let mut upper_layer = AnimatorLayer3D::new("upper");
	upper_layer.set_mask(Some(Rc::new(mask)));
	upper_layer.set_weight(0.7);
	upper_layer.add_state(AnimationState3D::new("none", None));
	upper_layer.add_state(AnimationState3D::new("side", Some(side_clip.into())));
	animator.add_layer(upper_layer);
	let mut additive_layer = AnimatorLayer3D::new("additive");
	additive_layer.set_blend_mode(AnimatorLayerBlendMode::Additive);
	additive_layer.set_weight(0.4);
	additive_layer.add_state(AnimationState3D::new("run", Some(run_clip.into())));
	animator.add_layer(additive_layer);
	animator.set_root_motion_joint(Some(1));

	let mut arm_ik = TwoBoneIk3D::new(&skeleton, 6, 7, 8);
	arm_ik.set_pole_direction(Some(Vector3::create(0.2, -0.3, -1.0)));
	arm_ik.set_weight(0.75);
	let mut look_at = LookAtIk3D::new(skeleton.clone(), &[3, 4, 5], Some(&[1.0, 1.0, 2.0]));
	look_at.set_maximum_angle(1.2);
	let mut tail_ik = ChainIk3D::new(&skeleton, 9, 13);
	tail_ik.set_joint_limit(10, 0.5);
	tail_ik.set_joint_limit(11, 0.4);
	let mut spring_bone_system = SpringBoneSystem3D::new(&skeleton);
	spring_bone_system.add_collider(SpringBoneCollider3D::create_sphere(2, Vector3::create(0.05, 0.1, 0.0), 0.2));
	spring_bone_system.add_collider(SpringBoneCollider3D::create_capsule(1, Vector3::create(0.0, -0.2, 0.1), Vector3::create(0.1, 0.6, 0.2), 0.1));
	let mut tail_chain = SpringBoneChain3D::new(&skeleton, &[9, 10, 11, 12, 13]);
	tail_chain.set_settings(create_spring_settings(0.6, 0.9, 0.3, 0.03));
	tail_chain.set_end_length(0.1);
	spring_bone_system.add_chain(tail_chain);

	let mut position_x = 0.0;
	let mut position_z = 0.0;
	let mut heading = Quaternion::identity();
	for frame_index in 0..240usize {
		let delta_time = 0.006 + 0.005 * (frame_index % 5) as f64;
		let move_x = random.create_random() * 0.1 + (frame_index % 80) as f64 / 40.0 - 1.0;
		animator.set_float("moveX", move_x);
		animator.set_float("moveZ", (frame_index % 100) as f64 / 45.0);
		if frame_index % 70 == 30 {
			animator.set_trigger("action");
		}
		if frame_index % 60 == 20 {
			animator.cross_fade(1, 1, 0.25, 0.0);
		}
		if frame_index % 60 == 50 {
			animator.cross_fade(1, 0, 0.3, 0.2);
		}
		if frame_index == 104 {
			animator.cross_fade(0, move_index, 0.4, 0.0);
		}
		animator.update(delta_time);
		for event in animator.take_events() {
			dump_text.push_str(&format!("event {} {} {} {} {}\n", frame_index, event.get_name(), event.get_clip_name(), event.get_layer_index(), to_bits(event.get_weight())));
		}
		let translation = animator.get_root_motion_translation();
		let rotation = animator.get_root_motion_rotation();
		position_x += translation.x;
		position_z += translation.z;
		heading = heading.multiply(rotation);

		let mut create_vector = |x: [f64; 2], y: [f64; 2], z: [f64; 2]| {
			let vector_x = x[0] + random.create_random() * x[1];
			let vector_y = y[0] + random.create_random() * y[1];
			let vector_z = z[0] + random.create_random() * z[1];
			Vector3::create(vector_x, vector_y, vector_z)
		};
		let pose = animator.get_pose_mut();
		arm_ik.set_target_position(create_vector([0.3, 0.3], [1.0, 0.3], [0.3, 0.3]));
		arm_ik.solve(pose);
		look_at.set_target_position(create_vector([0.0, 3.0], [1.5, 1.0], [2.0, 1.0]));
		look_at.solve(pose);
		if frame_index % 3 == 0 {
			tail_ik.set_target_position(create_vector([0.0, 1.0], [0.0, 1.0], [0.0, 1.0]));
			tail_ik.solve(pose);
		}
		spring_bone_system.set_model_transform(Vector3::create(position_x, 0.0, position_z), heading, 1.2);
		spring_bone_system.update(pose, delta_time);
		if frame_index % 12 == 11 {
			let write_index = |index: Option<usize>| index.map(|index| index.to_string()).unwrap_or_else(|| String::from("null"));
			let layer = base_layer(&animator);
			dump_text.push_str(&format!("state {} {} {} {} {}\n", frame_index, write_index(layer.get_current_state_index()), write_index(layer.get_next_state_index()), to_bits(layer.get_current_normalized_time()), to_bits(layer.get_transition_weight())));
			dump_text.push_str(&format!("root {} {} {} {} {}\n", frame_index, to_bits(position_x), to_bits(position_z), to_bits(heading.y), to_bits(heading.w)));
			for joint_index in 0..skeleton.get_joint_count() {
				let value_list: Vec<String> = animator.get_pose().get_values()[joint_index * 10..joint_index * 10 + 10].iter().map(|value| to_bits(*value)).collect();
				dump_text.push_str(&format!("joint {} {} {}\n", frame_index, joint_index, value_list.join(" ")));
			}
		}
	}
	dump_interpolations(&mut dump_text);
	dump_text
}

//==============================================================================
/// 세 보간의 값을 줄로 적기. (모델의 재생, 정규화 시간으로 푼 클립, 첫 키와의 차이를 담은 더하기 클립)
//==============================================================================
fn dump_interpolations(dump_text: &mut String) {
	let (mut skinned_model, skeleton) = load_interpolation_model();
	let mut pose = Pose3D::new(skeleton.clone());
	let write_values = |values: &[f64]| values.iter().map(|value| to_bits(*value)).collect::<Vec<String>>().join(" ");
	for animation_name in ["Linear", "Step", "Cubic"] {
		let mut clip = AnimationClip3D::create_from_model(skeleton.clone(), &skinned_model, animation_name).expect("clip");
		clip.set_loop(false);
		let additive_clip = clip.get_additive_clip();
		skinned_model.play_animation(animation_name, 0.0);
		for step_index in 0..=32 {
			skinned_model.update(if step_index == 0 { 0.0 } else { 0.0625 });
			let node = &skinned_model.get_node_list()[1];
			let rotation = node.current_rotation;
			let mut node_values = node.current_translation.to_vec();
			node_values.extend_from_slice(&[rotation.x, rotation.y, rotation.z, rotation.w]);
			node_values.extend_from_slice(&node.current_scale);
			if animation_name != "Linear" {
				// 모델의 LINEAR 회전은 Quaternion::slerp 라 끝자리를 견주지 않는다. (그 함수는 운영체제의 삼각 함수를 쓴다)
				dump_text.push_str(&format!("model {} {} {}\n", animation_name, step_index, write_values(&node_values)));
			}
			clip.sample(step_index as f64 / 32.0, &mut pose);
			dump_text.push_str(&format!("clip {} {} {} {}\n", animation_name, step_index, write_values(&pose.get_values()[10..20]), write_values(pose.get_morph_weights())));
			additive_clip.sample(step_index as f64 / 32.0, &mut pose);
			dump_text.push_str(&format!("additive {} {} {} {}\n", animation_name, step_index, write_values(&pose.get_values()[10..20]), write_values(pose.get_morph_weights())));
		}
	}
}

//==============================================================================
/// 세 보간을 담은 GLB 의 모델과 뼈대. (GL 없이, 뼈대에는 Face 의 모프 자리 둘)
//==============================================================================
fn load_interpolation_model() -> (SkinnedModel, Rc<Skeleton3D>) {
	let (json, binary_buffer) = SkinnedModel::read_glb_chunks(&crate::graphics3d::cubicspline::testscene::create_interpolation_glb()).expect("glb");
	let mut skinned_model = SkinnedModel::create_without_shader_program();
	skinned_model.interpret_content(&json, &binary_buffer).expect("content");
	let joint_list = skinned_model.get_node_list().iter().enumerate().map(|(node_index, node)| SkeletonJoint3D {
		name: node.name.clone(),
		parent_index: if node_index == 0 { None } else { Some(0) },
		translation: Vector3::create(node.base_translation[0], node.base_translation[1], node.base_translation[2]),
		rotation: node.base_rotation,
		scale: Vector3::create(node.base_scale[0], node.base_scale[1], node.base_scale[2]),
	}).collect();
	let skeleton = Rc::new(Skeleton3D::new(joint_list, vec![SkeletonMorph3D { joint_index: 2, weights: vec![0.25, 0.5] }]));
	(skinned_model, skeleton)
}

//==============================================================================
/// 클립의 세 보간과, 더하기 클립을 기준 자세에 다시 얹으면 원래 자세. (원본 tests/graphics3d/animationinterpolation.test.mjs)
//==============================================================================
#[test]
fn clip_interpolation_modes() {
	use crate::graphics3d::cubicspline::testscene::{assert_values_near, calculate_expected, create_interpolation_curves, SAMPLE_TIME_LIST};
	let (skinned_model, skeleton) = load_interpolation_model();
	let mut pose = Pose3D::new(skeleton.clone());
	let mut expected_pose = Pose3D::new(skeleton.clone());
	let mut additive_pose = Pose3D::new(skeleton.clone());
	for (animation_name, interpolation) in [("Linear", "LINEAR"), ("Step", "STEP"), ("Cubic", "CUBICSPLINE")] {
		let clip = AnimationClip3D::create_from_model(skeleton.clone(), &skinned_model, animation_name).expect("clip");
		if interpolation != "LINEAR" {
			for time in SAMPLE_TIME_LIST {
				clip.sample(time / 2.0, &mut pose);
				for curve in create_interpolation_curves() {
					let actual_list = match curve.path {
						"translation" => {
							pose.get_values()[10..13].to_vec()
						}
						"rotation" => {
							pose.get_values()[13..17].to_vec()
						}
						"scale" => {
							pose.get_values()[17..20].to_vec()
						}
						_ => {
							pose.get_morph_weights().to_vec()
						}
					};
					assert_values_near(&actual_list, &calculate_expected(&curve, interpolation, time), 1e-6, &format!("클립 {} {} {}", interpolation, curve.path, time));
				}
			}
		}
		let additive_clip = clip.create_additive(&clip, 0.5);
		for time in SAMPLE_TIME_LIST {
			clip.sample(time / 2.0, &mut expected_pose);
			additive_clip.sample(time / 2.0, &mut additive_pose);
			clip.sample(0.25, &mut pose);
			pose.add_additive(&additive_pose, 1.0, None);
			assert_values_near(pose.get_morph_weights(), expected_pose.get_morph_weights(), 1e-6, "더하기 가중치");
			assert_values_near(&pose.get_values()[10..13], &expected_pose.get_values()[10..13], 1e-6, "더하기 이동");
			assert_values_near(&pose.get_values()[17..20], &expected_pose.get_values()[17..20], 1e-6, "더하기 크기");
			let dot: f64 = (13..17).map(|index| pose.get_values()[index] * expected_pose.get_values()[index]).sum();
			assert_values_near(&[dot.abs()], &[1.0], 1e-6, "더하기 돌림");
		}
	}
}

//==============================================================================
/// 덤프의 한 줄이 원본과 같은지. (수마다 차이의 가장 큰 값을 돌려주고, 낱말이 다르면 멈춘다)
/// - 회전 섞기를 거치지 않는 줄은 비트까지 본다. (사건, 상태, 모델의 재생, STEP 과 CUBICSPLINE 클립)
//==============================================================================
#[track_caller]
fn measure_line_difference(expected_line: &str, actual_line: &str, line_number: usize) -> f64 {
	if expected_line == actual_line {
		return 0.0;
	}
	let is_blended = ["joint ", "root ", "clip Linear ", "additive Linear "].iter().any(|prefix| expected_line.starts_with(prefix));
	assert!(is_blended, "{} 줄이 원본과 다르다\n원본: {}\n지금: {}", line_number, expected_line, actual_line);
	let expected_word_list: Vec<&str> = expected_line.split(' ').collect();
	let actual_word_list: Vec<&str> = actual_line.split(' ').collect();
	assert_eq!(expected_word_list.len(), actual_word_list.len(), "{} 줄의 낱말 수", line_number);
	let read_value = |word: &str| if word.len() == 16 { u64::from_str_radix(word, 16).ok().map(f64::from_bits) } else { None };
	let mut largest_difference = 0.0f64;
	for (expected_word, actual_word) in expected_word_list.into_iter().zip(actual_word_list) {
		if expected_word == actual_word {
			continue;
		}
		let (Some(expected_value), Some(actual_value)) = (read_value(expected_word), read_value(actual_word)) else {
			panic!("{} 줄의 낱말이 원본과 다르다: {} (기대 {})", line_number, actual_word, expected_word);
		};
		let difference = (actual_value - expected_value).abs();
		assert!(difference <= COMPARISON_TOLERANCE, "{} 줄이 원본과 다르다: {} (기대 {})", line_number, actual_value, expected_value);
		largest_difference = largest_difference.max(difference);
	}
	largest_difference
}

//==============================================================================
/// 원본 vanilla.js 와 같은 장면에 같은 결과. (회전 섞기가 든 줄은 COMPARISON_TOLERANCE 안, 나머지는 비트까지)
//==============================================================================
#[test]
fn comparison_matches_vanilla_js() {
	let expected_text = include_str!("comparison.txt");
	let actual_text = run_comparison_scene();
	let expected_line_list: Vec<&str> = expected_text.lines().collect();
	let actual_line_list: Vec<&str> = actual_text.lines().collect();
	assert_eq!(expected_line_list.len(), actual_line_list.len(), "덤프의 줄 수");
	let mut largest_difference = 0.0f64;
	for (index, (expected_line, actual_line)) in expected_line_list.into_iter().zip(actual_line_list).enumerate() {
		largest_difference = largest_difference.max(measure_line_difference(expected_line, actual_line, index + 1));
	}
	println!("원본과 가장 큰 차이 {:e}", largest_difference);
}
