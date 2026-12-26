//==============================================================================
//! 꾸러미 들여다보기. (목록과 크기, 짝 하나의 되비추기 자료와 글)
//==============================================================================
use crate::dxil::{read_signature, INPUT_PART_NAME, OUTPUT_PART_NAME};
use std::fmt::Write;
use vanilla::graphicsdevice::shaderpack::{write_hash_text, ShaderComponent, ShaderPack, ShaderPackEntry, ShaderPackPair, ShaderPipeline, ShaderTarget, ShaderValueType, ShaderVariantKind};
use vanilla::graphicsdevice::TextureShape;

//==============================================================================
/// 목록 쓰기. (짝마다 한 줄, 끝에 표적마다의 합)
///
/// # 인자
/// - `pack`: 꾸러미.
///
/// # 돌려줌
/// 여러 줄의 글.
//==============================================================================
pub fn write_pack_list(pack: &ShaderPack) -> String {
	let mut text = format!("구운 도구: {}\n짝 {} 개, 파이프라인 {} 개. (이름, 정점과 조각 해시의 앞 16 글자, 파이프라인의 수, 표적마다 변형까지 푼 바이트 / 줄인 바이트)\n", pack.get_tool(), pack.list_entries().len(), pack.list_entries().iter().map(|entry| entry.pipeline_count).sum::<u32>());
	let mut total_list = [(0, 0); ShaderTarget::ALL.len()];
	for entry in pack.list_entries() {
		let _ = write!(text, "{}  {} {}  파이프라인 {}", entry.name, &write_hash_text(&entry.vertex_hash)[..16], &write_hash_text(&entry.fragment_hash)[..16], entry.pipeline_count);
		for (target, total) in ShaderTarget::ALL.into_iter().zip(&mut total_list) {
			if let Some((inflated_byte_count, byte_count)) = pack.read_code_size(entry, target) {
				let _ = write!(text, "  {} {} / {}", target.get_name(), inflated_byte_count, byte_count);
				total.0 += inflated_byte_count;
				total.1 += byte_count;
			}
		}
		text.push('\n');
	}
	for (target, (inflated_byte_count, byte_count)) in ShaderTarget::ALL.into_iter().zip(total_list).filter(|(_, total)| total.0 > 0) {
		let _ = writeln!(text, "합 {} {} / {} (여러 짝이 나눠 쓰는 것도 짝마다 셌다)", target.get_name(), inflated_byte_count, byte_count);
	}
	text
}

//==============================================================================
/// 이름이나 해시의 앞자리로 짝 찾기.
///
/// # 인자
/// - `pack`: 꾸러미.
/// - `query`: 이름 전체, 또는 정점이나 조각 해시의 앞자리.
///
/// # 돌려줌
/// 맞는 줄들. (이름이 같은 것이 있으면 그것만)
//==============================================================================
pub fn find_entries<'a>(pack: &'a ShaderPack, query: &str) -> Vec<&'a ShaderPackEntry> {
	let named_list: Vec<&ShaderPackEntry> = pack.list_entries().iter().filter(|entry| entry.name == query).collect();
	if !named_list.is_empty() || query.is_empty() {
		return named_list;
	}
	pack.list_entries().iter().filter(|entry| entry.name.starts_with(query) || write_hash_text(&entry.vertex_hash).starts_with(query) || write_hash_text(&entry.fragment_hash).starts_with(query)).collect()
}

//==============================================================================
/// 짝 하나의 되비추기 자료와 파이프라인과 옮긴 글 쓰기. (DXIL 은 드나드는 값, SPIR-V 와 metallib 는 크기만)
///
/// # 인자
/// - `pair`: 짝.
///
/// # 돌려줌
/// 여러 줄의 글.
//==============================================================================
pub fn write_pair_text(pair: &ShaderPackPair) -> String {
	let reflection = &pair.reflection;
	let mut text = format!("{}\n정점 {}\n조각 {}\n", pair.name, write_hash_text(&pair.vertex_hash), write_hash_text(&pair.fragment_hash));
	let write_stages = |stage_list: [Option<String>; 2]| ["정점", "조각"].into_iter().zip(stage_list).filter_map(|(stage_name, place)| Some(format!("{} {}", stage_name, place?))).collect::<Vec<_>>().join(", ");
	let write_name = |name: &str, is_array: bool, count: u32| if is_array { format!("{}[{}]", name, count) } else { String::from(name) };
	let _ = writeln!(text, "느슨한 유니폼 블록: {}", write_stages(reflection.loose_blocks.map(|block| block.map(|block| format!("자리 {} ({} 바이트)", block.binding, block.byte_count)))));
	for uniform in &reflection.uniforms {
		let place_text = write_stages(uniform.places.map(|place| place.map(|place| format!("바이트 {} (걸음 {}, 열 {})", place.byte_offset, place.array_stride, place.matrix_stride))));
		let _ = writeln!(text, "  {} {}: {}", write_value_type(uniform.value_type), write_name(&uniform.name, uniform.is_array, uniform.count), place_text);
	}
	for block in &reflection.blocks {
		let _ = writeln!(text, "유니폼 블록 {} ({} 바이트): {}", block.name, block.byte_count, write_stages(block.bindings.map(|binding| binding.map(|binding| format!("자리 {}", binding)))));
	}
	for sampler in &reflection.samplers {
		let shape_text = match sampler.shape {
			TextureShape::Flat => "2D",
			TextureShape::Cube => "큐브",
			TextureShape::Array(_) => "2D 배열",
			TextureShape::Volume(_) => "3D",
		};
		let component_text = if sampler.component == ShaderComponent::Float { "" } else { " 정수" };
		let _ = writeln!(text, "샘플러 {} ({}{}{}): {}", write_name(&sampler.name, sampler.is_array, sampler.count), shape_text, component_text, if sampler.is_compare { " 견주기" } else { "" }, write_stages(sampler.slots.map(|slot| slot.map(|slot| format!("자리 {}", slot)))));
	}
	for attribute in &reflection.attributes {
		let _ = writeln!(text, "정점 속성 {} {}: 자리 {}{}", write_value_type(attribute.value_type), attribute.name, attribute.location, if attribute.source_location.is_some() { " (글에 적힘)" } else { "" });
	}
	for output in &reflection.outputs {
		let _ = writeln!(text, "조각 출력 {} {}: 색 판 {}", write_value_type(output.value_type), write_name(&output.name, output.count > 1, output.count), output.location);
	}
	let _ = writeln!(text, "쓰임: {:?}", reflection.features);
	for pipeline in &pair.pipelines {
		write_pipeline_text(&mut text, pair, pipeline);
	}
	for code in &pair.code_list {
		for (stage_name, bytes) in [("정점", &code.vertex), ("조각", &code.fragment)] {
			let _ = writeln!(text, "\n==== {} {} ({} 바이트, 함수 {})", code.target.get_name(), stage_name, bytes.len(), code.target.get_entry_name());
			match code.target {
				ShaderTarget::Msl => text.push_str(&String::from_utf8_lossy(bytes)),
				ShaderTarget::Dxil => text.push_str(&write_signature_text(bytes)),
				ShaderTarget::Spirv | ShaderTarget::Metallib => {}
			}
		}
		for variant in &code.variants {
			let kind_text = match variant.kind {
				ShaderVariantKind::IntegerAttributes => format!("정수로 받는 속성 {}", variant.integer_attributes.join(", ")),
				ShaderVariantKind::PointQuads => String::from("점을 사각형으로"),
			};
			for (stage_name, bytes) in [("정점", Some(&variant.vertex)), ("조각", variant.fragment.as_ref())] {
				if let Some(bytes) = bytes {
					let _ = writeln!(text, "\n==== {} {} 변형 ({}, {} 바이트)", code.target.get_name(), stage_name, kind_text, bytes.len());
					text.push_str(&write_signature_text(bytes));
				}
			}
		}
	}
	text
}

//==============================================================================
/// 파이프라인 하나 쓰기. (판과 정점 한 줄, 처음 값이 아닌 고정 상태 한 줄)
//==============================================================================
fn write_pipeline_text(text: &mut String, pair: &ShaderPackPair, pipeline: &ShaderPipeline) {
	let state = &pipeline.state;
	let color_text: Vec<String> = pipeline.target.colors.iter().enumerate().filter_map(|(index, format)| Some(format!("{}{:?}", if state.color_attachment_mask & 1 << index == 0 { "그대로 두는 " } else { "" }, format.as_ref()?))).collect();
	let _ = writeln!(text, "파이프라인 {:?}, {} [{}], 깊이 {}, 표본 {}", state.topology, if pipeline.is_screen { "화면" } else { "판" }, color_text.join(", "), pipeline.target.depth_stencil.map_or(String::from("없음"), |format| format!("{:?}", format)), pipeline.target.sample_count);
	for attribute in &pipeline.attributes {
		// 행렬의 둘째 열부터는 앞 이름의 몇째 자리다.
		let name = pair.reflection.attributes.iter().rev().find(|shader_attribute| shader_attribute.location <= attribute.location).map_or(String::from("?"), |shader_attribute| if shader_attribute.location == attribute.location { shader_attribute.name.clone() } else { format!("{}[{}]", shader_attribute.name, attribute.location - shader_attribute.location) });
		let layout = &pipeline.layouts[attribute.buffer_slot as usize];
		let _ = writeln!(text, "  {} {:?}: 칸 {} 의 바이트 {} (걸음 {}{})", name, attribute.format, attribute.buffer_slot, attribute.offset, layout.stride, if layout.is_per_instance { ", 인스턴스마다" } else { "" });
	}
	let mut state_list: Vec<String> = Vec::new();
	state_list.extend(state.blend.map(|blend| format!("섞기 {:?} {:?} {:?}", blend.color, blend.alpha, blend.operation)));
	state_list.extend((state.color_write != [true; 4]).then(|| format!("쓰는 채널 {:?}", state.color_write)));
	state_list.extend(state.cull.map(|face| format!("버리는 면 {:?}", face)));
	state_list.extend((!state.is_front_counter_clockwise).then(|| String::from("시계 방향이 앞면")));
	state_list.extend(state.depth.map(|(compare, is_written)| format!("깊이 {:?}{}", compare, if is_written { " 쓰기" } else { "" })));
	state_list.extend(state.stencil.map(|stencil| format!("스텐실 {:?} / {:?} 마스크 {:#x} {:#x}", stencil.front, stencil.back, stencil.read_mask, stencil.write_mask)));
	state_list.extend(state.depth_bias.map(|bias| format!("깊이 밀기 {:?}", bias.map(f32::from_bits))));
	state_list.extend(state.is_alpha_to_coverage.then(|| String::from("알파로 덮기")));
	if !state_list.is_empty() {
		let _ = writeln!(text, "  {}", state_list.join(", "));
	}
}

//==============================================================================
/// 값의 타입의 GLSL 이름.
//==============================================================================
fn write_value_type(value_type: ShaderValueType) -> String {
	let (scalar_name, prefix) = match value_type.component {
		ShaderComponent::Float => ("float", ""),
		ShaderComponent::Int => ("int", "i"),
		ShaderComponent::Uint => ("uint", "u"),
		ShaderComponent::Bool => ("bool", "b"),
	};
	match (value_type.column_count, value_type.row_count) {
		(1, 1) => String::from(scalar_name),
		(1, row_count) => format!("{}vec{}", prefix, row_count),
		(column_count, row_count) => format!("mat{}x{}", column_count, row_count),
	}
}

//==============================================================================
/// DXIL 의 드나드는 값들. (줄마다 하나)
//==============================================================================
fn write_signature_text(bytes: &[u8]) -> String {
	let mut text = String::new();
	for (direction, part_name) in [("입력", INPUT_PART_NAME), ("출력", OUTPUT_PART_NAME)] {
		for element in read_signature(bytes, part_name).unwrap_or_default() {
			let component_name = ["?", "uint", "int", "float"].get(element.component_type as usize).unwrap_or(&"?");
			let _ = writeln!(text, "  {} {}{}: {} 성분 {:#x}", direction, element.semantic_name, element.semantic_index, component_name, element.component_mask);
		}
	}
	text
}
