//==============================================================================
//! 씬의 지형. (물체의 terrain 칸을 Terrain3D 와 TerrainLayerSet 과 지형 재질로 조립한다, Scene3D 가 쥔다, 원본 src/graphics3d/scene3dterrain.js)
//! - 고칠 때는 두 걸음이다. create_plan 이 새로 읽을 그림을 고르고(아무것도 바꾸지 않는다), 그림을 다 읽은 뒤 apply 가 한 번에 건다. 그래서 그림을 읽지 못하면 앞의 모습 그대로다.
//! - 바뀐 것만 다시 짓는다. 레이어의 값은 유니폼만, 그림은 그 레이어의 장만, 레이어 수와 그림 크기는 묶음을, 재질의 갈래는 재질을 다시 짓는다.
//==============================================================================
use crate::graphics3d::litmaterial::LitMaterialOptions;
use crate::graphics3d::scene3ddocument::{read_given, read_terrain_layers};
use crate::graphics3d::scene3dsettings::{read_boolean, read_number, read_text, read_vector};
use crate::graphics3d::terrain3d::{Terrain3D, Terrain3DOptions};
use crate::graphics3d::terraindata::TerrainData;
use crate::graphics3d::terrainlayerset::{TerrainLayer, TerrainLayerImage, TerrainLayerSet, TerrainLayerSetOptions};
use crate::graphics3d::terrainmaterial::{TerrainMaterial, TerrainMaterialOptions, TerrainSurfaceMaterial, TerrainToonMaterial, TerrainToonMaterialOptions};
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use crate::GlContext;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// 풀어 낸 그림. (가로, 세로, 위 줄부터의 RGBA)
pub(crate) type SceneTerrainImage = Rc<(u32, u32, Vec<u8>)>;

//==============================================================================
/// 새로 올릴 그림 한 짝.
//==============================================================================
pub(crate) struct SceneTerrainImageEntry {
	/// 레이어 번호.
	index: usize,
	/// 노멀과 가려짐, 거칠기의 짝인지. (아니면 색과 높이)
	is_detail: bool,
	/// 두 파일과 그 번호.
	key: String,
	/// 읽을 파일. (없으면 None)
	pub(crate) file_list: [Option<String>; 2],
	/// 풀어 낸 그림. (create_plan 은 비워 두고 읽는 쪽이 채운다)
	pub(crate) images: [Option<SceneTerrainImage>; 2],
}

//==============================================================================
/// 문서에 맞출 계획.
//==============================================================================
pub(crate) struct SceneTerrainPlan {
	layer_set_key: String,
	layer_count: usize,
	texture_size: u32,
	pub(crate) image_list: Vec<SceneTerrainImageEntry>,
}

//==============================================================================
/// 씬의 지형 하나. (머리말 참고)
//==============================================================================
pub(crate) struct SceneTerrain {
	/// 씬이 쥔 지형 자료의 열쇠.
	data_key: String,
	data: Rc<RefCell<TerrainData>>,
	terrain: Option<Terrain3D>,
	patch_size: usize,
	layer_set: Option<Rc<TerrainLayerSet>>,
	layer_set_key: String,
	/// 레이어마다 올린 그림. (색과 높이, 노멀과 가려짐)
	image_key_list: Vec<[String; 2]>,
	material: Option<TerrainSurfaceMaterial>,
	material_key: Option<(bool, bool, bool)>,
}

impl SceneTerrain {
	//==============================================================================
	/// 생성. (첫 apply 가 GPU 자원을 짓는다)
	///
	/// # 인자
	/// - `data_key`: 씬이 쥔 지형 자료의 열쇠.
	/// - `data`: 지형 자료.
	//==============================================================================
	pub(crate) fn new(data_key: String, data: Rc<RefCell<TerrainData>>) -> SceneTerrain {
		SceneTerrain { data_key, data, terrain: None, patch_size: 0, layer_set: None, layer_set_key: String::new(), image_key_list: Vec::new(), material: None, material_key: None }
	}

	//==============================================================================
	/// 지형 자료의 열쇠.
	//==============================================================================
	pub(crate) fn get_data_key(&self) -> &str {
		&self.data_key
	}

	//==============================================================================
	/// 지형 자료.
	//==============================================================================
	pub(crate) fn get_data(&self) -> &Rc<RefCell<TerrainData>> {
		&self.data
	}

	//==============================================================================
	/// 그리는 지형. (아직 걸지 않았으면 None)
	//==============================================================================
	pub(crate) fn get_terrain(&self) -> Option<&Terrain3D> {
		self.terrain.as_ref()
	}

	//==============================================================================
	/// 그리는 지형. (고칠 것)
	//==============================================================================
	pub(crate) fn get_terrain_mut(&mut self) -> Option<&mut Terrain3D> {
		self.terrain.as_mut()
	}

	//==============================================================================
	/// 문서에 맞추려면 새로 읽을 그림 고르기. (지금 것은 바꾸지 않는다)
	///
	/// # 인자
	/// - `settings`: 물체의 terrain 칸.
	/// - `read_file_key`: 그림 경로 → 그 파일의 열쇠. (같은 경로의 새 파일은 열쇠가 다르다)
	//==============================================================================
	pub(crate) fn create_plan(&self, settings: &Value, read_file_key: impl Fn(&str) -> String) -> SceneTerrainPlan {
		let layers = read_terrain_layers(settings);
		// 자료의 레이어가 문서보다 많으면 나머지는 흰 레이어다. (묶음에 없는 레이어만 덮은 자리가 없게)
		let layer_count = layers.len().max(self.data.borrow().get_layer_count());
		let mut image_list: Vec<SceneTerrainImageEntry> = Vec::with_capacity(layer_count * 2);
		for index in 0..layer_count {
			let layer = layers.get(index).unwrap_or(&Value::Null);
			for (is_detail, names) in [(false, ["baseColorTexture", "heightTexture"]), (true, ["normalTexture", "occlusionRoughnessTexture"])] {
				let file_list = names.map(|name| read_text(layer, name).map(String::from));
				let key = file_list.iter().map(|file| file.as_deref().map_or(String::new(), &read_file_key)).collect::<Vec<String>>().join("|");
				image_list.push(SceneTerrainImageEntry { index, is_detail, key, file_list, images: [None, None] });
			}
		}
		let has_image = image_list.iter().any(|entry| entry.file_list.iter().any(Option::is_some));
		// 그림이 하나도 없으면 한 화소면 된다.
		let texture_size = read_number(settings, "textureSize").map_or(if has_image { TerrainLayerSetOptions::default().texture_size } else { 1 }, |value| value as u32);
		let layer_set_key = format!("{}|{}|{:?}", layer_count, texture_size, read_number(settings, "anisotropy"));
		let is_layer_set_kept = layer_set_key == self.layer_set_key;
		image_list.retain(|entry| entry.key != if is_layer_set_kept { self.image_key_list[entry.index][usize::from(entry.is_detail)].as_str() } else { "|" });
		SceneTerrainPlan { layer_set_key, layer_count, texture_size, image_list }
	}

	//==============================================================================
	/// 문서의 값 걸기. (계획의 그림은 다 읽은 것이어야 한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러.
	/// - `settings`: 물체의 terrain 칸.
	/// - `plan`: create_plan 의 결과. (images 를 채운 것)
	///
	/// # 돌려줌
	/// GPU 자원을 짓지 못하면 Err(까닭).
	//==============================================================================
	pub(crate) fn apply(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, settings: &Value, plan: &SceneTerrainPlan) -> Result<(), String> {
		let patch_size = read_number(settings, "patchSize").map_or(0, |value| value as usize);
		if self.terrain.is_none() || self.patch_size != patch_size {
			let default_options = Terrain3DOptions::default();
			let mut terrain = Terrain3D::new(gl, &self.data.borrow(), &Terrain3DOptions { patch_size: if patch_size > 0 { patch_size } else { default_options.patch_size }, ..default_options })?;
			if let Some(previous_terrain) = self.terrain.take() {
				let position = previous_terrain.get_position();
				terrain.set_position(position.x, position.y, position.z);
				previous_terrain.destroy(gl);
			}
			terrain.set_material(self.material.clone());
			self.terrain = Some(terrain);
			self.patch_size = patch_size;
		}
		self.apply_layers(gl, renderer, settings, plan)?;
		self.apply_material(gl, renderer, settings);
		if let Some(terrain) = &mut self.terrain {
			terrain.set_pixel_error(read_number(settings, "pixelError").unwrap_or(Terrain3DOptions::default().pixel_error));
		}
		Ok(())
	}

	//==============================================================================
	/// 새 자료로 지형만 짓기. (레이어와 재질은 그대로 이어 쓴다, 아직 걸지 않는다)
	//==============================================================================
	pub(crate) fn create_replaced_terrain(&self, gl: &GlContext, terrain_data: &TerrainData) -> Result<Option<Terrain3D>, String> {
		let Some(previous_terrain) = &self.terrain else {
			return Ok(None);
		};
		let default_options = Terrain3DOptions::default();
		let mut terrain = Terrain3D::new(gl, terrain_data, &Terrain3DOptions { patch_size: if self.patch_size > 0 { self.patch_size } else { default_options.patch_size }, pixel_error: previous_terrain.get_pixel_error(), ..default_options })?;
		let position = previous_terrain.get_position();
		terrain.set_position(position.x, position.y, position.z);
		terrain.set_material(self.material.clone());
		Ok(Some(terrain))
	}

	//==============================================================================
	/// 지은 지형 걸기. (앞의 것은 지운다)
	//==============================================================================
	pub(crate) fn replace_terrain(&mut self, gl: &GlContext, terrain: Terrain3D) {
		if let Some(previous_terrain) = self.terrain.replace(terrain) {
			previous_terrain.destroy(gl);
		}
	}

	//==============================================================================
	/// 레이어의 값과 그림 걸기.
	//==============================================================================
	fn apply_layers(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, settings: &Value, plan: &SceneTerrainPlan) -> Result<(), String> {
		if self.layer_set.is_none() || self.layer_set_key != plan.layer_set_key {
			let default_options = TerrainLayerSetOptions::default();
			let anisotropy = read_number(settings, "anisotropy").map_or(default_options.anisotropy, |value| value as i32);
			let layer_set = Rc::new(TerrainLayerSet::new(gl, renderer, &TerrainLayerSetOptions { layer_count: plan.layer_count, texture_size: plan.texture_size, anisotropy })?);
			self.delete_material(gl, renderer);
			if let Some(previous_layer_set) = self.layer_set.replace(layer_set) {
				previous_layer_set.destroy(gl);
			}
			self.layer_set_key = plan.layer_set_key.clone();
			self.image_key_list = vec![[String::from("|"), String::from("|")]; plan.layer_count];
		}
		let Some(layer_set) = &self.layer_set else {
			return Ok(());
		};
		let layers = read_terrain_layers(settings);
		for index in 0..plan.layer_count {
			let layer_settings = layers.get(index).unwrap_or(&Value::Null);
			let default_layer = TerrainLayer::default();
			let layer = TerrainLayer {
				tile_size: read_number(layer_settings, "tileSize").unwrap_or(default_layer.tile_size),
				color: read_vector(layer_settings, "color").unwrap_or(default_layer.color),
				roughness: read_number(layer_settings, "roughness").unwrap_or(default_layer.roughness),
				metallic: read_number(layer_settings, "metallic").unwrap_or(default_layer.metallic),
				normal_scale: read_number(layer_settings, "normalScale").unwrap_or(default_layer.normal_scale),
			};
			if layer_set.get_layer(index) != Some(layer) {
				layer_set.set_layer(index, &layer);
			}
		}
		for entry in &plan.image_list {
			let [first_image, second_image] = [0, 1].map(|slot| entry.images[slot].as_deref().map(|(width, height, pixels)| TerrainLayerImage { width: *width as usize, height: *height as usize, pixels }));
			if entry.is_detail {
				layer_set.set_layer_detail_images(gl, entry.index, first_image, second_image);
			}
			else {
				layer_set.set_layer_color_images(gl, entry.index, first_image, second_image);
			}
			self.image_key_list[entry.index][usize::from(entry.is_detail)] = entry.key.clone();
		}
		Ok(())
	}

	//==============================================================================
	/// 재질 걸기. (갈래가 바뀌면 다시 짓는다)
	//==============================================================================
	fn apply_material(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, settings: &Value) {
		let Some(layer_set) = self.layer_set.clone() else {
			return;
		};
		let is_toon = read_text(settings, "materialType") == Some("toon");
		let is_triplanar = read_boolean(settings, "isTriplanar") == Some(true);
		let is_height_blended = read_boolean(settings, "isHeightBlended") == Some(true);
		let default_options = TerrainMaterialOptions::default();
		let height_transition = read_number(settings, "heightTransition").unwrap_or(default_options.height_transition);
		let triplanar_sharpness = read_number(settings, "triplanarSharpness").unwrap_or(default_options.triplanar_sharpness);
		let material_key = Some((is_toon, is_triplanar, is_height_blended));
		if self.material.is_none() || self.material_key != material_key {
			self.delete_material(gl, renderer);
			let name = String::from("sceneTerrain");
			let material: TerrainSurfaceMaterial = if is_toon {
				Rc::new(TerrainToonMaterial::new(&layer_set, TerrainToonMaterialOptions { name, is_triplanar, is_height_blended, height_transition, triplanar_sharpness, ..TerrainToonMaterialOptions::default() })).into()
			}
			else {
				Rc::new(TerrainMaterial::new(&layer_set, TerrainMaterialOptions { lit: LitMaterialOptions { name, ..LitMaterialOptions::default() }, is_triplanar, is_height_blended, height_transition, triplanar_sharpness })).into()
			};
			self.material = Some(material.clone());
			self.material_key = material_key;
			if let Some(terrain) = &mut self.terrain {
				terrain.set_material(Some(material));
			}
			return;
		}
		match &self.material {
			Some(TerrainSurfaceMaterial::Lit(material)) => {
				material.set_height_transition(height_transition);
				material.set_triplanar_sharpness(triplanar_sharpness);
			}
			Some(TerrainSurfaceMaterial::Toon(material)) => {
				material.set_height_transition(height_transition);
				material.set_triplanar_sharpness(triplanar_sharpness);
			}
			None => {}
		}
	}

	//==============================================================================
	/// 재질 지우기. (지은 셰이더 프로그램까지)
	//==============================================================================
	fn delete_material(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) {
		if let Some(terrain) = &mut self.terrain {
			terrain.set_material(None);
		}
		match self.material.take() {
			Some(TerrainSurfaceMaterial::Lit(material)) => {
				renderer.delete_mesh_material(gl, &**material);
			}
			Some(TerrainSurfaceMaterial::Toon(material)) => {
				renderer.delete_material(gl, &material);
			}
			None => {}
		}
	}

	//==============================================================================
	/// 파괴. (GPU 자원을 모두 놓는다, 지형 자료는 씬의 것이라 남긴다)
	//==============================================================================
	pub(crate) fn destroy(mut self, gl: &GlContext, renderer: &mut ToonRenderer) {
		self.delete_material(gl, renderer);
		if let Some(terrain) = self.terrain.take() {
			terrain.destroy(gl);
		}
		if let Some(layer_set) = self.layer_set.take() {
			layer_set.destroy(gl);
		}
	}
}

//==============================================================================
/// 지형이 읽을 파일들. (지형 자료와 레이어의 그림)
//==============================================================================
pub(crate) fn list_terrain_files(settings: &Value) -> Vec<String> {
	let mut file_list: Vec<String> = read_text(settings, "file").map(String::from).into_iter().collect();
	for layer in read_terrain_layers(settings) {
		file_list.extend(crate::graphics3d::scene3ddocument::TERRAIN_LAYER_TEXTURE_NAME_LIST.iter().filter_map(|name| read_given(layer, name).and_then(Value::as_str)).map(String::from));
	}
	file_list
}
