//==============================================================================
//! 3D 그리기 줄. (vanilla.js graphics3d/drawqueue3d.js 의 DrawQueue3D, 재질을 아는 줄, 옛 이름 ToonDrawQueue 는 같은 타입)
//! - 한 프레임에 그릴 모형을 담아 두었다가 ToonRenderer 로 차례를 맞춰 그린다.
//! - 차례: (그림자: 재질의 ShadowCaster 패스) → (앞머리 그림자의 머리카락 깊이 판) → (화면 공간 바깥선의 선의 판: 재질의 DepthNormals 패스) → 단계 BeforeOpaque → 불투명한 몸 → 앞머리 그림자 → AfterOpaque → 배경 하늘 → 재질 추가 패스(툰 바깥선 껍데기) → 화면 공간 바깥선 → AfterOutline
//!   스텐실(꼴의 stencil_state)에 기대는 그리기는 그리는 차례가 화면을 바꾸니 render_queue 로 차례를 정한다. 스텐실과 깊이 비교 값이 다른 것은 자동 인스턴싱으로 묶지 않는다.
//!   불투명한 것은 그리기 차례 값(꼴의 render_queue, 재질의 get_render_queue, 정하지 않았으면 불투명 2000, alpha_cutoff 를 준 알파 시험 2450), 셰이더, 재질, 모형, 바탕색 텍스처 차례로 그린다.
//!   그래서 알파 시험은 순 불투명한 것을 다 그린 뒤에 같은 열쇠 차례로 그린다. (유니티 렌더 큐 AlphaTest 2450 이 Geometry 2000 다음인 꼴)
//!   가짜 그림자(is_fake_shadow)는 비치는 것으로 다루고 그리기 차례 값이 2500 이라 비치는 것 가운데 먼저 그린다. 그림자를 드리우지 않고 선의 판에 들지 않는다.
//!   → 비치는 것(그리기 차례 값, 카메라에서 먼 것부터, 깊이는 쓰지 않음) → AfterTransparent.
//!   몸을 다 그린 뒤 재질 추가 패스를 패스마다 몰아 그려 프로그램을 덜 바꾸고, 비치는 것은 뒤의 것이 비쳐 보이게 맨 끝에 먼 것부터 섞는다.
//! - 재질 추가 패스: 재질의 셰이더가 내는 추가 패스(ShaderPass::Outline)를 불투명한 몸과 같은 묶음으로 그린다. 툰 바깥선 껍데기가 첫 쓰임이다. (꼴의 has_outline, 모형에 바깥선 껍데기가 있을 때)
//! - 비치는 것: 꼴의 alpha 나 tint_color 의 알파가 1 보다 작거나 blend_mode 가 Alpha 가 아닌 것. 바깥선도 함께(has_outline) 그린다.
//! - 묶음: 꼴의 group 이 같은 비치는 것은 한 덩어리로 가운데 깊이(담긴 것의 평균)로 정렬하고 담은 차례로 그린다.
//!   is_depth_prepassed 가 묶음 안에 하나라도 있으면 그 덩어리는 깊이만 먼저 그린 뒤 같은 깊이(LEQUAL)인 화소에만 색을 칠한다.
//!   여러 부품이 겹친 홀로그램이 두 겹으로 밝지 않고 한 덩어리로 비친다. 덩어리끼리는 먼 것부터라 서로 비친다.
//! - 화면 공간 바깥선: set_screen_outline(ScreenOutline) 을 주면 draw 가 몸 앞에 불투명한 것을 선의 판에 그리고, 바깥선 껍데기 뒤에 섞는다.
//!   번호는 꼴의 line_id (None 이면 담은 차례 + 1, 인스턴스는 ToonInstance 의 line_id, 인스턴스 버퍼는 꼴의 instanceLineId 칸이 먼저), 모형마다 has_screen_outline, has_crease_line 으로 끄고 켠다.
//!   선의 판에는 셰이더가 DepthNormals 패스(ShaderPass::DepthNormals)를 내는 불투명한 것만 그린다. (비치는 것과 후처리 뒤 그리기는 뺀다) 양면 재질의 뒷면과 알파 문턱으로 뚫린 구멍은 몸과 같다. 화면 사각형(ToonRenderer::set_screen_rect)이 있으면 그 사각형을 선의 판의 그리는 영역으로 쓴다.
//!   러스트 판은 바깥선을 &'a mut 로 빌려 RefCell 에 담는다. (draw(&self) 에서 고쳐 쓴다)
//! - 모서리 어둠: set_post_process(PostProcessStack) 를 주고 후처리에서 set_ambient_occlusion 을 켜면 선의 판 뒤, 몸 앞에 셈해 렌더러에 걸고 end_frame 뒤에 푼다. (바깥선이 없으면 선 없이 선의 판만 그린다)
//! - 깊이 림: 후처리에서 set_depth_rim 을 켜면 불투명한 몸과 하늘 뒤, 바깥선 앞에 그린다. 그리기마다의 세기는 꼴 depth_rim_strength(0 ~ 1, 기본 1)다. (선 번호에 거는 값이라 같은 line_id 를 나눠 쓰는 그리기는 세기도 나눠 쓴다)
//! - 표면 아래 흐림: 후처리에서 set_subsurface_scattering 을 켜면 피부 재질(SkinMaterial 의 피부 부위)의 확산 빛만 흐린다. 불투명한 몸 바로 뒤에 피부만 한 번 더 그려 셈한다. 받는 재질이 없으면 아무것도 하지 않는다.
//! - 화면 공간 반사: 후처리에서 set_screen_reflection 을 켜면 불투명한 몸과 하늘 뒤, 깊이 림 앞에 그린다. 그리기마다의 세기는 꼴 screen_reflection(0 ~ 1)이고, 주지 않으면(None) LitMaterial 은 금속과 거칠기로 정하고 그 밖은 0 이다. 반사하는 것이 없으면 아무것도 하지 않는다. (선 번호에 거는 것은 깊이 림과 같다)
//! - 앞머리 그림자: 머리카락에 꼴 is_hair_shadow_caster: true, 얼굴에 receives_hair_shadow: true 를 주면 머리카락이 얼굴에 드리우는 또렷한 그림자를 그린다. 품질 단계에 따라 화면 공간 길이나 메시 길로 그리고, 거리와 색과 길은 set_hair_shadow 로 바꾼다.
//! - 단계 콜백: add_pass(stage, callback) 의 callback(gl, renderer) 를 그 자리에서 부른다. 부른 뒤 렌더러가 프레임의 그리기 상태를 다시 건다.
//! - 후처리 뒤 그리기: 꼴에 is_drawn_after_post_process: true 를 준 모형은 장면(그림자, 선의 판, 모서리 어둠, 몸, 바깥선, 비치는 것)에서 빠지고,
//!   set_post_process 로 맡긴 PostProcessStack 의 end 에서 톤매핑, 블룸, 색 보정을 마친 화면 위, FXAA 앞에 그린다. (유니티 URP 의 AfterRenderingPostProcessing 에 Render Objects 로 거르는 꼴)
//!   차례: 단계 AfterPostProcess 콜백 → 불투명한 것(담은 차례) → 비치는 것(먼 것부터, 묶음과 깊이 먼저는 장면과 같다). 렌더러는 그동안 화면 색(set_hdr_output(false))을 내고 끝나면 되돌린다.
//!   씬 깊이로 깊이 시험을 해 장면에 가린다. 늘 위에 보이려면 단계 AfterPostProcess 에서 깊이를 비운다. 빛 셈은 장면과 같고 톤매핑만 거치지 않는다. 정한 색 그대로 내려면 빛을 받지 않는 부위(MeshBuilder::add_part 의 is_unlit)로 짓는다.
//!   후처리를 맡기지 않으면 같은 프레임의 맨 끝(AfterTransparent 뒤)에 그대로 그린다. (URP 도 후처리가 꺼져도 그 자리의 패스는 돈다)
//!   draw 는 그 프레임의 보기와 보기 투영 행렬을 복사해 두고 후처리에 자리를 넣는다. 그 사이 렌더러 통계(get_frame_statistics)는 후처리 뒤 그리기의 것으로 바뀐다.
//!   러스트 판은 후처리의 end 를 줄의 end_post_process(gl, renderer, 낼 프레임버퍼, 뷰포트) 로 부른다. 그 자리에서 렌더러와 담은 모형을 빌려 그리기 때문이다.
//!   (원본은 줄이 렌더러를 쥐고 후처리에 콜백을 넣어 postProcess.end 가 부른다. 러스트 판의 줄은 후처리를 &'a mut 로 빌려 줄이 사는 동안 후처리의 end 를 따로 부를 수 없다)
//! - 인스턴스 묶음(add_mesh_instanced)은 불투명이면 몸과 바깥선을 한 번에 그리고, 비치면 인스턴스 자리의 가운데로 한 덩어리로 정렬한다.
//!   인스턴스마다 걸러 그릴 때마다 올린다. (몸, 그림자, 선의 판이 같은 배열을 따로 올림) 오래 두는 것은 add_mesh_instance_buffer 로 한 번 올린 버퍼를 같이 쓴다.
//! - 인스턴스 버퍼(add_mesh_instance_buffer)는 유니티 Graphics.RenderMeshInstanced 와 GraphicsBuffer, 고도 MultiMesh 꼴이다. 버퍼 전체의 경계로 통째 거르고 다시 올리지 않는다.
//! - 그림자: draw_shadows(gl, renderer, shadow_map) 가 재질의 ShadowCaster 패스로 그림자 깊이를 그린다. draw 보다 먼저 부른다.
//!   드리우는 것은 불투명하고 꼴의 casts_shadow 가 true 이고 재질의 get_casts_shadow 가 true 이며 셰이더가 ShadowCaster 패스를 내는 것이다.
//!   점광과 스포트라이트 그림자는 draw_local_shadows(gl, renderer, shadow_atlas) 가 아틀라스의 칸마다 같은 것을 그린다. (렌더러에 set_local_shadows 로 건다)
//!   스킨 모형은 add_skinned_model 로 담는다. 이 줄에 담지 않는 모형(SkinnedModelRenderer, HumanSkinRenderer 로 그리는 SkinnedModel)은 add_shadow_caster 의 콜백에서 draw_depth 로 같은 판에 드리운다. 본 그리기는 add_pass 의 콜백에서 그 렌더러의 draw 를 부른다.
//!   그림자 판의 set_update_mode(ShadowUpdateMode) 를 따른다. 기본 OnChange 는 빛과 드리우개가 그대로면 다시 그리지 않고, 오래 그대로인 것은 구워 두고 움직이는 것만 덧그린다. (화면은 매 프레임 그린 것과 같다)
//!   판이 캐릭터 칸을 켰으면(ShadowMap::set_character_shadow_enabled) 꼴의 casts_character_shadow 를 켠 것을 캐릭터 칸에도 그린다. 칸마다 드리우개와 구운 판을 따로 견주어, 캐릭터만 움직이면 장면 칸은 다시 그리지 않는다.
//!   casts_shadow 와 casts_character_shadow 는 서로 상관없다. 캐릭터를 casts_shadow: false, casts_character_shadow: true 로 담으면 캐릭터 칸에만 드리운다. (receives_character_shadow 를 켠 그리기만 받는다)
//! - 사용: 매 프레임 clear() → add_mesh / add_mesh_instanced / add_mesh_instance_buffer / add_pass → (draw_shadows) → draw(gl, renderer, camera) 나 draw_with_matrices(gl, renderer, 보기 행렬, 투영 행렬) → (후처리를 맡겼으면 end_post_process)
//!   draw 는 renderer.begin_frame_with_camera 와 end_frame 을 스스로 부른다. draw_with_matrices 는 begin_frame_with_matrices 를 부른다. (직교 원 행렬 카메라)
//!   화면 사각형(ToonRenderer::set_screen_rect)은 그 전에 건다. clear 는 담은 모형과 단계 콜백을 모두 비운다. (화면 공간 바깥선은 그대로 둔다)
//! - 원본은 담은 것을 객체 참조로 든다. 러스트 판은 모형과 인스턴스 목록, 단계 콜백을 빌려 담으므로 줄이 그 수명 'a 를 갖는다. (프레임마다 새로 짓거나 clear 뒤 다시 담는다)
//!   단계 콜백은 FnMut 이라 RefCell 에 담아 draw(&self) 에서 부른다.
//==============================================================================
use crate::core::glcontext::GlContext;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;


use crate::base::matrix4::Matrix4;
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::gldevice::HandleTable;
use crate::core::qualitysettings::FrontHairShadowPath;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::hairshadow::{read_hair_shadow_settings, read_hair_shadow_shift, HairShadowSettings, HAIR_SHADOW_STENCIL_BIT};
use crate::graphics3d::shadowmap::{ShadowAtlas, ShadowCache, ShadowCasterRecord, ShadowMap, ShadowRenderTarget, ShadowUpdateMode};
use crate::graphics3d::renderer3d::{apply_engine_frame_time, is_mirrored_mesh, read_relative_view, Renderer3D};
use crate::graphics3d::meshshaders::REFLECTION_SHARE_KEYWORD;
use crate::graphics3d::screenreflection::{read_draw_reflector, ScreenReflector};
use crate::graphics3d::shader::{Shader, ShaderPass};
use crate::graphics3d::probecapture::ProbeCaptureView;
use crate::graphics3d::materialbase::read_render_queue_value;
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::skinnedmodelmesh::{read_skinned_draw_options, DrawableOptions3D};
use crate::graphics3d::stencilstate::CompareFunction;
use crate::graphics3d::toon::toonlightset::ToonLightSet;
use crate::graphics3d::toon::toonrenderer::{apply_dissolve_feature_bits, resolve_shadow_only_options, is_ambient_occlusion_color_used, is_same_batch_state, is_transparent_draw, read_dissolve_amount, read_draw_alpha_cutoff, read_draw_cull_mode, read_draw_depth_compare, read_draw_render_queue, FakeShadowProgramRequest, HairShadowDraw, HairShadowDrawKind, FAKE_SHADOW_VARIANT_HAIR, read_outline_feature_mask, read_draw_base_color_texture, read_draw_material_base, read_draw_material_id, read_toon_shader, MeshProgramRequest, read_active_morph_weights, read_instance_buffer_sphere, read_lod_fade, ToonDrawOptions, ToonInstance, ToonInstanceBuffer, ToonMesh, ToonProgramRequest, ToonProgramRequests, ToonRenderer, DRAW_PART_BODY, DRAW_PART_OUTLINE, DRAW_PART_ALL};
use crate::graphics3d::toon::toonuvmotion::{read_uv_motion, ToonUvMotion, UV_MOTION_FLOAT_COUNT};
use crate::graphics3d::toon::toondissolve::{is_dissolvable_material, ToonDissolve, DISSOLVE_SHAPE_FLOAT_COUNT};
use crate::graphics3d::screenoutline::{read_line_surface_variant, read_reflector_textures, LineDrawOptions, ScreenOutline, LINE_VARIANT_ALPHA_TEST, LINE_VARIANT_DISSOLVE, LINE_VARIANT_MATERIAL, LINE_VARIANT_MORPH, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
use crate::graphics3d::postprocessstack::PostProcessStack;
use crate::graphics3d::toon::toonview3d::ToonViewOutput;
use crate::graphics3d::GlFramebuffer;

//==============================================================================
/// 그리기 줄의 단계. (add_pass 의 콜백을 부를 자리, 옛 이름 ToonDrawStage 는 같은 타입)
/// - BeforeOpaque: 불투명한 몸 앞. (평면 거울에 비친 모습)
/// - AfterOpaque: 불투명한 몸 뒤, 배경 하늘(LightEnvironment::set_sky_visible)과 재질 추가 패스(툰 바깥선 껍데기) 앞.
/// - AfterOutline: 재질 추가 패스(툰 바깥선 껍데기)와 화면 공간 바깥선 뒤, 비치는 것 앞.
/// - AfterTransparent: 비치는 것 뒤. (효과)
/// - AfterPostProcess: 후처리(톤매핑, 블룸, 색 보정) 뒤, FXAA 앞. (set_post_process 로 맡긴 PostProcessStack 의 end 에서, end_post_process 가 부른다, 화면 색, 씬 깊이)
///   꼴의 is_drawn_after_post_process 로 보낸 모형보다 먼저 부른다. 여기서 깊이를 비우면 그 모형들이 장면에 가리지 않고 늘 위에 보인다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawStage3D {
	/// 불투명한 몸 앞. (평면 거울에 비친 모습, 하늘)
	BeforeOpaque,
	/// 불투명한 몸 뒤, 재질 추가 패스 앞.
	AfterOpaque,
	/// 재질 추가 패스와 화면 공간 바깥선 뒤, 비치는 것 앞.
	AfterOutline,
	/// 비치는 것 뒤. (효과)
	AfterTransparent,
	/// 후처리(톤매핑, 블룸, 색 보정) 뒤, FXAA 앞.
	AfterPostProcess,
}

//==============================================================================
/// 단계 콜백. (gl, 렌더러, 옛 이름 ToonPassCallback 은 같은 타입)
//==============================================================================
pub type DrawPassCallback3D<'a> = Box<dyn FnMut(&GlContext, &mut ToonRenderer) + 'a>;

//==============================================================================
/// 줄 밖 드리우개를 드리울 판. (DrawQueue3D::add_shadow_caster 의 꼴, 그리기 꼴의 casts_shadow, casts_character_shadow 와 같은 뜻과 처음 값)
///
/// # 예제
/// 캐릭터 그림자 칸에만 드리우기
/// ```rust
/// use vanilla::ShadowCasterOptions;
///
/// let options = ShadowCasterOptions { casts_shadow: false, casts_character_shadow: true };
/// assert!(ShadowCasterOptions::default().casts_shadow && !ShadowCasterOptions::default().casts_character_shadow);
/// assert_ne!(options, ShadowCasterOptions::default());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowCasterOptions {
	/// 해의 장면 칸과 점광 아틀라스에 드리울지. (기본 true)
	pub casts_shadow: bool,
	/// 캐릭터 그림자 칸에 드리울지. (기본 false)
	pub casts_character_shadow: bool,
}

impl Default for ShadowCasterOptions {
	//==============================================================================
	/// 기본값. (장면 칸과 점광 아틀라스에만)
	//==============================================================================
	fn default() -> Self {
		ShadowCasterOptions { casts_shadow: true, casts_character_shadow: false }
	}
}

//==============================================================================
/// 줄 밖 드리우개의 콜백. (gl, 렌더러, 그 칸의 빛 보기와 투영 행렬 칸)
//==============================================================================
pub type ShadowCasterCallback3D<'a> = Box<dyn FnMut(&GlContext, &mut ToonRenderer, &[f32; 16]) + 'a>;

//==============================================================================
/// 담은 것 하나.
//==============================================================================
struct DrawItem3D<'a> {
	mesh: &'a ToonMesh,
	model_matrix: Matrix4,
	instance_list: Option<&'a [ToonInstance]>,
	/// 영구 인스턴스 버퍼. (add_mesh_instance_buffer 로 담은 것만 Some, 그릴 수는 instance_count)
	instance_buffer: Option<&'a ToonInstanceBuffer>,
	instance_count: usize,
	options: ToonDrawOptions<'a>,
	is_transparent: bool,
	depth_position: [f64; 3],
	/// 재질 블록의 자리와 번호. (원본 materialBlock, 보통 모형 하나씩인 불투명한 것만, 없으면 번호가 0, 번호는 정렬과 자동 인스턴싱의 열쇠, 처음 정렬할 때 렌더러에서 읽는다)
	material_block: Cell<(usize, u64)>,
	/// 감기. (원본 mirrorSign, 0 이나 1)
	mirror_sign: Cell<u8>,
	/// 이번 프레임의 화면 공간 반사 꼴. (원본 reflector 와 isReflectionShare, read_reflectors 가 적는다, 반사하지 않으면 None)
	reflector: Cell<Option<ScreenReflector>>,
}

//==============================================================================
impl DrawItem3D<'_> {
	//==============================================================================
	/// 인스턴스로 담은 것인지. (인스턴스 목록이거나 인스턴스 버퍼, 자동 인스턴싱으로 묶지 않는다)
	//==============================================================================
	fn is_instanced(&self) -> bool {
		self.instance_list.is_some() || self.instance_buffer.is_some()
	}
}

/// 선의 판 묶음의 열쇠. (모형의 자리, 선 꼴, 뒤집음, 번호 범위, 월드 옮김, 면 버리기, 알파 시험)
type LineGroupKey = ((usize, Option<usize>), u8, bool, usize, usize, Option<[u64; 3]>, u8, Option<LineAlphaTestKey>);
/// 알파 시험의 열쇠. (재질 번호, 바탕 텍스처, 문턱과 불투명도와 틴트 알파와 텍스처 좌표 옮김과 상자 투영 배의 비트, 원본은 재질 블록이 같은지로 가른다)
type LineAlphaTestKey = (u32, Option<GlTexture>, [u64; 8]);

//==============================================================================
/// 선의 판 묶음의 알파 시험과 재질 텍스처 열쇠 읽기. (둘 다 쓰지 않으면 None 이라 묶기가 갈리지 않는다)
/// - `is_material_drawn`: 재질 판을 같이 그리는 프레임인지.
//==============================================================================
fn read_line_alpha_test_key(options: &ToonDrawOptions, is_material_drawn: bool) -> Option<LineAlphaTestKey> {
	if read_line_surface_variant(read_draw_cull_mode(options), options.mesh_material, options.alpha_cutoff, read_uv_motion(options).is_some(), options.screen_reflection, is_material_drawn) & (LINE_VARIANT_ALPHA_TEST | LINE_VARIANT_MATERIAL) == 0 {
		return None;
	}
	let material_id = options.mesh_material.map_or(0, |mesh_material| mesh_material.get_material_base().get_id());
	let uv_transform = options.uv_transform;
	let values = [options.alpha_cutoff, options.alpha, options.tint_color[3], uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3], options.box_projection_scale];
	Some((material_id, read_draw_base_color_texture(options), values.map(f64::to_bits)))
}

//==============================================================================
/// 선의 판 묶음 하나. (같은 모형과 선 꼴, 첫 담은 것의 자리와 행렬 목록에서의 자리들)
//==============================================================================
struct LineGroup {
	item_index: usize,
	/// 감기를 뒤집는 묶음인지. (뒤집는 것은 뒤집는 것끼리만 묶는다)
	is_mirrored: bool,
	position_list: Vec<usize>,
}

//==============================================================================
/// 선의 판 자동 인스턴싱의 모은 것. (원본 #lineMatrices, #lineIds, #lineGroupPool, #lineBatchSlotCount)
//==============================================================================
#[derive(Default)]
struct LineBatch {
	matrix_list: Vec<Matrix4>,
	id_list: Vec<u32>,
	group_list: Vec<LineGroup>,
	group_table: HashMap<LineGroupKey, usize>,
	/// 이 프레임 선의 판에서 지금까지 쓴 묶음 자리 수. (프레임마다 같은 차례로 자리를 준다)
	slot_count: usize,
	/// 이 프레임에 재질 판을 같이 그리는지.
	is_material_drawn: bool,
}

//==============================================================================
/// 비치는 것의 한 덩어리. (묶음이거나 하나, 깊이 합과 담은 차례)
//==============================================================================
struct TransparentEntry3D {
	depth_sum: f64,
	item_index_list: Vec<usize>,
	is_depth_prepassed: bool,
	/// 덩어리의 그리기 차례 값. (담긴 것 가운데 가장 작은 값, 원본 entry.renderQueue)
	render_queue: i32,
}

//==============================================================================
/// 이번 프레임에 그릴 앞머리 그림자. (원본 #hairShadowFrame, prepare_hair_shadow 가 짓는다, 값의 뜻은 HairShadowDraw)
//==============================================================================
#[derive(Clone, Copy)]
struct HairShadowFrame {
	path: FrontHairShadowPath,
	color: [f64; 3],
	rect: [f64; 4],
	offset: [f64; 2],
	softness: f64,
	clip_shift: [f64; 2],
}

//==============================================================================
/// 3D 그리기 줄. (머리말 참고, 옛 이름 ToonDrawQueue 는 같은 타입)
///
/// # 예제
/// 모형마다 바깥선 꼴 정하기
/// ```rust,no_run
/// use vanilla::{create_box_geometry, create_faceted_chunk_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, DrawQueue3D, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
///
/// fn draw_scene(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut floor_builder = MeshBuilder::new();
/// 	floor_builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#708090", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// 	let floor_mesh = renderer.create_mesh(gl, &floor_builder.read_arrays()).ok_or("floor mesh")?;
/// 	let mut gem_builder = MeshBuilder::new();
/// 	gem_builder.add_part(&create_faceted_chunk_geometry(0.5, &[1.0, 0.9, 1.1], [1.0, 1.0, 1.0]), &Matrix4::create_translation(0.0, 0.5, 0.0), "#a0c0ff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// 	let gem_mesh = renderer.create_mesh(gl, &gem_builder.read_arrays()).ok_or("gem mesh")?;
/// 	let mut camera = Camera3D::new();
/// 	camera.set_perspective(0.8, 0.1, 100.0);
/// 	camera.look_at(Vector3::create(0.0, 2.0, 4.0), Vector3::create(0.0, 0.4, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let mut screen_outline = ScreenOutline::new(gl)?;
/// 	let mut queue = DrawQueue3D::new();
/// 	queue.set_screen_outline(Some(&mut screen_outline));
/// 	queue.add_mesh(&floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(1), has_screen_outline: false, ..ToonDrawOptions::default() });
/// 	queue.add_mesh(&gem_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(2), has_crease_line: false, ..ToonDrawOptions::default() });
/// 	queue.draw(gl, &mut renderer, &camera);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Default)]
pub struct DrawQueue3D<'a> {
	item_list: Vec<DrawItem3D<'a>>,
	pass_list: RefCell<Vec<(DrawStage3D, DrawPassCallback3D<'a>)>>,
	/// 줄 밖 드리우개. (add_shadow_caster)
	outer_caster_list: RefCell<Vec<(ShadowCasterOptions, ShadowCasterCallback3D<'a>)>>,
	screen_outline: RefCell<Option<&'a mut ScreenOutline>>,
	/// 툰 후처리. (모서리 어둠을 몸 앞에 셈한다, 없으면 None)
	post_process: RefCell<Option<&'a mut PostProcessStack>>,
	/// 정렬한 불투명한 것의 차례. (원본 opaqueItemList, 담거나 비우면 None, 처음 그릴 때 만든다)
	opaque_index_list: RefCell<Option<Vec<usize>>>,
	/// 자동 인스턴싱으로 묶은 행렬. (원본 #batchMatrices, 프레임마다 다시 쓴다)
	batch_matrix_list: RefCell<Vec<Matrix4>>,
	/// 후처리 뒤 그리기로 보낸 담은 것 수. (원본 #afterPostProcessItemCount, 꼴의 is_drawn_after_post_process)
	after_post_process_item_count: usize,
	/// 단계 AfterPostProcess 콜백이 있는지. (원본 #hasAfterPostProcessPass)
	has_after_post_process_pass: bool,
	/// 그 프레임의 보기 행렬과 보기 투영 행렬 사본. (원본 #afterPostProcessViewMatrix, #afterPostProcessViewProjectionMatrix, 비치는 것의 깊이와 씬과 같은 깊이를 내는 같은 행렬)
	after_post_process_matrices: Cell<(Matrix4, Matrix4)>,
	/// 그 프레임의 렌더 원점. (원본 #afterPostProcessRenderOrigin, 카메라 상대가 아니면 None)
	after_post_process_render_origin: Cell<Option<[f64; 3]>>,
	/// 깊이 림을 그릴 프레임의 선의 판 보기 행렬과 투영 행렬. (원본 #depthRimViewMatrix, #depthRimProjectionMatrix, prepare_depth_rim 이 넣고, 그린 뒤 None)
	depth_rim_matrices: Cell<Option<(Matrix4, Matrix4)>>,
	/// 이번 프레임에 세기를 건 선 번호와 걸기 전 세기. (원본 #depthRimLineStrengths, 그린 뒤 되돌린다)
	depth_rim_line_strengths: RefCell<Vec<(u32, f64)>>,
	/// 표면 아래 흐림을 그릴 프레임의 투영 행렬. (원본 #subsurfaceProjectionMatrix, draw_line_ids 가 넣고, 단계 그리기가 쓴 뒤 None)
	subsurface_projection_matrix: Cell<Option<Matrix4>>,
	/// 화면 공간 반사를 그릴 프레임의 선의 판 보기 행렬과 투영 행렬. (원본 #screenReflectionViewMatrix, #screenReflectionProjectionMatrix, prepare_screen_reflection 이 넣고, 그린 뒤 None)
	screen_reflection_matrices: Cell<Option<(Matrix4, Matrix4)>>,
	/// 담은 것 가운데 반사하는 것이 있는지. (원본 #isReflectorFound, read_reflectors 가 본다)
	is_reflector_found: Cell<bool>,
	/// 그 가운데 재질의 텍스처를 따라 반사하는 것이 있는지. (원본 #isReflectorTextureFound, 선의 판이 재질 판을 같이 그린다)
	is_reflector_texture_found: Cell<bool>,
	/// 담은 것 가운데 환경 반사의 몫을 알파에 적는 것이 있는지. (원본 #isReflectionShareFound)
	is_reflection_share_found: Cell<bool>,
	/// 앞머리 그림자 설정. (원본 #hairShadow, 다듬은 값)
	hair_shadow: HairShadowSettings,
	/// 담은 것 가운데 앞머리 그림자를 드리우는 것과 받는 것이 있는지. (원본 #isHairShadowFound, 담을 때 본다)
	is_hair_caster_found: bool,
	is_hair_receiver_found: bool,
	/// 이번 프레임에 그릴 앞머리 그림자. (원본 #hairShadowFrame, prepare_hair_shadow 가 넣고, 그린 뒤 None)
	hair_shadow_frame: Cell<Option<HairShadowFrame>>,
	/// 머리카락 깊이 판에 그릴 것의 자리. (원본 #hairCasterList, 다시 쓴다)
	hair_caster_index_list: RefCell<Vec<usize>>,
}

//==============================================================================
/// 정렬 번호의 표.
//==============================================================================
#[derive(Default)]
struct SortIdTable {
	next_sort_id: u64,
	shader_table: HandleTable<u32, u64>,
	material_table: HandleTable<u32, u64>,
	mesh_table: HandleTable<usize, u64>,
	texture_table: HandleTable<GlTexture, u64>,
}

thread_local! {
	/// 정렬 번호. (원본 sortIdTable, 처음 본 차례로 1 부터, 셰이더와 재질은 번호, 모형은 주소, 텍스처는 GL 이름이 키)
	static SORT_ID_TABLE: RefCell<SortIdTable> = RefCell::new(SortIdTable { next_sort_id: 1, ..SortIdTable::default() });
}

//==============================================================================
/// 정렬 번호 다섯 읽기. (원본 readSortId, 셰이더, 재질, 모형, 바탕색 텍스처, 재질 블록, 없으면 0)
/// - 재질 블록은 렌더러가 지은 차례로 준 번호를 그대로 쓴다. 값이 바뀔 때마다 새 번호라, 표에 담으면 색이 움직이는 재질마다 프레임마다 늘어난다. (원본은 WeakMap 이라 저절로 지워진다)
//==============================================================================
fn read_sort_ids(shader: &Shader, item: &DrawItem3D) -> (u64, u64, u64, u64, u64) {
	SORT_ID_TABLE.with(|sort_id_table| {
		let mut sort_id_table = sort_id_table.borrow_mut();
		let SortIdTable { next_sort_id, shader_table, material_table, mesh_table, texture_table } = &mut *sort_id_table;
		let mut create_sort_id = || {
			*next_sort_id += 1;
			*next_sort_id - 1
		};
		let shader_id = *shader_table.entry(shader.get_id()).or_insert_with(&mut create_sort_id);
		let material_id = read_draw_material_id(&item.options).map_or(0, |material_id| *material_table.entry(material_id).or_insert_with(&mut create_sort_id));
		let mesh_id = *mesh_table.entry(item.mesh as *const ToonMesh as usize).or_insert_with(&mut create_sort_id);
		let texture_id = read_draw_base_color_texture(&item.options).map_or(0, |texture| *texture_table.entry(texture).or_insert_with(&mut create_sort_id));
		(shader_id, material_id, mesh_id, texture_id, item.material_block.get().1)
	})
}

//==============================================================================
/// 재질이 그리기 차례 값을 정하지 않았을 때의 값. (원본 RENDER_QUEUE_OPAQUE, RENDER_QUEUE_ALPHA_TEST, RENDER_QUEUE_TRANSPARENT, 유니티 렌더 큐 Geometry, AlphaTest, Transparent)
//==============================================================================
const RENDER_QUEUE_OPAQUE: i32 = 2000;
const RENDER_QUEUE_ALPHA_TEST: i32 = 2450;
/// 가짜 그림자. (원본 RENDER_QUEUE_FAKE_SHADOW, 불투명한 것 뒤, 비치는 것 앞, 유니티 렌더 큐 GeometryLast)
const RENDER_QUEUE_FAKE_SHADOW: i32 = 2500;
const RENDER_QUEUE_TRANSPARENT: i32 = 3000;

//==============================================================================
/// 재질 추가 패스. (원본 MATERIAL_EXTRA_PASS_LIST, 불투명한 몸을 다 그리고 단계 AfterOpaque 뒤에 이 차례로 패스마다 몸과 같은 묶음을 그린다, 유니티 URP 가 LightMode 패스마다 그리는 꼴, 툰 바깥선 껍데기가 첫 쓰임)
//==============================================================================
const MATERIAL_EXTRA_PASS_LIST: [ShaderPass; 1] = [ShaderPass::Outline];

//==============================================================================
/// 그리기 하나의 그리기 차례 값 읽기. (원본 readItemRenderQueue, 그리기 꼴이 정한 값, 없으면 재질이 정한 값, 그것도 없으면 그리기 꼴의 갈래로)
/// - 그리기 꼴의 render_queue 와 재질의 set_render_queue 로 정한 값(0 ~ 5000)이 먼저다. 둘 다 정하지 않았으면(-1) 비치는 것 3000, 알파 시험이나 디졸브 2450, 불투명한 것 2000 이다.
/// - 가짜 그림자(is_fake_shadow)는 그리기 꼴이 정한 값, 없으면 2500 이다. (재질의 값은 그 재질로 그리는 몸의 것이라 보지 않는다)
/// - 불투명한 것과 비치는 것을 가르는 것은 그대로 그리기 꼴이다. (값은 각 목록 안의 차례만 정한다, 불투명한 것은 값, 셰이더, 재질, 모형, 텍스처 차례, 비치는 것은 값 다음에 먼 것부터)
//==============================================================================
fn read_item_render_queue(item: &DrawItem3D) -> i32 {
	read_options_render_queue(&item.options, item.is_transparent)
}

//==============================================================================
/// 그리기 꼴의 그리기 차례 값 읽기. (read_item_render_queue 의 셈, ToonRenderer::draw_skinned_model 이 드로어블의 차례를 맞출 때도 쓴다)
//==============================================================================
pub(crate) fn read_options_render_queue(options: &ToonDrawOptions, is_transparent: bool) -> i32 {
	if options.is_fake_shadow {
		let render_queue = read_render_queue_value(options.render_queue);
		return if render_queue >= 0 { render_queue } else { RENDER_QUEUE_FAKE_SHADOW };
	}
	let render_queue = read_draw_render_queue(options);
	if render_queue >= 0 {
		return render_queue;
	}
	if is_transparent {
		return RENDER_QUEUE_TRANSPARENT;
	}
	// 몸에 버리기 문이 있는 것. (꼴의 alpha_cutoff 가 0 보다 크거나 디졸브를 켠 것)
	if read_draw_alpha_cutoff(options) > 0.0 || read_dissolve_amount(options) > 0.0 {
		RENDER_QUEUE_ALPHA_TEST
	}
	else {
		RENDER_QUEUE_OPAQUE
	}
}

//==============================================================================
/// 그리기 하나가 쓰는 셰이더 읽기. (원본 readItemShader, 셰이더를 든 재질이면 재질의 것, 아니면 툰 셰이더 "vanilla/toon")
//==============================================================================
fn read_item_shader(options: &ToonDrawOptions) -> Rc<Shader> {
	match options.mesh_material {
		Some(mesh_material) => {
			mesh_material.get_shader()
		}
		None => {
			read_toon_shader()
		}
	}
}

//==============================================================================
/// 재질의 ShadowCaster 패스로 그림자를 드리우는지. (원본 resolveItems 의 castsShadow)
/// - 꼴의 casts_shadow 가 true 이고 재질의 get_casts_shadow 가 true 이며 셰이더가 ShadowCaster 패스를 내는 것. (불투명한지는 부르는 쪽이 본다) 가짜 그림자는 드리우지 않는다.
//==============================================================================
fn is_shadow_caster(item: &DrawItem3D) -> bool {
	item.options.casts_shadow && is_shadow_pass_available(item)
}

//==============================================================================
/// 해 그림자 판의 캐릭터 칸에 드리우는지. (원본 resolveItems 의 castsCharacterShadow, 꼴의 casts_character_shadow 가 true 인 것)
//==============================================================================
fn is_character_shadow_caster(item: &DrawItem3D) -> bool {
	item.options.casts_character_shadow && is_shadow_pass_available(item)
}

//==============================================================================
/// 앞머리 그림자를 드리우는 것인지. (원본 resolveItems 의 castsHairShadow, 꼴의 is_hair_shadow_caster 를 켠 불투명한 것, 후처리 뒤 그리기는 아님)
//==============================================================================
fn is_hair_shadow_caster(item: &DrawItem3D) -> bool {
	!item.options.is_shadow_only && item.options.is_hair_shadow_caster && !item.is_transparent && !item.options.is_drawn_after_post_process
}

//==============================================================================
/// 앞머리 그림자를 받는 것인지. (원본 resolveItems 의 receivesHairShadow, 꼴의 receives_hair_shadow 를 켠 불투명한 것, 몸이 화면에 그려지는 것)
//==============================================================================
fn is_hair_shadow_receiver(item: &DrawItem3D) -> bool {
	item.options.receives_hair_shadow && !item.is_transparent && !item.options.is_drawn_after_post_process && item.options.is_body_drawn && !read_draw_depth_compare(&item.options).is_hidden_depth_compare()
}

//==============================================================================
/// 재질과 셰이더가 그림자 깊이를 그릴 수 있는지. (재질의 get_casts_shadow 가 true 이고 셰이더가 ShadowCaster 패스를 내는 것, 가짜 그림자는 아님)
//==============================================================================
fn is_shadow_pass_available(item: &DrawItem3D) -> bool {
	!item.options.is_fake_shadow && read_draw_material_base(&item.options).is_none_or(|material_base| material_base.get_casts_shadow()) && read_item_shader(&item.options).has_pass(ShaderPass::ShadowCaster)
}

//==============================================================================
/// 재질의 DepthNormals 패스로 선의 판(깊이와 노멀 판)에 그리는지. (원본 resolveItems 의 drawsDepthNormals)
/// - 불투명하고 후처리 뒤 그리기가 아니며 셰이더가 DepthNormals 패스를 내는 것. (툰이 아닌 셰이더도 그 패스를 내면 그린다)
/// - 가려진 자리만 그리는 깊이 비교를 준 것은 뺀다. (선의 판은 LEQUAL 이라 화면에 없는 자리에 선이 생긴다)
//==============================================================================
fn is_depth_normals_drawn(item: &DrawItem3D) -> bool {
	is_depth_normals_drawn_with_shader(&read_item_shader(&item.options), item)
}

//==============================================================================
/// 표면 아래 흐림을 받는 그리기인지. (원본 resolveItems 의 isSubsurfaceScattered, 불투명한 몸이고 셰이더가 Subsurface 패스를 내는 재질)
//==============================================================================
fn is_subsurface_scattered(item: &DrawItem3D) -> bool {
	!item.is_transparent && !item.options.is_drawn_after_post_process && item.options.is_body_drawn && item.options.mesh_material.is_some_and(|mesh_material| mesh_material.is_subsurface_scattered() && mesh_material.get_shader().has_pass(ShaderPass::Subsurface))
}

//==============================================================================
/// 화면 공간 반사가 바꿀 몫을 알파에 적는 그리기인지. (원본 isReflectionShare)
//==============================================================================
fn is_reflection_share(item: &DrawItem3D) -> bool {
	item.reflector.get().is_some_and(|reflector| reflector.is_exchanged)
}

//==============================================================================
/// 그 셰이더로 선의 판에 그리는지. (is_depth_normals_drawn 의 셈, 렌더러 없이 셰이더를 받는 길)
//==============================================================================
fn is_depth_normals_drawn_with_shader(shader: &Shader, item: &DrawItem3D) -> bool {
	!item.options.is_shadow_only && !item.is_transparent && !item.options.is_drawn_after_post_process && shader.has_pass(ShaderPass::DepthNormals) && !read_draw_depth_compare(&item.options).is_hidden_depth_compare()
}

//==============================================================================
/// 그림자 캐시에서 드리우개를 움직이지 않는 것으로 굽기까지 그대로여야 하는 프레임 수. (원본 SHADOW_STATIC_FRAME_COUNT, 자주 섰다 움직이는 것이 구운 판을 자꾸 다시 굽지 않게)
//==============================================================================
const SHADOW_STATIC_FRAME_COUNT: u32 = 30;

//==============================================================================
/// 드리우개 기록 쓰기. (원본 writeCasterRecord, 그림자 깊이에 닿는 값을 기록과 견주고 새 값으로 바꾼다, 다르면 true)
/// - 모형, 재질, 모형 행렬이나 인스턴스 행렬, 관절 행렬, 모프 가중치, 번호 버퍼의 범위, 화면 밖 거르기, 뒤집기, LOD 교차 페이드 값, 디졸브의 녹는 자리를 정하는 값. (틴트, 색, 바깥선 같은 것은 깊이에 닿지 않는다)
/// - 원본은 모형과 재질을 참조로 견준다. 러스트 판은 모형 번호와 재질 번호로 견준다. (지우고 다시 지은 것이 같은 주소에 와도 다르게 본다)
/// - 인스턴스 버퍼로 담은 것(add_mesh_instance_buffer)은 행렬 대신 그릴 수 하나를 값으로 두고, 버퍼 번호와 고친 횟수(generation)를 기록과 견준다. (원본 writeCasterRecord)
/// - 알파 시험 드리우개(alpha_cutoff > 0)는 재질 블록(불투명도, alpha_cutoff, UV)과 바탕 텍스처, 인스턴스 틴트 알파도 그림자 모양이라 견준다. (alpha_test_block 이 0 이면 보지 않는다)
//==============================================================================
fn write_caster_record(record: &mut ShadowCasterRecord, item: &DrawItem3D, alpha_test_block: u64) -> bool {
	let options = &item.options;
	let instance_buffer = item.instance_buffer.map(|instance_buffer| (instance_buffer.get_id(), instance_buffer.get_generation()));
	let matrix_count = if item.instance_buffer.is_some() { 0 } else { item.instance_list.map_or(1, |instance_list| instance_list.len()) };
	let joint_count = options.joint_matrices.map_or(0, |joint_matrices| joint_matrices.len());
	let morph_weights = read_active_morph_weights(item.mesh, options.morph_weights);
	let alpha_test_texture = if alpha_test_block != 0 { read_draw_base_color_texture(options) } else { None };
	let tint_count = if alpha_test_block != 0 && item.instance_list.is_some() { matrix_count } else { 0 };
	// 디졸브를 켠 드리우개는 녹은 자리가 그림자 모양이다. (모드, 진행, 부드러움, 원점, 방향, 잡음, 마스크의 텍스처 좌표 옮김, 마스크 텍스처)
	let dissolve = ToonDissolve::from_draw_options(options);
	let is_dissolved = dissolve.read_amount() > 0.0;
	let dissolve_texture = if is_dissolved { dissolve.read_mask_texture() } else { None };
	// 알파 시험 드리우개의 텍스처 좌표 움직임도 그림자 모양이다. (돌림, 중심, 축, 마스크 텍스처, 옮김은 재질 블록에 있다)
	let uv_motion = if alpha_test_block != 0 { read_uv_motion(options) } else { None };
	let uv_motion_texture = uv_motion.and_then(|uv_motion| uv_motion.mask_texture);
	let value_count = if uv_motion.is_some() { UV_MOTION_FLOAT_COUNT } else { 0 } + matrix_count * 16 + tint_count + item.instance_buffer.is_some() as usize + joint_count + 2 + morph_weights.map_or(0, |morph_weights| morph_weights.len()) + if is_dissolved { DISSOLVE_SHAPE_FLOAT_COUNT } else { 0 };
	let mesh_id = Some(item.mesh.get_mesh_id());
	let material_id = read_draw_material_id(options);
	let mirrored_value = match options.is_mirrored {
		None => {
			-1
		}
		Some(true) => {
			1
		}
		Some(false) => {
			0
		}
	};
	let header = [matrix_count as i64, options.index_start as i64, options.index_count as i64, options.is_culled as i64, mirrored_value, options.joint_matrices.map_or(-1, |joint_matrices| joint_matrices.len() as i64), read_draw_cull_mode(options) as i64];
	let mut is_changed = record.mesh_id != mesh_id || record.material_id != material_id || record.header != header || record.instance_buffer != instance_buffer || record.alpha_test_block != alpha_test_block || record.alpha_test_texture != alpha_test_texture || record.dissolve_texture != dissolve_texture || record.uv_motion_texture != uv_motion_texture;
	record.instance_buffer = instance_buffer;
	record.alpha_test_block = alpha_test_block;
	record.alpha_test_texture = alpha_test_texture;
	record.dissolve_texture = dissolve_texture;
	record.uv_motion_texture = uv_motion_texture;
	record.mesh_id = mesh_id;
	record.material_id = material_id;
	record.header = header;
	if record.values.len() != value_count {
		record.values = vec![0.0; value_count];
		is_changed = true;
	}
	let mut value_index = 0;
	let mut write = |value: f32| {
		// 값으로 견준다. (원본 !== 와 같이 NaN 은 늘 다르고, 0 과 -0 은 같다)
		if record.values[value_index] != value || value.is_nan() {
			record.values[value_index] = value;
			is_changed = true;
		}
		value_index += 1;
	};
	if item.instance_buffer.is_some() {
		write(item.instance_count as f32);
	}
	match item.instance_list {
		_ if item.instance_buffer.is_some() => {}
		Some(instance_list) => {
			for instance in instance_list {
				for &element in instance.model_matrix.elements.iter() {
					write(element);
				}
			}
			for instance in instance_list.iter().take(tint_count) {
				write(instance.tint_color[3] as f32);
			}
		}
		None => {
			for &element in item.model_matrix.elements.iter() {
				write(element);
			}
		}
	}
	if let Some(joint_matrices) = options.joint_matrices {
		for &joint_value in joint_matrices {
			write(joint_value);
		}
	}
	// 모프 가중치. (모프를 쓰지 않으면 -1 하나, 쓰면 수와 값, read_active_morph_weights)
	write(morph_weights.map_or(-1.0, |morph_weights| morph_weights.len() as f32));
	if let Some(morph_weights) = morph_weights {
		for &morph_weight in morph_weights {
			write(morph_weight);
		}
	}
	// LOD 교차 페이드 값. (디더가 그림자 깊이의 모양을 바꾼다)
	write(read_lod_fade(options.lod_fade) as f32);
	if is_dissolved {
		for shape_value in dissolve.read_shape_values() {
			write(shape_value as f32);
		}
	}
	if let Some(uv_motion) = uv_motion {
		for motion_value in uv_motion.read_uniform_values() {
			write(motion_value as f32);
		}
	}
	write_caster_world_offsets(record, item) || is_changed
}

//==============================================================================
/// 드리우개 기록의 f64 월드 옮김 쓰기. (꼴의 world_offset 과 인스턴스마다의 world_offset, f32 기록 칸에 넣으면 큰 좌표의 작은 움직임을 놓쳐 따로 든다, 원본 writeCasterWorldOffsets)
/// - 옮김이 하나도 없으면 기록하지 않는다. (예전과 같은 기록)
///
/// # 돌려줌
/// 앞의 프레임과 다르면 true.
//==============================================================================
fn write_caster_world_offsets(record: &mut ShadowCasterRecord, item: &DrawItem3D) -> bool {
	let instance_list = if item.instance_buffer.is_some() { None } else { item.instance_list };
	let has_world_offset = item.options.world_offset.is_some() || instance_list.is_some_and(|instance_list| instance_list.iter().any(|instance| instance.world_offset.is_some()));
	if !has_world_offset {
		let was_written = record.world_offsets.is_some();
		record.world_offsets = None;
		return was_written;
	}
	let value_count = 3 + instance_list.map_or(0, |instance_list| instance_list.len() * 3);
	let mut is_changed = false;
	let offsets = match record.world_offsets.as_mut() {
		Some(offsets) if offsets.len() == value_count => {
			offsets
		}
		_ => {
			is_changed = true;
			record.world_offsets.insert(vec![0.0; value_count])
		}
	};
	let mut write = |index: usize, world_offset: Option<[f64; 3]>| {
		let values = world_offset.unwrap_or([0.0; 3]);
		for axis in 0..3 {
			// 값으로 견준다. (원본 !== 와 같이 NaN 은 늘 다르고, 0 과 -0 은 같다)
			if offsets[index + axis] != values[axis] || values[axis].is_nan() {
				offsets[index + axis] = values[axis];
				is_changed = true;
			}
		}
	};
	write(0, item.options.world_offset);
	if let Some(instance_list) = instance_list {
		for (instance_index, instance) in instance_list.iter().enumerate() {
			write(3 + instance_index * 3, instance.world_offset);
		}
	}
	is_changed
}

//==============================================================================
/// f64 수 셋을 f32 칸 여섯에 나눠 담기. (높은 자리 셋, 낮은 자리 셋, 열쇠에서 큰 좌표의 작은 차이를 놓치지 않게, 원본 writeSplitValues)
//==============================================================================
fn push_split_values(values: &mut Vec<f32>, source: [f64; 3]) {
	let high = source.map(|value| value as f32);
	values.extend_from_slice(&high);
	for axis in 0..3 {
		values.push((source[axis] - high[axis] as f64) as f32);
	}
}

//==============================================================================
/// 렌더 원점에서 잰 보기 깊이. (카메라 상대 보기의 원소와 f64 자리, 비치는 것의 차례, 원본 readRelativeViewDepth)
//==============================================================================
fn read_relative_view_depth(view_elements: &[f64; 16], render_origin: [f64; 3], position: [f64; 3]) -> f64 {
	let relative_x = position[0] - render_origin[0];
	let relative_y = position[1] - render_origin[1];
	let relative_z = position[2] - render_origin[2];
	-(view_elements[2] * relative_x + view_elements[6] * relative_y + view_elements[10] * relative_z + view_elements[14])
}

//==============================================================================
/// 선의 판 묶음 열쇠의 월드 옮김. (값이 같으면 같은 열쇠, 0 과 -0 은 같게)
//==============================================================================
fn read_world_offset_key(world_offset: Option<[f64; 3]>) -> Option<[u64; 3]> {
	world_offset.map(|values| values.map(|value| (value + 0.0).to_bits()))
}

//==============================================================================
/// 그릴 꼴이 비치는지. (alpha 나 틴트의 알파가 1 보다 작거나 섞는 방식이 곧은 알파가 아님)
//==============================================================================
fn is_transparent_options(options: &ToonDrawOptions) -> bool {
	is_transparent_draw(options)
}

impl<'a> DrawQueue3D<'a> {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 빈 그리기 줄. (화면 공간 바깥선을 맡기지 않은 것)
	//==============================================================================
	pub fn new() -> DrawQueue3D<'a> {
		DrawQueue3D { item_list: Vec::new(), pass_list: RefCell::new(Vec::new()), outer_caster_list: RefCell::new(Vec::new()), screen_outline: RefCell::new(None), post_process: RefCell::new(None), opaque_index_list: RefCell::new(None), batch_matrix_list: RefCell::new(Vec::new()), after_post_process_item_count: 0, has_after_post_process_pass: false, after_post_process_matrices: Cell::new((Matrix4::create_identity(), Matrix4::create_identity())), after_post_process_render_origin: Cell::new(None), depth_rim_matrices: Cell::new(None), depth_rim_line_strengths: RefCell::new(Vec::new()), subsurface_projection_matrix: Cell::new(None), screen_reflection_matrices: Cell::new(None), is_reflector_found: Cell::new(false), is_reflector_texture_found: Cell::new(false), is_reflection_share_found: Cell::new(false), hair_shadow: HairShadowSettings::default(), is_hair_caster_found: false, is_hair_receiver_found: false, hair_shadow_frame: Cell::new(None), hair_caster_index_list: RefCell::new(Vec::new()) }
	}

	//==============================================================================
	/// 비우기. (단계 콜백도 비운다, 화면 공간 바깥선은 그대로)
	//==============================================================================
	pub fn clear(&mut self) {
		self.item_list.clear();
		*self.opaque_index_list.get_mut() = None;
		self.pass_list.borrow_mut().clear();
		self.outer_caster_list.borrow_mut().clear();
		self.after_post_process_item_count = 0;
		self.has_after_post_process_pass = false;
		self.is_hair_caster_found = false;
		self.is_hair_receiver_found = false;
	}

	//==============================================================================
	/// 담은 수 반환.
	///
	/// # 돌려줌
	/// 담은 모형과 인스턴스 묶음 수.
	//==============================================================================
	pub fn get_item_count(&self) -> usize {
		self.item_list.len()
	}

	//==============================================================================
	/// 화면 공간 바깥선 맡기기. (draw 가 선의 판을 그리고 바깥선 껍데기 뒤에 섞는다, None 이면 맡기지 않음)
	///
	/// # 인자
	/// - `screen_outline`: ScreenOutline 이나 None. (줄의 수명 동안 빌린다)
	//==============================================================================
	pub fn set_screen_outline(&mut self, screen_outline: Option<&'a mut ScreenOutline>) {
		self.screen_outline = RefCell::new(screen_outline);
	}

	//==============================================================================
	/// 화면 공간 바깥선을 맡겼는지.
	///
	/// # 돌려줌
	/// 맡겼으면 true.
	//==============================================================================
	pub fn has_screen_outline(&self) -> bool {
		self.screen_outline.borrow().is_some()
	}

	//==============================================================================
	/// 툰 후처리 맡기기. (원본 setPostProcess, 모서리 어둠을 켰으면 draw 가 선의 판 뒤, 몸 앞에 셈해 렌더러에 걸고 end_frame 뒤에 푼다, 깊이 림과 화면 공간 반사를 켰으면 불투명한 것 뒤, 바깥선 앞에 그린다, None 이면 맡기지 않음)
	/// - 화면 공간 바깥선이 있으면 그 선의 판을, 없으면 후처리의 미리 그리기(get_ambient_occlusion_prepass)로 노멀과 깊이만 그린다.
	/// - 후처리 뒤 그리기(꼴의 is_drawn_after_post_process, 단계 AfterPostProcess)도 이 후처리의 end 에 맡긴다. 그때는 후처리를 end_post_process 로 마친다. (예제는 end_post_process)
	///
	/// # 인자
	/// - `post_process`: PostProcessStack 나 None. (줄의 수명 동안 빌린다)
	//==============================================================================
	pub fn set_post_process(&mut self, post_process: Option<&'a mut PostProcessStack>) {
		self.post_process = RefCell::new(post_process);
	}

	//==============================================================================
	/// 툰 후처리를 맡겼는지. (원본 getPostProcess 가 null 이 아닌지)
	///
	/// # 돌려줌
	/// 맡겼으면 true.
	//==============================================================================
	pub fn has_post_process(&self) -> bool {
		self.post_process.borrow().is_some()
	}

	//==============================================================================
	/// 앞머리 그림자 설정. (원본 setHairShadow, 머리카락이 얼굴에 드리우는 또렷한 그림자, 그리기 꼴로 표시한 것에만 그린다)
	/// - 머리카락에 is_hair_shadow_caster: true, 얼굴에 receives_hair_shadow: true 를 주면 처음 값으로 그린다. 이 함수는 값을 바꿀 때만 부른다. 드리우는 것과 받는 것이 한 줄에 다 있어야 그린다.
	/// - 머리카락 실루엣을 화면에서 해가 나아가는 쪽으로 offset 픽셀 밀어, 그 자리에서 머리카락이 얼굴보다 앞이면 얼굴에 color 를 곱한다. 카메라와의 거리와 상관없이 화면에서 같은 거리라, 얼굴이 작게 보이는 먼 장면은 offset 을 줄인다.
	///   해가 시선과 나란하면 화면에서 쪽이 없어 그림자가 머리카락에 가려진다. 해는 그리는 렌더러의 해고, light_direction 을 주면 그것이다.
	/// - 길은 둘이고, path 를 주지 않으면 품질 항목 FrontHairShadowPath 를 따른다. (낮음과 보통은 Mesh, 높음부터 ScreenSpace, 엔진이 없으면 Mesh)
	///   ScreenSpace: 머리카락만 화면 보기로 깊이 판에 그리고, 얼굴을 한 번 더 덮어 그리며 그 판을 다섯 번 견준다. 가장자리가 softness 픽셀 부드럽다. 비용은 머리카락의 깊이와 얼굴을 한 번씩 더 그리는 것과 깊이 판 하나다.
	///   Mesh: 얼굴의 보이는 화소를 스텐실에 적고, 머리카락 모형을 화면에서 밀어 그 화소에만 곱한다. 가장자리가 또렷하고(softness 와 resolution_scale 을 쓰지 않는다) 깊이 판이 없다. 얼굴과 머리카락을 한 번씩 더 그린다.
	///   자리와 색은 두 길이 같다. 가짜 그림자(is_fake_shadow)는 월드 거리로 밀고 스텐실을 게임이 정하는 것이고, 이것은 화면 거리로 밀고 그리기 줄이 다 한다.
	/// - Mesh 길은 판의 스텐실 맨 위 비트(128)를 쓰고 그린 뒤 0 으로 비운다. 게임의 스텐실은 아래 일곱 비트를 쓴다. 판에 스텐실이 없거나 2D 스텐실 자르기 안이면 ScreenSpace 로 그린다.
	/// - 불투명한 몸을 다 그린 뒤, 단계 AfterOpaque 와 하늘과 화면 공간 반사와 바깥선 앞에 그린다. 비치는 것과 후처리 뒤 그리기는 드리우지도 받지도 않는다. 받는 것이 드리우기도 하면 제 몸에도 진다.
	/// - 스킨 모형은 add_skinned_model 의 드로어블마다의 꼴로 표시한다. 뼈대, 모프, 디졸브, alpha_cutoff, lod_fade 는 몸과 같이 걸리고, 받는 그리기의 스텐실 견주기도 따른다. (견주고 바꾸는 스텐실은 견주지 않는다)
	/// - 프로브가 찍는 보기에는 그리지 않는다. 표시한 것이 없으면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `settings`: 앞머리 그림자. (처음 값으로 돌리려면 `HairShadowSettings::default()`)
	///
	/// # 예제
	/// 앞머리가 얼굴에 드리우는 그림자
	/// ```rust,no_run
	/// use vanilla::{DrawQueue3D, FrontHairShadowPath, GlContext, HairShadowSettings, Matrix4, ToonDrawOptions, ToonMesh, ToonRenderer, Vector3};
	///
	/// fn draw_character(gl: &GlContext, renderer: &mut ToonRenderer, face_mesh: &ToonMesh, hair_mesh: &ToonMesh) {
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.set_hair_shadow(&HairShadowSettings { offset: 12.0, color: [0.85, 0.65, 0.65], path: Some(FrontHairShadowPath::ScreenSpace), ..HairShadowSettings::default() });
	/// 	queue.add_mesh(face_mesh, &Matrix4::create_identity(), ToonDrawOptions { receives_hair_shadow: true, ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(hair_mesh, &Matrix4::create_translation(0.0, 0.6, 1.1), ToonDrawOptions { is_hair_shadow_caster: true, ..ToonDrawOptions::default() });
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	queue.draw_with_matrices(gl, renderer, &view_matrix, &Matrix4::create_perspective(0.8, 2.0, 0.1, 20.0));
	/// }
	/// ```
	//==============================================================================
	pub fn set_hair_shadow(&mut self, settings: &HairShadowSettings) {
		self.hair_shadow = read_hair_shadow_settings(settings);
	}

	//==============================================================================
	/// 앞머리 그림자 설정 반환. (원본 getHairShadow)
	///
	/// # 돌려줌
	/// 다듬은 값의 사본.
	///
	/// # 예제
	/// 처음 값과 다듬은 값 읽기
	/// ```rust
	/// use vanilla::{DrawQueue3D, HairShadowSettings};
	///
	/// let mut queue = DrawQueue3D::new();
	/// assert_eq!(queue.get_hair_shadow().offset, 8.0);
	/// queue.set_hair_shadow(&HairShadowSettings { strength: 3.0, ..HairShadowSettings::default() });
	/// assert_eq!(queue.get_hair_shadow().strength, 1.0);
	/// ```
	//==============================================================================
	pub fn get_hair_shadow(&self) -> HairShadowSettings {
		self.hair_shadow
	}

	//==============================================================================
	/// 앞머리 그림자를 드리우는 것과 받는 것이 있는지 적기. (원본 resolveItems 의 isHairShadowFound, 담을 때마다 마지막에 담은 것을 본다)
	//==============================================================================
	fn note_hair_shadow_item(&mut self) {
		if let Some(item) = self.item_list.last() {
			self.is_hair_caster_found |= is_hair_shadow_caster(item);
			self.is_hair_receiver_found |= is_hair_shadow_receiver(item);
		}
	}

	//==============================================================================
	/// 앞머리 그림자를 그릴 줄인지. (원본 isHairShadowDrawn, 드리우는 것과 받는 것이 다 있고 세기가 0 보다 클 때)
	//==============================================================================
	fn is_hair_shadow_drawn(&self) -> bool {
		self.is_hair_caster_found && self.is_hair_receiver_found && self.hair_shadow.strength > 0.0
	}

	//==============================================================================
	/// 앞머리 그림자의 길 고르기. (원본 readHairShadowPath, 게임이 정한 길, 아니면 품질 항목, 엔진이 없으면 메시, 메시 길을 쓸 수 없는 판이면 화면 공간)
	//==============================================================================
	fn read_hair_shadow_path(&self, is_stencil_usable: bool) -> FrontHairShadowPath {
		let path = self.hair_shadow.path.unwrap_or_else(|| crate::core::engine::read_global_quality_snapshot().map_or(FrontHairShadowPath::Mesh, |(_, quality_values)| quality_values.front_hair_shadow_path));
		if path == FrontHairShadowPath::Mesh && !is_stencil_usable { FrontHairShadowPath::ScreenSpace } else { path }
	}

	//==============================================================================
	/// 앞머리 그림자 그리기 준비. (원본 prepareHairShadow, 길과 미는 거리를 정하고, 화면 공간 길이면 머리카락 깊이 판을 그린다, 렌더러의 프레임을 열기 앞에)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: ToonRenderer.
	/// - `view_matrix`: 이어질 프레임의 보기 행렬.
	/// - `projection_matrix`: 투영 행렬.
	/// - `render_origin`: 카메라 상대 렌더링의 렌더 원점. (보기 행렬이 이 점을 뺀 것일 때)
	//==============================================================================
	fn prepare_hair_shadow(&self, gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		self.hair_shadow_frame.set(None);
		if !self.is_hair_shadow_drawn() {
			return;
		}
		let hair_shadow = &self.hair_shadow;
		let is_stencil_usable = unsafe { crate::core::glstatecache::has_stencil_attachment(gl, crate::graphics3d::read_framebuffer_binding(gl)) && !crate::core::glstatecache::is_enabled(gl, glow::STENCIL_TEST) };
		let path = self.read_hair_shadow_path(is_stencil_usable);
		// 거리는 출력 픽셀이라 후처리의 해상도 배율을 곱한다. (깊이 림의 폭과 같다)
		let pixel_scale = self.post_process.borrow().as_ref().map_or(1.0, |post_process| post_process.get_resolution_scale());
		let light_direction = hair_shadow.light_direction.unwrap_or_else(|| renderer.get_light_set().get_sun_direction());
		let offset = read_hair_shadow_shift(&view_matrix.read_elements(), light_direction, hair_shadow.offset * pixel_scale);
		let mut viewport = [0i32; 4];
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
		}
		let [viewport_x, viewport_y, viewport_width, viewport_height] = viewport.map(f64::from);
		let (rect_x, rect_y, rect_width, rect_height) = match renderer.get_screen_rect() {
			Some(screen_rect) => {
				(viewport_x + screen_rect.position.x, viewport_y + viewport_height - screen_rect.position.y - screen_rect.size.y, screen_rect.size.x, screen_rect.size.y)
			}
			None => {
				(viewport_x, viewport_y, viewport_width, viewport_height)
			}
		};
		let (rect_width, rect_height) = (rect_width.max(1.0), rect_height.max(1.0));
		if path == FrontHairShadowPath::ScreenSpace {
			let mut caster_index_list = self.hair_caster_index_list.take();
			caster_index_list.clear();
			caster_index_list.extend(self.read_opaque_index_list(gl, renderer).iter().copied().filter(|item_index| is_hair_shadow_caster(&self.item_list[*item_index])));
			let mut view_projection_matrix = *projection_matrix;
			view_projection_matrix.multiply(view_matrix);
			let is_scissor_enabled = unsafe { crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST) };
			let size = [rect_width, rect_height].map(|length| ((length * hair_shadow.resolution_scale).ceil() as i32).max(1));
			let begun = renderer.begin_hair_depth_pass(gl, size, &view_projection_matrix, render_origin);
			if begun.is_ok() {
				self.draw_caster_list(gl, renderer, &caster_index_list);
				renderer.end_shadow_pass(gl);
			}
			if is_scissor_enabled {
				unsafe {
					crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
				}
			}
			self.hair_caster_index_list.replace(caster_index_list);
			if let Err(error) = begun {
				eprintln!("[DrawQueue3D] 앞머리 그림자의 머리카락 깊이 판을 짓지 못해 이 프레임은 그리지 않는다. {}", error);
				return;
			}
		}
		self.hair_shadow_frame.set(Some(HairShadowFrame {
			path,
			color: hair_shadow.color.map(|component| 1.0 + (component - 1.0) * hair_shadow.strength),
			rect: [rect_x, rect_y, 1.0 / rect_width, 1.0 / rect_height],
			offset,
			softness: hair_shadow.softness * pixel_scale,
			clip_shift: [2.0 * offset[0] / viewport_width.max(1.0), 2.0 * offset[1] / viewport_height.max(1.0)],
		}));
	}

	//==============================================================================
	/// 앞머리 그림자의 한 걸음 그리기. (원본 drawHairShadow 의 drawParts, 표시한 것만 하나씩)
	//==============================================================================
	fn draw_hair_shadow_parts(&self, gl: &GlContext, renderer: &mut ToonRenderer, frame: &HairShadowFrame, kind: HairShadowDrawKind, is_drawn: fn(&DrawItem3D) -> bool) {
		let opaque_index_list = self.read_opaque_index_list(gl, renderer);
		renderer.begin_hair_shadow_draws(gl, HairShadowDraw { kind, color: frame.color, rect: frame.rect, offset: frame.offset, softness: frame.softness, clip_shift: frame.clip_shift });
		for item in opaque_index_list.iter().map(|item_index| &self.item_list[*item_index]).filter(|item| is_drawn(item)) {
			DrawQueue3D::draw_item(gl, renderer, item);
		}
		renderer.end_hair_shadow_draws(gl);
	}

	//==============================================================================
	/// 앞머리 그림자 그리기. (원본 drawHairShadow, 불투명한 몸 뒤, prepare_hair_shadow 가 준비한 프레임만)
	/// - 화면 공간 길은 받는 것을 한 번 더 그려 덮는다. 메시 길은 받는 것의 보이는 화소에 스텐실의 맨 위 비트를 적고, 드리우는 것을 화면에서 밀어 그 화소에만 곱한 뒤, 남은 비트를 비운다.
	//==============================================================================
	fn draw_hair_shadow(&self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let Some(frame) = self.hair_shadow_frame.take() else {
			return;
		};
		if frame.path == FrontHairShadowPath::ScreenSpace {
			self.draw_hair_shadow_parts(gl, renderer, &frame, HairShadowDrawKind::Cover, is_hair_shadow_receiver);
		}
		else {
			self.draw_hair_shadow_parts(gl, renderer, &frame, HairShadowDrawKind::Mark, is_hair_shadow_receiver);
			self.draw_hair_shadow_parts(gl, renderer, &frame, HairShadowDrawKind::Cast, is_hair_shadow_caster);
			unsafe {
				let clear_value = crate::core::glstatecache::get_parameter_i32(gl, glow::STENCIL_CLEAR_VALUE);
				crate::core::glstatecache::stencil_mask(gl, u32::from(HAIR_SHADOW_STENCIL_BIT));
				gl.clear_stencil(0);
				gl.clear(glow::STENCIL_BUFFER_BIT);
				gl.clear_stencil(clear_value);
				crate::core::glstatecache::stencil_mask(gl, 255);
			}
		}
		renderer.apply_frame_state(gl);
	}

	//==============================================================================
	/// 모서리 어둠 셈하고 렌더러에 걸기. (원본 drawAmbientOcclusion, 켜지 않았으면 아무것도 하지 않고 false, render_origin 은 카메라 상대 렌더링의 렌더 원점으로 캡슐 가림이 월드 자리를 되찾는 데 쓴다)
	//==============================================================================
	fn draw_ambient_occlusion(&self, gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) -> bool {
		let mut post_process_slot = self.post_process.borrow_mut();
		let post_process = match post_process_slot.as_mut() {
			Some(post_process) if post_process.is_ambient_occlusion_enabled() => {
				post_process
			}
			_ => {
				return false;
			}
		};
		let screen_outline_slot = self.screen_outline.borrow();
		let texture = match screen_outline_slot.as_ref() {
			Some(screen_outline) => {
				match screen_outline.get_line_target() {
					Some(line_target) => {
						post_process.draw_ambient_occlusion_with_render_origin(gl, line_target, view_matrix, projection_matrix, render_origin)
					}
					None => {
						None
					}
				}
			}
			None => {
				post_process.draw_ambient_occlusion_with_prepass_and_render_origin(gl, view_matrix, projection_matrix, render_origin)
			}
		};
		match texture {
			Some(texture) => {
				renderer.set_ambient_occlusion_texture(Some(texture), post_process.get_ambient_occlusion_direct_lighting_strength());
				renderer.set_ambient_occlusion_color(post_process.get_ambient_occlusion_color(), post_process.is_ambient_occlusion_multi_bounce());
				true
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 단계 콜백 담기. (DrawStage3D 의 자리에서 callback(gl, renderer) 를 부른다, 담은 차례로)
	///
	/// # 인자
	/// - `stage`: DrawStage3D.
	/// - `callback`: (gl, renderer) 를 받는다. 부른 뒤 렌더러가 프레임의 그리기 상태를 다시 건다.
	//==============================================================================
	pub fn add_pass(&mut self, stage: DrawStage3D, callback: impl FnMut(&GlContext, &mut ToonRenderer) + 'a) {
		self.pass_list.borrow_mut().push((stage, Box::new(callback)));
		if stage == DrawStage3D::AfterPostProcess {
			self.has_after_post_process_pass = true;
		}
	}

	//==============================================================================
	/// 줄 밖 드리우개 담기. (이 줄에 담지 않는 모형을 draw_shadows, draw_local_shadows 의 판에 같이 드리운다, SkinnedModelRenderer::draw_depth 처럼 자기 셰이더로 깊이를 그리는 것)
	/// - 줄의 드리우개를 그린 뒤 그 판에 이어 그린다. 판마다(해의 장면 칸, 캐릭터 칸, 점광 아틀라스의 칸마다) 콜백을 한 번 부른다.
	/// - 바뀔 때만 그리는 판(ShadowUpdateMode::OnChange)에서도 프레임마다 부른다. (줄은 콜백이 무엇을 그리는지 모르니 늘 움직이는 것으로 본다, 구워 둔 드리우개는 다시 그리지 않고 그 위에 덧그린다)
	/// - 콜백은 깊이 시험과 쓰기가 켜지고 섞기와 면 가리기가 꺼진 상태로 받는다. 부른 뒤 렌더러가 그림자 패스의 상태를 다시 건다.
	///
	/// # 인자
	/// - `options`: 드리울 판.
	/// - `callback`: (gl, renderer, 빛 보기와 투영 행렬 칸) 을 받는다. (행렬은 카메라 상대 렌더링이면 renderer.get_render_origin() 을 뺀 점을 받는 것)
	///
	/// # 예제
	/// 툰 땅과 스킨 PBR 캐릭터가 같은 그림자 판에 드리우기
	/// ```rust,no_run
	/// use std::cell::RefCell;
	/// use vanilla::{Camera3D, DrawQueue3D, DrawStage3D, GlContext, Matrix4, ShadowCasterOptions, ShadowMap, SkinnedModel, SkinnedModelRenderer, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_scene(gl: &GlContext, renderer: &mut ToonRenderer, ground: &ToonMesh, shadow_map: &ShadowMap, skinned_model_renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel, camera: &Camera3D) {
	/// 	renderer.set_shadow(Some(shadow_map), 0.8);
	/// 	skinned_model_renderer.set_shadow(Some(shadow_map), 0.8);
	/// 	skinned_model_renderer.set_receives_character_shadow(true);
	/// 	let skinned_model_renderer = &*skinned_model_renderer;
	/// 	let skinned_model = RefCell::new(skinned_model);
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	let view_projection_matrix = camera.get_view_projection_matrix();
	/// 	let eye_position = camera.get_eye_position();
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.add_mesh(ground, &Matrix4::create_identity(), ToonDrawOptions { receives_character_shadow: true, ..ToonDrawOptions::default() });
	/// 	queue.add_shadow_caster(ShadowCasterOptions { casts_shadow: false, casts_character_shadow: true }, |gl, _renderer, light_view_projection_elements| {
	/// 		skinned_model_renderer.draw_depth(gl, &mut skinned_model.borrow_mut(), light_view_projection_elements, &model_matrix.elements);
	/// 	});
	/// 	queue.add_pass(DrawStage3D::AfterOpaque, |gl, _renderer| {
	/// 		skinned_model_renderer.draw(gl, &mut skinned_model.borrow_mut(), &view_projection_matrix.elements, &model_matrix.elements, eye_position.x, eye_position.y, eye_position.z);
	/// 	});
	/// 	queue.draw_shadows(gl, renderer, shadow_map);
	/// 	queue.draw(gl, renderer, camera);
	/// }
	/// ```
	//==============================================================================
	pub fn add_shadow_caster(&mut self, options: ShadowCasterOptions, callback: impl FnMut(&GlContext, &mut ToonRenderer, &[f32; 16]) + 'a) {
		self.outer_caster_list.borrow_mut().push((options, Box::new(callback)));
	}

	//==============================================================================
	/// 줄 밖 드리우개 가운데 이 판에 드리우는 것이 있는지.
	//==============================================================================
	fn has_outer_casters(&self, is_character: bool) -> bool {
		self.outer_caster_list.borrow().iter().any(|(options, _)| if is_character { options.casts_character_shadow } else { options.casts_shadow })
	}

	//==============================================================================
	/// 줄 밖 드리우개 그리기. (원본 drawOuterCasters, 지금 묶은 판의 칸에, 움직이지 않는 것만 굽는 판에는 부르지 않는다)
	//==============================================================================
	fn draw_outer_casters(&self, gl: &GlContext, renderer: &mut ToonRenderer, is_character: bool) {
		if !self.has_outer_casters(is_character) {
			return;
		}
		let light_view_projection_elements = renderer.view_projection_matrix.elements;
		unsafe {
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
		}
		for (options, callback) in self.outer_caster_list.borrow_mut().iter_mut() {
			if if is_character { options.casts_character_shadow } else { options.casts_shadow } {
				callback(gl, renderer, &light_view_projection_elements);
			}
		}
		unsafe {
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, true);
		}
		Renderer3D::apply_shadow_pass_state(gl);
		renderer.forget_all_uniform_values();
	}

	//==============================================================================
	/// 모형 하나 담기.
	///
	/// # 인자
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬. (담을 때 베껴 둔다)
	/// - `options`: ToonRenderer::draw_mesh 의 꼴. (casts_shadow, casts_character_shadow, group, is_depth_prepassed, line_id, has_screen_outline, has_crease_line, depth_rim_strength, screen_reflection, is_hair_shadow_caster, receives_hair_shadow, is_drawn_after_post_process 도 이 줄이 본다)
	//==============================================================================
	pub fn add_mesh(&mut self, mesh: &'a ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions<'a>) {
		let (center, _) = mesh.get_bounding_sphere();
		let depth_point = model_matrix.transform_point(center[0], center[1], center[2]);
		let world_offset = options.world_offset.unwrap_or([0.0; 3]);
		*self.opaque_index_list.get_mut() = None;
		self.after_post_process_item_count += options.is_drawn_after_post_process as usize;
		let options = resolve_shadow_only_options(options);
		self.item_list.push(DrawItem3D { mesh, model_matrix: *model_matrix, instance_list: None, instance_buffer: None, instance_count: 0, options, is_transparent: is_transparent_options(&options), depth_position: [depth_point.x + world_offset[0], depth_point.y + world_offset[1], depth_point.z + world_offset[2]], material_block: Cell::new((0, 0)), mirror_sign: Cell::new(0), reflector: Cell::new(None) });
		self.note_hair_shadow_item();
	}

	//==============================================================================
	/// 스킨 모형 하나 담기. (원본 addSkinnedModel, 드로어블마다 재질 하나, 뼈대와 모프는 모형의 지금 자세, 유니티 SkinnedMeshRenderer 처럼 다른 모형과 같은 빛, 그림자, 선, 후처리를 받는다)
	/// - 드로어블마다 담은 것 하나다. (add_mesh 를 드로어블마다 부른 것과 같다) 그래서 드로어블마다 정렬하고 거르고, 재질이 비치는 드로어블은 비치는 것으로 그린다.
	/// - 재질: 꼴의 mesh_material(LitMaterial, SkinMaterial, UnlitMaterial)이나 material(ToonMaterial)을 주면 그것, 둘 다 주지 않으면 드로어블의 재질(모형 파일의 LitMaterial, SkinnedModel::set_material 과 get_material 로 바꾼 것)이다.
	///   머리카락 부위의 SkinMaterial 은 옅은 가장자리를 섞는 것을 하나 더 담는다. (SkinMaterial::get_fringe_material)
	///   툰으로 그리려면 ToonMaterial 을 준다. (조각이 없는 것도 된다) 툰의 텍스처는 꼴의 base_color_texture 같은 칸에 렌더러의 create_texture 로 지은 것을 준다.
	/// - 꼴(options)은 모형 전체에 건다. 드로어블마다 다르게 할 것은 drawable_options_list 에 DrawableOptions3D 로 준다. 그 드로어블은 모형 전체의 꼴 대신 그 꼴로 그리니, 모형 전체의 값을 이으려면 `..options` 로 적는다.
	///   이름은 재질 이름(material_name)이나 메시 노드의 이름이고 같은 이름이 여럿이면 모두에 걸린다. 한 드로어블에 여럿이 맞으면 목록의 뒤 것이다.
	/// - 선 번호(line_id)를 주지 않으면 드로어블이 모두 첫 드로어블의 담은 차례 번호를 같이 쓴다. (모형 하나가 물체 하나라 드로어블 사이에 번호로 생기는 선이 없다, 드로어블마다의 꼴로 line_id 를 주면 갈린다)
	/// - 화면 밖 거르기와 점광 고르기는 드로어블마다 지금 자세의 경계 구로, 프로브는 모형 전체의 경계 구 가운데(꼴의 probe_anchor 를 주면 그 자리)로 한다.
	/// - 담는 것은 모형과 관절 행렬을 빌린 것이다. SkinnedModel::update 나 apply_pose 로 자세를 셈한 뒤 담는다. add_morph_target 으로 더한 모프는 SkinnedModel::upload_pending_morph_targets 를 부른 뒤부터 걸린다. (원본은 update 가 올린다)
	///
	/// # 인자
	/// - `skinned_model`: 담을 모형.
	/// - `model_matrix`: 모형 행렬. (담을 때 베껴 둔다)
	/// - `options`: 모형 전체에 거는 add_mesh 의 꼴. (joint_matrices 와 morph_weights 는 모형의 것이라 읽지 않는다)
	/// - `drawable_options_list`: 드로어블마다의 꼴. (없으면 빈 목록)
	///
	/// # 예제
	/// 스킨 모형을 툰 땅과 같은 빛과 그림자와 바깥선으로 그리기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DrawQueue3D, DrawableKey3D, DrawableOptions3D, Matrix4, ScreenOutline, ShadowMap, SkinnedModel, ToonDrawOptions, ToonMaterial, ToonMesh, ToonRenderer};
	///
	/// fn draw_scene(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, shadow_map: &ShadowMap, screen_outline: &mut ScreenOutline, camera: &Camera3D, ground: &ToonMesh, first: &SkinnedModel, second: &SkinnedModel, toon_material: &ToonMaterial) {
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.set_screen_outline(Some(screen_outline));
	/// 	queue.add_mesh(ground, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	queue.add_skinned_model(first, &Matrix4::create_translation(-50.0, 0.0, 0.0), ToonDrawOptions::default(), &[]);
	/// 	let options = ToonDrawOptions { tint_color: [1.0, 0.8, 0.7, 1.0], ..ToonDrawOptions::default() };
	/// 	let toon_drawable = DrawableOptions3D { drawable: DrawableKey3D::Index(0), options: ToonDrawOptions { material: Some(toon_material), ..options } };
	/// 	queue.add_skinned_model(second, &Matrix4::create_translation(50.0, 0.0, 0.0), options, &[toon_drawable]);
	/// 	queue.draw_shadows(gl, renderer, shadow_map);
	/// 	queue.draw(gl, renderer, camera);
	/// }
	/// ```
	//==============================================================================
	pub fn add_skinned_model(&mut self, skinned_model: &'a SkinnedModel, model_matrix: &Matrix4, options: ToonDrawOptions<'a>, drawable_options_list: &[DrawableOptions3D<'a>]) {
		let shared_line_id = (self.item_list.len() as u32) % SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1;
		for drawable_index in 0..skinned_model.get_drawable_list().len() {
			if let (Ok(mesh), Some(mut draw_options)) = (skinned_model.get_drawable_mesh(drawable_index), read_skinned_draw_options(skinned_model, drawable_index, &options, drawable_options_list)) {
				draw_options.line_id = draw_options.line_id.or(Some(shared_line_id));
				self.add_mesh(mesh, model_matrix, draw_options);
				// 같은 드로어블을 섞는 패스에 한 번 더 그리는 재질. (SkinMaterial 의 머리카락, 컷아웃이 버린 옅은 가장자리)
				if let Some(blended_material) = draw_options.mesh_material.and_then(|mesh_material| mesh_material.read_blended_pass_material()) {
					self.add_mesh(mesh, model_matrix, ToonDrawOptions { mesh_material: Some(blended_material), casts_shadow: false, casts_character_shadow: false, ..draw_options });
				}
			}
		}
	}

	//==============================================================================
	/// 같은 모형 여럿 담기. (GPU 인스턴싱, 비어 있으면 담지 않는다)
	///
	/// # 인자
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `instance_list`: ToonInstance 의 목록. (모형 행렬, 틴트 색, 선 번호)
	/// - `options`: add_mesh 와 같다.
	//==============================================================================
	pub fn add_mesh_instanced(&mut self, mesh: &'a ToonMesh, instance_list: &'a [ToonInstance], options: ToonDrawOptions<'a>) {
		if instance_list.is_empty() {
			return;
		}
		let mut depth_position = [0.0f64; 3];
		for instance in instance_list {
			let world_offset = instance.world_offset.or(options.world_offset).unwrap_or([0.0; 3]);
			for (axis, value) in depth_position.iter_mut().enumerate() {
				*value += (instance.model_matrix.elements[12 + axis]) as f64 + world_offset[axis];
			}
		}
		for value in depth_position.iter_mut() {
			*value /= instance_list.len() as f64;
		}
		*self.opaque_index_list.get_mut() = None;
		self.after_post_process_item_count += options.is_drawn_after_post_process as usize;
		let options = resolve_shadow_only_options(options);
		self.item_list.push(DrawItem3D { mesh, model_matrix: Matrix4::create_identity(), instance_list: Some(instance_list), instance_buffer: None, instance_count: 0, options, is_transparent: is_transparent_options(&options), depth_position, material_block: Cell::new((0, 0)), mirror_sign: Cell::new(0), reflector: Cell::new(None) });
		self.note_hair_shadow_item();
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼로 같은 모형 여럿 담기. (몸, 바깥선 껍데기, 그림자, 선의 판이 한 GPU 버퍼를 같이 쓰고 다시 올리지 않는다, 원본 addMeshInstanceBuffer)
	/// - 버퍼는 ToonRenderer::create_instance_buffer 로 짓고 update_instance_buffer, update_instance_buffer_range 로 고친다. 버퍼 전체의 경계로 통째 거른다.
	/// - 인스턴스마다 선 번호는 꼴의 instanceLineId 칸, 없으면 options.line_id (None 이면 담은 차례 + 1).
	/// - 그림자 캐시(ShadowUpdateMode::OnChange)는 버퍼의 get_generation 으로 고친 것을 안다.
	///
	/// # 인자
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `instance_buffer`: ToonRenderer::create_instance_buffer 의 결과. (줄의 수명 동안 빌린다)
	/// - `instance_count`: 그릴 인스턴스 수. (버퍼에 든 수를 넘으면 자른다, 0 이면 담지 않는다)
	/// - `options`: add_mesh 와 같다.
	///
	/// # 예제
	/// 같은 모양을 여러 개 놓은 밭을 한 번 올린 버퍼로 그리고 하나만 고치기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Camera3D, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, DrawQueue3D, ToonPartOptions, ToonRenderer, ScreenOutline, Vector3};
	///
	/// fn draw_rocks(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#a89880", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1)])?;
	/// 	let float_count = instance_layout.get_float_count();
	/// 	let mut data: Vec<f32> = Vec::new();
	/// 	for index in 0..25 {
	/// 		data.extend_from_slice(Matrix4::create_translation((index % 5) as f64 - 2.0, 0.0, (index / 5) as f64 - 2.0).get_elements());
	/// 		data.extend_from_slice(&[1.0, 1.0, 1.0, 1.0, 1.0 + index as f32]);
	/// 	}
	/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Dynamic)?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 50.0);
	/// 	camera.look_at(Vector3::create(0.0, 5.0, 6.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	let mut outline = ScreenOutline::new(gl)?;
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.set_screen_outline(Some(&mut outline));
	/// 	queue.add_mesh_instance_buffer(&rock_mesh, &instance_buffer, 25, ToonDrawOptions::default());
	/// 	queue.draw(gl, &mut renderer, &camera);
	/// 	let mut broken_rock = data[12 * float_count..13 * float_count].to_vec();
	/// 	broken_rock[16..20].copy_from_slice(&[0.5, 0.5, 0.5, 1.0]);
	/// 	renderer.update_instance_buffer_range(gl, &instance_buffer, 12, &broken_rock)?;
	/// 	queue.draw(gl, &mut renderer, &camera);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_mesh_instance_buffer(&mut self, mesh: &'a ToonMesh, instance_buffer: &'a ToonInstanceBuffer, instance_count: usize, options: ToonDrawOptions<'a>) {
		if instance_count == 0 {
			return;
		}
		let world_offset = options.world_offset.unwrap_or([0.0; 3]);
		let depth_position = match read_instance_buffer_sphere(mesh, instance_buffer) {
			Some(sphere) => {
				[sphere[0] + world_offset[0], sphere[1] + world_offset[1], sphere[2] + world_offset[2]]
			}
			None => {
				world_offset
			}
		};
		*self.opaque_index_list.get_mut() = None;
		self.after_post_process_item_count += options.is_drawn_after_post_process as usize;
		let options = resolve_shadow_only_options(options);
		self.item_list.push(DrawItem3D { mesh, model_matrix: Matrix4::create_identity(), instance_list: None, instance_buffer: Some(instance_buffer), instance_count, options, is_transparent: is_transparent_options(&options), depth_position, material_block: Cell::new((0, 0)), mirror_sign: Cell::new(0), reflector: Cell::new(None) });
		self.note_hair_shadow_item();
	}

	//==============================================================================
	/// 담은 것이 그릴 때 쓸 프로그램 변형 읽기. (렌더러의 prewarm_draw_queue 가 부른다, 그리지 않는다, 원본 readProgramRequests)
	/// - 같은 변형은 한 번만 담는다. (머티리얼, 인스턴스 꼴, 몸 기능 비트, 모프, LOD 교차 페이드가 같은 것)
	/// - 모프 타깃이 있는 모형은 지금 가중치와 상관없이 모프를 넣은 변형과 뺀 변형을 둘 다 담는다. (가중치가 장면 중간에 0 에서 바뀌거나 0 으로 돌아가도 프로그램을 짓지 않게, read_active_morph_weights)
	///   몸을 그리지 않는 것(바깥선 껍데기나 그림자만)도 모프를 넣은 프로그램 칸(몸, 바깥선, 그림자 깊이)을 짓게 is_morphed 로 가른다.
	/// - dissolve_mode 를 준 것은 지금 진행과 상관없이 디졸브를 넣은 변형과 뺀 변형을 둘 다 담는다. (진행이 0 에서 오르거나 0 으로 돌아가는 프레임에 프로그램을 짓지 않게) is_dissolve_paired 면 주지 않은 것도 그렇게 담는다. (ToonProgramPrewarmOptions 의 dissolve)
	/// - 선의 판(화면 공간 바깥선이나 모서리 어둠의 미리 그리기)에 그려질 불투명한 모형에 모프 타깃이나 디졸브가 있으면 line_program_list 에 담는다. (모프, 디졸브 선의 판 프로그램을 미리 짓는다)
	//==============================================================================
	pub(crate) fn read_program_requests(&self, gl: &GlContext, renderer: &ToonRenderer, is_dissolve_paired: bool) -> ToonProgramRequests<'a> {
		self.read_reflectors();
		let is_subsurface_enabled = self.post_process.borrow().as_ref().is_some_and(|post_process| post_process.is_subsurface_scattering_enabled());
		// 후처리의 모서리 어둠과, 거기에 색이나 다중 반사를 건 것.
		let (is_ambient_occlusion, is_ambient_occlusion_colored) = self.post_process.borrow().as_ref().filter(|post_process| post_process.is_ambient_occlusion_enabled()).map_or((false, false), |post_process| (true, is_ambient_occlusion_color_used(post_process.get_ambient_occlusion_color(), post_process.is_ambient_occlusion_multi_bounce())));
		// 앞머리 그림자의 길. (맡긴 후처리가 있으면 그 판에 스텐실이 있는지로 가른다, 그리지 않으면 None)
		let hair_shadow_path = if self.is_hair_shadow_drawn() {
			let is_stencil_usable = self.post_process.borrow().as_ref().map(|post_process| post_process.get_use_stencil());
			Some(self.read_hair_shadow_path(is_stencil_usable.unwrap_or_else(|| unsafe { crate::core::glstatecache::has_stencil_attachment(gl, crate::graphics3d::read_framebuffer_binding(gl)) })))
		}
		else {
			None
		};
		let mut request_list: Vec<ToonProgramRequest<'a>> = Vec::new();
		let mut mesh_request_list: Vec<MeshProgramRequest<'a>> = Vec::new();
		let mut fake_shadow_request_list: Vec<FakeShadowProgramRequest<'a>> = Vec::new();
		let mut key_set: std::collections::HashSet<(u32, u32, Option<u32>, u32, bool, bool, bool, u32, bool)> = std::collections::HashSet::new();
		for item in self.item_list.iter() {
			let options = &item.options;
			let light_set = options.light_set.unwrap_or_else(|| renderer.get_light_set());
			let material_id = options.material.map(|material| material.get_id()).unwrap_or(0);
			let instance_layout = item.instance_buffer.map(|instance_buffer| instance_buffer.get_layout());
			let instance_layout_id = instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0);
			// 모프 타깃 텍스처가 없으면 가중치와 상관없이 모프 없이 그린다. (read_active_morph_weights)
			let has_morph_targets = item.mesh.get_morph().is_some();
			// 가짜 그림자는 제 프로그램만 쓴다.
			if options.is_fake_shadow {
				FakeShadowProgramRequest::collect(options, item.mesh, instance_layout, is_dissolve_paired, 0, &mut fake_shadow_request_list);
				continue;
			}
			let is_hair_shadow_cast = is_hair_shadow_caster(item);
			let is_hair_shadow_received = is_hair_shadow_receiver(item);
			if hair_shadow_path == Some(FrontHairShadowPath::Mesh) && (is_hair_shadow_cast || is_hair_shadow_received) {
				FakeShadowProgramRequest::collect(options, item.mesh, instance_layout, is_dissolve_paired, 0, &mut fake_shadow_request_list);
			}
			else if hair_shadow_path == Some(FrontHairShadowPath::ScreenSpace) && is_hair_shadow_received {
				FakeShadowProgramRequest::collect(options, item.mesh, instance_layout, is_dissolve_paired, FAKE_SHADOW_VARIANT_HAIR, &mut fake_shadow_request_list);
			}
			// 그림자 깊이를 그리는 불투명한 것. (그림자 판과 머리카락 깊이 판)
			let is_hair_depth_drawn = is_hair_shadow_cast && hair_shadow_path == Some(FrontHairShadowPath::ScreenSpace);
			let is_opaque_caster = !item.is_transparent && !options.is_drawn_after_post_process && (is_shadow_caster(item) || is_character_shadow_caster(item) || is_hair_depth_drawn);
			// 알파 시험 그림자 깊이를 쓰는 드리우개. (그림자 그리기가 고르는 것과 같은 조건)
			let is_shadow_alpha_tested = is_opaque_caster && read_draw_alpha_cutoff(options) > 0.0;
			// LOD 교차 페이드 디더 칸을 쓰는 그리기. (꼴의 lod_fade 가 1 보다 작다)
			let is_lod_faded = read_lod_fade(options.lod_fade) < 1.0;
			// 디졸브를 넣은 것과 뺀 것. (dissolve_mode 를 준 것이나 짝을 지으라고 한 때만 둘, 아니면 뺀 것 하나)
			let is_dissolve_given = (is_dissolve_paired && is_dissolvable_material(options.mesh_material)) || ToonDissolve::from_draw_options(options).read_mode_index() != 0;
			// 셰이더를 든 재질(LitMaterial, UnlitMaterial)은 렌더러가 담은 것에서 요청을 짓는다. (툰 몸 갈래와 상관없다)
			if let Some(mesh_material) = options.mesh_material {
				for is_dissolved in [false, true] {
					if !is_dissolved || is_dissolve_given {
						mesh_request_list.extend(renderer.read_mesh_prewarm_requests(mesh_material, instance_layout, options, is_dissolved, has_morph_targets, item.mesh.has_vertex_color, is_opaque_caster, is_reflection_share(item), is_subsurface_enabled && is_subsurface_scattered(item)));
					}
				}
				continue;
			}
			let has_outline = options.has_outline && item.mesh.has_outline();
			for (is_dissolved, is_morphed) in [(false, false), (false, true), (true, false), (true, true)] {
				if (is_morphed && !has_morph_targets) || (is_dissolved && !is_dissolve_given) {
					continue;
				}
				let is_shadow_dissolved = is_dissolved && is_opaque_caster;
				let body_feature_mask = if options.is_body_drawn { Some(renderer.read_feature_mask(options, is_morphed, renderer.is_shadow_enabled())) } else { None };
				let (feature_mask, outline_feature_mask) = apply_dissolve_feature_bits(body_feature_mask, read_outline_feature_mask(options, item.mesh), is_dissolved, has_outline);
				let light_feature_mask = match feature_mask {
					Some(feature_mask) => {
						renderer.read_shadow_feature_mask(feature_mask, renderer.read_light_feature_mask(light_set, light_set.get_light_environment().read_lightmap(options.lightmap_index).filter(|_| instance_layout.is_none()), is_ambient_occlusion_colored || renderer.is_ambient_occlusion_colored()), renderer.is_shadow_enabled())
					}
					None => {
						0
					}
				};
				if !key_set.insert((material_id, instance_layout_id, feature_mask, light_feature_mask, is_morphed, is_shadow_alpha_tested, is_shadow_dissolved, outline_feature_mask, is_lod_faded)) {
					continue;
				}
				request_list.push(ToonProgramRequest { material: options.material, instance_layout, feature_mask, light_feature_mask, is_morphed, is_lod_faded, is_shadow_alpha_tested, is_shadow_dissolved, outline_feature_mask });
			}
		}
		ToonProgramRequests { is_ambient_occlusion, is_ambient_occlusion_colored, request_list, mesh_request_list, line_program_list: self.read_line_program_list(is_dissolve_paired), fake_shadow_request_list }
	}

	//==============================================================================
	/// 담은 것 가운데 품질이 켜야 그려지는 것을 셰이더 적기에 알리기. (적기를 켜지 않았으면 하는 일이 없다)
	/// - 그림자를 끈 품질로 적으면 드리우기만 하는 것이, 앞머리 그림자의 길은 고르지 않은 쪽이 한 번도 그려지지 않는다. 몸의 변형은 렌더러가 그리기마다 적는다.
	/// - 후처리의 모서리 어둠과 화면 공간 반사는 끈 품질이어도 켜질 수 있다고 렌더러에 알린다.
	//==============================================================================
	pub(crate) fn note_reachable_items(&self, renderer: &ToonRenderer) {
		if !crate::core::reachableprogram::is_recording() {
			return;
		}
		if let Some(post_process) = self.post_process.borrow().as_ref() {
			post_process.mark_reachable_features();
		}
		let is_hair_shadow_drawn = self.is_hair_shadow_drawn();
		for item in &self.item_list {
			let is_drawn_caster = !item.is_transparent && !item.options.is_drawn_after_post_process && (is_shadow_caster(item) || is_character_shadow_caster(item));
			let hair_shadow_roles = (is_hair_shadow_drawn && is_hair_shadow_caster(item), is_hair_shadow_drawn && is_hair_shadow_receiver(item));
			renderer.note_reachable_shadows(&item.options, item.mesh, item.instance_buffer.map(|instance_buffer| instance_buffer.get_layout()), is_drawn_caster, hair_shadow_roles);
			if let Some(instance_buffer) = item.instance_buffer.filter(|_| !item.options.is_shadow_only) {
				let line_options = DrawQueue3D::read_line_surface_options(renderer, &item.options, false);
				ScreenOutline::note_reachable_instance_programs(&line_options, read_uv_motion(&item.options).is_some(), read_active_morph_weights(item.mesh, item.options.morph_weights).is_some(), instance_buffer.get_layout());
			}
		}
	}

	//==============================================================================
	/// 담은 것에 건 빛 묶음. (같은 것은 한 번, 렌더러의 기본 빛 묶음은 빼고, 셰이더 적기가 쓴다)
	//==============================================================================
	pub(crate) fn list_light_sets(&self) -> Vec<&'a ToonLightSet> {
		let mut light_set_list: Vec<&'a ToonLightSet> = Vec::new();
		for light_set in self.item_list.iter().filter_map(|item| item.options.light_set) {
			if !light_set_list.iter().any(|listed| std::ptr::eq(*listed, light_set)) {
				light_set_list.push(light_set);
			}
		}
		light_set_list
	}

	//==============================================================================
	/// 선의 판에 쓰일 갈래를 넣은 선의 판의 목록. (선의 판에 그려질 불투명한 것이 모프 타깃, 디졸브, 양면 재질, 알파 시험을 쓰고 선의 판 주인이 있음, 원본 readProgramRequests 의 lineProgramList)
	/// - 선의 판 주인은 화면 공간 바깥선, 없으면 모서리 어둠이나 깊이 림이나 반사하는 것이 있는 화면 공간 반사를 켠 후처리의 미리 그리기다. (원본 readLineSource)
	///
	/// # 돌려줌
	/// 변형 번호(LINE_VARIANT_ 비트의 합)의 목록. (같은 것은 한 번, 없으면 빈 목록)
	//==============================================================================
	pub(crate) fn read_line_program_list(&self, is_dissolve_paired: bool) -> Vec<usize> {
		let mut line_program_list: Vec<usize> = Vec::new();
		let has_line_source = self.screen_outline.borrow().is_some() || self.post_process.borrow().as_ref().is_some_and(|post_process| self.is_prepass_drawn(post_process));
		if !has_line_source {
			return line_program_list;
		}
		for item in self.item_list.iter() {
			// 선의 판에 그려지는 것은 재질의 DepthNormals 패스를 내는 것이다. (렌더러 없이 부르는 미리 짓기 길이라 그리기 줄을 그리는 ToonRenderer 의 셰이더, 곧 read_item_shader 가 주는 툰 셰이더로 본다)
			// 행렬 조각이 있는 인스턴스 꼴은 그 꼴의 프로그램을 처음 그릴 때 짓는다.
			if !is_depth_normals_drawn_with_shader(&read_item_shader(&item.options), item) || item.instance_buffer.is_some_and(|instance_buffer| !instance_buffer.get_layout().get_matrix_chunk().is_empty()) {
				continue;
			}
			let is_dissolve_given = (is_dissolve_paired && is_dissolvable_material(item.options.mesh_material)) || ToonDissolve::from_draw_options(&item.options).read_mode_index() != 0;
			let surface_variant = read_line_surface_variant(read_draw_cull_mode(&item.options), item.options.mesh_material, item.options.alpha_cutoff, read_uv_motion(&item.options).is_some(), item.options.screen_reflection, self.is_reflector_texture_found.get());
			let morph_variant = if item.mesh.get_morph().is_some() { LINE_VARIANT_MORPH } else { 0 };
			let dissolve_variant = if is_dissolve_given { LINE_VARIANT_DISSOLVE } else { 0 };
			for variant_index in [surface_variant, surface_variant | morph_variant, surface_variant | dissolve_variant, surface_variant | morph_variant | dissolve_variant] {
				if variant_index != 0 && !line_program_list.contains(&variant_index) {
					line_program_list.push(variant_index);
				}
			}
		}
		line_program_list
	}

	//==============================================================================
	/// 선의 판 주인의 갈래를 넣은 선의 판 프로그램 미리 짓기. (렌더러의 prewarm_draw_queue 가 부른다, 원본 prepareLineProgram 과 startLineProgramBuild, 목록은 read_line_program_list)
	/// - is_deferred 면 컴파일만 맡기고 처음 그런 그리기가 끝내 쓴다. 아니면 이 호출 안에서 짓는다. 이미 지었거나 맡겼으면 하지 않는다.
	/// - 모서리 어둠의 미리 그리기는 처음 읽을 때 지어지니 목록이 비었으면 읽지 않는다. (갈래를 쓰는 것이 없는 장면은 예전 그대로)
	//==============================================================================
	pub(crate) fn prepare_line_programs(&self, gl: &GlContext, line_program_list: &[usize], is_deferred: bool) {
		if line_program_list.is_empty() {
			return;
		}
		let prepare = |screen_outline: &mut ScreenOutline| {
			for variant_index in line_program_list.iter() {
				if is_deferred {
					screen_outline.start_line_program_build(gl, *variant_index);
				}
				else {
					screen_outline.prepare_line_program(gl, *variant_index);
				}
			}
		};
		if let Some(screen_outline) = self.screen_outline.borrow_mut().as_mut() {
			prepare(screen_outline);
			return;
		}
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			if self.is_prepass_drawn(post_process) {
				if let Ok(prepass) = post_process.get_ambient_occlusion_prepass(gl) {
					prepare(prepass);
				}
			}
		}
	}

	//==============================================================================
	/// 그림자 깊이 그리기. (재질의 ShadowCaster 패스로 드리우는 불투명한 것만, 앞의 프레임버퍼와 뷰포트는 되돌린다)
	/// - shadow_map.set_update_mode 의 갱신 방식을 따른다. (기본 OnChange 는 빛과 드리우개가 그대로면 그리지 않는다)
	/// - 판에 캐릭터 칸이 있으면 casts_character_shadow 를 켠 것을 그 칸에도 그린다. (칸마다 바뀐 것을 따로 견준다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: ToonRenderer.
	/// - `shadow_map`: ShadowMap.
	//==============================================================================
	pub fn draw_shadows(&self, gl: &GlContext, renderer: &mut ToonRenderer, shadow_map: &ShadowMap) {
		// 렌더러가 해 그림자를 받지 않으면(품질 항목 ShadowEnabled 가 꺼짐, set_shadow_enabled(false)) 드리우개 패스를 건너뛴다. (판의 갱신 방식과 구운 판은 그대로)
		// 그림자 패스는 begin_frame 앞에 돌아 렌더러의 품질 따름을 먼저 건다. (같은 프레임의 받기와 같은 값, 바뀜 차례 번호가 같으면 아무것도 안 한다)
		renderer.follow_quality_settings();
		if !renderer.is_shadow_enabled() {
			return;
		}
		shadow_map.follow_quality_settings(gl);
		crate::core::frameprofiler::begin_gpu_scope(gl, "shadowMap");
		let mut light_key = Vec::with_capacity(24);
		light_key.extend_from_slice(&shadow_map.get_light_view_projection_matrix().elements);
		light_key.push(shadow_map.get_resolution() as f32);
		// 카메라 상대 렌더링의 그림자 패스는 f64 빛 이동으로 그린다. (f32 행렬이 같아도 큰 좌표의 작은 움직임에 다시 굽게)
		let is_camera_relative = renderer.is_camera_relative_rendering();
		light_key.push(if is_camera_relative { 1.0 } else { 0.0 });
		push_split_values(&mut light_key, if is_camera_relative { shadow_map.get_light_basis().translation } else { [0.0; 3] });
		self.draw_shadow_casters(gl, renderer, shadow_map.get_shadow_cache(), light_key, false, &|renderer: &mut ToonRenderer| {
			renderer.begin_shadow_pass(gl, shadow_map);
		}, &|renderer: &mut ToonRenderer, caster_index_list: &[usize], is_outer_drawn: bool| {
			self.draw_caster_list(gl, renderer, caster_index_list);
			if is_outer_drawn {
				self.draw_outer_casters(gl, renderer, false);
			}
		});
		if shadow_map.get_character_resolution() > 0 {
			let mut light_key = Vec::with_capacity(24);
			light_key.extend_from_slice(&shadow_map.get_character_light_view_projection_matrix().elements);
			light_key.push(shadow_map.get_character_resolution() as f32);
			light_key.push(if is_camera_relative { 1.0 } else { 0.0 });
			push_split_values(&mut light_key, if is_camera_relative { shadow_map.get_character_light_basis().translation } else { [0.0; 3] });
			self.draw_shadow_casters(gl, renderer, shadow_map.get_character_shadow_cache(), light_key, true, &|renderer: &mut ToonRenderer| {
				renderer.begin_character_shadow_pass(gl, shadow_map);
			}, &|renderer: &mut ToonRenderer, caster_index_list: &[usize], is_outer_drawn: bool| {
				self.draw_caster_list(gl, renderer, caster_index_list);
				if is_outer_drawn {
					self.draw_outer_casters(gl, renderer, true);
				}
			});
		}
		crate::core::frameprofiler::end_gpu_scope(gl);
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 깊이 그리기. (재질의 ShadowCaster 패스로 드리우는 불투명한 것을 아틀라스의 칸마다, 앞의 프레임버퍼와 뷰포트는 되돌린다)
	/// - shadow_atlas.set_update_mode 의 갱신 방식을 따른다. (기본 OnChange 는 빛과 드리우개가 그대로면 그리지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: ToonRenderer.
	/// - `shadow_atlas`: ShadowAtlas. (update_lights 를 부른 것)
	//==============================================================================
	pub fn draw_local_shadows(&self, gl: &GlContext, renderer: &mut ToonRenderer, shadow_atlas: &ShadowAtlas) {
		// 렌더러가 점광 그림자를 받지 않으면(품질 항목 LocalShadowEnabled 가 꺼짐, set_local_shadow_enabled(false)) 드리우개 패스를 건너뛴다.
		renderer.follow_quality_settings();
		if !renderer.is_local_shadow_enabled() {
			return;
		}
		shadow_atlas.follow_quality_settings(gl);
		crate::core::frameprofiler::begin_gpu_scope(gl, "localShadowMap");
		let tile_count = shadow_atlas.get_tile_count();
		let mut light_key = Vec::with_capacity(2 + tile_count * 25);
		light_key.push(shadow_atlas.get_resolution() as f32);
		let is_camera_relative = renderer.is_camera_relative_rendering();
		light_key.push(if is_camera_relative { 1.0 } else { 0.0 });
		for tile_index in 0..tile_count {
			let tile = shadow_atlas.get_tile(tile_index);
			light_key.extend_from_slice(&tile.view_projection_matrix.elements);
			light_key.push(tile.x as f32);
			light_key.push(tile.y as f32);
			light_key.push(tile.size as f32);
			push_split_values(&mut light_key, if is_camera_relative { tile.position } else { [0.0; 3] }); // f64 빛 자리. (카메라 상대 렌더링의 칸 원점)
		}
		self.draw_shadow_casters(gl, renderer, shadow_atlas.get_shadow_cache(), light_key, false, &|renderer: &mut ToonRenderer| {
			renderer.begin_shadow_atlas_pass(gl, shadow_atlas);
		}, &|renderer: &mut ToonRenderer, caster_index_list: &[usize], is_outer_drawn: bool| {
			for tile_index in 0..tile_count {
				renderer.set_shadow_atlas_tile(gl, shadow_atlas, tile_index);
				self.draw_caster_list(gl, renderer, caster_index_list);
				if is_outer_drawn {
					self.draw_outer_casters(gl, renderer, false);
				}
			}
		});
		crate::core::frameprofiler::end_gpu_scope(gl);
	}

	//==============================================================================
	/// 그림자 드리우개 그리기. (원본 drawShadowCasters, 그림자 판의 갱신 방식대로 다시 그리거나 건너뛴다, 재질의 ShadowCaster 패스로 드리우는 불투명한 것만)
	/// - EveryFrame: 판을 비우고 전부 그린다.
	/// - Interval: N 프레임마다(처음과 request_update 뒤에는 바로) 판을 비우고 전부 그린다. 사이의 프레임은 그리지 않는다.
	/// - OnChange: 드리우개를 담은 차례로 앞의 프레임과 견준다. SHADOW_STATIC_FRAME_COUNT 프레임 그대로인 것은 구운 판에 굽고,
	///   나머지(움직이는 것, 정점 조각이 있는 재질)는 매 프레임 구운 판을 판에 옮긴 뒤 그 위에 덧그린다.
	///   구운 것이 바뀌거나 빠지거나 새로 구울 것이 생기거나 request_update 를 부르면 다시 굽는다. 움직이는 것이 없고 판이 구운 판과 같으면 아무것도 그리지 않는다.
	///   빛 행렬이나 칸이 바뀐 프레임은 전부를 판에 바로 그리고, 빛이 멈춘 다음 프레임에 굽는다.
	///   깊이는 LEQUAL 로 가장 가까운 것이 남으므로 굽고 덧그린 판은 전부를 한 번에 그린 판과 같다.
	/// - is_character 는 이 칸에 드리우는 것을 고른다. (장면 칸과 점광 아틀라스는 casts_shadow, 캐릭터 칸은 casts_character_shadow, 줄 밖 드리우개도 같다)
	/// - draw_casters 의 마지막 인자는 줄 밖 드리우개까지 그리는지다. (구운 판에는 그리지 않는다)
	/// - 캐시는 RefCell 이라 그리기(begin_pass 가 begin_render 로 캐시를 빌린다) 전에 빌림을 놓는다.
	/// - 구운 판을 짓지 못하면(GL 오류) 그 프레임은 전부를 판에 바로 그린다. (원본은 짓기가 늘 된다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_shadow_casters(&self, gl: &GlContext, renderer: &mut ToonRenderer, shadow_cache: &RefCell<ShadowCache>, light_key: Vec<f32>, is_character: bool, begin_pass: &dyn Fn(&mut ToonRenderer), draw_casters: &dyn Fn(&mut ToonRenderer, &[usize], bool)) {
		let is_caster: fn(&DrawItem3D) -> bool = if is_character { is_character_shadow_caster } else { is_shadow_caster };
		let caster_index_list: Vec<usize> = self.read_opaque_index_list(gl, renderer).iter().copied().filter(|&item_index| is_caster(&self.item_list[item_index])).collect();
		let draw_pass = |renderer: &mut ToonRenderer, render_target: ShadowRenderTarget, index_list: &[usize]| {
			shadow_cache.borrow_mut().render_target = render_target;
			begin_pass(renderer);
			draw_casters(renderer, index_list, !matches!(render_target, ShadowRenderTarget::Cache));
			renderer.end_shadow_pass(gl);
		};
		let update_mode = shadow_cache.borrow().update_mode;
		match update_mode {
			ShadowUpdateMode::EveryFrame => {
				{
					let mut cache = shadow_cache.borrow_mut();
					cache.caster_record_list.clear();
					cache.light_key = None;
					cache.has_cache = false;
				}
				draw_pass(renderer, ShadowRenderTarget::Live, &caster_index_list);
				return;
			}
			ShadowUpdateMode::Interval => {
				let is_due = {
					let mut cache = shadow_cache.borrow_mut();
					let is_due = cache.is_update_requested || cache.frame_count % cache.update_interval as u64 == 0;
					cache.frame_count += 1;
					if is_due {
						cache.is_update_requested = false;
						cache.has_cache = false;
					}
					is_due
				};
				if is_due {
					draw_pass(renderer, ShadowRenderTarget::Live, &caster_index_list);
				}
				return;
			}
			ShadowUpdateMode::OnChange => {
			}
		}

		// 바뀔 때만. (드리우개를 담은 차례로 견준다, 정렬 차례는 재질 블록 같은 깊이에 닿지 않는 값으로도 바뀌어 그 차례로 견주면 바뀌지 않은 드리우개도 다르게 보인다)
		let mut static_index_list: Vec<usize> = Vec::new();
		let mut dynamic_index_list: Vec<usize> = Vec::new();
		let (is_light_changed, is_cache_stale) = {
			let mut cache_slot = shadow_cache.borrow_mut();
			let cache = &mut *cache_slot;
			let is_light_changed = cache.light_key.as_deref() != Some(light_key.as_slice());
			let mut is_cache_stale = cache.is_update_requested;
			cache.is_update_requested = false;
			cache.light_key = Some(light_key);
			let record_list = &mut cache.caster_record_list;
			if record_list.len() > caster_index_list.len() {
				is_cache_stale = is_cache_stale || record_list[caster_index_list.len()..].iter().any(|record| record.is_static);
				record_list.truncate(caster_index_list.len());
			}
			let mut is_static_caster_list = vec![false; self.item_list.len()];
			let mut caster_position = 0;
			for (item_index, item) in self.item_list.iter().enumerate() {
				if item.is_transparent || item.options.is_drawn_after_post_process || !is_caster(item) {
					continue;
				}
				if caster_position >= record_list.len() {
					record_list.push(ShadowCasterRecord::default());
				}
				let record = &mut record_list[caster_position];
				caster_position += 1;
				let is_vertex_animated = read_draw_material_base(&item.options).is_some_and(|material_base| !material_base.get_vertex_chunk().is_empty());
				let alpha_test_block = if read_draw_alpha_cutoff(&item.options) > 0.0 { renderer.read_material_block(gl, &item.options).1 } else { 0 };
				if write_caster_record(record, item, alpha_test_block) || is_vertex_animated {
					is_cache_stale = is_cache_stale || record.is_static;
					record.is_static = false;
					record.stable_frame_count = 0;
				}
				else {
					record.stable_frame_count += 1;
					if !record.is_static && record.stable_frame_count >= SHADOW_STATIC_FRAME_COUNT {
						record.is_static = true;
						is_cache_stale = true;
					}
				}
				is_static_caster_list[item_index] = record.is_static;
			}
			// 굽는 것과 덧그리는 것은 정렬 차례로 나눈다. (자동 인스턴싱으로 이어진 같은 것을 묶는다)
			for &item_index in caster_index_list.iter() {
				if is_static_caster_list[item_index] {
					static_index_list.push(item_index);
				}
				else {
					dynamic_index_list.push(item_index);
				}
			}
			if is_light_changed {
				cache.has_cache = false;
			}
			(is_light_changed, is_cache_stale)
		};
		if is_light_changed {
			// 빛이 바뀐 프레임은 전부를 판에 바로 그린다. (빛이 매 프레임 움직여도 굽고 옮기는 몫이 더 들지 않게, 구운 판은 빛이 멈춘 다음 프레임에 굽는다)
			draw_pass(renderer, ShadowRenderTarget::Live, &caster_index_list);
			return;
		}
		let has_cache = shadow_cache.borrow().has_cache;
		if is_cache_stale || (!has_cache && !static_index_list.is_empty()) {
			shadow_cache.borrow_mut().has_cache = !static_index_list.is_empty();
			if !static_index_list.is_empty() {
				draw_pass(renderer, ShadowRenderTarget::Cache, &static_index_list);
				if !shadow_cache.borrow().has_cache {
					// 구운 판을 짓지 못했다.
					draw_pass(renderer, ShadowRenderTarget::Live, &caster_index_list);
					return;
				}
			}
			shadow_cache.borrow_mut().is_depth_current = false;
		}
		let render_target = if shadow_cache.borrow().has_cache {
			ShadowRenderTarget::Copy
		}
		else {
			ShadowRenderTarget::Live
		};
		if !dynamic_index_list.is_empty() || self.has_outer_casters(is_character) {
			draw_pass(renderer, render_target, &dynamic_index_list);
			return;
		}
		if !shadow_cache.borrow().is_depth_current {
			draw_pass(renderer, render_target, &dynamic_index_list);
			shadow_cache.borrow_mut().is_depth_current = true;
		}
	}

	//==============================================================================
	/// 담은 것 그리기. (화면 공간 바깥선이 있으면 선의 판부터, begin_frame_with_camera 와 end_frame 을 스스로 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: ToonRenderer.
	/// - `camera`: Camera3D.
	//==============================================================================
	pub fn draw(&self, gl: &GlContext, renderer: &mut ToonRenderer, camera: &Camera3D) {
		crate::core::frameprofiler::begin_gpu_scope(gl, "toonDrawQueue");
		self.note_reachable_items(renderer);
		apply_engine_frame_time(renderer); // 셰이더 시간 애니메이션의 프레임 시각. (엔진이 없으면 렌더러 값 그대로)
		let is_ambient_occlusion_applied = if renderer.is_camera_relative_rendering() {
			// 카메라 상대 렌더링이면 선의 판, 모서리 어둠, 비치는 것의 깊이, 후처리 뒤 그리기도 렌더러와 같은 상대 보기와 원점(카메라 눈)으로 한다.
			let eye_position = camera.get_eye_position();
			let render_origin = [eye_position.x, eye_position.y, eye_position.z];
			let relative_view_matrix = camera.get_relative_view_matrix();
			let projection_matrix = camera.get_projection_matrix();
			self.prepare_hair_shadow(gl, renderer, &relative_view_matrix, &projection_matrix, Some(render_origin));
			self.draw_line_ids(gl, renderer, &relative_view_matrix, &projection_matrix, Some(render_origin));
			let is_ambient_occlusion_applied = self.draw_ambient_occlusion(gl, renderer, &relative_view_matrix, &projection_matrix, Some(render_origin));
			renderer.begin_frame_with_camera(gl, camera);
			let relative_view_elements = relative_view_matrix.read_elements();
			self.draw_stages(gl, renderer, &|position: [f64; 3]| read_relative_view_depth(&relative_view_elements, render_origin, position));
			self.schedule_after_post_process(gl, renderer, &relative_view_matrix, &projection_matrix, Some(&camera.get_relative_view_projection_matrix()), Some(render_origin));
			is_ambient_occlusion_applied
		}
		else {
			self.prepare_hair_shadow(gl, renderer, &camera.get_view_matrix(), &camera.get_projection_matrix(), None);
			self.draw_line_ids(gl, renderer, &camera.get_view_matrix(), &camera.get_projection_matrix(), None);
			let is_ambient_occlusion_applied = self.draw_ambient_occlusion(gl, renderer, &camera.get_view_matrix(), &camera.get_projection_matrix(), None);
			renderer.begin_frame_with_camera(gl, camera);
			self.draw_stages(gl, renderer, &|position: [f64; 3]| camera.read_view_depth(position[0], position[1], position[2]));
			self.schedule_after_post_process(gl, renderer, &camera.get_view_matrix(), &camera.get_projection_matrix(), Some(&camera.get_view_projection_matrix()), None);
			is_ambient_occlusion_applied
		};
		renderer.end_frame(gl);
		if is_ambient_occlusion_applied {
			renderer.set_ambient_occlusion_texture(None, 0.0);
		}
		crate::core::frameprofiler::end_gpu_scope(gl);
	}

	//==============================================================================
	/// 보기와 투영 행렬로 담은 것 그리기. (Camera3D 없이, begin_frame_with_matrices 와 end_frame 을 스스로 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: ToonRenderer.
	/// - `view_matrix`: 보기 행렬.
	/// - `projection_matrix`: 투영 행렬.
	//==============================================================================
	pub fn draw_with_matrices(&self, gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		crate::core::frameprofiler::begin_gpu_scope(gl, "toonDrawQueue");
		self.note_reachable_items(renderer);
		apply_engine_frame_time(renderer); // 셰이더 시간 애니메이션의 프레임 시각. (엔진이 없으면 렌더러 값 그대로)
		let is_ambient_occlusion_applied = if renderer.is_camera_relative_rendering() {
			let (relative_view_matrix, render_origin) = read_relative_view(view_matrix);
			self.prepare_hair_shadow(gl, renderer, &relative_view_matrix, projection_matrix, Some(render_origin));
			self.draw_line_ids(gl, renderer, &relative_view_matrix, projection_matrix, Some(render_origin));
			let is_ambient_occlusion_applied = self.draw_ambient_occlusion(gl, renderer, &relative_view_matrix, projection_matrix, Some(render_origin));
			renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
			let relative_view_elements = relative_view_matrix.read_elements();
			self.draw_stages(gl, renderer, &|position: [f64; 3]| read_relative_view_depth(&relative_view_elements, render_origin, position));
			self.schedule_after_post_process(gl, renderer, &relative_view_matrix, projection_matrix, None, Some(render_origin));
			is_ambient_occlusion_applied
		}
		else {
			self.prepare_hair_shadow(gl, renderer, view_matrix, projection_matrix, None);
			self.draw_line_ids(gl, renderer, view_matrix, projection_matrix, None);
			let is_ambient_occlusion_applied = self.draw_ambient_occlusion(gl, renderer, view_matrix, projection_matrix, None);
			renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
			let elements = view_matrix.read_elements();
			self.draw_stages(gl, renderer, &|position: [f64; 3]| -(elements[2] * position[0] + elements[6] * position[1] + elements[10] * position[2] + elements[14]));
			self.schedule_after_post_process(gl, renderer, view_matrix, projection_matrix, None, None);
			is_ambient_occlusion_applied
		};
		renderer.end_frame(gl);
		if is_ambient_occlusion_applied {
			renderer.set_ambient_occlusion_texture(None, 0.0);
		}
		crate::core::frameprofiler::end_gpu_scope(gl);
	}

	//==============================================================================
	/// 프로브가 찍는 보기로 담은 것 그리기. (원본 drawProbeView, ReflectionProbeGroup::update 와 LightProbeGroup::update 의 콜백 안에서 부른다)
	/// - 렌더러가 이미 연 프레임에 그린다. (begin_frame 과 end_frame 을 부르지 않는다) 화면 공간 바깥선, 모서리 어둠, 후처리와 후처리 뒤 그리기는 화면의 것이라 하지 않는다.
	/// - 단계 콜백(add_pass)은 부른다. 막힌 프로브를 가리는 뒷면 패스에서는 콜백과 비치는 것과 하늘을 건너뛴다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 콜백이 받은 ToonRenderer.
	/// - `view`: 콜백이 받은 보기.
	///
	/// # 예제
	/// 배경만 담은 줄로 반사 프로브 찍기
	/// ```rust,no_run
	/// use vanilla::{DrawQueue3D, GlContext, ReflectionProbeGroup, ToonRenderer};
	///
	/// fn capture(gl: &GlContext, renderer: &mut ToonRenderer, probe_group: &ReflectionProbeGroup, static_queue: &DrawQueue3D) -> bool {
	/// 	probe_group.update(gl, renderer, |renderer, view| static_queue.draw_probe_view(gl, renderer, view), usize::MAX)
	/// }
	/// ```
	//==============================================================================
	pub fn draw_probe_view(&self, gl: &GlContext, renderer: &mut ToonRenderer, view: &ProbeCaptureView) {
		apply_engine_frame_time(renderer);
		self.release_depth_rim();
		self.release_screen_reflection();
		self.subsurface_projection_matrix.set(None);
		self.hair_shadow_frame.set(None);
		let elements = view.view_matrix.read_elements();
		let eye_position = view.position;
		self.draw_stages(gl, renderer, &|position: [f64; 3]| -(elements[2] * (position[0] - eye_position[0]) + elements[6] * (position[1] - eye_position[1]) + elements[10] * (position[2] - eye_position[2])));
	}

	//==============================================================================
	/// 맡긴 후처리를 마치며 후처리 뒤 그리기. (맡긴 PostProcessStack 의 end 를 부르고, 그 후처리 뒤 자리에서 보낸 것을 그린다)
	/// - draw 가 보낸 것(꼴의 is_drawn_after_post_process)이나 단계 AfterPostProcess 콜백이 있으면 후처리에 자리를 넣는다. 이 함수가 end 를 부르며 그 자리에서
	///   단계 콜백 → 불투명한 것 → 비치는 것 차례로 렌더러를 화면 색 출력(set_hdr_output(false))으로 두고 draw 때의 보기 투영 행렬로 그린 뒤 되돌린다.
	/// - 보낸 것이 없으면 후처리의 end 와 같다. (화면과 비용이 그대로) 후처리를 맡기지 않았으면 아무것도 하지 않는다. (보낸 것은 draw 가 이미 그 프레임 끝에 그렸다)
	/// - 러스트 판에만 있다. 원본은 줄이 렌더러를 쥐고 후처리에 콜백을 넣어 postProcess.end 가 부른다. 러스트 판의 줄은 후처리를 빌려 쥐어 줄이 사는 동안 후처리의 end 를 따로 부를 수 없고,
	///   후처리는 렌더러와 담은 모형을 빌린 콜백을 쥘 수 없다. (줄 없이 후처리의 end 로 마치면 보낸 것은 그리지 않고 알린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: draw 에 넘긴 ToonRenderer.
	/// - `output_framebuffer`: 낼 프레임버퍼. (None 이면 화면, PostProcessStack::end 와 같다)
	/// - `viewport`: [x, y, 너비, 높이] 낼 자리. (PostProcessStack::end 와 같다)
	///
	/// # 예제
	/// 표시만 후처리 뒤 자리로 보내 톤매핑 없이 늘 위에 그리기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, DrawQueue3D, DrawStage3D, ToonPartOptions, PostProcessStack, PostProcessStackOptions, ToonRenderer, Vector3};
	///
	/// fn draw_marker_on_top(gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
	/// 	post_process.set_exposure(1.4);
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_hdr_output(post_process.get_use_float_color());
	/// 	let mut box_builder = MeshBuilder::new();
	/// 	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#80a0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let box_mesh = renderer.create_mesh(gl, &box_builder.read_arrays()).ok_or("box mesh")?;
	/// 	let mut marker_builder = MeshBuilder::new();
	/// 	marker_builder.add_part(&create_sphere_geometry(0.15, 16, 12, std::f64::consts::PI), &Matrix4::create_identity(), "#ffcc00", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let marker_mesh = renderer.create_mesh(gl, &marker_builder.read_arrays()).ok_or("marker mesh")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 50.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	post_process.begin(gl, [0.1, 0.12, 0.16]);
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.set_post_process(Some(&mut post_process));
	/// 	queue.add_mesh(&box_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	queue.add_mesh(&marker_mesh, &Matrix4::create_translation(0.0, 0.0, -0.8), ToonDrawOptions { is_drawn_after_post_process: true, ..ToonDrawOptions::default() });
	/// 	queue.add_pass(DrawStage3D::AfterPostProcess, |pass_gl: &GlContext, _pass_renderer: &mut ToonRenderer| {
	/// 		unsafe {
	/// 			pass_gl.clear(glow::DEPTH_BUFFER_BIT);
	/// 		}
	/// 	});
	/// 	queue.draw(gl, &mut renderer, &camera);
	/// 	queue.end_post_process(gl, &mut renderer, None, [0, 0, width, height]);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn end_post_process(&self, gl: &GlContext, renderer: &mut ToonRenderer, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4]) {
		let post_process_slot = self.post_process.borrow();
		let Some(post_process) = post_process_slot.as_ref() else {
			return;
		};
		let mut draw_queue_pass = |pass_gl: &GlContext, _output: ToonViewOutput| {
			self.draw_after_post_process_frame(pass_gl, renderer);
		};
		post_process.end_with_draw_queue_pass(gl, output_framebuffer, viewport, Some(&mut draw_queue_pass));
	}

	//==============================================================================
	/// 맡긴 툰 후처리 반환. (원본 getPostProcess, 줄이 빌려 쥔 동안 읽을 때)
	///
	/// # 돌려줌
	/// 맡긴 후처리를 읽는 빌림. 맡기지 않았으면 None. (든 동안 줄은 그리지 못한다)
	///
	/// # 예제
	/// 그리기 줄이 후처리 뒤 자리를 넣었는지 보기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, GlContext, Matrix4, ToonDrawOptions, DrawQueue3D, ToonMesh, PostProcessStack, ToonRenderer};
	///
	/// fn read_pass_count(gl: &GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, marker_mesh: &ToonMesh, camera: &Camera3D) -> usize {
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.set_post_process(Some(post_process));
	/// 	queue.add_mesh(marker_mesh, &Matrix4::create_identity(), ToonDrawOptions { is_drawn_after_post_process: true, ..ToonDrawOptions::default() });
	/// 	queue.draw(gl, renderer, camera);
	/// 	let pass_count = queue.get_post_process().map_or(0, |post_process| post_process.get_after_post_process_pass_count());
	/// 	queue.end_post_process(gl, renderer, None, [0, 0, 640, 360]);
	/// 	pass_count
	/// }
	/// ```
	//==============================================================================
	pub fn get_post_process(&self) -> Option<std::cell::Ref<'_, PostProcessStack>> {
		std::cell::Ref::filter_map(self.post_process.borrow(), |post_process| post_process.as_deref()).ok()
	}

	//==============================================================================
	/// 후처리 뒤 그리기 맡기기. (원본 scheduleAfterPostProcess, draw 가 단계를 다 그린 뒤 부른다, 보낸 모형도 단계 콜백도 없으면 아무것도 하지 않음)
	/// - 후처리를 맡겼으면 보기와 보기 투영 행렬을 복사해 두고 후처리에 자리를 넣는다. (end_post_process 가 draw_after_post_process_frame 을 부른다)
	/// - 맡기지 않았으면 이 프레임의 맨 끝에 바로 그린다.
	/// - view_projection_matrix 는 이 프레임을 그린 보기 투영 행렬이다. (None 이면 투영 x 보기)
	//==============================================================================
	fn schedule_after_post_process(&self, gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, view_projection_matrix: Option<&Matrix4>, render_origin: Option<[f64; 3]>) {
		if self.after_post_process_item_count == 0 && !self.has_after_post_process_pass {
			return;
		}
		let post_process_slot = self.post_process.borrow();
		let Some(post_process) = post_process_slot.as_ref() else {
			drop(post_process_slot);
			self.draw_after_post_process_items(gl, renderer, &view_matrix.read_elements(), render_origin.unwrap_or([0.0; 3]));
			return;
		};
		self.after_post_process_render_origin.set(render_origin);
		let stored_view_projection_matrix = match view_projection_matrix {
			Some(view_projection_matrix) => {
				*view_projection_matrix
			}
			None => {
				let mut multiplied_matrix = *projection_matrix;
				multiplied_matrix.multiply(view_matrix);
				multiplied_matrix
			}
		};
		self.after_post_process_matrices.set((*view_matrix, stored_view_projection_matrix));
		if !post_process.has_draw_queue_pass() {
			post_process.add_draw_queue_pass();
		}
	}

	//==============================================================================
	/// 후처리 뒤 그리기 프레임. (원본 drawAfterPostProcessFrame, 후처리의 end 가 끝 화면 판과 씬 깊이를 묶고 부른다)
	/// - 렌더러를 화면 색 출력(set_hdr_output(false))으로 두고 draw 때의 보기 투영 행렬로 프레임을 열어 보낸 것을 그린 뒤 되돌린다.
	//==============================================================================
	fn draw_after_post_process_frame(&self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let is_hdr_output = renderer.is_hdr_output();
		renderer.set_hdr_output(false);
		let (view_matrix, view_projection_matrix) = self.after_post_process_matrices.get();
		let render_origin = self.after_post_process_render_origin.get();
		renderer.begin_frame_with_render_origin(gl, &view_projection_matrix, render_origin);
		self.draw_after_post_process_items(gl, renderer, &view_matrix.read_elements(), render_origin.unwrap_or([0.0; 3]));
		renderer.end_frame(gl);
		renderer.set_hdr_output(is_hdr_output);
	}

	//==============================================================================
	/// 후처리 뒤 그리기로 보낸 것 그리기. (원본 drawAfterPostProcessItems, 프레임 안에서, 단계 AfterPostProcess 콜백 → 불투명한 것 담은 차례 → 비치는 것 먼 것부터)
	/// - 비치는 것은 장면처럼 묶음(group)을 한 덩어리로 가운데 깊이로 정렬하고, 깊이 먼저(is_depth_prepassed)가 있으면 깊이만 먼저 그린다.
	/// - view_elements 는 보기 행렬의 원소다. (비치는 것의 보기 깊이)
	//==============================================================================
	fn draw_after_post_process_items(&self, gl: &GlContext, renderer: &mut ToonRenderer, view_elements: &[f64; 16], render_origin: [f64; 3]) {
		self.run_passes(gl, renderer, DrawStage3D::AfterPostProcess);
		if self.after_post_process_item_count == 0 {
			return;
		}
		let mut transparent_count = 0;
		for item in self.item_list.iter() {
			if !item.options.is_drawn_after_post_process {
				continue;
			}
			if item.is_transparent {
				transparent_count += 1;
				continue;
			}
			DrawQueue3D::draw_item(gl, renderer, item);
		}
		if transparent_count == 0 {
			return;
		}
		let mut entry_list: Vec<TransparentEntry3D> = Vec::new();
		let mut group_table: HashMap<u32, usize> = HashMap::new();
		for (item_index, item) in self.item_list.iter().enumerate() {
			if !item.options.is_drawn_after_post_process || !item.is_transparent {
				continue;
			}
			let depth = read_relative_view_depth(view_elements, render_origin, item.depth_position);
			match item.options.group {
				Some(group) => {
					let entry_index = *group_table.entry(group).or_insert_with(|| {
						entry_list.push(TransparentEntry3D { depth_sum: 0.0, item_index_list: Vec::new(), is_depth_prepassed: false, render_queue: i32::MAX });
						entry_list.len() - 1
					});
					let entry = &mut entry_list[entry_index];
					entry.depth_sum += depth;
					entry.item_index_list.push(item_index);
					entry.is_depth_prepassed = entry.is_depth_prepassed || item.options.is_depth_prepassed;
					entry.render_queue = entry.render_queue.min(read_item_render_queue(item));
				}
				None => {
					entry_list.push(TransparentEntry3D { depth_sum: depth, item_index_list: vec![item_index], is_depth_prepassed: item.options.is_depth_prepassed, render_queue: read_item_render_queue(item) });
				}
			}
		}
		let read_entry_depth = |entry: &TransparentEntry3D| entry.depth_sum / entry.item_index_list.len() as f64;
		entry_list.sort_by(|first, second| first.render_queue.cmp(&second.render_queue).then_with(|| read_entry_depth(second).total_cmp(&read_entry_depth(first))));
		unsafe {
			crate::core::glstatecache::depth_mask(gl, false);
		}
		for entry in entry_list.iter() {
			if entry.is_depth_prepassed {
				self.draw_depth_prepass(gl, renderer, entry);
			}
			for item_index in entry.item_index_list.iter() {
				let item = &self.item_list[*item_index];
				DrawQueue3D::draw_item(gl, renderer, item);
			}
		}
		unsafe {
			crate::core::glstatecache::depth_mask(gl, true);
		}
	}

	//==============================================================================
	/// 선의 판을 그리는 영역으로 뷰포트 맞추기. (원본 applyLineViewport, 화면 사각형이 있으면 그 사각형, 없으면 그대로)
	///
	/// # 돌려줌
	/// 부르기 전의 뷰포트. (부르는 쪽이 되돌린다)
	//==============================================================================
	fn apply_line_viewport(gl: &GlContext, renderer: &ToonRenderer) -> [i32; 4] {
		let mut viewport = [0i32; 4];
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			if let Some(screen_rect) = renderer.get_screen_rect() {
				let left = screen_rect.position.x.floor() as i32;
				let bottom = (viewport[3] as f64 - screen_rect.position.y - screen_rect.size.y).floor() as i32;
				crate::core::glstatecache::viewport(gl, viewport[0] + left, viewport[1] + bottom, (screen_rect.size.x.round() as i32).max(1), (screen_rect.size.y.round() as i32).max(1));
			}
		}
		viewport
	}

	//==============================================================================
	/// 깊이 림 그리기 준비. (원본 prepareDepthRim 과 applyDepthRimStrength, 선의 판의 보기와 투영을 적고 그리기마다의 세기를 선 번호에 건다, 꺼졌으면 적지 않는다)
	/// - 세기는 꼴의 depth_rim_strength 다. 1 이면 걸지 않고, 건 것은 앞의 세기를 적어 그린 뒤 되돌린다.
	/// - 인스턴스마다 번호가 있으면 그 번호마다 건다. 인스턴스 버퍼의 instanceLineId 칸은 GPU 에 있어 읽지 못한다. (PostProcessStack::set_depth_rim_line_strength 로 준다)
	/// - LOD 교차 페이드로 혼자 나타나거나 사라지는 것은 보이는 몫을 곱한다. (선의 판은 디더를 하지 않는다) 두 단계가 서로 바뀌는 것(부호만 다른 짝이 있는 것)은 둘을 합쳐 다 덮으니 그대로다.
	/// - 원본은 선의 판을 그리는 고리에서 걸고, 러스트는 그 고리가 후처리의 미리 그리기를 빌리고 있어 그 앞에서 따로 돈다.
	//==============================================================================
	fn prepare_depth_rim(&self, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		self.release_depth_rim();
		let mut post_process_slot = self.post_process.borrow_mut();
		let Some(post_process) = post_process_slot.as_mut().filter(|post_process| post_process.is_depth_rim_enabled()) else {
			return;
		};
		self.depth_rim_matrices.set(Some((*view_matrix, *projection_matrix)));
		let lod_fade_list: Vec<f64> = self.item_list.iter().map(|item| read_lod_fade(item.options.lod_fade)).filter(|lod_fade| *lod_fade < 1.0).collect();
		let mut line_strengths = self.depth_rim_line_strengths.borrow_mut();
		for (item_index, item) in self.item_list.iter().enumerate() {
			if !is_depth_normals_drawn(item) {
				continue;
			}
			let strength = item.options.depth_rim_strength * DrawQueue3D::read_lod_fade_share(item, &lod_fade_list);
			if strength == 1.0 {
				continue;
			}
			DrawQueue3D::visit_line_ids(item, item_index, |line_id| {
				line_strengths.push((line_id, post_process.get_depth_rim_line_strength(line_id)));
				post_process.set_depth_rim_line_strength(line_id, strength);
			});
		}
	}

	//==============================================================================
	/// LOD 교차 페이드로 보이는 몫 읽기. (원본 readLodFadeShare, 선의 판은 디더를 하지 않는다, lod_fade_list 는 담은 것 가운데 1 보다 작은 값들)
	/// - 혼자 나타나거나 사라지는 것은 보이는 몫이다. 두 단계가 서로 바뀌는 것(부호만 다른 짝이 있는 것)은 둘을 합쳐 다 덮으니 1 이다.
	//==============================================================================
	fn read_lod_fade_share(item: &DrawItem3D, lod_fade_list: &[f64]) -> f64 {
		let lod_fade = read_lod_fade(item.options.lod_fade);
		if lod_fade < 1.0 && !lod_fade_list.contains(&-lod_fade) {
			return if lod_fade >= 0.0 { lod_fade } else { 1.0 + lod_fade };
		}
		1.0
	}

	//==============================================================================
	/// 그리기 하나가 쓰는 선 번호마다 부르기. (원본 visitLineIds, 인스턴스마다 번호가 있으면 그 번호마다, 없는 것은 그리기의 번호로 한 번)
	//==============================================================================
	fn visit_line_ids(item: &DrawItem3D, item_index: usize, mut callback: impl FnMut(u32)) {
		let line_id = item.options.line_id.unwrap_or(item_index as u32 % SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1);
		let Some(instance_list) = item.instance_list else {
			callback(line_id);
			return;
		};
		let mut is_line_id_used = false;
		for instance in instance_list.iter() {
			if let Some(instance_line_id) = instance.line_id {
				callback(instance_line_id);
			}
			else if !is_line_id_used {
				is_line_id_used = true;
				callback(line_id);
			}
		}
	}

	//==============================================================================
	/// 후처리의 미리 그리기로 선의 판을 그리는지. (모서리 어둠이나 깊이 림이나 반사하는 것이 있는 화면 공간 반사를 켰을 때, 화면 공간 바깥선이 없는 줄이 본다, 원본 readLineSource)
	//==============================================================================
	fn is_prepass_drawn(&self, post_process: &PostProcessStack) -> bool {
		post_process.is_ambient_occlusion_enabled() || post_process.is_depth_rim_enabled() || self.is_screen_reflection_drawn(post_process)
	}

	//==============================================================================
	/// 화면 공간 반사를 그릴 줄인지. (원본 isScreenReflectionDrawn, 후처리가 켰고, 담은 것이나 후처리의 선 번호 표에 반사하는 것이 있을 때)
	/// - 담은 것은 draw_line_ids 가 프레임마다 한 번 본다. (read_reflectors, 켰을 때만)
	//==============================================================================
	fn is_screen_reflection_drawn(&self, post_process: &PostProcessStack) -> bool {
		self.screen_reflection_matrices.get().is_some() || (post_process.is_screen_reflection_enabled() && (self.is_reflector_found.get() || post_process.get_screen_reflection_line_count() > 0))
	}

	//==============================================================================
	/// 담은 것마다 반사 꼴 읽기. (원본 readReflectors, 꼴의 screen_reflection 이나 재질의 금속과 거칠기, 꺼졌으면 앞의 것을 지우기만 한다)
	/// - 재질로 정한 Lit 은 몸이 환경 반사의 몫을 알파에 적고 섞기가 그것을 바꾼다. (바꾸기 길) 알파가 덮은 몫인 알파 출력과, 그 키워드가 없는 셰이더는 덮기 길이다.
	//==============================================================================
	fn read_reflectors(&self) {
		let post_process_slot = self.post_process.borrow();
		let post_process = post_process_slot.as_ref().filter(|post_process| post_process.is_screen_reflection_enabled());
		self.is_reflector_texture_found.set(false);
		if post_process.is_none() && !self.is_reflector_found.get() {
			return;
		}
		let maximum_roughness = post_process.map_or(0.0, |post_process| post_process.get_screen_reflection().maximum_roughness);
		let is_alpha_free = post_process.is_some_and(|post_process| !post_process.is_alpha_output_enabled());
		let mut is_reflector_found = false;
		let mut is_reflection_share_found = false;
		let mut is_reflector_texture_found = false;
		for item in self.item_list.iter() {
			let mut reflector = if post_process.is_some() && is_depth_normals_drawn(item) { read_draw_reflector(&item.options, maximum_roughness) } else { None };
			if let Some(reflector) = reflector.as_mut().filter(|reflector| reflector.fade > 0.0 && is_alpha_free && read_item_shader(&item.options).read_scene_keyword_bit(REFLECTION_SHARE_KEYWORD) != 0) {
				reflector.is_exchanged = true;
				reflector.coverage = reflector.fade;
				is_reflection_share_found = true;
			}
			is_reflector_found = is_reflector_found || reflector.is_some();
			is_reflector_texture_found = is_reflector_texture_found || reflector.is_some_and(|reflector| reflector.texture_mode > 0.0);
			item.reflector.set(reflector);
		}
		self.is_reflector_found.set(is_reflector_found);
		self.is_reflector_texture_found.set(is_reflector_texture_found);
		self.is_reflection_share_found.set(is_reflection_share_found);
	}

	//==============================================================================
	/// 화면 공간 반사 그리기 준비. (원본 prepareScreenReflection 과 applyScreenReflection, 선의 판의 보기와 투영을 적고 그리기마다의 반사 꼴을 선 번호에 건다, 그리지 않을 줄이면 적지 않는다)
	/// - 값을 주지 않고 재질도 반사하지 않는 그리기는 걸지 않는다. (게임이 set_screen_reflection_line_strength 로 준 번호가 남는다) 0 을 준 그리기는 지운다.
	/// - LOD 교차 페이드로 혼자 나타나거나 사라지는 것은 보이는 몫을 곱한다.
	/// - 원본은 선의 판을 그리는 고리에서 걸고, 러스트는 그 고리가 후처리의 미리 그리기를 빌리고 있어 그 앞에서 따로 돈다. (깊이 림과 같다)
	//==============================================================================
	fn prepare_screen_reflection(&self, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		self.release_screen_reflection();
		self.read_reflectors();
		let mut post_process_slot = self.post_process.borrow_mut();
		let Some(post_process) = post_process_slot.as_mut().filter(|post_process| self.is_screen_reflection_drawn(post_process)) else {
			return;
		};
		self.screen_reflection_matrices.set(Some((*view_matrix, *projection_matrix)));
		let lod_fade_list: Vec<f64> = self.item_list.iter().map(|item| read_lod_fade(item.options.lod_fade)).filter(|lod_fade| *lod_fade < 1.0).collect();
		for (item_index, item) in self.item_list.iter().enumerate() {
			if !is_depth_normals_drawn(item) || (item.reflector.get().is_none() && item.options.screen_reflection.is_none()) {
				continue;
			}
			let share = DrawQueue3D::read_lod_fade_share(item, &lod_fade_list);
			let reflector = item.reflector.get().map(|reflector| ScreenReflector { reflectance: reflector.reflectance.map(|value| value * share), coverage: reflector.coverage * share, grazing: reflector.grazing * share, ..reflector });
			DrawQueue3D::visit_line_ids(item, item_index, |line_id| post_process.hold_screen_reflection_line(line_id, reflector));
		}
	}

	//==============================================================================
	/// 표면 아래 흐림 그리기. (원본 drawSubsurfaceScattering, 불투명한 몸 뒤, 앞머리 그림자와 하늘 앞, 후처리가 켰고 담은 것에 흐림을 받는 재질이 있을 때만, 프로브가 찍는 보기에서는 하지 않는다)
	/// - 피부를 셰이더의 Subsurface 패스로 한 번 더 그려 확산 조도를 받고, 후처리가 흐려 씬에 더한다. (SubsurfaceScatteringPass)
	//==============================================================================
	fn draw_subsurface_scattering(&self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let Some(projection_matrix) = self.subsurface_projection_matrix.take() else {
			return;
		};
		let opaque_index_list = self.read_opaque_index_list(gl, renderer);
		if !opaque_index_list.iter().any(|item_index| is_subsurface_scattered(&self.item_list[*item_index])) || !self.post_process.borrow_mut().as_mut().is_some_and(|post_process| post_process.begin_subsurface_scattering(gl, &projection_matrix)) {
			return;
		}
		renderer.apply_frame_state(gl);
		renderer.set_mesh_body_pass(ShaderPass::Subsurface);
		for item in opaque_index_list.iter().map(|item_index| &self.item_list[*item_index]).filter(|item| is_subsurface_scattered(item)) {
			DrawQueue3D::draw_item(gl, renderer, item);
		}
		renderer.set_mesh_body_pass(ShaderPass::Forward);
		let projected_height = renderer.get_screen_rect().map(|screen_rect| screen_rect.size.y);
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			post_process.end_subsurface_scattering(gl, &projection_matrix, projected_height);
		}
		renderer.apply_frame_state(gl);
	}

	//==============================================================================
	/// 화면 공간 반사 그리기. (원본 drawScreenReflection, 불투명한 것과 하늘 뒤, 깊이 림과 바깥선 앞, draw_line_ids 가 준비한 프레임만, 프로브가 찍는 보기에서는 하지 않는다)
	//==============================================================================
	fn draw_screen_reflection(&self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let Some((view_matrix, projection_matrix)) = self.screen_reflection_matrices.get() else {
			return;
		};
		let viewport = DrawQueue3D::apply_line_viewport(gl, renderer);
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			match self.screen_outline.borrow().as_ref() {
				Some(screen_outline) => {
					post_process.draw_screen_reflection(gl, screen_outline.get_line_target(), &view_matrix, &projection_matrix);
				}
				None => {
					post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix);
				}
			}
		}
		unsafe {
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
		}
		self.release_screen_reflection();
		renderer.apply_frame_state(gl);
	}

	//==============================================================================
	/// 화면 공간 반사 준비 풀기. (원본 releaseScreenReflection, 선 번호에 건 값을 되돌리고 적어 둔 행렬을 비운다)
	//==============================================================================
	fn release_screen_reflection(&self) {
		if self.screen_reflection_matrices.take().is_none() {
			return;
		}
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			post_process.release_screen_reflection_lines();
		}
	}

	//==============================================================================
	/// 깊이 림 그리기. (원본 drawDepthRim, 불투명한 것과 하늘 뒤, 바깥선 앞, draw_line_ids 가 준비한 프레임만, 프로브가 찍는 보기에서는 하지 않는다)
	//==============================================================================
	fn draw_depth_rim(&self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let Some((view_matrix, projection_matrix)) = self.depth_rim_matrices.get() else {
			return;
		};
		let viewport = DrawQueue3D::apply_line_viewport(gl, renderer);
		let sun_direction = Some(renderer.get_light_set().get_light_environment().get_sun_direction());
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			match self.screen_outline.borrow().as_ref() {
				Some(screen_outline) => {
					post_process.draw_depth_rim(gl, screen_outline.get_line_target(), &view_matrix, &projection_matrix, sun_direction);
				}
				None => {
					post_process.draw_depth_rim_with_prepass(gl, &view_matrix, &projection_matrix, sun_direction);
				}
			}
		}
		unsafe {
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
		}
		self.release_depth_rim();
		renderer.apply_frame_state(gl);
	}

	//==============================================================================
	/// 깊이 림 준비 풀기. (원본 releaseDepthRim, 선 번호에 건 세기를 되돌리고 적어 둔 행렬을 비운다)
	//==============================================================================
	fn release_depth_rim(&self) {
		let mut line_strengths = self.depth_rim_line_strengths.borrow_mut();
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			for (line_id, strength) in line_strengths.iter().rev() {
				post_process.set_depth_rim_line_strength(*line_id, *strength);
			}
		}
		line_strengths.clear();
		self.depth_rim_matrices.set(None);
	}

	//==============================================================================
	/// 화면 공간 바깥선의 선의 판 그리기. (재질의 DepthNormals 패스, 맡긴 것이 없으면 아무것도 하지 않음, 그 패스를 내는 불투명한 것만, 화면 사각형이 있으면 그 사각형을 그리는 영역으로)
	//==============================================================================
	fn draw_line_ids(&self, gl: &GlContext, renderer: &ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		self.subsurface_projection_matrix.set(Some(*projection_matrix));
		self.prepare_depth_rim(view_matrix, projection_matrix);
		self.prepare_screen_reflection(view_matrix, projection_matrix);
		// 선의 판 주인. (원본 readLineSource, 화면 공간 바깥선, 없고 모서리 어둠이나 깊이 림이나 반사하는 것이 있는 화면 공간 반사를 켰으면 후처리의 미리 그리기, 모두 아니면 그리지 않는다)
		// 모서리 어둠을 셈하는 프레임은 줄인 선의 판을 쓰지 못한다. (몸의 화소와 하나씩 짝이다)
		let is_full_resolution_required = self.post_process.borrow().as_ref().is_some_and(|post_process| post_process.is_ambient_occlusion_enabled() || post_process.is_capsule_occlusion_applied());
		if let Some(screen_outline) = self.screen_outline.borrow_mut().as_mut() {
			screen_outline.set_full_resolution_required(is_full_resolution_required);
			self.draw_line_ids_into(gl, renderer, screen_outline, view_matrix, projection_matrix, render_origin);
			return;
		}
		if let Some(post_process) = self.post_process.borrow_mut().as_mut() {
			if self.is_prepass_drawn(post_process) {
				match post_process.get_ambient_occlusion_prepass(gl) {
					Ok(prepass) => {
						prepass.set_full_resolution_required(is_full_resolution_required);
						self.draw_line_ids_into(gl, renderer, prepass, view_matrix, projection_matrix, render_origin);
					}
					Err(error) => {
						eprintln!("[DrawQueue3D] 선의 판의 미리 그리기를 짓지 못했다. {}", error);
					}
				}
			}
		}
	}

	//==============================================================================
	/// 선의 판 주인에 DepthNormals 패스를 내는 불투명한 것 그리기. (draw_line_ids 가 부른다)
	//==============================================================================
	fn draw_line_ids_into(&self, gl: &GlContext, renderer: &ToonRenderer, screen_outline: &mut ScreenOutline, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		let viewport = DrawQueue3D::apply_line_viewport(gl, renderer);
		// 스킨 모형의 뼈 행렬은 렌더러의 모형마다 버퍼를 같이 쓴다. (몸과 그림자가 이미 올렸으면 묶기만 한다)
		screen_outline.set_joint_block_source(Some((Rc::clone(&renderer.joint_block_buffer_pool), renderer.frame_number)));
		// 거칠기나 금속 텍스처를 따라 반사하는 것이 있는 프레임만 재질 판을 같이 그린다.
		let is_material_drawn = self.screen_reflection_matrices.get().is_some() && self.is_reflector_texture_found.get();
		if screen_outline.begin_line_ids_with_material(gl, view_matrix, projection_matrix, render_origin, is_material_drawn) {
			// 자동 인스턴싱: 보통 모형은 담은 차례로 거르고 초점 거리에 더한 뒤(accept_mesh), 같은 모형과 선 꼴인 것을 모아 인스턴스 그리기 한 번으로.
			// (번호는 인스턴스마다, 깊이가 같은 곳이 아니면 그리는 차례와 상관없이 같은 판)
			// 감기를 뒤집는 것(행렬식이 음수, 거울에 비친 모습)은 뒤집는 것끼리 묶는다. 묶지 않는 것(인스턴스 묶음, 뼈대, 모프 가중치)을 만나면 모은 것을 먼저 그려 그것과의 차례는 담은 차례 그대로 둔다. (선의 판은 LEQUAL)
			let mut line_batch = LineBatch { is_material_drawn, ..LineBatch::default() };
			let line_joint_counts = self.count_line_joints();
			for (item_index, item) in self.item_list.iter().enumerate() {
				if !is_depth_normals_drawn(item) {
					continue;
				}
				let line_id = item.options.line_id.unwrap_or(item_index as u32 % SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1);
				let line_options = LineDrawOptions {
					joint_matrices: item.options.joint_matrices,
					morph_weights: item.options.morph_weights,
					is_culled: item.options.is_culled,
					index_start: item.options.index_start,
					index_count: if item.options.index_count > 0 { Some(item.options.index_count) } else { None },
					is_mirrored: item.options.is_mirrored,
					has_screen_outline: item.options.has_screen_outline,
					has_crease_line: item.options.has_crease_line,
					world_offset: item.options.world_offset,
					..DrawQueue3D::read_line_surface_options(renderer, &item.options, is_material_drawn)
				};
				let line_uv_motion = read_uv_motion(&item.options).map(|uv_motion| ToonUvMotion { mask_texture: uv_motion.mask_texture.map(|texture| renderer.get_texture_streaming().get_current_texture(texture)), ..uv_motion });
				if let Some(instance_buffer) = item.instance_buffer {
					self.flush_line_groups(gl, renderer, screen_outline, &mut line_batch);
					screen_outline.set_uv_motion(line_uv_motion);
					screen_outline.draw_mesh_instance_buffer(gl, item.mesh, instance_buffer, item.instance_count, line_id, line_options);
					screen_outline.set_uv_motion(None);
					continue;
				}
				if let Some(instance_list) = item.instance_list {
					self.flush_line_groups(gl, renderer, screen_outline, &mut line_batch);
					screen_outline.set_uv_motion(line_uv_motion);
					screen_outline.draw_mesh_instanced(gl, item.mesh, instance_list, line_id, line_options);
					screen_outline.set_uv_motion(None);
					continue;
				}
				let is_mirrored = item.options.is_mirrored.unwrap_or_else(|| is_mirrored_mesh(item.mesh, &item.model_matrix));
				// 모프 가중치를 준 것, 디졸브를 켠 것, 텍스처 좌표의 움직임을 준 것, 저만의 뼈대를 쓰는 것은 하나씩 그린다. (몸의 자동 인스턴싱과 같은 가름, is_same_batch_state, 묶으면 첫 모형의 뼈대나 가중치, 디졸브 값으로 모두 그린다)
				let joint_key = item.options.joint_matrices.map(|joint_matrices| joint_matrices.as_ptr() as usize);
				if joint_key.map_or(item.mesh.is_skinned_drawable, |joint_key| line_joint_counts.get(&joint_key).is_none_or(|count| *count < 2)) || item.options.morph_weights.is_some() || read_dissolve_amount(&item.options) > 0.0 || read_uv_motion(&item.options).is_some() {
					self.flush_line_groups(gl, renderer, screen_outline, &mut line_batch);
					screen_outline.set_uv_motion(line_uv_motion);
					screen_outline.draw_mesh(gl, item.mesh, &item.model_matrix, line_id, line_options);
					screen_outline.set_uv_motion(None);
					continue;
				}
				if !screen_outline.accept_mesh(item.mesh, &item.model_matrix, item.options.is_culled, item.options.world_offset) {
					continue;
				}
				let line_flags = item.options.has_crease_line as u8 + 2 * item.options.has_screen_outline as u8;
				let group_key = ((item.mesh as *const ToonMesh as usize, joint_key), line_flags, is_mirrored, item.options.index_start, item.options.index_count, read_world_offset_key(item.options.world_offset), read_draw_cull_mode(&item.options) as u8, read_line_alpha_test_key(&item.options, is_material_drawn));
				let group_index = *line_batch.group_table.entry(group_key).or_insert_with(|| {
					line_batch.group_list.push(LineGroup { item_index, is_mirrored, position_list: Vec::new() });
					line_batch.group_list.len() - 1
				});
				line_batch.group_list[group_index].position_list.push(line_batch.matrix_list.len());
				line_batch.matrix_list.push(item.model_matrix);
				line_batch.id_list.push(line_id);
			}
			// 묶음마다 이어 담아 그린다.
			self.flush_line_groups(gl, renderer, screen_outline, &mut line_batch);
			screen_outline.end_line_ids(gl);
		}
		screen_outline.set_joint_block_source(None);
		unsafe {
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
		}
	}

	//==============================================================================
	/// 뼈대 행렬마다 모형 행렬이 다른 그리기의 수 세기. (둘 이상이면 같은 자세를 여러 자리에 세운 것이라 선의 판에서 묶는다, 원본 countLineJoints)
	//==============================================================================
	fn count_line_joints(&self) -> HashMap<usize, usize> {
		let mut line_joint_counts = HashMap::new();
		let mut previous: Option<(usize, &Matrix4)> = None;
		for item in self.item_list.iter().filter(|item| is_depth_normals_drawn(item)) {
			let Some(joint_key) = item.options.joint_matrices.map(|joint_matrices| joint_matrices.as_ptr() as usize) else {
				continue;
			};
			if previous.is_some_and(|(previous_key, previous_matrix)| previous_key == joint_key && previous_matrix.elements == item.model_matrix.elements) {
				continue;
			}
			previous = Some((joint_key, &item.model_matrix));
			*line_joint_counts.entry(joint_key).or_insert(0) += 1;
		}
		line_joint_counts
	}

	//==============================================================================
	/// 그리기 꼴의 디졸브, 재질, 알파 시험을 선의 판 꼴로. (끈 것은 기본값, 텍스처가 스트리밍 텍스처면 몸과 같은 단계의 텍스처, 원본은 선의 판이 그리기 꼴을 그대로 읽는다)
	//==============================================================================
	fn read_line_surface_options<'o>(renderer: &ToonRenderer, options: &ToonDrawOptions<'o>, is_material_drawn: bool) -> LineDrawOptions<'o> {
		let amount = read_dissolve_amount(options);
		let cull_mode = read_draw_cull_mode(options);
		let surface_variant = read_line_surface_variant(cull_mode, options.mesh_material, options.alpha_cutoff, read_uv_motion(options).is_some(), options.screen_reflection, is_material_drawn);
		let is_alpha_tested = surface_variant & LINE_VARIANT_ALPHA_TEST != 0;
		let texture_streaming = renderer.get_texture_streaming();
		let mut line_options = LineDrawOptions { mesh_material: options.mesh_material, cull_mode: Some(cull_mode), screen_reflection: options.screen_reflection, ..LineDrawOptions::default() };
		if let Some(mesh_material) = options.mesh_material.filter(|_| surface_variant & LINE_VARIANT_MATERIAL != 0) {
			let textures = read_reflector_textures(mesh_material);
			let read_current = |texture: Option<GlTexture>| texture.map(|texture| texture_streaming.get_current_texture(texture));
			line_options.base_color_texture = read_current(textures.base_color_texture);
			line_options.metallic_roughness_texture = read_current(textures.metallic_roughness_texture);
			line_options.glossiness_texture = read_current(textures.glossiness_texture);
			line_options.specular_texture = read_current(textures.specular_texture);
			line_options.uv_transform = options.uv_transform;
		}
		if is_alpha_tested {
			line_options.alpha_cutoff = options.alpha_cutoff;
			line_options.alpha = options.alpha;
			line_options.tint_color = options.tint_color;
			line_options.base_color_texture = read_draw_base_color_texture(options).map(|texture| texture_streaming.get_current_texture(texture));
			line_options.uv_transform = options.uv_transform;
			line_options.box_projection_scale = options.box_projection_scale;
		}
		if amount <= 0.0 {
			return line_options;
		}
		LineDrawOptions {
			dissolve_mode: options.dissolve_mode,
			dissolve_amount: amount,
			dissolve_feather: options.dissolve_feather,
			dissolve_origin: options.dissolve_origin,
			dissolve_direction: options.dissolve_direction,
			dissolve_noise_strength: options.dissolve_noise_strength,
			dissolve_noise_scale: options.dissolve_noise_scale,
			control_texture: options.control_texture.map(|texture| texture_streaming.get_current_texture(texture)),
			uv_transform: options.uv_transform,
			box_projection_scale: options.box_projection_scale,
			..line_options
		}
	}

	//==============================================================================
	/// 선의 판 묶음 그리기. (원본 flushLineGroups, 모은 묶음마다 행렬과 번호를 이어 담아 인스턴스 그리기 한 번, 묶음과 모은 것을 비운다)
	//==============================================================================
	fn flush_line_groups(&self, gl: &GlContext, renderer: &ToonRenderer, screen_outline: &mut ScreenOutline, line_batch: &mut LineBatch) {
		let mut ordered_matrices: Vec<Matrix4> = Vec::new();
		let mut ordered_ids: Vec<u32> = Vec::new();
		for group in line_batch.group_list.iter() {
			ordered_matrices.clear();
			ordered_ids.clear();
			for &position in group.position_list.iter() {
				ordered_matrices.push(line_batch.matrix_list[position]);
				ordered_ids.push(line_batch.id_list[position]);
			}
			let item = &self.item_list[group.item_index];
			let line_options = LineDrawOptions {
				joint_matrices: None,
				morph_weights: item.options.morph_weights,
				is_culled: item.options.is_culled,
				index_start: item.options.index_start,
				index_count: if item.options.index_count > 0 { Some(item.options.index_count) } else { None },
				is_mirrored: item.options.is_mirrored,
				has_screen_outline: item.options.has_screen_outline,
				has_crease_line: item.options.has_crease_line,
				world_offset: item.options.world_offset,
				..DrawQueue3D::read_line_surface_options(renderer, &item.options, line_batch.is_material_drawn)
			};
			screen_outline.draw_mesh_batch(gl, item.mesh, &ordered_matrices, &ordered_ids, line_options, line_batch.slot_count, group.is_mirrored);
			line_batch.slot_count += 1;
		}
		line_batch.group_list.clear();
		line_batch.group_table.clear();
		line_batch.matrix_list.clear();
		line_batch.id_list.clear();
	}

	//==============================================================================
	/// 한 단계의 콜백 부르기. (부른 뒤 프레임의 그리기 상태를 다시 건다)
	//==============================================================================
	fn run_passes(&self, gl: &GlContext, renderer: &mut ToonRenderer, stage: DrawStage3D) {
		if renderer.is_backface_capture() {
			return;
		}
		let mut is_run = false;
		for (pass_stage, callback) in self.pass_list.borrow_mut().iter_mut() {
			if *pass_stage != stage {
				continue;
			}
			renderer.select_first_unit(gl);
			callback(gl, renderer);
			is_run = true;
		}
		if is_run {
			renderer.apply_frame_state(gl);
		}
	}

	//==============================================================================
	/// 정렬한 불투명한 것의 차례 읽기. (원본 readOpaqueItemList, 그리기 차례 값, 셰이더, 재질, 모형, 바탕색 텍스처의 차례, 같으면 담은 차례, 담은 것이 그대로면 앞서 만든 것을 쓴다)
	/// - 그리기 차례 값은 재질이 정한 값, 정하지 않았으면 불투명한 것 2000, 알파 시험(alpha_cutoff 를 준 것)과 디졸브를 켠 것 2450 이다. (read_item_render_queue)
	///   그래서 알파 시험은 순 불투명한 것을 다 그린 뒤에 같은 열쇠 차례로 그린다. (유니티 렌더 큐 AlphaTest 2450 이 Geometry 2000 다음인 꼴, 버리기 문이 있는 몸이 앞을 가려 이른 깊이 시험을 놓치지 않게)
	/// - 그림자 깊이 판은 차례와 결과가 무관하다. 색 판은 깊이가 꼭 같은 면만 차례가 드러난다.
	//==============================================================================
	fn read_opaque_index_list(&self, gl: &GlContext, renderer: &ToonRenderer) -> std::cell::Ref<'_, Vec<usize>> {
		if self.opaque_index_list.borrow().is_none() {
			// 자동 인스턴싱의 열쇠. (보통 모형 하나씩인 불투명한 것만, 재질 블록과 감기)
			for item in self.item_list.iter() {
				if item.is_transparent || item.is_instanced() {
					continue;
				}
				item.material_block.set(renderer.read_material_block(gl, &item.options));
				item.mirror_sign.set(match item.options.is_mirrored {
					Some(is_mirrored) => {
						is_mirrored as u8
					}
					None => {
						is_mirrored_mesh(item.mesh, &item.model_matrix) as u8
					}
				});
			}
			let mut key_list: Vec<(i32, (u64, u64, u64, u64, u64), usize)> = self.item_list.iter().enumerate().filter(|(_, item)| !item.is_transparent && !item.options.is_drawn_after_post_process).map(|(item_index, item)| (read_item_render_queue(item), read_sort_ids(&read_item_shader(&item.options), item), item_index)).collect();
			key_list.sort_unstable();
			*self.opaque_index_list.borrow_mut() = Some(key_list.into_iter().map(|(_, _, item_index)| item_index).collect());
		}
		std::cell::Ref::map(self.opaque_index_list.borrow(), |opaque_index_list| opaque_index_list.as_ref().unwrap())
	}

	//==============================================================================
	/// 단계마다 그리기. (begin_frame 과 end_frame 사이, read_depth(자리) 는 카메라에서의 보기 깊이)
	//==============================================================================
	fn draw_stages(&self, gl: &GlContext, renderer: &mut ToonRenderer, read_depth: &dyn Fn([f64; 3]) -> f64) {
		self.run_passes(gl, renderer, DrawStage3D::BeforeOpaque);

		// 1. 불투명한 몸. (인스턴스 묶음은 재질 추가 패스(바깥선 껍데기)까지 한 번에)
		// - 자동 인스턴싱: 정렬로 이어진 같은 모형, 같은 재질 블록의 보통 모형은 인스턴스 그리기 한 번으로. (거르기는 하나씩 먼저, 화면 밖이면 draw_mesh 가 걸러 센다)
		let mut batch_matrices = std::mem::take(&mut *self.batch_matrix_list.borrow_mut());
		batch_matrices.clear();
		let mut extra_pass_batches: Vec<(usize, usize, usize, usize)> = Vec::new();
		{
			let opaque_index_list = self.read_opaque_index_list(gl, renderer);
			// 화면 공간 반사를 그릴 프레임이면 재질로 반사하는 Lit 의 몸이 환경 반사의 몫을 알파에 적는다. (프로브가 찍는 보기에서는 적지 않는다)
			let is_reflection_share_frame = self.is_reflection_share_found.get() && self.screen_reflection_matrices.get().is_some();
			let mut position = 0;
			let mut slot_index = 0;
			while position < opaque_index_list.len() {
				let first_item_index = opaque_index_list[position];
				let item = &self.item_list[first_item_index];
				position += 1;
				if item.options.is_shadow_only {
					continue;
				}
				if is_reflection_share_frame {
					renderer.set_reflection_share_written(is_reflection_share(item));
				}
				if item.is_instanced() || (item.options.is_culled && !renderer.is_draw_visible(item.mesh, &item.model_matrix, &item.options)) {
					DrawQueue3D::draw_item(gl, renderer, item);
					continue;
				}
				let start = batch_matrices.len();
				batch_matrices.push(item.model_matrix);
				position = self.collect_batch(gl, renderer, &opaque_index_list, position, item, &mut batch_matrices);
				let count = batch_matrices.len() - start;
				// 몸만. (재질 추가 패스는 몸을 다 그린 뒤 몰아 그린다)
				// 정렬하며 찾은 재질 블록을 다시 쓴다. (셰이더를 든 재질은 단계 콜백이나 두 번째 draw 앞에서 값이 바뀌었을 수 있어 그리기가 다시 찾는다)
				renderer.set_known_material_block(Some(item.material_block.get()).filter(|(_, serial)| *serial != 0 && item.options.mesh_material.is_none()));
				if count == 1 {
					renderer.draw_mesh_body(gl, item.mesh, &item.model_matrix, &item.options);
				}
				else {
					renderer.draw_mesh_batch(gl, item.mesh, &batch_matrices[start..], &item.options, DRAW_PART_BODY, slot_index);
				}
				renderer.set_known_material_block(None);
				if DrawQueue3D::has_extra_pass(item) {
					extra_pass_batches.push((first_item_index, start, count, slot_index));
				}
				if count > 1 {
					slot_index += 1;
				}
			}
			if is_reflection_share_frame {
				renderer.set_reflection_share_written(false);
			}
		}
		// 표면 아래 흐림. (피부의 확산 빛만 흐린다, 앞머리 그림자가 흐린 살갗에 곱해지게 그 앞에)
		self.draw_subsurface_scattering(gl, renderer);
		// 앞머리 그림자. (보이는 얼굴 화소에만 곱한다, 하늘과 바깥선과 비치는 것 앞에)
		self.draw_hair_shadow(gl, renderer);
		self.run_passes(gl, renderer, DrawStage3D::AfterOpaque);
		// 배경 하늘. (빈 화소만 칠한다, 화면 공간 바깥선이 하늘 위에 그어지게 그 앞에)
		renderer.draw_sky(gl);
		// 화면 공간 반사. (깊이 림이 반사에 덮이지 않고, 바깥선과 비치는 것이 위에 덮이게 그 앞에)
		self.draw_screen_reflection(gl, renderer);
		// 깊이 림. (바깥선과 비치는 것이 위에 덮이게 그 앞에)
		self.draw_depth_rim(gl, renderer);

		// 2. 불투명한 것의 재질 추가 패스(툰 바깥선 껍데기)와 화면 공간 바깥선. (재질 추가 패스는 패스마다 몸과 같은 묶음)
		for pass in MATERIAL_EXTRA_PASS_LIST {
			for &(first_item_index, start, count, slot_index) in extra_pass_batches.iter() {
				let item = &self.item_list[first_item_index];
				if DrawQueue3D::is_extra_pass_drawn(item, pass) {
					DrawQueue3D::draw_extra_pass(gl, renderer, pass, item, &batch_matrices[start..start + count], slot_index);
				}
			}
		}
		*self.batch_matrix_list.borrow_mut() = batch_matrices;
		if let Some(screen_outline) = self.screen_outline.borrow_mut().as_mut().filter(|_| !renderer.is_capture_frame()) {
			screen_outline.draw_outline(gl);
			renderer.apply_frame_state(gl);
		}
		self.run_passes(gl, renderer, DrawStage3D::AfterOutline);

		// 3. 비치는 것. (묶음은 한 덩어리로, 그리기 차례 값 다음에 먼 것부터, 깊이는 쓰지 않음, 덩어리의 그리기 차례 값은 담긴 것 가운데 가장 작은 값)
		let mut entry_list: Vec<TransparentEntry3D> = Vec::new();
		let mut group_table: HashMap<u32, usize> = HashMap::new();
		for (item_index, item) in self.item_list.iter().enumerate() {
			if !item.is_transparent || item.options.is_drawn_after_post_process {
				continue;
			}
			let depth = read_depth(item.depth_position);
			match item.options.group {
				Some(group) => {
					let entry_index = *group_table.entry(group).or_insert_with(|| {
						entry_list.push(TransparentEntry3D { depth_sum: 0.0, item_index_list: Vec::new(), is_depth_prepassed: false, render_queue: i32::MAX });
						entry_list.len() - 1
					});
					let entry = &mut entry_list[entry_index];
					entry.depth_sum += depth;
					entry.item_index_list.push(item_index);
					entry.is_depth_prepassed = entry.is_depth_prepassed || item.options.is_depth_prepassed;
					entry.render_queue = entry.render_queue.min(read_item_render_queue(item));
				}
				None => {
					entry_list.push(TransparentEntry3D { depth_sum: depth, item_index_list: vec![item_index], is_depth_prepassed: item.options.is_depth_prepassed, render_queue: read_item_render_queue(item) });
				}
			}
		}
		if !entry_list.is_empty() {
			let read_entry_depth = |entry: &TransparentEntry3D| entry.depth_sum / entry.item_index_list.len() as f64;
			entry_list.sort_by(|first, second| first.render_queue.cmp(&second.render_queue).then_with(|| read_entry_depth(second).total_cmp(&read_entry_depth(first))));
			unsafe {
				crate::core::glstatecache::depth_mask(gl, false);
			}
			for entry in entry_list.iter() {
				if entry.is_depth_prepassed {
					self.draw_depth_prepass(gl, renderer, entry);
				}
				for item_index in entry.item_index_list.iter() {
					let item = &self.item_list[*item_index];
					DrawQueue3D::draw_item(gl, renderer, item);
				}
			}
			unsafe {
				crate::core::glstatecache::depth_mask(gl, true);
			}
		}
		self.run_passes(gl, renderer, DrawStage3D::AfterTransparent);
	}

	//==============================================================================
	/// 비치는 것 덩어리의 깊이만 먼저 그리기. (원본 drawDepthPrepass, 색 쓰기를 끄고 깊이를 쓴 뒤 비치는 것의 상태(색 켬, 깊이 쓰기 끔)로 돌린다)
	/// - 스텐실은 견주기만 한다. (색을 칠할 때 한 번만 바뀌게) 깊이 비교가 LessEqual 이 아닌 것은 먼저 그린 제 깊이가 제 색을 막으니 건너뛰고, 가짜 그림자도 건너뛴다.
	//==============================================================================
	fn draw_depth_prepass(&self, gl: &GlContext, renderer: &mut ToonRenderer, entry: &TransparentEntry3D) {
		unsafe {
			crate::core::glstatecache::color_mask(gl, false, false, false, false);
			crate::core::glstatecache::depth_mask(gl, true);
		}
		renderer.is_depth_prepass = true;
		for item_index in entry.item_index_list.iter() {
			let item = &self.item_list[*item_index];
			if read_draw_depth_compare(&item.options) == CompareFunction::LessEqual && !item.options.is_fake_shadow {
				DrawQueue3D::draw_item(gl, renderer, item);
			}
		}
		renderer.is_depth_prepass = false;
		unsafe {
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
			crate::core::glstatecache::depth_mask(gl, false);
		}
	}

	//==============================================================================
	/// 재질 추가 패스가 하나라도 있는지. (원본 hasExtraPass, 불투명한 몸 묶음을 재질 추가 패스 자리에 담을지)
	//==============================================================================
	fn has_extra_pass(item: &DrawItem3D) -> bool {
		MATERIAL_EXTRA_PASS_LIST.iter().any(|&pass| DrawQueue3D::is_extra_pass_drawn(item, pass))
	}

	//==============================================================================
	/// 재질 추가 패스 하나를 그릴지. (원본 isExtraPassDrawn, 재질의 셰이더가 그 패스를 내고 그리기가 그 패스를 쓸 때)
	/// - Outline: 툰 바깥선 껍데기. 꼴의 has_outline 이 true 이고 모형에 바깥선 껍데기가 있을 때.
	//==============================================================================
	fn is_extra_pass_drawn(item: &DrawItem3D, pass: ShaderPass) -> bool {
		if !read_item_shader(&item.options).has_pass(pass) {
			return false;
		}
		match pass {
			ShaderPass::Outline => {
				item.options.has_outline && item.mesh.has_outline()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 재질 추가 패스 하나 그리기. (원본 drawExtraPass, 몸과 같은 묶음, 하나면 그 패스의 그리기, 여럿이면 자동 인스턴싱 한 번)
	/// - batch_matrices 는 몸 묶음의 행렬, slot_index 는 몸 묶음의 인스턴스 자리다. (몸이 올린 행렬을 그대로 쓴다)
	//==============================================================================
	fn draw_extra_pass(gl: &GlContext, renderer: &mut ToonRenderer, pass: ShaderPass, item: &DrawItem3D, batch_matrices: &[Matrix4], slot_index: usize) {
		if pass == ShaderPass::Outline {
			if batch_matrices.len() == 1 {
				renderer.draw_mesh_outline(gl, item.mesh, &item.model_matrix, item.options);
			}
			else {
				renderer.draw_mesh_batch(gl, item.mesh, batch_matrices, &item.options, DRAW_PART_OUTLINE, slot_index);
			}
		}
	}

	//==============================================================================
	/// 자동 인스턴싱으로 묶을 수 있는지. (원본 isBatchableItem, 같은 모형, 같은 재질 블록, 같은 감기, 선 번호와 묶음 말고 푼 칸이 모두 같은 보통 모형 하나씩)
	//==============================================================================
	fn is_batchable_item(item: &DrawItem3D, other: &DrawItem3D) -> bool {
		std::ptr::eq(other.mesh, item.mesh) && !other.is_instanced() && other.material_block.get().1 == item.material_block.get().1 && other.mirror_sign.get() == item.mirror_sign.get() && is_reflection_share(other) == is_reflection_share(item) && is_same_batch_state(&item.options, &other.options) && item.options.world_offset == other.options.world_offset
	}

	//==============================================================================
	/// 자동 인스턴싱으로 묶을 것 모으기. (원본 collectBatch, item 뒤에 이어진 같은 것의 행렬을 batch_matrices 에 더한다, 화면 밖인 것은 draw_item 이 걸러 센다)
	///
	/// # 돌려줌
	/// 묶지 않은 첫 자리.
	//==============================================================================
	fn collect_batch(&self, gl: &GlContext, renderer: &mut ToonRenderer, index_list: &[usize], mut position: usize, item: &DrawItem3D, batch_matrices: &mut Vec<Matrix4>) -> usize {
		// 뼈대를 주지 않은 드로어블은 모형이 없이 메시만 담은 것이라 하나씩 그린다.
		if item.material_block.get().1 == 0 || (item.mesh.is_skinned_drawable && item.options.joint_matrices.is_none()) {
			return position;
		}
		let mut probe_key: Option<Option<(u64, u64)>> = None; // 비추는 반사 프로브의 열쇠. (묶을 것이 처음 나올 때 읽는다, 프로브를 받지 않는 그리기는 견주지 않는다)
		while position < index_list.len() {
			let other = &self.item_list[index_list[position]];
			if !DrawQueue3D::is_batchable_item(item, other) {
				break;
			}
			// 라이트맵은 물체마다 아틀라스 안 자리가 다르다. (아래는 첫 것만 보므로 라이트맵이 갈리는 것은 여기서 가른다)
			if !renderer.is_shadow_pass() && other.options.lightmap_index != item.options.lightmap_index {
				break;
			}
			if renderer.is_light_probe_draw(&item.options) {
				break;
			}
			let probe_key = *probe_key.get_or_insert_with(|| renderer.read_probe_batch_key(item.mesh, &item.model_matrix, &item.options));
			if probe_key.is_some() && renderer.read_probe_batch_key(other.mesh, &other.model_matrix, &other.options) != probe_key {
				break;
			}
			position += 1;
			if other.options.is_culled && !renderer.is_draw_visible(other.mesh, &other.model_matrix, &other.options) {
				DrawQueue3D::draw_item(gl, renderer, other);
				continue;
			}
			batch_matrices.push(other.model_matrix);
		}
		position
	}

	//==============================================================================
	/// 그림자 드리우개 목록 그리기. (원본 drawCasterList, 이어진 같은 것은 자동 인스턴싱으로 한 번에, 나머지는 draw_item)
	//==============================================================================
	fn draw_caster_list(&self, gl: &GlContext, renderer: &mut ToonRenderer, caster_index_list: &[usize]) {
		let mut batch_matrices = std::mem::take(&mut *self.batch_matrix_list.borrow_mut());
		let mut position = 0;
		let mut slot_index = 0;
		while position < caster_index_list.len() {
			let item = &self.item_list[caster_index_list[position]];
			position += 1;
			if item.is_instanced() || (item.options.is_culled && !renderer.is_draw_visible(item.mesh, &item.model_matrix, &item.options)) {
				DrawQueue3D::draw_item(gl, renderer, item);
				continue;
			}
			batch_matrices.clear();
			batch_matrices.push(item.model_matrix);
			position = self.collect_batch(gl, renderer, caster_index_list, position, item, &mut batch_matrices);
			if batch_matrices.len() == 1 {
				DrawQueue3D::draw_item(gl, renderer, item);
			}
			else {
				renderer.draw_mesh_batch(gl, item.mesh, &batch_matrices, &item.options, DRAW_PART_ALL, slot_index);
				slot_index += 1;
			}
		}
		*self.batch_matrix_list.borrow_mut() = batch_matrices;
	}

	//==============================================================================
	/// 하나 그리기. (모형 하나는 draw_mesh, 인스턴스 묶음은 draw_mesh_instanced, 인스턴스 버퍼는 draw_mesh_instance_buffer)
	//==============================================================================
	fn draw_item(gl: &GlContext, renderer: &mut ToonRenderer, item: &DrawItem3D) {
		if let Some(instance_buffer) = item.instance_buffer {
			renderer.draw_mesh_instance_buffer(gl, item.mesh, instance_buffer, item.instance_count, item.options);
			return;
		}
		match item.instance_list {
			Some(instance_list) => {
				renderer.draw_mesh_instanced(gl, item.mesh, instance_list, item.options);
			}
			None => {
				renderer.draw_mesh_with_options(gl, item.mesh, &item.model_matrix, &item.options);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::toon::toonmaterial::ToonBlendMode;

	//==============================================================================
	/// 비치는 꼴 가리기. (기본 꼴은 불투명, alpha 나 틴트의 알파가 1 보다 작거나 섞는 방식이 곧은 알파가 아니면 비침)
	//==============================================================================
	#[test]
	fn transparent_options_follow_alpha_and_tint() {
		assert!(!is_transparent_options(&ToonDrawOptions::default()));
		assert!(is_transparent_options(&ToonDrawOptions { alpha: 0.5, ..ToonDrawOptions::default() }));
		assert!(is_transparent_options(&ToonDrawOptions { tint_color: [1.0, 1.0, 1.0, 0.9], ..ToonDrawOptions::default() }));
		assert!(is_transparent_options(&ToonDrawOptions { blend_mode: ToonBlendMode::Additive, ..ToonDrawOptions::default() }));
	}

	//==============================================================================
	/// 툰 그리기의 텍스처 유닛 고르기. (원본 tests/graphics3d/toontextureunitchrome.test.mjs 와 같은 장면, 진짜 GL, 맥 CGL)
	/// - 모형 넷과 바탕색 텍스처 둘을 엇갈려 쓰는 상자 여덟을 해 그림자와 함께 그리기 줄로 그린다. 정렬한 차례에서 바탕색 텍스처가 그리기마다 바뀐다. (유닛 4 만 바뀐다)
	/// - 그리기마다 고른 유닛을 0 으로 되돌리지 않으므로 같은 유닛만 바꾸는 그리기는 active_texture 없이 bind_texture 하나다.
	/// - 단계 콜백과 몸 그리기의 on_before_draw 에는 유닛 0 을 고른 채 넘기고, 프레임이 끝나면 앞서 고른 유닛(3)과 유닛 0 의 텍스처를 돌려놓는지 GL 에 바로 물어 본다.
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn draw_does_not_reset_texture_unit_each_draw() {
		use crate::graphics3d::toon::toonrenderer::{ToonProgramKind, ToonTextureOptions};
		use crate::graphics3d::shadowmap::{ShadowMap, ShadowUpdateMode};
		use crate::{create_box_geometry, create_octahedron_geometry, create_sphere_geometry, create_cylinder_geometry, Camera3D, MeshBuilder, ToonPartOptions, Vector3};
		use glow::HasContext;
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("drawqueue3d: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		crate::core::glstatecache::attach(&glow_context);
		let gl: &GlContext = &glow_context;
		let raw: &glow::Context = gl.read_opengl("raw");
		let read_parameter = |name: u32| unsafe { raw.get_parameter_i32(name) };
		let (width, height) = (160i32, 120i32);
		let framebuffer = unsafe {
			let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let depth = gl.create_renderbuffer().unwrap();
			raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, width, height);
			let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
			raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
			assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
			framebuffer
		};
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let create_mesh = |geometry: &crate::ToonGeometry| {
			let mut builder = MeshBuilder::new();
			builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
		};
		let ground_mesh = create_mesh(&create_box_geometry(8.0, 0.2, 8.0));
		let mesh_list = [create_mesh(&create_box_geometry(0.6, 0.8, 0.6)), create_mesh(&create_sphere_geometry(0.35, 12, 8, std::f64::consts::PI)), create_mesh(&create_octahedron_geometry(0.35)), create_mesh(&create_cylinder_geometry(0.3, 0.3, 0.8, 12))];
		let create_pattern = |first: [u8; 4], second: [u8; 4]| {
			let pixels: Vec<u8> = (0..64).flat_map(|index| if index % 8 < 4 && index < 32 { second } else { first }).collect();
			renderer.create_texture(gl, 8, 8, &pixels, ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }).expect("텍스처")
		};
		let texture_list = [create_pattern([224, 160, 112, 255], [96, 48, 32, 255]), create_pattern([112, 160, 224, 255], [32, 48, 96, 255])];
		let mut camera = Camera3D::new();
		camera.set_perspective(0.9, 0.1, 50.0);
		camera.set_aspect_ratio(width as f64 / height as f64);
		camera.look_at(Vector3::create(0.0, 4.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
		shadow_map.set_update_mode(ShadowUpdateMode::OnChange, 1);
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.5, -1.0, -0.4), 4.0, 0.1, 20.0);
		renderer.set_shadow(Some(&shadow_map), 0.7);
		let outside_texture = unsafe { crate::core::glstatecache::create_texture(gl) }.unwrap();
		let callback_unit_list: RefCell<Vec<i32>> = RefCell::new(Vec::new());
		let mut frame_list: Vec<(u32, u32, i32, bool, u32)> = Vec::new();
		for _frame in 0..6 {
			// 게임이 유닛 0 에 제 텍스처를 두고 유닛 3 을 고른 채 3D 를 그린다.
			unsafe {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(outside_texture));
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE3);
			}
			let before_count = crate::core::glstatecache::read_texture_call_count();
			let on_before_draw = |_program: &crate::core::shaderprogram::ShaderProgram, _gl: &GlContext, kind: ToonProgramKind| {
				if kind == ToonProgramKind::Solid {
					callback_unit_list.borrow_mut().push(read_parameter(glow::ACTIVE_TEXTURE) - glow::TEXTURE0 as i32);
				}
			};
			let mut queue = DrawQueue3D::new();
			queue.add_mesh(&ground_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions::default());
			for index in 0..8usize {
				let mut options = ToonDrawOptions { base_color_texture: Some(texture_list[index % 2]), ..ToonDrawOptions::default() };
				if index == 5 {
					// 몸 그리기의 콜백만 본다. (그림자 깊이 패스는 텍스처를 묶지 않아 고른 유닛이 그대로다)
					options.on_before_draw = Some(&on_before_draw);
				}
				queue.add_mesh(&mesh_list[index / 2], &Matrix4::create_translation(-2.1 + index as f64 * 0.6, 0.4, 0.0), options);
			}
			let callback_ref = &callback_unit_list;
			queue.add_pass(DrawStage3D::AfterOpaque, move |_gl: &GlContext, _renderer: &mut ToonRenderer| {
				callback_ref.borrow_mut().push(read_parameter(glow::ACTIVE_TEXTURE) - glow::TEXTURE0 as i32);
			});
			queue.draw_shadows(gl, &mut renderer, &shadow_map);
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				crate::core::glstatecache::viewport(gl, 0, 0, width, height);
				raw.clear_color(0.1, 0.1, 0.1, 1.0);
				raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
			queue.draw(gl, &mut renderer, &camera);
			let after_count = crate::core::glstatecache::read_texture_call_count();
			let active_unit = read_parameter(glow::ACTIVE_TEXTURE) - glow::TEXTURE0 as i32;
			unsafe {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			}
			let first_unit_texture = read_parameter(glow::TEXTURE_BINDING_2D) as u32;
			let error = unsafe { raw.get_error() };
			let is_restored = first_unit_texture == outside_texture.0.get();
			frame_list.push((after_count.0 - before_count.0, after_count.1 - before_count.1, active_unit, is_restored, error));
		}
		eprintln!("drawqueue3d: 프레임마다 (active_texture, bind_texture, 고른 유닛, 유닛 0 돌아옴, 오류) {:?}", frame_list);
		for (frame, result) in frame_list.iter().enumerate() {
			assert_eq!(result.4, 0, "{} 프레임 GL 오류", frame);
			assert_eq!(result.2, 3, "{} 프레임 뒤 고른 유닛이 3 으로 돌아옴", frame);
			assert!(result.3, "{} 프레임 뒤 유닛 0 의 텍스처가 돌아옴", frame);
		}
		// 같은 차례로 그리는 프레임(2 부터)은 바탕색 유닛만 바뀐다. 그리기마다 유닛을 0 으로 되돌리지 않는다. (고치기 전 스물여섯)
		for (frame, result) in frame_list.iter().enumerate().skip(2) {
			assert!(result.0 <= 12, "{} 프레임 active_texture 가 열둘 이하 ({})", frame, result.0);
			assert!(result.1 >= 8, "{} 프레임 바탕색 텍스처는 그리기마다 묶음 ({})", frame, result.1);
		}
		// 단계 콜백과 on_before_draw 는 유닛 0 을 고른 채 부른다.
		assert_eq!(callback_unit_list.borrow().len(), 12, "콜백을 프레임마다 둘 부름");
		for unit in callback_unit_list.borrow().iter() {
			assert_eq!(*unit, 0, "콜백이 유닛 0 을 고른 채 불림");
		}
	}
}
