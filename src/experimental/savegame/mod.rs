//==============================================================================
//! 세이브 슬롯의 옛 자리. (원본 src/experimental/experimental.js 의 세이브 슬롯 다시 내보내기)
//! - 세이브 슬롯은 제자리(misc 의 savegamemanager, savestorage)로 옮겨 `vanilla::` 에서 바로 낸다. (`vanilla::SaveGameManager` 같은 것)
//! - 이 다시 내보내기는 한 판 동안만 두고 뺀다. 이름과 동작은 제자리의 것과 같다.
//==============================================================================
#[deprecated(note = "세이브 슬롯은 vanilla:: 에서 바로 낸다 (vanilla::SaveGameManager 같은 것). 이 자리는 다음 판에 빠진다")]
pub use crate::misc::savegamemanager::{calculate_crc32, SaveGameError, SaveGameLoadResult, SaveGameManager, SaveSlotInfo, SaveSlotOptions};
#[deprecated(note = "세이브 저장소는 vanilla:: 에서 바로 낸다 (vanilla::SaveStorage 같은 것). 이 자리는 다음 판에 빠진다")]
pub use crate::misc::savestorage::{LocalSaveStorage, MemorySaveStorage, SaveCloudProvider, SaveStorage};

#[cfg(test)]
#[allow(deprecated)]
mod tests {
	//==============================================================================
	/// 옛 자리는 제자리와 같은 타입, 함수, 트레이트를 다시 낸다. (원본 tests/misc/savegame.test.mjs 의 옛 자리 확인과 같다)
	//==============================================================================
	#[test]
	fn old_path_reexports_same_items() {
		let save_game_manager: crate::SaveGameManager = super::SaveGameManager::new("oldpath.savegame", 1);
		let _ = save_game_manager;
		let options: crate::SaveSlotOptions = super::SaveSlotOptions::default();
		let _ = options;
		let error: crate::SaveGameError = super::SaveGameError::NotFound;
		assert_eq!(error, crate::SaveGameError::NotFound);
		assert_eq!(super::calculate_crc32(b"123456789"), crate::calculate_crc32(b"123456789"));
		let memory_save_storage: Box<dyn super::SaveStorage> = Box::new(crate::MemorySaveStorage::new());
		let _ = memory_save_storage;
		let local_save_storage: Box<dyn crate::SaveStorage> = Box::new(super::LocalSaveStorage::new());
		let _ = local_save_storage;
		let _: Option<Box<dyn crate::SaveCloudProvider>> = None::<Box<dyn super::SaveCloudProvider>>;
		let _: Option<crate::SaveSlotInfo> = None::<super::SaveSlotInfo>;
		let _: Option<crate::SaveGameLoadResult> = None::<super::SaveGameLoadResult>;
	}
}
