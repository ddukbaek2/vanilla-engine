//==============================================================================
//! 장면 빛. (vanilla.js graphics3d/lightenvironment.js 의 LightEnvironment, 한 조명 체계)
//! - 재질 종류와 상관없이 장면이 드는 빛이다. 장면 빛은 장면 것이고 빛에 어떻게 반응할지는 재질 것이다. (툰의 그늘 램프, 림, 하이라이트는 ToonLightResponse)
//!   지금은 ToonLightSet 이 이 장면 빛 하나와 툰 빛 반응 하나를 쥐는 겉이고, 툰 렌더러가 그 겉에서 이것을 꺼내 읽는다.
//! - 해(주광): 방향(sun_direction)은 빛이 나아가는 쪽이다. 면에서 해 쪽을 가리키는 방향의 반대다. (위에서 내리쬐면 [0, -1, 0]) 그림자를 받는다.
//! - 바탕빛: 하늘색과 땅색을 노멀의 위아래(N.y x 0.5 + 0.5)로 섞는다. (반구 빛, IndirectMode::Hemisphere)
//! - 채움 빛(fill): 그림자를 받지 않는 둘째 방향광. 방향의 뜻은 해와 같다. 기본 색 0 이면 없다.
//! - 점광과 스포트라이트: LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 까지. (ToonPointLight, 툰에서 먼저 쓴 이름이고 모든 셰이딩 모형이 같은 빛을 받는다)
//!   감쇠는 창 x 거리 감쇠다. 창은 range 가 0 보다 크면 (1 - (거리 / range)^range_exponent) 를 0 ~ 1 로 막아 제곱, 0 이면 1. 거리 감쇠는 decay 가 0 보다 크면 1 / max(거리^decay, 0.01), 0 이면 1.
//!   casts_shadow 가 true 인 빛은 ShadowAtlas::update_lights(read_shadow_light_sources()) 가 그림자 칸을 준다. (점광은 큐브 여섯 면, 스포트라이트는 원근 한 칸)
//!   direction(빛이 나아가는 쪽)이 있으면 스포트라이트다. 각 감쇠는 glTF KHR_lights_punctual 꼴로 clamp(cos 각 x scale + offset, 0, 1) 의 제곱이다.
//!   받는 몫은 감싸기(wrap) (dot(N, L) + wrap) / (1 + wrap) 이다. (0 이면 램버트, GPU Gems 1 의 wrap lighting)
//! - 점광 수의 한도: 품질 항목 PointLightLimit 을 따른다. (유니티 URP 의 Per Object Limit, set_point_light_limit 을 부르면 따르지 않는다)
//! - 색은 모두 선형 색이다. (HDR 이면 1 을 넘어도 된다)
//! - 고치면 판 번호(get_version)가 오른다. (품질 따름이 &self 로 한도를 바꿀 때도 올라 Cell)
//! - 앞으로 간접광(SH 환경광, 라이트 프로브 무리, 라이트맵 목록), 반사(환경맵, 반사 프로브), 안개가 이 장면 빛에 붙는다. 그림자 판과 아틀라스는 지금 프레임마다 하나라 렌더러가 받는다. (ToonRenderer::set_shadow, set_local_shadows)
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
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::core::qualitysettings::QualityItem;
use crate::graphics3d::shadowmap::{read_point_light_shadow_near, ShadowAtlasLightSource};

/// 한 그리기에 받는 점광과 스포트라이트 수의 상한. (셰이더의 유니폼 배열 크기, 모든 셰이딩 모형이 같다)
pub const LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS: usize = 8;

/// 장면 빛마다 다른 번호를 주는 셈. (0 은 쓰지 않는다)
static NEXT_LIGHT_ENVIRONMENT_ID: AtomicU32 = AtomicU32::new(1);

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
		ToonPointLight { position: [0.0; 3], color: [1.0; 3], intensity: 1.0, range: 0.0, decay: 2.0, range_exponent: 4.0, wrap: 0.0, direction: None, inner_cone_angle: 0.0, outer_cone_angle: std::f64::consts::FRAC_PI_4, casts_shadow: false, shadow_near: None }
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
	/// 셰이더에 넣을 점광 수의 한도. (품질 항목 PointLightLimit 을 따르면 그리기 입구에서 &self 로 바뀌어 Cell)
	point_light_limit: Cell<usize>,
	/// 점광 수의 한도가 품질 항목 PointLightLimit 을 따르는지. (처음 따름, set_point_light_limit 을 부르면 끈다)
	is_point_light_limit_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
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
			point_light_limit: self.point_light_limit.clone(),
			is_point_light_limit_quality_following: self.is_point_light_limit_quality_following.clone(),
			applied_quality_change_serial: self.applied_quality_change_serial.clone(),
		}
	}
}

impl LightEnvironment {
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
			point_light_limit: Cell::new(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS),
			is_point_light_limit_quality_following: Cell::new(true),
			applied_quality_change_serial: Cell::new(None),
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
	///
	/// # 인자
	/// - `sun_direction`: [x, y, z]
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.sun_direction = sun_direction;
		self.mark_changed();
	}

	//==============================================================================
	/// 해가 비추는 방향 반환. (ShadowMap::update_light_matrix 에 그대로 넘긴다)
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
	/// 점광과 스포트라이트 설정. (LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS 를 넘는 것은 버린다, 범위와 지수와 각은 0 밑으로 내리지 않고 방향은 길이 1 로)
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
			.take(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS)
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
	/// - 장면 빛이 따르는 항목은 PointLightLimit 하나다. 다른 항목은 무시한다.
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
		if item != QualityItem::PointLightLimit {
			return;
		}
		self.is_point_light_limit_quality_following.set(is_following);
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
		item == QualityItem::PointLightLimit && self.is_point_light_limit_quality_following.get()
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 렌더러가 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 걸고, 한도가 바뀌었을 때만 판 번호를 올린다)
	/// - 그리기 옵션으로 받은 빛 묶음은 &ToonLightSet 이라 한도와 판은 Cell 이다. (원본은 객체 안 값을 바로 고친다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		if !self.is_point_light_limit_quality_following.get() {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		if self.apply_point_light_limit(quality_values.point_light_limit.max(0) as usize) {
			self.mark_changed();
		}
	}

	//==============================================================================
	/// 셰이더에 넣을 점광 수. (설정한 수와 한도 가운데 작은 것)
	///
	/// # 돌려줌
	/// 셰이더에 넣을 점광 수.
	//==============================================================================
	pub fn get_point_light_count(&self) -> usize {
		self.point_light_list.len().min(self.point_light_limit.get())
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
		assert_eq!(light_environment.get_point_lights().len(), LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS);
		assert!(light_environment.get_version() > first_version);
		light_environment.set_point_light_limit(3);
		assert_eq!(light_environment.get_point_light_count(), 3);
		assert!(!light_environment.is_quality_following(QualityItem::PointLightLimit));
		let cloned_environment = light_environment.clone();
		assert_ne!(cloned_environment.get_id(), light_environment.get_id());
		assert_eq!(cloned_environment.get_point_light_count(), 3);
	}
}
