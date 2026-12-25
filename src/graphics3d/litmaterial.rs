//==============================================================================
//! Lit 머티리얼. (원본 graphics3d/litmaterial.js, metallic-roughness PBR 재질, 유니티 URP Lit, 언리얼 Default Lit, 고도 StandardMaterial3D, three.js MeshStandardMaterial 의 자리, 옛 이름 Material)
//! - 두 길로 그린다. 값과 텍스처, 셈(litshader.rs)은 두 길이 같다.
//!   메시 꼴: ToonRenderer 의 draw_mesh, draw_mesh_instanced, draw_mesh_instance_buffer 와 DrawQueue3D 의 그리기 꼴 mesh_material 에 준다. 셰이더 "vanilla/litMesh" 로 그려 툰, Unlit 재질과 한 장면에서 같은 빛(LightEnvironment), 같은 그림자를 받고 서로 드리운다.
//!   스킨 모형: SkinnedModel 의 드로어블이 쥐고 SkinnedModelRenderer 가 apply_with_program 으로 유니폼과 텍스처를 건다. (셰이더 "vanilla/lit" 이나 참조 셰이더)
//! - 짓는 길도 둘이다. new_with_options(값) 은 값으로 짓고, create_from_description 은 임포터가 만든 중립 머티리얼 서술(팩터 + 이미지 바이트, MaterialDescription)로 GL 텍스처까지 짓는다.
//!   new(shader_program) 은 옛 생성이다. (팩터가 모두 1 이고 양면, 0.4.3 의 Material 그대로)
//! - 텍스처를 주면 그 재질 키워드(baseTexture, normalMap, metallicRoughnessTexture, occlusionTexture, emissiveTexture, glossinessTexture, specularTexture, opacityTexture)를 스스로 켠다. 메시 꼴 셰이더는 켠 것만 읽는다.
//! - FBX 의 스펙큘러/글로스 맵은 glossiness 경로로 러프니스를 근사한다.
//! - 장면 빛에 환경맵이 있으면(LightEnvironment::set_environment_map) 바탕빛과 반사를 환경에서 받는다. 금속은 환경맵이 있어야 둘레를 비추고, 없으면 바탕색에 하늘과 땅 반구만 곱한 색이다.
//! - 재질 상태(그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개)는 담은 MaterialBase(get_material_base)가 들고 메시 꼴 그리기가 모두 읽는다. 스킨 모형 렌더러는 그리기 차례, 스텐실, 깊이 비교, 깊이 쓰기 끔만 읽는다. (양면, 불투명으로 그린다)
//!   면 버리기 처음 값은 값으로 지으면 Back, 옛 생성으로 지으면 Off 다. 서술로 지으면 서술의 is_double_sided 대로다. (create_default_description 의 처음 값은 참이라 Off)
//! - 모형 파일의 재질(SkinnedModel)은 glTF 2.0 의 doubleSided, alphaMode, alphaCutoff, 바탕색의 알파대로 짓는다. (create_from_description) 메시 꼴이 따르고 스킨 모형 렌더러는 전처럼 양면, 불투명으로 그린다.
//! - 텍스처 유닛 배치는 원본과 같다: 0 = base_color, 1 = 섀도우 맵 전용(사용 금지), 2 ~ 8 = normal / metallicRoughness /
//!   glossiness / occlusion / emissive / specular / opacity, 추가 슬롯은 9 이상.
//! - 원본과 다른 것:
//!   - 셰이더 프로그램은 `Rc<ShaderProgram>` 으로 렌더러와 나눠 든다. 모델의 드로어블은 `Rc<LitMaterial>` 로 가리킨다. (원본 참조 의미)
//!     원본이 인스턴스를 고치는 set_texture / set_use_alpha_cutout / set_subsurface_factor 는 &self 로 부를 수 있게 안에서 Cell 로 든다.
//!   - 이미지 해석은 원본 createImageBitmap(비동기) 대신 image 크레이트(png, jpeg, webp, gif, bmp, ico)로 그 자리에서 한다. 그래서 async 가 없다.
//!     형은 원본 크롬처럼 해석에 쓰지 않고 내용으로 가린다. (크롬 createImageBitmap(Blob) 도 Blob 의 형이 아니라 내용으로 해독기를 고른다)
//!     원본처럼 flip_y 면 위아래를 뒤집고, is_color_data 면 SRGB8_ALPHA8 로 올린다.
//!   - 원본 loadImageDescription(url) 의 Promise 는 ImageAsset 처럼 받기 손잡이(ImageDescriptionLoadHandle)다. load_image_description(엔진, 애셋 경로, 옵션)이
//!     엔진의 애셋 받기(데스크탑은 애셋 폴더 후보, 웹은 asset_base_url 에서 fetch)로 바이트를 부탁하고, 다 받으면 get_image_description 이 서술을 만든다.
//!     손잡이는 그대로 await 할 수 있다. (엔진 작업 안에서 LitMaterial::load_image_description(engine, 경로, 옵션).await 가 원본 await 처럼 서술을 낸다)
//!     mime_type 은 원본처럼 응답의 content-type 이다. (웹 fetch 응답 머리, 머리가 없으면 None) 데스크탑에는 응답이 없어 내용으로 고른 형이다.
//!     (Image::sniff_image_mime_type, WHATWG MIME 스니핑의 그림 표와 AVIF, 모르면 None) 바이트를 받는 create_image_description(bytes) 는 원본과 같다.
//!   - 원본 이미지 서술의 source(캔버스/비트맵)는 RGBA 픽셀(ImageSource)로 받는다.
//! - 바이트가 KTX2(GPU 압축 텍스처)면 원본처럼 풀지 않고 압축 꼴 그대로 올린다. (CompressedTexture, 노멀 맵은 BC5 도 된다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::asset::AssetLoadHandle;
use crate::core::compressedtexture::{is_two_channel_texture, CompressedTexture};
use crate::core::engine::Engine;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::ShaderProgram;
use crate::core::gluniform::GlUniformF64;
use crate::graphics3d::legacylitmaterial::LegacyLitState;
use crate::graphics3d::lightbakescene::{LightBakeMaterial, LightBakeModel};
use crate::graphics3d::materialbase::{CullMode, MaterialBase, MeshMaterial};
use crate::graphics3d::surfacedescription::{resolve_surface_description, SurfaceDescription};
use crate::graphics3d::meshshaders::{read_lit_mesh_shader, read_skin_mesh_shader};
use crate::graphics3d::shader::Shader;
use crate::graphics3d::skinmaterial::SkinValues;
use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonMaterialChunks};
use crate::graphics3d::texturequality::{apply_bound_texture_quality, read_texture_level_count, read_texture_quality, TextureQualityTracker};
use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 텍스처 유닛 배치. (1번은 SkinnedModel 의 섀도우 맵 전용, 사용 금지)
pub const TEXTURE_UNIT_BASECOLOR: u32 = 0;
/// 섀도우 맵 유닛. (SkinnedModel 렌더러 전용, 머티리얼은 쓰지 않는다)
pub const TEXTURE_UNIT_SHADOWMAP: u32 = 1;
/// 노멀 맵 유닛. (유니폼 normalTexture)
pub const TEXTURE_UNIT_NORMAL: u32 = 2;
/// 메탈릭 러프니스 맵 유닛. (유니폼 metallicRoughnessTexture)
pub const TEXTURE_UNIT_METALLICROUGHNESS: u32 = 3;
/// 글로시니스 맵 유닛. (유니폼 glossinessTexture, FBX 스펙큘러/글로스 경로)
pub const TEXTURE_UNIT_GLOSSINESS: u32 = 4;
/// 오클루전 맵 유닛. (유니폼 occlusionTexture)
pub const TEXTURE_UNIT_OCCLUSION: u32 = 5;
/// 이미시브 맵 유닛. (유니폼 emissiveTexture)
pub const TEXTURE_UNIT_EMISSIVE: u32 = 6;
/// 스펙큘러 맵 유닛. (유니폼 specularTexture)
pub const TEXTURE_UNIT_SPECULAR: u32 = 7;
/// 오파시티 맵 유닛. (유니폼 opacityTexture, 알파 컷아웃)
pub const TEXTURE_UNIT_OPACITY: u32 = 8;

/// 알파 컷아웃(오파시티 맵)의 알파 시험 문턱. (알파 시험 문턱을 따로 정하지 않은 재질을 메시 꼴로 그릴 때, 스킨 모형 셰이더의 상수와 같다)
pub(crate) const ALPHA_CUTOUT_CUTOFF: f64 = 0.5;

//==============================================================================
/// 이미 푼 RGBA 픽셀. (원본 이미지 서술의 source, 캔버스/비트맵 자리, 스트레이트 알파, 위에서 아래로)
///
/// # 예제
/// 2 x 1 픽셀(빨강, 파랑)을 이미지 서술의 source 로 넣기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::{ImageDescription, ImageSource};
///
/// let image_source = ImageSource { width: 2, height: 1, pixels: vec![255, 0, 0, 255, 0, 0, 255, 255] };
/// let image_description = ImageDescription { source: Some(Rc::new(image_source)), is_color_data: true, ..ImageDescription::default() };
/// assert!(image_description.bytes.is_empty());
/// assert_eq!(image_description.source.as_ref().map(|source| source.width), Some(2));
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ImageSource {
	/// 가로 픽셀 수.
	pub width: u32,
	/// 세로 픽셀 수.
	pub height: u32,
	/// RGBA 바이트. (픽셀마다 4 바이트, 위 행부터, 길이는 width x height x 4 이상)
	pub pixels: Vec<u8>,
}

//==============================================================================
/// 이미지 서술. (원본 { bytes, mime_type, flip_y, is_color_data, anisotropy } 또는 { source, flip_y })
/// - bytes 는 png / jpeg / webp 파일 내용이다. 같은 이미지를 여러 텍스처가 쓰면 Rc 로 나눠 든다. (FBX 비디오 중복 참조)
///
/// # 예제
/// 파일 바이트로 색 텍스처용 서술 만들기
/// ```rust
/// use vanilla::{ImageDescriptionOptions, LitMaterial};
///
/// let bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
/// let options = ImageDescriptionOptions { flip_y: false, is_color_data: true, anisotropy: 8.0 };
/// let image_description = LitMaterial::create_image_description(bytes, Some(String::from("image/png")), Some(options));
/// assert!(image_description.is_color_data);
/// assert_eq!(image_description.anisotropy, 8.0);
/// assert!(image_description.source.is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ImageDescription {
	/// 이미지 파일 내용. (png, jpeg, webp, gif, bmp, ico, 비고 source 도 없으면 create_texture 가 대체색을 쓴다)
	pub bytes: Rc<Vec<u8>>,
	/// 형. (응답의 content-type 이나 내용으로 고른 형, 해석에는 쓰지 않는다, 모르면 None)
	pub mime_type: Option<String>,
	/// 이미 푼 RGBA 픽셀. (있으면 bytes 대신 쓴다)
	pub source: Option<Rc<ImageSource>>,
	/// 올릴 때 위아래를 뒤집을지. (원본 createImageBitmap 의 imageOrientation)
	pub flip_y: bool,
	/// 색 데이터인지. (true 면 SRGB8_ALPHA8 로 올려 선형으로 샘플링, 노멀 같은 데이터 맵은 false)
	pub is_color_data: bool,
	/// 이방성 필터 단계. (0 이하면 쓰지 않음, 기기 최대치로 자른다, 확장이 없으면 무시)
	pub anisotropy: f64,
}

//==============================================================================
/// 이미지 서술 옵션. (원본 loadImageDescription 의 options { flip_y, is_color_data, anisotropy })
///
/// # 예제
/// 기본값은 모두 끈 것이고, 옵션을 None 으로 주면 기본값과 같다
/// ```rust
/// use vanilla::{ImageDescriptionOptions, LitMaterial};
///
/// assert_eq!(ImageDescriptionOptions::default(), ImageDescriptionOptions { flip_y: false, is_color_data: false, anisotropy: 0.0 });
/// let image_description = LitMaterial::create_image_description(vec![1, 2, 3], None, None);
/// assert!(!image_description.flip_y);
/// assert!(!image_description.is_color_data);
/// assert_eq!(image_description.anisotropy, 0.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImageDescriptionOptions {
	/// 위아래를 뒤집을지. (기본 false)
	pub flip_y: bool,
	/// 색 데이터인지. (true 면 sRGB 로 올린다, 기본 false)
	pub is_color_data: bool,
	/// 이방성 필터 단계. (0 이면 쓰지 않음, 기본 0)
	pub anisotropy: f64,
}

//==============================================================================
/// 이미지 서술 받기 손잡이. (LitMaterial::load_image_description 이 돌려준다. 원본 loadImageDescription 의 Promise 자리)
/// - 씬은 get_load_handle 을 SceneBase::track_load_handle 로 맡겨 다 받을 때까지 initialize 를 미룰 수 있다.
///
/// # 예제
/// 애셋 바이트를 받아 서술 만들기 (데스크탑은 그 자리에서 끝난다)
/// ```rust
/// use vanilla::{Engine, EngineConfiguration, ImageDescriptionOptions, LitMaterial};
///
/// let engine = Engine::new(EngineConfiguration::new());
/// let options = ImageDescriptionOptions { is_color_data: true, ..ImageDescriptionOptions::default() };
/// let load_handle = LitMaterial::load_image_description(&engine, "examples/assets/atlas/icons.png", Some(options));
/// assert!(load_handle.is_finished());
/// let image_description = load_handle.get_image_description().unwrap().unwrap();
/// assert_eq!(image_description.mime_type.as_deref(), Some("image/png"));
/// assert!(image_description.is_color_data);
///
/// let missing_load_handle = LitMaterial::load_image_description(&engine, "missing_texture.png", None);
/// assert!(missing_load_handle.get_image_description().unwrap().is_err());
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ImageDescriptionLoadHandle {
	load_handle: AssetLoadHandle,
	options: Option<ImageDescriptionOptions>,
}

impl ImageDescriptionLoadHandle {
	//==============================================================================
	/// 바이트 읽기 손잡이. (씬에 맡길 때)
	///
	/// # 돌려줌
	/// 바이트 읽기 손잡이. (SceneBase::track_load_handle 에 맡길 때)
	//==============================================================================
	pub fn get_load_handle(&self) -> &AssetLoadHandle {
		&self.load_handle
	}

	//==============================================================================
	/// 끝났는지. (받았거나 실패했거나)
	///
	/// # 돌려줌
	/// 받았거나 받기에 실패했으면 true.
	//==============================================================================
	pub fn is_finished(&self) -> bool {
		self.load_handle.is_finished()
	}

	//==============================================================================
	/// 받은 바이트로 이미지 서술 만들기. (받는 중이면 None, 받기에 실패하면 Err. 원본 문구 "LitMaterial image load failed: url")
	///
	/// # 돌려줌
	/// 받는 중이면 None. 받았으면 `Some(Ok(서술))`, 받기에 실패하면 `Some(Err("LitMaterial image load failed: 경로"))`.
	/// (옵션은 load_image_description 에 준 것, mime_type 은 응답의 content-type 이고 데스크탑은 내용으로 고른 형)
	//==============================================================================
	pub fn get_image_description(&self) -> Option<Result<ImageDescription, String>> {
		if !self.load_handle.is_finished() {
			return None;
		}
		let asset_path = self.load_handle.get_asset_path();
		match self.load_handle.get_bytes() {
			Some(bytes) => {
				let mime_type = LitMaterial::read_response_mime_type(&self.load_handle, &bytes);
				Some(Ok(LitMaterial::create_image_description(bytes.as_ref().clone(), mime_type, self.options)))
			}
			None => {
				Some(Err(format!("LitMaterial image load failed: {}", asset_path)))
			}
		}
	}
}

//==============================================================================
/// 이미지 서술 받기를 기다리는 퓨처. (ImageDescriptionLoadHandle 을 await 하면 된다. 원본 loadImageDescription 의 Promise 가 풀린 값)
///
/// # 예제
/// 엔진 작업 안에서 손잡이를 await 하기
/// ```rust,no_run
/// use vanilla::{Engine, ImageDescriptionOptions, LitMaterial};
///
/// fn load_texture_description(engine: &Engine) {
/// 	engine.spawn_task(|mut engine_context| async move {
/// 		let options = ImageDescriptionOptions { is_color_data: true, ..ImageDescriptionOptions::default() };
/// 		let load_handle = engine_context.with(|engine| LitMaterial::load_image_description(engine, "examples/assets/atlas/icons.png", Some(options)));
/// 		if let Ok(image_description) = load_handle.await {
/// 			assert!(!image_description.bytes.is_empty());
/// 		}
/// 	});
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ImageDescriptionLoadFuture {
	image_description_load_handle: ImageDescriptionLoadHandle,
}

impl Future for ImageDescriptionLoadFuture {
	type Output = Result<ImageDescription, String>;

	//==============================================================================
	/// 끝났는지 보기. (아직이면 다음 프레임에 다시 본다)
	//==============================================================================
	fn poll(self: Pin<&mut ImageDescriptionLoadFuture>, context: &mut Context<'_>) -> Poll<Result<ImageDescription, String>> {
		match self.image_description_load_handle.get_image_description() {
			Some(image_description_result) => {
				Poll::Ready(image_description_result)
			}
			None => {
				context.waker().wake_by_ref();
				Poll::Pending
			}
		}
	}
}

impl IntoFuture for ImageDescriptionLoadHandle {
	type Output = Result<ImageDescription, String>;
	type IntoFuture = ImageDescriptionLoadFuture;

	//==============================================================================
	/// 손잡이를 그대로 await 하기.
	//==============================================================================
	fn into_future(self) -> ImageDescriptionLoadFuture {
		ImageDescriptionLoadFuture {
			image_description_load_handle: self,
		}
	}
}

//==============================================================================
/// 중립 머티리얼 서술. (원본 createDefaultDescription 이 만드는 객체, 팩터 + 이미지, GL 무관)
///
/// # 예제
/// 기본 서술에 색과 거칠기를 바꾸고 노멀 맵 이미지 넣기
/// ```rust
/// use vanilla::{ImageDescriptionOptions, LitMaterial};
///
/// let mut description = LitMaterial::create_default_description();
/// assert_eq!(description.metallic_factor, 0.0);
/// description.base_color_factor = [0.8, 0.6, 0.5];
/// description.roughness_factor = 0.7;
/// let bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
/// description.normal_image = Some(LitMaterial::create_image_description(bytes, None, Some(ImageDescriptionOptions::default())));
/// assert!(description.normal_image.is_some());
/// assert!(description.base_color_image.is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct MaterialDescription {
	/// 베이스 컬러 배율. (선형 rgb, 텍스처 색에 곱한다, 기본 흰색)
	pub base_color_factor: [f64; 3],
	/// 메탈릭 배율. (0 ~ 1, 기본 0)
	pub metallic_factor: f64,
	/// 러프니스 배율. (0 ~ 1, 기본 1)
	pub roughness_factor: f64,
	/// 이미시브 배율. (선형 rgb, 이미시브 텍스처에 곱한다, 기본 검정)
	pub emissive_factor: [f64; 3],
	/// 베이스 컬러 이미지. (None 이면 1x1 흰색)
	pub base_color_image: Option<ImageDescription>,
	/// 노멀 맵 이미지. (None 이면 1x1 (128, 128, 255) 평평한 노멀)
	pub normal_image: Option<ImageDescription>,
	/// 메탈릭 러프니스 맵 이미지. (g 러프니스, b 메탈릭, None 이면 1x1 흰색)
	pub metallic_roughness_image: Option<ImageDescription>,
	/// 글로시니스 맵 이미지. (있으면 글로시니스 경로로 러프니스를 근사한다, None 이면 1x1 흰색)
	pub glossiness_image: Option<ImageDescription>,
	/// 오클루전 맵 이미지. (None 이면 1x1 흰색)
	pub occlusion_image: Option<ImageDescription>,
	/// 이미시브 맵 이미지. (None 이면 1x1 흰색)
	pub emissive_image: Option<ImageDescription>,
	/// 스펙큘러 맵 이미지. (None 이면 1x1 흰색)
	pub specular_image: Option<ImageDescription>,
	/// 오파시티 맵 이미지. (있으면 알파 컷아웃을 켠다, None 이면 1x1 흰색)
	pub opacity_image: Option<ImageDescription>,
	/// 바탕색의 알파. (0 ~ 1, 기본 1, 이 칸과 아래 세 칸은 메시 꼴 그리기만 읽는다)
	pub opacity: f64,
	/// 알파를 다루는 법. (glTF 2.0 의 글자: "OPAQUE" 알파를 읽지 않음, "MASK" alpha_cutoff 보다 작은 곳을 버림, "BLEND" 비침, 기본 None 이면 opacity 가 1 보다 작을 때 비침)
	pub alpha_mode: Option<String>,
	/// MASK 의 문턱. (기본 0.5)
	pub alpha_cutoff: f64,
	/// 양면인지. (기본 true, 거짓이면 뒷면을 그리지 않는다)
	pub is_double_sided: bool,
}

//==============================================================================
/// 머티리얼.
/// - 셰이더 템플릿 하나를 여러 머티리얼이 나눠 들고, apply 가 그 셰이더에 팩터 유니폼과 텍스처 유닛을 건다.
///
/// # 예제
/// 서술로 머티리얼을 짓고 그리기 전에 적용하기
/// ```rust,no_run
/// use vanilla::{ImageDescriptionOptions, LitMaterial, SkinnedModelRenderer};
///
/// fn create_material(gl: &vanilla::GlContext, skinned_model_renderer: &SkinnedModelRenderer) -> Result<LitMaterial, String> {
/// 	let mut description = LitMaterial::create_default_description();
/// 	description.base_color_factor = [0.8, 0.6, 0.5];
/// 	let bytes = std::fs::read("examples/assets/atlas/icons.png").map_err(|error| error.to_string())?;
/// 	let options = ImageDescriptionOptions { is_color_data: true, ..ImageDescriptionOptions::default() };
/// 	description.base_color_image = Some(LitMaterial::create_image_description(bytes, None, Some(options)));
/// 	let shader_program = skinned_model_renderer.get_shader_program();
/// 	let material = LitMaterial::create_from_description(gl, shader_program.clone(), &description)?;
/// 	shader_program.use_program(gl);
/// 	material.apply(gl);
/// 	Ok(material)
/// }
/// ```
//==============================================================================
pub struct LitMaterial {
	/// 재질 상태. (원본은 MaterialBase 를 상속한다)
	material_base: MaterialBase,
	/// 참조 셰이더 프로그램. (값으로 지었거나 렌더러 없이 지었으면 비어 있다)
	shader_program: OnceCell<Rc<ShaderProgram>>,
	base_color_factor: Cell<[f64; 3]>,
	metallic_factor: Cell<f64>,
	roughness_factor: Cell<f64>,
	emissive_factor: Cell<[f64; 3]>,
	use_glossiness: Cell<bool>,
	use_alpha_cutout: Cell<bool>,
	base_color_texture: Cell<Option<GlTexture>>,
	normal_texture: Cell<Option<GlTexture>>,
	metallic_roughness_texture: Cell<Option<GlTexture>>,
	glossiness_texture: Cell<Option<GlTexture>>,
	occlusion_texture: Cell<Option<GlTexture>>,
	emissive_texture: Cell<Option<GlTexture>>,
	specular_texture: Cell<Option<GlTexture>>,
	opacity_texture: Cell<Option<GlTexture>>,
	extra_texture_bindings: RefCell<Vec<(String, u32, Option<GlTexture>)>>,
	subsurface_factor: Cell<f64>,
	/// 이 머티리얼이 지은 기본 슬롯 텍스처. (destroy 가 지운다, create_instance 로 갈라진 사본과 set_*_texture 로 준 것은 빌려 쓴다)
	owned_texture_list: RefCell<Vec<GlTexture>>,
	/// 비운 슬롯에 1x1 텍스처를 묶을지. (값으로 지은 것만, 옛 생성은 0.4.3 처럼 비운 채 묶는다)
	is_fallback_textured: Cell<bool>,
	/// 비운 슬롯에 묶는 1x1 흰 텍스처와 평평한 노멀. (스킨 모형 셰이더에 처음 적용할 때 짓는다, 피부 재질의 비운 추가 텍스처도 쓴다)
	fallback_textures: Cell<Option<(GlTexture, GlTexture)>>,
	/// 불투명도. (메시 꼴)
	opacity: Cell<f64>,
	/// 메시 꼴이 바탕색 텍스처와 꼭짓점 색의 알파를 읽지 않는지. (서술의 alpha_mode 가 OPAQUE)
	is_alpha_ignored: Cell<bool>,
	/// 메시 꼴의 불투명도에 더 곱하는 값. (서술의 alpha_mode 가 MASK 일 때의 바탕색 알파, 비치는 것으로 만들지 않고 문턱하고만 견준다)
	mask_opacity: Cell<f64>,
	/// 노멀 맵의 xy 배. (메시 꼴)
	normal_scale: Cell<f64>,
	/// 그림자 꿰뚫음 계수. (1 / 월드 거리, 0 이면 끔)
	shadow_extinction: Cell<f64>,
	/// 바탕색 텍스처가 선형으로 읽히는지. (서술로 지은 것, 메시 꼴이 감마 색 공간에서 풀지 가른다)
	is_base_color_texture_linear: Cell<bool>,
	/// 빛남 텍스처가 선형으로 읽히는지.
	is_emissive_texture_linear: Cell<bool>,
	/// 바탕색 텍스처가 sRGB 값을 그대로 담은 것인지. (GPU 가 풀지 않아 메시 꼴이 어느 색 공간에서나 푼다, mark_encoded_color_textures)
	is_base_color_texture_encoded: Cell<bool>,
	/// 빛남 텍스처가 sRGB 값을 그대로 담은 것인지.
	is_emissive_texture_encoded: Cell<bool>,
	/// 이 머티리얼이 지은 기본 슬롯 텍스처의 GPU 바이트 수. (밉맵 포함)
	texture_byte_count: usize,
	/// 기본 슬롯 그림 텍스처의 품질(이방성, 해상도 한계) 다시 걸기. (원본 #textureQualityTracker, create_instance 사본과 같이 쓴다)
	texture_quality_tracker: RefCell<Rc<TextureQualityTracker>>,
	/// 피부 값. (SkinMaterial 이 지은 것만, 원본은 SkinMaterial 이 이 재질을 상속해 덮어쓴다, 러스트는 드로어블의 재질 칸이 Rc<LitMaterial> 이라 이 재질이 값을 들고 원본이 덮어쓰는 함수마다 먼저 묻는다)
	skin_values: Option<Rc<SkinValues>>,
	/// 옛 겉모습으로 그릴 때의 재질 상태. (LegacyLitMaterial, 처음 그릴 때 짓는다, 사본은 따로 짓는다)
	legacy_state: OnceCell<LegacyLitState>,
	/// 옛 겉모습이 비운 슬롯에 묶는 1x1 검은 텍스처. (옛 생성으로 지은 것만, 묶지 않은 유닛을 읽던 값)
	legacy_black_texture: Cell<Option<GlTexture>>,
}

//==============================================================================
/// 값으로 짓는 Lit 머티리얼의 재질 값. (원본 생성자의 options)
///
/// # 예제
/// 노란 금속의 값
/// ```rust
/// use vanilla::LitMaterialOptions;
///
/// let options = LitMaterialOptions { name: String::from("brass"), base_color_factor: [0.9, 0.7, 0.3], metallic_factor: 1.0, roughness_factor: 0.35, ..LitMaterialOptions::default() };
/// assert_eq!(options.opacity, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct LitMaterialOptions {
	/// 이름. (알림 글에 쓴다)
	pub name: String,
	/// 바탕색. (선형 rgb, 기본 흰색)
	pub base_color_factor: [f64; 3],
	/// 불투명도. (0 ~ 1, 기본 1)
	pub opacity: f64,
	/// 메탈릭 배율. (기본 0, 텍스처를 주면 텍스처의 B 에 곱하니 1 로 준다)
	pub metallic_factor: f64,
	/// 러프니스 배율. (기본 1)
	pub roughness_factor: f64,
	/// 빛남. (선형 rgb, 기본 검정)
	pub emissive_factor: [f64; 3],
	/// 노멀 맵의 xy 배. (기본 1)
	pub normal_scale: f64,
	/// 그림자 꿰뚫음 계수. (1 / 월드 거리, 기본 0 이면 끔, LitMaterial::set_shadow_extinction)
	pub shadow_extinction: f64,
	/// 바탕색 텍스처. (렌더러의 create_texture 에 is_color_data 를 켜고 지은 것)
	pub base_color_texture: Option<GlTexture>,
	/// 노멀 맵.
	pub normal_texture: Option<GlTexture>,
	/// 메탈릭 러프니스 텍스처. (G 거칠기, B 금속)
	pub metallic_roughness_texture: Option<GlTexture>,
	/// 가림 텍스처. (R)
	pub occlusion_texture: Option<GlTexture>,
	/// 빛남 텍스처.
	pub emissive_texture: Option<GlTexture>,
	/// 면 버리기. (기본 Back)
	pub cull_mode: CullMode,
	/// 유니폼 조각. (유니폼, 상수, 함수)
	pub uniform_chunk: String,
	/// 표면 조각. (void applySurface(inout Surface surface) 를 정의한다)
	pub surface_chunk: String,
	/// 빛 조각. (void applyLight(Surface surface, inout Lighting lighting) 를 정의한다)
	pub light_chunk: String,
	/// 정점 조각. (void applyVertex(inout ToonVertex vertex) 를 정의한다)
	pub vertex_chunk: String,
}

impl Default for LitMaterialOptions {
	//==============================================================================
	/// 기본값. (흰색 무광 비금속, 원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		LitMaterialOptions {
			name: String::new(),
			base_color_factor: [1.0; 3],
			opacity: 1.0,
			metallic_factor: 0.0,
			roughness_factor: 1.0,
			emissive_factor: [0.0; 3],
			normal_scale: 1.0,
			shadow_extinction: 0.0,
			base_color_texture: None,
			normal_texture: None,
			metallic_roughness_texture: None,
			occlusion_texture: None,
			emissive_texture: None,
			cull_mode: CullMode::Back,
			uniform_chunk: String::new(),
			surface_chunk: String::new(),
			light_chunk: String::new(),
			vertex_chunk: String::new(),
		}
	}
}

//==============================================================================
/// 지은 텍스처와 그 값. (GPU 바이트 수, 밉 단계 수, 텍스처마다 준 이방성, 올릴 때 건 품질 값의 바뀜 차례 번호)
//==============================================================================
struct TextureCreation {
	texture: GlTexture,
	byte_count: usize,
	level_count: u32,
	requested_anisotropy: f64,
	quality_change_serial: Option<u64>,
}

impl LitMaterial {
	//==============================================================================
	/// 생성. (텍스처 없음, 흰색 팩터, 메탈릭 1, 러프니스 1)
	///
	/// # 인자
	/// - `shader_program`: 쓸 셰이더 템플릿. (렌더러의 get_shader_program 이 돌려주는 것)
	///
	/// # 돌려줌
	/// 팩터가 흰색, 메탈릭 1, 러프니스 1 이고 기본 슬롯 텍스처가 모두 None 인 머티리얼. (서브서피스 팩터 1, 알파 컷아웃 꺼짐)
	//==============================================================================
	pub fn new(shader_program: Rc<ShaderProgram>) -> LitMaterial {
		LitMaterial::create_with_reference(Some(shader_program))
	}

	//==============================================================================
	/// 생성. (new 와 같고 참조 셰이더 프로그램이 없어도 된다)
	//==============================================================================
	fn create_with_reference(shader_program: Option<Rc<ShaderProgram>>) -> LitMaterial {
		let material_base = MaterialBase::new(ToonMaterialChunks::default());
		material_base.initialize_defaults(CullMode::Off, true);
		LitMaterial::create(material_base, shader_program)
	}

	//==============================================================================
	/// 값으로 생성. (원본 new LitMaterial({ ...값 }), 메시 꼴 그리기의 재질)
	///
	/// # 인자
	/// - `options`: 재질 값. (주지 않은 칸은 LitMaterialOptions::default())
	///
	/// # 돌려줌
	/// 새 머티리얼. (참조 셰이더 프로그램은 없다, 텍스처는 넣은 쪽 것이라 destroy 가 지우지 않는다)
	///
	/// # 예제
	/// 금속 공 그리기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, GlContext, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer};
	///
	/// fn draw_metal_ball(gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 20, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.5, 0.0), "#ffffff", ToonPartOptions::default());
	/// 	let ball = renderer.create_mesh(gl, &builder.read_arrays()).expect("mesh");
	/// 	let metal = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.6, 0.3], metallic_factor: 1.0, roughness_factor: 0.25, ..LitMaterialOptions::default() });
	/// 	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	/// 	renderer.draw_mesh(gl, &ball, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&metal), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn new_with_options(options: LitMaterialOptions) -> LitMaterial {
		let material_base = MaterialBase::new(ToonMaterialChunks { name: options.name, uniform_chunk: options.uniform_chunk, surface_chunk: options.surface_chunk, light_chunk: options.light_chunk, vertex_chunk: options.vertex_chunk });
		material_base.initialize_defaults(options.cull_mode, true);
		let material = LitMaterial::create(material_base, None);
		material.is_fallback_textured.set(true);
		material.set_base_color_factor(options.base_color_factor);
		material.set_opacity(options.opacity);
		material.set_metallic_factor(options.metallic_factor);
		material.set_roughness_factor(options.roughness_factor);
		material.set_emissive_factor(options.emissive_factor);
		material.set_normal_scale(options.normal_scale);
		material.set_shadow_extinction(options.shadow_extinction);
		material.set_base_color_texture(options.base_color_texture);
		material.set_normal_texture(options.normal_texture);
		material.set_metallic_roughness_texture(options.metallic_roughness_texture);
		material.set_occlusion_texture(options.occlusion_texture);
		material.set_emissive_texture(options.emissive_texture);
		material
	}

	//==============================================================================
	/// 생성 본문. (팩터 1, 텍스처 없음)
	//==============================================================================
	fn create(material_base: MaterialBase, shader_program: Option<Rc<ShaderProgram>>) -> LitMaterial {
		LitMaterial {
			material_base,
			shader_program: shader_program.map(OnceCell::from).unwrap_or_default(),
			base_color_factor: Cell::new([1.0, 1.0, 1.0]),
			metallic_factor: Cell::new(1.0),
			roughness_factor: Cell::new(1.0),
			emissive_factor: Cell::new([0.0, 0.0, 0.0]),
			use_glossiness: Cell::new(false),
			use_alpha_cutout: Cell::new(false),
			base_color_texture: Cell::new(None),
			normal_texture: Cell::new(None),
			metallic_roughness_texture: Cell::new(None),
			glossiness_texture: Cell::new(None),
			occlusion_texture: Cell::new(None),
			emissive_texture: Cell::new(None),
			specular_texture: Cell::new(None),
			opacity_texture: Cell::new(None),
			extra_texture_bindings: RefCell::new(Vec::new()),
			subsurface_factor: Cell::new(1.0),
			owned_texture_list: RefCell::new(Vec::new()),
			is_fallback_textured: Cell::new(false),
			fallback_textures: Cell::new(None),
			opacity: Cell::new(1.0),
			is_alpha_ignored: Cell::new(false),
			mask_opacity: Cell::new(1.0),
			normal_scale: Cell::new(1.0),
			shadow_extinction: Cell::new(0.0),
			is_base_color_texture_linear: Cell::new(false),
			is_emissive_texture_linear: Cell::new(false),
			is_base_color_texture_encoded: Cell::new(false),
			is_emissive_texture_encoded: Cell::new(false),
			texture_byte_count: 0,
			texture_quality_tracker: RefCell::new(Rc::new(TextureQualityTracker::new())),
			skin_values: None,
			legacy_state: OnceCell::new(),
			legacy_black_texture: Cell::new(None),
		}
	}

	//==============================================================================
	/// 피부 값 붙이기. (SkinMaterial 이 지을 때 한 번, 원본의 상속 자리)
	//==============================================================================
	pub(crate) fn attach_skin_values(mut self, skin_values: Rc<SkinValues>) -> LitMaterial {
		self.skin_values = Some(skin_values);
		self
	}

	//==============================================================================
	/// 피부 값 꺼내기. (SkinMaterial 이 지은 것이 아니면 None, 원본 instanceof SkinMaterial 자리)
	//==============================================================================
	pub(crate) fn get_skin_values(&self) -> Option<&Rc<SkinValues>> {
		self.skin_values.as_ref()
	}


	//==============================================================================
	/// 기본 머티리얼 서술 생성. (흰색 무광 비금속)
	///
	/// # 돌려줌
	/// 베이스 흰색, 메탈릭 0, 러프니스 1, 이미시브 검정이고 이미지가 없는 서술.
	/// 면과 알파 칸은 opacity 1, alpha_mode None, alpha_cutoff 0.5, is_double_sided true 다. (glTF 2.0 의 뜻이고 메시 꼴 그리기만 읽는다)
	//==============================================================================
	pub fn create_default_description() -> MaterialDescription {
		MaterialDescription {
			base_color_factor: [1.0, 1.0, 1.0],
			metallic_factor: 0.0,
			roughness_factor: 1.0,
			emissive_factor: [0.0, 0.0, 0.0],
			base_color_image: None,
			normal_image: None,
			metallic_roughness_image: None,
			glossiness_image: None,
			occlusion_image: None,
			emissive_image: None,
			specular_image: None,
			opacity_image: None,
			opacity: 1.0,
			alpha_mode: None,
			alpha_cutoff: 0.5,
			is_double_sided: true,
		}
	}

	//==============================================================================
	/// 중립 머티리얼 서술로부터 생성. (이미지 바이트 → GL 텍스처, 못 풀면 오류)
	/// - 중간에 실패하면 그때까지 지은 텍스처를 지우고 오류를 돌려준다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	/// - `shader_program`: 쓸 셰이더 템플릿. (렌더러의 get_shader_program 이 돌려주는 것)
	/// - `description`: 팩터와 이미지를 담은 서술. (빈 이미지 슬롯은 1x1 대체색 텍스처)
	///
	/// # 돌려줌
	/// 기본 슬롯 8 개에 모두 텍스처를 지은 머티리얼. (glossiness_image 가 있으면 글로시니스 경로, opacity_image 가 있으면 알파 컷아웃)
	/// 이미지를 못 풀거나 텍스처를 못 만들면 Err(오류 글).
	//==============================================================================
	pub fn create_from_description(gl: &GlContext, shader_program: Rc<ShaderProgram>, description: &MaterialDescription) -> Result<LitMaterial, String> {
		LitMaterial::create_from_description_with_reference(gl, Some(shader_program), description)
	}

	//==============================================================================
	/// 중립 머티리얼 서술로부터 렌더러 없이 생성. (원본 createFromDescription 에 셰이더 프로그램 자리로 null 을 준 것)
	/// - create_from_description 과 값, 텍스처가 같고 참조 셰이더 프로그램만 없다. 메시 꼴 그리기와 SkinnedModelRenderer 는 참조 셰이더를 읽지 않아 그대로 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	/// - `description`: 팩터와 이미지를 담은 서술. (빈 이미지 슬롯은 1x1 대체색 텍스처)
	///
	/// # 돌려줌
	/// 기본 슬롯 8 개에 모두 텍스처를 지은 머티리얼. (apply 와 get_shader_program 은 패닉한다, apply_with_program 을 쓴다)
	/// 이미지를 못 풀거나 텍스처를 못 만들면 Err(오류 글).
	///
	/// # 예제
	/// 서술로 재질을 지어 공통 길로 그릴 모형에 입히기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{LitMaterial, SkinnedModel};
	///
	/// fn paint_model(gl: &vanilla::GlContext, skinned_model: &mut SkinnedModel) -> Result<(), String> {
	/// 	let mut description = LitMaterial::create_default_description();
	/// 	description.base_color_factor = [1.0, 0.8, 0.6];
	/// 	description.roughness_factor = 0.7;
	/// 	let material = LitMaterial::create_from_description_without_renderer(gl, &description)?;
	/// 	skinned_model.set_material(0, Rc::new(material))
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_description_without_renderer(gl: &GlContext, description: &MaterialDescription) -> Result<LitMaterial, String> {
		LitMaterial::create_from_description_with_reference(gl, None, description)
	}

	//==============================================================================
	/// 중립 머티리얼 서술로부터 생성 본문. (참조 셰이더 프로그램은 없어도 된다)
	//==============================================================================
	pub(crate) fn create_from_description_with_reference(gl: &GlContext, shader_program: Option<Rc<ShaderProgram>>, description: &MaterialDescription) -> Result<LitMaterial, String> {
		let mut material = LitMaterial::create_with_reference(shader_program);
		material.base_color_factor.set(description.base_color_factor);
		material.metallic_factor.set(description.metallic_factor);
		material.roughness_factor.set(description.roughness_factor);
		material.emissive_factor.set(description.emissive_factor);
		material.use_glossiness.set(description.glossiness_image.is_some());
		material.use_alpha_cutout.set(description.opacity_image.is_some());
		if let Err(error) = material.create_description_textures(gl, description) {
			material.destroy(gl);
			return Err(error);
		}
		material.enable_image_keywords(description);
		material.apply_surface_description(description);
		Ok(material)
	}

	//==============================================================================
	/// 서술의 면과 알파 칸 걸기. (원본 #applySurfaceDescription, is_double_sided, alpha_mode, alpha_cutoff, opacity, glTF 2.0 의 뜻)
	/// - 알파 꼴마다의 뜻은 정적 GLB 읽기와 나눠 쓰는 resolve_surface_description 의 머리말에 있다.
	/// - 모두 메시 꼴만 읽는 값이다. 스킨 모형 렌더러는 깊이 쓰기 끔과 그리기 차례도 읽으므로 그 둘은 걸지 않는다. (옛 화면 그대로)
	//==============================================================================
	fn apply_surface_description(&self, description: &MaterialDescription) {
		let surface = resolve_surface_description(SurfaceDescription { is_double_sided: description.is_double_sided, alpha_mode: description.alpha_mode.as_deref(), alpha_cutoff: description.alpha_cutoff, opacity: description.opacity });
		self.material_base.set_cull_mode(surface.cull_mode);
		self.is_alpha_ignored.set(surface.is_alpha_ignored);
		self.mask_opacity.set(surface.mask_opacity);
		self.material_base.set_alpha_cutoff(surface.alpha_cutoff);
		self.set_opacity(surface.opacity);
		if surface.is_blended {
			self.material_base.set_blend_mode(Some(ToonBlendMode::Alpha));
		}
	}

	//==============================================================================
	/// 그림을 준 기본 슬롯의 재질 키워드 켜기. (원본 #enableImageKeywords, 주지 않은 슬롯은 1x1 단색이라 메시 꼴 셰이더가 읽지 않게 끈 채 둔다)
	//==============================================================================
	fn enable_image_keywords(&self, description: &MaterialDescription) {
		let image_keyword_list = [
			("baseTexture", &description.base_color_image),
			("normalMap", &description.normal_image),
			("metallicRoughnessTexture", &description.metallic_roughness_image),
			("glossinessTexture", &description.glossiness_image),
			("occlusionTexture", &description.occlusion_image),
			("emissiveTexture", &description.emissive_image),
			("specularTexture", &description.specular_image),
			("opacityTexture", &description.opacity_image),
		];
		for (keyword, image_description) in image_keyword_list {
			if image_description.as_ref().is_some_and(|image_description| image_description.source.is_some() || !image_description.bytes.is_empty()) {
				self.material_base.enable_keyword(keyword);
			}
		}
		self.is_base_color_texture_linear.set(true);
		self.is_emissive_texture_linear.set(true);
	}

	//==============================================================================
	/// 색 텍스처가 sRGB 값을 그대로 담은 것이라고 표시하기. (원본 markEncodedColorTextures, SkinnedModel 이 모형 파일의 그림으로 지은 재질에 부른다)
	/// - 스킨 모형 렌더러는 값 그대로 읽으니 화면이 그대로다. 메시 꼴 셰이더는 감마 색 공간에서는 원래 있는 풀기로, 선형 색 공간에서는 encodedColorTexture 갈래로 푼다.
	//==============================================================================
	pub(crate) fn mark_encoded_color_textures(&self, is_base_color_encoded: bool, is_emissive_encoded: bool) {
		self.is_base_color_texture_encoded.set(is_base_color_encoded);
		self.is_emissive_texture_encoded.set(is_emissive_encoded);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 서술의 이미지 여덟 칸을 기본 슬롯 텍스처로 짓는다.
	///
	/// # 돌려줌
	/// 하나라도 못 지으면 그 오류. (그때까지 지은 텍스처는 슬롯에 남아 있다, 부른 쪽이 destroy 로 지운다)
	//==============================================================================
	fn create_description_textures(&mut self, gl: &GlContext, description: &MaterialDescription) -> Result<(), String> {
		let base_color_texture = self.create_owned_texture(gl, description.base_color_image.as_ref(), [255, 255, 255, 255])?;
		self.base_color_texture.set(Some(base_color_texture));
		let normal_texture = self.create_owned_texture(gl, description.normal_image.as_ref(), [128, 128, 255, 255])?;
		self.normal_texture.set(Some(normal_texture));
		let metallic_roughness_texture = self.create_owned_texture(gl, description.metallic_roughness_image.as_ref(), [255, 255, 255, 255])?;
		self.metallic_roughness_texture.set(Some(metallic_roughness_texture));
		let glossiness_texture = self.create_owned_texture(gl, description.glossiness_image.as_ref(), [255, 255, 255, 255])?;
		self.glossiness_texture.set(Some(glossiness_texture));
		let occlusion_texture = self.create_owned_texture(gl, description.occlusion_image.as_ref(), [255, 255, 255, 255])?;
		self.occlusion_texture.set(Some(occlusion_texture));
		let emissive_texture = self.create_owned_texture(gl, description.emissive_image.as_ref(), [255, 255, 255, 255])?;
		self.emissive_texture.set(Some(emissive_texture));
		let specular_texture = self.create_owned_texture(gl, description.specular_image.as_ref(), [255, 255, 255, 255])?;
		self.specular_texture.set(Some(specular_texture));
		let opacity_texture = self.create_owned_texture(gl, description.opacity_image.as_ref(), [255, 255, 255, 255])?;
		self.opacity_texture.set(Some(opacity_texture));
		Ok(())
	}

	//==============================================================================
	/// 텍스처 생성. (이미지 서술 → GL 텍스처, 없으면 1x1 단색 대체)
	/// - is_color_data: sRGB 로 저장된 색 텍스처, 하드웨어 디코드(SRGB8_ALPHA8)로 선형 공간 샘플링.
	/// - anisotropy: 이방성 필터 단계. (확장 미지원 시 무시)
	/// - 품질 항목 TextureAnisotropy(텍스처마다, 끔, 강제)와 TextureMipmapLimit(TEXTURE_BASE_LEVEL)를 올릴 때의 값으로 건다. 돌려준 텍스처는 부른 쪽 것이라 뒤에 품질이 바뀌어도 다시 걸지 않는다.
	///   (기본 슬롯 텍스처는 머티리얼이 들고 있어 apply 에서 다시 건다)
	/// - 바이트가 KTX2(GPU 압축 텍스처)면 풀지 않고 압축 꼴 그대로 올린다. (밉맵은 파일에 든 단계만, is_color_data 면 sRGB 압축 형식, 곧은 알파만)
	///   압축 꼴은 뒤집을 수 없어, flip_y 는 아래 줄부터 든 파일(KTXorientation ru)에만 켤 수 있다. 노멀 맵은 BC5(빨강과 초록)도 된다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `image_description`: 올릴 이미지. (None 이거나 bytes 가 비고 source 도 없으면 대체색)
	/// - `fallback_color`: 대체색. (RGBA 바이트, 1x1 텍스처로 짓는다)
	///
	/// # 돌려줌
	/// 새 GL 텍스처. (이미지면 밉맵, LINEAR_MIPMAP_LINEAR, 반복 감기) 이미지를 못 풀거나, 픽셀이 width x height x 4 바이트보다 적거나, 텍스처를 못 만들면 Err(오류 글).
	///
	/// # 예제
	/// 바이트가 있으면 sRGB 색 텍스처로, 없으면 흰색 1x1 로 짓기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{ImageDescriptionOptions, LitMaterial};
	///
	/// fn create_albedo_texture(gl: &vanilla::GlContext, bytes: Option<Vec<u8>>) -> Result<GlTexture, String> {
	/// 	let options = ImageDescriptionOptions { is_color_data: true, anisotropy: 8.0, ..ImageDescriptionOptions::default() };
	/// 	let image_description = bytes.map(|bytes| LitMaterial::create_image_description(bytes, None, Some(options)));
	/// 	LitMaterial::create_texture(gl, image_description.as_ref(), [255, 255, 255, 255])
	/// }
	/// ```
	//==============================================================================
	pub fn create_texture(gl: &GlContext, image_description: Option<&ImageDescription>, fallback_color: [u8; 4]) -> Result<GlTexture, String> {
		let texture_creation = LitMaterial::create_texture_with_byte_count(gl, image_description, fallback_color)?;
		Ok(texture_creation.texture)
	}

	//==============================================================================
	/// 기본 슬롯 텍스처 생성. (create_texture 와 같고, 지은 GPU 바이트를 이 머티리얼의 텍스처 바이트 수에 더한다)
	//==============================================================================
	fn create_owned_texture(&mut self, gl: &GlContext, image_description: Option<&ImageDescription>, fallback_color: [u8; 4]) -> Result<GlTexture, String> {
		let texture_creation = LitMaterial::create_texture_with_byte_count(gl, image_description, fallback_color)?;
		self.texture_byte_count += texture_creation.byte_count;
		self.owned_texture_list.borrow_mut().push(texture_creation.texture);
		if texture_creation.level_count > 1 {
			self.texture_quality_tracker.borrow().add(texture_creation.texture, texture_creation.requested_anisotropy, texture_creation.level_count, texture_creation.quality_change_serial);
		}
		Ok(texture_creation.texture)
	}

	//==============================================================================
	/// 텍스처 생성 본문. (GL 텍스처와 GPU 바이트 수, 단색은 1x1 4 바이트, 그림은 밉맵까지)
	//==============================================================================
	fn create_texture_with_byte_count(gl: &GlContext, image_description: Option<&ImageDescription>, fallback_color: [u8; 4]) -> Result<TextureCreation, String> {
		let has_bytes = image_description.map(|description| !description.bytes.is_empty()).unwrap_or(false);
		let has_source = image_description.map(|description| description.source.is_some()).unwrap_or(false);
		let image_description = match image_description {
			Some(image_description) if has_bytes || has_source => {
				image_description
			}
			_ => {
				return unsafe {
					let texture = crate::core::glstatecache::create_texture(gl)?;
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
					gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&fallback_color)));
					Ok(TextureCreation { texture, byte_count: 4, level_count: 1, requested_anisotropy: 0.0, quality_change_serial: None })
				};
			}
		};

		if !has_source && CompressedTexture::is_compressed_texture_bytes(&image_description.bytes) {
			return LitMaterial::create_compressed_texture_with_byte_count(gl, image_description);
		}

		// 픽셀 준비. (원본 createImageBitmap, flip_y 면 위아래를 뒤집는다)
		let (width, height, mut pixels) = match &image_description.source {
			Some(image_source) => {
				(image_source.width, image_source.height, image_source.pixels.clone())
			}
			None => {
				decode_image_bytes(&image_description.bytes)?
			}
		};
		if pixels.len() < (width as usize) * (height as usize) * 4 {
			return Err(format!("LitMaterial: image pixel count mismatch ({}x{})", width, height));
		}
		if image_description.flip_y {
			flip_pixel_rows(&mut pixels, width as usize, height as usize);
		}
		let internal_format = if image_description.is_color_data {
			glow::SRGB8_ALPHA8
		}
		else {
			glow::RGBA8
		};
		unsafe {
			let texture = crate::core::glstatecache::create_texture(gl)?;
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
			gl.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, width as i32, height as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&pixels)));
			gl.generate_mipmap(glow::TEXTURE_2D);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
			let requested_anisotropy = if image_description.anisotropy > 0.0 { image_description.anisotropy } else { 0.0 };
			let level_count = read_texture_level_count(width, height);
			let texture_quality = read_texture_quality();
			apply_bound_texture_quality(gl, requested_anisotropy, level_count, texture_quality.anisotropy_quality, texture_quality.mipmap_limit, false);
			Ok(TextureCreation { texture, byte_count: compute_mipmap_byte_count(width, height), level_count, requested_anisotropy, quality_change_serial: texture_quality.change_serial })
		}
	}

	//==============================================================================
	/// KTX2 바이트의 텍스처 생성. (압축 꼴 그대로, GPU 바이트 수는 압축된 크기)
	//==============================================================================
	fn create_compressed_texture_with_byte_count(gl: &GlContext, image_description: &ImageDescription) -> Result<TextureCreation, String> {
		let compressed_texture = CompressedTexture::create_from_bytes(&image_description.bytes)?;
		compressed_texture.check_surface_alpha()?;
		if image_description.flip_y && !compressed_texture.is_bottom_up() {
			return Err(String::from("LitMaterial: 압축 텍스처는 뒤집을 수 없다 (flip_y 를 쓰려면 ktx create --convert-texcoord-origin bottom-left 로 아래 줄부터 든 파일을 만든다)"));
		}
		let level_count = compressed_texture.get_level_count() as u32;
		let requested_anisotropy = if image_description.anisotropy > 0.0 { image_description.anisotropy } else { 0.0 };
		let texture_quality = read_texture_quality();
		unsafe {
			let texture = crate::core::glstatecache::create_texture(gl)?;
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			if let Err(error_message) = compressed_texture.upload_to_bound_texture(gl, image_description.is_color_data) {
				crate::core::glstatecache::delete_texture(gl, texture);
				return Err(error_message);
			}
			let minify_filter = if level_count > 1 { glow::LINEAR_MIPMAP_LINEAR } else { glow::LINEAR };
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, minify_filter as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
			if level_count > 1 {
				apply_bound_texture_quality(gl, requested_anisotropy, level_count, texture_quality.anisotropy_quality, texture_quality.mipmap_limit, false);
			}
			Ok(TextureCreation { texture, byte_count: compressed_texture.get_byte_count(), level_count, requested_anisotropy, quality_change_serial: texture_quality.change_serial })
		}
	}

	//==============================================================================
	/// 바이트로 이미지 서술 생성. (원본 loadImageDescription 의 fetch 뒤 부분, 웹은 BlobAsset 바이트를 넘긴다)
	///
	/// # 인자
	/// - `bytes`: 이미지 파일 내용. (png, jpeg, webp, gif, bmp, ico, KTX2)
	/// - `mime_type`: 형. (응답의 content-type 같은 것, 해석에는 쓰지 않는다, 모르면 None)
	/// - `options`: 뒤집기, 색 데이터, 이방성 옵션. (None 이면 모두 끄고 0)
	///
	/// # 돌려줌
	/// source 가 없는 이미지 서술. (여기서는 풀지 않고 create_texture 가 푼다)
	//==============================================================================
	pub fn create_image_description(bytes: Vec<u8>, mime_type: Option<String>, options: Option<ImageDescriptionOptions>) -> ImageDescription {
		let resolved_options = options.unwrap_or_default();
		ImageDescription {
			bytes: Rc::new(bytes),
			mime_type,
			source: None,
			flip_y: resolved_options.flip_y,
			is_color_data: resolved_options.is_color_data,
			anisotropy: resolved_options.anisotropy,
		}
	}

	//==============================================================================
	/// 애셋 경로(웹은 URL)로부터 이미지 서술 받기 부탁. (원본 정적 loadImageDescription, 다 받으면 손잡이의 get_image_description 이 만든다)
	///
	/// # 인자
	/// - `engine`: 애셋을 받을 엔진.
	/// - `url`: 애셋 경로. (데스크탑은 애셋 폴더 후보 기준, 웹은 asset_base_url 기준 주소, data: 주소도 된다)
	/// - `options`: 서술 옵션. (None 이면 모두 끄고 0)
	///
	/// # 돌려줌
	/// 받기 손잡이. (데스크탑은 그 자리에서 읽어 이미 끝나 있고, 웹은 fetch 가 끝나야 끝난다, get_image_description 이나 await 로 서술을 받는다)
	///
	/// # 예제
	/// 씬의 load 에서 부탁하고 다 받은 뒤 initialize 에서 서술 꺼내기
	/// ```rust,no_run
	/// use vanilla::{Engine, ImageDescriptionLoadHandle, ImageDescriptionOptions, LitMaterial, Scene, SceneBase};
	///
	/// struct TextureScene {
	/// 	scene_base: SceneBase,
	/// 	load_handle: Option<ImageDescriptionLoadHandle>,
	/// }
	///
	/// impl Scene for TextureScene {
	/// 	fn get_scene_base(&self) -> &SceneBase {
	/// 		&self.scene_base
	/// 	}
	///
	/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
	/// 		&mut self.scene_base
	/// 	}
	///
	/// 	fn load(&mut self, engine: &Engine) {
	/// 		let options = ImageDescriptionOptions { is_color_data: true, ..ImageDescriptionOptions::default() };
	/// 		let load_handle = LitMaterial::load_image_description(engine, "examples/assets/atlas/icons.png", Some(options));
	/// 		self.scene_base.track_load_handle(load_handle.get_load_handle());
	/// 		self.load_handle = Some(load_handle);
	/// 	}
	///
	/// 	fn initialize(&mut self, _engine: &Engine) {
	/// 		if let Some(Some(Ok(image_description))) = self.load_handle.as_ref().map(|load_handle| load_handle.get_image_description()) {
	/// 			assert!(!image_description.bytes.is_empty());
	/// 		}
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn load_image_description(engine: &Engine, url: &str, options: Option<ImageDescriptionOptions>) -> ImageDescriptionLoadHandle {
		ImageDescriptionLoadHandle {
			load_handle: engine.request_asset_bytes(url),
			options,
		}
	}

	//==============================================================================
	/// 받은 이미지의 mime_type. (원본 response.headers.get("content-type"), 웹은 응답 머리, 데스크탑은 응답이 없어 내용으로 고른 형)
	//==============================================================================
	fn read_response_mime_type(load_handle: &AssetLoadHandle, bytes: &[u8]) -> Option<String> {
		if let Some(content_type) = load_handle.get_content_type() {
			return Some(content_type);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			crate::core::image::sniff_image_mime_type(bytes).map(String::from)
		}
		#[cfg(target_arch = "wasm32")]
		{
			let _ = bytes;
			None
		}
	}

	//==============================================================================
	/// 추가 텍스처 설정. (셰이더 템플릿 고유 슬롯, 기본 슬롯 밖의 유니폼 이름 / 텍스처 유닛)
	/// - 유닛 1 은 섀도우 맵 전용, 0 / 2~8 은 기본 슬롯이므로 9 이상을 사용한다. 같은 이름은 자리를 지키고 값만 바꾼다.
	///
	/// # 인자
	/// - `uniform_name`: 셰이더의 샘플러 유니폼 이름.
	/// - `texture_unit`: 텍스처 유닛. (9 이상)
	/// - `texture`: 묶을 텍스처. (None 이면 그 유닛을 비워 묶는다, 지우는 것은 건 쪽이 한다)
	///
	/// # 예제
	/// 피부 셰이더의 높이 디테일 슬롯에 회색 1x1 텍스처 걸기
	/// ```rust,no_run
	/// use vanilla::{LitMaterial, SKIN_TEXTURE_UNIT_DETAILHEIGHT};
	///
	/// fn attach_detail_height(gl: &vanilla::GlContext, material: &LitMaterial) -> Result<(), String> {
	/// 	let detail_height_texture = LitMaterial::create_texture(gl, None, [128, 128, 128, 255])?;
	/// 	material.set_texture("detailHeightTexture", SKIN_TEXTURE_UNIT_DETAILHEIGHT, Some(detail_height_texture));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_texture(&self, uniform_name: &str, texture_unit: u32, texture: Option<GlTexture>) {
		let mut is_found = false;
		let mut extra_texture_bindings = self.extra_texture_bindings.borrow_mut();
		for binding in extra_texture_bindings.iter_mut() {
			if binding.0 == uniform_name {
				binding.1 = texture_unit;
				binding.2 = texture;
				is_found = true;
			}
		}
		if !is_found {
			extra_texture_bindings.push((uniform_name.to_string(), texture_unit, texture));
		}
		drop(extra_texture_bindings);
		if let Some(skin_values) = &self.skin_values {
			skin_values.set_texture(self, uniform_name, texture);
		}
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 적용. (참조 셰이더에 유니폼 설정 + 텍스처 유닛 바인드)
	/// - 유니폼은 지금 쓰는 프로그램에 걸리므로 참조 셰이더를 먼저 use_program 해 둔다. 끝나면 TEXTURE0 이 활성이다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn apply(&self, gl: &GlContext) {
		self.apply_with_program(gl, self.get_shader_program());
	}

	//==============================================================================
	/// 주어진 셰이더에 적용. (apply 와 같고 유니폼과 텍스처 유닛을 주어진 셰이더에 넣는다, 원본 apply(shaderProgram))
	/// - 렌더러가 같은 원본으로 지은 그림자 거르기 변형을 쓸 때 쓴다. (SkinnedModelRenderer::get_active_shader_program) 그 셰이더를 먼저 use_program 해 둔다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 유니폼을 넣을 셰이더 프로그램. (use 한 것)
	///
	/// # 예제
	/// 렌더러가 지금 쓰는 본 패스 프로그램에 머티리얼 넣기
	/// ```rust,no_run
	/// use vanilla::{LitMaterial, SkinnedModelRenderer};
	///
	/// fn apply_material(gl: &vanilla::GlContext, renderer: &SkinnedModelRenderer, material: &LitMaterial) {
	/// 	let shader_program = renderer.get_active_shader_program(gl);
	/// 	shader_program.use_program(gl);
	/// 	material.apply_with_program(gl, &shader_program);
	/// }
	/// ```
	//==============================================================================
	pub fn apply_with_program(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		self.texture_quality_tracker.borrow().apply_if_changed(gl);
		let base_color_factor_location = shader_program.get_uniform_location(gl, "baseColorFactor");
		let metallic_factor_location = shader_program.get_uniform_location(gl, "metallicFactor");
		let roughness_factor_location = shader_program.get_uniform_location(gl, "roughnessFactor");
		let emissive_factor_location = shader_program.get_uniform_location(gl, "emissiveFactor");
		let use_glossiness_location = shader_program.get_uniform_location(gl, "useGlossiness");
		let use_alpha_cutout_location = shader_program.get_uniform_location(gl, "useAlphaCutout");
		let is_normal_map_two_channel_location = shader_program.get_uniform_location(gl, "isNormalMapTwoChannel");
		let subsurface_factor_location = shader_program.get_uniform_location(gl, "subsurfaceFactor");
		let base_color_factor = self.base_color_factor.get();
		let emissive_factor = self.emissive_factor.get();
		unsafe {
			gl.uniform_3_f64(base_color_factor_location.as_ref(), base_color_factor[0], base_color_factor[1], base_color_factor[2]);
			gl.uniform_1_f64(metallic_factor_location.as_ref(), self.metallic_factor.get());
			gl.uniform_1_f64(roughness_factor_location.as_ref(), self.roughness_factor.get());
			gl.uniform_3_f64(emissive_factor_location.as_ref(), emissive_factor[0], emissive_factor[1], emissive_factor[2]);
			gl.uniform_1_i32(use_glossiness_location.as_ref(), i32::from(self.use_glossiness.get()));
			gl.uniform_1_i32(use_alpha_cutout_location.as_ref(), i32::from(self.use_alpha_cutout.get()));
			gl.uniform_1_i32(is_normal_map_two_channel_location.as_ref(), i32::from(is_two_channel_texture(self.normal_texture.get())));
			gl.uniform_1_f64(subsurface_factor_location.as_ref(), self.subsurface_factor.get());
		}

		let texture_bindings = self.get_texture_bindings();
		// 비운 자리의 텍스처는 묶기 앞에 짓는다. (묶는 도중에 지으면 앞 유닛에 묶은 것이 풀려 처음 그리는 화면이 틀린다)
		if self.is_fallback_textured.get() && texture_bindings.iter().any(|(_, _, texture)| texture.is_none()) {
			self.read_fallback_texture(gl, false);
		}
		for (uniform_name, texture_unit, texture) in texture_bindings.iter() {
			let uniform_location = shader_program.get_uniform_location(gl, uniform_name);
			let texture = match texture {
				None if self.is_fallback_textured.get() => {
					self.read_fallback_texture(gl, uniform_name == "normalTexture")
				}
				_ => {
					*texture
				}
			};
			unsafe {
				gl.uniform_1_i32(uniform_location.as_ref(), *texture_unit as i32);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + *texture_unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, texture);
			}
		}
		if let Some(skin_values) = &self.skin_values {
			skin_values.bind_missing_textures(gl, shader_program, self);
		}
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 참조 셰이더 프로그램 반환. (머티리얼 템플릿의 셰이더)
	///
	/// # 돌려줌
	/// 참조 셰이더 프로그램. (렌더러와 나눠 든 것)
	///
	/// # Panics
	/// new_with_options 나 create_from_description_without_renderer 로 지은 머티리얼, 렌더러 없이 읽은 모델(SkinnedModel::get_shader_program 이 None)의 머티리얼이면 패닉한다. (참조 셰이더가 없다, 원본은 null)
	//==============================================================================
	pub fn get_shader_program(&self) -> &Rc<ShaderProgram> {
		self.shader_program.get().expect("LitMaterial: 값으로 지었거나 렌더러 없이 지은 머티리얼에는 참조 셰이더 프로그램이 없다 (apply_with_program 이나 메시 꼴 그리기로 쓴다)")
	}

	//==============================================================================
	/// 참조 셰이더 프로그램 붙이기. (없을 때만, 렌더러 없이 읽은 자산을 렌더러가 찾아 쓸 때 SkinnedModelAsset 이 부른다, 원본 adoptShaderProgram)
	//==============================================================================
	pub(crate) fn adopt_shader_program(&self, shader_program: &Rc<ShaderProgram>) {
		let _ = self.shader_program.set(shader_program.clone());
	}

	//==============================================================================
	/// 텍스처를 주지 않은 슬롯의 1x1 텍스처 꺼내기. (원본 readFallbackTexture, 처음 한 번 짓고 destroy 가 지운다, 못 지으면 None)
	/// - 재질을 거는 중에 부르니, 지을 때 고른 유닛에 묶여 있던 텍스처를 되돌린다.
	//==============================================================================
	pub(crate) fn read_fallback_texture(&self, gl: &GlContext, is_normal: bool) -> Option<GlTexture> {
		if self.fallback_textures.get().is_none() {
			let previous_texture = unsafe { crate::core::glstatecache::read_texture_binding_2d(gl, || gl.get_parameter_texture(glow::TEXTURE_BINDING_2D)) };
			let white_texture = LitMaterial::create_texture(gl, None, [255, 255, 255, 255]);
			let normal_texture = LitMaterial::create_texture(gl, None, [128, 128, 255, 255]);
			unsafe {
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			}
			self.fallback_textures.set(Some((white_texture.ok()?, normal_texture.ok()?)));
		}
		self.fallback_textures.get().map(|(white_texture, normal_texture)| if is_normal { normal_texture } else { white_texture })
	}

	//==============================================================================
	/// 옛 겉모습으로 그릴 때의 재질 상태의 칸. (legacylitmaterial.rs 가 짓고 읽는다)
	//==============================================================================
	pub(crate) fn get_legacy_state(&self) -> &OnceCell<LegacyLitState> {
		&self.legacy_state
	}

	//==============================================================================
	/// 노멀 맵 텍스처. (없으면 None)
	//==============================================================================
	pub(crate) fn get_normal_texture(&self) -> Option<GlTexture> {
		self.normal_texture.get()
	}

	//==============================================================================
	/// 옛 겉모습이 비운 슬롯에 묶을 1x1 텍스처 짓기. (비운 슬롯이 있을 때 한 번, 값으로 지은 것은 흰 것과 평평한 노멀, 옛 생성은 검정)
	//==============================================================================
	pub(crate) fn prepare_legacy_fallback_textures(&self, gl: &GlContext) {
		let slot_list = [&self.base_color_texture, &self.normal_texture, &self.metallic_roughness_texture, &self.glossiness_texture, &self.occlusion_texture, &self.emissive_texture, &self.specular_texture, &self.opacity_texture];
		if slot_list.iter().all(|slot| slot.get().is_some()) {
			return;
		}
		if self.is_fallback_textured.get() {
			self.read_fallback_texture(gl, false);
		}
		else if self.legacy_black_texture.get().is_none() {
			self.legacy_black_texture.set(LitMaterial::create_texture(gl, None, [0, 0, 0, 255]).ok());
		}
	}

	//==============================================================================
	/// 옛 겉모습이 묶을 텍스처 목록. (셰이더의 샘플러 이름과 텍스처, 늘 여덟과 set_texture 로 넣은 것, 같은 이름은 뒤 것, 비운 슬롯은 prepare_legacy_fallback_textures 가 지은 것)
	//==============================================================================
	pub(crate) fn read_legacy_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		let (white_texture, normal_texture) = if self.is_fallback_textured.get() { self.fallback_textures.get().map_or((None, None), |(white_texture, normal_texture)| (Some(white_texture), Some(normal_texture))) } else { (self.legacy_black_texture.get(), self.legacy_black_texture.get()) };
		let mut texture_list: Vec<(Cow<'static, str>, Option<GlTexture>)> = vec![
			(Cow::Borrowed("baseColorTexture"), self.base_color_texture.get().or(white_texture)),
			(Cow::Borrowed("normalMapTexture"), self.normal_texture.get().or(normal_texture)),
			(Cow::Borrowed("metallicRoughnessTexture"), self.metallic_roughness_texture.get().or(white_texture)),
			(Cow::Borrowed("glossinessTexture"), self.glossiness_texture.get().or(white_texture)),
			(Cow::Borrowed("occlusionTexture"), self.occlusion_texture.get().or(white_texture)),
			(Cow::Borrowed("emissiveTexture"), self.emissive_texture.get().or(white_texture)),
			(Cow::Borrowed("specularTexture"), self.specular_texture.get().or(white_texture)),
			(Cow::Borrowed("opacityTexture"), self.opacity_texture.get().or(white_texture)),
		];
		for (uniform_name, _, texture) in self.extra_texture_bindings.borrow().iter() {
			let is_normal = uniform_name == "normalTexture";
			let sampler_name = if is_normal { "normalMapTexture" } else { uniform_name.as_str() };
			let texture = texture.or(if is_normal { normal_texture } else { white_texture });
			match texture_list.iter_mut().find(|(listed_name, _)| listed_name == sampler_name) {
				Some(listed) => {
					listed.1 = texture;
				}
				None => {
					texture_list.push((Cow::Owned(String::from(sampler_name)), texture));
				}
			}
		}
		texture_list
	}

	//==============================================================================
	/// 베이스 컬러 팩터 반환.
	///
	/// # 돌려줌
	/// 베이스 컬러 배율. (선형 rgb)
	//==============================================================================
	pub fn get_base_color_factor(&self) -> [f64; 3] {
		self.base_color_factor.get()
	}

	//==============================================================================
	/// 베이스 컬러 팩터 설정. (선형 rgb 배율, 나눠 쓰는 머티리얼이면 그것을 쓰는 모든 모델이 바뀐다)
	///
	/// # 인자
	/// - `base_color_factor`: 베이스 컬러 배율. (선형 rgb)
	///
	/// # 예제
	/// 머티리얼 사본만 붉게 물들이기
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::{LitMaterial, ShaderProgram};
	///
	/// fn tint_instance(shared_material: &Rc<LitMaterial>) -> LitMaterial {
	/// 	let instance_material = shared_material.create_instance();
	/// 	instance_material.set_base_color_factor([1.0, 0.4, 0.4]);
	/// 	instance_material
	/// }
	///
	/// fn check(shader_program: Rc<ShaderProgram>) {
	/// 	let shared_material = Rc::new(LitMaterial::new(shader_program));
	/// 	let instance_material = tint_instance(&shared_material);
	/// 	assert_eq!(shared_material.get_base_color_factor(), [1.0, 1.0, 1.0]);
	/// 	assert_eq!(instance_material.get_base_color_factor(), [1.0, 0.4, 0.4]);
	/// }
	/// let _ = check;
	/// ```
	//==============================================================================
	pub fn set_base_color_factor(&self, base_color_factor: [f64; 3]) {
		self.base_color_factor.set(base_color_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 메탈릭 팩터 설정. (0 비금속 ~ 1 금속, metallicRoughnessTexture 의 B 에 곱한다)
	///
	/// # 인자
	/// - `metallic_factor`: 메탈릭 배율.
	//==============================================================================
	pub fn set_metallic_factor(&self, metallic_factor: f64) {
		self.metallic_factor.set(metallic_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 러프니스 팩터 설정. (0 매끈함 ~ 1 거침, metallicRoughnessTexture 의 G 에 곱한다, 셰이더가 0.045 아래로 내리지 않는다)
	///
	/// # 인자
	/// - `roughness_factor`: 러프니스 배율.
	//==============================================================================
	pub fn set_roughness_factor(&self, roughness_factor: f64) {
		self.roughness_factor.set(roughness_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 이미시브 팩터 설정. (선형 rgb 배율, emissiveTexture 에 곱한다, HDR 이면 1 을 넘어도 된다)
	///
	/// # 인자
	/// - `emissive_factor`: 이미시브 배율. (선형 rgb)
	//==============================================================================
	pub fn set_emissive_factor(&self, emissive_factor: [f64; 3]) {
		self.emissive_factor.set(emissive_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 불투명도 설정. (0 ~ 1, 바탕색 텍스처의 알파와 그리기 꼴의 alpha 에 곱한다, 1 보다 작으면 비치는 것으로 그린다)
	/// - 메시 꼴 그리기가 읽는다. 스킨 모형 렌더러는 불투명으로 그린다.
	///
	/// # 인자
	/// - `opacity`: 불투명도.
	//==============================================================================
	pub fn set_opacity(&self, opacity: f64) {
		self.opacity.set(if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 });
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 불투명도 반환.
	///
	/// # 돌려줌
	/// 불투명도. (0 ~ 1, 처음 1)
	//==============================================================================
	pub fn get_opacity(&self) -> f64 {
		self.opacity.get()
	}

	//==============================================================================
	/// 노멀 맵의 세기 설정. (노멀 맵 노멀의 xy 배, glTF normalTexture.scale 과 같은 뜻, 메시 꼴 그리기가 읽는다)
	///
	/// # 인자
	/// - `normal_scale`: 노멀 맵의 xy 배. (처음 1)
	//==============================================================================
	pub fn set_normal_scale(&self, normal_scale: f64) {
		self.normal_scale.set(normal_scale);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 노멀 맵의 세기 반환.
	///
	/// # 돌려줌
	/// 노멀 맵의 xy 배.
	//==============================================================================
	pub fn get_normal_scale(&self) -> f64 {
		self.normal_scale.get()
	}

	//==============================================================================
	/// 그림자 꿰뚫음 설정. (해 그림자가 가린 것의 두께에 따라 옅어진다, 받는 몫은 exp(-계수 x 두께), 귀나 손가락처럼 얇은 곳의 그림자가 부드럽게 비친다)
	/// - 메시 꼴과 스킨 모형 렌더러(SkinnedModelRenderer, HumanSkinRenderer)가 모두 읽는다. 메시 꼴은 그리기 꼴의 shadow_extinction 이 0 보다 크면 그 값이 먼저다. 툰의 그리기 꼴 shadow_extinction 과 같은 셈이다.
	/// - 해 그림자의 거르기 셋과 캐릭터 칸에 걸리고, 점광과 스포트라이트 그림자에는 걸지 않는다. 품질 항목 ShadowPenetration 이 거짓이면 값을 줘도 보통 그림자다.
	/// - 언리얼은 툰 프로필(shadow_extinction_coefficient), 유니티 HDRP 는 확산 프로필(Transmission)처럼 재질이 드는 값이라 재질에 둔다.
	///
	/// # 인자
	/// - `shadow_extinction`: 꿰뚫음 계수. (1 / 월드 거리, 0 이면 끔, 처음 0, 음수와 유한하지 않은 값은 0)
	///
	/// # 예제
	/// 얇은 곳이 비치는 피부 재질
	/// ```rust
	/// use vanilla::{LitMaterial, LitMaterialOptions};
	///
	/// let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.65, 0.55], ..LitMaterialOptions::default() });
	/// material.set_shadow_extinction(40.0);
	/// assert_eq!(material.get_shadow_extinction(), 40.0);
	/// ```
	//==============================================================================
	pub fn set_shadow_extinction(&self, shadow_extinction: f64) {
		let safe_shadow_extinction = if shadow_extinction.is_finite() { shadow_extinction.max(0.0) } else { 0.0 };
		if safe_shadow_extinction == self.shadow_extinction.get() {
			return;
		}
		self.shadow_extinction.set(safe_shadow_extinction);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 그림자 꿰뚫음 반환.
	///
	/// # 돌려줌
	/// 꿰뚫음 계수. (1 / 월드 거리, 0 이면 끔)
	//==============================================================================
	pub fn get_shadow_extinction(&self) -> f64 {
		self.shadow_extinction.get()
	}

	//==============================================================================
	/// 바탕색 텍스처 설정. (None 이면 뺀다, 넣은 텍스처는 넣은 쪽 것이라 destroy 가 지우지 않는다)
	/// - 메시 꼴은 렌더러의 create_texture 에 is_color_data 를 켜고 지은 텍스처를 받는다. (색 공간이 감마면 셰이더가, 선형이면 GPU 가 선형으로 푼다)
	/// - 스킨 모형 렌더러는 읽은 값을 그대로 선형으로 본다. (create_from_description 이 지은 텍스처처럼 SRGB8_ALPHA8 로 올린 것을 준다)
	///
	/// # 인자
	/// - `base_color_texture`: 바탕색 텍스처. (알파는 불투명도)
	///
	/// # 예제
	/// 체크 무늬를 입힌 재질
	/// ```rust,no_run
	/// use vanilla::{GlContext, LitMaterial, LitMaterialOptions, ToonRenderer, ToonTextureOptions};
	///
	/// fn create_checker(gl: &GlContext, renderer: &ToonRenderer) -> Result<LitMaterial, String> {
	/// 	let pixels = [255, 255, 255, 255, 90, 90, 90, 255, 90, 90, 90, 255, 255, 255, 255, 255];
	/// 	let texture = renderer.create_texture(gl, 2, 2, &pixels, ToonTextureOptions { is_color_data: true, is_mipmapped: false, ..ToonTextureOptions::default() })?;
	/// 	let material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.8, ..LitMaterialOptions::default() });
	/// 	material.set_base_color_texture(Some(texture));
	/// 	assert!(material.get_material_base().is_keyword_enabled("baseTexture"));
	/// 	Ok(material)
	/// }
	/// ```
	//==============================================================================
	pub fn set_base_color_texture(&self, base_color_texture: Option<GlTexture>) {
		self.base_color_texture.set(base_color_texture);
		self.is_base_color_texture_linear.set(false);
		self.is_base_color_texture_encoded.set(false);
		self.apply_texture_keyword("baseTexture", base_color_texture);
	}

	//==============================================================================
	/// 노멀 맵 설정. (None 이면 뺀다, 접선 공간, 두 채널 BC5 압축 텍스처도 받는다)
	///
	/// # 인자
	/// - `normal_texture`: 노멀 맵.
	//==============================================================================
	pub fn set_normal_texture(&self, normal_texture: Option<GlTexture>) {
		self.normal_texture.set(normal_texture);
		self.apply_texture_keyword("normalMap", normal_texture);
	}

	//==============================================================================
	/// 메탈릭 러프니스 텍스처 설정. (None 이면 뺀다, glTF 꼴: G 거칠기, B 금속, 팩터에 곱한다)
	///
	/// # 인자
	/// - `metallic_roughness_texture`: 메탈릭 러프니스 텍스처.
	//==============================================================================
	pub fn set_metallic_roughness_texture(&self, metallic_roughness_texture: Option<GlTexture>) {
		self.metallic_roughness_texture.set(metallic_roughness_texture);
		self.apply_texture_keyword("metallicRoughnessTexture", metallic_roughness_texture);
	}

	//==============================================================================
	/// 가림(모서리 어둠) 텍스처 설정. (None 이면 뺀다, R 을 간접광에 곱한다)
	///
	/// # 인자
	/// - `occlusion_texture`: 가림 텍스처.
	//==============================================================================
	pub fn set_occlusion_texture(&self, occlusion_texture: Option<GlTexture>) {
		self.occlusion_texture.set(occlusion_texture);
		self.apply_texture_keyword("occlusionTexture", occlusion_texture);
	}

	//==============================================================================
	/// 빛남 텍스처 설정. (None 이면 뺀다, emissive_factor 를 곱한다, 색 공간은 set_base_color_texture 와 같다)
	///
	/// # 인자
	/// - `emissive_texture`: 빛남 텍스처.
	//==============================================================================
	pub fn set_emissive_texture(&self, emissive_texture: Option<GlTexture>) {
		self.emissive_texture.set(emissive_texture);
		self.is_emissive_texture_linear.set(false);
		self.is_emissive_texture_encoded.set(false);
		self.apply_texture_keyword("emissiveTexture", emissive_texture);
	}

	//==============================================================================
	/// 스펙큘러 텍스처 설정. (None 이면 뺀다, 비금속의 정면 반사율에 rgb 를 곱한다, 피부는 R 이 매끈한 정도다)
	///
	/// # 인자
	/// - `specular_texture`: 스펙큘러 텍스처. (색이 아닌 값으로 올린 것)
	//==============================================================================
	pub fn set_specular_texture(&self, specular_texture: Option<GlTexture>) {
		self.specular_texture.set(specular_texture);
		self.apply_texture_keyword("specularTexture", specular_texture);
	}

	//==============================================================================
	/// 오파시티 맵 설정. (None 이면 뺀다, R 이 불투명도다, 피부 재질은 A 를 읽는다, 주면 알파 컷아웃도 켠다)
	///
	/// # 인자
	/// - `opacity_texture`: 오파시티 맵.
	///
	/// # 예제
	/// 잎 카드의 투명한 곳 잘라 내기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{LitMaterial, LitMaterialOptions};
	///
	/// fn create_leaf(opacity_texture: GlTexture) -> LitMaterial {
	/// 	let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.2, 0.5, 0.1], ..LitMaterialOptions::default() });
	/// 	material.set_opacity_texture(Some(opacity_texture));
	/// 	assert!(material.get_use_alpha_cutout());
	/// 	material
	/// }
	/// ```
	//==============================================================================
	pub fn set_opacity_texture(&self, opacity_texture: Option<GlTexture>) {
		self.opacity_texture.set(opacity_texture);
		self.use_alpha_cutout.set(opacity_texture.is_some());
		self.apply_texture_keyword("opacityTexture", opacity_texture);
	}

	//==============================================================================
	/// 텍스처를 준 슬롯의 재질 키워드 켜고 끄기. (바뀜 차례 번호도 올린다)
	//==============================================================================
	fn apply_texture_keyword(&self, keyword: &str, texture: Option<GlTexture>) {
		if texture.is_some() {
			self.material_base.enable_keyword(keyword);
		}
		else {
			self.material_base.disable_keyword(keyword);
		}
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 머티리얼 사본 만들기. (유니티의 material 과 sharedMaterial 처럼 값만 갈라지고 텍스처는 원본 것을 빌려 쓴다)
	/// - 팩터, 플래그, 기본 슬롯 텍스처, set_texture 로 넣은 추가 텍스처를 그대로 베낀다. GPU 텍스처는 새로 올리지 않는다.
	/// - 사본의 destroy 는 빌린 텍스처를 지우지 않는다. 원본(텍스처를 지은 머티리얼)을 지우기 전에 사본을 다 쓴다.
	///
	/// # 돌려줌
	/// 같은 셰이더와 텍스처를 쓰고 값은 따로 바꿀 수 있는 사본. (텍스처 바이트 수는 0)
	//==============================================================================
	pub fn create_instance(&self) -> LitMaterial {
		let mut material = LitMaterial::create(self.material_base.create_copy(), self.shader_program.get().cloned());
		material.copy_values_from(self);
		material.skin_values = self.skin_values.as_ref().map(|skin_values| Rc::new(skin_values.create_copy()));
		material
	}

	//==============================================================================
	/// 다른 Lit 머티리얼의 재질 상태와 값과 텍스처 베끼기. (원본 copyLitMaterialFrom, 이미 지은 사본이 원본의 바뀐 값을 다시 따라갈 때 부른다, 텍스처는 빌려 쓰고 셰이더 조각은 지을 때의 것)
	//==============================================================================
	pub(crate) fn copy_lit_material_from(&self, source: &LitMaterial) {
		self.material_base.copy_state_from(&source.material_base);
		self.copy_values_from(source);
		if let Some(shader_program) = source.shader_program.get() {
			self.adopt_shader_program(shader_program);
		}
	}

	//==============================================================================
	/// 다른 Lit 머티리얼의 값과 텍스처 베끼기. (재질 상태와 참조 셰이더는 빼고)
	//==============================================================================
	fn copy_values_from(&self, source: &LitMaterial) {
		self.base_color_factor.set(source.base_color_factor.get());
		self.metallic_factor.set(source.metallic_factor.get());
		self.roughness_factor.set(source.roughness_factor.get());
		self.emissive_factor.set(source.emissive_factor.get());
		self.use_glossiness.set(source.use_glossiness.get());
		self.use_alpha_cutout.set(source.use_alpha_cutout.get());
		self.base_color_texture.set(source.base_color_texture.get());
		self.normal_texture.set(source.normal_texture.get());
		self.metallic_roughness_texture.set(source.metallic_roughness_texture.get());
		self.glossiness_texture.set(source.glossiness_texture.get());
		self.occlusion_texture.set(source.occlusion_texture.get());
		self.emissive_texture.set(source.emissive_texture.get());
		self.specular_texture.set(source.specular_texture.get());
		self.opacity_texture.set(source.opacity_texture.get());
		self.extra_texture_bindings.replace(source.extra_texture_bindings.borrow().clone());
		self.subsurface_factor.set(source.subsurface_factor.get());
		self.is_fallback_textured.set(source.is_fallback_textured.get());
		self.opacity.set(source.opacity.get());
		self.is_alpha_ignored.set(source.is_alpha_ignored.get());
		self.mask_opacity.set(source.mask_opacity.get());
		self.normal_scale.set(source.normal_scale.get());
		self.shadow_extinction.set(source.shadow_extinction.get());
		self.is_base_color_texture_linear.set(source.is_base_color_texture_linear.get());
		self.is_emissive_texture_linear.set(source.is_emissive_texture_linear.get());
		self.is_base_color_texture_encoded.set(source.is_base_color_texture_encoded.get());
		self.is_emissive_texture_encoded.set(source.is_emissive_texture_encoded.get());
		self.texture_quality_tracker.replace(source.texture_quality_tracker.borrow().clone());
	}


	//==============================================================================
	/// 재질 바탕 반환. (그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개, 원본은 LitMaterial 이 MaterialBase 를 상속해 바로 부른다)
	/// - 재질 상태는 메시 꼴 그리기가 읽는다. 스킨 모델 렌더러는 읽지 않는다. (양면, 불투명으로 그린다)
	/// - create_instance 사본은 상태를 베끼고 번호는 새로 받는다.
	///
	/// # 돌려줌
	/// 이 머티리얼의 재질 바탕.
	///
	/// # 예제
	/// 사본에만 라이트맵 받기를 켜기
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::{CullMode, IndirectSource, LitMaterial, ShaderProgram};
	///
	/// fn check(shader_program: Rc<ShaderProgram>) {
	/// 	let shared_material = LitMaterial::new(shader_program);
	/// 	assert_eq!(shared_material.get_material_base().get_cull_mode(), CullMode::Off);
	/// 	let instance_material = shared_material.create_instance();
	/// 	instance_material.get_material_base().set_receives_indirect(IndirectSource::Lightmap);
	/// 	assert_eq!(shared_material.get_material_base().get_receives_indirect(), IndirectSource::Auto);
	/// 	assert_ne!(instance_material.get_material_base().get_id(), shared_material.get_material_base().get_id());
	/// }
	/// let _ = check;
	/// ```
	//==============================================================================
	pub fn get_material_base(&self) -> &MaterialBase {
		&self.material_base
	}

	//==============================================================================
	/// 텍스처 바이트 수 반환. (이 머티리얼이 지은 기본 슬롯 텍스처의 GPU 바이트, 밉맵 포함, 사본은 0)
	///
	/// # 돌려줌
	/// GPU 텍스처 바이트 수. (RGBA8 로 셈, 단색 1x1 은 4)
	//==============================================================================
	pub fn get_texture_byte_count(&self) -> usize {
		self.texture_byte_count
	}

	//==============================================================================
	/// 메탈릭 팩터 반환.
	///
	/// # 돌려줌
	/// 메탈릭 배율.
	//==============================================================================
	pub fn get_metallic_factor(&self) -> f64 {
		self.metallic_factor.get()
	}

	//==============================================================================
	/// 러프니스 팩터 반환.
	///
	/// # 돌려줌
	/// 러프니스 배율.
	//==============================================================================
	pub fn get_roughness_factor(&self) -> f64 {
		self.roughness_factor.get()
	}

	//==============================================================================
	/// 이미시브 팩터 반환.
	///
	/// # 돌려줌
	/// 이미시브 배율. (선형 rgb)
	//==============================================================================
	pub fn get_emissive_factor(&self) -> [f64; 3] {
		self.emissive_factor.get()
	}

	//==============================================================================
	/// 글로시니스 경로 사용 여부 반환.
	///
	/// # 돌려줌
	/// 글로시니스 맵으로 러프니스를 근사하면 true. (서술에 glossiness_image 가 있었을 때)
	//==============================================================================
	pub fn get_use_glossiness(&self) -> bool {
		self.use_glossiness.get()
	}

	//==============================================================================
	/// 서브서피스 팩터 설정. (피부 셰이더의 화면 공간 산란 마스크 배율, 눈 / 치아처럼 산란하지 않는 부위는 0)
	///
	/// # 인자
	/// - `subsurface_factor`: 산란 마스크 배율. (기본 1, 0 이면 산란하지 않음)
	//==============================================================================
	pub fn set_subsurface_factor(&self, subsurface_factor: f64) {
		self.subsurface_factor.set(subsurface_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 서브서피스 팩터 반환.
	///
	/// # 돌려줌
	/// 서브서피스 팩터. (기본 1)
	//==============================================================================
	pub fn get_subsurface_factor(&self) -> f64 {
		self.subsurface_factor.get()
	}

	//==============================================================================
	/// 알파 컷아웃 사용 여부 설정. (오파시티 텍스처를 나중에 붙인 머티리얼용)
	///
	/// # 인자
	/// - `use_alpha_cutout`: true 면 오파시티 텍스처로 투명한 곳을 잘라 낸다.
	//==============================================================================
	pub fn set_use_alpha_cutout(&self, use_alpha_cutout: bool) {
		self.use_alpha_cutout.set(use_alpha_cutout);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 알파 컷아웃 사용 여부 반환. (오파시티 맵 보유 시, 머리카락/속눈썹 등)
	///
	/// # 돌려줌
	/// 알파 컷아웃을 쓰면 true.
	//==============================================================================
	pub fn get_use_alpha_cutout(&self) -> bool {
		self.use_alpha_cutout.get()
	}

	//==============================================================================
	/// 텍스처 바인딩 목록 반환. (유니폼 이름 / 텍스처 유닛 / GL 텍스처, 기본 슬롯 8개 뒤에 추가 슬롯)
	///
	/// # 돌려줌
	/// (유니폼 이름, 텍스처 유닛, 텍스처) 목록. (기본 슬롯 8 개 다음에 set_texture 로 건 추가 슬롯을 건 차례로)
	//==============================================================================
	pub fn get_texture_bindings(&self) -> Vec<(String, u32, Option<GlTexture>)> {
		let mut texture_bindings = vec![
			(String::from("baseColorTexture"), TEXTURE_UNIT_BASECOLOR, self.base_color_texture.get()),
			(String::from("normalTexture"), TEXTURE_UNIT_NORMAL, self.normal_texture.get()),
			(String::from("metallicRoughnessTexture"), TEXTURE_UNIT_METALLICROUGHNESS, self.metallic_roughness_texture.get()),
			(String::from("glossinessTexture"), TEXTURE_UNIT_GLOSSINESS, self.glossiness_texture.get()),
			(String::from("occlusionTexture"), TEXTURE_UNIT_OCCLUSION, self.occlusion_texture.get()),
			(String::from("emissiveTexture"), TEXTURE_UNIT_EMISSIVE, self.emissive_texture.get()),
			(String::from("specularTexture"), TEXTURE_UNIT_SPECULAR, self.specular_texture.get()),
			(String::from("opacityTexture"), TEXTURE_UNIT_OPACITY, self.opacity_texture.get()),
		];
		for binding in self.extra_texture_bindings.borrow().iter() {
			texture_bindings.push(binding.clone());
		}
		texture_bindings
	}

	//==============================================================================
	/// 파괴. (기본 슬롯 텍스처 해제, 추가 슬롯 텍스처는 건 쪽이 지운다)
	///
	/// # 인자
	/// - `gl`: 만들 때 쓴 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		if let Some((white_texture, normal_texture)) = self.fallback_textures.take() {
			unsafe {
				crate::core::glstatecache::delete_texture(gl, white_texture);
				crate::core::glstatecache::delete_texture(gl, normal_texture);
			}
		}
		if let Some(black_texture) = self.legacy_black_texture.take() {
			unsafe {
				crate::core::glstatecache::delete_texture(gl, black_texture);
			}
		}
		let owned_texture_list = self.owned_texture_list.take();
		if owned_texture_list.is_empty() {
			return;
		}
		for texture in owned_texture_list {
			unsafe {
				crate::core::glstatecache::delete_texture(gl, texture);
			}
		}
		self.texture_quality_tracker.borrow().clear();
	}
}

impl MeshMaterial for LitMaterial {
	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기. (이 재질의 인자 값, 텍스처는 파일 이름으로 따로 준다)
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		// 피부 셰이더는 금속 값을 읽지 않으니 굽기와 화면 공간 반사도 금속이 아닌 것으로 본다.
		let metallic = if self.skin_values.is_some() { 0.0 } else { self.metallic_factor.get() };
		LightBakeMaterial { base_color: self.base_color_factor.get(), emissive: self.emissive_factor.get(), metallic, roughness: self.roughness_factor.get(), model: LightBakeModel::Lit }
	}

	//==============================================================================
	/// 재질 바탕 반환.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		&self.material_base
	}

	//==============================================================================
	/// 메시 꼴로 그리는 셰이더 반환. (ShaderLibrary 의 "vanilla/litMesh", 피부 값을 든 재질은 "vanilla/skinMesh")
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		if self.skin_values.is_some() { read_skin_mesh_shader() } else { read_lit_mesh_shader() }
	}

	//==============================================================================
	/// 불투명도 반환.
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		self.opacity.get()
	}

	//==============================================================================
	/// 메시 꼴 그리기의 알파 시험 문턱. (정한 문턱, 정하지 않았고 오파시티 맵이 있으면 0.5)
	//==============================================================================
	fn read_mesh_alpha_cutoff(&self) -> f64 {
		let alpha_cutoff = self.material_base.get_alpha_cutoff();
		let alpha_cutoff = if alpha_cutoff == 0.0 && self.use_alpha_cutout.get() { ALPHA_CUTOUT_CUTOFF } else { alpha_cutoff };
		self.skin_values.as_ref().map_or(alpha_cutoff, |skin_values| skin_values.read_mesh_alpha_cutoff(alpha_cutoff))
	}

	//==============================================================================
	/// 메시 꼴 그리기의 재질 블록에 곱할 불투명도. (서술의 alpha_mode 가 MASK 면 바탕색의 알파까지)
	//==============================================================================
	fn read_mesh_opacity(&self) -> f64 {
		self.opacity.get() * self.mask_opacity.get()
	}

	//==============================================================================
	/// 메시 꼴 그리기가 바탕색 텍스처와 꼭짓점 색의 알파를 읽지 않는지. (서술의 alpha_mode 가 OPAQUE)
	/// - 게임이 섞는 방식이나 알파 문턱을 정하면 그 알파를 읽는다. (렌더러의 read_draw_keyword_mask)
	//==============================================================================
	fn is_mesh_alpha_ignored(&self) -> bool {
		self.is_alpha_ignored.get() && self.skin_values.as_ref().is_none_or(|skin_values| !skin_values.is_mesh_alpha_read())
	}

	//==============================================================================
	/// 메시 꼴 그리기의 그림자 꿰뚫음 계수.
	//==============================================================================
	fn read_mesh_shadow_extinction(&self) -> f64 {
		self.shadow_extinction.get()
	}

	//==============================================================================
	/// 메시 꼴이 선형 색 공간에서도 풀어야 할 색 텍스처가 있는지.
	//==============================================================================
	fn has_mesh_encoded_color_texture(&self) -> bool {
		self.is_base_color_texture_encoded.get() || self.is_emissive_texture_encoded.get()
	}

	//==============================================================================
	/// 기본 슬롯 텍스처의 품질 다시 걸기. (이방성과 밉 한계, 품질 설정이 바뀌었을 때만, 메시 꼴 그리기 앞에 렌더러가 부른다)
	//==============================================================================
	fn apply_mesh_texture_quality(&self, gl: &GlContext) {
		self.texture_quality_tracker.borrow().apply_if_changed(gl);
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (유니폼 이름과 텍스처, 키워드를 켠 슬롯과 set_texture 로 넣은 추가 텍스처)
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		let slot_list = [
			("baseTexture", "baseColorTexture", self.base_color_texture.get()),
			("normalMap", "normalMapTexture", self.normal_texture.get()),
			("metallicRoughnessTexture", "metallicRoughnessTexture", self.metallic_roughness_texture.get()),
			("glossinessTexture", "glossinessTexture", self.glossiness_texture.get()),
			("occlusionTexture", "occlusionTexture", self.occlusion_texture.get()),
			("emissiveTexture", "emissiveTexture", self.emissive_texture.get()),
			("specularTexture", "specularTexture", self.specular_texture.get()),
			("opacityTexture", "opacityTexture", self.opacity_texture.get()),
		];
		let mut texture_list: Vec<(Cow<'static, str>, Option<GlTexture>)> = slot_list.into_iter().filter(|(keyword, _, _)| self.material_base.is_keyword_enabled(keyword)).map(|(_, uniform_name, texture)| (Cow::Borrowed(uniform_name), texture)).collect();
		texture_list.extend(self.extra_texture_bindings.borrow().iter().map(|(uniform_name, _, texture)| (Cow::Owned(uniform_name.clone()), *texture)));
		match &self.skin_values {
			Some(skin_values) => {
				skin_values.read_mesh_texture_list(self, texture_list)
			}
			None => {
				texture_list
			}
		}
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기. (meshshaders.rs 의 MeshDrawMaterial, 바탕색, 빛남, 금속, 거칠기, 노멀 맵 세기, 텍스처 풀기)
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		let base_color_factor = self.base_color_factor.get();
		let emissive_factor = self.emissive_factor.get();
		for axis in 0..3 {
			values[12 + axis] = base_color_factor[axis] as f32;
			values[16 + axis] = emissive_factor[axis] as f32;
		}
		values[15] = self.normal_scale.get() as f32;
		values[19] = if is_two_channel_texture(self.normal_texture.get()) { 1.0 } else { 0.0 };
		values[20] = self.metallic_factor.get() as f32;
		values[21] = self.roughness_factor.get() as f32;
		// 텍스처 풀기. (0 선형으로 읽힘, 1 감마 색 공간에서만 셰이더가 품, 2 어느 색 공간에서나 셰이더가 품)
		values[22] = if self.is_base_color_texture_encoded.get() { 2.0 } else if self.is_base_color_texture_linear.get() { 0.0 } else { 1.0 };
		values[23] = if self.is_emissive_texture_encoded.get() { 2.0 } else if self.is_emissive_texture_linear.get() { 0.0 } else { 1.0 };
		if let Some(skin_values) = &self.skin_values {
			skin_values.write_mesh_material_block(self, values);
		}
	}

	//==============================================================================
	/// 재질 블록에 담지 못하는 유니폼 올리기. (피부의 주름 채널 가중치)
	//==============================================================================
	fn upload_mesh_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		if let Some(skin_values) = &self.skin_values {
			skin_values.upload_mesh_uniforms(self, gl, shader_program);
		}
	}

	//==============================================================================
	/// 같은 모형을 섞는 패스에 한 번 더 그릴 재질. (피부 재질의 머리카락의 옅은 가장자리)
	//==============================================================================
	fn read_blended_pass_material(&self) -> Option<&dyn MeshMaterial> {
		self.skin_values.as_ref().and_then(|skin_values| skin_values.read_fringe_material(self)).map(|fringe_material| fringe_material as &dyn MeshMaterial)
	}

	//==============================================================================
	/// 표면 아래 흐림을 받는 재질인지. (피부 부위이고 흐림의 몫이 0 보다 큰 것)
	//==============================================================================
	fn is_subsurface_scattered(&self) -> bool {
		self.skin_values.as_ref().is_some_and(|skin_values| skin_values.is_subsurface_scattered(self))
	}
}

//==============================================================================
/// 밉맵까지 든 RGBA8 텍스처 바이트 수. (바닥 단계부터 1x1 까지 가로, 세로를 반씩 줄여 더한다)
//==============================================================================
fn compute_mipmap_byte_count(width: u32, height: u32) -> usize {
	let mut byte_count = 0;
	let mut level_width = width.max(1) as usize;
	let mut level_height = height.max(1) as usize;
	loop {
		byte_count += level_width * level_height * 4;
		if level_width == 1 && level_height == 1 {
			break;
		}
		level_width = (level_width / 2).max(1);
		level_height = (level_height / 2).max(1);
	}
	byte_count
}

//==============================================================================
/// 이미지 바이트 해석. (png / jpeg / webp → 너비, 높이, 스트레이트 알파 RGBA)
///
/// # 인자
/// - `bytes`: 이미지 파일 내용. (형은 내용으로 가린다)
///
/// # 돌려줌
/// (너비, 높이, 스트레이트 알파 RGBA 바이트). 못 풀면 Err("LitMaterial: image decode failed: 까닭").
///
/// # 예제
/// png 파일 풀기와 못 푸는 바이트
/// ```rust
/// use vanilla::graphics3d::litmaterial::decode_image_bytes;
///
/// let bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
/// let (width, height, pixels) = decode_image_bytes(&bytes).unwrap();
/// assert_eq!((width, height), (128, 128));
/// assert_eq!(pixels.len(), 128 * 128 * 4);
/// assert!(decode_image_bytes(&[1, 2, 3]).is_err());
/// ```
//==============================================================================
pub fn decode_image_bytes(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
	// JPEG 은 image 크레이트가 아니라 엔진 해독기가 푼다. (데스크탑)
	#[cfg(not(target_arch = "wasm32"))]
	{
		return crate::core::image::Image::decode_straight_pixels(bytes).map_err(|error| format!("LitMaterial: image decode failed: {}", error));
	}
	#[cfg(target_arch = "wasm32")]
	{
		decode_image_bytes_with_image_crate(bytes)
	}
}

// 웹에서 image 크레이트로 그림 바이트를 풀어 (너비, 높이, RGBA 바이트)로 돌려준다.
#[cfg(target_arch = "wasm32")]
fn decode_image_bytes_with_image_crate(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
	let dynamic_image = image::load_from_memory(bytes).map_err(|error| format!("LitMaterial: image decode failed: {}", error))?;
	let rgba_image = dynamic_image.to_rgba8();
	let width = rgba_image.width();
	let height = rgba_image.height();
	Ok((width, height, rgba_image.into_raw()))
}

//==============================================================================
/// 픽셀 행 위아래 뒤집기. (원본 createImageBitmap 의 imageOrientation: "flip_y")
///
/// # 인자
/// - `pixels`: RGBA 바이트. (제자리에서 바꾼다, width x height x 4 바이트보다 짧으면 패닉)
/// - `width`: 가로 픽셀 수.
/// - `height`: 세로 픽셀 수.
///
/// # 예제
/// 1 x 2 이미지의 위아래 행 바꾸기
/// ```rust
/// use vanilla::graphics3d::litmaterial::flip_pixel_rows;
///
/// let mut pixels = vec![255, 0, 0, 255, 0, 0, 255, 255];
/// flip_pixel_rows(&mut pixels, 1, 2);
/// assert_eq!(pixels, vec![0, 0, 255, 255, 255, 0, 0, 255]);
/// ```
//==============================================================================
pub fn flip_pixel_rows(pixels: &mut [u8], width: usize, height: usize) {
	let row_byte_count = width * 4;
	for row_index in 0..height / 2 {
		let mirror_row_index = height - 1 - row_index;
		let (upper_part, lower_part) = pixels.split_at_mut(mirror_row_index * row_byte_count);
		upper_part[row_index * row_byte_count..(row_index + 1) * row_byte_count].swap_with_slice(&mut lower_part[..row_byte_count]);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 이미지 서술 받기: mime_type 은 응답의 content-type, 없으면(데스크탑) 내용으로 고른 형. 없는 파일은 원본 문구의 Err.
	//==============================================================================
	#[test]
	fn image_description_load_handle() {
		let png_signature = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
		let file_load_handle = AssetLoadHandle::create_loaded("textures/skin.dat", png_signature.clone());
		let file_description_handle = ImageDescriptionLoadHandle {
			load_handle: file_load_handle,
			options: None,
		};
		let file_description = file_description_handle.get_image_description().expect("끝남").expect("서술");
		assert_eq!(file_description.mime_type.as_deref(), Some("image/png"));
		let response_load_handle = AssetLoadHandle::create_loaded("textures/skin.png", png_signature);
		response_load_handle.set_content_type(Some(String::from("application/octet-stream")));
		let response_description_handle = ImageDescriptionLoadHandle {
			load_handle: response_load_handle,
			options: None,
		};
		let response_description = response_description_handle.get_image_description().expect("끝남").expect("서술");
		assert_eq!(response_description.mime_type.as_deref(), Some("application/octet-stream"));
		let unknown_description_handle = ImageDescriptionLoadHandle {
			load_handle: AssetLoadHandle::create_loaded("unknown.bin", vec![1, 2, 3]),
			options: None,
		};
		assert_eq!(unknown_description_handle.get_image_description().expect("끝남").expect("서술").mime_type, None);
		let engine = Engine::new(crate::core::engine::EngineConfiguration::new());
		let missing_load_handle = LitMaterial::load_image_description(&engine, "missing_texture.png", None);
		assert!(missing_load_handle.is_finished());
		assert_eq!(missing_load_handle.get_image_description().map(|description_result| description_result.err()), Some(Some(String::from("LitMaterial image load failed: missing_texture.png"))));
	}

	//==============================================================================
	/// 위아래 뒤집기. (2x3 이미지의 행 순서가 거꾸로 된다)
	//==============================================================================
	#[test]
	fn flip_pixel_rows_reverses_rows() {
		let mut pixels: Vec<u8> = (0..24).collect();
		flip_pixel_rows(&mut pixels, 2, 3);
		let expected: Vec<u8> = vec![16, 17, 18, 19, 20, 21, 22, 23, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7];
		assert_eq!(pixels, expected);
	}

	//==============================================================================
	/// 기본 서술. (원본 createDefaultDescription 값)
	//==============================================================================
	#[test]
	fn default_description_matches_original() {
		let description = LitMaterial::create_default_description();
		assert_eq!(description.base_color_factor, [1.0, 1.0, 1.0]);
		assert_eq!(description.metallic_factor, 0.0);
		assert_eq!(description.roughness_factor, 1.0);
		assert_eq!(description.emissive_factor, [0.0, 0.0, 0.0]);
		assert!(description.base_color_image.is_none() && description.opacity_image.is_none());
	}

	//==============================================================================
	/// 서술로 짓다가 중간 이미지를 못 풀면 앞에서 지은 텍스처를 지우고 오류를 돌려준다. (가짜 GL)
	//==============================================================================
	#[test]
	fn failed_description_deletes_created_textures() {
		use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};
		let gl = fake_gl::create_context();
		let shader_program = Rc::new(ShaderProgram::new(GlContext::from_context(&gl), "", "").expect("shader program"));
		let mut description = LitMaterial::create_default_description();
		description.metallic_roughness_image = Some(LitMaterial::create_image_description(vec![1, 2, 3], None, None));
		assert!(LitMaterial::create_from_description(GlContext::from_context(&gl), shader_program.clone(), &description).is_err());
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Texture), 0);
		let material = LitMaterial::create_from_description(GlContext::from_context(&gl), shader_program, &LitMaterial::create_default_description()).expect("material");
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Texture), 8);
		material.destroy(GlContext::from_context(&gl));
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Texture), 0);
	}
}
