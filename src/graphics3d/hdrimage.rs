//==============================================================================
//! HDR 그림. (원본 graphics3d/hdrimage.js 의 HdrImage, 래디언스 .hdr 파일의 RGBE 를 푼 선형 실수 화소)
//! - 래디언스 .hdr(RGBE) 은 화소 하나가 빨강, 초록, 파랑의 가수 바이트 셋과 나눠 쓰는 지수 바이트 하나다. 값은 가수 x 2^(지수 - 136) 이고 지수 0 은 검정이다.
//!   줄은 압축하지 않은 것, 옛 되풀이 압축(1, 1, 1, 수), 새 되풀이 압축(2, 2, 너비, 채널마다)을 모두 읽는다.
//! - 첫 줄이 그림의 맨 윗줄이다. (해상도 줄 "-Y 높이 +X 너비", 아래에서 위로 적은 "+Y" 파일은 뒤집어 읽는다)
//! - FORMAT 이 32-bit_rle_rgbe 인 것만 읽는다. (XYZ 색 파일은 Err) EXPOSURE 줄은 값에 걸지 않는다. (환경의 노출은 LightEnvironment::set_environment_exposure)
//! - 화소는 RGBA 실수 넷이고 알파는 1 이다. (GPU 의 RGBA16F 에 그대로 올린다)
//==============================================================================

/// 한 변의 상한. (깨진 머리글이 큰 배열을 짓지 않게)
const MAXIMUM_SIZE: u32 = 32768;

//==============================================================================
/// HDR 그림. (머리말 참고)
///
/// # 예제
/// 화소 하나짜리 .hdr 을 풀어 보기
/// ```rust
/// use vanilla::HdrImage;
///
/// let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n".to_vec();
/// bytes.extend_from_slice(&[128, 64, 0, 130]);
/// let hdr_image = HdrImage::decode(&bytes).unwrap();
/// assert_eq!((hdr_image.get_width(), hdr_image.get_height()), (1, 1));
/// assert_eq!(hdr_image.get_data(), &[2.0, 1.0, 0.0, 1.0]);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct HdrImage {
	width: u32,
	height: u32,
	data: Vec<f32>,
}

impl HdrImage {
	//==============================================================================
	/// 생성. (코드로 지은 선형 화소로도 짓는다)
	///
	/// # 인자
	/// - `width`: 너비.
	/// - `height`: 높이.
	/// - `data`: 화소. (줄마다 RGBA 실수 넷, 첫 줄이 맨 윗줄, 선형)
	///
	/// # 돌려줌
	/// 그림. 화소 수가 크기와 맞지 않으면 까닭을 담은 Err.
	//==============================================================================
	pub fn new(width: u32, height: u32, data: Vec<f32>) -> Result<HdrImage, String> {
		if data.len() != width as usize * height as usize * 4 {
			return Err(format!("HdrImage: 화소 수가 크기와 맞지 않는다. ({} x {}, 실수 {} 개)", width, height, data.len()));
		}
		Ok(HdrImage { width, height, data })
	}

	//==============================================================================
	/// 너비 반환.
	///
	/// # 돌려줌
	/// 너비. (화소)
	//==============================================================================
	pub fn get_width(&self) -> u32 {
		self.width
	}

	//==============================================================================
	/// 높이 반환.
	///
	/// # 돌려줌
	/// 높이. (화소)
	//==============================================================================
	pub fn get_height(&self) -> u32 {
		self.height
	}

	//==============================================================================
	/// 화소 반환. (RGBA 실수, 선형)
	///
	/// # 돌려줌
	/// 화소. (너비 x 높이 x 4, 첫 줄이 맨 윗줄)
	//==============================================================================
	pub fn get_data(&self) -> &[f32] {
		&self.data
	}

	//==============================================================================
	/// 래디언스 .hdr 풀기.
	///
	/// # 인자
	/// - `bytes`: 파일의 바이트.
	///
	/// # 돌려줌
	/// 푼 그림. 꼴이 틀리면 까닭을 담은 Err.
	///
	/// # 예제
	/// 파일에서 읽은 .hdr 로 환경맵 짓기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext, HdrImage};
	///
	/// fn load_environment(gl: &GlContext, bytes: &[u8]) -> Result<EnvironmentMap, String> {
	/// 	EnvironmentMap::create_from_hdr_image(gl, &HdrImage::decode(bytes)?, EnvironmentMapOptions::default())
	/// }
	/// ```
	//==============================================================================
	pub fn decode(bytes: &[u8]) -> Result<HdrImage, String> {
		let mut offset = 0;
		if !read_line(bytes, &mut offset)?.starts_with("#?") {
			return Err(String::from("HdrImage: 래디언스 .hdr 이 아니다. (첫 줄이 #? 로 시작하지 않는다)"));
		}
		loop {
			let line = read_line(bytes, &mut offset)?;
			if line.is_empty() {
				break;
			}
			if line.starts_with("FORMAT=") && line != "FORMAT=32-bit_rle_rgbe" {
				return Err(format!("HdrImage: 읽지 못하는 화소 꼴이다. ({})", line));
			}
		}
		let resolution_line = read_line(bytes, &mut offset)?;
		let word_list: Vec<&str> = resolution_line.split_whitespace().collect();
		let resolution = match word_list.as_slice() {
			["-Y", height, "+X", width] => {
				height.parse::<u32>().ok().zip(width.parse::<u32>().ok()).map(|(height, width)| (width, height, false))
			}
			["+Y", height, "+X", width] => {
				height.parse::<u32>().ok().zip(width.parse::<u32>().ok()).map(|(height, width)| (width, height, true))
			}
			_ => {
				None
			}
		};
		let Some((width, height, is_bottom_up)) = resolution else {
			return Err(format!("HdrImage: 읽지 못하는 해상도 줄이다. ({})", resolution_line));
		};
		if width < 1 || height < 1 || width > MAXIMUM_SIZE || height > MAXIMUM_SIZE {
			return Err(format!("HdrImage: 크기가 범위를 벗어난다. ({} x {})", width, height));
		}
		// 지수 바이트마다의 배. (2^(e - 136), 지수 0 은 검정)
		let exponent_scale_table: Vec<f64> = (0..256).map(|exponent| if exponent == 0 { 0.0 } else { 2f64.powi(exponent - 136) }).collect();
		let row_length = width as usize * 4;
		let mut data = vec![0f32; row_length * height as usize];
		let mut scanline = vec![0u8; row_length];
		for row in 0..height as usize {
			offset = read_scanline(bytes, offset, &mut scanline, width as usize)?;
			let target_row = if is_bottom_up { height as usize - 1 - row } else { row };
			for (texel, source) in data[target_row * row_length..(target_row + 1) * row_length].chunks_exact_mut(4).zip(scanline.chunks_exact(4)) {
				let scale = exponent_scale_table[source[3] as usize];
				texel[0] = (source[0] as f64 * scale) as f32;
				texel[1] = (source[1] as f64 * scale) as f32;
				texel[2] = (source[2] as f64 * scale) as f32;
				texel[3] = 1.0;
			}
		}
		Ok(HdrImage { width, height, data })
	}
}

//==============================================================================
/// 머리글 한 줄 읽기. (줄 바꿈까지, 앞뒤 빈칸은 뗀다)
//==============================================================================
fn read_line(bytes: &[u8], offset: &mut usize) -> Result<String, String> {
	let Some(length) = bytes.get(*offset..).and_then(|rest| rest.iter().position(|byte| *byte == b'\n')) else {
		return Err(String::from("HdrImage: 머리글이 끊겼다."));
	};
	let line = String::from_utf8_lossy(&bytes[*offset..*offset + length]).trim().to_string();
	*offset += length + 1;
	Ok(line)
}

//==============================================================================
/// 한 줄의 RGBE 바이트 풀기. (새 되풀이 압축, 옛 되풀이 압축, 압축하지 않은 줄, 다음 줄의 자리를 돌려준다)
//==============================================================================
fn read_scanline(bytes: &[u8], offset: usize, scanline: &mut [u8], width: usize) -> Result<usize, String> {
	let mut position = offset;
	let read_bytes = |position: usize, count: usize| -> Result<&[u8], String> {
		bytes.get(position..position + count).ok_or_else(|| String::from("HdrImage: 화소가 끊겼다."))
	};
	let head = read_bytes(position, 4)?;
	let is_channel_packed = (8..=0x7fff).contains(&width) && head[0] == 2 && head[1] == 2 && ((head[2] as usize) << 8 | head[3] as usize) == width;
	if is_channel_packed {
		position += 4;
		for channel in 0..4 {
			let mut column = 0;
			while column < width {
				let code = read_bytes(position, 2)?[0] as usize;
				position += 1;
				let is_run = code > 128;
				let count = if is_run { code - 128 } else { code };
				if count == 0 || column + count > width {
					return Err(String::from("HdrImage: 되풀이 압축이 깨졌다."));
				}
				let source = read_bytes(position, if is_run { 1 } else { count })?;
				for index in 0..count {
					scanline[(column + index) * 4 + channel] = if is_run { source[0] } else { source[index] };
				}
				position += source.len();
				column += count;
			}
		}
		return Ok(position);
	}
	// 압축하지 않은 줄과 옛 되풀이 압축. (가수 셋이 모두 1 이면 앞 화소를 지수 바이트만큼 되풀이, 이어지면 256 배씩)
	let mut column = 0;
	let mut scale = 1usize;
	while column < width {
		let source = read_bytes(position, 4)?;
		if source[..3] == [1, 1, 1] {
			let count = (source[3] as usize).saturating_mul(scale);
			if column == 0 || column.saturating_add(count) > width {
				return Err(String::from("HdrImage: 옛 되풀이 압축이 깨졌다."));
			}
			for index in column * 4..(column + count) * 4 {
				scanline[index] = scanline[index - 4];
			}
			column += count;
			scale = scale.saturating_mul(256);
		}
		else {
			scanline[column * 4..column * 4 + 4].copy_from_slice(source);
			column += 1;
			scale = 1;
		}
		position += 4;
	}
	Ok(position)
}
