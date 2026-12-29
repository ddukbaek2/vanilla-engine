//==============================================================================
//! VRM 툰 재질(MToon)의 그리기 꼴 묶음. (vanilla.js graphics3d/toon/mtoonmaterialset.js, 재질 범위마다의 그리기 꼴과 그것이 쓰는 텍스처, 재질마다의 빛 묶음을 쥔다)
//! - read_glb_arrays_with_mtoon 으로 읽은 재질 범위를 받는다. MToon 이 아닌 범위는 바탕 텍스처와 빛남 텍스처만 더한다.
//! - 그리기 꼴은 get_draw_options_list 가 재질 범위의 차례로 준다. 그대로 ToonRenderer::draw_mesh 나 DrawQueue3D::add_mesh 에 주고, 뼈대가 있으면 joint_matrices 를, 표정이 있으면 morph_weights 를 더해 쓴다.
//! - 뼈대 모형(SkinnedModel)은 load_for_skinned_model 로 지어 get_drawable_options_list 를 DrawQueue3D::add_skinned_model 이나 ToonRenderer::draw_skinned_model 의 드로어블마다의 꼴로 준다.
//! - 그늘 띠와 림과 바탕빛 고르기는 재질마다 달라 빛 묶음(ToonLightSet)을 재질마다 하나 둔다. 값은 렌더러의 기본 빛 묶음에서 베껴 온다.
//!   기본 빛을 고치면 update 를 부른 뒤부터 따라간다. (판 번호가 같으면 베끼지 않는다) 그림자는 렌더러의 기본 빛 묶음 것을 받는다.
//! - 텍스처 흐름(uvAnimationScroll)은 update 가 uv_transform 의 옮김으로, 돌림(uvAnimationRotation)과 마스크는 ToonMaterial 의 uv_motion 으로 건다.
//! - 원본은 렌더러를 쥐고 그림을 비동기로 푼다. 러스트는 렌더러와 GL 을 부를 때마다 받고 그 자리에서 푼다.
//!
//! # 예제
//! VRM 의 툰 재질로 그리기
//! ```rust,no_run
//! use vanilla::{read_glb_arrays_with_mtoon, Camera3D, DrawQueue3D, Matrix4, MtoonMaterialSet, ToonRenderer, Vector3};
//!
//! fn draw_model(gl: &vanilla::GlContext, bytes: &[u8]) -> Result<(), String> {
//! 	let mut renderer = ToonRenderer::new(gl)?;
//! 	let mesh_arrays = read_glb_arrays_with_mtoon(bytes, None, Some(renderer.get_color_space()), None)?;
//! 	let mesh = renderer.create_mesh(gl, &mesh_arrays.arrays).ok_or("mesh failed")?;
//! 	let mut material_set = MtoonMaterialSet::load(gl, &renderer, bytes, &mesh_arrays.material_ranges)?;
//! 	let mut camera = Camera3D::new();
//! 	camera.set_perspective(0.8, 0.1, 100.0);
//! 	camera.look_at(Vector3::create(0.0, 1.5, 4.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
//! 	material_set.update(&renderer, 1.0 / 60.0);
//! 	material_set.update_screen_outline(4.0, 0.8);
//! 	let mut queue = DrawQueue3D::new();
//! 	for draw_options in material_set.get_draw_options_list() {
//! 		queue.add_mesh(&mesh, &Matrix4::create_identity(), draw_options);
//! 	}
//! 	queue.draw(gl, &mut renderer, &camera);
//! 	drop(queue);
//! 	material_set.destroy(gl, &renderer);
//! 	Ok(())
//! }
//! ```
//!
//! VRM 을 뼈대 모형으로 그리기
//! ```rust,no_run
//! use vanilla::{Camera3D, DrawQueue3D, Matrix4, MtoonMaterialSet, SkinnedModel, ToonDrawOptions, ToonRenderer, Vector3};
//!
//! fn draw_skinned_model(gl: &vanilla::GlContext, bytes: &[u8]) -> Result<(), String> {
//! 	let mut renderer = ToonRenderer::new(gl)?;
//! 	let mut skinned_model = SkinnedModel::load_from_bytes_with_mtoon(gl, bytes, None, renderer.get_color_space())?;
//! 	let mut material_set = MtoonMaterialSet::load_for_skinned_model(gl, &renderer, bytes)?;
//! 	let mut camera = Camera3D::new();
//! 	camera.set_perspective(0.8, 0.1, 100.0);
//! 	camera.look_at(Vector3::create(0.0, 1.5, 4.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
//! 	skinned_model.update(1.0 / 60.0);
//! 	material_set.update(&renderer, 1.0 / 60.0);
//! 	let drawable_options_list = material_set.get_drawable_options_list();
//! 	let mut queue = DrawQueue3D::new();
//! 	queue.add_skinned_model(&skinned_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &drawable_options_list);
//! 	queue.draw(gl, &mut renderer, &camera);
//! 	drop(queue);
//! 	drop(drawable_options_list);
//! 	material_set.destroy(gl, &renderer);
//! 	skinned_model.destroy(gl);
//! 	Ok(())
//! }
//! ```
//==============================================================================
use std::collections::HashMap;
use std::f64::consts::PI;

use crate::core::graphic::GlTexture;
use crate::core::glcontext::GlContext;
use crate::graphics3d::skinnedmodelmesh::{DrawableKey3D, DrawableOptions3D};
use crate::graphics3d::toon::glbmeshreader::{decode_glb_image, read_glb_drawable_ranges, read_glb_images, read_vertex_base_color};
use crate::graphics3d::toon::meshbuilder::ToonMaterialRange;
use crate::graphics3d::toon::mtoonmaterial::{apply_mtoon_ambient_light, apply_mtoon_light_response, encode_mtoon_color, is_color_given, is_mtoon_outlined, multiply_mtoon_pixels, pack_mtoon_mask_pixels, read_mtoon_outline_width_pixels, resolve_mtoon_shade, MtoonDescription, MtoonMaterialRange, MtoonOutlineWidthMode, MtoonPixels, MtoonTexture};
use crate::graphics3d::toon::toonlightset::ToonLightSet;
use crate::graphics3d::toon::toonmaterial::{ToonMaterial, ToonMaterialChunks};
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer, ToonTextureOptions};
use crate::graphics3d::toon::toonuvmotion::ToonUvMotion;

/// 그림 차례마다의 풀어 낸 그림.
type DecodedImageTable = HashMap<usize, MtoonPixels>;

//==============================================================================
/// 재질 범위 하나의 그리기 꼴.
//==============================================================================
#[derive(Debug)]
struct MtoonDrawEntry {
	/// 빛 묶음을 뺀 그리기 꼴.
	draw_options: ToonDrawOptions<'static>,
	/// 빛 묶음의 자리. (light_list 의 차례, MToon 이 아니면 None)
	light_position: Option<usize>,
	/// 1 초의 UV 흐름. (motion 이 있으면 그것이 건다)
	scroll_speed: [f64; 2],
	/// 돌거나 움직임 마스크가 있는 텍스처의 움직임. (없으면 None)
	motion: Option<MtoonMotionEntry>,
	/// 바깥선이 화면 비율일 때 더 굵어지지 않는 거리. (화면 비율이 아니면 None)
	maximum_outline_distance: Option<f64>,
}

//==============================================================================
/// 돌거나 움직임 마스크가 있는 꼴 하나의 움직임. (원본 #movedList 의 원소)
//==============================================================================
#[derive(Debug)]
struct MtoonMotionEntry {
	/// 움직임을 든 툰 재질. (묶음의 재질을 베낀 것이라 프로그램을 같이 쓴다)
	material: ToonMaterial,
	/// 지금의 움직임.
	uv_motion: ToonUvMotion,
	/// 1 초에 도는 각.
	rotation_speed: f64,
	/// 흐른 다음 도는지.
	is_scrolled_first: bool,
	/// 지금까지 흐른 것.
	scroll: [f64; 2],
}

impl MtoonMotionEntry {
	//==============================================================================
	/// 움직이고 uv_transform 의 옮김을 돌려준다. (원본 updateUvMotion)
	/// - 마스크가 없으면 각은 한 바퀴, 돌림 다음에 걸리는 흐름은 되풀이 하나 안에 둔다. 마스크를 곱하는 값은 접으면 0 과 1 사이인 곳이 튀어 접지 않는다.
	/// - 흐른 다음 도는 것(0.x)은 돌린 흐름을 옮김으로 준다. (마스크가 있으면 돌림 다음에 흐르는 차례다)
	//==============================================================================
	fn advance(&mut self, scroll_speed: [f64; 2], delta_time: f64) -> [f64; 2] {
		let is_masked = self.uv_motion.mask_texture.is_some();
		let is_rotated_first = is_masked || !self.is_scrolled_first;
		let rotation = self.uv_motion.rotation + self.rotation_speed * delta_time;
		self.uv_motion.rotation = if is_masked { rotation } else { rotation % (PI * 2.0) };
		for axis in 0..2 {
			let value = self.scroll[axis] + scroll_speed[axis] * delta_time;
			self.scroll[axis] = if is_masked || !is_rotated_first { value } else { value % 1.0 };
		}
		self.material.set_uv_motion(Some(self.uv_motion));
		let (sine, cosine) = if is_rotated_first { (0.0, 1.0) } else { self.uv_motion.rotation.sin_cos() };
		[cosine * self.scroll[0] + sine * self.scroll[1], cosine * self.scroll[1] - sine * self.scroll[0]]
	}
}

//==============================================================================
/// 재질 하나의 빛 묶음.
//==============================================================================
#[derive(Debug)]
struct MtoonLightEntry {
	/// 재질 차례.
	material_index: Option<usize>,
	/// 빛 묶음.
	light_set: ToonLightSet,
	/// 재질의 서술.
	description: MtoonDescription,
}

//==============================================================================
/// VRM 툰 재질(MToon)의 그리기 꼴 묶음. (머리말 참고)
///
/// # 예제
/// 뼈대 자세를 걸어 그리기
/// ```rust,no_run
/// use vanilla::{write_skin_pose, DrawQueue3D, Matrix4, MtoonMaterialSet, ToonDrawOptions, ToonMesh, ToonSkeleton};
///
/// fn add_character<'a>(queue: &mut DrawQueue3D<'a>, mesh: &'a ToonMesh, material_set: &'a MtoonMaterialSet, skeleton: &ToonSkeleton, joint_matrices: &'a mut Vec<f32>, time: f64) {
/// 	joint_matrices.resize(skeleton.joints.len() * 16, 0.0);
/// 	write_skin_pose(skeleton, "Idle", time, joint_matrices, None, None, None);
/// 	let joint_matrices: &'a [f32] = joint_matrices;
/// 	for draw_options in material_set.get_draw_options_list() {
/// 		queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions { joint_matrices: Some(joint_matrices), ..draw_options });
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Debug, Default)]
pub struct MtoonMaterialSet {
	/// 재질 범위와 같은 차례의 그리기 꼴.
	draw_list: Vec<MtoonDrawEntry>,
	/// 재질마다의 빛 묶음.
	light_list: Vec<MtoonLightEntry>,
	/// 지은 텍스처. (쓰임과 그림 차례로 지은 이름마다)
	texture_table: HashMap<String, GlTexture>,
	/// 마지막으로 베낀 장면 빛의 판 번호. (빛, 환경)
	environment_key: Option<(u64, u64)>,
	/// 마지막으로 베낀 빛 반응의 판 번호.
	response_version: Option<u64>,
	/// 조각이 없는 툰 재질. (움직이는 재질은 이것을 베낀 것에 움직임을 담는다, 처음 쓸 때 짓는다)
	toon_material: Option<ToonMaterial>,
	/// 뼈대 모형의 드로어블마다의 묶음인지. (모든 꼴에 툰 재질을 담아 드로어블을 툰으로 그리게 한다, load_for_skinned_model)
	is_for_skinned_model: bool,
}

//==============================================================================
/// 텍스처를 짓는 데 쓰는 것 묶음.
//==============================================================================
struct TextureSource<'a> {
	gl: &'a GlContext,
	renderer: &'a ToonRenderer,
	decoded_images: DecodedImageTable,
}

impl TextureSource<'_> {
	//==============================================================================
	/// 텍스처가 가리키는 풀어 낸 그림. (없으면 None)
	//==============================================================================
	fn read_pixels(&self, texture: Option<MtoonTexture>) -> Option<(MtoonTexture, &MtoonPixels)> {
		let texture = texture?;
		Some((texture, self.decoded_images.get(&texture.image_index)?))
	}

	//==============================================================================
	/// 화소를 텍스처로 올리기.
	//==============================================================================
	fn create_texture(&self, pixels: &MtoonPixels, texture_options: ToonTextureOptions) -> Result<GlTexture, String> {
		self.renderer.create_texture(self.gl, pixels.width, pixels.height, &pixels.data, texture_options)
	}
}

impl MtoonMaterialSet {
	//==============================================================================
	/// 재질 범위의 텍스처와 빛 묶음을 지어 묶음 하나로. (쓰는 그림만 푼다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러.
	/// - `bytes`: GLB 파일 전체. (재질 범위를 읽은 것)
	/// - `material_ranges`: read_glb_arrays_with_mtoon 이나 read_glb_node_arrays_with_mtoon 으로 읽은 재질 범위.
	///
	/// # 돌려줌
	/// 지은 묶음. (다 쓰면 destroy) GLB 가 아니거나 그림을 풀지 못하거나 텍스처를 짓지 못하면 Err(까닭 글).
	//==============================================================================
	pub fn load(gl: &GlContext, renderer: &ToonRenderer, bytes: &[u8], material_ranges: &[MtoonMaterialRange]) -> Result<MtoonMaterialSet, String> {
		let images = read_glb_images(bytes)?;
		let mut decoded_images = DecodedImageTable::new();
		for image_index in material_ranges.iter().flat_map(read_image_indices) {
			let Some(image) = images.get(image_index).filter(|image| !image.data.is_empty() && !decoded_images.contains_key(&image_index)) else {
				continue;
			};
			let (width, height, data) = decode_glb_image(image)?;
			decoded_images.insert(image_index, MtoonPixels { width, height, data });
		}
		let source = TextureSource { gl, renderer, decoded_images };
		let mut material_set = MtoonMaterialSet::default();
		for material_range in material_ranges.iter() {
			if let Err(message) = material_set.add_material_range(&source, material_range) {
				material_set.destroy(gl, renderer);
				return Err(message);
			}
		}
		material_set.update_lights(renderer);
		Ok(material_set)
	}

	//==============================================================================
	/// 뼈대 모형(SkinnedModel)의 드로어블마다의 묶음. (재질 범위를 따로 읽지 않아도 된다, 원본 loadForSkinnedModel)
	/// - 드로어블마다의 꼴은 get_drawable_options_list 로 받는다. 드로어블은 저마다 제 모형이라 번호 범위가 없고, 바탕색은 tint_color 에, 툰으로 그리게 하는 ToonMaterial 은 material 에 담아 둔다.
	/// - 바깥선은 모형도 MToon 을 따라 읽어야 나온다. (SkinnedModel::load_from_bytes_with_mtoon, 그렇게 읽지 않은 모형에는 껍데기가 없어 몸만 그린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러.
	/// - `bytes`: GLB 파일 전체. (모형을 읽은 것)
	///
	/// # 돌려줌
	/// 지은 묶음. (다 쓰면 destroy) GLB 가 아니거나 그림을 풀지 못하거나 텍스처를 짓지 못하면 Err(까닭 글).
	//==============================================================================
	pub fn load_for_skinned_model(gl: &GlContext, renderer: &ToonRenderer, bytes: &[u8]) -> Result<MtoonMaterialSet, String> {
		let color_space = renderer.get_color_space();
		let material_ranges = read_glb_drawable_ranges(bytes, color_space)?;
		let mut material_set = MtoonMaterialSet::load(gl, renderer, bytes, &material_ranges)?;
		for (draw_entry, material_range) in material_set.draw_list.iter_mut().zip(material_ranges.iter()) {
			let [red, green, blue] = read_vertex_base_color(material_range.material_range.base_color_factor, color_space);
			draw_entry.draw_options.tint_color = [red, green, blue, 1.0];
		}
		material_set.read_toon_material();
		material_set.is_for_skinned_model = true;
		Ok(material_set)
	}

	//==============================================================================
	/// 조각이 없는 툰 재질 읽기. (없으면 짓는다)
	//==============================================================================
	fn read_toon_material(&mut self) -> &ToonMaterial {
		self.toon_material.get_or_insert_with(|| ToonMaterial::new(ToonMaterialChunks { name: String::from("mtoon"), ..ToonMaterialChunks::default() }))
	}

	//==============================================================================
	/// 재질 범위 하나의 그리기 꼴 짓기.
	//==============================================================================
	fn add_material_range(&mut self, source: &TextureSource, range: &MtoonMaterialRange) -> Result<(), String> {
		let material_range = &range.material_range;
		let mut draw_options = range.draw_options.read_draw_options();
		let Some(mtoon) = range.mtoon.as_ref() else {
			self.add_plain_textures(source, &mut draw_options, material_range)?;
			self.draw_list.push(MtoonDrawEntry { draw_options, light_position: None, scroll_speed: [0.0; 2], motion: None, maximum_outline_distance: None });
			return Ok(());
		};
		self.add_mtoon_textures(source, &mut draw_options, mtoon)?;
		let light_position = match self.light_list.iter().position(|light_entry| light_entry.material_index == material_range.material_index) {
			Some(light_position) => {
				light_position
			}
			None => {
				let mut light_set = source.renderer.create_light_set();
				apply_mtoon_light_response(light_set.get_light_response_mut(), mtoon);
				self.light_list.push(MtoonLightEntry { material_index: material_range.material_index, light_set, description: mtoon.clone() });
				self.light_list.len() - 1
			}
		};
		let is_screen_outlined = is_mtoon_outlined(mtoon) && mtoon.outline_width_mode == MtoonOutlineWidthMode::ScreenCoordinates;
		let maximum_outline_distance = if is_screen_outlined { Some(mtoon.outline_scaled_max_distance.unwrap_or(f64::INFINITY)) } else { None };
		let mut motion = None;
		if let Some(mtoon_motion) = mtoon.uv_motion {
			let uv_motion = ToonUvMotion { rotation: 0.0, pivot: mtoon_motion.pivot, axes: mtoon_motion.axes, mask_texture: self.read_uv_motion_mask_texture(source, mtoon)? };
			let mut material = self.read_toon_material().clone();
			material.set_uv_motion(Some(uv_motion));
			motion = Some(MtoonMotionEntry { material, uv_motion, rotation_speed: mtoon.uv_animation_rotation_speed_factor, is_scrolled_first: mtoon_motion.is_scrolled_first, scroll: [0.0; 2] });
		}
		self.draw_list.push(MtoonDrawEntry { draw_options, light_position: Some(light_position), scroll_speed: mtoon.uv_scroll_speed, motion, maximum_outline_distance });
		Ok(())
	}

	//==============================================================================
	/// MToon 이 아닌 재질의 텍스처. (바탕색과 빛남)
	//==============================================================================
	fn add_plain_textures(&mut self, source: &TextureSource, draw_options: &mut ToonDrawOptions<'static>, material_range: &ToonMaterialRange) -> Result<(), String> {
		let create_reference = |image_index: Option<usize>| -> Option<MtoonTexture> { image_index.map(|image_index| MtoonTexture { image_index, ..MtoonTexture::default() }) };
		draw_options.base_color_texture = self.read_image_texture(source, create_reference(material_range.base_color_image), true)?;
		draw_options.emissive_texture = self.read_image_texture(source, create_reference(material_range.emissive_image), true)?;
		// 드로어블(번호 범위가 없는 것)은 꼭짓점에 구운 빛남이 없어 그림이 없어도 색을 건다.
		if draw_options.emissive_texture.is_some() || (material_range.index_count == 0 && is_color_given(material_range.emissive_factor)) {
			draw_options.emissive_color = encode_mtoon_color(material_range.emissive_factor, source.renderer.get_color_space());
		}
		Ok(())
	}

	//==============================================================================
	/// MToon 의 텍스처. (그늘 색과 매트캡은 색을 곱해 굽고, 림 곱과 그늘 자리는 마스크 한 장으로, 굵기는 R 로 옮긴다)
	//==============================================================================
	fn add_mtoon_textures(&mut self, source: &TextureSource, draw_options: &mut ToonDrawOptions<'static>, mtoon: &MtoonDescription) -> Result<(), String> {
		draw_options.base_color_texture = self.read_image_texture(source, mtoon.base_color_texture, true)?;
		draw_options.shade_color_texture = self.read_shade_texture(source, mtoon)?;
		draw_options.normal_texture = self.read_image_texture(source, mtoon.normal_texture, false)?;
		// 매트캡은 되풀이하지 않는다.
		let matcap_texture = mtoon.matcap_texture.map(|texture| MtoonTexture { is_repeated: false, ..texture });
		draw_options.matcap_texture = self.read_factored_texture(source, matcap_texture, mtoon.matcap_factor)?;
		draw_options.mask_texture = self.read_mask_texture(source, mtoon)?;
		draw_options.outline_width_texture = self.read_outline_width_texture(source, mtoon)?;
		// 빛남 색이 검으면 그림이 있어도 빛나지 않는다.
		if is_color_given(mtoon.emissive_factor) {
			draw_options.emissive_texture = self.read_image_texture(source, mtoon.emissive_texture, true)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 이름으로 텍스처 찾기. (없으면 지어 담는다, 같은 그림을 여러 재질이 같이 쓴다)
	//==============================================================================
	fn read_cached_texture(&mut self, key: String, create_event: impl FnOnce() -> Result<GlTexture, String>) -> Result<Option<GlTexture>, String> {
		if let Some(texture) = self.texture_table.get(&key) {
			return Ok(Some(*texture));
		}
		let texture = create_event()?;
		self.texture_table.insert(key, texture);
		Ok(Some(texture))
	}

	//==============================================================================
	/// 그림 그대로의 텍스처. (is_color_data 는 색이면 true, 노멀 같은 자료면 false, 그림이 없으면 None)
	//==============================================================================
	fn read_image_texture(&mut self, source: &TextureSource, texture: Option<MtoonTexture>, is_color_data: bool) -> Result<Option<GlTexture>, String> {
		let Some((texture, pixels)) = source.read_pixels(texture) else {
			return Ok(None);
		};
		let key = format!("image {} {} {} {}", texture.image_index, texture.is_repeated, texture.is_filtered, is_color_data);
		self.read_cached_texture(key, || source.create_texture(pixels, ToonTextureOptions { is_repeated: texture.is_repeated, is_filtered: texture.is_filtered, is_color_data, ..ToonTextureOptions::default() }))
	}

	//==============================================================================
	/// 그림에 선형 색을 곱해 구운 텍스처. (흰색이면 그림 그대로)
	//==============================================================================
	fn read_factored_texture(&mut self, source: &TextureSource, texture: Option<MtoonTexture>, factor: [f64; 3]) -> Result<Option<GlTexture>, String> {
		if factor == [1.0; 3] {
			return self.read_image_texture(source, texture, true);
		}
		let Some((texture, pixels)) = source.read_pixels(texture) else {
			return Ok(None);
		};
		let key = format!("factor {} {} {} {:?}", texture.image_index, texture.is_repeated, texture.is_filtered, factor);
		self.read_cached_texture(key, || {
			let factored_pixels = multiply_mtoon_pixels(pixels, factor, source.renderer.get_color_space());
			source.create_texture(&factored_pixels, ToonTextureOptions { is_repeated: texture.is_repeated, is_filtered: texture.is_filtered, ..ToonTextureOptions::default() })
		})
	}

	//==============================================================================
	/// 그늘 색 텍스처. (램프의 바닥 칸으로 낼 수 있으면 None, 그늘 그림이 없으면 그늘 색 한 화소)
	//==============================================================================
	fn read_shade_texture(&mut self, source: &TextureSource, mtoon: &MtoonDescription) -> Result<Option<GlTexture>, String> {
		let shade = resolve_mtoon_shade(mtoon);
		if !shade.is_texture_used {
			return Ok(None);
		}
		if let Some(shade_texture) = self.read_factored_texture(source, mtoon.shade_multiply_texture, shade.texture_factor)? {
			return Ok(Some(shade_texture));
		}
		self.read_cached_texture(format!("color {:?}", shade.texture_factor), || {
			let white_pixels = MtoonPixels { width: 1, height: 1, data: vec![255; 4] };
			let color_pixels = multiply_mtoon_pixels(&white_pixels, shade.texture_factor, source.renderer.get_color_space());
			source.create_texture(&color_pixels, ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })
		})
	}

	//==============================================================================
	/// 림 곱과 그늘 자리를 담은 마스크 텍스처. (둘 다 없으면 None, 림도 매트캡도 없는 재질의 림 곱은 넣지 않는다)
	//==============================================================================
	fn read_mask_texture(&mut self, source: &TextureSource, mtoon: &MtoonDescription) -> Result<Option<GlTexture>, String> {
		let is_matcap_multiplied = mtoon.is_matcap_rim_multiplied;
		let is_rim_used = (mtoon.matcap_texture.is_some() && is_matcap_multiplied) || is_color_given(mtoon.parametric_rim_color_factor);
		let rim_source = if is_rim_used { source.read_pixels(mtoon.rim_multiply_texture) } else { None };
		let shift_source = source.read_pixels(mtoon.shading_shift_texture);
		let Some((sampler, _)) = shift_source.or(rim_source) else {
			return Ok(None);
		};
		let read_index = |mask_source: Option<(MtoonTexture, &MtoonPixels)>| -> Option<usize> { mask_source.map(|(texture, _)| texture.image_index) };
		let key = format!("mask {:?} {:?} {} {} {} {}", read_index(rim_source), read_index(shift_source), mtoon.shading_shift_texture_scale < 0.0, is_matcap_multiplied, sampler.is_repeated, sampler.is_filtered);
		self.read_cached_texture(key, || {
			let mask_pixels = pack_mtoon_mask_pixels(rim_source.map(|(_, pixels)| pixels), shift_source.map(|(_, pixels)| pixels), mtoon.shading_shift_texture_scale, source.renderer.get_color_space(), is_matcap_multiplied).ok_or_else(|| String::from("마스크 그림이 비었다."))?;
			source.create_texture(&mask_pixels, ToonTextureOptions { is_repeated: sampler.is_repeated, is_filtered: sampler.is_filtered, is_color_data: false, ..ToonTextureOptions::default() })
		})
	}

	//==============================================================================
	/// 바깥선 굵기 텍스처. (바깥선이 없는 재질은 None)
	//==============================================================================
	fn read_outline_width_texture(&mut self, source: &TextureSource, mtoon: &MtoonDescription) -> Result<Option<GlTexture>, String> {
		let Some((texture, pixels)) = source.read_pixels(mtoon.outline_width_multiply_texture).filter(|_| is_mtoon_outlined(mtoon)) else {
			return Ok(None);
		};
		let key = format!("outline {} {} {} {}", texture.image_index, mtoon.outline_width_channel, texture.is_repeated, texture.is_filtered);
		self.read_cached_texture(key, || {
			let width_pixels = read_mtoon_outline_width_pixels(pixels, mtoon.outline_width_channel);
			source.create_texture(&width_pixels, ToonTextureOptions { is_repeated: texture.is_repeated, is_filtered: texture.is_filtered, is_color_data: false, ..ToonTextureOptions::default() })
		})
	}

	//==============================================================================
	/// 움직임 마스크 텍스처. (움직이지 않거나 마스크가 없는 재질은 None)
	//==============================================================================
	fn read_uv_motion_mask_texture(&mut self, source: &TextureSource, mtoon: &MtoonDescription) -> Result<Option<GlTexture>, String> {
		let Some((texture, pixels)) = source.read_pixels(mtoon.uv_animation_mask_texture) else {
			return Ok(None);
		};
		let key = format!("motion {} {} {} {}", texture.image_index, mtoon.uv_animation_mask_channel, texture.is_repeated, texture.is_filtered);
		self.read_cached_texture(key, || {
			let mask_pixels = read_mtoon_outline_width_pixels(pixels, mtoon.uv_animation_mask_channel);
			source.create_texture(&mask_pixels, ToonTextureOptions { is_repeated: texture.is_repeated, is_filtered: texture.is_filtered, is_color_data: false, ..ToonTextureOptions::default() })
		})
	}

	//==============================================================================
	/// 그리기 꼴 목록 반환. (원본 getDrawOptionsList, 원본은 늘 같은 객체를 주고 러스트는 부를 때마다 지금 값을 담아 준다)
	///
	/// # 돌려줌
	/// load 에 준 재질 범위와 같은 차례의 그리기 꼴. (빛 묶음을 이 묶음에서 빌린다, 더할 칸은 ToonDrawOptions { joint_matrices, ..draw_options })
	//==============================================================================
	pub fn get_draw_options_list(&self) -> Vec<ToonDrawOptions<'_>> {
		self.draw_list.iter().map(|draw_entry| {
			let mut draw_options: ToonDrawOptions<'_> = draw_entry.draw_options;
			draw_options.light_set = draw_entry.light_position.map(|light_position| &self.light_list[light_position].light_set);
			let toon_material = self.toon_material.as_ref().filter(|_| self.is_for_skinned_model);
			draw_options.material = draw_entry.motion.as_ref().map(|motion| &motion.material).or(toon_material);
			draw_options
		}).collect()
	}

	//==============================================================================
	/// 드로어블 하나의 그리기 꼴에서 빌리지 않는 값. (3D 씬이 물체의 값을 얹어 둔다, 빛과 재질과 움직임은 write_scene_draw_options 가 그릴 때 채운다)
	//==============================================================================
	pub(crate) fn read_static_draw_options(&self, drawable_index: usize) -> ToonDrawOptions<'static> {
		self.draw_list.get(drawable_index).map(|draw_entry| draw_entry.draw_options).unwrap_or_default()
	}

	//==============================================================================
	/// 씬이 둔 그리기 꼴에 지금의 빛과 재질, 텍스처의 움직임, 화면 비율 바깥선의 굵기 채우기.
	///
	/// # 인자
	/// - `drawable_index`: 드로어블의 번호.
	/// - `draw_options`: read_static_draw_options 에 물체의 값을 얹은 것.
	/// - `is_uv_transform_given`: 물체가 텍스처의 옮김을 정했는지. (정했으면 그대로 둔다)
	/// - `outline_view`: 카메라에서 모형까지의 거리와 세로 시야각. (update_screen_outline 의 인자)
	//==============================================================================
	pub(crate) fn write_scene_draw_options<'a>(&'a self, drawable_index: usize, draw_options: ToonDrawOptions<'a>, is_uv_transform_given: bool, outline_view: Option<(f64, f64)>) -> ToonDrawOptions<'a> {
		let mut draw_options = draw_options;
		let Some(draw_entry) = self.draw_list.get(drawable_index) else {
			return draw_options;
		};
		draw_options.light_set = draw_entry.light_position.map(|light_position| &self.light_list[light_position].light_set);
		draw_options.material = draw_entry.motion.as_ref().map(|motion| &motion.material).or(self.toon_material.as_ref());
		if !is_uv_transform_given {
			draw_options.uv_transform = draw_entry.draw_options.uv_transform;
		}
		if let (Some(maximum_distance), Some((distance, field_of_view))) = (draw_entry.maximum_outline_distance, outline_view) {
			draw_options.outline_width_scale = read_screen_outline_scale(distance, maximum_distance, field_of_view);
		}
		draw_options
	}

	//==============================================================================
	/// 뼈대 모형의 드로어블마다의 꼴 반환. (load_for_skinned_model 로 지은 묶음의 것, 원본 getDrawableOptionsList)
	///
	/// # 돌려줌
	/// DrawQueue3D::add_skinned_model 과 ToonRenderer::draw_skinned_model 의 drawable_options_list. (get_draw_options_list 와 같은 값이라 update 와 update_screen_outline 이 그대로 걸린다)
	//==============================================================================
	pub fn get_drawable_options_list(&self) -> Vec<DrawableOptions3D<'_>> {
		self.get_draw_options_list().into_iter().enumerate().map(|(drawable_index, options)| DrawableOptions3D { drawable: DrawableKey3D::Index(drawable_index), options }).collect()
	}

	//==============================================================================
	/// 갱신. (흐르고 도는 텍스처를 움직이고 렌더러의 기본 빛을 따라간다, 기본 빛을 고친 뒤 그리기 전에 프레임마다 한 번)
	///
	/// # 인자
	/// - `renderer`: 기본 빛을 읽을 렌더러. (load 에 준 것)
	/// - `delta_time`: 앞 갱신에서 지난 시간. (초)
	//==============================================================================
	pub fn update(&mut self, renderer: &ToonRenderer, delta_time: f64) {
		for draw_entry in self.draw_list.iter_mut() {
			if let Some(motion) = draw_entry.motion.as_mut() {
				[draw_entry.draw_options.uv_transform[0], draw_entry.draw_options.uv_transform[1]] = motion.advance(draw_entry.scroll_speed, delta_time);
				continue;
			}
			for axis in 0..2 {
				// 되풀이 하나 안에 두어 오래 돌려도 자리의 정밀도를 잃지 않는다.
				let offset = &mut draw_entry.draw_options.uv_transform[axis];
				*offset = (*offset + draw_entry.scroll_speed[axis] * delta_time) % 1.0;
			}
		}
		self.update_lights(renderer);
	}

	//==============================================================================
	/// 재질마다의 빛 묶음을 렌더러의 기본 빛에 맞추기. (판 번호가 바뀌었을 때만)
	//==============================================================================
	fn update_lights(&mut self, renderer: &ToonRenderer) {
		let scene_light_set = renderer.get_light_set();
		let scene_environment = scene_light_set.get_light_environment();
		let scene_response = scene_light_set.get_light_response();
		let environment_key = Some((scene_environment.get_version(), scene_environment.get_environment_version()));
		let response_version = Some(scene_response.get_version());
		if environment_key != self.environment_key {
			for light_entry in self.light_list.iter_mut() {
				let light_environment = light_entry.light_set.get_light_environment_mut();
				light_environment.copy_from(scene_environment);
				apply_mtoon_ambient_light(light_environment, &light_entry.description);
			}
			self.environment_key = environment_key;
		}
		if response_version != self.response_version {
			for light_entry in self.light_list.iter_mut() {
				let light_response = light_entry.light_set.get_light_response_mut();
				light_response.set_light_model(scene_response.get_light_model());
				light_response.set_light_intensity_limited(scene_response.is_light_intensity_limited());
				light_response.set_environment_diffuse(scene_response.is_environment_diffuse());
				light_response.set_light_probe_diffuse(scene_response.is_light_probe_diffuse());
				light_response.set_lightmap_diffuse(scene_response.is_lightmap_diffuse());
			}
			self.response_version = response_version;
		}
	}

	//==============================================================================
	/// 화면 비율 바깥선의 굵기 맞추기. (outline_width_mode 가 ScreenCoordinates 인 재질만, 모형 하나에 거리 하나)
	/// - 껍데기는 비율을 그대로 길이로 지었다. 그 거리에서 화면 높이에 드는 길이를 배로 준다. 모형 안의 앞뒤는 거리가 달라도 같은 굵기다.
	/// - VRM 0.x 의 재질은 _OutlineScaledMaxDistance 보다 멀면 그 거리의 길이로 멈춰 멀수록 가늘어진다.
	///
	/// # 인자
	/// - `distance`: 카메라에서 모형까지의 거리. (모형을 키워 그리면 그 배로 나눈 값)
	/// - `field_of_view`: 세로 시야각. (라디안)
	//==============================================================================
	pub fn update_screen_outline(&mut self, distance: f64, field_of_view: f64) {
		for draw_entry in self.draw_list.iter_mut() {
			if let Some(maximum_distance) = draw_entry.maximum_outline_distance {
				draw_entry.draw_options.outline_width_scale = read_screen_outline_scale(distance, maximum_distance, field_of_view);
			}
		}
	}

	//==============================================================================
	/// 지은 텍스처와 이 묶음의 재질로 지은 프로그램 지우기. (그리기 꼴은 더 쓰지 않는다, 프로그램은 렌더러가 다음 프레임을 시작할 때 지운다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: load 에 준 렌더러.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext, renderer: &ToonRenderer) {
		for (_, texture) in self.texture_table.drain() {
			renderer.delete_texture(gl, texture);
		}
		if let Some(toon_material) = self.toon_material.take() {
			renderer.release_material(&toon_material); // 움직이는 재질도 이것을 베낀 것이라 번호가 같다.
		}
		self.light_list.clear();
		self.draw_list.clear();
	}
}

//==============================================================================
/// 화면 비율 바깥선의 굵기의 배. (그 거리에서 화면 높이에 드는 길이)
//==============================================================================
fn read_screen_outline_scale(distance: f64, maximum_distance: f64, field_of_view: f64) -> f64 {
	2.0 * distance.min(maximum_distance) * (field_of_view / 2.0).tan()
}

//==============================================================================
/// 재질 범위가 쓰는 그림 차례들. (read_glb_images 의 차례)
//==============================================================================
fn read_image_indices(range: &MtoonMaterialRange) -> Vec<usize> {
	let Some(mtoon) = range.mtoon.as_ref() else {
		return [range.material_range.base_color_image, range.material_range.emissive_image].into_iter().flatten().collect();
	};
	let textures = [mtoon.base_color_texture, mtoon.shade_multiply_texture, mtoon.emissive_texture, mtoon.normal_texture, mtoon.shading_shift_texture, mtoon.rim_multiply_texture, mtoon.matcap_texture, mtoon.outline_width_multiply_texture, mtoon.uv_animation_mask_texture];
	textures.into_iter().flatten().map(|texture| texture.image_index).collect()
}
