//==============================================================================
//! 창 왼쪽 아래의 렌더 영역을 떠 두는 텍스처. (드로잉 버퍼 남기개와 렌더 영역 늘이개가 쓴다)
//! - 텍스처는 크기가 바뀔 때만 다시 짓고, 그 밖의 프레임은 있던 텍스처에 옮긴다.
//! - 형식은 GL 이 창을 GL_RGBA 텍스처로 뜰 때 고르는 것과 같게 창의 비트를 따른다. 알파가 없는 창도 네 채널이고 알파는 1 이 된다.
//==============================================================================
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureDescriptor, TextureFormat, TextureRegion, TextureUsage, WrapMode};

//==============================================================================
/// 창을 떠 둘 텍스처의 형식. (실수 창과 10 비트 창은 그 비트 그대로, 그 밖에는 네 채널 8 비트)
///
/// # 인자
/// - `canvas_format`: 창의 색 형식. (엔진의 표에 없는 형식이면 None)
//==============================================================================
fn read_copy_format(canvas_format: Option<TextureFormat>) -> TextureFormat {
	match canvas_format {
		Some(TextureFormat::Rgba16Float | TextureFormat::Rgb16Float) => {
			TextureFormat::Rgba16Float
		}
		Some(TextureFormat::Rgba32Float) => {
			TextureFormat::Rgba32Float
		}
		Some(TextureFormat::Rgb10A2Unorm) => {
			TextureFormat::Rgb10A2Unorm
		}
		_ => {
			TextureFormat::Rgba8Unorm
		}
	}
}

//==============================================================================
/// 창의 렌더 영역을 떠 두는 텍스처.
//==============================================================================
pub(crate) struct CanvasCopy {
	/// 읽을 때 선형으로 거를지. (아니면 가까운 텍셀)
	is_linear: bool,
	/// 떠 둔 텍스처. (아직 뜨지 않았으면 None)
	texture: Option<GlTexture>,
	/// 떠 둔 크기. (렌더 픽셀, 아직 뜨지 않았으면 0)
	size: [i32; 2],
}

impl CanvasCopy {
	//==============================================================================
	/// 생성. (텍스처는 처음 뜰 때 짓는다)
	///
	/// # 인자
	/// - `is_linear`: 읽을 때 선형으로 거를지.
	//==============================================================================
	pub(crate) fn new(is_linear: bool) -> CanvasCopy {
		CanvasCopy { is_linear, texture: None, size: [0, 0] }
	}

	//==============================================================================
	/// 그 크기로 떠 둔 텍스처. (뜬 적이 없거나 크기가 다르면 None)
	//==============================================================================
	pub(crate) fn find_texture(&self, size: [i32; 2]) -> Option<GlTexture> {
		self.texture.filter(|_| self.size == size)
	}

	//==============================================================================
	/// 창의 왼쪽 아래 영역 뜨기. (텍스처는 유닛 0 에 묶은 채 둔다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `size`: 영역의 가로와 세로. (렌더 픽셀, 1 이상)
	///
	/// # 돌려줌
	/// 떠 둔 텍스처. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn capture(&mut self, gl: &GlContext, size: [i32; 2]) -> Result<GlTexture, String> {
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		let texture = match self.find_texture(size) {
			Some(texture) => {
				texture
			}
			None => {
				if let Some(previous_texture) = self.texture.take() {
					gl.delete_device_texture(previous_texture);
				}
				let format = read_copy_format(gl.read_canvas_signature().colors[0]);
				let sampler = SamplerDescriptor::new(self.is_linear, MipmapFilter::None, WrapMode::ClampToEdge);
				let texture = gl.create_device_texture(&TextureDescriptor {
					usage: TextureUsage { is_sampled: true, is_render_target: false, is_copied: true, is_mipmap_generated: false },
					..TextureDescriptor::new_plane("CanvasCopy", format, size.map(|length| length as u32), sampler)
				})?;
				self.texture = Some(texture);
				self.size = size;
				texture
			}
		};
		gl.copy_device_target_to_texture(ReadSource::Canvas, [0, 0], texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: size.map(|length| length as u32) });
		Ok(texture)
	}
}

// 창 없는 GL 컨텍스트(CGL)로 그려 보는 시험이라 맥에서만 짓는다. (glstatecache 의 tests::create_surfaceless_context)
#[cfg(all(test, target_os = "macos"))]
mod tests {
	use super::*;
	use crate::core::graphicsdevice::gldevice;
	use glow::HasContext;

	//==============================================================================
	/// 떠 둘 형식은 GL 이 그 형식의 창을 GL_RGBA 텍스처로 뜰 때 스스로 고르는 형식과 같다. (창 대신 같은 형식의 판으로 본다)
	//==============================================================================
	#[test]
	fn copy_format_matches_what_gl_picks() {
		let gl = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
		let raw = gl.read_opengl("raw");
		for internal_format in [glow::RGBA8, glow::RGB8, glow::SRGB8_ALPHA8, glow::RGB10_A2, glow::RGBA16F, glow::RGBA32F] {
			unsafe {
				let source_texture = raw.create_texture().expect("텍스처");
				raw.bind_texture(glow::TEXTURE_2D, Some(source_texture));
				raw.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, 4, 4, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let framebuffer = raw.create_framebuffer().expect("판");
				raw.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
				raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(source_texture), 0);
				raw.clear_buffer_f32_slice(glow::COLOR, 0, &[0.25, 0.5, 0.75, 1.0]);
				let copied_texture = raw.create_texture().expect("텍스처");
				raw.bind_texture(glow::TEXTURE_2D, Some(copied_texture));
				raw.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA, 0, 0, 4, 4, 0);
				let picked_format = raw.get_tex_level_parameter_i32(glow::TEXTURE_2D, 0, glow::TEXTURE_INTERNAL_FORMAT) as u32;
				let canvas_format = gl.read_device_target_signature(Some(framebuffer)).colors[0];
				assert_eq!(gldevice::read_internal_format(read_copy_format(canvas_format)), picked_format, "0x{:X} {:?}", internal_format, canvas_format);
				assert_eq!(raw.get_error(), glow::NO_ERROR);
				raw.delete_framebuffer(framebuffer);
				raw.delete_texture(source_texture);
				raw.delete_texture(copied_texture);
			}
		}
	}
}
