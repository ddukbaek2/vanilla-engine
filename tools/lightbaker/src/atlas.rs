//==============================================================================
//! 물체를 라이트맵 아틀라스에 놓기와 텍셀이 덮는 면 찾기.
//! - 물체 하나의 네모는 월드 넓이와 UV 넓이의 비로 정한다. (어느 물체든 월드 1 마다 텍셀 수가 같다, 설정 texelsPerUnit x 물체의 lightmapScale)
//! - 네모가 아틀라스 한 변의 상한을 넘으면 그 물체의 텍셀을 성기게 줄인다. 한 장에 다 들지 않으면 장을 늘린다. 장마다의 크기는 다 드는 가장 작은 2 의 거듭제곱이다.
//! - 텍셀은 조금이라도 면이 걸친 것을 모두 굽는다. (바깥 자리를 읽는 쌍선형이 제 값을 읽게) 텍셀 안의 표본은 4 x 4 칸 가운데 면이 덮은 것이고, 하나도 없으면 텍셀 가운데에서 가장 가까운 면의 자리다.
//==============================================================================
use crate::scene::BakeScene;
use crate::surface::Surface;
use crate::vector::Vector;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 텍셀 한 변의 표본 칸 수.
pub const SUBTEXEL_COUNT: usize = 4;
/// 아틀라스 한 변의 하한.
const MINIMUM_ATLAS_SIZE: u32 = 16;

//==============================================================================
/// 물체 하나의 자리.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Placement {
	pub atlas_index: usize,
	/// 텍셀 자리와 크기.
	pub column: u32,
	pub row: u32,
	pub width: u32,
	pub height: u32,
	/// 텍셀 = uv1 x scale + offset. (아틀라스 왼쪽 아래에서)
	pub scale: [f32; 2],
	pub offset: [f32; 2],
}

//==============================================================================
/// 텍셀 하나가 덮는 면의 표본.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct TexelPoint {
	/// 면의 자리. (굽은 면의 그림자 끝이 세모마다 각지지 않게 꼭짓점 노멀 쪽으로 조금 부풀린 것)
	pub position: Vector,
	pub normal: Vector,
	pub geometry_normal: Vector,
}

//==============================================================================
/// 물체의 자리 정하기. (라이트맵을 받지 않는 물체는 None, 두 번째는 장마다의 한 변, 세 번째는 알릴 글)
//==============================================================================
pub fn place_objects(scene: &BakeScene) -> (Vec<Option<Placement>>, Vec<u32>, Vec<String>) {
	let mut message_list = Vec::new();
	let mut placement_list: Vec<Option<Placement>> = Vec::new();
	let maximum_size = scene.settings.maximum_size;
	for object in &scene.object_list {
		let mesh = &scene.mesh_list[object.mesh_index];
		if !object.receives_lightmap || mesh.uv1.is_empty() || mesh.indices.is_empty() {
			placement_list.push(None);
			continue;
		}
		let bounds = mesh.uv1.iter().fold([f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY], |bounds, uv| [bounds[0].min(uv[0]), bounds[1].min(uv[1]), bounds[2].max(uv[0]), bounds[3].max(uv[1])]);
		let density = scene.read_object_scale(object) * object.lightmap_scale * scene.settings.texels_per_unit;
		// 펼친 모형은 온 네모의 텍셀 수를 안다. (밀도가 펼칠 때와 같으면 조각이 텍셀에 꼭 맞는다) 파일의 UV 는 넓이의 비로 셈한다.
		let mut scale = match mesh.layout {
			Some(layout) => {
				let ratio = density / layout.density;
				let ratio = if (ratio - 1.0).abs() < 1e-4 { 1.0 } else { ratio };
				[layout.width as f32 * ratio, layout.height as f32 * ratio]
			}
			None => {
				let (mut source_area, mut uv_area) = (0.0f64, 0.0f64);
				for triangle in mesh.indices.chunks_exact(3) {
					let position = |corner: usize| mesh.positions[triangle[corner] as usize];
					let uv = |corner: usize| mesh.uv1[triangle[corner] as usize];
					source_area += (position(1) - position(0)).cross(position(2) - position(0)).length() as f64;
					uv_area += (((uv(1)[0] - uv(0)[0]) * (uv(2)[1] - uv(0)[1]) - (uv(2)[0] - uv(0)[0]) * (uv(1)[1] - uv(0)[1])) as f64).abs();
				}
				if uv_area <= 0.0 {
					message_list.push(format!("물체 {}: 라이트맵 UV 의 넓이가 없어 굽지 않는다.", object.name));
					placement_list.push(None);
					continue;
				}
				[(source_area / uv_area).sqrt() as f32 * density; 2]
			}
		};
		// 펼친 모형은 네모 둘레에 이미 여백이 있다.
		let margin = if mesh.layout.is_some() { 0 } else { scene.settings.padding };
		let (origin, extent) = if mesh.layout.is_some() { ([0.0, 0.0], [1.0, 1.0]) } else { ([bounds[0], bounds[1]], [bounds[2] - bounds[0], bounds[3] - bounds[1]]) };
		let limit = (maximum_size - (margin * 2).min(maximum_size / 2)) as f32;
		let longest = (extent[0] * scale[0]).max(extent[1] * scale[1]);
		if longest > limit {
			message_list.push(format!("물체 {}: 텍셀 {} 개가 상한 {} 을 넘어 {:.2} 배로 성기게 굽는다.", object.name, longest.ceil(), maximum_size, limit / longest));
			scale = scale.map(|value| value * limit / longest);
		}
		let (width, height) = (((extent[0] * scale[0] - 0.001).ceil().max(1.0)) as u32, ((extent[1] * scale[1] - 0.001).ceil().max(1.0)) as u32);
		placement_list.push(Some(Placement { atlas_index: 0, column: margin, row: margin, width: width + margin * 2, height: height + margin * 2, scale, offset: [-origin[0] * scale[0], -origin[1] * scale[1]] }));
	}

	// 높은 네모부터 선반에 놓는다.
	let mut pending_list: Vec<usize> = (0..placement_list.len()).filter(|index| placement_list[*index].is_some()).collect();
	pending_list.sort_by_key(|index| placement_list[*index].map_or((0, 0, 0), |placement| (u32::MAX - placement.height, u32::MAX - placement.width, *index)));
	let mut size_list = Vec::new();
	while !pending_list.is_empty() {
		let mut size = MINIMUM_ATLAS_SIZE.min(maximum_size);
		let position_list = loop {
			let position_list = pack_shelves(&placement_list, &pending_list, size);
			if position_list.len() == pending_list.len() || size >= maximum_size {
				break position_list;
			}
			size = (size * 2).min(maximum_size);
		};
		let atlas_index = size_list.len();
		for (index, column, row) in &position_list {
			if let Some(placement) = &mut placement_list[*index] {
				let margin = placement.column; // 놓기 전에는 여백을 적어 둔 칸이다.
				placement.atlas_index = atlas_index;
				placement.offset[0] += (column + margin) as f32;
				placement.offset[1] += (row + margin) as f32;
				placement.column = *column;
				placement.row = *row;
			}
		}
		pending_list.retain(|index| !position_list.iter().any(|(placed_index, ..)| placed_index == index));
		size_list.push(size);
	}
	(placement_list, size_list, message_list)
}

//==============================================================================
/// 선반에 놓기. (든 것만 번호와 자리로 돌려준다)
//==============================================================================
fn pack_shelves(placement_list: &[Option<Placement>], pending_list: &[usize], size: u32) -> Vec<(usize, u32, u32)> {
	let mut position_list = Vec::new();
	let (mut column, mut row, mut shelf_height) = (0, 0, 0);
	for index in pending_list {
		let Some(placement) = placement_list[*index] else {
			continue;
		};
		if placement.width > size {
			continue;
		}
		if column + placement.width > size {
			row += shelf_height;
			column = 0;
			shelf_height = 0;
		}
		if row + placement.height > size {
			continue;
		}
		position_list.push((*index, column, row));
		column += placement.width;
		shelf_height = shelf_height.max(placement.height);
	}
	position_list
}

/// 텍셀 공간의 세모 하나.
#[derive(Clone, Copy, Debug)]
struct FlatTriangle {
	points: [[f32; 2]; 3],
	triangle_index: u32,
}

//==============================================================================
/// 한 장의 텍셀이 덮는 세모들.
//==============================================================================
pub struct TexelCoverage {
	pub size: u32,
	flat_list: Vec<FlatTriangle>,
	/// 텍셀마다 세모 목록의 시작. (텍셀 수 + 1)
	start_list: Vec<u32>,
	/// 텍셀 차례로 늘어놓은 flat_list 의 번호.
	entry_list: Vec<u32>,
	/// 텍셀마다의 물체. (없으면 u32::MAX)
	pub object_list: Vec<u32>,
}

impl TexelCoverage {
	//==============================================================================
	/// 짓기. (겹친 텍셀 수도 돌려준다: 세모 둘 이상이 텍셀 가운데를 덮은 것, 파일의 라이트맵 UV 가 겹쳤는지 알린다)
	//==============================================================================
	pub fn new(surface: &Surface, placement_list: &[Option<Placement>], atlas_index: usize, size: u32) -> (TexelCoverage, usize) {
		let mut flat_list = Vec::new();
		let mut pair_list: Vec<(u32, u32)> = Vec::new();
		let mut center_list = vec![0u8; (size * size) as usize];
		let mut object_list = vec![u32::MAX; (size * size) as usize];
		for (triangle_index, triangle) in surface.triangle_list.iter().enumerate() {
			let Some(placement) = placement_list[triangle.object_index].filter(|placement| placement.atlas_index == atlas_index) else {
				continue;
			};
			let points = triangle.uv1.map(|uv| [uv[0] * placement.scale[0] + placement.offset[0], uv[1] * placement.scale[1] + placement.offset[1]]);
			let area = (points[1][0] - points[0][0]) * (points[2][1] - points[0][1]) - (points[2][0] - points[0][0]) * (points[1][1] - points[0][1]);
			if area.abs() < 1e-9 {
				continue;
			}
			let flat_index = flat_list.len() as u32;
			flat_list.push(FlatTriangle { points, triangle_index: triangle_index as u32 });
			let sign = area.signum();
			let read_range = |axis: usize, first: u32, count: u32| {
				let low = points.iter().map(|point| point[axis]).fold(f32::INFINITY, f32::min).floor();
				let high = points.iter().map(|point| point[axis]).fold(f32::NEG_INFINITY, f32::max).ceil();
				((low.max(0.0) as u32).max(first), (high.max(0.0) as u32).min(first + count))
			};
			let (first_column, last_column) = read_range(0, placement.column, placement.width);
			let (first_row, last_row) = read_range(1, placement.row, placement.height);
			for row in first_row..last_row {
				for column in first_column..last_column {
					let center = [column as f32 + 0.5, row as f32 + 0.5];
					let mut is_overlapped = true;
					let mut is_centered = true;
					for index in 0..3 {
						let (first, second) = (points[index], points[(index + 1) % 3]);
						let edge = [(second[0] - first[0]) * sign, (second[1] - first[1]) * sign];
						let distance = edge[0] * (center[1] - first[1]) - edge[1] * (center[0] - first[0]);
						// 텍셀 네모가 모서리 바깥쪽에 통째로 있으면 걸치지 않는다. (닿기만 한 것은 뺀다)
						let reach = (edge[0].abs() + edge[1].abs()) * 0.5;
						is_overlapped &= distance > -reach * 0.999;
						is_centered &= distance > reach * 0.001;
					}
					if is_overlapped {
						let texel = row * size + column;
						pair_list.push((texel, flat_index));
						object_list[texel as usize] = triangle.object_index as u32;
						center_list[texel as usize] = center_list[texel as usize].saturating_add(u8::from(is_centered));
					}
				}
			}
		}
		pair_list.sort_unstable();
		let mut start_list = vec![0u32; (size * size) as usize + 1];
		for (texel, _) in &pair_list {
			start_list[*texel as usize + 1] += 1;
		}
		for index in 1..start_list.len() {
			start_list[index] += start_list[index - 1];
		}
		let overlap_count = center_list.iter().filter(|count| **count > 1).count();
		(TexelCoverage { size, flat_list, start_list, entry_list: pair_list.into_iter().map(|(_, flat_index)| flat_index).collect(), object_list }, overlap_count)
	}

	//==============================================================================
	/// 텍셀이 면에 걸쳤는지.
	//==============================================================================
	pub fn is_covered(&self, texel: usize) -> bool {
		self.start_list[texel + 1] > self.start_list[texel]
	}

	//==============================================================================
	/// 텍셀이 덮는 면의 표본들. (첫 것이 텍셀 가운데에서 가장 가깝다)
	//==============================================================================
	pub fn read_points(&self, surface: &Surface, texel: usize) -> Vec<TexelPoint> {
		let entry_list = &self.entry_list[self.start_list[texel] as usize..self.start_list[texel + 1] as usize];
		let corner = [(texel % self.size as usize) as f32, (texel / self.size as usize) as f32];
		let mut point_list: Vec<(f32, TexelPoint)> = Vec::new();
		for row in 0..SUBTEXEL_COUNT {
			for column in 0..SUBTEXEL_COUNT {
				let offset = [(column as f32 + 0.5) / SUBTEXEL_COUNT as f32, (row as f32 + 0.5) / SUBTEXEL_COUNT as f32];
				let point = [corner[0] + offset[0], corner[1] + offset[1]];
				for entry in entry_list {
					let flat = &self.flat_list[*entry as usize];
					if let Some(weights) = read_inside_weights(&flat.points, point) {
						let distance = (offset[0] - 0.5) * (offset[0] - 0.5) + (offset[1] - 0.5) * (offset[1] - 0.5);
						point_list.push((distance, create_point(surface, flat.triangle_index, weights)));
						break;
					}
				}
			}
		}
		if point_list.is_empty() {
			let center = [corner[0] + 0.5, corner[1] + 0.5];
			let mut best: Option<(f32, u32, [f32; 3])> = None;
			for entry in entry_list {
				let flat = &self.flat_list[*entry as usize];
				let (distance, weights) = read_nearest_weights(&flat.points, center);
				if best.is_none_or(|(best_distance, ..)| distance < best_distance) {
					best = Some((distance, flat.triangle_index, weights));
				}
			}
			return best.map(|(_, triangle_index, weights)| create_point(surface, triangle_index, weights)).into_iter().collect();
		}
		let nearest = (0..point_list.len()).min_by(|first, second| point_list[*first].0.total_cmp(&point_list[*second].0)).unwrap_or(0);
		point_list.swap(0, nearest);
		point_list.into_iter().map(|(_, point)| point).collect()
	}
}

//==============================================================================
/// 점이 세모 안이면 꼭짓점마다의 몫.
//==============================================================================
fn read_inside_weights(points: &[[f32; 2]; 3], point: [f32; 2]) -> Option<[f32; 3]> {
	let read_area = |first: [f32; 2], second: [f32; 2], third: [f32; 2]| (second[0] - first[0]) * (third[1] - first[1]) - (third[0] - first[0]) * (second[1] - first[1]);
	let area = read_area(points[0], points[1], points[2]);
	let weights = [read_area(points[1], points[2], point) / area, read_area(points[2], points[0], point) / area, read_area(points[0], points[1], point) / area];
	if weights.iter().all(|weight| *weight >= -1e-5) { Some(weights) } else { None }
}

//==============================================================================
/// 점에서 가장 가까운 세모 위 자리의 거리와 꼭짓점마다의 몫.
//==============================================================================
fn read_nearest_weights(points: &[[f32; 2]; 3], point: [f32; 2]) -> (f32, [f32; 3]) {
	if let Some(weights) = read_inside_weights(points, point) {
		return (0.0, weights);
	}
	let mut best = (f32::INFINITY, [1.0, 0.0, 0.0]);
	for index in 0..3 {
		let (first, second) = (points[index], points[(index + 1) % 3]);
		let edge = [second[0] - first[0], second[1] - first[1]];
		let length_squared = edge[0] * edge[0] + edge[1] * edge[1];
		let amount = if length_squared > 0.0 { (((point[0] - first[0]) * edge[0] + (point[1] - first[1]) * edge[1]) / length_squared).clamp(0.0, 1.0) } else { 0.0 };
		let offset = [first[0] + edge[0] * amount - point[0], first[1] + edge[1] * amount - point[1]];
		let distance = offset[0] * offset[0] + offset[1] * offset[1];
		if distance < best.0 {
			let mut weights = [0.0; 3];
			weights[index] = 1.0 - amount;
			weights[(index + 1) % 3] = amount;
			best = (distance, weights);
		}
	}
	best
}

//==============================================================================
/// 몫으로 면의 표본 짓기.
/// - 자리는 꼭짓점마다의 접평면에 투영한 자리를 섞은 것이다. 평평한 면이면 그대로고, 굽은 면이면 매끈한 면 쪽으로 부풀어 이웃한 세모가 드리운 톱니 그림자가 없다.
///   (한노 2021 "Hacking the Shadow Terminator", Ray Tracing Gems II 의 4 장)
//==============================================================================
fn create_point(surface: &Surface, triangle_index: u32, weights: [f32; 3]) -> TexelPoint {
	let triangle = &surface.triangle_list[triangle_index as usize];
	let positions = &surface.position_list[triangle_index as usize];
	let flat_position = positions[0] * weights[0] + positions[1] * weights[1] + positions[2] * weights[2];
	let mut normal = (triangle.normals[0] * weights[0] + triangle.normals[1] * weights[1] + triangle.normals[2] * weights[2]).normalize();
	if normal.dot(triangle.geometry_normal) <= 0.0 {
		normal = triangle.geometry_normal;
	}
	let mut position = flat_position;
	for corner in 0..3 {
		let offset = flat_position - positions[corner];
		let depth = offset.dot(triangle.normals[corner]).min(0.0);
		position += triangle.normals[corner] * (-depth * weights[corner]);
	}
	TexelPoint { position, normal, geometry_normal: triangle.geometry_normal }
}
