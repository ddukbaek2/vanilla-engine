//==============================================================================
//! 풀 메시 도우미. (vanilla.js graphics3d/foliagegeometry.js, 풀잎 다발과 십자 판, Foliage3D 의 부분이나 보통 메시로 쓴다)
//! - 뿌리가 y 0 이다. (Foliage3D 의 바람이 그 위를 눕힌다) 앞뒤 삼각형을 다 지으니 재질의 면 버리기는 기본인 뒷면 그대로 둔다.
//! - ground_normal 은 노멀을 땅 쪽(위)으로 맞추는 몫이다. 1 이면 땅과 같은 빛을 받아 판과 잎마다 밝기가 튀지 않는다.
//! - 값이 같으면 두 엔진이 같은 메시를 짓는다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::graphics3d::foliagedata::{read_random, read_sine_cosine};
use crate::graphics3d::toon::meshbuilder::{read_color_values, MeshBuilder, ToonMeshArrays};

/// 풀잎 다발의 가장 많은 잎.
const MAXIMUM_BLADE_COUNT: usize = 256;
/// 풀잎 하나의 가장 많은 마디.
const MAXIMUM_BLADE_SEGMENTS: usize = 8;
/// 십자 판의 가장 많은 판.
const MAXIMUM_PLANE_COUNT: usize = 8;
/// 십자 판의 위아래로 나눌 가장 많은 수.
const MAXIMUM_PLANE_SEGMENTS: usize = 16;

//==============================================================================
/// 풀잎 다발의 값. (create_grass_tuft_arrays 가 읽는다)
///
/// # 예제
/// 길고 성긴 풀
/// ```rust
/// use vanilla::GrassTuftOptions;
///
/// let mut options = GrassTuftOptions::default();
/// options.blade_count = 7;
/// options.height = 1.2;
/// options.tip_color = String::from("#c8b870");
/// assert_eq!(options.segment_count, 3);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct GrassTuftOptions {
	/// 잎의 수. (1 ~ 256, 기본 12)
	pub blade_count: usize,
	/// 가장 긴 잎의 높이. (기본 0.5)
	pub height: f64,
	/// 잎의 너비. (기본 0.03)
	pub blade_width: f64,
	/// 뿌리가 흩어지는 반지름. (기본 0.15)
	pub radius: f64,
	/// 끝이 바깥으로 휘는 정도. (높이의 배, 기본 0.4)
	pub bend: f64,
	/// 잎 하나의 마디. (1 ~ 8, 기본 3)
	pub segment_count: usize,
	/// 뿌리의 색. (sRGB, 기본 "#3b5a24")
	pub root_color: String,
	/// 끝의 색. (sRGB, 기본 "#93b550")
	pub tip_color: String,
	/// 노멀을 위쪽으로 맞출 몫. (0 ~ 1, 기본 0.85)
	pub ground_normal: f64,
	/// 씨앗. (기본 1)
	pub seed: u32,
}

impl Default for GrassTuftOptions {
	//==============================================================================
	/// 기본값.
	//==============================================================================
	fn default() -> Self {
		GrassTuftOptions { blade_count: 12, height: 0.5, blade_width: 0.03, radius: 0.15, bend: 0.4, segment_count: 3, root_color: String::from("#3b5a24"), tip_color: String::from("#93b550"), ground_normal: 0.85, seed: 1 }
	}
}

//==============================================================================
/// 엇갈린 판의 값. (create_cross_plane_arrays 가 읽는다)
///
/// # 예제
/// 바람에 휘게 위아래로 나눈 판
/// ```rust
/// use vanilla::CrossPlaneOptions;
///
/// let mut options = CrossPlaneOptions::default();
/// options.segment_count = 3;
/// assert_eq!(options.plane_count, 2);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CrossPlaneOptions {
	/// 판의 너비. (기본 1)
	pub width: f64,
	/// 판의 높이. (기본 1)
	pub height: f64,
	/// 판의 수. (1 ~ 8, 기본 2)
	pub plane_count: usize,
	/// 위아래로 나눌 수. (1 ~ 16, 기본 1, 바람에 휘게 하려면 2 이상)
	pub segment_count: usize,
	/// 꼭짓점 색. (sRGB, 기본 "#ffffff")
	pub color: String,
	/// 노멀을 위쪽으로 맞출 몫. (0 ~ 1, 기본 1)
	pub ground_normal: f64,
}

impl Default for CrossPlaneOptions {
	//==============================================================================
	/// 기본값.
	//==============================================================================
	fn default() -> Self {
		CrossPlaneOptions { width: 1.0, height: 1.0, plane_count: 2, segment_count: 1, color: String::from("#ffffff"), ground_normal: 1.0 }
	}
}

//==============================================================================
/// 지어 가는 꼭짓점.
//==============================================================================
#[derive(Default)]
struct BladeArrays {
	positions: Vec<f64>,
	normals: Vec<f64>,
	uvs: Vec<f64>,
	colors: Vec<f64>,
	indices: Vec<u32>,
}

impl BladeArrays {
	//==============================================================================
	/// 꼭짓점 하나 담기.
	//==============================================================================
	fn add_vertex(&mut self, position: [f64; 3], normal: [f64; 3], uv: [f64; 2], color: [f64; 3]) {
		self.positions.extend(position);
		self.normals.extend(normal);
		self.uvs.extend(uv);
		self.colors.extend(color);
	}

	//==============================================================================
	/// 삼각형을 앞뒤로 담기. (꼭짓점은 나눠 쓰고 번호만 두 번, 뒷면 버리기를 켠 재질로 양쪽이 같은 밝기로 보인다)
	//==============================================================================
	fn create_two_sided_arrays(self) -> ToonMeshArrays {
		// 원본이 32 비트 실수로 넘기니 같은 값으로 맞춘다.
		let round = |values: &[f64]| -> Vec<f64> { values.iter().map(|value| f64::from(*value as f32)).collect() };
		let mut indices = self.indices.clone();
		for triangle in self.indices.chunks_exact(3) {
			indices.extend([triangle[0], triangle[2], triangle[1]]);
		}
		let mut builder = MeshBuilder::new();
		builder.add_triangles_with_uvs(&round(&self.positions), &round(&self.normals), &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&round(&self.uvs)), None);
		builder.write_vertex_colors(0, &round(&self.colors));
		builder.read_arrays()
	}
}

//==============================================================================
/// 노멀을 위쪽으로 기울이기. (ground_normal 1 이면 위, 0 이면 그대로)
//==============================================================================
fn blend_ground_normal(normal: [f64; 3], ground_normal: f64) -> [f64; 3] {
	let x = normal[0] * (1.0 - ground_normal);
	let y = normal[1] * (1.0 - ground_normal) + ground_normal;
	let z = normal[2] * (1.0 - ground_normal);
	let length = (x * x + y * y + z * z).sqrt();
	if length > 0.000001 {
		[x / length, y / length, z / length]
	}
	else {
		[0.0, 1.0, 0.0]
	}
}

//==============================================================================
/// 풀잎 다발의 메시 짓기. (텍스처 없이 풀잎마다 끝이 뾰족한 띠, 뿌리가 y 0)
/// - 풀잎은 뿌리에서 끝으로 색이 바뀌고, 다발의 가운데에서 바깥으로 휜다. 앞뒤 어느 쪽에서도 보인다. (재질의 면 버리기는 기본인 뒷면 그대로)
/// - ground_normal 이 1 이면 노멀이 모두 위라 땅과 같은 빛을 받는다. 땅의 기울기에 맞춰 심었으면(surface_align) 땅의 노멀과 같다. 카드처럼 잎마다 밝기가 튀지 않는다.
/// - 바깥선 껍데기는 짓지 않는다. 같은 값은 두 엔진이 같은 메시를 짓는다.
///
/// # 인자
/// - `options`: 다발의 값.
///
/// # 돌려줌
/// create_mesh 에 줄 배열. (MeshBuilder::read_arrays 의 꼴)
///
/// # 예제
/// 짧고 빽빽한 잔디
/// ```rust
/// use vanilla::{create_grass_tuft_arrays, GrassTuftOptions};
///
/// let mut options = GrassTuftOptions::default();
/// options.blade_count = 24;
/// options.height = 0.2;
/// options.radius = 0.25;
/// let arrays = create_grass_tuft_arrays(&options);
/// assert_eq!(arrays.uv_data.len() / 2, 24 * 7);
/// ```
//==============================================================================
pub fn create_grass_tuft_arrays(options: &GrassTuftOptions) -> ToonMeshArrays {
	let blade_count = options.blade_count.clamp(1, MAXIMUM_BLADE_COUNT);
	let segment_count = options.segment_count.clamp(1, MAXIMUM_BLADE_SEGMENTS);
	let root_color = read_color_values(&options.root_color);
	let tip_color = read_color_values(&options.tip_color);
	let ground_normal = options.ground_normal.clamp(0.0, 1.0);
	let mut arrays = BladeArrays::default();
	for blade_index in 0..blade_count {
		let read = |counter: u32| read_random(options.seed, blade_index as u32, counter);
		// 뿌리는 원 안에 고르게. (각도는 잎마다 한 칸씩 돌려 한쪽에 몰리지 않게)
		let root_angle = (blade_index as f64 + read(0)) / blade_count as f64 * std::f64::consts::TAU;
		let (root_sine, root_cosine) = read_sine_cosine(root_angle);
		let root_distance = options.radius * read(1).sqrt();
		let (lean_sine, lean_cosine) = read_sine_cosine(root_angle + (read(2) - 0.5) * 2.4);
		let (face_sine, face_cosine) = read_sine_cosine(read(3) * std::f64::consts::TAU);
		let blade_height = options.height * (0.6 + 0.4 * read(4));
		let lean = blade_height * options.bend * (0.4 + 0.6 * read(5));
		let half_width = options.blade_width * 0.5 * (0.7 + 0.3 * read(6));
		let brightness = 0.85 + 0.3 * read(7);
		let normal = blend_ground_normal([-face_sine, 0.0, face_cosine], ground_normal);
		let first_vertex = (arrays.positions.len() / 3) as u32;
		for segment in 0..=segment_count {
			let ratio = segment as f64 / segment_count as f64;
			let along = lean * ratio * ratio;
			let center_x = root_cosine * root_distance + lean_cosine * along;
			let center_y = blade_height * (ratio - 0.5 * options.bend * ratio * ratio * ratio);
			let center_z = root_sine * root_distance + lean_sine * along;
			let width = half_width * (1.0 - ratio * ratio);
			let color: [f64; 3] = std::array::from_fn(|component| ((root_color[component] + (tip_color[component] - root_color[component]) * ratio) * brightness).min(1.0));
			let sides: &[f64] = if segment < segment_count { &[-1.0, 1.0] } else { &[0.0] };
			for side in sides {
				arrays.add_vertex([center_x + face_cosine * width * side, center_y, center_z + face_sine * width * side], normal, [0.5 + side * 0.5, 1.0 - ratio], color);
			}
		}
		for segment in 0..segment_count as u32 {
			let lower = first_vertex + segment * 2;
			arrays.indices.extend([lower, lower + 1, lower + 2]);
			if segment + 1 < segment_count as u32 {
				arrays.indices.extend([lower + 1, lower + 3, lower + 2]);
			}
		}
	}
	arrays.create_two_sided_arrays()
}

//==============================================================================
/// 엇갈린 판의 메시 짓기. (풀과 꽃 그림, 먼 나무의 그림을 붙이는 십자 판, 뿌리가 y 0)
/// - 그림은 판마다 한 장이 다 들어간다. (텍스처 좌표 왼쪽 위가 0, 0) 재질에는 그림과 알파 시험 문턱(alpha_cutoff)을 준다.
/// - 판의 앞뒤가 다 보이고, ground_normal 이 1(기본)이면 노멀이 모두 위라 판마다 밝기가 갈리지 않는다.
///
/// # 인자
/// - `options`: 판의 값.
///
/// # 돌려줌
/// create_mesh 에 줄 배열. (MeshBuilder::read_arrays 의 꼴)
///
/// # 예제
/// 꽃 그림을 붙일 십자 판
/// ```rust
/// use vanilla::{create_cross_plane_arrays, CrossPlaneOptions};
///
/// let mut options = CrossPlaneOptions::default();
/// options.width = 0.4;
/// options.height = 0.5;
/// options.segment_count = 2;
/// let arrays = create_cross_plane_arrays(&options);
/// assert_eq!(arrays.index_data.len(), 2 * 2 * 2 * 2 * 3);
/// ```
//==============================================================================
pub fn create_cross_plane_arrays(options: &CrossPlaneOptions) -> ToonMeshArrays {
	let plane_count = options.plane_count.clamp(1, MAXIMUM_PLANE_COUNT);
	let segment_count = options.segment_count.clamp(1, MAXIMUM_PLANE_SEGMENTS);
	let half_width = options.width * 0.5;
	let color = read_color_values(&options.color);
	let ground_normal = options.ground_normal.clamp(0.0, 1.0);
	let mut arrays = BladeArrays::default();
	for plane_index in 0..plane_count {
		let (sine, cosine) = read_sine_cosine(plane_index as f64 / plane_count as f64 * std::f64::consts::PI);
		let normal = blend_ground_normal([-sine, 0.0, cosine], ground_normal);
		let first_vertex = (arrays.positions.len() / 3) as u32;
		for segment in 0..=segment_count {
			let ratio = segment as f64 / segment_count as f64;
			for side in [-1.0, 1.0] {
				arrays.add_vertex([cosine * half_width * side, options.height * ratio, sine * half_width * side], normal, [0.5 + side * 0.5, 1.0 - ratio], color);
			}
		}
		for segment in 0..segment_count as u32 {
			let lower = first_vertex + segment * 2;
			arrays.indices.extend([lower, lower + 1, lower + 2, lower + 1, lower + 3, lower + 2]);
		}
	}
	arrays.create_two_sided_arrays()
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 꼭짓점 하나의 실수 수. (ToonMeshArrays 의 vertex_data, 앞이 자리 셋과 노멀 셋)
	const VERTEX_FLOAT_COUNT: usize = 15;

	//==============================================================================
	/// 배열의 해시. (32 비트 실수의 바이트, FNV-1a, 원본 시험과 같은 셈)
	//==============================================================================
	fn read_hash(values: impl Iterator<Item = f32>) -> u32 {
		values.flat_map(f32::to_le_bytes).fold(2166136261u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(16777619))
	}

	#[test]
	fn arrays_match_the_original_bytes() {
		let reed = GrassTuftOptions { blade_count: 7, height: 1.2, blade_width: 0.05, radius: 0.3, bend: 0.25, segment_count: 5, root_color: String::from("#445522"), tip_color: String::from("#c8b870"), ground_normal: 0.3, seed: 4 };
		let plane = CrossPlaneOptions { width: 0.4, height: 0.5, plane_count: 3, segment_count: 2, color: String::from("#80a0ff"), ground_normal: 0.5 };
		let case_list = [
			(create_grass_tuft_arrays(&GrassTuftOptions::default()), 12 * 7, 12 * 5 * 2, [1892692503u32, 3274072245, 3630333517]),
			(create_grass_tuft_arrays(&reed), 7 * 11, 7 * 9 * 2, [3478433464, 3102505549, 459411741]),
			(create_cross_plane_arrays(&plane), 3 * 6, 3 * 4 * 2, [3564316533, 106318456, 268848677]),
		];
		for (arrays, vertex_count, triangle_count, hashes) in case_list {
			assert_eq!(arrays.vertex_data.len(), vertex_count * VERTEX_FLOAT_COUNT);
			assert_eq!(arrays.index_data.len(), triangle_count * 3);
			assert_eq!(arrays.vertex_data.chunks_exact(VERTEX_FLOAT_COUNT).map(|vertex| vertex[1]).fold(f32::INFINITY, f32::min), 0.0);
			for vertex in arrays.vertex_data.chunks_exact(VERTEX_FLOAT_COUNT) {
				assert!((vertex[3].hypot(vertex[4]).hypot(vertex[5]) - 1.0).abs() < 1e-6);
			}
			assert_eq!([read_hash(arrays.vertex_data.iter().copied()), read_hash(arrays.uv_data.iter().copied()), read_hash(arrays.index_data.iter().map(|index| *index as f32))], hashes);
		}
	}

	#[test]
	fn counts_are_limited() {
		let tuft = create_grass_tuft_arrays(&GrassTuftOptions { blade_count: 100000, segment_count: 99, ..GrassTuftOptions::default() });
		assert_eq!(tuft.uv_data.len() / 2, 256 * 17);
		let plane = create_cross_plane_arrays(&CrossPlaneOptions { plane_count: 0, segment_count: 0, ..CrossPlaneOptions::default() });
		assert_eq!(plane.uv_data.len() / 2, 4);
	}
}
