//==============================================================================
//! 구면 조화 함수로 담은 환경의 빛. (원본 graphics3d/sphericalharmonics.js, L2, 색마다 계수 아홉, 유니티 SphericalHarmonicsL2 와 언리얼 Third Order Spherical Harmonic 의 자리)
//! - 온 방향에서 오는 빛(방사 휘도)을 계수 27 수로 줄여 담는다. 확산으로 받는 빛은 이 계수만으로 1% 안팎의 오차로 되살린다.
//! - read_irradiance 는 그 방향을 보는 면이 받는 빛을 π 로 나눈 값이다. 그래서 온 방향이 1 인 환경이면 1 이고, 바탕색을 곱하면 바로 확산 색이다.
//! - 좌표는 엔진의 월드(오른손, y 위)이고 정거 원통 그림(equirectangular)의 가운데가 -z, 오른쪽이 +x, 맨 윗줄이 +y 다.
//==============================================================================
use std::f64::consts::PI;

/// 구면 조화 함수(실수, L2)의 계수 수. (차수 0 은 하나, 1 은 셋, 2 는 다섯)
pub const SPHERICAL_HARMONICS_COEFFICIENT_COUNT: usize = 9;

/// 코사인 반구로 모은 뒤 π 로 나눈 배. (차수 0, 1, 2 가 1, 2/3, 1/4, 라마무르티와 한라한 2001 의 A_l / π)
const COSINE_SCALE_LIST: [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] = [1.0, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.25, 0.25, 0.25, 0.25, 0.25];

//==============================================================================
/// 기저의 상수. (차례는 1, y, z, x, xy, yz, 3z^2 - 1, xz, x^2 - y^2)
//==============================================================================
fn read_basis_scale_list() -> [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] {
	let linear = (3.0 / (4.0 * PI)).sqrt();
	let product = 0.5 * (15.0 / PI).sqrt();
	[0.5 * (1.0 / PI).sqrt(), linear, linear, linear, product, product, 0.25 * (5.0 / PI).sqrt(), product, 0.25 * (15.0 / PI).sqrt()]
}

//==============================================================================
/// 한 방향의 기저 아홉 셈하기.
//==============================================================================
fn read_basis_values(basis_scale_list: &[f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT], [x, y, z]: [f64; 3]) -> [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] {
	let polynomial_list = [1.0, y, z, x, x * y, y * z, 3.0 * z * z - 1.0, x * z, x * x - y * y];
	std::array::from_fn(|index| basis_scale_list[index] * polynomial_list[index])
}

//==============================================================================
/// 구면 조화 함수로 담은 환경의 빛. (머리말 참고)
///
/// # 예제
/// 위가 밝은 환경의 확산 빛 읽기
/// ```rust
/// use vanilla::SphericalHarmonics;
///
/// let harmonics = SphericalHarmonics::create_from_function(|direction| [0.5 + 0.5 * direction[1], 0.5, 0.5], 64, 32);
/// let up = harmonics.read_irradiance([0.0, 1.0, 0.0]);
/// let down = harmonics.read_irradiance([0.0, -1.0, 0.0]);
/// assert!((up[0] - 5.0 / 6.0).abs() < 0.01 && (down[0] - 1.0 / 6.0).abs() < 0.01);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SphericalHarmonics {
	/// 계수마다 rgb.
	coefficient_list: [[f64; 3]; SPHERICAL_HARMONICS_COEFFICIENT_COUNT],
}

impl SphericalHarmonics {
	//==============================================================================
	/// 생성. (빛이 없는 환경)
	///
	/// # 돌려줌
	/// 계수가 모두 0 인 것.
	//==============================================================================
	pub fn new() -> SphericalHarmonics {
		SphericalHarmonics::default()
	}

	//==============================================================================
	/// 계수 반환. (1, y, z, x, xy, yz, 3z^2 - 1, xz, x^2 - y^2 차례)
	///
	/// # 돌려줌
	/// 계수마다 rgb.
	//==============================================================================
	pub fn get_coefficients(&self) -> &[[f64; 3]; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] {
		&self.coefficient_list
	}

	//==============================================================================
	/// 계수 반환. (고칠 때)
	///
	/// # 돌려줌
	/// 계수마다 rgb. (고칠 수 있는 참조)
	//==============================================================================
	pub fn get_coefficients_mut(&mut self) -> &mut [[f64; 3]; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] {
		&mut self.coefficient_list
	}

	//==============================================================================
	/// 빛 하나 더하기. (그 방향의 작은 입체각에서 오는 빛)
	///
	/// # 인자
	/// - `direction`: 빛이 오는 쪽의 단위 방향.
	/// - `color`: 선형 색.
	/// - `solid_angle`: 입체각. (스테라디안, 온 방향이 4π)
	//==============================================================================
	pub fn add_radiance(&mut self, direction: [f64; 3], color: [f64; 3], solid_angle: f64) {
		let basis_values = read_basis_values(&read_basis_scale_list(), direction);
		for (coefficient, basis) in self.coefficient_list.iter_mut().zip(basis_values) {
			for channel in 0..3 {
				coefficient[channel] += color[channel] * basis * solid_angle;
			}
		}
	}

	//==============================================================================
	/// 그 방향에서 오는 빛 되살리기. (낮은 차수만 남아 부드럽다, 밝은 점이 있는 환경은 음수가 나올 수 있다)
	///
	/// # 인자
	/// - `direction`: 단위 방향.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn read_radiance(&self, direction: [f64; 3]) -> [f64; 3] {
		self.read_sum(direction, &[1.0; SPHERICAL_HARMONICS_COEFFICIENT_COUNT])
	}

	//==============================================================================
	/// 그 방향을 보는 면이 확산으로 받는 빛. (코사인 반구의 합을 π 로 나눈 것, 셰이더의 readEnvironmentIrradiance 와 같은 셈, 0 아래는 0)
	///
	/// # 인자
	/// - `normal`: 면의 단위 노멀.
	///
	/// # 돌려줌
	/// 선형 [r, g, b].
	//==============================================================================
	pub fn read_irradiance(&self, normal: [f64; 3]) -> [f64; 3] {
		self.read_sum(normal, &COSINE_SCALE_LIST).map(|value| value.max(0.0))
	}

	//==============================================================================
	/// 기저와 계수의 합.
	//==============================================================================
	fn read_sum(&self, direction: [f64; 3], scale_list: &[f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT]) -> [f64; 3] {
		let basis_values = read_basis_values(&read_basis_scale_list(), direction);
		let mut color = [0.0; 3];
		for index in 0..SPHERICAL_HARMONICS_COEFFICIENT_COUNT {
			for channel in 0..3 {
				color[channel] += self.coefficient_list[index][channel] * basis_values[index] * scale_list[index];
			}
		}
		color
	}

	//==============================================================================
	/// 셰이더가 읽는 확산 빛의 벡터 아홉. (원본 writeIrradianceVectors, 기저 상수와 코사인 배와 노출까지 곱한 rgb, vec4 의 w 는 0)
	///
	/// # 인자
	/// - `scale`: 곱할 노출.
	///
	/// # 돌려줌
	/// vec4 아홉의 수 36.
	//==============================================================================
	pub fn read_irradiance_vectors(&self, scale: f64) -> [f32; SPHERICAL_HARMONICS_COEFFICIENT_COUNT * 4] {
		let basis_scale_list = read_basis_scale_list();
		let mut values = [0f32; SPHERICAL_HARMONICS_COEFFICIENT_COUNT * 4];
		for index in 0..SPHERICAL_HARMONICS_COEFFICIENT_COUNT {
			for channel in 0..3 {
				values[index * 4 + channel] = (self.coefficient_list[index][channel] * (basis_scale_list[index] * COSINE_SCALE_LIST[index] * scale)) as f32;
			}
		}
		values
	}

	//==============================================================================
	/// 방향마다의 색을 주는 함수로 짓기. (정거 원통 격자로 온 방향을 돈다)
	///
	/// # 인자
	/// - `read_color`: 단위 방향을 받아 선형 색을 돌려주는 함수.
	/// - `width`: 둘레의 칸 수. (원본의 기본 64)
	/// - `height`: 위아래의 칸 수. (원본의 기본 32)
	///
	/// # 돌려줌
	/// 지은 것.
	//==============================================================================
	pub fn create_from_function(read_color: impl Fn([f64; 3]) -> [f64; 3], width: usize, height: usize) -> SphericalHarmonics {
		let mut harmonics = SphericalHarmonics::new();
		for row in 0..height {
			let (y, radius, solid_angle) = read_equirectangular_row(row, width, height);
			for column in 0..width {
				let azimuth = ((column as f64 + 0.5) / width as f64 - 0.5) * 2.0 * PI;
				let direction = [radius * azimuth.sin(), y, -radius * azimuth.cos()];
				harmonics.add_radiance(direction, read_color(direction), solid_angle);
			}
		}
		harmonics
	}

	//==============================================================================
	/// 정거 원통 그림으로 짓기. (화소를 모두 더한다, 해처럼 작은 점도 빠지지 않는다)
	/// - 줄마다 둘레 쪽 기저(1, sin, cos, sin 2, cos 2)의 합 다섯만 화소에서 모으고 나머지는 줄에 한 번 곱한다.
	///
	/// # 인자
	/// - `data`: RGBA 실수 화소. (첫 줄이 맨 윗줄, 선형)
	/// - `width`: 너비.
	/// - `height`: 높이.
	///
	/// # 돌려줌
	/// 지은 것.
	//==============================================================================
	pub fn create_from_equirectangular(data: &[f32], width: usize, height: usize) -> SphericalHarmonics {
		let mut harmonics = SphericalHarmonics::new();
		let basis_scale_list = read_basis_scale_list();
		let azimuth_list: Vec<[f64; 4]> = (0..width)
			.map(|column| {
				let azimuth = ((column as f64 + 0.5) / width as f64 - 0.5) * 2.0 * PI;
				let (x, z) = (azimuth.sin(), -azimuth.cos());
				[x, z, x * z, x * x]
			})
			.collect();
		for row in 0..height {
			let (y, radius, solid_angle) = read_equirectangular_row(row, width, height);
			let row_data = &data[row * width * 4..(row + 1) * width * 4];
			// 채널마다 [합, x, z, xz, xx].
			let mut sum_list = [[0f64; 5]; 3];
			for (texel, azimuth) in row_data.chunks_exact(4).zip(azimuth_list.iter()) {
				for channel in 0..3 {
					let value = texel[channel] as f64;
					let sums = &mut sum_list[channel];
					sums[0] += value;
					sums[1] += value * azimuth[0];
					sums[2] += value * azimuth[1];
					sums[3] += value * azimuth[2];
					sums[4] += value * azimuth[3];
				}
			}
			let radius_squared = radius * radius;
			for (channel, [sum, sum_x, sum_z, sum_xz, sum_xx]) in sum_list.into_iter().enumerate() {
				let sum_zz = sum - sum_xx;
				let polynomial_list = [
					sum,
					y * sum,
					radius * sum_z,
					radius * sum_x,
					radius * y * sum_x,
					radius * y * sum_z,
					3.0 * radius_squared * sum_zz - sum,
					radius_squared * sum_xz,
					radius_squared * sum_xx - y * y * sum,
				];
				for index in 0..SPHERICAL_HARMONICS_COEFFICIENT_COUNT {
					harmonics.coefficient_list[index][channel] += basis_scale_list[index] * polynomial_list[index] * solid_angle;
				}
			}
		}
		harmonics
	}

	//==============================================================================
	/// 큐브맵 여섯 면의 화소로 짓기. (면 차례는 +x, -x, +y, -y, +z, -z, 면 안의 자리는 OpenGL 큐브맵과 같다)
	///
	/// # 인자
	/// - `face_data_list`: 면마다 RGBA 실수 화소.
	/// - `size`: 면 한 변.
	///
	/// # 돌려줌
	/// 지은 것.
	//==============================================================================
	pub fn create_from_cube_faces(face_data_list: &[Vec<f32>], size: usize) -> SphericalHarmonics {
		let mut harmonics = SphericalHarmonics::new();
		// 정사각형 [-1, u] x [-1, v] 의 입체각. (칸의 네 귀퉁이 값으로 칸의 입체각을 정확히 낸다)
		let read_area = |u: f64, v: f64| (u * v).atan2((u * u + v * v + 1.0).sqrt());
		for (face, data) in face_data_list.iter().take(6).enumerate() {
			for row in 0..size {
				for column in 0..size {
					let read_edge = |index: usize| 2.0 * index as f64 / size as f64 - 1.0;
					let (left, right, top, bottom) = (read_edge(column), read_edge(column + 1), read_edge(row), read_edge(row + 1));
					let solid_angle = read_area(left, top) - read_area(left, bottom) - read_area(right, top) + read_area(right, bottom);
					let offset = (row * size + column) * 4;
					harmonics.add_radiance(read_cube_face_direction(face, (left + right) * 0.5, (top + bottom) * 0.5), [data[offset] as f64, data[offset + 1] as f64, data[offset + 2] as f64], solid_angle);
				}
			}
		}
		harmonics
	}
}

//==============================================================================
/// 정거 원통 한 줄의 (y, 둘레 반지름, 칸 하나의 입체각).
//==============================================================================
fn read_equirectangular_row(row: usize, width: usize, height: usize) -> (f64, f64, f64) {
	let polar = (row as f64 + 0.5) / height as f64 * PI;
	let solid_angle = ((row as f64 / height as f64 * PI).cos() - ((row + 1) as f64 / height as f64 * PI).cos()) * 2.0 * PI / width as f64;
	(polar.cos(), polar.sin(), solid_angle)
}

//==============================================================================
/// 계수에서 셰이더가 읽는 확산 벡터로 가는 배. (원본 IRRADIANCE_VECTOR_SCALE_LIST, read_irradiance_vectors 와 라이트 프로브가 같은 값을 쓴다)
//==============================================================================
pub(crate) fn read_irradiance_vector_scale_list() -> [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] {
	let basis_scale_list = read_basis_scale_list();
	std::array::from_fn(|index| basis_scale_list[index] * COSINE_SCALE_LIST[index])
}

//==============================================================================
/// 확산 벡터 아홉을 세로축 둘레로 돌리기. (원본 rotateIrradianceVectors, 환경의 돌림을 월드 방향의 벡터로 옮긴다, 셰이더 readEnvironmentDirection 으로 돌려 읽는 것과 같은 값)
//==============================================================================
pub(crate) fn rotate_irradiance_vectors(values: &mut [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT * 4], rotation: f64) {
	let (sine, cosine) = rotation.sin_cos();
	for channel in 0..3 {
		// 환경 공간의 x' = x cos - z sin, z' = x sin + z cos 를 기저마다 풀어 같은 기저로 다시 모은다.
		let [_, _, z, x, xy, yz, zz, xz, xxyy]: [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT] = std::array::from_fn(|index| values[index * 4 + channel]);
		let square_x = 3.0 * zz * sine * sine + xz * cosine * sine + xxyy * cosine * cosine; // x^2 의 몫.
		let square_z = 3.0 * zz * cosine * cosine - xz * cosine * sine + xxyy * sine * sine; // z^2 의 몫.
		values[8 + channel] = z * cosine - x * sine;
		values[12 + channel] = z * sine + x * cosine;
		values[16 + channel] = xy * cosine + yz * sine;
		values[20 + channel] = yz * cosine - xy * sine;
		values[28 + channel] = 6.0 * zz * sine * cosine + xz * (cosine * cosine - sine * sine) - 2.0 * xxyy * cosine * sine;
		// x^2 = 1/3 - A/6 + D/2, y^2 = 1/3 - A/6 - D/2, z^2 = 1/3 + A/3 (A = 3z^2 - 1, D = x^2 - y^2). 상수의 몫은 서로 지워진다.
		values[24 + channel] = (2.0 * square_z - square_x + xxyy) / 6.0;
		values[32 + channel] = (square_x + xxyy) / 2.0;
	}
}

//==============================================================================
/// 큐브맵 면 안의 자리가 가리키는 단위 방향. (원본 readCubeFaceDirection, OpenGL 큐브맵의 면과 s, t, 셰이더 readFaceDirection 과 같은 셈, 세로 -1 이 첫 줄)
//==============================================================================
pub(crate) fn read_cube_face_direction(face: usize, horizontal: f64, vertical: f64) -> [f64; 3] {
	let inverse_length = 1.0 / (horizontal * horizontal + vertical * vertical + 1.0).sqrt();
	let s = horizontal * inverse_length;
	let t = vertical * inverse_length;
	match face {
		0 => {
			[inverse_length, -t, -s]
		}
		1 => {
			[-inverse_length, -t, s]
		}
		2 => {
			[s, inverse_length, t]
		}
		3 => {
			[s, -inverse_length, -t]
		}
		4 => {
			[s, -t, inverse_length]
		}
		_ => {
			[-s, -t, -inverse_length]
		}
	}
}
