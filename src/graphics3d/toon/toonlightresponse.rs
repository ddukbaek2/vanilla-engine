//==============================================================================
//! 툰 빛 반응. (vanilla.js graphics3d/toon/toonlightresponse.js 의 ToonLightResponse)
//! - 툰 재질이 장면 빛에 어떻게 반응하는지다. 장면 빛(LightEnvironment)과 따로 든다. (유니티 툰 셰이더의 재질 값 자리)
//!   지금은 ToonLightSet 이 장면 빛 하나와 이 빛 반응 하나를 쥐는 겉이고, 툰 렌더러가 그 겉에서 이것을 꺼내 읽는다.
//! - 그늘 램프(셀 셰이딩): 빛을 받는 몫 x 를 램프에 대어 색을 고른다. x 는 반 램버트면 dot(N, L) x 0.5 + 0.5, 아니면 max(dot(N, L), 0) 이고,
//!   그리기의 shade_offset 을 더한 뒤 해는 그림자(받는 몫 0 ~ 1)를 곱한다. (그림자가 검정이 아니라 그늘 색으로 들어간다, 유니티 툰 셰이더의 System Shadows)
//!   램프는 칸(stop)마다 자리, 색(선형 배), 부드러움이다. 칸 i 의 색은 x 가 (자리 - 부드러움) 에서 자리까지 오를 때 앞 칸 색에서 넘어간다. (유니티 툰 셰이더의 Step 과 Feather)
//!   부드러움이 화소 하나 너비(fwidth)보다 작으면 그 너비로 막아 경계가 계단지지 않는다.
//!   set_shade 는 바탕, 1 차 그늘, 2 차 그늘 셋으로, set_shade_ramp 는 칸을 바로, set_band_count 는 고른 칸으로, set_band_ramp 는 회색 칸으로 램프를 짓는다.
//!   set_ramp_texture 를 주면 칸 대신 그 텍스처의 가로(x 를 u 로, v 는 0.5)를 읽는다. 칸이 없으면(clear_shade_ramp, set_band_count(0)) 부드러운 램버트다.
//! - 여러 줄 램프: set_ramp_texture_with_options 의 ToonRampTextureOptions { row_count, has_specular_rows } 로 한 장에 램프 여러 줄을 둔다. (붕괴3rd 의 Multi-Channel 2D Ramp, "For both diffuse & highlight")
//!   텍스처 줄 수는 row_count x (반사 줄이 있으면 2) 이고 줄 i 가 확산, row_count + i 가 반사 램프다. 줄 r 은 v = (r + 0.5) / 전체 줄 수로 읽는다.
//!   그리기의 ramp_row 가 줄을 고르고, ramp_row_from_control 이면 컨트롤 텍스처 G x (row_count - 1) 을 반올림한 줄이다. (한 재질에 피부, 옷, 머리카락의 램프를 섞는다)
//!   붕괴3rd (<https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd>) 23 쪽 "Multi-Channel 2D Ramp", 25 쪽 "For both diffuse & highlight"
//! - 반사 램프: 하이라이트의 블린 퐁 값을 램프 좌표로 읽어 색을 고른다. (붕괴3rd 23 쪽 "Specular ramp", 언리얼 툰 프로필의 specular_ramp "Defines the specular ramp.")
//!   램프는 set_specular_ramp 의 칸(TOON_MAXIMUM_SPECULAR_RAMP_STEPS 까지, 그늘 램프 칸과 같은 셈)이나 램프 텍스처의 반사 줄이다. 둘 다 있으면 텍스처가 먼저다.
//!   반사 = 램프(블린 퐁 + 좌표 옮김).rgb x 세기 x 빛 색 x 빛을 받는 단계다. 0.5 문턱과 하이라이트 색(set_specular 의 색)을 대신한다. (부드러움은 램프의 칸이 정한다)
//!   좌표 옮김은 그리기의 specular_ramp_offset_strength x (마스크 텍스처 A x 2 - 1) 이다. (언리얼 툰 프로필의 specular_ramp_offset_texture, A 는 그늘 경계 옮김과 같은 채널을 세기만 따로 받는다)
//!   언리얼 툰 프로필 (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>)
//! - 빛마다: 해는 램프 색을 통째로 받아 그늘도 해의 색으로 물든다. 채움 빛, 점광, 스포트라이트는 램프의 밝기 단계(바닥 칸이 0, 맨 위 칸이 1)를 받아 등진 면을 밝히지 않는다.
//! - 하이라이트(정반사): 블린 퐁 pow(max(dot(N, H), 0), exponent) 를 0.5 에서 가른 단단한 점(부드러움 0)에서 그대로의 부드러운 빛(부드러움 1)까지. 색 x 세기 x 빛 색 x 빛을 받는 단계.
//!   해와 점광, 스포트라이트 모두에 선다. 기본 세기 0 이면 없다.
//! - 림 빛(rim): pow(1 - max(dot(N, V), 0), power) 를 0.5 에서 가른 단단한 테(부드러움 0)에서 부드러운 테(1)까지. light_mask 가 1 이면 해를 받는 쪽에만. 바탕색과 상관없이 더한다.
//!   림 들기(set_rim_lift)는 1 - dot(N, V) 에 값을 더해 0 ~ 1 로 자른 뒤 거듭제곱한다. 테가 면 안쪽까지 들어오고 1 이면 면 전체가 림이다. (VRM MToon 의 parametricRimLiftFactor, 그늘 쪽 림에는 걸리지 않는다)
//!   그늘 쪽 림(set_shade_rim_light)은 같은 테를 해와 등진 쪽에 (테 - (dot(N, L) x 0.5 + 0.5)) 만큼 더한다. (유니티 툰 셰이더의 Antipodean(Ap) Rim Light)
//! - 림 그늘(set_rim_shade): 림을 그늘로 쓴다. 프레넬 f = pow(1 - max(dot(N, V), 0), fresnel_power) 를 border 에서 feather 너비로 가른 값 x 세기 x 림 마스크(마스크 텍스처 G 와 그리기의 rim_scale)만큼
//!   확산(해, 바탕빛, 채움 빛, 점광)에 림 그늘 색을 곱한다. N 은 모형 노멀과 노멀 맵을 얹은 노멀을 normal_strength 로 섞은 것이다. 기본 세기 0 이면 없다.
//!   lilToon RimShade (<https://lilxyzw.github.io/lilToon/ja_JP/color/rimshade.html>) "挙動としてはリムライトがそのまま影として動作するようになったもの"
//! - 역광(set_backlight): 해가 뒤에 있을 때 가장자리에 드는 빛을 림에 더한다. (T 는 해 쪽, V 는 카메라 쪽)
//!   범위 값 e = mix(dot(N, -T) x 0.5 + 0.5, 1 - max(dot(N, V), 0), view_influence) 를 border 에서 feather 너비로 가르고, mix(1, max(dot(-T, V), 0), directivity) 를 곱한다.
//!   receives_shadow 면 해 그림자를 곱하고, is_backface_disabled 면 뒷면(gl_FrontFacing 이 거짓)에서 끈다. 색 x 해 빛 색(림의 빛 색 쓰기) x 림 마스크로 더한다. 기본 색 0 이면 없다.
//!   lilToon 逆光ライト (<https://lilxyzw.github.io/lilToon/ja_JP/reflections/backlight.html>) "光が後ろから当たった状態（逆光）で特に効果が出るようになっています。" (문서에 셈이 없어 칸 이름과 뜻으로 지은 셈이다)
//! - 빛 색 쓰기(set_light_color_usage): 색마다 빛 색을 곱할지 고른다. 끄면 바탕, 그늘, 하이라이트는 빛의 세기(0.299 R + 0.587 G + 0.114 B)만, 림과 매트캡과 천사 고리와 바깥선은 빛을 받지 않는다. (유니티 툰 셰이더의 Is_LightColor_*, 기본 모두 켬)
//!   set_light_color_usage_amount 는 참 거짓 대신 0 ~ 1 수(ToonLightColorUsageAmount)를 받아 그 몫만큼 섞는다. (true 는 1, false 는 0 과 같은 화면, lilToon 의 ライトのモノクロ化 를 색마다 둔 꼴)
//!   바탕, 그늘, 하이라이트는 mix(빛의 세기, 빛 색, 몫), 나머지는 mix(흰색, 빛 색, 몫)이다. 흑백 값은 엔진의 세기 가중 그대로다. (lilToon 은 (R + G + B) / 3)
//!   lilToon ライトのモノクロ化 (<https://lilxyzw.github.io/lilToon/ja_JP/base/lighting.html>) "ライトの彩度です。", 셈 "RGB = lerp(RGB, Mono, _MonochromeLighting);",
//!   유니티 툰 셰이더 씬 빛 (<https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/SceneLight.html>)
//! - 빛 세기 막기(set_light_intensity_limited): 빛마다 받은 몫을 1 로 막는다. 해와 채움 빛은 채널마다 1 로 자르고, 점광과 스포트라이트는 감쇠까지 곱한 색의 세기가 1 을 넘으면 세기로 나눈다.
//!   (유니티 툰 셰이더의 Limit Light Intensity, 기본 켬) HDR 블룸에 센 빛을 쓰려면 끈다.
//! - 빛 꼴: set_light_model(ToonLightModel { is_energy_normalized }) 가 true 면 바탕색 x 빛을 π 로 나누고 하이라이트에 (exponent + 8) / 8π 를 곱한다.
//! - 색은 모두 선형 색이다. (HDR 이면 1 을 넘어도 된다) 램프 텍스처는 sRGB 로 보고 선형으로 바꿔 읽는다. (감마 색 공간은 셰이더가 pow 2.2 로, 선형 색 공간은 sRGB 텍스처라 GPU 가)
//! - 고치면 판 번호(get_version)가 오른다.
//!
//! # 예제
//! 그늘 색 두 단계와 단단한 하이라이트, 림을 건 툰 빛 반응
//! ```rust
//! use vanilla::{ToonLightResponse, ToonShade};
//!
//! let mut light_response = ToonLightResponse::new();
//! light_response.set_shade(ToonShade { step: 0.5, feather: 0.02, color: [0.55, 0.52, 0.7], second_step: 0.25, second_feather: 0.02, second_color: [0.36, 0.33, 0.52], is_half_lambert: true });
//! light_response.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
//! light_response.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 1.0);
//! assert_eq!(light_response.get_shade_ramp().positions.len(), 3);
//! ```
//==============================================================================
use std::sync::atomic::{AtomicU32, Ordering};

use crate::core::graphic::GlTexture;

/// 그늘 램프 칸 수의 상한. (셰이더의 유니폼 배열 크기)
pub const TOON_MAXIMUM_BAND_STEPS: usize = 8;

/// 반사 램프 칸 수의 상한. (셰이더의 유니폼 배열 크기, set_specular_ramp)
pub const TOON_MAXIMUM_SPECULAR_RAMP_STEPS: usize = 4;

/// 툰 빛 반응마다 다른 번호를 주는 셈. (0 은 쓰지 않는다)
static NEXT_LIGHT_RESPONSE_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 색마다 빛 색을 곱할지. (유니티 툰 셰이더의 Is_LightColor_*, 기본 모두 true)
/// - 바탕, 그늘, 하이라이트는 끄면 빛의 휘도(회색)를 받고, 나머지는 끄면 빛을 받지 않는다.
///
/// # 예제
/// 그늘과 바깥선은 빛 색에 물들지 않게
/// ```rust
/// use vanilla::{ToonLightColorUsage, ToonLightSet};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_light_color_usage(ToonLightColorUsage { shade: false, outline: false, ..ToonLightColorUsage::default() });
/// assert!(light_set.get_light_color_usage().base);
/// assert!(!light_set.get_light_color_usage().shade);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonLightColorUsage {
	/// 바탕.
	pub base: bool,
	/// 그늘.
	pub shade: bool,
	/// 하이라이트.
	pub highlight: bool,
	/// 림.
	pub rim: bool,
	/// 그늘 쪽 림.
	pub shade_rim: bool,
	/// 매트캡.
	pub matcap: bool,
	/// 천사 고리.
	pub angel_ring: bool,
	/// 껍데기 바깥선.
	pub outline: bool,
}

impl Default for ToonLightColorUsage {
	//==============================================================================
	/// 기본값. (모두 켬)
	//==============================================================================
	fn default() -> Self {
		ToonLightColorUsage { base: true, shade: true, highlight: true, rim: true, shade_rim: true, matcap: true, angel_ring: true, outline: true }
	}
}

//==============================================================================
/// 색마다 빛 색을 쓰는 몫. (0 ~ 1, 원본 setLightColorUsage 에 수를 준 꼴, 기본 모두 1)
/// - 그 몫만큼 빛 색을 섞는다. 바탕, 그늘, 하이라이트는 mix(빛의 세기, 빛 색, 몫), 나머지는 mix(흰색, 빛 색, 몫)이다. (1 은 ToonLightColorUsage 의 true, 0 은 false 와 같은 화면)
/// - lilToon 의 ライトのモノクロ化(빛의 채도)를 색마다 둔 꼴이다. 0 ~ 1 밖은 자르고 NaN 은 0 으로 받는다.
///
/// # 예제
/// 그늘은 빛 색을 반만, 바깥선은 빛을 받지 않게
/// ```rust
/// use vanilla::{ToonLightColorUsageAmount, ToonLightSet};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_light_color_usage_amount(ToonLightColorUsageAmount { shade: 0.5, outline: 0.0, ..ToonLightColorUsageAmount::default() });
/// assert_eq!(light_set.get_light_color_usage_amount().shade, 0.5);
/// assert_eq!(light_set.get_light_color_usage_amount().base, 1.0);
/// assert!(light_set.get_light_color_usage().shade);
/// assert!(!light_set.get_light_color_usage().outline);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonLightColorUsageAmount {
	/// 바탕.
	pub base: f64,
	/// 그늘.
	pub shade: f64,
	/// 하이라이트.
	pub highlight: f64,
	/// 림.
	pub rim: f64,
	/// 그늘 쪽 림.
	pub shade_rim: f64,
	/// 매트캡.
	pub matcap: f64,
	/// 천사 고리.
	pub angel_ring: f64,
	/// 껍데기 바깥선.
	pub outline: f64,
}

impl Default for ToonLightColorUsageAmount {
	//==============================================================================
	/// 기본값. (모두 1)
	//==============================================================================
	fn default() -> Self {
		ToonLightColorUsageAmount { base: 1.0, shade: 1.0, highlight: 1.0, rim: 1.0, shade_rim: 1.0, matcap: 1.0, angel_ring: 1.0, outline: 1.0 }
	}
}

impl ToonLightColorUsageAmount {
	//==============================================================================
	/// 참 거짓 빛 색 쓰기를 몫으로. (true 는 1, false 는 0)
	///
	/// # 인자
	/// - `light_color_usage`: 색마다 빛 색을 곱할지의 참 거짓.
	///
	/// # 돌려줌
	/// 색마다의 몫.
	//==============================================================================
	pub fn from_usage(light_color_usage: ToonLightColorUsage) -> ToonLightColorUsageAmount {
		let read_amount = |is_used: bool| if is_used { 1.0 } else { 0.0 };
		ToonLightColorUsageAmount {
			base: read_amount(light_color_usage.base),
			shade: read_amount(light_color_usage.shade),
			highlight: read_amount(light_color_usage.highlight),
			rim: read_amount(light_color_usage.rim),
			shade_rim: read_amount(light_color_usage.shade_rim),
			matcap: read_amount(light_color_usage.matcap),
			angel_ring: read_amount(light_color_usage.angel_ring),
			outline: read_amount(light_color_usage.outline),
		}
	}

	//==============================================================================
	/// 0 ~ 1 로 자른 몫. (NaN 은 0)
	//==============================================================================
	fn clamped(self) -> ToonLightColorUsageAmount {
		let read_amount = |amount: f64| if amount.is_nan() { 0.0 } else { amount.clamp(0.0, 1.0) };
		ToonLightColorUsageAmount {
			base: read_amount(self.base),
			shade: read_amount(self.shade),
			highlight: read_amount(self.highlight),
			rim: read_amount(self.rim),
			shade_rim: read_amount(self.shade_rim),
			matcap: read_amount(self.matcap),
			angel_ring: read_amount(self.angel_ring),
			outline: read_amount(self.outline),
		}
	}
}

//==============================================================================
/// 그늘 쪽 림 빛. (선형 색과 거듭제곱, 거듭제곱이 0 이하면 없음)
///
/// # 예제
/// 그늘 쪽에 푸른 테
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_rim_light([0.8, 0.75, 0.6], 3.0, 0.1, 1.0);
/// light_set.set_shade_rim_light([0.2, 0.3, 0.6], 2.5);
/// assert_eq!(light_set.get_shade_rim_light().power, 2.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonShadeRimLight {
	/// 더할 선형 색. ([r, g, b])
	pub color: [f64; 3],
	/// 거듭제곱. (0 이하면 없음)
	pub power: f64,
}

//==============================================================================
/// 빛 꼴. (is_energy_normalized 바탕색 x 빛을 π 로 나눌지)
///
/// # 예제
/// 빛 세기를 조도로 주는 빛 꼴
/// ```rust
/// use vanilla::{ToonLightModel, ToonLightSet};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_light_model(ToonLightModel { is_energy_normalized: true });
/// assert!(light_set.get_light_model().is_energy_normalized);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToonLightModel {
	/// 바탕색 x 빛을 π 로 나눌지. (하이라이트에는 (exponent + 8) / 8π 를 곱한다, 기본 false)
	pub is_energy_normalized: bool,
}

//==============================================================================
/// 그늘 셋. (유니티 툰 셰이더의 바탕, 1 차 그늘, 2 차 그늘과 그 경계의 Step, Feather, second_step 이 0 이하면 2 차 그늘 없음)
///
/// # 예제
/// 따뜻한 1 차 그늘과 짙은 2 차 그늘
/// ```rust
/// use vanilla::{ToonLightSet, ToonShade};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_shade(ToonShade { step: 0.5, feather: 0.03, color: [0.8, 0.62, 0.6], second_step: 0.2, second_feather: 0.03, second_color: [0.5, 0.36, 0.42], is_half_lambert: true });
/// assert_eq!(light_set.get_shade_ramp().positions, vec![0.0, 0.2, 0.5]);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonShade {
	/// 바탕과 1 차 그늘의 경계. (빛을 받는 몫 x 의 자리, 반 램버트면 0.5 가 해와 직각인 면)
	pub step: f64,
	/// 바탕과 1 차 그늘 경계의 부드러움.
	pub feather: f64,
	/// 1 차 그늘 색. (바탕색과 빛에 곱하는 선형 배)
	pub color: [f64; 3],
	/// 1 차와 2 차 그늘의 경계. (0 이하면 2 차 그늘 없음)
	pub second_step: f64,
	/// 1 차와 2 차 그늘 경계의 부드러움.
	pub second_feather: f64,
	/// 2 차 그늘 색.
	pub second_color: [f64; 3],
	/// x 를 반 램버트로 셀지.
	pub is_half_lambert: bool,
}

impl Default for ToonShade {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonShade { step: 0.5, feather: 0.02, color: [0.5, 0.48, 0.66], second_step: 0.0, second_feather: 0.02, second_color: [0.32, 0.3, 0.48], is_half_lambert: true }
	}
}

//==============================================================================
/// 그늘 램프. (칸마다 자리, 선형 색, 부드러움, 칸이 비면 부드러운 램버트, 첫 칸의 자리와 부드러움은 쓰지 않는다)
///
/// # 예제
/// 세 칸 램프를 바로 주기
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_shade_ramp(&[0.0, 0.4, 0.62], &[[0.3, 0.3, 0.45], [0.62, 0.6, 0.75], [1.0, 1.0, 1.0]], &[0.0, 0.05, 0.02], true);
/// let shade_ramp = light_set.get_shade_ramp();
/// assert_eq!(shade_ramp.positions, vec![0.0, 0.4, 0.62]);
/// assert!(shade_ramp.is_half_lambert);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToonShadeRamp {
	/// 칸마다의 자리. (빛을 받는 몫 x, 오름차순)
	pub positions: Vec<f64>,
	/// 칸마다의 선형 [r, g, b] 배.
	pub colors: Vec<[f64; 3]>,
	/// 칸마다의 부드러움. (그 칸으로 넘어가는 너비)
	pub feathers: Vec<f64>,
	/// x 를 dot x 0.5 + 0.5 로 셀지. (아니면 max(dot, 0))
	pub is_half_lambert: bool,
}

//==============================================================================
/// 램프 텍스처의 줄 꼴. (set_ramp_texture_with_options, 원본 setRampTexture 의 셋째 인자 { rowCount, hasSpecularRows })
/// - 텍스처 줄 수는 row_count x (has_specular_rows 면 2) 다. 줄 i 가 확산, row_count + i 가 반사 램프이고, 줄 r 은 v = (r + 0.5) / 전체 줄 수로 읽는다.
/// - 줄 사이가 번지지 않게 거르지 않는 텍스처로 짓거나 줄마다 높이를 여러 텍셀로 둔다. 기본은 줄 하나(반사 줄 없음)다.
///
/// # 예제
/// 확산 두 줄과 반사 두 줄을 담은 네 줄 램프 텍스처
/// ```rust
/// use vanilla::{ToonLightResponse, ToonRampTextureOptions};
///
/// let mut light_response = ToonLightResponse::new();
/// light_response.set_ramp_texture_with_options(None, true, ToonRampTextureOptions { row_count: 2, has_specular_rows: true });
/// assert_eq!(light_response.get_ramp_texture_options(), ToonRampTextureOptions { row_count: 2, has_specular_rows: true });
/// assert_eq!(ToonRampTextureOptions::default().row_count, 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonRampTextureOptions {
	/// 확산 줄 수. (1 이상, 0 이면 1 로 본다)
	pub row_count: u32,
	/// 확산 줄 아래에 반사 줄을 같은 수만큼 두었는지.
	pub has_specular_rows: bool,
}

impl Default for ToonRampTextureOptions {
	//==============================================================================
	/// 기본값. (줄 하나, 반사 줄 없음)
	//==============================================================================
	fn default() -> Self {
		ToonRampTextureOptions { row_count: 1, has_specular_rows: false }
	}
}

//==============================================================================
/// 반사 램프. (칸마다 자리, 선형 색, 부드러움, 그늘 램프 칸과 같은 셈, 원본 setSpecularRamp 의 { positions, colors, feathers })
/// - 칸은 자리(블린 퐁 값 0 ~ 1)의 오름차순이다. 첫 칸의 자리와 부드러움은 쓰지 않는다. (블린 퐁이 둘째 칸 밑이면 첫 칸 색, 보통 검정)
/// - 칸이 둘보다 적으면 없음이다. (기본)
///
/// # 예제
/// 검정에서 따뜻한 빛, 흰 점으로 넘어가는 세 칸 반사 램프
/// ```rust
/// use vanilla::{ToonLightSet, ToonSpecularRamp, TOON_MAXIMUM_SPECULAR_RAMP_STEPS};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_specular(0.8, 32.0, 0.0, [1.0, 1.0, 1.0]);
/// light_set.set_specular_ramp(ToonSpecularRamp { positions: vec![0.0, 0.35, 0.7], colors: vec![[0.0; 3], [0.9, 0.6, 0.4], [1.0; 3]], feathers: vec![0.0, 0.05, 0.02] });
/// assert_eq!(light_set.get_specular_ramp().positions.len(), 3);
/// assert_eq!(TOON_MAXIMUM_SPECULAR_RAMP_STEPS, 4);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToonSpecularRamp {
	/// 칸마다의 자리. (블린 퐁 값, 오름차순)
	pub positions: Vec<f64>,
	/// 칸마다의 선형 [r, g, b].
	pub colors: Vec<[f64; 3]>,
	/// 칸마다의 부드러움. (그 칸으로 넘어가는 너비, 없는 칸은 0)
	pub feathers: Vec<f64>,
}

//==============================================================================
/// 림 빛. (선형 색, 거듭제곱, 부드러움 0 ~ 1, 해를 받는 쪽에만 둘 몫 0 ~ 1)
///
/// # 예제
/// 해 쪽에만 서는 단단한 테
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
/// let rim_light = light_set.get_rim_light();
/// assert_eq!((rim_light.feather, rim_light.light_mask), (0.0, 1.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonRimLight {
	/// 더할 선형 색. ([r, g, b])
	pub color: [f64; 3],
	/// 거듭제곱. (클수록 테가 가늘다, 0 이면 없음)
	pub power: f64,
	/// 0 이면 단단한 테, 1 이면 부드러운 테.
	pub feather: f64,
	/// 1 이면 해를 받는 쪽에만 테를 둔다. (0 ~ 1)
	pub light_mask: f64,
}

//==============================================================================
/// 림 그늘. (원본 getRimShade 의 꼴, 가장자리의 확산에 색을 곱한다, 세기 0 이면 없음)
/// - 셈은 mix(1, color, smoothstep(border - feather, border + feather, pow(1 - max(dot(N, V), 0), fresnel_power)) x strength x 림 마스크) 를 확산에 곱한다.
///   feather 가 화소 하나 너비(fwidth)보다 작으면 그 너비로 막는다. (림 마스크는 마스크 텍스처 G 와 그리기의 rim_scale)
///
/// # 예제
/// 가장자리를 푸른 그늘로 어둡게
/// ```rust
/// use vanilla::{ToonLightSet, ToonRimShade};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_rim_shade([0.35, 0.38, 0.55], 0.8, 0.6, 0.15, 2.0, 1.0);
/// let rim_shade: ToonRimShade = light_set.get_rim_shade();
/// assert_eq!((rim_shade.strength, rim_shade.fresnel_power), (0.8, 2.0));
/// assert_eq!(ToonRimShade::default().strength, 0.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonRimShade {
	/// 곱할 선형 색. ([r, g, b], 검정에 가까울수록 진한 그늘, 기본 [0.5, 0.5, 0.5])
	pub color: [f64; 3],
	/// 세기. (0 ~ 1, 기본 0 이면 없음)
	pub strength: f64,
	/// 그늘이 갈리는 프레넬 값. (기본 0.5, 작을수록 넓다)
	pub border: f64,
	/// 경계의 반 너비. (기본 0.1, 0 이상)
	pub feather: f64,
	/// 프레넬 거듭제곱. (기본 1, 클수록 가늘다, 0.0001 이상)
	pub fresnel_power: f64,
	/// 노멀 맵을 따르는 몫. (기본 1, 0 이면 모형 노멀만, 0 ~ 1)
	pub normal_strength: f64,
}

impl Default for ToonRimShade {
	//==============================================================================
	/// 기본값. (원본 생성자의 림 그늘과 같다, 세기 0 이라 없음)
	//==============================================================================
	fn default() -> Self {
		ToonRimShade { color: [0.5; 3], strength: 0.0, border: 0.5, feather: 0.1, fresnel_power: 1.0, normal_strength: 1.0 }
	}
}

//==============================================================================
/// 역광. (원본 setBacklight 의 꼴, 해가 뒤에 있을 때 가장자리에 드는 빛, 색이 모두 0 이하면 없음)
/// - 셈은 smoothstep(border - feather, border + feather, e) x mix(1, max(dot(-T, V), 0), directivity) 에 그림자 받기와 뒷면 끄기를 곱한 몫으로 색 x 해 빛 색을 림에 더한다.
///   e = mix(dot(N, -T) x 0.5 + 0.5, 1 - max(dot(N, V), 0), view_influence), T 는 해 쪽, V 는 카메라 쪽이다. feather 가 화소 하나 너비보다 작으면 그 너비로 막는다.
///
/// # 예제
/// 해가 뒤에 있을 때 가장자리에 서는 따뜻한 역광
/// ```rust
/// use vanilla::{ToonBacklight, ToonLightSet};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_backlight(ToonBacklight { color: [0.9, 0.7, 0.45], border: 0.4, feather: 0.08, ..ToonBacklight::default() });
/// let backlight = light_set.get_backlight();
/// assert_eq!((backlight.directivity, backlight.is_backface_disabled), (1.0, true));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonBacklight {
	/// 더할 선형 색. ([r, g, b], 기본 [0, 0, 0] 이면 없음)
	pub color: [f64; 3],
	/// 범위 값이 갈리는 자리. (기본 0.35)
	pub border: f64,
	/// 경계의 반 너비. (기본 0.05, 0 이상)
	pub feather: f64,
	/// 해가 뒤에 있는 몫을 따르는 몫. (0 ~ 1, 기본 1, 0 이면 해가 앞이어도 켜진다)
	pub directivity: f64,
	/// 범위 값이 프레넬(시선 방향)을 따르는 몫. (0 ~ 1, 기본 1, 0 이면 해 반대쪽 반 램버트)
	pub view_influence: f64,
	/// 해 그림자를 받는지. (기본 true)
	pub receives_shadow: bool,
	/// 뒷면에서 끄는지. (기본 true)
	pub is_backface_disabled: bool,
}

impl Default for ToonBacklight {
	//==============================================================================
	/// 기본값. (원본 생성자의 역광과 같다, 색 0 이라 없음)
	//==============================================================================
	fn default() -> Self {
		ToonBacklight { color: [0.0; 3], border: 0.35, feather: 0.05, directivity: 1.0, view_influence: 1.0, receives_shadow: true, is_backface_disabled: true }
	}
}

//==============================================================================
/// 하이라이트. (세기, 블린 퐁 지수, 부드러움 0 ~ 1, 선형 색)
///
/// # 예제
/// 부드러운 하이라이트
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_specular(0.4, 32.0, 1.0, [1.0, 0.95, 0.9]);
/// assert_eq!(light_set.get_specular().exponent, 32.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonSpecular {
	/// 세기. (0 이면 없음)
	pub strength: f64,
	/// 블린 퐁 지수. (클수록 작은 점, 1 밑으로 내리지 않는다)
	pub exponent: f64,
	/// 부드러움. (0 이면 단단한 툰 점, 1 이면 부드러운 블린 퐁)
	pub feather: f64,
	/// 선형 [r, g, b].
	pub color: [f64; 3],
}

//==============================================================================
/// 툰 빛 반응. (머리말 참고)
///
/// # 예제
/// 빛 묶음이 쥔 툰 빛 반응을 바로 고치기
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// let first_version = light_set.get_version();
/// light_set.get_light_response_mut().set_specular(0.5, 40.0, 0.0, [1.0, 1.0, 1.0]);
/// assert!(light_set.get_version() > first_version);
/// assert_eq!(light_set.get_specular().strength, 0.5);
/// ```
//==============================================================================
#[derive(Debug)]
pub struct ToonLightResponse {
	id: u32,
	/// 고친 판.
	version: u64,
	rim_light: ToonRimLight,
	/// 림의 1 - N.V 에 더하는 값.
	rim_lift: f64,
	shade_rim_light: ToonShadeRimLight,
	/// 림 그늘.
	rim_shade: ToonRimShade,
	/// 역광.
	backlight: ToonBacklight,
	/// 바탕빛을 장면 빛의 환경맵으로 받을지. (기본 false, 하늘과 땅 반구)
	is_environment_diffuse: bool,
	/// 바탕빛을 라이트 프로브로 받을지.
	is_light_probe_diffuse: bool,
	/// 바탕빛을 라이트맵으로 받을지.
	is_lightmap_diffuse: bool,
	light_color_usage: ToonLightColorUsageAmount,
	/// 빛마다 받은 몫을 1 로 막는지.
	is_light_intensity_limited: bool,
	specular: ToonSpecular,
	shade_ramp: ToonShadeRamp,
	ramp_texture: Option<GlTexture>,
	/// 램프 텍스처의 줄 꼴.
	ramp_texture_options: ToonRampTextureOptions,
	/// 반사 램프 칸.
	specular_ramp: ToonSpecularRamp,
	light_model: ToonLightModel,
}

impl Default for ToonLightResponse {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonLightResponse::new()
	}
}

//==============================================================================
/// 복제. (값은 같고 번호는 새로)
//==============================================================================
impl Clone for ToonLightResponse {
	//==============================================================================
	/// 복제. (값은 같고 번호는 새로)
	//==============================================================================
	fn clone(&self) -> Self {
		ToonLightResponse {
			id: NEXT_LIGHT_RESPONSE_ID.fetch_add(1, Ordering::Relaxed),
			version: self.version,
			rim_light: self.rim_light,
			rim_lift: self.rim_lift,
			shade_rim_light: self.shade_rim_light,
			rim_shade: self.rim_shade,
			backlight: self.backlight,
			is_environment_diffuse: self.is_environment_diffuse,
			is_light_probe_diffuse: self.is_light_probe_diffuse,
			is_lightmap_diffuse: self.is_lightmap_diffuse,
			light_color_usage: self.light_color_usage,
			is_light_intensity_limited: self.is_light_intensity_limited,
			specular: self.specular,
			shade_ramp: self.shade_ramp.clone(),
			ramp_texture: self.ramp_texture,
			ramp_texture_options: self.ramp_texture_options,
			specular_ramp: self.specular_ramp.clone(),
			light_model: self.light_model,
		}
	}
}

impl ToonLightResponse {
	//==============================================================================
	/// 생성. (기본은 반 램버트 0.5 에서 갈리는 두 단계 그늘, 그늘 색은 서늘한 보라)
	///
	/// # 돌려줌
	/// 새 툰 빛 반응. (번호는 빛 반응마다 다르다)
	//==============================================================================
	pub fn new() -> ToonLightResponse {
		let mut light_response = ToonLightResponse {
			id: NEXT_LIGHT_RESPONSE_ID.fetch_add(1, Ordering::Relaxed),
			version: 0,
			rim_light: ToonRimLight { color: [0.0; 3], power: 0.0, feather: 1.0, light_mask: 0.0 },
			rim_lift: 0.0,
			shade_rim_light: ToonShadeRimLight { color: [0.0; 3], power: 0.0 },
			rim_shade: ToonRimShade::default(),
			backlight: ToonBacklight::default(),
			is_environment_diffuse: false,
			is_light_probe_diffuse: false,
			is_lightmap_diffuse: false,
			light_color_usage: ToonLightColorUsageAmount::default(),
			is_light_intensity_limited: true,
			specular: ToonSpecular { strength: 0.0, exponent: 48.0, feather: 0.0, color: [1.0; 3] },
			shade_ramp: ToonShadeRamp::default(),
			ramp_texture: None,
			ramp_texture_options: ToonRampTextureOptions::default(),
			specular_ramp: ToonSpecularRamp::default(),
			light_model: ToonLightModel::default(),
		};
		light_response.set_shade(ToonShade::default());
		light_response
	}

	//==============================================================================
	/// 고친 판 올리기.
	//==============================================================================
	fn mark_changed(&mut self) {
		self.version += 1;
	}

	//==============================================================================
	/// 번호 반환. (빛 반응마다 다르다, 복제하면 새 번호)
	///
	/// # 돌려줌
	/// 빛 반응 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 판 번호 반환. (고칠 때마다 오른다)
	///
	/// # 돌려줌
	/// 판 번호.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.version
	}

	//==============================================================================
	/// 림 빛 설정. (선형 색, 거듭제곱, 부드러움 0 단단한 테 ~ 1 부드러운 테, 해를 받는 쪽에만 둘 몫 0 ~ 1, 거듭제곱이 0 이하면 없음)
	///
	/// # 인자
	/// - `rim_color`: 더할 선형 색. [r, g, b]
	/// - `rim_power`: 거듭제곱. (클수록 테가 가늘다, 0 이면 없음)
	/// - `rim_feather`: 0 이면 단단한 테, 1 이면 부드러운 테. (원본 기본 1)
	/// - `rim_light_mask`: 1 이면 해를 받는 쪽에만 테를 둔다. (원본 기본 0)
	//==============================================================================
	pub fn set_rim_light(&mut self, rim_color: [f64; 3], rim_power: f64, rim_feather: f64, rim_light_mask: f64) {
		self.rim_light = ToonRimLight { color: rim_color, power: rim_power.max(0.0), feather: rim_feather.clamp(0.0, 1.0), light_mask: rim_light_mask.clamp(0.0, 1.0) };
		self.mark_changed();
	}

	//==============================================================================
	/// 림 빛 반환.
	///
	/// # 돌려줌
	/// 림 빛. (색, 거듭제곱, 부드러움, 해를 받는 쪽에만 둘 몫)
	//==============================================================================
	pub fn get_rim_light(&self) -> ToonRimLight {
		self.rim_light
	}
	//==============================================================================
	/// 림 들기 설정. (림의 거듭제곱에 드는 1 - N.V 에 더할 값, 유한하지 않거나 0 이면 끔)
	/// - set_rim_light 와 따로 기억한다. 0 이 아니고 림 빛이 있는 빛 묶음만 빛 기능 비트 rimLift 로 그린다. (끈 빛 묶음은 셰이더와 화면이 그대로다)
	///
	/// # 인자
	/// - `rim_lift`: 더할 값. (0 보다 크면 림이 면 안쪽까지 들어온다)
	///
	/// # 예제
	/// 면 안쪽까지 들어오는 림
	/// ```rust
	/// use vanilla::ToonLightResponse;
	///
	/// let mut light_response = ToonLightResponse::default();
	/// light_response.set_rim_light([0.6, 0.65, 0.8], 2.5, 1.0, 0.0);
	/// light_response.set_rim_lift(0.2);
	/// assert_eq!(light_response.get_rim_lift(), 0.2);
	/// ```
	//==============================================================================
	pub fn set_rim_lift(&mut self, rim_lift: f64) {
		self.rim_lift = if rim_lift.is_finite() { rim_lift } else { 0.0 };
		self.mark_changed();
	}

	//==============================================================================
	/// 림 들기 반환.
	///
	/// # 돌려줌
	/// 림의 1 - N.V 에 더하는 값.
	//==============================================================================
	pub fn get_rim_lift(&self) -> f64 {
		self.rim_lift
	}


	//==============================================================================
	/// 그늘 쪽 림 빛 설정. (해와 등진 쪽의 테, 선형 색, 거듭제곱, 부드러움은 set_rim_light 의 것을 같이 쓴다, 거듭제곱이 0 이하면 없음)
	///
	/// # 인자
	/// - `shade_rim_color`: 더할 선형 색. [r, g, b]
	/// - `shade_rim_power`: 거듭제곱. (0 이면 없음)
	//==============================================================================
	pub fn set_shade_rim_light(&mut self, shade_rim_color: [f64; 3], shade_rim_power: f64) {
		self.shade_rim_light = ToonShadeRimLight { color: shade_rim_color, power: shade_rim_power.max(0.0) };
		self.mark_changed();
	}

	//==============================================================================
	/// 그늘 쪽 림 빛 반환.
	///
	/// # 돌려줌
	/// 그늘 쪽 림 빛. (색, 거듭제곱)
	//==============================================================================
	pub fn get_shade_rim_light(&self) -> ToonShadeRimLight {
		self.shade_rim_light
	}

	//==============================================================================
	/// 림 그늘 설정. (원본 setRimShade, 림을 그늘로, 가장자리의 확산에 색을 곱한다, 세기가 0 이하면 없음, 셈은 ToonRimShade)
	///
	/// # 인자
	/// - `color`: 곱할 선형 색. [r, g, b] (검정에 가까울수록 진한 그늘)
	/// - `strength`: 세기. (0 ~ 1 로 자른다, 0 이면 없음)
	/// - `border`: 그늘이 갈리는 프레넬 값. (원본 기본 0.5, 작을수록 넓다)
	/// - `feather`: 경계의 반 너비. (원본 기본 0.1, 음수는 0)
	/// - `fresnel_power`: 프레넬 거듭제곱. (원본 기본 1, 클수록 가늘다, 0.0001 아래는 0.0001)
	/// - `normal_strength`: 노멀 맵을 따르는 몫. (원본 기본 1, 0 이면 모형 노멀만, 0 ~ 1 로 자른다)
	///
	/// # 예제
	/// 가장자리를 푸른 그늘로 어둡게
	/// ```rust
	/// use vanilla::ToonLightResponse;
	///
	/// let mut light_response = ToonLightResponse::new();
	/// light_response.set_rim_shade([0.35, 0.38, 0.55], 0.8, 0.6, 0.15, 2.0, 1.0);
	/// assert_eq!(light_response.get_rim_shade().strength, 0.8);
	/// ```
	//==============================================================================
	pub fn set_rim_shade(&mut self, color: [f64; 3], strength: f64, border: f64, feather: f64, fresnel_power: f64, normal_strength: f64) {
		self.rim_shade = ToonRimShade { color, strength: strength.clamp(0.0, 1.0), border, feather: feather.max(0.0), fresnel_power: fresnel_power.max(0.0001), normal_strength: normal_strength.clamp(0.0, 1.0) };
		self.mark_changed();
	}

	//==============================================================================
	/// 림 그늘 반환. (원본 getRimShade, 기본 세기 0 은 없음)
	///
	/// # 돌려줌
	/// 림 그늘. (색, 세기, 범위, 흐림, 프레넬 거듭제곱, 노멀 맵을 따르는 몫)
	//==============================================================================
	pub fn get_rim_shade(&self) -> ToonRimShade {
		self.rim_shade
	}

	//==============================================================================
	/// 역광 설정. (원본 setBacklight, 해가 뒤에 있을 때 가장자리에 드는 빛, 색이 모두 0 이하면 없음, 셈은 ToonBacklight)
	///
	/// # 인자
	/// - `backlight`: 역광. (feather 는 음수면 0, directivity 와 view_influence 는 0 ~ 1 로 자른다, 원본에서 주지 않은 칸은 ToonBacklight::default() 의 값)
	///
	/// # 예제
	/// 해가 뒤에 있을 때 가장자리에 서는 따뜻한 역광
	/// ```rust
	/// use vanilla::{ToonBacklight, ToonLightResponse};
	///
	/// let mut light_response = ToonLightResponse::new();
	/// light_response.set_backlight(ToonBacklight { color: [0.9, 0.7, 0.45], border: 0.4, feather: 0.08, ..ToonBacklight::default() });
	/// assert_eq!(light_response.get_backlight().view_influence, 1.0);
	/// ```
	//==============================================================================
	pub fn set_backlight(&mut self, backlight: ToonBacklight) {
		self.backlight = ToonBacklight { feather: backlight.feather.max(0.0), directivity: backlight.directivity.clamp(0.0, 1.0), view_influence: backlight.view_influence.clamp(0.0, 1.0), ..backlight };
		self.mark_changed();
	}

	//==============================================================================
	/// 역광 반환. (원본 getBacklight, 기본 색 [0, 0, 0] 은 없음)
	///
	/// # 돌려줌
	/// 역광.
	//==============================================================================
	pub fn get_backlight(&self) -> ToonBacklight {
		self.backlight
	}

	//==============================================================================
	/// 바탕빛을 환경맵으로 받을지 설정. (원본 setEnvironmentDiffuse, 켜면 하늘과 땅 반구 대신 장면 빛의 환경맵(구면 조화 함수)을 바탕빛 자리에 더한다)
	/// - 장면 빛에 환경맵이 없으면(LightEnvironment::set_environment_map) 반구 그대로다. 그늘 램프, 림, 하이라이트는 바뀌지 않는다. 환경 반사는 받지 않는다. (매트캡 자리)
	///
	/// # 인자
	/// - `is_enabled`: 환경맵으로 받을지.
	///
	/// # 예제
	/// 툰 캐릭터도 PBR 소품과 같은 하늘의 바탕빛 받기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, ToonRenderer};
	///
	/// fn receive_environment(renderer: &mut ToonRenderer, environment_map: &EnvironmentMap) {
	/// 	renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(Some(environment_map));
	/// 	renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(true);
	/// 	assert!(renderer.get_light_set().get_light_response().is_environment_diffuse());
	/// }
	/// ```
	//==============================================================================
	pub fn set_environment_diffuse(&mut self, is_enabled: bool) {
		self.is_environment_diffuse = is_enabled;
		self.mark_changed();
	}

	//==============================================================================
	/// 바탕빛을 환경맵으로 받는지 반환.
	///
	/// # 돌려줌
	/// 받으면 true. (처음 false)
	//==============================================================================
	pub fn is_environment_diffuse(&self) -> bool {
		self.is_environment_diffuse
	}

	//==============================================================================
	/// 바탕빛을 라이트 프로브로 받을지 설정. (원본 setLightProbeDiffuse, 켜면 하늘과 땅 반구나 환경맵 대신 물체 자리의 라이트 프로브를 바탕빛 자리에 더한다)
	/// - 장면 빛에 라이트 프로브가 없으면(LightEnvironment::set_light_probes) set_environment_diffuse 가 고른 것 그대로다. 그늘 램프, 림, 하이라이트는 바뀌지 않는다.
	///
	/// # 인자
	/// - `is_enabled`: 라이트 프로브로 받을지.
	///
	/// # 예제
	/// 툰 캐릭터도 방마다 다른 바탕빛 받기
	/// ```rust,no_run
	/// use vanilla::{LightProbeGroup, ToonRenderer};
	///
	/// fn receive_light_probes(renderer: &mut ToonRenderer, light_probes: &LightProbeGroup) {
	/// 	let light_set = renderer.get_light_set_mut();
	/// 	light_set.get_light_environment_mut().set_light_probes(Some(light_probes));
	/// 	light_set.get_light_response_mut().set_light_probe_diffuse(true);
	/// }
	/// ```
	//==============================================================================
	pub fn set_light_probe_diffuse(&mut self, is_enabled: bool) {
		self.is_light_probe_diffuse = is_enabled;
		self.mark_changed();
	}

	//==============================================================================
	/// 바탕빛을 라이트 프로브로 받는지 반환.
	///
	/// # 돌려줌
	/// 받으면 true. (처음 false)
	//==============================================================================
	pub fn is_light_probe_diffuse(&self) -> bool {
		self.is_light_probe_diffuse
	}

	//==============================================================================
	/// 바탕빛을 라이트맵으로 받을지 설정. (켜면 라이트맵 자리를 가진 그리기가 하늘과 땅 반구나 환경맵이나 프로브 대신 라이트맵을 바탕빛 자리에 더한다)
	/// - 그리기 꼴의 lightmap_index 가 없거나 장면 빛에 그 라이트맵이 없으면(LightEnvironment::set_lightmaps) 다른 고름 그대로다. 쌍삼차 읽기는 LitMaterial 만 한다.
	/// - 띠 그늘은 직접 빛에서 난다. 그래서 툰 장면의 해는 굽지 않거나 간접만 굽는다. (LightBakeMode::Mixed) 직접까지 구운 해는 이 그리기에서 빠져 띠도 사라진다.
	///
	/// # 인자
	/// - `is_enabled`: 라이트맵으로 받을지.
	///
	/// # 예제
	/// 툰 배경이 구운 간접광 받기
	/// ```
	/// use vanilla::ToonLightSet;
	///
	/// let mut light_set = ToonLightSet::new();
	/// light_set.get_light_response_mut().set_lightmap_diffuse(true);
	/// assert!(light_set.get_light_response().is_lightmap_diffuse());
	/// ```
	//==============================================================================
	pub fn set_lightmap_diffuse(&mut self, is_enabled: bool) {
		self.is_lightmap_diffuse = is_enabled;
		self.mark_changed();
	}

	//==============================================================================
	/// 바탕빛을 라이트맵으로 받는지 반환.
	///
	/// # 돌려줌
	/// 받으면 true. (처음 false)
	//==============================================================================
	pub fn is_lightmap_diffuse(&self) -> bool {
		self.is_lightmap_diffuse
	}

	//==============================================================================
	/// 빛 색 쓰기 설정. (색마다 빛 색을 곱할지)
	///
	/// # 인자
	/// - `light_color_usage`: 색마다 빛 색을 곱할지의 참 거짓. (바탕, 그늘, 하이라이트, 림, 그늘 쪽 림, 매트캡, 천사 고리, 껍데기 바깥선, true 는 몫 1, false 는 몫 0 이다. 0 ~ 1 사이 몫은 set_light_color_usage_amount)
	//==============================================================================
	pub fn set_light_color_usage(&mut self, light_color_usage: ToonLightColorUsage) {
		self.light_color_usage = ToonLightColorUsageAmount::from_usage(light_color_usage);
		self.mark_changed();
	}

	//==============================================================================
	/// 빛 색 쓰기 반환.
	///
	/// # 돌려줌
	/// 색마다 빛 색을 곱할지의 참 거짓. (몫이 0 보다 크면 true, set_light_color_usage_amount 로 준 0 ~ 1 몫은 get_light_color_usage_amount 로 읽는다)
	//==============================================================================
	pub fn get_light_color_usage(&self) -> ToonLightColorUsage {
		let amount = self.light_color_usage;
		ToonLightColorUsage {
			base: amount.base > 0.0,
			shade: amount.shade > 0.0,
			highlight: amount.highlight > 0.0,
			rim: amount.rim > 0.0,
			shade_rim: amount.shade_rim > 0.0,
			matcap: amount.matcap > 0.0,
			angel_ring: amount.angel_ring > 0.0,
			outline: amount.outline > 0.0,
		}
	}

	//==============================================================================
	/// 빛 색 쓰기를 0 ~ 1 몫으로 설정. (원본 setLightColorUsageAmount, setLightColorUsage 에 수를 준 것과 같다, 0 ~ 1 밖은 자르고 NaN 은 0)
	///
	/// # 인자
	/// - `light_color_usage_amount`: 색마다 빛 색을 쓰는 몫. (바탕, 그늘, 하이라이트, 림, 그늘 쪽 림, 매트캡, 천사 고리, 껍데기 바깥선)
	//==============================================================================
	pub fn set_light_color_usage_amount(&mut self, light_color_usage_amount: ToonLightColorUsageAmount) {
		self.light_color_usage = light_color_usage_amount.clamped();
		self.mark_changed();
	}

	//==============================================================================
	/// 빛 색 쓰기를 0 ~ 1 몫으로 반환. (원본 getLightColorUsageAmount, true 는 1, false 는 0, 셰이더가 쓰는 값)
	///
	/// # 돌려줌
	/// 색마다 빛 색을 쓰는 몫.
	//==============================================================================
	pub fn get_light_color_usage_amount(&self) -> ToonLightColorUsageAmount {
		self.light_color_usage
	}

	//==============================================================================
	/// 빛 세기 막기 설정. (true 면 빛마다 받은 몫을 1 로 막아 하얗게 날지 않게 한다, 기본 true, 유니티 툰 셰이더의 Limit Light Intensity)
	/// - 해와 채움 빛은 색의 채널마다 1 로 자른다. (주광의 saturate)
	/// - 점광과 스포트라이트는 감쇠까지 곱한 색의 세기(0.299 R + 0.587 G + 0.114 B)가 1 을 넘으면 세기로 나눈다. (추가 빛의 min(색, 색 / 세기))
	/// - 빛 꼴이 is_energy_normalized 면 π 로 나눈 뒤의 몫을 1 로 막는다.
	/// - 옛 게임 셰이더(빛 세기를 막지 않던 것)를 옮길 때나 세기 1 을 넘는 점광, HDR 블룸을 쓸 때는 set_light_intensity_limited(false).
	///
	/// # 인자
	/// - `is_limited`: true 면 막는다.
	//==============================================================================
	pub fn set_light_intensity_limited(&mut self, is_limited: bool) {
		self.is_light_intensity_limited = is_limited;
		self.mark_changed();
	}

	//==============================================================================
	/// 빛 세기를 막는지 반환.
	///
	/// # 돌려줌
	/// 막으면 true.
	//==============================================================================
	pub fn is_light_intensity_limited(&self) -> bool {
		self.is_light_intensity_limited
	}

	//==============================================================================
	/// 하이라이트 설정. (세기 0 이면 없음, 지수가 클수록 작은 점, 부드러움 0 단단한 툰 점 ~ 1 부드러운 블린 퐁, 선형 색)
	///
	/// # 인자
	/// - `specular_strength`: 세기. (0 이면 없음)
	/// - `specular_exponent`: 블린 퐁 지수. (원본 기본 48, 1 밑으로 내리지 않는다)
	/// - `specular_feather`: 0 ~ 1. (원본 기본 0, 단단한 점)
	/// - `specular_color`: 선형 [r, g, b]. (원본 기본 흰색)
	//==============================================================================
	pub fn set_specular(&mut self, specular_strength: f64, specular_exponent: f64, specular_feather: f64, specular_color: [f64; 3]) {
		self.specular = ToonSpecular { strength: specular_strength.max(0.0), exponent: specular_exponent.max(1.0), feather: specular_feather.clamp(0.0, 1.0), color: specular_color };
		self.mark_changed();
	}

	//==============================================================================
	/// 하이라이트 반환.
	///
	/// # 돌려줌
	/// 하이라이트. (세기, 지수, 부드러움, 색)
	//==============================================================================
	pub fn get_specular(&self) -> ToonSpecular {
		self.specular
	}

	//==============================================================================
	/// 그늘 셋 설정. (ToonShade, 바탕은 흰색 [1, 1, 1])
	///
	/// # 인자
	/// - `shade`: 그늘 셋. (경계와 부드러움과 색, 2 차 그늘, 반 램버트)
	//==============================================================================
	pub fn set_shade(&mut self, shade: ToonShade) {
		if shade.second_step > 0.0 {
			self.set_shade_ramp(&[0.0, shade.second_step, shade.step], &[shade.second_color, shade.color, [1.0; 3]], &[0.0, shade.second_feather, shade.feather], shade.is_half_lambert);
			return;
		}
		self.set_shade_ramp(&[0.0, shade.step], &[shade.color, [1.0; 3]], &[0.0, shade.feather], shade.is_half_lambert);
	}

	//==============================================================================
	/// 그늘 램프 설정. (칸마다 자리, 선형 색, 부드러움, 칸은 2 ~ TOON_MAXIMUM_BAND_STEPS, 둘보다 적으면 부드러운 램버트, 자리는 오름차순)
	///
	/// # 인자
	/// - `positions`: 칸마다의 자리. (빛을 받는 몫 x)
	/// - `colors`: 칸마다의 선형 [r, g, b] 배.
	/// - `feathers`: 칸마다의 부드러움. (그 칸으로 넘어가는 너비)
	/// - `is_half_lambert`: x 를 dot x 0.5 + 0.5 로 셀지. (아니면 max(dot, 0))
	//==============================================================================
	pub fn set_shade_ramp(&mut self, positions: &[f64], colors: &[[f64; 3]], feathers: &[f64], is_half_lambert: bool) {
		let stop_count = positions.len().min(colors.len()).min(TOON_MAXIMUM_BAND_STEPS);
		self.shade_ramp = if stop_count < 2 {
			ToonShadeRamp { positions: Vec::new(), colors: Vec::new(), feathers: Vec::new(), is_half_lambert }
		}
		else {
			ToonShadeRamp {
				positions: positions[..stop_count].to_vec(),
				colors: colors[..stop_count].to_vec(),
				feathers: (0..stop_count).map(|stop_index| feathers.get(stop_index).copied().unwrap_or(0.0).max(0.0)).collect(),
				is_half_lambert,
			}
		};
		self.mark_changed();
	}

	//==============================================================================
	/// 그늘 램프 끄기. (부드러운 램버트)
	//==============================================================================
	pub fn clear_shade_ramp(&mut self) {
		self.set_shade_ramp(&[], &[], &[], false);
	}

	//==============================================================================
	/// 그늘 램프 반환. (칸이 비면 부드러운 램버트)
	///
	/// # 돌려줌
	/// 그늘 램프. (칸마다의 자리, 색, 부드러움과 반 램버트인지)
	//==============================================================================
	pub fn get_shade_ramp(&self) -> &ToonShadeRamp {
		&self.shade_ramp
	}

	//==============================================================================
	/// 고른 칸 설정. (max(dot(N, L), 0) 을 칸 수로 반올림한 회색 칸, 1 ~ TOON_MAXIMUM_BAND_STEPS - 1, 0 이면 부드러운 램버트)
	///
	/// # 인자
	/// - `band_count`: 칸 수. (0 이면 부드럽게)
	//==============================================================================
	pub fn set_band_count(&mut self, band_count: u32) {
		let count = (band_count as usize).min(TOON_MAXIMUM_BAND_STEPS - 1);
		if count == 0 {
			self.clear_shade_ramp();
			return;
		}
		let mut positions = vec![0.0];
		let mut colors = vec![[0.0; 3]];
		let mut feathers = vec![0.0];
		for band_index in 1..=count {
			let value = band_index as f64 / count as f64;
			positions.push((band_index as f64 - 0.5) / count as f64);
			colors.push([value; 3]);
			feathers.push(0.0);
		}
		self.set_shade_ramp(&positions, &colors, &feathers, false);
	}

	//==============================================================================
	/// 회색 칸 램프 설정. (문턱은 값보다 하나 적다, 값은 TOON_MAXIMUM_BAND_STEPS 까지, 첫 문턱 밑이 첫 값, 마지막 문턱 위가 마지막 값)
	///
	/// # 인자
	/// - `thresholds`: 오름차순 문턱.
	/// - `values`: 칸마다의 받는 몫.
	/// - `is_half_lambert`: dot x 0.5 + 0.5 를 문턱에 댈지.
	//==============================================================================
	pub fn set_band_ramp(&mut self, thresholds: &[f64], values: &[f64], is_half_lambert: bool) {
		let value_count = values.len().min(TOON_MAXIMUM_BAND_STEPS);
		let mut positions = vec![0.0];
		let mut colors = Vec::new();
		let mut feathers = vec![0.0];
		for (value_index, value) in values.iter().take(value_count).enumerate() {
			colors.push([*value; 3]);
			if value_index > 0 {
				positions.push(thresholds.get(value_index - 1).copied().unwrap_or(1e9));
				feathers.push(0.0);
			}
		}
		self.set_shade_ramp(&positions, &colors, &feathers, is_half_lambert);
	}

	//==============================================================================
	/// 램프 텍스처 설정. (칸 대신 텍스처의 가로를 읽는다, None 이면 칸으로, ToonRenderer::create_texture 로 지은 것, 왼쪽이 그늘 오른쪽이 빛)
	///
	/// # 인자
	/// - `ramp_texture`: 램프 텍스처나 None.
	/// - `is_half_lambert`: x 를 반 램버트로 셀지. (원본 기본 true)
	//==============================================================================
	pub fn set_ramp_texture(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool) {
		self.set_ramp_texture_with_options(ramp_texture, is_half_lambert, ToonRampTextureOptions::default());
	}

	//==============================================================================
	/// 줄 꼴을 받는 램프 텍스처 설정. (set_ramp_texture 에 여러 줄과 반사 줄, 원본 setRampTexture 의 셋째 인자)
	/// - 줄 수는 options.row_count x (has_specular_rows 면 2) 이고 줄 i 가 확산, row_count + i 가 반사 램프다. (줄 r 은 v = (r + 0.5) / 전체 줄 수)
	/// - row_count 가 0 이면 1 로 본다. 그리기의 ramp_row, ramp_row_from_control 이 줄을 고른다.
	///
	/// # 인자
	/// - `ramp_texture`: 램프 텍스처나 None.
	/// - `is_half_lambert`: x 를 반 램버트로 셀지. (원본 기본 true)
	/// - `options`: 줄 꼴.
	//==============================================================================
	pub fn set_ramp_texture_with_options(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool, options: ToonRampTextureOptions) {
		self.ramp_texture = ramp_texture;
		self.shade_ramp.is_half_lambert = is_half_lambert;
		self.ramp_texture_options = ToonRampTextureOptions { row_count: options.row_count.max(1), has_specular_rows: options.has_specular_rows };
		self.mark_changed();
	}

	//==============================================================================
	/// 램프 텍스처의 줄 꼴 반환. (set_ramp_texture 로 주었으면 줄 하나)
	///
	/// # 돌려줌
	/// 줄 꼴.
	//==============================================================================
	pub fn get_ramp_texture_options(&self) -> ToonRampTextureOptions {
		self.ramp_texture_options
	}

	//==============================================================================
	/// 반사 램프 설정. (칸마다 자리, 선형 색, 부드러움, 칸은 2 ~ TOON_MAXIMUM_SPECULAR_RAMP_STEPS, 둘보다 적으면 비운다, 그늘 램프 칸과 같은 셈)
	/// - 반사 = 칸 색 x 세기 x 빛 색 x 빛을 받는 단계라 set_specular 의 색과 부드러움은 쓰지 않는다. 세기와 지수는 그대로 쓴다. (세기가 0 이면 없다)
	/// - 램프 텍스처에 반사 줄이 있으면 그것이 먼저다. (ToonRampTextureOptions::has_specular_rows)
	///
	/// # 인자
	/// - `specular_ramp`: 반사 램프. (칸 수는 자리와 색 가운데 적은 쪽, 넘는 칸은 버림, 없는 부드러움은 0, 음수는 0)
	//==============================================================================
	pub fn set_specular_ramp(&mut self, specular_ramp: ToonSpecularRamp) {
		let stop_count = specular_ramp.positions.len().min(specular_ramp.colors.len()).min(TOON_MAXIMUM_SPECULAR_RAMP_STEPS);
		self.specular_ramp = if stop_count < 2 {
			ToonSpecularRamp::default()
		}
		else {
			ToonSpecularRamp {
				positions: specular_ramp.positions[..stop_count].to_vec(),
				colors: specular_ramp.colors[..stop_count].to_vec(),
				feathers: (0..stop_count).map(|stop_index| specular_ramp.feathers.get(stop_index).copied().unwrap_or(0.0).max(0.0)).collect(),
			}
		};
		self.mark_changed();
	}

	//==============================================================================
	/// 반사 램프 끄기. (램프 텍스처의 반사 줄이 없으면 0.5 문턱의 하이라이트)
	//==============================================================================
	pub fn clear_specular_ramp(&mut self) {
		self.set_specular_ramp(ToonSpecularRamp::default());
	}

	//==============================================================================
	/// 반사 램프 반환. (칸이 비면 없음)
	///
	/// # 돌려줌
	/// 반사 램프.
	//==============================================================================
	pub fn get_specular_ramp(&self) -> &ToonSpecularRamp {
		&self.specular_ramp
	}

	//==============================================================================
	/// 램프 텍스처 반환. (없으면 None)
	///
	/// # 돌려줌
	/// 램프 텍스처. (없으면 None)
	//==============================================================================
	pub fn get_ramp_texture(&self) -> Option<GlTexture> {
		self.ramp_texture
	}

	//==============================================================================
	/// 빛 꼴 설정.
	///
	/// # 인자
	/// - `light_model`: 빛 꼴. (is_energy_normalized)
	//==============================================================================
	pub fn set_light_model(&mut self, light_model: ToonLightModel) {
		self.light_model = light_model;
		self.mark_changed();
	}

	//==============================================================================
	/// 빛 꼴 반환.
	///
	/// # 돌려줌
	/// 빛 꼴. (is_energy_normalized)
	//==============================================================================
	pub fn get_light_model(&self) -> ToonLightModel {
		self.light_model
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 그늘 셋이 램프 칸을 짓고, 고칠 때마다 판 번호가 오르고, 복제하면 번호가 새로 붙는지.
	//==============================================================================
	#[test]
	fn shade_and_versions() {
		let mut light_response = ToonLightResponse::new();
		assert_eq!(light_response.get_shade_ramp().positions, vec![0.0, 0.5]);
		let first_version = light_response.get_version();
		light_response.set_shade(ToonShade { second_step: 0.2, ..ToonShade::default() });
		assert_eq!(light_response.get_shade_ramp().positions, vec![0.0, 0.2, 0.5]);
		assert!(light_response.get_version() > first_version);
		light_response.set_light_intensity_limited(false);
		let cloned_response = light_response.clone();
		assert_ne!(cloned_response.get_id(), light_response.get_id());
		assert!(!cloned_response.is_light_intensity_limited());
	}
}
