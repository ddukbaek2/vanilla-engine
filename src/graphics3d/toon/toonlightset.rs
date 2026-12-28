//==============================================================================
//! 툰 빛 묶음. (vanilla.js graphics3d/toon/toonlightset.js 의 ToonLightSet)
//! - ToonRenderer 가 몸을 칠할 빛과 툰 빛 반응을 한 덩어리로 든다. 렌더러는 기본 묶음 하나를 들고, set_light 같은 렌더러의 빛 설정은 그 묶음을 고친다.
//! - 장면 빛(해, 바탕빛, 채움 빛, 점광과 스포트라이트, 점광 수의 한도)은 LightEnvironment 가, 툰 빛 반응(그늘 램프, 램프 텍스처, 하이라이트, 림, 그늘 쪽 림, 빛 색 쓰기, 빛 세기 막기, 빛 꼴)은 ToonLightResponse 가 쥔다.
//!   이 묶음은 둘을 하나씩 쥐는 겉이고 아래 함수는 그 둘에 그대로 넘긴다. get_light_environment_mut, get_light_response_mut 로 둘을 꺼내 바로 고쳐도 된다. 툰 렌더러는 둘을 꺼내 읽는다.
//!   판 번호는 둘의 판 번호를 더한 것이라 어느 쪽을 고쳐도 오른다. 점광 꼴(ToonPointLight)은 lightenvironment, 빛 반응의 값 꼴(ToonShade 같은)은 toonlightresponse 에 있고 여기서도 그대로 내보낸다.
//!   그리기마다 ToonDrawOptions 의 light_set 으로 다른 묶음을 줄 수 있다. (재질마다 그늘 색이 다를 때)
//! - 해(주광): 방향(sun_direction)은 빛이 나아가는 쪽이다. 면에서 해 쪽을 가리키는 방향의 반대다. (위에서 내리쬐면 [0, -1, 0]) 그림자를 받는다.
//! - 바탕빛: 하늘색과 땅색을 노멀의 위아래(N.y x 0.5 + 0.5)로 섞는다. (반구 빛)
//! - 그늘 램프(셀 셰이딩): 빛을 받는 몫 x 를 램프에 대어 색을 고른다. x 는 반 램버트면 dot(N, L) x 0.5 + 0.5, 아니면 max(dot(N, L), 0) 이고,
//!   그리기의 shade_offset 을 더한 뒤 해는 그림자(받는 몫 0 ~ 1)를 곱한다. (그림자가 검정이 아니라 그늘 색으로 들어간다, 유니티 툰 셰이더의 System Shadows)
//!   램프는 칸(stop)마다 자리, 색(선형 배), 부드러움이다. 칸 i 의 색은 x 가 (자리 - 부드러움) 에서 자리까지 오를 때 앞 칸 색에서 넘어간다. (유니티 툰 셰이더의 Step 과 Feather)
//!   부드러움이 화소 하나 너비(fwidth)보다 작으면 그 너비로 막아 경계가 계단지지 않는다.
//!   set_shade 는 바탕, 1 차 그늘, 2 차 그늘 셋으로, set_shade_ramp 는 칸을 바로, set_band_count 는 고른 칸으로, set_band_ramp 는 회색 칸으로 램프를 짓는다.
//!   set_ramp_texture 를 주면 칸 대신 그 텍스처의 가로(x 를 u 로, v 는 0.5)를 읽는다. 칸이 없으면(clear_shade_ramp, set_band_count(0)) 부드러운 램버트다.
//!   set_ramp_texture_with_options 의 ToonRampTextureOptions { row_count, has_specular_rows } 로 한 장에 확산 램프 여러 줄과 반사 램프 줄을 둔다. (그리기의 ramp_row, ramp_row_from_control 이 줄을 고른다, ToonLightResponse 머리말)
//! - 빛마다: 해는 램프 색을 통째로 받아 그늘도 해의 색으로 물든다. 채움 빛, 점광, 스포트라이트는 램프의 밝기 단계(바닥 칸이 0, 맨 위 칸이 1)를 받아 등진 면을 밝히지 않는다.
//! - 채움 빛(fill): 그림자를 받지 않는 둘째 방향광. 방향의 뜻은 해와 같다. 기본 색 0 이면 없다.
//! - 하이라이트(정반사): 블린 퐁 pow(max(dot(N, H), 0), exponent) 를 0.5 에서 가른 단단한 점(부드러움 0)에서 그대로의 부드러운 빛(부드러움 1)까지. 색 x 세기 x 빛 색 x 빛을 받는 단계.
//!   해와 점광, 스포트라이트 모두에 선다. 기본 세기 0 이면 없다.
//!   반사 램프(set_specular_ramp 의 칸이나 램프 텍스처의 반사 줄)가 있으면 0.5 문턱과 색 대신 블린 퐁 값을 램프 좌표로 읽은 색이다. (ToonLightResponse 머리말)
//! - 림 빛(rim): pow(1 - max(dot(N, V), 0), power) 를 0.5 에서 가른 단단한 테(부드러움 0)에서 부드러운 테(1)까지. light_mask 가 1 이면 해를 받는 쪽에만. 바탕색과 상관없이 더한다.
//!   그늘 쪽 림(set_shade_rim_light)은 같은 테를 해와 등진 쪽에 (테 - (dot(N, L) x 0.5 + 0.5)) 만큼 더한다. (유니티 툰 셰이더의 Antipodean(Ap) Rim Light)
//! - 림 그늘(set_rim_shade)은 가장자리(프레넬)의 확산에 색을 곱해 그늘처럼 어둡게, 역광(set_backlight, ToonBacklight)은 해가 뒤에 있을 때 가장자리에 빛을 더한다. (셈은 ToonLightResponse 머리말, lilToon 의 RimShade, 逆光ライト)
//! - 빛 색 쓰기(set_light_color_usage): 색마다 빛 색을 곱할지 고른다. 끄면 바탕, 그늘, 하이라이트는 빛의 세기(0.299 R + 0.587 G + 0.114 B)만, 림과 매트캡과 천사 고리와 바깥선은 빛을 받지 않는다. (유니티 툰 셰이더의 Is_LightColor_*, 기본 모두 켬)
//!   참 거짓 말고 0 ~ 1 몫(set_light_color_usage_amount, ToonLightColorUsageAmount)도 받아 그 몫만큼 빛 색을 섞는다. (true 는 1, false 는 0, lilToon 의 ライトのモノクロ化 를 색마다 둔 꼴, get_light_color_usage_amount 는 늘 몫으로 준다)
//! - 빛 세기 막기(set_light_intensity_limited): 빛마다 받은 몫을 1 로 막는다. 해와 채움 빛은 채널마다 1 로 자르고, 점광과 스포트라이트는 감쇠까지 곱한 색의 세기가 1 을 넘으면 세기로 나눈다.
//!   (유니티 툰 셰이더의 Limit Light Intensity, 기본 켬) HDR 블룸에 센 빛을 쓰려면 끈다.
//!   옛 게임 셰이더(빛 세기를 막지 않던 것)를 옮길 때나 세기 1 을 넘는 점광, HDR 블룸을 쓸 때는 set_light_intensity_limited(false).
//! - 점광과 스포트라이트: 장면에 LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS 까지, 물체 하나에는 닿는 빛 가운데 센 것부터 TOON_MAXIMUM_POINT_LIGHTS 까지. (ToonPointLight, LightEnvironment 의 설명)
//!   감쇠는 창 x 거리 감쇠다. 창은 range 가 0 보다 크면 (1 - (거리 / range)^range_exponent) 를 0 ~ 1 로 막아 제곱, 0 이면 1. 거리 감쇠는 decay 가 0 보다 크면 1 / max(거리^decay, 0.01), 0 이면 1.
//!   casts_shadow 가 true 인 빛은 ShadowAtlas::update_lights(read_shadow_light_sources()) 가 그림자 칸을 준다. (점광은 큐브 여섯 면, 스포트라이트는 원근 한 칸)
//!   direction(빛이 나아가는 쪽)이 있으면 스포트라이트다. 각 감쇠는 glTF KHR_lights_punctual 꼴로 clamp(cos 각 x scale + offset, 0, 1) 의 제곱이다.
//!   받는 몫은 감싸기(wrap) (dot(N, L) + wrap) / (1 + wrap) 이다. (0 이면 램버트, GPU Gems 1 의 wrap lighting)
//! - 빛 꼴: set_light_model(ToonLightModel { is_energy_normalized }) 가 true 면 바탕색 x 빛을 π 로 나누고 하이라이트에 (exponent + 8) / 8π 를 곱한다.
//! - 색은 모두 선형 색이다. (HDR 이면 1 을 넘어도 된다) 램프 텍스처는 sRGB 로 보고 선형으로 바꿔 읽는다. (감마 색 공간은 셰이더가 pow 2.2 로, 선형 색 공간은 sRGB 텍스처라 GPU 가)
//! - 고치면 판 번호(get_version)가 오른다. 렌더러는 묶음 번호(get_id)와 판 번호가 같으면 다시 올리지 않는다.
//!
//! # 예제
//! 그늘 색 두 단계와 단단한 하이라이트, 림, 스포트라이트를 건 빛 묶음
//! ```rust
//! use vanilla::{ToonLightSet, ToonPointLight, ToonShade};
//!
//! let mut light_set = ToonLightSet::new();
//! light_set.set_light([-0.4, -1.0, -0.3], [0.85, 0.82, 0.78], [0.3, 0.33, 0.42], [0.16, 0.15, 0.14]);
//! light_set.set_shade(ToonShade { step: 0.5, feather: 0.02, color: [0.55, 0.52, 0.7], second_step: 0.25, second_feather: 0.02, second_color: [0.36, 0.33, 0.52], is_half_lambert: true });
//! light_set.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
//! light_set.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 1.0);
//! light_set.set_point_lights(&[ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0, 0.8, 0.6], intensity: 3.0, range: 6.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.3, outer_cone_angle: 0.6, ..ToonPointLight::default() }]);
//! assert_eq!(light_set.get_shade_ramp().positions.len(), 3);
//! assert_eq!(light_set.get_point_light_count(), 1);
//! ```
//==============================================================================
use std::sync::atomic::{AtomicU32, Ordering};

use crate::core::graphic::GlTexture;
use crate::core::qualitysettings::QualityItem;
use crate::graphics3d::lightenvironment::{LightEnvironment, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS};
use crate::graphics3d::shadowmap::ShadowAtlasLightSource;
use crate::graphics3d::toon::toonlightresponse::ToonLightResponse;

pub use crate::graphics3d::lightenvironment::ToonPointLight;
pub use crate::graphics3d::toon::toonlightresponse::{ToonLightColorUsage, ToonLightColorUsageAmount, ToonLightModel, ToonRimLight, ToonShade, ToonShadeRamp, ToonShadeRimLight, ToonSpecular, TOON_MAXIMUM_BAND_STEPS};
pub use crate::graphics3d::toon::toonlightresponse::{ToonRampTextureOptions, ToonSpecularRamp, TOON_MAXIMUM_SPECULAR_RAMP_STEPS};
pub use crate::graphics3d::toon::toonlightresponse::{ToonBacklight, ToonRimShade};

/// 한 그리기에 받는 점광과 스포트라이트 수의 상한. (셰이더의 유니폼 배열 크기, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 와 같다, 장면이 드는 수의 상한은 LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS)
pub const TOON_MAXIMUM_POINT_LIGHTS: usize = LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS;

/// 빛 묶음마다 다른 번호를 주는 셈. (0 은 쓰지 않는다)
static NEXT_LIGHT_SET_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 툰 빛 묶음. (머리말 참고)
///
/// # 예제
/// 재질마다 다른 그늘 색을 빛 묶음으로 주기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonShade, Vector3};
///
/// fn draw_skin(gl: &vanilla::GlContext, renderer: &mut ToonRenderer) -> Option<()> {
/// 	let mut skin_light_set = renderer.create_light_set();
/// 	skin_light_set.set_shade(ToonShade { step: 0.55, feather: 0.04, color: [0.86, 0.6, 0.6], ..ToonShade::default() });
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 20, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays())?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 10.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { light_set: Some(&skin_light_set), ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	Some(())
/// }
/// ```
//==============================================================================
#[derive(Debug)]
pub struct ToonLightSet {
	id: u32,
	/// 장면 빛.
	light_environment: LightEnvironment,
	/// 툰 빛 반응.
	light_response: ToonLightResponse,
}

impl Default for ToonLightSet {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonLightSet::new()
	}
}

//==============================================================================
/// 복제. (값은 같고 번호는 새로, 렌더러가 두 묶음을 같은 것으로 보지 않게)
//==============================================================================
impl Clone for ToonLightSet {
	//==============================================================================
	/// 복제. (값은 같고 번호는 새로)
	//==============================================================================
	fn clone(&self) -> Self {
		ToonLightSet { id: NEXT_LIGHT_SET_ID.fetch_add(1, Ordering::Relaxed), light_environment: self.light_environment.clone(), light_response: self.light_response.clone() }
	}
}

impl ToonLightSet {
	//==============================================================================
	/// 생성. (기본은 반 램버트 0.5 에서 갈리는 두 단계 그늘, 그늘 색은 서늘한 보라)
	///
	/// # 돌려줌
	/// 새 빛 묶음. (번호는 묶음마다 다르다)
	//==============================================================================
	pub fn new() -> ToonLightSet {
		ToonLightSet { id: NEXT_LIGHT_SET_ID.fetch_add(1, Ordering::Relaxed), light_environment: LightEnvironment::new(), light_response: ToonLightResponse::new() }
	}

	//==============================================================================
	/// 번호 반환. (묶음마다 다르다, 복제하면 새 번호)
	///
	/// # 돌려줌
	/// 묶음 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 판 번호 반환. (고칠 때마다 오른다, 장면 빛과 툰 빛 반응의 판 번호를 더한 것)
	///
	/// # 돌려줌
	/// 판 번호.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.light_environment.get_version() + self.light_response.get_version()
	}

	//==============================================================================
	/// 장면 빛 반환. (해, 바탕빛, 채움 빛, 점광)
	///
	/// # 돌려줌
	/// 이 묶음이 쥔 장면 빛.
	//==============================================================================
	pub fn get_light_environment(&self) -> &LightEnvironment {
		&self.light_environment
	}

	//==============================================================================
	/// 고칠 장면 빛 반환. (고치면 이 묶음의 판 번호도 오른다)
	///
	/// # 돌려줌
	/// 이 묶음이 쥔 장면 빛.
	///
	/// # 예제
	/// 빛 묶음의 장면 빛을 바로 고치기
	/// ```rust
	/// use vanilla::ToonLightSet;
	///
	/// let mut light_set = ToonLightSet::new();
	/// let first_version = light_set.get_version();
	/// light_set.get_light_environment_mut().set_fill_light([0.4, -0.2, 0.7], [0.1, 0.12, 0.18]);
	/// assert!(light_set.get_version() > first_version);
	/// assert_eq!(light_set.get_fill_light().1[2], 0.18);
	/// ```
	//==============================================================================
	pub fn get_light_environment_mut(&mut self) -> &mut LightEnvironment {
		&mut self.light_environment
	}

	//==============================================================================
	/// 툰 빛 반응 반환. (그늘 램프, 하이라이트, 림, 빛 색 쓰기, 빛 세기 막기, 빛 꼴)
	///
	/// # 돌려줌
	/// 이 묶음이 쥔 툰 빛 반응.
	//==============================================================================
	pub fn get_light_response(&self) -> &ToonLightResponse {
		&self.light_response
	}

	//==============================================================================
	/// 고칠 툰 빛 반응 반환. (고치면 이 묶음의 판 번호도 오른다)
	///
	/// # 돌려줌
	/// 이 묶음이 쥔 툰 빛 반응.
	//==============================================================================
	pub fn get_light_response_mut(&mut self) -> &mut ToonLightResponse {
		&mut self.light_response
	}

	//==============================================================================
	/// 해와 바탕빛 설정. (해가 비추는 방향, 해의 색, 하늘색, 땅색, 모두 선형)
	///
	/// # 인자
	/// - `sun_direction`: 빛이 나아가는 쪽. [x, y, z]
	/// - `sun_color`: 해의 선형 색과 세기. [r, g, b]
	/// - `sky_color`: 위를 보는 면의 바탕빛. [r, g, b]
	/// - `ground_color`: 아래를 보는 면의 바탕빛. [r, g, b]
	//==============================================================================
	pub fn set_light(&mut self, sun_direction: [f64; 3], sun_color: [f64; 3], sky_color: [f64; 3], ground_color: [f64; 3]) {
		self.light_environment.set_light(sun_direction, sun_color, sky_color, ground_color);
	}

	//==============================================================================
	/// 해가 비추는 방향 설정. (빛이 나아가는 쪽, 면에서 해 쪽 방향이면 부호를 뒤집어 준다)
	///
	/// # 인자
	/// - `sun_direction`: [x, y, z] (SkinnedModelRenderer::set_sun_direction(x, y, z)은 반대로 면에서 해 쪽이라 부호를 뒤집는다)
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.light_environment.set_sun_direction(sun_direction);
	}

	//==============================================================================
	/// 해가 비추는 방향 반환. (ShadowMap::update_light_matrix 에 `into()` 로 넘긴다)
	///
	/// # 돌려줌
	/// [x, y, z]
	//==============================================================================
	pub fn get_sun_direction(&self) -> [f64; 3] {
		self.light_environment.get_sun_direction()
	}

	//==============================================================================
	/// 해의 색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_sun_color(&self) -> [f64; 3] {
		self.light_environment.get_sun_color()
	}

	//==============================================================================
	/// 하늘색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_sky_color(&self) -> [f64; 3] {
		self.light_environment.get_sky_color()
	}

	//==============================================================================
	/// 땅색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_ground_color(&self) -> [f64; 3] {
		self.light_environment.get_ground_color()
	}

	//==============================================================================
	/// 채움 빛 설정. (빛이 나아가는 방향과 선형 색, 색이 0 이면 없음, 그림자를 받지 않음)
	///
	/// # 인자
	/// - `fill_direction`: 빛이 나아가는 쪽. [x, y, z] (길이 1 로 맞춘다, 길이 0 이면 아래쪽)
	/// - `fill_color`: 선형 [r, g, b].
	//==============================================================================
	pub fn set_fill_light(&mut self, fill_direction: [f64; 3], fill_color: [f64; 3]) {
		self.light_environment.set_fill_light(fill_direction, fill_color);
	}

	//==============================================================================
	/// 채움 빛 반환. ((방향, 색))
	///
	/// # 돌려줌
	/// (방향, 색). (방향은 길이 1)
	//==============================================================================
	pub fn get_fill_light(&self) -> ([f64; 3], [f64; 3]) {
		self.light_environment.get_fill_light()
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
		self.light_response.set_rim_light(rim_color, rim_power, rim_feather, rim_light_mask);
	}

	//==============================================================================
	/// 림 빛 반환.
	///
	/// # 돌려줌
	/// 림 빛. (색, 거듭제곱, 부드러움, 해를 받는 쪽에만 둘 몫)
	//==============================================================================
	pub fn get_rim_light(&self) -> ToonRimLight {
		self.light_response.get_rim_light()
	}
	//==============================================================================
	/// 림 들기 설정. (림의 거듭제곱에 드는 1 - N.V 에 더할 값, 0 이면 끔, ToonLightResponse::set_rim_lift)
	///
	/// # 인자
	/// - `rim_lift`: 더할 값. (0 보다 크면 림이 면 안쪽까지 들어온다)
	///
	/// # 예제
	/// 면 안쪽까지 들어오는 림
	/// ```rust
	/// use vanilla::ToonLightSet;
	///
	/// let mut light_set = ToonLightSet::default();
	/// light_set.set_rim_light([0.6, 0.65, 0.8], 2.5, 1.0, 0.0);
	/// light_set.set_rim_lift(0.2);
	/// assert_eq!(light_set.get_rim_lift(), 0.2);
	/// ```
	//==============================================================================
	pub fn set_rim_lift(&mut self, rim_lift: f64) {
		self.light_response.set_rim_lift(rim_lift);
	}

	//==============================================================================
	/// 림 들기 반환.
	///
	/// # 돌려줌
	/// 림의 1 - N.V 에 더하는 값.
	//==============================================================================
	pub fn get_rim_lift(&self) -> f64 {
		self.light_response.get_rim_lift()
	}


	//==============================================================================
	/// 그늘 쪽 림 빛 설정. (해와 등진 쪽의 테, 선형 색, 거듭제곱, 부드러움은 set_rim_light 의 것을 같이 쓴다, 거듭제곱이 0 이하면 없음)
	///
	/// # 인자
	/// - `shade_rim_color`: 더할 선형 색. [r, g, b]
	/// - `shade_rim_power`: 거듭제곱. (0 이면 없음)
	//==============================================================================
	pub fn set_shade_rim_light(&mut self, shade_rim_color: [f64; 3], shade_rim_power: f64) {
		self.light_response.set_shade_rim_light(shade_rim_color, shade_rim_power);
	}

	//==============================================================================
	/// 그늘 쪽 림 빛 반환.
	///
	/// # 돌려줌
	/// 그늘 쪽 림 빛. (색, 거듭제곱)
	//==============================================================================
	pub fn get_shade_rim_light(&self) -> ToonShadeRimLight {
		self.light_response.get_shade_rim_light()
	}

	//==============================================================================
	/// 림 그늘 설정. (ToonLightResponse::set_rim_shade, 가장자리의 확산에 색을 곱한다, 세기가 0 이하면 없음)
	///
	/// # 인자
	/// - `color`: 곱할 선형 색. [r, g, b]
	/// - `strength`: 세기. (0 ~ 1, 0 이면 없음)
	/// - `border`: 그늘이 갈리는 프레넬 값. (원본 기본 0.5)
	/// - `feather`: 경계의 반 너비. (원본 기본 0.1)
	/// - `fresnel_power`: 프레넬 거듭제곱. (원본 기본 1)
	/// - `normal_strength`: 노멀 맵을 따르는 몫. (원본 기본 1)
	///
	/// # 예제
	/// 림 그늘을 걸었다가 세기 0 으로 끄기
	/// ```rust
	/// use vanilla::ToonLightSet;
	///
	/// let mut light_set = ToonLightSet::new();
	/// light_set.set_rim_shade([0.3, 0.3, 0.45], 0.7, 0.5, 0.1, 1.5, 1.0);
	/// assert_eq!(light_set.get_rim_shade().border, 0.5);
	/// light_set.set_rim_shade([0.5, 0.5, 0.5], 0.0, 0.5, 0.1, 1.0, 1.0);
	/// assert_eq!(light_set.get_rim_shade().strength, 0.0);
	/// ```
	//==============================================================================
	pub fn set_rim_shade(&mut self, color: [f64; 3], strength: f64, border: f64, feather: f64, fresnel_power: f64, normal_strength: f64) {
		self.light_response.set_rim_shade(color, strength, border, feather, fresnel_power, normal_strength);
	}

	//==============================================================================
	/// 림 그늘 반환.
	///
	/// # 돌려줌
	/// 림 그늘. (색, 세기, 범위, 흐림, 프레넬 거듭제곱, 노멀 맵을 따르는 몫)
	//==============================================================================
	pub fn get_rim_shade(&self) -> ToonRimShade {
		self.light_response.get_rim_shade()
	}

	//==============================================================================
	/// 역광 설정. (ToonLightResponse::set_backlight, 해가 뒤에 있을 때 가장자리에 드는 빛, 색이 모두 0 이하면 없음)
	///
	/// # 인자
	/// - `backlight`: 역광. (ToonBacklight::default() 는 없음)
	///
	/// # 예제
	/// 역광을 걸었다가 기본값으로 끄기
	/// ```rust
	/// use vanilla::{ToonBacklight, ToonLightSet};
	///
	/// let mut light_set = ToonLightSet::new();
	/// light_set.set_backlight(ToonBacklight { color: [1.0, 0.75, 0.5], is_backface_disabled: false, ..ToonBacklight::default() });
	/// assert!(!light_set.get_backlight().is_backface_disabled);
	/// light_set.set_backlight(ToonBacklight::default());
	/// assert_eq!(light_set.get_backlight().color, [0.0; 3]);
	/// ```
	//==============================================================================
	pub fn set_backlight(&mut self, backlight: ToonBacklight) {
		self.light_response.set_backlight(backlight);
	}

	//==============================================================================
	/// 역광 반환.
	///
	/// # 돌려줌
	/// 역광.
	//==============================================================================
	pub fn get_backlight(&self) -> ToonBacklight {
		self.light_response.get_backlight()
	}

	//==============================================================================
	/// 빛 색 쓰기 설정. (색마다 빛 색을 곱할지)
	///
	/// # 인자
	/// - `light_color_usage`: 색마다 빛 색을 곱할지의 참 거짓. (바탕, 그늘, 하이라이트, 림, 그늘 쪽 림, 매트캡, 천사 고리, 껍데기 바깥선, true 는 몫 1, false 는 몫 0 이다. 0 ~ 1 사이 몫은 set_light_color_usage_amount)
	//==============================================================================
	pub fn set_light_color_usage(&mut self, light_color_usage: ToonLightColorUsage) {
		self.light_response.set_light_color_usage(light_color_usage);
	}

	//==============================================================================
	/// 빛 색 쓰기 반환.
	///
	/// # 돌려줌
	/// 색마다 빛 색을 곱할지의 참 거짓.
	//==============================================================================
	pub fn get_light_color_usage(&self) -> ToonLightColorUsage {
		self.light_response.get_light_color_usage()
	}

	//==============================================================================
	/// 빛 색 쓰기를 0 ~ 1 몫으로 설정. (원본 setLightColorUsageAmount, 그 몫만큼 빛 색을 섞는다, 1 은 true, 0 은 false 와 같다, 0 ~ 1 밖은 자르고 NaN 은 0)
	/// - 바탕, 그늘, 하이라이트는 mix(빛의 세기, 빛 색, 몫), 나머지는 mix(흰색, 빛 색, 몫)이다. (lilToon ライトのモノクロ化 "RGB = lerp(RGB, Mono, _MonochromeLighting);")
	///
	/// # 인자
	/// - `light_color_usage_amount`: 색마다 빛 색을 쓰는 몫. (바탕, 그늘, 하이라이트, 림, 그늘 쪽 림, 매트캡, 천사 고리, 껍데기 바깥선)
	///
	/// # 예제
	/// 그늘 쪽 림은 빛 색을 4 분의 1 만
	/// ```rust
	/// use vanilla::{ToonLightColorUsageAmount, ToonLightSet};
	///
	/// let mut light_set = ToonLightSet::new();
	/// light_set.set_light_color_usage_amount(ToonLightColorUsageAmount { shade_rim: 0.25, ..ToonLightColorUsageAmount::default() });
	/// assert_eq!(light_set.get_light_color_usage_amount().shade_rim, 0.25);
	/// assert_eq!(light_set.get_light_color_usage_amount().base, 1.0);
	/// ```
	//==============================================================================
	pub fn set_light_color_usage_amount(&mut self, light_color_usage_amount: ToonLightColorUsageAmount) {
		self.light_response.set_light_color_usage_amount(light_color_usage_amount);
	}

	//==============================================================================
	/// 빛 색 쓰기를 0 ~ 1 몫으로 반환. (원본 getLightColorUsageAmount, true 는 1, false 는 0, 셰이더가 쓰는 값)
	///
	/// # 돌려줌
	/// 색마다 빛 색을 쓰는 몫.
	//==============================================================================
	pub fn get_light_color_usage_amount(&self) -> ToonLightColorUsageAmount {
		self.light_response.get_light_color_usage_amount()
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
		self.light_response.set_light_intensity_limited(is_limited);
	}

	//==============================================================================
	/// 빛 세기를 막는지 반환.
	///
	/// # 돌려줌
	/// 막으면 true.
	//==============================================================================
	pub fn is_light_intensity_limited(&self) -> bool {
		self.light_response.is_light_intensity_limited()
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
		self.light_response.set_specular(specular_strength, specular_exponent, specular_feather, specular_color);
	}

	//==============================================================================
	/// 하이라이트 반환.
	///
	/// # 돌려줌
	/// 하이라이트. (세기, 지수, 부드러움, 색)
	//==============================================================================
	pub fn get_specular(&self) -> ToonSpecular {
		self.light_response.get_specular()
	}

	//==============================================================================
	/// 점광과 스포트라이트 설정. (LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS 를 넘는 것은 버린다, 범위와 지수와 각은 0 밑으로 내리지 않고 방향은 길이 1 로)
	/// - TOON_MAXIMUM_POINT_LIGHTS 보다 많으면 물체마다 닿는 빛 가운데 센 것부터 한도(set_point_light_limit)까지 받는다.
	///
	/// # 인자
	/// - `point_light_list`: 점광과 스포트라이트의 목록. (direction 이 Some 이면 스포트라이트)
	//==============================================================================
	pub fn set_point_lights(&mut self, point_light_list: &[ToonPointLight]) {
		self.light_environment.set_point_lights(point_light_list);
	}

	//==============================================================================
	/// 점광 반환. (설정한 것 그대로, 한도로 자르기 전)
	///
	/// # 돌려줌
	/// set_point_lights 가 채운 꼴의 목록.
	//==============================================================================
	pub fn get_point_lights(&self) -> &[ToonPointLight] {
		self.light_environment.get_point_lights()
	}

	//==============================================================================
	/// 그림자 아틀라스에 줄 빛 꼴 읽기. (점광 목록 차례 그대로, ShadowAtlas::update_lights 에 넘긴다)
	///
	/// # 돌려줌
	/// 점광마다 하나인 그림자 아틀라스 빛 꼴. (자리, 방향, 바깥 원뿔 반각, 범위, 그림자의 가까운 거리, 그림자를 드리울지)
	//==============================================================================
	pub fn read_shadow_light_sources(&self) -> Vec<ShadowAtlasLightSource> {
		self.light_environment.read_shadow_light_sources()
	}

	//==============================================================================
	/// 셰이더에 넣을 점광 수의 한도 설정. (0 ~ TOON_MAXIMUM_POINT_LIGHTS, 가벼운 길에서 줄인다, 점광이 TOON_MAXIMUM_POINT_LIGHTS 보다 많은 장면에서는 물체마다의 한도)
	/// - 부르면 품질 항목 PointLightLimit 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `point_light_limit`: 한도.
	//==============================================================================
	pub fn set_point_light_limit(&mut self, point_light_limit: usize) {
		self.light_environment.set_point_light_limit(point_light_limit);
	}

	//==============================================================================
	/// 점광 수의 한도 반환. (원본 getPointLightLimit)
	///
	/// # 돌려줌
	/// 한도. (0 ~ TOON_MAXIMUM_POINT_LIGHTS)
	//==============================================================================
	pub fn get_point_light_limit(&self) -> usize {
		self.light_environment.get_point_light_limit()
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 URP 의 Per Object Limit 를 렌더 파이프라인 애셋에서 받는 꼴)
	/// - 빛 묶음이 따르는 항목은 PointLightLimit 하나다. 다른 항목은 무시한다.
	/// - true 면 다음 그리기에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::PointLightLimit)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 점광 수 한도를 품질 단계에 다시 맡기기
	/// ```rust
	/// use vanilla::{QualityItem, ToonLightSet};
	///
	/// let mut light_set = ToonLightSet::new();
	/// light_set.set_point_light_limit(2);
	/// assert!(!light_set.is_quality_following(QualityItem::PointLightLimit));
	/// light_set.set_quality_following(QualityItem::PointLightLimit, true);
	/// assert!(light_set.is_quality_following(QualityItem::PointLightLimit));
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		self.light_environment.set_quality_following(item, is_following);
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (빛 묶음이 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		self.light_environment.is_quality_following(item)
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, ToonRenderer 가 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 걸고, 한도가 바뀌었을 때만 판 번호를 올린다)
	/// - 그리기 옵션으로 받은 빛 묶음은 &ToonLightSet 이라 한도와 판은 Cell 이다. (원본은 객체 안 값을 바로 고친다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		self.light_environment.follow_quality_settings();
	}

	//==============================================================================
	/// 셰이더에 넣을 점광 수. (설정한 수와 한도 가운데 작은 것, 점광이 더 많은 장면에서는 물체 하나가 받는 수의 한도)
	///
	/// # 돌려줌
	/// 셰이더에 넣을 점광 수.
	//==============================================================================
	pub fn get_point_light_count(&self) -> usize {
		self.light_environment.get_point_light_count()
	}

	//==============================================================================
	/// 그늘 셋 설정. (ToonShade, 바탕은 흰색 [1, 1, 1])
	///
	/// # 인자
	/// - `shade`: 그늘 셋. (경계와 부드러움과 색, 2 차 그늘, 반 램버트)
	//==============================================================================
	pub fn set_shade(&mut self, shade: ToonShade) {
		self.light_response.set_shade(shade);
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
		self.light_response.set_shade_ramp(positions, colors, feathers, is_half_lambert);
	}

	//==============================================================================
	/// 그늘 램프 끄기. (부드러운 램버트)
	//==============================================================================
	pub fn clear_shade_ramp(&mut self) {
		self.light_response.clear_shade_ramp();
	}

	//==============================================================================
	/// 그늘 램프 반환. (칸이 비면 부드러운 램버트)
	///
	/// # 돌려줌
	/// 그늘 램프. (칸마다의 자리, 색, 부드러움과 반 램버트인지)
	//==============================================================================
	pub fn get_shade_ramp(&self) -> &ToonShadeRamp {
		self.light_response.get_shade_ramp()
	}

	//==============================================================================
	/// 고른 칸 설정. (max(dot(N, L), 0) 을 칸 수로 반올림한 회색 칸, 1 ~ TOON_MAXIMUM_BAND_STEPS - 1, 0 이면 부드러운 램버트)
	///
	/// # 인자
	/// - `band_count`: 칸 수. (0 이면 부드럽게)
	//==============================================================================
	pub fn set_band_count(&mut self, band_count: u32) {
		self.light_response.set_band_count(band_count);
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
		self.light_response.set_band_ramp(thresholds, values, is_half_lambert);
	}

	//==============================================================================
	/// 램프 텍스처 설정. (칸 대신 텍스처의 가로를 읽는다, None 이면 칸으로, ToonRenderer::create_texture 로 지은 것, 왼쪽이 그늘 오른쪽이 빛)
	///
	/// # 인자
	/// - `ramp_texture`: 램프 텍스처나 None.
	/// - `is_half_lambert`: x 를 반 램버트로 셀지. (원본 기본 true)
	//==============================================================================
	pub fn set_ramp_texture(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool) {
		self.light_response.set_ramp_texture(ramp_texture, is_half_lambert);
	}

	//==============================================================================
	/// 줄 꼴을 받는 램프 텍스처 설정. (ToonLightResponse::set_ramp_texture_with_options, 여러 줄과 반사 줄)
	///
	/// # 인자
	/// - `ramp_texture`: 램프 텍스처나 None.
	/// - `is_half_lambert`: x 를 반 램버트로 셀지. (원본 기본 true)
	/// - `options`: 줄 꼴. (row_count 확산 줄 수, has_specular_rows 확산 줄 아래에 반사 줄을 같은 수만큼 두었는지)
	//==============================================================================
	pub fn set_ramp_texture_with_options(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool, options: ToonRampTextureOptions) {
		self.light_response.set_ramp_texture_with_options(ramp_texture, is_half_lambert, options);
	}

	//==============================================================================
	/// 램프 텍스처의 줄 꼴 반환. (set_ramp_texture 로 주었으면 줄 하나)
	///
	/// # 돌려줌
	/// 줄 꼴.
	//==============================================================================
	pub fn get_ramp_texture_options(&self) -> ToonRampTextureOptions {
		self.light_response.get_ramp_texture_options()
	}

	//==============================================================================
	/// 반사 램프 설정. (칸마다 자리, 선형 색, 부드러움, 칸은 2 ~ TOON_MAXIMUM_SPECULAR_RAMP_STEPS, 둘보다 적으면 비운다, ToonLightResponse::set_specular_ramp)
	///
	/// # 인자
	/// - `specular_ramp`: 반사 램프.
	//==============================================================================
	pub fn set_specular_ramp(&mut self, specular_ramp: ToonSpecularRamp) {
		self.light_response.set_specular_ramp(specular_ramp);
	}

	//==============================================================================
	/// 반사 램프 끄기. (ToonLightResponse::clear_specular_ramp)
	//==============================================================================
	pub fn clear_specular_ramp(&mut self) {
		self.light_response.clear_specular_ramp();
	}

	//==============================================================================
	/// 반사 램프 반환. (칸이 비면 없음)
	///
	/// # 돌려줌
	/// 반사 램프.
	//==============================================================================
	pub fn get_specular_ramp(&self) -> &ToonSpecularRamp {
		self.light_response.get_specular_ramp()
	}

	//==============================================================================
	/// 램프 텍스처 반환. (없으면 None)
	///
	/// # 돌려줌
	/// 램프 텍스처. (없으면 None)
	//==============================================================================
	pub fn get_ramp_texture(&self) -> Option<GlTexture> {
		self.light_response.get_ramp_texture()
	}

	//==============================================================================
	/// 빛 꼴 설정.
	///
	/// # 인자
	/// - `light_model`: 빛 꼴. (is_energy_normalized)
	//==============================================================================
	pub fn set_light_model(&mut self, light_model: ToonLightModel) {
		self.light_response.set_light_model(light_model);
	}

	//==============================================================================
	/// 빛 꼴 반환.
	///
	/// # 돌려줌
	/// 빛 꼴. (is_energy_normalized)
	//==============================================================================
	pub fn get_light_model(&self) -> ToonLightModel {
		self.light_response.get_light_model()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 그림자를 드리우는 점광만 아틀라스 빛으로 넘기고, 빛 색 쓰기는 기본이 모두 켬인지.
	//==============================================================================
	#[test]
	fn shadow_light_sources_and_color_usage() {
		let mut light_set = ToonLightSet::new();
		light_set.set_point_lights(&[
			ToonPointLight { position: [1.0, 2.0, 3.0], range: 4.0, ..ToonPointLight::default() },
			ToonPointLight { position: [0.0, 3.0, 0.0], range: 6.0, direction: Some([0.0, -1.0, 0.0]), outer_cone_angle: 0.5, casts_shadow: true, shadow_near: Some(0.0), ..ToonPointLight::default() },
		]);
		let light_source_list = light_set.read_shadow_light_sources();
		assert_eq!(light_source_list.len(), 2);
		assert!(!light_source_list[0].casts_shadow);
		assert!(light_source_list[1].casts_shadow);
		assert!(light_source_list[1].shadow_near.unwrap() > 0.0);
		let usage = light_set.get_light_color_usage();
		assert!(usage.base && usage.shade && usage.highlight && usage.rim && usage.shade_rim && usage.matcap && usage.angel_ring && usage.outline);
		light_set.set_light_color_usage(ToonLightColorUsage { outline: false, ..ToonLightColorUsage::default() });
		assert!(!light_set.get_light_color_usage().outline);
		light_set.set_shade_rim_light([0.2, 0.3, 0.6], 2.5);
		assert_eq!(light_set.get_shade_rim_light().power, 2.5);
		assert!(light_set.is_light_intensity_limited());
		light_set.set_light_intensity_limited(false);
		assert!(!light_set.is_light_intensity_limited());
		assert!(!light_set.clone().is_light_intensity_limited());
	}

	//==============================================================================
	/// 그늘 셋, 회색 칸, 고른 칸이 램프 칸을 바르게 짓고 판 번호가 오르는지.
	//==============================================================================
	#[test]
	fn shade_ramp_presets_follow_limits() {
		let mut light_set = ToonLightSet::new();
		assert_eq!(light_set.get_shade_ramp().positions, vec![0.0, 0.5]);
		assert!(light_set.get_shade_ramp().is_half_lambert);
		let first_version = light_set.get_version();
		light_set.set_shade(ToonShade { second_step: 0.2, ..ToonShade::default() });
		assert_eq!(light_set.get_shade_ramp().positions, vec![0.0, 0.2, 0.5]);
		assert_eq!(light_set.get_shade_ramp().colors[2], [1.0; 3]);
		assert!(light_set.get_version() > first_version);
		light_set.set_band_ramp(&[0.25, 0.5, 0.75], &[0.3725, 0.6471, 0.8627, 1.0], true);
		assert_eq!(light_set.get_shade_ramp().positions, vec![0.0, 0.25, 0.5, 0.75]);
		assert_eq!(light_set.get_shade_ramp().colors[1], [0.6471; 3]);
		light_set.set_band_ramp(&[0.5], &[0.2, 0.6, 1.0], false);
		assert_eq!(light_set.get_shade_ramp().positions, vec![0.0, 0.5, 1e9]);
		light_set.set_band_count(3);
		assert_eq!(light_set.get_shade_ramp().positions.len(), 4);
		assert!((light_set.get_shade_ramp().positions[1] - 0.5 / 3.0).abs() < 0.0001);
		light_set.set_band_count(0);
		assert!(light_set.get_shade_ramp().positions.is_empty());
	}

	//==============================================================================
	/// 점광이 상한과 한도를 따르고 스포트라이트 방향을 길이 1 로 맞추는지.
	//==============================================================================
	#[test]
	fn point_lights_follow_limits_and_spots() {
		let mut light_set = ToonLightSet::new();
		let point_light_list = vec![ToonPointLight { range: -1.0, direction: Some([0.0, -2.0, 0.0]), ..ToonPointLight::default() }; 10];
		light_set.set_point_lights(&point_light_list);
		assert_eq!(light_set.get_point_lights().len(), 10);
		assert_eq!(light_set.get_point_light_count(), TOON_MAXIMUM_POINT_LIGHTS);
		assert_eq!(light_set.get_point_lights()[0].range, 0.0);
		assert_eq!(light_set.get_point_lights()[0].direction, Some([0.0, -1.0, 0.0]));
		light_set.set_point_light_limit(4);
		assert_eq!(light_set.get_point_light_count(), 4);
		assert_ne!(ToonLightSet::new().get_id(), light_set.get_id());
	}
}
