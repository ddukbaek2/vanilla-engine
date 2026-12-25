//==============================================================================
//! 구울 장면. (원본 graphics3d/lightbakescene.js, 정적 물체와 빛을 모아 굽는 도구 tools/lightbaker 의 들어가는 자료 JSON 을 쓴다)
//! - 물체는 그리기 꼴의 is_lightmap_static 을 켠 것만 든다. (유니티의 Contribute GI) 들지 않은 물체는 빛을 막지도 튕기지도 않는다.
//! - 모형은 MeshBuilder::read_arrays 의 배열이나 glTF 파일(.glb)이다. 두 번째 UV 가 없으면 도구가 펼친다.
//! - 재질은 MeshMaterial::read_light_bake_material 의 값이다. (LitMaterial 은 바탕색, 금속, 거칠기, 빛남) 툰은 바탕색을 그대로 튕긴다. 텍스처는 GPU 에서 되읽지 않으니 파일 이름으로 준다. (LightBakeObjectOptions)
//! - 매끈하게 이어진 면을 라이트맵 UV 조각 둘이 나눠 가진 모서리는 도구가 밝기를 맞춘다. 물체마다 LightBakeObjectOptions 의 stitches_lightmap_seams 로 끈다. (유니티의 Stitch Seams)
//! - 빛은 LightEnvironment 에서 읽는다. LightBakeMode::Realtime 인 빛은 굽지 않는다. 환경맵은 구면 조화 함수로 옮기고, 또렷한 하늘을 구우려면 .hdr 파일 이름을 준다. (set_environment_file)
//! - 빛의 단위는 장면 빛과 같다. 빛 꼴이 ÷π(is_energy_normalized)면 set_energy_normalized 를 켠다.
//! - 자료의 파일 이름은 자료 파일이 든 폴더에서의 자리다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::colorspace::{read_engine_color_space, ColorSpace};
use crate::graphics3d::lightenvironment::{LightBakeMode, LightEnvironment};
use crate::graphics3d::materialbase::CullMode;
use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, VERTEX_FLOAT_COUNT};
use crate::graphics3d::toon::toonrenderer::{read_draw_cull_mode, ToonDrawOptions};
use serde_json::{json, Value};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 자료(JSON)의 꼴 이름과 판.
const LIGHT_BAKE_SCENE_KIND: &str = "lightBakeScene";
const LIGHT_BAKE_SCENE_VERSION: u32 = 1;

//==============================================================================
/// 재질이 굽기에서 빛을 다루는 꼴. (원본 readLightBakeMaterial 의 model)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LightBakeModel {
	/// 바탕색을 그대로 튕긴다. (툰, 처음 값)
	#[default]
	Lambert,
	/// 금속과 거칠기로 튕길 몫을 셈한다. (LitMaterial, 유니티 URP 의 Meta 패스와 같은 셈)
	Lit,
	/// 튕기지 않고 빛남만 낸다. (UnlitMaterial)
	Unlit,
}

impl LightBakeModel {
	//==============================================================================
	/// 자료에 적는 이름.
	//==============================================================================
	fn get_name(self) -> &'static str {
		match self {
			LightBakeModel::Lambert => {
				"lambert"
			}
			LightBakeModel::Lit => {
				"lit"
			}
			LightBakeModel::Unlit => {
				"unlit"
			}
		}
	}
}

//==============================================================================
/// 굽는 재질 값. (MeshMaterial::read_light_bake_material)
///
/// # 예제
/// 그리는 재질에서 굽는 값 읽기
/// ```rust
/// use vanilla::{LitMaterial, LitMaterialOptions, MeshMaterial};
///
/// let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 0.0, roughness_factor: 0.5, ..LitMaterialOptions::default() });
/// let bake_material = material.read_light_bake_material();
/// assert_eq!((bake_material.metallic, bake_material.roughness), (0.0, 0.5));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightBakeMaterial {
	/// 바탕색. (선형)
	pub base_color: [f64; 3],
	/// 빛남. (선형)
	pub emissive: [f64; 3],
	/// 금속. (0 ~ 1)
	pub metallic: f64,
	/// 거칠기. (0 ~ 1)
	pub roughness: f64,
	/// 빛을 다루는 꼴.
	pub model: LightBakeModel,
}

impl Default for LightBakeMaterial {
	//==============================================================================
	/// 처음 값. (흰 바탕색을 그대로 튕기는 면)
	//==============================================================================
	fn default() -> LightBakeMaterial {
		LightBakeMaterial { base_color: [1.0; 3], emissive: [0.0; 3], metallic: 0.0, roughness: 1.0, model: LightBakeModel::Lambert }
	}
}

//==============================================================================
/// 물체 하나의 굽기에만 쓰는 값. (원본은 add_object 의 꼴에 함께 담는다)
///
/// # 예제
/// 라이트맵 자리는 받지 않고 빛을 막고 튕기기만 하는 물체
/// ```rust
/// use vanilla::LightBakeObjectOptions;
///
/// let options = LightBakeObjectOptions { receives_lightmap: false, ..LightBakeObjectOptions::default() };
/// assert_eq!(options.lightmap_scale, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct LightBakeObjectOptions {
	/// 텍셀 수의 배. (처음 1)
	pub lightmap_scale: f64,
	/// 라이트맵 자리를 받을지. (거짓이면 막고 튕기기만 한다, 처음 참)
	pub receives_lightmap: bool,
	/// 매끈하게 이어진 면을 UV 조각 둘이 나눠 가진 모서리의 밝기를 맞출지. (유니티의 Stitch Seams, 처음 참)
	pub stitches_lightmap_seams: bool,
	/// 뒷면도 면인지. (None 이면 재질의 면 버리기를 끈 것)
	pub is_double_sided: Option<bool>,
	/// 바탕색 그림 파일. (없으면 None)
	pub base_color_texture_file: Option<String>,
	/// 빛남 그림 파일. (없으면 None)
	pub emissive_texture_file: Option<String>,
}

impl Default for LightBakeObjectOptions {
	//==============================================================================
	/// 처음 값.
	//==============================================================================
	fn default() -> LightBakeObjectOptions {
		LightBakeObjectOptions { lightmap_scale: 1.0, receives_lightmap: true, stitches_lightmap_seams: true, is_double_sided: None, base_color_texture_file: None, emissive_texture_file: None }
	}
}

//==============================================================================
/// 빛의 크기. (0 은 또렷한 그림자)
///
/// # 예제
/// 해와 등의 그림자 가장자리를 부드럽게 굽기
/// ```rust
/// use vanilla::{LightBakeLightOptions, LightBakeScene, LightEnvironment};
///
/// let mut scene = LightBakeScene::new();
/// scene.set_light_environment(&LightEnvironment::new(), LightBakeLightOptions { sun_angular_radius: 0.02, point_light_radius: 0.1 });
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightBakeLightOptions {
	/// 해의 반각. (라디안)
	pub sun_angular_radius: f64,
	/// 점광의 반지름.
	pub point_light_radius: f64,
}

//==============================================================================
/// 굽기 설정. (칸이 None 이면 도구의 처음 값)
///
/// # 예제
/// 빠르게 미리 보는 굽기 설정
/// ```rust
/// use vanilla::{LightBakeScene, LightBakeSettings};
///
/// let mut scene = LightBakeScene::new();
/// scene.set_settings(LightBakeSettings { texels_per_unit: Some(8.0), sample_count: Some(32), bounce_count: Some(2), ..LightBakeSettings::default() });
/// assert!(scene.to_json_text().contains("\"sampleCount\":32"));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightBakeSettings {
	/// 월드 1 마다의 텍셀 수. (도구의 처음 값 16)
	pub texels_per_unit: Option<f64>,
	/// 아틀라스 한 변의 상한. (1024)
	pub maximum_size: Option<u32>,
	/// 조각 사이의 텍셀. (4)
	pub padding: Option<u32>,
	/// 텍셀마다의 표본. (256)
	pub sample_count: Option<u32>,
	/// 튕기는 수. (4)
	pub bounce_count: Option<u32>,
	/// 씨앗. (1)
	pub seed: Option<u32>,
	/// 잡음을 거를지. (참)
	pub is_denoised: Option<bool>,
	/// 방향 라이트맵을 낼지. (참)
	pub is_directional: Option<bool>,
	/// 프로브마다의 표본. (4096)
	pub probe_sample_count: Option<u32>,
}

//==============================================================================
/// 구울 라이트 프로브의 격자. (LightProbeGroupOptions 의 같은 이름 칸과 같은 뜻)
///
/// # 예제
/// 방 하나에 간격 2 로 프로브 놓기
/// ```rust
/// use vanilla::{LightBakeProbeOptions, LightBakeScene};
///
/// let mut scene = LightBakeScene::new();
/// scene.set_light_probes(Some(LightBakeProbeOptions { minimum: [-4.0, 0.5, -4.0], maximum: [4.0, 2.5, 4.0], spacing: [2.0; 3], ..LightBakeProbeOptions::default() }));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightBakeProbeOptions {
	/// 격자 상자의 한 구석. (월드)
	pub minimum: [f64; 3],
	/// 격자 상자의 맞은편 구석.
	pub maximum: [f64; 3],
	/// 축마다의 간격.
	pub spacing: [f64; 3],
	/// 막힌 것으로 보는 뒷면의 몫. (처음 0.25)
	pub blocked_threshold: f64,
}

impl Default for LightBakeProbeOptions {
	//==============================================================================
	/// 처음 값. (한 변 1 의 상자에 간격 1)
	//==============================================================================
	fn default() -> LightBakeProbeOptions {
		LightBakeProbeOptions { minimum: [0.0; 3], maximum: [1.0; 3], spacing: [1.0; 3], blocked_threshold: 0.25 }
	}
}

//==============================================================================
/// 구울 장면. (원본 LightBakeScene)
///
/// # 예제
/// 바닥 하나와 등 하나를 구울 자료 쓰기
/// ```
/// use vanilla::{create_box_geometry, LightBakeLightOptions, LightBakeMode, LightBakeObjectOptions, LightBakeScene, LightBakeSettings, LightEnvironment, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPointLight};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(4.0, 0.2, 4.0), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// let mut light_environment = LightEnvironment::new();
/// light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 2.0, 0.0], intensity: 2.0, bake_mode: LightBakeMode::Baked, ..ToonPointLight::default() }]);
/// let mut scene = LightBakeScene::new();
/// scene.add_mesh("floor", &builder.read_arrays());
/// scene.add_object("floor", "floor", &Matrix4::create_identity(), &ToonDrawOptions { is_lightmap_static: true, ..ToonDrawOptions::default() }, LightBakeObjectOptions::default());
/// scene.set_light_environment(&light_environment, LightBakeLightOptions::default());
/// scene.set_settings(LightBakeSettings { texels_per_unit: Some(16.0), sample_count: Some(256), bounce_count: Some(4), ..LightBakeSettings::default() });
/// let json_text = scene.to_json_text();
/// assert!(json_text.contains("\"bakeMode\":\"baked\""));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct LightBakeScene {
	mesh_list: Vec<Value>,
	material_list: Vec<Value>,
	object_list: Vec<Value>,
	light_list: Vec<Value>,
	environment: Value,
	settings: LightBakeSettings,
	light_probes: Option<LightBakeProbeOptions>,
	is_energy_normalized: bool,
}

impl Default for LightBakeScene {
	//==============================================================================
	/// 빈 장면.
	//==============================================================================
	fn default() -> LightBakeScene {
		LightBakeScene::new()
	}
}

impl LightBakeScene {
	//==============================================================================
	/// 생성. (빈 장면, 하늘은 검다)
	///
	/// # 돌려줌
	/// 구울 장면.
	//==============================================================================
	pub fn new() -> LightBakeScene {
		LightBakeScene { mesh_list: Vec::new(), material_list: Vec::new(), object_list: Vec::new(), light_list: Vec::new(), environment: json!({ "skyColor": [0.0, 0.0, 0.0], "groundColor": [0.0, 0.0, 0.0] }), settings: LightBakeSettings::default(), light_probes: None, is_energy_normalized: false }
	}

	//==============================================================================
	/// 모형 넣기. (물체 여럿이 같은 이름을 나눠 쓴다)
	///
	/// # 인자
	/// - `name`: 모형 이름. (구운 뒤 LightmapBake::read_mesh_arrays 에 준다)
	/// - `arrays`: MeshBuilder::read_arrays 의 꼴. (꼭짓점 색은 엔진의 색 공간대로 선형으로 푼다)
	//==============================================================================
	pub fn add_mesh(&mut self, name: &str, arrays: &ToonMeshArrays) {
		let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
		let is_linear = read_engine_color_space() == ColorSpace::Linear;
		let read_linear = |value: f32| -> f32 {
			let value = value.max(0.0);
			if !is_linear {
				value.powf(2.2)
			}
			else if value <= 0.04045 {
				value / 12.92
			}
			else {
				((value + 0.055) / 1.055).powf(2.4)
			}
		};
		let vertices = arrays.vertex_data.chunks_exact(VERTEX_FLOAT_COUNT);
		let positions: Vec<f32> = vertices.clone().flat_map(|vertex| vertex[0..3].iter().copied()).collect();
		let normals: Vec<f32> = vertices.clone().flat_map(|vertex| vertex[3..6].iter().copied()).collect();
		let colors: Vec<f32> = vertices.flat_map(|vertex| vertex[6..9].iter().map(|value| read_linear(*value))).collect();
		let mut mesh = json!({ "name": name, "positions": positions, "normals": normals, "colors": colors });
		if arrays.uv_data.len() >= vertex_count * 2 {
			mesh["uvs"] = json!(arrays.uv_data[..vertex_count * 2]);
		}
		if arrays.uv1_data.len() >= vertex_count * 2 {
			mesh["uv1"] = json!(arrays.uv1_data[..vertex_count * 2]);
		}
		mesh["indices"] = json!(arrays.index_data);
		self.mesh_list.push(mesh);
	}

	//==============================================================================
	/// glTF 파일을 모형으로 넣기. (도구가 파일에서 모형과 재질과 텍스처를 읽는다, 파일의 정적 노드를 모두 합친 것이 모형 하나다)
	///
	/// # 인자
	/// - `name`: 모형 이름.
	/// - `file_name`: .glb 파일. (자료 파일의 폴더에서의 자리)
	//==============================================================================
	pub fn add_mesh_file(&mut self, name: &str, file_name: &str) {
		self.mesh_list.push(json!({ "name": name, "file": file_name }));
	}

	//==============================================================================
	/// 물체 넣기. (is_lightmap_static 이 참인 것만 든다)
	///
	/// # 인자
	/// - `name`: 물체 이름. (구운 뒤 LightmapBake::read_draw_options 에 준다, 물체마다 다르게)
	/// - `mesh_name`: add_mesh 나 add_mesh_file 의 이름.
	/// - `model_matrix`: 모형 행렬. (월드)
	/// - `draw_options`: 그리기 꼴. (is_lightmap_static, mesh_material, world_offset 을 읽는다)
	/// - `options`: 굽기에만 쓰는 값.
	///
	/// # 돌려줌
	/// 들었으면 true.
	//==============================================================================
	pub fn add_object(&mut self, name: &str, mesh_name: &str, model_matrix: &Matrix4, draw_options: &ToonDrawOptions, options: LightBakeObjectOptions) -> bool {
		if !draw_options.is_lightmap_static {
			return false;
		}
		let mut elements = model_matrix.read_elements();
		if let Some(world_offset) = draw_options.world_offset {
			for axis in 0..3 {
				elements[12 + axis] += world_offset[axis];
			}
		}
		let is_file_mesh = self.mesh_list.iter().any(|mesh| mesh["name"].as_str() == Some(mesh_name) && !mesh["file"].is_null());
		let mut object = json!({ "name": name, "mesh": mesh_name, "matrix": elements });
		if !is_file_mesh || draw_options.mesh_material.is_some() {
			object["material"] = json!(self.add_material(draw_options, &options));
		}
		object["lightmapScale"] = json!(options.lightmap_scale);
		object["receivesLightmap"] = json!(options.receives_lightmap);
		object["stitchesLightmapSeams"] = json!(options.stitches_lightmap_seams);
		self.object_list.push(object);
		true
	}

	//==============================================================================
	/// 재질의 굽는 값 넣기. (재질 목록의 자리, 재질이 없으면 바탕색을 그대로 튕긴다)
	//==============================================================================
	fn add_material(&mut self, draw_options: &ToonDrawOptions, options: &LightBakeObjectOptions) -> usize {
		let bake_material = draw_options.mesh_material.map_or(LightBakeMaterial::default(), |mesh_material| mesh_material.read_light_bake_material());
		let is_double_sided = options.is_double_sided.unwrap_or_else(|| read_draw_cull_mode(draw_options) == CullMode::Off);
		let mut description = json!({
			"baseColor": bake_material.base_color,
			"emissive": bake_material.emissive,
			"metallic": bake_material.metallic,
			"roughness": bake_material.roughness,
			"model": bake_material.model.get_name(),
			"isDoubleSided": is_double_sided,
		});
		if let Some(file_name) = &options.base_color_texture_file {
			description["baseColorTexture"] = json!(file_name);
		}
		if let Some(file_name) = &options.emissive_texture_file {
			description["emissiveTexture"] = json!(file_name);
		}
		if let Some(index) = self.material_list.iter().position(|material| *material == description) {
			return index;
		}
		self.material_list.push(description);
		self.material_list.len() - 1
	}

	//==============================================================================
	/// 장면 빛 읽기. (해, 채움 빛, 점광과 스포트라이트, 하늘과 땅 반구나 환경맵, 앞서 읽은 빛은 지운다)
	///
	/// # 인자
	/// - `light_environment`: 장면 빛.
	/// - `options`: 빛의 크기.
	//==============================================================================
	pub fn set_light_environment(&mut self, light_environment: &LightEnvironment, options: LightBakeLightOptions) {
		self.light_list.clear();
		let (fill_direction, fill_color) = light_environment.get_fill_light();
		let directional_list = [
			(light_environment.get_sun_direction(), light_environment.get_sun_color(), light_environment.get_sun_bake_mode(), options.sun_angular_radius),
			(fill_direction, fill_color, light_environment.get_fill_bake_mode(), 0.0),
		];
		for (direction, color, bake_mode, angular_radius) in directional_list {
			if bake_mode != LightBakeMode::Realtime && color.iter().any(|value| *value != 0.0) {
				self.light_list.push(json!({ "kind": "directional", "direction": direction, "color": color, "bakeMode": bake_mode.get_name(), "angularRadius": angular_radius }));
			}
		}
		for point_light in light_environment.get_point_lights().iter().filter(|point_light| point_light.bake_mode != LightBakeMode::Realtime) {
			let mut light = json!({
				"kind": "point",
				"position": point_light.position,
				"color": point_light.color.map(|value| value * point_light.intensity),
				"range": point_light.range,
				"decay": point_light.decay,
				"rangeExponent": point_light.range_exponent,
				"wrap": point_light.wrap,
			});
			if let Some(direction) = point_light.direction {
				light["direction"] = json!(direction);
				light["innerConeAngle"] = json!(point_light.inner_cone_angle);
				light["outerConeAngle"] = json!(point_light.outer_cone_angle);
			}
			light["radius"] = json!(options.point_light_radius);
			light["bakeMode"] = json!(point_light.bake_mode.get_name());
			self.light_list.push(light);
		}
		let harmonics = light_environment.get_environment_map().and_then(|environment_map| environment_map.get_spherical_harmonics().map(|harmonics| *harmonics.get_coefficients()));
		self.environment = match harmonics {
			Some(coefficients) => {
				let coefficients: Vec<f64> = coefficients.iter().flatten().copied().collect();
				json!({ "coefficients": coefficients, "rotation": light_environment.get_environment_rotation(), "exposure": light_environment.get_environment_exposure() })
			}
			None => {
				json!({ "skyColor": light_environment.get_sky_color(), "groundColor": light_environment.get_ground_color() })
			}
		};
	}

	//==============================================================================
	/// 하늘을 .hdr 파일로 정하기. (set_light_environment 뒤에 부른다)
	///
	/// # 인자
	/// - `file_name`: 등장방형 .hdr 파일. (자료 파일의 폴더에서의 자리)
	/// - `rotation`: 가로 돌림. (라디안, LightEnvironment::set_environment_rotation 과 같은 뜻)
	/// - `exposure`: 밝기 배.
	//==============================================================================
	pub fn set_environment_file(&mut self, file_name: &str, rotation: f64, exposure: f64) {
		self.environment = json!({ "file": file_name, "rotation": rotation, "exposure": exposure });
	}

	//==============================================================================
	/// 빛 꼴이 ÷π 인지 정하기. (ToonLightModel 의 is_energy_normalized 와 같은 뜻, 하늘과 땅 반구와 해와 점광이 1 / π 로 든다)
	///
	/// # 인자
	/// - `is_energy_normalized`: ÷π 면 true. (처음 false)
	//==============================================================================
	pub fn set_energy_normalized(&mut self, is_energy_normalized: bool) {
		self.is_energy_normalized = is_energy_normalized;
	}

	//==============================================================================
	/// 굽기 설정. (다시 부르면 앞에 준 것을 통째로 바꾼다)
	///
	/// # 인자
	/// - `settings`: 설정. (None 인 칸은 도구의 처음 값)
	//==============================================================================
	pub fn set_settings(&mut self, settings: LightBakeSettings) {
		self.settings = settings;
	}

	//==============================================================================
	/// 구울 라이트 프로브의 격자 정하기.
	///
	/// # 인자
	/// - `light_probes`: 격자. (None 이면 굽지 않는다)
	//==============================================================================
	pub fn set_light_probes(&mut self, light_probes: Option<LightBakeProbeOptions>) {
		self.light_probes = light_probes;
	}

	//==============================================================================
	/// 자료로 쓰기. (굽는 도구에 주는 글)
	///
	/// # 돌려줌
	/// JSON 글.
	//==============================================================================
	pub fn to_json_text(&self) -> String {
		let mut settings = json!({});
		let mut write_setting = |name: &str, value: Option<Value>| {
			if let Some(value) = value {
				settings[name] = value;
			}
		};
		write_setting("texelsPerUnit", self.settings.texels_per_unit.map(Value::from));
		write_setting("maximumSize", self.settings.maximum_size.map(Value::from));
		write_setting("padding", self.settings.padding.map(Value::from));
		write_setting("sampleCount", self.settings.sample_count.map(Value::from));
		write_setting("bounceCount", self.settings.bounce_count.map(Value::from));
		write_setting("seed", self.settings.seed.map(Value::from));
		write_setting("isDenoised", self.settings.is_denoised.map(Value::from));
		write_setting("isDirectional", self.settings.is_directional.map(Value::from));
		write_setting("probeSampleCount", self.settings.probe_sample_count.map(Value::from));
		let mut data = json!({
			"kind": LIGHT_BAKE_SCENE_KIND,
			"version": LIGHT_BAKE_SCENE_VERSION,
			"isEnergyNormalized": self.is_energy_normalized,
			"settings": settings,
			"environment": self.environment,
			"lights": self.light_list,
			"meshes": self.mesh_list,
			"materials": self.material_list,
			"objects": self.object_list,
		});
		if let Some(light_probes) = &self.light_probes {
			data["lightProbes"] = json!({ "minimum": light_probes.minimum, "maximum": light_probes.maximum, "spacing": light_probes.spacing, "blockedThreshold": light_probes.blocked_threshold });
		}
		data.to_string()
	}
}
