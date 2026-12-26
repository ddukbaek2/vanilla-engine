//==============================================================================
//! 엔진의 2D 와 3D 그리기를 OpenGL 과 Metal 로 그려 견준다. (장면은 backends/testscenes, GL 은 바로 부르는 길이고 Metal 은 끼운 장치다)
//! - Metal 로 두 번 그린다. 한 번은 장치 그대로, 한 번은 엔진의 검사 장치로 감싼다.
//! - 2D 는 채널마다 1 안에서 같아야 한다. 3D 는 두 장치가 일부러 다르게 칠하는 화소가 있어 장면마다 봐줄 수를 둔다. (SPACE_ALLOWANCE_LIST) 넓게 달라진 것은 장면이 함께 담는 8 x 8 화소의 평균이 잡는다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::*;
use glow::HasContext;
use testscenes::graphics::{draw_scenes, VIEW_SIZE};
use testscenes::opengl::create_opengl;
use testscenes::space::draw_space_scenes;
use testscenes::{compare_albums, Album};
use vanilla::core::colorspace::ColorSpace;
use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use vanilla::graphicsdevice::installedgraphic::create_installed_graphic;
use vanilla::graphicsdevice::{CheckDevice, GraphicsDevice};
use vanilla::{Graphic, Rect, TextRenderMode};

/// 3D 장면마다 채널 1 을 넘게 달라도 봐줄 화소의 수. (49,152 가운데, 잰 것의 두 배)
/// - 다른 까닭은 하나다. 색인으로 그린 이웃한 삼각형이 나눠 쓰는 모서리를 맥의 OpenGL 은 묶어 칠하고 이 장치는 삼각형마다 바르게 칠한다. (src/lib.rs 의 '맥의 OpenGL 과 다른 화소') 막는 글을 끄고 그리면 다섯 장면 모두 0 이다.
/// - 그림자: 둥근 면의 모서리에서 그림자와 빛의 기울기가 갈린다. (잰 것 4, 가장 큰 차이 3)
/// - 환경맵과 실수 판과 후처리: 거울 같은 공의 모서리에서 읽는 환경맵의 밉이 갈린다. (잰 것 5, 가장 큰 차이 8)
/// - 뼈대와 화면 바깥선, 인스턴스와 밉: 기울기로 셈하는 색이 없어 바이트까지 같다. 멀티샘플 풀기: 한 색으로 칠하는 재질이라 보간한 값이 없다. 푸는 반올림만 1 다르다.
const SPACE_ALLOWANCE_LIST: [(&str, usize); 5] = [("3D 그림자", 8), ("3D 환경맵과 실수 판과 후처리", 10), ("3D 뼈대와 화면 바깥선", 0), ("3D 멀티샘플 풀기", 0), ("3D 인스턴스와 밉", 0)];

//==============================================================================
/// GL 을 바로 부르는 그래픽.
//==============================================================================
fn create_opengl_graphic() -> Graphic {
	let opengl = create_opengl();
	// 데스크탑의 엔진과 같게 둔다.
	// SAFETY: 이 스레드에 걸린 컨텍스트다.
	unsafe {
		opengl.disable(glow::FRAMEBUFFER_SRGB);
	}
	Graphic::new(opengl, false, ColorSpace::Gamma).expect("그래픽")
}

//==============================================================================
/// Metal 장치를 끼운 그래픽.
///
/// # 인자
/// - `is_checked`: 검사 장치로 감싸는지.
//==============================================================================
fn create_metal_graphic(is_checked: bool) -> Graphic {
	let device: Box<dyn GraphicsDevice> = if is_checked { Box::new(CheckDevice::new(Box::new(create_metal()))) } else { Box::new(create_metal()) };
	let graphic = create_installed_graphic(device, [VIEW_SIZE[0] as u32, VIEW_SIZE[1] as u32], ColorSpace::Gamma).expect("그래픽");
	assert!(!graphic.get_gl().is_opengl());
	graphic
}

//==============================================================================
/// 두 그래픽으로 그려 견주기.
///
/// # 인자
/// - `title`: 앞에 붙일 글.
/// - `draw`: 그리는 함수. (그림첩을 돌려준다)
/// - `allowance_list`: 그림마다 봐줄 화소의 수. (없는 그림은 장면이 정한 수)
//==============================================================================
fn compare_graphics(title: &str, mut draw: impl FnMut(&mut Graphic) -> Album, allowance_list: &[(&str, usize)]) {
	if !has_shader_tools() {
		return;
	}
	let reference = draw(&mut create_opengl_graphic());
	for picture in reference.picture_list.borrow_mut().iter_mut() {
		if let Some((_, allowed_count)) = allowance_list.iter().find(|(name, _)| *name == picture.name) {
			picture.allowed_count = *allowed_count;
		}
	}
	let mut failure_list = Vec::new();
	for is_checked in [false, true] {
		let album = draw(&mut create_metal_graphic(is_checked));
		failure_list.extend(compare_albums(&format!("{}{}", title, if is_checked { " (검사 장치)" } else { "" }), &reference, &album));
	}
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}

//==============================================================================
/// 2D 장면 모두가 OpenGL 과 채널마다 1 안에서 같다. (표본 하나와 넷의 판)
//==============================================================================
#[test]
fn graphic_scenes_match_opengl() {
	for (title, sample_count) in [("2D 표본 하나", 0), ("2D 표본 넷", 4)] {
		compare_graphics(title, |graphic| draw_scenes(graphic, sample_count), &[]);
	}
}

//==============================================================================
/// 운영체제의 글꼴로 그린 글자도 같다. (같이 쓰는 장면은 기준을 뜬 기계와 글꼴이 달라지지 않게 엔진이 굽는 글꼴만 쓴다. 여기서는 두 장치가 같은 기계라 볼 수 있다)
//==============================================================================
#[test]
fn system_text_matches_opengl() {
	let draw = |graphic: &mut Graphic| -> Album {
		// 데스크탑 플랫폼이 하는 것처럼 시스템 글꼴을 고른다.
		graphic.get_text_string_texture_cache().set_system_font_chain(vec![String::from("sans-serif")]);
		let [width, height] = VIEW_SIZE;
		let album = Album::default();
		for (name, sample_count) in [("표본 하나", 0), ("표본 넷", 4)] {
			let render_target = RenderTarget::new(graphic.get_gl(), width, height, true, Some(RenderTargetOptions { sample_count, use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
			// 첫 바퀴는 셰이더와 글자 그림이 뒤에서 준비되는 것을 기다린다. 둘째 바퀴를 견준다.
			for _ in 0..2 {
				render_target.bind(graphic.get_gl());
				graphic.apply_settings(width, height);
				graphic.set_fill_color("#1b2436");
				graphic.draw_rect(Rect::create(0.0, 0.0, f64::from(width), f64::from(height)));
				graphic.set_fill_color("#ffffff");
				graphic.set_font_string("18px sans-serif");
				graphic.draw_fill_text("Vanilla Engine 0.4", 10.0, 28.0);
				graphic.set_font_string("bold 24px sans-serif");
				graphic.draw_fill_text("한글과 English", 10.0, 60.0);
				graphic.set_stroke_color("#ff8800");
				graphic.draw_stroke_text("Stroke", 10.0, 95.0, 2.0);
				graphic.push_state();
				graphic.translate(150.0, 120.0);
				graphic.rotate(-0.3);
				graphic.set_fill_color("#88ff88");
				graphic.draw_fill_text("돌린 글", 0.0, 0.0);
				graphic.pop_state();
				graphic.set_text_render_mode(TextRenderMode::DistanceField);
				graphic.set_fill_color("#ffff88");
				graphic.draw_fill_text("Distance", 10.0, 150.0);
				graphic.set_text_render_mode(TextRenderMode::Bitmap);
				graphic.end_frame();
			}
			if sample_count > 0 {
				render_target.resolve(graphic.get_gl());
			}
			let bytes = render_target.read_pixels(graphic.get_gl(), 0).2;
			assert!(bytes.chunks_exact(4).collect::<std::collections::HashSet<_>>().len() > 3, "그려진 것이 없다");
			album.add_bytes(name, width as u32, &bytes);
		}
		album
	};
	compare_graphics("시스템의 글자", draw, &[]);
}

//==============================================================================
/// 3D 장면(그림자, 환경맵과 실수 판과 후처리, 뼈대, 멀티샘플 풀기, 인스턴스와 밉)이 OpenGL 과 같다. (장면마다 봐줄 화소의 수까지)
//==============================================================================
#[test]
fn space_scenes_match_opengl() {
	compare_graphics("3D", draw_space_scenes, &SPACE_ALLOWANCE_LIST);
}
