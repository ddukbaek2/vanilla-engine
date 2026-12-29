//==============================================================================
//! 장면 빛. (vanilla.js graphics3d/lightenvironment.js 의 LightEnvironment, 한 조명 체계)
//! - 재질 종류와 상관없이 장면이 드는 빛이다. 장면 빛은 장면 것이고 빛에 어떻게 반응할지는 재질 것이다. (툰의 그늘 램프, 림, 하이라이트는 ToonLightResponse)
//!   지금은 ToonLightSet 이 이 장면 빛 하나와 툰 빛 반응 하나를 쥐는 겉이고, 툰 렌더러가 그 겉에서 이것을 꺼내 읽는다.
//! - 해(주광): 방향(sun_direction)은 빛이 나아가는 쪽이다. 면에서 해 쪽을 가리키는 방향의 반대다. (위에서 내리쬐면 [0, -1, 0]) 그림자를 받는다.
//! - 바탕빛: 하늘색과 땅색을 노멀의 위아래(N.y x 0.5 + 0.5)로 섞는다. (반구 빛, IndirectMode::Hemisphere)
//! - 채움 빛(fill): 그림자를 받지 않는 둘째 방향광. 방향의 뜻은 해와 같다. 기본 색 0 이면 없다.
//! - 점광과 스포트라이트: 장면에 LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS 까지, 물체 하나에는 닿는 빛 가운데 센 것부터 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 까지. (ToonPointLight, 툰에서 먼저 쓴 이름이고 모든 셰이딩 모형이 같은 빛을 받는다)
//!   감쇠는 창 x 거리 감쇠다. 창은 range 가 0 보다 크면 (1 - (거리 / range)^range_exponent) 를 0 ~ 1 로 막아 제곱, 0 이면 1. 거리 감쇠는 decay 가 0 보다 크면 1 / max(거리^decay, 0.01), 0 이면 1.
//!   casts_shadow 가 true 인 빛은 ShadowAtlas::update_lights(read_shadow_light_sources()) 가 그림자 칸을 준다. (점광은 큐브 여섯 면, 스포트라이트는 원근 한 칸)
//!   direction(빛이 나아가는 쪽)이 있으면 스포트라이트다. 각 감쇠는 glTF KHR_lights_punctual 꼴로 clamp(cos 각 x scale + offset, 0, 1) 의 제곱이다.
//!   받는 몫은 감싸기(wrap) (dot(N, L) + wrap) / (1 + wrap) 이다. (0 이면 램버트, GPU Gems 1 의 wrap lighting)
//! - 점광 수의 한도: 품질 항목 PointLightLimit 을 따른다. (유니티 URP 의 Per Object Limit, set_point_light_limit 을 부르면 따르지 않는다)
//!   장면의 점광이 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 이하면 앞에서부터 한도까지 모든 물체가 같은 빛을 받는다. 그보다 많으면 물체(인스턴스)마다 닿는 빛을 골라 센 것부터 한도까지 받는다.
//!   세기는 밝기 x 범위 창 x 거리 감쇠를 물체의 경계 구로 셈한 것이다. range 를 주어야 멀리 있는 빛을 거르고, 빛이 물체에서 멀어질 때 밝기가 0 이 된 뒤에 빠진다.
//!   지형 조각, 바닥 평면, 영구 인스턴스 버퍼는 통째로 물체 하나다. 한 물체에 한도보다 많은 빛이 닿으면 약한 빛이 빠져 이웃 물체와의 경계에서 밝기가 갈릴 수 있다. (작게 나누거나 range 를 줄인다)
//! - 색은 모두 선형 색이다. (HDR 이면 1 을 넘어도 된다)
//! - 고치면 판 번호(get_version)가 오른다. (품질 따름이 &self 로 한도를 바꿀 때도 올라 Cell)
//! - 받는 그림자: 해 그림자 판(ShadowMap)과 점광, 스포트라이트 그림자 아틀라스(ShadowAtlas)를 세기와 함께 쥔다. (set_shadow_map, set_shadow_atlas)
//!   판과 아틀라스는 부르는 쪽이 짓고 그리고 지운다. 바꾸면 빛 판 번호(get_version)가 아니라 그림자 판 번호(get_shadow_version)가 오른다. (빛 값을 다시 올리지 않는다)
//!   렌더러는 기본 빛 묶음의 장면 빛에서 프레임마다 하나를 읽는다. (ToonRenderer::set_shadow, set_local_shadows 는 이것을 고치는 겉, 그리기마다 준 빛 묶음의 받는 그림자는 읽지 않는다)
//!   원본은 판 객체를 쥐고 러스트는 판이 나눠 주는 판 자리(해상도를 바꿔 다시 지은 것을 알아봄)와 받을 때 읽은 값(빛 행렬, 치우침, 아틀라스 칸)을 쥔다.
//! - 안개(set_fog): 카메라에서의 거리로 색을 섞는다. 안개를 받는 재질(MaterialBase::get_receives_fog)이 메시 꼴 셰이더를 든 것(LitMaterial, UnlitMaterial)이면 받는다. 기본은 없다.
//! - 환경(set_environment_map): 장면을 둘러싼 빛이다. (EnvironmentMap, .hdr 그림이나 여섯 장이나 절차 하늘) 받으면 LitMaterial 의 바탕빛이 하늘과 땅 반구 대신 환경의 구면 조화 함수가 되고, 거칠기마다 거른 환경을 비춘다.
//!   돌림(set_environment_rotation, 가로 각), 노출(set_environment_exposure), 반사 세기(set_reflection_intensity)는 장면 빛의 값이다. 노출은 바탕빛과 반사와 배경 하늘에 같이 걸린다.
//!   반사는 품질 항목 EnvironmentReflection 을 따른다. (set_reflection_enabled 를 부르면 따르지 않는다) 끄거나 아직 짓는 중이면 반사 방향의 바탕빛으로 대신한다.
//!   툰은 빛 반응에서 고른 것(ToonLightResponse::set_environment_diffuse)만 바탕빛으로 받는다. 재질이 간접광 받는 길을 Hemisphere 로 정하면(MaterialBase::set_receives_indirect) 그 재질의 바탕빛은 반구 그대로다.
//!   환경맵은 렌더러의 기본 빛 묶음이 받은 것을 프레임 시작에 짓는다. 그리기마다 준 빛 묶음의 환경맵은 EnvironmentMap::build 나 update 로 먼저 짓는다.
//! - 배경 하늘(set_sky_visible): 환경을 배경으로 그린다. 불투명한 것 다음, 비치는 것 앞에 가장 먼 깊이로 그린다. (DrawQueue3D 가 저절로, 바로 그릴 때는 ToonRenderer::draw_sky)
//!   흐림(set_sky_blur)은 0 이면 원본 그대로 또렷하고 1 이면 가장 거친 반사만큼 흐리다.
//! - 환경의 값을 고치면 빛 판 번호가 아니라 환경 판 번호(get_environment_version)가 오른다.
//! - 반사 프로브(set_reflection_probes): 상자 구역 안의 물체가 비추는 그 자리의 둘레다. (ReflectionProbeGroup) 구역 밖과 두 프로브가 남긴 몫은 환경이고, 환경맵이 없으면 하늘과 땅 반구다.
//!   반사를 끄면(품질 낮음의 EnvironmentReflection) 프로브도 비추지 않는다. 화소마다 섞기와 상자 투영은 품질 항목 ReflectionProbeBlending, ReflectionProbeBoxProjection 을 따른다. (set_reflection_probe_blending, set_reflection_probe_box_projection 을 부르면 따르지 않는다)
//! - 라이트 프로브(set_light_probes): 격자에 담은 자리마다의 바탕빛이다. (LightProbeGroup) 있으면 LitMaterial 의 바탕빛이 환경이나 반구 대신 물체 자리의 프로브가 된다. 재질의 IndirectSource 가 Hemisphere 나 Environment 면 받지 않는다.
//!   툰은 빛 반응에서 고른 것(ToonLightResponse::set_light_probe_diffuse)만 받는다.
//! - 라이트맵(set_lightmaps): 굽는 도구(tools/lightbaker)가 낸 구운 빛의 목록이다. (Lightmap) 그리기 꼴의 lightmap_index 가 목록의 자리, lightmap_scale_offset 이 그 안의 자리이고, 두 번째 UV 로 읽는다.
//!   LitMaterial 은 바탕빛이 반구나 환경이나 프로브 대신 라이트맵이 된다. 재질의 IndirectSource 가 Auto 나 Lightmap 일 때다. 툰은 빛 반응에서 고른 것(ToonLightResponse::set_lightmap_diffuse)만 받는다.
//!   방향 라이트맵과 쌍삼차 읽기는 품질 항목 LightmapDirectional, LightmapBicubic 을 따른다. (set_lightmap_directional, set_lightmap_bicubic 을 부르면 따르지 않는다)
//! - 빛마다의 굽기 꼴(LightBakeMode): Realtime 은 굽지 않는 빛, Mixed 는 간접만 굽고 직접은 실시간인 빛, Baked 는 직접까지 구운 빛이다. (해는 set_sun_bake_mode, 채움 빛은 set_fill_bake_mode, 점광은 bake_mode 칸)
//!   Baked 인 빛은 구운 것을 받는 그리기(라이트맵이나 라이트 프로브)에서 빠진다. (라이트맵과 프로브에 이미 들어 있어 두 번 더하지 않는다) 구운 것을 받지 않는 그리기는 실시간으로 비춘다.
//!
//! # 예제
//! 해와 반구 바탕빛, 채움 빛, 스포트라이트 하나를 건 장면 빛
//! ```rust
//! use vanilla::{LightEnvironment, ToonPointLight};
//!
//! let mut light_environment = LightEnvironment::new();
//! light_environment.set_light([-0.4, -1.0, -0.3], [0.85, 0.82, 0.78], [0.3, 0.33, 0.42], [0.16, 0.15, 0.14]);
//! light_environment.set_fill_light([0.5, -0.2, 0.6], [0.12, 0.14, 0.2]);
//! light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0, 0.8, 0.6], intensity: 3.0, range: 6.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.3, outer_cone_angle: 0.6, ..ToonPointLight::default() }]);
//! assert_eq!(light_environment.get_point_light_count(), 1);
//! ```
//==============================================================================
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::core::qualitysettings::QualityItem;
use crate::core::reachableprogram::{branch_states, read_switch_values};
use crate::graphics3d::environmentmap::EnvironmentMap;
use crate::graphics3d::lightmap::Lightmap;
use crate::graphics3d::lightprobegroup::LightProbeGroup;
use crate::graphics3d::reflectionprobe::ReflectionProbeGroup;
use crate::graphics3d::sphericalharmonics::{read_irradiance_vector_scale_list, rotate_irradiance_vectors};
use crate::graphics3d::shader::IndirectMode;
use crate::graphics3d::shadowmap::{read_point_light_shadow_near, ReceivedAtlasValues, ReceivedShadowValues, ShadowAtlas, ShadowAtlasLightSource, ShadowMap, ShadowTarget};

/// 한 그리기에 받는 점광과 스포트라이트 수의 상한. (셰이더의 유니폼 배열 크기, 모든 셰이딩 모형이 같다)
pub const LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS: usize = 8;

/// 장면 빛 하나가 드는 점광과 스포트라이트 수의 상한. (넘는 것은 버린다)
/// - 물체 하나에는 그 물체에 닿는 빛 가운데 센 것부터 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 개까지 걸린다.
///
/// # 예제
/// 장면에 등 백 개 걸기
/// ```rust
/// use vanilla::{LightEnvironment, ToonPointLight, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS};
///
/// let point_light_list: Vec<ToonPointLight> = (0..100).map(|index| ToonPointLight { position: [(index % 10) as f64 * 4.0, 2.0, (index / 10) as f64 * 4.0], color: [1.0, 0.8, 0.6], intensity: 2.0, range: 5.0, ..ToonPointLight::default() }).collect();
/// let mut light_environment = LightEnvironment::new();
/// light_environment.set_point_lights(&point_light_list);
/// assert_eq!(light_environment.get_point_lights().len(), 100);
/// assert_eq!(light_environment.get_point_light_count(), LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS);
/// assert_eq!(LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS, 512);
/// ```
pub const LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS: usize = 512;

/// 장면 빛마다 다른 번호를 주는 셈. (0 은 쓰지 않는다)
static NEXT_LIGHT_ENVIRONMENT_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 빛의 굽기 꼴. (원본 LightBakeMode, 라이트맵과 라이트 프로브를 굽는 도구가 무엇을 굽고, 구운 것을 받는 그리기가 무엇을 빼는지 정한다)
///
/// # 예제
/// 방 안의 등을 통째로 굽기
/// ```
/// use vanilla::{LightBakeMode, LightEnvironment, ToonPointLight};
///
/// let mut light_environment = LightEnvironment::new();
/// light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 2.5, 0.0], bake_mode: LightBakeMode::Baked, ..ToonPointLight::default() }]);
/// assert_eq!(light_environment.get_point_lights()[0].bake_mode, LightBakeMode::Baked);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LightBakeMode {
	/// 굽지 않는다. (처음 값, 움직이거나 켜고 끄는 빛, 유니티 Realtime, 언리얼 Movable)
	#[default]
	Realtime,
	/// 튕긴 빛만 굽는다. 직접 빛과 그림자는 실시간이다. (유니티 Mixed 의 Baked Indirect, 언리얼 Stationary, 고도 Dynamic)
	Mixed,
	/// 직접 빛까지 굽는다. 구운 것을 받는 그리기에는 실시간으로 더하지 않는다. (유니티 Baked, 언리얼 Static)
	Baked,
}

impl LightBakeMode {
	//==============================================================================
	/// 이름 반환. (구울 장면 자료에 적는 글, 원본 LightBakeMode 의 값과 같다)
	///
	/// # 돌려줌
	/// "realtime", "mixed", "baked" 가운데 하나.
	//==============================================================================
	pub fn get_name(self) -> &'static str {
		match self {
			LightBakeMode::Realtime => {
				"realtime"
			}
			LightBakeMode::Mixed => {
				"mixed"
			}
			LightBakeMode::Baked => {
				"baked"
			}
		}
	}
}

/// 직접 빛까지 구운 빛의 비트 가운데 해와 채움 빛과 점광 여덟의 자리. (원본 BAKED_SUN_BIT, BAKED_FILL_BIT)
pub(crate) const BAKED_SUN_BIT: u32 = 256;
pub(crate) const BAKED_FILL_BIT: u32 = 512;
pub(crate) const BAKED_POINT_LIGHT_MASK: u32 = 255;
/// 물체마다 점광을 고르는 장면에 구운 점광이 있다는 비트. (원본 BAKED_LISTED_POINT_BIT, 빛 올리기의 열쇠로만 쓴다)
const BAKED_LISTED_POINT_BIT: u32 = 1024;

//==============================================================================
/// 점광이나 스포트라이트 하나. (원본 setPointLights 의 객체 하나)
///
/// # 예제
/// 아래를 비추는 스포트라이트 하나
/// ```rust
/// use vanilla::{ToonLightSet, ToonPointLight};
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_point_lights(&[ToonPointLight { position: [0.0, 4.0, 0.0], color: [1.0, 0.9, 0.7], intensity: 4.0, range: 8.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.25, outer_cone_angle: 0.5, ..ToonPointLight::default() }]);
/// assert_eq!(light_set.get_point_lights()[0].direction, Some([0.0, -1.0, 0.0]));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonPointLight {
	/// 월드 자리.
	pub position: [f64; 3],
	/// 선형 색.
	pub color: [f64; 3],
	/// 색에 곱할 세기.
	pub intensity: f64,
	/// 창의 범위. (0 이면 끝없음)
	pub range: f64,
	/// 거리 감쇠 지수. (0 이면 거리 감쇠 없음)
	pub decay: f64,
	/// 창 꼴 지수.
	pub range_exponent: f64,
	/// 감싸기 몫. (0 이면 램버트)
	pub wrap: f64,
	/// 빛이 나아가는 쪽. (Some 이면 스포트라이트)
	pub direction: Option<[f64; 3]>,
	/// 스포트라이트 안쪽 원뿔 반각. (라디안, 여기까지 다 밝다)
	pub inner_cone_angle: f64,
	/// 스포트라이트 바깥 원뿔 반각. (라디안, 여기서 0 이 된다)
	pub outer_cone_angle: f64,
	/// 굽기 꼴. (처음 Realtime)
	pub bake_mode: LightBakeMode,
	/// 그림자를 드리울지. (ShadowAtlas 가 칸을 준다)
	pub casts_shadow: bool,
	/// 그림자의 가까운 거리. (None 이면 0.05 와 range x 0.05 가운데 작은 쪽, 하한은 0.001 과 range x 0.01 가운데 작은 쪽, range 0 은 30 으로 셈, 먼 거리는 range)
	pub shadow_near: Option<f64>,
}

impl Default for ToonPointLight {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonPointLight { position: [0.0; 3], color: [1.0; 3], intensity: 1.0, range: 0.0, decay: 2.0, range_exponent: 4.0, wrap: 0.0, direction: None, inner_cone_angle: 0.0, outer_cone_angle: std::f64::consts::FRAC_PI_4, bake_mode: LightBakeMode::Realtime, casts_shadow: false, shadow_near: None }
	}
}

//==============================================================================
/// 3 수 벡터 길이를 1 로. (길이 0 이면 아래쪽)
//==============================================================================
fn normalize_direction(direction: [f64; 3]) -> [f64; 3] {
	let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
	if length <= 0.0 {
		return [0.0, -1.0, 0.0];
	}
	[direction[0] / length, direction[1] / length, direction[2] / length]
}

//==============================================================================
/// 장면 빛. (머리말 참고)
///
/// # 예제
/// 빛 묶음이 쥔 장면 빛 꺼내 보기
/// ```rust
/// use vanilla::ToonLightSet;
///
/// let mut light_set = ToonLightSet::new();
/// light_set.set_sun_direction([0.0, -1.0, 0.0]);
/// let light_environment = light_set.get_light_environment();
/// assert_eq!(light_environment.get_sun_direction()[1], -1.0);
/// ```
//==============================================================================
#[derive(Debug)]
pub struct LightEnvironment {
	id: u32,
	/// 고친 판. (품질 따름이 &self 로 한도를 바꿀 때도 올라 Cell)
	version: Cell<u64>,
	sun_direction: [f64; 3],
	sun_color: [f64; 3],
	sky_color: [f64; 3],
	ground_color: [f64; 3],
	fill_direction: [f64; 3],
	fill_color: [f64; 3],
	point_light_list: Vec<ToonPointLight>,
	/// 점광 목록을 바꿀 때마다 오르는 번호. (물체마다 점광을 고르는 렌더러가 목록이 그대로인지 본다, 원본은 배열 객체가 같은지 본다)
	point_light_version: u64,
	/// 셰이더에 넣을 점광 수의 한도. (품질 항목 PointLightLimit 을 따르면 그리기 입구에서 &self 로 바뀌어 Cell)
	point_light_limit: Cell<usize>,
	/// 점광 수의 한도가 품질 항목 PointLightLimit 을 따르는지. (처음 따름, set_point_light_limit 을 부르면 끈다)
	is_point_light_limit_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	/// 받을 해 그림자 판. (판과 나눠 드는 값, 없으면 None)
	shadow_map: Option<ReceivedShadowMap>,
	/// 해 그림자 세기.
	shadow_strength: f64,
	/// 받을 점광과 스포트라이트 그림자 아틀라스. (아틀라스와 나눠 드는 값, 없으면 None)
	shadow_atlas: Option<ReceivedShadowAtlas>,
	/// 아틀라스 그림자 세기.
	shadow_atlas_strength: f64,
	/// 받는 그림자를 바꿀 때마다 오르는 번호.
	shadow_version: u64,
	/// 거리 안개. (없으면 None)
	fog: Option<LightFog>,
	/// 받을 환경맵. (없으면 None)
	environment_map: Option<EnvironmentMap>,
	/// 환경맵이 있을 때의 바탕빛 길. (SphericalHarmonics 나 Hemisphere)
	indirect_mode: IndirectMode,
	/// 환경의 가로 돌림. (라디안, 위에서 보아 시계 반대쪽)
	environment_rotation: f64,
	/// 환경의 밝기 배.
	environment_exposure: f64,
	/// 환경 반사의 세기.
	reflection_intensity: f64,
	/// 환경 반사를 읽을지. (품질을 따르면 그리기 입구에서 &self 로 바뀌어 Cell)
	is_reflection_enabled: Cell<bool>,
	/// 환경 반사가 품질 항목 EnvironmentReflection 을 따르는지. (처음 따름, set_reflection_enabled 를 부르면 끈다)
	is_reflection_quality_following: Cell<bool>,
	/// 받을 반사 프로브 무리. (없으면 None)
	reflection_probes: Option<ReflectionProbeGroup>,
	/// 반사 프로브를 화소마다 섞을지. (품질을 따르면 그리기 입구에서 &self 로 바뀌어 Cell)
	is_reflection_probe_blending: Cell<bool>,
	/// 섞기가 품질 항목을 따르는지.
	is_reflection_probe_blending_quality_following: Cell<bool>,
	/// 반사 프로브의 상자 투영을 받을지.
	is_reflection_probe_box_projection: Cell<bool>,
	/// 상자 투영이 품질 항목을 따르는지.
	is_reflection_probe_box_projection_quality_following: Cell<bool>,
	/// 받을 라이트 프로브 무리. (없으면 None)
	light_probes: Option<LightProbeGroup>,
	/// 받을 라이트맵 목록. (그리기 꼴의 lightmap_index 가 자리)
	lightmaps: Vec<Lightmap>,
	/// 방향 라이트맵을 읽을지. (품질을 따르면 그리기 입구에서 &self 로 바뀌어 Cell)
	is_lightmap_directional: Cell<bool>,
	/// 그것이 품질 항목을 따르는지.
	is_lightmap_directional_quality_following: Cell<bool>,
	/// 라이트맵을 쌍삼차로 읽을지.
	is_lightmap_bicubic: Cell<bool>,
	/// 그것이 품질 항목을 따르는지.
	is_lightmap_bicubic_quality_following: Cell<bool>,
	/// 해의 굽기 꼴.
	sun_bake_mode: LightBakeMode,
	/// 채움 빛의 굽기 꼴.
	fill_bake_mode: LightBakeMode,
	/// 장면의 바탕빛을 확산 벡터로 옮긴 것과 그것을 셈한 때의 판 번호(환경, 환경맵, 빛)와 배. (라이트 프로브가 없는 자리의 빛)
	base_irradiance: Cell<Option<([u64; 3], f64, [f64; 36])>>,
	/// 환경을 배경으로 그릴지.
	is_sky_visible: bool,
	/// 배경 하늘의 흐림. (0 ~ 1)
	sky_blur: f64,
	/// 환경의 값을 바꿀 때마다 오르는 번호.
	environment_version: u64,
}

//==============================================================================
/// 장면 빛에서 품질이 정하는 값 한 벌. (셰이더 적기가 하나씩 걸어 보며 변형을 고른다, follow_quality_settings 가 거는 것과 같은 항목)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LightQualityState {
	point_light_limit: usize,
	is_reflection_enabled: bool,
	is_reflection_probe_blending: bool,
	is_reflection_probe_box_projection: bool,
	is_lightmap_directional: bool,
	is_lightmap_bicubic: bool,
}

//==============================================================================
/// 거리 안개. (LightEnvironment::set_fog)
///
/// # 예제
/// ```rust
/// use vanilla::{LightEnvironment, LightFog};
///
/// let mut light_environment = LightEnvironment::new();
/// light_environment.set_fog([0.62, 0.72, 0.86], 25.0, 80.0);
/// assert_eq!(light_environment.get_fog(), Some(LightFog { color: [0.62, 0.72, 0.86], start_distance: 25.0, end_distance: 80.0 }));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightFog {
	/// 안개 색. (선형)
	pub color: [f64; 3],
	/// 안개가 시작하는 거리.
	pub start_distance: f64,
	/// 안개에 다 묻히는 거리.
	pub end_distance: f64,
}

//==============================================================================
/// 받은 해 그림자 판. (원본은 ShadowMap 객체를 쥔다, 러스트는 판과 나눠 드는 두 값을 쥐어 판이 바뀐 것을 그대로 읽는다)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct ReceivedShadowMap {
	/// 판 자리. (깊이 텍스처, 해상도, 캐릭터 칸 한 변)
	pub(crate) target: Rc<Cell<ShadowTarget>>,
	/// 받는 값. (두 칸의 빛 행렬과 바탕, 치우침, 빛 각반지름, 바뀔 때마다 오르는 번호)
	pub(crate) received: Rc<RefCell<ReceivedShadowValues>>,
}

impl ReceivedShadowMap {
	//==============================================================================
	/// 판과 나눠 드는 값 쥐기. (장면 빛과 스킨 모형 렌더러의 set_shadow 가 같이 쓴다)
	//==============================================================================
	pub(crate) fn new(shadow_map: &ShadowMap) -> ReceivedShadowMap {
		ReceivedShadowMap { target: shadow_map.get_shared_target(), received: shadow_map.get_shared_received() }
	}
}

//==============================================================================
/// 받은 점광과 스포트라이트 그림자 아틀라스. (원본은 ShadowAtlas 객체를 쥔다, 러스트는 아틀라스와 나눠 드는 두 값을 쥔다)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct ReceivedShadowAtlas {
	/// 판 자리. (깊이 텍스처, 해상도)
	pub(crate) target: Rc<Cell<ShadowTarget>>,
	/// 받는 값. (빛과 칸 나눔, 바뀔 때마다 오르는 번호)
	pub(crate) received: Rc<RefCell<ReceivedAtlasValues>>,
}

impl Default for LightEnvironment {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		LightEnvironment::new()
	}
}

//==============================================================================
/// 복제. (값은 같고 번호는 새로, 렌더러가 두 장면 빛을 같은 것으로 보지 않게)
//==============================================================================
impl Clone for LightEnvironment {
	//==============================================================================
	/// 복제. (값은 같고 번호는 새로)
	//==============================================================================
	fn clone(&self) -> Self {
		LightEnvironment {
			id: NEXT_LIGHT_ENVIRONMENT_ID.fetch_add(1, Ordering::Relaxed),
			version: self.version.clone(),
			sun_direction: self.sun_direction,
			sun_color: self.sun_color,
			sky_color: self.sky_color,
			ground_color: self.ground_color,
			fill_direction: self.fill_direction,
			fill_color: self.fill_color,
			point_light_list: self.point_light_list.clone(),
			point_light_version: self.point_light_version,
			point_light_limit: self.point_light_limit.clone(),
			is_point_light_limit_quality_following: self.is_point_light_limit_quality_following.clone(),
			applied_quality_change_serial: self.applied_quality_change_serial.clone(),
			shadow_map: self.shadow_map.clone(),
			shadow_strength: self.shadow_strength,
			shadow_atlas: self.shadow_atlas.clone(),
			shadow_atlas_strength: self.shadow_atlas_strength,
			shadow_version: self.shadow_version,
			fog: self.fog,
			environment_map: self.environment_map.clone(),
			indirect_mode: self.indirect_mode,
			environment_rotation: self.environment_rotation,
			environment_exposure: self.environment_exposure,
			reflection_intensity: self.reflection_intensity,
			is_reflection_enabled: self.is_reflection_enabled.clone(),
			is_reflection_quality_following: self.is_reflection_quality_following.clone(),
			reflection_probes: self.reflection_probes.clone(),
			is_reflection_probe_blending: self.is_reflection_probe_blending.clone(),
			is_reflection_probe_blending_quality_following: self.is_reflection_probe_blending_quality_following.clone(),
			is_reflection_probe_box_projection: self.is_reflection_probe_box_projection.clone(),
			is_reflection_probe_box_projection_quality_following: self.is_reflection_probe_box_projection_quality_following.clone(),
			light_probes: self.light_probes.clone(),
			lightmaps: self.lightmaps.clone(),
			is_lightmap_directional: self.is_lightmap_directional.clone(),
			is_lightmap_directional_quality_following: self.is_lightmap_directional_quality_following.clone(),
			is_lightmap_bicubic: self.is_lightmap_bicubic.clone(),
			is_lightmap_bicubic_quality_following: self.is_lightmap_bicubic_quality_following.clone(),
			sun_bake_mode: self.sun_bake_mode,
			fill_bake_mode: self.fill_bake_mode,
			base_irradiance: Cell::new(None),
			is_sky_visible: self.is_sky_visible,
			sky_blur: self.sky_blur,
			environment_version: self.environment_version,
		}
	}
}

impl LightEnvironment {
	//==============================================================================
	/// 다른 장면 빛의 값을 모두 베끼기. (값과 품질 따름, 그림자 판과 환경맵과 프로브와 라이트맵은 같은 것을 함께 쓴다)
	/// - 물체마다 조금 다른 빛을 줄 때, 장면 빛을 베낀 뒤 다른 값만 고친다. 번호는 그대로이고 빛, 그림자, 환경의 판 번호가 오른다.
	///
	/// # 인자
	/// - `source`: 베낄 장면 빛. (고치지 않는다)
	///
	/// # 예제
	/// 장면 빛을 베껴 하늘색만 바꾸기
	/// ```rust
	/// use vanilla::LightEnvironment;
	///
	/// let mut scene_light = LightEnvironment::new();
	/// scene_light.set_light([0.0, -1.0, 0.0], [1.0, 0.9, 0.8], [0.3, 0.3, 0.4], [0.1, 0.1, 0.1]);
	/// let mut object_light = LightEnvironment::new();
	/// object_light.copy_from(&scene_light);
	/// object_light.set_light(object_light.get_sun_direction(), object_light.get_sun_color(), [0.5, 0.2, 0.2], object_light.get_ground_color());
	/// assert_eq!(object_light.get_sun_color()[1], 0.9);
	/// assert_eq!(scene_light.get_sky_color()[0], 0.3);
	/// ```
	//==============================================================================
	pub fn copy_from(&mut self, source: &LightEnvironment) {
		let (id, version, shadow_version, environment_version) = (self.id, self.version.get(), self.shadow_version, self.environment_version);
		let point_light_version = self.point_light_version.max(source.point_light_version) + 1;
		*self = source.clone();
		self.id = id;
		self.point_light_version = point_light_version;
		self.version.set(version.max(source.version.get()) + 1);
		self.shadow_version = shadow_version.max(source.shadow_version) + 1;
		self.environment_version = environment_version.max(source.environment_version) + 1;
	}

	//==============================================================================
	/// 생성. (기본은 비스듬히 내리쬐는 따뜻한 해, 서늘한 하늘과 어두운 땅의 반구 바탕빛)
	///
	/// # 돌려줌
	/// 새 장면 빛. (번호는 장면 빛마다 다르다)
	//==============================================================================
	pub fn new() -> LightEnvironment {
		LightEnvironment {
			id: NEXT_LIGHT_ENVIRONMENT_ID.fetch_add(1, Ordering::Relaxed),
			version: Cell::new(0),
			sun_direction: [-0.4, -1.0, -0.3],
			sun_color: [0.84, 0.8, 0.74],
			sky_color: [0.3, 0.33, 0.42],
			ground_color: [0.17, 0.16, 0.15],
			fill_direction: [0.0, -1.0, 0.0],
			fill_color: [0.0; 3],
			point_light_list: Vec::new(),
			point_light_version: 0,
			point_light_limit: Cell::new(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS),
			is_point_light_limit_quality_following: Cell::new(true),
			applied_quality_change_serial: Cell::new(None),
			shadow_map: None,
			shadow_strength: 0.6,
			shadow_atlas: None,
			shadow_atlas_strength: 1.0,
			shadow_version: 0,
			fog: None,
			environment_map: None,
			indirect_mode: IndirectMode::SphericalHarmonics,
			environment_rotation: 0.0,
			environment_exposure: 1.0,
			reflection_intensity: 1.0,
			is_reflection_enabled: Cell::new(true),
			is_reflection_quality_following: Cell::new(true),
			reflection_probes: None,
			is_reflection_probe_blending: Cell::new(true),
			is_reflection_probe_blending_quality_following: Cell::new(true),
			is_reflection_probe_box_projection: Cell::new(true),
			is_reflection_probe_box_projection_quality_following: Cell::new(true),
			light_probes: None,
			lightmaps: Vec::new(),
			is_lightmap_directional: Cell::new(true),
			is_lightmap_directional_quality_following: Cell::new(true),
			is_lightmap_bicubic: Cell::new(false),
			is_lightmap_bicubic_quality_following: Cell::new(true),
			sun_bake_mode: LightBakeMode::Realtime,
			fill_bake_mode: LightBakeMode::Realtime,
			base_irradiance: Cell::new(None),
			is_sky_visible: false,
			sky_blur: 0.0,
			environment_version: 0,
		}
	}

	//==============================================================================
	/// 고친 판 올리기.
	//==============================================================================
	fn mark_changed(&self) {
		self.version.set(self.version.get() + 1);
	}

	//==============================================================================
	/// 번호 반환. (장면 빛마다 다르다, 복제하면 새 번호)
	///
	/// # 돌려줌
	/// 장면 빛 번호.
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
		self.version.get()
	}

	//==============================================================================
	/// 해와 바탕빛 설정. (해가 비추는 방향, 해의 색, 하늘색, 땅색, 모두 선형)
	///
	/// # 인자
	/// - `sun_direction`: 빛이 나아가는 쪽. [x, y, z]
	/// - `sun_color`: 해의 선형 색과 세기. [r, g, b]
	/// - `sky_color`: 위를 보는 면의 바탕빛. [r, g, b]
	/// - `ground_color`: 아래를 보는 면의 바탕빛. [r, g, b]
	///
	/// # 예제
	/// 저녁 해와 붉은 하늘
	/// ```rust
	/// use vanilla::LightEnvironment;
	///
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_light([-0.8, -0.3, 0.2], [1.0, 0.62, 0.4], [0.42, 0.3, 0.36], [0.12, 0.1, 0.1]);
	/// println!("{:?} {:?} {:?}", light_environment.get_sun_color(), light_environment.get_sky_color(), light_environment.get_ground_color());
	/// ```
	//==============================================================================
	pub fn set_light(&mut self, sun_direction: [f64; 3], sun_color: [f64; 3], sky_color: [f64; 3], ground_color: [f64; 3]) {
		self.sun_direction = sun_direction;
		self.sun_color = sun_color;
		self.sky_color = sky_color;
		self.ground_color = ground_color;
		self.mark_changed();
	}

	//==============================================================================
	/// 해가 비추는 방향 설정. (빛이 나아가는 쪽, 면에서 해 쪽 방향이면 부호를 뒤집어 준다)
	/// - 이름이 같은 SkinnedModelRenderer::set_sun_direction(x, y, z)은 반대로 면에서 해 쪽을 받는다.
	///   바꾸는 법: light_environment.set_sun_direction([-x, -y, -z]) 와 skinned_model_renderer.set_sun_direction(x, y, z) 가 같은 해다.
	///
	/// # 인자
	/// - `sun_direction`: [x, y, z] (Vector3 면 `into()` 로 넘긴다)
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.sun_direction = sun_direction;
		self.mark_changed();
	}

	//==============================================================================
	/// 해가 비추는 방향 반환. (ShadowMap::update_light_matrix 에 `into()` 로 넘긴다)
	///
	/// # 돌려줌
	/// [x, y, z]
	//==============================================================================
	pub fn get_sun_direction(&self) -> [f64; 3] {
		self.sun_direction
	}

	//==============================================================================
	/// 해의 색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_sun_color(&self) -> [f64; 3] {
		self.sun_color
	}

	//==============================================================================
	/// 하늘색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_sky_color(&self) -> [f64; 3] {
		self.sky_color
	}

	//==============================================================================
	/// 땅색 반환.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn get_ground_color(&self) -> [f64; 3] {
		self.ground_color
	}

	//==============================================================================
	/// 채움 빛 설정. (빛이 나아가는 방향과 선형 색, 색이 0 이면 없음, 그림자를 받지 않음)
	///
	/// # 인자
	/// - `fill_direction`: 빛이 나아가는 쪽. [x, y, z] (길이 1 로 맞춘다, 길이 0 이면 아래쪽)
	/// - `fill_color`: 선형 [r, g, b].
	//==============================================================================
	pub fn set_fill_light(&mut self, fill_direction: [f64; 3], fill_color: [f64; 3]) {
		self.fill_direction = normalize_direction(fill_direction);
		self.fill_color = fill_color;
		self.mark_changed();
	}

	//==============================================================================
	/// 채움 빛 반환. ((방향, 색))
	///
	/// # 돌려줌
	/// (방향, 색). (방향은 길이 1)
	//==============================================================================
	pub fn get_fill_light(&self) -> ([f64; 3], [f64; 3]) {
		(self.fill_direction, self.fill_color)
	}

	//==============================================================================
	/// 점광과 스포트라이트 설정. (LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS 를 넘는 것은 버린다, 범위와 지수와 각은 0 밑으로 내리지 않고 방향은 길이 1 로)
	/// - LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 보다 많으면 물체마다 닿는 빛 가운데 센 것부터 한도(set_point_light_limit)까지 받는다.
	///
	/// # 인자
	/// - `point_light_list`: 점광과 스포트라이트의 목록. (direction 이 Some 이면 스포트라이트)
	///
	/// # 예제
	/// 점광 둘과 그림자를 드리우는 스포트라이트 하나
	/// ```rust
	/// use vanilla::{LightEnvironment, ToonPointLight};
	///
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_point_lights(&[
	/// 	ToonPointLight { position: [-2.0, 1.0, 0.0], color: [1.0, 0.5, 0.3], intensity: 2.0, range: 4.0, ..ToonPointLight::default() },
	/// 	ToonPointLight { position: [2.0, 1.0, 0.0], color: [0.3, 0.5, 1.0], intensity: 2.0, range: 4.0, ..ToonPointLight::default() },
	/// 	ToonPointLight { position: [0.0, 4.0, 0.0], color: [1.0, 0.95, 0.85], intensity: 4.0, range: 8.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.25, outer_cone_angle: 0.5, casts_shadow: true, ..ToonPointLight::default() },
	/// ]);
	/// assert!(light_environment.get_point_lights()[2].shadow_near.unwrap() > 0.0);
	/// ```
	//==============================================================================
	pub fn set_point_lights(&mut self, point_light_list: &[ToonPointLight]) {
		self.point_light_list = point_light_list
			.iter()
			.take(LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS)
			.map(|point_light| ToonPointLight {
				range: point_light.range.max(0.0),
				decay: point_light.decay.max(0.0),
				range_exponent: point_light.range_exponent.max(0.0001),
				wrap: point_light.wrap.max(0.0),
				direction: point_light.direction.map(normalize_direction),
				inner_cone_angle: point_light.inner_cone_angle.max(0.0),
				outer_cone_angle: point_light.outer_cone_angle.max(0.0001),
				shadow_near: Some(read_point_light_shadow_near(point_light.shadow_near, point_light.range.max(0.0))),
				..*point_light
			})
			.collect();
		self.point_light_version += 1;
		self.mark_changed();
	}

	//==============================================================================
	/// 점광 반환. (설정한 것 그대로, 한도로 자르기 전)
	///
	/// # 돌려줌
	/// set_point_lights 가 채운 꼴의 목록.
	//==============================================================================
	pub fn get_point_lights(&self) -> &[ToonPointLight] {
		&self.point_light_list
	}

	//==============================================================================
	/// 그림자 아틀라스에 줄 빛 꼴 읽기. (점광 목록 차례 그대로, ShadowAtlas::update_lights 에 넘긴다)
	///
	/// # 돌려줌
	/// 점광마다 하나인 그림자 아틀라스 빛 꼴. (자리, 방향, 바깥 원뿔 반각, 범위, 그림자의 가까운 거리, 그림자를 드리울지)
	//==============================================================================
	pub fn read_shadow_light_sources(&self) -> Vec<ShadowAtlasLightSource> {
		self.point_light_list
			.iter()
			.map(|point_light| ShadowAtlasLightSource { position: point_light.position, direction: point_light.direction, outer_cone_angle: point_light.outer_cone_angle, range: point_light.range, shadow_near: point_light.shadow_near, casts_shadow: point_light.casts_shadow })
			.collect()
	}

	//==============================================================================
	/// 셰이더에 넣을 점광 수의 한도 설정. (0 ~ LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, 가벼운 길에서 줄인다)
	/// - 장면의 점광이 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 보다 많으면 물체마다의 한도다. (물체마다 닿는 빛 가운데 센 것부터)
	/// - 부르면 품질 항목 PointLightLimit 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `point_light_limit`: 한도.
	//==============================================================================
	pub fn set_point_light_limit(&mut self, point_light_limit: usize) {
		self.is_point_light_limit_quality_following.set(false);
		self.apply_point_light_limit(point_light_limit);
		self.mark_changed();
	}

	//==============================================================================
	/// 점광 수의 한도 걸기. (따름을 건드리지 않는다, 값이 바뀌었으면 true, 원본 applyPointLightLimit)
	//==============================================================================
	fn apply_point_light_limit(&self, point_light_limit: usize) -> bool {
		let next_point_light_limit = point_light_limit.min(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS);
		let is_changed = next_point_light_limit != self.point_light_limit.get();
		self.point_light_limit.set(next_point_light_limit);
		is_changed
	}

	//==============================================================================
	/// 점광 수의 한도 반환. (원본 getPointLightLimit)
	///
	/// # 돌려줌
	/// 한도. (0 ~ LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS)
	//==============================================================================
	pub fn get_point_light_limit(&self) -> usize {
		self.point_light_limit.get()
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 URP 의 Per Object Limit 를 렌더 파이프라인 애셋에서 받는 꼴)
	/// - 장면 빛이 따르는 항목은 PointLightLimit, EnvironmentReflection, ReflectionProbeBlending, ReflectionProbeBoxProjection, LightmapDirectional, LightmapBicubic 이다. 다른 항목은 무시한다.
	/// - true 면 다음 그리기에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::PointLightLimit)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 점광 수의 한도를 품질 단계에 다시 맡기기
	/// ```rust
	/// use vanilla::{LightEnvironment, QualityItem};
	///
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_point_light_limit(2);
	/// light_environment.set_quality_following(QualityItem::PointLightLimit, true);
	/// assert!(light_environment.is_quality_following(QualityItem::PointLightLimit));
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::PointLightLimit => {
				self.is_point_light_limit_quality_following.set(is_following);
			}
			QualityItem::EnvironmentReflection => {
				self.is_reflection_quality_following.set(is_following);
			}
			QualityItem::ReflectionProbeBlending => {
				self.is_reflection_probe_blending_quality_following.set(is_following);
			}
			QualityItem::ReflectionProbeBoxProjection => {
				self.is_reflection_probe_box_projection_quality_following.set(is_following);
			}
			QualityItem::LightmapDirectional => {
				self.is_lightmap_directional_quality_following.set(is_following);
			}
			QualityItem::LightmapBicubic => {
				self.is_lightmap_bicubic_quality_following.set(is_following);
			}
			_ => {
				return;
			}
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
	/// 따르면 true. (장면 빛이 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::PointLightLimit => {
				self.is_point_light_limit_quality_following.get()
			}
			QualityItem::EnvironmentReflection => {
				self.is_reflection_quality_following.get()
			}
			QualityItem::ReflectionProbeBlending => {
				self.is_reflection_probe_blending_quality_following.get()
			}
			QualityItem::ReflectionProbeBoxProjection => {
				self.is_reflection_probe_box_projection_quality_following.get()
			}
			QualityItem::LightmapDirectional => {
				self.is_lightmap_directional_quality_following.get()
			}
			QualityItem::LightmapBicubic => {
				self.is_lightmap_bicubic_quality_following.get()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 렌더러가 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 걸고, 한도가 바뀌었을 때만 판 번호를 올린다)
	/// - 그리기 옵션으로 받은 빛 묶음은 &ToonLightSet 이라 한도와 판은 Cell 이다. (원본은 객체 안 값을 바로 고친다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		if !self.is_point_light_limit_quality_following.get() && !self.is_reflection_quality_following.get() && !self.is_reflection_probe_blending_quality_following.get() && !self.is_reflection_probe_box_projection_quality_following.get() && !self.is_lightmap_directional_quality_following.get() && !self.is_lightmap_bicubic_quality_following.get() {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		if self.is_point_light_limit_quality_following.get() && self.apply_point_light_limit(quality_values.point_light_limit.max(0) as usize) {
			self.mark_changed();
		}
		if self.is_reflection_quality_following.get() {
			self.is_reflection_enabled.set(quality_values.environment_reflection);
		}
		if self.is_reflection_probe_blending_quality_following.get() {
			self.is_reflection_probe_blending.set(quality_values.reflection_probe_blending);
		}
		if self.is_reflection_probe_box_projection_quality_following.get() {
			self.is_reflection_probe_box_projection.set(quality_values.reflection_probe_box_projection);
		}
		if self.is_lightmap_directional_quality_following.get() {
			self.is_lightmap_directional.set(quality_values.lightmap_directional);
		}
		if self.is_lightmap_bicubic_quality_following.get() {
			self.is_lightmap_bicubic.set(quality_values.lightmap_bicubic);
		}
	}

	//==============================================================================
	/// 지금의 품질 값 한 벌. (셰이더 적기가 값을 걸어 본 뒤 되돌릴 때)
	//==============================================================================
	pub(crate) fn read_quality_state(&self) -> LightQualityState {
		LightQualityState {
			point_light_limit: self.point_light_limit.get(),
			is_reflection_enabled: self.is_reflection_enabled.get(),
			is_reflection_probe_blending: self.is_reflection_probe_blending.get(),
			is_reflection_probe_box_projection: self.is_reflection_probe_box_projection.get(),
			is_lightmap_directional: self.is_lightmap_directional.get(),
			is_lightmap_bicubic: self.is_lightmap_bicubic.get(),
		}
	}

	//==============================================================================
	/// 품질 값 한 벌 걸기. (셰이더 적기만 쓴다, 셰이더에 올릴 값이 아니라 변형을 고르는 셈에만 쓰므로 판 번호를 올리지 않는다)
	//==============================================================================
	pub(crate) fn apply_quality_state(&self, state: &LightQualityState) {
		self.point_light_limit.set(state.point_light_limit);
		self.is_reflection_enabled.set(state.is_reflection_enabled);
		self.is_reflection_probe_blending.set(state.is_reflection_probe_blending);
		self.is_reflection_probe_box_projection.set(state.is_reflection_probe_box_projection);
		self.is_lightmap_directional.set(state.is_lightmap_directional);
		self.is_lightmap_bicubic.set(state.is_lightmap_bicubic);
	}

	//==============================================================================
	/// 품질이 바뀌며 가질 수 있는 값 한 벌의 목록. (셰이더 적기만 쓴다, follow_quality_settings 가 거는 항목마다, 변형을 가르지 못하는 것은 지금 값만)
	///
	/// # 인자
	/// - `is_reflection_read`: 환경 반사와 반사 프로브를 읽는 셰이더인지.
	/// - `has_lightmap`: 라이트맵을 받는 그리기인지.
	//==============================================================================
	pub(crate) fn list_quality_states(&self, is_reflection_read: bool, has_lightmap: bool) -> Vec<LightQualityState> {
		let current = self.read_quality_state();
		let mut state_list = vec![current];
		if self.is_point_light_limit_quality_following.get() {
			branch_states(&mut state_list, &self.list_point_light_limits(), |state, point_light_limit| state.point_light_limit = point_light_limit);
		}
		if is_reflection_read && (self.environment_map.is_some() || self.reflection_probes.is_some()) {
			branch_states(&mut state_list, read_switch_values(self.is_reflection_quality_following.get(), current.is_reflection_enabled), |state, is_enabled| state.is_reflection_enabled = is_enabled);
		}
		if is_reflection_read && self.reflection_probes.is_some() {
			branch_states(&mut state_list, read_switch_values(self.is_reflection_probe_blending_quality_following.get(), current.is_reflection_probe_blending), |state, is_blending| state.is_reflection_probe_blending = is_blending);
			branch_states(&mut state_list, read_switch_values(self.is_reflection_probe_box_projection_quality_following.get(), current.is_reflection_probe_box_projection), |state, is_enabled| state.is_reflection_probe_box_projection = is_enabled);
		}
		if has_lightmap {
			branch_states(&mut state_list, read_switch_values(self.is_lightmap_directional_quality_following.get(), current.is_lightmap_directional), |state, is_enabled| state.is_lightmap_directional = is_enabled);
			branch_states(&mut state_list, read_switch_values(self.is_lightmap_bicubic_quality_following.get(), current.is_lightmap_bicubic), |state, is_enabled| state.is_lightmap_bicubic = is_enabled);
		}
		state_list
	}

	//==============================================================================
	/// 점광 수의 한도 가운데 변형을 가를 수 있는 것. (0 과, 앞에서부터 센 점광들의 꼴이 달라지는 수)
	/// - 셰이더는 점광의 수가 아니라 있는지와, 그 가운데 스포트라이트, 거리 감쇠, 반지름, 구운 빛이 있는지로 갈린다.
	/// - 물체마다 점광을 고르는 장면은 한도가 0 인지로만 갈린다.
	//==============================================================================
	fn list_point_light_limits(&self) -> Vec<usize> {
		if self.point_light_list.len() > LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS {
			return vec![0, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS];
		}
		let mut limit_list = vec![0];
		let mut known_shape = None;
		let mut shape = (false, false, false, false, false);
		for (index, point_light) in self.point_light_list.iter().enumerate() {
			let is_baked = point_light.bake_mode == LightBakeMode::Baked;
			shape = (shape.0 || point_light.direction.is_some(), shape.1 || point_light.decay > 0.0, shape.2 || point_light.range > 0.0, shape.3 || is_baked, shape.4 || !is_baked);
			if known_shape != Some(shape) {
				known_shape = Some(shape);
				limit_list.push(index + 1);
			}
		}
		limit_list
	}

	//==============================================================================
	/// 변형을 고르는 셈이 읽는 장면 빛의 꼴. (셰이더 적기만 쓴다, 같으면 같은 변형들이 나온다)
	//==============================================================================
	pub(crate) fn read_variant_shape(&self) -> impl std::hash::Hash {
		let is_following_list = [&self.is_point_light_limit_quality_following, &self.is_reflection_quality_following, &self.is_reflection_probe_blending_quality_following, &self.is_reflection_probe_box_projection_quality_following, &self.is_lightmap_directional_quality_following, &self.is_lightmap_bicubic_quality_following].map(Cell::get);
		let point_light_shape_list: Vec<_> = self.list_point_light_limits().into_iter().filter(|limit| *limit > 0).map(|limit| {
			let point_light = &self.point_light_list[limit - 1];
			(point_light.direction.is_some(), point_light.decay > 0.0, point_light.range > 0.0, point_light.bake_mode == LightBakeMode::Baked)
		}).collect();
		(
			(is_following_list, self.read_quality_state(), point_light_shape_list, self.read_baked_light_mask(), self.point_light_list.len() > LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS),
			(self.fill_color != [0.0; 3], self.fog.is_some(), self.environment_map.is_some(), self.is_reflection_active(), self.read_active_indirect_mode(), self.indirect_mode),
			(self.reflection_probes.is_some(), self.read_active_reflection_probes().is_some(), self.read_active_light_probes().is_some(), self.light_probes.as_ref().is_some_and(LightProbeGroup::has_baked_lights)),
		)
	}

	//==============================================================================
	/// 셰이더에 넣을 점광 수. (설정한 수와 한도 가운데 작은 것, 점광이 더 많은 장면에서는 물체 하나가 받는 수의 한도)
	///
	/// # 돌려줌
	/// 셰이더에 넣을 점광 수.
	//==============================================================================
	pub fn get_point_light_count(&self) -> usize {
		self.point_light_list.len().min(self.point_light_limit.get())
	}

	//==============================================================================
	/// 물체마다 받을 점광을 고르는 장면인지. (원본 isPointLightListed, 점광이 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 보다 많고 한도가 0 이 아닐 때, 아니면 모든 물체가 같은 점광을 받는다)
	//==============================================================================
	pub(crate) fn is_point_light_listed(&self) -> bool {
		self.point_light_list.len() > LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS && self.point_light_limit.get() > 0
	}

	//==============================================================================
	/// 점광 목록의 판 번호. (set_point_lights 와 copy_from 마다 오른다, 다른 빛 값을 고칠 때는 그대로)
	//==============================================================================
	pub(crate) fn get_point_light_version(&self) -> u64 {
		self.point_light_version
	}

	//==============================================================================
	/// 거리 안개 설정. (카메라에서 start_distance 부터 end_distance 까지 부드럽게 안개 색으로, 원근 카메라에서만)
	/// - 안개를 받는 LitMaterial, UnlitMaterial 이 받는다. ToonMaterial 과 재질 없는 툰 그리기는 받지 않는다. SkinnedModelRenderer 는 자기 안개(set_fog_color, set_fog_range)를 쓴다.
	///
	/// # 인자
	/// - `color`: 안개 색. (선형)
	/// - `start_distance`: 안개가 시작하는 거리.
	/// - `end_distance`: 안개에 다 묻히는 거리.
	///
	/// # 예제
	/// 먼 소품이 하늘색에 묻히게
	/// ```rust
	/// use vanilla::LightEnvironment;
	///
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_fog([0.62, 0.72, 0.86], 25.0, 80.0);
	/// assert_eq!(light_environment.get_fog().unwrap().end_distance, 80.0);
	/// light_environment.clear_fog();
	/// assert!(light_environment.get_fog().is_none());
	/// ```
	//==============================================================================
	pub fn set_fog(&mut self, color: [f64; 3], start_distance: f64, end_distance: f64) {
		self.fog = Some(LightFog { color, start_distance, end_distance });
		self.mark_changed();
	}

	//==============================================================================
	/// 거리 안개 끄기.
	//==============================================================================
	pub fn clear_fog(&mut self) {
		self.fog = None;
		self.mark_changed();
	}

	//==============================================================================
	/// 거리 안개 반환.
	///
	/// # 돌려줌
	/// 안개 색과 거리. (없으면 None)
	//==============================================================================
	pub fn get_fog(&self) -> Option<LightFog> {
		self.fog
	}

	//==============================================================================
	/// 받을 환경맵 설정. (원본 setEnvironmentMap, 환경맵은 부르는 쪽이 짓고 지운다, 손잡이를 나눠 든다)
	///
	/// # 인자
	/// - `environment_map`: 받을 환경맵. (None 이면 하늘과 땅 반구만 받는다)
	///
	/// # 예제
	/// 환경을 반 바퀴 돌리고 어둡게 받기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, LightEnvironment};
	///
	/// fn receive_environment(light_environment: &mut LightEnvironment, environment_map: &EnvironmentMap) {
	/// 	light_environment.set_environment_map(Some(environment_map));
	/// 	light_environment.set_environment_rotation(std::f64::consts::PI);
	/// 	light_environment.set_environment_exposure(0.5);
	/// 	light_environment.set_reflection_intensity(0.8);
	/// 	assert_eq!(light_environment.get_environment_exposure(), 0.5);
	/// }
	/// ```
	//==============================================================================
	pub fn set_environment_map(&mut self, environment_map: Option<&EnvironmentMap>) {
		self.environment_map = environment_map.cloned();
		self.environment_version += 1;
	}

	//==============================================================================
	/// 받을 환경맵 반환.
	///
	/// # 돌려줌
	/// 환경맵. (없으면 None)
	//==============================================================================
	pub fn get_environment_map(&self) -> Option<&EnvironmentMap> {
		self.environment_map.as_ref()
	}

	//==============================================================================
	/// 환경맵이 있을 때의 바탕빛 길 설정. (환경의 구면 조화 함수나 하늘과 땅 반구, 반구로 두면 환경맵은 반사와 배경만 맡는다)
	///
	/// # 인자
	/// - `indirect_mode`: SphericalHarmonics 나 Hemisphere. (다른 값은 무시한다)
	//==============================================================================
	pub fn set_indirect_mode(&mut self, indirect_mode: IndirectMode) {
		if indirect_mode != IndirectMode::SphericalHarmonics && indirect_mode != IndirectMode::Hemisphere {
			return;
		}
		self.indirect_mode = indirect_mode;
		self.environment_version += 1;
	}

	//==============================================================================
	/// 환경맵이 있을 때의 바탕빛 길 반환.
	///
	/// # 돌려줌
	/// 바탕빛 길. (처음 SphericalHarmonics)
	//==============================================================================
	pub fn get_indirect_mode(&self) -> IndirectMode {
		self.indirect_mode
	}

	//==============================================================================
	/// 지금 그리기가 받을 바탕빛 길. (원본 readActiveIndirectMode, 환경맵이 없거나 아직 셈하지 않았으면 반구)
	//==============================================================================
	pub(crate) fn read_active_indirect_mode(&self) -> IndirectMode {
		if self.environment_map.as_ref().is_some_and(|environment_map| environment_map.get_spherical_harmonics().is_some()) { self.indirect_mode } else { IndirectMode::Hemisphere }
	}

	//==============================================================================
	/// 환경의 가로 돌림 설정. (위에서 보아 시계 반대쪽, 바탕빛과 반사와 배경이 같이 돈다)
	///
	/// # 인자
	/// - `rotation`: 각. (라디안)
	//==============================================================================
	pub fn set_environment_rotation(&mut self, rotation: f64) {
		self.environment_rotation = if rotation.is_finite() { rotation } else { 0.0 };
		self.environment_version += 1;
	}

	//==============================================================================
	/// 환경의 가로 돌림 반환.
	///
	/// # 돌려줌
	/// 각. (라디안, 처음 0)
	//==============================================================================
	pub fn get_environment_rotation(&self) -> f64 {
		self.environment_rotation
	}

	//==============================================================================
	/// 환경의 노출 설정. (밝기 배, 바탕빛과 반사와 배경에 같이 곱한다)
	///
	/// # 인자
	/// - `exposure`: 배. (0 이상, 1 이 원본 그대로)
	//==============================================================================
	pub fn set_environment_exposure(&mut self, exposure: f64) {
		self.environment_exposure = if exposure.is_finite() { exposure.max(0.0) } else { 1.0 };
		self.environment_version += 1;
	}

	//==============================================================================
	/// 환경의 노출 반환.
	///
	/// # 돌려줌
	/// 배. (처음 1)
	//==============================================================================
	pub fn get_environment_exposure(&self) -> f64 {
		self.environment_exposure
	}

	//==============================================================================
	/// 환경 반사의 세기 설정. (반사에만 곱한다, 유니티 Reflections 의 Intensity Multiplier)
	///
	/// # 인자
	/// - `intensity`: 세기. (0 이상, 1 이 환경 그대로)
	//==============================================================================
	pub fn set_reflection_intensity(&mut self, intensity: f64) {
		self.reflection_intensity = if intensity.is_finite() { intensity.max(0.0) } else { 1.0 };
		self.environment_version += 1;
	}

	//==============================================================================
	/// 환경 반사의 세기 반환.
	///
	/// # 돌려줌
	/// 세기. (처음 1)
	//==============================================================================
	pub fn get_reflection_intensity(&self) -> f64 {
		self.reflection_intensity
	}

	//==============================================================================
	/// 환경 반사를 읽을지 설정. (부르면 품질 항목 EnvironmentReflection 을 따르지 않는다, set_quality_following 으로 다시 따른다)
	///
	/// # 인자
	/// - `is_enabled`: 읽을지. (끄면 반사 방향의 바탕빛으로 대신한다)
	//==============================================================================
	pub fn set_reflection_enabled(&mut self, is_enabled: bool) {
		self.is_reflection_quality_following.set(false);
		self.is_reflection_enabled.set(is_enabled);
	}

	//==============================================================================
	/// 환경 반사를 읽는지 반환.
	///
	/// # 돌려줌
	/// 읽으면 true. (품질을 따르면 마지막으로 건 값)
	//==============================================================================
	pub fn is_reflection_enabled(&self) -> bool {
		self.is_reflection_enabled.get()
	}

	//==============================================================================
	/// 지금 그리기가 반사 큐브맵을 읽을지. (원본 isReflectionActive, 켜졌고 지은 반사가 있으면)
	//==============================================================================
	pub(crate) fn is_reflection_active(&self) -> bool {
		self.is_reflection_enabled.get() && self.environment_map.as_ref().is_some_and(|environment_map| environment_map.get_reflection_texture().is_some())
	}

	//==============================================================================
	/// 받을 반사 프로브 무리 설정. (무리는 부르는 쪽이 짓고 찍고 지운다, 손잡이를 나눠 든다)
	///
	/// # 인자
	/// - `reflection_probes`: 받을 무리. (None 이면 환경만 비춘다)
	///
	/// # 예제
	/// 반사 프로브를 걸고 화소마다 섞기 끄기
	/// ```rust,no_run
	/// use vanilla::{LightEnvironment, ReflectionProbeGroup};
	///
	/// fn receive_probes(light_environment: &mut LightEnvironment, probe_group: &ReflectionProbeGroup) {
	/// 	light_environment.set_reflection_probes(Some(probe_group));
	/// 	light_environment.set_reflection_probe_blending(false);
	/// 	assert!(!light_environment.is_reflection_probe_blending());
	/// }
	/// ```
	//==============================================================================
	pub fn set_reflection_probes(&mut self, reflection_probes: Option<&ReflectionProbeGroup>) {
		self.reflection_probes = reflection_probes.cloned();
		self.environment_version += 1;
	}

	//==============================================================================
	/// 받을 반사 프로브 무리 반환.
	///
	/// # 돌려줌
	/// 무리. (없으면 None)
	//==============================================================================
	pub fn get_reflection_probes(&self) -> Option<&ReflectionProbeGroup> {
		self.reflection_probes.as_ref()
	}

	//==============================================================================
	/// 지금 그리기가 비출 반사 프로브 무리. (원본 readActiveReflectionProbes, 반사가 켜졌고 찍은 프로브가 있으면, 그 무리를 찍는 동안에는 None)
	//==============================================================================
	pub(crate) fn read_active_reflection_probes(&self) -> Option<&ReflectionProbeGroup> {
		self.reflection_probes.as_ref().filter(|reflection_probes| self.is_reflection_enabled.get() && reflection_probes.is_receivable())
	}

	//==============================================================================
	/// 반사 프로브를 화소마다 섞을지 설정. (부르면 품질 항목 ReflectionProbeBlending 을 따르지 않는다)
	///
	/// # 인자
	/// - `is_blending`: 섞을지. (false 면 물체 가운데가 든 프로브 하나만 온전히 비춘다)
	//==============================================================================
	pub fn set_reflection_probe_blending(&mut self, is_blending: bool) {
		self.is_reflection_probe_blending_quality_following.set(false);
		self.is_reflection_probe_blending.set(is_blending);
	}

	//==============================================================================
	/// 반사 프로브를 화소마다 섞는지 반환.
	///
	/// # 돌려줌
	/// 섞으면 true. (품질을 따르면 마지막으로 건 값)
	//==============================================================================
	pub fn is_reflection_probe_blending(&self) -> bool {
		self.is_reflection_probe_blending.get()
	}

	//==============================================================================
	/// 반사 프로브의 상자 투영을 받을지 설정. (부르면 품질 항목 ReflectionProbeBoxProjection 을 따르지 않는다)
	///
	/// # 인자
	/// - `is_enabled`: 받을지. (true 여도 투영을 끈 프로브는 투영하지 않는다)
	//==============================================================================
	pub fn set_reflection_probe_box_projection(&mut self, is_enabled: bool) {
		self.is_reflection_probe_box_projection_quality_following.set(false);
		self.is_reflection_probe_box_projection.set(is_enabled);
	}

	//==============================================================================
	/// 반사 프로브의 상자 투영을 받는지 반환.
	///
	/// # 돌려줌
	/// 받으면 true. (품질을 따르면 마지막으로 건 값)
	//==============================================================================
	pub fn is_reflection_probe_box_projection(&self) -> bool {
		self.is_reflection_probe_box_projection.get()
	}

	//==============================================================================
	/// 받을 라이트 프로브 무리 설정. (무리는 부르는 쪽이 짓고 찍고 지운다, 손잡이를 나눠 든다)
	///
	/// # 인자
	/// - `light_probes`: 받을 무리. (None 이면 환경이나 반구를 받는다)
	///
	/// # 예제
	/// 방의 라이트 프로브 걸기
	/// ```
	/// use vanilla::{LightEnvironment, LightProbeGroup, LightProbeGroupOptions};
	///
	/// let mut light_environment = LightEnvironment::new();
	/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-2.0, 0.0, -2.0], maximum: [2.0; 3], ..LightProbeGroupOptions::default() });
	/// light_environment.set_light_probes(Some(&light_probes));
	/// assert!(light_environment.get_light_probes().is_some());
	/// ```
	//==============================================================================
	pub fn set_light_probes(&mut self, light_probes: Option<&LightProbeGroup>) {
		self.light_probes = light_probes.cloned();
		self.environment_version += 1;
	}

	//==============================================================================
	/// 받을 라이트 프로브 무리 반환.
	///
	/// # 돌려줌
	/// 무리. (없으면 None)
	//==============================================================================
	pub fn get_light_probes(&self) -> Option<&LightProbeGroup> {
		self.light_probes.as_ref()
	}

	//==============================================================================
	/// 지금 그리기가 받을 라이트 프로브 무리. (원본 readActiveLightProbes, 값이 든 프로브가 있으면, 그 무리를 찍는 동안에는 None)
	//==============================================================================
	pub(crate) fn read_active_light_probes(&self) -> Option<&LightProbeGroup> {
		self.light_probes.as_ref().filter(|light_probes| light_probes.is_receivable())
	}

	//==============================================================================
	/// 받을 라이트맵 목록 설정. (텍스처는 부르는 쪽이 짓고 지운다, 손잡이를 나눠 든다, LightmapBake::get_lightmaps 를 그대로 준다)
	///
	/// # 인자
	/// - `lightmaps`: 라이트맵. (그리기 꼴의 lightmap_index 가 이 목록의 자리, 비면 받지 않는다)
	///
	/// # 예제
	/// 구운 빛 걸기
	/// ```rust,no_run
	/// use vanilla::{GlContext, LightEnvironment, Lightmap};
	///
	/// fn receive_lightmap(gl: &GlContext, light_environment: &mut LightEnvironment) -> Result<(), String> {
	/// 	let lightmap = Lightmap::create_from_pixels(gl, 1, 1, &[0.5, 0.4, 0.3, 1.0], None)?;
	/// 	light_environment.set_lightmaps(&[lightmap]);
	/// 	assert_eq!(light_environment.get_lightmaps().len(), 1);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_lightmaps(&mut self, lightmaps: &[Lightmap]) {
		self.lightmaps = lightmaps.to_vec();
		self.environment_version += 1;
	}

	//==============================================================================
	/// 받을 라이트맵 목록 반환.
	///
	/// # 돌려줌
	/// 목록.
	//==============================================================================
	pub fn get_lightmaps(&self) -> &[Lightmap] {
		&self.lightmaps
	}

	//==============================================================================
	/// 그리기 꼴의 자리로 라이트맵 찾기. (원본 readLightmap, 주지 않았거나 목록에 없으면 None)
	//==============================================================================
	pub(crate) fn read_lightmap(&self, lightmap_index: Option<usize>) -> Option<&Lightmap> {
		self.lightmaps.get(lightmap_index?)
	}

	//==============================================================================
	/// 방향 라이트맵을 읽을지 설정. (부르면 품질 항목 LightmapDirectional 을 따르지 않는다)
	///
	/// # 인자
	/// - `is_enabled`: 읽을지. (true 여도 방향 라이트맵이 없는 것은 색만 읽는다)
	//==============================================================================
	pub fn set_lightmap_directional(&mut self, is_enabled: bool) {
		self.is_lightmap_directional_quality_following.set(false);
		self.is_lightmap_directional.set(is_enabled);
	}

	//==============================================================================
	/// 방향 라이트맵을 읽는지 반환.
	///
	/// # 돌려줌
	/// 읽으면 true. (품질을 따르면 마지막으로 건 값)
	//==============================================================================
	pub fn is_lightmap_directional(&self) -> bool {
		self.is_lightmap_directional.get()
	}

	//==============================================================================
	/// 라이트맵을 쌍삼차로 읽을지 설정. (부르면 품질 항목 LightmapBicubic 을 따르지 않는다)
	///
	/// # 인자
	/// - `is_enabled`: 쌍삼차로 읽을지. (텍셀이 큰 라이트맵의 계단과 마름모 무늬를 지운다)
	//==============================================================================
	pub fn set_lightmap_bicubic(&mut self, is_enabled: bool) {
		self.is_lightmap_bicubic_quality_following.set(false);
		self.is_lightmap_bicubic.set(is_enabled);
	}

	//==============================================================================
	/// 라이트맵을 쌍삼차로 읽는지 반환.
	///
	/// # 돌려줌
	/// 쌍삼차면 true. (품질을 따르면 마지막으로 건 값)
	//==============================================================================
	pub fn is_lightmap_bicubic(&self) -> bool {
		self.is_lightmap_bicubic.get()
	}

	//==============================================================================
	/// 해의 굽기 꼴 설정.
	///
	/// # 인자
	/// - `bake_mode`: 굽기 꼴.
	///
	/// # 예제
	/// 해의 간접광만 굽기
	/// ```
	/// use vanilla::{LightBakeMode, LightEnvironment};
	///
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_sun_bake_mode(LightBakeMode::Mixed);
	/// assert_eq!(light_environment.get_sun_bake_mode(), LightBakeMode::Mixed);
	/// ```
	//==============================================================================
	pub fn set_sun_bake_mode(&mut self, bake_mode: LightBakeMode) {
		self.sun_bake_mode = bake_mode;
		self.mark_changed();
	}

	//==============================================================================
	/// 해의 굽기 꼴 반환.
	///
	/// # 돌려줌
	/// 굽기 꼴. (처음 Realtime)
	//==============================================================================
	pub fn get_sun_bake_mode(&self) -> LightBakeMode {
		self.sun_bake_mode
	}

	//==============================================================================
	/// 채움 빛의 굽기 꼴 설정.
	///
	/// # 인자
	/// - `bake_mode`: 굽기 꼴.
	//==============================================================================
	pub fn set_fill_bake_mode(&mut self, bake_mode: LightBakeMode) {
		self.fill_bake_mode = bake_mode;
		self.mark_changed();
	}

	//==============================================================================
	/// 채움 빛의 굽기 꼴 반환.
	///
	/// # 돌려줌
	/// 굽기 꼴. (처음 Realtime)
	//==============================================================================
	pub fn get_fill_bake_mode(&self) -> LightBakeMode {
		self.fill_bake_mode
	}

	//==============================================================================
	/// 직접 빛까지 구운 빛의 비트. (원본 readBakedLightMask, 구운 것을 받는 그리기가 뺄 빛, 비트 0 ~ 7 은 점광, 비트 8 은 해, 비트 9 는 채움 빛)
	/// - 점광이 LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 보다 많으면 비트 0 ~ 7 은 모두 구웠을 때만 함께 켠다. (일부만 구웠으면 물체마다 고를 때 구운 것을 뺀다, 비트 10 은 구운 점광이 있다는 표시)
	//==============================================================================
	pub(crate) fn read_baked_light_mask(&self) -> u32 {
		let directional_mask = if self.sun_bake_mode == LightBakeMode::Baked { BAKED_SUN_BIT } else { 0 } | if self.fill_bake_mode == LightBakeMode::Baked { BAKED_FILL_BIT } else { 0 };
		if self.point_light_list.len() > LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS {
			let is_baked = |point_light: &ToonPointLight| point_light.bake_mode == LightBakeMode::Baked;
			return directional_mask | if !self.point_light_list.iter().any(is_baked) { 0 } else if self.point_light_list.iter().all(is_baked) { BAKED_LISTED_POINT_BIT | BAKED_POINT_LIGHT_MASK } else { BAKED_LISTED_POINT_BIT };
		}
		self.point_light_list.iter().enumerate().filter(|(_, point_light)| point_light.bake_mode == LightBakeMode::Baked).fold(directional_mask, |mask, (index, _)| mask | 1 << index)
	}

	//==============================================================================
	/// 장면의 바탕빛을 월드 방향의 확산 벡터 아홉으로 읽기. (원본 readBaseIrradianceVectors, 라이트 프로브의 격자 밖과 막힌 자리가 받는 빛, 환경맵의 바탕빛에 돌림과 노출을 건 것이나 hemisphere_scale 을 곱한 반구)
	//==============================================================================
	pub(crate) fn read_base_irradiance_vectors(&self, hemisphere_scale: f64) -> [f64; 36] {
		let harmonics = self.environment_map.as_ref().filter(|_| self.read_active_indirect_mode() == IndirectMode::SphericalHarmonics).and_then(|environment_map| environment_map.get_spherical_harmonics().map(|harmonics| (environment_map.get_version(), harmonics)));
		let version_key = [self.environment_version, harmonics.as_ref().map_or(u64::MAX, |(version, _)| *version), self.version.get()];
		if let Some((_, _, vectors)) = self.base_irradiance.get().filter(|(cached_key, cached_scale, _)| *cached_key == version_key && *cached_scale == hemisphere_scale) {
			return vectors;
		}
		let vectors = match harmonics {
			Some((_, harmonics)) => {
				let scale_list = read_irradiance_vector_scale_list();
				let mut vectors = [0.0; 36];
				for (index, coefficient) in harmonics.get_coefficients().iter().enumerate() {
					for channel in 0..3 {
						vectors[index * 4 + channel] = coefficient[channel] * scale_list[index] * self.environment_exposure;
					}
				}
				rotate_irradiance_vectors(&mut vectors, self.environment_rotation);
				vectors
			}
			None => {
				self.read_ambient_irradiance_vectors(hemisphere_scale)
			}
		};
		self.base_irradiance.set(Some((version_key, hemisphere_scale, vectors)));
		vectors
	}

	//==============================================================================
	/// 환경맵의 확산 바탕빛이 있는지. (없으면 바탕빛은 하늘과 땅 반구다)
	//==============================================================================
	pub(crate) fn has_environment_harmonics(&self) -> bool {
		self.environment_map.as_ref().is_some_and(|environment_map| environment_map.get_spherical_harmonics().is_some())
	}

	//==============================================================================
	/// 환경맵이 없을 때의 바탕빛을 확산 벡터 아홉으로 읽기. (원본 writeAmbientIrradianceVectors, vec4 아홉에 scale 을 곱한 것, 하늘과 땅 반구는 노멀의 y 에 곧은 식이라 앞의 두 벡터로 꼭 맞는다)
	//==============================================================================
	pub(crate) fn read_ambient_irradiance_vectors(&self, scale: f64) -> [f64; 36] {
		let mut values = [0.0; 36];
		for channel in 0..3 {
			values[channel] = (self.sky_color[channel] + self.ground_color[channel]) * 0.5 * scale;
			values[4 + channel] = (self.sky_color[channel] - self.ground_color[channel]) * 0.5 * scale;
		}
		values
	}

	//==============================================================================
	/// 환경을 배경으로 그릴지 설정. (환경맵이 없으면 그리지 않는다)
	///
	/// # 인자
	/// - `is_visible`: 그릴지.
	//==============================================================================
	pub fn set_sky_visible(&mut self, is_visible: bool) {
		self.is_sky_visible = is_visible;
	}

	//==============================================================================
	/// 환경을 배경으로 그리는지 반환.
	///
	/// # 돌려줌
	/// 그리면 true. (처음 false)
	//==============================================================================
	pub fn is_sky_visible(&self) -> bool {
		self.is_sky_visible
	}

	//==============================================================================
	/// 배경 하늘의 흐림 설정. (0 은 원본 그대로, 1 은 거칠기 1 의 반사만큼, 사이는 그 거칠기의 반사)
	///
	/// # 인자
	/// - `blur`: 흐림. (0 ~ 1)
	//==============================================================================
	pub fn set_sky_blur(&mut self, blur: f64) {
		self.sky_blur = if blur.is_finite() { blur.clamp(0.0, 1.0) } else { 0.0 };
	}

	//==============================================================================
	/// 배경 하늘의 흐림 반환.
	///
	/// # 돌려줌
	/// 흐림. (처음 0)
	//==============================================================================
	pub fn get_sky_blur(&self) -> f64 {
		self.sky_blur
	}

	//==============================================================================
	/// 환경 판 번호 반환. (환경맵, 바탕빛 길, 돌림, 노출, 반사 세기를 고칠 때마다 오른다)
	///
	/// # 돌려줌
	/// 환경 판 번호.
	//==============================================================================
	pub fn get_environment_version(&self) -> u64 {
		self.environment_version
	}

	//==============================================================================
	/// 프레임 시작의 환경 짓기. (원본 prepareEnvironment, 렌더러가 부른다, 품질을 먼저 따르고 환경맵이 있으면 짓는다)
	//==============================================================================
	pub(crate) fn prepare_environment(&self, gl: &crate::GlContext) {
		if let Some(environment_map) = self.environment_map.as_ref() {
			self.follow_quality_settings();
			environment_map.prepare_frame(gl, self);
		}
	}

	//==============================================================================
	/// 받을 해 그림자 판 설정. (ShadowMap 이나 None, 세기 0 ~ 1, 그림자 판 번호가 오른다)
	/// - 한 번만 걸면 된다. 판의 빛 행렬이나 치우침, 해상도, 캐릭터 칸을 바꾸면 이 장면 빛을 읽는 렌더러가 다음 프레임을 시작할 때 따라간다.
	///
	/// # 인자
	/// - `shadow_map`: 받을 ShadowMap. (None 이면 해 그림자를 받지 않는다)
	/// - `strength`: 그림자 세기 0 ~ 1. (원본 기본 0.6)
	///
	/// # 예제
	/// 렌더러의 기본 장면 빛에 해 그림자 판 걸기
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, ToonRenderer, Vector3};
	///
	/// fn receive_shadow(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut shadow_map = ShadowMap::new(gl, 512)?;
	/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.3, -1.0, -0.2), 4.0, 0.5, 20.0);
	/// 	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
	/// 	light_environment.set_shadow_map(Some(&shadow_map), 0.8);
	/// 	assert!(light_environment.has_shadow_map());
	/// 	assert_eq!(light_environment.get_shadow_strength(), 0.8);
	/// 	light_environment.set_shadow_map(None, 0.6);
	/// 	shadow_map.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_map(&mut self, shadow_map: Option<&ShadowMap>, strength: f64) {
		self.shadow_map = shadow_map.map(ReceivedShadowMap::new);
		self.shadow_strength = strength;
		self.shadow_version += 1;
	}

	//==============================================================================
	/// 받은 해 그림자 판 반환. (원본 getShadowMap, 판과 나눠 드는 값, 없으면 None)
	//==============================================================================
	pub(crate) fn get_received_shadow_map(&self) -> Option<&ReceivedShadowMap> {
		self.shadow_map.as_ref()
	}

	//==============================================================================
	/// 해 그림자 판을 받는지.
	///
	/// # 돌려줌
	/// 받을 판이 있으면 true.
	//==============================================================================
	pub fn has_shadow_map(&self) -> bool {
		self.shadow_map.is_some()
	}

	//==============================================================================
	/// 해 그림자 세기 반환.
	///
	/// # 돌려줌
	/// set_shadow_map 의 세기. (처음 0.6)
	//==============================================================================
	pub fn get_shadow_strength(&self) -> f64 {
		self.shadow_strength
	}

	//==============================================================================
	/// 받을 점광과 스포트라이트 그림자 아틀라스 설정. (ShadowAtlas 나 None, 세기 0 ~ 1, 그림자 판 번호가 오른다)
	/// - 아틀라스는 이 장면 빛의 점광 목록으로 지은 것이어야 한다. (ShadowAtlas::update_lights(read_shadow_light_sources()))
	/// - 한 번만 걸면 된다. update_lights 로 빛을 옮기거나 칸 나눔과 해상도를 바꾸면 이 장면 빛을 읽는 렌더러가 따라간다. (빛의 자리는 깊이를 마지막으로 그린 때의 것)
	///
	/// # 인자
	/// - `shadow_atlas`: 받을 ShadowAtlas. (None 이면 점광 그림자를 받지 않는다)
	/// - `strength`: 그림자 세기 0 ~ 1. (원본 기본 1)
	///
	/// # 예제
	/// 스포트라이트 그림자 아틀라스를 장면 빛에 걸기
	/// ```rust,no_run
	/// use vanilla::{LightEnvironment, ShadowAtlas, ToonPointLight, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};
	///
	/// fn receive_local_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut light_environment = LightEnvironment::new();
	/// 	light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0, 0.9, 0.8], intensity: 4.0, range: 8.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.3, outer_cone_angle: 0.6, casts_shadow: true, ..ToonPointLight::default() }]);
	/// 	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION)?;
	/// 	shadow_atlas.update_lights(&light_environment.read_shadow_light_sources());
	/// 	let shadow_version = light_environment.get_shadow_version();
	/// 	light_environment.set_shadow_atlas(Some(&shadow_atlas), 0.8);
	/// 	assert!(light_environment.has_shadow_atlas());
	/// 	assert_ne!(light_environment.get_shadow_version(), shadow_version);
	/// 	light_environment.set_shadow_atlas(None, 1.0);
	/// 	shadow_atlas.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_atlas(&mut self, shadow_atlas: Option<&ShadowAtlas>, strength: f64) {
		self.shadow_atlas = shadow_atlas.map(|shadow_atlas| ReceivedShadowAtlas { target: shadow_atlas.get_shared_target(), received: shadow_atlas.get_shared_received() });
		self.shadow_atlas_strength = strength;
		self.shadow_version += 1;
	}

	//==============================================================================
	/// 받은 점광 그림자 아틀라스 반환. (원본 getShadowAtlas, 아틀라스와 나눠 드는 값, 없으면 None)
	//==============================================================================
	pub(crate) fn get_received_shadow_atlas(&self) -> Option<&ReceivedShadowAtlas> {
		self.shadow_atlas.as_ref()
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 아틀라스를 받는지.
	///
	/// # 돌려줌
	/// 받을 아틀라스가 있으면 true.
	//==============================================================================
	pub fn has_shadow_atlas(&self) -> bool {
		self.shadow_atlas.is_some()
	}

	//==============================================================================
	/// 아틀라스 그림자 세기 반환.
	///
	/// # 돌려줌
	/// set_shadow_atlas 의 세기. (처음 1)
	//==============================================================================
	pub fn get_shadow_atlas_strength(&self) -> f64 {
		self.shadow_atlas_strength
	}

	//==============================================================================
	/// 그림자 판 번호 반환. (set_shadow_map, set_shadow_atlas 마다 오른다, 빛 판 번호 get_version 과 따로)
	///
	/// # 돌려줌
	/// 그림자 판 번호.
	//==============================================================================
	pub fn get_shadow_version(&self) -> u64 {
		self.shadow_version
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 점광이 상한과 한도를 따르고, 고칠 때마다 판 번호가 오르고, 복제하면 번호가 새로 붙는지.
	//==============================================================================
	#[test]
	fn point_lights_follow_limits_and_versions() {
		let mut light_environment = LightEnvironment::new();
		let first_version = light_environment.get_version();
		let point_light_list = vec![ToonPointLight { range: 3.0, ..ToonPointLight::default() }; 10];
		light_environment.set_point_lights(&point_light_list);
		assert_eq!(light_environment.get_point_lights().len(), 10);
		assert_eq!(light_environment.get_point_light_count(), LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS);
		assert!(light_environment.is_point_light_listed());
		assert!(light_environment.get_version() > first_version);
		light_environment.set_point_lights(&vec![ToonPointLight::default(); LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS + 7]);
		assert_eq!(light_environment.get_point_lights().len(), LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS);
		light_environment.set_point_light_limit(3);
		assert_eq!(light_environment.get_point_light_count(), 3);
		assert!(light_environment.is_point_light_listed());
		assert!(!light_environment.is_quality_following(QualityItem::PointLightLimit));
		let cloned_environment = light_environment.clone();
		assert_ne!(cloned_environment.get_id(), light_environment.get_id());
		assert_eq!(cloned_environment.get_point_light_count(), 3);
		light_environment.set_point_light_limit(0);
		assert!(!light_environment.is_point_light_listed());
		light_environment.set_point_light_limit(8);
		light_environment.set_point_lights(&point_light_list[..8]);
		assert!(!light_environment.is_point_light_listed());
	}

	//==============================================================================
	/// 점광이 여덟을 넘으면 구운 빛의 비트가 모두 구웠을 때만 여덟을 함께 켜고, 일부면 표시만 켜는지. (여덟 이하는 빛마다 한 비트)
	//==============================================================================
	#[test]
	fn baked_mask_covers_many_point_lights() {
		let mut light_environment = LightEnvironment::new();
		let mut point_light_list = vec![ToonPointLight { range: 3.0, ..ToonPointLight::default() }; 40];
		light_environment.set_point_lights(&point_light_list);
		assert_eq!(light_environment.read_baked_light_mask(), 0);
		point_light_list[33].bake_mode = LightBakeMode::Baked;
		light_environment.set_point_lights(&point_light_list);
		assert_eq!(light_environment.read_baked_light_mask(), BAKED_LISTED_POINT_BIT);
		for point_light in &mut point_light_list {
			point_light.bake_mode = LightBakeMode::Baked;
		}
		light_environment.set_point_lights(&point_light_list);
		assert_eq!(light_environment.read_baked_light_mask(), BAKED_LISTED_POINT_BIT | BAKED_POINT_LIGHT_MASK);
		light_environment.set_point_lights(&point_light_list[..3]);
		assert_eq!(light_environment.read_baked_light_mask(), 7);
	}
}
