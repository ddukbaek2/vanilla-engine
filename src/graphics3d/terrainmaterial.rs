//==============================================================================
//! 지형 재질. (vanilla.js graphics3d/terrainmaterial.js 의 TerrainMaterial 과 TerrainToonMaterial, 레이어 묶음을 무게 그림으로 섞는다)
//! - TerrainMaterial: 지형의 PBR 재질. (유니티 URP TerrainLit 자리) 해와 점광, 그림자, 안개, 환경빛과 반사, 모서리 어둠은 LitMaterial 과 같다.
//!   LitMaterial 의 base_color_factor 와 roughness_factor 는 섞은 값에 곱하고, metallic_factor 와 emissive_factor 는 더한다.
//! - TerrainToonMaterial: 레이어의 색과 노멀을 툰 빛으로 그린다. 거칠기와 금속과 가려짐은 쓰지 않는다. 그늘 램프, 림 같은 툰의 값은 add_to_draw_queue 의 꼴로 준다.
//! - Terrain3D::set_material 에 Rc 로 준다. 여러 지형이 하나를 나눠 쓴다. 지형이 아닌 메시에는 쓰지 않는다.
//! - is_height_blended: 레이어의 높이 그림으로 섞는다. 돌 틈에 흙이 남는 것처럼 낮은 데부터 덮인다. height_transition(기본 0.2)이 섞이는 폭이다.
//! - is_triplanar: 가파른 면에 그림을 세 방향에서 입혀 늘어나지 않게 한다. triplanar_sharpness(기본 4)가 클수록 방향이 또렷이 갈린다. 비탈에서 텍스처를 더 읽어 무겁다.
//!   두 기능은 지을 때 정하고 바꾸지 않는다. 끈 기능은 셰이더에 들지 않는다.
//! - 텍스처는 네 칸(무게, 지형 노멀, 레이어 색, 레이어 노멀)을 쓴다. 레이어가 늘어도 같다.
//! - 원본과 다른 것: 원본의 상속 자리는 Deref 다. (TerrainMaterial 은 LitMaterial, TerrainToonMaterial 은 ToonMaterial 의 함수를 그대로 쓴다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlProgram;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
use crate::graphics3d::terrain3d::TerrainMaps;
use crate::graphics3d::terrainlayerset::TerrainLayerSet;
use crate::graphics3d::toon::toonmaterial::{ToonMaterial, ToonMaterialChunks};
use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

/// 지형 텍스처의 유닛. (재질 텍스처 유닛 8 ~ 15 의 뒤 네 칸, 그리기의 textures 는 앞에서부터 쓴다)
const WEIGHT_TEXTURE_UNIT: u32 = 12;
/// 지형 노멀 그림의 유닛.
const NORMAL_TEXTURE_UNIT: u32 = 13;
/// 레이어 색 그림의 유닛.
const COLOR_TEXTURE_UNIT: u32 = 14;
/// 레이어 노멀 그림의 유닛.
const DETAIL_TEXTURE_UNIT: u32 = 15;
/// 높이 기준 섞기의 폭의 기본값.
const DEFAULT_HEIGHT_TRANSITION: f64 = 0.2;
/// 세 방향이 갈리는 날카로움의 기본값.
const DEFAULT_TRIPLANAR_SHARPNESS: f64 = 4.0;
/// 기억해 둘 프로그램의 수. (넘으면 비우고 다시 올린다)
const MAXIMUM_UPLOADED_PROGRAMS: usize = 32;

//==============================================================================
/// 위에서 입히는 그림 읽기의 글. (배열 텍스처의 레이어 장을 미리 구한 기울기로)
//==============================================================================
fn read_plane_text(texture: &str) -> String {
	format!("textureGrad({texture}, vec3(terrainPosition.xz * scale, float(layer)), terrainPositionDx.xz * scale, terrainPositionDy.xz * scale)")
}

//==============================================================================
/// 옆에서 입히는 그림 읽기의 글. (그림은 위쪽이 +y 라 세로를 뒤집는다)
//==============================================================================
fn read_side_text(texture: &str, axis: &str) -> String {
	format!("textureGrad({texture}, vec3(terrainPosition.{axis}y * sideScale, float(layer)), terrainPositionDx.{axis}y * sideScale, terrainPositionDy.{axis}y * sideScale)")
}

//==============================================================================
/// 지형 재질의 유니폼 조각 짓기. (켜지 않은 기능의 유니폼과 함수는 넣지 않는다, 글은 원본과 한 글자도 다르지 않다)
//==============================================================================
fn read_terrain_uniform_chunk(layer_count: usize, is_triplanar: bool, is_height_blended: bool) -> String {
	let mut color_body = String::new();
	let mut detail_body = String::new();
	if is_triplanar {
		color_body += "	vec2 sideScale = vec2(scale, -scale);\n	vec4 texel = vec4(0.0);\n";
		detail_body += "	vec2 sideScale = vec2(scale, -scale);\n";
		for (axis, slope_text, color_read, detail_read) in [
			("x", "vec3(0.0, slope.y, slope.x)", read_side_text("terrainColorTexture", "z"), read_side_text("terrainDetailTexture", "z")),
			("y", "vec3(slope.x, 0.0, -slope.y)", read_plane_text("terrainColorTexture"), read_plane_text("terrainDetailTexture")),
			("z", "vec3(slope.x, slope.y, 0.0)", read_side_text("terrainColorTexture", "x"), read_side_text("terrainDetailTexture", "x")),
		] {
			color_body += &format!("	if (terrainAxisWeights.{axis} > 0.0) {{\n		texel += {color_read} * terrainAxisWeights.{axis};\n	}}\n");
			detail_body += &format!(
				"	if (terrainAxisWeights.{axis} > 0.0) {{
		vec4 texel = {detail_read};
		vec3 slope = readTerrainSlope(texel.xy, terrainLayerSettings[layer].y);
		detailNormal += {slope_text} * (terrainAxisWeights.{axis} * weight);
		detailHeight += slope.z * terrainAxisWeights.{axis} * weight;
		roughnessOcclusion += texel.zw * terrainAxisWeights.{axis};
	}}
"
			);
		}
	}
	else {
		color_body += &format!("	vec4 texel = {};\n", read_plane_text("terrainColorTexture"));
		detail_body += &format!(
			"	vec4 texel = {};
	vec3 slope = readTerrainSlope(texel.xy, terrainLayerSettings[layer].y);
	detailNormal += (terrainTangent * slope.x + terrainBitangent * slope.y) * weight;
	detailHeight += slope.z * weight;
	roughnessOcclusion = texel.zw;
",
			read_plane_text("terrainDetailTexture")
		);
	}
	let height_uniform = if is_height_blended { "uniform float terrainHeightTransition;\n" } else { "" };
	let plane_values = if is_triplanar { "uniform float terrainTriplanarSharpness;\nvec3 terrainAxisWeights;\n" } else { "vec3 terrainTangent;\nvec3 terrainBitangent;\n" };
	format!(
		"uniform highp sampler2DArray terrainWeightTexture;
uniform highp sampler2D terrainNormalTexture;
uniform highp sampler2DArray terrainColorTexture;
uniform highp sampler2DArray terrainDetailTexture;
uniform vec4 terrainMapTransform;
uniform vec4 terrainSliceMask;
uniform vec4 terrainLayerColors[{layer_count}];
uniform vec4 terrainLayerSettings[{layer_count}];
{height_uniform}{plane_values}vec3 terrainPosition;
vec3 terrainPositionDx;
vec3 terrainPositionDy;
vec4 readTerrainColor(int layer) {{
	float scale = terrainLayerSettings[layer].x;
{color_body}#ifndef VANILLA_COLOR_SPACE_LINEAR
	texel.rgb = toLinear(texel.rgb);
#endif
	return vec4(texel.rgb * terrainLayerColors[layer].rgb, texel.a);
}}
vec3 readTerrainSlope(vec2 encoded, float normalScale) {{
	vec2 slope = (encoded * 255.0 - 128.0) / 127.0;
	return vec3(slope * normalScale, sqrt(max(1.0 - dot(slope, slope), 0.0)));
}}
void addTerrainDetail(int layer, float weight, inout vec3 detailNormal, inout float detailHeight, inout vec3 materialValues) {{
	float scale = terrainLayerSettings[layer].x;
	vec2 roughnessOcclusion = vec2(0.0);
{detail_body}	materialValues += vec3(roughnessOcclusion.x * terrainLayerColors[layer].w, roughnessOcclusion.y, terrainLayerSettings[layer].z) * weight;
}}
"
	)
}

//==============================================================================
/// 지형 재질의 표면 조각 짓기. (레이어마다의 줄을 펼쳐 적는다, 반복문이 없다, 글은 원본과 한 글자도 다르지 않다)
/// - 무게가 거의 0 인 레이어는 그림을 읽지 않는다. 그래서 밉 단계를 정하는 기울기를 갈래 밖에서 미리 구해 textureGrad 로 읽는다.
/// - 노멀: 지형의 노멀 그림(가장 고운 단계)에 레이어의 노멀 그림을 기울기로 더한다.
//==============================================================================
fn read_terrain_surface_chunk(layer_count: usize, is_triplanar: bool, is_height_blended: bool, is_toon: bool) -> String {
	let slice_count = layer_count.div_ceil(4);
	let channels = ["x", "y", "z", "w"];
	let read_weight = |layer: usize| format!("weights{}.{}", layer / 4, channels[layer % 4]);
	let threshold = "0.003";
	let mut text = String::from(if is_toon { "void applySurface(inout ToonSurface surface) {\n" } else { "void applySurface(inout Surface surface) {\n" });
	text += "	terrainPosition = surface.localPosition;
	terrainPositionDx = dFdx(terrainPosition);
	terrainPositionDy = dFdy(terrainPosition);
	vec2 mapUv = terrainPosition.xz * terrainMapTransform.xy;
	vec2 groundSlope = texture(terrainNormalTexture, mapUv * terrainMapTransform.z + terrainMapTransform.w).rg;
	vec3 groundNormal = normalize(vec3(groundSlope.x, sqrt(max(1.0 - dot(groundSlope, groundSlope), 0.0)), groundSlope.y));
";
	if is_triplanar {
		text += "	terrainAxisWeights = pow(abs(groundNormal), vec3(terrainTriplanarSharpness));
	terrainAxisWeights = max(terrainAxisWeights / (terrainAxisWeights.x + terrainAxisWeights.y + terrainAxisWeights.z) - 0.02, 0.0);
	terrainAxisWeights /= terrainAxisWeights.x + terrainAxisWeights.y + terrainAxisWeights.z;
";
	}
	else {
		text += "	terrainTangent = normalize(cross(groundNormal, vec3(0.0, 0.0, 1.0)));
	terrainBitangent = cross(groundNormal, terrainTangent);
";
	}
	for slice in 0..slice_count {
		text += &format!("	vec4 weights{slice} = texture(terrainWeightTexture, vec3(mapUv, {slice}.0)) * terrainSliceMask.{};\n", channels[slice]);
	}
	text += "	vec3 baseColor = vec3(0.0);
	vec3 detailNormal = vec3(0.0);
	float detailHeight = 0.0;
	vec3 materialValues = vec3(0.0);
";
	if is_height_blended {
		// 높이 x 무게가 가장 큰 레이어에서 섞는 폭 안에 든 레이어만 남긴다.
		for layer in 0..layer_count {
			text += &format!("	vec4 color{layer} = vec4(0.0);\n	if ({} > {threshold}) {{\n		color{layer} = readTerrainColor({layer});\n	}}\n", read_weight(layer));
		}
		text += "	float highest = 0.0;\n";
		for layer in 0..layer_count {
			text += &format!("	highest = max(highest, color{layer}.a * {});\n", read_weight(layer));
		}
		text += "	float lowest = highest - terrainHeightTransition;\n";
		for layer in 0..layer_count {
			let weight = read_weight(layer);
			text += &format!("	{weight} *= max(color{layer}.a * {weight} - lowest, 0.0);\n");
		}
	}
	// 마지막 장의 없는 레이어는 세지 않는다.
	let sums: Vec<String> = (0..slice_count)
		.map(|slice| {
			let mask: Vec<&str> = (0..4).map(|channel| if slice * 4 + channel < layer_count { "1.0" } else { "0.0" }).collect();
			format!("dot(weights{slice}, vec4({}))", mask.join(", "))
		})
		.collect();
	text += &format!("	float weightSum = max({}, 0.000001);\n", sums.join(" + "));
	for slice in 0..slice_count {
		text += &format!("	weights{slice} /= weightSum;\n");
	}
	for layer in 0..layer_count {
		let weight = read_weight(layer);
		let color = if is_height_blended { format!("color{layer}") } else { format!("readTerrainColor({layer})") };
		text += &format!("	if ({weight} > {threshold}) {{\n		baseColor += {color}.rgb * {weight};\n		addTerrainDetail({layer}, {weight}, detailNormal, detailHeight, materialValues);\n	}}\n");
	}
	text += "	surface.normal = normalize(detailNormal + groundNormal * detailHeight);\n";
	text += if is_toon {
		"#ifdef VANILLA_COLOR_SPACE_LINEAR
	surface.baseColor *= baseColor;
#else
	surface.baseColor *= pow(max(baseColor, vec3(0.0)), vec3(1.0 / 2.2));
#endif
}
"
	}
	else {
		"	surface.geometryNormal = groundNormal;
	surface.baseColor *= baseColor;
	surface.roughness *= materialValues.x;
	surface.occlusion *= materialValues.y;
	surface.metallic = clamp(surface.metallic + materialValues.z, 0.0, 1.0);
}
"
	};
	text
}

//==============================================================================
/// 프로그램 하나에 마지막으로 올린 값의 차례.
//==============================================================================
struct UploadedProgram {
	program: GlProgram,
	map_serial: u64,
	layer_version: u64,
	version: u64,
}

//==============================================================================
/// 지형 재질의 값과 묶기. (PBR 과 툰 재질이 하나씩 든다)
//==============================================================================
pub(crate) struct TerrainShading {
	layer_set: Rc<TerrainLayerSet>,
	is_triplanar: bool,
	is_height_blended: bool,
	height_transition: Cell<f64>,
	triplanar_sharpness: Cell<f64>,
	/// 섞는 폭 같은 재질 쪽 값이 바뀔 때마다 오른다.
	version: Cell<u64>,
	/// 프로그램마다 올린 값의 차례.
	uploaded_list: RefCell<Vec<UploadedProgram>>,
}

impl TerrainShading {
	//==============================================================================
	/// 생성.
	//==============================================================================
	fn new(layer_set: Rc<TerrainLayerSet>, is_triplanar: bool, is_height_blended: bool, height_transition: f64, triplanar_sharpness: f64) -> Self {
		let shading = Self { layer_set, is_triplanar, is_height_blended, height_transition: Cell::new(DEFAULT_HEIGHT_TRANSITION), triplanar_sharpness: Cell::new(DEFAULT_TRIPLANAR_SHARPNESS), version: Cell::new(0), uploaded_list: RefCell::new(Vec::new()) };
		shading.set_height_transition(height_transition);
		shading.set_triplanar_sharpness(triplanar_sharpness);
		shading
	}

	//==============================================================================
	/// 섞는 폭 바꾸기.
	//==============================================================================
	fn set_height_transition(&self, height_transition: f64) {
		if height_transition >= 0.0 && height_transition.is_finite() {
			self.height_transition.set(height_transition.clamp(0.001, 1.0));
			self.version.set(self.version.get() + 1);
		}
	}

	//==============================================================================
	/// 세 방향이 갈리는 날카로움 바꾸기.
	//==============================================================================
	fn set_triplanar_sharpness(&self, triplanar_sharpness: f64) {
		if triplanar_sharpness >= 0.0 && triplanar_sharpness.is_finite() {
			self.triplanar_sharpness.set(triplanar_sharpness.clamp(1.0, 16.0));
			self.version.set(self.version.get() + 1);
		}
	}

	//==============================================================================
	/// 지형과 레이어의 텍스처와 유니폼 걸기. (값은 프로그램마다 지형을 담은 차례나 레이어 값이나 재질 값이 바뀐 때만 올린다)
	//==============================================================================
	pub(crate) fn bind(&self, maps: &TerrainMaps, gl: &GlContext, shader_program: &ShaderProgram) {
		let layer_set = &self.layer_set;
		layer_set.prepare_textures(gl);
		for (unit, target, texture) in [
			(WEIGHT_TEXTURE_UNIT, glow::TEXTURE_2D_ARRAY, maps.weight_texture.get()),
			(NORMAL_TEXTURE_UNIT, glow::TEXTURE_2D, maps.normal_texture),
			(COLOR_TEXTURE_UNIT, glow::TEXTURE_2D_ARRAY, layer_set.get_color_texture()),
			(DETAIL_TEXTURE_UNIT, glow::TEXTURE_2D_ARRAY, layer_set.get_detail_texture()),
		] {
			unsafe {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, target, Some(texture));
			}
		}
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		let program = shader_program.get_program();
		let next = UploadedProgram { program, map_serial: maps.serial.get(), layer_version: layer_set.get_version(), version: self.version.get() };
		let mut uploaded_list = self.uploaded_list.borrow_mut();
		let found = uploaded_list.iter().position(|uploaded| uploaded.program == program);
		if found.is_some_and(|index| uploaded_list[index].map_serial == next.map_serial && uploaded_list[index].layer_version == next.layer_version && uploaded_list[index].version == next.version) {
			return;
		}
		match found {
			Some(index) => {
				uploaded_list[index] = next;
			}
			None => {
				if uploaded_list.len() >= MAXIMUM_UPLOADED_PROGRAMS {
					uploaded_list.clear();
				}
				uploaded_list.push(next);
			}
		}
		let slice_count = maps.layer_count.get().div_ceil(4);
		unsafe {
			for (name, unit) in [("terrainWeightTexture", WEIGHT_TEXTURE_UNIT), ("terrainNormalTexture", NORMAL_TEXTURE_UNIT), ("terrainColorTexture", COLOR_TEXTURE_UNIT), ("terrainDetailTexture", DETAIL_TEXTURE_UNIT)] {
				gl.uniform_1_i32(shader_program.get_uniform_location(gl, name).as_ref(), unit as i32);
			}
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "terrainMapTransform").as_ref(), &maps.map_transform);
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "terrainSliceMask").as_ref(), &[0, 1, 2, 3].map(|slice| if slice < slice_count { 1.0 } else { 0.0 }));
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "terrainLayerColors[0]").as_ref(), &layer_set.read_layer_colors());
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "terrainLayerSettings[0]").as_ref(), &layer_set.read_layer_settings());
			if self.is_height_blended {
				gl.uniform_1_f32(shader_program.get_uniform_location(gl, "terrainHeightTransition").as_ref(), self.height_transition.get() as f32);
			}
			if self.is_triplanar {
				gl.uniform_1_f32(shader_program.get_uniform_location(gl, "terrainTriplanarSharpness").as_ref(), self.triplanar_sharpness.get() as f32);
			}
		}
	}
}

//==============================================================================
/// 지형 PBR 재질을 지을 때의 값. (원본 TerrainMaterial 생성자의 options)
///
/// # 예제
/// 세 방향 입히기와 높이 기준 섞기를 켜기
/// ```rust
/// use vanilla::TerrainMaterialOptions;
///
/// let mut options = TerrainMaterialOptions::default();
/// options.is_triplanar = true;
/// options.is_height_blended = true;
/// options.height_transition = 0.1;
/// options.lit.roughness_factor = 0.8;
/// assert_eq!(options.triplanar_sharpness, 4.0);
/// ```
//==============================================================================
#[derive(Clone)]
#[non_exhaustive]
pub struct TerrainMaterialOptions {
	/// LitMaterial 의 값. (uniform_chunk 와 surface_chunk 는 지형이 쓰니 읽지 않는다)
	pub lit: LitMaterialOptions,
	/// 세 방향 입히기. (기본 거짓)
	pub is_triplanar: bool,
	/// 높이 기준 섞기. (기본 거짓)
	pub is_height_blended: bool,
	/// 높이 기준 섞기의 폭. (0 ~ 1, 기본 0.2)
	pub height_transition: f64,
	/// 세 방향이 갈리는 날카로움. (1 ~ 16, 기본 4)
	pub triplanar_sharpness: f64,
}

impl Default for TerrainMaterialOptions {
	//==============================================================================
	/// 기본값. (두 기능을 끈 것)
	//==============================================================================
	fn default() -> Self {
		Self { lit: LitMaterialOptions::default(), is_triplanar: false, is_height_blended: false, height_transition: DEFAULT_HEIGHT_TRANSITION, triplanar_sharpness: DEFAULT_TRIPLANAR_SHARPNESS }
	}
}

//==============================================================================
/// 지형의 PBR 재질. (머리말 참고)
///
/// # 예제
/// 풀과 바위를 칠한 언덕의 재질
/// ```rust,no_run
/// use std::rc::Rc;
/// use vanilla::{Terrain3D, TerrainLayer, TerrainLayerSet, TerrainLayerSetOptions, TerrainMaterial, TerrainMaterialOptions, ToonRenderer};
///
/// fn paint_terrain(gl: &vanilla::GlContext, renderer: &ToonRenderer, terrain: &mut Terrain3D) -> Result<(), String> {
/// 	let layer_set = Rc::new(TerrainLayerSet::new(gl, renderer, &TerrainLayerSetOptions::default())?);
/// 	let mut rock = TerrainLayer::default();
/// 	rock.color = [0.4, 0.35, 0.3];
/// 	rock.roughness = 0.7;
/// 	layer_set.set_layer(1, &rock);
/// 	let mut options = TerrainMaterialOptions::default();
/// 	options.is_triplanar = true;
/// 	terrain.set_material(Some(Rc::new(TerrainMaterial::new(&layer_set, options)).into()));
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct TerrainMaterial {
	lit_material: LitMaterial,
	shading: TerrainShading,
}

impl TerrainMaterial {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `layer_set`: 레이어 묶음. (재질이 나눠 쥐고 읽는다, 지우지는 않는다)
	/// - `options`: 재질 값.
	///
	/// # 돌려줌
	/// 재질.
	//==============================================================================
	pub fn new(layer_set: &Rc<TerrainLayerSet>, options: TerrainMaterialOptions) -> Self {
		let layer_count = layer_set.get_layer_count();
		let lit_material = LitMaterial::new_with_options(LitMaterialOptions {
			uniform_chunk: read_terrain_uniform_chunk(layer_count, options.is_triplanar, options.is_height_blended),
			surface_chunk: read_terrain_surface_chunk(layer_count, options.is_triplanar, options.is_height_blended, false),
			..options.lit
		});
		Self { lit_material, shading: TerrainShading::new(Rc::clone(layer_set), options.is_triplanar, options.is_height_blended, options.height_transition, options.triplanar_sharpness) }
	}

	//==============================================================================
	/// 머티리얼 사본 만들기. (레이어 묶음은 나눠 쓰고 값은 갈라진다)
	///
	/// # 돌려줌
	/// 사본.
	//==============================================================================
	pub fn create_instance(&self) -> Self {
		let shading = &self.shading;
		let material = Self::new(&shading.layer_set, TerrainMaterialOptions { lit: LitMaterialOptions::default(), is_triplanar: shading.is_triplanar, is_height_blended: shading.is_height_blended, height_transition: shading.height_transition.get(), triplanar_sharpness: shading.triplanar_sharpness.get() });
		material.lit_material.copy_lit_material_from(&self.lit_material);
		material
	}

	//==============================================================================
	/// 레이어 묶음 반환.
	///
	/// # 돌려줌
	/// 레이어 묶음.
	//==============================================================================
	pub fn get_layer_set(&self) -> &Rc<TerrainLayerSet> {
		&self.shading.layer_set
	}

	//==============================================================================
	/// 높이 기준 섞기의 폭 바꾸기. (is_height_blended 로 지은 재질만 쓴다)
	///
	/// # 인자
	/// - `height_transition`: 폭. (0 ~ 1, 작을수록 경계가 또렷하다, 유한한 수가 아니거나 음수면 무시한다)
	//==============================================================================
	pub fn set_height_transition(&self, height_transition: f64) {
		self.shading.set_height_transition(height_transition);
	}

	//==============================================================================
	/// 높이 기준 섞기의 폭 반환.
	///
	/// # 돌려줌
	/// 폭.
	//==============================================================================
	pub fn get_height_transition(&self) -> f64 {
		self.shading.height_transition.get()
	}

	//==============================================================================
	/// 세 방향이 갈리는 날카로움 바꾸기. (is_triplanar 로 지은 재질만 쓴다)
	///
	/// # 인자
	/// - `triplanar_sharpness`: 날카로움. (1 ~ 16, 유한한 수가 아니거나 음수면 무시한다)
	//==============================================================================
	pub fn set_triplanar_sharpness(&self, triplanar_sharpness: f64) {
		self.shading.set_triplanar_sharpness(triplanar_sharpness);
	}

	//==============================================================================
	/// 세 방향이 갈리는 날카로움 반환.
	///
	/// # 돌려줌
	/// 날카로움.
	//==============================================================================
	pub fn get_triplanar_sharpness(&self) -> f64 {
		self.shading.triplanar_sharpness.get()
	}
}

impl Deref for TerrainMaterial {
	type Target = LitMaterial;

	//==============================================================================
	/// 바탕의 LitMaterial.
	//==============================================================================
	fn deref(&self) -> &LitMaterial {
		&self.lit_material
	}
}

//==============================================================================
/// 지형 툰 재질을 지을 때의 값. (원본 TerrainToonMaterial 생성자의 options)
///
/// # 예제
/// 세 방향 입히기를 켠 툰 재질의 값
/// ```rust
/// use vanilla::TerrainToonMaterialOptions;
///
/// let mut options = TerrainToonMaterialOptions::default();
/// options.is_triplanar = true;
/// assert!(!options.is_height_blended);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TerrainToonMaterialOptions {
	/// 이름. (알림 글에 쓴다)
	pub name: String,
	/// 빛 조각. (void applyLight(ToonSurface surface, inout ToonLighting lighting) 를 정의한다)
	pub light_chunk: String,
	/// 세 방향 입히기. (기본 거짓)
	pub is_triplanar: bool,
	/// 높이 기준 섞기. (기본 거짓)
	pub is_height_blended: bool,
	/// 높이 기준 섞기의 폭. (0 ~ 1, 기본 0.2)
	pub height_transition: f64,
	/// 세 방향이 갈리는 날카로움. (1 ~ 16, 기본 4)
	pub triplanar_sharpness: f64,
}

impl Default for TerrainToonMaterialOptions {
	//==============================================================================
	/// 기본값. (두 기능을 끈 것)
	//==============================================================================
	fn default() -> Self {
		Self { name: String::new(), light_chunk: String::new(), is_triplanar: false, is_height_blended: false, height_transition: DEFAULT_HEIGHT_TRANSITION, triplanar_sharpness: DEFAULT_TRIPLANAR_SHARPNESS }
	}
}

//==============================================================================
/// 지형의 툰 재질. (머리말 참고)
///
/// # 예제
/// 같은 레이어를 툰으로
/// ```rust,no_run
/// use std::rc::Rc;
/// use vanilla::{Terrain3D, TerrainLayerSet, TerrainToonMaterial, TerrainToonMaterialOptions};
///
/// fn use_toon(terrain: &mut Terrain3D, layer_set: &Rc<TerrainLayerSet>) {
/// 	terrain.set_material(Some(Rc::new(TerrainToonMaterial::new(layer_set, TerrainToonMaterialOptions::default())).into()));
/// }
/// ```
//==============================================================================
pub struct TerrainToonMaterial {
	toon_material: ToonMaterial,
	shading: TerrainShading,
}

impl TerrainToonMaterial {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `layer_set`: 레이어 묶음. (재질이 나눠 쥐고 읽는다, 지우지는 않는다)
	/// - `options`: 재질 값.
	///
	/// # 돌려줌
	/// 재질.
	//==============================================================================
	pub fn new(layer_set: &Rc<TerrainLayerSet>, options: TerrainToonMaterialOptions) -> Self {
		let layer_count = layer_set.get_layer_count();
		let toon_material = ToonMaterial::new(ToonMaterialChunks {
			name: options.name,
			uniform_chunk: read_terrain_uniform_chunk(layer_count, options.is_triplanar, options.is_height_blended),
			surface_chunk: read_terrain_surface_chunk(layer_count, options.is_triplanar, options.is_height_blended, true),
			light_chunk: options.light_chunk,
			vertex_chunk: String::new(),
		});
		Self { toon_material, shading: TerrainShading::new(Rc::clone(layer_set), options.is_triplanar, options.is_height_blended, options.height_transition, options.triplanar_sharpness) }
	}

	//==============================================================================
	/// 레이어 묶음 반환.
	///
	/// # 돌려줌
	/// 레이어 묶음.
	//==============================================================================
	pub fn get_layer_set(&self) -> &Rc<TerrainLayerSet> {
		&self.shading.layer_set
	}

	//==============================================================================
	/// 높이 기준 섞기의 폭 바꾸기. (is_height_blended 로 지은 재질만 쓴다)
	///
	/// # 인자
	/// - `height_transition`: 폭. (0 ~ 1, 작을수록 경계가 또렷하다, 유한한 수가 아니거나 음수면 무시한다)
	//==============================================================================
	pub fn set_height_transition(&self, height_transition: f64) {
		self.shading.set_height_transition(height_transition);
	}

	//==============================================================================
	/// 높이 기준 섞기의 폭 반환.
	///
	/// # 돌려줌
	/// 폭.
	//==============================================================================
	pub fn get_height_transition(&self) -> f64 {
		self.shading.height_transition.get()
	}

	//==============================================================================
	/// 세 방향이 갈리는 날카로움 바꾸기. (is_triplanar 로 지은 재질만 쓴다)
	///
	/// # 인자
	/// - `triplanar_sharpness`: 날카로움. (1 ~ 16, 유한한 수가 아니거나 음수면 무시한다)
	//==============================================================================
	pub fn set_triplanar_sharpness(&self, triplanar_sharpness: f64) {
		self.shading.set_triplanar_sharpness(triplanar_sharpness);
	}

	//==============================================================================
	/// 세 방향이 갈리는 날카로움 반환.
	///
	/// # 돌려줌
	/// 날카로움.
	//==============================================================================
	pub fn get_triplanar_sharpness(&self) -> f64 {
		self.shading.triplanar_sharpness.get()
	}
}

impl Deref for TerrainToonMaterial {
	type Target = ToonMaterial;

	//==============================================================================
	/// 바탕의 ToonMaterial.
	//==============================================================================
	fn deref(&self) -> &ToonMaterial {
		&self.toon_material
	}
}

//==============================================================================
/// 지형에 거는 재질. (Terrain3D::set_material 이 받는다, Rc 의 into 로 짓는다)
///
/// # 예제
/// 걸린 재질이 PBR 인지 보기
/// ```rust
/// use vanilla::TerrainSurfaceMaterial;
///
/// fn is_lit(material: &TerrainSurfaceMaterial) -> bool {
/// 	matches!(material, TerrainSurfaceMaterial::Lit(_))
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub enum TerrainSurfaceMaterial {
	/// PBR 재질.
	Lit(Rc<TerrainMaterial>),
	/// 툰 재질.
	Toon(Rc<TerrainToonMaterial>),
}

impl TerrainSurfaceMaterial {
	//==============================================================================
	/// 지형과 레이어의 텍스처와 유니폼을 거는 쪽. (Terrain3D 가 조각을 그릴 때 부른다)
	//==============================================================================
	pub(crate) fn get_shading(&self) -> &TerrainShading {
		match self {
			TerrainSurfaceMaterial::Lit(material) => &material.shading,
			TerrainSurfaceMaterial::Toon(material) => &material.shading,
		}
	}
}

impl From<Rc<TerrainMaterial>> for TerrainSurfaceMaterial {
	//==============================================================================
	/// PBR 재질로 짓기.
	//==============================================================================
	fn from(material: Rc<TerrainMaterial>) -> Self {
		TerrainSurfaceMaterial::Lit(material)
	}
}

impl From<Rc<TerrainToonMaterial>> for TerrainSurfaceMaterial {
	//==============================================================================
	/// 툰 재질로 짓기.
	//==============================================================================
	fn from(material: Rc<TerrainToonMaterial>) -> Self {
		TerrainSurfaceMaterial::Toon(material)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn shader_text_matches_the_original_engine() {
		// 원본 시험(tests/graphics3d/terrain3d.test.mjs)과 같은 수를 본다. (모든 레이어 수와 기능의 FNV-1a 해시)
		let mut hash = 0x811C_9DC5u32;
		for layer_count in 1..=16 {
			for features in 0..4 {
				let is_triplanar = features & 1 != 0;
				let is_height_blended = features & 2 != 0;
				let text = read_terrain_uniform_chunk(layer_count, is_triplanar, is_height_blended) + &read_terrain_surface_chunk(layer_count, is_triplanar, is_height_blended, false) + &read_terrain_surface_chunk(layer_count, is_triplanar, is_height_blended, true);
				hash = text.bytes().fold(hash, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
			}
		}
		assert_eq!(hash, 1_186_541_811);
	}
}

#[cfg(all(test, target_os = "macos"))]
mod gltests {
	use super::*;
	use crate::base::matrix4::Matrix4;
	use crate::base::vector3::Vector3;
	use crate::core::colorspace::ColorSpace;
	use crate::graphics3d::camera3d::Camera3D;
	use crate::graphics3d::drawqueue3d::DrawQueue3D;
	use crate::graphics3d::renderer3d::ToonMesh;
	use crate::graphics3d::terrain3d::gltests::Screen;
	use crate::graphics3d::terrain3d::{Terrain3D, Terrain3DOptions};
	use crate::graphics3d::terraindata::tests::create_brush;
	use crate::graphics3d::terraindata::{TerrainData, TerrainDataOptions};
	use crate::graphics3d::terrainlayerset::{TerrainLayer, TerrainLayerImage, TerrainLayerSetOptions};
	use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer, ToonRendererOptions};
	use crate::{create_box_geometry, MeshBuilder, ToonPartOptions};

	const SIZE: i32 = 128;
	const FIRST: [f64; 3] = [0.5, 0.2, 0.05];
	const SECOND: [f64; 3] = [0.1, 0.4, 0.6];

	//==============================================================================
	/// 색과 거칠기와 금속을 고른 레이어.
	//==============================================================================
	fn create_layer(color: [f64; 3], roughness: f64, metallic: f64) -> TerrainLayer {
		TerrainLayer { color, roughness, metallic, ..TerrainLayer::default() }
	}

	//==============================================================================
	/// 레이어 묶음 짓기.
	//==============================================================================
	fn create_set(gl: &GlContext, renderer: &ToonRenderer, layer_count: usize, texture_size: u32) -> Rc<TerrainLayerSet> {
		let mut options = TerrainLayerSetOptions::default();
		options.layer_count = layer_count;
		options.texture_size = texture_size;
		Rc::new(TerrainLayerSet::new(gl, renderer, &options).expect("레이어 묶음"))
	}

	//==============================================================================
	/// 기능을 고른 PBR 재질.
	//==============================================================================
	fn create_material(layer_set: &Rc<TerrainLayerSet>, is_triplanar: bool, is_height_blended: bool) -> Rc<TerrainMaterial> {
		Rc::new(TerrainMaterial::new(layer_set, TerrainMaterialOptions { is_triplanar, is_height_blended, ..TerrainMaterialOptions::default() }))
	}

	//==============================================================================
	/// 16 미터 네모의 평평한 지형 자료.
	//==============================================================================
	fn create_flat(layer_count: usize) -> TerrainData {
		TerrainData::create(&TerrainDataOptions { resolution: 17, width: 16.0, depth: 16.0, layer_count, weight_resolution: None }).unwrap()
	}

	//==============================================================================
	/// 지형 자리(미터)의 화소. (바로 위에서 본 화면, 화소 하나가 0.125 미터)
	//==============================================================================
	fn read_pixel(pixels: &[u8], x: f64, z: f64) -> [i32; 3] {
		let offset = (((16.0 - z) * 8.0) as usize * SIZE as usize + (x * 8.0) as usize) * 4;
		[pixels[offset], pixels[offset + 1], pixels[offset + 2]].map(i32::from)
	}

	//==============================================================================
	/// 두 색의 가장 큰 채널 차.
	//==============================================================================
	fn read_difference(first: [i32; 3], second: [i32; 3]) -> i32 {
		(0..3).map(|channel| (first[channel] - second[channel]).abs()).max().unwrap()
	}

	//==============================================================================
	/// 견줄 바닥을 그리고 가운데 색 읽기.
	//==============================================================================
	fn draw_floor(screen: &Screen, renderer: &mut ToonRenderer, camera: &Camera3D, floor: &ToonMesh, options: ToonDrawOptions) -> [i32; 3] {
		let mut draw_queue = DrawQueue3D::new();
		draw_queue.add_mesh(floor, &Matrix4::create_identity(), options);
		read_pixel(&screen.draw(renderer, camera, &draw_queue), 8.0, 8.0)
	}

	//==============================================================================
	/// 같은 값의 LitMaterial 로 그린 바닥의 색.
	//==============================================================================
	fn draw_lit_floor(screen: &Screen, renderer: &mut ToonRenderer, camera: &Camera3D, floor: &ToonMesh, color: [f64; 3], roughness: f64, metallic: f64) -> [i32; 3] {
		let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: color, roughness_factor: roughness, metallic_factor: metallic, ..LitMaterialOptions::default() });
		draw_floor(screen, renderer, camera, floor, ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() })
	}

	#[test]
	fn layers_blend_and_project_like_the_original_engine() {
		for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
			let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
			crate::core::glstatecache::attach(&context);
			let gl: &GlContext = &context;
			let screen = Screen::new(gl, SIZE, SIZE);
			let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space, ..ToonRendererOptions::default() }).expect("툰 렌더러");
			let mut camera = Camera3D::new();
			camera.set_orthographic(16.0, 0.1, 100.0);
			camera.set_aspect_ratio(1.0);
			camera.look_at(Vector3::create(8.0, 50.0, 8.0), Vector3::create(8.0, 0.0, 8.0), Vector3::create(0.0, 0.0, -1.0));
			renderer.set_light([0.0, -1.0, 0.0], [0.8; 3], [0.1; 3], [0.1; 3]);
			let mut builder = MeshBuilder::new();
			builder.add_part(&create_box_geometry(16.0, 1.0, 16.0), &Matrix4::create_translation(8.0, -0.5, 8.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			let floor = renderer.create_mesh(gl, &builder.read_arrays()).unwrap();
			let create_terrain = |terrain_data: &TerrainData, material: TerrainSurfaceMaterial| {
				let mut terrain = Terrain3D::new(gl, terrain_data, &Terrain3DOptions::default()).unwrap();
				terrain.set_material(Some(material));
				terrain
			};
			let draw = |renderer: &mut ToonRenderer, terrain: &Terrain3D| screen.draw_terrain(renderer, &camera, terrain, None, ToonDrawOptions::default());

			// 1. 색과 섞기.
			let layer_set = create_set(gl, &renderer, 2, 4);
			layer_set.set_layer(0, &create_layer(FIRST, 0.6, 0.2));
			layer_set.set_layer(1, &create_layer(SECOND, 0.6, 0.2));
			let mut flat_data = create_flat(2);
			let mut terrain = create_terrain(&flat_data, create_material(&layer_set, false, false).into());
			let single_color = read_pixel(&draw(&mut renderer, &terrain), 8.0, 8.0);
			assert!(read_difference(single_color, draw_lit_floor(&screen, &mut renderer, &camera, &floor, FIRST, 0.6, 0.2)) <= 1, "레이어 하나");
			let region = flat_data.paint_layer(&create_brush(8.0, 8.0, 40.0, 0.5, 0.0), 1).unwrap();
			terrain.update_weights_in(gl, &flat_data, region).unwrap();
			let share = flat_data.read_layer_weight(1, 8.0, 8.0);
			let mixed = [0, 1, 2].map(|channel| FIRST[channel] * (1.0 - share) + SECOND[channel] * share);
			let mixed_color = read_pixel(&draw(&mut renderer, &terrain), 8.0, 8.0);
			assert!(read_difference(mixed_color, draw_lit_floor(&screen, &mut renderer, &camera, &floor, mixed, 0.6, 0.2)) <= 1, "섞은 레이어 {mixed_color:?}");
			assert!(read_difference(single_color, mixed_color) > 20);
			terrain.set_material(Some(Rc::new(TerrainToonMaterial::new(&layer_set, TerrainToonMaterialOptions::default())).into()));
			let toon_color = read_pixel(&draw(&mut renderer, &terrain), 8.0, 8.0);
			let tint = mixed.map(|value| if color_space == ColorSpace::Gamma { value.powf(1.0 / 2.2) } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 });
			let toon_expected = draw_floor(&screen, &mut renderer, &camera, &floor, ToonDrawOptions { tint_color: [tint[0], tint[1], tint[2], 1.0], ..ToonDrawOptions::default() });
			assert!(read_difference(toon_color, toon_expected) <= 1, "툰 {toon_color:?} / {toon_expected:?}");

			// 2. 그림의 방향과 되풀이. (오른쪽 반은 빨강, 위쪽 반은 초록)
			let image_pixels: Vec<u8> = (0..64 * 64).flat_map(|index| [if index % 64 >= 32 { 255 } else { 0 }, if index / 64 < 32 { 255 } else { 0 }, 0, 255]).collect();
			let image_set = create_set(gl, &renderer, 1, 64);
			image_set.set_layer_color_images(gl, 0, Some(TerrainLayerImage { width: 64, height: 64, pixels: &image_pixels }), None);
			image_set.set_layer(0, &TerrainLayer { tile_size: 8.0, ..TerrainLayer::default() });
			let single_data = create_flat(1);
			let image_terrain = create_terrain(&single_data, create_material(&image_set, false, false).into());
			let pixels = draw(&mut renderer, &image_terrain);
			let flags = [(2.0, 2.0), (6.0, 2.0), (2.0, 6.0), (6.0, 6.0), (10.0, 10.0), (14.0, 10.0)].map(|(x, z)| {
				let pixel = read_pixel(&pixels, x, z);
				(pixel[0] > 60, pixel[1] > 60)
			});
			assert_eq!(flags, [(false, true), (true, true), (false, false), (true, false), (false, true), (true, true)]);
			// 노멀 그림이 +x 로 기운 레이어와 -z(그림 위쪽)로 기운 레이어. (해가 그쪽에 있으면 평평한 것보다 밝다)
			let mut level_list = Vec::new();
			for is_triplanar in [false, true] {
				for (x, y, sun) in [(0.5, 0.0, [-1.0, -1.0, 0.0]), (0.0, 0.5, [0.0, -1.0, 1.0])] {
					let normal_set = create_set(gl, &renderer, 1, 1);
					let normal_terrain = create_terrain(&single_data, create_material(&normal_set, is_triplanar, false).into());
					renderer.set_light(sun, [0.5; 3], [0.0; 3], [0.0; 3]);
					let levels = [0.0, 1.0, -1.0].map(|direction| {
						let normal_pixels = [(128.0 + x * direction * 127.0) as u8, (128.0 + y * direction * 127.0) as u8, 220, 255];
						normal_set.set_layer_detail_images(gl, 0, (direction != 0.0).then_some(TerrainLayerImage { width: 1, height: 1, pixels: &normal_pixels }), None);
						read_pixel(&draw(&mut renderer, &normal_terrain), 8.0, 8.0)[0]
					});
					assert!(levels[1] > levels[0] + 10 && levels[2] < levels[0] - 10, "노멀 그림의 기울기 {levels:?}");
					level_list.push(levels);
				}
			}
			assert_eq!(level_list[..2], level_list[2..], "평평한 땅은 세 방향도 같은 노멀");
			renderer.set_light([0.0, -1.0, 0.0], [0.8; 3], [0.1; 3], [0.1; 3]);

			// 3. 높이 기준 섞기와 세 방향 입히기.
			let height_set = create_set(gl, &renderer, 2, 1);
			for (index, (color, height)) in [(FIRST, 255u8), (SECOND, 40)].into_iter().enumerate() {
				height_set.set_layer(index, &create_layer(color, 1.0, 0.0));
				height_set.set_layer_color_images(gl, index, None, Some(TerrainLayerImage { width: 1, height: 1, pixels: &[height, height, height, 255] }));
			}
			terrain.set_material(Some(create_material(&height_set, false, true).into()));
			let height_color = read_pixel(&draw(&mut renderer, &terrain), 8.0, 8.0);
			assert!(read_difference(height_color, draw_lit_floor(&screen, &mut renderer, &camera, &floor, FIRST, 1.0, 0.0)) <= 1, "높은 레이어가 덮는다 {height_color:?}");
			let mut cliff_data = TerrainData::create(&TerrainDataOptions { resolution: 33, width: 16.0, depth: 16.0, layer_count: 1, weight_resolution: None }).unwrap();
			for row in 0..33 {
				for column in 0..33 {
					cliff_data.set_height(column, row, ((16.0 - row as f64) * 8.0).clamp(0.0, 16.0));
				}
			}
			let checker_pixels: Vec<u8> = (0..256).flat_map(|index: usize| if ((index >> 2) + (index >> 6)).is_multiple_of(2) { [255; 4] } else { [0, 0, 0, 255] }).collect();
			let checker_set = create_set(gl, &renderer, 1, 16);
			checker_set.set_layer_color_images(gl, 0, Some(TerrainLayerImage { width: 16, height: 16, pixels: &checker_pixels }), None);
			let mut front_camera = Camera3D::new();
			front_camera.set_orthographic(12.0, 0.1, 100.0);
			front_camera.set_aspect_ratio(1.0);
			front_camera.look_at(Vector3::create(8.0, 8.0, 40.0), Vector3::create(8.0, 8.0, 0.0), Vector3::up());
			renderer.set_light([0.0, 0.0, -1.0], [0.8; 3], [0.1; 3], [0.1; 3]);
			// 절벽을 세로로 훑어 밝기가 바뀌는 횟수. (늘어난 그림은 한 칸이라 거의 바뀌지 않는다)
			let changes = [false, true].map(|is_triplanar| {
				let cliff_terrain = create_terrain(&cliff_data, create_material(&checker_set, is_triplanar, false).into());
				let pixels = screen.draw_terrain(&mut renderer, &front_camera, &cliff_terrain, None, ToonDrawOptions::default());
				(21..108usize).filter(|y| (pixels[(y * SIZE as usize + 61) * 4] > 128) != (pixels[((y - 1) * SIZE as usize + 61) * 4] > 128)).count()
			});
			assert!(changes[1] >= 8 && changes[0] <= 2, "절벽의 그림 {changes:?}");
			renderer.set_light([0.0, -1.0, 0.0], [0.8; 3], [0.1; 3], [0.1; 3]);

			// 4. 레이어가 더 많은 묶음, 나눠 쓰는 재질, 사본, 번갈아 그리는 재질.
			let large_set = create_set(gl, &renderer, 9, 1);
			for index in 0..9 {
				large_set.set_layer(index, &create_layer(if index == 0 { FIRST } else if index == 8 { SECOND } else { [1.0, 0.0, 1.0] }, 1.0, 0.0));
			}
			let large_material = create_material(&large_set, true, true);
			let mut small_terrain = create_terrain(&create_flat(2), Rc::clone(&large_material).into());
			let mut large_data = create_flat(9);
			large_data.paint_layer(&create_brush(8.0, 8.0, 40.0, 1.0, 0.0), 8);
			let mut large_terrain = create_terrain(&large_data, Rc::clone(&large_material).into());
			large_terrain.set_position(8.0, 0.5, 0.0);
			let mut draw_queue = DrawQueue3D::new();
			small_terrain.add_to_draw_queue(&mut draw_queue, &camera, f64::from(SIZE), ToonDrawOptions::default());
			large_terrain.add_to_draw_queue(&mut draw_queue, &camera, f64::from(SIZE), ToonDrawOptions::default());
			let shared_pixels = screen.draw(&mut renderer, &camera, &draw_queue);
			drop(draw_queue);
			let expected = [FIRST, SECOND].map(|color| draw_lit_floor(&screen, &mut renderer, &camera, &floor, color, 1.0, 0.0));
			assert!(read_difference(read_pixel(&shared_pixels, 4.0, 8.0), expected[0]) <= 1, "레이어가 적은 지형");
			assert!(read_difference(read_pixel(&shared_pixels, 12.0, 8.0), expected[1]) <= 1, "아홉째 레이어");
			let copied_material = large_material.create_instance();
			copied_material.set_base_color_factor([0.0; 3]);
			small_terrain.set_material(Some(Rc::new(copied_material).into()));
			assert!(read_pixel(&draw(&mut renderer, &small_terrain), 4.0, 8.0)[0] < expected[0][0] - 20, "사본의 값");
			let twin_set = create_set(gl, &renderer, 9, 1);
			twin_set.set_layer(0, &create_layer(SECOND, 1.0, 0.0));
			let twin_material = create_material(&twin_set, true, true);
			for (index, material) in [&twin_material, &large_material, &twin_material, &large_material].into_iter().enumerate() {
				small_terrain.set_material(Some(Rc::clone(material).into()));
				assert!(read_difference(read_pixel(&draw(&mut renderer, &small_terrain), 4.0, 8.0), expected[1 - index % 2]) <= 1, "셰이더 글이 같은 재질을 번갈아 {index}");
			}
			assert!(matches!(small_terrain.get_material(), Some(TerrainSurfaceMaterial::Lit(_))));
		}
	}
}
