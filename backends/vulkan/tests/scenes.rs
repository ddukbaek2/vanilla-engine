//==============================================================================
//! 장치에 바로 넣는 장면을 OpenGL 의 그림과 견준다. (장면은 backends/testscenes)
//! - 장면마다 두 번 그린다. 한 번은 장치 그대로, 한 번은 엔진의 검사 장치로 감싼다. (약속에 어긋난 부름이나 답이 있으면 그 자리에서 멈춘다)
//! - 환경 변수 VANILLA_SCENE_FILTER 를 주면 이름에 그 글이 든 장면만 그린다. VANILLA_PICTURE_FOLDER 를 주면 다른 그림을 그 폴더에 쓴다.
//==============================================================================
#![cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod common;

use common::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use testscenes::{compare_albums, list_device_scenes, Album, DeviceScene};
use vanilla::graphicsdevice::{CheckDevice, GraphicsDevice};

//==============================================================================
/// 장면 하나를 그려 기준과 견주기.
///
/// # 돌려줌
/// 다른 것마다의 글.
//==============================================================================
fn run_scene(scene: &DeviceScene, reference: &Album, is_checked: bool) -> Vec<String> {
	let title = format!("{}{}", scene.name, if is_checked { " (검사 장치)" } else { "" });
	let result = catch_unwind(AssertUnwindSafe(|| {
		let album = Album::default();
		if is_checked {
			let device = CheckDevice::new(Box::new(create_device()));
			(scene.draw)(&device, &album);
			device.wait_idle();
		}
		else {
			let device = create_device();
			(scene.draw)(&device, &album);
			device.wait_idle();
			assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
		}
		album
	}));
	match result {
		Ok(album) => {
			compare_albums(&title, reference, &album)
		}
		Err(reason) => {
			let text = reason.downcast_ref::<String>().cloned().or_else(|| reason.downcast_ref::<&str>().map(|text| String::from(*text))).unwrap_or_default();
			vec![format!("{}: 멈췄다. {}", title, text)]
		}
	}
}

//==============================================================================
/// 장면 모두가 OpenGL 과 채널마다 1 안에서 같다.
//==============================================================================
#[test]
fn device_scenes_match_the_reference() {
	let _turn = take_turn();
	let Some(reference) = open_reference() else {
		return;
	};
	let filter = std::env::var("VANILLA_SCENE_FILTER").unwrap_or_default();
	let mut failure_list = Vec::new();
	for scene in list_device_scenes().iter().filter(|scene| scene.name.contains(&filter)) {
		let mut live_album = Album::default();
		let album = reference.find_scene(scene, &mut live_album);
		for is_checked in [false, true] {
			failure_list.extend(run_scene(scene, album, is_checked));
		}
	}
	drop_layer_differences(&mut failure_list);
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}
