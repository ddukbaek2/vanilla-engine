//==============================================================================
//! 되비추기 자료가 GL 의 답과 같은지 보는 시험. (맥, 창 없는 진짜 GL)
//! - 엔진 짝 모두를 GL 로도 짓고, GL 이 주는 살아 있는 유니폼, 샘플러, 정점 속성, 유니폼 블록의 이름과 타입과 배열 수를 꾸러미의 것과 견준다.
//! - 어느 유니폼을 없애는지는 드라이버마다 다르다. 이 맥의 GL 과는 도구가 더 없애는 다섯(MORE_REMOVED_NAME_LIST)만 다르고 나머지는 모두 같다.
//!   다른 GPU 의 맥에서 꾸러미에만 있는 것이 나오면 드라이버가 더 없앤 것이다. (없는 자리에 쓰는 것이라 해가 없다, 이름마다 세어 적는다)
//! - 유니폼의 자리와 걸음이 맞는지는 metal.rs 가 그림으로 본다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::opengl::{create_context, create_program};
use glow::HasContext;
use shaderbaker::bake::{bake_pairs, BakeOption, SourcePair};
use std::collections::{BTreeMap, BTreeSet};
use vanilla::graphicsdevice::shaderpack::{read_sha256, ShaderComponent, ShaderPackPair, ShaderReflection, ShaderSampler, ShaderTarget, ShaderValueType};
use vanilla::graphicsdevice::TextureShape;

/// GL 은 살아 있다고 하는데 도구는 없애는 유니폼. (맥의 GL 은 상수로 끈 갈래의 두 꼴을 끝까지 따라가지 않는다)
/// - shadeStop 넷: `if (!false) { ... return; }` 뒤에 남은 코드에서만 읽는다.
/// - pointLightSpots: 지역 변수에 읽어 두고 `if (false)` 안에서만 쓴다.
const MORE_REMOVED_NAME_LIST: [&str; 5] = ["shadeStopColors", "shadeStopCount", "shadeStopFeathers", "shadeStopPositions", "pointLightSpots"];

/// 이름과 타입의 꼴을 모두 쓰는 정점 셰이더. (구조체 배열의 고정 번호와 실행 중 번호, 샘플러 배열, 쓰지 않는 것)
const KIND_VERTEX_SOURCE: &str = "#version 300 es
struct Bone { mat3x4 pose; vec2 weights[3]; };
uniform Bone bones[2];
uniform highp sampler2D offsetTextures[2];
uniform mat2 smallMatrix;
uniform mat4x3 tallMatrix;
uniform float unusedScale;
layout(std140) uniform FirstBlock { vec4 firstOffset; float firstWeights[2]; };
layout(std140) uniform UnusedBlock { vec4 unusedOffset; };
layout(location = 3) in vec3 vertexPosition;
in mat3 vertexFrame;
in vec2 unusedAttribute;
in ivec2 vertexNumbers;
in uint vertexFlags;
flat out uint flags;
out vec3 direction;
void main() {
	flags = vertexFlags;
	direction = vertexFrame * vertexPosition;
	vec4 posed = bones[vertexNumbers.x].pose * vertexPosition + vec4(bones[1].weights[2], smallMatrix * vertexPosition.xy);
	posed += texelFetch(offsetTextures[0], ivec2(gl_VertexID, gl_InstanceID), 0) + texelFetch(offsetTextures[1], vertexNumbers, 0);
	gl_Position = posed + vec4(tallMatrix * posed, firstWeights[1]) + firstOffset;
}
";
const KIND_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp int;
struct Material { vec3 color; bool isLit; uvec2 mask; int mode; float gloss; };
struct Layer { Material material; float opacity; };
uniform Layer layers[3];
uniform Material fallback;
uniform bvec3 switches;
uniform uint counts[2];
uniform ivec4 region;
uniform mat3x2 projection;
uniform highp sampler2DShadow shadowTexture;
uniform highp samplerCubeShadow pointShadowTexture;
uniform highp sampler2DArrayShadow cascadeTexture;
uniform highp sampler2DArray layerTexture;
uniform highp sampler3D volumeTexture;
uniform samplerCube skyTexture;
uniform highp usampler2D seedTexture;
uniform highp isampler2D indexTexture;
uniform highp usampler2DArray maskTexture;
uniform sampler2D unusedTexture;
layout(std140) uniform FirstBlock { vec4 firstOffset; float firstWeights[2]; };
layout(std140) uniform SecondBlock { mat3 secondMatrix; vec3 secondColor; } second;
const bool USES_FALLBACK = false;
flat in uint flags;
in vec3 direction;
layout(location = 0) out vec4 outputColor;
layout(location = 2) out uvec2 outputSeed;
void main() {
	vec3 color = layers[int(flags)].material.color + layers[2].opacity * second.secondMatrix * second.secondColor;
	if (layers[1].material.isLit && switches.y) {
		color.xy += projection * color;
	}
	if (USES_FALLBACK && fallback.isLit) {
		color += fallback.color;
	}
	color.x += texture(shadowTexture, direction) + texture(pointShadowTexture, vec4(direction, 0.5)) + texture(cascadeTexture, vec4(direction, 0.5));
	color += texture(layerTexture, direction).rgb + texture(volumeTexture, direction).rgb + texture(skyTexture, direction).rgb + firstOffset.xyz;
	color.y += float(texelFetch(seedTexture, region.xy, 0).x + counts[1]) + float(texelFetch(indexTexture, region.zw, 0).x) + float(texelFetch(maskTexture, ivec3(0), 0).x);
	outputColor = vec4(color, 1.0);
	outputSeed = layers[0].material.mask;
}
";

//==============================================================================
/// 값의 타입의 GL 번호.
//==============================================================================
fn read_gl_value_type(value_type: ShaderValueType) -> u32 {
	let vector_list = match value_type.component {
		ShaderComponent::Float => [glow::FLOAT, glow::FLOAT_VEC2, glow::FLOAT_VEC3, glow::FLOAT_VEC4],
		ShaderComponent::Int => [glow::INT, glow::INT_VEC2, glow::INT_VEC3, glow::INT_VEC4],
		ShaderComponent::Uint => [glow::UNSIGNED_INT, glow::UNSIGNED_INT_VEC2, glow::UNSIGNED_INT_VEC3, glow::UNSIGNED_INT_VEC4],
		ShaderComponent::Bool => [glow::BOOL, glow::BOOL_VEC2, glow::BOOL_VEC3, glow::BOOL_VEC4],
	};
	match (value_type.column_count, value_type.row_count) {
		(1, row_count) => vector_list[usize::from(row_count) - 1],
		(2, 2) => glow::FLOAT_MAT2,
		(3, 3) => glow::FLOAT_MAT3,
		(4, 4) => glow::FLOAT_MAT4,
		(2, 3) => glow::FLOAT_MAT2x3,
		(2, 4) => glow::FLOAT_MAT2x4,
		(3, 2) => glow::FLOAT_MAT3x2,
		(3, 4) => glow::FLOAT_MAT3x4,
		(4, 2) => glow::FLOAT_MAT4x2,
		(4, 3) => glow::FLOAT_MAT4x3,
		_ => 0,
	}
}

//==============================================================================
/// 샘플러의 GL 번호.
//==============================================================================
fn read_gl_sampler_type(sampler: &ShaderSampler) -> u32 {
	match (sampler.shape, sampler.component, sampler.is_compare) {
		(TextureShape::Flat, ShaderComponent::Float, false) => glow::SAMPLER_2D,
		(TextureShape::Flat, ShaderComponent::Float, true) => glow::SAMPLER_2D_SHADOW,
		(TextureShape::Flat, ShaderComponent::Int, false) => glow::INT_SAMPLER_2D,
		(TextureShape::Flat, ShaderComponent::Uint, false) => glow::UNSIGNED_INT_SAMPLER_2D,
		(TextureShape::Cube, ShaderComponent::Float, false) => glow::SAMPLER_CUBE,
		(TextureShape::Cube, ShaderComponent::Float, true) => glow::SAMPLER_CUBE_SHADOW,
		(TextureShape::Array(_), ShaderComponent::Float, false) => glow::SAMPLER_2D_ARRAY,
		(TextureShape::Array(_), ShaderComponent::Float, true) => glow::SAMPLER_2D_ARRAY_SHADOW,
		(TextureShape::Array(_), ShaderComponent::Uint, false) => glow::UNSIGNED_INT_SAMPLER_2D_ARRAY,
		(TextureShape::Volume(_), ShaderComponent::Float, false) => glow::SAMPLER_3D,
		(TextureShape::Volume(_), ShaderComponent::Uint, false) => glow::UNSIGNED_INT_SAMPLER_3D,
		_ => 0,
	}
}

/// 이름마다 GL 의 타입 번호와 원소 수.
type NameTable = BTreeMap<String, (u32, u32)>;

//==============================================================================
/// 꾸러미의 유니폼과 샘플러를 표로.
//==============================================================================
fn read_pack_uniforms(reflection: &ShaderReflection) -> NameTable {
	let uniform_list = reflection.uniforms.iter().map(|uniform| (uniform.name.clone(), (read_gl_value_type(uniform.value_type), uniform.count)));
	uniform_list.chain(reflection.samplers.iter().map(|sampler| (sampler.name.clone(), (read_gl_sampler_type(sampler), sampler.count)))).collect()
}

//==============================================================================
/// GL 의 살아 있는 유니폼을 표로. (이름 있는 블록의 칸은 자리가 없어 빠진다, 배열이면 끝의 [0] 을 뗀다)
//==============================================================================
fn read_gl_uniforms(gl: &glow::Context, program: glow::Program) -> NameTable {
	unsafe {
		(0..gl.get_active_uniforms(program)).filter_map(|index| gl.get_active_uniform(program, index)).filter(|uniform| gl.get_uniform_location(program, &uniform.name).is_some()).map(|uniform| {
			(String::from(uniform.name.strip_suffix("[0]").unwrap_or(&uniform.name)), (uniform.utype, uniform.size as u32))
		}).collect()
	}
}

//==============================================================================
/// 견준 결과.
//==============================================================================
#[derive(Default)]
struct Comparison {
	/// 어긋난 것.
	difference_list: Vec<String>,
	/// 꾸러미에만 있는 것. (드라이버가 더 없앤 것, 이름마다 짝의 수)
	pack_only_table: BTreeMap<String, u32>,
	/// GL 에만 있는 것 가운데 까닭을 아는 것. (도구가 더 없앤 것, 이름마다 짝의 수)
	gl_only_table: BTreeMap<String, u32>,
}

//==============================================================================
/// 짝 하나 견주기. (is_known_unused 는 셰이더가 쓰지 않는데 GL 이 살아 있다고 할 수 있는 이름인지)
//==============================================================================
fn compare_pair(gl: &glow::Context, program: glow::Program, pair: &ShaderPackPair, is_known_unused: impl Fn(&str) -> bool, comparison: &mut Comparison) {
	let reflection = &pair.reflection;
	let mut compare = |kind: &str, gl_table: NameTable, pack_table: NameTable| {
		for (name, (gl_type, gl_count)) in &gl_table {
			match pack_table.get(name) {
				// 드라이버는 상수로만 읽는 배열을 읽는 데까지 줄여도 된다.
				Some((pack_type, pack_count)) if pack_type == gl_type && pack_count >= gl_count => {
					if pack_count > gl_count {
						*comparison.pack_only_table.entry(format!("{} {} 의 배열 수 {} (GL {})", kind, name, pack_count, gl_count)).or_default() += 1;
					}
				}
				None if is_known_unused(name) => {
					*comparison.gl_only_table.entry(name.clone()).or_default() += 1;
				}
				other => comparison.difference_list.push(format!("{}: {} {} 가 GL 은 ({:#x}, {}) 인데 꾸러미는 {:x?}", pair.name, kind, name, gl_type, gl_count, other)),
			}
		}
		for name in pack_table.keys().filter(|name| !gl_table.contains_key(*name)) {
			*comparison.pack_only_table.entry(format!("{} {}", kind, name)).or_default() += 1;
		}
	};
	compare("유니폼", read_gl_uniforms(gl, program), read_pack_uniforms(reflection));
	unsafe {
		let attribute_table = (0..gl.get_active_attributes(program)).filter_map(|index| gl.get_active_attribute(program, index)).filter(|attribute| !attribute.name.starts_with("gl_")).map(|attribute| (attribute.name, (attribute.atype, attribute.size as u32))).collect();
		compare("속성", attribute_table, reflection.attributes.iter().map(|attribute| (attribute.name.clone(), (read_gl_value_type(attribute.value_type), 1))).collect());
		// 블록은 타입 대신 바이트를 견준다. (드라이버는 끝을 16 으로 맞추지 않을 수 있다)
		let block_table = (0..gl.get_program_parameter_i32(program, glow::ACTIVE_UNIFORM_BLOCKS) as u32).map(|index| (gl.get_active_uniform_block_name(program, index), ((gl.get_active_uniform_block_parameter_i32(program, index, glow::UNIFORM_BLOCK_DATA_SIZE) as u32).next_multiple_of(16), 1))).collect();
		compare("블록", block_table, reflection.blocks.iter().map(|block| (block.name.clone(), (block.byte_count, 1))).collect());
	}
	// 이름으로 찾는 답도 같다. (배열의 원소마다)
	for (name, (_, count)) in read_pack_uniforms(reflection) {
		let is_array = reflection.uniforms.iter().any(|uniform| uniform.name == name && uniform.is_array) || reflection.samplers.iter().any(|sampler| sampler.name == name && sampler.is_array);
		for query in [name.clone(), format!("{}[0]", name), format!("{}[{}]", name, count)] {
			let is_found = reflection.find_uniform(&query).is_some();
			assert_eq!(is_found, query == name || (is_array && query.ends_with("[0]")), "{}: {}", pair.name, query);
			let is_found_by_gl = unsafe { gl.get_uniform_location(program, &query).is_some() };
			if is_found_by_gl && !is_found {
				comparison.difference_list.push(format!("{}: '{}' 를 GL 만 찾는다", pair.name, query));
			}
		}
	}
}

//==============================================================================
/// 엔진 짝 모두에서 GL 이 살아 있다고 하는 것이 꾸러미에 같은 타입으로 있다. GL 이 짓지 못하는 짝과 도구가 굽지 못하는 짝이 같다.
//==============================================================================
#[test]
fn engine_reflection_matches_gl() {
	let Some(toolchain) = common::find_toolchain() else {
		return;
	};
	let Some(pair_list) = common::read_engine_pairs() else {
		return;
	};
	let result = bake_pairs(&toolchain, &pair_list, &BakeOption::new(&[ShaderTarget::Spirv], common::get_thread_count()));
	let baked_table: BTreeMap<[[u8; 32]; 2], &ShaderPackPair> = result.pair_list.iter().map(|pair| ([pair.vertex_hash, pair.fragment_hash], pair)).collect();
	let gl = create_context();
	let (mut comparison, mut failed_names) = (Comparison::default(), BTreeSet::new());
	for pair in &pair_list {
		match (create_program(&gl, &pair.sources), baked_table.get(&pair.hashes)) {
			(Ok(program), Some(baked_pair)) => {
				compare_pair(&gl, program, baked_pair, |name| MORE_REMOVED_NAME_LIST.contains(&name), &mut comparison);
				unsafe { gl.delete_program(program) };
			}
			(Err(_), None) => {
				failed_names.insert(pair.name.as_str());
			}
			(Ok(_), None) => comparison.difference_list.push(format!("{}: GL 은 짓는데 도구는 굽지 못한다. {:?}", pair.name, result.failure_list.iter().find(|failure| failure.name == pair.name))),
			(Err(error_message), Some(_)) => comparison.difference_list.push(format!("{}: GL 이 짓지 못하는데 도구는 굽는다. {}", pair.name, error_message)),
		}
	}
	eprintln!("짝 {} 개를 견줌. GL 에만 있는 것 {:?}, 꾸러미에만 있는 것 {:?}", pair_list.len(), comparison.gl_only_table, comparison.pack_only_table);
	assert!(comparison.difference_list.is_empty(), "{} 곳이 다르다.\n{}", comparison.difference_list.len(), comparison.difference_list.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
	assert_eq!(failed_names.into_iter().collect::<Vec<_>>(), common::UNBUILDABLE_NAME_LIST);
}

//==============================================================================
/// 이름과 타입의 꼴을 모두 쓰는 짝에서 GL 과 꾸러미가 같다. (구조체 배열, 샘플러 배열, 행렬, 참과 거짓, 여러 색 판, 상수로 끈 갈래)
//==============================================================================
#[test]
fn every_kind_matches_gl() {
	let Some(toolchain) = common::find_toolchain() else {
		return;
	};
	let sources = [String::from(KIND_VERTEX_SOURCE), String::from(KIND_FRAGMENT_SOURCE)];
	let hashes = [read_sha256(sources[0].as_bytes()), read_sha256(sources[1].as_bytes())];
	let result = bake_pairs(&toolchain, &[SourcePair { name: String::from("kinds"), sources: sources.clone(), hashes, is_unbuilt: false }], &BakeOption::new(&[ShaderTarget::Msl, ShaderTarget::Spirv], 1));
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let gl = create_context();
	let program = create_program(&gl, &sources).expect("GL 의 프로그램");
	let mut comparison = Comparison::default();
	// 맥의 GL 은 구조체 유니폼의 칸 하나만 읽어도 모든 칸이 살아 있다고 하고, std140 블록은 명세가 쓰지 않아도 살아 있다고 한다.
	let is_known_unused = |name: &str| ["bones[", "layers[", "fallback.", "UnusedBlock"].iter().any(|prefix| name.starts_with(prefix));
	compare_pair(&gl, program, &result.pair_list[0], is_known_unused, &mut comparison);
	eprintln!("GL 에만 있는 것 {:?}, 꾸러미에만 있는 것 {:?}", comparison.gl_only_table.keys(), comparison.pack_only_table);
	assert!(comparison.difference_list.is_empty(), "{}", comparison.difference_list.join("\n"));
	let reflection = &result.pair_list[0].reflection;
	let find_attribute = |name: &str| reflection.attributes.iter().find(|attribute| attribute.name == name).expect(name);
	assert_eq!((find_attribute("vertexPosition").location, find_attribute("vertexPosition").source_location), (3, Some(3)));
	// 나머지는 빈 자리에 겹치지 않게 앉는다. (행렬은 열마다 하나)
	assert_eq!(find_attribute("vertexFrame").source_location, None);
	let mut location_list: Vec<u32> = reflection.attributes.iter().flat_map(|attribute| attribute.location..attribute.location + u32::from(attribute.value_type.column_count)).collect();
	location_list.dedup();
	assert_eq!(location_list, [0, 1, 3, 4, 5, 6], "{:?}", reflection.attributes);
	assert_eq!(reflection.outputs.iter().map(|output| (output.name.as_str(), output.location)).collect::<Vec<_>>(), [("outputColor", 0), ("outputSeed", 2)]);
	// 이름 있는 블록은 단계마다 1 번부터다. (단계마다 차례가 다를 수 있다)
	let (first_block, second_block) = (reflection.find_block("FirstBlock").expect("두 단계가 쓰는 블록"), reflection.find_block("SecondBlock").expect("조각의 블록"));
	assert_eq!((first_block.bindings[0], second_block.bindings[0]), (Some(1), None));
	assert_eq!(BTreeSet::from([first_block.bindings[1], second_block.bindings[1]]), BTreeSet::from([Some(1), Some(2)]));
	assert!(reflection.find_block("UnusedBlock").is_none());
	// 구조체 배열은 읽는 원소와 칸만 있다. (실행 중 번호로 읽는 칸은 원소 모두)
	let name_list: BTreeSet<&str> = reflection.uniforms.iter().map(|uniform| uniform.name.as_str()).collect();
	let expected_list = [
		"bones[0].pose", "bones[1].pose", "bones[1].weights", "smallMatrix", "tallMatrix", "layers[0].material.color", "layers[1].material.color", "layers[2].material.color",
		"layers[0].material.mask", "layers[1].material.isLit", "layers[2].opacity", "switches", "counts", "region", "projection",
	];
	assert_eq!(name_list, BTreeSet::from(expected_list));
	assert!(reflection.features.reads_vertex_index && reflection.features.reads_instance_index);
	assert!(!reflection.features.uses_discard && !reflection.features.writes_point_size && !reflection.features.writes_fragment_depth);
}
