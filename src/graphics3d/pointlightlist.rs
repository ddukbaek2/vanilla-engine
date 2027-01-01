//==============================================================================
//! 물체마다의 점광 번호 목록. (원본 src/graphics3d/pointlightlist.js, 장면의 점광이 물체마다의 한도보다 많을 때만 쓴다)
//! - 장면의 점광은 유니폼 블록 둘에 한 번만 올리고, 그리기(묶어 그린 인스턴스는 인스턴스)마다 닿는 점광의 번호 여덟을 vec4 하나로 넘긴다.
//!   유니티 URP 포워드의 unity_LightIndices 와 같은 길이고, 빛 하나의 셈은 바꾸지 않는다.
//! - 셰이더 글은 다 지은 몸의 글에서 정한 자리만 바꿔 짓는다. (insert_point_light_list, ShaderProgramCache 가 부른다)
//!   그 요청인지는 장면 낱말의 가장 위 비트(POINT_LIGHT_LIST_KEYWORD_BIT)로 나른다. 원본은 요청의 isPointLightListed 칸이고, 여기서는 이미 낸 요청 꼴에 칸을 더하지 않는다.
//==============================================================================
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, VertexFormat};
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::lightenvironment::{LightBakeMode, LightEnvironment, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS};
use crate::graphics3d::renderer3d::{float_slice_to_bytes, read_instance_matrix_offset, read_maximum_scale_of, read_spot_cone, read_transformed_sphere, Renderer3D, ToonInstanceBuffer, ToonMesh};
use crate::graphics3d::toon::toonrenderer::TOON_INSTANCE_FLOAT_COUNT;
use crate::graphics3d::shader::{ShaderPassSources, ShaderProgramRequest};
use crate::core::graphic::{GlBuffer, GlVertexArray};
use crate::GlContext;
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

/// 장면 낱말(빛 낱말)에 싣는, 물체마다의 점광 번호 목록을 도는 몸의 비트. (셰이더의 키워드는 아래 22 비트만 쓴다)
pub(crate) const POINT_LIGHT_LIST_KEYWORD_BIT: u32 = 1 << 31;
/// 장면 낱말에서 키워드도 목록 비트도 아닌 자리. (바깥에서 모든 비트를 켠 낱말을 주어도 목록으로 읽지 않게 본다)
const UNUSED_KEYWORD_BITS: u32 = !(POINT_LIGHT_LIST_KEYWORD_BIT | ((1 << crate::graphics3d::shader::SHADER_SCENE_KEYWORD_BIT_COUNT) - 1));

/// 인스턴스마다의 빛 번호 어트리뷰트 자리. (사용자 인스턴스 꼴의 첫 자리와 같다, 꼴이 있는 그리기는 InstanceLayout3D::get_point_light_location 의 자리나 유니폼으로 받는다)
pub(crate) const POINT_LIGHT_LIST_ATTRIBUTE_LOCATION: u32 = 13;
const POINT_LIGHT_LIST_ATTRIBUTE_NAME: &str = "instancePointLights";
/// 그리기마다의 빛 번호 유니폼. (x 가 음수면 인스턴스 어트리뷰트를 읽는다)
pub(crate) const POINT_LIGHT_LIST_UNIFORM_NAME: &str = "drawPointLights";
/// 빛 값 블록 둘. (WebGL2 가 보장하는 블록 크기 16KB 씩)
const POINT_LIGHT_PAGE_NAMES: [&str; 2] = ["PointLightPage0", "PointLightPage1"];
const POINT_LIGHT_PAGE_BINDINGS: [u32; 2] = [5, 6];
/// 블록 하나에 담는 빛 수. (256)
const POINT_LIGHT_PAGE_SIZE: usize = LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS / 2;
/// 빛 하나의 float 수. (vec4 넷)
const POINT_LIGHT_FLOAT_COUNT: usize = 16;
/// 번호 둘을 float 하나에 담을 때 뒤 번호에 곱할 수. (12 비트씩, 2^24 - 1 까지 float 이 정확히 담는다)
const POINT_LIGHT_INDEX_SCALE: u32 = 4096;
/// 빈 자리의 번호.
const POINT_LIGHT_INDEX_NONE: u32 = 4095;
/// 처음에 기억할 장면 빛 수. (넘으면 가장 오래 읽지 않은 것부터 버리고, 버린 것을 다시 읽으면 두 배로 늘린다)
const POINT_LIGHT_RECORD_LIMIT: usize = 16;
/// 버린 것으로 기억할 장면 빛 번호 수. (넘으면 가장 먼저 버린 것부터 잊는다)
const POINT_LIGHT_DROPPED_MAXIMUM: usize = 1024;
/// 닿는지 볼 때 반지름의 합에 곱할 여유. (Renderer3D 의 물체별 빛 목록과 같은 값)
const POINT_LIGHT_REACH_SCALE: f64 = 1.001;
/// 더할 여유. (월드 단위)
const POINT_LIGHT_REACH_MARGIN: f64 = 0.001;
/// 경계를 믿지 못하는 그리기에서 닿지 않아 보이는 빛에 남길 창. (닿는 빛이 모자랄 때만 뽑힌다)
const POINT_LIGHT_UNREACHED_WINDOW: f64 = 0.0001;

// 셰이더 글에서 바꿀 자리. (Lit 과 툰의 몸 조각 셰이더에 같은 글로 들어 있다)
const POINT_LIGHT_UNIFORM_ANCHOR: &str = r#"uniform int pointLightCount;
uniform vec4 pointLightPositions[8];
uniform vec3 pointLightColors[8];
uniform vec3 pointLightShapes[8];
uniform vec4 pointLightSpots[8];
uniform vec2 pointLightCones[8];
uniform int pointLightCulledMask;
"#;
const POINT_LIGHT_LOOP_START_ANCHOR: &str = "	int pointLightActiveMask = ~pointLightCulledMask & ((1 << pointLightCount) - 1);\n	for (int index = 0; index < 8; ++index) {\n";
const POINT_LIGHT_LOOP_END_ANCHOR: &str = "		if (((pointLightActiveMask >> index) & 1) == 0) {\n			continue;\n		}\n";
const POINT_LIGHT_ARRAY_NAMES: [&str; 8] = ["pointLightCount", "pointLightPositions", "pointLightColors", "pointLightShapes", "pointLightSpots", "pointLightCones", "pointLightCulledMask", "pointLightActiveMask"];
const POINT_LIGHT_READ_REPLACEMENTS: [(&str, &str); 6] = [
	("pointLightPositions[index]", "listedLightPosition"),
	("pointLightColors[index]", "listedLightColor.rgb"),
	("pointLightShapes[index]", "vec3(listedLightColor.w, listedLightShape.xy)"),
	("pointLightSpots[index]", "listedLightSpot"),
	("pointLightCones[index]", "listedLightShape.zw"),
	("pointLightShadowSlots[index]", "listedLightShadowSlot"),
];
const POINT_LIGHT_LIST_FRAGMENT_GLSL: &str = r#"flat in highp vec4 pointLightList;
layout(std140) uniform PointLightPage0 {
	highp vec4 pointLightPage0[1024];
};
layout(std140) uniform PointLightPage1 {
	highp vec4 pointLightPage1[1024];
};
highp vec4 listedLightPosition;
highp vec4 listedLightColor;
highp vec4 listedLightShape;
highp vec4 listedLightSpot;
highp float listedLightShadowSlot;
highp int readPointLightIndex(int slot) {
	highp int indexPair = int(pointLightList[slot >> 1]); // 조각 셰이더의 int 는 처음에 mediump 라, 적지 않으면 16 비트로 셈하는 GPU(아드레노)가 24 비트를 담지 못한다.
	highp int index = (slot & 1) == 0 ? (indexPair & 4095) : (indexPair >> 12);
	return index == 4095 ? -1 : index;
}
void selectPointLight(highp int index) {
	highp int offset = (index & 255) * 4;
	if (index < 256) {
		listedLightPosition = pointLightPage0[offset];
		listedLightColor = pointLightPage0[offset + 1];
		listedLightShape = pointLightPage0[offset + 2];
		listedLightSpot = pointLightPage0[offset + 3];
	}
	else {
		listedLightPosition = pointLightPage1[offset];
		listedLightColor = pointLightPage1[offset + 1];
		listedLightShape = pointLightPage1[offset + 2];
		listedLightSpot = pointLightPage1[offset + 3];
	}
	highp float packedSpot = listedLightSpot.w;
	listedLightShadowSlot = floor(packedSpot * 0.5 + 0.25);
	listedLightSpot.w = packedSpot - listedLightShadowSlot * 2.0;
}
"#;
const POINT_LIGHT_LIST_LOOP_GLSL: &str = r#"	for (int slot = 0; slot < 8; ++slot) {
		highp int index = readPointLightIndex(slot);
		if (index < 0) {
			break;
		}
		selectPointLight(index);
"#;

//==============================================================================
/// 물체마다의 점광 번호 목록을 도는 몸을 바라는 요청인지. (두 낱말을 다 준 요청의 장면 낱말에 목록 비트가 켜졌을 때)
//==============================================================================
pub(crate) fn is_listed_request(request: &ShaderProgramRequest) -> bool {
	request.material_keyword_mask.is_some() && request.scene_keyword_mask.is_some_and(|scene_keyword_mask| scene_keyword_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0 && scene_keyword_mask & UNUSED_KEYWORD_BITS == 0)
}

//==============================================================================
/// 셰이더 글에 점광 이름이 있는지. (줄마다 // 뒤의 설명은 보지 않는다)
//==============================================================================
fn has_point_light_name(source: &str) -> bool {
	source.split('\n').any(|line| {
		let code = line.find("//").map_or(line, |comment_index| &line[..comment_index]);
		POINT_LIGHT_ARRAY_NAMES.iter().any(|name| code.contains(name))
	})
}

//==============================================================================
/// 다 지은 몸 셰이더 글을 빛 번호 목록을 도는 글로 바꾸기. (원본 insertPointLightList, 점광이 물체마다의 한도보다 많은 장면의 변형)
/// - 바꿀 자리가 없거나 재질 조각이 점광 유니폼을 직접 읽으면 None 이다. (보통 글로 짓고, 그리기마다 고른 빛을 옛 유니폼에 모아 올린다)
///
/// # 인자
/// - `sources`: Shader::read_program_sources 의 결과. (고치지 않는다)
/// - `request`: 프로그램 요청. (material, instance_layout)
///
/// # 돌려줌
/// 바꾼 글.
//==============================================================================
pub(crate) fn insert_point_light_list(sources: &ShaderPassSources, request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	if request.material.is_some_and(|material| [material.get_vertex_chunk(), material.get_uniform_chunk(), material.get_surface_chunk(), material.get_light_chunk()].into_iter().any(has_point_light_name)) {
		return None;
	}
	let source = &sources.fragment_shader;
	let uniform_index = source.find(POINT_LIGHT_UNIFORM_ANCHOR)?;
	let uniform_end = uniform_index + POINT_LIGHT_UNIFORM_ANCHOR.len();
	let loop_index = uniform_end + source[uniform_end..].find(POINT_LIGHT_LOOP_START_ANCHOR)?;
	let loop_end_index = loop_index + source[loop_index..].find(POINT_LIGHT_LOOP_END_ANCHOR)?;
	let mut fragment_shader = [&source[..uniform_index], POINT_LIGHT_LIST_FRAGMENT_GLSL, &source[uniform_end..loop_index], POINT_LIGHT_LIST_LOOP_GLSL, &source[loop_end_index + POINT_LIGHT_LOOP_END_ANCHOR.len()..]].concat();
	for (read_text, listed_text) in POINT_LIGHT_READ_REPLACEMENTS {
		fragment_shader = fragment_shader.replace(read_text, listed_text);
	}
	let main_text = "void main() {\n";
	let main_index = sources.vertex_shader.rfind(main_text)?;
	if has_point_light_name(&fragment_shader) {
		return None;
	}
	let mut attribute_locations = sources.attribute_locations.clone();
	let list_location = request.instance_layout.map_or(Some(POINT_LIGHT_LIST_ATTRIBUTE_LOCATION), |instance_layout| instance_layout.get_point_light_location()).filter(|list_location| !attribute_locations.iter().any(|(_, location)| location == list_location));
	let mut declaration = format!("uniform highp vec4 {};\nflat out highp vec4 pointLightList;\n", POINT_LIGHT_LIST_UNIFORM_NAME);
	let mut read_list = String::from(POINT_LIGHT_LIST_UNIFORM_NAME);
	if let Some(list_location) = list_location {
		declaration.push_str(&format!("in highp vec4 {};\n", POINT_LIGHT_LIST_ATTRIBUTE_NAME));
		read_list = format!("{}.x < -0.5 ? {} : {}", POINT_LIGHT_LIST_UNIFORM_NAME, POINT_LIGHT_LIST_ATTRIBUTE_NAME, POINT_LIGHT_LIST_UNIFORM_NAME);
		attribute_locations.push((String::from(POINT_LIGHT_LIST_ATTRIBUTE_NAME), list_location));
	}
	let vertex_shader = format!("{}{}{}	pointLightList = {};\n{}", &sources.vertex_shader[..main_index], declaration, main_text, read_list, &sources.vertex_shader[main_index + main_text.len()..]);
	Some(ShaderPassSources { vertex_shader, fragment_shader, attribute_locations })
}

//==============================================================================
/// 지은 프로그램이 빛 번호 목록을 도는지 보고 블록 자리 묶기. (원본 PointLightList.bindProgramBlocks, 짓기를 끝낸 뒤 한 번)
///
/// # 돌려줌
/// 빛 번호 목록을 도는 프로그램이면 true.
//==============================================================================
pub(crate) fn bind_program_blocks(gl: &GlContext, program: &ShaderProgram) -> bool {
	if program.get_uniform_location(gl, POINT_LIGHT_LIST_UNIFORM_NAME).is_none() {
		return false;
	}
	for (name, binding) in POINT_LIGHT_PAGE_NAMES.into_iter().zip(POINT_LIGHT_PAGE_BINDINGS) {
		gl.set_device_program_uniform_block(program.get_program(), name, binding);
	}
	true
}

//==============================================================================
/// 고르기에 쓰는 빛마다의 값.
//==============================================================================
#[derive(Clone, Copy)]
struct PointLightValue {
	/// 렌더 원점을 뺀 자리.
	position: [f64; 3],
	range: f64,
	/// 밝기. (색의 밝기 x 세기, 음수 빛은 크기로 본다)
	strength: f64,
	decay: f64,
	range_exponent: f64,
	/// 원뿔로 거를 스포트라이트인지. (반구보다 넓은 원뿔은 거르지 않는다)
	is_spot: bool,
	direction: [f64; 3],
	cone_cosine: f64,
	cone_sine: f64,
	/// 직접까지 구운 빛인지.
	is_baked: bool,
}

//==============================================================================
/// 장면 빛 하나의 칸. (serial 이 같으면 값도 같다)
//==============================================================================
pub(crate) struct PointLightRecord {
	light_environment_id: u32,
	/// 담은 점광의 판. (LightEnvironment::get_point_light_version, 아직 담지 않았으면 None)
	point_light_version: Option<u64>,
	render_origin: [f64; 3],
	/// 점광 그림자를 받는 빛 번호. (자리가 그림자 칸 번호)
	shadow_slots: Vec<usize>,
	values: Vec<PointLightValue>,
	serial: u64,
	buffers: [Option<GlBuffer>; 2],
	uploaded_serial: u64,
	/// 마지막으로 읽은 때의 번호. (PointLightList::read_serial)
	read_serial: u64,
}

impl PointLightRecord {
	//==============================================================================
	/// 칸의 번호. (점광, 렌더 원점, 점광 그림자의 칸이 바뀔 때마다 오른다)
	//==============================================================================
	pub(crate) fn get_serial(&self) -> u64 {
		self.serial
	}

	//==============================================================================
	/// 담은 점광 수. (0 ~ LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS)
	//==============================================================================
	pub(crate) fn get_light_count(&self) -> usize {
		self.values.len()
	}

	//==============================================================================
	/// 경계 구에 걸 빛 고르기. (원본 selectPointLights, 점수가 큰 것부터 한도까지)
	/// - 점수는 밝기 x 범위 창 x 거리 감쇠다. 범위 창은 구에서 빛에 가장 가까운 자리로 셈해, 빛이 물체에서 멀어지면 화면의 기여와 함께 0 으로 간다. 카메라를 보지 않아 카메라가 움직여도 고름이 그대로다.
	/// - 한도보다 많은 빛이 세게 닿으면 가장 약한 것이 빠지고, 순서가 바뀌는 자리에서는 밝기가 갈린다. (유니티 URP 포워드와 같다, 큰 물체는 나누는 것이 정석이다)
	///
	/// # 인자
	/// - `sphere`: [x, y, z, 반지름]. (렌더 원점을 뺀 자리)
	/// - `limit`: 고를 수의 한도. (0 ~ LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS)
	/// - `is_bounds_trusted`: 경계를 믿는지. (false 면 닿지 않아 보이는 빛도 남는 자리에 넣는다)
	/// - `is_baked_skipped`: 직접까지 구운 빛을 뺄지. (구운 것을 받는 그리기)
	//==============================================================================
	pub(crate) fn select_point_lights(&self, sphere: &[f64; 4], limit: usize, is_bounds_trusted: bool, is_baked_skipped: bool) -> SelectedPointLights {
		let mut selected = SelectedPointLights::default();
		let limit = limit.min(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS);
		if limit == 0 {
			return selected;
		}
		let mut scores = [0.0f64; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS];
		let mut weakest_slot = 0; // 자리가 다 찬 뒤 가장 약한 것의 자리.
		let [sphere_x, sphere_y, sphere_z, sphere_radius] = *sphere;
		for (light_index, value) in self.values.iter().enumerate() {
			let delta_x = sphere_x - value.position[0];
			let delta_y = sphere_y - value.position[1];
			let delta_z = sphere_z - value.position[2];
			let squared_distance = delta_x * delta_x + delta_y * delta_y + delta_z * delta_z;
			let mut is_reached = true;
			if value.range > 0.0 {
				let reach = (value.range + sphere_radius) * POINT_LIGHT_REACH_SCALE + POINT_LIGHT_REACH_MARGIN;
				if squared_distance >= reach * reach {
					if is_bounds_trusted {
						continue;
					}
					is_reached = false;
				}
			}
			if (is_baked_skipped && value.is_baked) || value.strength.is_nan() || value.strength <= 0.0 {
				continue;
			}
			if is_reached && value.is_spot {
				// 원뿔과 구. (원뿔 옆면까지의 거리가 반지름보다 크거나 빛의 뒤쪽이면 닿지 않는다)
				let along = delta_x * value.direction[0] + delta_y * value.direction[1] + delta_z * value.direction[2];
				let across = (squared_distance - along * along).max(0.0).sqrt();
				let reach = sphere_radius * POINT_LIGHT_REACH_SCALE + POINT_LIGHT_REACH_MARGIN;
				if along < -reach || across * value.cone_cosine - along * value.cone_sine > reach {
					if is_bounds_trusted {
						continue;
					}
					is_reached = false;
				}
			}
			let mut window = 1.0;
			if value.range > 0.0 {
				let nearest_ratio = (squared_distance.sqrt() - sphere_radius).max(0.0) / value.range;
				let powered = if value.range_exponent == 4.0 { nearest_ratio * nearest_ratio * nearest_ratio * nearest_ratio } else { nearest_ratio.powf(value.range_exponent) };
				window = (1.0 - powered).max(0.0);
				window *= window;
			}
			if !is_reached {
				window = POINT_LIGHT_UNREACHED_WINDOW * (window + POINT_LIGHT_UNREACHED_WINDOW).min(1.0);
			}
			let squared_average_distance = squared_distance + sphere_radius * sphere_radius;
			let attenuation = if value.decay == 2.0 {
				squared_average_distance
			}
			else if value.decay > 0.0 {
				squared_average_distance.powf(value.decay * 0.5)
			}
			else {
				1.0
			};
			if squared_distance.is_nan() || attenuation.is_nan() {
				continue; // 자리나 값이 수가 아닌 빛은 고르지 않는다.
			}
			let score = value.strength * window / attenuation.max(0.01);
			if score.is_nan() || score < 0.0 {
				continue;
			}
			if selected.count < limit {
				selected.indices[selected.count] = light_index;
				scores[selected.count] = score;
				selected.count += 1;
			}
			else if score > scores[weakest_slot] {
				// 빠진 자리를 앞으로 당겨 번호 차례를 지킨다.
				selected.indices.copy_within(weakest_slot + 1..limit, weakest_slot);
				scores.copy_within(weakest_slot + 1..limit, weakest_slot);
				selected.indices[limit - 1] = light_index;
				scores[limit - 1] = score;
			}
			else {
				continue;
			}
			if selected.count == limit {
				weakest_slot = 0;
				for slot in 1..limit {
					if scores[slot] <= scores[weakest_slot] {
						weakest_slot = slot;
					}
				}
			}
		}
		selected
	}

	//==============================================================================
	/// 고른 빛을 옛 유니폼 여덟 칸에 놓을 자리 정하기. (원본 writePlacedIndices, 점광 그림자의 칸 번호를 유니폼 자리로 찾는 프로그램용)
	/// - 그림자를 받는 빛은 제 번호의 자리에, 나머지는 그림자 칸이 없는 자리에 차례로 놓는다. 자리가 모자라면 뒤의 것을 뺀다.
	///
	/// # 돌려줌
	/// 자리마다 빛 번호. (빈 자리는 -1)
	//==============================================================================
	pub(crate) fn read_placed_indices(&self, selected: &SelectedPointLights) -> [i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS] {
		let mut placed_indices = [-1; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS];
		let is_own_place = |light_index: usize| light_index < LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS && self.shadow_slots.contains(&light_index);
		for &light_index in selected.get_indices().iter().filter(|light_index| is_own_place(**light_index)) {
			placed_indices[light_index] = light_index as i32;
		}
		let mut free_places = (0..LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS).filter(|place| !self.shadow_slots.contains(place));
		for &light_index in selected.get_indices().iter().filter(|light_index| !is_own_place(**light_index)) {
			let Some(place) = free_places.next() else {
				break;
			};
			placed_indices[place] = light_index as i32;
		}
		placed_indices
	}
}

//==============================================================================
/// 고른 빛 번호. (오름차순)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SelectedPointLights {
	indices: [usize; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS],
	count: usize,
}

impl SelectedPointLights {
	//==============================================================================
	/// 고른 빛 번호 목록.
	//==============================================================================
	pub(crate) fn get_indices(&self) -> &[usize] {
		&self.indices[..self.count]
	}

	//==============================================================================
	/// 고른 빛 번호를 vec4 하나에 담기. (원본 writeSelectedList, 번호 둘씩 float 하나, 빈 자리는 POINT_LIGHT_INDEX_NONE)
	//==============================================================================
	pub(crate) fn read_list(&self) -> [f32; 4] {
		let read_index = |slot: usize| if slot < self.count { self.indices[slot] as u32 } else { POINT_LIGHT_INDEX_NONE };
		std::array::from_fn(|pair_index| (read_index(pair_index * 2) + read_index(pair_index * 2 + 1) * POINT_LIGHT_INDEX_SCALE) as f32)
	}
}

//==============================================================================
/// 장면 빛마다 고르기에 쓸 값과 유니폼 블록 둘을 기억하는 것. (원본 PointLightList, 점광, 렌더 원점, 점광 그림자의 칸이 바뀔 때만 다시 쓴다)
//==============================================================================
pub(crate) struct PointLightList {
	/// 장면 빛마다의 칸.
	record_list: Vec<PointLightRecord>,
	/// 기억할 장면 빛 수. (한 프레임에 쓰는 빛 묶음이 더 많으면 는다)
	record_limit: usize,
	/// 자리가 모자라 버린 장면 빛 번호. (다시 읽으면 자리가 모자란 것이다)
	dropped_id_list: VecDeque<u32>,
	/// 칸을 읽을 때마다 오르는 번호.
	read_serial: u64,
	/// 지금 바인딩 자리에 블록을 묶은 장면 빛의 번호. (None 이면 모름)
	bound_light_environment_id: Option<u32>,
	serial: u64,
}

impl Default for PointLightList {
	//==============================================================================
	/// 빈 목록.
	//==============================================================================
	fn default() -> PointLightList {
		PointLightList { record_list: Vec::new(), record_limit: POINT_LIGHT_RECORD_LIMIT, dropped_id_list: VecDeque::new(), read_serial: 0, bound_light_environment_id: None, serial: 0 }
	}
}

impl PointLightList {
	//==============================================================================
	/// 지우기. (버퍼 모두)
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &GlContext) {
		for record in self.record_list.drain(..) {
			PointLightList::delete_buffers(gl, &record);
		}
		self.dropped_id_list.clear();
		self.bound_light_environment_id = None;
	}

	//==============================================================================
	/// 장면 빛 칸의 버퍼 지우기.
	//==============================================================================
	fn delete_buffers(gl: &GlContext, record: &PointLightRecord) {
		for buffer in record.buffers.into_iter().flatten() {
			gl.delete_device_buffer(buffer);
		}
	}

	//==============================================================================
	/// 묶음 잊기. (프레임 시작과 단계 콜백 뒤, 다른 코드가 같은 자리에 묶었을 수 있다)
	//==============================================================================
	pub(crate) fn forget_binding(&mut self) {
		self.bound_light_environment_id = None;
	}

	//==============================================================================
	/// 기억하는 장면 빛 수. (시험이 본다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn get_record_count(&self) -> usize {
		self.record_list.len()
	}

	//==============================================================================
	/// 장면 빛의 칸. (read_record 가 돌려준 자리)
	//==============================================================================
	pub(crate) fn get_record(&self, record_index: usize) -> &PointLightRecord {
		&self.record_list[record_index]
	}

	//==============================================================================
	/// 장면 빛의 칸 읽기. (원본 readRecord, 점광, 렌더 원점, 점광 그림자의 칸이 바뀌었으면 고르기에 쓸 값을 다시 쓴다)
	///
	/// # 인자
	/// - `light_environment`: 장면 빛.
	/// - `render_origin`: 렌더 원점.
	/// - `shadow_slots`: 점광 그림자를 받는 빛 번호. (자리가 칸 번호, 없으면 빈 것)
	///
	/// # 돌려줌
	/// 칸의 자리. (다음 read_record 까지 쓴다)
	//==============================================================================
	pub(crate) fn read_record(&mut self, gl: &GlContext, light_environment: &LightEnvironment, render_origin: [f64; 3], shadow_slots: impl Iterator<Item = usize> + Clone) -> usize {
		let light_environment_id = light_environment.get_id();
		let record_index = match self.record_list.iter().position(|record| record.light_environment_id == light_environment_id) {
			Some(record_index) => {
				record_index
			}
			None => {
				self.reserve_record(gl, light_environment_id);
				self.record_list.push(PointLightRecord { light_environment_id, point_light_version: None, render_origin: [0.0; 3], shadow_slots: Vec::new(), values: Vec::new(), serial: 0, buffers: [None; 2], uploaded_serial: 0, read_serial: 0 });
				self.record_list.len() - 1
			}
		};
		self.read_serial += 1;
		let record = &mut self.record_list[record_index];
		record.read_serial = self.read_serial;
		let point_light_version = Some(light_environment.get_point_light_version());
		if record.point_light_version == point_light_version && record.render_origin == render_origin && record.shadow_slots.iter().copied().eq(shadow_slots.clone()) {
			return record_index;
		}
		record.point_light_version = point_light_version;
		record.render_origin = render_origin;
		record.shadow_slots.clear();
		record.shadow_slots.extend(shadow_slots);
		record.values.clear();
		record.values.extend(light_environment.get_point_lights().iter().take(LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS).map(|point_light| PointLightValue {
			position: std::array::from_fn(|axis| point_light.position[axis] - render_origin[axis]),
			range: point_light.range,
			strength: (point_light.color[0].abs() * 0.2126 + point_light.color[1].abs() * 0.7152 + point_light.color[2].abs() * 0.0722) * point_light.intensity.abs(),
			decay: point_light.decay,
			range_exponent: point_light.range_exponent,
			is_spot: point_light.direction.is_some() && point_light.outer_cone_angle < std::f64::consts::FRAC_PI_2,
			direction: point_light.direction.unwrap_or([0.0; 3]),
			cone_cosine: point_light.outer_cone_angle.cos(),
			cone_sine: point_light.outer_cone_angle.sin(),
			is_baked: point_light.bake_mode == LightBakeMode::Baked,
		}));
		self.serial += 1;
		record.serial = self.serial;
		record_index
	}

	//==============================================================================
	/// 새 칸의 자리 비우기. (원본 reserveRecord, 꽉 찼으면 가장 오래 읽지 않은 칸을 버린다)
	/// - 버린 장면 빛이 다시 오면 번갈아 쓰는 빛 묶음이 자리보다 많은 것이라 자리를 늘린다. (재질마다 빛 묶음이 있는 모형, 늘리지 않으면 프레임마다 버리고 다시 짓는다)
	///
	/// # 인자
	/// - `light_environment_id`: 새로 넣을 장면 빛 번호.
	//==============================================================================
	fn reserve_record(&mut self, gl: &GlContext, light_environment_id: u32) {
		if let Some(position) = self.dropped_id_list.iter().position(|dropped_id| *dropped_id == light_environment_id) {
			self.dropped_id_list.remove(position);
			self.record_limit = self.record_limit.max(self.record_list.len() * 2);
		}
		if self.record_list.len() < self.record_limit {
			return;
		}
		let Some(oldest_index) = (0..self.record_list.len()).min_by_key(|record_index| self.record_list[*record_index].read_serial) else {
			return;
		};
		let oldest_record = self.record_list.remove(oldest_index);
		PointLightList::delete_buffers(gl, &oldest_record);
		if self.bound_light_environment_id == Some(oldest_record.light_environment_id) {
			self.bound_light_environment_id = None;
		}
		self.dropped_id_list.push_back(oldest_record.light_environment_id);
		if self.dropped_id_list.len() > POINT_LIGHT_DROPPED_MAXIMUM {
			self.dropped_id_list.pop_front();
		}
	}

	//==============================================================================
	/// 장면 빛의 블록 묶기. (원본 bind, 값이 바뀌었으면 먼저 올린다, 빛이 한 블록에 다 들면 두 자리에 같은 버퍼를 묶는다)
	///
	/// # 인자
	/// - `record_index`: read_record 가 돌려준 자리.
	/// - `light_environment`: read_record 에 준 장면 빛.
	//==============================================================================
	pub(crate) fn bind(&mut self, gl: &GlContext, record_index: usize, light_environment: &LightEnvironment) {
		let record = &mut self.record_list[record_index];
		if self.bound_light_environment_id == Some(record.light_environment_id) && record.uploaded_serial == record.serial {
			return;
		}
		let page_count = if record.values.len() > POINT_LIGHT_PAGE_SIZE { 2 } else { 1 };
		if record.uploaded_serial != record.serial {
			for page in 0..page_count {
				if !PointLightList::upload_page(gl, record, light_environment, page) {
					return;
				}
			}
			record.uploaded_serial = record.serial;
		}
		for (page, binding) in POINT_LIGHT_PAGE_BINDINGS.into_iter().enumerate() {
			if let Some(buffer) = record.buffers[page.min(page_count - 1)] {
				gl.set_device_uniform_buffer(binding, buffer, None);
			}
		}
		self.bound_light_environment_id = Some(record.light_environment_id);
	}

	//==============================================================================
	/// 블록 하나 올리기. (원본 uploadPage, 버퍼를 통째로 새 자료로 바꿔 GPU 가 읽는 값을 고치지 않는다)
	///
	/// # 돌려줌
	/// 올렸으면 true. (버퍼를 짓지 못하면 false)
	//==============================================================================
	fn upload_page(gl: &GlContext, record: &mut PointLightRecord, light_environment: &LightEnvironment, page: usize) -> bool {
		let mut block_values = vec![0.0f32; POINT_LIGHT_PAGE_SIZE * POINT_LIGHT_FLOAT_COUNT];
		let first_light = page * POINT_LIGHT_PAGE_SIZE;
		let light_count = record.values.len();
		for (light_index, point_light) in light_environment.get_point_lights().iter().enumerate().take(light_count).skip(first_light).take(POINT_LIGHT_PAGE_SIZE) {
			let offset = (light_index - first_light) * POINT_LIGHT_FLOAT_COUNT;
			let values = &mut block_values[offset..offset + POINT_LIGHT_FLOAT_COUNT];
			for axis in 0..3 {
				values[axis] = (point_light.position[axis] - record.render_origin[axis]) as f32;
				values[4 + axis] = (point_light.color[axis] * point_light.intensity) as f32;
			}
			values[3] = point_light.range as f32;
			values[7] = point_light.decay as f32;
			values[8] = point_light.range_exponent as f32;
			values[9] = point_light.wrap as f32;
			let mut spot_value = record.shadow_slots.iter().position(|shadow_light_index| *shadow_light_index == light_index).map_or(0, |slot| (slot + 1) * 2);
			if let Some(direction) = point_light.direction {
				let (cone_scale, cone_offset) = read_spot_cone(point_light.inner_cone_angle, point_light.outer_cone_angle);
				values[10] = cone_scale as f32;
				values[11] = cone_offset as f32;
				for axis in 0..3 {
					values[12 + axis] = direction[axis] as f32;
				}
				spot_value += 1;
			}
			values[15] = spot_value as f32;
		}
		if record.buffers[page].is_none() {
			record.buffers[page] = gl.create_device_buffer(&BufferDescriptor::new_empty("PointLightPage", BufferKind::Uniform, BufferUpdate::Sometimes, block_values.len() * 4)).ok();
		}
		let Some(buffer) = record.buffers[page] else {
			return false;
		};
		gl.write_device_buffer(buffer, 0, float_slice_to_bytes(&block_values), true);
		true
	}
}

//==============================================================================
/// 여덟 칸에 놓은 번호에서 빈 자리의 비트. (pointLightCulledMask 로 올린다)
//==============================================================================
pub(crate) fn read_empty_place_mask(placed_indices: &[i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS]) -> u32 {
	placed_indices.iter().enumerate().filter(|(_, light_index)| **light_index < 0).map(|(place, _)| 1 << place).sum()
}

//==============================================================================
/// 몸 프로그램 하나가 물체마다 고른 점광을 받는 꼴. (원본 entry 의 isPointLightListed, placedLightSerial, placedLightIndices)
//==============================================================================
#[derive(Default)]
pub(crate) struct PointLightProgramState {
	/// 번호 목록을 도는 프로그램인지. (아니면 고른 점광을 여덟 칸 유니폼에 모아 올린다)
	pub(crate) is_listed: bool,
	/// 여덟 칸 유니폼에 놓은 칸의 번호. (장면의 앞 점광이 올라 있으면 None)
	pub(crate) placed_serial: Cell<Option<u64>>,
	/// 여덟 칸 유니폼에 놓은 점광의 번호.
	pub(crate) placed_indices: Cell<[i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS]>,
}

impl PointLightProgramState {
	//==============================================================================
	/// 새로 만든다.
	//==============================================================================
	pub(crate) fn new(is_listed: bool) -> PointLightProgramState {
		PointLightProgramState { is_listed, ..PointLightProgramState::default() }
	}
}

//==============================================================================
/// 그리기 하나의 고르기 꼴.
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PointLightChoice {
	/// 물체 하나가 받을 수의 한도.
	pub(crate) limit: usize,
	/// 경계를 믿는지.
	pub(crate) is_bounds_trusted: bool,
	/// 직접까지 구운 점광을 뺄지.
	pub(crate) is_baked_skipped: bool,
}

//==============================================================================
/// 묶어 그린 인스턴스의 행렬과 경계.
//==============================================================================
pub(crate) struct InstancePointLightDraw<'d> {
	pub(crate) mesh: &'d ToonMesh,
	/// 모형 좌표의 경계. (가운데, 반지름)
	pub(crate) bounds: ([f64; 3], f64),
	/// 인스턴스마다 TOON_INSTANCE_FLOAT_COUNT 개의 수. (앞 16 개가 행렬)
	pub(crate) instance_data: &'d [f32],
	pub(crate) instance_count: usize,
}

//==============================================================================
/// 묶어 그린 인스턴스마다의 점광 번호 버퍼와, 그 버퍼까지 읽는 몸 버텍스 어레이. (원본 applyInstancePointLights 의 holder)
//==============================================================================
pub(crate) struct InstancePointLights {
	buffer: GlBuffer,
	vertex_array: GlVertexArray,
	/// 마지막에 고른 꼴. (장면 빛 칸의 번호, 묶음 자리의 번호, 고르기 꼴, 경계의 반지름)
	key: Option<(u64, u64, PointLightChoice, f64)>,
	/// 가장 많이 고른 인스턴스의 수.
	maximum_count: usize,
}

impl InstancePointLights {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(self, gl: &GlContext) {
		gl.delete_device_vertex_input(self.vertex_array);
		gl.delete_device_buffer(self.buffer);
	}

	//==============================================================================
	/// 버퍼와 버텍스 어레이 짓기. (모형의 몸 버텍스 어레이에 인스턴스 행렬과 점광 번호를 더한 꼴)
	//==============================================================================
	fn create(gl: &GlContext, mesh: &ToonMesh, instance_buffer: GlBuffer) -> Option<InstancePointLights> {
		let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("InstancePointLights", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).ok()?;
		let vertex_array = Renderer3D::create_body_vertex_array(gl, mesh, |vertex_input| {
			Renderer3D::add_instance_attributes(vertex_input, instance_buffer);
			vertex_input.add_buffer(buffer, 16, true, [(POINT_LIGHT_LIST_ATTRIBUTE_LOCATION, VertexFormat::Float4, 0)]);
		});
		match vertex_array {
			Some(vertex_array) => {
				Some(InstancePointLights { buffer, vertex_array, key: None, maximum_count: 0 })
			}
			None => {
				gl.delete_device_buffer(buffer);
				None
			}
		}
	}

	//==============================================================================
	/// 인스턴스마다 점광을 골라 올리기. (원본 applyInstancePointLights, 자동 인스턴싱의 묶음은 행렬과 장면의 점광이 그대로면 다시 고르지 않는다)
	///
	/// # 인자
	/// - `holder`: 버퍼를 두는 자리. (비었으면 짓는다)
	/// - `record`: 장면 빛의 칸.
	/// - `draw`: 인스턴스의 행렬과 경계.
	/// - `instance_buffer`: 인스턴스 행렬 버퍼.
	/// - `choice`: 고르기 꼴.
	/// - `slot_serial`: 묶음 자리의 번호. (None 이면 늘 다시 고른다)
	///
	/// # 돌려줌
	/// (가장 많이 고른 인스턴스의 수, 그릴 때 묶을 버텍스 어레이). (버퍼를 짓지 못하면 None)
	//==============================================================================
	pub(crate) fn apply(gl: &GlContext, holder: &mut Option<InstancePointLights>, record: &PointLightRecord, draw: &InstancePointLightDraw, instance_buffer: GlBuffer, choice: &PointLightChoice, slot_serial: Option<u64>) -> Option<(usize, GlVertexArray)> {
		if holder.is_none() {
			*holder = InstancePointLights::create(gl, draw.mesh, instance_buffer);
		}
		let point_lights = holder.as_mut()?;
		let key = slot_serial.map(|slot_serial| (record.get_serial(), slot_serial, *choice, draw.bounds.1));
		if key.is_none() || point_lights.key != key {
			let mut maximum_count = 0;
			let mut list_values = Vec::with_capacity(draw.instance_count * 4);
			for matrix_values in draw.instance_data.chunks_exact(TOON_INSTANCE_FLOAT_COUNT).take(draw.instance_count) {
				let selected = record.select_point_lights(&read_transformed_sphere(draw.bounds.0, draw.bounds.1, matrix_values), choice.limit, choice.is_bounds_trusted, choice.is_baked_skipped);
				list_values.extend_from_slice(&selected.read_list());
				maximum_count = maximum_count.max(selected.get_indices().len());
			}
			gl.write_device_buffer(point_lights.buffer, 0, float_slice_to_bytes(&list_values), true);
			point_lights.maximum_count = maximum_count;
			point_lights.key = key;
		}
		Some((point_lights.maximum_count, point_lights.vertex_array))
	}
}

//==============================================================================
/// 뿌리기의 칸 하나. (구는 버퍼의 좌표, 바람과 모형 크기까지 두른다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PointLightCell {
	pub(crate) center: [f64; 3],
	pub(crate) radius: f64,
	pub(crate) instance_count: usize,
}

//==============================================================================
/// 점광을 고를 뿌리기의 칸들. (원본 인스턴스 버퍼의 pointLightCells, 칸은 버퍼에 담은 차례)
//==============================================================================
#[derive(Debug, Default)]
pub(crate) struct PointLightCells {
	pub(crate) cell_list: Vec<PointLightCell>,
	/// 버퍼 전체의 월드 옮김. (그리기 줄에 담을 때 적는다)
	pub(crate) offset: Cell<[f64; 3]>,
	/// 칸이 달라질 때마다 오르는 번호.
	pub(crate) generation: u64,
	/// 인스턴스마다의 구역 번호와 그 나눔의 번호. (뿌리기는 버퍼가 칸의 차례라 None)
	pub(crate) instance_cells: Option<(Vec<u32>, u64)>,
}

// 인스턴스 버퍼의 구역을 다시 나눌 때마다 다른 번호를 주는 셈. (구역의 크기를 바꾸거나 껐다 켜도 앞의 번호와 겹치지 않는다)
static NEXT_INSTANCE_POINT_LIGHT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// 축마다 원점에서 셀 구역 수의 한도. (넘는 자리는 끝 구역에 든다)
const INSTANCE_POINT_LIGHT_CELL_LIMIT: i64 = 65535;

//==============================================================================
/// 점광을 고를 인스턴스 버퍼의 구역들. (Renderer3D::set_instance_buffer_point_light_cell_size 를 부른 버퍼만, 원본 cellSize 가 있는 pointLightCells)
/// - 구역의 차례는 처음 나온 인스턴스의 차례다.
/// - 구역의 구는 자리들을 두르고 모형이 닿는 거리를 더한 것이다. 버퍼 하나를 여러 모형(줄기와 잎)이 같이 쓰면 지금까지 그린 것 가운데 가장 큰 거리를 써서 같은 빛을 고른다.
//==============================================================================
pub(crate) struct InstancePointLightCells {
	cell_size: f64,
	/// 나눌 때의 버퍼 번호. (버퍼를 고치면 다시 나눈다)
	source_generation: Option<u64>,
	reach: f64,
	/// 구역마다 자리들의 반지름과 가장 큰 크기.
	placement_list: Vec<(f64, f64)>,
	cells: PointLightCells,
}

impl InstancePointLightCells {
	//==============================================================================
	/// 새로 만든다. (나누기는 처음 그릴 때 한다)
	//==============================================================================
	pub(crate) fn new(cell_size: f64) -> InstancePointLightCells {
		InstancePointLightCells { cell_size, source_generation: None, reach: 0.0, placement_list: Vec::new(), cells: PointLightCells::default() }
	}

	//==============================================================================
	/// 구역 한 변의 길이.
	//==============================================================================
	pub(crate) fn get_cell_size(&self) -> f64 {
		self.cell_size
	}

	//==============================================================================
	/// 구역들을 버퍼에 맞추기. (원본 updateInstancePointLightCells)
	///
	/// # 인자
	/// - `instance_buffer`: 그리는 인스턴스 버퍼.
	/// - `mesh`: 그리는 모형.
	/// - `offset`: 버퍼 전체의 월드 옮김. (렌더 원점을 빼지 않은 것)
	//==============================================================================
	fn update(&mut self, instance_buffer: &ToonInstanceBuffer, mesh: &ToonMesh, offset: [f64; 3]) {
		self.cells.offset.set(offset);
		let (center, bounding_radius) = mesh.get_bounding_sphere();
		let reach = self.reach.max(crate::base::trigonometry::hypot_list(&center) + bounding_radius);
		let is_moved = self.source_generation != Some(instance_buffer.generation.get());
		if !is_moved && reach == self.reach {
			return;
		}
		if is_moved {
			self.source_generation = Some(instance_buffer.generation.get());
			self.split(instance_buffer);
		}
		self.reach = reach;
		for (cell, (radius, scale)) in self.cells.cell_list.iter_mut().zip(&self.placement_list) {
			cell.radius = radius + scale * reach;
		}
		self.cells.generation = NEXT_INSTANCE_POINT_LIGHT_GENERATION.fetch_add(1, Ordering::Relaxed);
	}

	//==============================================================================
	/// 인스턴스를 자리로 나눠 구역마다의 가운데, 자리들의 반지름, 가장 큰 크기 적기. (원본 writeInstancePointLightCells)
	//==============================================================================
	fn split(&mut self, instance_buffer: &ToonInstanceBuffer) {
		let data = instance_buffer.data.borrow();
		let data: &[f32] = data.as_deref().unwrap_or(&[]);
		let float_count = instance_buffer.layout.get_float_count().max(1);
		let matrix_offset = read_instance_matrix_offset(&instance_buffer.layout);
		let read_cell_index = |value: f32| ((f64::from(value) / self.cell_size).floor() as i64).clamp(-INSTANCE_POINT_LIGHT_CELL_LIMIT, INSTANCE_POINT_LIGHT_CELL_LIMIT);
		let read_position = |values: &[f32]| -> [f32; 3] { std::array::from_fn(|axis| values[matrix_offset + 12 + axis]) };
		let mut cell_table: HashMap<[i64; 3], u32> = HashMap::new();
		let mut bounds_list: Vec<([f64; 3], [f64; 3], usize, f64)> = Vec::new();
		let mut instance_cells = Vec::with_capacity(data.len() / float_count);
		for values in data.chunks_exact(float_count) {
			let position = read_position(values);
			let cell_index = *cell_table.entry(position.map(read_cell_index)).or_insert_with(|| {
				bounds_list.push(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 0, 0.0));
				bounds_list.len() as u32 - 1
			});
			let (minimum, maximum, count, scale) = &mut bounds_list[cell_index as usize];
			for axis in 0..3 {
				minimum[axis] = minimum[axis].min(f64::from(position[axis]));
				maximum[axis] = maximum[axis].max(f64::from(position[axis]));
			}
			*count += 1;
			*scale = scale.max(read_maximum_scale_of(&values[matrix_offset..matrix_offset + 16]));
			instance_cells.push(cell_index);
		}
		self.cells.cell_list = bounds_list.iter().map(|(minimum, maximum, count, _)| PointLightCell { center: std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5), radius: 0.0, instance_count: *count }).collect();
		self.placement_list = bounds_list.iter().map(|bounds| (0.0, bounds.3)).collect();
		for (values, cell_index) in data.chunks_exact(float_count).zip(&instance_cells) {
			let position = read_position(values);
			let center = self.cells.cell_list[*cell_index as usize].center;
			let radius = &mut self.placement_list[*cell_index as usize].0;
			*radius = radius.max(crate::base::trigonometry::hypot_list(&[f64::from(position[0]) - center[0], f64::from(position[1]) - center[1], f64::from(position[2]) - center[2]]));
		}
		self.cells.instance_cells = Some((instance_cells, NEXT_INSTANCE_POINT_LIGHT_GENERATION.fetch_add(1, Ordering::Relaxed)));
	}
}

//==============================================================================
/// 뿌리기의 칸마다 고른 점광 번호를 인스턴스마다 펼친 버퍼. (원본 인스턴스 버퍼의 pointLightLists 의 칸)
/// - 버퍼 하나를 여러 메시(줄기와 잎)가 같이 쓰므로 번호 버퍼도 같이 쓴다. 경계를 믿는지와 구운 점광을 빼는지가 다른 그리기만 번호 버퍼가 따로다.
//==============================================================================
pub(crate) struct CellPointLights {
	buffer: GlBuffer,
	is_bounds_trusted: bool,
	is_baked_skipped: bool,
	/// 마지막에 고른 꼴. (장면 빛의 번호와 점광의 판, 한도, 칸들의 번호, 옮김, 렌더 원점은 번호를 바꾸지 않는다)
	key: Option<(u32, Option<u64>, usize, u64, [f64; 3])>,
	/// 칸마다 고른 번호와 인스턴스 수.
	value_list: Vec<([f32; 4], usize)>,
	/// 올린 번호가 따른 구역 나눔의 번호. (뿌리기는 None)
	map_generation: Option<u64>,
	instance_count: usize,
	/// 가장 많이 고른 칸의 수.
	maximum_count: usize,
	/// 메시마다 번호 버퍼까지 읽는 몸 버텍스 어레이.
	vertex_array_list: Vec<(u64, GlVertexArray)>,
}

impl CellPointLights {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(self, gl: &GlContext) {
		for (_, vertex_array) in self.vertex_array_list {
			gl.delete_device_vertex_input(vertex_array);
		}
		gl.delete_device_buffer(self.buffer);
	}

	//==============================================================================
	/// 칸마다 점광을 골라 그 칸의 인스턴스에 인스턴스 어트리뷰트로 올리기. (원본 applyCellPointLights)
	/// - 칸, 장면의 점광, 옮김이 그대로면 다시 고르지 않는다. 다시 골라도 칸마다의 인스턴스 수와 번호가 그대로면 올리지 않는다.
	///
	/// # 인자
	/// - `record`: 장면 빛의 칸.
	/// - `mesh`: 그리는 모형.
	/// - `instance_buffer`: 그리는 인스턴스 버퍼. (칸도 구역도 없으면 None)
	/// - `offset`: 버퍼 전체의 월드 옮김. (렌더 원점을 빼지 않은 것, 뿌리기의 칸은 저마다 적은 옮김을 쓴다)
	/// - `instance_count`: 그리는 인스턴스 수.
	/// - `choice`: 고르기 꼴.
	///
	/// # 돌려줌
	/// (가장 많이 고른 칸의 수, 그릴 때 묶을 버텍스 어레이). 칸의 인스턴스 수가 그리는 수보다 적거나 버퍼를 짓지 못하면 None. (버퍼 전체로 고른다)
	//==============================================================================
	pub(crate) fn apply(gl: &GlContext, record: &PointLightRecord, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer, offset: [f64; 3], instance_count: usize, choice: &PointLightChoice) -> Option<(usize, GlVertexArray)> {
		let mut instance_cells = instance_buffer.instance_point_light_cells.borrow_mut();
		let cells = match instance_cells.as_mut() {
			Some(instance_cells) => {
				instance_cells.update(instance_buffer, mesh, offset);
				&instance_cells.cells
			}
			None => {
				instance_buffer.point_light_cells.as_ref()?
			}
		};
		let location = instance_buffer.layout.get_point_light_location()?;
		let mut list_holder = instance_buffer.point_light_lists.borrow_mut();
		let list_index = match list_holder.iter().position(|list| list.is_bounds_trusted == choice.is_bounds_trusted && list.is_baked_skipped == choice.is_baked_skipped) {
			Some(list_index) => {
				list_index
			}
			None => {
				let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("CellPointLights", BufferKind::Vertex, BufferUpdate::Sometimes, 0)).ok()?;
				list_holder.push(CellPointLights { buffer, is_bounds_trusted: choice.is_bounds_trusted, is_baked_skipped: choice.is_baked_skipped, key: None, value_list: Vec::new(), map_generation: None, instance_count: 0, maximum_count: 0, vertex_array_list: Vec::new() });
				list_holder.len() - 1
			}
		};
		let list = &mut list_holder[list_index];
		let key = Some((record.light_environment_id, record.point_light_version, choice.limit, cells.generation, cells.offset.get()));
		if list.key != key {
			list.key = key;
			list.upload(gl, record, cells, choice);
		}
		if list.instance_count < instance_count {
			return None;
		}
		if let Some((_, vertex_array)) = list.vertex_array_list.iter().find(|entry| entry.0 == mesh.mesh_id) {
			return Some((list.maximum_count, *vertex_array));
		}
		let vertex_array = Renderer3D::create_body_vertex_array(gl, mesh, |vertex_input| {
			Renderer3D::add_layout_attributes(vertex_input, &instance_buffer.layout, instance_buffer.buffer);
			vertex_input.add_buffer(list.buffer, 16, true, [(location, VertexFormat::Float4, 0)]);
		})?;
		list.vertex_array_list.push((mesh.mesh_id, vertex_array));
		Some((list.maximum_count, vertex_array))
	}

	//==============================================================================
	/// 칸마다 점광을 고르고 달라졌으면 번호 버퍼 올리기. (원본 uploadCellPointLights)
	//==============================================================================
	fn upload(&mut self, gl: &GlContext, record: &PointLightRecord, cells: &PointLightCells, choice: &PointLightChoice) {
		let offset = cells.offset.get();
		let shift: [f64; 3] = std::array::from_fn(|axis| offset[axis] - record.render_origin[axis]);
		let map_generation = cells.instance_cells.as_ref().map(|instance_cells| instance_cells.1);
		let mut is_changed = self.value_list.len() != cells.cell_list.len() || self.map_generation != map_generation;
		self.map_generation = map_generation;
		self.value_list.resize(cells.cell_list.len(), ([0.0; 4], 0));
		self.instance_count = 0;
		self.maximum_count = 0;
		for (value, cell) in self.value_list.iter_mut().zip(&cells.cell_list) {
			let sphere = [cell.center[0] + shift[0], cell.center[1] + shift[1], cell.center[2] + shift[2], cell.radius];
			let selected = record.select_point_lights(&sphere, choice.limit, choice.is_bounds_trusted, choice.is_baked_skipped);
			let selected_value = (selected.read_list(), cell.instance_count);
			is_changed = is_changed || *value != selected_value;
			*value = selected_value;
			self.instance_count += cell.instance_count;
			self.maximum_count = self.maximum_count.max(selected.get_indices().len());
		}
		if !is_changed || self.instance_count == 0 {
			return;
		}
		let mut list_values = Vec::with_capacity(self.instance_count * 4);
		match &cells.instance_cells {
			Some((instance_cells, _)) => {
				for cell_index in instance_cells {
					list_values.extend_from_slice(&self.value_list[*cell_index as usize].0);
				}
			}
			None => {
				for (list, instance_count) in &self.value_list {
					for _ in 0..*instance_count {
						list_values.extend_from_slice(list);
					}
				}
			}
		}
		gl.write_device_buffer(self.buffer, 0, float_slice_to_bytes(&list_values), true);
		#[cfg(test)]
		tests::CELL_UPLOADS.with(|uploads| uploads.borrow_mut().push(list_values));
	}
}

#[cfg(test)]
pub(crate) mod tests {
	// 시험이 칸마다의 번호를 올린 횟수와 자료를 본다.
	thread_local! {
		pub(crate) static CELL_UPLOADS: std::cell::RefCell<Vec<Vec<f32>>> = const { std::cell::RefCell::new(Vec::new()) };
	}
}
