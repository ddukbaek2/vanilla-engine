//==============================================================================
//! 굽기. (텍셀마다의 표본, 잡음 거르기, 가장자리 번짐, 이음매 맞추기, 라이트 프로브)
//! - 텍셀의 값은 받는 빛 ÷ π 다. 직접까지 굽는 빛의 직접 빛과, 하늘과 튕긴 빛의 간접광을 따로 셈해 더한다.
//!   간접광은 노멀 둘레의 코사인 표본이라 광선이 가져온 빛의 평균이 곧 답이다.
//! - 벽 속: 텍셀 안의 표본 자리마다 처음 맞은 것의 반 넘게가 뒷면이면 그 자리를 버린다. 벽에 반쯤 걸친 텍셀은 바깥쪽 자리만으로 셈한다. 모든 자리를 버린 텍셀은 가장자리 번짐이 채운다.
//! - 방향: 빛이 오는 쪽의 평균 벡터다. (밝기로 무게를 주고 코사인으로 나눠 방사 휘도의 평균으로) 바탕빛을 방향의 일차식 1 + 2 x 노멀 . 벡터로 되살리는 것이 엔진 셰이더의 셈이다.
//! - 잡음 거르기는 간접광과 방향에만 건다. 직접 빛은 잡음이 없고 그림자 끝이 또렷해야 한다.
//!   5 x 5 를 간격 1, 2, 4 로 세 번 돌린다. (다멘츠 외 2010 의 À-Trous 거르기, 밝기의 문턱은 텍셀마다의 분산으로: 시드 외 2017 의 SVGF) 노멀, 면에서 떨어진 거리, 텍셀 사이 거리로 가장자리를 지키고,
//!   두 자리 사이가 막혔으면 섞지 않는다. (벽 하나를 사이에 둔 바닥이 서로 번지지 않는다)
//! - 가장자리 번짐: 면이 걸치지 않은 텍셀을 이웃 여덟의 평균으로 여백만큼 채운다. (쌍선형과 쌍삼차가 조각 바깥을 읽어도 검은 것이 섞이지 않는다)
//! - 이음매 맞추기: 번진 뒤에 모서리의 읽기에 드는 텍셀을 푼다. (stitch.rs) 여백에서 푼 텍셀은 그 값을 지킨 채 나머지 여백을 다시 번진다. (쌍삼차가 읽는 바깥 텍셀까지 앞뒤가 맞는다) 맞출 이음매가 없으면 아무것도 하지 않는다.
//! - 스레드: 텍셀 묶음을 나눠 가져가고 결과는 번호 차례로 모은다. 텍셀마다 (씨앗, 물체, 텍셀 자리)로 난수를 시작해 스레드 수와 상관없이 같다.
//! - 차례는 준비(prepare_bake), 한 장마다 준비(create_atlas_plan)와 텍셀(bake_atlas_texel)과 거르기(filter_rows)와 마무리(finish_atlas), 프로브(bake_probe, collect_probes)다.
//!   명령줄은 bake_scene 이 스레드로 한 번에 돌고, 웹은 web.rs 가 같은 함수를 워커마다 나눠 부른다.
//==============================================================================
use crate::atlas::{place_objects, Placement, TexelCoverage, TexelPoint, SUBTEXEL_COUNT};
use crate::math;
use crate::sampling::{mix_seed, read_stratified_pair, sample_cosine, sample_sphere, Random};
use crate::scene::{BakeScene, ProbeGrid};
use crate::stitch::{find_seams, read_seam_points, remove_buried_points, stitch_texels, SeamPoint, StitchResult};
use crate::surface::Surface;
use crate::vector::Vector;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use vanilla::SphericalHarmonics;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 스레드가 한 번에 가져가는 일의 수.
const WORK_CHUNK_SIZE: usize = 64;
/// 방향의 무게에서 나누는 코사인의 하한. (비스듬한 표본 하나가 방향을 다 차지하지 않게)
const DIRECTION_COSINE_MINIMUM: f32 = 0.05;
/// 자리를 버리는 뒷면의 몫.
const BACKFACE_SHARE: f32 = 0.5;
/// 넓이가 있는 빛의 표본 자리마다의 그림자 광선 수.
const SOFT_SHADOW_RAY_COUNT: u32 = 16;
/// 잡음 거르기의 간격.
const FILTER_STEP_LIST: [i32; 3] = [1, 2, 4];
/// 밝기의 문턱. (표준 편차의 배)
const FILTER_LUMINANCE_SCALE: f32 = 4.0;
/// 거르기 세 번이 읽는 줄의 폭. (간격마다 두 칸씩, 줄을 나눠 거를 때 위아래로 더 드는 줄)
pub const FILTER_REACH: u32 = 14;
/// 5 x 5 의 무게. (한 줄, B3 스플라인)
const FILTER_KERNEL: [f32; 3] = [0.375, 0.25, 0.0625];
/// 텍셀 안 자리마다 둘째 수를 어긋내는 몫. (황금비의 소수 부분, 자리끼리 같은 방위를 보지 않게)
const POINT_SHIFT_STEP: f32 = 0.618_034;

//==============================================================================
/// 구운 한 장.
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct BakedAtlas {
	pub size: u32,
	/// 텍셀마다의 받는 빛 ÷ π.
	pub color_list: Vec<[f32; 3]>,
	/// 텍셀마다의 방향 벡터. (길이가 몫, 굽지 않았으면 빈 것)
	pub direction_list: Vec<[f32; 3]>,
	/// 텍셀마다 면이 걸쳤는지. (번짐으로 채운 것은 거짓)
	pub covered_list: Vec<bool>,
}

//==============================================================================
/// 구운 라이트 프로브.
//==============================================================================
#[derive(Clone, Debug)]
pub struct BakedProbes {
	pub grid: ProbeGrid,
	/// 프로브마다의 계수 27 수. (막힌 것은 0)
	pub coefficient_list: Vec<[f32; 27]>,
	pub blocked_list: Vec<usize>,
	pub has_baked_lights: bool,
}

//==============================================================================
/// 구운 결과.
//==============================================================================
pub struct BakeResult {
	pub atlas_list: Vec<BakedAtlas>,
	pub placement_list: Vec<Option<Placement>>,
	pub probes: Option<BakedProbes>,
	/// 알릴 글. (펼친 모형, 줄인 물체, 겹친 UV)
	pub message_list: Vec<String>,
	/// 구운 텍셀 수.
	pub texel_count: usize,
}

//==============================================================================
/// 일을 스레드로 나눠 하고 번호 차례로 모으기.
//==============================================================================
pub fn run_parallel<T: Send>(count: usize, thread_count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
	if thread_count <= 1 {
		return (0..count).map(work).collect(); // 웹의 워커는 스레드를 띄우지 못한다.
	}
	let next_index = AtomicUsize::new(0);
	let part_list: Mutex<Vec<(usize, Vec<T>)>> = Mutex::new(Vec::new());
	std::thread::scope(|scope| {
		for _ in 0..thread_count {
			scope.spawn(|| loop {
				let start = next_index.fetch_add(WORK_CHUNK_SIZE, Ordering::Relaxed);
				if start >= count {
					break;
				}
				let result: Vec<T> = (start..(start + WORK_CHUNK_SIZE).min(count)).map(&work).collect();
				part_list.lock().expect("결과 모으기").push((start, result));
			});
		}
	});
	let mut part_list = part_list.into_inner().expect("결과 모으기");
	part_list.sort_unstable_by_key(|(start, _)| *start);
	part_list.into_iter().flat_map(|(_, result)| result).collect()
}

/// 구운 텍셀 하나. (거르기 앞이나 뒤)
#[derive(Clone, Copy, Debug)]
pub struct TexelSample {
	point: TexelPoint,
	object_index: u32,
	/// 직접 빛.
	direct: Vector,
	/// 직접 빛의 방향과 무게. (밝기로 무게를 준 벡터의 합과 무게의 합)
	direct_moment: [f32; 4],
	/// 거르는 것. (간접광 셋, 방향의 벡터 셋과 무게)
	indirect: [f32; 7],
	/// 간접광 밝기의 평균의 분산.
	variance: f32,
	/// 면이 덮은 몫. (텍셀 안 표본 칸 가운데 벽 속이 아닌 것)
	covered_share: f32,
}

impl TexelSample {
	/// 32 비트 수들로 옮긴 길이.
	pub const WORD_COUNT: usize = 26;
	/// 거르기가 바꾸는 것의 길이.
	pub const FILTERED_WORD_COUNT: usize = 7;

	//==============================================================================
	/// 32 비트 수들로 옮기기. (웹의 워커끼리 주고받을 때)
	//==============================================================================
	pub fn to_words(&self) -> [u32; TexelSample::WORD_COUNT] {
		let mut words = [self.object_index; TexelSample::WORD_COUNT];
		let point = &self.point;
		let values = [point.position, point.normal, point.geometry_normal, self.direct].into_iter().flat_map(Vector::to_array).chain(self.direct_moment).chain(self.indirect).chain([self.variance, self.covered_share]);
		for (word, value) in words[1..].iter_mut().zip(values) {
			*word = value.to_bits();
		}
		words
	}

	//==============================================================================
	/// 32 비트 수들에서 되찾기.
	//==============================================================================
	pub fn from_words(words: &[u32]) -> TexelSample {
		let read = |index: usize| f32::from_bits(words[index]);
		let read_vector = |index: usize| Vector::new(read(index), read(index + 1), read(index + 2));
		TexelSample {
			point: TexelPoint { position: read_vector(1), normal: read_vector(4), geometry_normal: read_vector(7) },
			object_index: words[0],
			direct: read_vector(10),
			direct_moment: std::array::from_fn(|index| read(13 + index)),
			indirect: std::array::from_fn(|index| read(17 + index)),
			variance: read(24),
			covered_share: read(25),
		}
	}

	//==============================================================================
	/// 거른 값만 옮기기.
	//==============================================================================
	pub fn to_filtered_words(&self) -> [u32; TexelSample::FILTERED_WORD_COUNT] {
		self.indirect.map(f32::to_bits)
	}

	//==============================================================================
	/// 거른 값 넣기.
	//==============================================================================
	pub fn set_filtered_words(&mut self, words: &[u32]) {
		self.indirect = std::array::from_fn(|index| f32::from_bits(words[index]));
	}
}

//==============================================================================
/// 텍셀 하나 굽기. (모든 자리가 벽 속이면 None)
//==============================================================================
fn bake_texel(scene: &BakeScene, surface: &Surface, point_list: &[TexelPoint], object_index: u32, texel: [u32; 2]) -> Option<TexelSample> {
	let settings = &scene.settings;
	let mut random = Random::new(mix_seed(&[settings.seed as u64, object_index as u64, texel[0] as u64, texel[1] as u64]));
	let shift = [random.next(), random.next()];
	let point_count = point_list.len();

	// 자리마다의 간접광.
	#[derive(Clone, Copy, Default)]
	struct PointSum {
		indirect: [f64; 7],
		luminance: f64,
		luminance_squared: f64,
		count: u32,
		backface_count: u32,
	}
	let mut sum_list = vec![PointSum::default(); point_count];
	// 표본을 자리마다 돌아가며 주되, 자리마다 제 몫의 수로 고르게 퍼진 한 벌을 쓴다. (한 벌을 차례로 나누면 해머즐리 둘째 수의 윗 비트가 자리마다 같아 자리마다 한 방위만 본다)
	let point_sample_count = settings.sample_count.div_ceil(point_count as u32);
	for index in 0..settings.sample_count {
		let point_index = index as usize % point_count;
		let point = &point_list[point_index];
		let point_shift = [shift[0] + point_index as f32 / (point_count as f32 * point_sample_count as f32), shift[1] + point_index as f32 * POINT_SHIFT_STEP];
		let mut direction = sample_cosine(point.normal, read_stratified_pair(index / point_count as u32, point_sample_count, point_shift));
		// 굽은 면의 꼭짓점 노멀 둘레 표본이 면 밑으로 들면 면에 비춰 올린다.
		let height = direction.dot(point.geometry_normal);
		if height <= 0.0 {
			direction = (direction - point.geometry_normal * (2.0 * height)).normalize();
		}
		let sample = surface.trace_path(point.position + point.geometry_normal * surface.ray_offset, direction, settings.bounce_count, &mut random);
		let sum = &mut sum_list[point_index];
		sum.count += 1;
		sum.backface_count += u32::from(sample.is_backface);
		let luminance = sample.radiance.luminance();
		let weight = luminance / point.normal.dot(direction).max(DIRECTION_COSINE_MINIMUM);
		for (total, value) in sum.indirect.iter_mut().zip([sample.radiance.x, sample.radiance.y, sample.radiance.z, direction.x * weight, direction.y * weight, direction.z * weight, weight]) {
			*total += value as f64;
		}
		sum.luminance += luminance as f64;
		sum.luminance_squared += luminance as f64 * luminance as f64;
	}
	let is_kept: Vec<bool> = sum_list.iter().map(|sum| sum.count == 0 || (sum.backface_count as f32) <= sum.count as f32 * BACKFACE_SHARE).collect();
	let kept_count = is_kept.iter().filter(|is_kept| **is_kept).count();
	let sample_count: u32 = sum_list.iter().zip(&is_kept).filter(|(_, is_kept)| **is_kept).map(|(sum, _)| sum.count).sum();
	if kept_count == 0 || sample_count == 0 {
		return None;
	}
	let mut total = PointSum::default();
	for (sum, _) in sum_list.iter().zip(&is_kept).filter(|(_, is_kept)| **is_kept) {
		for (value, addend) in total.indirect.iter_mut().zip(sum.indirect) {
			*value += addend;
		}
		total.luminance += sum.luminance;
		total.luminance_squared += sum.luminance_squared;
	}
	let count = sample_count as f64;
	let mean = total.luminance / count;
	let variance = ((total.luminance_squared / count - mean * mean).max(0.0) / count) as f32;

	// 직접까지 굽는 빛.
	let mut direct = Vector::ZERO;
	let mut direct_moment = [0.0f32; 4];
	for light in surface.light_list.iter().filter(|light| light.is_direct_baked) {
		let is_soft = match light.kind {
			crate::surface::LightKind::Directional { angular_radius, .. } => {
				angular_radius > 0.0
			}
			crate::surface::LightKind::Point { radius, .. } => {
				radius > 0.0
			}
		};
		let ray_count = if is_soft { SOFT_SHADOW_RAY_COUNT } else { 1 };
		let share = 1.0 / (kept_count as f32 * ray_count as f32);
		for (point, _) in point_list.iter().zip(&is_kept).filter(|(_, is_kept)| **is_kept) {
			for _ in 0..ray_count {
				if let Some(sample) = surface.sample_direct(light, point.position + point.geometry_normal * surface.ray_offset, Some(point.normal), &mut random) {
					direct += sample.irradiance * share;
					let weight = sample.irradiance.luminance() * share / point.normal.dot(sample.direction).max(DIRECTION_COSINE_MINIMUM);
					for (total, value) in direct_moment.iter_mut().zip([sample.direction.x * weight, sample.direction.y * weight, sample.direction.z * weight, weight]) {
						*total += value;
					}
				}
			}
		}
	}
	let point = point_list.iter().zip(&is_kept).find(|(_, is_kept)| **is_kept).map(|(point, _)| *point)?;
	Some(TexelSample { point, object_index, direct, direct_moment, indirect: total.indirect.map(|value| (value / count) as f32), variance, covered_share: kept_count as f32 / (SUBTEXEL_COUNT * SUBTEXEL_COUNT) as f32 })
}

//==============================================================================
/// 잡음 거르기 한 번. (텍셀마다 새 값과 새 분산, 이어진 줄들을 받아 모두 거른다, 받지 않은 줄은 없는 것으로 본다)
//==============================================================================
fn filter_step(surface: &Surface, sample_list: &[Option<TexelSample>], size: u32, step: i32, texel_size: f32, thread_count: usize) -> Vec<Option<TexelSample>> {
	let row_count = (sample_list.len() / size as usize) as i32;
	run_parallel(sample_list.len(), thread_count, |texel| {
		let center = sample_list[texel]?;
		let (column, row) = ((texel % size as usize) as i32, (texel / size as usize) as i32);
		let center_luminance = Vector::new(center.indirect[0], center.indirect[1], center.indirect[2]).luminance();
		// 분산은 3 x 3 으로 고르게 해 쓴다. (한 텍셀의 분산은 그것부터 잡음이다)
		let mut variance_sum = 0.0;
		let mut variance_weight = 0.0;
		let read_neighbor = |column: i32, row: i32| -> Option<&TexelSample> {
			if column < 0 || row < 0 || column >= size as i32 || row >= row_count {
				return None;
			}
			sample_list[(row * size as i32 + column) as usize].as_ref().filter(|neighbor| neighbor.object_index == center.object_index)
		};
		for offset_row in -1..=1 {
			for offset_column in -1..=1 {
				if let Some(neighbor) = read_neighbor(column + offset_column, row + offset_row) {
					let weight = if offset_row == 0 { 2.0 } else { 1.0 } * if offset_column == 0 { 2.0 } else { 1.0 };
					variance_sum += neighbor.variance * weight;
					variance_weight += weight;
				}
			}
		}
		let luminance_scale = 1.0 / (FILTER_LUMINANCE_SCALE * (variance_sum / f32::max(variance_weight, 1.0)).sqrt() + center_luminance * 0.002 + 1e-6);
		let mut sum = [0.0f32; 7];
		let mut weight_sum = 0.0;
		let mut variance = 0.0;
		let center_origin = center.point.position + center.point.geometry_normal * surface.ray_offset;
		for offset_row in -2i32..=2 {
			for offset_column in -2i32..=2 {
				let is_center = offset_row == 0 && offset_column == 0;
				let Some(neighbor) = read_neighbor(column + offset_column * step, row + offset_row * step) else {
					continue;
				};
				let mut weight = FILTER_KERNEL[offset_column.unsigned_abs() as usize] * FILTER_KERNEL[offset_row.unsigned_abs() as usize];
				if !is_center {
					let normal_cosine = center.point.normal.dot(neighbor.point.normal);
					let offset = neighbor.point.position - center.point.position;
					let reach = ((offset_column * offset_column + offset_row * offset_row) as f32).sqrt() * step as f32 * texel_size;
					// 아틀라스에서는 이웃인데 월드에서는 먼 조각, 꺾인 면, 층이 진 면은 섞지 않는다.
					if normal_cosine < 0.9 || offset.length() > reach * 2.0 || offset.dot(center.point.normal).abs() > reach * 0.5 {
						continue;
					}
					let luminance = Vector::new(neighbor.indirect[0], neighbor.indirect[1], neighbor.indirect[2]).luminance();
					weight *= normal_cosine.powi(32) * math::exp(-(luminance - center_luminance).abs() * luminance_scale);
					if weight < 1e-5 || surface.is_segment_blocked(center_origin, neighbor.point.position + neighbor.point.geometry_normal * surface.ray_offset) {
						continue;
					}
				}
				for (total, value) in sum.iter_mut().zip(neighbor.indirect) {
					*total += value * weight;
				}
				weight_sum += weight;
				variance += neighbor.variance * weight * weight;
			}
		}
		Some(TexelSample { indirect: sum.map(|value| value / weight_sum), variance: variance / (weight_sum * weight_sum), ..center })
	})
}

//==============================================================================
/// 이어진 줄들의 잡음 거르기. (한 장을 나눠 거를 때는 쓸 줄의 위아래로 FILTER_REACH 줄을 더 준다, 그러면 쓸 줄의 값은 한 번에 거른 것과 같다)
//==============================================================================
pub fn filter_rows(surface: &Surface, mut sample_list: Vec<Option<TexelSample>>, size: u32, texel_size: f32, thread_count: usize) -> Vec<Option<TexelSample>> {
	for step in FILTER_STEP_LIST {
		sample_list = filter_step(surface, &sample_list, size, step, texel_size, thread_count);
	}
	sample_list
}

//==============================================================================
/// 가장자리 번짐. (구운 텍셀에서 여백만큼, is_kept_list 가 참인 여백 텍셀은 번지는 차례는 그대로 두고 지금 값을 지킨다)
//==============================================================================
fn spread_edges(size: u32, padding: u32, covered_list: &[bool], is_kept_list: Option<&[bool]>, color_list: &mut [[f32; 3]], direction_list: &mut [[f32; 3]]) {
	let mut filled_list = covered_list.to_vec();
	for _ in 0..padding.max(2) {
		let mut next_list: Vec<(usize, [f32; 3], [f32; 3])> = Vec::new();
		for texel in 0..filled_list.len() {
			if filled_list[texel] {
				continue;
			}
			let (column, row) = ((texel % size as usize) as i32, (texel / size as usize) as i32);
			let mut color = [0.0f32; 3];
			let mut direction = [0.0f32; 3];
			let mut count = 0.0;
			for offset_row in -1..=1 {
				for offset_column in -1..=1 {
					let (neighbor_column, neighbor_row) = (column + offset_column, row + offset_row);
					if neighbor_column < 0 || neighbor_row < 0 || neighbor_column >= size as i32 || neighbor_row >= size as i32 {
						continue;
					}
					let neighbor = (neighbor_row * size as i32 + neighbor_column) as usize;
					if !filled_list[neighbor] {
						continue;
					}
					for axis in 0..3 {
						color[axis] += color_list[neighbor][axis];
						direction[axis] += direction_list.get(neighbor).map_or(0.0, |direction| direction[axis]);
					}
					count += 1.0;
				}
			}
			if count > 0.0 {
				next_list.push((texel, color.map(|value| value / count), direction.map(|value| value / count)));
			}
		}
		for (texel, color, direction) in next_list {
			filled_list[texel] = true;
			if is_kept_list.is_some_and(|is_kept_list| is_kept_list[texel]) {
				continue;
			}
			color_list[texel] = color;
			if !direction_list.is_empty() {
				direction_list[texel] = direction;
			}
		}
	}
}

//==============================================================================
/// 한 장의 텍셀 하나 굽기. (면이 걸치지 않았거나 벽 속이면 None)
//==============================================================================
pub fn bake_atlas_texel(scene: &BakeScene, surface: &Surface, atlas: &AtlasPlan, texel: usize) -> Option<TexelSample> {
	let coverage = &atlas.coverage;
	if !coverage.is_covered(texel) {
		return None;
	}
	let point_list = coverage.read_points(surface, texel);
	if point_list.is_empty() {
		return None;
	}
	bake_texel(scene, surface, &point_list, coverage.object_list[texel], [texel as u32 % coverage.size, texel as u32 / coverage.size])
}

//==============================================================================
/// 한 장의 마무리. (거른 텍셀을 색과 방향으로 모으고 가장자리를 번지고 이음매를 맞춘다)
//==============================================================================
pub fn finish_atlas(scene: &BakeScene, plan: &BakePlan, atlas: &AtlasPlan, sample_list: &[Option<TexelSample>], thread_count: usize, report: &(dyn Fn(&str) + Sync)) -> BakedAtlas {
	let (surface, coverage) = (&plan.surface, &atlas.coverage);
	let size = coverage.size;
	let texel_count = (size * size) as usize;
	let covered_list: Vec<bool> = sample_list.iter().map(|sample| sample.is_some()).collect();
	// 물체마다 이음매를 따라 찍은 점. (맞추지 않는 물체는 없다)
	let seam_list: Vec<(u32, Vec<SeamPoint>)> = scene.object_list.iter().zip(&plan.placement_list).enumerate().filter_map(|(object_index, (object, placement))| {
		let placement = placement.as_ref().filter(|placement| placement.atlas_index == atlas.atlas_index && object.stitches_lightmap_seams)?;
		let point_list = remove_buried_points(surface, read_seam_points(&find_seams(&scene.mesh_list[object.mesh_index], &object.matrix, placement)), thread_count);
		if point_list.is_empty() { None } else { Some((object_index as u32, point_list)) }
	}).collect();

	// 색과 방향.
	let mut color_list = vec![[0.0f32; 3]; texel_count];
	let mut direction_list = vec![[0.0f32; 3]; if scene.settings.is_directional { texel_count } else { 0 }];
	for (texel, sample) in sample_list.iter().enumerate() {
		let Some(sample) = sample else {
			continue;
		};
		color_list[texel] = (sample.direct + Vector::new(sample.indirect[0], sample.indirect[1], sample.indirect[2])).to_array();
		if scene.settings.is_directional {
			let weight = sample.direct_moment[3] + sample.indirect[6];
			if weight > 0.0 {
				direction_list[texel] = std::array::from_fn(|axis| (sample.direct_moment[axis] + sample.indirect[3 + axis]) / weight);
			}
		}
	}

	// 가장자리 번짐과 이음매 맞추기.
	spread_edges(size, scene.settings.padding, &covered_list, None, &mut color_list, &mut direction_list);
	if !seam_list.is_empty() {
		// 물체마다 움직이는 텍셀이 서로 겹치지 않아 모두 맞추기 앞의 값으로 푼다.
		let covered_share_list: Vec<f32> = sample_list.iter().map(|sample| sample.as_ref().map_or(0.0, |sample| sample.covered_share)).collect();
		let mut is_stitched_list = vec![false; texel_count];
		let (mut squared_difference, mut length, mut point_count) = ([0.0f64; 2], 0.0f64, 0);
		let result_list: Vec<StitchResult> = seam_list.iter().map(|(object_index, point_list)| stitch_texels(size, point_list, *object_index, &coverage.object_list, &covered_share_list, &color_list, &direction_list)).collect();
		for (result, (_, point_list)) in result_list.iter().zip(&seam_list) {
			for (texel, color, direction) in &result.texel_list {
				color_list[*texel] = *color;
				if scene.settings.is_directional {
					direction_list[*texel] = *direction;
				}
				is_stitched_list[*texel] = true;
			}
			squared_difference = [squared_difference[0] + result.squared_difference[0], squared_difference[1] + result.squared_difference[1]];
			length += result.length;
			point_count += point_list.len();
		}
		spread_edges(size, scene.settings.padding, &covered_list, Some(&is_stitched_list), &mut color_list, &mut direction_list);
		let read_root = |value: f64| (value / (length * 3.0).max(1e-9)).sqrt();
		report(&format!("이음매 맞추기 (물체 {} 개, 점 {} 개, 두 쪽의 차이 {:.5} → {:.5})", seam_list.len(), point_count, read_root(squared_difference[0]), read_root(squared_difference[1])));
	}
	BakedAtlas { size, color_list, direction_list, covered_list }
}

//==============================================================================
/// 라이트 프로브 하나 굽기. (온 방향의 고른 표본을 구면 조화 함수로 투영한다, 직접까지 굽는 빛은 그 방향의 뾰족한 빛으로 더한다, 벽 속이면 None)
//==============================================================================
pub fn bake_probe(scene: &BakeScene, surface: &Surface, grid: &ProbeGrid, probe_index: usize) -> Option<[f32; 27]> {
	let sample_count = scene.settings.probe_sample_count;
	let cell = [probe_index % grid.counts[0], probe_index / grid.counts[0] % grid.counts[1], probe_index / (grid.counts[0] * grid.counts[1])];
	let position = Vector::from_array(std::array::from_fn(|axis| grid.minimum[axis] + grid.spacing[axis] * cell[axis] as f64));
	let mut random = Random::new(mix_seed(&[scene.settings.seed as u64, u64::MAX, probe_index as u64]));
	let shift = [random.next(), random.next()];
	let mut harmonics = SphericalHarmonics::new();
	let mut backface_count = 0;
	let solid_angle = 4.0 * std::f64::consts::PI / sample_count as f64;
	for index in 0..sample_count {
		let direction = sample_sphere(read_stratified_pair(index, sample_count, shift));
		let sample = surface.trace_path(position, direction, scene.settings.bounce_count, &mut random);
		backface_count += u32::from(sample.is_backface);
		harmonics.add_radiance(direction.to_array().map(|value| value as f64), sample.radiance.to_array().map(|value| value as f64), solid_angle);
	}
	if backface_count as f64 > grid.blocked_threshold * sample_count as f64 {
		return None;
	}
	for light in surface.light_list.iter().filter(|light| light.is_direct_baked) {
		if let Some(sample) = surface.sample_direct(light, position, None, &mut random) {
			// 정면으로 받은 흰 면의 밝기가 color 인 나란한 빛의 방사 휘도는 color x π 의 뾰족한 것이다.
			harmonics.add_radiance(sample.direction.to_array().map(|value| value as f64), sample.irradiance.to_array().map(|value| value as f64 * std::f64::consts::PI), 1.0);
		}
	}
	let coefficients = harmonics.get_coefficients();
	Some(std::array::from_fn(|index| coefficients[index / 3][index % 3] as f32))
}

//==============================================================================
/// 구운 프로브 모으기. (번호 차례)
//==============================================================================
pub fn collect_probes(surface: &Surface, grid: ProbeGrid, result_list: Vec<Option<[f32; 27]>>) -> BakedProbes {
	let blocked_list = result_list.iter().enumerate().filter(|(_, result)| result.is_none()).map(|(index, _)| index).collect();
	BakedProbes { grid, coefficient_list: result_list.into_iter().map(|result| result.unwrap_or([0.0; 27])).collect(), blocked_list, has_baked_lights: surface.light_list.iter().any(|light| light.is_direct_baked) }
}

//==============================================================================
/// 자리와 노멀을 준 점이 받는 빛 ÷ π. (라이트맵과 거르기를 거치지 않은 답, 구운 것을 견줄 때, 직접까지 굽는 빛의 직접 빛도 든다)
//==============================================================================
pub fn measure_points(scene: &BakeScene, point_list: &[(Vector, Vector)], sample_count: u32, thread_count: usize) -> Vec<Vector> {
	let surface = scene.create_surface();
	run_parallel(point_list.len(), thread_count, |index| {
		let (position, normal) = point_list[index];
		let origin = position + normal * surface.ray_offset;
		let mut random = Random::new(mix_seed(&[scene.settings.seed as u64, u64::MAX - 1, index as u64]));
		let shift = [random.next(), random.next()];
		let mut sum = [0.0f64; 3];
		for sample_index in 0..sample_count {
			let sample = surface.trace_path(origin, sample_cosine(normal, read_stratified_pair(sample_index, sample_count, shift)), scene.settings.bounce_count, &mut random);
			for (total, value) in sum.iter_mut().zip(sample.radiance.to_array()) {
				*total += value as f64;
			}
		}
		let mut irradiance = Vector::from_array(sum.map(|value| value / sample_count as f64));
		for light in surface.light_list.iter().filter(|light| light.is_direct_baked) {
			if let Some(sample) = surface.sample_direct(light, origin, Some(normal), &mut random) {
				irradiance += sample.irradiance;
			}
		}
		irradiance
	})
}

/// 굽기의 준비. (장면만으로 정해져 어느 스레드나 워커가 지어도 같다)
pub struct BakePlan {
	pub surface: Surface,
	pub placement_list: Vec<Option<Placement>>,
	/// 장마다의 한 변.
	pub size_list: Vec<u32>,
	/// 알릴 글. (펼친 모형, 줄인 물체)
	pub message_list: Vec<String>,
}

/// 한 장의 준비.
pub struct AtlasPlan {
	pub atlas_index: usize,
	pub coverage: TexelCoverage,
	/// 세모 둘 이상이 덮은 텍셀 수.
	pub overlap_count: usize,
	/// 면이 걸친 텍셀 수.
	pub covered_count: usize,
	/// 텍셀 하나의 월드 크기. (물체마다 달라 가장 큰 것, 거르기의 거리 문턱)
	pub texel_size: f32,
}

//==============================================================================
/// 굽기의 준비. (두 번째 UV 가 없는 모형을 먼저 펼친다)
//==============================================================================
pub fn prepare_bake(scene: &mut BakeScene) -> BakePlan {
	let mut message_list = scene.unwrap_meshes();
	let surface = scene.create_surface();
	let (placement_list, size_list, place_messages) = place_objects(scene);
	message_list.extend(place_messages);
	BakePlan { surface, placement_list, size_list, message_list }
}

//==============================================================================
/// 한 장의 준비.
//==============================================================================
pub fn create_atlas_plan(scene: &BakeScene, plan: &BakePlan, atlas_index: usize) -> AtlasPlan {
	let size = plan.size_list[atlas_index];
	let (coverage, overlap_count) = TexelCoverage::new(&plan.surface, &plan.placement_list, atlas_index, size);
	let covered_count = (0..(size * size) as usize).filter(|texel| coverage.is_covered(*texel)).count();
	// 줄인 물체는 그만큼 크다.
	let texel_size = scene.object_list.iter().zip(&plan.placement_list).filter_map(|(object, placement)| {
		let placement = placement.as_ref().filter(|placement| placement.atlas_index == atlas_index)?;
		let mesh = &scene.mesh_list[object.mesh_index];
		let (mut world_area, mut flat_area) = (0.0f64, 0.0f64);
		for triangle in mesh.indices.chunks_exact(3) {
			let position = |corner: usize| crate::scene::transform_point(&object.matrix, mesh.positions[triangle[corner] as usize]);
			let uv = |corner: usize| mesh.uv1[triangle[corner] as usize];
			world_area += (position(1) - position(0)).cross(position(2) - position(0)).length() as f64;
			flat_area += (((uv(1)[0] - uv(0)[0]) * (uv(2)[1] - uv(0)[1]) - (uv(2)[0] - uv(0)[0]) * (uv(1)[1] - uv(0)[1])) * placement.scale[0] * placement.scale[1]).abs() as f64;
		}
		if flat_area > 0.0 { Some((world_area / flat_area).sqrt() as f32) } else { None }
	}).fold(0.0, f32::max);
	AtlasPlan { atlas_index, coverage, overlap_count, covered_count, texel_size }
}

//==============================================================================
/// 장면 굽기. (스레드로 한 번에, report 는 진행을 알리는 콜백)
//==============================================================================
pub fn bake_scene(scene: &mut BakeScene, thread_count: usize, report: &(dyn Fn(&str) + Sync)) -> BakeResult {
	let mut plan = prepare_bake(scene);
	let scene: &BakeScene = scene;
	let mut message_list = std::mem::take(&mut plan.message_list);
	let mut atlas_list = Vec::new();
	let mut texel_count = 0;
	for (atlas_index, size) in plan.size_list.iter().enumerate() {
		let atlas = create_atlas_plan(scene, &plan, atlas_index);
		if atlas.overlap_count > 0 {
			message_list.push(format!("라이트맵 {}: 텍셀 {} 개를 세모 둘 이상이 덮는다. 파일의 두 번째 UV 가 겹쳤으면 그 자리의 빛이 섞인다. (TEXCOORD_1 을 지우고 구우면 도구가 펼친다)", atlas_index, atlas.overlap_count));
		}
		texel_count += atlas.covered_count;
		report(&format!("라이트맵 {} ({} x {}, 텍셀 {} 개, 표본 {}, 튐 {})", atlas_index, size, size, atlas.covered_count, scene.settings.sample_count, scene.settings.bounce_count));
		let mut sample_list = run_parallel((size * size) as usize, thread_count, |texel| bake_atlas_texel(scene, &plan.surface, &atlas, texel));
		if scene.settings.is_denoised {
			report("잡음 거르기");
			sample_list = filter_rows(&plan.surface, sample_list, *size, atlas.texel_size, thread_count);
		}
		atlas_list.push(finish_atlas(scene, &plan, &atlas, &sample_list, thread_count, report));
	}
	let probes = scene.probe_grid.map(|grid| {
		report(&format!("라이트 프로브 {} 개", grid.get_count()));
		collect_probes(&plan.surface, grid, run_parallel(grid.get_count(), thread_count, |probe_index| bake_probe(scene, &plan.surface, &grid, probe_index)))
	});
	BakeResult { atlas_list, placement_list: plan.placement_list, probes, message_list, texel_count }
}
