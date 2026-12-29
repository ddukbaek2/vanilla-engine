//==============================================================================
//! 라이트맵과 구운 결과. (원본 graphics3d/lightmap.js)
//! - 정적 물체가 두 번째 UV 로 읽는 구운 빛이다. (유니티 LightmapData, 언리얼 Lightmass 라이트맵, three.js lightMap 자리)
//! - 색은 선형이고 확산 바탕빛이다. 흰 면이 내보내는 빛의 밝기라 바탕색만 곱하면 된다. (고른 하늘 아래 트인 면은 하늘 값과 같다)
//! - 꼴은 둘이다. 반 정밀도 실수(KTX2 의 RGBA16F, 텍셀마다 8 바이트)와 RGBM(PNG, 색 = rgb x 알파 x 범위, 텍셀마다 4 바이트)이다.
//! - 방향 라이트맵은 텍셀마다 빛이 오는 쪽의 평균 벡터다. 방향이 주된 쪽이고 길이가 그쪽에 몰린 몫이다. 노멀 맵을 건 면이 구운 빛에서도 살아난다. (유니티 Directional Mode, 없으면 색만 읽는다)
//! - LightEnvironment::set_lightmaps 에 걸고, 그리기 꼴의 lightmap_index 와 lightmap_scale_offset 으로 자리를 준다. 첫 줄이 V 0 이다.
//! - 밉맵은 없다. (밉 단계는 아틀라스의 조각 사이 빈 자리를 섞어 이음매로 새어 든다)
//! - 구운 결과(LightmapBake)는 굽는 도구 tools/lightbaker 가 낸 폴더 하나다. 라이트맵 목록과 물체마다의 자리와 라이트 프로브를 담는다.
//!   { kind: "lightmapBake", version: 1, lightmaps: [{ width, height, color, colorRgbm, rgbmRange, direction }], objects: [{ name, mesh, lightmapIndex, lightmapScaleOffset }],
//!   meshes: [{ name, sourceVertices, uv1, indices } 나 { name, file }], lightProbes: 파일 이름이나 null }
//==============================================================================
use crate::core::compressedtexture::{CompressedTexture, CompressedTextureFormat};
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
use crate::graphics3d::lightprobegroup::{LightProbeGroup, LightProbeGroupOptions};
use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, VERTEX_FLOAT_COUNT};
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 굽는 도구가 낸 결과(JSON)의 꼴 이름과 판.
const LIGHTMAP_BAKE_KIND: &str = "lightmapBake";
const LIGHTMAP_BAKE_VERSION: u32 = 1;

/// 텍스처를 지을 때 쓰는 유닛. (Renderer3D 의 텍스처 짓기와 같다)
const TEXTURE_UPLOAD_UNIT: u32 = 4;

//==============================================================================
/// 라이트맵 텍스처의 샘플러. (밉맵이 없고 쌍선형이고 가장자리에서 멈춘다)
//==============================================================================
const LIGHTMAP_SAMPLER: SamplerDescriptor = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);

//==============================================================================
/// 텍스처 하나를 제 유닛에서 짓기. (짓기는 콜백이 한다, 끝나면 유닛을 비우고 0 번을 고른다)
//==============================================================================
fn create_on_upload_unit(gl: &crate::GlContext, create: impl FnOnce() -> Result<GlTexture, String>) -> Result<GlTexture, String> {
	unsafe {
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UPLOAD_UNIT);
		let result = create();
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		result
	}
}

//==============================================================================
/// 화소로 텍스처 짓기. (data_format 은 바이트의 형식)
//==============================================================================
fn create_lightmap_texture(gl: &crate::GlContext, size: [u32; 2], format: TextureFormat, data_format: TextureFormat, bytes: &[u8]) -> Result<GlTexture, String> {
	create_on_upload_unit(gl, || {
		gl.create_device_texture(&TextureDescriptor {
			initial_data: Some(TextureData { format: data_format, image_list: &[bytes] }),
			..TextureDescriptor::new_plane("Lightmap", format, size, LIGHTMAP_SAMPLER)
		})
	})
}

//==============================================================================
/// 여덟 비트 RGBA 텍스처 짓기. (방향과 RGBM, 색 공간을 걸지 않는다)
//==============================================================================
fn create_byte_texture(gl: &crate::GlContext, width: u32, height: u32, pixels: &[u8]) -> Result<GlTexture, String> {
	create_lightmap_texture(gl, [width, height], TextureFormat::Rgba8Unorm, TextureFormat::Rgba8Unorm, pixels)
}

//==============================================================================
/// 그림의 바이트를 곧은 알파 RGBA 로 풀기. (알파가 자료라 미리 곱하지 않고, 색 프로필도 걸지 않는다)
//==============================================================================
fn decode_pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
	crate::core::image::Image::decode_texture_straight_pixels(bytes).map_err(|error| format!("Lightmap: 그림을 풀지 못했다. ({})", error))
}

//==============================================================================
/// 라이트맵. (텍스처 둘의 손잡이, 복사본은 같은 텍스처를 가리킨다)
///
/// # 예제
/// 코드로 지은 라이트맵을 바닥에 입히기
/// ```rust,no_run
/// use vanilla::{DrawQueue3D, GlContext, Lightmap, LitMaterial, Matrix4, ToonDrawOptions, ToonMesh, ToonRenderer};
///
/// fn draw_floor(gl: &GlContext, renderer: &mut ToonRenderer, floor_mesh: &ToonMesh, material: &LitMaterial) -> Result<(), String> {
/// 	let lightmap = Lightmap::create_from_pixels(gl, 2, 1, &[1.0, 0.2, 0.1, 1.0, 0.1, 0.2, 1.0, 1.0], None)?;
/// 	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[lightmap]);
/// 	renderer.draw_mesh(gl, floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(material), lightmap_index: Some(0), lightmap_scale_offset: [1.0, 1.0, 0.0, 0.0], ..ToonDrawOptions::default() });
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Lightmap {
	color_texture: GlTexture,
	direction_texture: Option<GlTexture>,
	width: u32,
	height: u32,
	/// RGBM 이면 그 범위, 실수면 0.
	rgbm_range: f64,
}

impl Lightmap {
	//==============================================================================
	/// 생성. (create_from_pixels, create_from_bytes 가 짓는다, 게임이 지은 텍스처로도 짓는다)
	///
	/// # 인자
	/// - `color_texture`: 색 텍스처. (destroy 가 지운다)
	/// - `direction_texture`: 방향 텍스처. (없으면 None)
	/// - `width`: 너비.
	/// - `height`: 높이.
	/// - `rgbm_range`: 색 텍스처가 RGBM 이면 그 범위. (0 은 실수 텍스처)
	///
	/// # 돌려줌
	/// 라이트맵.
	//==============================================================================
	pub fn new(color_texture: GlTexture, direction_texture: Option<GlTexture>, width: u32, height: u32, rgbm_range: f64) -> Lightmap {
		Lightmap { color_texture, direction_texture, width, height, rgbm_range }
	}

	//==============================================================================
	/// 화소로 짓기. (코드로 지은 구운 빛, 반 정밀도 실수 텍스처로 올린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 너비.
	/// - `height`: 높이.
	/// - `color_data`: 텍셀마다 RGBA 실수 넷. (선형, 첫 줄이 V 0, 알파는 쓰지 않는다)
	/// - `direction_data`: 텍셀마다 RGBA 바이트 넷. (벡터 = (바이트 - 128) / 127, 알파 255, 없으면 None)
	///
	/// # 돌려줌
	/// 라이트맵. (화소 수가 맞지 않거나 텍스처를 짓지 못하면 Err)
	//==============================================================================
	pub fn create_from_pixels(gl: &crate::GlContext, width: u32, height: u32, color_data: &[f32], direction_data: Option<&[u8]>) -> Result<Lightmap, String> {
		let value_count = width as usize * height as usize * 4;
		if color_data.len() != value_count || direction_data.is_some_and(|direction_data| direction_data.len() != value_count) {
			return Err(format!("Lightmap: 화소 수가 크기와 맞지 않는다. ({} x {}, 실수 {} 개)", width, height, color_data.len()));
		}
		let color_bytes: Vec<u8> = color_data.iter().flat_map(|value| value.to_ne_bytes()).collect();
		let color_texture = create_lightmap_texture(gl, [width, height], TextureFormat::Rgba16Float, TextureFormat::Rgba32Float, &color_bytes)?;
		let direction_texture = match direction_data {
			Some(direction_data) => {
				Some(create_byte_texture(gl, width, height, direction_data)?)
			}
			None => {
				None
			}
		};
		Ok(Lightmap::new(color_texture, direction_texture, width, height, 0.0))
	}

	//==============================================================================
	/// 파일의 바이트로 짓기. (색은 KTX2 의 RGBA16F 나 RGBM 그림, 방향은 그림)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `color_bytes`: 색 파일. (KTX2 면 실수, 아니면 RGBM 그림)
	/// - `direction_bytes`: 방향 그림. (없으면 None)
	/// - `rgbm_range`: 색이 RGBM 그림일 때의 범위.
	///
	/// # 돌려줌
	/// 라이트맵. (읽지 못하면 까닭을 담은 Err)
	//==============================================================================
	pub fn create_from_bytes(gl: &crate::GlContext, color_bytes: &[u8], direction_bytes: Option<&[u8]>, rgbm_range: f64) -> Result<Lightmap, String> {
		let is_hdr = CompressedTexture::is_compressed_texture_bytes(color_bytes);
		let (color_texture, width, height) = if is_hdr {
			let compressed_texture = CompressedTexture::create_from_bytes(color_bytes)?;
			if compressed_texture.get_format() != CompressedTextureFormat::Rgba16Float {
				return Err(format!("Lightmap: 라이트맵의 KTX2 는 반 정밀도 실수(rgba16Float)여야 한다. ({})", compressed_texture.get_format().get_name()));
			}
			(create_on_upload_unit(gl, || compressed_texture.create_texture(gl, false, LIGHTMAP_SAMPLER))?, compressed_texture.get_width(), compressed_texture.get_height())
		}
		else {
			let (width, height, pixels) = decode_pixels(color_bytes)?;
			(create_byte_texture(gl, width, height, &pixels)?, width, height)
		};
		let direction_texture = match direction_bytes {
			Some(direction_bytes) => {
				let result = decode_pixels(direction_bytes).and_then(|(direction_width, direction_height, pixels)| create_byte_texture(gl, direction_width, direction_height, &pixels));
				if result.is_err() {
					gl.delete_device_texture(color_texture);
				}
				Some(result?)
			}
			None => {
				None
			}
		};
		Ok(Lightmap::new(color_texture, direction_texture, width, height, if is_hdr { 0.0 } else { rgbm_range }))
	}

	//==============================================================================
	/// 지우기. (텍스처 둘, 복사본도 같은 텍스처를 가리키므로 하나만 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		gl.delete_device_texture(self.color_texture);
		if let Some(direction_texture) = self.direction_texture {
			gl.delete_device_texture(direction_texture);
		}
	}

	//==============================================================================
	/// 색 텍스처 반환.
	///
	/// # 돌려줌
	/// 텍스처.
	//==============================================================================
	pub fn get_color_texture(&self) -> GlTexture {
		self.color_texture
	}

	//==============================================================================
	/// 방향 텍스처 반환.
	///
	/// # 돌려줌
	/// 텍스처. (없으면 None)
	//==============================================================================
	pub fn get_direction_texture(&self) -> Option<GlTexture> {
		self.direction_texture
	}

	//==============================================================================
	/// 너비 반환.
	///
	/// # 돌려줌
	/// 텍셀 수.
	//==============================================================================
	pub fn get_width(&self) -> u32 {
		self.width
	}

	//==============================================================================
	/// 높이 반환.
	///
	/// # 돌려줌
	/// 텍셀 수.
	//==============================================================================
	pub fn get_height(&self) -> u32 {
		self.height
	}

	//==============================================================================
	/// RGBM 의 범위 반환.
	///
	/// # 돌려줌
	/// 범위. (실수 텍스처면 0)
	//==============================================================================
	pub fn get_rgbm_range(&self) -> f64 {
		self.rgbm_range
	}
}

/// 도구가 펼친 모형 하나.
#[derive(Clone, Debug)]
struct UnwrappedMesh {
	name: String,
	/// 두 번째 UV 를 넣어 새로 쓴 glTF 파일. (있으면 아래 칸은 비었다)
	file_name: Option<String>,
	source_vertices: Vec<u32>,
	uv1: Vec<f32>,
	indices: Vec<u32>,
}

//==============================================================================
/// 구운 결과. (굽는 도구가 낸 폴더 하나, 원본 LightmapBake)
/// - 물체의 이름으로 그리기 꼴을 받는다. (read_draw_options) 라이트맵을 받지 않는 물체면 처음 값의 꼴이다.
/// - 두 번째 UV 가 없던 모형은 도구가 펼친다. 펼치면 조각의 경계에서 꼭짓점이 갈라지니 read_mesh_arrays 로 옮긴 배열을 모형으로 올린다. (세모의 차례는 그대로라 material_ranges 도 그대로다)
///   glTF 파일로 구운 모형은 도구가 TEXCOORD_1 을 넣은 파일을 새로 쓴다. read_mesh_file_name 이 그 이름을 주고, 원래 파일 대신 그것을 읽는다.
/// - 색 파일은 품질 항목 LightmapHdr 을 따라 고른다. (참이면 KTX2, 거짓이면 RGBM 그림, 인자 is_hdr 로 정할 수도 있다)
///
/// # 예제
/// 구운 폴더를 읽어 장면에 걸기
/// ```rust,no_run
/// use vanilla::{GlContext, LightmapBake, ToonRenderer};
///
/// fn load_bake(gl: &GlContext, renderer: &mut ToonRenderer, folder: &str) -> Result<LightmapBake, String> {
/// 	let json_text = std::fs::read_to_string(format!("{}/lightmap.json", folder)).map_err(|error| error.to_string())?;
/// 	let bake = LightmapBake::create_from_files(gl, &json_text, |file_name| std::fs::read(format!("{}/{}", folder, file_name)).map_err(|error| error.to_string()), None)?;
/// 	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
/// 	light_environment.set_lightmaps(bake.get_lightmaps());
/// 	light_environment.set_light_probes(bake.get_light_probes());
/// 	Ok(bake)
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct LightmapBake {
	lightmap_list: Vec<Lightmap>,
	/// 물체 이름과 자리. (구운 차례, 라이트맵을 받지 않으면 None)
	object_list: Vec<(String, Option<(usize, [f64; 4])>)>,
	mesh_list: Vec<UnwrappedMesh>,
	light_probes: Option<LightProbeGroup>,
}

impl LightmapBake {
	//==============================================================================
	/// 구운 파일로 짓기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `json_text`: lightmap.json 의 글.
	/// - `read_file`: 파일 이름 → 바이트. (같은 폴더의 파일)
	/// - `is_hdr`: 참이면 실수 파일, 거짓이면 RGBM 그림. (None 이면 품질 항목 LightmapHdr, 엔진이 없으면 참)
	///
	/// # 돌려줌
	/// 결과. (꼴이 다르거나 파일을 읽지 못하면 Err)
	//==============================================================================
	pub fn create_from_files(gl: &crate::GlContext, json_text: &str, mut read_file: impl FnMut(&str) -> Result<Vec<u8>, String>, is_hdr: Option<bool>) -> Result<LightmapBake, String> {
		let not_bake_data = || String::from("LightmapBake: 구운 결과의 자료가 아니다.");
		let data: serde_json::Value = serde_json::from_str(json_text).map_err(|error| format!("{} ({})", not_bake_data(), error))?;
		let is_kind = data["kind"].as_str() == Some(LIGHTMAP_BAKE_KIND) && data["version"].as_f64() == Some(LIGHTMAP_BAKE_VERSION as f64);
		let (true, Some(lightmap_values), Some(object_values)) = (is_kind, data["lightmaps"].as_array(), data["objects"].as_array()) else {
			return Err(not_bake_data());
		};
		let is_hdr = is_hdr.unwrap_or_else(|| crate::core::engine::read_global_quality_snapshot().is_none_or(|(_, quality_values)| quality_values.lightmap_hdr));
		let mut bake = LightmapBake { lightmap_list: Vec::new(), object_list: Vec::new(), mesh_list: Vec::new(), light_probes: None };
		let result = bake.read_files(gl, &data, lightmap_values, &mut read_file, is_hdr);
		if let Err(error_message) = result {
			bake.destroy(gl);
			return Err(error_message);
		}
		bake.object_list = object_values.iter().map(|entry| {
			let scale_offset = entry["lightmapScaleOffset"].as_array().filter(|values| values.len() == 4).map(|values| std::array::from_fn(|index| values[index].as_f64().unwrap_or(0.0)));
			let placement = entry["lightmapIndex"].as_f64().filter(|index| *index >= 0.0).map(|index| (index as usize, scale_offset.unwrap_or([1.0, 1.0, 0.0, 0.0])));
			(String::from(entry["name"].as_str().unwrap_or("")), placement)
		}).collect();
		let read_floats = |value: &serde_json::Value| -> Vec<f64> { value.as_array().map_or(Vec::new(), |values| values.iter().filter_map(|value| value.as_f64()).collect()) };
		bake.mesh_list = data["meshes"].as_array().map_or(Vec::new(), |values| values.iter().map(|entry| UnwrappedMesh {
			name: String::from(entry["name"].as_str().unwrap_or("")),
			file_name: entry["file"].as_str().map(String::from),
			source_vertices: read_floats(&entry["sourceVertices"]).into_iter().map(|value| value as u32).collect(),
			uv1: read_floats(&entry["uv1"]).into_iter().map(|value| value as f32).collect(),
			indices: read_floats(&entry["indices"]).into_iter().map(|value| value as u32).collect(),
		}).collect());
		Ok(bake)
	}

	//==============================================================================
	/// 라이트맵과 프로브 파일 읽기. (create_from_files 의 걸음, 도중에 틀리면 부른 쪽이 지은 것을 지운다)
	//==============================================================================
	fn read_files(&mut self, gl: &crate::GlContext, data: &serde_json::Value, lightmap_values: &[serde_json::Value], read_file: &mut impl FnMut(&str) -> Result<Vec<u8>, String>, is_hdr: bool) -> Result<(), String> {
		for entry in lightmap_values {
			let color_name = entry["colorRgbm"].as_str().filter(|_| !is_hdr).or(entry["color"].as_str()).ok_or("LightmapBake: 색 파일 이름이 없다.")?;
			let color_bytes = read_file(color_name)?;
			let direction_bytes = match entry["direction"].as_str() {
				Some(direction_name) => {
					Some(read_file(direction_name)?)
				}
				None => {
					None
				}
			};
			self.lightmap_list.push(Lightmap::create_from_bytes(gl, &color_bytes, direction_bytes.as_deref(), entry["rgbmRange"].as_f64().unwrap_or(1.0))?);
		}
		if let Some(probe_name) = data["lightProbes"].as_str() {
			let probe_text = String::from_utf8(read_file(probe_name)?).map_err(|error| error.to_string())?;
			self.light_probes = Some(LightProbeGroup::create_from_json_text(&probe_text, LightProbeGroupOptions::default())?);
		}
		Ok(())
	}

	//==============================================================================
	/// 지우기. (라이트맵 텍스처)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &crate::GlContext) {
		for lightmap in self.lightmap_list.drain(..) {
			lightmap.destroy(gl);
		}
		self.light_probes = None;
	}

	//==============================================================================
	/// 라이트맵 목록 반환. (LightEnvironment::set_lightmaps 에 준다)
	///
	/// # 돌려줌
	/// 라이트맵. (물체의 lightmap_index 가 자리)
	//==============================================================================
	pub fn get_lightmaps(&self) -> &[Lightmap] {
		&self.lightmap_list
	}

	//==============================================================================
	/// 구운 라이트 프로브 반환. (LightEnvironment::set_light_probes 에 준다)
	///
	/// # 돌려줌
	/// 프로브 무리. (굽지 않았으면 None)
	//==============================================================================
	pub fn get_light_probes(&self) -> Option<&LightProbeGroup> {
		self.light_probes.as_ref()
	}

	//==============================================================================
	/// 물체 이름 목록 반환. (구운 차례)
	///
	/// # 돌려줌
	/// 이름.
	//==============================================================================
	pub fn get_object_name_list(&self) -> Vec<&str> {
		self.object_list.iter().map(|(name, _)| name.as_str()).collect()
	}

	//==============================================================================
	/// 물체의 그리기 꼴 읽기. (draw_mesh 나 DrawQueue3D::add_mesh 의 꼴에 펼쳐 넣는다)
	///
	/// # 인자
	/// - `name`: 구울 때의 물체 이름.
	///
	/// # 돌려줌
	/// is_lightmap_static 과 lightmap_index 와 lightmap_scale_offset 을 채운 꼴. (라이트맵을 받지 않는 물체거나 없는 이름이면 처음 값의 꼴)
	//==============================================================================
	pub fn read_draw_options(&self, name: &str) -> ToonDrawOptions<'static> {
		match self.object_list.iter().find(|(object_name, _)| object_name == name).and_then(|(_, placement)| *placement) {
			Some((lightmap_index, lightmap_scale_offset)) => {
				ToonDrawOptions { is_lightmap_static: true, lightmap_index: Some(lightmap_index), lightmap_scale_offset, ..ToonDrawOptions::default() }
			}
			None => {
				ToonDrawOptions::default()
			}
		}
	}

	//==============================================================================
	/// 도구가 펼친 두 번째 UV 를 모형 배열에 입히기. (펼치지 않은 모형이면 받은 배열 그대로)
	/// - 조각의 경계에서 갈라진 꼭짓점을 원래 꼭짓점의 값으로 채운다. 세모의 차례와 번호 수는 그대로다. 바깥선 껍데기는 라이트맵을 받지 않아 고치지 않는다.
	///
	/// # 인자
	/// - `mesh_name`: 구울 때의 모형 이름. (LightBakeScene::add_mesh 의 이름)
	/// - `arrays`: MeshBuilder::read_arrays 의 꼴. (구울 때 준 것과 같은 배열)
	///
	/// # 돌려줌
	/// 두 번째 UV 를 입힌 배열. (구울 때와 다른 모형이면 Err)
	//==============================================================================
	pub fn read_mesh_arrays(&self, mesh_name: &str, arrays: &ToonMeshArrays) -> Result<ToonMeshArrays, String> {
		let Some(mesh) = self.mesh_list.iter().find(|mesh| mesh.name == mesh_name) else {
			return Ok(arrays.clone());
		};
		if let Some(file_name) = &mesh.file_name {
			return Err(format!("LightmapBake: 모형 {} 은 파일로 구웠다. read_mesh_file_name 의 파일({})을 읽는다.", mesh_name, file_name));
		}
		let source_vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
		if mesh.indices.len() != arrays.index_data.len() || mesh.source_vertices.iter().any(|source_index| *source_index as usize >= source_vertex_count) {
			return Err(format!("LightmapBake: 모형 {} 이 구울 때와 다르다. (번호 {} 개, 구울 때 {} 개)", mesh_name, arrays.index_data.len(), mesh.indices.len()));
		}
		let gather = |values: &[f32], item_size: usize| -> Option<Vec<f32>> {
			if values.len() < source_vertex_count * item_size {
				return None;
			}
			Some(mesh.source_vertices.iter().flat_map(|source_index| values[*source_index as usize * item_size..(*source_index as usize + 1) * item_size].iter().copied()).collect())
		};
		let mut result = arrays.clone();
		result.vertex_data = gather(&arrays.vertex_data, VERTEX_FLOAT_COUNT).unwrap_or_default();
		result.index_data = mesh.indices.clone();
		result.uv_data = gather(&arrays.uv_data, 2).unwrap_or_else(|| vec![0.0; mesh.source_vertices.len() * 2]);
		result.uv1_data = mesh.uv1.clone();
		Ok(result)
	}

	//==============================================================================
	/// 도구가 두 번째 UV 를 넣어 새로 쓴 glTF 파일의 이름 읽기. (원래 파일 대신 이것을 SkinnedModel 로 읽는다)
	///
	/// # 인자
	/// - `mesh_name`: 구울 때의 모형 이름. (LightBakeScene::add_mesh_file 의 이름)
	///
	/// # 돌려줌
	/// 구운 폴더 안의 파일 이름. (파일이 이미 두 번째 UV 를 가졌거나 배열로 구운 모형이면 None)
	//==============================================================================
	pub fn read_mesh_file_name(&self, mesh_name: &str) -> Option<&str> {
		self.mesh_list.iter().find(|mesh| mesh.name == mesh_name).and_then(|mesh| mesh.file_name.as_deref())
	}
}
