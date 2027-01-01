//==============================================================================
//! 라이트맵 UV 펼치기. (두 번째 UV 가 없는 모형, 유니티 Generate Lightmap UVs, 언리얼 Generate Lightmap UVs 자리)
//! - 1. 조각 나누기: 자리가 같은 꼭짓점을 잇고, 넓은 세모부터 씨앗으로 삼아 이웃한 세모를 붙인다. 세모의 노멀이 조각의 평균 노멀에서 40 도 넘게 벗어나면 붙이지 않는다.
//!   (평면 투영의 늘어남이 1 / cos 40 도, 곧 1.3 배를 넘지 않는다)
//! - 2. 평면 투영: 조각의 평균 노멀에 수직인 평면에 눕히고, 두르는 네모가 가장 작은 각도로 돌린다. 투영이 스스로 겹친 세모(나선처럼 말린 것)는 떼어 새 조각으로 만든다.
//! - 3. 선반 채우기: 높은 조각부터 왼쪽에서 오른쪽으로 놓고, 다 차면 위로 새 줄을 연다. 온 네모가 정사각형에 가장 가까운 너비를 고른다. 조각 둘레에는 여백을 둔다.
//! - 조각의 자리와 크기는 텍셀에 맞춘다. (한 텍셀이 두 조각에 걸치지 않는다) 조각의 경계에 있는 꼭짓점은 조각마다 갈라진다. 세모의 차례와 세모 안 꼭짓점의 차례는 그대로다.
//! - 새 의존 없이 공개된 방법으로 직접 짰다. (노멀로 영역 키우기와 평면 투영, 선반 채우기)
//==============================================================================
use crate::math;
use crate::vector::Vector;
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 조각의 평균 노멀에서 벗어날 수 있는 각의 코사인. (40 도)
const CHART_NORMAL_COSINE: f32 = 0.766_044_4;
/// 네모를 돌려 보는 각도 수. (0 도에서 90 도 앞까지)
const ROTATION_STEP_COUNT: usize = 30;
/// 겹침을 보는 판의 텍셀 하나마다의 칸 수와 판 한 변의 상한.
const OVERLAP_CELLS_PER_TEXEL: f32 = 2.0;
const OVERLAP_MAXIMUM_SIZE: usize = 1024;

//==============================================================================
/// 펼친 결과.
//==============================================================================
#[derive(Clone, Debug)]
pub struct UnwrappedLayout {
	/// 새 꼭짓점마다 원래 꼭짓점 번호.
	pub source_vertices: Vec<u32>,
	/// 새 꼭짓점마다 라이트맵 UV. (온 네모가 0 ~ 1)
	pub uv1: Vec<[f32; 2]>,
	/// 세모마다 새 꼭짓점 번호 셋. (원래 차례)
	pub indices: Vec<u32>,
	/// 온 네모의 텍셀 수.
	pub width: u32,
	pub height: u32,
	pub chart_count: usize,
}

/// 조각 하나.
struct Chart {
	triangle_list: Vec<usize>,
	/// 세모마다 투영한 자리 셋. (텍셀, 조각의 왼쪽 아래가 0)
	corner_list: Vec<[[f32; 2]; 3]>,
	/// 텍셀 수.
	width: u32,
	height: u32,
	/// 온 네모 안의 자리.
	column: u32,
	row: u32,
}

//==============================================================================
/// 자리가 같은 꼭짓점에 같은 번호 주기.
//==============================================================================
fn weld_positions(positions: &[Vector]) -> Vec<u32> {
	let (minimum, maximum) = positions.iter().fold((Vector::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vector::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY)), |(minimum, maximum), position| (minimum.minimum(*position), maximum.maximum(*position)));
	let cell = ((maximum - minimum).length() * 1e-5).max(1e-9);
	let mut table: HashMap<[i64; 3], u32> = HashMap::new();
	positions.iter().map(|position| {
		let key = (*position - minimum).to_array().map(|value| (value / cell).round() as i64);
		let next_index = table.len() as u32;
		*table.entry(key).or_insert(next_index)
	}).collect()
}

//==============================================================================
/// 이웃한 세모를 노멀로 묶기. (세모 번호의 묶음들)
//==============================================================================
fn grow_charts(indices: &[u32], welded: &[u32], triangle_normals: &[Vector], triangle_areas: &[f32], triangle_list: &[usize]) -> Vec<Vec<usize>> {
	// 모서리마다 그것을 나눠 가진 세모.
	let mut edge_table: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
	let read_edges = |triangle: usize| {
		let corner = |index: usize| welded[indices[triangle * 3 + index] as usize];
		[(corner(0), corner(1)), (corner(1), corner(2)), (corner(2), corner(0))].map(|(first, second)| (first.min(second), first.max(second)))
	};
	for triangle in triangle_list {
		for edge in read_edges(*triangle) {
			edge_table.entry(edge).or_default().push(*triangle);
		}
	}
	let mut order: Vec<usize> = triangle_list.to_vec();
	order.sort_by(|first, second| triangle_areas[*second].total_cmp(&triangle_areas[*first]).then(first.cmp(second)));
	let mut is_assigned: HashMap<usize, bool> = triangle_list.iter().map(|triangle| (*triangle, false)).collect();
	let mut chart_list = Vec::new();
	for seed in order {
		if is_assigned[&seed] {
			continue;
		}
		is_assigned.insert(seed, true);
		let mut chart = vec![seed];
		let mut normal_sum = triangle_normals[seed] * triangle_areas[seed].max(1e-20);
		let mut position = 0;
		while position < chart.len() {
			for edge in read_edges(chart[position]) {
				for neighbor in &edge_table[&edge] {
					if is_assigned[neighbor] {
						continue;
					}
					// 넓이가 없는 세모는 노멀이 없으니 그대로 붙인다.
					let is_degenerate = triangle_areas[*neighbor] <= 0.0;
					if !is_degenerate && triangle_normals[*neighbor].dot(normal_sum.normalize()) < CHART_NORMAL_COSINE {
						continue;
					}
					is_assigned.insert(*neighbor, true);
					normal_sum += triangle_normals[*neighbor] * triangle_areas[*neighbor];
					chart.push(*neighbor);
				}
			}
			position += 1;
		}
		chart_list.push(chart);
	}
	chart_list
}

//==============================================================================
/// 평면에 눕혀 두르는 네모가 가장 작은 각도로 돌리기. (텍셀 단위, 왼쪽 아래가 0)
//==============================================================================
fn project_chart(positions: &[Vector], indices: &[u32], triangle_normals: &[Vector], triangle_areas: &[f32], triangle_list: &[usize], density: f32) -> (Vec<[[f32; 2]; 3]>, f32, f32) {
	let normal = triangle_list.iter().fold(Vector::ZERO, |sum, triangle| sum + triangle_normals[*triangle] * triangle_areas[*triangle].max(1e-20)).normalize();
	let (tangent, bitangent) = crate::sampling::create_basis(normal);
	let flat_list: Vec<[[f32; 2]; 3]> = triangle_list.iter().map(|triangle| [0, 1, 2].map(|corner| {
		let position = positions[indices[triangle * 3 + corner] as usize];
		[position.dot(tangent) * density, position.dot(bitangent) * density]
	})).collect();
	let mut best: Option<(f32, f32, [f32; 4])> = None; // 넓이, 각도, 네모.
	for step in 0..ROTATION_STEP_COUNT {
		let angle = step as f32 / ROTATION_STEP_COUNT as f32 * std::f32::consts::FRAC_PI_2;
		let (sine, cosine) = (math::sin(angle), math::cos(angle));
		let bounds = flat_list.iter().flatten().fold([f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY], |bounds, point| {
			let (x, y) = (point[0] * cosine - point[1] * sine, point[0] * sine + point[1] * cosine);
			[bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)]
		});
		let area = (bounds[2] - bounds[0]) * (bounds[3] - bounds[1]);
		// 조금 나은 것으로는 바꾸지 않는다. (축에 맞은 네모를 지킨다)
		if best.is_none_or(|(best_area, ..)| area < best_area * 0.999) {
			best = Some((area, angle, bounds));
		}
	}
	let (_, angle, bounds) = best.unwrap_or((0.0, 0.0, [0.0; 4]));
	let (sine, cosine) = (math::sin(angle), math::cos(angle));
	let is_turned = bounds[3] - bounds[1] > bounds[2] - bounds[0]; // 누운 네모로. (선반이 낮아진다)
	let corner_list = flat_list.iter().map(|corners| corners.map(|point| {
		let x = point[0] * cosine - point[1] * sine - bounds[0];
		let y = point[0] * sine + point[1] * cosine - bounds[1];
		if is_turned { [y, bounds[2] - bounds[0] - x] } else { [x, y] }
	})).collect();
	let (width, height) = (bounds[2] - bounds[0], bounds[3] - bounds[1]);
	if is_turned { (corner_list, height, width) } else { (corner_list, width, height) }
}

//==============================================================================
/// 스스로 겹친 세모 가려내기. (칸 가운데가 두 세모 안에 드는 판, 뒤에 온 세모와 뒤집힌 세모를 돌려준다)
//==============================================================================
fn find_overlaps(corner_list: &[[[f32; 2]; 3]], width: f32, height: f32) -> Vec<usize> {
	let scale = OVERLAP_CELLS_PER_TEXEL.min(OVERLAP_MAXIMUM_SIZE as f32 / width.max(height).max(1.0));
	let (column_count, row_count) = ((width * scale).ceil() as usize + 1, (height * scale).ceil() as usize + 1);
	let mut owner_list = vec![false; column_count * row_count];
	let mut overlap_list = Vec::new();
	for (triangle, corners) in corner_list.iter().enumerate() {
		let points = corners.map(|point| [point[0] * scale, point[1] * scale]);
		let area = (points[1][0] - points[0][0]) * (points[2][1] - points[0][1]) - (points[2][0] - points[0][0]) * (points[1][1] - points[0][1]);
		if area < 0.0 {
			overlap_list.push(triangle);
			continue;
		}
		if area < 1e-6 {
			continue;
		}
		let read_range = |axis: usize, count: usize| {
			let low = points.iter().map(|point| point[axis]).fold(f32::INFINITY, f32::min);
			let high = points.iter().map(|point| point[axis]).fold(f32::NEG_INFINITY, f32::max);
			(low.floor().max(0.0) as usize, (high.ceil().max(0.0) as usize).min(count - 1))
		};
		let (first_column, last_column) = read_range(0, column_count);
		let (first_row, last_row) = read_range(1, row_count);
		let mut cell_list = Vec::new();
		let mut overlap_count = 0;
		for row in first_row..=last_row {
			for column in first_column..=last_column {
				let point = [column as f32 + 0.5, row as f32 + 0.5];
				// 모서리에서 조금 안쪽만. (이웃한 세모가 나눠 가진 모서리는 겹침이 아니다)
				let is_inside = (0..3).all(|index| {
					let (first, second) = (points[index], points[(index + 1) % 3]);
					let edge = [second[0] - first[0], second[1] - first[1]];
					edge[0] * (point[1] - first[1]) - edge[1] * (point[0] - first[0]) > 0.01 * (edge[0] * edge[0] + edge[1] * edge[1]).sqrt()
				});
				if is_inside {
					cell_list.push(row * column_count + column);
					overlap_count += usize::from(owner_list[row * column_count + column]);
				}
			}
		}
		if overlap_count > 0 {
			overlap_list.push(triangle);
			continue;
		}
		for cell in cell_list {
			owner_list[cell] = true;
		}
	}
	overlap_list
}

//==============================================================================
/// 선반에 놓기. (너비를 정했을 때의 온 높이, 조각마다의 자리를 고친다)
//==============================================================================
fn pack_shelves(chart_list: &mut [Chart], order: &[usize], width: u32, padding: u32) -> u32 {
	let (mut column, mut row, mut shelf_height) = (padding, padding, 0);
	for index in order {
		let chart = &mut chart_list[*index];
		if column + chart.width + padding > width && column > padding {
			column = padding;
			row += shelf_height + padding;
			shelf_height = 0;
		}
		chart.column = column;
		chart.row = row;
		column += chart.width + padding;
		shelf_height = shelf_height.max(chart.height);
	}
	row + shelf_height + padding
}

//==============================================================================
/// 모형 펼치기. (density 는 모형 길이 1 마다의 텍셀 수, padding 은 조각 사이의 텍셀)
//==============================================================================
pub fn unwrap_mesh(positions: &[Vector], normals: &[Vector], indices: &[u32], density: f32, padding: u32) -> UnwrappedLayout {
	let welded = weld_positions(positions);
	let triangle_count = indices.len() / 3;
	let mut triangle_normals = Vec::with_capacity(triangle_count);
	let mut triangle_areas = Vec::with_capacity(triangle_count);
	for triangle in indices.chunks_exact(3) {
		let corner = |index: usize| positions[triangle[index] as usize];
		let cross = (corner(1) - corner(0)).cross(corner(2) - corner(0));
		let area = cross.length() * 0.5;
		triangle_areas.push(area);
		triangle_normals.push(if area > 0.0 { cross.normalize() } else { normals[triangle[0] as usize] });
	}

	// 조각마다 투영하고, 겹친 세모는 떼어 다시 묶는다.
	let mut pending_list = grow_charts(indices, &welded, &triangle_normals, &triangle_areas, &(0..triangle_count).collect::<Vec<usize>>());
	pending_list.reverse();
	let mut chart_list: Vec<Chart> = Vec::new();
	while let Some(mut triangle_list) = pending_list.pop() {
		let (mut corner_list, mut width, mut height) = project_chart(positions, indices, &triangle_normals, &triangle_areas, &triangle_list, density);
		let overlap_list = find_overlaps(&corner_list, width, height);
		if !overlap_list.is_empty() && overlap_list.len() < triangle_list.len() {
			let mut is_overlap = vec![false; triangle_list.len()];
			for index in overlap_list {
				is_overlap[index] = true;
			}
			let removed: Vec<usize> = triangle_list.iter().zip(&is_overlap).filter(|(_, is_overlap)| **is_overlap).map(|(triangle, _)| *triangle).collect();
			let kept: Vec<usize> = triangle_list.iter().zip(&is_overlap).filter(|(_, is_overlap)| !**is_overlap).map(|(triangle, _)| *triangle).collect();
			pending_list.extend(grow_charts(indices, &welded, &triangle_normals, &triangle_areas, &removed).into_iter().rev());
			// 남은 것이 떨어져 나뉘었을 수 있어 다시 묶는다. (한 덩이면 그대로 조각이다)
			let mut kept_list = grow_charts(indices, &welded, &triangle_normals, &triangle_areas, &kept);
			triangle_list = kept_list.remove(0);
			pending_list.extend(kept_list.into_iter().rev());
			(corner_list, width, height) = project_chart(positions, indices, &triangle_normals, &triangle_areas, &triangle_list, density);
		}
		// 텍셀 칸에 맞춘 크기. (반올림 몫만큼은 넘어도 올리지 않는다)
		chart_list.push(Chart { triangle_list, corner_list, width: ((width - 0.001).ceil().max(1.0)) as u32, height: ((height - 0.001).ceil().max(1.0)) as u32, column: 0, row: 0 });
	}

	// 선반 채우기. (온 네모의 긴 변이 가장 짧은 너비)
	let mut order: Vec<usize> = (0..chart_list.len()).collect();
	order.sort_by(|first, second| (chart_list[*second].height, chart_list[*second].width, *first).cmp(&(chart_list[*first].height, chart_list[*first].width, *second)));
	let area: f64 = chart_list.iter().map(|chart| (chart.width + padding) as f64 * (chart.height + padding) as f64).sum();
	let widest = chart_list.iter().map(|chart| chart.width).max().unwrap_or(1) + padding * 2;
	let mut best = (u32::MAX, widest);
	for step in 0..24 {
		let width = ((area.sqrt() * (0.8 + step as f64 * 0.05)).ceil() as u32).max(widest);
		let height = pack_shelves(&mut chart_list, &order, width, padding);
		if width.max(height) < best.0 {
			best = (width.max(height), width);
		}
	}
	let height = pack_shelves(&mut chart_list, &order, best.1, padding);
	let width = chart_list.iter().map(|chart| chart.column + chart.width + padding).max().unwrap_or(1);

	// 조각마다 꼭짓점을 가르고 UV 를 준다. (같은 원래 꼭짓점도 조각 안에서는 하나다)
	let mut source_vertices = Vec::new();
	let mut uv1 = Vec::new();
	let mut new_indices = vec![0; indices.len()];
	for chart in &chart_list {
		let mut vertex_table: HashMap<u32, u32> = HashMap::new();
		for (triangle, corners) in chart.triangle_list.iter().zip(&chart.corner_list) {
			for (corner, point) in corners.iter().enumerate() {
				let source_index = indices[triangle * 3 + corner];
				let vertex_index = *vertex_table.entry(source_index).or_insert_with(|| {
					source_vertices.push(source_index);
					uv1.push([(chart.column as f32 + point[0]) / width as f32, (chart.row as f32 + point[1]) / height as f32]);
					source_vertices.len() as u32 - 1
				});
				new_indices[triangle * 3 + corner] = vertex_index;
			}
		}
	}
	UnwrappedLayout { source_vertices, uv1, indices: new_indices, width, height, chart_count: chart_list.len() }
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 펼친 결과가 지킬 것: 세모의 꼭짓점이 그대로고, 두 세모가 같은 자리를 덮지 않고, 조각 사이가 여백만큼 떨어지고, 늘어남이 1.5 배 안이다.
	//==============================================================================
	fn check_layout(positions: &[Vector], normals: &[Vector], indices: &[u32], density: f32, padding: u32) -> UnwrappedLayout {
		let layout = unwrap_mesh(positions, normals, indices, density, padding);
		assert_eq!(layout.indices.len(), indices.len());
		assert!(layout.indices.iter().zip(indices).all(|(index, source_index)| layout.source_vertices[*index as usize] == *source_index));
		let points: Vec<[f32; 2]> = layout.uv1.iter().map(|uv| [uv[0] * layout.width as f32, uv[1] * layout.height as f32]).collect();
		assert!(points.iter().all(|point| point[0] >= padding as f32 - 0.01 && point[1] >= padding as f32 - 0.01 && point[0] <= (layout.width - padding) as f32 + 0.01 && point[1] <= (layout.height - padding) as f32 + 0.01));
		// 칸 가운데를 덮는 세모는 많아야 하나.
		let mut owner_list = vec![usize::MAX; (layout.width * layout.height) as usize];
		let mut world_area = 0.0;
		let mut flat_area = 0.0;
		for (triangle, corners) in layout.indices.chunks_exact(3).enumerate() {
			let corner = |index: usize| points[corners[index] as usize];
			let area = ((corner(1)[0] - corner(0)[0]) * (corner(2)[1] - corner(0)[1]) - (corner(2)[0] - corner(0)[0]) * (corner(1)[1] - corner(0)[1])) * 0.5;
			assert!(area >= -1e-3, "뒤집힌 세모 {}", triangle);
			let source = |index: usize| positions[indices[triangle * 3 + index] as usize];
			let source_area = (source(1) - source(0)).cross(source(2) - source(0)).length() * 0.5 * density * density;
			world_area += source_area;
			flat_area += area;
			assert!(source_area <= area * 1.7 + 1e-3, "세모 {} 가 너무 눌렸다: {} → {}", triangle, source_area, area);
			for row in 0..layout.height {
				for column in 0..layout.width {
					let point = [column as f32 + 0.5, row as f32 + 0.5];
					let is_inside = (0..3).all(|index| {
						let (first, second) = (corner(index), corner((index + 1) % 3));
						(second[0] - first[0]) * (point[1] - first[1]) - (second[1] - first[1]) * (point[0] - first[0]) > 0.01
					});
					if is_inside {
						let owner = &mut owner_list[(row * layout.width + column) as usize];
						assert_eq!(*owner, usize::MAX, "겹친 텍셀 {} {}", column, row);
						*owner = triangle;
					}
				}
			}
		}
		assert!(flat_area > world_area * 0.75, "{} {}", flat_area, world_area);
		layout
	}

	//==============================================================================
	/// 상자는 면마다 조각 하나씩 여섯이다.
	//==============================================================================
	#[test]
	fn box_becomes_six_charts() {
		let mut positions = Vec::new();
		let mut normals = Vec::new();
		let mut indices = Vec::new();
		for axis in 0..3 {
			for sign in [1.0f32, -1.0] {
				let mut normal = [0.0; 3];
				normal[axis] = sign;
				let normal = Vector::new(normal[0], normal[1], normal[2]);
				let (tangent, bitangent) = crate::sampling::create_basis(normal);
				let first = positions.len() as u32;
				for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
					positions.push(normal + tangent * x + bitangent * y);
					normals.push(normal);
				}
				indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
			}
		}
		let layout = check_layout(&positions, &normals, &indices, 8.0, 3);
		assert_eq!(layout.chart_count, 6);
		assert_eq!(layout.source_vertices.len(), 24);
	}

	//==============================================================================
	/// 공과 말린 띠. (조각이 늘어남과 겹침 없이 나뉜다)
	//==============================================================================
	#[test]
	fn curved_shapes_do_not_overlap() {
		let (column_count, row_count) = (24, 12);
		let mut positions = Vec::new();
		for row in 0..=row_count {
			for column in 0..=column_count {
				let polar = row as f32 / row_count as f32 * std::f32::consts::PI;
				let azimuth = column as f32 / column_count as f32 * std::f32::consts::TAU;
				positions.push(Vector::new(polar.sin() * azimuth.sin(), polar.cos(), polar.sin() * azimuth.cos()));
			}
		}
		let mut indices = Vec::new();
		for row in 0..row_count {
			for column in 0..column_count {
				let first = row * (column_count + 1) + column;
				indices.extend([first, first + column_count + 1, first + 1, first + 1, first + column_count + 1, first + column_count + 2].map(|index| index as u32));
			}
		}
		let layout = check_layout(&positions, &positions, &indices, 12.0, 2);
		assert!(layout.chart_count >= 6 && layout.chart_count <= 40, "{}", layout.chart_count);
		// 한 바퀴 반 도는 나선 계단. (노멀이 모두 위쪽이라 투영하면 겹친다)
		let step_count = 60;
		let mut positions = Vec::new();
		let mut indices = Vec::new();
		for step in 0..=step_count {
			let angle = step as f32 / step_count as f32 * std::f32::consts::TAU * 1.5;
			for radius in [1.0, 2.0] {
				positions.push(Vector::new(radius * angle.sin(), step as f32 * 0.05, radius * angle.cos()));
			}
		}
		for step in 0..step_count {
			let first = step * 2;
			indices.extend([first, first + 1, first + 2, first + 2, first + 1, first + 3]);
		}
		let normals = vec![Vector::new(0.0, 1.0, 0.0); positions.len()];
		let layout = check_layout(&positions, &normals, &indices, 10.0, 2);
		assert!(layout.chart_count >= 2, "{}", layout.chart_count);
	}
}
