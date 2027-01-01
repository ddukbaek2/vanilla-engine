//==============================================================================
//! 월드의 면과 빛과 광선 추적.
//! - 빛의 단위는 엔진의 확산 바탕빛과 같다. 값은 받는 빛 ÷ π, 곧 흰 면이 내보내는 밝기다. 해와 점광의 색은 정면으로 받은 흰 면의 밝기다. (바탕색 x 색 x N.L)
//! - 광선 하나가 가져오는 빛: 맞은 면의 빛남 + 튕길 몫 x (빛의 직접 빛 + 다음 광선이 가져오는 빛), 맞은 것이 없으면 하늘이다.
//!   bounce_count 번째로 맞은 면에서는 빛남만 받고 멈춘다. (튕기는 수가 n 이면 빛은 많아야 n 번 튕겨 온다)
//! - 뒷면(감기가 시계 쪽)은 빛을 내지도 튕기지도 않는 검은 면이다. 양면 재질이면 앞면으로 본다. 닫힌 벽 속의 텍셀은 뒷면만 봐서 가려낼 수 있다.
//! - 점광의 감쇠와 스포트라이트의 각 감쇠는 엔진 셰이더와 같은 식이다.
//==============================================================================
use crate::bvh::{BoundingVolumeTree, Hit, Ray};
use crate::math;
use crate::sampling::{create_basis, sample_cosine, Random};
use crate::vector::Vector;
use std::sync::Arc;
use vanilla::SphericalHarmonics;

//==============================================================================
/// 풀어 둔 색 그림. (읽으면 선형)
//==============================================================================
#[derive(Clone, Debug)]
pub struct TextureImage {
	pub width: u32,
	pub height: u32,
	/// 화소마다의 바이트 셋. (sRGB, 큰 그림 여럿을 들어도 자리를 덜 쓰게 읽을 때 푼다)
	pub pixels: Vec<[u8; 3]>,
	/// 바이트마다의 선형 값.
	pub linear_table: [f32; 256],
}

impl TextureImage {
	//==============================================================================
	/// 되풀이하며 쌍선형으로 읽기.
	//==============================================================================
	fn read(&self, uv: [f32; 2]) -> Vector {
		let x = (uv[0] - uv[0].floor()) * self.width as f32 - 0.5;
		let y = (uv[1] - uv[1].floor()) * self.height as f32 - 0.5;
		let (column, row) = (x.floor(), y.floor());
		let (blend_x, blend_y) = (x - column, y - row);
		let read_pixel = |column: i64, row: i64| {
			let [red, green, blue] = self.pixels[(row.rem_euclid(self.height as i64) * self.width as i64 + column.rem_euclid(self.width as i64)) as usize].map(|value| self.linear_table[value as usize]);
			Vector::new(red, green, blue)
		};
		let (column, row) = (column as i64, row as i64);
		(read_pixel(column, row) * (1.0 - blend_x) + read_pixel(column + 1, row) * blend_x) * (1.0 - blend_y) + (read_pixel(column, row + 1) * (1.0 - blend_x) + read_pixel(column + 1, row + 1) * blend_x) * blend_y
	}
}

//==============================================================================
/// 재질이 빛을 다루는 꼴.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceModel {
	/// 바탕색을 그대로 튕긴다.
	Lambert,
	/// 금속과 거칠기로 튕길 몫을 셈한다.
	Lit,
	/// 튕기지 않고 빛남만 낸다.
	Unlit,
}

//==============================================================================
/// 재질.
//==============================================================================
#[derive(Clone, Debug)]
pub struct SurfaceMaterial {
	pub base_color: Vector,
	pub emissive: Vector,
	pub metallic: f32,
	pub roughness: f32,
	pub model: SurfaceModel,
	pub is_double_sided: bool,
	pub base_color_texture: Option<Arc<TextureImage>>,
	pub emissive_texture: Option<Arc<TextureImage>>,
}

impl SurfaceMaterial {
	//==============================================================================
	/// 튕길 몫과 빛남. (꼭짓점 색과 그림까지, Lit 은 유니티 URP 의 Meta 패스와 같은 셈: 확산 + 반사 x 거칠기^2 x 0.5)
	//==============================================================================
	fn read_response(&self, vertex_color: Vector, uv: [f32; 2]) -> (Vector, Vector) {
		let base_color = self.base_color.scale(vertex_color).scale(self.base_color_texture.as_ref().map_or(Vector::new(1.0, 1.0, 1.0), |texture| texture.read(uv)));
		let emission = self.emissive.scale(self.emissive_texture.as_ref().map_or(Vector::new(1.0, 1.0, 1.0), |texture| texture.read(uv)));
		let albedo = match self.model {
			SurfaceModel::Lambert => {
				base_color
			}
			SurfaceModel::Lit => {
				let reflectance = Vector::new(0.04, 0.04, 0.04) * (1.0 - self.metallic) + base_color * self.metallic;
				base_color * (0.96 * (1.0 - self.metallic)) + reflectance * (self.roughness * self.roughness * 0.5)
			}
			SurfaceModel::Unlit => {
				Vector::ZERO
			}
		};
		(albedo.minimum(Vector::new(1.0, 1.0, 1.0)), emission)
	}
}

//==============================================================================
/// 빛의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub enum LightKind {
	/// 나란한 빛. (direction 은 나아가는 쪽, angular_radius 는 빛 원반의 반각)
	Directional { direction: Vector, angular_radius: f32 },
	/// 점광과 스포트라이트. (spot 은 나아가는 쪽과 각 감쇠의 배와 더하기)
	Point { position: Vector, range: f32, decay: f32, range_exponent: f32, wrap: f32, radius: f32, spot: Option<(Vector, [f32; 2])> },
}

//==============================================================================
/// 빛.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Light {
	pub kind: LightKind,
	/// 정면으로 받은 흰 면의 밝기.
	pub color: Vector,
	/// 직접 빛도 굽는지. (아니면 튕긴 빛만)
	pub is_direct_baked: bool,
}

//==============================================================================
/// 하늘.
//==============================================================================
#[derive(Clone, Debug)]
pub enum Environment {
	/// 하늘과 땅 반구. (트인 면이 받는 빛이 엔진의 반구 식과 같게 방향의 일차식으로 둔다)
	Hemisphere { sky_color: Vector, ground_color: Vector },
	/// 구면 조화 함수.
	Harmonics { harmonics: Box<SphericalHarmonics>, rotation: [f64; 2] },
	/// 등장방형 그림.
	Image { width: u32, height: u32, pixels: Vec<Vector>, rotation: [f32; 2] },
}

impl Environment {
	//==============================================================================
	/// 한 방향의 밝기.
	//==============================================================================
	pub fn read_radiance(&self, direction: Vector) -> Vector {
		match self {
			Environment::Hemisphere { sky_color, ground_color } => {
				// 받는 빛 ÷ π 는 방향의 일차식에 코사인을 곱해 모은 것이라 기울기가 2 / 3 로 준다. (그래서 1.5 배로 기울인다)
				((*sky_color + *ground_color) * 0.5 + (*sky_color - *ground_color) * (0.75 * direction.y)).maximum(Vector::ZERO)
			}
			Environment::Harmonics { harmonics, rotation } => {
				let direction = direction.to_array().map(|value| value as f64);
				Vector::from_array(harmonics.read_radiance([direction[0] * rotation[0] - direction[2] * rotation[1], direction[1], direction[0] * rotation[1] + direction[2] * rotation[0]])).maximum(Vector::ZERO)
			}
			Environment::Image { width, height, pixels, rotation } => {
				let (x, z) = (direction.x * rotation[0] - direction.z * rotation[1], direction.x * rotation[1] + direction.z * rotation[0]);
				let column = ((math::atan2(x, -z) / std::f32::consts::TAU + 0.5) * *width as f32 - 0.5).rem_euclid(*width as f32);
				let row = (math::acos(direction.y.clamp(-1.0, 1.0)) / std::f32::consts::PI * *height as f32 - 0.5).clamp(0.0, *height as f32 - 1.0);
				let (first_column, first_row) = (column.floor() as usize % *width as usize, row.floor() as usize);
				let (second_column, second_row) = ((first_column + 1) % *width as usize, (first_row + 1).min(*height as usize - 1));
				let (blend_x, blend_y) = (column - column.floor(), row - row.floor());
				let read_pixel = |column: usize, row: usize| pixels[row * *width as usize + column];
				(read_pixel(first_column, first_row) * (1.0 - blend_x) + read_pixel(second_column, first_row) * blend_x) * (1.0 - blend_y) + (read_pixel(first_column, second_row) * (1.0 - blend_x) + read_pixel(second_column, second_row) * blend_x) * blend_y
			}
		}
	}
}

/// 세모 하나의 셈할 값.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceTriangle {
	pub normals: [Vector; 3],
	pub colors: [Vector; 3],
	pub uvs: [[f32; 2]; 3],
	pub uv1: [[f32; 2]; 3],
	/// 감기로 정한 앞면 노멀.
	pub geometry_normal: Vector,
	pub material_index: usize,
	pub object_index: usize,
}

//==============================================================================
/// 광선 하나가 가져온 것.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct PathSample {
	pub radiance: Vector,
	/// 처음 맞은 것이 뒷면인지. (벽 속을 가려낸다)
	pub is_backface: bool,
}

//==============================================================================
/// 자리 하나가 빛 하나에서 직접 받는 것.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct DirectSample {
	/// 받는 빛 ÷ π.
	pub irradiance: Vector,
	/// 빛 쪽.
	pub direction: Vector,
}

//==============================================================================
/// 월드의 면.
//==============================================================================
pub struct Surface {
	pub position_list: Vec<[Vector; 3]>,
	pub triangle_list: Vec<SurfaceTriangle>,
	pub material_list: Vec<SurfaceMaterial>,
	pub light_list: Vec<Light>,
	pub environment: Environment,
	tree: BoundingVolumeTree,
	/// 광선을 면에서 띄우는 거리.
	pub ray_offset: f32,
	/// 재질이 없는 면의 재질.
	fallback_material: SurfaceMaterial,
}

impl Surface {
	//==============================================================================
	/// 빈 면.
	//==============================================================================
	pub fn new(material_list: Vec<SurfaceMaterial>, light_list: Vec<Light>, environment: Environment) -> Surface {
		let fallback_material = SurfaceMaterial { base_color: Vector::new(1.0, 1.0, 1.0), emissive: Vector::ZERO, metallic: 0.0, roughness: 1.0, model: SurfaceModel::Lambert, is_double_sided: false, base_color_texture: None, emissive_texture: None };
		Surface { position_list: Vec::new(), triangle_list: Vec::new(), material_list, light_list, environment, tree: BoundingVolumeTree::new(&[]), ray_offset: 0.0001, fallback_material }
	}

	//==============================================================================
	/// 세모 넣기. (넓이가 없는 세모도 번호를 지키려고 담는다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn add_triangle(&mut self, positions: [Vector; 3], normals: [Vector; 3], colors: [Vector; 3], uvs: [[f32; 2]; 3], uv1: [[f32; 2]; 3], material_index: usize, object_index: usize) {
		let geometry_normal = (positions[1] - positions[0]).cross(positions[2] - positions[0]).normalize();
		self.position_list.push(positions);
		self.triangle_list.push(SurfaceTriangle { normals, colors, uvs, uv1, geometry_normal, material_index, object_index });
	}

	//==============================================================================
	/// 나무 짓기. (세모를 다 넣은 뒤)
	//==============================================================================
	pub fn build(&mut self) {
		let empty = (Vector::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vector::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY));
		let (minimum, maximum) = self.position_list.iter().flatten().fold(empty, |(minimum, maximum), position| (minimum.minimum(*position), maximum.maximum(*position)));
		if minimum.x <= maximum.x {
			// 장면 크기와 원점에서의 거리에 맞춘 32 비트 반올림의 몇 배.
			let reach = minimum.maximum(-minimum).maximum(maximum.maximum(-maximum)).largest();
			self.ray_offset = ((maximum - minimum).length() * 1e-5).max(reach * 2e-6).max(1e-6);
		}
		self.tree = BoundingVolumeTree::new(&self.position_list);
	}

	//==============================================================================
	/// 재질.
	//==============================================================================
	pub fn get_material(&self, material_index: usize) -> &SurfaceMaterial {
		self.material_list.get(material_index).unwrap_or(&self.fallback_material)
	}

	//==============================================================================
	/// 두 자리 사이가 막혔는지. (둘 다 면에서 띄운 자리)
	//==============================================================================
	pub fn is_segment_blocked(&self, first: Vector, second: Vector) -> bool {
		let offset = second - first;
		let distance = offset.length();
		if distance <= self.ray_offset {
			return false;
		}
		self.tree.is_blocked(&Ray { origin: first, direction: offset / distance, maximum_distance: distance - self.ray_offset })
	}

	//==============================================================================
	/// 자리 하나가 빛 하나에서 직접 받는 빛. (그림자 광선까지, 받지 않으면 None)
	/// - normal 은 받는 쪽을 정하는 노멀, origin 은 면에서 띄운 자리다.
	//==============================================================================
	pub fn sample_direct(&self, light: &Light, origin: Vector, normal: Option<Vector>, random: &mut Random) -> Option<DirectSample> {
		let (direction, distance, falloff, wrap) = match light.kind {
			LightKind::Directional { direction, angular_radius } => {
				let mut to_light = -direction;
				if angular_radius > 0.0 {
					let (tangent, bitangent) = create_basis(to_light);
					let radius = math::tan(angular_radius) * random.next().sqrt();
					let angle = random.next() * std::f32::consts::TAU;
					to_light = (to_light + tangent * (radius * math::cos(angle)) + bitangent * (radius * math::sin(angle))).normalize();
				}
				(to_light, f32::INFINITY, 1.0, 0.0)
			}
			LightKind::Point { position, range, decay, range_exponent, wrap, radius, spot } => {
				let mut target = position;
				if radius > 0.0 {
					target += crate::sampling::sample_sphere([random.next(), random.next()]) * radius;
				}
				let offset = target - origin;
				let distance = offset.length();
				if distance <= 0.0 {
					return None;
				}
				let direction = offset / distance;
				let mut falloff = 1.0;
				if range > 0.0 {
					falloff = (1.0 - math::pow(distance / range, range_exponent)).clamp(0.0, 1.0);
					falloff *= falloff;
				}
				if decay > 0.0 {
					falloff /= math::pow(distance, decay).max(0.01);
				}
				if let Some((spot_direction, cone)) = spot {
					let angular = (-spot_direction.dot(direction) * cone[0] + cone[1]).clamp(0.0, 1.0);
					falloff *= angular * angular;
				}
				(direction, distance, falloff, wrap)
			}
		};
		let cosine = normal.map_or(1.0, |normal| ((normal.dot(direction) + wrap) / (1.0 + wrap)).max(0.0));
		if falloff * cosine <= 0.0 {
			return None;
		}
		if self.tree.is_blocked(&Ray { origin, direction, maximum_distance: distance }) {
			return None;
		}
		Some(DirectSample { irradiance: light.color * (falloff * cosine), direction })
	}

	//==============================================================================
	/// 맞은 자리의 값 섞기.
	//==============================================================================
	fn blend<T: Copy>(values: &[T; 3], weights: [f32; 2], combine: impl Fn(T, T, T, f32, f32, f32) -> T) -> T {
		combine(values[0], values[1], values[2], 1.0 - weights[0] - weights[1], weights[0], weights[1])
	}

	//==============================================================================
	/// 광선 하나가 가져오는 빛.
	//==============================================================================
	pub fn trace_path(&self, origin: Vector, direction: Vector, bounce_count: u32, random: &mut Random) -> PathSample {
		let mut radiance = Vector::ZERO;
		let mut throughput = Vector::new(1.0, 1.0, 1.0);
		let mut ray = Ray { origin, direction, maximum_distance: f32::INFINITY };
		for depth in 0..=bounce_count {
			let Some(Hit { distance, triangle_index, weights }) = self.tree.find_closest(&ray) else {
				radiance += throughput.scale(self.environment.read_radiance(ray.direction));
				break;
			};
			let triangle = &self.triangle_list[triangle_index as usize];
			let material = self.get_material(triangle.material_index);
			let is_backface = ray.direction.dot(triangle.geometry_normal) > 0.0;
			if is_backface && !material.is_double_sided {
				return PathSample { radiance, is_backface: depth == 0 };
			}
			let color = Surface::blend(&triangle.colors, weights, |first, second, third, first_weight, second_weight, third_weight| first * first_weight + second * second_weight + third * third_weight);
			let uv = Surface::blend(&triangle.uvs, weights, |first, second, third, first_weight, second_weight, third_weight| [first[0] * first_weight + second[0] * second_weight + third[0] * third_weight, first[1] * first_weight + second[1] * second_weight + third[1] * third_weight]);
			let (albedo, emission) = material.read_response(color, uv);
			radiance += throughput.scale(emission);
			if depth == bounce_count {
				break;
			}
			throughput = throughput.scale(albedo);
			if throughput.largest() < 1e-4 {
				break;
			}
			let geometry_normal = if is_backface { -triangle.geometry_normal } else { triangle.geometry_normal };
			let mut normal = Surface::blend(&triangle.normals, weights, |first, second, third, first_weight, second_weight, third_weight| first * first_weight + second * second_weight + third * third_weight).normalize();
			if normal.dot(geometry_normal) <= 0.0 {
				normal = if is_backface { -normal } else { geometry_normal };
			}
			let position = ray.origin + ray.direction * distance + geometry_normal * self.ray_offset;
			for light in &self.light_list {
				if let Some(sample) = self.sample_direct(light, position, Some(normal), random) {
					radiance += throughput.scale(sample.irradiance);
				}
			}
			ray = Ray { origin: position, direction: sample_cosine(geometry_normal, [random.next(), random.next()]), maximum_distance: f32::INFINITY };
		}
		PathSample { radiance, is_backface: false }
	}
}
