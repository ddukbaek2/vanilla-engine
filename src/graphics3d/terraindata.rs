//==============================================================================
//! 지형 자료. (vanilla.js graphics3d/terraindata.js 의 TerrainData, 정사각 격자의 높이와 레이어 무게, 유니티 TerrainData 자리)
//! - 좌표는 지형 기준이다. 원점은 격자의 첫 점(모서리)이고 칸은 +x 와 +z 로 이어지며 높이는 y 다. 월드 자리에서 읽으려면 Terrain3D 의 read_world_height 와 raycast 를 쓴다.
//! - 높이: 한 변이 2^n + 1 인 점(3 ~ 4097)의 f32. 점 (column, row) 는 heights[row * resolution + column] 이고 단위는 미터다.
//!   칸 하나는 (column, row) 와 (column + 1, row + 1) 을 잇는 대각선으로 나눈 삼각형 둘이다. 그리는 메시, 높이 읽기, 광선, 물리의 HeightField3D 가 모두 같은 면을 본다.
//! - 레이어 무게: 한 변이 weight_resolution 인 칸마다 레이어(1 ~ 16)의 무게를 8 비트로 둔다. 한 칸의 합은 늘 255 다. 처음에는 레이어 0 이 모두 덮는다.
//!   레이어 넷이 RGBA 한 장이고 장이 차례로 이어진다. (칸의 값은 칸 가운데의 무게)
//! - 편집: 붓(TerrainBrush)으로 올리고, 다듬고, 평평하게 하고, 정한 높이로 맞추고, 노이즈를 얹고, 레이어를 칠한다.
//!   편집 함수는 바뀐 네모(TerrainRegion)를 돌려준다. (바뀐 것이 없으면 None) 높이는 Terrain3D::update_heights, 무게는 Terrain3D::update_weights 에 그대로 넘긴다.
//! - 되돌리기: 편집 앞에 read_heights(네모)나 read_weights(네모)로 떠 두고 write_heights, write_weights 로 되돌린다. (붓이 닿을 네모는 read_brush_region)
//! - 파일: write_bytes 와 create_from_bytes. 두 엔진이 같은 꼴을 읽고 쓴다. 모두 리틀 엔디언이다.
//!   0 "VTER", 4 판 번호(u32, 지금 1), 8 resolution(u32), 12 layerCount(u32), 16 weightResolution(u32), 20 깃발(u32, 구멍이 있으면 1, 없으면 0), 24 width(f64), 32 depth(f64), 40 높이(f32 x resolution^2), 그 뒤 무게(u8 x weightResolution^2 x 4 x 장 수).
//!   깃발이 1 이면 그 뒤에 구멍이 이어진다. 칸 (resolution - 1)^2 개를 줄 차례로 비트 하나씩, 여덟 칸이 한 바이트이고 낮은 비트가 앞의 칸이다.
//! - 구멍: 칸 하나하나를 뚫을 수 있다. (동굴과 지하의 입구, 유니티의 Paint Holes) 뚫린 칸은 그리지 않고, 광선과 충돌과 길 찾기와 뿌리기가 그 칸의 면을 없는 것으로 본다.
//!   높이는 그대로 남는다. (read_height 는 구멍에서도 높이를 주니, 면이 있는지는 is_hole_at 으로 본다)
//! - 크기와 해상도 바꾸기: create_resized 가 모양을 지킨 새 자료를 준다. 이미 지은 자료의 점 수와 크기는 바뀌지 않는다.
//! - 노이즈와 붓의 셈은 사칙과 제곱근만 써서 두 엔진이 같은 값을 낸다.
//! - 원본과 다른 것: 지형 값, 붓, 네모, 맞은 결과가 구조체(TerrainDataOptions, TerrainBrush, TerrainRegion, TerrainRaycastHit)이고, 원본의 null 은 None 이다.
//==============================================================================
use crate::base::trigonometry;
use crate::base::vector3::Vector3;

/// 지형 하나가 쓸 수 있는 레이어 수. (무게 그림 한 장이 레이어 넷이라 네 장)
pub const TERRAIN_MAXIMUM_LAYERS: usize = 16;
/// 높이 격자 한 변의 가장 큰 점 수.
pub const TERRAIN_MAXIMUM_RESOLUTION: usize = 4097;
/// 무게의 합. (한 칸의 레이어 무게를 모두 더한 값)
const WEIGHT_TOTAL: f64 = 255.0;
/// 바이트 꼴의 머리말. (VTER)
const BYTES_MAGIC: [u8; 4] = *b"VTER";
/// 바이트 꼴의 판 번호.
const BYTES_VERSION: u32 = 1;
/// 바이트 꼴의 머리 길이.
const BYTES_HEADER_LENGTH: usize = 40;
/// 머리의 깃발. (무게 뒤에 구멍의 비트가 이어진다, 구멍이 없는 파일은 깃발이 0 이다)
const BYTES_FLAG_HOLES: u32 = 1;
/// 노이즈 붓의 옥타브 수. (한 옥타브마다 두 배 촘촘하고 반만큼 낮다)
const NOISE_OCTAVE_COUNT: i32 = 4;
/// 노이즈의 기울기 여덟 쪽.
const NOISE_GRADIENTS: [(f64, f64); 8] = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
/// 칠하기가 멎지 않게 하는 세기. (이보다 센 붓은 한 번에 적어도 1 을 옮긴다)
const PAINT_MINIMUM_STRENGTH: f64 = 0.02;

//==============================================================================
/// 지형 자료를 만들 때의 값. (원본 TerrainData.create 의 options)
///
/// # 예제
/// 기본값에서 고칠 칸만 채우기
/// ```rust
/// use vanilla::{TerrainData, TerrainDataOptions};
///
/// let mut options = TerrainDataOptions::default();
/// options.resolution = 513;
/// options.width = 512.0;
/// options.depth = 512.0;
/// options.layer_count = 8;
/// let terrain_data = TerrainData::create(&options).unwrap();
/// assert_eq!(terrain_data.get_cell_width(), 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TerrainDataOptions {
	/// 한 변의 점 수. (2^n + 1, 기본 129)
	pub resolution: usize,
	/// x 쪽 크기. (미터, 기본 128)
	pub width: f64,
	/// z 쪽 크기. (미터, 기본 128)
	pub depth: f64,
	/// 레이어 수. (1 ~ 16, 기본 4)
	pub layer_count: usize,
	/// 무게 그림 한 변의 칸 수. (기본 None 이면 resolution - 1)
	pub weight_resolution: Option<usize>,
}

impl Default for TerrainDataOptions {
	//==============================================================================
	/// 기본값. (129 점, 128 x 128 미터, 레이어 넷)
	//==============================================================================
	fn default() -> Self {
		Self { resolution: 129, width: 128.0, depth: 128.0, layer_count: 4, weight_resolution: None }
	}
}

//==============================================================================
/// 담을 수 있는 높이인지. (f32 로 담으므로 f32 의 범위를 넘는 수는 무한이 되어 저장한 파일을 다시 읽지 못한다)
//==============================================================================
fn is_storable_height(height: f64) -> bool {
	(height as f32).is_finite()
}

//==============================================================================
/// 지형 편집의 붓. (원 모양, 원본 편집 함수의 brush)
///
/// # 예제
/// 가장자리가 넓게 풀리는 붓
/// ```rust
/// use vanilla::TerrainBrush;
///
/// let mut brush = TerrainBrush::new(10.0, 12.0, 4.0);
/// brush.strength = 2.0;
/// brush.falloff = 1.0;
/// assert_eq!(TerrainBrush::default().strength, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TerrainBrush {
	/// 가운데의 지형 기준 x. (미터)
	pub x: f64,
	/// 가운데의 지형 기준 z. (미터)
	pub z: f64,
	/// 반지름. (미터, 0 보다 커야 한다)
	pub radius: f64,
	/// 세기. (올리기와 노이즈는 미터, 나머지는 한 번에 다가가는 몫 0 ~ 1, 기본 1)
	pub strength: f64,
	/// 가장자리 풀림. (0 이면 가장자리까지 그대로, 1 이면 가운데부터 풀림, 기본 0.5)
	pub falloff: f64,
}

impl Default for TerrainBrush {
	//==============================================================================
	/// 기본값. (원점, 반지름 1, 세기 1, 풀림 0.5)
	//==============================================================================
	fn default() -> Self {
		Self { x: 0.0, z: 0.0, radius: 1.0, strength: 1.0, falloff: 0.5 }
	}
}

impl TerrainBrush {
	//==============================================================================
	/// 붓 만들기. (세기 1, 풀림 0.5)
	///
	/// # 인자
	/// - `x`: 가운데의 지형 기준 x. (미터)
	/// - `z`: 가운데의 지형 기준 z. (미터)
	/// - `radius`: 반지름. (미터)
	///
	/// # 돌려줌
	/// 붓.
	//==============================================================================
	pub fn new(x: f64, z: f64, radius: f64) -> Self {
		Self { x, z, radius, ..Self::default() }
	}

	//==============================================================================
	/// 쓸 수 있는 붓인지.
	//==============================================================================
	fn is_valid(&self) -> bool {
		self.x.is_finite() && self.z.is_finite() && self.radius > 0.0 && self.radius.is_finite() && self.strength.is_finite() && self.falloff.is_finite()
	}

	//==============================================================================
	/// 가장자리 풀림. (안쪽은 1, 반지름에서 0, 그 사이는 부드러운 곡선)
	//==============================================================================
	fn read_mask(&self, delta_x: f64, delta_z: f64) -> f64 {
		let distance = (delta_x * delta_x + delta_z * delta_z).sqrt();
		if distance >= self.radius {
			return 0.0;
		}
		let inner_radius = self.radius * (1.0 - self.falloff.clamp(0.0, 1.0));
		if distance <= inner_radius {
			return 1.0;
		}
		let amount = (self.radius - distance) / (self.radius - inner_radius);
		amount * amount * (3.0 - 2.0 * amount)
	}
}

//==============================================================================
/// 격자의 네모. (높이는 점, 무게는 칸의 번호)
///
/// # 예제
/// 붓이 닿는 네모
/// ```rust
/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions, TerrainRegion};
///
/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let region = terrain_data.read_brush_region(&TerrainBrush::new(10.0, 12.0, 4.0));
/// assert_eq!(region, Some(TerrainRegion { column: 6, row: 8, column_count: 9, row_count: 9 }));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TerrainRegion {
	/// 첫 x 쪽 번호.
	pub column: usize,
	/// 첫 z 쪽 번호.
	pub row: usize,
	/// x 쪽 수.
	pub column_count: usize,
	/// z 쪽 수.
	pub row_count: usize,
}

impl TerrainRegion {
	//==============================================================================
	/// 양 끝을 포함한 범위를 격자 안으로 잘라 만들기. (비면 None)
	//==============================================================================
	fn create_clipped(first_column: f64, first_row: f64, last_column: f64, last_row: f64, count: usize) -> Option<Self> {
		let last_index = (count - 1) as f64;
		let column = first_column.max(0.0);
		let row = first_row.max(0.0);
		let column_count = last_column.min(last_index) - column + 1.0;
		let row_count = last_row.min(last_index) - row + 1.0;
		if !(column_count > 0.0) || !(row_count > 0.0) {
			return None;
		}
		Some(Self { column: column as usize, row: row as usize, column_count: column_count as usize, row_count: row_count as usize })
	}

	//==============================================================================
	/// 격자 안에 드는지.
	//==============================================================================
	fn is_inside(&self, count: usize) -> bool {
		self.column_count > 0 && self.row_count > 0 && self.column.saturating_add(self.column_count) <= count && self.row.saturating_add(self.row_count) <= count
	}
}

//==============================================================================
/// 지형의 크기, 해상도, 높이 범위를 바꿀 때의 값. (원본 TerrainData.createResized 의 options, None 인 칸은 지금 값)
///
/// # 예제
/// 모양은 제자리에 두고 두 배로 넓히기
/// ```rust
/// use vanilla::{TerrainData, TerrainDataOptions, TerrainResizeOptions};
///
/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let mut options = TerrainResizeOptions::default();
/// options.resolution = Some(257);
/// options.width = Some(256.0);
/// options.depth = Some(256.0);
/// options.is_stretched = false;
/// assert_eq!(terrain_data.create_resized(&options).unwrap().get_cell_width(), 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TerrainResizeOptions {
	/// 한 변의 점 수. (2^n + 1)
	pub resolution: Option<usize>,
	/// x 쪽 크기. (미터)
	pub width: Option<f64>,
	/// z 쪽 크기. (미터)
	pub depth: Option<f64>,
	/// 무게 그림 한 변의 칸 수. (None 이면 resolution 과 같은 배율로)
	pub weight_resolution: Option<usize>,
	/// 땅 모양이 새 크기에 맞춰 늘고 줄어드는지. (false 면 미터가 그대로라 넓어진 쪽은 가장자리가 이어지고 좁아진 쪽은 잘린다, 기본 true)
	pub is_stretched: bool,
	/// 높이에 곱할 값. (기본 1)
	pub height_scale: f64,
	/// 곱한 뒤 더할 높이. (미터, 기본 0)
	pub height_offset: f64,
}

impl Default for TerrainResizeOptions {
	//==============================================================================
	/// 기본값. (아무것도 바꾸지 않는다)
	//==============================================================================
	fn default() -> Self {
		Self { resolution: None, width: None, depth: None, weight_resolution: None, is_stretched: true, height_scale: 1.0, height_offset: 0.0 }
	}
}

//==============================================================================
/// 광선이 지형에 맞은 결과. (원본 TerrainData.raycast 가 돌려주는 객체)
///
/// # 예제
/// 맞은 자리와 노멀
/// ```rust
/// use vanilla::{TerrainData, TerrainDataOptions, TerrainRaycastHit, Vector3};
///
/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let hit: TerrainRaycastHit = terrain_data.raycast(Vector3::create(8.0, 10.0, 8.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY).unwrap();
/// assert_eq!((hit.distance, hit.normal.y), (10.0, 1.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainRaycastHit {
	/// 시작 자리에서 맞은 자리까지의 거리. (미터)
	pub distance: f64,
	/// 맞은 자리.
	pub position: Vector3,
	/// 맞은 자리의 노멀. (길이 1)
	pub normal: Vector3,
}

//==============================================================================
/// 방향의 길이가 1 인 광선.
//==============================================================================
#[derive(Clone, Copy)]
struct TerrainRay {
	origin: Vector3,
	direction: Vector3,
}

//==============================================================================
/// 지형 자료. (모듈 머리말)
///
/// # 예제
/// 언덕을 올리고 길을 칠한 뒤 높이 읽기
/// ```rust
/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
///
/// let mut options = TerrainDataOptions::default();
/// options.resolution = 129;
/// options.width = 256.0;
/// options.depth = 256.0;
/// let mut terrain_data = TerrainData::create(&options).unwrap();
/// let mut hill = TerrainBrush::new(128.0, 128.0, 60.0);
/// hill.strength = 20.0;
/// terrain_data.raise_heights(&hill);
/// let region = terrain_data.paint_layer(&TerrainBrush::new(128.0, 128.0, 10.0), 1);
/// assert!(region.is_some());
/// assert_eq!(terrain_data.read_height(128.0, 128.0), 20.0);
/// assert_eq!(terrain_data.read_layer_weight(1, 128.0, 128.0), 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainData {
	resolution: usize,
	width: f64,
	depth: f64,
	layer_count: usize,
	weight_resolution: usize,
	heights: Vec<f32>,
	/// 레이어 넷이 RGBA 한 장, 장이 차례로 이어진다.
	weights: Vec<u8>,
	/// 칸마다 하나, 뚫렸으면 1. (뚫린 칸이 없으면 None)
	holes: Option<Vec<u8>>,
	hole_count: usize,
}

impl TerrainData {
	//==============================================================================
	/// 만들기. (높이 0 의 평평한 땅에 레이어 0)
	///
	/// # 인자
	/// - `options`: 지형 값.
	///
	/// # 돌려줌
	/// 새 지형 자료. (값이 맞지 않으면 None)
	///
	/// # 예제
	/// 틀린 값은 None
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions};
	///
	/// let mut options = TerrainDataOptions::default();
	/// assert!(TerrainData::create(&options).is_some());
	/// options.resolution = 100;
	/// assert!(TerrainData::create(&options).is_none());
	/// ```
	//==============================================================================
	pub fn create(options: &TerrainDataOptions) -> Option<Self> {
		let resolution = options.resolution;
		if !(3..=TERRAIN_MAXIMUM_RESOLUTION).contains(&resolution) || !(resolution - 1).is_power_of_two() {
			return None;
		}
		if !(options.width > 0.0) || !options.width.is_finite() || !(options.depth > 0.0) || !options.depth.is_finite() {
			return None;
		}
		if options.layer_count < 1 || options.layer_count > TERRAIN_MAXIMUM_LAYERS {
			return None;
		}
		let weight_resolution = options.weight_resolution.unwrap_or(resolution - 1);
		if weight_resolution < 1 || weight_resolution > TERRAIN_MAXIMUM_RESOLUTION {
			return None;
		}
		let texel_count = weight_resolution * weight_resolution;
		let mut weights = vec![0; texel_count * 4 * options.layer_count.div_ceil(4)];
		for texel in 0..texel_count {
			weights[texel * 4] = 255;
		}
		Some(Self { resolution, width: options.width, depth: options.depth, layer_count: options.layer_count, weight_resolution, heights: vec![0.0; resolution * resolution], weights, holes: None, hole_count: 0 })
	}

	//==============================================================================
	/// 높이 그림에서 만들기. (8 비트나 16 비트 회색 그림의 값, 첫 줄이 z = 0)
	/// - 그림의 크기가 격자와 달라도 된다. 양 끝을 맞추고 사이는 네 화소로 부드럽게 읽는다.
	///
	/// # 인자
	/// - `samples`: 화소마다 값 하나. (u8, u16, f32)
	/// - `sample_width`: 그림의 가로 화소 수. (2 이상)
	/// - `sample_height`: 그림의 세로 화소 수. (2 이상)
	/// - `sample_maximum`: 가장 밝은 값. (8 비트면 255, 16 비트면 65535, 실수 그림이면 1)
	/// - `minimum_height`: 값 0 의 높이. (미터)
	/// - `maximum_height`: 가장 밝은 값의 높이. (미터)
	/// - `options`: create 와 같은 지형 값.
	///
	/// # 돌려줌
	/// 새 지형 자료. (값이 맞지 않으면 None)
	///
	/// # 예제
	/// 16 비트 높이 그림에서
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions};
	///
	/// let mut options = TerrainDataOptions::default();
	/// options.resolution = 5;
	/// let samples: [u16; 4] = [0, 65535, 0, 65535];
	/// let terrain_data = TerrainData::create_from_height_samples(&samples, 2, 2, 65535.0, 0.0, 40.0, &options).unwrap();
	/// assert_eq!(terrain_data.get_height(2, 2), 20.0);
	/// ```
	//==============================================================================
	pub fn create_from_height_samples<T: Copy + Into<f64>>(samples: &[T], sample_width: usize, sample_height: usize, sample_maximum: f64, minimum_height: f64, maximum_height: f64, options: &TerrainDataOptions) -> Option<Self> {
		if sample_width < 2 || sample_height < 2 || samples.len() < sample_width.saturating_mul(sample_height) || !(sample_maximum > 0.0) || !is_storable_height(minimum_height) || !is_storable_height(maximum_height) {
			return None;
		}
		let mut terrain_data = Self::create(options)?;
		let resolution = terrain_data.resolution;
		let scale = (maximum_height - minimum_height) / sample_maximum;
		for row in 0..resolution {
			let sample_z = (row * (sample_height - 1)) as f64 / (resolution - 1) as f64;
			let sample_row = (sample_z as usize).min(sample_height - 2);
			let blend_z = sample_z - sample_row as f64;
			for column in 0..resolution {
				let sample_x = (column * (sample_width - 1)) as f64 / (resolution - 1) as f64;
				let sample_column = (sample_x as usize).min(sample_width - 2);
				let blend_x = sample_x - sample_column as f64;
				let offset = sample_row * sample_width + sample_column;
				let read_sample = |index: usize| -> f64 { samples[index].into() };
				let top = read_sample(offset) * (1.0 - blend_x) + read_sample(offset + 1) * blend_x;
				let bottom = read_sample(offset + sample_width) * (1.0 - blend_x) + read_sample(offset + sample_width + 1) * blend_x;
				let height = minimum_height + (top * (1.0 - blend_z) + bottom * blend_z) * scale;
				if !is_storable_height(height) {
					return None;
				}
				terrain_data.heights[row * resolution + column] = height as f32;
			}
		}
		Some(terrain_data)
	}

	//==============================================================================
	/// 바이트에서 만들기. (write_bytes 의 꼴, 모듈 머리말)
	///
	/// # 인자
	/// - `bytes`: write_bytes 가 낸 바이트.
	///
	/// # 돌려줌
	/// 새 지형 자료. (꼴이 다르거나 모르는 판이거나 길이가 맞지 않으면 None)
	///
	/// # 예제
	/// 저장하고 다시 읽기
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// terrain_data.set_height(3, 4, 2.5);
	/// let loaded = TerrainData::create_from_bytes(&terrain_data.write_bytes()).unwrap();
	/// assert_eq!(loaded.get_height(3, 4), 2.5);
	/// assert!(TerrainData::create_from_bytes(&[0; 4]).is_none());
	/// ```
	//==============================================================================
	pub fn create_from_bytes(bytes: &[u8]) -> Option<Self> {
		if bytes.len() < BYTES_HEADER_LENGTH || bytes[..4] != BYTES_MAGIC {
			return None;
		}
		let read_u32 = |offset: usize| u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]);
		let read_f64 = |offset: usize| f64::from_bits(u64::from(read_u32(offset)) | u64::from(read_u32(offset + 4)) << 32);
		if read_u32(4) != BYTES_VERSION {
			return None;
		}
		let (resolution, layer_count, weight_resolution) = (read_u32(8), read_u32(12), read_u32(16));
		// 자리를 잡기 전에 길이부터 견준다. (큰 수가 넘치지 않게 u128)
		let height_length = u128::from(resolution) * u128::from(resolution) * 4;
		let weight_length = u128::from(weight_resolution) * u128::from(weight_resolution) * 4 * u128::from(layer_count.div_ceil(4));
		let flags = read_u32(20);
		if flags != 0 && flags != BYTES_FLAG_HOLES {
			return None;
		}
		let cell_count = u128::from(resolution.saturating_sub(1)) * u128::from(resolution.saturating_sub(1));
		let hole_length = if flags == BYTES_FLAG_HOLES { cell_count.div_ceil(8) } else { 0 };
		if bytes.len() as u128 != BYTES_HEADER_LENGTH as u128 + height_length + weight_length + hole_length {
			return None;
		}
		let options = TerrainDataOptions { resolution: resolution as usize, width: read_f64(24), depth: read_f64(32), layer_count: layer_count as usize, weight_resolution: Some(weight_resolution as usize) };
		let mut terrain_data = Self::create(&options)?;
		let weight_offset = BYTES_HEADER_LENGTH + terrain_data.heights.len() * 4;
		for (height, height_bytes) in terrain_data.heights.iter_mut().zip(bytes[BYTES_HEADER_LENGTH..weight_offset].chunks_exact(4)) {
			*height = f32::from_le_bytes([height_bytes[0], height_bytes[1], height_bytes[2], height_bytes[3]]);
			if !height.is_finite() {
				return None;
			}
		}
		let hole_offset = weight_offset + terrain_data.weights.len();
		terrain_data.weights.copy_from_slice(&bytes[weight_offset..hole_offset]);
		if flags == BYTES_FLAG_HOLES {
			for cell in 0..(terrain_data.resolution - 1) * (terrain_data.resolution - 1) {
				if bytes[hole_offset + (cell >> 3)] >> (cell & 7) & 1 != 0 {
					terrain_data.write_hole_cell(cell, true);
				}
			}
		}
		Some(terrain_data)
	}

	//==============================================================================
	/// 크기, 해상도, 높이 범위를 바꾼 새 자료 짓기. (이 자료는 그대로다, 유니티 Terrain Settings 의 Mesh Resolution 자리)
	/// - 높이는 그리는 면(칸마다 삼각형 둘) 위에서 다시 읽는다. 그래서 해상도를 두 배, 네 배로 올리면 면이 꼭 그대로다. 레이어 무게는 부드럽게 다시 뽑고 칸마다의 합은 255 로 남는다. 구멍은 새 칸의 가운데가 든 칸을 따른다.
	/// - is_stretched 가 true(기본)면 땅 모양이 새 크기에 맞춰 늘고 줄어든다. false 면 미터가 그대로라 모양이 제자리에 남고, 넓어진 +x 와 +z 쪽은 가장자리의 높이와 무게가 이어지며, 좁아진 쪽은 잘린다.
	/// - 그 위에 심은 것은 FoliageData::snap_to_surface 로 새 높이에 다시 붙인다. 그리는 Terrain3D 와 충돌 모양은 새로 짓는다.
	///
	/// # 인자
	/// - `options`: 바꿀 값.
	///
	/// # 돌려줌
	/// 새 지형 자료. (값이 맞지 않으면 None)
	///
	/// # 예제
	/// 두 배 촘촘하게
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions, TerrainResizeOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// terrain_data.raise_heights(&TerrainBrush::new(20.0, 20.0, 10.0));
	/// let mut options = TerrainResizeOptions::default();
	/// options.resolution = Some(257);
	/// let fine_data = terrain_data.create_resized(&options).unwrap();
	/// assert_eq!(fine_data.read_height(23.3, 20.0), terrain_data.read_height(23.3, 20.0));
	/// ```
	//==============================================================================
	pub fn create_resized(&self, options: &TerrainResizeOptions) -> Option<Self> {
		let resolution = options.resolution.unwrap_or(self.resolution);
		let width = options.width.unwrap_or(self.width);
		let depth = options.depth.unwrap_or(self.depth);
		// 점 수가 맞지 않는 값은 create 가 거른다. (여기 셈은 넘치지 않는 만큼만)
		let scaled_weight_resolution = self.weight_resolution.saturating_mul(resolution.saturating_sub(1)) / (self.resolution - 1);
		let weight_resolution = options.weight_resolution.unwrap_or(scaled_weight_resolution.clamp(1, TERRAIN_MAXIMUM_RESOLUTION));
		let mut terrain_data = Self::create(&TerrainDataOptions { resolution, width, depth, layer_count: self.layer_count, weight_resolution: Some(weight_resolution) })?;
		if !options.height_scale.is_finite() || !options.height_offset.is_finite() {
			return None;
		}
		// 새 자료의 길이 1 이 앞 자료의 몇인지. (늘이면 크기의 비를 뺀 것, 촘촘함의 비만)
		let span_x = if options.is_stretched { 1.0 } else { width / self.width };
		let span_z = if options.is_stretched { 1.0 } else { depth / self.depth };
		let last_point = (self.resolution - 1) as f64;
		let point_ratio = last_point / (resolution - 1) as f64;
		for row in 0..resolution {
			let grid_z = (row as f64 * point_ratio * span_z).min(last_point);
			for column in 0..resolution {
				let height = (self.read_surface_height((column as f64 * point_ratio * span_x).min(last_point), grid_z) * options.height_scale + options.height_offset) as f32;
				if !height.is_finite() {
					return None;
				}
				terrain_data.heights[row * resolution + column] = height;
			}
		}
		self.write_resized_weights(&mut terrain_data, span_x, span_z);
		if self.holes.is_some() {
			for row in 0..resolution - 1 {
				let previous_row = ((row as f64 + 0.5) * point_ratio * span_z) as usize;
				for column in 0..resolution - 1 {
					if self.is_hole(((column as f64 + 0.5) * point_ratio * span_x) as usize, previous_row) {
						terrain_data.write_hole_cell(row * (resolution - 1) + column, true);
					}
				}
			}
		}
		Some(terrain_data)
	}

	//==============================================================================
	/// 새 자료의 무게를 다시 뽑아 쓰기. (칸 가운데끼리 부드럽게, 칸마다의 합은 255)
	//==============================================================================
	fn write_resized_weights(&self, terrain_data: &mut Self, span_x: f64, span_z: f64) {
		let weight_resolution = terrain_data.weight_resolution;
		if self.weight_resolution == weight_resolution && span_x == 1.0 && span_z == 1.0 {
			terrain_data.weights.copy_from_slice(&self.weights);
			return;
		}
		let last_texel = (self.weight_resolution - 1) as f64;
		let texel_ratio = self.weight_resolution as f64 / weight_resolution as f64;
		let mut values = [0.0; TERRAIN_MAXIMUM_LAYERS];
		for row in 0..weight_resolution {
			let texel_z = ((row as f64 + 0.5) * texel_ratio * span_z - 0.5).max(0.0).min(last_texel);
			for column in 0..weight_resolution {
				let texel_x = ((column as f64 + 0.5) * texel_ratio * span_x - 0.5).max(0.0).min(last_texel);
				let mut sum = 0.0;
				for (layer, value) in values.iter_mut().enumerate().take(self.layer_count) {
					*value = self.read_texel_weight(layer, texel_x, texel_z);
					sum += *value;
				}
				terrain_data.write_shared_weights(row * weight_resolution + column, &values[..self.layer_count], None, sum, WEIGHT_TOTAL);
			}
		}
	}

	//==============================================================================
	/// 두 네모를 두르는 네모. (붓질 하나가 여러 번 바꾼 네모를 모을 때)
	///
	/// # 인자
	/// - `first`: 네모.
	/// - `second`: 네모.
	///
	/// # 돌려줌
	/// 두른 네모. (둘 다 None 이면 None)
	///
	/// # 예제
	/// 두 번 바꾼 네모 모으기
	/// ```rust
	/// use vanilla::{TerrainData, TerrainRegion};
	///
	/// let first = TerrainRegion { column: 0, row: 0, column_count: 2, row_count: 2 };
	/// let second = TerrainRegion { column: 4, row: 1, column_count: 1, row_count: 3 };
	/// let region = TerrainData::unite_regions(Some(first), Some(second)).unwrap();
	/// assert_eq!((region.column_count, region.row_count), (5, 4));
	/// ```
	//==============================================================================
	pub fn unite_regions(first: Option<TerrainRegion>, second: Option<TerrainRegion>) -> Option<TerrainRegion> {
		let (first, second) = match (first, second) {
			(Some(first), Some(second)) => (first, second),
			(first, second) => return first.or(second),
		};
		let column = first.column.min(second.column);
		let row = first.row.min(second.row);
		Some(TerrainRegion {
			column,
			row,
			column_count: (first.column + first.column_count).max(second.column + second.column_count) - column,
			row_count: (first.row + first.row_count).max(second.row + second.row_count) - row,
		})
	}

	//==============================================================================
	/// 높이 격자 한 변의 점 수 반환.
	///
	/// # 돌려줌
	/// 점 수. (2^n + 1)
	//==============================================================================
	pub fn get_resolution(&self) -> usize {
		self.resolution
	}

	//==============================================================================
	/// x 쪽 크기 반환.
	///
	/// # 돌려줌
	/// 미터.
	//==============================================================================
	pub fn get_width(&self) -> f64 {
		self.width
	}

	//==============================================================================
	/// z 쪽 크기 반환.
	///
	/// # 돌려줌
	/// 미터.
	//==============================================================================
	pub fn get_depth(&self) -> f64 {
		self.depth
	}

	//==============================================================================
	/// x 쪽 점 사이 거리 반환.
	///
	/// # 돌려줌
	/// 미터.
	//==============================================================================
	pub fn get_cell_width(&self) -> f64 {
		self.width / (self.resolution - 1) as f64
	}

	//==============================================================================
	/// z 쪽 점 사이 거리 반환.
	///
	/// # 돌려줌
	/// 미터.
	//==============================================================================
	pub fn get_cell_depth(&self) -> f64 {
		self.depth / (self.resolution - 1) as f64
	}

	//==============================================================================
	/// 레이어 수 반환.
	///
	/// # 돌려줌
	/// 레이어 수. (1 ~ 16)
	//==============================================================================
	pub fn get_layer_count(&self) -> usize {
		self.layer_count
	}

	//==============================================================================
	/// 무게 그림 한 변의 칸 수 반환.
	///
	/// # 돌려줌
	/// 칸 수.
	//==============================================================================
	pub fn get_weight_resolution(&self) -> usize {
		self.weight_resolution
	}

	//==============================================================================
	/// 무게 그림의 장 수 반환. (한 장이 레이어 넷)
	///
	/// # 돌려줌
	/// 장 수.
	//==============================================================================
	pub fn get_weight_slice_count(&self) -> usize {
		self.layer_count.div_ceil(4)
	}

	//==============================================================================
	/// 높이 전체 반환.
	///
	/// # 돌려줌
	/// 높이. (점 (column, row) 는 row * resolution + column)
	//==============================================================================
	pub fn get_heights(&self) -> &[f32] {
		&self.heights
	}

	//==============================================================================
	/// 고칠 수 있는 높이 전체 반환. (그 자리에서 고쳤으면 바뀐 네모를 Terrain3D::update_heights 에 스스로 넘긴다, 원본 getHeights 의 배열 고치기)
	///
	/// # 돌려줌
	/// 높이.
	//==============================================================================
	pub fn get_heights_mut(&mut self) -> &mut [f32] {
		&mut self.heights
	}

	//==============================================================================
	/// 무게 전체 반환. (레이어 넷이 RGBA 한 장이고 장이 차례로 이어진다)
	///
	/// # 돌려줌
	/// 무게. (칸마다 레이어를 모두 더하면 255)
	//==============================================================================
	pub fn get_weights(&self) -> &[u8] {
		&self.weights
	}

	//==============================================================================
	/// 고칠 수 있는 무게 전체 반환. (칸마다의 합은 255 여야 한다)
	///
	/// # 돌려줌
	/// 무게.
	//==============================================================================
	pub fn get_weights_mut(&mut self) -> &mut [u8] {
		&mut self.weights
	}

	//==============================================================================
	/// 점의 높이 반환.
	///
	/// # 인자
	/// - `column`: x 쪽 점 번호.
	/// - `row`: z 쪽 점 번호.
	///
	/// # 돌려줌
	/// 높이. (밖이면 0)
	//==============================================================================
	pub fn get_height(&self, column: usize, row: usize) -> f64 {
		if column >= self.resolution || row >= self.resolution {
			return 0.0;
		}
		self.read_grid_height(column, row)
	}

	//==============================================================================
	/// 점의 높이 설정.
	///
	/// # 인자
	/// - `column`: x 쪽 점 번호.
	/// - `row`: z 쪽 점 번호.
	/// - `height`: 높이. (미터)
	///
	/// # 돌려줌
	/// 바뀐 네모. (밖이거나 f32 로 담을 수 있는 유한한 수가 아니면 None)
	//==============================================================================
	pub fn set_height(&mut self, column: usize, row: usize, height: f64) -> Option<TerrainRegion> {
		if column >= self.resolution || row >= self.resolution || !is_storable_height(height) {
			return None;
		}
		self.heights[row * self.resolution + column] = height as f32;
		Some(TerrainRegion { column, row, column_count: 1, row_count: 1 })
	}

	//==============================================================================
	/// 네모의 높이 떠 두기. (되돌리기에 쓴다)
	///
	/// # 인자
	/// - `region`: 격자 안의 네모.
	///
	/// # 돌려줌
	/// 줄마다 이어 담은 높이.
	///
	/// # 예제
	/// 붓질을 되돌리기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let brush = TerrainBrush::new(16.0, 16.0, 5.0);
	/// let region = terrain_data.read_brush_region(&brush).unwrap();
	/// let saved_heights = terrain_data.read_heights(region);
	/// terrain_data.raise_heights(&brush);
	/// terrain_data.write_heights(region, &saved_heights);
	/// assert_eq!(terrain_data.read_height(16.0, 16.0), 0.0);
	/// ```
	//==============================================================================
	pub fn read_heights(&self, region: TerrainRegion) -> Vec<f32> {
		let mut heights = Vec::with_capacity(region.column_count * region.row_count);
		for row in region.row..region.row + region.row_count {
			let offset = row * self.resolution + region.column;
			heights.extend_from_slice(&self.heights[offset..offset + region.column_count]);
		}
		heights
	}

	//==============================================================================
	/// 네모의 높이 쓰기.
	///
	/// # 인자
	/// - `region`: 네모.
	/// - `heights`: 줄마다 이어 담은 높이.
	///
	/// # 돌려줌
	/// 바뀐 네모. (격자를 벗어나거나 수가 모자라거나 유한한 수가 아닌 높이가 있으면 쓰지 않고 None)
	//==============================================================================
	pub fn write_heights(&mut self, region: TerrainRegion, heights: &[f32]) -> Option<TerrainRegion> {
		if !region.is_inside(self.resolution) || heights.len() < region.column_count * region.row_count || !heights[..region.column_count * region.row_count].iter().all(|height| height.is_finite()) {
			return None;
		}
		for (index, values) in heights.chunks_exact(region.column_count).take(region.row_count).enumerate() {
			let offset = (region.row + index) * self.resolution + region.column;
			self.heights[offset..offset + region.column_count].copy_from_slice(values);
		}
		Some(region)
	}

	//==============================================================================
	/// 네모의 무게 떠 두기. (되돌리기에 쓴다, 칸마다 장 수 x 4)
	///
	/// # 인자
	/// - `region`: 무게 그림 안의 네모.
	///
	/// # 돌려줌
	/// 장마다 줄마다 이어 담은 무게. (장 하나가 column_count x row_count x 4)
	//==============================================================================
	pub fn read_weights(&self, region: TerrainRegion) -> Vec<u8> {
		let row_length = region.column_count * 4;
		let mut weights = Vec::with_capacity(row_length * region.row_count * self.get_weight_slice_count());
		for slice in 0..self.get_weight_slice_count() {
			for row in region.row..region.row + region.row_count {
				let offset = self.read_weight_offset(region.column, row, slice);
				weights.extend_from_slice(&self.weights[offset..offset + row_length]);
			}
		}
		weights
	}

	//==============================================================================
	/// 네모의 무게 쓰기. (read_weights 의 꼴, 칸마다의 합은 255 여야 한다)
	///
	/// # 인자
	/// - `region`: 네모.
	/// - `weights`: read_weights 의 꼴.
	///
	/// # 돌려줌
	/// 바뀐 네모. (그림을 벗어나거나 수가 모자라면 쓰지 않고 None)
	//==============================================================================
	pub fn write_weights(&mut self, region: TerrainRegion, weights: &[u8]) -> Option<TerrainRegion> {
		let row_length = region.column_count * 4;
		let slice_count = self.get_weight_slice_count();
		if !region.is_inside(self.weight_resolution) || weights.len() < row_length * region.row_count * slice_count {
			return None;
		}
		for (index, values) in weights.chunks_exact(row_length).take(region.row_count * slice_count).enumerate() {
			let offset = self.read_weight_offset(region.column, region.row + index % region.row_count, index / region.row_count);
			self.weights[offset..offset + row_length].copy_from_slice(values);
		}
		Some(region)
	}

	//==============================================================================
	/// 뚫린 칸이 있는지.
	///
	/// # 돌려줌
	/// 하나라도 있으면 true.
	//==============================================================================
	pub fn has_holes(&self) -> bool {
		self.hole_count > 0
	}

	//==============================================================================
	/// 구멍 전체 반환. (고치는 것은 set_hole, write_holes, paint_holes 로 한다)
	///
	/// # 돌려줌
	/// 칸마다 하나, 뚫렸으면 1. (칸 (column, row) 는 row * (resolution - 1) + column, 뚫린 칸이 없으면 None)
	//==============================================================================
	pub fn get_holes(&self) -> Option<&[u8]> {
		self.holes.as_deref()
	}

	//==============================================================================
	/// 칸이 뚫렸는지.
	///
	/// # 인자
	/// - `column`: x 쪽 칸 번호. (0 ~ resolution - 2)
	/// - `row`: z 쪽 칸 번호.
	///
	/// # 돌려줌
	/// 뚫렸으면 true. (밖이면 false)
	//==============================================================================
	pub fn is_hole(&self, column: usize, row: usize) -> bool {
		let cell_count = self.resolution - 1;
		column < cell_count && row < cell_count && self.holes.as_ref().is_some_and(|holes| holes[row * cell_count + column] != 0)
	}

	//==============================================================================
	/// 자리가 뚫렸는지. (그 자리에 땅의 면이 없는지)
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 뚫렸으면 true. (지형 밖이면 false)
	///
	/// # 예제
	/// 지하로 들어가는 자리인지
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// terrain_data.paint_holes(&TerrainBrush::new(32.0, 32.0, 3.0), true);
	/// assert!(terrain_data.is_hole_at(32.0, 32.0) && !terrain_data.is_hole_at(10.0, 10.0));
	/// ```
	//==============================================================================
	pub fn is_hole_at(&self, x: f64, z: f64) -> bool {
		if self.holes.is_none() || !self.contains(x, z) {
			return false;
		}
		let cell_count = (self.resolution - 1) as f64;
		let last_cell = self.resolution - 2;
		self.is_hole(((x / self.width * cell_count) as usize).min(last_cell), ((z / self.depth * cell_count) as usize).min(last_cell))
	}

	//==============================================================================
	/// 칸 하나 뚫거나 메우기.
	///
	/// # 인자
	/// - `column`: x 쪽 칸 번호. (0 ~ resolution - 2)
	/// - `row`: z 쪽 칸 번호.
	/// - `is_hole`: 뚫으면 true, 메우면 false.
	///
	/// # 돌려줌
	/// 칸의 네모. (Terrain3D::update_holes 에 넘긴다, 밖이면 None)
	//==============================================================================
	pub fn set_hole(&mut self, column: usize, row: usize, is_hole: bool) -> Option<TerrainRegion> {
		let cell_count = self.resolution - 1;
		if column >= cell_count || row >= cell_count {
			return None;
		}
		self.write_hole_cell(row * cell_count + column, is_hole);
		Some(TerrainRegion { column, row, column_count: 1, row_count: 1 })
	}

	//==============================================================================
	/// 네모의 구멍 떠 두기. (되돌리기에 쓴다)
	///
	/// # 인자
	/// - `region`: 칸의 네모.
	///
	/// # 돌려줌
	/// 줄마다 이어 담은 구멍. (뚫렸으면 1, 격자 밖의 칸은 0)
	//==============================================================================
	pub fn read_holes(&self, region: TerrainRegion) -> Vec<u8> {
		let mut holes = Vec::with_capacity(region.column_count * region.row_count);
		for row in region.row..region.row + region.row_count {
			for column in region.column..region.column + region.column_count {
				holes.push(u8::from(self.is_hole(column, row)));
			}
		}
		holes
	}

	//==============================================================================
	/// 네모의 구멍 쓰기.
	///
	/// # 인자
	/// - `region`: 칸의 네모.
	/// - `holes`: 줄마다 이어 담은 구멍. (0 이 아니면 뚫는다)
	///
	/// # 돌려줌
	/// 바뀐 네모. (격자를 벗어나거나 수가 모자라면 쓰지 않고 None)
	//==============================================================================
	pub fn write_holes(&mut self, region: TerrainRegion, holes: &[u8]) -> Option<TerrainRegion> {
		let cell_count = self.resolution - 1;
		if !region.is_inside(cell_count) || holes.len() < region.column_count * region.row_count {
			return None;
		}
		for row in 0..region.row_count {
			for column in 0..region.column_count {
				self.write_hole_cell((region.row + row) * cell_count + region.column + column, holes[row * region.column_count + column] != 0);
			}
		}
		Some(region)
	}

	//==============================================================================
	/// 칸 하나의 구멍 쓰기. (처음 뚫을 때 배열을 짓고, 마지막 구멍을 메우면 버린다, 바뀌었으면 true)
	//==============================================================================
	fn write_hole_cell(&mut self, cell: usize, is_hole: bool) -> bool {
		if self.holes.is_none() && !is_hole {
			return false;
		}
		let cell_count = (self.resolution - 1) * (self.resolution - 1);
		let holes = self.holes.get_or_insert_with(|| vec![0; cell_count]);
		if (holes[cell] != 0) == is_hole {
			return false;
		}
		holes[cell] = u8::from(is_hole);
		if is_hole {
			self.hole_count += 1;
		}
		else {
			self.hole_count -= 1;
		}
		if self.hole_count == 0 {
			self.holes = None;
		}
		true
	}

	//==============================================================================
	/// 레이어 수 바꾸기. (늘리면 새 레이어의 무게는 0, 줄이면 빠진 레이어의 몫을 남은 레이어가 나눠 갖는다)
	/// - 줄여서 남은 무게가 없는 칸은 레이어 0 이 덮는다.
	///
	/// # 인자
	/// - `layer_count`: 레이어 수. (1 ~ 16, 아니면 무시한다)
	///
	/// # 돌려줌
	/// 바꿨으면 true. (장 수가 달라질 수 있으니 Terrain3D::update_weights 를 네모 없이 부른다)
	//==============================================================================
	pub fn set_layer_count(&mut self, layer_count: usize) -> bool {
		if layer_count < 1 || layer_count > TERRAIN_MAXIMUM_LAYERS || layer_count == self.layer_count {
			return false;
		}
		let texel_count = self.weight_resolution * self.weight_resolution;
		let previous_weights = std::mem::replace(&mut self.weights, vec![0; texel_count * 4 * layer_count.div_ceil(4)]);
		let kept_count = self.layer_count.min(layer_count);
		self.layer_count = layer_count;
		let mut values = [0.0; TERRAIN_MAXIMUM_LAYERS];
		for texel in 0..texel_count {
			let mut sum = 0.0;
			for (layer, value) in values.iter_mut().enumerate().take(kept_count) {
				*value = f64::from(previous_weights[((layer >> 2) * texel_count + texel) * 4 + (layer & 3)]);
				sum += *value;
			}
			if sum == 0.0 {
				self.weights[texel * 4] = 255;
				continue;
			}
			self.write_shared_weights(texel, &values[..kept_count], None, sum, WEIGHT_TOTAL);
		}
		true
	}

	//==============================================================================
	/// 레이어 하나 빼기. (뒤의 레이어가 한 칸씩 당겨지고, 빠진 몫은 남은 레이어가 나눠 갖는다)
	/// - 빠진 레이어만 덮던 칸은 레이어 0 이 덮는다.
	///
	/// # 인자
	/// - `layer_index`: 뺄 레이어 번호.
	///
	/// # 돌려줌
	/// 뺐으면 true. (없는 번호이거나 레이어가 하나뿐이면 false, 지형에는 Terrain3D::update_weights 로 올린다)
	///
	/// # 예제
	/// 가운데 레이어를 빼기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut options = TerrainDataOptions::default();
	/// options.layer_count = 3;
	/// let mut terrain_data = TerrainData::create(&options).expect("valid size");
	/// terrain_data.paint_layer(&TerrainBrush::new(64.0, 64.0, 20.0), 2);
	/// assert!(terrain_data.remove_layer(1));
	/// assert_eq!((terrain_data.get_layer_count(), terrain_data.read_dominant_layer(64.0, 64.0)), (2, 1));
	/// ```
	//==============================================================================
	pub fn remove_layer(&mut self, layer_index: usize) -> bool {
		if layer_index >= self.layer_count || self.layer_count == 1 {
			return false;
		}
		let texel_count = self.weight_resolution * self.weight_resolution;
		let layer_count = self.layer_count - 1;
		let previous_weights = std::mem::replace(&mut self.weights, vec![0; texel_count * 4 * layer_count.div_ceil(4)]);
		self.layer_count = layer_count;
		let mut values = [0.0; TERRAIN_MAXIMUM_LAYERS];
		for texel in 0..texel_count {
			let mut sum = 0.0;
			for (layer, value) in values.iter_mut().enumerate().take(layer_count) {
				let previous_layer = if layer < layer_index { layer } else { layer + 1 };
				*value = f64::from(previous_weights[((previous_layer >> 2) * texel_count + texel) * 4 + (previous_layer & 3)]);
				sum += *value;
			}
			if sum == 0.0 {
				self.weights[texel * 4] = 255;
				continue;
			}
			self.write_shared_weights(texel, &values[..layer_count], None, sum, WEIGHT_TOTAL);
		}
		true
	}

	//==============================================================================
	/// 지형 안의 자리인지.
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 가장자리를 포함해 안이면 true.
	//==============================================================================
	pub fn contains(&self, x: f64, z: f64) -> bool {
		x >= 0.0 && x <= self.width && z >= 0.0 && z <= self.depth
	}

	//==============================================================================
	/// 자리의 높이 읽기. (그리는 면과 같은 삼각형 위의 높이, 밖이면 가장 가까운 가장자리)
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 높이. (미터)
	///
	/// # 예제
	/// 칸 가운데의 높이
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions};
	///
	/// let mut options = TerrainDataOptions::default();
	/// options.resolution = 3;
	/// options.width = 2.0;
	/// options.depth = 2.0;
	/// let mut terrain_data = TerrainData::create(&options).unwrap();
	/// terrain_data.set_height(1, 1, 4.0);
	/// assert_eq!(terrain_data.read_height(0.5, 0.5), 2.0);
	/// ```
	//==============================================================================
	pub fn read_height(&self, x: f64, z: f64) -> f64 {
		let cell_count = (self.resolution - 1) as f64;
		self.read_surface_height((x / self.width).max(0.0).min(1.0) * cell_count, (z / self.depth).max(0.0).min(1.0) * cell_count)
	}

	//==============================================================================
	/// 격자 자리의 높이 읽기. (점의 번호로 잰 자리, 0 ~ resolution - 1, 칸마다 삼각형 둘)
	//==============================================================================
	fn read_surface_height(&self, grid_x: f64, grid_z: f64) -> f64 {
		let column = (grid_x as usize).min(self.resolution - 2);
		let row = (grid_z as usize).min(self.resolution - 2);
		let offset_x = grid_x - column as f64;
		let offset_z = grid_z - row as f64;
		let first = self.read_grid_height(column, row);
		let last = self.read_grid_height(column + 1, row + 1);
		if offset_z >= offset_x {
			let corner = self.read_grid_height(column, row + 1);
			return first + (last - corner) * offset_x + (corner - first) * offset_z;
		}
		let corner = self.read_grid_height(column + 1, row);
		first + (corner - first) * offset_x + (last - corner) * offset_z
	}

	//==============================================================================
	/// 점의 노멀 읽기. (이웃 네 점의 높이 차, 가장자리는 안쪽 이웃과의 차, 원본 writeVertexNormal)
	///
	/// # 인자
	/// - `column`: x 쪽 점 번호. (resolution 보다 작아야 한다)
	/// - `row`: z 쪽 점 번호. (resolution 보다 작아야 한다)
	///
	/// # 돌려줌
	/// 길이 1 의 노멀. (x, y, z)
	//==============================================================================
	pub fn read_vertex_normal(&self, column: usize, row: usize) -> [f64; 3] {
		let left = column.saturating_sub(1);
		let right = (column + 1).min(self.resolution - 1);
		let top = row.saturating_sub(1);
		let bottom = (row + 1).min(self.resolution - 1);
		let slope_x = (self.read_grid_height(right, row) - self.read_grid_height(left, row)) / ((right - left) as f64 * self.get_cell_width());
		let slope_z = (self.read_grid_height(column, bottom) - self.read_grid_height(column, top)) / ((bottom - top) as f64 * self.get_cell_depth());
		let inverse_length = 1.0 / (slope_x * slope_x + slope_z * slope_z + 1.0).sqrt();
		[-slope_x * inverse_length, inverse_length, -slope_z * inverse_length]
	}

	//==============================================================================
	/// 자리의 노멀 읽기. (네 점의 노멀을 부드럽게 섞은 것, 밖이면 가장 가까운 가장자리)
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 길이 1 의 위쪽 노멀.
	///
	/// # 예제
	/// 평평한 땅의 노멀
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions};
	///
	/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// assert_eq!(terrain_data.read_normal(10.0, 10.0).y, 1.0);
	/// ```
	//==============================================================================
	pub fn read_normal(&self, x: f64, z: f64) -> Vector3 {
		let (column, row, offset_x, offset_z) = self.read_cell(x, z);
		let mut sum = [0.0; 3];
		for index in 0..4 {
			let corner_x = index & 1;
			let corner_z = index >> 1;
			let amount_x = if corner_x == 1 { offset_x } else { 1.0 - offset_x };
			let amount_z = if corner_z == 1 { offset_z } else { 1.0 - offset_z };
			let amount = amount_x * amount_z;
			let corner = self.read_vertex_normal(column + corner_x, row + corner_z);
			for axis in 0..3 {
				sum[axis] += corner[axis] * amount;
			}
		}
		let length = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
		Vector3::create(sum[0] / length, sum[1] / length, sum[2] / length)
	}

	//==============================================================================
	/// 자리의 가파르기 읽기. (평평하면 0, 곧은 절벽에 가까울수록 90 도)
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 라디안.
	///
	/// # 예제
	/// 30 도보다 완만한 풀밭에만 나무 심기
	/// ```rust
	/// use vanilla::{SeededRandom, TerrainData, TerrainDataOptions};
	///
	/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut seeded_random = SeededRandom::new(7);
	/// let mut trees = Vec::new();
	/// for _ in 0..100 {
	/// 	let x = seeded_random.next_range(0.0, terrain_data.get_width());
	/// 	let z = seeded_random.next_range(0.0, terrain_data.get_depth());
	/// 	if terrain_data.read_slope(x, z) < std::f64::consts::FRAC_PI_6 && terrain_data.read_layer_weight(0, x, z) > 0.5 {
	/// 		trees.push([x, terrain_data.read_height(x, z), z]);
	/// 	}
	/// }
	/// assert_eq!(trees.len(), 100);
	/// ```
	//==============================================================================
	pub fn read_slope(&self, x: f64, z: f64) -> f64 {
		trigonometry::acos(self.read_normal(x, z).y.min(1.0))
	}

	//==============================================================================
	/// 칸의 레이어 무게 반환.
	///
	/// # 인자
	/// - `layer_index`: 레이어 번호.
	/// - `column`: 무게 그림의 x 쪽 칸 번호.
	/// - `row`: 무게 그림의 z 쪽 칸 번호.
	///
	/// # 돌려줌
	/// 0 ~ 255. (밖이면 0)
	//==============================================================================
	pub fn get_layer_weight(&self, layer_index: usize, column: usize, row: usize) -> u8 {
		if layer_index >= self.layer_count || column >= self.weight_resolution || row >= self.weight_resolution {
			return 0;
		}
		self.weights[self.read_weight_offset(column, row, layer_index >> 2) + (layer_index & 3)]
	}

	//==============================================================================
	/// 자리의 레이어 무게 읽기. (칸 가운데끼리 부드럽게, 셰이더가 읽는 값과 같은 꼴)
	///
	/// # 인자
	/// - `layer_index`: 레이어 번호.
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 0 ~ 1. (모든 레이어를 더하면 1)
	//==============================================================================
	pub fn read_layer_weight(&self, layer_index: usize, x: f64, z: f64) -> f64 {
		let last_texel = self.weight_resolution - 1;
		let texel_x = (x / self.width * self.weight_resolution as f64 - 0.5).max(0.0).min(last_texel as f64);
		let texel_z = (z / self.depth * self.weight_resolution as f64 - 0.5).max(0.0).min(last_texel as f64);
		self.read_texel_weight(layer_index, texel_x, texel_z) / WEIGHT_TOTAL
	}

	//==============================================================================
	/// 무게 그림의 자리의 무게 읽기. (칸 가운데의 번호로 잰 자리, 0 ~ weight_resolution - 1, 네 칸을 부드럽게, 0 ~ 255)
	//==============================================================================
	fn read_texel_weight(&self, layer_index: usize, texel_x: f64, texel_z: f64) -> f64 {
		let last_texel = self.weight_resolution - 1;
		let column = texel_x as usize;
		let row = texel_z as usize;
		let blend_x = texel_x - column as f64;
		let blend_z = texel_z - row as f64;
		let next_column = (column + 1).min(last_texel);
		let next_row = (row + 1).min(last_texel);
		let read_weight = |column: usize, row: usize| f64::from(self.get_layer_weight(layer_index, column, row));
		let top = read_weight(column, row) * (1.0 - blend_x) + read_weight(next_column, row) * blend_x;
		let bottom = read_weight(column, next_row) * (1.0 - blend_x) + read_weight(next_column, next_row) * blend_x;
		top * (1.0 - blend_z) + bottom * blend_z
	}

	//==============================================================================
	/// 자리에서 가장 짙은 레이어 읽기. (발소리, 먼지, 뿌리기를 가를 때)
	///
	/// # 인자
	/// - `x`: 지형 기준 x. (미터)
	/// - `z`: 지형 기준 z. (미터)
	///
	/// # 돌려줌
	/// 레이어 번호. (같으면 앞의 것)
	//==============================================================================
	pub fn read_dominant_layer(&self, x: f64, z: f64) -> usize {
		let mut dominant_layer = 0;
		let mut dominant_weight = -1.0;
		for layer in 0..self.layer_count {
			let weight = self.read_layer_weight(layer, x, z);
			if weight > dominant_weight {
				dominant_layer = layer;
				dominant_weight = weight;
			}
		}
		dominant_layer
	}

	//==============================================================================
	/// 광선으로 맞히기. (위에서 내려오는 쪽만, 처음 맞은 자리)
	/// - 광선을 칸의 가장자리와 대각선마다 끊어 가며 높이와의 차가 0 을 지나는 곳을 찾는다. 이웃한 칸이 같은 점을 나눠 봐서 틈으로 새지 않는다.
	/// - 뚫린 칸은 지나간다. (땅 밑으로 내려간 광선은 땅을 아래에서 위로 지나는 것이라 다시 맞지 않는다)
	///
	/// # 인자
	/// - `origin`: 지형 기준 시작 자리.
	/// - `direction`: 방향. (길이는 상관없다)
	/// - `maximum_distance`: 볼 거리. (미터, 끝없이 보려면 f64::INFINITY)
	///
	/// # 돌려줌
	/// 맞은 거리와 자리와 노멀. (지형 기준, 맞지 않으면 None)
	///
	/// # 예제
	/// 곧게 내려다보기
	/// ```rust
	/// use vanilla::{TerrainData, TerrainDataOptions, Vector3};
	///
	/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let hit = terrain_data.raycast(Vector3::create(8.0, 10.0, 8.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY).unwrap();
	/// assert_eq!((hit.distance, hit.position.y), (10.0, 0.0));
	/// ```
	//==============================================================================
	pub fn raycast(&self, origin: Vector3, direction: Vector3, maximum_distance: f64) -> Option<TerrainRaycastHit> {
		self.raycast_surface(origin, direction, maximum_distance, false)
	}

	//==============================================================================
	/// 구멍도 막힌 땅으로 보고 광선으로 맞히기. (뚫린 자리를 메우는 붓처럼 구멍이 있는 자리를 집을 때)
	///
	/// # 인자
	/// - `origin`: 지형 기준 시작 자리.
	/// - `direction`: 방향. (길이는 상관없다)
	/// - `maximum_distance`: 볼 거리. (미터, 끝없이 보려면 f64::INFINITY)
	///
	/// # 돌려줌
	/// raycast 와 같은 것.
	///
	/// # 예제
	/// 구멍을 집어 메우기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions, Vector3};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// terrain_data.paint_holes(&TerrainBrush::new(8.0, 8.0, 2.0), true);
	/// let hit = terrain_data.raycast_including_holes(Vector3::create(8.0, 10.0, 8.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY).unwrap();
	/// terrain_data.paint_holes(&TerrainBrush::new(hit.position.x, hit.position.z, 3.0), false);
	/// assert!(!terrain_data.has_holes());
	/// ```
	//==============================================================================
	pub fn raycast_including_holes(&self, origin: Vector3, direction: Vector3, maximum_distance: f64) -> Option<TerrainRaycastHit> {
		self.raycast_surface(origin, direction, maximum_distance, true)
	}

	//==============================================================================
	/// 광선으로 맞히기의 본체. (is_hole_included 면 뚫린 칸도 맞힌다)
	//==============================================================================
	fn raycast_surface(&self, origin: Vector3, direction: Vector3, maximum_distance: f64, is_hole_included: bool) -> Option<TerrainRaycastHit> {
		let direction_length = (direction.x * direction.x + direction.y * direction.y + direction.z * direction.z).sqrt();
		if !(direction_length > 0.0) || !direction_length.is_finite() {
			return None;
		}
		let ray = TerrainRay { origin, direction: Vector3::create(direction.x / direction_length, direction.y / direction_length, direction.z / direction_length) };
		// 지형의 네모(x, z) 안에 드는 거리.
		let mut enter_distance = 0.0_f64;
		let mut exit_distance = maximum_distance;
		for (start, step, size) in [(ray.origin.x, ray.direction.x, self.width), (ray.origin.z, ray.direction.z, self.depth)] {
			if step == 0.0 {
				if start < 0.0 || start > size {
					return None;
				}
				continue;
			}
			let first = -start / step;
			let second = (size - start) / step;
			enter_distance = enter_distance.max(first.min(second));
			exit_distance = exit_distance.min(first.max(second));
		}
		if !(enter_distance <= exit_distance) {
			return None;
		}
		if ray.direction.x == 0.0 && ray.direction.z == 0.0 {
			let drop = ray.origin.y - self.read_height(ray.origin.x, ray.origin.z);
			if ray.direction.y < 0.0 && drop >= 0.0 && drop <= maximum_distance && (is_hole_included || !self.is_hole_at(ray.origin.x, ray.origin.z)) {
				return Some(self.create_raycast_hit(&ray, drop));
			}
			return None;
		}
		self.raycast_cells(&ray, enter_distance, exit_distance, is_hole_included)
	}

	//==============================================================================
	/// 붓이 닿는 높이 점의 네모. (편집 앞에 떠 둘 때)
	///
	/// # 인자
	/// - `brush`: 붓.
	///
	/// # 돌려줌
	/// 네모. (지형 밖이거나 쓸 수 없는 붓이면 None)
	//==============================================================================
	pub fn read_brush_region(&self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		if !brush.is_valid() {
			return None;
		}
		let cell_width = self.get_cell_width();
		let cell_depth = self.get_cell_depth();
		TerrainRegion::create_clipped(
			((brush.x - brush.radius) / cell_width).ceil(),
			((brush.z - brush.radius) / cell_depth).ceil(),
			((brush.x + brush.radius) / cell_width).floor(),
			((brush.z + brush.radius) / cell_depth).floor(),
			self.resolution,
		)
	}

	//==============================================================================
	/// 붓이 닿는 무게 칸의 네모. (칠하기 앞에 떠 둘 때)
	///
	/// # 인자
	/// - `brush`: 붓.
	///
	/// # 돌려줌
	/// 네모. (지형 밖이거나 쓸 수 없는 붓이면 None)
	//==============================================================================
	pub fn read_brush_weight_region(&self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		if !brush.is_valid() {
			return None;
		}
		let texel_width = self.width / self.weight_resolution as f64;
		let texel_depth = self.depth / self.weight_resolution as f64;
		TerrainRegion::create_clipped(
			((brush.x - brush.radius) / texel_width - 0.5).ceil(),
			((brush.z - brush.radius) / texel_depth - 0.5).ceil(),
			((brush.x + brush.radius) / texel_width - 0.5).floor(),
			((brush.z + brush.radius) / texel_depth - 0.5).floor(),
			self.weight_resolution,
		)
	}

	//==============================================================================
	/// 붓이 닿는 칸의 네모. (구멍을 뚫기 앞에 떠 둘 때)
	///
	/// # 인자
	/// - `brush`: 붓.
	///
	/// # 돌려줌
	/// 네모. (지형 밖이거나 쓸 수 없는 붓이면 None)
	//==============================================================================
	pub fn read_brush_hole_region(&self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		if !brush.is_valid() {
			return None;
		}
		let center_x = brush.x / self.get_cell_width();
		let center_z = brush.z / self.get_cell_depth();
		let radius_x = brush.radius / self.get_cell_width();
		let radius_z = brush.radius / self.get_cell_depth();
		// 칸보다 작은 붓도 가운데가 든 칸에는 닿는다.
		TerrainRegion::create_clipped(
			(center_x - radius_x - 0.5).ceil().min(center_x.floor()),
			(center_z - radius_z - 0.5).ceil().min(center_z.floor()),
			(center_x + radius_x - 0.5).floor().max(center_x.floor()),
			(center_z + radius_z - 0.5).floor().max(center_z.floor()),
			self.resolution - 1,
		)
	}

	//==============================================================================
	/// 구멍 뚫기와 메우기. (칸의 가운데가 붓의 원 안에 들면, 칸보다 작은 붓이면 붓의 가운데가 든 칸)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 와 falloff 는 쓰지 않는다)
	/// - `is_hole`: 뚫으면 true, 메우면 false.
	///
	/// # 돌려줌
	/// 칸의 네모. (Terrain3D::update_holes 에 넘긴다, 바뀐 칸이 없으면 None)
	///
	/// # 예제
	/// 동굴의 입구를 뚫고 저장하기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions, Vector3};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// assert!(terrain_data.paint_holes(&TerrainBrush::new(32.0, 32.0, 3.0), true).is_some());
	/// let hit = terrain_data.raycast(Vector3::create(32.0, 10.0, 32.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY);
	/// assert!(hit.is_none());
	/// assert!(TerrainData::create_from_bytes(&terrain_data.write_bytes()).unwrap().has_holes());
	/// ```
	//==============================================================================
	pub fn paint_holes(&mut self, brush: &TerrainBrush, is_hole: bool) -> Option<TerrainRegion> {
		let region = self.read_brush_hole_region(brush)?;
		let cell_width = self.get_cell_width();
		let cell_depth = self.get_cell_depth();
		let center_column = (brush.x / cell_width).floor();
		let center_row = (brush.z / cell_depth).floor();
		let mut is_changed = false;
		for row in region.row..region.row + region.row_count {
			for column in region.column..region.column + region.column_count {
				let delta_x = (column as f64 + 0.5) * cell_width - brush.x;
				let delta_z = (row as f64 + 0.5) * cell_depth - brush.z;
				if delta_x * delta_x + delta_z * delta_z <= brush.radius * brush.radius || (column as f64 == center_column && row as f64 == center_row) {
					is_changed = self.write_hole_cell(row * (self.resolution - 1) + column, is_hole) || is_changed;
				}
			}
		}
		is_changed.then_some(region)
	}

	//==============================================================================
	/// 높이의 범위 읽기.
	///
	/// # 돌려줌
	/// 가장 낮은 높이와 가장 높은 높이. (미터)
	///
	/// # 예제
	/// 가장 높은 곳을 100 미터로 맞추기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions, TerrainResizeOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// terrain_data.raise_heights(&TerrainBrush::new(32.0, 32.0, 20.0));
	/// let (minimum, maximum) = terrain_data.read_height_range();
	/// let mut options = TerrainResizeOptions::default();
	/// options.height_scale = 100.0 / (maximum - minimum);
	/// assert_eq!(terrain_data.create_resized(&options).unwrap().read_height_range(), (0.0, 100.0));
	/// ```
	//==============================================================================
	pub fn read_height_range(&self) -> (f64, f64) {
		let (minimum, maximum) = self.heights.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(minimum, maximum), height| (minimum.min(*height), maximum.max(*height)));
		(f64::from(minimum), f64::from(maximum))
	}

	//==============================================================================
	/// 올리기와 내리기. (붓 가운데에서 strength 미터만큼, 음수면 내린다)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 미터)
	///
	/// # 돌려줌
	/// 바뀐 네모.
	///
	/// # 예제
	/// 언덕과 구덩이
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut brush = TerrainBrush::new(20.0, 20.0, 10.0);
	/// brush.strength = 5.0;
	/// terrain_data.raise_heights(&brush);
	/// brush.strength = -3.0;
	/// brush.x = 44.0;
	/// terrain_data.raise_heights(&brush);
	/// assert_eq!((terrain_data.read_height(20.0, 20.0), terrain_data.read_height(44.0, 20.0)), (5.0, -3.0));
	/// ```
	//==============================================================================
	pub fn raise_heights(&mut self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		let strength = brush.strength;
		self.apply_height_brush(brush, |height, mask, _, _| height + strength * mask)
	}

	//==============================================================================
	/// 부드럽게 하기. (둘레 아홉 점의 평균 쪽으로, 붓을 대기 전의 높이로 셈한다)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 한 번에 다가가는 몫 0 ~ 1)
	///
	/// # 돌려줌
	/// 바뀐 네모.
	//==============================================================================
	pub fn smooth_heights(&mut self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		let region = self.read_brush_region(brush)?;
		let last_index = self.resolution - 1;
		// 붓보다 한 줄 넓게 떠 둔다. (이웃을 읽는 동안 고친 값이 섞이지 않게)
		let margin_column = region.column.saturating_sub(1);
		let margin_row = region.row.saturating_sub(1);
		let margin = TerrainRegion {
			column: margin_column,
			row: margin_row,
			column_count: (region.column + region.column_count).min(last_index) - margin_column + 1,
			row_count: (region.row + region.row_count).min(last_index) - margin_row + 1,
		};
		let saved_heights = self.read_heights(margin);
		let strength = brush.strength.clamp(0.0, 1.0);
		self.apply_height_brush(brush, |height, mask, column, row| {
			let mut sum = 0.0;
			let mut count = 0.0;
			for neighbor_row in row.saturating_sub(1)..=(row + 1).min(last_index) {
				for neighbor_column in column.saturating_sub(1)..=(column + 1).min(last_index) {
					sum += f64::from(saved_heights[(neighbor_row - margin.row) * margin.column_count + neighbor_column - margin.column]);
					count += 1.0;
				}
			}
			height + (sum / count - height) * strength * mask
		})
	}

	//==============================================================================
	/// 평평하게 하기. (붓 안의 평균 높이 쪽으로, 평균은 가장자리 풀림만큼 덜 친다)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 한 번에 다가가는 몫 0 ~ 1)
	///
	/// # 돌려줌
	/// 바뀐 네모.
	//==============================================================================
	pub fn flatten_heights(&mut self, brush: &TerrainBrush) -> Option<TerrainRegion> {
		let mut sum = 0.0;
		let mut mask_sum = 0.0;
		self.apply_height_brush(brush, |height, mask, _, _| {
			sum += height * mask;
			mask_sum += mask;
			height
		});
		if !(mask_sum > 0.0) {
			return None;
		}
		self.level_heights(brush, sum / mask_sum)
	}

	//==============================================================================
	/// 정한 높이로 맞추기.
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 한 번에 다가가는 몫 0 ~ 1)
	/// - `target_height`: 맞출 높이. (미터)
	///
	/// # 돌려줌
	/// 바뀐 네모.
	///
	/// # 예제
	/// 집터 닦기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut wide_brush = TerrainBrush::new(32.0, 32.0, 40.0);
	/// wide_brush.strength = 3.0;
	/// terrain_data.add_height_noise(&wide_brush, 12.0, 5);
	/// terrain_data.level_heights(&TerrainBrush::new(32.0, 32.0, 10.0), 2.0);
	/// assert_eq!(terrain_data.read_height(32.0, 32.0), 2.0);
	/// ```
	//==============================================================================
	pub fn level_heights(&mut self, brush: &TerrainBrush, target_height: f64) -> Option<TerrainRegion> {
		if !is_storable_height(target_height) {
			return None;
		}
		let strength = brush.strength.clamp(0.0, 1.0);
		self.apply_height_brush(brush, |height, mask, _, _| height + (target_height - height) * strength * mask)
	}

	//==============================================================================
	/// 노이즈 얹기. (네 옥타브의 기울기 노이즈, 같은 씨앗이면 붓을 옮겨도 이어진다)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 가장 큰 높이, 미터)
	/// - `noise_size`: 가장 큰 굴곡의 크기. (미터, 0 보다 커야 한다)
	/// - `seed`: 씨앗.
	///
	/// # 돌려줌
	/// 바뀐 네모.
	//==============================================================================
	pub fn add_height_noise(&mut self, brush: &TerrainBrush, noise_size: f64, seed: i32) -> Option<TerrainRegion> {
		if !(noise_size > 0.0) || !noise_size.is_finite() {
			return None;
		}
		let cell_width = self.get_cell_width();
		let cell_depth = self.get_cell_depth();
		let strength = brush.strength;
		self.apply_height_brush(brush, |height, mask, column, row| height + strength * mask * read_fractal_noise(column as f64 * cell_width / noise_size, row as f64 * cell_depth / noise_size, seed))
	}

	//==============================================================================
	/// 레이어 칠하기. (그 레이어의 무게를 1 쪽으로, 나머지는 서로의 비율을 지키며 줄인다, 칸마다의 합은 늘 255)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 는 한 번에 다가가는 몫 0 ~ 1)
	/// - `layer_index`: 칠할 레이어 번호.
	///
	/// # 돌려줌
	/// 무게 그림에서 바뀐 네모. (Terrain3D::update_weights 에 넘긴다)
	///
	/// # 예제
	/// 길 칠하기
	/// ```rust
	/// use vanilla::{TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut region = None;
	/// for step in 0..=64 {
	/// 	let brush = TerrainBrush::new(f64::from(step) * 2.0, 32.0, 4.0);
	/// 	region = TerrainData::unite_regions(region, terrain_data.paint_layer(&brush, 2));
	/// }
	/// assert_eq!(region.unwrap().column_count, 128);
	/// assert_eq!(terrain_data.read_dominant_layer(32.0, 32.0), 2);
	/// ```
	//==============================================================================
	pub fn paint_layer(&mut self, brush: &TerrainBrush, layer_index: usize) -> Option<TerrainRegion> {
		let region = self.read_brush_weight_region(brush)?;
		if layer_index >= self.layer_count {
			return None;
		}
		let strength = brush.strength.clamp(0.0, 1.0);
		let texel_count = self.weight_resolution * self.weight_resolution;
		let texel_width = self.width / self.weight_resolution as f64;
		let texel_depth = self.depth / self.weight_resolution as f64;
		let mut layer_values = [0.0; TERRAIN_MAXIMUM_LAYERS];
		for row in region.row..region.row + region.row_count {
			for column in region.column..region.column + region.column_count {
				let amount = strength * brush.read_mask((column as f64 + 0.5) * texel_width - brush.x, (row as f64 + 0.5) * texel_depth - brush.z);
				if !(amount > 0.0) {
					continue;
				}
				let texel = row * self.weight_resolution + column;
				for (layer, value) in layer_values.iter_mut().enumerate().take(self.layer_count) {
					*value = f64::from(self.weights[((layer >> 2) * texel_count + texel) * 4 + (layer & 3)]);
				}
				let previous_weight = layer_values[layer_index];
				let remaining = WEIGHT_TOTAL - previous_weight;
				let mut increase = (remaining * amount + 0.5).floor();
				if increase == 0.0 && remaining > 0.0 && amount >= PAINT_MINIMUM_STRENGTH {
					increase = 1.0;
				}
				if increase == 0.0 {
					continue;
				}
				self.weights[((layer_index >> 2) * texel_count + texel) * 4 + (layer_index & 3)] = (previous_weight + increase) as u8;
				self.write_shared_weights(texel, &layer_values[..self.layer_count], Some(layer_index), remaining, remaining - increase);
			}
		}
		Some(region)
	}

	//==============================================================================
	/// 바이트로 내보내기. (판 번호가 있는 두 엔진 공통의 꼴, 리틀 엔디언, 모듈 머리말)
	///
	/// # 돌려줌
	/// 바이트.
	//==============================================================================
	pub fn write_bytes(&self) -> Vec<u8> {
		let mut bytes = Vec::with_capacity(BYTES_HEADER_LENGTH + self.heights.len() * 4 + self.weights.len() + self.holes.as_ref().map_or(0, |holes| holes.len().div_ceil(8)));
		let flags = if self.holes.is_some() { BYTES_FLAG_HOLES } else { 0 };
		bytes.extend_from_slice(&BYTES_MAGIC);
		for value in [BYTES_VERSION, self.resolution as u32, self.layer_count as u32, self.weight_resolution as u32, flags] {
			bytes.extend_from_slice(&value.to_le_bytes());
		}
		bytes.extend_from_slice(&self.width.to_le_bytes());
		bytes.extend_from_slice(&self.depth.to_le_bytes());
		for height in &self.heights {
			bytes.extend_from_slice(&height.to_le_bytes());
		}
		bytes.extend_from_slice(&self.weights);
		if let Some(holes) = &self.holes {
			bytes.extend(holes.chunks(8).map(|cells| cells.iter().enumerate().fold(0, |byte, (bit, hole)| byte | hole << bit)));
		}
		bytes
	}

	//==============================================================================
	/// 격자 안의 점의 높이.
	//==============================================================================
	fn read_grid_height(&self, column: usize, row: usize) -> f64 {
		f64::from(self.heights[row * self.resolution + column])
	}

	//==============================================================================
	/// 자리가 드는 칸과 칸 안의 몫. (밖이면 가장 가까운 가장자리)
	//==============================================================================
	fn read_cell(&self, x: f64, z: f64) -> (usize, usize, f64, f64) {
		let cell_count = (self.resolution - 1) as f64;
		let grid_x = (x / self.width).max(0.0).min(1.0) * cell_count;
		let grid_z = (z / self.depth).max(0.0).min(1.0) * cell_count;
		let column = (grid_x as usize).min(self.resolution - 2);
		let row = (grid_z as usize).min(self.resolution - 2);
		(column, row, grid_x - column as f64, grid_z - row as f64)
	}

	//==============================================================================
	/// 광선이 지나는 칸을 차례로 보기.
	//==============================================================================
	fn raycast_cells(&self, ray: &TerrainRay, enter_distance: f64, exit_distance: f64, is_hole_included: bool) -> Option<TerrainRaycastHit> {
		let cell_width = self.get_cell_width();
		let cell_depth = self.get_cell_depth();
		let last_cell = (self.resolution - 2) as f64;
		let (origin, direction) = (ray.origin, ray.direction);
		let mut column = ((origin.x + direction.x * enter_distance) / cell_width).floor().max(0.0).min(last_cell);
		let mut row = ((origin.z + direction.z * enter_distance) / cell_depth).floor().max(0.0).min(last_cell);
		let mut distance = enter_distance;
		let mut gap = self.read_ray_gap(ray, distance);
		let read_edge = |cell: f64, step: f64| if step > 0.0 { cell + 1.0 } else { cell };
		loop {
			// 이 칸을 나가는 거리.
			let distance_x = if direction.x != 0.0 { (read_edge(column, direction.x) * cell_width - origin.x) / direction.x } else { f64::INFINITY };
			let distance_z = if direction.z != 0.0 { (read_edge(row, direction.z) * cell_depth - origin.z) / direction.z } else { f64::INFINITY };
			let next_distance = distance_x.min(distance_z).min(exit_distance).max(distance);
			// 대각선을 지나는 거리. (칸 안의 x 몫과 z 몫이 같아지는 곳)
			let diagonal_step = direction.x / cell_width - direction.z / cell_depth;
			let diagonal_distance = if diagonal_step != 0.0 { ((column - row) - (origin.x / cell_width - origin.z / cell_depth)) / diagonal_step } else { -1.0 };
			let is_diagonal_crossed = diagonal_distance > distance && diagonal_distance < next_distance;
			for stop_distance in is_diagonal_crossed.then_some(diagonal_distance).into_iter().chain([next_distance]) {
				let next_gap = self.read_ray_gap(ray, stop_distance);
				if gap >= 0.0 && next_gap < 0.0 && (is_hole_included || !self.is_hole(column as usize, row as usize)) {
					return Some(self.create_raycast_hit(ray, distance + (stop_distance - distance) * gap / (gap - next_gap)));
				}
				distance = stop_distance;
				gap = next_gap;
			}
			if next_distance >= exit_distance {
				return None;
			}
			if distance_x <= distance_z {
				column += direction.x.signum();
			}
			if distance_z <= distance_x {
				row += direction.z.signum();
			}
			if column < 0.0 || column > last_cell || row < 0.0 || row > last_cell {
				return None;
			}
		}
	}

	//==============================================================================
	/// 광선 위의 자리와 땅의 높이 차. (위면 양수)
	//==============================================================================
	fn read_ray_gap(&self, ray: &TerrainRay, distance: f64) -> f64 {
		ray.origin.y + ray.direction.y * distance - self.read_height(ray.origin.x + ray.direction.x * distance, ray.origin.z + ray.direction.z * distance)
	}

	//==============================================================================
	/// 맞은 결과 짓기.
	//==============================================================================
	fn create_raycast_hit(&self, ray: &TerrainRay, distance: f64) -> TerrainRaycastHit {
		let x = ray.origin.x + ray.direction.x * distance;
		let z = ray.origin.z + ray.direction.z * distance;
		TerrainRaycastHit { distance, position: Vector3::create(x, self.read_height(x, z), z), normal: self.read_normal(x, z) }
	}

	//==============================================================================
	/// 붓이 닿는 점마다 높이 바꾸기. (새 높이를 내는 함수는 앞 높이, 풀림, 점 번호 둘을 받는다, 새 높이가 f32 의 범위를 넘는 점은 그대로 둔다)
	//==============================================================================
	fn apply_height_brush(&mut self, brush: &TerrainBrush, mut read_next_height: impl FnMut(f64, f64, usize, usize) -> f64) -> Option<TerrainRegion> {
		let region = self.read_brush_region(brush)?;
		let cell_width = self.get_cell_width();
		let cell_depth = self.get_cell_depth();
		for row in region.row..region.row + region.row_count {
			for column in region.column..region.column + region.column_count {
				let mask = brush.read_mask(column as f64 * cell_width - brush.x, row as f64 * cell_depth - brush.z);
				if mask > 0.0 {
					let height = self.read_grid_height(column, row);
					let next_height = read_next_height(height, mask, column, row);
					if is_storable_height(next_height) {
						self.heights[row * self.resolution + column] = next_height as f32;
					}
				}
			}
		}
		Some(region)
	}

	//==============================================================================
	/// 남은 무게를 비율대로 나눠 쓰기. (쌓아 가며 반올림해 합이 꼭 맞는다)
	//==============================================================================
	fn write_shared_weights(&mut self, texel: usize, values: &[f64], skipped_layer: Option<usize>, previous_total: f64, next_total: f64) {
		let texel_count = self.weight_resolution * self.weight_resolution;
		let mut value_sum = 0.0;
		let mut written_sum = 0.0;
		for (layer, value) in values.iter().enumerate() {
			if skipped_layer == Some(layer) {
				continue;
			}
			value_sum += value;
			let next_sum = (value_sum * next_total / previous_total + 0.5).floor();
			self.weights[((layer >> 2) * texel_count + texel) * 4 + (layer & 3)] = (next_sum - written_sum) as u8;
			written_sum = next_sum;
		}
	}

	//==============================================================================
	/// 무게 배열에서 칸이 시작하는 자리.
	//==============================================================================
	fn read_weight_offset(&self, column: usize, row: usize, slice: usize) -> usize {
		((slice * self.weight_resolution + row) * self.weight_resolution + column) * 4
	}
}

//==============================================================================
/// 노이즈 격자점의 섞은 수. (두 엔진이 같은 값, 32 비트 정수 셈만 쓴다)
//==============================================================================
fn hash_noise_point(column: i32, row: i32, seed: i32) -> u32 {
	let mut hash = (column as u32).wrapping_mul(0x27D4_EB2D) ^ (row as u32).wrapping_mul(0x1656_67B1) ^ (seed as u32).wrapping_mul(0x9E37_79B1);
	hash = (hash ^ (hash >> 15)).wrapping_mul(0x85EB_CA6B);
	hash = (hash ^ (hash >> 13)).wrapping_mul(0xC2B2_AE35);
	hash ^ (hash >> 16)
}

//==============================================================================
/// 격자점 하나가 노이즈에 주는 몫.
//==============================================================================
fn read_noise_corner(column: i32, row: i32, offset_x: f64, offset_z: f64, seed: i32) -> f64 {
	let (gradient_x, gradient_z) = NOISE_GRADIENTS[(hash_noise_point(column, row, seed) & 7) as usize];
	gradient_x * offset_x + gradient_z * offset_z
}

//==============================================================================
/// 기울기 노이즈 하나. (대략 -1 ~ 1, 격자점에서 0)
//==============================================================================
fn read_gradient_noise(x: f64, z: f64, seed: i32) -> f64 {
	let column = x.floor() as i32;
	let row = z.floor() as i32;
	let offset_x = x - x.floor();
	let offset_z = z - z.floor();
	let blend_x = offset_x * offset_x * offset_x * (offset_x * (offset_x * 6.0 - 15.0) + 10.0);
	let blend_z = offset_z * offset_z * offset_z * (offset_z * (offset_z * 6.0 - 15.0) + 10.0);
	let top = read_noise_corner(column, row, offset_x, offset_z, seed) * (1.0 - blend_x) + read_noise_corner(column + 1, row, offset_x - 1.0, offset_z, seed) * blend_x;
	let bottom = read_noise_corner(column, row + 1, offset_x, offset_z - 1.0, seed) * (1.0 - blend_x) + read_noise_corner(column + 1, row + 1, offset_x - 1.0, offset_z - 1.0, seed) * blend_x;
	top * (1.0 - blend_z) + bottom * blend_z
}

//==============================================================================
/// 옥타브를 겹친 노이즈. (대략 -1 ~ 1)
//==============================================================================
fn read_fractal_noise(x: f64, z: f64, seed: i32) -> f64 {
	let mut sum = 0.0;
	let mut amplitude = 1.0;
	let mut amplitude_sum = 0.0;
	let mut frequency = 1.0;
	for octave in 0..NOISE_OCTAVE_COUNT {
		sum += read_gradient_noise(x * frequency, z * frequency, seed.wrapping_add(octave)) * amplitude;
		amplitude_sum += amplitude;
		amplitude *= 0.5;
		frequency *= 2.0;
	}
	sum / amplitude_sum
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;
	use crate::base::seededrandom::SeededRandom;

	//==============================================================================
	/// 세기와 풀림까지 주는 붓.
	//==============================================================================
	pub(crate) fn create_brush(x: f64, z: f64, radius: f64, strength: f64, falloff: f64) -> TerrainBrush {
		TerrainBrush { x, z, radius, strength, falloff }
	}

	//==============================================================================
	/// 정사각 지형. (점 사이 1 미터)
	//==============================================================================
	fn create_square(resolution: usize, layer_count: usize) -> TerrainData {
		let size = (resolution - 1) as f64;
		TerrainData::create(&TerrainDataOptions { resolution, width: size, depth: size, layer_count, weight_resolution: None }).unwrap()
	}

	//==============================================================================
	/// 두 엔진이 같이 쓰는 지형. (원본 짝: tests/graphics3d/terraindatafixture.mjs, 같은 편집을 같은 차례로 한다)
	//==============================================================================
	pub(crate) fn create_fixture_terrain() -> TerrainData {
		let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 33, width: 40.0, depth: 24.0, layer_count: 6, weight_resolution: Some(32) }).unwrap();
		terrain_data.add_height_noise(&create_brush(20.0, 12.0, 40.0, 4.0, 0.0), 9.5, 11);
		terrain_data.raise_heights(&create_brush(12.3, 9.1, 7.7, 6.5, 0.8));
		terrain_data.raise_heights(&create_brush(38.0, 22.0, 6.0, -2.25, 0.5));
		terrain_data.level_heights(&create_brush(28.0, 6.0, 5.0, 0.75, 0.3), 3.5);
		terrain_data.flatten_heights(&create_brush(8.0, 18.0, 4.5, 0.6, 0.5));
		terrain_data.smooth_heights(&create_brush(20.0, 12.0, 9.0, 0.9, 1.0));
		terrain_data.paint_layer(&create_brush(14.0, 10.0, 8.0, 0.7, 0.5), 1);
		terrain_data.paint_layer(&create_brush(20.0, 12.0, 9.0, 0.35, 1.0), 5);
		terrain_data.paint_layer(&create_brush(24.0, 12.0, 6.0, 1.0, 0.2), 3);
		terrain_data.paint_layer(&create_brush(10.0, 16.0, 9.0, 0.03, 0.5), 2);
		terrain_data.set_layer_count(5);
		terrain_data
	}

	//==============================================================================
	/// 칸마다 무게의 합이 255 인지.
	//==============================================================================
	fn is_weight_total_kept(terrain_data: &TerrainData) -> bool {
		let weight_resolution = terrain_data.get_weight_resolution();
		(0..weight_resolution * weight_resolution).all(|texel| (0..terrain_data.get_layer_count()).map(|layer| u32::from(terrain_data.get_layer_weight(layer, texel % weight_resolution, texel / weight_resolution))).sum::<u32>() == 255)
	}

	#[test]
	fn creates_only_valid_grids() {
		let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
		assert_eq!((terrain_data.get_resolution(), terrain_data.get_weight_resolution(), terrain_data.get_cell_width(), terrain_data.get_layer_count()), (129, 128, 1.0, 4));
		assert_eq!(terrain_data.read_layer_weight(0, 3.0, 3.0), 1.0);
		let base = TerrainDataOptions::default();
		for options in [
			TerrainDataOptions { resolution: 100, ..base },
			TerrainDataOptions { resolution: 2, ..base },
			TerrainDataOptions { resolution: 8193, ..base },
			TerrainDataOptions { width: 0.0, ..base },
			TerrainDataOptions { depth: f64::INFINITY, ..base },
			TerrainDataOptions { layer_count: 0, ..base },
			TerrainDataOptions { layer_count: TERRAIN_MAXIMUM_LAYERS + 1, ..base },
			TerrainDataOptions { weight_resolution: Some(0), ..base },
		] {
			assert!(TerrainData::create(&options).is_none(), "{options:?}");
		}
		assert_eq!(TerrainData::create(&TerrainDataOptions { layer_count: 9, ..base }).unwrap().get_weight_slice_count(), 3);
	}

	#[test]
	fn reads_height_images() {
		let bytes: [u8; 6] = [0, 255, 0, 51, 51, 51];
		let options = TerrainDataOptions { resolution: 5, width: 4.0, depth: 4.0, ..TerrainDataOptions::default() };
		let terrain_data = TerrainData::create_from_height_samples(&bytes, 3, 2, 255.0, -10.0, 40.0, &options).unwrap();
		assert_eq!([(0, 0), (2, 0), (1, 0), (4, 4), (2, 2)].map(|(column, row)| terrain_data.get_height(column, row)), [-10.0, 40.0, 15.0, 0.0, 20.0]);
		assert!(TerrainData::create_from_height_samples(&bytes, 3, 3, 255.0, 0.0, 1.0, &options).is_none());
		let samples: [u16; 4] = [0, 65535, 0, 65535];
		assert_eq!(TerrainData::create_from_height_samples(&samples, 2, 2, 65535.0, 0.0, 1.0, &TerrainDataOptions { resolution: 3, ..options }).unwrap().get_height(2, 1), 1.0);
	}

	#[test]
	fn reads_heights_and_normals() {
		let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 3, width: 4.0, depth: 2.0, ..TerrainDataOptions::default() }).unwrap();
		terrain_data.set_height(1, 1, 4.0);
		assert_eq!([(2.0, 1.0), (1.0, 0.5), (3.0, 0.5), (3.0, 0.75), (-5.0, -5.0)].map(|(x, z)| terrain_data.read_height(x, z)), [4.0, 2.0, 0.0, 1.0, 0.0]);
		assert!(terrain_data.contains(4.0, 2.0) && !terrain_data.contains(4.1, 1.0));
		assert!(terrain_data.set_height(3, 0, 1.0).is_none() && terrain_data.set_height(0, 0, f64::NAN).is_none());
		// 한쪽으로 기운 면: 어디서나 같은 노멀과 가파르기.
		let mut slope = TerrainData::create(&TerrainDataOptions { resolution: 17, width: 32.0, depth: 32.0, ..TerrainDataOptions::default() }).unwrap();
		for row in 0..17 {
			for column in 0..17 {
				slope.set_height(column, row, column as f64 * 2.0);
			}
		}
		for (x, z) in [(0.0, 0.0), (13.3, 7.7), (32.0, 32.0)] {
			let normal = slope.read_normal(x, z);
			assert!((normal.x + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12 && (normal.y - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
			assert!((slope.read_slope(x, z) - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
		}
	}

	#[test]
	fn raycasts_hit_the_surface() {
		let terrain_data = create_fixture_terrain();
		let mut seeded_random = SeededRandom::new(5);
		for index in 0..400 {
			let target_x = seeded_random.next_range(0.0, 40.0);
			let target_z = seeded_random.next_range(0.0, 24.0);
			let target = Vector3::create(target_x, terrain_data.read_height(target_x, target_z), target_z);
			let origin_x = seeded_random.next_range(-10.0, 50.0);
			let origin_y = seeded_random.next_range(25.0, 40.0);
			let origin = Vector3::create(origin_x, origin_y, seeded_random.next_range(-10.0, 34.0));
			let delta = Vector3::create(target.x - origin.x, target.y - origin.y, target.z - origin.z);
			let distance = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
			let direction = Vector3::create(delta.x * 3.0, delta.y * 3.0, delta.z * 3.0);
			let hit = terrain_data.raycast(origin, direction, f64::INFINITY).unwrap_or_else(|| panic!("{index}"));
			assert!(hit.distance <= distance + 1e-9, "{index}");
			assert!((hit.position.y - (origin.y + delta.y * hit.distance / distance)).abs() < 1e-9, "{index}");
			assert!(terrain_data.raycast(origin, direction, hit.distance - 0.01).is_none(), "{index}");
		}
		let flat = create_square(17, 4);
		let raycast = |origin: (f64, f64, f64), direction: (f64, f64, f64)| flat.raycast(Vector3::create(origin.0, origin.1, origin.2), Vector3::create(direction.0, direction.1, direction.2), f64::INFINITY);
		assert_eq!(raycast((8.0, 10.0, 8.0), (0.0, -2.0, 0.0)).unwrap().distance, 10.0);
		for (origin, direction) in [((8.0, -1.0, 8.0), (0.0, 1.0, 0.0)), ((8.0, -1.0, 8.0), (0.1, 1.0, 0.2)), ((20.0, 10.0, 8.0), (0.0, -1.0, 0.0)), ((8.0, 1.0, 8.0), (0.0, 0.0, 0.0))] {
			assert!(raycast(origin, direction).is_none(), "{origin:?} {direction:?}");
		}
		assert_eq!(raycast((-4.0, 4.0, 8.0), (1.0, -1.0, 0.0)).unwrap().position.x, 0.0);
		// 칸의 가장자리와 대각선을 따라가는 광선.
		assert!((raycast((0.0, 4.0, 0.0), (1.0, -1.0, 1.0)).unwrap().position.x - 4.0).abs() < 1e-12);
		assert!((raycast((12.0, 4.0, 3.0), (-1.0, -1.0, 0.0)).unwrap().position.x - 8.0).abs() < 1e-12);
	}

	#[test]
	fn brushes_change_only_their_region() {
		let mut terrain_data = create_square(33, 4);
		let brush = create_brush(10.0, 12.0, 4.0, 2.0, 0.0);
		let region = TerrainRegion { column: 6, row: 8, column_count: 9, row_count: 9 };
		assert_eq!(terrain_data.raise_heights(&brush), Some(region));
		assert_eq!([(10, 12), (13, 12), (14, 12), (13, 15)].map(|(column, row)| terrain_data.get_height(column, row)), [2.0, 2.0, 0.0, 0.0]);
		assert!(terrain_data.raise_heights(&TerrainBrush::new(-20.0, 0.0, 4.0)).is_none());
		assert!(terrain_data.raise_heights(&TerrainBrush::new(1.0, 0.0, 0.0)).is_none());
		assert_eq!(terrain_data.raise_heights(&create_brush(0.0, 32.0, 2.5, 0.0, 0.5)), Some(TerrainRegion { column: 0, row: 30, column_count: 3, row_count: 3 }));
		let mut soft = create_square(33, 4);
		soft.raise_heights(&create_brush(16.0, 16.0, 8.0, 1.0, 1.0));
		assert_eq!(soft.get_height(20, 16), 0.5);
		soft.level_heights(&create_brush(16.0, 16.0, 3.0, 1.0, 0.0), 7.0);
		assert_eq!(soft.get_height(17, 17), 7.0);
		let mut flattened = create_square(33, 4);
		flattened.set_height(16, 16, 9.0);
		flattened.flatten_heights(&create_brush(16.0, 16.0, 1.5, 1.0, 0.0));
		assert_eq!(flattened.get_height(15, 15), 1.0);
		flattened.set_height(16, 16, 10.0);
		flattened.smooth_heights(&create_brush(16.0, 16.0, 0.5, 1.0, 0.0));
		assert_eq!(flattened.get_height(16, 16), 2.0);
		let mut noisy = create_square(33, 4);
		noisy.add_height_noise(&create_brush(16.0, 16.0, 40.0, 5.0, 0.0), 8.0, 3);
		let heights = noisy.get_heights();
		assert!(heights.iter().any(|height| *height > 0.5) && heights.iter().any(|height| *height < -0.5) && heights.iter().all(|height| height.abs() <= 5.0));
		assert!(noisy.add_height_noise(&TerrainBrush::new(16.0, 16.0, 4.0), 0.0, 0).is_none());
		let saved_heights = noisy.read_heights(region);
		let before = noisy.clone();
		noisy.raise_heights(&brush);
		assert_ne!(noisy, before);
		assert_eq!(noisy.write_heights(region, &saved_heights), Some(region));
		assert_eq!(noisy, before);
		assert!(noisy.write_heights(TerrainRegion { column: 30, row: 0, column_count: 9, row_count: 1 }, &saved_heights).is_none());
		assert_eq!(TerrainData::unite_regions(Some(region), None), Some(region));
	}

	#[test]
	fn layer_weights_always_add_up() {
		let mut terrain_data = create_square(33, 6);
		let region = terrain_data.paint_layer(&create_brush(16.0, 16.0, 6.0, 0.5, 0.0), 5).unwrap();
		assert_eq!(region, TerrainRegion { column: 10, row: 10, column_count: 12, row_count: 12 });
		assert_eq!((terrain_data.get_layer_weight(5, 16, 16), terrain_data.get_layer_weight(0, 16, 16)), (128, 127));
		let saved_weights = terrain_data.read_weights(region);
		for index in 0..60 {
			terrain_data.paint_layer(&create_brush(14.0 + f64::from(index % 5), 16.0, 5.0, 0.05 + f64::from(index % 7) * 0.1, 0.5), index as usize % 6);
		}
		assert!(is_weight_total_kept(&terrain_data));
		terrain_data.write_weights(region, &saved_weights);
		assert_eq!(terrain_data.get_layer_weight(5, 16, 16), 128);
		for _ in 0..200 {
			terrain_data.paint_layer(&create_brush(16.0, 16.0, 5.0, 0.05, 0.0), 2);
		}
		assert_eq!((terrain_data.get_layer_weight(2, 16, 16), terrain_data.read_dominant_layer(16.0, 16.0)), (255, 2));
		assert!(terrain_data.paint_layer(&TerrainBrush::new(16.0, 16.0, 5.0), 6).is_none());
		assert!(terrain_data.set_layer_count(2) && is_weight_total_kept(&terrain_data));
		assert_eq!(terrain_data.get_layer_weight(0, 16, 16), 255);
		// 가운데 레이어 빼기. (뒤의 레이어가 당겨지고, 뺀 레이어만 덮던 자리는 레이어 0 이 덮는다)
		let mut layered = create_square(33, 3);
		layered.paint_layer(&create_brush(8.0, 8.0, 4.0, 1.0, 0.5), 1);
		layered.paint_layer(&create_brush(24.0, 24.0, 4.0, 1.0, 0.5), 2);
		assert!(layered.remove_layer(1) && layered.get_layer_count() == 2 && is_weight_total_kept(&layered));
		assert_eq!([(8.0, 8.0), (24.0, 24.0), (16.0, 8.0)].map(|(x, z)| layered.read_dominant_layer(x, z)), [0, 1, 0]);
		assert!(!layered.remove_layer(2) && layered.remove_layer(0) && !layered.remove_layer(0) && is_weight_total_kept(&layered));
		assert!(terrain_data.set_layer_count(16) && terrain_data.get_weights().len() == 32 * 32 * 16 && !terrain_data.set_layer_count(17));
		let mut blended = create_square(3, 2);
		blended.paint_layer(&create_brush(0.5, 0.5, 0.1, 1.0, 0.0), 1);
		assert_eq!((blended.read_layer_weight(1, 1.0, 0.5), blended.read_layer_weight(1, 0.0, 0.0)), (0.5, 1.0));
	}

	//==============================================================================
	/// 두 엔진 공통의 바이트. (tests/assets/terraindata.bin 은 원본이 낸 tests/graphics3d/testdata/terraindata.bin 과 같은 파일)
	//==============================================================================
	#[test]
	fn holes_open_the_ground() {
		let mut terrain_data = create_fixture_terrain();
		let plain_bytes = terrain_data.write_bytes();
		assert!(!terrain_data.has_holes() && terrain_data.get_holes().is_none() && !terrain_data.is_hole(3, 3));
		let brush = TerrainBrush::new(20.0, 12.0, 3.0);
		assert_eq!(terrain_data.paint_holes(&brush, true), Some(TerrainRegion { column: 14, row: 12, column_count: 4, row_count: 8 }));
		assert_eq!([terrain_data.is_hole(16, 16), terrain_data.is_hole(14, 12), terrain_data.is_hole_at(20.0, 12.0), terrain_data.is_hole_at(5.0, 5.0), terrain_data.is_hole_at(-1.0, 5.0)], [true, false, true, false, false]);
		assert!(terrain_data.paint_holes(&brush, true).is_none());
		assert_eq!(terrain_data.paint_holes(&TerrainBrush::new(1.0, 1.0, 0.01), true), Some(TerrainRegion { column: 0, row: 1, column_count: 1, row_count: 1 }));
		assert!(terrain_data.paint_holes(&TerrainBrush::new(90.0, 12.0, 3.0), true).is_none() && terrain_data.paint_holes(&TerrainBrush::new(f64::NAN, 12.0, 3.0), true).is_none() && terrain_data.set_hole(32, 0, true).is_none());
		let bytes = terrain_data.write_bytes();
		assert_eq!((bytes.len(), bytes[20]), (plain_bytes.len() + 128, 1));
		// 원본 시험과 같은 FNV-1a 값.
		assert_eq!(hash_bytes(&bytes), 0x19700003);
		assert_eq!(TerrainData::create_from_bytes(&bytes).unwrap(), terrain_data);
		assert!(TerrainData::create_from_bytes(&bytes[..bytes.len() - 1]).is_none());
		for (source, flags) in [(&plain_bytes, 1), (&bytes, 2)] {
			let mut broken = source.clone();
			broken[20] = flags;
			assert!(TerrainData::create_from_bytes(&broken).is_none());
		}
		// 광선은 구멍을 지나간다.
		let down = Vector3::create(0.0, -1.0, 0.0);
		assert!(terrain_data.raycast(Vector3::create(20.0, 50.0, 12.0), down, f64::INFINITY).is_none() && terrain_data.raycast(Vector3::create(30.0, 50.0, 12.0), down, f64::INFINITY).is_some());
		let mut square = create_square(33, 1);
		let origin = Vector3::create(4.0, 2.0, 16.5);
		let slanted = Vector3::create(1.0, -0.5, 0.0);
		assert!((square.raycast(origin, slanted, f64::INFINITY).unwrap().position.x - 8.0).abs() < 1e-9);
		square.paint_holes(&TerrainBrush::new(8.0, 16.5, 2.0), true);
		assert!(square.raycast(origin, slanted, f64::INFINITY).is_none());
		assert!((square.raycast_including_holes(origin, slanted, f64::INFINITY).unwrap().position.x - 8.0).abs() < 1e-9);
		assert!(square.raycast(Vector3::create(8.0, 50.0, 16.5), down, f64::INFINITY).is_none() && square.raycast_including_holes(Vector3::create(8.0, 50.0, 16.5), down, f64::INFINITY).is_some());
		// 되돌리기.
		let wide_brush = TerrainBrush::new(20.0, 12.0, 6.0);
		let region = terrain_data.read_brush_hole_region(&wide_brush).unwrap();
		let saved = terrain_data.read_holes(region);
		terrain_data.paint_holes(&wide_brush, true);
		terrain_data.write_holes(region, &saved);
		assert!(terrain_data.write_bytes() == bytes);
		terrain_data.paint_holes(&wide_brush, false);
		terrain_data.set_hole(0, 1, false);
		assert!(!terrain_data.has_holes() && terrain_data.get_holes().is_none() && terrain_data.write_bytes() == plain_bytes);
	}

	#[test]
	fn resizing_keeps_the_shape() {
		let mut terrain_data = create_fixture_terrain();
		terrain_data.paint_holes(&TerrainBrush::new(20.0, 12.0, 3.0), true);
		assert_eq!(terrain_data.create_resized(&TerrainResizeOptions::default()).unwrap(), terrain_data);
		let fine = terrain_data.create_resized(&TerrainResizeOptions { resolution: Some(65), ..TerrainResizeOptions::default() }).unwrap();
		assert_eq!((fine.get_resolution(), fine.get_weight_resolution(), fine.get_width(), fine.get_depth()), (65, 64, 40.0, 24.0));
		for index in 0..400 {
			let (x, z) = (f64::from(index) * 7.31 % 40.0, f64::from(index) * 3.17 % 24.0);
			assert!((fine.read_height(x, z) - terrain_data.read_height(x, z)).abs() < 1e-5 && fine.is_hole_at(x, z) == terrain_data.is_hole_at(x, z), "{x} {z}");
		}
		assert!(is_weight_total_kept(&fine));
		let wide = terrain_data.create_resized(&TerrainResizeOptions { resolution: Some(65), width: Some(80.0), depth: Some(48.0), is_stretched: false, ..TerrainResizeOptions::default() }).unwrap();
		assert_eq!((wide.read_height(12.5, 9.0), wide.is_hole_at(20.0, 12.0), wide.is_hole_at(60.0, 36.0)), (terrain_data.read_height(12.5, 9.0), true, false));
		assert_eq!(wide.read_height(70.0, 9.0), terrain_data.read_height(40.0, 9.0));
		let stretched = terrain_data.create_resized(&TerrainResizeOptions { width: Some(80.0), depth: Some(48.0), height_scale: 2.0, height_offset: -3.0, ..TerrainResizeOptions::default() }).unwrap();
		assert!((stretched.read_height(25.0, 18.0) - (terrain_data.read_height(12.5, 9.0) * 2.0 - 3.0)).abs() < 1e-5 && stretched.is_hole_at(40.0, 24.0));
		let small = terrain_data.create_resized(&TerrainResizeOptions { resolution: Some(17), width: Some(20.0), depth: Some(12.0), weight_resolution: Some(24), is_stretched: false, ..TerrainResizeOptions::default() }).unwrap();
		assert!(is_weight_total_kept(&small));
		// 원본 시험과 같은 FNV-1a 값.
		assert_eq!([&fine, &wide, &stretched, &small].map(|data| hash_bytes(&data.write_bytes())), [0x8134ac78, 0x30ab2d52, 0xea2a8055, 0x89d6189b]);
		for options in [
			TerrainResizeOptions { resolution: Some(100), ..TerrainResizeOptions::default() },
			TerrainResizeOptions { width: Some(0.0), ..TerrainResizeOptions::default() },
			TerrainResizeOptions { depth: Some(f64::INFINITY), ..TerrainResizeOptions::default() },
			TerrainResizeOptions { height_scale: f64::NAN, ..TerrainResizeOptions::default() },
			TerrainResizeOptions { height_offset: f64::INFINITY, ..TerrainResizeOptions::default() },
			TerrainResizeOptions { height_scale: 1e39, ..TerrainResizeOptions::default() },
			TerrainResizeOptions { weight_resolution: Some(0), ..TerrainResizeOptions::default() },
		] {
			assert!(terrain_data.create_resized(&options).is_none(), "{options:?}");
		}
		let heights = terrain_data.get_heights().iter().map(|height| f64::from(*height));
		assert_eq!(terrain_data.read_height_range(), (heights.clone().fold(f64::INFINITY, f64::min), heights.fold(f64::NEG_INFINITY, f64::max)));
	}

	//==============================================================================
	/// 바이트의 FNV-1a 값. (원본 시험의 hashBytes)
	//==============================================================================
	fn hash_bytes(bytes: &[u8]) -> u32 {
		bytes.iter().fold(0x811c9dc5, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x01000193))
	}

	#[test]
	fn bytes_match_the_original_engine() {
		let fixture_bytes: &[u8] = include_bytes!("../../tests/assets/terraindata.bin");
		let terrain_data = create_fixture_terrain();
		assert!(is_weight_total_kept(&terrain_data));
		let bytes = terrain_data.write_bytes();
		assert_eq!(bytes.len(), 40 + 33 * 33 * 4 + 32 * 32 * 8);
		assert!(bytes == fixture_bytes);
		let loaded = TerrainData::create_from_bytes(fixture_bytes).unwrap();
		assert_eq!(loaded, terrain_data);
		assert_eq!((loaded.get_depth(), loaded.get_layer_count()), (24.0, 5));
		// 레이어를 뺀 바이트도 원본과 같다. (원본 시험과 같은 FNV-1a 값)
		let mut removed = loaded.clone();
		assert!(removed.remove_layer(1));
		assert_eq!(hash_bytes(&removed.write_bytes()), 0x8fc6dcd6);
		let mut broken = bytes.clone();
		broken[4] = 2;
		assert!(TerrainData::create_from_bytes(&broken).is_none());
		assert!(TerrainData::create_from_bytes(&bytes[..bytes.len() - 1]).is_none());
		let mut not_finite = bytes.clone();
		not_finite[40..44].copy_from_slice(&f32::NAN.to_le_bytes());
		assert!(TerrainData::create_from_bytes(&not_finite).is_none());
		broken[4] = 1;
		broken[0] = 0;
		assert!(TerrainData::create_from_bytes(&broken).is_none());
	}

	//==============================================================================
	/// f32 로 담지 못하는 높이는 받지 않는지. (받으면 무한이 되어 저장한 파일을 다시 읽지 못한다)
	//==============================================================================
	#[test]
	fn heights_beyond_f32_are_refused() {
		let mut terrain_data = create_square(33, 1);
		let region = TerrainRegion { column: 0, row: 0, column_count: 2, row_count: 1 };
		let small_options = TerrainDataOptions { resolution: 5, ..TerrainDataOptions::default() };
		for height in [1e39, -1e39, f64::INFINITY, f64::NAN] {
			assert_eq!(terrain_data.set_height(3, 3, height), None);
			assert_eq!(terrain_data.write_heights(region, &[1.0, height as f32]), None);
			assert_eq!(terrain_data.level_heights(&TerrainBrush::new(8.0, 8.0, 4.0), height), None);
			assert!(TerrainData::create_from_height_samples(&[0.0f32, 1.0, 2.0, 3.0], 2, 2, 1.0, 0.0, height, &small_options).is_none());
		}
		assert_eq!(terrain_data.get_height(0, 0), 0.0, "쓰지 않은 네모");
		assert!(TerrainData::create_from_height_samples(&[0.0f32, 1.0, 2.0, f32::NAN], 2, 2, 1.0, 0.0, 1.0, &small_options).is_none());
		assert!(TerrainData::create_from_height_samples(&[0.0f32, 1.0, 2.0, 3.0], 2, 2, 1.0, 0.0, 3e38, &small_options).is_none());
		terrain_data.raise_heights(&create_brush(16.0, 16.0, 6.0, 1e39, 0.5));
		terrain_data.add_height_noise(&create_brush(16.0, 16.0, 6.0, 1e300, 0.5), 3.0, 1);
		assert!(terrain_data.set_height(3, 3, 3e38).is_some());
		terrain_data.raise_heights(&create_brush(3.0, 3.0, 2.0, 3e38, 0.5));
		assert!(TerrainData::create_from_bytes(&terrain_data.write_bytes()).is_some());
	}
}
