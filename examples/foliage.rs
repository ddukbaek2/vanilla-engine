//==============================================================================
// 뿌리기 예제. (지형 위의 나무 2천 그루와 풀 2만 포기, 원본 예제 examples/foliage 와 같은 장면)
// - FoliageData 에 종류 여섯(잎나무, 침엽수, 풀 둘, 꽃, 바위)을 붓으로 심고 Foliage3D 가 칸 단위로 골라 종류와 단계마다 한 번씩 그린다.
// - 자산 파일이 없다. 나무와 바위의 메시, 잎과 꽃과 땅의 그림은 모두 코드로 짓는다. 풀은 엔진의 create_grass_tuft_arrays 다.
// - 화면을 누르면 바람을 켜고 끈다. (끄면 셰이더에서 흔들림의 셈이 빠진다)
// - 화면 저장: 환경 변수 VANILLA_CAPTURE_FRAMES=60 (원본 ?capture=60)
// - 실행: cargo run --example foliage
//==============================================================================
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use vanilla::{create_cross_plane_arrays, create_cylinder_geometry, create_faceted_chunk_geometry, create_grass_tuft_arrays, Camera3D, ColorSpace, CrossPlaneOptions, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, Foliage3D, FoliageBrush, FoliageData, FoliageLevel, FoliagePart, FoliageType, FoliageWind, GlContext, GrassTuftOptions, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, NodeId, NodeTree, Pivot, PostProcessStack, PostProcessStackOptions, ProceduralSky, Scene, SceneBase, ShadowMap, Terrain3D, Terrain3DOptions, TerrainBrush, TerrainData, TerrainDataOptions, TerrainLayer, TerrainLayerImage, TerrainLayerSet, TerrainLayerSetOptions, TerrainMaterial, TerrainMaterialOptions, Text, TextAlign, ToonDrawOptions, ToonMeshArrays, ToonPartOptions, ToonRenderer, ToonTextureOptions, ToonView3D, ToonViewOutput, Vector2, Vector3};

const VIEW_WIDTH: f64 = 1280.0;
const VIEW_HEIGHT: f64 = 720.0;
const TERRAIN_SIZE: f64 = 256.0;
const SUN_DIRECTION: [f64; 3] = [-0.55, -0.62, -0.42];
/// 그림자 지도가 덮는 반지름. (미터)
const SHADOW_EXTENT: f64 = 46.0;
const BROADLEAF: usize = 0;
const CONIFER: usize = 1;
const SHORT_GRASS: usize = 2;
const TALL_GRASS: usize = 3;
const FLOWER: usize = 4;
const ROCK: usize = 5;
/// 코드로 짓는 그림 한 변의 화소 수.
const IMAGE_SIZE: usize = 128;

//==============================================================================
// 난수. (씨앗과 번호로 정해지는 0 이상 1 미만, 원본 예제와 같은 값)
//==============================================================================
fn read_noise(seed: i32, index: i32) -> f64 {
	let mut hash = seed.wrapping_mul(374761393).wrapping_add(index.wrapping_mul(668265263)) as u32;
	hash = (hash ^ (hash >> 13)).wrapping_mul(1274126177);
	hash = (hash ^ (hash >> 16)).wrapping_mul(1911520717);
	f64::from(hash ^ (hash >> 15)) / 4294967296.0
}

//==============================================================================
// 부드러운 결. (가로세로로 이어지는 값 잡음, 0 ~ 1)
//==============================================================================
fn read_smooth_noise(seed: i32, x: f64, y: f64, period: i32) -> f64 {
	let column = x.floor();
	let row = y.floor();
	let blend_x = (x - column) * (x - column) * (3.0 - 2.0 * (x - column));
	let blend_y = (y - row) * (y - row) * (3.0 - 2.0 * (y - row));
	let read = |offset_x: i32, offset_y: i32| read_noise(seed, (row as i32 + offset_y) % period * period + (column as i32 + offset_x) % period);
	let upper = read(0, 0) + (read(1, 0) - read(0, 0)) * blend_x;
	let lower = read(0, 1) + (read(1, 1) - read(0, 1)) * blend_x;
	upper + (lower - upper) * blend_y
}

//==============================================================================
// 땅 그림. (밝기만 얼룩진 되풀이 그림, 색은 레이어의 color 가 곱한다)
//==============================================================================
fn create_ground_pixels(seed: i32, contrast: f64) -> Vec<u8> {
	let size = IMAGE_SIZE as f64;
	(0..IMAGE_SIZE * IMAGE_SIZE).flat_map(|index| {
		let x = (index % IMAGE_SIZE) as f64 / size;
		let y = (index / IMAGE_SIZE) as f64 / size;
		let value = read_smooth_noise(seed, x * 8.0, y * 8.0, 8) * 0.5 + read_smooth_noise(seed + 1, x * 32.0, y * 32.0, 32) * 0.3 + read_noise(seed + 2, index as i32) * 0.2;
		let level = ((1.0 - contrast * value) * 255.0).floor() as u8;
		[level, level, level, 255]
	}).collect()
}

//==============================================================================
// 잎 한 뭉치의 그림. (뾰족한 잎 여럿, 알파는 잎의 안쪽 1, 바깥 0)
//==============================================================================
fn create_leaf_pixels() -> Vec<u8> {
	let size = IMAGE_SIZE as f64;
	let mut pixels = [120u8, 140, 70, 0].repeat(IMAGE_SIZE * IMAGE_SIZE);
	for leaf in 0..46 {
		let angle = read_noise(11, leaf) * PI * 2.0;
		let distance = read_noise(12, leaf).sqrt() * 0.36;
		let center_x = 0.5 + angle.cos() * distance;
		let center_y = 0.5 + angle.sin() * distance;
		let turn = angle + (read_noise(13, leaf) - 0.5) * 2.0;
		let length = 0.1 + read_noise(14, leaf) * 0.04;
		let width = length * 0.42;
		let brightness = 0.62 + read_noise(15, leaf) * 0.38;
		for (index, texel) in pixels.chunks_exact_mut(4).enumerate() {
			let x = ((index % IMAGE_SIZE) as f64 + 0.5) / size - center_x;
			let y = ((index / IMAGE_SIZE) as f64 + 0.5) / size - center_y;
			let along = (x * turn.cos() + y * turn.sin()) / length;
			let across = (y * turn.cos() - x * turn.sin()) / width;
			if along.abs() < 1.0 && across.abs() < 1.0 - along * along {
				let vein = if across.abs() < 0.1 { 0.86 } else { 1.0 };
				texel.copy_from_slice(&[(205.0 * brightness * vein) as u8, (228.0 * brightness * vein) as u8, (130.0 * brightness * vein) as u8, 255]);
			}
		}
	}
	pixels
}

//==============================================================================
// 꽃 그림. (줄기 셋과 꽃잎 다섯씩)
//==============================================================================
fn create_flower_pixels() -> Vec<u8> {
	let size = IMAGE_SIZE as f64;
	let flower_list = [[0.5, 0.18, 0.13], [0.24, 0.4, 0.1], [0.78, 0.46, 0.09]];
	(0..IMAGE_SIZE * IMAGE_SIZE).flat_map(|index| {
		let x = ((index % IMAGE_SIZE) as f64 + 0.5) / size;
		let y = ((index / IMAGE_SIZE) as f64 + 0.5) / size;
		let mut color = [96u8, 128, 60, 0];
		for [center_x, center_y, _] in flower_list {
			let stem_x = 0.5 + (center_x - 0.5) * ((1.0 - y) / (1.0 - center_y)).min(1.0);
			if y > center_y && (x - stem_x).abs() < 0.012 {
				color = [96, 128, 60, 255];
			}
		}
		for [center_x, center_y, radius] in flower_list {
			let offset_x = x - center_x;
			let offset_y = y - center_y;
			let distance = (offset_x * offset_x + offset_y * offset_y).sqrt() / radius;
			let petal = 0.72 + 0.28 * (offset_y.atan2(offset_x) * 5.0).cos();
			if distance < 0.3 {
				color = [244, 200, 70, 255];
			}
			else if distance < petal {
				color = [250, 236 - (distance * 40.0) as u8, 240, 255];
			}
		}
		color
	}).collect()
}

//==============================================================================
// 줄기의 메시. (위로 가늘어지는 통)
//==============================================================================
fn create_trunk_arrays(radius: f64, height: f64, segments: u32, color_text: &str) -> ToonMeshArrays {
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_cylinder_geometry(radius * 0.45, radius, height, segments), &Matrix4::create_translation(0.0, height * 0.5 - 0.15, 0.0), color_text, ToonPartOptions::default());
	builder.read_arrays()
}

//==============================================================================
// 잎의 메시. (잎 그림을 붙인 판을 덩이의 겉에 흩고, 노멀은 덩이의 가운데에서 바깥으로 두어 하나의 둥근 덩이로 빛난다)
//==============================================================================
fn create_canopy_arrays(clumps: &[[f64; 5]], card_count: usize, card_size: f64, seed: i32) -> ToonMeshArrays {
	let mut positions = Vec::new();
	let mut normals = Vec::new();
	let mut uvs = Vec::new();
	let mut colors = Vec::new();
	let mut indices: Vec<u32> = Vec::new();
	let mut card_index = 0;
	for [clump_x, clump_y, clump_z, radius_x, radius_y] in clumps.iter().copied() {
		for card in 0..card_count {
			// 구 위에 고르게. (피보나치 나선)
			let vertical = 1.0 - (card as f64 + 0.5) / card_count as f64 * 1.75;
			let angle = card as f64 * 2.399963 + read_noise(seed, card_index) * 0.8;
			let ring = (1.0 - vertical * vertical).sqrt();
			let outward = [angle.cos() * ring, vertical, angle.sin() * ring];
			let shrink = 0.72 + read_noise(seed + 1, card_index) * 0.28;
			let center = [clump_x + outward[0] * radius_x * shrink, clump_y + outward[1] * radius_y * shrink, clump_z + outward[2] * radius_x * shrink];
			// 판의 두 축. (바깥을 대강 보되 아무렇게나 기운다)
			let yaw = read_noise(seed + 2, card_index) * PI * 2.0;
			let tilt = [outward[0] + (read_noise(seed + 3, card_index) - 0.5) * 1.3, outward[1] * 0.4 + (read_noise(seed + 4, card_index) - 0.5) * 0.9 + 0.1, outward[2] + (read_noise(seed + 5, card_index) - 0.5) * 1.3];
			let facing = Vector3::create(tilt[0], tilt[1], tilt[2]).normalize();
			let helper = if facing.y.abs() < 0.9 { Vector3::create(0.0, 1.0, 0.0) } else { Vector3::create(1.0, 0.0, 0.0) };
			let side = helper.cross(facing).normalize();
			let up = facing.cross(side);
			let half = card_size * (0.8 + read_noise(seed + 6, card_index) * 0.4) * 0.5;
			let shade = 0.5 + 0.5 * ((center[1] - clump_y) / radius_y * 0.5 + 0.5).clamp(0.0, 1.0);
			let first_vertex = (positions.len() / 3) as u32;
			for (corner_x, corner_y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
				let along_x = (corner_x * yaw.cos() - corner_y * yaw.sin()) * half;
				let along_y = (corner_x * yaw.sin() + corner_y * yaw.cos()) * half;
				let position = [center[0] + side.x * along_x + up.x * along_y, center[1] + side.y * along_x + up.y * along_y, center[2] + side.z * along_x + up.z * along_y];
				let normal = Vector3::create((position[0] - clump_x) / radius_x, (position[1] - clump_y) / radius_y + 0.35, (position[2] - clump_z) / radius_x).normalize();
				positions.extend(position);
				normals.extend([normal.x, normal.y, normal.z]);
				uvs.extend([corner_x * 0.5 + 0.5, 0.5 - corner_y * 0.5]);
				colors.extend([shade; 3]);
			}
			// 앞뒤 두 벌. (양쪽이 같은 노멀이라 어느 쪽에서도 같은 밝기)
			indices.extend([0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2].map(|corner| first_vertex + corner));
			card_index += 1;
		}
	}
	let mut builder = MeshBuilder::new();
	builder.add_triangles_with_uvs(&positions, &normals, &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&uvs), None);
	builder.write_vertex_colors(0, &colors);
	builder.read_arrays()
}

//==============================================================================
// 바위의 메시. (각진 돌덩이 둘을 겹친다)
//==============================================================================
fn create_rock_arrays() -> ToonMeshArrays {
	let mut builder = MeshBuilder::new();
	let mut vertex_scales = [1.0, 0.82, 1.12, 0.9, 1.06, 0.78, 1.0, 0.94, 1.16, 0.88, 1.0, 0.84];
	builder.add_part(&create_faceted_chunk_geometry(0.6, &vertex_scales, [1.25, 0.8, 1.0]), &Matrix4::create_translation(0.0, 0.22, 0.0), "#8d877c", ToonPartOptions::default());
	vertex_scales.reverse();
	builder.add_part(&create_faceted_chunk_geometry(0.34, &vertex_scales, [1.0, 0.8, 1.2]), &Matrix4::create_translation(0.62, 0.08, 0.3), "#7e796f", ToonPartOptions::default());
	builder.read_arrays()
}

//==============================================================================
// 지형의 붓. (자리, 반지름, 세기, 풀림)
//==============================================================================
fn create_terrain_brush(x: f64, z: f64, radius: f64, strength: f64, falloff: f64) -> TerrainBrush {
	let mut brush = TerrainBrush::default();
	brush.x = x;
	brush.z = z;
	brush.radius = radius;
	brush.strength = strength;
	brush.falloff = falloff;
	brush
}

//==============================================================================
// 지형 자료. (완만한 언덕, 먼 산, 가운데를 지나는 흙길)
//==============================================================================
fn create_terrain_data() -> TerrainData {
	let mut data_options = TerrainDataOptions::default();
	data_options.resolution = 257;
	data_options.width = TERRAIN_SIZE;
	data_options.depth = TERRAIN_SIZE;
	data_options.layer_count = 3;
	let mut terrain_data = TerrainData::create(&data_options).expect("terrain data");
	terrain_data.add_height_noise(&create_terrain_brush(128.0, 128.0, 400.0, 9.0, 0.0), 70.0, 3);
	terrain_data.add_height_noise(&create_terrain_brush(128.0, 128.0, 400.0, 1.2, 0.0), 14.0, 8);
	terrain_data.raise_heights(&create_terrain_brush(60.0, 10.0, 85.0, 42.0, 1.0));
	terrain_data.raise_heights(&create_terrain_brush(215.0, 20.0, 80.0, 34.0, 1.0));
	for step in 0..=60 {
		let step = f64::from(step);
		terrain_data.paint_layer(&create_terrain_brush(128.0 + (step * 0.16).sin() * 14.0, 250.0 - step * 4.0, 3.2, 0.9, 0.7), 1);
	}
	terrain_data
}

//==============================================================================
// 붓. (자리, 반지름, 풀림, 씨앗)
//==============================================================================
fn create_brush(x: f64, z: f64, radius: f64, falloff: f64, seed: u32) -> FoliageBrush {
	let mut brush = FoliageBrush::new(x, z, radius);
	brush.falloff = falloff;
	brush.seed = seed;
	brush
}

//==============================================================================
// 심기. (나무는 온 지형에, 풀과 꽃은 카메라가 지나는 가운데에)
//==============================================================================
fn create_foliage_data(terrain_data: &TerrainData) -> FoliageData {
	let mut foliage_data = FoliageData::create(16.0).expect("foliage data");
	let create_type = |name: &str, end_distances: &[f64], shadow_distance: f64, density: f64, scales: [f64; 3], tints: [[f64; 3]; 2], wind_influence: f64| {
		let mut settings = FoliageType::new(name);
		settings.levels = end_distances.iter().map(|end_distance| FoliageLevel::new("", *end_distance)).collect();
		settings.shadow_distance = shadow_distance;
		settings.density = density;
		[settings.minimum_scale, settings.maximum_scale, settings.height_variation] = scales;
		[settings.minimum_tint, settings.maximum_tint] = tints;
		settings.wind_influence = wind_influence;
		settings.layer_index = Some(0);
		settings.minimum_layer_weight = 0.6;
		settings
	};
	let mut broadleaf = create_type("Broadleaf", &[32.0, 75.0, 260.0], 90.0, 0.02, [0.8, 1.35, 0.12], [[0.78, 0.86, 0.7], [1.0, 1.0, 0.9]], 0.12);
	broadleaf.minimum_spacing = 4.2;
	broadleaf.maximum_slope = 0.6;
	let mut conifer = create_type("Conifer", &[32.0, 75.0, 260.0], 90.0, 0.022, [0.75, 1.4, 0.15], [[0.8, 0.88, 0.85], [1.0; 3]], 0.08);
	conifer.minimum_spacing = 3.6;
	conifer.maximum_slope = 0.9;
	let mut short_grass = create_type("Short grass", &[22.0, 60.0], 0.0, 5.2, [0.7, 1.3, 0.2], [[0.82, 0.86, 0.75], [1.0; 3]], 1.0);
	short_grass.surface_align = 1.0;
	let mut tall_grass = create_type("Tall grass", &[26.0, 65.0], 14.0, 0.9, [0.7, 1.2, 0.25], [[0.85, 0.85, 0.75], [1.0; 3]], 1.0);
	tall_grass.surface_align = 0.6;
	let mut flower = create_type("Flower", &[45.0], 0.0, 0.22, [0.7, 1.1, FoliageType::new("").height_variation], [[0.85, 0.7, 0.95], [1.0; 3]], 0.8);
	flower.surface_align = 0.5;
	for settings in [&mut short_grass, &mut tall_grass, &mut flower] {
		settings.fade_ratio = 0.3;
		settings.is_density_scaled = true;
	}
	let mut rock = FoliageType::new("Rock");
	rock.levels = vec![FoliageLevel::new("", 140.0)];
	rock.shadow_distance = 60.0;
	rock.density = 0.006;
	rock.minimum_spacing = 3.0;
	rock.minimum_scale = 0.4;
	rock.maximum_scale = 1.8;
	rock.height_variation = 0.3;
	rock.surface_align = 1.0;
	rock.vertical_offset = -0.05;
	for settings in [broadleaf, conifer, short_grass, tall_grass, flower, rock] {
		foliage_data.add_type(&settings).expect("foliage type");
	}
	let default_falloff = FoliageBrush::new(0.0, 0.0, 1.0).falloff;
	foliage_data.scatter(BROADLEAF, &create_brush(128.0, 128.0, 180.0, default_falloff, 1), terrain_data);
	foliage_data.scatter(CONIFER, &create_brush(128.0, 128.0, 180.0, default_falloff, 2), terrain_data);
	// 길가의 빈터. (카메라 앞을 가리는 나무를 걷어 낸다)
	foliage_data.erase(&FoliageBrush::new(128.0, 196.0, 15.0), Some(&[BROADLEAF, CONIFER]));
	foliage_data.erase(&FoliageBrush::new(130.0, 172.0, 13.0), Some(&[BROADLEAF, CONIFER]));
	foliage_data.scatter(SHORT_GRASS, &create_brush(128.0, 175.0, 38.0, 0.2, 3), terrain_data);
	foliage_data.scatter(TALL_GRASS, &create_brush(128.0, 175.0, 42.0, 0.2, 4), terrain_data);
	foliage_data.scatter(FLOWER, &create_brush(128.0, 178.0, 32.0, 0.3, 5), terrain_data);
	foliage_data.scatter(ROCK, &create_brush(128.0, 150.0, 90.0, default_falloff, 6), terrain_data);
	foliage_data
}

//==============================================================================
// 잎이 달린 재질. (그림과 알파 시험)
//==============================================================================
fn create_cutout_material(gl: &GlContext, renderer: &ToonRenderer, pixels: &[u8], color: [f64; 3]) -> Result<Rc<LitMaterial>, String> {
	let texture = renderer.create_texture(gl, IMAGE_SIZE as u32, IMAGE_SIZE as u32, pixels, ToonTextureOptions::default())?;
	let material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.85, base_color_factor: color, base_color_texture: Some(texture), ..LitMaterialOptions::default() });
	material.get_material_base().set_alpha_cutoff(0.5);
	Ok(Rc::new(material))
}

//==============================================================================
// 풀잎 다발의 꼴.
//==============================================================================
fn create_grass_options(blade_count: usize, height: f64, blade_width: f64, radius: f64, bend: f64, seed: u32) -> GrassTuftOptions {
	let mut options = GrassTuftOptions::default();
	options.blade_count = blade_count;
	options.height = height;
	options.blade_width = blade_width;
	options.radius = radius;
	options.bend = bend;
	options.seed = seed;
	options
}

//==============================================================================
// 종류마다 단계의 메시와 재질 주기.
//==============================================================================
fn create_foliage(gl: &GlContext, renderer: &ToonRenderer) -> Result<Foliage3D, String> {
	let mut foliage = Foliage3D::new();
	let plain_material = Rc::new(LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.9, ..LitMaterialOptions::default() }));
	let leaf_pixels = create_leaf_pixels();
	let broadleaf_material = create_cutout_material(gl, renderer, &leaf_pixels, [0.42, 0.55, 0.3])?;
	let conifer_material = create_cutout_material(gl, renderer, &leaf_pixels, [0.2, 0.34, 0.24])?;
	let flower_material = create_cutout_material(gl, renderer, &create_flower_pixels(), [1.0; 3])?;
	let broadleaf_clumps = [[0.0, 4.6, 0.0, 1.7, 1.45], [1.15, 3.7, 0.35, 1.15, 0.95], [-0.95, 3.8, 0.7, 1.15, 0.95], [-0.1, 3.6, -1.1, 1.15, 0.9]];
	let conifer_clumps = [[0.0, 1.75, 0.0, 1.45, 0.75], [0.0, 2.85, 0.0, 1.15, 0.75], [0.0, 3.95, 0.0, 0.82, 0.72], [0.0, 4.95, 0.0, 0.45, 0.75]];
	let create_part = |arrays: ToonMeshArrays, material: &Rc<LitMaterial>| -> Result<FoliagePart, String> {
		let mut part = FoliagePart::new(Rc::new(renderer.create_mesh(gl, &arrays).ok_or("mesh")?));
		part.mesh_material = Some(Rc::clone(material) as _);
		Ok(part)
	};
	foliage.set_type_levels(gl, BROADLEAF, Some(vec![
		vec![create_part(create_trunk_arrays(0.24, 4.0, 10, "#6b5540"), &plain_material)?, create_part(create_canopy_arrays(&broadleaf_clumps, 52, 1.15, 21), &broadleaf_material)?],
		vec![create_part(create_trunk_arrays(0.24, 4.0, 6, "#6b5540"), &plain_material)?, create_part(create_canopy_arrays(&broadleaf_clumps, 20, 1.75, 21), &broadleaf_material)?],
		vec![create_part(create_trunk_arrays(0.24, 4.0, 3, "#6b5540"), &plain_material)?, create_part(create_canopy_arrays(&[[0.0, 4.2, 0.0, 2.0, 1.7]], 16, 2.9, 21), &broadleaf_material)?],
	]));
	foliage.set_type_levels(gl, CONIFER, Some(vec![
		vec![create_part(create_trunk_arrays(0.2, 4.8, 10, "#5a4636"), &plain_material)?, create_part(create_canopy_arrays(&conifer_clumps, 44, 0.9, 41), &conifer_material)?],
		vec![create_part(create_trunk_arrays(0.2, 4.8, 6, "#5a4636"), &plain_material)?, create_part(create_canopy_arrays(&conifer_clumps, 17, 1.4, 41), &conifer_material)?],
		vec![create_part(create_trunk_arrays(0.2, 4.8, 3, "#5a4636"), &plain_material)?, create_part(create_canopy_arrays(&[[0.0, 2.1, 0.0, 1.3, 1.0], [0.0, 4.2, 0.0, 0.7, 1.2]], 9, 2.0, 41), &conifer_material)?],
	]));
	let near_short = create_grass_options(26, 0.32, 0.022, 0.26, 0.5, 1);
	let mut far_short = create_grass_options(11, 0.32, 0.05, 0.28, 0.5, 1);
	far_short.segment_count = 1;
	foliage.set_type_levels(gl, SHORT_GRASS, Some(vec![vec![create_part(create_grass_tuft_arrays(&near_short), &plain_material)?], vec![create_part(create_grass_tuft_arrays(&far_short), &plain_material)?]]));
	let mut near_tall = create_grass_options(18, 0.75, 0.026, 0.16, 0.55, 2);
	near_tall.segment_count = 4;
	let mut far_tall = create_grass_options(8, 0.75, 0.055, 0.18, 0.55, 2);
	far_tall.segment_count = 2;
	for options in [&mut near_tall, &mut far_tall] {
		options.root_color = String::from("#44602a");
		options.tip_color = String::from("#b9b765");
	}
	foliage.set_type_levels(gl, TALL_GRASS, Some(vec![vec![create_part(create_grass_tuft_arrays(&near_tall), &plain_material)?], vec![create_part(create_grass_tuft_arrays(&far_tall), &plain_material)?]]));
	let mut flower_options = CrossPlaneOptions::default();
	flower_options.width = 0.42;
	flower_options.height = 0.5;
	flower_options.segment_count = 2;
	foliage.set_type_levels(gl, FLOWER, Some(vec![vec![create_part(create_cross_plane_arrays(&flower_options), &flower_material)?]]));
	foliage.set_type_levels(gl, ROCK, Some(vec![vec![create_part(create_rock_arrays(), &plain_material)?]]));
	Ok(foliage)
}

/// 렌더러로 지은 것들. (처음 그릴 때)
struct Resources {
	terrain: Terrain3D,
	foliage: Foliage3D,
	shadow_map: ShadowMap,
	post_process: PostProcessStack,
}

/// 씬과 그리기 함수가 같이 보는 것.
struct SharedState {
	is_windy: Cell<bool>,
	elapsed_seconds: Cell<f64>,
	statistics_text: RefCell<String>,
}

/// 뷰 하나를 그리는 것.
struct FoliageDrawer {
	terrain_data: TerrainData,
	foliage_data: FoliageData,
	shared_state: Rc<SharedState>,
	resources: Option<Resources>,
}

impl FoliageDrawer {
	//==============================================================================
	// 렌더러로 지을 것. (지형, 뿌리기, 하늘, 그림자, 후처리)
	//==============================================================================
	fn create_resources(&self, renderer: &mut ToonRenderer, gl: &GlContext, width: i32, height: i32) -> Result<Resources, String> {
		let mut layer_set_options = TerrainLayerSetOptions::default();
		layer_set_options.layer_count = 3;
		layer_set_options.texture_size = IMAGE_SIZE as u32;
		let layer_set = Rc::new(TerrainLayerSet::new(gl, renderer, &layer_set_options)?);
		for (index, (color, roughness, tile_size, seed, contrast)) in [([0.16, 0.24, 0.07], 1.0, 5.0, 50, 0.55), ([0.36, 0.27, 0.17], 1.0, 4.0, 60, 0.4), ([0.32, 0.31, 0.29], 0.9, 8.0, 70, 0.4)].into_iter().enumerate() {
			let mut layer = TerrainLayer::default();
			layer.color = color;
			layer.roughness = roughness;
			layer.tile_size = tile_size;
			layer_set.set_layer(index, &layer);
			layer_set.set_layer_color_images(gl, index, Some(TerrainLayerImage { width: IMAGE_SIZE, height: IMAGE_SIZE, pixels: &create_ground_pixels(seed, contrast) }), None);
		}
		let mut terrain = Terrain3D::new(gl, &self.terrain_data, &Terrain3DOptions::default())?;
		terrain.set_material(Some(Rc::new(TerrainMaterial::new(&layer_set, TerrainMaterialOptions::default())).into()));
		let environment_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions::default())?;
		let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
		light_environment.set_environment_map(Some(&environment_map));
		light_environment.set_sky_visible(true);
		light_environment.set_fog([0.55, 0.66, 0.8], 40.0, 420.0);
		renderer.set_light(SUN_DIRECTION, [2.6, 2.35, 1.95], [0.5, 0.6, 0.75], [0.25, 0.24, 0.18]);
		let shadow_map = ShadowMap::new(gl, 2048)?;
		renderer.set_shadow(Some(&shadow_map), 1.0);
		let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
		post_process.set_exposure(0.95);
		Ok(Resources { terrain, foliage: create_foliage(gl, renderer)?, shadow_map, post_process })
	}

	//==============================================================================
	// 3D 그리기. (고르고, 담고, 그림자, 몸, 후처리)
	//==============================================================================
	fn draw(&mut self, renderer: &mut ToonRenderer, camera: &mut Camera3D, gl: &GlContext, output: ToonViewOutput) -> Result<(), String> {
		let [_, _, width, height] = output.output_viewport;
		if self.resources.is_none() {
			self.resources = Some(self.create_resources(renderer, gl, width, height)?);
		}
		let Some(Resources { terrain, foliage, shadow_map, post_process }) = self.resources.as_mut() else {
			return Ok(());
		};
		post_process.resize(gl, width, height)?;
		// 길을 따라 천천히 걷는 카메라.
		let elapsed_seconds = self.shared_state.elapsed_seconds.get();
		let eye_z = 200.0 - elapsed_seconds.min(60.0) * 0.8;
		let eye_x = 128.0 + ((250.0 - eye_z) / 4.0 * 0.16).sin() * 14.0;
		let look_x = 128.0 + ((250.0 - eye_z + 24.0) / 4.0 * 0.16).sin() * 14.0;
		let eye_y = self.terrain_data.read_height(eye_x, eye_z) + 1.9;
		camera.look_at(Vector3::create(eye_x, eye_y, eye_z), Vector3::create(look_x, eye_y - 0.6, eye_z - 24.0), Vector3::create(0.0, 1.0, 0.0));
		let mut wind = FoliageWind::default();
		wind.direction = 0.6;
		wind.strength = 0.55;
		wind.speed = 1.6;
		foliage.set_wind(self.shared_state.is_windy.get().then_some(wind));
		foliage.set_time(Some(elapsed_seconds));
		foliage.update(gl, renderer, &self.foliage_data, camera)?;
		let mut draw_queue = DrawQueue3D::new();
		terrain.add_to_draw_queue(&mut draw_queue, camera, f64::from(height), ToonDrawOptions::default());
		foliage.add_to_draw_queue(&mut draw_queue);
		shadow_map.update_light_matrix(Vector3::create(eye_x, eye_y, eye_z - SHADOW_EXTENT * 0.75), Vector3::create(SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2]), SHADOW_EXTENT, 1.0, 300.0);
		renderer.set_shadow(Some(shadow_map), 1.0);
		renderer.clear_screen_rect();
		draw_queue.draw_shadows(gl, renderer, shadow_map);
		renderer.set_hdr_output(post_process.get_use_float_color());
		post_process.begin(gl, [0.55, 0.66, 0.8]);
		draw_queue.draw(gl, renderer, camera);
		post_process.end(gl, output.output_framebuffer, output.output_viewport);
		let statistics = foliage.get_statistics();
		*self.shared_state.statistics_text.borrow_mut() = format!("{} placed, {} submitted in {} draws", self.foliage_data.get_instance_count(None), statistics.instance_count, statistics.draw_count);
		Ok(())
	}
}

/// 뿌리기를 띄우는 씬.
struct FoliageScene {
	scene_base: SceneBase,
	shared_state: Rc<SharedState>,
	statistics_node_id: Option<NodeId>,
}

//==============================================================================
// 글 노드.
//==============================================================================
fn create_text(node_tree: &mut NodeTree, parent_id: NodeId, position: Vector2, text_value: &str, font_size: f64) -> NodeId {
	let node_id = node_tree.create_child(parent_id, "text");
	let node = &mut node_tree[node_id];
	node.set_pivot(Pivot::MIDDLE_CENTER);
	node.set_local_position(position);
	node.set_content_size(Vector2::create(900.0, font_size * 1.4));
	let text = node.add_component(Text::create_with_text(text_value, font_size));
	text.set_text_color("#ffffff");
	text.set_text_align(TextAlign::Center);
	node_id
}

impl Scene for FoliageScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 초기화. (3D 노드와 제목)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		let terrain_data = create_terrain_data();
		let foliage_data = create_foliage_data(&terrain_data);
		let mut drawer = FoliageDrawer { terrain_data, foliage_data, shared_state: Rc::clone(&self.shared_state), resources: None };
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_node_id = node_tree.create_child(root_id, "view");
		let view_node = &mut node_tree[view_node_id];
		view_node.set_pivot(Pivot::TOP_LEFT);
		view_node.set_content_size_xy(VIEW_WIDTH, VIEW_HEIGHT);
		let view = view_node.add_component(ToonView3D::new());
		view.get_camera_mut().set_perspective(0.9, 0.1, 600.0);
		view.set_draw_callback(Some(Box::new(move |renderer, camera, _screen_rect, gl, output| {
			if let Err(error_message) = drawer.draw(renderer, &mut camera.clone(), gl, output) {
				eprintln!("foliage: {}", error_message);
			}
		})));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 44.0), "FOLIAGE", 34.0);
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 76.0), "click to turn the wind on and off", 17.0);
		self.statistics_node_id = Some(create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 100.0), "", 15.0));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, VIEW_HEIGHT - 28.0), "VANILLAPUNCH.COM", 17.0);
	}

	//==============================================================================
	// 화면을 누르면 바람을 켜고 끈다.
	//==============================================================================
	fn touch_press(&mut self, _view_input_position: Vector2) {
		self.shared_state.is_windy.set(!self.shared_state.is_windy.get());
	}

	//==============================================================================
	// 갱신.
	//==============================================================================
	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		self.shared_state.elapsed_seconds.set(self.shared_state.elapsed_seconds.get() + time_delta);
		if let Some(text) = self.statistics_node_id.and_then(|node_id| self.scene_base.get_node_tree_mut()[node_id].get_component_mut::<Text>()) {
			text.set_text(&self.shared_state.statistics_text.borrow());
		}
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("뿌리기 (바닐라엔진)");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(VIEW_WIDTH, VIEW_HEIGHT);
	engine_configuration.color_space = ColorSpace::Linear;
	let engine = Engine::new(engine_configuration);
	let shared_state = Rc::new(SharedState { is_windy: Cell::new(true), elapsed_seconds: Cell::new(0.0), statistics_text: RefCell::new(String::new()) });
	let scene = FoliageScene { scene_base: SceneBase::new(), shared_state, statistics_node_id: None };
	if let Err(error) = engine.run(Box::new(scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
