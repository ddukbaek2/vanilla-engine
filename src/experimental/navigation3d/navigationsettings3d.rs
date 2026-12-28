//==============================================================================
//! 내비게이션 메시를 굽는 설정과 구역 값.
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationsettings3d.js 와 같은 API, 같은 셈이다.
//==============================================================================
use crate::experimental::jsmath::{js_max, js_min};
use std::f64::consts::PI;

// 칸 한 변의 최소 길이.
const MINIMUM_CELL_SIZE: f64 = 0.0001;
// 길이로 받는 값의 한도.
const MAXIMUM_LENGTH: f64 = 1000000.0;
// 반지름이 차지할 수 있는 칸 수의 한도. (타일 둘레로 더 굽는 폭이 이만큼 는다)
const MAXIMUM_RADIUS_CELLS: f64 = 256.0;

/// 구역 값의 수. (0 부터 63 까지)
pub const NAVIGATION3D_MAXIMUM_AREAS: usize = 64;

//==============================================================================
/// 구역 값. (면마다 붙는 번호, 찾기 필터가 번호마다 비용과 막기를 정한다)
/// - 2 부터 NAVIGATION3D_MAXIMUM_AREAS - 1 까지는 게임이 뜻을 정한다. (물, 길, 덤불)
///
/// # 예제
/// 물 구역을 더 비싸게
/// ```rust
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationQueryFilter3D};
///
/// let water = 2;
/// let mut filter = NavigationQueryFilter3D::new();
/// filter.set_area_cost(water, 4.0);
/// assert_eq!((filter.get_area_cost(NavigationArea3D::WALKABLE), filter.get_area_cost(water)), (1.0, 4.0));
/// ```
//==============================================================================
pub struct NavigationArea3D;

impl NavigationArea3D {
	/// 걸을 수 없다. (이 값의 모양은 막기만 한다)
	pub const NOT_WALKABLE: u8 = 0;
	/// 보통 땅.
	pub const WALKABLE: u8 = 1;
}

//==============================================================================
/// 내비게이션 메시를 굽는 설정.
/// - 처음 값은 CharacterController3D 의 처음 값(반지름 0.4, 키 1.8, 턱 0.3, 비탈 45 도)과 맞다. 길이의 단위는 월드 단위다.
/// - 칸이 작을수록 좁은 틈과 모퉁이가 정확해지고 굽는 시간은 칸 크기의 제곱에 반비례해 는다. 반지름의 2 분의 1 에서 3 분의 1 이 알맞다.
/// - 틈의 폭이 지름보다 좁으면 지나가지 못하고, 지름에 칸 둘을 더한 것보다 넓으면 늘 지나간다. (그 사이는 칸의 자리에 달렸다)
///
/// # 예제
/// 작은 캐릭터의 설정
/// ```rust
/// use vanilla::experimental::navigation3d::NavigationMeshSettings3D;
///
/// let mut settings = NavigationMeshSettings3D::new();
/// settings.agent_radius = 0.25;
/// settings.agent_height = 1.0;
/// settings.cell_size = 0.1;
/// assert_eq!((settings.step_height, settings.tile_size), (0.3, 64));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationMeshSettings3D {
	/// 칸 한 변의 길이.
	pub cell_size: f64,
	/// 타일 한 변의 칸 수. (16 부터 256 까지)
	pub tile_size: usize,
	/// 에이전트의 반지름. (벽과 낭떠러지에서 이만큼 깎는다, 칸 256 개 폭까지)
	pub agent_radius: f64,
	/// 에이전트의 키. (머리 위가 이보다 낮으면 지나가지 못한다)
	pub agent_height: f64,
	/// 오를 수 있는 턱의 높이.
	pub step_height: f64,
	/// 걸을 수 있는 비탈의 한도. (라디안)
	pub slope_limit: f64,
	/// 남길 외딴 덩이의 최소 넓이. (타일 끝에 닿은 덩이는 남긴다)
	pub minimum_region_area: f64,
	/// 외곽선을 줄일 때 원래 선에서 벗어나도 되는 거리. (칸 수)
	pub edge_maximum_error: f64,
	/// 높이를 맞춰 볼 점의 간격. (0 이면 다각형의 꼭짓점 높이만 쓴다)
	pub detail_sample_distance: f64,
	/// 높이가 실제 땅과 달라도 되는 한도.
	pub detail_maximum_error: f64,
}

impl Default for NavigationMeshSettings3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationMeshSettings3D {
		NavigationMeshSettings3D::new()
	}
}

impl NavigationMeshSettings3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 처음 값의 설정.
	//==============================================================================
	pub fn new() -> NavigationMeshSettings3D {
		NavigationMeshSettings3D {
			cell_size: 0.2,
			tile_size: 64,
			agent_radius: 0.4,
			agent_height: 1.8,
			step_height: 0.3,
			slope_limit: 0.25 * PI,
			minimum_region_area: 1.0,
			edge_maximum_error: 1.3,
			detail_sample_distance: 1.2,
			detail_maximum_error: 0.1,
		}
	}

	//==============================================================================
	/// 쓸 수 없는 값은 가까운 값으로, 수가 아닌 값은 처음 값으로 고친 설정. (원본의 clone)
	//==============================================================================
	pub(crate) fn to_usable(self) -> NavigationMeshSettings3D {
		let mut settings = NavigationMeshSettings3D::new();
		if self.cell_size > 0.0 {
			settings.cell_size = limit_setting(self.cell_size, MINIMUM_CELL_SIZE, MAXIMUM_LENGTH, settings.cell_size);
		}
		settings.tile_size = self.tile_size.clamp(16, 256);
		settings.agent_radius = limit_setting(self.agent_radius, 0.0, settings.cell_size * MAXIMUM_RADIUS_CELLS, settings.agent_radius);
		settings.agent_height = limit_setting(self.agent_height, settings.cell_size * 0.5, MAXIMUM_LENGTH, settings.agent_height);
		settings.step_height = js_min(limit_setting(self.step_height, 0.0, MAXIMUM_LENGTH, settings.step_height), settings.agent_height * 0.9);
		settings.slope_limit = limit_setting(self.slope_limit, 0.0, 0.5 * PI, settings.slope_limit);
		settings.minimum_region_area = limit_setting(self.minimum_region_area, 0.0, MAXIMUM_LENGTH * MAXIMUM_LENGTH, settings.minimum_region_area);
		settings.edge_maximum_error = limit_setting(self.edge_maximum_error, 0.0, MAXIMUM_LENGTH, settings.edge_maximum_error);
		settings.detail_sample_distance = limit_setting(self.detail_sample_distance, 0.0, MAXIMUM_LENGTH, settings.detail_sample_distance);
		settings.detail_maximum_error = limit_setting(self.detail_maximum_error, 0.0, MAXIMUM_LENGTH, settings.detail_maximum_error);
		settings
	}

	//==============================================================================
	/// 타일 둘레로 더 굽는 칸 수. (깎기와 이웃 견주기가 타일 밖의 모양까지 보는 폭)
	//==============================================================================
	pub(crate) fn get_border_size(&self) -> usize {
		(self.agent_radius / self.cell_size - 0.000001).ceil() as usize + 3
	}
}

//==============================================================================
/// 설정 하나를 쓸 수 있는 범위로 맞추기. (수가 아니면 대신할 값)
//==============================================================================
fn limit_setting(value: f64, minimum: f64, maximum: f64, fallback: f64) -> f64 {
	let usable = if value.is_nan() { fallback } else { value };
	js_min(maximum, js_max(minimum, usable))
}
