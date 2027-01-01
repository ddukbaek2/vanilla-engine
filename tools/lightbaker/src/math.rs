//==============================================================================
//! 초월 함수. (엔진이 이미 쓰는 libm 크레이트의 것)
//! - 표준 라이브러리의 sin, powf 들은 운영체제의 수학 라이브러리를 불러 기계마다 끝 비트가 다르다. 굽는 셈은 모두 이 함수를 써서 어느 기계에서나, 웹(wasm)에서도 같은 바이트를 낸다.
//!   (더하기, 곱하기, 제곱근, 반올림은 IEEE 754 라 어디서나 같다)
//==============================================================================

/// 사인.
pub fn sin(angle: f32) -> f32 {
	libm::sinf(angle)
}

/// 코사인.
pub fn cos(angle: f32) -> f32 {
	libm::cosf(angle)
}

/// 탄젠트.
pub fn tan(angle: f32) -> f32 {
	libm::tanf(angle)
}

/// 아크코사인.
pub fn acos(value: f32) -> f32 {
	libm::acosf(value)
}

/// 두 변의 아크탄젠트.
pub fn atan2(y: f32, x: f32) -> f32 {
	libm::atan2f(y, x)
}

/// 거듭제곱.
pub fn pow(value: f32, exponent: f32) -> f32 {
	libm::powf(value, exponent)
}

/// 자연 지수.
pub fn exp(value: f32) -> f32 {
	libm::expf(value)
}
