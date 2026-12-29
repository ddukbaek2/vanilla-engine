//==============================================================================
//! 기준의 파일. (장면마다의 그림첩을 하나로 묶는다)
//!
//! 파일의 꼴 (수는 모두 리틀 엔디언)
//! ```text
//! 0  표시 8 바이트 (REFERENCE_MARK)
//! 8  장면의 수 u32
//! .. 장면마다: 이름, 푼 크기 u32, 줄인 크기 u32, zlib 바이트
//! 푼 장면: 그림의 수 u32, 그림들, 그리지 않은 이름의 수 u32, 이름들
//! 그림: 이름, 가로 u32, 봐줄 차이 f32, 봐줄 화소의 수 u32, 값의 꼴 u8(0 은 8 비트, 1 은 f32), 값의 수 u32, 값들
//! 이름: 바이트 수 u32, UTF-8
//! ```
//==============================================================================
use crate::{Album, Picture};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;

/// 파일의 표시.
const REFERENCE_MARK: [u8; 8] = *b"VSREFS\r\n";

/// 장면마다의 기준.
#[derive(Default)]
pub struct Reference {
	/// (장면의 이름, 그림첩) 들.
	pub album_list: Vec<(String, Album)>,
}

/// 바이트를 차례로 읽는 것.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
	//==============================================================================
	/// 바이트 몇 개.
	//==============================================================================
	fn read_bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
		if self.0.len() < count {
			return Err(String::from("기준 파일이 잘렸다."));
		}
		let (bytes, rest) = self.0.split_at(count);
		self.0 = rest;
		Ok(bytes)
	}

	//==============================================================================
	/// 32 비트 하나.
	//==============================================================================
	fn read_u32(&mut self) -> Result<u32, String> {
		let bytes = self.read_bytes(4)?;
		Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
	}

	//==============================================================================
	/// 이름 하나.
	//==============================================================================
	fn read_text(&mut self) -> Result<String, String> {
		let count = self.read_u32()? as usize;
		Ok(String::from_utf8_lossy(self.read_bytes(count)?).into_owned())
	}
}

//==============================================================================
/// 이름 적기.
//==============================================================================
fn write_text(bytes: &mut Vec<u8>, text: &str) {
	bytes.extend((text.len() as u32).to_le_bytes());
	bytes.extend(text.as_bytes());
}

//==============================================================================
/// 그림첩 하나를 바이트로.
//==============================================================================
fn write_album(album: &Album) -> Vec<u8> {
	let mut bytes = Vec::new();
	let picture_list = album.picture_list.borrow();
	bytes.extend((picture_list.len() as u32).to_le_bytes());
	for picture in picture_list.iter() {
		write_text(&mut bytes, &picture.name);
		bytes.extend(picture.width.to_le_bytes());
		bytes.extend(picture.tolerance.to_le_bytes());
		bytes.extend((picture.allowed_count as u32).to_le_bytes());
		let is_byte = picture.value_list.iter().all(|value| f32::from(*value as u8) == *value);
		bytes.push(u8::from(!is_byte));
		bytes.extend((picture.value_list.len() as u32).to_le_bytes());
		if is_byte {
			bytes.extend(picture.value_list.iter().map(|value| *value as u8));
		}
		else {
			bytes.extend(picture.value_list.iter().flat_map(|value| value.to_le_bytes()));
		}
	}
	let skipped_name_list = album.skipped_name_list.borrow();
	bytes.extend((skipped_name_list.len() as u32).to_le_bytes());
	skipped_name_list.iter().for_each(|name| write_text(&mut bytes, name));
	bytes
}

//==============================================================================
/// 바이트에서 그림첩 하나.
//==============================================================================
fn read_album(bytes: &[u8]) -> Result<Album, String> {
	let mut reader = Reader(bytes);
	let mut picture_list = Vec::new();
	for _ in 0..reader.read_u32()? {
		let name = reader.read_text()?;
		let width = reader.read_u32()?;
		let tolerance = f32::from_bits(reader.read_u32()?);
		let allowed_count = reader.read_u32()? as usize;
		let is_float = reader.read_bytes(1)?[0] != 0;
		let count = reader.read_u32()? as usize;
		let value_list = if is_float { reader.read_bytes(count * 4)?.chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect() } else { reader.read_bytes(count)?.iter().map(|byte| f32::from(*byte)).collect() };
		picture_list.push(Picture { name, width, value_list, tolerance, allowed_count });
	}
	let skipped_name_list = (0..reader.read_u32()?).map(|_| reader.read_text()).collect::<Result<_, _>>()?;
	Ok(Album { picture_list: RefCell::new(picture_list), skipped_name_list: RefCell::new(skipped_name_list) })
}

impl Reference {
	//==============================================================================
	/// 장면의 기준 찾기.
	///
	/// # 인자
	/// - `scene_name`: 장면의 이름.
	///
	/// # 돌려줌
	/// 그림첩. 없으면 None.
	//==============================================================================
	pub fn find(&self, scene_name: &str) -> Option<&Album> {
		self.album_list.iter().find(|(name, _)| name == scene_name).map(|(_, album)| album)
	}

	//==============================================================================
	/// 파일로 쓰기.
	///
	/// # 인자
	/// - `path`: 파일.
	///
	/// # 돌려줌
	/// 쓰지 못했으면 까닭.
	//==============================================================================
	pub fn save(&self, path: &Path) -> Result<(), String> {
		let mut bytes = REFERENCE_MARK.to_vec();
		bytes.extend((self.album_list.len() as u32).to_le_bytes());
		for (name, album) in &self.album_list {
			let album_bytes = write_album(album);
			let mut encoder = ZlibEncoder::new(Vec::new(), flate2::Compression::best());
			let packed_bytes = encoder.write_all(&album_bytes).and_then(|_| encoder.finish()).map_err(|error| error.to_string())?;
			write_text(&mut bytes, name);
			bytes.extend((album_bytes.len() as u32).to_le_bytes());
			bytes.extend((packed_bytes.len() as u32).to_le_bytes());
			bytes.extend(packed_bytes);
		}
		std::fs::write(path, bytes).map_err(|error| format!("{} 을 쓰지 못했다. ({})", path.display(), error))
	}

	//==============================================================================
	/// 파일에서 읽기.
	///
	/// # 인자
	/// - `path`: 파일.
	///
	/// # 돌려줌
	/// 기준. 없거나 깨졌으면 까닭.
	//==============================================================================
	pub fn open(path: &Path) -> Result<Reference, String> {
		let file_bytes = std::fs::read(path).map_err(|error| format!("{} 을 읽지 못했다. ({}) 맥에서 makereference 로 뜬다. (testscenes 의 머리말)", path.display(), error))?;
		let mut reader = Reader(&file_bytes);
		if reader.read_bytes(8)? != REFERENCE_MARK {
			return Err(format!("{} 은 기준 파일이 아니다.", path.display()));
		}
		let mut album_list = Vec::new();
		for _ in 0..reader.read_u32()? {
			let name = reader.read_text()?;
			let (byte_count, packed_byte_count) = (reader.read_u32()? as usize, reader.read_u32()? as usize);
			let mut album_bytes = Vec::with_capacity(byte_count);
			ZlibDecoder::new(reader.read_bytes(packed_byte_count)?).read_to_end(&mut album_bytes).map_err(|error| format!("기준 파일이 깨졌다. ({})", error))?;
			album_list.push((name, read_album(&album_bytes)?));
		}
		Ok(Reference { album_list })
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::compare_albums;

	//==============================================================================
	/// 쓰고 읽으면 같고, 다른 화소 하나가 드러난다.
	//==============================================================================
	#[test]
	fn references_round_trip() {
		let album = Album::default();
		album.add_bytes("바이트", 2, &[1, 2, 3, 4, 5, 6, 7, 8]);
		album.note_loose("실수", vec![0.5, -1.0, f32::NAN], 0.25);
		album.skip("없는 것");
		let path = std::env::temp_dir().join(format!("vanilla-reference-{}.bin", std::process::id()));
		Reference { album_list: vec![(String::from("장면"), album)] }.save(&path).expect("쓰기");
		let reference = Reference::open(&path).expect("읽기");
		let _ = std::fs::remove_file(&path);
		let known_album = reference.find("장면").expect("장면");
		let album = Album::default();
		album.add_bytes("바이트", 2, &[1, 2, 3, 4, 5, 6, 7, 9]);
		album.note("실수", vec![0.5, -1.2, f32::NAN]);
		album.note("없는 것", vec![1.0]);
		assert!(compare_albums("시험", known_album, &album).is_empty());
		let album = Album::default();
		album.add_bytes("바이트", 2, &[1, 2, 3, 4, 5, 6, 7, 10]);
		album.note("새것", vec![1.0]);
		assert_eq!(compare_albums("시험", known_album, &album).len(), 3);
	}
}
