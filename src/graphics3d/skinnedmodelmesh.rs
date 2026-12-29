//==============================================================================
//! 스킨 모형의 드로어블을 공통 그리기 길(Renderer3D, DrawQueue3D)의 모형으로 보이기. (vanilla.js graphics3d/skinnedmodelmesh.js)
//! - 드로어블마다 Renderer3D::create_mesh 의 결과와 같은 타입의 모형 하나를 짓는다. 꼭짓점과 번호 버퍼는 자산이 올린 것을 그대로 쓰고 다시 올리지 않는다.
//!   스킨 모형의 꼭짓점에 없는 칸(재질, 무늬, 인스턴스 행렬과 틴트, 파일에 없으면 색)은 값 하나짜리 버퍼를 인스턴스 어트리뷰트로 붙여 채운다.
//! - 파일의 꼭짓점 색(glTF COLOR_0)은 바탕색에 곱하는 선형 값이다. 엔진의 꼭짓점 색 칸은 sRGB 라 엔진의 색 공간 곡선으로 바꿔 꼭짓점마다 4 바이트로 올린다. (encode_vertex_colors)
//!   툰, Lit, Unlit 이 모두 바탕색에 곱하고, 알파는 Lit 과 Unlit 만 읽는다. (재질 키워드 vertexColor)
//! - 경계 구는 지금 자세의 것이다. 관절마다 그 관절을 따르는 꼭짓점의 바인드 자세 구를 한 번 셈해 두고(read_joint_bounds), 자세가 바뀔 때마다 관절 행렬로 옮긴 구들을 두른다(write_pose_bounds).
//!   스킨 꼭짓점은 관절마다 옮긴 자리의 가중 평균이라 옮긴 구들을 두른 구 안에 늘 든다.
//! - 그리기 꼴은 모형 전체의 꼴이나 드로어블마다의 꼴에 재질과 관절 행렬을 채운 것이다. (read_skinned_draw_options)
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::colorspace::ColorSpace;
use crate::core::graphic::{GlBuffer, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, IndexFormat, VertexFormat, VertexInputBuilder};
use crate::graphics3d::renderer3d::{float_slice_to_bytes, read_outline_vertex_data, ToonMesh, ToonMorphTexture, NEXT_MESH_ID};
use crate::graphics3d::skinnedmodel::{add_drawable_body_attributes, add_drawable_outline_attributes, read_index_format, Drawable, MeshDescription, MorphTarget, SkinnedModel};
use crate::graphics3d::toon::meshbuilder::MeshBuilder;
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

//==============================================================================
/// 값 하나짜리 버퍼의 꼴. (어트리뷰트 자리(ATTRIBUTE_LOCATIONS_3D), 값: vertexColor 흰색, vertexMaterial 빛남 없고 빛을 받음, vertexDetail 무늬 0, instanceMatrix0 ~ 3 단위 행렬, instanceTint 흰 틴트)
//==============================================================================
const CONSTANT_ATTRIBUTE_LIST: [(u32, &[f32]); 8] = [(2, &[1.0, 1.0, 1.0]), (3, &[0.0, 0.0]), (4, &[0.0, 0.0, 0.0, 0.0]), (7, &[1.0, 0.0, 0.0, 0.0]), (8, &[0.0, 1.0, 0.0, 0.0]), (9, &[0.0, 0.0, 1.0, 0.0]), (10, &[0.0, 0.0, 0.0, 1.0]), (11, &[1.0, 1.0, 1.0, 1.0])];
/// 인스턴스 어트리뷰트(instanceMatrix0 ~ 3, instanceTint)의 첫 자리.
const FIRST_INSTANCE_LOCATION: u32 = 7;
/// 값 하나짜리 버퍼의 바이트 수.
pub(crate) const CONSTANT_ATTRIBUTE_BYTE_COUNT: usize = 29 * 4;

//==============================================================================
/// 스킨 모형의 드로어블을 고르는 열쇠. (번호나 이름, 원본은 수나 글자)
/// - 이름은 드로어블의 재질 이름(material_name)이나 메시를 가진 노드의 이름이다. 같은 이름이 여럿이면 모두에 걸린다.
///
/// # 예제
/// 번호와 이름에서 짓기
/// ```rust
/// use vanilla::DrawableKey3D;
///
/// assert_eq!(DrawableKey3D::from(2), DrawableKey3D::Index(2));
/// assert_eq!(DrawableKey3D::from("Hair"), DrawableKey3D::Name("Hair"));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawableKey3D<'a> {
	/// 드로어블 번호. (SkinnedModel::get_drawable_list 의 자리)
	Index(usize),
	/// 재질 이름이나 메시 노드의 이름.
	Name(&'a str),
}

impl From<usize> for DrawableKey3D<'_> {
	//==============================================================================
	/// 드로어블 번호로.
	//==============================================================================
	fn from(index: usize) -> Self {
		DrawableKey3D::Index(index)
	}
}

impl<'a> From<&'a str> for DrawableKey3D<'a> {
	//==============================================================================
	/// 이름으로.
	//==============================================================================
	fn from(name: &'a str) -> Self {
		DrawableKey3D::Name(name)
	}
}

//==============================================================================
/// 스킨 모형의 드로어블 하나에 거는 그리기 꼴. (ToonRenderer::draw_skinned_model, DrawQueue3D::add_skinned_model 의 목록 원소, 원본은 { drawable, options } 객체)
/// - 그 드로어블은 모형 전체의 꼴 대신 이 꼴로 그린다. 모형 전체의 값을 이으려면 `..options` 로 적는다. (원본은 준 칸만 덮는다)
///
/// # 예제
/// 모형 전체를 붉게, 머리카락은 거기에 빛을 받지 않는 재질까지
/// ```rust
/// use vanilla::{DrawableKey3D, DrawableOptions3D, ToonDrawOptions, UnlitMaterial, UnlitMaterialOptions};
///
/// let hair_material = UnlitMaterial::new(UnlitMaterialOptions::default());
/// let options = ToonDrawOptions { tint_color: [1.0, 0.5, 0.5, 1.0], ..ToonDrawOptions::default() };
/// let drawable_options_list = [DrawableOptions3D { drawable: DrawableKey3D::Name("Hair"), options: ToonDrawOptions { mesh_material: Some(&hair_material), ..options } }];
/// assert_eq!(drawable_options_list[0].options.tint_color, options.tint_color);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct DrawableOptions3D<'a> {
	/// 걸 드로어블. (번호나 이름)
	pub drawable: DrawableKey3D<'a>,
	/// 그 드로어블의 그리기 꼴. (joint_matrices 와 morph_weights 는 모형의 것이라 읽지 않는다)
	pub options: ToonDrawOptions<'a>,
}

//==============================================================================
/// 관절마다의 바인드 자세 경계. (원본 readJointBounds 의 결과)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct JointBounds {
	/// 관절마다 (관절 번호, 가운데, 반지름). (번호 차례)
	pub(crate) sphere_list: Vec<(usize, [f64; 3], f64)>,
	/// 가중치 합이 1 에서 벗어난 가장 큰 값.
	pub(crate) weight_error: f64,
}

//==============================================================================
/// 메시 서술에 딸린 바깥선 껍데기의 꼴. (MToon 을 따르며 읽은 바깥선 재질의 프리미티브만, 원본 메시 서술의 outlineShell)
/// - 원본은 메시 서술의 칸이다. 러스트는 낸 판의 MeshDescription 을 칸을 다 적어 짓는 코드가 그대로 돌게 서술과 같은 차례의 목록으로 따로 둔다.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct OutlineShell {
	/// 굵기. (matrix 를 곱한 뒤의 길이)
	pub(crate) width: f64,
	/// 굵기를 재는 좌표로 옮기는 행렬. (스킨 없는 메시는 노드의 쉬는 월드 행렬, 스킨 메시는 단위 행렬)
	pub(crate) matrix: Matrix4,
}

//==============================================================================
/// 드로어블의 바깥선 껍데기. (자산이 쥐고 인스턴스가 나눠 쓴다, 원본 드로어블의 outlineVertexArray, outlineBuffer, outlineIndexBuffer, outlineIndexCount, outlineMorphTexture)
/// - 껍데기의 점은 몸의 꼭짓점과 같은 차례라 관절, 가중치, UV 는 몸의 버퍼를 같이 읽고 자리와 번호 버퍼만 더 올린다.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawableOutline {
	/// 버텍스 어레이.
	pub(crate) vertex_array: GlVertexArray,
	/// 꼭짓점마다 [바탕 자리 3, 미는 쪽 3].
	pub(crate) buffer: GlBuffer,
	/// 번호 버퍼. (u32)
	pub(crate) index_buffer: GlBuffer,
	/// 번호 수.
	pub(crate) index_count: usize,
	/// 노멀 델타를 뺀 모프 텍스처. (노멀 델타가 없으면 None 이고 몸의 텍스처를 같이 읽는다, 나눠 쓰는지는 드로어블의 is_morph_texture_shared 와 같다)
	pub(crate) morph_texture: Option<GlTexture>,
}

//==============================================================================
/// 값 하나짜리 버퍼 짓기. (자산마다 하나, 드로어블이 모두 같이 쓴다)
//==============================================================================
pub(crate) fn create_constant_attribute_buffer(gl: &crate::GlContext) -> Result<GlBuffer, String> {
	let values: Vec<f32> = CONSTANT_ATTRIBUTE_LIST.iter().flat_map(|(_, default_values)| default_values.iter().copied()).collect();
	gl.create_device_buffer(&BufferDescriptor::new_filled("SkinnedConstantAttributes", BufferKind::Vertex, BufferUpdate::Rarely, float_slice_to_bytes(&values)))
}

//==============================================================================
/// 값 하나짜리 버퍼를 지을 버텍스 어레이에 더하기. (인스턴스마다 하나씩 읽는 어트리뷰트라 보통 그리기의 모든 꼭짓점이 같은 값을 읽는다)
/// - is_instanced 면 인스턴스 행렬과 틴트는 더하지 않는다. (묶음 자리의 인스턴스 버퍼가 채운다)
/// - 꼭짓점 색 버퍼(encode_vertex_colors 의 바이트를 올린 것)가 있으면 색 어트리뷰트는 값 하나짜리 버퍼의 흰색 대신 그것을 꼭짓점마다 하나씩 읽는다.
//==============================================================================
pub(crate) fn add_constant_attributes(vertex_input: &mut VertexInputBuilder, buffer: GlBuffer, color_buffer: Option<GlBuffer>, is_instanced: bool) {
	let (color_location, _) = CONSTANT_ATTRIBUTE_LIST[0];
	let mut offset = 0;
	let attribute_list = CONSTANT_ATTRIBUTE_LIST.map(|(location, default_values)| {
		let attribute = (location, VertexFormat::new_float(default_values.len()), offset);
		offset += default_values.len() * 4;
		attribute
	});
	vertex_input.add_buffer(buffer, CONSTANT_ATTRIBUTE_BYTE_COUNT, true, attribute_list.into_iter().filter(|(location, _, _)| (color_buffer.is_none() || *location != color_location) && (!is_instanced || *location < FIRST_INSTANCE_LOCATION)));
	if let Some(color_buffer) = color_buffer {
		vertex_input.add_buffer(color_buffer, 4, false, [(color_location, VertexFormat::Unorm8x4, 0)]);
	}
}

//==============================================================================
/// 드로어블의 꼭짓점 입력. (자동 인스턴싱이 묶음 자리의 인스턴스 버퍼와 함께 버텍스 어레이를 다시 지을 때 읽는다, 원본 mesh 의 attachBody 와 attachOutline 이 쥔 것)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct DrawableInput {
	vertex_buffer_list: Vec<GlBuffer>,
	uv_component_count: usize,
	color_buffer: Option<GlBuffer>,
	index: Option<(GlBuffer, IndexFormat)>,
	outline: Option<(GlBuffer, GlBuffer)>,
	constant_attribute_buffer: GlBuffer,
	constant_row_count: Arc<AtomicUsize>,
}

impl DrawableInput {
	//==============================================================================
	/// 몸의 꼭짓점과 번호 버퍼를 지을 버텍스 어레이에 더하기. (원본 attachBody)
	//==============================================================================
	pub(crate) fn add_body(&self, vertex_input: &mut VertexInputBuilder) {
		add_drawable_body_attributes(vertex_input, &self.vertex_buffer_list, self.uv_component_count);
		add_constant_attributes(vertex_input, self.constant_attribute_buffer, self.color_buffer, true);
		if let Some((index_buffer, index_format)) = self.index {
			vertex_input.set_index(index_buffer, index_format);
		}
	}

	//==============================================================================
	/// 바깥선 껍데기를 지을 버텍스 어레이에 더하기. (껍데기가 없으면 아무것도, 원본 attachOutline)
	//==============================================================================
	pub(crate) fn add_outline(&self, vertex_input: &mut VertexInputBuilder) {
		if let Some((outline_buffer, outline_index_buffer)) = self.outline {
			add_drawable_outline_attributes(vertex_input, &self.vertex_buffer_list, self.uv_component_count, outline_buffer, outline_index_buffer);
			add_constant_attributes(vertex_input, self.constant_attribute_buffer, None, true);
		}
	}

	//==============================================================================
	/// 값 하나짜리 버퍼를 인스턴스 수만큼 늘리기. (같은 값을 줄마다 되풀이해 담는다, 버퍼는 그대로라 지어 둔 버텍스 어레이도 그대로 쓴다, 원본 reserveConstantAttributes)
	//==============================================================================
	pub(crate) fn reserve_instances(&self, gl: &crate::GlContext, instance_count: usize) {
		let row_count = self.constant_row_count.load(Ordering::Relaxed);
		if instance_count <= row_count {
			return;
		}
		let next_row_count = instance_count.max(row_count * 2);
		let row: Vec<f32> = CONSTANT_ATTRIBUTE_LIST.iter().flat_map(|(_, default_values)| default_values.iter().copied()).collect();
		gl.write_device_buffer(self.constant_attribute_buffer, 0, float_slice_to_bytes(&row.repeat(next_row_count)), true);
		self.constant_row_count.store(next_row_count, Ordering::Relaxed);
	}
}

//==============================================================================
/// 선형 꼭짓점 색을 엔진의 꼭짓점 색 칸 값으로 바꾸기. (꼭짓점마다 선형 [r, g, b, a], rgb 는 sRGB, a 는 그대로, 0 ~ 255 로 반올림, 툰 GLB 읽기가 바탕색을 꼭짓점 색으로 담는 곡선과 같다, 원본 encodeVertexColors)
/// - 감마 색 공간이면 pow 1 / 2.2, 선형 색 공간이면 sRGB 표준 곡선이다. (셰이더가 푸는 곡선의 역)
//==============================================================================
pub(crate) fn encode_vertex_colors(vertex_colors: &[f64], color_space: ColorSpace) -> Vec<u8> {
	vertex_colors.iter().enumerate().map(|(index, value)| {
		let mut value = value.clamp(0.0, 1.0);
		if index % 4 != 3 {
			value = match color_space {
				ColorSpace::Linear => {
					if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
				}
				_ => {
					value.powf(1.0 / 2.2)
				}
			};
		}
		(value * 255.0 + 0.5).floor() as u8
	}).collect()
}

//==============================================================================
/// 메시 서술의 꼭짓점 색. (꼭짓점마다 다 있을 때만, 없거나 모자라면 None)
//==============================================================================
pub(crate) fn read_vertex_colors(mesh_description: &MeshDescription) -> Option<&[f64]> {
	mesh_description.vertex_colors.as_deref().filter(|vertex_colors| !vertex_colors.is_empty() && vertex_colors.len() == mesh_description.positions.len() / 3 * 4)
}

//==============================================================================
/// 관절마다의 바인드 자세 경계 구 셈하기. (그 관절의 가중치가 0 보다 큰 꼭짓점을 두른 구, 가운데는 상자의 가운데, 올릴 때 한 번)
/// - 가중치의 합이 1 이 아닌 꼭짓점은 그만큼 원점 쪽이나 바깥으로 벗어난다. 가장 크게 벗어난 몫을 weight_error 로 돌려주어 자세 경계가 그만큼 넓힌다.
/// - 자리와 가중치는 GPU 에 올리는 f32 로 맞춘 값이다. (원본 Float32Array)
//==============================================================================
pub(crate) fn read_joint_bounds(mesh_description: &MeshDescription) -> JointBounds {
	let vertex_count = (mesh_description.positions.len() / 3).min(mesh_description.weights.len() / 4).min(mesh_description.joints.len() / 4);
	let read_position = |vertex_index: usize| -> [f64; 3] { std::array::from_fn(|axis| mesh_description.positions[vertex_index * 3 + axis] as f32 as f64) };
	let read_influence = |vertex_index: usize, slot_index: usize| (mesh_description.joints[vertex_index * 4 + slot_index] as usize, mesh_description.weights[vertex_index * 4 + slot_index] as f32 as f64);
	let mut box_table: BTreeMap<usize, ([f64; 3], [f64; 3])> = BTreeMap::new();
	let mut weight_error = 0.0f64;
	for vertex_index in 0..vertex_count {
		let position = read_position(vertex_index);
		let mut weight_sum = 0.0;
		for slot_index in 0..4 {
			let (joint_index, weight) = read_influence(vertex_index, slot_index);
			weight_sum += weight;
			if weight > 0.0 {
				let (minimum, maximum) = box_table.entry(joint_index).or_insert(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
				for axis in 0..3 {
					minimum[axis] = minimum[axis].min(position[axis]);
					maximum[axis] = maximum[axis].max(position[axis]);
				}
			}
		}
		weight_error = weight_error.max((1.0 - weight_sum).abs());
	}
	let mut sphere_table: BTreeMap<usize, ([f64; 3], f64)> = box_table.into_iter().map(|(joint_index, (minimum, maximum))| (joint_index, (std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5), 0.0))).collect();
	for vertex_index in 0..vertex_count {
		let position = read_position(vertex_index);
		for slot_index in 0..4 {
			let (joint_index, weight) = read_influence(vertex_index, slot_index);
			if weight > 0.0 {
				if let Some((center, radius)) = sphere_table.get_mut(&joint_index) {
					*radius = radius.max(read_distance(&position, center));
				}
			}
		}
	}
	JointBounds { sphere_list: sphere_table.into_iter().map(|(joint_index, (center, radius))| (joint_index, center, radius)).collect(), weight_error }
}

//==============================================================================
/// 두 자리의 거리.
//==============================================================================
fn read_distance(first: &[f64; 3], second: &[f64; 3]) -> f64 {
	let delta: [f64; 3] = std::array::from_fn(|axis| first[axis] - second[axis]);
	(delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt()
}

//==============================================================================
/// 모프 타깃이 꼭짓점 하나를 옮길 수 있는 가장 긴 길이. (꼭짓점마다 타깃들의 위치 델타 길이를 더한 것 가운데 가장 큰 것, 가중치 1 까지)
//==============================================================================
pub(crate) fn read_morph_reach(morph_target_list: &[MorphTarget], vertex_count: usize) -> f64 {
	let mut reach_list = vec![0.0f64; if morph_target_list.is_empty() { 0 } else { vertex_count }];
	for morph_target in morph_target_list {
		for (reach, delta) in reach_list.iter_mut().zip(morph_target.position_deltas.chunks_exact(3)) {
			let delta: [f64; 3] = std::array::from_fn(|axis| delta[axis] as f32 as f64);
			*reach += (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
		}
	}
	reach_list.into_iter().fold(0.0, f64::max)
}

//==============================================================================
/// 메시 서술의 몸으로 바깥선 껍데기의 자료 짓기. (read_glb_arrays 가 짓는 껍데기와 같은 셈 MeshBuilder::add_triangle_shell, 점은 몸의 꼭짓점과 같은 차례, 원본 createOutlineShellData)
/// - 굵기는 outline_shell 의 matrix 를 곱한 뒤의 길이다. 미는 쪽은 메시 좌표로 되돌려 담는다.
/// - 돌려주는 것은 꼭짓점마다 [바탕 자리 3, 미는 쪽 3] 과 껍데기 번호다. (남은 세모가 없으면 None)
//==============================================================================
pub(crate) fn create_outline_shell_data(mesh_description: &MeshDescription, normals: &[f64], outline_shell: &OutlineShell) -> Option<(Vec<f32>, Vec<u32>)> {
	let positions = &mesh_description.positions;
	let vertex_count = positions.len() / 3;
	let indices: Vec<u32> = match mesh_description.indices.as_ref() {
		Some(indices) => {
			(0..indices.len()).map(|position| indices.get(position) as u32).collect()
		}
		None => {
			(0..vertex_count as u32).collect()
		}
	};
	let mut builder = MeshBuilder::new();
	builder.add_triangle_shell(positions, normals, &indices, &outline_shell.matrix, outline_shell.width, None, None);
	let arrays = builder.read_arrays();
	if arrays.outline_index_data.is_empty() {
		return None;
	}
	let mut vertex_data = read_outline_vertex_data(&arrays.outline_vertex_data, &arrays.outline_base_data);
	let inverse_elements = Matrix4::create_inverse(&outline_shell.matrix).elements.map(|value| value as f64);
	for (vertex_index, vertex) in vertex_data.chunks_exact_mut(6).enumerate() {
		let push: [f64; 3] = std::array::from_fn(|axis| vertex[3 + axis] as f64);
		for axis in 0..3 {
			vertex[axis] = positions[vertex_index * 3 + axis] as f32;
			vertex[3 + axis] = (inverse_elements[axis] * push[0] + inverse_elements[4 + axis] * push[1] + inverse_elements[8 + axis] * push[2]) as f32;
		}
	}
	Some((vertex_data, arrays.outline_index_data))
}

//==============================================================================
/// 드로어블의 공통 길 모형 짓기. (인스턴스마다, Renderer3D::create_mesh 의 결과와 같은 타입, 버퍼와 버텍스 어레이는 자산의 것이라 지우지 않는다)
/// - sync_drawable_mesh 로 모프 칸을, write_pose_bounds 로 경계 구를 채운다.
//==============================================================================
pub(crate) fn create_drawable_mesh(drawable: &Drawable, outline: Option<&DrawableOutline>, constant_attribute_buffer: GlBuffer, constant_row_count: &Arc<AtomicUsize>, uv_component_count: usize) -> ToonMesh {
	let has_vertex_color = read_vertex_colors(&drawable.mesh_description).is_some();
	let drawable_input = DrawableInput {
		vertex_buffer_list: drawable.vertex_buffer_list.clone(),
		uv_component_count,
		color_buffer: drawable.vertex_buffer_list.last().copied().filter(|_| has_vertex_color),
		index: drawable.index_buffer.map(|index_buffer| (index_buffer, read_index_format(drawable.index_component_type))),
		outline: outline.map(|outline| (outline.buffer, outline.index_buffer)),
		constant_attribute_buffer,
		constant_row_count: Arc::clone(constant_row_count),
	};
	ToonMesh {
		mesh_id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
		body_vertex_array: drawable.vertex_array,
		body_index_count: if drawable.is_indexed { drawable.index_count } else { drawable.vertex_count } as i32,
		outline_vertex_array: outline.map(|outline| outline.vertex_array),
		outline_index_count: outline.map_or(0, |outline| outline.index_count) as i32,
		instance_buffer: constant_attribute_buffer,
		buffer_list: Vec::new(),
		is_skinned: true,
		has_uv: uv_component_count > 0,
		has_second_uv: uv_component_count == 4,
		bounding_center: [0.0; 3],
		bounding_radius: 0.0,
		vertex_buffer: constant_attribute_buffer,
		vertex_data_copy: RefCell::new(None),
		skin_buffer: None,
		uv_buffer: None,
		body_index_buffer: drawable.index_buffer.unwrap_or(constant_attribute_buffer),
		outline_buffer: None,
		outline_skin_buffer: None,
		outline_color_buffer: Cell::new(None),
		outline_color_source: RefCell::new(None),
		outline_color_vertex_array_list: RefCell::new(Vec::new()),
		outline_depth_buffer: None,
		outline_uv_buffer: None,
		outline_index_buffer: None,
		morph: None,
		outline_morph: None,
		morph_target_names: Vec::new(),
		morph_weights: Vec::new(),
		body_index_component_type: if drawable.is_indexed { drawable.index_component_type } else { 0 },
		probe_bounds: None,
		point_lights: RefCell::new(None),
		is_skinned_drawable: true,
		drawable_input: Some(drawable_input),
		has_vertex_color,
		is_pose_mirrored: false,
	}
}

//==============================================================================
/// 공통 길 모형의 모프 칸을 드로어블에 맞추기. (모프 텍스처를 올렸거나 타깃을 더했거나 가중치를 바꾼 뒤)
//==============================================================================
pub(crate) fn sync_drawable_mesh(mesh: &mut ToonMesh, drawable: &Drawable, outline: Option<&DrawableOutline>) {
	mesh.morph_weights.clear();
	mesh.morph_weights.extend_from_slice(&drawable.morph_weights);
	let Some(texture) = drawable.morph_texture else {
		mesh.morph = None;
		mesh.outline_morph = None;
		return;
	};
	let target_count = drawable.morph_target_list.len();
	if mesh.morph.as_ref().is_some_and(|morph| morph.texture == texture && morph.target_count == target_count) {
		return;
	}
	let morph = ToonMorphTexture { texture, texture_width: drawable.morph_texture_width as usize, rows_per_target: drawable.morph_rows_per_target as usize, first_vertex: 0, vertex_count: drawable.vertex_count, target_count };
	mesh.morph = Some(morph);
	// 껍데기의 점은 몸의 꼭짓점과 같은 차례다. (노멀 델타가 있으면 그것을 뺀 텍스처로, 껍데기의 노멀 칸은 미는 쪽이다)
	mesh.outline_morph = outline.map(|outline| ToonMorphTexture { texture: outline.morph_texture.unwrap_or(texture), ..morph });
	mesh.morph_target_names = drawable.morph_target_list.iter().map(|morph_target| morph_target.name.clone()).collect();
}

//==============================================================================
/// 지금 자세의 경계 구 셈하기. (관절마다의 바인드 자세 구를 관절 행렬로 옮겨 두른다, 모프가 옮길 수 있는 길이만큼 넓힌다)
/// - sphere_scratch 는 다시 쓰는 칸이다. (옮긴 구마다 가운데와 반지름)
//==============================================================================
pub(crate) fn read_pose_bounds(joint_bounds: &JointBounds, joint_matrix_array: &[f32], morph_reach: f64, morph_weights: &[f32], sphere_scratch: &mut Vec<([f64; 3], f64)>) -> ([f64; 3], f64) {
	sphere_scratch.clear();
	let reach = if morph_reach > 0.0 { morph_reach * morph_weights.iter().fold(1.0f64, |scale, weight| scale.max((*weight as f64).abs())) } else { 0.0 };
	let mut minimum = [f64::INFINITY; 3];
	let mut maximum = [f64::NEG_INFINITY; 3];
	for (joint_index, bind_center, bind_radius) in joint_bounds.sphere_list.iter() {
		let Some(elements) = joint_matrix_array.get(joint_index * 16..joint_index * 16 + 16) else {
			continue;
		};
		let column = |column_index: usize| -> [f64; 3] { std::array::from_fn(|axis| elements[column_index * 4 + axis] as f64) };
		let (column_x, column_y, column_z, translation) = (column(0), column(1), column(2), column(3));
		let center: [f64; 3] = std::array::from_fn(|axis| column_x[axis] * bind_center[0] + column_y[axis] * bind_center[1] + column_z[axis] * bind_center[2] + translation[axis]);
		// 행렬이 길이를 늘리는 가장 큰 배. (열끼리의 안쪽 곱으로 잡은 위쪽 한계, 돌림과 배율이면 가장 긴 열의 길이와 같고 기울면 그보다 크다)
		let dot = |first: &[f64; 3], second: &[f64; 3]| first[0] * second[0] + first[1] * second[1] + first[2] * second[2];
		let dot_xy = dot(&column_x, &column_y).abs();
		let dot_xz = dot(&column_x, &column_z).abs();
		let dot_yz = dot(&column_y, &column_z).abs();
		let scale = (dot(&column_x, &column_x) + dot_xy + dot_xz).max(dot(&column_y, &column_y) + dot_xy + dot_yz).max(dot(&column_z, &column_z) + dot_xz + dot_yz).sqrt();
		let radius = (bind_radius + reach) * scale;
		for axis in 0..3 {
			minimum[axis] = minimum[axis].min(center[axis] - radius);
			maximum[axis] = maximum[axis].max(center[axis] + radius);
		}
		sphere_scratch.push((center, radius));
	}
	if sphere_scratch.is_empty() {
		return ([0.0; 3], 0.0);
	}
	let center: [f64; 3] = std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5);
	let mut bounding_radius = sphere_scratch.iter().fold(0.0f64, |radius, (sphere_center, sphere_radius)| radius.max(read_distance(sphere_center, &center) + sphere_radius));
	if joint_bounds.weight_error > 0.0 {
		bounding_radius += joint_bounds.weight_error * (read_distance(&center, &[0.0; 3]) + bounding_radius);
	}
	(center, bounding_radius)
}

//==============================================================================
/// 지금 자세의 첫 관절 행렬이 거울(행렬식이 음수)인지. (음수 크기의 노드로 뒤집은 부품은 감기를 뒤집어 그려야 앞면이 보이고 노멀이 바깥을 본다, is_mirrored_mesh, 원본은 writePoseBounds 가 같이 적는다)
//==============================================================================
pub(crate) fn is_pose_mirrored(joint_bounds: &JointBounds, joint_matrix_array: &[f32]) -> bool {
	let Some(elements) = joint_bounds.sphere_list.iter().find_map(|(joint_index, _, _)| joint_matrix_array.get(joint_index * 16..joint_index * 16 + 16)) else {
		return false;
	};
	let element = |index: usize| elements[index] as f64;
	element(0) * (element(5) * element(10) - element(6) * element(9)) - element(4) * (element(1) * element(10) - element(2) * element(9)) + element(8) * (element(1) * element(6) - element(2) * element(5)) < 0.0
}

//==============================================================================
/// 모형 전체의 경계 구 셈하기. (드로어블마다의 경계 구를 두른다, 라이트 프로브와 반사 프로브를 드로어블이 모두 이 자리에서 고른다)
//==============================================================================
pub(crate) fn read_model_bounds(mesh_list: &[ToonMesh]) -> ([f64; 3], f64) {
	if mesh_list.is_empty() {
		return ([0.0; 3], 0.0);
	}
	let center: [f64; 3] = std::array::from_fn(|axis| {
		let minimum = mesh_list.iter().fold(f64::INFINITY, |minimum, mesh| minimum.min(mesh.bounding_center[axis] - mesh.bounding_radius));
		let maximum = mesh_list.iter().fold(f64::NEG_INFINITY, |maximum, mesh| maximum.max(mesh.bounding_center[axis] + mesh.bounding_radius));
		(minimum + maximum) * 0.5
	});
	let radius = mesh_list.iter().fold(0.0f64, |radius, mesh| radius.max(read_distance(&mesh.bounding_center, &center) + mesh.bounding_radius));
	(center, radius)
}

//==============================================================================
/// 드로어블 하나를 그릴 꼴 읽기. (드로어블마다의 꼴이 있으면 그것, 없으면 모형 전체의 꼴에 재질과 지금 자세의 관절 행렬과 모프 가중치를 채운다, 원본 findDrawableOptions 와 writeSkinnedDrawOptions)
/// - 번호나 이름이 맞는 것 가운데 목록의 뒤 것이다. 꼴에 재질(material, mesh_material)이 없으면 드로어블의 재질로 그린다.
/// - 스킨 자료가 없는 드로어블이면 None.
//==============================================================================
pub(crate) fn read_skinned_draw_options<'a>(skinned_model: &'a SkinnedModel, drawable_index: usize, options: &ToonDrawOptions<'a>, drawable_options_list: &[DrawableOptions3D<'a>]) -> Option<ToonDrawOptions<'a>> {
	let drawable = skinned_model.get_drawable_list().get(drawable_index)?;
	let skin = skinned_model.get_skin_list().get(drawable.skin_index)?;
	let mut draw_options = find_drawable_options(skinned_model, drawable_index, drawable_options_list).unwrap_or(*options);
	if draw_options.mesh_material.is_none() && draw_options.material.is_none() {
		draw_options.mesh_material = Some(&*drawable.material);
	}
	draw_options.joint_matrices = Some(&skin.joint_matrix_array);
	draw_options.morph_weights = if drawable.morph_weights.is_empty() { None } else { Some(&drawable.morph_weights) };
	Some(draw_options)
}

//==============================================================================
/// 드로어블마다의 꼴 목록에서 그 드로어블의 것 찾기. (원본 findDrawableOptions, 번호나 재질 이름이나 메시 노드의 이름, 여럿이 맞으면 뒤 것, 없으면 None)
//==============================================================================
pub(crate) fn find_drawable_options<'a>(skinned_model: &SkinnedModel, drawable_index: usize, drawable_options_list: &[DrawableOptions3D<'a>]) -> Option<ToonDrawOptions<'a>> {
	let drawable = skinned_model.get_drawable_list().get(drawable_index)?;
	let node_name = drawable.node_index.and_then(|node_index| skinned_model.get_node_list().get(node_index)).map(|node| node.name.as_str());
	let is_matched = |key: &DrawableKey3D| match key {
		DrawableKey3D::Index(index) => *index == drawable_index,
		DrawableKey3D::Name(name) => !name.is_empty() && (*name == drawable.material_name || Some(*name) == node_name),
	};
	drawable_options_list.iter().rev().find(|entry| is_matched(&entry.drawable)).map(|entry| entry.options)
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 관절 행렬과 모프 가중치로 옮긴 꼭짓점 목록.
	//==============================================================================
	fn skin_positions(mesh_description: &MeshDescription, morph_targets: &[MorphTarget], joint_matrix_array: &[f32], morph_weights: &[f32]) -> Vec<[f64; 3]> {
		(0..mesh_description.positions.len() / 3).map(|vertex_index| {
			let position: [f64; 3] = std::array::from_fn(|axis| mesh_description.positions[vertex_index * 3 + axis] + morph_targets.iter().zip(morph_weights).map(|(morph_target, weight)| *weight as f64 * morph_target.position_deltas[vertex_index * 3 + axis]).sum::<f64>());
			let mut skinned = [0.0; 3];
			for slot_index in 0..4 {
				let weight = mesh_description.weights[vertex_index * 4 + slot_index];
				if weight == 0.0 {
					continue;
				}
				let elements = &joint_matrix_array[mesh_description.joints[vertex_index * 4 + slot_index] as usize * 16..];
				for (axis, value) in skinned.iter_mut().enumerate() {
					*value += weight * (elements[axis] as f64 * position[0] + elements[4 + axis] as f64 * position[1] + elements[8 + axis] as f64 * position[2] + elements[12 + axis] as f64);
				}
			}
			skinned
		}).collect()
	}

	//==============================================================================
	/// 자리에서 가장 먼 점까지의 거리.
	//==============================================================================
	fn read_reach(points: &[[f64; 3]], center: &[f64; 3]) -> f64 {
		points.iter().fold(0.0, |reach, point| reach.max(read_distance(point, center)))
	}

	//==============================================================================
	/// 점들을 두른 구의 반지름. (상자의 가운데)
	//==============================================================================
	fn read_sphere_radius(points: &[[f64; 3]]) -> f64 {
		let center: [f64; 3] = std::array::from_fn(|axis| (points.iter().fold(f64::INFINITY, |minimum, point| minimum.min(point[axis])) + points.iter().fold(f64::NEG_INFINITY, |maximum, point| maximum.max(point[axis]))) * 0.5);
		read_reach(points, &center)
	}

	//==============================================================================
	/// 지금 자세의 경계 구에 스킨 꼭짓점이 모두 드는지. (원본 tests/graphics3d/skinnedmodelbounds.test.mjs 와 같은 모형, 같은 시각)
	//==============================================================================
	#[test]
	fn pose_bounds_contain_every_skinned_vertex() {
		let asset_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain");
		for (file_name, expected_average) in [("fox.glb", 1.0578), ("mannequin_female.glb", 1.0496)] {
			let (json, binary_buffer) = SkinnedModel::read_glb_chunks(&std::fs::read(asset_directory.join(file_name)).unwrap()).unwrap();
			let mut model = SkinnedModel::create_without_shader_program();
			let (mesh_description_list, _) = model.interpret_content(&json, &binary_buffer).unwrap();
			let joint_bounds_list: Vec<JointBounds> = mesh_description_list.iter().map(read_joint_bounds).collect();
			let mut ratio_list = Vec::new();
			for clip_name in model.get_animation_name_list() {
				model.play_animation(&clip_name, 0.0);
				for _ in 0..12 {
					model.update(0.125);
					for (mesh_description, joint_bounds) in mesh_description_list.iter().zip(joint_bounds_list.iter()) {
						let joint_matrix_array = &model.get_skin_list()[mesh_description.skin_index].joint_matrix_array;
						let (center, radius) = read_pose_bounds(joint_bounds, joint_matrix_array, 0.0, &[], &mut Vec::new());
						let points = skin_positions(mesh_description, &[], joint_matrix_array, &[]);
						let reach = read_reach(&points, &center);
						assert!(reach <= radius * 1.000001, "{} {}: {} {}", file_name, clip_name, reach, radius);
						ratio_list.push(radius / read_sphere_radius(&points));
					}
				}
			}
			let average = ratio_list.iter().sum::<f64>() / ratio_list.len() as f64;
			assert!((average - expected_average).abs() < 0.0002, "{}: {}", file_name, average);
		}
	}

	//==============================================================================
	/// 꼭짓점 색의 바이트. (rgb 는 엔진 색 공간의 곡선, 알파는 그대로, 범위 밖은 자른다, 원본과 같은 값)
	//==============================================================================
	#[test]
	fn vertex_colors_follow_color_space() {
		let vertex_colors = [0.0, 0.5, 1.0, 0.5, -1.0, 2.0, 0.002, 0.25];
		assert_eq!(encode_vertex_colors(&vertex_colors, ColorSpace::Gamma), [0, 186, 255, 128, 0, 255, 15, 64]);
		assert_eq!(encode_vertex_colors(&vertex_colors, ColorSpace::Linear), [0, 188, 255, 128, 0, 255, 7, 64]);
	}

	//==============================================================================
	/// 기울고 배율이 다른 관절, 가중치 합이 1 이 아닌 꼭짓점, 모프 타깃에서도 안에 든다. (원본과 같은 값)
	//==============================================================================
	#[test]
	fn pose_bounds_cover_sheared_joints_and_morph_targets() {
		let create_target = |name: &str, position_deltas: Vec<f64>| MorphTarget { name: String::from(name), position_deltas, normal_deltas: None };
		let morph_targets = [create_target("first", vec![0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), create_target("second", vec![0.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 0.0, 0.0, 0.0])];
		let mesh_description = MeshDescription {
			positions: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, -1.0, -1.0, 0.5, 2.0, 1.0, -1.0, 0.5, 0.5, 0.5],
			normals: None,
			texture_coordinates: None,
			second_texture_coordinates: None,
			vertex_colors: None,
			joints: vec![0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0],
			weights: vec![1.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.75, 0.5, 0.0, 0.0, 0.25, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
			indices: None,
			skin_index: 0,
			material_index: None,
			material_name: String::new(),
			node_index: None,
			morph_targets: Vec::new(),
			morph_weights: Vec::new(),
		};
		let joint_matrix_array: [f32; 32] = [1.0, 0.5, 0.0, 0.0, 0.75, 1.0, 0.0, 0.0, 0.0, 0.25, 2.0, 0.0, 3.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -2.0, 1.0, 1.0];
		let joint_bounds = read_joint_bounds(&mesh_description);
		assert_eq!((joint_bounds.weight_error, joint_bounds.sphere_list.len()), (1.0, 2));
		let morph_reach = read_morph_reach(&morph_targets, 6);
		assert!((morph_reach - 0.75).abs() < 1e-12);
		for (morph_weights, expected_radius) in [([0.0f32, 0.0], 22.026010), ([1.0, 1.0], 22.026010), ([-1.0, 0.5], 22.026010), ([2.0, -2.0], 25.874669)] {
			let (center, radius) = read_pose_bounds(&joint_bounds, &joint_matrix_array, morph_reach, &morph_weights, &mut Vec::new());
			let reach = read_reach(&skin_positions(&mesh_description, &morph_targets, &joint_matrix_array, &morph_weights), &center);
			assert!(reach <= radius && (radius - expected_radius).abs() < 1e-5, "{:?}: {} {}", morph_weights, reach, radius);
		}
	}
}
