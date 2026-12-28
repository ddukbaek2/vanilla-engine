//==============================================================================
//! 지형 레이어 묶음. (vanilla.js graphics3d/terrainlayerset.js 의 TerrainLayerSet, 흙, 풀, 바위 같은 레이어마다의 그림과 값, 유니티 TerrainLayer 를 모은 것)
//! - 지형 재질(TerrainMaterial, TerrainToonMaterial)이 읽는다. 여러 재질과 여러 지형이 하나를 나눠 쓴다. (Rc 로 건넨다)
//! - 레이어는 4 개가 기본이고 16 개까지다. 모든 레이어의 그림이 배열 텍스처 두 장(색과 높이, 노멀과 거칠기와 가려짐)에 들어 레이어가 늘어도 텍스처 칸을 더 쓰지 않는다.
//!   그래서 그림의 크기는 모두 texture_size 하나다. 크기가 다른 그림은 다시 뽑는다. (같은 크기로 주는 것이 가장 또렷하다)
//! - 그림은 지형 위에서 내려다본 것이다. 그림의 오른쪽이 +x, 위쪽이 -z 이고 tile_size 미터마다 되풀이한다. 노멀 그림은 초록이 그림의 위쪽이다. (OpenGL 꼴)
//! - 원본과 다른 것: 원본 setLayer 가 받는 값과 그림을 set_layer(TerrainLayer 의 값)와 set_layer_color_images, set_layer_detail_images(그림의 짝)로 나눠 받는다. (그림의 두 함수는 원본에도 있다)
//!   그림은 푼 RGBA 바이트(TerrainLayerImage)로 받는다. 화소를 푸는 것은 Image 같은 엔진의 그림 읽기로 한다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, TextureUsage, WrapMode};
use crate::graphics3d::renderer3d::{create_on_unit, Renderer3D};
use crate::graphics3d::terraindata::TERRAIN_MAXIMUM_LAYERS;
use crate::graphics3d::texturequality::{create_quality_sampler, read_requested_texture_anisotropy, read_texture_level_count, read_texture_quality};
use std::cell::{Cell, RefCell};

/// 그림 한 변의 가장 큰 화소 수.
const MAXIMUM_TEXTURE_SIZE: u32 = 4096;

//==============================================================================
/// 레이어 묶음을 지을 때의 값. (원본 TerrainLayerSet 생성자의 options)
///
/// # 예제
/// 기본값에서 고칠 칸만 채우기
/// ```rust
/// use vanilla::TerrainLayerSetOptions;
///
/// let mut options = TerrainLayerSetOptions::default();
/// options.layer_count = 8;
/// options.texture_size = 1024;
/// assert_eq!(TerrainLayerSetOptions::default().layer_count, 4);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TerrainLayerSetOptions {
	/// 레이어 수. (1 ~ 16, 기본 4)
	pub layer_count: usize,
	/// 그림 한 변의 화소 수. (1 ~ 4096, 기본 512)
	pub texture_size: u32,
	/// 이방성. (1 이면 끔, 기본 4, 땅은 비스듬히 보는 면이라 기본으로 준다, 품질 항목 TextureAnisotropy 가 이긴다)
	pub anisotropy: i32,
}

impl Default for TerrainLayerSetOptions {
	//==============================================================================
	/// 기본값. (레이어 넷, 512 화소, 이방성 4)
	//==============================================================================
	fn default() -> Self {
		Self { layer_count: 4, texture_size: 512, anisotropy: 4 }
	}
}

//==============================================================================
/// 레이어 하나의 값. (원본 getLayer 의 결과)
///
/// # 예제
/// 타일 크기와 색을 고른 레이어
/// ```rust
/// use vanilla::TerrainLayer;
///
/// let mut layer = TerrainLayer::default();
/// layer.tile_size = 6.0;
/// layer.color = [0.4, 0.35, 0.3];
/// assert_eq!(layer.roughness, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TerrainLayer {
	/// 그림 하나가 덮는 미터. (0 보다 큼, 처음 4)
	pub tile_size: f64,
	/// 색. (선형, 색 그림에 곱한다, 처음 흰색)
	pub color: [f64; 3],
	/// 거칠기. (0 ~ 1, 거칠기 그림에 곱한다, 처음 1)
	pub roughness: f64,
	/// 금속. (0 ~ 1, 처음 0)
	pub metallic: f64,
	/// 노멀 그림의 세기. (처음 1)
	pub normal_scale: f64,
}

impl Default for TerrainLayer {
	//==============================================================================
	/// 기본값. (4 미터, 흰색, 거칠기 1)
	//==============================================================================
	fn default() -> Self {
		Self { tile_size: 4.0, color: [1.0; 3], roughness: 1.0, metallic: 0.0, normal_scale: 1.0 }
	}
}

//==============================================================================
/// 레이어에 넣을 RGBA 그림. (첫 행이 위, 원본의 { width, height, data })
///
/// # 예제
/// 화소 넷짜리 무늬
/// ```rust
/// use vanilla::TerrainLayerImage;
///
/// let pixels = [90, 120, 40, 255, 70, 100, 30, 255, 70, 100, 30, 255, 90, 120, 40, 255];
/// let image = TerrainLayerImage { width: 2, height: 2, pixels: &pixels };
/// assert_eq!(image.pixels.len(), image.width * image.height * 4);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainLayerImage<'a> {
	/// 가로 화소 수.
	pub width: usize,
	/// 세로 화소 수.
	pub height: usize,
	/// RGBA 바이트. (width x height x 4, 다르면 없는 그림으로 친다)
	pub pixels: &'a [u8],
}

//==============================================================================
/// 그림을 정한 크기로 다시 뽑기. (가로 세로를 따로, 세모 필터로, 가장자리는 되풀이로 잇는다)
/// - 키우면 두 화소를 섞고 줄이면 덮는 화소를 모두 고르게 모은다. 크기가 같으면 그대로다. 두 엔진이 같은 값을 내게 셈으로 한다.
///
/// # 돌려줌
/// RGBA size x size. (바이트 수가 맞지 않는 그림이면 None)
//==============================================================================
fn resample_terrain_image(image: Option<TerrainLayerImage>, size: usize) -> Option<Vec<u8>> {
	let image = image.filter(|image| image.width > 0 && image.height > 0 && image.pixels.len() == image.width * image.height * 4)?;
	if image.width == size && image.height == size {
		return Some(image.pixels.to_vec());
	}
	let resample_axis = |source: &dyn Fn(usize) -> f64, source_count: usize, line_count: usize, source_stride: usize, line_stride: usize, target_stride: usize, target_line_stride: usize| {
		let mut target = vec![0.0f64; size * line_count * 4];
		let scale = source_count as f64 / size as f64;
		let support = scale.max(1.0);
		for index in 0..size {
			let center = (index as f64 + 0.5) * scale - 0.5;
			let first = (center - support).ceil() as i64;
			let last = (center + support).floor() as i64;
			let read_weight = |sample: i64| (1.0 - (sample as f64 - center).abs() / support).max(0.0);
			let weight_sum: f64 = (first..=last).map(read_weight).sum();
			for line in 0..line_count {
				for channel in 0..4 {
					let sum: f64 = (first..=last).map(|sample| source(sample.rem_euclid(source_count as i64) as usize * source_stride + line * line_stride + channel) * read_weight(sample)).sum();
					target[index * target_stride + line * target_line_stride + channel] = sum / weight_sum;
				}
			}
		}
		target
	};
	let middle = resample_axis(&|offset| f64::from(image.pixels[offset]), image.width, image.height, 4, image.width * 4, 4, size * 4);
	let values = resample_axis(&|offset| middle[offset], image.height, size, size * 4, 4, size * 4, 4);
	Some(values.iter().map(|value| (value + 0.5).floor() as u8).collect())
}

//==============================================================================
/// 지형 레이어 묶음. (머리말 참고)
///
/// # 예제
/// 색만 다른 레이어 둘
/// ```rust,no_run
/// use vanilla::{TerrainLayer, TerrainLayerSet, TerrainLayerSetOptions, ToonRenderer};
///
/// fn create_layers(gl: &vanilla::GlContext, renderer: &ToonRenderer) -> Result<TerrainLayerSet, String> {
/// 	let mut options = TerrainLayerSetOptions::default();
/// 	options.layer_count = 2;
/// 	options.texture_size = 4;
/// 	let layer_set = TerrainLayerSet::new(gl, renderer, &options)?;
/// 	let mut grass = TerrainLayer::default();
/// 	grass.color = [0.1, 0.3, 0.05];
/// 	grass.roughness = 0.9;
/// 	layer_set.set_layer(0, &grass);
/// 	let mut rock = TerrainLayer::default();
/// 	rock.color = [0.4, 0.35, 0.3];
/// 	rock.tile_size = 6.0;
/// 	layer_set.set_layer(1, &rock);
/// 	Ok(layer_set)
/// }
/// ```
//==============================================================================
pub struct TerrainLayerSet {
	texture_size: u32,
	anisotropy: f64,
	layer_list: RefCell<Vec<TerrainLayer>>,
	/// 유니폼 값이 바뀔 때마다 오른다.
	version: Cell<u64>,
	color_texture: GlTexture,
	color_format: TextureFormat,
	detail_texture: GlTexture,
	is_mipmap_dirty: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (바깥 None 이면 아직 걸지 않음)
	quality_serial: Cell<Option<Option<u64>>>,
}

impl TerrainLayerSet {
	//==============================================================================
	/// 생성. (모든 레이어가 흰색, 거칠기 1, 평평한 노멀이다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러. (색 공간을 읽는다)
	/// - `options`: 묶음의 값.
	///
	/// # 돌려줌
	/// 레이어 묶음. 텍스처를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn new(gl: &GlContext, renderer: &Renderer3D, options: &TerrainLayerSetOptions) -> Result<Self, String> {
		let layer_count = options.layer_count.clamp(1, TERRAIN_MAXIMUM_LAYERS);
		let texture_size = options.texture_size.clamp(1, MAXIMUM_TEXTURE_SIZE);
		// 선형 색 공간의 색은 sRGB 형식이다. (ToonRenderer::create_texture 와 같은 규칙)
		let color_format = if renderer.get_color_space() == ColorSpace::Linear { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
		let create_array_texture = |label: &str, format: TextureFormat| {
			create_on_unit(gl, 0, || {
				gl.create_device_texture(&TextureDescriptor {
					shape: TextureShape::Array(layer_count as u32),
					level_count: read_texture_level_count(texture_size, texture_size),
					usage: TextureUsage { is_sampled: true, is_mipmap_generated: true, ..TextureUsage::default() },
					is_storage_immutable: true,
					..TextureDescriptor::new_plane(label, format, [texture_size; 2], read_layer_sampler())
				})
			})
		};
		let color_texture = create_array_texture("TerrainLayerColor", color_format)?;
		let detail_texture = create_array_texture("TerrainLayerDetail", TextureFormat::Rgba8Unorm)?;
		let layer_set = Self {
			texture_size,
			anisotropy: read_requested_texture_anisotropy(true, options.anisotropy),
			layer_list: RefCell::new(vec![TerrainLayer::default(); layer_count]),
			version: Cell::new(1),
			color_texture,
			color_format,
			detail_texture,
			is_mipmap_dirty: Cell::new(true),
			quality_serial: Cell::new(None),
		};
		for index in 0..layer_count {
			layer_set.set_layer_color_images(gl, index, None, None);
			layer_set.set_layer_detail_images(gl, index, None, None);
		}
		Ok(layer_set)
	}

	//==============================================================================
	/// 레이어의 값 바꾸기. (일부만 바꾸려면 get_layer 의 사본을 고쳐 준다, 맞지 않는 칸은 앞의 값을 그대로 둔다)
	///
	/// # 인자
	/// - `index`: 레이어 번호. (0 ~ get_layer_count() - 1, 밖이면 무시한다)
	/// - `layer`: 새 값. (tile_size 는 0 보다 큰 유한한 수, roughness 와 metallic 은 1 까지로 자른다)
	//==============================================================================
	pub fn set_layer(&self, index: usize, layer: &TerrainLayer) {
		let mut layer_list = self.layer_list.borrow_mut();
		let Some(current) = layer_list.get_mut(index) else {
			return;
		};
		let read_unit = |value: f64, fallback: f64| if value >= 0.0 { value.min(1.0) } else { fallback };
		if layer.tile_size > 0.0 && layer.tile_size.is_finite() {
			current.tile_size = layer.tile_size;
		}
		if layer.normal_scale.is_finite() {
			current.normal_scale = layer.normal_scale;
		}
		current.color = layer.color;
		current.roughness = read_unit(layer.roughness, current.roughness);
		current.metallic = read_unit(layer.metallic, current.metallic);
		self.version.set(self.version.get() + 1);
	}

	//==============================================================================
	/// 레이어의 값 반환.
	///
	/// # 인자
	/// - `index`: 레이어 번호.
	///
	/// # 돌려줌
	/// 값의 사본. (없는 번호면 None)
	//==============================================================================
	pub fn get_layer(&self, index: usize) -> Option<TerrainLayer> {
		self.layer_list.borrow().get(index).copied()
	}

	//==============================================================================
	/// 레이어의 색과 높이 그림 바꾸기. (한 장에 담겨 같이 바뀐다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `index`: 레이어 번호. (밖이면 무시한다)
	/// - `base_color_image`: 색 그림. (sRGB, 없으면 흰색)
	/// - `height_image`: 높이 그림. (빨강이 높이, 높이 기준 섞기가 쓴다, 없으면 1)
	///
	/// # 예제
	/// 무늬를 넣은 레이어
	/// ```rust,no_run
	/// use vanilla::{TerrainLayerImage, TerrainLayerSet};
	///
	/// fn paint_checker(gl: &vanilla::GlContext, layer_set: &TerrainLayerSet) {
	/// 	let pixels = [90, 120, 40, 255, 70, 100, 30, 255, 70, 100, 30, 255, 90, 120, 40, 255];
	/// 	layer_set.set_layer_color_images(gl, 0, Some(TerrainLayerImage { width: 2, height: 2, pixels: &pixels }), None);
	/// }
	/// ```
	//==============================================================================
	pub fn set_layer_color_images(&self, gl: &GlContext, index: usize, base_color_image: Option<TerrainLayerImage>, height_image: Option<TerrainLayerImage>) {
		let size = self.texture_size as usize;
		let mut texels = vec![255u8; size * size * 4];
		if let Some(colors) = resample_terrain_image(base_color_image, size) {
			for (texel, color) in texels.chunks_exact_mut(4).zip(colors.chunks_exact(4)) {
				texel[..3].copy_from_slice(&color[..3]);
			}
		}
		if let Some(heights) = resample_terrain_image(height_image, size) {
			for (texel, height) in texels.chunks_exact_mut(4).zip(heights.chunks_exact(4)) {
				texel[3] = height[0];
			}
		}
		self.upload_layer(gl, self.color_texture, self.color_format, index, &texels);
	}

	//==============================================================================
	/// 레이어의 노멀과 가려짐과 거칠기 그림 바꾸기. (한 장에 담겨 같이 바뀐다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `index`: 레이어 번호. (밖이면 무시한다)
	/// - `normal_image`: 노멀 그림. (초록이 위, 없으면 평평하다)
	/// - `occlusion_roughness_image`: 가려짐(빨강)과 거칠기(초록) 그림. (glTF 의 꼴, 없으면 1)
	//==============================================================================
	pub fn set_layer_detail_images(&self, gl: &GlContext, index: usize, normal_image: Option<TerrainLayerImage>, occlusion_roughness_image: Option<TerrainLayerImage>) {
		let size = self.texture_size as usize;
		// 노멀의 x, y, 거칠기, 가려짐. (평평한 노멀은 128)
		let mut texels = [128u8, 128, 255, 255].repeat(size * size);
		if let Some(normals) = resample_terrain_image(normal_image, size) {
			for (texel, normal) in texels.chunks_exact_mut(4).zip(normals.chunks_exact(4)) {
				texel[..2].copy_from_slice(&normal[..2]);
			}
		}
		if let Some(surfaces) = resample_terrain_image(occlusion_roughness_image, size) {
			for (texel, surface) in texels.chunks_exact_mut(4).zip(surfaces.chunks_exact(4)) {
				texel[2] = surface[1];
				texel[3] = surface[0];
			}
		}
		self.upload_layer(gl, self.detail_texture, TextureFormat::Rgba8Unorm, index, &texels);
	}

	//==============================================================================
	/// 배열의 한 장 올리기. (밉맵은 다음에 묶을 때 한 번 짓는다)
	//==============================================================================
	fn upload_layer(&self, gl: &GlContext, texture: GlTexture, format: TextureFormat, index: usize, texels: &[u8]) {
		if index >= self.get_layer_count() {
			return;
		}
		let region = TextureRegion { level: 0, layer: index as u32, origin: [0, 0], size: [self.texture_size; 2] };
		create_on_unit(gl, 0, || gl.write_device_texture(texture, &region, format, texels, self.texture_size as usize * 4));
		self.is_mipmap_dirty.set(true);
	}

	//==============================================================================
	/// 그리기 전에 밉맵과 품질 맞추기. (그림이나 엔진 품질 설정이 바뀐 때만 한다, 원본 prepareTextures)
	//==============================================================================
	pub(crate) fn prepare_textures(&self, gl: &GlContext) {
		let texture_quality = read_texture_quality();
		if !self.is_mipmap_dirty.get() && self.quality_serial.get() == Some(texture_quality.change_serial) {
			return;
		}
		let sampler = read_layer_sampler();
		create_on_unit(gl, 0, || {
			for texture in [self.color_texture, self.detail_texture] {
				if self.is_mipmap_dirty.get() {
					// GL 은 읽을 첫 단계부터 밉맵을 짓는다.
					gl.set_device_texture_sampler(texture, &sampler);
					gl.generate_device_texture_mipmap(texture);
				}
				gl.set_device_texture_sampler(texture, &create_quality_sampler(sampler, self.anisotropy, read_texture_level_count(self.texture_size, self.texture_size), texture_quality.anisotropy_quality, texture_quality.mipmap_limit));
			}
		});
		self.is_mipmap_dirty.set(false);
		self.quality_serial.set(Some(texture_quality.change_serial));
	}

	//==============================================================================
	/// 레이어 수 반환.
	///
	/// # 돌려줌
	/// 레이어 수.
	//==============================================================================
	pub fn get_layer_count(&self) -> usize {
		self.layer_list.borrow().len()
	}

	//==============================================================================
	/// 그림 한 변의 화소 수 반환.
	///
	/// # 돌려줌
	/// 화소 수.
	//==============================================================================
	pub fn get_texture_size(&self) -> u32 {
		self.texture_size
	}

	//==============================================================================
	/// 값이 바뀐 차례 반환. (재질이 유니폼을 다시 올릴지 본다)
	///
	/// # 돌려줌
	/// 바뀔 때마다 오르는 수.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.version.get()
	}

	//==============================================================================
	/// 색과 높이의 배열 텍스처 반환.
	///
	/// # 돌려줌
	/// 텍스처. (RGB 색, A 높이)
	//==============================================================================
	pub fn get_color_texture(&self) -> GlTexture {
		self.color_texture
	}

	//==============================================================================
	/// 노멀과 거칠기와 가려짐의 배열 텍스처 반환.
	///
	/// # 돌려줌
	/// 텍스처. (RG 노멀, B 거칠기, A 가려짐)
	//==============================================================================
	pub fn get_detail_texture(&self) -> GlTexture {
		self.detail_texture
	}

	//==============================================================================
	/// 유니폼에 올릴 레이어 색과 거칠기. (레이어마다 [r, g, b, 거칠기], 원본 readLayerColors)
	//==============================================================================
	pub(crate) fn read_layer_colors(&self) -> Vec<f32> {
		self.layer_list.borrow().iter().flat_map(|layer| [layer.color[0] as f32, layer.color[1] as f32, layer.color[2] as f32, layer.roughness as f32]).collect()
	}

	//==============================================================================
	/// 유니폼에 올릴 레이어 값. (레이어마다 [1 / 타일 크기, 노멀 세기, 금속, 0], 원본 readLayerSettings)
	//==============================================================================
	pub(crate) fn read_layer_settings(&self) -> Vec<f32> {
		self.layer_list.borrow().iter().flat_map(|layer| [(1.0 / layer.tile_size) as f32, layer.normal_scale as f32, layer.metallic as f32, 0.0]).collect()
	}

	//==============================================================================
	/// 파괴. (텍스처를 지운다, 이 묶음을 쓰는 재질로 더 그리지 않을 때 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		gl.delete_device_texture(self.color_texture);
		gl.delete_device_texture(self.detail_texture);
	}
}

//==============================================================================
/// 레이어 그림의 샘플러. (되풀이, 품질을 걸기 전의 것)
//==============================================================================
fn read_layer_sampler() -> SamplerDescriptor {
	SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn images_resample_like_the_original_engine() {
		let resample = |width: usize, height: usize, pixels: &[u8], size: usize| resample_terrain_image(Some(TerrainLayerImage { width, height, pixels }), size);
		let source: Vec<u8> = (0..64).map(|index| index * 4).collect();
		assert_eq!(resample(4, 4, &source, 4).as_deref(), Some(source.as_slice()));
		assert!(resample(3, 5, &[77; 60], 8).unwrap().iter().all(|&value| value == 77));
		let stripes: Vec<u8> = (0..8 * 8 * 4).map(|index| if (index >> 2) % 2 == 0 { 200 } else { 100 }).collect();
		assert!(resample(8, 8, &stripes, 2).unwrap().iter().all(|&value| value == 150));
		let enlarged = resample(2, 1, &[0, 0, 0, 0, 240, 240, 240, 240], 4).unwrap();
		assert_eq!([enlarged[0], enlarged[4], enlarged[8], enlarged[12]], [60, 60, 180, 180]);
		assert!(resample(2, 2, &[0; 15], 4).is_none());
	}
}
