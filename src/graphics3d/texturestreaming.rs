//==============================================================================
//! 텍스처 스트리밍. (원본 graphics3d/texturestreaming.js)
//! - 밉 단계가 든 텍스처를 작은 단계부터 올려 바로 그리고, 화면에 크게 보이는 것부터 큰 단계를 프레임마다 나눠 올린다. 유니티의 Mipmap Streaming, 언리얼의 Texture Streaming 과 같은 자리다.
//! - Renderer3D::create_texture, create_compressed_texture, create_texture_async 의 옵션 is_streamed 를 켠 텍스처에만 걸린다. (기본 꺼짐)
//!   돌려받은 텍스처는 가장 작은 단계들(긴 쪽 64 이하)이 든 진짜 텍스처라 처음 프레임부터 그려진다. 큰 단계는 따로 짓고 툰 렌더러가 묶을 때 바꿔 묶는다. (재질과 그리기 꼴은 그대로 둔다)
//!   그래서 게임이 제 셰이더로 직접 묶는 곳은 get_current_texture 로 지금 텍스처를 받아 묶는다.
//! - 텍스처를 단계만큼만 다시 짓는다. TEXTURE_BASE_LEVEL 을 옮기는 길은 윈도우 브라우저(ANGLE D3D11)가 온 크기의 저장소를 잡아 메모리가 줄지 않는다.
//! - 얼마나 크게 보이는지는 툰 렌더러가 그리기마다 경계 구의 화면 높이로 알린다. 다른 길로 그리면 report_screen_height 로 알린다. 그림자 패스는 세지 않는다.
//!   바라는 단계는 긴 쪽 / (화면 높이 x 2) 의 로그를 내린 것이다. 최근 여덟 프레임 가운데 가장 크게 보인 것을 쓴다.
//! - 예산(set_memory_budget)은 다 올린 단계의 합에 건다. 모자라면 덜 보이는 것이 거친 단계를 쓰고, 이미 든 것은 자리가 필요할 때 놓는다. (set_unused_level_discarded 를 켜면 바로 놓는다)
//!   단계를 바꾸는 동안에는 짓는 텍스처 하나가 더 있다. (get_pending_byte_count)
//! - 품질 항목 TextureMipmapLimit 이 n 이면 n 보다 고운 단계는 올리지 않는다. (보통 텍스처와 달리 메모리도 준다) 이방성은 보통 텍스처와 같다.
//! - 올릴 바이트는 CPU 메모리에 쥔다. 압축 텍스처는 파일의 단계를 나눠 쥐고, 보통 그림은 지을 때 CPU 에서 밉 단계를 짓는다. (큰 그림은 로딩 동안 짓는다)
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::{mark_two_channel_texture, CompressedTexture, TextureUploadFormat};
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::graphics3d::renderer3d::ToonTextureOptions;
use crate::graphics3d::texturequality::{apply_bound_texture_quality, read_requested_texture_anisotropy, read_texture_level_count, read_texture_quality};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// 텍스처를 지을 때 쓰는 유닛. (Renderer3D::create_texture 와 같다)
const TEXTURE_UPLOAD_UNIT: u32 = 4;
/// 예산의 기본값. (유니티 Mipmap Streaming 의 기본 512 MB 와 같다)
const DEFAULT_MEMORY_BUDGET: u64 = 512 * 1024 * 1024;
/// 프레임마다 올리는 바이트의 기본값. (create_texture_async 의 한 프레임 몫과 같다)
const DEFAULT_UPLOAD_BYTES_PER_FRAME: u64 = 4 * 1024 * 1024;
/// 늘 올려 두는 작은 단계의 긴 쪽 한도. (화소)
const TAIL_SIZE: u32 = 64;
/// 화면 높이에 곱하는 넉넉함. (상자의 면은 경계 구보다 작고 구의 옆면은 접혀, 경계 구의 지름보다 텍스처가 촘촘하게 보인다)
const SCREEN_HEIGHT_MARGIN: f64 = 2.0;
/// 화면 높이를 기억하는 프레임 수. (그 가운데 가장 큰 값을 쓴다)
const HEIGHT_HISTORY_COUNT: usize = 8;
/// 예산을 나눌 때 이미 든 단계에 더 주는 몫. (비슷한 둘이 오가며 다시 올리지 않게)
const RESIDENT_LEVEL_BONUS: f64 = 0.25;
/// 화면 높이의 위 끝. (카메라가 물체 안에 들었을 때)
pub(crate) const MAXIMUM_SCREEN_HEIGHT: f64 = 1000000.0;
/// 선형 값을 sRGB 로 되돌리는 표의 칸 수. (어두운 끝에서도 반 단계보다 촘촘하다)
const LINEAR_TABLE_SIZE: usize = 16384;

//==============================================================================
/// sRGB 와 선형을 오가는 표. (sRGB 바이트 -> 선형 값, 선형 값의 칸 -> sRGB 바이트, 처음 쓸 때 짓는다)
//==============================================================================
fn read_color_table() -> &'static (Vec<f64>, Vec<u8>) {
	static COLOR_TABLE: std::sync::OnceLock<(Vec<f64>, Vec<u8>)> = std::sync::OnceLock::new();
	COLOR_TABLE.get_or_init(|| {
		let linear_table = (0..256)
			.map(|value| {
				let encoded = value as f64 / 255.0;
				if encoded <= 0.04045 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) }
			})
			.collect();
		let encoded_table = (0..LINEAR_TABLE_SIZE)
			.map(|index| {
				let linear = index as f64 / (LINEAR_TABLE_SIZE - 1) as f64;
				let encoded = if linear <= 0.0031308 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
				(encoded * 255.0 + 0.5).floor() as u8
			})
			.collect();
		(linear_table, encoded_table)
	})
}

//==============================================================================
/// RGBA 픽셀의 밉 단계를 CPU 에서 짓기. (2 x 2 평균, 홀수 크기의 남는 줄은 버린다, 원본과 바이트까지 같은 셈)
/// - is_linear_averaged 면 색 셋을 선형으로 풀어 평균 낸다. (GPU 가 sRGB 형식의 밉맵을 지을 때처럼) 알파는 그대로 평균 낸다.
///
/// # 돌려줌
/// 단계마다의 RGBA. (0 단계부터 1 x 1 까지)
//==============================================================================
pub(crate) fn build_mipmap_levels(pixels: Vec<u8>, width: u32, height: u32, is_linear_averaged: bool) -> Vec<Vec<u8>> {
	let level_count = read_texture_level_count(width, height) as usize;
	let (linear_table, encoded_table) = read_color_table();
	let mut level_bytes_list = Vec::with_capacity(level_count);
	level_bytes_list.push(pixels);
	let mut source_width = width as usize;
	let mut source_height = height as usize;
	for level in 1..level_count {
		let source: &[u8] = &level_bytes_list[level - 1];
		let target_width = (source_width >> 1).max(1);
		let target_height = (source_height >> 1).max(1);
		let mut target = Vec::with_capacity(target_width * target_height * 4);
		let right_step = if source_width > 1 { 4 } else { 0 };
		let bottom_step = if source_height > 1 { source_width * 4 } else { 0 };
		for y in 0..target_height {
			for x in 0..target_width {
				let first = (y * 2 * source_width + x * 2) * 4;
				let corner_list = [first, first + right_step, first + bottom_step, first + bottom_step + right_step];
				for channel in 0..4 {
					if is_linear_averaged && channel < 3 {
						let average = (linear_table[source[corner_list[0] + channel] as usize] + linear_table[source[corner_list[1] + channel] as usize] + linear_table[source[corner_list[2] + channel] as usize] + linear_table[source[corner_list[3] + channel] as usize]) / 4.0;
						target.push(encoded_table[(average * (LINEAR_TABLE_SIZE - 1) as f64 + 0.5).floor() as usize]);
					}
					else {
						let sum: u32 = corner_list.iter().map(|corner| source[corner + channel] as u32).sum();
						target.push(((sum + 2) >> 2) as u8);
					}
				}
			}
		}
		level_bytes_list.push(target);
		source_width = target_width;
		source_height = target_height;
	}
	level_bytes_list
}

//==============================================================================
/// 경계 구가 화면에서 차지하는 높이. (화소, 구에서 카메라에 가장 가까운 자리의 배율로 센다)
///
/// # 인자
/// - `elements`: 보기와 투영 행렬의 수 16. (화면 전체를 -1 ~ 1 로)
/// - `viewport_height`: 화면 높이. (화소)
/// - `sphere`: 가까운 자리를 찾을 구. ([x, y, z, 반지름])
/// - `object_radius`: 높이를 잴 물체의 반지름. (보통 구의 반지름, 인스턴스 묶음은 하나의 반지름)
///
/// # 돌려줌
/// 높이. (화소, 카메라가 구 안이면 아주 큰 값)
//==============================================================================
pub(crate) fn read_sphere_screen_height(elements: &[f64; 16], viewport_height: f64, sphere: [f64; 4], object_radius: f64) -> f64 {
	let depth = [elements[3], elements[7], elements[11]];
	let depth_square = depth[0] * depth[0] + depth[1] * depth[1] + depth[2] * depth[2];
	let mut up = [elements[1], elements[5], elements[9]];
	if depth_square > 0.0 {
		// 렌즈를 옮기거나 화면 칸에 그리는 투영은 세로 줄에 깊이 몫이 섞인다. 그 몫은 배율이 아니다.
		let ratio = (up[0] * depth[0] + up[1] * depth[1] + up[2] * depth[2]) / depth_square;
		for axis in 0..3 {
			up[axis] -= depth[axis] * ratio;
		}
	}
	let center_depth = depth[0] * sphere[0] + depth[1] * sphere[1] + depth[2] * sphere[2] + elements[15];
	let nearest_depth = center_depth - depth_square.sqrt() * sphere[3];
	let height = object_radius * (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt() * viewport_height;
	if nearest_depth * MAXIMUM_SCREEN_HEIGHT > height { height / nearest_depth } else { MAXIMUM_SCREEN_HEIGHT }
}

//==============================================================================
/// 스트리밍 텍스처 하나의 칸.
//==============================================================================
struct StreamedTexture {
	/// 돌려준 텍스처. (가장 작은 단계들이 든 것)
	texture: GlTexture,
	/// 지금 든 단계까지의 텍스처. (가장 작은 단계뿐이면 texture 와 같다)
	current_texture: GlTexture,
	width: u32,
	height: u32,
	format: TextureUploadFormat,
	level_bytes_list: Rc<Vec<Vec<u8>>>,
	/// 그 단계부터 끝까지의 바이트.
	chain_byte_count_list: Vec<u64>,
	/// 텍스처의 맨 위가 될 수 있는 단계. (고운 것부터, 마지막이 가장 작은 단계)
	top_level_list: Vec<u32>,
	tail_level: u32,
	resident_level: u32,
	desired_level: u32,
	target_level: u32,
	is_target_blocked: bool,
	/// 바라는 단계의 소수 값.
	raw_level: f64,
	is_filtered: bool,
	is_repeated: bool,
	requested_anisotropy: f64,
	priority: f64,
	requested_level: Option<u32>,
	/// 이번 프레임에 알린 가장 큰 화면 높이.
	reported_height: f64,
	height_list: [f64; HEIGHT_HISTORY_COUNT],
}

impl StreamedTexture {
	//==============================================================================
	/// 그 단계까지 들 때의 GPU 메모리. (늘 두는 가장 작은 단계의 텍스처까지)
	//==============================================================================
	fn read_byte_count(&self, level: u32) -> u64 {
		let tail_byte_count = self.chain_byte_count_list[self.tail_level as usize];
		if level == self.tail_level { tail_byte_count } else { tail_byte_count + self.chain_byte_count_list[level as usize] }
	}

	//==============================================================================
	/// 바라는 단계 셈하기. (못 박은 단계나 최근 프레임의 가장 큰 화면 높이로)
	//==============================================================================
	fn update_desired_level(&mut self, mipmap_bias: f64, mipmap_limit: u32) {
		let screen_height = self.height_list.iter().fold(0.0f64, |maximum, height| maximum.max(*height));
		self.raw_level = if let Some(requested_level) = self.requested_level {
			requested_level as f64
		}
		else if screen_height > 0.0 {
			(self.width.max(self.height) as f64 / (screen_height * SCREEN_HEIGHT_MARGIN)).log2() + mipmap_bias
		}
		else {
			self.tail_level as f64
		};
		self.desired_level = self.read_top_level(self.raw_level.floor().max(mipmap_limit as f64), mipmap_limit);
	}

	//==============================================================================
	/// 맨 위가 될 수 있는 단계로 맞추기. (바라는 단계보다 거칠지 않은 것 가운데 가장 거친 것, 해상도 한계는 넘지 않는다)
	//==============================================================================
	fn read_top_level(&self, level: f64, mipmap_limit: u32) -> u32 {
		let mut top_level = self.tail_level;
		for candidate_level in self.top_level_list.iter().rev() {
			if top_level as f64 <= level || *candidate_level < mipmap_limit {
				break;
			}
			top_level = *candidate_level;
		}
		top_level
	}

	//==============================================================================
	/// 이번에 갈 단계. (남은 바이트로 다 올릴 수 있는 가장 고운 단계, 없으면 지금보다 한 단계 고운 것)
	//==============================================================================
	fn read_next_level(&self, remaining_byte_count: u64) -> u32 {
		let mut next_level = self.target_level;
		for level in &self.top_level_list {
			if *level < self.target_level || *level >= self.resident_level {
				continue;
			}
			next_level = *level;
			if self.chain_byte_count_list[*level as usize] <= remaining_byte_count {
				break;
			}
		}
		next_level
	}
}

//==============================================================================
/// 짓는 중인 텍스처. (다 올리면 지금 것과 바꾼다)
//==============================================================================
struct StreamingJob {
	entry_index: usize,
	level: u32,
	texture: GlTexture,
	upload_level: u32,
	upload_row: u32,
}

//==============================================================================
/// 스트리밍의 속. (칸, 짓는 것, 이번 프레임의 보기)
//==============================================================================
struct StreamingState {
	/// 지은 차례의 칸.
	entry_list: Vec<StreamedTexture>,
	/// 돌려준 텍스처 -> 칸 번호.
	index_table: HashMap<GlTexture, usize>,
	job: Option<StreamingJob>,
	memory_budget: u64,
	/// 프레임마다 올릴 바이트. (u64::MAX 면 나누지 않는다)
	upload_bytes_per_frame: u64,
	is_unused_level_discarded: bool,
	mipmap_bias: f64,
	/// 프레임 차례.
	update_number: usize,
	last_frame_upload_byte_count: u64,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호.
	applied_change_serial: Option<u64>,
	/// 품질 항목 TextureMipmapLimit.
	mipmap_limit: u32,
	view_projection_elements: [f64; 16],
	viewport_height: f64,
	/// 지금 그리는 것의 화면 높이. (None 이면 세지 않는 그리기)
	draw_screen_height: Option<f64>,
}

//==============================================================================
/// 텍스처 스트리밍. (Renderer3D::get_texture_streaming 이 준다, 머리말)
///
/// # 예제
/// 바닥 텍스처를 스트리밍으로 짓고 예산을 정하기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{GlContext, ToonRenderer, ToonTextureOptions};
///
/// fn create_floor_texture(gl: &GlContext, renderer: &ToonRenderer, pixels: &[u8]) -> Result<GlTexture, String> {
/// 	let texture_streaming = renderer.get_texture_streaming();
/// 	texture_streaming.set_memory_budget(64 * 1024 * 1024);
/// 	let texture = renderer.create_texture(gl, 2048, 2048, pixels, ToonTextureOptions { is_streamed: true, ..ToonTextureOptions::default() })?;
/// 	texture_streaming.set_texture_priority(texture, 1.0);
/// 	println!("{:?} / {}", texture_streaming.get_resident_level(texture), texture_streaming.get_level_count(texture));
/// 	Ok(texture)
/// }
/// ```
//==============================================================================
pub struct TextureStreaming {
	state: RefCell<StreamingState>,
	/// 스트리밍 텍스처 수. (그리기마다 보는 값이라 따로 둔다)
	texture_count: Cell<usize>,
}

impl TextureStreaming {
	//==============================================================================
	/// 생성. (Renderer3D 가 하나 짓는다)
	//==============================================================================
	pub(crate) fn new() -> TextureStreaming {
		TextureStreaming {
			state: RefCell::new(StreamingState {
				entry_list: Vec::new(),
				index_table: HashMap::new(),
				job: None,
				memory_budget: DEFAULT_MEMORY_BUDGET,
				upload_bytes_per_frame: DEFAULT_UPLOAD_BYTES_PER_FRAME,
				is_unused_level_discarded: false,
				mipmap_bias: 0.0,
				update_number: 0,
				last_frame_upload_byte_count: 0,
				applied_change_serial: None,
				mipmap_limit: 0,
				view_projection_elements: [0.0; 16],
				viewport_height: 0.0,
				draw_screen_height: None,
			}),
			texture_count: Cell::new(0),
		}
	}

	//==============================================================================
	/// 예산 정하기. (기본 512 MiB)
	///
	/// # 인자
	/// - `byte_count`: 스트리밍 텍스처가 쓸 GPU 메모리. (바이트, 가장 작은 단계는 예산보다 많아도 늘 둔다)
	//==============================================================================
	pub fn set_memory_budget(&self, byte_count: u64) {
		self.state.borrow_mut().memory_budget = byte_count;
	}

	//==============================================================================
	/// 예산 반환.
	///
	/// # 돌려줌
	/// 예산. (바이트)
	//==============================================================================
	pub fn get_memory_budget(&self) -> u64 {
		self.state.borrow().memory_budget
	}

	//==============================================================================
	/// 프레임마다 올릴 바이트 정하기. (기본 4 MiB, 한 줄도 못 올릴 만큼 작으면 한 줄은 올린다)
	///
	/// # 인자
	/// - `byte_count`: begin_frame 한 번에 올릴 바이트. (0 이나 u64::MAX 면 나누지 않는다)
	//==============================================================================
	pub fn set_upload_bytes_per_frame(&self, byte_count: u64) {
		self.state.borrow_mut().upload_bytes_per_frame = if byte_count == 0 { u64::MAX } else { byte_count };
	}

	//==============================================================================
	/// 프레임마다 올릴 바이트 반환.
	///
	/// # 돌려줌
	/// 바이트. (나누지 않으면 u64::MAX)
	//==============================================================================
	pub fn get_upload_bytes_per_frame(&self) -> u64 {
		self.state.borrow().upload_bytes_per_frame
	}

	//==============================================================================
	/// 안 쓰는 단계를 예산이 남아도 놓을지 정하기. (기본 false, 자리가 필요할 때만 놓는다)
	/// - 켜면 멀어진 텍스처의 큰 단계를 바로 놓아 메모리가 늘 화면만큼만 들고, 다시 다가오면 다시 올린다. (유니티의 streamingTextureDiscardUnusedMips)
	///
	/// # 인자
	/// - `is_unused_level_discarded`: 바로 놓을지.
	//==============================================================================
	pub fn set_unused_level_discarded(&self, is_unused_level_discarded: bool) {
		self.state.borrow_mut().is_unused_level_discarded = is_unused_level_discarded;
	}

	//==============================================================================
	/// 안 쓰는 단계를 예산이 남아도 놓는지.
	///
	/// # 돌려줌
	/// 바로 놓으면 true.
	//==============================================================================
	pub fn is_unused_level_discarded(&self) -> bool {
		self.state.borrow().is_unused_level_discarded
	}

	//==============================================================================
	/// 모든 텍스처의 바라는 단계에 더할 값 정하기. (기본 0, 1 이면 한 단계 거칠게, -1 이면 한 단계 곱게)
	///
	/// # 인자
	/// - `mipmap_bias`: 더할 단계 수. (유한한 수가 아니면 0)
	//==============================================================================
	pub fn set_mipmap_bias(&self, mipmap_bias: f64) {
		self.state.borrow_mut().mipmap_bias = if mipmap_bias.is_finite() { mipmap_bias } else { 0.0 };
	}

	//==============================================================================
	/// 모든 텍스처의 바라는 단계에 더하는 값 반환.
	///
	/// # 돌려줌
	/// 단계 수.
	//==============================================================================
	pub fn get_mipmap_bias(&self) -> f64 {
		self.state.borrow().mipmap_bias
	}

	//==============================================================================
	/// 텍스처의 우선 순위 정하기. (기본 0, 예산을 나누고 올리는 차례에만 걸리고 바라는 단계는 그대로다)
	/// - 단계 수로 적는다. 1 이면 두 배 크게 보이는 것처럼 앞선다.
	///
	/// # 인자
	/// - `texture`: is_streamed 로 지은 텍스처. (아니면 아무것도 하지 않는다)
	/// - `priority`: 우선 순위. (유한한 수가 아니면 0)
	//==============================================================================
	pub fn set_texture_priority(&self, texture: GlTexture, priority: f64) {
		if let Some(entry) = self.state.borrow_mut().find_entry_mut(texture) {
			entry.priority = if priority.is_finite() { priority } else { 0.0 };
		}
	}

	//==============================================================================
	/// 텍스처의 우선 순위 반환.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 우선 순위. (스트리밍 텍스처가 아니면 0)
	//==============================================================================
	pub fn get_texture_priority(&self, texture: GlTexture) -> f64 {
		self.state.borrow().find_entry(texture).map_or(0.0, |entry| entry.priority)
	}

	//==============================================================================
	/// 텍스처의 바라는 단계를 못 박기. (컷신이 시작하기 전에 미리 올릴 때처럼 화면 크기로 어림할 수 없을 때)
	/// - 예산과 품질의 해상도 한계는 그대로 걸린다. 놓고 싶지 않으면 우선 순위도 올린다.
	///
	/// # 인자
	/// - `texture`: is_streamed 로 지은 텍스처. (아니면 아무것도 하지 않는다)
	/// - `level`: 단계. (0 이 가장 크다, None 이면 화면 크기로 되돌린다)
	//==============================================================================
	pub fn set_requested_level(&self, texture: GlTexture, level: Option<u32>) {
		if let Some(entry) = self.state.borrow_mut().find_entry_mut(texture) {
			entry.requested_level = level;
		}
	}

	//==============================================================================
	/// 못 박은 단계 반환.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 단계. (못 박지 않았거나 스트리밍 텍스처가 아니면 None)
	//==============================================================================
	pub fn get_requested_level(&self, texture: GlTexture) -> Option<u32> {
		self.state.borrow().find_entry(texture).and_then(|entry| entry.requested_level)
	}

	//==============================================================================
	/// 이번 프레임에 이 텍스처를 쓰는 물체의 화면 높이 알리기. (툰 렌더러를 거치지 않고 그리는 곳, 툰 렌더러는 스스로 알린다)
	/// - 같은 프레임에 여러 번 부르면 가장 큰 값을 쓴다. 보이는 동안 프레임마다 부른다.
	///
	/// # 인자
	/// - `texture`: is_streamed 로 지은 텍스처. (아니면 아무것도 하지 않는다)
	/// - `screen_height`: 텍스처가 한 번 덮는 물체의 화면 높이. (화소)
	//==============================================================================
	pub fn report_screen_height(&self, texture: GlTexture, screen_height: f64) {
		if let Some(entry) = self.state.borrow_mut().find_entry_mut(texture) {
			if screen_height > entry.reported_height {
				entry.reported_height = screen_height.min(MAXIMUM_SCREEN_HEIGHT);
			}
		}
	}

	//==============================================================================
	/// 스트리밍 텍스처인지.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// is_streamed 로 지어 스트리밍되면 true. (작아서 보통 텍스처로 지은 것은 false)
	//==============================================================================
	pub fn is_streamed_texture(&self, texture: GlTexture) -> bool {
		self.state.borrow().index_table.contains_key(&texture)
	}

	//==============================================================================
	/// 지금 든 단계까지의 텍스처 반환. (제 셰이더로 직접 묶을 때, 단계가 바뀌면 텍스처도 바뀌므로 프레임마다 다시 받는다)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 지금 텍스처. (스트리밍 텍스처가 아니면 받은 것 그대로)
	//==============================================================================
	pub fn get_current_texture(&self, texture: GlTexture) -> GlTexture {
		self.state.borrow().find_entry(texture).map_or(texture, |entry| entry.current_texture)
	}

	//==============================================================================
	/// 지금 든 가장 큰 단계 반환. (원본은 스트리밍 텍스처가 아니면 -1)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 단계. (0 이 가장 크다, 스트리밍 텍스처가 아니면 None)
	//==============================================================================
	pub fn get_resident_level(&self, texture: GlTexture) -> Option<u32> {
		self.state.borrow().find_entry(texture).map(|entry| entry.resident_level)
	}

	//==============================================================================
	/// 바라는 단계 반환. (예산을 보기 전, 마지막 begin_frame 에서 셈한 것, 원본은 스트리밍 텍스처가 아니면 -1)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 단계. (스트리밍 텍스처가 아니면 None)
	//==============================================================================
	pub fn get_desired_level(&self, texture: GlTexture) -> Option<u32> {
		self.state.borrow().find_entry(texture).map(|entry| entry.desired_level)
	}

	//==============================================================================
	/// 단계 수 반환.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 단계 수. (스트리밍 텍스처가 아니면 0)
	//==============================================================================
	pub fn get_level_count(&self, texture: GlTexture) -> usize {
		self.state.borrow().find_entry(texture).map_or(0, |entry| entry.level_bytes_list.len())
	}

	//==============================================================================
	/// 스트리밍 텍스처 수 반환.
	///
	/// # 돌려줌
	/// 텍스처 수.
	//==============================================================================
	pub fn get_texture_count(&self) -> usize {
		self.texture_count.get()
	}

	//==============================================================================
	/// 다 올린 단계의 GPU 메모리 반환. (예산과 견주는 값)
	///
	/// # 돌려줌
	/// 바이트. (늘 두는 가장 작은 단계까지)
	//==============================================================================
	pub fn get_resident_byte_count(&self) -> u64 {
		self.state.borrow().read_resident_byte_count()
	}

	//==============================================================================
	/// 짓는 중인 텍스처의 GPU 메모리 반환. (다 올리면 옛 것과 바꾸고 옛 것을 지운다)
	///
	/// # 돌려줌
	/// 바이트. (짓는 것이 없으면 0)
	//==============================================================================
	pub fn get_pending_byte_count(&self) -> u64 {
		let state = self.state.borrow();
		state.job.as_ref().map_or(0, |job| state.entry_list[job.entry_index].chain_byte_count_list[job.level as usize])
	}

	//==============================================================================
	/// 마지막 프레임에 올린 바이트 반환. (텍스처를 지을 때 올린 가장 작은 단계는 세지 않는다)
	///
	/// # 돌려줌
	/// 바이트.
	//==============================================================================
	pub fn get_last_frame_upload_byte_count(&self) -> u64 {
		self.state.borrow().last_frame_upload_byte_count
	}

	//==============================================================================
	/// 보통 그림을 스트리밍으로 짓기. (Renderer3D::create_texture 가 부른다)
	///
	/// # 돌려줌
	/// 텍스처. 작아서 나눌 것이 없으면 None.
	//==============================================================================
	pub(crate) fn create_texture(&self, gl: &GlContext, width: u32, height: u32, pixels: &[u8], options: ToonTextureOptions, color_space: ColorSpace) -> Result<Option<GlTexture>, String> {
		let byte_count = width as usize * height as usize * 4;
		if width.max(height) <= TAIL_SIZE || width == 0 || height == 0 || pixels.len() < byte_count {
			return Ok(None);
		}
		let is_linear_color = color_space == ColorSpace::Linear && options.is_color_data;
		let level_bytes_list = Rc::new(build_mipmap_levels(pixels[..byte_count].to_vec(), width, height, is_linear_color));
		let internal_format = if is_linear_color { glow::SRGB8_ALPHA8 } else { glow::RGBA8 };
		let format = TextureUploadFormat { internal_format, block_width: 1, block_height: 1, block_byte_count: 4, size_step: 1, is_two_channel: false, is_compressed: false };
		self.create_entry(gl, width, height, format, level_bytes_list, options)
	}

	//==============================================================================
	/// 압축 텍스처를 스트리밍으로 짓기. (Renderer3D::create_compressed_texture 가 부른다)
	///
	/// # 돌려줌
	/// 텍스처. 단계가 하나거나 작아서 나눌 것이 없으면 None. 기기가 받지 않는 꼴이면 Err.
	//==============================================================================
	pub(crate) fn create_compressed_texture(&self, gl: &GlContext, compressed_texture: &CompressedTexture, options: ToonTextureOptions, color_space: ColorSpace) -> Result<Option<GlTexture>, String> {
		compressed_texture.check_surface_alpha()?;
		// 누르지 않은 실수 꼴은 단계를 압축 부르기로 나눠 올리지 못한다. (한 번에 올린다)
		if compressed_texture.is_uncompressed() {
			return Ok(None);
		}
		let width = compressed_texture.get_width();
		let height = compressed_texture.get_height();
		if compressed_texture.get_level_count() < 2 || width.max(height) <= TAIL_SIZE {
			return Ok(None);
		}
		let format = compressed_texture.read_upload_format(gl, color_space == ColorSpace::Linear && options.is_color_data)?;
		self.create_entry(gl, width, height, format, compressed_texture.share_level_bytes_list(), options)
	}

	//==============================================================================
	/// 칸을 짓고 가장 작은 단계들을 올리기. (나눌 단계가 없으면 None)
	//==============================================================================
	fn create_entry(&self, gl: &GlContext, width: u32, height: u32, format: TextureUploadFormat, level_bytes_list: Rc<Vec<Vec<u8>>>, options: ToonTextureOptions) -> Result<Option<GlTexture>, String> {
		let level_count = level_bytes_list.len();
		let mut chain_byte_count_list = vec![0u64; level_count];
		for level in (0..level_count).rev() {
			chain_byte_count_list[level] = level_bytes_list[level].len() as u64 + chain_byte_count_list.get(level + 1).copied().unwrap_or(0);
		}
		// 텍스처의 맨 위가 될 수 있는 단계. (BC 는 맨 위의 너비와 높이가 4 의 배수여야 한다)
		let mut top_level_list = Vec::new();
		for level in 0..level_count as u32 {
			if !(width >> level).max(1).is_multiple_of(format.size_step) || !(height >> level).max(1).is_multiple_of(format.size_step) {
				continue;
			}
			top_level_list.push(level);
			if (width >> level).max(height >> level) <= TAIL_SIZE {
				break;
			}
		}
		let tail_level = top_level_list.last().copied().unwrap_or(0);
		if tail_level == 0 {
			return Ok(None);
		}
		let texture = create_tracked_texture(gl)?;
		let mut entry = StreamedTexture {
			texture,
			current_texture: texture,
			width,
			height,
			format,
			level_bytes_list,
			chain_byte_count_list,
			top_level_list,
			tail_level,
			resident_level: tail_level,
			desired_level: tail_level,
			target_level: tail_level,
			is_target_blocked: false,
			raw_level: tail_level as f64,
			is_filtered: options.is_filtered,
			is_repeated: options.is_repeated,
			requested_anisotropy: read_requested_texture_anisotropy(options.is_filtered, options.anisotropy),
			priority: 0.0,
			requested_level: None,
			reported_height: 0.0,
			height_list: [0.0; HEIGHT_HISTORY_COUNT],
		};
		let mut job = StreamingJob { entry_index: 0, level: tail_level, texture, upload_level: tail_level, upload_row: 0 };
		begin_upload(gl);
		define_storage(gl, &entry, texture, tail_level);
		upload_rows(gl, &mut entry, &mut job, u64::MAX, false);
		end_upload(gl);
		if format.is_two_channel {
			mark_two_channel_texture(texture);
		}
		let mut state = self.state.borrow_mut();
		let entry_index = state.entry_list.len();
		state.entry_list.push(entry);
		state.index_table.insert(texture, entry_index);
		self.texture_count.set(entry_index + 1);
		Ok(Some(texture))
	}

	//==============================================================================
	/// 스트리밍 텍스처 지우기. (Renderer3D::delete_texture 가 부른다, 스트리밍 텍스처라 지웠으면 true)
	//==============================================================================
	pub(crate) fn delete_texture(&self, gl: &GlContext, texture: GlTexture) -> bool {
		let mut state = self.state.borrow_mut();
		let Some(entry_index) = state.index_table.remove(&texture)
		else {
			return false;
		};
		if state.job.as_ref().is_some_and(|job| job.entry_index == entry_index) {
			state.cancel_job(gl);
		}
		let entry = state.entry_list.remove(entry_index);
		delete_tracked_texture(gl, entry.texture);
		if entry.current_texture != entry.texture {
			delete_tracked_texture(gl, entry.current_texture);
		}
		// 뒤 칸의 번호를 당긴다.
		for index in state.index_table.values_mut() {
			if *index > entry_index {
				*index -= 1;
			}
		}
		if let Some(job) = state.job.as_mut() {
			if job.entry_index > entry_index {
				job.entry_index -= 1;
			}
		}
		self.texture_count.set(state.entry_list.len());
		true
	}

	//==============================================================================
	/// 모두 지우기. (렌더러를 지울 때)
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		let texture_list: Vec<GlTexture> = self.state.borrow().entry_list.iter().map(|entry| entry.texture).collect();
		for texture in texture_list {
			self.delete_texture(gl, texture);
		}
	}

	//==============================================================================
	/// 프레임 하나 나아가기. (Renderer3D::begin_frame 의 첫머리, 지난 프레임에 알린 화면 높이로 단계를 정하고 정한 바이트까지 올린다)
	//==============================================================================
	pub(crate) fn update(&self, gl: &GlContext) {
		let mut state = self.state.borrow_mut();
		state.last_frame_upload_byte_count = 0;
		if state.entry_list.is_empty() {
			return;
		}
		begin_upload(gl);
		state.apply_quality(gl);
		let history_index = state.update_number % HEIGHT_HISTORY_COUNT;
		state.update_number += 1;
		let mipmap_bias = state.mipmap_bias;
		let mipmap_limit = state.mipmap_limit;
		for entry in &mut state.entry_list {
			entry.height_list[history_index] = entry.reported_height;
			entry.reported_height = 0.0;
			entry.update_desired_level(mipmap_bias, mipmap_limit);
		}
		state.update_target_levels();
		state.advance_jobs(gl);
		end_upload(gl);
	}

	//==============================================================================
	/// 이번 프레임의 보기 정하기. (Renderer3D::begin_frame 의 끝머리)
	//==============================================================================
	pub(crate) fn set_frame_view(&self, view_projection_elements: &[f32], viewport_height: f64) {
		let mut state = self.state.borrow_mut();
		for (target, element) in state.view_projection_elements.iter_mut().zip(view_projection_elements) {
			*target = *element as f64;
		}
		state.viewport_height = viewport_height;
		state.draw_screen_height = None;
	}

	//==============================================================================
	/// 지금 그리는 것의 화면 높이 정하기. (툰 렌더러가 그리기마다 부른다, None 이면 세지 않는 그리기)
	/// - screen_height_reader 는 보기와 투영, 화면 높이를 받아 경계의 화면 높이를 셈한다. 텍스처가 물체를 덮는 배(uv_scale)로 나눠 적는다.
	/// - 원본은 스트리밍 텍스처를 묶을 때까지 셈을 미룬다. 값은 같다.
	//==============================================================================
	pub(crate) fn set_draw(&self, uv_scale: f64, screen_height_reader: Option<&dyn Fn(&[f64; 16], f64) -> f64>) {
		let mut state = self.state.borrow_mut();
		state.draw_screen_height = screen_height_reader.map(|screen_height_reader| {
			let screen_height = screen_height_reader(&state.view_projection_elements, state.viewport_height);
			if uv_scale > 0.0 { (screen_height / uv_scale).min(MAXIMUM_SCREEN_HEIGHT) } else { MAXIMUM_SCREEN_HEIGHT }
		});
	}

	//==============================================================================
	/// 묶을 텍스처 반환. (스트리밍 텍스처면 지금 텍스처로 바꾸고, 지금 그리는 것의 화면 높이를 적는다)
	//==============================================================================
	pub(crate) fn resolve_texture(&self, texture: GlTexture) -> GlTexture {
		if self.texture_count.get() == 0 {
			return texture;
		}
		let mut state = self.state.borrow_mut();
		let draw_screen_height = state.draw_screen_height;
		let Some(entry) = state.find_entry_mut(texture)
		else {
			return texture;
		};
		if let Some(screen_height) = draw_screen_height {
			entry.reported_height = entry.reported_height.max(screen_height);
		}
		entry.current_texture
	}
}

impl StreamingState {
	//==============================================================================
	/// 텍스처의 칸 찾기.
	//==============================================================================
	fn find_entry(&self, texture: GlTexture) -> Option<&StreamedTexture> {
		self.index_table.get(&texture).map(|entry_index| &self.entry_list[*entry_index])
	}

	//==============================================================================
	/// 고칠 수 있는 텍스처의 칸 찾기.
	//==============================================================================
	fn find_entry_mut(&mut self, texture: GlTexture) -> Option<&mut StreamedTexture> {
		self.index_table.get(&texture).map(|entry_index| &mut self.entry_list[*entry_index])
	}

	//==============================================================================
	/// 다 올린 단계의 GPU 메모리 합.
	//==============================================================================
	fn read_resident_byte_count(&self) -> u64 {
		self.entry_list.iter().map(|entry| entry.read_byte_count(entry.resident_level)).sum()
	}

	//==============================================================================
	/// 품질 항목 따르기. (바뀌었을 때만 해상도 한계와 이방성을 다시 건다)
	//==============================================================================
	fn apply_quality(&mut self, gl: &GlContext) {
		let texture_quality = read_texture_quality();
		if texture_quality.change_serial == self.applied_change_serial {
			return;
		}
		self.applied_change_serial = texture_quality.change_serial;
		self.mipmap_limit = texture_quality.mipmap_limit.max(0) as u32;
		for entry in &self.entry_list {
			apply_texture_quality(gl, entry, entry.texture, entry.tail_level, true);
			if entry.current_texture != entry.texture {
				apply_texture_quality(gl, entry, entry.current_texture, entry.resident_level, true);
			}
		}
		if let Some(job) = &self.job {
			apply_texture_quality(gl, &self.entry_list[job.entry_index], job.texture, job.level, true);
		}
	}

	//==============================================================================
	/// 예산을 나눠 목표 단계 정하기. (가장 모자란 것부터 한 단계씩 준다)
	/// - 모자람은 그 단계가 바라는 단계보다 거친 만큼에 우선 순위를 더한 것이다. 단계마다 하나씩 줄어들므로 한 번 늘어놓고 차례로 준다.
	//==============================================================================
	fn update_target_levels(&mut self) {
		let mut step_list: Vec<(f64, usize, u32)> = Vec::new();
		let mut byte_count = 0u64;
		for (entry_index, entry) in self.entry_list.iter_mut().enumerate() {
			entry.target_level = entry.tail_level;
			entry.is_target_blocked = false;
			byte_count += entry.chain_byte_count_list[entry.tail_level as usize];
			for level_index in (0..entry.top_level_list.len().saturating_sub(1)).rev() {
				let level = entry.top_level_list[level_index];
				if level < entry.desired_level {
					break;
				}
				let bonus = if level >= entry.resident_level { RESIDENT_LEVEL_BONUS } else { 0.0 };
				step_list.push((entry.top_level_list[level_index + 1] as f64 - entry.raw_level + entry.priority + bonus, entry_index, level));
			}
		}
		// 같은 모자람이면 넣은 차례 그대로. (안정 정렬)
		step_list.sort_by(|first, second| second.0.total_cmp(&first.0));
		for (_, entry_index, level) in step_list {
			let entry = &mut self.entry_list[entry_index];
			if entry.is_target_blocked {
				continue;
			}
			let step_byte_count = entry.read_byte_count(level) - entry.read_byte_count(entry.target_level);
			if byte_count + step_byte_count > self.memory_budget {
				entry.is_target_blocked = true;
				continue;
			}
			byte_count += step_byte_count;
			entry.target_level = level;
		}
	}

	//==============================================================================
	/// 정한 바이트까지 짓고 바꾸기.
	//==============================================================================
	fn advance_jobs(&mut self, gl: &GlContext) {
		let mut remaining_byte_count = self.upload_bytes_per_frame;
		while remaining_byte_count > 0 {
			if self.is_job_stale() {
				self.cancel_job(gl);
			}
			if self.job.is_none() && !self.start_job(gl, remaining_byte_count) {
				break;
			}
			let Some(mut job) = self.job.take()
			else {
				break;
			};
			// 이번 프레임에 아직 아무것도 올리지 않았으면 한 줄은 올린다. (한 줄이 한도보다 커도 나아가게)
			let is_progress_forced = self.last_frame_upload_byte_count == 0;
			let entry = &mut self.entry_list[job.entry_index];
			let byte_count = upload_rows(gl, entry, &mut job, remaining_byte_count, is_progress_forced);
			self.last_frame_upload_byte_count += byte_count;
			remaining_byte_count = remaining_byte_count.saturating_sub(byte_count);
			if (job.upload_level as usize) < entry.level_bytes_list.len() {
				self.job = Some(job);
				break;
			}
			// 다 지은 것으로 바꾸고 옛 것을 지운다.
			if entry.current_texture != entry.texture {
				delete_tracked_texture(gl, entry.current_texture);
			}
			entry.current_texture = job.texture;
			entry.resident_level = job.level;
		}
	}

	//==============================================================================
	/// 다음에 지을 것 고르기. (놓기만 하면 되는 것은 바로 놓는다, 지을 것을 정했으면 true)
	//==============================================================================
	fn start_job(&mut self, gl: &GlContext, remaining_byte_count: u64) -> bool {
		loop {
			let resident_byte_count = self.read_resident_byte_count();
			let mut neediest: Option<(usize, f64)> = None;
			let mut idlest: Option<(usize, f64)> = None;
			let mut is_limit_exceeded = false;
			for (entry_index, entry) in self.entry_list.iter().enumerate() {
				let need = entry.resident_level as f64 - entry.raw_level + entry.priority;
				if entry.resident_level > entry.target_level && neediest.is_none_or(|(_, neediest_need)| need > neediest_need) {
					neediest = Some((entry_index, need));
				}
				if entry.resident_level < entry.target_level {
					// 품질의 해상도 한계보다 고운 것은 쓸 일이 없어 먼저 놓는다.
					let is_over_limit = entry.resident_level < self.mipmap_limit;
					let idle_need = if is_over_limit { f64::NEG_INFINITY } else { need };
					is_limit_exceeded = is_limit_exceeded || is_over_limit;
					if idlest.is_none_or(|(_, idlest_need)| idle_need < idlest_need) {
						idlest = Some((entry_index, idle_need));
					}
				}
			}
			let mut choice: Option<(usize, u32)> = None;
			if let Some((entry_index, _)) = neediest {
				if resident_byte_count <= self.memory_budget {
					let entry = &self.entry_list[entry_index];
					let level = entry.read_next_level(remaining_byte_count);
					let next_byte_count = resident_byte_count - entry.read_byte_count(entry.resident_level) + entry.read_byte_count(level);
					if next_byte_count <= self.memory_budget {
						choice = Some((entry_index, level));
					}
				}
			}
			if let (None, Some((entry_index, _))) = (choice, idlest) {
				if neediest.is_some() || resident_byte_count > self.memory_budget || self.is_unused_level_discarded || is_limit_exceeded {
					choice = Some((entry_index, self.entry_list[entry_index].target_level));
				}
			}
			let Some((entry_index, level)) = choice
			else {
				return false;
			};
			let entry = &mut self.entry_list[entry_index];
			if level == entry.tail_level {
				// 가장 작은 단계는 늘 있으므로 지금 것을 지우기만 한다.
				delete_tracked_texture(gl, entry.current_texture);
				entry.current_texture = entry.texture;
				entry.resident_level = level;
				continue;
			}
			let Ok(texture) = create_tracked_texture(gl)
			else {
				return false;
			};
			define_storage(gl, entry, texture, level);
			self.job = Some(StreamingJob { entry_index, level, texture, upload_level: level, upload_row: 0 });
			return true;
		}
	}

	//==============================================================================
	/// 짓던 것이 쓸모없어졌는지. (고운 쪽으로 가던 것이 목표보다 고와졌거나, 놓던 것이 다시 필요해졌을 때)
	//==============================================================================
	fn is_job_stale(&self) -> bool {
		let Some(job) = &self.job
		else {
			return false;
		};
		let entry = &self.entry_list[job.entry_index];
		if job.level < entry.resident_level {
			return job.level < entry.target_level;
		}
		entry.target_level <= entry.resident_level
	}

	//==============================================================================
	/// 짓던 것 버리기.
	//==============================================================================
	fn cancel_job(&mut self, gl: &GlContext) {
		if let Some(job) = self.job.take() {
			delete_tracked_texture(gl, job.texture);
		}
	}
}

//==============================================================================
/// 텍스처 하나 만들기.
//==============================================================================
fn create_tracked_texture(gl: &GlContext) -> Result<GlTexture, String> {
	unsafe { crate::core::glstatecache::create_texture(gl) }
}

//==============================================================================
/// 텍스처 하나 지우기.
//==============================================================================
fn delete_tracked_texture(gl: &GlContext, texture: GlTexture) {
	unsafe {
		crate::core::glstatecache::delete_texture(gl, texture);
	}
}

//==============================================================================
/// 올리기 시작. (Renderer3D::create_texture 와 같이 제 유닛에 묶는다)
//==============================================================================
fn begin_upload(gl: &GlContext) {
	unsafe {
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UPLOAD_UNIT);
	}
}

//==============================================================================
/// 올리기 끝. (풀고 유닛 0 을 고른 채 둔다)
//==============================================================================
fn end_upload(gl: &GlContext) {
	unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
	}
}

//==============================================================================
/// 텍스처 하나에 품질 걸기. (맨 위 단계만큼 덜어 낸 해상도 한계, 이방성, 묶은 채 둔다)
//==============================================================================
fn apply_texture_quality(gl: &GlContext, entry: &StreamedTexture, texture: GlTexture, top_level: u32, is_reapplied: bool) {
	let texture_quality = read_texture_quality();
	unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		apply_bound_texture_quality(gl, entry.requested_anisotropy, entry.level_bytes_list.len() as u32 - top_level, texture_quality.anisotropy_quality, texture_quality.mipmap_limit - top_level as i32, is_reapplied);
	}
}

//==============================================================================
/// 그 단계부터 든 빈 저장소 잡기. (거르기, 감싸기, 품질까지, 묶은 채 둔다)
/// - WebGL2 와 GLES 3 은 glTexStorage2D 로 잡는다. (압축 꼴의 빈 단계를 잡는 유일한 길)
///   데스크탑은 GL 3.3 에 glTexStorage2D 가 없어 단계마다 빈 glTexImage2D 로 잡는다. (압축 내부 형식도 받는다)
//==============================================================================
fn define_storage(gl: &GlContext, entry: &StreamedTexture, texture: GlTexture, top_level: u32) {
	let level_count = entry.level_bytes_list.len() as u32 - top_level;
	let internal_format = entry.format.internal_format;
	let read_size = |level: u32| ((entry.width >> level).max(1) as i32, (entry.height >> level).max(1) as i32);
	unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		if gl.read_opengl_device("tex_storage_2d").is_texture_storage_supported() {
			let (width, height) = read_size(top_level);
			gl.tex_storage_2d(glow::TEXTURE_2D, level_count as i32, internal_format, width, height);
		}
		else {
			for level_index in 0..level_count {
				let (width, height) = read_size(top_level + level_index);
				gl.tex_image_2d(glow::TEXTURE_2D, level_index as i32, internal_format as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			}
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, level_count as i32 - 1);
		}
		let wrap = if entry.is_repeated { glow::REPEAT } else { glow::CLAMP_TO_EDGE };
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, if entry.is_filtered { glow::LINEAR_MIPMAP_LINEAR } else { glow::NEAREST_MIPMAP_NEAREST } as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, if entry.is_filtered { glow::LINEAR } else { glow::NEAREST } as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, wrap as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, wrap as i32);
	}
	apply_texture_quality(gl, entry, texture, top_level, false);
}

//==============================================================================
/// 짓는 텍스처에 줄 띠를 이어 올리기. (한도까지, 단계가 끝나면 다음 단계로, is_progress_forced 면 한도보다 커도 한 줄은 올린다)
///
/// # 돌려줌
/// 올린 바이트.
//==============================================================================
fn upload_rows(gl: &GlContext, entry: &mut StreamedTexture, job: &mut StreamingJob, byte_limit: u64, is_progress_forced: bool) -> u64 {
	let format = entry.format;
	let mut uploaded_byte_count = 0u64;
	unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(job.texture));
		crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 1);
	}
	while (job.upload_level as usize) < entry.level_bytes_list.len() {
		let width = (entry.width >> job.upload_level).max(1);
		let height = (entry.height >> job.upload_level).max(1);
		let row_byte_count = width.div_ceil(format.block_width) as u64 * format.block_byte_count;
		let row_count = height.div_ceil(format.block_height);
		let mut upload_row_count = (byte_limit.saturating_sub(uploaded_byte_count) / row_byte_count).min((row_count - job.upload_row) as u64) as u32;
		if upload_row_count == 0 {
			if !is_progress_forced || uploaded_byte_count > 0 {
				break;
			}
			upload_row_count = 1;
		}
		let top = job.upload_row * format.block_height;
		let band_height = (upload_row_count * format.block_height).min(height - top);
		let bytes = &entry.level_bytes_list[job.upload_level as usize][(job.upload_row as u64 * row_byte_count) as usize..((job.upload_row + upload_row_count) as u64 * row_byte_count) as usize];
		let level_index = (job.upload_level - job.level) as i32;
		unsafe {
			if format.is_compressed {
				gl.compressed_tex_sub_image_2d(glow::TEXTURE_2D, level_index, 0, top as i32, width as i32, band_height as i32, format.internal_format, glow::CompressedPixelUnpackData::Slice(bytes));
			}
			else {
				gl.tex_sub_image_2d(glow::TEXTURE_2D, level_index, 0, top as i32, width as i32, band_height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(bytes)));
			}
		}
		uploaded_byte_count += upload_row_count as u64 * row_byte_count;
		job.upload_row += upload_row_count;
		if job.upload_row >= row_count {
			job.upload_row = 0;
			job.upload_level += 1;
		}
	}
	uploaded_byte_count
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::base::matrix4::Matrix4;
	use crate::base::vector3::Vector3;

	//==============================================================================
	/// CPU 에서 지은 밉 단계가 손으로 센 값이고, 정해진 잡음 그림의 모든 단계가 원본(tests/graphics3d/texturestreaming.test.mjs)과 바이트까지 같다.
	//==============================================================================
	#[test]
	fn mipmap_levels_match_original() {
		let pixels = vec![0, 10, 255, 255, 1, 20, 255, 0, 2, 30, 0, 255, 3, 41, 0, 0];
		assert_eq!(build_mipmap_levels(pixels.clone(), 2, 2, false), vec![pixels.clone(), vec![2, 25, 128, 128]]);
		assert_eq!(build_mipmap_levels(pixels, 2, 2, true)[1], vec![1, 28, 188, 128]);
		let odd_levels = build_mipmap_levels((0..20).map(|index| (index / 4 * 10) as u8).collect(), 5, 1, false);
		assert_eq!(odd_levels.iter().map(|level| level.len() / 4).collect::<Vec<usize>>(), vec![5, 2, 1]);
		assert_eq!([odd_levels[1][0], odd_levels[1][4], odd_levels[2][0]], [5, 25, 15]);
		let mut random_state = 7u32;
		let noise_pixels: Vec<u8> = (0..37 * 64 * 4)
			.map(|_| {
				random_state = random_state.wrapping_mul(1664525).wrapping_add(1013904223);
				(random_state >> 24) as u8
			})
			.collect();
		let hash_levels = |level_list: Vec<Vec<u8>>| level_list.iter().flatten().fold(0u32, |hash, value| hash.wrapping_mul(31).wrapping_add(*value as u32));
		assert_eq!(hash_levels(build_mipmap_levels(noise_pixels.clone(), 37, 64, false)), 3070425059);
		assert_eq!(hash_levels(build_mipmap_levels(noise_pixels, 37, 64, true)), 3708151910);
	}

	//==============================================================================
	/// 경계 구의 화면 높이. (원본과 같은 값: 원근, 묶음의 하나, 카메라가 구 안, 화면 칸, 직교)
	//==============================================================================
	#[test]
	fn sphere_screen_height() {
		let mut projection = Matrix4::create_perspective(0.5f64.atan() * 2.0, 1.0, 0.1, 100.0);
		projection.multiply(&Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
		let elements: [f64; 16] = std::array::from_fn(|index| projection.elements[index] as f64);
		assert!((read_sphere_screen_height(&elements, 600.0, [0.0, 0.0, 0.0, 1.0], 1.0) - 600.0 * 2.0 / 9.0).abs() < 0.001);
		assert!((read_sphere_screen_height(&elements, 600.0, [0.0, 0.0, 0.0, 4.0], 1.0) - 600.0 * 2.0 / 6.0).abs() < 0.001);
		assert_eq!(read_sphere_screen_height(&elements, 600.0, [0.0, 0.0, 9.5, 1.0], 1.0), MAXIMUM_SCREEN_HEIGHT);
		let mut rect_elements = elements;
		for column in 0..4 {
			rect_elements[column * 4 + 1] = elements[column * 4 + 1] * 0.5 + elements[column * 4 + 3] * 0.5;
		}
		assert!((read_sphere_screen_height(&rect_elements, 600.0, [0.0, 0.0, 0.0, 1.0], 1.0) - 600.0 / 9.0).abs() < 0.001);
		let orthographic_elements = [0.2, 0.0, 0.0, 0.0, 0.0, 0.2, 0.0, 0.0, 0.0, 0.0, -0.1, 0.0, 0.0, 0.0, 0.0, 1.0];
		assert!((read_sphere_screen_height(&orthographic_elements, 600.0, [3.0, 2.0, -50.0, 1.0], 1.0) - 120.0).abs() < 1e-9);
	}
}
