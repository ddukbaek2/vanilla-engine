//==============================================================================
//! GLB 의 VRM 툰 재질(MToon) 읽기 시험. (원본 tests/graphics3d/glbmtoon.test.mjs 짝)
//! - read_glb_arrays_with_mtoon 이 VRMC_materials_mtoon-1.0 의 칸마다 옮긴 값과, 그 함수로 읽지 않으면 배열이 그대로인 것을 본다.
//! - VRM 0.x 의 materialProperties 는 1.0 의 값으로 바뀐다. 그늘 띠의 두 끝은 0.x 의 shadeShift 와 mix(1, shadeShift, shadeToony) 와 같다.
//! - 시험의 모형(create_mtoon_glb)은 여기서 짓고 화면 시험(mtoonmaterialsettests.rs)이 같이 쓴다.
//==============================================================================

use std::f64::consts::PI;

use serde_json::{json, Value};

use super::glbmeshreader::{read_glb_arrays_with_mtoon, read_glb_arrays_with_options, read_glb_node_arrays_with_mtoon, ToonGlbReadOptions, ToonOutlineOptions};
use super::meshbuilder::{ToonMeshArrays, ToonRangeDrawOptions};
use super::mtoonmaterial::{apply_mtoon_ambient_light, apply_mtoon_light_response, multiply_mtoon_pixels, pack_mtoon_mask_pixels, read_mtoon_outline_width_pixels, resolve_mtoon_shade, MtoonDescription, MtoonMeshArrays, MtoonOutlineWidthMode, MtoonPixels, MtoonRangeDrawOptions, MtoonTexture, MtoonUvMotion};
use super::toonlightresponse::ToonLightResponse;
use super::toonmaterial::{ToonBlendMode, ToonMatcapBlend, ToonShadeColorBlend};
use crate::core::colorspace::ColorSpace;
use crate::core::qualitysettings::QualityItem;
use crate::graphics3d::lightenvironment::{LightEnvironment, ToonPointLight};
use crate::graphics3d::materialbase::CullMode;

//==============================================================================
/// 시험 모형의 판 하나. (XY 평면의 네모, is_box 면 그 크기의 정육면체, 바깥선은 닫힌 모양이라야 보인다)
//==============================================================================
#[derive(Clone, Copy)]
pub(super) struct TestPlate {
	pub(super) center: [f64; 2],
	pub(super) size: f64,
	pub(super) normal: [f64; 3],
	pub(super) material: usize,
	/// 네 점에 같은 COLOR_0. (None 이면 담지 않는다)
	pub(super) color: Option<[f64; 4]>,
	pub(super) is_box: bool,
	/// 정육면체의 위쪽 점을 이만큼 옮기고 모든 점의 노멀을 +Z 로 더하는 모프 타깃 "raise". (None 이면 담지 않는다)
	pub(super) morph: Option<[f64; 3]>,
}

impl Default for TestPlate {
	//==============================================================================
	/// 기본값. (원점의 1 x 1 정면 판)
	//==============================================================================
	fn default() -> Self {
		TestPlate { center: [0.0; 2], size: 1.0, normal: [0.0, 0.0, 1.0], material: 0, color: None, is_box: false, morph: None }
	}
}

//==============================================================================
/// 시험 모형의 노드 꼴.
//==============================================================================
#[derive(Default)]
pub(super) struct TestLayout {
	/// 위치를 100 배로 담고 0.01 배의 본 root 에 묶을지. (정육면체의 위쪽 점은 그 자식 본 bend 에 묶는다)
	pub(super) is_skinned: bool,
	/// 메시 노드에 덮을 칸. (translation, rotation, scale)
	pub(super) node: Value,
	/// 판마다 메시와 노드를 따로 두고 장면에는 거꾸로 늘어놓을지. (노드 번호 차례와 장면 나무의 차례가 다른 GLB, 스킨은 없다)
	pub(super) is_split: bool,
}

//==============================================================================
/// 시험 모형의 바이너리 덩어리와 그 접근자.
//==============================================================================
#[derive(Default)]
struct BinaryBuilder {
	binary: Vec<u8>,
	buffer_views: Vec<Value>,
	accessors: Vec<Value>,
}

impl BinaryBuilder {
	//==============================================================================
	/// 바이트를 담고 bufferView 차례를 돌려준다.
	//==============================================================================
	fn add_bytes(&mut self, bytes: &[u8]) -> usize {
		self.buffer_views.push(json!({ "buffer": 0, "byteOffset": self.binary.len(), "byteLength": bytes.len() }));
		self.binary.extend_from_slice(bytes);
		self.binary.resize(self.binary.len().next_multiple_of(4), 0);
		self.buffer_views.len() - 1
	}

	//==============================================================================
	/// 접근자를 담고 차례를 돌려준다.
	//==============================================================================
	fn add_accessor(&mut self, bytes: &[u8], component_type: u32, type_name: &str, count: usize) -> usize {
		let buffer_view = self.add_bytes(bytes);
		self.accessors.push(json!({ "bufferView": buffer_view, "componentType": component_type, "count": count, "type": type_name }));
		self.accessors.len() - 1
	}

	//==============================================================================
	/// 실수 접근자를 담는다.
	//==============================================================================
	fn add_floats(&mut self, values: &[f64], type_name: &str, size: usize) -> usize {
		let bytes: Vec<u8> = values.iter().flat_map(|value| (*value as f32).to_le_bytes()).collect();
		self.add_accessor(&bytes, 5126, type_name, values.len() / size)
	}
}

//==============================================================================
/// 판마다 프리미티브 하나인 GLB. (노멀은 준 값을 그대로, 그림은 PNG 로 담는다)
/// - extra 의 칸(textures, samplers, extensions, extensionsUsed)은 glTF 의 뿌리에 얹는다.
/// - is_skinned 는 TestLayout 의 것이다.
//==============================================================================
pub(super) fn create_mtoon_glb(plates: &[TestPlate], materials: &[Value], images: &[MtoonPixels], extra: &Value, is_skinned: bool) -> Vec<u8> {
	create_mtoon_glb_with_layout(plates, materials, images, extra, &TestLayout { is_skinned, ..TestLayout::default() })
}

//==============================================================================
/// 노드 꼴까지 정한 시험 GLB.
//==============================================================================
pub(super) fn create_mtoon_glb_with_layout(plates: &[TestPlate], materials: &[Value], images: &[MtoonPixels], extra: &Value, layout: &TestLayout) -> Vec<u8> {
	let is_skinned = layout.is_skinned;
	const FACES: [[[f64; 3]; 3]; 6] = [
		[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
		[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
		[[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
		[[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
		[[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
		[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
	];
	let mut builder = BinaryBuilder::default();
	let position_scale = if is_skinned { 100.0 } else { 1.0 };
	let mut primitives = Vec::new();
	for plate in plates.iter() {
		let half = plate.size / 2.0;
		let corners = [[-half, -half], [half, -half], [half, half], [-half, half]];
		let faces = if plate.is_box { &FACES[..] } else { &FACES[..1] };
		let depth = if plate.is_box { half } else { 0.0 };
		let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
		for (face_index, [right, up, normal]) in faces.iter().enumerate() {
			for [x, y] in corners.iter() {
				for axis in 0..3 {
					let center = if axis < 2 { plate.center[axis] } else { 0.0 };
					positions.push((center + right[axis] * x + up[axis] * y + normal[axis] * depth) * position_scale);
				}
				normals.extend_from_slice(if plate.is_box { normal } else { &plate.normal });
			}
			indices.extend([0u16, 1, 2, 0, 2, 3].iter().map(|index| face_index as u16 * 4 + index));
		}
		let vertex_count = positions.len() / 3;
		let is_upper_list: Vec<bool> = positions.chunks(3).map(|position| plate.is_box && position[1] > plate.center[1] * position_scale).collect();
		let mut attributes = json!({
			"POSITION": builder.add_floats(&positions, "VEC3", 3),
			"NORMAL": builder.add_floats(&normals, "VEC3", 3),
			"TEXCOORD_0": builder.add_floats(&[0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0].repeat(faces.len()), "VEC2", 2)
		});
		if let Some(color) = plate.color {
			attributes["COLOR_0"] = json!(builder.add_floats(&color.repeat(vertex_count), "VEC4", 4));
		}
		if is_skinned {
			attributes["JOINTS_0"] = json!(builder.add_accessor(&is_upper_list.iter().flat_map(|is_upper| [u8::from(*is_upper), 0, 0, 0]).collect::<Vec<u8>>(), 5121, "VEC4", vertex_count));
			attributes["WEIGHTS_0"] = json!(builder.add_floats(&[1.0, 0.0, 0.0, 0.0].repeat(vertex_count), "VEC4", 4));
		}
		let index_bytes: Vec<u8> = indices.iter().flat_map(|index| index.to_le_bytes()).collect();
		let mut primitive = json!({ "attributes": attributes, "indices": builder.add_accessor(&index_bytes, 5123, "SCALAR", indices.len()), "material": plate.material });
		if let Some(morph) = plate.morph {
			let position_deltas: Vec<f64> = is_upper_list.iter().flat_map(|is_upper| morph.map(|value| if *is_upper { value * position_scale } else { 0.0 })).collect();
			primitive["targets"] = json!([{ "POSITION": builder.add_floats(&position_deltas, "VEC3", 3), "NORMAL": builder.add_floats(&[0.0, 0.0, 1.0].repeat(vertex_count), "VEC3", 3) }]);
		}
		primitives.push(primitive);
	}
	let target_names = json!({ "targetNames": ["raise"] });
	let create_node = |name: String, mesh_index: usize| -> Value {
		let mut node = json!({ "name": name, "mesh": mesh_index });
		for (name, value) in layout.node.as_object().into_iter().flatten() {
			node[name.as_str()] = value.clone();
		}
		node
	};
	let mut json = json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [create_node(String::from("plates"), 0)], "materials": materials });
	if layout.is_split {
		json["nodes"] = (0..primitives.len()).map(|index| create_node(format!("plate{index}"), index)).collect();
		json["scenes"] = json!([{ "nodes": (0..primitives.len()).rev().collect::<Vec<usize>>() }]);
		json["meshes"] = primitives.into_iter().map(|primitive| json!({ "primitives": [primitive], "extras": target_names })).collect();
	}
	else {
		json["meshes"] = json!([{ "primitives": primitives, "extras": target_names }]);
	}
	if is_skinned {
		json["nodes"] = json!([{ "name": "plates", "mesh": 0, "skin": 0 }, { "name": "root", "scale": [0.01, 0.01, 0.01], "children": [2] }, { "name": "bend" }]);
		json["scenes"] = json!([{ "nodes": [0, 1] }]);
		let identity: Vec<f64> = (0..16).map(|index| if index % 5 == 0 { 1.0 } else { 0.0 }).collect();
		json["skins"] = json!([{ "joints": [1, 2], "inverseBindMatrices": builder.add_floats(&identity.repeat(2), "MAT4", 16) }]);
	}
	if !images.is_empty() {
		let image_list: Vec<Value> = images.iter().map(|pixels| {
			let mut bytes = std::io::Cursor::new(Vec::new());
			image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.data.clone()).expect("그림").write_to(&mut bytes, image::ImageFormat::Png).expect("PNG");
			json!({ "mimeType": "image/png", "bufferView": builder.add_bytes(&bytes.into_inner()) })
		}).collect();
		json["textures"] = (0..images.len()).map(|image_index| json!({ "source": image_index })).collect();
		json["images"] = Value::Array(image_list);
	}
	for (name, value) in extra.as_object().into_iter().flatten() {
		json[name.as_str()] = value.clone();
	}
	json["accessors"] = Value::Array(builder.accessors);
	json["bufferViews"] = Value::Array(builder.buffer_views);
	json["buffers"] = json!([{ "byteLength": builder.binary.len() }]);
	let mut json_bytes = json.to_string().into_bytes();
	json_bytes.resize(json_bytes.len().next_multiple_of(4), b' ');
	let mut bytes = Vec::new();
	for value in [0x46546c67, 2, 28 + json_bytes.len() as u32 + builder.binary.len() as u32, json_bytes.len() as u32, 0x4e4f534a] {
		bytes.extend_from_slice(&value.to_le_bytes());
	}
	bytes.extend_from_slice(&json_bytes);
	bytes.extend_from_slice(&(builder.binary.len() as u32).to_le_bytes());
	bytes.extend_from_slice(&0x004e4942u32.to_le_bytes());
	bytes.extend_from_slice(&builder.binary);
	bytes
}

//==============================================================================
/// VRMC_materials_mtoon 을 단 재질.
//==============================================================================
pub(super) fn create_mtoon_material(extension: Value, material: Value) -> Value {
	let mut material = if material.is_null() { json!({}) } else { material };
	let mut extension = extension;
	extension["specVersion"] = json!("1.0");
	if material["extensions"].is_null() {
		material["extensions"] = json!({});
	}
	material["extensions"]["VRMC_materials_mtoon"] = extension;
	material
}

//==============================================================================
/// 재질 하나를 판 하나로 읽은 결과.
//==============================================================================
struct ReadResult {
	arrays: MtoonMeshArrays,
	/// MToon 이 아니면 기본값. (is_mtoon 이 false)
	mtoon: MtoonDescription,
	is_mtoon: bool,
	draw_options: MtoonRangeDrawOptions,
}

//==============================================================================
/// 재질 하나를 판 하나로 읽기.
//==============================================================================
fn read_material_with(material: Value, extra: &Value, color: Option<[f64; 4]>) -> ReadResult {
	let images = vec![MtoonPixels { width: 1, height: 1, data: vec![255; 4] }; 8];
	let glb = create_mtoon_glb(&[TestPlate { color, ..TestPlate::default() }], &[material], &images, extra, false);
	let arrays = read_glb_arrays_with_mtoon(&glb, None, Some(ColorSpace::Gamma), None).expect("읽기");
	let mtoon = arrays.material_ranges[0].mtoon.clone();
	let draw_options = arrays.material_ranges[0].draw_options;
	ReadResult { arrays, is_mtoon: mtoon.is_some(), mtoon: mtoon.unwrap_or_default(), draw_options }
}

//==============================================================================
/// 1.0 확장과 glTF 재질을 읽기.
//==============================================================================
fn read_mtoon(extension: Value, material: Value) -> ReadResult {
	read_material_with(create_mtoon_material(extension, material), &Value::Null, None)
}

//==============================================================================
/// 수 여럿을 견준다.
//==============================================================================
fn check_near(actual_values: &[f64], expected_values: &[f64], tolerance: f64, message: &str) {
	assert_eq!(actual_values.len(), expected_values.len(), "{message} 의 길이");
	for (actual, expected) in actual_values.iter().zip(expected_values.iter()) {
		assert!((actual - expected).abs() <= tolerance, "{message}: {actual_values:?} (바란 것 {expected_values:?})");
	}
}

//==============================================================================
/// 텍스처의 그림 차례.
//==============================================================================
fn read_index(texture: Option<MtoonTexture>) -> Option<usize> {
	texture.map(|texture| texture.image_index)
}

//==============================================================================
/// MToon 을 따르지 않으면 확장이 있어도 확장이 없는 것과 같고, 확장이 없는 재질은 따라 읽어도 is_material_followed 와 같다.
//==============================================================================
#[test]
fn unfollowed_reading_is_unchanged() {
	let plain_material = json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.4, 0.3, 1] }, "emissiveFactor": [0.2, 0.1, 0] });
	let extended_material = create_mtoon_material(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.01 }), plain_material.clone());
	let plate = TestPlate { color: Some([0.5, 1.0, 1.0, 1.0]), ..TestPlate::default() };
	let extended_glb = create_mtoon_glb(&[plate], &[extended_material], &[], &Value::Null, false);
	let plain_glb = create_mtoon_glb(&[plate], &[plain_material], &[], &Value::Null, false);
	let read = |glb: &[u8], read_options: Option<ToonGlbReadOptions>| -> ToonMeshArrays { read_glb_arrays_with_options(glb, None, Some(ColorSpace::Gamma), read_options.as_ref()).expect("읽기") };
	let surface_options = ToonGlbReadOptions { is_material_followed: true, ..ToonGlbReadOptions::default() };
	let followed = read_glb_arrays_with_mtoon(&plain_glb, None, Some(ColorSpace::Gamma), None).expect("읽기");
	assert!(followed.material_ranges[0].mtoon.is_none());
	assert_eq!(Some(followed.material_ranges[0].draw_options.surface_options), followed.arrays.material_ranges[0].draw_options);
	for (first, second) in [
		(read(&extended_glb, None), read(&plain_glb, None)),
		(read(&extended_glb, Some(surface_options)), read(&plain_glb, Some(surface_options))),
		(followed.arrays, read(&plain_glb, Some(surface_options))),
	] {
		assert_eq!(first.vertex_data, second.vertex_data);
		assert_eq!(first.index_data, second.index_data);
		assert_eq!(first.uv_data, second.uv_data);
		assert_eq!(first.outline_index_data, second.outline_index_data);
		assert_eq!(first.material_ranges[0].draw_options, second.material_ranges[0].draw_options);
	}
}

//==============================================================================
/// 명세의 기본값.
//==============================================================================
#[test]
fn empty_extension_uses_spec_defaults() {
	let ReadResult { arrays, mtoon, is_mtoon, draw_options } = read_mtoon(json!({}), Value::Null);
	assert!(is_mtoon);
	assert_eq!(mtoon, MtoonDescription::default());
	assert_eq!((mtoon.shade_color_factor, mtoon.shading_shift_factor, mtoon.shading_toony_factor, mtoon.gi_equalization_factor), ([0.0; 3], 0.0, 0.9, 0.9));
	assert_eq!((mtoon.matcap_factor, mtoon.parametric_rim_color_factor, mtoon.parametric_rim_fresnel_power_factor, mtoon.rim_lighting_mix_factor), ([1.0; 3], [0.0; 3], 5.0, 1.0));
	assert_eq!((mtoon.outline_width_mode, mtoon.outline_lighting_mix_factor), (MtoonOutlineWidthMode::None, 1.0));
	assert_eq!((mtoon.matcap_lighting_mix_factor, mtoon.is_matcap_rim_multiplied, mtoon.outline_width_channel, mtoon.outline_scaled_max_distance, mtoon.light_color_attenuation_factor), (1.0, true, 1, None, 0.0));
	assert!(arrays.arrays.outline_index_data.is_empty());
	// 쓰지 않는 칸은 기본값 그대로다.
	let surface_options = ToonRangeDrawOptions { index_count: 6, is_alpha_ignored: draw_options.surface_options.is_alpha_ignored, ..ToonRangeDrawOptions::default() };
	assert_eq!(draw_options, MtoonRangeDrawOptions { surface_options, ..MtoonRangeDrawOptions::default() });
}

//==============================================================================
/// 그늘 띠. (램프 칸 clamp((x - 자리 + 부드러움) / 부드러움), x = (dot x 0.5 + 0.5) + shade_offset 이 명세의 linearstep 과 같다)
//==============================================================================
#[test]
fn shade_ramp_matches_linearstep() {
	for (shift, toony) in [(0.0, 0.9), (-0.3, 0.5), (0.4, 0.0), (0.1, 1.0)] {
		let ReadResult { mtoon, draw_options, .. } = read_mtoon(json!({ "shadingShiftFactor": shift, "shadingToonyFactor": toony, "shadeColorFactor": [0.5, 0.25, 0] }), Value::Null);
		let mut light_response = ToonLightResponse::default();
		apply_mtoon_light_response(&mut light_response, &mtoon);
		let ramp = light_response.get_shade_ramp();
		check_near(&ramp.colors[0], &[0.5, 0.25, 0.0], 1e-9, "그늘 칸 색");
		check_near(&ramp.colors[1], &[1.0; 3], 1e-9, "밝은 칸 색");
		assert!(ramp.is_half_lambert);
		for dot in [-1.0, -0.6, -0.2, 0.013, 0.35, 0.72, 1.0f64] {
			let x = dot * 0.5 + 0.5 + draw_options.shade_offset;
			let actual = ((x - ramp.positions[1] + ramp.feathers[1]) / ramp.feathers[1].max(1e-9)).clamp(0.0, 1.0);
			let start = -1.0 + toony;
			let end = f64::max(1.0 - toony, start + 1e-9);
			let expected = ((dot + shift - start) / (end - start)).clamp(0.0, 1.0);
			check_near(&[actual], &[expected], 1e-6, &format!("띠 shift {shift} toony {toony} dot {dot}"));
		}
	}
}

//==============================================================================
/// 그늘 색의 길. (같은 그림이면 램프, 다르거나 바탕보다 밝으면 그늘 색 텍스처)
//==============================================================================
#[test]
fn shade_color_path() {
	let base = json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.5, 0.4, 1] } });
	let textured = json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.5, 0.4, 1], "baseColorTexture": { "index": 1 } } });
	let ratio_shade = resolve_mtoon_shade(&read_mtoon(json!({ "shadeColorFactor": [0.4, 0.25, 0.1] }), base.clone()).mtoon);
	check_near(&ratio_shade.ramp_color, &[0.5, 0.5, 0.25], 1e-9, "그늘 색 / 바탕색");
	assert!(!ratio_shade.is_texture_used);
	assert!(!resolve_mtoon_shade(&read_mtoon(json!({ "shadeMultiplyTexture": { "index": 1 }, "shadeColorFactor": [0.4, 0.25, 0.1] }), textured.clone()).mtoon).is_texture_used);
	let other_shade = read_mtoon(json!({ "shadeMultiplyTexture": { "index": 2 }, "shadeColorFactor": [0.4, 0.25, 0.1] }), textured);
	assert!(resolve_mtoon_shade(&other_shade.mtoon).is_texture_used);
	assert_eq!(other_shade.draw_options.shade_color_blend, ToonShadeColorBlend::Replace);
	assert!(resolve_mtoon_shade(&read_mtoon(json!({ "shadeColorFactor": [1, 1, 1] }), base.clone()).mtoon).is_texture_used);
	check_near(&[resolve_mtoon_shade(&read_mtoon(json!({ "shadeColorFactor": [0.8, 0.5, 0.4] }), base).mtoon).ramp_color[0]], &[0.98], 1e-9, "같은 색의 그늘은 휘도 한도");
}

//==============================================================================
/// 빛남, 꼭짓점 색, 노멀, 매트캡, 림.
//==============================================================================
#[test]
fn surface_values_are_converted() {
	let material = create_mtoon_material(
		json!({ "matcapTexture": { "index": 3 }, "matcapFactor": [0.5, 0.5, 1], "parametricRimColorFactor": [0.3, 0.2, 0.1], "parametricRimFresnelPowerFactor": 3, "rimLightingMixFactor": 0.25, "rimMultiplyTexture": { "index": 4 } }),
		json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.5, 0.5, 1], "baseColorTexture": { "index": 0 } }, "emissiveFactor": [0.5, 0, 0.25], "emissiveTexture": { "index": 1 }, "normalTexture": { "index": 2, "scale": 0.7 } }));
	let ReadResult { arrays, mtoon, draw_options, .. } = read_material_with(material.clone(), &Value::Null, Some([0.1, 0.1, 0.1, 1.0]));
	check_near(&draw_options.emissive_color, &[0.5f64.powf(1.0 / 2.2), 0.0, 0.25f64.powf(1.0 / 2.2)], 1e-9, "빛남 색은 sRGB");
	assert_eq!((draw_options.normal_scale, draw_options.matcap_blend), (0.7, ToonMatcapBlend::Add));
	assert_eq!((read_index(mtoon.matcap_texture), read_index(mtoon.rim_multiply_texture)), (Some(3), Some(4)));
	assert_eq!(arrays.arrays.vertex_data, read_material_with(material, &Value::Null, Some([1.0; 4])).arrays.arrays.vertex_data, "꼭짓점 색은 읽지 않음");
	let mut light_response = ToonLightResponse::default();
	apply_mtoon_light_response(&mut light_response, &mtoon);
	assert_eq!((light_response.get_rim_light().color, light_response.get_rim_light().power), ([0.3, 0.2, 0.1], 3.0));
	let usage_amount = light_response.get_light_color_usage_amount();
	assert_eq!((usage_amount.rim, usage_amount.matcap), (0.25, 0.25));
}

//==============================================================================
/// 빛남 세기. (KHR_materials_emissive_strength)
//==============================================================================
#[test]
fn emissive_strength_becomes_intensity() {
	let read_strong = |mut material: Value, strength: f64| -> MtoonRangeDrawOptions {
		material["extensions"] = json!({ "KHR_materials_emissive_strength": { "emissiveStrength": strength } });
		read_mtoon(json!({}), material).draw_options
	};
	let strong = read_strong(json!({ "emissiveFactor": [0.5, 0.5, 0.5] }), 3.0);
	assert_eq!((strong.emissive_intensity, strong.read_draw_options().emissive_intensity), (3.0, 3.0), "빛남 세기");
	check_near(&strong.emissive_color, &[0.5f64.powf(1.0 / 2.2); 3], 1e-9, "빛남 색은 그대로");
	assert_eq!(read_strong(json!({}), 3.0).emissive_intensity, 1.0, "빛남이 없으면 기본값");
}

//==============================================================================
/// 비침의 차례.
//==============================================================================
#[test]
fn transparent_queue_order() {
	let read_queue = |extension: Value| -> (i32, Option<bool>, f64, ToonBlendMode) {
		let draw_options = read_mtoon(extension, json!({ "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorFactor": [1, 1, 1, 0.5] } })).draw_options;
		(draw_options.render_queue, draw_options.depth_write, draw_options.surface_options.alpha, draw_options.surface_options.blend_mode)
	};
	assert_eq!(read_queue(json!({})), (3000, None, 0.5, ToonBlendMode::Premultiplied));
	assert_eq!(read_queue(json!({ "renderQueueOffsetNumber": -4 })).0, 2996);
	assert_eq!(read_queue(json!({ "renderQueueOffsetNumber": 4 })).0, 3000);
	assert_eq!(read_queue(json!({ "transparentWithZWrite": true, "renderQueueOffsetNumber": 12 })), (2510, Some(true), 0.5, ToonBlendMode::Premultiplied));
	let opaque = read_mtoon(json!({ "transparentWithZWrite": true, "renderQueueOffsetNumber": 3 }), json!({ "alphaMode": "MASK", "alphaCutoff": 0.4, "doubleSided": true })).draw_options;
	assert_eq!((opaque.render_queue, opaque.depth_write, opaque.surface_options.alpha_cutoff, opaque.surface_options.cull_mode), (-1, None, 0.4, CullMode::Off));
}

//==============================================================================
/// 바깥선 껍데기. (프리미티브마다 제 자리, 노드 껍데기에는 들지 않음, 이어 붙이기, 뼈대 메시의 굵기)
//==============================================================================
#[test]
fn outline_shells_are_built_per_primitive() {
	let outlined = create_mtoon_material(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.05, "outlineColorFactor": [0.25, 0, 0], "outlineLightingMixFactor": 0.5 }), Value::Null);
	let plates = [0, 1, 0].iter().enumerate().map(|(plate_index, material)| TestPlate { center: [plate_index as f64 * 2.0, 0.0], material: *material, ..TestPlate::default() }).collect::<Vec<TestPlate>>();
	let glb = create_mtoon_glb(&plates, &[outlined.clone(), json!({})], &[], &Value::Null, false);
	let read = |outline_options: Option<&ToonOutlineOptions>| -> MtoonMeshArrays { read_glb_arrays_with_mtoon(&glb, outline_options, Some(ColorSpace::Gamma), None).expect("읽기") };
	let mesh_arrays = read(None);
	let arrays = &mesh_arrays.arrays;
	let options_list: Vec<MtoonRangeDrawOptions> = mesh_arrays.material_ranges.iter().map(|range| range.draw_options).collect();
	assert_eq!(options_list.iter().map(|options| options.surface_options.has_outline).collect::<Vec<bool>>(), [true, false, true]);
	let shell_count = options_list[0].outline_index_count;
	assert!(shell_count >= 6);
	assert_eq!((options_list[0].outline_index_start, options_list[2].outline_index_start), (0, shell_count));
	assert_eq!(arrays.outline_index_data.len(), shell_count * 2);
	check_near(&[(arrays.outline_vertex_data[2] - arrays.outline_base_data[2]) as f64], &[0.05], 1e-6, "굵기는 미터");
	check_near(&options_list[0].outline_color.expect("선 색"), &[0.25f64.powf(1.0 / 2.2), 0.0, 0.0, 1.0], 1e-9, "선 색은 sRGB");
	assert_eq!(options_list[0].outline_base_color_blend, 0.5);
	// 그리기 꼴로 지어도 껍데기 자리와 색이 그대로다.
	let draw_options = options_list[2].read_draw_options();
	assert_eq!((draw_options.has_outline, draw_options.outline_index_start, draw_options.outline_index_count, draw_options.outline_color), (true, shell_count, shell_count, options_list[2].outline_color));
	let mut light_response = ToonLightResponse::default();
	apply_mtoon_light_response(&mut light_response, mesh_arrays.material_ranges[0].mtoon.as_ref().expect("서술"));
	assert_eq!(light_response.get_light_color_usage_amount().outline, 0.5);
	assert!(read(Some(&ToonOutlineOptions { width: 0.0, ..ToonOutlineOptions::default() })).arrays.outline_index_data.is_empty(), "굵기 0 이면 짓지 않음");
	let node_arrays = read(Some(&ToonOutlineOptions { width: 0.1, added_parts: vec![String::from("plates")], ..ToonOutlineOptions::default() }));
	assert_eq!(node_arrays.arrays.outline_index_data.len(), shell_count * 3, "노드 껍데기는 나머지 재질만");
	let part_arrays = read_glb_node_arrays_with_mtoon(&glb, None, Some(ColorSpace::Gamma), None).expect("읽기");
	for (part_range, range) in part_arrays["plates"].material_ranges.iter().zip(mesh_arrays.material_ranges.iter()) {
		assert_eq!((part_range.draw_options, &part_range.mtoon), (range.draw_options, &range.mtoon), "노드마다 읽기도 같음");
	}
	let combined = MtoonMeshArrays::combine(&[(&mesh_arrays, [0.0; 3]), (&mesh_arrays, [6.0, 0.0, 0.0])]);
	let start_list: Vec<usize> = combined.material_ranges.iter().map(|range| range.draw_options).filter(|options| options.surface_options.has_outline).map(|options| options.outline_index_start).collect();
	assert_eq!(start_list, [0, shell_count, shell_count * 2, shell_count * 3], "이어 붙인 껍데기 자리");
	assert_eq!(combined.arrays.outline_index_data.len(), shell_count * 4);
	assert_eq!(combined.material_ranges.iter().map(|range| range.draw_options.surface_options.index_start).collect::<Vec<usize>>(), [0, 6, 12, 18, 24, 30], "이어 붙인 몸 자리");
	assert!(combined.material_ranges.iter().zip(combined.arrays.material_ranges.iter()).all(|(range, arrays_range)| range.material_range.index_start == arrays_range.index_start && range.material_range.draw_options == arrays_range.draw_options), "배열의 재질 범위와 같음");
	// 뼈대 메시의 굵기는 쉬는 자세의 크기로 바꾼다. (위치 100 배, 본 0.01 배)
	let skinned_glb = create_mtoon_glb(&[TestPlate::default()], &[outlined], &[], &Value::Null, true);
	let skinned_arrays = read_glb_arrays_with_mtoon(&skinned_glb, None, Some(ColorSpace::Gamma), None).expect("읽기").arrays;
	check_near(&[(skinned_arrays.outline_vertex_data[2] - skinned_arrays.outline_base_data[2]) as f64], &[5.0], 1e-4, "뼈대 메시의 굵기");
}

//==============================================================================
/// 텍스처 흐름과 옮김, 못 옮긴 칸.
//==============================================================================
#[test]
fn uv_transform_and_scroll() {
	let transform = json!({ "offset": [0.5, 0], "rotation": PI / 2.0, "scale": [2, 4] });
	let transformed = json!({ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0, "extensions": { "KHR_texture_transform": transform } } } });
	let scrolled = read_mtoon(json!({ "uvAnimationScrollXSpeedFactor": 0.1, "uvAnimationScrollYSpeedFactor": 0.2 }), transformed.clone()).mtoon;
	check_near(&scrolled.uv_scroll_speed, &[0.8, -0.2], 1e-9, "흐름은 옮김의 돌림과 배를 거침");
	let rotated = read_mtoon(json!({ "uvAnimationRotationSpeedFactor": 1, "parametricRimLiftFactor": 0.2, "parametricRimColorFactor": [1, 1, 1] }), Value::Null).mtoon;
	assert!(rotated.unsupported_list.is_empty(), "돌림과 림 들기를 옮김 {:?}", rotated.unsupported_list);
	assert_eq!(rotated.uv_motion, Some(MtoonUvMotion::default()), "옮김이 없는 돌림");
	let mut lifted_response = ToonLightResponse::default();
	apply_mtoon_light_response(&mut lifted_response, &rotated);
	assert_eq!(lifted_response.get_rim_lift(), 0.2, "림 들기");
	// 구워진 옮김의 축과 중심. (u' = 0.5 + 4 v, v' = -2 u)
	let turned = read_mtoon(json!({ "uvAnimationRotationSpeedFactor": 1 }), transformed.clone()).mtoon.uv_motion.expect("움직임");
	check_near(&turned.pivot, &[2.5, -1.0], 1e-9, "돌림의 중심은 옮김을 거침");
	check_near(&turned.axes, &[0.0, -2.0, 4.0, 0.0], 1e-9, "돌림의 두 축");
	let masked = read_mtoon(json!({ "uvAnimationScrollXSpeedFactor": 0.1, "uvAnimationMaskTexture": { "index": 1 } }), Value::Null).mtoon;
	assert_eq!((masked.unsupported_list.len(), masked.uv_scroll_speed), (0, [0.1, 0.0]), "마스크가 있는 흐름");
	assert_eq!((read_index(masked.uv_animation_mask_texture), masked.uv_animation_mask_channel, masked.uv_motion.is_some(), scrolled.uv_motion), (Some(1), 2, true, None), "마스크는 B, 흐름만이면 uv_motion 이 없음");
	let still = read_mtoon(json!({ "uvAnimationMaskTexture": { "index": 1, "texCoord": 1 } }), Value::Null).mtoon;
	assert_eq!((still.uv_animation_mask_texture, still.uv_motion, still.unsupported_list.len()), (None, None, 0), "움직이지 않으면 마스크를 읽지 않음");
	let mixed = read_mtoon(json!({ "shadeMultiplyTexture": { "index": 1, "texCoord": 1 }, "rimMultiplyTexture": { "index": 2 } }), transformed).mtoon;
	assert_eq!(mixed.unsupported_list, ["shadeMultiplyTexture.texCoord", "rimMultiplyTexture.KHR_texture_transform"]);
	let shade_only = read_mtoon(json!({ "shadeMultiplyTexture": { "index": 1, "extensions": { "KHR_texture_transform": { "offset": [0.25, 0] } } } }), Value::Null);
	check_near(&[shade_only.arrays.arrays.uv_data[0] as f64], &[0.25], 1e-6, "그늘 텍스처의 옮김");
	assert!(shade_only.mtoon.unsupported_list.is_empty());
	let sampler = json!({ "textures": [{ "source": 5, "sampler": 0 }], "samplers": [{ "wrapS": 33071, "magFilter": 9728 }] });
	let sampled = read_material_with(create_mtoon_material(json!({}), json!({ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } })), &sampler, None).mtoon;
	assert_eq!(sampled.base_color_texture, Some(MtoonTexture { image_index: 5, is_repeated: false, is_filtered: false }));
}

//==============================================================================
/// 그림 다시 묶기.
//==============================================================================
#[test]
fn pixels_are_repacked() {
	let create_row = |data: &[u8]| -> MtoonPixels { MtoonPixels { width: data.len() as u32 / 4, height: 1, data: data.to_vec() } };
	let shift_pixels = create_row(&[128, 0, 0, 255]);
	let rim_pixels = create_row(&[255, 255, 255, 255, 0, 0, 0, 0]);
	let pack = |rim: Option<&MtoonPixels>, shift: Option<&MtoonPixels>, scale: f64, is_matcap_multiplied: bool| -> Option<Vec<u8>> { pack_mtoon_mask_pixels(rim, shift, scale, ColorSpace::Gamma, is_matcap_multiplied).map(|pixels| pixels.data) };
	assert_eq!(pack(Some(&rim_pixels), None, 1.0, true), Some(vec![255, 255, 255, 128, 255, 0, 0, 128]), "림 곱은 G 와 B");
	assert_eq!(pack(Some(&rim_pixels), None, 1.0, false), Some(vec![255, 255, 255, 128, 255, 0, 255, 128]), "0.x 의 림 곱은 G 만");
	assert_eq!(pack(None, Some(&shift_pixels), 1.0, true), Some(vec![255, 255, 255, 192]), "그늘 자리는 A");
	assert_eq!(pack(None, Some(&shift_pixels), -1.0, true), Some(vec![255, 255, 255, 64]), "배가 음수면 반대로");
	assert_eq!(pack(None, None, 1.0, true), None);
	assert_eq!(read_mtoon(json!({ "shadingShiftTexture": { "index": 0, "scale": -0.6 } }), Value::Null).draw_options.shade_grade_strength, 0.3);
	assert_eq!(read_mtoon_outline_width_pixels(&create_row(&[1, 77, 3, 4]), 1).data, [77, 77, 77, 255], "굵기는 G 를 R 로");
	assert_eq!(read_mtoon_outline_width_pixels(&create_row(&[11, 77, 3, 4]), 0).data, [11, 11, 11, 255], "0.x 의 굵기는 R");
	let factored = multiply_mtoon_pixels(&create_row(&[255, 128, 0, 9]), [0.5, 1.0, 1.0], ColorSpace::Gamma);
	assert_eq!(factored.data, [(0.5f64.powf(1.0 / 2.2) * 255.0).round() as u8, 128, 0, 9], "선형으로 곱하고 알파는 그대로");
}

//==============================================================================
/// 바탕빛 고르기와 장면 빛 베끼기.
//==============================================================================
#[test]
fn ambient_light_is_equalized_on_copy() {
	let mut scene_light = LightEnvironment::new();
	scene_light.set_light([0.0, -1.0, 0.0], [1.0, 0.9, 0.8], [0.4; 3], [0.2, 0.0, 0.0]);
	scene_light.set_fill_light([1.0, 0.0, 0.0], [0.1, 0.2, 0.3]);
	scene_light.set_point_lights(&[ToonPointLight { position: [1.0, 2.0, 3.0], color: [1.0, 0.0, 0.0], intensity: 2.0, range: 5.0, ..ToonPointLight::default() }]);
	scene_light.set_fog([0.1, 0.2, 0.3], 5.0, 50.0);
	let mut material_light = LightEnvironment::new();
	let (id, version, environment_version) = (material_light.get_id(), material_light.get_version(), material_light.get_environment_version());
	material_light.copy_from(&scene_light);
	assert_eq!((material_light.get_sun_color(), material_light.get_fill_light()), (scene_light.get_sun_color(), scene_light.get_fill_light()));
	assert_eq!(material_light.get_point_lights()[0].position, [1.0, 2.0, 3.0]);
	assert_eq!(format!("{:?}", material_light.get_fog()), format!("{:?}", scene_light.get_fog()));
	assert!(material_light.is_quality_following(QualityItem::PointLightLimit));
	assert_eq!(material_light.get_id(), id, "번호는 그대로");
	assert!(material_light.get_version() > version && material_light.get_environment_version() > environment_version, "판 번호는 오름");
	apply_mtoon_ambient_light(&mut material_light, &read_mtoon(json!({ "giEqualizationFactor": 0.5 }), Value::Null).mtoon);
	check_near(&material_light.get_sky_color(), &[0.35, 0.3, 0.3], 1e-9, "하늘색은 평균 쪽으로");
	check_near(&material_light.get_ground_color(), &[0.25, 0.1, 0.1], 1e-9, "땅색은 평균 쪽으로");
	assert_eq!(scene_light.get_sky_color(), [0.4; 3], "장면 빛은 그대로");
}

//==============================================================================
/// VRM 0.x 의 서술을 단 재질을 읽는다. (changes 의 칸이 기본 서술의 칸을 통째로 바꾼다)
//==============================================================================
fn read_legacy(changes: Value, material: Value) -> ReadResult {
	let mut properties = json!({
		"name": "skin",
		"shader": "VRM/MToon",
		"renderQueue": 3001,
		"floatProperties": { "_ShadeShift": -0.8, "_ShadeToony": 0.9, "_BlendMode": 3, "_CullMode": 0, "_IndirectLightIntensity": 0.3, "_RimFresnelPower": 4, "_RimLift": 0.1, "_RimLightingMix": 0.5, "_OutlineWidthMode": 1, "_OutlineWidth": 0.5, "_OutlineColorMode": 1, "_OutlineLightingMix": 0.75, "_UvAnimScrollX": 0.1, "_UvAnimScrollY": 0.2 },
		"vectorProperties": { "_Color": [0.5, 0.5, 0.5, 0.6], "_ShadeColor": [0.5, 0, 1, 1], "_RimColor": [1, 1, 1, 1], "_OutlineColor": [0, 0.5, 0, 1], "_EmissionColor": [0.1, 0, 0, 1] },
		"textureProperties": { "_MainTex": 0, "_ShadeTexture": 1, "_SphereAdd": 2, "_RimTexture": 3 }
	});
	for (name, value) in changes.as_object().into_iter().flatten() {
		properties[name.as_str()] = value.clone();
	}
	read_material_with(if material.is_null() { json!({}) } else { material }, &json!({ "extensions": { "VRM": { "materialProperties": [properties] } } }), None)
}

//==============================================================================
/// sRGB 를 선형으로.
//==============================================================================
fn decode(value: f64) -> f64 {
	((value + 0.055) / 1.055).powf(2.4)
}

//==============================================================================
/// VRM 0.x 의 값이 1.0 의 값으로.
//==============================================================================
#[test]
fn legacy_values_are_converted() {
	let ReadResult { arrays, mtoon, draw_options, .. } = read_legacy(Value::Null, Value::Null);
	let range = &arrays.material_ranges[0].material_range;
	// 띠의 두 끝: dot = -1 + toony - shift 와 1 - toony - shift.
	check_near(&[-1.0 + mtoon.shading_toony_factor - mtoon.shading_shift_factor, 1.0 - mtoon.shading_toony_factor - mtoon.shading_shift_factor], &[-0.8, 1.0 + 0.9 * (-0.8 - 1.0)], 1e-9, "0.x 띠의 두 끝");
	check_near(&mtoon.shade_color_factor, &[decode(0.5), 0.0, 1.0], 1e-9, "0.x 그늘 색은 sRGB");
	check_near(&range.base_color_factor, &[decode(0.5), decode(0.5), decode(0.5), 0.6], 1e-9, "0.x 바탕색과 불투명도");
	assert_eq!(mtoon.emissive_factor, [0.1, 0.0, 0.0], "0.x 빛남은 선형");
	assert_eq!([mtoon.base_color_texture, mtoon.shade_multiply_texture, mtoon.matcap_texture, mtoon.rim_multiply_texture].map(read_index), [Some(0), Some(1), Some(2), Some(3)]);
	check_near(&[mtoon.gi_equalization_factor, mtoon.outline_width_factor], &[0.7, 0.005], 1e-9, "0.x 바탕빛과 센티미터 굵기");
	assert_eq!((mtoon.outline_lighting_mix_factor, mtoon.rim_lighting_mix_factor, mtoon.uv_scroll_speed), (0.75, 0.5, [0.1, -0.2]));
	assert_eq!((draw_options.render_queue, draw_options.depth_write, draw_options.surface_options.cull_mode), (2501, Some(true), CullMode::Off), "0.x 깊이를 쓰는 비침 (혼자면 첫 자리)");
	// 매트캡은 빛과 림 곱을 받지 않는다.
	let mut light_response = ToonLightResponse::default();
	apply_mtoon_light_response(&mut light_response, &mtoon);
	let usage_amount = light_response.get_light_color_usage_amount();
	assert_eq!((usage_amount.rim, usage_amount.matcap, mtoon.is_matcap_rim_multiplied, mtoon.outline_width_channel), (0.5, 0.0, false, 0));
	let screen = read_legacy(json!({ "floatProperties": { "_OutlineWidthMode": 2, "_OutlineWidth": 1, "_OutlineColorMode": 0 } }), Value::Null).mtoon;
	assert_eq!((screen.outline_width_mode, screen.outline_width_factor, screen.outline_lighting_mix_factor), (MtoonOutlineWidthMode::ScreenCoordinates, 0.005, 0.0));
	assert_eq!((screen.outline_scaled_max_distance, mtoon.outline_scaled_max_distance), (Some(1.0), None));
}

//==============================================================================
/// VRM 0.x 의 서술이 glTF 재질을 덮고, 없는 칸은 glTF 재질, 그것도 없으면 0.x 셰이더의 기본값이다.
//==============================================================================
#[test]
fn legacy_properties_cover_gltf_material() {
	let fallback_material = json!({ "pbrMetallicRoughness": { "baseColorFactor": [1, 0, 0, 1], "baseColorTexture": { "index": 6 } }, "emissiveFactor": [1, 1, 1], "doubleSided": false, "alphaCutoff": 0.9 });
	let covered = read_legacy(Value::Null, fallback_material.clone());
	check_near(&covered.arrays.material_ranges[0].material_range.base_color_factor[..3], &[decode(0.5); 3], 1e-9, "서술의 바탕색이 먼저");
	assert_eq!((read_index(covered.mtoon.base_color_texture), covered.mtoon.emissive_factor, covered.draw_options.surface_options.cull_mode), (Some(0), [0.1, 0.0, 0.0], CullMode::Off));
	let uncovered = read_legacy(json!({ "floatProperties": {}, "vectorProperties": {}, "textureProperties": {} }), fallback_material);
	assert_eq!((uncovered.arrays.material_ranges[0].material_range.base_color_factor, read_index(uncovered.mtoon.base_color_texture), uncovered.mtoon.emissive_factor, uncovered.draw_options.surface_options.cull_mode), ([1.0, 0.0, 0.0, 1.0], Some(6), [1.0; 3], CullMode::Back));
	check_near(&uncovered.mtoon.shade_color_factor, &[0.97, 0.81, 0.86].map(decode), 1e-9, "0.x 그늘 색 기본값");
	assert_eq!((uncovered.mtoon.rim_lighting_mix_factor, uncovered.mtoon.parametric_rim_fresnel_power_factor, uncovered.mtoon.outline_width_mode, uncovered.mtoon.outline_lighting_mix_factor), (0.0, 1.0, MtoonOutlineWidthMode::None, 0.0));
	check_near(&[uncovered.mtoon.shading_toony_factor, uncovered.mtoon.shading_shift_factor], &[0.95, -0.05], 1e-9, "0.x 띠 기본값");
	let shadeless = read_legacy(json!({ "textureProperties": { "_MainTex": 4 } }), Value::Null).mtoon;
	assert_eq!(read_index(shadeless.shade_multiply_texture), Some(4), "0.x 그늘 그림이 없으면 바탕 그림");
	assert!(!resolve_mtoon_shade(&shadeless).is_texture_used);
	let graded = read_legacy(json!({ "floatProperties": { "_ReceiveShadowRate": 0 }, "textureProperties": { "_ShadingGradeTexture": 1, "_ReceiveShadowTexture": 2 } }), Value::Null);
	assert!(graded.draw_options.read_draw_options().receives_shadow, "0.x 는 늘 그림자를 받음");
	assert_eq!(graded.mtoon.unsupported_list, ["_ShadingGradeTexture", "_ReceiveShadowTexture"]);
	assert!(!read_legacy(json!({ "shader": "VRM/UnlitTexture" }), Value::Null).is_mtoon);
	assert!(!read_legacy(json!({ "shader": "VRM_USE_GLTFSHADER" }), Value::Null).is_mtoon);
	assert_eq!(read_legacy(Value::Null, create_mtoon_material(json!({ "shadingToonyFactor": 0.2 }), Value::Null)).mtoon.shading_toony_factor, 0.2, "1.0 이 먼저");
}

//==============================================================================
/// VRM 0.x 의 UV 옮김과 흐름, 그리기 차례. (옮김은 _MainTex 의 벡터이고 V 를 뒤집는다, 흐름은 옮김보다 나중, 돌림은 1 초의 바퀴 수, 차례는 늘어놓은 자리)
//==============================================================================
#[test]
fn legacy_uv_and_render_queue() {
	let tiled = read_legacy(json!({ "floatProperties": { "_UvAnimScrollX": 0.1, "_UvAnimScrollY": 0.2, "_UvAnimRotation": 0.5 }, "vectorProperties": { "_MainTex": [0.25, 0.125, 2, 4] } }), Value::Null);
	assert_eq!(tiled.arrays.arrays.uv_data[..6], [0.25, 0.875, 2.25, 0.875, 2.25, -3.125]);
	assert_eq!(tiled.mtoon.uv_scroll_speed, [0.1, -0.2]);
	check_near(&[tiled.mtoon.uv_animation_rotation_speed_factor], &[PI], 1e-9, "0.x 의 돌림은 바퀴 수");
	assert!(tiled.mtoon.unsupported_list.is_empty(), "모든 그림이 같은 옮김 {:?}", tiled.mtoon.unsupported_list);
	assert_eq!(tiled.mtoon.uv_motion, Some(MtoonUvMotion { is_scrolled_first: true, ..MtoonUvMotion::default() }), "0.x 는 옮긴 UV 를 흐른 다음 돌림");
	let masked = read_legacy(json!({ "floatProperties": { "_UvAnimScrollX": 0.1, "_UvAnimRotation": 0.5 }, "textureProperties": { "_UvAnimMaskTexture": 5 } }), Value::Null).mtoon;
	assert_eq!((read_index(masked.uv_animation_mask_texture), masked.uv_animation_mask_channel, masked.unsupported_list), (Some(5), 0, vec![String::from("uvAnimationMaskTexture")]), "0.x 의 마스크는 R, 흐름과 돌림이 다 있으면 차례가 다름");
	let plates: Vec<TestPlate> = (0..5).map(|index| TestPlate { center: [index as f64, 0.0], material: index, ..TestPlate::default() }).collect();
	let properties_list: Vec<Value> = [(2, 2960), (2, 3000), (2, 2980), (3, 2540), (3, 2501)].iter().map(|(blend_mode, render_queue)| json!({ "shader": "VRM/MToon", "renderQueue": render_queue, "floatProperties": { "_BlendMode": blend_mode } })).collect();
	let glb = create_mtoon_glb(&plates, &vec![json!({}); 5], &[], &json!({ "extensions": { "VRM": { "materialProperties": properties_list } } }), false);
	let arrays = read_glb_arrays_with_mtoon(&glb, None, Some(ColorSpace::Gamma), None).expect("읽기");
	let queue_list: Vec<i32> = arrays.material_ranges.iter().map(|range| range.draw_options.render_queue).collect();
	assert_eq!(queue_list, [2998, 3000, 2999, 2502, 2501]);
}
