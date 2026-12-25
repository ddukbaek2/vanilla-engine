//==============================================================================
//! 바깥 갈래의 애셋 파일 읽기.
//! - platform/assetfile.rs 자리다. 끼운 플랫폼의 애셋 소스(ExternalPlatform::get_asset_source)에 묻는다.
//! - 소스는 플랫폼을 끼울 때 한 번 받아 모든 스레드가 나눠 든다. (소리 스트리밍은 풀개 스레드가 읽는다) 끼우기 전에는 표준 라이브러리의 파일이다.
//==============================================================================
use super::{PlatformAssetFile, PlatformAssetSource, StandardAssetSource};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

/// 끼운 플랫폼의 애셋 소스.
static ASSET_SOURCE: RwLock<Option<Arc<dyn PlatformAssetSource>>> = RwLock::new(None);

//==============================================================================
/// 애셋 소스 정하기. (플랫폼을 끼울 때)
//==============================================================================
pub(super) fn set_asset_source(asset_source: Arc<dyn PlatformAssetSource>) {
	*ASSET_SOURCE.write().unwrap_or_else(PoisonError::into_inner) = Some(asset_source);
}

//==============================================================================
/// 지금 애셋 소스. (끼우지 않았으면 표준 라이브러리의 파일)
//==============================================================================
fn get_asset_source() -> Arc<dyn PlatformAssetSource> {
	let asset_source = ASSET_SOURCE.read().unwrap_or_else(PoisonError::into_inner).clone();
	asset_source.unwrap_or_else(|| Arc::new(StandardAssetSource))
}

//==============================================================================
/// 파일이 있는지.
//==============================================================================
pub(crate) fn has_file(path: &Path) -> bool {
	get_asset_source().has_file(path)
}

//==============================================================================
/// 파일 통째로 읽기.
//==============================================================================
pub(crate) fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
	get_asset_source().read_file(path)
}

//==============================================================================
/// 조금씩 읽을 파일 열기.
//==============================================================================
pub(crate) fn open_file(path: &Path) -> std::io::Result<AssetFile> {
	get_asset_source().open_file(path).map(AssetFile)
}

//==============================================================================
/// 파일 길이. (바이트, 모르면 None)
//==============================================================================
pub(crate) fn read_file_length(path: &Path) -> Option<u64> {
	get_asset_source().open_file(path).ok().and_then(|file| file.get_byte_length())
}

//==============================================================================
/// 연 애셋 파일. (소리 해석기에 줄 수 있게 감싼 것)
//==============================================================================
pub(crate) struct AssetFile(Box<dyn PlatformAssetFile>);

impl Read for AssetFile {
	//==============================================================================
	/// 읽기.
	//==============================================================================
	fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
		self.0.read(buffer)
	}
}

impl Seek for AssetFile {
	//==============================================================================
	/// 자리 옮기기.
	//==============================================================================
	fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
		self.0.seek(position)
	}
}

impl symphonia::core::io::MediaSource for AssetFile {
	//==============================================================================
	/// 자리를 옮길 수 있는지. (늘 참)
	//==============================================================================
	fn is_seekable(&self) -> bool {
		true
	}

	//==============================================================================
	/// 파일 길이.
	//==============================================================================
	fn byte_len(&self) -> Option<u64> {
		self.0.get_byte_length()
	}
}
