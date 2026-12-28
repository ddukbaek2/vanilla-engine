//==============================================================================
//! FBX 노드의 회전 자리를 이동, 회전, 크기로 풀기. (안쪽용, FbxLoader 와 SkinnedModel 이 부른다, GL 없음, 원본 src/graphics3d/fbxpivot.js 와 같은 차례)
//! - 노드의 행렬 = T * Roff * Rp * Rpre * R * Rpost^-1 * Rp^-1 * Soff * Sp * S * Sp^-1. (R 은 RotationOrder 의 차례, Rpre 와 Rpost 는 늘 X, Y, Z 차례)
//! - 묶으면 바깥 [이동 T + Roff + Rp, 회전 Rpre * R * Rpost^-1] 곱하기 안쪽 [이동 Soff + Sp - Rp - S x Sp, 크기 S] 다. 어느 크기에서도 이 둘로 다 담긴다.
//! - 한 노드로 담기: 멈춘 자세는 이동 = 바깥 이동 + 회전 * 안쪽 이동 하나로 담긴다. 클립에서 회전이 바뀌지 않으면 클립도 그렇다.
//! - 두 노드로 담기: 클립이 회전을 바꾸고 안쪽 이동이 있으면 이동이 호를 그려 한 노드의 키로는 담기지 않는다. 그때만 바깥을 맡는 보조 노드(FBX_PIVOT_NODE_NAME)를 부모와 노드 사이에 끼운다.
//!   자식, 메시, 뼈대는 모두 본래 노드에 그대로 붙는다. 보조 노드는 목록 끝에 더해 앞의 노드 번호는 그대로다.
//! - 모두 기본값인 노드는 건드리지 않는다.
//==============================================================================
use crate::base::quaternion::Quaternion;
use crate::graphics3d::fbxloader::{FbxAnimation, FbxAnimationChannel, FbxNode, FbxNodeRecord, FbxSceneData};
use crate::graphics3d::fbxproperty::{read_number_property, read_vector_property};
use crate::graphics3d::skinnedmodel::AnimationPath;
use std::collections::{BTreeMap, HashMap};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 보조 노드의 이름. (노드 이름을 담지 않는다, 이름 부분으로 찾는 set_joint_rotation_offset 이 두 노드를 함께 돌리지 않게)
pub(super) const FBX_PIVOT_NODE_NAME: &str = "$FbxPivot";

/// RotationOrder 번호마다 먼저 도는 축부터. (6 의 SphericXYZ 는 X, Y, Z 로 읽는다)
const ROTATION_ORDER_LIST: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 2, 0], [1, 0, 2], [2, 0, 1], [2, 1, 0]];

const DEGREE_TO_RADIAN: f64 = std::f64::consts::PI / 180.0;

/// Y 가 90 도라 X 와 Z 가 한 축이 되는 자리로 볼 cos.
const GIMBAL_COSINE: f64 = 1e-8;

/// 보조 노드가 없는 모형에 붙일 때 이동의 호를 잘게 나누는 간격. (초)
const BAKE_STEP: f64 = 1.0 / 60.0;

//==============================================================================
/// 회전 자리를 노드와 클립에 풀어 넣기. (기본값이 아닌 노드만)
///
/// # 인자
/// - `scene_data`: FbxLoader 의 중간 표현. (node_list, root_node_indices, animation_list 를 고친다)
/// - `objects_node`: Objects 레코드.
//==============================================================================
pub(super) fn apply_fbx_pivots(scene_data: &mut FbxSceneData, objects_node: &FbxNodeRecord) {
	let object_by_id: HashMap<i64, &FbxNodeRecord> = objects_node.children.iter().filter_map(|record| Some((record.get_object_id()?, record))).collect();
	for node_index in 0..scene_data.node_list.len() {
		let record = object_by_id.get(&scene_data.node_list[node_index].id).copied();
		let rotation_order = read_number_property(record, "RotationOrder", 0.0);
		let axis_order = ROTATION_ORDER_LIST.iter().enumerate().find(|(index, _)| *index as f64 == rotation_order).map_or(ROTATION_ORDER_LIST[0], |(_, axis_order)| *axis_order);
		apply_rotation_order(scene_data, node_index, axis_order, read_vector_property(record, "PostRotation", [0.0; 3]));
		let read_offset = |name: &str| read_vector_property(record, name, [0.0; 3]);
		let rotation_pivot = read_offset("RotationPivot");
		let scaling_pivot = read_offset("ScalingPivot");
		let outer_offset = add_vectors(read_offset("RotationOffset"), rotation_pivot);
		let scaling_offset = add_vectors(read_offset("ScalingOffset"), scaling_pivot);
		let inner_offset = [0, 1, 2].map(|axis| scaling_offset[axis] - rotation_pivot[axis]);
		if [outer_offset, inner_offset, scaling_pivot].iter().flatten().any(|value| *value != 0.0) {
			apply_pivot_offsets(scene_data, node_index, outer_offset, &|scale: [f64; 3]| [0, 1, 2].map(|axis| inner_offset[axis] - scale[axis] * scaling_pivot[axis]));
		}
	}
}

//==============================================================================
/// 회전 차례와 뒤 회전을 X, Y, Z 차례의 오일러 각으로. (노드의 회전과 클립의 회전 키)
//==============================================================================
fn apply_rotation_order(scene_data: &mut FbxSceneData, node_index: usize, axis_order: [usize; 3], post_rotation: [f64; 3]) {
	if axis_order == ROTATION_ORDER_LIST[0] && post_rotation == [0.0; 3] {
		return;
	}
	let inverse_post = conjugate(create_euler_quaternion(post_rotation, ROTATION_ORDER_LIST[0]));
	let convert = |degrees: [f64; 3]| read_euler_degrees(create_euler_quaternion(degrees, axis_order).multiply(inverse_post));
	let node = &mut scene_data.node_list[node_index];
	node.rotation_euler_degrees = convert(node.rotation_euler_degrees);
	for channel in list_node_channels(&mut scene_data.animation_list, node_index, AnimationPath::Rotation) {
		channel.values = map_vectors(&channel.values, convert);
	}
}

//==============================================================================
/// 바깥 이동과 안쪽 이동을 한 노드나 보조 노드로 담기.
//==============================================================================
fn apply_pivot_offsets(scene_data: &mut FbxSceneData, node_index: usize, outer_offset: [f64; 3], read_inner_translation: &dyn Fn([f64; 3]) -> [f64; 3]) {
	let node = scene_data.node_list[node_index].clone();
	let base_translation = add_vectors(node.translation, outer_offset);
	let inner_translation = read_inner_translation(node.scale);
	let is_inner_moving = list_node_channels(&mut scene_data.animation_list, node_index, AnimationPath::Scale).any(|channel| map_vectors(&channel.values, read_inner_translation).iter().any(|value| *value != 0.0));
	for channel in list_node_channels(&mut scene_data.animation_list, node_index, AnimationPath::Translation) {
		channel.values = map_vectors(&channel.values, |translation| add_vectors(translation, outer_offset));
	}
	if !is_inner_moving && inner_translation == [0.0; 3] {
		scene_data.node_list[node_index].translation = base_translation;
		return;
	}
	if list_node_channels(&mut scene_data.animation_list, node_index, AnimationPath::Rotation).any(|channel| channel.values.iter().enumerate().any(|(index, value)| *value != channel.values[index % 3])) {
		insert_pivot_node(scene_data, node_index, base_translation, inner_translation, read_inner_translation);
		return;
	}
	let read_rotation = |degrees: [f64; 3]| create_euler_quaternion(node.pre_rotation_degrees, ROTATION_ORDER_LIST[0]).multiply(create_euler_quaternion(degrees, ROTATION_ORDER_LIST[0]));
	for animation in &mut scene_data.animation_list {
		let translation_channel = find_last_channel(&animation.channels, node_index, AnimationPath::Translation);
		let rotation_channel = find_last_channel(&animation.channels, node_index, AnimationPath::Rotation);
		let scale_channel = find_last_channel(&animation.channels, node_index, AnimationPath::Scale);
		let times = merge_times(&[translation_channel, rotation_channel, scale_channel]);
		if times.is_empty() {
			continue;
		}
		let rotation = read_rotation(rotation_channel.map_or(node.rotation_euler_degrees, |channel| read_vector(&channel.values, 0)));
		let values = times.iter().flat_map(|time| add_vectors(sample_vector(translation_channel, *time, base_translation), rotate_vector(rotation, read_inner_translation(sample_vector(scale_channel, *time, node.scale))))).collect();
		animation.channels.retain(|channel| channel.node_index != node_index || channel.path != AnimationPath::Translation);
		animation.channels.push(FbxAnimationChannel { node_index, path: AnimationPath::Translation, times, values });
	}
	scene_data.node_list[node_index].translation = add_vectors(base_translation, rotate_vector(read_rotation(node.rotation_euler_degrees), inner_translation));
}

//==============================================================================
/// 바깥의 이동과 회전을 맡는 보조 노드 끼우기.
//==============================================================================
fn insert_pivot_node(scene_data: &mut FbxSceneData, node_index: usize, base_translation: [f64; 3], inner_translation: [f64; 3], read_inner_translation: &dyn Fn([f64; 3]) -> [f64; 3]) {
	let pivot_index = scene_data.node_list.len();
	let mut pivot_id = -1;
	while scene_data.node_id_to_index.contains_key(&pivot_id) {
		pivot_id -= 1;
	}
	let node = &mut scene_data.node_list[node_index];
	let parent_id = node.parent_id;
	let pivot_node = FbxNode {
		id: pivot_id,
		name: String::from(FBX_PIVOT_NODE_NAME),
		is_bone: false,
		translation: base_translation,
		rotation_euler_degrees: node.rotation_euler_degrees,
		pre_rotation_degrees: node.pre_rotation_degrees,
		scale: [1.0; 3],
		geometry_id: None,
		skin_id: None,
		material_ids: Vec::new(),
		child_indices: vec![node_index],
		parent_id,
	};
	node.parent_id = Some(pivot_id);
	node.translation = inner_translation;
	node.rotation_euler_degrees = [0.0; 3];
	node.pre_rotation_degrees = [0.0; 3];
	scene_data.node_list.push(pivot_node);
	scene_data.node_id_to_index.insert(pivot_id, pivot_index);
	let parent_index = parent_id.and_then(|parent_id| scene_data.node_id_to_index.get(&parent_id).copied());
	let sibling_indices = match parent_index {
		Some(parent_index) => {
			&mut scene_data.node_list[parent_index].child_indices
		}
		None => {
			&mut scene_data.root_node_indices
		}
	};
	for sibling_index in sibling_indices.iter_mut().filter(|sibling_index| **sibling_index == node_index) {
		*sibling_index = pivot_index;
	}
	for animation in &mut scene_data.animation_list {
		let mut inner_channel_list = Vec::new();
		for channel in animation.channels.iter_mut().filter(|channel| channel.node_index == node_index) {
			if channel.path != AnimationPath::Scale {
				channel.node_index = pivot_index;
				continue;
			}
			inner_channel_list.push(FbxAnimationChannel { node_index, path: AnimationPath::Translation, times: channel.times.clone(), values: map_vectors(&channel.values, read_inner_translation) });
		}
		animation.channels.append(&mut inner_channel_list);
	}
}

//==============================================================================
/// 노드 이름 → 번호. (보조 노드는 그 자식의 이름으로 만든 열쇠, 같은 이름이면 뒤의 것)
///
/// # 인자
/// - `node_list`: 노드마다 (이름, 자식 번호 목록).
//==============================================================================
pub(super) fn map_fbx_node_names(node_list: &[(&str, &[usize])]) -> HashMap<String, usize> {
	let mut node_index_by_name = HashMap::new();
	for (node_index, (name, child_indices)) in node_list.iter().enumerate() {
		let child = child_indices.first().filter(|_| *name == FBX_PIVOT_NODE_NAME).and_then(|child_index| node_list.get(*child_index));
		node_index_by_name.insert(child.map_or_else(|| String::from(*name), |(child_name, _)| create_pivot_key(child_name)), node_index);
	}
	node_index_by_name
}

//==============================================================================
/// 보조 노드의 열쇠.
//==============================================================================
fn create_pivot_key(name: &str) -> String {
	format!("{}/{}", FBX_PIVOT_NODE_NAME, name)
}

//==============================================================================
/// 클립의 채널마다 다른 모형의 노드 찾기. (이름으로 맞춘다, 없는 노드의 채널은 뺀다)
/// - 두 쪽 다 보조 노드가 있으면 그대로 잇는다. 이 파일에만 있으면 한 노드의 이동으로 구워 잇는다(호는 BAKE_STEP 마다 나눈다).
/// - 저 모형에만 있으면 이동과 회전은 저쪽 보조 노드가 받고, 이동이 있으면 이미 다 담긴 이동이라 안쪽 이동은 0 으로 둔다.
///
/// # 인자
/// - `scene_data`: 클립이 든 파일의 중간 표현.
/// - `animation`: 클립.
/// - `node_index_by_name`: 저 모형의 map_fbx_node_names.
///
/// # 돌려줌
/// (저 모형의 노드 번호, 채널) 목록.
//==============================================================================
pub(super) fn retarget_fbx_channels(scene_data: &FbxSceneData, animation: &FbxAnimation, node_index_by_name: &HashMap<String, usize>) -> Vec<(usize, FbxAnimationChannel)> {
	let node_list = &scene_data.node_list;
	let pivot_index_by_node: BTreeMap<usize, usize> = node_list.iter().enumerate().filter(|(_, node)| node.name == FBX_PIVOT_NODE_NAME).filter_map(|(pivot_index, node)| Some((*node.child_indices.first()?, pivot_index))).collect();
	let mut channel_list = animation.channels.clone();
	for (node_index, pivot_index) in &pivot_index_by_node {
		if !node_index_by_name.contains_key(&create_pivot_key(&node_list[*node_index].name)) {
			bake_pivot_translation(node_list, &mut channel_list, *node_index, *pivot_index);
		}
	}
	let mut target_list = Vec::new();
	for channel in channel_list {
		let Some(node) = node_list.get(channel.node_index) else {
			continue;
		};
		let pivot_child = node.child_indices.first().filter(|_| node.name == FBX_PIVOT_NODE_NAME);
		let is_pivot = pivot_child.is_some();
		let name = &pivot_child.map_or(node, |child_index| &node_list[*child_index]).name;
		let Some(target_index) = node_index_by_name.get(name).copied() else {
			continue;
		};
		let is_outer = is_pivot || (!pivot_index_by_node.contains_key(&channel.node_index) && matches!(channel.path, AnimationPath::Translation | AnimationPath::Rotation));
		let target_pivot_index = node_index_by_name.get(&create_pivot_key(name)).copied().filter(|_| is_outer);
		let inner_channel = (!is_pivot && target_pivot_index.is_some() && channel.path == AnimationPath::Translation).then(|| FbxAnimationChannel { node_index: channel.node_index, path: AnimationPath::Translation, times: vec![0.0], values: vec![0.0; 3] });
		target_list.push((target_pivot_index.unwrap_or(target_index), channel));
		target_list.extend(inner_channel.map(|inner_channel| (target_index, inner_channel)));
	}
	target_list
}

//==============================================================================
/// 보조 노드와 안쪽 노드의 이동을 보조 노드의 이동 하나로 굽기.
//==============================================================================
fn bake_pivot_translation(node_list: &[FbxNode], channel_list: &mut Vec<FbxAnimationChannel>, node_index: usize, pivot_index: usize) {
	let outer_channel = find_last_channel(channel_list, pivot_index, AnimationPath::Translation);
	let rotation_channel = find_last_channel(channel_list, pivot_index, AnimationPath::Rotation);
	let inner_channel = find_last_channel(channel_list, node_index, AnimationPath::Translation);
	let key_times = merge_times(&[outer_channel, rotation_channel, inner_channel]);
	if key_times.is_empty() {
		return;
	}
	let pivot_node = &node_list[pivot_index];
	let mut times = Vec::new();
	for (index, time) in key_times.iter().enumerate() {
		if index > 0 && rotation_channel.is_some() {
			let previous_time = key_times[index - 1];
			let step_count = (((time - previous_time) / BAKE_STEP - 1e-3).ceil() as usize).max(1);
			for step in 1..step_count {
				times.push(previous_time + (time - previous_time) * step as f64 / step_count as f64);
			}
		}
		times.push(*time);
	}
	let pre_rotation = create_euler_quaternion(pivot_node.pre_rotation_degrees, ROTATION_ORDER_LIST[0]);
	let values = times.iter().flat_map(|time| {
		let rotation = pre_rotation.multiply(sample_rotation(rotation_channel, *time, pivot_node.rotation_euler_degrees));
		add_vectors(sample_vector(outer_channel, *time, pivot_node.translation), rotate_vector(rotation, sample_vector(inner_channel, *time, node_list[node_index].translation)))
	}).collect();
	channel_list.retain(|channel| channel.path != AnimationPath::Translation || (channel.node_index != pivot_index && channel.node_index != node_index));
	channel_list.push(FbxAnimationChannel { node_index: pivot_index, path: AnimationPath::Translation, times, values });
}

//==============================================================================
/// 노드의 채널. (모든 클립에서)
//==============================================================================
fn list_node_channels(animation_list: &mut [FbxAnimation], node_index: usize, path: AnimationPath) -> impl Iterator<Item = &mut FbxAnimationChannel> {
	animation_list.iter_mut().flat_map(|animation| animation.channels.iter_mut()).filter(move |channel| channel.node_index == node_index && channel.path == path)
}

//==============================================================================
/// 노드의 채널 가운데 마지막 것.
//==============================================================================
fn find_last_channel(channel_list: &[FbxAnimationChannel], node_index: usize, path: AnimationPath) -> Option<&FbxAnimationChannel> {
	channel_list.iter().rfind(|channel| channel.node_index == node_index && channel.path == path)
}

//==============================================================================
/// 채널들의 키 시각을 합치기.
//==============================================================================
fn merge_times(channel_list: &[Option<&FbxAnimationChannel>]) -> Vec<f64> {
	let mut times: Vec<f64> = channel_list.iter().flatten().flat_map(|channel| channel.times.iter().copied()).collect();
	times.sort_by(f64::total_cmp);
	times.dedup();
	times
}

//==============================================================================
/// 배열의 벡터 하나.
//==============================================================================
fn read_vector(values: &[f64], index: usize) -> [f64; 3] {
	[values[index * 3], values[index * 3 + 1], values[index * 3 + 2]]
}

//==============================================================================
/// 세 칸씩 고친 새 배열.
//==============================================================================
fn map_vectors(values: &[f64], convert: impl Fn([f64; 3]) -> [f64; 3]) -> Vec<f64> {
	(0..values.len() / 3).flat_map(|index| convert(read_vector(values, index))).collect()
}

//==============================================================================
/// 시각이 든 키 둘과 그 사이의 몫. ((앞 키, 뒤 키, 몫))
//==============================================================================
fn find_key_span(times: &[f64], time: f64) -> (usize, usize, f64) {
	match times.iter().position(|key_time| *key_time >= time) {
		Some(0) => {
			(0, 0, 0.0)
		}
		Some(next_index) => {
			(next_index - 1, next_index, (time - times[next_index - 1]) / (times[next_index] - times[next_index - 1]))
		}
		None => {
			(times.len() - 1, times.len() - 1, 0.0)
		}
	}
}

//==============================================================================
/// 벡터 채널의 값. (채널이 없으면 처음 값)
//==============================================================================
fn sample_vector(channel: Option<&FbxAnimationChannel>, time: f64, default_vector: [f64; 3]) -> [f64; 3] {
	let Some(channel) = channel else {
		return default_vector;
	};
	let (from_index, to_index, factor) = find_key_span(&channel.times, time);
	let (from, to) = (read_vector(&channel.values, from_index), read_vector(&channel.values, to_index));
	[0, 1, 2].map(|axis| from[axis] + (to[axis] - from[axis]) * factor)
}

//==============================================================================
/// 회전 채널의 값. (SkinnedModel 이 트는 것과 같은 구면 선형, 채널이 없으면 처음 값)
//==============================================================================
fn sample_rotation(channel: Option<&FbxAnimationChannel>, time: f64, default_degrees: [f64; 3]) -> Quaternion {
	let Some(channel) = channel else {
		return create_euler_quaternion(default_degrees, ROTATION_ORDER_LIST[0]);
	};
	let (from_index, to_index, factor) = find_key_span(&channel.times, time);
	let [from, to] = [from_index, to_index].map(|index| create_euler_quaternion(read_vector(&channel.values, index), ROTATION_ORDER_LIST[0]));
	Quaternion::slerp(from, to, factor)
}

//==============================================================================
/// 오일러 각(도)의 쿼터니언. (axis_order 는 먼저 도는 축부터)
//==============================================================================
fn create_euler_quaternion(degrees: [f64; 3], axis_order: [usize; 3]) -> Quaternion {
	let [first, second, third] = axis_order.map(|axis| {
		let mut radians = [0.0; 3];
		radians[axis] = degrees[axis] * DEGREE_TO_RADIAN;
		Quaternion::create_from_euler(radians[0], radians[1], radians[2])
	});
	third.multiply(second).multiply(first)
}

//==============================================================================
/// 쿼터니언의 오일러 각(도). (X, Y, Z 차례)
//==============================================================================
fn read_euler_degrees(rotation: Quaternion) -> [f64; 3] {
	let Quaternion { x, y, z, w } = rotation;
	let [m00, m10, m20] = [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y)];
	let cosine = (m00 * m00 + m10 * m10).sqrt();
	let is_gimbal = cosine < GIMBAL_COSINE;
	[
		if is_gimbal { 0.0 } else { (2.0 * (y * z + w * x)).atan2(1.0 - 2.0 * (x * x + y * y)) },
		(-m20).atan2(cosine),
		if is_gimbal { (-2.0 * (x * y - w * z)).atan2(1.0 - 2.0 * (x * x + z * z)) } else { m10.atan2(m00) },
	].map(|radian| radian / DEGREE_TO_RADIAN)
}

//==============================================================================
/// 벡터 더하기.
//==============================================================================
fn add_vectors(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
	[0, 1, 2].map(|axis| left[axis] + right[axis])
}

//==============================================================================
/// 거꾸로 도는 쿼터니언. (길이 1)
//==============================================================================
fn conjugate(rotation: Quaternion) -> Quaternion {
	Quaternion { x: -rotation.x, y: -rotation.y, z: -rotation.z, w: rotation.w }
}

//==============================================================================
/// 쿼터니언으로 벡터 돌리기.
//==============================================================================
fn rotate_vector(rotation: Quaternion, vector: [f64; 3]) -> [f64; 3] {
	let rotated = rotation.multiply(Quaternion { x: vector[0], y: vector[1], z: vector[2], w: 0.0 }).multiply(conjugate(rotation));
	[rotated.x, rotated.y, rotated.z]
}

//==============================================================================
// 시험. (tests/assets/fbxrig 는 원본 tests/graphics3d/buildfbxrig.mjs 가 짓는다. 원본 시험이 명세의 식과 견준 행렬과 같은지 본다)
//==============================================================================
#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::fbxloader::FbxLoader;
	use crate::graphics3d::skinnedmodel::SkinnedModel;
	use serde_json::Value;

	const REFERENCE: &str = include_str!("../../tests/assets/fbxrig/reference.json");

	fn read_rig(name: &str) -> &'static [u8] {
		match name {
			"pivot.fbx" => include_bytes!("../../tests/assets/fbxrig/pivot.fbx"),
			"pivotrest.fbx" => include_bytes!("../../tests/assets/fbxrig/pivotrest.fbx"),
			"pivotless.fbx" => include_bytes!("../../tests/assets/fbxrig/pivotless.fbx"),
			_ => panic!("{name}"),
		}
	}

	#[test]
	fn pivots_pose_the_same_as_the_original() {
		let reference: Value = serde_json::from_str(REFERENCE).unwrap();
		let poses = reference["poses"].as_array().unwrap();
		assert_eq!(poses.len(), 26);
		let mut largest_difference = 0.0f64;
		for pose in poses {
			let mut skinned_model = SkinnedModel::create_without_shader_program();
			skinned_model.interpret_fbx_content(&FbxLoader::new().parse(read_rig(pose["model"].as_str().unwrap())).unwrap()).unwrap();
			let clip = pose["clip"].as_str();
			if let Some(clip) = clip {
				skinned_model.add_animations_from_fbx_bytes(read_rig(clip), "Other", false).unwrap();
			}
			if let Some(clip_name) = pose["clipName"].as_str() {
				skinned_model.play_animation(&if clip.is_some() { format!("Other/{clip_name}") } else { String::from(clip_name) }, 0.0);
				skinned_model.set_animation_time(pose["time"].as_f64().unwrap());
			}
			skinned_model.update(0.0);
			let matrices = pose["matrices"].as_object().unwrap();
			assert_eq!(matrices.len(), 14);
			for (name, expected) in matrices {
				let node = skinned_model.get_node_list().iter().find(|node| node.name == *name).unwrap();
				for (value, expected) in node.world_matrix.get_elements().iter().zip(expected.as_array().unwrap()) {
					let difference = (f64::from(*value) - expected.as_f64().unwrap()).abs();
					largest_difference = largest_difference.max(difference);
					assert!(difference < 1e-5, "{} {:?} {} {}: {} {}", pose["model"], clip, pose["time"], name, value, expected);
				}
			}
		}
		println!("가장 큰 차이 {largest_difference}");
	}

	#[test]
	fn helper_nodes_stand_only_where_a_clip_turns_around_a_pivot() {
		let read_nodes = |name: &str| FbxLoader::new().parse(read_rig(name)).unwrap().node_list;
		let node_list = read_nodes("pivot.fbx");
		let rest_list = read_nodes("pivotrest.fbx");
		assert_eq!((node_list.len(), rest_list.len(), read_nodes("pivotless.fbx").len()), (16, 14, 14));
		for (node, rest) in node_list.iter().zip(&rest_list) {
			assert_eq!((node.id, &node.name), (rest.id, &rest.name));
		}
		for pivot_node in &node_list[14..] {
			assert_eq!(pivot_node.name, FBX_PIVOT_NODE_NAME);
			let child = &node_list[pivot_node.child_indices[0]];
			assert_eq!(child.parent_id, Some(pivot_node.id));
			assert!(["Moving", "Rim"].contains(&child.name.as_str()));
		}
	}
}
