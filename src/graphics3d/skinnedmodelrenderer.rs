//==============================================================================
//! 스킨드 모델 렌더러. (원본 graphics3d/skinnedmodelrenderer.js)
//! - 스키닝 PBR 셰이더 템플릿 + 환경 상태(섀도우 맵 / 장면 빛 / 안개) 소유, 씬당 하나. SkinnedModel 은 데이터/포즈만 갖고,
//!   렌더링은 이 객체가 모델 인스턴스를 받아 한다. 본 패스 GLSL 은 litshader.rs 의 "vanilla/lit" 이다.
//! - 그리는 길은 둘이다. 셰이더를 주지 않고 지으면(new 의 두 소스가 None) 공통 그리기 길(ToonRenderer, get_renderer_3d)로 그린다. 드로어블의 LitMaterial 을 옛 겉모습(LegacyLitMaterial)으로 그리므로 화면은 전용 셰이더로 그리던 것 그대로다.
//!   그래서 공통 기능을 켜면 받는다: draw_with_options 와 draw_depth_with_options 의 꼴(ToonDrawOptions)의 디졸브, LOD 교차 페이드, 틴트, 빛남, UV 옮김, 모서리 어둠(set_ambient_occlusion_texture), 점광과 그 그림자, 해 그림자 판의 캐릭터 칸.
//!   선의 판과 바깥선, 그리기 차례, 후처리까지 받으려면 add_to_draw_queue 로 그리기 줄에 담고 get_renderer_3d 의 렌더러로 그린다. 켜지 않은 기능은 셰이더에도 들어가지 않는다.
//!   대체 소스나 셰이더를 주고 지은 렌더러와 그것을 품은 HumanSkinRenderer 는 받은 셰이더에 유니폼을 걸어 그린다. (아래의 셰이더 프로그램 함수들이 그 프로그램이다, 공통 기능은 받지 않는다)
//!   셰이더를 주지 않은 렌더러의 셰이더 프로그램 함수들은 같은 화면을 내는 참조 프로그램을 준다. 게임이 그것을 직접 쓰면(use_program, get_program, get_uniform_location) 그 렌더러는 그 뒤로 꼴 없는 그리기를 그 프로그램으로 한다.
//!   그래서 유니폼 블록의 바인딩 자리를 바꾼 것처럼 프로그램에 남는 것이 화면에 나온다. 재질의 생성자에 참조로 넘기기만 한 것은 쓴 것이 아니다. (유니폼 값은 그리기마다 렌더러와 재질이 다시 건다)
//!   어느 길이든 프레임버퍼, 뷰포트, 깊이, 섞기, 면 버리기 상태는 부르는 쪽이 건 대로 그린다.
//! - 새 게임은 스킨 모형을 새 겉모습(DrawQueue3D::add_skinned_model, ToonRenderer::draw_skinned_model)으로 그린다. 이 렌더러는 옛 겉모습을 부르는 쪽의 상태로 그리는 길이다. (ARCHITECTURE.md 6 절)
//! - 장면 빛은 get_light_environment_mut 의 LightEnvironment 다. 해의 색, 하늘과 땅의 바탕빛, 채움 빛, 점광과 스포트라이트(8 개까지), 그 그림자 아틀라스(set_shadow_atlas)를 여기서 정한다.
//!   기본 PBR 셰이더("vanilla/lit")가 읽는다. 대체 소스와 사람 피부 셰이더는 해의 방향(sunDirection)만 받는다.
//!   채움 빛과 점광은 있을 때만 셰이더에 들어간다. (처음 그릴 때 그 변형을 짓는다) 해 그림자는 set_shadow(ShadowMap 객체)나 set_shadow_map(깊이 텍스처와 행렬)으로 준다.
//! - 캐릭터 그림자 칸: set_shadow 로 준 판에 캐릭터 칸이 있으면(ShadowMap::set_character_shadow_enabled) 장면 칸을 칸 자리로 읽고, set_receives_character_shadow(true) 뒤의 그리기는 캐릭터 칸까지 받아 두 칸 가운데 더 어두운 쪽을 쓴다. (처음은 받지 않음, 메시 꼴 Lit 과 같은 셈)
//!   set_shadow_map 은 텍스처 전체를 칸 하나로 읽는다. 캐릭터 칸을 켠 판은 set_shadow 로 준다. 대체 소스(엔진의 그림자 받기 글이 없는 것)는 set_shadow 여도 장면 칸만 받는다.
//!   캐릭터 칸에 드리우기는 ShadowMap::begin_character_render 나 ToonRenderer::begin_character_shadow_pass 뒤에 draw_depth(모델, 캐릭터 칸의 행렬)를, 그리기 줄에서는 DrawQueue3D::add_shadow_caster 를 쓴다.
//! - 재질의 렌더 상태: 드로어블마다 재질(MaterialBase)의 스텐실(set_stencil_state), 깊이 비교(set_depth_compare), 깊이 쓰기 끔(set_depth_write(false))을 걸고 그린 뒤 앞의 상태로 돌린다. 처음 값인 재질은 부르는 쪽이 건 깊이 상태 그대로다.
//!   그리기 차례 값(set_render_queue)은 모델 하나의 드로어블끼리의 차례다. (정하지 않은 것은 2000, 알파 컷아웃 2450) 모델 사이의 차례는 draw 를 부르는 차례다. 스텐실이 없는 판이면 한 번 알리고 스텐실 없이 그린다.
//!   그림자 꿰뚫음(LitMaterial::set_shadow_extinction)도 드로어블마다 재질에서 읽는다.
//!   환경맵(LightEnvironment::set_environment_map)을 주면 바탕빛과 반사를 받는다. 짓기는 draw 가 시작할 때 한다. (나눠 짓는 걸음은 draw 마다 나간다) 배경 하늘은 그리지 않는다. (ToonRenderer::draw_sky)
//!   라이트 프로브(LightEnvironment::set_light_probes)를 주면 바탕빛을 모델 자리의 프로브에서 받고, 반사 프로브(set_reflection_probes)를 주면 모델이 든 구역의 프로브를 비춘다. 고르는 자리는 지금 자세의 뼈들을 두르는 구이고, set_probe_anchor 로 정할 수도 있다.
//!   라이트맵(LightEnvironment::set_lightmaps)은 set_lightmap 으로 자리를 준 뒤의 draw 가 두 번째 UV(TEXCOORD_1)로 받는다. (멈춰 있는 배경 모델, 모델 하나가 라이트맵 자리 하나다)
//! - 프래그먼트 셰이더 소스를 주입하면 같은 스키닝/모프 버텍스 경로 위에 다른 셰이딩 템플릿을 세울 수 있다.
//!   (파생 렌더러는 셰이더를 쓴 뒤 고유 유니폼을 설정하고 draw() 를 부른다)
//! - GLSL 은 원본과 같다. (쿡-토런스 GGX, 화면공간 미분 코탄젠트 노멀맵, 3x3 PCF 섀도우, 반구 앰비언트, 거리 안개)
//!   원본 템플릿 문자열의 ${MORPH_GLSL} / ${MORPH_TARGET_MAXIMUM} 은 concat! 과 숫자 96 으로 옮겼다. (시험이 둘이 같은지 본다)
//! - 텍스처 유닛: 0 = base_color, 1 = 섀도우 맵, 2 ~ 8 = 머티리얼 슬롯, 15 = 모프 타깃 텍스처.
//!   섀도우 맵이 없으면 섀도우 유닛에 1x1 비교 깊이 텍스처를 묶는다. (원본과 같다)
//! - 카메라 상대 렌더링: set_render_origin(렌더 원점) 뒤의 그리기는 모델 행렬과 카메라 자리에서 그 원점을 f64 로 뺀 값을 올린다. (ToonRenderer::set_camera_relative_rendering 과 같은 꼴)
//!   보기와 투영은 그 원점을 뺀 점을 받는 것(Camera3D::get_relative_view_projection_matrix), 그림자 행렬도 같은 원점의 것(ShadowMap::get_relative_light_view_projection_matrix)을 준다.
//!   *_with_world_offset 그리기의 world_offset [x, y, z] 은 모델 행렬 앞에 거는 f64 월드 옮김이다. (큰 자리는 행렬 밖에 두어 f32 걸음으로 끊기지 않는다)
//!   원점을 주지 않고(None, 기본) world_offset 도 없으면 예전과 같은 값을 올린다.
//! - 원본과 다른 것:
//!   - 그리기 함수는 gl 과 &mut SkinnedModel 을 받는다. 바뀐 모프 타깃 업로드(원본 update 6단계)와 와이어프레임 인덱스 업로드를
//!     여기서 먼저 한다. 행렬 인자는 원본 getElements() 처럼 &[f64; 16] 이다. (matrix.get_elements())
//!   - set_shadow_map 은 원본처럼 배열을 참조로 들지 않고 16개를 복사해 둔다.
//!   - 생성은 셰이더 컴파일 실패를 오류(Result)로 돌려준다.
//!   - 원본 draw, draw_depth, draw_wireframe 의 마지막 인자 worldOffset 은 *_with_world_offset 함수다. (러스트에 기본 인자가 없음)
//!   - 원본 draw, drawDepth 의 꼴 인자(options, drawableOptionsList)는 draw_with_options, draw_depth_with_options 다.
//!   - 원본은 공통 길의 렌더러가 이 렌더러의 장면 빛 객체를 같이 쥐고, 러스트는 그리기와 get_renderer_3d 앞에 값을 맞춘다. 빛은 get_light_environment_mut 로 바꾼다. (get_renderer_3d 의 렌더러에서 바꾼 빛은 다음에 맞출 때 이 렌더러의 것으로 돌아간다)
//!   - 원본은 참조 프로그램을 쓸 때 짓고, 러스트는 생성 때 짓는다. (get_shader_program 과 ShaderProgram::get_program 이 gl 을 받지 않아 그 자리에서 짓지 못한다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
use crate::core::reachableprogram::{self, ReachableFeature};
use crate::core::shaderprogram::{ProgramUse, ShaderProgram};
use crate::graphics3d::environmentlight::{EnvironmentBlockBuffer, ProbeFeatures, ENVIRONMENT_REFLECTION_SAMPLER_NAME, ENVIRONMENT_REFLECTION_TEXTURE_UNIT, LIGHTMAP_DIRECTION_SAMPLER_NAME, LIGHTMAP_DIRECTION_TEXTURE_UNIT, LIGHTMAP_SAMPLER_NAME, LIGHTMAP_SCALE_OFFSET_NAME, LIGHTMAP_SETTINGS_NAME, LIGHTMAP_TEXTURE_UNIT, LIGHT_PROBE_VALUES_NAME, REFLECTION_PROBE_SAMPLER_NAME, REFLECTION_PROBE_TEXTURE_UNIT, REFLECTION_PROBE_VALUES_NAME};
use crate::graphics3d::reflectionprobe::ReflectionProbeSelection;
use crate::graphics3d::shader::{IndirectMode, Shader, ShaderPass, ShaderProgramRequest};
use crate::graphics3d::jointblock::{joint_block_glsl_source, JointBlockBuffer, MORPH_WEIGHT_VECTOR_COUNT};
use crate::graphics3d::lightenvironment::{LightEnvironment, ReceivedShadowMap, BAKED_FILL_BIT, BAKED_POINT_LIGHT_MASK, BAKED_SUN_BIT, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS};
use crate::graphics3d::lightmap::Lightmap;
use crate::graphics3d::litshader::{insert_skinned_environment, insert_skinned_lightmap_uv, is_skinned_environment_supported, is_skinned_lightmap_supported, morph_glsl_source, read_lit_shader};
// 옛 자리에서도 같은 글. (모프 타깃 GLSL 과 스킨 모형 꼴의 본 패스 원본)
pub use crate::graphics3d::litshader::{MORPH_GLSL, SKINNED_FRAGMENTSHADER_SOURCE, SKINNED_VERTEXSHADER_SOURCE};
use crate::graphics3d::pointlightlist::{read_empty_place_mask, PointLightList};
use crate::graphics3d::renderer3d::{clear_baked_light_uniforms, create_on_unit, upload_light_environment, upload_point_lights};
use crate::graphics3d::drawqueue3d::DrawQueue3D;
use crate::graphics3d::legacylitmaterial::{LegacyLitMaterial, LegacyLitView};
use crate::graphics3d::litmaterial::TEXTURE_UNIT_SHADOWMAP;
use crate::graphics3d::renderer3d::DirectPass3D;
use crate::graphics3d::skinnedmodelmesh::{find_drawable_options, read_skinned_draw_options, DrawableKey3D, DrawableOptions3D};
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer, ToonRendererOptions};
use crate::graphics3d::skinnedmodel::{read_index_format, Drawable, SkinnedModel, SkinnedVertexLayout};
use crate::core::gluniform::GlUniformF64;
use crate::base::matrix4::Matrix4;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};
use crate::graphics3d::shaderprogramcache::{ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};
use crate::graphics3d::shadowmap::{create_relative_light_view_projection_matrix, create_shadow_depth_sampler, read_shadow_bias, read_shadow_depth_range, read_shadow_filter_radius, read_shadow_filter_settings, ReceivedLight, ShadowMap, DEFAULT_SHADOW_FILTER_SETTINGS, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS, SHADOW_ATLAS_MAXIMUM_LIGHTS};
use crate::graphics3d::drawrenderstate::DrawRenderState;
use crate::graphics3d::shadowregion::{find_skinned_shadow_region, insert_skinned_character_shadow, insert_skinned_shadow_region, is_skinned_character_shadow_supported, read_region_light_elements, SkinnedShadowRegion};
use crate::graphics3d::skinshader::{insert_skin_shading_defines, SKIN_SHADING_KEYWORD_DEFINE_TABLE};
use crate::graphics3d::stencilstate::{CompareFunction, StencilState};
use crate::graphics3d::surfacefield::lift_surface_fields;
use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 모프 타깃 텍스처 유닛. (머티리얼 슬롯 0 / 2~8, 섀도우 맵 1, 추가 슬롯 9~ 와 겹치지 않는 값)
pub const MORPH_TEXTURE_UNIT: u32 = 15;
/// 점광과 스포트라이트 그림자 아틀라스의 텍스처 유닛. (머티리얼의 기본 슬롯과 추가 슬롯 9 ~ 14, 모프 15 와 겹치지 않는 값)
const LOCAL_SHADOW_TEXTURE_UNIT: u32 = 16;

/// 장면 빛의 처음 값. (선형, 해의 색은 확산이 바탕색 x 색 x N.L 이 되는 꼴)
const DEFAULT_SUN_COLOR: [f64; 3] = [1.15, 1.05, 0.9];
const DEFAULT_SKY_COLOR: [f64; 3] = [0.52, 0.58, 0.66];
const DEFAULT_GROUND_COLOR: [f64; 3] = [0.3, 0.33, 0.36];
/// 안개의 처음 값. (선형 색, 시작과 끝 거리)
const DEFAULT_FOG_COLOR: [f64; 3] = [0.8, 0.85, 0.92];
const DEFAULT_FOG_RANGE: [f64; 2] = [55.0, 250.0];
/// 장면 빛의 색에 곱할 π. (f32, 셰이더의 LIT_PI 와 같은 수)
#[allow(clippy::approx_constant)]
const LIGHT_COLOR_SCALE: f32 = 3.14159265;
/// 엔진 PBR 의 장면 빛 유니폼을 읽는 프래그먼트가 갖는 선언. (litshader.rs)
const LIT_LIGHT_DECLARATION: &str = "uniform vec3 sunRadiance;";

/// 본 패스 변형 비트와 정의 이름. (그림자 거르기 둘 뒤에 추가 빛 셋, 환경 둘, 라이트 프로브, 반사 프로브 셋, 이 차례로 원본에 넣는다, 환경과 프로브는 정의와 함께 간접광의 글을 바꾼다)
const VARIANT_SHADOW_FILTER_HARD: u32 = 1;
const VARIANT_SHADOW_FILTER_PCSS: u32 = 2;
const VARIANT_FILL_LIGHT: u32 = 4;
const VARIANT_POINT_LIGHTS: u32 = 8;
const VARIANT_LOCAL_SHADOW: u32 = 16;
const VARIANT_ENVIRONMENT_DIFFUSE: u32 = 32;
const VARIANT_ENVIRONMENT_REFLECTION: u32 = 64;
const VARIANT_REFLECTION_PROBE: u32 = 128;
const VARIANT_REFLECTION_PROBE_BLENDING: u32 = 256;
const VARIANT_REFLECTION_PROBE_BOX_PROJECTION: u32 = 512;
const VARIANT_LIGHT_PROBE: u32 = 1024;
const VARIANT_LIGHTMAP: u32 = 2048;
const VARIANT_LIGHTMAP_DIRECTION: u32 = 4096;
const VARIANT_LIGHTMAP_BICUBIC: u32 = 8192;
/// 캐릭터 칸이 있는 해 그림자 판을 받는 변형. (정의와 함께 받기 함수의 글을 바꾼다, shadowregion.rs)
const VARIANT_CHARACTER_SHADOW: u32 = 16384;
/// 그림자 꿰뚫음을 넣은 변형. (재질마다)
const VARIANT_SHADOW_EXTINCTION: u32 = 32768;
/// 재질이 고르는 변형의 첫 비트. (사람 피부의 부위, SKIN_SHADING_KEYWORD_DEFINE_TABLE 의 차례, HumanSkinRenderer 가 재질마다 고른다)
const VARIANT_MATERIAL_SHIFT: u32 = 16;
/// 머리카락 부위의 변형. (정점 셰이더에도 정의를 넣는다)
const VARIANT_SKIN_HAIR: u32 = 1 << (VARIANT_MATERIAL_SHIFT + 1);
const VARIANT_DEFINE_LIST: [(u32, &str); 22] = [(VARIANT_SHADOW_FILTER_HARD, "SHADOW_FILTER_HARD"), (VARIANT_SHADOW_FILTER_PCSS, "SHADOW_FILTER_PCSS"), (VARIANT_FILL_LIGHT, "LIT_FILL_LIGHT"), (VARIANT_POINT_LIGHTS, "LIT_POINT_LIGHTS"), (VARIANT_LOCAL_SHADOW, "LIT_LOCAL_SHADOW"), (VARIANT_LIGHTMAP, "LIT_LIGHTMAP"), (VARIANT_LIGHTMAP_DIRECTION, "LIT_LIGHTMAP_DIRECTION"), (VARIANT_LIGHTMAP_BICUBIC, "LIT_LIGHTMAP_BICUBIC"), (VARIANT_LIGHT_PROBE, "LIT_LIGHT_PROBE"), (VARIANT_ENVIRONMENT_DIFFUSE, "LIT_ENVIRONMENT_DIFFUSE"), (VARIANT_ENVIRONMENT_REFLECTION, "LIT_ENVIRONMENT_REFLECTION"), (VARIANT_REFLECTION_PROBE, "LIT_REFLECTION_PROBE"), (VARIANT_REFLECTION_PROBE_BLENDING, "LIT_BLENDED_REFLECTION_PROBE"), (VARIANT_REFLECTION_PROBE_BOX_PROJECTION, "REFLECTION_PROBE_BOX_PROJECTION"), (VARIANT_CHARACTER_SHADOW, "TOON_CHARACTER_SHADOW"), (VARIANT_SHADOW_EXTINCTION, "TOON_SHADOW_EXTINCTION"), (1 << VARIANT_MATERIAL_SHIFT, SKIN_SHADING_KEYWORD_DEFINE_TABLE[0].1), (VARIANT_SKIN_HAIR, SKIN_SHADING_KEYWORD_DEFINE_TABLE[1].1), (1 << (VARIANT_MATERIAL_SHIFT + 2), SKIN_SHADING_KEYWORD_DEFINE_TABLE[2].1), (1 << (VARIANT_MATERIAL_SHIFT + 3), SKIN_SHADING_KEYWORD_DEFINE_TABLE[3].1), (1 << (VARIANT_MATERIAL_SHIFT + 4), SKIN_SHADING_KEYWORD_DEFINE_TABLE[4].1), (1 << (VARIANT_MATERIAL_SHIFT + 5), SKIN_SHADING_KEYWORD_DEFINE_TABLE[5].1)];

/// 공통 길의 몸을 미리 짓는 칸의 표시. (미리 짓기 열쇠의 재질 번호 자리, 아래 비트는 거르기의 차례, 변형 비트와 겹치지 않는다)
const COMMON_PREWARM_UNIT_BIT: u32 = 0x8000_0000;
/// 해 그림자 거르기의 차례. (공통 길의 미리 짓기 칸)
const SHADOW_FILTER_LIST: [ShadowFilter; 4] = [ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16, ShadowFilter::Pcss32];

/// 재질이 그리기 차례 값을 정하지 않았을 때의 값. (DrawQueue3D 와 같은 값, 유니티 렌더 큐 Geometry, AlphaTest, Transparent)
pub(crate) const SKINNED_RENDER_QUEUE_OPAQUE: i32 = 2000;
pub(crate) const SKINNED_RENDER_QUEUE_ALPHA_TEST: i32 = 2450;
pub(crate) const SKINNED_RENDER_QUEUE_TRANSPARENT: i32 = 3000;

/// 와이어프레임 버텍스 셰이더. (모프 + 스키닝을 그대로 따르는 선 출력, 엔진 표준 꼭짓점 꼴)
const SKINNED_WIREFRAME_VERTEXSHADER_SOURCE: &str = concat!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 5) in vec4 vertexJoints;
layout(location = 6) in vec4 vertexWeights;
uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
", joint_block_glsl_source!(), "
", morph_glsl_source!(), "
void main() {
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vec3(0.0, 1.0, 0.0);
	applyMorphTargets(morphedPosition, morphedNormal);
	mat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)]
		+ vertexWeights.y * jointMatrices[int(vertexJoints.y)]
		+ vertexWeights.z * jointMatrices[int(vertexJoints.z)]
		+ vertexWeights.w * jointMatrices[int(vertexJoints.w)];
	gl_Position = viewProjectionMatrix * modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
}
");

/// 와이어프레임 프래그먼트 셰이더. (단색)
const SKINNED_WIREFRAME_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
uniform vec4 wireframeColor;
out vec4 outputColor;
void main() {
	outputColor = wireframeColor;
}";

//==============================================================================
/// 스킨드 모델 렌더러.
///
/// # 예제
/// 렌더러를 짓고 태양과 안개를 맞춘 뒤 모델 하나 그리기
/// ```rust,no_run
/// use vanilla::{Graphic, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3};
///
/// fn create_renderer(graphic: &Graphic) -> Result<SkinnedModelRenderer, String> {
/// 	let mut skinned_model_renderer = SkinnedModelRenderer::new(graphic.get_gl(), None, None)?;
/// 	let sun_direction = Vector3::create(0.5, 0.8, 0.35).normalize();
/// 	skinned_model_renderer.set_sun_direction(sun_direction.x, sun_direction.y, sun_direction.z);
/// 	skinned_model_renderer.set_fog_color(0.62, 0.72, 0.86);
/// 	skinned_model_renderer.set_fog_range(25.0, 80.0);
/// 	Ok(skinned_model_renderer)
/// }
///
/// fn draw_model(graphic: &mut Graphic, skinned_model_renderer: &SkinnedModelRenderer, skinned_model: &mut SkinnedModel) {
/// 	graphic.flush_batch();
/// 	let aspect_ratio = graphic.get_drawing_buffer_width() as f64 / graphic.get_drawing_buffer_height().max(1) as f64;
/// 	let camera_position = Vector3::create(0.0, 1.6, 4.0);
/// 	let mut view_projection_matrix = Matrix4::create_perspective(std::f64::consts::PI / 3.0, aspect_ratio, 0.1, 100.0);
/// 	view_projection_matrix.multiply(&Matrix4::create_look_at(camera_position, Vector3::create(0.0, 1.0, 0.0), Vector3::up()));
/// 	let model_matrix = Matrix4::create_identity();
/// 	let gl = graphic.get_gl();
/// 	unsafe {
/// 		gl.enable(glow::DEPTH_TEST);
/// 		gl.clear(glow::DEPTH_BUFFER_BIT);
/// 	}
/// 	skinned_model_renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
/// 	graphic.restore_render_state();
/// }
/// ```
/// <!-- image: model-viewer.webp -->
//==============================================================================
pub struct SkinnedModelRenderer {
	/// 그리는 셰이더. (원본 #shader, 대체 소스로 지었으면 None)
	shader: Option<Rc<Shader>>,
	shader_program: Rc<ShaderProgram>,
	depth_shader_program: ShaderProgram,
	wireframe_shader_program: ShaderProgram,
	/// 뼈 행렬 유니폼 블록의 버퍼. (JointBlock)
	joint_block_buffer: JointBlockBuffer,
	shadow_map_texture: Option<GlTexture>,
	/// set_shadow 로 받은 판. (판과 그때의 행렬, 없으면 None)
	received_shadow: Option<ReceivedShadowMap>,
	/// 캐릭터 칸까지 받을지.
	receives_character_shadow: bool,
	/// 재질의 스텐실과 깊이 상태 걸기.
	draw_render_state: DrawRenderState,
	/// 그림자 꿰뚫음을 거는지. (품질 항목 ShadowPenetration, 꺼지면 재질의 값을 무시한다)
	is_shadow_extinction_enabled: Cell<bool>,
	/// 그림자 꿰뚫음이 품질 항목 ShadowPenetration 을 따르는지. (set_shadow_extinction_enabled 를 부르면 끈다)
	is_shadow_extinction_quality_following: Cell<bool>,
	/// 본 패스 조각 소스가 갖춘 그림자 받기 글. (find_skinned_shadow_region, 게임이 바꾼 소스면 None)
	shadow_region: Option<SkinnedShadowRegion>,
	/// 그림자를 받지 않을 때 섀도우 유닛에 묶는 1x1 비교 깊이 텍스처.
	empty_shadow_texture: GlTexture,
	light_view_projection_elements: Option<[f32; 16]>,
	shadow_strength: f64,
	shadow_texel_size: f64,
	/// 장면 빛. (해의 방향은 빛이 나아가는 쪽, set_sun_direction 은 부호를 뒤집어 넣는다)
	light_environment: LightEnvironment,
	fog_color: [f64; 3],
	fog_range: [f64; 2],
	/// 렌더 원점. ([x, y, z] f64, set_render_origin, 카메라 상대가 아니면 [0, 0, 0])
	render_origin: [f64; 3],
	/// 렌더 원점을 뺀 값으로 그리는지.
	is_relative_pass: bool,
	/// 엔진 PBR 의 본 패스를 그대로 쓰는지. (그때만 표면의 칸을 전역 변수로 올린다, surfacefield.rs, 받은 소스는 그대로 둔다)
	is_surface_lifted: bool,
	/// 본 패스 프래그먼트 원본. (그림자 거르기 변형을 지을 때 앞에 정의를 넣는다)
	fragment_shader_source: String,
	/// 본 패스 버텍스 원본.
	vertex_shader_source: String,
	/// 그림자 거르기 변형 프로그램. (SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 정의, 처음 쓸 때 짓는다, 그리기가 &self 라 RefCell)
	filter_shader_program_list: RefCell<Vec<(u32, Rc<ShaderProgram>)>>,
	/// 미리 지을 재질 변형. (원본 readPrewarmMaterialVariantNames, 품은 렌더러가 재질마다 다른 셈을 넣을 때 정한다, 기본 0 하나)
	prewarm_material_variant_list: RefCell<Vec<u32>>,
	/// 본 패스 프래그먼트가 엔진 PBR 의 장면 빛 유니폼을 읽는지. (해의 색 sunRadiance 를 선언한 것, 정점 셰이더만 바꾼 렌더러와 SKINNED_FRAGMENTSHADER_SOURCE 를 넘긴 것도 읽는다)
	is_lit_light_read: bool,
	/// 본 패스 원본이 갖춘 변형 비트. (원본에 그 정의 이름이 있는 것)
	supported_variant_mask: u32,
	/// 환경광 블록과 반사 큐브맵의 묶음.
	environment_block_buffer: EnvironmentBlockBuffer,
	/// 점광을 고를 값. (점광이 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 보다 많은 장면에서만 쓴다)
	point_light_list: RefCell<PointLightList>,
	/// 점광을 고를 구. (렌더 원점을 뺀 자리, draw 안에서만)
	point_light_sphere: Cell<[f64; 4]>,
	/// 받을 라이트맵의 자리와 그 안의 자리. (None 이면 받지 않는다)
	lightmap_index: Option<usize>,
	lightmap_scale_offset: [f64; 4],
	/// 지금 그리기가 라이트맵을 받는지. (draw 안에서만)
	is_lightmap_drawn: Cell<bool>,
	/// 프로브를 고를 월드 자리. (없으면 뼈들을 두르는 구)
	probe_anchor: Option<[f64; 3]>,
	/// 지금 그리기가 비추는 반사 프로브. (draw 안에서만, None 이면 비추지 않는다)
	draw_probe_selection: RefCell<Option<ReflectionProbeSelection>>,
	/// 지금 그리기의 모델 경계 구. (draw 안에서만, 라이트 프로브를 받으면 Some)
	draw_light_probe_sphere: Cell<Option<[f64; 4]>>,
	/// 해 그림자 거르기. (ShadowFilter, 그리기 입구의 품질 따름이 &self 로 바꿔 Cell)
	shadow_filter: Cell<ShadowFilter>,
	/// 거르기가 품질 항목 ShadowFilter 를 따르는지. (set_shadow_filter 를 부르면 끈다)
	is_shadow_filter_quality_following: Cell<bool>,
	/// 해 그림자를 받는지. (품질 항목 ShadowEnabled, 꺼지면 set_shadow_map 으로 받은 그림자를 읽지 않는다)
	is_shadow_enabled: Cell<bool>,
	/// 해 그림자 받기가 품질 항목 ShadowEnabled 를 따르는지. (set_shadow_enabled 를 부르면 끈다)
	is_shadow_enabled_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	/// PCSS 빛 각반지름. (라디안, set_shadow_map_with_light_angular_radius)
	light_angular_radius: f64,
	/// PCSS 변형이 그림자 유닛을 날 깊이로 읽을 때 묶는 샘플러 객체. (처음 쓸 때 짓는다)
	shadow_depth_sampler: Cell<Option<glow::Sampler>>,
	/// 프로그램마다 읽는 꼭짓점 꼴. (SkinnedModel::read_vertex_layout, 표준 꼴이면 None, 처음 그릴 때 읽는다, 그리기가 &self 라 RefCell)
	vertex_layout_list: RefCell<Vec<(GlProgram, Option<Rc<SkinnedVertexLayout>>)>>,
	/// 공통 그리기 길. (원본 #commonRenderer, 셰이더를 주지 않고 지었을 때, 아니면 None, 그리기가 &self 라 RefCell)
	common_path: Option<RefCell<CommonPath>>,
	/// 참조 프로그램의 쓰임. (원본 #referenceUse)
	program_use: Rc<ProgramUse>,
}

//==============================================================================
/// 공통 그리기 길. (품은 툰 렌더러와 마지막으로 맞춘 장면 빛)
//==============================================================================
struct CommonPath {
	renderer: ToonRenderer,
	/// 마지막으로 맞춘 장면 빛의 번호와 바뀜 차례 번호, 그림자 판 번호, 환경 번호. (None 이면 다음에 맞춘다)
	light_key: Option<(u32, u64, u64, u64)>,
	/// 프로그램을 미리 지을 때의 재질. (원본 #prewarmMaterial, 어느 재질이든 같은 프로그램이다)
	prewarm_material: LegacyLitMaterial,
}

impl SkinnedModelRenderer {
	//==============================================================================
	/// 생성. (대체 프래그먼트 / 버텍스 셰이더 소스, None 이면 기본 PBR / 기본 스키닝)
	/// - 대체 버텍스 셰이더는 같은 출력 규약을 지켜야 한다. 어트리뷰트는 이름으로 찾아 붙인다: 엔진 표준 꼭짓점 꼴 ATTRIBUTE_LOCATIONS_3D 의
	///   vertexPosition 0, vertexNormal 1, vertexJoints 5(vec4), vertexWeights 6, vertexUv 12(xy UV, zw 2 번 UV)면 드로어블의 버텍스 어레이로 그대로 그리고,
	///   옛 꼴(vertexTextureCoordinate 2, vertexJoints 3 의 uvec4, vertexWeights 4)이나 다른 자리면 그 자리와 형식에 맞춘 버텍스 어레이를 따로 지어 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `fragment_shader_source`: 대체 프래그먼트 셰이더 소스. (GLSL ES 3.0, None 이면 기본 PBR)
	/// - `vertex_shader_source`: 대체 버텍스 셰이더 소스. (None 이면 기본 스키닝)
	///
	/// # 돌려줌
	/// 새 렌더러. (그림자 강도 0, 태양 방향 (0, 1, 0), 안개 색 (0.8, 0.85, 0.92), 안개 거리 55 ~ 250) 셰이더 컴파일이나 링크, 빈 그림자 텍스처 만들기에 실패하면 Err.
	///
	/// # 예제
	/// 기본 스키닝 버텍스 경로 위에 단색 셰이딩 끼우기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// const FLAT_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
	/// precision highp float;
	/// out vec4 outputColor;
	/// void main() {
	/// 	outputColor = vec4(1.0, 0.5, 0.2, 1.0);
	/// }";
	///
	/// fn create_flat_renderer(gl: &vanilla::GlContext) -> Result<SkinnedModelRenderer, String> {
	/// 	SkinnedModelRenderer::new(gl, Some(FLAT_FRAGMENTSHADER_SOURCE), None)
	/// }
	/// ```
	//==============================================================================
	pub fn new(gl: &GlContext, fragment_shader_source: Option<&str>, vertex_shader_source: Option<&str>) -> Result<SkinnedModelRenderer, String> {
		SkinnedModelRenderer::create(gl, fragment_shader_source, vertex_shader_source, None)
	}

	//==============================================================================
	/// 셰이더로 렌더러 짓기. (원본 constructor 의 넷째 인자 shader, 그 셰이더의 forward 와 shadow_caster 패스로 그린다, HumanSkinRenderer 는 "vanilla/skin")
	///
	/// # 인자
	/// - `gl`: 셰이더를 지을 GL 컨텍스트.
	/// - `shader`: 그릴 셰이더. (forward 와 shadow_caster 패스를 내고, 같은 어트리뷰트, 출력 규약을 지켜야 한다)
	///
	/// # 돌려줌
	/// 새 렌더러. 셰이더가 두 패스를 내지 않거나 컴파일에 실패하면 Err(오류 글).
	///
	/// # 예제
	/// 엔진 PBR 셰이더로 짓기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShaderLibrary, SkinnedModelRenderer};
	///
	/// fn create_renderer(gl: &GlContext) -> SkinnedModelRenderer {
	/// 	let renderer = SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").unwrap()).unwrap();
	/// 	assert_eq!(renderer.get_shader().map(|shader| shader.get_name()), Some("vanilla/lit"));
	/// 	renderer
	/// }
	/// ```
	//==============================================================================
	pub fn new_with_shader(gl: &GlContext, shader: Rc<Shader>) -> Result<SkinnedModelRenderer, String> {
		SkinnedModelRenderer::create(gl, None, None, Some(shader))
	}

	//==============================================================================
	/// 렌더러 짓기의 몸. (대체 소스가 셰이더의 소스보다 먼저다, 셰이더가 없고 대체 소스도 없으면 "vanilla/lit")
	//==============================================================================
	fn create(gl: &GlContext, fragment_shader_source: Option<&str>, vertex_shader_source: Option<&str>, shader: Option<Rc<Shader>>) -> Result<SkinnedModelRenderer, String> {
		let is_source_replaced = fragment_shader_source.is_some() || vertex_shader_source.is_some();
		let draw_shader = shader.clone().unwrap_or_else(read_lit_shader);
		let forward_sources = draw_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::Forward), ..ShaderProgramRequest::default() }).ok_or_else(|| format!("SkinnedModelRenderer: 셰이더 {} 는 forward 패스를 내지 않는다", draw_shader.get_name()))?;
		let shadow_caster_sources = draw_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..ShaderProgramRequest::default() }).ok_or_else(|| format!("SkinnedModelRenderer: 셰이더 {} 는 shadowCaster 패스를 내지 않는다", draw_shader.get_name()))?;
		let resolved_fragment_shader_source = fragment_shader_source.unwrap_or(&forward_sources.fragment_shader);
		let resolved_vertex_shader_source = vertex_shader_source.unwrap_or(&forward_sources.vertex_shader);
		let is_surface_lifted = fragment_shader_source.is_none() && Rc::ptr_eq(&draw_shader, &read_lit_shader());
		let fragment_shader_source = resolved_fragment_shader_source.trim().to_string();
		let vertex_shader_source = resolved_vertex_shader_source.trim().to_string();
		let environment_variant_mask = if is_skinned_environment_supported(&fragment_shader_source) { VARIANT_ENVIRONMENT_DIFFUSE | VARIANT_ENVIRONMENT_REFLECTION | VARIANT_LIGHT_PROBE | VARIANT_REFLECTION_PROBE | VARIANT_REFLECTION_PROBE_BLENDING | VARIANT_REFLECTION_PROBE_BOX_PROJECTION } else { 0 };
		let environment_variant_mask = environment_variant_mask | if is_skinned_lightmap_supported(&vertex_shader_source, &fragment_shader_source) { VARIANT_LIGHTMAP | VARIANT_LIGHTMAP_DIRECTION | VARIANT_LIGHTMAP_BICUBIC } else { 0 };
		let shadow_region = find_skinned_shadow_region(&fragment_shader_source);
		let environment_variant_mask = environment_variant_mask | if shadow_region.is_some() { VARIANT_SHADOW_EXTINCTION } else { 0 } | if shadow_region.is_some() && is_skinned_character_shadow_supported(&vertex_shader_source) { VARIANT_CHARACTER_SHADOW } else { 0 };
		let supported_variant_mask = environment_variant_mask | VARIANT_DEFINE_LIST.iter().filter(|(_, define_name)| fragment_shader_source.contains(define_name)).fold(0, |mask, (variant_bit, _)| mask | variant_bit);
		let is_lit_light_read = fragment_shader_source.contains(LIT_LIGHT_DECLARATION);
		let mut light_environment = LightEnvironment::new();
		light_environment.set_light([0.0, -1.0, 0.0], DEFAULT_SUN_COLOR, DEFAULT_SKY_COLOR, DEFAULT_GROUND_COLOR);
		let is_common = !is_source_replaced && shader.is_none();
		let program_use = Rc::new(ProgramUse::default());
		let shader_program = ShaderProgram::new(gl, &vertex_shader_source, &SkinnedModelRenderer::read_drawn_fragment_shader_source(is_surface_lifted, fragment_shader_source.clone()))?;
		let depth_shader_program = ShaderProgram::new(gl, &shadow_caster_sources.vertex_shader, &shadow_caster_sources.fragment_shader)?;
		let (shader_program, depth_shader_program) = if is_common { (shader_program.watch_use(program_use.clone()), depth_shader_program.watch_use(program_use.clone())) } else { (shader_program, depth_shader_program) };
		let common_path = if is_common {
			light_environment.set_fog(DEFAULT_FOG_COLOR, DEFAULT_FOG_RANGE[0], DEFAULT_FOG_RANGE[1]);
			let mut renderer = ToonRenderer::new_deferred(gl, ToonRendererOptions::default())?;
			renderer.set_owner_name("SkinnedModelRenderer");
			Some(RefCell::new(CommonPath { renderer, light_key: None, prewarm_material: LegacyLitMaterial::new_with_options(LegacyLitMaterial::read_default_options()) }))
		}
		else {
			None
		};
		let wireframe_shader_program = ShaderProgram::new(gl, SKINNED_WIREFRAME_VERTEXSHADER_SOURCE.trim(), SKINNED_WIREFRAME_FRAGMENTSHADER_SOURCE.trim())?;
		let joint_block_buffer = JointBlockBuffer::new(gl)?;
		let empty_shadow_texture = SkinnedModelRenderer::create_empty_shadow_texture(gl)?;
		let skinned_model_renderer = SkinnedModelRenderer {
			shader: if shader.is_some() || !is_source_replaced { Some(draw_shader) } else { None },
			shader_program: Rc::new(shader_program),
			depth_shader_program,
			wireframe_shader_program,
			joint_block_buffer,
			shadow_map_texture: None,
			received_shadow: None,
			receives_character_shadow: false,
			draw_render_state: DrawRenderState::new("SkinnedModelRenderer"),
			is_shadow_extinction_enabled: Cell::new(true),
			is_shadow_extinction_quality_following: Cell::new(true),
			shadow_region,
			empty_shadow_texture,
			light_view_projection_elements: None,
			shadow_strength: 0.0,
			shadow_texel_size: 1.0 / 2048.0,
			light_environment,
			fog_color: DEFAULT_FOG_COLOR,
			fog_range: DEFAULT_FOG_RANGE,
			render_origin: [0.0; 3],
			is_relative_pass: false,
			is_surface_lifted,
			fragment_shader_source,
			vertex_shader_source,
			filter_shader_program_list: RefCell::new(Vec::new()),
			prewarm_material_variant_list: RefCell::new(vec![0]),
			is_lit_light_read,
			supported_variant_mask,
			environment_block_buffer: EnvironmentBlockBuffer::default(),
			point_light_list: RefCell::new(PointLightList::default()),
			point_light_sphere: Cell::new([0.0; 4]),
			lightmap_index: None,
			lightmap_scale_offset: [1.0, 1.0, 0.0, 0.0],
			is_lightmap_drawn: Cell::new(false),
			probe_anchor: None,
			draw_probe_selection: RefCell::new(None),
			draw_light_probe_sphere: Cell::new(None),
			shadow_filter: Cell::new(ShadowFilter::Pcf3x3),
			is_shadow_filter_quality_following: Cell::new(true),
			is_shadow_enabled: Cell::new(true),
			is_shadow_enabled_quality_following: Cell::new(true),
			applied_quality_change_serial: Cell::new(None),
			light_angular_radius: DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS,
			shadow_depth_sampler: Cell::new(None),
			vertex_layout_list: RefCell::new(Vec::new()),
			common_path,
			program_use,
		};
		// 첫 그리기가 끊기지 않게 공통 길의 기본 몸과 그림자 깊이를 지어 둔다.
		if let Some(mut common_path) = skinned_model_renderer.borrow_common_path() {
			let CommonPath { renderer, prewarm_material, .. } = &mut *common_path;
			renderer.prepare_direct_body(Some(gl), prewarm_material, ShadowFilter::Pcf3x3, None);
			renderer.prepare_direct_depth(gl, prewarm_material);
		}
		Ok(skinned_model_renderer)
	}

	//==============================================================================
	/// 공통 길을 이 렌더러의 값과 맞춰 빌리기. (장면 빛, 받는 그림자와 세기, 품질)
	/// - 대체 소스나 셰이더를 준 렌더러면 None 이다. get_renderer_3d 로 빌려 간 동안(그리기 줄의 콜백 안 같은)도 None 이고, 그때의 그리기는 참조 프로그램으로 한다. (화면은 같다)
	//==============================================================================
	fn borrow_common_path(&self) -> Option<RefMut<'_, CommonPath>> {
		let mut common_path = self.common_path.as_ref()?.try_borrow_mut().ok()?;
		self.light_environment.follow_quality_settings();
		let light_environment = &self.light_environment;
		let light_key = Some((light_environment.get_id(), light_environment.get_version(), light_environment.get_shadow_version(), light_environment.get_environment_version()));
		if common_path.light_key != light_key {
			common_path.light_key = light_key;
			common_path.renderer.get_light_set_mut().get_light_environment_mut().copy_from(light_environment);
		}
		common_path.renderer.refresh_received_values();
		common_path.renderer.apply_shadow_strength(self.shadow_strength);
		common_path.renderer.write_texture_shadow_input(self.read_texture_shadow(), self.shadow_strength);
		Some(common_path)
	}

	//==============================================================================
	/// 깊이 텍스처와 행렬로 받은 해 그림자. (원본 readTextureShadow, set_shadow_map 으로 받은 것, 판으로 받았거나 받지 않으면 None)
	//==============================================================================
	fn read_texture_shadow(&self) -> Option<(GlTexture, [f32; 16], f64, f64)> {
		if !self.is_shadow_enabled.get() || self.received_shadow.is_some() {
			return None;
		}
		Some((self.shadow_map_texture?, self.light_view_projection_elements?, self.shadow_texel_size, self.light_angular_radius))
	}

	//==============================================================================
	/// 이 그리기를 참조 프로그램으로 할지. (원본 isReferenceDrawn, 게임이 참조 프로그램을 직접 쓴 렌더러의 꼴 없는 그리기, 모서리 어둠은 참조 프로그램이 모르는 것이라 공통 길로 그린다)
	//==============================================================================
	fn is_reference_drawn(&self, common_path: &CommonPath) -> bool {
		self.program_use.is_touched() && common_path.renderer.get_ambient_occlusion_texture().is_none()
	}

	//==============================================================================
	/// 공통 길의 드로어블 하나의 꼴. (부르는 쪽이 준 꼴 위에 옛 겉모습의 재질과 이 렌더러가 받는 것을 채운다)
	///
	/// # 인자
	/// - `skinned_model`: 그릴 모델.
	/// - `drawable_index`: 드로어블 번호.
	/// - `options`: 부르는 쪽이 준 모델 전체의 꼴.
	/// - `drawable_options_list`: 부르는 쪽이 준 드로어블마다의 꼴.
	/// - `is_render_queue_given`: 그리기 차례 값을 정한 재질이 있는지. (없으면 모델의 차례로 그린다)
	//==============================================================================
	fn read_drawable_options<'a>(&self, skinned_model: &'a SkinnedModel, drawable_index: usize, options: &ToonDrawOptions<'a>, drawable_options_list: &[DrawableOptions3D<'a>], is_render_queue_given: Option<bool>) -> Option<ToonDrawOptions<'a>> {
		let drawable = skinned_model.get_drawable_list().get(drawable_index)?;
		let mut draw_options = find_drawable_options(skinned_model, drawable_index, drawable_options_list).unwrap_or(*options);
		// 재질을 주지 않은 드로어블은 제 재질을 옛 겉모습으로 그린다. (LitMaterial 을 주면 새 겉모습이다)
		if draw_options.mesh_material.is_none() && draw_options.material.is_none() {
			draw_options.mesh_material = Some(LegacyLitView::from_material(&drawable.material));
		}
		// 뼈 행렬과 모프 가중치는 모델의 것이다.
		let mut draw_options = read_skinned_draw_options(skinned_model, drawable_index, &draw_options, &[])?;
		let material_base = drawable.material.get_material_base();
		if let Some(is_render_queue_given) = is_render_queue_given.filter(|_| draw_options.render_queue < 0) {
			draw_options.render_queue = if !is_render_queue_given { SKINNED_RENDER_QUEUE_OPAQUE } else if material_base.get_render_queue() >= 0 { material_base.get_render_queue() } else { read_default_render_queue(drawable) };
		}
		if !material_base.get_depth_write() {
			draw_options.depth_write = draw_options.depth_write.or(Some(false));
		}
		draw_options.receives_character_shadow |= self.receives_character_shadow;
		if draw_options.lightmap_index.is_none() {
			draw_options.lightmap_index = self.lightmap_index;
			draw_options.lightmap_scale_offset = self.lightmap_scale_offset;
		}
		Some(draw_options)
	}

	//==============================================================================
	/// 공통 길로 그리기. (원본 drawCommon, 부르는 쪽의 GL 상태 그대로, 깊이만이면 그림자 깊이)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 공통 길의 렌더러. (borrow_common_path 로 맞춘 것)
	/// - `skinned_model`: 그릴 모델.
	/// - `view_projection_elements`: 보기와 투영을 곱한 행렬. (그림자 깊이면 광원의 것)
	/// - `model_matrix_elements`: 모델 행렬.
	/// - `camera_position`: 카메라 월드 자리.
	/// - `world_offset`: 모델 행렬 앞에 거는 월드 옮김.
	/// - `options`: 부르는 쪽이 준 모델 전체의 꼴과 드로어블마다의 꼴. (꼴 없는 그리기면 None)
	/// - `is_depth_only`: 그림자 깊이만 그리는지.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_common(&self, gl: &GlContext, renderer: &mut ToonRenderer, skinned_model: &SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_position: [f64; 3], world_offset: Option<[f64; 3]>, options: Option<(&ToonDrawOptions, &[DrawableOptions3D])>, is_depth_only: bool) {
		let render_origin = self.render_origin;
		let drawable_list = skinned_model.get_drawable_list();
		let is_anchor_given = options.is_some_and(|(options, _)| options.probe_anchor.is_some());
		let direct_pass = DirectPass3D {
			camera_position: std::array::from_fn(|axis| camera_position[axis] - render_origin[axis]),
			render_origin: if self.is_relative_pass { Some(render_origin) } else { None },
			is_depth_only,
			// 오파시티 맵으로 버리는 재질의 그림자는 버리지 않고 드리운다. (부르는 쪽이 문턱을 주면 버린다)
			is_depth_solid: is_depth_only && options.is_none_or(|(options, _)| options.alpha_cutoff <= 0.0),
			is_plain: options.is_none(),
			probe_sphere: if is_depth_only || is_anchor_given { None } else { self.read_draw_probe_sphere(skinned_model, model_matrix_elements, world_offset) },
		};
		let is_stencil_saved = !is_depth_only && (options.is_some() || drawable_list.iter().any(|drawable| drawable.material.get_material_base().get_stencil_state().is_some()));
		let saved_stencil_state = if is_stencil_saved { Some(DrawRenderState::save_stencil(gl)) } else { None };
		let model_matrix = Matrix4 { elements: *model_matrix_elements };
		renderer.begin_direct_pass(gl, view_projection_elements, direct_pass);
		match options {
			None => {
				let plain_options = ToonDrawOptions { is_culled: false, world_offset, ..ToonDrawOptions::default() };
				for drawable_index in sort_drawable_list(drawable_list, &read_default_render_queue) {
					if let (Ok(mesh), Some(draw_options)) = (skinned_model.get_drawable_mesh(drawable_index), self.read_drawable_options(skinned_model, drawable_index, &plain_options, &[], None)) {
						renderer.draw_mesh(gl, mesh, &model_matrix, draw_options);
					}
				}
			}
			Some((options, drawable_options_list)) => {
				let is_render_queue_given = drawable_list.iter().any(|drawable| drawable.material.get_material_base().get_render_queue() >= 0);
				let entry_list: Vec<DrawableOptions3D> = (0..drawable_list.len()).filter_map(|drawable_index| {
					let draw_options = self.read_drawable_options(skinned_model, drawable_index, options, drawable_options_list, Some(is_render_queue_given))?;
					Some(DrawableOptions3D { drawable: DrawableKey3D::Index(drawable_index), options: ToonDrawOptions { is_culled: false, world_offset: draw_options.world_offset.or(world_offset), ..draw_options } })
				}).collect();
				renderer.draw_skinned_model(gl, skinned_model, &model_matrix, ToonDrawOptions::default(), &entry_list);
			}
		}
		renderer.end_direct_pass(gl);
		if let Some(saved_stencil_state) = saved_stencil_state {
			DrawRenderState::restore_stencil(gl, &saved_stencil_state);
		}
	}

	//==============================================================================
	/// 공통 길의 그리기가 프로브를 고를 구. (원본 readDrawProbeSphere, 장면 빛에 찍은 프로브가 없으면 None)
	//==============================================================================
	fn read_draw_probe_sphere(&self, skinned_model: &SkinnedModel, model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) -> Option<[f64; 4]> {
		let light_environment = &self.light_environment;
		let is_light_probe = light_environment.read_active_light_probes().is_some() && light_environment.read_lightmap(self.lightmap_index).is_none();
		if !is_light_probe && light_environment.read_active_reflection_probes().is_none() {
			return None;
		}
		Some(self.read_model_sphere(skinned_model, &self.read_shifted_model_elements(model_matrix_elements, world_offset)))
	}

	//==============================================================================
	/// 뼈 행렬 올리기. (JointBlock 유니폼 블록, 프로그램은 ShaderProgram 이 링크 뒤에 같은 바인딩 자리로 묶는다, 원본 uploadJointMatrices)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `joint_matrix_array`: 뼈 행렬의 수. (16 의 배수)
	//==============================================================================
	pub fn upload_joint_matrices(&self, gl: &GlContext, joint_matrix_array: &[f32]) {
		self.joint_block_buffer.upload(gl, joint_matrix_array);
	}

	//==============================================================================
	/// 빈 그림자 텍스처 짓기. (1x1 깊이 1, 비교 샘플링)
	/// - sampler2DShadow 유닛에 비교 모드가 없는 텍스처가 묶이면 WebGL 이 그리기를 거부하고, 깊이 텍스처가 없으면 맥 드라이버가 알린다.
	//==============================================================================
	fn create_empty_shadow_texture(gl: &GlContext) -> Result<GlTexture, String> {
		create_on_unit(gl, TEXTURE_UNIT_SHADOWMAP, || {
			// 웹의 glow 는 깊이 바이트를 u32 배열로 보므로 4 바이트 맞춘 u32 에서 바이트를 읽는다.
			let depth_values = [u32::MAX];
			let depth_bytes = unsafe { std::slice::from_raw_parts(depth_values.as_ptr() as *const u8, std::mem::size_of_val(&depth_values)) };
			gl.create_device_texture(&TextureDescriptor {
				initial_data: Some(TextureData { format: TextureFormat::Depth24, image_list: &[depth_bytes] }),
				..TextureDescriptor::new_plane("EmptyShadow", TextureFormat::Depth24, [1, 1], SamplerDescriptor { compare: Some(CompareFunction::LessEqual), ..SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge) })
			})
		})
	}

	//==============================================================================
	/// 출력. (모델 인스턴스의 드로어블 순회, 머티리얼 적용 + 조인트 행렬 업로드)
	/// - 깊이 테스트 / 컬링 / 블렌드 / 프레임버퍼는 호출자가 잡는다. (원본과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, matrix.get_elements())
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `camera_x`: 카메라 월드 X. (정반사와 안개 거리에 쓴다)
	/// - `camera_y`: 카메라 월드 Y.
	/// - `camera_z`: 카메라 월드 Z.
	//==============================================================================
	pub fn draw(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64) {
		self.draw_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 출력. (draw 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 draw 의 마지막 인자 worldOffset, 머리말의 카메라 상대 렌더링)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `camera_x`: 카메라 월드 X. (f64, 렌더 원점을 빼서 올린다)
	/// - `camera_y`: 카메라 월드 Y.
	/// - `camera_z`: 카메라 월드 Z.
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn draw_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, world_offset: Option<[f64; 3]>) {
		skinned_model.upload_pending_morph_targets(gl);
		self.follow_quality_settings();
		if let Some(mut common_path) = self.borrow_common_path() {
			if !self.is_reference_drawn(&common_path) {
				self.draw_common(gl, &mut common_path.renderer, skinned_model, view_projection_elements, model_matrix_elements, [camera_x, camera_y, camera_z], world_offset, None, false);
				return;
			}
		}
		let _own_use = self.program_use.begin_own_use();
		self.draw_with_program(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, world_offset);
	}

	//==============================================================================
	/// 꼴을 주어 출력. (원본 draw 의 인자 options 와 drawableOptionsList, draw_with_world_offset 과 같고 공통 기능을 켠다)
	/// - 꼴은 ToonRenderer::draw_mesh 의 꼴이다. (dissolve_mode 와 dissolve_amount, lod_fade, tint_color, emissive_color, uv_transform, mesh_material 같은 것) 화면 밖 거르기(is_culled)는 하지 않는다.
	///   alpha 와 틴트의 알파는 내보내는 알파에만 든다. 섞기는 부르는 쪽이 켠다. mesh_material 을 주면 드로어블의 재질 대신 그 재질의 셰이딩 모형으로 그린다. (LitMaterial 은 새 겉모습, LegacyLitMaterial 은 옛 겉모습)
	/// - 대체 소스나 셰이더를 준 렌더러는 꼴을 읽지 않고 draw_with_world_offset 처럼 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `camera_x`: 카메라 월드 X.
	/// - `camera_y`: 카메라 월드 Y.
	/// - `camera_z`: 카메라 월드 Z.
	/// - `options`: 모델 전체에 거는 꼴. (world_offset 이 월드 옮김이다)
	/// - `drawable_options_list`: 드로어블마다의 꼴. (ToonRenderer::draw_skinned_model 과 같다, 없으면 빈 목록)
	///
	/// # 예제
	/// 디졸브로 녹아 사라지는 모델
	/// ```rust,no_run
	/// use vanilla::{GlContext, Matrix4, SkinnedModel, SkinnedModelRenderer, ToonDissolveMode, ToonDrawOptions};
	///
	/// fn draw_dissolving(gl: &GlContext, renderer: &SkinnedModelRenderer, skinned_model: &mut SkinnedModel, view_projection_matrix: &Matrix4, amount: f64) {
	/// 	let options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: amount, dissolve_edge_width: 0.05, ..ToonDrawOptions::default() };
	/// 	renderer.draw_with_options(gl, skinned_model, view_projection_matrix.get_elements(), Matrix4::create_identity().get_elements(), 0.0, 1.6, 4.0, options, &[]);
	/// }
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn draw_with_options(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, options: ToonDrawOptions, drawable_options_list: &[DrawableOptions3D]) {
		skinned_model.upload_pending_morph_targets(gl);
		self.follow_quality_settings();
		if let Some(mut common_path) = self.borrow_common_path() {
			self.draw_common(gl, &mut common_path.renderer, skinned_model, view_projection_elements, model_matrix_elements, [camera_x, camera_y, camera_z], None, Some((&options, drawable_options_list)), false);
			return;
		}
		let _own_use = self.program_use.begin_own_use();
		self.draw_with_program(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, options.world_offset);
	}

	//==============================================================================
	/// 프로그램에 유니폼을 걸어 그리기. (원본 drawWithProgram, 받은 셰이더를 쥔 렌더러와 참조 프로그램으로 그리는 렌더러)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_with_program(&self, gl: &GlContext, skinned_model: &SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		let render_origin = self.render_origin;
		let (camera_x, camera_y, camera_z) = (camera_x - render_origin[0], camera_y - render_origin[1], camera_z - render_origin[2]);
		if self.supported_variant_mask & VARIANT_ENVIRONMENT_DIFFUSE != 0 {
			self.light_environment.prepare_environment(gl);
		}
		self.select_draw_probes(skinned_model, model_matrix_elements);
		if self.light_environment.is_point_light_listed() {
			self.point_light_sphere.set(SkinnedModelRenderer::read_joint_sphere(skinned_model, model_matrix_elements));
		}
		self.draw_drawables(gl, skinned_model, &|_drawable| true, &read_default_render_queue, &|shader_program: &ShaderProgram| {
			let view_projection_location = shader_program.get_uniform_location(gl, "viewProjectionMatrix");
			let model_matrix_location = shader_program.get_uniform_location(gl, "modelMatrix");
			let camera_position_location = shader_program.get_uniform_location(gl, "cameraPosition");
			let fog_color_location = shader_program.get_uniform_location(gl, "fogColor");
			let fog_range_location = shader_program.get_uniform_location(gl, "fogRange");
			unsafe {
				gl.uniform_matrix_4_f32_slice(view_projection_location.as_ref(), false, view_projection_elements);
				gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
				gl.uniform_3_f64(camera_position_location.as_ref(), camera_x, camera_y, camera_z);
				gl.uniform_3_f64(fog_color_location.as_ref(), self.fog_color[0], self.fog_color[1], self.fog_color[2]);
				gl.uniform_2_f64(fog_range_location.as_ref(), self.fog_range[0], self.fog_range[1]);
			}
			self.apply_light_environment_uniforms(gl, shader_program);
		}, None, &|_drawable| 0);
		*self.draw_probe_selection.borrow_mut() = None;
		self.draw_light_probe_sphere.set(None);
		self.is_lightmap_drawn.set(false);
	}

	//==============================================================================
	/// 드로어블 그리기. (원본 drawDrawables, 그리기 차례 값의 차례로, 해 그림자 받기, 재질의 유니폼과 렌더 상태, 사람 피부 렌더러의 패스도 같이 쓴다)
	/// - 그림자 꿰뚫음을 켠 재질과 재질 변형이 다른 재질은 그 자리에서 프로그램을 바꾼다. (바꿀 때마다 apply_frame_uniforms 를 다시 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델.
	/// - `is_drawn`: 이 패스에서 그릴 드로어블인지.
	/// - `read_default_render_queue`: 재질이 정하지 않았을 때의 그리기 차례 값.
	/// - `apply_frame_uniforms`: 드로어블과 상관없는 유니폼을 넣는다. (프로그램을 쓰게 한 뒤, 해 그림자는 이 함수 뒤에 넣는다)
	/// - `apply_drawable_uniforms`: 드로어블의 유니폼을 넣는다. (재질 앞, 없으면 None)
	/// - `read_material_variant`: 드로어블의 재질이 고르는 변형. (원본 readMaterialVariantName, read_skin_shading_mask 의 비트, 없으면 0)
	//==============================================================================
	#[allow(clippy::type_complexity)]
	pub(crate) fn draw_drawables(&self, gl: &GlContext, skinned_model: &SkinnedModel, is_drawn: &dyn Fn(&Drawable) -> bool, read_default_render_queue: &dyn Fn(&Drawable) -> i32, apply_frame_uniforms: &dyn Fn(&ShaderProgram), apply_drawable_uniforms: Option<&dyn Fn(&ShaderProgram, &Drawable)>, read_material_variant: &dyn Fn(&Drawable) -> u32) {
		let skin_list = skinned_model.get_skin_list();
		let drawable_list = skinned_model.get_drawable_list();
		let shadow_input = self.read_shadow_input();
		let mut current: Option<(Rc<ShaderProgram>, Option<Rc<SkinnedVertexLayout>>, bool, u32)> = None;
		let mut is_shadow_depth_read = false;
		let mut saved_stencil_state = None;
		for drawable_index in sort_drawable_list(drawable_list, read_default_render_queue) {
			let drawable = &drawable_list[drawable_index];
			let Some(skin) = skin_list.get(drawable.skin_index).filter(|_| is_drawn(drawable)) else {
				continue;
			};
			let material = &drawable.material;
			let shadow_extinction = if self.is_shadow_extinction_enabled.get() && self.shadow_region.is_some() && shadow_input.is_some() { material.get_shadow_extinction() } else { 0.0 };
			let is_shadow_extinction = shadow_extinction > 0.0;
			let material_variant = read_material_variant(drawable);
			if reachableprogram::is_recording() {
				self.note_reachable_variants(material.get_shadow_extinction() > 0.0, material_variant);
			}
			if !matches!(&current, Some((_, _, is_extinction_program, program_material_variant)) if *is_extinction_program == is_shadow_extinction && *program_material_variant == material_variant) {
				if is_shadow_depth_read {
					self.bind_shadow_depth_sampler(gl, false);
				}
				let shader_program = self.read_draw_shader_program(gl, is_shadow_extinction, material_variant);
				shader_program.use_program(gl);
				apply_frame_uniforms(&shader_program);
				self.apply_shadow_map_uniforms(gl, &shader_program, shadow_input.as_ref());
				is_shadow_depth_read = self.apply_shadow_filter_uniforms(gl, &shader_program, shadow_input.as_ref());
				let vertex_layout = self.read_vertex_layout(gl, &shader_program);
				current = Some((shader_program, vertex_layout, is_shadow_extinction, material_variant));
			}
			let Some((shader_program, vertex_layout, _, _)) = current.as_ref() else {
				continue;
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, shader_program, drawable);
			if let Some(apply_drawable_uniforms) = apply_drawable_uniforms {
				apply_drawable_uniforms(shader_program, drawable);
			}
			material.apply_with_program(gl, shader_program);
			if let Some(shadow_input) = shadow_input.as_ref().filter(|_| is_shadow_extinction) {
				let character_depth_range = shadow_input.character_input.as_ref().map_or(0.0, |character_input| character_input.depth_range);
				unsafe {
					gl.uniform_2_f64(shader_program.get_uniform_location(gl, "shadowExtinctionScale").as_ref(), shadow_extinction * shadow_input.depth_range, shadow_extinction * character_depth_range);
				}
			}
			// 재질의 스텐실, 깊이 비교, 깊이 쓰기. (깊이 쓰기는 재질이 끈 것만 건다, 처음 값 켬은 부르는 쪽이 정한 대로다, 블렌드 패스처럼 깊이 쓰기를 끄고 부르는 길이 있다)
			let material_base = material.get_material_base();
			let stencil_state = StencilState::read_active(material_base.get_stencil_state());
			if stencil_state.is_some() && saved_stencil_state.is_none() {
				saved_stencil_state = Some(DrawRenderState::save_stencil(gl));
			}
			let applied_render_state = self.draw_render_state.apply(gl, stencil_state, material_base.get_depth_compare(), if material_base.get_depth_write() { None } else { Some(false) }, false);
			draw_drawable_triangles(gl, drawable, skinned_model.read_drawable_vertex_array(gl, drawable, vertex_layout.as_deref()).unwrap_or(drawable.vertex_array));
			DrawRenderState::release(gl, applied_render_state);
		}
		gl.set_device_vertex_input(None);
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, false);
		}
		if let Some(saved_stencil_state) = saved_stencil_state {
			DrawRenderState::restore_stencil(gl, &saved_stencil_state);
		}
	}

	//==============================================================================
	/// 알린 스텐실 경고 수. (스텐실이 없는 판, 2D 스텐실 자르기 안, 공통 길이 알린 것까지, 시험이 본다)
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_stencil_warning_counts(&self) -> (usize, usize) {
		let (missing_count, clipped_count) = self.draw_render_state.get_stencil_warning_counts();
		let (common_missing_count, common_clipped_count) = self.borrow_common_path().map_or((0, 0), |common_path| common_path.renderer.get_stencil_warning_counts());
		(missing_count + common_missing_count, clipped_count + common_clipped_count)
	}

	//==============================================================================
	/// 이번 그리기가 받을 해 그림자. (원본 readShadowInput, set_shadow 나 set_shadow_map 으로 받은 것, 받지 않으면 None)
	/// - set_shadow 로 받은 판의 값(빛 행렬, 치우침, 해상도, 칸)은 판과 나눠 들어 지금 것을 읽는다. 행렬은 깊이를 마지막으로 그린 때의 것이다. 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 행렬로 짓는다.
	/// - 캐릭터 칸을 받을 수 없는 셰이더에는 장면 칸의 자리로 옮긴 행렬을 준다. (read_region_light_elements)
	//==============================================================================
	pub(crate) fn read_shadow_input(&self) -> Option<SkinnedShadowInput> {
		if !self.is_shadow_enabled.get() {
			return None;
		}
		let Some(received_shadow) = self.received_shadow.as_ref() else {
			let elements = self.light_view_projection_elements?;
			return self.shadow_map_texture.map(|depth_texture| SkinnedShadowInput {
				depth_texture,
				light_elements: elements,
				source_elements: elements,
				texel_size: self.shadow_texel_size,
				resolution: (1.0 / self.shadow_texel_size.max(1e-6)).round() as i32,
				light_angular_radius: self.light_angular_radius,
				depth_range: read_shadow_depth_range(&elements),
				regions: [[0.0, 0.0, 1.0, 1.0]; 2],
				character_input: None,
			});
		};
		let target = received_shadow.target.get();
		let received = received_shadow.received.borrow();
		let read_light_elements = |light: &ReceivedLight| {
			if self.is_relative_pass { create_relative_light_view_projection_matrix(&light.light_basis, self.render_origin).elements } else { light.light_view_projection_matrix.elements }
		};
		let source_elements = read_light_elements(&received.light);
		let regions = target.read_shadow_regions();
		let mut shadow_input = SkinnedShadowInput {
			depth_texture: target.depth_texture,
			light_elements: source_elements,
			source_elements,
			texel_size: 1.0 / target.resolution as f64,
			resolution: target.resolution,
			light_angular_radius: received.light_angular_radius,
			depth_range: read_shadow_depth_range(&source_elements),
			regions,
			character_input: None,
		};
		if target.character_resolution <= 0 {
			return Some(shadow_input);
		}
		if self.supported_variant_mask & VARIANT_CHARACTER_SHADOW == 0 {
			shadow_input.light_elements = read_region_light_elements(&source_elements, regions[0]);
			shadow_input.texel_size = regions[0][2] / target.resolution as f64;
			return Some(shadow_input);
		}
		let shadow_filter = self.shadow_filter.get();
		let character_elements = read_light_elements(&received.character_light);
		shadow_input.character_input = Some(SkinnedCharacterShadowInput {
			light_elements: character_elements,
			bias: read_shadow_bias(&received.character_light.light_view_projection_matrix, target.character_resolution, received.depth_bias, received.normal_bias, read_shadow_filter_radius(shadow_filter)),
			filter_settings: read_shadow_filter_settings(&Matrix4 { elements: character_elements }, target.character_resolution, shadow_filter, received.light_angular_radius),
			texel_size: 1.0 / target.character_resolution as f64,
			depth_range: read_shadow_depth_range(&character_elements),
		});
		Some(shadow_input)
	}

	//==============================================================================
	/// 해 그림자 받기의 유니폼 적용. (원본 applyShadowMapUniforms, 섀도우 샘플러 타입 불일치로 드로우가 무효화되지 않도록 강도와 무관하게 항상 바인드)
	//==============================================================================
	pub(crate) fn apply_shadow_map_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, shadow_input: Option<&SkinnedShadowInput>) {
		unsafe {
			if let Some(shadow_input) = shadow_input {
				gl.uniform_matrix_4_f32_slice(shader_program.get_uniform_location(gl, "lightViewProjectionMatrix").as_ref(), false, &shadow_input.light_elements);
				gl.uniform_1_f64(shader_program.get_uniform_location(gl, "shadowTexelSize").as_ref(), shadow_input.texel_size);
			}
			gl.uniform_1_i32(shader_program.get_uniform_location(gl, "shadowMapTexture").as_ref(), TEXTURE_UNIT_SHADOWMAP as i32);
			gl.uniform_1_f64(shader_program.get_uniform_location(gl, "shadowStrength").as_ref(), if shadow_input.is_some() { self.shadow_strength } else { 0.0 });
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UNIT_SHADOWMAP);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(shadow_input.map_or(self.empty_shadow_texture, |shadow_input| shadow_input.depth_texture)));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			if let Some((shadow_input, character_input)) = shadow_input.and_then(|shadow_input| shadow_input.character_input.as_ref().map(|character_input| (shadow_input, character_input))) {
				let write_values = |name: &str, values: [f64; 4]| {
					gl.uniform_4_f64(shader_program.get_uniform_location(gl, name).as_ref(), values[0], values[1], values[2], values[3]);
				};
				gl.uniform_matrix_4_f32_slice(shader_program.get_uniform_location(gl, "characterLightViewProjectionMatrix").as_ref(), false, &character_input.light_elements);
				write_values("characterShadowBias", character_input.bias);
				write_values("sceneShadowRegion", shadow_input.regions[0]);
				write_values("characterShadowRegion", shadow_input.regions[1]);
				gl.uniform_2_f64(shader_program.get_uniform_location(gl, "characterShadowSettings").as_ref(), if self.receives_character_shadow { 1.0 } else { 0.0 }, character_input.texel_size);
				write_values("characterShadowFilterSettings", character_input.filter_settings);
			}
		}
	}

	//==============================================================================
	/// 그림자 거르기 유니폼 적용. (날 깊이를 읽는 변형(PCSS, 그림자 꿰뚫음)이면 거르기 값을 넣고 그림자 유닛에 비교를 끈 샘플러 객체를 묶는다, 그린 뒤 bind_shadow_depth_sampler(false) 로 푼다, 원본 applyShadowFilterUniforms)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 지금 쓰는 본 패스 프로그램. (use 한 것)
	/// - `shadow_input`: 받는 해 그림자. (read_shadow_input)
	///
	/// # 돌려줌
	/// 샘플러 객체를 묶었으면 true.
	//==============================================================================
	pub(crate) fn apply_shadow_filter_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, shadow_input: Option<&SkinnedShadowInput>) -> bool {
		let is_shadow_depth_read = self.filter_shader_program_list.borrow().iter().any(|(variant_mask, program)| variant_mask & (VARIANT_SHADOW_FILTER_PCSS | VARIANT_SHADOW_EXTINCTION) != 0 && std::ptr::eq(&**program, shader_program));
		if !is_shadow_depth_read {
			return false;
		}
		if let Some(shadow_filter_settings_location) = shader_program.get_uniform_location(gl, "shadowFilterSettings") {
			let settings = shadow_input.map_or(DEFAULT_SHADOW_FILTER_SETTINGS, |shadow_input| read_shadow_filter_settings(&Matrix4 { elements: shadow_input.source_elements }, shadow_input.resolution, self.shadow_filter.get(), shadow_input.light_angular_radius));
			unsafe {
				gl.uniform_4_f64(Some(&shadow_filter_settings_location), settings[0], settings[1], settings[2], settings[3]);
			}
		}
		self.bind_shadow_depth_sampler(gl, true);
		true
	}

	//==============================================================================
	/// 그림자 유닛의 샘플러 객체 걸기. (PCSS 변형이면 비교를 끈 샘플러 객체, 아니면 풀어 텍스처의 비교 설정으로 읽게, 원본 bindShadowDepthSampler)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_shadow_depth_read`: 날 깊이로 읽을지.
	//==============================================================================
	pub(crate) fn bind_shadow_depth_sampler(&self, gl: &GlContext, is_shadow_depth_read: bool) {
		unsafe {
			if !is_shadow_depth_read {
				gl.bind_sampler(TEXTURE_UNIT_SHADOWMAP, None);
				return;
			}
			if self.shadow_depth_sampler.get().is_none() {
				match create_shadow_depth_sampler(gl) {
					Ok(sampler) => {
						self.shadow_depth_sampler.set(Some(sampler));
					}
					Err(error) => {
						eprintln!("[SkinnedModelRenderer] 날 깊이 샘플러 객체를 짓지 못했다: {}", error);
						return;
					}
				}
			}
			gl.bind_sampler(TEXTURE_UNIT_SHADOWMAP, self.shadow_depth_sampler.get());
		}
	}

	//==============================================================================
	/// 해 그림자 거르기 설정. (ShadowFilter, 처음 Pcf3x3, ToonRenderer::set_shadow_filter 와 같은 값, 원본 setShadowFilter)
	/// - Hard 는 비교 한 번, Pcf3x3 은 기본 거르기, Pcss16 과 Pcss32 는 PCSS 다. 치우침 반지름도 같이 따른다. (read_shadow_filter_radius)
	/// - 본 패스 원본에 SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 이름이 있으면 그 정의를 넣은 변형을 처음 쓸 때 짓는다. (기본 PBR, HumanSkinRenderer)
	///   이름이 없는 대체 원본은 어느 거르기든 그 원본 그대로 그린다. (원본이 거르기를 정한다)
	/// - 부르면 품질 항목 ShadowFilter 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `shadow_filter`: ShadowFilter.
	///
	/// # 예제
	/// 스키닝 모델의 해 그림자를 비교 한 번으로
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, SkinnedModelRenderer};
	///
	/// fn use_hard_shadows(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	println!("{:?}", renderer.get_shadow_filter());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		self.is_shadow_filter_quality_following.set(false);
		self.shadow_filter.set(shadow_filter);
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().renderer.set_shadow_filter(shadow_filter);
		}
	}

	//==============================================================================
	/// 해 그림자 거르기 반환. (원본 getShadowFilter)
	///
	/// # 돌려줌
	/// ShadowFilter.
	//==============================================================================
	pub fn get_shadow_filter(&self) -> ShadowFilter {
		self.shadow_filter.get()
	}

	//==============================================================================
	/// 해 그림자 받기 설정. (끄면 set_shadow_map 으로 받은 그림자를 그대로 두고 읽지 않는다, ToonRenderer::set_shadow_enabled 와 같은 값, 원본 setShadowEnabled)
	/// - 드리우개 패스(draw_depth)는 게임이 돌리니, 끈 동안 건너뛰려면 게임이 is_shadow_enabled 를 보고 건너뛴다.
	/// - 부르면 품질 항목 ShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 받기가 꺼졌으면 드리우개 패스 건너뛰기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// fn is_depth_pass_needed(renderer: &SkinnedModelRenderer) -> bool {
	/// 	renderer.is_shadow_enabled()
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_enabled_quality_following.set(false);
		self.is_shadow_enabled.set(is_enabled);
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().renderer.set_shadow_enabled(is_enabled);
		}
	}

	//==============================================================================
	/// 해 그림자를 받는지 반환. (품질 따름은 그리기 입구에서 걸린다, 드리우개 패스 앞에서 부르면 그 자리에서 따른다, 원본 isShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_shadow_enabled(&self) -> bool {
		self.follow_quality_settings();
		self.is_shadow_enabled.get()
	}

	//==============================================================================
	/// 이번 그리기에 쓸 본 패스 프로그램 반환. (해 그림자 거르기의 변형, 원본에 변형 이름이 없거나 Pcf3x3 이면 get_shader_program 과 같다, 원본 getActiveShaderProgram)
	/// - 같은 원본에 정의만 넣은 프로그램이라 유니폼 이름이 같다. 머티리얼은 LitMaterial::apply_with_program(이 프로그램) 으로 넣는다.
	/// - 변형을 짓지 못하면 한 번 알리고 기본 프로그램으로 그린다. (다시 짓지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 본 패스 프로그램.
	//==============================================================================
	pub fn get_active_shader_program(&self, gl: &GlContext) -> Rc<ShaderProgram> {
		self.read_draw_shader_program(gl, false, 0)
	}

	//==============================================================================
	/// 그리기에 쓸 본 패스 프로그램. (원본 readDrawShaderProgram, get_active_shader_program 과 같고, 그림자 꿰뚫음을 켠 재질이면 그 갈래를, 재질 변형이 있으면 그 정의를 넣은 변형)
	//==============================================================================
	pub(crate) fn read_draw_shader_program(&self, gl: &GlContext, is_shadow_extinction: bool, material_variant: u32) -> Rc<ShaderProgram> {
		self.note_reachable_variants(is_shadow_extinction, material_variant);
		let variant_mask = self.read_variant_mask(self.shadow_filter.get()) | if is_shadow_extinction { VARIANT_SHADOW_EXTINCTION & self.supported_variant_mask } else { 0 } | self.read_material_variant_mask(material_variant);
		if variant_mask == 0 {
			return self.shader_program.clone();
		}
		self.read_filter_shader_program(gl, variant_mask)
	}

	//==============================================================================
	/// 품질이 바뀌면 지을 본 패스 변형을 셰이더 적기에 알리기. (적기를 켰을 때만, 그리기마다 품질 값 한 벌씩을 걸어 보며 read_variant_mask 로 고른다)
	/// - 셰이더를 주지 않은 렌더러의 보통 그리기는 품은 툰 렌더러가 적는다. (공통 길)
	///
	/// # 인자
	/// - `is_shadow_extinction_given`: 재질이 그림자 꿰뚫음을 주었는지. (품질이 껐어도)
	/// - `material_variant`: 재질이 고르는 변형. (read_skin_shading_mask 의 비트)
	//==============================================================================
	fn note_reachable_variants(&self, is_shadow_extinction_given: bool, material_variant: u32) {
		if !reachableprogram::is_recording() {
			return;
		}
		let light_environment = &self.light_environment;
		light_environment.follow_quality_settings();
		let lightmap = light_environment.read_lightmap(self.lightmap_index);
		let has_character_shadow = self.received_shadow.as_ref().map(|received_shadow| received_shadow.target.get().character_resolution > 0);
		let is_character_reachable = has_character_shadow == Some(true) || (has_character_shadow.is_some() && reachableprogram::is_feature_reachable(ReachableFeature::CharacterShadow));
		let owner_key = (light_environment.get_id(), self.supported_variant_mask);
		let state_shape = (self.shadow_filter.get(), self.is_shadow_filter_quality_following.get(), is_shadow_extinction_given, material_variant, has_character_shadow, is_character_reachable);
		let light_shape = (light_environment.read_variant_shape(), lightmap.map(|lightmap| lightmap.get_direction_texture().is_some()), self.is_lightmap_drawn.get(), self.draw_light_probe_sphere.get().is_some());
		if !reachableprogram::is_first_note(&("SkinnedModelRenderer", owner_key, state_shape, light_shape)) {
			return;
		}
		let shadow_filter_list: &[ShadowFilter] = if self.is_shadow_filter_quality_following.get() { &[ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16] } else { &[self.shadow_filter.get()] };
		let material_mask = self.read_material_variant_mask(material_variant);
		let current_state = light_environment.read_quality_state();
		let current_selection = self.draw_probe_selection.take();
		for light_state in light_environment.list_quality_states(true, lightmap.is_some()) {
			light_environment.apply_quality_state(&light_state);
			// 프로브와 반사 큐브는 반사를 켠 품질에서만 지어진다. 다 지어진 뒤의 것도 본다.
			let is_reflection_enabled = light_environment.is_reflection_enabled();
			let is_probe_reachable = is_reflection_enabled && light_environment.get_reflection_probes().is_some();
			for is_probe_lit in if is_probe_reachable { [false, true].as_slice() } else { &[false] } {
				*self.draw_probe_selection.borrow_mut() = is_probe_lit.then(ReflectionProbeSelection::default);
				let is_cube_read = is_reflection_enabled && light_environment.get_environment_map().is_some() && (!is_probe_lit || light_environment.is_reflection_probe_blending());
				for shadow_filter in shadow_filter_list {
					let variant_mask = self.read_variant_mask(*shadow_filter) & !VARIANT_CHARACTER_SHADOW | material_mask;
					for (is_added, added_bit) in [(true, 0), (is_character_reachable, VARIANT_CHARACTER_SHADOW), (is_shadow_extinction_given, VARIANT_SHADOW_EXTINCTION), (is_character_reachable && is_shadow_extinction_given, VARIANT_CHARACTER_SHADOW | VARIANT_SHADOW_EXTINCTION)] {
						if !is_added {
							continue;
						}
						for cube_bit in [0, if is_cube_read { VARIANT_ENVIRONMENT_REFLECTION } else { 0 }] {
							self.note_reachable_variant(owner_key, (variant_mask | added_bit | cube_bit) & self.supported_variant_mask);
						}
					}
				}
			}
		}
		*self.draw_probe_selection.borrow_mut() = current_selection;
		light_environment.apply_quality_state(&current_state);
	}

	//==============================================================================
	/// 본 패스 변형 하나 적기. (변형이 없는 것은 지을 때 적힌다)
	//==============================================================================
	fn note_reachable_variant(&self, owner_key: (u32, u32), variant_mask: u32) {
		if variant_mask == 0 {
			return;
		}
		reachableprogram::note_once(("SkinnedModelRenderer/variant", owner_key, variant_mask), |programs| {
			let (vertex_shader_source, fragment_shader_source) = self.read_variant_sources(variant_mask);
			programs.add(&format!("SkinnedModelRenderer {}", SkinnedModelRenderer::list_variant_defines(variant_mask).join(" ")), &vertex_shader_source, &fragment_shader_source);
		});
	}

	//==============================================================================
	/// 재질 변형의 비트. (원본 readMaterialVariantName, 조각 원본이 갖춘 것만)
	//==============================================================================
	fn read_material_variant_mask(&self, material_variant: u32) -> u32 {
		(material_variant << VARIANT_MATERIAL_SHIFT) & self.supported_variant_mask
	}

	//==============================================================================
	/// 미리 지을 재질 변형 정하기. (prewarm 이 그림자 거르기마다 이 변형을 곱해 짓는다, 품은 렌더러가 부른다)
	//==============================================================================
	pub(crate) fn set_prewarm_material_variants(&self, material_variant_list: Vec<u32>) {
		self.prewarm_material_variant_list.replace(material_variant_list);
	}

	//==============================================================================
	/// 이번 그리기의 본 패스 변형. (원본 readVariantName, 그림자 거르기와 추가 빛의 비트 합, 없으면 0)
	/// - 추가 빛은 장면 빛에 채움 빛의 색이나 점광이 있을 때 넣는다. 점광 그림자는 장면 빛이 아틀라스를 받을 때(LightEnvironment::set_shadow_atlas) 넣는다.
	//==============================================================================
	fn read_variant_mask(&self, shadow_filter: ShadowFilter) -> u32 {
		self.light_environment.follow_quality_settings();
		let mut variant_mask = match shadow_filter {
			ShadowFilter::Hard => {
				VARIANT_SHADOW_FILTER_HARD
			}
			ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => {
				VARIANT_SHADOW_FILTER_PCSS
			}
			ShadowFilter::Pcf3x3 => {
				0
			}
		};
		let baked_light_mask = self.read_received_baked_light_mask();
		if baked_light_mask & BAKED_FILL_BIT == 0 && self.light_environment.get_fill_light().1 != [0.0; 3] {
			variant_mask |= VARIANT_FILL_LIGHT;
		}
		let point_light_bits = (1u32 << self.light_environment.get_point_light_count()) - 1;
		if baked_light_mask & point_light_bits != point_light_bits {
			variant_mask |= VARIANT_POINT_LIGHTS;
			if self.light_environment.has_shadow_atlas() {
				variant_mask |= VARIANT_LOCAL_SHADOW;
			}
		}
		if let Some(lightmap) = self.read_draw_lightmap() {
			variant_mask |= VARIANT_LIGHTMAP;
			variant_mask |= if self.light_environment.is_lightmap_directional() && lightmap.get_direction_texture().is_some() { VARIANT_LIGHTMAP_DIRECTION } else { 0 };
			variant_mask |= if self.light_environment.is_lightmap_bicubic() { VARIANT_LIGHTMAP_BICUBIC } else { 0 };
		}
		else if self.draw_light_probe_sphere.get().is_some() {
			variant_mask |= VARIANT_LIGHT_PROBE;
		}
		else if self.light_environment.read_active_indirect_mode() == IndirectMode::SphericalHarmonics {
			variant_mask |= VARIANT_ENVIRONMENT_DIFFUSE;
		}
		let is_reflection_probe = self.draw_probe_selection.borrow().is_some();
		if self.light_environment.is_reflection_active() && (!is_reflection_probe || self.light_environment.is_reflection_probe_blending()) {
			variant_mask |= VARIANT_ENVIRONMENT_REFLECTION;
		}
		if is_reflection_probe {
			variant_mask |= VARIANT_REFLECTION_PROBE;
			if self.light_environment.is_reflection_probe_blending() {
				variant_mask |= VARIANT_REFLECTION_PROBE_BLENDING;
			}
			if self.light_environment.is_reflection_probe_box_projection() {
				variant_mask |= VARIANT_REFLECTION_PROBE_BOX_PROJECTION;
			}
		}
		// 캐릭터 칸이 있는 판은 받지 않는 그리기도 칸 자리로 읽는다. (툰과 같다)
		if self.is_shadow_enabled.get() && self.received_shadow.as_ref().is_some_and(|received_shadow| received_shadow.target.get().character_resolution > 0) {
			variant_mask |= VARIANT_CHARACTER_SHADOW;
		}
		variant_mask & self.supported_variant_mask
	}

	//==============================================================================
	/// 장면 빛의 유니폼 적용. (원본 applyLightEnvironmentUniforms, 해의 방향은 면에서 해 쪽으로 모든 셰이더에, 색과 바탕빛과 추가 빛은 엔진 PBR 의 빛 유니폼을 선언한 프래그먼트에만)
	/// - 그 밖의 대체 소스와 셰이더에는 해의 방향만 넣는다. (게임이 같은 이름의 유니폼을 스스로 채울 수 있어 건드리지 않는다)
	//==============================================================================
	fn apply_light_environment_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		let light_environment = &self.light_environment;
		if self.is_lit_light_read {
			upload_light_environment(gl, shader_program, light_environment, self.render_origin, 0);
			// 해의 색은 π 를 곱해 넘긴다. (확산이 바탕색 x 해 색 x N.L 이 되는 꼴, f32 로 먼저 곱해 셰이더 상수로 접히던 값과 같다)
			let baked_light_mask = self.read_received_baked_light_mask();
			clear_baked_light_uniforms(gl, shader_program, baked_light_mask);
			let placed_indices = if light_environment.is_point_light_listed() { Some(self.apply_placed_point_lights(gl, shader_program, light_environment, baked_light_mask != 0)) } else { None };
			let point_light_culled_mask = placed_indices.as_ref().map_or(baked_light_mask & BAKED_POINT_LIGHT_MASK, read_empty_place_mask);
			unsafe {
				gl.uniform_1_i32(shader_program.get_uniform_location(gl, "pointLightCulledMask").as_ref(), point_light_culled_mask as i32);
			}
			let sun_color = if baked_light_mask & BAKED_SUN_BIT != 0 { [0.0; 3] } else { light_environment.get_sun_color() };
			let sun_radiance = sun_color.map(|value| value as f32 * LIGHT_COLOR_SCALE);
			let sun_radiance_location = shader_program.get_uniform_location(gl, "sunRadiance");
			unsafe {
				gl.uniform_3_f32(sun_radiance_location.as_ref(), sun_radiance[0], sun_radiance[1], sun_radiance[2]);
			}
			if shader_program.get_uniform_location(gl, "localShadowTexture").is_some() {
				self.apply_local_shadow_uniforms(gl, shader_program, light_environment, placed_indices.as_ref());
			}
			let draw_probe_selection = self.draw_probe_selection.borrow();
			let probe_features = ProbeFeatures { is_light_probe: self.draw_light_probe_sphere.get().is_some(), is_reflection_probe: draw_probe_selection.is_some(), is_blending: draw_probe_selection.is_some() && light_environment.is_reflection_probe_blending(), is_lightmap: self.is_lightmap_drawn.get(), ..ProbeFeatures::default() };
			let is_reflection = light_environment.is_reflection_active() && (!probe_features.is_reflection_probe || probe_features.is_blending);
			if let Some(lightmap) = self.read_draw_lightmap() {
				self.apply_lightmap_uniforms(gl, shader_program, lightmap, light_environment.get_reflection_intensity());
			}
			let is_harmonics = !probe_features.is_light_probe && !probe_features.is_lightmap && light_environment.read_active_indirect_mode() == IndirectMode::SphericalHarmonics;
			if let (Some(sphere), Some(light_probes)) = (self.draw_light_probe_sphere.get(), light_environment.get_light_probes()) {
				let mut values = light_probes.read_irradiance_vectors([sphere[0], sphere[1], sphere[2]], &light_environment.read_base_irradiance_vectors(1.0));
				values[3] = light_environment.get_reflection_intensity() as f32;
				unsafe {
					gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, LIGHT_PROBE_VALUES_NAME).as_ref(), &values);
				}
			}
			if let (Some(selection), Some(reflection_probes)) = (draw_probe_selection.as_ref(), light_environment.get_reflection_probes()) {
				unsafe {
					gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, REFLECTION_PROBE_VALUES_NAME).as_ref(), &reflection_probes.read_selection_values(selection, self.render_origin, light_environment.get_reflection_intensity()));
					gl.uniform_1_i32(shader_program.get_uniform_location(gl, REFLECTION_PROBE_SAMPLER_NAME).as_ref(), REFLECTION_PROBE_TEXTURE_UNIT as i32);
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + REFLECTION_PROBE_TEXTURE_UNIT);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D_ARRAY, reflection_probes.get_texture());
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				}
			}
			let is_environment_block_used = if probe_features.is_reflection_probe || probe_features.is_light_probe || probe_features.is_lightmap { probe_features.is_environment_block_used(is_harmonics, is_reflection) } else { is_reflection || is_harmonics };
			if self.supported_variant_mask & VARIANT_ENVIRONMENT_DIFFUSE != 0 && is_environment_block_used {
				self.environment_block_buffer.forget_binding();
				self.environment_block_buffer.bind(gl, light_environment, is_reflection, 1.0);
				unsafe {
					gl.uniform_1_i32(shader_program.get_uniform_location(gl, ENVIRONMENT_REFLECTION_SAMPLER_NAME).as_ref(), ENVIRONMENT_REFLECTION_TEXTURE_UNIT as i32);
				}
			}
		}
		let sun_direction = light_environment.get_sun_direction();
		let sun_direction_location = shader_program.get_uniform_location(gl, "sunDirection");
		unsafe {
			gl.uniform_3_f64(sun_direction_location.as_ref(), -sun_direction[0], -sun_direction[1], -sun_direction[2]);
		}
	}

	//==============================================================================
	/// 점광이 여덟보다 많은 장면에서 이 모델에 걸 점광을 골라 여덟 칸 유니폼에 올리기. (원본 applyPlacedPointLights, 지금 자세의 뼈 자리들을 두르는 구에 센 것부터 한도까지)
	///
	/// # 인자
	/// - `shader_program`: 지금 쓰는 본 패스 프로그램.
	/// - `light_environment`: 장면 빛.
	/// - `is_baked_skipped`: 직접까지 구운 점광을 뺄지.
	///
	/// # 돌려줌
	/// 칸마다 놓은 빛 번호. (빈 칸은 -1)
	//==============================================================================
	fn apply_placed_point_lights(&self, gl: &GlContext, shader_program: &ShaderProgram, light_environment: &LightEnvironment, is_baked_skipped: bool) -> [i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS] {
		let mut point_light_list = self.point_light_list.borrow_mut();
		let record_index = point_light_list.read_record(gl, light_environment, self.render_origin, std::iter::empty());
		let record = point_light_list.get_record(record_index);
		let placed_indices = record.read_placed_indices(&record.select_point_lights(&self.point_light_sphere.get(), light_environment.get_point_light_count(), false, is_baked_skipped));
		upload_point_lights(gl, shader_program, light_environment.get_point_lights(), Some(&placed_indices), placed_indices.len(), self.render_origin, 0);
		placed_indices
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자의 유니폼 적용. (원본 applyLocalShadowUniforms, 장면 빛이 받는 아틀라스의 칸 자리와 깊이 텍스처)
	/// - 칸 자리의 뜻은 툰 렌더러의 프레임 블록과 같다. (localShadowAtlas 는 격자 수, 칸 크기, 텍셀 크기, 세기, 점광마다 pointLightShadowSlots 는 칸 번호 + 1)
	/// - 빛의 자리와 칸 나눔은 깊이를 마지막으로 그린 때의 것이다. (ReceivedAtlasValues)
	/// - `placed_indices` 는 점광 칸마다 놓은 빛 번호다. (apply_placed_point_lights, None 이면 칸 번호와 같은 빛)
	//==============================================================================
	fn apply_local_shadow_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, light_environment: &LightEnvironment, placed_indices: Option<&[i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS]>) {
		let Some(shadow_atlas) = light_environment.get_received_shadow_atlas() else {
			return;
		};
		let target = shadow_atlas.target.get();
		let received = shadow_atlas.received.borrow();
		let resolution = target.resolution.max(1) as f64;
		let render_origin = self.render_origin;
		let mut position_values = [0.0f32; SHADOW_ATLAS_MAXIMUM_LIGHTS * 4];
		let mut forward_values = [0.0f32; SHADOW_ATLAS_MAXIMUM_LIGHTS * 4];
		let mut up_values = [0.0f32; SHADOW_ATLAS_MAXIMUM_LIGHTS * 4];
		let mut tile_values = [0.0f32; SHADOW_ATLAS_MAXIMUM_LIGHTS];
		let mut slot_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS];
		for (slot, light) in received.light_list.iter().take(SHADOW_ATLAS_MAXIMUM_LIGHTS).enumerate() {
			let place = placed_indices.map_or(Some(light.light_index), |placed_indices| placed_indices.iter().position(|light_index| *light_index == light.light_index as i32));
			if let Some(place) = place.filter(|place| *place < LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS) {
				slot_values[place] = (slot + 1) as f32;
			}
			let offset = slot * 4;
			for axis in 0..3 {
				position_values[offset + axis] = (light.position[axis] - render_origin[axis]) as f32;
				forward_values[offset + axis] = light.forward[axis] as f32;
				up_values[offset + axis] = light.up[axis] as f32;
			}
			position_values[offset + 3] = light.near as f32;
			forward_values[offset + 3] = light.far as f32;
			up_values[offset + 3] = light.tangent as f32;
			tile_values[slot] = light.first_tile as f32;
		}
		unsafe {
			gl.uniform_4_f64(shader_program.get_uniform_location(gl, "localShadowAtlas").as_ref(), received.grid_size as f64, received.tile_size as f64 / resolution, 1.0 / resolution, light_environment.get_shadow_atlas_strength().clamp(0.0, 1.0));
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "localShadowPositions[0]").as_ref(), &position_values);
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "localShadowForwards[0]").as_ref(), &forward_values);
			gl.uniform_4_f32_slice(shader_program.get_uniform_location(gl, "localShadowUps[0]").as_ref(), &up_values);
			gl.uniform_1_f32_slice(shader_program.get_uniform_location(gl, "localShadowTiles[0]").as_ref(), &tile_values);
			gl.uniform_1_f32_slice(shader_program.get_uniform_location(gl, "pointLightShadowSlots[0]").as_ref(), &slot_values);
			gl.uniform_1_i32(shader_program.get_uniform_location(gl, "localShadowTexture").as_ref(), LOCAL_SHADOW_TEXTURE_UNIT as i32);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LOCAL_SHADOW_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(target.depth_texture));
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 짓는 본 패스 프래그먼트 읽기. (엔진 PBR 이면 표면의 자리와 UV 와 노멀을 전역 변수로 올린 글, 변형까지 넣은 프래그먼트를 받는다)
	//==============================================================================
	fn read_drawn_fragment_shader_source(is_surface_lifted: bool, fragment_shader_source: String) -> String {
		if is_surface_lifted { lift_surface_fields(&fragment_shader_source, "Surface") } else { fragment_shader_source }
	}

	//==============================================================================
	/// 거르기 변형 프로그램 꺼내기. (원본 readFilterShaderProgram, 처음 부를 때 짓는다, 짓지 못하면 한 번 알리고 기본 프로그램)
	//==============================================================================
	fn read_filter_shader_program(&self, gl: &GlContext, variant_mask: u32) -> Rc<ShaderProgram> {
		if let Some((_, program)) = self.filter_shader_program_list.borrow().iter().find(|(listed_mask, _)| *listed_mask == variant_mask) {
			return program.clone();
		}
		let (vertex_shader_source, fragment_shader_source) = self.read_variant_sources(variant_mask);
		let define_name_list = SkinnedModelRenderer::list_variant_defines(variant_mask);
		let program = match ShaderProgram::create_named(gl, &format!("SkinnedModelRenderer {}", define_name_list.join(" ")), &vertex_shader_source, &fragment_shader_source, &[], false) {
			Ok(program) => {
				Rc::new(if self.common_path.is_some() { program.watch_use(self.program_use.clone()) } else { program })
			}
			Err(error) => {
				eprintln!("[SkinnedModelRenderer] 본 패스 변형 {} 을 짓지 못해 기본 프로그램으로 그린다: {}", define_name_list.join(", "), error);
				self.shader_program.clone()
			}
		};
		self.filter_shader_program_list.borrow_mut().push((variant_mask, program.clone()));
		program
	}

	//==============================================================================
	/// 변형이 켠 정의의 이름. (VARIANT_DEFINE_LIST 의 차례)
	//==============================================================================
	fn list_variant_defines(variant_mask: u32) -> Vec<&'static str> {
		VARIANT_DEFINE_LIST.iter().filter(|(variant_bit, _)| variant_mask & variant_bit != 0).map(|(_, define_name)| *define_name).collect()
	}

	//==============================================================================
	/// 본 패스 변형의 두 글. (정점, 조각, 지을 때와 셰이더 적기가 같이 쓴다)
	//==============================================================================
	fn read_variant_sources(&self, variant_mask: u32) -> (String, String) {
		let define_name_list = SkinnedModelRenderer::list_variant_defines(variant_mask);
		let define_text: String = define_name_list.iter().map(|define_name| format!("#define {}\n", define_name)).collect();
		let is_harmonics = variant_mask & VARIANT_ENVIRONMENT_DIFFUSE != 0;
		let is_reflection = variant_mask & VARIANT_ENVIRONMENT_REFLECTION != 0;
		let probe_features = if variant_mask & (VARIANT_REFLECTION_PROBE | VARIANT_LIGHT_PROBE | VARIANT_LIGHTMAP) != 0 { Some(ProbeFeatures { is_light_probe: variant_mask & VARIANT_LIGHT_PROBE != 0, is_reflection_probe: variant_mask & VARIANT_REFLECTION_PROBE != 0, is_blending: variant_mask & VARIANT_REFLECTION_PROBE_BLENDING != 0, is_lightmap: variant_mask & VARIANT_LIGHTMAP != 0, is_lightmap_directional: variant_mask & VARIANT_LIGHTMAP_DIRECTION != 0, is_lightmap_bicubic: variant_mask & VARIANT_LIGHTMAP_BICUBIC != 0 }) } else { None };
		let base_source = if is_harmonics || is_reflection || probe_features.is_some() { insert_skinned_environment(&self.fragment_shader_source, is_harmonics, is_reflection, probe_features) } else { self.fragment_shader_source.clone() };
		let base_source = match self.shadow_region.as_ref().filter(|_| variant_mask & (VARIANT_CHARACTER_SHADOW | VARIANT_SHADOW_EXTINCTION) != 0) {
			Some(shadow_region) => {
				insert_skinned_shadow_region(&base_source, shadow_region, variant_mask & VARIANT_SHADOW_EXTINCTION != 0)
			}
			None => {
				base_source
			}
		};
		let base_source = SkinnedModelRenderer::read_drawn_fragment_shader_source(self.is_surface_lifted, base_source);
		let fragment_shader_source = match base_source.find('\n') {
			Some(line_end) if base_source.starts_with("#version") => {
				format!("{}{}{}", &base_source[..=line_end], define_text, &base_source[line_end + 1..])
			}
			_ => {
				format!("{}{}", define_text, base_source)
			}
		};
		let vertex_shader_source = if variant_mask & VARIANT_LIGHTMAP != 0 { insert_skinned_lightmap_uv(&self.vertex_shader_source) } else { self.vertex_shader_source.clone() };
		let vertex_shader_source = if variant_mask & VARIANT_SKIN_HAIR != 0 { insert_skin_shading_defines(&vertex_shader_source, &[SKIN_SHADING_KEYWORD_DEFINE_TABLE[1].1]) } else { vertex_shader_source };
		let vertex_shader_source = if variant_mask & VARIANT_CHARACTER_SHADOW != 0 { insert_skinned_character_shadow(&vertex_shader_source) } else { vertex_shader_source };
		(vertex_shader_source, fragment_shader_source)
	}


	//==============================================================================
	/// 그릴 때 쓸 본 패스 변형을 그리지 않고 미리 짓기. (원본 prewarm, 유니티 ShaderVariantCollection.WarmUp 꼴)
	/// - 본 패스, 그림자 깊이, 선은 생성 때 짓는다. 처음 쓸 때 짓는 것은 해 그림자 거르기와 추가 빛과 환경의 변형이라 그것을 앞당긴다.
	/// - 셰이더를 주지 않은 렌더러는 꼴 없이 그리는 몸을 짓는다. 꼴(디졸브, LOD 교차 페이드, 틴트)이나 모서리 어둠을 켠 몸은 add_to_draw_queue 로 담은 줄을 get_renderer_3d 의 prewarm_draw_queue 에 넘겨 짓는다.
	/// - 지금 거르기(품질 단계를 따르면 지금 품질 값을 먼저 건다)와 shadow_filter_list 의 거르기 가운데 원본에 그 변형이 있고 아직 짓지 않은 것을 칸으로 맡긴다.
	/// - HumanSkinRenderer 는 set_material_shading 으로 등록한 부위의 변형까지 짓는다.
	/// - 칸은 걸음마다 SHADER_PREWARM_FINISH_PER_STEP 개까지 그 자리에서 짓는다. 걷는 쪽은 이 렌더러다. (HumanSkinRenderer 는 Deref 로 품은 이 렌더러)
	///   ShaderProgramPrewarmGroup 에 넣으면 그 update 의 시간 예산 안에서 짓는다.
	///
	/// # 인자
	/// - `shadow_filter_list`: 더 지을 거르기. (품질 단계를 바꿀 때 쓸 것)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. (step, wait 의 걷는 쪽은 이 렌더러)
	///
	/// # 예제
	/// 그림자 품질 단계를 바꿀 때 쓸 PCSS 변형까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, SkinnedModelRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = SkinnedModelRenderer::new(gl, None, None)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	let mut prewarm = renderer.prewarm(&[ShadowFilter::Pcss16]);
	/// 	assert_eq!(prewarm.get_total_count(), 2);
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm(&self, shadow_filter_list: &[ShadowFilter]) -> ShaderProgramPrewarm {
		self.follow_quality_settings();
		if let Some(mut common_path) = self.borrow_common_path().filter(|_| !self.program_use.is_touched()) {
			// 공통 길의 몸. (꼴 없이 그리는 몸, 거르기마다 한 칸이고 모두 지은 거르기는 넣지 않는다)
			let CommonPath { renderer, prewarm_material, .. } = &mut *common_path;
			let mut unit_list: Vec<u32> = Vec::new();
			for shadow_filter in std::iter::once(self.shadow_filter.get()).chain(shadow_filter_list.iter().copied()) {
				let unit = COMMON_PREWARM_UNIT_BIT | SHADOW_FILTER_LIST.iter().position(|listed_filter| *listed_filter == shadow_filter).unwrap_or(1) as u32;
				if !unit_list.contains(&unit) && !renderer.prepare_direct_body(None, prewarm_material, shadow_filter, self.lightmap_index) {
					unit_list.push(unit);
				}
			}
			return ShaderProgramPrewarm::new(unit_list.into_iter().map(ShaderProgramKey::create_prewarm_unit).collect());
		}
		for material_variant in self.prewarm_material_variant_list.borrow().iter() {
			self.note_reachable_variants(false, *material_variant);
		}
		let mut variant_mask_list: Vec<u32> = Vec::new();
		// 프로브를 건 장면이면 프로브를 받는 변형도. (찍기 전이면 찍은 뒤의 것으로 본다)
		self.is_lightmap_drawn.set(self.light_environment.read_lightmap(self.lightmap_index).is_some());
		self.draw_light_probe_sphere.set(self.light_environment.get_light_probes().filter(|_| !self.is_lightmap_drawn.get()).map(|_| [0.0; 4]));
		let is_probe_planned = self.light_environment.is_reflection_enabled() && self.light_environment.get_reflection_probes().is_some();
		for draw_probe_selection in if is_probe_planned { vec![None, Some(ReflectionProbeSelection::default())] } else { vec![None] } {
			*self.draw_probe_selection.borrow_mut() = draw_probe_selection;
			for shadow_filter in std::iter::once(self.shadow_filter.get()).chain(shadow_filter_list.iter().copied()) {
				for material_variant in self.prewarm_material_variant_list.borrow().iter() {
					let variant_mask = self.read_variant_mask(shadow_filter) | self.read_material_variant_mask(*material_variant);
					let is_built = self.filter_shader_program_list.borrow().iter().any(|(listed_mask, _)| *listed_mask == variant_mask);
					if variant_mask != 0 && !is_built && !variant_mask_list.contains(&variant_mask) {
						variant_mask_list.push(variant_mask);
					}
				}
			}
		}
		*self.draw_probe_selection.borrow_mut() = None;
		self.draw_light_probe_sphere.set(None);
		self.is_lightmap_drawn.set(false);
		let unit_list = variant_mask_list.iter().map(|variant_mask| ShaderProgramKey::create_prewarm_unit(*variant_mask)).collect();
		ShaderProgramPrewarm::new(unit_list)
	}

	//==============================================================================
	/// 받을 라이트맵의 자리 정하기. (다음 draw 부터, 모델마다 부른다)
	///
	/// # 인자
	/// - `lightmap_index`: 장면 빛의 라이트맵 목록(LightEnvironment::set_lightmaps)의 자리. (None 이면 받지 않는다, 처음 값)
	/// - `lightmap_scale_offset`: 그 안의 자리 [u 배, v 배, u 옮김, v 옮김]. (LightmapBake::read_draw_options 의 값)
	//==============================================================================
	pub fn set_lightmap(&mut self, lightmap_index: Option<usize>, lightmap_scale_offset: [f64; 4]) {
		self.lightmap_index = lightmap_index;
		self.lightmap_scale_offset = lightmap_scale_offset;
	}

	//==============================================================================
	/// 이번 그리기가 받는 라이트맵. (받지 않으면 None)
	//==============================================================================
	fn read_draw_lightmap(&self) -> Option<&Lightmap> {
		self.light_environment.read_lightmap(self.lightmap_index).filter(|_| self.is_lightmap_drawn.get())
	}

	//==============================================================================
	/// 이번 그리기가 구운 것으로 이미 받은 빛의 비트. (원본 readReceivedBakedLightMask, 라이트맵이나 직접까지 구운 라이트 프로브를 받을 때, 아니면 0)
	//==============================================================================
	fn read_received_baked_light_mask(&self) -> u32 {
		let is_probe_received = self.draw_light_probe_sphere.get().is_some() && self.light_environment.get_light_probes().is_some_and(|light_probes| light_probes.has_baked_lights());
		if self.is_lightmap_drawn.get() || is_probe_received { self.light_environment.read_baked_light_mask() } else { 0 }
	}

	//==============================================================================
	/// 라이트맵의 유니폼 적용. (원본 applyLightmapUniforms, 텍스처 둘과 그 안의 자리)
	//==============================================================================
	fn apply_lightmap_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, lightmap: &Lightmap, reflection_intensity: f64) {
		let scale_offset = self.lightmap_scale_offset;
		unsafe {
			gl.uniform_4_f64(shader_program.get_uniform_location(gl, LIGHTMAP_SCALE_OFFSET_NAME).as_ref(), scale_offset[0], scale_offset[1], scale_offset[2], scale_offset[3]);
			gl.uniform_2_f64(shader_program.get_uniform_location(gl, LIGHTMAP_SETTINGS_NAME).as_ref(), lightmap.get_rgbm_range(), reflection_intensity);
			gl.uniform_1_i32(shader_program.get_uniform_location(gl, LIGHTMAP_SAMPLER_NAME).as_ref(), LIGHTMAP_TEXTURE_UNIT as i32);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LIGHTMAP_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(lightmap.get_color_texture()));
			if let (Some(location), Some(direction_texture)) = (shader_program.get_uniform_location(gl, LIGHTMAP_DIRECTION_SAMPLER_NAME), lightmap.get_direction_texture()) {
				gl.uniform_1_i32(Some(&location), LIGHTMAP_DIRECTION_TEXTURE_UNIT as i32);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + LIGHTMAP_DIRECTION_TEXTURE_UNIT);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(direction_texture));
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 프로브를 고를 월드 자리 정하기. (다음 draw 부터, 여러 모델로 나뉜 캐릭터가 같은 프로브를 받게, 유니티 Anchor Override)
	///
	/// # 인자
	/// - `probe_anchor`: [x, y, z] 월드. (None 이면 모델의 뼈들을 두르는 구, 처음 값)
	//==============================================================================
	pub fn set_probe_anchor(&mut self, probe_anchor: Option<[f64; 3]>) {
		self.probe_anchor = probe_anchor;
	}

	//==============================================================================
	/// 이번 그리기가 받을 프로브 고르기. (원본 selectDrawProbes, 장면 빛에 찍은 프로브가 없으면 비운다)
	/// - 자리는 지금 자세의 뼈 자리들을 두르는 구다. (모델은 경계를 들고 있지 않다)
	//==============================================================================
	fn select_draw_probes(&self, skinned_model: &SkinnedModel, model_elements: &[f32; 16]) {
		*self.draw_probe_selection.borrow_mut() = None;
		self.draw_light_probe_sphere.set(None);
		self.is_lightmap_drawn.set(false);
		if self.supported_variant_mask & VARIANT_REFLECTION_PROBE == 0 {
			return;
		}
		let light_environment = &self.light_environment;
		light_environment.follow_quality_settings();
		self.is_lightmap_drawn.set(self.supported_variant_mask & VARIANT_LIGHTMAP != 0 && light_environment.read_lightmap(self.lightmap_index).is_some());
		let reflection_probes = light_environment.read_active_reflection_probes();
		let has_light_probes = !self.is_lightmap_drawn.get() && light_environment.read_active_light_probes().is_some();
		if reflection_probes.is_none() && !has_light_probes {
			return;
		}
		let sphere = self.read_model_sphere(skinned_model, model_elements);
		if has_light_probes {
			self.draw_light_probe_sphere.set(Some(sphere));
		}
		if let Some(reflection_probes) = reflection_probes {
			let is_blending = light_environment.is_reflection_probe_blending();
			let selection = reflection_probes.select_probes(&sphere, is_blending);
			if selection.first.is_some() || (is_blending && !light_environment.has_environment_harmonics()) {
				*self.draw_probe_selection.borrow_mut() = Some(selection);
			}
		}
	}


	//==============================================================================
	/// 모델의 월드 경계 구. (지금 자세의 뼈 자리들을 두르는 구, 뼈가 없으면 모델 행렬의 자리, set_probe_anchor 를 정했으면 가운데가 그 자리)
	//==============================================================================
	fn read_model_sphere(&self, skinned_model: &SkinnedModel, model_elements: &[f32; 16]) -> [f64; 4] {
		let mut sphere = SkinnedModelRenderer::read_joint_sphere(skinned_model, model_elements);
		for (axis, value) in sphere.iter_mut().take(3).enumerate() {
			let center = self.render_origin[axis] + *value;
			*value = self.probe_anchor.map_or(center, |probe_anchor| probe_anchor[axis]);
		}
		sphere
	}

	//==============================================================================
	/// 지금 자세의 뼈 자리들을 두르는 구. (원본 writeJointSphere, 모델 행렬과 같은 원점, 뼈가 없으면 모델의 자리와 반지름 0)
	//==============================================================================
	fn read_joint_sphere(skinned_model: &SkinnedModel, model_elements: &[f32; 16]) -> [f64; 4] {
		let mut minimum = [f64::INFINITY; 3];
		let mut maximum = [f64::NEG_INFINITY; 3];
		let node_list = skinned_model.get_node_list();
		for skin in skinned_model.get_skin_list() {
			for node in skin.joint_node_indices.iter().filter_map(|node_index| node_list.get(*node_index)) {
				let elements = node.world_matrix.read_elements();
				for axis in 0..3 {
					let value = model_elements[axis] as f64 * elements[12] + model_elements[4 + axis] as f64 * elements[13] + model_elements[8 + axis] as f64 * elements[14] + model_elements[12 + axis] as f64;
					minimum[axis] = minimum[axis].min(value);
					maximum[axis] = maximum[axis].max(value);
				}
			}
		}
		let has_joint = minimum[0] <= maximum[0];
		let mut sphere = [0.0; 4];
		for axis in 0..3 {
			sphere[axis] = if has_joint { (minimum[axis] + maximum[axis]) * 0.5 } else { model_elements[12 + axis] as f64 };
		}
		if has_joint {
			let extent: [f64; 3] = std::array::from_fn(|axis| maximum[axis] - minimum[axis]);
			sphere[3] = (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt() * 0.5;
		}
		sphere
	}

	//==============================================================================
	/// 그림자 치우침 반지름 반환. (텍셀, 지금 거르기의 read_shadow_filter_radius, 파생 렌더러의 셰이더 치우침을 같은 셈으로 맞출 때, 원본 getShadowFilterRadius)
	///
	/// # 돌려줌
	/// 반지름. (Hard 1, 나머지 1.5)
	//==============================================================================
	pub fn get_shadow_filter_radius(&self) -> f64 {
		read_shadow_filter_radius(self.shadow_filter.get())
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴, 원본 setQualityFollowing)
	/// - 스키닝 모델 렌더러가 따르는 항목은 ShadowEnabled, ShadowFilter, ShadowPenetration(그림자 꿰뚫음) 셋이다. 다른 항목은 무시한다.
	/// - true 면 다음 그리기 입구에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::ShadowEnabled, ShadowFilter)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 거르기를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, SkinnedModelRenderer};
	///
	/// fn follow_quality(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_quality_following(QualityItem::ShadowFilter, true);
	/// 	println!("{}", renderer.is_quality_following(QualityItem::ShadowFilter));
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following.set(is_following);
			}
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following.set(is_following);
			}
			QualityItem::ShadowPenetration => {
				self.is_shadow_extinction_quality_following.set(is_following);
			}
			_ => {
				return;
			}
		}
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().renderer.set_quality_following(item, is_following);
		}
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
	/// 따르면 true. (스키닝 모델 렌더러가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following.get()
			}
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following.get()
			}
			QualityItem::ShadowPenetration => {
				self.is_shadow_extinction_quality_following.get()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, 원본 followQualitySettings)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		if !self.is_shadow_filter_quality_following.get() && !self.is_shadow_enabled_quality_following.get() && !self.is_shadow_extinction_quality_following.get() {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		if self.is_shadow_filter_quality_following.get() {
			self.shadow_filter.set(quality_values.shadow_filter);
		}
		if self.is_shadow_enabled_quality_following.get() {
			self.is_shadow_enabled.set(quality_values.shadow_enabled);
		}
		if self.is_shadow_extinction_quality_following.get() {
			self.is_shadow_extinction_enabled.set(quality_values.shadow_penetration);
		}
	}

	//==============================================================================
	/// 깊이 패스 출력. (섀도우 맵 캐스팅, ShadowMap.begin_render() 이후 호출)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그림자를 드리울 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (열 우선 16개, ShadowMap::get_light_view_projection_matrix)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	///
	/// # 예제
	/// 섀도우 맵에 깊이를 그리고 화면 패스에서 그림자 받기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, ShadowMap, SkinnedModel, SkinnedModelRenderer, Vector3};
	///
	/// fn draw_with_shadow(gl: &vanilla::GlContext, skinned_model_renderer: &mut SkinnedModelRenderer, shadow_map: &mut ShadowMap, skinned_model: &mut SkinnedModel, view_projection_matrix: &Matrix4, camera_position: Vector3, drawing_buffer_width: i32, drawing_buffer_height: i32) {
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	let sun_direction = Vector3::create(0.5, 0.8, 0.35).normalize();
	/// 	shadow_map.update_light_matrix(Vector3::zero(), sun_direction.multiply_scalar(-1.0), 4.0, 0.5, 30.0);
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	shadow_map.begin_render(gl);
	/// 	skinned_model_renderer.draw_depth(gl, skinned_model, &light_view_projection_elements, model_matrix.get_elements());
	/// 	skinned_model_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), 1.0 / shadow_map.get_resolution() as f64);
	/// 	skinned_model_renderer.set_shadow_strength(1.0);
	/// 	skinned_model_renderer.set_sun_direction(sun_direction.x, sun_direction.y, sun_direction.z);
	/// 	unsafe {
	/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
	/// 		gl.viewport(0, 0, drawing_buffer_width, drawing_buffer_height);
	/// 		gl.clear(glow::DEPTH_BUFFER_BIT);
	/// 	}
	/// 	skinned_model_renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_depth(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16]) {
		self.draw_depth_with_world_offset(gl, skinned_model, light_view_projection_elements, model_matrix_elements, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 섀도우 깊이 출력. (draw_depth 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawDepth 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델.
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	pub fn draw_depth_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) {
		skinned_model.upload_pending_morph_targets(gl);
		if let Some(mut common_path) = self.borrow_common_path() {
			if !self.is_reference_drawn(&common_path) {
				self.draw_common(gl, &mut common_path.renderer, skinned_model, light_view_projection_elements, model_matrix_elements, self.render_origin, world_offset, None, true);
				return;
			}
		}
		let _own_use = self.program_use.begin_own_use();
		self.draw_depth_with_program(gl, skinned_model, light_view_projection_elements, model_matrix_elements, world_offset);
	}

	//==============================================================================
	/// 꼴을 주어 섀도우 깊이 출력. (원본 drawDepth 의 인자 options 와 drawableOptionsList)
	/// - draw_with_options 와 같은 꼴을 주면 디졸브로 녹은 자리와 LOD 디더로 빈 자리에 그림자가 지지 않는다. 오파시티 맵으로 버리는 재질은 alpha_cutoff 를 줄 때만 버린 자리를 비운다.
	/// - 대체 소스나 셰이더를 준 렌더러는 꼴을 읽지 않고 draw_depth_with_world_offset 처럼 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그림자를 드리울 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `options`: 모델 전체에 거는 꼴. (world_offset 이 월드 옮김이다)
	/// - `drawable_options_list`: 드로어블마다의 꼴. (없으면 빈 목록)
	///
	/// # 예제
	/// 녹은 만큼 그림자도 사라지게
	/// ```rust,no_run
	/// use vanilla::{GlContext, Matrix4, ShadowMap, SkinnedModel, SkinnedModelRenderer, ToonDissolveMode, ToonDrawOptions};
	///
	/// fn draw_dissolving_shadow(gl: &GlContext, renderer: &SkinnedModelRenderer, shadow_map: &mut ShadowMap, skinned_model: &mut SkinnedModel, amount: f64) {
	/// 	let options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: amount, ..ToonDrawOptions::default() };
	/// 	shadow_map.begin_render(gl);
	/// 	renderer.draw_depth_with_options(gl, skinned_model, shadow_map.get_light_view_projection_matrix().get_elements(), Matrix4::create_identity().get_elements(), options, &[]);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_depth_with_options(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], options: ToonDrawOptions, drawable_options_list: &[DrawableOptions3D]) {
		skinned_model.upload_pending_morph_targets(gl);
		if let Some(mut common_path) = self.borrow_common_path() {
			self.draw_common(gl, &mut common_path.renderer, skinned_model, light_view_projection_elements, model_matrix_elements, self.render_origin, None, Some((&options, drawable_options_list)), true);
			return;
		}
		let _own_use = self.program_use.begin_own_use();
		self.draw_depth_with_program(gl, skinned_model, light_view_projection_elements, model_matrix_elements, options.world_offset);
	}

	//==============================================================================
	/// 공통 길로 그릴 모델을 그리기 줄에 담기. (원본 addToDrawQueue, 옛 겉모습 그대로 DrawQueue3D::add_skinned_model 로, 그리기 차례와 그림자 드리우기, 선의 판과 바깥선, 모서리 어둠, 후처리까지 다른 모형과 같이 받는다)
	/// - 줄은 get_renderer_3d 의 렌더러로 그린다. 그 렌더러가 이 렌더러의 장면 빛, 안개, 받는 그림자를 쥔다. 다른 ToonRenderer 로 그리면 그 렌더러의 빛과 그림자를 받는다.
	/// - 재질의 오파시티 맵은 그림자에도 든다. (줄의 다른 모형과 같다) set_receives_character_shadow 와 set_lightmap 의 지금 값을 같이 담는다.
	/// - add_morph_target 으로 더한 모프는 SkinnedModel::upload_pending_morph_targets 를 부른 뒤부터 걸린다.
	///
	/// # 인자
	/// - `draw_queue`: 담을 줄.
	/// - `skinned_model`: 담을 모델.
	/// - `model_matrix`: 모델 행렬.
	/// - `options`: 모델 전체에 거는 꼴. (DrawQueue3D::add_skinned_model 과 같다)
	/// - `drawable_options_list`: 드로어블마다의 꼴. (없으면 빈 목록)
	///
	/// # 돌려줌
	/// 담았으면 true. (대체 소스나 셰이더를 준 렌더러면 담지 않고 false)
	///
	/// # 예제
	/// 옛 겉모습 그대로 화면 공간 바깥선을 두르기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DrawQueue3D, GlContext, Matrix4, ScreenOutline, SkinnedModel, SkinnedModelRenderer, ToonDrawOptions};
	///
	/// fn draw_outlined(gl: &GlContext, renderer: &SkinnedModelRenderer, screen_outline: &mut ScreenOutline, camera: &Camera3D, skinned_model: &SkinnedModel) {
	/// 	let mut queue = DrawQueue3D::new();
	/// 	assert!(renderer.add_to_draw_queue(&mut queue, skinned_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]));
	/// 	queue.set_screen_outline(Some(screen_outline));
	/// 	if let Some(mut renderer_3d) = renderer.get_renderer_3d(gl) {
	/// 		queue.draw(gl, &mut renderer_3d, camera);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn add_to_draw_queue<'a>(&self, draw_queue: &mut DrawQueue3D<'a>, skinned_model: &'a SkinnedModel, model_matrix: &Matrix4, options: ToonDrawOptions<'a>, drawable_options_list: &[DrawableOptions3D<'a>]) -> bool {
		if self.common_path.is_none() {
			return false;
		}
		let entry_list: Vec<DrawableOptions3D<'a>> = (0..skinned_model.get_drawable_list().len()).filter_map(|drawable_index| {
			let draw_options = self.read_drawable_options(skinned_model, drawable_index, &options, drawable_options_list, None)?;
			Some(DrawableOptions3D { drawable: DrawableKey3D::Index(drawable_index), options: draw_options })
		}).collect();
		draw_queue.add_skinned_model(skinned_model, model_matrix, options, &entry_list);
		true
	}

	//==============================================================================
	/// 공통 그리기 길의 렌더러 빌리기. (원본 getRenderer3D, 이 렌더러의 장면 빛, 안개, 받는 그림자, 모서리 어둠을 쥔 ToonRenderer, 그리기 줄을 이 렌더러의 빛으로 그릴 때)
	/// - 빌린 동안 이 렌더러로 그리면 참조 프로그램으로 그린다. (그리기 줄의 콜백 안에서 draw_depth 를 부르는 것처럼, 화면은 같고 꼴은 받지 않는다)
	/// - 처음 부를 때 툰의 기본 프로그램을 짓는다. (이 렌더러만 쓰는 게임은 짓지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 렌더러. (대체 소스나 셰이더를 준 렌더러거나 이미 빌려 간 동안이면 None)
	//==============================================================================
	pub fn get_renderer_3d(&self, gl: &GlContext) -> Option<RefMut<'_, ToonRenderer>> {
		self.follow_quality_settings();
		let mut common_path = self.borrow_common_path()?;
		if let Err(error) = common_path.renderer.ensure_default_program_set(gl) {
			eprintln!("[SkinnedModelRenderer] 툰의 기본 프로그램을 짓지 못했다: {}", error);
			return None;
		}
		Some(RefMut::map(common_path, |common_path| &mut common_path.renderer))
	}

	//==============================================================================
	/// 모서리 어둠 텍스처 설정. (원본 setAmbientOcclusionTexture, PostProcessStack::draw_ambient_occlusion 의 결과나 None, 다음 draw 부터 바탕빛에 곱한다, ToonRenderer::set_ambient_occlusion_texture 와 같다)
	/// - 대체 소스나 셰이더를 준 렌더러는 받지 않는다.
	///
	/// # 인자
	/// - `texture`: 선의 판 크기의 RGBA8. (None 이면 끈다, 처음 값)
	/// - `direct_lighting_strength`: 직접 빛에 미치는 몫 0 ~ 1. (원본 기본 0)
	///
	/// # 예제
	/// 모서리 어둠을 걸었다가 끄기
	/// ```rust,no_run
	/// use vanilla::{GlContext, GlTexture, SkinnedModelRenderer};
	///
	/// fn toggle_occlusion(gl: &GlContext, renderer: &mut SkinnedModelRenderer, texture: GlTexture) {
	/// 	renderer.set_ambient_occlusion_texture(Some(texture), 0.5);
	/// 	assert_eq!(renderer.get_renderer_3d(gl).and_then(|renderer_3d| renderer_3d.get_ambient_occlusion_texture()), Some(texture));
	/// 	renderer.set_ambient_occlusion_texture(None, 0.0);
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_texture(&mut self, texture: Option<GlTexture>, direct_lighting_strength: f64) {
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().renderer.set_ambient_occlusion_texture(texture, direct_lighting_strength);
		}
	}

	//==============================================================================
	/// 공통 길의 렌더러가 지은 것 지우기. (원본 destroy, 프로그램과 버퍼, 지운 뒤에는 참조 프로그램으로 그린다)
	///
	/// # 인자
	/// - `gl`: 만들 때 쓴 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		if let Some(common_path) = self.common_path.take() {
			common_path.into_inner().renderer.destroy(gl);
		}
	}

	//==============================================================================
	/// 프로그램에 유니폼을 걸어 깊이 그리기. (원본 drawDepthWithProgram, 받은 셰이더를 쥔 렌더러와 참조 프로그램으로 그리는 렌더러)
	//==============================================================================
	fn draw_depth_with_program(&self, gl: &GlContext, skinned_model: &SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		let depth_shader_program = &self.depth_shader_program;
		depth_shader_program.use_program(gl);
		let light_view_projection_location = depth_shader_program.get_uniform_location(gl, "lightViewProjectionMatrix");
		let model_matrix_location = depth_shader_program.get_uniform_location(gl, "modelMatrix");
		unsafe {
			gl.uniform_matrix_4_f32_slice(light_view_projection_location.as_ref(), false, light_view_projection_elements);
			gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
		}
		let vertex_layout = self.read_vertex_layout(gl, depth_shader_program);
		let skin_list = skinned_model.get_skin_list();
		for drawable in skinned_model.get_drawable_list().iter() {
			let skin = match skin_list.get(drawable.skin_index) {
				Some(skin) => {
					skin
				}
				None => {
					continue;
				}
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, depth_shader_program, drawable);
			draw_drawable_triangles(gl, drawable, skinned_model.read_drawable_vertex_array(gl, drawable, vertex_layout.as_deref()).unwrap_or(drawable.vertex_array));
		}
		gl.set_device_vertex_input(None);
	}

	//==============================================================================
	/// 와이어프레임 출력. (모서리 선, 모프 / 스키닝 반영, 블렌드 / 깊이 상태는 호출자가 잡는다)
	/// - 드로어블 버텍스 어레이의 엘리먼트 버퍼를 잠시 선 인덱스로 바꿔 그리고 원래 인덱스로 되돌린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (선 인덱스가 없는 드로어블은 여기서 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `red`: 선 색 빨강. (0 ~ 1)
	/// - `green`: 선 색 초록. (0 ~ 1)
	/// - `blue`: 선 색 파랑. (0 ~ 1)
	/// - `alpha`: 선 불투명도. (0 ~ 1, 블렌드를 켜야 반투명이 된다)
	//==============================================================================
	pub fn draw_wireframe(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], red: f64, green: f64, blue: f64, alpha: f64) {
		self.draw_wireframe_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, red, green, blue, alpha, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 와이어프레임 출력. (draw_wireframe 과 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawWireframe 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델.
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `red`: 선 색 빨강. (0 ~ 1)
	/// - `green`: 선 색 초록. (0 ~ 1)
	/// - `blue`: 선 색 파랑. (0 ~ 1)
	/// - `alpha`: 선 불투명도. (0 ~ 1)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	pub fn draw_wireframe_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], red: f64, green: f64, blue: f64, alpha: f64, world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		skinned_model.upload_pending_morph_targets(gl);
		for drawable_index in 0..skinned_model.get_drawable_list().len() {
			if skinned_model.get_drawable_list()[drawable_index].wireframe_index_buffer.is_none() {
				if let Err(error) = skinned_model.upload_wireframe_indices(gl, drawable_index) {
					eprintln!("SkinnedModelRenderer: {}", error);
				}
			}
		}
		let wireframe_shader_program = &self.wireframe_shader_program;
		wireframe_shader_program.use_program(gl);
		let view_projection_location = wireframe_shader_program.get_uniform_location(gl, "viewProjectionMatrix");
		let model_matrix_location = wireframe_shader_program.get_uniform_location(gl, "modelMatrix");
		let wireframe_color_location = wireframe_shader_program.get_uniform_location(gl, "wireframeColor");
		unsafe {
			gl.uniform_matrix_4_f32_slice(view_projection_location.as_ref(), false, view_projection_elements);
			gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
			gl.uniform_4_f64(wireframe_color_location.as_ref(), red, green, blue, alpha);
		}
		let skin_list = skinned_model.get_skin_list();
		for drawable in skinned_model.get_drawable_list().iter() {
			let (skin, wireframe_index_buffer) = match (skin_list.get(drawable.skin_index), drawable.wireframe_index_buffer) {
				(Some(skin), Some(wireframe_index_buffer)) => {
					(skin, wireframe_index_buffer)
				}
				_ => {
					continue;
				}
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, wireframe_shader_program, drawable);
			gl.set_device_index_buffer(drawable.vertex_array, Some((wireframe_index_buffer, read_index_format(drawable.wireframe_index_component_type))));
			gl.set_device_vertex_input(Some(drawable.vertex_array));
			unsafe {
				crate::core::glstatecache::draw_elements(gl, glow::LINES, drawable.wireframe_index_count as i32, drawable.wireframe_index_component_type, 0);
			}
			gl.set_device_index_buffer(drawable.vertex_array, drawable.index_buffer.map(|index_buffer| (index_buffer, read_index_format(drawable.index_component_type))));
		}
		gl.set_device_vertex_input(None);
	}

	//==============================================================================
	/// 모프 유니폼 적용. (드로어블의 모프 텍스처/가중치, 타깃이 없으면 개수 0 으로 비활성)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 유니폼을 넣을 셰이더. (지금 쓰는 프로그램)
	/// - `drawable`: 모프 상태를 읽을 드로어블.
	//==============================================================================
	pub fn apply_morph_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, drawable: &Drawable) {
		let morph_target_count_location = shader_program.get_uniform_location(gl, "morphTargetCount");
		let target_count = match drawable.morph_texture {
			Some(_) => {
				drawable.morph_target_list.len()
			}
			None => {
				0
			}
		};
		unsafe {
			gl.uniform_1_i32(morph_target_count_location.as_ref(), target_count as i32);
		}
		if target_count == 0 {
			return;
		}
		let morph_rows_per_target_location = shader_program.get_uniform_location(gl, "morphRowsPerTarget");
		let morph_texture_width_location = shader_program.get_uniform_location(gl, "morphTextureWidth");
		let morph_weights_location = shader_program.get_uniform_location(gl, "morphWeights[0]");
		let morph_texture_location = shader_program.get_uniform_location(gl, "morphTexture");
		unsafe {
			gl.uniform_1_i32(morph_rows_per_target_location.as_ref(), drawable.morph_rows_per_target);
			gl.uniform_1_i32(morph_texture_width_location.as_ref(), drawable.morph_texture_width);
			// 가중치는 vec4 배열로 올린다. (float 배열은 원소마다 한 칸이라 96 칸을 쓴다, 넷씩 묶으면 24 칸)
			let mut morph_weight_values = [0.0f32; MORPH_WEIGHT_VECTOR_COUNT * 4];
			let morph_weight_count = drawable.morph_weights.len().min(morph_weight_values.len());
			morph_weight_values[..morph_weight_count].copy_from_slice(&drawable.morph_weights[..morph_weight_count]);
			gl.uniform_4_f32_slice(morph_weights_location.as_ref(), &morph_weight_values);
			gl.uniform_1_i32(morph_texture_location.as_ref(), MORPH_TEXTURE_UNIT as i32);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + MORPH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, drawable.morph_texture);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 렌더 원점 정하기. (다음 그리기부터 모델 행렬과 카메라 자리에서 이 원점을 뺀 값을 올린다, None 이면 카메라 상대가 아니다, 기본 None, 머리말)
	/// - 보기와 투영, 그림자 행렬은 같은 원점을 뺀 점을 받는 것을 준다. 원점은 본 패스는 카메라 눈(ToonRenderer::get_render_origin), 깊이 패스는 그림자 초점처럼 패스마다 바꿔도 된다.
	///
	/// # 인자
	/// - `render_origin`: 렌더 원점. ([x, y, z] f64 나 None)
	///
	/// # 예제
	/// 원점에서 백만 떨어진 모델을 카메라 상대로 그리기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3};
	///
	/// fn draw_far_model(gl: &vanilla::GlContext, skinned_model_renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel) {
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(std::f64::consts::FRAC_PI_3, 1.0, 2000.0);
	/// 	camera.look_at(Vector3::create(1000000.0, 80.0, 1000220.0), Vector3::create(1000000.0, 45.0, 1000000.0), Vector3::up());
	/// 	let eye_position = camera.get_eye_position();
	/// 	skinned_model_renderer.set_render_origin(Some([eye_position.x, eye_position.y, eye_position.z]));
	/// 	let view_projection_matrix = camera.get_relative_view_projection_matrix();
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	skinned_model_renderer.draw_with_world_offset(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), eye_position.x, eye_position.y, eye_position.z, Some([1000000.0, 0.0, 1000000.0]));
	/// 	println!("{:?}", skinned_model_renderer.get_render_origin());
	/// }
	/// ```
	//==============================================================================
	pub fn set_render_origin(&mut self, render_origin: Option<[f64; 3]>) {
		match render_origin {
			Some(render_origin) => {
				self.is_relative_pass = true;
				self.render_origin = render_origin;
			}
			None => {
				self.is_relative_pass = false;
				self.render_origin = [0.0; 3];
			}
		}
	}

	//==============================================================================
	/// 렌더 원점. (카메라 상대가 아니면 [0, 0, 0])
	///
	/// # 돌려줌
	/// [x, y, z] (f64)
	//==============================================================================
	pub fn get_render_origin(&self) -> [f64; 3] {
		self.render_origin
	}

	//==============================================================================
	/// 그리기의 모델 행렬 수 읽기. (렌더 원점을 정했으면 빼고, world_offset 이 있으면 더한다, f64 로 셈해 f32 칸에 한 번만 줄인다, 원본 readShiftedModelElements)
	/// - 둘 다 없으면 받은 수를 그대로 돌려준다. (예전과 같은 길)
	///
	/// # 인자
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64 나 None)
	///
	/// # 돌려줌
	/// 올릴 모델 행렬. (열 우선 16개)
	//==============================================================================
	pub(crate) fn read_shifted_model_elements(&self, model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) -> [f32; 16] {
		if !self.is_relative_pass && world_offset.is_none() {
			return *model_matrix_elements;
		}
		let offset = world_offset.unwrap_or([0.0; 3]);
		let render_origin = self.render_origin;
		let shift = [offset[0] - render_origin[0], offset[1] - render_origin[1], offset[2] - render_origin[2]];
		crate::graphics3d::renderer3d::create_shifted_matrix(&Matrix4 { elements: *model_matrix_elements }, shift).elements
	}

	//==============================================================================
	/// 섀도우 맵 설정. (본 패스에서 그림자 수신, 행렬은 복사해 둔다, 텍스처 전체를 칸 하나로 읽는다, 캐릭터 칸을 켠 ShadowMap 은 set_shadow 로 준다)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 맵 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (16개를 복사해 둔다, None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 맵 텍셀 크기. (1 / 해상도, PCF 표본 간격, 기본 1 / 2048)
	/// - PCSS 빛 각반지름은 기본값(DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS)이다. (set_shadow_map_with_light_angular_radius)
	//==============================================================================
	pub fn set_shadow_map(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64) {
		self.set_shadow_map_with_light_angular_radius(shadow_map_texture, light_view_projection_elements, texel_size, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS);
	}

	//==============================================================================
	/// 섀도우 맵과 PCSS 빛 크기 설정. (set_shadow_map 과 같고 빛 각반지름을 더 받는다, 원본 setShadowMap 의 넷째 인자)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 맵 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (16개를 복사해 둔다, None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 맵 텍셀 크기. (1 / 해상도)
	/// - `light_angular_radius`: PCSS 빛 각반지름. (라디안, ShadowMap::get_light_angular_radius, 거르기가 PCSS 일 때만 쓴다)
	///
	/// # 예제
	/// 섀도우 맵의 빛 크기까지 넘기기
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, SkinnedModelRenderer};
	///
	/// fn receive_shadow(renderer: &mut SkinnedModelRenderer, shadow_map: &ShadowMap) {
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	renderer.set_shadow_map_with_light_angular_radius(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), 1.0 / shadow_map.get_resolution() as f64, shadow_map.get_light_angular_radius());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_map_with_light_angular_radius(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64, light_angular_radius: f64) {
		self.received_shadow = None;
		if self.common_path.is_some() {
			self.light_environment.set_shadow_map(None, 0.0);
		}
		self.shadow_map_texture = shadow_map_texture;
		self.light_view_projection_elements = light_view_projection_elements.copied();
		self.shadow_texel_size = texel_size;
		self.light_angular_radius = light_angular_radius;
	}

	//==============================================================================
	/// 받을 그림자 설정. (ShadowMap 객체로, ToonRenderer::set_shadow 와 같은 꼴, set_shadow_map 과 set_shadow_strength 를 대신한다, 원본 setShadow)
	/// - 행렬, 해상도, 치우침, 빛 각반지름, 칸 자리를 판에서 읽는다. 한 번만 걸면 된다. 판의 빛 행렬(ShadowMap::update_light_matrix)이나 다른 값을 바꾸면 다음 그리기가 스스로 따라간다.
	///   빛 행렬은 깊이를 마지막으로 그린 때(ShadowMap::begin_render)의 것으로 읽는다. 빛을 옮기고 깊이를 다시 그리지 않은 프레임에도 그림자가 어긋나지 않는다.
	/// - 캐릭터 칸을 켠 판(ShadowMap::set_character_shadow_enabled)은 이 함수로 준다. 장면 칸은 칸을 켜지 않은 판과 같은 자리에 그림자가 진다. 캐릭터 칸은 set_receives_character_shadow(true) 뒤의 그리기가 받는다.
	/// - set_render_origin 으로 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 행렬을 스스로 짓는다.
	///
	/// # 인자
	/// - `shadow_map`: 받을 판. (None 이면 그림자를 받지 않는다)
	/// - `strength`: 그림자 세기 0 ~ 1. (원본 기본 0.6, set_shadow_strength 로 바꿀 수 있다)
	///
	/// # 예제
	/// 캐릭터 칸에 드리우고 두 칸을 모두 받기
	/// ```rust,no_run
	/// use vanilla::{CharacterShadowBounds, GlContext, Matrix4, ShadowMap, SkinnedModel, SkinnedModelRenderer, Vector3};
	///
	/// fn draw_with_character_shadow(gl: &GlContext, renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel, shadow_map: &mut ShadowMap, view_projection_matrix: &Matrix4) {
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	let sun_direction = Vector3::create(-0.4, -1.0, -0.3);
	/// 	shadow_map.set_character_shadow_enabled(gl, true);
	/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), sun_direction, 30.0, 0.1, 100.0);
	/// 	shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.9, 0.0], radius: 1.0 }], sun_direction, 0.1);
	/// 	shadow_map.begin_render(gl);
	/// 	renderer.draw_depth(gl, skinned_model, &shadow_map.get_light_view_projection_matrix().elements, &model_matrix.elements);
	/// 	if shadow_map.begin_character_render(gl) {
	/// 		renderer.draw_depth(gl, skinned_model, &shadow_map.get_character_light_view_projection_matrix().elements, &model_matrix.elements);
	/// 	}
	/// 	unsafe {
	/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
	/// 		gl.viewport(0, 0, 1280, 720);
	/// 	}
	/// 	renderer.set_shadow(Some(shadow_map), 0.8);
	/// 	renderer.set_receives_character_shadow(true);
	/// 	renderer.draw(gl, skinned_model, &view_projection_matrix.elements, &model_matrix.elements, 0.0, 1.0, 4.0);
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow(&mut self, shadow_map: Option<&ShadowMap>, strength: f64) {
		let shadow_texel_size = self.shadow_texel_size;
		self.set_shadow_map(None, None, shadow_texel_size);
		self.received_shadow = shadow_map.map(ReceivedShadowMap::new);
		if self.common_path.is_some() {
			self.light_environment.set_shadow_map(shadow_map, strength);
		}
		self.set_shadow_strength(strength);
	}

	//==============================================================================
	/// 캐릭터 그림자 칸까지 받을지 정하기. (다음 그리기부터, 처음 받지 않음, 모델마다 부른다, 툰 그리기 꼴의 receives_character_shadow 와 같은 뜻, 원본 setReceivesCharacterShadow)
	/// - set_shadow 로 준 판에 캐릭터 칸이 있을 때만 닿는다. 장면 칸과 캐릭터 칸 가운데 더 어두운 쪽을 써서 겹친 곳이 두 번 어두워지지 않는다.
	///
	/// # 인자
	/// - `receives_character_shadow`: 받을지.
	///
	/// # 예제
	/// 캐릭터만 캐릭터 칸을 받게 하기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// fn receive_character_region(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_receives_character_shadow(true);
	/// 	assert!(renderer.get_receives_character_shadow());
	/// }
	/// ```
	//==============================================================================
	pub fn set_receives_character_shadow(&mut self, receives_character_shadow: bool) {
		self.receives_character_shadow = receives_character_shadow;
	}

	//==============================================================================
	/// 캐릭터 그림자 칸까지 받는지 반환.
	///
	/// # 돌려줌
	/// 받으면 true. (처음 false)
	//==============================================================================
	pub fn get_receives_character_shadow(&self) -> bool {
		self.receives_character_shadow
	}

	//==============================================================================
	/// 그림자 꿰뚫음 켜고 끄기. (끄면 재질의 값(LitMaterial::set_shadow_extinction)을 무시하고 보통 그림자로 그린다, ToonRenderer::set_shadow_extinction_enabled 와 같은 뜻, 원본 setShadowExtinctionEnabled)
	/// - 부르면 품질 항목 ShadowPenetration 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 걸지. (처음 참)
	///
	/// # 예제
	/// 품질 단계와 상관없이 그림자 꿰뚫음 끄기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// fn disable_shadow_extinction(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_shadow_extinction_enabled(false);
	/// 	assert!(!renderer.is_shadow_extinction_enabled());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_extinction_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_extinction_quality_following.set(false);
		self.is_shadow_extinction_enabled.set(is_enabled);
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().renderer.set_shadow_extinction_enabled(is_enabled);
		}
	}

	//==============================================================================
	/// 그림자 꿰뚫음을 거는지 반환.
	///
	/// # 돌려줌
	/// 걸면 true.
	//==============================================================================
	pub fn is_shadow_extinction_enabled(&self) -> bool {
		self.is_shadow_extinction_enabled.get()
	}

	//==============================================================================
	/// 그림자 강도 설정. (0 = 수신 안 함)
	///
	/// # 인자
	/// - `shadow_strength`: 그림자 강도. (0 ~ 1, 0 이면 받지 않는다, 기본 0)
	//==============================================================================
	pub fn set_shadow_strength(&mut self, shadow_strength: f64) {
		self.shadow_strength = shadow_strength;
	}

	//==============================================================================
	/// 태양 방향 설정. (면에서 해 쪽)
	/// - 이름이 같은 LightEnvironment, ToonRenderer, ToonLightSet, ProceduralSky 의 set_sun_direction([x, y, z])은 반대로 빛이 나아가는 쪽을 받는다.
	///   바꾸는 법: skinned_model_renderer.set_sun_direction(-x, -y, -z) 와 light_environment.set_sun_direction([x, y, z]) 가 같은 해다.
	///
	/// # 인자
	/// - `x`: 태양 쪽을 가리키는 방향 X. (셰이더가 정규화한다, 기본 (0, 1, 0))
	/// - `y`: 방향 Y.
	/// - `z`: 방향 Z.
	//==============================================================================
	pub fn set_sun_direction(&mut self, x: f64, y: f64, z: f64) {
		self.light_environment.set_sun_direction([-x, -y, -z]);
	}

	//==============================================================================
	/// 장면 빛 반환. (해의 색, 하늘과 땅의 바탕빛, 채움 빛, 점광과 스포트라이트와 그 그림자)
	///
	/// # 돌려줌
	/// 장면 빛. (고치려면 get_light_environment_mut)
	//==============================================================================
	pub fn get_light_environment(&self) -> &LightEnvironment {
		&self.light_environment
	}

	//==============================================================================
	/// 장면 빛을 고칠 수 있게 빌리기. (원본 getLightEnvironment, 고치면 다음 그리기부터 든다)
	/// - 기본 PBR 셰이더("vanilla/lit")가 읽는다. 처음 값은 해 [1.15, 1.05, 0.9], 하늘 [0.52, 0.58, 0.66], 땅 [0.3, 0.33, 0.36] 이다.
	/// - 해의 방향은 빛이 나아가는 쪽이라 set_sun_direction(면에서 해 쪽)과 부호가 반대다.
	/// - 점광 그림자는 ShadowAtlas 의 칸마다 게임이 draw_depth 로 드리우고 set_shadow_atlas 로 준다. 해 그림자는 set_shadow_map 이다. (장면 빛의 set_shadow_map 은 읽지 않는다)
	///
	/// # 돌려줌
	/// 장면 빛.
	///
	/// # 예제
	/// 노을빛 해와 점광 하나 아래 그리기
	/// ```rust,no_run
	/// use vanilla::{SkinnedModelRenderer, ToonPointLight};
	///
	/// fn set_sunset(renderer: &mut SkinnedModelRenderer) {
	/// 	let light_environment = renderer.get_light_environment_mut();
	/// 	light_environment.set_light([-0.8, -0.4, -0.3], [1.3, 0.8, 0.5], [0.4, 0.42, 0.55], [0.25, 0.22, 0.2]);
	/// 	light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 1.5, 1.0], color: [1.0, 0.7, 0.4], intensity: 2.0, range: 6.0, ..ToonPointLight::default() }]);
	/// 	renderer.set_sun_direction(0.8, 0.4, 0.3);
	/// 	assert_eq!(renderer.get_light_environment().get_sun_direction()[0], -0.8);
	/// }
	/// ```
	//==============================================================================
	pub fn get_light_environment_mut(&mut self) -> &mut LightEnvironment {
		// 바뀜 차례 번호를 올리지 않는 설정(라이트맵 읽기, 프로브 섞기 같은 것)도 있어, 내준 뒤의 첫 그리기에서 공통 길의 빛을 늘 다시 맞춘다.
		if let Some(common_path) = self.common_path.as_mut() {
			common_path.get_mut().light_key = None;
		}
		&mut self.light_environment
	}

	//==============================================================================
	/// 안개 색 설정.
	///
	/// # 인자
	/// - `red`: 빨강. (0 ~ 1)
	/// - `green`: 초록. (0 ~ 1)
	/// - `blue`: 파랑. (0 ~ 1)
	//==============================================================================
	pub fn set_fog_color(&mut self, red: f64, green: f64, blue: f64) {
		self.fog_color = [red, green, blue];
		self.apply_common_fog();
	}

	//==============================================================================
	/// 공통 길의 안개 맞추기. (원본 applyCommonFog, 늘 켠다, 장면 빛의 안개로 둔다, 같은 값이면 건너뛴다)
	//==============================================================================
	fn apply_common_fog(&mut self) {
		let is_same = self.light_environment.get_fog().is_some_and(|fog| fog.color == self.fog_color && [fog.start_distance, fog.end_distance] == self.fog_range);
		if self.common_path.is_some() && !is_same {
			self.light_environment.set_fog(self.fog_color, self.fog_range[0], self.fog_range[1]);
		}
	}

	//==============================================================================
	/// 안개 거리 범위 설정.
	///
	/// # 인자
	/// - `start_distance`: 안개가 끼기 시작하는 카메라 거리. (월드 단위, 기본 55)
	/// - `end_distance`: 안개가 다 덮는 카메라 거리. (월드 단위, 기본 250, 사이는 smoothstep)
	//==============================================================================
	pub fn set_fog_range(&mut self, start_distance: f64, end_distance: f64) {
		self.fog_range = [start_distance, end_distance];
		self.apply_common_fog();
	}

	//==============================================================================
	/// 빈 그림자 텍스처 반환. (그림자를 받지 않을 때 섀도우 유닛에 묶는 1x1 비교 깊이 텍스처, 파생 렌더러가 같이 쓴다)
	///
	/// # 돌려줌
	/// 1x1 비교 깊이 텍스처. (렌더러가 들고 있으니 지우지 않는다)
	//==============================================================================
	pub fn get_empty_shadow_texture(&self) -> GlTexture {
		self.empty_shadow_texture
	}

	//==============================================================================
	/// 그리는 셰이더. (원본 getShader, 기본은 "vanilla/lit", HumanSkinRenderer 는 "vanilla/skin", 대체 소스로 지었으면 None)
	///
	/// # 돌려줌
	/// 셰이더. (대체 소스로 지었으면 None)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::{GlContext, SkinnedModelRenderer};
	///
	/// fn check_shader(gl: &GlContext) {
	/// 	let renderer = SkinnedModelRenderer::new(gl, None, None).unwrap();
	/// 	assert_eq!(renderer.get_shader().map(|shader| shader.get_name()), Some("vanilla/lit"));
	/// }
	/// ```
	//==============================================================================
	pub fn get_shader(&self) -> Option<&Shader> {
		self.shader.as_deref()
	}

	//==============================================================================
	/// 셰이더 프로그램 반환. (스키닝 PBR 템플릿, 모델과 머티리얼이 나눠 든다)
	///
	/// # 돌려줌
	/// 셰이더 프로그램. (Rc 를 복제해 준다)
	//==============================================================================
	pub fn get_shader_program(&self) -> Rc<ShaderProgram> {
		self.shader_program.clone()
	}

	//==============================================================================
	/// 깊이 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 깊이 패스 셰이더 프로그램. (draw_depth 가 쓴다)
	//==============================================================================
	pub fn get_depth_shader_program(&self) -> &ShaderProgram {
		&self.depth_shader_program
	}

	//==============================================================================
	/// 와이어프레임 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 와이어프레임 셰이더 프로그램. (draw_wireframe 이 쓴다)
	//==============================================================================
	pub fn get_wireframe_shader_program(&self) -> &ShaderProgram {
		&self.wireframe_shader_program
	}

	//==============================================================================
	/// 프로그램이 읽는 꼭짓점 꼴. (SkinnedModel::read_vertex_layout 을 프로그램마다 한 번 읽어 담아 둔다, 표준 꼴이면 None, 원본 readVertexLayout)
	//==============================================================================
	fn read_vertex_layout(&self, gl: &GlContext, shader_program: &ShaderProgram) -> Option<Rc<SkinnedVertexLayout>> {
		let program = shader_program.get_program();
		if let Some((_program, vertex_layout)) = self.vertex_layout_list.borrow().iter().find(|(listed_program, _vertex_layout)| *listed_program == program) {
			return vertex_layout.clone();
		}
		let vertex_layout = SkinnedModel::read_vertex_layout(gl, shader_program).map(Rc::new);
		self.vertex_layout_list.borrow_mut().push((program, vertex_layout.clone()));
		vertex_layout
	}
}

//==============================================================================
/// 그리기 하나가 받는 해 그림자. (원본 readShadowInput 이 돌려주는 객체)
//==============================================================================
pub(crate) struct SkinnedShadowInput {
	depth_texture: GlTexture,
	/// 셰이더에 올릴 빛 행렬. (캐릭터 칸을 받을 수 없는 셰이더면 장면 칸의 자리로 옮긴 것)
	light_elements: [f32; 16],
	/// 옮기지 않은 빛 행렬.
	source_elements: [f32; 16],
	texel_size: f64,
	resolution: i32,
	light_angular_radius: f64,
	depth_range: f64,
	/// 장면 칸과 캐릭터 칸의 자리. (character_input 이 있을 때만 쓴다)
	regions: [[f64; 4]; 2],
	character_input: Option<SkinnedCharacterShadowInput>,
}

//==============================================================================
/// 받는 해 그림자의 캐릭터 칸. (원본 characterInput)
//==============================================================================
struct SkinnedCharacterShadowInput {
	light_elements: [f32; 16],
	bias: [f64; 4],
	filter_settings: [f64; 4],
	texel_size: f64,
	depth_range: f64,
}

//==============================================================================
/// 드로어블을 그리기 차례 값으로 늘어놓은 번호. (원본 sortDrawableList, 작은 값부터, 같은 값은 모델의 차례, 차례 값을 정한 재질이 없으면 모델의 차례 그대로)
//==============================================================================
fn sort_drawable_list(drawable_list: &[Drawable], read_default_render_queue: &dyn Fn(&Drawable) -> i32) -> Vec<usize> {
	let mut index_list: Vec<usize> = (0..drawable_list.len()).collect();
	if drawable_list.iter().any(|drawable| drawable.material.get_material_base().get_render_queue() >= 0) {
		index_list.sort_by_key(|drawable_index| {
			let drawable = &drawable_list[*drawable_index];
			let render_queue = drawable.material.get_material_base().get_render_queue();
			if render_queue >= 0 { render_queue } else { read_default_render_queue(drawable) }
		});
	}
	index_list
}

//==============================================================================
/// 재질이 정하지 않았을 때의 그리기 차례 값. (알파 컷아웃은 불투명한 것 뒤)
//==============================================================================
fn read_default_render_queue(drawable: &Drawable) -> i32 {
	if drawable.material.get_use_alpha_cutout() { SKINNED_RENDER_QUEUE_ALPHA_TEST } else { SKINNED_RENDER_QUEUE_OPAQUE }
}

//==============================================================================
/// 드로어블 삼각형 출력. (인덱스가 있으면 drawElements, 없으면 drawArrays, vertex_array 는 프로그램의 꼭짓점 꼴에 맞춘 것)
//==============================================================================
fn draw_drawable_triangles(gl: &GlContext, drawable: &Drawable, vertex_array: GlVertexArray) {
	unsafe {
		gl.set_device_vertex_input(Some(vertex_array));
		if drawable.is_indexed {
			crate::core::glstatecache::draw_elements(gl, glow::TRIANGLES, drawable.index_count as i32, drawable.index_component_type, drawable.index_byte_offset);
		}
		else {
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, drawable.vertex_count as i32);
		}
	}
}


impl ShaderProgramPrewarmSource for SkinnedModelRenderer {
	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 거르기 변형을 finish_budget 개까지 그 자리에서 짓고 뺀다)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		let mut budget = finish_budget;
		while budget > 0 && !unit_list.is_empty() {
			let unit = unit_list.remove(0);
			budget -= 1;
			if unit.material_id & COMMON_PREWARM_UNIT_BIT != 0 {
				let shadow_filter = SHADOW_FILTER_LIST[(unit.material_id & !COMMON_PREWARM_UNIT_BIT) as usize];
				if let Some(mut common_path) = self.borrow_common_path() {
					let CommonPath { renderer, prewarm_material, .. } = &mut *common_path;
					renderer.prepare_direct_body(Some(gl), prewarm_material, shadow_filter, self.lightmap_index);
				}
				continue;
			}
			self.read_filter_shader_program(gl, unit.material_id);
		}
		unit_list.is_empty()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::skinnedmodel::MORPH_TARGET_MAXIMUM;

	//==============================================================================
	/// 셰이더 소스의 배열 크기가 상수와 같은지. (원본 템플릿 ${MORPH_TARGET_MAXIMUM} 자리)
	//==============================================================================
	#[test]
	fn morph_glsl_matches_maximum() {
		let expected_declaration = format!("uniform vec4 morphWeights[{}];", MORPH_TARGET_MAXIMUM / 4);
		assert!(MORPH_GLSL.contains(&expected_declaration));
		for source in [SKINNED_VERTEXSHADER_SOURCE, crate::graphics3d::litshader::SKINNED_DEPTH_VERTEXSHADER_SOURCE, SKINNED_WIREFRAME_VERTEXSHADER_SOURCE] {
			assert!(source.starts_with("#version 300 es"));
			assert!(source.contains(MORPH_GLSL));
			assert!(source.contains(crate::graphics3d::jointblock::JOINT_BLOCK_GLSL));
		}
	}
}
