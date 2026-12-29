//==============================================================================
//! 3D 지형. (vanilla.js graphics3d/terrain3d.js 의 Terrain3D, TerrainData 를 조각으로 나눠 그린다, 유니티 Terrain 과 언리얼 Landscape 자리)
//! - 격자를 조각(기본 64 x 64 칸)으로 나누고 조각마다 꼭짓점 버퍼 하나를 둔다. 번호는 단계와 이웃 조합마다 하나씩 지어 모든 조각이 나눠 쓴다.
//! - 단계(LOD): 단계 L 은 점을 2^L 칸마다 쓴다. 조각마다 그 단계로 그리면 생기는 가장 큰 높이 차를 재 두고, 그것이 화면에서 set_pixel_error 의 화소(기본 5)를 넘지 않는 가장 거친 단계를 고른다.
//!   거리는 카메라에서 조각의 상자까지다. 이웃한 조각의 단계 차는 1 까지이고, 고운 쪽의 가장자리를 거친 쪽의 점에 맞춰 이어 틈이 없다. 엔진 전역 LOD 배율(Engine::set_lod_bias)도 곱한다.
//! - 그리기: add_to_draw_queue 가 조각마다 메시 하나를 담는다. 그 뒤는 다른 메시와 같다. (조각마다의 절두체 컬링, 해와 점광의 그림자, 안개, 모서리 어둠, 반사 프로브, 바깥선)
//!   그림자도 같은 프레임에 고른 단계로 그리니 add_to_draw_queue 에는 주 카메라를 준다.
//! - 재질: set_material 에 TerrainMaterial(PBR)이나 TerrainToonMaterial(툰)을 준다. 무게 그림과 노멀 그림은 지형이 쥐고 재질이 읽는다. 다른 재질은 그리기 꼴로 주면 되지만 텍스처 좌표는 없다.
//!   노멀 그림은 가장 고운 단계의 노멀이라 단계가 바뀌어도 음영이 튀지 않는다.
//! - 편집: TerrainData 의 편집 함수가 돌려준 네모를 update_heights_in 이나 update_weights_in 에 넘기면 닿는 조각의 닿는 줄만 다시 올린다.
//! - 구멍: 뚫린 칸의 삼각형을 번호에서 뺀다. 구멍이 있는 조각만 제 번호를 따로 쥐고, 구멍의 모양이 멀어져도 그대로이게 그 조각과 맞닿은 네 조각은 늘 가장 고운 단계로 그린다.
//!   번호에 없으니 그림자, 깊이, 바깥선에서도 뚫려 있다. 고친 구멍은 update_holes_in 에 넘긴다.
//! - 자리: 지형은 옮길 수만 있고 돌리거나 늘리지 않는다. (유니티 Terrain 과 같다) set_position 은 격자의 첫 점(모서리)이 놓일 월드 자리다.
//! - TerrainData 는 쥐지 않는다. 읽는 함수와 고치는 함수에 지은 때와 같은 자료를 준다. (격자의 점 수와 크기가 같아야 한다)
//! - 원본과 다른 것: GL 컨텍스트를 함수마다 받는다. 원본의 setDrawOption 은 add_to_draw_queue 의 꼴(ToonDrawOptions) 인자다.
//!   원본의 updateHeights(자료, 네모)와 updateWeights(자료, 네모)와 updateHoles(자료, 네모)는 update_heights_in 과 update_weights_in 과 update_holes_in 이고, 네모를 주지 않는 것이 update_heights 와 update_weights 와 update_holes 다.
//!   노멀 그림은 RG16F 대신 RGBA16F 다. (그래픽 장치 층에 두 칸 실수 형식이 없다)
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::vector3::Vector3;
use crate::core::engine::Engine;
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlBuffer, GlTexture};
use crate::core::shaderprogram::ShaderProgram;
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, IndexFormat, MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, TextureUsage, VertexFormat, VertexInputBuilder, WrapMode};
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::drawqueue3d::DrawQueue3D;
use crate::graphics3d::litmaterial::LitMaterial;
use crate::graphics3d::renderer3d::{create_on_unit, float_slice_to_bytes, ToonMesh, NEXT_MESH_ID};
use crate::graphics3d::scene3dbounds::SceneBounds3D;
use crate::graphics3d::screenoutline::SCREEN_OUTLINE_MAXIMUM_LINE_ID;
use crate::graphics3d::skinnedmodelmesh::{add_constant_attributes, create_constant_attribute_buffer};
use crate::graphics3d::terraindata::{TerrainData, TerrainRaycastHit, TerrainRegion};
use crate::graphics3d::texturequality::read_texture_level_count;
use crate::graphics3d::terrainmaterial::TerrainSurfaceMaterial;
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonProgramKind};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// 꼭짓점 하나의 실수 수. (자리 3, 노멀 3)
const VERTEX_FLOAT_COUNT: usize = 6;
/// 조각 한 변의 기본 칸 수.
const DEFAULT_PATCH_SIZE: usize = 64;
/// 조각 한 변의 가장 큰 칸 수. (129 x 129 점까지 16 비트 번호에 든다)
const MAXIMUM_PATCH_SIZE: usize = 128;
/// 화면에서 허락하는 높이 어긋남의 기본 값. (화소, 유니티 Terrain.heightmapPixelError 의 기본값)
const DEFAULT_PIXEL_ERROR: f64 = 5.0;
/// 이웃이 한 단계 거친 가장자리의 비트. (-x)
const EDGE_LEFT: usize = 1;
/// 이웃이 한 단계 거친 가장자리의 비트. (+x)
const EDGE_RIGHT: usize = 2;
/// 이웃이 한 단계 거친 가장자리의 비트. (-z)
const EDGE_TOP: usize = 4;
/// 이웃이 한 단계 거친 가장자리의 비트. (+z)
const EDGE_BOTTOM: usize = 8;
/// 이웃 조합의 수.
const EDGE_COMBINATION_COUNT: usize = 16;
/// 단계 색 보기의 색. (고운 단계부터)
const LEVEL_COLORS: [[f64; 4]; 8] = [[1.0, 0.3, 0.3, 1.0], [1.0, 0.7, 0.2, 1.0], [0.9, 1.0, 0.3, 1.0], [0.3, 1.0, 0.4, 1.0], [0.3, 0.9, 1.0, 1.0], [0.4, 0.5, 1.0, 1.0], [0.8, 0.4, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]];

/// 지형 그림의 바뀐 차례. (담을 때와 무게 그림을 고칠 때마다 새 번호, 재질이 유니폼을 다시 올릴지 본다)
static NEXT_MAP_SERIAL: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 조각의 번호와 범위. (원본 createTerrainIndices 의 결과)
//==============================================================================
struct TerrainIndices {
	/// 번호. (모든 단계와 이웃 조합을 이어 붙인 것)
	indices: Vec<u16>,
	/// 범위의 시작. (단계 x 16 + 이웃 조합)
	starts: Vec<u32>,
	/// 범위의 번호 수. (단계 x 16 + 이웃 조합)
	counts: Vec<u32>,
	/// 단계 수.
	level_count: usize,
}

//==============================================================================
/// 조각의 번호 짓기. (단계마다 이웃 조합 열여섯, 모든 조각이 이 번호 하나를 나눠 쓴다)
/// - 단계 L 은 점을 2^L 칸마다 하나씩 쓴다. 이웃이 한 단계 거친 가장자리에서는 이웃에 없는 홀수째 점을 바로 앞의 짝수째 점으로 붙인다.
///   그러면 가장자리에 남는 점이 이웃의 점과 꼭 같아서 틈이 없다. 넓이가 없어진 삼각형은 뺀다.
/// - 칸마다 (열, 행) 과 (열 + 1, 행 + 1) 을 잇는 대각선으로 나눈다. (TerrainData 와 같은 면)
//==============================================================================
fn create_terrain_indices(patch_size: usize) -> TerrainIndices {
	let level_count = patch_size.trailing_zeros() as usize + 1;
	let point_count = patch_size + 1;
	let mut indices: Vec<u16> = Vec::new();
	let mut starts = Vec::new();
	let mut counts = Vec::new();
	for level in 0..level_count {
		let step = 1 << level;
		let cell_count = patch_size / step;
		for edge_mask in 0..EDGE_COMBINATION_COUNT {
			let start = indices.len();
			let read_point = |column: usize, row: usize| {
				let mut point_column = column;
				let mut point_row = row;
				if (column == 0 && edge_mask & EDGE_LEFT != 0) || (column == cell_count && edge_mask & EDGE_RIGHT != 0) {
					point_row -= row & 1;
				}
				if (row == 0 && edge_mask & EDGE_TOP != 0) || (row == cell_count && edge_mask & EDGE_BOTTOM != 0) {
					point_column -= column & 1;
				}
				(point_row * step * point_count + point_column * step) as u16
			};
			let mut add_triangle = |first: u16, second: u16, third: u16| {
				if first != second && second != third && third != first {
					indices.extend_from_slice(&[first, second, third]);
				}
			};
			for row in 0..cell_count {
				for column in 0..cell_count {
					let first = read_point(column, row);
					let last = read_point(column + 1, row + 1);
					add_triangle(first, read_point(column, row + 1), last);
					add_triangle(first, last, read_point(column + 1, row));
				}
			}
			starts.push(start as u32);
			counts.push((indices.len() - start) as u32);
		}
	}
	TerrainIndices { indices, starts, counts, level_count }
}

//==============================================================================
/// 구멍이 있는 조각의 번호 짓기. (가장 고운 단계의 칸에서 뚫린 것을 뺀 것, holes 는 조각의 칸마다 하나로 줄 차례이고 뚫렸으면 1)
//==============================================================================
fn create_terrain_hole_indices(patch_size: usize, holes: &[u8]) -> Vec<u16> {
	let point_count = patch_size + 1;
	let mut indices = Vec::new();
	for (cell, _) in holes.iter().enumerate().filter(|(_, hole)| **hole == 0) {
		let first = cell / patch_size * point_count + cell % patch_size;
		let last = first + point_count + 1;
		indices.extend([first, first + point_count, last, first, last, first + 1].map(|point| point as u16));
	}
	indices
}

//==============================================================================
/// 조각의 높이 범위와 단계마다의 어긋남 재기. (가장 고운 면과의 높이 차 가운데 가장 큰 것, 거친 단계일수록 작아지지 않게)
///
/// # 인자
/// - `terrain_data`: 지형 자료.
/// - `first_column`, `first_row`: 조각의 첫 점.
/// - `patch_size`: 조각 한 변의 칸 수.
/// - `errors`: 쓸 곳. (단계마다 하나)
///
/// # 돌려줌
/// 가장 낮은 높이와 가장 높은 높이.
//==============================================================================
fn write_terrain_patch_errors(terrain_data: &TerrainData, first_column: usize, first_row: usize, patch_size: usize, errors: &mut [f64]) -> (f64, f64) {
	let resolution = terrain_data.get_resolution();
	let heights = terrain_data.get_heights();
	let origin = first_row * resolution + first_column;
	let mut minimum_height = f64::INFINITY;
	let mut maximum_height = f64::NEG_INFINITY;
	for row in 0..=patch_size {
		for &height in &heights[origin + row * resolution..=origin + row * resolution + patch_size] {
			minimum_height = minimum_height.min(f64::from(height));
			maximum_height = maximum_height.max(f64::from(height));
		}
	}
	errors[0] = 0.0;
	for level in 1..errors.len() {
		let step = 1 << level;
		let mut error = errors[level - 1];
		for row in 0..=patch_size {
			let cell_row = (row - row % step).min(patch_size - step);
			let offset_z = (row - cell_row) as f64 / step as f64;
			for column in 0..=patch_size {
				let cell_column = (column - column % step).min(patch_size - step);
				let offset_x = (column - cell_column) as f64 / step as f64;
				let cell = origin + cell_row * resolution + cell_column;
				let first = f64::from(heights[cell]);
				let last = f64::from(heights[cell + step * resolution + step]);
				let height = if offset_z >= offset_x {
					let corner = f64::from(heights[cell + step * resolution]);
					first + (last - corner) * offset_x + (corner - first) * offset_z
				}
				else {
					let corner = f64::from(heights[cell + step]);
					first + (corner - first) * offset_x + (last - corner) * offset_z
				};
				error = error.max((f64::from(heights[origin + row * resolution + column]) - height).abs());
			}
		}
		errors[level] = error;
	}
	(minimum_height, maximum_height)
}

//==============================================================================
/// 이웃끼리 단계 차를 1 까지로 낮추기. (고운 쪽에 맞춘다, 앞과 뒤로 한 번씩 훑는다)
//==============================================================================
fn limit_terrain_levels(levels: &mut [u8], patch_count: usize) {
	for index in 0..levels.len() {
		if index % patch_count > 0 {
			levels[index] = levels[index].min(levels[index - 1] + 1);
		}
		if index >= patch_count {
			levels[index] = levels[index].min(levels[index - patch_count] + 1);
		}
	}
	for index in (0..levels.len()).rev() {
		if index % patch_count < patch_count - 1 {
			levels[index] = levels[index].min(levels[index + 1] + 1);
		}
		if index + patch_count < levels.len() {
			levels[index] = levels[index].min(levels[index + patch_count] + 1);
		}
	}
}

//==============================================================================
/// 이웃이 거친 가장자리의 비트 모으기. (1 -x, 2 +x, 4 -z, 8 +z)
//==============================================================================
fn read_terrain_edge_mask(levels: &[u8], patch_count: usize, column: usize, row: usize) -> usize {
	let index = row * patch_count + column;
	let level = levels[index];
	let mut edge_mask = 0;
	if column > 0 && levels[index - 1] > level {
		edge_mask |= EDGE_LEFT;
	}
	if column < patch_count - 1 && levels[index + 1] > level {
		edge_mask |= EDGE_RIGHT;
	}
	if row > 0 && levels[index - patch_count] > level {
		edge_mask |= EDGE_TOP;
	}
	if row < patch_count - 1 && levels[index + patch_count] > level {
		edge_mask |= EDGE_BOTTOM;
	}
	edge_mask
}

//==============================================================================
/// 자리와 상자 사이의 거리. (축 하나, 안이면 0)
//==============================================================================
fn read_axis_distance(value: f64, minimum: f64, maximum: f64) -> f64 {
	(minimum - value).max(value - maximum).max(0.0)
}

//==============================================================================
/// 지형을 지을 때의 값. (원본 Terrain3D 생성자의 options)
///
/// # 예제
/// 기본값에서 고칠 칸만 채우기
/// ```rust
/// use vanilla::Terrain3DOptions;
///
/// let mut options = Terrain3DOptions::default();
/// options.patch_size = 32;
/// options.pixel_error = 3.0;
/// assert_eq!(Terrain3DOptions::default().patch_size, 64);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Terrain3DOptions {
	/// 조각 한 변의 칸 수. (8 ~ 128 의 2 의 거듭제곱, 격자보다 크면 격자 크기, 기본 64)
	pub patch_size: usize,
	/// 화면에서 허락하는 높이 어긋남. (화소, 기본 5)
	pub pixel_error: f64,
}

impl Default for Terrain3DOptions {
	//==============================================================================
	/// 기본값. (조각 64 칸, 어긋남 5 화소)
	//==============================================================================
	fn default() -> Self {
		Self { patch_size: DEFAULT_PATCH_SIZE, pixel_error: DEFAULT_PIXEL_ERROR }
	}
}

//==============================================================================
/// 재질이 읽는 지형의 그림과 값. (지형과 재질 콜백이 나눠 쥔다)
//==============================================================================
pub(crate) struct TerrainMaps {
	/// 레이어 무게 그림. (레이어 넷이 한 장인 배열 텍스처)
	pub(crate) weight_texture: Cell<GlTexture>,
	/// 노멀 그림. (가장 고운 단계의 노멀 x, z)
	pub(crate) normal_texture: GlTexture,
	/// 지형 좌표를 그림의 좌표로 바꿀 값. ([1 / 가로, 1 / 세로, 노멀 그림의 배율, 노멀 그림의 옮김], 노멀 그림은 점이 화소 가운데라 (비율 x 배율 + 옮김))
	pub(crate) map_transform: [f32; 4],
	/// 레이어 수.
	pub(crate) layer_count: Cell<usize>,
	/// 바뀐 차례. (NEXT_MAP_SERIAL)
	pub(crate) serial: Cell<u64>,
}

impl TerrainMaps {
	//==============================================================================
	/// 새 차례 번호 받기.
	//==============================================================================
	fn renew(&self) {
		self.serial.set(NEXT_MAP_SERIAL.fetch_add(1, Ordering::Relaxed));
	}
}

//==============================================================================
/// 몸을 그리기 앞에 지형의 그림과 값을 거는 콜백. (ToonDrawOptions 의 on_before_draw)
//==============================================================================
type TerrainBeforeDraw = Box<dyn Fn(&ShaderProgram, &GlContext, ToonProgramKind)>;

//==============================================================================
/// 조각 하나.
//==============================================================================
struct TerrainPatch {
	/// 몸만 있는 메시. (번호는 구멍이 없는 모든 조각이 나눠 쓴다)
	mesh: ToonMesh,
	/// 꼭짓점 버퍼.
	vertex_buffer: GlBuffer,
	/// 조각의 자리.
	column: usize,
	/// 조각의 자리.
	row: usize,
	/// 가장 낮은 높이.
	minimum_height: f64,
	/// 가장 높은 높이.
	maximum_height: f64,
	/// 지금 단계.
	level: Cell<usize>,
	/// 이웃이 거친 가장자리의 비트.
	edge_mask: Cell<usize>,
	/// 구멍이 있는 조각의 제 번호와 그 수. (없으면 None, 모두 뚫려 번호가 없으면 수가 0)
	hole_indices: Option<(GlBuffer, usize)>,
	/// 늘 가장 고운 단계로 그릴지. (이 조각이나 맞닿은 조각에 구멍이 있다)
	is_finest: bool,
}

//==============================================================================
/// 3D 지형. (머리말 참고)
///
/// # 예제
/// 언덕을 해와 그림자 아래 그리고, 고친 네모만 다시 올리기
/// ```rust,no_run
/// use vanilla::{Camera3D, DrawQueue3D, Terrain3D, Terrain3DOptions, TerrainBrush, TerrainData, TerrainDataOptions, ToonDrawOptions, ToonRenderer, Vector3};
///
/// fn draw_hill(gl: &vanilla::GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
/// 	let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).ok_or("terrain data failed")?;
/// 	let mut brush = TerrainBrush::new(64.0, 64.0, 40.0);
/// 	brush.strength = 15.0;
/// 	terrain_data.raise_heights(&brush);
/// 	let mut terrain = Terrain3D::new(gl, &terrain_data, &Terrain3DOptions::default())?;
/// 	terrain.set_position(-64.0, 0.0, -64.0);
/// 	let mut camera = Camera3D::new();
/// 	camera.set_perspective(std::f64::consts::PI / 3.0, 0.1, 500.0);
/// 	camera.look_at(Vector3::create(0.0, 40.0, 80.0), Vector3::zero(), Vector3::up());
/// 	let mut draw_queue = DrawQueue3D::new();
/// 	terrain.add_to_draw_queue(&mut draw_queue, &camera, 720.0, ToonDrawOptions::default());
/// 	draw_queue.draw(gl, renderer, &camera);
/// 	drop(draw_queue);
/// 	// Upload only the rectangle that changed.
/// 	if let Some(region) = terrain_data.raise_heights(&TerrainBrush::new(30.0, 30.0, 8.0)) {
/// 		terrain.update_heights_in(gl, &terrain_data, region);
/// 	}
/// 	terrain.destroy(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct Terrain3D {
	resolution: usize,
	width: f64,
	depth: f64,
	weight_resolution: usize,
	weight_slice_count: usize,
	patch_size: usize,
	/// 한 변의 조각 수.
	patch_count: usize,
	level_count: usize,
	pixel_error: f64,
	position: Vector3,
	index_starts: Vec<u32>,
	index_counts: Vec<u32>,
	/// 나눠 쓰는 번호의 수. (모든 단계)
	index_count: usize,
	index_buffer: GlBuffer,
	constant_attribute_buffer: GlBuffer,
	patch_list: Vec<TerrainPatch>,
	/// 조각마다 단계마다의 어긋남.
	errors: Vec<f64>,
	/// 단계를 고를 때 다시 쓰는 칸.
	levels: RefCell<Vec<u8>>,
	/// 조각 하나를 지을 때 다시 쓰는 칸.
	vertex_data: Vec<f32>,
	/// 재질이 읽는 그림.
	maps: Rc<TerrainMaps>,
	material: Option<TerrainSurfaceMaterial>,
	/// 재질을 걸 때 지어 둔 콜백. (재질이 없으면 None)
	before_draw: Option<TerrainBeforeDraw>,
	/// 노멀 그림의 화소 하나가 드는 점 수. (격자가 텍스처 한도보다 크면 2 이상)
	normal_step: usize,
	is_normal_mipmapped: bool,
	is_level_colored: bool,
}

impl Terrain3D {
	//==============================================================================
	/// 생성. (조각의 버퍼와 무게 그림과 노멀 그림을 짓는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지형 자료. (쥐지 않는다)
	/// - `options`: 지형 값.
	///
	/// # 돌려줌
	/// 지형. 버퍼나 텍스처를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn new(gl: &GlContext, terrain_data: &TerrainData, options: &Terrain3DOptions) -> Result<Self, String> {
		let resolution = terrain_data.get_resolution();
		let cell_count = resolution - 1;
		let requested_size = if options.patch_size >= 1 { options.patch_size } else { DEFAULT_PATCH_SIZE };
		let patch_size = (1usize << requested_size.ilog2()).min(MAXIMUM_PATCH_SIZE).min(cell_count);
		let patch_count = cell_count / patch_size;
		let index_ranges = create_terrain_indices(patch_size);
		let index_bytes: Vec<u8> = index_ranges.indices.iter().flat_map(|index| index.to_ne_bytes()).collect();
		let index_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("TerrainIndices", BufferKind::Index, BufferUpdate::Rarely, &index_bytes))?;
		let constant_attribute_buffer = create_constant_attribute_buffer(gl)?;
		let weight_texture = create_weight_texture(gl, terrain_data)?;
		let maximum_size = gl.get_limits().maximum_texture_size.max(1) as usize;
		let mut normal_step = 1;
		while cell_count / normal_step + 1 > maximum_size {
			normal_step *= 2;
		}
		// 밉맵은 반정밀 실수 텍스처에 그릴 수 있는 기기에서만 지을 수 있다.
		let is_normal_mipmapped = gl.read_format_support(TextureFormat::Rgba16Float).is_render_target;
		let normal_size = cell_count / normal_step + 1;
		let normal_descriptor = TextureDescriptor {
			level_count: if is_normal_mipmapped { read_texture_level_count(normal_size as u32, normal_size as u32) } else { 1 },
			usage: TextureUsage { is_sampled: true, is_mipmap_generated: is_normal_mipmapped, ..TextureUsage::default() },
			..TextureDescriptor::new_plane("TerrainNormal", TextureFormat::Rgba16Float, [normal_size as u32; 2], SamplerDescriptor::new(true, if is_normal_mipmapped { MipmapFilter::Linear } else { MipmapFilter::None }, WrapMode::ClampToEdge))
		};
		let normal_texture = create_on_unit(gl, 0, || gl.create_device_texture(&normal_descriptor))?;
		let maps = Rc::new(TerrainMaps {
			weight_texture: Cell::new(weight_texture),
			normal_texture,
			map_transform: [(1.0 / terrain_data.get_width()) as f32, (1.0 / terrain_data.get_depth()) as f32, ((normal_size - 1) as f64 / normal_size as f64) as f32, (0.5 / normal_size as f64) as f32],
			layer_count: Cell::new(terrain_data.get_layer_count()),
			serial: Cell::new(0),
		});
		maps.renew();
		let mut terrain = Self {
			resolution,
			width: terrain_data.get_width(),
			depth: terrain_data.get_depth(),
			weight_resolution: terrain_data.get_weight_resolution(),
			weight_slice_count: terrain_data.get_weight_slice_count(),
			patch_size,
			patch_count,
			level_count: index_ranges.level_count,
			pixel_error: DEFAULT_PIXEL_ERROR,
			position: Vector3::zero(),
			index_starts: index_ranges.starts,
			index_counts: index_ranges.counts,
			index_count: index_ranges.indices.len(),
			index_buffer,
			constant_attribute_buffer,
			patch_list: Vec::with_capacity(patch_count * patch_count),
			errors: vec![0.0; patch_count * patch_count * index_ranges.level_count],
			levels: RefCell::new(vec![0; patch_count * patch_count]),
			vertex_data: vec![0.0; (patch_size + 1) * (patch_size + 1) * VERTEX_FLOAT_COUNT],
			maps,
			material: None,
			before_draw: None,
			normal_step,
			is_normal_mipmapped,
			is_level_colored: false,
		};
		terrain.set_pixel_error(options.pixel_error);
		for row in 0..patch_count {
			for column in 0..patch_count {
				let patch = terrain.create_patch(gl, terrain_data, column, row)?;
				terrain.patch_list.push(patch);
				terrain.update_patch_bounds(terrain_data, row * patch_count + column);
			}
		}
		terrain.update_holes(gl, terrain_data)?;
		terrain.upload_normals(gl, terrain_data, 0, 0, cell_count, cell_count);
		Ok(terrain)
	}

	//==============================================================================
	/// 조각 하나 짓기. (경계와 어긋남은 뒤에 잰다)
	//==============================================================================
	fn create_patch(&mut self, gl: &GlContext, terrain_data: &TerrainData, column: usize, row: usize) -> Result<TerrainPatch, String> {
		self.write_patch_vertices(terrain_data, column, row, 0, self.patch_size);
		let vertex_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("TerrainPatch", BufferKind::Vertex, BufferUpdate::Rarely, float_slice_to_bytes(&self.vertex_data)))?;
		let mesh = self.create_patch_mesh(gl, vertex_buffer, self.index_buffer, self.index_count)?;
		Ok(TerrainPatch { mesh, vertex_buffer, column, row, minimum_height: 0.0, maximum_height: 0.0, level: Cell::new(0), edge_mask: Cell::new(0), hole_indices: None, is_finest: false })
	}

	//==============================================================================
	/// 조각의 꼭짓점과 번호를 이은 메시 짓기. (번호는 나눠 쓰는 것이나 구멍이 있는 조각의 것)
	//==============================================================================
	fn create_patch_mesh(&self, gl: &GlContext, vertex_buffer: GlBuffer, index_buffer: GlBuffer, index_count: usize) -> Result<ToonMesh, String> {
		let mut vertex_input = VertexInputBuilder::new();
		// 자리는 0, 노멀은 1 번 어트리뷰트다. 나머지는 값 하나짜리 버퍼에서 읽는다.
		vertex_input.add_buffer(vertex_buffer, VERTEX_FLOAT_COUNT * 4, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float3, 12)]);
		add_constant_attributes(&mut vertex_input, self.constant_attribute_buffer, None, false);
		vertex_input.set_index(index_buffer, IndexFormat::Uint16);
		let body_vertex_array = gl.create_device_vertex_input(&vertex_input.get_descriptor())?;
		Ok(ToonMesh {
			mesh_id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
			body_vertex_array,
			// 모든 단계의 번호. (그릴 범위는 담을 때의 index_start 와 index_count)
			body_index_count: index_count as i32,
			outline_vertex_array: None,
			outline_index_count: 0,
			instance_buffer: self.constant_attribute_buffer,
			buffer_list: Vec::new(),
			is_skinned: false,
			has_uv: false,
			has_second_uv: false,
			bounding_center: [0.0; 3],
			bounding_radius: 0.0,
			vertex_buffer: self.constant_attribute_buffer,
			vertex_data_copy: RefCell::new(None),
			skin_buffer: None,
			uv_buffer: None,
			body_index_buffer: index_buffer,
			outline_buffer: None,
			outline_skin_buffer: None,
			outline_color_buffer: Cell::new(None),
			outline_color_source: RefCell::new(None),
			outline_color_vertex_array_list: RefCell::new(Vec::new()),
			outline_depth_buffer: None,
			outline_uv_buffer: None,
			outline_index_buffer: None,
			morph: None,
			outline_morph: None,
			morph_target_names: Vec::new(),
			morph_weights: Vec::new(),
			body_index_component_type: glow::UNSIGNED_SHORT,
			probe_bounds: None,
			point_lights: RefCell::new(None),
			// 섞어 담은 몸 꼭짓점 버퍼가 없어 인스턴스 여럿으로 묶지 않는다.
			is_skinned_drawable: true,
			drawable_input: None,
			has_vertex_color: false,
			is_pose_mirrored: false,
		})
	}

	//==============================================================================
	/// 조각의 꼭짓점을 줄 범위만큼 다시 쓰는 칸에 쓰기. (자리는 지형 기준이라 모든 조각이 같은 모형 행렬을 쓴다)
	//==============================================================================
	fn write_patch_vertices(&mut self, terrain_data: &TerrainData, patch_column: usize, patch_row: usize, first_row: usize, last_row: usize) {
		let heights = terrain_data.get_heights();
		let cell_width = terrain_data.get_cell_width();
		let cell_depth = terrain_data.get_cell_depth();
		let point_count = self.patch_size + 1;
		for row in first_row..=last_row {
			let grid_row = patch_row * self.patch_size + row;
			for column in 0..point_count {
				let grid_column = patch_column * self.patch_size + column;
				let normal = terrain_data.read_vertex_normal(grid_column, grid_row);
				let offset = (row * point_count + column) * VERTEX_FLOAT_COUNT;
				self.vertex_data[offset..offset + VERTEX_FLOAT_COUNT].copy_from_slice(&[
					(grid_column as f64 * cell_width) as f32,
					heights[grid_row * self.resolution + grid_column],
					(grid_row as f64 * cell_depth) as f32,
					normal[0] as f32,
					normal[1] as f32,
					normal[2] as f32,
				]);
			}
		}
	}

	//==============================================================================
	/// 조각의 높이 범위, 경계 구, 단계마다의 어긋남 다시 재기.
	//==============================================================================
	fn update_patch_bounds(&mut self, terrain_data: &TerrainData, patch_index: usize) {
		let patch_size = self.patch_size;
		let patch = &mut self.patch_list[patch_index];
		let errors = &mut self.errors[patch_index * self.level_count..(patch_index + 1) * self.level_count];
		let (minimum_height, maximum_height) = write_terrain_patch_errors(terrain_data, patch.column * patch_size, patch.row * patch_size, patch_size, errors);
		patch.minimum_height = minimum_height;
		patch.maximum_height = maximum_height;
		let half_width = patch_size as f64 * terrain_data.get_cell_width() * 0.5;
		let half_depth = patch_size as f64 * terrain_data.get_cell_depth() * 0.5;
		let half_height = (maximum_height - minimum_height) * 0.5;
		patch.mesh.bounding_center = [(patch.column * 2 + 1) as f64 * half_width, (minimum_height + maximum_height) * 0.5, (patch.row * 2 + 1) as f64 * half_depth];
		patch.mesh.bounding_radius = (half_width * half_width + half_height * half_height + half_depth * half_depth).sqrt();
	}

	//==============================================================================
	/// 높이 전체를 다시 올리기. (원본 updateHeights 에 네모를 주지 않은 것)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료.
	///
	/// # 돌려줌
	/// 다시 올린 조각 수.
	//==============================================================================
	pub fn update_heights(&mut self, gl: &GlContext, terrain_data: &TerrainData) -> usize {
		self.update_heights_in(gl, terrain_data, TerrainRegion { column: 0, row: 0, column_count: self.resolution, row_count: self.resolution })
	}

	//==============================================================================
	/// 바뀐 높이 올리기. (네모에 닿는 조각의 닿는 줄만, 노멀이 이웃 점을 보니 한 점 넓게 본다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료. (격자의 점 수가 다르면 하지 않는다)
	/// - `region`: 바뀐 네모. (편집 함수가 돌려준 것)
	///
	/// # 돌려줌
	/// 다시 올린 조각 수.
	//==============================================================================
	pub fn update_heights_in(&mut self, gl: &GlContext, terrain_data: &TerrainData, region: TerrainRegion) -> usize {
		if terrain_data.get_resolution() != self.resolution {
			return 0;
		}
		let last_point = self.resolution - 1;
		let first_column = region.column.saturating_sub(1);
		let first_row = region.row.saturating_sub(1);
		let last_column = (region.column + region.column_count).min(last_point);
		let last_row = (region.row + region.row_count).min(last_point);
		let patch_size = self.patch_size;
		let row_float_count = (patch_size + 1) * VERTEX_FLOAT_COUNT;
		let mut updated_count = 0;
		for patch_index in 0..self.patch_list.len() {
			let (column, row, vertex_buffer) = (self.patch_list[patch_index].column, self.patch_list[patch_index].row, self.patch_list[patch_index].vertex_buffer);
			let patch_column = column * patch_size;
			let patch_row = row * patch_size;
			if last_column < patch_column || first_column > patch_column + patch_size || last_row < patch_row || first_row > patch_row + patch_size {
				continue;
			}
			let patch_first_row = first_row.saturating_sub(patch_row);
			let patch_last_row = (last_row - patch_row).min(patch_size);
			self.write_patch_vertices(terrain_data, column, row, patch_first_row, patch_last_row);
			gl.write_device_buffer(vertex_buffer, patch_first_row * row_float_count * 4, float_slice_to_bytes(&self.vertex_data[patch_first_row * row_float_count..(patch_last_row + 1) * row_float_count]), false);
			self.update_patch_bounds(terrain_data, patch_index);
			// 그림자 캐시는 메시 번호로 드리우개가 바뀐 것을 안다.
			self.patch_list[patch_index].mesh.mesh_id = NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed);
			updated_count += 1;
		}
		self.upload_normals(gl, terrain_data, first_column, first_row, last_column, last_row);
		updated_count
	}

	//==============================================================================
	/// 구멍 전체를 다시 올리기. (원본 updateHoles 에 네모를 주지 않은 것)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료.
	///
	/// # 돌려줌
	/// 번호를 다시 지은 조각 수. 버퍼를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn update_holes(&mut self, gl: &GlContext, terrain_data: &TerrainData) -> Result<usize, String> {
		self.update_holes_in(gl, terrain_data, TerrainRegion { column: 0, row: 0, column_count: self.resolution - 1, row_count: self.resolution - 1 })
	}

	//==============================================================================
	/// 바뀐 구멍 올리기. (네모에 닿는 조각의 번호를 다시 짓는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료. (격자의 점 수가 다르면 하지 않는다)
	/// - `region`: 바뀐 칸의 네모. (paint_holes, set_hole, write_holes 가 돌려준 것)
	///
	/// # 돌려줌
	/// 번호를 다시 지은 조각 수. 버퍼를 짓지 못하면 Err(까닭). (그 조각은 앞의 모습 그대로다)
	///
	/// # 예제
	/// 지하로 들어가는 구멍 뚫기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Terrain3D, TerrainBrush, TerrainData};
	///
	/// fn open_cave(gl: &GlContext, terrain: &mut Terrain3D, terrain_data: &mut TerrainData) -> Result<(), String> {
	/// 	if let Some(region) = terrain_data.paint_holes(&TerrainBrush::new(32.0, 32.0, 3.0), true) {
	/// 		terrain.update_holes_in(gl, terrain_data, region)?;
	/// 	}
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_holes_in(&mut self, gl: &GlContext, terrain_data: &TerrainData, region: TerrainRegion) -> Result<usize, String> {
		if terrain_data.get_resolution() != self.resolution {
			return Ok(0);
		}
		let patch_size = self.patch_size;
		let mut updated_count = 0;
		for patch_index in 0..self.patch_list.len() {
			let patch = &self.patch_list[patch_index];
			let cells = TerrainRegion { column: patch.column * patch_size, row: patch.row * patch_size, column_count: patch_size, row_count: patch_size };
			if region.column + region.column_count <= cells.column || region.column >= cells.column + patch_size || region.row + region.row_count <= cells.row || region.row >= cells.row + patch_size {
				continue;
			}
			let holes = if terrain_data.has_holes() { Some(terrain_data.read_holes(cells)).filter(|holes| holes.contains(&1)) } else { None };
			if holes.is_some() || patch.hole_indices.is_some() {
				self.update_patch_holes(gl, patch_index, holes.as_deref())?;
				updated_count += 1;
			}
		}
		let patch_count = self.patch_count;
		let has_hole: Vec<bool> = self.patch_list.iter().map(|patch| patch.hole_indices.is_some()).collect();
		for (index, patch) in self.patch_list.iter_mut().enumerate() {
			patch.is_finest = has_hole[index]
				|| (patch.column > 0 && has_hole[index - 1])
				|| (patch.column + 1 < patch_count && has_hole[index + 1])
				|| (patch.row > 0 && has_hole[index - patch_count])
				|| (patch.row + 1 < patch_count && has_hole[index + patch_count]);
		}
		Ok(updated_count)
	}

	//==============================================================================
	/// 조각 하나의 구멍 올리기. (구멍이 있으면 제 번호로, 없어졌으면 나눠 쓰는 번호로)
	//==============================================================================
	fn update_patch_holes(&mut self, gl: &GlContext, patch_index: usize, holes: Option<&[u8]>) -> Result<(), String> {
		let vertex_buffer = self.patch_list[patch_index].vertex_buffer;
		let (hole_indices, mut mesh) = match holes {
			Some(holes) => {
				let indices = create_terrain_hole_indices(self.patch_size, holes);
				// 모두 뚫린 조각은 그리지 않지만 빈 버퍼는 지을 수 없어 하나를 채운다.
				let index_bytes: Vec<u8> = if indices.is_empty() { vec![0; 2] } else { indices.iter().flat_map(|index| index.to_ne_bytes()).collect() };
				let index_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("TerrainHoleIndices", BufferKind::Index, BufferUpdate::Rarely, &index_bytes))?;
				match self.create_patch_mesh(gl, vertex_buffer, index_buffer, indices.len()) {
					Ok(mesh) => (Some((index_buffer, indices.len())), mesh),
					Err(error) => {
						gl.delete_device_buffer(index_buffer);
						return Err(error);
					}
				}
			}
			None => (None, self.create_patch_mesh(gl, vertex_buffer, self.index_buffer, self.index_count)?),
		};
		let patch = &mut self.patch_list[patch_index];
		mesh.bounding_center = patch.mesh.bounding_center;
		mesh.bounding_radius = patch.mesh.bounding_radius;
		gl.delete_device_vertex_input(patch.mesh.body_vertex_array);
		if let Some((index_buffer, _)) = patch.hole_indices {
			gl.delete_device_buffer(index_buffer);
		}
		patch.mesh = mesh;
		patch.hole_indices = hole_indices;
		// 맞닿은 조각도 가장 고운 단계라 이웃에 맞출 가장자리가 없다. (구멍이 없어지면 다음 select_levels 가 다시 고른다)
		patch.level.set(0);
		patch.edge_mask.set(0);
		Ok(())
	}

	//==============================================================================
	/// 레이어 무게 그림을 새로 짓기. (원본 updateWeights 에 네모를 주지 않은 것, 레이어 수를 바꾼 뒤에도 이것을 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료.
	///
	/// # 돌려줌
	/// 텍스처를 짓지 못하면 Err(까닭). (앞의 그림을 그대로 쓴다)
	//==============================================================================
	pub fn update_weights(&mut self, gl: &GlContext, terrain_data: &TerrainData) -> Result<(), String> {
		let weight_texture = create_weight_texture(gl, terrain_data)?;
		gl.delete_device_texture(self.maps.weight_texture.replace(weight_texture));
		self.weight_resolution = terrain_data.get_weight_resolution();
		self.weight_slice_count = terrain_data.get_weight_slice_count();
		self.maps.layer_count.set(terrain_data.get_layer_count());
		self.maps.renew();
		Ok(())
	}

	//==============================================================================
	/// 바뀐 레이어 무게 올리기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `terrain_data`: 지은 때와 같은 지형 자료.
	/// - `region`: 무게 그림의 바뀐 네모. (paint_layer 가 돌려준 것)
	///
	/// # 돌려줌
	/// 무게 그림의 칸 수나 장 수가 달라 새로 지어야 하는데 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn update_weights_in(&mut self, gl: &GlContext, terrain_data: &TerrainData, region: TerrainRegion) -> Result<(), String> {
		if terrain_data.get_weight_resolution() != self.weight_resolution || terrain_data.get_weight_slice_count() != self.weight_slice_count {
			return self.update_weights(gl, terrain_data);
		}
		self.maps.layer_count.set(terrain_data.get_layer_count());
		let weights = terrain_data.read_weights(region);
		let slice_byte_count = region.column_count * region.row_count * 4;
		if slice_byte_count == 0 || weights.len() != slice_byte_count * self.weight_slice_count {
			return Ok(());
		}
		let texture = self.maps.weight_texture.get();
		create_on_unit(gl, 0, || {
			for (slice, texels) in weights.chunks_exact(slice_byte_count).enumerate() {
				let texture_region = TextureRegion { level: 0, layer: slice as u32, origin: [region.column as u32, region.row as u32], size: [region.column_count as u32, region.row_count as u32] };
				gl.write_device_texture(texture, &texture_region, TextureFormat::Rgba8Unorm, texels, region.column_count * 4);
			}
			gl.generate_device_texture_mipmap(texture);
		});
		self.maps.renew();
		Ok(())
	}

	//==============================================================================
	/// 노멀 그림의 네모 올리기. (가장 고운 단계의 노멀 x, z, 점 하나가 화소 하나)
	//==============================================================================
	fn upload_normals(&self, gl: &GlContext, terrain_data: &TerrainData, first_column: usize, first_row: usize, last_column: usize, last_row: usize) {
		let step = self.normal_step;
		let column = first_column.div_ceil(step);
		let row = first_row.div_ceil(step);
		let end_column = last_column / step + 1;
		let end_row = last_row / step + 1;
		if end_column <= column || end_row <= row {
			return;
		}
		let mut values: Vec<f32> = Vec::with_capacity((end_column - column) * (end_row - row) * 4);
		for texel_row in row..end_row {
			for texel_column in column..end_column {
				let normal = terrain_data.read_vertex_normal(texel_column * step, texel_row * step);
				values.extend_from_slice(&[normal[0] as f32, normal[2] as f32, 0.0, 1.0]);
			}
		}
		let texture_region = TextureRegion { level: 0, layer: 0, origin: [column as u32, row as u32], size: [(end_column - column) as u32, (end_row - row) as u32] };
		create_on_unit(gl, 0, || {
			gl.write_device_texture(self.maps.normal_texture, &texture_region, TextureFormat::Rgba32Float, float_slice_to_bytes(&values), (end_column - column) * 16);
			if self.is_normal_mipmapped {
				gl.generate_device_texture_mipmap(self.maps.normal_texture);
			}
		});
	}

	//==============================================================================
	/// 재질 바꾸기.
	///
	/// # 인자
	/// - `material`: 지형 재질. (None 이면 그리기 꼴의 재질, 그것도 없으면 툰 기본 재질)
	///
	/// # 예제
	/// 한 재질을 두 지형이 나눠 쓰기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Terrain3D, TerrainMaterial};
	///
	/// fn share_material(first: &mut Terrain3D, second: &mut Terrain3D, material: Rc<TerrainMaterial>) {
	/// 	first.set_material(Some(Rc::clone(&material).into()));
	/// 	second.set_material(Some(material.into()));
	/// }
	/// ```
	//==============================================================================
	pub fn set_material(&mut self, material: Option<TerrainSurfaceMaterial>) {
		// 지형 재질은 몸을 그릴 때마다 이 지형의 무게와 노멀 그림을 건다. (그림자 깊이는 텍스처를 읽지 않는다)
		self.before_draw = material.clone().map(|material| {
			let maps = Rc::clone(&self.maps);
			let before_draw: TerrainBeforeDraw = Box::new(move |shader_program, gl, program_kind| {
				if program_kind == ToonProgramKind::Solid {
					material.get_shading().bind(&maps, gl, shader_program);
				}
			});
			before_draw
		});
		self.material = material;
	}

	//==============================================================================
	/// 재질 반환.
	///
	/// # 돌려줌
	/// 지형 재질. (걸지 않았으면 None)
	//==============================================================================
	pub fn get_material(&self) -> Option<&TerrainSurfaceMaterial> {
		self.material.as_ref()
	}

	//==============================================================================
	/// 격자의 첫 점이 놓일 월드 자리 바꾸기.
	///
	/// # 인자
	/// - `x`, `y`, `z`: 월드 자리.
	//==============================================================================
	pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
		self.position = Vector3::create(x, y, z);
	}

	//==============================================================================
	/// 격자의 첫 점이 놓인 월드 자리 반환.
	///
	/// # 돌려줌
	/// 월드 자리.
	//==============================================================================
	pub fn get_position(&self) -> Vector3 {
		self.position
	}

	//==============================================================================
	/// 화면에서 허락하는 높이 어긋남 바꾸기. (작을수록 곱고 무겁다)
	///
	/// # 인자
	/// - `pixel_error`: 화소. (0 이상의 유한한 수, 0 이면 어긋남이 없는 단계만, 아니면 무시한다)
	//==============================================================================
	pub fn set_pixel_error(&mut self, pixel_error: f64) {
		if pixel_error >= 0.0 && pixel_error.is_finite() {
			self.pixel_error = pixel_error;
		}
	}

	//==============================================================================
	/// 화면에서 허락하는 높이 어긋남 반환.
	///
	/// # 돌려줌
	/// 화소. (기본 5)
	//==============================================================================
	pub fn get_pixel_error(&self) -> f64 {
		self.pixel_error
	}

	//==============================================================================
	/// 단계 색 보기. (고운 단계부터 빨강, 주황, 노랑, 초록, 하늘, 파랑, 보라, 흰색을 틴트로 준다, 단계가 알맞은지 볼 때)
	///
	/// # 인자
	/// - `is_level_colored`: 켤지.
	//==============================================================================
	pub fn set_level_colored(&mut self, is_level_colored: bool) {
		self.is_level_colored = is_level_colored;
	}

	//==============================================================================
	/// 한 변의 조각 수 반환.
	///
	/// # 돌려줌
	/// 조각 수.
	//==============================================================================
	pub fn get_patch_count(&self) -> usize {
		self.patch_count
	}

	//==============================================================================
	/// 조각 한 변의 칸 수 반환.
	///
	/// # 돌려줌
	/// 칸 수.
	//==============================================================================
	pub fn get_patch_size(&self) -> usize {
		self.patch_size
	}

	//==============================================================================
	/// 조각의 지금 단계 반환. (select_levels 가 고른 것)
	///
	/// # 인자
	/// - `column`: 조각의 x 쪽 번호.
	/// - `row`: 조각의 z 쪽 번호.
	///
	/// # 돌려줌
	/// 단계. (0 이 가장 곱다, 밖이면 None)
	//==============================================================================
	pub fn get_patch_level(&self, column: usize, row: usize) -> Option<usize> {
		if column >= self.patch_count || row >= self.patch_count {
			return None;
		}
		self.patch_list.get(row * self.patch_count + column).map(|patch| patch.level.get())
	}

	//==============================================================================
	/// 지금 단계로 모든 조각을 그릴 때의 삼각형 수. (화면 밖의 조각도 센다)
	///
	/// # 돌려줌
	/// 삼각형 수.
	//==============================================================================
	pub fn get_triangle_count(&self) -> usize {
		self.patch_list.iter().map(|patch| self.read_patch_range(patch).1).sum::<usize>() / 3
	}

	//==============================================================================
	/// 조각이 지금 그릴 번호의 시작과 수. (구멍이 있으면 제 번호 모두)
	//==============================================================================
	fn read_patch_range(&self, patch: &TerrainPatch) -> (usize, usize) {
		if let Some((_, index_count)) = patch.hole_indices {
			return (0, index_count);
		}
		let range = patch.level.get() * EDGE_COMBINATION_COUNT + patch.edge_mask.get();
		(self.index_starts[range] as usize, self.index_counts[range] as usize)
	}

	//==============================================================================
	/// 레이어 무게 그림 반환. (레이어 넷이 한 장인 배열 텍스처, 재질이 읽는다)
	///
	/// # 돌려줌
	/// 배열 텍스처. (update_weights 가 새로 지을 수 있으니 쥐지 않는다)
	//==============================================================================
	pub fn get_weight_texture(&self) -> GlTexture {
		self.maps.weight_texture.get()
	}

	//==============================================================================
	/// 노멀 그림 반환. (가장 고운 단계의 노멀 x, z)
	///
	/// # 돌려줌
	/// 텍스처.
	//==============================================================================
	pub fn get_normal_texture(&self) -> GlTexture {
		self.maps.normal_texture
	}

	//==============================================================================
	/// 레이어 수 반환. (update_weights 가 마지막으로 읽은 것)
	///
	/// # 돌려줌
	/// 레이어 수.
	//==============================================================================
	pub fn get_layer_count(&self) -> usize {
		self.maps.layer_count.get()
	}

	//==============================================================================
	/// 조각마다의 단계 고르기. (add_to_draw_queue 가 부른다, 담지 않고 단계만 볼 때 따로 부른다)
	///
	/// # 인자
	/// - `camera`: 주 카메라.
	/// - `viewport_height`: 그리는 화면의 세로 화소 수.
	//==============================================================================
	pub fn select_levels(&self, camera: &Camera3D, viewport_height: f64) {
		let lod_bias = Engine::get_engine().map_or(1.0, |engine| engine.get_lod_bias());
		let projection_scale = f64::from(camera.get_projection_matrix().get_elements()[5]).abs() * viewport_height * 0.5 * lod_bias;
		let is_orthographic = camera.is_orthographic();
		let eye_position = camera.get_eye_position();
		let eye_x = eye_position.x - self.position.x;
		let eye_y = eye_position.y - self.position.y;
		let eye_z = eye_position.z - self.position.z;
		let patch_width = self.width / self.patch_count as f64;
		let patch_depth = self.depth / self.patch_count as f64;
		let mut levels = self.levels.borrow_mut();
		for ((patch, errors), selected_level) in self.patch_list.iter().zip(self.errors.chunks_exact(self.level_count)).zip(levels.iter_mut()) {
			let distance_x = read_axis_distance(eye_x, patch.column as f64 * patch_width, (patch.column + 1) as f64 * patch_width);
			let distance_y = read_axis_distance(eye_y, patch.minimum_height, patch.maximum_height);
			let distance_z = read_axis_distance(eye_z, patch.row as f64 * patch_depth, (patch.row + 1) as f64 * patch_depth);
			let distance = if is_orthographic { 1.0 } else { (distance_x * distance_x + distance_y * distance_y + distance_z * distance_z).sqrt() };
			let mut level = if patch.is_finest { 0 } else { self.level_count - 1 };
			while level > 0 && errors[level] * projection_scale > self.pixel_error * distance {
				level -= 1;
			}
			*selected_level = level as u8;
		}
		limit_terrain_levels(&mut levels, self.patch_count);
		for (patch, &level) in self.patch_list.iter().zip(levels.iter()) {
			patch.level.set(level as usize);
			patch.edge_mask.set(read_terrain_edge_mask(&levels, self.patch_count, patch.column, patch.row));
		}
	}

	//==============================================================================
	/// 그리기 줄에 담기. (단계를 고르고 조각마다 메시 하나, 화면 밖의 조각은 그리기 줄이 거른다)
	///
	/// # 인자
	/// - `draw_queue`: 그리기 줄.
	/// - `camera`: 주 카메라.
	/// - `viewport_height`: 그리는 화면의 세로 화소 수.
	/// - `options`: 모든 조각의 그리기 꼴. (DrawQueue3D::add_mesh 의 꼴, casts_shadow, receives_shadow, line_id, stencil 같은 것)
	///   line_id 를 주지 않으면 모든 조각이 첫 조각의 담은 차례 번호를 같이 쓴다. (조각 사이에 화면 바깥선이 생기지 않게)
	///   index_start 와 index_count 는 지형이 단계마다 정하니 읽지 않는다. 단계 색 보기를 켜면 tint_color 도, 지형 재질을 걸면 material 과 mesh_material 과 on_before_draw 도 지형이 정한다.
	//==============================================================================
	pub fn add_to_draw_queue<'a>(&'a self, draw_queue: &mut DrawQueue3D<'a>, camera: &Camera3D, viewport_height: f64, options: ToonDrawOptions<'a>) {
		self.select_levels(camera, viewport_height);
		self.maps.renew();
		let mut patch_options = options;
		patch_options.line_id = options.line_id.or(Some(draw_queue.get_item_count() as u32 % SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1));
		match &self.material {
			Some(TerrainSurfaceMaterial::Lit(material)) => {
				let lit_material: &LitMaterial = material;
				patch_options.material = None;
				patch_options.mesh_material = Some(lit_material);
			}
			Some(TerrainSurfaceMaterial::Toon(material)) => {
				patch_options.material = Some(material);
				patch_options.mesh_material = None;
			}
			None => {}
		}
		if let Some(before_draw) = &self.before_draw {
			patch_options.on_before_draw = Some(before_draw);
		}
		let model_matrix = Matrix4::create_translation(self.position.x, self.position.y, self.position.z);
		for patch in &self.patch_list {
			let (index_start, index_count) = self.read_patch_range(patch);
			if index_count == 0 {
				// 모두 뚫린 조각은 그릴 것이 없다.
				continue;
			}
			patch_options.index_start = index_start as _;
			patch_options.index_count = index_count as _;
			if self.is_level_colored {
				patch_options.tint_color = LEVEL_COLORS[patch.level.get().min(LEVEL_COLORS.len() - 1)];
			}
			draw_queue.add_mesh(&patch.mesh, &model_matrix, patch_options);
		}
	}

	//==============================================================================
	/// 지형 좌표의 경계 상자 반환. (첫 점이 원점, update_heights 가 올린 높이까지)
	///
	/// # 돌려줌
	/// 상자. (월드의 상자는 get_position 을 더한다)
	///
	/// # 예제
	/// 언덕의 높이
	/// ```rust,no_run
	/// use vanilla::{GlContext, Terrain3D, Terrain3DOptions, TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// fn read_hill_height(gl: &GlContext) -> Result<f64, String> {
	/// 	let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).ok_or("wrong size")?;
	/// 	let mut brush = TerrainBrush::new(64.0, 64.0, 40.0);
	/// 	brush.strength = 3.0;
	/// 	terrain_data.raise_heights(&brush);
	/// 	Ok(Terrain3D::new(gl, &terrain_data, &Terrain3DOptions::default())?.get_bounds().maximum[1])
	/// }
	/// ```
	//==============================================================================
	pub fn get_bounds(&self) -> SceneBounds3D {
		let (minimum_height, maximum_height) = self.patch_list.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(minimum, maximum), patch| (minimum.min(patch.minimum_height), maximum.max(patch.maximum_height)));
		SceneBounds3D { minimum: [0.0, minimum_height, 0.0], maximum: [self.width, maximum_height, self.depth] }
	}

	//==============================================================================
	/// 월드 자리의 땅 높이 읽기.
	///
	/// # 인자
	/// - `terrain_data`: 지형 자료.
	/// - `x`: 월드 x.
	/// - `z`: 월드 z.
	///
	/// # 돌려줌
	/// 월드 y. (지형 밖이면 가장 가까운 가장자리)
	//==============================================================================
	pub fn read_world_height(&self, terrain_data: &TerrainData, x: f64, z: f64) -> f64 {
		terrain_data.read_height(x - self.position.x, z - self.position.z) + self.position.y
	}

	//==============================================================================
	/// 월드의 광선으로 맞히기. (TerrainData::raycast 를 월드 자리로)
	///
	/// # 인자
	/// - `terrain_data`: 지형 자료.
	/// - `origin`: 월드 시작 자리.
	/// - `direction`: 방향. (길이는 상관없다)
	/// - `maximum_distance`: 볼 거리. (미터, 끝없이 보려면 f64::INFINITY)
	///
	/// # 돌려줌
	/// 맞은 거리와 월드 자리와 노멀. (맞지 않으면 None)
	///
	/// # 예제
	/// 옮긴 지형을 내려다보기
	/// ```rust,no_run
	/// use vanilla::{Terrain3D, TerrainData, Vector3};
	///
	/// fn read_ground(terrain: &Terrain3D, terrain_data: &TerrainData) -> Option<f64> {
	/// 	let hit = terrain.raycast(terrain_data, Vector3::create(0.0, 100.0, 0.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY)?;
	/// 	Some(hit.position.y)
	/// }
	/// ```
	//==============================================================================
	pub fn raycast(&self, terrain_data: &TerrainData, origin: Vector3, direction: Vector3, maximum_distance: f64) -> Option<TerrainRaycastHit> {
		let position = self.position;
		let mut hit = terrain_data.raycast(Vector3::create(origin.x - position.x, origin.y - position.y, origin.z - position.z), direction, maximum_distance)?;
		hit.position = Vector3::create(hit.position.x + position.x, hit.position.y + position.y, hit.position.z + position.z);
		Some(hit)
	}

	//==============================================================================
	/// 파괴. (버퍼와 그림을 지운다, 재질은 남긴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(self, gl: &GlContext) {
		for patch in &self.patch_list {
			gl.delete_device_vertex_input(patch.mesh.body_vertex_array);
			gl.delete_device_buffer(patch.vertex_buffer);
			if let Some((index_buffer, _)) = patch.hole_indices {
				gl.delete_device_buffer(index_buffer);
			}
		}
		gl.delete_device_buffer(self.index_buffer);
		gl.delete_device_buffer(self.constant_attribute_buffer);
		gl.delete_device_texture(self.maps.weight_texture.get());
		gl.delete_device_texture(self.maps.normal_texture);
	}
}

//==============================================================================
/// 레이어 무게 그림 짓기. (레이어 넷이 한 장인 배열 텍스처, 밉맵까지)
//==============================================================================
fn create_weight_texture(gl: &GlContext, terrain_data: &TerrainData) -> Result<GlTexture, String> {
	let weight_resolution = terrain_data.get_weight_resolution() as u32;
	create_on_unit(gl, 0, || {
		let texture = gl.create_device_texture(&TextureDescriptor {
			shape: TextureShape::Array(terrain_data.get_weight_slice_count() as u32),
			level_count: read_texture_level_count(weight_resolution, weight_resolution),
			usage: TextureUsage { is_sampled: true, is_mipmap_generated: true, ..TextureUsage::default() },
			initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[terrain_data.get_weights()] }),
			..TextureDescriptor::new_plane("TerrainWeight", TextureFormat::Rgba8Unorm, [weight_resolution; 2], SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::ClampToEdge))
		})?;
		gl.generate_device_texture_mipmap(texture);
		Ok(texture)
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::base::seededrandom::SeededRandom;
	use crate::graphics3d::terraindata::tests::create_brush;
	use crate::graphics3d::terraindata::TerrainDataOptions;
	use std::collections::BTreeSet;

	const PATCH_SIZE: usize = 16;
	const POINT_COUNT: usize = PATCH_SIZE + 1;

	//==============================================================================
	/// 가장자리(비트 하나)에서 삼각형의 변이 놓인 점과 변 길이의 합. (변의 두 끝이 모두 그 가장자리에 있는 것)
	//==============================================================================
	fn read_edge_points(ranges: &TerrainIndices, range: usize, edge: usize) -> (Vec<usize>, usize) {
		let read_along = |point: u16| {
			let column = usize::from(point) % POINT_COUNT;
			let row = usize::from(point) / POINT_COUNT;
			match edge {
				EDGE_LEFT => (column == 0).then_some(row),
				EDGE_RIGHT => (column == PATCH_SIZE).then_some(row),
				EDGE_TOP => (row == 0).then_some(column),
				_ => (row == PATCH_SIZE).then_some(column),
			}
		};
		let mut points = BTreeSet::new();
		let mut length = 0;
		for triangle in ranges.indices[ranges.starts[range] as usize..(ranges.starts[range] + ranges.counts[range]) as usize].chunks_exact(3) {
			for side in 0..3 {
				if let (Some(first), Some(second)) = (read_along(triangle[side]), read_along(triangle[(side + 1) % 3])) {
					points.insert(first);
					points.insert(second);
					length += first.abs_diff(second);
				}
			}
		}
		(points.into_iter().collect(), length)
	}

	#[test]
	fn hole_indices_leave_out_the_open_cells() {
		let ranges = create_terrain_indices(PATCH_SIZE);
		let finest = &ranges.indices[..ranges.counts[0] as usize];
		let mut holes = vec![0u8; PATCH_SIZE * PATCH_SIZE];
		assert_eq!(create_terrain_hole_indices(PATCH_SIZE, &holes), finest);
		holes[3 * PATCH_SIZE + 5] = 1;
		let start = (3 * PATCH_SIZE + 5) * 6;
		assert_eq!(create_terrain_hole_indices(PATCH_SIZE, &holes), [&finest[..start], &finest[start + 6..]].concat());
		holes.fill(1);
		assert!(create_terrain_hole_indices(PATCH_SIZE, &holes).is_empty());
	}

	#[test]
	fn indices_cover_the_patch_and_match_neighbours() {
		let ranges = create_terrain_indices(PATCH_SIZE);
		assert_eq!((ranges.level_count, ranges.counts[0], ranges.counts[4 * 16]), (5, (PATCH_SIZE * PATCH_SIZE * 6) as u32, 6));
		for level in 0..ranges.level_count - 1 {
			let step = 1 << level;
			for edge_mask in 0..EDGE_COMBINATION_COUNT {
				let range = level * EDGE_COMBINATION_COUNT + edge_mask;
				let mut double_area = 0;
				for triangle in ranges.indices[ranges.starts[range] as usize..(ranges.starts[range] + ranges.counts[range]) as usize].chunks_exact(3) {
					let [first, second, third] = [triangle[0], triangle[1], triangle[2]].map(|point| ((usize::from(point) % POINT_COUNT) as i32, (usize::from(point) / POINT_COUNT) as i32));
					// 위에서 본 넓이. (위쪽을 보는 면이면 양수)
					let area = (second.1 - first.1) * (third.0 - first.0) - (second.0 - first.0) * (third.1 - first.1);
					assert!(area > 0, "뒤집히거나 넓이 없는 면 {level}/{edge_mask}");
					double_area += area;
				}
				assert_eq!(double_area as usize, PATCH_SIZE * PATCH_SIZE * 2, "넓이 {level}/{edge_mask}");
				for edge in [EDGE_LEFT, EDGE_RIGHT, EDGE_TOP, EDGE_BOTTOM] {
					// 이웃이 거칠면 그 가장자리의 점은 거친 단계의 점과 같다.
					let edge_step = if edge_mask & edge != 0 { step * 2 } else { step };
					assert_eq!(read_edge_points(&ranges, range, edge), ((0..=PATCH_SIZE).step_by(edge_step).collect(), PATCH_SIZE), "가장자리 {level}/{edge_mask}/{edge}");
				}
			}
		}
		assert_eq!(create_terrain_indices(128).indices.iter().max(), Some(&(129 * 129 - 1)));
	}

	#[test]
	fn neighbour_levels_differ_by_one_at_most() {
		let mut seeded_random = SeededRandom::new(3);
		for _ in 0..50 {
			let before: Vec<u8> = (0..64).map(|_| seeded_random.next_int(0, 6) as u8).collect();
			let mut levels = before.clone();
			limit_terrain_levels(&mut levels, 8);
			for index in 0..64usize {
				// 낮춘 만큼만: 어느 조각에서 그 거리만큼 오른 단계와 같다. (그러면 이웃 차도 1 까지다)
				let expected = (0..64usize).map(|other| before[other] as usize + (other % 8).abs_diff(index % 8) + (other / 8).abs_diff(index / 8)).min().unwrap();
				assert_eq!(levels[index] as usize, expected);
			}
		}
		assert_eq!(read_terrain_edge_mask(&[1, 2, 1, 2, 1, 2, 1, 2, 1], 3, 1, 1), 15);
		assert_eq!(read_terrain_edge_mask(&[1, 2, 1, 1], 2, 0, 0), 2);
		assert_eq!(read_terrain_edge_mask(&[2, 1, 2, 2], 2, 1, 0), 9);
	}

	#[test]
	fn patch_errors_measure_the_coarse_surface() {
		let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 33, width: 32.0, depth: 32.0, ..TerrainDataOptions::default() }).unwrap();
		terrain_data.add_height_noise(&create_brush(16.0, 16.0, 60.0, 6.0, 0.0), 11.0, 4);
		let mut errors = [0.0; 5];
		let (minimum_height, maximum_height) = write_terrain_patch_errors(&terrain_data, 16, 0, 16, &mut errors);
		let mut previous_error: f64 = 0.0;
		for (level, &patch_error) in errors.iter().enumerate().take(4) {
			let step = 1 << level;
			let mut coarse = TerrainData::create(&TerrainDataOptions { resolution: 16 / step + 1, width: 16.0, depth: 16.0, ..TerrainDataOptions::default() }).unwrap();
			for row in 0..coarse.get_resolution() {
				for column in 0..coarse.get_resolution() {
					coarse.set_height(column, row, terrain_data.get_height(16 + column * step, row * step));
				}
			}
			for row in 0..=16 {
				for column in 0..=16 {
					previous_error = previous_error.max((terrain_data.get_height(16 + column, row) - coarse.read_height(column as f64, row as f64)).abs());
				}
			}
			assert!((patch_error - previous_error).abs() < 1e-5, "단계 {level}: {patch_error} / {previous_error}");
		}
		assert!(errors[4] >= errors[3] && errors[4] > errors[1] && errors[1] > 0.0);
		let heights = terrain_data.read_heights(TerrainRegion { column: 16, row: 0, column_count: 17, row_count: 17 });
		assert_eq!((minimum_height, maximum_height), (f64::from(heights.iter().copied().fold(f32::INFINITY, f32::min)), f64::from(heights.iter().copied().fold(f32::NEG_INFINITY, f32::max))));
	}
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod gltests {
	use super::*;
	use crate::graphics3d::shadowmap::ShadowMap;
	use crate::graphics3d::terraindata::tests::create_brush;
	use crate::graphics3d::terraindata::TerrainDataOptions;
	use crate::graphics3d::toon::toonrenderer::ToonRenderer;
	use glow::HasContext;

	//==============================================================================
	/// 시험용 판. (RGBA8 색, 깊이 24)
	//==============================================================================
	pub(crate) struct Screen<'a> {
		pub(crate) gl: &'a GlContext,
		framebuffer: glow::Framebuffer,
		width: i32,
		height: i32,
	}

	impl<'a> Screen<'a> {
		//==============================================================================
		/// 판 짓기.
		//==============================================================================
		pub(crate) fn new(gl: &'a GlContext, width: i32, height: i32) -> Self {
			let raw = gl.read_opengl("raw");
			unsafe {
				let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let depth = gl.create_renderbuffer().unwrap();
				raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
				gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, width, height);
				let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
				raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
				assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
				Self { gl, framebuffer, width, height }
			}
		}

		//==============================================================================
		/// 자홍 바탕 위에 그리기 줄을 그리고 화소 읽기. (첫 행이 아래)
		//==============================================================================
		pub(crate) fn draw(&self, renderer: &mut ToonRenderer, camera: &Camera3D, draw_queue: &DrawQueue3D) -> Vec<u8> {
			let raw = self.gl.read_opengl("raw");
			unsafe {
				crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
				crate::core::glstatecache::viewport(self.gl, 0, 0, self.width, self.height);
				crate::core::glstatecache::depth_mask(self.gl, true);
				raw.clear_color(1.0, 0.0, 1.0, 1.0);
				raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
			draw_queue.draw(self.gl, renderer, camera);
			let mut pixels = vec![0u8; (self.width * self.height * 4) as usize];
			unsafe {
				crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
				raw.read_pixels(0, 0, self.width, self.height, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
				assert_eq!(raw.get_error(), glow::NO_ERROR);
			}
			pixels
		}

		//==============================================================================
		/// 지형 하나를 그리고 화소 읽기. (그림자 판이 있으면 먼저 그린다)
		//==============================================================================
		pub(crate) fn draw_terrain(&self, renderer: &mut ToonRenderer, camera: &Camera3D, terrain: &Terrain3D, shadow_map: Option<&ShadowMap>, options: ToonDrawOptions) -> Vec<u8> {
			let mut draw_queue = DrawQueue3D::new();
			terrain.add_to_draw_queue(&mut draw_queue, camera, f64::from(self.height), options);
			if let Some(shadow_map) = shadow_map {
				draw_queue.draw_shadows(self.gl, renderer, shadow_map);
			}
			self.draw(renderer, camera, &draw_queue)
		}
	}

	//==============================================================================
	/// 두 그림에서 다른 화소의 수.
	//==============================================================================
	fn count_different(first: &[u8], second: &[u8]) -> usize {
		first.chunks_exact(4).zip(second.chunks_exact(4)).filter(|(first_texel, second_texel)| first_texel != second_texel).count()
	}

	//==============================================================================
	/// 320 x 240 화면의 원근 카메라. (바로 내려다보면 위쪽은 -z)
	//==============================================================================
	fn create_camera(eye: [f64; 3], look: [f64; 3], field_of_view: f64) -> Camera3D {
		let mut camera = Camera3D::new();
		camera.set_perspective(field_of_view, 0.1, 2000.0);
		camera.set_aspect_ratio(320.0 / 240.0);
		let is_vertical = (look[0] - eye[0]).abs() + (look[2] - eye[2]).abs() < 1e-6;
		camera.look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(look[0], look[1], look[2]), if is_vertical { Vector3::create(0.0, 0.0, -1.0) } else { Vector3::up() });
		camera
	}

	//==============================================================================
	/// 바탕 색(자홍) 화소 수.
	//==============================================================================
	fn count_background(pixels: &[u8]) -> usize {
		pixels.chunks_exact(4).filter(|texel| texel[..3] == [255, 0, 255]).count()
	}

	//==============================================================================
	/// 모든 조각의 단계.
	//==============================================================================
	fn read_levels(terrain: &Terrain3D) -> Vec<usize> {
		(0..terrain.get_patch_count().pow(2)).map(|index| terrain.get_patch_level(index % terrain.get_patch_count(), index / terrain.get_patch_count()).unwrap()).collect()
	}

	#[test]
	fn mixed_levels_leave_no_gaps() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, 320, 240);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_light([-0.4, -1.0, -0.3], [1.0; 3], [0.3; 3], [0.3; 3]);
		// 칸마다 높이가 크게 다른 땅, 어긋남을 크게 허락해 단계를 섞는다.
		let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 257, width: 256.0, depth: 256.0, ..TerrainDataOptions::default() }).unwrap();
		terrain_data.add_height_noise(&create_brush(128.0, 128.0, 400.0, 30.0, 0.0), 37.0, 1);
		terrain_data.add_height_noise(&create_brush(128.0, 128.0, 400.0, 4.0, 0.0), 5.0, 2);
		let mut terrain = Terrain3D::new(gl, &terrain_data, &Terrain3DOptions { patch_size: 16, pixel_error: 4.0 }).unwrap();
		let mut used_levels = std::collections::BTreeSet::new();
		for (eye, look) in [([128.0, 160.0, 128.0], [128.0, 0.0, 128.0]), ([60.0, 90.0, 90.0], [110.0, 0.0, 110.0]), ([200.0, 45.0, 128.0], [150.0, 0.0, 120.0]), ([30.0, 60.0, 30.0], [70.0, 0.0, 70.0])] {
			let pixels = screen.draw_terrain(&mut renderer, &create_camera(eye, look, std::f64::consts::FRAC_PI_4), &terrain, None, ToonDrawOptions::default());
			assert_eq!(count_background(&pixels), 0, "틈으로 바탕이 보인다 {eye:?}");
			let levels: std::collections::BTreeSet<usize> = read_levels(&terrain).into_iter().collect();
			assert!(levels.len() >= 2, "단계가 섞이지 않았다 {eye:?}");
			used_levels.extend(levels);
		}
		assert!(used_levels.len() >= 3);

		// 단계와 컬링.
		let far_camera = create_camera([128.0, 40.0, 250.0], [128.0, 0.0, 0.0], std::f64::consts::FRAC_PI_3);
		screen.draw_terrain(&mut renderer, &far_camera, &terrain, None, ToonDrawOptions::default());
		assert!(terrain.get_patch_level(8, 15) < terrain.get_patch_level(8, 0));
		assert_eq!(terrain.get_patch_level(16, 0), None);
		assert!(terrain.get_triangle_count() < 256 * 256);
		let drawn_count = renderer.get_frame_statistics().drawn_object_count;
		assert!(drawn_count > 0 && drawn_count < 256, "{drawn_count}");
		terrain.set_pixel_error(0.0);
		screen.draw_terrain(&mut renderer, &far_camera, &terrain, None, ToonDrawOptions::default());
		assert!(read_levels(&terrain).iter().all(|&level| level == 0));
		assert_eq!(terrain.get_triangle_count(), 256 * 256 * 2);
		terrain.set_pixel_error(-1.0);
		assert_eq!(terrain.get_pixel_error(), 0.0);
		terrain.destroy(gl);
	}

	#[test]
	fn edits_match_a_fresh_terrain_and_cast_shadows() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let raw = gl.read_opengl("raw");
		let screen = Screen::new(gl, 320, 240);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let mut terrain_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
		terrain_data.add_height_noise(&create_brush(64.0, 64.0, 200.0, 8.0, 0.0), 40.0, 9);
		let terrain_options = Terrain3DOptions { patch_size: 32, ..Terrain3DOptions::default() };
		let mut terrain = Terrain3D::new(gl, &terrain_data, &terrain_options).unwrap();
		let camera = create_camera([64.0, 70.0, 130.0], [64.0, 0.0, 60.0], std::f64::consts::FRAC_PI_3);
		let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
		shadow_map.update_light_matrix(Vector3::create(64.0, 0.0, 64.0), Vector3::create(-0.8, -0.5, -0.3), 100.0, 0.1, 400.0);
		renderer.set_light([-0.8, -0.5, -0.3], [1.0; 3], [0.3; 3], [0.3; 3]);
		renderer.set_shadow(Some(&shadow_map), 1.0);
		let draw = |renderer: &mut ToonRenderer, camera: &Camera3D, terrain: &Terrain3D, is_shadowed: bool| screen.draw_terrain(renderer, camera, terrain, is_shadowed.then_some(&shadow_map), ToonDrawOptions::default());
		// 그림자 캐시가 드리우개를 구워 두게 여러 번 그린 뒤 고친다.
		let mut before_pixels = Vec::new();
		for _ in 0..6 {
			before_pixels = draw(&mut renderer, &camera, &terrain, true);
		}
		let region = terrain_data.raise_heights(&create_brush(48.0, 48.0, 6.0, 20.0, 0.5)).unwrap();
		assert_eq!(terrain.update_heights_in(gl, &terrain_data, region), 1, "조각 안의 편집은 조각 하나");
		let region = terrain_data.raise_heights(&create_brush(64.0, 64.0, 3.0, 5.0, 0.5)).unwrap();
		assert_eq!(terrain.update_heights_in(gl, &terrain_data, region), 4, "네 조각이 만나는 곳");
		let region = terrain_data.set_height(31, 80, 3.0).unwrap();
		assert_eq!(terrain.update_heights_in(gl, &terrain_data, region), 2, "노멀이 바뀌는 옆 조각");
		let region = terrain_data.paint_layer(&create_brush(64.0, 64.0, 20.0, 1.0, 0.5), 2).unwrap();
		terrain.update_weights_in(gl, &terrain_data, region).unwrap();
		let edited_pixels = draw(&mut renderer, &camera, &terrain, true);
		assert!(count_different(&before_pixels, &edited_pixels) > 100);
		let mut fresh_terrain = Terrain3D::new(gl, &terrain_data, &terrain_options).unwrap();
		let fresh_pixels = draw(&mut renderer, &camera, &fresh_terrain, true);
		assert_eq!(count_different(&edited_pixels, &fresh_pixels), 0, "고친 지형은 새로 지은 지형과 같은 화면");
		// 고친 버퍼와 그림의 값.
		for (patch, fresh_patch) in terrain.patch_list.iter().zip(&fresh_terrain.patch_list) {
			assert!(gl.read_device_buffer(patch.vertex_buffer) == gl.read_device_buffer(fresh_patch.vertex_buffer));
		}
		assert_eq!(terrain.errors, fresh_terrain.errors);
		let mut weight_texels = vec![0u8; 128 * 128 * 4];
		unsafe {
			let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.framebuffer_texture_layer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, Some(terrain.get_weight_texture()), 0, 0);
			raw.read_pixels(0, 0, 128, 128, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut weight_texels)));
		}
		assert!(weight_texels == terrain_data.get_weights()[..128 * 128 * 4] && weight_texels[(64 * 128 + 64) * 4 + 2] == 255);

		// 그림자와 옮기기.
		let no_caster_pixels = screen.draw_terrain(&mut renderer, &camera, &fresh_terrain, Some(&shadow_map), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
		assert!(count_different(&fresh_pixels, &no_caster_pixels) > 100, "드리우지 않게 하면 그림자가 없다");
		renderer.set_shadow(None, 1.0);
		let still_pixels = draw(&mut renderer, &camera, &fresh_terrain, false);
		assert!(count_different(&fresh_pixels, &still_pixels) > 100, "그림자가 진다");
		fresh_terrain.set_position(-64.0, 16.0, 32.0);
		let moved_pixels = draw(&mut renderer, &create_camera([0.0, 86.0, 162.0], [0.0, 16.0, 92.0], std::f64::consts::FRAC_PI_3), &fresh_terrain, false);
		assert_eq!(count_different(&still_pixels, &moved_pixels), 0, "지형과 카메라를 같이 옮기면 같은 화면");
		let world_height = fresh_terrain.read_world_height(&terrain_data, -16.0, 80.0);
		assert_eq!(world_height - terrain_data.read_height(48.0, 48.0), 16.0);
		let hit = fresh_terrain.raycast(&terrain_data, Vector3::create(-16.0, 200.0, 80.0), Vector3::create(0.0, -1.0, 0.0), f64::INFINITY).unwrap();
		assert_eq!(hit.position.y, world_height);
		draw(&mut renderer, &create_camera([64.0, 70.0, 500.0], [64.0, 70.0, 900.0], std::f64::consts::FRAC_PI_3), &fresh_terrain, false);
		assert_eq!(renderer.get_frame_statistics().drawn_object_count, 0, "등진 지형은 그리지 않는다");
		terrain.destroy(gl);
		fresh_terrain.destroy(gl);
	}

	//==============================================================================
	/// 구멍: 뚫린 넓이, 단계, 새로 지은 지형과의 견주기, 모두 뚫린 조각, 메우기, 그림자. (원본 terrain3dchrome.test.mjs 의 5 번과 같은 값)
	//==============================================================================
	#[test]
	fn holes_open_the_drawn_ground() {
		let context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		crate::core::glstatecache::attach(&context);
		let gl: &GlContext = &context;
		let screen = Screen::new(gl, 320, 240);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_light([-0.8, -0.5, -0.3], [1.0; 3], [0.3; 3], [0.3; 3]);
		let mut hole_data = TerrainData::create(&TerrainDataOptions::default()).unwrap();
		let terrain_options = Terrain3DOptions { patch_size: 32, pixel_error: 8.0, ..Terrain3DOptions::default() };
		let mut terrain = Terrain3D::new(gl, &hole_data, &terrain_options).unwrap();
		let camera = create_camera([64.0, 60.0, 64.0], [64.0, 0.0, 64.0], std::f64::consts::FRAC_PI_3);
		let draw = |renderer: &mut ToonRenderer, terrain: &Terrain3D| screen.draw_terrain(renderer, &camera, terrain, None, ToonDrawOptions::default());
		let solid_pixels = draw(&mut renderer, &terrain);
		assert_eq!(count_background(&solid_pixels), 0);
		let region = hole_data.paint_holes(&create_brush(64.0, 64.0, 6.0, 1.0, 0.5), true).unwrap();
		assert_eq!(terrain.update_holes_in(gl, &hole_data, region), Ok(4), "네 조각이 만나는 곳의 구멍");
		let hole_pixels = draw(&mut renderer, &terrain);
		assert_eq!(count_background(&hole_pixels), 1344, "뚫린 넓이");
		terrain.select_levels(&create_camera([64.0, 3000.0, 64.0], [64.0, 0.0, 64.0], std::f64::consts::FRAC_PI_3), 240.0);
		assert_eq!([(1, 1), (0, 1), (0, 0)].map(|(column, row)| terrain.get_patch_level(column, row)), [Some(0), Some(0), Some(1)]);
		let mut fresh_terrain = Terrain3D::new(gl, &hole_data, &terrain_options).unwrap();
		assert_eq!(count_different(&hole_pixels, &draw(&mut renderer, &fresh_terrain)), 0, "뚫은 지형은 새로 지은 지형과 같은 화면");
		// 조각 하나를 모두 뚫은 것.
		hole_data.write_holes(TerrainRegion { column: 32, row: 32, column_count: 32, row_count: 32 }, &[1; 1024]);
		fresh_terrain.update_holes(gl, &hole_data).unwrap();
		draw(&mut renderer, &fresh_terrain);
		assert_eq!(renderer.get_frame_statistics().drawn_object_count, 15, "모두 뚫린 조각은 그리지 않는다");
		hole_data.write_holes(TerrainRegion { column: 0, row: 0, column_count: 128, row_count: 128 }, &[0; 128 * 128]);
		assert_eq!(terrain.update_holes(gl, &hole_data), Ok(4), "메운 조각");
		assert_eq!(count_different(&solid_pixels, &draw(&mut renderer, &terrain)), 0, "메우면 처음 화면");
		terrain.destroy(gl);
		fresh_terrain.destroy(gl);
	}
}
