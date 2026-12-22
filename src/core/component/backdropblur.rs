//==============================================================================
//! UI 뒤 흐림 컴포넌트. (vanilla.js core/component/backdropblur.js 의 BackdropBlur)
//! - 노드 내용 크기의 둥근 네모 아래 화면을 흐려 깐다. CSS backdrop-filter: blur(), 언리얼 UMG Background Blur 와 같은 기능이다.
//! - 이 노드보다 먼저 그려진 화면(같은 노드의 앞 컴포넌트까지)을 내용 크기 경계에서 떠 와 시그마만큼 흐리고 둥근 네모로 깐다. (Graphic::draw_backdrop_blur)
//! - 흐린 판만 깐다. 유리 같은 색은 Paint 를 이 컴포넌트 뒤에 붙여 반투명하게 칠한다. (컴포넌트는 붙인 차례로 그린다)
//! - 시그마는 CSS backdrop-filter: blur(10px) 의 10 과 같은 뜻이다. (가우스 표준편차, 내용 크기 단위)
//! - 노드 투명도, 섞기 모드, 부모의 자르기와 마스크는 깐 그림에 걸린다. 투명도 층 안이면 그 층에 그린 것만 흐린다. (CSS 의 Backdrop Root 와 같다)
//! - 무거운 기능이다. Graphic::set_backdrop_blur_enabled(false)(품질 설정)면 흐리지 않고 대신 칠할 색(set_fallback_color)을 칠한다. (언리얼 LowQualityFallbackBrush)
//==============================================================================
use crate::base::color::Color;
use crate::base::rect::Rect;
use crate::core::component::{Component, ComponentBase};
use crate::core::graphic::Graphic;
use crate::core::node::worldnode::NodeTransform;

//==============================================================================
/// UI 뒤 흐림 컴포넌트. (노드 content_size 의 둥근 네모 아래 화면을 흐려 깐다, CSS backdrop-filter: blur())
/// - 처음은 시그마 10, 모서리 0, 대신 칠할 색 투명.
/// - 유리 색을 칠하는 Paint 는 이 컴포넌트 뒤에 붙인다. (흐린 판 위에 칠해진다)
///
/// # 예제
/// 둥근 유리 판 만들기
/// ```rust
/// use vanilla::{BackdropBlur, NodeTree, Paint, Vector2};
///
/// let mut node_tree = NodeTree::new();
/// let root_id = node_tree.get_root_id();
/// let glass_id = node_tree.create_child(root_id, "Glass");
/// node_tree[glass_id].set_content_size(Vector2::create(240.0, 140.0));
/// let backdrop_blur = node_tree.add_component(glass_id, BackdropBlur::new()).unwrap();
/// backdrop_blur.set_blur_sigma(12.0);
/// backdrop_blur.set_round_size(16.0);
/// backdrop_blur.set_fallback_color("rgba(230, 230, 240, 0.9)");
/// let paint = node_tree.add_component(glass_id, Paint::new()).unwrap();
/// paint.set_color("rgba(255, 255, 255, 0.25)");
/// paint.set_round_size(16.0);
///
/// let backdrop_blur = node_tree[glass_id].get_component::<BackdropBlur>().unwrap();
/// assert_eq!(backdrop_blur.get_blur_sigma(), 12.0);
/// ```
//==============================================================================
pub struct BackdropBlur {
	component_base: ComponentBase,
	blur_sigma: f64,
	round_size: f64,
	fallback_color: Color,
}

#[crate::reflect]
impl BackdropBlur {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 시그마 10, 모서리 0, 대신 칠할 색 투명인 흐림 컴포넌트.
	//==============================================================================
	pub fn new() -> BackdropBlur {
		BackdropBlur {
			component_base: ComponentBase::new(),
			blur_sigma: 10.0,
			round_size: 0.0,
			fallback_color: Color::transparent(),
		}
	}

	//==============================================================================
	/// 흐림 시그마 설정. (CSS backdrop-filter: blur() 의 길이와 같은 뜻, 가우스 표준편차)
	///
	/// # 인자
	/// - `blur_sigma`: 흐림 시그마. (내용 크기 단위, 0 이면 흐리지 않아 아무것도 깔지 않는다, 음수는 0, 유한한 수가 아니면 무시한다, 처음 10)
	//==============================================================================
	pub fn set_blur_sigma(&mut self, blur_sigma: f64) {
		if !blur_sigma.is_finite() {
			return;
		}
		self.blur_sigma = blur_sigma.max(0.0);
	}

	//==============================================================================
	/// 흐림 시그마 반환.
	///
	/// # 돌려줌
	/// 흐림 시그마.
	//==============================================================================
	pub fn get_blur_sigma(&self) -> f64 {
		self.blur_sigma
	}

	//==============================================================================
	/// 귀퉁이 둥근 정도 설정. (그 위에 칠하는 Paint 의 둥근 크기와 같게 준다)
	///
	/// # 인자
	/// - `round_size`: 모서리 반지름. (내용 크기 단위, 0 이하면 곧은 모서리, 짧은 변의 반을 넘으면 반으로 자른다, 처음 0)
	//==============================================================================
	pub fn set_round_size(&mut self, round_size: f64) {
		self.round_size = round_size;
	}

	//==============================================================================
	/// 귀퉁이 둥근 정도 반환.
	///
	/// # 돌려줌
	/// 모서리 반지름.
	//==============================================================================
	pub fn get_round_size(&self) -> f64 {
		self.round_size
	}

	//==============================================================================
	/// 대신 칠할 색 설정. (흐림을 끈 품질에서 같은 꼴로 칠한다, Color 또는 "#rrggbb(aa)", "rgb(a)(...)" 글)
	///
	/// # 인자
	/// - `fallback_color`: 대신 칠할 색. (알파가 0 이면 칠하지 않는다, 처음 투명)
	//==============================================================================
	pub fn set_fallback_color(&mut self, fallback_color: impl Into<Color>) {
		self.fallback_color = fallback_color.into();
	}

	//==============================================================================
	/// 대신 칠할 색 반환.
	///
	/// # 돌려줌
	/// 대신 칠할 색.
	//==============================================================================
	pub fn get_fallback_color(&self) -> Color {
		self.fallback_color
	}
}

impl Default for BackdropBlur {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> BackdropBlur {
		BackdropBlur::new()
	}
}

#[crate::reflect]
impl Component for BackdropBlur {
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
	/// 컴포넌트 이름. ("BackdropBlur")
	//==============================================================================
	fn get_component_type(&self) -> &'static str {
		"BackdropBlur"
	}

	//==============================================================================
	/// tick 이 할 일이 있는지. (그리기만 하므로 false)
	//==============================================================================
	#[reflect(skip)]
	fn is_tick_needed(&self) -> bool {
		false
	}

	//==============================================================================
	/// 노드 content_size 영역 안에만 그리는지. (내용 크기의 사각형만 깐다, true)
	//==============================================================================
	fn is_drawn_inside_content(&self) -> bool {
		true
	}

	//==============================================================================
	/// 출력. (원본 BackdropBlur.draw)
	/// - 흐림을 끈 품질이면 대신 칠할 색으로 같은 꼴을 칠한다. (색이 투명하면 칠하지 않는다)
	//==============================================================================
	fn draw(&mut self, transform: &NodeTransform, graphic: &mut Graphic) {
		let content_size = transform.get_content_size();
		if content_size.x <= 0.0 || content_size.y <= 0.0 {
			return;
		}
		let rect = Rect::create(0.0, 0.0, content_size.x, content_size.y);
		if graphic.is_backdrop_blur_enabled() {
			graphic.draw_backdrop_blur(rect, self.round_size, self.blur_sigma);
			return;
		}
		let fallback_color = self.fallback_color;
		if fallback_color.alpha <= 0.0 {
			return;
		}
		graphic.set_fill_color(fallback_color);
		if self.round_size > 0.0 {
			graphic.draw_round_rect(rect, self.round_size);
		}
		else {
			graphic.draw_rect(rect);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 처음 값과 받지 않는 값이 원본과 같은지. (원본 tests/core/backdropblur.test.mjs, 화면은 graphic.rs 의 gl_tests::backdrop_blur_draws_same_scene)
	//==============================================================================
	#[test]
	fn default_and_invalid_values() {
		let mut backdrop_blur = BackdropBlur::new();
		assert_eq!(backdrop_blur.get_component_type(), "BackdropBlur");
		assert_eq!(backdrop_blur.get_blur_sigma(), 10.0);
		assert_eq!(backdrop_blur.get_round_size(), 0.0);
		assert_eq!(backdrop_blur.get_fallback_color().alpha, 0.0);
		assert!(backdrop_blur.is_drawn_inside_content());

		backdrop_blur.set_blur_sigma(-3.0);
		assert_eq!(backdrop_blur.get_blur_sigma(), 0.0, "음수 시그마는 0");
		backdrop_blur.set_blur_sigma(12.0);
		backdrop_blur.set_blur_sigma(f64::NAN);
		backdrop_blur.set_blur_sigma(f64::INFINITY);
		assert_eq!(backdrop_blur.get_blur_sigma(), 12.0, "NaN, 무한 시그마는 무시");
		backdrop_blur.set_fallback_color("#336699");
		assert_eq!(backdrop_blur.get_fallback_color().to_hex_string(), "#336699");
	}
}
