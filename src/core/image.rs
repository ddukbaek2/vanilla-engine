//==============================================================================
//! 이미지. (원본 HTMLImageElement / ImageAsset 자리)
//! - 형식: 원본은 브라우저가 푸는 형식을 모두 받는다. 데스크탑은 image 크레이트로 PNG, JPEG, WebP, GIF(첫 장), BMP, ICO, resvg 로 SVG,
//!   HEIF 상자는 엔진이 읽고 AV1 은 rav1d 로 풀어 AVIF 를 받는다. (core/avifimage.rs)
//!   웹은 원본처럼 그림을 늘 브라우저(HTMLImageElement)가 푼다. 애셋을 받을 때(ImageAsset, AssetLoader)와 ImageAsset::load_from_bytes 때 풀어 손잡이에 둔다.
//!   (platform/web.rs, AVIF 와 애니메이션 PNG 의 첫 장 포함) 웹의 이 길에는 image 크레이트와 엔진 JPEG 해독기를 싣지 않는다.
//!   그래서 웹의 load_from_memory 와 load_from_memory_with_mime_type 은 바이트를 그 자리에서 풀지 않고 Err 를 돌려준다. (원본에도 그림 바이트를 그 자리에서 푸는 길이 없다)
//! - 형(MIME)을 아는 바이트(data: 주소)는 load_from_memory_with_mime_type 으로 푼다. 브라우저처럼 형이 image/svg+xml 일 때만 SVG 이고, 그 밖은 내용으로 가린다.
//!   형을 모르는 바이트(파일)는 load_from_memory 가 내용으로 SVG 까지 가린다. (데스크탑에는 응답의 형이 없다)
//! - sniff_image_mime_type: WHATWG MIME 스니핑의 그림 표(ICO, CUR, BMP, GIF, WebP, PNG, JPEG)에 AVIF 를 더해 내용으로 형을 고른다. (데스크탑 Material 이 응답의 형 대신 쓴다)
//! - 색 프로필: 크롬처럼 그림에 박힌 색 공간(PNG 의 cICP, iCCP, gAMA 와 cHRM, JPEG 의 APP2 ICC, WebP 의 ICCP, AVIF 의 colr)을 sRGB 로 바꾼다. (core/colorprofile.rs)
//!   원본은 WebGL texImage2D 때 브라우저가 바꾼다. 3D 재질(graphics3d/material.rs)은 원본의 createImageBitmap(colorSpaceConversion "none")처럼 바꾸지 않는다.
//! - 픽셀은 프리멀티플라이드 알파 RGBA 로 들고 있다. (원본은 텍스처에 올릴 때 UNPACK_PREMULTIPLY_ALPHA 로 같은 일을 한다)
//! - Rc 로 나눠 쓰고, GPU 텍스처는 Graphic 의 ImageTextureCache 가 처음 그릴 때 만든다.
//! - GPU 에 올린 뒤에는 CPU 픽셀을 놓아 메모리를 돌려준다. (원본은 브라우저가 HTMLImageElement 를 들고 있다)
//!   픽셀을 다시 읽어야 하는 그림은 set_pixels_retained(true) 로 남긴다. (ShadowImage 는 그림을 받을 때 스스로 남기고, 이미 놓였으면 텍스처에서 되읽는다)
//!   그림은 올린 텍스처를 기억해, Canvas2D 처럼 Graphic 이 없는 곳도 놓인 픽셀을 텍스처에서 되읽는다. (imagetexturecache::restore_image_pixels_from_texture)
//! - 그래픽 컨텍스트를 잃으면(웹, 끼운 그래픽 장치) 올린 텍스처가 사라진다. 그래서 그림은 픽셀을 다시 얻을 곳(ImageSource)을 기억하고, 되살린 뒤 처음 그릴 때 거기서 얻어 다시 올린다. (reload_pixels, 원본은 브라우저의 그림 요소가 그 자리다)
//!   파일에서 읽은 것은 파일이나 그 바이트, 웹은 브라우저가 푼 그림 요소다. 코드로 지은 그림은 다시 얻을 곳이 없어 픽셀을 남긴다. (has_pixels 는 놓은 것으로 답한다) OpenGL 로 도는 데스크탑은 잃음을 알 길이 없어 남기지 않는다.
//! - 렌더 타깃 그림(원본 RenderTargetImage, RenderTarget::get_color_image 가 준다)은 픽셀 없이 타깃의 색 텍스처를 복사하지 않고 가리키는 살아 있는 그림이다.
//!   Sprite, UIImageView, ImageScroller, Frame 과 Graphic 의 그림 그리기(draw_image 와 그 형제들)가 보통 그림처럼 받고, 틴트, 전역 알파, 자르기, 섞기, 조각, 나인 슬라이스가 같게 걸린다.
//!   타깃의 지금 텍스처와 크기를 따라가고, 타깃을 지우면 크기가 0 이 되어 아무것도 그리지 않는다. 조각 사각형은 보통 그림처럼 왼쪽 위가 원점이다. (텍스처는 아래 줄이 0 행이라 그리는 쪽이 V 를 뒤집는다)
//!   픽셀은 미리 곱한 알파, 화면 색(sRGB 값 그대로)으로 읽는다. 실수 색(RGBA16F) 타깃은 값 그대로 그려 0 ~ 1 밖이 잘린다. (HDR 은 ToonPostProcess 로 마무리한 RGBA8 타깃을 쓴다)
//!   거르기는 이미지 스무딩 설정을 따르고 밉맵은 쓰지 않는다. (크게 줄여 그릴 것은 그 크기로 그리거나 RenderTarget::read_image 로 구워 쓴다)
//!   CPU 픽셀이 필요한 ShadowImage 와 Canvas2D 는 받지 않는다. (read_image 로 구운 그림을 준다)
//! - 압축 그림(원본 CompressedImage, CompressedTexture::get_image 가 준다)은 GPU 압축 꼴(BC, ASTC, ETC2)을 풀지 않고 올리는 그림이다.
//!   Sprite, UIImageView, ImageScroller, Frame, 파티클과 Graphic 의 그림 그리기가 보통 그림처럼 받고 틴트, 전역 알파, 자르기, 섞기, 조각, 나인 슬라이스가 같게 걸린다.
//!   색은 화면 색(sRGB 값 그대로), 알파는 미리 곱한 것으로 읽는다. 밉맵 설정은 파일에 단계가 둘 이상일 때만 걸린다. (GPU 가 압축 꼴의 밉맵을 짓지 못한다)
//!   기기가 받지 않는 꼴이면 처음 그릴 때 한 번 알리고 그리지 않는다. CPU 픽셀이 필요한 ShadowImage 와 Canvas2D 는 받지 않는다.
//==============================================================================
use crate::base::identifier;
use crate::core::compressedtexture::CompressedTexture;
use crate::core::glcontext::read_context_loss;
use crate::core::graphic::GlTexture;
use std::cell::{Cell, Ref, RefCell};
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

//==============================================================================
/// 놓은 픽셀을 다시 얻을 곳. (컨텍스트를 잃었다 되살린 뒤 그림을 다시 올릴 때)
//==============================================================================
pub(crate) enum ImageSource {
	/// 없음. (코드로 지은 그림, 올리며 놓을 때 잃을 수 있는 컨텍스트면 KeptPixels 가 된다)
	None,
	/// 남긴 픽셀. (알파를 곱한 RGBA)
	KeptPixels(Vec<u8>),
	/// 그림 파일. (다시 읽어 푼다)
	#[cfg(not(target_arch = "wasm32"))]
	File(PathBuf),
	/// 그림 파일의 바이트. (애셋이 든 것을 나눠 든다, 두 번째는 내용을 보지 않고 SVG 로 푸는지)
	#[cfg(not(target_arch = "wasm32"))]
	Bytes(Rc<Vec<u8>>, bool),
	/// 브라우저가 푼 그림 요소. (캔버스에 그려 픽셀을 읽는다)
	#[cfg(target_arch = "wasm32")]
	Element(web_sys::HtmlImageElement),
}

//==============================================================================
/// 이미지. (프리멀티플라이드 알파 RGBA 픽셀과 크기, `Rc<Image>` 로 나눠 쓴다)
/// - GPU 텍스처는 Graphic 이 처음 그릴 때 올리고, 올린 뒤에는 CPU 픽셀을 놓는다. (set_pixels_retained(true) 면 남긴다)
///
/// # 예제
/// 파일에서 읽기
/// ```rust
/// use std::path::Path;
/// use vanilla::Image;
///
/// let image = Image::load(Path::new("examples/assets/atlas/icons.png")).unwrap();
/// assert_eq!((image.get_width(), image.get_height()), (128, 128));
/// assert!(image.has_pixels());
/// assert_eq!(image.get_pixels().len(), 128 * 128 * 4);
/// ```
///
/// 코드로 만든 픽셀은 알파를 곱해 든다
/// ```rust
/// use vanilla::Image;
///
/// let image = Image::create_from_pixels(2, 1, vec![255, 0, 0, 255, 255, 255, 255, 128]);
/// assert_eq!(&image.get_pixels()[0..4], &[255, 0, 0, 255]);
/// assert_eq!(&image.get_pixels()[4..8], &[128, 128, 128, 128]);
/// assert_ne!(image.get_instance_id(), Image::create_from_pixels(1, 1, vec![0, 0, 0, 0]).get_instance_id());
/// ```
//==============================================================================
pub struct Image {
	instance_id: u64,
	/// 너비. (렌더 타깃 그림은 타깃을 따라 바뀐다)
	width: Cell<u32>,
	/// 높이.
	height: Cell<u32>,
	/// 프리멀티플라이드 RGBA. (GPU 에 올린 뒤 놓았으면 비어 있다)
	pixels: RefCell<Vec<u8>>,
	/// GPU 에 올린 뒤에도 CPU 픽셀을 남길지.
	is_pixels_retained: Cell<bool>,
	/// GPU 에 올린 텍스처와 그때까지 컨텍스트를 잃은 수. (놓은 픽셀을 되읽을 때 쓴다, 올리기 전에는 None)
	uploaded_texture: Cell<Option<(GlTexture, u32)>>,
	/// 놓은 픽셀을 다시 얻을 곳.
	source: RefCell<ImageSource>,
	/// 렌더 타깃 그림인지. (RenderTarget::get_color_image 가 지은 것)
	is_render_target_image: bool,
	/// 렌더 타깃의 지금 색 텍스처. (렌더 타깃 그림만, 타깃을 지웠으면 None)
	render_target_texture: Cell<Option<GlTexture>>,
	/// 렌더 타깃이 텍스처를 지은 번호. (GL 이름은 지운 뒤 다시 나올 수 있어 이것으로 견준다)
	render_target_serial: Cell<u64>,
	/// 압축 그림인지. (CompressedTexture::get_image 가 지은 것)
	is_compressed_image: bool,
	/// 올릴 압축 텍스처. (압축 그림만, 올린 뒤 놓았으면 None)
	compressed_texture: RefCell<Option<Rc<CompressedTexture>>>,
	/// 캔버스가 준 그림인지. (Canvas2D::to_image, 내용이 자주 바뀌어 실행 중 아틀라스가 모으지 않는다)
	is_canvas_image: Cell<bool>,
}

impl Image {
	//==============================================================================
	/// 파일에서 읽기. (load_from_memory 의 형식, 데스크탑은 읽은 파일을 리소스 사용량에 적는다)
	///
	/// # 인자
	/// - `path`: 읽을 그림 파일 경로.
	///
	/// # 돌려줌
	/// 읽어 푼 그림. 파일을 읽지 못하거나 풀지 못하면 그 까닭을 담은 Err.
	//==============================================================================
	pub fn load(path: &Path) -> Result<Rc<Image>, String> {
		let bytes = crate::platform::assetfile::read_file(path).map_err(|error| format!("이미지 읽기 실패 ({}): {}", path.display(), error))?;
		#[cfg(not(target_arch = "wasm32"))]
		{
			crate::base::platform::record_loaded_file(&path.to_string_lossy(), bytes.len() as u64);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			let (width, height, pixels) = Image::decode_premultiplied_pixels(&bytes)?;
			let image = Image::create_from_premultiplied_pixels(width, height, pixels);
			image.set_source(ImageSource::File(path.to_path_buf()));
			Ok(image)
		}
		#[cfg(target_arch = "wasm32")]
		{
			Image::load_from_memory(&bytes)
		}
	}

	//==============================================================================
	/// 메모리에서 읽기. (데스크탑, PNG, JPEG, WebP, GIF 의 첫 장, BMP, ICO, SVG, AVIF)
	/// - 웹은 원본처럼 브라우저가 비동기로 푼다. (ImageAsset::load, ImageAsset::load_from_bytes, AssetLoader 가 풀어 손잡이에 둔다) 웹에서 여기를 부르면 Err 다.
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	///
	/// # 돌려줌
	/// 푼 그림. 형식을 모르거나 풀지 못하면 그 까닭을 담은 Err.
	///
	/// # 예제
	/// 파일 바이트로 풀기
	/// ```rust
	/// use vanilla::Image;
	///
	/// let bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
	/// let image = Image::load_from_memory(&bytes).unwrap();
	/// assert_eq!(image.get_width(), 128);
	/// assert!(Image::load_from_memory(b"not an image").is_err());
	/// ```
	//==============================================================================
	pub fn load_from_memory(bytes: &[u8]) -> Result<Rc<Image>, String> {
		#[cfg(not(target_arch = "wasm32"))]
		{
			let (width, height, pixels) = Image::decode_premultiplied_pixels(bytes)?;
			Ok(Image::create_from_encoded_bytes(width, height, pixels, bytes, false))
		}
		#[cfg(target_arch = "wasm32")]
		{
			Image::load_raster_from_memory(bytes)
		}
	}

	//==============================================================================
	/// 그림 파일의 바이트를 알파를 곱한 RGBA 픽셀로 풀기. (데스크탑, load_from_memory 와 같은 형식과 같은 바이트, Image 는 만들지 않는다)
	/// - 그림 풀기 일꾼 스레드(decodedimagestore)도 부른다. Image 를 만들지 않아 인스턴스 식별자(노드, 트윈과 같이 쓰는 셈)를 쓰지 않는다.
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	///
	/// # 돌려줌
	/// (너비, 높이, 알파를 곱한 RGBA 픽셀). 형식을 모르거나 풀지 못하면 그 까닭을 담은 Err.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn decode_premultiplied_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
		if is_svg_bytes(bytes) {
			return decode_svg_pixels(bytes);
		}
		decode_raster_premultiplied_pixels(bytes)
	}

	//==============================================================================
	/// 형을 아는 바이트 읽기. (브라우저처럼 형이 image/svg+xml 이면 SVG, 그 밖은 내용으로 가린 래스터. data: 주소의 그림)
	/// - 웹은 원본처럼 브라우저가 비동기로 푼다. (여기서는 Err, load_from_memory 와 같다)
	///
	/// # 인자
	/// - `bytes`: 그림의 바이트.
	/// - `mime_type`: 그림의 형. ("image/png" 처럼, ; 뒤의 매개 변수와 대소문자는 보지 않는다)
	///
	/// # 돌려줌
	/// 푼 그림. 풀지 못하면 그 까닭을 담은 Err. (형이 image/svg+xml 이 아니면 형을 보지 않고 내용으로 가린다)
	//==============================================================================
	pub fn load_from_memory_with_mime_type(bytes: &[u8], mime_type: &str) -> Result<Rc<Image>, String> {
		let mime_essence = mime_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
		if mime_essence == "image/svg+xml" {
			#[cfg(not(target_arch = "wasm32"))]
			{
				let (width, height, pixels) = decode_svg_pixels(bytes)?;
				return Ok(Image::create_from_encoded_bytes(width, height, pixels, bytes, true));
			}
			#[cfg(target_arch = "wasm32")]
			{
				return Err(String::from("웹의 SVG 는 브라우저가 푼다."));
			}
		}
		Image::load_raster_from_memory(bytes)
	}

	//==============================================================================
	/// 래스터 그림 읽기. (웹, 브라우저가 풀므로 그 자리에서는 풀지 않는다)
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	fn load_raster_from_memory(_bytes: &[u8]) -> Result<Rc<Image>, String> {
		Err(String::from("브라우저가 풀지 못한 그림이다. (웹은 그림을 브라우저가 풀고 바이트를 그 자리에서 풀지 않는다, ImageAsset 이나 AssetLoader 로 읽는다)"))
	}

	//==============================================================================
	/// 래스터 그림 읽기. (데스크탑 AVIF 와 엔진 JPEG 해독기, image 크레이트의 형식, 내용으로 가린다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn load_raster_from_memory(bytes: &[u8]) -> Result<Rc<Image>, String> {
		let (width, height, pixels) = decode_raster_premultiplied_pixels(bytes)?;
		Ok(Image::create_from_encoded_bytes(width, height, pixels, bytes, false))
	}

	//==============================================================================
	/// 바이트에서 푼 픽셀로 생성. (잃을 수 있는 컨텍스트로 돌면 바이트를 베껴 둔다, 푼 픽셀보다 훨씬 작다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn create_from_encoded_bytes(width: u32, height: u32, pixels: Vec<u8>, bytes: &[u8], is_svg: bool) -> Rc<Image> {
		let image = Image::create_from_premultiplied_pixels(width, height, pixels);
		if crate::core::imagetexturecache::can_lose_registered_context() {
			image.set_source(ImageSource::Bytes(Rc::new(bytes.to_vec()), is_svg));
		}
		image
	}

	//==============================================================================
	/// 래스터 그림을 곧은 알파 RGBA 로 풀기. (마우스 포인터 그림처럼 알파를 곱하지 않은 픽셀이 필요한 곳, JPEG 은 엔진 해독기, 그 밖은 image 크레이트)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn decode_straight_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
		if sniff_image_mime_type(bytes) == Some("image/jpeg") {
			// JPEG 은 늘 불투명이라 곧은 알파와 곱한 알파가 같다.
			return decode_raster_premultiplied_pixels(bytes);
		}
		let rgba_image = image::load_from_memory(bytes).map_err(|error| error.to_string())?.into_rgba8();
		Ok((rgba_image.width(), rgba_image.height(), rgba_image.into_raw()))
	}

	//==============================================================================
	/// 텍스처용 곧은 알파 RGBA 로 풀기. (데스크탑의 툰 렌더러 create_texture_async, 웹에서 그 자리에서 푸는 3D 모형의 텍스처, 라이트맵. 원본 createImageBitmap 의 premultiplyAlpha none, colorSpaceConversion none)
	/// - 박힌 색 프로필(ICC, gAMA 같은)은 바꾸지 않는다. JPEG 은 엔진 해독기로 풀고 EXIF 방향을 따른다. 그 밖은 image 크레이트(PNG, WebP, GIF 의 첫 장, BMP, ICO)다.
	/// - AVIF 와 SVG 는 받지 않는다. (decode_straight_pixels 와 같다)
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	///
	/// # 돌려줌
	/// (너비, 높이, 곧은 알파 RGBA 픽셀). 풀지 못하면 까닭.
	//==============================================================================
	pub(crate) fn decode_texture_straight_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
		if sniff_image_mime_type(bytes) == Some("image/jpeg") {
			let decoded = crate::core::jpegimage::decode_jpeg(bytes).map_err(|error| format!("이미지 해석 실패: {}", error))?;
			return Ok(crate::core::jpegimage::apply_orientation(decoded.width, decoded.height, decoded.pixels, decoded.orientation));
		}
		let rgba_image = image::load_from_memory(bytes).map_err(|error| format!("이미지 해석 실패: {}", error))?.into_rgba8();
		Ok((rgba_image.width(), rgba_image.height(), rgba_image.into_raw()))
	}

	//==============================================================================
	/// 프리멀티플라이드 RGBA 픽셀로 생성. (SVG 를 그린 판처럼 이미 알파를 곱한 픽셀)
	///
	/// # 인자
	/// - `width`: 폭. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `pixels`: 알파를 곱한 RGBA 바이트. (줄마다 왼쪽에서 오른쪽으로, `width * height * 4` 개)
	///
	/// # 패닉
	/// `pixels` 길이가 `width * height * 4` 가 아니면. (원본 `ImageData` 가 길이가 틀리면 예외를 던지는 것과 같다)
	///
	/// # 돌려줌
	/// 새 그림. (새 인스턴스 식별자)
	//==============================================================================
	pub fn create_from_premultiplied_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Rc<Image> {
		assert_pixel_length(width, height, pixels.len());
		Rc::new(Image {
			instance_id: identifier::create_instance_id(),
			width: Cell::new(width),
			height: Cell::new(height),
			pixels: RefCell::new(pixels),
			is_pixels_retained: Cell::new(false),
			uploaded_texture: Cell::new(None),
			source: RefCell::new(ImageSource::None),
			is_render_target_image: false,
			render_target_texture: Cell::new(None),
			render_target_serial: Cell::new(0),
			is_compressed_image: false,
			compressed_texture: RefCell::new(None),
			is_canvas_image: Cell::new(false),
		})
	}

	//==============================================================================
	/// 스트레이트 알파 RGBA 픽셀로 생성. (코드로 만든 그림)
	///
	/// # 인자
	/// - `width`: 폭. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `straight_pixels`: 알파를 곱하지 않은 RGBA 바이트. (줄마다 왼쪽에서 오른쪽으로, `width * height * 4` 개, 들일 때 알파를 곱한다)
	///
	/// # 패닉
	/// `straight_pixels` 길이가 `width * height * 4` 가 아니면.
	///
	/// # 돌려줌
	/// 새 그림. (새 인스턴스 식별자)
	//==============================================================================
	pub fn create_from_pixels(width: u32, height: u32, straight_pixels: Vec<u8>) -> Rc<Image> {
		assert_pixel_length(width, height, straight_pixels.len());
		let mut pixels = straight_pixels;
		premultiply_straight_pixels(&mut pixels);
		Rc::new(Image {
			instance_id: identifier::create_instance_id(),
			width: Cell::new(width),
			height: Cell::new(height),
			pixels: RefCell::new(pixels),
			is_pixels_retained: Cell::new(false),
			uploaded_texture: Cell::new(None),
			source: RefCell::new(ImageSource::None),
			is_render_target_image: false,
			render_target_texture: Cell::new(None),
			render_target_serial: Cell::new(0),
			is_compressed_image: false,
			compressed_texture: RefCell::new(None),
			is_canvas_image: Cell::new(false),
		})
	}

	//==============================================================================
	/// 렌더 타깃 그림 생성. (RenderTarget::get_color_image 가 어태치먼트마다 하나 짓는다, 처음에는 텍스처 없이 크기 0)
	//==============================================================================
	pub(crate) fn create_render_target_image() -> Rc<Image> {
		Rc::new(Image {
			instance_id: identifier::create_instance_id(),
			width: Cell::new(0),
			height: Cell::new(0),
			pixels: RefCell::new(Vec::new()),
			is_pixels_retained: Cell::new(false),
			uploaded_texture: Cell::new(None),
			source: RefCell::new(ImageSource::None),
			is_render_target_image: true,
			render_target_texture: Cell::new(None),
			render_target_serial: Cell::new(0),
			is_compressed_image: false,
			compressed_texture: RefCell::new(None),
			is_canvas_image: Cell::new(false),
		})
	}

	//==============================================================================
	/// 압축 그림 생성. (CompressedTexture::get_image 가 짓는다, 크기는 0 단계)
	//==============================================================================
	pub(crate) fn create_compressed_image(compressed_texture: Rc<CompressedTexture>) -> Rc<Image> {
		Rc::new(Image {
			instance_id: identifier::create_instance_id(),
			width: Cell::new(compressed_texture.get_width()),
			height: Cell::new(compressed_texture.get_height()),
			pixels: RefCell::new(Vec::new()),
			is_pixels_retained: Cell::new(false),
			uploaded_texture: Cell::new(None),
			source: RefCell::new(ImageSource::None),
			is_render_target_image: false,
			render_target_texture: Cell::new(None),
			render_target_serial: Cell::new(0),
			is_compressed_image: true,
			compressed_texture: RefCell::new(Some(compressed_texture)),
			is_canvas_image: Cell::new(false),
		})
	}

	//==============================================================================
	/// 압축 그림인지. (CompressedTexture::get_image 가 준 그림, 원본의 image instanceof CompressedImage)
	/// - 압축 그림은 CPU 픽셀이 없다. (has_pixels 가 false) 텍스처는 보통 그림처럼 위 줄이 0 행이다.
	///
	/// # 돌려줌
	/// GPU 압축 꼴 그대로 올리는 그림이면 true.
	///
	/// # 예제
	/// 보통 그림은 압축 그림이 아니다
	/// ```rust
	/// use vanilla::Image;
	///
	/// let image = Image::create_from_pixels(1, 1, vec![255, 0, 0, 255]);
	/// assert!(!image.is_compressed_image());
	/// ```
	//==============================================================================
	pub fn is_compressed_image(&self) -> bool {
		self.is_compressed_image
	}

	//==============================================================================
	/// 올릴 압축 텍스처. (압축 그림이 아니거나 올린 뒤 놓았으면 None)
	//==============================================================================
	pub(crate) fn get_compressed_texture(&self) -> Option<Rc<CompressedTexture>> {
		self.compressed_texture.borrow().clone()
	}

	//==============================================================================
	/// 올린 압축 텍스처 놓기. (ImageTextureCache 가 GPU 에 올린 뒤 부른다, 픽셀을 남기게 했거나 컨텍스트를 잃을 수 있으면 그대로 둔다)
	///
	/// # 인자
	/// - `can_lose_context`: 올린 컨텍스트를 잃을 수 있는지. (원본의 압축 그림도 푼 것이 아니라 파일의 단계를 들고 있다)
	//==============================================================================
	pub(crate) fn release_compressed_texture(&self, can_lose_context: bool) {
		if !self.is_pixels_retained.get() && !can_lose_context {
			*self.compressed_texture.borrow_mut() = None;
		}
	}

	//==============================================================================
	/// 렌더 타깃의 지금 텍스처와 크기 걸기. (타깃이 텍스처를 짓거나 지울 때 부른다)
	//==============================================================================
	pub(crate) fn set_render_target_texture(&self, texture: Option<GlTexture>, serial: u64, width: u32, height: u32) {
		self.render_target_texture.set(texture);
		self.render_target_serial.set(serial);
		self.width.set(width);
		self.height.set(height);
	}

	//==============================================================================
	/// 렌더 타깃의 지금 텍스처. (타깃을 지웠거나 렌더 타깃 그림이 아니면 None)
	//==============================================================================
	pub(crate) fn get_render_target_texture(&self) -> Option<GlTexture> {
		self.render_target_texture.get()
	}

	//==============================================================================
	/// 렌더 타깃이 텍스처를 지은 번호. (0 은 텍스처가 없는 것)
	//==============================================================================
	pub(crate) fn get_render_target_serial(&self) -> u64 {
		self.render_target_serial.get()
	}

	//==============================================================================
	/// 렌더 타깃 그림인지. (RenderTarget::get_color_image 가 준 살아 있는 그림, 원본의 image instanceof RenderTargetImage)
	/// - 렌더 타깃 그림은 CPU 픽셀이 없고(has_pixels 가 false) 텍스처의 아래 줄이 0 행이다. Graphic::get_image_texture 로 텍스처를 받아 직접 쿼드를 쓰면 V 를 뒤집는다.
	///
	/// # 돌려줌
	/// 렌더 타깃의 텍스처를 가리키는 그림이면 true.
	///
	/// # 예제
	/// 보통 그림은 렌더 타깃 그림이 아니다
	/// ```rust
	/// use vanilla::Image;
	///
	/// let image = Image::create_from_pixels(1, 1, vec![255, 0, 0, 255]);
	/// assert!(!image.is_render_target_image());
	/// ```
	//==============================================================================
	pub fn is_render_target_image(&self) -> bool {
		self.is_render_target_image
	}

	//==============================================================================
	/// 인스턴스 식별자.
	///
	/// # 돌려줌
	/// 만들 때 받은 식별자. (그림마다 다르다, 텍스처 캐시의 열쇠)
	//==============================================================================
	pub fn get_instance_id(&self) -> u64 {
		self.instance_id
	}

	//==============================================================================
	/// 너비. (픽셀)
	///
	/// # 돌려줌
	/// 너비. (픽셀, 렌더 타깃 그림은 타깃의 지금 너비, 타깃을 지웠으면 0)
	//==============================================================================
	pub fn get_width(&self) -> u32 {
		self.width.get()
	}

	//==============================================================================
	/// 높이. (픽셀)
	///
	/// # 돌려줌
	/// 높이. (픽셀, 렌더 타깃 그림은 타깃의 지금 높이, 타깃을 지웠으면 0)
	//==============================================================================
	pub fn get_height(&self) -> u32 {
		self.height.get()
	}

	//==============================================================================
	/// 프리멀티플라이드 RGBA 픽셀. (GPU 에 올린 뒤 놓았으면 빈 배열, has_pixels 로 가린다)
	///
	/// # 돌려줌
	/// 픽셀 바이트를 빌린 것. (위 줄부터 RGBA, 놓았으면 빈 배열)
	//==============================================================================
	pub fn get_pixels(&self) -> Ref<'_, [u8]> {
		Ref::map(self.pixels.borrow(), |pixels| pixels.as_slice())
	}

	//==============================================================================
	/// CPU 픽셀을 들고 있는지. (GPU 에 올린 뒤 놓았으면 false)
	///
	/// # 돌려줌
	/// 픽셀 배열이 비지 않았으면 true.
	//==============================================================================
	pub fn has_pixels(&self) -> bool {
		!self.pixels.borrow().is_empty()
	}

	//==============================================================================
	/// GPU 에 올린 뒤에도 CPU 픽셀을 남길지 설정. (기본 false. 픽셀을 다시 읽는 그림이 켠다)
	///
	/// # 인자
	/// - `is_pixels_retained`: true 면 GPU 에 올린 뒤에도 CPU 픽셀을 남긴다.
	//==============================================================================
	pub fn set_pixels_retained(&self, is_pixels_retained: bool) {
		self.is_pixels_retained.set(is_pixels_retained);
	}

	//==============================================================================
	/// GPU 에 올린 뒤에도 CPU 픽셀을 남기는지.
	///
	/// # 돌려줌
	/// 남기게 했으면 true. (처음 false)
	//==============================================================================
	pub fn is_pixels_retained(&self) -> bool {
		self.is_pixels_retained.get()
	}

	//==============================================================================
	/// 캔버스가 준 그림으로 적기. (Canvas2D::to_image)
	//==============================================================================
	pub(crate) fn mark_canvas_image(&self) {
		self.is_canvas_image.set(true);
	}

	//==============================================================================
	/// 캔버스가 준 그림인지.
	//==============================================================================
	pub(crate) fn is_canvas_image(&self) -> bool {
		self.is_canvas_image.get()
	}

	//==============================================================================
	/// CPU 픽셀 놓기. (ImageTextureCache 가 GPU 에 올린 뒤 그 텍스처와 함께 부른다. 남기게 했으면 그대로 둔다)
	///
	/// # 인자
	/// - `uploaded_texture`: 올린 텍스처.
	/// - `can_lose_context`: 올린 컨텍스트를 잃을 수 있는지. (다시 얻을 곳이 없는 그림이면 픽셀을 버리지 않고 옮겨 둔다)
	//==============================================================================
	pub(crate) fn release_pixels(&self, uploaded_texture: GlTexture, can_lose_context: bool) {
		self.uploaded_texture.set(Some((uploaded_texture, read_context_loss().1)));
		if self.is_pixels_retained.get() {
			return;
		}
		let released_pixels = std::mem::take(&mut *self.pixels.borrow_mut());
		let mut source = self.source.borrow_mut();
		if can_lose_context && matches!(*source, ImageSource::None) {
			*source = ImageSource::KeptPixels(released_pixels);
		}
	}

	//==============================================================================
	/// GPU 에 올린 텍스처. (올리기 전이거나 그 뒤로 컨텍스트를 잃었으면 None)
	//==============================================================================
	pub(crate) fn get_uploaded_texture(&self) -> Option<GlTexture> {
		self.uploaded_texture.get().filter(|(_, loss_count)| read_context_loss() == (false, *loss_count)).map(|(texture, _)| texture)
	}

	//==============================================================================
	/// 놓은 픽셀을 다시 얻을 곳 정하기. (읽어 들이는 쪽이 그림을 지은 바로 뒤에)
	//==============================================================================
	pub(crate) fn set_source(&self, source: ImageSource) {
		*self.source.borrow_mut() = source;
	}

	//==============================================================================
	/// 놓은 픽셀을 다시 얻기. (텍스처가 사라졌을 때, 파일이나 바이트면 그 자리에서 푼다)
	///
	/// # 돌려줌
	/// 픽셀을 들고 있으면 true. 얻을 곳이 없거나, 파일이 사라졌거나 크기가 바뀌었으면 false.
	//==============================================================================
	pub(crate) fn reload_pixels(&self) -> bool {
		if self.has_pixels() {
			return true;
		}
		let mut source = self.source.borrow_mut();
		let result = match &mut *source {
			ImageSource::None => {
				return false;
			}
			ImageSource::KeptPixels(pixels) => {
				let pixels = std::mem::take(pixels);
				*source = ImageSource::None;
				Ok((self.width.get(), self.height.get(), pixels))
			}
			#[cfg(not(target_arch = "wasm32"))]
			ImageSource::File(path) => {
				crate::platform::assetfile::read_file(path).map_err(|error| format!("{} ({})", error, path.display())).and_then(|bytes| Image::decode_premultiplied_pixels(&bytes))
			}
			#[cfg(not(target_arch = "wasm32"))]
			ImageSource::Bytes(bytes, is_svg) => {
				if *is_svg { decode_svg_pixels(bytes) } else { Image::decode_premultiplied_pixels(bytes) }
			}
			#[cfg(target_arch = "wasm32")]
			ImageSource::Element(image_element) => {
				crate::platform::web::read_image_element_pixels(image_element).map(|(width, height, mut pixels)| {
					premultiply_straight_pixels(&mut pixels);
					(width, height, pixels)
				}).ok_or_else(|| String::from("그림 요소를 읽지 못했습니다"))
			}
		};
		drop(source);
		match result {
			Ok((width, height, pixels)) if (width, height) == (self.width.get(), self.height.get()) => {
				self.restore_pixels(pixels);
				true
			}
			Ok((width, height, _)) => {
				eprintln!("Image: 다시 읽은 그림의 크기가 {} x {} 에서 {} x {} 로 바뀌어 올리지 않습니다.", self.width.get(), self.height.get(), width, height);
				false
			}
			Err(error) => {
				eprintln!("Image: 놓은 픽셀을 다시 얻지 못했습니다. {}", error);
				false
			}
		}
	}

	//==============================================================================
	/// 놓았던 CPU 픽셀 되돌리기. (텍스처에서 되읽은 것)
	//==============================================================================
	pub(crate) fn restore_pixels(&self, pixels: Vec<u8>) {
		*self.pixels.borrow_mut() = pixels;
	}
}

//==============================================================================
/// RGBA 픽셀 길이가 너비x높이x4 인지 확인한다. (아니면 패닉)
//==============================================================================
fn assert_pixel_length(width: u32, height: u32, pixel_length: usize) {
	let expected_length = width as usize * height as usize * 4;
	assert!(pixel_length == expected_length, "Image: pixel length {} does not match {}x{} RGBA ({})", pixel_length, width, height, expected_length);
}

//==============================================================================
/// 내용으로 그림 형 고르기. (WHATWG MIME 스니핑 6.1 의 그림 표에 AVIF 를 더한 것, 모르면 None)
///
/// # 인자
/// - `bytes`: 그림 파일의 앞부분 바이트.
///
/// # 돌려줌
/// "image/x-icon", "image/bmp", "image/gif", "image/webp", "image/png", "image/jpeg", "image/avif" 가운데 하나. 맞는 것이 없으면 None. (SVG 는 가리지 않는다)
///
/// # 예제
/// 파일 머리로 형 고르기
/// ```rust
/// use vanilla::core::image::sniff_image_mime_type;
///
/// let png_bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
/// assert_eq!(sniff_image_mime_type(&png_bytes), Some("image/png"));
/// assert_eq!(sniff_image_mime_type(b"GIF89a"), Some("image/gif"));
/// assert_eq!(sniff_image_mime_type(b"plain text"), None);
/// ```
//==============================================================================
pub fn sniff_image_mime_type(bytes: &[u8]) -> Option<&'static str> {
	if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00]) {
		return Some("image/x-icon");
	}
	if bytes.starts_with(b"BM") {
		return Some("image/bmp");
	}
	if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
		return Some("image/gif");
	}
	if bytes.len() >= 14 && bytes.starts_with(b"RIFF") && &bytes[8..14] == b"WEBPVP" {
		return Some("image/webp");
	}
	if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
		return Some("image/png");
	}
	if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
		return Some("image/jpeg");
	}
	if is_avif_bytes(bytes) {
		return Some("image/avif");
	}
	None
}

//==============================================================================
/// 그림에 박힌 색 프로필. (크롬처럼 PNG 는 cICP, iCCP, sRGB, gAMA, cHRM, JPEG 는 APP2 ICC, WebP 는 ICCP, 그 밖과 없으면 None, 데스크탑)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn read_embedded_color_profile(bytes: &[u8]) -> Option<crate::core::colorprofile::EmbeddedColorProfile> {
	match sniff_image_mime_type(bytes) {
		Some("image/png") => {
			crate::core::colorprofile::read_png_color_profile(bytes)
		}
		Some("image/jpeg") => {
			crate::core::colorprofile::read_jpeg_color_profile(bytes)
		}
		Some("image/webp") => {
			crate::core::colorprofile::read_webp_color_profile(bytes)
		}
		_ => {
			None
		}
	}
}

//==============================================================================
/// AVIF 바이트인지. (ISO BMFF 의 첫 상자가 ftyp 이고 주 상표나 호환 상표에 avif 나 avis 가 있다)
//==============================================================================
fn is_avif_bytes(bytes: &[u8]) -> bool {
	if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
		return false;
	}
	let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
	let box_end = box_size.min(bytes.len());
	if box_end < 16 {
		return false;
	}
	let is_avif_brand = |brand: &[u8]| -> bool {
		brand == b"avif" || brand == b"avis"
	};
	if is_avif_brand(&bytes[8..12]) {
		return true;
	}
	bytes[16..box_end].chunks_exact(4).any(is_avif_brand)
}

//==============================================================================
/// SVG 바이트인지. (앞의 빈칸과 BOM 뒤가 '<' 로 시작하고 앞 4096 바이트 안에 "<svg" 가 있다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn is_svg_bytes(bytes: &[u8]) -> bool {
	let head_bytes = &bytes[..bytes.len().min(4096)];
	let head_text = String::from_utf8_lossy(head_bytes);
	let trimmed_text = head_text.trim_start_matches('\u{FEFF}').trim_start();
	trimmed_text.starts_with('<') && trimmed_text.contains("<svg")
}

//==============================================================================
/// SVG 풀기. (usvg 로 읽고 그림의 크기(width, height, 없으면 viewBox)로 tiny-skia 에 그린다. 글은 시스템 글꼴로)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn decode_svg_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
	static SYSTEM_FONT_DATABASE: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> = std::sync::OnceLock::new();
	let mut options = resvg::usvg::Options::default();
	// 글이 있는 SVG 만 시스템 글꼴을 읽는다. (처음 한 번)
	if String::from_utf8_lossy(bytes).contains("<text") {
		options.fontdb = SYSTEM_FONT_DATABASE.get_or_init(|| {
			let mut font_database = resvg::usvg::fontdb::Database::new();
			font_database.load_system_fonts();
			std::sync::Arc::new(font_database)
		}).clone();
	}
	// SVG 안의 JPEG 도 엔진 해독기로 푼다. (크롬은 SVG 안의 그림도 같은 libjpeg-turbo 로 푼다, 푼 것을 PNG 로 넘겨 resvg 가 그린다)
	let default_data_resolver = resvg::usvg::ImageHrefResolver::default_data_resolver();
	let default_string_resolver = resvg::usvg::ImageHrefResolver::default_string_resolver();
	options.image_href_resolver = resvg::usvg::ImageHrefResolver {
		resolve_data: Box::new(move |mime_type, data, options| default_data_resolver(mime_type, data, options).map(convert_svg_jpeg_to_png)),
		resolve_string: Box::new(move |href, options| default_string_resolver(href, options).map(convert_svg_jpeg_to_png)),
	};
	let tree = resvg::usvg::Tree::from_data(bytes, &options).map_err(|error| format!("SVG 해석 실패: {}", error))?;
	let image_size = tree.size().to_int_size();
	let mut pixmap = resvg::tiny_skia::Pixmap::new(image_size.width(), image_size.height()).ok_or_else(|| String::from("SVG 크기가 0"))?;
	resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
	Ok((image_size.width(), image_size.height(), pixmap.take()))
}

//==============================================================================
/// 래스터 그림을 알파를 곱한 RGBA 픽셀로 풀기. (데스크탑 AVIF 와 엔진 JPEG 해독기, image 크레이트의 형식, 내용으로 가린다, 박힌 색 프로필은 sRGB 로 바꾼다)
/// - Image 를 만들지 않는다. (그림 풀기 일꾼 스레드도 부른다)
///
/// # 인자
/// - `bytes`: 그림 파일의 바이트.
///
/// # 돌려줌
/// (너비, 높이, 알파를 곱한 RGBA 픽셀). 풀지 못하면 그 까닭.
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn decode_raster_premultiplied_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
	if is_avif_bytes(bytes) {
		return crate::core::avifimage::decode_avif_pixels(bytes);
	}
	if sniff_image_mime_type(bytes) == Some("image/jpeg") {
		let decoded = crate::core::jpegimage::decode_jpeg(bytes).map_err(|error| format!("이미지 해석 실패: {}", error))?;
		let pixels = match read_embedded_color_profile(bytes) {
			Some(color_profile) if color_profile.needs_conversion() => color_profile.convert_to_srgb_premultiplied(&decoded.pixels),
			_ => decoded.pixels,
		};
		// JPEG 은 늘 불투명이라 곧은 알파와 곱한 알파가 같다.
		return Ok(crate::core::jpegimage::apply_orientation(decoded.width, decoded.height, pixels, decoded.orientation));
	}
	let dynamic_image = image::load_from_memory(bytes).map_err(|error| format!("이미지 해석 실패: {}", error))?;
	let rgba_image = dynamic_image.to_rgba8();
	let width = rgba_image.width();
	let height = rgba_image.height();
	let mut pixels = rgba_image.into_raw();
	if let Some(color_profile) = read_embedded_color_profile(bytes) {
		if color_profile.needs_conversion() {
			return Ok((width, height, color_profile.convert_to_srgb_premultiplied(&pixels)));
		}
	}
	premultiply_straight_pixels(&mut pixels);
	Ok((width, height, pixels))
}

//==============================================================================
/// 곧은 알파 RGBA 픽셀에 알파를 곱하기. (반올림, 크롬 WebGL 의 UNPACK_PREMULTIPLY_ALPHA_WEBGL 과 같은 셈, Image::create_from_pixels 가 쓴다)
///
/// # 인자
/// - `pixels`: 곧은 알파 RGBA 바이트. (그 자리에서 곱한 값으로 바뀐다)
//==============================================================================
pub(crate) fn premultiply_straight_pixels(pixels: &mut [u8]) {
	for pixel in pixels.as_chunks_mut::<4>().0 {
		let alpha = pixel[3] as u32;
		pixel[0] = ((pixel[0] as u32 * alpha + 127) / 255) as u8;
		pixel[1] = ((pixel[1] as u32 * alpha + 127) / 255) as u8;
		pixel[2] = ((pixel[2] as u32 * alpha + 127) / 255) as u8;
	}
}

//==============================================================================
/// SVG 안의 JPEG 을 엔진 해독기로 풀어 PNG 로 바꾼다. (못 풀면 그대로 둔다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn convert_svg_jpeg_to_png(image_kind: resvg::usvg::ImageKind) -> resvg::usvg::ImageKind {
	let resvg::usvg::ImageKind::JPEG(data) = &image_kind else {
		return image_kind;
	};
	let Ok((width, height, pixels)) = Image::decode_straight_pixels(data) else {
		return image_kind;
	};
	let Some(rgba_image) = image::RgbaImage::from_raw(width, height, pixels) else {
		return image_kind;
	};
	let mut png_bytes: Vec<u8> = Vec::new();
	if rgba_image.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png).is_err() {
		return image_kind;
	}
	resvg::usvg::ImageKind::PNG(std::sync::Arc::new(png_bytes))
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 놓으면 비고, 남기게 하면 그대로이고, 되돌리면 다시 든다.
	//==============================================================================
	#[test]
	fn release_and_retain_pixels() {
		let image = Image::create_from_pixels(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 128]);
		assert!(image.has_pixels());
		assert_eq!(image.get_pixels()[7], 128);
		assert!(image.get_uploaded_texture().is_none());
		let uploaded_texture = glow::NativeTexture(std::num::NonZeroU32::new(1).expect("texture name"));
		image.set_pixels_retained(true);
		image.release_pixels(uploaded_texture, false);
		assert!(image.has_pixels());
		image.set_pixels_retained(false);
		image.release_pixels(uploaded_texture, false);
		assert!(!image.has_pixels() && !image.reload_pixels(), "잃지 않는 컨텍스트에서는 남기지 않는다");
		assert_eq!(image.get_uploaded_texture(), Some(uploaded_texture));
		assert!(image.get_pixels().is_empty());
		assert_eq!(image.get_width(), 2);
		image.restore_pixels(vec![1, 2, 3, 4, 5, 6, 7, 8]);
		assert!(image.has_pixels());
		assert_eq!(image.get_pixels()[4], 5);
	}

	//==============================================================================
	/// 컨텍스트를 잃을 수 있으면 놓은 픽셀을 다시 얻는다. (코드로 지은 것은 남긴 것에서 여러 번, 파일은 다시 읽어) 잃은 뒤의 텍스처는 되읽지 않는다.
	//==============================================================================
	#[test]
	#[cfg(not(target_arch = "wasm32"))]
	fn released_pixels_are_reloaded() {
		let texture = glow::NativeTexture(std::num::NonZeroU32::new(1).expect("texture name"));
		let generated_image = Image::create_from_pixels(1, 1, vec![10, 20, 30, 255]);
		let file_image = Image::load(Path::new("examples/assets/atlas/icons.png")).expect("그림");
		let byte_image = Image::load_from_memory(b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"1\"><rect width=\"2\" height=\"1\" fill=\"#fff\"/></svg>").expect("SVG");
		assert!(matches!(&*byte_image.source.borrow(), ImageSource::None), "잃을 컨텍스트가 없으면 바이트를 베끼지 않는다");
		for image in [&generated_image, &file_image, &byte_image] {
			let pixels = image.get_pixels().to_vec();
			for _ in 0..2 {
				image.release_pixels(texture, true);
				assert!(!image.has_pixels() && image.get_uploaded_texture() == Some(texture));
				crate::core::glcontext::GlContext::set_context_lost(true);
				crate::core::glcontext::GlContext::set_context_lost(false);
				assert!(image.get_uploaded_texture().is_none(), "잃기 앞의 텍스처다");
				assert!(image.reload_pixels() && *image.get_pixels() == pixels[..]);
			}
		}
		assert!(matches!(&*file_image.source.borrow(), ImageSource::File(_)));
		file_image.set_source(ImageSource::File(PathBuf::from("missing/file.png")));
		file_image.release_pixels(texture, true);
		assert!(!file_image.reload_pixels());
	}

	//==============================================================================
	/// 픽셀 길이가 너비x높이x4 가 아니면 만들지 않는다.
	//==============================================================================
	#[test]
	#[should_panic(expected = "pixel length 4 does not match 2x1")]
	fn create_rejects_wrong_pixel_length() {
		Image::create_from_premultiplied_pixels(2, 1, vec![0; 4]);
	}

	//==============================================================================
	/// 스트레이트 알파 픽셀도 길이가 틀리면 만들지 않는다.
	//==============================================================================
	#[test]
	#[should_panic(expected = "pixel length 9 does not match 1x2")]
	fn create_from_pixels_rejects_wrong_pixel_length() {
		Image::create_from_pixels(1, 2, vec![0; 9]);
	}

	//==============================================================================
	/// 형식: GIF, BMP, ICO 를 풀고, 데스크탑은 SVG 를 그림 크기로 그린다. (원본은 브라우저가 푸는 형식을 모두 받는다)
	//==============================================================================
	#[test]
	fn load_gif_bmp_ico_and_svg() {
		let mut source_image = ::image::RgbaImage::new(2, 2);
		source_image.put_pixel(0, 0, ::image::Rgba([255, 0, 0, 255]));
		source_image.put_pixel(1, 1, ::image::Rgba([0, 0, 255, 255]));
		for image_format in [::image::ImageFormat::Gif, ::image::ImageFormat::Bmp, ::image::ImageFormat::Ico] {
			let mut encoded_bytes: Vec<u8> = Vec::new();
			::image::DynamicImage::ImageRgba8(source_image.clone()).write_to(&mut std::io::Cursor::new(&mut encoded_bytes), image_format).expect("encode");
			let image = Image::load_from_memory(&encoded_bytes).expect("decode");
			assert_eq!((image.get_width(), image.get_height()), (2, 2), "{:?}", image_format);
			assert_eq!(&image.get_pixels()[0..4], &[255, 0, 0, 255], "{:?}", image_format);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			let svg_text = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"2\"><rect width=\"2\" height=\"2\" fill=\"#ff0000\"/></svg>";
			let svg_image = Image::load_from_memory(svg_text.as_bytes()).expect("svg");
			assert_eq!((svg_image.get_width(), svg_image.get_height()), (4, 2));
			assert_eq!(&svg_image.get_pixels()[0..4], &[255, 0, 0, 255]);
			assert_eq!(svg_image.get_pixels()[3 * 4 + 3], 0);
		}
	}

	//==============================================================================
	/// 내용으로 형 고르기(WHATWG 그림 표와 AVIF), 형을 아는 바이트는 image/svg+xml 일 때만 SVG 다.
	//==============================================================================
	#[test]
	fn sniff_and_load_with_mime_type() {
		assert_eq!(sniff_image_mime_type(&[0x00, 0x00, 0x01, 0x00, 1]), Some("image/x-icon"));
		assert_eq!(sniff_image_mime_type(&[0x00, 0x00, 0x02, 0x00, 1]), Some("image/x-icon"));
		assert_eq!(sniff_image_mime_type(b"BM\x00\x00"), Some("image/bmp"));
		assert_eq!(sniff_image_mime_type(b"GIF89a\x01"), Some("image/gif"));
		assert_eq!(sniff_image_mime_type(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some("image/webp"));
		assert_eq!(sniff_image_mime_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
		assert_eq!(sniff_image_mime_type(b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00mif1avif"), Some("image/avif"));
		assert_eq!(sniff_image_mime_type(b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00mif1heic"), None);
		assert_eq!(sniff_image_mime_type(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
		let mut png_bytes: Vec<u8> = Vec::new();
		::image::DynamicImage::ImageRgba8(::image::RgbaImage::new(1, 1)).write_to(&mut std::io::Cursor::new(&mut png_bytes), ::image::ImageFormat::Png).expect("png");
		assert_eq!(sniff_image_mime_type(&png_bytes), Some("image/png"));
		// 형이 틀려도 래스터는 내용으로 푼다. (브라우저와 같다)
		assert!(Image::load_from_memory_with_mime_type(&png_bytes, "text/plain").is_ok());
		#[cfg(not(target_arch = "wasm32"))]
		{
			let svg_bytes = b"<svg xmlns='http://www.w3.org/2000/svg' width='3' height='1'/>";
			assert_eq!(Image::load_from_memory_with_mime_type(svg_bytes, "Image/SVG+XML; charset=utf-8").expect("svg").get_width(), 3);
			assert!(Image::load_from_memory_with_mime_type(svg_bytes, "image/png").is_err());
		}
	}
}
