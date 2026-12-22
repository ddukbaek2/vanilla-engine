//==============================================================================
//! 툰 화면 공간 바깥선의 옛 이름. (vanilla.js graphics3d/toon/toonscreenoutline.js, graphics3d::screenoutline 의 ScreenOutline 과 딸린 타입을 옛 이름으로 낸다)
//! - 옛 이름은 새 이름과 같은 타입과 값이다. (함수, 칸, 열거 값이 모두 같다)
//! - read_jump_flood_steps 는 이름이 그대로라 같은 함수를 낸다.
//! - 이 모듈 길로 부르던 코드가 그대로 돌게 남겨 둔다. 새 코드는 ScreenOutline, ScreenOutlineOptions, OutlineWidthUnit, LineDrawOptions, OutlinePath, LineTarget, SCREEN_OUTLINE_MAXIMUM_LINE_ID 를 쓴다.
//! - 열거 ToonOutlineWidthUnit, ToonOutlinePath 는 새 열거를 옛 이름으로 다시 낸 것이라 `use 옛 이름::값` 꼴로 값을 가져와도 그대로 된다.
//!
//! # 예제
//! 옛 모듈 길에서 옛 이름 열거의 값을 가져와 굵기 단위 고르기
//! ```rust
//! use vanilla::graphics3d::toon::toonscreenoutline::ToonOutlineWidthUnit::{self, Pixel};
//! use vanilla::OutlineWidthUnit;
//!
//! let width_unit: ToonOutlineWidthUnit = Pixel;
//! assert_eq!(width_unit, OutlineWidthUnit::Pixel);
//! ```
//==============================================================================
use crate::graphics3d::screenoutline::{LineDrawOptions, LineTarget, ScreenOutline, ScreenOutlineOptions, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
pub use crate::graphics3d::screenoutline::read_jump_flood_steps;

//==============================================================================
/// 선 번호의 상한. (옛 이름, SCREEN_OUTLINE_MAXIMUM_LINE_ID 와 같은 값)
//==============================================================================
pub const TOON_SCREEN_OUTLINE_MAXIMUM_LINE_ID: u32 = SCREEN_OUTLINE_MAXIMUM_LINE_ID;

//==============================================================================
/// 툰 화면 공간 바깥선. (옛 이름, ScreenOutline 과 같은 타입)
///
/// # 예제
/// 옛 이름으로 바깥선 짓기
/// ```rust,no_run
/// use vanilla::{GlContext, OutlineWidthUnit, ScreenOutline, ToonOutlineWidthUnit, ToonScreenOutline};
///
/// fn create_outline(gl: &GlContext) -> Result<ScreenOutline, String> {
/// 	let mut outline = ToonScreenOutline::new(gl)?;
/// 	outline.set_width(2.0, ToonOutlineWidthUnit::Pixel);
/// 	assert_eq!(ToonOutlineWidthUnit::Pixel, OutlineWidthUnit::Pixel);
/// 	Ok(outline)
/// }
/// ```
//==============================================================================
pub type ToonScreenOutline = ScreenOutline;

//==============================================================================
/// 화면 공간 바깥선 생성 옵션. (옛 이름, ScreenOutlineOptions 와 같은 타입)
//==============================================================================
pub type ToonScreenOutlineOptions = ScreenOutlineOptions;

//==============================================================================
/// 굵기의 단위. (옛 이름, OutlineWidthUnit 을 다시 낸 같은 열거)
//==============================================================================
pub use crate::graphics3d::screenoutline::OutlineWidthUnit as ToonOutlineWidthUnit;

//==============================================================================
/// 선의 판에 그리는 꼴. (옛 이름, LineDrawOptions 와 같은 타입)
//==============================================================================
pub type ToonLineDrawOptions<'a> = LineDrawOptions<'a>;

//==============================================================================
/// 선을 넓히는 길. (옛 이름, OutlinePath 를 다시 낸 같은 열거)
//==============================================================================
pub use crate::graphics3d::screenoutline::OutlinePath as ToonOutlinePath;

//==============================================================================
/// 선의 판. (옛 이름, LineTarget 과 같은 타입)
//==============================================================================
pub type ToonLineTarget = LineTarget;
