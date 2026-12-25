//==============================================================================
//! 폴더에 두는 세이브 저장소. (데스크탑과 콘솔, 웹에는 파일이 없다)
//! - 플랫폼이 준 세이브 폴더를 SaveGameManager 에 잇는다. (엑스박스 PC 의 PlatformService::request_save_storage 가 이것을 돌려준다) 그 폴더에 쓴 파일은 플랫폼이 클라우드와 맞춘다.
//! - 키 하나가 파일 하나다. 임시 파일에 다 쓴 뒤 이름을 바꿔 끼워, 쓰는 중에 꺼져도 앞의 기록이 남는다.
//! - 파일 이름은 키 그대로이되, 영문, 숫자, 점, 줄표, 밑줄이 아닌 바이트는 %XX 로 바꾼다. 엑스박스의 세이브 파일 이름 한도(65 글자)를 넘는 키는 쓰지 않고 false 다.
//==============================================================================
use crate::misc::savestorage::SaveStorage;
use std::path::PathBuf;

/// 세이브 파일 이름의 가장 긴 글자 수. (XGameSaveFiles 의 파일 이름 한도)
const MAXIMUM_FILE_NAME_LENGTH: usize = 65;
/// 쓰는 중인 파일의 이름 끝.
const TEMPORARY_FILE_SUFFIX: &str = "~";

//==============================================================================
/// 폴더에 두는 세이브 저장소.
///
/// # 예제
/// 폴더에 쓰고 읽기
/// ```rust
/// use vanilla::{FolderSaveStorage, SaveStorage};
///
/// let directory = std::env::temp_dir().join(format!("vanilla-foldersavestorage-{}", std::process::id()));
/// let mut storage = FolderSaveStorage::new(directory.clone());
/// assert!(storage.write_text("save.slot.a.0", "text"));
/// assert_eq!(storage.read_text("save.slot.a.0").as_deref(), Some("text"));
/// assert_eq!(storage.list_keys("save.slot."), vec!["save.slot.a.0".to_string()]);
/// std::fs::remove_dir_all(directory).unwrap();
/// ```
//==============================================================================
pub struct FolderSaveStorage {
	directory: PathBuf,
}

impl FolderSaveStorage {
	//==============================================================================
	/// 생성. (폴더가 없으면 처음 쓸 때 만든다)
	///
	/// # 인자
	/// - `directory`: 세이브 폴더.
	///
	/// # 돌려줌
	/// 새 저장소.
	//==============================================================================
	pub fn new(directory: PathBuf) -> FolderSaveStorage {
		FolderSaveStorage {
			directory,
		}
	}

	//==============================================================================
	/// 키의 파일 경로. (이름이 비거나 한도를 넘으면 None)
	//==============================================================================
	fn create_file_path(&self, key: &str) -> Option<PathBuf> {
		let file_name = encode_file_name(key);
		if file_name.is_empty() || file_name.len() + TEMPORARY_FILE_SUFFIX.len() > MAXIMUM_FILE_NAME_LENGTH {
			return None;
		}
		Some(self.directory.join(file_name))
	}
}

impl SaveStorage for FolderSaveStorage {
	//==============================================================================
	/// 읽기.
	///
	/// # 인자
	/// - `key`: 키.
	///
	/// # 돌려줌
	/// 저장된 글. (없거나 못 읽으면 None)
	//==============================================================================
	fn read_text(&self, key: &str) -> Option<String> {
		std::fs::read_to_string(self.create_file_path(key)?).ok()
	}

	//==============================================================================
	/// 쓰기. (임시 파일에 쓰고 이름을 바꿔 끼운다)
	///
	/// # 인자
	/// - `key`: 키.
	/// - `text`: 쓸 글.
	///
	/// # 돌려줌
	/// 썼으면 true. (키가 너무 길거나 폴더에 못 쓰면 false)
	//==============================================================================
	fn write_text(&mut self, key: &str, text: &str) -> bool {
		let Some(file_path) = self.create_file_path(key) else {
			return false;
		};
		if std::fs::create_dir_all(&self.directory).is_err() {
			return false;
		}
		let mut temporary_path = file_path.clone().into_os_string();
		temporary_path.push(TEMPORARY_FILE_SUFFIX);
		let is_written = write_and_flush(&temporary_path, text).is_ok() && std::fs::rename(&temporary_path, &file_path).is_ok();
		if !is_written {
			let _ = std::fs::remove_file(&temporary_path);
		}
		is_written
	}

	//==============================================================================
	/// 지우기.
	///
	/// # 인자
	/// - `key`: 지울 키.
	//==============================================================================
	fn remove_text(&mut self, key: &str) {
		if let Some(file_path) = self.create_file_path(key) {
			let _ = std::fs::remove_file(file_path);
		}
	}

	//==============================================================================
	/// 앞머리가 같은 키를 모두 읽기. (쓰다 만 임시 파일은 뺀다)
	///
	/// # 인자
	/// - `prefix`: 앞머리.
	///
	/// # 돌려줌
	/// 정렬한 키 목록.
	//==============================================================================
	fn list_keys(&self, prefix: &str) -> Vec<String> {
		let Ok(entry_list) = std::fs::read_dir(&self.directory) else {
			return Vec::new();
		};
		let mut key_list: Vec<String> = entry_list
			.flatten()
			.filter_map(|entry| entry.file_name().to_str().and_then(decode_file_name))
			.filter(|key| key.starts_with(prefix))
			.collect();
		key_list.sort();
		key_list
	}
}

//==============================================================================
/// 파일에 쓰고 디스크까지 내린다.
//==============================================================================
fn write_and_flush(file_path: &std::ffi::OsStr, text: &str) -> std::io::Result<()> {
	use std::io::Write;
	let mut file = std::fs::File::create(file_path)?;
	file.write_all(text.as_bytes())?;
	file.sync_all()
}

//==============================================================================
/// 키를 파일 이름으로. (맨 앞의 점은 숨긴 파일과 `.`, `..` 이 되지 않게 바꾼다)
//==============================================================================
fn encode_file_name(key: &str) -> String {
	let mut file_name = String::with_capacity(key.len());
	for (byte_index, byte) in key.bytes().enumerate() {
		let is_plain = byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' || (byte == b'.' && byte_index > 0 && byte_index + 1 < key.len());
		if is_plain {
			file_name.push(byte as char);
		}
		else {
			file_name.push_str(&format!("%{:02X}", byte));
		}
	}
	file_name
}

//==============================================================================
/// 파일 이름을 키로. (엔진이 지은 이름이 아니면 None)
//==============================================================================
fn decode_file_name(file_name: &str) -> Option<String> {
	let mut key_bytes = Vec::with_capacity(file_name.len());
	let name_bytes = file_name.as_bytes();
	let mut byte_index = 0;
	while byte_index < name_bytes.len() {
		if name_bytes[byte_index] == b'%' {
			let digits = file_name.get(byte_index + 1..byte_index + 3)?;
			key_bytes.push(u8::from_str_radix(digits, 16).ok()?);
			byte_index += 3;
		}
		else {
			key_bytes.push(name_bytes[byte_index]);
			byte_index += 1;
		}
	}
	let key = String::from_utf8(key_bytes).ok()?;
	if encode_file_name(&key) == file_name {
		Some(key)
	}
	else {
		None
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 시험마다 다른 임시 폴더.
	//==============================================================================
	fn create_directory(name: &str) -> PathBuf {
		std::env::temp_dir().join(format!("vanilla-foldersavestorage-{}-{}", name, std::process::id()))
	}

	//==============================================================================
	/// 파일 이름에 못 쓰는 글자가 든 키도 그대로 돌아온다. (폴더 밖으로 나가지 않는다)
	//==============================================================================
	#[test]
	fn keys_round_trip_and_stay_inside_directory() {
		let directory = create_directory("roundtrip");
		let mut storage = FolderSaveStorage::new(directory.clone());
		for key in ["save.slot.a.0", "../밖", "a/b\\c:d", ".hidden", "끝.", "%41"] {
			assert!(storage.write_text(key, key), "{}", key);
			assert_eq!(storage.read_text(key).as_deref(), Some(key));
		}
		assert_eq!(storage.list_keys("").len(), 6);
		assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 6);
		storage.remove_text("../밖");
		assert_eq!(storage.read_text("../밖"), None);
		std::fs::remove_dir_all(directory).unwrap();
	}

	//==============================================================================
	/// 다시 쓰면 갈리고, 쓰다 만 임시 파일은 키로 보이지 않으며, 너무 긴 키는 쓰지 않는다.
	//==============================================================================
	#[test]
	fn overwrite_temporary_and_long_key() {
		let directory = create_directory("overwrite");
		let mut storage = FolderSaveStorage::new(directory.clone());
		assert!(storage.write_text("slot", "one"));
		assert!(storage.write_text("slot", "two"));
		assert_eq!(storage.read_text("slot").as_deref(), Some("two"));
		std::fs::write(directory.join("broken~"), "half").unwrap();
		assert_eq!(storage.list_keys(""), vec!["slot".to_string()]);
		assert!(storage.write_text(&"k".repeat(64), "text"));
		assert!(!storage.write_text(&"k".repeat(65), "text"));
		std::fs::remove_dir_all(directory).unwrap();
	}

	//==============================================================================
	/// 폴더가 없으면 없는 것으로 읽는다.
	//==============================================================================
	#[test]
	fn missing_directory_reads_nothing() {
		let storage = FolderSaveStorage::new(create_directory("missing"));
		assert_eq!(storage.read_text("slot"), None);
		assert!(storage.list_keys("").is_empty());
	}
}
