//==============================================================================
//! 툰 텍스처 좌표의 움직임. (안쪽용, 원본 src/graphics3d/toon/toonuvmotion.js, 원본은 그리기 꼴의 uvMotion 이고 러스트는 ToonMaterial 이 든다, 셰이더 조각과 유니폼 값, 몸, 바깥선 껍데기, 알파 시험 그림자 깊이, 알파 시험 선의 판이 같은 글과 같은 값을 쓴다)
//! - 배만 건 좌표 uv 에 돌림과 옮김을 건다: 중심 + cos(각 x m) x (uv - 중심) + sin(각 x m) x B (uv - 중심) + 옮김 x m. 옮김은 uv_transform 의 것이고 m 은 움직이기 앞의 좌표로 읽은 마스크의 R 이다. (주지 않으면 1)
//! - B 는 두 축을 하나를 다른 하나로 돌리는 행렬이다. 축이 [1, 0, 0, 1] 이면 u' = cos u + sin v, v' = -sin u + cos v 다.
//!   꼭짓점 좌표에 KHR_texture_transform 이 구워진 모형은 축에 그 옮김의 두 축을 주어 옮기기 앞의 좌표에서 돈 것과 같게 한다.
//! - VRMC_materials_mtoon (<https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_materials_mtoon-1.0>) "UV Animation": 마스크가 옮김과 돌림에 곱해지고, 중심은 (0.5, 0.5), 돌림 다음에 옮김이다.
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;

/// 돌림의 중심 기본값.
const DEFAULT_PIVOT: [f64; 2] = [0.5, 0.5];
/// 두 축 기본값. (U 축, V 축)
const DEFAULT_AXES: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
/// 유니폼 값의 수. (uvMotion 셋, uvMotionBasis 넷)
pub(crate) const UV_MOTION_FLOAT_COUNT: usize = 7;

/// 텍스처 좌표를 움직이는 셰이더 글의 몸. (마스크를 읽는 줄만 두 셰이더가 다르다)
macro_rules! uv_motion_body_glsl_source {
	($amount_line:literal) => {
		concat!("// 텍스처 좌표의 움직임. (x 돌림 라디안, yz 중심)
uniform vec3 uvMotion;
// 돌림이 쓰는 행렬의 두 줄. (xy 첫 줄, zw 둘째 줄)
uniform vec4 uvMotionBasis;
// 움직임의 마스크. (R 을 돌림과 옮김에 곱한다, 주지 않은 그리기는 흰 텍스처)
uniform sampler2D uvMotionMaskTexture;
vec2 applyUvMotion(vec2 uv, vec2 offset) {
", $amount_line, "	float angle = uvMotion.x * amount;
	vec2 centered = uv - uvMotion.yz;
	vec2 turned = vec2(dot(uvMotionBasis.xy, centered), dot(uvMotionBasis.zw, centered));
	return uvMotion.yz + centered * cos(angle) + turned * sin(angle) + offset * amount;
}
")
	};
}
pub(crate) use uv_motion_body_glsl_source;

/// 텍스처 좌표를 움직이는 조각 셰이더 글. (원본 UV_MOTION_GLSL)
macro_rules! uv_motion_glsl_source {
	() => {
		$crate::graphics3d::toon::toonuvmotion::uv_motion_body_glsl_source!("	float amount = texture(uvMotionMaskTexture, uv).r;\n")
	};
}
pub(crate) use uv_motion_glsl_source;

/// 텍스처 좌표를 움직이는 정점 셰이더 글. (원본 UV_MOTION_VERTEX_GLSL)
macro_rules! uv_motion_vertex_glsl_source {
	() => {
		$crate::graphics3d::toon::toonuvmotion::uv_motion_body_glsl_source!("	float amount = textureLod(uvMotionMaskTexture, uv, 0.0).r;\n")
	};
}
pub(crate) use uv_motion_vertex_glsl_source;

//==============================================================================
/// 텍스처 좌표의 움직임. (ToonMaterial::set_uv_motion 과 ScreenOutline::set_uv_motion, 원본 그리기 꼴의 uvMotion)
/// - 그리기 꼴의 uv_transform 의 배를 건 좌표를 pivot 둘레로 rotation 만큼 돌린 뒤 uv_transform 의 옮김을 더한다.
/// - 유한하지 않은 값은 기본값으로 본다. (axes 는 두 축이 나란해도)
///
/// # 예제
/// 바탕 텍스처를 2 초에 한 바퀴 돌리기
/// ```rust
/// use vanilla::{ToonDrawOptions, ToonMaterial, ToonUvMotion};
///
/// fn create_spinning_options(material: &mut ToonMaterial, time: f64) -> ToonDrawOptions<'_> {
/// 	material.set_uv_motion(Some(ToonUvMotion { rotation: time * std::f64::consts::PI, ..ToonUvMotion::default() }));
/// 	ToonDrawOptions { material: Some(material), ..ToonDrawOptions::default() }
/// }
///
/// let mut material = ToonMaterial::new(Default::default());
/// let options = create_spinning_options(&mut material, 0.5);
/// let uv_motion = options.material.and_then(|material| material.get_uv_motion()).expect("uv motion");
/// assert_eq!((uv_motion.pivot, uv_motion.axes), ([0.5, 0.5], [1.0, 0.0, 0.0, 1.0]));
/// assert!((uv_motion.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonUvMotion {
	/// 돌림. (라디안, 기본 0, u' = cos u + sin v, v' = -sin u + cos v)
	pub rotation: f64,
	/// 돌림의 중심. (uv_transform 의 배를 건 좌표, 기본 [0.5, 0.5])
	pub pivot: [f64; 2],
	/// 돌림이 볼 두 축. ([U 축 u, U 축 v, V 축 u, V 축 v], 기본 [1, 0, 0, 1], 꼭짓점 좌표에 옮김이 이미 구워진 모형은 그 옮김의 두 축)
	pub axes: [f64; 4],
	/// 움직임의 마스크. (is_color_data false 로 지은 것, 배만 건 좌표로 읽은 R 을 돌림과 옮김에 곱한다, None 이면 1)
	pub mask_texture: Option<GlTexture>,
}

impl Default for ToonUvMotion {
	//==============================================================================
	/// 기본값. (돌림 없음, 그림 가운데, 그대로의 두 축, 마스크 없음)
	//==============================================================================
	fn default() -> Self {
		ToonUvMotion { rotation: 0.0, pivot: DEFAULT_PIVOT, axes: DEFAULT_AXES, mask_texture: None }
	}
}

impl ToonUvMotion {
	//==============================================================================
	/// 유니폼 값 읽기. (각, 중심 둘, 돌림이 쓰는 행렬 넷, 원본 writeUvMotionUniformValues)
	/// - 두 축을 열로 둔 행렬 L 로 L x [[0, 1], [-1, 0]] x L 의 역행렬이다. 두 축이 나란해 역행렬이 없으면 기본 축이다.
	//==============================================================================
	pub(crate) fn read_uniform_values(&self) -> [f64; UV_MOTION_FLOAT_COUNT] {
		let pivot = if self.pivot.iter().all(|value| value.is_finite()) { self.pivot } else { DEFAULT_PIVOT };
		let mut axes = if self.axes.iter().all(|value| value.is_finite()) { self.axes } else { DEFAULT_AXES };
		let mut determinant = axes[0] * axes[3] - axes[1] * axes[2];
		if determinant == 0.0 {
			axes = DEFAULT_AXES;
			determinant = 1.0;
		}
		let mixed = (axes[0] * axes[1] + axes[2] * axes[3]) / determinant;
		[
			if self.rotation.is_finite() { self.rotation } else { 0.0 },
			pivot[0],
			pivot[1],
			0.0 - mixed,
			(axes[0] * axes[0] + axes[2] * axes[2]) / determinant,
			0.0 - (axes[1] * axes[1] + axes[3] * axes[3]) / determinant,
			mixed,
		]
	}
}

//==============================================================================
/// 그리기 꼴의 툰 재질이 든 텍스처 좌표 움직임. (주지 않았거나 셰이더를 든 재질이면 None, 준 그리기만 그 갈래로 그린다, 원본 readUvMotion)
//==============================================================================
pub(crate) fn read_uv_motion(options: &ToonDrawOptions) -> Option<ToonUvMotion> {
	options.material.filter(|_| options.mesh_material.is_none()).and_then(|material| material.get_uv_motion())
}
