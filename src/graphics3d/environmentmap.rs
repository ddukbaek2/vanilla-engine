//==============================================================================
//! 환경맵. (원본 graphics3d/environmentmap.js 의 EnvironmentMap, 장면을 둘러싼 빛, 확산 바탕빛과 거칠기마다의 반사, 배경의 재료)
//! - 원본은 넷 가운데 하나다. 래디언스 .hdr 의 정거 원통 그림(create_from_hdr_image), 보통 그림의 정거 원통(create_from_image), 안에서 본 여섯 장(create_from_cube_images), 절차 하늘(create_from_sky).
//!   정거 원통 그림의 가운데가 앞(-z), 오른쪽이 +x, 맨 윗줄이 위(+y)다. 여섯 장은 오른쪽(+x), 왼쪽, 위, 아래, 앞(-z), 뒤(+z) 차례이고 보통의 스카이박스 그림(안에서 본 모습, 글자가 바로 보이는 것) 그대로다.
//!   보통 그림의 색은 sRGB 로 보고 GPU 가 선형으로 푼다.
//! - LightEnvironment::set_environment_map 에 주면 그 장면 빛을 받는 LitMaterial 이 환경광과 반사를 받는다. 돌림, 노출, 반사 세기는 장면 빛의 값이라 환경맵 하나를 여러 장면 빛이 다르게 쓴다.
//! - 확산 바탕빛은 구면 조화 함수(SphericalHarmonics) 하나로 담는다. .hdr 과 절차 하늘은 CPU 가 화소와 식에서 바로 셈하고, 그 밖은 작은 큐브(16 x 16)를 GPU 로 그려 한 번 읽는다.
//! - 반사는 거칠기마다 GGX 로 거른 큐브맵(RGBA16F, 한 변이 8 이 될 때까지의 밉)이다. 한 변은 품질 항목 EnvironmentReflectionResolution 을 따른다. (resolution 을 주면 그 값, 16 ~ 1024)
//!   품질 항목 EnvironmentReflection 이 거짓(낮음)이면 짓지 않는다. 장면 빛은 확산 바탕빛으로 반사를 대신한다.
//! - 짓기는 렌더러가 프레임을 시작할 때 저절로 한다. 처음 쓰기 전에 끝내려면 build 를 부른다. set_update_step_count 를 주면 프레임마다 그만큼만 지어 여러 프레임에 나눈다. (한 걸음은 큐브의 면 하나, 유니티 반사 프로브의 Time Slicing)
//!   나눠 짓는 동안에는 앞서 지은 반사를 그대로 쓰고, 처음 짓는 동안에는 확산 바탕빛으로 반사를 대신한다.
//! - 실수 판(RGBA16F)에 그리지 못하는 기기는 SRGB8_ALPHA8 로 짓는다. (1 을 넘는 빛은 1 로 잘린다)
//! - 원본과 다른 점: 손잡이 하나를 여럿이 나눠 든다. (clone 은 같은 환경맵이다, 원본의 객체 참조와 같다) GL 컨텍스트를 들지 않아 짓기와 지우기가 gl 을 받는다. 절차 하늘은 환경맵이 갖고 get_sky_mut 으로 고친다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::{read_texture_binding, GlTexture};
use crate::graphics3d::cubemapfilter::{CubeFaceTarget, CubeMapFilter};
use crate::graphics3d::lightenvironment::LightEnvironment;
use crate::graphics3d::postprocessstack::PostProcessStack;
use crate::graphics3d::proceduralsky::{ProceduralSky, PROCEDURAL_SKY_VECTOR_COUNT};
use crate::graphics3d::renderer3d::float_slice_to_bytes;
use crate::graphics3d::hdrimage::HdrImage;
use crate::graphics3d::sphericalharmonics::SphericalHarmonics;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

/// 엔진이 없을 때의 반사 큐브 한 변. (품질 보통과 같다)
const DEFAULT_REFLECTION_RESOLUTION: i32 = 128;

/// 반사 큐브 한 변의 범위.
const REFLECTION_RESOLUTION_MINIMUM: i32 = 16;
const REFLECTION_RESOLUTION_MAXIMUM: i32 = 1024;

/// 화소를 CPU 가 갖지 않은 원본을 환경광으로 투영할 때 읽는 큐브 한 변.
const IRRADIANCE_CUBE_SIZE: i32 = 16;

/// RGBA16F 에 담기는 가장 큰 값.
const HALF_FLOAT_MAXIMUM: f32 = 65504.0;

/// 환경맵마다 다른 번호를 주는 셈. (0 은 쓰지 않는다)
static NEXT_ENVIRONMENT_MAP_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 환경의 원본 꼴. (원본 EnvironmentSource, 배경을 그리는 길을 고른다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvironmentSource {
	/// 정거 원통 그림 한 장.
	Equirectangular,
	/// 여섯 장으로 지은 큐브.
	Cube,
	/// 절차 하늘.
	Sky,
}

//==============================================================================
/// 환경맵을 지을 때의 선택. (원본의 options 객체)
///
/// # 예제
/// 반사 큐브 한 변 256 으로 여덟 프레임에 나눠 짓기
/// ```rust,no_run
/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext, ProceduralSky};
///
/// fn create_environment_map(gl: &GlContext) -> Result<EnvironmentMap, String> {
/// 	EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions { resolution: 256, update_step_count: 8 })
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvironmentMapOptions {
	/// 반사 큐브 한 변. (0 이면 품질 항목 EnvironmentReflectionResolution 을 따른다, 16 ~ 1024, 2 의 거듭제곱으로 내린다)
	pub resolution: i32,
	/// 프레임마다 지을 걸음 수. (0 이면 한 번에)
	pub update_step_count: usize,
}

//==============================================================================
/// 2 의 거듭제곱으로 내리기. (반사 큐브 한 변의 범위 안)
//==============================================================================
fn read_reflection_resolution(resolution: i32) -> i32 {
	let limited = resolution.clamp(REFLECTION_RESOLUTION_MINIMUM, REFLECTION_RESOLUTION_MAXIMUM) as u32;
	1 << limited.ilog2()
}

//==============================================================================
/// 밉 끝까지의 수. (밉 0 의 긴 변에서)
//==============================================================================
fn read_full_level_count(size: i32) -> i32 {
	size.max(1).ilog2() as i32 + 1
}

//==============================================================================
/// 지은 반사 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct EnvironmentReflection {
	texture: GlTexture,
	resolution: i32,
	level_count: i32,
	sky_version: u64,
}

//==============================================================================
/// 짓는 중인 반사.
//==============================================================================
struct ReflectionBuildState {
	target: EnvironmentReflection,
	step_index: i32,
	step_total: i32,
	sky_values: Option<[f32; PROCEDURAL_SKY_VECTOR_COUNT * 4]>,
	filter_samples: Vec<f32>,
}

//==============================================================================
/// 환경맵의 속. (손잡이들이 나눠 든다)
//==============================================================================
struct EnvironmentMapState {
	id: u32,
	source_kind: EnvironmentSource,
	/// 정거 원통 그림이나 여섯 장의 큐브. (절차 하늘은 None)
	source_texture: Cell<Option<GlTexture>>,
	/// 원본의 너비. (여섯 장이면 한 변)
	source_size: i32,
	source_level_count: i32,
	sky: Option<RefCell<ProceduralSky>>,
	/// 실수 판에 그릴 수 있는지.
	is_float: bool,
	cube_map_filter: CubeMapFilter,
	/// 정한 반사 큐브 한 변. (0 이면 품질 항목을 따른다)
	requested_resolution: Cell<i32>,
	/// 프레임마다 지을 걸음 수. (0 이면 한 번에)
	update_step_count: Cell<usize>,
	spherical_harmonics: RefCell<Option<Rc<SphericalHarmonics>>>,
	/// 환경광을 셈한 하늘의 판 번호.
	harmonics_sky_version: Cell<u64>,
	/// 지금 쓰는 반사.
	reflection: Cell<Option<EnvironmentReflection>>,
	/// 앞서 쓰던 반사. (다음에 지을 때 다시 쓴다)
	spare_reflection: Cell<Option<EnvironmentReflection>>,
	/// 거를 큐브와 한 변. (절차 하늘만 다시 쓰려고 남긴다)
	radiance: Cell<Option<(GlTexture, i32)>>,
	build_state: RefCell<Option<ReflectionBuildState>>,
	/// 환경광이나 반사가 바뀔 때마다 오르는 번호.
	version: Cell<u64>,
	is_destroyed: Cell<bool>,
	/// 짓지 못한 것을 한 번만 알리는 표시.
	is_failure_reported: Cell<bool>,
}

//==============================================================================
/// 환경맵. (머리말 참고, clone 은 같은 환경맵을 나눠 든다)
///
/// # 예제
/// 절차 하늘의 환경광과 반사로 금속 공 그리기
/// ```rust,no_run
/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext, LitMaterial, LitMaterialOptions, Matrix4, ProceduralSky, ToonDrawOptions, ToonMesh, ToonRenderer, Vector3};
///
/// fn draw(gl: &GlContext, renderer: &mut ToonRenderer, sphere_mesh: &ToonMesh) -> Result<(), String> {
/// 	let environment_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions::default())?;
/// 	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
/// 	light_environment.set_environment_map(Some(&environment_map));
/// 	light_environment.set_sky_visible(true);
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.4, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let projection_matrix = Matrix4::create_perspective(0.8, 2.0, 0.1, 50.0);
/// 	let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 0.2, ..LitMaterialOptions::default() });
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
/// 	renderer.draw_mesh(gl, sphere_mesh, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() });
/// 	renderer.draw_sky(gl);
/// 	renderer.end_frame(gl);
/// 	assert!(environment_map.is_ready());
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct EnvironmentMap {
	state: Rc<EnvironmentMapState>,
}

impl std::fmt::Debug for EnvironmentMap {
	//==============================================================================
	/// 번호와 원본 꼴만 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("EnvironmentMap").field("id", &self.state.id).field("source_kind", &self.state.source_kind).field("version", &self.state.version.get()).finish()
	}
}

impl EnvironmentMap {
	//==============================================================================
	/// 생성. (create_from_hdr_image, create_from_image, create_from_cube_images, create_from_sky 가 부른다)
	//==============================================================================
	fn new(gl: &GlContext, source_kind: EnvironmentSource, source: Option<(GlTexture, i32, i32)>, sky: Option<ProceduralSky>, options: EnvironmentMapOptions) -> Result<EnvironmentMap, String> {
		let state = EnvironmentMapState {
			id: NEXT_ENVIRONMENT_MAP_ID.fetch_add(1, Ordering::Relaxed),
			source_kind,
			source_texture: Cell::new(source.map(|(texture, _, _)| texture)),
			source_size: source.map_or(0, |(_, size, _)| size),
			source_level_count: source.map_or(1, |(_, _, level_count)| level_count),
			sky: sky.map(RefCell::new),
			is_float: PostProcessStack::is_float_color_supported(gl),
			cube_map_filter: CubeMapFilter::new(gl)?,
			requested_resolution: Cell::new(if options.resolution > 0 { read_reflection_resolution(options.resolution) } else { 0 }),
			update_step_count: Cell::new(options.update_step_count),
			spherical_harmonics: RefCell::new(None),
			harmonics_sky_version: Cell::new(0),
			reflection: Cell::new(None),
			spare_reflection: Cell::new(None),
			radiance: Cell::new(None),
			build_state: RefCell::new(None),
			version: Cell::new(0),
			is_destroyed: Cell::new(false),
			is_failure_reported: Cell::new(false),
		};
		Ok(EnvironmentMap { state: Rc::new(state) })
	}

	//==============================================================================
	/// 래디언스 .hdr 그림으로 짓기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `hdr_image`: 정거 원통 그림. (HdrImage::decode)
	/// - `options`: 반사 큐브 한 변과 나눠 짓기.
	///
	/// # 돌려줌
	/// 환경맵. (다 쓰면 destroy) GL 객체를 만들지 못하면 까닭을 담은 Err.
	///
	/// # 예제
	/// 코드로 지은 HDR 하늘로 환경광 받기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext, HdrImage};
	///
	/// fn create_environment(gl: &GlContext) -> Result<EnvironmentMap, String> {
	/// 	let mut data = Vec::new();
	/// 	for row in 0..8 {
	/// 		for _column in 0..16 {
	/// 			data.extend_from_slice(if row < 4 { &[2.0, 2.4, 3.0, 1.0] } else { &[0.3, 0.2, 0.1, 1.0] });
	/// 		}
	/// 	}
	/// 	let environment_map = EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(16, 8, data)?, EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() })?;
	/// 	environment_map.build(gl);
	/// 	assert!(environment_map.get_spherical_harmonics().unwrap().read_irradiance([0.0, 1.0, 0.0])[2] > 2.0);
	/// 	Ok(environment_map)
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_hdr_image(gl: &GlContext, hdr_image: &HdrImage, options: EnvironmentMapOptions) -> Result<EnvironmentMap, String> {
		let width = hdr_image.get_width() as i32;
		let height = hdr_image.get_height() as i32;
		let harmonics = SphericalHarmonics::create_from_equirectangular(hdr_image.get_data(), width as usize, height as usize);
		let limited_data: Option<Vec<f32>> = if hdr_image.get_data().iter().any(|value| *value > HALF_FLOAT_MAXIMUM) { Some(hdr_image.get_data().iter().map(|value| value.min(HALF_FLOAT_MAXIMUM)).collect()) } else { None };
		let data: &[f32] = limited_data.as_deref().unwrap_or(hdr_image.get_data());
		let is_mipmapped = PostProcessStack::is_float_color_supported(gl);
		let source = upload_source_texture(gl, glow::TEXTURE_2D, width, height, is_mipmapped, || unsafe {
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, width, height, 0, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(Some(float_slice_to_bytes(data))));
		})?;
		let environment_map = EnvironmentMap::new(gl, EnvironmentSource::Equirectangular, Some(source), None, options)?;
		*environment_map.state.spherical_harmonics.borrow_mut() = Some(Rc::new(harmonics));
		environment_map.state.version.set(1);
		Ok(environment_map)
	}

	//==============================================================================
	/// 보통 그림(LDR)의 정거 원통으로 짓기. (sRGB 색, 가장 밝은 빛이 1 이다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 너비.
	/// - `height`: 높이.
	/// - `pixels`: RGBA 바이트. (첫 줄이 맨 윗줄, 곧은 알파)
	/// - `options`: 반사 큐브 한 변과 나눠 짓기.
	///
	/// # 돌려줌
	/// 환경맵. (다 쓰면 destroy) 바이트 수가 크기와 맞지 않거나 GL 객체를 만들지 못하면 까닭을 담은 Err.
	//==============================================================================
	pub fn create_from_image(gl: &GlContext, width: u32, height: u32, pixels: &[u8], options: EnvironmentMapOptions) -> Result<EnvironmentMap, String> {
		if width == 0 || height == 0 || pixels.len() != width as usize * height as usize * 4 {
			return Err(format!("EnvironmentMap: 바이트 수가 크기와 맞지 않는다. ({} x {}, {} 바이트)", width, height, pixels.len()));
		}
		let source = upload_source_texture(gl, glow::TEXTURE_2D, width as i32, height as i32, true, || unsafe {
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::SRGB8_ALPHA8 as i32, width as i32, height as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels)));
		})?;
		EnvironmentMap::new(gl, EnvironmentSource::Equirectangular, Some(source), None, options)
	}

	//==============================================================================
	/// 안에서 본 여섯 장으로 짓기. (보통의 스카이박스 그림, sRGB 색)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `size`: 그림 한 변. (여섯 장이 같은 크기의 정사각형)
	/// - `pixels_list`: 오른쪽(+x), 왼쪽(-x), 위(+y), 아래(-y), 앞(-z), 뒤(+z) 그림의 RGBA 바이트.
	/// - `options`: 반사 큐브 한 변과 나눠 짓기.
	///
	/// # 돌려줌
	/// 환경맵. (다 쓰면 destroy) 바이트 수가 크기와 맞지 않거나 GL 객체를 만들지 못하면 까닭을 담은 Err.
	///
	/// # 예제
	/// 면마다 한 색인 큐브로 짓기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext};
	///
	/// fn create_environment(gl: &GlContext) -> Result<EnvironmentMap, String> {
	/// 	let face_list = [[255, 0, 0, 255], [0, 255, 0, 255], [255, 255, 255, 255], [0, 0, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]].map(|color: [u8; 4]| color.repeat(4));
	/// 	EnvironmentMap::create_from_cube_images(gl, 2, &[&face_list[0], &face_list[1], &face_list[2], &face_list[3], &face_list[4], &face_list[5]], EnvironmentMapOptions::default())
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_cube_images(gl: &GlContext, size: u32, pixels_list: &[&[u8]; 6], options: EnvironmentMapOptions) -> Result<EnvironmentMap, String> {
		if size == 0 || pixels_list.iter().any(|pixels| pixels.len() != size as usize * size as usize * 4) {
			return Err(String::from("EnvironmentMap: 큐브 그림은 같은 크기의 정사각형 여섯 장이어야 한다. (오른쪽, 왼쪽, 위, 아래, 앞, 뒤)"));
		}
		let source = upload_source_texture(gl, glow::TEXTURE_CUBE_MAP, size as i32, size as i32, true, || {
			for (face, pixels) in pixels_list.iter().enumerate() {
				unsafe {
					gl.tex_image_2d(glow::TEXTURE_CUBE_MAP_POSITIVE_X + face as u32, 0, glow::SRGB8_ALPHA8 as i32, size as i32, size as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels)));
				}
			}
		})?;
		EnvironmentMap::new(gl, EnvironmentSource::Cube, Some(source), None, options)
	}

	//==============================================================================
	/// 절차 하늘로 짓기. (하늘을 고치면(get_sky_mut) 다음 프레임에 다시 지어진다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `sky`: 절차 하늘. (환경맵이 갖는다)
	/// - `options`: 반사 큐브 한 변과 나눠 짓기. (해가 움직이는 장면은 update_step_count 로 여러 프레임에 나눈다)
	///
	/// # 돌려줌
	/// 환경맵. (다 쓰면 destroy) GL 객체를 만들지 못하면 까닭을 담은 Err.
	//==============================================================================
	pub fn create_from_sky(gl: &GlContext, sky: ProceduralSky, options: EnvironmentMapOptions) -> Result<EnvironmentMap, String> {
		let environment_map = EnvironmentMap::new(gl, EnvironmentSource::Sky, None, Some(sky), options)?;
		environment_map.update_irradiance(gl)?;
		Ok(environment_map)
	}

	//==============================================================================
	/// 지우기. (GPU 의 텍스처와 프로그램, 받던 장면 빛은 하늘과 땅 반구로 돌아간다)
	///
	/// # 인자
	/// - `gl`: 환경맵을 만든 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		let state = &self.state;
		if state.is_destroyed.replace(true) {
			return;
		}
		let build_texture = state.build_state.borrow_mut().take().map(|build_state| build_state.target.texture);
		let texture_list = [state.reflection.take().map(|reflection| reflection.texture), state.spare_reflection.take().map(|reflection| reflection.texture), state.radiance.take().map(|(texture, _)| texture), build_texture, state.source_texture.take()];
		for texture in texture_list.into_iter().flatten() {
			unsafe {
				glstatecache::delete_texture(gl, texture);
			}
		}
		state.cube_map_filter.destroy(gl);
		*state.spherical_harmonics.borrow_mut() = None;
		self.mark_changed();
	}

	//==============================================================================
	/// 번호 반환. (환경맵마다 다르다, 나눠 든 손잡이는 같다)
	///
	/// # 돌려줌
	/// 환경맵 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.state.id
	}

	//==============================================================================
	/// 원본의 꼴 반환.
	///
	/// # 돌려줌
	/// 원본의 꼴.
	//==============================================================================
	pub fn get_source_kind(&self) -> EnvironmentSource {
		self.state.source_kind
	}

	//==============================================================================
	/// 원본 텍스처 반환. (배경을 또렷하게 그릴 때, 절차 하늘이나 지운 뒤에는 None)
	//==============================================================================
	pub(crate) fn get_source_texture(&self) -> Option<GlTexture> {
		self.state.source_texture.get()
	}

	//==============================================================================
	/// 절차 하늘 반환.
	///
	/// # 돌려줌
	/// 절차 하늘. (그림으로 지었으면 None)
	//==============================================================================
	pub fn get_sky(&self) -> Option<Ref<'_, ProceduralSky>> {
		self.state.sky.as_ref().map(|sky| sky.borrow())
	}

	//==============================================================================
	/// 절차 하늘 반환. (고칠 때, 고치면 다음 프레임에 다시 지어진다)
	///
	/// # 돌려줌
	/// 절차 하늘. (그림으로 지었으면 None)
	///
	/// # 예제
	/// 하늘 색 바꾸기
	/// ```rust,no_run
	/// use vanilla::EnvironmentMap;
	///
	/// fn set_dusk(environment_map: &EnvironmentMap) {
	/// 	if let Some(mut sky) = environment_map.get_sky_mut() {
	/// 		sky.set_horizon_color([0.7, 0.45, 0.4]);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn get_sky_mut(&self) -> Option<RefMut<'_, ProceduralSky>> {
		self.state.sky.as_ref().map(|sky| sky.borrow_mut())
	}

	//==============================================================================
	/// 확산 바탕빛 반환. (돌림과 노출을 걸기 전)
	///
	/// # 돌려줌
	/// 환경의 빛. (아직 셈하지 않았으면 None)
	//==============================================================================
	pub fn get_spherical_harmonics(&self) -> Option<Rc<SphericalHarmonics>> {
		self.state.spherical_harmonics.borrow().clone()
	}

	//==============================================================================
	/// 반사 큐브맵 반환. (거칠기마다 거른 것, 아직 짓지 않았으면 None)
	//==============================================================================
	pub(crate) fn get_reflection_texture(&self) -> Option<GlTexture> {
		self.state.reflection.get().map(|reflection| reflection.texture)
	}

	//==============================================================================
	/// 반사 큐브맵의 밉 수 반환. (짓지 않았으면 1)
	//==============================================================================
	pub(crate) fn get_reflection_level_count(&self) -> i32 {
		self.state.reflection.get().map_or(1, |reflection| reflection.level_count)
	}

	//==============================================================================
	/// 지은 반사 큐브맵의 한 변 반환.
	///
	/// # 돌려줌
	/// 한 변. (픽셀, 아직 짓지 않았으면 0)
	//==============================================================================
	pub fn get_reflection_resolution(&self) -> i32 {
		self.state.reflection.get().map_or(0, |reflection| reflection.resolution)
	}

	//==============================================================================
	/// 반사 큐브맵의 한 변 정하기. (0 이면 품질 항목 EnvironmentReflectionResolution 을 따른다, 다음 프레임에 다시 짓는다)
	///
	/// # 인자
	/// - `resolution`: 한 변. (16 ~ 1024, 2 의 거듭제곱으로 내린다)
	//==============================================================================
	pub fn set_reflection_resolution(&self, resolution: i32) {
		self.state.requested_resolution.set(if resolution > 0 { read_reflection_resolution(resolution) } else { 0 });
	}

	//==============================================================================
	/// 프레임마다 지을 걸음 수 정하기. (0 이면 한 번에)
	/// - 반사 하나를 짓는 걸음은 1 + 6 x 밉 수다. (한 변 128 이면 31 걸음)
	///
	/// # 인자
	/// - `update_step_count`: 걸음 수.
	//==============================================================================
	pub fn set_update_step_count(&self, update_step_count: usize) {
		self.state.update_step_count.set(update_step_count);
	}

	//==============================================================================
	/// 프레임마다 지을 걸음 수 반환.
	///
	/// # 돌려줌
	/// 걸음 수. (0 이면 한 번에)
	//==============================================================================
	pub fn get_update_step_count(&self) -> usize {
		self.state.update_step_count.get()
	}

	//==============================================================================
	/// 판 번호 반환. (환경광이나 반사가 바뀔 때마다 오른다)
	///
	/// # 돌려줌
	/// 판 번호.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.state.version.get()
	}

	//==============================================================================
	/// 환경광과 반사를 원본과 정한 크기대로 다 지었는지.
	///
	/// # 돌려줌
	/// 더 지을 것이 없으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		let state = &self.state;
		!state.is_destroyed.get() && state.spherical_harmonics.borrow().is_some() && state.build_state.borrow().is_none() && !self.is_reflection_outdated()
	}

	//==============================================================================
	/// 지금 다 짓기. (불러오는 화면에서 미리, 렌더러에 맡기면 부르지 않아도 된다)
	///
	/// # 인자
	/// - `gl`: 환경맵을 만든 GL 컨텍스트.
	//==============================================================================
	pub fn build(&self, gl: &GlContext) {
		self.update(gl, usize::MAX);
	}

	//==============================================================================
	/// 몇 걸음 짓기.
	///
	/// # 인자
	/// - `gl`: 환경맵을 만든 GL 컨텍스트.
	/// - `step_count`: 지을 걸음 수. (원본의 기본 1, 한 걸음은 큐브의 면 하나)
	///
	/// # 돌려줌
	/// 다 지었으면 true. (셰이더나 텍스처를 짓지 못하면 한 번 알리고 false)
	///
	/// # 예제
	/// 불러오는 동안 프레임마다 네 걸음씩 짓기
	/// ```rust,no_run
	/// use vanilla::{EnvironmentMap, GlContext};
	///
	/// fn update_loading(gl: &GlContext, environment_map: &EnvironmentMap) -> bool {
	/// 	environment_map.update(gl, 4)
	/// }
	/// ```
	//==============================================================================
	pub fn update(&self, gl: &GlContext, step_count: usize) -> bool {
		let state = &self.state;
		if state.is_destroyed.get() || state.is_failure_reported.get() {
			return false;
		}
		let result = self.update_irradiance(gl).and_then(|_| {
			if state.build_state.borrow().is_none() && !self.is_reflection_outdated() {
				return Ok(());
			}
			state.cube_map_filter.begin_pass(gl);
			let mut result = Ok(());
			let mut remaining_count = step_count;
			while result.is_ok() && remaining_count > 0 && (state.build_state.borrow().is_some() || self.is_reflection_outdated()) {
				if state.build_state.borrow().is_none() {
					result = self.start_reflection(gl);
				}
				if result.is_ok() {
					result = self.run_reflection_step(gl);
				}
				remaining_count -= 1;
			}
			state.cube_map_filter.end_pass(gl);
			result
		});
		if let Err(error) = result {
			self.report_failure(gl, &error);
			return false;
		}
		self.is_ready()
	}

	//==============================================================================
	/// 프레임 시작의 짓기. (원본 prepareFrame, 렌더러가 부른다, 하늘이 해를 따르면 해 방향을 먼저 건다)
	//==============================================================================
	pub(crate) fn prepare_frame(&self, gl: &GlContext, light_environment: &LightEnvironment) {
		let state = &self.state;
		if state.is_destroyed.get() || state.is_failure_reported.get() {
			return;
		}
		if let Some(sky) = state.sky.as_ref().filter(|sky| sky.borrow().is_sun_following()) {
			// 하늘은 환경의 돌림만큼 돌아가므로 해 방향을 거꾸로 돌려 넘긴다. (보이는 해가 장면 빛의 해와 같은 자리에 온다)
			let sun_direction = light_environment.get_sun_direction();
			let rotation = light_environment.get_environment_rotation();
			let (sine, cosine) = (rotation.sin(), rotation.cos());
			sky.borrow_mut().apply_sun_direction([sun_direction[0] * cosine - sun_direction[2] * sine, sun_direction[1], sun_direction[0] * sine + sun_direction[2] * cosine]);
		}
		if light_environment.is_reflection_enabled() || light_environment.get_sky_blur() > 0.0 {
			let update_step_count = state.update_step_count.get();
			self.update(gl, if update_step_count > 0 { update_step_count } else { usize::MAX });
		}
		else if let Err(error) = self.update_irradiance(gl) {
			self.report_failure(gl, &error);
		}
	}

	//==============================================================================
	/// 짓지 못한 것을 한 번 알리기. (컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다)
	//==============================================================================
	fn report_failure(&self, gl: &GlContext, error: &str) {
		if crate::core::shaderprogram::report_shader_build_failure(gl, "EnvironmentMap", error) {
			self.state.is_failure_reported.set(true);
			eprintln!("[EnvironmentMap] 환경맵을 짓지 못했다. {}", error);
		}
	}

	//==============================================================================
	/// 판 번호 올리기.
	//==============================================================================
	fn mark_changed(&self) {
		self.state.version.set(self.state.version.get() + 1);
	}

	//==============================================================================
	/// 지을 반사 큐브 한 변. (정한 값이나 품질 항목)
	//==============================================================================
	fn read_target_resolution(&self) -> i32 {
		if self.state.requested_resolution.get() > 0 {
			return self.state.requested_resolution.get();
		}
		crate::core::engine::read_global_quality_snapshot().map_or(DEFAULT_REFLECTION_RESOLUTION, |(_, quality_values)| read_reflection_resolution(quality_values.environment_reflection_resolution))
	}

	//==============================================================================
	/// 하늘의 판 번호. (그림이면 0)
	//==============================================================================
	fn read_sky_version(&self) -> u64 {
		self.state.sky.as_ref().map_or(0, |sky| sky.borrow().get_version())
	}

	//==============================================================================
	/// 반사를 다시 지어야 하는지. (아직 없거나, 크기가 다르거나, 하늘이 바뀌었거나)
	//==============================================================================
	fn is_reflection_outdated(&self) -> bool {
		self.state.reflection.get().is_none_or(|reflection| reflection.resolution != self.read_target_resolution() || reflection.sky_version != self.read_sky_version())
	}

	//==============================================================================
	/// 확산 바탕빛 셈하기. (이미 셈한 것과 원본이 같으면 아무것도 하지 않는다)
	//==============================================================================
	fn update_irradiance(&self, gl: &GlContext) -> Result<(), String> {
		let state = &self.state;
		if let Some(sky) = state.sky.as_ref() {
			let sky = sky.borrow();
			if state.harmonics_sky_version.get() != sky.get_version() {
				state.harmonics_sky_version.set(sky.get_version());
				*state.spherical_harmonics.borrow_mut() = Some(Rc::new(SphericalHarmonics::create_from_function(|direction| sky.read_radiance(direction, false), 64, 32)));
				self.mark_changed();
			}
			return Ok(());
		}
		if state.spherical_harmonics.borrow().is_some() {
			return Ok(());
		}
		state.cube_map_filter.begin_pass(gl);
		let result = CubeMapFilter::create_cube_texture(gl, IRRADIANCE_CUBE_SIZE, 1, state.is_float).and_then(|texture| {
			let result = self.draw_source(gl, texture, IRRADIANCE_CUBE_SIZE, None);
			if result.is_ok() {
				let face_data_list = CubeMapFilter::read_faces(gl, texture, IRRADIANCE_CUBE_SIZE, 0, state.is_float);
				*state.spherical_harmonics.borrow_mut() = Some(Rc::new(SphericalHarmonics::create_from_cube_faces(&face_data_list, IRRADIANCE_CUBE_SIZE as usize)));
				self.mark_changed();
			}
			unsafe {
				glstatecache::delete_texture(gl, texture);
			}
			result
		});
		state.cube_map_filter.end_pass(gl);
		result
	}

	//==============================================================================
	/// 원본을 큐브의 밉 0 여섯 면에 그리기. (그림은 큐브보다 촘촘하면 그만큼 낮은 밉을 읽는다)
	//==============================================================================
	fn draw_source(&self, gl: &GlContext, texture: GlTexture, size: i32, sky_values: Option<&[f32; PROCEDURAL_SKY_VECTOR_COUNT * 4]>) -> Result<(), String> {
		let state = &self.state;
		let is_equirectangular = state.source_kind == EnvironmentSource::Equirectangular;
		let source_ratio = state.source_size.max(1) as f64 / if is_equirectangular { 4.0 * size as f64 } else { size as f64 };
		let source_level = source_ratio.log2().max(0.0).min((state.source_level_count - 1) as f64);
		for face in 0..6 {
			let target = CubeFaceTarget { texture, size, level: 0, face };
			match (sky_values, state.source_texture.get()) {
				(Some(sky_values), _) => {
					state.cube_map_filter.draw_sky(gl, sky_values, &target)?;
				}
				(None, Some(source_texture)) if is_equirectangular => {
					state.cube_map_filter.draw_equirectangular(gl, source_texture, source_level, &target)?;
				}
				(None, Some(source_texture)) => {
					state.cube_map_filter.draw_cube(gl, source_texture, source_level, true, &target)?;
				}
				(None, None) => {
					return Err(String::from("EnvironmentMap: 원본이 없다."));
				}
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 반사 짓기 시작. (지을 큐브의 자리를 잡고, 하늘의 값은 지금 것으로 굳힌다)
	//==============================================================================
	fn start_reflection(&self, gl: &GlContext) -> Result<(), String> {
		let state = &self.state;
		let resolution = self.read_target_resolution();
		let level_count = CubeMapFilter::read_filtered_level_count(resolution);
		let mut spare_reflection = state.spare_reflection.take();
		if let Some(reflection) = spare_reflection.filter(|reflection| reflection.resolution != resolution) {
			unsafe {
				glstatecache::delete_texture(gl, reflection.texture);
			}
			spare_reflection = None;
		}
		let texture = match spare_reflection {
			Some(reflection) => {
				reflection.texture
			}
			None => {
				CubeMapFilter::create_cube_texture(gl, resolution, level_count, state.is_float)?
			}
		};
		let target = EnvironmentReflection { texture, resolution, level_count, sky_version: self.read_sky_version() };
		let sky_values = state.sky.as_ref().map(|sky| sky.borrow().read_uniform_values());
		*state.build_state.borrow_mut() = Some(ReflectionBuildState { target, step_index: 0, step_total: 1 + 6 * level_count, sky_values, filter_samples: Vec::new() });
		Ok(())
	}

	//==============================================================================
	/// 반사 짓기 한 걸음. (첫 걸음은 거를 큐브 짓기, 다음은 밉마다 면 하나씩, 끝나면 지금 것과 바꾼다)
	//==============================================================================
	fn run_reflection_step(&self, gl: &GlContext) -> Result<(), String> {
		let state = &self.state;
		let mut build_state_slot = state.build_state.borrow_mut();
		let Some(build_state) = build_state_slot.as_mut() else {
			return Ok(());
		};
		let target = build_state.target;
		if build_state.step_index == 0 {
			if let Some((texture, _)) = state.radiance.get().filter(|(_, resolution)| *resolution != target.resolution) {
				unsafe {
					glstatecache::delete_texture(gl, texture);
				}
				state.radiance.set(None);
			}
			let radiance_texture = match state.radiance.get() {
				Some((texture, _)) => {
					texture
				}
				None => {
					CubeMapFilter::create_cube_texture(gl, target.resolution, read_full_level_count(target.resolution), state.is_float)?
				}
			};
			state.radiance.set(Some((radiance_texture, target.resolution)));
			self.draw_source(gl, radiance_texture, target.resolution, build_state.sky_values.as_ref())?;
			unsafe {
				glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(radiance_texture));
				gl.generate_mipmap(glow::TEXTURE_CUBE_MAP);
			}
		}
		else if let Some((radiance_texture, _)) = state.radiance.get() {
			let face_index = build_state.step_index - 1;
			let level = face_index / 6;
			let face = (face_index % 6) as u32;
			let face_target = CubeFaceTarget { texture: target.texture, size: target.resolution, level, face };
			if level == 0 {
				state.cube_map_filter.draw_cube(gl, radiance_texture, 0.0, false, &face_target)?;
			}
			else {
				if face == 0 || build_state.filter_samples.is_empty() {
					build_state.filter_samples = CubeMapFilter::create_filter_samples(CubeMapFilter::read_level_roughness(level, target.level_count), target.resolution);
				}
				state.cube_map_filter.draw_filtered(gl, radiance_texture, &build_state.filter_samples, &face_target)?;
			}
		}
		build_state.step_index += 1;
		if build_state.step_index < build_state.step_total {
			return Ok(());
		}
		*build_state_slot = None;
		drop(build_state_slot);
		state.spare_reflection.set(state.reflection.replace(Some(target)));
		self.mark_changed();
		if state.sky.is_none() {
			// 그림은 다시 지을 일이 드물다. (거를 큐브와 앞의 반사를 남기지 않는다)
			for texture in [state.radiance.take().map(|(texture, _)| texture), state.spare_reflection.take().map(|reflection| reflection.texture)].into_iter().flatten() {
				unsafe {
					glstatecache::delete_texture(gl, texture);
				}
			}
		}
		Ok(())
	}
}

//==============================================================================
/// 원본 텍스처 올리기. (원본 #uploadSourceTexture, 밉까지, 앞의 유닛 0 묶음과 픽셀 저장 상태를 돌린다, 돌려주는 것은 텍스처, 너비, 밉 수)
//==============================================================================
fn upload_source_texture(gl: &GlContext, target: u32, width: i32, height: i32, is_mipmapped: bool, upload_callback: impl FnOnce()) -> Result<(GlTexture, i32, i32), String> {
	unsafe {
		let is_plane = target == glow::TEXTURE_2D;
		let active_texture = glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
		glstatecache::active_texture(gl, glow::TEXTURE0);
		let previous_texture = read_texture_binding(gl);
		let unpack_alignment = glstatecache::get_parameter_i32(gl, glow::UNPACK_ALIGNMENT);
		glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
		let texture = glstatecache::create_texture(gl)?;
		glstatecache::bind_texture(gl, target, Some(texture));
		upload_callback();
		if is_mipmapped {
			gl.generate_mipmap(target);
		}
		gl.tex_parameter_i32(target, glow::TEXTURE_MIN_FILTER, if is_mipmapped { glow::LINEAR_MIPMAP_LINEAR } else { glow::LINEAR } as i32);
		gl.tex_parameter_i32(target, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
		gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_S, if is_plane { glow::REPEAT } else { glow::CLAMP_TO_EDGE } as i32);
		gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
		if is_plane {
			glstatecache::bind_texture(gl, target, previous_texture);
		}
		else {
			glstatecache::bind_texture(gl, target, None);
		}
		glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
		glstatecache::active_texture(gl, active_texture);
		Ok((texture, width, if is_mipmapped { read_full_level_count(width.max(height)) } else { 1 }))
	}
}
