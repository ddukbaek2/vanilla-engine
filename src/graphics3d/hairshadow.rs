//==============================================================================
//! 앞머리 그림자. (vanilla.js graphics3d/hairshadow.js, DrawQueue3D::set_hair_shadow 의 속, 설정 다듬기와 화면에서 미는 거리와 머리카락 깊이 판, 게임은 그리기 줄로만 쓴다)
//! - 머리카락 실루엣을 화면에서 해가 나아가는 쪽으로 정한 픽셀만큼 밀어, 그 자리에서 머리카락이 앞에 있는 얼굴 화소에 그늘 색을 곱한다.
//! - 길은 둘이고 자리와 색의 셈이 같다. 화면 공간 길은 머리카락만 담은 깊이 판을 얼굴을 덮어 그릴 때 읽고, 메시 길은 머리카락 모형을 밀어 얼굴 화소에만 그린다. (스텐실의 맨 위 비트로 고른다)
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::core::qualitysettings::FrontHairShadowPath;
use crate::graphics3d::shadowmap::create_depth_target_with_bits;
use crate::graphics3d::GlFramebuffer;

/// 앞머리 그림자 색의 기본값. (sRGB, 가짜 그림자의 fake_shadow_color 와 같다)
const HAIR_SHADOW_DEFAULT_COLOR: [f64; 3] = [0.8, 0.7, 0.75];
/// 깊이 판 해상도 배율의 범위.
const HAIR_SHADOW_MINIMUM_RESOLUTION_SCALE: f64 = 0.25;
const HAIR_SHADOW_MAXIMUM_RESOLUTION_SCALE: f64 = 1.0;
/// 메시 길이 얼굴 화소를 적는 스텐실 비트. (그린 뒤 0 으로 비운다, 아래 일곱 비트는 게임의 것)
pub(crate) const HAIR_SHADOW_STENCIL_BIT: u8 = 128;

//==============================================================================
/// 앞머리 그림자 설정. (DrawQueue3D::set_hair_shadow, get_hair_shadow 의 값, 원본 { offset, color, strength, softness, resolutionScale, lightDirection, path })
/// - 수가 아닌 칸(NaN 이나 무한)은 기본값이다. 거리와 부드러움은 0 이상, 색과 세기는 0 ~ 1, 깊이 판 배율은 0.25 ~ 1 로 자른다.
///
/// # 예제
/// 기본값에서 미는 거리만 바꾸기
/// ```rust
/// use vanilla::HairShadowSettings;
///
/// let hair_shadow = HairShadowSettings { offset: 12.0, ..HairShadowSettings::default() };
/// assert_eq!((hair_shadow.color, hair_shadow.strength, hair_shadow.softness), ([0.8, 0.7, 0.75], 1.0, 2.0));
/// assert_eq!((hair_shadow.resolution_scale, hair_shadow.light_direction, hair_shadow.path), (1.0, None, None));
/// assert_eq!(HairShadowSettings::default().offset, 8.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairShadowSettings {
	/// 화면에서 미는 거리. (출력 픽셀, 기본 8, 후처리의 set_resolution_scale 을 따라 준다)
	pub offset: f64,
	/// 얼굴에 곱할 색. ([r, g, b] sRGB, 기본 [0.8, 0.7, 0.75])
	pub color: [f64; 3],
	/// 색을 섞는 몫. (0 ~ 1, 기본 1, 0 이면 그리지 않음)
	pub strength: f64,
	/// 화면 공간 길의 탭이 퍼지는 거리. (출력 픽셀, 기본 2, 0 이면 또렷하다)
	pub softness: f64,
	/// 머리카락 깊이 판의 해상도 배율. (0.25 ~ 1, 그리는 영역에 대한 몫, 기본 1)
	pub resolution_scale: f64,
	/// 빛이 비추는 방향. ([x, y, z] 월드, 기본 None 이면 그리는 렌더러의 해)
	pub light_direction: Option<[f64; 3]>,
	/// 그리는 길. (기본 None 이면 품질 항목 FrontHairShadowPath 를 따른다)
	pub path: Option<FrontHairShadowPath>,
}

impl Default for HairShadowSettings {
	//==============================================================================
	/// 기본 설정. (거리 8, 색 [0.8, 0.7, 0.75], 세기 1, 부드러움 2, 깊이 판 배율 1, 렌더러의 해, 품질 항목의 길)
	//==============================================================================
	fn default() -> HairShadowSettings {
		HairShadowSettings { offset: 8.0, color: HAIR_SHADOW_DEFAULT_COLOR, strength: 1.0, softness: 2.0, resolution_scale: 1.0, light_direction: None, path: None }
	}
}

//==============================================================================
/// 앞머리 그림자 설정 다듬기. (원본 readHairShadowSettings, 수가 아닌 칸은 기본값, 범위 밖은 자른다)
//==============================================================================
pub(crate) fn read_hair_shadow_settings(settings: &HairShadowSettings) -> HairShadowSettings {
	let default_settings = HairShadowSettings::default();
	let read_number = |value: f64, default_value: f64, minimum: f64, maximum: f64| if value.is_finite() { value.clamp(minimum, maximum) } else { default_value };
	let is_finite_vector = |value: &[f64; 3]| value.iter().all(|component| component.is_finite());
	HairShadowSettings {
		offset: read_number(settings.offset, default_settings.offset, 0.0, f64::MAX),
		color: if is_finite_vector(&settings.color) { settings.color.map(|component| component.clamp(0.0, 1.0)) } else { default_settings.color },
		strength: read_number(settings.strength, default_settings.strength, 0.0, 1.0),
		softness: read_number(settings.softness, default_settings.softness, 0.0, f64::MAX),
		resolution_scale: read_number(settings.resolution_scale, default_settings.resolution_scale, HAIR_SHADOW_MINIMUM_RESOLUTION_SCALE, HAIR_SHADOW_MAXIMUM_RESOLUTION_SCALE),
		light_direction: settings.light_direction.filter(is_finite_vector),
		path: settings.path,
	}
}

//==============================================================================
/// 그림자가 화면에서 밀리는 거리. (원본 readHairShadowShift, 해가 나아가는 쪽을 화면에 내린 길이 1 의 쪽 x 거리, 해가 시선과 나란하면 화면에서 쪽이 없어 0)
///
/// # 인자
/// - `view_elements`: 보기 행렬의 원소.
/// - `light_direction`: 해가 나아가는 쪽. ([x, y, z], 월드)
/// - `distance`: 거리. (픽셀)
///
/// # 돌려줌
/// [오른쪽, 위쪽] 픽셀.
//==============================================================================
pub(crate) fn read_hair_shadow_shift(view_elements: &[f64; 16], light_direction: [f64; 3], distance: f64) -> [f64; 2] {
	let view_x = view_elements[0] * light_direction[0] + view_elements[4] * light_direction[1] + view_elements[8] * light_direction[2];
	let view_y = view_elements[1] * light_direction[0] + view_elements[5] * light_direction[1] + view_elements[9] * light_direction[2];
	let screen_length = (view_x * view_x + view_y * view_y).sqrt();
	if screen_length > 0.000001 {
		[view_x / screen_length * distance, view_y / screen_length * distance]
	}
	else {
		[0.0, 0.0]
	}
}

//==============================================================================
/// 머리카락 깊이 판. (화면 보기로 머리카락만 그린 깊이, 하드웨어 비교로 읽는다, 렌더러가 하나를 쥐고 크기가 바뀔 때만 다시 짓는다)
/// - 깊이는 24 비트다. 16 비트는 가까운 면 0.1, 먼 면 100 인 보기에서 20 m 앞의 한 칸이 6 cm 라 머리카락과 얼굴의 앞뒤가 섞인다.
//==============================================================================
#[derive(Default)]
pub(crate) struct HairShadowTarget {
	/// 프레임버퍼와 깊이 텍스처. (처음 그릴 때 짓는다)
	depth_target: Option<(GlFramebuffer, GlTexture)>,
	width: i32,
	height: i32,
}

impl HairShadowTarget {
	//==============================================================================
	/// 크기 맞추기. (다를 때만 다시 짓는다)
	///
	/// # 돌려줌
	/// 판을 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub(crate) fn resize(&mut self, gl: &crate::GlContext, width: i32, height: i32) -> Result<(), String> {
		if self.depth_target.is_some() && self.width == width && self.height == height {
			return Ok(());
		}
		self.destroy(gl);
		self.depth_target = Some(create_depth_target_with_bits(gl, width, height, 24)?);
		self.width = width;
		self.height = height;
		Ok(())
	}

	//==============================================================================
	/// 깊이 패스 시작. (프레임버퍼와 뷰포트를 묶고 판 전체를 비운다, resize 뒤에)
	//==============================================================================
	pub(crate) fn begin_render(&self, gl: &crate::GlContext) {
		unsafe {
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, self.depth_target.map(|(framebuffer, _)| framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, self.width, self.height);
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, true);
			gl.clear(glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 깊이 텍스처 반환. (sampler2DShadow, 짓기 전이면 None)
	//==============================================================================
	pub(crate) fn get_depth_texture(&self) -> Option<GlTexture> {
		self.depth_target.map(|(_, depth_texture)| depth_texture)
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &crate::GlContext) {
		if let Some((framebuffer, depth_texture)) = self.depth_target.take() {
			unsafe {
				crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
				crate::core::glstatecache::delete_texture(gl, depth_texture);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 설정의 처음 값과 다듬기. (원본 시험과 같은 값)
	//==============================================================================
	#[test]
	fn settings_follow_defaults_and_ranges() {
		assert_eq!(read_hair_shadow_settings(&HairShadowSettings::default()), HairShadowSettings::default());
		let clamped = read_hair_shadow_settings(&HairShadowSettings { offset: -3.0, color: [2.0, -1.0, 0.5], strength: 4.0, softness: f64::NAN, resolution_scale: 0.1, light_direction: Some([f64::NAN, 0.0, 0.0]), path: Some(FrontHairShadowPath::ScreenSpace) });
		assert_eq!(clamped, HairShadowSettings { offset: 0.0, color: [1.0, 0.0, 0.5], strength: 1.0, softness: 2.0, resolution_scale: 0.25, light_direction: None, path: Some(FrontHairShadowPath::ScreenSpace) });
	}

	//==============================================================================
	/// 화면에서 미는 거리. (보기 행렬의 오른쪽과 위쪽에 해를 내린 쪽, 시선과 나란하면 0)
	//==============================================================================
	#[test]
	fn shift_follows_screen_direction() {
		let view_elements = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -5.0, 1.0];
		assert_eq!(read_hair_shadow_shift(&view_elements, [0.0, -2.0, -1.0], 8.0), [0.0, -8.0]);
		assert_eq!(read_hair_shadow_shift(&view_elements, [3.0, -4.0, 9.0], 10.0), [6.0, -8.0]);
		assert_eq!(read_hair_shadow_shift(&view_elements, [0.0, 0.0, -1.0], 8.0), [0.0, 0.0]);
	}
}
