//==============================================================================
//! 표본. (정해진 씨앗에서 늘 같은 수가 나온다, 텍셀마다 제 씨앗을 써서 스레드 수와 상관없다)
//==============================================================================
use crate::math;
use crate::vector::Vector;

//==============================================================================
/// 난수. (오닐 2014 "PCG: A Family of Simple Fast Space-Efficient Statistically Good Algorithms for Random Number Generation" 의 PCG-XSH-RR 64/32)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Random {
	state: u64,
	increment: u64,
}

//==============================================================================
/// 수 여럿을 씨앗 하나로 섞기. (스틸, 리, 플러드 2014 "Fast Splittable Pseudorandom Number Generators" 의 끝 섞기)
//==============================================================================
pub fn mix_seed(values: &[u64]) -> u64 {
	let mut seed = 0x9E37_79B9_7F4A_7C15u64;
	for value in values {
		seed = seed.wrapping_add(*value).wrapping_add(0x9E37_79B9_7F4A_7C15);
		seed = (seed ^ (seed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
		seed = (seed ^ (seed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
		seed ^= seed >> 31;
	}
	seed
}

impl Random {
	//==============================================================================
	/// 씨앗으로 짓기.
	//==============================================================================
	pub fn new(seed: u64) -> Random {
		let mut random = Random { state: 0, increment: (mix_seed(&[seed, 1]) << 1) | 1 };
		random.next_number();
		random.state = random.state.wrapping_add(seed);
		random.next_number();
		random
	}

	//==============================================================================
	/// 다음 32 비트 수.
	//==============================================================================
	fn next_number(&mut self) -> u32 {
		let state = self.state;
		self.state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(self.increment);
		let shifted = (((state >> 18) ^ state) >> 27) as u32;
		shifted.rotate_right((state >> 59) as u32)
	}

	//==============================================================================
	/// 0 이상 1 미만의 수.
	//==============================================================================
	pub fn next(&mut self) -> f32 {
		(self.next_number() >> 8) as f32 * (1.0 / 16_777_216.0)
	}
}

//==============================================================================
/// 고르게 퍼진 두 수. (해머즐리 점렬을 텍셀마다의 어긋남만큼 돌린 것, 크랜리와 패터슨 1976 의 돌림)
//==============================================================================
pub fn read_stratified_pair(index: u32, count: u32, shift: [f32; 2]) -> [f32; 2] {
	let first = (index as f32 + 0.5) / count as f32 + shift[0];
	let second = index.reverse_bits() as f32 * (1.0 / 4_294_967_296.0) + shift[1];
	[(first - first.floor()).min(0.999_999_94), (second - second.floor()).min(0.999_999_94)]
}

//==============================================================================
/// 노멀 하나에 두 접선 짓기. (더프 외 2017 "Building an Orthonormal Basis, Revisited", JCGT 6-1)
//==============================================================================
pub fn create_basis(normal: Vector) -> (Vector, Vector) {
	let sign = if normal.z >= 0.0 { 1.0 } else { -1.0 };
	let first = -1.0 / (sign + normal.z);
	let second = normal.x * normal.y * first;
	(Vector::new(1.0 + sign * normal.x * normal.x * first, sign * second, -sign * normal.x), Vector::new(second, sign + normal.y * normal.y * first, -normal.y))
}

//==============================================================================
/// 노멀 둘레의 코사인 표본. (확률이 cos / π 라 표본의 평균이 곧 받는 빛 ÷ π 다)
//==============================================================================
pub fn sample_cosine(normal: Vector, pair: [f32; 2]) -> Vector {
	let radius = pair[0].sqrt();
	let angle = pair[1] * std::f32::consts::TAU;
	let (tangent, bitangent) = create_basis(normal);
	(tangent * (radius * math::cos(angle)) + bitangent * (radius * math::sin(angle)) + normal * (1.0 - pair[0]).max(0.0).sqrt()).normalize()
}

//==============================================================================
/// 온 방향의 고른 표본.
//==============================================================================
pub fn sample_sphere(pair: [f32; 2]) -> Vector {
	let height = 1.0 - 2.0 * pair[0];
	let radius = (1.0 - height * height).max(0.0).sqrt();
	let angle = pair[1] * std::f32::consts::TAU;
	Vector::new(radius * math::cos(angle), height, radius * math::sin(angle))
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 같은 씨앗은 같은 수, 코사인 표본의 평균 코사인은 2 / 3.
	//==============================================================================
	#[test]
	fn samples_are_repeatable_and_distributed() {
		let mut first = Random::new(7);
		let mut second = Random::new(7);
		assert!((0..100).all(|_| first.next() == second.next()));
		let normal = Vector::new(0.3, -0.5, 0.8).normalize();
		let cosine_sum: f64 = (0..4096).map(|index| sample_cosine(normal, read_stratified_pair(index, 4096, [0.37, 0.81])).dot(normal) as f64).sum();
		assert!((cosine_sum / 4096.0 - 2.0 / 3.0).abs() < 0.001, "{}", cosine_sum / 4096.0);
		let direction_sum = (0..4096).fold(Vector::ZERO, |sum, index| sum + sample_sphere(read_stratified_pair(index, 4096, [0.1, 0.2])));
		assert!(direction_sum.length() / 4096.0 < 0.001);
		let (tangent, bitangent) = create_basis(normal);
		assert!(tangent.dot(normal).abs() < 1e-6 && bitangent.dot(normal).abs() < 1e-6 && tangent.dot(bitangent).abs() < 1e-6);
	}
}
