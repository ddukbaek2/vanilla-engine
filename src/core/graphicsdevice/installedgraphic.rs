//==============================================================================
//! 창 없이 장치를 끼운 그래픽. (백엔드 크레이트의 시험만 쓴다, 문서에 나오지 않는다)
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::graphic::Graphic;
use crate::core::graphicsdevice::GraphicsDevice;

//==============================================================================
/// 장치를 끼운 2D 그래픽 짓기. (창 없이 백엔드를 시험하는 크레이트만 쓴다, 게임은 install_graphics_device 나 PlatformGraphicSource::Device 로 끼운다)
/// - 프레임은 처음 그릴 때 앞단이 연다. 그림은 렌더 판에 그려 읽는다.
///
/// # 인자
/// - `device`: 끼울 장치.
/// - `screen_size`: 화면의 가로와 세로. (픽셀)
/// - `color_space`: 3D 색 공간.
///
/// # 돌려줌
/// 그래픽. 기본 셰이더나 자원을 짓지 못하면 까닭.
//==============================================================================
pub fn create_installed_graphic(device: Box<dyn GraphicsDevice>, screen_size: [u32; 2], color_space: ColorSpace) -> Result<Graphic, String> {
	Graphic::new_with_context(GlContext::new_installed(device, screen_size), false, color_space)
}
