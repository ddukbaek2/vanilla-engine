//==============================================================================
//! 그림첩. (장면에서 읽은 화소와 값을 이름으로 모으고, 두 그림첩을 견준다)
//! - 색은 채널마다 1 까지 봐준다. (반올림이 GPU 마다 갈린다) 그보다 다른 화소는 장면이 정한 수까지만 받는다.
//==============================================================================
use std::cell::RefCell;
use std::collections::HashSet;
use vanilla::graphicsdevice::{GraphicsDevice, RenderTargetHandle, TextureFormat};

/// 견줄 그림 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
	/// 이름. (한 그림첩에 하나뿐이다)
	pub name: String,
	/// 가로의 화소 수. (값의 목록이면 0)
	pub width: u32,
	/// 채널의 값. (0 ~ 255 로 센 것, 실수 판은 값에 255 를 곱한 것)
	pub value_list: Vec<f32>,
	/// 채널마다 봐줄 차이.
	pub tolerance: f32,
	/// 다른 화소를 봐줄 수. (가장자리의 래스터가 갈리는 장면만)
	pub allowed_count: usize,
}

/// 장면의 그림을 모으는 것.
#[derive(Default)]
pub struct Album {
	/// 담은 그림.
	pub picture_list: RefCell<Vec<Picture>>,
	/// 장치가 받지 않아 그리지 않은 그림의 이름.
	pub skipped_name_list: RefCell<Vec<String>>,
}

impl Album {
	//==============================================================================
	/// 판의 색 판 하나 담기.
	///
	/// # 인자
	/// - `device`: 장치. (패스 밖, 프레임 안에서 부른다)
	/// - `name`: 이름.
	/// - `target`: 판.
	/// - `attachment_index`: 색 판 번호.
	/// - `rect`: 네모. (왼쪽, 아래, 가로, 세로)
	/// - `format`: 읽을 형식. (Rgba8Unorm, Rgba32Float, Rgba16Uint)
	//==============================================================================
	pub fn take(&self, device: &dyn GraphicsDevice, name: impl Into<String>, target: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat) {
		self.take_loose(device, name, target, attachment_index, rect, format, 0);
	}

	//==============================================================================
	/// 다른 화소를 몇 개까지 봐주며 담기.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn take_loose(&self, device: &dyn GraphicsDevice, name: impl Into<String>, target: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, allowed_count: usize) {
		let mut bytes = vec![0u8; format.compute_row_byte_count(rect[2] as u32) * rect[3] as usize];
		device.read_target(target, attachment_index, rect, format, &mut bytes).expect("읽기");
		let value_list = match format {
			TextureFormat::Rgba32Float => bytes.chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) * 255.0).collect(),
			TextureFormat::Rgba16Uint => bytes.chunks_exact(2).map(|chunk| f32::from(u16::from_le_bytes([chunk[0], chunk[1]]))).collect(),
			_ => bytes.iter().map(|byte| f32::from(*byte)).collect(),
		};
		self.add(Picture { name: name.into(), width: rect[2] as u32, value_list, tolerance: 1.0, allowed_count });
	}

	//==============================================================================
	/// 8 비트 화소의 그림 담기.
	//==============================================================================
	pub fn add_bytes(&self, name: impl Into<String>, width: u32, bytes: &[u8]) {
		self.add_loose_bytes(name, width, bytes, 0);
	}

	//==============================================================================
	/// 다른 화소를 몇 개까지 봐주며 8 비트 화소의 그림 담기.
	//==============================================================================
	pub fn add_loose_bytes(&self, name: impl Into<String>, width: u32, bytes: &[u8], allowed_count: usize) {
		self.add(Picture { name: name.into(), width, value_list: bytes.iter().map(|byte| f32::from(*byte)).collect(), tolerance: 1.0, allowed_count });
	}

	//==============================================================================
	/// 값의 목록 담기.
	//==============================================================================
	pub fn note(&self, name: impl Into<String>, value_list: Vec<f32>) {
		self.note_loose(name, value_list, 1.0);
	}

	//==============================================================================
	/// 봐줄 차이를 정해 값의 목록 담기.
	//==============================================================================
	pub fn note_loose(&self, name: impl Into<String>, value_list: Vec<f32>, tolerance: f32) {
		self.add(Picture { name: name.into(), width: 0, value_list, tolerance, allowed_count: 0 });
	}

	//==============================================================================
	/// 장치가 받지 않아 그리지 않는다고 적기.
	//==============================================================================
	pub fn skip(&self, name: impl Into<String>) {
		self.skipped_name_list.borrow_mut().push(name.into());
	}

	//==============================================================================
	/// 그림 하나 더하기.
	//==============================================================================
	fn add(&self, picture: Picture) {
		let mut picture_list = self.picture_list.borrow_mut();
		assert!(picture_list.iter().all(|known_picture| known_picture.name != picture.name), "그림의 이름 '{}' 이 겹친다", picture.name);
		picture_list.push(picture);
	}
}

//==============================================================================
/// 두 값의 차이. (둘 다 숫자가 아니면 같은 것으로 친다)
//==============================================================================
fn read_difference(left: f32, right: f32) -> f32 {
	if left == right || left.is_nan() && right.is_nan() { 0.0 } else { (left - right).abs() }
}

//==============================================================================
/// 그림첩 견주기. (화소는 값 넷이다, 그림마다 한 줄씩 표준 출력에 적는다)
///
/// # 인자
/// - `title`: 앞에 붙일 글.
/// - `reference`: 기준.
/// - `album`: 견줄 것.
///
/// # 돌려줌
/// 기준과 다른 것마다의 글. (비면 모두 같다)
//==============================================================================
pub fn compare_albums(title: &str, reference: &Album, album: &Album) -> Vec<String> {
	let mut failure_list = Vec::new();
	let (reference_list, picture_list) = (reference.picture_list.borrow(), album.picture_list.borrow());
	let (reference_skipped_list, skipped_list) = (reference.skipped_name_list.borrow(), album.skipped_name_list.borrow());
	for reference_picture in reference_list.iter() {
		let Some(picture) = picture_list.iter().find(|picture| picture.name == reference_picture.name) else {
			if skipped_list.contains(&reference_picture.name) {
				println!("{} | {} | 이 장치가 받지 않아 견주지 않음", title, reference_picture.name);
			}
			else {
				failure_list.push(format!("{} {}: 그리지 않았다", title, reference_picture.name));
			}
			continue;
		};
		if picture.value_list.len() != reference_picture.value_list.len() {
			failure_list.push(format!("{} {}: 크기가 다르다. ({} 와 {})", title, picture.name, reference_picture.value_list.len(), picture.value_list.len()));
			continue;
		}
		let mut different_list = Vec::new();
		let (mut maximum_difference, mut changed_count) = (0.0f32, 0);
		for (pixel_index, (reference_pixel, pixel)) in reference_picture.value_list.chunks(4).zip(picture.value_list.chunks(4)).enumerate() {
			let difference = reference_pixel.iter().zip(pixel).map(|(left, right)| read_difference(*left, *right)).fold(0.0f32, |maximum, value| if value.is_nan() || value > maximum { value } else { maximum });
			maximum_difference = maximum_difference.max(difference);
			changed_count += usize::from(difference != 0.0);
			if difference.is_nan() || difference > reference_picture.tolerance {
				different_list.push((pixel_index, reference_pixel.to_vec(), pixel.to_vec()));
			}
		}
		let pixel_count = reference_picture.value_list.len().div_ceil(4);
		let color_count = reference_picture.value_list.chunks(4).map(|pixel| pixel.iter().map(|value| value.to_bits()).collect::<Vec<u32>>()).collect::<HashSet<_>>().len();
		println!("{} | {} | 화소 {} | 색 {} | 조금이라도 다른 화소 {} | {} 넘게 {} | 가장 큰 차이 {}", title, picture.name, pixel_count, color_count, changed_count, reference_picture.tolerance, different_list.len(), maximum_difference);
		if different_list.len() > reference_picture.allowed_count {
			let place = |index: usize| if picture.width == 0 { [index, 0] } else { [index % picture.width as usize, index / picture.width as usize] };
			let first_list: Vec<_> = different_list.iter().take(4).map(|(index, left, right)| (place(*index), left, right)).collect();
			failure_list.push(format!("{} {}: 화소 {} 가운데 {} 이 다르다. (봐주는 수 {}, 가장 큰 차이 {}) 처음 것 {:?}", title, picture.name, pixel_count, different_list.len(), reference_picture.allowed_count, maximum_difference, first_list));
			save_pair(title, reference_picture, picture);
		}
	}
	for picture in picture_list.iter().filter(|picture| reference_list.iter().all(|reference_picture| reference_picture.name != picture.name)) {
		if !reference_skipped_list.contains(&picture.name) {
			failure_list.push(format!("{} {}: 기준에 없다. 기준을 다시 떠야 한다", title, picture.name));
		}
	}
	failure_list
}

//==============================================================================
/// 다른 그림 한 짝을 파일로. (환경 변수 VANILLA_PICTURE_FOLDER 가 있을 때만, 이어 붙인 PAM 이라 어느 그림 도구나 읽는다)
//==============================================================================
fn save_pair(title: &str, reference: &Picture, picture: &Picture) {
	let Some(folder) = std::env::var_os("VANILLA_PICTURE_FOLDER") else {
		return;
	};
	if picture.width == 0 {
		return;
	}
	let row_length = picture.width as usize * 4;
	let height = picture.value_list.len() / row_length;
	let mut bytes = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", picture.width * 2, height).into_bytes();
	for row in (0..height).rev() {
		for source in [reference, picture] {
			bytes.extend(source.value_list[row * row_length..][..row_length].iter().map(|value| value.clamp(0.0, 255.0) as u8));
		}
	}
	let name: String = format!("{}-{}", title, picture.name).chars().map(|letter| if letter.is_alphanumeric() || letter == '-' { letter } else { '_' }).collect();
	std::fs::write(std::path::Path::new(&folder).join(format!("{}.pam", name)), bytes).expect("그림 쓰기");
}
