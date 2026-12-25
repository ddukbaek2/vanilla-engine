//==============================================================================
//! 텍스처 품질. (품질 항목 TextureAnisotropy, TextureMipmapLimit 를 엔진이 지은 밉맵 텍스처에 건다, 원본 texturequality.js)
//! - 이방성: 품질 0 이면 텍스처마다 준 값(이미지 서술의 anisotropy, 0 이면 걸지 않음), 1 이면 끔, 2 ~ 16 이면 그 값으로 강제. (기기 한도로 자른다)
//! - 해상도 한계: 텍스처의 TEXTURE_BASE_LEVEL 을 한계만큼 올려 큰 밉 단계를 건너뛴다. (0 온 해상도, 1 반, 2 사분의 일, 3 팔분의 일, 밉 단계 수를 넘지 않는다)
//!   그림은 다 올린 채 두고 읽는 단계만 바꾸므로 이미 올린 텍스처에도 바로 걸리고 되돌릴 수 있다. GPU 메모리는 줄지 않고 읽는 해상도와 대역폭이 준다.
//! - 올릴 때 지금 값을 걸고, 들고 있는 텍스처(TextureQualityTracker)는 프레임 입구에서 바뀜 차례 번호가 달라졌을 때 다시 건다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::SamplerDescriptor;
use std::cell::{Cell, RefCell};

//==============================================================================
/// 텍스처 짓기 옵션의 이방성을 텍스처마다 준 이방성으로 읽기. (원본 readRequestedTextureAnisotropy, 가까운 화소 거르기면 -1, 1 이하면 0 = 걸지 않음, 아니면 그 값)
/// - 기기 한도로 자르는 것은 걸 때 장치가 한다. 품질 항목 TextureAnisotropy 가 0(텍스처마다)이면 이 값을 쓰고, 1 이나 2 ~ 16 이면 품질이 이긴다.
//==============================================================================
pub(crate) fn read_requested_texture_anisotropy(is_filtered: bool, anisotropy: i32) -> f64 {
	if !is_filtered {
		return -1.0;
	}
	if anisotropy <= 1 {
		return 0.0;
	}
	anisotropy as f64
}

//==============================================================================
/// 텍스처에 걸 이방성 반환. (원본 readTextureAnisotropy)
/// - requested_anisotropy 가 음수면 이방성을 쓰지 않는 텍스처(가까운 화소 거르기 같은 것)라 강제도 하지 않고 0 을 돌려준다.
/// - 0 이면 걸지 않고, 1 이면 끈다.
//==============================================================================
pub(crate) fn read_texture_anisotropy(requested_anisotropy: f64, anisotropy_quality: i32) -> f64 {
	if requested_anisotropy < 0.0 {
		return 0.0;
	}
	if anisotropy_quality <= 0 {
		return if requested_anisotropy > 0.0 { requested_anisotropy } else { 0.0 };
	}
	anisotropy_quality as f64
}

//==============================================================================
/// 밉 단계 수 반환. (원본 readTextureLevelCount, 가로, 세로 가운데 긴 쪽을 1 이 될 때까지 반으로 줄인 횟수 + 1)
//==============================================================================
pub(crate) fn read_texture_level_count(width: u32, height: u32) -> u32 {
	let mut size = width.max(height).max(1);
	let mut level_count = 1;
	while size > 1 {
		size /= 2;
		level_count += 1;
	}
	level_count
}

//==============================================================================
/// 텍스처의 샘플러에 텍스처 품질을 더하기. (원본 applyBoundTextureQuality 가 거는 이방성과 TEXTURE_BASE_LEVEL)
/// - 이방성을 걸지 않으면 1(끔)이고, 해상도 한계가 0 이면 받은 샘플러의 처음 단계 그대로 0 이다. 장치는 앞의 값과 다른 것만 건다.
/// - 밉맵을 짓는 텍스처는 지은 뒤에 이 샘플러를 건다. (GL 은 읽을 첫 단계부터 밉맵을 짓는다)
///
/// # 인자
/// - `sampler`: 품질을 걸기 전의 샘플러.
/// - `requested_anisotropy`: 텍스처마다 준 이방성. (read_requested_texture_anisotropy)
/// - `level_count`: 밉 단계 수.
/// - `anisotropy_quality`: 품질 항목 TextureAnisotropy.
/// - `mipmap_limit`: 품질 항목 TextureMipmapLimit.
///
/// # 돌려줌
/// 품질을 더한 샘플러.
//==============================================================================
pub(crate) fn create_quality_sampler(sampler: SamplerDescriptor, requested_anisotropy: f64, level_count: u32, anisotropy_quality: i32, mipmap_limit: i32) -> SamplerDescriptor {
	let base_level = mipmap_limit.min(level_count as i32 - 1).max(0);
	SamplerDescriptor {
		maximum_anisotropy: read_texture_anisotropy(requested_anisotropy, anisotropy_quality).max(1.0) as f32,
		level_range: [base_level as u8, sampler.level_range[1]],
		..sampler
	}
}

//==============================================================================
/// 지금 텍스처 품질 값. (원본 readTextureQuality 의 { anisotropyQuality, mipmapLimit, changeSerial })
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextureQuality {
	/// 품질 항목 TextureAnisotropy. (엔진이 없으면 0)
	pub(crate) anisotropy_quality: i32,
	/// 품질 항목 TextureMipmapLimit. (엔진이 없으면 0)
	pub(crate) mipmap_limit: i32,
	/// 품질 설정 바뀜 차례 번호. (엔진이 없으면 None)
	pub(crate) change_serial: Option<u64>,
}

#[cfg(test)]
thread_local! {
	/// 시험이 엔진 대신 정하는 품질 값. (원본 시험은 엔진 자리에 품질 설정을 건다)
	pub(crate) static TEST_TEXTURE_QUALITY: Cell<Option<TextureQuality>> = const { Cell::new(None) };
}

//==============================================================================
/// 지금 품질 값 읽기. (원본 readTextureQuality, 엔진이 없으면 이방성 0, 해상도 한계 0 = 보통)
//==============================================================================
pub(crate) fn read_texture_quality() -> TextureQuality {
	#[cfg(test)]
	if let Some(texture_quality) = TEST_TEXTURE_QUALITY.get() {
		return texture_quality;
	}
	match crate::core::engine::read_global_quality_snapshot() {
		Some((change_serial, quality_values)) => {
			TextureQuality { anisotropy_quality: quality_values.texture_anisotropy, mipmap_limit: quality_values.texture_mipmap_limit, change_serial: Some(change_serial) }
		}
		None => {
			TextureQuality { anisotropy_quality: 0, mipmap_limit: 0, change_serial: None }
		}
	}
}

//==============================================================================
/// 들고 있는 밉맵 텍스처 하나. (텍스처, 품질을 걸기 전의 샘플러, 텍스처마다 준 이방성, 밉 단계 수)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct TextureQualityEntry {
	texture: GlTexture,
	sampler: SamplerDescriptor,
	requested_anisotropy: f64,
	level_count: u32,
}

//==============================================================================
/// 들고 있는 밉맵 텍스처의 품질 다시 걸기. (원본 TextureQualityTracker, Material 의 기본 슬롯 텍스처, ToonRenderer::create_texture 로 지은 텍스처)
/// - 텍스처를 지울 때 remove 로 뺀다. 프레임 입구에서 apply_if_changed 를 부르면 바뀜 차례 번호가 달라졌을 때만 다시 건다.
//==============================================================================
#[derive(Debug, Default)]
pub(crate) struct TextureQualityTracker {
	/// 들고 있는 텍스처.
	entry_list: RefCell<Vec<TextureQualityEntry>>,
	/// 들고 있는 텍스처에 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 아직 없음)
	applied_change_serial: Cell<Option<u64>>,
}

impl TextureQualityTracker {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> TextureQualityTracker {
		TextureQualityTracker::default()
	}

	//==============================================================================
	/// 텍스처 넣기. (올릴 때 지금 값을 건 뒤 부른다, sampler 는 품질을 걸기 전의 것, upload_change_serial 은 올릴 때 건 값의 바뀜 차례 번호)
	//==============================================================================
	pub(crate) fn add(&self, texture: GlTexture, sampler: SamplerDescriptor, requested_anisotropy: f64, level_count: u32, upload_change_serial: Option<u64>) {
		let mut entry_list = self.entry_list.borrow_mut();
		if entry_list.is_empty() {
			self.applied_change_serial.set(upload_change_serial);
		}
		entry_list.retain(|entry| entry.texture != texture);
		entry_list.push(TextureQualityEntry { texture, sampler, requested_anisotropy, level_count });
	}

	//==============================================================================
	/// 텍스처 빼기. (지우기 전에 부른다)
	//==============================================================================
	pub(crate) fn remove(&self, texture: GlTexture) {
		self.entry_list.borrow_mut().retain(|entry| entry.texture != texture);
	}

	//==============================================================================
	/// 모두 빼기.
	//==============================================================================
	pub(crate) fn clear(&self) {
		self.entry_list.borrow_mut().clear();
		self.applied_change_serial.set(None);
	}

	//==============================================================================
	/// 바뀌었으면 다시 걸기. (프레임 입구, 엔진이 없거나 바뀜 차례 번호가 같으면 하지 않는다, 묶인 텍스처는 되돌린다)
	//==============================================================================
	pub(crate) fn apply_if_changed(&self, gl: &GlContext) {
		let entry_list = self.entry_list.borrow();
		if entry_list.is_empty() {
			return;
		}
		let texture_quality = read_texture_quality();
		let Some(change_serial) = texture_quality.change_serial else {
			return;
		};
		if self.applied_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_change_serial.set(Some(change_serial));
		unsafe {
			let previous_texture = crate::core::glstatecache::read_texture_binding_2d(gl, || gl.get_parameter_texture(glow::TEXTURE_BINDING_2D));
			for entry in entry_list.iter() {
				gl.set_device_texture_sampler(entry.texture, &create_quality_sampler(entry.sampler, entry.requested_anisotropy, entry.level_count, texture_quality.anisotropy_quality, texture_quality.mipmap_limit));
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 이방성과 밉 단계 수 셈. (원본 texturequality.js 예제와 같은 값)
	//==============================================================================
	#[test]
	fn texture_anisotropy_and_level_count() {
		assert_eq!(read_texture_anisotropy(4.0, 0), 4.0);
		assert_eq!(read_texture_anisotropy(4.0, 1), 1.0);
		assert_eq!(read_texture_anisotropy(0.0, 8), 8.0);
		assert_eq!(read_texture_anisotropy(0.0, 0), 0.0);
		assert_eq!(read_texture_anisotropy(-1.0, 8), 0.0);
		assert_eq!((read_requested_texture_anisotropy(true, 8), read_requested_texture_anisotropy(true, 1), read_requested_texture_anisotropy(true, 0), read_requested_texture_anisotropy(false, 8)), (8.0, 0.0, 0.0, -1.0));
		assert_eq!(read_texture_level_count(1024, 512), 11);
		assert_eq!(read_texture_level_count(1, 1), 1);
		assert_eq!(read_texture_level_count(16, 16), 5);
	}
}
