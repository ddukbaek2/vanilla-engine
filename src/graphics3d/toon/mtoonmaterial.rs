//==============================================================================
//! VRM 의 툰 재질(MToon)을 툰 렌더러의 값으로 옮기는 셈. (vanilla.js graphics3d/toon/mtoonmaterial.js, GL 을 쓰지 않는다, 텍스처와 빛 묶음은 MtoonMaterialSet 이 짓는다)
//! - VRM 1.0 은 재질의 VRMC_materials_mtoon 확장이다. (<https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_materials_mtoon-1.0>)
//! - VRM 0.x 는 루트의 extensions.VRM.materialProperties 이고 같은 차례의 재질을 덮는다. (<https://github.com/vrm-c/vrm-specification/tree/master/specification/0.0>)
//!   0.x 명세는 칸의 이름과 자료형만 정한다. 값의 뜻은 공식 셰이더(<https://github.com/Santarh/MToon>), 1.0 으로 바꾸는 식은 UniVRM 의 옮기기(<https://github.com/vrm-c/UniVRM> 의 MigrationMToonMaterial, MToon10Migrator)를 따른다.
//!   띠의 두 끝(shadeShift 와 mix(1, shadeShift, shadeToony))이 같아지게 1.0 의 값으로 바꾼 뒤 한 길로 옮긴다. 두 판의 그림이 다른 곳(림과 매트캡의 빛, 굵기 그림의 채널, 화면 굵기의 거리 한도, 흐름의 차례)은 0.x 셰이더를 따른다.
//! - 그늘 띠: 명세의 s = linearstep(-1 + toony, 1 - toony, dot(N, L) + shift) 는 반 램버트 자리 x = dot x 0.5 + 0.5 에서
//!   자리 1 - toony / 2, 부드러움 1 - toony 인 램프 칸과 같다. shift 는 shade_offset 에 반으로 넣는다. (그림자는 옮긴 뒤의 x 에 곱해져 늘 그늘로 들어간다)
//! - 그늘 색: 바탕과 그늘이 같은 그림이면 램프의 바닥 칸을 그늘 색 / 바탕색으로 두어 명세와 같은 색이다. 그림이 다르면 그늘 색을 곱한 그늘 색 텍스처(Replace)로 옮긴다.
//!   램프의 바닥 칸이 흰색이면 밝기 단계를 가를 수 없어 휘도를 SHADE_LUMINANCE_LIMIT 로 막는다. (그늘 색이 바탕색과 같은 재질의 그늘이 2% 어둡다)
//! - 텍스처의 움직임: 흐름만 있는 재질은 uv_transform 의 옮김이다. 돌림이나 마스크가 있으면 ToonMaterial 의 uv_motion 이고, 꼭짓점에 구운 옮김의 축과 중심을 주어 옮기기 앞의 좌표에서 돈 것과 같게 한다.
//!   1.0 은 돌린 다음 흐르고, 0.x 는 흐른 다음 돈다. 0.x 에 마스크와 흐름과 돌림이 모두 있으면 1.0 의 차례로 그리고 unsupported_list 에 남긴다. (마스크가 0 과 1 사이인 곳만 다르다)
//! - 옮기지 못하는 칸은 서술의 unsupported_list 에 이름으로 남긴다.
//!
//! # 예제
//! 옮기지 못한 칸이 있는 재질 찾기
//! ```rust
//! use vanilla::read_glb_arrays_with_mtoon;
//!
//! fn print_unsupported(bytes: &[u8]) -> Result<(), String> {
//! 	for range in read_glb_arrays_with_mtoon(bytes, None, None, None)?.material_ranges.iter() {
//! 		if let Some(mtoon) = range.mtoon.as_ref().filter(|mtoon| !mtoon.unsupported_list.is_empty()) {
//! 			println!("{} {}", range.material_range.name, mtoon.unsupported_list.join(", "));
//! 		}
//! 	}
//! 	Ok(())
//! }
//!
//! assert!(print_unsupported(&[]).is_err());
//! ```
//==============================================================================
use std::f64::consts::PI;

use serde_json::{json, Map, Value};

use crate::core::colorspace::ColorSpace;
use crate::graphics3d::lightenvironment::LightEnvironment;
use crate::graphics3d::toon::glbmeshreader::ToonPartArrays;
use crate::graphics3d::toon::meshbuilder::{MeshBuilder, ToonMaterialRange, ToonMeshArrays, ToonMeshPiece, ToonRangeDrawOptions};
use crate::graphics3d::toon::toonlightresponse::{ToonLightColorUsageAmount, ToonLightResponse};
use crate::graphics3d::toon::toonmaterial::{ToonMatcapBlend, ToonOutlineBaseColorMode, ToonShadeColorBlend};
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;

const MTOON_EXTENSION_NAME: &str = "VRMC_materials_mtoon";
const TEXTURE_TRANSFORM_EXTENSION_NAME: &str = "KHR_texture_transform";
const EMISSIVE_STRENGTH_EXTENSION_NAME: &str = "KHR_materials_emissive_strength";
/// VRM 0.x 의 materialProperties.shader.
const LEGACY_MTOON_SHADER_NAME: &str = "VRM/MToon";
/// VRM 0.x 에서 바꾼 확장의 specVersion.
const LEGACY_SPEC_VERSION: &str = "0.x";
/// 램프 바닥 칸의 휘도 한도. (맨 위 칸 1 과 갈라야 채움 빛과 점광의 밝기 단계가 선다)
const SHADE_LUMINANCE_LIMIT: f64 = 0.98;
/// 이보다 작은 색 성분은 0 으로 본다.
const COLOR_EPSILON: f64 = 0.0001;
/// 림 거듭제곱의 바닥. (명세의 max(power, 0.00001))
const MINIMUM_RIM_POWER: f64 = 0.00001;
/// glTF 샘플러의 wrapS.
const CLAMP_TO_EDGE: u64 = 33071;
/// glTF 샘플러의 magFilter.
const NEAREST: u64 = 9728;
/// 깊이를 쓰는 비치는 재질의 그리기 차례. (깊이를 쓰지 않는 것 3000 - 9 보다 먼저)
const WRITTEN_TRANSPARENT_QUEUE: i32 = 2501;
/// 비치는 재질의 그리기 차례.
const TRANSPARENT_QUEUE: i32 = 3000;
/// VRM 0.x 의 _BlendMode 가 비침.
const LEGACY_TRANSPARENT_BLEND_MODE: f64 = 2.0;
/// VRM 0.x 의 _BlendMode 가 깊이를 쓰는 비침.
const LEGACY_WRITTEN_TRANSPARENT_BLEND_MODE: f64 = 3.0;
/// VRM 0.x 셰이더의 _ShadeColor 기본값. (sRGB)
const LEGACY_SHADE_COLOR: [f64; 3] = [0.97, 0.81, 0.86];
/// VRM 0.x 의 바깥선 굵기 그림이 쓰는 채널.
const RED_CHANNEL: usize = 0;
/// 1.0 의 바깥선 굵기 그림이 쓰는 채널.
const GREEN_CHANNEL: usize = 1;
/// 1.0 의 움직임 마스크 그림이 쓰는 채널. (0.x 는 R)
const BLUE_CHANNEL: usize = 2;
/// renderQueueOffsetNumber 의 크기 한도.
const RENDER_QUEUE_OFFSET_LIMIT: i32 = 9;
/// VRM 0.x 의 굵기(센티미터)를 미터로.
const LEGACY_OUTLINE_WIDTH_SCALE: f64 = 0.01;
/// VRM 0.x 의 화면 굵기(화면 높이 반의 백분율)를 화면 높이의 비율로.
const LEGACY_SCREEN_OUTLINE_WIDTH_SCALE: f64 = 0.005;

//==============================================================================
/// MToon 바깥선 굵기의 단위. (MtoonDescription 의 outline_width_mode, 원본 MtoonOutlineWidthMode)
///
/// # 예제
/// 화면 비율 굵기를 쓰는 재질만 고르기
/// ```rust
/// use vanilla::{MtoonDescription, MtoonOutlineWidthMode};
///
/// let mut screen_outlined = MtoonDescription::default();
/// screen_outlined.outline_width_mode = MtoonOutlineWidthMode::ScreenCoordinates;
/// screen_outlined.outline_width_factor = 0.005;
/// let description_list = [MtoonDescription::default(), screen_outlined];
/// assert_eq!(description_list.iter().filter(|mtoon| mtoon.outline_width_mode == MtoonOutlineWidthMode::ScreenCoordinates).count(), 1);
/// assert_eq!(MtoonOutlineWidthMode::default(), MtoonOutlineWidthMode::None);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MtoonOutlineWidthMode {
	/// 바깥선 없음. (원본 "none")
	#[default]
	None,
	/// 미터. (원본 "worldCoordinates")
	WorldCoordinates,
	/// 화면 높이에 대한 비율. (원본 "screenCoordinates")
	ScreenCoordinates,
}

//==============================================================================
/// MToon 이 쓰는 텍스처 하나. (그림 차례와 샘플러, 원본 { imageIndex, isRepeated, isFiltered })
///
/// # 예제
/// ```rust
/// use vanilla::MtoonTexture;
///
/// let mut texture = MtoonTexture::default();
/// texture.image_index = 3;
/// assert!(texture.is_repeated && texture.is_filtered);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MtoonTexture {
	/// 그림 차례. (read_glb_images 의 차례)
	pub image_index: usize,
	/// 되풀이할지. (샘플러의 wrapS 가 CLAMP_TO_EDGE 면 false)
	pub is_repeated: bool,
	/// 고르게 읽을지. (샘플러의 magFilter 가 NEAREST 면 false)
	pub is_filtered: bool,
}

impl Default for MtoonTexture {
	//==============================================================================
	/// 기본값. (첫 그림, 되풀이하고 고르게)
	//==============================================================================
	fn default() -> Self {
		MtoonTexture { image_index: 0, is_repeated: true, is_filtered: true }
	}
}

//==============================================================================
/// 돌거나 움직임 마스크가 있는 MToon 의 움직임. (MtoonDescription 의 uv_motion, 원본 { pivot, axes, isScrolledFirst })
///
/// # 예제
/// 서술의 움직임을 툰 재질의 움직임으로
/// ```rust
/// use vanilla::{MtoonUvMotion, ToonUvMotion};
///
/// let motion = MtoonUvMotion::default();
/// let uv_motion = ToonUvMotion { rotation: 0.25, pivot: motion.pivot, axes: motion.axes, mask_texture: None };
/// assert_eq!(uv_motion, ToonUvMotion { rotation: 0.25, ..ToonUvMotion::default() });
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MtoonUvMotion {
	/// 돌림의 중심. (구운 옮김까지 거친 좌표)
	pub pivot: [f64; 2],
	/// 돌림이 볼 두 축. (구운 옮김의 [U 축 u, U 축 v, V 축 u, V 축 v])
	pub axes: [f64; 4],
	/// 흐른 다음 도는지. (0.x 는 true, 1.0 은 false)
	pub is_scrolled_first: bool,
}

impl Default for MtoonUvMotion {
	//==============================================================================
	/// 기본값. (그림 가운데, 옮김 없는 두 축, 돌린 다음 흐름)
	//==============================================================================
	fn default() -> Self {
		MtoonUvMotion { pivot: [0.5, 0.5], axes: [1.0, 0.0, 0.0, 1.0], is_scrolled_first: false }
	}
}

//==============================================================================
/// 재질 하나의 MToon 서술. (MtoonMaterialRange 의 mtoon, 칸 이름은 명세의 이름을 러스트 꼴로 적은 것, 원본은 평범한 객체)
/// - 색은 모두 선형이다. VRM 0.x 의 재질도 1.0 의 값으로 바뀌어 담긴다. (spec_version 이 "0.x")
/// - VRM 0.x 에서 온 재질만 값이 다른 칸: matcap_lighting_mix_factor, is_matcap_rim_multiplied, outline_width_channel, uv_animation_mask_channel, outline_scaled_max_distance, light_color_attenuation_factor.
/// - 판이 오르면 칸이 늘 수 있다. 직접 지을 때는 ..MtoonDescription::default() 로 나머지를 채운다.
///
/// # 예제
/// 명세의 기본값
/// ```rust
/// use vanilla::MtoonDescription;
///
/// let mtoon = MtoonDescription::default();
/// assert_eq!((mtoon.shading_shift_factor, mtoon.shading_toony_factor, mtoon.gi_equalization_factor), (0.0, 0.9, 0.9));
/// assert_eq!(mtoon.shade_color_factor, [0.0; 3]);
/// assert_eq!(mtoon.parametric_rim_fresnel_power_factor, 5.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct MtoonDescription {
	/// 확장의 판. ("1.0", VRM 0.x 의 재질이면 "0.x")
	pub spec_version: String,
	/// 바탕색. (glTF 재질의 baseColorFactor 의 RGB)
	pub base_color_factor: [f64; 3],
	/// 비치는 재질이 깊이를 쓸지.
	pub transparent_with_z_write: bool,
	/// 비치는 재질끼리의 그리기 차례 옮김.
	pub render_queue_offset_number: i32,
	/// 그늘 색.
	pub shade_color_factor: [f64; 3],
	/// 그늘 경계 옮김. (dot(N, L) 의 단위)
	pub shading_shift_factor: f64,
	/// 그늘 자리 텍스처의 배.
	pub shading_shift_texture_scale: f64,
	/// 그늘 경계의 또렷함. (1 이면 딱 갈리고 0 이면 램버트처럼 부드럽다)
	pub shading_toony_factor: f64,
	/// 바탕빛을 고르게 하는 몫. (1 이면 방향을 가리지 않는다)
	pub gi_equalization_factor: f64,
	/// 빛남 색. (glTF 재질의 emissiveFactor)
	pub emissive_factor: [f64; 3],
	/// 빛남 색에 곱할 세기. (KHR_materials_emissive_strength, 없으면 1)
	pub emissive_strength: f64,
	/// 노멀 텍스처의 세기.
	pub normal_texture_scale: f64,
	/// 매트캡 색.
	pub matcap_factor: [f64; 3],
	/// 매트캡.
	pub matcap_texture: Option<MtoonTexture>,
	/// 림 색.
	pub parametric_rim_color_factor: [f64; 3],
	/// 림의 거듭제곱.
	pub parametric_rim_fresnel_power_factor: f64,
	/// 림을 안쪽까지 올리는 값.
	pub parametric_rim_lift_factor: f64,
	/// 림이 빛의 색을 받는 몫.
	pub rim_lighting_mix_factor: f64,
	/// 매트캡이 빛의 색을 받는 몫. (1.0 은 rim_lighting_mix_factor 와 같고, 0.x 는 0)
	pub matcap_lighting_mix_factor: f64,
	/// 매트캡에도 림 곱 텍스처를 곱할지. (1.0 은 true, 0.x 는 false)
	pub is_matcap_rim_multiplied: bool,
	/// 바깥선 굵기의 단위.
	pub outline_width_mode: MtoonOutlineWidthMode,
	/// 바깥선 굵기.
	pub outline_width_factor: f64,
	/// 바깥선 굵기 텍스처의 채널. (1.0 은 G 인 1, 0.x 는 R 인 0)
	pub outline_width_channel: usize,
	/// 화면 비율 바깥선이 더 굵어지지 않는 거리. (0.x 의 _OutlineScaledMaxDistance, 1.0 은 None)
	pub outline_scaled_max_distance: Option<f64>,
	/// 바깥선 색.
	pub outline_color_factor: [f64; 3],
	/// 바깥선이 바탕의 빛 받은 색을 받는 몫.
	pub outline_lighting_mix_factor: f64,
	/// 1 초에 흐르는 U.
	pub uv_animation_scroll_x_speed_factor: f64,
	/// 1 초에 흐르는 V.
	pub uv_animation_scroll_y_speed_factor: f64,
	/// 1 초에 도는 각. (라디안)
	pub uv_animation_rotation_speed_factor: f64,
	/// 움직임 마스크 텍스처의 채널. (1.0 은 B 인 2, 0.x 는 R 인 0)
	pub uv_animation_mask_channel: usize,
	/// 빛의 색을 회색으로 줄이는 몫. (0.x 의 _LightColorAttenuation, 1.0 은 0)
	pub light_color_attenuation_factor: f64,
	/// 바탕 텍스처.
	pub base_color_texture: Option<MtoonTexture>,
	/// 그늘 텍스처.
	pub shade_multiply_texture: Option<MtoonTexture>,
	/// 빛남 텍스처.
	pub emissive_texture: Option<MtoonTexture>,
	/// 노멀 텍스처.
	pub normal_texture: Option<MtoonTexture>,
	/// 그늘 자리 텍스처. (R)
	pub shading_shift_texture: Option<MtoonTexture>,
	/// 림 곱 텍스처.
	pub rim_multiply_texture: Option<MtoonTexture>,
	/// 바깥선 굵기 텍스처. (채널은 outline_width_channel)
	pub outline_width_multiply_texture: Option<MtoonTexture>,
	/// 움직임 마스크 텍스처. (채널은 uv_animation_mask_channel, 움직이지 않는 재질이면 None)
	pub uv_animation_mask_texture: Option<MtoonTexture>,
	/// 꼭짓점 UV 에 구운 옮김을 정한 glTF 의 텍스처 정보. ({ index, texCoord, extensions }, 텍스처가 없으면 Null)
	pub uv_texture_info: Value,
	/// 구운 옮김까지 거친 1 초의 UV 흐름. (MtoonMaterialSet::update 가 읽는다)
	pub uv_scroll_speed: [f64; 2],
	/// 돌림의 중심과 축. (돌거나 움직임 마스크가 있는 재질만 Some, MtoonMaterialSet 이 읽는다)
	pub uv_motion: Option<MtoonUvMotion>,
	/// 옮기지 못한 칸의 이름. (명세의 이름 그대로)
	pub unsupported_list: Vec<String>,
}

impl Default for MtoonDescription {
	//==============================================================================
	/// 기본값. (명세의 기본값, 텍스처 없음)
	//==============================================================================
	fn default() -> Self {
		MtoonDescription {
			spec_version: String::from("1.0"),
			base_color_factor: [1.0; 3],
			transparent_with_z_write: false,
			render_queue_offset_number: 0,
			shade_color_factor: [0.0; 3],
			shading_shift_factor: 0.0,
			shading_shift_texture_scale: 1.0,
			shading_toony_factor: 0.9,
			gi_equalization_factor: 0.9,
			emissive_factor: [0.0; 3],
			emissive_strength: 1.0,
			normal_texture_scale: 1.0,
			matcap_factor: [1.0; 3],
			matcap_texture: None,
			parametric_rim_color_factor: [0.0; 3],
			parametric_rim_fresnel_power_factor: 5.0,
			parametric_rim_lift_factor: 0.0,
			rim_lighting_mix_factor: 1.0,
			matcap_lighting_mix_factor: 1.0,
			is_matcap_rim_multiplied: true,
			outline_width_mode: MtoonOutlineWidthMode::None,
			outline_width_factor: 0.0,
			outline_width_channel: GREEN_CHANNEL,
			outline_scaled_max_distance: None,
			outline_color_factor: [0.0; 3],
			outline_lighting_mix_factor: 1.0,
			uv_animation_scroll_x_speed_factor: 0.0,
			uv_animation_scroll_y_speed_factor: 0.0,
			uv_animation_rotation_speed_factor: 0.0,
			uv_animation_mask_channel: BLUE_CHANNEL,
			light_color_attenuation_factor: 0.0,
			base_color_texture: None,
			shade_multiply_texture: None,
			emissive_texture: None,
			normal_texture: None,
			shading_shift_texture: None,
			rim_multiply_texture: None,
			outline_width_multiply_texture: None,
			uv_animation_mask_texture: None,
			uv_texture_info: Value::Null,
			uv_scroll_speed: [0.0; 2],
			uv_motion: None,
			unsupported_list: Vec::new(),
		}
	}
}

//==============================================================================
/// MToon 을 따라 읽은 재질 범위 하나의 그리기 꼴. (텍스처와 빛 묶음을 뺀 것, 원본 재질 범위의 drawOptions)
/// - glTF 재질의 면과 알파는 surface_options 에, MToon 이 더한 것은 나머지 칸에 담는다. MToon 이 아닌 재질은 나머지 칸이 기본값이다.
/// - 판이 오르면 칸이 늘 수 있다. 직접 지을 때는 ..MtoonRangeDrawOptions::default() 로 나머지를 채운다.
///
/// # 예제
/// 껍데기의 자리만 그리는 꼴로 짓기
/// ```rust
/// use vanilla::{MtoonRangeDrawOptions, ToonRangeDrawOptions};
///
/// let surface_options = ToonRangeDrawOptions { index_start: 6, index_count: 12, has_outline: true, ..ToonRangeDrawOptions::default() };
/// let mut range_options = MtoonRangeDrawOptions::default();
/// range_options.surface_options = surface_options;
/// range_options.outline_index_start = 30;
/// range_options.outline_index_count = 60;
/// let draw_options = range_options.read_draw_options();
/// assert_eq!((draw_options.index_start, draw_options.outline_index_start, draw_options.outline_index_count), (6, 30, 60));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MtoonRangeDrawOptions {
	/// glTF 재질의 면과 알파. (has_outline 은 제 껍데기가 있는 MToon 만 true)
	pub surface_options: ToonRangeDrawOptions,
	/// 그늘 경계 옮김. (빛을 받는 몫에 더한다, shadingShiftFactor 의 반, 기본 0)
	pub shade_offset: f64,
	/// 마스크 텍스처 A 로 그늘 경계를 옮기는 세기. (shadingShiftTexture, 기본 0)
	pub shade_grade_strength: f64,
	/// 그늘 색 텍스처를 섞는 방식. (그늘 그림을 옮긴 MToon 은 Replace, 기본 Multiply)
	pub shade_color_blend: ToonShadeColorBlend,
	/// 빛남 색. (sRGB, emissiveFactor, 기본 0)
	pub emissive_color: [f64; 3],
	/// 빛남의 세기. (KHR_materials_emissive_strength, 기본 1)
	pub emissive_intensity: f64,
	/// 노멀 텍스처의 세기. (기본 1)
	pub normal_scale: f64,
	/// 매트캡을 섞는 방식. (매트캡이 있는 MToon 은 Add, 기본 Multiply)
	pub matcap_blend: ToonMatcapBlend,
	/// 깊이를 쓸지. (None 이면 섞는 방식을 따른다, 깊이를 쓰는 비치는 MToon 은 true)
	pub depth_write: Option<bool>,
	/// 그리기 차례. (음수면 섞는 방식을 따른다, 비치는 MToon 은 renderQueueOffsetNumber 를 더한 값)
	pub render_queue: i32,
	/// 껍데기 바깥선 색. (sRGB 와 알파, None 이면 렌더러의 색)
	pub outline_color: Option<[f64; 4]>,
	/// 몸의 바탕색을 선 색에 섞는 몫. (outlineLightingMixFactor, 기본 0)
	pub outline_base_color_blend: f64,
	/// 바탕색을 섞는 방식. (기본 Multiply)
	pub outline_base_color_mode: ToonOutlineBaseColorMode,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 첫 자리.
	pub outline_index_start: usize,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 수. (0 이면 끝까지)
	pub outline_index_count: usize,
}

impl Default for MtoonRangeDrawOptions {
	//==============================================================================
	/// 기본값. (ToonDrawOptions 의 기본값과 같은 칸들)
	//==============================================================================
	fn default() -> Self {
		MtoonRangeDrawOptions {
			surface_options: ToonRangeDrawOptions::default(),
			shade_offset: 0.0,
			shade_grade_strength: 0.0,
			shade_color_blend: ToonShadeColorBlend::Multiply,
			emissive_color: [0.0; 3],
			emissive_intensity: 1.0,
			normal_scale: 1.0,
			matcap_blend: ToonMatcapBlend::Multiply,
			depth_write: None,
			render_queue: -1,
			outline_color: None,
			outline_base_color_blend: 0.0,
			outline_base_color_mode: ToonOutlineBaseColorMode::Multiply,
			outline_index_start: 0,
			outline_index_count: 0,
		}
	}
}

impl MtoonRangeDrawOptions {
	//==============================================================================
	/// 이 꼴의 ToonDrawOptions. (텍스처와 빛 묶음은 비어 있다, 그것까지 채운 것은 MtoonMaterialSet::get_draw_options_list)
	///
	/// # 돌려줌
	/// 이 칸들을 옮기고 나머지는 기본값인 그리기 꼴.
	//==============================================================================
	pub fn read_draw_options(&self) -> ToonDrawOptions<'static> {
		ToonDrawOptions {
			shade_offset: self.shade_offset,
			shade_grade_strength: self.shade_grade_strength,
			shade_color_blend: self.shade_color_blend,
			emissive_color: self.emissive_color,
			emissive_intensity: self.emissive_intensity,
			normal_scale: self.normal_scale,
			matcap_blend: self.matcap_blend,
			depth_write: self.depth_write,
			render_queue: self.render_queue,
			outline_color: self.outline_color,
			outline_base_color_blend: self.outline_base_color_blend,
			outline_base_color_mode: self.outline_base_color_mode,
			outline_index_start: self.outline_index_start,
			outline_index_count: self.outline_index_count,
			..self.surface_options.read_draw_options()
		}
	}
}

//==============================================================================
/// MToon 을 따라 읽은 재질 범위 하나. (read_glb_arrays_with_mtoon, MtoonMaterialSet::load 에 넘긴다)
///
/// # 예제
/// 툰 재질의 범위만 고르기
/// ```rust
/// use vanilla::{MtoonDescription, MtoonMaterialRange};
///
/// let mut mtoon_range = MtoonMaterialRange::default();
/// mtoon_range.mtoon = Some(MtoonDescription::default());
/// let range_list = [MtoonMaterialRange::default(), mtoon_range];
/// assert_eq!(range_list.iter().filter(|range| range.mtoon.is_some()).count(), 1);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct MtoonMaterialRange {
	/// 몸의 번호 자리와 glTF 재질. (배열의 material_ranges 의 것과 같다)
	pub material_range: ToonMaterialRange,
	/// 이 범위를 그릴 꼴. (텍스처와 빛 묶음을 뺀 것)
	pub draw_options: MtoonRangeDrawOptions,
	/// MToon 서술. (MToon 이 아닌 재질이면 None)
	pub mtoon: Option<MtoonDescription>,
}

//==============================================================================
/// MToon 을 따라 읽은 꼭짓점 배열. (read_glb_arrays_with_mtoon 이 돌려준다)
///
/// # 예제
/// 메시와 재질 묶음 짓기
/// ```rust,no_run
/// use vanilla::{read_glb_arrays_with_mtoon, GlContext, MtoonMaterialSet, ToonMesh, ToonRenderer};
///
/// fn load_model(gl: &GlContext, renderer: &ToonRenderer, bytes: &[u8]) -> Result<(ToonMesh, MtoonMaterialSet), String> {
/// 	let mesh_arrays = read_glb_arrays_with_mtoon(bytes, None, Some(renderer.get_color_space()), None)?;
/// 	let mesh = renderer.create_mesh(gl, &mesh_arrays.arrays).ok_or("mesh failed")?;
/// 	Ok((mesh, MtoonMaterialSet::load(gl, renderer, bytes, &mesh_arrays.material_ranges)?))
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct MtoonMeshArrays {
	/// 꼭짓점 배열. (ToonRenderer::create_mesh 에 넘긴다)
	pub arrays: ToonMeshArrays,
	/// 재질 범위. (arrays 의 material_ranges 와 같은 차례)
	pub material_ranges: Vec<MtoonMaterialRange>,
}

impl MtoonMeshArrays {
	//==============================================================================
	/// 읽은 배열 여럿을 옮겨 하나로 잇기. (MeshBuilder::combine 과 같고 재질 범위의 껍데기 자리도 옮긴다)
	///
	/// # 인자
	/// - `piece_list`: 이을 조각마다의 배열과 옮김.
	///
	/// # 돌려줌
	/// 이은 배열과 재질 범위. (뼈대와 모프 타깃은 잇지 않는다)
	///
	/// # 예제
	/// ```rust
	/// use vanilla::MtoonMeshArrays;
	///
	/// let piece = MtoonMeshArrays::default();
	/// let combined = MtoonMeshArrays::combine(&[(&piece, [0.0; 3]), (&piece, [2.0, 0.0, 0.0])]);
	/// assert!(combined.material_ranges.is_empty());
	/// ```
	//==============================================================================
	pub fn combine(piece_list: &[(&MtoonMeshArrays, [f64; 3])]) -> MtoonMeshArrays {
		let mesh_piece_list: Vec<ToonMeshPiece> = piece_list.iter().map(|(piece, offset)| ToonMeshPiece { arrays: &piece.arrays, offset: *offset }).collect();
		let arrays = MeshBuilder::combine(&mesh_piece_list);
		let mut material_ranges = Vec::new();
		let mut index_offset = 0;
		let mut outline_index_offset = 0;
		for (piece, _) in piece_list {
			for range in piece.material_ranges.iter() {
				let mut range = range.clone();
				range.material_range.index_start += index_offset;
				range.draw_options.surface_options.index_start += index_offset;
				range.material_range.draw_options = range.material_range.draw_options.map(|draw_options| ToonRangeDrawOptions { index_start: range.material_range.index_start, ..draw_options });
				if range.draw_options.outline_index_count > 0 {
					range.draw_options.outline_index_start += outline_index_offset;
				}
				material_ranges.push(range);
			}
			index_offset += piece.arrays.index_data.len();
			outline_index_offset += piece.arrays.outline_index_data.len();
		}
		MtoonMeshArrays { arrays, material_ranges }
	}
}

//==============================================================================
/// MToon 을 따라 읽은 부품 하나. (read_glb_node_arrays_with_mtoon 이 노드 이름마다 돌려준다)
///
/// # 예제
/// 부품의 메시와 재질 묶음 짓기
/// ```rust,no_run
/// use vanilla::{GlContext, MtoonMaterialSet, MtoonPartArrays, ToonMesh, ToonRenderer};
///
/// fn load_part(gl: &GlContext, renderer: &ToonRenderer, bytes: &[u8], part: &MtoonPartArrays) -> Result<(ToonMesh, MtoonMaterialSet), String> {
/// 	let mesh = renderer.create_mesh(gl, &part.part_arrays.arrays).ok_or("mesh failed")?;
/// 	Ok((mesh, MtoonMaterialSet::load(gl, renderer, bytes, &part.material_ranges)?))
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MtoonPartArrays {
	/// 부품의 배열과 extras, 불투명도.
	pub part_arrays: ToonPartArrays,
	/// 부품의 재질 범위. (배열의 material_ranges 와 같은 차례)
	pub material_ranges: Vec<MtoonMaterialRange>,
}

//==============================================================================
/// 그늘 색을 옮길 길. (resolve_mtoon_shade 의 결과, 선형 색)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MtoonShade {
	/// 램프의 바닥 칸.
	pub(crate) ramp_color: [f64; 3],
	/// 그늘 색 텍스처를 쓸지.
	pub(crate) is_texture_used: bool,
	/// 그늘 색 텍스처에 곱할 색.
	pub(crate) texture_factor: [f64; 3],
}

//==============================================================================
/// RGBA 그림. (원본 { width, height, data })
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MtoonPixels {
	/// 너비.
	pub(crate) width: u32,
	/// 높이.
	pub(crate) height: u32,
	/// RGBA 바이트.
	pub(crate) data: Vec<u8>,
}

//==============================================================================
/// 텍스처 정보의 UV 옮김. (KHR_texture_transform, 없으면 단위)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
struct TextureTransform {
	tex_coord: f64,
	offset: [f64; 2],
	rotation: f64,
	scale: [f64; 2],
}

//==============================================================================
/// 수 읽기. (수가 아니면 기본값)
//==============================================================================
fn read_number(value: &Value, default_value: f64) -> f64 {
	value.as_f64().filter(|number| number.is_finite()).unwrap_or(default_value)
}

//==============================================================================
/// 수 여럿 읽기. (배열이 아니면 기본값, 남는 것은 버린다)
//==============================================================================
fn read_values<const COUNT: usize>(value: &Value, default_values: [f64; COUNT]) -> [f64; COUNT] {
	std::array::from_fn(|value_index| read_number(&value[value_index], default_values[value_index]))
}

//==============================================================================
/// 색에 0 이 아닌 성분이 있는지.
//==============================================================================
pub(crate) fn is_color_given(color: [f64; 3]) -> bool {
	color.iter().any(|value| *value > 0.0)
}

//==============================================================================
/// 선형 색 성분 하나를 sRGB 로. (감마 색 공간은 pow 1 / 2.2, 선형 색 공간은 sRGB 표준 곡선, 셰이더가 푸는 곡선의 역)
//==============================================================================
fn encode_color_value(value: f64, color_space: ColorSpace) -> f64 {
	let positive_value = value.max(0.0);
	if color_space == ColorSpace::Linear {
		return if positive_value <= 0.0031308 { positive_value * 12.92 } else { 1.055 * positive_value.powf(1.0 / 2.4) - 0.055 };
	}
	positive_value.powf(1.0 / 2.2)
}

//==============================================================================
/// sRGB 색 성분 하나를 선형으로. (encode_color_value 의 역)
//==============================================================================
fn decode_color_value(value: f64, color_space: ColorSpace) -> f64 {
	if color_space == ColorSpace::Linear {
		return if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
	}
	value.powf(2.2)
}

//==============================================================================
/// 선형 색 셋을 그리기 꼴의 sRGB 로.
//==============================================================================
pub(crate) fn encode_mtoon_color(color: [f64; 3], color_space: ColorSpace) -> [f64; 3] {
	color.map(|value| encode_color_value(value, color_space))
}

//==============================================================================
/// 텍스처 정보의 UV 옮김 읽기. (KHR_texture_transform 이 없으면 단위)
//==============================================================================
fn read_texture_transform(texture_info: &Value) -> TextureTransform {
	let transform = &texture_info["extensions"][TEXTURE_TRANSFORM_EXTENSION_NAME];
	TextureTransform {
		tex_coord: read_number(&transform["texCoord"], read_number(&texture_info["texCoord"], 0.0)),
		offset: read_values(&transform["offset"], [0.0; 2]),
		rotation: read_number(&transform["rotation"], 0.0),
		scale: read_values(&transform["scale"], [1.0; 2]),
	}
}

//==============================================================================
/// 텍스처 정보를 그림 차례와 샘플러로 풀기. (그림이 없으면 None)
//==============================================================================
fn read_texture(json: &Value, texture_info: &Value) -> Option<MtoonTexture> {
	let texture = &json["textures"][texture_info["index"].as_u64()? as usize];
	let image_index = texture["source"].as_u64()? as usize;
	let sampler = texture["sampler"].as_u64().map_or(&Value::Null, |sampler_index| &json["samplers"][sampler_index as usize]);
	Some(MtoonTexture { image_index, is_repeated: sampler["wrapS"].as_u64() != Some(CLAMP_TO_EDGE), is_filtered: sampler["magFilter"].as_u64() != Some(NEAREST) })
}

//==============================================================================
/// 객체로 베끼기. (객체가 아니면 빈 객체)
//==============================================================================
fn read_object(value: &Value) -> Map<String, Value> {
	value.as_object().cloned().unwrap_or_default()
}

//==============================================================================
/// VRM 0.x 의 바탕 텍스처 정보. (모든 텍스처가 이 옮김을 같이 쓴다, 없으면 Null)
/// - 옮김은 vectorProperties._MainTex 의 [옮김 U, 옮김 V, 배 U, 배 V] 다. 0.x 의 V 는 위로 자라 glTF 의 옮김 V 는 1 - 옮김 V - 배 V 다.
/// - 서술에 바탕 텍스처가 없으면 glTF 재질의 것이다.
//==============================================================================
fn read_legacy_base_color_texture(textures: &Value, vectors: &Value, gltf_texture_info: &Value) -> Value {
	let Some(texture_index) = textures["_MainTex"].as_u64() else {
		return gltf_texture_info.clone();
	};
	if !vectors["_MainTex"].is_array() {
		return if gltf_texture_info["index"].as_u64() == Some(texture_index) { gltf_texture_info.clone() } else { json!({ "index": texture_index }) };
	}
	let [offset_u, offset_v, scale_u, scale_v] = read_values(&vectors["_MainTex"], [0.0, 0.0, 1.0, 1.0]);
	json!({ "index": texture_index, "extensions": { TEXTURE_TRANSFORM_EXTENSION_NAME: { "offset": [offset_u, 1.0 - offset_v - scale_v], "scale": [scale_u, scale_v] } } })
}

//==============================================================================
/// VRM 0.x 의 재질 서술 하나를 1.0 꼴의 glTF 재질로.
/// - 서술의 칸이 glTF 재질의 칸을 덮는다. (0.x 의 glTF 재질은 MToon 을 모르는 읽기가 쓰는 어림값이다) 서술에 없으면 glTF 재질의 칸, 그것도 없으면 0.x 셰이더의 기본값이다.
/// - 서술의 색은 sRGB, 빛남은 선형이다. 텍스처의 UV 옮김은 모든 텍스처가 바탕 텍스처의 것을 같이 쓴다.
/// - 그늘 텍스처가 없으면 바탕 텍스처를 쓴다. (UniVRM 의 옮기기와 같다, 0.x 셰이더는 색을 바탕색으로 막아 그늘에서도 바탕 그림이 보인다)
/// - 1.0 에 없거나 뜻이 다른 칸은 확장 안의 제 이름 칸으로 넘긴다. (read_mtoon_description 의 설명)
//==============================================================================
fn convert_legacy_material(material: &Value, properties: &Value, render_queue_offset: i32) -> Value {
	let numbers = &properties["floatProperties"];
	let vectors = &properties["vectorProperties"];
	let textures = &properties["textureProperties"];
	let base_color_texture = read_legacy_base_color_texture(textures, vectors, &material["pbrMetallicRoughness"]["baseColorTexture"]);
	let read_texture_info = |name: &str| -> Value {
		let Some(texture_index) = textures[name].as_u64() else {
			return Value::Null;
		};
		let mut texture_info = read_object(&base_color_texture);
		texture_info.insert(String::from("index"), json!(texture_index));
		Value::Object(texture_info)
	};
	let read_linear_color = |name: &str, default_value: [f64; 3]| -> [f64; 3] {
		read_values(&vectors[name], default_value).map(|value| decode_color_value(value, ColorSpace::Linear))
	};
	let mut converted_material = read_object(material);
	let mut pbr_metallic_roughness = read_object(&material["pbrMetallicRoughness"]);
	if vectors["_Color"].is_array() {
		let color = read_linear_color("_Color", [1.0; 3]);
		pbr_metallic_roughness.insert(String::from("baseColorFactor"), json!([color[0], color[1], color[2], read_number(&vectors["_Color"][3], 1.0)]));
	}
	if !base_color_texture.is_null() {
		pbr_metallic_roughness.insert(String::from("baseColorTexture"), base_color_texture.clone());
	}
	converted_material.insert(String::from("pbrMetallicRoughness"), Value::Object(pbr_metallic_roughness));
	if vectors["_EmissionColor"].is_array() {
		converted_material.insert(String::from("emissiveFactor"), json!(read_values(&vectors["_EmissionColor"], [0.0; 3])));
	}
	if textures["_EmissionMap"].is_u64() {
		converted_material.insert(String::from("emissiveTexture"), read_texture_info("_EmissionMap"));
	}
	if textures["_BumpMap"].is_u64() {
		let mut normal_texture = read_texture_info("_BumpMap");
		normal_texture["scale"] = json!(read_number(&numbers["_BumpScale"], 1.0));
		converted_material.insert(String::from("normalTexture"), normal_texture);
	}
	// 면. (0 양면, 1 앞면 지움, 2 뒷면 지움, 앞면 지움은 glTF 에 없어 양면이다)
	if let Some(cull_mode) = numbers["_CullMode"].as_f64() {
		converted_material.insert(String::from("doubleSided"), json!(cull_mode != 2.0));
	}
	if let Some(cutoff) = numbers["_Cutoff"].as_f64() {
		converted_material.insert(String::from("alphaCutoff"), json!(cutoff));
	}
	// 섞기. (0 불투명, 1 알파 시험, 2 비침, 3 깊이를 쓰는 비침)
	let blend_mode = numbers["_BlendMode"].as_f64();
	for (alpha_mode_index, alpha_mode) in ["OPAQUE", "MASK", "BLEND", "BLEND"].iter().enumerate() {
		if blend_mode == Some(alpha_mode_index as f64) {
			converted_material.insert(String::from("alphaMode"), json!(alpha_mode));
		}
	}
	let shade_shift = read_number(&numbers["_ShadeShift"], 0.0);
	let shade_toony = read_number(&numbers["_ShadeToony"], 0.9).clamp(0.0, 1.0);
	// 띠의 두 끝(dot(N, L))을 1.0 의 -1 + toony - shift 와 1 - toony - shift 로 놓고 푼 것이다.
	let ramp_start = shade_shift;
	let ramp_end = 1.0 + (shade_shift - 1.0) * shade_toony;
	let outline_width_mode = read_number(&numbers["_OutlineWidthMode"], 0.0);
	let is_screen_outlined = outline_width_mode == 2.0;
	let outline_width_mode_name = if is_screen_outlined { "screenCoordinates" } else if outline_width_mode == 1.0 { "worldCoordinates" } else { "none" };
	let outline_width_scale = if is_screen_outlined { LEGACY_SCREEN_OUTLINE_WIDTH_SCALE } else { LEGACY_OUTLINE_WIDTH_SCALE };
	let shade_texture = read_texture_info("_ShadeTexture");
	let unsupported_list: Vec<&str> = ["_ShadingGradeTexture", "_ReceiveShadowTexture"].into_iter().filter(|name| textures[*name].is_u64()).collect();
	let extension = json!({
		"specVersion": LEGACY_SPEC_VERSION,
		"transparentWithZWrite": blend_mode == Some(LEGACY_WRITTEN_TRANSPARENT_BLEND_MODE),
		"renderQueueOffsetNumber": render_queue_offset,
		"shadeColorFactor": read_linear_color("_ShadeColor", LEGACY_SHADE_COLOR),
		"shadeMultiplyTexture": if shade_texture.is_null() { base_color_texture.clone() } else { shade_texture },
		"shadingShiftFactor": (-(ramp_start + ramp_end) / 2.0).clamp(-1.0, 1.0),
		"shadingToonyFactor": (1.0 - (ramp_end - ramp_start) / 2.0).clamp(0.0, 1.0),
		"giEqualizationFactor": 1.0 - read_number(&numbers["_IndirectLightIntensity"], 0.1).clamp(0.0, 1.0),
		"matcapTexture": read_texture_info("_SphereAdd"),
		// 0.x 의 매트캡은 빛과 _RimTexture 를 받지 않고 그대로 더해진다.
		"matcapLightingMixFactor": 0.0,
		"isMatcapRimMultiplied": false,
		"parametricRimColorFactor": read_linear_color("_RimColor", [0.0; 3]),
		"rimMultiplyTexture": read_texture_info("_RimTexture"),
		"rimLightingMixFactor": read_number(&numbers["_RimLightingMix"], 0.0),
		"parametricRimFresnelPowerFactor": read_number(&numbers["_RimFresnelPower"], 1.0),
		"parametricRimLiftFactor": numbers["_RimLift"],
		"outlineWidthMode": outline_width_mode_name,
		"outlineWidthFactor": read_number(&numbers["_OutlineWidth"], 0.5) * outline_width_scale,
		"outlineWidthMultiplyTexture": read_texture_info("_OutlineWidthTexture"),
		"outlineWidthChannel": RED_CHANNEL,
		"outlineScaledMaxDistance": if is_screen_outlined { json!(read_number(&numbers["_OutlineScaledMaxDistance"], 1.0)) } else { Value::Null },
		"outlineColorFactor": read_linear_color("_OutlineColor", [0.0; 3]),
		"outlineLightingMixFactor": if numbers["_OutlineColorMode"].as_f64() == Some(1.0) { read_number(&numbers["_OutlineLightingMix"], 1.0) } else { 0.0 },
		"uvAnimationMaskTexture": read_texture_info("_UvAnimMaskTexture"),
		"uvAnimationScrollXSpeedFactor": numbers["_UvAnimScrollX"],
		// 0.x 의 V 는 위로 자란다.
		"uvAnimationScrollYSpeedFactor": -read_number(&numbers["_UvAnimScrollY"], 0.0),
		// 0.x 는 1 초의 바퀴 수다.
		"uvAnimationRotationSpeedFactor": read_number(&numbers["_UvAnimRotation"], 0.0) * PI * 2.0,
		"lightColorAttenuationFactor": numbers["_LightColorAttenuation"],
		"unsupportedList": unsupported_list
	});
	let mut extensions = read_object(&material["extensions"]);
	extensions.insert(String::from(MTOON_EXTENSION_NAME), extension);
	if vectors["_EmissionColor"].is_array() {
		extensions.remove(EMISSIVE_STRENGTH_EXTENSION_NAME); // 0.x 의 빛남 색에는 세기가 이미 들어 있다.
	}
	converted_material.insert(String::from("extensions"), Value::Object(extensions));
	Value::Object(converted_material)
}

//==============================================================================
/// VRM 0.x 의 재질 서술이 MToon 인지.
//==============================================================================
fn is_legacy_mtoon(properties: &Value) -> bool {
	properties["shader"].as_str() == Some(LEGACY_MTOON_SHADER_NAME)
}

//==============================================================================
/// VRM 0.x 의 renderQueue 를 1.0 의 renderQueueOffsetNumber 로. (UniVRM 의 옮기기와 같다, MToon 이 아니거나 비치지 않으면 0)
/// - 파일 안의 MToon 이 쓴 값을 차례로 늘어놓은 자리다. 비침은 가장 뒤의 것이 0 이고 앞으로 하나씩 줄고, 깊이를 쓰는 비침은 가장 앞의 것이 0 이고 뒤로 하나씩 는다.
///   값의 차이를 그대로 쓰면 아홉 칸을 넘는 것끼리 차례를 잃는다.
//==============================================================================
fn read_legacy_render_queue_offsets(properties_list: &[Value]) -> Vec<i32> {
	let read_blend_mode = |properties: &Value| -> f64 {
		if is_legacy_mtoon(properties) { read_number(&properties["floatProperties"]["_BlendMode"], 0.0) } else { 0.0 }
	};
	let read_queue = |properties: &Value, default_queue: i32| -> f64 { read_number(&properties["renderQueue"], default_queue as f64) };
	let read_queues = |blend_mode: f64, default_queue: i32| -> Vec<f64> {
		let mut queues: Vec<f64> = properties_list.iter().filter(|properties| read_blend_mode(properties) == blend_mode).map(|properties| read_queue(properties, default_queue)).collect();
		queues.sort_by(f64::total_cmp);
		queues.dedup();
		queues
	};
	let read_position = |queues: &[f64], queue: f64| -> i32 { queues.iter().position(|value| *value == queue).unwrap_or(0) as i32 };
	let transparent_queues = read_queues(LEGACY_TRANSPARENT_BLEND_MODE, TRANSPARENT_QUEUE);
	let written_transparent_queues = read_queues(LEGACY_WRITTEN_TRANSPARENT_BLEND_MODE, WRITTEN_TRANSPARENT_QUEUE);
	properties_list.iter().map(|properties| {
		let blend_mode = read_blend_mode(properties);
		if blend_mode == LEGACY_TRANSPARENT_BLEND_MODE {
			return read_position(&transparent_queues, read_queue(properties, TRANSPARENT_QUEUE)) - (transparent_queues.len() as i32 - 1);
		}
		if blend_mode == LEGACY_WRITTEN_TRANSPARENT_BLEND_MODE {
			return read_position(&written_transparent_queues, read_queue(properties, WRITTEN_TRANSPARENT_QUEUE));
		}
		0
	}).collect()
}

//==============================================================================
/// GLB 의 재질 목록에서 VRM 0.x 의 MToon 을 1.0 꼴로 바꾼 목록. (1.0 확장이 있는 재질과 MToon 이 아닌 재질은 그대로, 같은 차례)
//==============================================================================
pub(crate) fn read_mtoon_materials(json: &Value) -> Vec<Value> {
	let materials = json["materials"].as_array().map(Vec::as_slice).unwrap_or(&[]);
	let properties_list = json["extensions"]["VRM"]["materialProperties"].as_array().map(Vec::as_slice).unwrap_or(&[]);
	let render_queue_offsets = read_legacy_render_queue_offsets(properties_list);
	materials.iter().enumerate().map(|(material_index, material)| {
		let properties = properties_list.get(material_index).unwrap_or(&Value::Null);
		let is_converted = !material["extensions"][MTOON_EXTENSION_NAME].is_null();
		if is_converted || !is_legacy_mtoon(properties) {
			return material.clone();
		}
		convert_legacy_material(material, properties, render_queue_offsets[material_index])
	}).collect()
}

//==============================================================================
/// glTF 재질의 MToon 읽기. (확장이 없으면 None, 없는 칸은 명세의 기본값, material 은 read_mtoon_materials 를 거친 것)
/// - shadeColorFactor 의 기본값은 명세의 글(README 의 표와 shadeColorFactor 절, [0, 0, 0])과 스키마([1, 1, 1])가 다르다. 글을 따른다.
/// - 텍스처는 모두 한 UV 를 읽는다. uv_texture_info 가 그 UV 를 정하는 텍스처이고, 옮김이 다른 텍스처는 unsupported_list 에 남긴다. (매트캡은 노멀로 읽어 상관없다)
/// - VRM 0.x 에서 온 재질만 값이 다른 칸은 MtoonDescription 의 설명에 있다.
//==============================================================================
pub(crate) fn read_mtoon_description(json: &Value, material: &Value) -> Option<MtoonDescription> {
	let extension = &material["extensions"][MTOON_EXTENSION_NAME];
	if !extension.is_object() {
		return None;
	}
	let default_description = MtoonDescription::default();
	let pbr_metallic_roughness = &material["pbrMetallicRoughness"];
	let spec_version = extension["specVersion"].as_str().unwrap_or(&default_description.spec_version);
	let is_legacy = spec_version == LEGACY_SPEC_VERSION;
	let read_unit = |name: &str, default_value: f64| -> f64 { read_number(&extension[name], default_value).clamp(0.0, 1.0) };
	let rim_lighting_mix_factor = read_unit("rimLightingMixFactor", 1.0);
	let mut description = MtoonDescription {
		spec_version: String::from(spec_version),
		base_color_factor: read_values(&pbr_metallic_roughness["baseColorFactor"], default_description.base_color_factor),
		transparent_with_z_write: extension["transparentWithZWrite"].as_bool() == Some(true),
		render_queue_offset_number: (read_number(&extension["renderQueueOffsetNumber"], 0.0) + 0.5).floor() as i32,
		shade_color_factor: read_values(&extension["shadeColorFactor"], default_description.shade_color_factor),
		shading_shift_factor: read_number(&extension["shadingShiftFactor"], default_description.shading_shift_factor),
		shading_shift_texture_scale: read_number(&extension["shadingShiftTexture"]["scale"], default_description.shading_shift_texture_scale),
		shading_toony_factor: read_unit("shadingToonyFactor", default_description.shading_toony_factor),
		gi_equalization_factor: read_unit("giEqualizationFactor", default_description.gi_equalization_factor),
		emissive_factor: read_values(&material["emissiveFactor"], default_description.emissive_factor),
		emissive_strength: read_number(&material["extensions"][EMISSIVE_STRENGTH_EXTENSION_NAME]["emissiveStrength"], default_description.emissive_strength).max(0.0),
		normal_texture_scale: read_number(&material["normalTexture"]["scale"], default_description.normal_texture_scale),
		matcap_factor: read_values(&extension["matcapFactor"], default_description.matcap_factor),
		matcap_texture: read_texture(json, &extension["matcapTexture"]),
		parametric_rim_color_factor: read_values(&extension["parametricRimColorFactor"], default_description.parametric_rim_color_factor),
		parametric_rim_fresnel_power_factor: read_number(&extension["parametricRimFresnelPowerFactor"], default_description.parametric_rim_fresnel_power_factor),
		parametric_rim_lift_factor: read_number(&extension["parametricRimLiftFactor"], default_description.parametric_rim_lift_factor),
		rim_lighting_mix_factor,
		matcap_lighting_mix_factor: if is_legacy { read_unit("matcapLightingMixFactor", 0.0) } else { rim_lighting_mix_factor },
		is_matcap_rim_multiplied: !is_legacy,
		outline_width_mode: match extension["outlineWidthMode"].as_str() {
			Some("worldCoordinates") => {
				MtoonOutlineWidthMode::WorldCoordinates
			}
			Some("screenCoordinates") => {
				MtoonOutlineWidthMode::ScreenCoordinates
			}
			_ => {
				MtoonOutlineWidthMode::None
			}
		},
		outline_width_factor: read_number(&extension["outlineWidthFactor"], default_description.outline_width_factor).max(0.0),
		outline_width_channel: if is_legacy { RED_CHANNEL } else { GREEN_CHANNEL },
		outline_scaled_max_distance: if is_legacy { extension["outlineScaledMaxDistance"].as_f64() } else { None },
		outline_color_factor: read_values(&extension["outlineColorFactor"], default_description.outline_color_factor),
		outline_lighting_mix_factor: read_unit("outlineLightingMixFactor", default_description.outline_lighting_mix_factor),
		uv_animation_scroll_x_speed_factor: read_number(&extension["uvAnimationScrollXSpeedFactor"], 0.0),
		uv_animation_scroll_y_speed_factor: read_number(&extension["uvAnimationScrollYSpeedFactor"], 0.0),
		uv_animation_rotation_speed_factor: read_number(&extension["uvAnimationRotationSpeedFactor"], 0.0),
		uv_animation_mask_channel: if is_legacy { RED_CHANNEL } else { BLUE_CHANNEL },
		light_color_attenuation_factor: if is_legacy { read_unit("lightColorAttenuationFactor", 0.0) } else { 0.0 },
		unsupported_list: match extension["unsupportedList"].as_array() {
			Some(name_list) if is_legacy => {
				name_list.iter().filter_map(|name| name.as_str().map(String::from)).collect()
			}
			_ => {
				Vec::new()
			}
		},
		..default_description
	};
	let is_scrolled = description.uv_animation_scroll_x_speed_factor != 0.0 || description.uv_animation_scroll_y_speed_factor != 0.0;
	let is_rotated = description.uv_animation_rotation_speed_factor != 0.0;
	let mut uv_transform: Option<TextureTransform> = None;
	let mut read_uv_texture = |name: &str, texture_info: &Value| -> Option<MtoonTexture> {
		let texture = read_texture(json, texture_info)?;
		let transform = read_texture_transform(texture_info);
		if uv_transform.is_none() {
			description.uv_texture_info = texture_info.clone();
		}
		let shared_transform = *uv_transform.get_or_insert(transform);
		if transform.tex_coord != 0.0 {
			description.unsupported_list.push(format!("{}.texCoord", name));
		}
		else if transform != shared_transform {
			description.unsupported_list.push(format!("{}.{}", name, TEXTURE_TRANSFORM_EXTENSION_NAME));
		}
		Some(texture)
	};
	let base_color_texture = read_uv_texture("baseColorTexture", &pbr_metallic_roughness["baseColorTexture"]);
	let shade_multiply_texture = read_uv_texture("shadeMultiplyTexture", &extension["shadeMultiplyTexture"]);
	let emissive_texture = read_uv_texture("emissiveTexture", &material["emissiveTexture"]);
	let normal_texture = read_uv_texture("normalTexture", &material["normalTexture"]);
	let shading_shift_texture = read_uv_texture("shadingShiftTexture", &extension["shadingShiftTexture"]);
	let rim_multiply_texture = read_uv_texture("rimMultiplyTexture", &extension["rimMultiplyTexture"]);
	let outline_width_multiply_texture = read_uv_texture("outlineWidthMultiplyTexture", &extension["outlineWidthMultiplyTexture"]);
	// 움직이지 않는 재질은 움직임 마스크를 읽지 않는다.
	let uv_animation_mask_texture = if is_scrolled || is_rotated { read_uv_texture("uvAnimationMaskTexture", &extension["uvAnimationMaskTexture"]) } else { None };
	description.base_color_texture = base_color_texture;
	description.shade_multiply_texture = shade_multiply_texture;
	description.emissive_texture = emissive_texture;
	description.normal_texture = normal_texture;
	description.shading_shift_texture = shading_shift_texture;
	description.rim_multiply_texture = rim_multiply_texture;
	description.outline_width_multiply_texture = outline_width_multiply_texture;
	description.uv_animation_mask_texture = uv_animation_mask_texture;
	// 움직임은 KHR_texture_transform 보다 먼저 걸린다. 꼭짓점 UV 에는 그 옮김이 이미 구워져 있어 흐름에는 같은 돌림과 배를 걸고, 돌림에는 옮긴 축과 중심을 준다. (0.x 의 움직임은 옮김보다 나중이라 그대로다)
	if is_scrolled || is_rotated {
		let transform = uv_transform.filter(|_| !is_legacy).unwrap_or_else(|| read_texture_transform(&Value::Null));
		let (sine, cosine) = transform.rotation.sin_cos();
		let axes = [cosine * transform.scale[0], 0.0 - sine * transform.scale[0], sine * transform.scale[1], cosine * transform.scale[1]];
		let apply_axes = |u: f64, v: f64| -> [f64; 2] { [axes[0] * u + axes[2] * v, axes[1] * u + axes[3] * v] };
		let is_masked = description.uv_animation_mask_texture.is_some();
		description.uv_scroll_speed = apply_axes(description.uv_animation_scroll_x_speed_factor, description.uv_animation_scroll_y_speed_factor);
		if is_rotated || is_masked {
			let center = apply_axes(0.5, 0.5);
			description.uv_motion = Some(MtoonUvMotion { pivot: [center[0] + transform.offset[0], center[1] + transform.offset[1]], axes, is_scrolled_first: is_legacy });
		}
		if is_legacy && is_masked && is_scrolled && is_rotated {
			description.unsupported_list.push(String::from("uvAnimationMaskTexture"));
		}
	}
	Some(description)
}

//==============================================================================
/// 그늘 색을 옮길 길. (램프의 바닥 칸과, 그늘 색 텍스처를 쓸지와 그 텍스처에 곱할 색)
/// - 바탕과 그늘이 같은 그림(둘 다 없는 것도)이면 바닥 칸이 그늘 색 / 바탕색이다. 그늘이 바탕보다 밝으면 램프로 낼 수 없어 텍스처로 간다.
//==============================================================================
pub(crate) fn resolve_mtoon_shade(description: &MtoonDescription) -> MtoonShade {
	let base_color = description.base_color_factor;
	let shade_color = description.shade_color_factor;
	if description.base_color_texture.map(|texture| texture.image_index) == description.shade_multiply_texture.map(|texture| texture.image_index) {
		let ratio: [f64; 3] = std::array::from_fn(|channel_index| {
			if shade_color[channel_index] < COLOR_EPSILON {
				return 0.0;
			}
			if base_color[channel_index] < COLOR_EPSILON { f64::INFINITY } else { shade_color[channel_index] / base_color[channel_index] }
		});
		let luminance = ratio[0] * 0.2126 + ratio[1] * 0.7152 + ratio[2] * 0.0722;
		if luminance <= 1.0 + COLOR_EPSILON {
			let scale = if luminance > SHADE_LUMINANCE_LIMIT { SHADE_LUMINANCE_LIMIT / luminance } else { 1.0 };
			return MtoonShade { ramp_color: ratio.map(|value| value * scale), is_texture_used: false, texture_factor: [1.0; 3] };
		}
	}
	MtoonShade { ramp_color: [SHADE_LUMINANCE_LIMIT; 3], is_texture_used: true, texture_factor: shade_color.map(|value| (value / SHADE_LUMINANCE_LIMIT).clamp(0.0, 1.0)) }
}

//==============================================================================
/// MToon 을 툰 빛 반응에 걸기. (그늘 램프, 림 빛, 색마다의 빛 색 쓰기)
//==============================================================================
pub(crate) fn apply_mtoon_light_response(light_response: &mut ToonLightResponse, description: &MtoonDescription) {
	let toony = description.shading_toony_factor;
	let shade = resolve_mtoon_shade(description);
	light_response.set_shade_ramp(&[0.0, 1.0 - toony / 2.0], &[shade.ramp_color, [1.0; 3]], &[0.0, 1.0 - toony], true);
	let rim_color = description.parametric_rim_color_factor;
	let rim_power = if is_color_given(rim_color) { description.parametric_rim_fresnel_power_factor.max(MINIMUM_RIM_POWER) } else { 0.0 };
	light_response.set_rim_light(rim_color, rim_power, 1.0, 0.0);
	light_response.set_rim_lift(description.parametric_rim_lift_factor);
	let color_usage = 1.0 - description.light_color_attenuation_factor;
	light_response.set_light_color_usage_amount(ToonLightColorUsageAmount { base: color_usage, shade: color_usage, rim: description.rim_lighting_mix_factor, matcap: description.matcap_lighting_mix_factor, outline: description.outline_lighting_mix_factor, ..ToonLightColorUsageAmount::default() });
}

//==============================================================================
/// 바탕빛 고르기. (하늘색과 땅색을 둘의 평균 쪽으로 gi_equalization_factor 만큼, 명세의 uniformedGi, 재질이 제 것으로 든 사본을 고친다)
//==============================================================================
pub(crate) fn apply_mtoon_ambient_light(light_environment: &mut LightEnvironment, description: &MtoonDescription) {
	let factor = description.gi_equalization_factor;
	if factor == 0.0 {
		return;
	}
	let sky_color = light_environment.get_sky_color();
	let ground_color = light_environment.get_ground_color();
	let mix_to_uniform = |color: [f64; 3], other_color: [f64; 3]| -> [f64; 3] {
		std::array::from_fn(|channel_index| color[channel_index] + ((color[channel_index] + other_color[channel_index]) / 2.0 - color[channel_index]) * factor)
	};
	light_environment.set_light(light_environment.get_sun_direction(), light_environment.get_sun_color(), mix_to_uniform(sky_color, ground_color), mix_to_uniform(ground_color, sky_color));
}

//==============================================================================
/// MToon 의 그리기 꼴. (텍스처와 빛 묶음을 뺀 것, surface_options 는 create_surface_draw_options 의 결과, 서술이 None 이면 나머지는 기본값)
//==============================================================================
pub(crate) fn create_mtoon_draw_options(surface_options: ToonRangeDrawOptions, description: Option<&MtoonDescription>, alpha_mode: &str, color_space: ColorSpace) -> MtoonRangeDrawOptions {
	let mut draw_options = MtoonRangeDrawOptions { surface_options, ..MtoonRangeDrawOptions::default() };
	let Some(description) = description else {
		return draw_options;
	};
	draw_options.shade_offset = description.shading_shift_factor * 0.5;
	if description.shading_shift_texture.is_some() {
		draw_options.shade_grade_strength = description.shading_shift_texture_scale.abs() * 0.5;
	}
	if resolve_mtoon_shade(description).is_texture_used {
		draw_options.shade_color_blend = ToonShadeColorBlend::Replace;
	}
	if is_color_given(description.emissive_factor) {
		draw_options.emissive_color = encode_mtoon_color(description.emissive_factor, color_space);
		draw_options.emissive_intensity = description.emissive_strength;
	}
	if description.normal_texture.is_some() {
		draw_options.normal_scale = description.normal_texture_scale;
	}
	if description.matcap_texture.is_some() {
		draw_options.matcap_blend = ToonMatcapBlend::Add;
	}
	if alpha_mode == "BLEND" {
		let offset = description.render_queue_offset_number;
		if description.transparent_with_z_write {
			draw_options.depth_write = Some(true);
			draw_options.render_queue = WRITTEN_TRANSPARENT_QUEUE + offset.clamp(0, RENDER_QUEUE_OFFSET_LIMIT);
		}
		else {
			draw_options.render_queue = TRANSPARENT_QUEUE + offset.clamp(-RENDER_QUEUE_OFFSET_LIMIT, 0);
		}
	}
	if is_mtoon_outlined(description) {
		let [red, green, blue] = encode_mtoon_color(description.outline_color_factor, color_space);
		draw_options.outline_color = Some([red, green, blue, 1.0]);
		if description.outline_lighting_mix_factor > 0.0 {
			draw_options.outline_base_color_blend = description.outline_lighting_mix_factor;
			draw_options.outline_base_color_mode = ToonOutlineBaseColorMode::Multiply;
		}
	}
	draw_options
}

//==============================================================================
/// 바깥선을 그리는 MToon 인지. (굵기 꼴이 있고 굵기가 0 보다 크면 true)
//==============================================================================
pub(crate) fn is_mtoon_outlined(description: &MtoonDescription) -> bool {
	description.outline_width_mode != MtoonOutlineWidthMode::None && description.outline_width_factor > 0.0
}

//==============================================================================
/// 0 ~ 1 값을 바이트로. (원본 Math.round)
//==============================================================================
fn read_byte(value: f64) -> u8 {
	(value * 255.0 + 0.5).floor() as u8
}

//==============================================================================
/// 색 그림에 선형 색을 곱해 구운 새 그림. (알파는 그대로)
//==============================================================================
pub(crate) fn multiply_mtoon_pixels(pixels: &MtoonPixels, factor: [f64; 3], color_space: ColorSpace) -> MtoonPixels {
	let table_list: [[u8; 256]; 3] = factor.map(|channel_factor| {
		std::array::from_fn(|byte_value| {
			let linear_value = decode_color_value(byte_value as f64 / 255.0, color_space) * channel_factor;
			read_byte(encode_color_value(linear_value, color_space).clamp(0.0, 1.0))
		})
	});
	let mut data = pixels.data.clone();
	for pixel in data.chunks_exact_mut(4) {
		for (channel_index, table) in table_list.iter().enumerate() {
			pixel[channel_index] = table[pixel[channel_index] as usize];
		}
	}
	MtoonPixels { width: pixels.width, height: pixels.height, data }
}

//==============================================================================
/// 바깥선 굵기 그림과 움직임 마스크 그림을 엔진의 채널로. (MToon 1.0 은 G 와 B, 0.x 는 둘 다 R, 엔진의 outline_width_texture 와 ToonUvMotion 의 mask_texture 는 R, channel_index 의 값을 RGB 에 옮긴 새 그림)
//==============================================================================
pub(crate) fn read_mtoon_outline_width_pixels(pixels: &MtoonPixels, channel_index: usize) -> MtoonPixels {
	let data = pixels.data.chunks_exact(4).flat_map(|pixel| [pixel[channel_index], pixel[channel_index], pixel[channel_index], 255]).collect();
	MtoonPixels { width: pixels.width, height: pixels.height, data }
}

//==============================================================================
/// 그림의 채널 하나를 다른 크기의 화소 자리에서 읽기. (이중 선형, 가장자리 붙임)
//==============================================================================
fn sample_pixel_channel(pixels: &MtoonPixels, column: u32, row: u32, width: u32, height: u32, channel_index: usize) -> f64 {
	let read_position = |position: u32, size: u32, source_size: u32| -> (usize, usize, f64) {
		let last = source_size as f64 - 1.0;
		let value = ((position as f64 + 0.5) * source_size as f64 / size as f64 - 0.5).min(last).max(0.0);
		let first = value.floor();
		(first as usize, (first + 1.0).min(last) as usize, value - first)
	};
	let (left, right, column_ratio) = read_position(column, width, pixels.width);
	let (top, bottom, row_ratio) = read_position(row, height, pixels.height);
	let read_value = |pixel_column: usize, pixel_row: usize| -> f64 { pixels.data[(pixel_row * pixels.width as usize + pixel_column) * 4 + channel_index] as f64 };
	let top_value = read_value(left, top) + (read_value(right, top) - read_value(left, top)) * column_ratio;
	let bottom_value = read_value(left, bottom) + (read_value(right, bottom) - read_value(left, bottom)) * column_ratio;
	top_value + (bottom_value - top_value) * row_ratio
}

//==============================================================================
/// 림 곱 그림과 그늘 자리 그림을 마스크 텍스처 한 장으로. (둘 다 없으면 None, 크기는 둘 가운데 큰 쪽)
/// - R 은 255, G(림)와 B(매트캡, is_matcap_multiplied 가 거짓이면 255)는 림 곱 색의 선형 휘도, A 는 그늘 경계 옮김이다. (0.5 가 그대로, shadingShiftTexture 의 R 을 배의 부호 쪽으로 반만큼)
/// - shift_scale 은 부호만 쓴다. (크기는 shade_grade_strength)
//==============================================================================
pub(crate) fn pack_mtoon_mask_pixels(rim_pixels: Option<&MtoonPixels>, shift_pixels: Option<&MtoonPixels>, shift_scale: f64, color_space: ColorSpace, is_matcap_multiplied: bool) -> Option<MtoonPixels> {
	let width = rim_pixels.iter().chain(shift_pixels.iter()).map(|pixels| pixels.width).max()?;
	let height = rim_pixels.iter().chain(shift_pixels.iter()).map(|pixels| pixels.height).max()?;
	let mut data = Vec::with_capacity(width as usize * height as usize * 4);
	let shift_sign = if shift_scale < 0.0 { -1.0 } else { 1.0 };
	for row in 0..height {
		for column in 0..width {
			let rim_value = rim_pixels.map_or(255, |rim_pixels| {
				let [red, green, blue] = std::array::from_fn(|channel_index| decode_color_value(sample_pixel_channel(rim_pixels, column, row, width, height, channel_index) / 255.0, color_space));
				read_byte(red * 0.2126 + green * 0.7152 + blue * 0.0722)
			});
			let shift_value = shift_pixels.map_or(0.0, |shift_pixels| sample_pixel_channel(shift_pixels, column, row, width, height, 0) / 255.0);
			data.extend_from_slice(&[255, rim_value, if is_matcap_multiplied { rim_value } else { 255 }, read_byte(0.5 + shift_sign * shift_value * 0.5)]);
		}
	}
	Some(MtoonPixels { width, height, data })
}
