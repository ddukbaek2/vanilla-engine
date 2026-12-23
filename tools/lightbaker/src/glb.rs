//==============================================================================
//! glTF 파일(.glb)에서 정적 모형 읽기와 라이트맵 UV 를 넣어 다시 쓰기.
//! - 장면의 노드를 차례로 걸으며 뼈대와 모프가 없는 세모 프리미티브를 모두 한 모형으로 합친다. (자리와 노멀은 노드의 행렬까지 건 파일 좌표)
//!   두 번째 UV(TEXCOORD_1)는 모든 프리미티브가 가졌을 때만 라이트맵 UV 로 쓴다. 그때는 파일 안의 모든 모형이 0 ~ 1 의 자리를 나눠 가진 것이어야 한다. (블렌더의 Lightmap Pack 을 모두 골라 한 번에 한 것)
//! - 다시 쓰기는 노드마다 모형을 새로 짓고 갈라진 꼭짓점대로 모든 어트리뷰트를 옮긴 뒤 TEXCOORD_1 을 더한다. 재질, 그림, 노드, 애니메이션은 그대로 둔다. 두 엔진의 GLB 읽기와 SkinnedModel 이 그대로 읽는다.
//!   앞의 꼭짓점 자료는 지우지 않아 파일이 조금 커진다.
//! - 성긴(sparse) 자리와 바깥 파일 버퍼, KHR_draco_mesh_compression 은 읽지 않는다.
//==============================================================================
use crate::scene::{create_material, decode_color_image, read_determinant, transform_normal, transform_point, SceneMesh};
use crate::surface::{SurfaceMaterial, SurfaceModel};
use crate::vector::Vector;
use serde_json::{json, Value};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
const GLB_MAGIC: u32 = 0x4654_6C67;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BINARY_CHUNK: u32 = 0x004E_4942;

/// 합친 모형 가운데 한 프리미티브의 자리.
struct PrimitivePart {
	node_index: usize,
	primitive: Value,
	/// 합친 꼭짓점과 세모 가운데 첫 번호.
	first_vertex: usize,
	vertex_count: usize,
	first_index: usize,
	index_count: usize,
	is_mirrored: bool,
}

/// 읽은 파일.
struct GlbFile {
	json: Value,
	binary: Vec<u8>,
}

//==============================================================================
/// 32 비트 수 읽기.
//==============================================================================
fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
	bytes.get(offset..offset + 4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).ok_or_else(|| String::from("파일이 잘렸다."))
}

//==============================================================================
/// 두 덩어리로 나누기.
//==============================================================================
fn read_chunks(bytes: &[u8]) -> Result<GlbFile, String> {
	if read_u32(bytes, 0)? != GLB_MAGIC || read_u32(bytes, 4)? != 2 {
		return Err(String::from("glTF 2.0 의 .glb 가 아니다."));
	}
	let mut offset = 12;
	let mut json = Value::Null;
	let mut binary = Vec::new();
	while offset + 8 <= bytes.len() {
		let byte_count = read_u32(bytes, offset)? as usize;
		let kind = read_u32(bytes, offset + 4)?;
		let chunk = bytes.get(offset + 8..offset + 8 + byte_count).ok_or("덩어리가 잘렸다.")?;
		if kind == JSON_CHUNK {
			json = serde_json::from_slice(chunk).map_err(|error| format!("JSON 을 읽지 못했다. ({})", error))?;
		}
		else if kind == BINARY_CHUNK {
			binary = chunk.to_vec();
		}
		offset += 8 + byte_count;
	}
	if json.is_null() {
		return Err(String::from("JSON 덩어리가 없다."));
	}
	Ok(GlbFile { json, binary })
}

impl GlbFile {
	//==============================================================================
	/// 액세서의 원소마다의 바이트. (원소의 바이트 묶음, 성분 형, 성분 수)
	//==============================================================================
	fn read_elements(&self, accessor_index: usize) -> Result<(Vec<Vec<u8>>, u64, usize), String> {
		let accessor = &self.json["accessors"][accessor_index];
		if !accessor["sparse"].is_null() {
			return Err(String::from("성긴(sparse) 액세서는 읽지 않는다."));
		}
		let component_type = accessor["componentType"].as_u64().ok_or("액세서의 성분 형이 없다.")?;
		let component_byte_count = match component_type {
			5120 | 5121 => {
				1
			}
			5122 | 5123 => {
				2
			}
			5125 | 5126 => {
				4
			}
			_ => {
				return Err(format!("모르는 성분 형이다. ({})", component_type));
			}
		};
		let component_count = match accessor["type"].as_str() {
			Some("SCALAR") => {
				1
			}
			Some("VEC2") => {
				2
			}
			Some("VEC3") => {
				3
			}
			Some("VEC4") => {
				4
			}
			_ => {
				return Err(String::from("모르는 액세서 꼴이다."));
			}
		};
		let count = accessor["count"].as_u64().unwrap_or(0) as usize;
		let view_index = accessor["bufferView"].as_u64().ok_or("버퍼 뷰가 없는 액세서다.")? as usize;
		let view = &self.json["bufferViews"][view_index];
		if view["buffer"].as_u64().unwrap_or(0) != 0 || !self.json["buffers"][0]["uri"].is_null() {
			return Err(String::from("바깥 파일 버퍼는 읽지 않는다."));
		}
		let element_byte_count = component_byte_count * component_count;
		let stride = view["byteStride"].as_u64().map_or(element_byte_count, |stride| stride as usize);
		let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
		let element_list = (0..count).map(|index| self.binary.get(start + index * stride..start + index * stride + element_byte_count).map(|bytes| bytes.to_vec()).ok_or_else(|| String::from("버퍼가 잘렸다."))).collect::<Result<Vec<Vec<u8>>, String>>()?;
		Ok((element_list, component_type, component_count))
	}

	//==============================================================================
	/// 액세서를 실수로. (정규화한 정수는 0 ~ 1 이나 -1 ~ 1 로)
	//==============================================================================
	fn read_floats(&self, accessor_index: usize) -> Result<Vec<Vec<f32>>, String> {
		let (element_list, component_type, component_count) = self.read_elements(accessor_index)?;
		let is_normalized = self.json["accessors"][accessor_index]["normalized"].as_bool() == Some(true);
		let read_component = |bytes: &[u8]| -> f32 {
			let (value, maximum) = match component_type {
				5120 => {
					(bytes[0] as i8 as f32, 127.0)
				}
				5121 => {
					(bytes[0] as f32, 255.0)
				}
				5122 => {
					(i16::from_le_bytes([bytes[0], bytes[1]]) as f32, 32767.0)
				}
				5123 => {
					(u16::from_le_bytes([bytes[0], bytes[1]]) as f32, 65535.0)
				}
				5125 => {
					(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32, u32::MAX as f32)
				}
				_ => {
					return f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
				}
			};
			if is_normalized { (value / maximum).max(-1.0) } else { value }
		};
		Ok(element_list.iter().map(|bytes| bytes.chunks_exact(bytes.len() / component_count).map(read_component).collect()).collect())
	}

	//==============================================================================
	/// 꼭짓점 번호 읽기. (번호가 없으면 차례대로)
	//==============================================================================
	fn read_indices(&self, primitive: &Value, vertex_count: usize) -> Result<Vec<u32>, String> {
		let Some(accessor_index) = primitive["indices"].as_u64() else {
			return Ok((0..vertex_count as u32).collect());
		};
		let (element_list, component_type, _) = self.read_elements(accessor_index as usize)?;
		Ok(element_list.iter().map(|bytes| match component_type {
			5121 => {
				bytes[0] as u32
			}
			5123 => {
				u16::from_le_bytes([bytes[0], bytes[1]]) as u32
			}
			_ => {
				u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
			}
		}).collect())
	}

	//==============================================================================
	/// 노드 자신의 행렬. (열 차례)
	//==============================================================================
	fn read_local_matrix(node: &Value) -> [f64; 16] {
		let read_numbers = |name: &str| -> Option<Vec<f64>> { node[name].as_array().map(|values| values.iter().map(|value| value.as_f64().unwrap_or(0.0)).collect()) };
		if let Some(matrix) = read_numbers("matrix").and_then(|numbers| <[f64; 16]>::try_from(numbers).ok()) {
			return matrix;
		}
		let translation = read_numbers("translation").unwrap_or(vec![0.0; 3]);
		let rotation = read_numbers("rotation").unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
		let scale = read_numbers("scale").unwrap_or(vec![1.0; 3]);
		let (x, y, z, w) = (rotation[0], rotation[1], rotation[2], rotation[3]);
		[
			(1.0 - 2.0 * (y * y + z * z)) * scale[0], 2.0 * (x * y + z * w) * scale[0], 2.0 * (x * z - y * w) * scale[0], 0.0,
			2.0 * (x * y - z * w) * scale[1], (1.0 - 2.0 * (x * x + z * z)) * scale[1], 2.0 * (y * z + x * w) * scale[1], 0.0,
			2.0 * (x * z + y * w) * scale[2], 2.0 * (y * z - x * w) * scale[2], (1.0 - 2.0 * (x * x + y * y)) * scale[2], 0.0,
			translation[0], translation[1], translation[2], 1.0,
		]
	}

	//==============================================================================
	/// 장면의 노드를 걸으며 모형이 든 노드와 그 행렬 모으기.
	//==============================================================================
	fn collect_nodes(&self) -> Vec<(usize, [f64; 16])> {
		let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
		let scene = &self.json["scenes"][self.json["scene"].as_u64().unwrap_or(0) as usize];
		let mut pending_list: Vec<(usize, [f64; 16])> = scene["nodes"].as_array().into_iter().flatten().filter_map(|node| node.as_u64()).map(|node| (node as usize, identity)).collect();
		pending_list.reverse();
		let mut node_list = Vec::new();
		while let Some((node_index, parent)) = pending_list.pop() {
			if node_list.len() > 100_000 {
				break;
			}
			let node = &self.json["nodes"][node_index];
			let local = GlbFile::read_local_matrix(node);
			let matrix: [f64; 16] = std::array::from_fn(|index| (0..4).map(|step| parent[step * 4 + index % 4] * local[index / 4 * 4 + step]).sum());
			if node["mesh"].is_u64() && node["skin"].is_null() {
				node_list.push((node_index, matrix));
			}
			let mut children: Vec<(usize, [f64; 16])> = node["children"].as_array().into_iter().flatten().filter_map(|child| child.as_u64()).map(|child| (child as usize, matrix)).collect();
			children.reverse();
			pending_list.extend(children);
		}
		node_list
	}

	//==============================================================================
	/// 정적 프리미티브를 한 모형으로 합치기.
	//==============================================================================
	fn combine(&self) -> Result<(SceneMesh, Vec<PrimitivePart>), String> {
		let mut mesh = SceneMesh::default();
		let mut part_list = Vec::new();
		let mut has_uv1 = true;
		for (node_index, matrix) in self.collect_nodes() {
			let is_mirrored = read_determinant(&matrix) < 0.0;
			let mesh_index = self.json["nodes"][node_index]["mesh"].as_u64().unwrap_or(0) as usize;
			for primitive in self.json["meshes"][mesh_index]["primitives"].as_array().into_iter().flatten() {
				if primitive["mode"].as_u64().unwrap_or(4) != 4 || !primitive["targets"].is_null() || !primitive["attributes"]["JOINTS_0"].is_null() {
					continue;
				}
				let read_attribute = |name: &str| -> Result<Option<Vec<Vec<f32>>>, String> { primitive["attributes"][name].as_u64().map(|index| self.read_floats(index as usize)).transpose() };
				let positions = read_attribute("POSITION")?.ok_or("POSITION 이 없는 프리미티브다.")?;
				let vertex_count = positions.len();
				let indices = self.read_indices(primitive, vertex_count)?;
				if indices.len() % 3 != 0 || indices.iter().any(|index| *index as usize >= vertex_count) {
					return Err(String::from("꼭짓점 번호가 맞지 않는다."));
				}
				let source_positions: Vec<Vector> = positions.iter().map(|value| Vector::new(value[0], value[1], value[2])).collect();
				let source_normals: Vec<Vector> = match read_attribute("NORMAL")? {
					Some(normals) => {
						normals.iter().map(|value| Vector::new(value[0], value[1], value[2])).collect()
					}
					None => {
						// 노멀이 없으면 면의 것을 모은다. (glTF 2.0: 면마다 평평하게, 이어진 꼭짓점은 평균)
						let mut normals = vec![Vector::ZERO; vertex_count];
						for triangle in indices.chunks_exact(3) {
							let corner = |index: usize| source_positions[triangle[index] as usize];
							let normal = (corner(1) - corner(0)).cross(corner(2) - corner(0));
							for index in triangle {
								normals[*index as usize] += normal;
							}
						}
						normals.into_iter().map(|normal| normal.normalize()).collect()
					}
				};
				let first_vertex = mesh.positions.len();
				let first_index = mesh.indices.len();
				mesh.positions.extend(source_positions.iter().map(|position| transform_point(&matrix, *position)));
				mesh.normals.extend(source_normals.iter().map(|normal| transform_normal(&matrix, *normal)));
				let colors = read_attribute("COLOR_0")?;
				mesh.colors.extend((0..vertex_count).map(|index| colors.as_ref().map_or(Vector::new(1.0, 1.0, 1.0), |colors| Vector::new(colors[index][0], colors[index][1], colors[index][2]))));
				let uvs = read_attribute("TEXCOORD_0")?;
				mesh.uvs.extend((0..vertex_count).map(|index| uvs.as_ref().map_or([0.0; 2], |uvs| [uvs[index][0], uvs[index][1]])));
				match read_attribute("TEXCOORD_1")? {
					Some(uv1) => {
						mesh.uv1.extend(uv1.iter().map(|value| [value[0], value[1]]));
					}
					None => {
						has_uv1 = false;
					}
				}
				// 거울에 비친 노드의 세모는 감기를 뒤집어 앞면을 맞춘다.
				mesh.indices.extend(indices.chunks_exact(3).flat_map(|triangle| if is_mirrored { [triangle[0], triangle[2], triangle[1]] } else { [triangle[0], triangle[1], triangle[2]] }).map(|index| index + first_vertex as u32));
				part_list.push(PrimitivePart { node_index, primitive: primitive.clone(), first_vertex, vertex_count, first_index, index_count: indices.len(), is_mirrored });
			}
		}
		if !has_uv1 {
			mesh.uv1.clear();
		}
		if mesh.indices.is_empty() {
			return Err(String::from("정적 세모가 없다."));
		}
		Ok((mesh, part_list))
	}

	//==============================================================================
	/// 재질 하나 읽기.
	//==============================================================================
	fn read_material(&self, material: &Value) -> Result<SurfaceMaterial, String> {
		let pbr = &material["pbrMetallicRoughness"];
		let read_triple = |value: &Value, fallback: f64| -> [f64; 3] { std::array::from_fn(|index| value[index].as_f64().unwrap_or(fallback)) };
		let emissive_strength = material["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64().unwrap_or(1.0);
		let is_unlit = !material["extensions"]["KHR_materials_unlit"].is_null();
		let mut result = create_material(read_triple(&pbr["baseColorFactor"], 1.0), read_triple(&material["emissiveFactor"], 0.0).map(|value| value * emissive_strength), pbr["metallicFactor"].as_f64().unwrap_or(1.0), pbr["roughnessFactor"].as_f64().unwrap_or(1.0), if is_unlit { SurfaceModel::Unlit } else { SurfaceModel::Lit }, material["doubleSided"].as_bool() == Some(true));
		// 금속 그림이 있으면 금속 몫을 알 수 없어 비금속으로 본다. (인자 1 은 그림에 곱하라는 뜻이다)
		if !pbr["metallicRoughnessTexture"].is_null() {
			result.metallic = 0.0;
		}
		let read_texture = |info: &Value| -> Result<Option<std::sync::Arc<crate::surface::TextureImage>>, String> {
			let Some(texture_index) = info["index"].as_u64() else {
				return Ok(None);
			};
			let Some(image_index) = self.json["textures"][texture_index as usize]["source"].as_u64() else {
				return Ok(None);
			};
			let Some(view_index) = self.json["images"][image_index as usize]["bufferView"].as_u64() else {
				return Ok(None);
			};
			let view = &self.json["bufferViews"][view_index as usize];
			let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
			let bytes = self.binary.get(start..start + view["byteLength"].as_u64().unwrap_or(0) as usize).ok_or("그림이 잘렸다.")?;
			decode_color_image(bytes.to_vec(), &format!("그림 {}", image_index)).map(Some)
		};
		result.base_color_texture = read_texture(&pbr["baseColorTexture"])?;
		result.emissive_texture = read_texture(&material["emissiveTexture"])?;
		Ok(result)
	}
}

//==============================================================================
/// .glb 의 정적 모형 읽기. (재질은 장면 목록 뒤에 넣고 세모마다 그 자리를 적는다)
//==============================================================================
pub fn read_glb_mesh(bytes: &[u8], material_list: &mut Vec<SurfaceMaterial>) -> Result<SceneMesh, String> {
	let file = read_chunks(bytes)?;
	let (mut mesh, part_list) = file.combine()?;
	let first_material = material_list.len();
	for material in file.json["materials"].as_array().into_iter().flatten() {
		material_list.push(file.read_material(material)?);
	}
	for part in &part_list {
		let material_index = part.primitive["material"].as_u64().map_or(usize::MAX, |index| first_material + index as usize);
		mesh.material_indices.extend(std::iter::repeat_n(material_index, part.index_count / 3));
	}
	Ok(mesh)
}

//==============================================================================
/// 펼친 라이트맵 UV 를 넣은 .glb 쓰기. (mesh 는 read_glb_mesh 의 모형을 펼친 것)
//==============================================================================
pub fn write_glb_mesh(bytes: &[u8], mesh: &SceneMesh) -> Result<Vec<u8>, String> {
	let GlbFile { json, binary } = read_chunks(bytes)?;
	let file = GlbFile { json, binary };
	let (_, part_list) = file.combine()?;
	let source_vertices = mesh.source_vertices.as_ref().ok_or("펼친 모형이 아니다.")?;
	let mut json = file.json.clone();
	let mut binary = file.binary.clone();
	let mut add_accessor = |json: &mut Value, bytes: &[u8], template: Value| -> usize {
		while binary.len() % 4 != 0 {
			binary.push(0);
		}
		let view_index = json["bufferViews"].as_array().map_or(0, |views| views.len());
		json["bufferViews"].as_array_mut().expect("버퍼 뷰 목록").push(json!({ "buffer": 0, "byteOffset": binary.len(), "byteLength": bytes.len() }));
		binary.extend_from_slice(bytes);
		let mut accessor = template;
		accessor["bufferView"] = json!(view_index);
		json["accessors"].as_array_mut().expect("액세서 목록").push(accessor);
		json["accessors"].as_array().map_or(0, |accessors| accessors.len()) - 1
	};
	let mut last_node = usize::MAX;
	for part in &part_list {
		if part.node_index != last_node {
			// 같은 모형을 쓰는 노드도 라이트맵 자리가 다르니 노드마다 새 모형을 둔다.
			last_node = part.node_index;
			let mesh_index = json["nodes"][part.node_index]["mesh"].as_u64().unwrap_or(0) as usize;
			let mut node_mesh = json["meshes"][mesh_index].clone();
			node_mesh["primitives"] = json!([]);
			let new_index = json["meshes"].as_array().map_or(0, |meshes| meshes.len());
			json["meshes"].as_array_mut().ok_or("모형 목록이 없다.")?.push(node_mesh);
			json["nodes"][part.node_index]["mesh"] = json!(new_index);
		}
		// 이 프리미티브의 세모가 쓰는 새 꼭짓점. (나온 차례)
		let mut vertex_list: Vec<u32> = Vec::new();
		let mut local_table = std::collections::HashMap::new();
		let mut local_indices: Vec<u32> = mesh.indices[part.first_index..part.first_index + part.index_count].iter().map(|index| *local_table.entry(*index).or_insert_with(|| {
			vertex_list.push(*index);
			vertex_list.len() as u32 - 1
		})).collect();
		if part.is_mirrored {
			for triangle in local_indices.chunks_exact_mut(3) {
				triangle.swap(1, 2);
			}
		}
		let source_list: Vec<usize> = vertex_list.iter().map(|index| source_vertices[*index as usize] as usize - part.first_vertex).collect();
		if source_list.iter().any(|index| *index >= part.vertex_count) {
			return Err(String::from("펼친 꼭짓점이 프리미티브 밖이다."));
		}
		let mut primitive = part.primitive.clone();
		let mut attributes = json!({});
		for (name, accessor_index) in part.primitive["attributes"].as_object().into_iter().flatten() {
			let accessor_index = accessor_index.as_u64().unwrap_or(0) as usize;
			let (element_list, component_type, component_count) = file.read_elements(accessor_index)?;
			// 꼭짓점 어트리뷰트의 원소는 4 바이트에 맞춘다. (glTF 2.0 의 3.6.2.4)
			let element_byte_count = element_list.first().map_or(0, |bytes| bytes.len());
			let padding = (4 - element_byte_count % 4) % 4;
			let bytes: Vec<u8> = source_list.iter().flat_map(|index| element_list[*index].iter().copied().chain(std::iter::repeat_n(0, padding))).collect();
			let mut template = file.json["accessors"][accessor_index].clone();
			template["count"] = json!(source_list.len());
			template.as_object_mut().expect("액세서").remove("byteOffset");
			let new_index = add_accessor(&mut json, &bytes, template);
			if padding > 0 {
				let view_index = json["accessors"][new_index]["bufferView"].as_u64().unwrap_or(0) as usize;
				json["bufferViews"][view_index]["byteStride"] = json!(element_byte_count + padding);
			}
			let _ = (component_type, component_count);
			attributes[name] = json!(new_index);
		}
		let write_pairs = |read_pair: &dyn Fn(usize) -> [f32; 2]| -> Vec<u8> { (0..source_list.len()).flat_map(|index| read_pair(index)).flat_map(|value| value.to_le_bytes()).collect() };
		let pair_template = json!({ "componentType": 5126, "count": source_list.len(), "type": "VEC2" });
		if attributes["TEXCOORD_0"].is_null() {
			// 두 번째 UV 는 첫 UV 가 있어야 둘 수 있다. (glTF 2.0: TEXCOORD_n 의 번호는 0 부터 이어진다)
			let bytes = write_pairs(&|_| [0.0; 2]);
			attributes["TEXCOORD_0"] = json!(add_accessor(&mut json, &bytes, pair_template.clone()));
		}
		let bytes = write_pairs(&|index| mesh.uv1[vertex_list[index] as usize]);
		attributes["TEXCOORD_1"] = json!(add_accessor(&mut json, &bytes, pair_template));
		primitive["attributes"] = attributes;
		let index_bytes: Vec<u8> = local_indices.iter().flat_map(|index| index.to_le_bytes()).collect();
		primitive["indices"] = json!(add_accessor(&mut json, &index_bytes, json!({ "componentType": 5125, "count": local_indices.len(), "type": "SCALAR" })));
		let mesh_index = json["nodes"][part.node_index]["mesh"].as_u64().unwrap_or(0) as usize;
		json["meshes"][mesh_index]["primitives"].as_array_mut().ok_or("프리미티브 목록이 없다.")?.push(primitive);
	}
	while binary.len() % 4 != 0 {
		binary.push(0);
	}
	json["buffers"][0]["byteLength"] = json!(binary.len());
	let mut json_bytes = json.to_string().into_bytes();
	while json_bytes.len() % 4 != 0 {
		json_bytes.push(b' ');
	}
	let mut output = Vec::with_capacity(28 + json_bytes.len() + binary.len());
	output.extend(GLB_MAGIC.to_le_bytes());
	output.extend(2u32.to_le_bytes());
	output.extend(((28 + json_bytes.len() + binary.len()) as u32).to_le_bytes());
	output.extend((json_bytes.len() as u32).to_le_bytes());
	output.extend(JSON_CHUNK.to_le_bytes());
	output.extend(json_bytes);
	output.extend((binary.len() as u32).to_le_bytes());
	output.extend(BINARY_CHUNK.to_le_bytes());
	output.extend(binary);
	Ok(output)
}
