//==============================================================================
//! 메시의 저장 꼴. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationserializer3d.js 와 같은 바이트를 쓰고 읽는다.
//! - 작은 끝 먼저. "VNAV", 버전, 설정 열, 이음들, 타일들(z, x 차례).
//==============================================================================
use super::navigationsettings3d::NavigationMeshSettings3D;
use super::navigationtile3d::NavigationTileData3D;

/// 파일 머리. ("VNAV")
const MAGIC: u32 = 0x56414e56;
/// 자료 꼴의 버전.
const FORMAT_VERSION: u32 = 1;
/// 타일 자리의 한도.
const TILE_LIMIT: i64 = 1048576;

//==============================================================================
/// 바이트 읽기. (끝을 넘으면 None)
//==============================================================================
pub(crate) struct NavigationByteReader3D<'a> {
	bytes: &'a [u8],
}

impl<'a> NavigationByteReader3D<'a> {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(bytes: &'a [u8]) -> NavigationByteReader3D<'a> {
		NavigationByteReader3D {
			bytes,
		}
	}

	//==============================================================================
	/// 정한 수의 바이트 꺼내기.
	//==============================================================================
	fn take<const COUNT: usize>(&mut self) -> Option<[u8; COUNT]> {
		let (head, tail) = self.bytes.split_first_chunk::<COUNT>()?;
		self.bytes = tail;
		Some(*head)
	}

	//==============================================================================
	/// 남은 바이트 수 반환.
	//==============================================================================
	pub(crate) fn get_remaining(&self) -> usize {
		self.bytes.len()
	}

	//==============================================================================
	/// 부호 없는 8 비트.
	//==============================================================================
	pub(crate) fn read_u8(&mut self) -> Option<u8> {
		self.take::<1>().map(|bytes| bytes[0])
	}

	//==============================================================================
	/// 부호 없는 16 비트.
	//==============================================================================
	pub(crate) fn read_u16(&mut self) -> Option<u16> {
		self.take().map(u16::from_le_bytes)
	}

	//==============================================================================
	/// 부호 없는 32 비트.
	//==============================================================================
	pub(crate) fn read_u32(&mut self) -> Option<u32> {
		self.take().map(u32::from_le_bytes)
	}

	//==============================================================================
	/// 부호 있는 32 비트.
	//==============================================================================
	pub(crate) fn read_i32(&mut self) -> Option<i32> {
		self.take().map(i32::from_le_bytes)
	}

	//==============================================================================
	/// 32 비트 실수. (f64 로 넓힌 값)
	//==============================================================================
	pub(crate) fn read_f32(&mut self) -> Option<f64> {
		self.take().map(|bytes| f32::from_le_bytes(bytes) as f64)
	}

	//==============================================================================
	/// 64 비트 실수.
	//==============================================================================
	pub(crate) fn read_f64(&mut self) -> Option<f64> {
		self.take().map(f64::from_le_bytes)
	}
}

//==============================================================================
/// 머리와 설정 쓰기.
//==============================================================================
pub(crate) fn write_header(writer: &mut Vec<u8>, settings: &NavigationMeshSettings3D) {
	writer.extend_from_slice(&MAGIC.to_le_bytes());
	writer.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
	for value in [
		settings.cell_size,
		settings.tile_size as f64,
		settings.agent_radius,
		settings.agent_height,
		settings.step_height,
		settings.slope_limit,
		settings.minimum_region_area,
		settings.edge_maximum_error,
		settings.detail_sample_distance,
		settings.detail_maximum_error,
	] {
		writer.extend_from_slice(&value.to_le_bytes());
	}
}

//==============================================================================
/// 머리와 설정 읽기. (꼴이나 버전이 다르거나 값이 틀리면 None)
//==============================================================================
pub(crate) fn read_header(reader: &mut NavigationByteReader3D) -> Option<NavigationMeshSettings3D> {
	if reader.read_u32()? != MAGIC || reader.read_u32()? != FORMAT_VERSION {
		return None;
	}
	let mut value_list = [0.0; 10];
	for value in value_list.iter_mut() {
		*value = reader.read_f64()?;
		if !value.is_finite() || *value < 0.0 {
			return None;
		}
	}
	if value_list[0] <= 0.0 {
		return None;
	}
	let settings = NavigationMeshSettings3D {
		cell_size: value_list[0],
		tile_size: value_list[1] as usize,
		agent_radius: value_list[2],
		agent_height: value_list[3],
		step_height: value_list[4],
		slope_limit: value_list[5],
		minimum_region_area: value_list[6],
		edge_maximum_error: value_list[7],
		detail_sample_distance: value_list[8],
		detail_maximum_error: value_list[9],
	};
	// 쓸 수 있는 값으로 고친 것과 다르면 틀린 자료다.
	let usable = settings.to_usable();
	if usable.tile_size as f64 != value_list[1] || usable.agent_height != settings.agent_height || usable.step_height != settings.step_height || usable.slope_limit != settings.slope_limit {
		return None;
	}
	Some(settings)
}

//==============================================================================
/// 타일 쓰기.
//==============================================================================
pub(crate) fn write_tile(writer: &mut Vec<u8>, data: &NavigationTileData3D) {
	writer.extend_from_slice(&data.x.to_le_bytes());
	writer.extend_from_slice(&data.z.to_le_bytes());
	for count in [data.corner_x.len(), data.polygon_count, data.polygon_vertices.len(), data.detail_vertices.len() / 3, data.detail_triangles.len() / 3] {
		writer.extend_from_slice(&(count as u32).to_le_bytes());
	}
	for vertex in 0..data.corner_x.len() {
		writer.extend_from_slice(&data.corner_x[vertex].to_le_bytes());
		writer.extend_from_slice(&data.corner_z[vertex].to_le_bytes());
		writer.extend_from_slice(&(data.heights[vertex] as f32).to_le_bytes());
	}
	for polygon in 0..data.polygon_count {
		writer.push((data.polygon_starts[polygon + 1] - data.polygon_starts[polygon]) as u8);
		writer.push(data.polygon_areas[polygon]);
		writer.extend_from_slice(&((data.detail_vertex_starts[polygon + 1] - data.detail_vertex_starts[polygon]) as u16).to_le_bytes());
		writer.extend_from_slice(&((data.detail_triangle_starts[polygon + 1] - data.detail_triangle_starts[polygon]) as u16).to_le_bytes());
	}
	for vertex in &data.polygon_vertices {
		writer.extend_from_slice(&vertex.to_le_bytes());
	}
	for neighbor in &data.polygon_neighbors {
		writer.extend_from_slice(&neighbor.to_le_bytes());
	}
	for &value in &data.detail_vertices {
		writer.extend_from_slice(&(value as f32).to_le_bytes());
	}
	for point in &data.detail_triangles {
		writer.extend_from_slice(&point.to_le_bytes());
	}
}

//==============================================================================
/// 타일 읽기. (번호가 틀리거나 바이트가 모자라면 None)
//==============================================================================
pub(crate) fn read_tile(reader: &mut NavigationByteReader3D, settings: &NavigationMeshSettings3D) -> Option<NavigationTileData3D> {
	let x = reader.read_i32()?;
	let z = reader.read_i32()?;
	let vertex_count = reader.read_u32()? as usize;
	let polygon_count = reader.read_u32()? as usize;
	let polygon_vertex_count = reader.read_u32()? as usize;
	let detail_vertex_count = reader.read_u32()? as usize;
	let detail_triangle_count = reader.read_u32()? as usize;
	let size = vertex_count as u64 * 8 + polygon_count as u64 * 6 + polygon_vertex_count as u64 * 6 + detail_vertex_count as u64 * 12 + detail_triangle_count as u64 * 6;
	if (x as i64).abs() >= TILE_LIMIT || (z as i64).abs() >= TILE_LIMIT || size > reader.get_remaining() as u64 {
		return None;
	}
	let mut data = NavigationTileData3D::new(x, z);
	for _ in 0..vertex_count {
		let corner_x = reader.read_u16()?;
		let corner_z = reader.read_u16()?;
		let height = reader.read_f32()?;
		if corner_x as usize > settings.tile_size || corner_z as usize > settings.tile_size || !height.is_finite() {
			return None;
		}
		data.corner_x.push(corner_x);
		data.corner_z.push(corner_z);
		data.heights.push(height);
	}
	data.polygon_count = polygon_count;
	for polygon in 0..polygon_count {
		let count = reader.read_u8()? as usize;
		if count < 3 {
			return None;
		}
		data.polygon_starts.push(data.polygon_starts[polygon] + count);
		data.polygon_areas.push(reader.read_u8()? & 63);
		data.detail_vertex_starts.push(data.detail_vertex_starts[polygon] + reader.read_u16()? as usize);
		data.detail_triangle_starts.push(data.detail_triangle_starts[polygon] + reader.read_u16()? as usize);
	}
	if data.polygon_starts[polygon_count] != polygon_vertex_count || data.detail_vertex_starts[polygon_count] != detail_vertex_count || data.detail_triangle_starts[polygon_count] != detail_triangle_count {
		return None;
	}
	for _ in 0..polygon_vertex_count {
		let vertex = reader.read_u16()?;
		if vertex as usize >= vertex_count {
			return None;
		}
		data.polygon_vertices.push(vertex);
	}
	for _ in 0..polygon_vertex_count {
		let neighbor = reader.read_i32()?;
		if neighbor < -5 || neighbor as i64 >= polygon_count as i64 {
			return None;
		}
		data.polygon_neighbors.push(neighbor);
	}
	for _ in 0..detail_vertex_count * 3 {
		let value = reader.read_f32()?;
		if !value.is_finite() {
			return None;
		}
		data.detail_vertices.push(value);
	}
	for polygon in 0..polygon_count {
		let limit = data.polygon_starts[polygon + 1] - data.polygon_starts[polygon] + data.detail_vertex_starts[polygon + 1] - data.detail_vertex_starts[polygon];
		for _ in data.detail_triangle_starts[polygon] * 3..data.detail_triangle_starts[polygon + 1] * 3 {
			let point = reader.read_u16()?;
			if point as usize >= limit {
				return None;
			}
			data.detail_triangles.push(point);
		}
	}
	Some(data)
}
