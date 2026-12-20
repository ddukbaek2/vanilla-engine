//==============================================================================
//! 툰 그리기 줄의 옛 이름. (vanilla.js graphics3d/toon/toondrawqueue.js, graphics3d::drawqueue3d 의 DrawQueue3D, DrawStage3D, DrawPassCallback3D 를 옛 이름으로 낸다)
//! - ToonDrawQueue, ToonDrawStage, ToonPassCallback 은 새 이름과 같은 타입이다. (함수, 단계 값이 모두 같다)
//! - 이 모듈 길로 부르던 코드가 그대로 돌게 남겨 둔다. 새 코드는 DrawQueue3D, DrawStage3D, DrawPassCallback3D 를 쓴다.
//==============================================================================
use crate::graphics3d::drawqueue3d::{DrawPassCallback3D, DrawQueue3D, DrawStage3D};

//==============================================================================
/// 툰 그리기 줄. (옛 이름, DrawQueue3D 와 같은 타입)
///
/// # 예제
/// 옛 이름으로 줄 짓기
/// ```rust
/// use vanilla::{DrawQueue3D, ToonDrawQueue};
///
/// let queue: DrawQueue3D = ToonDrawQueue::new();
/// assert_eq!(queue.get_item_count(), 0);
/// ```
//==============================================================================
pub type ToonDrawQueue<'a> = DrawQueue3D<'a>;

//==============================================================================
/// 그리기 줄의 단계. (옛 이름, DrawStage3D 와 같은 타입)
///
/// # 예제
/// 옛 이름으로 단계 고르기
/// ```rust
/// use vanilla::{DrawStage3D, ToonDrawStage};
///
/// assert_eq!(ToonDrawStage::AfterOpaque, DrawStage3D::AfterOpaque);
/// ```
//==============================================================================
pub type ToonDrawStage = DrawStage3D;

//==============================================================================
/// 단계 콜백. (옛 이름, DrawPassCallback3D 와 같은 타입)
//==============================================================================
pub type ToonPassCallback<'a> = DrawPassCallback3D<'a>;
