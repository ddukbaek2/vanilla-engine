//==============================================================================
//! 품질 설정. (두 엔진 공통 품질 단계와 설정 항목, 원본 core/qualitysettings.js)
//! - 단계(QualityLevel)마다 항목(QualityItem) 값 표를 쥐고, 지금 값 = 덮어쓴 값이 있으면 그 값, 없으면 지금 단계 표의 값이다.
//!   (언리얼 확장성 묶음 위에 게임 설정이 항목 하나만 덮어쓰는 꼴, 유니티 품질 단계와 URP 애셋 값)
//! - 엔진 기본값은 엔진이 정한다. 보통이 지금 엔진의 처음 값이고 두 엔진 모두 보통으로 시작한다. 기기를 보고 몰래 깎는 값은 없다.
//!   기기 한도(MAX_SAMPLES 같은 것)로 실제로 줄어드는 값은 read_effective_value 와 read_device_limits 로 보인다.
//! - 단계를 고르거나(set_level) 항목을 덮어써도(set_value) 덮어쓴 항목은 그대로다. 덮어쓰기를 풀려면 clear_value, clear_all_values.
//! - 받는 값은 범위로 잘라 쥐고 get_value 가 자른 값을 돌려준다. 유한하지 않은 수와 JSON 의 모르는 항목, 모르는 단계는 경고를 찍고 무시한다.
//! - 바뀜 알림은 바꾼 그 자리에서 부르지 않고 다음 프레임 첫머리에 엔진이 한 번 모아 부른다. (두 엔진 같음)
//!   그래서 알림 안에서 Engine::get_quality_settings 로 다시 빌려도 겹치지 않는다. get_value 는 바꾼 바로 다음 줄부터 새 값을 돌려준다.
//! - 자동 조절은 게임이 GraphicsQualityGovernor 를 지어 돌릴 때만 돈다. 엔진은 단계를 스스로 바꾸지 않는다.
//! - JSON 꼴은 두 엔진이 같다: { "level": "medium", "values": { 항목: 값 }, "levelValues": { 단계: { 항목: 값 } } } (키는 원본처럼 camelCase)
//!
//! # 예제
//! 단계 고르고 항목 하나 덮어쓰기
//! ```rust
//! use vanilla::{QualityItem, QualityLevel, QualitySettings, QualityValue};
//!
//! let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
//! quality_settings.set_level(QualityLevel::High);
//! quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(0));
//! let values = quality_settings.read_values();
//! assert_eq!(values.screen_msaa_sample_count, 0);
//! assert_eq!(values.post_process_msaa_sample_count, 4);
//! assert!(quality_settings.is_custom());
//! quality_settings.clear_value(QualityItem::ScreenMsaaSampleCount);
//! assert_eq!(quality_settings.get_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(4));
//! ```
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;

use crate::core::glcontext::GlContext;
use crate::core::samplecount::{choose_sample_count, read_supported_sample_count_list};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 엔진 기본 단계. (EngineConfiguration::quality_level 이 None 일 때)
const DEFAULT_QUALITY_LEVEL: QualityLevel = QualityLevel::Medium;

/// MSAA 표본 수 계단.
const SAMPLE_COUNT_STEP_LIST: [i32; 4] = [0, 2, 4, 8];

/// 그림자 맵 한 변의 범위. (픽셀, WebGL2 기기의 MAX_TEXTURE_SIZE 가 흔히 16384 까지다)
const SHADOW_RESOLUTION_MINIMUM: i32 = 16;
const SHADOW_RESOLUTION_MAXIMUM: i32 = 16384;

/// 물체 하나가 받는 점광 수의 상한. (LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 와 같다)
const POINT_LIGHT_LIMIT_MAXIMUM: i32 = 8;

/// 환경 반사 큐브 한 변의 범위.
const ENVIRONMENT_REFLECTION_RESOLUTION_MINIMUM: i32 = 16;
const ENVIRONMENT_REFLECTION_RESOLUTION_MAXIMUM: i32 = 1024;

/// 사람 피부 그림자 표본 수의 상한. (HumanSkinRenderer 의 표본 표 길이와 같다)
const SKIN_SHADOW_SAMPLE_COUNT_MAXIMUM: i32 = 24;

/// 블룸 반복 수 상한의 가장 큰 값. (0 은 제한 없음, PostProcessStack::set_bloom_maximum_iteration_count 와 같은 범위)
const BLOOM_MAXIMUM_ITERATION_COUNT_LIMIT: i32 = 16;

/// 툰 기능 비트의 상한. (원본 Number.MAX_SAFE_INTEGER, JSON 으로 두 엔진이 같은 값을 주고받는다)
const TOON_FEATURE_MASK_MAXIMUM: u64 = (1u64 << 53) - 1;

/// 품질 항목 수.
const QUALITY_ITEM_COUNT: usize = 47;

//==============================================================================
/// 품질 단계. (두 엔진 같은 이름, 원본 QualityLevel)
/// - 보통이 지금 엔진의 처음 값이다. 두 엔진 모두 보통으로 시작한다. (EngineConfiguration::quality_level)
///
/// # 예제
/// 단계 이름 읽고 되찾기
/// ```rust
/// use vanilla::QualityLevel;
///
/// assert_eq!(QualityLevel::default(), QualityLevel::Medium);
/// assert_eq!(QualityLevel::Ultra.as_str(), "ultra");
/// assert_eq!(QualityLevel::from_name("low"), Some(QualityLevel::Low));
/// assert_eq!(QualityLevel::from_name("epic"), None);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum QualityLevel {
	/// 낮음. (그림자, 점광 그림자, 화면 MSAA 를 끄고 렌더 배율을 줄인다. 유니티 URP 템플릿 Mobile, 언리얼 단계 0 에서 1 쯤)
	Low,
	/// 보통. (지금 엔진의 처음 값 그대로, 두 엔진 기본)
	#[default]
	Medium,
	/// 높음. (후처리 MSAA, 모서리 어둠, PCSS 를 켠다. 유니티 URP 템플릿 PC, 언리얼 Epic 쯤)
	High,
	/// 최고. (모두 켜고 가장 높은 값, 언리얼 Cinematic 쯤)
	Ultra,
}

impl QualityLevel {
	/// 모든 단계. (낮음, 보통, 높음, 최고 차례, 원본 단계 차례와 같다)
	pub const ALL: [QualityLevel; 4] = [QualityLevel::Low, QualityLevel::Medium, QualityLevel::High, QualityLevel::Ultra];

	//==============================================================================
	/// 단계 이름 반환. (원본 QualityLevel 의 글 값, JSON 에 쓰는 이름)
	///
	/// # 돌려줌
	/// "low", "medium", "high", "ultra" 가운데 하나.
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			QualityLevel::Low => {
				"low"
			}
			QualityLevel::Medium => {
				"medium"
			}
			QualityLevel::High => {
				"high"
			}
			QualityLevel::Ultra => {
				"ultra"
			}
		}
	}

	//==============================================================================
	/// 이름으로 단계 찾기. (as_str 의 거꾸로)
	///
	/// # 인자
	/// - `name`: 단계 이름. ("low" 같은 것)
	///
	/// # 돌려줌
	/// 그 이름의 단계. 모르는 이름이면 None.
	//==============================================================================
	pub fn from_name(name: &str) -> Option<QualityLevel> {
		QualityLevel::ALL.iter().copied().find(|level| level.as_str() == name)
	}

	//==============================================================================
	/// 단계 표의 차례 반환. (ALL 의 자리)
	//==============================================================================
	fn to_index(self) -> usize {
		match self {
			QualityLevel::Low => {
				0
			}
			QualityLevel::Medium => {
				1
			}
			QualityLevel::High => {
				2
			}
			QualityLevel::Ultra => {
				3
			}
		}
	}
}

//==============================================================================
/// 품질 항목. (QualitySettings 가 단계마다 값을 쥐는 설정 항목, 원본 QualityItem, 이름은 원본 글 값이고 JSON 키로도 쓴다)
///
/// # 예제
/// 항목 이름 읽고 되찾기
/// ```rust
/// use vanilla::QualityItem;
///
/// assert_eq!(QualityItem::ScreenMsaaSampleCount.as_str(), "screenMsaaSampleCount");
/// assert_eq!(QualityItem::from_name("renderScale"), Some(QualityItem::RenderScale));
/// assert!(QualityItem::ALL.contains(&QualityItem::Fxaa));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QualityItem {
	/// 기기 픽셀 비율 상한. (수, 0 이면 제한 없음, ViewManager::set_max_render_pixel_ratio 와 같은 뜻)
	MaxRenderPixelRatio,
	/// 3D 렌더 배율. (수, 0.05 ~ 4, UI 는 그대로)
	RenderScale,
	/// 화면 MSAA 표본 수. (0, 2, 4, 8)
	ScreenMsaaSampleCount,
	/// 툰 후처리 장면 판 MSAA 표본 수. (0, 2, 4, 8)
	PostProcessMsaaSampleCount,
	/// 툰 후처리 FXAA. (참, 거짓)
	Fxaa,
	/// 해 그림자를 그릴지. (참, 거짓. 게임이 지은 그림자를 그리고 끄는 것이고 그림자를 새로 짓지는 않는다)
	ShadowEnabled,
	/// 해 그림자 맵 한 변. (정수 픽셀, 16 ~ 16384)
	ShadowResolution,
	/// 해 그림자 거르기. (ShadowFilter)
	ShadowFilter,
	/// 점광 그림자를 그릴지. (참, 거짓)
	LocalShadowEnabled,
	/// 점광 그림자 아틀라스 한 변. (정수 픽셀, 16 ~ 16384)
	LocalShadowResolution,
	/// 점광 그림자 아틀라스 칸 한 변. (정수 픽셀, 16 ~ 16384)
	LocalShadowTileResolution,
	/// 캐릭터 그림자 맵 칸 한 변. (정수 픽셀, 0 이면 끔, 16 ~ 16384, 게임이 켠 칸(ShadowMap::set_character_shadow_enabled)의 크기를 정하고 끄는 것이고 칸을 켜는 것은 게임 몫)
	CharacterShadowResolution,
	/// 물체 하나가 받는 점광 수. (정수, 0 ~ 8, 장면이 드는 점광 수는 줄이지 않는다)
	PointLightLimit,
	/// 환경맵의 반사를 읽을지. (참, 거짓. 거짓이면 반사 큐브를 짓지 않고 환경의 확산 빛으로 대신한다. 환경맵을 거는 것은 게임 몫)
	EnvironmentReflection,
	/// 환경 반사 큐브 한 변. (정수 픽셀, 16 ~ 1024, 2 의 거듭제곱으로 내린다)
	EnvironmentReflectionResolution,
	/// 반사 프로브를 화소마다 섞을지. (참, 거짓. 거짓이면 물체 가운데가 든 프로브 하나만 비춘다)
	ReflectionProbeBlending,
	/// 반사 프로브의 상자 투영. (참, 거짓. 거짓이면 비친 벽이 물체의 자리를 따라 움직이지 않는다)
	ReflectionProbeBoxProjection,
	/// 라이트맵을 반 정밀도 실수 파일로 읽을지. (참, 거짓. 거짓이면 RGBM 그림을 읽어 메모리가 반이다, 읽을 때의 값을 쓴다)
	LightmapHdr,
	/// 방향 라이트맵을 읽을지. (참, 거짓. 거짓이면 노멀 맵이 구운 빛에 걸리지 않는다)
	LightmapDirectional,
	/// 라이트맵을 쌍삼차로 읽을지. (참, 거짓)
	LightmapBicubic,
	/// 툰 후처리 모서리 어둠(GTAO). (참, 거짓)
	AmbientOcclusion,
	/// 모서리 어둠의 셈 방식. (AmbientOcclusionMethod)
	AmbientOcclusionMethod,
	/// 모서리 어둠 판 해상도 배율. (수, 0.25 ~ 1)
	AmbientOcclusionResolutionScale,
	/// 캐릭터 캡슐 모서리 어둠. (참, 거짓)
	CapsuleAmbientOcclusion,
	/// 툰 후처리 깊이 림을 켠 장면에 그릴지. (참, 거짓. 거짓이면 켜도 그리지 않는다. 깊이 림을 켜는 것은 게임 몫)
	DepthRim,
	/// 블룸 판을 실수 판으로 둘지. (참, 거짓. 블룸을 켜는 것과 세기는 게임 몫)
	BloomHighPrecision,
	/// 블룸 시작 해상도 배율. (수, 0.25 ~ 1, 0.5 반, 0.25 사분의 일, 유니티 URP Bloom 의 Downscale)
	BloomResolutionScale,
	/// 블룸 반복 수 상한. (정수, 0 ~ 16, 0 이면 제한 없음, 유니티 URP Bloom 의 Max Iterations)
	BloomMaximumIterationCount,
	/// 툰 후처리 장면 판을 실수 판(HDR)으로 지을지. (참, 거짓)
	Hdr,
	/// 화면 바깥선 선의 판 몫. (수, 0.25 ~ 1)
	OutlineResolutionScale,
	/// 툰 파티클 수 몫. (수, 0 ~ 1)
	ParticleCountRatio,
	/// 텍스처 이방성. (정수, 0 이면 텍스처마다 준 대로, 1 이면 끔, 2 ~ 16 이면 그 값으로 강제)
	TextureAnisotropy,
	/// 텍스처 해상도 한계. (정수, 0 온 해상도, 1 반, 2 사분의 일, 3 팔분의 일)
	TextureMipmapLimit,
	/// 툰 렌더러에서 덜어 낼 기능 비트. (0 이상 정수, 0 이면 덜지 않음, 원본과 같은 상한 2^53 - 1)
	ToonFeatureMask,
	/// 사람 피부 그림자 표본 수. (정수, 1 ~ 24)
	SkinShadowSampleCount,
	/// 후처리 화면 공간 반사를 켠 장면에 그릴지. (참, 거짓. 거짓이면 켜도 그리지 않는다. 화면 공간 반사를 켜는 것은 게임 몫)
	ScreenSpaceReflection,
	/// 화면 공간 반사 판 해상도 배율. (수, 0.25 ~ 1)
	ScreenSpaceReflectionResolutionScale,
	/// 화면 공간 반사 광선 걸음 수. (정수, 1 ~ 256)
	ScreenSpaceReflectionStepCount,
	/// 렌즈 글레어 줄 수. (반올림한 정수, 2 ~ 8, PostProcessStack::set_glare 의 streak_count 와 같은 범위. 글레어를 켜는 것은 게임 몫)
	GlareStreakCount,
	/// 렌즈 글레어 줄마다 흐림 패스 수. (반올림한 정수, 1 ~ 4, PostProcessStack::set_glare 의 pass_count 와 같은 범위)
	GlarePassCount,
	/// 보기 노멀 판(MRT)을 쓸 때 지을지. (참, 거짓)
	ViewNormalTarget,
	/// 앞머리 그림자 길. (FrontHairShadowPath)
	FrontHairShadowPath,
	/// 그림자 꿰뚫음 값(ToonDrawOptions 의 shadow_extinction, LitMaterial::set_shadow_extinction)을 준 그리기에 걸지. (참, 거짓. 거짓이면 값을 줘도 무시한다)
	ShadowPenetration,
	/// 전역 LOD 배율. (수, 0.1 ~ 8, Engine::set_lod_bias 와 같은 뜻, 유니티 QualitySettings.lodBias)
	LodBias,
	/// 전역 뿌리기 밀도 배율. (수, 0 ~ 1, Engine::set_foliage_density_scale 과 같은 뜻, 밀도 배율을 받는 종류만 솎는다)
	FoliageDensityScale,
	/// UI 뒤 흐림을 그릴지. (참, 거짓, Graphic::set_backdrop_blur_enabled 와 같은 뜻)
	BackdropBlurEnabled,
	/// UI 뒤 흐림 해상도 배율. (수, 1 / 16 ~ 1, Graphic::set_backdrop_blur_resolution_scale 과 같은 뜻)
	BackdropBlurResolutionScale,
}

impl QualityItem {
	/// 모든 항목. (원본 항목 차례, read_values 와 JSON 과 알림의 바뀐 항목 목록이 이 차례다)
	pub const ALL: [QualityItem; QUALITY_ITEM_COUNT] = [
		QualityItem::MaxRenderPixelRatio,
		QualityItem::RenderScale,
		QualityItem::ScreenMsaaSampleCount,
		QualityItem::PostProcessMsaaSampleCount,
		QualityItem::Fxaa,
		QualityItem::ShadowEnabled,
		QualityItem::ShadowResolution,
		QualityItem::ShadowFilter,
		QualityItem::LocalShadowEnabled,
		QualityItem::LocalShadowResolution,
		QualityItem::LocalShadowTileResolution,
		QualityItem::CharacterShadowResolution,
		QualityItem::PointLightLimit,
		QualityItem::EnvironmentReflection,
		QualityItem::EnvironmentReflectionResolution,
		QualityItem::ReflectionProbeBlending,
		QualityItem::ReflectionProbeBoxProjection,
		QualityItem::LightmapHdr,
		QualityItem::LightmapDirectional,
		QualityItem::LightmapBicubic,
		QualityItem::AmbientOcclusion,
		QualityItem::AmbientOcclusionMethod,
		QualityItem::AmbientOcclusionResolutionScale,
		QualityItem::CapsuleAmbientOcclusion,
		QualityItem::DepthRim,
		QualityItem::BloomHighPrecision,
		QualityItem::BloomResolutionScale,
		QualityItem::BloomMaximumIterationCount,
		QualityItem::Hdr,
		QualityItem::OutlineResolutionScale,
		QualityItem::ParticleCountRatio,
		QualityItem::TextureAnisotropy,
		QualityItem::TextureMipmapLimit,
		QualityItem::ToonFeatureMask,
		QualityItem::SkinShadowSampleCount,
		QualityItem::ScreenSpaceReflection,
		QualityItem::ScreenSpaceReflectionResolutionScale,
		QualityItem::ScreenSpaceReflectionStepCount,
		QualityItem::GlareStreakCount,
		QualityItem::GlarePassCount,
		QualityItem::ViewNormalTarget,
		QualityItem::FrontHairShadowPath,
		QualityItem::ShadowPenetration,
		QualityItem::LodBias,
		QualityItem::FoliageDensityScale,
		QualityItem::BackdropBlurEnabled,
		QualityItem::BackdropBlurResolutionScale,
	];

	//==============================================================================
	/// 항목 이름 반환. (원본 QualityItem 의 글 값, JSON 키)
	///
	/// # 돌려줌
	/// camelCase 항목 이름. ("screenMsaaSampleCount" 같은 것)
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			QualityItem::MaxRenderPixelRatio => {
				"maxRenderPixelRatio"
			}
			QualityItem::RenderScale => {
				"renderScale"
			}
			QualityItem::ScreenMsaaSampleCount => {
				"screenMsaaSampleCount"
			}
			QualityItem::PostProcessMsaaSampleCount => {
				"postProcessMsaaSampleCount"
			}
			QualityItem::Fxaa => {
				"fxaa"
			}
			QualityItem::ShadowEnabled => {
				"shadowEnabled"
			}
			QualityItem::ShadowResolution => {
				"shadowResolution"
			}
			QualityItem::ShadowFilter => {
				"shadowFilter"
			}
			QualityItem::LocalShadowEnabled => {
				"localShadowEnabled"
			}
			QualityItem::LocalShadowResolution => {
				"localShadowResolution"
			}
			QualityItem::LocalShadowTileResolution => {
				"localShadowTileResolution"
			}
			QualityItem::CharacterShadowResolution => {
				"characterShadowResolution"
			}
			QualityItem::PointLightLimit => {
				"pointLightLimit"
			}
			QualityItem::EnvironmentReflection => {
				"environmentReflection"
			}
			QualityItem::EnvironmentReflectionResolution => {
				"environmentReflectionResolution"
			}
			QualityItem::ReflectionProbeBlending => {
				"reflectionProbeBlending"
			}
			QualityItem::ReflectionProbeBoxProjection => {
				"reflectionProbeBoxProjection"
			}
			QualityItem::LightmapHdr => {
				"lightmapHdr"
			}
			QualityItem::LightmapDirectional => {
				"lightmapDirectional"
			}
			QualityItem::LightmapBicubic => {
				"lightmapBicubic"
			}
			QualityItem::AmbientOcclusion => {
				"ambientOcclusion"
			}
			QualityItem::AmbientOcclusionMethod => {
				"ambientOcclusionMethod"
			}
			QualityItem::AmbientOcclusionResolutionScale => {
				"ambientOcclusionResolutionScale"
			}
			QualityItem::CapsuleAmbientOcclusion => {
				"capsuleAmbientOcclusion"
			}
			QualityItem::DepthRim => {
				"depthRim"
			}
			QualityItem::BloomHighPrecision => {
				"bloomHighPrecision"
			}
			QualityItem::BloomResolutionScale => {
				"bloomResolutionScale"
			}
			QualityItem::BloomMaximumIterationCount => {
				"bloomMaximumIterationCount"
			}
			QualityItem::Hdr => {
				"hdr"
			}
			QualityItem::OutlineResolutionScale => {
				"outlineResolutionScale"
			}
			QualityItem::ParticleCountRatio => {
				"particleCountRatio"
			}
			QualityItem::TextureAnisotropy => {
				"textureAnisotropy"
			}
			QualityItem::TextureMipmapLimit => {
				"textureMipmapLimit"
			}
			QualityItem::ToonFeatureMask => {
				"toonFeatureMask"
			}
			QualityItem::SkinShadowSampleCount => {
				"skinShadowSampleCount"
			}
			QualityItem::ScreenSpaceReflection => {
				"screenSpaceReflection"
			}
			QualityItem::ScreenSpaceReflectionResolutionScale => {
				"screenSpaceReflectionResolutionScale"
			}
			QualityItem::ScreenSpaceReflectionStepCount => {
				"screenSpaceReflectionStepCount"
			}
			QualityItem::GlareStreakCount => {
				"glareStreakCount"
			}
			QualityItem::GlarePassCount => {
				"glarePassCount"
			}
			QualityItem::ViewNormalTarget => {
				"viewNormalTarget"
			}
			QualityItem::FrontHairShadowPath => {
				"frontHairShadowPath"
			}
			QualityItem::ShadowPenetration => {
				"shadowPenetration"
			}
			QualityItem::LodBias => {
				"lodBias"
			}
			QualityItem::FoliageDensityScale => {
				"foliageDensityScale"
			}
			QualityItem::BackdropBlurEnabled => {
				"backdropBlurEnabled"
			}
			QualityItem::BackdropBlurResolutionScale => {
				"backdropBlurResolutionScale"
			}
		}
	}

	//==============================================================================
	/// 이름으로 항목 찾기. (as_str 의 거꾸로)
	///
	/// # 인자
	/// - `name`: 항목 이름. ("renderScale" 같은 것)
	///
	/// # 돌려줌
	/// 그 이름의 항목. 모르는 이름이면 None.
	//==============================================================================
	pub fn from_name(name: &str) -> Option<QualityItem> {
		match name {
			"maxRenderPixelRatio" => {
				Some(QualityItem::MaxRenderPixelRatio)
			}
			"renderScale" => {
				Some(QualityItem::RenderScale)
			}
			"screenMsaaSampleCount" => {
				Some(QualityItem::ScreenMsaaSampleCount)
			}
			"postProcessMsaaSampleCount" => {
				Some(QualityItem::PostProcessMsaaSampleCount)
			}
			"fxaa" => {
				Some(QualityItem::Fxaa)
			}
			"shadowEnabled" => {
				Some(QualityItem::ShadowEnabled)
			}
			"shadowResolution" => {
				Some(QualityItem::ShadowResolution)
			}
			"shadowFilter" => {
				Some(QualityItem::ShadowFilter)
			}
			"localShadowEnabled" => {
				Some(QualityItem::LocalShadowEnabled)
			}
			"localShadowResolution" => {
				Some(QualityItem::LocalShadowResolution)
			}
			"localShadowTileResolution" => {
				Some(QualityItem::LocalShadowTileResolution)
			}
			"characterShadowResolution" => {
				Some(QualityItem::CharacterShadowResolution)
			}
			"pointLightLimit" => {
				Some(QualityItem::PointLightLimit)
			}
			"environmentReflection" => {
				Some(QualityItem::EnvironmentReflection)
			}
			"environmentReflectionResolution" => {
				Some(QualityItem::EnvironmentReflectionResolution)
			}
			"reflectionProbeBlending" => {
				Some(QualityItem::ReflectionProbeBlending)
			}
			"reflectionProbeBoxProjection" => {
				Some(QualityItem::ReflectionProbeBoxProjection)
			}
			"lightmapHdr" => {
				Some(QualityItem::LightmapHdr)
			}
			"lightmapDirectional" => {
				Some(QualityItem::LightmapDirectional)
			}
			"lightmapBicubic" => {
				Some(QualityItem::LightmapBicubic)
			}
			"ambientOcclusion" => {
				Some(QualityItem::AmbientOcclusion)
			}
			"ambientOcclusionMethod" => {
				Some(QualityItem::AmbientOcclusionMethod)
			}
			"ambientOcclusionResolutionScale" => {
				Some(QualityItem::AmbientOcclusionResolutionScale)
			}
			"capsuleAmbientOcclusion" => {
				Some(QualityItem::CapsuleAmbientOcclusion)
			}
			"depthRim" => {
				Some(QualityItem::DepthRim)
			}
			"bloomHighPrecision" => {
				Some(QualityItem::BloomHighPrecision)
			}
			"bloomResolutionScale" => {
				Some(QualityItem::BloomResolutionScale)
			}
			"bloomMaximumIterationCount" => {
				Some(QualityItem::BloomMaximumIterationCount)
			}
			"hdr" => {
				Some(QualityItem::Hdr)
			}
			"outlineResolutionScale" => {
				Some(QualityItem::OutlineResolutionScale)
			}
			"particleCountRatio" => {
				Some(QualityItem::ParticleCountRatio)
			}
			"textureAnisotropy" => {
				Some(QualityItem::TextureAnisotropy)
			}
			"textureMipmapLimit" => {
				Some(QualityItem::TextureMipmapLimit)
			}
			"toonFeatureMask" => {
				Some(QualityItem::ToonFeatureMask)
			}
			"skinShadowSampleCount" => {
				Some(QualityItem::SkinShadowSampleCount)
			}
			"screenSpaceReflection" => {
				Some(QualityItem::ScreenSpaceReflection)
			}
			"screenSpaceReflectionResolutionScale" => {
				Some(QualityItem::ScreenSpaceReflectionResolutionScale)
			}
			"screenSpaceReflectionStepCount" => {
				Some(QualityItem::ScreenSpaceReflectionStepCount)
			}
			"glareStreakCount" => {
				Some(QualityItem::GlareStreakCount)
			}
			"glarePassCount" => {
				Some(QualityItem::GlarePassCount)
			}
			"viewNormalTarget" => {
				Some(QualityItem::ViewNormalTarget)
			}
			"frontHairShadowPath" => {
				Some(QualityItem::FrontHairShadowPath)
			}
			"shadowPenetration" => {
				Some(QualityItem::ShadowPenetration)
			}
			"lodBias" => {
				Some(QualityItem::LodBias)
			}
			"foliageDensityScale" => {
				Some(QualityItem::FoliageDensityScale)
			}
			"backdropBlurEnabled" => {
				Some(QualityItem::BackdropBlurEnabled)
			}
			"backdropBlurResolutionScale" => {
				Some(QualityItem::BackdropBlurResolutionScale)
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 항목 차례 반환. (ALL 의 자리)
	//==============================================================================
	fn to_index(self) -> usize {
		self as usize
	}
}

//==============================================================================
/// 해 그림자 거르기. (QualityItem::ShadowFilter 의 값, 원본 ShadowFilter)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShadowFilter {
	/// 하드웨어 거르기 한 번. (유니티 URP 부드러운 그림자를 끈 것과 같다)
	Hard,
	/// 3x3 PCF. (지금 엔진의 거르기)
	#[default]
	Pcf3x3,
	/// PCSS, 가린 것 찾기 16 탭과 거르기 16 탭.
	Pcss16,
	/// PCSS, 가린 것 찾기 32 탭과 거르기 32 탭.
	Pcss32,
}

impl ShadowFilter {
	//==============================================================================
	/// 이름 반환. (원본 글 값, JSON 에 쓰는 이름)
	///
	/// # 돌려줌
	/// "hard", "pcf3x3", "pcss16", "pcss32" 가운데 하나.
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			ShadowFilter::Hard => {
				"hard"
			}
			ShadowFilter::Pcf3x3 => {
				"pcf3x3"
			}
			ShadowFilter::Pcss16 => {
				"pcss16"
			}
			ShadowFilter::Pcss32 => {
				"pcss32"
			}
		}
	}

	//==============================================================================
	/// 이름으로 찾기. (as_str 의 거꾸로)
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 그 이름의 값. 모르는 이름이면 None.
	//==============================================================================
	pub fn from_name(name: &str) -> Option<ShadowFilter> {
		[ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16, ShadowFilter::Pcss32].into_iter().find(|shadow_filter| shadow_filter.as_str() == name)
	}
}

//==============================================================================
/// 모서리 어둠의 셈 방식. (QualityItem::AmbientOcclusionMethod 의 값, 원본 AmbientOcclusionMethod, PostProcessStack::set_ambient_occlusion_method 로 바로 정할 수도 있다)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AmbientOcclusionMethod {
	/// 기본. (칸마다 표본 48 개, 노멀과 깊이를 읽는 가로 흐림과 세로 흐림)
	#[default]
	Standard,
	/// 가벼운 방식. (칸마다 표본 6 개, 깊이만 보는 흐림 한 번, 폰과 태블릿에서 모서리 어둠의 값이 기본의 3분의 1 안팎이다)
	Light,
}

impl AmbientOcclusionMethod {
	//==============================================================================
	/// 이름 반환. (원본 글 값, JSON 에 쓰는 이름)
	///
	/// # 돌려줌
	/// "standard", "light" 가운데 하나.
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			AmbientOcclusionMethod::Standard => {
				"standard"
			}
			AmbientOcclusionMethod::Light => {
				"light"
			}
		}
	}

	//==============================================================================
	/// 이름으로 찾기. (as_str 의 거꾸로)
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 그 이름의 값. 모르는 이름이면 None.
	//==============================================================================
	pub fn from_name(name: &str) -> Option<AmbientOcclusionMethod> {
		[AmbientOcclusionMethod::Standard, AmbientOcclusionMethod::Light].into_iter().find(|ambient_occlusion_method| ambient_occlusion_method.as_str() == name)
	}
}

//==============================================================================
/// 앞머리 그림자 길. (QualityItem::FrontHairShadowPath 의 값, 원본 FrontHairShadowPath, DrawQueue3D::set_hair_shadow 의 path 로 바로 정할 수도 있다)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FrontHairShadowPath {
	/// 가짜 그림자 메시. (머리카락 모형을 화면에서 밀어 얼굴에 그린다, 가장자리가 또렷하고 깊이 판이 없다)
	#[default]
	Mesh,
	/// 화면 공간. (머리카락의 깊이 판을 얼굴이 읽는다, 가장자리가 부드럽다)
	ScreenSpace,
}

impl FrontHairShadowPath {
	//==============================================================================
	/// 이름 반환. (원본 글 값, JSON 에 쓰는 이름)
	///
	/// # 돌려줌
	/// "mesh", "screenSpace" 가운데 하나.
	//==============================================================================
	pub fn as_str(self) -> &'static str {
		match self {
			FrontHairShadowPath::Mesh => {
				"mesh"
			}
			FrontHairShadowPath::ScreenSpace => {
				"screenSpace"
			}
		}
	}

	//==============================================================================
	/// 이름으로 찾기. (as_str 의 거꾸로)
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 그 이름의 값. 모르는 이름이면 None.
	//==============================================================================
	pub fn from_name(name: &str) -> Option<FrontHairShadowPath> {
		[FrontHairShadowPath::Mesh, FrontHairShadowPath::ScreenSpace].into_iter().find(|front_hair_shadow_path| front_hair_shadow_path.as_str() == name)
	}
}

//==============================================================================
/// 화면 MSAA 길. (EngineConfiguration::screen_msaa_path 의 값, 원본 ScreenMsaaPath)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScreenMsaaPath {
	/// 엔진이 화면 판을 지어 MSAA 를 맡는다. (실행 중 바꾼 표본 수가 다음 프레임부터 걸린다)
	Engine,
	/// 창이나 캔버스의 멀티샘플(데스크탑 GL 설정, 웹 캔버스 antialias)로 맡는다. (기본, 만들 때의 값으로 정해지고, 실행 중 바꾸면 다음 실행부터 걸린다)
	#[default]
	Canvas,
}

//==============================================================================
/// 화면 판을 창(캔버스)에 푸는 길. (Graphic::get_screen_msaa_resolve_path 의 값, 원본 ScreenMsaaResolvePath)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScreenMsaaResolvePath {
	/// 화면 판이 없다. (창에 바로 그린다)
	#[default]
	None,
	/// 멀티샘플 화면 판을 창에 블릿 한 번으로 푼다. (두 판의 색 형식이 같을 때)
	Direct,
	/// 같은 형식의 판에 먼저 푼 뒤 창으로 옮긴다. (창 색 형식이 다를 때, 블릿 두 번)
	TwoPass,
}

//==============================================================================
/// 품질 항목 값 하나. (항목과 값의 꼴을 타입으로 묶은 것, 원본은 (항목, 값) 짝)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QualityValue {
	/// 기기 픽셀 비율 상한. (수, 0 이면 제한 없음, ViewManager::set_max_render_pixel_ratio 와 같은 뜻)
	MaxRenderPixelRatio(f64),
	/// 3D 렌더 배율. (수, 0.05 ~ 4, UI 는 그대로)
	RenderScale(f64),
	/// 화면 MSAA 표본 수. (0, 2, 4, 8)
	ScreenMsaaSampleCount(i32),
	/// 툰 후처리 장면 판 MSAA 표본 수. (0, 2, 4, 8)
	PostProcessMsaaSampleCount(i32),
	/// 툰 후처리 FXAA. (참, 거짓)
	Fxaa(bool),
	/// 해 그림자를 그릴지. (참, 거짓. 게임이 지은 그림자를 그리고 끄는 것이고 그림자를 새로 짓지는 않는다)
	ShadowEnabled(bool),
	/// 해 그림자 맵 한 변. (정수 픽셀, 16 ~ 16384)
	ShadowResolution(i32),
	/// 해 그림자 거르기. (ShadowFilter)
	ShadowFilter(ShadowFilter),
	/// 점광 그림자를 그릴지. (참, 거짓)
	LocalShadowEnabled(bool),
	/// 점광 그림자 아틀라스 한 변. (정수 픽셀, 16 ~ 16384)
	LocalShadowResolution(i32),
	/// 점광 그림자 아틀라스 칸 한 변. (정수 픽셀, 16 ~ 16384)
	LocalShadowTileResolution(i32),
	/// 캐릭터 그림자 맵 칸 한 변. (정수 픽셀, 0 이면 끔, 16 ~ 16384)
	CharacterShadowResolution(i32),
	/// 물체 하나가 받는 점광 수. (정수, 0 ~ 8, 장면이 드는 점광 수는 줄이지 않는다)
	PointLightLimit(i32),
	/// 환경맵의 반사를 읽을지. (참, 거짓. 거짓이면 반사 큐브를 짓지 않고 환경의 확산 빛으로 대신한다. 환경맵을 거는 것은 게임 몫)
	EnvironmentReflection(bool),
	/// 환경 반사 큐브 한 변. (정수 픽셀, 16 ~ 1024, 2 의 거듭제곱으로 내린다)
	EnvironmentReflectionResolution(i32),
	/// 반사 프로브를 화소마다 섞을지. (참, 거짓. 거짓이면 물체 가운데가 든 프로브 하나만 비춘다)
	ReflectionProbeBlending(bool),
	/// 반사 프로브의 상자 투영. (참, 거짓. 거짓이면 비친 벽이 물체의 자리를 따라 움직이지 않는다)
	ReflectionProbeBoxProjection(bool),
	/// 라이트맵을 반 정밀도 실수 파일로 읽을지. (참, 거짓. 거짓이면 RGBM 그림을 읽어 메모리가 반이다, 읽을 때의 값을 쓴다)
	LightmapHdr(bool),
	/// 방향 라이트맵을 읽을지. (참, 거짓. 거짓이면 노멀 맵이 구운 빛에 걸리지 않는다)
	LightmapDirectional(bool),
	/// 라이트맵을 쌍삼차로 읽을지. (참, 거짓)
	LightmapBicubic(bool),
	/// 툰 후처리 모서리 어둠(GTAO). (참, 거짓)
	AmbientOcclusion(bool),
	/// 모서리 어둠의 셈 방식. (AmbientOcclusionMethod)
	AmbientOcclusionMethod(AmbientOcclusionMethod),
	/// 모서리 어둠 판 해상도 배율. (수, 0.25 ~ 1)
	AmbientOcclusionResolutionScale(f64),
	/// 캐릭터 캡슐 모서리 어둠. (참, 거짓)
	CapsuleAmbientOcclusion(bool),
	/// 깊이 림을 그릴지.
	DepthRim(bool),
	/// 블룸 판을 실수 판으로 둘지. (참, 거짓. 블룸을 켜는 것과 세기는 게임 몫)
	BloomHighPrecision(bool),
	/// 블룸 시작 해상도 배율. (수, 0.25 ~ 1)
	BloomResolutionScale(f64),
	/// 블룸 반복 수 상한. (정수, 0 ~ 16, 0 이면 제한 없음)
	BloomMaximumIterationCount(i32),
	/// 툰 후처리 장면 판을 실수 판(HDR)으로 지을지. (참, 거짓)
	Hdr(bool),
	/// 화면 바깥선 선의 판 몫. (수, 0.25 ~ 1)
	OutlineResolutionScale(f64),
	/// 툰 파티클 수 몫. (수, 0 ~ 1)
	ParticleCountRatio(f64),
	/// 텍스처 이방성. (정수, 0 이면 텍스처마다 준 대로, 1 이면 끔, 2 ~ 16 이면 그 값으로 강제)
	TextureAnisotropy(i32),
	/// 텍스처 해상도 한계. (정수, 0 온 해상도, 1 반, 2 사분의 일, 3 팔분의 일)
	TextureMipmapLimit(i32),
	/// 툰 렌더러에서 덜어 낼 기능 비트. (0 이상 정수, 0 이면 덜지 않음, 원본과 같은 상한 2^53 - 1)
	ToonFeatureMask(u64),
	/// 사람 피부 그림자 표본 수. (정수, 1 ~ 24)
	SkinShadowSampleCount(i32),
	/// 툰 후처리 화면 공간 반사. (참, 거짓)
	ScreenSpaceReflection(bool),
	/// 화면 공간 반사 판 해상도 배율. (수, 0.25 ~ 1)
	ScreenSpaceReflectionResolutionScale(f64),
	/// 화면 공간 반사 광선 걸음 수. (정수, 1 ~ 256)
	ScreenSpaceReflectionStepCount(i32),
	/// 렌즈 글레어 줄 수. (반올림한 정수, 2 ~ 8, PostProcessStack::set_glare 의 streak_count 와 같은 범위. 글레어를 켜는 것은 게임 몫)
	GlareStreakCount(i32),
	/// 렌즈 글레어 줄마다 흐림 패스 수. (반올림한 정수, 1 ~ 4, PostProcessStack::set_glare 의 pass_count 와 같은 범위)
	GlarePassCount(i32),
	/// 보기 노멀 판(MRT)을 쓸 때 지을지. (참, 거짓)
	ViewNormalTarget(bool),
	/// 앞머리 그림자 길. (FrontHairShadowPath)
	FrontHairShadowPath(FrontHairShadowPath),
	/// 그림자 꿰뚫음 값(ToonDrawOptions 의 shadow_extinction, LitMaterial::set_shadow_extinction)을 준 그리기에 걸지. (참, 거짓. 거짓이면 값을 줘도 무시한다)
	ShadowPenetration(bool),
	/// 전역 LOD 배율. (수, 0.1 ~ 8, Engine::set_lod_bias 와 같은 뜻, 유니티 QualitySettings.lodBias)
	LodBias(f64),
	/// 전역 뿌리기 밀도 배율. (수, 0 ~ 1, Engine::set_foliage_density_scale 과 같은 뜻, 밀도 배율을 받는 종류만 솎는다)
	FoliageDensityScale(f64),
	/// UI 뒤 흐림을 그릴지. (참, 거짓, Graphic::set_backdrop_blur_enabled 와 같은 뜻)
	BackdropBlurEnabled(bool),
	/// UI 뒤 흐림 해상도 배율. (수, 1 / 16 ~ 1, Graphic::set_backdrop_blur_resolution_scale 과 같은 뜻)
	BackdropBlurResolutionScale(f64),
}

impl QualityValue {
	//==============================================================================
	/// 이 값의 항목 반환.
	///
	/// # 돌려줌
	/// 값이 속한 품질 항목.
	///
	/// # 예제
	/// 값에서 항목 꺼내기
	/// ```rust
	/// use vanilla::{QualityItem, QualityValue};
	///
	/// assert_eq!(QualityValue::RenderScale(0.5).get_item(), QualityItem::RenderScale);
	/// ```
	//==============================================================================
	pub fn get_item(&self) -> QualityItem {
		match self {
			QualityValue::MaxRenderPixelRatio(_) => {
				QualityItem::MaxRenderPixelRatio
			}
			QualityValue::RenderScale(_) => {
				QualityItem::RenderScale
			}
			QualityValue::ScreenMsaaSampleCount(_) => {
				QualityItem::ScreenMsaaSampleCount
			}
			QualityValue::PostProcessMsaaSampleCount(_) => {
				QualityItem::PostProcessMsaaSampleCount
			}
			QualityValue::Fxaa(_) => {
				QualityItem::Fxaa
			}
			QualityValue::ShadowEnabled(_) => {
				QualityItem::ShadowEnabled
			}
			QualityValue::ShadowResolution(_) => {
				QualityItem::ShadowResolution
			}
			QualityValue::ShadowFilter(_) => {
				QualityItem::ShadowFilter
			}
			QualityValue::LocalShadowEnabled(_) => {
				QualityItem::LocalShadowEnabled
			}
			QualityValue::LocalShadowResolution(_) => {
				QualityItem::LocalShadowResolution
			}
			QualityValue::LocalShadowTileResolution(_) => {
				QualityItem::LocalShadowTileResolution
			}
			QualityValue::CharacterShadowResolution(_) => {
				QualityItem::CharacterShadowResolution
			}
			QualityValue::PointLightLimit(_) => {
				QualityItem::PointLightLimit
			}
			QualityValue::EnvironmentReflection(_) => {
				QualityItem::EnvironmentReflection
			}
			QualityValue::EnvironmentReflectionResolution(_) => {
				QualityItem::EnvironmentReflectionResolution
			}
			QualityValue::ReflectionProbeBlending(_) => {
				QualityItem::ReflectionProbeBlending
			}
			QualityValue::ReflectionProbeBoxProjection(_) => {
				QualityItem::ReflectionProbeBoxProjection
			}
			QualityValue::LightmapHdr(_) => {
				QualityItem::LightmapHdr
			}
			QualityValue::LightmapDirectional(_) => {
				QualityItem::LightmapDirectional
			}
			QualityValue::LightmapBicubic(_) => {
				QualityItem::LightmapBicubic
			}
			QualityValue::AmbientOcclusion(_) => {
				QualityItem::AmbientOcclusion
			}
			QualityValue::AmbientOcclusionMethod(_) => {
				QualityItem::AmbientOcclusionMethod
			}
			QualityValue::AmbientOcclusionResolutionScale(_) => {
				QualityItem::AmbientOcclusionResolutionScale
			}
			QualityValue::CapsuleAmbientOcclusion(_) => {
				QualityItem::CapsuleAmbientOcclusion
			}
			QualityValue::DepthRim(_) => {
				QualityItem::DepthRim
			}
			QualityValue::BloomHighPrecision(_) => {
				QualityItem::BloomHighPrecision
			}
			QualityValue::BloomResolutionScale(_) => {
				QualityItem::BloomResolutionScale
			}
			QualityValue::BloomMaximumIterationCount(_) => {
				QualityItem::BloomMaximumIterationCount
			}
			QualityValue::Hdr(_) => {
				QualityItem::Hdr
			}
			QualityValue::OutlineResolutionScale(_) => {
				QualityItem::OutlineResolutionScale
			}
			QualityValue::ParticleCountRatio(_) => {
				QualityItem::ParticleCountRatio
			}
			QualityValue::TextureAnisotropy(_) => {
				QualityItem::TextureAnisotropy
			}
			QualityValue::TextureMipmapLimit(_) => {
				QualityItem::TextureMipmapLimit
			}
			QualityValue::ToonFeatureMask(_) => {
				QualityItem::ToonFeatureMask
			}
			QualityValue::SkinShadowSampleCount(_) => {
				QualityItem::SkinShadowSampleCount
			}
			QualityValue::ScreenSpaceReflection(_) => {
				QualityItem::ScreenSpaceReflection
			}
			QualityValue::ScreenSpaceReflectionResolutionScale(_) => {
				QualityItem::ScreenSpaceReflectionResolutionScale
			}
			QualityValue::ScreenSpaceReflectionStepCount(_) => {
				QualityItem::ScreenSpaceReflectionStepCount
			}
			QualityValue::GlareStreakCount(_) => {
				QualityItem::GlareStreakCount
			}
			QualityValue::GlarePassCount(_) => {
				QualityItem::GlarePassCount
			}
			QualityValue::ViewNormalTarget(_) => {
				QualityItem::ViewNormalTarget
			}
			QualityValue::FrontHairShadowPath(_) => {
				QualityItem::FrontHairShadowPath
			}
			QualityValue::ShadowPenetration(_) => {
				QualityItem::ShadowPenetration
			}
			QualityValue::LodBias(_) => {
				QualityItem::LodBias
			}
			QualityValue::FoliageDensityScale(_) => {
				QualityItem::FoliageDensityScale
			}
			QualityValue::BackdropBlurEnabled(_) => {
				QualityItem::BackdropBlurEnabled
			}
			QualityValue::BackdropBlurResolutionScale(_) => {
				QualityItem::BackdropBlurResolutionScale
			}
		}
	}
}

//==============================================================================
/// 품질 값 묶음. (항목마다 칸 하나, 원본 readValues() 가 돌려주는 얼린 객체의 짝, 칸은 snake_case)
/// - Default 는 엔진 기본 단계(보통)의 값이다.
///
/// # 예제
/// 엔진 기본 단계의 값 읽기
/// ```rust
/// use vanilla::{QualityLevel, QualitySettings, QualityValues};
///
/// let quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
/// let values: QualityValues = quality_settings.read_values();
/// assert_eq!(values, QualityValues::default());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityValues {
	/// 기기 픽셀 비율 상한. (수, 0 이면 제한 없음, ViewManager::set_max_render_pixel_ratio 와 같은 뜻)
	pub max_render_pixel_ratio: f64,
	/// 3D 렌더 배율. (수, 0.05 ~ 4, UI 는 그대로)
	pub render_scale: f64,
	/// 화면 MSAA 표본 수. (0, 2, 4, 8)
	pub screen_msaa_sample_count: i32,
	/// 툰 후처리 장면 판 MSAA 표본 수. (0, 2, 4, 8)
	pub post_process_msaa_sample_count: i32,
	/// 툰 후처리 FXAA. (참, 거짓)
	pub fxaa: bool,
	/// 해 그림자를 그릴지. (참, 거짓. 게임이 지은 그림자를 그리고 끄는 것이고 그림자를 새로 짓지는 않는다)
	pub shadow_enabled: bool,
	/// 해 그림자 맵 한 변. (정수 픽셀, 16 ~ 16384)
	pub shadow_resolution: i32,
	/// 해 그림자 거르기. (ShadowFilter)
	pub shadow_filter: ShadowFilter,
	/// 점광 그림자를 그릴지. (참, 거짓)
	pub local_shadow_enabled: bool,
	/// 점광 그림자 아틀라스 한 변. (정수 픽셀, 16 ~ 16384)
	pub local_shadow_resolution: i32,
	/// 점광 그림자 아틀라스 칸 한 변. (정수 픽셀, 16 ~ 16384)
	pub local_shadow_tile_resolution: i32,
	/// 캐릭터 그림자 맵 칸 한 변. (정수 픽셀, 0 이면 끔, 16 ~ 16384)
	pub character_shadow_resolution: i32,
	/// 물체 하나가 받는 점광 수. (정수, 0 ~ 8, 장면이 드는 점광 수는 줄이지 않는다)
	pub point_light_limit: i32,
	/// 환경맵의 반사를 읽을지. (참, 거짓. 거짓이면 반사 큐브를 짓지 않고 환경의 확산 빛으로 대신한다. 환경맵을 거는 것은 게임 몫)
	pub environment_reflection: bool,
	/// 환경 반사 큐브 한 변. (정수 픽셀, 16 ~ 1024, 2 의 거듭제곱으로 내린다)
	pub environment_reflection_resolution: i32,
	/// 반사 프로브를 화소마다 섞을지. (참, 거짓. 거짓이면 물체 가운데가 든 프로브 하나만 비춘다)
	pub reflection_probe_blending: bool,
	/// 반사 프로브의 상자 투영. (참, 거짓. 거짓이면 비친 벽이 물체의 자리를 따라 움직이지 않는다)
	pub reflection_probe_box_projection: bool,
	/// 라이트맵을 반 정밀도 실수 파일로 읽을지. (참, 거짓. 거짓이면 RGBM 그림을 읽어 메모리가 반이다, 읽을 때의 값을 쓴다)
	pub lightmap_hdr: bool,
	/// 방향 라이트맵을 읽을지. (참, 거짓. 거짓이면 노멀 맵이 구운 빛에 걸리지 않는다)
	pub lightmap_directional: bool,
	/// 라이트맵을 쌍삼차로 읽을지. (참, 거짓)
	pub lightmap_bicubic: bool,
	/// 툰 후처리 모서리 어둠(GTAO). (참, 거짓)
	pub ambient_occlusion: bool,
	/// 모서리 어둠의 셈 방식. (AmbientOcclusionMethod)
	pub ambient_occlusion_method: AmbientOcclusionMethod,
	/// 모서리 어둠 판 해상도 배율. (수, 0.25 ~ 1)
	pub ambient_occlusion_resolution_scale: f64,
	/// 캐릭터 캡슐 모서리 어둠. (참, 거짓)
	pub capsule_ambient_occlusion: bool,
	/// 깊이 림을 켠 장면에 그릴지. (거짓이면 켜도 그리지 않는다)
	pub depth_rim: bool,
	/// 블룸 판을 실수 판으로 둘지. (참, 거짓. 블룸을 켜는 것과 세기는 게임 몫)
	pub bloom_high_precision: bool,
	/// 블룸 시작 해상도 배율. (수, 0.25 ~ 1, 0.5 반, 0.25 사분의 일)
	pub bloom_resolution_scale: f64,
	/// 블룸 반복 수 상한. (정수, 0 ~ 16, 0 이면 제한 없음)
	pub bloom_maximum_iteration_count: i32,
	/// 툰 후처리 장면 판을 실수 판(HDR)으로 지을지. (참, 거짓)
	pub hdr: bool,
	/// 화면 바깥선 선의 판 몫. (수, 0.25 ~ 1)
	pub outline_resolution_scale: f64,
	/// 툰 파티클 수 몫. (수, 0 ~ 1)
	pub particle_count_ratio: f64,
	/// 텍스처 이방성. (정수, 0 이면 텍스처마다 준 대로, 1 이면 끔, 2 ~ 16 이면 그 값으로 강제)
	pub texture_anisotropy: i32,
	/// 텍스처 해상도 한계. (정수, 0 온 해상도, 1 반, 2 사분의 일, 3 팔분의 일)
	pub texture_mipmap_limit: i32,
	/// 툰 렌더러에서 덜어 낼 기능 비트. (0 이상 정수, 0 이면 덜지 않음, 원본과 같은 상한 2^53 - 1)
	pub toon_feature_mask: u64,
	/// 사람 피부 그림자 표본 수. (정수, 1 ~ 24)
	pub skin_shadow_sample_count: i32,
	/// 툰 후처리 화면 공간 반사. (참, 거짓)
	pub screen_space_reflection: bool,
	/// 화면 공간 반사 판 해상도 배율. (수, 0.25 ~ 1)
	pub screen_space_reflection_resolution_scale: f64,
	/// 화면 공간 반사 광선 걸음 수. (정수, 1 ~ 256)
	pub screen_space_reflection_step_count: i32,
	/// 렌즈 글레어 줄 수. (반올림한 정수, 2 ~ 8, PostProcessStack::set_glare 의 streak_count 와 같은 범위. 글레어를 켜는 것은 게임 몫)
	pub glare_streak_count: i32,
	/// 렌즈 글레어 줄마다 흐림 패스 수. (반올림한 정수, 1 ~ 4, PostProcessStack::set_glare 의 pass_count 와 같은 범위)
	pub glare_pass_count: i32,
	/// 보기 노멀 판(MRT)을 쓸 때 지을지. (참, 거짓)
	pub view_normal_target: bool,
	/// 앞머리 그림자 길. (FrontHairShadowPath)
	pub front_hair_shadow_path: FrontHairShadowPath,
	/// 그림자 꿰뚫음 값(ToonDrawOptions 의 shadow_extinction, LitMaterial::set_shadow_extinction)을 준 그리기에 걸지. (참, 거짓. 거짓이면 값을 줘도 무시한다)
	pub shadow_penetration: bool,
	/// 전역 LOD 배율. (수, 0.1 ~ 8, Engine::set_lod_bias 와 같은 뜻, 유니티 QualitySettings.lodBias)
	pub lod_bias: f64,
	/// 전역 뿌리기 밀도 배율. (수, 0 ~ 1, Engine::set_foliage_density_scale 과 같은 뜻, 밀도 배율을 받는 종류만 솎는다)
	pub foliage_density_scale: f64,
	/// UI 뒤 흐림을 그릴지. (참, 거짓, Graphic::set_backdrop_blur_enabled 와 같은 뜻)
	pub backdrop_blur_enabled: bool,
	/// UI 뒤 흐림 해상도 배율. (수, 1 / 16 ~ 1, Graphic::set_backdrop_blur_resolution_scale 과 같은 뜻)
	pub backdrop_blur_resolution_scale: f64,
}

impl Default for QualityValues {
	//==============================================================================
	/// 엔진 기본 단계(보통)의 값.
	//==============================================================================
	fn default() -> QualityValues {
		QualityValues::from_level(DEFAULT_QUALITY_LEVEL)
	}
}

impl QualityValues {
	//==============================================================================
	/// 엔진 기본 단계 표의 값 짓기. (게임이 고치지 않은 단계 값)
	///
	/// # 인자
	/// - `level`: 단계.
	///
	/// # 돌려줌
	/// 그 단계의 엔진 기본 값.
	///
	/// # 예제
	/// 낮음 단계의 기본 값 보기
	/// ```rust
	/// use vanilla::{QualityLevel, QualityValues};
	///
	/// let values = QualityValues::from_level(QualityLevel::Low);
	/// assert_eq!(values.screen_msaa_sample_count, 0);
	/// assert_eq!(values.render_scale, 0.8);
	/// ```
	//==============================================================================
	pub fn from_level(level: QualityLevel) -> QualityValues {
		match level {
			QualityLevel::Low => {
				QualityValues {
				max_render_pixel_ratio: 2.0,
				render_scale: 0.8,
				screen_msaa_sample_count: 0,
				post_process_msaa_sample_count: 0,
				fxaa: false,
				shadow_enabled: false,
				shadow_resolution: 1024,
				shadow_filter: ShadowFilter::Hard,
				local_shadow_enabled: false,
				local_shadow_resolution: 1024,
				local_shadow_tile_resolution: 512,
				character_shadow_resolution: 0,
				point_light_limit: 4,
				environment_reflection: false,
				environment_reflection_resolution: 64,
				reflection_probe_blending: false,
				reflection_probe_box_projection: false,
				lightmap_hdr: false,
				lightmap_directional: false,
				lightmap_bicubic: false,
				ambient_occlusion: false,
				ambient_occlusion_method: AmbientOcclusionMethod::Standard,
				ambient_occlusion_resolution_scale: 0.5,
				capsule_ambient_occlusion: false,
				depth_rim: false,
				bloom_high_precision: false,
				bloom_resolution_scale: 0.5,
				bloom_maximum_iteration_count: 0,
				hdr: true,
				outline_resolution_scale: 0.5,
				particle_count_ratio: 0.5,
				texture_anisotropy: 1,
				texture_mipmap_limit: 1,
				toon_feature_mask: 0,
				skin_shadow_sample_count: 4,
				screen_space_reflection: false,
				screen_space_reflection_resolution_scale: 0.5,
				screen_space_reflection_step_count: 48,
				glare_streak_count: 4,
				glare_pass_count: 2,
				view_normal_target: false,
				front_hair_shadow_path: FrontHairShadowPath::Mesh,
				shadow_penetration: false,
				lod_bias: 0.4,
				foliage_density_scale: 0.5,
				backdrop_blur_enabled: false,
				backdrop_blur_resolution_scale: 0.25,
				}
			}
			QualityLevel::Medium => {
				QualityValues {
				max_render_pixel_ratio: 0.0,
				render_scale: 1.0,
				screen_msaa_sample_count: 4,
				post_process_msaa_sample_count: 0,
				fxaa: false,
				shadow_enabled: true,
				shadow_resolution: 2048,
				shadow_filter: ShadowFilter::Pcf3x3,
				local_shadow_enabled: true,
				local_shadow_resolution: 2048,
				local_shadow_tile_resolution: 1024,
				character_shadow_resolution: 0,
				point_light_limit: 8,
				environment_reflection: true,
				environment_reflection_resolution: 128,
				reflection_probe_blending: true,
				reflection_probe_box_projection: true,
				lightmap_hdr: true,
				lightmap_directional: true,
				lightmap_bicubic: false,
				ambient_occlusion: false,
				ambient_occlusion_method: AmbientOcclusionMethod::Standard,
				ambient_occlusion_resolution_scale: 0.5,
				capsule_ambient_occlusion: false,
				depth_rim: true,
				bloom_high_precision: false,
				bloom_resolution_scale: 0.5,
				bloom_maximum_iteration_count: 0,
				hdr: true,
				outline_resolution_scale: 1.0,
				particle_count_ratio: 1.0,
				texture_anisotropy: 0,
				texture_mipmap_limit: 0,
				toon_feature_mask: 0,
				skin_shadow_sample_count: 12,
				screen_space_reflection: false,
				screen_space_reflection_resolution_scale: 0.5,
				screen_space_reflection_step_count: 48,
				glare_streak_count: 4,
				glare_pass_count: 3,
				view_normal_target: false,
				front_hair_shadow_path: FrontHairShadowPath::Mesh,
				shadow_penetration: true,
				lod_bias: 1.0,
				foliage_density_scale: 1.0,
				backdrop_blur_enabled: true,
				backdrop_blur_resolution_scale: 1.0,
				}
			}
			QualityLevel::High => {
				QualityValues {
				max_render_pixel_ratio: 0.0,
				render_scale: 1.0,
				screen_msaa_sample_count: 4,
				post_process_msaa_sample_count: 4,
				fxaa: false,
				shadow_enabled: true,
				shadow_resolution: 2048,
				shadow_filter: ShadowFilter::Pcss16,
				local_shadow_enabled: true,
				local_shadow_resolution: 2048,
				local_shadow_tile_resolution: 1024,
				character_shadow_resolution: 1024,
				point_light_limit: 8,
				environment_reflection: true,
				environment_reflection_resolution: 256,
				reflection_probe_blending: true,
				reflection_probe_box_projection: true,
				lightmap_hdr: true,
				lightmap_directional: true,
				lightmap_bicubic: true,
				ambient_occlusion: true,
				ambient_occlusion_method: AmbientOcclusionMethod::Standard,
				ambient_occlusion_resolution_scale: 0.5,
				capsule_ambient_occlusion: true,
				depth_rim: true,
				bloom_high_precision: true,
				bloom_resolution_scale: 0.5,
				bloom_maximum_iteration_count: 0,
				hdr: true,
				outline_resolution_scale: 1.0,
				particle_count_ratio: 1.0,
				texture_anisotropy: 0,
				texture_mipmap_limit: 0,
				toon_feature_mask: 0,
				skin_shadow_sample_count: 12,
				screen_space_reflection: true,
				screen_space_reflection_resolution_scale: 0.5,
				screen_space_reflection_step_count: 48,
				glare_streak_count: 4,
				glare_pass_count: 3,
				view_normal_target: true,
				front_hair_shadow_path: FrontHairShadowPath::ScreenSpace,
				shadow_penetration: true,
				lod_bias: 1.0,
				foliage_density_scale: 1.0,
				backdrop_blur_enabled: true,
				backdrop_blur_resolution_scale: 1.0,
				}
			}
			QualityLevel::Ultra => {
				QualityValues {
				max_render_pixel_ratio: 0.0,
				render_scale: 1.0,
				screen_msaa_sample_count: 8,
				post_process_msaa_sample_count: 8,
				fxaa: true,
				shadow_enabled: true,
				shadow_resolution: 4096,
				shadow_filter: ShadowFilter::Pcss32,
				local_shadow_enabled: true,
				local_shadow_resolution: 4096,
				local_shadow_tile_resolution: 2048,
				character_shadow_resolution: 2048,
				point_light_limit: 8,
				environment_reflection: true,
				environment_reflection_resolution: 256,
				reflection_probe_blending: true,
				reflection_probe_box_projection: true,
				lightmap_hdr: true,
				lightmap_directional: true,
				lightmap_bicubic: true,
				ambient_occlusion: true,
				ambient_occlusion_method: AmbientOcclusionMethod::Standard,
				ambient_occlusion_resolution_scale: 1.0,
				capsule_ambient_occlusion: true,
				depth_rim: true,
				bloom_high_precision: true,
				bloom_resolution_scale: 0.5,
				bloom_maximum_iteration_count: 0,
				hdr: true,
				outline_resolution_scale: 1.0,
				particle_count_ratio: 1.0,
				texture_anisotropy: 8,
				texture_mipmap_limit: 0,
				toon_feature_mask: 0,
				skin_shadow_sample_count: 24,
				screen_space_reflection: true,
				screen_space_reflection_resolution_scale: 1.0,
				screen_space_reflection_step_count: 96,
				glare_streak_count: 6,
				glare_pass_count: 3,
				view_normal_target: true,
				front_hair_shadow_path: FrontHairShadowPath::ScreenSpace,
				shadow_penetration: true,
				lod_bias: 2.0,
				foliage_density_scale: 1.0,
				backdrop_blur_enabled: true,
				backdrop_blur_resolution_scale: 1.0,
				}
			}
		}
	}

	//==============================================================================
	/// 항목 값 하나 반환.
	///
	/// # 인자
	/// - `item`: 항목.
	///
	/// # 돌려줌
	/// 그 항목의 값.
	//==============================================================================
	pub fn get_value(&self, item: QualityItem) -> QualityValue {
		match item {
			QualityItem::MaxRenderPixelRatio => {
				QualityValue::MaxRenderPixelRatio(self.max_render_pixel_ratio)
			}
			QualityItem::RenderScale => {
				QualityValue::RenderScale(self.render_scale)
			}
			QualityItem::ScreenMsaaSampleCount => {
				QualityValue::ScreenMsaaSampleCount(self.screen_msaa_sample_count)
			}
			QualityItem::PostProcessMsaaSampleCount => {
				QualityValue::PostProcessMsaaSampleCount(self.post_process_msaa_sample_count)
			}
			QualityItem::Fxaa => {
				QualityValue::Fxaa(self.fxaa)
			}
			QualityItem::ShadowEnabled => {
				QualityValue::ShadowEnabled(self.shadow_enabled)
			}
			QualityItem::ShadowResolution => {
				QualityValue::ShadowResolution(self.shadow_resolution)
			}
			QualityItem::ShadowFilter => {
				QualityValue::ShadowFilter(self.shadow_filter)
			}
			QualityItem::LocalShadowEnabled => {
				QualityValue::LocalShadowEnabled(self.local_shadow_enabled)
			}
			QualityItem::LocalShadowResolution => {
				QualityValue::LocalShadowResolution(self.local_shadow_resolution)
			}
			QualityItem::LocalShadowTileResolution => {
				QualityValue::LocalShadowTileResolution(self.local_shadow_tile_resolution)
			}
			QualityItem::CharacterShadowResolution => {
				QualityValue::CharacterShadowResolution(self.character_shadow_resolution)
			}
			QualityItem::PointLightLimit => {
				QualityValue::PointLightLimit(self.point_light_limit)
			}
			QualityItem::EnvironmentReflection => {
				QualityValue::EnvironmentReflection(self.environment_reflection)
			}
			QualityItem::EnvironmentReflectionResolution => {
				QualityValue::EnvironmentReflectionResolution(self.environment_reflection_resolution)
			}
			QualityItem::ReflectionProbeBlending => {
				QualityValue::ReflectionProbeBlending(self.reflection_probe_blending)
			}
			QualityItem::ReflectionProbeBoxProjection => {
				QualityValue::ReflectionProbeBoxProjection(self.reflection_probe_box_projection)
			}
			QualityItem::LightmapHdr => {
				QualityValue::LightmapHdr(self.lightmap_hdr)
			}
			QualityItem::LightmapDirectional => {
				QualityValue::LightmapDirectional(self.lightmap_directional)
			}
			QualityItem::LightmapBicubic => {
				QualityValue::LightmapBicubic(self.lightmap_bicubic)
			}
			QualityItem::AmbientOcclusion => {
				QualityValue::AmbientOcclusion(self.ambient_occlusion)
			}
			QualityItem::AmbientOcclusionMethod => {
				QualityValue::AmbientOcclusionMethod(self.ambient_occlusion_method)
			}
			QualityItem::AmbientOcclusionResolutionScale => {
				QualityValue::AmbientOcclusionResolutionScale(self.ambient_occlusion_resolution_scale)
			}
			QualityItem::CapsuleAmbientOcclusion => {
				QualityValue::CapsuleAmbientOcclusion(self.capsule_ambient_occlusion)
			}
			QualityItem::DepthRim => {
				QualityValue::DepthRim(self.depth_rim)
			}
			QualityItem::BloomHighPrecision => {
				QualityValue::BloomHighPrecision(self.bloom_high_precision)
			}
			QualityItem::BloomResolutionScale => {
				QualityValue::BloomResolutionScale(self.bloom_resolution_scale)
			}
			QualityItem::BloomMaximumIterationCount => {
				QualityValue::BloomMaximumIterationCount(self.bloom_maximum_iteration_count)
			}
			QualityItem::Hdr => {
				QualityValue::Hdr(self.hdr)
			}
			QualityItem::OutlineResolutionScale => {
				QualityValue::OutlineResolutionScale(self.outline_resolution_scale)
			}
			QualityItem::ParticleCountRatio => {
				QualityValue::ParticleCountRatio(self.particle_count_ratio)
			}
			QualityItem::TextureAnisotropy => {
				QualityValue::TextureAnisotropy(self.texture_anisotropy)
			}
			QualityItem::TextureMipmapLimit => {
				QualityValue::TextureMipmapLimit(self.texture_mipmap_limit)
			}
			QualityItem::ToonFeatureMask => {
				QualityValue::ToonFeatureMask(self.toon_feature_mask)
			}
			QualityItem::SkinShadowSampleCount => {
				QualityValue::SkinShadowSampleCount(self.skin_shadow_sample_count)
			}
			QualityItem::ScreenSpaceReflection => {
				QualityValue::ScreenSpaceReflection(self.screen_space_reflection)
			}
			QualityItem::ScreenSpaceReflectionResolutionScale => {
				QualityValue::ScreenSpaceReflectionResolutionScale(self.screen_space_reflection_resolution_scale)
			}
			QualityItem::ScreenSpaceReflectionStepCount => {
				QualityValue::ScreenSpaceReflectionStepCount(self.screen_space_reflection_step_count)
			}
			QualityItem::GlareStreakCount => {
				QualityValue::GlareStreakCount(self.glare_streak_count)
			}
			QualityItem::GlarePassCount => {
				QualityValue::GlarePassCount(self.glare_pass_count)
			}
			QualityItem::ViewNormalTarget => {
				QualityValue::ViewNormalTarget(self.view_normal_target)
			}
			QualityItem::FrontHairShadowPath => {
				QualityValue::FrontHairShadowPath(self.front_hair_shadow_path)
			}
			QualityItem::ShadowPenetration => {
				QualityValue::ShadowPenetration(self.shadow_penetration)
			}
			QualityItem::LodBias => {
				QualityValue::LodBias(self.lod_bias)
			}
			QualityItem::FoliageDensityScale => {
				QualityValue::FoliageDensityScale(self.foliage_density_scale)
			}
			QualityItem::BackdropBlurEnabled => {
				QualityValue::BackdropBlurEnabled(self.backdrop_blur_enabled)
			}
			QualityItem::BackdropBlurResolutionScale => {
				QualityValue::BackdropBlurResolutionScale(self.backdrop_blur_resolution_scale)
			}
		}
	}

	//==============================================================================
	/// 항목 값 하나 쓰기. (범위를 보지 않고 그대로 쓴다, 범위로 자르는 것은 QualitySettings 가 받을 때 한다)
	///
	/// # 인자
	/// - `value`: 쓸 값.
	//==============================================================================
	pub fn set_value(&mut self, value: QualityValue) {
		match value {
			QualityValue::MaxRenderPixelRatio(value) => {
				self.max_render_pixel_ratio = value;
			}
			QualityValue::RenderScale(value) => {
				self.render_scale = value;
			}
			QualityValue::ScreenMsaaSampleCount(value) => {
				self.screen_msaa_sample_count = value;
			}
			QualityValue::PostProcessMsaaSampleCount(value) => {
				self.post_process_msaa_sample_count = value;
			}
			QualityValue::Fxaa(value) => {
				self.fxaa = value;
			}
			QualityValue::ShadowEnabled(value) => {
				self.shadow_enabled = value;
			}
			QualityValue::ShadowResolution(value) => {
				self.shadow_resolution = value;
			}
			QualityValue::ShadowFilter(value) => {
				self.shadow_filter = value;
			}
			QualityValue::LocalShadowEnabled(value) => {
				self.local_shadow_enabled = value;
			}
			QualityValue::LocalShadowResolution(value) => {
				self.local_shadow_resolution = value;
			}
			QualityValue::LocalShadowTileResolution(value) => {
				self.local_shadow_tile_resolution = value;
			}
			QualityValue::CharacterShadowResolution(value) => {
				self.character_shadow_resolution = value;
			}
			QualityValue::PointLightLimit(value) => {
				self.point_light_limit = value;
			}
			QualityValue::EnvironmentReflection(value) => {
				self.environment_reflection = value;
			}
			QualityValue::EnvironmentReflectionResolution(value) => {
				self.environment_reflection_resolution = value;
			}
			QualityValue::ReflectionProbeBlending(value) => {
				self.reflection_probe_blending = value;
			}
			QualityValue::ReflectionProbeBoxProjection(value) => {
				self.reflection_probe_box_projection = value;
			}
			QualityValue::LightmapHdr(value) => {
				self.lightmap_hdr = value;
			}
			QualityValue::LightmapDirectional(value) => {
				self.lightmap_directional = value;
			}
			QualityValue::LightmapBicubic(value) => {
				self.lightmap_bicubic = value;
			}
			QualityValue::AmbientOcclusion(value) => {
				self.ambient_occlusion = value;
			}
			QualityValue::AmbientOcclusionMethod(value) => {
				self.ambient_occlusion_method = value;
			}
			QualityValue::AmbientOcclusionResolutionScale(value) => {
				self.ambient_occlusion_resolution_scale = value;
			}
			QualityValue::CapsuleAmbientOcclusion(value) => {
				self.capsule_ambient_occlusion = value;
			}
			QualityValue::DepthRim(value) => {
				self.depth_rim = value;
			}
			QualityValue::BloomHighPrecision(value) => {
				self.bloom_high_precision = value;
			}
			QualityValue::BloomResolutionScale(value) => {
				self.bloom_resolution_scale = value;
			}
			QualityValue::BloomMaximumIterationCount(value) => {
				self.bloom_maximum_iteration_count = value;
			}
			QualityValue::Hdr(value) => {
				self.hdr = value;
			}
			QualityValue::OutlineResolutionScale(value) => {
				self.outline_resolution_scale = value;
			}
			QualityValue::ParticleCountRatio(value) => {
				self.particle_count_ratio = value;
			}
			QualityValue::TextureAnisotropy(value) => {
				self.texture_anisotropy = value;
			}
			QualityValue::TextureMipmapLimit(value) => {
				self.texture_mipmap_limit = value;
			}
			QualityValue::ToonFeatureMask(value) => {
				self.toon_feature_mask = value;
			}
			QualityValue::SkinShadowSampleCount(value) => {
				self.skin_shadow_sample_count = value;
			}
			QualityValue::ScreenSpaceReflection(value) => {
				self.screen_space_reflection = value;
			}
			QualityValue::ScreenSpaceReflectionResolutionScale(value) => {
				self.screen_space_reflection_resolution_scale = value;
			}
			QualityValue::ScreenSpaceReflectionStepCount(value) => {
				self.screen_space_reflection_step_count = value;
			}
			QualityValue::GlareStreakCount(value) => {
				self.glare_streak_count = value;
			}
			QualityValue::GlarePassCount(value) => {
				self.glare_pass_count = value;
			}
			QualityValue::ViewNormalTarget(value) => {
				self.view_normal_target = value;
			}
			QualityValue::FrontHairShadowPath(value) => {
				self.front_hair_shadow_path = value;
			}
			QualityValue::ShadowPenetration(value) => {
				self.shadow_penetration = value;
			}
			QualityValue::LodBias(value) => {
				self.lod_bias = value;
			}
			QualityValue::FoliageDensityScale(value) => {
				self.foliage_density_scale = value;
			}
			QualityValue::BackdropBlurEnabled(value) => {
				self.backdrop_blur_enabled = value;
			}
			QualityValue::BackdropBlurResolutionScale(value) => {
				self.backdrop_blur_resolution_scale = value;
			}
		}
	}
}

//==============================================================================
/// 기기 한도. (QualitySettings::read_device_limits, 원본 readDeviceLimits 가 돌려주는 객체)
///
/// # 예제
/// 기기가 받는 표본 수보다 많이 고르지 않게 하기
/// ```rust
/// use vanilla::{QualityDeviceLimits, QualitySettings, QualityValue};
///
/// fn limit_sample_count(quality_settings: &mut QualitySettings, wanted_sample_count: i32) {
/// 	// No limit until the device has been read.
/// 	let maximum_sample_count = quality_settings.read_device_limits().map(|limits: QualityDeviceLimits| limits.maximum_sample_count).unwrap_or(wanted_sample_count);
/// 	quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(wanted_sample_count.min(maximum_sample_count)));
/// }
///
/// let mut quality_settings = QualitySettings::new(vanilla::QualityLevel::High, &[]);
/// limit_sample_count(&mut quality_settings, 4);
/// assert_eq!(quality_settings.read_values().screen_msaa_sample_count, 4);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityDeviceLimits {
	/// GL MAX_SAMPLES.
	pub maximum_sample_count: i32,
	/// 이방성 상한. (EXT_texture_filter_anisotropic 이 없으면 1)
	pub maximum_anisotropy: f32,
	/// GL MAX_TEXTURE_SIZE.
	pub maximum_texture_size: i32,
	/// 실수 판(RGBA16F)에 그릴 수 있는지.
	pub is_float_color_supported: bool,
}

//==============================================================================
/// 바뀜 알림 리스너 번호. (add_change_listener 가 돌려주고 remove_change_listener 에 넘긴다)
///
/// # 예제
/// 화면을 닫을 때 떼도록 번호 쥐고 있기
/// ```rust
/// use vanilla::{QualityLevel, QualityListenerId, QualitySettings};
///
/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
/// let listener_id: QualityListenerId = quality_settings.add_change_listener(Box::new(|_values, _item_list| {}));
/// assert!(quality_settings.remove_change_listener(listener_id));
/// assert!(!quality_settings.remove_change_listener(listener_id));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QualityListenerId(u64);

/// 바뀜 알림 리스너. (지금 값 모두와 지난 알림 뒤로 값이 달라진 항목)
pub type QualityChangeListener = Box<dyn FnMut(&QualityValues, &[QualityItem])>;

//==============================================================================
/// 모아 둔 바뀜 알림 한 번. (엔진이 품질 설정 빌림을 놓은 뒤 리스너를 부르려고 꺼낸다)
//==============================================================================
pub(crate) struct QualityChangeNotification {
	/// 알릴 지금 값.
	pub(crate) values: QualityValues,
	/// 바뀐 항목. (QualityItem 차례)
	pub(crate) changed_item_list: Vec<QualityItem>,
	/// 이번에 부를 리스너. (더한 차례, 부르기 전에 아직 붙어 있는지 다시 본다)
	pub(crate) listener_entry_list: Vec<(QualityListenerId, Rc<RefCell<QualityChangeListener>>)>,
}

impl QualityChangeNotification {
	//==============================================================================
	/// 리스너 하나 부르기. (이미 불리는 중이라 빌릴 수 없으면 건너뛴다)
	///
	/// # 인자
	/// - `listener`: 부를 리스너.
	//==============================================================================
	pub(crate) fn call_listener(&self, listener: &Rc<RefCell<QualityChangeListener>>) {
		match listener.try_borrow_mut() {
			Ok(mut listener) => {
				(listener)(&self.values, &self.changed_item_list);
			}
			Err(_) => {
				eprintln!("QualitySettings: change listener is already running, skipped.");
			}
		}
	}
}

//==============================================================================
/// 품질 설정. (두 엔진 공통 품질 단계와 설정 항목, 원본 QualitySettings)
/// - 엔진은 EngineConfiguration 의 quality_level, quality_values 로 하나 짓는다. (Engine::get_quality_settings, get_quality_settings_mut)
/// - 바뀜 알림은 다음 프레임 첫머리에 엔진이 한 번 모아 부른다. 엔진 없이 쓸 때는 부르는 쪽이 dispatch_changes 를 부른다.
///
/// # 예제
/// 처음 실행이면 최고 화질로 맞추고 그 뒤로는 저장한 것을 쓰기
/// ```rust
/// use vanilla::{QualityItem, QualityLevel, QualitySettings, QualityValue};
///
/// let saved_quality: Option<String> = None;
/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
/// match saved_quality {
/// 	Some(saved_quality) => {
/// 		quality_settings.apply_json(&saved_quality).unwrap();
/// 	}
/// 	None => {
/// 		quality_settings.set_level(QualityLevel::Ultra);
/// 	}
/// }
/// quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(2));
/// let json = quality_settings.to_json();
/// assert_eq!(json, r#"{"level":"ultra","values":{"screenMsaaSampleCount":2},"levelValues":{}}"#);
/// assert_eq!(quality_settings.get_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(2));
/// ```
//==============================================================================
pub struct QualitySettings {
	/// 지금 단계.
	level: QualityLevel,
	/// 단계 → 값. (QualityLevel::ALL 차례, set_level_values 로 고칠 수 있다)
	level_value_table: [QualityValues; 4],
	/// 덮어쓴 값. (항목 차례, 덮어쓰지 않았으면 None)
	override_value_list: [Option<QualityValue>; QUALITY_ITEM_COUNT],
	/// 바뀜 차례 번호. (지금 값이나 단계가 바뀔 때마다 하나씩 오른다)
	change_serial: u64,
	/// 마지막으로 알린 단계.
	notified_level: QualityLevel,
	/// 마지막으로 알린 값.
	notified_values: QualityValues,
	/// 리스너. (더한 차례)
	listener_entry_list: Vec<(QualityListenerId, Rc<RefCell<QualityChangeListener>>)>,
	/// 다음 리스너 번호. (1 부터)
	next_listener_id: u64,
	/// 읽어 둔 기기 한도. (컨텍스트 없이 지었으면 None)
	device_limits: Option<QualityDeviceLimits>,
	/// 화면 판의 포맷이 받는 표본 수. (기기 한도와 같이 읽는다)
	screen_sample_count_list: Vec<i32>,
	/// 후처리 씬 판의 포맷이 받는 표본 수. (기기 한도와 같이 읽는다)
	post_process_sample_count_list: Vec<i32>,
}

impl QualitySettings {
	//==============================================================================
	/// 생성. (원본 new QualitySettings(level, values), 기기 한도는 모른다)
	/// - 처음 값은 바뀜이 아니다. 알림을 부르지 않고 바뀜 차례 번호는 0 이다.
	///
	/// # 인자
	/// - `level`: 처음 단계.
	/// - `value_list`: 처음 덮어쓸 값. (범위로 잘라 쥔다)
	///
	/// # 돌려줌
	/// 품질 설정.
	///
	/// # 예제
	/// 낮음 단계에 렌더 배율만 덮어쓰기
	/// ```rust
	/// use vanilla::{QualityLevel, QualitySettings, QualityValue};
	///
	/// let quality_settings = QualitySettings::new(QualityLevel::Low, &[QualityValue::RenderScale(9.0)]);
	/// assert_eq!(quality_settings.read_values().render_scale, 4.0);
	/// assert_eq!(quality_settings.get_change_serial(), 0);
	/// ```
	//==============================================================================
	pub fn new(level: QualityLevel, value_list: &[QualityValue]) -> QualitySettings {
		let level_value_table = QualityLevel::ALL.map(QualityValues::from_level);
		let mut quality_settings = QualitySettings {
			level,
			level_value_table,
			override_value_list: [None; QUALITY_ITEM_COUNT],
			change_serial: 0,
			notified_level: level,
			notified_values: level_value_table[level.to_index()],
			listener_entry_list: Vec::new(),
			next_listener_id: 1,
			device_limits: None,
			screen_sample_count_list: Vec::new(),
			post_process_sample_count_list: Vec::new(),
		};
		for value in value_list {
			quality_settings.set_value(*value);
		}
		quality_settings.change_serial = 0;
		quality_settings.notified_values = quality_settings.read_values();
		quality_settings
	}

	//==============================================================================
	/// 생성. (원본 new QualitySettings(level, values, webGL2RenderingContext), 기기 한도를 이 컨텍스트에서 읽는다)
	///
	/// # 인자
	/// - `level`: 처음 단계.
	/// - `value_list`: 처음 덮어쓸 값.
	/// - `gl`: 기기 한도를 읽을 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 기기 한도를 아는 품질 설정.
	//==============================================================================
	pub fn new_with_gl(level: QualityLevel, value_list: &[QualityValue], gl: &GlContext) -> QualitySettings {
		let mut quality_settings = QualitySettings::new(level, value_list);
		quality_settings.read_device_limits_from(gl);
		quality_settings
	}

	//==============================================================================
	/// 기기 한도 읽기. (엔진이 그래픽을 받은 뒤 한 번 부른다)
	//==============================================================================
	pub(crate) fn read_device_limits_from(&mut self, gl: &GlContext) {
		self.device_limits = read_device_limits_from_gl(gl);
		if let Some(device_limits) = self.device_limits {
			let post_process_color_format = if device_limits.is_float_color_supported { glow::RGBA16F } else { glow::RGBA8 };
			self.screen_sample_count_list = read_supported_sample_count_list(gl, &[glow::RGB8, glow::DEPTH24_STENCIL8]);
			self.post_process_sample_count_list = read_supported_sample_count_list(gl, &[post_process_color_format, glow::DEPTH_COMPONENT24]);
		}
	}

	//==============================================================================
	/// 단계 고르기. (덮어쓴 항목은 그대로 둔다)
	///
	/// # 인자
	/// - `level`: 고를 단계.
	///
	/// # 예제
	/// 낮음으로 바꾸면 덮어쓰지 않은 항목이 낮음 값을 따른다
	/// ```rust
	/// use vanilla::{QualityLevel, QualitySettings, QualityValue};
	///
	/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[QualityValue::Fxaa(true)]);
	/// quality_settings.set_level(QualityLevel::Low);
	/// let values = quality_settings.read_values();
	/// assert_eq!(values.shadow_enabled, false);
	/// assert_eq!(values.fxaa, true);
	/// ```
	//==============================================================================
	pub fn set_level(&mut self, level: QualityLevel) {
		if level == self.level {
			return;
		}
		self.level = level;
		self.mark_changed();
	}

	//==============================================================================
	/// 지금 단계 반환.
	///
	/// # 돌려줌
	/// 지금 단계.
	//==============================================================================
	pub fn get_level(&self) -> QualityLevel {
		self.level
	}

	//==============================================================================
	/// 덮어쓴 항목이 있는지. (언리얼 GameUserSettings 의 전체 단계가 섞였을 때 -1 을 돌려주는 것과 같은 뜻)
	///
	/// # 돌려줌
	/// 덮어쓴 항목이 하나라도 있으면 참.
	//==============================================================================
	pub fn is_custom(&self) -> bool {
		self.override_value_list.iter().any(|override_value| override_value.is_some())
	}

	//==============================================================================
	/// 항목 하나 덮어쓰기. (범위로 잘라 쥔다, 유한하지 않은 수는 경고를 찍고 무시한다)
	/// - 단계를 바꿔도 덮어쓴 값이 남는다. 단계 값으로 되돌리려면 clear_value.
	///
	/// # 인자
	/// - `value`: 덮어쓸 항목과 값.
	///
	/// # 예제
	/// 표본 수는 계단으로, 배율은 범위로 잘린다
	/// ```rust
	/// use vanilla::{QualityItem, QualityLevel, QualitySettings, QualityValue};
	///
	/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
	/// quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(3));
	/// quality_settings.set_value(QualityValue::RenderScale(0.0));
	/// assert_eq!(quality_settings.get_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(4));
	/// assert_eq!(quality_settings.get_value(QualityItem::RenderScale), QualityValue::RenderScale(0.05));
	/// ```
	//==============================================================================
	pub fn set_value(&mut self, value: QualityValue) {
		let item = value.get_item();
		let item_value = match read_quality_value(value) {
			Some(item_value) => {
				item_value
			}
			None => {
				eprintln!("QualitySettings: invalid value {:?} for quality item \"{}\" is ignored.", value, item.as_str());
				return;
			}
		};
		let item_index = item.to_index();
		if self.override_value_list[item_index] == Some(item_value) {
			return;
		}
		self.override_value_list[item_index] = Some(item_value);
		self.mark_changed();
	}

	//==============================================================================
	/// 항목 덮어쓰기 풀기. (그 항목은 지금 단계 값을 따른다)
	///
	/// # 인자
	/// - `item`: 풀 항목.
	//==============================================================================
	pub fn clear_value(&mut self, item: QualityItem) {
		let item_index = item.to_index();
		if self.override_value_list[item_index].is_none() {
			return;
		}
		self.override_value_list[item_index] = None;
		self.mark_changed();
	}

	//==============================================================================
	/// 모든 덮어쓰기 풀기. (모든 항목이 지금 단계 값을 따른다)
	//==============================================================================
	pub fn clear_all_values(&mut self) {
		if !self.is_custom() {
			return;
		}
		self.override_value_list = [None; QUALITY_ITEM_COUNT];
		self.mark_changed();
	}

	//==============================================================================
	/// 항목을 덮어썼는지.
	///
	/// # 인자
	/// - `item`: 볼 항목.
	///
	/// # 돌려줌
	/// 덮어썼으면 참.
	//==============================================================================
	pub fn is_value_overridden(&self, item: QualityItem) -> bool {
		self.override_value_list[item.to_index()].is_some()
	}

	//==============================================================================
	/// 지금 값 하나 반환. (덮어쓴 값이 있으면 그 값, 없으면 지금 단계 표의 값)
	///
	/// # 인자
	/// - `item`: 항목.
	///
	/// # 돌려줌
	/// 지금 값.
	//==============================================================================
	pub fn get_value(&self, item: QualityItem) -> QualityValue {
		match self.override_value_list[item.to_index()] {
			Some(override_value) => {
				override_value
			}
			None => {
				self.level_value_table[self.level.to_index()].get_value(item)
			}
		}
	}

	//==============================================================================
	/// 지금 값 모두 반환. (사본)
	///
	/// # 돌려줌
	/// 지금 값 묶음.
	//==============================================================================
	pub fn read_values(&self) -> QualityValues {
		let mut values = self.level_value_table[self.level.to_index()];
		for override_value in self.override_value_list.iter().flatten() {
			values.set_value(*override_value);
		}
		values
	}

	//==============================================================================
	/// 단계 표 하나 반환. (고친 것을 반영한 그 단계의 값, 사본)
	///
	/// # 인자
	/// - `level`: 단계.
	///
	/// # 돌려줌
	/// 그 단계의 값.
	//==============================================================================
	pub fn read_level_values(&self, level: QualityLevel) -> QualityValues {
		self.level_value_table[level.to_index()]
	}

	//==============================================================================
	/// 단계 표 고치기. (게임이 그 단계의 뜻을 자기 것으로 바꿀 때, 언리얼 DefaultScalability.ini 와 유니티 품질 창 편집의 꼴)
	/// - 준 항목만 바꾸고 나머지는 그대로다. 범위로 잘라 쥐고, 유한하지 않은 수는 경고를 찍고 뺀다.
	///
	/// # 인자
	/// - `level`: 고칠 단계.
	/// - `value_list`: 바꿀 값.
	///
	/// # 예제
	/// 낮음 단계의 렌더 배율을 0.7 로
	/// ```rust
	/// use vanilla::{QualityLevel, QualitySettings, QualityValue};
	///
	/// let mut quality_settings = QualitySettings::new(QualityLevel::Low, &[]);
	/// quality_settings.set_level_values(QualityLevel::Low, &[QualityValue::RenderScale(0.7)]);
	/// assert_eq!(quality_settings.read_values().render_scale, 0.7);
	/// assert_eq!(quality_settings.is_custom(), false);
	/// ```
	//==============================================================================
	pub fn set_level_values(&mut self, level: QualityLevel, value_list: &[QualityValue]) {
		let level_index = level.to_index();
		let mut is_current_level_changed = false;
		for value in value_list {
			let item = value.get_item();
			let item_value = match read_quality_value(*value) {
				Some(item_value) => {
					item_value
				}
				None => {
					eprintln!("QualitySettings: invalid value {:?} for quality item \"{}\" is ignored.", value, item.as_str());
					continue;
				}
			};
			if self.level_value_table[level_index].get_value(item) == item_value {
				continue;
			}
			self.level_value_table[level_index].set_value(item_value);
			if level == self.level && self.override_value_list[item.to_index()].is_none() {
				is_current_level_changed = true;
			}
		}
		if is_current_level_changed {
			self.mark_changed();
		}
	}

	//==============================================================================
	/// 기기 한도 반환.
	///
	/// # 돌려줌
	/// 지을 때 읽은 기기 한도. GL 컨텍스트 없이 지었으면 None.
	//==============================================================================
	pub fn read_device_limits(&self) -> Option<QualityDeviceLimits> {
		self.device_limits
	}

	//==============================================================================
	/// 기기 한도로 줄인 실제 값 반환. (기기 한도를 모르면 지금 값 그대로)
	/// - MSAA 표본 수: 그 판의 포맷이 받는 수 가운데 값보다 크거나 같은 가장 작은 것, 없으면 가장 큰 것. (4 만 받는 기기에서 2 는 4)
	/// - 이방성: 2 이상이면 기기 상한 아래로. (상한이 2 보다 작으면 1)
	/// - 그림자 맵 한 변: MAX_TEXTURE_SIZE 아래로.
	/// - hdr, bloom_high_precision: 실수 판을 못 쓰는 기기면 거짓.
	///
	/// # 인자
	/// - `item`: 항목.
	///
	/// # 돌려줌
	/// 기기에서 실제로 걸리는 값.
	//==============================================================================
	pub fn read_effective_value(&self, item: QualityItem) -> QualityValue {
		let value = self.get_value(item);
		let device_limits = match self.device_limits {
			Some(device_limits) => {
				device_limits
			}
			None => {
				return value;
			}
		};
		match value {
			QualityValue::ScreenMsaaSampleCount(sample_count) => {
				QualityValue::ScreenMsaaSampleCount(choose_sample_count(sample_count, &self.screen_sample_count_list))
			}
			QualityValue::PostProcessMsaaSampleCount(sample_count) => {
				QualityValue::PostProcessMsaaSampleCount(choose_sample_count(sample_count, &self.post_process_sample_count_list))
			}
			QualityValue::TextureAnisotropy(anisotropy) => {
				if anisotropy < 2 {
					return value;
				}
				let limited_anisotropy = anisotropy.min(device_limits.maximum_anisotropy.floor() as i32);
				if limited_anisotropy < 2 {
					return QualityValue::TextureAnisotropy(1);
				}
				QualityValue::TextureAnisotropy(limited_anisotropy)
			}
			QualityValue::ShadowResolution(resolution) => {
				QualityValue::ShadowResolution(resolution.min(device_limits.maximum_texture_size))
			}
			QualityValue::LocalShadowResolution(resolution) => {
				QualityValue::LocalShadowResolution(resolution.min(device_limits.maximum_texture_size))
			}
			QualityValue::LocalShadowTileResolution(resolution) => {
				QualityValue::LocalShadowTileResolution(resolution.min(device_limits.maximum_texture_size))
			}
			QualityValue::CharacterShadowResolution(resolution) => {
				QualityValue::CharacterShadowResolution(resolution.min(device_limits.maximum_texture_size))
			}
			QualityValue::Hdr(is_enabled) => {
				QualityValue::Hdr(is_enabled && device_limits.is_float_color_supported)
			}
			QualityValue::BloomHighPrecision(is_enabled) => {
				QualityValue::BloomHighPrecision(is_enabled && device_limits.is_float_color_supported)
			}
			_ => {
				value
			}
		}
	}

	//==============================================================================
	/// 바뀜 차례 번호 반환. (지금 값이나 단계가 바뀔 때마다 하나씩 오른다, 단계 값을 따르는 객체가 프레임 입구에서 견준다)
	///
	/// # 돌려줌
	/// 바뀜 차례 번호. (지을 때 0)
	//==============================================================================
	pub fn get_change_serial(&self) -> u64 {
		self.change_serial
	}

	//==============================================================================
	/// 바뀜 알림 리스너 더하기.
	/// - 바꾼 그 자리에서 부르지 않고, 다음 프레임 첫머리에 엔진이 한 번 모아 부른다.
	///   그 사이 여러 번 바꿔도 한 번이고, 값은 그때의 read_values(), 바뀐 항목은 지난 알림 뒤로 값이 달라진 항목(QualityItem 차례)이다.
	///   단계만 바뀌고 값이 같으면 바뀐 항목이 빈 채로 부른다. 바꿨다 되돌려 단계와 값이 모두 같으면 부르지 않는다.
	///
	/// # 인자
	/// - `listener`: 리스너.
	///
	/// # 돌려줌
	/// 리스너 번호. (remove_change_listener 에 넘긴다)
	///
	/// # 예제
	/// 바뀐 항목 받기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{QualityItem, QualityLevel, QualitySettings, QualityValue};
	///
	/// let changed_item_list: Rc<RefCell<Vec<QualityItem>>> = Rc::new(RefCell::new(Vec::new()));
	/// let listener_changed_item_list = changed_item_list.clone();
	/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
	/// quality_settings.add_change_listener(Box::new(move |_values, item_list| {
	/// 	listener_changed_item_list.borrow_mut().extend_from_slice(item_list);
	/// }));
	/// quality_settings.set_value(QualityValue::Fxaa(true));
	/// assert!(quality_settings.dispatch_changes());
	/// assert_eq!(changed_item_list.borrow().as_slice(), &[QualityItem::Fxaa]);
	/// ```
	//==============================================================================
	pub fn add_change_listener(&mut self, listener: QualityChangeListener) -> QualityListenerId {
		let listener_id = QualityListenerId(self.next_listener_id);
		self.next_listener_id += 1;
		self.listener_entry_list.push((listener_id, Rc::new(RefCell::new(listener))));
		listener_id
	}

	//==============================================================================
	/// 바뀜 알림 리스너 빼기.
	///
	/// # 인자
	/// - `listener_id`: add_change_listener 가 돌려준 번호.
	///
	/// # 돌려줌
	/// 뺐으면 참. (없는 번호면 거짓)
	//==============================================================================
	pub fn remove_change_listener(&mut self, listener_id: QualityListenerId) -> bool {
		let listener_index = self.listener_entry_list.iter().position(|(entry_listener_id, _)| *entry_listener_id == listener_id);
		match listener_index {
			Some(listener_index) => {
				self.listener_entry_list.remove(listener_index);
				true
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 모아 둔 바뀜 알리기. (엔진이 프레임 첫머리에 한 번 부른다, 엔진 없이 쓸 때는 부르는 쪽이 부른다)
	/// - 지난 알림 뒤로 단계나 값이 달라졌을 때만 리스너를 더한 차례로 부른다.
	///
	/// # 돌려줌
	/// 알렸으면 참. (바뀐 것이 없으면 거짓)
	//==============================================================================
	pub fn dispatch_changes(&mut self) -> bool {
		let notification = match self.take_change_notification() {
			Some(notification) => {
				notification
			}
			None => {
				return false;
			}
		};
		for (_, listener) in notification.listener_entry_list.iter() {
			notification.call_listener(listener);
		}
		true
	}

	//==============================================================================
	/// 모아 둔 바뀜 꺼내기. (엔진이 빌림을 놓은 뒤 리스너를 부르려고 쓴다, 알린 것으로 친다)
	///
	/// # 돌려줌
	/// 알릴 것. 지난 알림 뒤로 단계와 값이 모두 같으면 None.
	//==============================================================================
	pub(crate) fn take_change_notification(&mut self) -> Option<QualityChangeNotification> {
		let values = self.read_values();
		let changed_item_list: Vec<QualityItem> = QualityItem::ALL.iter().copied().filter(|item| values.get_value(*item) != self.notified_values.get_value(*item)).collect();
		if changed_item_list.is_empty() && self.level == self.notified_level {
			return None;
		}
		self.notified_values = values;
		self.notified_level = self.level;
		Some(QualityChangeNotification {
			values,
			changed_item_list,
			listener_entry_list: self.listener_entry_list.clone(),
		})
	}

	//==============================================================================
	/// 리스너가 아직 붙어 있는지. (엔진이 알림 중에 뺀 리스너를 부르지 않으려고 본다)
	//==============================================================================
	pub(crate) fn is_listener_registered(&self, listener_id: QualityListenerId) -> bool {
		self.listener_entry_list.iter().any(|(entry_listener_id, _)| *entry_listener_id == listener_id)
	}

	//==============================================================================
	/// JSON 글로. (두 엔진 같은 꼴)
	/// - level 은 지금 단계, values 는 덮어쓴 항목 모두, levelValues 는 엔진 기본 표와 다르게 고친 단계 값만 담는다. (QualityItem 차례)
	///
	/// # 돌려줌
	/// JSON 글. (원본 JSON.stringify(toJson()) 과 같은 글)
	//==============================================================================
	pub fn to_json(&self) -> String {
		let mut values = serde_json::Map::new();
		for item in QualityItem::ALL {
			if let Some(override_value) = self.override_value_list[item.to_index()] {
				values.insert(String::from(item.as_str()), write_json_value(override_value));
			}
		}
		let mut level_value_table = serde_json::Map::new();
		for level in QualityLevel::ALL {
			let level_values = &self.level_value_table[level.to_index()];
			let default_level_values = QualityValues::from_level(level);
			let mut changed_level_values = serde_json::Map::new();
			for item in QualityItem::ALL {
				let level_value = level_values.get_value(item);
				if level_value == default_level_values.get_value(item) {
					continue;
				}
				changed_level_values.insert(String::from(item.as_str()), write_json_value(level_value));
			}
			if !changed_level_values.is_empty() {
				level_value_table.insert(String::from(level.as_str()), serde_json::Value::Object(changed_level_values));
			}
		}
		let mut json = serde_json::Map::new();
		json.insert(String::from("level"), serde_json::Value::from(self.level.as_str()));
		json.insert(String::from("values"), serde_json::Value::Object(values));
		json.insert(String::from("levelValues"), serde_json::Value::Object(level_value_table));
		serde_json::Value::Object(json).to_string()
	}

	//==============================================================================
	/// JSON 걸기. (to_json 의 글, 템플릿과 저장에 같이 쓴다)
	/// - 있는 키만 건다. 없는 키(level, values, levelValues)는 그대로 둔다.
	/// - level: 그 단계를 고른다.
	/// - levelValues: 모든 단계 표를 엔진 기본으로 되돌린 뒤 준 값을 고친다. (그 칸이 고친 것 모두를 담는다, to_json 과 맞물림)
	/// - values: 덮어쓰기를 모두 푼 뒤 준 항목을 덮어쓴다. (그 칸이 덮어쓴 것 모두를 담는다, 없는 항목은 단계 값을 따른다)
	/// - 모르는 키, 단계, 항목과 꼴이 틀린 값은 경고를 찍고 그것만 뺀다. 알림은 다른 바꿈처럼 다음 프레임 첫머리에 한 번 간다.
	///
	/// # 인자
	/// - `json`: JSON 글.
	///
	/// # 돌려줌
	/// 걸었으면 Ok. JSON 으로 읽을 수 없거나 객체가 아니면 Err(까닭) 이고 아무것도 바꾸지 않는다.
	///
	/// # 예제
	/// 저장한 글 걸기
	/// ```rust
	/// use vanilla::{QualityLevel, QualitySettings};
	///
	/// let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
	/// quality_settings.apply_json(r#"{"level":"low","values":{"fxaa":true},"levelValues":{"low":{"renderScale":0.7}}}"#).unwrap();
	/// let values = quality_settings.read_values();
	/// assert_eq!(quality_settings.get_level(), QualityLevel::Low);
	/// assert_eq!(values.fxaa, true);
	/// assert_eq!(values.render_scale, 0.7);
	/// assert!(quality_settings.apply_json("[]").is_err());
	/// ```
	//==============================================================================
	pub fn apply_json(&mut self, json: &str) -> Result<(), String> {
		let data: serde_json::Value = match serde_json::from_str(json) {
			Ok(data) => {
				data
			}
			Err(error) => {
				let message = format!("QualitySettings: quality JSON text could not be parsed, ignored. ({})", error);
				eprintln!("{}", message);
				return Err(message);
			}
		};
		let data = match data.as_object() {
			Some(data) => {
				data
			}
			None => {
				let message = String::from("QualitySettings: quality JSON must be an object of { level, values, levelValues }, ignored.");
				eprintln!("{}", message);
				return Err(message);
			}
		};
		for key in data.keys() {
			if key != "level" && key != "values" && key != "levelValues" {
				eprintln!("QualitySettings: unknown quality JSON key \"{}\" is ignored.", key);
			}
		}
		if let Some(level_value) = data.get("level") {
			match level_value.as_str().and_then(QualityLevel::from_name) {
				Some(level) => {
					self.set_level(level);
				}
				None => {
					eprintln!("QualitySettings: unknown quality level {} is ignored.", level_value);
				}
			}
		}
		if let Some(level_value_table) = data.get("levelValues") {
			match level_value_table.as_object() {
				Some(level_value_table) => {
					for level in QualityLevel::ALL {
						let default_level_values = QualityValues::from_level(level);
						let default_value_list: Vec<QualityValue> = QualityItem::ALL.iter().map(|item| default_level_values.get_value(*item)).collect();
						self.set_level_values(level, &default_value_list);
					}
					for (level_name, level_values) in level_value_table.iter() {
						let level = match QualityLevel::from_name(level_name) {
							Some(level) => {
								level
							}
							None => {
								eprintln!("QualitySettings: unknown quality level \"{}\" is ignored.", level_name);
								continue;
							}
						};
						match level_values.as_object() {
							Some(level_values) => {
								let value_list = read_json_value_list(level_values);
								self.set_level_values(level, &value_list);
							}
							None => {
								eprintln!("QualitySettings: level values must be an object of {{ item: value }}, ignored.");
							}
						}
					}
				}
				None => {
					eprintln!("QualitySettings: quality JSON \"levelValues\" must be an object, ignored.");
				}
			}
		}
		if let Some(values) = data.get("values") {
			match values.as_object() {
				Some(values) => {
					self.clear_all_values();
					for value in read_json_value_list(values) {
						self.set_value(value);
					}
				}
				None => {
					eprintln!("QualitySettings: quality JSON \"values\" must be an object, ignored.");
				}
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 바뀜 표시. (바뀜 차례 번호를 올린다)
	//==============================================================================
	fn mark_changed(&mut self) {
		self.change_serial += 1;
	}
}

//==============================================================================
/// 받은 값을 범위로 자르기. (원본 readItemValue, 유한하지 않은 수면 None)
//==============================================================================
fn read_quality_value(value: QualityValue) -> Option<QualityValue> {
	match value {
		QualityValue::MaxRenderPixelRatio(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::MaxRenderPixelRatio(value.clamp(0.0, f64::INFINITY)))
		}
		QualityValue::RenderScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::RenderScale(value.clamp(0.05, 4.0)))
		}
		QualityValue::ScreenMsaaSampleCount(value) => {
			Some(QualityValue::ScreenMsaaSampleCount(read_sample_count_step(value as f64)))
		}
		QualityValue::PostProcessMsaaSampleCount(value) => {
			Some(QualityValue::PostProcessMsaaSampleCount(read_sample_count_step(value as f64)))
		}
		QualityValue::Fxaa(value) => {
			Some(QualityValue::Fxaa(value))
		}
		QualityValue::ShadowEnabled(value) => {
			Some(QualityValue::ShadowEnabled(value))
		}
		QualityValue::ShadowResolution(value) => {
			Some(QualityValue::ShadowResolution(value.clamp(SHADOW_RESOLUTION_MINIMUM, SHADOW_RESOLUTION_MAXIMUM)))
		}
		QualityValue::ShadowFilter(value) => {
			Some(QualityValue::ShadowFilter(value))
		}
		QualityValue::LocalShadowEnabled(value) => {
			Some(QualityValue::LocalShadowEnabled(value))
		}
		QualityValue::LocalShadowResolution(value) => {
			Some(QualityValue::LocalShadowResolution(value.clamp(SHADOW_RESOLUTION_MINIMUM, SHADOW_RESOLUTION_MAXIMUM)))
		}
		QualityValue::LocalShadowTileResolution(value) => {
			Some(QualityValue::LocalShadowTileResolution(value.clamp(SHADOW_RESOLUTION_MINIMUM, SHADOW_RESOLUTION_MAXIMUM)))
		}
		QualityValue::CharacterShadowResolution(value) => {
			Some(QualityValue::CharacterShadowResolution(value.clamp(0, SHADOW_RESOLUTION_MAXIMUM)))
		}
		QualityValue::PointLightLimit(value) => {
			Some(QualityValue::PointLightLimit(value.clamp(0, POINT_LIGHT_LIMIT_MAXIMUM)))
		}
		QualityValue::EnvironmentReflection(value) => {
			Some(QualityValue::EnvironmentReflection(value))
		}
		QualityValue::ReflectionProbeBlending(value) => {
			Some(QualityValue::ReflectionProbeBlending(value))
		}
		QualityValue::ReflectionProbeBoxProjection(value) => {
			Some(QualityValue::ReflectionProbeBoxProjection(value))
		}
		QualityValue::LightmapHdr(value) => {
			Some(QualityValue::LightmapHdr(value))
		}
		QualityValue::LightmapDirectional(value) => {
			Some(QualityValue::LightmapDirectional(value))
		}
		QualityValue::LightmapBicubic(value) => {
			Some(QualityValue::LightmapBicubic(value))
		}
		QualityValue::EnvironmentReflectionResolution(value) => {
			Some(QualityValue::EnvironmentReflectionResolution(value.clamp(ENVIRONMENT_REFLECTION_RESOLUTION_MINIMUM, ENVIRONMENT_REFLECTION_RESOLUTION_MAXIMUM)))
		}
		QualityValue::AmbientOcclusion(value) => {
			Some(QualityValue::AmbientOcclusion(value))
		}
		QualityValue::AmbientOcclusionMethod(value) => {
			Some(QualityValue::AmbientOcclusionMethod(value))
		}
		QualityValue::AmbientOcclusionResolutionScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::AmbientOcclusionResolutionScale(value.clamp(0.25, 1.0)))
		}
		QualityValue::CapsuleAmbientOcclusion(value) => {
			Some(QualityValue::CapsuleAmbientOcclusion(value))
		}
		QualityValue::DepthRim(value) => {
			Some(QualityValue::DepthRim(value))
		}
		QualityValue::BloomHighPrecision(value) => {
			Some(QualityValue::BloomHighPrecision(value))
		}
		QualityValue::BloomResolutionScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::BloomResolutionScale(value.clamp(0.25, 1.0)))
		}
		QualityValue::BloomMaximumIterationCount(value) => {
			Some(QualityValue::BloomMaximumIterationCount(value.clamp(0, BLOOM_MAXIMUM_ITERATION_COUNT_LIMIT)))
		}
		QualityValue::Hdr(value) => {
			Some(QualityValue::Hdr(value))
		}
		QualityValue::OutlineResolutionScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::OutlineResolutionScale(value.clamp(0.25, 1.0)))
		}
		QualityValue::ParticleCountRatio(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::ParticleCountRatio(value.clamp(0.0, 1.0)))
		}
		QualityValue::TextureAnisotropy(value) => {
			Some(QualityValue::TextureAnisotropy(value.clamp(0, 16)))
		}
		QualityValue::TextureMipmapLimit(value) => {
			Some(QualityValue::TextureMipmapLimit(value.clamp(0, 3)))
		}
		QualityValue::ToonFeatureMask(value) => {
			Some(QualityValue::ToonFeatureMask(value.min(TOON_FEATURE_MASK_MAXIMUM)))
		}
		QualityValue::SkinShadowSampleCount(value) => {
			Some(QualityValue::SkinShadowSampleCount(value.clamp(1, SKIN_SHADOW_SAMPLE_COUNT_MAXIMUM)))
		}
		QualityValue::ScreenSpaceReflection(value) => {
			Some(QualityValue::ScreenSpaceReflection(value))
		}
		QualityValue::ScreenSpaceReflectionResolutionScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::ScreenSpaceReflectionResolutionScale(value.clamp(0.25, 1.0)))
		}
		QualityValue::ScreenSpaceReflectionStepCount(value) => {
			Some(QualityValue::ScreenSpaceReflectionStepCount(value.clamp(1, 256)))
		}
		QualityValue::GlareStreakCount(value) => {
			Some(QualityValue::GlareStreakCount(value.clamp(2, 8)))
		}
		QualityValue::GlarePassCount(value) => {
			Some(QualityValue::GlarePassCount(value.clamp(1, 4)))
		}
		QualityValue::ViewNormalTarget(value) => {
			Some(QualityValue::ViewNormalTarget(value))
		}
		QualityValue::FrontHairShadowPath(value) => {
			Some(QualityValue::FrontHairShadowPath(value))
		}
		QualityValue::ShadowPenetration(value) => {
			Some(QualityValue::ShadowPenetration(value))
		}
		QualityValue::LodBias(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::LodBias(value.clamp(0.1, 8.0)))
		}
		QualityValue::FoliageDensityScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::FoliageDensityScale(value.clamp(0.0, 1.0)))
		}
		QualityValue::BackdropBlurEnabled(value) => {
			Some(QualityValue::BackdropBlurEnabled(value))
		}
		QualityValue::BackdropBlurResolutionScale(value) => {
			if !value.is_finite() {
				return None;
			}
			Some(QualityValue::BackdropBlurResolutionScale(value.clamp(0.0625, 1.0)))
		}
	}
}

//==============================================================================
/// MSAA 표본 수 계단 읽기. (2 보다 작으면 0, 아니면 2, 4, 8 가운데 그 값 이상인 가장 작은 것, 8 을 넘으면 8)
//==============================================================================
fn read_sample_count_step(value: f64) -> i32 {
	if value < 2.0 {
		return 0;
	}
	for step in SAMPLE_COUNT_STEP_LIST {
		if value <= step as f64 {
			return step;
		}
	}
	SAMPLE_COUNT_STEP_LIST[SAMPLE_COUNT_STEP_LIST.len() - 1]
}

//==============================================================================
/// 장치에서 기기 한도 읽기. (컨텍스트를 잃은 동안은 None)
//==============================================================================
fn read_device_limits_from_gl(gl: &GlContext) -> Option<QualityDeviceLimits> {
	if gl.is_context_lost() {
		return None;
	}
	let device_limits = gl.get_limits();
	Some(QualityDeviceLimits {
		maximum_sample_count: device_limits.maximum_sample_count as i32,
		maximum_anisotropy: device_limits.maximum_anisotropy.unwrap_or(1.0),
		maximum_texture_size: device_limits.maximum_texture_size as i32,
		is_float_color_supported: crate::graphics3d::postprocessstack::PostProcessStack::is_float_color_supported(gl),
	})
}

//==============================================================================
/// JSON 의 유한한 수 읽기. (수가 아니면 None)
//==============================================================================
fn read_json_finite_number(json_value: &serde_json::Value) -> Option<f64> {
	let number = json_value.as_f64()?;
	if !number.is_finite() {
		return None;
	}
	Some(number)
}

//==============================================================================
/// JSON 의 항목 값 하나 읽기. (꼴이 틀리면 None)
//==============================================================================
fn read_json_item_value(item: QualityItem, json_value: &serde_json::Value) -> Option<QualityValue> {
	match item {
		QualityItem::MaxRenderPixelRatio => {
			read_quality_value(QualityValue::MaxRenderPixelRatio(json_value.as_f64()?))
		}
		QualityItem::RenderScale => {
			read_quality_value(QualityValue::RenderScale(json_value.as_f64()?))
		}
		QualityItem::ScreenMsaaSampleCount => {
			Some(QualityValue::ScreenMsaaSampleCount(read_sample_count_step(read_json_finite_number(json_value)?)))
		}
		QualityItem::PostProcessMsaaSampleCount => {
			Some(QualityValue::PostProcessMsaaSampleCount(read_sample_count_step(read_json_finite_number(json_value)?)))
		}
		QualityItem::Fxaa => {
			Some(QualityValue::Fxaa(json_value.as_bool()?))
		}
		QualityItem::ShadowEnabled => {
			Some(QualityValue::ShadowEnabled(json_value.as_bool()?))
		}
		QualityItem::ShadowResolution => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::ShadowResolution(number.clamp(SHADOW_RESOLUTION_MINIMUM as f64, SHADOW_RESOLUTION_MAXIMUM as f64) as i32))
		}
		QualityItem::ShadowFilter => {
			Some(QualityValue::ShadowFilter(ShadowFilter::from_name(json_value.as_str()?)?))
		}
		QualityItem::LocalShadowEnabled => {
			Some(QualityValue::LocalShadowEnabled(json_value.as_bool()?))
		}
		QualityItem::LocalShadowResolution => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::LocalShadowResolution(number.clamp(SHADOW_RESOLUTION_MINIMUM as f64, SHADOW_RESOLUTION_MAXIMUM as f64) as i32))
		}
		QualityItem::LocalShadowTileResolution => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::LocalShadowTileResolution(number.clamp(SHADOW_RESOLUTION_MINIMUM as f64, SHADOW_RESOLUTION_MAXIMUM as f64) as i32))
		}
		QualityItem::CharacterShadowResolution => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::CharacterShadowResolution(number.clamp(0 as f64, SHADOW_RESOLUTION_MAXIMUM as f64) as i32))
		}
		QualityItem::PointLightLimit => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::PointLightLimit(number.clamp(0 as f64, POINT_LIGHT_LIMIT_MAXIMUM as f64) as i32))
		}
		QualityItem::EnvironmentReflection => {
			Some(QualityValue::EnvironmentReflection(json_value.as_bool()?))
		}
		QualityItem::ReflectionProbeBlending => {
			Some(QualityValue::ReflectionProbeBlending(json_value.as_bool()?))
		}
		QualityItem::ReflectionProbeBoxProjection => {
			Some(QualityValue::ReflectionProbeBoxProjection(json_value.as_bool()?))
		}
		QualityItem::LightmapHdr => {
			Some(QualityValue::LightmapHdr(json_value.as_bool()?))
		}
		QualityItem::LightmapDirectional => {
			Some(QualityValue::LightmapDirectional(json_value.as_bool()?))
		}
		QualityItem::LightmapBicubic => {
			Some(QualityValue::LightmapBicubic(json_value.as_bool()?))
		}
		QualityItem::EnvironmentReflectionResolution => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::EnvironmentReflectionResolution(number.clamp(ENVIRONMENT_REFLECTION_RESOLUTION_MINIMUM as f64, ENVIRONMENT_REFLECTION_RESOLUTION_MAXIMUM as f64) as i32))
		}
		QualityItem::AmbientOcclusion => {
			Some(QualityValue::AmbientOcclusion(json_value.as_bool()?))
		}
		QualityItem::AmbientOcclusionMethod => {
			Some(QualityValue::AmbientOcclusionMethod(AmbientOcclusionMethod::from_name(json_value.as_str()?)?))
		}
		QualityItem::AmbientOcclusionResolutionScale => {
			read_quality_value(QualityValue::AmbientOcclusionResolutionScale(json_value.as_f64()?))
		}
		QualityItem::CapsuleAmbientOcclusion => {
			Some(QualityValue::CapsuleAmbientOcclusion(json_value.as_bool()?))
		}
		QualityItem::DepthRim => {
			Some(QualityValue::DepthRim(json_value.as_bool()?))
		}
		QualityItem::BloomHighPrecision => {
			Some(QualityValue::BloomHighPrecision(json_value.as_bool()?))
		}
		QualityItem::BloomResolutionScale => {
			read_quality_value(QualityValue::BloomResolutionScale(json_value.as_f64()?))
		}
		QualityItem::BloomMaximumIterationCount => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::BloomMaximumIterationCount(number.clamp(0 as f64, BLOOM_MAXIMUM_ITERATION_COUNT_LIMIT as f64) as i32))
		}
		QualityItem::Hdr => {
			Some(QualityValue::Hdr(json_value.as_bool()?))
		}
		QualityItem::OutlineResolutionScale => {
			read_quality_value(QualityValue::OutlineResolutionScale(json_value.as_f64()?))
		}
		QualityItem::ParticleCountRatio => {
			read_quality_value(QualityValue::ParticleCountRatio(json_value.as_f64()?))
		}
		QualityItem::TextureAnisotropy => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::TextureAnisotropy(number.clamp(0 as f64, 16 as f64) as i32))
		}
		QualityItem::TextureMipmapLimit => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::TextureMipmapLimit(number.clamp(0 as f64, 3 as f64) as i32))
		}
		QualityItem::ToonFeatureMask => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::ToonFeatureMask(number.clamp(0.0, TOON_FEATURE_MASK_MAXIMUM as f64) as u64))
		}
		QualityItem::SkinShadowSampleCount => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::SkinShadowSampleCount(number.clamp(1 as f64, SKIN_SHADOW_SAMPLE_COUNT_MAXIMUM as f64) as i32))
		}
		QualityItem::ScreenSpaceReflection => {
			Some(QualityValue::ScreenSpaceReflection(json_value.as_bool()?))
		}
		QualityItem::ScreenSpaceReflectionResolutionScale => {
			read_quality_value(QualityValue::ScreenSpaceReflectionResolutionScale(json_value.as_f64()?))
		}
		QualityItem::ScreenSpaceReflectionStepCount => {
			let number = read_json_finite_number(json_value)?.floor();
			Some(QualityValue::ScreenSpaceReflectionStepCount(number.clamp(1 as f64, 256 as f64) as i32))
		}
		QualityItem::GlareStreakCount => {
			let number = read_json_finite_number(json_value)?.round();
			Some(QualityValue::GlareStreakCount(number.clamp(2 as f64, 8 as f64) as i32))
		}
		QualityItem::GlarePassCount => {
			let number = read_json_finite_number(json_value)?.round();
			Some(QualityValue::GlarePassCount(number.clamp(1 as f64, 4 as f64) as i32))
		}
		QualityItem::ViewNormalTarget => {
			Some(QualityValue::ViewNormalTarget(json_value.as_bool()?))
		}
		QualityItem::FrontHairShadowPath => {
			Some(QualityValue::FrontHairShadowPath(FrontHairShadowPath::from_name(json_value.as_str()?)?))
		}
		QualityItem::ShadowPenetration => {
			Some(QualityValue::ShadowPenetration(json_value.as_bool()?))
		}
		QualityItem::LodBias => {
			read_quality_value(QualityValue::LodBias(json_value.as_f64()?))
		}
		QualityItem::FoliageDensityScale => {
			read_quality_value(QualityValue::FoliageDensityScale(json_value.as_f64()?))
		}
		QualityItem::BackdropBlurEnabled => {
			Some(QualityValue::BackdropBlurEnabled(json_value.as_bool()?))
		}
		QualityItem::BackdropBlurResolutionScale => {
			read_quality_value(QualityValue::BackdropBlurResolutionScale(json_value.as_f64()?))
		}
	}
}

//==============================================================================
/// JSON 객체 { 항목: 값 } 읽기. (모르는 항목과 꼴이 틀린 값은 경고를 찍고 뺀다)
//==============================================================================
fn read_json_value_list(values: &serde_json::Map<String, serde_json::Value>) -> Vec<QualityValue> {
	let mut value_list = Vec::new();
	for (item_name, json_value) in values.iter() {
		let item = match QualityItem::from_name(item_name) {
			Some(item) => {
				item
			}
			None => {
				eprintln!("QualitySettings: unknown quality item \"{}\" is ignored.", item_name);
				continue;
			}
		};
		match read_json_item_value(item, json_value) {
			Some(value) => {
				value_list.push(value);
			}
			None => {
				eprintln!("QualitySettings: invalid value {} for quality item \"{}\" is ignored.", json_value, item_name);
			}
		}
	}
	value_list
}

//==============================================================================
/// 수를 JSON 으로. (정수인 값은 원본 JSON.stringify 처럼 소수점 없이, 유한하지 않으면 null)
//==============================================================================
fn write_json_number(value: f64) -> serde_json::Value {
	if value.fract() == 0.0 && value.abs() <= TOON_FEATURE_MASK_MAXIMUM as f64 {
		return serde_json::Value::from(value as i64);
	}
	match serde_json::Number::from_f64(value) {
		Some(number) => {
			serde_json::Value::Number(number)
		}
		None => {
			serde_json::Value::Null
		}
	}
}

//==============================================================================
/// 항목 값을 JSON 으로.
//==============================================================================
fn write_json_value(value: QualityValue) -> serde_json::Value {
	match value {
		QualityValue::MaxRenderPixelRatio(value) => {
			write_json_number(value)
		}
		QualityValue::RenderScale(value) => {
			write_json_number(value)
		}
		QualityValue::ScreenMsaaSampleCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::PostProcessMsaaSampleCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::Fxaa(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ShadowEnabled(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ShadowResolution(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ShadowFilter(value) => {
			serde_json::Value::from(value.as_str())
		}
		QualityValue::LocalShadowEnabled(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::LocalShadowResolution(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::LocalShadowTileResolution(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::CharacterShadowResolution(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::PointLightLimit(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::EnvironmentReflection(value) | QualityValue::ReflectionProbeBlending(value) | QualityValue::ReflectionProbeBoxProjection(value) | QualityValue::LightmapHdr(value) | QualityValue::LightmapDirectional(value) | QualityValue::LightmapBicubic(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::EnvironmentReflectionResolution(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::AmbientOcclusion(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::AmbientOcclusionMethod(value) => {
			serde_json::Value::from(value.as_str())
		}
		QualityValue::AmbientOcclusionResolutionScale(value) => {
			write_json_number(value)
		}
		QualityValue::CapsuleAmbientOcclusion(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::DepthRim(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::BloomHighPrecision(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::BloomResolutionScale(value) => {
			write_json_number(value)
		}
		QualityValue::BloomMaximumIterationCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::Hdr(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::OutlineResolutionScale(value) => {
			write_json_number(value)
		}
		QualityValue::ParticleCountRatio(value) => {
			write_json_number(value)
		}
		QualityValue::TextureAnisotropy(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::TextureMipmapLimit(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ToonFeatureMask(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::SkinShadowSampleCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ScreenSpaceReflection(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ScreenSpaceReflectionResolutionScale(value) => {
			write_json_number(value)
		}
		QualityValue::ScreenSpaceReflectionStepCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::GlareStreakCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::GlarePassCount(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::ViewNormalTarget(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::FrontHairShadowPath(value) => {
			serde_json::Value::from(value.as_str())
		}
		QualityValue::ShadowPenetration(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::LodBias(value) => {
			write_json_number(value)
		}
		QualityValue::FoliageDensityScale(value) => {
			write_json_number(value)
		}
		QualityValue::BackdropBlurEnabled(value) => {
			serde_json::Value::from(value)
		}
		QualityValue::BackdropBlurResolutionScale(value) => {
			write_json_number(value)
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 보통 단계가 지금 엔진의 처음 값이고 기본 단계다.
	//==============================================================================
	#[test]
	fn default_level_is_medium() {
		let quality_settings = QualitySettings::new(QualityLevel::default(), &[]);
		assert_eq!(quality_settings.get_level(), QualityLevel::Medium);
		assert_eq!(quality_settings.read_values(), QualityValues::default());
		assert_eq!(quality_settings.read_values().screen_msaa_sample_count, 4);
		assert_eq!(quality_settings.read_values().shadow_filter, ShadowFilter::Pcf3x3);
		assert!(!quality_settings.is_custom());
	}

	//==============================================================================
	/// 라이트맵 항목 셋의 단계 값과 JSON. (원본 시험과 같은 값)
	//==============================================================================
	#[test]
	fn lightmap_items() {
		for (level, expected) in [(QualityLevel::Low, [false, false, false]), (QualityLevel::Medium, [true, true, false]), (QualityLevel::High, [true, true, true]), (QualityLevel::Ultra, [true, true, true])] {
			let quality_values = QualityValues::from_level(level);
			assert_eq!([quality_values.lightmap_hdr, quality_values.lightmap_directional, quality_values.lightmap_bicubic], expected, "{:?}", level);
		}
		let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		quality_settings.set_value(QualityValue::LightmapBicubic(true));
		let mut other_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		assert!(other_settings.apply_json(&quality_settings.to_json()).is_ok());
		assert!(other_settings.read_values().lightmap_bicubic && other_settings.is_custom());
	}

	//==============================================================================
	/// 뿌리기 밀도 배율 항목의 단계 값, 이름, 범위 자르기. (원본 시험과 같은 값)
	//==============================================================================
	#[test]
	fn foliage_density_scale_item() {
		assert_eq!(QualityItem::FoliageDensityScale.as_str(), "foliageDensityScale");
		let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		for (level, foliage_density_scale) in [(QualityLevel::Low, 0.5), (QualityLevel::Medium, 1.0), (QualityLevel::High, 1.0), (QualityLevel::Ultra, 1.0)] {
			assert_eq!(QualityValues::from_level(level).foliage_density_scale, foliage_density_scale);
		}
		for (value, foliage_density_scale) in [(0.25, 0.25), (3.0, 1.0), (-1.0, 0.0), (f64::NAN, 0.0)] {
			quality_settings.set_value(QualityValue::FoliageDensityScale(value));
			assert_eq!(quality_settings.read_values().foliage_density_scale, foliage_density_scale);
		}
	}

	//==============================================================================
	/// LOD 배율과 UI 뒤 흐림 항목의 단계 값, 이름, 범위 자르기. (원본 시험과 같은 값)
	//==============================================================================
	#[test]
	fn lod_bias_and_backdrop_blur_items() {
		assert_eq!(QualityItem::ALL.len(), 47);
		assert_eq!(QualityItem::LodBias.as_str(), "lodBias");
		assert_eq!(QualityItem::BackdropBlurEnabled.as_str(), "backdropBlurEnabled");
		assert_eq!(QualityItem::BackdropBlurResolutionScale.as_str(), "backdropBlurResolutionScale");
		let expected_list = [
			(QualityLevel::Low, 0.4, false, 0.25),
			(QualityLevel::Medium, 1.0, true, 1.0),
			(QualityLevel::High, 1.0, true, 1.0),
			(QualityLevel::Ultra, 2.0, true, 1.0),
		];
		for (level, lod_bias, backdrop_blur_enabled, backdrop_blur_resolution_scale) in expected_list {
			let quality_values = QualityValues::from_level(level);
			assert_eq!(quality_values.lod_bias, lod_bias);
			assert_eq!(quality_values.backdrop_blur_enabled, backdrop_blur_enabled);
			assert_eq!(quality_values.backdrop_blur_resolution_scale, backdrop_blur_resolution_scale);
		}
		let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		quality_settings.set_value(QualityValue::LodBias(100.0));
		assert_eq!(quality_settings.read_values().lod_bias, 8.0);
		quality_settings.set_value(QualityValue::LodBias(0.0));
		assert_eq!(quality_settings.read_values().lod_bias, 0.1);
		quality_settings.set_value(QualityValue::BackdropBlurResolutionScale(0.0));
		assert_eq!(quality_settings.read_values().backdrop_blur_resolution_scale, 0.0625);
		let change_serial = quality_settings.get_change_serial();
		quality_settings.set_value(QualityValue::LodBias(f64::NAN));
		assert_eq!(quality_settings.get_change_serial(), change_serial);
		let json_text = quality_settings.to_json();
		let mut other_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		assert!(other_settings.apply_json(&json_text).is_ok());
		assert_eq!(other_settings.read_values().lod_bias, 0.1);
		assert!(json_text.contains("lodBias"));
	}

	//==============================================================================
	/// 범위 자르기와 표본 수 계단. (원본 시험과 같은 값)
	//==============================================================================
	#[test]
	fn values_are_clamped() {
		let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		let expected_sample_count_list = [(0, 0), (1, 0), (2, 2), (3, 4), (5, 8), (16, 8), (-4, 0)];
		for (given_sample_count, expected_sample_count) in expected_sample_count_list {
			quality_settings.set_value(QualityValue::PostProcessMsaaSampleCount(given_sample_count));
			assert_eq!(quality_settings.read_values().post_process_msaa_sample_count, expected_sample_count);
		}
		quality_settings.set_value(QualityValue::ShadowResolution(1));
		assert_eq!(quality_settings.read_values().shadow_resolution, 16);
		quality_settings.set_value(QualityValue::PointLightLimit(20));
		assert_eq!(quality_settings.read_values().point_light_limit, 8);
		quality_settings.set_value(QualityValue::ToonFeatureMask(u64::MAX));
		assert_eq!(quality_settings.read_values().toon_feature_mask, TOON_FEATURE_MASK_MAXIMUM);
		let change_serial = quality_settings.get_change_serial();
		quality_settings.set_value(QualityValue::RenderScale(f64::NAN));
		assert_eq!(quality_settings.get_change_serial(), change_serial);
		assert_eq!(quality_settings.read_values().render_scale, 1.0);
	}

	//==============================================================================
	/// 알림은 모아서 한 번, 되돌리면 부르지 않음, 단계만 바뀌면 빈 목록.
	//==============================================================================
	#[test]
	fn change_notifications_are_batched() {
		let call_list: Rc<RefCell<Vec<Vec<QualityItem>>>> = Rc::new(RefCell::new(Vec::new()));
		let listener_call_list = call_list.clone();
		let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		let listener_id = quality_settings.add_change_listener(Box::new(move |_values, item_list| {
			listener_call_list.borrow_mut().push(item_list.to_vec());
		}));
		assert!(!quality_settings.dispatch_changes());
		quality_settings.set_value(QualityValue::Fxaa(true));
		quality_settings.set_level(QualityLevel::Low);
		assert!(quality_settings.dispatch_changes());
		quality_settings.set_level(QualityLevel::Medium);
		quality_settings.set_level(QualityLevel::Low);
		assert!(!quality_settings.dispatch_changes());
		quality_settings.set_level_values(QualityLevel::High, &[QualityValue::Fxaa(true)]);
		quality_settings.set_level(QualityLevel::High);
		quality_settings.clear_all_values();
		assert!(quality_settings.dispatch_changes());
		assert!(quality_settings.remove_change_listener(listener_id));
		assert!(!quality_settings.remove_change_listener(listener_id));
		quality_settings.set_level(QualityLevel::Ultra);
		assert!(quality_settings.dispatch_changes());
		let call_list = call_list.borrow();
		assert_eq!(call_list.len(), 2);
		assert_eq!(call_list[0].first(), Some(&QualityItem::MaxRenderPixelRatio));
		assert!(call_list[0].contains(&QualityItem::Fxaa));
		assert!(!call_list[1].contains(&QualityItem::Fxaa));
		assert!(call_list[1].contains(&QualityItem::PostProcessMsaaSampleCount));
	}

	//==============================================================================
	/// JSON 이 원본과 같은 글이고 되돌려 읽으면 같다.
	//==============================================================================
	#[test]
	fn json_round_trip_matches_original_format() {
		let mut quality_settings = QualitySettings::new(QualityLevel::High, &[QualityValue::ShadowFilter(ShadowFilter::Hard), QualityValue::RenderScale(0.75)]);
		quality_settings.set_level_values(QualityLevel::Low, &[QualityValue::RenderScale(0.5), QualityValue::MaxRenderPixelRatio(1.5)]);
		quality_settings.set_value(QualityValue::FrontHairShadowPath(FrontHairShadowPath::Mesh));
		let json = quality_settings.to_json();
		assert_eq!(json, r#"{"level":"high","values":{"renderScale":0.75,"shadowFilter":"hard","frontHairShadowPath":"mesh"},"levelValues":{"low":{"maxRenderPixelRatio":1.5,"renderScale":0.5}}}"#);
		let mut restored_quality_settings = QualitySettings::new(QualityLevel::Medium, &[]);
		restored_quality_settings.apply_json(&json).unwrap();
		assert_eq!(restored_quality_settings.to_json(), json);
		assert_eq!(restored_quality_settings.read_values(), quality_settings.read_values());
		assert_eq!(restored_quality_settings.read_level_values(QualityLevel::Low), quality_settings.read_level_values(QualityLevel::Low));
		restored_quality_settings.apply_json(r#"{"values":{"screenMsaaSampleCount":3.5,"glarePassCount":2.5,"shadowResolution":100.9,"fxaa":1,"unknownItem":2},"other":1}"#).unwrap();
		let values = restored_quality_settings.read_values();
		assert_eq!(values.screen_msaa_sample_count, 4);
		assert_eq!(values.glare_pass_count, 3);
		assert_eq!(values.shadow_resolution, 100);
		assert_eq!(values.fxaa, false);
		assert_eq!(values.shadow_filter, ShadowFilter::Pcss16);
		assert!(restored_quality_settings.apply_json("{").is_err());
	}

	//==============================================================================
	/// 기기 한도로 줄인 값.
	//==============================================================================
	#[test]
	fn effective_values_follow_device_limits() {
		let mut quality_settings = QualitySettings::new(QualityLevel::Ultra, &[QualityValue::TextureAnisotropy(16)]);
		assert_eq!(quality_settings.read_effective_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(8));
		quality_settings.screen_sample_count_list = vec![4, 2];
		quality_settings.post_process_sample_count_list = vec![4];
		quality_settings.device_limits = Some(QualityDeviceLimits { maximum_sample_count: 4, maximum_anisotropy: 1.0, maximum_texture_size: 2048, is_float_color_supported: false });
		assert_eq!(quality_settings.read_effective_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(4));
		quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(2));
		quality_settings.set_value(QualityValue::PostProcessMsaaSampleCount(2));
		assert_eq!(quality_settings.read_effective_value(QualityItem::ScreenMsaaSampleCount), QualityValue::ScreenMsaaSampleCount(2));
		assert_eq!(quality_settings.read_effective_value(QualityItem::PostProcessMsaaSampleCount), QualityValue::PostProcessMsaaSampleCount(4));
		assert_eq!(quality_settings.read_effective_value(QualityItem::TextureAnisotropy), QualityValue::TextureAnisotropy(1));
		assert_eq!(quality_settings.read_effective_value(QualityItem::ShadowResolution), QualityValue::ShadowResolution(2048));
		assert_eq!(quality_settings.read_effective_value(QualityItem::Hdr), QualityValue::Hdr(false));
		assert_eq!(quality_settings.read_effective_value(QualityItem::Fxaa), QualityValue::Fxaa(true));
	}
}
