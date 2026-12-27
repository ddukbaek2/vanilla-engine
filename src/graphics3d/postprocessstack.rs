//==============================================================================
//! 후처리 묶음. (vanilla.js graphics3d/postprocessstack.js 의 PostProcessStack, 옛 이름 ToonPostProcess 는 같은 타입, toon::toonpostprocess 에 남김)
//! - 셰이딩 모형과 상관없는 공통 후처리다. (HDR, 톤 매핑, 블룸, 글레어, GTAO, 캡슐 가림, 색 표, FXAA, 유니티 URP 의 후처리 묶음 자리)
//! - 실수 렌더 타겟에 그린 선형 색을 블룸, 노출, 톤매핑, 감마로 화면에 낸다.
//! - 엔진의 RenderTarget(반정밀 실수 색, 깊이), BloomEffect(또는 MultiLevelBloomEffect), FullscreenPass 를 엮는다.
//! - 사용: ToonRenderer::set_hdr_output(true) 뒤
//!   begin(gl, 바탕 선형 색) → ToonRenderer 로 그리기 → end(gl, 낼 프레임버퍼, 뷰포트)
//!   end 는 (멀티샘플이면 풀고) 블룸을 셈하고 톤매핑한 색을 낼 프레임버퍼(None 이면 화면)에 그린다. 2D 와 섞으려면 그 뒤 Graphic::restore_render_state.
//! - 생성 옵션: new_with_options(gl, 너비, 높이, PostProcessStackOptions { sample_count, use_float_color, depth_bits, use_depth_texture, use_stencil, color_space }) (원본 생성자의 options, new 는 기본 옵션으로 지금과 같은 RGBA16F, 깊이 16, 멀티샘플 없음)
//!   sample_count 가 2 이상이면 씬을 멀티샘플(MSAA) 렌더버퍼에 그리고 end 앞에서 텍스처로 푼다. 기기가 받는 수로 줄인다. (get_sample_count, set_sample_count)
//!   depth_bits 24 는 깊이 24 비트. (먼 면이 먼 장면) use_depth_texture 는 씬 깊이를 텍스처로 남긴다. (set_lit_area 가 쓴다)
//!   use_stencil 은 씬 판에 스텐실 8 비트를 붙인다. (그리기 꼴이나 재질의 StencilState 를 이 판에 그릴 때, 깊이는 24 비트가 된다) begin 이 스텐실도 0 으로 비우고, 후처리 뒤 그리기도 장면의 스텐실을 읽고 쓴다.
//!   2D 스텐실 자르기 안에서 begin 해도 씬 판에는 자르기가 걸리지 않고, end 가 출력에 낼 때 다시 걸린다.
//! - 색 공간: 씬 렌더 타겟에는 선형 색을 쓴다. (ToonRenderer::set_hdr_output(true), ScreenOutline::set_hdr_output(true), ToonVfx 색도 선형으로 본다)
//!   감마를 건 색 g 를 실수 판에 쓰고 합성에서 g^2.2 로 되돌리던 게임은 그 값을 미리 선형으로 바꿔 넘긴다. 색은 c^2.2, 감마 쪽에서 곱하던 밝기 배 k 는 선형 k^2.2 다.
//!   (예: 1.37 은 선형 2, 1.6 은 2.81, 2.08 은 5, 밝기 1.6 에 배 1.6 이면 (1.6 x 1.6)^2.2 = 7.9) 블룸 문턱과 무릎은 선형 밝기다.
//!   이 예는 감마 쪽(감마를 건 색 g)에서 곱하던 배일 때만 맞다. 선형 색에 곱하던 배와 블룸 문턱, 무릎처럼 처음부터 선형인 값은 바꾸지 않고 그대로 넘긴다.
//! - 실수 판을 못 쓰는 기기: use_float_color(기본 true)여도 is_float_color_supported 가 false 면 RGBA8 판으로 짓는다. (get_use_float_color 가 false)
//!   그때와 use_float_color: false 는 LDR 길이다. 씬에는 화면 색(감마를 건 색, ToonRenderer::set_hdr_output(false))을 그리고, 합성은 톤매핑과 감마 없이 블룸을 더해 색 보정만 건다.
//! - 캔버스 antialias: 이 후처리가 자기 MSAA 판(sample_count)에 그리므로 쓰는 게임은 EngineConfiguration::antialias 를 false 로 짓는다.
//!   true 면 캔버스 자체가 MSAA 라 화면에 옮기는 패스와 UI 가 표본마다 섞여 값이 더 든다. (맥미니 2560x1440 툰 후처리 장면 GPU 처리량 6.89 → 6.49 ms, 끈 판 6.81 → 5.22 ms, 원본 같은 장면에서 잰 값)
//!   예: engine_configuration.antialias = false;
//! - 블룸: 기본은 반 해상도 9 탭 가우시안(BloomEffect, 문턱 0.9 ~ 1.6, 주고받는 판 RGBA8, set_bloom_float_color 로 RGBA16F).
//!   set_bloom_levels(gl, 단 수, 문턱, 무릎) 로 단 수를 1 이상 주면 MultiLevelBloomEffect(반씩 줄였다 천막 꼴로 키우며 더함, 씬과 같은 정밀도의 판)로 바꾼다. 0 이면 기본으로 돌린다. 세기는 set_bloom 이 둘 다에 쓴다.
//! - 톤매핑은 ACES 근사(Krzysztof Narkowicz 2016, 원문이 CC0 또는 MIT 로 쓰게 함)다. 노출(set_exposure)을 곱한 뒤 매핑하고 sRGB 감마를 건다.
//! - 색 보정: 감마를 건 뒤 밝기(set_brightness, 밝힌 자리 set_lit_area 안은 1 쪽으로), 채도, 색조(밝기 1 로 맞춘 색을 곱함), 안개빛(어두운 곳을 그 색 쪽으로), 대비, 가장자리 어둡게 차례로 건다. (set_color_grade, set_vignette)
//!   기본은 밝기 1, 채도 1, 대비 1, 색조 0, 안개빛 0, 가장자리 0 이라 보정이 없다.
//! - 해상도 배율: set_resolution_scale(gl, 배율) 이면 씬 판을 출력 크기 x 배율로 짓고 end 의 뷰포트로 키워(선형 거르기) 낸다. (3D 만 낮춰 그리고 UI 는 기기 화소 그대로 둘 때, 기본 1)
//! - 노드 사각형 안에 낼 때: resize(사각형 너비, 높이) → begin → 그리기(ToonRenderer 의 화면 사각형은 풀어 둔다) → end(None, [x, 드로잉 버퍼 높이 - y - 높이, 너비, 높이]).
//! - 색 공간: 톤매핑 뒤 화면 색의 곡선은 감마 색 공간(기본)은 pow(1 / 2.2), 선형 색 공간(options.color_space 나 엔진의 ColorSpace::Linear)은 sRGB 표준 곡선(IEC 61966-2-1)이다. (ToonRenderer 의 LDR 출력과 같은 곡선)
//! - 모서리 어둠(화면 공간 AO): set_ambient_occlusion(켬, 세기, 반지름, 해상도 배율, 직접 빛 몫) 로 켠다. (기본 꺼짐, 세기 0.5, 반지름 0.5 월드 길이, 반 해상도, 직접 빛 몫 0)
//!   반 해상도 GTAO(Jimenez 2016) → 가로 흐림 → 세로 흐림과 온 해상도로 키우기, 세 패스다. 흐림은 깊이와 노멀로 가장자리를 지킨다.
//!   노멀과 깊이는 화면 바깥선(ScreenOutline)의 선의 판을 다시 쓴다. 바깥선이 없는 장면은 선은 긋지 않고 선의 판만 그리는 get_ambient_occlusion_prepass() 를 쓴다.
//!   ToonDrawQueue::set_post_process(이것) 이면 줄이 선의 판 뒤, 몸 앞에 draw_ambient_occlusion 을 부르고 렌더러에 결과를 건다. 몸 셰이더는 바탕빛(하늘과 땅 빛)에 곱하고, 직접 빛 몫만큼 해, 채움빛, 점광의 확산과 반사광에도 곱한다. (칸을 고른 뒤라 칸 경계는 그대로, 몫 0 이면 바탕빛에만)
//!   set_ambient_occlusion_color(선형 색)는 다 가린 곳의 색(기본 검정), set_ambient_occlusion_multi_bounce(true)는 바탕색으로 물드는 다중 반사다. 처음 값이면 몸 프로그램이 그대로다.
//! - 캐릭터 캡슐 가림: set_capsule_occlusion(Some(&CapsuleOcclusion { capsules, strength, maximum_distance })) 로 월드 캡슐(8 개까지, 게임이 뼈 자리로 프레임마다)을 건다. (기본 없음, 언리얼 Capsule Shadows 의 캡슐 간접 가림 갈래)
//!   모서리 어둠의 키우기 패스가 화소의 자리와 노멀로 캡슐 가림을 곱해 같은 판에 쓴다. 모서리 어둠을 끄고 캡슐만 걸면 같은 판에 캡슐 가림만 쓰는 패스 하나를 그린다. 몸 셰이더는 그대로다.
//! - 깊이 림: set_depth_rim(&DepthRimSettings { is_enabled, width, threshold, color, strength, light_direction_amount, light_direction }) 로 윤곽 안쪽에 화면에서 일정한 폭의 밝은 테를 깊이 차로 그린다. (기본 꺼짐)
//!   노멀과 깊이는 모서리 어둠처럼 선의 판을 읽는다. ToonDrawQueue::set_post_process(이것) 이면 줄이 불투명한 것 뒤, 바깥선과 비치는 것 앞에 draw_depth_rim 을 부른다. 합성 프로그램은 그대로다.
//! - 표면 아래 흐림: set_subsurface_scattering(&SubsurfaceScatteringSettings { is_enabled, scatter_width, falloff_color, strength_color }) 로 피부 재질(SkinMaterial)이 받은 확산 빛만 흐린다. (기본 꺼짐) DrawQueue3D::set_post_process(이것) 이면 줄이 불투명한 몸 바로 뒤에 그린다.
//! - 화면 공간 반사: set_screen_reflection(&ScreenReflectionSettings { is_enabled, resolution_scale, maximum_steps, thickness, maximum_distance, quantize_steps, edge_fade, maximum_roughness }) 로 화면에 보이는 불투명한 것을 바닥이나 금속에 비춘다. (기본 꺼짐)
//!   그리기 꼴 screen_reflection 이나 LitMaterial 의 금속과 거칠기가 섞는 몫을 정한다. DrawQueue3D::set_post_process(이것) 이면 줄이 불투명한 것과 하늘 뒤, 깊이 림과 바깥선과 비치는 것 앞에 draw_screen_reflection 을 부른다. 합성 프로그램은 그대로다.
//! - FXAA 와 대비 적응 샤픈: set_fxaa(켬, 샤픈 세기) 로 켠다. (기본 꺼짐) 켜면 합성을 마친 화면 색을 출력 크기의 RGBA8 판에 그리고 FXAA 패스가 읽어 출력에 쓴다. 끄면 화면과 비용이 그대로다.
//! - 후처리 뒤 그리기: add_after_post_process_pass(콜백) 로 이번 프레임 end 에서 합성(톤매핑, 블룸, 색 보정)을 마친 화면 위, FXAA 앞에 그린다. (유니티 URP 의 AfterRenderingPostProcessing)
//!   씬 깊이를 붙여 장면에 가리게도, 깊이 시험을 꺼 늘 위에 보이게도 그린다. ToonDrawQueue 는 꼴의 is_drawn_after_post_process 와 단계 ToonDrawStage::AfterPostProcess 로 이 자리에 보낸다.
//! - 후처리 앞 그리기: add_before_post_process_pass(콜백) 로 이번 프레임 end 에서 블룸과 톤매핑에 들어가기 앞, 씬 판(멀티샘플이면 멀티샘플 판, 씬 깊이)에 그린다. (유니티 URP 의 BeforeRenderingPostProcessing)
//!   그린 것은 블룸, 톤매핑, 색 보정을 같이 받는다. 장면을 다 그린 뒤 그리기를 맡긴 다른 객체(그리기 줄 같은 것)가 end 를 부르는 길에서 쓴다.
//! - 알파 출력: set_alpha_output(true, 바탕 알파) 면 장면이 덮은 몫(알파)을 끝까지 날라 바탕이 비치게 낸다. (기본 꺼짐, 끄면 알파 1 로 마무리한다, 유니티 URP 의 Alpha Processing, 언리얼의 Alpha Output)
//!   3D 아이콘 굽기(RenderTarget::bake_image)와 바탕이 비치는 3D 뷰에 후처리를 쓸 때 켠다. 켠 것만 다른 합성, FXAA, 옮기기 프로그램을 쓴다.
//! - 품질 단계: 엔진이 있으면 품질 항목 PostProcessMsaaSampleCount, Fxaa, AmbientOcclusion, AmbientOcclusionMethod, AmbientOcclusionResolutionScale, DepthRim, ScreenSpaceReflection, ScreenSpaceReflectionResolutionScale, ScreenSpaceReflectionStepCount, BloomHighPrecision,
//!   BloomResolutionScale, BloomMaximumIterationCount, GlareStreakCount, GlarePassCount 를 begin 에서 따르고, Hdr 은 생성 때 읽는다. (바뀜 차례 번호가 달라졌을 때만 건다)
//!   그 항목의 설정 함수(set_sample_count, set_fxaa, set_ambient_occlusion, set_bloom_float_color, set_bloom_resolution_scale, set_bloom_maximum_iteration_count, set_glare 의 줄 수와 패스 수)를 부르거나
//!   생성 옵션으로 sample_count 를 0 아닌 값으로, use_float_color 를 false 로 주면 그 항목은 따르지 않는다. 다시 따르게 하려면 set_quality_following.
//!   해상도 배율(set_resolution_scale)은 품질 항목 RenderScale 을 곱하지 않는다. (RenderScale 은 ToonView3D 가 건다) 엔진이 없으면 따르지 않고 지금 값(보통 단계와 같음)을 쓴다.
//!   begin 이 &self 라 따름이 바꾸는 값(표본 수, FXAA, 모서리 어둠, 글레어, 두 블룸)은 Cell 과 RefCell 에 두고, 씬 판은 RenderTarget 이 안에서 다시 짓는다. (공개 함수 꼴은 그대로)
//!   set_glare 와 set_screen_reflection 은 줄 수와 패스 수, 해상도 배율과 걸음 수 칸이 늘 있으므로 지금 값(get_glare)과 다를 때만 그 항목을 따르지 않는다. (원본은 그 칸을 주고 값이 다를 때, 따르게 두려면 `..post_process.get_glare()`, `..post_process.get_screen_reflection()` 로 채운다)
//! - 블룸 값 줄이기: set_bloom_resolution_scale(gl, 배율) 로 블룸 시작 해상도를(기본 반, 사분의 일까지), set_bloom_maximum_iteration_count(gl, 상한) 로 흐림 반복 수(기본 블룸의 흐림 쌍, 다단 블룸의 단 수)를 줄인다. (유니티 URP Bloom 의 Downscale, Max Iterations)
//! - 원본과 다른 점: GL 객체를 다시 짓는 설정(set_sample_count, set_resolution_scale, set_bloom_levels, set_bloom_float_color, set_bloom_resolution_scale, set_bloom_maximum_iteration_count)은 gl 을 받고 Result 를 돌려준다.
//!   FXAA 의 판과 패스는 end 가 &self 로 처음 지으므로 RefCell 에 둔다. (원본은 객체 안 값을 바로 고친다) 짓지 못하면 그 프레임은 FXAA 없이 출력에 바로 낸다. (원본은 예외)
//!   후처리 뒤 그리기의 콜백 목록과 판, 패스도 같은 까닭으로 RefCell 과 Cell 에 둔다. 콜백은 (gl, 출력) 을 받는 FnOnce + 'static 이다. (end 가 한 번 부르고 버린다, 후처리는 수명을 갖지 않으니 쓰는 것을 옮겨 담거나 Rc 로 나눠 든다)
//!   출력은 ToonView3D 의 ToonViewOutput 이다. (원본 output 객체 { outputFramebuffer, outputViewport })
//!   그리기 줄은 렌더러와 담은 모형을 빌려 그리므로 콜백을 넣지 않고 자리만 넣고, ToonDrawQueue::end_post_process(gl, 렌더러, 낼 프레임버퍼, 뷰포트) 가 이 end 를 부르며 그 자리에서 그린다.
//!   원본은 붙인 텍스처와 렌더버퍼를 객체로 견준다. GL 이름은 지운 뒤 다시 나올 수 있어 렌더 타겟이 GL 객체를 지을 때마다 받는 번호를 함께 견준다.
//==============================================================================
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::core::reachableprogram::{self, ReachableFeature, ReachablePrograms};
use crate::core::glcontext::GlContext;
use crate::core::gluniform::GlUniformF64;

use crate::base::matrix4::Matrix4;
use crate::core::fullscreenpass::FullscreenPass;
use crate::graphics3d::bloomeffect::BloomEffect;
use crate::graphics3d::multilevelbloomeffect::MultiLevelBloomEffect;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::{read_framebuffer_binding, read_texture_binding, GlFramebuffer, GlRenderbuffer};
use crate::core::colorspace::{add_color_space_define, read_engine_color_space, ColorSpace};
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::{MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, ResolveDescriptor, SamplerDescriptor, SurfaceDescriptor, TextureData, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, WrapMode};
use crate::graphics3d::screenoutline::{LineTarget, OutlineWidthUnit, ScreenOutline, ScreenOutlineOptions, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
use crate::graphics3d::subsurfacescatteringpass::{read_subsurface_scattering_settings, SubsurfaceScatteringPass, SubsurfaceScatteringSettings};
use crate::graphics3d::screenreflection::{create_strength_reflector, read_screen_reflection_settings, ScreenReflectionEffect, ScreenReflectionSettings, ScreenReflector};
use crate::graphics3d::toon::toonrenderer::{is_ambient_occlusion_color_used, read_ambient_occlusion_color_value};
use crate::graphics3d::toon::toonview3d::ToonViewOutput;
use crate::core::qualitysettings::{AmbientOcclusionMethod, QualityItem, QualityValues};
use crate::graphics3d::shaderprogramcache::{ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};

/// 화면 공간 모서리 어둠(GTAO) 셰이더의 공용 머리. (선의 판의 노멀과 깊이를 읽는다)
/// - 깊이는 역투영 행렬로 보기 공간 자리로 되돌려 원근과 직교를 함께 받는다. 노멀은 선의 판의 팔면체 노멀(월드)을 보기 회전으로 돌린다.
/// - 반 해상도 칸 j 가 읽는 온 해상도 화소는 floor(j x 배 + 0.5) 다. (흐림과 키우기가 같은 화소를 다시 찾는다)
macro_rules! ambient_occlusion_common_chunk {
	() => {
		"#version 300 es
precision highp float;
uniform sampler2D lineTexture;
uniform sampler2D depthTexture;
uniform mat4 inverseProjectionMatrix;
uniform mat3 viewRotation;
uniform vec2 sourceSize;
uniform vec2 sourceScale;
out vec4 fragmentColor;
float readDepth(ivec2 pixel) {
	return texelFetch(depthTexture, pixel, 0).r;
}
vec3 readViewPosition(ivec2 pixel, float depth) {
	vec2 point = (vec2(pixel) + 0.5) / sourceSize;
	vec4 position = inverseProjectionMatrix * vec4(point * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
	return position.xyz / position.w;
}
vec3 readViewNormal(ivec2 pixel) {
	vec2 folded = texelFetch(lineTexture, pixel, 0).rg * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(viewRotation * normal);
}
ivec2 readSourcePixel(ivec2 cell) {
	return ivec2(floor(vec2(cell) * sourceScale + 0.5));
}
"
	};
}
/// 반 해상도 GTAO. (Jimenez, Wu, Pesce, Jarabo 2016 "Practical Realtime Strategies for Accurate Indirect Occlusion" 의 지평선 적분)
/// - 칸마다 화면 방향 조각 SLICE_COUNT 개를 돌려 양쪽으로 STEP_COUNT 걸음씩 가장 높은 지평선을 찾고, 투영한 노멀로 코사인 가중 보임을 닫힌 식으로 적분한다.
/// - 조각 각과 걸음 자리는 인터리브드 그래디언트 잡음(Jimenez 2014)으로 칸마다 흩는다. 프레임마다 바꾸지 않으니 멈춘 화면은 그대로다. (뒤의 흐림이 잡음을 지운다)
/// - 반지름 밖 표본은 0.6 반지름부터 반지름까지 줄여 가장 낮은 지평선 쪽으로 보낸다. (먼 벽이 가리지 않게)
/// - 보임을 0.96 으로 나눠 1 에서 자른다. (트인 바닥과 볼록한 면은 정확히 1 이라 화면이 그대로다)
const AMBIENT_OCCLUSION_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), "
uniform vec4 projectionRow;
uniform float isPerspective;
uniform float radius;
uniform float pixelsPerUnit;
const int SLICE_COUNT = 4;
const int STEP_COUNT = 6;
const float PI = 3.14159265;
const float HALF_PI = 1.57079633;
// 트인 면의 보임이 이 값 이상이면 1 로 본다. (8 비트 팔면체 노멀과 깊이 정밀도, 조각 넷의 잡음으로 평평하거나 볼록한 면이 0.98 쯤으로 셈해지는 것을 지운다)
const float SELF_OCCLUSION_LIMIT = 0.96;
float readNoise(vec2 pixel) {
	return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}
float readArc(float horizon, float normalAngle) {
	return 0.25 * (-cos(2.0 * horizon - normalAngle) + cos(normalAngle) + 2.0 * horizon * sin(normalAngle));
}
void main() {
	ivec2 cell = ivec2(gl_FragCoord.xy);
	ivec2 pixel = readSourcePixel(cell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	vec3 viewVector = isPerspective > 0.5 ? normalize(-position) : vec3(0.0, 0.0, 1.0);
	float radiusPixels = min(radius * pixelsPerUnit / max(dot(projectionRow, vec4(position, 1.0)), 0.0001), sourceSize.y * 0.25);
	if (radiusPixels < 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	float sliceNoise = readNoise(gl_FragCoord.xy);
	float stepNoise = readNoise(gl_FragCoord.yx + vec2(23.0, 61.0));
	float falloffScale = 1.0 / (radius * 0.4);
	ivec2 maximumPixel = ivec2(sourceSize) - 1;
	vec2 center = vec2(pixel);
	float visibility = 0.0;
	for (int sliceIndex = 0; sliceIndex < SLICE_COUNT; ++sliceIndex) {
		float angle = (float(sliceIndex) + sliceNoise) * (PI / float(SLICE_COUNT));
		vec2 direction = vec2(cos(angle), sin(angle));
		vec3 directionVector = vec3(direction, 0.0);
		vec3 orthoDirection = directionVector - dot(directionVector, viewVector) * viewVector;
		vec3 axis = normalize(cross(directionVector, viewVector));
		vec3 projectedNormal = normal - axis * dot(normal, axis);
		float projectedLength = length(projectedNormal);
		float cosineNormal = clamp(dot(projectedNormal, viewVector) / max(projectedLength, 0.0001), -1.0, 1.0);
		float normalAngle = (dot(orthoDirection, projectedNormal) >= 0.0 ? 1.0 : -1.0) * acos(cosineNormal);
		float lowCosine0 = cos(normalAngle + HALF_PI);
		float lowCosine1 = cos(normalAngle - HALF_PI);
		float horizonCosine0 = lowCosine0;
		float horizonCosine1 = lowCosine1;
		for (int stepIndex = 0; stepIndex < STEP_COUNT; ++stepIndex) {
			float fraction = (float(stepIndex) + stepNoise) / float(STEP_COUNT);
			vec2 offset = direction * max(fraction * fraction * radiusPixels, float(stepIndex) + 1.0);
			ivec2 samplePixel0 = ivec2(floor(center + offset + 0.5));
			ivec2 samplePixel1 = ivec2(floor(center - offset + 0.5));
			if (all(greaterThanEqual(samplePixel0, ivec2(0))) && all(lessThanEqual(samplePixel0, maximumPixel))) {
				vec3 delta = readViewPosition(samplePixel0, readDepth(samplePixel0)) - position;
				float deltaLength = length(delta);
				float weight = clamp((radius - deltaLength) * falloffScale, 0.0, 1.0);
				horizonCosine0 = max(horizonCosine0, mix(lowCosine0, dot(delta, viewVector) / max(deltaLength, 0.0001), weight));
			}
			if (all(greaterThanEqual(samplePixel1, ivec2(0))) && all(lessThanEqual(samplePixel1, maximumPixel))) {
				vec3 delta = readViewPosition(samplePixel1, readDepth(samplePixel1)) - position;
				float deltaLength = length(delta);
				float weight = clamp((radius - deltaLength) * falloffScale, 0.0, 1.0);
				horizonCosine1 = max(horizonCosine1, mix(lowCosine1, dot(delta, viewVector) / max(deltaLength, 0.0001), weight));
			}
		}
		float horizon0 = normalAngle + min(acos(clamp(horizonCosine0, -1.0, 1.0)) - normalAngle, HALF_PI);
		float horizon1 = normalAngle + max(-acos(clamp(horizonCosine1, -1.0, 1.0)) - normalAngle, -HALF_PI);
		visibility += projectedLength * (readArc(horizon0, normalAngle) + readArc(horizon1, normalAngle));
	}
	fragmentColor = vec4(clamp(visibility / (float(SLICE_COUNT) * SELF_OCCLUSION_LIMIT), 0.0, 1.0), 0.0, 0.0, 1.0);
}
");
/// 가장자리 지키는 흐림의 무게. (탭 자리가 가운데의 접평면에서 떨어진 거리와 두 노멀의 각으로, Kopf 2007 joint bilateral 꼴)
macro_rules! ambient_occlusion_weight_chunk {
	() => {
		"
uniform float planeTolerance;
uniform sampler2D occlusionTexture;
uniform vec2 occlusionSize;
float readTapWeight(vec3 position, vec3 normal, ivec2 cell, out float occlusion) {
	ivec2 clampedCell = clamp(cell, ivec2(0), ivec2(occlusionSize) - 1);
	occlusion = texelFetch(occlusionTexture, clampedCell, 0).r;
	ivec2 pixel = readSourcePixel(clampedCell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		return 0.0;
	}
	vec3 tapPosition = readViewPosition(pixel, depth);
	float planeDistance = abs(dot(tapPosition - position, normal)) / planeTolerance;
	float normalWeight = pow(max(dot(readViewNormal(pixel), normal), 0.0), 8.0);
	return exp(-planeDistance * planeDistance) * normalWeight;
}
"
	};
}
/// 가로, 세로 흐림. (반 해상도, 가우스 7 탭, 방향은 blurDirection)
const AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_weight_chunk!(), "
uniform ivec2 blurDirection;
const float GAUSSIAN_WEIGHTS[4] = float[4](1.0, 0.8, 0.45, 0.2);
void main() {
	ivec2 cell = ivec2(gl_FragCoord.xy);
	ivec2 pixel = readSourcePixel(cell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	float occlusionSum = 0.0;
	float weightSum = 0.0;
	for (int offset = -3; offset <= 3; ++offset) {
		float occlusion;
		float weight = GAUSSIAN_WEIGHTS[abs(offset)] * readTapWeight(position, normal, cell + blurDirection * offset, occlusion);
		occlusionSum += occlusion * weight;
		weightSum += weight;
	}
	fragmentColor = vec4(weightSum > 0.0001 ? occlusionSum / weightSum : 1.0, 0.0, 0.0, 1.0);
}
");
/// 온 해상도로 키우기. (화소에서 가까운 반 해상도 2 x 2 칸을 쌍선형 무게에 화소의 깊이와 노멀로 고른 무게를 곱해 섞는다, 세기를 걸고 깊이 24 비트를 gba 에)
/// - 가로와 세로 흐림은 반 해상도에서 끝났으니 온 해상도 화소는 탭 넷만 읽는다. (유니티 URP 의 SSAO 처럼 흐림은 줄인 판에서, 키울 때는 깊이를 보는 쌍선형)
/// - 몸 셰이더가 제 깊이와 견주어 같은 면일 때만 읽는다. (비치는 것, 선의 판에 없는 것은 어둡히지 않는다)
const AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_weight_chunk!(), "
uniform float intensity;
vec3 packDepth(float depth) {
	float value = floor(depth * 16777215.0 + 0.5);
	float high = floor(value / 65536.0);
	float middle = floor((value - high * 65536.0) / 256.0);
	return vec3(high, middle, value - high * 65536.0 - middle * 256.0) / 255.0;
}
void main() {
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	vec2 point = (gl_FragCoord.xy - 0.5) / sourceScale;
	ivec2 baseCell = ivec2(floor(point));
	vec2 fraction = point - vec2(baseCell);
	float occlusionSum = 0.0;
	float weightSum = 0.0;
	for (int index = 0; index < 4; ++index) {
		ivec2 corner = ivec2(index & 1, index >> 1);
		float bilinear = (corner.x == 1 ? fraction.x : 1.0 - fraction.x) * (corner.y == 1 ? fraction.y : 1.0 - fraction.y);
		float occlusion;
		float weight = (bilinear + 0.0001) * readTapWeight(position, normal, baseCell + corner, occlusion);
		occlusionSum += occlusion * weight;
		weightSum += weight;
	}
	float visibility = weightSum > 0.0001 ? occlusionSum / weightSum : 1.0;
	fragmentColor = vec4(1.0 - intensity * (1.0 - visibility), packDepth(depth));
}
");
/// 가벼운 방식(AmbientOcclusionMethod::Light)의 공용 머리. (원본 AMBIENT_OCCLUSION_LIGHT_COMMON_CHUNK)
/// - 폰에서 재어 보면 기본 방식의 값은 반 해상도 GTAO 의 표본 48 개가 가장 크고, 흐림과 키우기가 화소마다 노멀과 깊이를 여러 번 읽는 것이 그 다음이다. 그래서 표본을 줄이고 뒤의 두 패스는 텍스처 하나로 끝낸다.
///   (한 프레임에 더 드는 값, 960 x 540: 아이폰 SE2 10.7 ms 에서 2.5 ms, 아이패드 미니 6 6.3 ms 에서 1.8 ms, 폴드3 8.4 ms 에서 2.9 ms, 선의 판을 그리는 값 0.6 ~ 0.8 ms 를 넣은 것)
/// - 자리는 투영 행렬의 네 수(projectionDepth)와 화소의 비탈(viewScale)로 되돌린다. 원근과 직교를 함께 받는다. (보기 공간 자리 = (화소 x viewScale.xy + viewScale.zw) x w, z)
/// - 셈한 칸은 r 에 보임, gba 에 깊이 24 비트를 쥔다. 뒤의 패스는 그 텍스처 하나만 읽어 가장자리를 지킨다.
/// - readDistanceScale 은 깊이 차를 가장자리 문턱으로 재는 배율이다. 선형으로 읽은 깊이는 16 비트쯤만 믿을 수 있어 배율에 위 끝을 둔다. (먼 곳은 그만큼 문턱이 넓어진다)
macro_rules! ambient_occlusion_light_common_chunk {
	() => {
		"#version 300 es
precision highp float;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform highp sampler2D occlusionTexture;
uniform mat3 viewRotation;
uniform vec4 projectionDepth;
uniform vec4 viewScale;
uniform vec2 sourceSize;
uniform vec2 sourceScale;
uniform vec2 occlusionSize;
uniform float depthScale;
out vec4 fragmentColor;
const vec3 DEPTH_UNPACK = vec3(16711680.0, 65280.0, 255.0) / 16777215.0;
vec3 packDepth(float depth) {
	float value = floor(depth * 16777215.0 + 0.5);
	float high = floor(value / 65536.0);
	float middle = floor((value - high * 65536.0) / 256.0);
	return vec3(high, middle, value - high * 65536.0 - middle * 256.0) / 255.0;
}
vec2 readViewDepth(float depth) {
	float clipDepth = depth * 2.0 - 1.0;
	float viewDepth = (projectionDepth.y - clipDepth * projectionDepth.w) / (clipDepth * projectionDepth.z - projectionDepth.x);
	return vec2(viewDepth, projectionDepth.z * viewDepth + projectionDepth.w);
}
float readDistanceScale(float depth) {
	float viewWidth = readViewDepth(depth).y;
	return min(depthScale * viewWidth * viewWidth, 20000.0);
}
vec3 readViewPosition(vec2 pixel, float depth) {
	vec2 viewDepth = readViewDepth(depth);
	return vec3((pixel * viewScale.xy + viewScale.zw) * viewDepth.y, viewDepth.x);
}
vec3 readViewNormal(ivec2 pixel) {
	vec2 folded = texelFetch(lineTexture, pixel, 0).rg * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(viewRotation * normal);
}
"
	};
}
/// 가벼운 GTAO. (원본 AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER, 기본 방식과 같은 지평선 적분을 칸마다 화면 방향 조각 하나, 양쪽으로 걸음 셋만 한다)
/// - 조각의 각과 걸음 자리는 3 x 3 칸의 정렬된 무늬다. 뒤의 흐림이 아홉 각을 같은 몫으로 모으니 평평한 곳에 잡음이 남지 않는다.
/// - 조각마다 트인 하늘의 몫으로 나눈 값을 쓴다. 그래서 트인 면은 어느 칸이나 1 이고, 윤곽에서 아홉 칸을 다 모으지 못해도 얼룩이 지지 않는다.
/// - 조각 평면의 노멀은 보는 쪽(facing)과 조각 방향(tilt)의 두 성분으로 셈하고, 지평선의 각은 다항식 아크코사인으로 읽는다. (각을 다시 코사인으로 바꾸지 않는다)
/// - 표본은 화소의 가운데에서 읽으니 가까운 표본은 조각 평면에서 벗어난다. 벗어난 만큼 접평면을 따라 옮겨(shift) 조각 평면에 놓는다. 그래서 기운 평면도 스스로 가리지 않는다.
/// - 화면 밖 표본은 가리지 않는 것으로 본다.
/// - 걸음이 적으면 지평선을 덜 찾아 옅어진다. 그만큼 가림에 OCCLUSION_GAIN 을 곱해 기본 방식과 평균 어둡기를 맞춘다. (트인 곳은 1 그대로)
const AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_light_common_chunk!(), "
uniform float isPerspective;
uniform float radius;
uniform float pixelsPerUnit;
const int STEP_COUNT = 3;
const float PI = 3.14159265;
const float OCCLUSION_GAIN = 1.25;
const float SELF_OCCLUSION_LIMIT = 0.96;
float readAngle(float cosine) {
	float size = abs(cosine);
	float angle = (((-0.0187293 * size + 0.0742610) * size - 0.2121144) * size + 1.5707288) * sqrt(1.0 - size);
	return cosine < 0.0 ? PI - angle : angle;
}
float readHorizonCosine(vec3 position, vec3 viewVector, vec3 axis, vec3 shift, vec2 pixel, float lowCosine) {
	vec2 samplePixel = clamp(pixel, vec2(0.0), sourceSize - 1.0);
	vec3 delta = readViewPosition(samplePixel, texelFetch(depthTexture, ivec2(samplePixel), 0).r) - position;
	delta -= shift * dot(delta, axis);
	float lengthSquared = max(dot(delta, delta), 0.00000001);
	float inverseLength = inversesqrt(lengthSquared);
	float weight = samplePixel == pixel ? clamp((radius - lengthSquared * inverseLength) * 2.5 / radius, 0.0, 1.0) : 0.0;
	return mix(lowCosine, dot(delta, viewVector) * inverseLength, weight);
}
float readArc(float cosine, float cosineNormal, float sineNormal) {
	float sineSquared = 1.0 - cosine * cosine;
	return sineSquared * cosineNormal + (readAngle(cosine) - cosine * sqrt(sineSquared)) * sineNormal;
}
void main() {
	vec2 cell = floor(gl_FragCoord.xy);
	vec2 pixel = floor(cell * sourceScale + 0.5);
	float depth = texelFetch(depthTexture, ivec2(pixel), 0).r;
	fragmentColor = vec4(1.0);
	if (depth >= 1.0) {
		return;
	}
	fragmentColor.gba = packDepth(depth);
	vec3 position = readViewPosition(pixel, depth);
	float radiusPixels = min(radius * pixelsPerUnit / max(projectionDepth.z * position.z + projectionDepth.w, 0.0001), sourceSize.y * 0.25);
	if (radiusPixels < 1.0) {
		return;
	}
	vec3 normal = readViewNormal(ivec2(pixel));
	vec3 viewVector = isPerspective > 0.5 ? normalize(-position) : vec3(0.0, 0.0, 1.0);
	vec2 tile = mod(cell, 3.0);
	float tileIndex = tile.x + tile.y * 3.0;
	float stepOffset = (mod(tileIndex * 4.0, 9.0) + 0.5) / 9.0;
	float angle = (tileIndex + 0.5) * PI / 9.0;
	vec2 direction = vec2(cos(angle), sin(angle));
	float facing = max(dot(normal, viewVector), 0.0001);
	float lean = dot(direction, viewVector.xy);
	float inverseLean = inversesqrt(max(1.0 - lean * lean, 0.0001));
	float tilt = (dot(direction, normal.xy) - lean * facing) * inverseLean;
	float inverseLength = inversesqrt(facing * facing + tilt * tilt);
	float cosineNormal = min(facing * inverseLength, 1.0);
	float sineNormal = clamp(tilt * inverseLength, -1.0, 1.0);
	vec3 axis = cross(vec3(direction, 0.0), viewVector) * inverseLean;
	vec3 shift = (axis - normal * dot(axis, normal)) * inverseLength * inverseLength;
	float horizonCosine0 = -sineNormal;
	float horizonCosine1 = sineNormal;
	for (int stepIndex = 0; stepIndex < STEP_COUNT; ++stepIndex) {
		float fraction = (float(stepIndex) + stepOffset) / float(STEP_COUNT);
		vec2 offset = floor(direction * max(fraction * sqrt(fraction) * radiusPixels, float(stepIndex) + 1.0) + 0.5);
		horizonCosine0 = max(horizonCosine0, readHorizonCosine(position, viewVector, axis, shift, pixel + offset, -sineNormal));
		horizonCosine1 = max(horizonCosine1, readHorizonCosine(position, viewVector, axis, shift, pixel - offset, sineNormal));
	}
	float visibility = readArc(min(horizonCosine0, 1.0), cosineNormal, sineNormal) + readArc(min(horizonCosine1, 1.0), cosineNormal, -sineNormal);
	float openVisibility = 2.0 * (cosineNormal + abs(sineNormal) * readAngle(cosineNormal));
	fragmentColor.r = clamp(1.0 - OCCLUSION_GAIN * (1.0 - min(visibility / (openVisibility * SELF_OCCLUSION_LIMIT), 1.0)), 0.0, 1.0);
}
");
/// 가벼운 흐림. (원본 AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER, 한 번에 5 x 5 칸, 1, 2, 3, 2, 1 의 무게)
/// - 세 칸 상자를 두 번 겹친 무게라 3 x 3 무늬가 평평한 곳에서 지워지고, 걸음이 적어 생기는 층도 풀린다.
/// - 가운데에서 4/3 칸 떨어진 자리를 선형으로 읽으면 두 칸이 1 대 2 로 섞여 읽기 아홉 번이 스물다섯 칸을 모은다. 깊이를 나눠 담은 세 바이트는 더하기로만 풀리니 선형으로 섞은 뒤 풀어도 섞은 깊이가 된다.
/// - 가장자리는 깊이만으로 지킨다. 가운데의 기울기는 양쪽 가운데 깊이 차가 작은 쪽으로 셈하고, 그 평면에서 벗어난 만큼 뺀다. (투영한 깊이는 화면에서 평면이 곧아 기울기가 같다)
/// - 아홉 자리 가운데 버린 것이 있으면(물건의 윤곽) 이웃 칸을 하나씩 읽어 3 x 3 으로 다시 모은다. 윤곽을 걸친 자리를 통째로 버려 점이 남는 것을 막는다.
const AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_light_common_chunk!(), "
vec2 sumNeighbors(float depth, vec4 left, vec4 right, vec4 bottom, vec4 top, vec4 leftBottom, vec4 rightBottom, vec4 leftTop, vec4 rightTop) {
	vec4 sideDepth = vec4(dot(left.gba, DEPTH_UNPACK), dot(right.gba, DEPTH_UNPACK), dot(bottom.gba, DEPTH_UNPACK), dot(top.gba, DEPTH_UNPACK)) - depth;
	vec4 cornerDepth = vec4(dot(leftBottom.gba, DEPTH_UNPACK), dot(rightBottom.gba, DEPTH_UNPACK), dot(leftTop.gba, DEPTH_UNPACK), dot(rightTop.gba, DEPTH_UNPACK)) - depth;
	vec2 slope = vec2(abs(sideDepth.x) < abs(sideDepth.y) ? -sideDepth.x : sideDepth.y, abs(sideDepth.z) < abs(sideDepth.w) ? -sideDepth.z : sideDepth.w);
	float distanceScale = readDistanceScale(depth);
	vec4 sideWeight = clamp(1.5 - abs(sideDepth - vec4(-slope.x, slope.x, -slope.y, slope.y)) * distanceScale, 0.0, 1.0);
	vec4 cornerWeight = clamp(1.5 - abs(cornerDepth - vec4(-slope.x - slope.y, slope.x - slope.y, slope.y - slope.x, slope.x + slope.y)) * distanceScale, 0.0, 1.0);
	return vec2(dot(vec4(left.r, right.r, bottom.r, top.r), sideWeight) + dot(vec4(leftBottom.r, rightBottom.r, leftTop.r, rightTop.r), cornerWeight), dot(sideWeight, vec4(1.0)) + dot(cornerWeight, vec4(1.0)));
}
void main() {
	ivec2 cell = ivec2(gl_FragCoord.xy);
	vec4 center = texelFetch(occlusionTexture, cell, 0);
	fragmentColor = center;
	float depth = dot(center.gba, DEPTH_UNPACK);
	if (depth >= 1.0) {
		return;
	}
	vec2 middle = gl_FragCoord.xy / occlusionSize;
	vec2 low = (gl_FragCoord.xy - 4.0 / 3.0) / occlusionSize;
	vec2 high = (gl_FragCoord.xy + 4.0 / 3.0) / occlusionSize;
	vec2 neighbors = sumNeighbors(depth, textureLod(occlusionTexture, vec2(low.x, middle.y), 0.0), textureLod(occlusionTexture, vec2(high.x, middle.y), 0.0), textureLod(occlusionTexture, vec2(middle.x, low.y), 0.0), textureLod(occlusionTexture, vec2(middle.x, high.y), 0.0), textureLod(occlusionTexture, low, 0.0), textureLod(occlusionTexture, vec2(high.x, low.y), 0.0), textureLod(occlusionTexture, vec2(low.x, high.y), 0.0), textureLod(occlusionTexture, high, 0.0));
	if (neighbors.y < 7.9) {
		ivec2 lowCell = max(cell - 1, ivec2(0));
		ivec2 highCell = min(cell + 1, ivec2(occlusionSize) - 1);
		neighbors = sumNeighbors(depth, texelFetch(occlusionTexture, ivec2(lowCell.x, cell.y), 0), texelFetch(occlusionTexture, ivec2(highCell.x, cell.y), 0), texelFetch(occlusionTexture, ivec2(cell.x, lowCell.y), 0), texelFetch(occlusionTexture, ivec2(cell.x, highCell.y), 0), texelFetch(occlusionTexture, lowCell, 0), texelFetch(occlusionTexture, ivec2(highCell.x, lowCell.y), 0), texelFetch(occlusionTexture, ivec2(lowCell.x, highCell.y), 0), texelFetch(occlusionTexture, highCell, 0));
	}
	fragmentColor.r = (center.r + neighbors.x) / (1.0 + neighbors.y);
}
");
/// 가벼운 키우기. (원본 AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER, 결과 꼴은 기본 방식의 키우기와 같다)
/// - 둘레 네 칸을 선형으로 한 번 읽어, 섞은 깊이가 이 화소의 깊이와 맞으면 그 보임을 쓴다. 화면의 거의 모든 화소가 여기서 끝난다.
/// - 맞지 않으면(물건의 윤곽) 네 칸을 하나씩 읽어 쌍선형 무게에 깊이 차로 고른 무게를 곱해 섞는다.
const AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_light_common_chunk!(), "
uniform float intensity;
void main() {
	vec2 pixel = floor(gl_FragCoord.xy);
	float depth = texelFetch(depthTexture, ivec2(pixel), 0).r;
	fragmentColor = vec4(1.0);
	if (depth >= 1.0) {
		return;
	}
	vec2 point = pixel / sourceScale;
	vec4 smoothed = textureLod(occlusionTexture, (point + 0.5) / occlusionSize, 0.0);
	float visibility = smoothed.r;
	float distanceScale = readDistanceScale(depth);
	if (abs(dot(smoothed.gba, DEPTH_UNPACK) - depth) * distanceScale > 0.5) {
		ivec2 cell = ivec2(point);
		ivec2 nextCell = min(cell + 1, ivec2(occlusionSize) - 1);
		vec2 fraction = fract(point);
		vec4 leftBottom = texelFetch(occlusionTexture, cell, 0);
		vec4 rightBottom = texelFetch(occlusionTexture, ivec2(nextCell.x, cell.y), 0);
		vec4 leftTop = texelFetch(occlusionTexture, ivec2(cell.x, nextCell.y), 0);
		vec4 rightTop = texelFetch(occlusionTexture, nextCell, 0);
		vec4 depthDistance = (vec4(dot(leftBottom.gba, DEPTH_UNPACK), dot(rightBottom.gba, DEPTH_UNPACK), dot(leftTop.gba, DEPTH_UNPACK), dot(rightTop.gba, DEPTH_UNPACK)) - depth) * distanceScale;
		vec4 bilinear = vec4(1.0 - fraction.x, fraction.x, 1.0 - fraction.x, fraction.x) * vec4(1.0 - fraction.y, 1.0 - fraction.y, fraction.y, fraction.y);
		vec4 weight = (bilinear + 0.001) / (depthDistance * depthDistance + 0.01);
		visibility = dot(vec4(leftBottom.r, rightBottom.r, leftTop.r, rightTop.r), weight) / dot(weight, vec4(1.0));
	}
	fragmentColor = vec4(1.0 - intensity * (1.0 - visibility), packDepth(depth));
}
");
/// 캐릭터 캡슐 가림 셈. (원본 AMBIENT_OCCLUSION_CAPSULE_CHUNK, 언리얼 Capsule Shadows 의 캡슐 간접 가림 갈래, 캐릭터를 뼈 자리의 캡슐로 보고 둘레 바닥과 벽을 엷게 어둡힌다)
/// - 캡슐마다 선분에서 화소와 가장 가까운 점 c 의 구로 가림을 센다. d = c - p, a = clamp(dot(n, d / |d|), 0, 1) x (r / |d|)^2 x (1 - smoothstep(최대 x 0.5, 최대, |d|)).
///   보임 = 캡슐마다 clamp(1 - a x 세기, 0, 1) 의 곱. (구 가림 해석식 Quilez 2006 <https://iquilezles.org/articles/sphereao/> 를 캡슐로 넓힌 근사라 짐작이다, 셈 원문은 못 찾았다)
/// - 자리와 노멀은 보기 공간이다. (캡슐은 그릴 때 보기 행렬로 옮겨 넘긴다) 유니폼 17 칸: 시작(xyz, w 반지름) 8, 끝(xyz, w 최대 거리) 8, 개수와 세기.
macro_rules! ambient_occlusion_capsule_chunk {
	() => {
		"
uniform vec4 capsuleStarts[8];
uniform vec4 capsuleEnds[8];
uniform vec2 capsuleParameters;
float readCapsuleVisibility(vec3 position, vec3 normal) {
	float visibility = 1.0;
	int capsuleCount = int(capsuleParameters.x + 0.5);
	for (int index = 0; index < 8; ++index) {
		if (index >= capsuleCount) {
			break;
		}
		vec3 start = capsuleStarts[index].xyz;
		vec3 segment = capsuleEnds[index].xyz - start;
		float along = clamp(dot(position - start, segment) / max(dot(segment, segment), 0.000001), 0.0, 1.0);
		vec3 delta = start + segment * along - position;
		float capsuleDistance = max(length(delta), 0.0001);
		float radiusRatio = capsuleStarts[index].w / capsuleDistance;
		float maximumDistance = capsuleEnds[index].w;
		float occlusion = clamp(dot(normal, delta / capsuleDistance), 0.0, 1.0) * radiusRatio * radiusRatio * (1.0 - smoothstep(maximumDistance * 0.5, maximumDistance, capsuleDistance));
		visibility *= clamp(1.0 - occlusion * capsuleParameters.y, 0.0, 1.0);
	}
	return visibility;
}
"
	};
}
/// 키우기의 마지막 줄. (원본 AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE, 키우기에 캡슐 가림을 얹은 갈래는 키우기 글에서 이 줄만 바꾸고 main 앞에 캡슐 셈을 넣는다, 기본 키우기 글은 그대로)
const AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE: &str = "fragmentColor = vec4(1.0 - intensity * (1.0 - visibility), packDepth(depth));";
/// 캡슐 가림을 곱한 키우기의 마지막 줄. (원본 AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE)
const AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE: &str = "fragmentColor = vec4((1.0 - intensity * (1.0 - visibility)) * readCapsuleVisibility(position, normal), packDepth(depth));";
/// 가벼운 키우기에 캡슐 가림을 곱한 것의 마지막 줄. (원본 AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE, 가벼운 방식의 GTAO 와 캡슐을 함께 켠 프레임)
const AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE: &str = "fragmentColor = vec4((1.0 - intensity * (1.0 - visibility)) * readCapsuleVisibility(readViewPosition(pixel, depth), readViewNormal(ivec2(pixel))), packDepth(depth));";
/// 캡슐 가림만. (원본 AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER, GTAO 를 끄고 캡슐만 켠 프레임, 선의 판 해상도로 키우기와 같은 판에 r 캡슐 보임, gba 깊이 24 비트를 쓴다)
const AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_capsule_chunk!(), "
vec3 packDepth(float depth) {
	float value = floor(depth * 16777215.0 + 0.5);
	float high = floor(value / 65536.0);
	float middle = floor((value - high * 65536.0) / 256.0);
	return vec3(high, middle, value - high * 65536.0 - middle * 256.0) / 255.0;
}
void main() {
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	fragmentColor = vec4(readCapsuleVisibility(readViewPosition(pixel, depth), readViewNormal(pixel)), packDepth(depth));
}
");
/// 캡슐 가림 캡슐 수 한도. (원본 CAPSULE_OCCLUSION_MAXIMUM_COUNT, 셰이더 배열 크기)
const CAPSULE_OCCLUSION_MAXIMUM_COUNT: usize = 8;

//==============================================================================
/// 키우기에 캡슐 가림을 곱한 셰이더 글. (원본 AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_FRAGMENT_SHADER, GTAO 와 캡슐을 함께 켠 프레임, 결과 = 세기를 건 GTAO 보임 x 캡슐 보임)
/// - 키우기 글의 main 앞에 캡슐 셈을 넣고 마지막 줄만 바꾼다. (원본과 같은 바꾸기, 글자까지 같다)
//==============================================================================
fn read_capsule_upsample_fragment_shader() -> String {
	AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.replacen("void main() {", concat!(ambient_occlusion_capsule_chunk!(), "void main() {"), 1).replacen(AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE, AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE, 1)
}

//==============================================================================
/// 가벼운 키우기에 캡슐 가림을 곱한 셰이더 글. (원본 AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_FRAGMENT_SHADER, read_capsule_upsample_fragment_shader 와 같은 바꾸기)
//==============================================================================
fn read_light_capsule_upsample_fragment_shader() -> String {
	AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER.replacen("void main() {", concat!(ambient_occlusion_capsule_chunk!(), "void main() {"), 1).replacen(AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE, AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE, 1)
}

// 판을 덮어쓰기 앞에 비울 값. (옛 내용을 읽어 들이지 않게 하는 비우기. invalidate_framebuffer 는 아이패드와 아이폰 사파리에서 프레임마다 수 ~ 수십 ms 가 붙어 쓰지 않는다, 원본 ZERO_CLEAR_FLOAT_VALUE)
const ZERO_CLEAR_FLOAT_VALUE: [f32; 4] = [0.0; 4];
// 합성 셰이더. (톤매핑 곡선과 색 표는 정의로 고른다, 정의가 없으면 ACES 곡선에 색 표 없음)
// - TOON_TONE_MAPPING_NEUTRAL, TOON_TONE_MAPPING_HABLE, TOON_TONE_MAPPING_REINHARD, TOON_TONE_MAPPING_LINEAR 가운데 하나를 정의하면 그 곡선을 쓴다. (set_tone_mapping)
// - TOON_COLOR_LOOKUP 을 정의하면 색 보정(대비) 뒤, 가장자리 어둡게 앞에서 색 표(3D 텍스처)를 읽어 세기만큼 섞는다. (set_color_lookup)
/// 합성 프래그먼트 셰이더. (씬에 블룸을 더해 HDR 길은 노출, 톤매핑, 감마를 걸고 LDR 길은 그대로 자른 뒤, 밝기(밝힌 자리 안은 1 쪽으로), 채도, 색조, 안개빛, 대비, 가장자리 어둡게 차례로 건다)
const COMPOSITE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sceneTexture;
uniform sampler2D bloomTexture;
uniform sampler2D depthTexture;
uniform float bloomStrength;
uniform float exposure;
uniform float hdrInput;
uniform float brightness;
uniform vec4 litCenter;
uniform float litInnerRadius;
uniform mat4 inverseViewProjectionMatrix;
uniform float saturation;
uniform float contrast;
uniform vec3 toneColor;
uniform float toneAmount;
uniform vec3 hazeColor;
uniform float hazeAmount;
uniform float vignetteStrength;
#if defined(TOON_TONE_MAPPING_HABLE) || defined(TOON_TONE_MAPPING_REINHARD)
uniform float whitePoint;
#endif
#ifdef TOON_COLOR_LOOKUP
precision highp sampler3D;
uniform sampler3D colorLookupTexture;
uniform float colorLookupStrength;
uniform vec3 colorLookupScale;
uniform vec3 colorLookupOffset;
#endif
out vec4 fragmentColor;
#ifdef TOON_TONE_MAPPING_HABLE
vec3 mapHableCurve(vec3 color) {
	return (color * (0.15 * color + 0.10 * 0.50) + 0.20 * 0.02) / (color * (0.15 * color + 0.50) + 0.20 * 0.30) - 0.02 / 0.30;
}
#endif
vec3 mapTone(vec3 color) {
	color *= exposure;
#if defined(TOON_TONE_MAPPING_NEUTRAL)
	float minimumChannel = min(color.r, min(color.g, color.b));
	float offset = minimumChannel <= 0.08 ? minimumChannel - 6.25 * minimumChannel * minimumChannel : 0.04;
	color -= offset;
	float peak = max(color.r, max(color.g, color.b));
	if (peak <= 0.76) {
		return clamp(color, 0.0, 1.0);
	}
	float newPeak = 1.0 - 0.24 * 0.24 / (peak + 0.24 - 0.76);
	color *= newPeak / peak;
	float keep = 1.0 / (0.15 * (peak - newPeak) + 1.0);
	return clamp(mix(vec3(newPeak), color, keep), 0.0, 1.0);
#elif defined(TOON_TONE_MAPPING_HABLE)
	return clamp(mapHableCurve(color * 2.0) / mapHableCurve(vec3(whitePoint)), 0.0, 1.0);
#elif defined(TOON_TONE_MAPPING_REINHARD)
	return clamp(color * (1.0 + color / (whitePoint * whitePoint)) / (1.0 + color), 0.0, 1.0);
#elif defined(TOON_TONE_MAPPING_LINEAR)
	return clamp(color, 0.0, 1.0);
#else
	return clamp((color * (2.51 * color + 0.03)) / (color * (2.43 * color + 0.59) + 0.14), 0.0, 1.0);
#endif
}
#ifdef TOON_COLOR_LOOKUP
vec3 applyColorLookup(vec3 color) {
	vec3 clampedColor = clamp(color, 0.0, 1.0);
	float lookupSize = float(textureSize(colorLookupTexture, 0).x);
	vec3 domainColor = clamp(clampedColor * colorLookupScale + colorLookupOffset, 0.0, 1.0);
	vec3 lookupCoordinate = domainColor * ((lookupSize - 1.0) / lookupSize) + 0.5 / lookupSize;
	vec3 lookupColor = texture(colorLookupTexture, lookupCoordinate).rgb;
	return mix(clampedColor, lookupColor, colorLookupStrength);
}
#endif
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toOutput(vec3 color) {
	return mix(color * 12.92, 1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), color));
}
#endif
void main() {
	vec3 scene = texture(sceneTexture, fragmentTextureCoordinate).rgb;
	vec3 bloom = texture(bloomTexture, fragmentTextureCoordinate).rgb;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = hdrInput > 0.5 ? toOutput(mapTone(scene + bloom * bloomStrength)) : clamp(scene + bloom * bloomStrength, 0.0, 1.0);
#else
	vec3 color = hdrInput > 0.5 ? pow(mapTone(scene + bloom * bloomStrength), vec3(1.0 / 2.2)) : clamp(scene + bloom * bloomStrength, 0.0, 1.0);
#endif
	float localBrightness = brightness;
	if (litCenter.w > 0.0) {
		float depth = texture(depthTexture, fragmentTextureCoordinate).r;
		vec4 worldPoint = inverseViewProjectionMatrix * vec4(fragmentTextureCoordinate * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
		float litDistance = length(worldPoint.xz / worldPoint.w - litCenter.xz);
		localBrightness = mix(brightness, 1.0, 1.0 - smoothstep(litInnerRadius, litCenter.w, litDistance));
	}
	color *= localBrightness;
	float luminance = dot(color, vec3(0.2126, 0.7152, 0.0722));
	color = mix(vec3(luminance), color, saturation);
	color = mix(color, color * toneColor, toneAmount);
	color = mix(color, hazeColor, hazeAmount * (1.0 - luminance));
	color = (color - 0.5) * contrast + 0.5;
#ifdef TOON_COLOR_LOOKUP
	color = applyColorLookup(color);
#endif
	vec2 centered = fragmentTextureCoordinate * 2.0 - 1.0;
	color *= 1.0 - vignetteStrength * smoothstep(0.45, 1.42, length(centered));
	fragmentColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
";

/// 합성 셰이더에서 알파를 나르는 꼴을 지을 때 바꾸는 자리. (원본 COMPOSITE_MAIN_HEAD, COMPOSITE_LIGHT_SUM, COMPOSITE_MAIN_TAIL, main 의 앞 세 줄, 빛의 합, 마지막 줄)
const COMPOSITE_MAIN_HEAD: &str = "void main() {
	vec3 scene = texture(sceneTexture, fragmentTextureCoordinate).rgb;
	vec3 bloom = texture(bloomTexture, fragmentTextureCoordinate).rgb;
";
const COMPOSITE_LIGHT_SUM: &str = "scene + bloom * bloomStrength";
const COMPOSITE_MAIN_TAIL: &str = "	fragmentColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
";
/// 알파를 나르는 합성의 main. (원본 COMPOSITE_ALPHA_MAIN, 글자까지 같다. 씬 판은 미리 곱한 선형 색과 덮은 몫(알파)이다, 톤매핑부터 가장자리 어둡게까지가 shadeDisplay)
/// - 덮은 몫이 1 인 화소는 불투명 합성과 같은 셈이라 같은 색이다.
/// - 그 밖은 덮은 몫과 빈 몫을 따로 화면 색으로 바꿔 몫대로 더한다. 덮은 쪽 색은 알파로 나눠 곧은 색으로 돌린 뒤 셈하고 다시 곱하므로 가장자리에 검은 테도 흰 테도 없다.
/// - 더해진 빛(블룸, 글레어, 알파보다 밝은 몫인 더하기 섞기의 빛)은 두 몫에 같이 더한다. 빈 곳에서는 빛이 화면 색을 밝힌 만큼만 남기고 알파는 올리지 않아, 얹을 때 바탕에 더해지는 빛이 된다.
///   (유니티 URP 의 UberPost 도 알파 0 인 곳에 블룸 색을 남기고 알파는 씬의 것을 그대로 낸다)
/// - 빛이 없는 빈 곳은 색 보정(대비, 안개빛)을 켜도 0 이다.
const COMPOSITE_ALPHA_MAIN: &str = "void main() {
	vec4 scene = texture(sceneTexture, fragmentTextureCoordinate);
	vec3 bloom = texture(bloomTexture, fragmentTextureCoordinate).rgb;
	float alpha = clamp(scene.a, 0.0, 1.0);
	vec3 color;
	if (alpha >= 1.0) {
		color = shadeDisplay(scene.rgb + bloom * bloomStrength);
	}
	else {
		vec3 addedLight = max(scene.rgb - alpha, vec3(0.0)) + bloom * bloomStrength;
		color = max(shadeDisplay(addedLight) - shadeDisplay(vec3(0.0)), vec3(0.0)) * (1.0 - alpha);
		if (alpha > 0.0) {
			color += shadeDisplay(min(scene.rgb / alpha, vec3(1.0)) + addedLight) * alpha;
		}
	}
	fragmentColor = vec4(color, alpha);
}
";
/// 알파를 나르는 합성의 정의. (합성 프로그램 표에서 불투명 합성과 가르는 이름, 셰이더 글은 read_composite_alpha_fragment_shader, 원본 ALPHA_OUTPUT_DEFINE)
const ALPHA_OUTPUT_DEFINE: &str = "TOON_ALPHA_OUTPUT";

//==============================================================================
/// 알파를 나르는 합성 셰이더 글. (원본 COMPOSITE_ALPHA_FRAGMENT_SHADER, set_alpha_output)
/// - 합성 셰이더의 main 을 shadeDisplay 함수로 바꾸고 알파를 나르는 main 을 잇는다. (원본과 같은 바꾸기, 글자까지 같다)
//==============================================================================
fn read_composite_alpha_fragment_shader() -> String {
	let shade_tail = format!("\treturn clamp(color, 0.0, 1.0);\n}}\n{}", COMPOSITE_ALPHA_MAIN);
	COMPOSITE_FRAGMENT_SHADER.replacen(COMPOSITE_MAIN_HEAD, "vec3 shadeDisplay(vec3 light) {\n", 1).replace(COMPOSITE_LIGHT_SUM, "light").replacen(COMPOSITE_MAIN_TAIL, &shade_tail, 1)
}

/// FXAA 와 대비 적응 샤픈 셰이더. (원본 FXAA_FRAGMENT_SHADER, 예제 toonshading 의 FXAA_FRAGMENTSHADER_SOURCE 를 그대로 옮김, 톤매핑과 색 곡선을 마친 화면 색에 건다, 글자까지 원본과 같다)
/// - FXAA 는 휘도 대비로 끝 방향을 찾아 그 방향으로 두 번 섞는다. (NVIDIA FXAA 의 가벼운 꼴, 방향 줄임 1/8, 최소 1/128, 최대 8 텍셀)
/// - sharpenStrength 가 0 보다 크면 FXAA 뒤에 이웃 넷의 대비에 맞춰 날을 세운다. (AMD FidelityFX CAS 와 같은 뜻의 대비 적응 샤픈)
const FXAA_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
uniform vec2 texelSize;
uniform float sharpenStrength;
out vec4 fragmentColor;

float luminance(vec3 color) {
	return dot(color, vec3(0.299, 0.587, 0.114));
}

vec3 sharpen(vec3 color, vec2 coordinate) {
	vec3 north = texture(sourceTexture, coordinate + vec2(0.0, -1.0) * texelSize).rgb;
	vec3 south = texture(sourceTexture, coordinate + vec2(0.0, 1.0) * texelSize).rgb;
	vec3 west = texture(sourceTexture, coordinate + vec2(-1.0, 0.0) * texelSize).rgb;
	vec3 east = texture(sourceTexture, coordinate + vec2(1.0, 0.0) * texelSize).rgb;
	vec3 minimumColor = min(color, min(min(north, south), min(west, east)));
	vec3 maximumColor = max(color, max(max(north, south), max(west, east)));
	vec3 contrast = min(minimumColor, 1.0 - maximumColor) / max(maximumColor, vec3(0.001));
	vec3 weight = sqrt(clamp(contrast, 0.0, 1.0)) * sharpenStrength;
	vec3 sharpened = (color + (north + south + west + east) * weight) / (1.0 + 4.0 * weight);
	return mix(color, color * 2.0 - sharpened, weight);
}

void main() {
	vec3 colorNorthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, -1.0) * texelSize).rgb;
	vec3 colorNorthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, -1.0) * texelSize).rgb;
	vec3 colorSouthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, 1.0) * texelSize).rgb;
	vec3 colorSouthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, 1.0) * texelSize).rgb;
	vec3 colorCenter = texture(sourceTexture, fragmentTextureCoordinate).rgb;
	float lumaNorthWest = luminance(colorNorthWest);
	float lumaNorthEast = luminance(colorNorthEast);
	float lumaSouthWest = luminance(colorSouthWest);
	float lumaSouthEast = luminance(colorSouthEast);
	float lumaCenter = luminance(colorCenter);
	float lumaMinimum = min(lumaCenter, min(min(lumaNorthWest, lumaNorthEast), min(lumaSouthWest, lumaSouthEast)));
	float lumaMaximum = max(lumaCenter, max(max(lumaNorthWest, lumaNorthEast), max(lumaSouthWest, lumaSouthEast)));

	vec2 direction;
	direction.x = -((lumaNorthWest + lumaNorthEast) - (lumaSouthWest + lumaSouthEast));
	direction.y = ((lumaNorthWest + lumaSouthWest) - (lumaNorthEast + lumaSouthEast));
	float directionReduce = max((lumaNorthWest + lumaNorthEast + lumaSouthWest + lumaSouthEast) * (0.25 * 0.125), 1.0 / 128.0);
	float reciprocalDirectionMinimum = 1.0 / (min(abs(direction.x), abs(direction.y)) + directionReduce);
	direction = min(vec2(8.0), max(vec2(-8.0), direction * reciprocalDirectionMinimum)) * texelSize;

	vec3 colorA = 0.5 * (texture(sourceTexture, fragmentTextureCoordinate + direction * (1.0 / 3.0 - 0.5)).rgb + texture(sourceTexture, fragmentTextureCoordinate + direction * (2.0 / 3.0 - 0.5)).rgb);
	vec3 colorB = colorA * 0.5 + 0.25 * (texture(sourceTexture, fragmentTextureCoordinate + direction * -0.5).rgb + texture(sourceTexture, fragmentTextureCoordinate + direction * 0.5).rgb);
	float lumaB = luminance(colorB);
	vec3 color = (lumaB < lumaMinimum || lumaB > lumaMaximum) ? colorA : colorB;
	if (sharpenStrength > 0.0) {
		color = sharpen(color, fragmentTextureCoordinate);
	}
	fragmentColor = vec4(color, 1.0);
}
";

/// 알파를 나르는 FXAA 셰이더. (원본 FXAA_ALPHA_FRAGMENT_SHADER, set_alpha_output, 위의 FXAA 와 같은 셈을 미리 곱한 색과 알파 네 칸에 건다, 글자까지 원본과 같다)
/// - 색만 섞으면 가장자리의 색과 알파가 어긋나 테가 생기므로 알파도 같은 자리에서 같은 몫으로 섞는다. 둘레가 모두 불투명한 화소는 불투명 FXAA 와 같은 색이다.
/// - 빈 몫의 밝기는 둘레의 덮은 색이 어두우면 흰 쪽(1), 밝으면 검은 쪽(0)으로 본다. (검은 바깥선도 흰 물체도 빈 바탕과의 계단을 찾게)
/// - 샤픈은 자기와 이웃 넷이 모두 불투명한 화소에만 건다. (비치는 화소의 색만 날을 세우면 알파와 어긋난다)
const FXAA_ALPHA_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
uniform vec2 texelSize;
uniform float sharpenStrength;
out vec4 fragmentColor;

float luminance(vec3 color) {
	return dot(color, vec3(0.299, 0.587, 0.114));
}

float luminanceOver(vec4 color, float emptyLuminance) {
	return luminance(color.rgb) + (1.0 - color.a) * emptyLuminance;
}

vec3 sharpen(vec4 color, vec2 coordinate) {
	vec4 north = texture(sourceTexture, coordinate + vec2(0.0, -1.0) * texelSize);
	vec4 south = texture(sourceTexture, coordinate + vec2(0.0, 1.0) * texelSize);
	vec4 west = texture(sourceTexture, coordinate + vec2(-1.0, 0.0) * texelSize);
	vec4 east = texture(sourceTexture, coordinate + vec2(1.0, 0.0) * texelSize);
	if (min(color.a, min(min(north.a, south.a), min(west.a, east.a))) < 1.0) {
		return color.rgb;
	}
	vec3 minimumColor = min(color.rgb, min(min(north.rgb, south.rgb), min(west.rgb, east.rgb)));
	vec3 maximumColor = max(color.rgb, max(max(north.rgb, south.rgb), max(west.rgb, east.rgb)));
	vec3 contrast = min(minimumColor, 1.0 - maximumColor) / max(maximumColor, vec3(0.001));
	vec3 weight = sqrt(clamp(contrast, 0.0, 1.0)) * sharpenStrength;
	vec3 sharpened = (color.rgb + (north.rgb + south.rgb + west.rgb + east.rgb) * weight) / (1.0 + 4.0 * weight);
	return mix(color.rgb, color.rgb * 2.0 - sharpened, weight);
}

void main() {
	vec4 colorNorthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, -1.0) * texelSize);
	vec4 colorNorthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, -1.0) * texelSize);
	vec4 colorSouthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, 1.0) * texelSize);
	vec4 colorSouthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, 1.0) * texelSize);
	vec4 colorCenter = texture(sourceTexture, fragmentTextureCoordinate);
	vec4 colorSum = colorNorthWest + colorNorthEast + colorSouthWest + colorSouthEast + colorCenter;
	float emptyLuminance = luminance(colorSum.rgb) < 0.5 * colorSum.a ? 1.0 : 0.0;
	float lumaNorthWest = luminanceOver(colorNorthWest, emptyLuminance);
	float lumaNorthEast = luminanceOver(colorNorthEast, emptyLuminance);
	float lumaSouthWest = luminanceOver(colorSouthWest, emptyLuminance);
	float lumaSouthEast = luminanceOver(colorSouthEast, emptyLuminance);
	float lumaCenter = luminanceOver(colorCenter, emptyLuminance);
	float lumaMinimum = min(lumaCenter, min(min(lumaNorthWest, lumaNorthEast), min(lumaSouthWest, lumaSouthEast)));
	float lumaMaximum = max(lumaCenter, max(max(lumaNorthWest, lumaNorthEast), max(lumaSouthWest, lumaSouthEast)));

	vec2 direction;
	direction.x = -((lumaNorthWest + lumaNorthEast) - (lumaSouthWest + lumaSouthEast));
	direction.y = ((lumaNorthWest + lumaSouthWest) - (lumaNorthEast + lumaSouthEast));
	float directionReduce = max((lumaNorthWest + lumaNorthEast + lumaSouthWest + lumaSouthEast) * (0.25 * 0.125), 1.0 / 128.0);
	float reciprocalDirectionMinimum = 1.0 / (min(abs(direction.x), abs(direction.y)) + directionReduce);
	direction = min(vec2(8.0), max(vec2(-8.0), direction * reciprocalDirectionMinimum)) * texelSize;

	vec4 colorA = 0.5 * (texture(sourceTexture, fragmentTextureCoordinate + direction * (1.0 / 3.0 - 0.5)) + texture(sourceTexture, fragmentTextureCoordinate + direction * (2.0 / 3.0 - 0.5)));
	vec4 colorB = colorA * 0.5 + 0.25 * (texture(sourceTexture, fragmentTextureCoordinate + direction * -0.5) + texture(sourceTexture, fragmentTextureCoordinate + direction * 0.5));
	float lumaB = luminanceOver(colorB, emptyLuminance);
	vec4 color = (lumaB < lumaMinimum || lumaB > lumaMaximum) ? colorA : colorB;
	if (sharpenStrength > 0.0) {
		color.rgb = sharpen(color, fragmentTextureCoordinate);
	}
	fragmentColor = color;
}
";

/// 후처리 뒤 그리기 자리의 마지막 옮기기 셰이더. (원본 AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER, FXAA 를 끈 때 끝 화면 판을 출력 뷰포트로 선형 거르기로 옮긴다, 알파는 합성처럼 1)
const AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(texture(sourceTexture, fragmentTextureCoordinate).rgb, 1.0);
}
";

/// 알파를 나르는 마지막 옮기기 셰이더. (원본 AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER, set_alpha_output, 끝 화면 판의 미리 곱한 색과 알파를 그대로)
const AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = texture(sourceTexture, fragmentTextureCoordinate);
}
";

//==============================================================================
/// 후처리 뒤 그리기 콜백. (gl, 출력, 원본 addAfterPostProcessPass 의 (webGL2RenderingContext, output) => void)
/// - 출력은 지금 묶인 끝 화면 프레임버퍼와 그 뷰포트 [0, 0, 너비, 높이] 다. (ToonView3D 그리기 함수의 출력과 같은 꼴)
//==============================================================================
pub type AfterPostProcessCallback = Box<dyn FnOnce(&GlContext, ToonViewOutput)>;

//==============================================================================
/// 후처리 뒤 그리기 하나. (원본 #afterPostProcessPassList 의 칸)
//==============================================================================
enum AfterPostProcessPass {
	/// add_after_post_process_pass 로 넣은 콜백.
	Callback(AfterPostProcessCallback),
	/// 그리기 줄의 자리. (ToonDrawQueue::draw 가 넣고 ToonDrawQueue::end_post_process 가 그 자리에서 그린다)
	DrawQueue,
}

//==============================================================================
/// 후처리 뒤 그리기 프레임버퍼에 붙인 깊이. (원본 #afterPostProcessDepthAttachment)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterPostProcessDepth {
	/// 씬 깊이가 없다. (GL 객체를 짓지 못한 판)
	None,
	/// 씬 깊이 텍스처. (use_depth_texture, 멀티샘플이면 end 앞의 풂이 이미 채웠다)
	Texture(GlTexture),
	/// 씬 판의 깊이 렌더버퍼. (멀티샘플 없음)
	Renderbuffer(GlRenderbuffer),
	/// 멀티샘플 씬 깊이를 푼 렌더버퍼와 [너비, 높이], 형식.
	Resolved(GlRenderbuffer, [i32; 2], TextureFormat),
}

// 글레어 기본값. (set_glare 에서 빠진 칸, Kawase 2003 이 권한 감쇠 0.9 ~ 0.95 와 패스 2 ~ 3, 원본 GLARE_DEFAULT_SETTINGS)
const GLARE_DEFAULT_STREAK_COUNT: i32 = 4;
const GLARE_DEFAULT_PASS_COUNT: i32 = 3;
const GLARE_DEFAULT_ATTENUATION: f64 = 0.95;
const GLARE_DEFAULT_STRENGTH: f64 = 0.5;
/// 글레어 줄 수와 패스 수 한도. (Kawase 2003 의 2, 4, 6, 8 방향, 패스 4 면 한 줄이 4^4 = 256 텍셀)
const GLARE_MINIMUM_STREAK_COUNT: i32 = 2;
const GLARE_MAXIMUM_STREAK_COUNT: i32 = 8;
const GLARE_MINIMUM_PASS_COUNT: i32 = 1;
const GLARE_MAXIMUM_PASS_COUNT: i32 = 4;
/// 품질 단계를 따르는 항목. (처음은 모두 따른다, 설정 함수를 부르거나 생성 옵션으로 주면 그 항목은 따르지 않는다. 비트 i 가 칸 i, Hdr 은 생성 때만 읽는다, 원본 QUALITY_FOLLOWING_ITEM_LIST)
const QUALITY_FOLLOWING_ITEM_LIST: [QualityItem; 15] = [QualityItem::PostProcessMsaaSampleCount, QualityItem::Fxaa, QualityItem::AmbientOcclusion, QualityItem::AmbientOcclusionMethod, QualityItem::AmbientOcclusionResolutionScale, QualityItem::DepthRim, QualityItem::ScreenSpaceReflection, QualityItem::ScreenSpaceReflectionResolutionScale, QualityItem::ScreenSpaceReflectionStepCount, QualityItem::BloomHighPrecision, QualityItem::BloomResolutionScale, QualityItem::BloomMaximumIterationCount, QualityItem::Hdr, QualityItem::GlareStreakCount, QualityItem::GlarePassCount];
/// 블룸 시작 해상도 배율의 범위와 기본값. (BloomEffect, MultiLevelBloomEffect 의 set_resolution_scale 과 같은 범위, 기본은 반 해상도)
const BLOOM_RESOLUTION_SCALE_MINIMUM: f64 = 0.25;
const BLOOM_RESOLUTION_SCALE_MAXIMUM: f64 = 1.0;
const BLOOM_RESOLUTION_SCALE_DEFAULT: f64 = 0.5;
/// 블룸 반복 수 상한의 가장 큰 값. (0 은 제한 없음)
const BLOOM_MAXIMUM_ITERATION_COUNT_LIMIT: i32 = 16;
/// 글레어 패스마다 표본 수. (Kawase 2003 의 텍스처 단 0 ~ 3, 패스마다 걸음이 이 수의 거듭제곱으로 는다)
const GLARE_SAMPLE_COUNT: f64 = 4.0;
// 글레어 밝은 곳 뽑기. (씬을 1/4 해상도로 줄이며 2 x 2 묶음 넷마다 블룸 문턱을 걸고 평균, 블룸의 밝은 곳 판을 1/4 로 줄인 것과 같다)
// - thresholdSettings: x 문턱 시작(다단 블룸은 문턱), y 문턱 끝(다단 블룸은 무릎), z 0 이면 기본 블룸의 smoothstep, 1 이면 다단 블룸의 부드러운 무릎.
const GLARE_EXTRACT_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sceneTexture;
uniform vec2 sceneTexel;
uniform vec3 thresholdSettings;
out vec4 outputColor;
vec3 readBright(vec2 offset) {
	vec3 color = max(texture(sceneTexture, fragmentTextureCoordinate + sceneTexel * offset).rgb, vec3(0.0));
	float brightness = max(color.r, max(color.g, color.b));
	if (thresholdSettings.z < 0.5) {
		return color * smoothstep(thresholdSettings.x, thresholdSettings.y, brightness);
	}
	float knee = thresholdSettings.y;
	float soft = clamp(brightness - thresholdSettings.x + knee, 0.0, 2.0 * knee);
	soft = soft * soft / (4.0 * knee + 0.00001);
	return color * (max(soft, brightness - thresholdSettings.x) / max(brightness, 0.00001));
}
void main() {
	vec3 color = readBright(vec2(-1.0, -1.0)) + readBright(vec2(1.0, -1.0)) + readBright(vec2(-1.0, 1.0)) + readBright(vec2(1.0, 1.0));
	outputColor = vec4(color * 0.25, 0.0);
}
";
// 글레어 줄 한 패스. (Kawase 2003 Light streak: n 번째 패스는 b = 4^(n-1) 텍셀 걸음으로 표본 s = 0 ~ 3 을 읽어 무게 a^(b x s) 로 더한다, 무게는 그 합으로 나눠 넘긴다)
// - 그리는 화소에서 줄 방향의 거꾸로 읽어 밝은 점의 빛이 줄 방향으로 뻗는다. 판 밖 표본은 0 이다. (가장자리 화소가 줄로 늘어나지 않게)
const GLARE_STREAK_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
uniform vec2 sampleStep;
uniform vec4 sampleWeights;
out vec4 outputColor;
void main() {
	vec3 color = vec3(0.0);
	for (int sampleIndex = 0; sampleIndex < 4; ++sampleIndex) {
		vec2 sampleCoordinate = fragmentTextureCoordinate - sampleStep * float(sampleIndex);
		vec2 inside = step(vec2(0.0), sampleCoordinate) * step(sampleCoordinate, vec2(1.0));
		color += textureLod(sourceTexture, sampleCoordinate, 0.0).rgb * (sampleWeights[sampleIndex] * inside.x * inside.y);
	}
	outputColor = vec4(color, 0.0);
}
";
// 글레어 얹기. (1/4 해상도 줄의 합을 쌍선형으로 키워 세기(strength / 줄 수)를 곱해 블룸 판에 더하기 섞기로 얹는다)
const GLARE_ADD_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D glareTexture;
uniform float glareStrength;
out vec4 outputColor;
void main() {
	outputColor = vec4(texture(glareTexture, fragmentTextureCoordinate).rgb * glareStrength, 0.0);
}
";

//==============================================================================
/// 렌즈 글레어(별빛 줄) 설정. (원본 setGlare 의 { isEnabled, streakCount, passCount, attenuation, strength, rotation })
/// - 줄 수는 2 ~ 8, 패스 수는 1 ~ 4 의 정수로 반올림해 한도 안에 넣고, 감쇠는 0 ~ 1, 세기는 0 이상으로 자른다. 수가 아닌 칸(NaN 이나 무한)은 기본값이다.
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::GlareSettings;
///
/// let glare = GlareSettings::default();
/// assert!(!glare.is_enabled);
/// assert_eq!((glare.streak_count, glare.pass_count, glare.attenuation, glare.strength, glare.rotation), (4, 3, 0.95, 0.5, 0.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlareSettings {
	/// 켰는지. (기본 false)
	pub is_enabled: bool,
	/// 줄 수. (2 ~ 8, 기본 4, 6 이나 8 도 흔함)
	pub streak_count: i32,
	/// 줄마다 패스 수. (1 ~ 4, 기본 3)
	pub pass_count: i32,
	/// 텍셀마다 감쇠. (0 ~ 1, 기본 0.95, Kawase 는 0.9 ~ 0.95)
	pub attenuation: f64,
	/// 밝은 곳 빛 가운데 줄로 가는 몫. (기본 0.5, 1 을 넘어도 됨)
	pub strength: f64,
	/// 돌림. (라디안, 화면 오른쪽이 0, 시계 반대쪽이 +, 기본 0)
	pub rotation: f64,
}

impl Default for GlareSettings {
	//==============================================================================
	/// 기본 설정. (꺼짐, 줄 4, 패스 3, 감쇠 0.95, 세기 0.5, 돌림 0)
	//==============================================================================
	fn default() -> GlareSettings {
		GlareSettings { is_enabled: false, streak_count: GLARE_DEFAULT_STREAK_COUNT, pass_count: GLARE_DEFAULT_PASS_COUNT, attenuation: GLARE_DEFAULT_ATTENUATION, strength: GLARE_DEFAULT_STRENGTH, rotation: 0.0 }
	}
}

/// 글레어 줄 수 다듬기. (원본 readGlareStreakCount, 한도 안)
fn read_glare_streak_count(streak_count: i32) -> i32 {
	streak_count.clamp(GLARE_MINIMUM_STREAK_COUNT, GLARE_MAXIMUM_STREAK_COUNT)
}

/// 글레어 패스 수 다듬기. (원본 readGlarePassCount, 한도 안)
fn read_glare_pass_count(pass_count: i32) -> i32 {
	pass_count.clamp(GLARE_MINIMUM_PASS_COUNT, GLARE_MAXIMUM_PASS_COUNT)
}

/// 품질 따름 항목의 비트. (QUALITY_FOLLOWING_ITEM_LIST 의 칸, 없는 항목이면 0)
fn read_quality_following_bit(item: QualityItem) -> u32 {
	match QUALITY_FOLLOWING_ITEM_LIST.iter().position(|following_item| *following_item == item) {
		Some(item_index) => {
			1 << item_index
		}
		None => {
			0
		}
	}
}

/// 글레어 설정 다듬기. (원본 readGlareSettings, 수가 아닌 칸은 기본값, 줄 수와 패스 수는 정수로 반올림해 한도 안, 감쇠는 0 ~ 1, 세기는 0 이상)
fn read_glare_settings(glare: GlareSettings) -> GlareSettings {
	let read_number = |value: f64, default_value: f64| if value.is_finite() { value } else { default_value };
	// JS 의 Math.round. (반은 올림)
	let round = |value: f64| (value + 0.5).floor();
	GlareSettings {
		is_enabled: glare.is_enabled,
		streak_count: read_glare_streak_count(round(read_number(glare.streak_count as f64, GLARE_DEFAULT_STREAK_COUNT as f64)) as i32),
		pass_count: read_glare_pass_count(round(read_number(glare.pass_count as f64, GLARE_DEFAULT_PASS_COUNT as f64)) as i32),
		attenuation: read_number(glare.attenuation, GLARE_DEFAULT_ATTENUATION).clamp(0.0, 1.0),
		strength: read_number(glare.strength, GLARE_DEFAULT_STRENGTH).max(0.0),
		rotation: read_number(glare.rotation, 0.0),
	}
}

/// 글레어의 세 패스. (밝은 곳 뽑기, 줄, 얹기, 원본 #glarePasses)
struct GlarePasses {
	extract_pass: FullscreenPass,
	streak_pass: FullscreenPass,
	add_pass: FullscreenPass,
}

/// 글레어 판. (1/4 해상도 넷: 밝은 곳, 주고받는 둘, 줄 합, 원본 #glareTarget)
struct GlareTarget {
	source_render_target: RenderTarget,
	work_render_target_list: [RenderTarget; 2],
	sum_render_target: RenderTarget,
	width: i32,
	height: i32,
	use_float_color: bool,
}

/// 깊이 림 문턱의 아래 끝. (월드 길이, 0 이면 smoothstep 의 두 끝이 같아진다, 원본 DEPTH_RIM_MINIMUM_THRESHOLD)
const DEPTH_RIM_MINIMUM_THRESHOLD: f64 = 0.0001;
/// 선 번호마다의 세기 표의 너비. (선 번호 0 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID 를 128 x 128 칸에 하나씩, 화면 바깥선의 번호 색 표와 같은 자리, 원본 LINE_STRENGTH_TABLE_WIDTH)
const LINE_STRENGTH_TABLE_WIDTH: i32 = 128;
/// 깊이 림 셰이더. (원본 DEPTH_RIM_FRAGMENT_SHADER, 몸을 다 그린 씬 판에 더하기 섞기로 그리는 전체 화면 패스, set_depth_rim 머리말의 셈)
/// - 화소에서 보기 노멀이 화면에서 기운 쪽으로 폭만큼 간 자리의 깊이가 문턱보다 더 멀면 테다. 빈 곳(깊이 1)은 끝없이 먼 것으로 본다.
///   옮김은 n.xy / max(|n.xy|, FACING_LIMIT) x 폭이다. n.xy 를 그대로 곱하면 둥근 물체가 화면에서 작을수록 테가 얇아지고, 늘 길이 1 로 맞추면 정면을 보는 평평한 면에 쪽이 없는 테가 선다.
/// - 떨어진 정도는 보기 깊이의 차와, 가려진 쪽 화소의 접평면에서 잰 거리 가운데 작은 쪽이다. 접평면 거리는 비스듬히 보는 바닥이나 둥근 면처럼 이어진 면을 걸러 낸다.
///   (화면 바깥선이 가려진 실루엣을 잡는 셈과 같다, 노멀 8 비트 팔면체의 각 오차 x 두 자리 사이 거리를 두 배 빼 먼 바닥에 잔 테가 서지 않는다)
/// - 깊이는 문턱만큼 앞으로 당겨 쓰고 깊이 시험(LEQUAL)을 켠다. 선의 판에 없는 것이 앞에 있으면 테가 그려지지 않는다.
const DEPTH_RIM_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
precision highp int;
in vec2 fragmentTextureCoordinate;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform highp sampler2D lineStrengthTexture;
uniform float lineStrengthEnabled;
uniform mat4 inverseProjectionMatrix;
uniform mat3 viewRotation;
uniform vec4 projectionDepthRow;
uniform vec4 projectionRow;
uniform vec2 rimOffset;
uniform float rimThreshold;
uniform vec4 rimColor;
uniform vec2 rimLightDirection;
out vec4 fragmentColor;
const float NORMAL_ERROR = 0.033;
const float FACING_LIMIT = 0.5;
vec3 readViewPosition(ivec2 pixel, float depth, vec2 size) {
	vec2 point = (vec2(pixel) + 0.5) / size;
	vec4 position = inverseProjectionMatrix * vec4(point * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
	return position.xyz / position.w;
}
vec3 readViewNormal(vec2 encoded) {
	vec2 folded = encoded * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(viewRotation * normal);
}
void main() {
	ivec2 lastPixel = textureSize(lineTexture, 0) - 1;
	vec2 size = vec2(lastPixel + 1);
	ivec2 pixel = clamp(ivec2(fragmentTextureCoordinate * size), ivec2(0), lastPixel);
	float depth = texelFetch(depthTexture, pixel, 0).r;
	if (depth >= 1.0) {
		discard;
	}
	vec4 line = texelFetch(lineTexture, pixel, 0);
	float strength = 1.0;
	if (lineStrengthEnabled > 0.5) {
		int id = int(line.b * 255.0 + 0.5) + (int(line.a * 255.0 + 0.5) & 63) * 256;
		strength = texelFetch(lineStrengthTexture, ivec2(id % 128, id / 128), 0).r;
	}
	vec3 normal = readViewNormal(line.rg);
	vec3 position = readViewPosition(pixel, depth, size);
	vec2 side = normal.xy / max(length(normal.xy), FACING_LIMIT);
	ivec2 sidePixel = clamp(ivec2(floor(vec2(pixel) + 0.5 + side * rimOffset)), ivec2(0), lastPixel);
	float sideDepth = texelFetch(depthTexture, sidePixel, 0).r;
	float separation = 1.0e9;
	if (sideDepth < 1.0) {
		vec3 offset = position - readViewPosition(sidePixel, sideDepth, size);
		vec3 sideNormal = readViewNormal(texelFetch(lineTexture, sidePixel, 0).rg);
		separation = min(offset.z, abs(dot(offset, sideNormal)) - NORMAL_ERROR * length(offset));
	}
	float rim = smoothstep(rimThreshold, rimThreshold * 1.5, separation);
	float light = mix(1.0, smoothstep(0.0, 0.3, dot(normal.xy, rimLightDirection)), rimColor.w);
	float amount = rim * light * strength;
	if (amount <= 0.0) {
		discard;
	}
	vec4 nearPosition = vec4(position.xy, position.z + rimThreshold, 1.0);
	float nearW = dot(projectionRow, nearPosition);
	gl_FragDepth = nearW > 0.0 ? clamp(dot(projectionDepthRow, nearPosition) / nearW * 0.5 + 0.5, 0.0, 1.0) : 0.0;
	fragmentColor = vec4(rimColor.rgb * amount, 0.0);
}
";

//==============================================================================
/// 깊이 림 설정. (원본 setDepthRim, getDepthRim 의 { isEnabled, width, threshold, color, strength, lightDirectionAmount, lightDirection })
/// - 수가 아닌 칸(NaN 이나 무한)은 기본값이다. 폭과 세기는 0 이상, 문턱은 0.0001 이상, 빛 쪽 몫은 0 ~ 1 로 자른다.
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::DepthRimSettings;
///
/// let depth_rim = DepthRimSettings::default();
/// assert!(!depth_rim.is_enabled);
/// assert_eq!((depth_rim.width, depth_rim.threshold, depth_rim.color, depth_rim.strength), (2.0, 0.1, [1.0; 3], 1.0));
/// assert_eq!((depth_rim.light_direction_amount, depth_rim.light_direction), (0.0, None));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthRimSettings {
	/// 켰는지. (기본 false)
	pub is_enabled: bool,
	/// 테의 폭. (출력 픽셀, 기본 2, 0 이면 그리지 않음)
	pub width: f64,
	/// 테로 볼 깊이 차. (월드 길이, 기본 0.1)
	pub threshold: f64,
	/// 더할 색. ([r, g, b], HDR 길은 선형 색, LDR 길은 화면 색, 기본 [1, 1, 1])
	pub color: [f64; 3],
	/// 색에 곱할 세기. (0 이상, 기본 1, 0 이면 그리지 않음)
	pub strength: f64,
	/// 빛 쪽에만 테를 남기는 몫. (0 ~ 1, 기본 0 이면 둘레 모두, 1 이면 빛 쪽만)
	pub light_direction_amount: f64,
	/// 빛이 비추는 방향. ([x, y, z] 월드, LightEnvironment::set_sun_direction 과 같은 뜻, 기본 None 이면 그리는 렌더러의 해)
	pub light_direction: Option<[f64; 3]>,
}

impl Default for DepthRimSettings {
	//==============================================================================
	/// 기본 설정. (꺼짐, 폭 2, 문턱 0.1, 흰색, 세기 1, 둘레 모두, 렌더러의 해)
	//==============================================================================
	fn default() -> DepthRimSettings {
		DepthRimSettings { is_enabled: false, width: 2.0, threshold: 0.1, color: [1.0; 3], strength: 1.0, light_direction_amount: 0.0, light_direction: None }
	}
}

/// 깊이 림 설정 다듬기. (원본 readDepthRimSettings, 수가 아닌 칸은 기본값, 폭과 세기는 0 이상, 빛 쪽 몫은 0 ~ 1)
fn read_depth_rim_settings(depth_rim: &DepthRimSettings) -> DepthRimSettings {
	let default_settings = DepthRimSettings::default();
	let read_number = |value: f64, default_value: f64| if value.is_finite() { value } else { default_value };
	DepthRimSettings {
		is_enabled: depth_rim.is_enabled,
		width: read_number(depth_rim.width, default_settings.width).max(0.0),
		threshold: read_number(depth_rim.threshold, default_settings.threshold).max(DEPTH_RIM_MINIMUM_THRESHOLD),
		color: depth_rim.color,
		strength: read_number(depth_rim.strength, default_settings.strength).max(0.0),
		light_direction_amount: read_number(depth_rim.light_direction_amount, default_settings.light_direction_amount).clamp(0.0, 1.0),
		light_direction: depth_rim.light_direction,
	}
}

//==============================================================================
/// 합성 셰이더에 정의 줄 넣기. (원본 addCompositeDefines, #version 다음 줄에 정의마다 한 줄)
//==============================================================================
fn add_composite_defines(source: &str, define_list: &[&str]) -> String {
	if define_list.is_empty() {
		return source.to_string();
	}
	let line_end = source.find('\n').unwrap_or(0);
	let mut define_text = String::new();
	for define_name in define_list {
		define_text.push_str("#define ");
		define_text.push_str(define_name);
		define_text.push('\n');
	}
	format!("{}{}{}", &source[..line_end + 1], define_text, &source[line_end + 1..])
}

/// 색 표의 텍스처 유닛. (합성은 씬 0, 블룸 1, 깊이 2 를 쓴다, 원본 COLOR_LOOKUP_TEXTURE_UNIT)
const COLOR_LOOKUP_TEXTURE_UNIT: u32 = 3;
/// 색 표 크기 한도. (Adobe Cube LUT Specification 1.0 의 3D 표 N 은 2 ~ 256)
const COLOR_LOOKUP_MINIMUM_SIZE: i32 = 2;
const COLOR_LOOKUP_MAXIMUM_SIZE: i32 = 256;

//==============================================================================
/// 후처리의 톤매핑 곡선. (원본 ToneMapping, 옛 이름 ToonToneMapping 은 같은 타입, PostProcessStack::set_tone_mapping, 노출을 곱한 선형 색을 0 ~ 1 로 접는다, 그 뒤 감마나 sRGB 곡선은 그대로)
/// - Aces: ACES 근사. (Krzysztof Narkowicz 2016, 기본, 지금까지의 화면) 밝은 곳이 노랗게, 채도가 오르는 색조 이동이 있다.
/// - Neutral: Khronos PBR Neutral. (https://github.com/KhronosGroup/ToneMapping/blob/main/PBR_Neutral/README.md 명세 식) 0.08 ~ 0.8 의 바탕색을 0.04 만 빼고 그대로 내고 색조가 바뀌지 않는다.
/// - Hable: Uncharted 2 필름 곡선. (John Hable 2010, http://filmicworlds.com/blog/filmic-tonemapping-operators/ 의 A 0.15, B 0.50, C 0.10, D 0.20, E 0.02, F 0.30, 노출 배 2, 흰 점 W 기본 11.2)
/// - Reinhard: Reinhard 확장 곡선. (Reinhard 외 2002 UUCS-02-001 식 4, L(1 + L / Lwhite²) / (1 + L), 흰 점 Lwhite 기본 4, 논문은 휘도에 걸고 여기서는 채널마다 건다)
/// - Linear: 노출만 곱하고 0 ~ 1 로 자른다.
///
/// # 예제
/// 기본 곡선 읽기
/// ```rust
/// use vanilla::ToneMapping;
///
/// assert_eq!(ToneMapping::default(), ToneMapping::Aces);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ToneMapping {
	/// ACES 근사. (기본)
	#[default]
	Aces,
	/// Khronos PBR Neutral. (색조 이동 없음)
	Neutral,
	/// Uncharted 2 필름 곡선. (흰 점 기본 11.2)
	Hable,
	/// Reinhard 확장 곡선. (흰 점 기본 4)
	Reinhard,
	/// 노출 뒤 자르기.
	Linear,
}

impl ToneMapping {
	/// 곡선마다 합성 셰이더 정의. (Aces 는 정의 없음, 원본 TONE_MAPPING_DEFINE_TABLE)
	fn read_define_name(self) -> Option<&'static str> {
		match self {
			ToneMapping::Aces => None,
			ToneMapping::Neutral => Some("TOON_TONE_MAPPING_NEUTRAL"),
			ToneMapping::Hable => Some("TOON_TONE_MAPPING_HABLE"),
			ToneMapping::Reinhard => Some("TOON_TONE_MAPPING_REINHARD"),
			ToneMapping::Linear => Some("TOON_TONE_MAPPING_LINEAR"),
		}
	}

	/// 곡선마다 기본 흰 점. (Hable 은 Hable 2010 의 W, Reinhard 는 Reinhard 2002 식 4 의 Lwhite, 노출을 곱한 선형 값, 나머지는 없음, 원본 TONE_MAPPING_DEFAULT_WHITE_POINT_TABLE)
	fn read_default_white_point(self) -> Option<f64> {
		match self {
			ToneMapping::Hable => Some(11.2),
			ToneMapping::Reinhard => Some(4.0),
			_ => None,
		}
	}
}

//==============================================================================
/// 색 표. (원본 readCubeColorLookup, readStripColorLookup 의 결과 { size, data, domainMinimum, domainMaximum, title })
/// - data 는 N x N x N 칸의 [빨강, 초록, 파랑] 출력 값이고 빨강 번호가 가장 빨리, 파랑 번호가 가장 늦게 바뀐다. (.cube 표 차례)
///
/// # 예제
/// 항등 표 지어 읽기
/// ```rust
/// use vanilla::read_cube_color_lookup;
///
/// let cube_text = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
/// let color_lookup = read_cube_color_lookup(cube_text).unwrap();
/// assert_eq!((color_lookup.size, color_lookup.data.len()), (2, 24));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct ColorLookup {
	/// 한 변의 칸 수. (2 ~ 256)
	pub size: i32,
	/// 출력 값. (size x size x size x 3)
	pub data: Vec<f32>,
	/// 입력 범위의 아래 끝. (.cube DOMAIN_MIN, 기본 0)
	pub domain_minimum: [f64; 3],
	/// 입력 범위의 위 끝. (.cube DOMAIN_MAX, 기본 1)
	pub domain_maximum: [f64; 3],
	/// 제목. (.cube TITLE, 없으면 None)
	pub title: Option<String>,
}

//==============================================================================
/// 띠 그림의 화소. (원본은 Uint8Array 나 Float32Array 를 받는다)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub enum ColorLookupStripPixels<'a> {
	/// RGBA 0 ~ 255.
	Bytes(&'a [u8]),
	/// RGBA 0 ~ 1.
	Floats(&'a [f32]),
}

/// .cube 숫자 꼴인지. (명세 5.4: 10 진수, 부호, 정수부나 소수부나 둘 다, e 나 E 지수, 원본 CUBE_NUMBER_PATTERN)
fn is_cube_number(token: &str) -> bool {
	let bytes = token.as_bytes();
	let mut index = 0;
	if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
		index += 1;
	}
	let integer_start = index;
	while index < bytes.len() && bytes[index].is_ascii_digit() {
		index += 1;
	}
	let integer_count = index - integer_start;
	let mut fraction_count = 0;
	if index < bytes.len() && bytes[index] == b'.' {
		index += 1;
		let fraction_start = index;
		while index < bytes.len() && bytes[index].is_ascii_digit() {
			index += 1;
		}
		fraction_count = index - fraction_start;
	}
	if integer_count == 0 && fraction_count == 0 {
		return false;
	}
	if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
		index += 1;
		if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
			index += 1;
		}
		let exponent_start = index;
		while index < bytes.len() && bytes[index].is_ascii_digit() {
			index += 1;
		}
		if index == exponent_start {
			return false;
		}
	}
	index == bytes.len()
}

/// .cube 표의 숫자 한 낱말 읽기. (숫자 꼴이 아니면 줄 번호와 함께 Err)
/// - `token`: 읽을 낱말.
/// - `line_number`: 에러 글에 적을 줄 번호.
fn read_cube_number(token: &str, line_number: usize) -> Result<f64, String> {
	if !is_cube_number(token) {
		return Err(format!("read_cube_color_lookup: {} 줄의 '{}' 은 숫자가 아니다", line_number, token));
	}
	token.parse::<f64>().map_err(|_| format!("read_cube_color_lookup: {} 줄의 '{}' 은 숫자가 아니다", line_number, token))
}

//==============================================================================
/// .cube 글에서 색 표 읽기. (원본 readCubeColorLookup, Adobe Cube LUT Specification 1.0 의 3D 표)
/// - 명세: https://wwwimages2.adobe.com/content/dam/acom/en/products/speedgrade/cc/pdfs/cube-lut-specification-1.0.pdf
///   열쇠말 TITLE "글", DOMAIN_MIN r g b (빠지면 0 0 0), DOMAIN_MAX r g b (빠지면 1 1 1), LUT_3D_SIZE N (2 ~ 256) 이 표 앞에 한 번씩 오고,
///   표는 N x N x N 줄의 "빨강 초록 파랑" 출력 값이다. 빨강 번호가 가장 빨리, 파랑 번호가 가장 늦게 바뀐다. # 로 시작하는 줄은 주석이다.
/// - CR 이나 CR LF 줄도 받는다. 1D 표(LUT_1D_SIZE)는 받지 않고 에러로 돌려준다. 명세에 없는 열쇠말(표 앞)은 건너뛴다.
/// - 틀린 꼴은 Err 로 돌려준다: 크기가 2 ~ 256 밖, 표 줄 수가 N³ 이 아님, 숫자가 아님, 아래 끝이 위 끝보다 작지 않음, 같은 열쇠말 두 번, 표 뒤의 열쇠말.
///
/// # 인자
/// - `text`: .cube 파일 글.
///
/// # 돌려줌
/// 색 표. 틀린 꼴이면 까닭 글.
///
/// # 예제
/// 빨강과 파랑을 바꾸는 2 칸 표를 읽어 후처리에 걸 준비
/// ```rust
/// use vanilla::read_cube_color_lookup;
///
/// let cube_text = [
/// 	"TITLE \"swap red and blue\"",
/// 	"LUT_3D_SIZE 2",
/// 	"0 0 0", "0 0 1", "0 1 0", "0 1 1", "1 0 0", "1 0 1", "1 1 0", "1 1 1",
/// ].join("\n");
/// let color_lookup = read_cube_color_lookup(&cube_text).unwrap();
/// assert_eq!(color_lookup.title.as_deref(), Some("swap red and blue"));
/// assert_eq!(color_lookup.size, 2);
/// assert!(read_cube_color_lookup("LUT_3D_SIZE 1\n0 0 0\n").is_err());
/// ```
//==============================================================================
pub fn read_cube_color_lookup(text: &str) -> Result<ColorLookup, String> {
	let normalized_text = text.replace("\r\n", "\n").replace('\r', "\n");
	let mut keyword_list: Vec<String> = Vec::new();
	let mut title: Option<String> = None;
	let mut size = 0i32;
	let mut data: Option<Vec<f32>> = None;
	let mut data_count = 0usize;
	let mut domain_minimum = [0.0f64; 3];
	let mut domain_maximum = [1.0f64; 3];
	for (line_index, raw_line) in normalized_text.split('\n').enumerate() {
		let line = raw_line.trim();
		let line_number = line_index + 1;
		if line.is_empty() || line.starts_with('#') {
			continue;
		}
		let token_list: Vec<&str> = line.split(|character| character == ' ' || character == '\t').filter(|token| !token.is_empty()).collect();
		let keyword = token_list[0];
		let first_character = keyword.chars().next().unwrap_or(' ');
		if first_character.is_ascii_alphabetic() || first_character == '_' {
			if data_count > 0 {
				return Err(format!("read_cube_color_lookup: {} 줄의 열쇠말 {} 이 표 뒤에 있다", line_number, keyword));
			}
			if keyword_list.iter().any(|known_keyword| known_keyword == keyword) {
				return Err(format!("read_cube_color_lookup: 열쇠말 {} 이 두 번 있다", keyword));
			}
			keyword_list.push(keyword.to_string());
			if keyword == "TITLE" {
				let title_text = line[keyword.len()..].trim();
				let character_count = title_text.chars().count();
				title = Some(if character_count >= 2 && title_text.starts_with('"') && title_text.ends_with('"') {
					title_text.chars().skip(1).take(character_count - 2).collect()
				}
				else {
					title_text.to_string()
				});
			}
			else if keyword == "DOMAIN_MIN" || keyword == "DOMAIN_MAX" {
				if token_list.len() != 4 {
					return Err(format!("read_cube_color_lookup: {} 줄의 {} 은 숫자 셋이어야 한다", line_number, keyword));
				}
				let domain = if keyword == "DOMAIN_MIN" { &mut domain_minimum } else { &mut domain_maximum };
				for channel_index in 0..3 {
					domain[channel_index] = read_cube_number(token_list[channel_index + 1], line_number)?;
				}
			}
			else if keyword == "LUT_3D_SIZE" {
				let size_value = if token_list.len() == 2 { read_cube_number(token_list[1], line_number)? } else { f64::NAN };
				if size_value.fract() != 0.0 || !size_value.is_finite() || size_value < COLOR_LOOKUP_MINIMUM_SIZE as f64 || size_value > COLOR_LOOKUP_MAXIMUM_SIZE as f64 {
					return Err(format!("read_cube_color_lookup: LUT_3D_SIZE 는 2 ~ 256 의 정수여야 한다 ({})", line));
				}
				size = size_value as i32;
				data = Some(vec![0.0f32; (size as usize).pow(3) * 3]);
			}
			else if keyword == "LUT_1D_SIZE" {
				return Err(String::from("read_cube_color_lookup: 1D 표(LUT_1D_SIZE)는 받지 않는다"));
			}
			continue;
		}
		let Some(data) = data.as_mut() else {
			return Err(format!("read_cube_color_lookup: {} 줄의 표 앞에 LUT_3D_SIZE 가 없다", line_number));
		};
		if token_list.len() != 3 {
			return Err(format!("read_cube_color_lookup: {} 줄의 표 값은 숫자 셋이어야 한다", line_number));
		}
		if data_count >= (size as usize).pow(3) {
			return Err(format!("read_cube_color_lookup: 표 줄이 {}³ 보다 많다", size));
		}
		for channel_index in 0..3 {
			data[data_count * 3 + channel_index] = read_cube_number(token_list[channel_index], line_number)? as f32;
		}
		data_count += 1;
	}
	let Some(data) = data else {
		return Err(String::from("read_cube_color_lookup: LUT_3D_SIZE 가 없다"));
	};
	let expected_count = (size as usize).pow(3);
	if data_count != expected_count {
		return Err(format!("read_cube_color_lookup: 표 줄이 {} 이고 {}³ = {} 이어야 한다", data_count, size, expected_count));
	}
	for channel_index in 0..3 {
		if domain_minimum[channel_index] >= domain_maximum[channel_index] || domain_minimum[channel_index].is_nan() || domain_maximum[channel_index].is_nan() {
			return Err(String::from("read_cube_color_lookup: DOMAIN_MIN 이 DOMAIN_MAX 보다 작아야 한다"));
		}
	}
	Ok(ColorLookup { size, data, domain_minimum, domain_maximum, title })
}

//==============================================================================
/// 띠 그림에서 색 표 읽기. (원본 readStripColorLookup, 가로로 N 칸을 이은 너비 N x N, 높이 N 의 그림, 칸 i 가 파랑 번호 i)
/// - 칸 안에서 가로가 빨강 번호, 세로가 초록 번호다. 유니티 URP 의 Color Lookup 과 언리얼의 색 표(기본 그림 RGBTable16x1.png)가 같은 꼴이다.
/// - 초록의 방향: 언리얼의 RGBTable16x1.png 는 맨 윗줄이 초록 0 이고(`is_bottom_up` false), 유니티의 NeutralLdrLut.png(1024 x 32)는 맨 아랫줄이 초록 0 이다. (true)
/// - 그림 화소는 색 변환 없이 읽은 것이어야 한다.
/// - 너비가 높이의 제곱이 아니거나 높이가 2 보다 작으면 Err.
///
/// # 인자
/// - `width`: 그림 너비. (화소)
/// - `height`: 그림 높이. (화소, 표의 한 변 N)
/// - `pixels`: 맨 윗줄부터 RGBA 화소.
/// - `is_bottom_up`: true 면 맨 아랫줄이 초록 0.
///
/// # 돌려줌
/// 색 표. 틀린 꼴이면 까닭 글.
///
/// # 예제
/// 항등 띠 그림(4 칸)을 지어 읽기
/// ```rust
/// use vanilla::{read_strip_color_lookup, ColorLookupStripPixels};
///
/// let size = 4usize;
/// let width = size * size;
/// let mut data = vec![0u8; width * size * 4];
/// for y in 0..size {
/// 	for x in 0..width {
/// 		let offset = (y * width + x) * 4;
/// 		data[offset] = ((x % size) as f64 * 255.0 / (size - 1) as f64).round() as u8;
/// 		data[offset + 1] = (y as f64 * 255.0 / (size - 1) as f64).round() as u8;
/// 		data[offset + 2] = ((x / size) as f64 * 255.0 / (size - 1) as f64).round() as u8;
/// 		data[offset + 3] = 255;
/// 	}
/// }
/// let color_lookup = read_strip_color_lookup(width as i32, size as i32, ColorLookupStripPixels::Bytes(&data), false).unwrap();
/// assert_eq!((color_lookup.size, color_lookup.data.len()), (4, 4 * 4 * 4 * 3));
/// ```
//==============================================================================
pub fn read_strip_color_lookup(width: i32, height: i32, pixels: ColorLookupStripPixels, is_bottom_up: bool) -> Result<ColorLookup, String> {
	let size = height;
	if !(COLOR_LOOKUP_MINIMUM_SIZE..=COLOR_LOOKUP_MAXIMUM_SIZE).contains(&size) || width != size * size {
		return Err(format!("read_strip_color_lookup: 띠 그림은 높이 N(2 ~ 256), 너비 N x N 이어야 한다 ({} x {})", width, height));
	}
	let pixel_length = match pixels {
		ColorLookupStripPixels::Bytes(bytes) => bytes.len(),
		ColorLookupStripPixels::Floats(floats) => floats.len(),
	};
	if pixel_length < (width * height * 4) as usize {
		return Err(String::from("read_strip_color_lookup: 화소 자료가 너비 x 높이 x 4 보다 짧다"));
	}
	let size = size as usize;
	let width = width as usize;
	let mut data = vec![0.0f32; size * size * size * 3];
	for blue_index in 0..size {
		for green_index in 0..size {
			let row_index = if is_bottom_up { size - 1 - green_index } else { green_index };
			for red_index in 0..size {
				let pixel_offset = (row_index * width + blue_index * size + red_index) * 4;
				let data_offset = (red_index + size * green_index + size * size * blue_index) * 3;
				for channel_index in 0..3 {
					data[data_offset + channel_index] = match pixels {
						// 원본: pixels[i] * (1 / 255) 를 Float32Array 에 담는다.
						ColorLookupStripPixels::Bytes(bytes) => (bytes[pixel_offset + channel_index] as f64 * (1.0 / 255.0)) as f32,
						ColorLookupStripPixels::Floats(floats) => floats[pixel_offset + channel_index],
					};
				}
			}
		}
	}
	Ok(ColorLookup { size: size as i32, data, domain_minimum: [0.0; 3], domain_maximum: [1.0; 3], title: None })
}

//==============================================================================
/// 후처리 뒤 그리기 프레임버퍼에 붙인 것. (원본 #afterPostProcessColorTexture, #afterPostProcessDepthAttachment, 렌더 타겟이 GL 객체를 지은 번호를 함께 견준다)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
struct AfterPostProcessAttachment {
	color_texture: Option<GlTexture>,
	depth: AfterPostProcessDepth,
	finish_resource_serial: u64,
	scene_resource_serial: u64,
}

//==============================================================================
/// 후처리 뒤 그리기의 콜백을 부르는 동안 들고, 끝나면(패닉해도) 넣은 것을 비우고 출력 상태를 되돌리는 가드. (원본 drawAfterPostProcess 의 finally)
//==============================================================================
struct AfterPostProcessRestoreGuard<'a> {
	post_process: &'a PostProcessStack,
	gl: &'a GlContext,
	output_framebuffer: Option<GlFramebuffer>,
	viewport: [i32; 4],
	/// end 에 들어올 때 가위가 켜져 있었는지. (출력에 다시 건다)
	is_scissor_test_enabled: bool,
}

impl Drop for AfterPostProcessRestoreGuard<'_> {
	//==============================================================================
	/// 넣은 것을 비우고, 출력의 프레임버퍼와 뷰포트를 묶고, 깊이 시험과 섞기를 끄고, 가위를 되돌린다.
	//==============================================================================
	fn drop(&mut self) {
		self.post_process.after_post_process_pass_list.borrow_mut().clear();
		let gl = self.gl;
		let viewport = self.viewport;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, self.output_framebuffer);
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			self.post_process.restore_outer_stencil(gl);
			if self.is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
	}
}

//==============================================================================
/// 생성 옵션. (원본 생성자의 options, 기본값은 멀티샘플 없음 / 실수 판 / 깊이 16 / 깊이 텍스처 없음)
///
/// # 예제
/// 멀티샘플 넷에 깊이 24 비트 옵션
/// ```rust
/// use vanilla::PostProcessStackOptions;
///
/// let options = PostProcessStackOptions { sample_count: 4, depth_bits: 24, ..PostProcessStackOptions::default() };
/// assert!(options.use_float_color);
/// assert!(!options.use_depth_texture);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PostProcessStackOptions {
	/// 멀티샘플 표본 수. (2 밑이면 없음)
	pub sample_count: i32,
	/// 실수 판을 쓸지. (기기가 못 쓰면 false 로 짓는다)
	pub use_float_color: bool,
	/// 깊이 렌더버퍼 비트 수. (16 이나 24)
	pub depth_bits: i32,
	/// 씬 깊이를 텍스처로 남길지. (set_lit_area)
	pub use_depth_texture: bool,
	/// 씬 판에 스텐실 8 비트를 붙일지. (켜면 깊이가 24 비트가 된다, 기본 false)
	pub use_stencil: bool,
	/// 색 공간. (원본 colorSpace, 기본은 엔진의 색 공간, ToonRenderer 와 같은 값)
	pub color_space: ColorSpace,
}

impl Default for PostProcessStackOptions {
	//==============================================================================
	/// 기본 옵션. (멀티샘플 없음, 실수 판, 깊이 16, 깊이 텍스처와 스텐실 없음, 엔진의 색 공간)
	//==============================================================================
	fn default() -> PostProcessStackOptions {
		PostProcessStackOptions { sample_count: 0, use_float_color: true, depth_bits: 16, use_depth_texture: false, use_stencil: false, color_space: read_engine_color_space() }
	}
}

//==============================================================================
/// 미리 짓기 옵션. (원본 prewarm 의 options, 지금 상태로는 알 수 없는 것, 기본값은 모두 false)
///
/// # 예제
/// 후처리 뒤 그리기를 쓸 장면
/// ```rust
/// use vanilla::PostProcessStackPrewarmOptions;
///
/// let options = PostProcessStackPrewarmOptions { is_after_post_process_drawn: true, ..PostProcessStackPrewarmOptions::default() };
/// assert!(!options.is_ambient_occlusion_prepass_drawn);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PostProcessStackPrewarmOptions {
	/// 후처리 뒤 그리기(add_after_post_process_pass, ToonDrawQueue 의 is_drawn_after_post_process)를 쓸 장면인지. (지금 넣어 둔 것이 있으면 참으로 본다)
	pub is_after_post_process_drawn: bool,
	/// 모서리 어둠이나 깊이 림이나 화면 공간 반사를 바깥선 없이(get_ambient_occlusion_prepass) 셀 장면인지. (ToonDrawQueue 가 set_screen_outline 없이 그것을 켜면 쓴다)
	pub is_ambient_occlusion_prepass_drawn: bool,
	/// 금속과 거칠기 텍스처 같은 것이 있는 재질을 화면 공간 반사로 비출 장면인지. (화면 공간 반사를 켰을 때만 본다)
	pub is_screen_reflection_textured: bool,
}

/// 미리 짓기 칸 차례: 톤매핑 곡선과 색 표에 맞는 합성. (원본 칸 이름 composite)
const PREWARM_UNIT_COMPOSITE: u32 = 0;
/// FXAA. (원본 fxaa)
const PREWARM_UNIT_FXAA: u32 = 1;
/// 후처리 뒤 그리기의 옮기기. (원본 afterPostProcessCopy)
const PREWARM_UNIT_AFTER_POST_PROCESS_COPY: u32 = 2;
/// 글레어 셋. (원본 glare, 원본의 넷째 칸 bloomWideBright 는 러스트 BloomEffect 가 해상도 배율을 걸 때 지어 칸이 없다)
const PREWARM_UNIT_GLARE: u32 = 3;
/// 모서리 어둠 셋. (원본 ambientOcclusion)
const PREWARM_UNIT_AMBIENT_OCCLUSION: u32 = 5;
/// 모서리 어둠의 미리 그리기. (원본 ambientOcclusionPrepass)
const PREWARM_UNIT_AMBIENT_OCCLUSION_PREPASS: u32 = 6;
/// 캡슐 가림 패스. (원본 capsuleOcclusion, GTAO 를 켰으면 캡슐을 곱한 키우기, 껐으면 캡슐만 쓰는 패스)
const PREWARM_UNIT_CAPSULE_OCCLUSION: u32 = 7;
/// 깊이 림 패스. (원본 depthRim)
const PREWARM_UNIT_DEPTH_RIM: u32 = 8;
/// 화면 공간 반사의 두 패스. (원본 screenReflection)
const PREWARM_UNIT_SCREEN_REFLECTION: u32 = 9;
/// 재질의 텍스처를 따르는 화면 공간 반사의 패스. (원본 texturedScreenReflection)
const PREWARM_UNIT_TEXTURED_SCREEN_REFLECTION: u32 = 10;
/// 표면 아래 흐림의 두 패스. (원본 subsurfaceScattering)
const PREWARM_UNIT_SUBSURFACE_SCATTERING: u32 = 11;

//==============================================================================
/// 밝힌 자리. (가운데, 안쪽과 바깥 반지름, 보기와 투영의 역행렬)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct LitArea {
	center: [f64; 3],
	inner_radius: f64,
	outer_radius: f64,
	inverse_view_projection_matrix: Matrix4,
}

//==============================================================================
/// 후처리 묶음. (머리말 참고, 옛 이름 ToonPostProcess 는 같은 타입)
///
/// # 예제
/// 툰 장면을 실수 판에 그리고 블룸과 톤매핑으로 내기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, PostProcessStack, PostProcessStackOptions, ToonRenderer, Vector3};
///
/// fn draw_glowing_ball(gl: &vanilla::GlContext, width: i32, height: i32) -> Result<(), String> {
/// 	let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
/// 	post_process.set_exposure(1.2);
/// 	post_process.set_bloom(true, 0.8, 0.9, 1.6);
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	renderer.set_hdr_output(post_process.get_use_float_color());
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 20, std::f64::consts::PI), &Matrix4::create_identity(), "#ffd080", ToonPartOptions { glow: 2.0, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let mut camera = Camera3D::new();
/// 	camera.set_perspective(0.8, 0.1, 100.0);
/// 	camera.set_aspect_ratio(width as f64 / height as f64);
/// 	camera.look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	post_process.begin(gl, [0.02, 0.02, 0.04]);
/// 	renderer.begin_frame_with_camera(gl, &camera);
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	post_process.end(gl, None, [0, 0, width, height]);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct PostProcessStack {
	/// 씬을 그리는 렌더 타겟. (출력 크기 x 해상도 배율, 멀티샘플이면 end 앞에서 푼다, 품질 따름이 begin 에서 표본 수를 바꾸면 안에서 다시 짓는다)
	scene_render_target: RenderTarget,
	/// 기본 블룸. (품질 따름이 begin 에서 판을 다시 지으므로 RefCell)
	bloom_effect: RefCell<BloomEffect>,
	/// 단 수를 주면 쓰는 다단 블룸. (같은 까닭으로 RefCell)
	multi_level_bloom_effect: RefCell<Option<MultiLevelBloomEffect>>,
	composite_pass: FullscreenPass,
	/// 씬 판이 실수인지. (HDR 길)
	use_float_color: bool,
	/// 요청한 멀티샘플 표본 수. (실제 수는 씬 판의 get_sample_count)
	requested_sample_count: Cell<i32>,
	/// 씬 판에 스텐실을 붙이는지.
	use_stencil: bool,
	/// begin 에 들어올 때 켜져 있던 스텐실 시험의 상태. (원본 #outerStencilState, 2D 스텐실 자르기, 씬 판에 그리는 동안 끄고 출력에 낼 때 다시 건다, 꺼져 있었으면 None)
	outer_stencil_state: Cell<Option<crate::core::glstatecache::GlStencilState>>,
	/// resize 로 받은 출력 크기.
	output_width: i32,
	output_height: i32,
	resolution_scale: f64,
	exposure: f64,
	bloom_strength: f64,
	is_bloom_enabled: bool,
	/// 다단 블룸의 문턱과 무릎.
	bloom_threshold: f64,
	bloom_knee: f64,
	brightness: f64,
	/// 밝힌 자리. (깊이 텍스처가 있을 때만 쓴다)
	lit_area: Option<LitArea>,
	saturation: f64,
	contrast: f64,
	/// 밝기 1 로 맞춘 색조 곱.
	tone_color: [f64; 3],
	tone_amount: f64,
	haze_color: [f64; 3],
	haze_amount: f64,
	vignette_strength: f64,
	/// 합성 뒤 FXAA 를 거는지. (원본 #isFxaaEnabled)
	is_fxaa_enabled: Cell<bool>,
	/// FXAA 뒤 대비 적응 샤픈 세기. (0 이면 없음)
	sharpen_strength: f64,
	/// FXAA 패스. (처음 켜고 낼 때 짓는다)
	fxaa_pass: RefCell<Option<FullscreenPass>>,
	/// FXAA 가 읽는 합성 결과 판. (출력 크기 RGBA8, 깊이 없음, 처음 켜고 낼 때 짓는다)
	finish_render_target: RefCell<Option<RenderTarget>>,
	/// 모서리 어둠 설정. (원본 #ambientOcclusion)
	ambient_occlusion: Cell<AmbientOcclusionSettings>,
	/// 모서리 어둠의 셈 방식. (원본 #ambientOcclusionMethod, 기본 Standard)
	ambient_occlusion_method: Cell<AmbientOcclusionMethod>,
	/// 모서리 어둠의 세 패스. (모으기, 가로 흐림, 세로 흐림과 키우기, 처음 셀 때 짓는다)
	ambient_occlusion_passes: Option<[FullscreenPass; 3]>,
	/// 가벼운 방식의 세 패스. (원본 #lightAmbientOcclusionPasses, 모으기, 흐림, 키우기, 처음 셀 때 짓는다)
	light_ambient_occlusion_passes: Option<[FullscreenPass; 3]>,
	/// 가벼운 키우기에 캡슐 가림을 곱한 패스. (원본 #lightCapsuleOcclusionUpsamplePass, 처음 셀 때 짓는다)
	light_capsule_occlusion_upsample_pass: Option<FullscreenPass>,
	/// 모서리 어둠 판. (반 해상도 둘, 온 해상도 하나)
	ambient_occlusion_target: Option<AmbientOcclusionTarget>,
	/// 바깥선이 없는 장면의 노멀과 깊이 미리 그리기. (선은 긋지 않는다)
	ambient_occlusion_prepass: Option<ScreenOutline>,
	/// 캐릭터 캡슐 가림 설정. (원본 #capsuleOcclusion, 캡슐이 없으면 꺼짐)
	capsule_occlusion: CapsuleOcclusion,
	/// 키우기에 캡슐 가림을 곱한 패스. (원본 #capsuleOcclusionUpsamplePass, GTAO 와 캡슐을 함께 켠 프레임, 처음 셀 때 짓는다)
	capsule_occlusion_upsample_pass: Option<FullscreenPass>,
	/// 캡슐 가림만 쓰는 패스. (원본 #capsuleOcclusionPass, GTAO 를 끄고 캡슐만 켠 프레임, 처음 셀 때 짓는다)
	capsule_occlusion_pass: Option<FullscreenPass>,
	/// 품질 단계가 건 모서리 어둠 켬. (원본 #qualityAmbientOcclusion, 품질 항목 AmbientOcclusion 을 따르는 동안 캡슐 가림도 이 값을 따른다, 아직 걸지 않았으면 None)
	quality_ambient_occlusion: Cell<Option<bool>>,
	/// 모서리 어둠의 색. (원본 #ambientOcclusionColor, 선형, 기본 검정)
	ambient_occlusion_color: [f64; 3],
	/// 모서리 어둠이 바탕색으로 물드는지. (원본 #isAmbientOcclusionMultiBounce)
	is_ambient_occlusion_multi_bounce: bool,
	/// 깊이 림 설정. (원본 #depthRim)
	depth_rim: DepthRimSettings,
	/// 깊이 림 패스. (원본 #depthRimPass, 처음 그릴 때 짓는다)
	depth_rim_pass: Option<FullscreenPass>,
	/// 선 번호마다의 깊이 림 세기. (원본 #depthRimStrengthTable, 0 ~ 255, 처음 줄 때 짓는다)
	depth_rim_strength_table: Option<Vec<u8>>,
	/// 세기가 1 이 아닌 번호 수. (원본 #depthRimStrengthCount, 0 이면 표를 읽지 않는다)
	depth_rim_strength_count: usize,
	/// 표가 바뀌어 올릴지 견줘 볼 때. (원본 #isDepthRimStrengthDirty)
	is_depth_rim_strength_dirty: bool,
	/// 텍스처에 올린 표. (원본 #uploadedDepthRimStrengthWords)
	uploaded_depth_rim_strength_table: Option<Vec<u8>>,
	/// 표의 텍스처. (원본 #depthRimStrengthTexture, R8, 128 x 128)
	depth_rim_strength_texture: Option<GlTexture>,
	/// 품질 단계가 깊이 림을 그리게 하는지. (원본 #qualityDepthRim, 아직 걸지 않았으면 None)
	quality_depth_rim: Cell<Option<bool>>,
	/// 이번 프레임에 깊이 림을 그렸는지. (원본 #isDepthRimDrawn, begin 이 끈다)
	is_depth_rim_drawn: Cell<bool>,
	/// 깊이 림의 판이 없는 것을 알렸는지. (원본 #isDepthRimTargetReported)
	is_depth_rim_target_reported: Cell<bool>,
	/// 화면 공간 반사 설정. (원본 #screenReflection)
	screen_reflection: Cell<ScreenReflectionSettings>,
	/// 화면 공간 반사의 패스와 판과 선 번호마다의 반사 표. (원본 #screenReflectionEffect, 처음 쓸 때 짓는다)
	screen_reflection_effect: Option<ScreenReflectionEffect>,
	/// 품질 단계가 화면 공간 반사를 그리게 하는지. (원본 #qualityScreenReflection, 아직 걸지 않았으면 None)
	quality_screen_reflection: Cell<Option<bool>>,
	/// 이번 프레임에 화면 공간 반사를 그렸는지. (원본 #isScreenReflectionDrawn, begin 이 끈다)
	is_screen_reflection_drawn: Cell<bool>,
	/// 화면 공간 반사의 판이 없는 것을 알렸는지. (원본 #isScreenReflectionTargetReported)
	is_screen_reflection_target_reported: Cell<bool>,
	/// 표면 아래 흐림 설정. (원본 #subsurfaceScattering)
	subsurface_scattering: SubsurfaceScatteringSettings,
	/// 표면 아래 흐림의 판과 패스. (원본 #subsurfaceScatteringPass, 처음 쓸 때 짓는다)
	subsurface_scattering_pass: Option<SubsurfaceScatteringPass>,
	/// 색 공간. (원본 #colorSpace, 생성 때 정함, 톤매핑 뒤 화면 색의 곡선, Gamma 는 pow 1 / 2.2, Linear 는 sRGB 표준 곡선)
	color_space: ColorSpace,
	/// 이번 프레임의 후처리 뒤 그리기. (원본 #afterPostProcessPassList, end 가 넣은 차례로 부르고 비운다)
	after_post_process_pass_list: RefCell<Vec<AfterPostProcessPass>>,
	/// 끝 화면 판의 색과 씬 깊이를 붙인 프레임버퍼. (원본 #afterPostProcessFramebuffer, 처음 쓸 때 짓고, 붙인 것이 바뀌면 다시 짓는다)
	after_post_process_framebuffer: Cell<Option<GlFramebuffer>>,
	/// 그 프레임버퍼에 붙인 것. (원본 #afterPostProcessColorTexture, #afterPostProcessDepthAttachment)
	after_post_process_attachment: Cell<Option<AfterPostProcessAttachment>>,
	/// 멀티샘플 씬 깊이를 푸는 렌더버퍼와 [너비, 높이], 내부 포맷. (원본 #afterPostProcessDepthRenderbuffer, #afterPostProcessDepthFormat, 깊이 텍스처 없이 멀티샘플일 때만)
	after_post_process_depth_renderbuffer: Cell<Option<(GlRenderbuffer, [i32; 2], TextureFormat)>>,
	/// FXAA 를 끈 때 끝 화면 판을 출력에 옮기는 패스. (원본 #afterPostProcessCopyPass, 처음 쓸 때 짓는다)
	after_post_process_copy_pass: RefCell<Option<FullscreenPass>>,
	/// 장면의 알파를 끝까지 나르는지. (원본 #isAlphaOutputEnabled, 기본 false, 알파 1 로 마무리)
	is_alpha_output_enabled: bool,
	/// 알파를 나를 때 begin 이 비우는 바탕의 알파. (0 ~ 1, 원본 #backgroundAlpha)
	background_alpha: f64,
	/// 알파를 나르는 FXAA 패스. (원본 #fxaaAlphaPass, 처음 쓸 때 짓는다)
	fxaa_alpha_pass: RefCell<Option<FullscreenPass>>,
	/// 알파를 나르는 옮기기 패스. (원본 #afterPostProcessCopyAlphaPass, 처음 쓸 때 짓는다)
	after_post_process_copy_alpha_pass: RefCell<Option<FullscreenPass>>,
	/// 기본(Aces, 색 표 없음) 밖의 합성 프로그램. (원본 #compositePassTable, 정의 묶음 이름 → 패스, 처음 쓸 때 짓는다)
	composite_pass_table: RefCell<HashMap<String, FullscreenPass>>,
	/// 톤매핑 곡선. (원본 #toneMapping)
	tone_mapping: ToneMapping,
	/// Hable, Reinhard 의 흰 점. (노출을 곱한 선형 값, 원본 #whitePoint)
	white_point: f64,
	/// 색 표 3D 텍스처. (None 이면 없음, 원본 #colorLookupTexture)
	color_lookup_texture: Option<GlTexture>,
	/// 색 표 섞는 세기. (0 ~ 1)
	color_lookup_strength: f64,
	/// 색 표 입력 범위를 0 ~ 1 로 옮기는 곱. (1 / (위 끝 - 아래 끝))
	color_lookup_scale: [f64; 3],
	/// 색 표 입력 범위를 0 ~ 1 로 옮기는 더함. (-아래 끝 / (위 끝 - 아래 끝))
	color_lookup_offset: [f64; 3],
	/// 기본 블룸의 문턱 시작과 끝. (글레어도 쓴다, 원본 #bloomThresholdStart, #bloomThresholdEnd)
	bloom_threshold_start: f64,
	bloom_threshold_end: f64,
	/// 글레어 설정. (원본 #glare)
	glare: Cell<GlareSettings>,
	/// 글레어의 세 패스. (처음 그릴 때 짓는다, 원본 #glarePasses)
	glare_passes: RefCell<Option<GlarePasses>>,
	/// 글레어 판. (1/4 해상도, 원본 #glareTarget)
	glare_target: RefCell<Option<GlareTarget>>,
	/// 품질 단계를 따르는 항목. (QUALITY_FOLLOWING_ITEM_LIST 의 비트, 원본 #qualityFollowingItemSet)
	quality_following_mask: Cell<u32>,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 다음 begin 에서 다시 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	/// 블룸 시작 해상도 배율. (0.25 ~ 1, 기본 0.5)
	bloom_resolution_scale: Cell<f64>,
	/// 블룸 반복 수 상한. (0 이면 제한 없음)
	bloom_maximum_iteration_count: Cell<i32>,
	/// 기본 블룸의 흐림 쌍 반복 수. (상한을 걸기 전 값)
	bloom_iteration_count: u32,
	/// set_bloom_levels 로 받은 다단 블룸 단 수. (상한을 걸기 전 값, 0 이면 기본 블룸)
	bloom_level_count: usize,
	/// 씬 판을 푼 뒤 멀티샘플 판을 버리는지. (기본 false)
	is_multisample_discarded_after_resolve: bool,
	/// 이번 프레임의 후처리 앞 그리기. (원본 #beforePostProcessPassList, end 가 넣은 차례로 부르고 비운다)
	before_post_process_pass_list: RefCell<Vec<AfterPostProcessCallback>>,
}

//==============================================================================
/// 모서리 어둠 설정. (원본 getAmbientOcclusion 의 { isEnabled, intensity, radius, resolutionScale, directLightingStrength })
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::AmbientOcclusionSettings;
///
/// let ambient_occlusion = AmbientOcclusionSettings::default();
/// assert!(!ambient_occlusion.is_enabled);
/// assert_eq!((ambient_occlusion.intensity, ambient_occlusion.radius, ambient_occlusion.resolution_scale, ambient_occlusion.direct_lighting_strength), (0.5, 0.5, 0.5, 0.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientOcclusionSettings {
	/// 켰는지.
	pub is_enabled: bool,
	/// 세기. (0 ~ 1, 0 이면 어둡히지 않는다)
	pub intensity: f64,
	/// 가리는 것을 찾는 반지름. (월드 길이)
	pub radius: f64,
	/// 셈하는 판의 해상도 배율. (0.25 ~ 1, 선의 판 크기에 곱한다)
	pub resolution_scale: f64,
	/// 직접 빛에 미치는 몫. (0 ~ 1, URP 의 Direct Lighting Strength)
	pub direct_lighting_strength: f64,
}

impl Default for AmbientOcclusionSettings {
	//==============================================================================
	/// 기본값. (꺼짐, 세기 0.5, 반지름 0.5, 반 해상도, 직접 빛 몫 0)
	//==============================================================================
	fn default() -> Self {
		AmbientOcclusionSettings { is_enabled: false, intensity: 0.5, radius: 0.5, resolution_scale: 0.5, direct_lighting_strength: 0.0 }
	}
}

//==============================================================================
/// 캐릭터 캡슐 가림의 캡슐 하나. (원본 setCapsuleOcclusion 의 capsules 원소 { start, end, radius }, 월드 자리)
///
/// # 예제
/// 오른 다리 캡슐
/// ```rust
/// use vanilla::OcclusionCapsule;
///
/// let capsule = OcclusionCapsule { start: [0.15, 0.1, 0.0], end: [0.15, 0.8, 0.0], radius: 0.12 };
/// assert_eq!(capsule.radius, 0.12);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OcclusionCapsule {
	/// 선분 시작. ([x, y, z] 월드)
	pub start: [f64; 3],
	/// 선분 끝. ([x, y, z] 월드)
	pub end: [f64; 3],
	/// 반지름. (월드 길이, 0 이상으로 자름)
	pub radius: f64,
}

//==============================================================================
/// 캐릭터 캡슐 가림 설정. (원본 setCapsuleOcclusion, getCapsuleOcclusion 의 { capsules, strength, maximumDistance })
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::CapsuleOcclusion;
///
/// let capsule_occlusion = CapsuleOcclusion::default();
/// assert!(capsule_occlusion.capsules.is_empty());
/// assert_eq!((capsule_occlusion.strength, capsule_occlusion.maximum_distance), (1.0, None));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct CapsuleOcclusion {
	/// 캡슐 목록. (월드, 8 개까지, 넘는 것은 버린다, 비었으면 꺼짐)
	pub capsules: Vec<OcclusionCapsule>,
	/// 세기. (0 ~ 1 로 자름, 기본 1)
	pub strength: f64,
	/// 가림이 닿는 최대 거리. (월드 길이, 0.0001 이상, None 이면 캡슐마다 반지름 x 4)
	pub maximum_distance: Option<f64>,
}

impl Default for CapsuleOcclusion {
	//==============================================================================
	/// 기본값. (캡슐 없음, 세기 1, 최대 거리는 반지름 x 4)
	//==============================================================================
	fn default() -> Self {
		CapsuleOcclusion { capsules: Vec::new(), strength: 1.0, maximum_distance: None }
	}
}

//==============================================================================
/// 모서리 어둠 판. (원본 #ambientOcclusionTarget)
//==============================================================================
struct AmbientOcclusionTarget {
	occlusion_texture: GlTexture,
	occlusion_framebuffer: GlFramebuffer,
	blur_texture: GlTexture,
	blur_framebuffer: GlFramebuffer,
	result_texture: GlTexture,
	result_framebuffer: GlFramebuffer,
	width: i32,
	height: i32,
	cell_width: i32,
	cell_height: i32,
}

/// 밝기의 무게. (Rec. 709)
const LUMINANCE_WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];

impl PostProcessStack {
	//==============================================================================
	/// 생성. (화면 픽셀 크기, 기본 옵션)
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 새 툰 HDR 마무리. 씬 렌더 타겟, 블룸, 합성 셰이더를 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext, width: i32, height: i32) -> Result<PostProcessStack, String> {
		PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions::default())
	}

	//==============================================================================
	/// 옵션을 주어 생성. (원본 new PostProcessStack(gl, 너비, 높이, options))
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	/// - `options`: 생성 옵션. (멀티샘플 표본 수, 실수 판, 깊이 비트 16 이나 24, 깊이 텍스처, 색 공간)
	///
	/// # 돌려줌
	/// 새 툰 HDR 마무리. 씬 렌더 타겟, 블룸, 합성 셰이더를 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn new_with_options(gl: &GlContext, width: i32, height: i32, options: PostProcessStackOptions) -> Result<PostProcessStack, String> {
		// 품질 따름. (생성 옵션으로 표본 수를 0 아닌 값으로 주거나 use_float_color 를 false 로 주면 그 항목은 따르지 않는다)
		let mut quality_following_mask = (1u32 << QUALITY_FOLLOWING_ITEM_LIST.len()) - 1;
		if options.sample_count != 0 {
			quality_following_mask &= !read_quality_following_bit(QualityItem::PostProcessMsaaSampleCount);
		}
		if !options.use_float_color {
			quality_following_mask &= !read_quality_following_bit(QualityItem::Hdr);
		}
		let quality_snapshot = crate::core::engine::read_global_quality_snapshot();
		let mut is_float_color_requested = options.use_float_color;
		let mut requested_sample_count = options.sample_count.max(0);
		if let Some((_, quality_values)) = quality_snapshot.as_ref() {
			if quality_following_mask & read_quality_following_bit(QualityItem::Hdr) != 0 {
				is_float_color_requested = quality_values.hdr;
			}
			if quality_following_mask & read_quality_following_bit(QualityItem::PostProcessMsaaSampleCount) != 0 {
				requested_sample_count = quality_values.post_process_msaa_sample_count.max(0);
			}
		}
		let use_float_color = is_float_color_requested && PostProcessStack::is_float_color_supported(gl);
		let depth_bits = if options.depth_bits == 24 {
			24
		}
		else {
			16
		};
		let scene_options = RenderTargetOptions { color_attachment_count: 1, use_float_color, use_depth_texture: options.use_depth_texture, sample_count: requested_sample_count, depth_bits, use_stencil: options.use_stencil };
		let scene_render_target = RenderTarget::new(gl, width.max(1), height.max(1), true, Some(scene_options))?;
		reachableprogram::note_once(("PostProcessStack", options.color_space), |programs| PostProcessStack::note_reachable_programs(programs, options.color_space));
		let mut bloom_effect = BloomEffect::new(gl)?;
		bloom_effect.resize(gl, width.max(1), height.max(1))?;
		bloom_effect.set_threshold(0.9, 1.6);
		let bloom_iteration_count = bloom_effect.get_iteration_count();
		let composite_pass = FullscreenPass::new(gl, &add_color_space_define(COMPOSITE_FRAGMENT_SHADER, options.color_space))?;
		let post_process = PostProcessStack {
			scene_render_target,
			bloom_effect: RefCell::new(bloom_effect),
			multi_level_bloom_effect: RefCell::new(None),
			composite_pass,
			use_float_color,
			requested_sample_count: Cell::new(requested_sample_count),
			use_stencil: options.use_stencil,
			outer_stencil_state: Cell::new(None),
			output_width: width.max(1),
			output_height: height.max(1),
			resolution_scale: 1.0,
			exposure: 1.0,
			bloom_strength: 0.6,
			is_bloom_enabled: true,
			bloom_threshold: 1.0,
			bloom_knee: 0.25,
			brightness: 1.0,
			lit_area: None,
			saturation: 1.0,
			contrast: 1.0,
			tone_color: [1.0; 3],
			tone_amount: 0.0,
			haze_color: [0.0; 3],
			haze_amount: 0.0,
			vignette_strength: 0.0,
			is_fxaa_enabled: Cell::new(false),
			sharpen_strength: 0.0,
			fxaa_pass: RefCell::new(None),
			finish_render_target: RefCell::new(None),
			ambient_occlusion: Cell::new(AmbientOcclusionSettings::default()),
			ambient_occlusion_method: Cell::new(AmbientOcclusionMethod::Standard),
			ambient_occlusion_passes: None,
			light_ambient_occlusion_passes: None,
			light_capsule_occlusion_upsample_pass: None,
			ambient_occlusion_target: None,
			ambient_occlusion_prepass: None,
			capsule_occlusion: CapsuleOcclusion::default(),
			capsule_occlusion_upsample_pass: None,
			capsule_occlusion_pass: None,
			quality_ambient_occlusion: Cell::new(None),
			ambient_occlusion_color: [0.0; 3],
			is_ambient_occlusion_multi_bounce: false,
			depth_rim: DepthRimSettings::default(),
			depth_rim_pass: None,
			depth_rim_strength_table: None,
			depth_rim_strength_count: 0,
			is_depth_rim_strength_dirty: false,
			uploaded_depth_rim_strength_table: None,
			depth_rim_strength_texture: None,
			quality_depth_rim: Cell::new(None),
			is_depth_rim_drawn: Cell::new(false),
			is_depth_rim_target_reported: Cell::new(false),
			screen_reflection: Cell::new(ScreenReflectionSettings::default()),
			screen_reflection_effect: None,
			quality_screen_reflection: Cell::new(None),
			is_screen_reflection_drawn: Cell::new(false),
			is_screen_reflection_target_reported: Cell::new(false),
			subsurface_scattering: SubsurfaceScatteringSettings::default(),
			subsurface_scattering_pass: None,
			color_space: options.color_space,
			after_post_process_pass_list: RefCell::new(Vec::new()),
			after_post_process_framebuffer: Cell::new(None),
			after_post_process_attachment: Cell::new(None),
			after_post_process_depth_renderbuffer: Cell::new(None),
			after_post_process_copy_pass: RefCell::new(None),
			is_alpha_output_enabled: false,
			background_alpha: 0.0,
			fxaa_alpha_pass: RefCell::new(None),
			after_post_process_copy_alpha_pass: RefCell::new(None),
			composite_pass_table: RefCell::new(HashMap::new()),
			tone_mapping: ToneMapping::Aces,
			white_point: 0.0,
			color_lookup_texture: None,
			color_lookup_strength: 1.0,
			color_lookup_scale: [1.0; 3],
			color_lookup_offset: [0.0; 3],
			bloom_threshold_start: 0.9,
			bloom_threshold_end: 1.6,
			glare: Cell::new(GlareSettings::default()),
			glare_passes: RefCell::new(None),
			glare_target: RefCell::new(None),
			quality_following_mask: Cell::new(quality_following_mask),
			applied_quality_change_serial: Cell::new(None),
			bloom_resolution_scale: Cell::new(BLOOM_RESOLUTION_SCALE_DEFAULT),
			bloom_maximum_iteration_count: Cell::new(0),
			bloom_iteration_count,
			bloom_level_count: 0,
			is_multisample_discarded_after_resolve: false,
			before_post_process_pass_list: RefCell::new(Vec::new()),
		};
		if let Some((change_serial, quality_values)) = quality_snapshot.as_ref() {
			post_process.applied_quality_change_serial.set(Some(*change_serial));
			post_process.apply_quality_values(gl, quality_values)?;
		}
		Ok(post_process)
	}

	//==============================================================================
	/// 끈 품질이어도 켜질 수 있는 것을 몸을 그리는 렌더러에 알리기. (셰이더 적기를 켰을 때만, 그리기 줄과 모서리 어둠의 셈이 프레임마다 부른다)
	/// - 모서리 어둠을 받는 몸과 화면 공간 반사가 바꿀 몫을 적는 몸은 변형이 따로다. 렌더러는 지금 프레임에 받은 것만 안다.
	//==============================================================================
	pub(crate) fn mark_reachable_features(&self) {
		if !reachableprogram::is_recording() {
			return;
		}
		if self.is_quality_following(QualityItem::AmbientOcclusion) || self.ambient_occlusion.get().is_enabled || !self.capsule_occlusion.capsules.is_empty() {
			reachableprogram::mark_reachable_feature(ReachableFeature::AmbientOcclusion);
			if is_ambient_occlusion_color_used(self.get_ambient_occlusion_color(), self.is_ambient_occlusion_multi_bounce()) {
				reachableprogram::mark_reachable_feature(ReachableFeature::AmbientOcclusionColor);
			}
		}
		if self.is_screen_reflection_enabled() || (self.is_quality_following(QualityItem::ScreenSpaceReflection) && self.screen_reflection.get().is_enabled) {
			reachableprogram::mark_reachable_feature(ReachableFeature::ScreenReflection);
		}
	}

	//==============================================================================
	/// 품질 항목이 켜고 바꾸는 패스를 셰이더 적기에 알리기. (follow_quality_settings 가 거는 것마다, 후처리를 지은 게임에서만)
	/// - FXAA 를 끄면 후처리 뒤 그리기가 옮기기 패스를 쓴다. (둘 다 알파를 나르는 꼴이 따로다)
	/// - 모서리 어둠은 켬과 셈 방식을, 화면 공간 반사는 켬과 해상도 배율을 품질이 정한다. 모두 미리 그리기(ScreenOutline)가 있어야 그린다.
	/// - 합성의 갈래(톤매핑, 색 표, 알파)와 다단 블룸, 표면 아래 흐림은 게임이 고르는 것이라 쓸 때 적힌다.
	//==============================================================================
	fn note_reachable_programs(programs: &ReachablePrograms, color_space: ColorSpace) {
		let capsule_upsample = read_capsule_upsample_fragment_shader();
		let light_capsule_upsample = read_light_capsule_upsample_fragment_shader();
		for (name, fragment_shader) in [
			("fxaa", FXAA_FRAGMENT_SHADER),
			("fxaa alpha", FXAA_ALPHA_FRAGMENT_SHADER),
			("after copy", AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER),
			("after copy alpha", AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER),
			("glare extract", GLARE_EXTRACT_FRAGMENT_SHADER),
			("glare streak", GLARE_STREAK_FRAGMENT_SHADER),
			("glare add", GLARE_ADD_FRAGMENT_SHADER),
			("depth rim", DEPTH_RIM_FRAGMENT_SHADER),
			("ambient occlusion", AMBIENT_OCCLUSION_FRAGMENT_SHADER),
			("ambient occlusion blur", AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER),
			("ambient occlusion upsample", AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER),
			("light ambient occlusion", AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER),
			("light ambient occlusion blur", AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER),
			("light ambient occlusion upsample", AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER),
			("capsule occlusion", AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER),
			("capsule occlusion upsample", &capsule_upsample),
			("light capsule occlusion upsample", &light_capsule_upsample),
		] {
			programs.add_fullscreen(&format!("PostProcessStack/{}", name), fragment_shader);
		}
		ScreenReflectionEffect::note_reachable_programs(programs);
		ScreenOutline::note_reachable_programs(programs, color_space);
	}

	//==============================================================================
	/// 실수 컬러 판을 그릴 수 있는지. (웹은 EXT_color_buffer_float 나 EXT_color_buffer_half_float 가 있어야, 1 x 1 RGBA16F 를 붙인 프레임버퍼가 완성되는지)
	///
	/// # 인자
	/// - `gl`: 알아볼 컨텍스트.
	///
	/// # 돌려줌
	/// RGBA16F 판에 그릴 수 있으면 true.
	//==============================================================================
	pub fn is_float_color_supported(gl: &GlContext) -> bool {
		gl.read_format_support(TextureFormat::Rgba16Float).is_render_target
	}

	//==============================================================================
	/// 씬 판의 너비. (출력 너비 x 해상도 배율, 1 이상)
	//==============================================================================
	fn read_scene_width(&self) -> i32 {
		((self.output_width as f64 * self.resolution_scale).round() as i32).max(1)
	}

	//==============================================================================
	/// 씬 판의 높이. (출력 높이 x 해상도 배율, 1 이상)
	//==============================================================================
	fn read_scene_height(&self) -> i32 {
		((self.output_height as f64 * self.resolution_scale).round() as i32).max(1)
	}

	//==============================================================================
	/// 크기 바꾸기. (출력 크기, 씬 판은 해상도 배율을 곱함, 같으면 그대로)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 판을 맞췄으면 Ok. 다시 짓다 GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn resize(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		self.output_width = width.max(1);
		self.output_height = height.max(1);
		let scene_width = self.read_scene_width();
		let scene_height = self.read_scene_height();
		if self.scene_render_target.get_width() == scene_width && self.scene_render_target.get_height() == scene_height {
			return Ok(());
		}
		self.scene_render_target.resize(gl, scene_width, scene_height)?;
		self.bloom_effect.get_mut().resize(gl, scene_width, scene_height)?;
		if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.get_mut().as_mut() {
			multi_level_bloom_effect.resize(gl, scene_width, scene_height)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 해상도 배율 설정. (씬 판 = 출력 크기 x 배율, 0.05 ~ 4, 기본 1)
	/// - 품질 항목 RenderScale 은 여기에 곱하지 않는다. RenderScale 은 카메라 그림 판 하나에 한 번만 걸리고(유니티 URP 와 같다), ToonView3D 안에서 쓰면
	///   뷰가 이미 RenderScale 로 줄인 판(screen_rect, ToonViewOutput)에 이 후처리를 맞추므로 다시 곱하면 두 번 준다. 이 배율은 게임이 후처리에만 따로 고르는 값이다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution_scale`: 씬 판의 배율. (0.05 ~ 4)
	///
	/// # 돌려줌
	/// 판을 맞췄으면 Ok. 다시 짓다 GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn set_resolution_scale(&mut self, gl: &GlContext, resolution_scale: f64) -> Result<(), String> {
		self.resolution_scale = resolution_scale.clamp(0.05, 4.0);
		self.resize(gl, self.output_width, self.output_height)
	}

	//==============================================================================
	/// 해상도 배율 반환.
	///
	/// # 돌려줌
	/// 씬 판의 배율.
	//==============================================================================
	pub fn get_resolution_scale(&self) -> f64 {
		self.resolution_scale
	}

	//==============================================================================
	/// 멀티샘플 표본 수 설정. (2 밑이면 없음, 바뀌면 씬 판을 다시 짓는다)
	/// - 부르면 품질 항목 PostProcessMsaaSampleCount 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `sample_count`: 멀티샘플 표본 수. (2 밑이면 멀티샘플 없음)
	///
	/// # 돌려줌
	/// 같은 수거나 씬 판을 다시 지었으면 Ok. 새 판을 못 지으면 Err(GL 의 오류 글, 앞의 판은 그대로 둔다).
	//==============================================================================
	pub fn set_sample_count(&mut self, gl: &GlContext, sample_count: i32) -> Result<(), String> {
		self.clear_quality_following(QualityItem::PostProcessMsaaSampleCount);
		self.apply_sample_count(gl, sample_count)
	}

	//==============================================================================
	/// 멀티샘플 표본 수 걸기. (따름을 건드리지 않는다, set_sample_count 와 품질 따름이 같이 쓴다, 같으면 그대로)
	/// - 씬 판은 지금 크기와 옵션으로 안에서 다시 짓는다. (새 판을 먼저 짓고 못 지으면 앞의 판과 요청 수를 그대로 둔다)
	//==============================================================================
	fn apply_sample_count(&self, gl: &GlContext, sample_count: i32) -> Result<(), String> {
		let safe_sample_count = sample_count.max(0);
		if safe_sample_count == self.requested_sample_count.get() {
			return Ok(());
		}
		self.scene_render_target.rebuild_with_sample_count(gl, self.read_scene_width(), self.read_scene_height(), safe_sample_count)?;
		self.requested_sample_count.set(safe_sample_count);
		Ok(())
	}

	//==============================================================================
	/// 실제로 쓰는 멀티샘플 표본 수 반환. (0 이면 없음)
	///
	/// # 돌려줌
	/// 씬 판이 실제로 쓰는 표본 수. (기기가 받는 수로 맞춘 것, 0 이면 없음)
	//==============================================================================
	pub fn get_sample_count(&self) -> i32 {
		self.scene_render_target.get_sample_count()
	}

	//==============================================================================
	/// 씬 판이 실수인지 반환. (false 면 LDR 길)
	///
	/// # 돌려줌
	/// 씬 판이 실수면 true. (ToonRenderer::set_hdr_output 에 그대로 넘긴다)
	//==============================================================================
	pub fn get_use_float_color(&self) -> bool {
		self.use_float_color
	}

	//==============================================================================
	/// 씬 그리기 시작. (씬 렌더 타겟을 묶고 바탕 색과 깊이로 비운다, HDR 길은 선형 색, LDR 길은 화면 색)
	/// - 품질 단계를 따르는 항목은 여기서 건다. (바뀜 차례 번호가 달라졌을 때만, 표본 수가 바뀌면 씬 판을 다시 짓는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `clear_color`: [r, g, b] 바탕 색. (HDR 길은 선형 색, LDR 길은 화면 색, set_alpha_output 을 켰으면 바탕 알파를 곱해 비운다)
	//==============================================================================
	pub fn begin(&self, gl: &GlContext, clear_color: [f64; 3]) {
		self.follow_quality_settings(gl);
		self.is_depth_rim_drawn.set(false);
		self.is_screen_reflection_drawn.set(false);
		self.scene_render_target.bind(gl);
		unsafe {
			crate::core::glstatecache::viewport(gl, 0, 0, self.scene_render_target.get_width(), self.scene_render_target.get_height());
			crate::core::glstatecache::depth_mask(gl, true);
			if self.is_alpha_output_enabled {
				let background_alpha = self.background_alpha;
				crate::core::glstatecache::clear_color(gl, (clear_color[0] * background_alpha) as f32, (clear_color[1] * background_alpha) as f32, (clear_color[2] * background_alpha) as f32, background_alpha as f32);
			}
			else {
				crate::core::glstatecache::clear_color(gl, (clear_color[0]) as f32, (clear_color[1]) as f32, (clear_color[2]) as f32, 1.0);
			}
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			if self.use_stencil {
				let outer_stencil_state = if crate::core::glstatecache::is_enabled(gl, glow::STENCIL_TEST) { Some(crate::core::glstatecache::read_stencil_state(gl)) } else { None };
				self.scene_render_target.clear_stencil(gl);
				// 씬 판의 스텐실은 장면의 것이다. (2D 스텐실 자르기의 시험이 씬 판에 걸리지 않게 끄고 end 가 다시 켠다)
				self.outer_stencil_state.set(outer_stencil_state);
				if outer_stencil_state.is_some() {
					crate::core::glstatecache::disable(gl, glow::STENCIL_TEST);
				}
			}
		}
	}

	//==============================================================================
	/// 바깥 스텐실 시험 다시 걸기. (원본 restoreOuterStencil, begin 이 끈 2D 스텐실 자르기, 켜져 있지 않았으면 아무것도 하지 않는다)
	//==============================================================================
	fn restore_outer_stencil(&self, gl: &GlContext) {
		if let Some(outer_stencil_state) = self.outer_stencil_state.get() {
			unsafe {
				crate::core::glstatecache::enable(gl, glow::STENCIL_TEST);
				crate::core::glstatecache::apply_stencil_state(gl, &outer_stencil_state);
			}
		}
	}

	//==============================================================================
	/// 씬 판에 스텐실이 있는지 반환.
	///
	/// # 돌려줌
	/// 생성 옵션 use_stencil 을 켰으면 true.
	///
	/// # 예제
	/// 스텐실을 쓰는 장면의 후처리
	/// ```rust,no_run
	/// use vanilla::{PostProcessStack, PostProcessStackOptions};
	///
	/// fn create_stencil_stack(gl: &vanilla::GlContext) -> Result<PostProcessStack, String> {
	/// 	let post_process = PostProcessStack::new_with_options(gl, 320, 180, PostProcessStackOptions { use_stencil: true, ..PostProcessStackOptions::default() })?;
	/// 	assert!(post_process.get_use_stencil());
	/// 	Ok(post_process)
	/// }
	/// ```
	//==============================================================================
	pub fn get_use_stencil(&self) -> bool {
		self.use_stencil
	}

	//==============================================================================
	/// 마무리. (멀티샘플이면 풂 → 블룸 → 톤매핑해 낼 프레임버퍼에, viewport 는 [x, y, 너비, 높이])
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `output_framebuffer`: 낼 프레임버퍼. (None 이면 화면)
	/// - `viewport`: [x, y, 너비, 높이] 낼 자리. (드로잉 버퍼 픽셀, 왼쪽 아래가 원점)
	//==============================================================================
	pub fn end(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4]) {
		self.end_with_draw_queue_pass(gl, output_framebuffer, viewport, None);
	}

	//==============================================================================
	/// 마무리하며 그리기 줄의 자리 채우기. (end 의 몸통, ToonDrawQueue::end_post_process 가 그리기 줄의 후처리 뒤 그리기를 넘긴다)
	/// - draw_queue_pass 가 None 이면 그리기 줄이 넣은 자리는 그리지 않고 알린다. (그 줄의 end_post_process 없이 end 로 마친 것)
	//==============================================================================
	pub(crate) fn end_with_draw_queue_pass(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4], draw_queue_pass: Option<&mut dyn FnMut(&GlContext, ToonViewOutput)>) {
		if !self.before_post_process_pass_list.borrow().is_empty() {
			self.draw_before_post_process(gl);
		}
		if !self.is_depth_rim_drawn.get() && self.is_depth_rim_enabled() {
			self.warn_missing_depth_rim_target();
		}
		if !self.is_screen_reflection_drawn.get() && self.is_screen_reflection_enabled() && self.get_screen_reflection_line_count() > 0 {
			self.warn_missing_screen_reflection_target();
		}
		crate::core::frameprofiler::begin_gpu_scope(gl, "postProcess");
		self.scene_render_target.resolve(gl);
		self.restore_outer_stencil(gl);
		let scene_texture = self.scene_render_target.get_color_texture(0);
		let mut bloom_texture = scene_texture;
		if self.is_bloom_enabled {
			let bloom_effect = self.bloom_effect.borrow();
			let multi_level_bloom_effect = self.multi_level_bloom_effect.borrow();
			if let Some(multi_level_bloom_effect) = multi_level_bloom_effect.as_ref() {
				multi_level_bloom_effect.render(gl, scene_texture);
				bloom_texture = multi_level_bloom_effect.get_result_texture();
			}
			else {
				bloom_effect.render(gl, scene_texture);
				bloom_texture = bloom_effect.get_result_texture();
			}
			if self.is_glare_drawn() {
				let bloom_render_target = match multi_level_bloom_effect.as_ref() {
					Some(multi_level_bloom_effect) => multi_level_bloom_effect.get_result_render_target(),
					None => Some(bloom_effect.get_ping_render_target()),
				};
				if let Some(bloom_render_target) = bloom_render_target {
					self.draw_glare(gl, scene_texture, bloom_render_target);
				}
			}
		}
		// 후처리 뒤 그리기가 있으면 합성을 씬 판 크기의 끝 화면 판에 그리고, 그 위에 그린 뒤 마지막 패스(FXAA 나 옮기기)가 출력 크기로 키워 쓴다.
		// (유니티 URP 의 UberPost → AfterRenderingPostProcessing → FinalPost 차례) 가위는 출력의 것이라 판에는 걸지 않는다. (판이나 패스를 짓지 못하면 넣은 것을 버리고 알린다)
		let has_after_post_process_pass = !self.after_post_process_pass_list.borrow().is_empty();
		let is_after_post_process_drawn = has_after_post_process_pass && self.read_finish_render_target(gl, self.scene_render_target.get_width(), self.scene_render_target.get_height());
		if has_after_post_process_pass && !is_after_post_process_drawn {
			eprintln!("[PostProcessStack] 후처리 뒤 그리기 판을 짓지 못해 넣은 것을 그리지 않았다.");
			self.after_post_process_pass_list.borrow_mut().clear();
		}
		let is_scissor_test_enabled = is_after_post_process_drawn && unsafe { crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST) };
		// FXAA 를 켜면 합성을 출력 크기의 판에 그리고, FXAA 패스가 그 판을 읽어 출력에 쓴다. (판이나 패스를 짓지 못하면 출력에 바로 낸다)
		let is_fxaa_enabled = !is_after_post_process_drawn && self.is_fxaa_enabled.get() && self.read_finish_render_target(gl, viewport[2], viewport[3]);
		if is_after_post_process_drawn {
			unsafe {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			if let Some(finish_render_target) = self.finish_render_target.borrow().as_ref() {
				finish_render_target.bind(gl);
			}
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
		}
		else if is_fxaa_enabled {
			if let Some(finish_render_target) = self.finish_render_target.borrow().as_ref() {
				finish_render_target.bind(gl);
			}
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
		}
		else {
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, output_framebuffer);
				crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			}
		}
		unsafe {
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
		}
		let composite_define_list = self.read_composite_define_list();
		let composite_pass_key = composite_define_list.join(" ");
		let is_composite_pass_tabled = !composite_pass_key.is_empty() && self.ensure_composite_pass(gl, &composite_pass_key, &composite_define_list);
		let composite_pass_table = self.composite_pass_table.borrow();
		let composite_pass = if is_composite_pass_tabled { composite_pass_table.get(&composite_pass_key).unwrap_or(&self.composite_pass) } else { &self.composite_pass };
		let is_color_lookup_applied = is_composite_pass_tabled && composite_define_list.contains(&"TOON_COLOR_LOOKUP");
		composite_pass.use_program(gl);
		let depth_texture = self.scene_render_target.get_depth_texture();
		let applied_lit_area = if depth_texture.is_some() {
			self.lit_area
		}
		else {
			None
		};
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, scene_texture);
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "sceneTexture").as_ref(), 0);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE1);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, bloom_texture);
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "bloomTexture").as_ref(), 1);
			// 깊이 칸. (밝힌 자리를 쓰지 않으면 읽지 않지만 빈 칸이면 드라이버가 알리므로 씬 텍스처를 묶어 둔다)
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, if applied_lit_area.is_some() { depth_texture } else { scene_texture });
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "depthTexture").as_ref(), 2);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "bloomStrength").as_ref(), if self.is_bloom_enabled { self.bloom_strength } else { 0.0 });
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "exposure").as_ref(), self.exposure);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "hdrInput").as_ref(), if self.use_float_color { 1.0 } else { 0.0 });
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "brightness").as_ref(), self.brightness);
			if let Some(lit_area) = applied_lit_area {
				let center = lit_area.center;
				gl.uniform_4_f64(composite_pass.get_uniform_location(gl, "litCenter").as_ref(), center[0], center[1], center[2], lit_area.outer_radius);
				gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "litInnerRadius").as_ref(), lit_area.inner_radius);
				gl.uniform_matrix_4_f32_slice(composite_pass.get_uniform_location(gl, "inverseViewProjectionMatrix").as_ref(), false, &lit_area.inverse_view_projection_matrix.elements);
			}
			else {
				gl.uniform_4_f64(composite_pass.get_uniform_location(gl, "litCenter").as_ref(), 0.0, 0.0, 0.0, 0.0);
			}
			let tone_color = self.tone_color;
			let haze_color = self.haze_color;
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "saturation").as_ref(), self.saturation);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "contrast").as_ref(), self.contrast);
			gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "toneColor").as_ref(), tone_color[0], tone_color[1], tone_color[2]);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "toneAmount").as_ref(), self.tone_amount);
			gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "hazeColor").as_ref(), haze_color[0], haze_color[1], haze_color[2]);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "hazeAmount").as_ref(), self.haze_amount);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "vignetteStrength").as_ref(), self.vignette_strength);
			if is_composite_pass_tabled && self.use_float_color && matches!(self.tone_mapping, ToneMapping::Hable | ToneMapping::Reinhard) {
				gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "whitePoint").as_ref(), self.white_point);
			}
			if is_color_lookup_applied {
				let color_lookup_scale = self.color_lookup_scale;
				let color_lookup_offset = self.color_lookup_offset;
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COLOR_LOOKUP_TEXTURE_UNIT);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_3D, self.color_lookup_texture);
				gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "colorLookupTexture").as_ref(), COLOR_LOOKUP_TEXTURE_UNIT as i32);
				gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "colorLookupStrength").as_ref(), self.color_lookup_strength);
				gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "colorLookupScale").as_ref(), color_lookup_scale[0], color_lookup_scale[1], color_lookup_scale[2]);
				gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "colorLookupOffset").as_ref(), color_lookup_offset[0], color_lookup_offset[1], color_lookup_offset[2]);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		if is_after_post_process_drawn || is_fxaa_enabled {
			composite_pass.draw(gl);
		}
		else {
			self.draw_output_pass(gl, composite_pass);
		}
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			if is_color_lookup_applied {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COLOR_LOOKUP_TEXTURE_UNIT);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_3D, None);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		drop(composite_pass_table);
		if is_after_post_process_drawn {
			self.draw_after_post_process(gl, output_framebuffer, viewport, is_scissor_test_enabled, draw_queue_pass);
		}
		else if is_fxaa_enabled {
			let finish_render_target = self.finish_render_target.borrow();
			let fxaa_pass = self.get_fxaa_pass_slot().borrow();
			if let (Some(finish_render_target), Some(fxaa_pass)) = (finish_render_target.as_ref(), fxaa_pass.as_ref()) {
				unsafe {
					crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, output_framebuffer);
					crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
				}
				fxaa_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_render_target.get_color_texture(0));
					gl.uniform_1_i32(fxaa_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
					gl.uniform_2_f64(fxaa_pass.get_uniform_location(gl, "texelSize").as_ref(), 1.0 / finish_render_target.get_width() as f64, 1.0 / finish_render_target.get_height() as f64);
					gl.uniform_1_f64(fxaa_pass.get_uniform_location(gl, "sharpenStrength").as_ref(), self.sharpen_strength);
				}
				self.draw_output_pass(gl, fxaa_pass);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
				}
			}
		}
		crate::core::frameprofiler::end_gpu_scope(gl);
	}

	//==============================================================================
	/// FXAA 가 읽는 합성 결과 판이 그 크기로 있게 하기. (원본 readFinishRenderTarget, 출력 크기 RGBA8, 깊이 없음, 처음에 짓고 크기가 바뀌면 고친다, FXAA 패스도 처음에 짓는다)
	/// - 후처리 뒤 그리기(add_after_post_process_pass)가 있는 프레임은 씬 판 크기로 꺼내 그 위에 그린 뒤 마지막 패스가 읽는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 판과 패스가 있으면 true. 짓지 못하면 false.
	//==============================================================================
	fn read_finish_render_target(&self, gl: &GlContext, width: i32, height: i32) -> bool {
		let target_width = width.max(1);
		let target_height = height.max(1);
		let mut finish_render_target = self.finish_render_target.borrow_mut();
		if let Some(render_target) = finish_render_target.as_mut() {
			if (render_target.get_width() != target_width || render_target.get_height() != target_height) && render_target.resize(gl, target_width, target_height).is_err() {
				return false;
			}
		}
		else {
			let options = RenderTargetOptions { color_attachment_count: 1, use_float_color: false, sample_count: 0, ..RenderTargetOptions::default() };
			let Ok(render_target) = RenderTarget::new(gl, target_width, target_height, false, Some(options)) else {
				return false;
			};
			*finish_render_target = Some(render_target);
		}
		self.ensure_fxaa_pass(gl)
	}

	//==============================================================================
	/// 출력에 쓰는 마지막 패스 그리기. (묶인 프로그램과 텍스처로, 알파를 나르면 미리 곱한 알파로 얹는다, 원본 drawOutputPass)
	/// - 알파를 나르지 않으면 섞기 없이 덮어쓴다.
	/// - 알파를 나르면 ONE, ONE_MINUS_SRC_ALPHA 로 섞고 섞기 함수를 앞의 것으로 돌린 뒤 섞기를 끈다. 비운 판에는 그대로 써지고, 이미 그린 것이 있는 화면에는 바탕이 비친다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `pass`: 그릴 패스.
	//==============================================================================
	fn draw_output_pass(&self, gl: &GlContext, pass: &FullscreenPass) {
		if !self.is_alpha_output_enabled {
			pass.draw(gl);
			return;
		}
		unsafe {
			let blend_source_rgb = crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_RGB) as u32;
			let blend_destination_rgb = crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_RGB) as u32;
			let blend_source_alpha = crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_ALPHA) as u32;
			let blend_destination_alpha = crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_ALPHA) as u32;
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
			pass.draw(gl);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func_separate(gl, blend_source_rgb, blend_destination_rgb, blend_source_alpha, blend_destination_alpha);
		}
	}

	/// 이번 프레임이 쓸 FXAA 패스의 자리. (알파를 나르면 그 꼴)
	fn get_fxaa_pass_slot(&self) -> &RefCell<Option<FullscreenPass>> {
		if self.is_alpha_output_enabled { &self.fxaa_alpha_pass } else { &self.fxaa_pass }
	}

	/// FXAA 패스가 있게 하기. (원본 readFxaaPass, 처음 부를 때 짓는다, 끝 화면 판을 읽는 마지막 패스, 알파를 나르면 그 꼴) 짓지 못하면 false.
	fn ensure_fxaa_pass(&self, gl: &GlContext) -> bool {
		let mut fxaa_pass = self.get_fxaa_pass_slot().borrow_mut();
		if fxaa_pass.is_none() {
			let Ok(pass) = FullscreenPass::new(gl, if self.is_alpha_output_enabled { FXAA_ALPHA_FRAGMENT_SHADER } else { FXAA_FRAGMENT_SHADER }) else {
				return false;
			};
			*fxaa_pass = Some(pass);
		}
		true
	}

	//==============================================================================
	/// 알파 출력 설정. (장면이 덮은 몫을 끝까지 날라 바탕이 비치게 낸다, 처음은 꺼짐, 원본 setAlphaOutput)
	/// - 끄면(기본) 알파 1 로 출력을 덮어쓴다. 유니티 URP 의 Alpha Processing(UniversalRenderPipelineAsset.allowPostProcessAlphaOutput), 언리얼의 Alpha Output 과 같은 자리다.
	/// - 켜면 begin 이 바탕을 바탕 색 x 바탕 알파와 바탕 알파로 비우고, end 가 미리 곱한 알파의 색을 낸다. 출력에는 ONE, ONE_MINUS_SRC_ALPHA 로 얹는다.
	///   투명하게 비운 판(RenderTarget::render, bake_image, 렌더 스케일을 쓰는 ToonView3D)에는 그대로 써지고, 화면에 바로 내면 앞에 그린 2D 가 비친다.
	/// - 물체가 다 덮은 화소는 끈 때와 같은 색이다. 가장자리는 덮은 색을 알파로 나눠 톤매핑과 색 보정을 하고 다시 곱해 검은 테가 없다.
	/// - 블룸과 글레어, 더하기로 섞은 빛은 빈 곳에도 색을 남기지만 알파는 올리지 않는다. 얹으면 바탕에 더해지는 빛이 된다. (유니티 URP 와 같다)
	///   보통 2D 그림으로 구우면(RenderTarget::read_image) 알파보다 밝은 색을 담지 못해 그 화소의 알파가 색만큼 오른다.
	/// - 색 보정, 가장자리 어둡게, 색 표는 덮은 색과 빛에만 걸린다. 빛이 없는 빈 곳은 알파도 색도 0 이다.
	/// - 켜면 합성이 화소마다 색 셈을 세 번까지 하고(가장자리와 빈 곳), 합성과 FXAA 와 옮기기는 이 꼴의 프로그램을 처음 쓸 때 짓는다. (prewarm 이 이 상태를 본다)
	///
	/// # 인자
	/// - `is_alpha_output_enabled`: 장면의 알파를 나르면 true.
	/// - `background_alpha`: 바탕의 알파. (0 ~ 1 로 자름, 0 은 다 비침, 1 은 begin 의 바탕 색 그대로, 원본 기본값 0)
	///
	/// # 예제
	/// 블룸과 톤매핑을 건 3D 아이콘을 바탕이 비치게 굽기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Camera3D, Graphic, Image, Matrix4, PostProcessStack, PostProcessStackOptions, RenderTarget, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn bake_icon(graphic: &mut Graphic, renderer: &mut ToonRenderer, camera: &Camera3D, mesh: &ToonMesh) -> Result<Rc<Image>, String> {
	/// 	let mut post_process = PostProcessStack::new_with_options(graphic.get_gl(), 128, 128, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
	/// 	post_process.set_alpha_output(true, 0.0);
	/// 	renderer.set_hdr_output(post_process.get_use_float_color());
	/// 	let icon_image = RenderTarget::bake_image(graphic, 128, 128, None, |gl| {
	/// 		let output_framebuffer = unsafe { gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) };
	/// 		post_process.begin(gl, [0.0, 0.0, 0.0]);
	/// 		renderer.begin_frame_with_camera(gl, camera);
	/// 		renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		renderer.end_frame(gl);
	/// 		post_process.end(gl, output_framebuffer, [0, 0, 128, 128]);
	/// 	})?;
	/// 	post_process.destroy(graphic.get_gl());
	/// 	Ok(icon_image)
	/// }
	/// ```
	//==============================================================================
	pub fn set_alpha_output(&mut self, is_alpha_output_enabled: bool, background_alpha: f64) {
		self.is_alpha_output_enabled = is_alpha_output_enabled;
		self.background_alpha = background_alpha.clamp(0.0, 1.0);
	}

	//==============================================================================
	/// 알파 출력을 켰는지. (원본 isAlphaOutputEnabled)
	///
	/// # 돌려줌
	/// 장면의 알파를 나르면 true. (기본 false)
	//==============================================================================
	pub fn is_alpha_output_enabled(&self) -> bool {
		self.is_alpha_output_enabled
	}

	//==============================================================================
	/// 알파 출력의 바탕 알파. (원본 getBackgroundAlpha)
	///
	/// # 돌려줌
	/// 바탕의 알파. (0 ~ 1, 기본 0, 알파 출력을 켰을 때만 쓴다)
	//==============================================================================
	pub fn get_background_alpha(&self) -> f64 {
		self.background_alpha
	}

	//==============================================================================
	/// 후처리 뒤 그리기 넣기. (이번 프레임 end 에서 톤매핑, 블룸, 색 보정을 마친 화면 위에 그리고, FXAA 와 출력 앞에 부른다, 원본 addAfterPostProcessPass)
	/// - 유니티 URP 의 RenderPassEvent.AfterRenderingPostProcessing, HDRP 의 사용자 패스 AfterPostProcess 와 같은 자리다.
	///   차례: 씬 → (풂) → 블룸 → 합성(톤매핑, 감마, 색 보정, 가장자리) → 후처리 뒤 그리기 → FXAA(set_fxaa) 나 옮기기 → 출력.
	///   FXAA 는 마지막에 걸어 여기 그린 것의 계단도 줄인다. (URP 는 FXAA 를 사용자 패스 뒤의 FinalPost 에서 건다)
	/// - 쓰임: 톤매핑과 블룸을 거치지 않고 정한 색 그대로 내야 하는 3D(화면 표시, 아이콘, 표정, 선택 표시, 화면 공간 효과)를 HDR 장면 위에 그린다.
	/// - 판: 합성 결과를 담은 끝 화면 판(RGBA8, 씬 판 크기 = 출력 x 해상도 배율)에 씬 깊이를 붙인 프레임버퍼를 묶고, 뷰포트를 판 전체로 둔 채 부른다.
	///   색은 화면 색(감마를 건 색)이다. ToonRenderer 로 그릴 때는 set_hdr_output(false) 로 화면 색을 내고 다시 돌린다. (ToonDrawQueue 의 후처리 뒤 그리기는 스스로 한다)
	///   깊이는 씬을 그린 그 깊이라 깊이 시험을 켜면 장면에 가리고(ToonRenderer::begin_frame 은 스스로 켠다), 끄면 늘 위에 보인다.
	///   멀티샘플이면 씬 깊이를 단일 표본으로 풀어 붙인다. 여기 그린 것은 멀티샘플을 받지 않고 FXAA 를 켜면 그것으로 계단을 줄인다. (HDRP 의 AfterPostProcess 와 같다)
	///   깊이를 쓰면 씬 깊이 텍스처(use_depth_texture)에도 남는다. 붙인 깊이 텍스처를 이 자리의 셰이더가 읽으면 되먹임이라 GL 오류다.
	/// - 콜백: (gl, output). output 은 지금 묶인 끝 화면 프레임버퍼와 그 뷰포트 [0, 0, 너비, 높이] 다. (ToonView3D 그리기 함수의 ToonViewOutput 과 같은 꼴)
	///   깊이 시험과 섞기는 꺼진 채로 부른다. 다른 프레임버퍼를 묶었으면 output 의 것으로 돌려 둔다. 콜백 뒤 프레임버퍼, 뷰포트, 깊이 시험, 섞기는 후처리가 다시 건다.
	/// - 이번 프레임만이다. end 가 넣은 차례로 부르고 비우므로 프레임마다 다시 넣는다. (URP 의 EnqueuePass 처럼) 넣지 않은 프레임은 화면과 비용이 그대로다.
	/// - 해상도 배율이 1 이 아니면 합성과 이 자리는 씬 판 크기에서 하고 마지막 패스가 키운다. (넣지 않은 프레임은 합성이 바로 출력 크기로 키운다)
	/// - 콜백은 'static 이다. 렌더러나 모형을 쓰려면 Rc 로 나눠 들거나 옮겨 담는다. ToonDrawQueue 로 담은 것은 꼴의 is_drawn_after_post_process 와 ToonDrawQueue::end_post_process 로 보낸다.
	///
	/// # 인자
	/// - `callback`: (gl, output) 을 받는 함수. (end 가 한 번 부르고 버린다)
	///
	/// # 예제
	/// 톤매핑을 거치지 않은 색으로 장면 깊이에 가리는 표시 그리기
	/// ```rust,no_run
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, PostProcessStack, PostProcessStackOptions, ToonRenderer, ToonViewOutput, Vector3};
	///
	/// fn draw_marker(gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
	/// 	post_process.set_exposure(1.4);
	/// 	post_process.set_fxaa(true, 0.0);
	/// 	let renderer = Rc::new(RefCell::new(ToonRenderer::new(gl)?));
	/// 	let is_hdr_output = post_process.get_use_float_color();
	/// 	let mut box_builder = MeshBuilder::new();
	/// 	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#80a0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let box_mesh = renderer.borrow_mut().create_mesh(gl, &box_builder.read_arrays()).ok_or("box mesh")?;
	/// 	let mut marker_builder = MeshBuilder::new();
	/// 	marker_builder.add_part(&create_sphere_geometry(0.2, 16, 12, std::f64::consts::PI), &Matrix4::create_identity(), "#ffcc00", ToonPartOptions { has_outline: false, glow: 1.0, ..ToonPartOptions::default() });
	/// 	let marker_mesh = renderer.borrow_mut().create_mesh(gl, &marker_builder.read_arrays()).ok_or("marker mesh")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 50.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(1.5, 1.2, 2.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.borrow_mut().set_hdr_output(is_hdr_output);
	/// 	post_process.begin(gl, [0.1, 0.12, 0.16]);
	/// 	{
	/// 		let mut renderer = renderer.borrow_mut();
	/// 		renderer.begin_frame_with_camera(gl, &camera);
	/// 		renderer.draw_mesh(gl, &box_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		renderer.end_frame(gl);
	/// 	}
	/// 	let pass_renderer = renderer.clone();
	/// 	let view_projection_matrix = camera.get_view_projection_matrix();
	/// 	post_process.add_after_post_process_pass(move |pass_gl: &GlContext, _output: ToonViewOutput| {
	/// 		let mut renderer = pass_renderer.borrow_mut();
	/// 		renderer.set_hdr_output(false);
	/// 		renderer.begin_frame(pass_gl, &view_projection_matrix);
	/// 		renderer.draw_mesh(pass_gl, &marker_mesh, &Matrix4::create_translation(0.4, 0.8, 0.2), ToonDrawOptions::default());
	/// 		renderer.end_frame(pass_gl);
	/// 		renderer.set_hdr_output(is_hdr_output);
	/// 	});
	/// 	post_process.end(gl, None, [0, 0, width, height]);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_after_post_process_pass(&self, callback: impl FnOnce(&GlContext, ToonViewOutput) + 'static) {
		self.after_post_process_pass_list.borrow_mut().push(AfterPostProcessPass::Callback(Box::new(callback)));
	}

	//==============================================================================
	/// 이번 프레임에 넣은 후처리 뒤 그리기 수 반환. (end 가 부르고 0 으로 비운다, 원본 getAfterPostProcessPassCount)
	/// - ToonDrawQueue 가 넣은 자리도 하나로 센다.
	///
	/// # 돌려줌
	/// 넣은 콜백 수.
	//==============================================================================
	pub fn get_after_post_process_pass_count(&self) -> usize {
		self.after_post_process_pass_list.borrow().len()
	}

	//==============================================================================
	/// 후처리 앞 그리기 넣기. (이번 프레임 end 에서 블룸과 톤매핑 앞, 씬 판에 그린다, 유니티 URP 의 BeforeRenderingPostProcessing, 원본 addBeforePostProcessPass)
	/// - 콜백은 (gl, 출력) 을 받는다. 출력은 ToonViewOutput 으로 씬 판(멀티샘플이면 멀티샘플 판)과 [0, 0, 씬 판 너비, 높이]다.
	///   씬 판과 뷰포트를 묶고 부른다. 씬 깊이가 붙어 있어 장면에 가리게 그릴 수 있다. 색은 씬 판의 색(HDR 길은 선형, LDR 길은 화면 색)으로 그린다.
	/// - 그린 것은 블룸, 글레어, 톤매핑, 색 보정을 같이 받는다. 넣은 차례로 부르고 end 가 비운다. (다음 프레임에는 다시 넣는다)
	/// - 장면을 다 그린 뒤 end 를 다른 객체가 부르는 길(ToonDrawQueue::end_post_process 같은 것)에서 장면에 무언가를 더 얹을 때 쓴다.
	///
	/// # 인자
	/// - `callback`: (gl, 출력) 을 받는 FnOnce. (end 가 한 번 부르고 버린다)
	///
	/// # 예제
	/// 후처리 앞에 빛나는 점을 얹어 블룸을 같이 받게
	/// ```rust,no_run
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{create_sphere_geometry, Camera3D, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, PostProcessStack, ToonRenderer, ToonViewOutput, Vector3};
	///
	/// fn draw_spark(gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let post_process = PostProcessStack::new(gl, width, height)?;
	/// 	let renderer = Rc::new(RefCell::new(ToonRenderer::new(gl)?));
	/// 	renderer.borrow_mut().set_hdr_output(post_process.get_use_float_color());
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.2, 16, 12, std::f64::consts::PI), &Matrix4::create_identity(), "#fff4d0", ToonPartOptions { has_outline: false, glow: 4.0, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.borrow_mut().create_mesh(gl, &builder.read_arrays()).ok_or("mesh")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 50.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	post_process.begin(gl, [0.02, 0.02, 0.04]);
	/// 	let pass_renderer = renderer.clone();
	/// 	post_process.add_before_post_process_pass(move |pass_gl: &GlContext, _output: ToonViewOutput| {
	/// 		let mut renderer = pass_renderer.borrow_mut();
	/// 		renderer.begin_frame_with_camera(pass_gl, &camera);
	/// 		renderer.draw_mesh(pass_gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		renderer.end_frame(pass_gl);
	/// 	});
	/// 	post_process.end(gl, None, [0, 0, width, height]);
	/// 	assert_eq!(post_process.get_before_post_process_pass_count(), 0);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_before_post_process_pass(&self, callback: impl FnOnce(&GlContext, ToonViewOutput) + 'static) {
		self.before_post_process_pass_list.borrow_mut().push(Box::new(callback));
	}

	//==============================================================================
	/// 이번 프레임에 넣은 후처리 앞 그리기 수 반환. (end 가 부르고 0 으로 비운다, 원본 getBeforePostProcessPassCount)
	///
	/// # 돌려줌
	/// 넣은 콜백 수.
	//==============================================================================
	pub fn get_before_post_process_pass_count(&self) -> usize {
		self.before_post_process_pass_list.borrow().len()
	}

	//==============================================================================
	/// 후처리 앞 그리기. (원본 drawBeforePostProcess, end 가 씬 판을 풀기 앞에 부른다, 씬 판과 뷰포트를 묶고 넣은 콜백을 차례로 부른다)
	/// - 목록을 먼저 꺼내 비운 뒤 부르므로 콜백 안에서 다시 넣은 것은 다음 end 에서 그린다.
	//==============================================================================
	fn draw_before_post_process(&self, gl: &GlContext) {
		let pass_list = std::mem::take(&mut *self.before_post_process_pass_list.borrow_mut());
		let scene_render_target = &self.scene_render_target;
		scene_render_target.bind(gl);
		let output = ToonViewOutput { output_framebuffer: scene_render_target.get_framebuffer(), output_viewport: [0, 0, scene_render_target.get_width(), scene_render_target.get_height()] };
		for callback in pass_list {
			callback(gl, output);
		}
	}

	//==============================================================================
	/// 그리기 줄의 자리 넣기. (ToonDrawQueue::draw 가 후처리 뒤로 보낸 것이 있을 때 부른다, 원본은 그리기 줄이 addAfterPostProcessPass 로 콜백을 넣는다)
	//==============================================================================
	pub(crate) fn add_draw_queue_pass(&self) {
		self.after_post_process_pass_list.borrow_mut().push(AfterPostProcessPass::DrawQueue);
	}

	//==============================================================================
	/// 그리기 줄의 자리가 이번 프레임에 들었는지. (원본 그리기 줄의 #afterPostProcessRenderer 가 null 이 아닌지와 같은 뜻, 같은 프레임에 두 번 넣지 않게)
	//==============================================================================
	pub(crate) fn has_draw_queue_pass(&self) -> bool {
		self.after_post_process_pass_list.borrow().iter().any(|pass| matches!(pass, AfterPostProcessPass::DrawQueue))
	}

	//==============================================================================
	/// 후처리 뒤 그리기와 마지막 패스. (end 가 합성을 끝 화면 판에 그린 뒤 부른다, 원본 drawAfterPostProcess)
	/// - 끝 화면 판에 씬 깊이를 붙여 묶고 넣은 콜백을 차례로 부른 뒤 비운다. 그 뒤 출력에 FXAA(켰으면)나 옮기기로 쓴다.
	/// - 콜백이 패닉해도 넣은 것을 비우고 출력의 프레임버퍼, 뷰포트, 깊이 시험, 섞기, 가위를 되돌린다. (원본 finally)
	//==============================================================================
	fn draw_after_post_process(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4], is_scissor_test_enabled: bool, mut draw_queue_pass: Option<&mut dyn FnMut(&GlContext, ToonViewOutput)>) {
		let finish_render_target = self.finish_render_target.borrow();
		let Some(finish_render_target) = finish_render_target.as_ref() else {
			self.after_post_process_pass_list.borrow_mut().clear();
			return;
		};
		let width = finish_render_target.get_width();
		let height = finish_render_target.get_height();
		let framebuffer = self.read_after_post_process_framebuffer(gl, finish_render_target);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, framebuffer);
			crate::core::glstatecache::viewport(gl, 0, 0, width, height);
			// 씬의 스텐실이 붙은 판이라 2D 스텐실 자르기의 시험을 잠깐 끈다. (begin 과 같다)
			if self.outer_stencil_state.get().is_some() {
				crate::core::glstatecache::disable(gl, glow::STENCIL_TEST);
			}
		}
		let output = ToonViewOutput { output_framebuffer: framebuffer, output_viewport: [0, 0, width, height] };
		{
			let _restore_guard = AfterPostProcessRestoreGuard { post_process: self, gl, output_framebuffer, viewport, is_scissor_test_enabled };
			// 콜백 안에서 넣은 것도 같은 end 에서 부른다. (원본은 목록 길이를 매번 다시 본다)
			loop {
				let pass_list = std::mem::take(&mut *self.after_post_process_pass_list.borrow_mut());
				if pass_list.is_empty() {
					break;
				}
				for pass in pass_list {
					match pass {
						AfterPostProcessPass::Callback(callback) => {
							callback(gl, output);
						}
						AfterPostProcessPass::DrawQueue => {
							match draw_queue_pass.as_mut() {
								Some(draw_queue_pass) => {
									draw_queue_pass(gl, output);
								}
								None => {
									eprintln!("[PostProcessStack] ToonDrawQueue 가 후처리 뒤로 보낸 것을 그리지 않았다. (그 줄의 end_post_process 로 마친다)");
								}
							}
						}
					}
				}
			}
		}
		let finish_texture = finish_render_target.get_color_texture(0);
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		if self.is_fxaa_enabled.get() {
			if let Some(fxaa_pass) = self.get_fxaa_pass_slot().borrow().as_ref() {
				fxaa_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_texture);
					gl.uniform_1_i32(fxaa_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
					gl.uniform_2_f64(fxaa_pass.get_uniform_location(gl, "texelSize").as_ref(), 1.0 / width as f64, 1.0 / height as f64);
					gl.uniform_1_f64(fxaa_pass.get_uniform_location(gl, "sharpenStrength").as_ref(), self.sharpen_strength);
				}
				self.draw_output_pass(gl, fxaa_pass);
			}
		}
		else {
			self.ensure_after_post_process_copy_pass(gl);
			let copy_pass = self.get_after_post_process_copy_pass_slot().borrow();
			if let Some(copy_pass) = copy_pass.as_ref() {
				copy_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_texture);
					gl.uniform_1_i32(copy_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
				}
				self.draw_output_pass(gl, copy_pass);
			}
		}
		unsafe {
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		}
	}

	/// 이번 프레임이 쓸 옮기기 패스의 자리. (알파를 나르면 그 꼴)
	fn get_after_post_process_copy_pass_slot(&self) -> &RefCell<Option<FullscreenPass>> {
		if self.is_alpha_output_enabled { &self.after_post_process_copy_alpha_pass } else { &self.after_post_process_copy_pass }
	}

	/// 후처리 뒤 그리기의 옮기기 패스가 있게 하기. (FXAA 를 끈 때 끝 화면 판을 출력에 옮긴다, 처음 쓸 때 짓는다) 짓지 못하면 알린다.
	fn ensure_after_post_process_copy_pass(&self, gl: &GlContext) {
		let mut copy_pass = self.get_after_post_process_copy_pass_slot().borrow_mut();
		if copy_pass.is_none() {
			match FullscreenPass::new(gl, if self.is_alpha_output_enabled { AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER } else { AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER }) {
				Ok(pass) => {
					*copy_pass = Some(pass);
				}
				Err(error) => {
					eprintln!("[PostProcessStack] 후처리 뒤 그리기의 옮기기 패스를 짓지 못했다. {}", error);
				}
			}
		}
	}

	//==============================================================================
	/// 후처리 뒤 그리기 프레임버퍼 꺼내기. (끝 화면 판의 색과 씬 깊이를 붙인 것, 붙인 것이 바뀌면 다시 짓는다, 원본 readAfterPostProcessFramebuffer)
	/// - 씬 깊이: 깊이 텍스처가 있으면 그것(멀티샘플이면 end 앞의 풂이 이미 채웠다), 멀티샘플이 없으면 씬 판의 깊이 렌더버퍼를 그대로 붙인다.
	///   깊이 텍스처 없이 멀티샘플이면 같은 포맷의 단일 표본 렌더버퍼에 깊이를 푼다. (프레임마다)
	/// - 묶인 프레임버퍼는 이 프레임버퍼로 바뀐다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `finish_render_target`: 합성 결과를 담은 끝 화면 판. (씬 판 크기)
	///
	/// # 돌려줌
	/// 색과 깊이를 붙인 프레임버퍼. GL 객체를 짓지 못하면 None. (기본 프레임버퍼가 묶인다)
	//==============================================================================
	fn read_after_post_process_framebuffer(&self, gl: &GlContext, finish_render_target: &RenderTarget) -> Option<GlFramebuffer> {
		let scene_render_target = &self.scene_render_target;
		let width = finish_render_target.get_width();
		let height = finish_render_target.get_height();
		let color_texture = finish_render_target.get_color_texture(0);
		let depth_texture = scene_render_target.get_depth_texture();
		let mut resolved_depth_renderbuffer = None;
		let depth = match depth_texture {
			Some(depth_texture) => {
				AfterPostProcessDepth::Texture(depth_texture)
			}
			None if scene_render_target.get_sample_count() == 0 => {
				match scene_render_target.get_depth_renderbuffer() {
					Some(depth_renderbuffer) => {
						AfterPostProcessDepth::Renderbuffer(depth_renderbuffer)
					}
					None => {
						AfterPostProcessDepth::None
					}
				}
			}
			None => {
				let depth_format = scene_render_target.get_depth_format();
				match self.read_after_post_process_depth_renderbuffer(gl, width, height, depth_format) {
					Some(depth_renderbuffer) => {
						resolved_depth_renderbuffer = Some(depth_renderbuffer);
						AfterPostProcessDepth::Resolved(depth_renderbuffer, [width, height], depth_format)
					}
					None => {
						AfterPostProcessDepth::None
					}
				}
			}
		};
		let attachment = AfterPostProcessAttachment { color_texture, depth, finish_resource_serial: finish_render_target.get_resource_serial(), scene_resource_serial: scene_render_target.get_resource_serial() };
		let mut framebuffer = self.after_post_process_framebuffer.get();
		if framebuffer.is_none() || self.after_post_process_attachment.get() != Some(attachment) {
			if let Some(previous_framebuffer) = framebuffer.take() {
				gl.delete_device_render_target(previous_framebuffer);
			}
			let depth_stencil = match depth {
				AfterPostProcessDepth::Texture(depth_texture) => {
					Some(RenderTargetAttachment::new_plane(depth_texture))
				}
				AfterPostProcessDepth::Renderbuffer(depth_renderbuffer) | AfterPostProcessDepth::Resolved(depth_renderbuffer, _, _) => {
					Some(RenderTargetAttachment::Surface(depth_renderbuffer))
				}
				AfterPostProcessDepth::None => {
					None
				}
			};
			match gl.create_device_render_target(&RenderTargetDescriptor { label: "AfterPostProcess", colors: &[color_texture.map(RenderTargetAttachment::new_plane)], depth_stencil, resolve_source: None }) {
				Ok(created_framebuffer) => {
					framebuffer = Some(created_framebuffer);
				}
				Err(error) => {
					eprintln!("[PostProcessStack] 후처리 뒤 그리기 프레임버퍼를 짓지 못했다. {}", error);
				}
			}
			self.after_post_process_framebuffer.set(framebuffer);
			self.after_post_process_attachment.set(framebuffer.map(|_| attachment));
		}
		unsafe {
			if let (Some(_), Some(framebuffer), Some(scene_framebuffer)) = (resolved_depth_renderbuffer, framebuffer, scene_render_target.get_framebuffer()) {
				crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(scene_framebuffer));
				crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(framebuffer));
				gl.resolve_device_target(&ResolveDescriptor::new_depth(scene_framebuffer, Some(framebuffer), [width as u32, height as u32], self.use_stencil));
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, framebuffer);
		}
		framebuffer
	}

	//==============================================================================
	/// 멀티샘플 씬 깊이를 푸는 렌더버퍼 꺼내기. (크기나 포맷이 바뀌면 다시 짓는다, 원본 readAfterPostProcessDepthRenderbuffer)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `depth_format`: 깊이 형식. (씬 판의 멀티샘플 깊이와 같은 것)
	///
	/// # 돌려줌
	/// 깊이 렌더버퍼. 짓지 못하면 None.
	//==============================================================================
	fn read_after_post_process_depth_renderbuffer(&self, gl: &GlContext, width: i32, height: i32, depth_format: TextureFormat) -> Option<GlRenderbuffer> {
		if let Some((depth_renderbuffer, size, format)) = self.after_post_process_depth_renderbuffer.get() {
			if size == [width, height] && format == depth_format {
				return Some(depth_renderbuffer);
			}
		}
		if let Some((depth_renderbuffer, _, _)) = self.after_post_process_depth_renderbuffer.take() {
			gl.delete_device_surface(depth_renderbuffer);
		}
		match gl.create_device_surface(&SurfaceDescriptor { label: "AfterPostProcessDepth", format: depth_format, size: [width as u32, height as u32], sample_count: 1 }) {
			Ok(depth_renderbuffer) => {
				self.after_post_process_depth_renderbuffer.set(Some((depth_renderbuffer, [width, height], depth_format)));
				Some(depth_renderbuffer)
			}
			Err(error) => {
				eprintln!("[PostProcessStack] 후처리 뒤 그리기의 깊이 렌더버퍼를 짓지 못했다. {}", error);
				None
			}
		}
	}

	//==============================================================================
	/// 노출 설정. (톤매핑 전에 곱한다, 1 이 기본)
	///
	/// # 인자
	/// - `exposure`: 노출 배. (0 이상, 1 이 기본)
	//==============================================================================
	pub fn set_exposure(&mut self, exposure: f64) {
		self.exposure = exposure.max(0.0);
	}

	//==============================================================================
	/// 블룸 설정. (켜기, 세기, 밝은 곳을 뽑는 문턱의 시작과 끝, 문턱은 기본 9 탭 블룸에만 쓴다)
	///
	/// # 인자
	/// - `is_bloom_enabled`: 블룸을 켤지.
	/// - `bloom_strength`: 블룸 세기. (씬 색에 더하는 배, 기본 0.6)
	/// - `threshold_start`: 밝은 곳을 뽑기 시작하는 선형 밝기. (기본 0.9)
	/// - `threshold_end`: 다 뽑는 선형 밝기. (기본 1.6)
	//==============================================================================
	pub fn set_bloom(&mut self, is_bloom_enabled: bool, bloom_strength: f64, threshold_start: f64, threshold_end: f64) {
		self.is_bloom_enabled = is_bloom_enabled;
		self.bloom_strength = bloom_strength.max(0.0);
		self.bloom_threshold_start = threshold_start;
		self.bloom_threshold_end = threshold_end;
		self.bloom_effect.get_mut().set_threshold(threshold_start, threshold_end);
	}

	//==============================================================================
	/// 블룸 단 수 설정. (0 이면 기본 9 탭 블룸, 1 이상이면 그 단 수의 다단 블룸, 문턱과 무릎은 다단 블룸의 선형 밝기)
	/// - 다단 블룸 판은 씬 판과 같은 정밀도다. (HDR 길은 RGBA16F)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `level_count`: 단 수. (0 이면 기본 9 탭 블룸으로 돌린다)
	/// - `threshold`: 다단 블룸의 문턱. (선형 밝기)
	/// - `knee`: 문턱 둘레를 부드럽게 넘기는 폭. (선형 밝기)
	///
	/// # 돌려줌
	/// 바꿨으면 Ok. 다단 블룸의 셰이더나 판을 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn set_bloom_levels(&mut self, gl: &GlContext, level_count: usize, threshold: f64, knee: f64) -> Result<(), String> {
		self.bloom_threshold = threshold.max(0.0);
		self.bloom_knee = knee.max(0.0);
		self.bloom_level_count = level_count;
		if level_count == 0 {
			if let Some(mut multi_level_bloom_effect) = self.multi_level_bloom_effect.get_mut().take() {
				multi_level_bloom_effect.destroy(gl);
			}
			return Ok(());
		}
		let effective_level_count = self.read_bloom_iteration_count(level_count as u32) as usize;
		let scene_width = self.read_scene_width();
		let scene_height = self.read_scene_height();
		let bloom_resolution_scale = self.bloom_resolution_scale.get();
		let use_float_color = self.use_float_color;
		let bloom_threshold = self.bloom_threshold;
		let bloom_knee = self.bloom_knee;
		let multi_level_bloom_effect_slot = self.multi_level_bloom_effect.get_mut();
		if multi_level_bloom_effect_slot.is_none() {
			let mut multi_level_bloom_effect = MultiLevelBloomEffect::new(gl, effective_level_count, use_float_color)?;
			multi_level_bloom_effect.set_resolution_scale(gl, bloom_resolution_scale)?;
			multi_level_bloom_effect.resize(gl, scene_width, scene_height)?;
			*multi_level_bloom_effect_slot = Some(multi_level_bloom_effect);
		}
		if let Some(multi_level_bloom_effect) = multi_level_bloom_effect_slot.as_mut() {
			multi_level_bloom_effect.set_level_count(gl, effective_level_count)?;
			multi_level_bloom_effect.set_threshold(bloom_threshold, bloom_knee);
		}
		Ok(())
	}

	//==============================================================================
	/// 블룸 단 수 반환. (0 이면 기본 9 탭 블룸, 반복 수 상한을 걸었으면 건 뒤의 단 수)
	///
	/// # 돌려줌
	/// 다단 블룸의 단 수. (0 이면 기본 9 탭 블룸)
	//==============================================================================
	pub fn get_bloom_level_count(&self) -> usize {
		self.multi_level_bloom_effect.borrow().as_ref().map_or(0, |multi_level_bloom_effect| multi_level_bloom_effect.get_level_count())
	}

	//==============================================================================
	/// 기본 9 탭 블룸의 주고받는 판을 실수로. (true 면 RGBA16F, 기본 false 는 RGBA8, 씬 판이 실수가 아니면 무시)
	/// - 부르면 품질 항목 BloomHighPrecision 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_float_color`: true 면 RGBA16F, false 면 RGBA8.
	///
	/// # 돌려줌
	/// 바꿨거나 이미 같으면 Ok. 새 판을 못 지으면 Err(GL 의 오류 글, 앞의 판은 그대로 둔다).
	//==============================================================================
	pub fn set_bloom_float_color(&mut self, gl: &GlContext, is_float_color: bool) -> Result<(), String> {
		self.clear_quality_following(QualityItem::BloomHighPrecision);
		let use_float_color = is_float_color && self.use_float_color;
		self.bloom_effect.get_mut().set_use_float_color(gl, use_float_color)
	}

	//==============================================================================
	/// 기본 9 탭 블룸의 주고받는 판이 실수인지 반환. (원본 getBloomFloatColor)
	///
	/// # 돌려줌
	/// RGBA16F 면 true.
	//==============================================================================
	pub fn get_bloom_float_color(&self) -> bool {
		self.bloom_effect.borrow().get_use_float_color()
	}

	//==============================================================================
	/// 블룸 시작 해상도 배율 설정. (블룸 판 = 씬 판 x 배율, 0.25 ~ 1, 기본 0.5, 유니티 URP Bloom 의 Downscale 반과 사분의 일, 원본 setBloomResolutionScale)
	/// - 기본 블룸은 주고받는 판, 다단 블룸은 첫 단의 크기다. 사분의 일이면 블룸 판 화소가 1/4 로 줄어 값이 준다. (번짐은 넓어진다)
	/// - 부르면 품질 항목 BloomResolutionScale 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution_scale`: 씬 판에 대한 블룸 시작 배율. (0.25 ~ 1)
	///
	/// # 돌려줌
	/// 맞췄으면 Ok. 블룸 판이나 패스를 못 지으면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 폰에서 블룸을 사분의 일 해상도로
	/// ```rust,no_run
	/// use vanilla::PostProcessStack;
	///
	/// fn create_light_post_process(gl: &vanilla::GlContext) -> Result<PostProcessStack, String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 1280, 720)?;
	/// 	post_process.set_bloom_resolution_scale(gl, 0.25)?;
	/// 	assert_eq!(post_process.get_bloom_resolution_scale(), 0.25);
	/// 	Ok(post_process)
	/// }
	/// ```
	//==============================================================================
	pub fn set_bloom_resolution_scale(&mut self, gl: &GlContext, resolution_scale: f64) -> Result<(), String> {
		self.clear_quality_following(QualityItem::BloomResolutionScale);
		self.apply_bloom_resolution_scale(gl, resolution_scale)
	}

	//==============================================================================
	/// 블룸 시작 해상도 배율 걸기. (따름을 건드리지 않는다, 수가 아니면 무시)
	//==============================================================================
	fn apply_bloom_resolution_scale(&self, gl: &GlContext, resolution_scale: f64) -> Result<(), String> {
		if !resolution_scale.is_finite() {
			return Ok(());
		}
		let safe_resolution_scale = resolution_scale.clamp(BLOOM_RESOLUTION_SCALE_MINIMUM, BLOOM_RESOLUTION_SCALE_MAXIMUM);
		self.bloom_resolution_scale.set(safe_resolution_scale);
		self.bloom_effect.borrow_mut().set_resolution_scale(gl, safe_resolution_scale)?;
		if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.borrow_mut().as_mut() {
			multi_level_bloom_effect.set_resolution_scale(gl, safe_resolution_scale)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 블룸 시작 해상도 배율 반환. (원본 getBloomResolutionScale)
	///
	/// # 돌려줌
	/// 씬 판에 대한 블룸 시작 배율. (0.25 ~ 1)
	//==============================================================================
	pub fn get_bloom_resolution_scale(&self) -> f64 {
		self.bloom_resolution_scale.get()
	}

	//==============================================================================
	/// 블룸 반복 수 상한 설정. (0 이면 제한 없음, 기본 0, 유니티 URP Bloom 의 Max Iterations, 원본 setBloomMaximumIterationCount)
	/// - 기본 블룸은 가로, 세로 흐림 한 쌍의 반복 수(지금 2)를, 다단 블룸은 단 수(set_bloom_levels)를 이 값 밑으로 줄인다. 줄이면 패스가 줄고 번짐이 좁아진다.
	/// - 부르면 품질 항목 BloomMaximumIterationCount 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `maximum_iteration_count`: 반복 수 상한. (0 이면 제한 없음, 0 ~ 16 으로 자름)
	///
	/// # 돌려줌
	/// 맞췄으면 Ok. 다단 블룸 판을 못 지으면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 다단 블룸을 세 단까지만
	/// ```rust,no_run
	/// use vanilla::PostProcessStack;
	///
	/// fn limit_bloom_levels(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 1280, 720)?;
	/// 	post_process.set_bloom_levels(gl, 6, 1.0, 0.25)?;
	/// 	post_process.set_bloom_maximum_iteration_count(gl, 3)?;
	/// 	assert_eq!(post_process.get_bloom_level_count(), 3);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_bloom_maximum_iteration_count(&mut self, gl: &GlContext, maximum_iteration_count: i32) -> Result<(), String> {
		self.clear_quality_following(QualityItem::BloomMaximumIterationCount);
		self.apply_bloom_maximum_iteration_count(gl, maximum_iteration_count)
	}

	//==============================================================================
	/// 블룸 반복 수 상한 걸기. (따름을 건드리지 않는다)
	//==============================================================================
	fn apply_bloom_maximum_iteration_count(&self, gl: &GlContext, maximum_iteration_count: i32) -> Result<(), String> {
		self.bloom_maximum_iteration_count.set(maximum_iteration_count.clamp(0, BLOOM_MAXIMUM_ITERATION_COUNT_LIMIT));
		self.bloom_effect.borrow_mut().set_iteration_count(self.read_bloom_iteration_count(self.bloom_iteration_count));
		if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.borrow_mut().as_mut() {
			multi_level_bloom_effect.set_level_count(gl, self.read_bloom_iteration_count(self.bloom_level_count as u32) as usize)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 블룸 반복 수 상한 반환. (원본 getBloomMaximumIterationCount)
	///
	/// # 돌려줌
	/// 반복 수 상한. (0 이면 제한 없음)
	//==============================================================================
	pub fn get_bloom_maximum_iteration_count(&self) -> i32 {
		self.bloom_maximum_iteration_count.get()
	}

	//==============================================================================
	/// 상한을 건 반복 수. (상한 0 이면 그대로)
	//==============================================================================
	fn read_bloom_iteration_count(&self, iteration_count: u32) -> u32 {
		let maximum_iteration_count = self.bloom_maximum_iteration_count.get();
		if maximum_iteration_count > 0 {
			iteration_count.min(maximum_iteration_count as u32)
		}
		else {
			iteration_count
		}
	}

	//==============================================================================
	/// 밝기 설정. (색 보정 맨 앞에서 곱한다, 1 이 그대로)
	///
	/// # 인자
	/// - `brightness`: 밝기 배. (0 이상, 1 이 그대로)
	//==============================================================================
	pub fn set_brightness(&mut self, brightness: f64) {
		self.brightness = brightness.max(0.0);
	}

	//==============================================================================
	/// 밝힌 자리 설정. (그 자리에서 수평 거리 inner_radius 안은 밝기 1, outer_radius 밖은 set_brightness 의 밝기, 사이는 부드럽게)
	/// - 씬 깊이 텍스처(옵션 use_depth_texture)와 그 프레임의 보기와 투영의 역행렬로 화소마다 월드 자리를 되짚는다. 깊이 텍스처가 없으면 무시한다.
	/// - 카메라가 움직이면 프레임마다 다시 준다. 아무것도 그리지 않은 바탕은 먼 면의 자리로 셈한다.
	///
	/// # 인자
	/// - `center`: 밝힐 자리. ([x, y, z] 월드 자리, 수평 거리는 x 와 z 로 잰다)
	/// - `inner_radius`: 밝기 1 인 수평 반지름. (월드 길이)
	/// - `outer_radius`: 이 밖은 set_brightness 의 밝기인 수평 반지름. (월드 길이)
	/// - `inverse_view_projection_matrix`: 이번 프레임 보기와 투영의 역행렬.
	//==============================================================================
	pub fn set_lit_area(&mut self, center: [f64; 3], inner_radius: f64, outer_radius: f64, inverse_view_projection_matrix: &Matrix4) {
		let safe_outer_radius = outer_radius.max(0.0001);
		self.lit_area = Some(LitArea { center, inner_radius: inner_radius.min(safe_outer_radius).max(0.0), outer_radius: safe_outer_radius, inverse_view_projection_matrix: *inverse_view_projection_matrix });
	}

	//==============================================================================
	/// 밝힌 자리 풀기.
	//==============================================================================
	pub fn clear_lit_area(&mut self) {
		self.lit_area = None;
	}

	//==============================================================================
	/// 색 보정 설정. (채도와 대비는 1 이 그대로, 색조와 안개빛은 sRGB [r, g, b] 0 ~ 1 과 섞는 양 0 ~ 1)
	/// - 색조 색은 밝기(Rec. 709)를 1 로 맞춰 곱하므로 밝기는 그대로 두고 빛깔만 물든다.
	/// - 안개빛은 어두운 곳일수록 그 색 쪽으로 끌어올린다. (양 x (1 - 밝기))
	///
	/// # 인자
	/// - `saturation`: 채도. (1 이 그대로, 0 이면 흑백)
	/// - `contrast`: 대비. (1 이 그대로)
	/// - `tone_color`: [r, g, b] 색조 색. (sRGB 0 ~ 1, 밝기를 1 로 맞춰 곱한다)
	/// - `tone_amount`: 색조를 섞는 양. (0 ~ 1)
	/// - `haze_color`: [r, g, b] 안개빛 색. (sRGB 0 ~ 1)
	/// - `haze_amount`: 안개빛을 섞는 양. (0 ~ 1, 어두운 곳일수록 세다)
	//==============================================================================
	pub fn set_color_grade(&mut self, saturation: f64, contrast: f64, tone_color: [f64; 3], tone_amount: f64, haze_color: [f64; 3], haze_amount: f64) {
		let tone_luminance = tone_color[0] * LUMINANCE_WEIGHTS[0] + tone_color[1] * LUMINANCE_WEIGHTS[1] + tone_color[2] * LUMINANCE_WEIGHTS[2];
		let tone_scale = if tone_luminance > 0.0 { 1.0 / tone_luminance } else { 1.0 };
		self.saturation = saturation.max(0.0);
		self.contrast = contrast.max(0.0);
		self.tone_color = [tone_color[0] * tone_scale, tone_color[1] * tone_scale, tone_color[2] * tone_scale];
		self.tone_amount = tone_amount.clamp(0.0, 1.0);
		self.haze_color = haze_color;
		self.haze_amount = haze_amount.clamp(0.0, 1.0);
	}

	//==============================================================================
	/// 가장자리 어둡게 설정. (0 이 없음, 1 이면 구석이 까맣게)
	///
	/// # 인자
	/// - `vignette_strength`: 가장자리를 어둡게 하는 세기. (0 이 없음, 1 이면 구석이 까맣게)
	//==============================================================================
	pub fn set_vignette(&mut self, vignette_strength: f64) {
		self.vignette_strength = vignette_strength.max(0.0);
	}

	//==============================================================================
	/// FXAA 와 대비 적응 샤픈 설정. (합성을 마친 화면 색에 거는 빠른 근사 안티에일리어싱, 처음은 꺼짐)
	/// - 유니티 URP 카메라의 Fast Approximate Anti-aliasing (FXAA) 와 같은 자리다. MSAA(sample_count)와 함께 써도 되고, MSAA 를 못 쓰거나 끈 기기에서 계단을 줄인다.
	/// - sharpen_strength 는 FXAA 뒤 이웃 넷의 대비에 맞춘 샤픈 세기다. (0 이면 없음, 0.5 가 예제 값, AMD FidelityFX CAS 와 같은 뜻)
	/// - 켜면 출력 크기의 RGBA8 판 하나와 전체 화면 패스 하나가 더 든다. (처음 켜고 낼 때 짓는다) 끄면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `is_fxaa_enabled`: FXAA 를 걸지.
	/// - `sharpen_strength`: FXAA 뒤 대비 적응 샤픈 세기. (0 이상, 원본 기본값 0)
	///
	/// # 예제
	/// MSAA 없이 FXAA 와 샤픈으로 계단 줄이기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, PostProcessStack, PostProcessStackOptions, ToonRenderer, Vector3};
	///
	/// fn draw_box_with_fxaa(gl: &vanilla::GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 0, ..PostProcessStackOptions::default() })?;
	/// 	post_process.set_fxaa(true, 0.5);
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_hdr_output(post_process.get_use_float_color());
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#d0a070", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(1.5, 1.2, 2.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	post_process.begin(gl, [0.1, 0.12, 0.16]);
	/// 	renderer.begin_frame_with_camera(gl, &camera);
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_rotation_y(0.4), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	post_process.end(gl, None, [0, 0, width, height]);
	/// 	println!("{} {}", post_process.is_fxaa_enabled(), post_process.get_sharpen_strength());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_fxaa(&mut self, is_fxaa_enabled: bool, sharpen_strength: f64) {
		self.clear_quality_following(QualityItem::Fxaa);
		self.is_fxaa_enabled.set(is_fxaa_enabled);
		self.sharpen_strength = sharpen_strength.max(0.0);
	}

	//==============================================================================
	/// FXAA 를 거는지. (set_fxaa 의 값)
	///
	/// # 돌려줌
	/// FXAA 를 걸면 true.
	//==============================================================================
	pub fn is_fxaa_enabled(&self) -> bool {
		self.is_fxaa_enabled.get()
	}

	//==============================================================================
	/// 대비 적응 샤픈 세기. (set_fxaa 의 둘째 값, 0 이면 없음)
	///
	/// # 돌려줌
	/// 샤픈 세기.
	//==============================================================================
	pub fn get_sharpen_strength(&self) -> f64 {
		self.sharpen_strength
	}

	//==============================================================================
	/// 톤매핑 곡선 고르기. (원본 setToneMapping, 처음은 Aces)
	/// - 노출(set_exposure)을 곱한 선형 색에 곡선을 걸어 0 ~ 1 로 접고, 그 뒤 감마나 sRGB 곡선과 색 보정은 그대로다. HDR 길에서만 쓴다. (LDR 길은 톤매핑이 없다)
	/// - `white_point` 는 Hable 과 Reinhard 의 흰 점이다. (노출을 곱한 선형 값, 이 값 이상이 흰색, 0 보다 큰 수가 아니거나 None 이면 Hable 11.2, Reinhard 4) 다른 곡선은 쓰지 않는다.
	///   Hable 은 Hable 2010 의 셰이더처럼 노출 배 2 를 곱해 곡선에 넣고 곡선(흰 점)으로 나눈다. Reinhard 는 Reinhard 2002 식 4 를 채널마다 건다. (논문은 휘도에 건다)
	///   Neutral 은 Khronos PBR Neutral 명세 식 그대로다. (F90 0.04, Ks 0.76, Kd 0.15, 0.08 ~ 0.8 의 색은 0.04 를 빼고 그대로, 색조 이동 없음)
	/// - 곡선마다 합성 프로그램을 따로 지어(처음 쓸 때) 고른 곡선의 셈만 든다. Aces 는 지금까지의 프로그램 그대로다.
	///
	/// # 인자
	/// - `tone_mapping`: 곡선.
	/// - `white_point`: Hable, Reinhard 의 흰 점. (None 이면 곡선의 기본)
	///
	/// # 예제
	/// Uncharted 2 필름 곡선의 흰 점을 낮춰 밝은 곳을 일찍 하얗게
	/// ```rust
	/// use vanilla::{GlContext, PostProcessStack, ToneMapping};
	///
	/// fn use_filmic_curve(gl: &GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	post_process.set_exposure(1.5);
	/// 	post_process.set_tone_mapping(ToneMapping::Hable, Some(6.0));
	/// 	assert_eq!(post_process.get_white_point(), 6.0);
	/// 	post_process.set_tone_mapping(ToneMapping::Reinhard, None);
	/// 	assert_eq!(post_process.get_white_point(), 4.0);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_tone_mapping(&mut self, tone_mapping: ToneMapping, white_point: Option<f64>) {
		let mut applied_white_point = 0.0;
		if let Some(default_white_point) = tone_mapping.read_default_white_point() {
			applied_white_point = match white_point {
				Some(given_white_point) if given_white_point.is_finite() && given_white_point > 0.0 => given_white_point,
				_ => default_white_point,
			};
		}
		self.tone_mapping = tone_mapping;
		self.white_point = applied_white_point;
	}

	//==============================================================================
	/// 톤매핑 곡선 반환. (원본 getToneMapping)
	///
	/// # 돌려줌
	/// 곡선.
	//==============================================================================
	pub fn get_tone_mapping(&self) -> ToneMapping {
		self.tone_mapping
	}

	//==============================================================================
	/// 톤매핑 흰 점 반환. (원본 getWhitePoint, Hable, Reinhard 가 쓰는 값, 다른 곡선은 0)
	///
	/// # 돌려줌
	/// 흰 점. (노출을 곱한 선형 값)
	//==============================================================================
	pub fn get_white_point(&self) -> f64 {
		self.white_point
	}

	//==============================================================================
	/// 색 표 3D 텍스처 짓기. (원본 createColorLookupTexture, read_cube_color_lookup, read_strip_color_lookup 의 결과)
	/// - data 는 N x N x N 칸의 [빨강, 초록, 파랑] 출력 값이고 빨강 번호가 가장 빨리, 파랑 번호가 가장 늦게 바뀐다. (.cube 표 차례, 텍스처의 x 가 빨강, y 가 초록, z 가 파랑)
	/// - RGB16F 3D 텍스처(반정밀 실수, 0 ~ 1 밖의 값도 담는다)에 선형 거르기, 가장자리 붙임으로 올린다. 반정밀이라 1 부근 값의 간격은 1 / 2048 로 8 비트 화면 한 칸(1 / 255)보다 촘촘하다.
	/// - 다 쓰면 delete_color_lookup_texture 로 지운다. (지은 쪽이 지운다, 후처리의 destroy 는 지우지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `color_lookup`: size 가 2 ~ 256 이고 data 가 size x size x size x 3 개인 색 표.
	///
	/// # 돌려줌
	/// 색 표 3D 텍스처. 크기나 자료 수가 틀리거나 짓지 못하면 까닭 글.
	///
	/// # 예제
	/// 바꾸지 않는 항등 표(17 칸)를 지어 반만 섞기
	/// ```rust
	/// use vanilla::{GlContext, ColorLookup, PostProcessStack};
	///
	/// fn blend_identity_lookup(gl: &GlContext) -> Result<(), String> {
	/// 	let size = 17usize;
	/// 	let mut data = vec![0.0f32; size * size * size * 3];
	/// 	for blue_index in 0..size {
	/// 		for green_index in 0..size {
	/// 			for red_index in 0..size {
	/// 				let offset = (red_index + size * green_index + size * size * blue_index) * 3;
	/// 				data[offset] = red_index as f32 / (size - 1) as f32;
	/// 				data[offset + 1] = green_index as f32 / (size - 1) as f32;
	/// 				data[offset + 2] = blue_index as f32 / (size - 1) as f32;
	/// 			}
	/// 		}
	/// 	}
	/// 	let color_lookup = ColorLookup { size: size as i32, data, domain_minimum: [0.0; 3], domain_maximum: [1.0; 3], title: None };
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	let color_lookup_texture = post_process.create_color_lookup_texture(gl, &color_lookup)?;
	/// 	post_process.set_color_lookup(Some(color_lookup_texture), 0.5, None)?;
	/// 	post_process.set_color_lookup(None, 1.0, None)?;
	/// 	post_process.delete_color_lookup_texture(gl, Some(color_lookup_texture));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn create_color_lookup_texture(&self, gl: &GlContext, color_lookup: &ColorLookup) -> Result<GlTexture, String> {
		let size = color_lookup.size;
		if !(COLOR_LOOKUP_MINIMUM_SIZE..=COLOR_LOOKUP_MAXIMUM_SIZE).contains(&size) {
			return Err(format!("PostProcessStack::create_color_lookup_texture: size 는 2 ~ 256 의 정수여야 한다 ({})", size));
		}
		let value_count = (size as usize).pow(3) * 3;
		if color_lookup.data.len() != value_count {
			return Err(format!("PostProcessStack::create_color_lookup_texture: data 는 size x size x size x 3 = {} 개여야 한다", value_count));
		}
		let data_bytes = unsafe { std::slice::from_raw_parts(color_lookup.data.as_ptr() as *const u8, std::mem::size_of_val(color_lookup.data.as_slice())) };
		let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
		let descriptor = TextureDescriptor {
			shape: TextureShape::Volume(size as u32),
			initial_data: Some(TextureData { format: TextureFormat::Rgb32Float, image_list: &[data_bytes] }),
			..TextureDescriptor::new_plane("ColorLookup", TextureFormat::Rgb16Float, [size as u32, size as u32], sampler)
		};
		unsafe {
			// 한 줄이 4 바이트의 배수라 맞춤 4 로 올린다. (다른 값이 걸려 있어도 줄이 어긋나지 않게 잠깐 바꾼다)
			let unpack_alignment = gl.get_parameter_i32(glow::UNPACK_ALIGNMENT);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + COLOR_LOOKUP_TEXTURE_UNIT);
			let texture = gl.create_device_texture(&descriptor);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_3D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
			texture
		}
	}

	//==============================================================================
	/// 색 표 3D 텍스처 지우기. (원본 deleteColorLookupTexture, 지금 건 색 표면 먼저 뗀다, None 이면 하지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `texture`: create_color_lookup_texture 로 지은 텍스처.
	//==============================================================================
	pub fn delete_color_lookup_texture(&mut self, gl: &GlContext, texture: Option<GlTexture>) {
		let Some(texture) = texture else {
			return;
		};
		if self.color_lookup_texture == Some(texture) {
			self.color_lookup_texture = None;
		}
		gl.delete_device_texture(texture);
	}

	//==============================================================================
	/// 색 표 걸기. (원본 setColorLookup, None 이면 뗀다, 처음은 없음)
	/// - 합성에서 색 보정(밝기, 채도, 색조, 안개빛, 대비) 뒤, 가장자리 어둡게 앞의 화면 색 c(감마를 건 색)를 0 ~ 1 로 자르고 색 표로 바꿔, 자른 색과 세기만큼 섞는다. (HDR 길과 LDR 길이 같은 자리)
	///   색 표 좌표는 c x (N - 1) / N + 0.5 / N 이라 끝 칸의 가운데를 읽는다. GPU 의 3선형 거르기로 칸 사이를 섞는다.
	/// - `domain` 은 .cube 의 입력 범위다. (아래 끝, 위 끝, read_cube_color_lookup 결과의 domain_minimum, domain_maximum, None 이면 0 ~ 1) c 를 (c - 아래 끝) / (위 끝 - 아래 끝) 로 옮겨 읽는다.
	/// - 텍스처가 None 이거나 세기가 0 이면 걸지 않아 프로그램과 화면이 그대로다. 걸면 색 표를 읽는 합성 프로그램을 따로 짓는다. (처음 쓸 때)
	///
	/// # 인자
	/// - `texture`: create_color_lookup_texture 로 지은 색 표. (None 이면 뗀다)
	/// - `strength`: 섞는 세기. (0 ~ 1 로 자른다)
	/// - `domain`: 입력 범위 (아래 끝, 위 끝). (None 이면 0 ~ 1)
	///
	/// # 돌려줌
	/// 아래 끝이 위 끝보다 작지 않으면 까닭 글. (그때는 아무것도 바꾸지 않는다)
	///
	/// # 예제
	/// .cube 글의 색 표를 80 % 세기로 걸기
	/// ```rust
	/// use vanilla::{read_cube_color_lookup, GlContext, PostProcessStack};
	///
	/// fn apply_cube_lookup(gl: &GlContext, cube_text: &str) -> Result<(), String> {
	/// 	let color_lookup = read_cube_color_lookup(cube_text)?;
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	let color_lookup_texture = post_process.create_color_lookup_texture(gl, &color_lookup)?;
	/// 	post_process.set_color_lookup(Some(color_lookup_texture), 0.8, Some((color_lookup.domain_minimum, color_lookup.domain_maximum)))?;
	/// 	assert_eq!(post_process.get_color_lookup_texture(), Some(color_lookup_texture));
	/// 	assert_eq!(post_process.get_color_lookup_strength(), 0.8);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_color_lookup(&mut self, texture: Option<GlTexture>, strength: f64, domain: Option<([f64; 3], [f64; 3])>) -> Result<(), String> {
		let (domain_minimum, domain_maximum) = domain.unwrap_or(([0.0; 3], [1.0; 3]));
		let mut scale = [1.0; 3];
		let mut offset = [0.0; 3];
		for channel_index in 0..3 {
			let domain_range = domain_maximum[channel_index] - domain_minimum[channel_index];
			if !(domain_range > 0.0) {
				return Err(String::from("PostProcessStack::set_color_lookup: domain_minimum 이 domain_maximum 보다 작아야 한다"));
			}
			scale[channel_index] = 1.0 / domain_range;
			offset[channel_index] = -domain_minimum[channel_index] / domain_range;
		}
		self.color_lookup_texture = texture;
		self.color_lookup_strength = strength.clamp(0.0, 1.0);
		self.color_lookup_scale = scale;
		self.color_lookup_offset = offset;
		Ok(())
	}

	//==============================================================================
	/// 건 색 표 반환. (원본 getColorLookupTexture)
	///
	/// # 돌려줌
	/// 색 표 3D 텍스처. 없으면 None.
	//==============================================================================
	pub fn get_color_lookup_texture(&self) -> Option<GlTexture> {
		self.color_lookup_texture
	}

	//==============================================================================
	/// 색 표 섞는 세기 반환. (원본 getColorLookupStrength)
	///
	/// # 돌려줌
	/// 세기. (0 ~ 1)
	//==============================================================================
	pub fn get_color_lookup_strength(&self) -> f64 {
		self.color_lookup_strength
	}

	/// 이번 합성에 색 표를 거는지. (텍스처가 있고 세기가 0 보다 클 때, 원본 isColorLookupApplied)
	fn is_color_lookup_applied(&self) -> bool {
		self.color_lookup_texture.is_some() && self.color_lookup_strength > 0.0
	}

	/// 이번 합성 프로그램의 이름과 정의. (톤매핑 곡선과 색 표와 알파 출력에 맞는 것, 정의가 없으면 빈 이름 = 생성 때 지은 기본 프로그램, LDR 길은 곡선을 가르지 않는다)
	fn read_composite_define_list(&self) -> Vec<&'static str> {
		let mut define_list = Vec::new();
		if self.use_float_color {
			if let Some(tone_mapping_define) = self.tone_mapping.read_define_name() {
				define_list.push(tone_mapping_define);
			}
		}
		if self.is_color_lookup_applied() {
			define_list.push("TOON_COLOR_LOOKUP");
		}
		if self.is_alpha_output_enabled {
			define_list.push(ALPHA_OUTPUT_DEFINE);
		}
		define_list
	}

	/// 이번 합성 프로그램이 표에 있게 하기. (원본 readCompositePass, 기본 밖의 것은 처음 쓸 때 짓는다) 짓지 못하면 알리고 false.
	fn ensure_composite_pass(&self, gl: &GlContext, pass_key: &str, define_list: &[&str]) -> bool {
		if self.composite_pass_table.borrow().contains_key(pass_key) {
			return true;
		}
		let composite_source = if define_list.contains(&ALPHA_OUTPUT_DEFINE) { read_composite_alpha_fragment_shader() } else { COMPOSITE_FRAGMENT_SHADER.to_string() };
		match FullscreenPass::create_named(gl, &format!("PostProcessStack/composite {}", define_list.join(" ")), &add_color_space_define(&add_composite_defines(&composite_source, define_list), self.color_space)) {
			Ok(composite_pass) => {
				self.composite_pass_table.borrow_mut().insert(pass_key.to_string(), composite_pass);
				true
			}
			Err(message) => {
				eprintln!("[PostProcessStack] 합성 프로그램({})을 짓지 못해 기본 합성으로 그렸다: {}", pass_key, message);
				false
			}
		}
	}

	//==============================================================================
	/// 렌즈 글레어(별빛 줄) 설정. (원본 setGlare, 기본 꺼짐, 켜면 블룸의 밝은 곳에서 줄 수만큼의 방향으로 빛줄기를 뻗어 블룸 판에 얹는다)
	/// - 정석: 붕괴3rd 의 렌즈 글레어(Unite Tokyo 2018 발표 48 쪽 "Image Space Glare", "Lens glare", "Star streak", https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd)
	/// - 셈은 Kawase 2003 GDC 발표 "Frame Buffer Postprocessing Effects in DOUBLE-S.T.E.A.L (Wreckless)" 의 Light streak 꼴이다.
	///   (발표 자료 http://www.daionet.gr.jp/~masa/archives/GDC2003_DSTEAL.ppt 의 "b = 4^(n-1)", "color weight[s] = a^(b*s)", "a: attenuation(about ~0.9-0.95)", "n=2 or 3 for good results", "2, 4, 6 or 8 directions")
	///   씬을 1/4 해상도로 줄이며 블룸 문턱(기본 블룸은 set_bloom 의 시작과 끝, 다단 블룸은 set_bloom_levels 의 문턱과 무릎)으로 밝은 곳을 뽑고,
	///   줄마다 pass_count 번 방향 흐림을 건다. n 번째 패스는 b = 4^(n-1) 텍셀 걸음으로 표본 넷(s = 0 ~ 3)을 읽어 무게 attenuation^(b x s) 로 더한다.
	///   패스를 거듭하면 한 줄은 0 ~ 4^pass_count - 1 텍셀 거리 d 마다 무게 attenuation^d 가 된다. (패스 3 이면 64 텍셀, 1/4 해상도라 씬 판 화소로 약 256)
	///   발표 자료는 무게를 나누지 않고 8 비트 판에 그려 패스마다 1 에서 잘린 뒤 끝에 세기를 곱한다. 여기는 실수 판에서 밝기가 터지지 않게 패스마다 무게를 그 합으로 나눈다.
	///   (줄의 꼴은 같고 상수 배만 다르다, 한 줄의 빛 양이 밝은 곳의 빛 양과 같다) 줄들을 더해 strength / streak_count 를 곱해(DirectX SDK HDRLighting 처럼 줄을 평균) 블룸 판에 더한다.
	///   그래서 strength 는 밝은 곳 빛 가운데 줄로 가는 몫이고, 줄 수를 바꿔도 줄 전체의 밝기는 같다. 합성에서 블룸 세기(set_bloom)를 같이 곱한다.
	/// - 줄 방향은 화면 오른쪽이 0, 시계 반대쪽이 + 인 라디안이다. 줄 i 는 밝은 점에서 rotation + 2π x i / streak_count 쪽으로 뻗는다. (4 줄 기본은 오른쪽, 위, 왼쪽, 아래의 십자)
	/// - 블룸을 끄면(set_bloom 의 켜기 false 나 세기 0) 글레어도 그리지 않는다. 블룸 판에 얹고 블룸 문턱을 같이 쓰기 때문이다.
	/// - 글레어 판은 씬 판과 같은 정밀도다. (HDR 길은 RGBA16F 라 밝은 곳의 1 을 넘는 밝기가 줄 길이로 이어진다, 밝을수록 줄이 멀리까지 보인다) LDR 길은 RGBA8 이다.
	///   더하는 블룸 판이 RGBA8(기본 블룸)이면 얹은 값은 1 에서 잘린다.
	/// - 줄 길이는 1/4 해상도 텍셀로 정해져 있어 씬 판이 클수록(해상도 배율, 화면 크기) 화면에 견준 줄이 짧아진다. (Kawase 원식 그대로) 대각 줄은 쌍선형 읽기로 조금 넓고 흐리다.
	/// - 비용: 뽑기 1 패스, 줄 x 패스(기본 4 x 3 = 12) 패스, 얹기 1 패스(블룸 판 크기). 줄 패스는 1/4 해상도(씬 판 화소의 1/16)에서 표본 넷이다.
	///   타일 GPU 는 패스 수가 아프다. 합성 프로그램과 샘플러는 그대로다. 끄면(기본) 패스와 판을 쓰지 않고 화면이 바이트까지 그대로다.
	/// - 줄 수와 패스 수는 정수로 반올림해 한도 안에 넣고, 감쇠는 0 ~ 1, 세기는 0 이상으로 자른다. 수가 아닌 칸은 기본값이다. (`GlareSettings::default()` 에서 바꿀 칸만 고친다)
	/// - 줄 수와 패스 수는 엔진이 있으면 품질 항목 GlareStreakCount, GlarePassCount 를 따른다. 준 값이 지금 값(get_glare)과 다르면 그 항목은 따르지 않고 준 값을 쓴다.
	///   켬과 세기만 바꾸고 줄 수와 패스 수는 단계에 맡기려면 `..post_process.get_glare()` 로 채운다. (다음 begin 에서 단계 값이 다시 걸린다)
	///
	/// # 인자
	/// - `glare`: 글레어 설정.
	///
	/// # 예제
	/// 밝은 점에 여섯 줄 별빛 걸기
	/// ```rust
	/// use vanilla::{GlContext, GlareSettings, PostProcessStack};
	///
	/// fn add_star_glare(gl: &GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	post_process.set_bloom(true, 0.8, 0.9, 1.6);
	/// 	post_process.set_glare(GlareSettings { is_enabled: true, streak_count: 6, pass_count: 3, attenuation: 0.95, strength: 0.5, rotation: std::f64::consts::PI / 12.0 });
	/// 	assert_eq!(post_process.get_glare().streak_count, 6);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_glare(&mut self, glare: GlareSettings) {
		let previous_glare = self.glare.get();
		let next_glare = read_glare_settings(glare);
		if next_glare.streak_count != previous_glare.streak_count {
			self.clear_quality_following(QualityItem::GlareStreakCount);
		}
		if next_glare.pass_count != previous_glare.pass_count {
			self.clear_quality_following(QualityItem::GlarePassCount);
		}
		self.glare.set(next_glare);
	}

	//==============================================================================
	/// 글레어 줄 수와 패스 수에 품질 값 걸기. (따르는 칸만, 원본 applyGlareQuality)
	//==============================================================================
	fn apply_glare_quality(&self, quality_values: &QualityValues) {
		let mut glare = self.glare.get();
		if self.is_quality_following(QualityItem::GlareStreakCount) {
			glare.streak_count = read_glare_streak_count(quality_values.glare_streak_count);
		}
		if self.is_quality_following(QualityItem::GlarePassCount) {
			glare.pass_count = read_glare_pass_count(quality_values.glare_pass_count);
		}
		self.glare.set(glare);
	}

	//==============================================================================
	/// 렌즈 글레어 설정 반환. (원본 getGlare)
	///
	/// # 돌려줌
	/// 다듬은 설정.
	///
	/// # 예제
	/// 한도 밖의 값이 다듬어진 것 보기
	/// ```rust
	/// use vanilla::{GlContext, GlareSettings, PostProcessStack};
	///
	/// fn read_clamped_glare(gl: &GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	post_process.set_glare(GlareSettings { is_enabled: true, streak_count: 12, pass_count: 2, ..GlareSettings::default() });
	/// 	let glare = post_process.get_glare();
	/// 	assert_eq!((glare.streak_count, glare.pass_count, glare.attenuation), (8, 2, 0.95));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_glare(&self) -> GlareSettings {
		self.glare.get()
	}

	/// 이번 프레임에 글레어를 그릴지. (켰고 세기가 0 보다 크며, 블룸이 켜져 블룸 세기가 0 보다 클 때, 원본 isGlareDrawn)
	fn is_glare_drawn(&self) -> bool {
		let glare = self.glare.get();
		glare.is_enabled && glare.strength > 0.0 && self.is_bloom_enabled && self.bloom_strength > 0.0
	}

	/// 글레어 세 패스가 있게 하기. (원본 readGlarePasses, 처음 그릴 때 짓는다) 짓지 못하면 알리고 false.
	fn ensure_glare_passes(&self, gl: &GlContext) -> bool {
		if self.glare_passes.borrow().is_none() {
			let created = (|| -> Result<GlarePasses, String> {
				Ok(GlarePasses { extract_pass: FullscreenPass::new(gl, GLARE_EXTRACT_FRAGMENT_SHADER)?, streak_pass: FullscreenPass::new(gl, GLARE_STREAK_FRAGMENT_SHADER)?, add_pass: FullscreenPass::new(gl, GLARE_ADD_FRAGMENT_SHADER)? })
			})();
			match created {
				Ok(glare_passes) => {
					*self.glare_passes.borrow_mut() = Some(glare_passes);
				}
				Err(message) => {
					eprintln!("[PostProcessStack] 글레어 패스를 짓지 못해 그리지 않았다: {}", message);
					return false;
				}
			}
		}
		true
	}

	/// 글레어 패스와 판이 그 크기로 있게 하기. (원본 readGlarePasses, readGlareTarget, 패스는 처음 그릴 때 짓고, 판은 정밀도가 같으면 크기만 맞추고 다르면 다시 짓는다) 짓지 못하면 알리고 false.
	fn ensure_glare_resources(&self, gl: &GlContext, width: i32, height: i32) -> bool {
		if !self.ensure_glare_passes(gl) {
			return false;
		}
		let use_float_color = self.use_float_color;
		let mut glare_target = self.glare_target.borrow_mut();
		if let Some(existing_target) = glare_target.as_mut() {
			if existing_target.use_float_color == use_float_color {
				if existing_target.width != width || existing_target.height != height {
					let resized = existing_target.source_render_target.resize(gl, width, height).and_then(|_| existing_target.work_render_target_list[0].resize(gl, width, height)).and_then(|_| existing_target.work_render_target_list[1].resize(gl, width, height)).and_then(|_| existing_target.sum_render_target.resize(gl, width, height));
					if let Err(message) = resized {
						eprintln!("[PostProcessStack] 글레어 판 크기를 바꾸지 못해 그리지 않았다: {}", message);
						return false;
					}
					existing_target.width = width;
					existing_target.height = height;
				}
				return true;
			}
		}
		if let Some(mut old_target) = glare_target.take() {
			old_target.source_render_target.destroy(gl);
			old_target.work_render_target_list[0].destroy(gl);
			old_target.work_render_target_list[1].destroy(gl);
			old_target.sum_render_target.destroy(gl);
		}
		let create_render_target = || RenderTarget::new(gl, width, height, false, Some(RenderTargetOptions { use_float_color, ..RenderTargetOptions::default() }));
		let created = (|| -> Result<GlareTarget, String> {
			Ok(GlareTarget { source_render_target: create_render_target()?, work_render_target_list: [create_render_target()?, create_render_target()?], sum_render_target: create_render_target()?, width, height, use_float_color })
		})();
		match created {
			Ok(new_target) => {
				*glare_target = Some(new_target);
				true
			}
			Err(message) => {
				eprintln!("[PostProcessStack] 글레어 판을 짓지 못해 그리지 않았다: {}", message);
				false
			}
		}
	}

	//==============================================================================
	// 글레어 그리기. (원본 drawGlare, 밝은 곳 뽑기 → 줄마다 방향 흐림 패스 → 블룸 판에 더하기 섞기, set_glare 머리말의 셈)
	// - 부수 효과: 깊이 시험을 끄고, TEXTURE0 을 활성으로, 프레임버퍼 바인드와 뷰포트가 바뀐다. 섞기는 끄고 섞기 함수는 앞의 것으로 돌린다.
	//==============================================================================
	fn draw_glare(&self, gl: &GlContext, scene_texture: Option<GlTexture>, bloom_render_target: &RenderTarget) {
		let glare = self.glare.get();
		let scene_width = self.scene_render_target.get_width();
		let scene_height = self.scene_render_target.get_height();
		if !self.ensure_glare_resources(gl, (scene_width >> 2).max(1), (scene_height >> 2).max(1)) {
			return;
		}
		let glare_passes = self.glare_passes.borrow();
		let glare_target = self.glare_target.borrow();
		let (Some(passes), Some(target)) = (glare_passes.as_ref(), glare_target.as_ref()) else {
			return;
		};
		let (blend_source_rgb, blend_destination_rgb, blend_source_alpha, blend_destination_alpha) = unsafe {
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			let blend_state = (crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_RGB) as u32, crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_RGB) as u32, crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_ALPHA) as u32, crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_ALPHA) as u32);
			crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE);
			blend_state
		};

		// 1. 밝은 곳 뽑기. (씬 → 1/4 해상도, 블룸 문턱)
		let source_render_target = &target.source_render_target;
		source_render_target.bind(gl);
		unsafe {
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
		}
		let extract_pass = &passes.extract_pass;
		extract_pass.use_program(gl);
		unsafe {
			gl.uniform_1_i32(extract_pass.get_uniform_location(gl, "sceneTexture").as_ref(), 0);
			gl.uniform_2_f64(extract_pass.get_uniform_location(gl, "sceneTexel").as_ref(), 1.0 / scene_width as f64, 1.0 / scene_height as f64);
			if self.multi_level_bloom_effect.borrow().is_some() {
				gl.uniform_3_f64(extract_pass.get_uniform_location(gl, "thresholdSettings").as_ref(), self.bloom_threshold, self.bloom_knee, 1.0);
			}
			else {
				gl.uniform_3_f64(extract_pass.get_uniform_location(gl, "thresholdSettings").as_ref(), self.bloom_threshold_start, self.bloom_threshold_end, 0.0);
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, scene_texture);
		}
		extract_pass.draw(gl);

		// 2. 줄 합 판 비우기.
		let sum_render_target = &target.sum_render_target;
		sum_render_target.bind(gl);
		unsafe {
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
		}

		// 3. 줄마다 패스. (마지막 패스는 줄 합 판에 더하기 섞기로)
		let streak_pass = &passes.streak_pass;
		streak_pass.use_program(gl);
		unsafe {
			gl.uniform_1_i32(streak_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
		}
		let sample_step_location = streak_pass.get_uniform_location(gl, "sampleStep");
		let sample_weights_location = streak_pass.get_uniform_location(gl, "sampleWeights");
		let streak_count = glare.streak_count;
		let pass_count = glare.pass_count;
		let attenuation = glare.attenuation;
		let source_texture = source_render_target.get_color_texture(0);
		for streak_index in 0..streak_count {
			let angle = glare.rotation + std::f64::consts::PI * 2.0 * streak_index as f64 / streak_count as f64;
			let direction_u = angle.cos() / target.width as f64;
			let direction_v = angle.sin() / target.height as f64;
			let mut read_texture = source_texture;
			let mut step_length = 1.0f64;
			for pass_index in 0..pass_count {
				let is_last_pass = pass_index == pass_count - 1;
				let write_render_target = if is_last_pass { sum_render_target } else { &target.work_render_target_list[(pass_index & 1) as usize] };
				write_render_target.bind(gl);
				unsafe {
					if is_last_pass {
						crate::core::glstatecache::enable(gl, glow::BLEND);
					}
					else {
						crate::core::glstatecache::disable(gl, glow::BLEND);
						gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
					}
					gl.uniform_2_f64(sample_step_location.as_ref(), direction_u * step_length, direction_v * step_length);
					let second_weight = attenuation.powf(step_length);
					let third_weight = attenuation.powf(step_length * 2.0);
					let fourth_weight = attenuation.powf(step_length * 3.0);
					let weight_scale = 1.0 / (1.0 + second_weight + third_weight + fourth_weight);
					gl.uniform_4_f64(sample_weights_location.as_ref(), weight_scale, second_weight * weight_scale, third_weight * weight_scale, fourth_weight * weight_scale);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, read_texture);
				}
				streak_pass.draw(gl);
				read_texture = write_render_target.get_color_texture(0);
				step_length *= GLARE_SAMPLE_COUNT;
			}
		}

		// 4. 블룸 판에 얹기. (쌍선형으로 키워 더하기 섞기)
		bloom_render_target.bind(gl);
		unsafe {
			crate::core::glstatecache::enable(gl, glow::BLEND);
		}
		let add_pass = &passes.add_pass;
		add_pass.use_program(gl);
		unsafe {
			gl.uniform_1_i32(add_pass.get_uniform_location(gl, "glareTexture").as_ref(), 0);
			gl.uniform_1_f64(add_pass.get_uniform_location(gl, "glareStrength").as_ref(), glare.strength / streak_count as f64);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, sum_render_target.get_color_texture(0));
		}
		add_pass.draw(gl);
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func_separate(gl, blend_source_rgb, blend_destination_rgb, blend_source_alpha, blend_destination_alpha);
		}
	}

	//==============================================================================
	/// 씬 판을 푼 뒤 멀티샘플 판을 버릴지 설정. (기본 false, RenderTarget::set_multisample_discarded_after_resolve 를 씬 판에 건다, 원본 setMultisampleDiscardedAfterResolve)
	/// - true 면 end 가 멀티샘플 씬 판을 텍스처로 푼 뒤 invalidate_framebuffer 로 푼 색(과 깊이 텍스처를 쓰면 깊이)을 버린다. 다시 지은 씬 판에도 남는다.
	/// - 기기에 따라 버리기가 오히려 프레임마다 시간을 붙인 일이 있어 기본은 꺼짐이다. 기기에서 켜고 끈 프레임 시간을 재어 이득일 때만 켠다.
	/// - 데스크톱 GL 은 4.3 이상이나 GL_ARB_invalidate_subdata 가 있을 때, GL ES 는 3.0 이상일 때만 버린다. (없으면 켜도 아무 일도 하지 않는다)
	///
	/// # 인자
	/// - `is_discarded`: 버리면 true.
	///
	/// # 예제
	/// 멀티샘플 씬 판을 푼 뒤 버리기
	/// ```rust,no_run
	/// use vanilla::{PostProcessStack, PostProcessStackOptions};
	///
	/// fn discard_scene_samples(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new_with_options(gl, 640, 360, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
	/// 	post_process.set_multisample_discarded_after_resolve(true);
	/// 	assert!(post_process.get_scene_render_target().is_multisample_discarded_after_resolve());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_multisample_discarded_after_resolve(&mut self, is_discarded: bool) {
		self.is_multisample_discarded_after_resolve = is_discarded;
		self.scene_render_target.set_multisample_discarded_after_resolve(is_discarded);
	}

	//==============================================================================
	/// 씬 판을 푼 뒤 멀티샘플 판을 버리는지 반환. (원본 isMultisampleDiscardedAfterResolve)
	///
	/// # 돌려줌
	/// 버리면 true.
	//==============================================================================
	pub fn is_multisample_discarded_after_resolve(&self) -> bool {
		self.is_multisample_discarded_after_resolve
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 따르는 항목: PostProcessMsaaSampleCount, Fxaa, AmbientOcclusion, AmbientOcclusionMethod, AmbientOcclusionResolutionScale, BloomHighPrecision, BloomResolutionScale, BloomMaximumIterationCount, Hdr, GlareStreakCount, GlarePassCount. 다른 항목은 무시한다.
	/// - true 면 다음 begin 에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	/// - Hdr 은 생성 때만 읽는다. (실행 중에 바꿔도 지금 씬 판은 그대로, 다음에 짓는 후처리부터 걸린다)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 게임이 고른 표본 수를 다시 품질 단계에 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, PostProcessStack};
	///
	/// fn follow_post_process_quality(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 640, 360)?;
	/// 	post_process.set_sample_count(gl, 4)?;
	/// 	assert!(!post_process.is_quality_following(QualityItem::PostProcessMsaaSampleCount));
	/// 	post_process.set_quality_following(QualityItem::PostProcessMsaaSampleCount, true);
	/// 	assert!(post_process.is_quality_following(QualityItem::PostProcessMsaaSampleCount));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		let item_bit = read_quality_following_bit(item);
		if item_bit == 0 {
			return;
		}
		if is_following {
			self.quality_following_mask.set(self.quality_following_mask.get() | item_bit);
			self.applied_quality_change_serial.set(None);
		}
		else {
			self.clear_quality_following(item);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		let item_bit = read_quality_following_bit(item);
		item_bit != 0 && self.quality_following_mask.get() & item_bit != 0
	}

	//==============================================================================
	/// 품질 항목 따름 끄기. (설정 함수가 부른다)
	//==============================================================================
	fn clear_quality_following(&self, item: QualityItem) {
		self.quality_following_mask.set(self.quality_following_mask.get() & !read_quality_following_bit(item));
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, begin 이 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다)
	/// - 판을 다시 짓다 실패하면 알리고 앞의 판으로 그린다. (그 번호는 건 것으로 쳐 프레임마다 다시 짓지 않는다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self, gl: &GlContext) {
		if self.quality_following_mask.get() == 0 {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		if let Err(error) = self.apply_quality_values(gl, &quality_values) {
			eprintln!("[PostProcessStack] 품질 단계를 걸다 판을 짓지 못했다: {}", error);
		}
	}

	//==============================================================================
	/// 따르는 항목에 품질 값 걸기. (원본 applyQualitySettings, 생성과 follow_quality_settings 가 쓴다, Hdr 은 생성 때 따로 읽는다)
	//==============================================================================
	fn apply_quality_values(&self, gl: &GlContext, quality_values: &QualityValues) -> Result<(), String> {
		if self.is_quality_following(QualityItem::PostProcessMsaaSampleCount) {
			self.apply_sample_count(gl, quality_values.post_process_msaa_sample_count)?;
		}
		if self.is_quality_following(QualityItem::Fxaa) {
			self.is_fxaa_enabled.set(quality_values.fxaa);
		}
		let is_ambient_occlusion_following = self.is_quality_following(QualityItem::AmbientOcclusion);
		let is_ambient_occlusion_resolution_following = self.is_quality_following(QualityItem::AmbientOcclusionResolutionScale);
		if is_ambient_occlusion_following || is_ambient_occlusion_resolution_following {
			let mut ambient_occlusion = self.ambient_occlusion.get();
			if is_ambient_occlusion_following {
				ambient_occlusion.is_enabled = quality_values.ambient_occlusion;
				self.quality_ambient_occlusion.set(Some(quality_values.ambient_occlusion));
			}
			if is_ambient_occlusion_resolution_following && quality_values.ambient_occlusion_resolution_scale.is_finite() {
				ambient_occlusion.resolution_scale = quality_values.ambient_occlusion_resolution_scale.clamp(0.25, 1.0);
			}
			self.ambient_occlusion.set(ambient_occlusion);
		}
		if self.is_quality_following(QualityItem::AmbientOcclusionMethod) {
			self.ambient_occlusion_method.set(quality_values.ambient_occlusion_method);
		}
		if self.is_quality_following(QualityItem::DepthRim) {
			self.quality_depth_rim.set(Some(quality_values.depth_rim));
		}
		if self.is_quality_following(QualityItem::ScreenSpaceReflection) {
			self.quality_screen_reflection.set(Some(quality_values.screen_space_reflection));
		}
		let mut screen_reflection = self.screen_reflection.get();
		if self.is_quality_following(QualityItem::ScreenSpaceReflectionResolutionScale) {
			screen_reflection.resolution_scale = quality_values.screen_space_reflection_resolution_scale;
		}
		if self.is_quality_following(QualityItem::ScreenSpaceReflectionStepCount) {
			screen_reflection.maximum_steps = quality_values.screen_space_reflection_step_count;
		}
		self.screen_reflection.set(screen_reflection);
		if self.is_quality_following(QualityItem::BloomHighPrecision) {
			self.bloom_effect.borrow_mut().set_use_float_color(gl, quality_values.bloom_high_precision && self.use_float_color)?;
		}
		if self.is_quality_following(QualityItem::BloomResolutionScale) {
			self.apply_bloom_resolution_scale(gl, quality_values.bloom_resolution_scale)?;
		}
		if self.is_quality_following(QualityItem::BloomMaximumIterationCount) {
			self.apply_bloom_maximum_iteration_count(gl, quality_values.bloom_maximum_iteration_count)?;
		}
		self.apply_glare_quality(quality_values);
		Ok(())
	}

	//==============================================================================
	/// 지금 설정이 그릴 때 쓸 프로그램을 그리지 않고 미리 짓기. (원본 prewarm, 유니티 ShaderVariantCollection.WarmUp, 언리얼 PSO 미리 캐시 꼴)
	/// - 처음 쓸 때 짓던 것을 앞당긴다. 품질 단계를 따르는 항목은 지금 품질 값을 먼저 건다. (begin 과 같다) 이미 지은 것과 생성 때 짓는 것(기본 합성, 블룸, 다단 블룸)은 칸에 넣지 않는다.
	///   칸: 톤매핑 곡선과 색 표에 맞는 합성, FXAA(켰거나 후처리 뒤 그리기가 있을 때), 후처리 뒤 그리기의 옮기기(FXAA 를 끄고 후처리 뒤 그리기가 있을 때),
	///   글레어 셋(블룸과 함께 켰을 때), 모서리 어둠 셋(켰을 때, 지금 셈 방식의 것), 캡슐 가림 패스(캡슐 가림이 걸렸을 때, GTAO 를 켰으면 캡슐을 곱한 키우기, 껐으면 캡슐만 쓰는 패스),
	///   깊이 림(켰을 때), 화면 공간 반사(켰을 때, 배율이 1 보다 작으면 셋, 1 이면 둘), 재질의 텍스처를 따르는 화면 공간 반사(켜고 options 로 줬을 때 같은 수), 모서리 어둠과 깊이 림과 화면 공간 반사의 미리 그리기(GTAO 나 캡슐 가림이나 깊이 림이나 화면 공간 반사가 걸리고 options 로 줬을 때).
	///   (원본은 기본 블룸의 넓게 읽는 밝은 곳 뽑기도 칸으로 짓는다. 러스트 BloomEffect 는 해상도 배율을 걸 때 그것을 지어 둔다)
	/// - 칸은 걸음마다 SHADER_PREWARM_FINISH_PER_STEP 개까지 그 자리에서 짓는다. (전체 화면 패스는 작아 병렬 컴파일에 맡기지 않는다) 걷는 쪽은 이 후처리다.
	///   ShaderProgramPrewarmGroup 에 넣으면 그 update 의 시간 예산 안에서 짓는다.
	/// - 다 짓기 전에 그려도 된다. 아직 안 지은 것은 그릴 때 짓는다. (화면은 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (품질 값을 걸 때 쓴다)
	/// - `options`: 지금 상태로는 알 수 없는 것. (PostProcessStackPrewarmOptions::default() 는 모두 아님)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. (step, wait 의 걷는 쪽은 이 후처리)
	///
	/// # 예제
	/// FXAA 와 글레어를 켠 후처리를 첫 프레임 앞에 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{GlareSettings, PostProcessStack, PostProcessStackPrewarmOptions};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	post_process.set_fxaa(true, 0.5);
	/// 	post_process.set_glare(GlareSettings { is_enabled: true, ..GlareSettings::default() });
	/// 	let mut prewarm = post_process.prewarm(gl, PostProcessStackPrewarmOptions::default());
	/// 	prewarm.wait(gl, &mut post_process);
	/// 	assert!(prewarm.is_ready());
	/// 	assert_eq!(prewarm.get_progress(), 1.0);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm(&self, gl: &GlContext, options: PostProcessStackPrewarmOptions) -> ShaderProgramPrewarm {
		self.follow_quality_settings(gl);
		let is_after_post_process_drawn = options.is_after_post_process_drawn || !self.after_post_process_pass_list.borrow().is_empty();
		let is_fxaa_enabled = self.is_fxaa_enabled.get();
		let is_ambient_occlusion_enabled = self.ambient_occlusion.get().is_enabled;
		let is_capsule_occlusion_applied = self.is_capsule_occlusion_applied();
		let mut unit_list = Vec::new();
		let composite_pass_key = self.read_composite_define_list().join(" ");
		if !composite_pass_key.is_empty() && !self.composite_pass_table.borrow().contains_key(&composite_pass_key) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_COMPOSITE));
		}
		if self.get_fxaa_pass_slot().borrow().is_none() && (is_fxaa_enabled || is_after_post_process_drawn) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_FXAA));
		}
		if self.get_after_post_process_copy_pass_slot().borrow().is_none() && is_after_post_process_drawn && !is_fxaa_enabled {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_AFTER_POST_PROCESS_COPY));
		}
		if self.glare_passes.borrow().is_none() && self.is_glare_drawn() {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_GLARE));
		}
		let is_light_ambient_occlusion = self.ambient_occlusion_method.get() == AmbientOcclusionMethod::Light;
		let ambient_occlusion_passes = if is_light_ambient_occlusion { &self.light_ambient_occlusion_passes } else { &self.ambient_occlusion_passes };
		if ambient_occlusion_passes.is_none() && is_ambient_occlusion_enabled {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_AMBIENT_OCCLUSION));
		}
		let capsule_occlusion_upsample_pass = if is_light_ambient_occlusion { &self.light_capsule_occlusion_upsample_pass } else { &self.capsule_occlusion_upsample_pass };
		if is_capsule_occlusion_applied && (if is_ambient_occlusion_enabled { capsule_occlusion_upsample_pass.is_none() } else { self.capsule_occlusion_pass.is_none() }) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_CAPSULE_OCCLUSION));
		}
		if self.depth_rim_pass.is_none() && self.is_depth_rim_enabled() {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_DEPTH_RIM));
		}
		if self.is_screen_reflection_enabled() && !self.screen_reflection_effect.as_ref().is_some_and(|effect| effect.is_built(self.screen_reflection.get().resolution_scale < 1.0, false)) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_SCREEN_REFLECTION));
		}
		if self.is_screen_reflection_enabled() && options.is_screen_reflection_textured && !self.screen_reflection_effect.as_ref().is_some_and(|effect| effect.is_built(self.screen_reflection.get().resolution_scale < 1.0, true)) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_TEXTURED_SCREEN_REFLECTION));
		}
		if self.is_subsurface_scattering_enabled() && !self.subsurface_scattering_pass.as_ref().is_some_and(|subsurface_scattering_pass| subsurface_scattering_pass.is_built()) {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_SUBSURFACE_SCATTERING));
		}
		if self.ambient_occlusion_prepass.is_none() && (is_ambient_occlusion_enabled || is_capsule_occlusion_applied || self.is_depth_rim_enabled() || self.is_screen_reflection_enabled()) && options.is_ambient_occlusion_prepass_drawn {
			unit_list.push(ShaderProgramKey::create_prewarm_unit(PREWARM_UNIT_AMBIENT_OCCLUSION_PREPASS));
		}
		ShaderProgramPrewarm::new(unit_list)
	}

	//==============================================================================
	/// 씬 렌더 타겟. (다른 후처리를 끼울 때)
	///
	/// # 돌려줌
	/// 씬을 그리는 렌더 타겟. (해상도 배율이나 표본 수를 바꾸면 다시 지어질 수 있다)
	//==============================================================================
	pub fn get_scene_render_target(&self) -> &RenderTarget {
		&self.scene_render_target
	}

	//==============================================================================
	/// 지우기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		self.scene_render_target.destroy(gl);
		self.bloom_effect.get_mut().destroy(gl);
		if let Some(mut multi_level_bloom_effect) = self.multi_level_bloom_effect.get_mut().take() {
			multi_level_bloom_effect.destroy(gl);
		}
		self.before_post_process_pass_list.get_mut().clear();
		self.composite_pass.destroy(gl);
		for (_, composite_pass) in self.composite_pass_table.get_mut().drain() {
			composite_pass.destroy(gl);
		}
		self.color_lookup_texture = None;
		if let Some(mut glare_target) = self.glare_target.get_mut().take() {
			glare_target.source_render_target.destroy(gl);
			glare_target.work_render_target_list[0].destroy(gl);
			glare_target.work_render_target_list[1].destroy(gl);
			glare_target.sum_render_target.destroy(gl);
		}
		if let Some(glare_passes) = self.glare_passes.get_mut().take() {
			glare_passes.extract_pass.destroy(gl);
			glare_passes.streak_pass.destroy(gl);
			glare_passes.add_pass.destroy(gl);
		}
		if let Some(fxaa_pass) = self.fxaa_pass.get_mut().take() {
			fxaa_pass.destroy(gl);
		}
		if let Some(fxaa_alpha_pass) = self.fxaa_alpha_pass.get_mut().take() {
			fxaa_alpha_pass.destroy(gl);
		}
		if let Some(mut finish_render_target) = self.finish_render_target.get_mut().take() {
			finish_render_target.destroy(gl);
		}
		self.delete_ambient_occlusion_target(gl);
		for passes in [self.ambient_occlusion_passes.take(), self.light_ambient_occlusion_passes.take()].into_iter().flatten() {
			for pass in passes.iter() {
				pass.destroy(gl);
			}
		}
		for capsule_occlusion_pass in [self.capsule_occlusion_upsample_pass.take(), self.light_capsule_occlusion_upsample_pass.take(), self.capsule_occlusion_pass.take()].into_iter().flatten() {
			capsule_occlusion_pass.destroy(gl);
		}
		if let Some(depth_rim_pass) = self.depth_rim_pass.take() {
			depth_rim_pass.destroy(gl);
		}
		if let Some(depth_rim_strength_texture) = self.depth_rim_strength_texture.take() {
			gl.delete_device_texture(depth_rim_strength_texture);
		}
		if let Some(mut effect) = self.screen_reflection_effect.take() {
			effect.destroy(gl);
		}
		if let Some(mut subsurface_scattering_pass) = self.subsurface_scattering_pass.take() {
			subsurface_scattering_pass.destroy(gl);
		}
		if let Some(mut prepass) = self.ambient_occlusion_prepass.take() {
			prepass.destroy(gl);
		}
		if let Some(framebuffer) = self.after_post_process_framebuffer.take() {
			gl.delete_device_render_target(framebuffer);
		}
		self.after_post_process_attachment.set(None);
		if let Some((depth_renderbuffer, _, _)) = self.after_post_process_depth_renderbuffer.take() {
			gl.delete_device_surface(depth_renderbuffer);
		}
		if let Some(copy_pass) = self.after_post_process_copy_pass.get_mut().take() {
			copy_pass.destroy(gl);
		}
		if let Some(copy_alpha_pass) = self.after_post_process_copy_alpha_pass.get_mut().take() {
			copy_alpha_pass.destroy(gl);
		}
		self.after_post_process_pass_list.get_mut().clear();
	}

	//==============================================================================
	/// 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, 톤매핑 뒤 화면 색을 내는 곡선을 가른다)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 모서리 어둠(화면 공간 AO) 설정. (원본 setAmbientOcclusion, 기본 꺼짐, 켜면 draw_ambient_occlusion 이 셈하고 몸 셰이더가 바탕빛에 곱한다)
	/// - 부르면 품질 항목 AmbientOcclusion, AmbientOcclusionResolutionScale 을 따르지 않고 이 값을 쓴다. 꼴만 정하고 켬과 해상도는 단계에 맡기려면 set_ambient_occlusion_parameters.
	///
	/// # 인자
	/// - `is_enabled`: 켤지.
	/// - `intensity`: 세기. (0 ~ 1 로 자름, 원본 기본 0.5)
	/// - `radius`: 가리는 것을 찾는 반지름. (월드 길이, 0.0001 이상, 원본 기본 0.5)
	/// - `resolution_scale`: 셈하는 판의 해상도 배율. (0.25 ~ 1 로 자름, 원본 기본 0.5)
	/// - `direct_lighting_strength`: 직접 빛(해, 채움빛, 점광의 확산과 반사광)에 미치는 몫. (0 ~ 1 로 자름, 원본 기본 0 이면 바탕빛에만)
	///
	/// # 예제
	/// 바깥선 없는 장면에 모서리 어둠을 켜고 그리기 줄에 맡기기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, ToonDrawOptions, ToonDrawQueue, ToonMesh, PostProcessStack, ToonRenderer};
	///
	/// fn draw_room(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, room_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.5);
	/// 	assert_eq!(post_process.get_ambient_occlusion_direct_lighting_strength(), 0.5);
	/// 	post_process.begin(gl, [0.1, 0.1, 0.12]);
	/// 	{
	/// 		let mut queue = ToonDrawQueue::new();
	/// 		queue.set_post_process(Some(&mut *post_process));
	/// 		queue.add_mesh(room_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw_with_matrices(gl, renderer, view_matrix, projection_matrix);
	/// 	}
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion(&mut self, is_enabled: bool, intensity: f64, radius: f64, resolution_scale: f64, direct_lighting_strength: f64) {
		self.clear_quality_following(QualityItem::AmbientOcclusion);
		self.clear_quality_following(QualityItem::AmbientOcclusionResolutionScale);
		self.ambient_occlusion.set(AmbientOcclusionSettings {
			is_enabled,
			intensity: intensity.clamp(0.0, 1.0),
			radius: radius.max(0.0001),
			resolution_scale: resolution_scale.clamp(0.25, 1.0),
			direct_lighting_strength: direct_lighting_strength.clamp(0.0, 1.0),
		});
	}

	//==============================================================================
	/// 모서리 어둠 꼴 설정. (세기, 반지름, 직접 빛 몫만, 켬과 해상도 배율은 그대로 둔다, 원본 setAmbientOcclusionParameters)
	/// - 켬과 해상도 배율은 품질 항목 AmbientOcclusion, AmbientOcclusionResolutionScale 이 정하고 꼴은 게임이 정할 때 쓴다. (부르는 것으로 따름을 끄지 않는다)
	/// - set_ambient_occlusion 은 켬과 해상도까지 한 번에 받아 그 두 항목의 따름을 끈다.
	///
	/// # 인자
	/// - `intensity`: 세기. (0 ~ 1 로 자름)
	/// - `radius`: 가리는 것을 찾는 반지름. (월드 길이, 0.0001 이상)
	/// - `direct_lighting_strength`: 직접 빛에 미치는 몫. (0 ~ 1 로 자름)
	///
	/// # 예제
	/// 켬은 품질 단계에 맡기고 꼴만 정하기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, PostProcessStack};
	///
	/// fn shape_ambient_occlusion(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 640, 360)?;
	/// 	post_process.set_ambient_occlusion_parameters(0.7, 0.4, 0.3);
	/// 	assert!(post_process.is_quality_following(QualityItem::AmbientOcclusion));
	/// 	assert_eq!(post_process.get_ambient_occlusion().intensity, 0.7);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_parameters(&mut self, intensity: f64, radius: f64, direct_lighting_strength: f64) {
		let ambient_occlusion = self.ambient_occlusion.get();
		self.ambient_occlusion.set(AmbientOcclusionSettings {
			is_enabled: ambient_occlusion.is_enabled,
			intensity: intensity.clamp(0.0, 1.0),
			radius: radius.max(0.0001),
			resolution_scale: ambient_occlusion.resolution_scale,
			direct_lighting_strength: direct_lighting_strength.clamp(0.0, 1.0),
		});
	}

	//==============================================================================
	/// 모서리 어둠 설정 반환. (원본 getAmbientOcclusion)
	///
	/// # 돌려줌
	/// 설정. (AmbientOcclusionSettings, 베낀 것)
	//==============================================================================
	pub fn get_ambient_occlusion(&self) -> AmbientOcclusionSettings {
		self.ambient_occlusion.get()
	}

	//==============================================================================
	/// 모서리 어둠의 셈 방식 설정. (원본 setAmbientOcclusionMethod, 기본 Standard, 켬과 세기와 반지름과 해상도 배율은 그대로 쓴다)
	/// - Light 는 폰에 맞춘 가벼운 방식이다. 기본 방식과 같은 지평선 적분(GTAO)을 칸마다 표본 48 개가 아니라 6 개로 셈하고, 깊이만 보는 흐림 한 번과 선형으로 한 번 읽는 키우기로 끝낸다.
	///   폰과 태블릿에서 모서리 어둠을 켠 값이 기본 방식의 4분의 1 ~ 3분의 1 이다. (원본의 웹 판을 잰 값) 어두운 정도는 비슷하고, 번지는 끝이 조금 덜 매끈하다. 반지름을 크게 주면(1 쯤) 옅은 얼룩이 보인다.
	/// - 결과 텍스처의 꼴이 같아 몸 셰이더, 색, 다중 반사, 직접 빛 몫, 캡슐 가림은 어느 방식에서나 같게 걸린다. 처음 값이면 프로그램과 화면이 그대로다.
	/// - 부르면 품질 항목 AmbientOcclusionMethod 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `method`: 셈 방식.
	///
	/// # 예제
	/// 폰에서는 가벼운 방식으로 셈하기
	/// ```rust,no_run
	/// use vanilla::{AmbientOcclusionMethod, PostProcessStack, QualityItem};
	///
	/// fn use_light_ambient_occlusion(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 640, 360)?;
	/// 	post_process.set_ambient_occlusion(true, 0.8, 0.5, 0.5, 0.0);
	/// 	post_process.set_ambient_occlusion_method(AmbientOcclusionMethod::Light);
	/// 	assert_eq!(post_process.get_ambient_occlusion_method(), AmbientOcclusionMethod::Light);
	/// 	assert!(!post_process.is_quality_following(QualityItem::AmbientOcclusionMethod));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_method(&mut self, method: AmbientOcclusionMethod) {
		self.clear_quality_following(QualityItem::AmbientOcclusionMethod);
		self.ambient_occlusion_method.set(method);
	}

	//==============================================================================
	/// 모서리 어둠의 셈 방식 반환. (원본 getAmbientOcclusionMethod)
	///
	/// # 돌려줌
	/// 셈 방식.
	//==============================================================================
	pub fn get_ambient_occlusion_method(&self) -> AmbientOcclusionMethod {
		self.ambient_occlusion_method.get()
	}

	//==============================================================================
	/// 모서리 어둠이 직접 빛에 미치는 몫 반환. (원본 getAmbientOcclusionDirectLightingStrength, set_ambient_occlusion 의 다섯째 인자, 그리기 줄이 렌더러에 건다)
	///
	/// # 돌려줌
	/// 0 ~ 1.
	//==============================================================================
	pub fn get_ambient_occlusion_direct_lighting_strength(&self) -> f64 {
		self.ambient_occlusion.get().direct_lighting_strength
	}

	//==============================================================================
	/// 모서리 어둠 판을 셀지. (원본 isAmbientOcclusionEnabled, GTAO 를 켰거나 캡슐 가림이 걸렸으면 true)
	/// - 그리기 줄은 이것으로 선의 판(없으면 미리 그리기), draw_ambient_occlusion, 몸의 모서리 어둠 프로그램을 고른다. GTAO 만의 켬은 get_ambient_occlusion().is_enabled.
	///
	/// # 돌려줌
	/// set_ambient_occlusion 으로 켰거나 is_capsule_occlusion_applied 면 true.
	//==============================================================================
	pub fn is_ambient_occlusion_enabled(&self) -> bool {
		self.mark_reachable_features(); // 묻는 것은 켜졌으면 그리려는 것이다. (끈 품질로 적으면 여기서 그친다)
		self.ambient_occlusion.get().is_enabled || self.is_capsule_occlusion_applied()
	}

	//==============================================================================
	/// 캐릭터 캡슐 가림 설정. (원본 setCapsuleOcclusion, 언리얼 Capsule Shadows 의 캡슐 간접 가림 갈래, 기본 없음)
	/// - 캐릭터를 뼈 자리의 캡슐로 보고 둘레 바닥과 벽을 엷게 어둡힌다. 캡슐은 월드 자리이고 게임이 뼈 자리로 프레임마다 다시 건다. (8 개까지, 넘는 것은 버린다)
	/// - 셈: 캡슐마다 선분에서 화소와 가장 가까운 점 c, d = c - p, a = clamp(dot(n, d / |d|), 0, 1) x (r / |d|)^2 x (1 - smoothstep(최대 x 0.5, 최대, |d|)),
	///   보임 = 캡슐마다 clamp(1 - a x 세기, 0, 1) 의 곱이다. 구 가림 해석식(Quilez 2006 <https://iquilezles.org/articles/sphereao/>)을 캡슐로 넓힌 근사라 짐작이다. (셈 원문은 못 찾았다)
	///   최대 거리 밖의 화소는 보임이 정확히 1 이라 화면이 그대로다. 캡슐 표면 자체(노멀이 캡슐 바깥을 보는 곳)는 내적이 0 이라 어둡히지 않는다.
	/// - 자리: 모서리 어둠의 키우기 패스가 화소의 자리(깊이와 역투영)와 노멀(선의 판)로 캡슐 보임을 곱해 모서리 어둠 판에 쓴다. (결과 = 세기를 건 GTAO 보임 x 캡슐 보임)
	///   GTAO 를 끄고(set_ambient_occlusion(false, ..)) 캡슐만 걸면 같은 판에 캡슐 보임만 쓰는 패스 하나를 그린다. 몸 셰이더는 그대로이고 직접 빛 몫(set_ambient_occlusion, set_ambient_occlusion_parameters 의 셋째 인자)을 같이 쓴다.
	/// - 품질 항목 AmbientOcclusion 을 따르는 동안은 그 단계가 모서리 어둠을 끄면(Low, Medium) 캡슐 가림도 끈다. 엔진이 없으면 늘 건다.
	///   단계와 상관없이 걸려면 set_quality_following(QualityItem::AmbientOcclusion, false) 나 set_ambient_occlusion 으로 그 항목의 따름을 끈다.
	/// - None 이나 빈 캡슐 목록이면 끈다. 끄면 프로그램과 화면이 그대로다. 안에 베껴 두므로 프레임마다 불러도 처음 뒤로는 새로 잡지 않는다.
	///
	/// # 인자
	/// - `capsule_occlusion`: 캡슐 가림. (None 이면 끔, 세기는 0 ~ 1 로, 반지름은 0 이상으로, 최대 거리는 0.0001 이상으로 자름)
	///
	/// # 예제
	/// 캐릭터 다리와 몸의 캡슐을 프레임마다 걸기
	/// ```rust,no_run
	/// use vanilla::{OcclusionCapsule, CapsuleOcclusion, PostProcessStack};
	///
	/// fn apply_capsules(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut post_process = PostProcessStack::new(gl, 320, 180)?;
	/// 	let capsule_occlusion = CapsuleOcclusion {
	/// 		capsules: vec![
	/// 			OcclusionCapsule { start: [-0.15, 0.1, 0.0], end: [-0.15, 0.8, 0.0], radius: 0.12 },
	/// 			OcclusionCapsule { start: [0.15, 0.1, 0.0], end: [0.15, 0.8, 0.0], radius: 0.12 },
	/// 			OcclusionCapsule { start: [0.0, 0.9, 0.0], end: [0.0, 1.4, 0.0], radius: 0.25 },
	/// 		],
	/// 		strength: 0.8,
	/// 		..CapsuleOcclusion::default()
	/// 	};
	/// 	post_process.set_capsule_occlusion(Some(&capsule_occlusion));
	/// 	assert!(post_process.is_ambient_occlusion_enabled());
	/// 	assert_eq!(post_process.get_capsule_occlusion().capsules.len(), 3);
	/// 	post_process.set_capsule_occlusion(None);
	/// 	assert!(!post_process.is_ambient_occlusion_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_capsule_occlusion(&mut self, capsule_occlusion: Option<&CapsuleOcclusion>) {
		let capsule_list = &mut self.capsule_occlusion.capsules;
		capsule_list.clear();
		if let Some(source) = capsule_occlusion {
			for capsule in source.capsules.iter().take(CAPSULE_OCCLUSION_MAXIMUM_COUNT) {
				capsule_list.push(OcclusionCapsule { start: capsule.start, end: capsule.end, radius: capsule.radius.max(0.0) });
			}
		}
		let (strength, maximum_distance) = match capsule_occlusion {
			Some(source) if !capsule_list.is_empty() => {
				(source.strength, source.maximum_distance.map(|maximum_distance| maximum_distance.max(0.0001)))
			}
			_ => {
				(1.0, None)
			}
		};
		self.capsule_occlusion.strength = strength.clamp(0.0, 1.0);
		self.capsule_occlusion.maximum_distance = maximum_distance;
	}

	//==============================================================================
	/// 캐릭터 캡슐 가림 설정 반환. (원본 getCapsuleOcclusion)
	///
	/// # 돌려줌
	/// 설정. (꺼졌으면 빈 목록, maximum_distance 가 None 이면 캡슐마다 반지름 x 4)
	//==============================================================================
	pub fn get_capsule_occlusion(&self) -> &CapsuleOcclusion {
		&self.capsule_occlusion
	}

	//==============================================================================
	/// 캐릭터 캡슐 가림이 이번 프레임에 걸리는지. (원본 isCapsuleOcclusionApplied, 캡슐이 있고, 품질 항목 AmbientOcclusion 을 따르는 동안은 그 단계가 모서리 어둠을 켰을 때)
	///
	/// # 돌려줌
	/// 걸리면 true.
	//==============================================================================
	pub fn is_capsule_occlusion_applied(&self) -> bool {
		!self.capsule_occlusion.capsules.is_empty() && (!self.is_quality_following(QualityItem::AmbientOcclusion) || self.quality_ambient_occlusion.get() != Some(false))
	}

	//==============================================================================
	/// 모서리 어둠의 색 설정. (원본 setAmbientOcclusionColor, 다 가린 곳의 색, 기본 검정, 애니메이션 채색처럼 가린 곳을 그늘 색으로 물들인다)
	/// - 몸이 바탕빛에 곱하는 값이 보임 A 대신 mix(색, 1, A) 가 된다. 검정이면 A 그대로다. 직접 빛 몫이 있으면 직접 빛에는 1 - 몫 x (1 - 그 값) 을 곱한다.
	/// - 모서리 어둠과 캡슐 가림이 같은 판을 쓰므로 둘 다에 걸린다. 그리기 줄(DrawQueue3D::set_post_process)이 렌더러에 걸고 푼다. 그리기 줄 없이 그리면 ToonRenderer::set_ambient_occlusion_color 로 건다.
	/// - 다중 반사(set_ambient_occlusion_multi_bounce)를 켜면 그것이 먼저다. 검정에 다중 반사 끔이면 프로그램과 화면이 그대로다.
	///
	/// # 인자
	/// - `color`: [r, g, b] 선형 색. (채널마다 0 ~ 1 로 자른다)
	///
	/// # 예제
	/// 발밑의 어둠을 보랏빛으로
	/// ```rust,no_run
	/// use vanilla::PostProcessStack;
	///
	/// fn tint_occlusion(post_process: &mut PostProcessStack) {
	/// 	post_process.set_ambient_occlusion(true, 0.8, 0.5, 0.5, 0.0);
	/// 	post_process.set_ambient_occlusion_color([0.2, 0.12, 0.3]);
	/// 	assert_eq!(post_process.get_ambient_occlusion_color(), [0.2, 0.12, 0.3]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_color(&mut self, color: [f64; 3]) {
		self.ambient_occlusion_color = read_ambient_occlusion_color_value(color);
	}

	//==============================================================================
	/// 모서리 어둠의 색 반환. (원본 getAmbientOcclusionColor)
	///
	/// # 돌려줌
	/// [r, g, b] 선형 색.
	//==============================================================================
	pub fn get_ambient_occlusion_color(&self) -> [f64; 3] {
		self.ambient_occlusion_color
	}

	//==============================================================================
	/// 모서리 어둠의 다중 반사 설정. (원본 setAmbientOcclusionMultiBounce, 기본 꺼짐, 가린 곳에서 다시 튀는 빛을 바탕색으로 셈한다)
	/// - 몸이 바탕빛에 곱하는 값이 max(A, G(A, ρ)) 가 된다. G(A, ρ) = a A³ - b A² + c A, a = 2.0404 ρ - 0.3324, b = 4.7951 ρ - 0.6417, c = 2.7552 ρ + 0.6903 이고 ρ 는 화소의 바탕색이다.
	///   (모서리 어둠과 같은 논문, Jimenez 외 2016 식 33, <https://www.activision.com/cdn/research/Practical_Real_Time_Strategies_for_Accurate_Indirect_Occlusion_NEW%20VERSION_COLOR.pdf>)
	///   밝은 바탕색은 덜 어두워지고 색이 진한 바탕은 가린 곳이 제 색으로 물든다. 어두운 바탕색은 거의 그대로다.
	/// - 켜면 set_ambient_occlusion_color 의 색은 쓰지 않는다.
	///
	/// # 인자
	/// - `is_enabled`: 켤지.
	///
	/// # 예제
	/// 밝은 벽이 만나는 모서리를 덜 탁하게
	/// ```rust,no_run
	/// use vanilla::PostProcessStack;
	///
	/// fn brighten_corners(post_process: &mut PostProcessStack) {
	/// 	post_process.set_ambient_occlusion(true, 0.8, 0.5, 0.5, 0.0);
	/// 	post_process.set_ambient_occlusion_multi_bounce(true);
	/// 	assert!(post_process.is_ambient_occlusion_multi_bounce());
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_multi_bounce(&mut self, is_enabled: bool) {
		self.is_ambient_occlusion_multi_bounce = is_enabled;
	}

	//==============================================================================
	/// 모서리 어둠의 다중 반사를 켰는지 반환. (원본 isAmbientOcclusionMultiBounce)
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_ambient_occlusion_multi_bounce(&self) -> bool {
		self.is_ambient_occlusion_multi_bounce
	}

	//==============================================================================
	/// 깊이 림 설정. (원본 setDepthRim, 캐릭터 윤곽 안쪽에 화면에서 일정한 폭의 밝은 테, 기본 꺼짐)
	/// - 화소에서 보기 노멀이 화면에서 기운 쪽으로 폭(픽셀)만큼 간 자리의 깊이가 문턱보다 더 멀면 그 화소가 테다. 물체의 크기나 카메라와의 거리가 달라도 폭이 같다. 정면을 보는 평평한 면에는 테가 없다.
	///   몸 셰이더의 림(ToonLightResponse::set_rim_light)은 노멀과 시선의 각으로 정해 면이 평평할수록 넓어지고, 이것은 깊이로 정해 폭이 고르다.
	/// - 셈: 옮긴 자리 = 화소 + n.xy / max(|n.xy|, 0.5) x 폭, 떨어진 정도 = min(깊이(옮긴 자리) - 깊이(화소), 옮긴 자리의 접평면에서 화소까지의 거리), 림 = smoothstep(문턱, 문턱 x 1.5, 떨어진 정도),
	///   빛 몫 = mix(1, smoothstep(0, 0.3, dot(보기 노멀 xy, 화면에 내린 빛 쪽)), light_direction_amount), 씬 += 색 x 세기 x 림 x 빛 몫 x 그리기의 depth_rim_strength.
	///   접평면 거리는 이어진 면을 거른다. 깊이 차만 보면 비스듬히 보는 먼 바닥이 통째로 테가 되고, 둥근 면을 가까이서 보면 테가 넓어진다.
	/// - 노멀과 깊이는 재질의 DepthNormals 패스가 그리는 선의 판(ScreenOutline 의 판)이다. 화면 바깥선이나 모서리 어둠과 같이 쓰면 그 판을 다시 쓰고, 없으면 그리기 줄이 get_ambient_occlusion_prepass 로 그 판만 그린다.
	///   그 판이 없으면(그리기 줄에 맡기지도 draw_depth_rim 을 부르지도 않으면) 그리지 않고 한 번 알린다. 그 판에 없는 것(비치는 것, SkinnedModel 처럼 콜백이 그린 것)에는 테가 생기지 않고, 테를 셀 때 빈 곳으로 본다.
	/// - 그리는 자리: 불투명한 몸과 하늘 뒤, 바깥선과 비치는 것 앞에 씬 판에 더하기 섞기로 그린다. 바깥선 위에는 테가 서지 않고, 앞에 있는 비치는 것과 판에 없는 불투명한 것에 가린다. 톤매핑 앞이라 밝은 테는 블룸을 받는다.
	/// - 폭은 출력 픽셀이다. 해상도 배율(set_resolution_scale)을 낮춰도 화면에서 같은 폭이고, 선의 판에서 한 화소 밑으로는 내리지 않는다.
	/// - 그리기마다의 세기는 그리기 줄에 담을 때 꼴 depth_rim_strength(0 ~ 1, 기본 1)로 준다. 배경은 0 으로 둔다. 그리기 줄 없이 그리면 set_depth_rim_line_strength 로 선 번호에 준다.
	/// - 알파 출력(set_alpha_output)을 켰으면 덮은 몫만큼만 더하고 알파는 바꾸지 않는다.
	/// - 엔진이 있으면 품질 항목 DepthRim 이 거짓인 단계(Low)에서는 켜도 그리지 않는다. 단계와 상관없이 그리려면 set_quality_following(QualityItem::DepthRim, false).
	/// - 비용: 전체 화면 패스 하나, 화소마다 판 읽기 넷까지. 바깥선도 모서리 어둠도 없는 장면이면 DepthNormals 패스가 더 든다. 끄면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `depth_rim`: 깊이 림. (DepthRimSettings::default() 면 끔)
	///
	/// # 예제
	/// 캐릭터의 해 쪽 윤곽에만 테 두르기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DepthRimSettings, DrawQueue3D, Matrix4, PostProcessStack, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_character(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, floor_mesh: &ToonMesh, character_mesh: &ToonMesh, camera: &Camera3D) {
	/// 	post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, width: 3.0, color: [1.0, 0.9, 0.7], strength: 0.8, light_direction_amount: 1.0, ..DepthRimSettings::default() });
	/// 	assert!(post_process.is_depth_rim_enabled());
	/// 	post_process.begin(gl, [0.05, 0.05, 0.08]);
	/// 	{
	/// 		let mut queue = DrawQueue3D::new();
	/// 		queue.set_post_process(Some(&mut *post_process));
	/// 		queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { depth_rim_strength: 0.0, ..ToonDrawOptions::default() });
	/// 		queue.add_mesh(character_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw(gl, renderer, camera);
	/// 	}
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_depth_rim(&mut self, depth_rim: &DepthRimSettings) {
		self.depth_rim = read_depth_rim_settings(depth_rim);
	}

	//==============================================================================
	/// 깊이 림 설정 반환. (원본 getDepthRim)
	///
	/// # 돌려줌
	/// 다듬은 설정.
	//==============================================================================
	pub fn get_depth_rim(&self) -> DepthRimSettings {
		self.depth_rim
	}

	//==============================================================================
	/// 깊이 림을 그릴지. (원본 isDepthRimEnabled, 켰고 폭과 세기가 0 보다 크며, 품질 항목 DepthRim 을 따르는 동안은 그 단계가 거짓이 아닐 때)
	/// - 그리기 줄은 이것으로 선의 판을 그릴지와 draw_depth_rim 을 부를지를 고른다.
	///
	/// # 돌려줌
	/// 그리면 true.
	//==============================================================================
	pub fn is_depth_rim_enabled(&self) -> bool {
		let depth_rim = &self.depth_rim;
		depth_rim.is_enabled && depth_rim.width > 0.0 && depth_rim.strength > 0.0 && (!self.is_quality_following(QualityItem::DepthRim) || self.quality_depth_rim.get() != Some(false))
	}

	//==============================================================================
	/// 선 번호 하나의 깊이 림 세기 설정. (원본 setDepthRimLineStrength, 0 ~ 1, 8 비트로 담는다, 처음은 모든 번호가 1)
	/// - 그리기 줄은 그리기 꼴의 depth_rim_strength 를 그 그리기의 선 번호(line_id, 없으면 담은 차례)에 걸고 그린 뒤 되돌린다. 같은 번호를 나눠 쓰는 그리기는 세기도 나눠 쓴다. (나중에 담은 것)
	/// - 그리기 줄 없이 선의 판을 그리는 게임과, 인스턴스 버퍼의 instanceLineId 칸으로 번호를 주는 그리기는 이것으로 번호에 바로 준다.
	/// - 표는 선 번호 전부를 덮는 128 x 128 찾기 텍스처다. (화면 바깥선의 set_line_color 와 같은 꼴, 모두 1 이면 읽지 않는다)
	///
	/// # 인자
	/// - `line_id`: 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID. (범위 밖이면 하지 않는다)
	/// - `strength`: 세기 0 ~ 1.
	///
	/// # 예제
	/// 그리기 줄 없이 바닥의 테 끄기
	/// ```rust,no_run
	/// use vanilla::{DepthRimSettings, Matrix4, PostProcessStack, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_without_queue(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, floor_mesh: &ToonMesh, box_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Result<(), String> {
	/// 	let identity = Matrix4::create_identity();
	/// 	post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, ..DepthRimSettings::default() });
	/// 	post_process.set_depth_rim_line_strength(1, 0.0);
	/// 	assert_eq!((post_process.get_depth_rim_line_strength(1), post_process.get_depth_rim_line_strength(2)), (0.0, 1.0));
	/// 	post_process.begin(gl, [0.0, 0.0, 0.0]);
	/// 	let prepass = post_process.get_ambient_occlusion_prepass(gl)?;
	/// 	if prepass.begin_line_ids(gl, view_matrix, projection_matrix) {
	/// 		prepass.draw_mesh(gl, floor_mesh, &identity, 1, Default::default());
	/// 		prepass.draw_mesh(gl, box_mesh, &identity, 2, Default::default());
	/// 		prepass.end_line_ids(gl);
	/// 	}
	/// 	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	/// 	renderer.draw_mesh(gl, floor_mesh, &identity, ToonDrawOptions::default());
	/// 	renderer.draw_mesh(gl, box_mesh, &identity, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	let sun_direction = renderer.get_light_set().get_light_environment().get_sun_direction();
	/// 	assert!(post_process.draw_depth_rim_with_prepass(gl, view_matrix, projection_matrix, Some(sun_direction)));
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_depth_rim_line_strength(&mut self, line_id: u32, strength: f64) {
		if !(1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) {
			return;
		}
		let table = self.depth_rim_strength_table.get_or_insert_with(|| vec![255; (LINE_STRENGTH_TABLE_WIDTH * LINE_STRENGTH_TABLE_WIDTH) as usize]);
		let value = (strength.clamp(0.0, 1.0) * 255.0).round() as u8;
		let previous_value = table[line_id as usize];
		if previous_value == value {
			return;
		}
		if previous_value == 255 {
			self.depth_rim_strength_count += 1;
		}
		else if value == 255 {
			self.depth_rim_strength_count -= 1;
		}
		table[line_id as usize] = value;
		self.is_depth_rim_strength_dirty = true;
	}

	//==============================================================================
	/// 선 번호 하나의 깊이 림 세기 반환. (원본 getDepthRimLineStrength)
	///
	/// # 인자
	/// - `line_id`: 선 번호.
	///
	/// # 돌려줌
	/// 세기 0 ~ 1. (8 비트로 담은 값, 준 적 없거나 범위 밖이면 1)
	//==============================================================================
	pub fn get_depth_rim_line_strength(&self, line_id: u32) -> f64 {
		match self.depth_rim_strength_table.as_ref() {
			Some(table) if (1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) => {
				table[line_id as usize] as f64 / 255.0
			}
			_ => {
				1.0
			}
		}
	}

	//==============================================================================
	/// 선 번호마다의 깊이 림 세기 비우기. (원본 clearDepthRimLineStrengths, 모든 번호가 1 로 돌아간다)
	//==============================================================================
	pub fn clear_depth_rim_line_strengths(&mut self) {
		if self.depth_rim_strength_count == 0 {
			return;
		}
		if let Some(table) = self.depth_rim_strength_table.as_mut() {
			table.fill(255);
		}
		self.depth_rim_strength_count = 0;
		self.is_depth_rim_strength_dirty = true;
	}

	//==============================================================================
	/// 미리 그리기의 선의 판으로 깊이 림 그리기. (draw_depth_rim 에 get_ambient_occlusion_prepass 의 선의 판을 준 것과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	/// - `sun_direction`: 해가 비추는 방향. (draw_depth_rim 과 같다)
	///
	/// # 돌려줌
	/// 그렸으면 true.
	//==============================================================================
	pub fn draw_depth_rim_with_prepass(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4, sun_direction: Option<[f64; 3]>) -> bool {
		let prepass = self.ambient_occlusion_prepass.take();
		let is_drawn = self.draw_depth_rim(gl, prepass.as_ref().and_then(|prepass| prepass.get_line_target()), view_matrix, projection_matrix, sun_direction);
		self.ambient_occlusion_prepass = prepass;
		is_drawn
	}

	//==============================================================================
	/// 깊이 림 그리기. (원본 drawDepthRim, 지금 묶인 씬 판과 뷰포트에 더하기 섞기로, 꺼졌으면 아무것도 하지 않는다, set_depth_rim 머리말)
	/// - begin 뒤 불투명한 몸을 다 그리고, 바깥선(ScreenOutline::draw_outline)과 비치는 것 앞에 부른다. 그리기 줄에 맡겼으면(DrawQueue3D::set_post_process) 줄이 부른다.
	/// - 프로그램, 버텍스 어레이, 고른 유닛, 섞기, 깊이, 면 버리기, 가위 상태는 부르기 전으로 돌린다. 유닛 0 ~ 2 의 2D 텍스처 묶음은 푼다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `line_target`: ScreenOutline::get_line_target() 의 결과. (None 이면 그리지 않고 한 번 알린다)
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬. (원근이나 직교)
	/// - `sun_direction`: 해가 비추는 방향. ([x, y, z], 설정의 light_direction 이 없을 때 쓴다, None 이면 둘 다 없을 때 빛 쪽을 가리지 않는다)
	///
	/// # 돌려줌
	/// 그렸으면 true.
	///
	/// # 예제
	/// 화면 바깥선의 선의 판으로 그리기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, PostProcessStack, ScreenOutline};
	///
	/// fn draw_rim(gl: &vanilla::GlContext, post_process: &mut PostProcessStack, outline: &mut ScreenOutline, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	let is_drawn = post_process.draw_depth_rim(gl, outline.get_line_target(), view_matrix, projection_matrix, Some([-0.4, -1.0, -0.3]));
	/// 	assert_eq!(is_drawn, post_process.is_depth_rim_enabled());
	/// 	outline.draw_outline(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_depth_rim(&mut self, gl: &GlContext, line_target: Option<&LineTarget>, view_matrix: &Matrix4, projection_matrix: &Matrix4, sun_direction: Option<[f64; 3]>) -> bool {
		if !self.is_depth_rim_enabled() {
			return false;
		}
		let Some(line_target) = line_target else {
			self.warn_missing_depth_rim_target();
			return false;
		};
		self.is_depth_rim_drawn.set(true);
		if !self.ensure_depth_rim_pass(gl) {
			return false;
		}
		let depth_rim = self.depth_rim;
		unsafe {
			let mut viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			let previous_program = crate::graphics3d::read_program_binding(gl);
			let previous_vertex_array = crate::graphics3d::read_vertex_array_binding(gl);
			let previous_active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
			let previous_depth_mask = crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK);
			let previous_depth_function = crate::core::glstatecache::get_parameter_i32(gl, glow::DEPTH_FUNC) as u32;
			let previous_blend_function = [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA].map(|name| crate::core::glstatecache::get_parameter_i32(gl, name) as u32);
			let capability_list = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE].map(|capability| (capability, crate::core::glstatecache::is_enabled(gl, capability)));
			let line_strength_texture = if self.depth_rim_strength_count > 0 { self.upload_depth_rim_strength_table(gl) } else { None };
			let Some(pass) = self.depth_rim_pass.as_ref() else {
				return false;
			};
			pass.use_program(gl);
			for (unit, (name, texture)) in [("lineTexture", Some(line_target.line_texture)), ("depthTexture", Some(line_target.depth_texture)), ("lineStrengthTexture", line_strength_texture)].into_iter().enumerate() {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit as u32);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, texture);
				gl.uniform_1_i32(pass.get_uniform_location(gl, name).as_ref(), unit as i32);
			}
			let view_elements = view_matrix.get_elements();
			let projection_elements = projection_matrix.get_elements();
			let inverse_projection_matrix = Matrix4::create_inverse(projection_matrix);
			gl.uniform_1_f32(pass.get_uniform_location(gl, "lineStrengthEnabled").as_ref(), if line_strength_texture.is_some() { 1.0 } else { 0.0 });
			gl.uniform_matrix_4_f32_slice(pass.get_uniform_location(gl, "inverseProjectionMatrix").as_ref(), false, &inverse_projection_matrix.elements);
			gl.uniform_matrix_3_f32_slice(pass.get_uniform_location(gl, "viewRotation").as_ref(), false, &[view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]]);
			gl.uniform_4_f32(pass.get_uniform_location(gl, "projectionDepthRow").as_ref(), projection_elements[2], projection_elements[6], projection_elements[10], projection_elements[14]);
			gl.uniform_4_f32(pass.get_uniform_location(gl, "projectionRow").as_ref(), projection_elements[3], projection_elements[7], projection_elements[11], projection_elements[15]);
			// 폭은 출력 픽셀이라 해상도 배율과 선의 판의 몫을 곱해 선의 판 화소로 바꾼다. (한 화소 밑으로는 내리지 않는다)
			let scene_width = depth_rim.width * self.resolution_scale;
			gl.uniform_2_f64(pass.get_uniform_location(gl, "rimOffset").as_ref(), (scene_width * line_target.width as f64 / viewport[2].max(1) as f64).max(1.0), (scene_width * line_target.height as f64 / viewport[3].max(1) as f64).max(1.0));
			gl.uniform_1_f64(pass.get_uniform_location(gl, "rimThreshold").as_ref(), depth_rim.threshold);
			// 빛 쪽(비추는 방향의 반대)을 보기 회전으로 돌려 화면에 내린다. (빛이 시선과 나란하면 화면에서 쪽이 없어 0)
			let light_direction = depth_rim.light_direction.or(sun_direction);
			let mut screen_direction = [0.0f64; 2];
			if let Some(light_direction) = light_direction {
				let element = |index: usize| view_elements[index] as f64;
				let view_x = -(element(0) * light_direction[0] + element(4) * light_direction[1] + element(8) * light_direction[2]);
				let view_y = -(element(1) * light_direction[0] + element(5) * light_direction[1] + element(9) * light_direction[2]);
				let screen_length = (view_x * view_x + view_y * view_y).sqrt();
				if screen_length > 0.000001 {
					screen_direction = [view_x / screen_length, view_y / screen_length];
				}
			}
			gl.uniform_2_f64(pass.get_uniform_location(gl, "rimLightDirection").as_ref(), screen_direction[0], screen_direction[1]);
			gl.uniform_4_f64(pass.get_uniform_location(gl, "rimColor").as_ref(), depth_rim.color[0] * depth_rim.strength, depth_rim.color[1] * depth_rim.strength, depth_rim.color[2] * depth_rim.strength, if light_direction.is_some() { depth_rim.light_direction_amount } else { 0.0 });
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::depth_mask(gl, false);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::enable(gl, glow::BLEND);
			// 알파를 나르면 덮은 몫을 곱해 더한다. (빈 곳과 멀티샘플 가장자리의 빈 표본에는 더하지 않는다) 알파는 늘 그대로다.
			crate::core::glstatecache::blend_func_separate(gl, if self.is_alpha_output_enabled { glow::DST_ALPHA } else { glow::ONE }, glow::ONE, glow::ZERO, glow::ONE);
			pass.draw(gl);
			for unit in [2u32, 1, 0] {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::blend_func_separate(gl, previous_blend_function[0], previous_blend_function[1], previous_blend_function[2], previous_blend_function[3]);
			crate::core::glstatecache::depth_mask(gl, previous_depth_mask);
			crate::core::glstatecache::depth_func(gl, previous_depth_function);
			for (capability, is_enabled) in capability_list {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
				else {
					crate::core::glstatecache::disable(gl, capability);
				}
			}
			crate::core::glstatecache::use_program(gl, previous_program);
			gl.set_device_vertex_input(previous_vertex_array);
			crate::core::glstatecache::active_texture(gl, previous_active_texture);
		}
		true
	}

	//==============================================================================
	/// 깊이 림 패스가 있게 하기. (원본 readDepthRimPass, 처음 그릴 때 짓는다) 짓지 못하면 알리고 false.
	//==============================================================================
	fn ensure_depth_rim_pass(&mut self, gl: &GlContext) -> bool {
		if self.depth_rim_pass.is_none() {
			match FullscreenPass::new(gl, DEPTH_RIM_FRAGMENT_SHADER) {
				Ok(pass) => {
					self.depth_rim_pass = Some(pass);
				}
				Err(error) => {
					eprintln!("[PostProcessStack] 깊이 림 셰이더를 짓지 못했다. {}", error);
					return false;
				}
			}
		}
		true
	}

	//==============================================================================
	/// 선 번호마다의 깊이 림 세기를 텍스처에 올리기. (원본 uploadDepthRimStrengthTable, 처음이면 짓고, 올린 것과 다를 때만 통째로 16 KB 를 올린다)
	///
	/// # 돌려줌
	/// 표의 텍스처. (짓지 못했으면 None, 그때는 표를 읽지 않는다)
	//==============================================================================
	fn upload_depth_rim_strength_table(&mut self, gl: &GlContext) -> Option<GlTexture> {
		let table = self.depth_rim_strength_table.as_ref()?;
		if let Some(texture) = self.depth_rim_strength_texture {
			// 그리기 줄이 프레임마다 걸고 되돌려도 값이 같으면 올리지 않는다.
			if !std::mem::take(&mut self.is_depth_rim_strength_dirty) || self.uploaded_depth_rim_strength_table.as_ref() == Some(table) {
				return Some(texture);
			}
		}
		let size = [LINE_STRENGTH_TABLE_WIDTH as u32; 2];
		unsafe {
			let unpack_alignment = crate::core::glstatecache::get_parameter_i32(gl, glow::UNPACK_ALIGNMENT);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			match self.depth_rim_strength_texture {
				Some(texture) => {
					gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size }, TextureFormat::R8Unorm, table, TextureFormat::R8Unorm.compute_row_byte_count(size[0]));
				}
				None => {
					let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
					let initial_data = Some(TextureData { format: TextureFormat::R8Unorm, image_list: &[table] });
					self.depth_rim_strength_texture = gl.create_device_texture(&TextureDescriptor { initial_data, ..TextureDescriptor::new_plane("DepthRimStrength", TextureFormat::R8Unorm, size, sampler) }).ok();
				}
			}
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
		}
		if self.depth_rim_strength_texture.is_some() {
			self.is_depth_rim_strength_dirty = false;
			self.uploaded_depth_rim_strength_table = Some(table.clone());
		}
		self.depth_rim_strength_texture
	}

	//==============================================================================
	/// 깊이 림을 켰는데 선의 판이 없는 것 알리기. (원본 warnMissingDepthRimTarget, 한 번)
	//==============================================================================
	fn warn_missing_depth_rim_target(&self) {
		if self.is_depth_rim_target_reported.replace(true) {
			return;
		}
		eprintln!("[PostProcessStack] 깊이 림을 켰지만 노멀과 깊이의 판(선의 판)이 없어 그리지 않는다. (DrawQueue3D::set_post_process 로 그리기 줄에 맡기거나, 선의 판을 그린 뒤 draw_depth_rim 을 부른다)");
	}

	//==============================================================================
	/// 깊이 림의 판이 없는 것을 알렸는지. (시험이 본다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn is_depth_rim_target_reported(&self) -> bool {
		self.is_depth_rim_target_reported.get()
	}

	//==============================================================================
	/// 표면 아래 흐림 설정. (원본 setSubsurfaceScattering, 살갗에 든 빛이 번져 나오는 것, 피부가 받은 확산 빛만 흐리고 반짝임은 또렷하게 둔다, 기본 꺼짐)
	/// - 피부 재질(SkinMaterial 의 피부 부위)만 받는다. 재질의 흐림의 몫(set_subsurface_amount x set_subsurface_factor)이 0 이면 받지 않는다. 툰, Lit, Unlit 재질의 화면은 그대로다.
	/// - 그리기 줄에 맡겨야 한다. (DrawQueue3D::set_post_process) 줄이 불투명한 몸 바로 뒤에 피부만 한 번 더 그려 확산 조도를 받고, 깊이를 보며 흐린 뒤 씬 판에 차이를 더한다. 그래서 하늘, 바깥선, 비치는 것은 흐린 살갗 위에 그려진다.
	/// - 앞을 가린 것(머리카락, 옷) 뒤의 살갗은 흐림에 들지 않는다. 깊이가 벌어진 곳(코와 뺨 사이)으로는 번지지 않는다.
	/// - 확산 프로필은 언리얼 Subsurface Profile, 유니티 HDRP Diffusion Profile 자리다. 처음 값은 사람 피부다. 흐리기는 SubsurfaceScatteringEffect 의 분리형 커널이다.
	/// - 실수 색 씬 판(use_float_color)과 원근 보기에서만 그린다. 아니면 켜도 아무것도 하지 않는다.
	/// - 비용: 피부를 한 번 더 그리기, 씬 깊이 옮기기 한 번, 씬 판 크기의 패스 셋(흐리기 가로와 세로, 더하기). 받는 재질을 담지 않은 프레임은 하지 않는다. 끄면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `subsurface_scattering`: 표면 아래 흐림. (SubsurfaceScatteringSettings::default() 면 끔)
	///
	/// # 예제
	/// 피부 공에 표면 아래 흐림 걸기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DrawQueue3D, Matrix4, PostProcessStack, SkinMaterial, SubsurfaceScatteringSettings, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_face(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, sphere: &ToonMesh, skin_material: &SkinMaterial, camera: &Camera3D) {
	/// 	post_process.set_subsurface_scattering(&SubsurfaceScatteringSettings { is_enabled: true, scatter_width: 0.05, ..SubsurfaceScatteringSettings::default() });
	/// 	assert_eq!(post_process.get_subsurface_scattering().scatter_width, 0.05);
	/// 	post_process.begin(gl, [0.05, 0.05, 0.08]);
	/// 	{
	/// 		let mut queue = DrawQueue3D::new();
	/// 		queue.set_post_process(Some(&mut *post_process));
	/// 		queue.add_mesh(sphere, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(skin_material), ..ToonDrawOptions::default() });
	/// 		queue.draw(gl, renderer, camera);
	/// 	}
	/// 	post_process.end(gl, None, [0, 0, 320, 180]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_subsurface_scattering(&mut self, subsurface_scattering: &SubsurfaceScatteringSettings) {
		self.subsurface_scattering = read_subsurface_scattering_settings(subsurface_scattering);
	}

	//==============================================================================
	/// 표면 아래 흐림 설정 반환. (원본 getSubsurfaceScattering)
	///
	/// # 돌려줌
	/// 다듬은 설정.
	//==============================================================================
	pub fn get_subsurface_scattering(&self) -> SubsurfaceScatteringSettings {
		self.subsurface_scattering
	}

	//==============================================================================
	/// 표면 아래 흐림을 그리는지 반환. (원본 isSubsurfaceScatteringEnabled, 켰고, 폭이 0 보다 크고, 씬 판이 실수 색일 때)
	///
	/// # 돌려줌
	/// 그리면 true.
	//==============================================================================
	pub fn is_subsurface_scattering_enabled(&self) -> bool {
		self.subsurface_scattering.is_enabled && self.subsurface_scattering.scatter_width > 0.0 && self.use_float_color
	}

	//==============================================================================
	/// 표면 아래 흐림의 판 열기. (원본 beginSubsurfaceScattering, 그리기 줄이 부른다, 뒤이어 피부를 Subsurface 패스로 그리고 end_subsurface_scattering 을 부른다, 꺼졌거나 직교 보기이거나 판을 짓지 못하면 false)
	//==============================================================================
	pub(crate) fn begin_subsurface_scattering(&mut self, gl: &GlContext, projection_matrix: &Matrix4) -> bool {
		if !self.is_subsurface_scattering_enabled() || projection_matrix.get_elements()[11].abs() < 0.5 {
			return false;
		}
		self.subsurface_scattering_pass.get_or_insert_with(SubsurfaceScatteringPass::default).begin(gl, &self.scene_render_target)
	}

	//==============================================================================
	/// 흐려서 씬 판에 더하기. (원본 endSubsurfaceScattering, 그리기 줄이 부른다, begin_subsurface_scattering 이 true 였을 때, projected_height 는 그 투영이 덮는 높이이고 None 이면 씬 판 전체)
	//==============================================================================
	pub(crate) fn end_subsurface_scattering(&mut self, gl: &GlContext, projection_matrix: &Matrix4, projected_height: Option<f64>) {
		let projected_height = projected_height.unwrap_or(f64::from(self.scene_render_target.get_height()));
		if let Some(subsurface_scattering_pass) = self.subsurface_scattering_pass.as_mut() {
			subsurface_scattering_pass.end(gl, projection_matrix, projected_height, &self.subsurface_scattering);
		}
	}

	//==============================================================================
	/// 화면 공간 반사 설정. (원본 setScreenReflection, 화면에 보이는 것을 바닥이나 물이나 금속에 비춘다, 기본 꺼짐)
	/// - 화소마다 보기 광선을 노멀로 튕겨 화면을 걷고, 광선이 넘어 들어간 면의 화면 색을 가져와 반사하는 면에 섞는다. 화면에 보이는 불투명한 것만 비친다. 화면 밖, 가려진 뒤쪽, 하늘은 비치지 않고 그 자리는 몸이 그린 그대로다. (환경 반사나 반사 프로브가 있으면 그것이 남는다)
	/// - 셈은 McGuire, Mara 2014 "Efficient GPU Screen-Space Ray Tracing"(JCGT 3(4), https://jcgt.org/published/0003/04/04/) 의 화면 선분 걷기다. 광선을 화면의 네 변과 가까운 면에서 자르고, 남은 길이를 maximum_steps 걸음 안에 끝까지 걷는다. (길면 보폭이 는다) 면을 넘은 걸음은 반씩 나눠 한 화소까지 좁힌다.
	///   면을 넘은 깊이가 thickness 보다 크면 그 뒤로 지나간 것으로 보고 계속 간다. 맞은 자리가 화면 끝에서 edge_fade 안이면 옅어지고, 거리가 maximum_distance 의 반을 넘으면 옅어져 끝에서 사라진다.
	/// - 무엇이 반사하는지는 그리기마다다. 그리기 꼴 screen_reflection(0 ~ 1)은 섞는 몫이고, 준 값 그대로 보는 각과 상관없이 섞는다. 주지 않으면(None) 툰과 빛을 받지 않는 재질은 0 이고,
	///   LitMaterial 은 금속과 거칠기로 정한다. 정면 반사율은 비금속 0.04, 금속은 바탕색이고 비스듬히 볼수록 오른다. 거칠기가 maximum_roughness 의 반부터 옅어져 그 값에서 사라진다. (유니티, 언리얼도 거칠기로 정한다)
	///   LitMaterial 은 거칠기만큼 비친 그림도 흐리다. 닿은 곳은 또렷하고 멀수록 흐리다.
	///   금속과 거칠기, 글로시니스, 스페큘러 텍스처와 금속의 바탕색 텍스처가 있으면 화소마다 그 무늬를 따른다. (그런 재질이 있는 프레임만 선의 판이 반사율과 거칠기의 판을 하나 더 그린다) 꼭짓점 색, 틴트, 재질의 표면 조각이 바꾼 값은 읽지 않는다.
	///   screen_reflection 을 준 그리기는 준 세기 그대로 섞고, 비친 그림을 흐리는 데만 거칠기와 그 텍스처를 쓴다.
	/// - 세기를 준 그리기는 덮는다. 씬 = 씬 x (1 - 세기 x 맞은 몫) + 비친 색 x 세기 x 맞은 몫. (유니티 URP 화면 공간 반사의 afterOpaque 와 같은 자리와 섞기)
	///   재질로 정한 LitMaterial 은 바꾼다. 씬 = 씬 - 환경 반사 x 맞은 몫 + 비친 색 x 반사율 x 맞은 몫. 몸이 이미 더한 환경 반사와 반사 프로브가 비친 자리에서 빠지고 확산 빛은 남아, 두 번 비치지 않는다.
	///   그리기 줄이 그리는 동안 그 몸은 이 화소의 밝기 가운데 환경 반사의 몫을 씬 판의 알파에 적고, 섞기가 그 몫을 지운 뒤 알파를 1 로 돌린다. 몫은 밝기 하나라 하늘빛의 색이 아주 진하면 확산 빛의 색이 조금 옮겨 간다.
	///   알파가 덮은 몫인 알파 출력(set_alpha_output)에서는 LitMaterial 도 덮는다. 금속은 다 바뀌고, 비금속은 환경 반사가 반사율만큼만 지워져 비친 것과 하늘이 옅게 겹친다. (정면에서 0.96 이 남고 비스듬할수록 사라진다)
	///   두 길 모두 비친 색이 제 안개를 들고 온 만큼 그 자리의 안개를 지우니 안개가 두 번 걸리지 않는다.
	/// - quantize_steps 를 주면 비친 색의 밝기를 그 계단 수로 끊는다. (밝기 x 계단 수를 반올림해 나눈다, 툰 장면의 칸 진 반사)
	/// - 그리는 자리: 불투명한 몸과 하늘 뒤, 깊이 림과 바깥선과 비치는 것 앞이다. 그래서 반사에는 바깥선과 비치는 것이 비치지 않고, 반사하는 면 앞의 비치는 것은 반사 위에 덮인다. 톤매핑 앞이라 밝은 반사는 블룸을 받는다.
	/// - 노멀과 깊이는 재질의 DepthNormals 패스가 그리는 선의 판(ScreenOutline 의 판)이다. 화면 바깥선, 모서리 어둠, 깊이 림과 같이 쓰면 그 판을 다시 쓰고, 없으면 그리기 줄이 get_ambient_occlusion_prepass 로 그 판만 그린다.
	///   그 판에 없는 것(비치는 것, SkinnedModel 처럼 콜백이 그린 것)은 광선이 지나가니 비치지 않는다. 노멀 맵은 그 판에 들지 않아 반사는 모형의 노멀을 따른다.
	/// - 알파 출력(set_alpha_output)을 켰으면 덮은 몫만큼만 섞고 알파는 바꾸지 않는다. 빈 곳에는 반사가 생기지 않는다.
	/// - LDR 길(use_float_color 가 거짓)은 화면 색끼리 섞는다.
	/// - 엔진이 있으면 품질 항목 ScreenSpaceReflection 이 거짓인 단계(Low, Medium)에서는 켜도 그리지 않는다. 단계와 상관없이 그리려면 set_quality_following(QualityItem::ScreenSpaceReflection, false).
	///   판 해상도 배율과 걸음 수도 품질 항목 ScreenSpaceReflectionResolutionScale, ScreenSpaceReflectionStepCount 를 따른다. 준 값이 지금 값(get_screen_reflection)과 다르면 그 항목은 따르지 않고 준 값을 쓴다.
	/// - 멀티샘플 씬 판이면 물체의 윤곽에서 한 화소에 반사하는 면과 물체가 함께 든다. 그 화소도 반사하는 면이 덮은 몫만큼 반사가 섞여, 물체가 바닥에 닿는 선에 원래 하늘 반사가 줄로 남지 않는다.
	/// - 비용: 씬 판 풀기 한 번(멀티샘플일 때), 줄인 판의 반사하는 칸마다 걸음 수까지 깊이 읽기, 온 해상도에서 맞은 자리를 다시 찾는 패스 하나(반사가 맞은 화소마다 판 읽기 스무 번 남짓, 배율 1 이면 없다)와 섞기 패스 하나.
	///   재질로 반사하는 LitMaterial 이 있으면 섞기가 하나, 멀티샘플이면 하나 더 는다. 거친 LitMaterial 이 있으면 씬을 반으로 줄인 밉이 더 든다. 비친 색의 판은 선의 판과 같은 크기다.
	///   반사하는 그리기가 없으면 아무것도 하지 않는다. 끄면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `screen_reflection`: 화면 공간 반사. (ScreenReflectionSettings::default() 면 끔)
	///
	/// # 예제
	/// 바닥에 상자 비추기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DrawQueue3D, Matrix4, PostProcessStack, ScreenReflectionSettings, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_mirror_floor(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, floor_mesh: &ToonMesh, box_mesh: &ToonMesh, camera: &Camera3D) {
	/// 	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, maximum_distance: 6.0, ..post_process.get_screen_reflection() });
	/// 	assert!(post_process.is_screen_reflection_enabled());
	/// 	post_process.begin(gl, [0.05, 0.05, 0.08]);
	/// 	{
	/// 		let mut queue = DrawQueue3D::new();
	/// 		queue.set_post_process(Some(&mut *post_process));
	/// 		queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { screen_reflection: Some(0.5), ..ToonDrawOptions::default() });
	/// 		queue.add_mesh(box_mesh, &Matrix4::create_translation(0.0, 0.5, 0.0), ToonDrawOptions::default());
	/// 		queue.draw(gl, renderer, camera);
	/// 	}
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_screen_reflection(&mut self, screen_reflection: &ScreenReflectionSettings) {
		let previous_settings = self.screen_reflection.get();
		let next_settings = read_screen_reflection_settings(screen_reflection);
		if next_settings.resolution_scale != previous_settings.resolution_scale {
			self.clear_quality_following(QualityItem::ScreenSpaceReflectionResolutionScale);
		}
		if next_settings.maximum_steps != previous_settings.maximum_steps {
			self.clear_quality_following(QualityItem::ScreenSpaceReflectionStepCount);
		}
		self.screen_reflection.set(next_settings);
	}

	//==============================================================================
	/// 화면 공간 반사 설정 반환. (원본 getScreenReflection)
	///
	/// # 돌려줌
	/// 다듬은 설정. (품질 단계를 따르는 칸은 지금 걸린 값)
	//==============================================================================
	pub fn get_screen_reflection(&self) -> ScreenReflectionSettings {
		self.screen_reflection.get()
	}

	//==============================================================================
	/// 화면 공간 반사를 그릴지. (원본 isScreenReflectionEnabled, 켰고 광선의 길이가 0 보다 크며, 품질 항목 ScreenSpaceReflection 을 따르는 동안은 그 단계가 거짓이 아닐 때)
	/// - 그리기 줄은 이것과 반사하는 그리기가 있는지로 선의 판을 그릴지와 draw_screen_reflection 을 부를지를 고른다.
	///
	/// # 돌려줌
	/// 그리면 true.
	//==============================================================================
	pub fn is_screen_reflection_enabled(&self) -> bool {
		let screen_reflection = self.screen_reflection.get();
		screen_reflection.is_enabled && screen_reflection.maximum_distance > 0.0 && (!self.is_quality_following(QualityItem::ScreenSpaceReflection) || self.quality_screen_reflection.get() != Some(false))
	}

	//==============================================================================
	/// 화면 공간 반사의 패스와 표 꺼내기. (원본 readScreenReflectionEffect, 처음 부를 때 짓는다, 셰이더는 그릴 때나 prewarm 이 짓는다)
	//==============================================================================
	fn read_screen_reflection_effect(&mut self) -> &mut ScreenReflectionEffect {
		self.screen_reflection_effect.get_or_insert_with(ScreenReflectionEffect::new)
	}

	//==============================================================================
	/// 반사하는 선 번호 수. (그리기 줄이 본다, 0 이면 그리지 않는다)
	//==============================================================================
	pub(crate) fn get_screen_reflection_line_count(&self) -> usize {
		self.screen_reflection_effect.as_ref().map_or(0, |effect| effect.get_line_count())
	}

	//==============================================================================
	/// 그리기 줄이 이번 프레임에만 선 번호에 반사 꼴 걸기. (release_screen_reflection_lines 가 되돌린다)
	//==============================================================================
	pub(crate) fn hold_screen_reflection_line(&mut self, line_id: u32, reflector: Option<ScreenReflector>) {
		self.read_screen_reflection_effect().hold_line_reflector(line_id, reflector);
	}

	//==============================================================================
	/// 그리기 줄이 건 것 되돌리기.
	//==============================================================================
	pub(crate) fn release_screen_reflection_lines(&mut self) {
		if let Some(effect) = self.screen_reflection_effect.as_mut() {
			effect.release_held_lines();
		}
	}

	//==============================================================================
	/// 선 번호 하나의 반사 세기 설정. (원본 setScreenReflectionLineStrength, 0 ~ 1, 8 비트로 담는다, 처음은 모든 번호가 0)
	/// - 그리기 줄은 그리기 꼴의 screen_reflection 이나 재질의 값을 그 그리기의 선 번호(line_id, 없으면 담은 차례)에 걸고 그린 뒤 되돌린다. 같은 번호를 나눠 쓰는 그리기는 값도 나눠 쓴다. (나중에 담은 것)
	/// - 그리기 줄 없이 선의 판을 그리는 게임과, 인스턴스 버퍼의 instanceLineId 칸으로 번호를 주는 그리기는 이것으로 번호에 바로 준다.
	///
	/// # 인자
	/// - `line_id`: 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID. (범위 밖이면 하지 않는다)
	/// - `strength`: 세기 0 ~ 1. (보는 각과 상관없이 섞는 몫, 0 이면 반사하지 않는다)
	/// - `roughness`: 비친 그림을 흐리는 거칠기 0 ~ 1. (0 이면 또렷하다)
	///
	/// # 예제
	/// 그리기 줄 없이 바닥에 비추기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, PostProcessStack, ScreenReflectionSettings, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn draw_without_queue(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut PostProcessStack, floor_mesh: &ToonMesh, box_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Result<(), String> {
	/// 	let identity = Matrix4::create_identity();
	/// 	post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, ..ScreenReflectionSettings::default() });
	/// 	post_process.set_screen_reflection_line_strength(1, 1.0, 0.0);
	/// 	assert_eq!((post_process.get_screen_reflection_line_strength(1), post_process.get_screen_reflection_line_strength(2)), (1.0, 0.0));
	/// 	post_process.begin(gl, [0.0, 0.0, 0.0]);
	/// 	let prepass = post_process.get_ambient_occlusion_prepass(gl)?;
	/// 	if prepass.begin_line_ids(gl, view_matrix, projection_matrix) {
	/// 		prepass.draw_mesh(gl, floor_mesh, &identity, 1, Default::default());
	/// 		prepass.draw_mesh(gl, box_mesh, &identity, 2, Default::default());
	/// 		prepass.end_line_ids(gl);
	/// 	}
	/// 	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	/// 	renderer.draw_mesh(gl, floor_mesh, &identity, ToonDrawOptions::default());
	/// 	renderer.draw_mesh(gl, box_mesh, &identity, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert!(post_process.draw_screen_reflection_with_prepass(gl, view_matrix, projection_matrix));
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_screen_reflection_line_strength(&mut self, line_id: u32, strength: f64, roughness: f64) {
		self.read_screen_reflection_effect().set_line_reflector(line_id, if strength > 0.0 { Some(create_strength_reflector(strength.min(1.0), roughness)) } else { None });
	}

	//==============================================================================
	/// 선 번호 하나의 반사 세기 반환. (원본 getScreenReflectionLineStrength)
	///
	/// # 인자
	/// - `line_id`: 선 번호.
	///
	/// # 돌려줌
	/// 세기 0 ~ 1. (8 비트로 담은 값, 준 적 없거나 범위 밖이면 0)
	//==============================================================================
	pub fn get_screen_reflection_line_strength(&self, line_id: u32) -> f64 {
		self.screen_reflection_effect.as_ref().map_or(0.0, |effect| effect.get_line_strength(line_id))
	}

	//==============================================================================
	/// 선 번호마다의 반사 세기 비우기. (원본 clearScreenReflectionLineStrengths, 모든 번호가 0 으로 돌아간다)
	//==============================================================================
	pub fn clear_screen_reflection_line_strengths(&mut self) {
		if let Some(effect) = self.screen_reflection_effect.as_mut() {
			effect.clear_lines();
		}
	}

	//==============================================================================
	/// 미리 그리기의 선의 판으로 화면 공간 반사 그리기. (draw_screen_reflection 에 get_ambient_occlusion_prepass 의 선의 판을 준 것과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	///
	/// # 돌려줌
	/// 그렸으면 true.
	//==============================================================================
	pub fn draw_screen_reflection_with_prepass(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> bool {
		let prepass = self.ambient_occlusion_prepass.take();
		let is_drawn = self.draw_screen_reflection(gl, prepass.as_ref().and_then(|prepass| prepass.get_line_target()), view_matrix, projection_matrix);
		self.ambient_occlusion_prepass = prepass;
		is_drawn
	}

	//==============================================================================
	/// 화면 공간 반사 그리기. (원본 drawScreenReflection, 지금 묶인 씬 판과 뷰포트에 섞는다, 꺼졌거나 반사하는 번호가 없으면 아무것도 하지 않는다, set_screen_reflection 머리말)
	/// - begin 뒤 불투명한 몸과 하늘을 다 그리고, 깊이 림과 바깥선과 비치는 것 앞에 부른다. 그리기 줄에 맡겼으면(DrawQueue3D::set_post_process) 줄이 부른다.
	/// - 지금까지 그린 씬을 읽어야 해서 멀티샘플 씬 판이면 여기서 한 번 푼다. 이어 그려도 된다.
	/// - 프레임버퍼, 뷰포트, 프로그램, 버텍스 어레이, 고른 유닛, 섞기, 깊이, 면 버리기, 가위 상태는 부르기 전으로 돌린다. 유닛 0 ~ 5 의 2D 텍스처 묶음은 푼다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `line_target`: ScreenOutline::get_line_target() 의 결과. (None 이면 그리지 않고 한 번 알린다)
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬. (원근이나 직교)
	///
	/// # 돌려줌
	/// 그렸으면 true.
	///
	/// # 예제
	/// 화면 바깥선의 선의 판으로 그리기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, PostProcessStack, ScreenOutline};
	///
	/// fn draw_reflection(gl: &vanilla::GlContext, post_process: &mut PostProcessStack, outline: &mut ScreenOutline, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	post_process.set_screen_reflection_line_strength(1, 0.6, 0.2);
	/// 	let is_drawn = post_process.draw_screen_reflection(gl, outline.get_line_target(), view_matrix, projection_matrix);
	/// 	assert_eq!(is_drawn, post_process.is_screen_reflection_enabled());
	/// 	outline.draw_outline(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_screen_reflection(&mut self, gl: &GlContext, line_target: Option<&LineTarget>, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> bool {
		if !self.is_screen_reflection_enabled() {
			return false;
		}
		let is_reflector_found = self.get_screen_reflection_line_count() > 0;
		let Some(line_target) = line_target else {
			if is_reflector_found {
				self.warn_missing_screen_reflection_target();
			}
			return false;
		};
		self.is_screen_reflection_drawn.set(true);
		if !is_reflector_found {
			return false;
		}
		let Some(mut effect) = self.screen_reflection_effect.take() else {
			return false;
		};
		let is_drawn = effect.draw(gl, line_target, view_matrix, projection_matrix, &self.scene_render_target, &self.screen_reflection.get(), self.is_alpha_output_enabled);
		self.screen_reflection_effect = Some(effect);
		is_drawn
	}

	//==============================================================================
	/// 화면 공간 반사를 켰는데 선의 판이 없는 것 알리기. (원본 warnMissingScreenReflectionTarget, 한 번)
	//==============================================================================
	fn warn_missing_screen_reflection_target(&self) {
		if self.is_screen_reflection_target_reported.replace(true) {
			return;
		}
		eprintln!("[PostProcessStack] 화면 공간 반사를 켰지만 노멀과 깊이의 판(선의 판)이 없어 그리지 않는다. (DrawQueue3D::set_post_process 로 그리기 줄에 맡기거나, 선의 판을 그린 뒤 draw_screen_reflection 을 부른다)");
	}

	//==============================================================================
	/// 화면 공간 반사의 판이 없는 것을 알렸는지. (시험이 본다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn is_screen_reflection_target_reported(&self) -> bool {
		self.is_screen_reflection_target_reported.get()
	}

	//==============================================================================
	/// 바깥선이 없는 장면의 미리 그리기 반환. (원본 getAmbientOcclusionPrepass, 선 굵기 0 의 화면 바깥선, 처음 부를 때 짓는다)
	/// - 모서리 어둠과 깊이 림과 화면 공간 반사가 같이 읽는다.
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	///
	/// # 돌려줌
	/// 선의 판만 그리는 화면 바깥선. (begin_line_ids, draw_mesh, end_line_ids 로 그리고 get_line_target 을 draw_ambient_occlusion, draw_depth_rim, draw_screen_reflection 에 준다) 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn get_ambient_occlusion_prepass(&mut self, gl: &GlContext) -> Result<&mut ScreenOutline, String> {
		if self.ambient_occlusion_prepass.is_none() {
			let mut prepass = ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space: self.color_space })?;
			prepass.set_width(0.0, OutlineWidthUnit::Pixel);
			prepass.set_crease(180.0, 0.0, 1.0);
			self.ambient_occlusion_prepass = Some(prepass);
		}
		match self.ambient_occlusion_prepass.as_mut() {
			Some(prepass) => {
				Ok(prepass)
			}
			None => {
				unreachable!("바로 앞에서 지었다")
			}
		}
	}

	//==============================================================================
	/// 미리 그리기의 선의 판으로 모서리 어둠 셈하기. (draw_ambient_occlusion 에 get_ambient_occlusion_prepass 의 선의 판을 준 것과 같다, 미리 그리기가 없거나 꺼졌으면 None)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	///
	/// # 돌려줌
	/// 결과 텍스처. (draw_ambient_occlusion 과 같다)
	//==============================================================================
	pub fn draw_ambient_occlusion_with_prepass(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Option<GlTexture> {
		self.draw_ambient_occlusion_with_prepass_and_render_origin(gl, view_matrix, projection_matrix, None)
	}

	//==============================================================================
	/// 미리 그리기의 선의 판으로 모서리 어둠 셈하기, 카메라 상대 렌더링. (draw_ambient_occlusion_with_render_origin 에 get_ambient_occlusion_prepass 의 선의 판을 준 것과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 선의 판을 그린 보기 행렬. (render_origin 을 주면 그 원점을 뺀 점을 받는 것)
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	/// - `render_origin`: 렌더 원점. ([x, y, z] f64, None 이면 월드 원점, 캡슐 자리에서 뺀다, 미리 그리기의 begin_line_ids_with_render_origin 과 같은 원점)
	///
	/// # 돌려줌
	/// 결과 텍스처. (draw_ambient_occlusion 과 같다)
	///
	/// # 예제
	/// 카메라 상대 렌더링에서 미리 그리기로 캡슐 가림 셈하기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, OcclusionCapsule, CapsuleOcclusion, PostProcessStack};
	///
	/// fn draw_capsules(gl: &vanilla::GlContext, post_process: &mut PostProcessStack, relative_view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: [f64; 3]) {
	/// 	post_process.set_capsule_occlusion(Some(&CapsuleOcclusion { capsules: vec![OcclusionCapsule { start: [1000.0, 0.2, 0.0], end: [1000.0, 1.2, 0.0], radius: 0.3 }], ..CapsuleOcclusion::default() }));
	/// 	if let Ok(prepass) = post_process.get_ambient_occlusion_prepass(gl) {
	/// 		if prepass.begin_line_ids_with_render_origin(gl, relative_view_matrix, projection_matrix, Some(render_origin)) {
	/// 			prepass.end_line_ids(gl);
	/// 		}
	/// 	}
	/// 	let texture = post_process.draw_ambient_occlusion_with_prepass_and_render_origin(gl, relative_view_matrix, projection_matrix, Some(render_origin));
	/// 	assert!(texture.is_some());
	/// }
	/// ```
	//==============================================================================
	pub fn draw_ambient_occlusion_with_prepass_and_render_origin(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) -> Option<GlTexture> {
		self.mark_reachable_features();
		let prepass = self.ambient_occlusion_prepass.take()?;
		let texture = match prepass.get_line_target() {
			Some(line_target) => {
				self.draw_ambient_occlusion_with_render_origin(gl, line_target, view_matrix, projection_matrix, render_origin)
			}
			None => {
				None
			}
		};
		self.ambient_occlusion_prepass = Some(prepass);
		texture
	}

	//==============================================================================
	/// 모서리 어둠 셈하기. (원본 drawAmbientOcclusion, 선의 판의 노멀과 깊이로 반 해상도 GTAO → 가로 흐림 → 세로 흐림과 키우기, 꺼졌으면 None)
	/// - 결과 텍스처는 선의 판 크기의 RGBA8 이다. (r 세기를 건 보임, gba 깊이 24 비트) ToonRenderer::set_ambient_occlusion_texture 에 준다.
	/// - 프레임버퍼, 뷰포트, 프로그램, 버텍스 어레이, 고른 텍스처 유닛, 깊이 시험, 섞기, 가위, 면 가리기를 되돌린다.
	/// - 캡슐 가림(set_capsule_occlusion)이 걸렸으면 키우기가 캡슐 보임을 곱하고, GTAO 를 껐으면 캡슐 보임만 쓰는 패스 하나만 그린다. (렌더 원점은 월드 원점)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `line_target`: 이번 프레임의 선의 판. (ScreenOutline::get_line_target)
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	///
	/// # 돌려줌
	/// 결과 텍스처. 꺼졌거나 판이나 셰이더를 짓지 못하면 None.
	//==============================================================================
	pub fn draw_ambient_occlusion(&mut self, gl: &GlContext, line_target: &LineTarget, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Option<GlTexture> {
		self.draw_ambient_occlusion_with_render_origin(gl, line_target, view_matrix, projection_matrix, None)
	}

	//==============================================================================
	/// 모서리 어둠 셈하기, 카메라 상대 렌더링. (원본 drawAmbientOcclusion 의 넷째 인자 renderOrigin, draw_ambient_occlusion 과 같고 캡슐 자리에서 렌더 원점을 뺀다)
	/// - 캡슐은 월드 자리라 카메라 상대 렌더링이면 선의 판과 같은 렌더 원점을 준다. (view_matrix 가 그 원점을 뺀 점을 받는 보기일 때)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `line_target`: 이번 프레임의 선의 판. (ScreenOutline::get_line_target)
	/// - `view_matrix`: 선의 판을 그린 보기 행렬. (render_origin 을 주면 그 원점을 뺀 점을 받는 것)
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	/// - `render_origin`: 렌더 원점. ([x, y, z] f64, None 이면 월드 원점, ScreenOutline::begin_line_ids_with_render_origin 과 같은 원점)
	///
	/// # 돌려줌
	/// 결과 텍스처. 꺼졌거나 판이나 셰이더를 짓지 못하면 None.
	///
	/// # 예제
	/// 바깥선의 선의 판으로 카메라 상대 렌더링의 캡슐 가림 셈하기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, OcclusionCapsule, CapsuleOcclusion, PostProcessStack, ScreenOutline};
	///
	/// fn draw_capsules(gl: &vanilla::GlContext, post_process: &mut PostProcessStack, outline: &mut ScreenOutline, relative_view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: [f64; 3]) {
	/// 	post_process.set_capsule_occlusion(Some(&CapsuleOcclusion { capsules: vec![OcclusionCapsule { start: [1000.0, 0.2, 0.0], end: [1000.0, 1.2, 0.0], radius: 0.3 }], ..CapsuleOcclusion::default() }));
	/// 	if outline.begin_line_ids_with_render_origin(gl, relative_view_matrix, projection_matrix, Some(render_origin)) {
	/// 		outline.end_line_ids(gl);
	/// 	}
	/// 	if let Some(line_target) = outline.get_line_target() {
	/// 		let texture = post_process.draw_ambient_occlusion_with_render_origin(gl, line_target, relative_view_matrix, projection_matrix, Some(render_origin));
	/// 		assert!(texture.is_some());
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn draw_ambient_occlusion_with_render_origin(&mut self, gl: &GlContext, line_target: &LineTarget, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) -> Option<GlTexture> {
		self.mark_reachable_features();
		let ambient_occlusion = self.ambient_occlusion.get();
		let is_capsule_occlusion_applied = self.is_capsule_occlusion_applied();
		if !ambient_occlusion.is_enabled && !is_capsule_occlusion_applied {
			return None;
		}
		let width = line_target.width;
		let height = line_target.height;
		let cell_width = ((width as f64 * ambient_occlusion.resolution_scale).ceil() as i32).max(1);
		let cell_height = ((height as f64 * ambient_occlusion.resolution_scale).ceil() as i32).max(1);
		if !self.ensure_ambient_occlusion_target(gl, width, height, cell_width, cell_height) {
			return None;
		}
		if ambient_occlusion.is_enabled && !self.ensure_ambient_occlusion_passes(gl) {
			return None;
		}
		if is_capsule_occlusion_applied && !self.ensure_capsule_occlusion_pass(gl, ambient_occlusion.is_enabled) {
			return None;
		}
		let is_light = ambient_occlusion.is_enabled && self.ambient_occlusion_method.get() == AmbientOcclusionMethod::Light;
		let target = self.ambient_occlusion_target.as_ref()?;
		let passes = if !ambient_occlusion.is_enabled { None } else if is_light { Some(self.light_ambient_occlusion_passes.as_ref()?) } else { Some(self.ambient_occlusion_passes.as_ref()?) };
		let result_pass = match (is_capsule_occlusion_applied, ambient_occlusion.is_enabled, passes) {
			(true, true, _) => {
				if is_light { self.light_capsule_occlusion_upsample_pass.as_ref()? } else { self.capsule_occlusion_upsample_pass.as_ref()? }
			}
			(true, false, _) => {
				self.capsule_occlusion_pass.as_ref()?
			}
			(false, _, Some(passes)) => {
				&passes[2]
			}
			(false, _, None) => {
				return None;
			}
		};
		unsafe {
			let previous_framebuffer = read_framebuffer_binding(gl);
			let mut previous_viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut previous_viewport);
			let previous_program = crate::graphics3d::read_program_binding(gl);
			let previous_vertex_array = crate::graphics3d::read_vertex_array_binding(gl);
			let previous_active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
			let is_depth_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST);
			let is_blend_enabled = crate::core::glstatecache::is_enabled(gl, glow::BLEND);
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			let is_cull_face_enabled = crate::core::glstatecache::is_enabled(gl, glow::CULL_FACE);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			let view_elements = view_matrix.get_elements();
			let projection_elements = projection_matrix.get_elements();
			let inverse_projection_matrix = Matrix4::create_inverse(projection_matrix);
			let view_rotation = [view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]];
			let source_scale_x = width as f64 / cell_width as f64;
			let source_scale_y = height as f64 / cell_height as f64;
			let bind_common = |pass: &FullscreenPass, occlusion_texture: GlTexture| {
				pass.use_program(gl);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.line_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "lineTexture").as_ref(), 0);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE1);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.depth_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "depthTexture").as_ref(), 1);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(occlusion_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "occlusionTexture").as_ref(), 2);
				gl.uniform_matrix_4_f32_slice(pass.get_uniform_location(gl, "inverseProjectionMatrix").as_ref(), false, &inverse_projection_matrix.elements);
				gl.uniform_matrix_3_f32_slice(pass.get_uniform_location(gl, "viewRotation").as_ref(), false, &view_rotation);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceSize").as_ref(), width as f64, height as f64);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceScale").as_ref(), source_scale_x, source_scale_y);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "occlusionSize").as_ref(), cell_width as f64, cell_height as f64);
				gl.uniform_1_f64(pass.get_uniform_location(gl, "planeTolerance").as_ref(), ambient_occlusion.radius * 0.1);
			};

			// 가벼운 방식은 제 세 패스를 그린다.
			if let (true, Some(passes)) = (is_light, passes) {
				self.draw_light_ambient_occlusion(gl, line_target, target, passes, result_pass, view_matrix, projection_matrix, render_origin);
			}

			// 1. ~ 3. 은 GTAO 를 켰을 때만. (캡슐만 걸면 4. 의 캡슐 패스 하나다)
			if let (false, Some(passes)) = (is_light, passes) {
				// 1. 반 해상도 GTAO. (빈 칸 유닛 2 에는 결과 판이 아닌 흐림 판을 묶어 둔다)
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.occlusion_framebuffer));
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
				crate::core::glstatecache::viewport(gl, 0, 0, cell_width, cell_height);
				let occlusion_pass = &passes[0];
				bind_common(occlusion_pass, target.blur_texture);
				gl.uniform_4_f64(occlusion_pass.get_uniform_location(gl, "projectionRow").as_ref(), projection_elements[3] as f64, projection_elements[7] as f64, projection_elements[11] as f64, projection_elements[15] as f64);
				gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "isPerspective").as_ref(), if projection_elements[11].abs() > 0.5 { 1.0 } else { 0.0 });
				gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "radius").as_ref(), ambient_occlusion.radius);
				gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "pixelsPerUnit").as_ref(), 0.5 * (projection_elements[0] as f64).abs() * width as f64);
				occlusion_pass.draw(gl);

				// 2. 가로 흐림. (반 해상도, GTAO 판에서 흐림 판으로)
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.blur_framebuffer));
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
				bind_common(&passes[1], target.occlusion_texture);
				gl.uniform_2_i32(passes[1].get_uniform_location(gl, "blurDirection").as_ref(), 1, 0);
				passes[1].draw(gl);

				// 3. 세로 흐림. (반 해상도, 흐림 판에서 GTAO 판으로, 판 둘을 돌려 쓴다)
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.occlusion_framebuffer));
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
				bind_common(&passes[1], target.blur_texture);
				gl.uniform_2_i32(passes[1].get_uniform_location(gl, "blurDirection").as_ref(), 0, 1);
				passes[1].draw(gl);
			}

			// 4. 키우기. (선의 판 해상도, 세기를 건다, 캡슐 가림이 걸렸으면 캡슐 보임을 곱하고 GTAO 를 껐으면 캡슐 보임만)
			if !is_light {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.result_framebuffer));
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
				crate::core::glstatecache::viewport(gl, 0, 0, width, height);
				bind_common(result_pass, target.occlusion_texture);
				if ambient_occlusion.is_enabled {
					gl.uniform_1_f64(result_pass.get_uniform_location(gl, "intensity").as_ref(), ambient_occlusion.intensity);
				}
				if is_capsule_occlusion_applied {
					apply_capsule_occlusion_uniforms(gl, result_pass, &self.capsule_occlusion, view_elements, render_origin);
				}
				result_pass.draw(gl);
			}

			for unit in [2u32, 1, 0] {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			crate::core::glstatecache::viewport(gl, previous_viewport[0], previous_viewport[1], previous_viewport[2], previous_viewport[3]);
			crate::core::glstatecache::use_program(gl, previous_program);
			gl.set_device_vertex_input(previous_vertex_array);
			crate::core::glstatecache::active_texture(gl, previous_active_texture);
			for (capability, is_enabled) in [(glow::DEPTH_TEST, is_depth_test_enabled), (glow::BLEND, is_blend_enabled), (glow::SCISSOR_TEST, is_scissor_test_enabled), (glow::CULL_FACE, is_cull_face_enabled)] {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
			}
		}
		Some(target.result_texture)
	}

	//==============================================================================
	/// 가벼운 방식 그리기. (원본 drawLightAmbientOcclusion, 줄인 판 GTAO → 흐림 → 키우기, draw_ambient_occlusion_with_render_origin 이 상태를 적어 둔 뒤 부르고 뒤에 되돌린다)
	/// - 투영은 원근이나 직교다. 가운데가 옮겨진 투영도 받는다.
	/// - depthScale 은 투영한 깊이의 차를 월드 길이로, 다시 가장자리 문턱(반지름의 10분의 1)으로 재는 배율이다. (w 의 제곱을 곱해 쓴다)
	/// - `upsample_pass`: 키우기. (캡슐 가림이 걸렸으면 그것을 곱한 것)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_light_ambient_occlusion(&self, gl: &GlContext, line_target: &LineTarget, target: &AmbientOcclusionTarget, passes: &[FullscreenPass; 3], upsample_pass: &FullscreenPass, view_matrix: &Matrix4, projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		let ambient_occlusion = self.ambient_occlusion.get();
		let view_elements = view_matrix.get_elements();
		let projection_elements = projection_matrix.get_elements();
		let projection = |index: usize| projection_elements[index] as f64;
		let is_perspective = projection(11).abs() > 0.5;
		let width = target.width as f64;
		let height = target.height as f64;
		let cell_width = target.cell_width as f64;
		let cell_height = target.cell_height as f64;
		let center_x = if is_perspective { projection(8) } else { -projection(12) };
		let center_y = if is_perspective { projection(9) } else { -projection(13) };
		let depth_rate = (projection(10) * projection(15) - projection(14) * projection(11)).abs();
		let depth_scale = 20.0 / (depth_rate * ambient_occlusion.radius).max(0.000001);
		let view_rotation = [view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]];
		unsafe {
			// 패스마다 읽는 것만 묶고 올린다. (판을 통째로 덮어쓰므로 앞에 비운다, 타일 GPU 의 판 불러오기를 없앰)
			let begin_pass = |pass: &FullscreenPass, framebuffer: GlFramebuffer, pass_width: i32, pass_height: i32| {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
				crate::core::glstatecache::viewport(gl, 0, 0, pass_width, pass_height);
				pass.use_program(gl);
				gl.uniform_4_f64(pass.get_uniform_location(gl, "projectionDepth").as_ref(), projection(10), projection(14), projection(11), projection(15));
			};
			let bind_texture = |pass: &FullscreenPass, unit: u32, name: &str, texture: GlTexture| {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, name).as_ref(), unit as i32);
			};
			let apply_surface_uniforms = |pass: &FullscreenPass| {
				bind_texture(pass, 0, "lineTexture", line_target.line_texture);
				gl.uniform_matrix_3_f32_slice(pass.get_uniform_location(gl, "viewRotation").as_ref(), false, &view_rotation);
				gl.uniform_4_f64(pass.get_uniform_location(gl, "viewScale").as_ref(), 2.0 / (width * projection(0)), 2.0 / (height * projection(5)), (1.0 / width - 1.0 + center_x) / projection(0), (1.0 / height - 1.0 + center_y) / projection(5));
			};

			// 1. 줄인 판 GTAO.
			let occlusion_pass = &passes[0];
			begin_pass(occlusion_pass, target.occlusion_framebuffer, target.cell_width, target.cell_height);
			apply_surface_uniforms(occlusion_pass);
			bind_texture(occlusion_pass, 1, "depthTexture", line_target.depth_texture);
			gl.uniform_2_f64(occlusion_pass.get_uniform_location(gl, "sourceSize").as_ref(), width, height);
			gl.uniform_2_f64(occlusion_pass.get_uniform_location(gl, "sourceScale").as_ref(), width / cell_width, height / cell_height);
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "isPerspective").as_ref(), if is_perspective { 1.0 } else { 0.0 });
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "radius").as_ref(), ambient_occlusion.radius);
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "pixelsPerUnit").as_ref(), 0.5 * projection(0).abs() * width);
			occlusion_pass.draw(gl);

			// 2. 흐림. (GTAO 판에서 흐림 판으로)
			let blur_pass = &passes[1];
			begin_pass(blur_pass, target.blur_framebuffer, target.cell_width, target.cell_height);
			bind_texture(blur_pass, 2, "occlusionTexture", target.occlusion_texture);
			gl.uniform_2_f64(blur_pass.get_uniform_location(gl, "occlusionSize").as_ref(), cell_width, cell_height);
			gl.uniform_1_f64(blur_pass.get_uniform_location(gl, "depthScale").as_ref(), depth_scale);
			blur_pass.draw(gl);

			// 3. 키우기. (선의 판 해상도, 세기를 건다, 캡슐 가림이 걸렸으면 곱한다)
			begin_pass(upsample_pass, target.result_framebuffer, target.width, target.height);
			bind_texture(upsample_pass, 1, "depthTexture", line_target.depth_texture);
			bind_texture(upsample_pass, 2, "occlusionTexture", target.blur_texture);
			gl.uniform_2_f64(upsample_pass.get_uniform_location(gl, "sourceScale").as_ref(), width / cell_width, height / cell_height);
			gl.uniform_2_f64(upsample_pass.get_uniform_location(gl, "occlusionSize").as_ref(), cell_width, cell_height);
			gl.uniform_1_f64(upsample_pass.get_uniform_location(gl, "depthScale").as_ref(), depth_scale);
			gl.uniform_1_f64(upsample_pass.get_uniform_location(gl, "intensity").as_ref(), ambient_occlusion.intensity);
			if self.is_capsule_occlusion_applied() {
				apply_surface_uniforms(upsample_pass);
				apply_capsule_occlusion_uniforms(gl, upsample_pass, &self.capsule_occlusion, view_elements, render_origin);
			}
			upsample_pass.draw(gl);
		}
	}

	//==============================================================================
	/// 모서리 어둠 결과 텍스처 반환. (원본 getAmbientOcclusionTexture, 아직 셈하지 않았거나 꺼졌으면 None)
	///
	/// # 돌려줌
	/// 결과 텍스처. (RGBA8, r 보임, gba 깊이)
	//==============================================================================
	pub fn get_ambient_occlusion_texture(&self) -> Option<GlTexture> {
		match (self.is_ambient_occlusion_enabled(), self.ambient_occlusion_target.as_ref()) {
			(true, Some(target)) => {
				Some(target.result_texture)
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 지금 셈 방식의 세 패스가 있게 하기. (원본 readAmbientOcclusionPasses, readLightAmbientOcclusionPasses, 처음 셀 때 짓는다) 짓지 못하면 알리고 false.
	//==============================================================================
	fn ensure_ambient_occlusion_passes(&mut self, gl: &GlContext) -> bool {
		let is_light = self.ambient_occlusion_method.get() == AmbientOcclusionMethod::Light;
		let slot = if is_light { &mut self.light_ambient_occlusion_passes } else { &mut self.ambient_occlusion_passes };
		if slot.is_none() {
			let source_list = if is_light { [AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER, AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER, AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER] } else { [AMBIENT_OCCLUSION_FRAGMENT_SHADER, AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER, AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER] };
			let occlusion_pass = FullscreenPass::new(gl, source_list[0]);
			let blur_pass = FullscreenPass::new(gl, source_list[1]);
			let upsample_pass = FullscreenPass::new(gl, source_list[2]);
			match (occlusion_pass, blur_pass, upsample_pass) {
				(Ok(occlusion_pass), Ok(blur_pass), Ok(upsample_pass)) => {
					*slot = Some([occlusion_pass, blur_pass, upsample_pass]);
				}
				(occlusion_pass, blur_pass, upsample_pass) => {
					for pass in [occlusion_pass, blur_pass, upsample_pass] {
						match pass {
							Ok(pass) => {
								pass.destroy(gl);
							}
							Err(error) => {
								eprintln!("[PostProcessStack] 모서리 어둠 셰이더를 짓지 못했다. {}", error);
							}
						}
					}
					return false;
				}
			}
		}
		true
	}

	//==============================================================================
	/// 캡슐 가림 패스가 있게 하기. (원본 readCapsuleOcclusionUpsamplePass, readLightCapsuleOcclusionUpsamplePass, readCapsuleOcclusionPass, 처음 셀 때 짓는다) 짓지 못하면 알리고 false.
	/// - `is_upsample`: true 면 지금 셈 방식의 키우기에 캡슐 가림을 곱한 패스(GTAO 와 함께), false 면 캡슐 가림만 쓰는 패스.
	//==============================================================================
	fn ensure_capsule_occlusion_pass(&mut self, gl: &GlContext, is_upsample: bool) -> bool {
		let is_light = is_upsample && self.ambient_occlusion_method.get() == AmbientOcclusionMethod::Light;
		let slot = if is_light { &mut self.light_capsule_occlusion_upsample_pass } else if is_upsample { &mut self.capsule_occlusion_upsample_pass } else { &mut self.capsule_occlusion_pass };
		if slot.is_none() {
			let pass = if is_light { FullscreenPass::new(gl, &read_light_capsule_upsample_fragment_shader()) } else if is_upsample { FullscreenPass::new(gl, &read_capsule_upsample_fragment_shader()) } else { FullscreenPass::new(gl, AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER) };
			match pass {
				Ok(pass) => {
					*slot = Some(pass);
				}
				Err(error) => {
					eprintln!("[PostProcessStack] 캡슐 가림 셰이더를 짓지 못했다. {}", error);
					return false;
				}
			}
		}
		true
	}

	//==============================================================================
	/// 모서리 어둠 판이 그 크기로 있게 하기. (원본 readAmbientOcclusionTarget, 크기가 같으면 있던 것, 다르면 다시 짓는다, 짓지 못하면 false)
	//==============================================================================
	fn ensure_ambient_occlusion_target(&mut self, gl: &GlContext, width: i32, height: i32, cell_width: i32, cell_height: i32) -> bool {
		if let Some(target) = self.ambient_occlusion_target.as_ref() {
			if target.width == width && target.height == height && target.cell_width == cell_width && target.cell_height == cell_height {
				return true;
			}
		}
		self.delete_ambient_occlusion_target(gl);
		let previous_texture = read_texture_binding(gl);
		let previous_framebuffer = read_framebuffer_binding(gl);
		let mut is_complete = true;
		let mut create_layer = |texture_width: i32, texture_height: i32, is_linear: bool| -> Option<(GlTexture, GlFramebuffer)> {
			let sampler = SamplerDescriptor::new(is_linear, MipmapFilter::None, WrapMode::ClampToEdge);
			let descriptor = TextureDescriptor { is_storage_immutable: true, ..TextureDescriptor::new_target_plane("AmbientOcclusion", TextureFormat::Rgba8Unorm, [texture_width as u32, texture_height as u32], sampler) };
			let texture = gl.create_device_texture(&descriptor).ok()?;
			let Ok(framebuffer) = gl.create_device_render_target(&RenderTargetDescriptor { label: "AmbientOcclusion", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }) else {
				gl.delete_device_texture(texture);
				is_complete = false;
				return None;
			};
			is_complete = is_complete && gl.check_device_render_target(framebuffer).is_ok();
			Some((texture, framebuffer))
		};
		// 셈하는 두 판은 선형 거르기다. (가벼운 방식이 섞어 읽는다, 기본 방식은 칸 하나씩만 읽어 거르기와 상관없다)
		let occlusion_layer = create_layer(cell_width, cell_height, true);
		let blur_layer = create_layer(cell_width, cell_height, true);
		let result_layer = create_layer(width, height, false);
		unsafe {
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
		}
		let layers = [occlusion_layer, blur_layer, result_layer];
		if !is_complete || layers.iter().any(|layer| layer.is_none()) {
			for (texture, framebuffer) in layers.into_iter().flatten() {
				gl.delete_device_texture(texture);
				gl.delete_device_render_target(framebuffer);
			}
			return false;
		}
		let [occlusion_layer, blur_layer, result_layer] = layers.map(|layer| layer.unwrap_or_else(|| unreachable!("앞에서 걸렀다")));
		self.ambient_occlusion_target = Some(AmbientOcclusionTarget {
			occlusion_texture: occlusion_layer.0,
			occlusion_framebuffer: occlusion_layer.1,
			blur_texture: blur_layer.0,
			blur_framebuffer: blur_layer.1,
			result_texture: result_layer.0,
			result_framebuffer: result_layer.1,
			width,
			height,
			cell_width,
			cell_height,
		});
		true
	}

	//==============================================================================
	/// 모서리 어둠 판 지우기. (원본 deleteAmbientOcclusionTarget)
	//==============================================================================
	fn delete_ambient_occlusion_target(&mut self, gl: &GlContext) {
		if let Some(target) = self.ambient_occlusion_target.take() {
			for texture in [target.occlusion_texture, target.blur_texture, target.result_texture] {
				gl.delete_device_texture(texture);
			}
			for framebuffer in [target.occlusion_framebuffer, target.blur_framebuffer, target.result_framebuffer] {
				gl.delete_device_render_target(framebuffer);
			}
		}
	}
}

//==============================================================================
/// 캡슐 가림 유니폼 걸기. (원본 applyCapsuleOcclusionUniforms, 캡슐을 렌더 원점을 빼고 보기 행렬로 옮겨 보기 공간 자리로, 쓰고 있는 프로그램에)
/// - 시작 xyz 와 w 반지름, 끝 xyz 와 w 최대 거리(주지 않았으면 반지름 x 4), 개수와 세기. (셈 차례와 f64 셈은 원본과 같다)
//==============================================================================
fn apply_capsule_occlusion_uniforms(gl: &GlContext, pass: &FullscreenPass, capsule_occlusion: &CapsuleOcclusion, elements: &[f32; 16], render_origin: Option<[f64; 3]>) {
	let origin = render_origin.unwrap_or([0.0; 3]);
	let mut start_values = [0.0f32; CAPSULE_OCCLUSION_MAXIMUM_COUNT * 4];
	let mut end_values = [0.0f32; CAPSULE_OCCLUSION_MAXIMUM_COUNT * 4];
	let element = |index: usize| elements[index] as f64;
	let write_point = |values: &mut [f32], offset: usize, point: [f64; 3]| {
		let x = point[0] - origin[0];
		let y = point[1] - origin[1];
		let z = point[2] - origin[2];
		values[offset] = (element(0) * x + element(4) * y + element(8) * z + element(12)) as f32;
		values[offset + 1] = (element(1) * x + element(5) * y + element(9) * z + element(13)) as f32;
		values[offset + 2] = (element(2) * x + element(6) * y + element(10) * z + element(14)) as f32;
	};
	let capsule_count = capsule_occlusion.capsules.len().min(CAPSULE_OCCLUSION_MAXIMUM_COUNT);
	for (index, capsule) in capsule_occlusion.capsules.iter().take(capsule_count).enumerate() {
		write_point(&mut start_values, index * 4, capsule.start);
		write_point(&mut end_values, index * 4, capsule.end);
		start_values[index * 4 + 3] = capsule.radius as f32;
		end_values[index * 4 + 3] = capsule_occlusion.maximum_distance.unwrap_or(capsule.radius * 4.0) as f32;
	}
	unsafe {
		gl.uniform_4_f32_slice(pass.get_uniform_location(gl, "capsuleStarts").as_ref(), &start_values);
		gl.uniform_4_f32_slice(pass.get_uniform_location(gl, "capsuleEnds").as_ref(), &end_values);
		gl.uniform_2_f64(pass.get_uniform_location(gl, "capsuleParameters").as_ref(), capsule_count as f64, capsule_occlusion.strength);
	}
}

impl ShaderProgramPrewarmSource for PostProcessStack {
	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 칸을 finish_budget 개까지 그 자리에서 짓고 뺀다)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		let mut budget = finish_budget;
		while budget > 0 && !unit_list.is_empty() {
			let unit = unit_list.remove(0);
			budget -= 1;
			match unit.material_id {
				PREWARM_UNIT_COMPOSITE => {
					let composite_define_list = self.read_composite_define_list();
					let composite_pass_key = composite_define_list.join(" ");
					if !composite_pass_key.is_empty() {
						self.ensure_composite_pass(gl, &composite_pass_key, &composite_define_list);
					}
				}
				PREWARM_UNIT_FXAA => {
					self.ensure_fxaa_pass(gl);
				}
				PREWARM_UNIT_AFTER_POST_PROCESS_COPY => {
					self.ensure_after_post_process_copy_pass(gl);
				}
				PREWARM_UNIT_GLARE => {
					self.ensure_glare_passes(gl);
				}
				PREWARM_UNIT_AMBIENT_OCCLUSION => {
					self.ensure_ambient_occlusion_passes(gl);
				}
				PREWARM_UNIT_CAPSULE_OCCLUSION => {
					self.ensure_capsule_occlusion_pass(gl, self.ambient_occlusion.get().is_enabled);
				}
				PREWARM_UNIT_DEPTH_RIM => {
					self.ensure_depth_rim_pass(gl);
				}
				PREWARM_UNIT_SCREEN_REFLECTION | PREWARM_UNIT_TEXTURED_SCREEN_REFLECTION => {
					let is_reduced = self.screen_reflection.get().resolution_scale < 1.0;
					self.read_screen_reflection_effect().ensure_passes(gl, is_reduced, unit.material_id == PREWARM_UNIT_TEXTURED_SCREEN_REFLECTION);
				}
				PREWARM_UNIT_SUBSURFACE_SCATTERING => {
					self.subsurface_scattering_pass.get_or_insert_with(SubsurfaceScatteringPass::default).ensure_passes(gl);
				}
				PREWARM_UNIT_AMBIENT_OCCLUSION_PREPASS => {
					if let Err(error) = self.get_ambient_occlusion_prepass(gl) {
						eprintln!("[PostProcessStack] 모서리 어둠의 미리 그리기를 짓지 못했다. {}", error);
					}
				}
				_ => {}
			}
		}
		unit_list.is_empty()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 원본 후처리 묶음 파일 읽기. (원본 뿌리 ../vanilla.js 나 VANILLA_JS_PATH, 0.4.3 에 옮긴 graphics3d/postprocessstack.js 가 없으면 옛 자리 toon/toonpostprocess.js, 둘 다 없으면 None)
	fn read_original_source() -> Option<String> {
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		std::fs::read_to_string(format!("{}/src/graphics3d/postprocessstack.js", path)).or_else(|_| std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonpostprocess.js", path))).ok()
	}

	/// 원본 파일에서 `const 이름 = ...` 뒤 첫 백틱 문자열을 읽는다. (원본 뿌리 ../vanilla.js, 없으면 None 이라 견주기를 건너뛴다)
	fn read_original_template(name: &str, after: &str) -> Option<String> {
		let source = read_original_source()?;
		let start = source.find(&format!("const {} = ", name))?;
		let tail_start = start + source[start..].find(after)? + after.len();
		let tail_end = tail_start + source[tail_start..].find("`;")?;
		Some(source[tail_start..tail_end].to_string())
	}

	//==============================================================================
	/// AO 흐림은 방향 유니폼 하나로 가로와 세로를 같이 하고, 키우기는 반 해상도 칸 2 x 2 쌍선형 네 탭이다. (원본 394f5af, 셰이더 글자까지 같다)
	//==============================================================================
	#[test]
	fn ambient_occlusion_blur_and_upsample_match_original() {
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.contains("uniform ivec2 blurDirection;"));
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.contains("cell + blurDirection * offset"));
		assert!(AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("ivec2 baseCell = ivec2(floor(point));"));
		assert!(!AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("GAUSSIAN_WEIGHTS"));
		assert!(!AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("nearestCell"));
		let Some(blur) = read_original_template("AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER", "AMBIENT_OCCLUSION_WEIGHT_CHUNK + `") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.ends_with(&blur), "흐림 셰이더가 원본과 다름");
		let upsample = read_original_template("AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER", "AMBIENT_OCCLUSION_WEIGHT_CHUNK + `").expect("원본 키우기");
		assert!(AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.ends_with(&upsample), "키우기 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// 캡슐 가림 조각과 캡슐만 셰이더, 키우기 셰이더의 바꿀 줄은 원본과 글자까지 같다. (키우기 캡슐 판은 기본 키우기에서 같은 두 바꿈으로 짓는다)
	//==============================================================================
	#[test]
	fn capsule_occlusion_shaders_match_original() {
		let capsule_upsample = read_capsule_upsample_fragment_shader();
		assert_eq!(capsule_upsample.matches(ambient_occlusion_capsule_chunk!()).count(), 1);
		assert!(capsule_upsample.contains(AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE));
		assert!(!capsule_upsample.contains(AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE));
		assert!(AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains(AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE));
		assert!(AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER.starts_with(concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_capsule_chunk!())));
		let Some(chunk) = read_original_template("AMBIENT_OCCLUSION_CAPSULE_CHUNK", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(ambient_occlusion_capsule_chunk!(), chunk, "캡슐 가림 조각이 원본과 다름");
		let capsule = read_original_template("AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER", "AMBIENT_OCCLUSION_CAPSULE_CHUNK + `").expect("원본 캡슐만");
		assert!(AMBIENT_OCCLUSION_CAPSULE_FRAGMENT_SHADER.ends_with(&capsule), "캡슐만 셰이더가 원본과 다름");
		let source = read_original_source().expect("원본");
		for (name, line) in [("AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE", AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE), ("AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE", AMBIENT_OCCLUSION_CAPSULE_UPSAMPLE_OUTPUT_LINE)] {
			assert!(source.contains(&format!("const {} = \"{}\";", name, line)), "{} 가 원본과 다름", name);
		}
	}

	//==============================================================================
	/// 가벼운 방식의 세 셰이더와 캡슐을 곱한 줄은 원본과 글자까지 같다. (공용 머리의 노멀 읽기는 기본 방식의 것과 같은 글이다)
	//==============================================================================
	#[test]
	fn light_ambient_occlusion_shaders_match_original() {
		let capsule_upsample = read_light_capsule_upsample_fragment_shader();
		assert!(capsule_upsample.contains(AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE) && !capsule_upsample.contains(AMBIENT_OCCLUSION_UPSAMPLE_OUTPUT_LINE));
		assert_eq!(capsule_upsample.matches(ambient_occlusion_capsule_chunk!()).count(), 1);
		let Some(common) = read_original_template("AMBIENT_OCCLUSION_LIGHT_COMMON_CHUNK", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		let normal = read_original_template("AMBIENT_OCCLUSION_NORMAL_GLSL", "`").expect("원본 노멀 읽기");
		assert_eq!(ambient_occlusion_light_common_chunk!(), common.replace("${AMBIENT_OCCLUSION_NORMAL_GLSL}", &normal), "가벼운 방식의 공용 머리가 원본과 다름");
		for (name, shader) in [("AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER", AMBIENT_OCCLUSION_LIGHT_FRAGMENT_SHADER), ("AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER", AMBIENT_OCCLUSION_LIGHT_BLUR_FRAGMENT_SHADER), ("AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER", AMBIENT_OCCLUSION_LIGHT_UPSAMPLE_FRAGMENT_SHADER)] {
			let body = read_original_template(name, "AMBIENT_OCCLUSION_LIGHT_COMMON_CHUNK + `").expect("원본 가벼운 방식");
			assert_eq!(shader, format!("{}{}", ambient_occlusion_light_common_chunk!(), body), "{} 가 원본과 다름", name);
		}
		let source = read_original_source().expect("원본");
		assert!(source.contains(&format!("const AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE = \"{}\";", AMBIENT_OCCLUSION_LIGHT_CAPSULE_UPSAMPLE_OUTPUT_LINE)));
	}

	//==============================================================================
	/// 깊이 림 셰이더는 원본 DEPTH_RIM_FRAGMENT_SHADER 와 글자까지 같다. (원본의 표 너비 자리는 128)
	//==============================================================================
	#[test]
	fn depth_rim_shader_matches_original() {
		assert!(DEPTH_RIM_FRAGMENT_SHADER.contains("ivec2(id % 128, id / 128)"));
		assert_eq!((SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1) as i32, LINE_STRENGTH_TABLE_WIDTH * LINE_STRENGTH_TABLE_WIDTH);
		let Some(shader) = read_original_template("DEPTH_RIM_FRAGMENT_SHADER", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(DEPTH_RIM_FRAGMENT_SHADER, shader.replace("${LINE_STRENGTH_TABLE_WIDTH}", "128"), "깊이 림 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// FXAA 와 대비 적응 샤픈 셰이더는 원본 FXAA_FRAGMENT_SHADER 와 글자까지 같다. (원본 b2bf1a9)
	//==============================================================================
	#[test]
	fn fxaa_shader_matches_original() {
		assert!(FXAA_FRAGMENT_SHADER.contains("uniform float sharpenStrength;"));
		assert!(FXAA_FRAGMENT_SHADER.contains("vec3 sharpen(vec3 color, vec2 coordinate)"));
		let Some(fxaa) = read_original_template("FXAA_FRAGMENT_SHADER", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(FXAA_FRAGMENT_SHADER, fxaa, "FXAA 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// 합성 셰이더는 원본 COMPOSITE_FRAGMENT_SHADER 와 글자까지 같다. (원본 7aca0c1, 톤매핑 곡선 정의와 색 표 정의가 든 것)
	//==============================================================================
	#[test]
	fn composite_shader_matches_original() {
		assert!(COMPOSITE_FRAGMENT_SHADER.contains("#ifdef TOON_COLOR_LOOKUP"));
		assert!(COMPOSITE_FRAGMENT_SHADER.contains("TOON_TONE_MAPPING_HABLE"));
		let Some(composite) = read_original_template("COMPOSITE_FRAGMENT_SHADER", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(COMPOSITE_FRAGMENT_SHADER, composite, "합성 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// 알파를 나르는 합성, FXAA, 옮기기 셰이더는 원본과 글자까지 같고, 합성은 바꾸는 자리가 하나씩 있다. (원본 setAlphaOutput)
	//==============================================================================
	#[test]
	fn alpha_output_shaders_match_original() {
		assert_eq!(COMPOSITE_FRAGMENT_SHADER.matches(COMPOSITE_MAIN_HEAD).count(), 1);
		assert_eq!(COMPOSITE_FRAGMENT_SHADER.matches(COMPOSITE_LIGHT_SUM).count(), 4);
		assert_eq!(COMPOSITE_FRAGMENT_SHADER.matches(COMPOSITE_MAIN_TAIL).count(), 1);
		let composite = read_composite_alpha_fragment_shader();
		assert!(composite.contains("vec3 shadeDisplay(vec3 light) {") && composite.ends_with(COMPOSITE_ALPHA_MAIN));
		assert_eq!((composite.matches("void main() {").count(), composite.matches(COMPOSITE_LIGHT_SUM).count()), (1, 0));
		let Some(main) = read_original_template("COMPOSITE_ALPHA_MAIN", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(COMPOSITE_ALPHA_MAIN, main, "알파 합성의 main 이 원본과 다름");
		for (name, shader) in [("COMPOSITE_MAIN_HEAD", COMPOSITE_MAIN_HEAD), ("COMPOSITE_MAIN_TAIL", COMPOSITE_MAIN_TAIL), ("FXAA_ALPHA_FRAGMENT_SHADER", FXAA_ALPHA_FRAGMENT_SHADER), ("AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER", AFTER_POST_PROCESS_COPY_ALPHA_FRAGMENT_SHADER)] {
			assert_eq!(shader, read_original_template(name, "`").expect("원본"), "{} 가 원본과 다름", name);
		}
	}

	//==============================================================================
	/// 정의 줄은 #version 다음 줄에 하나씩 들어가고, 정의가 없으면 소스가 그대로다. (원본 addCompositeDefines)
	//==============================================================================
	#[test]
	fn composite_defines_follow_version_line() {
		assert_eq!(add_composite_defines("#version 300 es\nvoid main() {}\n", &[]), "#version 300 es\nvoid main() {}\n");
		assert_eq!(add_composite_defines("#version 300 es\nvoid main() {}\n", &["A", "B"]), "#version 300 es\n#define A\n#define B\nvoid main() {}\n");
	}

	//==============================================================================
	/// 곡선마다 기본 흰 점과 정의 이름. (원본 TONE_MAPPING_DEFAULT_WHITE_POINT_TABLE, TONE_MAPPING_DEFINE_TABLE)
	//==============================================================================
	#[test]
	fn tone_mapping_tables() {
		assert_eq!(ToneMapping::Aces.read_define_name(), None);
		assert_eq!(ToneMapping::Neutral.read_define_name(), Some("TOON_TONE_MAPPING_NEUTRAL"));
		assert_eq!(ToneMapping::Hable.read_default_white_point(), Some(11.2));
		assert_eq!(ToneMapping::Reinhard.read_default_white_point(), Some(4.0));
		assert_eq!(ToneMapping::Linear.read_default_white_point(), None);
	}

	//==============================================================================
	/// 글레어 셰이더 셋은 원본과 글자까지 같고, 설정 다듬기는 원본 readGlareSettings 와 같다. (원본 9b79da1)
	//==============================================================================
	#[test]
	fn glare_shaders_match_original() {
		let glare = read_glare_settings(GlareSettings { is_enabled: true, streak_count: 12, pass_count: 9, attenuation: 1.5, strength: -1.0, rotation: f64::INFINITY });
		assert_eq!((glare.streak_count, glare.pass_count, glare.attenuation, glare.strength, glare.rotation), (8, 4, 1.0, 0.0, 0.0));
		let Some(extract) = read_original_template("GLARE_EXTRACT_FRAGMENT_SHADER", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(GLARE_EXTRACT_FRAGMENT_SHADER, extract, "글레어 뽑기 셰이더가 원본과 다름");
		let streak = read_original_template("GLARE_STREAK_FRAGMENT_SHADER", "`").expect("원본 줄");
		assert_eq!(GLARE_STREAK_FRAGMENT_SHADER, streak, "글레어 줄 셰이더가 원본과 다름");
		let add = read_original_template("GLARE_ADD_FRAGMENT_SHADER", "`").expect("원본 얹기");
		assert_eq!(GLARE_ADD_FRAGMENT_SHADER, add, "글레어 얹기 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// 품질 단계 따름. (원본 tests/graphics3d/toonpostprocessqualitychrome.test.mjs 와 같은 차례)
	/// 엔진이 없으면 따르지 않고, 단계마다 begin 에서 표본 수, FXAA, 모서리 어둠, 블룸, 글레어를 걸며, 요청한 표본 수가 바뀔 때만 씬 판을 다시 짓는다.
	/// 설정 함수를 부르거나 생성 옵션으로 주면 그 항목은 따르지 않고, set_quality_following 으로 다시 따른다. 해상도 배율은 RenderScale 을 따르지 않는다.
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn post_process_follows_engine_quality_settings() {
		use crate::core::engine::{Engine, EngineConfiguration};
		use crate::core::qualitysettings::QualityLevel;
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			panic!("창 없는 GL 컨텍스트를 짓지 못함");
		};
		crate::core::glstatecache::attach(&glow_context);
		let gl: &GlContext = &glow_context;
		let maximum_sample_count = unsafe { gl.get_parameter_i32(glow::MAX_SAMPLES) };
		let read_sample_count = |requested_sample_count: i32| if requested_sample_count < 2 { 0 } else { requested_sample_count.min(maximum_sample_count) };
		// 엔진이 없으면 따르지 않고 지금 값(보통 단계와 같음)을 쓴다.
		let mut free_post_process = PostProcessStack::new(gl, 64, 32).expect("후처리");
		free_post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((free_post_process.get_scene_render_target().get_sample_count(), free_post_process.is_fxaa_enabled(), free_post_process.is_ambient_occlusion_enabled(), free_post_process.get_bloom_resolution_scale(), free_post_process.get_glare().pass_count), (0, false, false, 0.5, 3));
		free_post_process.destroy(gl);
		let engine = Engine::new(EngineConfiguration::new());
		engine.get_quality_settings_mut().set_level(QualityLevel::Low);
		let mut post_process = PostProcessStack::new(gl, 64, 32).expect("후처리");
		let is_float_color = post_process.get_use_float_color();
		assert_eq!((post_process.get_scene_render_target().get_sample_count(), post_process.get_glare().pass_count, post_process.get_bloom_float_color()), (0, 2, false));
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.get_scene_render_target().get_width(), post_process.get_scene_render_target().get_height()), (64, 32), "RenderScale 을 곱하지 않음");
		// 단계 넷을 실행 중에 바꾼다.
		engine.get_quality_settings_mut().set_level(QualityLevel::High);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!(post_process.get_scene_render_target().get_sample_count(), read_sample_count(4));
		assert_eq!((post_process.is_fxaa_enabled(), post_process.is_ambient_occlusion_enabled(), post_process.get_ambient_occlusion().resolution_scale, post_process.get_bloom_float_color(), post_process.get_glare().pass_count), (false, true, 0.5, is_float_color, 3));
		engine.get_quality_settings_mut().set_level(QualityLevel::Ultra);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!(post_process.get_scene_render_target().get_sample_count(), read_sample_count(8));
		assert_eq!((post_process.is_fxaa_enabled(), post_process.get_ambient_occlusion().resolution_scale, post_process.get_glare().streak_count), (true, 1.0, 6));
		engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.get_scene_render_target().get_sample_count(), post_process.is_fxaa_enabled(), post_process.is_ambient_occlusion_enabled(), post_process.get_glare().streak_count), (0, false, false, 4));
		let medium_resource_serial = post_process.get_scene_render_target().get_resource_serial();
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!(post_process.get_scene_render_target().get_resource_serial(), medium_resource_serial, "요청한 표본 수가 같으면 다시 짓지 않는다");
		// 설정 함수를 부르면 그 항목은 따르지 않고, 다시 따르게 하면 지금 값이 걸린다.
		post_process.set_fxaa(true, 0.0);
		post_process.set_sample_count(gl, 2).expect("표본 수");
		assert!(!post_process.is_quality_following(QualityItem::Fxaa));
		assert!(!post_process.is_quality_following(QualityItem::PostProcessMsaaSampleCount));
		engine.get_quality_settings_mut().set_level(QualityLevel::Low);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.is_fxaa_enabled(), post_process.get_scene_render_target().get_sample_count()), (true, read_sample_count(2)));
		post_process.set_quality_following(QualityItem::Fxaa, true);
		post_process.set_quality_following(QualityItem::PostProcessMsaaSampleCount, true);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.is_fxaa_enabled(), post_process.get_scene_render_target().get_sample_count()), (false, 0));
		assert!(!post_process.is_quality_following(QualityItem::RenderScale));
		// 모서리 어둠 꼴만 정하면 켬과 해상도는 계속 단계를 따른다.
		post_process.set_ambient_occlusion_parameters(0.7, 0.4, 0.3);
		engine.get_quality_settings_mut().set_level(QualityLevel::High);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		let ambient_occlusion = post_process.get_ambient_occlusion();
		assert_eq!((ambient_occlusion.is_enabled, ambient_occlusion.intensity, ambient_occlusion.radius, ambient_occlusion.direct_lighting_strength), (true, 0.7, 0.4, 0.3));
		post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
		assert!(!post_process.is_quality_following(QualityItem::AmbientOcclusion) && !post_process.is_quality_following(QualityItem::AmbientOcclusionResolutionScale));
		// 모서리 어둠의 셈 방식은 품질 항목을 따르고, 설정 함수를 부르면 그 항목만 따르지 않는다.
		engine.get_quality_settings_mut().set_value(crate::QualityValue::AmbientOcclusionMethod(AmbientOcclusionMethod::Light));
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.get_ambient_occlusion_method(), post_process.is_quality_following(QualityItem::AmbientOcclusionMethod)), (AmbientOcclusionMethod::Light, true));
		post_process.set_ambient_occlusion_method(AmbientOcclusionMethod::Standard);
		engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.get_ambient_occlusion_method(), post_process.is_quality_following(QualityItem::AmbientOcclusionMethod)), (AmbientOcclusionMethod::Standard, false));
		post_process.set_quality_following(QualityItem::AmbientOcclusionMethod, true);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!(post_process.get_ambient_occlusion_method(), AmbientOcclusionMethod::Light);
		engine.get_quality_settings_mut().clear_value(QualityItem::AmbientOcclusionMethod);
		// 글레어는 줄 수와 패스 수를 바꾼 칸만 따르지 않는다.
		post_process.set_glare(GlareSettings { is_enabled: true, ..post_process.get_glare() });
		assert!(post_process.is_quality_following(QualityItem::GlareStreakCount) && post_process.is_quality_following(QualityItem::GlarePassCount));
		post_process.set_glare(GlareSettings { pass_count: 1, ..post_process.get_glare() });
		assert!(post_process.is_quality_following(QualityItem::GlareStreakCount) && !post_process.is_quality_following(QualityItem::GlarePassCount));
		engine.get_quality_settings_mut().set_level(QualityLevel::Ultra);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		assert_eq!((post_process.get_glare().streak_count, post_process.get_glare().pass_count), (6, 1));
		// 블룸 시작 배율과 반복 수 상한.
		post_process.set_bloom_resolution_scale(gl, 0.25).expect("블룸 배율");
		assert_eq!((post_process.bloom_effect.borrow().get_ping_render_target().get_width(), post_process.bloom_effect.borrow().get_ping_render_target().get_height()), (16, 8));
		assert!(!post_process.is_quality_following(QualityItem::BloomResolutionScale));
		post_process.set_bloom_levels(gl, 6, 1.0, 0.25).expect("다단 블룸");
		assert_eq!(post_process.get_bloom_level_count(), 6);
		assert_eq!(post_process.multi_level_bloom_effect.borrow().as_ref().map(|multi_level_bloom_effect| multi_level_bloom_effect.get_resolution_scale()), Some(0.25));
		post_process.set_bloom_maximum_iteration_count(gl, 3).expect("반복 수 상한");
		assert_eq!(post_process.get_bloom_level_count(), 3);
		assert_eq!(post_process.bloom_effect.borrow().get_iteration_count(), 2);
		post_process.set_bloom_maximum_iteration_count(gl, 1).expect("반복 수 상한");
		assert_eq!((post_process.get_bloom_level_count(), post_process.bloom_effect.borrow().get_iteration_count()), (1, 1));
		post_process.set_bloom_maximum_iteration_count(gl, 0).expect("반복 수 상한");
		assert_eq!((post_process.get_bloom_level_count(), post_process.bloom_effect.borrow().get_iteration_count()), (6, 2));
		post_process.set_bloom_levels(gl, 0, 1.0, 0.25).expect("기본 블룸");
		// 멀티샘플 판 버리기는 다시 지은 씬 판에도 남는다.
		post_process.set_multisample_discarded_after_resolve(true);
		post_process.set_sample_count(gl, 4).expect("표본 수");
		assert!(post_process.is_multisample_discarded_after_resolve() && post_process.get_scene_render_target().is_multisample_discarded_after_resolve());
		// 후처리 앞 그리기는 씬 판에 그려 톤매핑을 받고, end 가 비운다.
		let mut output_render_target = RenderTarget::new(gl, 64, 32, false, None).expect("출력 판");
		post_process.set_bloom(false, 0.0, 0.9, 1.6);
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		let received_output = std::rc::Rc::new(std::cell::Cell::new(None));
		let pass_received_output = received_output.clone();
		post_process.add_before_post_process_pass(move |pass_gl: &GlContext, output: ToonViewOutput| {
			pass_received_output.set(Some(output.output_viewport));
			unsafe {
				crate::core::glstatecache::clear_color(pass_gl, 0.5, 0.5, 0.5, 1.0);
				pass_gl.clear(glow::COLOR_BUFFER_BIT);
			}
		});
		assert_eq!(post_process.get_before_post_process_pass_count(), 1);
		post_process.end(gl, output_render_target.get_framebuffer(), [0, 0, 64, 32]);
		assert_eq!((post_process.get_before_post_process_pass_count(), received_output.get()), (0, Some([0, 0, 64, 32])));
		let mut pixel = [0u8; 4];
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, output_render_target.get_framebuffer());
			gl.read_pixels(32, 16, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, None);
		}
		assert!(pixel[0] > 40 && pixel[0] == pixel[1] && pixel[1] == pixel[2], "앞 그리기의 회색이 화면에 남아야 함: {:?}", pixel);
		output_render_target.destroy(gl);
		post_process.destroy(gl);
		// 생성 옵션으로 준 항목은 따르지 않는다.
		let mut option_post_process = PostProcessStack::new_with_options(gl, 64, 32, PostProcessStackOptions { sample_count: 2, use_float_color: false, ..PostProcessStackOptions::default() }).expect("후처리");
		assert!(!option_post_process.is_quality_following(QualityItem::PostProcessMsaaSampleCount) && !option_post_process.is_quality_following(QualityItem::Hdr));
		assert!(option_post_process.is_quality_following(QualityItem::Fxaa));
		assert_eq!((option_post_process.get_scene_render_target().get_sample_count(), option_post_process.get_use_float_color()), (read_sample_count(2), false));
		option_post_process.destroy(gl);
	}
}
