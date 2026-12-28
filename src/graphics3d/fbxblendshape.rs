//==============================================================================
//! FBX 의 블렌드 셰이프를 모프 타깃으로. (안쪽용, FbxLoader 와 SkinnedModel 이 부른다, GL 없음, 원본 src/graphics3d/fbxblendshape.js 와 같은 차례)
//! - 이어진 꼴: Geometry(Shape) → Deformer(BlendShapeChannel) → Deformer(BlendShape) → Geometry(Mesh). 채널 하나가 타깃 하나이고 이름은 채널의 이름이다.
//! - 셰이프의 Vertices 와 Normals 는 Indexes 가 가리키는 제어점의 델타다. 폴리곤 정점(코너)마다 제어점 번호로 되돌려 잇는다.
//! - 가중치 = DeformPercent / FullWeights 의 마지막 값(없으면 100). 채널에 셰이프가 여럿이면(사이 셰이프) 마지막 것만 쓴다.
//! - 원본은 지오메트리의 morphTargets 칸에 담는다. 러스트 판은 낸 구조체에 칸을 더하지 않고 FbxObjectMap 의 표에 담는다. (get_morph_targets, get_morph_weights)
//==============================================================================
use crate::graphics3d::fbxloader::{FbxAnimationChannel, FbxGeometry, FbxNode, FbxNodeRecord, FbxObjectMap};
use crate::graphics3d::fbxproperty::{read_child_array, read_fbx_object_name, read_number_property};
use crate::graphics3d::skinnedmodel::{AnimationPath, MorphTarget};
use std::collections::{BTreeSet, HashMap, HashSet};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
const DEFAULT_FULL_WEIGHT: f64 = 100.0;

//==============================================================================
/// 모프 타깃이 있는 메시 하나. (그 지오메트리를 가진 노드와 타깃마다 처음 가중치)
//==============================================================================
struct FbxMorphMesh {
	node_indices: Vec<usize>,
	weights: Vec<f64>,
}

//==============================================================================
/// 채널이 가리키는 메시와 타깃의 자리.
//==============================================================================
struct FbxMorphChannel {
	mesh_index: usize,
	target_index: usize,
	full_weight: f64,
}

//==============================================================================
/// 가중치 클립을 지을 때 읽는 표.
//==============================================================================
#[derive(Default)]
pub(super) struct FbxMorphTable {
	mesh_list: Vec<FbxMorphMesh>,
	channel_by_id: HashMap<i64, FbxMorphChannel>,
}

impl FbxMorphTable {
	//==============================================================================
	/// 모프 타깃이 된 채널인지.
	//==============================================================================
	pub(super) fn contains(&self, channel_id: i64) -> bool {
		self.channel_by_id.contains_key(&channel_id)
	}
}

//==============================================================================
/// 셰이프를 지오메트리의 모프 타깃으로 붙이기. (셰이프가 없는 지오메트리는 그대로다)
///
/// # 인자
/// - `objects_node`: Objects 레코드.
/// - `object_connection_list`: 오브젝트끼리의 커넥션. ((보내는 id, 받는 id))
/// - `geometry_by_id`: 지오메트리.
/// - `node_list`: 노드.
//==============================================================================
pub(super) fn attach_fbx_blend_shapes(objects_node: &FbxNodeRecord, object_connection_list: &[(i64, i64)], geometry_by_id: &mut FbxObjectMap<FbxGeometry>, node_list: &[FbxNode]) -> FbxMorphTable {
	let mut morph_table = FbxMorphTable::default();
	let mut shape_by_id: HashMap<i64, &FbxNodeRecord> = HashMap::new();
	let mut channel_record_by_id: HashMap<i64, &FbxNodeRecord> = HashMap::new();
	let mut blend_shape_id_set: HashSet<i64> = HashSet::new();
	for record in &objects_node.children {
		let Some(id) = record.get_object_id() else {
			continue;
		};
		match (record.name.as_str(), record.get_string_property(2).as_str()) {
			("Geometry", "Shape") => {
				shape_by_id.insert(id, record);
			}
			("Deformer", "BlendShapeChannel") => {
				channel_record_by_id.insert(id, record);
			}
			("Deformer", "BlendShape") => {
				blend_shape_id_set.insert(id);
			}
			_ => {}
		}
	}
	if channel_record_by_id.is_empty() {
		return morph_table;
	}
	// 받는 쪽의 id → 거기 이어진 것들의 id. (커넥션 차례)
	let mut source_ids_by_target: HashMap<i64, Vec<i64>> = HashMap::new();
	for (source_id, destination_id) in object_connection_list {
		let is_blend_shape_link = (shape_by_id.contains_key(source_id) && channel_record_by_id.contains_key(destination_id))
			|| (channel_record_by_id.contains_key(source_id) && blend_shape_id_set.contains(destination_id))
			|| (blend_shape_id_set.contains(source_id) && geometry_by_id.contains(*destination_id));
		if is_blend_shape_link {
			source_ids_by_target.entry(*destination_id).or_default().push(*source_id);
		}
	}
	let read_source_ids = |id: i64| source_ids_by_target.get(&id).cloned().unwrap_or_default();
	for geometry_id in geometry_by_id.keys().to_vec() {
		let Some(geometry) = geometry_by_id.get(geometry_id) else {
			continue;
		};
		let mut morph_targets: Vec<MorphTarget> = Vec::new();
		let mut weights: Vec<f64> = Vec::new();
		for channel_id in read_source_ids(geometry_id).into_iter().flat_map(read_source_ids) {
			let shape_ids = read_source_ids(channel_id);
			let Some((channel_record, shape_record)) = shape_ids.last().and_then(|shape_id| Some((*channel_record_by_id.get(&channel_id)?, *shape_by_id.get(shape_id)?))) else {
				continue;
			};
			let full_weight = read_child_array(channel_record, "FullWeights").and_then(|full_weights| full_weights.get(shape_ids.len() - 1).copied()).filter(|full_weight| *full_weight > 0.0).unwrap_or(DEFAULT_FULL_WEIGHT);
			let child_percent = channel_record.find_child("DeformPercent").and_then(|child| child.get_property(0)).and_then(|property| property.as_number()).unwrap_or(0.0);
			let percent = read_number_property(Some(channel_record), "DeformPercent", child_percent);
			let name = [channel_record, shape_record].into_iter().map(|record| read_fbx_object_name(&record.get_string_property(1))).find(|name| !name.is_empty()).unwrap_or_else(|| format!("target{}", morph_targets.len()));
			let (position_deltas, normal_deltas) = create_shape_deltas(shape_record, geometry);
			morph_table.channel_by_id.insert(channel_id, FbxMorphChannel { mesh_index: morph_table.mesh_list.len(), target_index: morph_targets.len(), full_weight });
			morph_targets.push(MorphTarget { name, position_deltas, normal_deltas });
			weights.push(percent / full_weight);
		}
		if !morph_targets.is_empty() {
			let node_indices = node_list.iter().enumerate().filter(|(_, node)| node.geometry_id == Some(geometry_id)).map(|(node_index, _)| node_index).collect();
			geometry_by_id.set_morph_targets(geometry_id, morph_targets, weights.clone());
			morph_table.mesh_list.push(FbxMorphMesh { node_indices, weights });
		}
	}
	morph_table
}

//==============================================================================
/// 셰이프의 델타를 코너마다 펼치기. (셰이프가 건드리지 않는 제어점은 0, Normals 가 없거나 수가 안 맞으면 노멀 델타는 None)
//==============================================================================
fn create_shape_deltas(shape_record: &FbxNodeRecord, geometry: &FbxGeometry) -> (Vec<f64>, Option<Vec<f64>>) {
	let vertex_deltas = read_child_array(shape_record, "Vertices").unwrap_or_default();
	let normal_values = read_child_array(shape_record, "Normals").filter(|normal_values| normal_values.len() == vertex_deltas.len());
	let vertex_indices = read_child_array(shape_record, "Indexes").unwrap_or_else(|| (0..vertex_deltas.len() / 3).map(|index| index as f64).collect());
	let mut shape_index_by_vertex: Vec<Option<usize>> = vec![None; geometry.original_vertex_count];
	for (shape_index, vertex_index) in vertex_indices.iter().enumerate() {
		if *vertex_index >= 0.0 && (*vertex_index as usize) < geometry.original_vertex_count && shape_index * 3 + 2 < vertex_deltas.len() {
			shape_index_by_vertex[*vertex_index as usize] = Some(shape_index);
		}
	}
	let unweld = |values: &[f64]| {
		let mut deltas = vec![0.0; geometry.corner_count * 3];
		for (corner_index, vertex_index) in geometry.original_vertex_indices.iter().enumerate() {
			let shape_index = usize::try_from(*vertex_index).ok().and_then(|vertex_index| shape_index_by_vertex.get(vertex_index).copied().flatten());
			if let Some(shape_index) = shape_index {
				deltas[corner_index * 3..corner_index * 3 + 3].copy_from_slice(&values[shape_index * 3..shape_index * 3 + 3]);
			}
		}
		deltas
	};
	(unweld(&vertex_deltas), normal_values.map(|normal_values| unweld(&normal_values)))
}

//==============================================================================
/// 스택 하나의 DeformPercent 커브를 가중치 채널로. (메시 노드마다 하나, 키마다 타깃 수만큼의 값, 커브가 없는 타깃은 처음 값 그대로)
///
/// # 인자
/// - `morph_table`: attach_fbx_blend_shapes 의 결과.
/// - `curve_id_by_channel_id`: 채널 id → 이 스택의 커브 id.
/// - `read_key_times`: 커브 id 의 키 시각.
/// - `sample_curve`: 커브 id 와 시각으로 값 읽기.
/// - `time_unit`: 1 초의 FBX 시간.
//==============================================================================
pub(super) fn create_fbx_morph_channels<'a>(morph_table: &FbxMorphTable, curve_id_by_channel_id: &HashMap<i64, i64>, read_key_times: impl Fn(i64) -> &'a [i64], sample_curve: impl Fn(i64, i64) -> f64, time_unit: f64) -> Vec<FbxAnimationChannel> {
	let mut channel_list = Vec::new();
	for (mesh_index, mesh) in morph_table.mesh_list.iter().enumerate() {
		let mut curve_list: Vec<Option<(i64, f64)>> = vec![None; mesh.weights.len()];
		let mut key_time_set: BTreeSet<i64> = BTreeSet::new();
		for (channel_id, curve_id) in curve_id_by_channel_id {
			let key_times = read_key_times(*curve_id);
			if let Some(channel) = morph_table.channel_by_id.get(channel_id).filter(|channel| channel.mesh_index == mesh_index && !key_times.is_empty()) {
				curve_list[channel.target_index] = Some((*curve_id, channel.full_weight));
				key_time_set.extend(key_times);
			}
		}
		if key_time_set.is_empty() {
			continue;
		}
		let mut values = Vec::with_capacity(key_time_set.len() * mesh.weights.len());
		for key_time in &key_time_set {
			for (curve, weight) in curve_list.iter().zip(&mesh.weights) {
				values.push(curve.map_or(*weight, |(curve_id, full_weight)| sample_curve(curve_id, *key_time) / full_weight));
			}
		}
		let times: Vec<f64> = key_time_set.iter().map(|key_time| *key_time as f64 / time_unit).collect();
		for node_index in &mesh.node_indices {
			channel_list.push(FbxAnimationChannel { node_index: *node_index, path: AnimationPath::Weights, times: times.clone(), values: values.clone() });
		}
	}
	channel_list
}

//==============================================================================
/// 지오메트리의 모프 타깃 가운데 재질 하나가 쓰는 삼각형의 것. (SkinnedModel::split_fbx_corners_by_material 이 나눈 부분 메시와 같은 차례)
//==============================================================================
pub(super) fn split_fbx_morph_targets(morph_targets: &[MorphTarget], material_index_per_triangle: &[i32], local_material_index: usize) -> Vec<MorphTarget> {
	let pick = |deltas: &[f64]| -> Vec<f64> {
		deltas.chunks(9).zip(material_index_per_triangle).filter(|(_, material_index)| (**material_index).max(0) as usize == local_material_index).flat_map(|(triangle, _)| triangle.iter().copied()).collect()
	};
	morph_targets.iter().map(|morph_target| MorphTarget {
		name: morph_target.name.clone(),
		position_deltas: pick(&morph_target.position_deltas),
		normal_deltas: morph_target.normal_deltas.as_ref().map(|normal_deltas| pick(normal_deltas)),
	}).collect()
}

//==============================================================================
/// 다른 파일의 가중치 채널을 이 모형의 타깃 차례로. (이름으로 맞춘다, 채널에 없는 타깃은 0, 맞는 이름이 하나도 없으면 None)
///
/// # 인자
/// - `channel`: create_fbx_morph_channels 의 채널.
/// - `source_targets`: 채널이 든 파일의 타깃.
/// - `target_name_list`: 이 모형의 타깃 이름.
//==============================================================================
pub(super) fn retarget_fbx_morph_channel(channel: &FbxAnimationChannel, source_targets: &[MorphTarget], target_name_list: &[String]) -> Option<FbxAnimationChannel> {
	let source_indices: Vec<Option<usize>> = target_name_list.iter().map(|name| source_targets.iter().position(|target| target.name == *name)).collect();
	if source_indices.iter().all(|source_index| source_index.is_none()) {
		return None;
	}
	let values = channel.values.chunks(source_targets.len()).flat_map(|weights| source_indices.iter().map(|source_index| source_index.map_or(0.0, |source_index| weights[source_index]))).collect();
	Some(FbxAnimationChannel { node_index: channel.node_index, path: channel.path, times: channel.times.clone(), values })
}

//==============================================================================
// 시험. (tests/assets/fbxrig 는 원본 tests/graphics3d/buildfbxrig.mjs 가 짓는다, 원본 tests/graphics3d/fbxrig.test.mjs 와 같은 바이트와 기대값)
//==============================================================================
#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::fbxloader::FbxLoader;
	use crate::graphics3d::scene3dfbx::read_scene_fbx;
	use crate::graphics3d::skinnedmodel::SkinnedModel;
	use serde_json::Value;

	const MORPH_FBX: &[u8] = include_bytes!("../../tests/assets/fbxrig/morph.fbx");
	const REVERSED_FBX: &[u8] = include_bytes!("../../tests/assets/fbxrig/morphreversed.fbx");
	const REFERENCE: &str = include_str!("../../tests/assets/fbxrig/reference.json");

	fn assert_same(values: &[f64], expected: &Value, label: &str) {
		let expected: Vec<f64> = expected.as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect();
		assert_eq!(values.len(), expected.len(), "{label}");
		for (index, (value, expected)) in values.iter().zip(&expected).enumerate() {
			// 원본의 배열은 Float32Array 다.
			assert_eq!(*value as f32, *expected as f32, "{label} {index}");
		}
	}

	#[test]
	fn blend_shapes_become_the_same_morph_targets_as_the_original() {
		let reference: Value = serde_json::from_str(REFERENCE).unwrap();
		let reference = &reference["morph"];
		for scene_data in [FbxLoader::new().parse(MORPH_FBX).unwrap(), read_scene_fbx(MORPH_FBX, "morph.fbx").unwrap().scene_data] {
			let geometry_id = scene_data.node_list[0].geometry_id.unwrap();
			let morph_targets = scene_data.geometry_by_id.get_morph_targets(geometry_id);
			let expected_targets = reference["targets"].as_array().unwrap();
			assert_eq!(morph_targets.len(), expected_targets.len());
			for (index, (morph_target, expected)) in morph_targets.iter().zip(expected_targets).enumerate() {
				assert_eq!(morph_target.name, expected["name"].as_str().unwrap());
				assert_eq!(scene_data.geometry_by_id.get_morph_weights(geometry_id)[index], expected["weight"].as_f64().unwrap());
				assert_same(&morph_target.position_deltas, &expected["positionDeltas"], &morph_target.name);
				assert_eq!(morph_target.normal_deltas.is_none(), expected["normalDeltas"].is_null());
				if let Some(normal_deltas) = &morph_target.normal_deltas {
					assert_same(normal_deltas, &expected["normalDeltas"], &morph_target.name);
				}
			}
			let [channel] = scene_data.animation_list[0].channels.as_slice() else {
				panic!("채널은 하나다");
			};
			assert_eq!((channel.node_index, channel.path, scene_data.animation_list[0].duration), (0, AnimationPath::Weights, 1.0));
			assert_same(&channel.times, &reference["channels"][0]["times"], "시각");
			assert_same(&channel.values, &reference["channels"][0]["values"], "가중치");
		}
	}

	#[test]
	fn sub_meshes_keep_every_target_of_their_triangles() {
		let scene_data = read_scene_fbx(MORPH_FBX, "morph.fbx").unwrap().scene_data;
		let mut skinned_model = SkinnedModel::create_without_shader_program();
		let (meshes, _) = skinned_model.interpret_fbx_content(&scene_data).unwrap();
		assert_eq!(meshes.iter().map(|mesh| (mesh.material_name.as_str(), mesh.positions.len() / 3)).collect::<Vec<_>>(), [("Left", 6), ("Right", 3)]);
		for mesh in &meshes {
			assert_eq!(mesh.morph_weights, [0.25, 0.2, 0.0]);
			assert_eq!(mesh.morph_targets.iter().map(|target| (target.name.as_str(), target.normal_deltas.is_some())).collect::<Vec<_>>(), [("Smile", true), ("Blink", false), ("Frown", true)]);
			for (corner_index, position) in mesh.positions.chunks(3).enumerate() {
				let expected = match position {
					[1.0, 0.0, 0.0] => [0.1, 0.2, 0.3],
					[1.0, 1.0, 0.0] => [-0.1, 0.25, 0.5],
					[2.0, 0.0, 0.0] => [0.0, 0.5, 0.0],
					_ => [0.0; 3],
				};
				assert_eq!(mesh.morph_targets[0].position_deltas[corner_index * 3..corner_index * 3 + 3], expected);
			}
		}
	}

	#[test]
	fn weights_of_another_file_follow_the_target_names() {
		let scene_data = FbxLoader::new().parse(REVERSED_FBX).unwrap();
		let channel = &scene_data.animation_list[0].channels[0];
		assert_eq!(channel.values, [0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 1.0]);
		let source_targets = scene_data.geometry_by_id.get_morph_targets(scene_data.node_list[0].geometry_id.unwrap());
		let retargeted_channel = retarget_fbx_morph_channel(channel, source_targets, &["Smile", "Blink", "Frown", "Wink"].map(String::from)).unwrap();
		assert_eq!(retargeted_channel.values, [0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0]);
		assert!(retarget_fbx_morph_channel(channel, source_targets, &[String::from("Smile")]).is_none());
	}
}
