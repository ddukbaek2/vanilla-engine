//==============================================================================
//! 엔진의 2D 와 3D 그리기를 이 장치로 그려 OpenGL 의 그림과 견준다. (2D 는 86 장을 표본 하나와 넷의 판에, 3D 는 다섯 장)
//! - 두 번 그린다. 한 번은 장치 그대로, 한 번은 엔진의 검사 장치로 감싼다.
//! - 부름의 수를 재는 시험은 백엔드 사이를 견주는 자료로 표를 적는다. 그리기 하나에 적는 명령이 늘면 떨어진다.
//==============================================================================
#![cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod common;

use common::*;
use testscenes::{compare_albums, Album};
use testscenes::graphics::{create_cost_images, draw_cost_scene, draw_scenes, COST_SCENE_NAME_LIST, VIEW_SIZE};
use testscenes::space::draw_space_scenes;
use vanilla::core::colorspace::ColorSpace;
use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use vanilla::graphicsdevice::installedgraphic::create_installed_graphic;
use vanilla::graphicsdevice::{CheckDevice, GraphicsDevice};
use vanilla::Graphic;

//==============================================================================
/// 장치를 끼운 그래픽.
//==============================================================================
fn create_graphic(device: Box<dyn GraphicsDevice>) -> Graphic {
	let graphic = create_installed_graphic(device, [VIEW_SIZE[0] as u32, VIEW_SIZE[1] as u32], ColorSpace::Gamma).expect("그래픽");
	assert!(!graphic.get_gl().is_opengl());
	graphic
}

//==============================================================================
/// 2D 장면 모두가 OpenGL 과 채널마다 1 안에서 같다.
//==============================================================================
#[test]
fn graphic_scenes_match_the_reference() {
	let _turn = take_turn();
	let Some(reference) = open_reference() else {
		return;
	};
	let mut failure_list = Vec::new();
	let mut live_list = [Album::default(), Album::default()];
	let name_list = [("2D 표본 하나", 0), ("2D 표본 넷", 4)];
	let [first_album, second_album] = &mut live_list;
	let album_list = [reference.find_graphic(name_list[0].0, first_album), reference.find_graphic(name_list[1].0, second_album)];
	for is_checked in [false, true] {
		let device = create_device();
		let monitor = device.get_monitor();
		let mut graphic = create_graphic(if is_checked { Box::new(CheckDevice::new(Box::new(device))) } else { Box::new(device) });
		for ((name, sample_count), expected_album) in name_list.into_iter().zip(album_list) {
			let album = draw_scenes(&mut graphic, sample_count);
			failure_list.extend(compare_albums(&format!("{}{}", name, if is_checked { " (검사 장치)" } else { "" }), expected_album, &album));
		}
		assert_eq!(monitor.read_error_count(), 0, "GPU 나 검사 층의 오류");
	}
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}

//==============================================================================
/// 3D 장면(그림자, 환경맵과 실수 판과 후처리, 뼈대, 멀티샘플 풀기, 인스턴스와 밉)이 OpenGL 과 같다. (장면마다 봐줄 화소의 수까지, 8 x 8 화소의 평균은 따로)
//==============================================================================
#[test]
fn space_scenes_match_the_reference() {
	let _turn = take_turn();
	let Some(reference) = open_reference() else {
		return;
	};
	let mut failure_list = Vec::new();
	let mut live_album = Album::default();
	let expected_album = reference.find_graphic("3D", &mut live_album);
	for is_checked in [false, true] {
		let device = create_device();
		let monitor = device.get_monitor();
		let mut graphic = create_graphic(if is_checked { Box::new(CheckDevice::new(Box::new(device))) } else { Box::new(device) });
		let album = draw_space_scenes(&mut graphic);
		failure_list.extend(compare_albums(if is_checked { "3D (검사 장치)" } else { "3D" }, expected_album, &album));
		assert_eq!(monitor.read_error_count(), 0, "GPU 나 검사 층의 오류");
	}
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}

//==============================================================================
/// 재는 장면 셋의 한 프레임마다의 부름의 수.
//==============================================================================
#[test]
fn frame_call_counts() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let device = create_device();
	let monitor = device.get_monitor();
	let mut graphic = create_graphic(Box::new(device));
	let image_list = create_cost_images();
	let render_target = RenderTarget::new(graphic.get_gl(), 256, 256, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
	println!("| 장면 | 그리기 | 적은 명령 | 장벽 | 장벽을 낸 부름 | 새 집합 | 명령 버퍼 |\n|---|---|---|---|---|---|---|");
	for (scene_index, name) in COST_SCENE_NAME_LIST.iter().enumerate() {
		let mut counts = [monitor.read_call_counts(); 2];
		// 앞의 프레임은 셰이더와 표의 기억이 자리를 잡는다. 마지막 프레임을 센다.
		for _ in 0..30 {
			counts[0] = monitor.read_call_counts();
			render_target.bind(graphic.get_gl());
			graphic.apply_settings(256, 256);
			draw_cost_scene(&mut graphic, scene_index, &image_list);
			graphic.end_frame();
			// SAFETY: 이 스레드의 그래픽이다.
			unsafe {
				graphic.get_gl().finish();
			}
			counts[1] = monitor.read_call_counts();
		}
		let [before, after] = counts;
		let [draw_count, command_count] = [after.draw_count - before.draw_count, after.command_count - before.command_count];
		// 끊긴 묶음은 파이프라인과 정점 버퍼와 그리기, 낱장은 텍스처의 집합과 정점 버퍼와 그리기다. 값이 그대로인 유니폼은 다시 올리지도 걸지도 않는다.
		assert!(command_count <= draw_count * 3 + 40, "{}: 그리기 {} 번에 명령을 {} 번 적었다", name, draw_count, command_count);
		println!("| {} | {} | {} | {} | {} | {} | {} |", name, draw_count, command_count, after.barrier_count - before.barrier_count, after.barrier_call_count - before.barrier_call_count, after.descriptor_set_count - before.descriptor_set_count, after.command_buffer_count - before.command_buffer_count);
	}
	// 자리를 잡은 프레임의 장벽이 0 인 것은 판이 그리는 상태로 남아서다. 텍스처를 올린 처음의 것은 세어져 있어야 한다.
	let total = monitor.read_call_counts();
	println!("처음부터의 장벽 {} (부름 {}), 새 집합 {}", total.barrier_count, total.barrier_call_count, total.descriptor_set_count);
	assert!(total.barrier_count > 0 && total.barrier_call_count <= total.barrier_count && total.descriptor_set_count > 0, "{:?}", total);
	assert_eq!(monitor.read_error_count(), 0);
}
