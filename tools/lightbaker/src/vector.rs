//==============================================================================
//! 세 수의 벡터. (경로 추적의 셈, 32 비트)
//==============================================================================
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

//==============================================================================
/// 세 수의 벡터. (자리, 방향, 색)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector {
	pub x: f32,
	pub y: f32,
	pub z: f32,
}

impl Vector {
	/// 모두 0.
	pub const ZERO: Vector = Vector { x: 0.0, y: 0.0, z: 0.0 };

	//==============================================================================
	/// 생성.
	//==============================================================================
	pub const fn new(x: f32, y: f32, z: f32) -> Vector {
		Vector { x, y, z }
	}

	//==============================================================================
	/// 배열로 짓기.
	//==============================================================================
	pub fn from_array(values: [f64; 3]) -> Vector {
		Vector { x: values[0] as f32, y: values[1] as f32, z: values[2] as f32 }
	}

	//==============================================================================
	/// 배열로.
	//==============================================================================
	pub fn to_array(self) -> [f32; 3] {
		[self.x, self.y, self.z]
	}

	//==============================================================================
	/// 안쪽 곱.
	//==============================================================================
	pub fn dot(self, other: Vector) -> f32 {
		self.x * other.x + self.y * other.y + self.z * other.z
	}

	//==============================================================================
	/// 바깥 곱.
	//==============================================================================
	pub fn cross(self, other: Vector) -> Vector {
		Vector { x: self.y * other.z - self.z * other.y, y: self.z * other.x - self.x * other.z, z: self.x * other.y - self.y * other.x }
	}

	//==============================================================================
	/// 길이.
	//==============================================================================
	pub fn length(self) -> f32 {
		self.dot(self).sqrt()
	}

	//==============================================================================
	/// 길이 1 로. (길이가 0 이면 위쪽)
	//==============================================================================
	pub fn normalize(self) -> Vector {
		let length = self.length();
		if length > 0.0 { self / length } else { Vector::new(0.0, 1.0, 0.0) }
	}

	//==============================================================================
	/// 축마다 곱하기. (색 곱)
	//==============================================================================
	pub fn scale(self, other: Vector) -> Vector {
		Vector { x: self.x * other.x, y: self.y * other.y, z: self.z * other.z }
	}

	//==============================================================================
	/// 축마다 작은 쪽.
	//==============================================================================
	pub fn minimum(self, other: Vector) -> Vector {
		Vector { x: self.x.min(other.x), y: self.y.min(other.y), z: self.z.min(other.z) }
	}

	//==============================================================================
	/// 축마다 큰 쪽.
	//==============================================================================
	pub fn maximum(self, other: Vector) -> Vector {
		Vector { x: self.x.max(other.x), y: self.y.max(other.y), z: self.z.max(other.z) }
	}

	//==============================================================================
	/// 축 하나의 값.
	//==============================================================================
	pub fn axis(self, axis: usize) -> f32 {
		match axis {
			0 => {
				self.x
			}
			1 => {
				self.y
			}
			_ => {
				self.z
			}
		}
	}

	//==============================================================================
	/// 눈이 느끼는 밝기. (Rec. 709)
	//==============================================================================
	pub fn luminance(self) -> f32 {
		self.x * 0.2126 + self.y * 0.7152 + self.z * 0.0722
	}

	//==============================================================================
	/// 가장 큰 성분.
	//==============================================================================
	pub fn largest(self) -> f32 {
		self.x.max(self.y).max(self.z)
	}
}

impl Add for Vector {
	type Output = Vector;
	fn add(self, other: Vector) -> Vector {
		Vector { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
	}
}

impl AddAssign for Vector {
	fn add_assign(&mut self, other: Vector) {
		*self = *self + other;
	}
}

impl Sub for Vector {
	type Output = Vector;
	fn sub(self, other: Vector) -> Vector {
		Vector { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z }
	}
}

impl Mul<f32> for Vector {
	type Output = Vector;
	fn mul(self, scale: f32) -> Vector {
		Vector { x: self.x * scale, y: self.y * scale, z: self.z * scale }
	}
}

impl Div<f32> for Vector {
	type Output = Vector;
	fn div(self, scale: f32) -> Vector {
		self * (1.0 / scale)
	}
}

impl Neg for Vector {
	type Output = Vector;
	fn neg(self) -> Vector {
		Vector { x: -self.x, y: -self.y, z: -self.z }
	}
}
