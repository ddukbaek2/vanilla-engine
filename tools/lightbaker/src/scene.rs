//==============================================================================
//! 구울 장면. (두 엔진의 LightBakeScene 이 쓰는 자료 JSON 을 읽는다)
//! - 자료의 꼴: { kind: "lightBakeScene", version: 1, isEnergyNormalized, settings, environment, lights, meshes, materials, objects, lightProbes }
//!   - settings: { texelsPerUnit 16, maximumSize 1024, padding 4, sampleCount 256, bounceCount 4, seed 1, isDenoised true, isDirectional true, probeSampleCount 4096 } (주지 않은 칸은 뒤의 값)
//!   - environment: { skyColor, groundColor } 나 { coefficients 27 수, rotation, exposure } 나 { file .hdr, rotation, exposure }
//!   - lights: { kind "directional", direction, color, bakeMode "mixed" | "baked", angularRadius } 나 { kind "point", position, color, range, decay, rangeExponent, wrap, direction?, innerConeAngle?, outerConeAngle?, radius, bakeMode }
//!   - meshes: { name, positions, normals, colors?, uvs?, uv1?, indices } 나 { name, file .glb }
//!   - materials: { baseColor, emissive, metallic, roughness, model "lit" | "lambert" | "unlit", isDoubleSided, baseColorTexture?, emissiveTexture? } (색은 선형)
//!   - objects: { name, mesh, matrix 16 수, material?, lightmapScale 1, receivesLightmap true, stitchesLightmapSeams true }
//!   - lightProbes: { minimum, maximum, spacing, blockedThreshold }
//! - 색 그림은 sRGB 로 보고 선형으로 푼다. 파일 이름은 자료 파일이 든 폴더에서의 자리다.
//==============================================================================
use crate::glb::read_glb_mesh;
use crate::math;
use crate::surface::{Environment, Light, LightKind, Surface, SurfaceMaterial, SurfaceModel, TextureImage};
use crate::unwrap::{unwrap_mesh, UnwrappedLayout};
use crate::vector::Vector;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use vanilla::{decode_glb_image, HdrImage, SphericalHarmonics, ToonGlbImage};

//==============================================================================
/// 굽기 설정.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakeSettings {
	/// 월드 1 마다의 텍셀 수.
	pub texels_per_unit: f32,
	/// 아틀라스 한 변의 상한.
	pub maximum_size: u32,
	/// 조각 사이의 텍셀.
	pub padding: u32,
	/// 텍셀마다의 표본.
	pub sample_count: u32,
	/// 튕기는 수.
	pub bounce_count: u32,
	/// 씨앗.
	pub seed: u32,
	/// 잡음을 거를지.
	pub is_denoised: bool,
	/// 방향 라이트맵을 낼지.
	pub is_directional: bool,
	/// 프로브마다의 표본.
	pub probe_sample_count: u32,
}

impl Default for BakeSettings {
	//==============================================================================
	/// 처음 값.
	//==============================================================================
	fn default() -> BakeSettings {
		BakeSettings { texels_per_unit: 16.0, maximum_size: 1024, padding: 4, sample_count: 256, bounce_count: 4, seed: 1, is_denoised: true, is_directional: true, probe_sample_count: 4096 }
	}
}

//==============================================================================
/// 모형 하나. (모형 좌표)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct SceneMesh {
	pub name: String,
	/// glTF 파일이면 그 파일 이름.
	pub file_name: Option<String>,
	pub positions: Vec<Vector>,
	pub normals: Vec<Vector>,
	/// 꼭짓점 색. (선형, 없으면 흰색)
	pub colors: Vec<Vector>,
	pub uvs: Vec<[f32; 2]>,
	/// 라이트맵 UV. (도구가 펼쳤으면 갈라진 꼭짓점마다)
	pub uv1: Vec<[f32; 2]>,
	pub indices: Vec<u32>,
	/// 세모마다의 재질. (glTF 파일의 모형만, 장면 재질 목록의 자리)
	pub material_indices: Vec<usize>,
	/// 도구가 펼쳤으면 갈라진 꼭짓점의 원래 번호.
	pub source_vertices: Option<Vec<u32>>,
	/// 도구가 펼쳤으면 온 네모의 텍셀 수와 그때의 밀도.
	pub layout: Option<MeshLayout>,
}

//==============================================================================
/// 도구가 펼친 모형의 온 네모.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct MeshLayout {
	pub width: u32,
	pub height: u32,
	/// 모형 길이 1 마다의 텍셀 수.
	pub density: f32,
}

//==============================================================================
/// 물체 하나.
//==============================================================================
#[derive(Clone, Debug)]
pub struct SceneObject {
	pub name: String,
	pub mesh_index: usize,
	/// 열 차례의 모형 행렬.
	pub matrix: [f64; 16],
	/// 재질. (없으면 glTF 의 것)
	pub material_index: Option<usize>,
	pub lightmap_scale: f32,
	pub receives_lightmap: bool,
	/// 매끈하게 이어진 면의 이음매를 맞출지. (stitch.rs)
	pub stitches_lightmap_seams: bool,
}

//==============================================================================
/// 구울 라이트 프로브의 격자.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ProbeGrid {
	pub minimum: [f64; 3],
	pub spacing: [f64; 3],
	pub counts: [usize; 3],
	pub blocked_threshold: f64,
}

impl ProbeGrid {
	//==============================================================================
	/// 프로브 수.
	//==============================================================================
	pub fn get_count(&self) -> usize {
		self.counts[0] * self.counts[1] * self.counts[2]
	}
}

//==============================================================================
/// 구울 장면.
//==============================================================================
pub struct BakeScene {
	pub settings: BakeSettings,
	pub environment: Environment,
	pub light_list: Vec<Light>,
	pub mesh_list: Vec<SceneMesh>,
	pub material_list: Vec<SurfaceMaterial>,
	pub object_list: Vec<SceneObject>,
	pub probe_grid: Option<ProbeGrid>,
}

//==============================================================================
/// 수의 배열 읽기.
//==============================================================================
fn read_numbers(value: &Value) -> Vec<f64> {
	value.as_array().map_or(Vec::new(), |values| values.iter().map(|value| value.as_f64().unwrap_or(0.0)).collect())
}

//==============================================================================
/// 수 셋 읽기. (없으면 fallback)
//==============================================================================
fn read_triple(value: &Value, fallback: [f64; 3]) -> [f64; 3] {
	let numbers = read_numbers(value);
	if numbers.len() == 3 { [numbers[0], numbers[1], numbers[2]] } else { fallback }
}

//==============================================================================
/// 수를 벡터 셋씩.
//==============================================================================
fn read_vectors(value: &Value) -> Vec<Vector> {
	read_numbers(value).chunks_exact(3).map(|numbers| Vector::from_array([numbers[0], numbers[1], numbers[2]])).collect()
}

//==============================================================================
/// 수를 둘씩.
//==============================================================================
fn read_pairs(value: &Value) -> Vec<[f32; 2]> {
	read_numbers(value).chunks_exact(2).map(|numbers| [numbers[0] as f32, numbers[1] as f32]).collect()
}

//==============================================================================
/// JPEG 의 색 프로필(APP2 의 ICC) 빼기. (JPEG 이 아니면 그대로)
/// - 두 엔진의 3D 텍스처는 박힌 프로필로 바꾸지 않은 값을 쓴다. 엔진의 데스크탑 해독기는 프로필이 있으면 바꾸므로, 빼고 주어야 화면과 같은 색이 튕기고 웹에서 구운 것과도 같다.
//==============================================================================
fn remove_color_profile(bytes: Vec<u8>) -> Vec<u8> {
	if !bytes.starts_with(&[0xFF, 0xD8]) {
		return bytes;
	}
	let mut result = bytes[..2].to_vec();
	let mut position = 2;
	// 화소가 시작하는 SOS(0xDA) 앞까지의 칸들. (표식 둘, 길이 둘, 몸)
	while position + 4 <= bytes.len() && bytes[position] == 0xFF && bytes[position + 1] != 0xDA {
		let end = position + 2 + u16::from_be_bytes([bytes[position + 2], bytes[position + 3]]) as usize;
		let Some(segment) = bytes.get(position..end) else {
			break;
		};
		if segment[1] != 0xE2 || !segment[4..].starts_with(b"ICC_PROFILE\0") {
			result.extend(segment);
		}
		position = end;
	}
	result.extend(&bytes[position..]);
	result
}

//==============================================================================
/// 색 그림 풀기. (sRGB 를 선형으로)
//==============================================================================
pub fn decode_color_image(bytes: Vec<u8>, name: &str) -> Result<Arc<TextureImage>, String> {
	let (width, height, pixels) = decode_glb_image(&ToonGlbImage { name: String::from(name), mime_type: String::new(), data: remove_color_profile(bytes) }).map_err(|error| format!("{} 을 풀지 못했다. ({})", name, error))?;
	let read_linear = |value: u8| {
		let value = value as f32 / 255.0;
		if value <= 0.04045 { value / 12.92 } else { math::pow((value + 0.055) / 1.055, 2.4) }
	};
	let linear_table: [f32; 256] = std::array::from_fn(|value| read_linear(value as u8));
	Ok(Arc::new(TextureImage { width, height, pixels: pixels.chunks_exact(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect(), linear_table }))
}

//==============================================================================
/// 재질의 튕길 몫. (Lit 은 유니티 URP 의 Meta 패스와 같이 확산에 거친 반사의 반을 더한다: 확산 + 반사 x 거칠기^2 x 0.5)
//==============================================================================
pub fn create_material(base_color: [f64; 3], emissive: [f64; 3], metallic: f64, roughness: f64, model: SurfaceModel, is_double_sided: bool) -> SurfaceMaterial {
	SurfaceMaterial { base_color: Vector::from_array(base_color), emissive: Vector::from_array(emissive), metallic: metallic as f32, roughness: roughness as f32, model, is_double_sided, base_color_texture: None, emissive_texture: None }
}

impl BakeScene {
	//==============================================================================
	/// 자료 읽기. (folder 는 자료 파일이 든 폴더)
	//==============================================================================
	pub fn read(json_text: &str, folder: &Path) -> Result<BakeScene, String> {
		BakeScene::read_with(json_text, &|file_name| std::fs::read(folder.join(file_name)).map_err(|error| format!("{} 을 읽지 못했다. ({})", file_name, error)))
	}

	//==============================================================================
	/// 자료 읽기. (read_file 은 자료에 적힌 이름의 파일을 준다)
	//==============================================================================
	pub fn read_with(json_text: &str, read_file: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<BakeScene, String> {
		let data: Value = serde_json::from_str(json_text).map_err(|error| format!("장면 자료가 JSON 이 아니다. ({})", error))?;
		if data["kind"].as_str() != Some("lightBakeScene") || data["version"].as_f64() != Some(1.0) {
			return Err(String::from("장면 자료의 꼴이 아니다. (kind \"lightBakeScene\", version 1)"));
		}
		let unit_scale = if data["isEnergyNormalized"].as_bool() == Some(true) { std::f32::consts::FRAC_1_PI } else { 1.0 };
		let settings = BakeScene::read_settings(&data["settings"]);

		// 재질.
		let mut material_list = Vec::new();
		for value in data["materials"].as_array().into_iter().flatten() {
			let model = match value["model"].as_str() {
				Some("lit") => {
					SurfaceModel::Lit
				}
				Some("unlit") => {
					SurfaceModel::Unlit
				}
				_ => {
					SurfaceModel::Lambert
				}
			};
			let mut material = create_material(read_triple(&value["baseColor"], [1.0; 3]), read_triple(&value["emissive"], [0.0; 3]), value["metallic"].as_f64().unwrap_or(0.0), value["roughness"].as_f64().unwrap_or(1.0), model, value["isDoubleSided"].as_bool() == Some(true));
			if let Some(file_name) = value["baseColorTexture"].as_str() {
				material.base_color_texture = Some(decode_color_image(read_file(file_name)?, file_name)?);
			}
			if let Some(file_name) = value["emissiveTexture"].as_str() {
				material.emissive_texture = Some(decode_color_image(read_file(file_name)?, file_name)?);
			}
			material_list.push(material);
		}

		// 모형.
		let mut mesh_list = Vec::new();
		for value in data["meshes"].as_array().into_iter().flatten() {
			let name = String::from(value["name"].as_str().unwrap_or(""));
			if let Some(file_name) = value["file"].as_str() {
				let mut mesh = read_glb_mesh(&read_file(file_name)?, &mut material_list).map_err(|error| format!("{}: {}", file_name, error))?;
				mesh.name = name;
				mesh.file_name = Some(String::from(file_name));
				mesh_list.push(mesh);
				continue;
			}
			let mesh = SceneMesh { name, file_name: None, positions: read_vectors(&value["positions"]), normals: read_vectors(&value["normals"]), colors: read_vectors(&value["colors"]), uvs: read_pairs(&value["uvs"]), uv1: read_pairs(&value["uv1"]), indices: read_numbers(&value["indices"]).into_iter().map(|index| index as u32).collect(), material_indices: Vec::new(), source_vertices: None, layout: None };
			if mesh.normals.len() != mesh.positions.len() || mesh.indices.iter().any(|index| *index as usize >= mesh.positions.len()) || mesh.indices.len() % 3 != 0 {
				return Err(format!("모형 {} 의 노멀이나 번호가 꼭짓점과 맞지 않는다.", mesh.name));
			}
			mesh_list.push(mesh);
		}

		// 물체.
		let mut object_list = Vec::new();
		for value in data["objects"].as_array().into_iter().flatten() {
			let name = String::from(value["name"].as_str().unwrap_or(""));
			let mesh_name = value["mesh"].as_str().unwrap_or("");
			let mesh_index = mesh_list.iter().position(|mesh: &SceneMesh| mesh.name == mesh_name).ok_or_else(|| format!("물체 {} 의 모형 {} 이 없다.", name, mesh_name))?;
			let numbers = read_numbers(&value["matrix"]);
			let matrix = <[f64; 16]>::try_from(numbers).map_err(|_| format!("물체 {} 의 행렬이 수 열여섯이 아니다.", name))?;
			let material_index = value["material"].as_f64().map(|index| index as usize);
			if material_index.is_some_and(|index| index >= material_list.len()) {
				return Err(format!("물체 {} 의 재질이 목록에 없다.", name));
			}
			object_list.push(SceneObject { name, mesh_index, matrix, material_index, lightmap_scale: value["lightmapScale"].as_f64().unwrap_or(1.0) as f32, receives_lightmap: value["receivesLightmap"].as_bool() != Some(false), stitches_lightmap_seams: value["stitchesLightmapSeams"].as_bool() != Some(false) });
		}

		let environment = BakeScene::read_environment(&data["environment"], unit_scale, read_file)?;
		let light_list = data["lights"].as_array().into_iter().flatten().filter_map(|value| BakeScene::read_light(value, unit_scale)).collect();
		let probe_grid = if data["lightProbes"].is_object() { Some(BakeScene::read_probe_grid(&data["lightProbes"])) } else { None };
		Ok(BakeScene { settings, environment, light_list, mesh_list, material_list, object_list, probe_grid })
	}

	//==============================================================================
	/// 설정 읽기.
	//==============================================================================
	fn read_settings(value: &Value) -> BakeSettings {
		let default = BakeSettings::default();
		let read_count = |name: &str, fallback: u32| value[name].as_f64().map_or(fallback, |number| number.max(0.0) as u32);
		BakeSettings {
			texels_per_unit: value["texelsPerUnit"].as_f64().map_or(default.texels_per_unit, |number| number.max(0.001) as f32),
			maximum_size: read_count("maximumSize", default.maximum_size).max(16),
			padding: read_count("padding", default.padding),
			sample_count: read_count("sampleCount", default.sample_count).max(1),
			bounce_count: read_count("bounceCount", default.bounce_count),
			seed: read_count("seed", default.seed),
			is_denoised: value["isDenoised"].as_bool().unwrap_or(default.is_denoised),
			is_directional: value["isDirectional"].as_bool().unwrap_or(default.is_directional),
			probe_sample_count: read_count("probeSampleCount", default.probe_sample_count).max(1),
		}
	}

	//==============================================================================
	/// 하늘 읽기.
	//==============================================================================
	fn read_environment(value: &Value, unit_scale: f32, read_file: impl Fn(&str) -> Result<Vec<u8>, String>) -> Result<Environment, String> {
		let rotation = value["rotation"].as_f64().unwrap_or(0.0);
		let exposure = value["exposure"].as_f64().unwrap_or(1.0);
		if let Some(file_name) = value["file"].as_str() {
			let image = HdrImage::decode(&read_file(file_name)?).map_err(|error| format!("{}: {}", file_name, error))?;
			return Ok(Environment::Image { width: image.get_width(), height: image.get_height(), pixels: image.get_data().chunks_exact(4).map(|pixel| Vector::new(pixel[0], pixel[1], pixel[2]) * exposure as f32).collect(), rotation: [libm::cos(rotation) as f32, libm::sin(rotation) as f32] });
		}
		let numbers = read_numbers(&value["coefficients"]);
		if numbers.len() == 27 {
			let mut harmonics = SphericalHarmonics::new();
			for (index, coefficient) in harmonics.get_coefficients_mut().iter_mut().enumerate() {
				*coefficient = std::array::from_fn(|channel| numbers[index * 3 + channel] * exposure);
			}
			return Ok(Environment::Harmonics { harmonics: Box::new(harmonics), rotation: [libm::cos(rotation), libm::sin(rotation)] });
		}
		Ok(Environment::Hemisphere { sky_color: Vector::from_array(read_triple(&value["skyColor"], [0.0; 3])) * unit_scale, ground_color: Vector::from_array(read_triple(&value["groundColor"], [0.0; 3])) * unit_scale })
	}

	//==============================================================================
	/// 빛 하나 읽기. (굽지 않는 빛이면 None)
	//==============================================================================
	fn read_light(value: &Value, unit_scale: f32) -> Option<Light> {
		let is_direct_baked = match value["bakeMode"].as_str() {
			Some("baked") => {
				true
			}
			Some("mixed") => {
				false
			}
			_ => {
				return None;
			}
		};
		let read_number = |name: &str, fallback: f64| value[name].as_f64().unwrap_or(fallback) as f32;
		let color = Vector::from_array(read_triple(&value["color"], [1.0; 3])) * unit_scale;
		let direction = value["direction"].as_array().map(|_| Vector::from_array(read_triple(&value["direction"], [0.0, -1.0, 0.0])).normalize());
		let kind = if value["kind"].as_str() == Some("directional") {
			LightKind::Directional { direction: direction.unwrap_or(Vector::new(0.0, -1.0, 0.0)), angular_radius: read_number("angularRadius", 0.0) }
		}
		else {
			let outer_cosine = math::cos(read_number("outerConeAngle", std::f64::consts::FRAC_PI_4));
			let inner_cosine = math::cos(read_number("innerConeAngle", 0.0).min(read_number("outerConeAngle", std::f64::consts::FRAC_PI_4)));
			let cone_scale = 1.0 / (inner_cosine - outer_cosine).max(0.001);
			LightKind::Point { position: Vector::from_array(read_triple(&value["position"], [0.0; 3])), range: read_number("range", 0.0).max(0.0), decay: read_number("decay", 2.0).max(0.0), range_exponent: read_number("rangeExponent", 4.0).max(0.0001), wrap: read_number("wrap", 0.0).max(0.0), radius: read_number("radius", 0.0).max(0.0), spot: direction.map(|direction| (direction, [cone_scale, -outer_cosine * cone_scale])) }
		};
		Some(Light { kind, color, is_direct_baked })
	}

	//==============================================================================
	/// 프로브 격자 읽기. (LightProbeGroup 의 생성과 같은 셈, 간격은 상자에 맞아떨어지게 조금 줄인다)
	//==============================================================================
	fn read_probe_grid(value: &Value) -> ProbeGrid {
		let first = read_triple(&value["minimum"], [0.0; 3]);
		let second = read_triple(&value["maximum"], first);
		let spacing = value["spacing"].as_f64().map_or_else(|| read_triple(&value["spacing"], [1.0; 3]), |spacing| [spacing; 3]);
		let extent: [f64; 3] = std::array::from_fn(|axis| (second[axis] - first[axis]).abs());
		let counts: [usize; 3] = std::array::from_fn(|axis| if extent[axis] > 0.0 { (extent[axis] / spacing[axis].max(0.0001) - 0.000001).ceil() as usize + 1 } else { 1 });
		ProbeGrid { minimum: std::array::from_fn(|axis| first[axis].min(second[axis])), spacing: std::array::from_fn(|axis| if counts[axis] > 1 { extent[axis] / (counts[axis] - 1) as f64 } else { 1.0 }), counts, blocked_threshold: value["blockedThreshold"].as_f64().unwrap_or(0.25) }
	}

	//==============================================================================
	/// 물체의 모형 단위를 월드로 옮기는 배. (넓이의 비의 제곱근)
	//==============================================================================
	pub fn read_object_scale(&self, object: &SceneObject) -> f32 {
		let mesh = &self.mesh_list[object.mesh_index];
		let read_area = |points: &[Vector]| mesh.indices.chunks_exact(3).map(|triangle| (points[triangle[1] as usize] - points[triangle[0] as usize]).cross(points[triangle[2] as usize] - points[triangle[0] as usize]).length() as f64).sum::<f64>();
		let world_positions: Vec<Vector> = mesh.positions.iter().map(|position| transform_point(&object.matrix, *position)).collect();
		let source_area = read_area(&mesh.positions);
		if source_area > 0.0 { (read_area(&world_positions) / source_area).sqrt() as f32 } else { 1.0 }
	}

	//==============================================================================
	/// 라이트맵 UV 가 없는 모형 펼치기. (라이트맵을 받는 물체가 쓰는 모형만)
	/// - 여백은 그 모형을 쓰는 물체 가운데 텍셀이 가장 성긴 것에서도 설정만큼 남게 한다.
	//==============================================================================
	pub fn unwrap_meshes(&mut self) -> Vec<String> {
		let mut message_list = Vec::new();
		for mesh_index in 0..self.mesh_list.len() {
			let density = self.object_list.iter().filter(|object| object.mesh_index == mesh_index && object.receives_lightmap).map(|object| self.read_object_scale(object) * object.lightmap_scale * self.settings.texels_per_unit).fold(f32::INFINITY, f32::min);
			let mesh = &self.mesh_list[mesh_index];
			if density == f32::INFINITY || !mesh.uv1.is_empty() || mesh.indices.is_empty() {
				continue;
			}
			let UnwrappedLayout { source_vertices, uv1, indices, width, height, chart_count } = unwrap_mesh(&mesh.positions, &mesh.normals, &mesh.indices, density, self.settings.padding);
			message_list.push(format!("모형 {}: 라이트맵 UV 를 펼쳤다. (조각 {} 개, {} x {} 텍셀, 꼭짓점 {} → {})", mesh.name, chart_count, width, height, mesh.positions.len(), source_vertices.len()));
			let mesh = &mut self.mesh_list[mesh_index];
			let gather = |values: &[Vector]| -> Vec<Vector> { if values.is_empty() { Vec::new() } else { source_vertices.iter().map(|index| values[*index as usize]).collect() } };
			mesh.positions = gather(&mesh.positions);
			mesh.normals = gather(&mesh.normals);
			mesh.colors = gather(&mesh.colors);
			if !mesh.uvs.is_empty() {
				mesh.uvs = source_vertices.iter().map(|index| mesh.uvs[*index as usize]).collect();
			}
			mesh.uv1 = uv1;
			mesh.indices = indices;
			mesh.source_vertices = Some(source_vertices);
			mesh.layout = Some(MeshLayout { width, height, density });
		}
		message_list
	}

	//==============================================================================
	/// 물체를 월드의 면으로 펴기. (세모의 앞면은 반시계, 거울에 비친 행렬이면 감기를 뒤집는다)
	//==============================================================================
	pub fn create_surface(&self) -> Surface {
		let mut surface = Surface::new(self.material_list.clone(), self.light_list.clone(), self.environment.clone());
		for (object_index, object) in self.object_list.iter().enumerate() {
			let mesh = &self.mesh_list[object.mesh_index];
			let positions: Vec<Vector> = mesh.positions.iter().map(|position| transform_point(&object.matrix, *position)).collect();
			let normals: Vec<Vector> = mesh.normals.iter().map(|normal| transform_normal(&object.matrix, *normal)).collect();
			let is_mirrored = read_determinant(&object.matrix) < 0.0;
			for (triangle_index, triangle) in mesh.indices.chunks_exact(3).enumerate() {
				let corner_list = if is_mirrored { [0, 2, 1] } else { [0, 1, 2] }.map(|corner| triangle[corner] as usize);
				let material_index = object.material_index.or(mesh.material_indices.get(triangle_index).copied()).unwrap_or(usize::MAX);
				surface.add_triangle(corner_list.map(|corner| positions[corner]), corner_list.map(|corner| normals[corner]), corner_list.map(|corner| mesh.colors.get(corner).copied().unwrap_or(Vector::new(1.0, 1.0, 1.0))), corner_list.map(|corner| mesh.uvs.get(corner).copied().unwrap_or([0.0; 2])), corner_list.map(|corner| mesh.uv1.get(corner).copied().unwrap_or([0.0; 2])), material_index, object_index);
			}
		}
		surface.build();
		surface
	}
}

//==============================================================================
/// 자리 옮기기. (열 차례의 행렬)
//==============================================================================
pub fn transform_point(matrix: &[f64; 16], point: Vector) -> Vector {
	let point = point.to_array().map(|value| value as f64);
	Vector::from_array(std::array::from_fn(|axis| matrix[axis] * point[0] + matrix[4 + axis] * point[1] + matrix[8 + axis] * point[2] + matrix[12 + axis]))
}

//==============================================================================
/// 왼쪽 위 3 x 3 의 행렬식.
//==============================================================================
pub fn read_determinant(matrix: &[f64; 16]) -> f64 {
	matrix[0] * (matrix[5] * matrix[10] - matrix[9] * matrix[6]) - matrix[4] * (matrix[1] * matrix[10] - matrix[9] * matrix[2]) + matrix[8] * (matrix[1] * matrix[6] - matrix[5] * matrix[2])
}

//==============================================================================
/// 노멀 옮기기. (딸림 행렬의 전치라서 역의 전치와 같은 쪽이고, 거울이면 행렬식의 부호로 뒤집는다)
//==============================================================================
pub fn transform_normal(matrix: &[f64; 16], normal: Vector) -> Vector {
	let normal = normal.to_array().map(|value| value as f64);
	let adjugate = [
		[matrix[5] * matrix[10] - matrix[6] * matrix[9], matrix[6] * matrix[8] - matrix[4] * matrix[10], matrix[4] * matrix[9] - matrix[5] * matrix[8]],
		[matrix[2] * matrix[9] - matrix[1] * matrix[10], matrix[0] * matrix[10] - matrix[2] * matrix[8], matrix[1] * matrix[8] - matrix[0] * matrix[9]],
		[matrix[1] * matrix[6] - matrix[2] * matrix[5], matrix[2] * matrix[4] - matrix[0] * matrix[6], matrix[0] * matrix[5] - matrix[1] * matrix[4]],
	];
	let sign = if read_determinant(matrix) < 0.0 { -1.0 } else { 1.0 };
	Vector::from_array(std::array::from_fn(|axis| sign * (adjugate[0][axis] * normal[0] + adjugate[1][axis] * normal[1] + adjugate[2][axis] * normal[2]))).normalize()
}
