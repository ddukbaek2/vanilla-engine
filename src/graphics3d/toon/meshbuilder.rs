//==============================================================================
//! 툰 3D 모형 짓기. (vanilla.js graphics3d/toon/meshbuilder.js 의 MeshBuilder 와 기본 도형)
//! - 툰 3D(점토 같은 한 색 재질과 바깥선)를 그릴 꼭짓점 배열을 짓는다. 한 게임의 판 3D 에서 왔다. (three.js 의 기본 도형과 같은 꼴)
//! - 도형은 가운데가 원점인 자기 좌표로 짓는다. 부품을 더할 때 자리, 돌림, 크기를 곱해 한 덩어리에 담는다.
//! - 꼭짓점 하나는 자리 3, 노멀 3, 색 3(sRGB), 재질 2(빛남의 세기, 빛을 받지 않음), 무늬 4(무늬 번호, 무늬 색) 이다.
//!   무늬 번호와 색의 뜻은 그리는 셰이더가 정한다. (0 이면 무늬 없음)
//! - 텍스처 좌표(UV)는 꼭짓점 배열 밖의 uv_data 에 꼭짓점마다 2 씩 따로 담는다. UV 를 준 꼭짓점이 하나라도 있으면 나머지는 0 으로 채운다. (도형의 uvs, add_triangles_with_uvs)
//! - 2 번 UV 도 같은 꼴로 uv1_data 에 담는다. (도형의 uvs1, add_triangles_with_uvs 의 uvs1, GLB 의 TEXCOORD_1, 천사 고리처럼 두 번째 펼침을 읽는 것)
//!   (0, 0) 이 그림의 왼쪽 위다. (glTF 와 같음) 기본 도형은 모두 uvs 를 짓는다. 도형마다의 펼침은 ToonGeometry 와 각 create_*_geometry 설명에 있다.
//! - 재질 범위(material_ranges)는 몸의 꼭짓점 번호 가운데 한 재질이 든 자리다. GLB 읽기가 프리미티브마다 담는다. (재질 이름, extras, 텍스처, ToonDrawOptions 의 index_start, index_count)
//! - 바깥선은 부품의 점마다 같은 굵기로 민 껍데기다. 뒷면만 그리므로 따로 담는다. (inverted hull)
//! - 모프 타깃(블렌드 셰이프)은 add_morph_targets(몸), add_outline_morph_targets(껍데기)로 담는다. 이름이 같은 타깃은 한 타깃으로 모이고, read_arrays 가 델타가 든 꼭짓점 범위 하나에 촘촘한 델타를 담는다. (ToonRenderer 가 그리기 꼴의 morph_weights 로 건다)
//! - 삼각형의 감기는 꼭짓점 노멀을 보고 바깥이 앞면이 되게 맞춘다. (뒷면 가리기와 바깥선이 감기에 기댄다)
//==============================================================================
use std::collections::HashMap;
use std::f64::consts::PI;

use serde_json::Value;

use crate::base::matrix4::Matrix4;
use crate::graphics3d::materialbase::CullMode;
use crate::graphics3d::skinnedmodel::MorphTarget;
use crate::graphics3d::toon::glbmeshreader::ToonSkeleton;
use crate::graphics3d::toon::toonmaterial::ToonBlendMode;
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;

/// 꼭짓점 하나의 수 개수. (자리 3, 노멀 3, 색 3, 재질 2, 무늬 4)
pub const VERTEX_FLOAT_COUNT: usize = 15;
/// 뼈대가 있는 모형의 꼭짓점마다 따로 담는 수 개수. (뼈대 번호 4, 무게 4)
pub const SKIN_FLOAT_COUNT: usize = 8;
/// 바깥선의 기본 굵기.
pub const DEFAULT_OUTLINE_WIDTH: f64 = 0.02;
/// 바깥선을 모서리에서 더 밀 때 쓰는 가장 작은 코사인. (뾰족한 끝이 굵기의 1.18 배보다 튀지 않게)
const MINIMUM_OUTLINE_MITER_COSINE: f64 = 0.85;
/// 감기를 맞출 때 넓이가 이보다 작은 삼각형은 그대로 둔다. (구의 극처럼 겹친 점)
const DEGENERATE_AREA: f64 = 1e-12;

//==============================================================================
/// 기본 도형. (가운데가 원점인 자리, 노멀, 꼭짓점 번호)
/// - uvs 는 점마다 텍스처 좌표 둘이다. (create_*_geometry 가 모두 짓는다, 직접 지은 도형은 비어도 되고 비면 없음)
///   v 는 위가 0 이다. (그림의 첫 줄이 v 0, GLB 의 TEXCOORD_0 과 같은 방향, 엔진은 그림을 뒤집지 않고 올린다)
///   정석: 업계 기본 도형(three.js 의 원기둥, 돌려 깎기, 캡슐, 고리, 다면체)의 펼침 자리를 따르고 v 만 1 - v 로 뒤집었다. (같은 그림이 같은 쪽으로 붙는다)
///   Y 축을 도는 도형(원기둥, 구, 돌려 깎기, 캡슐)의 u 는 +Z 에서 0 이고 +X 쪽으로 늘어 한 바퀴에 1 이다. 이음매(u 0 과 1)에는 원래부터 점이 겹쳐 있다.
///   다면체(팔면체, 각진 돌덩이)는 면마다 점이 따로라 구와 같은 경도와 위도로 펼친다. 도형마다의 약속은 각 함수 설명에 있다.
///
/// # 예제
/// 상자 도형의 점, 삼각형, 텍스처 좌표 수 보기
/// ```rust
/// use vanilla::{create_box_geometry, create_cylinder_geometry};
///
/// let geometry = create_box_geometry(1.0, 2.0, 3.0);
/// assert_eq!(geometry.positions.len(), 24 * 3);
/// assert_eq!(geometry.normals.len(), geometry.positions.len());
/// assert_eq!(geometry.indices.len(), 36);
/// assert_eq!(geometry.uvs.len(), 24 * 2);
/// assert!(geometry.uvs1.is_empty());
/// let cylinder = create_cylinder_geometry(0.5, 0.5, 1.0, 16);
/// assert_eq!(cylinder.uvs.len(), cylinder.positions.len() / 3 * 2);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ToonGeometry {
	/// 점마다 자리 셋.
	pub positions: Vec<f64>,
	/// 점마다 단위 노멀 셋.
	pub normals: Vec<f64>,
	/// 삼각형마다 점 번호 셋.
	pub indices: Vec<u32>,
	/// 점마다 텍스처 좌표 둘. (기본 도형은 모두 짓는다, 비면 없음)
	pub uvs: Vec<f64>,
	/// 점마다 2 번 텍스처 좌표 둘. (비면 없음)
	pub uvs1: Vec<f64>,
}

impl ToonGeometry {
	//==============================================================================
	/// 점 하나 담기. (자리와 노멀)
	//==============================================================================
	fn push_point(&mut self, position: [f64; 3], normal: [f64; 3]) {
		self.positions.extend_from_slice(&position);
		self.normals.extend_from_slice(&normal);
	}

	//==============================================================================
	/// 점 하나의 텍스처 좌표 담기.
	//==============================================================================
	fn push_uv(&mut self, u: f64, v: f64) {
		self.uvs.push(u);
		self.uvs.push(v);
	}

	//==============================================================================
	/// 지금까지 담은 점 수. (다음에 담을 점의 번호)
	//==============================================================================
	fn get_point_count(&self) -> u32 {
		(self.positions.len() / 3) as u32
	}
}

//==============================================================================
/// 부품을 더할 때의 꼴. (빛남, 빛을 받지 않음, 바깥선 여부와 굵기)
///
/// # 예제
/// 빛나는 눈과 바깥선 없는 그림자 판
/// ```rust
/// use std::f64::consts::PI;
/// use vanilla::{create_cylinder_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_sphere_geometry(0.5, 24, 16, PI), &Matrix4::create_translation(0.0, 0.5, 0.0), "#f0e0d0", ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
/// builder.add_part(&create_sphere_geometry(0.06, 10, 8, PI), &Matrix4::create_translation(0.15, 0.6, 0.45), "#40ffff", ToonPartOptions { glow: 2.0, is_unlit: true, has_outline: false, ..ToonPartOptions::default() });
/// let outline_index_count = builder.get_outline_index_count();
/// builder.add_part(&create_cylinder_geometry(0.5, 0.5, 0.01, 24), &Matrix4::create_translation(0.0, 0.005, 0.0), "#202020", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// assert_eq!(builder.get_outline_index_count(), outline_index_count);
/// ```
///
/// 각진 머리 덩어리의 그늘을 구면 노멀로 매끈하게
/// ```rust,no_run
/// use vanilla::{create_faceted_chunk_geometry, create_part_matrix, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_smooth_head(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	let head_matrix = create_part_matrix(None, [0.0, 1.2, 0.0], None, Some([1.0, 1.1, 1.0]));
/// 	builder.add_part(&create_faceted_chunk_geometry(0.4, &[1.0, 0.92, 1.08, 0.96], [1.0, 1.0, 1.0]), &head_matrix, "#f8e0c8", ToonPartOptions { sphere_normal_center: [0.0, 0.0, -0.05], sphere_normal_blend: 0.85, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.4, 2.5), Vector3::create(0.0, 1.2, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	renderer.delete_mesh(gl, mesh);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonPartOptions {
	/// 빛남의 세기. (꼭짓점의 재질 첫 칸, 0 이면 빛나지 않음)
	pub glow: f64,
	/// 빛을 받지 않음. (꼭짓점의 재질 둘째 칸, 그늘 없이 제 색)
	pub is_unlit: bool,
	/// 바깥선 껍데기를 담을지.
	pub has_outline: bool,
	/// 바깥선 굵기. (기본 DEFAULT_OUTLINE_WIDTH)
	pub outline_width: f64,
	/// 구면 노멀 중심 [x, y, z]. (도형 좌표, 행렬을 곱하기 전, 도형은 가운데가 원점이라 기본 [0, 0, 0] 이 부위의 가운데, 짓는 때 행렬로 옮긴다)
	pub sphere_normal_center: [f64; 3],
	/// 구면 노멀 몫. (0 ~ 1, 기본 0, 0 보다 크면 그 부위의 꼭짓점 노멀만 구 노멀 쪽으로 섞는다, blend_sphere_normals)
	pub sphere_normal_blend: f64,
	/// 무늬 칸. ([x, y, z, w], 기본 [0, 0, 0, 0], 부위의 모든 꼭짓점 무늬 칸(vertexDetail) 값, 원본 addPart 의 detail)
	/// - 툰 렌더러의 vertex_shade_offset_channel, vertex_diffuse_channel 이 읽는 채널이다. 꼭짓점마다 다른 값은 MeshBuilder::write_vertex_details 로 쓴다.
	pub detail: [f64; 4],
}

impl Default for ToonPartOptions {
	//==============================================================================
	/// 기본 꼴. (빛남 0, 빛을 받음, 바깥선 기본 굵기, 구면 노멀 없음, 무늬 칸 0)
	//==============================================================================
	fn default() -> ToonPartOptions {
		ToonPartOptions { glow: 0.0, is_unlit: false, has_outline: true, outline_width: DEFAULT_OUTLINE_WIDTH, sphere_normal_center: [0.0; 3], sphere_normal_blend: 0.0, detail: [0.0; 4] }
	}
}

//==============================================================================
/// 네모 면 하나. (네 점은 둘레 차례, 면의 바깥쪽 노멀)
///
/// # 예제
/// 블록 하나의 윗면과 옆면에 바깥선 껍데기
/// ```rust
/// use vanilla::{MeshBuilder, ToonQuad};
///
/// let mut builder = MeshBuilder::new();
/// let quads = [
/// 	ToonQuad { corners: [[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]], normal: [0.0, 1.0, 0.0] },
/// 	ToonQuad { corners: [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]], normal: [0.0, 0.0, 1.0] },
/// ];
/// for quad in quads.iter() {
/// 	builder.add_quad(quad.corners, quad.normal, [0.5, 0.4, 0.3], 0.0, None, false);
/// }
/// builder.add_quad_shell(&quads, 0.02);
/// assert_eq!(builder.get_index_count(), 12);
/// assert_eq!(builder.get_outline_index_count(), 12);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonQuad {
	/// 네 점. ([x, y, z], 둘레 차례)
	pub corners: [[f64; 3]; 4],
	/// 면의 바깥쪽 노멀. ([x, y, z])
	pub normal: [f64; 3],
}

//==============================================================================
/// 다 지은 배열. (몸, 바깥선 껍데기, 뼈대 번호와 무게, 뼈대)
///
/// # 예제
/// 지은 배열의 몸과 바깥선 껍데기 크기 보기
/// ```rust
/// use vanilla::{create_box_geometry, Matrix4, MeshBuilder, ToonPartOptions, VERTEX_FLOAT_COUNT};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#ff8844", ToonPartOptions::default());
/// let arrays = builder.read_arrays();
/// assert_eq!(arrays.vertex_data.len() / VERTEX_FLOAT_COUNT, 24);
/// assert_eq!(arrays.index_data.len(), 36);
/// assert_eq!(arrays.outline_vertex_data.len(), arrays.outline_base_data.len());
/// assert_eq!(arrays.uv_data.len(), 24 * 2);
/// assert!(arrays.skeleton.is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ToonMeshArrays {
	/// 몸의 꼭짓점. (VERTEX_FLOAT_COUNT 씩)
	pub vertex_data: Vec<f32>,
	/// 몸의 삼각형마다 꼭짓점 번호 셋.
	pub index_data: Vec<u32>,
	/// 바깥선 껍데기의 자리. (3 씩)
	pub outline_vertex_data: Vec<f32>,
	/// 바깥선 껍데기의 삼각형마다 점 번호 셋.
	pub outline_index_data: Vec<u32>,
	/// 바깥선 껍데기의 점마다 밀기 전 몸의 자리. (3 씩, 받은 껍데기는 그 자리 그대로)
	pub outline_base_data: Vec<f32>,
	/// 꼭짓점마다 뼈대 번호 넷과 무게 넷. (뼈대가 있는 모형만, SKIN_FLOAT_COUNT 씩)
	pub skin_data: Vec<f32>,
	/// 바깥선 껍데기의 점마다 뼈대 번호 넷과 무게 넷.
	pub outline_skin_data: Vec<f32>,
	/// 바깥선 껍데기의 점마다 꼭짓점 색. (sRGB 3 씩, MeshBuilder 는 모든 껍데기 점에 담는다, 부품 색을 베끼고 색이 없는 껍데기는 흰색, 비면 렌더러가 흰색으로 읽는다, 툰 렌더러의 outline_base_color_blend 가 읽는다)
	pub outline_color_data: Vec<f32>,
	/// 바깥선 껍데기의 점마다 깊이 밀기. (카메라에서 먼 쪽으로 밀 월드 길이 1 씩, 준 껍데기가 없으면 빈 것, 툰 렌더러의 outline_vertex_depth_scale 이 곱해 outline_offset_z 에 더한다)
	pub outline_depth_data: Vec<f32>,
	/// 바깥선 껍데기의 점마다 텍스처 좌표 둘. (UV 가 있는 껍데기가 없으면 빈 것, 툰 렌더러의 outline_width_texture, outline_color_texture, outline_base_color_blend 가 읽는다)
	pub outline_uv_data: Vec<f32>,
	/// 뼈대. (read_glb_arrays 가 채운다, MeshBuilder 는 None)
	pub skeleton: Option<ToonSkeleton>,
	/// GLB 의 안쪽 껍데기와 안쪽 몸이 든 자리. ((시작, 개수) 들, read_glb_arrays 가 채운다)
	pub inner_outline_ranges: Vec<(usize, usize)>,
	/// 안쪽 몸이 든 자리. ((시작, 개수) 들, 몸의 꼭짓점 번호, read_glb_arrays 가 채운다)
	pub inner_body_ranges: Vec<(usize, usize)>,
	/// 꼭짓점마다 텍스처 좌표 둘. (UV 를 준 꼭짓점이 없으면 빈 것)
	pub uv_data: Vec<f32>,
	/// 꼭짓점마다 2 번 텍스처 좌표 둘. (2 번 UV 를 준 꼭짓점이 없으면 빈 것)
	pub uv1_data: Vec<f32>,
	/// 재질 범위. (GLB 프리미티브마다)
	pub material_ranges: Vec<ToonMaterialRange>,
	/// 모프 타깃. (타깃마다 이름과 위치, 노멀 델타, 델타는 morph_vertex_range 의 꼭짓점마다 x, y, z 이고 32 비트 실수로 반올림한 값, 노멀 델타가 없으면 None, 모프 타깃을 담지 않았으면 빈 것)
	pub morph_targets: Vec<MorphTarget>,
	/// 타깃마다의 기본 가중치. (morph_targets 와 같은 차례, GLB 의 mesh.weights)
	pub morph_weights: Vec<f32>,
	/// 몸의 모프 델타가 든 꼭짓점 범위. ((첫 꼭짓점, 꼭짓점 수), 모프 타깃이 없으면 (0, 0), 범위 밖 꼭짓점은 모프가 없다)
	pub morph_vertex_range: (usize, usize),
	/// 바깥선 껍데기의 모프 타깃. (morph_targets 와 같은 차례, 위치 델타만, 껍데기 델타가 없는 타깃은 0, 껍데기 델타를 하나도 담지 않았으면 빈 것)
	pub outline_morph_targets: Vec<MorphTarget>,
	/// 껍데기의 모프 델타가 든 꼭짓점 범위. ((첫 꼭짓점, 꼭짓점 수), 없으면 (0, 0))
	pub outline_morph_vertex_range: (usize, usize),
}

//==============================================================================
/// 바깥선 껍데기 점마다 담을 값. (원본 addTriangleShell 의 vertexData { colors, uvs, depthOffsets }, MeshBuilder::add_triangle_shell_with_vertex_data 가 읽는다)
/// - colors 는 꼭짓점마다 sRGB [r, g, b] 를 잇댄 것이나 모든 점에 같은 [r, g, b] 하나, uvs 는 꼭짓점마다 둘, depth_offsets 는 꼭짓점마다 카메라에서 먼 쪽으로 밀 월드 길이 하나다. (모자라면 그 칸을 담지 않는다)
/// - 툰 렌더러의 outline_base_color_blend 가 색을, outline_width_texture 와 outline_color_texture 가 UV 를, outline_vertex_depth_scale 이 깊이 밀기를 읽는다.
///
/// # 예제
/// 모든 점에 같은 색을 담은 껍데기
/// ```rust
/// use vanilla::{create_faceted_chunk_geometry, Matrix4, MeshBuilder, ToonOutlineVertexData};
///
/// let body = create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1], [1.0, 0.8, 1.0]);
/// let mut builder = MeshBuilder::new();
/// builder.add_triangle_shell_with_vertex_data(&body.positions, &body.normals, &body.indices, &Matrix4::create_identity(), 0.03, None, None, None, Some(&ToonOutlineVertexData { colors: Some(&[0.8, 0.4, 0.2]), ..ToonOutlineVertexData::default() }));
/// let arrays = builder.read_arrays();
/// assert_eq!(&arrays.outline_color_data[..3], &[0.8, 0.4, 0.2]);
/// assert!(arrays.outline_depth_data.is_empty());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub struct ToonOutlineVertexData<'a> {
	/// sRGB 색. (꼭짓점마다 셋을 잇댄 것이나 모든 점에 같은 셋 하나, 없으면 흰색)
	pub colors: Option<&'a [f64]>,
	/// 꼭짓점마다 텍스처 좌표 둘. (없으면 0)
	pub uvs: Option<&'a [f64]>,
	/// 꼭짓점마다 깊이 밀기 하나. (월드 길이, 없으면 담지 않는다)
	pub depth_offsets: Option<&'a [f64]>,
}

//==============================================================================
/// 재질 범위. (몸의 꼭짓점 번호 가운데 한 재질이 든 자리, GLB 읽기가 프리미티브마다 담는다)
/// - name 재질 이름, material_index 재질 차례(없으면 None), node_name 노드 이름, extras 재질 extras, alpha_mode "OPAQUE" | "MASK" | "BLEND", alpha_cutoff (MASK 의 문턱)
/// - base_color_factor, emissive_factor 는 선형 색이다. base_color_image, emissive_image 는 read_glb_images 의 차례다. (없으면 None)
/// - 부품 안에서 칸을 갈라 칠할 때(강조색 칸, 표시판) 재질 이름이나 extras 로 고르고 ToonDrawOptions 의 index_start, index_count 로 그 칸만 그린다.
///
/// # 예제
/// 부위 하나를 이름 붙인 재질 범위로 담기
/// ```rust
/// use vanilla::{create_box_geometry, Matrix4, MeshBuilder, ToonMaterialRange, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#909090", ToonPartOptions::default());
/// let screen_start = builder.get_index_count();
/// builder.add_part(&create_box_geometry(0.6, 0.4, 0.02), &Matrix4::create_translation(0.0, 0.1, 0.51), "#102030", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// let screen_count = builder.get_index_count() - screen_start;
/// builder.add_material_range(ToonMaterialRange { name: String::from("screen"), index_start: screen_start, index_count: screen_count, ..ToonMaterialRange::default() });
/// let arrays = builder.read_arrays();
/// let screen_range = arrays.material_ranges.iter().find(|material_range| material_range.name == "screen").unwrap();
/// assert_eq!((screen_range.index_start, screen_range.index_count), (36, 36));
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ToonMaterialRange {
	/// 재질 이름. (없으면 빈 글자)
	pub name: String,
	/// 재질 차례. (프리미티브에 재질이 없으면 None)
	pub material_index: Option<usize>,
	/// 프리미티브가 든 노드 이름. (없으면 빈 글자)
	pub node_name: String,
	/// 몸의 꼭짓점 번호 가운데 이 재질이 시작하는 자리. (ToonDrawOptions 의 index_start)
	pub index_start: usize,
	/// 이 재질이 든 꼭짓점 번호 수. (ToonDrawOptions 의 index_count)
	pub index_count: usize,
	/// 재질 extras. (없으면 빈 객체)
	pub extras: Value,
	/// glTF 의 alphaMode. ("OPAQUE", "MASK", "BLEND", GLB 에 없으면 "OPAQUE")
	pub alpha_mode: String,
	/// MASK 의 문턱. (GLB 에 없으면 0.5)
	pub alpha_cutoff: f64,
	/// 바탕색 배. (선형 [r, g, b, a], GLB 에 없으면 1)
	pub base_color_factor: [f64; 4],
	/// 빛남 색. (선형 [r, g, b], GLB 에 없으면 0)
	pub emissive_factor: [f64; 3],
	/// 바탕색 텍스처의 그림 차례. (read_glb_images 의 차례, 없으면 None)
	pub base_color_image: Option<usize>,
	/// 빛남 텍스처의 그림 차례. (read_glb_images 의 차례, 없으면 None)
	pub emissive_image: Option<usize>,
	/// 이 프리미티브에 텍스처 좌표가 있는지.
	pub has_uv: bool,
	/// 이 범위를 그대로 그릴 꼴. (ToonGlbReadOptions 의 is_material_followed 를 켜고 읽은 GLB 만 Some, glTF 재질의 면과 알파를 푼 것, 원본 drawOptions)
	pub draw_options: Option<ToonRangeDrawOptions>,
}

//==============================================================================
/// 재질 범위 하나를 glTF 재질의 면과 알파대로 그릴 꼴. (원본 재질 범위의 drawOptions, 공통 길로 그린 스킨 모형의 재질과 같은 뜻)
/// - read_draw_options 로 ToonDrawOptions 를 지어 ToonRenderer::draw_mesh 나 DrawQueue3D::add_mesh 에 넘긴다. 바탕 텍스처는 따로 올려 base_color_texture 로 더한다. (재질 범위의 base_color_image 가 가리키는 그림)
/// - 바깥선 껍데기는 재질마다 나뉘지 않아 꺼 둔다. draw_mesh_outline 이나 is_body_drawn: false, casts_shadow: false 로 한 번 따로 그린다.
/// - 재질 범위의 배열은 스레드를 넘길 수 있어야 해서, 참조를 담는 ToonDrawOptions 대신 이 값을 담는다.
///
/// # 예제
/// ```rust
/// use vanilla::{CullMode, ToonBlendMode, ToonRangeDrawOptions};
///
/// let range_options = ToonRangeDrawOptions { index_start: 6, index_count: 12, cull_mode: CullMode::Off, alpha: 0.5, blend_mode: ToonBlendMode::Premultiplied, ..ToonRangeDrawOptions::default() };
/// let draw_options = range_options.read_draw_options();
/// assert_eq!((draw_options.index_start, draw_options.index_count, draw_options.cull_mode), (6, 12, Some(CullMode::Off)));
/// assert!(!draw_options.has_outline);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonRangeDrawOptions {
	/// 몸의 꼭짓점 번호 가운데 그릴 첫 자리. (재질 범위의 index_start)
	pub index_start: usize,
	/// 몸의 꼭짓점 번호 가운데 그릴 수. (재질 범위의 index_count, 0 이면 끝까지)
	pub index_count: usize,
	/// 바깥선 껍데기를 그릴지. (늘 false 로 담는다, 범위마다 껍데기 전체를 겹쳐 그리지 않게)
	pub has_outline: bool,
	/// 면 버리기. (doubleSided 면 Off, 아니면 Back)
	pub cull_mode: CullMode,
	/// 바탕 텍스처의 알파를 읽지 않을지. (OPAQUE, 문턱이 0 인 MASK)
	pub is_alpha_ignored: bool,
	/// 알파 시험 문턱. (MASK 의 alphaCutoff 를 바탕색의 알파로 나눈 값, 1 을 넘으면 모두 버린다, 0 이면 끔)
	pub alpha_cutoff: f64,
	/// 불투명도. (BLEND 의 바탕색 알파, 아니면 1)
	pub alpha: f64,
	/// 섞는 방식. (BLEND 면 Premultiplied, 곧은 알파와 같은 색이고 불투명도가 1 이어도 비치는 것으로 그린다, 아니면 Alpha)
	pub blend_mode: ToonBlendMode,
}

impl Default for ToonRangeDrawOptions {
	//==============================================================================
	/// 기본값. (몸 전체, 바깥선 끔, 앞면만, 불투명)
	//==============================================================================
	fn default() -> Self {
		ToonRangeDrawOptions { index_start: 0, index_count: 0, has_outline: false, cull_mode: CullMode::Back, is_alpha_ignored: false, alpha_cutoff: 0.0, alpha: 1.0, blend_mode: ToonBlendMode::Alpha }
	}
}

impl ToonRangeDrawOptions {
	//==============================================================================
	/// 그리기 꼴로 짓기. (나머지 칸은 ToonDrawOptions 의 기본값)
	///
	/// # 돌려줌
	/// ToonRenderer::draw_mesh 나 DrawQueue3D::add_mesh 에 그대로 넘길 꼴. (더할 칸은 ToonDrawOptions { base_color_texture, ..range_options.read_draw_options() })
	///
	/// # 예제
	/// 파일의 양면, 알파 문턱, 비침을 따라 ToonRenderer 로 바로 그리기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{decode_glb_image, read_glb_arrays_with_options, read_glb_images, Camera3D, Matrix4, ToonBlendMode, ToonDrawOptions, ToonGlbReadOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_model(gl: &vanilla::GlContext, bytes: &[u8]) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let arrays = read_glb_arrays_with_options(bytes, None, Some(renderer.get_color_space()), Some(&ToonGlbReadOptions { is_material_followed: true, ..ToonGlbReadOptions::default() }))?;
	/// 	let mesh = renderer.create_mesh(gl, &arrays).ok_or("mesh failed")?;
	/// 	let mut textures: Vec<Option<GlTexture>> = Vec::new();
	/// 	for image in read_glb_images(bytes)?.iter() {
	/// 		let (width, height, pixels) = decode_glb_image(image)?;
	/// 		textures.push(renderer.create_texture(gl, width, height, &pixels, ToonTextureOptions::default()).ok());
	/// 	}
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.look_at(Vector3::create(0.0, 1.5, 4.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_camera(gl, &camera);
	/// 	// Opaque ranges first, blended ranges last.
	/// 	for is_blended_pass in [false, true] {
	/// 		for material_range in arrays.material_ranges.iter() {
	/// 			let range_options = material_range.draw_options.unwrap_or_default();
	/// 			if (range_options.blend_mode != ToonBlendMode::Alpha) == is_blended_pass {
	/// 				let base_color_texture = material_range.base_color_image.and_then(|image_index| textures[image_index]);
	/// 				renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { base_color_texture, ..range_options.read_draw_options() });
	/// 			}
	/// 		}
	/// 	}
	/// 	renderer.end_frame(gl);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 같은 꼴을 DrawQueue3D 에 담아 그림자와 바깥선까지 그리기
	/// ```rust,no_run
	/// use vanilla::{read_glb_arrays_with_options, Camera3D, DrawQueue3D, Matrix4, ShadowMap, ToonDrawOptions, ToonGlbReadOptions, ToonOutlineOptions, ToonRenderer, Vector3};
	///
	/// fn draw_model(gl: &vanilla::GlContext, bytes: &[u8]) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let outline_options = ToonOutlineOptions { width: 0.02, added_parts: vec![String::from("Mannequin_F")], ..ToonOutlineOptions::default() };
	/// 	let arrays = read_glb_arrays_with_options(bytes, Some(&outline_options), Some(renderer.get_color_space()), Some(&ToonGlbReadOptions { is_material_followed: true, ..ToonGlbReadOptions::default() }))?;
	/// 	let mesh = renderer.create_mesh(gl, &arrays).ok_or("mesh failed")?;
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024)?;
	/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 1.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 3.0, 0.5, 20.0);
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.look_at(Vector3::create(0.0, 1.5, 4.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	let mut queue = DrawQueue3D::new();
	/// 	for material_range in arrays.material_ranges.iter() {
	/// 		queue.add_mesh(&mesh, &model_matrix, material_range.draw_options.unwrap_or_default().read_draw_options());
	/// 	}
	/// 	queue.add_mesh(&mesh, &model_matrix, ToonDrawOptions { is_body_drawn: false, casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	queue.draw_shadows(gl, &mut renderer, &shadow_map);
	/// 	renderer.set_shadow(Some(&shadow_map), 0.6);
	/// 	queue.draw(gl, &mut renderer, &camera);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn read_draw_options(&self) -> ToonDrawOptions<'static> {
		ToonDrawOptions {
			index_start: self.index_start,
			index_count: self.index_count,
			has_outline: self.has_outline,
			cull_mode: Some(self.cull_mode),
			is_alpha_ignored: self.is_alpha_ignored,
			alpha_cutoff: self.alpha_cutoff,
			alpha: self.alpha,
			blend_mode: self.blend_mode,
			..ToonDrawOptions::default()
		}
	}
}

//==============================================================================
/// 잇는 조각 하나. (MeshBuilder::combine 에 넘기는 배열과 옮김, 원본 { arrays, offset })
///
/// # 예제
/// 바위 조각 셋을 옮겨 한 배열로 잇기
/// ```rust
/// use vanilla::{create_faceted_chunk_geometry, Matrix4, MeshBuilder, ToonMeshPiece, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_faceted_chunk_geometry(0.4, &[1.0, 0.8, 1.1, 0.9], [1.0, 0.7, 1.0]), &Matrix4::create_identity(), "#8a8070", ToonPartOptions::default());
/// let rock_arrays = builder.read_arrays();
/// let pieces = [
/// 	ToonMeshPiece { arrays: &rock_arrays, offset: [0.0, 0.0, 0.0] },
/// 	ToonMeshPiece { arrays: &rock_arrays, offset: [1.2, 0.0, 0.3] },
/// 	ToonMeshPiece { arrays: &rock_arrays, offset: [-0.8, 0.0, 1.0] },
/// ];
/// let combined_arrays = MeshBuilder::combine(&pieces);
/// assert_eq!(combined_arrays.index_data.len(), rock_arrays.index_data.len() * 3);
/// assert_eq!(combined_arrays.outline_index_data.len(), rock_arrays.outline_index_data.len() * 3);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonMeshPiece<'a> {
	/// 이을 배열. (read_arrays 나 read_glb_arrays 의 결과)
	pub arrays: &'a ToonMeshArrays,
	/// 자리에 더할 옮김. ([x, y, z])
	pub offset: [f64; 3],
}

//==============================================================================
/// 색 글자를 sRGB 세 수로. ("#rrggbb" → [r, g, b], 0 ~ 1)
///
/// # 인자
/// - `color_text`: "#rrggbb" 색 글자.
///
/// # 돌려줌
/// [r, g, b] sRGB. (0 ~ 1, 읽지 못하면 흰색)
//==============================================================================
pub fn read_color_values(color_text: &str) -> [f64; 3] {
	let hex_text = color_text.trim_start_matches('#');
	let value = u32::from_str_radix(hex_text, 16).unwrap_or(0xffffff);
	[((value >> 16) & 255) as f64 / 255.0, ((value >> 8) & 255) as f64 / 255.0, (value & 255) as f64 / 255.0]
}

//==============================================================================
/// 자리, 돌림, 크기로 변환 행렬 짓기. (부모 행렬 뒤에 곱함, 돌림은 three.js 의 기본 차례 XYZ)
///
/// # 인자
/// - `parent_matrix`: 부모 행렬. (None 이면 단위 행렬)
/// - `position`: [x, y, z]
/// - `rotation`: [x, y, z] 라디안. (None 이면 돌리지 않음)
/// - `scale`: [x, y, z] (None 이면 키우지 않음)
///
/// # 돌려줌
/// 부모 x 자리 x 돌림 x 크기 행렬. (새 행렬)
//==============================================================================
pub fn create_part_matrix(parent_matrix: Option<&Matrix4>, position: [f64; 3], rotation: Option<[f64; 3]>, scale: Option<[f64; 3]>) -> Matrix4 {
	let mut matrix = match parent_matrix {
		Some(parent_matrix) => {
			*parent_matrix
		}
		None => {
			Matrix4::default()
		}
	};
	matrix.translate(position[0], position[1], position[2]);
	if let Some(rotation) = rotation {
		matrix.rotate_x(rotation[0]);
		matrix.rotate_y(rotation[1]);
		matrix.rotate_z(rotation[2]);
	}
	if let Some(scale) = scale {
		matrix.scale(scale[0], scale[1], scale[2]);
	}
	matrix
}

//==============================================================================
/// 네모 상자. (면마다 꼭짓점을 따로 두어 모서리가 날카롭다)
///
/// # 인자
/// - `width`: X 축 길이.
/// - `height`: Y 축 길이.
/// - `depth`: Z 축 길이.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (면마다 UV 0 ~ 1)
//==============================================================================
pub fn create_box_geometry(width: f64, height: f64, depth: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let half_sizes = [width * 0.5, height * 0.5, depth * 0.5];
	for axis_index in 0..3 {
		for sign in [-1.0f64, 1.0] {
			let first_axis = (axis_index + 1) % 3;
			let second_axis = (axis_index + 2) % 3;
			let start_index = geometry.get_point_count();
			for (first_sign, second_sign) in [(-1.0f64, -1.0f64), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
				let mut point = [0.0; 3];
				point[axis_index] = half_sizes[axis_index] * sign;
				point[first_axis] = half_sizes[first_axis] * first_sign;
				point[second_axis] = half_sizes[second_axis] * second_sign;
				let mut normal = [0.0; 3];
				normal[axis_index] = sign;
				geometry.push_point(point, normal);
				geometry.push_uv((first_sign + 1.0) * 0.5, (1.0 - second_sign) * 0.5);
			}
			// 감는 방향은 노멀 쪽이다. (- 쪽 면은 거꾸로 돈다)
			if sign > 0.0 {
				geometry.indices.extend_from_slice(&[start_index, start_index + 1, start_index + 2, start_index, start_index + 2, start_index + 3]);
			}
			else {
				geometry.indices.extend_from_slice(&[start_index, start_index + 2, start_index + 1, start_index, start_index + 3, start_index + 2]);
			}
		}
	}
	geometry
}

//==============================================================================
/// 모서리가 둥근 상자. (면마다 격자를 깔고 안쪽 상자에서 반지름만큼 밀어낸다)
///
/// # 인자
/// - `width`: X 축 길이.
/// - `height`: Y 축 길이.
/// - `depth`: Z 축 길이.
/// - `segments`: 둥근 곳의 마디 수. (1 보다 작으면 1)
/// - `radius`: 모서리 반지름. (반 길이보다 크면 그 축은 다 둥글다)
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (면마다 UV 0 ~ 1, create_box_geometry 와 같은 펼침)
/// - 면이 보는 축 다음 축(X 면은 Y, Y 면은 Z, Z 면은 X)이 u 로 - 쪽이 0, 그다음 축(X 면은 Z, Y 면은 X, Z 면은 Y)이 v 로 + 쪽이 0 이다.
/// - 둥근 곳은 둥글리기 전 격자의 자리로 잰다. (반지름이 0 이면 상자와 같은 값, 반 길이가 0 인 축은 0.5)
//==============================================================================
pub fn create_rounded_box_geometry(width: f64, height: f64, depth: f64, segments: u32, radius: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let half_sizes = [width * 0.5, height * 0.5, depth * 0.5];
	let inner_sizes = half_sizes.map(|half_size| (half_size - radius).max(0.0));
	let segments = segments.max(1);
	// 축마다 격자의 자리. (둥근 곳은 마디 수만큼, 가운데 평평한 곳은 한 칸)
	let axis_samples: Vec<Vec<f64>> = (0..3).map(|axis_index| {
		let half_size = half_sizes[axis_index];
		let inner_size = inner_sizes[axis_index];
		let mut samples = Vec::new();
		for segment_index in 0..=segments {
			samples.push(-half_size + (half_size - inner_size) * segment_index as f64 / segments as f64);
		}
		for segment_index in 0..=segments {
			samples.push(inner_size + (half_size - inner_size) * segment_index as f64 / segments as f64);
		}
		samples
	}).collect();
	for axis_index in 0..3 {
		for sign in [-1.0f64, 1.0] {
			let first_axis = (axis_index + 1) % 3;
			let second_axis = (axis_index + 2) % 3;
			let first_samples = &axis_samples[first_axis];
			let second_samples = &axis_samples[second_axis];
			let start_index = geometry.get_point_count();
			for second_value in second_samples {
				for first_value in first_samples {
					let mut point = [0.0; 3];
					point[axis_index] = half_sizes[axis_index] * sign;
					point[first_axis] = *first_value;
					point[second_axis] = *second_value;
					let inner = [point[0].clamp(-inner_sizes[0], inner_sizes[0]), point[1].clamp(-inner_sizes[1], inner_sizes[1]), point[2].clamp(-inner_sizes[2], inner_sizes[2])];
					let direction = [point[0] - inner[0], point[1] - inner[1], point[2] - inner[2]];
					let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
					let mut normal = if length > 0.0 { [direction[0] / length, direction[1] / length, direction[2] / length] } else { [0.0; 3] };
					if length <= 0.0 {
						normal[axis_index] = sign;
					}
					geometry.push_point([inner[0] + normal[0] * radius, inner[1] + normal[1] * radius, inner[2] + normal[2] * radius], normal);
					geometry.push_uv(read_box_face_coordinate(*first_value, half_sizes[first_axis]), 1.0 - read_box_face_coordinate(*second_value, half_sizes[second_axis]));
				}
			}
			let row_length = first_samples.len() as u32;
			for second_index in 0..(second_samples.len() as u32 - 1) {
				for first_index in 0..(row_length - 1) {
					let corner = start_index + second_index * row_length + first_index;
					if sign > 0.0 {
						geometry.indices.extend_from_slice(&[corner, corner + 1, corner + row_length + 1, corner, corner + row_length + 1, corner + row_length]);
					}
					else {
						geometry.indices.extend_from_slice(&[corner, corner + row_length + 1, corner + 1, corner, corner + row_length, corner + row_length + 1]);
					}
				}
			}
		}
	}
	geometry
}

//==============================================================================
/// 원기둥. (위와 아래 반지름이 다르면 깔때기, 위가 0 이면 원뿔, 위아래 뚜껑 포함)
///
/// # 인자
/// - `radius_top`: 위 반지름. (0 이면 원뿔)
/// - `radius_bottom`: 아래 반지름.
/// - `height`: 높이. (가운데가 원점)
/// - `radial_segments`: 둘레 마디 수.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
/// - 옆면: u 는 둘레 각(+Z 가 0, +X 쪽으로 늘어 한 바퀴에 1, 이음매에 점이 겹침), v 는 위 테두리가 0, 아래 테두리가 1 이다.
/// - 뚜껑: 원판을 위에서 내려다본 꼴로 펼친다. 가운데가 (0.5, 0.5) 이고 테두리 점은 u = 0.5 + 0.5 cos(각), v = 0.5 - 0.5 sin(각) x 부호(위 1, 아래 -1) 이다.
//==============================================================================
pub fn create_cylinder_geometry(radius_top: f64, radius_bottom: f64, height: f64, radial_segments: u32) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let half_height = height * 0.5;
	let slope = (radius_bottom - radius_top) / height;
	let normal_length = (1.0 + slope * slope).sqrt();
	for segment_index in 0..=radial_segments {
		let angle = segment_index as f64 / radial_segments as f64 * PI * 2.0;
		let (sine, cosine) = angle.sin_cos();
		let normal = [sine / normal_length, slope / normal_length, cosine / normal_length];
		let u = segment_index as f64 / radial_segments as f64;
		geometry.push_point([radius_top * sine, half_height, radius_top * cosine], normal);
		geometry.push_uv(u, 0.0);
		geometry.push_point([radius_bottom * sine, -half_height, radius_bottom * cosine], normal);
		geometry.push_uv(u, 1.0);
	}
	for segment_index in 0..radial_segments {
		let top = segment_index * 2;
		geometry.indices.extend_from_slice(&[top, top + 1, top + 3, top, top + 3, top + 2]);
	}
	for (radius, sign) in [(radius_top, 1.0f64), (radius_bottom, -1.0f64)] {
		if radius <= 0.0 {
			continue;
		}
		let center_index = geometry.get_point_count();
		geometry.push_point([0.0, half_height * sign, 0.0], [0.0, sign, 0.0]);
		geometry.push_uv(0.5, 0.5);
		for segment_index in 0..=radial_segments {
			let angle = segment_index as f64 / radial_segments as f64 * PI * 2.0;
			let sine = angle.sin();
			let cosine = angle.cos();
			geometry.push_point([radius * sine, half_height * sign, radius * cosine], [0.0, sign, 0.0]);
			geometry.push_uv(0.5 + cosine * 0.5, 0.5 - sine * 0.5 * sign);
		}
		for segment_index in 0..radial_segments {
			if sign > 0.0 {
				geometry.indices.extend_from_slice(&[center_index, center_index + 1 + segment_index, center_index + 2 + segment_index]);
			}
			else {
				geometry.indices.extend_from_slice(&[center_index, center_index + 2 + segment_index, center_index + 1 + segment_index]);
			}
		}
	}
	geometry
}

//==============================================================================
/// 구. (위에서부터 theta_length 까지, π/2 면 위쪽 반구)
///
/// # 인자
/// - `radius`: 반지름.
/// - `width_segments`: 경도 마디 수.
/// - `height_segments`: 위도 마디 수.
/// - `theta_length`: 위에서부터 깎을 각. (라디안, π 면 온 구)
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 경도와 위도로 0 ~ 1)
//==============================================================================
pub fn create_sphere_geometry(radius: f64, width_segments: u32, height_segments: u32, theta_length: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	for height_index in 0..=height_segments {
		let theta = height_index as f64 / height_segments as f64 * theta_length;
		for width_index in 0..=width_segments {
			let phi = width_index as f64 / width_segments as f64 * PI * 2.0;
			let normal = [theta.sin() * phi.sin(), theta.cos(), theta.sin() * phi.cos()];
			geometry.push_point([normal[0] * radius, normal[1] * radius, normal[2] * radius], normal);
			geometry.push_uv(width_index as f64 / width_segments as f64, height_index as f64 / height_segments as f64);
		}
	}
	let row_length = width_segments + 1;
	for height_index in 0..height_segments {
		for width_index in 0..width_segments {
			let corner = height_index * row_length + width_index;
			geometry.indices.extend_from_slice(&[corner, corner + row_length, corner + row_length + 1, corner, corner + row_length + 1, corner + 1]);
		}
	}
	geometry
}

//==============================================================================
/// 돌려 깎기. (옆모습의 점 [x, y] 들을 Y 축으로 돌림, 노멀은 옆모습의 기울기로)
///
/// # 인자
/// - `points`: 옆모습의 점 [x, y] 들. (아래에서 위로)
/// - `segments`: 둘레 마디 수.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
/// - u 는 둘레 각(+Z 가 0, +X 쪽으로 늘어 한 바퀴에 1, 이음매에 점이 겹침), v 는 옆모습 점의 차례로 마지막 점(위)이 0, 첫 점(아래)이 1 이다. (점 사이 길이와 상관없이 고르게)
//==============================================================================
pub fn create_lathe_geometry(points: &[[f64; 2]], segments: u32) -> ToonGeometry {
	let last_index = points.len().saturating_sub(1).max(1) as f64;
	let profile_values: Vec<f64> = (0..points.len()).map(|point_index| 1.0 - point_index as f64 / last_index).collect();
	build_lathe_geometry(points, segments, &profile_values)
}

//==============================================================================
/// 돌려 깎기를 옆모습 점마다의 v 와 함께 짓기. (create_lathe_geometry, create_capsule_geometry 가 같이 쓴다)
///
/// # 인자
/// - `points`: 옆모습의 점 [x, y] 들. (아래에서 위로)
/// - `segments`: 둘레 마디 수.
/// - `profile_values`: 옆모습 점마다의 v. (points 와 같은 길이)
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
//==============================================================================
fn build_lathe_geometry(points: &[[f64; 2]], segments: u32, profile_values: &[f64]) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let point_count = points.len();
	let profile_normals: Vec<[f64; 2]> = (0..point_count).map(|point_index| {
		let previous = points[point_index.saturating_sub(1)];
		let next = points[(point_index + 1).min(point_count - 1)];
		let tangent_x = next[0] - previous[0];
		let tangent_y = next[1] - previous[1];
		let length = (tangent_x * tangent_x + tangent_y * tangent_y).sqrt();
		if length <= 0.0 { [1.0, 0.0] } else { [tangent_y / length, -tangent_x / length] }
	}).collect();
	for segment_index in 0..=segments {
		let phi = segment_index as f64 / segments as f64 * PI * 2.0;
		let (sine, cosine) = phi.sin_cos();
		for point_index in 0..point_count {
			let point = points[point_index];
			let profile_normal = profile_normals[point_index];
			geometry.push_point([point[0] * sine, point[1], point[0] * cosine], [profile_normal[0] * sine, profile_normal[1], profile_normal[0] * cosine]);
			geometry.push_uv(segment_index as f64 / segments as f64, profile_values[point_index]);
		}
	}
	let row_length = point_count as u32;
	for segment_index in 0..segments {
		for point_index in 0..(row_length - 1) {
			let corner = segment_index * row_length + point_index;
			geometry.indices.extend_from_slice(&[corner, corner + row_length, corner + row_length + 1, corner, corner + row_length + 1, corner + 1]);
		}
	}
	geometry
}

//==============================================================================
/// 캡슐. (가운데 길이 length 의 원기둥 위아래에 반구, 전체 높이는 length + 반지름 둘)
///
/// # 인자
/// - `radius`: 반지름.
/// - `length`: 가운데 원기둥의 길이. (반구는 빼고)
/// - `cap_segments`: 반구 하나의 위도 마디 수.
/// - `radial_segments`: 둘레 마디 수.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
/// - u 는 둘레 각(+Z 가 0, +X 쪽으로 늘어 한 바퀴에 1, 이음매에 점이 겹침), v 는 옆모습을 따라 잰 길이의 몫으로 위 끝이 0, 아래 끝이 1 이다.
///   (반구와 가운데 원기둥의 텍스처 밀도가 같다, 길이가 모두 0 이면 v 0)
//==============================================================================
pub fn create_capsule_geometry(radius: f64, length: f64, cap_segments: u32, radial_segments: u32) -> ToonGeometry {
	let mut points = Vec::new();
	let half_length = length * 0.5;
	for segment_index in 0..=cap_segments {
		let angle = -PI * 0.5 + segment_index as f64 / cap_segments as f64 * PI * 0.5;
		points.push([angle.cos() * radius, -half_length + angle.sin() * radius]);
	}
	for segment_index in 0..=cap_segments {
		let angle = segment_index as f64 / cap_segments as f64 * PI * 0.5;
		points.push([angle.cos() * radius, half_length + angle.sin() * radius]);
	}
	// 옆모습을 따라 잰 길이. (아래 끝에서부터)
	let mut profile_lengths = vec![0.0f64; points.len()];
	for point_index in 1..points.len() {
		let delta_x = points[point_index][0] - points[point_index - 1][0];
		let delta_y = points[point_index][1] - points[point_index - 1][1];
		profile_lengths[point_index] = profile_lengths[point_index - 1] + (delta_x * delta_x + delta_y * delta_y).sqrt();
	}
	let total_length = profile_lengths.last().copied().unwrap_or(0.0);
	let profile_values: Vec<f64> = profile_lengths.iter().map(|profile_length| if total_length > 0.0 { 1.0 - profile_length / total_length } else { 0.0 }).collect();
	build_lathe_geometry(&points, radial_segments, &profile_values)
}

//==============================================================================
/// 고리. (XY 평면에 누운 고리, arc 만큼만)
///
/// # 인자
/// - `radius`: 고리의 반지름.
/// - `tube`: 관의 반지름.
/// - `radial_segments`: 관을 도는 마디.
/// - `tubular_segments`: 고리를 도는 마디.
/// - `arc`: 고리를 도는 각. (라디안, 2π 면 온 고리)
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
/// - u 는 고리를 도는 몫으로 +X 가 0 이고 +Y 쪽으로 늘어 arc 끝에서 1 이다. (arc 가 2π 보다 작아도 0 ~ 1 을 다 쓴다)
/// - v 는 관을 도는 몫으로 관의 바깥 둘레가 1 이고 +Z 쪽으로 돌며 줄어 한 바퀴에 0 이다. 두 이음매 모두 점이 겹쳐 있다.
//==============================================================================
pub fn create_torus_geometry(radius: f64, tube: f64, radial_segments: u32, tubular_segments: u32, arc: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	for radial_index in 0..=radial_segments {
		let tube_angle = radial_index as f64 / radial_segments as f64 * PI * 2.0;
		for tubular_index in 0..=tubular_segments {
			let ring_angle = tubular_index as f64 / tubular_segments as f64 * arc;
			let center_x = radius * ring_angle.cos();
			let center_y = radius * ring_angle.sin();
			let normal = [tube_angle.cos() * ring_angle.cos(), tube_angle.cos() * ring_angle.sin(), tube_angle.sin()];
			geometry.push_point([center_x + normal[0] * tube, center_y + normal[1] * tube, normal[2] * tube], normal);
			geometry.push_uv(tubular_index as f64 / tubular_segments as f64, 1.0 - radial_index as f64 / radial_segments as f64);
		}
	}
	let row_length = tubular_segments + 1;
	for radial_index in 0..radial_segments {
		for tubular_index in 0..tubular_segments {
			let corner = radial_index * row_length + tubular_index;
			geometry.indices.extend_from_slice(&[corner, corner + row_length + 1, corner + row_length, corner, corner + 1, corner + row_length + 1]);
		}
	}
	geometry
}

//==============================================================================
/// 평평한 면 하나 담기. (점은 면마다 따로 두고, UV 는 면 위에서 잰 실제 길이라 1 이 길이 1 이다)
///
/// - 밖에서 바로 선 채 본 꼴로 펼친다. u 는 오른쪽, v 는 아래쪽이고 면을 두르는 네모의 왼쪽 위가 (0, 0) 이다.
///   윗면은 u 가 +X, v 가 +Z 이고 밑면은 u 가 +X, v 가 -Z 다. (씬의 plane 과 같은 쪽)
/// - 세모는 노멀 쪽으로 감고, 넓이가 없는 세모는 뺀다.
///
/// # 인자
/// - `geometry`: 담을 도형.
/// - `corners`: 면의 점 [x, y, z] 들.
/// - `triangles`: 세모마다 점 번호 셋. (감는 방향은 상관없다)
/// - `normal`: 면의 단위 노멀.
//==============================================================================
fn push_flat_face(geometry: &mut ToonGeometry, corners: &[[f64; 3]], triangles: &[u32], normal: [f64; 3]) {
	let horizontal = (normal[0] * normal[0] + normal[2] * normal[2]).sqrt();
	let right = if horizontal > 1e-9 { [normal[2] / horizontal, 0.0, -normal[0] / horizontal] } else { [1.0, 0.0, 0.0] };
	// 아래쪽은 오른쪽과 노멀의 외적이다.
	let down = [right[1] * normal[2] - right[2] * normal[1], right[2] * normal[0] - right[0] * normal[2], right[0] * normal[1] - right[1] * normal[0]];
	let read_length = |corner: &[f64; 3], axis: &[f64; 3]| corner[0] * axis[0] + corner[1] * axis[1] + corner[2] * axis[2];
	let mut left = f64::INFINITY;
	let mut top = f64::INFINITY;
	for corner in corners {
		left = left.min(read_length(corner, &right));
		top = top.min(read_length(corner, &down));
	}
	let start_index = geometry.get_point_count();
	for corner in corners {
		geometry.push_point(*corner, normal);
		geometry.push_uv(read_length(corner, &right) - left, read_length(corner, &down) - top);
	}
	for triangle in triangles.chunks_exact(3) {
		let [first, second, third] = [corners[triangle[0] as usize], corners[triangle[1] as usize], corners[triangle[2] as usize]];
		let edge = [second[0] - first[0], second[1] - first[1], second[2] - first[2]];
		let other = [third[0] - first[0], third[1] - first[1], third[2] - first[2]];
		let facing = (edge[1] * other[2] - edge[2] * other[1]) * normal[0] + (edge[2] * other[0] - edge[0] * other[2]) * normal[1] + (edge[0] * other[1] - edge[1] * other[0]) * normal[2];
		if facing > 0.0 {
			geometry.indices.extend_from_slice(&[start_index + triangle[0], start_index + triangle[1], start_index + triangle[2]]);
		}
		else if facing < 0.0 {
			geometry.indices.extend_from_slice(&[start_index + triangle[0], start_index + triangle[2], start_index + triangle[1]]);
		}
	}
}

/// 네모 면의 세모 둘. (점은 둘레 차례)
const QUAD_TRIANGLES: [u32; 6] = [0, 1, 2, 0, 2, 3];

//==============================================================================
/// 쐐기. (경사로, 앞(+Z)의 바닥에서 뒤(-Z)의 꼭대기로 오른다)
///
/// # 인자
/// - `width`: X 축 길이.
/// - `height`: Y 축 길이.
/// - `depth`: Z 축 길이.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 면마다 왼쪽 위가 0 이고 실제 길이로 는다)
///
/// # 예제
/// ```
/// use vanilla::{create_wedge_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_wedge_geometry(2.0, 1.0, 4.0), &Matrix4::create_translation(0.0, 0.5, 0.0), "#a0a0a0", ToonPartOptions::default());
/// assert_eq!(builder.get_index_count() / 3, 8);
/// ```
//==============================================================================
pub fn create_wedge_geometry(width: f64, height: f64, depth: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let [x, y, z] = [width * 0.5, height * 0.5, depth * 0.5];
	let slope_length = (height * height + depth * depth).sqrt();
	push_flat_face(&mut geometry, &[[-x, y, -z], [-x, -y, z], [x, -y, z], [x, y, -z]], &QUAD_TRIANGLES, [0.0, depth / slope_length, height / slope_length]);
	push_flat_face(&mut geometry, &[[-x, y, -z], [x, y, -z], [x, -y, -z], [-x, -y, -z]], &QUAD_TRIANGLES, [0.0, 0.0, -1.0]);
	push_flat_face(&mut geometry, &[[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
	for sign in [-1.0, 1.0] {
		push_flat_face(&mut geometry, &[[x * sign, y, -z], [x * sign, -y, -z], [x * sign, -y, z]], &[0, 1, 2], [sign, 0.0, 0.0]);
	}
	geometry
}

//==============================================================================
/// 삼각기둥. (박공지붕, 마루가 Z 축을 따라 놓인다)
///
/// # 인자
/// - `width`: X 축 길이. (바닥의 폭)
/// - `height`: Y 축 길이. (바닥에서 마루까지)
/// - `depth`: Z 축 길이. (마루의 길이)
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 면마다 왼쪽 위가 0 이고 실제 길이로 는다, 지붕면의 v 는 비탈을 따라 잰 길이)
///
/// # 예제
/// ```
/// use vanilla::{create_box_geometry, create_prism_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// // A box with a gable roof on top.
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(4.0, 2.5, 6.0), &Matrix4::create_translation(0.0, 1.25, 0.0), "#e0d0b0", ToonPartOptions::default());
/// builder.add_part(&create_prism_geometry(4.6, 1.6, 6.6), &Matrix4::create_translation(0.0, 3.3, 0.0), "#a04030", ToonPartOptions::default());
/// assert_eq!(builder.get_index_count() / 3, 12 + 8);
/// ```
//==============================================================================
pub fn create_prism_geometry(width: f64, height: f64, depth: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let [x, y, z] = [width * 0.5, height * 0.5, depth * 0.5];
	let slope_length = (height * height + x * x).sqrt();
	for sign in [-1.0, 1.0] {
		push_flat_face(&mut geometry, &[[0.0, y, -z], [0.0, y, z], [x * sign, -y, z], [x * sign, -y, -z]], &QUAD_TRIANGLES, [height / slope_length * sign, x / slope_length, 0.0]);
	}
	push_flat_face(&mut geometry, &[[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
	for sign in [-1.0, 1.0] {
		push_flat_face(&mut geometry, &[[0.0, y, z * sign], [-x, -y, z * sign], [x, -y, z * sign]], &[0, 1, 2], [0.0, 0.0, sign]);
	}
	geometry
}

//==============================================================================
/// 피라미드. (모임지붕, 바닥이 네모이고 꼭대기가 가운데)
///
/// # 인자
/// - `width`: X 축 길이.
/// - `height`: Y 축 길이.
/// - `depth`: Z 축 길이.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 면마다 왼쪽 위가 0 이고 실제 길이로 는다, 옆면의 v 는 비탈을 따라 잰 길이)
///
/// # 예제
/// ```
/// use vanilla::{create_box_geometry, create_pyramid_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(2.0, 5.0, 2.0), &Matrix4::create_translation(0.0, 2.5, 0.0), "#c0b8a8", ToonPartOptions::default());
/// builder.add_part(&create_pyramid_geometry(2.6, 1.8, 2.6), &Matrix4::create_translation(0.0, 5.9, 0.0), "#405070", ToonPartOptions::default());
/// assert_eq!(builder.get_index_count() / 3, 12 + 6);
/// ```
//==============================================================================
pub fn create_pyramid_geometry(width: f64, height: f64, depth: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let [x, y, z] = [width * 0.5, height * 0.5, depth * 0.5];
	let side_length = (height * height + x * x).sqrt();
	let front_length = (height * height + z * z).sqrt();
	for sign in [-1.0, 1.0] {
		push_flat_face(&mut geometry, &[[0.0, y, 0.0], [x * sign, -y, -z], [x * sign, -y, z]], &[0, 1, 2], [height / side_length * sign, x / side_length, 0.0]);
	}
	for sign in [-1.0, 1.0] {
		push_flat_face(&mut geometry, &[[0.0, y, 0.0], [-x, -y, z * sign], [x, -y, z * sign]], &[0, 1, 2], [0.0, z / front_length, height / front_length * sign]);
	}
	push_flat_face(&mut geometry, &[[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
	geometry
}

//==============================================================================
/// 계단. (앞(+Z)의 바닥에서 뒤(-Z)의 꼭대기로 오르고 속이 찬 덩어리, 마지막 디딤면이 꼭대기)
///
/// # 인자
/// - `width`: X 축 길이. (디딤면의 폭)
/// - `height`: Y 축 길이. (단 하나의 높이는 height / step_count)
/// - `depth`: Z 축 길이. (디딤면 하나의 깊이는 depth / step_count)
/// - `step_count`: 단 수.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 면마다 왼쪽 위가 0 이고 실제 길이로 는다)
///
/// # 예제
/// ```
/// use vanilla::{create_stairs_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// // Ten steps, 0.2 high each.
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_stairs_geometry(1.5, 2.0, 3.0, 10), &Matrix4::create_translation(0.0, 1.0, 0.0), "#b0a898", ToonPartOptions::default());
/// assert_eq!(builder.get_index_count() / 3, 10 * 4 + 4 + 20 * 2);
/// ```
//==============================================================================
pub fn create_stairs_geometry(width: f64, height: f64, depth: f64, step_count: u32) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let [x, y, z] = [width * 0.5, height * 0.5, depth * 0.5];
	let read_height = |step: u32| -y + height * f64::from(step) / f64::from(step_count);
	let read_depth = |step: u32| z - depth * f64::from(step) / f64::from(step_count);
	// 옆에서 본 꼴. (뒤 바닥에서 부채꼴로 나눈다, 계단의 모든 점이 거기서 보이고 이웃한 면과 점을 나눠 써 틈이 없다)
	let mut profile = vec![[-y, -z], [-y, z]];
	for step in 0..step_count {
		push_flat_face(&mut geometry, &[[-x, read_height(step + 1), read_depth(step)], [-x, read_height(step), read_depth(step)], [x, read_height(step), read_depth(step)], [x, read_height(step + 1), read_depth(step)]], &QUAD_TRIANGLES, [0.0, 0.0, 1.0]);
		push_flat_face(&mut geometry, &[[-x, read_height(step + 1), read_depth(step + 1)], [-x, read_height(step + 1), read_depth(step)], [x, read_height(step + 1), read_depth(step)], [x, read_height(step + 1), read_depth(step + 1)]], &QUAD_TRIANGLES, [0.0, 1.0, 0.0]);
		profile.push([read_height(step + 1), read_depth(step)]);
		profile.push([read_height(step + 1), read_depth(step + 1)]);
	}
	push_flat_face(&mut geometry, &[[-x, y, -z], [x, y, -z], [x, -y, -z], [-x, -y, -z]], &QUAD_TRIANGLES, [0.0, 0.0, -1.0]);
	push_flat_face(&mut geometry, &[[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
	let fan: Vec<u32> = (1..profile.len() as u32 - 1).flat_map(|index| [0, index, index + 1]).collect();
	for sign in [-1.0, 1.0] {
		let corners: Vec<[f64; 3]> = profile.iter().map(|[point_y, point_z]| [x * sign, *point_y, *point_z]).collect();
		push_flat_face(&mut geometry, &corners, &fan, [sign, 0.0, 0.0]);
	}
	geometry
}

//==============================================================================
/// 문이나 창이 뚫린 벽. (벽은 XY 평면에 서고 뚫린 자리는 가로의 가운데, 위를 아치로 둥글릴 수 있다)
///
/// # 인자
/// - `width`: 벽의 X 축 길이.
/// - `height`: 벽의 Y 축 길이.
/// - `depth`: 벽의 두께. (Z 축)
/// - `opening_width`: 뚫린 자리의 폭. (벽보다 넓으면 벽의 폭)
/// - `opening_height`: 뚫린 자리의 높이. (아치의 꼭대기까지, 벽을 넘으면 벽의 위까지)
/// - `opening_bottom`: 벽의 밑에서 뚫린 자리까지. (0 이면 문, 0 보다 크면 창)
/// - `arch_height`: 뚫린 자리의 위쪽 가운데 아치인 높이. (0 이면 네모, opening_width / 2 면 반원, 뚫린 높이를 넘지 않는다)
/// - `arch_segments`: 아치의 마디 수.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형. (UV 는 면마다 왼쪽 위가 0 이고 실제 길이로 는다, 아치 안쪽의 v 는 왼쪽부터 호를 따라 잰 길이)
///
/// # 예제
/// ```
/// use vanilla::{create_doorway_geometry, Matrix4, MeshBuilder, ToonPartOptions};
///
/// // A door, then a window with an arched top.
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_doorway_geometry(3.0, 2.6, 0.2, 1.0, 2.1, 0.0, 0.0, 12), &Matrix4::create_translation(0.0, 1.3, 0.0), "#d8d0c0", ToonPartOptions::default());
/// builder.add_part(&create_doorway_geometry(3.0, 2.6, 0.2, 1.2, 1.4, 0.8, 0.6, 16), &Matrix4::create_translation(3.0, 1.3, 0.0), "#d8d0c0", ToonPartOptions::default());
/// assert!(builder.get_index_count() > 0);
/// ```
//==============================================================================
#[allow(clippy::too_many_arguments)]
pub fn create_doorway_geometry(width: f64, height: f64, depth: f64, opening_width: f64, opening_height: f64, opening_bottom: f64, arch_height: f64, arch_segments: u32) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let [x, y, z] = [width * 0.5, height * 0.5, depth * 0.5];
	let side = opening_width.max(0.0).min(width) * 0.5;
	let bottom = -y + opening_bottom.max(0.0).min(height);
	let top = (bottom + opening_height.max(0.0)).min(y);
	let arch = arch_height.max(0.0).min(top - bottom);
	let spring = top - arch; // 아치가 시작하는 높이.
	// 뚫린 자리의 위쪽 테두리. (왼쪽부터, [x, y, 각])
	let mut rim = vec![[-side, spring, PI]];
	if arch > 0.0 {
		for segment_index in 1..arch_segments {
			let angle = PI * (1.0 - f64::from(segment_index) / f64::from(arch_segments));
			rim.push([angle.cos() * side, spring + angle.sin() * arch, angle]);
		}
	}
	rim.push([side, spring, 0.0]);
	// 앞과 뒤. (0 ~ 3 은 벽의 네 귀, 4 와 5 는 뚫린 자리의 밑, 6 부터 위쪽 테두리. 이웃한 면과 점을 나눠 써 틈이 없다)
	let rim_count = rim.len() as u32;
	let middle = rim_count / 2;
	let mut face_triangles = vec![0, 4, 6, 0, 6, 3, 1, 2, 5 + rim_count, 1, 5 + rim_count, 5];
	if bottom > -y {
		face_triangles.extend_from_slice(&[0, 1, 5, 0, 5, 4]);
	}
	for index in 0..rim_count - 1 {
		face_triangles.extend_from_slice(&[if index < middle { 3 } else { 2 }, 6 + index, 7 + index]);
	}
	face_triangles.extend_from_slice(&[3, 6 + middle, 2]);
	for sign in [-1.0, 1.0] {
		let mut corners = vec![[-x, -y, z * sign], [x, -y, z * sign], [x, y, z * sign], [-x, y, z * sign], [-side, bottom, z * sign], [side, bottom, z * sign]];
		corners.extend(rim.iter().map(|point| [point[0], point[1], z * sign]));
		push_flat_face(&mut geometry, &corners, &face_triangles, [0.0, 0.0, sign]);
	}
	// 벽의 양옆과 위와 밑. (뚫린 자리가 벽의 옆이나 위까지 닿으면 그 자리는 막 없이 트인다)
	let is_side_open = side >= x;
	let is_top_open = arch <= 0.0 && top >= y;
	let side_ranges: &[[f64; 2]] = if is_side_open { &[[y, spring], [bottom, -y]] } else { &[[y, -y]] };
	for sign in [-1.0, 1.0] {
		for [upper, lower] in side_ranges {
			push_flat_face(&mut geometry, &[[x * sign, *upper, -z], [x * sign, *upper, z], [x * sign, *lower, z], [x * sign, *lower, -z]], &QUAD_TRIANGLES, [sign, 0.0, 0.0]);
		}
	}
	let top_ranges: &[[f64; 2]] = if is_top_open { &[[-x, -side], [side, x]] } else { &[[-x, x]] };
	for [left, right] in top_ranges {
		push_flat_face(&mut geometry, &[[*left, y, -z], [*left, y, z], [*right, y, z], [*right, y, -z]], &QUAD_TRIANGLES, [0.0, 1.0, 0.0]);
	}
	if bottom > -y {
		push_flat_face(&mut geometry, &[[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
		push_flat_face(&mut geometry, &[[-side, bottom, -z], [-side, bottom, z], [side, bottom, z], [side, bottom, -z]], &QUAD_TRIANGLES, [0.0, 1.0, 0.0]);
	}
	else {
		push_flat_face(&mut geometry, &[[-x, -y, -z], [-side, -y, -z], [-side, -y, z], [-x, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
		push_flat_face(&mut geometry, &[[side, -y, -z], [x, -y, -z], [x, -y, z], [side, -y, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
	}
	// 뚫린 자리의 양옆.
	if !is_side_open {
		for sign in [-1.0, 1.0] {
			push_flat_face(&mut geometry, &[[side * sign, spring, -z], [side * sign, spring, z], [side * sign, bottom, z], [side * sign, bottom, -z]], &QUAD_TRIANGLES, [-sign, 0.0, 0.0]);
		}
	}
	// 뚫린 자리의 위. (네모면 평평한 면, 아치면 호를 따라 매끈한 노멀)
	if arch <= 0.0 {
		if !is_top_open {
			push_flat_face(&mut geometry, &[[-side, top, -z], [side, top, -z], [side, top, z], [-side, top, z]], &QUAD_TRIANGLES, [0.0, -1.0, 0.0]);
		}
		return geometry;
	}
	let start_index = geometry.get_point_count();
	let mut length = 0.0;
	for (index, point) in rim.iter().enumerate() {
		if index > 0 {
			let [delta_x, delta_y] = [point[0] - rim[index - 1][0], point[1] - rim[index - 1][1]];
			length += (delta_x * delta_x + delta_y * delta_y).sqrt();
		}
		// 타원의 안쪽 노멀.
		let [normal_x, normal_y] = if index == 0 { [1.0, 0.0] } else if index == rim.len() - 1 { [-1.0, 0.0] } else { [-point[2].cos() * arch, -point[2].sin() * side] };
		let normal_length = (normal_x * normal_x + normal_y * normal_y).sqrt();
		let normal = if normal_length > 0.0 { [normal_x / normal_length, normal_y / normal_length, 0.0] } else { [0.0, -1.0, 0.0] };
		for (point_z, u) in [(z, 0.0), (-z, depth)] {
			geometry.push_point([point[0], point[1], point_z], normal);
			geometry.push_uv(u, length);
		}
	}
	for index in 0..rim_count - 1 {
		let corner = start_index + index * 2;
		geometry.indices.extend_from_slice(&[corner, corner + 1, corner + 3, corner, corner + 3, corner + 2]);
	}
	geometry
}

//==============================================================================
/// 팔면체. (면마다 꼭짓점을 따로 두어 각진 결정)
///
/// # 인자
/// - `radius`: 가운데에서 꼭짓점까지.
///
/// # 돌려줌
/// { positions, normals, indices, uvs } 도형.
/// - 꼭짓점 방향을 구처럼 펼친다. (read_face_sphere_uvs, 같은 그림을 create_sphere_geometry 와 같은 자리에 붙임)
///   u 는 경도로 +Z 가 0 이고 +X 쪽으로 늘어 한 바퀴에 1, v 는 위 꼭짓점이 0, 아래 꼭짓점이 1 이다.
/// - 위아래 꼭짓점은 경도가 없어 면 가운데의 경도를 쓴다. 면 경계가 이음매(+Z 쪽 반 평면)에 놓여 면은 이음매를 걸치지 않고, u 는 모두 0 ~ 1 이다.
//==============================================================================
pub fn create_octahedron_geometry(radius: f64) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let normal_length = 3.0f64.sqrt();
	for sign_x in [-1.0f64, 1.0] {
		for sign_y in [-1.0f64, 1.0] {
			for sign_z in [-1.0f64, 1.0] {
				let corners = [[radius * sign_x, 0.0, 0.0], [0.0, radius * sign_y, 0.0], [0.0, 0.0, radius * sign_z]];
				let start_index = geometry.get_point_count();
				for corner in corners {
					geometry.push_point(corner, [sign_x / normal_length, sign_y / normal_length, sign_z / normal_length]);
				}
				for uv in read_face_sphere_uvs(corners) {
					geometry.push_uv(uv[0], uv[1]);
				}
				if sign_x * sign_y * sign_z > 0.0 {
					geometry.indices.extend_from_slice(&[start_index, start_index + 1, start_index + 2]);
				}
				else {
					geometry.indices.extend_from_slice(&[start_index, start_index + 2, start_index + 1]);
				}
			}
		}
	}
	geometry
}

//==============================================================================
/// 각진 돌덩이. (이십면체의 꼭짓점 열둘을 저마다 늘이고 줄여, 면마다 꼭짓점을 따로 둔 깎은 돌, 원본 createFacetedChunkGeometry)
/// - vertex_scales 는 꼭짓점 열둘의 반지름 배다. 모자라면 처음부터 되풀이하고, 비면 1 이다. axis_scale 은 [x, y, z] 배.
///
/// # 인자
/// - `radius`: 기준 반지름.
/// - `vertex_scales`: 꼭짓점 열둘의 반지름 배. (모자라면 처음부터 되풀이, 비면 1)
/// - `axis_scale`: [x, y, z] 배.
///
/// # 돌려줌
/// { positions, normals, indices, uvs }
/// - 늘이고 줄이기 전 이십면체의 꼭짓점 방향을 구처럼 펼친다. (read_face_sphere_uvs, create_octahedron_geometry 와 같은 약속, vertex_scales, axis_scale 이 바뀌어도 UV 는 같다)
///   u 는 경도로 +Z 가 0 이고 +X 쪽으로 늘어 한 바퀴에 1, v 는 위가 0, 아래가 1 이다.
/// - 이음매(+Z 쪽 반 평면)를 걸치는 면은 0.5 보다 작은 u 에 1 을 더해 그림을 거꾸로 가로지르지 않게 한다. 극을 모서리에 둔 위아래 두 면은 u 가 1 을 넘어 1.25 까지 간다.
///   (텍스처 반복이 기본이라 이어진다, 점을 나누지 않아 면 수와 바깥선이 그대로)
//==============================================================================
pub fn create_faceted_chunk_geometry(radius: f64, vertex_scales: &[f64], axis_scale: [f64; 3]) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	let golden = (1.0 + 5.0f64.sqrt()) / 2.0;
	let base_corners: [[f64; 3]; 12] = [[-1.0, golden, 0.0], [1.0, golden, 0.0], [-1.0, -golden, 0.0], [1.0, -golden, 0.0], [0.0, -1.0, golden], [0.0, 1.0, golden], [0.0, -1.0, -golden], [0.0, 1.0, -golden], [golden, 0.0, -1.0], [golden, 0.0, 1.0], [-golden, 0.0, -1.0], [-golden, 0.0, 1.0]];
	let faces: [[usize; 3]; 20] = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
	let mut corners = [[0.0f64; 3]; 12];
	for (corner_index, corner) in base_corners.iter().enumerate() {
		let length = (corner[0] * corner[0] + corner[1] * corner[1] + corner[2] * corner[2]).sqrt();
		let vertex_scale = if vertex_scales.is_empty() { 1.0 } else { vertex_scales[corner_index % vertex_scales.len()] };
		let scale = radius * vertex_scale / length;
		corners[corner_index] = [corner[0] * scale * axis_scale[0], corner[1] * scale * axis_scale[1], corner[2] * scale * axis_scale[2]];
	}
	for face in faces {
		let first = corners[face[0]];
		let mut second = corners[face[1]];
		let mut third = corners[face[2]];
		let mut face_corners = [base_corners[face[0]], base_corners[face[1]], base_corners[face[2]]];
		let edge_a = [second[0] - first[0], second[1] - first[1], second[2] - first[2]];
		let edge_b = [third[0] - first[0], third[1] - first[1], third[2] - first[2]];
		let mut normal = [edge_a[1] * edge_b[2] - edge_a[2] * edge_b[1], edge_a[2] * edge_b[0] - edge_a[0] * edge_b[2], edge_a[0] * edge_b[1] - edge_a[1] * edge_b[0]];
		let centroid = [first[0] + second[0] + third[0], first[1] + second[1] + third[1], first[2] + second[2] + third[2]];
		// 바깥을 보게 차례를 맞춘다.
		if normal[0] * centroid[0] + normal[1] * centroid[1] + normal[2] * centroid[2] < 0.0 {
			std::mem::swap(&mut second, &mut third);
			face_corners.swap(1, 2);
			normal = [-normal[0], -normal[1], -normal[2]];
		}
		let normal_length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt().max(0.000001);
		let unit_normal = [normal[0] / normal_length, normal[1] / normal_length, normal[2] / normal_length];
		let start_index = geometry.get_point_count();
		for corner in [first, second, third] {
			geometry.push_point(corner, unit_normal);
		}
		for uv in read_face_sphere_uvs(face_corners) {
			geometry.push_uv(uv[0], uv[1]);
		}
		geometry.indices.extend_from_slice(&[start_index, start_index + 1, start_index + 2]);
	}
	geometry
}

//==============================================================================
/// 구면 노멀 섞기. (꼭짓점 노멀을 중심에서 꼭짓점 쪽 단위 벡터와 섞어, 툰 얼굴과 머리카락의 그늘 경계를 구 하나의 경계처럼 매끈하게, 원본 blendSphereNormals)
/// - 툰 얼굴과 머리카락은 코, 입, 머리 다발의 잔 굴곡이 그늘 경계에 그대로 찍혀 얼룩진다. 노멀을 둥근 공의 노멀 쪽으로 섞으면 그늘이 한 줄로 흐른다.
///   정석: 손그림 툰의 부위별 노멀 손질. 길티기어 Xrd(GDC 2015, "we modified the normals on every major feature of the model"), 붕괴3rd(Unite Tokyo 2018 26 쪽, "Facial shading tweak").
///   결과 = normalize(원래 노멀 x (1 - blend) + 구 노멀 x blend), 구 노멀 = normalize(꼭짓점 자리 - center).
/// - blend 는 0 ~ 1 로 자른다. 0 이면 원래 노멀을 그대로 베끼고(normals 가 없으면 구 노멀), 1 이면 구 노멀이다.
/// - normals 가 None 이거나 positions 보다 짧으면 구 노멀만 쓴다.
/// - 길이가 0 에 가까운 벡터(중심과 겹친 꼭짓점, 반대인 두 노멀의 반반)는 [0, 1, 0] 으로 둔다.
/// - positions, normals, center 는 같은 좌표여야 한다. (MeshBuilder 의 부위면 짓는 좌표, GLB 면 모형 좌표, 뼈대 모형이면 바인드 자세)
/// - 짓는 때(또는 슬라이더를 움직일 때) 한 번 셈한다. 셰이더 비용과 기능 비트가 없다. 셈은 f64 로 하고 결과만 f32 로 담는다. (원본의 Float32Array 결과와 같은 값)
/// - MeshBuilder 부위는 ToonPartOptions 의 sphere_normal_center, sphere_normal_blend 로 준다. GLB 는 얼굴, 머리카락 재질 범위의 꼭짓점에 이 함수를 불러
///   create_mesh 앞에 vertex_data 에 다시 쓰거나, 실행 중이면 ToonRenderer::update_mesh_normals 로 올린다.
///
/// # 인자
/// - `positions`: 꼭짓점마다 [x, y, z].
/// - `normals`: 꼭짓점마다 원래 노멀 [x, y, z]. (None 이나 빈 것이면 구 노멀)
/// - `center`: 구의 중심 [x, y, z]. (positions 와 같은 좌표)
/// - `blend`: 구 노멀 몫. (0 ~ 1, 0 이면 원래 노멀 그대로)
///
/// # 돌려줌
/// 꼭짓점마다 섞은 단위 노멀 [x, y, z]. (positions 와 같은 길이)
///
/// # 예제
/// 울퉁불퉁한 머리 덩어리의 노멀을 구 노멀 쪽으로 섞기
/// ```rust
/// use vanilla::{blend_sphere_normals, create_faceted_chunk_geometry};
///
/// let head = create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1, 0.95], [1.0, 1.1, 1.0]);
/// let smooth_normals = blend_sphere_normals(&head.positions, Some(&head.normals), [0.0, 0.0, 0.0], 0.8);
/// let sphere_normals = blend_sphere_normals(&head.positions, None, [0.0, 0.0, 0.0], 1.0);
/// let length = (smooth_normals[0] * smooth_normals[0] + smooth_normals[1] * smooth_normals[1] + smooth_normals[2] * smooth_normals[2]).sqrt();
/// assert_eq!(smooth_normals.len(), head.positions.len());
/// assert!((length - 1.0).abs() <= 1e-5);
/// assert_eq!(sphere_normals.len(), head.positions.len());
/// ```
///
/// GLB 의 얼굴과 머리카락 재질 범위 꼭짓점만 구 노멀로 섞고 올리기
/// ```rust,no_run
/// use std::collections::HashMap;
/// use vanilla::{blend_sphere_normals, read_glb_arrays, ToonRenderer, VERTEX_FLOAT_COUNT};
///
/// fn upload_smooth_face(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let renderer = ToonRenderer::new(gl)?;
/// 	let bytes = std::fs::read("examples/assets/toonshading/VRM1_Constraint_Twist_Sample.vrm").map_err(|error| error.to_string())?;
/// 	let mut arrays = read_glb_arrays(&bytes, None, None)?;
/// 	let blend_table = HashMap::from([("Face_00_SKIN", 0.7), ("Hair_00_HAIR", 0.5)]);
/// 	for material_range in arrays.material_ranges.clone() {
/// 		let Some(blend) = blend_table.get(material_range.name.as_str()) else {
/// 			continue;
/// 		};
/// 		let indices = &arrays.index_data[material_range.index_start..material_range.index_start + material_range.index_count];
/// 		let first_vertex = *indices.iter().min().unwrap() as usize;
/// 		let last_vertex = *indices.iter().max().unwrap() as usize;
/// 		let mut positions = Vec::new();
/// 		let mut normals = Vec::new();
/// 		let mut minimum = [f64::INFINITY; 3];
/// 		let mut maximum = [f64::NEG_INFINITY; 3];
/// 		for vertex_index in first_vertex..=last_vertex {
/// 			let offset = vertex_index * VERTEX_FLOAT_COUNT;
/// 			for axis in 0..3 {
/// 				let position = arrays.vertex_data[offset + axis] as f64;
/// 				positions.push(position);
/// 				normals.push(arrays.vertex_data[offset + 3 + axis] as f64);
/// 				minimum[axis] = minimum[axis].min(position);
/// 				maximum[axis] = maximum[axis].max(position);
/// 			}
/// 		}
/// 		let center = [(minimum[0] + maximum[0]) / 2.0, (minimum[1] + maximum[1]) / 2.0, (minimum[2] + maximum[2]) / 2.0 - 0.05];
/// 		let blended = blend_sphere_normals(&positions, Some(&normals), center, *blend);
/// 		for (vertex_index, normal) in blended.chunks(3).enumerate() {
/// 			let offset = (first_vertex + vertex_index) * VERTEX_FLOAT_COUNT + 3;
/// 			arrays.vertex_data[offset..offset + 3].copy_from_slice(normal);
/// 		}
/// 	}
/// 	let mesh = renderer.create_mesh(gl, &arrays).ok_or("mesh failed")?;
/// 	renderer.delete_mesh(gl, mesh);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub fn blend_sphere_normals(positions: &[f64], normals: Option<&[f64]>, center: [f64; 3], blend: f64) -> Vec<f32> {
	let vertex_count = positions.len() / 3;
	let mut result = vec![0.0f32; vertex_count * 3];
	let normals = normals.filter(|normals| normals.len() >= vertex_count * 3 && vertex_count > 0);
	let sphere_blend = blend.clamp(0.0, 1.0);
	if let Some(normals) = normals {
		if sphere_blend <= 0.0 {
			for (target, normal) in result.iter_mut().zip(normals) {
				*target = *normal as f32;
			}
			return result;
		}
	}
	for vertex_index in 0..vertex_count {
		let offset = vertex_index * 3;
		// 구 노멀. (중심에서 꼭짓점 쪽 단위 벡터)
		let mut sphere_x = positions[offset] - center[0];
		let mut sphere_y = positions[offset + 1] - center[1];
		let mut sphere_z = positions[offset + 2] - center[2];
		let sphere_length = (sphere_x * sphere_x + sphere_y * sphere_y + sphere_z * sphere_z).sqrt();
		if sphere_length < 0.000001 {
			sphere_x = 0.0;
			sphere_y = 1.0;
			sphere_z = 0.0;
		}
		else {
			sphere_x /= sphere_length;
			sphere_y /= sphere_length;
			sphere_z /= sphere_length;
		}
		let (original_x, original_y, original_z) = match normals {
			Some(normals) => (normals[offset], normals[offset + 1], normals[offset + 2]),
			None => (sphere_x, sphere_y, sphere_z),
		};
		// 섞어 다시 단위 길이로.
		let mixed_x = original_x * (1.0 - sphere_blend) + sphere_x * sphere_blend;
		let mixed_y = original_y * (1.0 - sphere_blend) + sphere_y * sphere_blend;
		let mixed_z = original_z * (1.0 - sphere_blend) + sphere_z * sphere_blend;
		let mixed_length = (mixed_x * mixed_x + mixed_y * mixed_y + mixed_z * mixed_z).sqrt();
		if mixed_length < 0.000001 {
			result[offset] = 0.0;
			result[offset + 1] = 1.0;
			result[offset + 2] = 0.0;
			continue;
		}
		result[offset] = (mixed_x / mixed_length) as f32;
		result[offset + 1] = (mixed_y / mixed_length) as f32;
		result[offset + 2] = (mixed_z / mixed_length) as f32;
	}
	result
}

//==============================================================================
/// 노멀에 곱할 3x3. (행렬 왼쪽 위 3x3 의 역의 전치, 행 차례)
///
/// # 인자
/// - `elements`: Matrix4 의 수.
///
/// # 돌려줌
/// 노멀에 곱할 3x3 의 수 9. (행 차례, 행렬식이 0 에 가까우면 단위 행렬)
//==============================================================================
pub fn read_normal_matrix(elements: &[f64; 16]) -> [f64; 9] {
	let m00 = elements[0];
	let m10 = elements[1];
	let m20 = elements[2];
	let m01 = elements[4];
	let m11 = elements[5];
	let m21 = elements[6];
	let m02 = elements[8];
	let m12 = elements[9];
	let m22 = elements[10];
	let cofactor00 = m11 * m22 - m12 * m21;
	let cofactor01 = m12 * m20 - m10 * m22;
	let cofactor02 = m10 * m21 - m11 * m20;
	let determinant = m00 * cofactor00 + m01 * cofactor01 + m02 * cofactor02;
	if determinant.abs() < 1e-20 {
		return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
	}
	let inverse_determinant = 1.0 / determinant;
	// 역행렬의 전치는 여인수 행렬을 행렬식으로 나눈 것이다.
	[
		cofactor00 * inverse_determinant,
		cofactor01 * inverse_determinant,
		cofactor02 * inverse_determinant,
		(m02 * m21 - m01 * m22) * inverse_determinant,
		(m00 * m22 - m02 * m20) * inverse_determinant,
		(m01 * m20 - m00 * m21) * inverse_determinant,
		(m01 * m12 - m02 * m11) * inverse_determinant,
		(m02 * m10 - m00 * m12) * inverse_determinant,
		(m00 * m11 - m01 * m10) * inverse_determinant,
	]
}

//==============================================================================
/// 자리와 노멀을 행렬로 옮기기. (자리 배열, 단위 노멀 배열)
//==============================================================================
fn transform_points(positions: &[f64], normals: &[f64], matrix: &Matrix4) -> (Vec<f64>, Vec<f64>) {
	let normal_matrix = read_normal_matrix(&matrix.read_elements());
	let mut world_positions = Vec::with_capacity(positions.len());
	let mut world_normals = Vec::with_capacity(positions.len());
	for point_index in (0..positions.len()).step_by(3) {
		let transformed_point = matrix.transform_point(positions[point_index], positions[point_index + 1], positions[point_index + 2]);
		let normal_x = normal_matrix[0] * normals[point_index] + normal_matrix[1] * normals[point_index + 1] + normal_matrix[2] * normals[point_index + 2];
		let normal_y = normal_matrix[3] * normals[point_index] + normal_matrix[4] * normals[point_index + 1] + normal_matrix[5] * normals[point_index + 2];
		let normal_z = normal_matrix[6] * normals[point_index] + normal_matrix[7] * normals[point_index + 1] + normal_matrix[8] * normals[point_index + 2];
		let normal_length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
		world_positions.extend_from_slice(&[transformed_point.x, transformed_point.y, transformed_point.z]);
		if normal_length > 0.0 {
			world_normals.extend_from_slice(&[normal_x / normal_length, normal_y / normal_length, normal_z / normal_length]);
		}
		else {
			world_normals.extend_from_slice(&[0.0, 1.0, 0.0]);
		}
	}
	(world_positions, world_normals)
}

//==============================================================================
/// 상자 면 위 한 축의 자리를 0 ~ 1 로. (- 쪽 끝이 0, + 쪽 끝이 1, 반 길이가 0 이면 0.5)
//==============================================================================
fn read_box_face_coordinate(value: f64, half_size: f64) -> f64 {
	if half_size > 0.0 {
		(value + half_size) / (half_size * 2.0)
	}
	else {
		0.5
	}
}

//==============================================================================
/// 방향의 경도 몫. (Y 축을 도는 각, +Z 가 0 이고 +X 쪽으로 늘어 0 ~ 1, create_sphere_geometry 의 u 와 같은 자리)
//==============================================================================
fn read_longitude(direction: [f64; 3]) -> f64 {
	let longitude = direction[0].atan2(direction[2]) / (PI * 2.0);
	if longitude < 0.0 {
		longitude + 1.0
	}
	else {
		longitude
	}
}

//==============================================================================
/// 다면체 면 하나의 텍스처 좌표. (세 꼭짓점 방향을 구처럼 경도와 위도로 펼침, 면마다 점이 따로인 도형용)
/// - u 는 read_longitude, v 는 위에서 잰 각의 몫이다. (위 0, 아래 1, create_sphere_geometry 와 같음)
/// - 극(Y 축 위)에 놓인 꼭짓점은 경도가 없으니 면 무게 중심의 경도를 쓴다.
/// - 면의 u 폭이 0.5 를 넘으면 이음매를 걸친 것이다. 0.5 보다 작은 u 에 1 을 더해 면이 그림을 거꾸로 가로지르지 않게 한다. (그 면의 u 는 1 을 넘는다)
///
/// # 인자
/// - `corners`: 면의 세 꼭짓점 [x, y, z]. (가운데가 원점, 길이는 상관없음)
///
/// # 돌려줌
/// 꼭짓점마다 [u, v].
//==============================================================================
fn read_face_sphere_uvs(corners: [[f64; 3]; 3]) -> [[f64; 2]; 3] {
	let centroid = [corners[0][0] + corners[1][0] + corners[2][0], corners[0][1] + corners[1][1] + corners[2][1], corners[0][2] + corners[1][2] + corners[2][2]];
	let centroid_longitude = read_longitude(centroid);
	let mut uvs = [[0.0f64; 2]; 3];
	for (corner_index, corner) in corners.iter().enumerate() {
		let horizontal_length = (corner[0] * corner[0] + corner[2] * corner[2]).sqrt();
		let length = (horizontal_length * horizontal_length + corner[1] * corner[1]).sqrt();
		let u = if horizontal_length <= length * 1e-9 { centroid_longitude } else { read_longitude(*corner) };
		uvs[corner_index] = [u, horizontal_length.atan2(corner[1]) / PI];
	}
	let minimum = uvs[0][0].min(uvs[1][0]).min(uvs[2][0]);
	let maximum = uvs[0][0].max(uvs[1][0]).max(uvs[2][0]);
	if maximum - minimum > 0.5 {
		for uv in uvs.iter_mut() {
			if uv[0] < 0.5 {
				uv[0] += 1.0;
			}
		}
	}
	uvs
}

//==============================================================================
/// 세 점의 면 노멀. (넓이의 두 배 길이)
//==============================================================================
fn read_face_normal(first: [f64; 3], second: [f64; 3], third: [f64; 3]) -> [f64; 3] {
	let first_edge = [second[0] - first[0], second[1] - first[1], second[2] - first[2]];
	let second_edge = [third[0] - first[0], third[1] - first[1], third[2] - first[2]];
	[first_edge[1] * second_edge[2] - first_edge[2] * second_edge[1], first_edge[2] * second_edge[0] - first_edge[0] * second_edge[2], first_edge[0] * second_edge[1] - first_edge[1] * second_edge[0]]
}

//==============================================================================
/// 배열에서 점 하나의 세 수 읽기.
//==============================================================================
fn read_point(values: &[f64], point_index: u32) -> [f64; 3] {
	let offset = point_index as usize * 3;
	[values[offset], values[offset + 1], values[offset + 2]]
}

//==============================================================================
/// 세 수 벡터의 내적.
//==============================================================================
fn dot(first: [f64; 3], second: [f64; 3]) -> f64 {
	first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

//==============================================================================
/// 자리를 1e-4 로 반올림한 열쇠. (같은 자리의 점을 함께 민다)
//==============================================================================
fn read_point_key(point: [f64; 3]) -> (i64, i64, i64) {
	((point[0] * 10000.0).round() as i64, (point[1] * 10000.0).round() as i64, (point[2] * 10000.0).round() as i64)
}

//==============================================================================
/// 노멀을 1e-3 으로 반올림한 열쇠. (같은 자리에 같은 법선을 두 번 더하지 않는다)
//==============================================================================
fn read_normal_key(normal: [f64; 3]) -> (i64, i64, i64) {
	((normal[0] * 1000.0).round() as i64, (normal[1] * 1000.0).round() as i64, (normal[2] * 1000.0).round() as i64)
}

//==============================================================================
/// 모프 위치 델타를 행렬로 옮기기. (왼쪽 위 3x3 만 곱한다, 옮김은 델타에 닿지 않는다)
//==============================================================================
fn transform_position_deltas(deltas: &[f64], elements: &[f64; 16]) -> Vec<f64> {
	let mut result = vec![0.0; deltas.len()];
	let mut offset = 0;
	while offset + 2 < deltas.len() {
		let x = deltas[offset];
		let y = deltas[offset + 1];
		let z = deltas[offset + 2];
		result[offset] = elements[0] * x + elements[4] * y + elements[8] * z;
		result[offset + 1] = elements[1] * x + elements[5] * y + elements[9] * z;
		result[offset + 2] = elements[2] * x + elements[6] * y + elements[10] * z;
		offset += 3;
	}
	result
}

//==============================================================================
/// 모프 노멀 델타를 노멀 행렬로 옮기기. (MeshBuilder::add_triangles 가 노멀을 노멀 행렬로 옮겨 길이 1 로 줄이는 것과 같은 몫)
/// - 노멀 행렬을 곱한 뒤 행렬식의 세제곱근으로 나눈다. (닮음 변환이면 노멀 행렬 = 돌림 / 배라 델타가 돌림만 받는다, 고르지 않은 배는 그 근사)
//==============================================================================
fn transform_normal_deltas(deltas: &[f64], normal_matrix: &[f64; 9]) -> Vec<f64> {
	let determinant = normal_matrix[0] * (normal_matrix[4] * normal_matrix[8] - normal_matrix[5] * normal_matrix[7]) - normal_matrix[1] * (normal_matrix[3] * normal_matrix[8] - normal_matrix[5] * normal_matrix[6]) + normal_matrix[2] * (normal_matrix[3] * normal_matrix[7] - normal_matrix[4] * normal_matrix[6]);
	let scale = if determinant.abs() > 1e-20 { 1.0 / determinant.abs().cbrt() } else { 1.0 };
	let mut result = vec![0.0; deltas.len()];
	let mut offset = 0;
	while offset + 2 < deltas.len() {
		let x = deltas[offset];
		let y = deltas[offset + 1];
		let z = deltas[offset + 2];
		result[offset] = (normal_matrix[0] * x + normal_matrix[1] * y + normal_matrix[2] * z) * scale;
		result[offset + 1] = (normal_matrix[3] * x + normal_matrix[4] * y + normal_matrix[5] * z) * scale;
		result[offset + 2] = (normal_matrix[6] * x + normal_matrix[7] * y + normal_matrix[8] * z) * scale;
		offset += 3;
	}
	result
}

//==============================================================================
/// 짓는 동안의 모프 타깃 하나. (이름마다 하나, 원본 #morphTargets 의 { name, weight, chunks, outlineChunks })
//==============================================================================
#[derive(Default)]
struct ToonMorphTargetEntry {
	/// 타깃 이름.
	name: String,
	/// 기본 가중치. (그 이름을 처음 담을 때의 값)
	weight: f64,
	/// 몸 델타 조각. ((첫 꼭짓점, 위치 델타, 노멀 델타), 델타는 행렬로 옮긴 것)
	chunks: Vec<(usize, Vec<f64>, Option<Vec<f64>>)>,
	/// 껍데기 델타 조각. ((첫 꼭짓점, 위치 델타))
	outline_chunks: Vec<(usize, Vec<f64>)>,
}

//==============================================================================
/// 모형 한 덩어리를 짓는 것.
///
/// # 예제
/// 바퀴 부위가 든 자리를 적어 두기
/// ```rust
/// use std::f64::consts::PI;
/// use vanilla::{create_box_geometry, create_cylinder_geometry, create_part_matrix, Matrix4, MeshBuilder, ToonPartOptions};
///
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_box_geometry(1.2, 0.4, 0.6), &Matrix4::create_translation(0.0, 0.4, 0.0), "#c04040", ToonPartOptions::default());
/// let wheel_start = builder.get_index_count();
/// builder.add_part(&create_cylinder_geometry(0.2, 0.2, 0.1, 16), &create_part_matrix(None, [0.4, 0.2, 0.35], Some([PI / 2.0, 0.0, 0.0]), None), "#303030", ToonPartOptions::default());
/// let wheel_count = builder.get_index_count() - wheel_start;
/// assert_eq!(wheel_start, 36);
/// assert!(wheel_count > 0);
/// ```
///
/// 부품 여럿을 한 메시로 짓고 몸의 한 부위만 따로 그리기
/// ```rust,no_run
/// use std::f64::consts::PI;
/// use vanilla::{create_rounded_box_geometry, create_sphere_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_lamp(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, camera: &mut Camera3D) {
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_rounded_box_geometry(1.0, 0.5, 0.6, 3, 0.1), &Matrix4::create_translation(0.0, 0.25, 0.0), "#d0d8e0", ToonPartOptions::default());
/// 	let lamp_start = builder.get_index_count();
/// 	builder.add_part(&create_sphere_geometry(0.12, 12, 8, PI), &Matrix4::create_translation(0.5, 0.35, 0.0), "#ffe080", ToonPartOptions { glow: 1.5, is_unlit: true, ..ToonPartOptions::default() });
/// 	let lamp_count = builder.get_index_count() - lamp_start;
/// 	let Some(mesh) = renderer.create_mesh(gl, &builder.read_arrays()) else {
/// 		return;
/// 	};
/// 	camera.set_perspective(0.8, 0.1, 100.0);
/// 	camera.look_at(Vector3::create(1.5, 1.2, 2.0), Vector3::create(0.0, 0.2, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_camera(gl, camera);
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { index_start: 0, index_count: lamp_start, ..ToonDrawOptions::default() });
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { index_start: lamp_start, index_count: lamp_count, tint_color: [1.0, 0.5, 0.5, 1.0], has_outline: false, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// }
/// ```
//==============================================================================
#[derive(Default)]
pub struct MeshBuilder {
	/// 꼭짓점의 수. (VERTEX_FLOAT_COUNT 씩)
	vertices: Vec<f64>,
	indices: Vec<u32>,
	/// 바깥선 껍데기의 자리. (3 씩)
	outline_positions: Vec<f64>,
	/// 바깥선 껍데기의 점마다 밀기 전 몸의 자리. (3 씩, 받은 껍데기는 그 자리 그대로)
	outline_base_positions: Vec<f64>,
	outline_indices: Vec<u32>,
	/// 꼭짓점마다 뼈대 번호 넷과 무게 넷. (뼈대가 있는 모형만, SKIN_FLOAT_COUNT 씩)
	skin_values: Vec<f64>,
	outline_skin_values: Vec<f64>,
	/// 바깥선 껍데기의 점마다 꼭짓점 색. (sRGB 3 씩, 모든 껍데기 점, 부품 색을 베끼고 색이 없는 껍데기는 흰색)
	outline_color_values: Vec<f64>,
	/// 바깥선 껍데기의 점마다 깊이 밀기. (월드 길이 1 씩, 준 껍데기가 있을 때만, 없는 점은 0)
	outline_depth_values: Vec<f64>,
	/// 바깥선 껍데기의 점마다 텍스처 좌표. (2 씩, UV 가 있는 껍데기가 있을 때만, 없는 점은 0)
	outline_uv_values: Vec<f64>,
	/// 꼭짓점마다 텍스처 좌표 둘. (UV 를 준 꼭짓점이 있을 때만, 없는 꼭짓점은 0)
	uv_values: Vec<f64>,
	/// 꼭짓점마다 2 번 텍스처 좌표 둘. (같은 꼴)
	uv1_values: Vec<f64>,
	/// 재질 범위. (add_material_range 로 담은 차례)
	material_ranges: Vec<ToonMaterialRange>,
	/// 모프 타깃. (이름마다 하나, 처음 담은 차례)
	morph_targets: Vec<ToonMorphTargetEntry>,
}

impl MeshBuilder {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 빈 MeshBuilder.
	//==============================================================================
	pub fn new() -> MeshBuilder {
		MeshBuilder::default()
	}

	//==============================================================================
	/// 비었는지.
	///
	/// # 돌려줌
	/// 몸의 삼각형이 하나도 없으면 true.
	//==============================================================================
	pub fn is_empty(&self) -> bool {
		self.indices.is_empty()
	}

	//==============================================================================
	/// 지금까지 담은 몸의 꼭짓점 번호 수. (한 부위의 몸이 든 자리를 따로 그릴 때 그 앞뒤로 읽는다)
	///
	/// # 돌려줌
	/// 몸의 꼭짓점 번호 수. (index_data 의 길이)
	//==============================================================================
	pub fn get_index_count(&self) -> usize {
		self.indices.len()
	}

	//==============================================================================
	/// 지금까지 담은 바깥선 껍데기의 꼭짓점 번호 수.
	///
	/// # 돌려줌
	/// 바깥선 껍데기의 꼭짓점 번호 수. (outline_index_data 의 길이)
	//==============================================================================
	pub fn get_outline_index_count(&self) -> usize {
		self.outline_indices.len()
	}

	//==============================================================================
	/// 지금까지 담은 몸의 꼭짓점 수. (다음에 담을 꼭짓점의 번호, add_triangles 앞에 읽어 add_morph_targets 의 first_vertex 로 준다)
	///
	/// # 돌려줌
	/// 몸의 꼭짓점 수. (vertex_data 의 길이 / VERTEX_FLOAT_COUNT)
	///
	/// # 예제
	/// 두 번째 부품의 첫 꼭짓점 번호 읽기
	/// ```rust
	/// use vanilla::{create_box_geometry, Matrix4, MeshBuilder, ToonPartOptions};
	///
	/// let mut builder = MeshBuilder::new();
	/// builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#a0a0a0", ToonPartOptions::default());
	/// let first_vertex = builder.get_vertex_count();
	/// builder.add_part(&create_box_geometry(0.5, 0.5, 0.5), &Matrix4::create_translation(0.0, 1.0, 0.0), "#c08080", ToonPartOptions::default());
	/// assert!(builder.get_vertex_count() > first_vertex);
	/// ```
	//==============================================================================
	pub fn get_vertex_count(&self) -> usize {
		self.vertices.len() / VERTEX_FLOAT_COUNT
	}

	//==============================================================================
	/// 담은 몸 꼭짓점의 무늬 칸(vertexDetail) 쓰기. (원본 writeVertexDetails, first_vertex 부터 details 의 4 개씩, 꼭짓점마다 다른 값, 툰 렌더러의 꼭짓점 그늘 채널)
	/// - get_vertex_count 로 부위의 첫 꼭짓점을 읽어 두고 부위를 담은 뒤 그 자리에 쓴다.
	///
	/// # 인자
	/// - `first_vertex`: 쓸 첫 꼭짓점 번호. (get_vertex_count 로 읽은 값)
	/// - `details`: 꼭짓점마다 [x, y, z, w] 넷씩 이은 값.
	///
	/// # Panics
	/// details 의 길이가 4 의 배수가 아니거나 자리가 담은 꼭짓점 밖이면 패닉한다. (원본은 던진다)
	///
	/// # 예제
	/// 구의 위쪽 꼭짓점만 무늬 칸 x 를 1 로 (꼭짓점 그늘 문턱을 빛 쪽으로)
	/// ```rust
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions};
	///
	/// let mut builder = MeshBuilder::new();
	/// let geometry = create_sphere_geometry(0.5, 16, 8, std::f64::consts::PI);
	/// let first_vertex = builder.get_vertex_count();
	/// builder.add_part(&geometry, &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { detail: [0.5, 1.0, 0.0, 0.0], ..ToonPartOptions::default() });
	/// let mut details = Vec::new();
	/// for position in geometry.positions.chunks(3) {
	/// 	details.extend_from_slice(&[if position[1] > 0.0 { 1.0 } else { 0.5 }, 1.0, 0.0, 0.0]);
	/// }
	/// builder.write_vertex_details(first_vertex, &details);
	/// assert_eq!(builder.read_arrays().vertex_data[11], 1.0);
	/// ```
	//==============================================================================
	pub fn write_vertex_details(&mut self, first_vertex: usize, details: &[f64]) {
		let vertex_count = details.len() / 4;
		if !details.len().is_multiple_of(4) || first_vertex + vertex_count > self.get_vertex_count() {
			panic!("vertex details are out of range: {}, {}", first_vertex, details.len());
		}
		for (vertex_index, detail) in details.chunks(4).enumerate() {
			let offset = (first_vertex + vertex_index) * VERTEX_FLOAT_COUNT + 11;
			self.vertices[offset..offset + 4].copy_from_slice(detail);
		}
	}

	//==============================================================================
	/// 담은 몸 꼭짓점의 색 쓰기. (원본 writeVertexColors, first_vertex 부터 colors 의 3 개씩, 꼭짓점마다 다른 몸 색, 구워 둔 꼭짓점 그늘이나 그라데이션)
	/// - get_vertex_count 로 부위의 첫 꼭짓점을 읽어 두고 부위를 담은 뒤 그 자리에 쓴다.
	/// - 값은 add_triangles 의 color 와 같은 뜻이다. (바탕 텍스처에 곱하는 몸 색, 0 ~ 1)
	///
	/// # 인자
	/// - `first_vertex`: 쓸 첫 꼭짓점 번호. (get_vertex_count 로 읽은 값)
	/// - `colors`: 꼭짓점마다 [r, g, b] 셋씩 이은 값.
	///
	/// # Panics
	/// colors 의 길이가 3 의 배수가 아니거나 자리가 담은 꼭짓점 밖이면 패닉한다. (원본은 던진다)
	///
	/// # 예제
	/// 구의 아래쪽 꼭짓점만 어둡게 (세로 그라데이션)
	/// ```rust
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions};
	///
	/// let mut builder = MeshBuilder::new();
	/// let geometry = create_sphere_geometry(0.5, 16, 8, std::f64::consts::PI);
	/// let first_vertex = builder.get_vertex_count();
	/// builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions::default());
	/// let mut colors = Vec::new();
	/// for position in geometry.positions.chunks(3) {
	/// 	let shade = 0.5 + position[1];
	/// 	colors.extend_from_slice(&[shade, shade, shade]);
	/// }
	/// builder.write_vertex_colors(first_vertex, &colors);
	/// assert_eq!(builder.read_arrays().vertex_data[6], (0.5 + geometry.positions[1]) as f32);
	/// ```
	//==============================================================================
	pub fn write_vertex_colors(&mut self, first_vertex: usize, colors: &[f64]) {
		let vertex_count = colors.len() / 3;
		if !colors.len().is_multiple_of(3) || first_vertex + vertex_count > self.get_vertex_count() {
			panic!("vertex colors are out of range: {}, {}", first_vertex, colors.len());
		}
		for (vertex_index, color) in colors.chunks(3).enumerate() {
			let offset = (first_vertex + vertex_index) * VERTEX_FLOAT_COUNT + 6;
			self.vertices[offset..offset + 3].copy_from_slice(color);
		}
	}

	//==============================================================================
	/// 지금까지 담은 바깥선 껍데기의 꼭짓점 수. (add_triangle_shell, add_outline_triangles 앞에 읽어 add_outline_morph_targets 의 first_outline_vertex 로 준다)
	///
	/// # 돌려줌
	/// 바깥선 껍데기의 꼭짓점 수. (outline_vertex_data 의 길이 / 3)
	///
	/// # 예제
	/// 껍데기를 담기 전과 뒤의 꼭짓점 수
	/// ```rust
	/// use std::f64::consts::PI;
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions};
	///
	/// let mut builder = MeshBuilder::new();
	/// let first_outline_vertex = builder.get_outline_vertex_count();
	/// builder.add_part(&create_sphere_geometry(0.5, 12, 8, PI), &Matrix4::create_identity(), "#f0e0d0", ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() });
	/// assert_eq!(builder.get_outline_vertex_count() - first_outline_vertex, builder.get_vertex_count());
	/// ```
	//==============================================================================
	pub fn get_outline_vertex_count(&self) -> usize {
		self.outline_positions.len() / 3
	}

	//==============================================================================
	/// 지금까지 담은 바깥선 껍데기의 점 수. (다음에 담을 점의 번호)
	//==============================================================================
	fn get_outline_point_count(&self) -> u32 {
		(self.outline_positions.len() / 3) as u32
	}

	//==============================================================================
	/// 부품 하나 더하기. (도형에 행렬을 곱해 담고, 바깥선이면 점마다 민 껍데기도 담는다)
	///
	/// # 인자
	/// - `geometry`: 도형. (uvs 와 uvs1 은 비어도 된다)
	/// - `matrix`: 도형에 곱할 자리, 돌림, 크기 행렬.
	/// - `color_text`: "#rrggbb"
	/// - `options`: 빛남, 빛을 받지 않음, 바깥선 여부와 굵기, 구면 노멀 중심과 몫. (ToonPartOptions::default() 면 바깥선 있음, 구면 노멀 없음)
	///   sphere_normal_center 는 도형 좌표다. (행렬을 곱하기 전) 짓는 때 행렬로 옮겨, 곱한 뒤의 꼭짓점 자리와 노멀로 blend_sphere_normals 를 셈한다.
	///   sphere_normal_blend(0 ~ 1, 기본 0)가 0 보다 크면 그 부위의 꼭짓점 노멀만 구 노멀 쪽으로 섞는다. (툰 얼굴과 머리카락의 그늘을 구 하나의 경계처럼 매끈하게)
	///   감기 맞추기와 바깥선 껍데기는 원래 노멀로 짓는다. (모양은 그대로, 빛 셈의 노멀만 바뀜) 주지 않거나 0 이면 지은 배열이 바이트까지 그대로다.
	/// - 부위마다 다른 텍스처를 주려면 add_part 앞뒤로 get_index_count 를 읽어 그 부위의 몸 번호 자리(시작, 개수)를 적고,
	///   draw_mesh 의 ToonDrawOptions 에 index_start, index_count 와 base_color_texture 를 주어 그 자리만 그린다. (이름을 붙여 두려면 add_material_range)
	///
	/// # 예제
	/// 기둥과 고리 부위에 다른 바탕 텍스처 주기
	/// ```rust,no_run
	/// use std::f64::consts::PI;
	/// use vanilla::{create_cylinder_geometry, create_torus_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_textured_parts(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	let pillar_start = builder.get_index_count();
	/// 	builder.add_part(&create_cylinder_geometry(0.3, 0.3, 1.2, 24), &Matrix4::create_translation(0.0, 0.6, 0.0), "#ffffff", ToonPartOptions::default());
	/// 	let pillar_count = builder.get_index_count() - pillar_start;
	/// 	let ring_start = builder.get_index_count();
	/// 	builder.add_part(&create_torus_geometry(0.45, 0.06, 12, 32, PI * 2.0), &Matrix4::create_translation(0.0, 1.0, 0.0), "#ffffff", ToonPartOptions::default());
	/// 	let ring_count = builder.get_index_count() - ring_start;
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let stone_texture = renderer.create_texture(gl, 2, 2, &[200, 190, 170, 255, 120, 110, 100, 255, 120, 110, 100, 255, 200, 190, 170, 255], ToonTextureOptions { is_mipmapped: false, is_filtered: false, ..ToonTextureOptions::default() })?;
	/// 	let gold_texture = renderer.create_texture(gl, 2, 1, &[255, 220, 120, 255, 200, 150, 40, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.2, 3.0), Vector3::create(0.0, 0.7, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { index_start: pillar_start, index_count: pillar_count, base_color_texture: Some(stone_texture), uv_transform: [0.0, 0.0, 4.0, 2.0], ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { index_start: ring_start, index_count: ring_count, base_color_texture: Some(gold_texture), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, stone_texture);
	/// 	renderer.delete_texture(gl, gold_texture);
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_part(&mut self, geometry: &ToonGeometry, matrix: &Matrix4, color_text: &str, options: ToonPartOptions) {
		self.add_part_with_outline_depth_offsets(geometry, matrix, color_text, options, None);
	}

	//==============================================================================
	/// 부위 하나 더하기에 바깥선 깊이 밀기 주기. (원본 addPart 의 options.outlineDepthOffsets, 그 밖은 add_part 와 같다)
	/// - 바깥선 껍데기는 부품 색과 도형의 UV 를 껍데기 점마다 베낀다. (read_arrays 의 outline_color_data, outline_uv_data, 툰 렌더러의 outline_base_color_blend, outline_width_texture, outline_color_texture 가 읽는다, add_part 도 같다)
	/// - outline_depth_offsets 는 꼭짓점마다 하나씩 껍데기를 카메라에서 먼 쪽으로 밀 월드 길이다. (read_arrays 의 outline_depth_data, 툰 렌더러가 outline_vertex_depth_scale 을 곱해 outline_offset_z 에 더한다)
	///   안쪽 선을 몸 뒤로 묻어 바깥 윤곽만 남기는 꼭짓점 깊이 밀기다. (CEDEC 2024, lilToon 의 Z Bias) 도형 꼭짓점 수보다 짧거나 None 이면 담지 않는다.
	///
	/// # 인자
	/// - `geometry`: 도형. (uvs 와 uvs1 은 비어도 된다)
	/// - `matrix`: 도형에 곱할 자리, 돌림, 크기 행렬.
	/// - `color_text`: "#rrggbb"
	/// - `options`: add_part 와 같다.
	/// - `outline_depth_offsets`: 꼭짓점마다 바깥선 깊이 밀기. (월드 길이, 없으면 None)
	///
	/// # 예제
	/// 아래쪽 꼭짓점의 바깥선만 깊이로 민 구 짓기
	/// ```rust
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions};
	///
	/// let geometry = create_sphere_geometry(0.5, 16, 12, std::f64::consts::PI);
	/// let depth_offsets: Vec<f64> = geometry.positions.chunks(3).map(|point| if point[1] < 0.0 { 0.2 } else { 0.0 }).collect();
	/// let mut builder = MeshBuilder::new();
	/// builder.add_part_with_outline_depth_offsets(&geometry, &Matrix4::create_identity(), "#d08060", ToonPartOptions::default(), Some(&depth_offsets));
	/// let arrays = builder.read_arrays();
	/// assert_eq!(arrays.outline_depth_data.len(), depth_offsets.len());
	/// assert_eq!(arrays.outline_color_data.len(), depth_offsets.len() * 3);
	/// ```
	//==============================================================================
	pub fn add_part_with_outline_depth_offsets(&mut self, geometry: &ToonGeometry, matrix: &Matrix4, color_text: &str, options: ToonPartOptions, outline_depth_offsets: Option<&[f64]>) {
		let color = read_color_values(color_text);
		let unlit = if options.is_unlit { 1.0 } else { 0.0 };
		let (world_positions, world_normals) = transform_points(&geometry.positions, &geometry.normals, matrix);
		let start_index = self.get_vertex_count() as u32;
		for point_index in (0..world_positions.len()).step_by(3) {
			self.vertices.extend_from_slice(&world_positions[point_index..point_index + 3]);
			self.vertices.extend_from_slice(&world_normals[point_index..point_index + 3]);
			self.vertices.extend_from_slice(&[color[0], color[1], color[2], options.glow, unlit, options.detail[0], options.detail[1], options.detail[2], options.detail[3]]);
		}
		// 구면 노멀. (몫을 준 부위만, 담은 꼭짓점의 노멀 칸만 바꾼다, 감기와 바깥선은 원래 노멀 world_normals 로 짓는다)
		if options.sphere_normal_blend > 0.0 {
			let sphere_normal_center = options.sphere_normal_center;
			let world_center = matrix.transform_point(sphere_normal_center[0], sphere_normal_center[1], sphere_normal_center[2]);
			let blended_normals = blend_sphere_normals(&world_positions, Some(&world_normals), [world_center.x, world_center.y, world_center.z], options.sphere_normal_blend);
			for (vertex_index, blended_normal) in blended_normals.chunks(3).enumerate() {
				let vertex_offset = (start_index as usize + vertex_index) * VERTEX_FLOAT_COUNT;
				self.vertices[vertex_offset + 3] = blended_normal[0] as f64;
				self.vertices[vertex_offset + 4] = blended_normal[1] as f64;
				self.vertices[vertex_offset + 5] = blended_normal[2] as f64;
			}
		}
		let point_count = world_positions.len() / 3;
		self.push_uv_values(if geometry.uvs.len() >= point_count * 2 { Some(&geometry.uvs) } else { None }, point_count);
		self.push_uv1_values(if geometry.uvs1.len() >= point_count * 2 { Some(&geometry.uvs1) } else { None }, point_count);
		let flips = MeshBuilder::read_triangle_flips(&geometry.indices, &world_positions, &world_normals);
		MeshBuilder::push_triangles(&mut self.indices, &geometry.indices, Some(&flips), start_index);
		if !options.has_outline {
			return;
		}
		self.push_outline_shell(&world_positions, &world_normals, &geometry.indices, Some(&flips), options.outline_width);
		let outline_depth_offsets = outline_depth_offsets.filter(|outline_depth_offsets| outline_depth_offsets.len() >= point_count);
		self.push_outline_vertex_values(Some(&color), if geometry.uvs.len() >= point_count * 2 { Some(&geometry.uvs) } else { None }, outline_depth_offsets, point_count);
	}

	//==============================================================================
	/// 네모 면 하나 더하기. (블록 지형과 바닥 같은 면, 네 점은 둘레 차례, 바깥선 없음)
	///
	/// # 인자
	/// - `corners`: 네 점 [x, y, z]
	/// - `normal`: [x, y, z]
	/// - `color`: [r, g, b] sRGB.
	/// - `pattern`: 무늬 번호. (뜻은 셰이더가 정함, 0 이면 없음)
	/// - `pattern_color`: [r, g, b] 무늬 색. (없으면 None)
	/// - `is_unlit`: 빛을 받지 않음.
	//==============================================================================
	pub fn add_quad(&mut self, corners: [[f64; 3]; 4], normal: [f64; 3], color: [f64; 3], pattern: f64, pattern_color: Option<[f64; 3]>, is_unlit: bool) {
		let start_index = self.get_vertex_count() as u32;
		let pattern_color = pattern_color.unwrap_or([0.0; 3]);
		let unlit = if is_unlit { 1.0 } else { 0.0 };
		for corner in corners {
			self.vertices.extend_from_slice(&[corner[0], corner[1], corner[2], normal[0], normal[1], normal[2], color[0], color[1], color[2], 0.0, unlit, pattern, pattern_color[0], pattern_color[1], pattern_color[2]]);
		}
		self.push_uv_values(None, 4);
		self.push_uv1_values(None, 4);
		// 첫 삼각형의 면 노멀이 주어진 노멀과 반대면 감기를 뒤집는다.
		let is_flipped = dot(read_face_normal(corners[0], corners[1], corners[2]), normal) < 0.0;
		MeshBuilder::push_quad_indices(&mut self.indices, start_index, is_flipped);
	}

	//==============================================================================
	/// 네모 면 하나의 삼각형 둘 담기. (뒤집으면 감기를 거꾸로)
	//==============================================================================
	fn push_quad_indices(target: &mut Vec<u32>, start_index: u32, is_flipped: bool) {
		if is_flipped {
			target.extend_from_slice(&[start_index, start_index + 2, start_index + 1, start_index, start_index + 3, start_index + 2]);
		}
		else {
			target.extend_from_slice(&[start_index, start_index + 1, start_index + 2, start_index, start_index + 2, start_index + 3]);
		}
	}

	//==============================================================================
	/// 네모 면들의 바깥선 껍데기 담기. (면으로 지은 지형 덩어리처럼)
	/// - 같은 자리의 꼭짓점마다 서로 다른 면 법선을 한 번씩 더해 정규화하고, 그쪽으로 굵기만큼 민다.
	///
	/// # 인자
	/// - `quads`: 네모 면들. (네 점과 바깥쪽 노멀)
	/// - `outline_width`: 껍데기 굵기. (꼭짓점 좌표 길이)
	//==============================================================================
	pub fn add_quad_shell(&mut self, quads: &[ToonQuad], outline_width: f64) {
		let mut point_normals: HashMap<(i64, i64, i64), (Vec<(i64, i64, i64)>, [f64; 3])> = HashMap::new();
		for quad in quads {
			let normal_key = read_normal_key(quad.normal);
			for corner in quad.corners {
				let entry = point_normals.entry(read_point_key(corner)).or_insert_with(|| (Vec::new(), [0.0; 3]));
				if entry.0.contains(&normal_key) {
					continue;
				}
				entry.0.push(normal_key);
				entry.1[0] += quad.normal[0];
				entry.1[1] += quad.normal[1];
				entry.1[2] += quad.normal[2];
			}
		}
		for quad in quads {
			let start_index = self.get_outline_point_count();
			for corner in quad.corners {
				let sum = point_normals.get(&read_point_key(corner)).map(|entry| entry.1).unwrap_or([0.0; 3]);
				let sum_length = dot(sum, sum).sqrt();
				let scale = if sum_length > 0.0 { outline_width / sum_length } else { 0.0 };
				self.outline_positions.extend_from_slice(&[corner[0] + sum[0] * scale, corner[1] + sum[1] * scale, corner[2] + sum[2] * scale]);
				self.outline_base_positions.extend_from_slice(&corner);
			}
			self.push_outline_vertex_values(None, None, None, quad.corners.len());
			let is_flipped = dot(read_face_normal(quad.corners[0], quad.corners[1], quad.corners[2]), quad.normal) < 0.0;
			MeshBuilder::push_quad_indices(&mut self.outline_indices, start_index, is_flipped);
		}
	}

	//==============================================================================
	/// 받은 모형의 삼각형 담기. (GLB 의 프리미티브 하나, 감기는 그대로)
	///
	/// # 인자
	/// - `positions`: 꼭짓점마다 [x, y, z].
	/// - `normals`: 꼭짓점마다 [x, y, z] 노멀.
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋.
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `color`: [r, g, b] sRGB.
	/// - `glow`: 빛남의 세기. (바탕색에 곱해 더함, 0 이면 없음)
	/// - `is_unlit`: 빛을 받지 않음.
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷.
	//==============================================================================
	pub fn add_triangles(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], matrix: &Matrix4, color: [f64; 3], glow: f64, is_unlit: bool, joints: Option<&[f64]>, weights: Option<&[f64]>) {
		self.add_triangles_with_uvs(positions, normals, indices, matrix, color, glow, is_unlit, joints, weights, None, None);
	}

	//==============================================================================
	/// 받은 모형의 삼각형을 텍스처 좌표와 함께 담기. (uvs, uvs1 은 꼭짓점마다 둘, 원본 addTriangles 의 마지막 두 선택 인자)
	///
	/// # 인자
	/// - `positions`: 꼭짓점마다 [x, y, z].
	/// - `normals`: 꼭짓점마다 [x, y, z] 노멀.
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋.
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `color`: [r, g, b] sRGB.
	/// - `glow`: 빛남의 세기. (바탕색에 곱해 더함, 0 이면 없음)
	/// - `is_unlit`: 빛을 받지 않음.
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷.
	/// - `uvs`: 꼭짓점마다 텍스처 좌표 둘. (없으면 None)
	/// - `uvs1`: 꼭짓점마다 2 번 텍스처 좌표 둘. (없으면 None)
	//==============================================================================
	pub fn add_triangles_with_uvs(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], matrix: &Matrix4, color: [f64; 3], glow: f64, is_unlit: bool, joints: Option<&[f64]>, weights: Option<&[f64]>, uvs: Option<&[f64]>, uvs1: Option<&[f64]>) {
		let unlit = if is_unlit { 1.0 } else { 0.0 };
		let start_index = self.get_vertex_count() as u32;
		let (world_positions, world_normals) = transform_points(positions, normals, matrix);
		for point_index in (0..world_positions.len()).step_by(3) {
			self.vertices.extend_from_slice(&world_positions[point_index..point_index + 3]);
			self.vertices.extend_from_slice(&world_normals[point_index..point_index + 3]);
			self.vertices.extend_from_slice(&[color[0], color[1], color[2], glow, unlit, 0.0, 0.0, 0.0, 0.0]);
		}
		self.push_uv_values(uvs, positions.len() / 3);
		self.push_uv1_values(uvs1, positions.len() / 3);
		self.indices.extend(indices.iter().map(|index| start_index + index));
		MeshBuilder::push_skin_values(&mut self.skin_values, joints, weights, positions.len() / 3, start_index as usize);
	}

	//==============================================================================
	/// 방금 담은 꼭짓점들의 텍스처 좌표 담기. (uvs 가 None 이면 UV 가 이미 있을 때만 0 으로 채운다, 앞 꼭짓점의 빈자리도 0 으로)
	//==============================================================================
	fn push_uv_values(&mut self, uvs: Option<&[f64]>, vertex_count: usize) {
		let start_vertex = self.vertices.len() / VERTEX_FLOAT_COUNT - vertex_count;
		MeshBuilder::push_uv_target(&mut self.uv_values, uvs, vertex_count, start_vertex);
	}

	//==============================================================================
	/// 방금 담은 꼭짓점들의 2 번 텍스처 좌표 담기. (push_uv_values 와 같은 꼴)
	//==============================================================================
	fn push_uv1_values(&mut self, uvs1: Option<&[f64]>, vertex_count: usize) {
		let start_vertex = self.vertices.len() / VERTEX_FLOAT_COUNT - vertex_count;
		MeshBuilder::push_uv_target(&mut self.uv1_values, uvs1, vertex_count, start_vertex);
	}

	//==============================================================================
	/// 텍스처 좌표 칸에 담기. (값이 None 이고 칸이 비면 아무것도 하지 않는다, 앞 꼭짓점의 빈자리는 0)
	//==============================================================================
	fn push_uv_target(target: &mut Vec<f64>, uvs: Option<&[f64]>, vertex_count: usize, start_vertex: usize) {
		if uvs.is_none() && target.is_empty() {
			return;
		}
		target.resize(target.len().max(start_vertex * 2), 0.0);
		for value_index in 0..vertex_count * 2 {
			let value = uvs.and_then(|uvs| uvs.get(value_index)).copied().unwrap_or(0.0);
			target.push(value);
		}
	}

	//==============================================================================
	/// 모프 타깃 하나 찾기. (이름이 같은 것의 자리, 없으면 기본 가중치와 함께 더한다)
	//==============================================================================
	fn read_morph_target(&mut self, target_name: &str, weight: f64) -> usize {
		if let Some(target_index) = self.morph_targets.iter().position(|morph_target| morph_target.name == target_name) {
			return target_index;
		}
		self.morph_targets.push(ToonMorphTargetEntry { name: String::from(target_name), weight, chunks: Vec::new(), outline_chunks: Vec::new() });
		self.morph_targets.len() - 1
	}

	//==============================================================================
	/// 방금 담은 몸 꼭짓점들의 모프 타깃(블렌드 셰이프) 담기. (glTF morph targets 의 위치와 노멀 델타, ToonRenderer 가 그리기 꼴의 morph_weights 로 건다)
	/// - 델타는 add_triangles 에 준 positions 와 같은 차례, 같은 좌표다. matrix 는 그 add_triangles 의 행렬을 준다. (위치 델타는 왼쪽 위 3x3, 노멀 델타는 노멀 행렬로 옮긴다)
	/// - 이름이 같은 타깃은 한 타깃으로 모은다. (여러 프리미티브와 부품이 한 이름을 나눠 가진다, 유니티의 블렌드 셰이프 이름과 엔진 SkinnedModel::set_morph_weight 처럼 이름 하나가 모두를 움직인다)
	///   타깃 차례는 처음 담은 차례다. 기본 가중치(GLB 의 mesh.weights)는 그 이름을 처음 담을 때의 값이다.
	/// - 바깥선 껍데기도 같이 움직이려면 그 껍데기 꼭짓점에 add_outline_morph_targets 를 부른다. (read_glb_arrays 는 둘 다 부른다)
	///
	/// # 인자
	/// - `first_vertex`: 델타의 첫 꼭짓점 번호. (add_triangles 앞에 읽은 get_vertex_count)
	/// - `morph_targets`: 타깃마다 이름, 위치 델타, 노멀 델타. (델타는 꼭짓점마다 x, y, z, normal_deltas 는 없으면 None)
	/// - `matrix`: 그 꼭짓점을 담을 때 곱한 행렬.
	/// - `morph_weights`: 타깃마다의 기본 가중치. (morph_targets 와 같은 차례, None 이거나 모자라면 0, 원본 기본 null)
	///
	/// # 돌려줌
	/// 담았으면 Ok. 델타의 자리가 몸 꼭짓점을 넘거나 위치 델타 수가 3 의 배수가 아니거나 노멀 델타 수가 위치 델타 수와 다르면 Err. (원본은 던진다, 앞의 타깃은 이미 담겼다)
	///
	/// # 예제
	/// 구의 윗반만 부풀리는 타깃을 담기
	/// ```rust
	/// use std::f64::consts::PI;
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, MorphTarget};
	///
	/// let mut builder = MeshBuilder::new();
	/// let sphere = create_sphere_geometry(0.5, 16, 12, PI);
	/// let matrix = Matrix4::create_translation(0.0, 1.0, 0.0);
	/// let first_vertex = builder.get_vertex_count();
	/// builder.add_triangles(&sphere.positions, &sphere.normals, &sphere.indices, &matrix, [0.9, 0.8, 0.7], 0.0, false, None, None);
	/// let mut position_deltas = vec![0.0; sphere.positions.len()];
	/// for point_index in (0..position_deltas.len()).step_by(3) {
	/// 	let upper = sphere.positions[point_index + 1].max(0.0);
	/// 	for axis in 0..3 {
	/// 		position_deltas[point_index + axis] = sphere.normals[point_index + axis] * upper * 0.2;
	/// 	}
	/// }
	/// builder.add_morph_targets(first_vertex, &[MorphTarget { name: String::from("puff"), position_deltas, normal_deltas: None }], &matrix, Some(&[0.25])).unwrap();
	/// let arrays = builder.read_arrays();
	/// assert_eq!(arrays.morph_targets.len(), 1);
	/// assert_eq!(arrays.morph_targets[0].name, "puff");
	/// assert_eq!(arrays.morph_weights[0], 0.25);
	/// ```
	//==============================================================================
	pub fn add_morph_targets(&mut self, first_vertex: usize, morph_targets: &[MorphTarget], matrix: &Matrix4, morph_weights: Option<&[f64]>) -> Result<(), String> {
		let elements = matrix.read_elements();
		let normal_matrix = read_normal_matrix(&elements);
		let vertex_count = self.get_vertex_count();
		for (target_index, morph_target) in morph_targets.iter().enumerate() {
			let delta_vertex_count = morph_target.position_deltas.len() / 3;
			if !morph_target.position_deltas.len().is_multiple_of(3) || first_vertex + delta_vertex_count > vertex_count {
				return Err(format!("모프 타깃 {} 의 자리가 맞지 않습니다: {} 번부터 위치 델타 {} 개 (몸 꼭짓점 {} 개)", morph_target.name, first_vertex, morph_target.position_deltas.len(), vertex_count));
			}
			if let Some(normal_deltas) = morph_target.normal_deltas.as_ref() {
				if normal_deltas.len() != morph_target.position_deltas.len() {
					return Err(format!("모프 타깃 {} 의 노멀 델타 수 {} 가 위치 델타 수 {} 와 다릅니다.", morph_target.name, normal_deltas.len(), morph_target.position_deltas.len()));
				}
			}
			let weight = morph_weights.and_then(|morph_weights| morph_weights.get(target_index)).copied().unwrap_or(0.0);
			let entry_index = self.read_morph_target(&morph_target.name, weight);
			let position_deltas = transform_position_deltas(&morph_target.position_deltas, &elements);
			let normal_deltas = morph_target.normal_deltas.as_ref().map(|normal_deltas| transform_normal_deltas(normal_deltas, &normal_matrix));
			self.morph_targets[entry_index].chunks.push((first_vertex, position_deltas, normal_deltas));
		}
		Ok(())
	}

	//==============================================================================
	/// 방금 담은 바깥선 껍데기 꼭짓점들의 모프 타깃 담기. (위치 델타만, 껍데기의 바탕 자리를 옮기고 미는 쪽은 지은 그대로)
	/// - 델타는 add_triangle_shell 이나 add_outline_triangles 에 준 positions 와 같은 차례, 같은 좌표다. matrix 는 그 행렬을 준다.
	/// - 이름은 add_morph_targets 와 같은 타깃으로 모인다. (몸과 같은 가중치로 움직인다)
	///
	/// # 인자
	/// - `first_outline_vertex`: 델타의 첫 껍데기 꼭짓점 번호. (껍데기를 담기 앞에 읽은 get_outline_vertex_count)
	/// - `morph_targets`: 타깃마다 이름과 위치 델타. (델타는 꼭짓점마다 x, y, z, 노멀 델타는 읽지 않는다)
	/// - `matrix`: 그 껍데기를 담을 때 곱한 행렬.
	///
	/// # 돌려줌
	/// 담았으면 Ok. 델타의 자리가 껍데기 꼭짓점을 넘거나 위치 델타 수가 3 의 배수가 아니면 Err. (원본은 던진다)
	///
	/// # 예제
	/// 몸과 껍데기에 같은 타깃을 담기
	/// ```rust
	/// use std::f64::consts::PI;
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, MorphTarget};
	///
	/// let mut builder = MeshBuilder::new();
	/// let sphere = create_sphere_geometry(0.5, 16, 12, PI);
	/// let matrix = Matrix4::create_identity();
	/// let mut position_deltas = vec![0.0; sphere.positions.len()];
	/// for point_index in (1..position_deltas.len()).step_by(3) {
	/// 	position_deltas[point_index] = 0.3;
	/// }
	/// let lift = MorphTarget { name: String::from("lift"), position_deltas, normal_deltas: None };
	/// let first_vertex = builder.get_vertex_count();
	/// builder.add_triangles(&sphere.positions, &sphere.normals, &sphere.indices, &matrix, [0.9, 0.8, 0.7], 0.0, false, None, None);
	/// builder.add_morph_targets(first_vertex, std::slice::from_ref(&lift), &matrix, None).unwrap();
	/// let first_outline_vertex = builder.get_outline_vertex_count();
	/// builder.add_triangle_shell(&sphere.positions, &sphere.normals, &sphere.indices, &matrix, 0.02, None, None);
	/// builder.add_outline_morph_targets(first_outline_vertex, &[lift], &matrix).unwrap();
	/// let arrays = builder.read_arrays();
	/// assert_eq!(arrays.outline_morph_targets.len(), 1);
	/// assert_eq!(arrays.outline_morph_vertex_range.1, sphere.positions.len() / 3);
	/// ```
	//==============================================================================
	pub fn add_outline_morph_targets(&mut self, first_outline_vertex: usize, morph_targets: &[MorphTarget], matrix: &Matrix4) -> Result<(), String> {
		let elements = matrix.read_elements();
		let outline_vertex_count = self.get_outline_vertex_count();
		for morph_target in morph_targets {
			let delta_vertex_count = morph_target.position_deltas.len() / 3;
			if !morph_target.position_deltas.len().is_multiple_of(3) || first_outline_vertex + delta_vertex_count > outline_vertex_count {
				return Err(format!("모프 타깃 {} 의 껍데기 자리가 맞지 않습니다: {} 번부터 위치 델타 {} 개 (껍데기 꼭짓점 {} 개)", morph_target.name, first_outline_vertex, morph_target.position_deltas.len(), outline_vertex_count));
			}
			let entry_index = self.read_morph_target(&morph_target.name, 0.0);
			let position_deltas = transform_position_deltas(&morph_target.position_deltas, &elements);
			self.morph_targets[entry_index].outline_chunks.push((first_outline_vertex, position_deltas));
		}
		Ok(())
	}

	//==============================================================================
	/// 다 지은 모프 타깃 배열. ((morph_targets, morph_weights, morph_vertex_range, outline_morph_targets, outline_morph_vertex_range), read_arrays 가 쓴다)
	/// - 몸과 껍데기마다 델타가 든 꼭짓점 범위 하나에 촘촘한 델타를 담는다. (범위 밖은 모프가 없다, 겹쳐 담은 델타는 더한다, 원본 Float32Array 칸 += 처럼 더할 때마다 32 비트 실수로 줄인다)
	/// - 껍데기 타깃은 몸 타깃과 같은 차례다. (껍데기 델타가 없는 타깃은 0)
	//==============================================================================
	#[allow(clippy::type_complexity)]
	fn read_morph_arrays(&self) -> (Vec<MorphTarget>, Vec<f32>, (usize, usize), Vec<MorphTarget>, (usize, usize)) {
		let read_range = |ranges: &mut dyn Iterator<Item = (usize, usize)>| -> (usize, usize) {
			let mut first = usize::MAX;
			let mut end = 0;
			for (first_vertex, vertex_count) in ranges {
				first = first.min(first_vertex);
				end = end.max(first_vertex + vertex_count);
			}
			if first < end { (first, end - first) } else { (0, 0) }
		};
		let morph_vertex_range = read_range(&mut self.morph_targets.iter().flat_map(|morph_target| morph_target.chunks.iter().map(|(first_vertex, position_deltas, _)| (*first_vertex, position_deltas.len() / 3))));
		let outline_morph_vertex_range = read_range(&mut self.morph_targets.iter().flat_map(|morph_target| morph_target.outline_chunks.iter().map(|(first_vertex, position_deltas)| (*first_vertex, position_deltas.len() / 3))));
		let add_deltas = |target: &mut [f32], deltas: &[f64], offset: usize| {
			for (index, delta) in deltas.iter().enumerate() {
				target[offset + index] = (target[offset + index] as f64 + delta) as f32;
			}
		};
		let to_values = |values: Vec<f32>| -> Vec<f64> { values.into_iter().map(|value| value as f64).collect() };
		let mut morph_targets = Vec::with_capacity(self.morph_targets.len());
		let mut morph_weights = Vec::with_capacity(self.morph_targets.len());
		let mut outline_morph_targets = Vec::new();
		for morph_target in self.morph_targets.iter() {
			morph_weights.push(morph_target.weight as f32);
			let mut position_deltas = vec![0.0f32; morph_vertex_range.1 * 3];
			let has_normal_deltas = morph_target.chunks.iter().any(|(_, _, normal_deltas)| normal_deltas.is_some());
			let mut normal_deltas = if has_normal_deltas { Some(vec![0.0f32; morph_vertex_range.1 * 3]) } else { None };
			for (first_vertex, chunk_position_deltas, chunk_normal_deltas) in morph_target.chunks.iter() {
				let offset = (first_vertex - morph_vertex_range.0) * 3;
				add_deltas(&mut position_deltas, chunk_position_deltas, offset);
				if let (Some(normal_deltas), Some(chunk_normal_deltas)) = (normal_deltas.as_mut(), chunk_normal_deltas.as_ref()) {
					add_deltas(normal_deltas, chunk_normal_deltas, offset);
				}
			}
			morph_targets.push(MorphTarget { name: morph_target.name.clone(), position_deltas: to_values(position_deltas), normal_deltas: normal_deltas.map(to_values) });
			if outline_morph_vertex_range.1 > 0 {
				let mut outline_position_deltas = vec![0.0f32; outline_morph_vertex_range.1 * 3];
				for (first_vertex, chunk_position_deltas) in morph_target.outline_chunks.iter() {
					add_deltas(&mut outline_position_deltas, chunk_position_deltas, (first_vertex - outline_morph_vertex_range.0) * 3);
				}
				outline_morph_targets.push(MorphTarget { name: morph_target.name.clone(), position_deltas: to_values(outline_position_deltas), normal_deltas: None });
			}
		}
		(morph_targets, morph_weights, morph_vertex_range, outline_morph_targets, outline_morph_vertex_range)
	}

	//==============================================================================
	/// 재질 범위 담기. (몸의 꼭짓점 번호 자리, GLB 읽기가 프리미티브마다 담는다)
	///
	/// # 인자
	/// - `material_range`: 몸의 꼭짓점 번호 자리. (read_arrays 의 material_ranges 에 복사해 담긴다)
	//==============================================================================
	pub fn add_material_range(&mut self, material_range: ToonMaterialRange) {
		self.material_ranges.push(material_range);
	}

	//==============================================================================
	/// 받은 모형의 바깥선 껍데기 담기. (이미 부풀린 것, 감기는 그대로)
	///
	/// # 인자
	/// - `positions`: 이미 부풀린 껍데기의 꼭짓점마다 [x, y, z].
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋. (감기는 그대로 담는다)
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷. (없으면 None)
	//==============================================================================
	pub fn add_outline_triangles(&mut self, positions: &[f64], indices: &[u32], matrix: &Matrix4, joints: Option<&[f64]>, weights: Option<&[f64]>) {
		let start_index = self.get_outline_point_count();
		for point_index in (0..positions.len()).step_by(3) {
			let transformed_point = matrix.transform_point(positions[point_index], positions[point_index + 1], positions[point_index + 2]);
			self.outline_positions.extend_from_slice(&[transformed_point.x, transformed_point.y, transformed_point.z]);
			self.outline_base_positions.extend_from_slice(&[transformed_point.x, transformed_point.y, transformed_point.z]);
		}
		self.outline_indices.extend(indices.iter().map(|index| start_index + index));
		MeshBuilder::push_skin_values(&mut self.outline_skin_values, joints, weights, positions.len() / 3, start_index as usize);
		self.push_outline_vertex_values(None, None, None, positions.len() / 3);
	}

	//==============================================================================
	/// 받은 모형의 몸으로 바깥선 껍데기 짓기. (add_part 의 바깥선과 같은 셈, 감기는 그대로, 뼈대 번호와 무게는 몸의 것 그대로)
	/// - 여러 프리미티브를 이어 붙여 한 번에 넘기면 프리미티브 사이의 같은 자리 점도 함께 민다.
	///
	/// # 인자
	/// - `positions`: 몸의 꼭짓점마다 [x, y, z].
	/// - `normals`: 몸의 꼭짓점마다 [x, y, z] 노멀.
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋.
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `outline_width`: 껍데기 굵기. (행렬을 곱한 뒤의 길이)
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷. (없으면 None)
	//==============================================================================
	pub fn add_triangle_shell(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], matrix: &Matrix4, outline_width: f64, joints: Option<&[f64]>, weights: Option<&[f64]>) {
		let (world_positions, world_normals) = transform_points(positions, normals, matrix);
		self.push_outline_shell(&world_positions, &world_normals, indices, None, outline_width);
		let start_index = self.get_outline_vertex_count() - positions.len() / 3;
		MeshBuilder::push_skin_values(&mut self.outline_skin_values, joints, weights, positions.len() / 3, start_index);
		self.push_outline_vertex_values(None, None, None, positions.len() / 3);
	}

	//==============================================================================
	/// 받은 모형의 몸으로 꼭짓점마다 굵기가 다른 바깥선 껍데기 짓기. (원본 addTriangleShell 의 widthScales 인자, add_triangle_shell 과 같은 셈에 점마다 미는 길이를 곱한다)
	/// - width_scales 를 주면 점마다 미는 길이에 곱한다. (꼭짓점마다 바깥선 굵기, lilToon 의 꼭짓점 색 A 를 굵기로 쓰는 것, 길티기어 Xrd 와 붕괴3rd 의 꼭짓점 색 바깥선)
	///   짓기 때 곱하니 셰이더 비용이 없다. 같은 자리의 점(이음매)에 다른 배를 주면 그 자리에서 껍데기가 갈라진다. GLB 는 ToonOutlineOptions 의 outline_width_from_vertex_color 로 COLOR_0 의 알파를 넘긴다.
	/// - width_scales 가 None 이면 add_triangle_shell 과 같다. 배가 모자란 뒤쪽 점은 1 이다.
	///
	/// # 인자
	/// - `positions`: 몸의 꼭짓점마다 [x, y, z].
	/// - `normals`: 몸의 꼭짓점마다 [x, y, z] 노멀.
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋.
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `outline_width`: 껍데기 굵기. (행렬을 곱한 뒤의 길이)
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷. (없으면 None)
	/// - `width_scales`: 꼭짓점마다 굵기 배 하나. (없으면 None, 모두 1)
	///
	/// # 예제
	/// 꼭짓점마다 굵기 배를 주어 위로 갈수록 가는 껍데기 짓기
	/// ```rust
	/// use vanilla::{create_faceted_chunk_geometry, Matrix4, MeshBuilder};
	///
	/// let mut builder = MeshBuilder::new();
	/// let body = create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1], [1.0, 0.8, 1.0]);
	/// let mut width_scales = Vec::new();
	/// for point_index in (1..body.positions.len()).step_by(3) {
	/// 	width_scales.push((0.5 - body.positions[point_index]).clamp(0.0, 1.0));
	/// }
	/// builder.add_triangles(&body.positions, &body.normals, &body.indices, &Matrix4::create_identity(), [0.6, 0.55, 0.5], 0.0, false, None, None);
	/// builder.add_triangle_shell_with_width_scales(&body.positions, &body.normals, &body.indices, &Matrix4::create_identity(), 0.03, None, None, Some(&width_scales));
	/// assert_eq!(builder.read_arrays().outline_vertex_data.len(), body.positions.len());
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn add_triangle_shell_with_width_scales(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], matrix: &Matrix4, outline_width: f64, joints: Option<&[f64]>, weights: Option<&[f64]>, width_scales: Option<&[f64]>) {
		self.add_triangle_shell_with_vertex_data(positions, normals, indices, matrix, outline_width, joints, weights, width_scales, None);
	}

	//==============================================================================
	/// 받은 모형의 몸으로 껍데기 점마다 색, UV, 깊이 밀기를 담은 바깥선 껍데기 짓기. (원본 addTriangleShell 의 widthScales, vertexData 인자, add_triangle_shell_with_width_scales 와 같은 셈)
	/// - vertex_data 를 주면 껍데기 점마다 몸의 색, UV, 깊이 밀기를 담는다. (툰 렌더러의 outline_base_color_blend, outline_width_texture, outline_color_texture, outline_vertex_depth_scale 이 읽는다, 주지 않으면 색은 흰색, UV 와 깊이 밀기는 0)
	///   GLB 는 read_glb_arrays 가 재질 색과 TEXCOORD_0 을, ToonOutlineOptions 의 outline_depth_from_vertex_color 를 주면 COLOR_0 의 그 채널 x outline_depth_scale 을 넘긴다.
	/// - vertex_data 와 width_scales 가 None 이면 add_triangle_shell 과 같다.
	///
	/// # 인자
	/// - `positions`: 몸의 꼭짓점마다 [x, y, z].
	/// - `normals`: 몸의 꼭짓점마다 [x, y, z] 노멀.
	/// - `indices`: 삼각형마다 꼭짓점 번호 셋.
	/// - `matrix`: 꼭짓점에 곱할 행렬.
	/// - `outline_width`: 껍데기 굵기. (행렬을 곱한 뒤의 길이)
	/// - `joints`: 꼭짓점마다 뼈대 번호 넷. (없으면 None)
	/// - `weights`: 꼭짓점마다 무게 넷. (없으면 None)
	/// - `width_scales`: 꼭짓점마다 굵기 배 하나. (없으면 None, 모두 1)
	/// - `vertex_data`: 껍데기 점마다 담을 색, UV, 깊이 밀기. (없으면 None, ToonOutlineVertexData)
	///
	/// # 예제
	/// 몸의 색을 베끼고 아래쪽 점만 깊이로 민 껍데기 짓기
	/// ```rust
	/// use vanilla::{create_faceted_chunk_geometry, Matrix4, MeshBuilder, ToonOutlineVertexData};
	///
	/// let mut builder = MeshBuilder::new();
	/// let body = create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1], [1.0, 0.8, 1.0]);
	/// let mut depth_offsets = Vec::new();
	/// for point_index in (1..body.positions.len()).step_by(3) {
	/// 	depth_offsets.push(if body.positions[point_index] < 0.0 { 0.05 } else { 0.0 });
	/// }
	/// builder.add_triangles(&body.positions, &body.normals, &body.indices, &Matrix4::create_identity(), [0.6, 0.55, 0.5], 0.0, false, None, None);
	/// builder.add_triangle_shell_with_vertex_data(&body.positions, &body.normals, &body.indices, &Matrix4::create_identity(), 0.03, None, None, None, Some(&ToonOutlineVertexData { colors: Some(&[0.6, 0.55, 0.5]), uvs: None, depth_offsets: Some(&depth_offsets) }));
	/// assert_eq!(builder.read_arrays().outline_depth_data.len(), body.positions.len() / 3);
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn add_triangle_shell_with_vertex_data(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], matrix: &Matrix4, outline_width: f64, joints: Option<&[f64]>, weights: Option<&[f64]>, width_scales: Option<&[f64]>, vertex_data: Option<&ToonOutlineVertexData>) {
		let vertex_count = positions.len() / 3;
		// 점마다의 값은 점 수만큼 있을 때만 쓴다. (모자라면 없는 것으로)
		fn read_values(values: Option<&[f64]>, vertex_count: usize, size: usize) -> Option<&[f64]> {
			values.filter(|values| values.len() >= vertex_count * size)
		}
		let colors = vertex_data.and_then(|vertex_data| vertex_data.colors).and_then(|colors| if colors.len() == 3 { Some(colors) } else { read_values(Some(colors), vertex_count, 3) });
		let uvs = read_values(vertex_data.and_then(|vertex_data| vertex_data.uvs), vertex_count, 2);
		let depth_offsets = read_values(vertex_data.and_then(|vertex_data| vertex_data.depth_offsets), vertex_count, 1);
		let Some(width_scales) = width_scales else {
			let (world_positions, world_normals) = transform_points(positions, normals, matrix);
			self.push_outline_shell(&world_positions, &world_normals, indices, None, outline_width);
			let start_index = self.get_outline_vertex_count() - vertex_count;
			MeshBuilder::push_skin_values(&mut self.outline_skin_values, joints, weights, vertex_count, start_index);
			self.push_outline_vertex_values(colors, uvs, depth_offsets, vertex_count);
			return;
		};
		let (world_positions, world_normals) = transform_points(positions, normals, matrix);
		let mut offsets = MeshBuilder::read_outline_offsets(&world_positions, &world_normals, outline_width);
		for point_index in (0..offsets.len()).step_by(3) {
			let width_scale = width_scales.get(point_index / 3).copied().unwrap_or(1.0);
			offsets[point_index] *= width_scale;
			offsets[point_index + 1] *= width_scale;
			offsets[point_index + 2] *= width_scale;
		}
		let start_index = self.get_outline_point_count();
		for point_index in (0..world_positions.len()).step_by(3) {
			self.outline_positions.extend_from_slice(&[world_positions[point_index] + offsets[point_index], world_positions[point_index + 1] + offsets[point_index + 1], world_positions[point_index + 2] + offsets[point_index + 2]]);
			self.outline_base_positions.extend_from_slice(&world_positions[point_index..point_index + 3]);
		}
		MeshBuilder::push_shell_triangles(&mut self.outline_indices, indices, None, start_index, &world_positions, &offsets);
		MeshBuilder::push_skin_values(&mut self.outline_skin_values, joints, weights, vertex_count, start_index as usize);
		self.push_outline_vertex_values(colors, uvs, depth_offsets, vertex_count);
	}

	//==============================================================================
	/// 방금 담은 바깥선 껍데기 점들의 꼭짓점 색, 텍스처 좌표, 깊이 밀기 담기. (껍데기 자리를 담은 뒤 부른다, 원본 pushOutlineVertexValues)
	/// - 색은 모든 껍데기 점에 담는다. (colors 가 None 이면 흰색, 셋이면 모든 점에 같은 색, 아니면 점마다 셋)
	/// - 텍스처 좌표와 깊이 밀기는 준 껍데기가 있을 때만 담는다. (값이 None 이고 칸이 비면 아무것도 하지 않는다, 앞 점의 빈자리는 0)
	//==============================================================================
	fn push_outline_vertex_values(&mut self, colors: Option<&[f64]>, uvs: Option<&[f64]>, depth_offsets: Option<&[f64]>, vertex_count: usize) {
		let is_single_color = colors.is_some_and(|colors| colors.len() == 3);
		for vertex_index in 0..vertex_count {
			let offset = if is_single_color { 0 } else { vertex_index * 3 };
			match colors {
				Some(colors) if offset + 2 < colors.len() => {
					self.outline_color_values.extend_from_slice(&colors[offset..offset + 3]);
				}
				_ => {
					self.outline_color_values.extend_from_slice(&[1.0, 1.0, 1.0]);
				}
			}
		}
		let start_vertex = self.outline_positions.len() / 3 - vertex_count;
		let push_lazy_values = |target: &mut Vec<f64>, values: Option<&[f64]>, size: usize| {
			if values.is_none() && target.is_empty() {
				return;
			}
			target.resize(target.len().max(start_vertex * size), 0.0);
			for value_index in 0..vertex_count * size {
				target.push(values.and_then(|values| values.get(value_index)).copied().unwrap_or(0.0));
			}
		};
		push_lazy_values(&mut self.outline_uv_values, uvs, 2);
		push_lazy_values(&mut self.outline_depth_values, depth_offsets, 1);
	}

	//==============================================================================
	/// 바깥선 껍데기의 점과 삼각형 담기.
	//==============================================================================
	fn push_outline_shell(&mut self, world_positions: &[f64], world_normals: &[f64], indices: &[u32], flips: Option<&[bool]>, outline_width: f64) {
		let offsets = MeshBuilder::read_outline_offsets(world_positions, world_normals, outline_width);
		let start_index = self.get_outline_point_count();
		for point_index in (0..world_positions.len()).step_by(3) {
			self.outline_positions.extend_from_slice(&[world_positions[point_index] + offsets[point_index], world_positions[point_index + 1] + offsets[point_index + 1], world_positions[point_index + 2] + offsets[point_index + 2]]);
			self.outline_base_positions.extend_from_slice(&world_positions[point_index..point_index + 3]);
		}
		MeshBuilder::push_shell_triangles(&mut self.outline_indices, indices, flips, start_index, world_positions, &offsets);
	}

	//==============================================================================
	/// 뼈대 번호와 무게 담기. (뼈대가 없으면 담지 않는다, 뼈대 없이 담은 앞 꼭짓점의 빈자리는 0, start_index 는 담을 첫 꼭짓점의 번호)
	//==============================================================================
	fn push_skin_values(target: &mut Vec<f64>, joints: Option<&[f64]>, weights: Option<&[f64]>, vertex_count: usize, start_index: usize) {
		let (joints, weights) = match (joints, weights) {
			(Some(joints), Some(weights)) => {
				(joints, weights)
			}
			_ => {
				return;
			}
		};
		target.resize(target.len().max(start_index * SKIN_FLOAT_COUNT), 0.0);
		for vertex_index in 0..vertex_count {
			let offset = vertex_index * 4;
			target.extend_from_slice(&joints[offset..offset + 4]);
			target.extend_from_slice(&weights[offset..offset + 4]);
		}
	}

	//==============================================================================
	/// 다 지은 배열.
	///
	/// # 돌려줌
	/// 지금까지 담은 것을 복사한 배열. (skeleton 은 None, UV 는 준 꼭짓점이 있을 때만 꼭짓점마다 둘)
	/// morph_targets 는 morph_vertex_range (첫 꼭짓점, 수) 의 꼭짓점마다 델타이고, morph_weights 는 타깃마다의 기본 가중치다.
	/// outline_morph_targets 는 같은 차례의 껍데기 타깃(위치 델타만, outline_morph_vertex_range)이다. 모프 타깃을 담지 않았으면 빈 것과 (0, 0) 이다.
	//==============================================================================
	pub fn read_arrays(&self) -> ToonMeshArrays {
		let vertex_count = self.vertices.len() / VERTEX_FLOAT_COUNT;
		let mut uv_data = Vec::new();
		if !self.uv_values.is_empty() {
			uv_data = self.uv_values.clone();
			uv_data.resize(vertex_count * 2, 0.0);
		}
		let mut uv1_data = Vec::new();
		if !self.uv1_values.is_empty() {
			uv1_data = self.uv1_values.clone();
			uv1_data.resize(vertex_count * 2, 0.0);
		}
		let outline_vertex_count = self.outline_positions.len() / 3;
		let mut outline_uv_data = Vec::new();
		if !self.outline_uv_values.is_empty() {
			outline_uv_data = self.outline_uv_values.clone();
			outline_uv_data.resize(outline_vertex_count * 2, 0.0);
		}
		let mut outline_depth_data = Vec::new();
		if !self.outline_depth_values.is_empty() {
			outline_depth_data = self.outline_depth_values.clone();
			outline_depth_data.resize(outline_vertex_count, 0.0);
		}
		let mut skin_data = to_float32_list(&self.skin_values);
		if !skin_data.is_empty() {
			skin_data.resize(vertex_count * SKIN_FLOAT_COUNT, 0.0);
		}
		let mut outline_skin_data = to_float32_list(&self.outline_skin_values);
		if !outline_skin_data.is_empty() {
			outline_skin_data.resize(outline_vertex_count * SKIN_FLOAT_COUNT, 0.0);
		}
		let (morph_targets, morph_weights, morph_vertex_range, outline_morph_targets, outline_morph_vertex_range) = self.read_morph_arrays();
		ToonMeshArrays {
			vertex_data: to_float32_list(&self.vertices),
			index_data: self.indices.clone(),
			outline_vertex_data: to_float32_list(&self.outline_positions),
			outline_index_data: self.outline_indices.clone(),
			outline_base_data: to_float32_list(&self.outline_base_positions),
			skin_data,
			outline_skin_data,
			outline_color_data: to_float32_list(&self.outline_color_values),
			outline_depth_data: to_float32_list(&outline_depth_data),
			outline_uv_data: to_float32_list(&outline_uv_data),
			skeleton: None,
			inner_outline_ranges: Vec::new(),
			inner_body_ranges: Vec::new(),
			uv_data: to_float32_list(&uv_data),
			uv1_data: to_float32_list(&uv1_data),
			material_ranges: self.material_ranges.clone(),
			morph_targets,
			morph_weights,
			morph_vertex_range,
			outline_morph_targets,
			outline_morph_vertex_range,
		}
	}

	//==============================================================================
	/// 삼각형마다 감기를 뒤집을지. (면 노멀이 꼭짓점 노멀의 합과 반대면 뒤집는다)
	//==============================================================================
	fn read_triangle_flips(indices: &[u32], world_positions: &[f64], world_normals: &[f64]) -> Vec<bool> {
		indices.chunks(3).map(|triangle| {
			let face_normal = read_face_normal(read_point(world_positions, triangle[0]), read_point(world_positions, triangle[1]), read_point(world_positions, triangle[2]));
			if dot(face_normal, face_normal) < DEGENERATE_AREA {
				return false;
			}
			let first_normal = read_point(world_normals, triangle[0]);
			let second_normal = read_point(world_normals, triangle[1]);
			let third_normal = read_point(world_normals, triangle[2]);
			let normal_sum = [first_normal[0] + second_normal[0] + third_normal[0], first_normal[1] + second_normal[1] + third_normal[1], first_normal[2] + second_normal[2] + third_normal[2]];
			dot(face_normal, normal_sum) < 0.0
		}).collect()
	}

	//==============================================================================
	/// 삼각형 담기. (뒤집을 것은 둘째와 셋째를 바꾼다)
	//==============================================================================
	fn push_triangles(target: &mut Vec<u32>, indices: &[u32], flips: Option<&[bool]>, start_index: u32) {
		for (triangle_index, triangle) in indices.chunks(3).enumerate() {
			let is_flipped = flips.map(|flips| flips[triangle_index]).unwrap_or(false);
			if is_flipped {
				target.extend_from_slice(&[start_index + triangle[0], start_index + triangle[2], start_index + triangle[1]]);
			}
			else {
				target.extend_from_slice(&[start_index + triangle[0], start_index + triangle[1], start_index + triangle[2]]);
			}
		}
	}

	//==============================================================================
	/// 바깥선 껍데기의 삼각형 담기. (뒤집을 것은 둘째와 셋째를 바꾸고, 밀고 나서 면이 뒤집힌 삼각형은 뺀다)
	/// - 오목한 곳에서 굵기보다 좁게 굽은 면은 밀면 껍데기가 접혀 면이 뒤집힌다. 그런 면은 몸 위에 짙은 줄로 비치므로 뺀다.
	//==============================================================================
	fn push_shell_triangles(target: &mut Vec<u32>, indices: &[u32], flips: Option<&[bool]>, start_index: u32, world_positions: &[f64], offsets: &[f64]) {
		let read_shell_point = |point_index: u32| {
			let point = read_point(world_positions, point_index);
			let offset = read_point(offsets, point_index);
			[point[0] + offset[0], point[1] + offset[1], point[2] + offset[2]]
		};
		for (triangle_index, triangle) in indices.chunks(3).enumerate() {
			let body_normal = read_face_normal(read_point(world_positions, triangle[0]), read_point(world_positions, triangle[1]), read_point(world_positions, triangle[2]));
			let shell_normal = read_face_normal(read_shell_point(triangle[0]), read_shell_point(triangle[1]), read_shell_point(triangle[2]));
			if dot(body_normal, body_normal) >= DEGENERATE_AREA && dot(body_normal, shell_normal) <= 0.0 {
				continue;
			}
			let is_flipped = flips.map(|flips| flips[triangle_index]).unwrap_or(false);
			if is_flipped {
				target.extend_from_slice(&[start_index + triangle[0], start_index + triangle[2], start_index + triangle[1]]);
			}
			else {
				target.extend_from_slice(&[start_index + triangle[0], start_index + triangle[1], start_index + triangle[2]]);
			}
		}
	}

	//==============================================================================
	/// 바깥선 껍데기의 점마다 밀어낼 만큼. (같은 자리의 점끼리 함께 민다)
	/// - 같은 자리의 점(날카로운 모서리, 이음매, 극)은 서로 다른 법선을 한 번씩 더한 쪽으로 함께 밀어 껍데기가 벌어지지 않게 한다.
	/// - 모서리에서는 맞닿은 면마다 굵기만큼 떨어지게 더 민다. (그 쪽과 면 법선의 가장 작은 코사인으로 나눈다, 0.85 밑으로 내리지 않는다)
	///
	/// # 인자
	/// - `world_positions`: 행렬을 곱한 꼭짓점 자리. (3 씩)
	/// - `world_normals`: 단위 법선.
	/// - `outline_width`: 껍데기 굵기.
	///
	/// # 돌려줌
	/// 점마다 밀어낼 [x, y, z]. (3 씩)
	//==============================================================================
	pub fn read_outline_offsets(world_positions: &[f64], world_normals: &[f64], outline_width: f64) -> Vec<f64> {
		let point_count = world_positions.len() / 3;
		let mut point_keys = Vec::with_capacity(point_count);
		let mut point_normals: HashMap<(i64, i64, i64), (Vec<(i64, i64, i64)>, Vec<[f64; 3]>)> = HashMap::new();
		for point_index in 0..point_count as u32 {
			let point_key = read_point_key(read_point(world_positions, point_index));
			let normal = read_point(world_normals, point_index);
			let normal_key = read_normal_key(normal);
			point_keys.push(point_key);
			let entry = point_normals.entry(point_key).or_insert_with(|| (Vec::new(), Vec::new()));
			if entry.0.contains(&normal_key) {
				continue;
			}
			entry.0.push(normal_key);
			entry.1.push(normal);
		}
		let mut point_offsets: HashMap<(i64, i64, i64), Option<[f64; 3]>> = HashMap::new();
		for (point_key, (_, normals)) in point_normals.iter() {
			let mut sum = [0.0f64; 3];
			for normal in normals {
				sum[0] += normal[0];
				sum[1] += normal[1];
				sum[2] += normal[2];
			}
			let sum_length = dot(sum, sum).sqrt();
			if sum_length <= 0.0 {
				point_offsets.insert(*point_key, None);
				continue;
			}
			let direction = [sum[0] / sum_length, sum[1] / sum_length, sum[2] / sum_length];
			let minimum_cosine = normals.iter().map(|normal| dot(direction, *normal)).fold(1.0f64, f64::min);
			let distance = outline_width / minimum_cosine.max(MINIMUM_OUTLINE_MITER_COSINE);
			point_offsets.insert(*point_key, Some([direction[0] * distance, direction[1] * distance, direction[2] * distance]));
		}
		let mut offsets = Vec::with_capacity(world_positions.len());
		for point_index in 0..point_count {
			match point_offsets.get(&point_keys[point_index]).copied().flatten() {
				Some(offset) => {
					offsets.extend_from_slice(&offset);
				}
				None => {
					// 맞선 법선이 서로 지워진 점은 제 법선 쪽으로 민다.
					let normal = read_point(world_normals, point_index as u32);
					offsets.extend_from_slice(&[normal[0] * outline_width, normal[1] * outline_width, normal[2] * outline_width]);
				}
			}
		}
		offsets
	}

	//==============================================================================
	/// 지어 둔 배열 여럿을 옮겨 한 배열로 잇기. (움직이지 않는 조각을 한 메시로, 돌리거나 키우지 않음, 원본 MeshBuilder.combine)
	/// - 조각마다 배열과 옮김. 자리에 옮김을 더하고 번호에 앞 조각의 꼭짓점 수를 더한다. 바깥선 껍데기와 껍데기 기준 자리, 안쪽 범위도 같이 옮겨 잇는다.
	///   껍데기의 꼭짓점 색, 텍스처 좌표, 깊이 밀기(outline_color_data, outline_uv_data, outline_depth_data)도 잇는다. (없는 조각의 점은 색이 흰색, 텍스처 좌표와 깊이 밀기는 0)
	/// - 뼈대는 잇지 않는다. 뼈대가 있는 조각도 쉬는 자세 그대로 움직이지 않는 몸이 된다. 모프 타깃도 잇지 않는다. (쉬는 모양 그대로)
	///
	/// # 인자
	/// - `piece_list`: 이을 조각들. (배열과 옮김)
	///
	/// # 돌려줌
	/// read_arrays 의 꼴. (skeleton 은 None)
	//==============================================================================
	pub fn combine(piece_list: &[ToonMeshPiece]) -> ToonMeshArrays {
		let mut combined = ToonMeshArrays::default();
		let has_uv = piece_list.iter().any(|piece| !piece.arrays.uv_data.is_empty());
		let has_uv1 = piece_list.iter().any(|piece| !piece.arrays.uv1_data.is_empty());
		let is_outline_data_given = |data: &[f32], arrays: &ToonMeshArrays, size: usize| -> bool {
			!data.is_empty() && data.len() >= arrays.outline_vertex_data.len() / 3 * size
		};
		let has_outline_uv = piece_list.iter().any(|piece| is_outline_data_given(&piece.arrays.outline_uv_data, piece.arrays, 2));
		let has_outline_depth = piece_list.iter().any(|piece| is_outline_data_given(&piece.arrays.outline_depth_data, piece.arrays, 1));
		for piece in piece_list {
			let arrays = piece.arrays;
			let offset = piece.offset;
			let start_vertex = (combined.vertex_data.len() / VERTEX_FLOAT_COUNT) as u32;
			let index_offset = combined.index_data.len();
			let outline_index_offset = combined.outline_index_data.len();
			let start_outline_vertex = (combined.outline_vertex_data.len() / 3) as u32;
			for vertex in arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT) {
				let start = combined.vertex_data.len();
				combined.vertex_data.extend_from_slice(vertex);
				for axis in 0..3.min(vertex.len()) {
					// 원본 Float32Array 칸 += 수: double 로 더한 뒤 한 번만 f32 로 줄인다.
					combined.vertex_data[start + axis] = (combined.vertex_data[start + axis] as f64 + offset[axis]) as f32;
				}
			}
			combined.index_data.extend(arrays.index_data.iter().map(|index| index + start_vertex));
			if has_uv {
				let piece_vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
				combined.uv_data.resize(start_vertex as usize * 2, 0.0);
				combined.uv_data.extend(arrays.uv_data.iter().take(piece_vertex_count * 2));
				combined.uv_data.resize((start_vertex as usize + piece_vertex_count) * 2, 0.0);
			}
			if has_uv1 {
				let piece_vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
				combined.uv1_data.resize(start_vertex as usize * 2, 0.0);
				combined.uv1_data.extend(arrays.uv1_data.iter().take(piece_vertex_count * 2));
				combined.uv1_data.resize((start_vertex as usize + piece_vertex_count) * 2, 0.0);
			}
			combined.material_ranges.extend(arrays.material_ranges.iter().map(|range| {
				let index_start = range.index_start + index_offset;
				ToonMaterialRange { index_start, draw_options: range.draw_options.map(|draw_options| ToonRangeDrawOptions { index_start, ..draw_options }), ..range.clone() }
			}));
			let outline_base_data = if arrays.outline_base_data.len() == arrays.outline_vertex_data.len() { &arrays.outline_base_data } else { &arrays.outline_vertex_data };
			for (point_index, point) in arrays.outline_vertex_data.chunks(3).enumerate() {
				for axis in 0..point.len() {
					combined.outline_vertex_data.push((point[axis] as f64 + offset[axis]) as f32);
					combined.outline_base_data.push((outline_base_data[point_index * 3 + axis] as f64 + offset[axis]) as f32);
				}
			}
			combined.outline_index_data.extend(arrays.outline_index_data.iter().map(|index| index + start_outline_vertex));
			let piece_outline_vertex_count = arrays.outline_vertex_data.len() / 3;
			if is_outline_data_given(&arrays.outline_color_data, arrays, 3) {
				combined.outline_color_data.extend_from_slice(&arrays.outline_color_data[..piece_outline_vertex_count * 3]);
			}
			else {
				combined.outline_color_data.resize(combined.outline_color_data.len() + piece_outline_vertex_count * 3, 1.0);
			}
			if has_outline_uv {
				if is_outline_data_given(&arrays.outline_uv_data, arrays, 2) {
					combined.outline_uv_data.extend_from_slice(&arrays.outline_uv_data[..piece_outline_vertex_count * 2]);
				}
				else {
					combined.outline_uv_data.resize(combined.outline_uv_data.len() + piece_outline_vertex_count * 2, 0.0);
				}
			}
			if has_outline_depth {
				if is_outline_data_given(&arrays.outline_depth_data, arrays, 1) {
					combined.outline_depth_data.extend_from_slice(&arrays.outline_depth_data[..piece_outline_vertex_count]);
				}
				else {
					combined.outline_depth_data.resize(combined.outline_depth_data.len() + piece_outline_vertex_count, 0.0);
				}
			}
			combined.inner_outline_ranges.extend(arrays.inner_outline_ranges.iter().map(|(start, count)| (start + outline_index_offset, *count)));
			combined.inner_body_ranges.extend(arrays.inner_body_ranges.iter().map(|(start, count)| (start + index_offset, *count)));
		}
		combined
	}
}

//==============================================================================
/// 수 목록을 GPU 로 가는 f32 목록으로. (원본 new Float32Array(목록), 짓는 동안의 셈은 f64 로 한다)
//==============================================================================
fn to_float32_list(values: &[f64]) -> Vec<f32> {
	values.iter().map(|value| *value as f32).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 상자의 꼭짓점과 번호 수, 바깥선 껍데기가 몸 바깥에 있는지.
	//==============================================================================
	#[test]
	fn box_faces_point_outward() {
		let mut mesh_builder = MeshBuilder::new();
		mesh_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::default(), "#ff8844", ToonPartOptions::default());
		let arrays = mesh_builder.read_arrays();
		assert_eq!(arrays.vertex_data.len(), 24 * VERTEX_FLOAT_COUNT);
		assert_eq!(arrays.index_data.len(), 36);
		assert_eq!(arrays.outline_index_data.len(), 36);

		// 바깥선 껍데기의 꼭짓점은 몸보다 바깥에 있다. (상자 모서리의 점은 0.5 보다 멀다)
		for point in arrays.outline_vertex_data.chunks(3) {
			assert!(point[0].abs() > 0.5 && point[1].abs() > 0.5 && point[2].abs() > 0.5);
		}
	}

	//==============================================================================
	/// 2 번 UV 가 앞 꼭짓점을 0 으로 채우고 합칠 때 자리를 지키는지.
	//==============================================================================
	#[test]
	fn second_uv_values_pad_and_combine() {
		let mut builder = MeshBuilder::new();
		let positions = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
		let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
		builder.add_triangles(&positions, &normals, &[0, 1, 2], &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None);
		builder.add_triangles_with_uvs(&positions, &normals, &[0, 1, 2], &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]), Some(&[0.5, 0.5, 0.6, 0.5, 0.5, 0.6]));
		let arrays = builder.read_arrays();
		assert_eq!(arrays.uv1_data.len(), 12);
		assert_eq!(&arrays.uv1_data[..6], &[0.0; 6]);
		assert_eq!(arrays.uv1_data[6], 0.5);
		let plain = MeshBuilder::new().read_arrays();
		let combined = MeshBuilder::combine(&[ToonMeshPiece { arrays: &plain, offset: [0.0; 3] }, ToonMeshPiece { arrays: &arrays, offset: [0.0; 3] }]);
		assert_eq!(combined.uv1_data, arrays.uv1_data);
	}

	//==============================================================================
	/// UV 가 앞 꼭짓점을 0 으로 채우고, 이을 때 UV 길이와 재질 범위의 자리를 맞추는지.
	//==============================================================================
	#[test]
	fn uv_values_pad_and_combine() {
		let mut mesh_builder = MeshBuilder::new();
		mesh_builder.add_quad([[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], [0.0, 0.0, 1.0], [1.0; 3], 0.0, None, false);
		assert!(mesh_builder.read_arrays().uv_data.is_empty());
		mesh_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::default(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		mesh_builder.add_quad([[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], [0.0, 0.0, 1.0], [1.0; 3], 0.0, None, false);
		let arrays = mesh_builder.read_arrays();
		let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
		assert_eq!(arrays.uv_data.len(), vertex_count * 2);
		assert_eq!(&arrays.uv_data[0..8], &[0.0; 8]);
		assert_eq!(&arrays.uv_data[8..10], &[0.0, 1.0]);
		mesh_builder.add_material_range(ToonMaterialRange { name: String::from("plate"), index_start: 6, index_count: 6, ..ToonMaterialRange::default() });
		let ranged = mesh_builder.read_arrays();
		let plain = { let mut builder = MeshBuilder::new(); builder.add_quad([[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], [0.0, 0.0, 1.0], [1.0; 3], 0.0, None, false); builder.read_arrays() };
		let combined = MeshBuilder::combine(&[ToonMeshPiece { arrays: &plain, offset: [0.0; 3] }, ToonMeshPiece { arrays: &ranged, offset: [0.0; 3] }]);
		assert_eq!(combined.uv_data.len(), (plain.vertex_data.len() + ranged.vertex_data.len()) / VERTEX_FLOAT_COUNT * 2);
		assert_eq!(combined.material_ranges[0].index_start, 6 + plain.index_data.len());
	}

	//==============================================================================
	/// 각진 돌덩이를 두 조각으로 이을 때 번호, 자리, 껍데기 기준 자리를 옮기고 뼈대는 잇지 않는지.
	//==============================================================================
	#[test]
	fn faceted_chunk_and_combine() {
		let mut mesh_builder = MeshBuilder::new();
		mesh_builder.add_part(&create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1], [1.0, 0.8, 1.0]), &Matrix4::default(), "#a08c78", ToonPartOptions::default());
		let arrays = mesh_builder.read_arrays();
		assert_eq!(arrays.index_data.len(), 60);
		let combined = MeshBuilder::combine(&[ToonMeshPiece { arrays: &arrays, offset: [0.0; 3] }, ToonMeshPiece { arrays: &arrays, offset: [2.0, 0.0, 0.0] }]);
		let vertex_count = (arrays.vertex_data.len() / VERTEX_FLOAT_COUNT) as u32;
		assert_eq!(combined.vertex_data.len(), arrays.vertex_data.len() * 2);
		assert_eq!(combined.outline_index_data.len(), arrays.outline_index_data.len() * 2);
		assert_eq!(combined.index_data[arrays.index_data.len()], arrays.index_data[0] + vertex_count);
		assert!((combined.vertex_data[arrays.vertex_data.len()] - (arrays.vertex_data[0] + 2.0)).abs() < 0.0001);
		assert!((combined.outline_base_data[arrays.outline_base_data.len()] - (arrays.outline_base_data[0] + 2.0)).abs() < 0.0001);
		assert!(combined.skin_data.is_empty());
	}

	//==============================================================================
	/// 구면 노멀 섞기와 add_part 의 구면 노멀이 원본과 바이트까지 같은지. (tests/assets/spherenormalprobe.mjs 를 node 로 불러 원본 결과의 f32 비트를 견줌)
	/// - 원본 저장소가 없으면(VANILLA_JS_PATH, 기본 ../vanilla.js) 건너뛴다.
	//==============================================================================
	#[test]
	fn blend_sphere_normals_match_original() {
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		if !std::path::Path::new(&format!("{}/import.js", path)).exists() {
			println!("(원본 저장소가 없어 구면 노멀 바이트 견주기는 건너뜀)");
			return;
		}
		let probe = format!("{}/tests/assets/spherenormalprobe.mjs", env!("CARGO_MANIFEST_DIR"));
		let output = std::process::Command::new("node").arg(&probe).arg(&path).output().expect("node 를 부르지 못함");
		assert!(output.status.success(), "원본 구면 노멀 뽑기 실패: {}", String::from_utf8_lossy(&output.stderr));
		let text = String::from_utf8(output.stdout).unwrap();
		let read_field = |name: &str| -> Vec<u32> {
			let line = text.lines().find(|line| line.starts_with(&format!("{}\t", name))).unwrap_or_else(|| panic!("{} 줄 없음", name));
			line[name.len() + 1..].split(' ').filter(|value| !value.is_empty()).map(|value| u32::from_str_radix(value, 16).unwrap()).collect()
		};
		let read_bits = |values: &[f32]| -> Vec<u32> {
			values.iter().map(|value| value.to_bits()).collect()
		};
		let normalize = |x: f64, y: f64, z: f64| -> [f64; 3] {
			let length = (x * x + y * y + z * z).sqrt();
			[x / length, y / length, z / length]
		};
		let positions = [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, -0.5, 0.5, 1.5];
		let normals = [normalize(0.2, 1.0, 0.0), normalize(1.0, 0.0, 0.3), normalize(0.0, -0.4, 1.0)].concat();
		let center = [0.1, 0.2, -0.1];
		let head = create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1, 0.95], [1.0, 1.1, 1.0]);
		let build_arrays = |head_matrix: &Matrix4, head_options: ToonPartOptions| -> ToonMeshArrays {
			let mut builder = MeshBuilder::new();
			builder.add_part(&create_box_geometry(0.8, 1.0, 0.5), &Matrix4::create_translation(0.0, 0.5, 0.0), "#6080c0", ToonPartOptions::default());
			builder.add_part(&create_faceted_chunk_geometry(0.4, &[1.0, 0.92, 1.08, 0.96], [1.0, 1.0, 1.0]), head_matrix, "#f8e0c8", head_options);
			builder.read_arrays()
		};
		let scaled_matrix = create_part_matrix(None, [0.3, 1.2, -0.2], None, Some([1.0, 1.1, 1.0]));
		let turned_matrix = create_part_matrix(None, [0.3, 1.2, -0.2], Some([0.0, 0.4, 0.0]), Some([1.0, 1.1, 1.0]));
		let base_options = ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() };
		let sphere_options = ToonPartOptions { sphere_normal_center: [0.0, 0.0, -0.05], sphere_normal_blend: 0.8, ..base_options };
		let field_list: [(&str, Vec<f32>); 12] = [
			("blend0", blend_sphere_normals(&positions, Some(&normals), center, 0.0)),
			("blend05", blend_sphere_normals(&positions, Some(&normals), center, 0.5)),
			("blend1", blend_sphere_normals(&positions, Some(&normals), center, 1.0)),
			("blend03none", blend_sphere_normals(&positions, None, center, 0.3)),
			("blend2", blend_sphere_normals(&positions, Some(&normals), center, 2.0)),
			("blendcenter", blend_sphere_normals(&[0.1, 0.2, -0.1, 0.1, 0.2, -0.1], Some(&[1.0, 0.0, 0.0, -1.0, 0.0, 0.0]), center, 0.5)),
			("blendopposite", blend_sphere_normals(&[1.1, 0.2, -0.1], Some(&[-1.0, 0.0, 0.0]), center, 0.5)),
			("chunk08", blend_sphere_normals(&head.positions, Some(&head.normals), [0.0, 0.0, 0.0], 0.8)),
			("scaledplain", build_arrays(&scaled_matrix, base_options).vertex_data),
			("scaled08", build_arrays(&scaled_matrix, sphere_options).vertex_data),
			("scaled1", build_arrays(&scaled_matrix, ToonPartOptions { sphere_normal_blend: 1.0, ..base_options }).vertex_data),
			("turned08", build_arrays(&turned_matrix, sphere_options).vertex_data),
		];
		for (name, values) in field_list.iter() {
			assert_eq!(read_bits(values), read_field(name), "{} 이 원본과 바이트까지 같음", name);
		}
	}

	//==============================================================================
	/// UV 를 견줄 기본 도형들. (이름과 도형, 원본 tests/graphics3d/geometryuv.test.mjs 와 tests/assets/geometryuvprobe.mjs 와 같은 인자)
	//==============================================================================
	fn read_uv_geometry_list() -> Vec<(&'static str, ToonGeometry)> {
		vec![
			("box", create_box_geometry(1.0, 2.0, 3.0)),
			("roundedbox", create_rounded_box_geometry(1.0, 0.6, 0.8, 2, 0.1)),
			("roundedboxflat", create_rounded_box_geometry(1.0, 0.0, 0.8, 1, 0.1)),
			("cylinder", create_cylinder_geometry(0.5, 0.5, 1.0, 8)),
			("cone", create_cylinder_geometry(0.0, 0.4, 0.9, 12)),
			("sphere", create_sphere_geometry(0.5, 12, 8, PI)),
			("lathe", create_lathe_geometry(&[[0.1, 0.0], [0.3, 0.5], [0.2, 1.0]], 4)),
			("capsule", create_capsule_geometry(0.5, 1.0, 2, 8)),
			("torus", create_torus_geometry(1.0, 0.25, 4, 8, PI * 2.0)),
			("torushalf", create_torus_geometry(0.5, 0.08, 8, 24, PI)),
			("octahedron", create_octahedron_geometry(1.0)),
			("chunk", create_faceted_chunk_geometry(0.5, &[1.0, 0.85, 1.1, 0.9], [1.2, 0.6, 1.0])),
		]
	}

	//==============================================================================
	/// 기본 도형이 모두 점마다 UV 둘을 짓고, 값이 약속 안에 있고, 대표 점이 약속대로인지.
	/// - v 는 모두 0 ~ 1, u 는 각진 돌덩이만 이음매를 걸친 면이 1.25 까지 가고 나머지는 0 ~ 1 이다.
	//==============================================================================
	#[test]
	fn primitive_uvs_cover_every_point() {
		for (name, geometry) in read_uv_geometry_list() {
			assert_eq!(geometry.uvs.len(), geometry.positions.len() / 3 * 2, "{} 의 UV 수", name);
			let maximum_u = if name == "chunk" { 1.25 + 1e-12 } else { 1.0 };
			for uv in geometry.uvs.chunks(2) {
				assert!(uv[0] >= 0.0 && uv[0] <= maximum_u, "{} 의 u {}", name, uv[0]);
				assert!(uv[1] >= 0.0 && uv[1] <= 1.0, "{} 의 v {}", name, uv[1]);
			}
		}
		let expect_near = |values: &[f64], expected: &[f64], message: &str| {
			for (value, expected_value) in values.iter().zip(expected.iter()) {
				assert!((value - expected_value).abs() <= 1e-6, "{}: {:?} 이 {:?} 여야 함", message, values, expected);
			}
		};
		// 둥근 상자: 상자와 같은 펼침. (첫 면 -X 의 첫 점은 Y 가 - 끝, Z 가 - 끝)
		expect_near(&create_rounded_box_geometry(1.0, 0.6, 0.8, 2, 0.1).uvs[0..2], &[0.0, 1.0], "둥근 상자 첫 점");
		// 반지름 0 인 둥근 상자의 면 모서리는 상자와 같다.
		let rounded = create_rounded_box_geometry(1.0, 2.0, 3.0, 1, 0.0);
		let corner_uvs: Vec<f64> = [0usize, 3, 15, 12].iter().flat_map(|point_index| rounded.uvs[point_index * 2..point_index * 2 + 2].to_vec()).collect();
		expect_near(&corner_uvs, &create_box_geometry(1.0, 2.0, 3.0).uvs[0..8], "반지름 0 둥근 상자의 첫 면 네 모서리");
		// 원기둥: 옆면 위 테두리 v 0, 아래 1, 둘레 u. 위 뚜껑 가운데 (0.5, 0.5), 각 0 은 (1, 0.5), 각 π/4 는 (0.5 + 0.5 cos, 0.5 - 0.5 sin).
		let cylinder = create_cylinder_geometry(0.5, 0.5, 1.0, 8);
		expect_near(&cylinder.uvs[0..6], &[0.0, 0.0, 0.0, 1.0, 0.125, 0.0], "원기둥 옆면");
		expect_near(&cylinder.uvs[16 * 2..18 * 2], &[1.0, 0.0, 1.0, 1.0], "원기둥 옆면 이음매");
		expect_near(&cylinder.uvs[18 * 2..21 * 2], &[0.5, 0.5, 1.0, 0.5, 0.853553390593, 0.146446609407], "원기둥 위 뚜껑");
		// 돌려 깎기: 옆모습 차례로 위가 v 0.
		expect_near(&create_lathe_geometry(&[[0.1, 0.0], [0.3, 0.5], [0.2, 1.0]], 4).uvs[0..8], &[0.0, 1.0, 0.0, 0.5, 0.0, 0.0, 0.25, 1.0], "돌려 깎기");
		// 캡슐: 아래 끝 v 1, 위 끝 v 0, 가운데 원기둥 아래 테두리는 옆모습 길이의 몫. (반구 마디 둘의 현 길이 0.5 x 2 sin(π/8))
		let capsule = create_capsule_geometry(0.5, 1.0, 2, 8);
		let chord = 2.0 * 0.5 * (PI / 8.0).sin();
		expect_near(&[capsule.uvs[1], capsule.uvs[2 * 2 + 1], capsule.uvs[5 * 2 + 1]], &[1.0, 1.0 - chord * 2.0 / (chord * 4.0 + 1.0), 0.0], "캡슐 v");
		// 고리: u 는 고리 몫, v 는 관 바깥 둘레가 1.
		let torus = create_torus_geometry(1.0, 0.25, 4, 8, PI * 2.0);
		expect_near(&[torus.uvs[0], torus.uvs[1], torus.uvs[8 * 2], torus.uvs[8 * 2 + 1], torus.uvs[9 * 2], torus.uvs[9 * 2 + 1]], &[0.0, 1.0, 1.0, 1.0, 0.0, 0.75], "고리");
		// 팔면체 첫 면 (-X, -Y, -Z): 경도 0.75, 극은 면 가운데 경도 0.625, 0.5. 위도 0.5, 1, 0.5.
		expect_near(&create_octahedron_geometry(1.0).uvs[0..6], &[0.75, 0.5, 0.625, 1.0, 0.5, 0.5], "팔면체 첫 면");
		// 각진 돌덩이: 반지름, 꼭짓점 배, 축 배가 바뀌어도 UV 는 같고 면 하나의 u 폭은 0.5 를 넘지 않는다.
		let chunk = create_faceted_chunk_geometry(0.5, &[], [1.0, 1.0, 1.0]);
		assert_eq!(chunk.uvs, create_faceted_chunk_geometry(2.0, &[], [1.0, 1.0, 1.0]).uvs);
		for face_uvs in chunk.uvs.chunks(6) {
			let face_u = [face_uvs[0], face_uvs[2], face_uvs[4]];
			assert!(face_u.iter().cloned().fold(f64::MIN, f64::max) - face_u.iter().cloned().fold(f64::MAX, f64::min) <= 0.5 + 1e-12);
		}
		assert!((chunk.uvs.chunks(2).map(|uv| uv[0]).fold(f64::MIN, f64::max) - 1.25).abs() <= 1e-12);
	}

	//==============================================================================
	/// 맵용 도형들. (이름과 도형, tests/assets/geometryuvprobe.mjs 와 같은 인자)
	//==============================================================================
	fn read_map_geometry_list() -> Vec<(&'static str, ToonGeometry)> {
		vec![
			("wedge", create_wedge_geometry(2.0, 1.0, 4.0)),
			("prism", create_prism_geometry(4.0, 1.5, 6.0)),
			("pyramid", create_pyramid_geometry(3.0, 2.0, 5.0)),
			("stairs", create_stairs_geometry(1.5, 2.0, 3.0, 7)),
			("door", create_doorway_geometry(3.0, 2.6, 0.2, 1.0, 2.1, 0.0, 0.0, 12)),
			("archdoor", create_doorway_geometry(3.0, 2.6, 0.3, 1.2, 2.2, 0.0, 0.6, 9)),
			("window", create_doorway_geometry(3.0, 2.6, 0.2, 1.4, 1.2, 0.9, 0.0, 12)),
			("archwindow", create_doorway_geometry(3.0, 2.6, 0.2, 1.4, 1.2, 0.9, 0.4, 8)),
			("lintel", create_doorway_geometry(2.0, 2.0, 0.2, 5.0, 1.5, 0.0, 0.0, 4)),
			("gap", create_doorway_geometry(2.0, 2.0, 0.2, 1.0, 9.0, 0.5, 0.0, 4)),
		]
	}

	//==============================================================================
	/// 도형의 세모가 모두 노멀 쪽으로 감겨 있고, 맵용 도형은 틈 없이 닫혀 있는지. (모서리마다 반대로 도는 세모가 짝을 이룬다)
	//==============================================================================
	#[test]
	fn geometry_winding_follows_normals() {
		let map_name_list: Vec<&str> = read_map_geometry_list().iter().map(|(name, _)| *name).collect();
		for (name, geometry) in read_uv_geometry_list().into_iter().chain(read_map_geometry_list()) {
			let read = |values: &[f64], index: u32| -> [f64; 3] { std::array::from_fn(|axis| values[index as usize * 3 + axis]) };
			let mut edge_table: std::collections::HashMap<([i64; 3], [i64; 3]), i32> = std::collections::HashMap::new();
			for triangle in geometry.indices.chunks_exact(3) {
				let points = [read(&geometry.positions, triangle[0]), read(&geometry.positions, triangle[1]), read(&geometry.positions, triangle[2])];
				let edge: [f64; 3] = std::array::from_fn(|axis| points[1][axis] - points[0][axis]);
				let other: [f64; 3] = std::array::from_fn(|axis| points[2][axis] - points[0][axis]);
				let cross = [edge[1] * other[2] - edge[2] * other[1], edge[2] * other[0] - edge[0] * other[2], edge[0] * other[1] - edge[1] * other[0]];
				let normals: [f64; 3] = std::array::from_fn(|axis| triangle.iter().map(|index| read(&geometry.normals, *index)[axis]).sum());
				assert!(cross[0] * normals[0] + cross[1] * normals[1] + cross[2] * normals[2] >= -1e-9, "{} 의 세모가 거꾸로 감김", name);
				let keys = points.map(|point| point.map(|value| (value * 1e6).round() as i64));
				for corner in 0..3 {
					let (start, end) = (keys[corner], keys[(corner + 1) % 3]);
					if start != end {
						*edge_table.entry((start, end)).or_insert(0) += 1;
						*edge_table.entry((end, start)).or_insert(0) -= 1;
					}
				}
			}
			assert!(!map_name_list.contains(&name) || edge_table.values().all(|count| *count == 0), "{} 에 틈이 있음", name);
		}
	}

	//==============================================================================
	/// 기본 도형의 UV 가 원본과 같은지. (tests/assets/geometryuvprobe.mjs 를 node 로 불러 견줌, 삼각 함수의 끝자리 차이만 1e-12 까지 봐줌)
	/// - 원본 저장소가 없으면(VANILLA_JS_PATH, 기본 ../vanilla.js) 건너뛴다.
	//==============================================================================
	#[test]
	fn primitive_uvs_match_original() {
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		if !std::path::Path::new(&format!("{}/import.js", path)).exists() {
			println!("(원본 저장소가 없어 도형 UV 견주기는 건너뜀)");
			return;
		}
		let probe = format!("{}/tests/assets/geometryuvprobe.mjs", env!("CARGO_MANIFEST_DIR"));
		let output = std::process::Command::new("node").arg(&probe).arg(&path).output().expect("node 를 부르지 못함");
		assert!(output.status.success(), "원본 도형 UV 뽑기 실패: {}", String::from_utf8_lossy(&output.stderr));
		let text = String::from_utf8(output.stdout).unwrap();
		for (name, geometry) in read_uv_geometry_list() {
			let line = text.lines().find(|line| line.starts_with(&format!("{}\t", name))).unwrap_or_else(|| panic!("{} 줄 없음", name));
			let original: Vec<f64> = line[name.len() + 1..].split(' ').filter(|value| !value.is_empty()).map(|value| value.parse::<f64>().unwrap()).collect();
			assert_eq!(geometry.uvs.len(), original.len(), "{} 의 UV 수가 원본과 같음", name);
			for (value_index, (value, original_value)) in geometry.uvs.iter().zip(original.iter()).enumerate() {
				assert!((value - original_value).abs() <= 1e-12, "{} 의 {} 번째 UV {} 가 원본 {} 과 같음", name, value_index, value, original_value);
			}
		}
		// 감는 방향은 모든 도형을, 맵용 도형은 자리와 노멀까지 견준다.
		let mut value_list: Vec<(String, Vec<f64>)> = Vec::new();
		for (name, geometry) in read_uv_geometry_list().into_iter().chain(read_map_geometry_list()) {
			value_list.push((format!("{}.indices", name), geometry.indices.iter().map(|index| f64::from(*index)).collect()));
		}
		for (name, geometry) in read_map_geometry_list() {
			value_list.push((String::from(name), geometry.uvs));
			value_list.push((format!("{}.positions", name), geometry.positions));
			value_list.push((format!("{}.normals", name), geometry.normals));
		}
		for (name, values) in value_list {
			let line = text.lines().find(|line| line.starts_with(&format!("{}\t", name))).unwrap_or_else(|| panic!("{} 줄 없음", name));
			let original: Vec<f64> = line[name.len() + 1..].split(' ').filter(|value| !value.is_empty()).map(|value| value.parse::<f64>().unwrap()).collect();
			assert_eq!(values.len(), original.len(), "{} 의 수가 원본과 같음", name);
			assert!(values.iter().zip(original.iter()).all(|(value, original_value)| (value - original_value).abs() <= 1e-12), "{} 이 원본과 같음", name);
		}
	}
}
