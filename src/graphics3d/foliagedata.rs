//==============================================================================
//! 뿌리기 자료. (vanilla.js graphics3d/foliagedata.js 의 FoliageData, 나무, 풀, 바위의 종류와 심은 것들, 유니티 TerrainData 의 Tree 와 Detail, 언리얼 Foliage 자리)
//! - 좌표는 놓일 면의 기준이다. 지형에 심으면 TerrainData 와 같은 지형 기준 좌표(미터)다. 그리기는 Foliage3D 가 맡고, 옮긴 지형이면 Foliage3D::set_position 을 지형과 같게 준다.
//! - 종류(FoliageType): 이름, 단계(source 는 모델이나 메시를 가리키는 글로 엔진은 풀이하지 않는다, end_distance 는 그 단계를 그리는 끝 거리), 뿌릴 때의 값, 그리는 거리의 값이다.
//! - 심은 것(FoliageInstance): 번호(id)와 자리, 돌림, 너비 배율, 높이 배율, 틴트. 번호는 이 자료 안에서 늘어나기만 하고 되돌려도 그대로다. 파일에는 담지 않는다. (읽으면 1 부터 다시 매긴다)
//! - 편집: 붓(FoliageBrush)으로 뿌리고(scatter) 지우고(erase), 하나씩 놓고(place_instance, add_instance) 고치고(update_instance) 뺀다(remove_instances).
//!   면은 부르는 쪽이 준다. TerrainData 를 그대로 주거나, (x, z) 를 받아 Option<FoliageSurfacePoint> 를 돌려주는 함수, 또는 FoliageSurface 를 구현한 것을 준다.
//! - 되돌리기: 편집 함수는 모두 바뀐 것(FoliageChange)을 돌려준다. (바뀐 것이 없으면 None) revert_change 로 되돌리고 apply_change 로 다시 한다. 붓질 하나로 모을 때는 FoliageData::unite_changes.
//! - 지형의 높이를 고친 뒤에는 snap_to_surface 로 그 네모 안의 것을 땅에 다시 붙인다. (네모는 FoliageData::read_terrain_area)
//! - 파일: write_bytes 와 create_from_bytes. 두 엔진이 같은 꼴을 읽고 쓴다. 모두 리틀 엔디언이다.
//!   0 "VFOL", 4 판 번호(u32, 1 이나 2, 밀도 배율을 받는 종류가 있을 때만 2), 8 칸 크기(f64), 16 종류 수(u32), 20 비움(u32, 0). 그 뒤 종류마다
//!   이름(u32 바이트 수와 UTF-8), 단계 수(u32), 단계마다 source(u32 바이트 수와 UTF-8)와 endDistance(f64), 수 칸 18 개(f64, fadeRatio, shadowDistance, density, minimumSpacing, minimumScale, maximumScale, heightVariation, minimumYaw, maximumYaw, surfaceAlign, minimumSlope, maximumSlope, minimumHeight, maximumHeight, layerIndex, minimumLayerWeight, verticalOffset, windInfluence),
//!   minimumTint 와 maximumTint(f64 x 6), 판 2 면 밀도 배율을 받는지(u32, 0 이나 1), 심은 수(u32), 심은 것마다 36 바이트(f32 x 8 자리 셋, 너비 배율, 돌림 x, y, z, 높이 배율, u8 x 4 틴트).
//! - 뿌리기의 셈은 정수와 사칙과 제곱근만 써서, 씨앗이 같으면 두 엔진이 같은 자리에 심는다.
//! - 원본과 다른 것: 종류, 붓, 심은 것, 놓기 값, 네모, 바뀐 것이 구조체이고, 원본의 null 과 레이어 번호 -1 은 None 이다. update_instance 는 심은 것의 값을 통째로 받는다. (get_instance 로 얻어 고칠 칸만 바꾼다)
//==============================================================================
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::terraindata::{TerrainData, TerrainRegion};

/// 자료 하나가 가질 수 있는 종류 수.
pub const FOLIAGE_MAXIMUM_TYPES: usize = 256;
/// 종류 하나가 가질 수 있는 단계 수.
pub const FOLIAGE_MAXIMUM_LEVELS: usize = 8;
/// 심은 것 하나의 수 개수. ([x, y, z, 너비 배율, qx, qy, qz, 높이 배율, 틴트 r, g, b, a])
pub(crate) const FOLIAGE_VALUE_COUNT: usize = 12;
/// 자리의 절댓값 한계. (미터)
const COORDINATE_LIMIT: f64 = 1000000.0;
/// 배율의 한계.
const SCALE_LIMIT: f64 = 1000.0;
/// 가장 작은 높이 배율. (f32 로 담은 값을 다시 읽을 때도 같은 자리에서 가르게 f32 로 맞춘 값)
const MINIMUM_HEIGHT_SCALE: f64 = 0.00005f32 as f64;
/// 칸 한 변의 한계. (미터)
const CELL_SIZE_LIMIT: f64 = 4096.0;
/// 칸 번호를 수 하나로 잇는 값. (번호의 절댓값은 COORDINATE_LIMIT 을 넘지 않는다)
const CELL_INDEX_OFFSET: i64 = 1048576;
const CELL_INDEX_STRIDE: i64 = 2097152;
/// 붓질 한 번에 심어 보는 수의 한계.
const SCATTER_LIMIT: f64 = 1048576.0;
/// 간격에 걸린 자리를 다시 고르는 횟수.
const SCATTER_RETRY_COUNT: usize = 8;
/// 원 안의 자리를 고르는 횟수. (네모에서 골라 원 밖이면 버린다)
const DISK_RETRY_COUNT: usize = 16;
/// 간격을 볼 격자 한 변의 가장 많은 칸 수.
const SPACING_GRID_LIMIT: usize = 256;
/// 바이트 꼴의 머리말. (VFOL)
const BYTES_MAGIC: [u8; 4] = *b"VFOL";
/// 읽을 줄 아는 바이트 꼴의 가장 높은 판 번호.
const BYTES_VERSION: u32 = 2;
/// 바이트 꼴의 머리 길이.
const BYTES_HEADER_LENGTH: usize = 24;
/// 심은 것 하나의 바이트 수.
const BYTES_INSTANCE_LENGTH: usize = 36;
/// 종류의 수 칸 수. (파일에 담는 차례는 read_numbers)
const TYPE_NUMBER_COUNT: usize = 18;
/// 종류의 수 칸마다 (가장 작은 값, 가장 큰 값). (read_numbers 의 차례)
const TYPE_NUMBER_RANGES: [(f64, f64); TYPE_NUMBER_COUNT] = [
	(0.0, 1.0),
	(0.0, COORDINATE_LIMIT),
	(0.0, 10000.0),
	(0.0, 10000.0),
	(0.001, SCALE_LIMIT),
	(0.001, SCALE_LIMIT),
	(0.0, 0.9),
	(-100.0, 100.0),
	(-100.0, 100.0),
	(0.0, 1.0),
	(0.0, std::f64::consts::PI),
	(0.0, std::f64::consts::PI),
	(-COORDINATE_LIMIT, COORDINATE_LIMIT),
	(-COORDINATE_LIMIT, COORDINATE_LIMIT),
	(-1.0, 255.0),
	(0.0, 1.0),
	(-10000.0, 10000.0),
	(0.0, 100.0),
];
/// 난수의 자리. (심는 것 하나가 쓰는 난수의 번호)
const RANDOM_YAW: u32 = 1;
const RANDOM_SCALE: u32 = 2;
const RANDOM_HEIGHT: u32 = 3;
const RANDOM_TINT: u32 = 4;
const RANDOM_MASK: u32 = 5;
const RANDOM_DENSITY: u32 = 6;
const RANDOM_POSITION: u32 = 16;
/// 자료의 고유 번호. (그리는 쪽이 다른 자료가 넘어온 것을 안다)
static NEXT_IDENTITY: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 난수. (씨앗과 번호 둘로 정해지는 0 이상 1 미만, 두 엔진이 같은 값, 32 비트 정수 셈만 쓴다)
//==============================================================================
pub(crate) fn read_random(seed: u32, index: u32, counter: u32) -> f64 {
	let mut hash = seed.wrapping_mul(0x9E3779B1) ^ index.wrapping_mul(0x27D4EB2D) ^ counter.wrapping_mul(0x165667B1);
	hash = (hash ^ (hash >> 15)).wrapping_mul(0x85EBCA6B);
	hash = (hash ^ (hash >> 13)).wrapping_mul(0xC2B2AE35);
	hash = (hash ^ (hash >> 16)).wrapping_mul(0x9E3779B1);
	f64::from(hash ^ (hash >> 15)) / 4294967296.0
}

//==============================================================================
/// 심은 것이 밀도 배율에 남는 몫. (배율이 이보다 크면 그린다, 심은 자리의 가로 두 수로 정해져 저장했다 읽어도 두 엔진에서 같다)
//==============================================================================
pub(crate) fn read_density_threshold(values: &[f32]) -> f64 {
	read_random(values[0].to_bits(), values[2].to_bits(), RANDOM_DENSITY)
}

//==============================================================================
/// 사인과 코사인. (두 엔진과 모든 브라우저가 같은 값을 내게 사칙만 쓴다)
//==============================================================================
pub(crate) fn read_sine_cosine(angle: f64) -> (f64, f64) {
	let quarter = (angle / std::f64::consts::FRAC_PI_2 + 0.5).floor();
	let rest = angle - quarter * std::f64::consts::FRAC_PI_2;
	let square = rest * rest;
	let sine = rest * (1.0 + square * (-1.0 / 6.0 + square * (1.0 / 120.0 + square * (-1.0 / 5040.0 + square * (1.0 / 362880.0 + square * (-1.0 / 39916800.0 + square / 6227020800.0))))));
	let cosine = 1.0 + square * (-1.0 / 2.0 + square * (1.0 / 24.0 + square * (-1.0 / 720.0 + square * (1.0 / 40320.0 + square * (-1.0 / 3628800.0 + square / 479001600.0)))));
	let turn = quarter - (quarter / 4.0).floor() * 4.0;
	if turn == 0.0 {
		return (sine, cosine);
	}
	if turn == 1.0 {
		return (cosine, -sine);
	}
	if turn == 2.0 {
		return (-sine, -cosine);
	}
	(-cosine, sine)
}

//==============================================================================
/// 0 과 1 사이의 색을 8 비트 눈금에 맞추기.
//==============================================================================
fn read_tint_byte(value: f64) -> u8 {
	(value.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

//==============================================================================
/// 위쪽을 준 쪽으로 눕히는 사원수. (+y 를 up 으로, up 은 길이 1, [x, y, z, w])
//==============================================================================
fn create_up_rotation(up: [f64; 3]) -> [f64; 4] {
	let w = 1.0 + up[1];
	if !(w > 1e-9) {
		return [1.0, 0.0, 0.0, 0.0];
	}
	let length = (up[2] * up[2] + up[0] * up[0] + w * w).sqrt();
	[up[2] / length, 0.0, -up[0] / length, w / length]
}

//==============================================================================
/// 사원수 곱. (second 를 먼저, first 를 나중에 돌린다, [x, y, z, w])
//==============================================================================
fn multiply_rotations(first: [f64; 4], second: [f64; 4]) -> [f64; 4] {
	[
		first[3] * second[0] + first[0] * second[3] + first[1] * second[2] - first[2] * second[1],
		first[3] * second[1] - first[0] * second[2] + first[1] * second[3] + first[2] * second[0],
		first[3] * second[2] + first[0] * second[1] - first[1] * second[0] + first[2] * second[3],
		first[3] * second[3] - first[0] * second[0] - first[1] * second[1] - first[2] * second[2],
	]
}

//==============================================================================
/// 면의 노멀에 정한 몫만큼 눕히는 사원수. ([x, y, z, w])
//==============================================================================
fn create_surface_rotation(normal: [f64; 3], amount: f64) -> [f64; 4] {
	let x = normal[0] * amount;
	let y = 1.0 + (normal[1] - 1.0) * amount;
	let z = normal[2] * amount;
	let length = (x * x + y * y + z * z).sqrt();
	if !(length > 1e-9) {
		return [0.0, 0.0, 0.0, 1.0];
	}
	create_up_rotation([x / length, y / length, z / length])
}

//==============================================================================
/// 담은 돌림에서 사원수 되살리기. (w 는 늘 0 이상, [x, y, z, w])
//==============================================================================
pub(crate) fn read_foliage_rotation(values: &[f32]) -> [f64; 4] {
	let (x, y, z) = (f64::from(values[4]), f64::from(values[5]), f64::from(values[6]));
	[x, y, z, (1.0 - x * x - y * y - z * z).max(0.0).sqrt()]
}

//==============================================================================
/// 자리, 돌림, 배율, 틴트를 담는 꼴로 맞추기. (f32 로 담고, 돌림은 w 가 0 이상이게, 못 쓰는 값이면 None)
//==============================================================================
fn create_values(position: [f64; 3], rotation: [f64; 4], width_scale: f64, height_scale: f64, tint: [f64; 4]) -> Option<[f32; FOLIAGE_VALUE_COUNT]> {
	if !position.iter().all(|value| value.abs() <= COORDINATE_LIMIT) || !rotation.iter().chain(&tint).all(|value| value.is_finite()) {
		return None;
	}
	if !(width_scale >= 0.001 && width_scale <= SCALE_LIMIT && height_scale >= MINIMUM_HEIGHT_SCALE && height_scale <= SCALE_LIMIT * 2.0) {
		return None;
	}
	let length = (rotation[0] * rotation[0] + rotation[1] * rotation[1] + rotation[2] * rotation[2] + rotation[3] * rotation[3]).sqrt();
	if !(length > 0.0) || !length.is_finite() {
		return None;
	}
	let scale = if rotation[3] < 0.0 { -1.0 / length } else { 1.0 / length };
	let tint = tint.map(|value| (f64::from(read_tint_byte(value)) / 255.0) as f32);
	Some([
		position[0] as f32,
		position[1] as f32,
		position[2] as f32,
		width_scale as f32,
		(rotation[0] * scale) as f32,
		(rotation[1] * scale) as f32,
		(rotation[2] * scale) as f32,
		height_scale as f32,
		tint[0],
		tint[1],
		tint[2],
		tint[3],
	])
}

//==============================================================================
/// 종류의 그리기 단계 하나.
///
/// # 예제
/// 가까운 모델과 먼 모델
/// ```rust
/// use vanilla::{FoliageLevel, FoliageType};
///
/// let mut pine = FoliageType::new("Pine");
/// pine.levels = vec![FoliageLevel::new("pine_near.glb", 30.0), FoliageLevel::new("pine_far.glb", 120.0)];
/// assert_eq!(pine.levels[1].end_distance, 120.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageLevel {
	/// 모델이나 메시를 가리키는 글. (엔진은 풀이하지 않는다)
	pub source: String,
	/// 이 단계를 그리는 끝 거리. (미터, 단계마다 커지기만 한다)
	pub end_distance: f64,
}

impl FoliageLevel {
	//==============================================================================
	/// 단계 만들기.
	///
	/// # 인자
	/// - `source`: 모델이나 메시를 가리키는 글.
	/// - `end_distance`: 끝 거리. (미터)
	///
	/// # 돌려줌
	/// 단계.
	//==============================================================================
	pub fn new(source: &str, end_distance: f64) -> Self {
		Self { source: source.to_string(), end_distance }
	}
}

//==============================================================================
/// 뿌리기의 종류. (원본 FoliageData.addType 의 settings)
///
/// # 예제
/// 비탈에는 나지 않는 풀
/// ```rust
/// use vanilla::{FoliageData, FoliageLevel, FoliageType};
///
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// let mut grass = FoliageType::new("Grass");
/// grass.levels = vec![FoliageLevel::new("", 40.0)];
/// grass.density = 4.0;
/// grass.maximum_slope = 0.6;
/// grass.surface_align = 1.0;
/// grass.wind_influence = 1.0;
/// assert_eq!(foliage_data.add_type(&grass), Some(0));
/// grass.density = -1.0;
/// assert_eq!(foliage_data.add_type(&grass), None);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageType {
	/// 이름.
	pub name: String,
	/// 단계. (1 ~ 8, 끝 거리는 커지기만 한다, 기본은 100 미터 한 단계)
	pub levels: Vec<FoliageLevel>,
	/// 끝 거리 앞에서 흩어지며 바뀌는 몫. (0 ~ 1, 기본 0.1)
	pub fade_ratio: f64,
	/// 그림자를 그리는 거리. (미터, 0 이면 없음, 기본 50)
	pub shadow_distance: f64,
	/// 제곱미터마다 심는 수. (기본 0.1)
	pub density: f64,
	/// 같은 종류끼리의 최소 간격. (미터, 기본 0)
	pub minimum_spacing: f64,
	/// 가장 작은 배율. (기본 1)
	pub minimum_scale: f64,
	/// 가장 큰 배율. (기본 1)
	pub maximum_scale: f64,
	/// 높이만 더 바뀌는 몫. (0 ~ 0.9, 기본 0)
	pub height_variation: f64,
	/// 가장 작은 돌림. (라디안, 기본 0)
	pub minimum_yaw: f64,
	/// 가장 큰 돌림. (라디안, 기본 한 바퀴)
	pub maximum_yaw: f64,
	/// 면의 기울기에 눕는 몫. (0 ~ 1, 기본 0)
	pub surface_align: f64,
	/// 심을 수 있는 가장 작은 기울기. (라디안, 기본 0)
	pub minimum_slope: f64,
	/// 심을 수 있는 가장 큰 기울기. (라디안, 기본 파이)
	pub maximum_slope: f64,
	/// 심을 수 있는 가장 낮은 높이. (미터)
	pub minimum_height: f64,
	/// 심을 수 있는 가장 높은 높이. (미터)
	pub maximum_height: f64,
	/// 심을 지형 레이어. (0 ~ 255, None 이면 가리지 않음)
	pub layer_index: Option<usize>,
	/// 심을 수 있는 레이어의 가장 작은 무게. (기본 0.5)
	pub minimum_layer_weight: f64,
	/// 땅에서 띄우는 높이. (미터, 기본 0)
	pub vertical_offset: f64,
	/// 바람을 받는 몫. (기본 0, 0 이면 바람의 셈이 셰이더에서 빠진다)
	pub wind_influence: f64,
	/// 심을 때 고르는 틴트의 한쪽 끝. (기본 흰색)
	pub minimum_tint: [f64; 3],
	/// 심을 때 고르는 틴트의 다른 쪽 끝. (기본 흰색)
	pub maximum_tint: [f64; 3],
	/// 엔진 전역 밀도 배율(Engine::set_foliage_density_scale)을 받을지. (기본 false, 풀과 꽃처럼 솎아도 되는 것만 켠다)
	pub is_density_scaled: bool,
}

impl Default for FoliageType {
	//==============================================================================
	/// 기본값. (이름 없는, 100 미터 한 단계)
	//==============================================================================
	fn default() -> Self {
		Self {
			name: String::new(),
			levels: vec![FoliageLevel::new("", 100.0)],
			fade_ratio: 0.1,
			shadow_distance: 50.0,
			density: 0.1,
			minimum_spacing: 0.0,
			minimum_scale: 1.0,
			maximum_scale: 1.0,
			height_variation: 0.0,
			minimum_yaw: 0.0,
			maximum_yaw: std::f64::consts::TAU,
			surface_align: 0.0,
			minimum_slope: 0.0,
			maximum_slope: std::f64::consts::PI,
			minimum_height: -COORDINATE_LIMIT,
			maximum_height: COORDINATE_LIMIT,
			layer_index: None,
			minimum_layer_weight: 0.5,
			vertical_offset: 0.0,
			wind_influence: 0.0,
			minimum_tint: [1.0; 3],
			maximum_tint: [1.0; 3],
			is_density_scaled: false,
		}
	}
}

impl FoliageType {
	//==============================================================================
	/// 종류 만들기. (이름만 정하고 나머지는 기본값)
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn new(name: &str) -> Self {
		Self { name: name.to_string(), ..Self::default() }
	}

	//==============================================================================
	/// 수 칸들. (파일에 담는 차례)
	//==============================================================================
	fn read_numbers(&self) -> [f64; TYPE_NUMBER_COUNT] {
		[
			self.fade_ratio,
			self.shadow_distance,
			self.density,
			self.minimum_spacing,
			self.minimum_scale,
			self.maximum_scale,
			self.height_variation,
			self.minimum_yaw,
			self.maximum_yaw,
			self.surface_align,
			self.minimum_slope,
			self.maximum_slope,
			self.minimum_height,
			self.maximum_height,
			self.layer_index.map_or(-1.0, |layer_index| layer_index as f64),
			self.minimum_layer_weight,
			self.vertical_offset,
			self.wind_influence,
		]
	}

	//==============================================================================
	/// 수 칸들로 채우기. (read_numbers 의 차례, 레이어 번호가 정수가 아니면 None)
	//==============================================================================
	fn with_numbers(self, numbers: [f64; TYPE_NUMBER_COUNT]) -> Option<Self> {
		if numbers[14].fract() != 0.0 || !(-1.0..=255.0).contains(&numbers[14]) {
			return None;
		}
		Some(Self {
			fade_ratio: numbers[0],
			shadow_distance: numbers[1],
			density: numbers[2],
			minimum_spacing: numbers[3],
			minimum_scale: numbers[4],
			maximum_scale: numbers[5],
			height_variation: numbers[6],
			minimum_yaw: numbers[7],
			maximum_yaw: numbers[8],
			surface_align: numbers[9],
			minimum_slope: numbers[10],
			maximum_slope: numbers[11],
			minimum_height: numbers[12],
			maximum_height: numbers[13],
			layer_index: if numbers[14] < 0.0 { None } else { Some(numbers[14] as usize) },
			minimum_layer_weight: numbers[15],
			vertical_offset: numbers[16],
			wind_influence: numbers[17],
			..self
		})
	}

	//==============================================================================
	/// 쓸 수 있는 값인지.
	//==============================================================================
	fn is_valid(&self) -> bool {
		if self.levels.is_empty() || self.levels.len() > FOLIAGE_MAXIMUM_LEVELS {
			return false;
		}
		let mut start_distance = 0.0;
		for level in &self.levels {
			if !(level.end_distance > start_distance) || !(level.end_distance <= COORDINATE_LIMIT) {
				return false;
			}
			start_distance = level.end_distance;
		}
		if !self.read_numbers().iter().zip(&TYPE_NUMBER_RANGES).all(|(value, range)| *value >= range.0 && *value <= range.1) {
			return false;
		}
		if self.minimum_scale > self.maximum_scale || self.minimum_yaw > self.maximum_yaw || self.minimum_slope > self.maximum_slope || self.minimum_height > self.maximum_height {
			return false;
		}
		self.minimum_tint.iter().chain(&self.maximum_tint).all(|value| (0.0..=1.0).contains(value))
	}
}

//==============================================================================
/// 뿌리기 붓. (원 모양, 원본 scatter 와 erase 의 brush)
///
/// # 예제
/// 가장자리로 갈수록 드문 붓
/// ```rust
/// use vanilla::FoliageBrush;
///
/// let mut brush = FoliageBrush::new(10.0, 12.0, 4.0);
/// brush.falloff = 1.0;
/// brush.seed = 7;
/// assert_eq!(brush.strength, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageBrush {
	/// 가운데 x. (미터)
	pub x: f64,
	/// 가운데 z. (미터)
	pub z: f64,
	/// 반지름. (미터, 0 보다 커야 한다)
	pub radius: f64,
	/// 세기. (뿌리기는 density 에 곱하는 몫, 지우기는 지우는 몫, 0 ~ 1, 기본 1)
	pub strength: f64,
	/// 가장자리로 갈수록 드물게. (0 ~ 1, 기본 0)
	pub falloff: f64,
	/// 씨앗. (같으면 같은 자리, 기본 0)
	pub seed: u32,
}

impl Default for FoliageBrush {
	//==============================================================================
	/// 기본값. (원점, 반지름 1, 세기 1, 풀림 없음)
	//==============================================================================
	fn default() -> Self {
		Self { x: 0.0, z: 0.0, radius: 1.0, strength: 1.0, falloff: 0.0, seed: 0 }
	}
}

impl FoliageBrush {
	//==============================================================================
	/// 붓 만들기. (세기 1, 풀림 없음)
	///
	/// # 인자
	/// - `x`: 가운데 x. (미터)
	/// - `z`: 가운데 z. (미터)
	/// - `radius`: 반지름. (미터)
	///
	/// # 돌려줌
	/// 붓.
	//==============================================================================
	pub fn new(x: f64, z: f64, radius: f64) -> Self {
		Self { x, z, radius, ..Self::default() }
	}

	//==============================================================================
	/// 값을 범위로 자른 붓. (쓸 수 없는 붓이면 None)
	//==============================================================================
	fn read_valid(&self) -> Option<Self> {
		if ![self.x, self.z, self.radius, self.strength, self.falloff].iter().all(|value| value.is_finite()) || !(self.radius > 0.0) || self.radius > COORDINATE_LIMIT {
			return None;
		}
		Some(Self { strength: self.strength.clamp(0.0, 1.0), falloff: self.falloff.clamp(0.0, 1.0), ..*self })
	}

	//==============================================================================
	/// 가장자리 풀림. (안쪽은 1, 반지름에서 0, 그 사이는 부드러운 곡선, TerrainData 의 붓과 같다)
	//==============================================================================
	fn read_mask(&self, distance: f64) -> f64 {
		if distance >= self.radius {
			return 0.0;
		}
		let inner_radius = self.radius * (1.0 - self.falloff);
		if distance <= inner_radius {
			return 1.0;
		}
		let amount = (self.radius - distance) / (self.radius - inner_radius);
		amount * amount * (3.0 - 2.0 * amount)
	}
}

//==============================================================================
/// 면 위의 한 자리. (FoliageSurface 가 돌려준다)
///
/// # 예제
/// 둥근 언덕의 면
/// ```rust
/// use vanilla::{FoliageBrush, FoliageData, FoliageSurfacePoint, FoliageType, Vector3};
///
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// let mut bush = FoliageType::new("Bush");
/// bush.density = 2.0;
/// foliage_data.add_type(&bush);
/// let dome = |x: f64, z: f64| Some(FoliageSurfacePoint::new(5.0 - (x * x + z * z) * 0.01, Vector3::create(x * 0.02, 1.0, z * 0.02)));
/// foliage_data.scatter(0, &FoliageBrush::new(0.0, 0.0, 10.0), &dome);
/// assert!(foliage_data.get_instance_count(Some(0)) > 100);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageSurfacePoint {
	/// 높이. (미터)
	pub height: f64,
	/// 노멀. (길이는 1 이 아니어도 된다)
	pub normal: Vector3,
	/// 물은 레이어의 무게. (0 ~ 1, 레이어가 없는 면은 1)
	pub layer_weight: f64,
}

impl FoliageSurfacePoint {
	//==============================================================================
	/// 레이어가 없는 면의 자리.
	///
	/// # 인자
	/// - `height`: 높이. (미터)
	/// - `normal`: 노멀.
	///
	/// # 돌려줌
	/// 자리. (레이어 무게 1)
	//==============================================================================
	pub fn new(height: f64, normal: Vector3) -> Self {
		Self { height, normal, layer_weight: 1.0 }
	}
}

//==============================================================================
/// 심을 면. (TerrainData 와 (x, z) 를 받는 함수가 구현한다)
///
/// # 예제
/// 레이어를 가진 면을 직접 구현하기
/// ```rust
/// use vanilla::{FoliageSurface, FoliageSurfacePoint, Vector3};
///
/// struct Beach;
///
/// impl FoliageSurface for Beach {
/// 	fn read_surface(&self, x: f64, _z: f64, layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
/// 		let mut point = FoliageSurfacePoint::new(0.0, Vector3::create(0.0, 1.0, 0.0));
/// 		point.layer_weight = if layer_index == Some(1) && x < 0.0 { 1.0 } else { 0.0 };
/// 		Some(point)
/// 	}
/// }
///
/// assert_eq!(Beach.read_surface(-1.0, 0.0, Some(1)).unwrap().layer_weight, 1.0);
/// ```
//==============================================================================
pub trait FoliageSurface {
	//==============================================================================
	/// 면의 한 자리 읽기.
	///
	/// # 인자
	/// - `x`: 자리.
	/// - `z`: 자리.
	/// - `layer_index`: 무게를 물을 레이어. (None 이면 묻지 않음)
	///
	/// # 돌려줌
	/// 면의 자리. (면이 없으면 None)
	//==============================================================================
	fn read_surface(&self, x: f64, z: f64, layer_index: Option<usize>) -> Option<FoliageSurfacePoint>;
}

impl FoliageSurface for TerrainData {
	//==============================================================================
	/// 지형의 한 자리. (지형 밖이거나 뚫린 칸이면 None)
	//==============================================================================
	fn read_surface(&self, x: f64, z: f64, layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
		if !self.contains(x, z) || self.is_hole_at(x, z) {
			return None;
		}
		let layer_weight = layer_index.map_or(1.0, |layer_index| self.read_layer_weight(layer_index, x, z));
		Some(FoliageSurfacePoint { height: self.read_height(x, z), normal: self.read_normal(x, z), layer_weight })
	}
}

impl<F: Fn(f64, f64) -> Option<FoliageSurfacePoint>> FoliageSurface for F {
	//==============================================================================
	/// 함수가 돌려주는 자리.
	//==============================================================================
	fn read_surface(&self, x: f64, z: f64, _layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
		self(x, z)
	}
}

//==============================================================================
/// 면 한 자리 읽기. (면이 없거나 유한한 수가 아니면 None)
//==============================================================================
fn read_surface_point(surface: &dyn FoliageSurface, x: f64, z: f64, layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
	let point = surface.read_surface(x, z, layer_index)?;
	let is_valid = point.height.abs() <= COORDINATE_LIMIT && point.normal.x.is_finite() && point.normal.y.is_finite() && point.normal.z.is_finite();
	if is_valid { Some(point) } else { None }
}

//==============================================================================
/// 면의 한 자리가 종류의 기울기, 높이, 레이어의 조건에 맞는지.
//==============================================================================
fn is_surface_allowed(settings: &FoliageType, point: &FoliageSurfacePoint) -> bool {
	let normal = point.normal;
	let normal_length = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
	if !(normal_length > 0.0) {
		return false;
	}
	// 기울기는 코사인으로 견준다. (아주 조금의 셈 차이로 평지가 걸리지 않게 여유를 둔다)
	let cosine = normal.y / normal_length;
	let is_slope_allowed = cosine <= read_sine_cosine(settings.minimum_slope).1 + 1e-9 && cosine >= read_sine_cosine(settings.maximum_slope).1 - 1e-9;
	let is_layer_allowed = settings.layer_index.is_none() || point.layer_weight >= settings.minimum_layer_weight;
	is_slope_allowed && is_layer_allowed && point.height >= settings.minimum_height && point.height <= settings.maximum_height
}

//==============================================================================
/// 모양에 덮였는지 볼 심은 것 하나.
//==============================================================================
struct CoverCandidate {
	/// 번호.
	id: u32,
	/// 심은 자리.
	position: [f64; 3],
	/// 볼 높이 안에 면이 있는지.
	is_covered: bool,
	/// 위로 지나는 면의 앞면 수에서 뒷면 수를 뺀 것. (닫힌 모양의 속이면 위와 아래가 모두 0 이 아니다)
	winding_above: i32,
	/// 아래로 지나는 면의 앞면 수에서 뒷면 수를 뺀 것.
	winding_below: i32,
}

//==============================================================================
/// 세모 하나가 덮는 것 표시하기. (candidate_list 는 x 의 차례)
//==============================================================================
fn cover_candidates(candidate_list: &mut [CoverCandidate], triangle: &[f64; 9], cover: &FoliageCover) {
	let corners: [[f64; 3]; 3] = std::array::from_fn(|corner| std::array::from_fn(|axis| triangle[corner * 3 + axis]));
	let read_minimum = |axis: usize| corners[0][axis].min(corners[1][axis]).min(corners[2][axis]) - cover.margin;
	let read_maximum = |axis: usize| corners[0][axis].max(corners[1][axis]).max(corners[2][axis]) + cover.margin;
	let (minimum_x, maximum_x, minimum_z, maximum_z) = (read_minimum(0), read_maximum(0), read_minimum(2), read_maximum(2));
	let [first, second, third] = corners;
	let determinant = (second[0] - first[0]) * (third[2] - first[2]) - (third[0] - first[0]) * (second[2] - first[2]);
	let start = candidate_list.partition_point(|candidate| candidate.position[0] < minimum_x);
	for candidate in candidate_list[start..].iter_mut().take_while(|candidate| candidate.position[0] <= maximum_x) {
		let [x, y, z] = candidate.position;
		if candidate.is_covered || z < minimum_z || z > maximum_z {
			continue;
		}
		let mut lowest = f64::INFINITY;
		let mut highest = f64::NEG_INFINITY;
		let mut is_crossed = false;
		for corner_index in 0..3 {
			// 맞닿은 세모가 같은 모서리를 같은 셈으로 보게 z 가 작은 꼭짓점부터 잇는다.
			let corner = corners[corner_index];
			let next_corner = corners[(corner_index + 1) % 3];
			let (from, to) = if corner[2] <= next_corner[2] { (corner, next_corner) } else { (next_corner, corner) };
			if (from[2] > z) != (to[2] > z) && x < from[0] + (to[0] - from[0]) * (z - from[2]) / (to[2] - from[2]) {
				is_crossed = !is_crossed;
			}
			// 위에서 보아 margin 안에 드는 모서리의 가장 가까운 점.
			let edge_x = to[0] - from[0];
			let edge_z = to[2] - from[2];
			let length_squared = edge_x * edge_x + edge_z * edge_z;
			let amount = if length_squared > 0.0 { (((x - from[0]) * edge_x + (z - from[2]) * edge_z) / length_squared).clamp(0.0, 1.0) } else { 0.0 };
			let delta_x = from[0] + edge_x * amount - x;
			let delta_z = from[2] + edge_z * amount - z;
			if delta_x * delta_x + delta_z * delta_z <= cover.margin * cover.margin {
				let height = from[1] + (to[1] - from[1]) * amount;
				let other_height = if length_squared > 0.0 { height } else { to[1] }; // 곧게 선 모서리는 두 끝을 다 본다.
				lowest = lowest.min(height).min(other_height);
				highest = highest.max(height).max(other_height);
			}
		}
		if is_crossed && determinant != 0.0 {
			let second_amount = ((x - first[0]) * (third[2] - first[2]) - (third[0] - first[0]) * (z - first[2])) / determinant;
			let third_amount = ((second[0] - first[0]) * (z - first[2]) - (x - first[0]) * (second[2] - first[2])) / determinant;
			let height = first[1] + (second[1] - first[1]) * second_amount + (third[1] - first[1]) * third_amount;
			let winding = if determinant > 0.0 { 1 } else { -1 };
			if height > y {
				candidate.winding_above += winding;
			}
			else {
				candidate.winding_below += winding;
			}
			lowest = lowest.min(height);
			highest = highest.max(height);
		}
		candidate.is_covered = lowest <= y + cover.height_above && highest >= y - cover.depth_below;
	}
}

//==============================================================================
/// 심은 것 하나.
///
/// # 예제
/// 골라서 옮기기
/// ```rust
/// use vanilla::{FoliageData, FoliageInstance, FoliageType, Vector3};
///
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// foliage_data.add_type(&FoliageType::new("Rock"));
/// foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(1.0, 0.0, 1.0)));
/// let id = foliage_data.find_nearest_instance(0.0, 0.0, 5.0, None).unwrap();
/// let mut instance = foliage_data.get_instance(id).unwrap();
/// instance.position.x = 3.0;
/// foliage_data.update_instance(id, &instance);
/// assert_eq!(foliage_data.get_instance(id).unwrap().position.x, 3.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageInstance {
	/// 번호. (놓기 전에는 0)
	pub id: u32,
	/// 종류 번호.
	pub type_index: usize,
	/// 자리.
	pub position: Vector3,
	/// 돌림.
	pub rotation: Quaternion,
	/// 너비 배율. (x 와 z)
	pub width_scale: f64,
	/// 높이 배율. (y)
	pub height_scale: f64,
	/// 틴트. (r, g, b, a, 8 비트 눈금에 맞춰진다)
	pub tint: [f64; 4],
}

impl FoliageInstance {
	//==============================================================================
	/// 심을 것 만들기. (돌림 없음, 배율 1, 흰 틴트)
	///
	/// # 인자
	/// - `position`: 자리.
	///
	/// # 돌려줌
	/// 심을 것.
	//==============================================================================
	pub fn new(position: Vector3) -> Self {
		Self { id: 0, type_index: 0, position, rotation: Quaternion { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, width_scale: 1.0, height_scale: 1.0, tint: [1.0; 4] }
	}

	//==============================================================================
	/// 담는 꼴의 값. (못 쓰는 값이면 None)
	//==============================================================================
	fn create_values(&self) -> Option<[f32; FOLIAGE_VALUE_COUNT]> {
		create_values([self.position.x, self.position.y, self.position.z], [self.rotation.x, self.rotation.y, self.rotation.z, self.rotation.w], self.width_scale, self.height_scale, self.tint)
	}
}

//==============================================================================
/// 면 위에 하나 놓을 때의 값. (원본 placeInstance 의 options)
///
/// # 예제
/// 크기만 정하고 나머지는 씨앗으로
/// ```rust
/// use vanilla::{FoliageData, FoliagePlacement, FoliageType, TerrainData, TerrainDataOptions};
///
/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// foliage_data.add_type(&FoliageType::new("Rock"));
/// let mut placement = FoliagePlacement::default();
/// placement.seed = 5;
/// placement.scale = Some(2.0);
/// let change = foliage_data.place_instance(0, 20.0, 30.0, &terrain_data, &placement).unwrap();
/// assert_eq!(foliage_data.get_instance(change.added.ids[0]).unwrap().width_scale, 2.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FoliagePlacement {
	/// 크기, 돌림, 틴트를 고르는 씨앗. (기본 0)
	pub seed: u32,
	/// 돌림. (라디안, None 이면 종류의 범위에서 고른다)
	pub yaw: Option<f64>,
	/// 배율. (None 이면 종류의 범위에서 고른다)
	pub scale: Option<f64>,
	/// 틴트. (None 이면 종류의 두 틴트 사이에서 고른다)
	pub tint: Option<[f64; 3]>,
}

//==============================================================================
/// 땅에 다시 붙일 네모. (원본 snapToSurface 의 area)
///
/// # 예제
/// 언덕을 올린 뒤 그 위의 것을 다시 땅에
/// ```rust
/// use vanilla::{FoliageBrush, FoliageData, FoliageType, TerrainBrush, TerrainData, TerrainDataOptions};
///
/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// foliage_data.add_type(&FoliageType::new("Bush"));
/// foliage_data.scatter(0, &FoliageBrush::new(64.0, 64.0, 40.0), &terrain_data);
/// let region = terrain_data.raise_heights(&TerrainBrush::new(64.0, 64.0, 20.0)).unwrap();
/// let area = FoliageData::read_terrain_area(&terrain_data, &region);
/// let change = foliage_data.snap_to_surface(&terrain_data, Some(&area), None).unwrap();
/// assert!(!change.added.ids.is_empty());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FoliageArea {
	/// 첫 x. (미터)
	pub x: f64,
	/// 첫 z. (미터)
	pub z: f64,
	/// x 쪽 크기. (미터)
	pub width: f64,
	/// z 쪽 크기. (미터)
	pub depth: f64,
}

//==============================================================================
/// 모양의 아래와 속을 보는 값. (원본 findInstancesUnderTriangles 의 options)
///
/// # 예제
/// 둘레를 30 센티미터 넓혀 보기
/// ```rust
/// let mut cover = vanilla::FoliageCover::default();
/// cover.margin = 0.3;
/// assert_eq!(cover.height_above, 2.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoliageCover {
	/// 심은 자리에서 위로 볼 높이. (미터, 0 이상, 기본 2, 끝없이 보려면 f64::INFINITY)
	pub height_above: f64,
	/// 심은 자리에서 아래로 볼 깊이. (미터, 0 이상, 기본 0.05)
	pub depth_below: f64,
	/// 모양의 둘레를 넓힐 폭. (미터, 0 이상, 기본 0)
	pub margin: f64,
}

impl Default for FoliageCover {
	fn default() -> Self {
		Self { height_above: 2.0, depth_below: 0.05, margin: 0.0 }
	}
}

//==============================================================================
/// 심은 것 목록. (FoliageChange 의 뺀 것과 더한 것)
///
/// # 예제
/// 뿌린 것의 번호 읽기
/// ```rust
/// use vanilla::{FoliageData, FoliageEntries, FoliageInstance, FoliageType, Vector3};
///
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// foliage_data.add_type(&FoliageType::new("Rock"));
/// let change = foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(1.0, 0.0, 1.0))).unwrap();
/// let added: &FoliageEntries = &change.added;
/// assert_eq!((added.ids.as_slice(), added.type_indexes.as_slice()), (&[1][..], &[0][..]));
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FoliageEntries {
	/// 종류 번호들.
	pub type_indexes: Vec<usize>,
	/// 번호들.
	pub ids: Vec<u32>,
	/// 값들. (하나마다 열둘, x, y, z, 너비 배율, 돌림 x, y, z, 높이 배율, 틴트 r, g, b, a)
	pub values: Vec<f32>,
}

impl FoliageEntries {
	//==============================================================================
	/// 하나 더하기.
	//==============================================================================
	fn push(&mut self, type_index: usize, id: u32, values: &[f32]) {
		self.type_indexes.push(type_index);
		self.ids.push(id);
		self.values.extend_from_slice(values);
	}

	//==============================================================================
	/// 하나의 값.
	//==============================================================================
	fn read_values(&self, index: usize) -> &[f32] {
		&self.values[index * FOLIAGE_VALUE_COUNT..(index + 1) * FOLIAGE_VALUE_COUNT]
	}

	//==============================================================================
	/// 세 목록의 길이가 맞고 번호가 겹치지 않는지.
	//==============================================================================
	fn is_consistent(&self) -> bool {
		self.type_indexes.len() == self.ids.len() && self.values.len() == self.ids.len() * FOLIAGE_VALUE_COUNT && self.ids.iter().collect::<HashSet<_>>().len() == self.ids.len()
	}
}

//==============================================================================
/// 편집이 바꾼 것. (되돌리기의 재료)
///
/// # 예제
/// 되돌리고 다시 하기
/// ```rust
/// use vanilla::{FoliageChange, FoliageData, FoliageInstance, FoliageType, Vector3};
///
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// foliage_data.add_type(&FoliageType::new("Rock"));
/// let change: FoliageChange = foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(1.0, 0.0, 1.0))).unwrap();
/// assert!(foliage_data.revert_change(&change));
/// assert_eq!(foliage_data.get_instance_count(None), 0);
/// assert!(foliage_data.apply_change(&change));
/// assert_eq!(foliage_data.get_instance_count(None), 1);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FoliageChange {
	/// 뺀 것. (고친 것은 고치기 전의 값으로 여기에도 든다)
	pub removed: FoliageEntries,
	/// 더한 것. (고친 것은 고친 뒤의 값으로 여기에도 든다)
	pub added: FoliageEntries,
}

//==============================================================================
/// 심은 것을 담은 칸 하나. (Foliage3D 가 읽는다)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct FoliageCell {
	/// 번호들. (작은 것부터)
	pub(crate) ids: Vec<u32>,
	/// 값들. (하나마다 FOLIAGE_VALUE_COUNT)
	pub(crate) values: Vec<f32>,
	/// 마지막으로 바뀐 때의 차례 번호.
	pub(crate) generation: u64,
	/// 자리의 가장 작은 값.
	pub(crate) minimum: [f64; 3],
	/// 자리의 가장 큰 값.
	pub(crate) maximum: [f64; 3],
	/// 가장 큰 배율.
	pub(crate) maximum_scale: f64,
}

impl FoliageCell {
	//==============================================================================
	/// 하나의 값.
	//==============================================================================
	pub(crate) fn read_values(&self, index: usize) -> &[f32] {
		&self.values[index * FOLIAGE_VALUE_COUNT..(index + 1) * FOLIAGE_VALUE_COUNT]
	}

	//==============================================================================
	/// 뺄 것을 빼고 더할 것을 번호의 차례로 끼워 다시 짓기.
	//==============================================================================
	fn rebuild(&mut self, removed_ids: &HashSet<u32>, added: &FoliageEntries, mut added_indexes: Vec<usize>, generation: u64) {
		added_indexes.sort_unstable_by_key(|index| added.ids[*index]);
		let mut ids = Vec::with_capacity(self.ids.len() + added_indexes.len());
		let mut values = Vec::with_capacity(ids.capacity() * FOLIAGE_VALUE_COUNT);
		let mut added_cursor = 0;
		for index in 0..=self.ids.len() {
			let previous_id = self.ids.get(index).copied();
			if previous_id.is_some_and(|id| removed_ids.contains(&id)) {
				continue;
			}
			while added_cursor < added_indexes.len() && previous_id.is_none_or(|id| added.ids[added_indexes[added_cursor]] < id) {
				ids.push(added.ids[added_indexes[added_cursor]]);
				values.extend_from_slice(added.read_values(added_indexes[added_cursor]));
				added_cursor += 1;
			}
			if let Some(id) = previous_id {
				ids.push(id);
				values.extend_from_slice(self.read_values(index));
			}
		}
		self.ids = ids;
		self.values = values;
		self.generation = generation;
		self.minimum = [f64::INFINITY; 3];
		self.maximum = [f64::NEG_INFINITY; 3];
		self.maximum_scale = 0.0;
		for entry in self.values.chunks_exact(FOLIAGE_VALUE_COUNT) {
			for axis in 0..3 {
				self.minimum[axis] = self.minimum[axis].min(f64::from(entry[axis]));
				self.maximum[axis] = self.maximum[axis].max(f64::from(entry[axis]));
			}
			self.maximum_scale = self.maximum_scale.max(f64::from(entry[3])).max(f64::from(entry[7]));
		}
	}
}

//==============================================================================
/// 종류 하나와 그 칸들. (칸은 열쇠의 차례)
//==============================================================================
#[derive(Clone, Debug)]
struct FoliageTypeStore {
	settings: FoliageType,
	cells: BTreeMap<i64, FoliageCell>,
	count: usize,
}

//==============================================================================
/// 간격을 보는 격자. (한 붓질 동안만 쓴다, 점을 칸에 이어 담아 가까운 것만 견준다)
//==============================================================================
struct SpacingGrid {
	origin_x: f64,
	origin_z: f64,
	size: f64,
	count: usize,
	spacing: f64,
	heads: Vec<usize>,
	/// (다음 점, x, z)
	points: Vec<(usize, f64, f64)>,
}

impl SpacingGrid {
	//==============================================================================
	/// 붓과 간격을 덮는 빈 격자.
	//==============================================================================
	fn new(brush: &FoliageBrush, spacing: f64) -> Self {
		let span = brush.radius * 2.0 + spacing * 2.0;
		let size = spacing.max(span / SPACING_GRID_LIMIT as f64);
		let count = ((span / size).floor() as usize + 1).min(SPACING_GRID_LIMIT + 1);
		Self { origin_x: brush.x - brush.radius - spacing, origin_z: brush.z - brush.radius - spacing, size, count, spacing, heads: vec![usize::MAX; count * count], points: Vec::new() }
	}

	//==============================================================================
	/// 칸 번호. (범위 밖은 끝 칸)
	//==============================================================================
	fn read_index(&self, value: f64, origin: f64) -> usize {
		((value - origin) / self.size).floor().clamp(0.0, (self.count - 1) as f64) as usize
	}

	//==============================================================================
	/// 점 담기.
	//==============================================================================
	fn add(&mut self, x: f64, z: f64) {
		let head = self.read_index(z, self.origin_z) * self.count + self.read_index(x, self.origin_x);
		self.points.push((self.heads[head], x, z));
		self.heads[head] = self.points.len() - 1;
	}

	//==============================================================================
	/// 간격 안에 담은 점이 있는지.
	//==============================================================================
	fn has_near(&self, x: f64, z: f64) -> bool {
		let column = self.read_index(x, self.origin_x);
		let row = self.read_index(z, self.origin_z);
		let limit = self.spacing * self.spacing;
		for cell_row in row.saturating_sub(1)..=(row + 1).min(self.count - 1) {
			for cell_column in column.saturating_sub(1)..=(column + 1).min(self.count - 1) {
				let mut index = self.heads[cell_row * self.count + cell_column];
				while index != usize::MAX {
					let (next, point_x, point_z) = self.points[index];
					let delta_x = point_x - x;
					let delta_z = point_z - z;
					if delta_x * delta_x + delta_z * delta_z < limit {
						return true;
					}
					index = next;
				}
			}
		}
		false
	}
}

//==============================================================================
/// 바이트를 차례로 읽는 자리. (모자라면 None)
//==============================================================================
struct ByteCursor<'a> {
	bytes: &'a [u8],
	offset: usize,
	version: u32,
}

impl<'a> ByteCursor<'a> {
	//==============================================================================
	/// 정한 수만큼 읽고 나아가기.
	//==============================================================================
	fn read(&mut self, length: usize) -> Option<&'a [u8]> {
		let end = self.offset.checked_add(length)?;
		let bytes = self.bytes.get(self.offset..end)?;
		self.offset = end;
		Some(bytes)
	}

	//==============================================================================
	/// u32 하나.
	//==============================================================================
	fn read_u32(&mut self) -> Option<u32> {
		self.read(4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
	}

	//==============================================================================
	/// f64 하나.
	//==============================================================================
	fn read_f64(&mut self) -> Option<f64> {
		let low = self.read_u32()?;
		let high = self.read_u32()?;
		Some(f64::from_bits(u64::from(low) | u64::from(high) << 32))
	}

	//==============================================================================
	/// 글 하나. (UTF-8 이 아니면 None)
	//==============================================================================
	fn read_text(&mut self) -> Option<String> {
		let length = self.read_u32()? as usize;
		std::str::from_utf8(self.read(length)?).ok().map(str::to_string)
	}

	//==============================================================================
	/// 종류 하나의 값. (값의 범위는 add_type 이 본다)
	//==============================================================================
	fn read_type(&mut self) -> Option<FoliageType> {
		let mut settings = FoliageType::new(&self.read_text()?);
		let level_count = self.read_u32()? as usize;
		if level_count < 1 || level_count > FOLIAGE_MAXIMUM_LEVELS {
			return None;
		}
		settings.levels.clear();
		for _ in 0..level_count {
			let source = self.read_text()?;
			settings.levels.push(FoliageLevel { source, end_distance: self.read_f64()? });
		}
		let mut numbers = [0.0; TYPE_NUMBER_COUNT];
		for number in &mut numbers {
			*number = self.read_f64()?;
		}
		for component in 0..6 {
			let value = self.read_f64()?;
			if component < 3 {
				settings.minimum_tint[component] = value;
			}
			else {
				settings.maximum_tint[component - 3] = value;
			}
		}
		if self.version >= 2 {
			settings.is_density_scaled = match self.read_u32()? {
				0 => {
					false
				}
				1 => {
					true
				}
				_ => {
					return None;
				}
			};
		}
		settings.with_numbers(numbers)
	}
}

//==============================================================================
/// 뿌리기 자료. (모듈 머리말)
///
/// # 예제
/// 지형에 나무를 뿌리고 저장하기
/// ```rust
/// use vanilla::{FoliageBrush, FoliageData, FoliageLevel, FoliageType, TerrainData, TerrainDataOptions};
///
/// let terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
/// let mut foliage_data = FoliageData::create(32.0).unwrap();
/// let mut pine = FoliageType::new("Pine");
/// pine.levels = vec![FoliageLevel::new("pine.glb", 120.0)];
/// pine.density = 0.02;
/// pine.minimum_spacing = 3.0;
/// let pine_index = foliage_data.add_type(&pine).unwrap();
/// let mut brush = FoliageBrush::new(64.0, 64.0, 40.0);
/// brush.seed = 7;
/// let change = foliage_data.scatter(pine_index, &brush, &terrain_data).unwrap();
/// assert_eq!(change.added.ids.len(), foliage_data.get_instance_count(None));
/// let loaded = FoliageData::create_from_bytes(&foliage_data.write_bytes()).unwrap();
/// assert_eq!(loaded.get_type(0).unwrap().name, "Pine");
/// assert_eq!(loaded.get_instance_count(None), foliage_data.get_instance_count(None));
/// ```
//==============================================================================
#[derive(Debug)]
pub struct FoliageData {
	identity: u64,
	cell_size: f64,
	types: Vec<FoliageTypeStore>,
	/// 번호마다 든 (종류 번호, 칸 열쇠).
	cell_table: HashMap<u32, (usize, i64)>,
	next_id: u32,
	/// 바뀔 때마다 오른다.
	generation: u64,
	/// 칸을 지을 때마다 오른다. (칸의 generation, 종류가 달라도 겹치지 않아 종류의 번호가 밀려도 그리는 쪽이 다른 칸으로 안다)
	cell_serial: u64,
}

impl Clone for FoliageData {
	//==============================================================================
	/// 베끼기. (고유 번호는 새로 받아 그리는 쪽이 다른 자료로 안다)
	//==============================================================================
	fn clone(&self) -> Self {
		Self { identity: NEXT_IDENTITY.fetch_add(1, Ordering::Relaxed), cell_size: self.cell_size, types: self.types.clone(), cell_table: self.cell_table.clone(), next_id: self.next_id, generation: self.generation, cell_serial: self.cell_serial }
	}
}

impl FoliageData {
	//==============================================================================
	/// 만들기. (빈 자료)
	///
	/// # 인자
	/// - `cell_size`: 화면 밖과 거리로 거르는 칸 한 변의 크기. (미터, 1 ~ 4096, 보통 32, 촘촘한 풀이면 16)
	///
	/// # 돌려줌
	/// 새 자료. (값이 맞지 않으면 None)
	///
	/// # 예제
	/// 촘촘한 풀을 위한 작은 칸
	/// ```rust
	/// use vanilla::FoliageData;
	///
	/// assert_eq!(FoliageData::create(16.0).unwrap().get_cell_size(), 16.0);
	/// assert!(FoliageData::create(0.0).is_none());
	/// ```
	//==============================================================================
	pub fn create(cell_size: f64) -> Option<Self> {
		if !(1.0..=CELL_SIZE_LIMIT).contains(&cell_size) {
			return None;
		}
		Some(Self { identity: NEXT_IDENTITY.fetch_add(1, Ordering::Relaxed), cell_size, types: Vec::new(), cell_table: HashMap::new(), next_id: 1, generation: 1, cell_serial: 0 })
	}

	//==============================================================================
	/// 바이트에서 만들기. (write_bytes 의 꼴, 모듈 머리말)
	///
	/// # 인자
	/// - `bytes`: write_bytes 가 낸 바이트.
	///
	/// # 돌려줌
	/// 새 자료. (꼴이 다르거나 모르는 판이거나 길이나 값이 맞지 않으면 None)
	///
	/// # 예제
	/// 저장하고 다시 읽기
	/// ```rust
	/// use vanilla::{FoliageData, FoliageInstance, FoliageType, Vector3};
	///
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// foliage_data.add_type(&FoliageType::new("Rock"));
	/// foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(1.0, 2.0, 3.0)));
	/// let loaded = FoliageData::create_from_bytes(&foliage_data.write_bytes()).unwrap();
	/// assert_eq!(loaded.get_instance(1).unwrap().position.y, 2.0);
	/// assert!(FoliageData::create_from_bytes(&[0; 4]).is_none());
	/// ```
	//==============================================================================
	pub fn create_from_bytes(bytes: &[u8]) -> Option<Self> {
		if bytes.len() < BYTES_HEADER_LENGTH || bytes[..4] != BYTES_MAGIC {
			return None;
		}
		let mut cursor = ByteCursor { bytes, offset: 4, version: 0 };
		cursor.version = cursor.read_u32()?;
		if !(1..=BYTES_VERSION).contains(&cursor.version) {
			return None;
		}
		let mut foliage_data = Self::create(cursor.read_f64()?)?;
		let type_count = cursor.read_u32()? as usize;
		cursor.read_u32()?;
		if type_count > FOLIAGE_MAXIMUM_TYPES {
			return None;
		}
		for _ in 0..type_count {
			let type_index = foliage_data.add_type(&cursor.read_type()?)?;
			foliage_data.read_instance_bytes(&mut cursor, type_index)?;
		}
		if cursor.offset != bytes.len() {
			return None;
		}
		Some(foliage_data)
	}

	//==============================================================================
	/// 바이트에서 한 종류의 심은 것들 읽기. (자리를 잡기 전에 길이부터 견준다)
	//==============================================================================
	fn read_instance_bytes(&mut self, cursor: &mut ByteCursor, type_index: usize) -> Option<()> {
		let count = cursor.read_u32()? as usize;
		let instance_bytes = cursor.read(count.checked_mul(BYTES_INSTANCE_LENGTH)?)?;
		let mut added = FoliageEntries::default();
		for entry in instance_bytes.chunks_exact(BYTES_INSTANCE_LENGTH) {
			let mut numbers = [0.0f32; 8];
			for (number, number_bytes) in numbers.iter_mut().zip(entry.chunks_exact(4)) {
				*number = f32::from_le_bytes([number_bytes[0], number_bytes[1], number_bytes[2], number_bytes[3]]);
			}
			let number = numbers.map(f64::from);
			if !number.iter().all(|value| value.is_finite()) || number[4] * number[4] + number[5] * number[5] + number[6] * number[6] > 1.0001 {
				return None;
			}
			let tint = [32, 33, 34, 35].map(|offset| f64::from(entry[offset]) / 255.0);
			let mut values = create_values([number[0], number[1], number[2]], [0.0, 0.0, 0.0, 1.0], number[3], number[7], tint)?;
			values[4..7].copy_from_slice(&numbers[4..7]);
			added.push(type_index, self.next_id, &values);
			self.next_id += 1;
		}
		self.apply_entries(&FoliageEntries::default(), &added);
		Some(())
	}

	//==============================================================================
	/// 바이트로 쓰기. (모듈 머리말의 꼴, 심은 것은 칸의 차례, 칸 안에서는 번호의 차례)
	///
	/// # 돌려줌
	/// 바이트. (create_from_bytes 로 읽는다)
	//==============================================================================
	pub fn write_bytes(&self) -> Vec<u8> {
		let mut bytes = Vec::with_capacity(BYTES_HEADER_LENGTH + self.types.len() * 256 + self.cell_table.len() * BYTES_INSTANCE_LENGTH);
		bytes.extend_from_slice(&BYTES_MAGIC);
		let version: u32 = if self.types.iter().any(|store| store.settings.is_density_scaled) { 2 } else { 1 }; // 쓰는 칸이 없으면 앞 판으로 적는다. (앞의 엔진도 읽는다)
		bytes.extend_from_slice(&version.to_le_bytes());
		bytes.extend_from_slice(&self.cell_size.to_le_bytes());
		bytes.extend_from_slice(&(self.types.len() as u32).to_le_bytes());
		bytes.extend_from_slice(&0u32.to_le_bytes());
		let write_text = |bytes: &mut Vec<u8>, text: &str| {
			bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
			bytes.extend_from_slice(text.as_bytes());
		};
		for store in &self.types {
			let settings = &store.settings;
			write_text(&mut bytes, &settings.name);
			bytes.extend_from_slice(&(settings.levels.len() as u32).to_le_bytes());
			for level in &settings.levels {
				write_text(&mut bytes, &level.source);
				bytes.extend_from_slice(&level.end_distance.to_le_bytes());
			}
			for number in settings.read_numbers().iter().chain(&settings.minimum_tint).chain(&settings.maximum_tint) {
				bytes.extend_from_slice(&number.to_le_bytes());
			}
			if version >= 2 {
				bytes.extend_from_slice(&u32::from(settings.is_density_scaled).to_le_bytes());
			}
			bytes.extend_from_slice(&(store.count as u32).to_le_bytes());
			for entry in store.cells.values().flat_map(|cell| cell.values.chunks_exact(FOLIAGE_VALUE_COUNT)) {
				for value in &entry[..8] {
					bytes.extend_from_slice(&value.to_le_bytes());
				}
				bytes.extend(entry[8..].iter().map(|value| read_tint_byte(f64::from(*value))));
			}
		}
		bytes
	}

	//==============================================================================
	/// 두 변화를 하나로 모으기. (붓질 하나가 여러 번 바꾼 것을 되돌리기 한 번으로)
	///
	/// # 인자
	/// - `first`: 먼저 바뀐 것.
	/// - `second`: 그다음 바뀐 것.
	///
	/// # 돌려줌
	/// 모은 것. (둘 다 None 이면 None)
	///
	/// # 예제
	/// 끌어서 칠한 것을 한 번에 되돌리기
	/// ```rust
	/// use vanilla::{FoliageBrush, FoliageData, FoliageSurfacePoint, FoliageType, Vector3};
	///
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// let mut bush = FoliageType::new("Bush");
	/// bush.density = 1.0;
	/// foliage_data.add_type(&bush);
	/// let ground = |_x: f64, _z: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::create(0.0, 1.0, 0.0)));
	/// let mut stroke = None;
	/// for step in 0..4 {
	/// 	let mut brush = FoliageBrush::new(f64::from(step) * 2.0, 0.0, 3.0);
	/// 	brush.seed = step;
	/// 	stroke = FoliageData::unite_changes(stroke, foliage_data.scatter(0, &brush, &ground));
	/// }
	/// assert!(foliage_data.revert_change(&stroke.unwrap()));
	/// assert_eq!(foliage_data.get_instance_count(None), 0);
	/// ```
	//==============================================================================
	pub fn unite_changes(first: Option<FoliageChange>, second: Option<FoliageChange>) -> Option<FoliageChange> {
		let (mut first, second) = match (first, second) {
			(Some(first), Some(second)) => (first, second),
			(first, second) => return first.or(second),
		};
		let first_added: HashSet<u32> = first.added.ids.iter().copied().collect();
		let second_removed: HashSet<u32> = second.removed.ids.iter().copied().collect();
		for (index, id) in second.removed.ids.iter().enumerate() {
			if !first_added.contains(id) {
				first.removed.push(second.removed.type_indexes[index], *id, second.removed.read_values(index));
			}
		}
		let mut added = FoliageEntries::default();
		for (index, id) in first.added.ids.iter().enumerate() {
			if !second_removed.contains(id) {
				added.push(first.added.type_indexes[index], *id, first.added.read_values(index));
			}
		}
		for (index, id) in second.added.ids.iter().enumerate() {
			added.push(second.added.type_indexes[index], *id, second.added.read_values(index));
		}
		Some(FoliageChange { removed: first.removed, added })
	}

	//==============================================================================
	/// 지형의 네모를 땅에 다시 붙일 네모로 바꾸기. (높이 편집이 돌려준 네모, 닿는 칸까지 한 점씩 넓힌다)
	///
	/// # 인자
	/// - `terrain_data`: 지형 자료.
	/// - `region`: 높이 격자의 네모.
	///
	/// # 돌려줌
	/// 지형 기준 네모. (미터)
	//==============================================================================
	pub fn read_terrain_area(terrain_data: &TerrainData, region: &TerrainRegion) -> FoliageArea {
		let cell_width = terrain_data.get_cell_width();
		let cell_depth = terrain_data.get_cell_depth();
		FoliageArea { x: (region.column as f64 - 2.0) * cell_width, z: (region.row as f64 - 2.0) * cell_depth, width: (region.column_count as f64 + 3.0) * cell_width, depth: (region.row_count as f64 + 3.0) * cell_depth }
	}

	//==============================================================================
	/// 칸 한 변의 크기 반환.
	///
	/// # 돌려줌
	/// 미터.
	//==============================================================================
	pub fn get_cell_size(&self) -> f64 {
		self.cell_size
	}

	//==============================================================================
	/// 자료의 고유 번호. (Foliage3D 가 다른 자료가 넘어온 것을 안다)
	//==============================================================================
	pub(crate) fn get_identity(&self) -> u64 {
		self.identity
	}

	//==============================================================================
	/// 바뀐 차례 번호 반환. (심은 것이나 종류가 바뀔 때마다 오른다)
	///
	/// # 돌려줌
	/// 차례 번호. (지난번과 같으면 바뀐 것이 없다)
	//==============================================================================
	pub fn get_generation(&self) -> u64 {
		self.generation
	}

	//==============================================================================
	/// 종류 더하기.
	///
	/// # 인자
	/// - `settings`: 종류의 값.
	///
	/// # 돌려줌
	/// 종류 번호. (값이 맞지 않거나 자리가 없으면 None)
	//==============================================================================
	pub fn add_type(&mut self, settings: &FoliageType) -> Option<usize> {
		let type_index = self.types.len();
		if self.insert_type(type_index, settings) { Some(type_index) } else { None }
	}

	//==============================================================================
	/// 종류를 정한 자리에 끼우기. (뒤의 종류 번호가 하나씩 밀린다, 뺀 종류를 되돌릴 때)
	///
	/// # 인자
	/// - `type_index`: 끼울 자리. (0 ~ 종류 수)
	/// - `settings`: 종류의 값.
	///
	/// # 돌려줌
	/// 끼웠는지.
	//==============================================================================
	pub fn insert_type(&mut self, type_index: usize, settings: &FoliageType) -> bool {
		if type_index > self.types.len() || self.types.len() >= FOLIAGE_MAXIMUM_TYPES || !settings.is_valid() {
			return false;
		}
		self.types.insert(type_index, FoliageTypeStore { settings: settings.clone(), cells: BTreeMap::new(), count: 0 });
		if type_index + 1 < self.types.len() {
			for location in self.cell_table.values_mut().filter(|location| location.0 >= type_index) {
				location.0 += 1;
			}
		}
		self.generation += 1;
		true
	}

	//==============================================================================
	/// 종류의 값 고치기. (심은 것은 그대로)
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	/// - `settings`: 새 값. (get_type 으로 얻어 고칠 칸만 바꾼다)
	///
	/// # 돌려줌
	/// 고쳤는지. (없는 종류거나 값이 맞지 않으면 그대로 두고 false)
	//==============================================================================
	pub fn set_type(&mut self, type_index: usize, settings: &FoliageType) -> bool {
		if type_index >= self.types.len() || !settings.is_valid() {
			return false;
		}
		self.types[type_index].settings = settings.clone();
		self.generation += 1;
		true
	}

	//==============================================================================
	/// 종류의 값 반환.
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	///
	/// # 돌려줌
	/// 종류의 값. (없는 종류면 None)
	//==============================================================================
	pub fn get_type(&self, type_index: usize) -> Option<&FoliageType> {
		self.types.get(type_index).map(|store| &store.settings)
	}

	//==============================================================================
	/// 종류 빼기. (심은 것도 함께, 뒤의 종류 번호가 하나씩 당겨진다)
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	///
	/// # 돌려줌
	/// 뺀 심은 것들. (없는 종류면 None)
	///
	/// # 예제
	/// 빼고 되돌리기
	/// ```rust
	/// use vanilla::{FoliageData, FoliageInstance, FoliageType, Vector3};
	///
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// foliage_data.add_type(&FoliageType::new("Rock"));
	/// foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(0.0, 0.0, 0.0)));
	/// let settings = foliage_data.get_type(0).unwrap().clone();
	/// let change = foliage_data.remove_type(0).unwrap();
	/// foliage_data.insert_type(0, &settings);
	/// foliage_data.revert_change(&change);
	/// assert_eq!(foliage_data.get_instance_count(Some(0)), 1);
	/// ```
	//==============================================================================
	pub fn remove_type(&mut self, type_index: usize) -> Option<FoliageChange> {
		if type_index >= self.types.len() {
			return None;
		}
		let mut change = FoliageChange::default();
		for cell in self.types[type_index].cells.values() {
			for (index, id) in cell.ids.iter().enumerate() {
				change.removed.push(type_index, *id, cell.read_values(index));
				self.cell_table.remove(id);
			}
		}
		self.types.remove(type_index);
		for location in self.cell_table.values_mut().filter(|location| location.0 > type_index) {
			location.0 -= 1;
		}
		self.generation += 1;
		Some(change)
	}

	//==============================================================================
	/// 종류 수 반환.
	///
	/// # 돌려줌
	/// 종류 수.
	//==============================================================================
	pub fn get_type_count(&self) -> usize {
		self.types.len()
	}

	//==============================================================================
	/// 심은 수 반환.
	///
	/// # 인자
	/// - `type_index`: 종류 번호. (None 이면 모두)
	///
	/// # 돌려줌
	/// 심은 수.
	//==============================================================================
	pub fn get_instance_count(&self, type_index: Option<usize>) -> usize {
		type_index.map_or(self.cell_table.len(), |type_index| self.types.get(type_index).map_or(0, |store| store.count))
	}

	//==============================================================================
	/// 한 종류의 칸들. (열쇠의 차례, Foliage3D 가 읽는다)
	//==============================================================================
	pub(crate) fn read_type_cells(&self, type_index: usize) -> &BTreeMap<i64, FoliageCell> {
		&self.types[type_index].cells
	}

	//==============================================================================
	/// 붓으로 뿌리기. (붓 안의 그 종류가 density 에 이를 만큼만 심는다, 같은 자리를 거듭 칠해도 그보다 빽빽해지지 않는다)
	/// - 종류의 간격, 기울기, 높이, 레이어에 걸리는 자리에는 심지 않는다.
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	/// - `brush`: 붓.
	/// - `surface`: 심을 면.
	///
	/// # 돌려줌
	/// 심은 것. (없으면 None)
	//==============================================================================
	pub fn scatter(&mut self, type_index: usize, brush: &FoliageBrush, surface: &dyn FoliageSurface) -> Option<FoliageChange> {
		let brush = brush.read_valid()?;
		let settings = self.types.get(type_index)?.settings.clone();
		let attempt_count = self.read_scatter_count(type_index, &brush);
		let spacing = settings.minimum_spacing;
		let mut grid = if spacing > 0.0 { Some(SpacingGrid::new(&brush, spacing)) } else { None };
		if let Some(grid) = &mut grid {
			self.visit_disk(type_index, brush.x, brush.z, brush.radius + spacing, &mut |cell, index, _| {
				let values = cell.read_values(index);
				grid.add(f64::from(values[0]), f64::from(values[2]));
			});
		}
		let mut added = FoliageEntries::default();
		for attempt in 0..attempt_count {
			let Some((x, z)) = Self::read_scatter_position(&brush, attempt, grid.as_ref())
			else {
				continue;
			};
			let placement = FoliagePlacement { seed: brush.seed, ..FoliagePlacement::default() };
			let Some(values) = Self::create_surface_values(&settings, x, z, surface, attempt, true, &placement)
			else {
				continue;
			};
			if let Some(grid) = &mut grid {
				grid.add(f64::from(values[0]), f64::from(values[2]));
			}
			added.push(type_index, self.next_id, &values);
			self.next_id += 1;
		}
		self.commit(FoliageEntries::default(), added)
	}

	//==============================================================================
	/// 뿌릴 수. (density 에 이르려면 더 심을 수, 풀리는 가장자리는 풀린 만큼만 센다)
	//==============================================================================
	fn read_scatter_count(&self, type_index: usize, brush: &FoliageBrush) -> u32 {
		// 풀림의 제곱 평균. (고리 64 개, 풀림이 없으면 1)
		let mut square_sum = 0.0;
		let mut weight_sum = 0.0;
		for ring in 0..64 {
			let distance = (f64::from(ring) + 0.5) / 64.0 * brush.radius;
			let mask = brush.read_mask(distance);
			square_sum += mask * mask * distance;
			weight_sum += distance;
		}
		let mut existing = 0.0;
		self.visit_disk(type_index, brush.x, brush.z, brush.radius, &mut |_, _, distance| existing += brush.read_mask(distance));
		let desired = self.types[type_index].settings.density * brush.strength * std::f64::consts::PI * brush.radius * brush.radius;
		let count = desired - existing / (square_sum / weight_sum);
		(count + read_random(brush.seed, u32::MAX, 0)).floor().clamp(0.0, SCATTER_LIMIT) as u32
	}

	//==============================================================================
	/// 뿌릴 자리 하나 고르기. (원 안에서 고르고, 풀림에 걸리거나 간격에 자꾸 걸리면 None)
	//==============================================================================
	fn read_scatter_position(brush: &FoliageBrush, attempt: u32, grid: Option<&SpacingGrid>) -> Option<(f64, f64)> {
		let mut counter = RANDOM_POSITION;
		for _ in 0..SCATTER_RETRY_COUNT {
			let mut unit_x = 0.0;
			let mut unit_z = 0.0;
			for _ in 0..DISK_RETRY_COUNT {
				unit_x = read_random(brush.seed, attempt, counter) * 2.0 - 1.0;
				unit_z = read_random(brush.seed, attempt, counter + 1) * 2.0 - 1.0;
				counter += 2;
				if unit_x * unit_x + unit_z * unit_z < 1.0 {
					break;
				}
			}
			let distance = (unit_x * unit_x + unit_z * unit_z).sqrt() * brush.radius;
			let is_masked = read_random(brush.seed, attempt, counter) >= brush.read_mask(distance);
			counter += 1;
			if is_masked {
				return None;
			}
			let x = f64::from((brush.x + unit_x * brush.radius) as f32);
			let z = f64::from((brush.z + unit_z * brush.radius) as f32);
			if grid.is_none_or(|grid| !grid.has_near(x, z)) {
				return Some((x, z));
			}
		}
		None
	}

	//==============================================================================
	/// 면 위의 한 자리에 심을 값 짓기. (걸리면 None, index 는 난수의 번호, is_filtered 면 기울기, 높이, 레이어를 가린다)
	//==============================================================================
	fn create_surface_values(settings: &FoliageType, x: f64, z: f64, surface: &dyn FoliageSurface, index: u32, is_filtered: bool, placement: &FoliagePlacement) -> Option<[f32; FOLIAGE_VALUE_COUNT]> {
		let point = read_surface_point(surface, x, z, settings.layer_index)?;
		let normal = point.normal;
		let normal_length = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
		if !(normal_length > 0.0) {
			return None;
		}
		if is_filtered && !is_surface_allowed(settings, &point) {
			return None;
		}
		let unit_normal = [normal.x / normal_length, normal.y / normal_length, normal.z / normal_length];
		let seed = placement.seed;
		let yaw = placement.yaw.unwrap_or_else(|| settings.minimum_yaw + (settings.maximum_yaw - settings.minimum_yaw) * read_random(seed, index, RANDOM_YAW));
		let scale = placement.scale.unwrap_or_else(|| settings.minimum_scale + (settings.maximum_scale - settings.minimum_scale) * read_random(seed, index, RANDOM_SCALE));
		let height_scale = scale * (1.0 + settings.height_variation * (read_random(seed, index, RANDOM_HEIGHT) * 2.0 - 1.0));
		if !(yaw.abs() <= COORDINATE_LIMIT) {
			return None;
		}
		let tint = placement.tint.unwrap_or_else(|| {
			let amount = read_random(seed, index, RANDOM_TINT);
			[0, 1, 2].map(|component| settings.minimum_tint[component] + (settings.maximum_tint[component] - settings.minimum_tint[component]) * amount)
		});
		let (sine, cosine) = read_sine_cosine(yaw * 0.5);
		let rotation = multiply_rotations(create_surface_rotation(unit_normal, settings.surface_align), [0.0, sine, 0.0, cosine]);
		create_values([x, point.height + settings.vertical_offset, z], rotation, scale, height_scale, [tint[0], tint[1], tint[2], 1.0])
	}

	//==============================================================================
	/// 면 위에 하나 놓기. (종류의 값으로 크기, 돌림, 틴트를 고른다, 기울기나 간격에 가리지 않는다)
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	/// - `x`: 자리.
	/// - `z`: 자리.
	/// - `surface`: 놓을 면.
	/// - `placement`: 고르지 않고 정할 값.
	///
	/// # 돌려줌
	/// 놓은 것. (면이 없거나 값이 맞지 않으면 None)
	//==============================================================================
	pub fn place_instance(&mut self, type_index: usize, x: f64, z: f64, surface: &dyn FoliageSurface, placement: &FoliagePlacement) -> Option<FoliageChange> {
		let settings = &self.types.get(type_index)?.settings;
		if !x.is_finite() || !z.is_finite() {
			return None;
		}
		let values = Self::create_surface_values(settings, x, z, surface, 0, false, placement)?;
		self.commit_values(type_index, &values)
	}

	//==============================================================================
	/// 값을 그대로 주어 하나 놓기.
	///
	/// # 인자
	/// - `type_index`: 종류 번호.
	/// - `instance`: 심을 것. (id 와 type_index 는 보지 않는다)
	///
	/// # 돌려줌
	/// 놓은 것. (없는 종류거나 값이 맞지 않으면 None)
	//==============================================================================
	pub fn add_instance(&mut self, type_index: usize, instance: &FoliageInstance) -> Option<FoliageChange> {
		if type_index >= self.types.len() {
			return None;
		}
		self.commit_values(type_index, &instance.create_values()?)
	}

	//==============================================================================
	/// 심은 것 하나 고치기. (번호와 종류는 그대로)
	///
	/// # 인자
	/// - `id`: 번호.
	/// - `instance`: 새 값. (id 와 type_index 는 보지 않는다)
	///
	/// # 돌려줌
	/// 바뀐 것. (없는 번호거나 값이 맞지 않으면 None)
	//==============================================================================
	pub fn update_instance(&mut self, id: u32, instance: &FoliageInstance) -> Option<FoliageChange> {
		let (type_index, _) = *self.cell_table.get(&id)?;
		let values = instance.create_values()?;
		let mut removed = FoliageEntries::default();
		let mut added = FoliageEntries::default();
		self.push_stored_entry(&mut removed, id);
		added.push(type_index, id, &values);
		self.commit(removed, added)
	}

	//==============================================================================
	/// 심은 것 빼기.
	///
	/// # 인자
	/// - `ids`: 번호들. (없는 번호는 건너뛴다)
	///
	/// # 돌려줌
	/// 뺀 것. (없으면 None)
	//==============================================================================
	pub fn remove_instances(&mut self, ids: &[u32]) -> Option<FoliageChange> {
		let mut removed = FoliageEntries::default();
		let mut seen = HashSet::new();
		for id in ids {
			if self.cell_table.contains_key(id) && seen.insert(*id) {
				self.push_stored_entry(&mut removed, *id);
			}
		}
		self.commit(removed, FoliageEntries::default())
	}

	//==============================================================================
	/// 붓으로 지우기. (strength 나 falloff 로 솎을 때는 seed 로 고른다)
	///
	/// # 인자
	/// - `brush`: 붓. (strength 1 이면 모두 지운다)
	/// - `type_indexes`: 지울 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 지운 것. (없으면 None)
	///
	/// # 예제
	/// 한 종류만 절반쯤 솎기
	/// ```rust
	/// use vanilla::{FoliageBrush, FoliageData, FoliageSurfacePoint, FoliageType, Vector3};
	///
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// let mut bush = FoliageType::new("Bush");
	/// bush.density = 4.0;
	/// foliage_data.add_type(&bush);
	/// let ground = |_x: f64, _z: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::create(0.0, 1.0, 0.0)));
	/// let mut brush = FoliageBrush::new(0.0, 0.0, 10.0);
	/// foliage_data.scatter(0, &brush, &ground);
	/// let count = foliage_data.get_instance_count(None);
	/// brush.strength = 0.5;
	/// foliage_data.erase(&brush, Some(&[0]));
	/// assert!(foliage_data.get_instance_count(None) < count);
	/// ```
	//==============================================================================
	pub fn erase(&mut self, brush: &FoliageBrush, type_indexes: Option<&[usize]>) -> Option<FoliageChange> {
		let brush = brush.read_valid()?;
		let mut removed = FoliageEntries::default();
		for type_index in self.read_type_indexes(type_indexes) {
			self.visit_disk(type_index, brush.x, brush.z, brush.radius, &mut |cell, index, distance| {
				if read_random(brush.seed, cell.ids[index], RANDOM_MASK) < brush.strength * brush.read_mask(distance) {
					removed.push(type_index, cell.ids[index], cell.read_values(index));
				}
			});
		}
		self.commit(removed, FoliageEntries::default())
	}

	//==============================================================================
	/// 땅에 다시 붙이기. (면의 높이가 바뀐 뒤, 높이와 면에 눕는 기울기를 새로 맞춘다)
	/// - 종류의 surface_align 이 0 보다 크면 지금 기울기를 풀고 새 면에 눕힌다. (돌림은 남는다) 0 이면 돌림을 건드리지 않는다.
	/// - 면이 없는 자리의 것은 그대로 둔다.
	///
	/// # 인자
	/// - `surface`: 면.
	/// - `area`: 볼 네모. (None 이면 모두, 지형이면 FoliageData::read_terrain_area)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 바뀐 것. (없으면 None)
	//==============================================================================
	pub fn snap_to_surface(&mut self, surface: &dyn FoliageSurface, area: Option<&FoliageArea>, type_indexes: Option<&[usize]>) -> Option<FoliageChange> {
		let mut removed = FoliageEntries::default();
		let mut added = FoliageEntries::default();
		for type_index in self.read_type_indexes(type_indexes) {
			let store = &self.types[type_index];
			for cell in store.cells.values() {
				if area.is_some_and(|area| cell.maximum[0] < area.x || cell.minimum[0] > area.x + area.width || cell.maximum[2] < area.z || cell.minimum[2] > area.z + area.depth) {
					continue;
				}
				for (index, source) in cell.values.chunks_exact(FOLIAGE_VALUE_COUNT).enumerate() {
					let x = f64::from(source[0]);
					let z = f64::from(source[2]);
					if area.is_some_and(|area| !(x >= area.x && x <= area.x + area.width && z >= area.z && z <= area.z + area.depth)) {
						continue;
					}
					if let Some(values) = Self::create_snapped_values(&store.settings, source, surface) {
						removed.push(type_index, cell.ids[index], source);
						added.push(type_index, cell.ids[index], &values);
					}
				}
			}
		}
		self.commit(removed, added)
	}

	//==============================================================================
	/// 땅에 다시 붙인 값 짓기. (바뀐 것이 없거나 면이 없으면 None)
	//==============================================================================
	fn create_snapped_values(settings: &FoliageType, source: &[f32], surface: &dyn FoliageSurface) -> Option<[f32; FOLIAGE_VALUE_COUNT]> {
		let point = read_surface_point(surface, f64::from(source[0]), f64::from(source[2]), None)?;
		let normal = point.normal;
		let normal_length = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
		let is_aligned = settings.surface_align > 0.0 && normal_length > 0.0;
		let mut rotation = [0.0, 0.0, 0.0, 1.0];
		if is_aligned {
			let current = read_foliage_rotation(source);
			// 지금의 위쪽. (사원수로 (0, 1, 0) 을 돌린 것)
			let up = [2.0 * (current[0] * current[1] - current[3] * current[2]), 1.0 - 2.0 * (current[0] * current[0] + current[2] * current[2]), 2.0 * (current[1] * current[2] + current[3] * current[0])];
			let up_rotation = create_up_rotation(up);
			let upright = multiply_rotations([-up_rotation[0], -up_rotation[1], -up_rotation[2], up_rotation[3]], current);
			rotation = multiply_rotations(create_surface_rotation([normal.x / normal_length, normal.y / normal_length, normal.z / normal_length], settings.surface_align), upright);
		}
		let tint = [8, 9, 10, 11].map(|component| f64::from(source[component]));
		let mut values = create_values([f64::from(source[0]), point.height + settings.vertical_offset, f64::from(source[2])], rotation, f64::from(source[3]), f64::from(source[7]), tint)?;
		if !is_aligned {
			values[4..7].copy_from_slice(&source[4..7]);
		}
		// 돌림은 셈의 잔차만큼은 바뀐 것으로 치지 않는다.
		let is_rotation_kept = (4..7).all(|component| (f64::from(values[component]) - f64::from(source[component])).abs() < 1e-5);
		if is_rotation_kept && values[1] == source[1] { None } else { Some(values) }
	}

	//==============================================================================
	/// 심은 것 하나 반환.
	///
	/// # 인자
	/// - `id`: 번호.
	///
	/// # 돌려줌
	/// 심은 것. (없으면 None)
	//==============================================================================
	pub fn get_instance(&self, id: u32) -> Option<FoliageInstance> {
		let (type_index, values) = self.read_stored_values(id)?;
		let rotation = read_foliage_rotation(values);
		Some(FoliageInstance {
			id,
			type_index,
			position: Vector3::create(f64::from(values[0]), f64::from(values[1]), f64::from(values[2])),
			rotation: Quaternion { x: rotation[0], y: rotation[1], z: rotation[2], w: rotation[3] },
			width_scale: f64::from(values[3]),
			height_scale: f64::from(values[7]),
			tint: [8, 9, 10, 11].map(|component| f64::from(values[component])),
		})
	}

	//==============================================================================
	/// 원 안의 심은 것 찾기.
	///
	/// # 인자
	/// - `x`: 가운데.
	/// - `z`: 가운데.
	/// - `radius`: 반지름. (미터)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호들.
	//==============================================================================
	pub fn find_instances(&self, x: f64, z: f64, radius: f64, type_indexes: Option<&[usize]>) -> Vec<u32> {
		let mut ids = Vec::new();
		for type_index in self.read_type_indexes(type_indexes) {
			self.visit_disk(type_index, x, z, radius, &mut |cell, index, _| ids.push(cell.ids[index]));
		}
		ids
	}

	//==============================================================================
	/// 모양의 아래와 속에 든 심은 것 찾기. (집, 길, 바위를 놓은 자리의 풀을 비울 때, remove_instances 에 준다)
	/// - 심은 자리에서 위로 height_above, 아래로 depth_below 사이에 모양의 면이 있거나, 닫힌 모양의 속이면 든 것이다. (높은 처마나 다리 아래는 남는다)
	///
	/// # 인자
	/// - `triangles`: 모양의 세모. (이 자료의 좌표, 세모마다 꼭짓점 셋의 아홉 수)
	/// - `cover`: 볼 높이와 깊이와 넓힐 폭. (맞지 않는 값이면 든 것이 없다)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호들. (작은 것부터)
	///
	/// # 예제
	/// 네모난 바닥을 깐 자리 비우기
	/// ```rust
	/// use vanilla::{FoliageBrush, FoliageCover, FoliageData, FoliageSurfacePoint, FoliageType, Vector3};
	///
	/// let ground = |_x: f64, _z: f64| Some(FoliageSurfacePoint::new(0.0, Vector3::up()));
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// foliage_data.add_type(&FoliageType::new("Grass"));
	/// foliage_data.scatter(0, &FoliageBrush::new(0.0, 0.0, 10.0), &ground);
	/// let floor = [-3.0, 0.1, -3.0, -3.0, 0.1, 3.0, 3.0, 0.1, 3.0, -3.0, 0.1, -3.0, 3.0, 0.1, 3.0, 3.0, 0.1, -3.0];
	/// let ids = foliage_data.find_instances_under_triangles(&floor, &FoliageCover::default(), None);
	/// assert!(foliage_data.remove_instances(&ids).is_some());
	/// assert!(foliage_data.find_instances(0.0, 0.0, 3.0, None).is_empty());
	/// ```
	//==============================================================================
	pub fn find_instances_under_triangles(&self, triangles: &[f64], cover: &FoliageCover, type_indexes: Option<&[usize]>) -> Vec<u32> {
		if !(cover.height_above >= 0.0) || !(cover.depth_below >= 0.0) || !(cover.margin >= 0.0 && cover.margin <= COORDINATE_LIMIT) {
			return Vec::new();
		}
		let triangles = triangles.as_chunks::<9>().0;
		let mut minimum = [f64::INFINITY; 2];
		let mut maximum = [f64::NEG_INFINITY; 2];
		for triangle in triangles {
			for corner in triangle.as_chunks::<3>().0 {
				for (axis, value) in [corner[0], corner[2]].into_iter().enumerate() {
					if !value.is_finite() {
						return Vec::new();
					}
					minimum[axis] = minimum[axis].min(value - cover.margin);
					maximum[axis] = maximum[axis].max(value + cover.margin);
				}
			}
		}
		let area = FoliageArea { x: minimum[0], z: minimum[1], width: maximum[0] - minimum[0], depth: maximum[1] - minimum[1] };
		if triangles.is_empty() || !area.width.is_finite() || !area.depth.is_finite() {
			return Vec::new();
		}
		// 모양의 네모 안의 것만 x 의 차례로 늘어놓고, 세모마다 제 x 범위의 것만 본다.
		let mut candidate_list: Vec<CoverCandidate> = Vec::new();
		for type_index in self.read_type_indexes(type_indexes) {
			self.visit_area(type_index, Some(&area), &mut |cell, index| {
				let position = std::array::from_fn(|axis| f64::from(cell.read_values(index)[axis]));
				candidate_list.push(CoverCandidate { id: cell.ids[index], position, is_covered: false, winding_above: 0, winding_below: 0 });
			});
		}
		candidate_list.sort_by(|first, second| first.position[0].total_cmp(&second.position[0]));
		for triangle in triangles {
			cover_candidates(&mut candidate_list, triangle, cover);
		}
		let mut ids: Vec<u32> = candidate_list.iter().filter(|candidate| candidate.is_covered || (candidate.winding_above != 0 && candidate.winding_below != 0)).map(|candidate| candidate.id).collect();
		ids.sort_unstable();
		ids
	}

	//==============================================================================
	/// 아래에 면이 없는 심은 것 찾기. (지형에 구멍을 뚫거나 지형을 줄인 뒤, remove_instances 에 준다)
	///
	/// # 인자
	/// - `surface`: 면.
	/// - `area`: 볼 네모. (None 이면 모두, 지형이면 FoliageData::read_terrain_area)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호들. (작은 것부터)
	///
	/// # 예제
	/// 구멍을 뚫고 그 위에 뜬 것 지우기
	/// ```rust
	/// use vanilla::{FoliageBrush, FoliageData, FoliageType, TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// foliage_data.add_type(&FoliageType::new("Grass"));
	/// foliage_data.scatter(0, &FoliageBrush::new(64.0, 64.0, 10.0), &terrain_data);
	/// terrain_data.paint_holes(&TerrainBrush::new(64.0, 64.0, 5.0), true);
	/// let ids = foliage_data.find_unsupported_instances(&terrain_data, None, None);
	/// foliage_data.remove_instances(&ids);
	/// assert!(foliage_data.find_instances(64.0, 64.0, 3.0, None).is_empty());
	/// ```
	//==============================================================================
	pub fn find_unsupported_instances(&self, surface: &dyn FoliageSurface, area: Option<&FoliageArea>, type_indexes: Option<&[usize]>) -> Vec<u32> {
		self.find_surface_instances(surface, area, type_indexes, &|point, _| point.is_none())
	}

	//==============================================================================
	/// 종류의 조건에 맞지 않는 심은 것 찾기. (심은 뒤에 길을 칠하거나 땅을 깎은 자리, remove_instances 에 준다)
	/// - 뿌릴 때와 같은 조건(기울기, 높이, 레이어)으로 지금의 면을 본다. 아래에 면이 없는 것도 든다.
	///
	/// # 인자
	/// - `surface`: 면.
	/// - `area`: 볼 네모. (None 이면 모두, 지형이면 FoliageData::read_terrain_area)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호들. (작은 것부터)
	///
	/// # 예제
	/// 풀밭에 길을 칠하고 길 위의 풀 지우기
	/// ```rust
	/// use vanilla::{FoliageBrush, FoliageData, FoliageType, TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
	/// let mut foliage_data = FoliageData::create(32.0).unwrap();
	/// let mut grass = FoliageType::new("Grass");
	/// grass.layer_index = Some(0);
	/// grass.minimum_layer_weight = 0.5;
	/// foliage_data.add_type(&grass);
	/// foliage_data.scatter(0, &FoliageBrush::new(64.0, 64.0, 10.0), &terrain_data);
	/// terrain_data.paint_layer(&TerrainBrush::new(64.0, 64.0, 4.0), 1);
	/// let ids = foliage_data.find_unfit_instances(&terrain_data, None, None);
	/// foliage_data.remove_instances(&ids);
	/// assert!(foliage_data.find_instances(64.0, 64.0, 1.0, None).is_empty());
	/// ```
	//==============================================================================
	pub fn find_unfit_instances(&self, surface: &dyn FoliageSurface, area: Option<&FoliageArea>, type_indexes: Option<&[usize]>) -> Vec<u32> {
		self.find_surface_instances(surface, area, type_indexes, &|point, settings| point.is_none_or(|point| !is_surface_allowed(settings, point)))
	}

	//==============================================================================
	/// 제 자리의 면으로 고른 심은 것 찾기.
	//==============================================================================
	fn find_surface_instances(&self, surface: &dyn FoliageSurface, area: Option<&FoliageArea>, type_indexes: Option<&[usize]>, is_chosen: &dyn Fn(Option<&FoliageSurfacePoint>, &FoliageType) -> bool) -> Vec<u32> {
		let mut ids = Vec::new();
		for type_index in self.read_type_indexes(type_indexes) {
			let settings = &self.types[type_index].settings;
			self.visit_area(type_index, area, &mut |cell, index| {
				let values = cell.read_values(index);
				let point = read_surface_point(surface, f64::from(values[0]), f64::from(values[2]), settings.layer_index);
				if is_chosen(point.as_ref(), settings) {
					ids.push(cell.ids[index]);
				}
			});
		}
		ids.sort_unstable();
		ids
	}

	//==============================================================================
	/// 가장 가까운 심은 것 찾기. (위에서 본 거리, 화면에서 눌러 고를 때는 Foliage3D::raycast)
	///
	/// # 인자
	/// - `x`: 자리.
	/// - `z`: 자리.
	/// - `radius`: 볼 거리. (미터)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호. (없으면 None)
	//==============================================================================
	pub fn find_nearest_instance(&self, x: f64, z: f64, radius: f64, type_indexes: Option<&[usize]>) -> Option<u32> {
		let mut nearest = None;
		let mut nearest_distance = f64::INFINITY;
		for type_index in self.read_type_indexes(type_indexes) {
			self.visit_disk(type_index, x, z, radius, &mut |cell, index, distance| {
				if distance < nearest_distance {
					nearest_distance = distance;
					nearest = Some(cell.ids[index]);
				}
			});
		}
		nearest
	}

	//==============================================================================
	/// 바뀐 것을 다시 하기.
	///
	/// # 인자
	/// - `change`: 편집 함수가 돌려준 것.
	///
	/// # 돌려줌
	/// 했는지. (지금 자료와 맞지 않으면 아무것도 하지 않고 false)
	//==============================================================================
	pub fn apply_change(&mut self, change: &FoliageChange) -> bool {
		self.apply_entries(&change.removed, &change.added)
	}

	//==============================================================================
	/// 바뀐 것을 되돌리기. (번호까지 그대로 돌아온다)
	///
	/// # 인자
	/// - `change`: 편집 함수가 돌려준 것.
	///
	/// # 돌려줌
	/// 되돌렸는지. (지금 자료와 맞지 않으면 아무것도 하지 않고 false)
	//==============================================================================
	pub fn revert_change(&mut self, change: &FoliageChange) -> bool {
		self.apply_entries(&change.added, &change.removed)
	}

	//==============================================================================
	/// 볼 종류 번호들. (None 이면 모두, 없는 번호는 뺀다)
	//==============================================================================
	fn read_type_indexes(&self, type_indexes: Option<&[usize]>) -> Vec<usize> {
		(0..self.types.len()).filter(|type_index| type_indexes.is_none_or(|type_indexes| type_indexes.contains(type_index))).collect()
	}

	//==============================================================================
	/// 네모 안의 한 종류를 차례로 돌기. (칸의 차례, 칸 안에서는 번호의 차례, 네모가 None 이면 모두)
	//==============================================================================
	fn visit_area(&self, type_index: usize, area: Option<&FoliageArea>, visit: &mut dyn FnMut(&FoliageCell, usize)) {
		for cell in self.types[type_index].cells.values() {
			if area.is_some_and(|area| cell.maximum[0] < area.x || cell.minimum[0] > area.x + area.width || cell.maximum[2] < area.z || cell.minimum[2] > area.z + area.depth) {
				continue;
			}
			for index in 0..cell.ids.len() {
				let values = cell.read_values(index);
				let (x, z) = (f64::from(values[0]), f64::from(values[2]));
				if area.is_none_or(|area| x >= area.x && x <= area.x + area.width && z >= area.z && z <= area.z + area.depth) {
					visit(cell, index);
				}
			}
		}
	}

	//==============================================================================
	/// 원 안의 한 종류를 차례로 돌기. (칸의 차례, 칸 안에서는 번호의 차례)
	//==============================================================================
	fn visit_disk(&self, type_index: usize, x: f64, z: f64, radius: f64, visit: &mut dyn FnMut(&FoliageCell, usize, f64)) {
		for cell in self.types[type_index].cells.values() {
			if cell.maximum[0] < x - radius || cell.minimum[0] > x + radius || cell.maximum[2] < z - radius || cell.minimum[2] > z + radius {
				continue;
			}
			for (index, values) in cell.values.chunks_exact(FOLIAGE_VALUE_COUNT).enumerate() {
				let delta_x = f64::from(values[0]) - x;
				let delta_z = f64::from(values[2]) - z;
				let distance = (delta_x * delta_x + delta_z * delta_z).sqrt();
				if distance <= radius {
					visit(cell, index, distance);
				}
			}
		}
	}

	//==============================================================================
	/// 지금 든 것 하나의 종류와 값.
	//==============================================================================
	fn read_stored_values(&self, id: u32) -> Option<(usize, &[f32])> {
		let (type_index, key) = *self.cell_table.get(&id)?;
		let cell = self.types[type_index].cells.get(&key)?;
		let index = cell.ids.binary_search(&id).ok()?;
		Some((type_index, cell.read_values(index)))
	}

	//==============================================================================
	/// 지금 든 것 하나를 목록에 더하기.
	//==============================================================================
	fn push_stored_entry(&self, entries: &mut FoliageEntries, id: u32) {
		if let Some((type_index, values)) = self.read_stored_values(id) {
			entries.push(type_index, id, values);
		}
	}

	//==============================================================================
	/// 새로 지은 값 하나 담기.
	//==============================================================================
	fn commit_values(&mut self, type_index: usize, values: &[f32]) -> Option<FoliageChange> {
		let mut added = FoliageEntries::default();
		added.push(type_index, self.next_id, values);
		self.next_id += 1;
		self.commit(FoliageEntries::default(), added)
	}

	//==============================================================================
	/// 바뀐 것을 담고 돌려주기. (빈 것이면 None)
	//==============================================================================
	fn commit(&mut self, removed: FoliageEntries, added: FoliageEntries) -> Option<FoliageChange> {
		if removed.ids.is_empty() && added.ids.is_empty() {
			return None;
		}
		self.apply_entries(&removed, &added);
		Some(FoliageChange { removed, added })
	}

	//==============================================================================
	/// 뺄 것과 더할 것 담기. (먼저 맞는지 모두 보고, 닿는 칸만 한 번씩 다시 짓는다)
	//==============================================================================
	fn apply_entries(&mut self, removed: &FoliageEntries, added: &FoliageEntries) -> bool {
		if !removed.is_consistent() || !added.is_consistent() {
			return false;
		}
		let removed_ids: HashSet<u32> = removed.ids.iter().copied().collect();
		let is_removable = removed.ids.iter().zip(&removed.type_indexes).all(|(id, type_index)| self.cell_table.get(id).is_some_and(|location| location.0 == *type_index));
		let is_addable = added.ids.iter().zip(&added.type_indexes).all(|(id, type_index)| *type_index < self.types.len() && (!self.cell_table.contains_key(id) || removed_ids.contains(id)));
		if !is_removable || !is_addable {
			return false;
		}
		self.generation += 1;
		// 닿는 칸마다 더할 것의 번호. (뺄 것만 있는 칸은 빈 목록)
		let mut touched: HashMap<(usize, i64), Vec<usize>> = HashMap::new();
		for id in &removed.ids {
			if let Some(location) = self.cell_table.remove(id) {
				touched.entry(location).or_default();
			}
		}
		for (index, id) in added.ids.iter().enumerate() {
			let values = added.read_values(index);
			let column = (f64::from(values[0]) / self.cell_size).floor() as i64;
			let row = (f64::from(values[2]) / self.cell_size).floor() as i64;
			let location = (added.type_indexes[index], (row + CELL_INDEX_OFFSET) * CELL_INDEX_STRIDE + column + CELL_INDEX_OFFSET);
			touched.entry(location).or_default().push(index);
			self.cell_table.insert(*id, location);
			self.next_id = self.next_id.max(id.saturating_add(1));
		}
		for ((type_index, key), added_indexes) in touched {
			let store = &mut self.types[type_index];
			let cell = store.cells.entry(key).or_default();
			let previous_count = cell.ids.len();
			self.cell_serial += 1;
			cell.rebuild(&removed_ids, added, added_indexes, self.cell_serial);
			store.count = store.count + cell.ids.len() - previous_count;
			if cell.ids.is_empty() {
				store.cells.remove(&key);
			}
		}
		true
	}
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;
	use crate::graphics3d::terraindata::tests::{create_brush, create_fixture_terrain};
	use crate::graphics3d::terraindata::{TerrainBrush, TerrainDataOptions};
	use crate::graphics3d::toon::meshbuilder::{create_box_geometry, create_sphere_geometry, ToonGeometry};

	//==============================================================================
	/// 높이 0 의 평평한 면.
	//==============================================================================
	fn read_ground(_x: f64, _z: f64) -> Option<FoliageSurfacePoint> {
		Some(FoliageSurfacePoint::new(0.0, Vector3::create(0.0, 1.0, 0.0)))
	}

	//==============================================================================
	/// 붓의 모든 값.
	//==============================================================================
	fn create_foliage_brush(x: f64, z: f64, radius: f64, strength: f64, falloff: f64, seed: u32) -> FoliageBrush {
		FoliageBrush { x, z, radius, strength, falloff, seed }
	}

	//==============================================================================
	/// 두 엔진이 같이 쓰는 뿌리기 자료. (원본 짝: tests/graphics3d/foliagedatafixture.mjs, 같은 편집을 같은 차례로 한다)
	//==============================================================================
	pub(crate) fn create_fixture_foliage() -> FoliageData {
		let mut terrain_data = create_fixture_terrain();
		let mut foliage_data = FoliageData::create(8.0).unwrap();
		foliage_data.add_type(&FoliageType {
			levels: vec![FoliageLevel::new("pine_near.glb", 30.0), FoliageLevel::new("pine_far.glb", 90.5)],
			density: 0.2,
			minimum_spacing: 1.5,
			minimum_scale: 0.7,
			maximum_scale: 1.4,
			height_variation: 0.2,
			maximum_slope: 0.9,
			wind_influence: 0.25,
			minimum_tint: [0.8, 0.85, 0.7],
			..FoliageType::new("Pine")
		});
		foliage_data.add_type(&FoliageType {
			levels: vec![FoliageLevel::new("", 40.0)],
			density: 3.0,
			surface_align: 1.0,
			layer_index: Some(3),
			minimum_layer_weight: 0.25,
			wind_influence: 1.0,
			shadow_distance: 0.0,
			minimum_tint: [0.5, 0.9, 0.4],
			maximum_tint: [0.9, 1.0, 0.6],
			..FoliageType::new("풀")
		});
		foliage_data.add_type(&FoliageType { density: 0.1, minimum_slope: 0.1, minimum_height: 0.5, maximum_height: 7.0, surface_align: 0.6, vertical_offset: -0.05, minimum_yaw: -1.0, maximum_yaw: 9.0, ..FoliageType::new("Rock") });
		foliage_data.scatter(0, &create_foliage_brush(20.0, 12.0, 18.0, 1.0, 0.4, 11), &terrain_data);
		for step in 0..5 {
			foliage_data.scatter(1, &create_foliage_brush(14.0 + f64::from(step) * 3.0, 12.0, 5.0, 0.8, 1.0, (step - 2) as u32), &terrain_data);
		}
		foliage_data.scatter(2, &create_foliage_brush(16.0, 10.0, 14.0, 1.0, 0.0, 4000000000), &|x: f64, z: f64| Some(FoliageSurfacePoint::new(2.0 + x * 0.1 - z * 0.05, Vector3::create(-0.1, 1.0, 0.05))));
		foliage_data.erase(&create_foliage_brush(24.0, 12.0, 3.0, 1.0, 0.0, 0), Some(&[0, 1]));
		foliage_data.erase(&create_foliage_brush(18.0, 12.0, 4.0, 0.7, 0.5, 9), None);
		foliage_data.place_instance(0, 5.5, 6.25, &terrain_data, &FoliagePlacement { seed: 21, ..FoliagePlacement::default() });
		foliage_data.place_instance(2, 33.0, 20.0, &terrain_data, &FoliagePlacement { seed: 0, yaw: Some(2.5), scale: Some(3.0), tint: Some([1.0, 0.5, 0.25]) });
		let mut instance = FoliageInstance::new(Vector3::create(-3.0, 1.5, -20.0));
		instance.rotation = Quaternion { x: 0.5, y: -0.5, z: 0.1, w: -0.7 };
		(instance.width_scale, instance.height_scale, instance.tint) = (0.5, 2.5, [0.2, 0.4, 0.6, 0.8]);
		foliage_data.add_instance(2, &instance);
		let id = foliage_data.find_nearest_instance(33.0, 20.0, 1.0, None).unwrap();
		let mut instance = foliage_data.get_instance(id).unwrap();
		(instance.position, instance.height_scale) = (Vector3::create(34.0, 2.0, 21.0), 4.0);
		foliage_data.update_instance(id, &instance);
		let region = terrain_data.raise_heights(&create_brush(18.0, 10.0, 6.0, 2.0, 0.5)).unwrap();
		foliage_data.snap_to_surface(&terrain_data, Some(&FoliageData::read_terrain_area(&terrain_data, &region)), Some(&[0, 1]));
		let change = foliage_data.scatter(0, &create_foliage_brush(20.0, 12.0, 18.0, 1.0, 0.0, 5), &terrain_data).unwrap();
		assert!(foliage_data.revert_change(&change));
		foliage_data
	}

	/// 두 엔진 공통의 바이트. (tests/assets/foliagedata.bin 은 원본이 낸 tests/graphics3d/testdata/foliagedata.bin 과 같은 파일)
	#[test]
	fn writes_the_shared_bytes() {
		let fixture_bytes: &[u8] = include_bytes!("../../tests/assets/foliagedata.bin");
		let bytes = create_fixture_foliage().write_bytes();
		assert_eq!(bytes.len(), fixture_bytes.len());
		assert_eq!(bytes.iter().zip(fixture_bytes).position(|(first, second)| first != second), None);
		let loaded = FoliageData::create_from_bytes(fixture_bytes).unwrap();
		assert!(loaded.write_bytes() == fixture_bytes);
		assert_eq!(loaded.get_type(1).unwrap().name, "풀");
	}

	/// 밀도 배율을 받는 종류가 든 자료. (원본 tests/graphics3d/foliagedatafixture.mjs 의 createDensityFoliage)
	pub(crate) fn create_density_foliage() -> FoliageData {
		let mut foliage_data = FoliageData::create(16.0).unwrap();
		let read_slope = |x: f64, z: f64| Some(FoliageSurfacePoint::new(x * 0.1 - z * 0.05, Vector3::create(-0.1, 1.0, 0.05)));
		foliage_data.add_type(&FoliageType { density: 1.5, is_density_scaled: true, ..FoliageType::new("grass") });
		foliage_data.add_type(&FoliageType { density: 0.05, minimum_spacing: 2.0, ..FoliageType::new("tree") });
		foliage_data.scatter(0, &create_foliage_brush(3.0, -4.0, 20.0, 1.0, 0.0, 3), &read_slope).unwrap();
		foliage_data.scatter(1, &create_foliage_brush(3.0, -4.0, 20.0, 1.0, 0.0, 4), &read_slope).unwrap();
		foliage_data
	}

	/// 판 2 의 바이트와 배율마다 남는 것. (tests/assets/foliagedensity.bin, foliagedensity.json 은 원본이 낸 것)
	#[test]
	fn density_scale_keeps_the_shared_instances() {
		let fixture_bytes: &[u8] = include_bytes!("../../tests/assets/foliagedensity.bin");
		let foliage_data = create_density_foliage();
		assert!(foliage_data.write_bytes() == fixture_bytes, "두 엔진 공통의 판 2 바이트");
		let mut loaded = FoliageData::create_from_bytes(fixture_bytes).unwrap();
		assert!(loaded.write_bytes() == fixture_bytes);
		assert!(loaded.get_type(0).unwrap().is_density_scaled && !loaded.get_type(1).unwrap().is_density_scaled);
		let kept_table: serde_json::Value = serde_json::from_str(include_str!("../../tests/assets/foliagedensity.json")).unwrap();
		assert_eq!(kept_table.as_object().unwrap().len(), 4);
		for (scale, expected) in kept_table.as_object().unwrap() {
			let scale: f64 = scale.parse().unwrap();
			let kept: Vec<u32> = loaded.read_type_cells(0).values().flat_map(|cell| (0..cell.ids.len()).filter(|index| read_density_threshold(cell.read_values(*index)) < scale).map(|index| cell.ids[index])).collect();
			assert_eq!(serde_json::json!(kept), *expected, "배율 {scale}");
		}
		loaded.set_type(0, &FoliageType::new("grass"));
		assert_eq!(loaded.write_bytes()[4], 1, "받는 종류가 없으면 앞 판");
		for length in (0..700).chain((700..fixture_bytes.len()).step_by(997)) {
			assert!(FoliageData::create_from_bytes(&fixture_bytes[..length]).is_none(), "잘린 바이트 {length}");
		}
		let mut newer = fixture_bytes.to_vec();
		newer[4] = 3;
		assert!(FoliageData::create_from_bytes(&newer).is_none(), "모르는 판");
	}

	#[test]
	fn rejects_broken_bytes() {
		let bytes: &[u8] = include_bytes!("../../tests/assets/foliagedata.bin");
		for length in (0..600).chain((600..bytes.len()).step_by(997)) {
			assert!(FoliageData::create_from_bytes(&bytes[..length]).is_none(), "{length}");
		}
		let mut longer = bytes.to_vec();
		longer.push(0);
		assert!(FoliageData::create_from_bytes(&longer).is_none());
		for offset in (0..700).chain((700..bytes.len()).step_by(331)) {
			for value in [0, 0x7F, 0xFF] {
				let mut broken = bytes.to_vec();
				broken[offset] = value;
				if let Some(foliage_data) = FoliageData::create_from_bytes(&broken) {
					assert!(!foliage_data.write_bytes().is_empty());
				}
			}
		}
	}

	#[test]
	fn rejects_invalid_values() {
		assert!(FoliageData::create(0.5).is_none() && FoliageData::create(f64::NAN).is_none());
		let mut foliage_data = FoliageData::create(32.0).unwrap();
		let base = FoliageType::default();
		for settings in [
			FoliageType { density: -1.0, ..base.clone() },
			FoliageType { density: f64::NAN, ..base.clone() },
			FoliageType { levels: Vec::new(), ..base.clone() },
			FoliageType { levels: vec![FoliageLevel::new("", 5.0), FoliageLevel::new("", 5.0)], ..base.clone() },
			FoliageType { minimum_scale: 2.0, ..base.clone() },
			FoliageType { layer_index: Some(256), ..base.clone() },
			FoliageType { minimum_tint: [1.0, 2.0, 1.0], ..base.clone() },
			FoliageType { surface_align: 1.5, ..base.clone() },
		] {
			assert_eq!(foliage_data.add_type(&settings), None, "{settings:?}");
		}
		assert_eq!(foliage_data.add_type(&base), Some(0));
		assert!(foliage_data.scatter(1, &FoliageBrush::new(0.0, 0.0, 5.0), &read_ground).is_none());
		assert!(foliage_data.scatter(0, &FoliageBrush::new(0.0, 0.0, 0.0), &read_ground).is_none());
		assert!(foliage_data.scatter(0, &FoliageBrush::new(0.0, 0.0, 5.0), &|_: f64, _: f64| None).is_none());
		assert!(foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(f64::NAN, 0.0, 0.0))).is_none());
		assert_eq!(foliage_data.get_instance_count(None), 0);
	}

	#[test]
	fn scatters_to_the_density_with_spacing() {
		let mut foliage_data = FoliageData::create(32.0).unwrap();
		foliage_data.add_type(&FoliageType { density: 0.5, minimum_spacing: 0.8, ..FoliageType::default() });
		foliage_data.scatter(0, &create_foliage_brush(3.0, -4.0, 20.0, 1.0, 0.0, 5), &read_ground);
		let count = foliage_data.get_instance_count(Some(0));
		assert!((616..=629).contains(&count), "{count}");
		let positions: Vec<Vector3> = foliage_data.find_instances(3.0, -4.0, 21.0, None).iter().map(|id| foliage_data.get_instance(*id).unwrap().position).collect();
		for (index, first) in positions.iter().enumerate() {
			assert!(positions[index + 1..].iter().all(|second| first.distance(*second) >= 0.7999));
		}
		for seed in 0..20 {
			foliage_data.scatter(0, &create_foliage_brush(3.0, -4.0, 20.0, 1.0, 0.0, 100 + seed), &read_ground);
		}
		assert!((count..=629).contains(&foliage_data.get_instance_count(None)));
	}

	#[test]
	fn snaps_to_the_changed_terrain() {
		let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
		let mut foliage_data = FoliageData::create(16.0).unwrap();
		foliage_data.add_type(&FoliageType { density: 0.5, surface_align: 1.0, ..FoliageType::default() });
		foliage_data.scatter(0, &FoliageBrush::new(64.0, 64.0, 60.0), &terrain_data);
		let before = foliage_data.write_bytes();
		let region = terrain_data.raise_heights(&create_brush(64.0, 64.0, 12.0, 6.0, 1.0)).unwrap();
		let change = foliage_data.snap_to_surface(&terrain_data, Some(&FoliageData::read_terrain_area(&terrain_data, &region)), None).unwrap();
		assert!(change.added.ids.len() * 4 < foliage_data.get_instance_count(None));
		for id in foliage_data.find_instances(64.0, 64.0, 100.0, None) {
			let instance = foliage_data.get_instance(id).unwrap();
			let normal = terrain_data.read_normal(instance.position.x, instance.position.z);
			let rotation = instance.rotation;
			let up = Vector3::create(2.0 * (rotation.x * rotation.y - rotation.w * rotation.z), 1.0 - 2.0 * (rotation.x * rotation.x + rotation.z * rotation.z), 2.0 * (rotation.y * rotation.z + rotation.w * rotation.x));
			assert!((instance.position.y - terrain_data.read_height(instance.position.x, instance.position.z)).abs() < 1e-5);
			assert!(up.distance(normal) < 2e-3, "{up:?} {normal:?}");
		}
		assert!(foliage_data.snap_to_surface(&terrain_data, None, None).is_none());
		assert!(foliage_data.revert_change(&change) && foliage_data.write_bytes() == before);
		// 구멍에는 심지 않는다.
		terrain_data.paint_holes(&create_brush(64.0, 64.0, 10.0, 1.0, 0.5), true);
		let mut holed_foliage = FoliageData::create(16.0).unwrap();
		holed_foliage.add_type(&FoliageType { density: 1.0, ..FoliageType::default() });
		holed_foliage.scatter(0, &FoliageBrush::new(64.0, 64.0, 20.0), &terrain_data);
		let ids = holed_foliage.find_instances(64.0, 64.0, 100.0, None);
		assert!(ids.len() > 100 && ids.iter().all(|id| holed_foliage.get_instance(*id).is_some_and(|instance| !terrain_data.is_hole_at(instance.position.x, instance.position.z))));
	}

	//==============================================================================
	/// 도형을 옮겨 세모로.
	//==============================================================================
	fn create_triangles(geometry: &ToonGeometry, offset: [f64; 3]) -> Vec<f64> {
		geometry.indices.iter().flat_map(|index| std::array::from_fn::<f64, 3, _>(|axis| geometry.positions[*index as usize * 3 + axis] + offset[axis])).collect()
	}

	//==============================================================================
	/// 번호들의 수와 지문. (원본의 시험과 같은 꼴)
	//==============================================================================
	fn read_ids_hash(ids: &[u32]) -> String {
		format!("{} {:x}", ids.len(), ids.iter().fold(0x811C_9DC5_u32, |hash, id| (hash ^ id).wrapping_mul(0x0100_0193)))
	}

	#[test]
	fn finds_instances_to_clear() {
		// 원본 tests/graphics3d/foliagedata.test.mjs 와 같은 자료와 같은 지문.
		let mut foliage_data = FoliageData::create(8.0).unwrap();
		foliage_data.add_type(&FoliageType { density: 4.0, ..FoliageType::default() });
		foliage_data.add_type(&FoliageType { density: 1.0, layer_index: Some(0), minimum_layer_weight: 0.5, maximum_slope: 0.5, ..FoliageType::default() });
		let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 65, width: 32.0, depth: 32.0, ..TerrainDataOptions::default() }).unwrap();
		foliage_data.scatter(0, &create_foliage_brush(16.0, 16.0, 12.0, 1.0, 0.0, 0), &terrain_data);
		foliage_data.scatter(1, &create_foliage_brush(16.0, 16.0, 14.0, 1.0, 0.0, 3), &terrain_data);
		let read_expected = |is_inside: &dyn Fn(f64, f64) -> bool| {
			let mut ids: Vec<u32> = foliage_data.find_instances(16.0, 16.0, 100.0, None).into_iter().filter(|id| foliage_data.get_instance(*id).is_some_and(|instance| is_inside(instance.position.x, instance.position.z))).collect();
			ids.sort_unstable();
			ids
		};
		let find = |triangles: &[f64], cover: FoliageCover| foliage_data.find_instances_under_triangles(triangles, &cover, None);
		let tower = create_triangles(&create_box_geometry(6.0, 40.0, 4.0), [16.0, 0.0, 16.0]);
		let inside = read_expected(&|x, z| (x - 16.0).abs() < 3.0 && (z - 16.0).abs() < 2.0);
		assert!(inside.len() > 80);
		assert_eq!(find(&tower, FoliageCover::default()), inside);
		let united = [tower.clone(), create_triangles(&create_box_geometry(5.0, 30.0, 3.0), [16.0, 0.0, 16.0])].concat();
		assert_eq!(find(&united, FoliageCover::default()), inside);
		let wide = read_expected(&|x, z| ((x - 16.0).abs() - 3.0).max(0.0).hypot(((z - 16.0).abs() - 2.0).max(0.0)) <= 0.75);
		assert_eq!(find(&tower, FoliageCover { margin: 0.75, ..FoliageCover::default() }), wide);
		for (height, is_covered) in [(-0.2, false), (0.0, true), (1.9, true), (2.2, false)] {
			assert_eq!(!find(&create_triangles(&create_box_geometry(6.0, 0.1, 4.0), [16.0, height, 16.0]), FoliageCover::default()).is_empty(), is_covered, "{height}");
		}
		assert_eq!(find(&create_triangles(&create_box_geometry(6.0, 0.1, 4.0), [16.0, 9.0, 16.0]), FoliageCover { height_above: f64::INFINITY, ..FoliageCover::default() }), inside);
		let sphere = create_triangles(&create_sphere_geometry(5.0, 24, 16, std::f64::consts::PI), [14.0, 1.0, 17.0]);
		assert_eq!(read_ids_hash(&find(&sphere, FoliageCover { margin: 0.1, ..FoliageCover::default() })), "386 9e5e100b");
		for cover in [FoliageCover { height_above: -1.0, ..FoliageCover::default() }, FoliageCover { depth_below: f64::NAN, ..FoliageCover::default() }, FoliageCover { margin: f64::INFINITY, ..FoliageCover::default() }] {
			assert!(find(&tower, cover).is_empty());
		}
		assert!(find(&[], FoliageCover::default()).is_empty() && find(&[f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0], FoliageCover::default()).is_empty());
		let region = terrain_data.paint_holes(&TerrainBrush::new(10.0, 16.0, 3.0), true).unwrap();
		let holed = foliage_data.find_unsupported_instances(&terrain_data, None, None);
		assert!(holed.len() > 60);
		assert_eq!(holed, read_expected(&|x, z| terrain_data.is_hole_at(x, z)));
		assert_eq!(foliage_data.find_unsupported_instances(&terrain_data, Some(&FoliageData::read_terrain_area(&terrain_data, &region)), None), holed);
		terrain_data.paint_layer(&create_brush(20.0, 16.0, 4.0, 1.0, 0.5), 1);
		let unfit = foliage_data.find_unfit_instances(&terrain_data, None, None);
		assert_eq!(read_ids_hash(&unfit), "150 261fb675");
		let before = foliage_data.write_bytes();
		let change = foliage_data.remove_instances(&unfit).unwrap();
		assert!(foliage_data.find_unfit_instances(&terrain_data, None, None).is_empty());
		assert!(foliage_data.revert_change(&change) && foliage_data.write_bytes() == before);
	}

	#[test]
	fn reverts_united_changes_and_types() {
		let mut foliage_data = FoliageData::create(4.0).unwrap();
		foliage_data.add_type(&FoliageType { density: 2.0, ..FoliageType::default() });
		foliage_data.add_type(&FoliageType { density: 1.0, ..FoliageType::new("B") });
		foliage_data.scatter(0, &FoliageBrush::new(0.0, 0.0, 10.0), &read_ground);
		let before = foliage_data.write_bytes();
		let mut stroke = foliage_data.scatter(1, &create_foliage_brush(4.0, 0.0, 6.0, 1.0, 0.0, 2), &read_ground);
		stroke = FoliageData::unite_changes(stroke, foliage_data.erase(&create_foliage_brush(2.0, 0.0, 5.0, 0.6, 0.0, 3), None));
		let id = foliage_data.find_instances(4.0, 0.0, 6.0, Some(&[1]))[0];
		let mut instance = foliage_data.get_instance(id).unwrap();
		instance.position = Vector3::create(40.0, 1.0, 40.0);
		stroke = FoliageData::unite_changes(stroke, foliage_data.update_instance(id, &instance));
		instance.height_scale = 3.0;
		let stroke = FoliageData::unite_changes(stroke, foliage_data.update_instance(id, &instance)).unwrap();
		assert_eq!(foliage_data.find_nearest_instance(41.0, 41.0, 3.0, None), Some(id));
		let after = foliage_data.write_bytes();
		assert!(foliage_data.revert_change(&stroke) && foliage_data.write_bytes() == before);
		assert!(!foliage_data.revert_change(&stroke) && foliage_data.write_bytes() == before);
		assert!(foliage_data.apply_change(&stroke) && foliage_data.write_bytes() == after);
		let settings = foliage_data.get_type(0).unwrap().clone();
		let change = foliage_data.remove_type(0).unwrap();
		assert_eq!(foliage_data.get_type(0).unwrap().name, "B");
		assert_eq!(foliage_data.get_instance(id).unwrap().type_index, 0);
		assert!(foliage_data.insert_type(0, &settings) && foliage_data.revert_change(&change) && foliage_data.write_bytes() == after);
	}

	//==============================================================================
	/// 받아들인 배율의 양 끝이 저장한 뒤에도 읽히는지. (f32 로 담으며 하한보다 작아지는 값이 있다)
	//==============================================================================
	#[test]
	fn accepted_scales_can_be_read_back() {
		let mut foliage_data = FoliageData::create(8.0).unwrap();
		foliage_data.add_type(&FoliageType::default());
		let mut instance = FoliageInstance::new(Vector3::create(0.0, 0.0, 0.0));
		for (width_scale, height_scale) in [(0.001, 0.00005), (1000.0, 2000.0)] {
			instance.width_scale = width_scale;
			instance.height_scale = height_scale;
			assert!(foliage_data.add_instance(0, &instance).is_some());
		}
		instance.height_scale = 0.00004;
		assert!(foliage_data.add_instance(0, &instance).is_none());
		assert_eq!(FoliageData::create_from_bytes(&foliage_data.write_bytes()).map(|loaded| loaded.get_instance_count(None)), Some(2));
	}

	//==============================================================================
	/// 한 번에 고친 칸들도 저마다 다른 번호를 갖는지. (종류를 빼면 뒤 종류가 앞 번호로 오니, 같은 번호면 그리는 쪽이 뺀 종류의 칸을 그대로 그린다)
	//==============================================================================
	#[test]
	fn cells_changed_together_have_their_own_generations() {
		let mut foliage_data = FoliageData::create(32.0).unwrap();
		for type_index in 0..2 {
			foliage_data.add_type(&FoliageType::default());
			for x in [2.0, 40.0] {
				foliage_data.add_instance(type_index, &FoliageInstance::new(Vector3::create(x, 0.0, 4.0 + type_index as f64 * 10.0))).unwrap();
			}
		}
		let mut raised_ground = TerrainData::create(&TerrainDataOptions { width: 128.0, depth: 128.0, ..TerrainDataOptions::default() }).unwrap();
		raised_ground.get_heights_mut().fill(0.5);
		foliage_data.snap_to_surface(&raised_ground, None, None).unwrap();
		let generation_set: HashSet<u64> = (0..2).flat_map(|type_index| foliage_data.read_type_cells(type_index).values().map(|cell| cell.generation)).collect();
		assert_eq!(generation_set.len(), 4);
	}
}
