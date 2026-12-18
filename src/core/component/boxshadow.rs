//==============================================================================
//! 상자 그림자 컴포넌트. (vanilla.js core/component/boxshadow.js 의 BoxShadow)
//! - 노드 내용 크기의 둥근 네모가 드리우는 바깥 그림자다. 색, 밀기(x, y), 흐림 반경, 번짐, 모서리 반지름을 CSS box-shadow 와 같은 뜻으로 받는다.
//!   흐림 반경의 반을 가우스 시그마로 쓴다. (블링크와 같다)
//! - 모양을 덮인 정도로 구워 가우스로 흐린 그림 한 장을 그린다. 크기, 모서리, 흐림, 배율, 색이 같으면 다시 굽지 않는다. (원본과 같은 셈, 같은 그림)
//! - 그림자만 그린다. 판은 Paint 나 Sprite 를 이 컴포넌트 뒤에 붙여 그 위에 칠한다. (컴포넌트는 붙인 차례로 그린다)
//! - CSS 와 다른 점: CSS 는 상자 밑의 그림자를 잘라 내지만 이 컴포넌트는 자르지 않는다. (유니티 UI Shadow, 고도 StyleBoxFlat 그림자처럼) 비치는 판 밑으로는 그림자가 비친다.
//==============================================================================
use crate::base::color::Color;
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::blurshadow::{css_blur_radius_to_sigma, BlurredRoundRectShadow};
use crate::core::component::{Component, ComponentBase};
use crate::core::graphic::Graphic;
use crate::core::node::worldnode::NodeTransform;

//==============================================================================
/// 번진 그림자 꼴의 모서리 반지름. (CSS 배경과 테두리 3 판의 그림자 꼴 셈, 원본 calculateSpreadCornerRadius)
/// - 번짐이 양수면 반지름에 번짐을 더한다. 다만 반지름이 번짐보다 작으면 번짐에 1 + (반지름 / 번짐 - 1)^3 을 곱해 더한다. (작은 모서리가 갑자기 둥글어지지 않게)
/// - 번짐이 음수면 반지름에서 빼고 0 아래로 내리지 않는다. 반지름이 0 이면 번져도 0 이다.
///
/// # 인자
/// - `corner_radius`: 내용 크기 꼴의 모서리 반지름. (0 이상)
/// - `spread_radius`: 번짐. (음수면 줄어든다)
///
/// # 돌려줌
/// 번진 꼴의 모서리 반지름.
//==============================================================================
fn calculate_spread_corner_radius(corner_radius: f64, spread_radius: f64) -> f64 {
	if corner_radius <= 0.0 {
		return 0.0;
	}
	if spread_radius < 0.0 {
		return (corner_radius + spread_radius).max(0.0);
	}
	if corner_radius >= spread_radius {
		return corner_radius + spread_radius;
	}
	let ratio_offset = corner_radius / spread_radius - 1.0;
	corner_radius + spread_radius * (1.0 + ratio_offset * ratio_offset * ratio_offset)
}

//==============================================================================
/// 상자 그림자 컴포넌트. (노드 content_size 의 둥근 네모가 드리우는 바깥 그림자, CSS box-shadow 의 바깥 그림자)
/// - 처음은 검정 알파 0.5, 밀기 (0, 4), 흐림 8, 번짐 0, 모서리 0.
/// - 판을 칠하는 Paint 는 이 컴포넌트 뒤에 붙인다. (그림자가 판 밑에 깔린다)
///
/// # 예제
/// 둥근 카드에 그림자 드리우기
/// ```rust
/// use vanilla::{BoxShadow, NodeTree, Paint, Vector2};
///
/// let mut node_tree = NodeTree::new();
/// let root_id = node_tree.get_root_id();
/// let card_id = node_tree.create_child(root_id, "Card");
/// node_tree[card_id].set_content_size(Vector2::create(240.0, 140.0));
/// let box_shadow = node_tree.add_component(card_id, BoxShadow::new()).unwrap();
/// box_shadow.set_color("#00000066");
/// box_shadow.set_offset(Vector2::create(0.0, 6.0));
/// box_shadow.set_blur_radius(20.0);
/// box_shadow.set_round_size(16.0);
/// let paint = node_tree.add_component(card_id, Paint::new()).unwrap();
/// paint.set_color("#ffffff");
/// paint.set_round_size(16.0);
///
/// let box_shadow = node_tree[card_id].get_component::<BoxShadow>().unwrap();
/// assert_eq!(box_shadow.get_blur_radius(), 20.0);
/// ```
//==============================================================================
pub struct BoxShadow {
	component_base: ComponentBase,
	color: Color,
	offset: Vector2,
	blur_radius: f64,
	spread_radius: f64,
	round_size: f64,
	shadow: BlurredRoundRectShadow,
}

#[crate::reflect]
impl BoxShadow {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 검정 알파 0.5, 밀기 (0, 4), 흐림 8, 번짐 0, 모서리 0 인 그림자 컴포넌트.
	//==============================================================================
	pub fn new() -> BoxShadow {
		BoxShadow {
			component_base: ComponentBase::new(),
			color: Color::create(0.0, 0.0, 0.0, 0.5),
			offset: Vector2::create(0.0, 4.0),
			blur_radius: 8.0,
			spread_radius: 0.0,
			round_size: 0.0,
			shadow: BlurredRoundRectShadow::default(),
		}
	}

	//==============================================================================
	/// 색 설정. (Color 또는 "#rrggbb" 같은 문자열)
	///
	/// # 인자
	/// - `color`: 그림자 색. (알파가 짙기, 처음 검정 알파 0.5)
	//==============================================================================
	pub fn set_color(&mut self, color: impl Into<Color>) {
		self.color = color.into();
	}

	//==============================================================================
	/// 색 반환.
	///
	/// # 돌려줌
	/// 그림자 색.
	//==============================================================================
	pub fn get_color(&self) -> Color {
		self.color
	}

	//==============================================================================
	/// 그림자 밀기 설정. (CSS box-shadow 의 x, y 밀기)
	///
	/// # 인자
	/// - `offset`: 그림자 밀기. (노드 좌표, 오른쪽과 아래가 양수, 처음 (0, 4))
	//==============================================================================
	pub fn set_offset(&mut self, offset: Vector2) {
		self.offset = offset;
		self.component_base.mark_drawn_rect_dirty();
	}

	//==============================================================================
	/// 그림자 밀기 반환.
	///
	/// # 돌려줌
	/// 그림자 밀기.
	//==============================================================================
	pub fn get_offset(&self) -> Vector2 {
		self.offset
	}

	//==============================================================================
	/// 흐림 반경 설정. (CSS box-shadow 의 흐림 반경, 반이 가우스 시그마)
	///
	/// # 인자
	/// - `blur_radius`: 흐림 반경. (노드 좌표, 0 이면 흐리지 않는다, 음수는 0, 유한한 수가 아니면 무시한다, 처음 8)
	//==============================================================================
	pub fn set_blur_radius(&mut self, blur_radius: f64) {
		if !blur_radius.is_finite() {
			return;
		}
		self.blur_radius = blur_radius.max(0.0);
		self.component_base.mark_drawn_rect_dirty();
	}

	//==============================================================================
	/// 흐림 반경 반환.
	///
	/// # 돌려줌
	/// 흐림 반경.
	//==============================================================================
	pub fn get_blur_radius(&self) -> f64 {
		self.blur_radius
	}

	//==============================================================================
	/// 번짐 설정. (CSS box-shadow 의 번짐 반경)
	///
	/// # 인자
	/// - `spread_radius`: 번짐. (노드 좌표, 양수면 그림자 꼴이 사방으로 넓어지고 음수면 줄어든다, 유한한 수가 아니면 무시한다, 처음 0)
	//==============================================================================
	pub fn set_spread_radius(&mut self, spread_radius: f64) {
		if !spread_radius.is_finite() {
			return;
		}
		self.spread_radius = spread_radius;
		self.component_base.mark_drawn_rect_dirty();
	}

	//==============================================================================
	/// 번짐 반환.
	///
	/// # 돌려줌
	/// 번짐.
	//==============================================================================
	pub fn get_spread_radius(&self) -> f64 {
		self.spread_radius
	}

	//==============================================================================
	/// 귀퉁이 둥근 정도 설정. (내용 크기 꼴 기준, 그 위에 칠하는 Paint 의 둥근 크기와 같게 준다)
	///
	/// # 인자
	/// - `round_size`: 내용 크기 꼴의 모서리 반지름. (노드 좌표, 0 이하면 곧은 모서리, 짧은 변의 반을 넘으면 반으로 자른다, 처음 0)
	//==============================================================================
	pub fn set_round_size(&mut self, round_size: f64) {
		self.round_size = round_size;
	}

	//==============================================================================
	/// 귀퉁이 둥근 정도 반환.
	///
	/// # 돌려줌
	/// 내용 크기 꼴의 모서리 반지름.
	//==============================================================================
	pub fn get_round_size(&self) -> f64 {
		self.round_size
	}
}

impl Default for BoxShadow {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> BoxShadow {
		BoxShadow::new()
	}
}

#[crate::reflect]
impl Component for BoxShadow {
	//==============================================================================
	/// 공통 상태 반환.
	//==============================================================================
	fn get_component_base(&self) -> &ComponentBase {
		&self.component_base
	}

	//==============================================================================
	/// 공통 상태 반환. (변경용)
	//==============================================================================
	fn get_component_base_mut(&mut self) -> &mut ComponentBase {
		&mut self.component_base
	}

	//==============================================================================
	/// 컴포넌트 이름. ("BoxShadow")
	//==============================================================================
	fn get_component_type(&self) -> &'static str {
		"BoxShadow"
	}

	//==============================================================================
	/// tick 이 할 일이 있는지. (그리기만 하므로 false)
	//==============================================================================
	#[reflect(skip)]
	fn is_tick_needed(&self) -> bool {
		false
	}

	//==============================================================================
	/// 그리는 사각형. (번진 꼴을 밀고, 흐림이 닿는 3 시그마에 한 픽셀을 더해 넓힌 것, 원본 calculateDrawnRect)
	//==============================================================================
	fn calculate_drawn_rect(&mut self, transform: &NodeTransform, _graphic: &mut Graphic) -> Option<Rect> {
		let content_size = transform.get_content_size();
		let spread_radius = self.spread_radius;
		let width = content_size.x + spread_radius * 2.0;
		let height = content_size.y + spread_radius * 2.0;
		if width <= 0.0 || height <= 0.0 {
			return Some(Rect::create(0.0, 0.0, 0.0, 0.0));
		}
		let margin = (css_blur_radius_to_sigma(self.blur_radius) * 3.0).ceil() + 1.0;
		Some(Rect::create(self.offset.x - spread_radius - margin, self.offset.y - spread_radius - margin, width + margin * 2.0, height + margin * 2.0))
	}

	//==============================================================================
	/// 출력. (원본 BoxShadow.draw)
	/// - 그림자 꼴은 내용 크기 사각형을 번짐만큼 넓힌 것이고, 모서리는 내용 크기 꼴의 반지름(짧은 변의 반까지)에서 CSS 셈으로 번진다.
	/// - 번진 꼴의 너비나 높이가 0 이하이거나 색이 투명하면 그리지 않는다.
	//==============================================================================
	fn draw(&mut self, transform: &NodeTransform, graphic: &mut Graphic) {
		let color = self.color;
		if color.alpha <= 0.0 {
			return;
		}
		let content_size = transform.get_content_size();
		let spread_radius = self.spread_radius;
		let width = content_size.x + spread_radius * 2.0;
		let height = content_size.y + spread_radius * 2.0;
		if width <= 0.0 || height <= 0.0 {
			return;
		}
		let rect = Rect::create(-spread_radius, -spread_radius, width, height);
		let round_size = self.round_size.max(0.0).min(content_size.x * 0.5).min(content_size.y * 0.5);
		let corner_radius = calculate_spread_corner_radius(round_size, spread_radius);
		self.shadow.draw(graphic, rect, corner_radius, self.offset, css_blur_radius_to_sigma(self.blur_radius), color);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 처음 값과 받지 않는 값이 원본과 같은지. (원본 tests/core/boxshadow.test.mjs, 그리는 사각형은 graphic.rs 의 gl_tests::box_shadow_draws_same_scene)
	//==============================================================================
	#[test]
	fn default_and_invalid_values() {
		let mut box_shadow = BoxShadow::new();
		assert_eq!(box_shadow.get_component_type(), "BoxShadow");
		assert_eq!(box_shadow.get_color(), Color::create(0.0, 0.0, 0.0, 0.5));
		assert_eq!(box_shadow.get_offset(), Vector2::create(0.0, 4.0));
		assert_eq!(box_shadow.get_blur_radius(), 8.0);
		assert_eq!(box_shadow.get_spread_radius(), 0.0);
		assert_eq!(box_shadow.get_round_size(), 0.0);
		assert!(!box_shadow.is_drawn_inside_content());

		box_shadow.set_blur_radius(-3.0);
		assert_eq!(box_shadow.get_blur_radius(), 0.0, "음수 흐림은 0");
		box_shadow.set_blur_radius(f64::NAN);
		box_shadow.set_spread_radius(f64::INFINITY);
		assert_eq!(box_shadow.get_blur_radius(), 0.0, "NaN 흐림은 무시");
		assert_eq!(box_shadow.get_spread_radius(), 0.0, "무한 번짐은 무시");
		box_shadow.set_offset(Vector2::create(3.0, -2.0));
		box_shadow.set_color("#336699");
		assert_eq!(box_shadow.get_color().to_hex_string(), "#336699");
	}

	//==============================================================================
	/// 번진 모서리 반지름이 CSS 셈과 같은지. (반지름이 번짐보다 작으면 1 + (비 - 1)^3 을 곱한다)
	//==============================================================================
	#[test]
	fn spread_corner_radius_follows_css() {
		assert_eq!(calculate_spread_corner_radius(0.0, 8.0), 0.0);
		assert_eq!(calculate_spread_corner_radius(12.0, 0.0), 12.0);
		assert_eq!(calculate_spread_corner_radius(12.0, 6.0), 18.0);
		assert_eq!(calculate_spread_corner_radius(4.0, 8.0), 11.0);
		assert_eq!(calculate_spread_corner_radius(20.0, -6.0), 14.0);
		assert_eq!(calculate_spread_corner_radius(4.0, -6.0), 0.0);
	}
}
