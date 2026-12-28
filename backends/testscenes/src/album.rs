//==============================================================================
//! 그림첩. (장면에서 읽은 화소와 값을 이름으로 모으고, 두 그림첩을 견준다)
//! - 색은 채널마다 1 까지 봐준다. (반올림이 GPU 마다 갈린다) 그보다 다른 화소는 장면이 정한 수까지만 받는다. 기준을 뜬 것과 같은 GPU 나, 맥에서 와인으로 도는 것이 이 자다.
//! - 다른 GPU 는 환경 변수 `VANILLA_REFERENCE_LOOSE=1` 로 견준다. 텍스처 거르기의 소수 자리, 압축 텍스처를 푸는 반올림, 큐브의 이음새를 거르는 법은 GPU 마다 정해지지 않은 것이라 채널마다 4 까지 봐준다. 그보다 다른 화소는 하나도 받지 않는다.
//!   작은 차이가 커지는 그림(문턱을 넘나드는 효과, 0 에 가까운 수로 나누는 섞기, 이음새)만 이름을 적어 비율과 가장 큰 차이의 끝을 준다. (LOOSE_EXCEPTION_LIST) 섞기 하나가 틀리거나 위아래가 뒤집히거나 샘플러가 바뀐 그림은 이 자로도 떨어진다. (아래 시험)
//==============================================================================
use std::cell::RefCell;
use std::collections::HashSet;
use vanilla::graphicsdevice::{GraphicsDevice, RenderTargetHandle, TextureFormat};

/// 다른 GPU 를 견줄 때 채널마다 봐줄 차이.
const LOOSE_TOLERANCE: f32 = 4.0;
/// 다른 GPU 를 견줄 때 8 x 8 화소의 평균에서 더 봐줄 차이.
const LOOSE_MEAN_TOLERANCE: f32 = 3.0;
/// 8 x 8 화소의 평균을 담은 그림의 이름의 끝.
pub(crate) const MEAN_NAME_END: &str = " 의 8 x 8 평균";

/// 다른 GPU 에서 작은 차이가 커지는 그림의 한도.
struct LooseException {
	/// 그림 이름의 앞.
	name_start: &'static str,
	/// 채널마다 LOOSE_TOLERANCE 보다 다른 화소를 봐줄 비율.
	allowed_ratio: f32,
	/// 그 화소의 가장 큰 차이의 끝.
	maximum_difference: f32,
}

/// 예외들. (값은 윈도우의 소프트웨어 GPU(WARP)에서 잰 것의 두 배쯤이다. 3D 는 이 장면으로 재기 전이라, 3D 예제가 그 GPU 에서 8 을 넘은 비율로 잡았다)
/// - 바둑판과 화소로 녹이기와 문턱과 계단 색은 문턱에 걸린 화소가 이쪽저쪽으로 갈린다. 낡은 필름은 보간한 자리의 비트를 해시해 끝자리만 달라도 잡음이 바뀐다.
/// - 3D 는 모서리의 래스터와 표본의 자리, 그림자의 경계, 반짝임의 끝에서 갈린다. 넓게 달라진 것은 8 x 8 화소의 평균이 잡는다.
/// - 메사의 소프트웨어 GPU(llvmpipe 의 OpenGL 과 lavapipe 의 Vulkan)는 텍스처의 자리와 밉 단계를 더 거칠게 셈한다. 두 그림은 서로 같으므로 백엔드의 탓이 아니다. 글자, 색조와 밝기 섞기, 이웃 화소의 차이를 키우는 효과(edgeDetect, sharpen)의 몇 화소가 4 를 조금 넘고, 밉 단계의 보정은 단계의 소수가 0.04 쯤 달라 단색의 그림이 통째로 11 까지 다르다.
/// - 색을 나누는 섞기(닷지, 번)와 채도 섞기는 0 에 가까운 수로 나눈다. 실수 큐브는 밝은 면과 어두운 면의 이음새에서 거르는 법이 갈린다.
const LOOSE_EXCEPTION_LIST: [LooseException; 21] = [
	// 살의 경계가 화소의 줄에 걸려, 표본 넷일 때 그 줄이 어느 쪽인지 GPU 마다 갈린다.
	LooseException { name_start: "효과 blinds", allowed_ratio: 0.014, maximum_difference: 255.0 },
	LooseException { name_start: "효과 checkerWipe", allowed_ratio: 0.01, maximum_difference: 255.0 },
	LooseException { name_start: "효과 pixelDissolve", allowed_ratio: 0.006, maximum_difference: 255.0 },
	LooseException { name_start: "효과 threshold", allowed_ratio: 0.008, maximum_difference: 255.0 },
	LooseException { name_start: "효과 posterize", allowed_ratio: 0.032, maximum_difference: 64.0 },
	LooseException { name_start: "효과 oldFilm", allowed_ratio: 0.3, maximum_difference: 64.0 },
	LooseException { name_start: "섞기 saturation", allowed_ratio: 0.0035, maximum_difference: 160.0 },
	LooseException { name_start: "섞기 hue", allowed_ratio: 0.002, maximum_difference: 32.0 },
	LooseException { name_start: "섞기 luminosity", allowed_ratio: 0.0002, maximum_difference: 8.0 },
	LooseException { name_start: "섞기 overlay", allowed_ratio: 0.001, maximum_difference: 12.0 },
	LooseException { name_start: "글자", allowed_ratio: 0.001, maximum_difference: 8.0 },
	LooseException { name_start: "효과 edgeDetect", allowed_ratio: 0.011, maximum_difference: 16.0 },
	LooseException { name_start: "효과 sharpen", allowed_ratio: 0.002, maximum_difference: 12.0 },
	LooseException { name_start: "배율 ", allowed_ratio: 1.0, maximum_difference: 16.0 },
	LooseException { name_start: "섞기 color-burn", allowed_ratio: 0.006, maximum_difference: 32.0 },
	LooseException { name_start: "섞기 color-dodge", allowed_ratio: 0.016, maximum_difference: 32.0 },
	// 뺀 값이 0 에 가까우면 sRGB 의 가장 가파른 데라, 선형의 반올림 하나가 7 까지 벌어진다. (NVIDIA)
	LooseException { name_start: "Rgba8UnormSrgb 식 ReverseSubtract", allowed_ratio: 0.04, maximum_difference: 8.0 },
	// 확장(VK_EXT_line_rasterization)이 없는 Vulkan 의 GPU 는 선을 폭이 1 인 네모로 덮을 수 있다. OpenGL 의 법과 선마다 끝 화소 하나가 갈린다.
	LooseException { name_start: "Lines", allowed_ratio: 0.004, maximum_difference: 255.0 },
	// 기울인 네모에 4 x 4 텍스처를 거르지 않고 읽는다. 칸의 경계에서 0.0014 칸 안에 놓인 화소 여섯이 정점의 자리를 1/256 화소로 자르는 데 따라 갈린다. (AMD 의 DirectX 12 에서 셋)
	LooseException { name_start: "유니폼", allowed_ratio: 0.006, maximum_difference: 64.0 },
	LooseException { name_start: "3D ", allowed_ratio: 0.02, maximum_difference: 255.0 },
	LooseException { name_start: "Rgba16Float 큐브", allowed_ratio: 0.02, maximum_difference: 40.0 },
];

/// 그림 하나를 견주는 자.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Allowance {
	tolerance: f32,
	allowed_count: usize,
	maximum_difference: f32,
}

//==============================================================================
/// 그림에 맞는 자.
///
/// # 인자
/// - `picture`: 기준의 그림.
/// - `is_loose`: 다른 GPU 의 정밀도까지 봐주는지.
//==============================================================================
fn read_allowance(picture: &Picture, is_loose: bool) -> Allowance {
	let strict = Allowance { tolerance: picture.tolerance, allowed_count: picture.allowed_count, maximum_difference: f32::INFINITY };
	if !is_loose {
		return strict;
	}
	if picture.width == 0 {
		// 값의 목록은 화소가 아니라 셈이라 그대로 보고, 평균만 조금 봐준다.
		let added_tolerance = if picture.name.ends_with(MEAN_NAME_END) { LOOSE_MEAN_TOLERANCE } else { 0.0 };
		return Allowance { tolerance: picture.tolerance + added_tolerance, ..strict };
	}
	let pixel_count = picture.value_list.len().div_ceil(4);
	let exception = LOOSE_EXCEPTION_LIST.iter().find(|exception| picture.name.starts_with(exception.name_start));
	let (allowed_ratio, maximum_difference) = exception.map_or((0.0, f32::INFINITY), |exception| (exception.allowed_ratio, exception.maximum_difference));
	Allowance { tolerance: LOOSE_TOLERANCE.max(picture.tolerance), allowed_count: ((pixel_count as f32 * allowed_ratio) as usize).max(picture.allowed_count), maximum_difference }
}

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
/// - 환경 변수 VANILLA_REFERENCE_LOOSE=1 이면 다른 GPU 의 정밀도까지 봐준다. (머리말)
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
	compare_with(title, reference, album, std::env::var("VANILLA_REFERENCE_LOOSE").is_ok_and(|value| value == "1"))
}

//==============================================================================
/// 자를 골라 그림첩 견주기.
//==============================================================================
fn compare_with(title: &str, reference: &Album, album: &Album, is_loose: bool) -> Vec<String> {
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
		let allowance = read_allowance(reference_picture, is_loose);
		let mut different_list = Vec::new();
		let (mut maximum_difference, mut changed_count) = (0.0f32, 0);
		for (pixel_index, (reference_pixel, pixel)) in reference_picture.value_list.chunks(4).zip(picture.value_list.chunks(4)).enumerate() {
			let difference = reference_pixel.iter().zip(pixel).map(|(left, right)| read_difference(*left, *right)).fold(0.0f32, |maximum, value| if value.is_nan() || value > maximum { value } else { maximum });
			maximum_difference = maximum_difference.max(difference);
			changed_count += usize::from(difference != 0.0);
			if difference.is_nan() || difference > allowance.tolerance {
				different_list.push((pixel_index, reference_pixel.to_vec(), pixel.to_vec()));
			}
		}
		let pixel_count = reference_picture.value_list.len().div_ceil(4);
		let color_count = reference_picture.value_list.chunks(4).map(|pixel| pixel.iter().map(|value| value.to_bits()).collect::<Vec<u32>>()).collect::<HashSet<_>>().len();
		println!("{} | {} | 화소 {} | 색 {} | 조금이라도 다른 화소 {} | {} 넘게 {} | 가장 큰 차이 {}", title, picture.name, pixel_count, color_count, changed_count, allowance.tolerance, different_list.len(), maximum_difference);
		if different_list.len() > allowance.allowed_count || maximum_difference > allowance.maximum_difference {
			let place = |index: usize| if picture.width == 0 { [index, 0] } else { [index % picture.width as usize, index / picture.width as usize] };
			let first_list: Vec<_> = different_list.iter().take(4).map(|(index, left, right)| (place(*index), left, right)).collect();
			failure_list.push(format!("{} {}: 화소 {} 가운데 {} 이 다르다. (봐주는 수 {}, 가장 큰 차이 {}) 처음 것 {:?}", title, picture.name, pixel_count, different_list.len(), allowance.allowed_count, maximum_difference, first_list));
		}
		// 봐준 것도 눈으로 볼 수 있게 남긴다.
		if maximum_difference > reference_picture.tolerance {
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
/// 기준과 채널 하나라도 넘게 다른 그림 한 짝을 파일로. (환경 변수 VANILLA_PICTURE_FOLDER 가 있을 때만, 이어 붙인 PAM 이라 어느 그림 도구나 읽는다)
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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::find_reference_folder;
	use crate::reference::Reference;

	/// 시험의 그림의 한 변.
	const SIZE: usize = 32;

	//==============================================================================
	/// 한 화소만 다른 회색 그림.
	//==============================================================================
	fn create_album(name: &str, difference: u8, count: usize) -> Album {
		let album = Album::default();
		let mut bytes = vec![100u8; SIZE * SIZE * 4];
		bytes.iter_mut().step_by(4).take(count).for_each(|byte| *byte += difference);
		album.add_bytes(name, SIZE as u32, &bytes);
		album
	}

	//==============================================================================
	/// 그림 하나만 담은 그림첩. (이름은 기준의 것으로 바꾼다)
	//==============================================================================
	fn wrap_picture(picture: &Picture, name: &str) -> Album {
		Album { picture_list: RefCell::new(vec![Picture { name: String::from(name), ..picture.clone() }]), ..Album::default() }
	}

	//==============================================================================
	/// 다른 GPU 의 자는 채널 4 까지 봐주고, 넘는 화소는 이름을 적은 그림에서 비율과 끝까지만 받는다.
	//==============================================================================
	#[test]
	fn loose_rules_have_limits() {
		let count_failures = |name: &str, difference: u8, count: usize, is_loose: bool| compare_with("시험", &create_album(name, 0, 0), &create_album(name, difference, count), is_loose).len();
		assert_eq!([(1, false), (4, true)].map(|(difference, is_loose)| count_failures("보통", difference, SIZE * SIZE, is_loose)), [0, 0]);
		assert_eq!([(2, false), (5, true)].map(|(difference, is_loose)| count_failures("보통", difference, 1, is_loose)), [1, 1]);
		// 이음새는 1024 화소의 2 퍼센트, 차이 40 까지다.
		let name = "Rgba16Float 큐브 0 단계 0";
		assert_eq!([(40, 20), (40, 21), (41, 1)].map(|(difference, count)| count_failures(name, difference, count, true)), [0, 1, 1]);
		assert_eq!(count_failures(name, 40, 1, false), 1);
		let (reference, album) = (Album::default(), Album::default());
		reference.note("값", vec![8.0]);
		album.note("값", vec![10.0]);
		reference.note(format!("그림{}", MEAN_NAME_END), vec![8.0]);
		album.note(format!("그림{}", MEAN_NAME_END), vec![12.0]);
		assert_eq!(compare_with("시험", &reference, &album, true).len(), 1, "값의 목록은 봐주지 않고 평균만 봐준다");
	}

	//==============================================================================
	/// 결함 셋(섞기 인자 하나가 틀림, 위아래가 뒤집힘, 샘플러가 바뀜)은 다른 GPU 의 자로도 떨어진다. (기준의 그림끼리 바꿔 넣는다. 기준이 없으면 건너뛴다)
	//==============================================================================
	#[test]
	fn defects_fail_the_loose_rules() {
		let Ok(reference) = Reference::open(&find_reference_folder().join("pictures.bin")) else {
			eprintln!("건너뜀: 기준이 없다");
			return;
		};
		let is_caught = |expected: &Picture, wrong: &Picture| !compare_with("결함", &wrap_picture(expected, &expected.name), &wrap_picture(wrong, &expected.name), true).is_empty();
		// 섞기 인자. (이웃한 인자의 그림을 넣는다)
		let blending = reference.find("섞기").expect("장면").picture_list.borrow();
		let factor_list: Vec<&Picture> = blending.iter().filter(|picture| picture.name.starts_with("Rgba8Unorm 인자")).collect();
		let missed_list: Vec<&str> = factor_list.windows(2).filter(|pair| !is_caught(pair[0], pair[1])).map(|pair| pair[0].name.as_str()).collect();
		assert!(factor_list.len() >= 10 && missed_list.is_empty(), "섞기 인자 {} 가운데 놓친 것 {:?}", factor_list.len(), missed_list);
		// 샘플러. (이웃한 샘플러의 그림을 넣는다)
		let samplers = reference.find("샘플러").expect("장면").picture_list.borrow();
		let missed_list: Vec<&str> = samplers.windows(2).filter(|pair| pair[0].width > 0 && pair[0].value_list.len() == pair[1].value_list.len() && !is_caught(&pair[0], &pair[1])).map(|pair| pair[0].name.as_str()).collect();
		assert!(samplers.len() >= 5 && missed_list.is_empty(), "샘플러 {} 가운데 놓친 것 {:?}", samplers.len(), missed_list);
		// 위아래. (2D 의 장면은 어느 것도 위아래가 같지 않다)
		let scenes = reference.find("2D 표본 하나").expect("장면").picture_list.borrow();
		let missed_list: Vec<&str> = scenes.iter().filter(|picture| picture.width > 0).filter(|picture| {
			let mut flipped = (*picture).clone();
			flipped.value_list = picture.value_list.chunks(picture.width as usize * 4).rev().flatten().copied().collect();
			!is_caught(picture, &flipped)
		}).map(|picture| picture.name.as_str()).collect();
		assert!(scenes.len() >= 80 && missed_list.is_empty(), "2D 장면 {} 가운데 놓친 것 {:?}", scenes.len(), missed_list);
	}

	//==============================================================================
	/// 남겨 둔 그림의 짝(VANILLA_PICTURE_FOLDER 가 쓴 것)을 다른 GPU 의 자로 다시 본다. (다른 기계에서 받은 폴더를 VANILLA_SAVED_PAIR_FOLDER 로 준다. 자를 고친 뒤 그 기계를 다시 돌리지 않고 볼 때)
	//==============================================================================
	#[test]
	#[ignore = "다른 기계에서 받은 그림의 폴더가 있어야 한다"]
	fn saved_pairs_pass_the_loose_rules() {
		let folder = std::env::var("VANILLA_SAVED_PAIR_FOLDER").expect("VANILLA_SAVED_PAIR_FOLDER");
		let mut failure_list = Vec::new();
		let mut pair_count = 0;
		for entry in std::fs::read_dir(folder).expect("폴더") {
			let path = entry.expect("파일").path();
			if path.extension().is_none_or(|extension| extension != "pam") {
				continue;
			}
			let bytes = std::fs::read(&path).expect("그림");
			let head_end = bytes.windows(7).position(|window| window == b"ENDHDR\n").expect("머리") + 7;
			let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
			let read_field = |name: &str| head.lines().find_map(|line| line.strip_prefix(name)).and_then(|text| text.trim().parse::<usize>().ok()).expect("칸");
			let width = read_field("WIDTH") / 2;
			// 파일 이름은 <장면>-<그림> 이고 빈칸이 밑줄이다.
			let name = path.file_stem().expect("이름").to_string_lossy().replace('_', " ");
			let (title, name) = name.split_once('-').expect("장면과 그림의 이름");
			let album_list = [0, 1].map(|side| {
				let album = Album::default();
				album.add_bytes(name, width as u32, &bytes[head_end..].chunks_exact(width * 4).skip(side).step_by(2).flatten().copied().collect::<Vec<u8>>());
				album
			});
			pair_count += 1;
			failure_list.extend(compare_with(title, &album_list[0], &album_list[1], true));
		}
		assert!(pair_count > 0 && failure_list.is_empty(), "짝 {} 가운데 {} 가지가 다르다.\n{}", pair_count, failure_list.len(), failure_list.join("\n"));
		println!("짝 {} 개가 모두 자 안이다.", pair_count);
	}
}
