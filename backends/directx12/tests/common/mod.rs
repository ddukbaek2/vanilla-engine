//==============================================================================
//! 시험들이 같이 쓰는 것. (기준 폴더 열기, 장치 짓기, 장면 돌리기)
//! - 기준은 맥의 OpenGL 로 미리 뜬 것이다. (backends/testscenes 의 머리말) 윈도우에서는 OpenGL 도 셰이더 굽는 도구도 쓰지 않는다.
//! - 기준이 없으면 건너뛰고 까닭을 적는다. 환경 변수 VANILLA_REQUIRE_REFERENCE=1 이면 건너뛰지 않고 실패한다.
//! - 장치는 한 번에 하나만 짓는다. (시험의 스레드가 GPU 를 나눠 쓰면 재는 것과 세는 것이 섞인다)
//==============================================================================
#![allow(dead_code)]
use std::sync::{Mutex, MutexGuard, PoisonError};
use testscenes::find_reference_folder;
use testscenes::reference::Reference;
use vanilla::graphicsdevice::shaderpack::{ShaderPack, ShaderPackLibrary, ShaderTarget};
use vanilla_directx12::DirectX12Device;

/// 장치를 쥐는 시험 하나.
static DEVICE_TURN: Mutex<()> = Mutex::new(());

//==============================================================================
/// 차례 받기. (받은 것을 쥔 동안 다른 시험은 기다린다)
//==============================================================================
pub fn take_turn() -> MutexGuard<'static, ()> {
	DEVICE_TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

//==============================================================================
/// 기준 열기. (없으면 건너뛴다고 적고 None)
//==============================================================================
pub fn open_reference() -> Option<Reference> {
	match Reference::open(&find_reference_folder().join("pictures.bin")) {
		Ok(reference) => {
			Some(reference)
		}
		Err(error) => {
			assert!(std::env::var("VANILLA_REQUIRE_REFERENCE").map_or(true, |value| value != "1"), "건너뛸 수 없다: {}", error);
			eprintln!("건너뜀: {}", error);
			None
		}
	}
}

//==============================================================================
/// 기준 폴더의 꾸러미로 짓는 장치.
//==============================================================================
pub fn create_device() -> DirectX12Device {
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Dxil, None, std::env::temp_dir());
	library.add_pack(ShaderPack::open(&find_reference_folder().join("dxil.shaderpack")).expect("꾸러미"));
	DirectX12Device::new_with_library(library).expect("DirectX 12 장치")
}

//==============================================================================
/// 꾸러미 없이 짓는 장치.
//==============================================================================
pub fn create_bare_device() -> DirectX12Device {
	DirectX12Device::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Dxil, None, std::env::temp_dir())).expect("DirectX 12 장치")
}
