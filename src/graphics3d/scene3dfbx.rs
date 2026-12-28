//==============================================================================
//! 씬의 모형 파일 가운데 FBX 를 씬의 약속에 맞추기. (안쪽용, Scene3D 가 부른다, GL 없음, 원본 src/graphics3d/scene3dfbx.js 와 같은 차례)
//! - 읽기는 FbxLoader, 올리기는 SkinnedModel::parse_fbx_content 다. 여기서는 그 사이의 중간 표현만 고친다.
//! - 단위와 축: 파일의 GlobalSettings(UnitScaleFactor 는 단위 하나의 센티미터, UpAxis, FrontAxis)를 뿌리 노드 하나로 풀어 미터와 +Y 위, +Z 앞이 되게 한다. (glTF 와 같은 뜻, 적지 않은 파일은 센티미터와 +Y 위)
//! - 스킨이 없는 메시: 제 노드 하나에 매인 스킨을 붙여 그리게 한다. (노드의 클립도 그대로 따라 움직인다, 3ds Max 의 Geometric 자리도 여기 담는다)
//! - 바깥 텍스처: 파일에 든 그림이 없으면 적힌 상대 경로, 모형 옆의 같은 이름 차례로 찾는다. 찾지 못한 것은 그 그림 없이 그리고 글로 알린다.
//! - 읽지 않는 것: 글로 저장한 FBX 는 까닭을 담은 Err 다. 왼손 좌표, 사이 셰이프, 처음 보는 디포머, 구면 회전 차례, 부모의 크기를 달리 물려받는 노드는 되는 만큼 읽고 이름과 함께 알린다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::graphics3d::fbxloader::{FbxCluster, FbxLoader, FbxNode, FbxNodeRecord, FbxSceneData, FbxSkinDeformer, FbxTexture, FbxVideo};
use crate::graphics3d::fbxpivot::FBX_PIVOT_NODE_NAME;
use crate::graphics3d::fbxproperty::{find_property, read_fbx_object_name, read_number_property, read_vector_property};
use crate::graphics3d::scene3d::SceneModelWarning3D;
use crate::graphics3d::scene3ddocument::{is_absolute_path, join_scene_path, read_scene_directory};
use crate::graphics3d::sceneerror3d::create_scene_error;
use crate::graphics3d::skinnedmodel::{create_quaternion_from_fbx_euler, AnimationPath, MORPH_TARGET_MAXIMUM};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
const GLB_MAGIC: &[u8] = b"glTF";
const BINARY_FBX_MAGIC: &[u8] = b"Kaydara FBX Binary";
/// 글로 저장한 FBX 인지 볼 앞머리.
const HEAD_BYTE_COUNT: usize = 1024;
const METER_PER_CENTIMETER: f64 = 0.01;

/// 읽는 디포머의 종류.
const DEFORMER_TYPE_LIST: [&str; 4] = ["Skin", "Cluster", "BlendShape", "BlendShapeChannel"];

/// 구면 회전 차례(SphericXYZ)의 번호.
const SPHERIC_ROTATION_ORDER: f64 = 6.0;

/// 알림 하나에 이름을 다 적을 수.
const WARNING_NAME_COUNT: usize = 5;

/// 같은 크기로 볼 차이.
const SCALE_TOLERANCE: f64 = 1e-5;

const RADIAN_TO_DEGREE: f64 = 180.0 / std::f64::consts::PI;

/// 두 엔진이 모두 푸는 그림의 첫머리. (자리, 바이트)
const IMAGE_MAGIC_LIST: [(usize, &[u8]); 5] = [
	(0, &[0x89, 0x50, 0x4e, 0x47]), // PNG
	(0, &[0xff, 0xd8, 0xff]),       // JPEG
	(8, &[0x57, 0x45, 0x42, 0x50]), // WebP
	(0, &[0x47, 0x49, 0x46, 0x38]), // GIF
	(0, &[0x42, 0x4d]),             // BMP
];

//==============================================================================
/// 모형 파일의 꼴.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SceneModelFormat {
	/// GLB. (.glb, .vrm)
	Glb,
	/// 이진 FBX.
	Fbx,
}

//==============================================================================
/// 파일에 그림이 들지 않은 텍스처.
//==============================================================================
#[derive(Clone, Debug)]
pub(super) struct MissingTexture {
	pub(super) texture_id: i64,
	/// 알릴 때의 파일 이름.
	pub(super) name: String,
	/// 찾을 경로의 차례. (씬 파일의 폴더에서 본 경로)
	pub(super) path_list: Vec<String>,
}

//==============================================================================
/// 씬의 약속에 맞춘 FBX.
//==============================================================================
pub(super) struct SceneFbx {
	/// SkinnedModel::parse_fbx_content 에 줄 중간 표현.
	pub(super) scene_data: FbxSceneData,
	pub(super) missing_texture_list: Vec<MissingTexture>,
	/// 다 읽지 못한 것.
	pub(super) warning_list: Vec<SceneModelWarning3D>,
}

//==============================================================================
/// 모형 파일의 꼴. (확장자가 아니라 첫머리로 가른다, 글로 저장한 FBX 이거나 모르는 꼴이면 까닭을 담은 Err)
//==============================================================================
pub(super) fn read_scene_model_format(bytes: &[u8]) -> Result<SceneModelFormat, String> {
	if bytes.starts_with(GLB_MAGIC) {
		return Ok(SceneModelFormat::Glb);
	}
	if bytes.starts_with(BINARY_FBX_MAGIC) {
		return Ok(SceneModelFormat::Fbx);
	}
	let head_text = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD_BYTE_COUNT)]);
	if head_text.contains("FBXHeaderExtension") || (head_text.trim_start().starts_with(';') && head_text.contains("FBX")) {
		return Err(create_scene_error("asciiFbx", String::from("글로 저장한 FBX 는 읽지 않는다. 이진(Binary) FBX 로 다시 내보낸다"), &[], &[]));
	}
	Err(create_scene_error("unknownFormat", String::from("GLB(.glb, .vrm)도 이진 FBX(.fbx)도 아니다"), &[], &[]))
}

//==============================================================================
/// FBX 를 읽어 씬의 약속에 맞춘 중간 표현.
///
/// # 인자
/// - `bytes`: 이진 FBX 파일 전체.
/// - `file`: 씬 파일의 폴더에서 본 모형 파일의 경로. (바깥 텍스처를 찾을 자리)
//==============================================================================
pub(super) fn read_scene_fbx(bytes: &[u8], file: &str) -> Result<SceneFbx, String> {
	let mut fbx_loader = FbxLoader::new();
	let top_node_list = fbx_loader.parse_node_records(bytes)?;
	let mut scene_data = fbx_loader.interpret(&top_node_list)?;
	let objects_node = top_node_list.iter().find(|node| node.name == "Objects");
	let object_record_by_id: HashMap<i64, &FbxNodeRecord> = objects_node.into_iter().flat_map(|node| &node.children).filter_map(|record| Some((record.get_object_id()?, record))).collect();
	let mut warning_list = list_unread_parts(&scene_data, &top_node_list, &object_record_by_id);
	// 채널이 없는 스택은 클립이 아니다. (자세만 담는 프로그램이 남기는 빈 "Take 001")
	scene_data.animation_list.retain(|animation| !animation.channels.is_empty());
	add_rigid_skins(&mut scene_data, &object_record_by_id);
	add_root_node(&mut scene_data, &top_node_list);
	if scene_data.skin_deformer_by_id.is_empty() {
		warning_list.push(create_warning("noMesh", Vec::new(), Vec::new()));
	}
	let mut missing_texture_list = Vec::new();
	for texture_id in list_used_texture_ids(&scene_data) {
		let video_id = scene_data.texture_by_id.get(texture_id).and_then(|texture| texture.video_id).filter(|video_id| scene_data.video_by_id.contains(*video_id));
		let name_list: Vec<String> = [Some(texture_id), video_id].into_iter().flatten().filter_map(|id| object_record_by_id.get(&id)).flat_map(|record| read_file_names(record)).collect();
		let name = name_list.first().map_or(String::new(), |path| FbxLoader::extract_file_name(path));
		let video = video_id.and_then(|video_id| scene_data.video_by_id.get_mut(video_id));
		if let Some(video) = video.filter(|video| video.content_bytes.as_ref().is_some_and(|bytes| !bytes.is_empty())) {
			if !video.content_bytes.as_ref().is_some_and(|bytes| is_readable_image(bytes)) {
				video.content_bytes = None;
				warning_list.push(create_warning("textureUnreadable", vec![name], Vec::new()));
			}
			continue;
		}
		let directory = read_scene_directory(file);
		let relative_path_list = name_list.iter().filter(|path| !is_absolute_path(&path.replace('\\', "/"))).cloned();
		let mut path_list: Vec<String> = Vec::new();
		for path in relative_path_list.chain(name_list.iter().map(|path| FbxLoader::extract_file_name(path))) {
			let joined_path = join_model_path(directory, &path);
			if !path_list.contains(&joined_path) {
				path_list.push(joined_path);
			}
		}
		missing_texture_list.push(MissingTexture { texture_id, name, path_list });
	}
	Ok(SceneFbx { scene_data, missing_texture_list, warning_list })
}

//==============================================================================
/// 찾아 온 바깥 텍스처의 그림을 중간 표현에 넣기. (넣었으면 None, 찾지 못했거나 풀지 못하는 꼴이면 알릴 것)
//==============================================================================
pub(super) fn write_scene_fbx_texture(scene_data: &mut FbxSceneData, missing_texture: &MissingTexture, bytes: Option<Rc<Vec<u8>>>) -> Option<SceneModelWarning3D> {
	let MissingTexture { texture_id, name, path_list } = missing_texture;
	let Some(bytes) = bytes else {
		return Some(create_warning("textureMissing", vec![name.clone()], path_list.clone()));
	};
	if !is_readable_image(&bytes) {
		return Some(create_warning("textureUnreadable", vec![name.clone()], Vec::new()));
	}
	scene_data.video_by_id.insert(*texture_id, FbxVideo { content_bytes: Some(bytes), filename: name.clone() });
	if let Some(texture) = scene_data.texture_by_id.get_mut(*texture_id) {
		texture.video_id = Some(*texture_id);
	}
	None
}

//==============================================================================
/// FBX 의 재질을 glTF 의 재질 꼴로. (씬의 재질이 모형 파일의 재질을 이어받을 때 읽는다, 차례는 SkinnedModel 의 재질 번호와 같다)
///
/// # 돌려줌
/// (glTF 의 재질과 텍스처, textures 의 source 가 가리키는 그림). 그림은 아래 줄이 V 0 이라 뒤집어 올린다.
//==============================================================================
pub(super) fn create_fbx_material_json(scene_data: &FbxSceneData) -> (Value, Vec<Rc<Vec<u8>>>) {
	let mut textures: Vec<Value> = Vec::new();
	let mut image_bytes_list: Vec<Rc<Vec<u8>>> = Vec::new();
	let mut texture_index_by_id: HashMap<i64, usize> = HashMap::new();
	for texture_id in list_used_texture_ids(scene_data) {
		if let Some(bytes) = read_texture_bytes(scene_data, scene_data.texture_by_id.get(texture_id)) {
			texture_index_by_id.insert(texture_id, textures.len());
			textures.push(json!({ "source": image_bytes_list.len() }));
			image_bytes_list.push(bytes);
		}
	}
	let materials: Vec<Value> = scene_data.material_by_id.values().iter().map(|fbx_material| {
		let [red, green, blue] = fbx_material.diffuse_color;
		let mut material = json!({ "name": fbx_material.name, "doubleSided": true, "alphaMode": if fbx_material.opacity < 1.0 { "BLEND" } else { "OPAQUE" }, "pbrMetallicRoughness": { "baseColorFactor": [red, green, blue, fbx_material.opacity] } });
		if let Some(texture_index) = fbx_material.diffuse_texture_id.and_then(|texture_id| texture_index_by_id.get(&texture_id)) {
			material["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": texture_index });
		}
		if let Some(texture_index) = fbx_material.normal_texture_id.and_then(|texture_id| texture_index_by_id.get(&texture_id)) {
			material["normalTexture"] = json!({ "index": texture_index });
		}
		material
	}).collect();
	(json!({ "materials": materials, "textures": textures }), image_bytes_list)
}

//==============================================================================
/// 텍스처에 이어진 그림의 바이트. (없거나 비었으면 None)
//==============================================================================
fn read_texture_bytes(scene_data: &FbxSceneData, texture: Option<&FbxTexture>) -> Option<Rc<Vec<u8>>> {
	scene_data.video_by_id.get(texture?.video_id?)?.content_bytes.clone().filter(|bytes| !bytes.is_empty())
}

//==============================================================================
/// 재질이 쓰는 텍스처의 id. (SkinnedModel 이 올리는 자리만, 재질 차례로 겹치지 않게)
//==============================================================================
fn list_used_texture_ids(scene_data: &FbxSceneData) -> Vec<i64> {
	let mut texture_id_list = Vec::new();
	for material in scene_data.material_by_id.values() {
		for texture_id in [material.diffuse_texture_id, material.normal_texture_id, material.specular_texture_id, material.gloss_texture_id].into_iter().flatten() {
			if !texture_id_list.contains(&texture_id) {
				texture_id_list.push(texture_id);
			}
		}
	}
	texture_id_list
}

//==============================================================================
/// Texture 나 Video 레코드에 적힌 파일 이름. (상대 경로가 먼저, 빈 것은 뺀다)
//==============================================================================
fn read_file_names(record: &FbxNodeRecord) -> Vec<String> {
	let name_groups: [&[&str]; 2] = [&["RelativeFilename"], &["FileName", "Filename"]];
	name_groups.into_iter().filter_map(|name_list| record.children.iter().find(|node| name_list.contains(&node.name.as_str()))).map(|child| child.get_string_property(0)).filter(|path| !path.is_empty()).collect()
}

//==============================================================================
/// 모형 파일의 폴더에 경로 잇기. (모형이 주소틀이 있는 자리나 / 로 시작하는 자리면 그대로 뒤에 붙인다)
//==============================================================================
fn join_model_path(directory: &str, path: &str) -> String {
	if is_absolute_path(directory) { format!("{}/{}", directory, path.replace('\\', "/")) } else { join_scene_path(directory, path) }
}

//==============================================================================
/// 두 엔진이 모두 푸는 그림인지.
//==============================================================================
fn is_readable_image(bytes: &[u8]) -> bool {
	IMAGE_MAGIC_LIST.iter().any(|(offset, magic)| bytes.get(*offset..).is_some_and(|rest| rest.starts_with(magic)))
}

//==============================================================================
/// 다 읽지 못한 것 하나. (부르는 쪽이 제 언어로 적게 코드와 이름을 따로 두고, 글에는 이름을 다섯까지만 적는다)
//==============================================================================
fn create_warning(code: &str, name_list: Vec<String>, path_list: Vec<String>) -> SceneModelWarning3D {
	let rest_text = if name_list.len() > WARNING_NAME_COUNT { format!(" (모두 {} 개)", name_list.len()) } else { String::new() };
	let name_text = name_list.iter().take(WARNING_NAME_COUNT).map(|name| format!("\"{}\"", name)).collect::<Vec<_>>().join(", ") + &rest_text;
	let text = match code {
		"noMesh" => {
			String::from("그릴 메시가 없다. (뼈대나 애니메이션만 든 FBX)")
		}
		"textureMissing" => {
			format!("텍스처 {} 이(가) 없다. (찾은 자리: {})", name_text, path_list.join(", "))
		}
		"textureUnreadable" => {
			format!("텍스처 {} 은(는) 읽지 못하는 꼴이다. (PNG, JPEG, WebP, GIF, BMP 를 읽는다)", name_text)
		}
		"leftHandedAxes" => {
			String::from("왼손 좌표로 저장한 파일이다. 오른손 좌표로 읽어 좌우가 뒤집힌다")
		}
		"inBetweenShape" => {
			format!("블렌드 셰이프 {} 의 사이 셰이프는 읽지 않는다. (마지막 셰이프만 쓴다)", name_text)
		}
		"unknownDeformer" => {
			format!("디포머 {} 은(는) 읽지 않는 종류다", name_text)
		}
		"tooManyShapes" => {
			format!("노드 {} 의 블렌드 셰이프는 앞의 {} 개만 그린다", name_text, MORPH_TARGET_MAXIMUM)
		}
		"sphericRotation" => {
			format!("노드 {} 의 회전 차례 SphericXYZ 는 읽지 않는다. (XYZ 로 읽는다)", name_text)
		}
		_ => {
			format!("노드 {} 의 InheritType 은 읽지 않는다. (부모의 크기를 부모의 축으로 그대로 물려받는다)", name_text)
		}
	};
	SceneModelWarning3D { code: String::from(code), name_list, path_list, text }
}

//==============================================================================
/// 되는 만큼만 읽은 것. (읽지 않는 것의 종류마다 하나, 파일에 적힌 이름과 함께)
//==============================================================================
fn list_unread_parts(scene_data: &FbxSceneData, top_node_list: &[FbxNodeRecord], object_record_by_id: &HashMap<i64, &FbxNodeRecord>) -> Vec<SceneModelWarning3D> {
	let mut warning_list = Vec::new();
	let find_top_node = |name: &str| top_node_list.iter().find(|node| node.name == name);
	let settings_record = find_top_node("GlobalSettings");
	let right = cross_axes(read_axis(settings_record, "UpAxis", 1.0), read_axis(settings_record, "FrontAxis", 2.0));
	let coord = read_axis(settings_record, "CoordAxis", 0.0);
	if find_property(settings_record, "CoordAxis").is_some() && right.iter().zip(coord).map(|(left, right)| left * right).sum::<f64>() < 0.0 {
		warning_list.push(create_warning("leftHandedAxes", Vec::new(), Vec::new()));
	}
	let mut add_warning = |code: &str, name_list: Vec<String>| {
		if !name_list.is_empty() {
			warning_list.push(create_warning(code, name_list, Vec::new()));
		}
	};

	let mut shape_count_by_channel: HashMap<i64, usize> = HashMap::new();
	for connection in find_top_node("Connections").into_iter().flat_map(|node| &node.children) {
		let [source_id, destination_id] = [1, 2].map(|index| connection.get_property(index).and_then(|property| property.as_integer()));
		let is_shape = source_id.and_then(|source_id| object_record_by_id.get(&source_id)).is_some_and(|record| record.name == "Geometry" && record.get_string_property(2) == "Shape");
		if let Some(destination_id) = destination_id.filter(|_| is_shape && connection.get_string_property(0) == "OO") {
			*shape_count_by_channel.entry(destination_id).or_default() += 1;
		}
	}
	let deformer_list: Vec<(i64, String, String)> = find_top_node("Objects").into_iter().flat_map(|node| &node.children).filter(|record| record.name == "Deformer").filter_map(|record| Some((record.get_object_id()?, read_fbx_object_name(&record.get_string_property(1)), record.get_string_property(2)))).collect();
	add_warning("inBetweenShape", deformer_list.iter().filter(|(id, _, deformer_type)| deformer_type == "BlendShapeChannel" && shape_count_by_channel.get(id).is_some_and(|count| *count > 1)).map(|(_, name, _)| name.clone()).collect());
	add_warning("unknownDeformer", deformer_list.iter().filter(|(_, _, deformer_type)| !DEFORMER_TYPE_LIST.contains(&deformer_type.as_str())).map(|(_, name, deformer_type)| format!("{} ({})", name, deformer_type)).collect());
	add_warning("tooManyShapes", scene_data.node_list.iter().filter(|node| node.geometry_id.is_some_and(|geometry_id| scene_data.geometry_by_id.get_morph_targets(geometry_id).len() > MORPH_TARGET_MAXIMUM)).map(|node| node.name.clone()).collect());

	let model_list: Vec<(&FbxNode, Option<&FbxNodeRecord>)> = scene_data.node_list.iter().filter(|node| node.name != FBX_PIVOT_NODE_NAME).map(|node| (node, object_record_by_id.get(&node.id).copied())).collect();
	add_warning("sphericRotation", model_list.iter().filter(|(_, record)| read_number_property(*record, "RotationOrder", 0.0) == SPHERIC_ROTATION_ORDER).map(|(node, _)| node.name.clone()).collect());
	add_warning("inheritType", model_list.iter().filter(|(node, record)| is_scale_inherited_otherwise(scene_data, node, *record)).map(|(node, _)| node.name.clone()).collect());
	warning_list
}

//==============================================================================
/// 부모의 크기를 엔진과 달리 물려받는 노드인지. (InheritType 2 는 부모의 크기를 받지 않고, 0 은 부모의 크기를 제 축으로 받는다)
//==============================================================================
fn is_scale_inherited_otherwise(scene_data: &FbxSceneData, node: &FbxNode, record: Option<&FbxNodeRecord>) -> bool {
	let inherit_type = read_number_property(record, "InheritType", 0.0);
	let find_node = |id: Option<i64>| id.and_then(|id| scene_data.node_id_to_index.get(&id)).map(|node_index| &scene_data.node_list[*node_index]);
	let parent_node = find_node(node.parent_id);
	let pivot_node = parent_node.filter(|parent_node| parent_node.name == FBX_PIVOT_NODE_NAME);
	let Some(scaled_node) = pivot_node.map_or(parent_node, |pivot_node| find_node(pivot_node.parent_id)).filter(|_| inherit_type == 0.0 || inherit_type == 2.0) else {
		return false;
	};
	let list_values = |id: i64, path: AnimationPath| scene_data.animation_list.iter().flat_map(|animation| &animation.channels).filter(move |channel| scene_data.node_list[channel.node_index].id == id && channel.path == path).flat_map(|channel| channel.values.iter().copied());
	let scale_values: Vec<f64> = scaled_node.scale.into_iter().chain(list_values(scaled_node.id, AnimationPath::Scale)).collect();
	let is_different = |left: f64, right: f64| (left - right).abs() > SCALE_TOLERANCE;
	if inherit_type == 2.0 {
		return scale_values.iter().any(|value| is_different(*value, 1.0));
	}
	let is_turned = pivot_node.is_some() || node.rotation_euler_degrees.into_iter().chain(node.pre_rotation_degrees).chain(list_values(node.id, AnimationPath::Rotation)).any(|value| value != 0.0);
	is_turned && scale_values.iter().enumerate().any(|(index, value)| is_different(*value, scale_values[index - index % 3]))
}

//==============================================================================
/// 스킨이 없는 메시에 제 노드 하나만 따르는 스킨 붙이기. (역바인드 자리는 3ds Max 의 Geometric 이동, 회전, 배율)
/// - 지오메트리 하나를 노드 여럿이 나눠 쓰기도 하므로 노드마다 노드의 id 로 새 칸을 만든다. (FBX 의 id 는 파일 안에서 하나뿐이다)
//==============================================================================
fn add_rigid_skins(scene_data: &mut FbxSceneData, object_record_by_id: &HashMap<i64, &FbxNodeRecord>) {
	for node in scene_data.node_list.iter_mut() {
		let Some(geometry) = node.geometry_id.filter(|_| node.skin_id.is_none()).and_then(|geometry_id| scene_data.geometry_by_id.get(geometry_id)).cloned() else {
			continue;
		};
		let record = object_record_by_id.get(&node.id).copied();
		let translation = read_vector_property(record, "GeometricTranslation", [0.0; 3]);
		let rotation = read_vector_property(record, "GeometricRotation", [0.0; 3]);
		let scale = read_vector_property(record, "GeometricScaling", [1.0; 3]);
		let mut matrix = Matrix4::create_identity();
		matrix.translate(translation[0], translation[1], translation[2]);
		matrix.multiply(&Matrix4::create_rotation_from_quaternion(create_quaternion_from_fbx_euler(rotation[0], rotation[1], rotation[2])));
		matrix.scale(scale[0], scale[1], scale[2]);
		scene_data.skin_deformer_by_id.insert(node.id, FbxSkinDeformer { cluster_ids: vec![node.id], geometry_id: Some(node.id) });
		scene_data.cluster_by_id.insert(node.id, FbxCluster {
			vertex_indices: (0..geometry.original_vertex_count as i64).collect(),
			weights: vec![1.0; geometry.original_vertex_count],
			transform: Some(matrix.get_elements().iter().map(|element| f64::from(*element)).collect()),
			transform_link: None,
			bone_node_id: Some(node.id),
		});
		scene_data.geometry_by_id.insert(node.id, geometry);
		if let Some(geometry_id) = node.geometry_id {
			let morph_targets = scene_data.geometry_by_id.get_morph_targets(geometry_id).to_vec();
			let morph_weights = scene_data.geometry_by_id.get_morph_weights(geometry_id).to_vec();
			scene_data.geometry_by_id.set_morph_targets(node.id, morph_targets, morph_weights);
		}
		node.geometry_id = Some(node.id);
		node.skin_id = Some(node.id);
	}
}

//==============================================================================
/// 파일의 단위와 축을 푸는 뿌리 노드 얹기. (목록 끝에 더해 앞의 노드 번호는 그대로다)
//==============================================================================
fn add_root_node(scene_data: &mut FbxSceneData, top_node_list: &[FbxNodeRecord]) {
	let record = top_node_list.iter().find(|node| node.name == "GlobalSettings");
	let unit_scale = read_number_property(record, "UnitScaleFactor", 1.0) * METER_PER_CENTIMETER;
	let root_node = FbxNode {
		id: 0,
		name: String::new(),
		is_bone: false,
		translation: [0.0; 3],
		rotation_euler_degrees: read_axis_rotation(read_axis(record, "UpAxis", 1.0), read_axis(record, "FrontAxis", 2.0)),
		pre_rotation_degrees: [0.0; 3],
		scale: [unit_scale; 3],
		geometry_id: None,
		skin_id: None,
		material_ids: Vec::new(),
		child_indices: std::mem::take(&mut scene_data.root_node_indices),
		parent_id: None,
	};
	scene_data.root_node_indices = vec![scene_data.node_list.len()];
	scene_data.node_list.push(root_node);
}

//==============================================================================
/// GlobalSettings 의 축 하나. ([x, y, z], 한 칸만 1 이나 -1)
//==============================================================================
fn read_axis(settings_record: Option<&FbxNodeRecord>, name: &str, default_axis: f64) -> [f64; 3] {
	let axis = read_number_property(settings_record, name, default_axis);
	let sign = read_number_property(settings_record, &format!("{}Sign", name), 1.0);
	[0.0, 1.0, 2.0].map(|index| if index == axis { sign } else { 0.0 })
}

//==============================================================================
/// 두 축의 외적.
//==============================================================================
fn cross_axes(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
	[left[1] * right[2] - left[2] * right[1], left[2] * right[0] - left[0] * right[2], left[0] * right[1] - left[1] * right[0]]
}

//==============================================================================
/// 파일의 위와 앞을 +Y 와 +Z 로 돌리는 오일러 각. (도, X 먼저, 위와 앞이 곧지 않은 파일은 돌리지 않는다)
///
/// # 인자
/// - `up`: 위쪽 축. ([x, y, z], 한 칸만 1 이나 -1)
/// - `front`: 앞쪽 축.
//==============================================================================
fn read_axis_rotation(up: [f64; 3], front: [f64; 3]) -> [f64; 3] {
	let right = cross_axes(up, front);
	if right.iter().all(|value| *value == 0.0) {
		return [0.0; 3];
	}
	// 줄이 right, up, front 인 회전 행렬 = Rz x Ry x Rx.
	if front[0] != 0.0 {
		return [(-up[2]).atan2(up[1]) * RADIAN_TO_DEGREE, -front[0] * 90.0, 0.0];
	}
	[front[1].atan2(front[2]) * RADIAN_TO_DEGREE, 0.0, up[0].atan2(right[0]) * RADIAN_TO_DEGREE]
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;
	use crate::graphics3d::fbxloader::tests::{connection_node, encode_node, property_array, property_double, property_double_array, property_integer_array, property_long, property_string, string_node, test_node, TestNode};
	use crate::graphics3d::fbxloader::FBX_TIME_UNIT;

	//==============================================================================
	/// 지을 FBX 의 꼴. (원본 tests/graphics3d/fbxfixture.mjs 의 createTestFbx 와 같은 모형)
	//==============================================================================
	pub(crate) struct TestFbxOptions {
		/// 단위 하나의 센티미터. (None 이면 적지 않는다)
		pub(crate) unit_scale_factor: Option<f64>,
		pub(crate) up: [f64; 3],
		pub(crate) front: [f64; 3],
		/// 파일에 넣을 그림. (None 이면 바깥 파일이다)
		pub(crate) image_bytes: Option<Vec<u8>>,
		pub(crate) image_relative_name: &'static str,
		pub(crate) has_mesh: bool,
	}

	impl Default for TestFbxOptions {
		//==============================================================================
		/// 센티미터, +Y 위, 바깥 그림.
		//==============================================================================
		fn default() -> TestFbxOptions {
			TestFbxOptions { unit_scale_factor: Some(1.0), up: [0.0, 1.0, 0.0], front: [0.0, 0.0, 1.0], image_bytes: None, image_relative_name: "textures\\pattern.png", has_mesh: true }
		}
	}

	//==============================================================================
	/// 그림 하나. (8 x 8 PNG, 위 절반 빨강, 아래 절반 파랑)
	//==============================================================================
	pub(crate) fn create_pattern_png() -> Vec<u8> {
		let image = image::RgbImage::from_fn(8, 8, |_, y| if y < 4 { image::Rgb([230, 20, 20]) } else { image::Rgb([20, 20, 230]) });
		let mut bytes = std::io::Cursor::new(Vec::new());
		image.write_to(&mut bytes, image::ImageFormat::Png).expect("PNG");
		bytes.into_inner()
	}

	//==============================================================================
	/// 벡터의 외적.
	//==============================================================================
	fn cross(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
		[left[1] * right[2] - left[2] * right[1], left[2] * right[0] - left[0] * right[2], left[0] * right[1] - left[1] * right[0]]
	}

	//==============================================================================
	/// 프로퍼티 인코딩: 32비트 정수.
	//==============================================================================
	fn property_integer(value: i32) -> Vec<u8> {
		let mut bytes = vec![b'I'];
		bytes.extend_from_slice(&value.to_le_bytes());
		bytes
	}

	//==============================================================================
	/// Properties70 의 칸.
	//==============================================================================
	fn property_record(name: &str, value_list: Vec<Vec<u8>>) -> TestNode {
		let mut property_bytes_list = vec![property_string(name), property_string(name), property_string(""), property_string("A")];
		property_bytes_list.extend(value_list);
		test_node("P", property_bytes_list, Vec::new())
	}

	//==============================================================================
	/// Properties70 의 벡터 칸.
	//==============================================================================
	fn vector_record(name: &str, vector: [f64; 3]) -> TestNode {
		property_record(name, vector.into_iter().map(property_double).collect())
	}

	//==============================================================================
	/// 상자 지오메트리. (면마다 네모 하나, 면의 UV 는 아래가 V 0)
	//==============================================================================
	fn box_node(id: i64, size: [f64; 3], material_index_list: &[i32], to_file: &dyn Fn([f64; 3]) -> [f64; 3], units_per_meter: f64) -> TestNode {
		let face_list = [([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]), ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0]), ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]), ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0])];
		let (mut position_list, mut normal_list, mut texture_coordinate_list, mut index_list) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
		for (face_index, (normal, right)) in face_list.into_iter().enumerate() {
			let up = cross(normal, right);
			for (corner_index, (horizontal, vertical)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
				let corner = [0, 1, 2].map(|axis| (normal[axis] + right[axis] * horizontal + up[axis] * vertical) * size[axis] / 2.0);
				position_list.extend(to_file(corner).map(|value| value * units_per_meter));
				normal_list.extend(to_file(normal));
				texture_coordinate_list.extend([(horizontal + 1.0) / 2.0, (vertical + 1.0) / 2.0]);
				let vertex_index = (face_index * 4 + corner_index) as i32;
				index_list.push(if corner_index == 3 { -vertex_index - 1 } else { vertex_index });
			}
		}
		let create_layer = |name: &str, mapping: &str, data_node: TestNode| test_node(name, vec![property_integer(0)], vec![string_node("MappingInformationType", mapping), string_node("ReferenceInformationType", "Direct"), data_node]);
		test_node("Geometry", vec![property_long(id), property_string("Box\u{0}\u{1}Geometry"), property_string("Mesh")], vec![
			test_node("Vertices", vec![property_double_array(&position_list, false)], Vec::new()),
			test_node("PolygonVertexIndex", vec![property_integer_array(&index_list)], Vec::new()),
			create_layer("LayerElementNormal", "ByPolygonVertex", test_node("Normals", vec![property_double_array(&normal_list, false)], Vec::new())),
			create_layer("LayerElementUV", "ByPolygonVertex", test_node("UV", vec![property_double_array(&texture_coordinate_list, false)], Vec::new())),
			create_layer("LayerElementMaterial", "ByPolygon", test_node("Materials", vec![property_integer_array(material_index_list)], Vec::new())),
		])
	}

	//==============================================================================
	/// 시험용 이진 FBX. (몸 상자와 팔 상자, 재질 셋, 클립 "Swing" 과 빈 스택)
	//==============================================================================
	pub(crate) fn create_test_fbx(options: TestFbxOptions) -> Vec<u8> {
		let units_per_meter = 100.0 / options.unit_scale_factor.unwrap_or(1.0);
		let (up, front, right) = (options.up, options.front, cross(options.up, options.front));
		let to_file = |vector: [f64; 3]| [0, 1, 2].map(|axis| right[axis] * vector[0] + up[axis] * vector[1] + front[axis] * vector[2]);
		let to_file_position = |vector: [f64; 3]| to_file(vector).map(|value| value * units_per_meter);
		let mut setting_record_list = Vec::new();
		for (name, axis) in [("UpAxis", up), ("FrontAxis", front), ("CoordAxis", right)] {
			let index = axis.iter().position(|value| *value != 0.0).expect("축");
			setting_record_list.push(property_record(name, vec![property_integer(index as i32)]));
			setting_record_list.push(property_record(&format!("{}Sign", name), vec![property_integer(axis[index] as i32)]));
		}
		if let Some(unit_scale_factor) = options.unit_scale_factor {
			setting_record_list.push(property_record("UnitScaleFactor", vec![property_double(unit_scale_factor)]));
		}
		let object_properties = |id: i64, name: &str, class_name: &str, sub_type: &str| vec![property_long(id), property_string(&format!("{}\u{0}\u{1}{}", name, class_name)), property_string(sub_type)];
		let create_model = |id: i64, name: &str, record_list: Vec<TestNode>| test_node("Model", object_properties(id, name, "Model", if options.has_mesh { "Mesh" } else { "Null" }), vec![test_node("Properties70", Vec::new(), record_list)]);
		let mut object_list = vec![
			create_model(201, "Body", vec![vector_record("Lcl Translation", to_file_position([0.0, 0.5, 0.0]))]),
			create_model(202, "Arm", vec![vector_record("Lcl Translation", to_file_position([0.3, 0.3, 0.0])), vector_record("GeometricTranslation", to_file_position([0.25, 0.0, 0.0]))]),
		];
		let mut connection_list = vec![connection_node("OO", 201, 0, None), connection_node("OO", 202, 201, None)];
		if options.has_mesh {
			object_list.push(box_node(101, [0.6, 1.0, 0.4], &[0, 1, 1, 1, 1, 1], &to_file, units_per_meter));
			object_list.push(box_node(102, [0.5, 0.2, 0.2], &[0; 6], &to_file, units_per_meter));
			for (id, name, color) in [(301, "Front", [1.0, 1.0, 1.0]), (302, "Side", [0.1, 0.8, 0.1]), (303, "Arm", [0.9, 0.8, 0.1])] {
				object_list.push(test_node("Material", object_properties(id, name, "Material", ""), vec![test_node("Properties70", Vec::new(), vec![vector_record("DiffuseColor", color)])]));
			}
			let name_nodes = |name: &str| vec![string_node(name, "C:\\work\\textures\\pattern.png"), string_node("RelativeFilename", options.image_relative_name)];
			object_list.push(test_node("Texture", object_properties(401, "Pattern", "Texture", ""), name_nodes("FileName")));
			let mut video_children = name_nodes("Filename");
			if let Some(image_bytes) = &options.image_bytes {
				let mut content_bytes = vec![b'R'];
				content_bytes.extend_from_slice(&(image_bytes.len() as u32).to_le_bytes());
				content_bytes.extend_from_slice(image_bytes);
				video_children.push(test_node("Content", vec![content_bytes], Vec::new()));
			}
			object_list.push(test_node("Video", object_properties(402, "Pattern", "Video", "Clip"), video_children));
			connection_list.extend([(101, 201), (102, 202), (301, 201), (302, 201), (303, 202), (402, 401)].map(|(source_id, target_id)| connection_node("OO", source_id, target_id, None)));
			connection_list.push(connection_node("OP", 401, 301, Some("DiffuseColor")));
		}
		for (id, name) in [(500, "Take 001"), (510, "Swing")] {
			object_list.push(test_node("AnimationStack", object_properties(id, name, "AnimStack", ""), Vec::new()));
			object_list.push(test_node("AnimationLayer", object_properties(id + 1, "Base", "AnimLayer", ""), Vec::new()));
			connection_list.push(connection_node("OO", id + 1, id, None));
		}
		object_list.push(test_node("AnimationCurveNode", object_properties(520, "R", "AnimCurveNode", ""), Vec::new()));
		connection_list.extend([connection_node("OO", 520, 511, None), connection_node("OP", 520, 202, Some("Lcl Rotation"))]);
		for (axis, degree) in to_file([0.0, 0.0, 90.0]).into_iter().enumerate() {
			let key_time_bytes: Vec<u8> = [0i64, FBX_TIME_UNIT as i64].iter().flat_map(|value| value.to_le_bytes()).collect();
			let key_value_bytes: Vec<u8> = [0.0f32, degree as f32].iter().flat_map(|value| value.to_le_bytes()).collect();
			object_list.push(test_node("AnimationCurve", object_properties(530 + axis as i64, "", "AnimCurve", ""), vec![
				test_node("KeyTime", vec![property_array(b'l', key_time_bytes, 2, false)], Vec::new()),
				test_node("KeyValueFloat", vec![property_array(b'f', key_value_bytes, 2, false)], Vec::new()),
			]));
			connection_list.push(connection_node("OP", 530 + axis as i64, 520, Some(["d|X", "d|Y", "d|Z"][axis])));
		}
		let mut file_bytes = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
		file_bytes.extend_from_slice(&7400u32.to_le_bytes());
		for top_node in [test_node("GlobalSettings", Vec::new(), vec![test_node("Properties70", Vec::new(), setting_record_list)]), test_node("Objects", Vec::new(), object_list), test_node("Connections", Vec::new(), connection_list)] {
			let encoded_top_node = encode_node(&top_node, file_bytes.len());
			file_bytes.extend_from_slice(&encoded_top_node);
		}
		file_bytes.extend_from_slice(&[0u8; 13 + 176]);
		file_bytes
	}

	//==============================================================================
	/// 꼴은 첫머리로 가른다. (원본 시험의 1)
	//==============================================================================
	#[test]
	fn format_is_read_from_the_head() {
		assert_eq!(read_scene_model_format(b"glTF\x02\x00\x00\x00"), Ok(SceneModelFormat::Glb));
		assert_eq!(read_scene_model_format(&create_test_fbx(TestFbxOptions::default())), Ok(SceneModelFormat::Fbx));
		let ascii_error = read_scene_model_format(b"; FBX 7.4.0 project file\n; ----\nFBXHeaderExtension:  {\n}\n").expect_err("글로 저장한 FBX");
		assert!(ascii_error.contains("이진(Binary) FBX"), "{}", ascii_error);
		assert!(read_scene_model_format(b"{}").is_err() && read_scene_model_format(b"").is_err());
	}

	//==============================================================================
	/// 위와 앞의 짝 스물넷이 모두 +Y 위, +Z 앞으로 돌고, 단위가 미터가 된다. (원본 시험의 2)
	//==============================================================================
	#[test]
	fn every_axis_pair_turns_to_y_up() {
		let axis_list: Vec<[f64; 3]> = (0..3).flat_map(|axis| [1.0, -1.0].map(|sign| [0, 1, 2].map(|index| if index == axis { sign } else { 0.0 }))).collect();
		let mut pair_count = 0;
		for up in &axis_list {
			for front in axis_list.iter().filter(|front| (0..3).all(|index| front[index] * up[index] == 0.0)) {
				let bytes = create_test_fbx(TestFbxOptions { up: *up, front: *front, unit_scale_factor: Some(2.54), ..TestFbxOptions::default() });
				let scene_data = read_scene_fbx(&bytes, "model.fbx").expect("FBX").scene_data;
				let root_node = &scene_data.node_list[scene_data.root_node_indices[0]];
				let [x, y, z] = root_node.rotation_euler_degrees;
				let matrix = Matrix4::create_rotation_from_quaternion(create_quaternion_from_fbx_euler(x, y, z));
				for (axis, expected) in [(up, [0.0, 1.0, 0.0]), (front, [0.0, 0.0, 1.0])] {
					let rotated = matrix.transform_point(axis[0], axis[1], axis[2]);
					for (value, expected_value) in [rotated.x, rotated.y, rotated.z].into_iter().zip(expected) {
						assert!((value - expected_value).abs() < 1e-6, "위 {:?} 앞 {:?}", up, front);
					}
				}
				assert!((root_node.scale[0] - 0.0254).abs() < 1e-9);
				pair_count += 1;
			}
		}
		assert_eq!(pair_count, 24);
	}

	//==============================================================================
	/// 채널이 없는 스택은 빼고, 바깥 텍스처를 찾을 자리와 알릴 글을 낸다.
	//==============================================================================
	#[test]
	fn missing_textures_list_their_places() {
		let mut fbx = read_scene_fbx(&create_test_fbx(TestFbxOptions::default()), "models/box.fbx").expect("FBX");
		assert_eq!(fbx.scene_data.animation_list.iter().map(|animation| animation.name.as_str()).collect::<Vec<&str>>(), ["Swing"]);
		assert_eq!(fbx.missing_texture_list.len(), 1);
		let missing_texture = fbx.missing_texture_list.remove(0);
		assert_eq!((missing_texture.name.as_str(), missing_texture.path_list.as_slice()), ("pattern.png", ["models/textures/pattern.png", "models/pattern.png"].map(String::from).as_slice()));
		assert!(write_scene_fbx_texture(&mut fbx.scene_data, &missing_texture, None).expect("알림").text.contains("models/textures/pattern.png, models/pattern.png"));
		assert!(write_scene_fbx_texture(&mut fbx.scene_data, &missing_texture, Some(Rc::new(vec![0; 18]))).expect("알림").text.contains("pattern.png"));
		assert!(create_fbx_material_json(&fbx.scene_data).1.is_empty());
		assert_eq!(write_scene_fbx_texture(&mut fbx.scene_data, &missing_texture, Some(Rc::new(create_pattern_png()))), None);
		let (material_json, image_bytes_list) = create_fbx_material_json(&fbx.scene_data);
		assert_eq!((image_bytes_list.len(), &material_json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"]), (1, &json!(0)));
		let absolute_fbx = read_scene_fbx(&create_test_fbx(TestFbxOptions { image_relative_name: "D:\\art\\pattern.png", ..TestFbxOptions::default() }), "box.fbx").expect("FBX");
		assert_eq!(absolute_fbx.missing_texture_list[0].path_list, ["pattern.png"], "다른 기계의 경로는 이름만 쓴다");
		let empty_fbx = read_scene_fbx(&create_test_fbx(TestFbxOptions { has_mesh: false, ..TestFbxOptions::default() }), "box.fbx").expect("FBX");
		assert!(empty_fbx.warning_list.len() == 1 && empty_fbx.warning_list[0].code == "noMesh");
	}

	#[test]
	fn parts_read_only_as_far_as_possible_are_named() {
		let reference: Value = serde_json::from_str(include_str!("../../tests/assets/fbxrig/reference.json")).unwrap();
		let warning_list = read_scene_fbx(include_bytes!("../../tests/assets/fbxrig/warning.fbx"), "model.fbx").unwrap().warning_list;
		let to_json = |warning: &SceneModelWarning3D| json!({ "code": warning.code, "nameList": warning.name_list, "pathList": warning.path_list, "text": warning.text });
		assert_eq!(json!(warning_list.iter().map(to_json).collect::<Vec<_>>()), reference["warnings"]);
		let warning_list = read_scene_fbx(include_bytes!("../../tests/assets/fbxrig/morph.fbx"), "model.fbx").unwrap().warning_list;
		assert_eq!(warning_list.iter().map(|warning| warning.to_string()).collect::<Vec<_>>(), ["블렌드 셰이프 \"Blink\" 의 사이 셰이프는 읽지 않는다. (마지막 셰이프만 쓴다)"]);
	}
}
