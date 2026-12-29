//==============================================================================
//! 화면 공간 바깥선. (vanilla.js graphics3d/screenoutline.js 의 ScreenOutline, 옛 이름 ToonScreenOutline 은 같은 타입, toon::toonscreenoutline 에 남김)
//! - 노멀, 선 번호, 깊이를 선의 판에 그리고, 바로 이웃 사이의 경계에서 선을 잡아 가는 선은 둘레 칸을 바로 보고, 굵은 선은 점프 플러딩으로 넓힌 뒤 거리로 덮는 몫을 셈해 섞는다.
//! - 선의 판: ToonRenderer 의 create_mesh 결과를 같은 행렬로 한 번 더 그려 노멀(팔면체 접기), 선 번호(14 비트), 꼴(바깥 선, 꺾임 선을 켤지)과 깊이를 쓴다.
//!   이 판이 재질의 DepthNormals 패스(ShaderPass::DepthNormals)가 그리는 깊이와 노멀 판이다. 그리기 줄은 셰이더가 그 패스를 내는 불투명한 것만 이 판에 그린다. (read_depth_normals_program_sources 가 그 패스의 소스, 모서리 어둠도 이 판을 읽는다)
//! - 잡기: 화소와 바로 이웃 넷 사이의 경계마다 한 번 본다. 선은 화소가 아니라 화소 사이의 경계 가운데에 선다. (같은 경계를 두 번 긋지 않는다)
//!   바깥 선은 빈 곳과 맞닿은 실루엣, 다른 번호와 맞닿은 곳, 같은 번호라도 가린 화소가 가려진 화소의 접평면에서 깊이 문턱과 오차 여유보다 떨어진 곳(가려진 실루엣)이다.
//!   꺾임 선은 같은 번호 안에서 이웃한 두 노멀이 꺾임 각보다 더 벌어진 곳이다. 화소 하나 사이의 노멀만 보므로 둥근 면의 실루엣 둘레나 비스듬한 면에 띠가 서지 않는다.
//!   깊이를 접평면 거리로 견주므로 비스듬히 보는 바닥에 가짜 선이 서지 않는다. 문턱에 잰 오차(노멀 8 비트 각 오차 x 두 자리 사이 거리, 꺾임의 화소 한 칸 x 사인, 깊이 24 비트 한 칸) x 배율을 더해 먼 것도 같은 뜻이 되고, 나란한 낮은 턱은 화소 한 칸보다 낮아도 잡힌다.
//! - 가는 선(굵기 약 3.24 픽셀까지): 씨앗 고르기와 같은 차례로 화소마다 첫 경계 쪽(R8UI 한 바이트)을 고르고, 섞기가 둘레 3 x 3 화소의 씨앗을 점프 플러딩 마지막 걸음과 같은 차례로 보아 가장 가까운 것까지의 거리를 잰다.
//!   화면 전체 패스가 씨앗 쪽 판 하나와 섞기 하나다. (모바일 타일 GPU 에서 패스 수와 판 대역폭이 굵은 선 길의 몇 분의 1)
//! - 넓히기(굵은 선): 경계 토막까지의 거리를 점프 플러딩으로 퍼뜨린다. 굵기에 상관없이 걸음 수는 log2 이고, 바깥 선과 꺾임 선은 따로 퍼뜨려 굵기를 따로 준다.
//! - 섞기: 그리는 영역의 화소마다 가장 가까운 경계까지의 거리로 clamp(굵기 / 2 - 거리 + 0.5, 0, 1) 만큼 덮는다. (가장자리가 부드럽고, 선의 판을 줄여도 늘인 선이 점선이 되지 않는다)
//! - 모형마다: LineDrawOptions 의 has_screen_outline 이 false 면 그 모형은 선을 내지 않고 뒤의 선만 가린다. has_crease_line 이 false 면 꺾임 선만 끈다.
//! - 번호마다 색: set_line_color 로 번호마다 선 색을 준다. (언리얼 Custom Stencil 꼴, 맞닿은 선은 앞쪽 번호의 색, 표에 없는 번호와 표가 빈 때는 set_color 의 색 그대로)
//! - 굵기: set_width 와 set_crease 의 굵기는 선 하나의 굵기다. (경계를 가운데로 양쪽에 반씩) 단위는 OutlineWidthUnit, 한 픽셀 밑으로 내리지 않는다.
//! - 깊이: 투영 행렬로 직교와 원근을 가리고, 깊이를 보기 공간 자리로 풀어 견준다. (화면 사각형처럼 클립 x, y 를 옮긴 투영도 된다)
//! - 값: set_resolution_scale 로 섞기 앞의 모든 판(선의 판, 가면, 씨앗, 넓히기 판)을 줄인다. (기본 1 은 그리는 영역 그대로, 줄이면 가는 선은 선의 판 해상도에서 덮는 몫 판 하나를 셈해 쌍선형으로 한 번 읽어 섞는다)
//! - 사용: 매 프레임 begin_line_ids(gl, 보기, 투영) → draw_mesh / draw_mesh_instanced → end_line_ids(gl) (씨앗과 넓히기까지 셈) → 툰 몸 그리기 → draw_outline(gl).
//!   begin_line_ids 는 그때의 뷰포트를 그리는 영역으로 적어 두고, 선의 판을 그 크기에 맞춰 짓는다. end_line_ids 와 draw_outline 이 프레임버퍼, 뷰포트, 상태를 돌린다.
//!   ToonDrawQueue::set_screen_outline 으로 맡기면 그리기 줄이 이 차례를 스스로 한다. (엔진 2D 그리기 사이에 끼울 때, 그 전에 Graphic 의 묶음을 내보내고 끝에 restore_render_state)
//! - 인스턴스마다의 번호는 ToonInstance 의 line_id 다. (원본 인스턴스 객체의 lineId, None 이면 공통 번호)
//! - 모프 타깃: LineDrawOptions 의 morph_weights(None 이면 모형의 기본 가중치)를 쓰는 그리기는 모프 선의 판 프로그램(TOON_MORPH_GLSL 을 뼈대보다 먼저, 툰 몸과 같은 자리와 노멀)으로 그린다.
//!   그 프로그램은 처음 모프 그리기 때 짓고, 샘플러는 유닛 22 다. 모프를 쓰지 않는 그리기는 모프를 넣기 전과 같은 프로그램이다.
//! - 카메라 상대 렌더링: begin_line_ids_with_render_origin(보기, 투영, 렌더 원점) 은 그 원점을 뺀 점을 받는 보기로 시작하고, 모형 행렬과 world_offset 에서 그 원점을 f64 로 빼서 그린다. (ToonRenderer::get_render_origin 과 같은 원점)
//!   LineDrawOptions 와 ToonInstance 의 world_offset 은 ToonDrawOptions 의 것과 같은 f64 월드 옮김이다.
//!
//! # 예제
//! 툰 화면 공간 바깥선을 한 프레임에 긋기
//! ```rust,no_run
//! use vanilla::{create_box_geometry, Matrix4, MeshBuilder, ToonDrawOptions, LineDrawOptions, OutlineWidthUnit, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
//!
//! fn draw_outlined_box(gl: &vanilla::GlContext) -> Result<(), String> {
//! 	let mut renderer = ToonRenderer::new(gl)?;
//! 	let mut outline = ScreenOutline::new(gl)?;
//! 	outline.set_width(2.0, OutlineWidthUnit::Pixel);
//! 	outline.set_crease(50.0, 1.0, 0.8);
//! 	let mut builder = MeshBuilder::new();
//! 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#e0c8a8", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
//! 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
//! 	let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 2.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
//! 	let projection_matrix = Matrix4::create_perspective(std::f64::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
//! 	let model_matrix = Matrix4::create_identity();
//! 	if outline.begin_line_ids(gl, &view_matrix, &projection_matrix) {
//! 		outline.draw_mesh(gl, &mesh, &model_matrix, 1, LineDrawOptions::default());
//! 		outline.end_line_ids(gl);
//! 	}
//! 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
//! 	renderer.draw_mesh(gl, &mesh, &model_matrix, ToonDrawOptions::default());
//! 	renderer.end_frame(gl);
//! 	outline.draw_outline(gl);
//! 	Ok(())
//! }
//! ```
//! <!-- image: toon-style.webp -->
//==============================================================================
use crate::core::reachableprogram::{self, ReachablePrograms};
use crate::core::glcontext::GlContext;
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
use crate::core::gluniform::GlUniformF64;

use crate::base::matrix4::Matrix4;
use crate::core::graphic::{GlBuffer, GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, TextureRegion, VertexInputDescriptor, WrapMode};
use crate::core::shaderprogram::ShaderProgram;
use crate::core::colorspace::{add_color_space_define, read_engine_color_space, ColorSpace};
use crate::graphics3d::toon::toonmaterial::{TOON_INSTANCE_LINE_ID_LOCATION, TOON_INSTANCE_MATRIX_NAME};
use crate::graphics3d::renderer3d::{create_shifted_matrix, draw_triangle_range, insert_instance_matrix, is_mirrored_mesh, upload_instance_values, InstanceLayout3D};
use crate::graphics3d::toon::toonrenderer::{create_mesh_instance_vertex_array, insert_instance_fade, is_sphere_in_frustum, read_active_morph_weights, read_instance_buffer_sphere, toon_morph_glsl_source, ToonInstance, ToonInstanceBuffer, ToonMesh, ToonMorphTexture, TOON_ATTRIBUTE_LOCATIONS, TOON_INSTANCE_FLOAT_COUNT};
use crate::graphics3d::toon::toonuvmotion::{uv_motion_glsl_source, ToonUvMotion};
use crate::graphics3d::toon::toondissolve::{dissolve_fragment_glsl_source, dissolve_sampler_glsl_source, dissolve_vertex_body_glsl_source, dissolve_vertex_head_glsl_source, ToonDissolve, DISSOLVE_UNIFORM_NAMES};
use crate::graphics3d::toon::toonmaterial::ToonDissolveMode;
use crate::graphics3d::jointblock::{joint_block_glsl_source, JointBlockBuffer, JointBlockBufferPool, JOINT_BLOCK_GLSL, MORPH_WEIGHT_VECTOR_COUNT};
use crate::graphics3d::lightbakescene::LightBakeModel;
use crate::graphics3d::materialbase::{CullMode, MeshMaterial};
use crate::graphics3d::GlFramebuffer;
use crate::graphics3d::shader::ShaderPassSources;
use crate::core::qualitysettings::QualityItem;

/// 선 번호의 상한. (선의 판에 14 비트로 쓴다, 0 은 빈 곳)
pub const SCREEN_OUTLINE_MAXIMUM_LINE_ID: u32 = 16383;

/// 묶음 자리마다 버텍스 어레이를 지어 둘 모형 수. (넘으면 그 자리의 것을 모두 지우고 다시, 몸 묶음 자리와 같은 값)
const LINE_BATCH_SLOT_MESH_LIMIT: usize = 8;

/// 선의 판과 씨앗 판을 묶는 텍스처 유닛. (툰 렌더러의 그림자 유닛 3 과 겹치지 않게, 섞기는 번호 색 표를 4, 선의 판을 6, 깊이를 7 에)
const LINE_TEXTURE_UNIT: u32 = 5;
const DEPTH_TEXTURE_UNIT: u32 = 6;
const LINE_COLOR_TEXTURE_UNIT: u32 = 4;
const COMPOSITE_LINE_TEXTURE_UNIT: u32 = 6;
const COMPOSITE_DEPTH_TEXTURE_UNIT: u32 = 7;
/// 모프 타깃 텍스처 유닛. (선의 판 정점 셰이더, ToonRenderer 의 모프 유닛과 같은 22)
const LINE_MORPH_TEXTURE_UNIT: u32 = 22;
/// 디졸브 마스크로 읽는 컨트롤 텍스처 유닛. (디졸브 선의 판만 쓴다, 툰 렌더러의 컨트롤 텍스처와 같은 유닛)
const LINE_CONTROL_TEXTURE_UNIT: u32 = 21;
/// 알파 시험이 읽는 텍스처의 유닛. (알파 시험 선의 판만 쓴다, 툰 렌더러의 바탕 텍스처와 얼굴 그림자 맵과 같은 유닛)
const LINE_BASE_COLOR_TEXTURE_UNIT: u32 = 4;
const LINE_OPACITY_TEXTURE_UNIT: u32 = 20;
/// 재질 판에 적는 텍스처의 유닛. (재질 텍스처를 읽는 선의 판만 쓴다, 바탕 텍스처는 위의 유닛 4, 툰 렌더러의 노멀 맵과 마스크와 그늘 색 텍스처와 같은 유닛)
const LINE_METALLIC_ROUGHNESS_TEXTURE_UNIT: u32 = 17;
const LINE_GLOSSINESS_TEXTURE_UNIT: u32 = 18;
const LINE_SPECULAR_TEXTURE_UNIT: u32 = 19;
/// 텍스처 좌표 움직임의 마스크 유닛. (움직임을 준 알파 시험 선의 판만, 몸의 UV_MOTION_MASK_TEXTURE_UNIT 과 같은 유닛)
const LINE_UV_MOTION_MASK_TEXTURE_UNIT: u32 = 29;
/// 선의 판 변형 번호의 모프 비트. (ensure_line_variant)
pub(crate) const LINE_VARIANT_MORPH: usize = 1;
/// 선의 판 변형 번호의 디졸브 비트.
pub(crate) const LINE_VARIANT_DISSOLVE: usize = 2;
/// 선의 판 변형 번호의 양면 비트. (뒷면을 그리는 재질, 노멀을 보이는 쪽으로 뒤집는다)
pub(crate) const LINE_VARIANT_DOUBLE_SIDED: usize = 4;
/// 선의 판 변형 번호의 알파 시험 비트. (몸이 버리는 화소를 선의 판에서도 버린다)
pub(crate) const LINE_VARIANT_ALPHA_TEST: usize = 8;
/// 선의 판 변형 번호의 재질 판 비트. (색 판이 둘인 프레임의 모든 그리기, 화면 공간 반사가 재질의 텍스처를 따르는 장면만)
pub(crate) const LINE_VARIANT_MATERIAL_TARGET: usize = 16;
/// 선의 판 변형 번호의 재질 텍스처 비트. (정면 반사율과 거칠기를 텍스처에서 읽어 재질 판에 적는다, 재질 판 비트와 같이 쓴다)
pub(crate) const LINE_VARIANT_MATERIAL: usize = 32;
/// 선의 판 변형 번호의 텍스처 좌표 움직임 비트. (알파 시험이 몸과 같은 자리의 바탕 텍스처를 읽는다, 알파 시험 비트와 같이 쓴다)
pub(crate) const LINE_VARIANT_UV_MOTION: usize = 64;
/// 변형 번호의 수. (일곱 비트의 합)
const LINE_VARIANT_COUNT: usize = 128;
/// 갈래를 넣은 선의 판 프로그램이 읽는 텍스처의 유닛. (샘플러 이름, 유닛)
const LINE_SAMPLER_UNIT_LIST: [(&str, u32); 8] = [("morphTexture", LINE_MORPH_TEXTURE_UNIT), ("controlTexture", LINE_CONTROL_TEXTURE_UNIT), ("baseColorTexture", LINE_BASE_COLOR_TEXTURE_UNIT), ("opacityTexture", LINE_OPACITY_TEXTURE_UNIT), ("metallicRoughnessTexture", LINE_METALLIC_ROUGHNESS_TEXTURE_UNIT), ("glossinessTexture", LINE_GLOSSINESS_TEXTURE_UNIT), ("specularTexture", LINE_SPECULAR_TEXTURE_UNIT), ("uvMotionMaskTexture", LINE_UV_MOTION_MASK_TEXTURE_UNIT)];

/// 판을 덮어쓰기 앞에 비울 값. (정수 판은 u32, 곱한 색 판은 f32)
const ZERO_CLEAR_VALUE: [u32; 4] = [0; 4];
const ZERO_CLEAR_FLOAT_VALUE: [f32; 4] = [0.0; 4];

/// 가는 선 길의 가장 큰 굵기. (그리는 영역 픽셀, 2 x sqrt(4.5) - 1 = 약 3.24)
/// - 덮는 몫이 0 보다 크려면 거리가 굵기 / 2 + 0.5 보다 작아야 한다. 이 굵기까지는 덮는 토막이 모두 화소 하나 거리(0.5, 0.71)나 두 칸 사이(1.5, 1.58)에 있고,
///   그 토막은 둘레 3 x 3 화소의 첫 경계(씨앗)에 든다. 섞기가 그 아홉을 점프 플러딩 마지막 걸음과 같은 차례로 본다. 이보다 굵으면 점프 플러딩 길로 간다. (흔히 쓰는 굵기 1.7 ~ 2.7, 기본 2 는 모두 가는 선 길)
fn thin_line_maximum_width() -> f64 {
	2.0 * 4.5f64.sqrt() - 1.0
}

/// 번호 색 표 텍스처의 너비. (선 번호 0 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID 를 128 x 128 칸에 하나씩, 번호 % 128 이 x, 번호 / 128 이 y)
const LINE_COLOR_TABLE_WIDTH: u32 = 128;

//==============================================================================
/// 굵기의 단위.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineWidthUnit {
	/// 월드 길이. (직교는 투영의 세로 배율로, 원근은 초점 거리에서 화면 픽셀로 셈해 멀수록 가늘어진다)
	World,
	/// 그리는 영역의 픽셀. (거리와 상관없이 같은 굵기)
	Pixel,
}

//==============================================================================
/// 번호를 그릴 때의 꼴. (원본 drawMesh 의 options)
///
/// # 예제
/// 바닥은 선 없이 가리기만, 결정은 꺾임 선 없이
/// ```rust,no_run
/// use vanilla::{create_box_geometry, create_octahedron_geometry, Matrix4, MeshBuilder, LineDrawOptions, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
///
/// fn draw_floor_and_crystal(gl: &vanilla::GlContext, renderer: &ToonRenderer, outline: &mut ScreenOutline) -> Option<()> {
/// 	let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
/// 	let mut floor_builder = MeshBuilder::new();
/// 	floor_builder.add_part(&create_box_geometry(6.0, 0.2, 6.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#506070", part_options);
/// 	let floor_mesh = renderer.create_mesh(gl, &floor_builder.read_arrays())?;
/// 	let mut crystal_builder = MeshBuilder::new();
/// 	crystal_builder.add_part(&create_octahedron_geometry(0.5), &Matrix4::create_translation(0.0, 0.5, 0.0), "#90d0ff", part_options);
/// 	let crystal_mesh = renderer.create_mesh(gl, &crystal_builder.read_arrays())?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(3.0, 3.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let projection_matrix = Matrix4::create_perspective(std::f64::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
/// 	if outline.begin_line_ids(gl, &view_matrix, &projection_matrix) {
/// 		outline.draw_mesh(gl, &floor_mesh, &Matrix4::create_identity(), 1, LineDrawOptions { has_screen_outline: false, ..LineDrawOptions::default() });
/// 		outline.draw_mesh(gl, &crystal_mesh, &Matrix4::create_identity(), 2, LineDrawOptions { has_crease_line: false, ..LineDrawOptions::default() });
/// 		outline.end_line_ids(gl);
/// 	}
/// 	Some(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct LineDrawOptions<'a> {
	/// 뼈대 모형의 본 행렬. (본마다 수 16, TOON_MAXIMUM_JOINTS 개까지, ToonRenderer::draw_mesh 와 같은 자세로 주고, None 이면 자세 없이 그린다)
	pub joint_matrices: Option<&'a [f32]>,
	/// 모프 타깃 가중치. (타깃 차례, ToonDrawOptions 의 morph_weights 와 같은 것을 주고, None 이면 모형의 기본 가중치, 원본 morphWeights)
	pub morph_weights: Option<&'a [f32]>,
	/// 화면 밖이면 건너뛸지. (경계 구가 절두체 밖이면 그리지 않는다, 기본 true)
	pub is_culled: bool,
	/// 몸 번호 버퍼의 일부만. (부품에 다른 번호를 줄 때, 시작 번호와 수, 수가 None 이면 끝까지)
	pub index_start: usize,
	/// 몸 번호 버퍼에서 그릴 수. (None 이면 index_start 부터 끝까지)
	pub index_count: Option<usize>,
	/// 감기를 뒤집어 그릴지. (None 이면 모형 행렬의 행렬식이 음수일 때, 인스턴스는 None 이면 뒤집지 않음)
	pub is_mirrored: Option<bool>,
	/// 바깥 선을 낼지. (false 면 선은 내지 않고 뒤의 선만 가린다)
	pub has_screen_outline: bool,
	/// 꺾임 선을 낼지.
	pub has_crease_line: bool,
	/// 모형 행렬 앞에 거는 f64 월드 옮김. ([x, y, z], None 이면 없음, ToonDrawOptions 의 world_offset 과 같은 것, 원본 worldOffset)
	pub world_offset: Option<[f64; 3]>,
	/// 디졸브가 녹는 차례를 읽는 곳. (ToonDrawOptions 의 dissolve_mode 와 같은 것을 주면 몸이 녹은 자리에 선이 남지 않는다, 기본 None 이면 끔, 원본 dissolveMode)
	pub dissolve_mode: ToonDissolveMode,
	/// 디졸브 진행. (0 ~ 1, 기본 0, 원본 dissolveAmount)
	pub dissolve_amount: f64,
	/// 녹는 경계의 부드러움. (기본 0.01, 원본 dissolveFeather)
	pub dissolve_feather: f64,
	/// 디졸브 원점. (기본 [0, 0, 0], 원본 dissolveOrigin)
	pub dissolve_origin: [f64; 3],
	/// 디졸브 방향. (기본 [0, 1, 0], 원본 dissolveDirection)
	pub dissolve_direction: [f64; 3],
	/// 디졸브 잡음의 세기. (기본 0, 원본 dissolveNoiseStrength)
	pub dissolve_noise_strength: f64,
	/// 디졸브 잡음 자리의 배. (기본 8, 원본 dissolveNoiseScale)
	pub dissolve_noise_scale: f64,
	/// 컨트롤 텍스처. (dissolve_mode 가 Mask 일 때 A 를 읽는다, None 이면 흰색, 원본 controlTexture)
	pub control_texture: Option<GlTexture>,
	/// 마스크와 바탕 텍스처의 텍스처 좌표 옮김. ([u 옮김, v 옮김, u 배, v 배], 기본 [0, 0, 1, 1], 원본 uvTransform)
	pub uv_transform: [f64; 4],
	/// 마스크와 툰 바탕 텍스처의 상자 투영 배. (0 이면 끔, 원본 boxProjectionScale)
	pub box_projection_scale: f64,
	/// 셰이더를 든 재질. (ToonDrawOptions 의 mesh_material 과 같은 것을 주면 양면 재질의 뒷면을 그리고 재질의 알파 문턱으로 구멍을 뚫는다, None 이면 툰, 원본 material)
	pub mesh_material: Option<&'a dyn MeshMaterial>,
	/// 불투명도가 그보다 작은 화소를 버린다. (ToonDrawOptions 의 alpha_cutoff 와 같은 것, 0 이면 셰이더를 든 재질의 문턱, 원본 alphaCutoff)
	pub alpha_cutoff: f64,
	/// 알파 시험이 보는 불투명도. (기본 1, 원본 alpha)
	pub alpha: f64,
	/// 알파 시험이 알파를 읽는 틴트 색. ([r, g, b, a], 기본 흰색, 원본 tintColor)
	pub tint_color: [f64; 4],
	/// 알파 시험이 읽는 바탕색 텍스처. (None 이면 셰이더를 든 재질의 것, 툰이면 흰색, 원본 baseColorTexture)
	pub base_color_texture: Option<GlTexture>,
	/// 면 버리기. (ToonDrawOptions 의 cull_mode 와 같은 것, None 이면 셰이더를 든 재질의 것, 재질도 없으면 Back, 원본 cullMode)
	pub cull_mode: Option<CullMode>,
	/// 화면 공간 반사를 섞는 몫. (ToonDrawOptions 의 screen_reflection 과 같은 것, 0 이하면 재질 판에 재질의 텍스처를 읽지 않는다, 기본 None, 원본 screenReflection)
	pub screen_reflection: Option<f64>,
	/// 재질 판에 적는 금속과 거칠기 텍스처. (None 이면 셰이더를 든 재질의 것, 스트리밍 텍스처면 지금 단계의 것을 준다)
	pub metallic_roughness_texture: Option<GlTexture>,
	/// 재질 판에 적는 글로시니스 텍스처. (None 이면 셰이더를 든 재질의 것)
	pub glossiness_texture: Option<GlTexture>,
	/// 재질 판에 적는 스페큘러 텍스처. (None 이면 셰이더를 든 재질의 것)
	pub specular_texture: Option<GlTexture>,
}

impl Default for LineDrawOptions<'_> {
	//==============================================================================
	/// 기본값. (거르기 켬, 몸 전체, 바깥 선과 꺾임 선 켬, 디졸브 끔, 앞면만, 알파 시험 끔)
	//==============================================================================
	fn default() -> Self {
		LineDrawOptions { joint_matrices: None, morph_weights: None, is_culled: true, index_start: 0, index_count: None, is_mirrored: None, has_screen_outline: true, has_crease_line: true, world_offset: None, dissolve_mode: ToonDissolveMode::None, dissolve_amount: 0.0, dissolve_feather: 0.01, dissolve_origin: [0.0; 3], dissolve_direction: [0.0, 1.0, 0.0], dissolve_noise_strength: 0.0, dissolve_noise_scale: 8.0, control_texture: None, uv_transform: [0.0, 0.0, 1.0, 1.0], box_projection_scale: 0.0, mesh_material: None, alpha_cutoff: 0.0, alpha: 1.0, tint_color: [1.0; 4], base_color_texture: None, screen_reflection: None, metallic_roughness_texture: None, glossiness_texture: None, specular_texture: None, cull_mode: None }
	}
}

//==============================================================================
/// 이번 프레임의 바깥선 길. (원본 outlinePath 의 "none", "thin", "thinScaled", "jumpFlood")
///
/// # 예제
/// 가는 선 길로 갔는지 읽기
/// ```rust,no_run
/// use vanilla::{OutlinePath, ScreenOutline};
///
/// fn is_thin_path(outline: &ScreenOutline) -> bool {
/// 	match outline.get_line_target() {
/// 		Some(line_target) => matches!(line_target.outline_path, OutlinePath::Thin | OutlinePath::ThinScaled),
/// 		None => false,
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlinePath {
	/// 긋지 않음. (굵기가 둘 다 0 이라 선의 판만 남겼거나 아직 end_line_ids 전)
	None,
	/// 가는 선. (씨앗 쪽 판 하나와 섞기 하나, 굵기가 약 3.24 선의 판 픽셀 이하)
	Thin,
	/// 줄인 선의 판의 가는 선. (선의 판 해상도에서 덮는 몫 판 하나를 셈하고 쌍선형으로 한 번 읽어 섞는다)
	ThinScaled,
	/// 굵은 선. (씨앗, 모으기, 넓히기 걸음, 섞기)
	JumpFlood,
}

//==============================================================================
/// 선의 판. (선의 판 해상도의 노멀과 번호 RGBA8, 깊이 24, 가는 선의 씨앗 쪽 판 R8UI, 굵은 선을 그을 때 짓는 씨앗 RGBA16UI 와 넓히기 판 RGBA16UI 둘, jump_flood_index 는 넓히기를 마친 쪽)
///
/// # 예제
/// 선의 판과 넓히기 판의 크기 읽기
/// ```rust,no_run
/// use vanilla::ScreenOutline;
///
/// fn print_line_target(outline: &ScreenOutline) {
/// 	if let Some(line_target) = outline.get_line_target() {
/// 		println!("line {} x {}, jump flood {} x {}", line_target.width, line_target.height, line_target.jump_flood_width, line_target.jump_flood_height);
/// 	}
/// }
/// ```
//==============================================================================
pub struct LineTarget {
	/// 선의 판 프레임버퍼. (노멀과 번호 텍스처, 깊이 텍스처)
	pub framebuffer: GlFramebuffer,
	/// 노멀과 번호 텍스처. (RGBA8, 노멀은 팔면체로 접어 rg, 번호와 꼴은 ba)
	pub line_texture: GlTexture,
	/// 깊이 텍스처. (깊이 24)
	pub depth_texture: GlTexture,
	/// 가는 선의 씨앗 쪽 판 프레임버퍼.
	pub edge_mask_framebuffer: GlFramebuffer,
	/// 가는 선의 씨앗 쪽 판. (R8UI, 아래 3 비트 바깥 선, 위 3 비트 꺾임 선의 첫 경계 쪽 0 없음, 1 오른쪽, 2 왼쪽, 3 위, 4 아래)
	pub edge_mask_texture: GlTexture,
	/// 씨앗 판 프레임버퍼. (굵은 선을 처음 그을 때 짓는다, 그 전에는 None)
	pub seed_framebuffer: Option<GlFramebuffer>,
	/// 씨앗 텍스처. (RGBA16UI, rg 는 바깥 선, ba 는 꺾임 선, 굵은 선을 긋기 전에는 None)
	pub seed_texture: Option<GlTexture>,
	/// 넓히기 판 프레임버퍼 둘. (번갈아 쓴다, 굵은 선을 긋기 전에는 빔)
	pub jump_flood_framebuffers: Vec<GlFramebuffer>,
	/// 넓히기 판 텍스처 둘. (RGBA16UI, 굵은 선을 긋기 전에는 빔)
	pub jump_flood_textures: Vec<GlTexture>,
	/// 넓히기를 마친 쪽. (jump_flood_textures 의 차례, 0 이나 1, 넓히지 않았으면 None, 원본 -1)
	pub jump_flood_index: Option<usize>,
	/// 줄인 선의 판의 가는 선 덮는 몫 프레임버퍼. (줄여 가는 선을 처음 그을 때 짓는다, 그 전에는 None)
	pub coverage_framebuffer: Option<GlFramebuffer>,
	/// 줄인 선의 판의 가는 선 덮는 몫 판. (RGBA8 곱한 색, 쌍선형, 줄여 가는 선을 긋기 전에는 None)
	pub coverage_texture: Option<GlTexture>,
	/// 이번 프레임의 길. (end_line_ids 가 정한다)
	pub outline_path: OutlinePath,
	/// 선의 판과 재질 판을 색 판 둘로 묶은 프레임버퍼. (재질 판을 처음 그릴 때 짓는다, 그 전에는 None, 원본 materialFramebuffer)
	pub material_framebuffer: Option<GlFramebuffer>,
	/// 재질 판. (RGBA8, rgb 정면 반사율, a 는 거칠기 7 비트와 금속인지 1 비트, 처음 그리기 전에는 None, 원본 materialTexture)
	pub material_texture: Option<GlTexture>,
	/// 이번 프레임에 재질 판을 그렸는지. (원본 isMaterialDrawn)
	pub is_material_drawn: bool,
	/// 선의 판 너비. (그리는 영역 x set_resolution_scale 의 몫, 픽셀)
	pub width: i32,
	/// 선의 판 높이. (그리는 영역 x set_resolution_scale 의 몫, 픽셀)
	pub height: i32,
	/// 넓히기 판 너비. (선의 판과 같다, 픽셀)
	pub jump_flood_width: i32,
	/// 넓히기 판 높이. (선의 판과 같다, 픽셀)
	pub jump_flood_height: i32,
}

//==============================================================================
/// 갈래를 넣은 선의 판 프로그램 칸. (원본 #lineVariants 의 칸)
//==============================================================================
struct LineVariant {
	program: ShaderProgram,
	/// 올린 instanced, instanceLineIds, skinned, lineFlags. (같으면 건너뜀, begin_line_ids 가 잊는다)
	uniform_values: [f32; 4],
	/// 이번 프레임 보기와 투영을 아직 안 올렸는지.
	is_frame_dirty: bool,
	/// 올린 instanceOrigin. (새 프로그램의 유니폼은 0 이다)
	instance_origin: [f64; 3],
}

//==============================================================================
/// 선의 판 자동 인스턴싱 묶음 자리. (원본 #batchSlots 의 칸)
//==============================================================================
struct LineBatchSlot {
	buffer: GlBuffer,
	values: Vec<f32>,
	count: usize,
	/// 모형 번호마다 몸 버텍스 어레이.
	vertex_arrays: Vec<(u64, GlVertexArray)>,
}

//==============================================================================
/// 이번 프레임의 카메라. (원본 #frame)
//==============================================================================
#[derive(Clone, Copy)]
struct LineFrame {
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	frustum_planes: [[f64; 4]; 6],
	is_perspective: bool,
	viewport: [i32; 4],
}

//==============================================================================
/// 앞의 그리기 상태.
//==============================================================================
struct SavedState {
	is_blend_enabled: bool,
	is_depth_test_enabled: bool,
	is_cull_face_enabled: bool,
	is_scissor_test_enabled: bool,
	depth_mask: bool,
	depth_function: i32,
	front_face: i32,
	blend_source_rgb: i32,
	blend_destination_rgb: i32,
	blend_source_alpha: i32,
	blend_destination_alpha: i32,
	clear_color: [f32; 4],
	program: Option<GlProgram>,
	vertex_array: Option<GlVertexArray>,
	viewport: [i32; 4],
	framebuffer: Option<GlFramebuffer>,
}

//==============================================================================
/// 화면 공간 바깥선. (머리말 참고, 옛 이름 ToonScreenOutline 은 같은 타입)
///
/// # 예제
/// 꺾임 선 없이 실루엣만 굵게
/// ```rust,no_run
/// use vanilla::{OutlineWidthUnit, ScreenOutline};
///
/// fn create_silhouette_outline(gl: &vanilla::GlContext) -> Result<ScreenOutline, String> {
/// 	let mut outline = ScreenOutline::new(gl)?;
/// 	outline.set_color([0.1, 0.08, 0.12, 1.0]);
/// 	outline.set_width(3.0, OutlineWidthUnit::Pixel);
/// 	outline.set_crease(180.0, 1.0, 1.0);
/// 	outline.set_resolution_scale(0.5);
/// 	Ok(outline)
/// }
/// ```
//==============================================================================
pub struct ScreenOutline {
	line_program: ShaderProgram,
	/// 모프, 디졸브, 양면, 알파 시험을 넣은 선의 판 프로그램. (원본 #lineVariants, 자리는 LINE_VARIANT_ 비트의 합, 0 은 쓰지 않는다, 처음 그런 그리기 때 짓는다, 짓지 못하면 Err 를 기억해 그 갈래 없이 그린다)
	line_variants: Box<[Option<Result<LineVariant, String>>]>,
	/// 행렬 조각이 있는 인스턴스 꼴의 선의 판 프로그램. (원본 #layoutLineVariants, 열쇠는 꼴 번호와 변형 번호, 처음 그런 그리기 때 짓는다)
	layout_line_variants: std::collections::HashMap<(u32, usize), Result<LineVariant, String>>,
	/// 미리 짓기가 컴파일을 맡겨 둔 선의 판 프로그램. (원본 #pendingLinePrograms, 같은 자리, ToonRenderer::prewarm_draw_queue, 처음 그런 그리기나 prepare_morph_program, prepare_dissolve_program 이 끝내 쓴다)
	pending_line_programs: Box<[Option<ShaderProgram>]>,
	/// 디졸브 마스크나 알파 시험의 텍스처를 주지 않은 그리기의 흰 텍스처. (처음 그런 그리기 때 짓는다)
	white_texture: Option<GlTexture>,
	/// 이번 프레임의 보기와 투영. (모프, 디졸브 선의 판에 올린다)
	line_view_projection_matrix: Matrix4,
	seed_program: ShaderProgram,
	seed_gather_program: ShaderProgram,
	jump_flood_program: ShaderProgram,
	composite_program: ShaderProgram,
	/// 가는 선의 씨앗 쪽 판 고르기.
	edge_mask_program: ShaderProgram,
	/// 가는 선을 한 패스로 섞기.
	thin_composite_program: ShaderProgram,
	/// 줄인 선의 판에서 가는 선의 덮는 몫 셈하기.
	thin_coverage_program: ShaderProgram,
	/// 덮는 몫 판을 쌍선형으로 읽어 섞기.
	coverage_blit_program: ShaderProgram,
	empty_vertex_array: GlVertexArray,
	line_target: Option<LineTarget>,
	color: [f64; 4],
	width: f64,
	width_unit: OutlineWidthUnit,
	focus_distance: f64,
	depth_threshold: f64,
	/// 깊이 문턱에 더하는 오차 여유의 배율. (잰 오차의 몇 배)
	depth_margin: f64,
	crease_cosine: f64,
	crease_width: f64,
	crease_opacity: f64,
	resolution_scale: f64,
	/// 이번 프레임의 선의 판을 몫과 상관없이 그리는 영역 크기로 그릴지. (그리기 줄이 정한다, 원본 #isFullResolutionRequired)
	is_full_resolution_required: bool,
	/// 선의 판 몫이 품질 항목 OutlineResolutionScale 을 따르는지. (처음 따름, set_resolution_scale 을 부르면 끈다)
	is_resolution_scale_quality_following: bool,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 다음 begin_line_ids 에서 다시 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	is_hdr_output: bool,
	frame: Option<LineFrame>,
	/// 이번 프레임의 렌더 원점. (원본 #renderOrigin, 카메라 상대 렌더링, None 이면 월드 원점)
	render_origin: Option<[f64; 3]>,
	/// 선의 판 프로그램에 올린 instanceOrigin. (원본 #lineInstanceOrigin, GL 처음 값 0)
	line_instance_origin: [f64; 3],
	saved_state: Option<SavedState>,
	is_drawing_line_ids: bool,
	/// 이번 프레임에 재질 판을 같이 그리는지. (원본 #isMaterialDrawn, begin_line_ids_with_material)
	is_material_drawn: bool,
	/// 다음 그리기의 텍스처 좌표 움직임. (set_uv_motion)
	uv_motion: Option<ToonUvMotion>,
	instance_data: Vec<f32>,
	/// 자동 인스턴싱 묶음 자리. (원본 #batchSlots, 그리기 줄이 프레임마다 같은 차례로 주고 값이 같으면 다시 올리지 않는다)
	batch_slots: Vec<LineBatchSlot>,
	/// 선의 판에 올린 instanced, instanceLineIds, skinned, lineFlags. (같으면 건너뜀, begin_line_ids 가 잊는다)
	line_uniform_values: Cell<[f32; 4]>,
	drawn_distance_sum: f64,
	drawn_distance_count: u32,
	line_widths: [f64; 2],
	line_color_table: Vec<u8>,
	line_color_count: u32,
	line_color_texture: Option<GlTexture>,
	/// 뼈 행렬 유니폼 블록의 버퍼. (JointBlock, 렌더러의 버퍼를 빌리지 않는 그리기)
	joint_block_buffer: JointBlockBuffer,
	/// 스킨 모형의 뼈 행렬 버퍼를 빌릴 렌더러의 모음과 그 프레임 번호. (원본 #jointBlockRenderer, 그리기 줄이 선의 판을 그리는 동안만, set_joint_block_source)
	joint_block_source: Option<(Rc<JointBlockBufferPool>, u64)>,
	is_line_color_table_dirty: bool,
	/// 색 공간. (원본 #colorSpace, 생성 때 정함, HDR 출력에서 선 색을 선형으로 바꾸는 곡선)
	color_space: ColorSpace,
}

//==============================================================================
/// 화면 공간 바깥선을 지을 때의 꼴. (원본 생성 options)
///
/// # 예제
/// 선형 색 공간으로 짓기
/// ```rust,no_run
/// use vanilla::{ColorSpace, ScreenOutline, ScreenOutlineOptions};
///
/// fn create_linear_outline(gl: &vanilla::GlContext) -> Result<ScreenOutline, String> {
/// 	ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space: ColorSpace::Linear })
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenOutlineOptions {
	/// 색 공간. (원본 colorSpace, 기본은 엔진의 색 공간, ToonRenderer 와 같은 값)
	pub color_space: ColorSpace,
}

impl Default for ScreenOutlineOptions {
	//==============================================================================
	/// 기본값. (색 공간은 엔진의 것)
	//==============================================================================
	fn default() -> Self {
		ScreenOutlineOptions { color_space: read_engine_color_space() }
	}
}

//==============================================================================
/// f64 배열을 바이트로 본다. (GL 버퍼 업로드용)
//==============================================================================
fn float_slice_to_bytes(values: &[f32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// 보기와 투영 행렬에서 절두체의 면 여섯. (ToonRenderer 와 같은 셈, ax + by + cz + d >= 0 이 안쪽)
//==============================================================================
fn extract_frustum_planes(matrix: &Matrix4) -> [[f64; 4]; 6] {
	let elements = matrix.read_elements();
	let row = |row_index: usize| [elements[row_index], elements[4 + row_index], elements[8 + row_index], elements[12 + row_index]];
	let row0 = row(0);
	let row1 = row(1);
	let row2 = row(2);
	let row3 = row(3);
	let combine = |first: [f64; 4], second: [f64; 4], sign: f64| [first[0] + second[0] * sign, first[1] + second[1] * sign, first[2] + second[2] * sign, first[3] + second[3] * sign];
	let mut planes = [combine(row3, row0, 1.0), combine(row3, row0, -1.0), combine(row3, row1, 1.0), combine(row3, row1, -1.0), combine(row3, row2, 1.0), combine(row3, row2, -1.0)];
	for plane in planes.iter_mut() {
		let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
		if length > 0.0 {
			for value in plane.iter_mut() {
				*value /= length;
			}
		}
	}
	planes
}

//==============================================================================
/// 점프 플러딩의 걸음 목록. (씨앗을 reach 화소까지 넓히는 데 드는 걸음, 큰 것부터 반씩 줄여 1 까지)
/// - 걸음 k, k/2, ..., 1 은 씨앗을 2k - 1 화소까지 옮긴다. (Rong, Tan 2006)
///
/// # 인자
/// - `reach`: 씨앗을 옮길 거리. (선의 판 픽셀)
///
/// # 돌려줌
/// 큰 것부터 1 까지의 걸음.
///
/// # 예제
/// 4 화소까지 넓히는 걸음
/// ```rust
/// use vanilla::read_jump_flood_steps;
///
/// assert_eq!(read_jump_flood_steps(4.0), vec![4, 2, 1]);
/// ```
//==============================================================================
pub fn read_jump_flood_steps(reach: f64) -> Vec<i32> {
	let distance = (reach.ceil() as i32).max(1);
	let mut step = 1;
	while step * 2 - 1 < distance {
		step *= 2;
	}
	let mut steps = Vec::new();
	while step >= 1 {
		steps.push(step);
		step /= 2;
	}
	steps
}

//==============================================================================
/// 가는 선의 덮는 몫을 줄인 선의 판 해상도에서 한 번 셈하는 프로그램의 소스. (가는 선 섞기 셰이더와 같은 셈, discard 대신 0 을 쓴다)
//==============================================================================
fn add_coverage_pass_define(source: &str) -> String {
	match source.find('\n') {
		Some(line_end) => {
			let mut result = String::with_capacity(source.len() + 32);
			result.push_str(&source[..line_end + 1]);
			result.push_str("#define VANILLA_COVERAGE_PASS\n");
			result.push_str(&source[line_end + 1..]);
			result
		}
		None => {
			String::from(source)
		}
	}
}

//==============================================================================
/// 선 굵기 셈. ([바깥 선, 꺾임 선] 의 그리는 영역 픽셀, 0 이 아니면 한 픽셀 밑으로 내리지 않음, 원근의 월드 굵기는 초점 거리에서)
//==============================================================================
fn compute_line_widths(widths: [f64; 2], width_unit: OutlineWidthUnit, viewport_height: i32, projection_scale: f64, is_perspective: bool, focus_distance: f64) -> [f64; 2] {
	let mut pixels_per_unit = 1.0;
	if width_unit == OutlineWidthUnit::World {
		pixels_per_unit = viewport_height as f64 * 0.5 * projection_scale;
		if is_perspective {
			pixels_per_unit /= focus_distance.max(0.001);
		}
	}
	let to_pixels = |width: f64| if width > 0.0 { (width * pixels_per_unit).max(1.0) } else { 0.0 };
	[to_pixels(widths[0]), to_pixels(widths[1])]
}

impl ScreenOutline {
	//==============================================================================
	/// 셰이더 소스. ((정점, 조각) 아홉 벌: 번호, 씨앗, 모으기, 넓히기, 섞기, 가는 선의 씨앗 쪽 판, 가는 선 섞기, 줄인 판의 가는 선 덮는 몫, 덮는 몫 판 섞기, is_morphed 면 모프 선의 판을 더해 열)
	///
	/// # 인자
	/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, Linear 면 섞기 셰이더에 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다)
	/// - `is_morphed`: 모프 타깃을 거는 선의 판도 넣을지. (원본 기본 false, true 면 끝에 하나 더해 열, 어트리뷰트 자리는 번호 셰이더와 같다)
	///
	/// # 돌려줌
	/// (정점 셰이더, 조각 셰이더) 아홉이나 열. (번호, 씨앗, 모으기, 넓히기, 섞기, 가는 선의 씨앗 쪽 판, 가는 선 섞기, 줄인 판의 가는 선 덮는 몫, 덮는 몫 판 섞기, is_morphed 면 모프 선의 판, 번호 셰이더의 어트리뷰트 자리는 TOON_ATTRIBUTE_LOCATIONS)
	///
	/// # 예제
	/// 표정(모프 타깃)을 쓰는 장면은 모프 선의 판까지 넣기
	/// ```rust
	/// use vanilla::{ColorSpace, ScreenOutline};
	///
	/// let sources = ScreenOutline::read_program_sources(ColorSpace::Gamma, true);
	/// assert_eq!(sources.len(), 10);
	/// assert!(sources[9].0.contains("applyMorphTargets"));
	/// assert_eq!(ScreenOutline::read_program_sources(ColorSpace::Gamma, false).len(), 9);
	/// ```
	//==============================================================================
	pub fn read_program_sources(color_space: ColorSpace, is_morphed: bool) -> Vec<(String, String)> {
		let mut source_list = vec![
			(String::from(LINE_VERTEX_SHADER), String::from(LINE_FRAGMENT_SHADER)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), String::from(SEED_FRAGMENT_SHADER)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), String::from(SEED_GATHER_FRAGMENT_SHADER)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), String::from(JUMP_FLOOD_FRAGMENT_SHADER)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), add_color_space_define(COMPOSITE_FRAGMENT_SHADER, color_space)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), String::from(EDGE_MASK_FRAGMENT_SHADER)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), add_color_space_define(THIN_COMPOSITE_FRAGMENT_SHADER, color_space)),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), add_coverage_pass_define(&add_color_space_define(THIN_COMPOSITE_FRAGMENT_SHADER, color_space))),
			(String::from(SCREEN_TRIANGLE_VERTEX_SHADER), String::from(COVERAGE_BLIT_FRAGMENT_SHADER)),
		];
		if is_morphed {
			source_list.push((String::from(LINE_MORPH_VERTEX_SHADER), String::from(LINE_FRAGMENT_SHADER)));
		}
		source_list
	}

	//==============================================================================
	/// 디졸브 선의 판 셰이더 소스. (디졸브를 켠 그리기를 선의 판에 그리는 프로그램, ShaderWarmer 로 미리 링크할 때, read_program_sources 의 첫째나 모프 선의 판의 디졸브 짝, 원본 readDissolveProgramSources)
	///
	/// # 인자
	/// - `is_morphed`: 모프 타깃을 거는 선의 판인지. (원본 기본 false)
	///
	/// # 돌려줌
	/// (정점 셰이더, 조각 셰이더). (어트리뷰트 자리는 번호 셰이더와 같다, 원본은 하나를 담은 배열)
	///
	/// # 예제
	/// ```rust
	/// use vanilla::ScreenOutline;
	///
	/// let (vertex_source, fragment_source) = ScreenOutline::read_dissolve_program_sources(false);
	/// assert!(vertex_source.contains("dissolvePosition") && fragment_source.contains("discard"));
	/// assert!(ScreenOutline::read_dissolve_program_sources(true).0.contains("applyMorphTargets"));
	/// ```
	//==============================================================================
	pub fn read_dissolve_program_sources(is_morphed: bool) -> (String, String) {
		let (vertex_shader, fragment_shader) = read_line_variant_sources(read_line_variant_index(is_morphed, true, false, false));
		(vertex_shader.into_owned(), fragment_shader.into_owned())
	}

	//==============================================================================
	/// 양면이나 알파 시험을 넣은 선의 판 셰이더 소스 반환. (원본 readSurfaceProgramSources, 뒷면을 그리는 재질이나 알파 문턱을 준 그리기를 선의 판에 그리는 프로그램, ShaderWarmer 로 미리 링크할 때)
	///
	/// # 인자
	/// - `is_double_sided`: 뒷면을 그리는지. (그리기 꼴의 cull_mode 나 재질의 면 버리기가 Back 이 아닌 것)
	/// - `is_alpha_tested`: 알파 문턱(alpha_cutoff)을 준 그리기인지.
	/// - `is_morphed`: 모프 타깃도 거는지. (원본 기본 false)
	/// - `is_dissolved`: 디졸브도 넣는지. (원본 기본 false)
	///
	/// # 돌려줌
	/// (정점 셰이더, 조각 셰이더) 소스.
	///
	/// # 예제
	/// 양면 나뭇잎을 쓰는 장면의 선의 판을 미리 링크할 목록에 넣기
	/// ```rust
	/// use vanilla::ScreenOutline;
	///
	/// let (vertex_source, fragment_source) = ScreenOutline::read_surface_program_sources(true, true, false, false);
	/// assert!(vertex_source.contains("alphaTestUv"));
	/// assert!(fragment_source.contains("gl_FrontFacing") && fragment_source.contains("discard"));
	/// ```
	//==============================================================================
	pub fn read_surface_program_sources(is_double_sided: bool, is_alpha_tested: bool, is_morphed: bool, is_dissolved: bool) -> (String, String) {
		let (vertex_shader, fragment_shader) = read_line_variant_sources(read_line_variant_index(is_morphed, is_dissolved, is_double_sided, is_alpha_tested));
		(vertex_shader.into_owned(), fragment_shader.into_owned())
	}

	//==============================================================================
	/// 재질 판도 같이 적는 선의 판 셰이더 소스 반환. (원본 readMaterialProgramSources, 화면 공간 반사가 재질의 거칠기와 금속 텍스처를 따르는 프레임에 선의 판을 그리는 프로그램)
	///
	/// # 인자
	/// - `is_textured`: 재질의 텍스처를 읽는 그리기인지. (false 면 그 프레임의 다른 그리기)
	/// - `is_double_sided`: 뒷면을 그리는 재질인지.
	/// - `is_alpha_tested`: 알파 문턱을 준 그리기인지.
	/// - `is_morphed`: 모프 타깃도 거는지.
	/// - `is_dissolved`: 디졸브도 넣는지.
	///
	/// # 돌려줌
	/// (정점, 조각) 소스.
	///
	/// # 예제
	/// 거칠기 텍스처를 쓰는 바닥을 비추는 장면의 선의 판을 미리 링크할 목록에 넣기
	/// ```rust
	/// use vanilla::ScreenOutline;
	///
	/// let (vertex_source, fragment_source) = ScreenOutline::read_material_program_sources(true, false, false, false, false);
	/// assert!(vertex_source.contains("materialUv"));
	/// assert!(fragment_source.contains("metallicRoughnessTexture"));
	/// ```
	//==============================================================================
	pub fn read_material_program_sources(is_textured: bool, is_double_sided: bool, is_alpha_tested: bool, is_morphed: bool, is_dissolved: bool) -> (String, String) {
		let (vertex_shader, fragment_shader) = read_line_variant_sources(read_line_variant_index(is_morphed, is_dissolved, is_double_sided, is_alpha_tested) | LINE_VARIANT_MATERIAL_TARGET | if is_textured { LINE_VARIANT_MATERIAL } else { 0 });
		(vertex_shader.into_owned(), fragment_shader.into_owned())
	}

	//==============================================================================
	/// 지을 수 있는 프로그램을 모두 셰이더 적기에 알리기. (지을 때의 아홉과 선의 판 변형)
	/// - 품질이 켜는 모서리 어둠과 깊이 림과 화면 공간 반사도 이것을 미리 그리기로 쓴다. 그때 무엇이 담길지는 적는 실행이 모르므로 변형을 모두 적는다. (작은 셰이더다)
	/// - 재질 텍스처(LINE_VARIANT_MATERIAL)는 재질 판(LINE_VARIANT_MATERIAL_TARGET)과, 텍스처 좌표의 움직임(LINE_VARIANT_UV_MOTION)은 알파 시험(LINE_VARIANT_ALPHA_TEST)과 함께만 쓴다.
	//==============================================================================
	pub(crate) fn note_reachable_programs(programs: &ReachablePrograms, color_space: ColorSpace) {
		for (index, (vertex_shader, fragment_shader)) in ScreenOutline::read_program_sources(color_space, false).iter().enumerate() {
			programs.add(&format!("ScreenOutline [{}]", index), vertex_shader, fragment_shader);
		}
		let is_reachable = |variant_index: &usize| (variant_index & LINE_VARIANT_MATERIAL == 0 || variant_index & LINE_VARIANT_MATERIAL_TARGET != 0) && (variant_index & LINE_VARIANT_UV_MOTION == 0 || variant_index & LINE_VARIANT_ALPHA_TEST != 0);
		for variant_index in (1..LINE_VARIANT_COUNT).filter(is_reachable) {
			let (vertex_shader, fragment_shader) = read_line_variant_sources(variant_index);
			programs.add(&format!("ScreenOutline/line {:b}", variant_index), &vertex_shader, &fragment_shader);
		}
	}

	//==============================================================================
	/// 행렬 조각이 있는 인스턴스 꼴의 그리기 하나가 지을 수 있는 선의 판을 셰이더 적기에 알리기. (품질이 켜는 깊이 먼저 그리기도 선의 판이라 재질 판이 있는 것과 없는 것 둘, 그 꼴이 아니면 아무것도 하지 않는다)
	///
	/// # 인자
	/// - `options`: 선 그리기 꼴.
	/// - `is_uv_moved`: 텍스처 좌표의 움직임이 있는지.
	/// - `is_morphed`: 모프 타깃을 넣어 그리는지.
	/// - `instance_layout`: 인스턴스 버퍼의 꼴.
	//==============================================================================
	pub(crate) fn note_reachable_instance_programs(options: &LineDrawOptions, is_uv_moved: bool, is_morphed: bool, instance_layout: &InstanceLayout3D) {
		if instance_layout.get_matrix_chunk().is_empty() {
			return;
		}
		let is_dissolved = ToonDissolve::from_line_options(options).read_amount() > 0.0;
		for is_material_drawn in [false, true] {
			let variant_index = read_line_variant_index(is_morphed, is_dissolved, false, false) | read_line_surface_variant(read_line_cull_mode(options), options.mesh_material, options.alpha_cutoff, is_uv_moved, options.screen_reflection, is_material_drawn);
			reachableprogram::note_once(("ScreenOutline/instance", instance_layout.get_id(), variant_index), |programs| {
				let (vertex_shader, fragment_shader) = insert_line_instance_matrix(read_line_variant_sources(variant_index), instance_layout, is_morphed);
				programs.add(&format!("ScreenOutline/line {:b} instance", variant_index), &vertex_shader, &fragment_shader);
			});
		}
	}

	//==============================================================================
	/// 생성. (아홉 프로그램과 빈 버텍스 어레이를 짓는다, 선의 판은 첫 begin_line_ids 에서, 색 공간은 엔진의 것)
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	///
	/// # 돌려줌
	/// 새 화면 공간 바깥선. 셰이더를 짓지 못하거나 버텍스 어레이를 못 만들면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext) -> Result<ScreenOutline, String> {
		ScreenOutline::new_with_options(gl, ScreenOutlineOptions::default())
	}

	//==============================================================================
	/// 꼴을 주어 생성. (원본 new ScreenOutline(gl, options))
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	/// - `options`: 색 공간. (ScreenOutlineOptions, HDR 출력에서 선 색을 선형으로 바꾸는 곡선)
	///
	/// # 돌려줌
	/// 새 화면 공간 바깥선. 셰이더를 짓지 못하거나 버텍스 어레이를 못 만들면 Err(오류 글).
	//==============================================================================
	pub fn new_with_options(gl: &GlContext, options: ScreenOutlineOptions) -> Result<ScreenOutline, String> {
		reachableprogram::note_once(("ScreenOutline", options.color_space), |programs| ScreenOutline::note_reachable_programs(programs, options.color_space));
		let joint_block_buffer = JointBlockBuffer::new(gl)?;
		let line_program = ShaderProgram::create_with_attribute_locations(gl, LINE_VERTEX_SHADER, LINE_FRAGMENT_SHADER, &read_line_attribute_locations())?;
		let seed_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, SEED_FRAGMENT_SHADER)?;
		let seed_gather_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, SEED_GATHER_FRAGMENT_SHADER)?;
		let jump_flood_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, JUMP_FLOOD_FRAGMENT_SHADER)?;
		let composite_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, &add_color_space_define(COMPOSITE_FRAGMENT_SHADER, options.color_space))?;
		let edge_mask_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, EDGE_MASK_FRAGMENT_SHADER)?;
		let thin_composite_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, &add_color_space_define(THIN_COMPOSITE_FRAGMENT_SHADER, options.color_space))?;
		let thin_coverage_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, &add_coverage_pass_define(&add_color_space_define(THIN_COMPOSITE_FRAGMENT_SHADER, options.color_space)))?;
		let coverage_blit_program = ShaderProgram::new(gl, SCREEN_TRIANGLE_VERTEX_SHADER, COVERAGE_BLIT_FRAGMENT_SHADER)?;
		let empty_vertex_array = gl.create_device_vertex_input(&VertexInputDescriptor::default())?;
		Ok(ScreenOutline {
			line_program,
			line_variants: (0..LINE_VARIANT_COUNT).map(|_| None).collect(), // 표를 값으로 품으면 이것을 품는 후처리와 씬까지 커져, 스택이 1 MB 인 윈도우의 디버그 빌드에서 넘친다.
			layout_line_variants: std::collections::HashMap::new(),
			pending_line_programs: (0..LINE_VARIANT_COUNT).map(|_| None).collect(),
			white_texture: None,
			line_view_projection_matrix: Matrix4::create_identity(),
			seed_program,
			seed_gather_program,
			jump_flood_program,
			composite_program,
			edge_mask_program,
			thin_composite_program,
			thin_coverage_program,
			coverage_blit_program,
			empty_vertex_array,
			line_target: None,
			color: [0.08, 0.07, 0.1, 1.0],
			width: 2.0,
			width_unit: OutlineWidthUnit::Pixel,
			focus_distance: 0.0,
			depth_threshold: 0.05,
			depth_margin: 2.0,
			crease_cosine: (std::f64::consts::PI / 3.0).cos(),
			crease_width: 1.0,
			crease_opacity: 1.0,
			resolution_scale: 1.0,
			is_full_resolution_required: false,
			is_resolution_scale_quality_following: true,
			applied_quality_change_serial: Cell::new(None),
			is_hdr_output: false,
			frame: None,
			render_origin: None,
			line_instance_origin: [0.0; 3],
			saved_state: None,
			is_drawing_line_ids: false,
			is_material_drawn: false,
			uv_motion: None,
			instance_data: Vec::new(),
			batch_slots: Vec::new(),
			line_uniform_values: Cell::new([f32::NAN; 4]),
			drawn_distance_sum: 0.0,
			drawn_distance_count: 0,
			line_widths: [2.0, 1.0],
			line_color_table: vec![0; (SCREEN_OUTLINE_MAXIMUM_LINE_ID as usize + 1) * 4],
			line_color_count: 0,
			line_color_texture: None,
			joint_block_buffer,
			joint_block_source: None,
			is_line_color_table_dirty: false,
			color_space: options.color_space,
		})
	}

	//==============================================================================
	/// 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, HDR 출력에서 선 색을 선형으로 바꾸는 곡선, Gamma 는 pow 2.2, Linear 는 sRGB 표준 곡선)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 선 색 설정. (sRGB 0 ~ 1 과 알파, 바깥 선과 꺾임 선이 같이 쓴다)
	///
	/// # 인자
	/// - `color`: [r, g, b, a] 의 sRGB.
	//==============================================================================
	pub fn set_color(&mut self, color: [f64; 4]) {
		self.color = color;
	}

	//==============================================================================
	/// 번호마다 선 색 설정. (그 번호의 모형이 앞에 선 바깥 선과 꺾임 선을 이 색으로, 표에 없는 번호는 set_color 의 색 그대로)
	/// - 언리얼 Custom Stencil 의 후처리 바깥선처럼 선의 판에 이미 있는 번호로 색을 고른다. 고른 모형을 강조하거나 편마다 색을 달리할 때.
	/// - 표는 선 번호 전부(1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID)를 덮는 128 x 128 찾기 텍스처다. 넣는 번호 수에 상한이 없고, 화소마다 한 번 읽는다.
	/// - 두 번호가 맞닿은 선은 앞(카메라에 가까운) 쪽 번호의 색이다. 색은 sRGB 8 비트로 담고, 알파 0 은 1/255 로 담는다. (표에 없음과 가르려고, 보이지 않는 것은 같다)
	///
	/// # 인자
	/// - `line_id`: 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID. (draw_mesh 와 draw_mesh_instanced 에 준 번호, 범위 밖이면 하지 않는다)
	/// - `color`: [r, g, b, a] 의 sRGB 0 ~ 1.
	///
	/// # 예제
	/// 가리킨 바위 하나의 선만 노랗게
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonInstance, LineDrawOptions, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
	///
	/// fn draw_picked_rock(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#a89880", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_list: Vec<ToonInstance> = (0..3).map(|index| ToonInstance { model_matrix: Matrix4::create_translation(index as f64 * 0.7, 0.0, 0.0), line_id: Some(10 + index), ..ToonInstance::default() }).collect();
	/// 	outline.set_line_color(11, [1.0, 0.85, 0.2, 1.0]);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.7, 2.0, 3.0), Vector3::create(0.7, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	let projection_matrix = Matrix4::create_perspective(std::f64::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
	/// 	if outline.begin_line_ids(gl, &view_matrix, &projection_matrix) {
	/// 		outline.draw_mesh_instanced(gl, &rock_mesh, &instance_list, 10, LineDrawOptions::default());
	/// 		outline.end_line_ids(gl);
	/// 	}
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
	/// 	renderer.draw_mesh_instanced(gl, &rock_mesh, &instance_list, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	outline.draw_outline(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_line_color(&mut self, line_id: u32, color: [f64; 4]) {
		if !(1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) {
			return;
		}
		let offset = line_id as usize * 4;
		if self.line_color_table[offset + 3] == 0 {
			self.line_color_count += 1;
		}
		let to_byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
		self.line_color_table[offset] = to_byte(color[0]);
		self.line_color_table[offset + 1] = to_byte(color[1]);
		self.line_color_table[offset + 2] = to_byte(color[2]);
		self.line_color_table[offset + 3] = to_byte(color[3]).max(1);
		self.is_line_color_table_dirty = true;
	}

	//==============================================================================
	/// 번호 하나를 색 표에서 빼기. (그 번호의 선은 set_color 의 색으로 돌아간다)
	///
	/// # 인자
	/// - `line_id`: set_line_color 에 준 번호.
	//==============================================================================
	pub fn remove_line_color(&mut self, line_id: u32) {
		if !(1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) {
			return;
		}
		let offset = line_id as usize * 4;
		if self.line_color_table[offset + 3] == 0 {
			return;
		}
		self.line_color_table[offset..offset + 4].fill(0);
		self.line_color_count -= 1;
		self.is_line_color_table_dirty = true;
	}

	//==============================================================================
	/// 색 표 비우기. (모든 선이 set_color 의 색으로 돌아간다)
	///
	/// # 예제
	/// 프레임마다 강조할 번호를 다시 넣기
	/// ```rust,no_run
	/// use vanilla::ScreenOutline;
	///
	/// fn mark_lines(outline: &mut ScreenOutline) -> u32 {
	/// 	outline.clear_line_colors();
	/// 	outline.set_line_color(3, [1.0, 1.0, 1.0, 1.0]);
	/// 	outline.set_line_color(7, [1.0, 0.3, 0.2, 1.0]);
	/// 	outline.get_line_color_count()
	/// }
	/// ```
	//==============================================================================
	pub fn clear_line_colors(&mut self) {
		if self.line_color_count == 0 {
			return;
		}
		self.line_color_table.fill(0);
		self.line_color_count = 0;
		self.is_line_color_table_dirty = true;
	}

	//==============================================================================
	/// 색 표에 든 번호 수 반환.
	///
	/// # 돌려줌
	/// set_line_color 로 넣고 빼지 않은 번호 수.
	//==============================================================================
	pub fn get_line_color_count(&self) -> u32 {
		self.line_color_count
	}

	//==============================================================================
	/// 바깥 선 굵기 설정. (실루엣과 다른 번호와 맞닿은 곳의 선, 반지름이 아니라 선 하나의 굵기, 0 이면 긋지 않음, 꺾임 선 굵기도 이 단위로 센다)
	///
	/// # 인자
	/// - `width`: 선 하나의 굵기. (경계를 가운데로 양쪽에 반씩)
	/// - `unit`: 굵기의 단위. (원본 기본 Pixel)
	//==============================================================================
	pub fn set_width(&mut self, width: f64, unit: OutlineWidthUnit) {
		self.width = width.max(0.0);
		self.width_unit = unit;
	}

	//==============================================================================
	/// 꺾임 선 설정. (같은 번호 안에서 이웃한 면이 이 각(도)보다 더 꺾이면 선, 굵기는 set_width 의 단위, 진하기 0 ~ 1, 180 도나 굵기 0 이면 긋지 않음)
	///
	/// # 인자
	/// - `angle_degrees`: 꺾임 각. (180 이면 꺾임 선을 긋지 않는다)
	/// - `width`: 꺾임 선 하나의 굵기. (원본 기본 1, 0 이면 긋지 않는다)
	/// - `opacity`: 꺾임 선의 진하기. (원본 기본 1, 선 색의 알파에 곱한다)
	//==============================================================================
	pub fn set_crease(&mut self, angle_degrees: f64, width: f64, opacity: f64) {
		self.crease_cosine = angle_degrees.clamp(0.0, 180.0).to_radians().cos();
		self.crease_width = width.max(0.0);
		self.crease_opacity = opacity.clamp(0.0, 1.0);
	}

	//==============================================================================
	/// 초점 거리 설정. (원근 카메라에서 월드 굵기를 픽셀로 셀 거리, 보통 카메라에서 보는 점까지, 0 이면 그린 모형들의 평균 거리)
	///
	/// # 인자
	/// - `focus_distance`: 카메라에서의 거리. (월드 길이)
	//==============================================================================
	pub fn set_focus_distance(&mut self, focus_distance: f64) {
		self.focus_distance = focus_distance.max(0.0);
	}

	//==============================================================================
	/// 깊이 문턱 설정. (같은 번호의 이웃 화소 가운데 가린 쪽이 가려진 쪽의 접평면에서 이만큼 넘게 떨어지면 가려진 실루엣으로 긋는다, 월드 길이)
	/// - `depth_threshold` 는 면에 수직인 거리이고, 화소 여유가 더해진다. (set_depth_margin 의 배율 x 잰 오차, 오차는 화소 크기와 면의 기울기를 따른다)
	/// - 장면의 크기에 맞춘다. (사람 크기 장면이면 0.02 ~ 0.1, 0 이면 오차 여유만으로 가른다)
	///
	/// # 인자
	/// - `depth_threshold`: 접평면 거리 문턱. (월드 길이, 면에 수직, 0 이상)
	///
	/// # 예제
	/// 낮은 턱까지 실루엣으로 긋기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ScreenOutline};
	///
	/// fn make_outline(gl: &GlContext) -> Result<ScreenOutline, String> {
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	outline.set_depth_threshold(0.01);
	/// 	assert_eq!(outline.depth_threshold(), 0.01);
	/// 	Ok(outline)
	/// }
	/// ```
	//==============================================================================
	pub fn set_depth_threshold(&mut self, depth_threshold: f64) {
		self.depth_threshold = depth_threshold.max(0.0);
	}

	//==============================================================================
	/// 깊이 문턱 읽기. (월드 길이, 면에 수직)
	///
	/// # 돌려줌
	/// 접평면 거리 문턱. (기본 0.05)
	//==============================================================================
	pub fn depth_threshold(&self) -> f64 {
		self.depth_threshold
	}

	//==============================================================================
	/// 깊이 여유 배율 설정. (깊이 문턱에 더하는 화소 여유가 잰 오차의 몇 배인지, 기본 2)
	/// - 이어진 면에서도 생기는 접평면 거리의 오차를 화소마다 잰다. 노멀 8 비트 팔면체의 각 오차(0.0165 rad) x 두 화소 자리 사이 거리(면이 비스듬할수록 길다), 꺾인 줄을 사이에 둔 두 화소의 화소 한 칸 x 두 노멀이 벌어진 사인, 깊이 24 비트 한 칸.
	/// - 두 면이 나란한 낮은 턱은 꺾임 몫이 0 이라 화소 한 칸보다 낮아도 잡힌다. 둥근 면을 굵은 다각형으로 지어 보간 노멀이 면에서 크게 벗어나는 모형에서 깊이 문턱을 아주 낮추면 잔선이 생기니, 그때 배율을 올린다.
	/// - 0 이면 깊이 문턱만으로 가른다.
	///
	/// # 인자
	/// - `depth_margin`: 잰 오차에 곱할 배율. (0 이상, 0 밑은 0)
	///
	/// # 예제
	/// 여유를 줄여 낮은 턱을 더 잡기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ScreenOutline};
	///
	/// fn make_outline(gl: &GlContext) -> Result<ScreenOutline, String> {
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	outline.set_depth_threshold(0.02);
	/// 	outline.set_depth_margin(1.0);
	/// 	assert_eq!(outline.depth_margin(), 1.0);
	/// 	Ok(outline)
	/// }
	/// ```
	//==============================================================================
	pub fn set_depth_margin(&mut self, depth_margin: f64) {
		self.depth_margin = depth_margin.max(0.0);
	}

	//==============================================================================
	/// 깊이 여유 배율 읽기.
	///
	/// # 돌려줌
	/// 잰 오차에 곱할 배율. (기본 2)
	//==============================================================================
	pub fn depth_margin(&self) -> f64 {
		self.depth_margin
	}

	//==============================================================================
	/// 선의 판 해상도 몫 설정. (그리는 영역에 대한 몫 0.25 ~ 1, 기본 1, 폰과 태블릿의 가벼운 길은 낮춘다)
	/// - 이름대로 섞기 앞의 모든 판(선의 판 = 노멀과 번호와 깊이, 가면, 씨앗, 넓히기 판)을 그리는 영역 x 몫 크기로 잡는다. 선의 판은 몫만큼 작은 해상도로 한 번 더 그려지므로 값이 몫의 제곱으로 준다.
	///   기본 1 은 그리는 영역과 같은 크기라 화면이 바이트까지 그대로다.
	/// - 몫이 1 보다 작을 때 가는 선(굵기 x 몫이 약 3.24 선의 판 픽셀 이하)은 선의 판 해상도에서 덮는 몫(진하기와 번호 색을 곱한 RGBA8)을 한 번 셈하고, 마지막 섞기가 그것을 쌍선형으로 한 번 읽는다. (읽기 9 에서 1)
	///   굵은 선은 선의 판 해상도에서 점프 플러딩을 하고 섞을 때 거리를 그리는 영역 픽셀로 곱해 잰다. 어느 길이든 선 굵기는 그리는 영역 픽셀(set_width)이고 선 자리는 몫이 작을수록 가장자리가 부드러워진다.
	/// - get_line_target() 의 line_texture, depth_texture 해상도는 그리는 영역 x 몫이다. (굵기 0 이면 선의 판만 그리는 동작은 그대로, 해상도만 그리는 영역과 다를 수 있다)
	/// - CSS 화소당 1.5 화소로 맞추려면 몫 = 1.5 / (그리는 버퍼 화소 / CSS 화소) 로 준다.
	/// - 부르면 품질 항목 OutlineResolutionScale 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `resolution_scale`: 0.25 ~ 1. (1 이면 그리는 영역 해상도 그대로)
	//==============================================================================
	pub fn set_resolution_scale(&mut self, resolution_scale: f64) {
		self.is_resolution_scale_quality_following = false;
		self.apply_resolution_scale(resolution_scale);
	}

	//==============================================================================
	/// 다음 선의 판을 몫과 상관없이 그리는 영역 크기로 그릴지 설정. (그리기 줄이 프레임마다 부른다, 원본 setFullResolutionRequired)
	/// - 모서리 어둠은 몸의 화소와 선의 판의 화소가 하나씩 짝이라 줄인 선의 판에서는 몸이 다른 자리의 값을 읽어 어둠이 사라진다.
	//==============================================================================
	pub(crate) fn set_full_resolution_required(&mut self, is_required: bool) {
		self.is_full_resolution_required = is_required;
	}

	//==============================================================================
	/// 선의 판 해상도 몫 걸기. (따름을 건드리지 않는다, set_resolution_scale 과 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_resolution_scale(&mut self, resolution_scale: f64) {
		self.resolution_scale = resolution_scale.clamp(0.25, 1.0);
	}

	//==============================================================================
	/// 선의 판 해상도 몫 반환. (원본 getResolutionScale)
	///
	/// # 돌려줌
	/// 0.25 ~ 1. (1 이면 그리는 영역 해상도 그대로)
	//==============================================================================
	pub fn get_resolution_scale(&self) -> f64 {
		self.resolution_scale
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 화면 바깥선가 따르는 항목은 OutlineResolutionScale 하나다. 다른 항목은 무시한다.
	/// - true 면 다음 프레임 입구에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::OutlineResolutionScale)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 선의 판 몫을 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ScreenOutline};
	///
	/// fn follow_outline_quality(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	outline.set_resolution_scale(0.5);
	/// 	outline.set_quality_following(QualityItem::OutlineResolutionScale, true);
	/// 	assert!(outline.is_quality_following(QualityItem::OutlineResolutionScale));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		if item != QualityItem::OutlineResolutionScale {
			return;
		}
		self.is_resolution_scale_quality_following = is_following;
		if is_following {
			self.applied_quality_change_serial.set(None);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (화면 바깥선가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		if item != QualityItem::OutlineResolutionScale {
			return false;
		}
		self.is_resolution_scale_quality_following
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 프레임 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&mut self) {
		if !self.is_resolution_scale_quality_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		self.apply_resolution_scale(quality_values.outline_resolution_scale);
	}

	//==============================================================================
	/// HDR 출력 설정. (true 면 선 색을 선형으로 바꿔 섞는다, ToonRenderer::set_hdr_output 과 맞춘다)
	///
	/// # 인자
	/// - `is_hdr_output`: true 면 선 색을 선형으로 바꿔 섞는다.
	//==============================================================================
	pub fn set_hdr_output(&mut self, is_hdr_output: bool) {
		self.is_hdr_output = is_hdr_output;
	}

	//==============================================================================
	/// 이번 프레임의 선 굵기. ([바깥 선, 꺾임 선] 의 그리는 영역 픽셀, end_line_ids 뒤에 정해짐, 긋지 않으면 0)
	///
	/// # 돌려줌
	/// [바깥 선 굵기, 꺾임 선 굵기]. (긋지 않으면 0)
	//==============================================================================
	pub fn get_line_widths(&self) -> [f64; 2] {
		self.line_widths
	}

	//==============================================================================
	/// 선의 판 반환. (없으면 None, 번호와 깊이와 가면 텍스처, 크기)
	///
	/// # 돌려줌
	/// 선의 판. (노멀과 번호 텍스처, 깊이 텍스처, 가는 선의 씨앗 쪽 판, 굵은 선을 그었으면 씨앗과 넓히기 판 둘과 마친 쪽, 줄여 가는 선을 그었으면 덮는 몫 판, 이번 프레임의 길, 크기, 아직 짓지 않았거나 짓지 못했으면 None)
	//==============================================================================
	pub fn get_line_target(&self) -> Option<&LineTarget> {
		self.line_target.as_ref()
	}

	//==============================================================================
	/// 선 굵기 셈. ([바깥 선, 꺾임 선] 의 그리는 영역 픽셀, 번호를 그리는 프레임이 없으면 지금 값)
	///
	/// # 돌려줌
	/// [바깥 선 굵기, 꺾임 선 굵기].
	//==============================================================================
	pub fn read_line_widths(&self) -> [f64; 2] {
		let frame = match self.frame.as_ref() {
			Some(frame) => {
				frame
			}
			None => {
				return self.line_widths;
			}
		};
		let average_distance = if self.drawn_distance_count > 0 {
			self.drawn_distance_sum / self.drawn_distance_count as f64
		}
		else {
			1.0
		};
		let focus_distance = if self.focus_distance > 0.0 {
			self.focus_distance
		}
		else {
			average_distance
		};
		compute_line_widths([self.width, self.crease_width], self.width_unit, frame.viewport[3], (frame.projection_matrix.elements[5].abs()) as f64, frame.is_perspective, focus_distance)
	}

	//==============================================================================
	/// 번호 그리기 시작. (지금 뷰포트를 그리는 영역으로 적고, 선의 판을 묶어 비운다, 판을 짓지 못하면 false)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬.
	/// - `projection_matrix`: 투영 행렬. (원근이나 직교)
	///
	/// # 돌려줌
	/// 선의 판을 짓지 못했으면 false. (그때 draw_mesh 는 아무것도 하지 않는다)
	//==============================================================================
	pub fn begin_line_ids(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> bool {
		self.begin_line_ids_with_render_origin(gl, view_matrix, projection_matrix, None)
	}

	//==============================================================================
	/// 렌더 원점을 주어 번호 그리기 시작. (begin_line_ids 와 같고, 원점을 주면 카메라 상대 렌더링이다, 원본 beginLineIds 의 셋째 인자)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬. (render_origin 을 주면 그 원점을 뺀 점을 받는 것)
	/// - `projection_matrix`: 투영 행렬. (원근이나 직교)
	/// - `render_origin`: 렌더 원점. ([x, y, z] f64, None 이면 월드 원점, 주면 모형 행렬과 world_offset 에서 그 원점을 뺀다, ToonRenderer::get_render_origin)
	///
	/// # 돌려줌
	/// 선의 판을 짓지 못했으면 false. (그때 draw_mesh 는 아무것도 하지 않는다)
	//==============================================================================
	pub fn begin_line_ids_with_render_origin(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) -> bool {
		self.begin_line_ids_with_material(gl, view_matrix, projection_matrix, render_origin, false)
	}

	//==============================================================================
	/// 재질 판도 같이 그릴지 정해 번호 그리기 시작. (begin_line_ids_with_render_origin 과 같고, 원본 beginLineIds 의 넷째 인자)
	/// - 화면 공간 반사가 재질의 거칠기와 금속 텍스처를 따르는 프레임에 그리기 줄이 켠다. 재질 판(LineTarget 의 material_texture)의 rgb 는 정면 반사율, a 는 거칠기 7 비트와 금속인지 1 비트다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬. (render_origin 을 주면 그 원점을 뺀 점을 받는 것)
	/// - `projection_matrix`: 투영 행렬. (원근이나 직교)
	/// - `render_origin`: 렌더 원점. (None 이면 월드 원점)
	/// - `is_material_drawn`: 재질 판도 같이 그릴지.
	///
	/// # 돌려줌
	/// 선의 판을 짓지 못했으면 false. (그때 draw_mesh 는 아무것도 하지 않는다)
	///
	/// # 예제
	/// 그리기 줄 없이 재질의 텍스처를 따르는 화면 공간 반사의 판을 그리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, LineDrawOptions, LitMaterial, Matrix4, ScreenOutline, ToonMesh};
	///
	/// fn draw_floor_line(gl: &GlContext, screen_outline: &mut ScreenOutline, floor_mesh: &ToonMesh, floor_material: &LitMaterial, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	if screen_outline.begin_line_ids_with_material(gl, view_matrix, projection_matrix, None, true) {
	/// 		screen_outline.draw_mesh(gl, floor_mesh, &Matrix4::create_identity(), 1, LineDrawOptions { mesh_material: Some(floor_material), ..LineDrawOptions::default() });
	/// 		screen_outline.end_line_ids(gl);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn begin_line_ids_with_material(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>, is_material_drawn: bool) -> bool {
		self.follow_quality_settings();
		self.render_origin = render_origin;
		let mut viewport = [0i32; 4];
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
		}
		let mut view_projection_matrix = *projection_matrix;
		view_projection_matrix.multiply(view_matrix);
		self.frame = Some(LineFrame {
			view_matrix: *view_matrix,
			projection_matrix: *projection_matrix,
			frustum_planes: extract_frustum_planes(&view_projection_matrix),
			is_perspective: projection_matrix.elements[11].abs() > 0.5,
			viewport,
		});
		self.drawn_distance_sum = 0.0;
		self.drawn_distance_count = 0;
		let width = viewport[2].max(1);
		let height = viewport[3].max(1);
		let resolution_scale = if self.is_full_resolution_required { 1.0 } else { self.resolution_scale };
		let line_width = ((width as f64 * resolution_scale).ceil() as i32).max(1);
		let line_height = ((height as f64 * resolution_scale).ceil() as i32).max(1);
		if self.read_line_target(gl, line_width, line_height, line_width, line_height).is_none() {
			return false;
		}
		let Some(line_target) = self.line_target.as_mut() else {
			return false;
		};
		if is_material_drawn && !ScreenOutline::read_material_target(gl, line_target) {
			return false;
		}
		line_target.is_material_drawn = is_material_drawn;
		let framebuffer = line_target.material_framebuffer.filter(|_| is_material_drawn).unwrap_or(line_target.framebuffer);
		let (target_width, target_height) = (line_target.width, line_target.height);
		self.is_material_drawn = is_material_drawn;
		self.save_state(gl);
		self.is_drawing_line_ids = true;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, target_width, target_height);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::clear_color(gl, 0.0, 0.0, 0.0, 0.0);
			crate::core::glstatecache::depth_mask(gl, true);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::front_face(gl, glow::CCW);
			self.line_program.use_program(gl);
			gl.uniform_matrix_4_f32_slice(self.line_program.get_uniform_location(gl, "viewProjectionMatrix").as_ref(), false, &view_projection_matrix.elements);
		}
		self.line_uniform_values.set([f32::NAN; 4]);
		for line_variant in self.line_variants.iter_mut().flatten().flatten().chain(self.layout_line_variants.values_mut().flatten()) {
			line_variant.uniform_values = [f32::NAN; 4];
			line_variant.is_frame_dirty = true;
		}
		self.line_view_projection_matrix = view_projection_matrix;
		true
	}

	//==============================================================================
	/// 다음 그리기부터 쓸 텍스처 좌표의 움직임 설정. (원본은 그리기 꼴의 uvMotion, 처음 값 None)
	/// - 툰 바탕 텍스처의 알파 시험이 몸과 같은 자리를 읽게 한다. 알파 시험이 없는 그리기와 셰이더를 든 재질에는 걸리지 않는다.
	/// - 그리기 줄(DrawQueue3D)은 그리기 꼴의 ToonMaterial 에서 읽어 스스로 준다. 이 객체로 바로 그릴 때만 부르고, 움직이지 않는 것을 그리기 앞에 None 으로 되돌린다.
	///
	/// # 인자
	/// - `uv_motion`: 움직임. (None 이면 끔, 마스크가 스트리밍 텍스처면 지금 단계의 것을 준다)
	///
	/// # 예제
	/// 움직이는 모형 하나의 번호 그리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, LineDrawOptions, Matrix4, ScreenOutline, ToonMaterial, ToonMesh};
	///
	/// fn draw_moving_line_id(gl: &GlContext, screen_outline: &mut ScreenOutline, mesh: &ToonMesh, material: &ToonMaterial, options: LineDrawOptions) {
	/// 	screen_outline.set_uv_motion(material.get_uv_motion());
	/// 	screen_outline.draw_mesh(gl, mesh, &Matrix4::create_identity(), 1, options);
	/// 	screen_outline.set_uv_motion(None);
	/// }
	/// ```
	//==============================================================================
	pub fn set_uv_motion(&mut self, uv_motion: Option<ToonUvMotion>) {
		self.uv_motion = uv_motion;
	}

	//==============================================================================
	/// 모형 하나의 번호 그리기. (ToonRenderer::draw_mesh 와 같은 행렬과 자세, 번호 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID, 같은 번호끼리 맞닿은 곳은 긋지 않음, 화면 밖이면 건너뛴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `line_id`: 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID. (0 은 빈 곳이라 쓰지 않는다, 같은 번호끼리 맞닿은 곳은 긋지 않는다)
	/// - `options`: 그리기 꼴. (본 행렬, 거르기, 몸 번호 버퍼의 일부, 감기 뒤집기, 바깥 선과 꺾임 선을 낼지)
	//==============================================================================
	pub fn draw_mesh(&mut self, gl: &GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, line_id: u32, options: LineDrawOptions) {
		if !self.is_drawing_line_ids {
			return;
		}
		let model_matrix = &self.read_shifted_model_matrix(model_matrix, options.world_offset);
		if options.is_culled && !self.is_visible(mesh, model_matrix) {
			return;
		}
		self.add_drawn_distance(mesh, model_matrix);
		let is_mirrored = options.is_mirrored.unwrap_or_else(|| is_mirrored_mesh(mesh, model_matrix));
		let (body_vertex_array, _) = mesh.get_body();
		self.draw_with_count(gl, mesh, model_matrix, 0, line_id, 0, is_mirrored, options, body_vertex_array, None, None);
	}

	//==============================================================================
	/// 모형 하나를 그릴지 가리고 초점 거리에 더하기. (원본 acceptMesh, draw_mesh 가 그리기 앞에 하는 것, 그리기 줄이 담은 차례로 부르고 그리기는 draw_mesh_batch 로 몰아 한다)
	///
	/// # 돌려줌
	/// 그릴 것이면 true.
	//==============================================================================
	pub(crate) fn accept_mesh(&mut self, mesh: &ToonMesh, model_matrix: &Matrix4, is_culled: bool, world_offset: Option<[f64; 3]>) -> bool {
		let model_matrix = &self.read_shifted_model_matrix(model_matrix, world_offset);
		if !self.is_drawing_line_ids || (is_culled && !self.is_visible(mesh, model_matrix)) {
			return false;
		}
		self.add_drawn_distance(mesh, model_matrix);
		true
	}

	//==============================================================================
	/// 그리기의 모형 행렬 읽기. (렌더 원점이 있으면 빼고, world_offset 이 있으면 더한다, 둘 다 없으면 받은 것 그대로, 원본 readShiftedModelElements)
	//==============================================================================
	fn read_shifted_model_matrix(&self, model_matrix: &Matrix4, world_offset: Option<[f64; 3]>) -> Matrix4 {
		if self.render_origin.is_none() && world_offset.is_none() {
			return *model_matrix;
		}
		let origin = self.render_origin.unwrap_or([0.0; 3]);
		let offset = world_offset.unwrap_or([0.0; 3]);
		create_shifted_matrix(model_matrix, [offset[0] - origin[0], offset[1] - origin[1], offset[2] - origin[2]])
	}

	//==============================================================================
	/// 같은 모형과 꼴의 여럿의 번호를 인스턴스 그리기 한 번으로. (원본 drawMeshBatch, 그리기 줄의 자동 인스턴싱, accept_mesh 로 고른 것, 감기를 뒤집는 것은 뒤집는 것끼리)
	/// - 번호는 인스턴스마다 틴트 칸의 x 로. (draw_mesh_instanced 와 같은 길, 하나면 보통 그리기)
	/// - 묶음 자리(slot_index)의 값이 앞 프레임과 같으면 다시 올리지 않는다. (멈춘 장면은 올림 없음, 몸 묶음 자리와 같은 꼴)
	///
	/// # 인자
	/// - `model_matrices`: 모형 행렬 목록.
	/// - `line_ids`: 번호 목록. (행렬과 같은 자리)
	/// - `options`: 모두에 같은 그리기 꼴.
	/// - `slot_index`: 묶음 자리 번호. (그리기 줄이 프레임마다 같은 차례로 준다)
	/// - `is_mirrored`: 감기를 뒤집어 그릴지. (모두에 같다)
	//==============================================================================
	pub(crate) fn draw_mesh_batch(&mut self, gl: &GlContext, mesh: &ToonMesh, model_matrices: &[Matrix4], line_ids: &[u32], options: LineDrawOptions, slot_index: usize, is_mirrored: bool) {
		if !self.is_drawing_line_ids || model_matrices.is_empty() {
			return;
		}
		let count = model_matrices.len();
		let (body_vertex_array, _) = mesh.get_body();
		if count == 1 {
			let model_matrix = self.read_shifted_model_matrix(&model_matrices[0], options.world_offset);
			self.draw_with_count(gl, mesh, &model_matrix, 0, line_ids[0], 0, is_mirrored, options, body_vertex_array, None, None);
			return;
		}
		let float_count = count * TOON_INSTANCE_FLOAT_COUNT;
		let mut instance_data = std::mem::take(&mut self.instance_data);
		instance_data.clear();
		for (model_matrix, &line_id) in model_matrices.iter().zip(line_ids.iter()) {
			let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
			instance_data.extend_from_slice(&model_matrix.elements);
			instance_data.extend_from_slice(&[line_id.min(SCREEN_OUTLINE_MAXIMUM_LINE_ID) as f32, 0.0, 0.0, 1.0]);
		}
		while self.batch_slots.len() <= slot_index {
			let Ok(buffer) = gl.create_device_buffer(&BufferDescriptor::new_empty("ScreenOutlineInstances", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)) else {
				self.instance_data = instance_data;
				return;
			};
			self.batch_slots.push(LineBatchSlot { buffer, values: Vec::new(), count: 0, vertex_arrays: Vec::new() });
		}
		let slot = &mut self.batch_slots[slot_index];
		let is_same = slot.count == count && slot.values.len() >= float_count && slot.values[..float_count].iter().zip(instance_data.iter()).all(|(value, other)| value == other && value.is_sign_negative() == other.is_sign_negative());
		if !is_same {
			slot.values.clear();
			slot.values.extend_from_slice(&instance_data);
			slot.count = count;
			#[cfg(test)]
			crate::graphics3d::toon::toonrenderer::count_upload(3);
			gl.write_device_buffer(slot.buffer, 0, float_slice_to_bytes(&instance_data), true);
		}
		if let Some(drawable_input) = &mesh.drawable_input {
			drawable_input.reserve_instances(gl, count);
		}
		let mesh_id = mesh.get_mesh_id();
		let found = slot.vertex_arrays.iter().find(|entry| entry.0 == mesh_id).map(|entry| entry.1);
		let vertex_array = match found {
			Some(vertex_array) => {
				vertex_array
			}
			None => {
				if slot.vertex_arrays.len() >= LINE_BATCH_SLOT_MESH_LIMIT {
					for (_, old_vertex_array) in slot.vertex_arrays.drain(..) {
						gl.delete_device_vertex_input(old_vertex_array);
					}
				}
				let Some(vertex_array) = create_mesh_instance_vertex_array(gl, mesh, slot.buffer) else {
					self.instance_data = instance_data;
					return;
				};
				slot.vertex_arrays.push((mesh_id, vertex_array));
				vertex_array
			}
		};
		self.instance_data = instance_data;
		self.draw_with_count(gl, mesh, &Matrix4::create_identity(), count as i32, line_ids[0], 1, is_mirrored, options, vertex_array, None, None);
	}

	//==============================================================================
	/// 같은 모형 여럿의 번호를 한 번에 그리기. (인스턴스에 line_id 가 있으면 그 번호, 없으면 공통 번호, 꼴은 모든 인스턴스에 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `instance_list`: 인스턴스 목록. (모형 행렬과 번호, 번호가 None 이면 공통 번호)
	/// - `line_id`: 공통 번호.
	/// - `options`: draw_mesh 와 같다. (꼴은 모든 인스턴스에 같다, is_mirrored 가 None 이면 뒤집지 않는다)
	//==============================================================================
	pub fn draw_mesh_instanced(&mut self, gl: &GlContext, mesh: &ToonMesh, instance_list: &[ToonInstance], line_id: u32, options: LineDrawOptions) {
		if !self.is_drawing_line_ids {
			return;
		}
		let mut instance_data = std::mem::take(&mut self.instance_data);
		instance_data.clear();
		let mut instance_count = 0;
		for instance in instance_list {
			let model_matrix = self.read_shifted_model_matrix(&instance.model_matrix, instance.world_offset.or(options.world_offset));
			if options.is_culled && !self.is_visible(mesh, &model_matrix) {
				continue;
			}
			self.add_drawn_distance(mesh, &model_matrix);
			let instance_line_id = instance.line_id.unwrap_or(line_id);
			instance_data.extend_from_slice(&model_matrix.elements);
			instance_data.extend_from_slice(&[(instance_line_id as f64) as f32, 0.0, 0.0, instance.tint_color[3] as f32]); // 끝 칸은 알파 시험이 읽는 틴트 알파.
			instance_count += 1;
		}
		if instance_count > 0 {
			debug_assert_eq!(instance_data.len(), instance_count * TOON_INSTANCE_FLOAT_COUNT);
			gl.write_device_buffer(mesh.get_instance_buffer(), 0, float_slice_to_bytes(&instance_data), true);
			#[cfg(test)]
			crate::graphics3d::toon::toonrenderer::count_instance_upload();
			let (body_vertex_array, _) = mesh.get_body();
			self.draw_with_count(gl, mesh, &Matrix4::create_identity(), instance_count as i32, line_id, 1, options.is_mirrored == Some(true), options, body_vertex_array, None, None);
		}
		self.instance_data = instance_data;
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼로 번호 그리기. (몸과 같은 GPU 버퍼를 쓰고 다시 올리지 않는다, 버퍼 전체의 경계로 통째 거른다, 원본 drawMeshInstanceBuffer)
	/// - 인스턴스마다 번호는 꼴의 instanceLineId 칸, 없으면 공통 번호. 꼴에 행렬이 없으면 자리를 몰라 그리지 않는다. (정점 조각은 선의 판에서 돌지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `instance_buffer`: ToonRenderer::create_instance_buffer 의 결과. (몸과 같은 모형과 버퍼의 버텍스 어레이를 같이 쓴다)
	/// - `instance_count`: 그릴 인스턴스 수. (버퍼에 든 수를 넘으면 자른다)
	/// - `line_id`: 공통 번호. (꼴에 instanceLineId 가 없을 때)
	/// - `options`: draw_mesh 와 같다. (꼴은 모든 인스턴스에 같다, is_mirrored 가 None 이면 뒤집지 않는다)
	///
	/// # 예제
	/// 돌 버퍼 하나로 몸과 선의 판을 같이 그리기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, LineDrawOptions, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
	///
	/// fn draw_rocks(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#a89880", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1)])?;
	/// 	let mut data: Vec<f32> = Vec::new();
	/// 	for index in 0..3 {
	/// 		data.extend_from_slice(Matrix4::create_translation(index as f64 * 0.5, 0.0, 0.0).get_elements());
	/// 		data.extend_from_slice(&[1.0, 1.0, 1.0, 1.0, 10.0 + index as f32]);
	/// 	}
	/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.5, 2.0, 3.0), Vector3::create(0.5, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	let projection_matrix = Matrix4::create_perspective(std::f64::consts::PI / 4.0, 1.0, 0.1, 100.0);
	/// 	if outline.begin_line_ids(gl, &view_matrix, &projection_matrix) {
	/// 		outline.draw_mesh_instance_buffer(gl, &rock_mesh, &instance_buffer, 3, 10, LineDrawOptions::default());
	/// 		outline.end_line_ids(gl);
	/// 	}
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
	/// 	renderer.draw_mesh_instance_buffer(gl, &rock_mesh, &instance_buffer, 3, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	outline.draw_outline(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh_instance_buffer(&mut self, gl: &GlContext, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer, instance_count: usize, line_id: u32, options: LineDrawOptions) {
		if !self.is_drawing_line_ids {
			return;
		}
		let instance_layout = instance_buffer.get_layout();
		let is_matrix_composed = !instance_layout.get_matrix_chunk().is_empty();
		if !instance_layout.has_matrix() && !is_matrix_composed {
			return;
		}
		let count = instance_count.min(instance_buffer.get_instance_count());
		if count == 0 {
			return;
		}
		// 버퍼 전체의 옮김. (렌더 원점 빼기와 world_offset, 셰이더의 instanceOrigin 으로 건다)
		let has_shift = self.render_origin.is_some() || options.world_offset.is_some();
		let shift_matrix = self.read_shifted_model_matrix(&Matrix4::create_identity(), options.world_offset);
		let shift = [shift_matrix.elements[12] as f64, shift_matrix.elements[13] as f64, shift_matrix.elements[14] as f64];
		if options.is_culled {
			if let (Some(mut sphere), Some(frame)) = (read_instance_buffer_sphere(mesh, instance_buffer), self.frame.as_ref()) {
				if has_shift {
					sphere[0] += shift[0];
					sphere[1] += shift[1];
					sphere[2] += shift[2];
				}
				if !is_sphere_in_frustum(&frame.frustum_planes, &sphere) {
					return;
				}
			}
		}
		// 초점 거리를 모형 거리로 셀 때만 인스턴스마다의 거리를 더한다. (draw_mesh_instanced 와 같은 굵기)
		let is_perspective = self.frame.as_ref().map(|frame| frame.is_perspective).unwrap_or(false);
		if self.width_unit == OutlineWidthUnit::World && self.focus_distance <= 0.0 && is_perspective {
			if let Some(data) = instance_buffer.get_data() {
				let layout_float_count = instance_layout.get_float_count();
				let matrix_offset = instance_layout.get_attributes().iter().find(|attribute| attribute.name == TOON_INSTANCE_MATRIX_NAME).map(|attribute| attribute.offset).unwrap_or(0);
				for instance_index in 0..count {
					let offset = instance_index * layout_float_count + matrix_offset;
					let mut model_matrix = Matrix4::create_identity();
					model_matrix.elements.copy_from_slice(&data[offset..offset + 16]);
					if has_shift {
						model_matrix = create_shifted_matrix(&model_matrix, shift);
					}
					if !options.is_culled || self.is_visible(mesh, &model_matrix) {
						self.add_drawn_distance(mesh, &model_matrix);
					}
				}
			}
		}
		let Some((body_vertex_array, _)) = instance_buffer.read_vertex_arrays(gl, mesh) else {
			return;
		};
		if is_matrix_composed {
			// 행렬을 조각이 짓는 꼴은 옮김을 모형 행렬로 준다.
			self.draw_with_count(gl, mesh, &shift_matrix, count as i32, line_id, 0, options.is_mirrored == Some(true), options, body_vertex_array, None, Some(instance_buffer));
			return;
		}
		let instance_origin = if has_shift { Some(shift) } else { None };
		self.draw_with_count(gl, mesh, &Matrix4::create_identity(), count as i32, line_id, if instance_layout.has_line_id() { 2 } else { 0 }, options.is_mirrored == Some(true), options, body_vertex_array, instance_origin, None);
	}

	//==============================================================================
	/// 번호 그리기 본체. (instance_count 가 0 이면 보통 그리기, composed_buffer 는 꼴에 행렬 조각이 있는 인스턴스 버퍼, 그 꼴의 선의 판 프로그램으로 그린다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_with_count(&mut self, gl: &GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, line_id: u32, line_id_source: u32, is_mirrored: bool, options: LineDrawOptions, vertex_array: GlVertexArray, instance_origin: Option<[f64; 3]>, composed_buffer: Option<&ToonInstanceBuffer>) {
		// 모프 가중치, 디졸브, 양면, 알파 시험을 쓰는 그리기는 그 갈래를 넣은 선의 판 프로그램으로 그리고 끝에 기본 선의 판 프로그램으로 돌린다. (몸과 같은 가림, read_active_morph_weights, ToonDissolve::read_amount, read_line_surface_variant)
		let morph = read_active_morph_weights(mesh, options.morph_weights).and_then(|morph_weights| mesh.get_morph().map(|morph| (morph, morph_weights)));
		let dissolve = ToonDissolve::from_line_options(&options);
		let is_dissolved = dissolve.read_amount() > 0.0;
		let surface_variant = read_line_surface_variant(read_line_cull_mode(&options), options.mesh_material, options.alpha_cutoff, self.uv_motion.is_some(), options.screen_reflection, self.is_material_drawn);
		let is_alpha_tested = surface_variant & LINE_VARIANT_ALPHA_TEST != 0;
		let is_material_textured = surface_variant & LINE_VARIANT_MATERIAL != 0;
		let variant_index = (if morph.is_some() { LINE_VARIANT_MORPH } else { 0 }) | (if is_dissolved { LINE_VARIANT_DISSOLVE } else { 0 }) | surface_variant;
		let layout_key = composed_buffer.map(|instance_buffer| (instance_buffer.get_layout().get_id(), variant_index));
		if let Some(instance_buffer) = composed_buffer {
			if !self.ensure_layout_line_variant(gl, variant_index, instance_buffer.get_layout()) {
				return;
			}
		}
		let is_variant = layout_key.is_some() || (variant_index != 0 && self.ensure_line_variant(gl, variant_index));
		if is_variant && (is_alpha_tested || is_material_textured || is_dissolved && dissolve.read_mask_texture().is_none()) {
			self.ensure_white_texture(gl);
		}
		let white_texture = self.white_texture;
		let color_space = self.color_space;
		let view_projection_matrix = self.line_view_projection_matrix;
		let mut line_variant = match layout_key {
			Some(layout_key) => {
				self.layout_line_variants.get_mut(&layout_key).and_then(|line_variant| line_variant.as_mut().ok())
			}
			None if is_variant => {
				self.line_variants[variant_index].as_mut().and_then(|line_variant| line_variant.as_mut().ok())
			}
			None => {
				None
			}
		};
		if let Some(line_variant) = line_variant.as_mut() {
			line_variant.program.use_program(gl);
			if line_variant.is_frame_dirty {
				unsafe {
					gl.uniform_matrix_4_f32_slice(line_variant.program.get_uniform_location(gl, "viewProjectionMatrix").as_ref(), false, &view_projection_matrix.elements);
				}
				line_variant.is_frame_dirty = false;
			}
			if let Some(instance_buffer) = composed_buffer {
				upload_instance_values(gl, &line_variant.program, &instance_buffer.uniform_values);
			}
			if let Some((morph, morph_weights)) = morph {
				ScreenOutline::upload_line_morph_uniforms(gl, &line_variant.program, morph, morph_weights);
			}
			if is_dissolved {
				ScreenOutline::upload_line_dissolve_uniforms(gl, &line_variant.program, &dissolve, white_texture);
			}
			if is_alpha_tested {
				ScreenOutline::upload_line_alpha_test_uniforms(gl, &line_variant.program, mesh, &options, white_texture);
			}
			if let Some(uv_motion) = self.uv_motion.filter(|_| surface_variant & LINE_VARIANT_UV_MOTION != 0) {
				ScreenOutline::upload_line_uv_motion_uniforms(gl, &line_variant.program, &uv_motion, white_texture);
			}
			if is_material_textured {
				ScreenOutline::upload_line_material_uniforms(gl, &line_variant.program, &options, color_space, white_texture);
			}
		}
		let is_skinned = mesh.is_skinned() && options.joint_matrices.is_some();
		let (_, body_index_count) = mesh.get_body();
		let index_start = options.index_start.min(body_index_count as usize);
		let remaining_count = body_index_count as usize - index_start;
		let index_count = options.index_count.unwrap_or(remaining_count).min(remaining_count);
		let line_flags = if options.has_crease_line { 1.0 } else { 0.0 } + if options.has_screen_outline { 2.0 } else { 0.0 };
		let is_base_program = line_variant.is_none();
		let (line_program, line_uniform_values, written_origin) = match line_variant {
			Some(line_variant) => {
				(&line_variant.program, &mut line_variant.uniform_values, &mut line_variant.instance_origin)
			}
			None => {
				(&self.line_program, self.line_uniform_values.get_mut(), &mut self.line_instance_origin)
			}
		};
		unsafe {
			gl.uniform_matrix_4_f32_slice(line_program.get_uniform_location(gl, "modelMatrix").as_ref(), false, &model_matrix.elements);
			// 그리기마다 거의 같은 넷은 바뀔 때만 올린다. (begin_line_ids 가 잊는다)
			let instanced_value = if instance_count > 0 { 1.0 } else { 0.0 };
			let line_id_source_value = line_id_source as f32;
			let skinned_value = if is_skinned { 1.0 } else { 0.0 };
			if line_uniform_values[0] != instanced_value {
				line_uniform_values[0] = instanced_value;
				gl.uniform_1_f64(line_program.get_uniform_location(gl, "instanced").as_ref(), instanced_value as f64);
			}
			if line_uniform_values[1] != line_id_source_value {
				line_uniform_values[1] = line_id_source_value;
				gl.uniform_1_f64(line_program.get_uniform_location(gl, "instanceLineIds").as_ref(), line_id_source_value as f64);
			}
			if line_uniform_values[2] != skinned_value {
				line_uniform_values[2] = skinned_value;
				gl.uniform_1_f64(line_program.get_uniform_location(gl, "skinned").as_ref(), skinned_value as f64);
			}
			gl.uniform_1_f64(line_program.get_uniform_location(gl, "lineId").as_ref(), line_id.min(SCREEN_OUTLINE_MAXIMUM_LINE_ID) as f64);
			// 인스턴스 행렬의 옮김. (올린 값과 다를 때만, 쓰지 않으면 GL 부름이 예전과 같다)
			if instance_count > 0 {
				let origin = instance_origin.unwrap_or([0.0; 3]);
				if *written_origin != origin {
					*written_origin = origin;
					gl.uniform_3_f64(line_program.get_uniform_location(gl, "instanceOrigin").as_ref(), origin[0], origin[1], origin[2]);
				}
			}
			if line_uniform_values[3] != line_flags as f32 {
				line_uniform_values[3] = line_flags as f32;
				gl.uniform_1_f64(line_program.get_uniform_location(gl, "lineFlags").as_ref(), line_flags);
			}
			if let (true, Some(joint_matrices)) = (is_skinned, options.joint_matrices) {
				// 스킨 모형의 드로어블은 몸과 그림자가 쓰는 렌더러의 모형마다 버퍼를 같이 쓴다. (그 프레임에 이미 올렸으면 묶기만 한다)
				let is_shared = mesh.is_skinned_drawable && self.joint_block_source.as_ref().is_some_and(|(pool, frame_number)| pool.upload(gl, joint_matrices, *frame_number));
				if !is_shared {
					self.joint_block_buffer.upload(gl, joint_matrices);
				}
			}
			if index_count == 0 {
				if !is_base_program {
					self.line_program.use_program(gl);
				}
				return;
			}
			if is_mirrored {
				crate::core::glstatecache::front_face(gl, glow::CW);
			}
			// 몸이 뒷면을 그리면 선의 판에도 뒷면을 그린다. (면 버리기 Off 는 양면, Front 는 뒷면만)
			let cull_mode = read_line_cull_mode(&options);
			match cull_mode {
				CullMode::Off => crate::core::glstatecache::disable(gl, glow::CULL_FACE),
				CullMode::Front => crate::core::glstatecache::cull_face(gl, glow::FRONT),
				CullMode::Back => {}
			}
			gl.set_device_vertex_input(Some(vertex_array));
			#[cfg(test)]
			crate::graphics3d::toon::toonrenderer::count_upload(4);
			draw_triangle_range(gl, mesh.body_index_component_type, index_start, index_count, instance_count);
			match cull_mode {
				CullMode::Off => crate::core::glstatecache::enable(gl, glow::CULL_FACE),
				CullMode::Front => crate::core::glstatecache::cull_face(gl, glow::BACK),
				CullMode::Back => {}
			}
			if is_mirrored {
				crate::core::glstatecache::front_face(gl, glow::CCW);
			}
			if !is_base_program {
				self.line_program.use_program(gl);
			}
		}
	}

	//==============================================================================
	/// 갈래를 넣은 선의 판 프로그램 짓기. (원본 readLineVariant, 없으면 짓는다, 샘플러는 모프, 컨트롤, 바탕, 오파시티 텍스처 유닛)
	/// - 짓지 못하면 한 번 알리고 그 뒤로는 그 갈래 없이 그린다. (원본은 던진다)
	///
	/// # 돌려줌
	/// 지어 둔 프로그램이 있으면 true.
	//==============================================================================
	fn ensure_line_variant(&mut self, gl: &GlContext, variant_index: usize) -> bool {
		if self.line_variants[variant_index].is_none() {
			// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (아직 안 끝났으면 여기서 기다린다, 동작은 그 자리에서 짓는 것과 같다)
			let built = match self.pending_line_programs[variant_index].take() {
				Some(pending_program) => {
					pending_program.finish_build(gl).map(|_| pending_program)
				}
				None => {
					let (vertex_shader, fragment_shader) = read_line_variant_sources(variant_index);
					ShaderProgram::create_named(gl, &format!("ScreenOutline/line {:b}", variant_index), &vertex_shader, &fragment_shader, &read_line_attribute_locations(), false)
				}
			};
			self.line_variants[variant_index] = Some(match built {
				Ok(program) => {
					Ok(ScreenOutline::create_line_variant(gl, program))
				}
				Err(error) => {
					eprintln!("[ScreenOutline] 선의 판 변형 {} (1 모프, 2 디졸브, 4 양면, 8 알파 시험, 16 재질 판, 32 재질 텍스처, 64 텍스처 좌표 움직임의 합) 셰이더를 짓지 못해 그 갈래 없이 그린다. {}", variant_index, error);
					Err(error)
				}
			});
		}
		matches!(self.line_variants[variant_index], Some(Ok(_)))
	}

	//==============================================================================
	/// 선의 판 프로그램의 칸 짓기. (원본 createLineVariant, 샘플러 유닛을 걸고 값을 모르는 상태로 둔다)
	//==============================================================================
	fn create_line_variant(gl: &GlContext, program: ShaderProgram) -> LineVariant {
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			program.use_program(gl);
			for (name, unit) in LINE_SAMPLER_UNIT_LIST {
				if let Some(location) = program.get_uniform_location(gl, name) {
					gl.uniform_1_i32(Some(&location), unit as i32);
				}
			}
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		LineVariant { program, uniform_values: [f32::NAN; 4], is_frame_dirty: true, instance_origin: [0.0; 3] }
	}

	//==============================================================================
	/// 행렬 조각이 있는 인스턴스 꼴의 선의 판 프로그램 짓기. (원본 readLayoutLineVariant, 꼴과 변형 번호마다 하나, 없으면 짓는다)
	/// - 짓지 못하면 한 번 알리고 그 뒤로는 선의 판에 그리지 않는다. (원본은 던진다)
	///
	/// # 돌려줌
	/// 지어 둔 프로그램이 있으면 true.
	//==============================================================================
	fn ensure_layout_line_variant(&mut self, gl: &GlContext, variant_index: usize, instance_layout: &InstanceLayout3D) -> bool {
		let key = (instance_layout.get_id(), variant_index);
		if !self.layout_line_variants.contains_key(&key) {
			let (vertex_shader, fragment_shader) = insert_line_instance_matrix(read_line_variant_sources(variant_index), instance_layout, variant_index & LINE_VARIANT_MORPH != 0);
			let mut attribute_locations = read_line_attribute_locations();
			attribute_locations.extend(instance_layout.get_attributes().iter().filter_map(|attribute| attribute.location.map(|location| (attribute.name.as_str(), location))));
			let built = ShaderProgram::create_named(gl, &format!("ScreenOutline/line {:b} instance", variant_index), &vertex_shader, &fragment_shader, &attribute_locations, false);
			let line_variant = match built {
				Ok(program) => {
					Ok(ScreenOutline::create_line_variant(gl, program))
				}
				Err(error) => {
					eprintln!("[ScreenOutline] 인스턴스 꼴의 선의 판 변형 {} 셰이더를 짓지 못해 선의 판에 그리지 않는다. {}", variant_index, error);
					Err(error)
				}
			};
			self.layout_line_variants.insert(key, line_variant);
		}
		matches!(self.layout_line_variants.get(&key), Some(Ok(_)))
	}

	//==============================================================================
	/// 갈래를 넣은 선의 판 프로그램 미리 짓기. (원본 prepareLineProgram, 변형 번호는 LINE_VARIANT_ 비트의 합, 짓지 못하면 false)
	//==============================================================================
	pub(crate) fn prepare_line_program(&mut self, gl: &GlContext, variant_index: usize) -> bool {
		self.ensure_line_variant(gl, variant_index)
	}

	//==============================================================================
	/// 스킨 모형의 뼈 행렬 버퍼를 빌릴 렌더러의 모음 정하기. (원본 setJointBlockRenderer, 그리기 줄이 선의 판을 그리기 앞에 주고 끝나면 None 으로 뺀다)
	/// - 스킨 모형(SkinnedModel)의 드로어블은 몸, 그림자, 깊이 먼저 그리기가 쓰는 렌더러의 모형마다 버퍼를 같이 쓴다. 그래서 선의 판을 켜도 뼈 행렬은 자세가 바뀐 프레임에 한 번만 올린다.
	/// - 주지 않으면(줄 없이 이 객체만으로 그릴 때) 이 객체의 버퍼 하나에 올린다.
	//==============================================================================
	pub(crate) fn set_joint_block_source(&mut self, joint_block_source: Option<(Rc<JointBlockBufferPool>, u64)>) {
		self.joint_block_source = joint_block_source;
	}

	//==============================================================================
	/// 모프 선의 판 프로그램 미리 짓기. (처음 모프 그리기의 멈춤을 피할 때, 원본 prepareMorphProgram, ToonRenderer::prepare_material 의 모프 짝)
	/// - 그리기 줄의 미리 짓기(ToonRenderer::prewarm_draw_queue)는 선의 판에 모프 타깃이 있는 모형이 담겼으면 이것을 맡아 짓는다. 그리기 줄 없이 그리는 게임이 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 짓지 못하면 false. (한 번 알리고 그 뒤로는 모프 없이 그린다)
	///
	/// # 예제
	/// 표정(모프 타깃)을 쓰는 캐릭터를 불러온 뒤 모프 선의 판을 미리 짓기
	/// ```rust,no_run
	/// use vanilla::ScreenOutline;
	///
	/// fn prepare(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut screen_outline = ScreenOutline::new(gl)?;
	/// 	assert!(screen_outline.prepare_morph_program(gl), "morph line program is not ready");
	/// 	screen_outline.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_morph_program(&mut self, gl: &GlContext) -> bool {
		self.prepare_line_program(gl, LINE_VARIANT_MORPH)
	}

	//==============================================================================
	/// 디졸브 선의 판 프로그램 미리 짓기. (처음 디졸브 그리기의 멈춤을 피할 때, 원본 prepareDissolveProgram)
	/// - 그리기 줄의 미리 짓기(ToonRenderer::prewarm_draw_queue)는 선의 판에 dissolve_mode 를 준 것이 담겼으면 이것을 맡아 짓는다. 그리기 줄 없이 그리는 게임이 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_morphed`: 모프 타깃을 거는 디졸브 선의 판인지. (원본 기본 false, 모프 가중치를 쓸 모형은 true 로도 한 번 부른다)
	///
	/// # 돌려줌
	/// 짓지 못하면 false. (한 번 알리고 그 뒤로는 디졸브 없이 그린다)
	///
	/// # 예제
	/// 녹아 사라질 모형을 불러온 뒤 디졸브 선의 판을 미리 짓기
	/// ```rust,no_run
	/// use vanilla::ScreenOutline;
	///
	/// fn prepare(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut screen_outline = ScreenOutline::new(gl)?;
	/// 	assert!(screen_outline.prepare_dissolve_program(gl, false), "dissolve line program is not ready");
	/// 	screen_outline.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_dissolve_program(&mut self, gl: &GlContext, is_morphed: bool) -> bool {
		self.prepare_line_program(gl, read_line_variant_index(is_morphed, true, false, false))
	}

	//==============================================================================
	/// 양면이나 알파 시험을 넣은 선의 판 프로그램 미리 짓기. (처음 그런 그리기의 멈춤을 피할 때, 원본 prepareSurfaceProgram)
	/// - 그리기 줄의 미리 짓기(ToonRenderer::prewarm_draw_queue)는 선의 판에 그런 것이 담겼으면 이것을 맡아 짓는다. 그리기 줄 없이 그리는 게임이 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_double_sided`: 뒷면을 그리는지. (그리기 꼴의 cull_mode 나 재질의 면 버리기가 Back 이 아닌 것)
	/// - `is_alpha_tested`: 알파 문턱을 준 그리기인지.
	/// - `is_morphed`: 모프 타깃도 거는지. (원본 기본 false)
	/// - `is_dissolved`: 디졸브도 넣는지. (원본 기본 false)
	///
	/// # 돌려줌
	/// 짓지 못하면 false. (넷 다 거짓이면 늘 지어져 있는 기본 선의 판이라 true)
	///
	/// # 예제
	/// 양면 나뭇잎을 불러온 뒤 선의 판을 미리 짓기
	/// ```rust,no_run
	/// use vanilla::ScreenOutline;
	///
	/// fn prepare(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut screen_outline = ScreenOutline::new(gl)?;
	/// 	assert!(screen_outline.prepare_surface_program(gl, true, true, false, false), "surface line program is not ready");
	/// 	screen_outline.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_surface_program(&mut self, gl: &GlContext, is_double_sided: bool, is_alpha_tested: bool, is_morphed: bool, is_dissolved: bool) -> bool {
		let variant_index = read_line_variant_index(is_morphed, is_dissolved, is_double_sided, is_alpha_tested);
		variant_index == 0 || self.prepare_line_program(gl, variant_index)
	}

	//==============================================================================
	/// 갈래를 넣은 선의 판 프로그램의 컴파일 맡기기. (원본 startLineProgramBuild, ToonRenderer::prewarm_draw_queue 의 맡기는 길이 부른다, 이미 지었거나 맡겼으면 하지 않는다)
	///
	/// # 돌려줌
	/// 새로 맡겼으면 true.
	//==============================================================================
	pub(crate) fn start_line_program_build(&mut self, gl: &GlContext, variant_index: usize) -> bool {
		if self.line_variants[variant_index].is_some() || self.pending_line_programs[variant_index].is_some() {
			return false;
		}
		let (vertex_shader, fragment_shader) = read_line_variant_sources(variant_index);
		match ShaderProgram::create_named(gl, &format!("ScreenOutline/line {:b}", variant_index), &vertex_shader, &fragment_shader, &read_line_attribute_locations(), true) {
			Ok(pending_program) => {
				self.pending_line_programs[variant_index] = Some(pending_program);
				true
			}
			Err(_) => {
				// 컨텍스트를 잃은 탓 같은 실패는 그릴 때 다시 짓고 알린다.
				false
			}
		}
	}

	//==============================================================================
	/// 디졸브 유니폼 올리기와 마스크 텍스처 묶기. (원본 uploadLineDissolveUniforms, 그 프로그램을 쓴 뒤, ToonRenderer 의 디졸브 유니폼과 같은 값, 마스크를 주지 않은 그리기는 흰 텍스처)
	//==============================================================================
	fn upload_line_dissolve_uniforms(gl: &GlContext, line_program: &ShaderProgram, dissolve: &ToonDissolve, white_texture: Option<GlTexture>) {
		let values = dissolve.read_uniform_values(false);
		unsafe {
			for (index, name) in DISSOLVE_UNIFORM_NAMES.iter().enumerate() {
				let offset = index * 4;
				gl.uniform_4_f64(line_program.get_uniform_location(gl, name).as_ref(), values[offset], values[offset + 1], values[offset + 2], values[offset + 3]);
			}
		}
		ScreenOutline::bind_line_texture(gl, LINE_CONTROL_TEXTURE_UNIT, dissolve.read_mask_texture().or(white_texture));
	}

	//==============================================================================
	/// 선의 판이 읽을 텍스처 묶기. (원본 bindLineTexture, 흰 텍스처와 스트리밍 단계는 부르는 쪽이 고른다)
	//==============================================================================
	fn bind_line_texture(gl: &GlContext, unit: u32, texture: Option<GlTexture>) {
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, texture);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 알파 시험 유니폼 올리기와 텍스처 묶기. (원본 uploadLineAlphaTestUniforms, 그 프로그램을 쓴 뒤, 값은 몸의 재질 블록과 같다)
	/// - 툰은 그리기 꼴의 바탕 텍스처와 상자 투영, 셰이더를 든 재질은 재질의 불투명도, 바탕 텍스처, 오파시티 맵이다. 머티리얼 표면 조각이 바꾼 알파는 들지 않는다. (알파 시험 그림자 깊이와 같다)
	//==============================================================================
	fn upload_line_alpha_test_uniforms(gl: &GlContext, line_program: &ShaderProgram, mesh: &ToonMesh, options: &LineDrawOptions, white_texture: Option<GlTexture>) {
		let mut opacity = options.alpha * options.tint_color[3];
		let mut box_projection_scale = 0.0;
		let mut base_color_texture = options.base_color_texture;
		let mut opacity_texture = None;
		if let Some(mesh_material) = options.mesh_material {
			opacity *= mesh_material.read_mesh_opacity();
			let mut material_texture = None;
			for (uniform_name, texture) in mesh_material.read_mesh_texture_list() {
				match uniform_name.as_ref() {
					// 알파 칸에 담은 오파시티 맵(SkinMaterial)은 바탕색 텍스처의 자리로 읽는다. (이 판은 그 텍스처의 알파만 읽는다)
					"baseColorTexture" | "opacityAlphaTexture" => material_texture = texture,
					"opacityTexture" => opacity_texture = texture,
					_ => {}
				}
			}
			base_color_texture = base_color_texture.or(material_texture);
		}
		else if base_color_texture.is_some() {
			box_projection_scale = options.box_projection_scale.max(0.0);
		}
		let uv_transform = options.uv_transform;
		unsafe {
			gl.uniform_4_f64(line_program.get_uniform_location(gl, "alphaTestSettings").as_ref(), read_line_alpha_cutoff(options.mesh_material, options.alpha_cutoff), opacity, box_projection_scale, if options.mesh_material.is_some() && mesh.has_vertex_color { 1.0 } else { 0.0 });
			gl.uniform_4_f64(line_program.get_uniform_location(gl, "alphaTestUvTransform").as_ref(), uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3]);
		}
		ScreenOutline::bind_line_texture(gl, LINE_BASE_COLOR_TEXTURE_UNIT, base_color_texture.or(white_texture));
		ScreenOutline::bind_line_texture(gl, LINE_OPACITY_TEXTURE_UNIT, opacity_texture.or(white_texture));
	}

	//==============================================================================
	/// 텍스처 좌표 움직임의 유니폼과 마스크. (원본 uploadLineUvMotionUniforms, 움직임을 넣은 선의 판만, 몸과 같은 값)
	//==============================================================================
	fn upload_line_uv_motion_uniforms(gl: &GlContext, line_program: &ShaderProgram, uv_motion: &ToonUvMotion, white_texture: Option<GlTexture>) {
		let values = uv_motion.read_uniform_values();
		unsafe {
			gl.uniform_3_f64(line_program.get_uniform_location(gl, "uvMotion").as_ref(), values[0], values[1], values[2]);
			gl.uniform_4_f64(line_program.get_uniform_location(gl, "uvMotionBasis").as_ref(), values[3], values[4], values[5], values[6]);
		}
		ScreenOutline::bind_line_texture(gl, LINE_UV_MOTION_MASK_TEXTURE_UNIT, uv_motion.mask_texture.or(white_texture));
	}

	//==============================================================================
	/// 재질 판 유니폼 올리기와 텍스처 묶기. (원본 uploadLineMaterialUniforms, 그 프로그램을 쓴 뒤, 값은 read_draw_reflector 와 같은 재질 값이고 텍스처와 텍스처 좌표는 몸과 같다)
	//==============================================================================
	fn upload_line_material_uniforms(gl: &GlContext, line_program: &ShaderProgram, options: &LineDrawOptions, color_space: ColorSpace, white_texture: Option<GlTexture>) {
		let Some(mesh_material) = options.mesh_material else {
			return;
		};
		let uv_transform = options.uv_transform;
		let surface = mesh_material.read_light_bake_material();
		let textures = read_reflector_textures(mesh_material);
		// 바탕 텍스처를 푸는 길은 몸과 같다. (감마 색 공간은 그대로 읽히는 텍스처만 빼고 2.2, 선형 색 공간은 값 그대로 올린 텍스처만 sRGB)
		let mut block_values = [0.0f32; 32];
		mesh_material.write_mesh_material_block(&mut block_values);
		let encoded_value = block_values[22];
		let decode_value = match color_space {
			ColorSpace::Linear => if encoded_value > 1.5 { 2.0 } else { 0.0 },
			ColorSpace::Gamma => if encoded_value > 0.5 { 1.0 } else { 0.0 },
		};
		unsafe {
			gl.uniform_4_f64(line_program.get_uniform_location(gl, "materialUvTransform").as_ref(), uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3]);
			gl.uniform_4_f64(line_program.get_uniform_location(gl, "materialBaseColor").as_ref(), surface.base_color[0], surface.base_color[1], surface.base_color[2], if textures.base_color_texture.is_some() { decode_value } else { 0.0 });
			gl.uniform_3_f64(line_program.get_uniform_location(gl, "materialFactors").as_ref(), surface.metallic, surface.roughness, if textures.glossiness_texture.is_some() { 1.0 } else { 0.0 });
		}
		ScreenOutline::bind_line_texture(gl, LINE_BASE_COLOR_TEXTURE_UNIT, options.base_color_texture.or(textures.base_color_texture).or(white_texture));
		ScreenOutline::bind_line_texture(gl, LINE_METALLIC_ROUGHNESS_TEXTURE_UNIT, options.metallic_roughness_texture.or(textures.metallic_roughness_texture).or(white_texture));
		ScreenOutline::bind_line_texture(gl, LINE_GLOSSINESS_TEXTURE_UNIT, options.glossiness_texture.or(textures.glossiness_texture).or(white_texture));
		ScreenOutline::bind_line_texture(gl, LINE_SPECULAR_TEXTURE_UNIT, options.specular_texture.or(textures.specular_texture).or(white_texture));
	}

	//==============================================================================
	/// 1 x 1 흰 텍스처가 있게 하기. (원본 createWhiteTexture, 디졸브 선의 판의 마스크나 알파 시험 선의 판의 텍스처를 주지 않은 그리기, 짓지 못하면 None 이라 다음에 다시 짓는다)
	//==============================================================================
	fn ensure_white_texture(&mut self, gl: &GlContext) {
		if self.white_texture.is_none() {
			self.white_texture = crate::graphics3d::renderer3d::upload_texture(gl, 1, 1, &[255, 255, 255, 255], crate::graphics3d::renderer3d::ToonTextureOptions { is_mipmapped: false, ..crate::graphics3d::renderer3d::ToonTextureOptions::default() }, ColorSpace::Gamma).ok();
		}
	}

	//==============================================================================
	/// 모프 선의 판 유니폼 올리기와 텍스처 묶기. (원본 uploadLineMorphUniforms, 그 프로그램을 쓴 뒤, ToonRenderer 의 모프 유니폼과 같은 값)
	//==============================================================================
	fn upload_line_morph_uniforms(gl: &GlContext, line_morph_program: &ShaderProgram, morph: &ToonMorphTexture, morph_weights: &[f32]) {
		let mut morph_weight_values = [0.0f32; MORPH_WEIGHT_VECTOR_COUNT * 4];
		for (index, value) in morph_weight_values.iter_mut().enumerate().take(morph.target_count.min(morph_weights.len())) {
			*value = morph_weights[index];
		}
		unsafe {
			gl.uniform_1_i32(line_morph_program.get_uniform_location(gl, "morphTargetCount").as_ref(), morph.target_count as i32);
			gl.uniform_1_i32(line_morph_program.get_uniform_location(gl, "morphRowsPerTarget").as_ref(), morph.rows_per_target as i32);
			gl.uniform_1_i32(line_morph_program.get_uniform_location(gl, "morphTextureWidth").as_ref(), morph.texture_width as i32);
			gl.uniform_1_i32(line_morph_program.get_uniform_location(gl, "morphFirstVertex").as_ref(), morph.first_vertex as i32);
			gl.uniform_1_i32(line_morph_program.get_uniform_location(gl, "morphVertexCount").as_ref(), morph.vertex_count as i32);
			gl.uniform_4_f32_slice(line_morph_program.get_uniform_location(gl, "morphWeights[0]").as_ref(), &morph_weight_values);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_MORPH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(morph.texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 번호 그리기 끝. (가는 선은 씨앗 쪽 판 하나를 고르고, 굵은 선은 씨앗을 고르고 점프 플러딩으로 넓힌 뒤, 프레임버퍼와 뷰포트와 상태를 돌린다)
	/// - 가는 선(굵기가 약 3.24 선의 판 픽셀 이하): 화면 전체 패스가 씨앗 쪽 판 하나다. 섞기가 둘레 3 x 3 화소의 씨앗을 본다. (씨앗, 모으기, 넓히기 없음)
	/// - 굵은 선: 씨앗, 모으기, 넓히기 걸음마다 한 패스. (씨앗 판과 넓히기 판은 처음 굵은 선을 그을 때 짓는다)
	/// - 판을 통째로 덮어쓰는 패스는 앞에 판 비우기(clear_buffer_u32_slice, clear_buffer_f32_slice)를 불러 옛 내용을 읽어 들이지 않게 한다. (타일 GPU 의 판 불러오기를 없앰, 원본과 같은 자리)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_line_ids(&mut self, gl: &GlContext) {
		if !self.is_drawing_line_ids {
			return;
		}
		self.is_drawing_line_ids = false;
		let line_widths = self.read_line_widths();
		self.line_widths = line_widths;
		let (frame, mut line_target) = match (self.frame, self.line_target.take()) {
			(Some(frame), Some(line_target)) => {
				(frame, line_target)
			}
			(_, line_target) => {
				self.line_target = line_target;
				self.restore_state(gl);
				return;
			}
		};
		// 줄인 선의 판의 덮는 몫 셈이 번호 색 표를 읽으므로 표를 먼저 올린다. (바뀐 때만 올림)
		let is_scaled = line_target.width != frame.viewport[2].max(1) || line_target.height != frame.viewport[3].max(1);
		let is_line_color_enabled = is_scaled && self.line_color_count > 0 && self.upload_line_color_table(gl);
		self.draw_end_passes(gl, &frame, &mut line_target, line_widths, is_line_color_enabled);
		self.line_target = Some(line_target);
		self.restore_state(gl);
	}

	//==============================================================================
	/// 번호 그리기 끝의 패스들. (end_line_ids 가 부른다, 길을 가리고 가면이나 씨앗과 넓히기까지 셈, 상태 되돌리기는 부른 쪽)
	//==============================================================================
	fn draw_end_passes(&self, gl: &GlContext, frame: &LineFrame, line_target: &mut LineTarget, line_widths: [f64; 2], is_line_color_enabled: bool) {
		line_target.jump_flood_index = None;
		line_target.outline_path = OutlinePath::None;
		// 바깥 선과 꺾임 선이 모두 0 이면 선의 판(노멀, 번호, 깊이)만 남긴다. (모서리 어둠의 미리 그리기, draw_outline 은 긋지 않는다)
		if line_widths[0] <= 0.0 && line_widths[1] <= 0.0 {
			return;
		}
		// 선의 판이 그리는 영역보다 작으면(set_resolution_scale) 굵기를 선의 판 화소로 재어 가는 선 길을 가린다.
		let viewport_width = frame.viewport[2].max(1);
		let viewport_height = frame.viewport[3].max(1);
		let line_scale_x = line_target.width as f64 / viewport_width as f64;
		let line_scale_y = line_target.height as f64 / viewport_height as f64;
		let is_scaled = line_target.width != viewport_width || line_target.height != viewport_height;
		let is_thin_line = line_widths[0].max(line_widths[1]) * line_scale_x.min(line_scale_y) <= thin_line_maximum_width();
		if !is_thin_line && !ScreenOutline::read_jump_flood_target(gl, line_target) {
			return;
		}
		unsafe {
			gl.set_device_vertex_input(Some(self.empty_vertex_array));
			crate::core::glstatecache::viewport(gl, 0, 0, line_target.width, line_target.height);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, false);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::disable(gl, glow::BLEND);

			// 가는 선: 씨앗 쪽 판 고르기 한 패스.
			if is_thin_line {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(line_target.edge_mask_framebuffer));
				gl.clear_buffer_u32_slice(glow::COLOR, 0, &ZERO_CLEAR_VALUE);
				self.use_edge_program(gl, &self.edge_mask_program, line_target, frame, line_widths);
				crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
				line_target.outline_path = OutlinePath::Thin;
				if is_scaled && ScreenOutline::read_coverage_target(gl, line_target) {
					self.draw_thin_coverage(gl, line_target, line_widths, line_scale_x, line_scale_y, is_line_color_enabled);
					line_target.outline_path = OutlinePath::ThinScaled;
				}
				self.unbind_end_textures(gl);
				return;
			}

			// 1. 씨앗 고르기.
			let (seed_framebuffer, seed_texture) = match (line_target.seed_framebuffer, line_target.seed_texture) {
				(Some(seed_framebuffer), Some(seed_texture)) => {
					(seed_framebuffer, seed_texture)
				}
				_ => {
					return;
				}
			};
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(seed_framebuffer));
			gl.clear_buffer_u32_slice(glow::COLOR, 0, &ZERO_CLEAR_VALUE);
			self.use_edge_program(gl, &self.seed_program, line_target, frame, line_widths);
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + DEPTH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);

			// 2. 넓히기 판으로 모으기. (줄인 판이면 칸마다 가장 가까운 씨앗)
			let point_scale_x = line_target.width as f64 / line_target.jump_flood_width as f64;
			let point_scale_y = line_target.height as f64 / line_target.jump_flood_height as f64;
			let seed_gather_program = &self.seed_gather_program;
			crate::core::glstatecache::viewport(gl, 0, 0, line_target.jump_flood_width, line_target.jump_flood_height);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(line_target.jump_flood_framebuffers[0]));
			gl.clear_buffer_u32_slice(glow::COLOR, 0, &ZERO_CLEAR_VALUE);
			seed_gather_program.use_program(gl);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(seed_texture));
			gl.uniform_1_i32(seed_gather_program.get_uniform_location(gl, "seedTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			gl.uniform_2_f64(seed_gather_program.get_uniform_location(gl, "pointScale").as_ref(), point_scale_x, point_scale_y);
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);

			// 3. 점프 플러딩. (그리는 영역 굵기의 반과 덮는 몫의 반 픽셀을 넓히기 판 칸으로, 섞을 때 보는 2x2 칸만큼 더)
			let jump_flood_program = &self.jump_flood_program;
			jump_flood_program.use_program(gl);
			gl.uniform_1_i32(jump_flood_program.get_uniform_location(gl, "seedTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			gl.uniform_2_f64(jump_flood_program.get_uniform_location(gl, "pointScale").as_ref(), point_scale_x, point_scale_y);
			let reach = (line_widths[0].max(line_widths[1]) * 0.5 + 0.5) * line_scale_x.min(line_scale_y) / point_scale_x.min(point_scale_y) + 1.5;
			let mut seed_index = 0usize;
			for step_size in read_jump_flood_steps(reach) {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(line_target.jump_flood_framebuffers[1 - seed_index]));
				gl.clear_buffer_u32_slice(glow::COLOR, 0, &ZERO_CLEAR_VALUE);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.jump_flood_textures[seed_index]));
				gl.uniform_1_i32(jump_flood_program.get_uniform_location(gl, "stepSize").as_ref(), step_size);
				crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
				seed_index = 1 - seed_index;
			}
			line_target.jump_flood_index = Some(seed_index);
			line_target.outline_path = OutlinePath::JumpFlood;
			self.unbind_end_textures(gl);
		}
	}

	//==============================================================================
	/// 줄인 선의 판 해상도에서 가는 선의 덮는 몫(곱한 색)을 한 번 셈하기. (섞기와 같은 셈, 거리는 그리는 영역 화소로 잰다)
	//==============================================================================
	fn draw_thin_coverage(&self, gl: &GlContext, line_target: &LineTarget, line_widths: [f64; 2], line_scale_x: f64, line_scale_y: f64, is_line_color_enabled: bool) {
		let coverage_framebuffer = match line_target.coverage_framebuffer {
			Some(coverage_framebuffer) => {
				coverage_framebuffer
			}
			None => {
				return;
			}
		};
		let program = &self.thin_coverage_program;
		let line_color_texture = if is_line_color_enabled { self.line_color_texture } else { None };
		let color = self.color;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(coverage_framebuffer));
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			program.use_program(gl);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.edge_mask_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COMPOSITE_LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.line_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COMPOSITE_DEPTH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.depth_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_COLOR_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, line_color_texture);
			let location = |name: &str| program.get_uniform_location(gl, name);
			gl.uniform_1_i32(location("edgeMaskTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("lineTexture").as_ref(), COMPOSITE_LINE_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("depthTexture").as_ref(), COMPOSITE_DEPTH_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("lineColorTexture").as_ref(), LINE_COLOR_TEXTURE_UNIT as i32);
			gl.uniform_1_f64(location("lineColorEnabled").as_ref(), if is_line_color_enabled { 1.0 } else { 0.0 });
			gl.uniform_2_f64(location("lineScale").as_ref(), line_scale_x, line_scale_y);
			gl.uniform_2_f64(location("lineWidths").as_ref(), line_widths[0], line_widths[1]);
			gl.uniform_1_f64(location("creaseOpacity").as_ref(), self.crease_opacity);
			gl.uniform_4_f64(location("outlineColor").as_ref(), color[0], color[1], color[2], color[3]);
			gl.uniform_1_f64(location("hdrOutput").as_ref(), if self.is_hdr_output { 1.0 } else { 0.0 });
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_COLOR_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COMPOSITE_DEPTH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 경계를 보는 프로그램(씨앗, 가는 선의 씨앗 쪽 판)을 쓰고 선의 판, 깊이, 카메라, 문턱을 묶기.
	//==============================================================================
	fn use_edge_program(&self, gl: &GlContext, program: &ShaderProgram, line_target: &LineTarget, frame: &LineFrame, line_widths: [f64; 2]) {
		let projection = frame.projection_matrix.read_elements();
		let view = frame.view_matrix.read_elements();
		unsafe {
			program.use_program(gl);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.line_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + DEPTH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.depth_texture));
			let location = |name: &str| program.get_uniform_location(gl, name);
			gl.uniform_1_i32(location("lineTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("depthTexture").as_ref(), DEPTH_TEXTURE_UNIT as i32);
			gl.uniform_matrix_3_f32_slice(location("viewRotation").as_ref(), false, &[(view[0]) as f32, (view[1]) as f32, (view[2]) as f32, (view[4]) as f32, (view[5]) as f32, (view[6]) as f32, (view[8]) as f32, (view[9]) as f32, (view[10]) as f32]);
			gl.uniform_4_f64(location("projectionScale").as_ref(), projection[0], projection[5], projection[8], projection[9]);
			gl.uniform_4_f64(location("projectionDepth").as_ref(), projection[10], projection[14], projection[12], projection[13]);
			gl.uniform_1_f64(location("isPerspective").as_ref(), if frame.is_perspective { 1.0 } else { 0.0 });
			gl.uniform_1_f64(location("depthThreshold").as_ref(), self.depth_threshold);
			gl.uniform_1_f64(location("depthMargin").as_ref(), self.depth_margin);
			gl.uniform_1_f64(location("creaseCosine").as_ref(), if line_widths[1] > 0.0 { self.crease_cosine } else { -2.0 });
		}
	}

	//==============================================================================
	/// end_line_ids 가 묶은 텍스처 풀기. (선의 판 유닛과 깊이 유닛, 버텍스 어레이)
	//==============================================================================
	fn unbind_end_textures(&self, gl: &GlContext) {
		unsafe {
			for texture_unit in [DEPTH_TEXTURE_UNIT, LINE_TEXTURE_UNIT] {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + texture_unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			gl.set_device_vertex_input(None);
		}
	}

	//==============================================================================
	/// 바깥선 긋기. (가는 선은 씨앗 쪽 판, 굵은 선은 넓힌 씨앗 판으로 begin_line_ids 때의 그리는 영역에 섞는다, 깊이는 보지도 쓰지도 않는다, 스텐실은 그대로)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn draw_outline(&mut self, gl: &GlContext) {
		let (frame, outline_path) = match (self.frame, self.line_target.as_ref()) {
			(Some(frame), Some(line_target)) if line_target.outline_path != OutlinePath::None => {
				(frame, line_target.outline_path)
			}
			_ => {
				return;
			}
		};
		if outline_path == OutlinePath::ThinScaled {
			self.draw_coverage_blit(gl);
			return;
		}
		let is_thin_line = outline_path == OutlinePath::Thin;
		let (seed_texture, line_texture, depth_texture, point_scale, line_scale) = match self.line_target.as_ref() {
			Some(line_target) => {
				let seed_texture = if is_thin_line { Some(line_target.edge_mask_texture) } else { line_target.jump_flood_index.and_then(|jump_flood_index| line_target.jump_flood_textures.get(jump_flood_index).copied()) };
				match seed_texture {
					Some(seed_texture) => {
						(seed_texture, line_target.line_texture, line_target.depth_texture, [line_target.width as f64 / line_target.jump_flood_width as f64, line_target.height as f64 / line_target.jump_flood_height as f64], [line_target.width as f64 / frame.viewport[2].max(1) as f64, line_target.height as f64 / frame.viewport[3].max(1) as f64])
					}
					None => {
						return;
					}
				}
			}
			None => {
				return;
			}
		};
		self.save_state(gl);
		let is_line_color_enabled = self.line_color_count > 0 && self.upload_line_color_table(gl);
		let line_color_texture = if is_line_color_enabled { self.line_color_texture } else { None };
		let composite_program = if is_thin_line { &self.thin_composite_program } else { &self.composite_program };
		let viewport = frame.viewport;
		let color = self.color;
		let line_widths = self.line_widths;
		unsafe {
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, false);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
			composite_program.use_program(gl);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(seed_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COMPOSITE_LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COMPOSITE_DEPTH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(depth_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_COLOR_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, line_color_texture);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			let location = |name: &str| composite_program.get_uniform_location(gl, name);
			if is_thin_line {
				gl.uniform_1_i32(location("edgeMaskTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			}
			else {
				gl.uniform_1_i32(location("seedTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
				gl.uniform_2_f64(location("pointScale").as_ref(), point_scale[0], point_scale[1]);
				gl.uniform_2_f64(location("lineScale").as_ref(), line_scale[0], line_scale[1]);
			}
			gl.uniform_1_i32(location("lineTexture").as_ref(), COMPOSITE_LINE_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("depthTexture").as_ref(), COMPOSITE_DEPTH_TEXTURE_UNIT as i32);
			gl.uniform_1_i32(location("lineColorTexture").as_ref(), LINE_COLOR_TEXTURE_UNIT as i32);
			gl.uniform_1_f64(location("lineColorEnabled").as_ref(), if is_line_color_enabled { 1.0 } else { 0.0 });
			gl.uniform_4_f64(location("viewportRect").as_ref(), viewport[0] as f64, viewport[1] as f64, viewport[2].max(1) as f64, viewport[3].max(1) as f64);
			gl.uniform_2_f64(location("lineWidths").as_ref(), line_widths[0], line_widths[1]);
			gl.uniform_1_f64(location("creaseOpacity").as_ref(), self.crease_opacity);
			gl.uniform_4_f64(location("outlineColor").as_ref(), color[0], color[1], color[2], color[3]);
			gl.uniform_1_f64(location("hdrOutput").as_ref(), if self.is_hdr_output { 1.0 } else { 0.0 });
			gl.set_device_vertex_input(Some(self.empty_vertex_array));
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			gl.set_device_vertex_input(None);
			for texture_unit in [LINE_TEXTURE_UNIT, COMPOSITE_LINE_TEXTURE_UNIT, COMPOSITE_DEPTH_TEXTURE_UNIT, LINE_COLOR_TEXTURE_UNIT] {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + texture_unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		self.restore_state(gl);
	}

	//==============================================================================
	/// 줄인 선의 판의 덮는 몫 판을 그리는 영역에 쌍선형으로 한 번 읽어 섞기.
	//==============================================================================
	fn draw_coverage_blit(&mut self, gl: &GlContext) {
		let (frame, coverage_texture) = match (self.frame, self.line_target.as_ref().and_then(|line_target| line_target.coverage_texture)) {
			(Some(frame), Some(coverage_texture)) => {
				(frame, coverage_texture)
			}
			_ => {
				return;
			}
		};
		self.save_state(gl);
		let viewport = frame.viewport;
		let program = &self.coverage_blit_program;
		unsafe {
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, false);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
			program.use_program(gl);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(coverage_texture));
			gl.uniform_1_i32(program.get_uniform_location(gl, "coverageTexture").as_ref(), LINE_TEXTURE_UNIT as i32);
			gl.uniform_4_f64(program.get_uniform_location(gl, "viewportRect").as_ref(), viewport[0] as f64, viewport[1] as f64, viewport[2].max(1) as f64, viewport[3].max(1) as f64);
			gl.set_device_vertex_input(Some(self.empty_vertex_array));
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			gl.set_device_vertex_input(None);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		self.restore_state(gl);
	}

	//==============================================================================
	/// 번호 색 표를 텍스처에 올리기. (처음이면 짓고, 바뀐 때만 통째로 64 KB 를 올린다)
	///
	/// # 돌려줌
	/// 텍스처가 있으면 true.
	//==============================================================================
	fn upload_line_color_table(&mut self, gl: &GlContext) -> bool {
		if self.line_color_texture.is_some() && !self.is_line_color_table_dirty {
			return true;
		}
		let size = [LINE_COLOR_TABLE_WIDTH, (SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1) / LINE_COLOR_TABLE_WIDTH];
		unsafe {
			let unpack_alignment = crate::core::glstatecache::get_parameter_i32(gl, glow::UNPACK_ALIGNMENT);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LINE_COLOR_TEXTURE_UNIT);
			match self.line_color_texture {
				Some(texture) => {
					gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size }, TextureFormat::Rgba8Unorm, &self.line_color_table, TextureFormat::Rgba8Unorm.compute_row_byte_count(size[0]));
				}
				None => {
					let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
					let initial_data = Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&self.line_color_table] });
					self.line_color_texture = gl.create_device_texture(&TextureDescriptor { initial_data, ..TextureDescriptor::new_plane("OutlineLineColor", TextureFormat::Rgba8Unorm, size, sampler) }).ok();
				}
			}
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
		}
		self.is_line_color_table_dirty = self.line_color_texture.is_none();
		!self.is_line_color_table_dirty
	}

	//==============================================================================
	/// 그린 모형의 거리 더하기. (초점 거리를 주지 않은 원근에서 쓴다, 보기 공간의 앞쪽 거리)
	//==============================================================================
	fn add_drawn_distance(&mut self, mesh: &ToonMesh, model_matrix: &Matrix4) {
		let frame = match self.frame.as_ref() {
			Some(frame) => {
				frame
			}
			None => {
				return;
			}
		};
		let (center, _) = mesh.get_bounding_sphere();
		let world_point = model_matrix.transform_point(center[0], center[1], center[2]);
		let view_point = frame.view_matrix.transform_point(world_point.x, world_point.y, world_point.z);
		if view_point.z < 0.0 {
			self.drawn_distance_sum += -view_point.z;
			self.drawn_distance_count += 1;
		}
	}

	//==============================================================================
	/// 경계 구가 이번 프레임의 절두체 안에 드는지.
	//==============================================================================
	fn is_visible(&self, mesh: &ToonMesh, model_matrix: &Matrix4) -> bool {
		let frame = match self.frame.as_ref() {
			Some(frame) => {
				frame
			}
			None => {
				return false;
			}
		};
		let (center, bounding_radius) = mesh.get_bounding_sphere();
		let transformed_center = model_matrix.transform_point(center[0], center[1], center[2]);
		let elements = model_matrix.read_elements();
		let scale_x = (elements[0] * elements[0] + elements[1] * elements[1] + elements[2] * elements[2]).sqrt();
		let scale_y = (elements[4] * elements[4] + elements[5] * elements[5] + elements[6] * elements[6]).sqrt();
		let scale_z = (elements[8] * elements[8] + elements[9] * elements[9] + elements[10] * elements[10]).sqrt();
		let radius = bounding_radius * (scale_x.max(scale_y).max(scale_z));
		frame.frustum_planes.iter().all(|plane| plane[0] * transformed_center.x + plane[1] * transformed_center.y + plane[2] * transformed_center.z + plane[3] >= -radius)
	}

	//==============================================================================
	/// 선의 판 읽기. (크기가 바뀌면 다시 지음, 짓지 못하면 None)
	//==============================================================================
	fn read_line_target(&mut self, gl: &GlContext, width: i32, height: i32, jump_flood_width: i32, jump_flood_height: i32) -> Option<&LineTarget> {
		let is_same_size = matches!(self.line_target.as_ref(), Some(line_target) if line_target.width == width && line_target.height == height && line_target.jump_flood_width == jump_flood_width && line_target.jump_flood_height == jump_flood_height);
		if !is_same_size {
			self.delete_line_target(gl);
			self.line_target = ScreenOutline::create_line_target(gl, width, height, jump_flood_width, jump_flood_height);
		}
		self.line_target.as_ref()
	}

	//==============================================================================
	/// 선의 판 텍스처 하나 짓기. (가장자리 늘이기, is_linear 가 거짓이면 가까운 칸 거르기, 묶은 채로 둔다)
	//==============================================================================
	fn create_target_texture(gl: &GlContext, label: &str, format: TextureFormat, texture_width: i32, texture_height: i32, is_linear: bool) -> Option<GlTexture> {
		let sampler = SamplerDescriptor::new(is_linear, MipmapFilter::None, WrapMode::ClampToEdge);
		gl.create_device_texture(&TextureDescriptor::new_target_plane(label, format, [texture_width as u32, texture_height as u32], sampler)).ok()
	}

	//==============================================================================
	/// 선의 판 프레임버퍼 하나 짓기. (색 판과 깊이, 그리기에 묶은 채로 둔다, 다 됐는지 함께 돌려준다)
	//==============================================================================
	fn create_target_framebuffer(gl: &GlContext, label: &str, color_textures: &[GlTexture], depth_texture: Option<GlTexture>) -> Option<(GlFramebuffer, bool)> {
		let colors: Vec<Option<RenderTargetAttachment>> = color_textures.iter().map(|color_texture| Some(RenderTargetAttachment::new_plane(*color_texture))).collect();
		let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label, colors: &colors, depth_stencil: depth_texture.map(RenderTargetAttachment::new_plane), resolve_source: None }).ok()?;
		Some((framebuffer, gl.check_device_render_target(framebuffer).is_ok()))
	}

	//==============================================================================
	/// 선의 판 짓기. (선의 판 해상도의 노멀과 번호 RGBA8, 깊이 24, 가는 선의 씨앗 쪽 판 R8UI, 씨앗과 넓히기 판은 굵은 선을 그을 때, 앞의 프레임버퍼와 텍스처는 돌린다)
	//==============================================================================
	fn create_line_target(gl: &GlContext, width: i32, height: i32, jump_flood_width: i32, jump_flood_height: i32) -> Option<LineTarget> {
		unsafe {
			let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
			let previous_texture = crate::graphics3d::read_texture_binding(gl);
			let line_texture = ScreenOutline::create_target_texture(gl, "OutlineLine", TextureFormat::Rgba8Unorm, width, height, false)?;
			let depth_texture = ScreenOutline::create_target_texture(gl, "OutlineDepth", TextureFormat::Depth24, width, height, false)?;
			let edge_mask_texture = ScreenOutline::create_target_texture(gl, "OutlineEdgeMask", TextureFormat::R8Uint, width, height, false)?;
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			let (framebuffer, is_line_complete) = ScreenOutline::create_target_framebuffer(gl, "OutlineLine", &[line_texture], Some(depth_texture))?;
			let (edge_mask_framebuffer, is_edge_mask_complete) = ScreenOutline::create_target_framebuffer(gl, "OutlineEdgeMask", &[edge_mask_texture], None)?;
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			let line_target = LineTarget {
				framebuffer,
				line_texture,
				depth_texture,
				edge_mask_framebuffer,
				edge_mask_texture,
				seed_framebuffer: None,
				seed_texture: None,
				jump_flood_framebuffers: Vec::new(),
				jump_flood_textures: Vec::new(),
				jump_flood_index: None,
				coverage_framebuffer: None,
				coverage_texture: None,
				outline_path: OutlinePath::None,
				material_framebuffer: None,
				material_texture: None,
				is_material_drawn: false,
				width,
				height,
				jump_flood_width,
				jump_flood_height,
			};
			if !is_line_complete || !is_edge_mask_complete {
				ScreenOutline::delete_target_objects(gl, &line_target);
				return None;
			}
			Some(line_target)
		}
	}

	//==============================================================================
	/// 재질 판 짓기. (원본 readMaterialTarget, RGBA8, 선의 판과 같은 크기, 선의 판과 재질 판을 색 판 둘로 묶은 프레임버퍼, 처음 재질 판을 그릴 때 한 번)
	///
	/// # 돌려줌
	/// 판이 있으면 true. (짓지 못하면 false)
	//==============================================================================
	fn read_material_target(gl: &GlContext, line_target: &mut LineTarget) -> bool {
		if line_target.material_texture.is_some() {
			return true;
		}
		unsafe {
			let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
			let previous_texture = crate::graphics3d::read_texture_binding(gl);
			let material_texture = ScreenOutline::create_target_texture(gl, "OutlineMaterial", TextureFormat::Rgba8Unorm, line_target.width, line_target.height, false);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			let Some(material_texture) = material_texture else {
				return false;
			};
			let Some((framebuffer, is_complete)) = ScreenOutline::create_target_framebuffer(gl, "OutlineMaterial", &[line_target.line_texture, material_texture], Some(line_target.depth_texture)) else {
				gl.delete_device_texture(material_texture);
				return false;
			};
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			if !is_complete {
				gl.delete_device_render_target(framebuffer);
				gl.delete_device_texture(material_texture);
				return false;
			}
			line_target.material_framebuffer = Some(framebuffer);
			line_target.material_texture = Some(material_texture);
		}
		true
	}

	//==============================================================================
	/// 굵은 선의 씨앗 판과 넓히기 판 짓기. (처음 굵은 선을 그을 때 한 번, 가는 선만 쓰면 짓지 않는다)
	///
	/// # 돌려줌
	/// 판이 있으면 true. (못 지으면 false, 그 프레임은 긋지 않는다)
	//==============================================================================
	fn read_jump_flood_target(gl: &GlContext, line_target: &mut LineTarget) -> bool {
		if line_target.seed_texture.is_some() {
			return true;
		}
		unsafe {
			let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
			let previous_texture = crate::graphics3d::read_texture_binding(gl);
			let mut texture_list: Vec<GlTexture> = Vec::new();
			let mut framebuffer_list: Vec<GlFramebuffer> = Vec::new();
			let mut is_complete = true;
			let size_list = [(line_target.width, line_target.height), (line_target.jump_flood_width, line_target.jump_flood_height), (line_target.jump_flood_width, line_target.jump_flood_height)];
			for (texture_width, texture_height) in size_list {
				match ScreenOutline::create_target_texture(gl, "OutlineJumpFlood", TextureFormat::Rgba16Uint, texture_width, texture_height, false) {
					Some(texture) => {
						texture_list.push(texture);
					}
					None => {
						is_complete = false;
					}
				}
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			if is_complete {
				for texture in texture_list.iter() {
					match ScreenOutline::create_target_framebuffer(gl, "OutlineJumpFlood", &[*texture], None) {
						Some((framebuffer, is_framebuffer_complete)) => {
							framebuffer_list.push(framebuffer);
							is_complete = is_complete && is_framebuffer_complete;
						}
						None => {
							is_complete = false;
						}
					}
				}
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			if !is_complete {
				for framebuffer in framebuffer_list {
					gl.delete_device_render_target(framebuffer);
				}
				for texture in texture_list {
					gl.delete_device_texture(texture);
				}
				return false;
			}
			line_target.seed_texture = Some(texture_list[0]);
			line_target.seed_framebuffer = Some(framebuffer_list[0]);
			line_target.jump_flood_textures = vec![texture_list[1], texture_list[2]];
			line_target.jump_flood_framebuffers = vec![framebuffer_list[1], framebuffer_list[2]];
		}
		true
	}

	//==============================================================================
	/// 줄인 선의 판의 가는 선 덮는 몫 판 짓기. (RGBA8 곱한 색, 쌍선형, 처음 줄여 가는 선을 그을 때 한 번)
	///
	/// # 돌려줌
	/// 판이 있으면 true. (못 지으면 false, 그때 가는 선은 섞기 한 패스 길로 간다)
	//==============================================================================
	fn read_coverage_target(gl: &GlContext, line_target: &mut LineTarget) -> bool {
		if line_target.coverage_texture.is_some() {
			return true;
		}
		unsafe {
			let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
			let previous_texture = crate::graphics3d::read_texture_binding(gl);
			let texture = ScreenOutline::create_target_texture(gl, "OutlineCoverage", TextureFormat::Rgba8Unorm, line_target.width, line_target.height, true);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			let Some(texture) = texture else {
				return false;
			};
			let framebuffer = ScreenOutline::create_target_framebuffer(gl, "OutlineCoverage", &[texture], None);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			match framebuffer {
				Some((framebuffer, true)) => {
					line_target.coverage_framebuffer = Some(framebuffer);
					line_target.coverage_texture = Some(texture);
					true
				}
				Some((framebuffer, false)) => {
					gl.delete_device_render_target(framebuffer);
					gl.delete_device_texture(texture);
					false
				}
				None => {
					gl.delete_device_texture(texture);
					false
				}
			}
		}
	}

	//==============================================================================
	/// 선의 판 지우기.
	//==============================================================================
	fn delete_line_target(&mut self, gl: &GlContext) {
		if let Some(line_target) = self.line_target.take() {
			ScreenOutline::delete_target_objects(gl, &line_target);
		}
	}

	//==============================================================================
	/// 선의 판의 GL 객체 지우기. (굵은 선과 덮는 몫 판은 지었으면)
	//==============================================================================
	fn delete_target_objects(gl: &GlContext, line_target: &LineTarget) {
		gl.delete_device_render_target(line_target.framebuffer);
		gl.delete_device_render_target(line_target.edge_mask_framebuffer);
		gl.delete_device_texture(line_target.line_texture);
		gl.delete_device_texture(line_target.depth_texture);
		gl.delete_device_texture(line_target.edge_mask_texture);
		if let Some(seed_framebuffer) = line_target.seed_framebuffer {
			gl.delete_device_render_target(seed_framebuffer);
		}
		if let Some(seed_texture) = line_target.seed_texture {
			gl.delete_device_texture(seed_texture);
		}
		for jump_flood_framebuffer in line_target.jump_flood_framebuffers.iter() {
			gl.delete_device_render_target(*jump_flood_framebuffer);
		}
		for jump_flood_texture in line_target.jump_flood_textures.iter() {
			gl.delete_device_texture(*jump_flood_texture);
		}
		if let Some(coverage_framebuffer) = line_target.coverage_framebuffer {
			gl.delete_device_render_target(coverage_framebuffer);
		}
		if let Some(coverage_texture) = line_target.coverage_texture {
			gl.delete_device_texture(coverage_texture);
		}
		if let Some(material_framebuffer) = line_target.material_framebuffer {
			gl.delete_device_render_target(material_framebuffer);
		}
		if let Some(material_texture) = line_target.material_texture {
			gl.delete_device_texture(material_texture);
		}
	}

	//==============================================================================
	/// 그리기 상태 적어 두기.
	//==============================================================================
	fn save_state(&mut self, gl: &GlContext) {
		unsafe {
			let mut viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			let mut clear_color = [0.0f32; 4];
			crate::core::glstatecache::get_parameter_f32_slice(gl, glow::COLOR_CLEAR_VALUE, &mut clear_color);
			self.saved_state = Some(SavedState {
				is_blend_enabled: crate::core::glstatecache::is_enabled(gl, glow::BLEND),
				is_depth_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST),
				is_cull_face_enabled: crate::core::glstatecache::is_enabled(gl, glow::CULL_FACE),
				is_scissor_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST),
				depth_mask: crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK),
				depth_function: crate::core::glstatecache::get_parameter_i32(gl, glow::DEPTH_FUNC),
				front_face: crate::core::glstatecache::get_parameter_i32(gl, glow::FRONT_FACE),
				blend_source_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_RGB),
				blend_destination_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_RGB),
				blend_source_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_ALPHA),
				blend_destination_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_ALPHA),
				clear_color,
				program: crate::graphics3d::read_program_binding(gl),
				vertex_array: crate::graphics3d::read_vertex_array_binding(gl),
				viewport,
				framebuffer: crate::graphics3d::read_framebuffer_binding(gl),
			});
		}
	}

	//==============================================================================
	/// 적어 둔 상태로 돌리기.
	//==============================================================================
	fn restore_state(&mut self, gl: &GlContext) {
		let saved_state = match self.saved_state.take() {
			Some(saved_state) => {
				saved_state
			}
			None => {
				return;
			}
		};
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
			crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			crate::core::glstatecache::clear_color(gl, saved_state.clear_color[0], saved_state.clear_color[1], saved_state.clear_color[2], saved_state.clear_color[3]);
			gl.set_device_vertex_input(saved_state.vertex_array);
			crate::core::glstatecache::use_program(gl, saved_state.program);
			crate::core::glstatecache::depth_mask(gl, saved_state.depth_mask);
			crate::core::glstatecache::depth_func(gl, saved_state.depth_function as u32);
			crate::core::glstatecache::front_face(gl, saved_state.front_face as u32);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::blend_func_separate(gl, saved_state.blend_source_rgb as u32, saved_state.blend_destination_rgb as u32, saved_state.blend_source_alpha as u32, saved_state.blend_destination_alpha as u32);
			for (capability, is_enabled) in [(glow::BLEND, saved_state.is_blend_enabled), (glow::DEPTH_TEST, saved_state.is_depth_test_enabled), (glow::CULL_FACE, saved_state.is_cull_face_enabled), (glow::SCISSOR_TEST, saved_state.is_scissor_test_enabled)] {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
				else {
					crate::core::glstatecache::disable(gl, capability);
				}
			}
		}
	}

	//==============================================================================
	/// 다 쓴 뒤 지우기. (선의 판, 버텍스 어레이, 프로그램 아홉)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		self.delete_line_target(gl);
		self.joint_block_buffer.destroy(gl);
		for slot in self.batch_slots.drain(..) {
			for (_, vertex_array) in slot.vertex_arrays {
				gl.delete_device_vertex_input(vertex_array);
			}
			gl.delete_device_buffer(slot.buffer);
		}
		if let Some(line_color_texture) = self.line_color_texture.take() {
			gl.delete_device_texture(line_color_texture);
		}
		gl.delete_device_vertex_input(self.empty_vertex_array);
		self.line_program.destroy(gl);
		for line_variant in self.line_variants.iter_mut().filter_map(|line_variant| line_variant.take()).chain(self.layout_line_variants.drain().map(|(_, line_variant)| line_variant)).flatten() {
			line_variant.program.destroy(gl);
		}
		for pending_program in self.pending_line_programs.iter_mut().filter_map(|pending_program| pending_program.take()) {
			pending_program.destroy(gl);
		}
		if let Some(white_texture) = self.white_texture.take() {
			gl.delete_device_texture(white_texture);
		}
		self.seed_program.destroy(gl);
		self.seed_gather_program.destroy(gl);
		self.jump_flood_program.destroy(gl);
		self.composite_program.destroy(gl);
		self.edge_mask_program.destroy(gl);
		self.thin_composite_program.destroy(gl);
		self.thin_coverage_program.destroy(gl);
		self.coverage_blit_program.destroy(gl);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 값으로 옮기는 큰 구조체가 다시 커지지 않는지. (디버그 빌드는 옮길 때마다 스택에 하나씩 두고, 윈도우의 주 스레드 스택은 1 MB 다)
	//==============================================================================
	#[test]
	fn moved_structures_stay_small() {
		assert!(std::mem::size_of::<ScreenOutline>() < 4096, "ScreenOutline {}", std::mem::size_of::<ScreenOutline>());
		assert!(std::mem::size_of::<crate::graphics3d::postprocessstack::PostProcessStack>() < 16384, "PostProcessStack {}", std::mem::size_of::<crate::graphics3d::postprocessstack::PostProcessStack>());
	}

	//==============================================================================
	/// 점프 플러딩 걸음이 바라는 거리를 덮는지.
	//==============================================================================
	#[test]
	fn jump_flood_steps_cover_reach() {
		assert_eq!(read_jump_flood_steps(0.5), vec![1]);
		assert_eq!(read_jump_flood_steps(1.0), vec![1]);
		assert_eq!(read_jump_flood_steps(2.0), vec![2, 1]);
		assert_eq!(read_jump_flood_steps(4.0), vec![4, 2, 1]);
		assert_eq!(read_jump_flood_steps(10.0), vec![8, 4, 2, 1]);
		for reach in 1..200 {
			let steps = read_jump_flood_steps(reach as f64);
			let covered: i32 = steps.iter().sum();
			assert!(covered >= reach);
		}
	}

	//==============================================================================
	/// 선 굵기가 단위를 따르고 한 픽셀 밑으로 내려가지 않는지. (원근의 월드 굵기는 거리에 반비례)
	//==============================================================================
	#[test]
	fn line_widths_follow_unit_and_minimum() {
		assert_eq!(compute_line_widths([3.0, 1.0], OutlineWidthUnit::Pixel, 720, 1.0, false, 0.0), [3.0, 1.0]);
		assert_eq!(compute_line_widths([0.5, 0.0], OutlineWidthUnit::Pixel, 720, 1.0, false, 0.0), [1.0, 0.0]);
		let orthographic_widths = compute_line_widths([0.03, 0.01], OutlineWidthUnit::World, 720, 2.0 / 8.1, false, 0.0);
		assert!((orthographic_widths[0] - 0.03 * 360.0 * 2.0 / 8.1).abs() < 0.001);
		let near_widths = compute_line_widths([0.022, 0.0], OutlineWidthUnit::World, 720, 2.0, true, 2.0);
		let far_widths = compute_line_widths([0.022, 0.0], OutlineWidthUnit::World, 720, 2.0, true, 4.0);
		assert!((near_widths[0] - far_widths[0] * 2.0).abs() < 0.001);
	}

	//==============================================================================
	/// 셰이더가 원본과 같은 꼴인지. (꼴 비트, 씨앗 출력, 걸음 유니폼, 덮는 몫 셈)
	//==============================================================================
	#[test]
	fn shaders_match_original_layout() {
		assert!(LINE_FRAGMENT_SHADER.contains("lineFlags * 64.0"));
		assert!(SEED_FRAGMENT_SHADER.contains("out uvec4 fragmentSeed"));
		assert!(JUMP_FLOOD_FRAGMENT_SHADER.contains("uniform int stepSize"));
		assert!(COMPOSITE_FRAGMENT_SHADER.contains("lineWidths.x * 0.5 - contourDistance + 0.5"));
	}

	//==============================================================================
	/// 툰 셰이더가 DepthNormals 패스를 내고, 그 소스가 선의 판 프로그램(모프면 모프 선의 판)과 글이 바이트까지 같은지. (원본 tests/graphics3d/depthnormalspass.test.mjs 와 같은 것을 본다)
	//==============================================================================
	#[test]
	fn depth_normals_pass_matches_line_programs() {
		use crate::graphics3d::shader::{ShaderLibrary, ShaderPass, ShaderProgramRequest};
		let toon_shader = ShaderLibrary::find("vanilla/toon").unwrap();
		assert!(toon_shader.has_pass(ShaderPass::DepthNormals));
		let line_source_list = ScreenOutline::read_program_sources(ColorSpace::Gamma, true);
		let sources = toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::DepthNormals), ..ShaderProgramRequest::default() }).unwrap();
		assert_eq!(sources.vertex_shader, line_source_list[0].0);
		assert_eq!(sources.fragment_shader, line_source_list[0].1);
		assert!(sources.attribute_locations.iter().any(|(name, location)| name == "instanceLineId" && *location == TOON_INSTANCE_LINE_ID_LOCATION));
		let morph_sources = toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::DepthNormals), is_morphed: true, ..ShaderProgramRequest::default() }).unwrap();
		assert_eq!(morph_sources.vertex_shader, line_source_list[9].0);
		assert_eq!(morph_sources.fragment_shader, line_source_list[9].1);
		// 재질 키워드와 상관없이 같은 소스다. (선의 판은 재질 값을 읽지 않는다)
		let reduced_sources = toon_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::DepthNormals), material_keyword_mask: Some(1), scene_keyword_mask: Some(0), ..ShaderProgramRequest::default() }).unwrap();
		assert_eq!(reduced_sources.vertex_shader, sources.vertex_shader);
		// 다른 엔진 셰이더는 아직 이 패스를 내지 않는다. (선의 판에 그리지 않는다)
		assert!(ShaderLibrary::find("vanilla/lit").is_none_or(|lit_shader| !lit_shader.has_pass(ShaderPass::DepthNormals)));
	}
}

// 번호 셰이더의 어트리뷰트 자리. (툰 몸 어트리뷰트 자리에 인스턴스 버퍼의 선 번호 자리를 더한 것)
fn read_line_attribute_locations<'a>() -> Vec<(&'a str, u32)> {
	let mut locations: Vec<(&'a str, u32)> = TOON_ATTRIBUTE_LOCATIONS.to_vec();
	locations.push(("instanceLineId", TOON_INSTANCE_LINE_ID_LOCATION));
	locations
}

//==============================================================================
/// 선의 판 변형 번호. (LINE_VARIANT_ 비트의 합, 0 은 기본 선의 판)
//==============================================================================
fn read_line_variant_index(is_morphed: bool, is_dissolved: bool, is_double_sided: bool, is_alpha_tested: bool) -> usize {
	[(is_morphed, LINE_VARIANT_MORPH), (is_dissolved, LINE_VARIANT_DISSOLVE), (is_double_sided, LINE_VARIANT_DOUBLE_SIDED), (is_alpha_tested, LINE_VARIANT_ALPHA_TEST)].iter().filter(|(is_enabled, _)| *is_enabled).map(|(_, variant_bit)| variant_bit).sum()
}

//==============================================================================
/// 선의 판이 따를 면 버리기. (선 그리기 꼴이 준 것이 먼저, 셰이더를 든 재질이면 재질의 것, 아니면 Back, 그리기 줄은 몸의 read_draw_cull_mode 를 준다)
//==============================================================================
fn read_line_cull_mode(options: &LineDrawOptions) -> CullMode {
	options.cull_mode.unwrap_or_else(|| options.mesh_material.map_or(CullMode::Back, |mesh_material| mesh_material.get_material_base().get_cull_mode()))
}

//==============================================================================
/// 선의 판의 알파 시험 문턱. (그리기 꼴이 준 것이 먼저, 셰이더를 든 재질이면 재질의 문턱, 0 이면 끔, 몸의 read_draw_alpha_cutoff 와 같은 차례)
//==============================================================================
fn read_line_alpha_cutoff(mesh_material: Option<&dyn MeshMaterial>, alpha_cutoff: f64) -> f64 {
	if alpha_cutoff > 0.0 { alpha_cutoff } else { mesh_material.map_or(0.0, |mesh_material| mesh_material.read_mesh_alpha_cutoff()) }
}

//==============================================================================
/// 그리기 꼴이 고르는 선의 판의 양면과 알파 시험 비트. (원본 readLineSurfaceVariant, 몸이 뒷면을 그리거나 화소를 버리는 것과 같은 조건, 그리기 줄의 묶기와 미리 짓기도 읽는다)
/// - 양면은 몸의 면 버리기(cull_mode)가 Back 이 아닐 때다.
/// - 알파 시험은 그리기 꼴의 alpha_cutoff 나, 주지 않았으면 셰이더를 든 재질의 문턱이 0 보다 클 때다. 텍스처 좌표의 움직임(is_uv_moved)도 준 툰 그리기면 그 비트를 더한다.
/// - 재질 판을 같이 그리는 프레임(is_material_drawn)이면 재질 판 비트를 더하고, 반사에 드는 텍스처가 있는 재질이면(screen_reflection 을 0 으로 끈 그리기는 빼고) 재질 텍스처 비트도 더한다.
//==============================================================================
pub(crate) fn read_line_surface_variant(cull_mode: CullMode, mesh_material: Option<&dyn MeshMaterial>, alpha_cutoff: f64, is_uv_moved: bool, screen_reflection: Option<f64>, is_material_drawn: bool) -> usize {
	let is_alpha_tested = read_line_alpha_cutoff(mesh_material, alpha_cutoff) > 0.0;
	let surface_variant = read_line_variant_index(false, false, cull_mode != CullMode::Back, is_alpha_tested) | if is_alpha_tested && is_uv_moved && mesh_material.is_none() { LINE_VARIANT_UV_MOTION } else { 0 };
	if !is_material_drawn {
		return surface_variant;
	}
	let is_textured = !screen_reflection.is_some_and(|strength| strength <= 0.0) && mesh_material.is_some_and(|mesh_material| read_reflector_textures(mesh_material).is_textured);
	surface_variant | LINE_VARIANT_MATERIAL_TARGET | if is_textured { LINE_VARIANT_MATERIAL } else { 0 }
}

/// 재질에서 화면 공간 반사에 드는 텍스처. (원본 readReflectorTextures 의 돌려줌)
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReflectorTextures {
	/// 하나라도 있는지.
	pub(crate) is_textured: bool,
	/// 거칠기를 정하는 텍스처가 있는지.
	pub(crate) is_roughness_textured: bool,
	pub(crate) base_color_texture: Option<GlTexture>,
	pub(crate) metallic_roughness_texture: Option<GlTexture>,
	pub(crate) glossiness_texture: Option<GlTexture>,
	pub(crate) specular_texture: Option<GlTexture>,
}

//==============================================================================
/// 재질에서 화면 공간 반사에 드는 텍스처 읽기. (원본 readReflectorTextures, LitMaterial 이 아니면 없는 것)
/// - 거칠기는 금속과 거칠기 텍스처(G)와 글로시니스 텍스처, 정면 반사율은 금속(B)과 스페큘러 텍스처, 금속이면 바탕 텍스처가 정한다. 비금속의 바탕 텍스처는 반사에 들지 않아 세지 않는다.
/// - 원본은 재질마다 기억하고, 러스트는 텍스처 키워드를 켠 재질만 목록을 읽는다.
//==============================================================================
pub(crate) fn read_reflector_textures(mesh_material: &dyn MeshMaterial) -> ReflectorTextures {
	let mut textures = ReflectorTextures::default();
	let material_base = mesh_material.get_material_base();
	if !["metallicRoughnessTexture", "glossinessTexture", "specularTexture", "baseTexture"].iter().any(|keyword| material_base.is_keyword_enabled(keyword)) {
		return textures;
	}
	let surface = mesh_material.read_light_bake_material();
	if surface.model != LightBakeModel::Lit {
		return textures;
	}
	for (uniform_name, texture) in mesh_material.read_mesh_texture_list() {
		match uniform_name.as_ref() {
			"baseColorTexture" => textures.base_color_texture = texture,
			"metallicRoughnessTexture" => textures.metallic_roughness_texture = texture,
			"glossinessTexture" => textures.glossiness_texture = texture,
			"specularTexture" => textures.specular_texture = texture,
			_ => {}
		}
	}
	textures.is_roughness_textured = textures.metallic_roughness_texture.is_some() || textures.glossiness_texture.is_some();
	textures.is_textured = textures.is_roughness_textured || textures.specular_texture.is_some() || (surface.metallic > 0.0 && textures.base_color_texture.is_some());
	textures
}

//==============================================================================
/// 선의 판 변형의 (정점, 조각) 소스. (원본 composeLineVertexShader 와 composeLineFragmentShader)
/// - 모프와 디졸브는 지어 둔 글이고, 양면과 알파 시험과 재질 판은 그 글에 갈래의 글을 끼운다. (켜지 않으면 글이 바이트까지 그대로다)
/// - 재질 판을 같이 그리는 프레임의 프로그램은 모두 둘째 색 판에도 적는다. 재질의 텍스처를 읽지 않는 것은 거칠기 1 이다. (색 판이 둘인 프레임버퍼에는 모든 프로그램이 둘 다 적어야 한다)
//==============================================================================
pub(crate) fn read_line_variant_sources(variant_index: usize) -> (Cow<'static, str>, Cow<'static, str>) {
	let is_morphed = variant_index & LINE_VARIANT_MORPH != 0;
	let is_dissolved = variant_index & LINE_VARIANT_DISSOLVE != 0;
	let is_alpha_tested = variant_index & LINE_VARIANT_ALPHA_TEST != 0;
	let (vertex_shader, fragment_shader) = match (is_morphed, is_dissolved) {
		(false, false) => (LINE_VERTEX_SHADER, LINE_FRAGMENT_SHADER),
		(true, false) => (LINE_MORPH_VERTEX_SHADER, LINE_FRAGMENT_SHADER),
		(false, true) => (LINE_DISSOLVE_VERTEX_SHADER, LINE_DISSOLVE_FRAGMENT_SHADER),
		(true, true) => (LINE_MORPH_DISSOLVE_VERTEX_SHADER, LINE_DISSOLVE_FRAGMENT_SHADER),
	};
	let mut vertex_shader = Cow::Borrowed(vertex_shader);
	let mut fragment_shader = Cow::Borrowed(fragment_shader);
	if is_alpha_tested {
		let uv_line = if is_dissolved { "" } else { "in vec4 vertexUv;\n" };
		let position_name = if is_morphed { "morphedPosition" } else { "vertexPosition" };
		let head_text = format!("{}{}{}", uv_line, ALPHA_TEST_VERTEX_HEAD_GLSL, JOINT_BLOCK_GLSL);
		let main_text = format!("\talphaTestUv = vertexUv.xy;\n\talphaTestPosition = {};\n\talphaTestTint = (instanced < 0.5 ? 1.0 : instanceTint.a) * mix(1.0, vertexColor.a, alphaTestSettings.w);\n\tmat4 skinMatrix = readSkinMatrix();\n", position_name);
		vertex_shader = Cow::Owned(vertex_shader.replacen(JOINT_BLOCK_GLSL, &head_text, 1).replacen("\tmat4 skinMatrix = readSkinMatrix();\n", &main_text, 1));
		// 텍스처 좌표의 움직임은 몸과 같은 움직임을 건 좌표로 읽는다. (toonuvmotion.rs)
		let alpha_test_fragment = if variant_index & LINE_VARIANT_UV_MOTION != 0 {
			let motion_head = concat!(uv_motion_glsl_source!(), "float readAlphaTestOpacity() {\n");
			Cow::Owned(ALPHA_TEST_FRAGMENT_GLSL.replacen("float readAlphaTestOpacity() {\n", motion_head, 1).replacen("vec2 uv = alphaTestUv * alphaTestUvTransform.zw + alphaTestUvTransform.xy;", "vec2 uv = applyUvMotion(alphaTestUv * alphaTestUvTransform.zw, alphaTestUvTransform.xy);", 1))
		}
		else {
			Cow::Borrowed(ALPHA_TEST_FRAGMENT_GLSL)
		};
		let dissolve_head = if is_dissolved { concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!()) } else { "" };
		let dissolve_lines = if is_dissolved { "\tapplyDissolve(readDissolveValue());\n" } else { "" };
		let fragment_text = format!("{}{}void main() {{\n\tfloat alphaTestOpacity = readAlphaTestOpacity();\n{}\tif (alphaTestOpacity < alphaTestSettings.x) {{\n\t\tdiscard;\n\t}}\n", alpha_test_fragment, dissolve_head, dissolve_lines);
		fragment_shader = Cow::Owned(LINE_FRAGMENT_SHADER.replacen("void main() {\n", &fragment_text, 1));
	}
	let is_material_textured = variant_index & LINE_VARIANT_MATERIAL != 0;
	if is_material_textured {
		let uv_line = if is_dissolved || is_alpha_tested { "" } else { "in vec4 vertexUv;\n" };
		vertex_shader = Cow::Owned(vertex_shader.replacen(JOINT_BLOCK_GLSL, &format!("{}out vec2 materialUv;\n{}", uv_line, JOINT_BLOCK_GLSL), 1).replacen("\tmat4 skinMatrix = readSkinMatrix();\n", "\tmaterialUv = vertexUv.xy;\n\tmat4 skinMatrix = readSkinMatrix();\n", 1));
		let base_color_line = if is_alpha_tested { "" } else { "uniform sampler2D baseColorTexture;\n" };
		fragment_shader = Cow::Owned(fragment_shader.replacen("void main() {\n", &format!("{}{}void main() {{\n\tvec4 material = readMaterial();\n", base_color_line, MATERIAL_FRAGMENT_GLSL), 1));
	}
	if variant_index & LINE_VARIANT_MATERIAL_TARGET != 0 {
		let material_value = if is_material_textured { "material" } else { "vec4(0.0, 0.0, 0.0, 127.0 / 255.0)" };
		fragment_shader = Cow::Owned(fragment_shader.replacen("out vec4 fragmentLine;\n", "layout(location = 0) out vec4 fragmentLine;\nlayout(location = 1) out vec4 fragmentMaterial;\n", 1).replacen("(highPart + lineFlags * 64.0) / 255.0);\n", &format!("(highPart + lineFlags * 64.0) / 255.0);\n\tfragmentMaterial = {};\n", material_value), 1));
	}
	if variant_index & LINE_VARIANT_DOUBLE_SIDED != 0 {
		fragment_shader = Cow::Owned(fragment_shader.replacen("normalize(worldNormal)", "normalize(gl_FrontFacing ? worldNormal : -worldNormal)", 1));
	}
	(vertex_shader, fragment_shader)
}

//==============================================================================
/// 선의 판 소스에 인스턴스 행렬 조각과 디더 넣기. (원본 insertLineInstanceMatrix, 몸과 같은 조각이라 바람과 사라짐이 몸과 맞는다)
//==============================================================================
fn insert_line_instance_matrix(sources: (Cow<'static, str>, Cow<'static, str>), instance_layout: &InstanceLayout3D, is_morphed: bool) -> (String, String) {
	let (vertex_shader, fragment_shader) = sources;
	let position_text = if is_morphed { "morphedPosition" } else { "vertexPosition" };
	let vertex_shader = insert_instance_matrix(vertex_shader.into_owned(), Some(instance_layout), "mat4 readSkinMatrix() {", LINE_MATRIX_TEXT, position_text);
	let head_text = format!("{}in vec3 vertexPosition;\n", instance_layout.read_declaration_source());
	(vertex_shader.replacen("in vec3 vertexPosition;\n", &head_text, 1), insert_instance_fade(fragment_shader.into_owned(), Some(instance_layout)))
}

//==============================================================================
/// DepthNormals 패스의 소스 읽기. (원본 readDepthNormalsProgramSources, 선의 판에 노멀, 선 번호, 깊이를 그리는 프로그램, 셰이더가 ShaderPass::DepthNormals 로 낸다)
/// - 재질의 셰이더가 이 패스를 내면 그리기 줄이 그 그리기를 선의 판에 그린다. (화면 공간 바깥선과 모서리 어둠이 읽는 판, 유니티 URP 의 DepthNormals 패스)
/// - 엔진 셰이더 셋(vanilla/toon, vanilla/litMesh, vanilla/unlit)이 이 소스를 그 패스로 낸다. ScreenOutline 이 짓는 선의 판 프로그램(모프, 디졸브, 알파 시험을 켠 것도)과 글이 바이트까지 같다.
//==============================================================================
pub(crate) fn read_depth_normals_program_sources(is_morphed: bool, is_dissolved: bool, is_alpha_tested: bool, is_uv_moved: bool) -> ShaderPassSources {
	let (vertex_shader, fragment_shader) = read_line_variant_sources(read_line_variant_index(is_morphed, is_dissolved, false, is_alpha_tested) | if is_uv_moved { LINE_VARIANT_UV_MOTION } else { 0 });
	ShaderPassSources { vertex_shader: vertex_shader.into_owned(), fragment_shader: fragment_shader.into_owned(), attribute_locations: read_line_attribute_locations().into_iter().map(|(name, location)| (String::from(name), location)).collect() }
}

// @shaders-begin
/// 알파 시험 선의 판의 정점 셰이더 선언. (원본 ALPHA_TEST_VERTEX_HEAD_GLSL, main 앞에 두고, 값은 read_line_variant_sources 가 main 안에 끼운다)
const ALPHA_TEST_VERTEX_HEAD_GLSL: &str = "in vec4 vertexColor;
// 알파 시험. (x 문턱, y 불투명도와 틴트 알파를 곱한 것, z 바탕 텍스처의 상자 투영 배, 0 이면 끔, w 꼭짓점 색의 알파를 곱할지)
uniform vec4 alphaTestSettings;
out vec2 alphaTestUv;
out vec3 alphaTestPosition;
out float alphaTestTint;
";
/// 알파 시험 선의 판의 조각 셰이더 글. (원본 ALPHA_TEST_FRAGMENT_GLSL, 툰과 메시 셰이더의 알파 시험 그림자 깊이와 같은 불투명도: 불투명도 x 틴트 알파 x 바탕 텍스처 알파 x 오파시티 맵, 주지 않은 텍스처는 흰 텍스처)
/// - 텍스처는 버리기 앞에서 읽는다. (버린 뒤의 미분은 정해지지 않는다)
const ALPHA_TEST_FRAGMENT_GLSL: &str = "in vec2 alphaTestUv;
in vec3 alphaTestPosition;
in float alphaTestTint;
uniform sampler2D baseColorTexture;
uniform sampler2D opacityTexture;
// 알파 시험. (x 문턱, y 불투명도와 틴트 알파를 곱한 것, z 바탕 텍스처의 상자 투영 배, 0 이면 끔, w 꼭짓점 색의 알파를 곱할지)
uniform vec4 alphaTestSettings;
// 바탕 텍스처의 텍스처 좌표 옮김. (몸의 uvTransform)
uniform vec4 alphaTestUvTransform;
float readAlphaTestOpacity() {
	vec2 uv = alphaTestUv * alphaTestUvTransform.zw + alphaTestUvTransform.xy;
	if (alphaTestSettings.z > 0.0) {
		vec3 localFace = abs(cross(dFdx(alphaTestPosition), dFdy(alphaTestPosition)));
		localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
		vec2 boxUv = localFace.x >= localFace.y && localFace.x >= localFace.z ? alphaTestPosition.zy : (localFace.y >= localFace.z ? alphaTestPosition.xz : alphaTestPosition.xy);
		uv = boxUv * alphaTestSettings.z * alphaTestUvTransform.zw + alphaTestUvTransform.xy;
	}
	return alphaTestSettings.y * alphaTestTint * texture(baseColorTexture, uv).a * texture(opacityTexture, uv).r;
}
";

/// 재질 판에 적을 값을 텍스처에서 읽는 조각 셰이더 글. (원본 MATERIAL_FRAGMENT_GLSL, rgb 정면 반사율, a 는 거칠기 7 비트와 금속인지 1 비트, 재질 텍스처를 읽는 선의 판만)
/// - 몸(meshshaders.rs 의 readSurface)과 같은 텍스처와 텍스처 좌표다. 금속은 바탕색이 반사율이라 바탕 텍스처도 읽는다. 주지 않은 텍스처는 흰 텍스처다.
/// - 꼭짓점 색, 틴트, 재질의 표면 조각이 바꾼 값은 들지 않는다. (알파 시험과 같다)
/// - materialBaseColor 의 w 는 바탕 텍스처를 푸는 길이다. (0 그대로, 1 감마 2.2, 2 sRGB) materialFactors 는 금속, 거칠기, 글로시니스 텍스처를 쓰는지다.
const MATERIAL_FRAGMENT_GLSL: &str = "in vec2 materialUv;
uniform sampler2D metallicRoughnessTexture;
uniform sampler2D glossinessTexture;
uniform sampler2D specularTexture;
uniform vec4 materialUvTransform;
uniform vec4 materialBaseColor;
uniform vec3 materialFactors;
vec4 readMaterial() {
	vec2 uv = materialUv * materialUvTransform.zw + materialUvTransform.xy;
	vec3 color = texture(baseColorTexture, uv).rgb;
	if (materialBaseColor.w > 1.5) {
		color = mix(color / 12.92, pow((color + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), color));
	}
	else if (materialBaseColor.w > 0.5) {
		color = pow(color, vec3(2.2));
	}
	vec4 metallicRoughness = texture(metallicRoughnessTexture, uv);
	float roughness = clamp(materialFactors.y * (1.0 - materialFactors.z * texture(glossinessTexture, uv).r) * metallicRoughness.g, 0.0, 1.0);
	float metallic = clamp(materialFactors.x * metallicRoughness.b, 0.0, 1.0);
	vec3 reflectance = mix(0.04 * texture(specularTexture, uv).rgb, clamp(materialBaseColor.rgb * color, 0.0, 1.0), metallic);
	return vec4(reflectance, (floor(roughness * 127.0 + 0.5) + (metallic >= 0.5 ? 128.0 : 0.0)) / 255.0);
}
";

/// 선의 판에 노멀과 선 번호를 그리는 정점 셰이더. (원본 composeLineVertexShader 의 두 판, 툰 렌더러의 몸 버텍스 어레이를 그대로 쓴다)
/// - instanceLineIds: 0 이면 공통 번호, 1 이면 틴트 칸의 x (draw_mesh_instanced 가 담은 것), 2 면 인스턴스 버퍼의 instanceLineId (draw_mesh_instance_buffer).
/// - 모프 판은 모프 타깃(TOON_MORPH_GLSL)을 뼈대보다 먼저 건다. (툰 몸과 같은 자리, 같은 노멀, 모서리 어둠이 읽는 판도 이것) 모프가 없는 판은 모프를 넣기 전과 글이 바이트까지 같다.
macro_rules! line_vertex_shader_source {
	($dissolve_head:expr, $dissolve_lines:expr, $morph_chunk:expr, $morph_lines:expr, $normal_name:expr, $position_name:expr) => {
		concat!("#version 300 es
in vec3 vertexPosition;
in vec3 vertexNormal;
in vec4 vertexJoints;
in vec4 vertexWeights;
in vec4 instanceMatrix0;
in vec4 instanceMatrix1;
in vec4 instanceMatrix2;
in vec4 instanceMatrix3;
in vec4 instanceTint;
in float instanceLineId;
", $dissolve_head, joint_block_glsl_source!(), "
uniform float skinned;
uniform float instanced;
uniform float instanceLineIds;
uniform mat4 viewProjectionMatrix;
uniform mat4 modelMatrix;
uniform vec3 instanceOrigin;
uniform float lineId;
out vec3 worldNormal;
flat out float surfaceLineId;
", $morph_chunk, "mat4 readSkinMatrix() {
	if (skinned < 0.5) {
		return mat4(1.0);
	}
	return jointMatrices[int(vertexJoints.x)] * vertexWeights.x + jointMatrices[int(vertexJoints.y)] * vertexWeights.y + jointMatrices[int(vertexJoints.z)] * vertexWeights.z + jointMatrices[int(vertexJoints.w)] * vertexWeights.w;
}
void main() {
", $dissolve_lines, $morph_lines, "	mat4 skinMatrix = readSkinMatrix();
	mat4 objectMatrix = instanced > 0.5 ? mat4(vec4(instanceMatrix0.xyz, 0.0), vec4(instanceMatrix1.xyz, 0.0), vec4(instanceMatrix2.xyz, 0.0), vec4(instanceMatrix3.xyz + instanceOrigin, 1.0)) : modelMatrix;
	worldNormal = transpose(inverse(mat3(objectMatrix) * mat3(skinMatrix))) * ", $normal_name, ";
	surfaceLineId = instanced < 0.5 || instanceLineIds < 0.5 ? lineId : (instanceLineIds < 1.5 ? instanceTint.x : instanceLineId);
	gl_Position = viewProjectionMatrix * objectMatrix * skinMatrix * vec4(", $position_name, ", 1.0);
}
")
	};
}
/// 위 정점 셰이더가 모형 행렬을 짓는 셈. (인스턴스 행렬 조각이 이것을 바꾼다)
const LINE_MATRIX_TEXT: &str = "instanced > 0.5 ? mat4(vec4(instanceMatrix0.xyz, 0.0), vec4(instanceMatrix1.xyz, 0.0), vec4(instanceMatrix2.xyz, 0.0), vec4(instanceMatrix3.xyz + instanceOrigin, 1.0)) : modelMatrix";
const LINE_VERTEX_SHADER: &str = line_vertex_shader_source!("", "", "", "", "vertexNormal", "vertexPosition");
/// 디졸브가 읽는 모형의 처음 자리와 텍스처 좌표를 넘기는 선의 판 정점 셰이더. (처음 디졸브 그리기 때 짓는다, toondissolve.rs)
const LINE_DISSOLVE_VERTEX_SHADER: &str = line_vertex_shader_source!(concat!("in vec4 vertexUv;\n", dissolve_vertex_head_glsl_source!()), dissolve_vertex_body_glsl_source!(), "", "", "vertexNormal", "vertexPosition");
/// 모프 타깃을 걸고 디졸브를 넣은 선의 판 정점 셰이더.
const LINE_MORPH_DISSOLVE_VERTEX_SHADER: &str = line_vertex_shader_source!(concat!("in vec4 vertexUv;\n", dissolve_vertex_head_glsl_source!()), dissolve_vertex_body_glsl_source!(), toon_morph_glsl_source!(), "\tvec3 morphedPosition = vertexPosition;\n\tvec3 morphedNormal = vertexNormal;\n\tapplyMorphTargets(morphedPosition, morphedNormal);\n", "morphedNormal", "morphedPosition");
/// 모프 타깃을 거는 선의 판 정점 셰이더. (처음 모프 그리기 때 짓는다)
pub(crate) const LINE_MORPH_VERTEX_SHADER: &str = line_vertex_shader_source!("", "", toon_morph_glsl_source!(), "\tvec3 morphedPosition = vertexPosition;\n\tvec3 morphedNormal = vertexNormal;\n\tapplyMorphTargets(morphedPosition, morphedNormal);\n", "morphedNormal", "morphedPosition");

/// 선의 판의 조각 셰이더. (원본 composeLineFragmentShader 의 두 판, 디졸브 판은 툰 몸이 녹은 자리를 버린다)
macro_rules! line_fragment_shader_source {
	($dissolve_chunk:expr, $dissolve_lines:expr) => {
		concat!("#version 300 es
precision highp float;
in vec3 worldNormal;
flat in float surfaceLineId;
uniform float lineFlags;
out vec4 fragmentLine;
vec2 wrapOctahedron(vec2 value) {
	return (1.0 - abs(value.yx)) * vec2(value.x >= 0.0 ? 1.0 : -1.0, value.y >= 0.0 ? 1.0 : -1.0);
}
", $dissolve_chunk, "void main() {
", $dissolve_lines, "	vec3 normal = normalize(worldNormal);
	normal /= abs(normal.x) + abs(normal.y) + abs(normal.z);
	vec2 folded = normal.y >= 0.0 ? normal.xz : wrapOctahedron(normal.xz);
	float lowPart = mod(surfaceLineId, 256.0);
	float highPart = mod(floor(surfaceLineId / 256.0), 64.0);
	fragmentLine = vec4(folded * 0.5 + 0.5, lowPart / 255.0, (highPart + lineFlags * 64.0) / 255.0);
}
")
	};
}
const LINE_FRAGMENT_SHADER: &str = line_fragment_shader_source!("", "");
const LINE_DISSOLVE_FRAGMENT_SHADER: &str = line_fragment_shader_source!(concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!()), "\tapplyDissolve(readDissolveValue());\n");

const SCREEN_TRIANGLE_VERTEX_SHADER: &str = "#version 300 es
const vec2 TRIANGLE_POINTS[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
void main() {
	gl_Position = vec4(TRIANGLE_POINTS[gl_VertexID], 0.0, 1.0);
}
";

// 씨앗을 고르는 셰이더. (화소와 바로 이웃 넷 사이의 경계마다 선인지 보고, 선이면 그 경계의 가운데를 씨앗으로 쓴다)
// - 씨앗은 반 화소 단위 자리다. (x 가 홀수면 가로 이웃 사이의 세로 경계, y 가 홀수면 세로 이웃 사이의 가로 경계) rg 는 바깥 선, ba 는 꺾임 선.
// - 같은 경계를 양쪽 화소가 함께 씨앗으로 들어도 선은 경계 한가운데 하나다. (선을 화소가 아니라 화소 사이에 둔다)
// - 바깥 선: 한쪽이 빈 곳, 번호가 다름, 같은 번호라도 가린 화소가 가려진 화소의 접평면에서 깊이 문턱과 오차 여유를 더한 것보다 떨어짐. (가린 쪽의 꼴을 따르고, 맞닿은 두 번호는 한쪽만 켜져 있어도 긋는다)
//   가려진 쪽의 접평면만 쓴다. 가린 쪽이 둥근 면의 실루엣이면 그 접평면이 시선을 품어, 뒤의 면이 얼마나 떨어져 있든 거리가 화소 한 칸 밑으로 줄기 때문이다.
//   오차 여유는 이어진 면에서도 생기는 거리의 오차를 잰 것이다: 노멀 8 비트 팔면체의 각 오차 x 두 자리 사이 거리(면이 비스듬할수록 길다), 꺾인 줄을 사이에 둔 두 화소의 화소 한 칸 x 두 노멀이 벌어진 사인, 깊이 24 비트 한 칸.
//   거기에 여유 배율(setDepthMargin)을 곱한다. 두 면이 나란한 턱은 꺾임 몫이 0 이라 화소 한 칸보다 낮아도 잡힌다.
// - 꺾임 선: 같은 번호이고 떨어지지 않았는데 두 노멀이 꺾임 각보다 더 벌어짐. (비스듬한 면과 둥근 면은 접평면 안이라 바깥 선으로 잡히지 않는다)
// - 경계를 보는 함수(readPixel, readEdge)는 가는 선의 씨앗 쪽 판 셰이더와 같이 쓴다. (LINE_EDGE_SHADER_PART)
// - 화소 하나의 값은 구조체가 아니라 벡터 셋으로 나른다. (번호와 꼴과 화소 한 칸의 길이와 깊이 오차, 노멀, 자리)
//   아드레노(갤럭시 Z 폴드3 의 Adreno 660, 크롬 159)는 조각 셰이더의 구조체를 highp 여도 16 비트 실수로 담는다. 자리가 230 이면 0.125 씩 뭉개져 이어진 면이 떨어진 것으로 잡히고 면 위에 검은 줄이 낀다. 벡터와 행렬은 32 비트 그대로다.
const SEED_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform mat3 viewRotation;
uniform vec4 projectionScale;
uniform vec4 projectionDepth;
uniform float isPerspective;
uniform float depthThreshold;
uniform float depthMargin;
uniform float creaseCosine;
const float NORMAL_ERROR = 0.0165;
const float DEPTH_STEP = 1.0 / 16777215.0;
const ivec2 SIDES[4] = ivec2[4](ivec2(1, 0), ivec2(-1, 0), ivec2(0, 1), ivec2(0, -1));
vec3 readNormal(vec2 encoded) {
	vec2 folded = encoded * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(normal);
}
void readPixel(ivec2 pixel, vec2 size, out vec4 values, out vec3 normal, out vec3 position) {
	vec4 value = texelFetch(lineTexture, pixel, 0);
	float highPart = floor(value.a * 255.0 + 0.5);
	float id = floor(value.b * 255.0 + 0.5) + mod(highPart, 64.0) * 256.0;
	float flags = floor(highPart / 64.0);
	normal = normalize(viewRotation * readNormal(value.rg));
	float footprint;
	float depthError;
	float clipDepth = texelFetch(depthTexture, pixel, 0).r * 2.0 - 1.0;
	vec2 clipPoint = (vec2(pixel) + 0.5) / size * 2.0 - 1.0;
	if (isPerspective > 0.5) {
		float viewZ = -projectionDepth.y / (clipDepth + projectionDepth.x);
		position = vec3(-viewZ * (clipPoint.x + projectionScale.z) / projectionScale.x, -viewZ * (clipPoint.y + projectionScale.w) / projectionScale.y, viewZ);
		footprint = -viewZ * 2.0 / (projectionScale.y * size.y);
		depthError = DEPTH_STEP * viewZ * viewZ / abs(projectionDepth.y) * length(position) / max(-viewZ, 1e-6);
	}
	else {
		float viewZ = (clipDepth - projectionDepth.y) / projectionDepth.x;
		position = vec3((clipPoint.x - projectionDepth.z) / projectionScale.x, (clipPoint.y - projectionDepth.w) / projectionScale.y, viewZ);
		footprint = 2.0 / (projectionScale.y * size.y);
		depthError = DEPTH_STEP / abs(projectionDepth.x);
	}
	values = vec4(id, flags, footprint, depthError);
}
bool hasContour(float flags) {
	return flags >= 1.5;
}
bool hasCrease(float flags) {
	return mod(flags, 2.0) > 0.5;
}
int readEdge(vec4 first, vec3 firstNormal, vec3 firstPosition, vec4 second, vec3 secondNormal, vec3 secondPosition) {
	if (first.x < 0.5 && second.x < 0.5) {
		return 0;
	}
	bool isFirstNearer = second.x < 0.5 || (first.x > 0.5 && firstPosition.z >= secondPosition.z);
	vec4 nearPixel = isFirstNearer ? first : second;
	vec4 farPixel = isFirstNearer ? second : first;
	float nearFlags = nearPixel.y;
	if (farPixel.x < 0.5) {
		return hasContour(nearFlags) ? 2 : 0;
	}
	vec3 offset = firstPosition - secondPosition;
	float planeDistance = abs(dot(offset, isFirstNearer ? secondNormal : firstNormal));
	float pixelError = length(offset) * NORMAL_ERROR + nearPixel.z * length(cross(firstNormal, secondNormal)) + nearPixel.w + farPixel.w;
	bool isSeparated = planeDistance > depthThreshold + depthMargin * pixelError;
	if (isSeparated) {
		return hasContour(nearFlags) ? 2 : 0;
	}
	if (abs(first.x - second.x) > 0.5) {
		return hasContour(first.y) || hasContour(second.y) ? 2 : 0;
	}
	if (hasCrease(nearFlags) && dot(firstNormal, secondNormal) < creaseCosine) {
		return 1;
	}
	return 0;
}
out uvec4 fragmentSeed;
const uint NO_SEED = 65535u;
void main() {
	ivec2 size = textureSize(lineTexture, 0);
	vec2 sizeValue = vec2(size);
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	vec4 center;
	vec3 centerNormal;
	vec3 centerPosition;
	readPixel(pixel, sizeValue, center, centerNormal, centerPosition);
	uvec2 contourSeed = uvec2(NO_SEED);
	uvec2 creaseSeed = uvec2(NO_SEED);
	for (int index = 0; index < 4; ++index) {
		ivec2 neighborPixel = pixel + SIDES[index];
		if (neighborPixel.x < 0 || neighborPixel.y < 0 || neighborPixel.x >= size.x || neighborPixel.y >= size.y) {
			continue;
		}
		vec4 neighbor;
		vec3 neighborNormal;
		vec3 neighborPosition;
		readPixel(neighborPixel, sizeValue, neighbor, neighborNormal, neighborPosition);
		int edge = readEdge(center, centerNormal, centerPosition, neighbor, neighborNormal, neighborPosition);
		uvec2 seed = uvec2(pixel * 2 + SIDES[index]);
		if (edge == 2 && contourSeed.x == NO_SEED) {
			contourSeed = seed;
		}
		if (edge == 1 && creaseSeed.x == NO_SEED) {
			creaseSeed = seed;
		}
	}
	fragmentSeed = uvec4(contourSeed, creaseSeed);
}
";

// 가는 선의 씨앗 쪽 판을 고르는 셰이더. (씨앗 셰이더와 같은 차례로 화소마다 바깥 선과 꺾임 선의 첫 경계 쪽을 고르고, 씨앗 자리 대신 쪽 번호만 담는다)
// - 아래 3 비트는 바깥 선, 그 위 3 비트는 꺾임 선의 쪽이다. 0 은 없음, 1 ~ 4 는 SIDES 차례(오른쪽, 왼쪽, 위, 아래)에서 처음 선이 선 쪽. (R8UI 한 바이트)
// - 씨앗은 화소 * 2 + 쪽이므로 씨앗 판과 같은 것을 한 바이트에 담는다. (씨앗 판은 RGBA16UI 8 바이트)
const EDGE_MASK_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform mat3 viewRotation;
uniform vec4 projectionScale;
uniform vec4 projectionDepth;
uniform float isPerspective;
uniform float depthThreshold;
uniform float depthMargin;
uniform float creaseCosine;
const float NORMAL_ERROR = 0.0165;
const float DEPTH_STEP = 1.0 / 16777215.0;
const ivec2 SIDES[4] = ivec2[4](ivec2(1, 0), ivec2(-1, 0), ivec2(0, 1), ivec2(0, -1));
vec3 readNormal(vec2 encoded) {
	vec2 folded = encoded * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(normal);
}
void readPixel(ivec2 pixel, vec2 size, out vec4 values, out vec3 normal, out vec3 position) {
	vec4 value = texelFetch(lineTexture, pixel, 0);
	float highPart = floor(value.a * 255.0 + 0.5);
	float id = floor(value.b * 255.0 + 0.5) + mod(highPart, 64.0) * 256.0;
	float flags = floor(highPart / 64.0);
	normal = normalize(viewRotation * readNormal(value.rg));
	float footprint;
	float depthError;
	float clipDepth = texelFetch(depthTexture, pixel, 0).r * 2.0 - 1.0;
	vec2 clipPoint = (vec2(pixel) + 0.5) / size * 2.0 - 1.0;
	if (isPerspective > 0.5) {
		float viewZ = -projectionDepth.y / (clipDepth + projectionDepth.x);
		position = vec3(-viewZ * (clipPoint.x + projectionScale.z) / projectionScale.x, -viewZ * (clipPoint.y + projectionScale.w) / projectionScale.y, viewZ);
		footprint = -viewZ * 2.0 / (projectionScale.y * size.y);
		depthError = DEPTH_STEP * viewZ * viewZ / abs(projectionDepth.y) * length(position) / max(-viewZ, 1e-6);
	}
	else {
		float viewZ = (clipDepth - projectionDepth.y) / projectionDepth.x;
		position = vec3((clipPoint.x - projectionDepth.z) / projectionScale.x, (clipPoint.y - projectionDepth.w) / projectionScale.y, viewZ);
		footprint = 2.0 / (projectionScale.y * size.y);
		depthError = DEPTH_STEP / abs(projectionDepth.x);
	}
	values = vec4(id, flags, footprint, depthError);
}
bool hasContour(float flags) {
	return flags >= 1.5;
}
bool hasCrease(float flags) {
	return mod(flags, 2.0) > 0.5;
}
int readEdge(vec4 first, vec3 firstNormal, vec3 firstPosition, vec4 second, vec3 secondNormal, vec3 secondPosition) {
	if (first.x < 0.5 && second.x < 0.5) {
		return 0;
	}
	bool isFirstNearer = second.x < 0.5 || (first.x > 0.5 && firstPosition.z >= secondPosition.z);
	vec4 nearPixel = isFirstNearer ? first : second;
	vec4 farPixel = isFirstNearer ? second : first;
	float nearFlags = nearPixel.y;
	if (farPixel.x < 0.5) {
		return hasContour(nearFlags) ? 2 : 0;
	}
	vec3 offset = firstPosition - secondPosition;
	float planeDistance = abs(dot(offset, isFirstNearer ? secondNormal : firstNormal));
	float pixelError = length(offset) * NORMAL_ERROR + nearPixel.z * length(cross(firstNormal, secondNormal)) + nearPixel.w + farPixel.w;
	bool isSeparated = planeDistance > depthThreshold + depthMargin * pixelError;
	if (isSeparated) {
		return hasContour(nearFlags) ? 2 : 0;
	}
	if (abs(first.x - second.x) > 0.5) {
		return hasContour(first.y) || hasContour(second.y) ? 2 : 0;
	}
	if (hasCrease(nearFlags) && dot(firstNormal, secondNormal) < creaseCosine) {
		return 1;
	}
	return 0;
}
out uint fragmentMask;
void main() {
	ivec2 size = textureSize(lineTexture, 0);
	vec2 sizeValue = vec2(size);
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	vec4 center;
	vec3 centerNormal;
	vec3 centerPosition;
	readPixel(pixel, sizeValue, center, centerNormal, centerPosition);
	uint contourSide = 0u;
	uint creaseSide = 0u;
	for (int index = 0; index < 4; ++index) {
		ivec2 neighborPixel = pixel + SIDES[index];
		if (neighborPixel.x < 0 || neighborPixel.y < 0 || neighborPixel.x >= size.x || neighborPixel.y >= size.y) {
			continue;
		}
		vec4 neighbor;
		vec3 neighborNormal;
		vec3 neighborPosition;
		readPixel(neighborPixel, sizeValue, neighbor, neighborNormal, neighborPosition);
		int edge = readEdge(center, centerNormal, centerPosition, neighbor, neighborNormal, neighborPosition);
		if (edge == 2 && contourSide == 0u) {
			contourSide = uint(index + 1);
		}
		if (edge == 1 && creaseSide == 0u) {
			creaseSide = uint(index + 1);
		}
	}
	fragmentMask = contourSide | (creaseSide << 3u);
}
";

// 온 해상도 씨앗을 넓히기 판으로 모으는 셰이더. (넓히기 판 한 칸이 덮는 씨앗 판 칸들 가운데 칸 가운데에 가장 가까운 씨앗을 고른다, 줄이지 않으면 그대로 옮김)
const SEED_GATHER_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp usampler2D seedTexture;
uniform vec2 pointScale;
out uvec4 fragmentSeed;
const uint NO_SEED = 65535u;
float readSeedDistance(vec2 point, uvec2 seed) {
	if (seed.x == NO_SEED) {
		return 1.0e9;
	}
	vec2 offset = abs(point - vec2(seed) * 0.5);
	if ((seed.x & 1u) == 1u) {
		offset.y = max(offset.y - 0.5, 0.0);
	}
	else {
		offset.x = max(offset.x - 0.5, 0.0);
	}
	return length(offset);
}
void main() {
	ivec2 size = textureSize(seedTexture, 0);
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	vec2 point = (vec2(pixel) + 0.5) * pointScale - 0.5;
	ivec2 start = ivec2(floor(vec2(pixel) * pointScale));
	ivec2 end = min(ivec2(ceil((vec2(pixel) + 1.0) * pointScale)), size);
	uvec4 best = uvec4(NO_SEED);
	float bestContour = 1.0e9;
	float bestCrease = 1.0e9;
	for (int offsetY = 0; offsetY < 5; ++offsetY) {
		for (int offsetX = 0; offsetX < 5; ++offsetX) {
			ivec2 samplePixel = start + ivec2(offsetX, offsetY);
			if (samplePixel.x >= end.x || samplePixel.y >= end.y) {
				continue;
			}
			uvec4 seed = texelFetch(seedTexture, samplePixel, 0);
			float contourDistance = readSeedDistance(point, seed.xy);
			if (contourDistance < bestContour) {
				bestContour = contourDistance;
				best.xy = seed.xy;
			}
			float creaseDistance = readSeedDistance(point, seed.zw);
			if (creaseDistance < bestCrease) {
				bestCrease = creaseDistance;
				best.zw = seed.zw;
			}
		}
	}
	fragmentSeed = best;
}
";

// 씨앗 판의 가까운 씨앗을 넓히는 점프 플러딩 한 번. (stepSize 떨어진 이웃 여덟과 자기를 보고 경계 토막까지 가장 가까운 씨앗을 남긴다)
// - 넓히기 판은 줄인 판일 수 있다. 칸 가운데를 그리는 영역 화소 좌표(pointScale 배)로 옮겨 재므로 씨앗 자리는 늘 그리는 영역 화소다.
const JUMP_FLOOD_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp usampler2D seedTexture;
uniform int stepSize;
uniform vec2 pointScale;
out uvec4 fragmentSeed;
const uint NO_SEED = 65535u;
float readSeedDistance(vec2 point, uvec2 seed) {
	if (seed.x == NO_SEED) {
		return 1.0e9;
	}
	vec2 offset = abs(point - vec2(seed) * 0.5);
	if ((seed.x & 1u) == 1u) {
		offset.y = max(offset.y - 0.5, 0.0);
	}
	else {
		offset.x = max(offset.x - 0.5, 0.0);
	}
	return length(offset);
}
void main() {
	ivec2 size = textureSize(seedTexture, 0);
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	vec2 point = (vec2(pixel) + 0.5) * pointScale - 0.5;
	uvec4 best = uvec4(NO_SEED);
	float bestContour = 1.0e9;
	float bestCrease = 1.0e9;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			ivec2 samplePixel = pixel + ivec2(offsetX, offsetY) * stepSize;
			if (samplePixel.x < 0 || samplePixel.y < 0 || samplePixel.x >= size.x || samplePixel.y >= size.y) {
				continue;
			}
			uvec4 seed = texelFetch(seedTexture, samplePixel, 0);
			float contourDistance = readSeedDistance(point, seed.xy);
			if (contourDistance < bestContour) {
				bestContour = contourDistance;
				best.xy = seed.xy;
			}
			float creaseDistance = readSeedDistance(point, seed.zw);
			if (creaseDistance < bestCrease) {
				bestCrease = creaseDistance;
				best.zw = seed.zw;
			}
		}
	}
	fragmentSeed = best;
}
";

// 그리는 영역의 화소마다 가까운 씨앗까지의 거리(그리는 영역 픽셀)로 선이 덮는 몫을 셈해 섞는 셰이더. (미리 곱한 알파)
// - 넓히기 판에서 둘레 2x2 칸의 씨앗을 보고 경계 토막까지의 거리를 그리는 영역 화소로 잰다. 씨앗이 그리는 영역 화소의 경계라 넓히기 판을 줄여도 계단과 점선이 없다.
// - 덮는 몫은 clamp(굵기 / 2 - 거리 + 0.5, 0, 1) 이다. (픽셀 상자로 거른 선, 가장자리가 부드럽다)
// - 번호 색 표를 켜면(lineColorEnabled) 가장 가까운 씨앗의 경계 양쪽 화소에서 앞쪽(깊이가 작은 쪽, 한쪽이 빈 곳이면 다른 쪽) 번호를 읽어 표에서 색을 찾는다.
//   표의 알파가 0 이면 표에 없는 번호라 선 색 그대로다. 바깥 선과 꺾임 선이 따로 찾고, 더 진한 쪽의 색을 쓴다.
// - 색 찾기, 거리, 덮는 몫을 색으로 쓰는 앞부분(COMPOSITE_SHADER_PART)은 가는 선 섞기와 같이 쓴다.
const COMPOSITE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform highp sampler2D lineColorTexture;
uniform float lineColorEnabled;
uniform vec4 viewportRect;
uniform vec2 lineWidths;
uniform float creaseOpacity;
uniform vec4 outlineColor;
uniform float hdrOutput;
uniform vec2 lineScale; // 선의 판 화소 수 / 그리는 영역 화소 수. (1 이면 같은 해상도)
out vec4 fragmentColor;
const uint NO_SEED = 65535u;
float readLineId(ivec2 pixel) {
	vec4 value = texelFetch(lineTexture, pixel, 0);
	return floor(value.b * 255.0 + 0.5) + mod(floor(value.a * 255.0 + 0.5), 64.0) * 256.0;
}
vec4 readSeedColor(uvec2 seed) {
	if (seed.x == NO_SEED) {
		return outlineColor;
	}
	ivec2 size = textureSize(lineTexture, 0);
	ivec2 firstPixel = clamp(ivec2(seed >> 1u), ivec2(0), size - 1);
	ivec2 secondPixel = clamp(ivec2((seed + 1u) >> 1u), ivec2(0), size - 1);
	float firstId = readLineId(firstPixel);
	float secondId = readLineId(secondPixel);
	bool isFirstNearer = secondId < 0.5 || (firstId > 0.5 && texelFetch(depthTexture, firstPixel, 0).r <= texelFetch(depthTexture, secondPixel, 0).r);
	int id = int(isFirstNearer ? firstId : secondId);
	vec4 tableColor = texelFetch(lineColorTexture, ivec2(id % 128, id / 128), 0);
	return tableColor.a > 0.0 ? tableColor : outlineColor;
}
float readSeedDistance(vec2 point, uvec2 seed, vec2 toOutput) {
	if (seed.x == NO_SEED) {
		return 1.0e9;
	}
	vec2 offset = abs(point - vec2(seed) * 0.5);
	if ((seed.x & 1u) == 1u) {
		offset.y = max(offset.y - 0.5, 0.0);
	}
	else {
		offset.x = max(offset.x - 0.5, 0.0);
	}
	return length(offset * toOutput);
}
void writeLineColor(float contourDistance, float creaseDistance, uvec2 contourSeed, uvec2 creaseSeed) {
	float contour = lineWidths.x > 0.0 ? clamp(lineWidths.x * 0.5 - contourDistance + 0.5, 0.0, 1.0) : 0.0;
	float crease = lineWidths.y > 0.0 ? clamp(lineWidths.y * 0.5 - creaseDistance + 0.5, 0.0, 1.0) * creaseOpacity : 0.0;
	vec4 lineColor = outlineColor;
	float strength = max(contour, crease) * outlineColor.a;
	if (lineColorEnabled > 0.5 && max(contour, crease) > 0.0) {
		vec4 contourColor = contour > 0.0 ? readSeedColor(contourSeed) : outlineColor;
		vec4 creaseColor = crease > 0.0 ? readSeedColor(creaseSeed) : outlineColor;
		float contourStrength = contour * contourColor.a;
		float creaseStrength = crease * creaseColor.a;
		lineColor = contourStrength >= creaseStrength ? contourColor : creaseColor;
		strength = max(contourStrength, creaseStrength);
	}
	if (strength < 0.004) {
#ifdef VANILLA_COVERAGE_PASS
		fragmentColor = vec4(0.0);
		return;
#else
		discard;
#endif
	}
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 linearColor = max(lineColor.rgb, vec3(0.0));
	linearColor = mix(linearColor / 12.92, pow((linearColor + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), linearColor));
	vec3 color = hdrOutput > 0.5 ? linearColor : lineColor.rgb;
#else
	vec3 color = hdrOutput > 0.5 ? pow(lineColor.rgb, vec3(2.2)) : lineColor.rgb;
#endif
	fragmentColor = vec4(color * strength, strength);
}
uniform highp usampler2D seedTexture;
uniform vec2 pointScale;
void main() {
	ivec2 size = textureSize(seedTexture, 0);
	vec2 toOutput = 1.0 / lineScale;
	vec2 point = (gl_FragCoord.xy - viewportRect.xy) * lineScale - 0.5;
	ivec2 basePixel = ivec2(floor((point + 0.5) / pointScale - 0.5));
	float contourDistance = 1.0e9;
	float creaseDistance = 1.0e9;
	uvec2 contourSeed = uvec2(NO_SEED);
	uvec2 creaseSeed = uvec2(NO_SEED);
	for (int offsetY = 0; offsetY <= 1; ++offsetY) {
		for (int offsetX = 0; offsetX <= 1; ++offsetX) {
			ivec2 samplePixel = clamp(basePixel + ivec2(offsetX, offsetY), ivec2(0), size - 1);
			uvec4 seed = texelFetch(seedTexture, samplePixel, 0);
			float sampleContourDistance = readSeedDistance(point, seed.xy, toOutput);
			if (sampleContourDistance < contourDistance) {
				contourDistance = sampleContourDistance;
				contourSeed = seed.xy;
			}
			float sampleCreaseDistance = readSeedDistance(point, seed.zw, toOutput);
			if (sampleCreaseDistance < creaseDistance) {
				creaseDistance = sampleCreaseDistance;
				creaseSeed = seed.zw;
			}
		}
	}
	writeLineColor(contourDistance, creaseDistance, contourSeed, creaseSeed);
}
";

// 가는 선을 한 패스로 섞는 셰이더. (점프 플러딩 없이 둘레 3 x 3 화소의 씨앗을 점프 플러딩 마지막 걸음과 같은 차례로 보고 가장 가까운 것까지의 거리로 덮는 몫을 셈한다)
// - 화소 q 의 씨앗은 q * 2 + 쪽이다. 아래 줄부터, 줄 안은 왼쪽부터 보고 거리가 더 작을 때만 바꾼다. (점프 플러딩 걸음 1 과 같은 차례, 같은 거리면 먼저 본 것)
//   그래서 선 색이 다른 두 번호가 맞닿아 같은 거리 토막이 여럿인 자리도 점프 플러딩 길과 거의 같은 쪽을 고른다. (앞 걸음에서 씨앗을 넘겨받은 빈 화소만 다를 수 있다)
// - 씨앗에서 화소까지의 자리는 고리 칸마다 정해진 반 정수라 거리가 정확하다. 거리는 제곱으로 견주고 끝에 한 번 sqrt 한다. 고르기는 갈래 없이 고른다.
// - 색 찾기와 덮는 몫은 점프 플러딩 길과 같은 함수다.
const THIN_COMPOSITE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform highp sampler2D lineColorTexture;
uniform float lineColorEnabled;
uniform vec4 viewportRect;
uniform vec2 lineWidths;
uniform float creaseOpacity;
uniform vec4 outlineColor;
uniform float hdrOutput;
uniform vec2 lineScale; // 선의 판 화소 수 / 그리는 영역 화소 수. (1 이면 같은 해상도)
out vec4 fragmentColor;
const uint NO_SEED = 65535u;
float readLineId(ivec2 pixel) {
	vec4 value = texelFetch(lineTexture, pixel, 0);
	return floor(value.b * 255.0 + 0.5) + mod(floor(value.a * 255.0 + 0.5), 64.0) * 256.0;
}
vec4 readSeedColor(uvec2 seed) {
	if (seed.x == NO_SEED) {
		return outlineColor;
	}
	ivec2 size = textureSize(lineTexture, 0);
	ivec2 firstPixel = clamp(ivec2(seed >> 1u), ivec2(0), size - 1);
	ivec2 secondPixel = clamp(ivec2((seed + 1u) >> 1u), ivec2(0), size - 1);
	float firstId = readLineId(firstPixel);
	float secondId = readLineId(secondPixel);
	bool isFirstNearer = secondId < 0.5 || (firstId > 0.5 && texelFetch(depthTexture, firstPixel, 0).r <= texelFetch(depthTexture, secondPixel, 0).r);
	int id = int(isFirstNearer ? firstId : secondId);
	vec4 tableColor = texelFetch(lineColorTexture, ivec2(id % 128, id / 128), 0);
	return tableColor.a > 0.0 ? tableColor : outlineColor;
}
float readSeedDistance(vec2 point, uvec2 seed, vec2 toOutput) {
	if (seed.x == NO_SEED) {
		return 1.0e9;
	}
	vec2 offset = abs(point - vec2(seed) * 0.5);
	if ((seed.x & 1u) == 1u) {
		offset.y = max(offset.y - 0.5, 0.0);
	}
	else {
		offset.x = max(offset.x - 0.5, 0.0);
	}
	return length(offset * toOutput);
}
void writeLineColor(float contourDistance, float creaseDistance, uvec2 contourSeed, uvec2 creaseSeed) {
	float contour = lineWidths.x > 0.0 ? clamp(lineWidths.x * 0.5 - contourDistance + 0.5, 0.0, 1.0) : 0.0;
	float crease = lineWidths.y > 0.0 ? clamp(lineWidths.y * 0.5 - creaseDistance + 0.5, 0.0, 1.0) * creaseOpacity : 0.0;
	vec4 lineColor = outlineColor;
	float strength = max(contour, crease) * outlineColor.a;
	if (lineColorEnabled > 0.5 && max(contour, crease) > 0.0) {
		vec4 contourColor = contour > 0.0 ? readSeedColor(contourSeed) : outlineColor;
		vec4 creaseColor = crease > 0.0 ? readSeedColor(creaseSeed) : outlineColor;
		float contourStrength = contour * contourColor.a;
		float creaseStrength = crease * creaseColor.a;
		lineColor = contourStrength >= creaseStrength ? contourColor : creaseColor;
		strength = max(contourStrength, creaseStrength);
	}
	if (strength < 0.004) {
#ifdef VANILLA_COVERAGE_PASS
		fragmentColor = vec4(0.0);
		return;
#else
		discard;
#endif
	}
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 linearColor = max(lineColor.rgb, vec3(0.0));
	linearColor = mix(linearColor / 12.92, pow((linearColor + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), linearColor));
	vec3 color = hdrOutput > 0.5 ? linearColor : lineColor.rgb;
#else
	vec3 color = hdrOutput > 0.5 ? pow(lineColor.rgb, vec3(2.2)) : lineColor.rgb;
#endif
	fragmentColor = vec4(color * strength, strength);
}
uniform highp usampler2D edgeMaskTexture;
const vec2 SIDE_OFFSETS[5] = vec2[5](vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0));
float readSideDistance(vec2 base, vec2 side) {
	vec2 offset = max(abs(base + side * 0.5) - abs(side.yx) * 0.5, vec2(0.0));
#ifdef VANILLA_COVERAGE_PASS
	offset *= 1.0 / lineScale;
#endif
	return dot(offset, offset);
}
void main() {
	ivec2 size = textureSize(lineTexture, 0);
#ifdef VANILLA_COVERAGE_PASS
	vec2 point = gl_FragCoord.xy - 0.5;
#else
	vec2 point = gl_FragCoord.xy - viewportRect.xy - 0.5;
#endif
	ivec2 pixel = ivec2(floor(point + 0.5));
	float contourDistance = 1.0e18;
	float creaseDistance = 1.0e18;
	uvec2 contourSeed = uvec2(NO_SEED);
	uvec2 creaseSeed = uvec2(NO_SEED);
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			ivec2 wantedPixel = pixel + ivec2(offsetX, offsetY);
			ivec2 samplePixel = clamp(wantedPixel, ivec2(0), size - 1);
			uint sides = texelFetch(edgeMaskTexture, samplePixel, 0).r;
			sides = samplePixel == wantedPixel ? sides : 0u;
			uint contourSide = sides & 7u;
			uint creaseSide = (sides >> 3u) & 7u;
			vec2 base = vec2(samplePixel) - point;
			vec2 contourOffset = SIDE_OFFSETS[contourSide];
			vec2 creaseOffset = SIDE_OFFSETS[creaseSide];
			float sampleContourDistance = readSideDistance(base, contourOffset);
			float sampleCreaseDistance = readSideDistance(base, creaseOffset);
			bool isTaken = contourSide != 0u && sampleContourDistance < contourDistance;
			contourDistance = isTaken ? sampleContourDistance : contourDistance;
			contourSeed = isTaken ? uvec2(samplePixel * 2 + ivec2(contourOffset)) : contourSeed;
			isTaken = creaseSide != 0u && sampleCreaseDistance < creaseDistance;
			creaseDistance = isTaken ? sampleCreaseDistance : creaseDistance;
			creaseSeed = isTaken ? uvec2(samplePixel * 2 + ivec2(creaseOffset)) : creaseSeed;
		}
	}
	writeLineColor(sqrt(contourDistance), sqrt(creaseDistance), contourSeed, creaseSeed);
}
";

// 줄인 선의 판의 덮는 몫 판(RGBA8, 곱한 색)을 그리는 영역에 쌍선형으로 한 번 읽어 섞는 셰이더. (선의 판을 줄였을 때의 가는 선 길의 마지막 패스, 읽기 한 번)
const COVERAGE_BLIT_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
uniform highp sampler2D coverageTexture;
uniform vec4 viewportRect;
out vec4 fragmentColor;
void main() {
	vec4 color = texture(coverageTexture, (gl_FragCoord.xy - viewportRect.xy) / viewportRect.zw);
	if (color.a < 0.004) {
		discard;
	}
	fragmentColor = color;
}
";

// @shaders-end
