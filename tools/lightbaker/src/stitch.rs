//==============================================================================
//! 이음매 맞추기. (매끈하게 이어진 면을 UV 조각 둘이 나눠 가진 모서리에서 밝기가 튀지 않게, 유니티의 Stitch Seams 자리)
//! - 이음매: 한 물체 안에서 자리와 노멀이 같은 모서리를 두 세모가 나눠 가졌는데 라이트맵 UV 가 다른 짝이다. 노멀이 다른 각진 모서리와 물체 사이는 건드리지 않는다.
//! - 푸는 법: 모서리를 따라 점을 찍고, 점마다 두 쪽의 쌍선형 읽기 값이 같다는 식 하나와 텍셀마다 원래 값을 지킨다는 식 하나를 최소 제곱으로 푼다.
//!   모르는 수는 모서리의 쌍선형 읽기에 드는 텍셀이 원래 값에서 벗어나는 만큼이다. 정규 방정식을 켤레 기울기법으로 채널마다 푼다. (대각 앞조건, 64 비트)
//!   근거: 실반 2015 "Fixing texture seams with linear least-squares" https://www.sebastiansylvan.com/post/LeastSquaresTextureSeams/ (식 둘과 여백의 작은 무게),
//!   헤스테네스와 슈티펠 1952 "Methods of Conjugate Gradients for Solving Linear Systems" https://nvlpubs.nist.gov/nistpubs/jres/049/jresv49n6p409_A1b.pdf (켤레 기울기법)
//! - 원래 값을 지키는 무게는 면이 텍셀을 덮은 몫이다. 여백의 텍셀은 이웃에서 번진 짐작이고, 조금 걸친 텍셀은 덮은 쪽에 치우친 평균이라 모서리의 어긋남이 거기서 온다. 다른 물체의 텍셀과 그 곁은 움직이지 않는다.
//! - 벽 속에 묻힌 점은 식에서 뺀다. (벽 밑을 지나는 이음매로 두 방의 빛이 섞이지 않는다)
//! - 모서리 한쪽이 둘로 갈린 것(T 꼴)은 짝이 아니다. 두 쪽의 끝점이 모두 같아야 한다.
//! - 식의 차례가 정해져 있고 물체 하나는 스레드 하나로 풀어 스레드 수와 상관없이 같은 값이 나온다.
//==============================================================================
use crate::atlas::Placement;
use crate::bake::run_parallel;
use crate::sampling::{read_stratified_pair, sample_cosine, Random};
use crate::scene::{transform_normal, transform_point, SceneMesh};
use crate::surface::Surface;
use crate::vector::Vector;
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 이어진 것으로 보는 노멀 사이 각의 코사인. (2 도, 여덟 비트로 줄인 노멀의 어긋남까지)
const SMOOTH_NORMAL_COSINE: f32 = 0.999_39;
/// 같은 자리로 보는 거리. (모형 크기의 몫)
const WELD_SHARE: f32 = 1e-5;
/// 같은 UV 로 보는 거리. (텍셀)
const SAME_UV_DISTANCE: f64 = 1e-3;
/// 모서리의 텍셀 하나마다의 점 수.
const POINTS_PER_TEXEL: f64 = 3.0;
/// 묻혔는지 보는 광선 수.
const BURIED_RAY_COUNT: u32 = 16;
/// 모서리 길이 텍셀 하나가 두 쪽을 같게 당기는 무게. (면이 다 덮은 텍셀 하나가 원래 값을 지키는 무게가 1)
const SEAM_WEIGHT: f64 = 8.0;
/// 여백 텍셀이 번진 값을 지키는 무게. (면이 조금 걸친 텍셀은 덮은 몫만큼 1 쪽으로 오른다)
const PADDING_WEIGHT: f64 = 0.03;
/// 켤레 기울기법을 멈추는 남은 몫과 되풀이의 상한.
const RESIDUAL_SHARE: f64 = 1e-7;
const ITERATION_LIMIT: usize = 500;
/// 함께 푸는 채널 수. (색 셋과 방향 셋)
const CHANNEL_COUNT: usize = 6;

/// 채널마다의 값.
type Channels = [f64; CHANNEL_COUNT];

//==============================================================================
/// 이음매 하나. (두 쪽의 시작끼리, 끝끼리 월드의 같은 자리다)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct SeamEdge {
	/// 쪽마다 시작과 끝의 텍셀 자리.
	pub sides: [[[f64; 2]; 2]; 2],
	/// 시작과 끝의 월드 자리와 노멀.
	pub positions: [Vector; 2],
	pub normals: [Vector; 2],
}

/// 세모 하나가 쓰는 모서리. (자리 번호가 작은 쪽이 시작)
#[derive(Clone, Copy)]
struct EdgeUse {
	key: (u32, u32),
	vertices: [u32; 2],
}

//==============================================================================
/// 자리가 같은 꼭짓점에 같은 번호 주기. (어긋남이 칸의 경계에 걸쳐도 놓치지 않게 닿는 칸을 모두 본다)
//==============================================================================
fn weld_positions(positions: &[Vector]) -> Vec<u32> {
	let (minimum, maximum) = positions.iter().fold((Vector::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vector::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY)), |(minimum, maximum), position| (minimum.minimum(*position), maximum.maximum(*position)));
	let tolerance = ((maximum - minimum).length() * WELD_SHARE).max(1e-9);
	let read_cell = |position: Vector| (position - minimum).to_array().map(|value| (value / (tolerance * 4.0)).floor() as i64);
	let reach = Vector::new(tolerance, tolerance, tolerance);
	let mut table: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
	let mut welded: Vec<u32> = Vec::with_capacity(positions.len());
	for (index, position) in positions.iter().enumerate() {
		let (low, high) = (read_cell(*position - reach), read_cell(*position + reach));
		let mut found: Option<u32> = None;
		for x in low[0]..=high[0] {
			for y in low[1]..=high[1] {
				for z in low[2]..=high[2] {
					for candidate in table.get(&[x, y, z]).into_iter().flatten() {
						if (positions[*candidate as usize] - *position).length() <= tolerance && found.is_none_or(|found| *candidate < found) {
							found = Some(*candidate);
						}
					}
				}
			}
		}
		if found.is_none() {
			table.entry(read_cell(*position)).or_default().push(index as u32);
		}
		welded.push(found.unwrap_or(index as u32));
	}
	welded
}

//==============================================================================
/// 물체 하나의 이음매 찾기. (모서리 번호 차례)
//==============================================================================
pub fn find_seams(mesh: &SceneMesh, matrix: &[f64; 16], placement: &Placement) -> Vec<SeamEdge> {
	let welded = weld_positions(&mesh.positions);
	let read_texel = |vertex: u32| -> [f64; 2] { std::array::from_fn(|axis| mesh.uv1[vertex as usize][axis] as f64 * placement.scale[axis] as f64 + placement.offset[axis] as f64) };
	let mut use_list: Vec<EdgeUse> = Vec::new();
	for triangle in mesh.indices.chunks_exact(3) {
		// 텍셀을 덮지 않는 세모는 굽지 않은 자리를 읽는다.
		let points = [0, 1, 2].map(|corner| read_texel(triangle[corner]));
		if ((points[1][0] - points[0][0]) * (points[2][1] - points[0][1]) - (points[2][0] - points[0][0]) * (points[1][1] - points[0][1])).abs() < 1e-9 {
			continue;
		}
		for corner in 0..3 {
			let vertices = [triangle[corner], triangle[(corner + 1) % 3]];
			let (first, second) = (welded[vertices[0] as usize], welded[vertices[1] as usize]);
			if first == second {
				continue;
			}
			use_list.push(if first < second { EdgeUse { key: (first, second), vertices } } else { EdgeUse { key: (second, first), vertices: [vertices[1], vertices[0]] } });
		}
	}
	use_list.sort_by_key(|edge_use| edge_use.key);
	let read_normal = |vertex: u32| transform_normal(matrix, mesh.normals[vertex as usize]);
	let mut seam_list = Vec::new();
	for group in use_list.chunk_by(|first, second| first.key == second.key) {
		// 노멀과 UV 가 모두 같은 것은 한 번만 센다.
		let mut side_list: Vec<([[f64; 2]; 2], [Vector; 2], [u32; 2])> = Vec::new();
		for edge_use in group {
			let texels = edge_use.vertices.map(read_texel);
			let normals = edge_use.vertices.map(read_normal);
			let mut is_known = false;
			let first_seam = seam_list.len();
			for (other_texels, other_normals, other_vertices) in &side_list {
				if (0..2).any(|end| normals[end].dot(other_normals[end]) < SMOOTH_NORMAL_COSINE) {
					continue;
				}
				if (0..2).all(|end| (0..2).all(|axis| (texels[end][axis] - other_texels[end][axis]).abs() < SAME_UV_DISTANCE)) {
					is_known = true;
					break;
				}
				seam_list.push(SeamEdge { sides: [*other_texels, texels], positions: other_vertices.map(|vertex| transform_point(matrix, mesh.positions[vertex as usize])), normals: *other_normals });
			}
			if is_known {
				seam_list.truncate(first_seam);
				continue;
			}
			side_list.push((texels, normals, edge_use.vertices));
		}
	}
	seam_list
}

//==============================================================================
/// 이음매를 따라 찍은 점 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct SeamPoint {
	/// 두 쪽의 텍셀 자리.
	pub texels: [[f64; 2]; 2],
	pub position: Vector,
	pub normal: Vector,
	/// 점이 맡은 모서리의 길이. (텍셀)
	pub length: f64,
}

//==============================================================================
/// 이음매에 고르게 점 찍기. (긴 쪽의 텍셀 하나마다 셋)
//==============================================================================
pub fn read_seam_points(seam_list: &[SeamEdge]) -> Vec<SeamPoint> {
	let mut point_list = Vec::new();
	for seam in seam_list {
		let length = seam.sides.map(|side| ((side[1][0] - side[0][0]).powi(2) + (side[1][1] - side[0][1]).powi(2)).sqrt());
		let length = length[0].max(length[1]);
		let count = (length * POINTS_PER_TEXEL).ceil().max(1.0) as usize;
		for index in 0..count {
			let amount = (index as f64 + 0.5) / count as f64;
			let texels = seam.sides.map(|side| std::array::from_fn(|axis| side[0][axis] + (side[1][axis] - side[0][axis]) * amount));
			let position = seam.positions[0] + (seam.positions[1] - seam.positions[0]) * amount as f32;
			let normal = (seam.normals[0] * (1.0 - amount as f32) + seam.normals[1] * amount as f32).normalize();
			point_list.push(SeamPoint { texels, position, normal, length: length / count as f64 });
		}
	}
	point_list
}

//==============================================================================
/// 벽 속에 묻힌 점 빼기. (둘레를 본 광선의 반 넘게가 뒷면을 맞으면 묻힌 것이다, 텍셀을 버리는 것과 같은 잣대)
//==============================================================================
pub fn remove_buried_points(surface: &Surface, point_list: Vec<SeamPoint>, thread_count: usize) -> Vec<SeamPoint> {
	let is_buried_list = run_parallel(point_list.len(), thread_count, |index| {
		let point = &point_list[index];
		let origin = point.position + point.normal * surface.ray_offset;
		let backface_count = (0..BURIED_RAY_COUNT).filter(|ray_index| surface.trace_path(origin, sample_cosine(point.normal, read_stratified_pair(*ray_index, BURIED_RAY_COUNT, [0.0; 2])), 0, &mut Random::new(0)).is_backface).count();
		backface_count as u32 * 2 > BURIED_RAY_COUNT
	});
	point_list.into_iter().zip(is_buried_list).filter(|(_, is_buried)| !is_buried).map(|(point, _)| point).collect()
}

//==============================================================================
/// 쌍선형 읽기에 드는 텍셀 넷과 몫. (텍셀 가운데가 0.5, 끝에서는 끝 텍셀을 되풀이한다)
//==============================================================================
pub fn read_bilinear_texels(size: u32, texel: [f64; 2]) -> [(usize, f64); 4] {
	let (x, y) = (texel[0] - 0.5, texel[1] - 0.5);
	let (blend_x, blend_y) = (x - x.floor(), y - y.floor());
	let clamp = |value: f64| value.clamp(0.0, size as f64 - 1.0) as usize;
	let (columns, rows) = ([clamp(x.floor()), clamp(x.floor() + 1.0)], [clamp(y.floor()), clamp(y.floor() + 1.0)]);
	std::array::from_fn(|index| {
		let (column, row) = (index % 2, index / 2);
		(rows[row] * size as usize + columns[column], if column == 0 { 1.0 - blend_x } else { blend_x } * if row == 0 { 1.0 - blend_y } else { blend_y })
	})
}

/// 점 하나의 식. (두 쪽의 쌍선형 읽기의 차이, 움직이는 텍셀의 번호와 계수)
struct SeamEquation {
	entry_list: [(u32, f64); 8],
	entry_count: usize,
	weight: f64,
	/// 원래 값의 차이.
	difference: Channels,
}

//==============================================================================
/// 이음매를 맞춘 결과.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct StitchResult {
	/// 바뀐 텍셀 번호와 새 색과 새 방향.
	pub texel_list: Vec<(usize, [f32; 3], [f32; 3])>,
	/// 맞추기 앞과 뒤의 색 차이의 제곱을 길이로 더한 것과 그 길이. (진행을 알리는 데)
	pub squared_difference: [f64; 2],
	pub length: f64,
}

//==============================================================================
/// 물체 하나의 이음매 맞추기. (color_list 와 direction_list 는 여백까지 번진 뒤의 한 장이고, 방향을 굽지 않았으면 direction_list 는 빈 것이다)
/// - covered_share_list 는 텍셀마다 면이 덮은 몫(여백은 0), object_list 는 텍셀마다의 물체다. (없으면 u32::MAX)
//==============================================================================
pub fn stitch_texels(size: u32, point_list: &[SeamPoint], object_index: u32, object_list: &[u32], covered_share_list: &[f32], color_list: &[[f32; 3]], direction_list: &[[f32; 3]]) -> StitchResult {
	let read_channels = |texel: usize| -> Channels {
		let direction = direction_list.get(texel).copied().unwrap_or_default();
		std::array::from_fn(|channel| if channel < 3 { color_list[texel][channel] as f64 } else { direction[channel - 3] as f64 })
	};
	// 움직여도 되는 텍셀. (제 물체의 것이거나, 둘레에 다른 물체가 없는 여백)
	let is_movable = |texel: usize| -> bool {
		if object_list[texel] != u32::MAX {
			return object_list[texel] == object_index;
		}
		let (column, row) = ((texel % size as usize) as i64, (texel / size as usize) as i64);
		(-1..=1).all(|offset_row| (-1..=1).all(|offset_column| {
			let (column, row) = (column + offset_column, row + offset_row);
			if column < 0 || row < 0 || column >= size as i64 || row >= size as i64 {
				return true;
			}
			let owner = object_list[(row * size as i64 + column) as usize];
			owner == u32::MAX || owner == object_index
		}))
	};
	// 식 짓기.
	let mut variable_table: HashMap<usize, Option<u32>> = HashMap::new();
	let mut texel_list: Vec<usize> = Vec::new();
	let mut equation_list: Vec<SeamEquation> = Vec::with_capacity(point_list.len());
	for point in point_list {
		let mut equation = SeamEquation { entry_list: [(0, 0.0); 8], entry_count: 0, weight: point.length * SEAM_WEIGHT, difference: [0.0; CHANNEL_COUNT] };
		for (side, sign) in [(0, 1.0), (1, -1.0)] {
			for (texel, share) in read_bilinear_texels(size, point.texels[side]) {
				if share == 0.0 {
					continue;
				}
				for (difference, value) in equation.difference.iter_mut().zip(read_channels(texel)) {
					*difference += value * share * sign;
				}
				let variable = *variable_table.entry(texel).or_insert_with(|| {
					if !is_movable(texel) {
						return None;
					}
					texel_list.push(texel);
					Some(texel_list.len() as u32 - 1)
				});
				if let Some(variable) = variable {
					equation.entry_list[equation.entry_count] = (variable, share * sign);
					equation.entry_count += 1;
				}
			}
		}
		equation_list.push(equation);
	}
	let keep_list: Vec<f64> = texel_list.iter().map(|texel| PADDING_WEIGHT + (1.0 - PADDING_WEIGHT) * covered_share_list[*texel] as f64).collect();
	let offset_list = solve_offsets(&equation_list, &keep_list);

	// 새 값. (밝기는 0 아래로 내려가지 않고, 방향의 길이는 1 을 넘지 않는다)
	let mut result = StitchResult::default();
	let mut value_table: HashMap<usize, [f32; 3]> = HashMap::new();
	for (texel, offset) in texel_list.iter().zip(&offset_list) {
		let value: Channels = std::array::from_fn(|channel| read_channels(*texel)[channel] + offset[channel]);
		let color: [f32; 3] = std::array::from_fn(|channel| value[channel].max(0.0) as f32);
		let direction = Vector::from_array([value[3], value[4], value[5]]);
		value_table.insert(*texel, color);
		result.texel_list.push((*texel, color, if direction.length() > 1.0 { direction.normalize() } else { direction }.to_array()));
	}
	for (point, equation) in point_list.iter().zip(&equation_list) {
		let read_color = |side: usize, channel: usize| read_bilinear_texels(size, point.texels[side]).iter().map(|(texel, share)| value_table.get(texel).unwrap_or(&color_list[*texel])[channel] as f64 * share).sum::<f64>();
		for channel in 0..3 {
			result.squared_difference[0] += equation.difference[channel].powi(2) * point.length;
			result.squared_difference[1] += (read_color(0, channel) - read_color(1, channel)).powi(2) * point.length;
		}
		result.length += point.length;
	}
	result
}

//==============================================================================
/// 최소 제곱의 정규 방정식을 켤레 기울기법으로 풀기. (텍셀마다 원래 값에서 벗어나는 만큼, 대각 앞조건)
//==============================================================================
fn solve_offsets(equation_list: &[SeamEquation], keep_list: &[f64]) -> Vec<Channels> {
	let count = keep_list.len();
	let mut diagonal_list = keep_list.to_vec();
	let mut residual_list: Vec<Channels> = vec![[0.0; CHANNEL_COUNT]; count];
	for equation in equation_list {
		for (variable, share) in &equation.entry_list[..equation.entry_count] {
			diagonal_list[*variable as usize] += equation.weight * share * share;
			for (residual, difference) in residual_list[*variable as usize].iter_mut().zip(equation.difference) {
				*residual -= equation.weight * share * difference;
			}
		}
	}
	let read_dot = |first_list: &[Channels], second_list: &[Channels]| {
		let mut sum: Channels = [0.0; CHANNEL_COUNT];
		for (first, second) in first_list.iter().zip(second_list) {
			for channel in 0..CHANNEL_COUNT {
				sum[channel] += first[channel] * second[channel];
			}
		}
		sum
	};
	let mut offset_list: Vec<Channels> = vec![[0.0; CHANNEL_COUNT]; count];
	let mut scaled_list: Vec<Channels> = residual_list.iter().zip(&diagonal_list).map(|(residual, diagonal)| residual.map(|value| value / diagonal)).collect();
	let mut search_list = scaled_list.clone();
	let mut product_list: Vec<Channels> = vec![[0.0; CHANNEL_COUNT]; count];
	let mut energy = read_dot(&residual_list, &scaled_list);
	let limit = energy.map(|energy| energy * RESIDUAL_SHARE * RESIDUAL_SHARE);
	for _ in 0..ITERATION_LIMIT {
		if (0..CHANNEL_COUNT).all(|channel| energy[channel] <= limit[channel]) {
			break;
		}
		for ((product, search), keep) in product_list.iter_mut().zip(&search_list).zip(keep_list) {
			*product = search.map(|value| value * keep);
		}
		for equation in equation_list {
			let mut sum: Channels = [0.0; CHANNEL_COUNT];
			for (variable, share) in &equation.entry_list[..equation.entry_count] {
				for (sum, search) in sum.iter_mut().zip(search_list[*variable as usize]) {
					*sum += search * share;
				}
			}
			for (variable, share) in &equation.entry_list[..equation.entry_count] {
				for (product, sum) in product_list[*variable as usize].iter_mut().zip(sum) {
					*product += equation.weight * share * sum;
				}
			}
		}
		// 다 풀린 채널은 멈춰 둔다. (0 으로 나누지 않는다)
		let curvature = read_dot(&search_list, &product_list);
		let step: Channels = std::array::from_fn(|channel| if energy[channel] > limit[channel] && curvature[channel] > 0.0 { energy[channel] / curvature[channel] } else { 0.0 });
		for index in 0..count {
			for channel in 0..CHANNEL_COUNT {
				offset_list[index][channel] += step[channel] * search_list[index][channel];
				residual_list[index][channel] -= step[channel] * product_list[index][channel];
				scaled_list[index][channel] = residual_list[index][channel] / diagonal_list[index];
			}
		}
		let next_energy = read_dot(&residual_list, &scaled_list);
		let turn: Channels = std::array::from_fn(|channel| if energy[channel] > 0.0 { next_energy[channel] / energy[channel] } else { 0.0 });
		energy = next_energy;
		for (search, scaled) in search_list.iter_mut().zip(&scaled_list) {
			for channel in 0..CHANNEL_COUNT {
				search[channel] = scaled[channel] + turn[channel] * search[channel];
			}
		}
	}
	offset_list
}

#[cfg(test)]
mod tests {
	use super::*;

	const SIZE: u32 = 32;
	const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

	//==============================================================================
	/// x = 1 에서 이어지는 바닥 두 장. (왼쪽은 x 0 ~ 1, 오른쪽은 x 1 ~ 2, z 는 0 ~ 1, UV 는 텍셀로 준 네모의 왼쪽 아래와 한 변)
	//==============================================================================
	fn create_floor(squares: [([f32; 2], f32); 2], right_normal: Vector) -> SceneMesh {
		let mut mesh = SceneMesh::default();
		for (index, (corner, side)) in squares.into_iter().enumerate() {
			for (x, z) in [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)] {
				mesh.positions.push(Vector::new(index as f32 + x, 0.0, z));
				mesh.normals.push(if index == 0 { Vector::new(0.0, 1.0, 0.0) } else { right_normal });
				mesh.uv1.push([corner[0] + x * side, corner[1] + z * side]);
			}
			mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|corner| index as u32 * 4 + corner));
		}
		mesh
	}

	//==============================================================================
	/// 텍셀을 그대로 쓰는 자리.
	//==============================================================================
	fn create_placement() -> Placement {
		Placement { atlas_index: 0, column: 0, row: 0, width: SIZE, height: SIZE, scale: [1.0; 2], offset: [0.0; 2] }
	}

	//==============================================================================
	/// 텍셀마다의 물체와 덮은 몫과 색. (네모 안의 텍셀은 물체 0, 여백은 색만 있다)
	//==============================================================================
	fn create_texels(squares: [([f32; 2], f32); 2], read_color: impl Fn(usize, [f32; 2]) -> f32) -> (Vec<u32>, Vec<f32>, Vec<[f32; 3]>) {
		let count = (SIZE * SIZE) as usize;
		let (mut object_list, mut covered_share_list, mut color_list) = (vec![u32::MAX; count], vec![0.0; count], vec![[0.0; 3]; count]);
		for texel in 0..count {
			let center = [(texel % SIZE as usize) as f32 + 0.5, (texel / SIZE as usize) as f32 + 0.5];
			for (index, (corner, side)) in squares.into_iter().enumerate() {
				let local = [(center[0] - corner[0]) / side, (center[1] - corner[1]) / side];
				let share: f32 = (0..2).map(|axis| ((center[axis] + 0.5).min(corner[axis] + side) - (center[axis] - 0.5).max(corner[axis])).clamp(0.0, 1.0)).product();
				if share > 0.0 {
					object_list[texel] = 0;
					covered_share_list[texel] = share;
				}
				if (0..2).all(|axis| center[axis] > corner[axis] - 1.6 && center[axis] < corner[axis] + side + 1.6) {
					color_list[texel] = [read_color(index, [index as f32 + local[0], local[1]]); 3];
				}
			}
		}
		(object_list, covered_share_list, color_list)
	}

	//==============================================================================
	/// 점마다 두 쪽의 값.
	//==============================================================================
	fn read_sides(point_list: &[SeamPoint], color_list: &[[f32; 3]]) -> Vec<[f64; 2]> {
		point_list.iter().map(|point| point.texels.map(|texel| read_bilinear_texels(SIZE, texel).iter().map(|(index, share)| color_list[*index][0] as f64 * share).sum())).collect()
	}

	//==============================================================================
	/// 이음매로 보는 것과 보지 않는 것.
	//==============================================================================
	#[test]
	fn smooth_edges_with_split_uvs_are_seams() {
		let up = Vector::new(0.0, 1.0, 0.0);
		let split = [([2.0, 4.0], 8.0), ([16.0, 4.0], 8.0)];
		let seam_list = find_seams(&create_floor(split, up), &IDENTITY, &create_placement());
		assert_eq!(seam_list.len(), 1);
		let mut sides = seam_list[0].sides;
		sides.sort_by(|first, second| first[0][0].total_cmp(&second[0][0]));
		assert_eq!((sides[0][0][0], sides[0][1][0], sides[1][0][0], sides[1][1][0]), (10.0, 10.0, 16.0, 16.0));
		assert!(sides[0][0][1] == sides[1][0][1] && sides[0][1][1] == sides[1][1][1], "두 쪽의 끝점이 월드의 같은 자리다");
		// 노멀이 꺾인 모서리, UV 까지 이어진 모서리는 이음매가 아니다. 노멀이 1 도 어긋난 것은 이어진 것이다.
		assert!(find_seams(&create_floor(split, Vector::new(0.6, 0.8, 0.0)), &IDENTITY, &create_placement()).is_empty());
		assert!(find_seams(&create_floor([([2.0, 4.0], 8.0), ([10.0, 4.0], 8.0)], up), &IDENTITY, &create_placement()).is_empty());
		assert_eq!(find_seams(&create_floor(split, Vector::new(1f32.to_radians().sin(), 1f32.to_radians().cos(), 0.0)), &IDENTITY, &create_placement()).len(), 1);
		// 자리가 조금 어긋난 꼭짓점도 같은 자리로 본다. (칸의 어디에 걸쳐도)
		for step in 0..40 {
			let mut mesh = create_floor(split, up);
			for position in &mut mesh.positions[4..] {
				position.z += 1e-5;
			}
			for position in &mut mesh.positions {
				position.x += step as f32 * 3.7e-6;
			}
			assert_eq!(find_seams(&mesh, &IDENTITY, &create_placement()).len(), 1, "{}", step);
		}
	}

	//==============================================================================
	/// 손으로 푼 답. (왼쪽 1, 오른쪽 0 이고 모서리가 텍셀의 경계인 바닥)
	/// - 모서리의 값은 안쪽 텍셀과 여백 텍셀의 반씩이다. 길이마다 텍셀 넷(지키는 무게 1, 0.03, 1, 0.03)의 계수가 모두 1/2 이라
	///   남는 차이는 1 / (1 + 무게 x 합(계수^2 / 지키는 무게)) = 1 / (1 + 8 x 0.25 x (1 + 1 / 0.03) x 2) 이고 두 쪽은 1/2 에서 만난다.
	//==============================================================================
	#[test]
	fn constant_sides_meet_in_the_middle() {
		let squares = [([2.0, 4.0], 12.0), ([18.0, 4.0], 12.0)];
		let point_list = read_seam_points(&find_seams(&create_floor(squares, Vector::new(0.0, 1.0, 0.0)), &IDENTITY, &create_placement()));
		let (object_list, covered_share_list, mut color_list) = create_texels(squares, |index, _| 1.0 - index as f32);
		let result = stitch_texels(SIZE, &point_list, 0, &object_list, &covered_share_list, &color_list, &[]);
		for (texel, color, _) in &result.texel_list {
			color_list[*texel] = *color;
		}
		let expected = 1.0 / (1.0 + SEAM_WEIGHT * 0.5 * (1.0 + 1.0 / PADDING_WEIGHT));
		let side_list = read_sides(&point_list, &color_list);
		let middle = side_list[side_list.len() / 2];
		println!("1 과 0 으로 끊긴 모서리의 차이: 1 → {:.5} (손셈 {:.5}), 두 쪽 {:?}", (middle[0] - middle[1]).abs(), expected, middle);
		assert!(((middle[0] - middle[1]).abs() / expected - 1.0).abs() < 0.02, "{:?} {}", middle, expected);
		assert!((middle[0] + middle[1] - 1.0).abs() < 1e-3);
		// 모서리의 끝은 바깥 텍셀을 당기는 점이 적어 조금 더 남는다.
		assert!(side_list.iter().all(|sides| (sides[0] - sides[1]).abs() < 0.04), "{:?}", side_list);
		assert!((result.squared_difference[0] / result.length - 3.0).abs() < 1e-9 && result.squared_difference[1] < result.squared_difference[0] * 1e-3);
		// 안쪽 텍셀은 조금만 움직이고 여백이 거의 다 맞춘다.
		assert!(result.texel_list.iter().filter(|(texel, ..)| object_list[*texel] == 0).all(|(_, color, _)| (color[0] - color[0].round()).abs() < 0.05));
	}

	//==============================================================================
	/// 해상도와 자리가 다른 두 쪽, 이미 이어진 값, 음수와 다른 물체.
	//==============================================================================
	#[test]
	fn different_resolutions_are_stitched_and_continuous_values_stay() {
		let squares = [([2.0, 4.0], 8.0), ([16.3, 5.2], 4.6)];
		let point_list = read_seam_points(&find_seams(&create_floor(squares, Vector::new(0.0, 1.0, 0.0)), &IDENTITY, &create_placement()));
		let read_worst = |color_list: &[[f32; 3]]| read_sides(&point_list, color_list).iter().map(|sides| (sides[0] - sides[1]).abs()).fold(0.0, f64::max);
		// 다른 기울기와 층. (왼쪽 1 + 0.3 z, 오른쪽 0.6 - 0.2 z)
		let (object_list, covered_share_list, mut color_list) = create_texels(squares, |index, position| if index == 0 { 1.0 + 0.3 * position[1] } else { 0.6 - 0.2 * position[1] });
		let before = read_worst(&color_list);
		for (texel, color, _) in stitch_texels(SIZE, &point_list, 0, &object_list, &covered_share_list, &color_list, &[]).texel_list {
			color_list[texel] = color;
		}
		let after = read_worst(&color_list);
		println!("해상도가 다른 두 쪽의 가장 큰 차이: {:.4} → {:.4}", before, after);
		assert!(before > 0.85 && after < 0.04, "{} {}", before, after);
		// 두 쪽이 같은 일차식이면 쌍선형 읽기가 이미 같다. 고른 값은 비트까지 그대로다.
		for (gradient, limit) in [([0.3, -0.2], 2e-6), ([0.0, 0.0], 0.0)] {
			let (object_list, covered_share_list, color_list) = create_texels(squares, |_, position| 0.8 + gradient[0] * position[0] + gradient[1] * position[1]);
			let result = stitch_texels(SIZE, &point_list, 0, &object_list, &covered_share_list, &color_list, &color_list);
			assert!(!result.texel_list.is_empty());
			for (texel, color, direction) in &result.texel_list {
				assert!((0..3).all(|channel| (color[channel] - color_list[*texel][channel]).abs() <= limit), "{:?} {:?}", color, color_list[*texel]);
				assert!(limit > 0.0 || Vector::from_array(direction.map(|value| value as f64)).length() <= 1.000_001);
			}
		}
		// 거친 값에서도 음수가 나오지 않는다.
		let (object_list, covered_share_list, _) = create_texels(squares, |_, _| 0.0);
		let mut random = Random::new(3);
		let color_list: Vec<[f32; 3]> = (0..SIZE * SIZE).map(|_| [if random.next() < 0.5 { 0.0 } else { random.next() * 40.0 }; 3]).collect();
		let result = stitch_texels(SIZE, &point_list, 0, &object_list, &covered_share_list, &color_list, &[]);
		assert!(result.texel_list.iter().all(|(_, color, _)| color.iter().all(|value| value.is_finite() && *value >= 0.0)));
		assert!(result.squared_difference[1] < result.squared_difference[0] * 0.05, "{:?}", result.squared_difference);
		// 다른 물체의 텍셀과 그 곁은 움직이지 않는다.
		let mut object_list = object_list;
		let neighbor = 7 * SIZE as usize + 11;
		object_list[neighbor] = 1;
		let result = stitch_texels(SIZE, &point_list, 0, &object_list, &covered_share_list, &color_list, &[]);
		assert!(result.texel_list.iter().all(|(texel, ..)| object_list[*texel] == 0 || (*texel % SIZE as usize).abs_diff(11) > 1 || (*texel / SIZE as usize).abs_diff(7) > 1));
	}
}
