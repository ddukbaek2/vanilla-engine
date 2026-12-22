//==============================================================================
//! 선형 그러데이션. (각도와 색 멈춤, 원본 base/lineargradient.js)
//! - 각도는 CSS linear-gradient 와 같다. 0 은 아래에서 위로, 90 은 왼쪽에서 오른쪽으로, 180 은 위에서 아래로(처음 값), 270 은 오른쪽에서 왼쪽으로. (도)
//! - 그러데이션 선은 칠하는 사각형의 가운데를 지나고, 길이는 CSS 처럼 네 귀퉁이가 0 과 1 에 닿는 길이다. (|폭 x sin| + |높이 x cos|)
//! - 색 멈춤은 0 ~ 1 의 자리와 색이다. 자리 차례로 두고, 같은 자리는 넣은 차례다. (Canvas2D addColorStop) 같은 자리에 둘을 두면 그 자리에서 색이 끊어진다.
//! - 멈춤 사이는 알파를 곱하지 않은 RGBA 로 곧게 섞고(Canvas2D 명세), 첫 멈춤 앞과 끝 멈춤 뒤는 그 색 그대로다. 멈춤이 없으면 투명이다.
//! - 원본과 다른 것: 원본은 그러데이션 객체를 Paint 가 그대로 들어 밖에서 고치면 다음 그리기에 바뀐다. 러스트 판은 값(Clone)이라 Paint 에 다시 넣는다.
//==============================================================================
use crate::base::color::Color;

//==============================================================================
/// 선형 그러데이션. (각도와 색 멈춤 목록)
/// - 처음은 각도 180(위에서 아래로), 색 멈춤 없음.
///
/// # 예제
/// 위에서 아래로 두 색, 왼쪽에서 오른쪽으로 세 색
/// ```rust
/// use vanilla::{Color, LinearGradient};
///
/// let top_to_bottom = LinearGradient::create("#3366ff", "#99ccff", 180.0);
/// assert_eq!(top_to_bottom.get_color_stop_count(), 2);
///
/// let mut left_to_right = LinearGradient::new();
/// left_to_right.set_angle(90.0);
/// left_to_right.add_color_stop(0.0, "#ff0000");
/// left_to_right.add_color_stop(0.5, "#ffff00");
/// left_to_right.add_color_stop(1.0, "#00ff00");
/// assert_eq!(left_to_right.get_color_at(0.25), Color::create(1.0, 0.5, 0.0, 1.0));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct LinearGradient {
	/// 각도. (도, CSS linear-gradient 와 같다)
	angle: f64,
	/// 색 멈춤 목록. ((자리, 색), 자리 차례, 같은 자리는 넣은 차례)
	color_stop_list: Vec<(f64, Color)>,
}

impl LinearGradient {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 위에서 아래로(각도 180), 색 멈춤이 없는 그러데이션.
	//==============================================================================
	pub fn new() -> LinearGradient {
		LinearGradient {
			angle: 180.0,
			color_stop_list: Vec::new(),
		}
	}

	//==============================================================================
	/// 두 색 그러데이션 생성. (시작 색은 자리 0, 끝 색은 자리 1, 코코스 LayerGradient 의 시작 색과 끝 색)
	///
	/// # 인자
	/// - `start_color`: 시작 색. (Color 또는 "#rrggbb" 같은 글)
	/// - `end_color`: 끝 색.
	/// - `angle`: 각도. (도, 180 은 위에서 아래로, 원본 기본값 180)
	///
	/// # 돌려줌
	/// 새 그러데이션.
	///
	/// # 예제
	/// 왼쪽에서 오른쪽으로 빨강에서 파랑
	/// ```rust
	/// use vanilla::{Color, LinearGradient};
	///
	/// let linear_gradient = LinearGradient::create("#ff0000", "#0000ff", 90.0);
	/// assert_eq!(linear_gradient.get_color_at(0.5), Color::create(0.5, 0.0, 0.5, 1.0));
	/// ```
	//==============================================================================
	pub fn create(start_color: impl Into<Color>, end_color: impl Into<Color>, angle: f64) -> LinearGradient {
		let mut linear_gradient = LinearGradient::new();
		linear_gradient.set_angle(angle);
		linear_gradient.add_color_stop(0.0, start_color);
		linear_gradient.add_color_stop(1.0, end_color);
		linear_gradient
	}

	//==============================================================================
	/// 각도 설정.
	///
	/// # 인자
	/// - `angle`: 각도. (도, 0 은 아래에서 위로, 90 은 왼쪽에서 오른쪽으로, 180 은 위에서 아래로, 유한한 수가 아니면 무시한다)
	//==============================================================================
	pub fn set_angle(&mut self, angle: f64) {
		if !angle.is_finite() {
			return;
		}
		self.angle = angle;
	}

	//==============================================================================
	/// 각도 반환.
	///
	/// # 돌려줌
	/// 각도. (도, 처음 180)
	//==============================================================================
	pub fn get_angle(&self) -> f64 {
		self.angle
	}

	//==============================================================================
	/// 색 멈춤 더하기. (Canvas2D CanvasGradient.addColorStop)
	///
	/// # 인자
	/// - `offset`: 자리. (0 ~ 1, 밖이면 0 이나 1 로 자르고, 유한한 수가 아니면 더하지 않는다)
	/// - `color`: 색. (Color 또는 "#rrggbb" 같은 글)
	///
	/// # 예제
	/// 가운데에서 끊어지는 두 색
	/// ```rust
	/// use vanilla::LinearGradient;
	///
	/// let mut linear_gradient = LinearGradient::new();
	/// linear_gradient.add_color_stop(0.0, "#000000");
	/// linear_gradient.add_color_stop(0.5, "#000000");
	/// linear_gradient.add_color_stop(0.5, "#ffffff");
	/// linear_gradient.add_color_stop(1.0, "#ffffff");
	/// assert_eq!(linear_gradient.get_color_stop_count(), 4);
	/// ```
	//==============================================================================
	pub fn add_color_stop(&mut self, offset: f64, color: impl Into<Color>) {
		if !offset.is_finite() {
			return;
		}
		let clamped_offset = offset.max(0.0).min(1.0);
		// 같은 자리의 멈춤 뒤에 넣는다. (자리 차례, 같은 자리는 넣은 차례)
		let mut insert_index = self.color_stop_list.len();
		while insert_index > 0 && self.color_stop_list[insert_index - 1].0 > clamped_offset {
			insert_index -= 1;
		}
		self.color_stop_list.insert(insert_index, (clamped_offset, color.into()));
	}

	//==============================================================================
	/// 색 멈춤 모두 지우기.
	//==============================================================================
	pub fn clear_color_stops(&mut self) {
		self.color_stop_list.clear();
	}

	//==============================================================================
	/// 색 멈춤 수 반환.
	///
	/// # 돌려줌
	/// 색 멈춤 수.
	//==============================================================================
	pub fn get_color_stop_count(&self) -> usize {
		self.color_stop_list.len()
	}

	//==============================================================================
	/// 색 멈춤의 자리 반환.
	///
	/// # 인자
	/// - `index`: 멈춤 번호. (자리 차례)
	///
	/// # 돌려줌
	/// 자리. (0 ~ 1, 번호가 밖이면 0)
	//==============================================================================
	pub fn get_color_stop_offset(&self, index: usize) -> f64 {
		match self.color_stop_list.get(index) {
			Some((offset, _)) => {
				*offset
			}
			None => {
				0.0
			}
		}
	}

	//==============================================================================
	/// 색 멈춤의 색 반환.
	///
	/// # 인자
	/// - `index`: 멈춤 번호. (자리 차례)
	///
	/// # 돌려줌
	/// 색. (번호가 밖이면 투명)
	//==============================================================================
	pub fn get_color_stop_color(&self, index: usize) -> Color {
		match self.color_stop_list.get(index) {
			Some((_, color)) => {
				*color
			}
			None => {
				Color::transparent()
			}
		}
	}

	//==============================================================================
	/// 그러데이션 선 위 한 자리의 색 반환. (멈춤 사이는 알파를 곱하지 않은 RGBA 로 곧게 섞는다)
	/// - 섞는 셈은 원본 Color.lerp 와 같은 꼴(시작 x (1 - 비) + 끝 x 비)이다. (두 엔진이 같은 비트를 낸다)
	///
	/// # 인자
	/// - `offset`: 자리. (0 은 시작, 1 은 끝, 밖이면 첫 색이나 끝 색)
	///
	/// # 돌려줌
	/// 그 자리의 색. (멈춤이 없으면 투명, 같은 자리의 멈춤이 여럿이면 뒤 것의 색)
	//==============================================================================
	pub fn get_color_at(&self, offset: f64) -> Color {
		let color_stop_count = self.color_stop_list.len();
		if color_stop_count == 0 {
			return Color::transparent();
		}
		// 자리보다 큰 첫 멈춤을 찾는다.
		let mut upper_index = 0;
		while upper_index < color_stop_count && self.color_stop_list[upper_index].0 <= offset {
			upper_index += 1;
		}
		if upper_index == 0 {
			return self.color_stop_list[0].1;
		}
		if upper_index == color_stop_count {
			return self.color_stop_list[color_stop_count - 1].1;
		}
		let (lower_offset, lower_color) = self.color_stop_list[upper_index - 1];
		let (upper_offset, upper_color) = self.color_stop_list[upper_index];
		let ratio = (offset - lower_offset) / (upper_offset - lower_offset);
		Color::create(
			lower_color.red * (1.0 - ratio) + upper_color.red * ratio,
			lower_color.green * (1.0 - ratio) + upper_color.green * ratio,
			lower_color.blue * (1.0 - ratio) + upper_color.blue * ratio,
			lower_color.alpha * (1.0 - ratio) + upper_color.alpha * ratio,
		)
	}
}

impl Default for LinearGradient {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> LinearGradient {
		LinearGradient::new()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 색을 성분 배열로.
	//==============================================================================
	fn to_list(color: Color) -> [f64; 4] {
		[color.red, color.green, color.blue, color.alpha]
	}

	//==============================================================================
	/// 두 배열이 허용 오차 안에서 같은지.
	//==============================================================================
	fn assert_near(actual: [f64; 4], expected: [f64; 4], tolerance: f64, message: &str) {
		for index in 0..4 {
			assert!((actual[index] - expected[index]).abs() <= tolerance, "{}: {:?} (기대 {:?})", message, actual, expected);
		}
	}

	//==============================================================================
	/// 두 색, 멈춤 차례와 자르기가 원본과 같은지. (원본 tests/base/lineargradient.test.mjs)
	//==============================================================================
	#[test]
	fn color_stops_keep_order_and_clamp() {
		let two_color_gradient = LinearGradient::create("#ff0000", "#0000ff", 180.0);
		assert_eq!(LinearGradient::new().get_angle(), 180.0);
		assert_eq!(two_color_gradient.get_color_stop_count(), 2);
		assert_eq!(two_color_gradient.get_color_stop_offset(0), 0.0);
		assert_eq!(two_color_gradient.get_color_stop_offset(1), 1.0);
		assert_eq!(LinearGradient::create("#000000", "#ffffff", 90.0).get_angle(), 90.0);

		let mut ordered_gradient = LinearGradient::new();
		ordered_gradient.add_color_stop(0.8, "#000000");
		ordered_gradient.add_color_stop(0.2, "#ff0000");
		ordered_gradient.add_color_stop(0.5, "#00ff00");
		ordered_gradient.add_color_stop(0.5, "#0000ff");
		ordered_gradient.add_color_stop(-1.0, "#ffffff");
		ordered_gradient.add_color_stop(3.0, Color::create(1.0, 1.0, 0.0, 0.5));
		let offset_list: Vec<f64> = (0..6).map(|index| ordered_gradient.get_color_stop_offset(index)).collect();
		assert_eq!(offset_list, vec![0.0, 0.2, 0.5, 0.5, 0.8, 1.0]);
		assert_eq!(ordered_gradient.get_color_stop_color(2).to_hex_string(), "#00ff00");
		assert_eq!(ordered_gradient.get_color_stop_color(3).to_hex_string(), "#0000ff");
	}

	//==============================================================================
	/// 자리의 색이 Canvas2D 셈(알파를 곱하지 않고 곧게, 같은 자리는 뒤 멈춤)과 같은지. (원본 tests/base/lineargradient.test.mjs)
	//==============================================================================
	#[test]
	fn color_at_matches_canvas_interpolation() {
		let two_color_gradient = LinearGradient::create("#ff0000", "#0000ff", 180.0);
		assert_near(to_list(two_color_gradient.get_color_at(0.5)), [0.5, 0.0, 0.5, 1.0], 1e-12, "가운데 색");
		assert_eq!(to_list(two_color_gradient.get_color_at(-1.0)), [1.0, 0.0, 0.0, 1.0]);
		assert_eq!(to_list(two_color_gradient.get_color_at(2.0)), [0.0, 0.0, 1.0, 1.0]);

		let mut ordered_gradient = LinearGradient::new();
		ordered_gradient.add_color_stop(0.8, "#000000");
		ordered_gradient.add_color_stop(0.2, "#ff0000");
		ordered_gradient.add_color_stop(0.5, "#00ff00");
		ordered_gradient.add_color_stop(0.5, "#0000ff");
		ordered_gradient.add_color_stop(-1.0, "#ffffff");
		ordered_gradient.add_color_stop(3.0, Color::create(1.0, 1.0, 0.0, 0.5));
		assert_eq!(to_list(ordered_gradient.get_color_at(0.5)), [0.0, 0.0, 1.0, 1.0]);
		assert_near(to_list(ordered_gradient.get_color_at(0.35)), [0.5, 0.5, 0.0, 1.0], 1e-12, "두 멈춤 사이");
		assert_near(to_list(ordered_gradient.get_color_at(0.9)), [0.5, 0.5, 0.0, 0.75], 1e-12, "알파를 곱하지 않고 섞기");
	}

	//==============================================================================
	/// 받지 않는 값을 무시하는지. (원본 tests/base/lineargradient.test.mjs)
	//==============================================================================
	#[test]
	fn invalid_values_are_ignored() {
		let mut invalid_gradient = LinearGradient::new();
		invalid_gradient.add_color_stop(f64::NAN, "#ffffff");
		invalid_gradient.set_angle(f64::NAN);
		assert_eq!(invalid_gradient.get_color_stop_count(), 0);
		assert_eq!(invalid_gradient.get_angle(), 180.0);
		assert_eq!(to_list(invalid_gradient.get_color_at(0.5)), [0.0, 0.0, 0.0, 0.0]);
		assert_eq!(invalid_gradient.get_color_stop_offset(5), 0.0);
		assert_eq!(to_list(invalid_gradient.get_color_stop_color(5)), [0.0, 0.0, 0.0, 0.0]);
		invalid_gradient.add_color_stop(0.25, "#ffffff");
		invalid_gradient.clear_color_stops();
		assert_eq!(invalid_gradient.get_color_stop_count(), 0);
	}
}
