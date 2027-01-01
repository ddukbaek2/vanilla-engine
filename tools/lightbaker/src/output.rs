//==============================================================================
//! 구운 결과 쓰기. (두 엔진의 LightmapBake 가 읽는 폴더)
//! - lightmap.json, lightmap<번호>.ktx2(RGBA16F), lightmap<번호>.png(RGBM, 낮은 품질 단계용), lightmap<번호>_direction.png(방향), lightprobes.json(LightProbeGroup 의 자료 꼴), <모형>.lightmap.glb(펼친 glTF)
//! - KTX2 는 크로노스 KTX File Format Specification 2.0 의 꼴이다. (단계 하나, 초압축 없음, 데이터 꼴 설명은 Data Format Specification 1.3 의 기본 블록)
//! - 첫 줄이 V 0 이다. (엔진의 텍스처와 같다)
//==============================================================================
use crate::bake::{BakeResult, BakedAtlas, BakedProbes};
use crate::glb::write_glb_mesh;
use crate::scene::BakeScene;
use serde_json::{json, Value};
use std::path::Path;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// KTX2 의 표식.
const KTX2_IDENTIFIER: [u8; 12] = [0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A];
/// VK_FORMAT_R16G16B16A16_SFLOAT.
const VULKAN_FORMAT_RGBA16_FLOAT: u32 = 97;

//==============================================================================
/// 32 비트 실수를 16 비트로. (가까운 짝수로 반올림, 넘으면 가장 큰 값)
//==============================================================================
pub fn write_half(value: f32) -> u16 {
	let bits = value.to_bits();
	let sign = ((bits >> 16) & 0x8000) as u16;
	if value.is_nan() {
		return 0;
	}
	let magnitude = f32::from_bits(bits & 0x7FFF_FFFF);
	if magnitude >= 65520.0 {
		return sign | 0x7BFF;
	}
	// 작은 수의 간격은 2^-24 이고, 나머지는 지수마다 2^10 칸이다.
	let exponent = if magnitude < 6.103_515_6e-5 { -14 } else { ((bits >> 23) & 0xFF) as i32 - 127 };
	let scaled = magnitude * 2f32.powi(10 - exponent);
	let rounded = {
		let floor = scaled.floor();
		let rest = scaled - floor;
		if rest > 0.5 || (rest == 0.5 && floor % 2.0 == 1.0) { floor + 1.0 } else { floor }
	} as u32;
	// 가수의 숨은 1 이 지수 칸으로 올라가도록 더한다.
	sign | (rounded + (((exponent + 14) as u32) << 10)) as u16
}

//==============================================================================
/// RGBA16F 의 KTX2 파일.
//==============================================================================
pub fn write_ktx2(size: [u32; 2], color_list: &[[f32; 3]]) -> Vec<u8> {
	let descriptor_byte_count = 4 + 24 + 16 * 4;
	let descriptor_offset = 80 + 24;
	let key_value: &[u8] = b"KTXorientation\0rd\0";
	let key_value_offset = descriptor_offset + descriptor_byte_count;
	let key_value_byte_count = 4 + key_value.len().div_ceil(4) * 4;
	let level_offset = (key_value_offset + key_value_byte_count).div_ceil(16) * 16;
	let level_byte_count = color_list.len() * 8;
	let mut bytes = Vec::with_capacity(level_offset + level_byte_count);
	bytes.extend(KTX2_IDENTIFIER);
	for value in [VULKAN_FORMAT_RGBA16_FLOAT, 2, size[0], size[1], 0, 0, 1, 1, 0, descriptor_offset as u32, descriptor_byte_count as u32, key_value_offset as u32, key_value_byte_count as u32] {
		bytes.extend(value.to_le_bytes());
	}
	bytes.extend([0; 16]); // 초압축 자료의 자리와 길이.
	for value in [level_offset as u64, level_byte_count as u64, level_byte_count as u64] {
		bytes.extend(value.to_le_bytes());
	}
	// 데이터 꼴 설명: 꼴 RGBSDA, 원색 BT.709, 선형, 표본 넷. (실수라 부호와 실수 표시를 켠다)
	bytes.extend((descriptor_byte_count as u32).to_le_bytes());
	bytes.extend(0u32.to_le_bytes());
	bytes.extend((2u32 | ((descriptor_byte_count as u32 - 4) << 16)).to_le_bytes());
	bytes.extend([1, 1, 1, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0]);
	for (index, channel) in [0u32, 1, 2, 15].into_iter().enumerate() {
		bytes.extend((index as u32 * 16 | (15 << 16) | ((channel | 0xC0) << 24)).to_le_bytes());
		bytes.extend(0u32.to_le_bytes());
		bytes.extend((-1.0f32).to_bits().to_le_bytes());
		bytes.extend(1.0f32.to_bits().to_le_bytes());
	}
	bytes.extend((key_value.len() as u32).to_le_bytes());
	bytes.extend(key_value);
	bytes.resize(level_offset, 0);
	let one = write_half(1.0);
	for color in color_list {
		for value in [write_half(color[0]), write_half(color[1]), write_half(color[2]), one] {
			bytes.extend(value.to_le_bytes());
		}
	}
	bytes
}

//==============================================================================
/// RGBA 여덟 비트의 PNG 파일.
//==============================================================================
pub fn write_png(size: [u32; 2], pixels: &[u8]) -> Result<Vec<u8>, String> {
	let mut bytes = Vec::new();
	let mut encoder = png::Encoder::new(&mut bytes, size[0], size[1]);
	encoder.set_color(png::ColorType::Rgba);
	encoder.set_depth(png::BitDepth::Eight);
	encoder.write_header().and_then(|mut writer| writer.write_image_data(pixels)).map_err(|error| format!("PNG 를 쓰지 못했다. ({})", error))?;
	Ok(bytes)
}

//==============================================================================
/// RGBM 화소. (색 = rgb x 알파 x 범위, 범위는 이 장의 가장 큰 값이고 1 아래로는 내리지 않는다)
//==============================================================================
pub fn write_rgbm(color_list: &[[f32; 3]]) -> (f32, Vec<u8>) {
	let range = color_list.iter().flatten().copied().fold(1.0, f32::max);
	let pixels = color_list.iter().flat_map(|color| {
		let largest = color[0].max(color[1]).max(color[2]);
		let multiplier = (largest / range * 255.0).ceil().clamp(1.0, 255.0);
		let scale = 255.0 / (multiplier / 255.0 * range);
		[(color[0] * scale).round().clamp(0.0, 255.0) as u8, (color[1] * scale).round().clamp(0.0, 255.0) as u8, (color[2] * scale).round().clamp(0.0, 255.0) as u8, multiplier as u8]
	}).collect();
	(range, pixels)
}

//==============================================================================
/// 방향 화소. (벡터 = (바이트 - 128) / 127)
//==============================================================================
pub fn write_direction(direction_list: &[[f32; 3]]) -> Vec<u8> {
	direction_list.iter().flat_map(|direction| {
		let encode = |value: f32| (value * 127.0).round().clamp(-127.0, 127.0) as i32 + 128;
		[encode(direction[0]) as u8, encode(direction[1]) as u8, encode(direction[2]) as u8, 255]
	}).collect()
}

//==============================================================================
/// 자료에 적는 수. (유효 숫자 아홉, 32 비트 실수가 읽은 뒤에도 비트까지 같다)
//==============================================================================
fn read_json_number(value: f32) -> Value {
	Value::from(format!("{:.8e}", value).parse::<f64>().unwrap_or(0.0))
}

//==============================================================================
/// 라이트 프로브 자료. (LightProbeGroup::create_from_json_text 의 꼴)
//==============================================================================
pub fn write_probe_json(probes: &BakedProbes) -> String {
	let coefficients: Vec<Value> = probes.coefficient_list.iter().flatten().map(|value| read_json_number(*value)).collect();
	let mut data = json!({ "kind": "lightProbeGroup", "version": 1, "minimum": probes.grid.minimum, "spacing": probes.grid.spacing, "counts": probes.grid.counts, "coefficients": coefficients, "blocked": probes.blocked_list });
	if probes.has_baked_lights {
		data["hasBakedLights"] = json!(true);
	}
	data.to_string()
}

//==============================================================================
/// 결과 폴더 쓰기. (scene_folder 는 자료 파일이 든 폴더, 쓴 파일 이름을 돌려준다)
//==============================================================================
pub fn write_result(scene: &BakeScene, result: &BakeResult, scene_folder: &Path, output_folder: &Path) -> Result<Vec<String>, String> {
	std::fs::create_dir_all(output_folder).map_err(|error| format!("{} 폴더를 만들지 못했다. ({})", output_folder.display(), error))?;
	let file_list = create_result_files(scene, result, &|file_name| std::fs::read(scene_folder.join(file_name)).map_err(|error| format!("{} 을 읽지 못했다. ({})", file_name, error)))?;
	file_list.into_iter().map(|(name, bytes)| {
		std::fs::write(output_folder.join(&name), bytes).map_err(|error| format!("{} 을 쓰지 못했다. ({})", name, error))?;
		Ok(name)
	}).collect()
}

//==============================================================================
/// 결과 파일들 짓기. ((이름, 바이트) 목록, 펼친 glTF 를 다시 쓸 때 read_file 로 원래 파일을 읽는다)
//==============================================================================
pub fn create_result_files(scene: &BakeScene, result: &BakeResult, read_file: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<Vec<(String, Vec<u8>)>, String> {
	let mut file_list: Vec<(String, Vec<u8>)> = Vec::new();
	let mut add_file = |name: &str, bytes: Vec<u8>| file_list.push((String::from(name), bytes));
	let mut lightmap_values = Vec::new();
	for (atlas_index, BakedAtlas { size, color_list, direction_list, .. }) in result.atlas_list.iter().enumerate() {
		let size = [*size, *size];
		let color_name = format!("lightmap{}.ktx2", atlas_index);
		let rgbm_name = format!("lightmap{}.png", atlas_index);
		add_file(&color_name, write_ktx2(size, color_list));
		let (range, rgbm_pixels) = write_rgbm(color_list);
		add_file(&rgbm_name, write_png(size, &rgbm_pixels)?);
		let mut value = json!({ "width": size[0], "height": size[1], "color": color_name, "colorRgbm": rgbm_name, "rgbmRange": read_json_number(range) });
		if !direction_list.is_empty() {
			let direction_name = format!("lightmap{}_direction.png", atlas_index);
			add_file(&direction_name, write_png(size, &write_direction(direction_list))?);
			value["direction"] = json!(direction_name);
		}
		lightmap_values.push(value);
	}
	let object_values: Vec<Value> = scene.object_list.iter().zip(&result.placement_list).map(|(object, placement)| {
		let mut value = json!({ "name": object.name, "mesh": scene.mesh_list[object.mesh_index].name });
		if let Some(placement) = placement {
			let size = result.atlas_list[placement.atlas_index].size as f32;
			value["lightmapIndex"] = json!(placement.atlas_index);
			value["lightmapScaleOffset"] = json!([read_json_number(placement.scale[0] / size), read_json_number(placement.scale[1] / size), read_json_number(placement.offset[0] / size), read_json_number(placement.offset[1] / size)]);
		}
		value
	}).collect();
	let mut mesh_values = Vec::new();
	for mesh in &scene.mesh_list {
		let Some(source_vertices) = &mesh.source_vertices else {
			continue;
		};
		if let Some(file_name) = &mesh.file_name {
			let bytes = read_file(file_name)?;
			let output_name = format!("{}.lightmap.glb", mesh.name.replace(['/', '\\', ':'], "_"));
			add_file(&output_name, write_glb_mesh(&bytes, mesh)?);
			mesh_values.push(json!({ "name": mesh.name, "file": output_name }));
			continue;
		}
		let uv1: Vec<Value> = mesh.uv1.iter().flatten().map(|value| read_json_number(*value)).collect();
		mesh_values.push(json!({ "name": mesh.name, "sourceVertices": source_vertices, "uv1": uv1, "indices": mesh.indices }));
	}
	let probe_name = match &result.probes {
		Some(probes) => {
			add_file("lightprobes.json", write_probe_json(probes).into_bytes());
			json!("lightprobes.json")
		}
		None => {
			Value::Null
		}
	};
	let data = json!({ "kind": "lightmapBake", "version": 1, "lightmaps": lightmap_values, "objects": object_values, "meshes": mesh_values, "lightProbes": probe_name });
	add_file("lightmap.json", data.to_string().into_bytes());
	Ok(file_list)
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 16 비트 실수의 값.
	//==============================================================================
	#[test]
	fn half_values() {
		for (value, expected) in [(0.0, 0), (1.0, 0x3C00), (-2.0, 0xC000), (0.5, 0x3800), (65504.0, 0x7BFF), (1e6, 0x7BFF), (6.103_515_6e-5, 0x0400), (5.960_464_5e-8, 0x0001), (0.333_333_34, 0x3555), (1.000_488_3, 0x3C00), (1.001_464_8, 0x3C02), (0.999_999_9, 0x3C00)] {
			assert_eq!(write_half(value), expected, "{}", value);
		}
	}

	//==============================================================================
	/// RGBM 을 되푼 값의 어긋남.
	//==============================================================================
	#[test]
	fn rgbm_round_trip() {
		let color_list: Vec<[f32; 3]> = (0..1000).map(|index| [index as f32 * 0.004, 4.0 - index as f32 * 0.004, 0.02]).collect();
		let (range, pixels) = write_rgbm(&color_list);
		for (color, pixel) in color_list.iter().zip(pixels.chunks_exact(4)) {
			for channel in 0..3 {
				let value = pixel[channel] as f32 / 255.0 * (pixel[3] as f32 / 255.0) * range;
				assert!((value - color[channel]).abs() < 0.5 / 255.0 * range + 1e-4, "{} {}", value, color[channel]);
			}
		}
	}
}
