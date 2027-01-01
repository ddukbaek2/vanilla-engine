//==============================================================================
//! 씬의 물체를 구울 장면으로 옮기기. (안쪽용, Scene3D::create_light_bake_scene 이 부른다, 원본 src/graphics3d/scene3dlightbake.js 와 같은 차례)
//! - 도형과 뼈대 없는 .glb 모형은 라이트맵을 받는다. 뼈대나 모프가 있는 모형(기본 자세로), FBX 와 다른 곳의 주소로 적은 모형, 지형은 빛을 막고 튕기기만 한다. (도구가 두 번째 UV 를 넣은 파일을 새로 쓰지 못하거나 라이트맵을 받지 않는 것)
//==============================================================================

//==============================================================================
// 포함 모듈 목록.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::graphics3d::lightbakescene::{LightBakeObjectOptions, LightBakeScene};
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
use crate::graphics3d::scene3ddocument::{is_absolute_path, join_scene_path, read_given};
use crate::graphics3d::scene3dfoliage::read_model_vertices;
use crate::graphics3d::scene3dsettings::create_scene_geometry;
use crate::graphics3d::sceneerror3d::create_scene_error;
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::terraindata::TerrainData;
use crate::graphics3d::toon::meshbuilder::{MeshBuilder, ToonGeometry, ToonMeshArrays, ToonPartOptions};
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;
use serde_json::Value;
use std::collections::HashSet;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 지형을 굽기용 세모로 옮길 때 한 변의 칸 수의 상한. (그림자와 튕긴 빛에는 이만하면 된다)
const TERRAIN_CELL_LIMIT: usize = 128;
/// 지형의 바탕색. (레이어 그림은 GPU 에 있어 되읽지 않는다)
const TERRAIN_BASE_COLOR: [f64; 3] = [0.5; 3];

//==============================================================================
/// 구울 물체.
//==============================================================================
pub(crate) struct SceneLightBakeEntry<'a> {
	/// 구울 때의 이름.
	pub(crate) lightmap_name: &'a str,
	pub(crate) name: &'a str,
	pub(crate) data: &'a Value,
	pub(crate) matrix: &'a Matrix4,
	pub(crate) draw_options: ToonDrawOptions<'a>,
	/// 기본 자세의 모형. (모형이 아니면 None)
	pub(crate) model: Option<&'a SkinnedModel>,
	/// 지형 자료. (지형이 아니면 None)
	pub(crate) terrain_data: Option<&'a TerrainData>,
}

//==============================================================================
/// 파일의 확장자가 고른 것인지. (대소문자를 가리지 않는다)
//==============================================================================
fn has_extension(file: &str, extension_list: &[&str]) -> bool {
	let lowercase_file = file.to_lowercase();
	extension_list.iter().any(|extension| lowercase_file.ends_with(extension))
}

//==============================================================================
/// 자리와 세모에서 매끈한 노멀 짓기. (넓은 세모가 더 크게 든다)
//==============================================================================
fn create_smooth_normals(positions: &[f64], indices: &[u32]) -> Vec<f64> {
	let mut normals = vec![0.0; positions.len()];
	for triangle in indices.chunks_exact(3) {
		let [first, second, third]: [usize; 3] = std::array::from_fn(|corner| triangle[corner] as usize * 3);
		let first_edge: [f64; 3] = std::array::from_fn(|axis| positions[second + axis] - positions[first + axis]);
		let second_edge: [f64; 3] = std::array::from_fn(|axis| positions[third + axis] - positions[first + axis]);
		let normal: [f64; 3] = std::array::from_fn(|axis| {
			let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
			first_edge[next] * second_edge[last] - first_edge[last] * second_edge[next]
		});
		for vertex in [first, second, third] {
			for axis in 0..3 {
				normals[vertex + axis] += normal[axis];
			}
		}
	}
	normals
}

//==============================================================================
/// 도형 하나의 모형 배열.
//==============================================================================
fn create_arrays(geometry: &ToonGeometry) -> ToonMeshArrays {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..Default::default() });
	builder.read_arrays()
}

//==============================================================================
/// 자리와 세모의 모형 배열. (노멀은 매끈하게 짓는다)
//==============================================================================
fn create_surface_arrays(positions: Vec<f64>, indices: Vec<u32>) -> ToonMeshArrays {
	let normals = create_smooth_normals(&positions, &indices);
	create_arrays(&ToonGeometry { positions, normals, indices, uvs: Vec::new(), uvs1: Vec::new() })
}

//==============================================================================
/// 지형의 윗면. (칸을 솎고, 구멍 난 칸은 뺀다)
//==============================================================================
fn create_terrain_arrays(terrain_data: &TerrainData) -> ToonMeshArrays {
	let cell_count = terrain_data.get_resolution() - 1;
	let step = cell_count.div_ceil(TERRAIN_CELL_LIMIT).max(1);
	let line_list: Vec<usize> = (0..cell_count).step_by(step).chain([cell_count]).collect();
	let mut positions = Vec::with_capacity(line_list.len() * line_list.len() * 3);
	for &row in &line_list {
		for &column in &line_list {
			positions.extend([column as f64 * terrain_data.get_cell_width(), terrain_data.get_height(column, row), row as f64 * terrain_data.get_cell_depth()]);
		}
	}
	let is_hole = |first_column: usize, first_row: usize| {
		terrain_data.get_holes().is_some_and(|holes| {
			(first_row..(first_row + step).min(cell_count)).all(|row| (first_column..(first_column + step).min(cell_count)).all(|column| holes[row * cell_count + column] != 0))
		})
	};
	let line_count = line_list.len();
	let mut indices = Vec::new();
	for row in 0..line_count - 1 {
		for column in 0..line_count - 1 {
			if is_hole(line_list[column], line_list[row]) {
				continue;
			}
			let corner = (row * line_count + column) as u32;
			let below = corner + line_count as u32;
			indices.extend([corner, below, corner + 1, corner + 1, below, below + 1]);
		}
	}
	create_surface_arrays(positions, indices)
}

//==============================================================================
/// 씬의 재질에서 굽는 도구가 읽을 그림의 자리. (.png 와 .jpg, 다른 꼴이나 다른 곳의 주소면 None)
//==============================================================================
fn read_texture_file(material: Option<&Value>, name: &str) -> Option<String> {
	let value = read_given(material?, name)?;
	let file = value.as_str().or_else(|| value.get("file").and_then(Value::as_str))?;
	(has_extension(file, &[".png", ".jpg", ".jpeg"]) && !is_absolute_path(file)).then(|| join_scene_path("", file))
}

//==============================================================================
/// 모형 파일의 색을 모두 이어받는 재질인지. (바운스에 드는 바탕색, 빛남, 불투명도를 하나도 덮지 않은 것)
//==============================================================================
fn is_color_followed(material: Option<&Value>) -> bool {
	material.is_some_and(|material| material["isMaterialFollowed"].as_bool() == Some(true) && ["baseColorFactor", "baseColorTexture", "emissiveFactor", "emissiveTexture", "opacity"].iter().all(|name| read_given(material, name).is_none()))
}

//==============================================================================
/// 뼈대도 모프도 없는 모형인지. (굽는 도구가 읽는 것, 뼈대 없는 메시에는 엔진이 제 노드 하나에 매인 스킨을 붙인다)
//==============================================================================
fn is_static_model(model: &SkinnedModel) -> bool {
	let skin_list = model.get_skin_list();
	model.get_drawable_list().iter().all(|drawable| {
		let joint_node_indices = &skin_list[drawable.skin_index].joint_node_indices;
		joint_node_indices.len() == 1 && Some(joint_node_indices[0]) == drawable.node_index && drawable.morph_target_list.is_empty()
	})
}

//==============================================================================
/// 구울 장면 짓기.
///
/// # 인자
/// - `entry_list`: 구울 물체.
/// - `materials`: 씬의 재질.
///
/// # 돌려줌
/// 물체를 넣은 장면. (빛과 설정은 Scene3D 가 넣는다) 구울 때의 이름이 겹치면 Err.
//==============================================================================
pub(crate) fn create_scene_light_bake(entry_list: &[SceneLightBakeEntry], materials: &[Value]) -> Result<LightBakeScene, String> {
	let mut bake_scene = LightBakeScene::new();
	let mut name_set: HashSet<&str> = HashSet::new();
	let mut model_file_set: HashSet<&str> = HashSet::new();
	for entry in entry_list {
		let (lightmap_name, data, matrix) = (entry.lightmap_name, entry.data, entry.matrix);
		if !name_set.insert(lightmap_name) {
			return Err(create_scene_error("lightmapNameRepeated", format!("Scene3D: 구울 때의 이름 \"{}\" 이(가) 겹친다. (물체 {}, 다시 구우려면 lightmapName 을 지우거나 다르게 적는다)", lightmap_name, entry.name), &[lightmap_name, entry.name], &[]));
		}
		let light_baking = data.get("lightBaking");
		let read_flag = |name: &str| light_baking.and_then(|light_baking| light_baking.get(name)).and_then(Value::as_bool).unwrap_or(true);
		let bake_options = LightBakeObjectOptions {
			lightmap_scale: light_baking.and_then(|light_baking| light_baking.get("lightmapScale")).and_then(Value::as_f64).unwrap_or(1.0),
			receives_lightmap: read_flag("receivesLightmap"), stitches_lightmap_seams: read_flag("stitchesLightmapSeams"), ..Default::default()
		};
		let draw_options = ToonDrawOptions { is_lightmap_static: true, world_offset: None, ..entry.draw_options };
		if let Some(terrain_data) = entry.terrain_data {
			let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: TERRAIN_BASE_COLOR, ..Default::default() });
			bake_scene.add_mesh(lightmap_name, &create_terrain_arrays(terrain_data));
			bake_scene.add_object(lightmap_name, lightmap_name, matrix, &ToonDrawOptions { mesh_material: Some(&material), ..draw_options }, LightBakeObjectOptions { receives_lightmap: false, ..bake_options });
			continue;
		}
		let material_name = read_given(data, "material").and_then(Value::as_str);
		let material_data = material_name.and_then(|material_name| materials.iter().find(|material| material["name"].as_str() == Some(material_name)));
		let textured_options = LightBakeObjectOptions { base_color_texture_file: read_texture_file(material_data, "baseColorTexture"), emissive_texture_file: read_texture_file(material_data, "emissiveTexture"), ..bake_options.clone() };
		let Some(model) = entry.model else {
			bake_scene.add_mesh(lightmap_name, &create_arrays(&create_scene_geometry(&data["mesh"])));
			bake_scene.add_object(lightmap_name, lightmap_name, matrix, &draw_options, textured_options);
			continue;
		};
		let model_file = data["model"].as_str().unwrap_or("");
		if has_extension(model_file, &[".glb", ".vrm"]) && !is_absolute_path(model_file) && is_static_model(model) {
			// 재질을 바꾸지 않았거나 툰으로 바꿨거나 색을 덮지 않고 이어받으면 파일의 재질과 그림을 그대로 쓴다. (툰은 모형 파일의 바탕색을 이어받는다)
			if model_file_set.insert(model_file) {
				bake_scene.add_mesh_file(model_file, &join_scene_path("", model_file));
			}
			if material_name.is_some() && draw_options.mesh_material.is_some() && !is_color_followed(material_data) {
				bake_scene.add_object(lightmap_name, model_file, matrix, &draw_options, textured_options);
			}
			else {
				bake_scene.add_object(lightmap_name, model_file, matrix, &ToonDrawOptions { mesh_material: None, ..draw_options }, bake_options);
			}
			continue;
		}
		let (positions, indices) = read_model_vertices(model);
		bake_scene.add_mesh(lightmap_name, &create_surface_arrays(positions.into_iter().map(f64::from).collect(), indices));
		let drawable_material = model.get_drawable_list().first().filter(|_| draw_options.mesh_material.is_none() && draw_options.material.is_none()).map(|drawable| drawable.material.as_ref() as _);
		bake_scene.add_object(lightmap_name, lightmap_name, matrix, &ToonDrawOptions { mesh_material: draw_options.mesh_material.or(drawable_material), ..draw_options }, LightBakeObjectOptions { receives_lightmap: false, ..bake_options });
	}
	Ok(bake_scene)
}
