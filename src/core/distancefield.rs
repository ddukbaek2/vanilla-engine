//==============================================================================
//! 부호 있는 거리장. (거리장 글자 TextRenderMode::DistanceField 가 쓴다, 원본 src/core/graphic/distancefield.js 와 같은 셈)
//! - 덮인 정도(안티앨리어싱한 글자 마스크)에서 윤곽을 찾아 텍셀마다 윤곽까지의 거리를 담는다.
//!   셰이더가 화면 화소 기준으로 가장자리를 다시 세우므로 배율, 회전, 소수 자리에 상관없이 또렷하다. (유니티 TextMeshPro 와 같은 방식)
//==============================================================================

/// 거리장 텍셀 하나에 굽는 화소 수. (가로 세로 각각, 두 배로 크게 구운 덮인 정도에서 윤곽을 찾는다)
pub(crate) const DISTANCE_FIELD_SAMPLE_SCALE: i32 = 2;

/// 거리장이 담는 거리. (윤곽에서 안팎으로 이 텍셀 수까지, 그보다 멀면 0 이나 255)
pub(crate) const DISTANCE_FIELD_SPREAD: i32 = 3;

/// 거리장을 굽는 글자 크기 목록. (텍셀, 화면 크기보다 크거나 같은 가장 작은 것을 고른다. 가장 큰 것을 넘는 글자는 그것을 키워 그린다)
pub(crate) const DISTANCE_FIELD_FONT_SIZE_LIST: [f64; 7] = [16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0];

/// 윤곽으로 보는 덮인 정도. (0 ~ 255 의 반)
const CONTOUR_VALUE: f64 = 127.5;

//==============================================================================
/// 화면 크기에 맞는 거리장 글자 크기.
///
/// # 인자
/// - `device_font_size`: 화면에 그려지는 글자 크기. (디바이스 픽셀)
///
/// # 돌려줌
/// 거리장을 굽는 글자 크기. (텍셀)
//==============================================================================
pub(crate) fn select_distance_field_font_size(device_font_size: f64) -> f64 {
	DISTANCE_FIELD_FONT_SIZE_LIST.iter().copied().find(|font_size| device_font_size <= *font_size).unwrap_or(DISTANCE_FIELD_FONT_SIZE_LIST[DISTANCE_FIELD_FONT_SIZE_LIST.len() - 1])
}

//==============================================================================
/// 거리장으로 바꿀 칸의 크기를 텍셀에 맞게 올리기. (DISTANCE_FIELD_SAMPLE_SCALE 의 배수)
//==============================================================================
pub(crate) fn align_distance_field_size(size: i32) -> i32 {
	(size + DISTANCE_FIELD_SAMPLE_SCALE - 1) / DISTANCE_FIELD_SAMPLE_SCALE * DISTANCE_FIELD_SAMPLE_SCALE
}

//==============================================================================
/// 텍셀마다 윤곽까지 가장 가까운 거리의 제곱. (화소 단위)
//==============================================================================
struct DistanceGrid {
	squared_distance_list: Vec<f32>,
	texel_width: i32,
	texel_height: i32,
	/// 담는 거리. (화소)
	reach: f64,
}

impl DistanceGrid {
	//==============================================================================
	/// 윤곽 조각 하나를 둘레 텍셀의 가장 가까운 거리에 견주기. (원본 writeSegmentDistance)
	//==============================================================================
	fn write_segment(&mut self, start: (f64, f64), end: (f64, f64)) {
		let sample_scale = f64::from(DISTANCE_FIELD_SAMPLE_SCALE);
		let (delta_x, delta_y) = (end.0 - start.0, end.1 - start.1);
		let squared_length = delta_x * delta_x + delta_y * delta_y;
		let first_column = (((start.0.min(end.0) - self.reach - 1.0) / sample_scale).ceil() as i32).max(0);
		let last_column = (((start.0.max(end.0) + self.reach - 1.0) / sample_scale).floor() as i32).min(self.texel_width - 1);
		let first_row = (((start.1.min(end.1) - self.reach - 1.0) / sample_scale).ceil() as i32).max(0);
		let last_row = (((start.1.max(end.1) + self.reach - 1.0) / sample_scale).floor() as i32).min(self.texel_height - 1);
		for row in first_row..=last_row {
			let offset_y = f64::from(row) * sample_scale + 1.0 - start.1;
			for column in first_column..=last_column {
				let offset_x = f64::from(column) * sample_scale + 1.0 - start.0;
				let ratio = if squared_length > 0.0 {
					((offset_x * delta_x + offset_y * delta_y) / squared_length).clamp(0.0, 1.0)
				}
				else {
					0.0
				};
				let distance_x = offset_x - delta_x * ratio;
				let distance_y = offset_y - delta_y * ratio;
				let squared_distance = (distance_x * distance_x + distance_y * distance_y) as f32;
				let nearest = &mut self.squared_distance_list[(row * self.texel_width + column) as usize];
				if squared_distance < *nearest {
					*nearest = squared_distance;
				}
			}
		}
	}
}

//==============================================================================
/// 덮인 정도를 부호 있는 거리장으로 바꾸기. (원본 createDistanceField)
/// - 이웃한 네 화소 가운데마다 덮인 정도가 반이 되는 자리를 이어 윤곽 조각을 찾고(마칭 스퀘어), 텍셀 가운데에서 가장 가까운 조각까지의 거리를 잰다.
///   덮인 정도의 가운데만 쓰므로, 글자 래스터가 가장자리를 넓게 번지게 칠해도(윈도우 ClearType 평균 같은) 윤곽은 제자리에 남는다.
/// - 값은 윤곽이 127.5, 안쪽이 크고 바깥쪽이 작다. DISTANCE_FIELD_SPREAD 텍셀이 127.5 다.
///
/// # 인자
/// - `coverage`: 덮인 정도. (위 줄부터 화소마다 한 바이트)
/// - `width`: 화소 너비. (DISTANCE_FIELD_SAMPLE_SCALE 의 배수)
/// - `height`: 화소 높이. (DISTANCE_FIELD_SAMPLE_SCALE 의 배수)
///
/// # 돌려줌
/// 거리장. (너비와 높이가 DISTANCE_FIELD_SAMPLE_SCALE 로 나눈 값, 텍셀마다 한 바이트)
//==============================================================================
pub(crate) fn create_distance_field(coverage: &[u8], width: i32, height: i32) -> Vec<u8> {
	let texel_width = width / DISTANCE_FIELD_SAMPLE_SCALE;
	let texel_height = height / DISTANCE_FIELD_SAMPLE_SCALE;
	let reach = f64::from(DISTANCE_FIELD_SPREAD * DISTANCE_FIELD_SAMPLE_SCALE);
	let mut distance_grid = DistanceGrid {
		squared_distance_list: vec![(reach * reach) as f32; (texel_width * texel_height) as usize],
		texel_width,
		texel_height,
		reach,
	};
	let read_coverage = |position_x: i32, position_y: i32| -> f64 {
		f64::from(coverage[(position_y * width + position_x) as usize])
	};

	// 윤곽 조각 찾기. (화소 가운데 네 개가 이루는 칸마다, 안쪽 모서리의 비트로 조각을 고른다)
	for position_y in 0..height - 1 {
		for position_x in 0..width - 1 {
			let top_left = read_coverage(position_x, position_y);
			let top_right = read_coverage(position_x + 1, position_y);
			let bottom_left = read_coverage(position_x, position_y + 1);
			let bottom_right = read_coverage(position_x + 1, position_y + 1);
			let corner_mask = i32::from(top_left > CONTOUR_VALUE) | i32::from(top_right > CONTOUR_VALUE) << 1 | i32::from(bottom_right > CONTOUR_VALUE) << 2 | i32::from(bottom_left > CONTOUR_VALUE) << 3;
			if corner_mask == 0 || corner_mask == 15 {
				continue;
			}
			let center_x = f64::from(position_x) + 0.5;
			let center_y = f64::from(position_y) + 0.5;
			let top_point = (center_x + (CONTOUR_VALUE - top_left) / (top_right - top_left), center_y);
			let bottom_point = (center_x + (CONTOUR_VALUE - bottom_left) / (bottom_right - bottom_left), center_y + 1.0);
			let left_point = (center_x, center_y + (CONTOUR_VALUE - top_left) / (bottom_left - top_left));
			let right_point = (center_x + 1.0, center_y + (CONTOUR_VALUE - top_right) / (bottom_right - top_right));
			match corner_mask {
				1 | 14 => {
					distance_grid.write_segment(left_point, top_point);
				}
				2 | 13 => {
					distance_grid.write_segment(top_point, right_point);
				}
				4 | 11 => {
					distance_grid.write_segment(right_point, bottom_point);
				}
				8 | 7 => {
					distance_grid.write_segment(bottom_point, left_point);
				}
				3 | 12 => {
					distance_grid.write_segment(left_point, right_point);
				}
				6 | 9 => {
					distance_grid.write_segment(top_point, bottom_point);
				}
				_ => {
					// 마주 보는 두 모서리만 안쪽인 칸은 가운데 값으로 이어졌는지 가른다. (이어졌으면 바깥쪽 두 모서리를 떼어 낸다)
					let is_center_inside = top_left + top_right + bottom_left + bottom_right > CONTOUR_VALUE * 4.0;
					if is_center_inside == (corner_mask == 5) {
						distance_grid.write_segment(top_point, right_point);
						distance_grid.write_segment(bottom_point, left_point);
					}
					else {
						distance_grid.write_segment(left_point, top_point);
						distance_grid.write_segment(right_point, bottom_point);
					}
				}
			}
		}
	}

	// 안팎 가르기와 8 비트로 담기. (텍셀 가운데는 화소 넷이 만나는 점이라 넷의 평균이 그 자리의 덮인 정도다)
	let mut distance_field = Vec::with_capacity((texel_width * texel_height) as usize);
	for row in 0..texel_height {
		for column in 0..texel_width {
			let (position_x, position_y) = (column * DISTANCE_FIELD_SAMPLE_SCALE, row * DISTANCE_FIELD_SAMPLE_SCALE);
			let is_inside = read_coverage(position_x, position_y) + read_coverage(position_x + 1, position_y) + read_coverage(position_x, position_y + 1) + read_coverage(position_x + 1, position_y + 1) > CONTOUR_VALUE * 4.0;
			let normalized_distance = f64::from(distance_grid.squared_distance_list[(row * texel_width + column) as usize]).sqrt() / reach;
			let signed_distance = if is_inside {
				normalized_distance
			}
			else {
				-normalized_distance
			};
			distance_field.push((CONTOUR_VALUE + signed_distance * CONTOUR_VALUE + 0.5).floor() as u8);
		}
	}
	distance_field
}

//==============================================================================
/// 거리장 만들기 시험. (원본 tests/core/distancefield.test.mjs 와 같은 모양과 상한)
//==============================================================================
#[cfg(test)]
mod tests {
	use super::*;

	const REACH: f64 = (DISTANCE_FIELD_SPREAD * DISTANCE_FIELD_SAMPLE_SCALE) as f64;

	//==============================================================================
	/// 거리 함수(안쪽이 양수, 화소)로 마스크 칠하기. (화소마다 8 x 8 점)
	//==============================================================================
	fn paint_coverage(read_distance: &dyn Fn(f64, f64) -> f64) -> Vec<u8> {
		let mut coverage = Vec::with_capacity(3600);
		for position_y in 0..60 {
			for position_x in 0..60 {
				let inside_count = (0..64).filter(|sample_index| {
					let sample_x = f64::from(position_x) + (f64::from(sample_index % 8) + 0.5) / 8.0;
					let sample_y = f64::from(position_y) + (f64::from(sample_index / 8) + 0.5) / 8.0;
					read_distance(sample_x, sample_y) > 0.0
				}).count();
				coverage.push((inside_count as f64 * 255.0 / 64.0).round() as u8);
			}
		}
		coverage
	}

	//==============================================================================
	/// 거리장과 진짜 거리의 가장 큰 차이. (화소, 가장자리 텍셀 margin 줄은 빼고)
	//==============================================================================
	fn measure_maximum_error(coverage: &[u8], margin: i32, read_distance: &dyn Fn(f64, f64) -> f64) -> f64 {
		let distance_field = create_distance_field(coverage, 60, 60);
		assert_eq!(distance_field.len(), 900);
		let mut maximum_error: f64 = 0.0;
		for row in margin..30 - margin {
			for column in margin..30 - margin {
				let expected = read_distance(f64::from(column * 2 + 1), f64::from(row * 2 + 1)).clamp(-REACH, REACH);
				let actual = (f64::from(distance_field[(row * 30 + column) as usize]) - 127.5) / 127.5 * REACH;
				maximum_error = maximum_error.max((expected - actual).abs());
			}
		}
		maximum_error
	}

	//==============================================================================
	/// 원, 기울인 반평면, 가로로 번진 곧은 획의 거리가 0.2 화소 안에서 맞는다.
	//==============================================================================
	#[test]
	fn distance_matches_shape() {
		let read_circle_distance = |x: f64, y: f64| 17.3 - (x - 30.4).hypot(y - 29.7);
		let read_plane_distance = |x: f64, y: f64| (x - 31.2) * 0.4f64.cos() + (y - 28.9) * 0.4f64.sin();
		let read_stem_distance = |x: f64, _: f64| 4.35 - (x - 30.15).abs();
		let circle_error = measure_maximum_error(&paint_coverage(&read_circle_distance), 0, &read_circle_distance);
		assert!(circle_error < 0.2, "원 {circle_error}");
		// 반평면은 마스크 끝에서 윤곽이 끊기므로 가운데 텍셀만 본다.
		let plane_error = measure_maximum_error(&paint_coverage(&read_plane_distance), 5, &read_plane_distance);
		assert!(plane_error < 0.2, "반평면 {plane_error}");
		let stem_coverage = paint_coverage(&read_stem_distance);
		let blurred_coverage: Vec<u8> = (0..stem_coverage.len()).map(|index| {
			let left = if index % 60 > 0 { stem_coverage[index - 1] } else { 0 };
			let right = if index % 60 < 59 { stem_coverage[index + 1] } else { 0 };
			((f64::from(left) + f64::from(stem_coverage[index]) + f64::from(right)) / 3.0).round() as u8
		}).collect();
		let blurred_error = measure_maximum_error(&blurred_coverage, 5, &read_stem_distance);
		assert!(blurred_error < 0.2, "번진 획 {blurred_error}");
	}

	//==============================================================================
	/// 빈 마스크는 0, 다 찬 마스크는 255, 글자 크기는 화면 크기보다 크거나 같은 가장 작은 것.
	//==============================================================================
	#[test]
	fn edge_values_and_font_sizes() {
		assert!(create_distance_field(&[0; 16], 4, 4).iter().all(|value| *value == 0));
		assert!(create_distance_field(&[255; 16], 4, 4).iter().all(|value| *value == 255));
		assert_eq!(select_distance_field_font_size(7.0), 16.0);
		assert_eq!(select_distance_field_font_size(48.0), 48.0);
		assert_eq!(select_distance_field_font_size(48.1), 64.0);
		assert_eq!(select_distance_field_font_size(500.0), 128.0);
		assert_eq!(align_distance_field_size(7), 8);
		assert_eq!(align_distance_field_size(8), 8);
	}
}
