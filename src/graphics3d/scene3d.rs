//==============================================================================
//! 3D 씬. (.scene3d.json 하나로 카메라, 빛, 환경, 그림자, 툰, 후처리, 재질, 물체를 짓고 그리고 저장한다, 원본 src/graphics3d/scene3d.js, 유니티의 씬 파일, 언리얼의 레벨 자리)
//! - 같은 씬 파일과 같은 모형 파일이면 어느 도구에서 열어도 같은 화면이다. 팀마다 뷰어를 따로 짓지 않고 씬 파일 하나를 나눠 쓴다.
//! - 새 렌더러가 아니다. ToonRenderer, DrawQueue3D, ShadowMap, ShadowAtlas, EnvironmentMap, PostProcessStack, ScreenOutline, SkinnedModel 을 문서대로 조립한다.
//!   그래서 화면은 같은 값으로 손수 조립한 것과 바이트까지 같다.
//! - 문서가 하나뿐인 원본이다. 고치는 함수는 모두 문서를 고치고 엔진 객체를 문서에 맞춘다. 그래서 to_json_text 가 곧 지금 상태이고, 읽고 저장하고 다시 읽으면 같은 화면이다.
//!   엔진 객체(get_renderer, get_post_process_mut 같은 것)를 바로 고친 것은 문서에 담기지 않는다.
//! - 읽기: load_from_url(애셋 경로나 주소, 손잡이) 와 load_from_url_async(엔진 작업에서 await), create_from_files(글, 파일 읽는 함수). 파일 경로는 씬 파일이 든 폴더에서의 자리다. 빈 씬은 new 로 짓는다.
//! - 고치기: 구역은 set_settings(gl, SceneSection3D::X, 값), 카메라는 set_camera_settings, 재질은 set_material_settings, 물체는 add_object, remove_object, find_object 다. 값은 씬 파일의 칸 이름을 쓰는 serde_json::Value 다.
//!   준 칸만 고치고 null 은 그 칸을 지워 처음 값으로 돌린다. 파일을 읽는 고침은 부른 차례대로 하나씩 한다.
//! - 그리기: 프레임마다 update(흐른 시간) 와 draw(gl, ...). 엔진 씬 안에서는 attach_to_view(ToonView3D) 로 노드 사각형에 그린다.
//! - 적지 않은 구역은 쓰지 않는다. (postProcess, screenOutline, shadow, fog, 환경의 sky 와 file) 빈 객체를 적으면 엔진의 처음 값으로 켠다.
//! - 빈 자리(isSlot): 모형을 갈아 끼우라고 비워 둔 물체다. fit 을 적으면 모형의 기본 자세를 그 크기로 맞춰 바닥 가운데를 물체의 자리에 놓으므로, 센티미터로 만든 모형도 미터로 만든 모형도 같은 크기로 선다.
//! - 프리팹(prefab): 다른 씬 파일의 물체들을 통째로 놓은 물체다. 같은 파일을 몇 번이든 놓고, 저장에는 그 경로만 남아 원본 파일이 바뀌면 모두 따라 바뀐다. (유니티의 프리팹)
//!   놓은 자리마다 고치는 것은 그 물체의 자리와 보임, tag, userData 다. 안의 물체는 "놓은 물체/안의 물체" 이름으로 찾아 읽기만 한다. 파일 안의 프리팹도 읽고, 자신을 가리키는 고리는 알리고 막는다.
//!   그 파일의 카메라와 빛과 환경 같은 구역은 읽지 않는다. 모형과 텍스처의 경로는 프리팹 파일의 폴더에서 푼다.
//! - 나눠 읽기(streaming): 프리팹을 놓은 물체에 적으면 카메라가 loadDistance 안에 들 때 안쪽을 읽고, unloadDistance 밖으로 나가면 모형과 텍스처까지 내려놓는다. 큰 맵을 구역마다 프리팹으로 나눠 놓는 데 쓴다. (언리얼의 레벨 스트리밍, 유니티의 씬 나눠 읽기)
//!   거리는 구역 상자(center, size, 물체의 좌표)까지다. 적지 않으면 물체의 자리까지다. 씬을 읽을 때는 그때 가까운 구역까지 다 읽고, 그 뒤로는 update 가 가까운 것부터 하나씩 고르고 draw 가 프레임을 나눠 읽는다.
//!   카메라가 아닌 자리에서 재려면 set_streaming_origins, 모두 읽어 두려면(편집기, 굽기) set_streaming_enabled(false) 다. 프리팹 안의 프리팹에 적은 것은 보지 않고 바깥 것과 함께 읽는다.
//! - 지형(terrain): 높이와 레이어 무게는 지형 파일(TerrainData::write_bytes)에 있고, 레이어의 값과 그림과 재질의 갈래는 씬 파일에 적는다. 물체의 자리는 지형의 첫 점(모서리)이 놓이는 곳이다.
//!   지형은 옮기기만 한다. rotation 이나 scale 을 적으면 알리고 막는다. 부모가 돌거나 커도 지형은 부모가 옮긴 자리에 곧게 제 크기로 놓이고, 지형에 딸린 물체도 그 자리에서 셈한다. (유니티의 Terrain 과 같다)
//!   땅의 높이는 SceneObject3D::read_terrain_height, 붓으로 고친 것은 update_terrain_heights 와 update_terrain_weights 와 update_terrain_holes 로 올린다.
//! - 뿌리기(foliage): 심은 풀과 나무다. 심은 자리와 종류의 심는 값과 단계의 거리는 뿌리기 파일(FoliageData::write_bytes)에 있고, 종류마다 그릴 것(모형 파일이나 풀 다발과 엇갈린 판, 재질)과 바람과 심는 면은 씬 파일에 적는다.
//!   types 와 levels 는 뿌리기 자료의 종류와 단계와 같은 차례다. 지형처럼 옮기기만 한다. 지형에 딸린 물체로 두면 지형과 같은 좌표로 심고 지형을 옮길 때 따라간다.
//!   게임이 심고 지운 것은 update_foliage, 땅을 고친 뒤에는 snap_foliage 로 올린다.
//! - 물체에 단 빛(light): 점광(point)이나 스포트라이트(spot)다. 이름과 부모를 물체가 주므로 등불을 든 물체를 옮기면 빛이 따라가고, 숨기면 꺼지고, 프리팹 안에 두면 놓은 자리마다 하나씩 켜진다. (유니티의 Light 컴포넌트)
//!   스포트라이트는 물체의 -Z 쪽을 비춘다. (glTF 의 KHR_lights_punctual) 물체의 크기는 빛의 범위를 바꾸지 않는다. 모형이나 도형이 있는 물체에도 단다.
//!   light 구역의 pointLights 는 이름도 부모도 없는 월드의 빛이다. 둘을 함께 쓸 수 있고, 걸리는 차례는 pointLights 가 앞이다.
//! - 카메라와 반사 프로브의 parent: 물체의 이름을 적으면 그 물체를 따라간다. 카메라의 세 자리는 부모의 좌표로 읽고, 반사 프로브는 옮기기만 한다. (상자는 돌거나 커지지 않는다, 유니티와 같다)
//! - 그림 파일: 이미지 해독기가 푸는 꼴(PNG, JPEG, WebP, GIF, BMP)과 TGA, PSD(합쳐 둔 그림), GPU 압축 텍스처(KTX2). 모형에 든 그림도 같다.
//! - 저절로 맞추기: 카메라의 fit 은 물체가 화면에 들도록 거리와 보는 곳을 정하고, 그림자는 extent 를 적지 않으면 드리우는 물체를 모두 덮게 맞춘다. 둘 다 클립이 도는 동안 뻗는 자리까지 담아 클립의 시각에 흔들리지 않는다.
//! - 모형 파일: GLB(.glb, .vrm)와 FBX(.fbx, 이진이나 7.0 부터의 글자). FBX 는 파일의 단위와 축을 풀어 미터와 +Y 위로 놓고, 스킨이 없는 메시도 그린다. 바깥 텍스처는 모형 파일에서 본 상대 경로와 모형 옆에서 찾고, 없으면 그것 없이 그리고 get_model_warning_list 로 알린다.
//! - VRM 의 툰 재질: isMtoonFollowed 를 켜면 모형 파일의 MToon 재질(1.0 과 0.x)로 그린다. 바깥선과 텍스처의 흐름까지 나온다. 물체나 드로어블에 재질을 적은 것은 그 재질이 먼저다. MToon 이 없는 파일이면 켜도 그대로다.
//! - 애니메이션: animation 을 적지 않은 모형은 모형 파일의 기본 자세다. 적으면 그 클립이 update 의 시간만큼 나아간다. isLoop 를 false 로 적으면 끝에서 그 자세로 멈춘다. (다시 돌리려면 time 을 0 으로 고친다)
//! - 재질: lit, toon, unlit, skin. isMaterialFollowed 를 켜면 모형 파일의 재질(바탕 그림, 노멀 맵, 빛남, 면과 알파)을 이어받고 적은 칸만 덮는다. 빈 자리에 어떤 모형이 와도 제 그림으로 툰이 된다.
//!   재질을 적지 않은 모형은 파일의 재질(LitMaterial), 기본 도형은 흰 Lit 이다.
//! - 반사 프로브: faceFiles 를 적지 않은 것은 그릴 때 장면을 찍고, 씬을 고치면 다시 찍는다. (클립이 움직인 것만으로는 다시 찍지 않는다, 움직이는 것까지 비추려면 refresh 를 continuous 로)
//! - 색 공간: 씬 파일의 colorSpace 로 그린다. (적지 않으면 gamma) 엔진의 색 공간과 다르면 한 번 알린다. (엔진이 그리는 2D 와 다른 3D 는 이 씬의 값 그대로 맞게 나온다)
//! - 품질 단계: 엔진이 있으면 파일에 적지 않은 품질 항목(그림자 해상도 같은 것)은 엔진의 품질 단계를 따른다. 어디서나 똑같아야 하는 값은 파일에 적는다.
//! - 컨텍스트를 잃으면(웹) 되살아난 뒤 첫 그리기에서 문서와 파일로 다시 짓는다. (그동안 draw 는 아무것도 하지 않는다)
//! - glTF 2.0 과 같은 뜻: 오른손 좌표와 +Y 위, 회전 쿼터니언 [x, y, z, w], 라디안, 선형 색, 세로 시야각, 스포트라이트의 안팎 각, 빛이 나아가는 쪽, Lit 재질의 인자.
//!   다른 것: 이름이 겹치지 않아야 하고(부모와 재질을 이름으로 가리킨다), 카메라는 parent 를 적지 않으면 월드 값이며, 바탕색의 알파는 opacity, 직교 카메라의 orthographicHeight 는 ymag 의 두 배다.
//!   빛의 세기는 칸델라가 아니라 엔진의 배다. (light.isEnergyNormalized 를 켜면 바탕색을 π 로 나눠 칸델라와 같은 셈이 된다)
//! - 원본과 다른 점: GL 을 쓰는 함수는 gl 을 받는다. 원본이 프로미스를 돌려주는 고침은 여기서 Result<SceneTask3D> 다. 꼴이 틀렸거나 그 자리에서 읽어 실패하면 바로 Err 이고(문서와 화면은 앞의 값으로 돌아간다),
//!   웹처럼 파일을 받는 동안이면 아직 끝나지 않은 SceneTask3D 다. 받는 동안의 일은 draw 와 SceneTask3D 의 await 가 이어 간다.
//!   Scene3D 와 SceneObject3D 는 원본의 참조처럼 나눠 드는 손잡이다. (clone 은 같은 씬을 가리킨다) 다 쓰면 destroy 를 부른다.
//!
//! # 예제
//! 엔진 씬의 노드 안에 씬 파일 띄우기
//! ```rust,no_run
//! use vanilla::{Engine, NodeId, Scene, Scene3D, SceneBase, ToonView3D};
//!
//! struct ModelScene {
//! 	scene_base: SceneBase,
//! 	view_node: NodeId,
//! 	model_scene: Option<Scene3D>,
//! }
//!
//! impl Scene for ModelScene {
//! 	fn get_scene_base(&self) -> &SceneBase {
//! 		&self.scene_base
//! 	}
//!
//! 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
//! 		&mut self.scene_base
//! 	}
//!
//! 	fn load(&mut self, engine: &Engine) {
//! 		let scene_future = Scene3D::load_from_url_async(engine, "scene3d/camp.scene3d.json");
//! 		let load_task_handle = engine.spawn_scene_task(self, |mut scene_context| async move {
//! 			match scene_future.await {
//! 				Ok(model_scene) => {
//! 					scene_context.with(|scene: &mut ModelScene, _engine| scene.model_scene = Some(model_scene));
//! 				}
//! 				Err(error_message) => {
//! 					eprintln!("{}", error_message);
//! 				}
//! 			}
//! 		});
//! 		self.scene_base.track_task(&load_task_handle);
//! 	}
//!
//! 	fn initialize(&mut self, _engine: &Engine) {
//! 		let mut view = ToonView3D::new();
//! 		if let Some(model_scene) = &self.model_scene {
//! 			model_scene.attach_to_view(&mut view);
//! 		}
//! 		self.scene_base.get_node_tree_mut()[self.view_node].add_component(view);
//! 	}
//!
//! 	fn tick(&mut self, time_delta: f64) {
//! 		if let Some(model_scene) = &self.model_scene {
//! 			model_scene.update(time_delta);
//! 		}
//! 	}
//! }
//! ```
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::quaternion::Quaternion;
use crate::base::trigonometry::hypot_list;
use crate::base::vector3::Vector3;
use crate::core::asset::AssetLoadHandle;
use crate::core::colorspace::{read_engine_color_space, ColorSpace};
use crate::core::compressedtexture::CompressedTexture;
use crate::core::engine::Engine;
use crate::core::glcontext;
use crate::core::globalengine::get_global_engine;
use crate::core::graphic::{GlFramebuffer, GlTexture};
use crate::core::image::Image;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};
use crate::core::task;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::drawqueue3d::DrawQueue3D;
use crate::graphics3d::environmentmap::{EnvironmentMap, EnvironmentMapOptions};
use crate::graphics3d::hdrimage::HdrImage;
use crate::graphics3d::foliage3d::Foliage3D;
use crate::graphics3d::foliagedata::{FoliageArea, FoliageChange, FoliageCover, FoliageData, FoliageSurface};
use crate::graphics3d::lightmap::LightmapBake;
use crate::graphics3d::lightprobegroup::{LightProbeGroup, LightProbeGroupOptions};
use crate::graphics3d::litmaterial::{decode_image_bytes, flip_pixel_rows, LitMaterial};
use crate::graphics3d::textureimage::convert_texture_image;
use crate::graphics3d::postprocessstack::{read_cube_color_lookup, read_strip_color_lookup, ColorLookup, ColorLookupStripPixels, PostProcessStack};
use crate::graphics3d::proceduralsky::ProceduralSky;
use crate::graphics3d::lightenvironment::ToonPointLight;
use crate::graphics3d::reflectionprobe::{ReflectionProbe, ReflectionProbeGroup, ReflectionProbeOptions, ReflectionProbeRefresh};
use crate::graphics3d::renderer3d::{ToonMesh, ToonTextureOptions};
use crate::graphics3d::scene3dbounds::{read_fit_shadow, read_fit_transform, read_fit_view, read_skinned_bounds, transform_direction, transform_position, unite_bounds, FitViewSource, SceneBounds3D};
use crate::graphics3d::lightbakescene::{LightBakeLightOptions, LightBakeProbeOptions, LightBakeScene, LightBakeSettings};
use crate::graphics3d::scene3dlightbake::{create_scene_light_bake, SceneLightBakeEntry};
use crate::graphics3d::scene3ddocument::{check_scene_attachments, check_scene_camera, check_scene_light_baking, check_scene_material, check_scene_navigation, check_scene_object, check_scene_parents, check_scene_section, is_absolute_path, is_draw_order_fixed, is_same_scene_value, join_scene_path, merge_scene_record, parse_scene_text, read_foliage_levels, read_foliage_types, read_given, read_material_type, read_object_material_names, read_scene_directory, read_scene_file_url, read_scene_list, read_scene_name, read_scene_prefab, write_scene_text, SceneSection3D, COMMON_DRAW_OPTION_TABLE, SCENE3D_KIND, SCENE3D_VERSION};
use crate::graphics3d::scene3dfbx::{create_fbx_material_json, read_scene_fbx, read_scene_model_format, write_scene_fbx_texture, MissingTexture, SceneFbx, SceneModelFormat};
use crate::graphics3d::scene3dfoliage::{create_foliage_mesh_arrays, create_foliage_mesh_part, delete_plan_meshes, list_foliage_files, list_plan_model_keys, read_foliage_surface_name, read_model_triangles, read_model_vertices, transform_triangles, SceneFoliage, SceneFoliageLevelPlan, SceneFoliagePlan, SceneTerrainSurface, SceneTriangleSurface};
use crate::graphics3d::scene3draycast::{intersect_ray_bounds, intersect_ray_sphere, raycast_parts, read_array_part, read_model_parts, ScenePosedParts, SceneRay, SceneRayHit, SceneRayPart};
use crate::graphics3d::scene3dsettings::{apply_draw_options, apply_environment_settings, apply_light_settings, apply_point_lights, apply_post_process_settings, apply_screen_outline_settings, apply_sky_settings, apply_toon_settings, create_material_options, create_object_light, create_post_process, create_scene_geometry, encode_display_color, has_removed_setting, read_boolean, read_group, read_hair_shadow, read_integer, read_material_texture_entries, read_number, read_reflection_probe_options, read_scene_color_space, read_shadow_filter, read_shadow_update_mode, read_text, read_vector, FollowedMaterial, SceneDrawOptions, SceneTextureTable};
use crate::graphics3d::scene3dterrain::{list_terrain_files, SceneTerrain, SceneTerrainPlan};
use crate::graphics3d::sceneerror3d::{create_scene_error, create_scene_error_with_cause};
use crate::graphics3d::screenoutline::{ScreenOutline, ScreenOutlineOptions, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
use crate::graphics3d::shadowmap::{CharacterShadowBounds, ShadowAtlas, ShadowMap};
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::skinnedmodelmesh::{read_skinned_draw_options, DrawableKey3D, DrawableOptions3D};
use crate::graphics3d::terrain3d::Terrain3D;
use crate::graphics3d::terraindata::{TerrainData, TerrainRegion};
use crate::graphics3d::toon::glbmeshreader::{decode_glb_image, ToonGlbImage};
use crate::graphics3d::toon::meshbuilder::{MeshBuilder, ToonPartOptions};
use crate::graphics3d::toon::mtoonmaterial::{read_mtoon_description, read_mtoon_materials};
use crate::graphics3d::toon::mtoonmaterialset::MtoonMaterialSet;
use crate::graphics3d::toon::toonmaterial::ToonMaterial;
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer, ToonRendererOptions};
use crate::graphics3d::toon::toonview3d::ToonView3D;
use crate::misc::storagetext::{self, JsonSurrogateTable};
use crate::GlContext;
use serde_json::{Map, Value};
use std::cell::{OnceCell, Ref, RefCell, RefMut};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use web_time::Instant;
use std::task::{Context, Poll};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// LightEnvironment::set_shadow_map 의 원본 처음 값.
const DEFAULT_SHADOW_STRENGTH: f64 = 0.6;
/// 그림자 판을 저절로 맞출 때 반지름에 더할 여유의 비율.
const DEFAULT_SHADOW_MARGIN: f64 = 0.05;
/// 카메라를 저절로 맞출 때 둘레에 둘 여유의 배.
const DEFAULT_FIT_MARGIN: f64 = 1.1;
/// ShadowMap::fit_character_light_matrix 의 원본 처음 값.
const DEFAULT_CHARACTER_SHADOW_MARGIN: f64 = 0.1;
/// Camera3D::fit_clip_distances 의 원본 처음 값. (가까운 거리의 아래 끝, 먼 거리와 가까운 거리의 비)
const DEFAULT_MINIMUM_NEAR_DISTANCE: f64 = 0.01;
const DEFAULT_MAXIMUM_DEPTH_RATIO: f64 = 100000.0;
/// 반사 프로브가 구역을 적지 않았을 때의 반 변.
const DEFAULT_PROBE_EXTENT: f64 = 5.0;
/// 클립이 지나는 자리를 재는 자세의 수.
const MOTION_SAMPLE_COUNT: usize = 12;
/// 바뀌면 모형과 그리기 꼴을 다시 짓는 물체의 칸.
const SOURCE_VALUE_NAME_LIST: [&str; 12] = ["prefab", "streaming", "terrain", "foliage", "model", "isMtoonFollowed", "mesh", "material", "drawableMaterials", "drawOptions", "lightmapName", "lightmapNames"];
/// 내려놓는 거리를 적지 않았을 때 읽는 거리의 배. (경계에서 오가며 거듭 읽지 않게)
const STREAMING_UNLOAD_RATIO: f64 = 1.25;
/// 나눠 읽기가 한 프레임에 쓰는 시간. (밀리초)
const DEFAULT_STREAMING_BUDGET: f64 = 4.0;

/// 적지 않은 구역.
static EMPTY_VALUE: Value = Value::Null;

//==============================================================================
/// 파일 읽는 함수. (씬 파일의 폴더에서 본 경로 → 바이트, "textures/skin.png" 처럼 "." 과 ".." 을 푼 경로, 함수 안에서 그 씬의 함수를 부르지 않는다)
//==============================================================================
pub type SceneReadFile3D = Box<dyn FnMut(&str) -> Result<Vec<u8>, String>>;

//==============================================================================
/// 빈 씬을 지을 때의 꼴. (원본 new Scene3D 의 options)
///
/// # 예제
/// 폴더에서 파일을 읽는 선형 색 공간의 씬
/// ```rust
/// use vanilla::{ColorSpace, Scene3DOptions};
///
/// let options = Scene3DOptions {
/// 	name: String::from("Room"),
/// 	color_space: Some(ColorSpace::Linear),
/// 	read_file: Some(Box::new(|path| std::fs::read(format!("assets/{}", path)).map_err(|error| error.to_string()))),
/// };
/// assert_eq!(options.name, "Room");
/// ```
//==============================================================================
#[derive(Default)]
pub struct Scene3DOptions {
	/// 씬의 이름.
	pub name: String,
	/// 색 공간. (None 이면 엔진의 색 공간, 엔진이 없으면 Gamma)
	pub color_space: Option<ColorSpace>,
	/// 모형과 텍스처를 읽을 함수. (None 이면 set_file_bytes 로 준 파일만 쓴다)
	pub read_file: Option<SceneReadFile3D>,
}

//==============================================================================
/// Scene3D::raycast 의 거르기.
///
/// # 예제
/// 숨긴 물체까지 보되 제 몸은 빼기
/// ```rust
/// use vanilla::{SceneObject3D, SceneRaycastOptions3D};
///
/// let is_target = |object: &SceneObject3D, _prefab_object: Option<&SceneObject3D>| object.get_name() != "player";
/// let mut options = SceneRaycastOptions3D::default();
/// options.includes_hidden = true;
/// options.filter = Some(&is_target);
/// assert!(options.filter.is_some());
/// ```
//==============================================================================
#[derive(Clone, Copy, Default)]
#[non_exhaustive]
pub struct SceneRaycastOptions3D<'a> {
	/// 숨긴 물체도 맞힐지. (기본 false)
	pub includes_hidden: bool,
	/// 맞힐 물체면 true 를 주는 함수. (SceneRaycastHit3D 의 object 와 prefab_object 를 받는다, None 이면 모두)
	pub filter: Option<&'a SceneRaycastFilter3D<'a>>,
}

/// SceneRaycastOptions3D 의 거르는 함수. (씬 문서의 물체와, 프리팹 안의 물체면 그것)
pub type SceneRaycastFilter3D<'a> = dyn Fn(&SceneObject3D, Option<&SceneObject3D>) -> bool + 'a;

//==============================================================================
/// Scene3D::raycast 에 맞은 것.
///
/// # 예제
/// 맞은 심은 것 지우기
/// ```rust,no_run
/// use vanilla::SceneRaycastHit3D;
///
/// fn remove_tree(hit: &SceneRaycastHit3D) {
/// 	if let Some((foliage_data, id)) = hit.object.get_foliage_data().zip(hit.foliage_instance_id) {
/// 		foliage_data.borrow_mut().remove_instances(&[id]);
/// 		hit.object.update_foliage();
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SceneRaycastHit3D {
	/// 씬 문서의 물체. (프리팹 안의 것을 맞혔으면 프리팹을 놓은 물체)
	pub object: SceneObject3D,
	/// 맞은 프리팹 안의 물체. (프리팹이 아니면 None)
	pub prefab_object: Option<SceneObject3D>,
	/// 시작 자리에서의 거리. (미터)
	pub distance: f64,
	/// 맞은 월드의 자리.
	pub position: Vector3,
	/// 맞은 면의 노멀. (길이 1, 광선이 온 쪽을 본다)
	pub normal: Vector3,
	/// 맞은 심은 것의 번호. (FoliageData::get_instance, 뿌리기가 아니면 None)
	pub foliage_instance_id: Option<u32>,
}

//==============================================================================
/// 모형 파일에서 다 읽지 못한 것 하나. (SceneObject3D::get_model_warning_list)
/// - 코드: noMesh (그릴 메시가 없음), textureMissing (텍스처 파일이 없음), textureUnreadable (풀지 못하는 그림), leftHandedAxes (왼손 좌표), inBetweenShape (사이 셰이프), unknownDeformer (읽지 않는 디포머), tooManyShapes (그리는 수를 넘은 블렌드 셰이프), sphericRotation (SphericXYZ 회전 차례), inheritType (InheritType).
/// - 글로 찍으면 text 가 나온다. 다른 언어로 보이려면 코드로 글을 고른다.
///
/// # 예제
/// 없는 텍스처의 이름을 영어로 알리기
/// ```rust
/// use vanilla::SceneModelWarning3D;
///
/// fn compose_message(warning: &SceneModelWarning3D) -> String {
/// 	match warning.code.as_str() {
/// 		"textureMissing" => format!("Missing texture: {}", warning.name_list.join(", ")),
/// 		_ => warning.to_string(),
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SceneModelWarning3D {
	/// 무엇을 못 읽었는지의 코드.
	pub code: String,
	/// 파일에 적힌 이름들. (텍스처, 블렌드 셰이프, 디포머, 노드)
	pub name_list: Vec<String>,
	/// 찾은 자리들. (textureMissing 만)
	pub path_list: Vec<String>,
	/// 콘솔에 적는 글.
	pub text: String,
}

impl std::fmt::Display for SceneModelWarning3D {
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.write_str(&self.text)
	}
}

//==============================================================================
/// 파일을 받는 것. (손잡이마다 하나, 웹은 받는 동안 프레임이 계속 돈다)
//==============================================================================
pub(super) struct SceneFileFetcher {
	/// 씬 파일의 폴더에서 본 경로 → 읽기 손잡이.
	pub(super) request: Rc<RefCell<dyn FnMut(&str) -> AssetLoadHandle>>,
	/// 받기 시작한 파일. (경로 → 손잡이)
	pub(super) table: HashMap<String, AssetLoadHandle>,
	/// 받은 FBX 가 가리키는 바깥 텍스처. (경로 → 읽은 바이트와 그 텍스처들, 프레임마다 다시 풀지 않는다)
	pub(super) fbx_texture_table: SceneFbxTextureTable,
	/// 받은 프리팹 파일. (경로 → 읽은 바이트와 그 안의 것, 꼴이 틀리면 None, 프레임마다 다시 풀지 않는다)
	pub(super) prefab_table: ScenePrefabDraftTable,
}

/// 받은 FBX 의 바깥 텍스처 표.
pub(super) type SceneFbxTextureTable = HashMap<String, (Rc<Vec<u8>>, Vec<MissingTexture>)>;

/// 받은 프리팹 파일의 표.
pub(super) type ScenePrefabDraftTable = HashMap<String, (Rc<Vec<u8>>, Option<Rc<ScenePrefab>>)>;

//==============================================================================
/// 읽은 프리팹 파일.
//==============================================================================
pub(super) struct ScenePrefab {
	color_space: ColorSpace,
	/// 재질. (이름은 "파일#이름")
	material_list: Vec<Value>,
	/// 물체. (이름과 부모는 파일의 것 그대로)
	object_list: Vec<Value>,
}

impl ScenePrefab {
	//==============================================================================
	/// 파일에서 읽기.
	//==============================================================================
	fn read(bytes: &[u8], file: &str) -> Result<ScenePrefab, String> {
		let data = parse_scene_text(&String::from_utf8_lossy(bytes)).map_err(|error_message| create_scene_error_with_cause("prefabUnreadable", format!("Scene3D: 프리팹 {} 을(를) 읽지 못했다. ({})", file, error_message), &[file], &error_message))?;
		let (material_list, object_list) = read_scene_prefab(&data, file);
		Ok(ScenePrefab { color_space: read_scene_color_space(data.get("colorSpace").and_then(Value::as_str)), material_list, object_list })
	}
}

impl SceneFileFetcher {
	//==============================================================================
	/// 파일들과, 그 가운데 FBX 가 가리키는 바깥 텍스처까지 받기 시작하기. (모두 끝났으면 true, given_file_table 의 것은 받지 않는다)
	/// - 텍스처는 찾을 자리를 차례대로 하나씩 받아 본다. (앞자리에 없으면 다음 자리, 부른 쪽이 새로 받을 것이 없을 때까지 다시 부른다)
	//==============================================================================
	fn request_files_with_textures(&mut self, key_list: &[String], given_file_table: &HashMap<String, Rc<Vec<u8>>>) -> bool {
		let request_list: Vec<String> = key_list.iter().filter(|key| !given_file_table.contains_key(*key)).cloned().collect();
		let is_finished = self.request_files(&request_list);
		let mut texture_file_list: Vec<String> = Vec::new();
		for key in key_list {
			let bytes = given_file_table.get(key).cloned().or_else(|| self.table.get(key).and_then(AssetLoadHandle::get_bytes));
			let Some(bytes) = bytes.filter(|bytes| read_scene_model_format(bytes) == Ok(SceneModelFormat::Fbx)) else {
				continue;
			};
			if !self.fbx_texture_table.get(key).is_some_and(|(read_bytes, _)| Rc::ptr_eq(read_bytes, &bytes)) {
				// 읽지 못한 까닭은 모형을 거는 일이 알린다.
				let missing_texture_list = read_scene_fbx(&bytes, key).map_or(Vec::new(), |fbx| fbx.missing_texture_list);
				self.fbx_texture_table.insert(key.clone(), (bytes, missing_texture_list));
			}
			for missing_texture in &self.fbx_texture_table[key].1 {
				let is_failed = |path: &str| self.table.get(path).is_some_and(|load_handle| load_handle.is_finished() && load_handle.get_bytes().is_none());
				let next_path = missing_texture.path_list.iter().map(|path| join_scene_path("", path)).find(|path| given_file_table.contains_key(path) || !is_failed(path));
				texture_file_list.extend(next_path.filter(|path| !given_file_table.contains_key(path)));
			}
		}
		self.request_files(&texture_file_list) && is_finished
	}

	//==============================================================================
	/// 프리팹이 쓸 파일들. (파일 자신과, 받았으면 그 안의 모형과 텍스처와 프리팹까지)
	///
	/// # 인자
	/// - `prefab_list`: 프리팹 파일의 경로.
	/// - `data`, `bake_data`: 씬 문서와 받은 lightmap.json.
	/// - `given_file_table`: 이미 받은 파일.
	/// - `find_prefab`: 이미 읽어 둔 프리팹 찾기.
	//==============================================================================
	fn list_prefab_files(&mut self, mut prefab_list: Vec<String>, data: &Map<String, Value>, bake_data: Option<&Value>, given_file_table: &HashMap<String, Rc<Vec<u8>>>, find_prefab: impl Fn(&str) -> Option<Rc<ScenePrefab>>) -> Vec<String> {
		let mut file_list: Vec<String> = Vec::new();
		let mut read_file_set: HashSet<String> = HashSet::new();
		while let Some(file) = prefab_list.pop() {
			let key = join_scene_path("", &file);
			if !read_file_set.insert(key.clone()) {
				continue;
			}
			let prefab = find_prefab(&key).or_else(|| {
				file_list.push(key.clone());
				let bytes = given_file_table.get(&key).cloned().or_else(|| self.table.get(&key).and_then(AssetLoadHandle::get_bytes))?;
				if !self.prefab_table.get(&key).is_some_and(|(read_bytes, _)| Rc::ptr_eq(read_bytes, &bytes)) {
					// 읽지 못한 까닭은 프리팹을 펼치는 일이 알린다.
					let prefab = ScenePrefab::read(&bytes, &key).ok().map(Rc::new);
					self.prefab_table.insert(key.clone(), (bytes, prefab));
				}
				self.prefab_table[&key].1.clone()
			});
			for object in prefab.iter().flat_map(|prefab| &prefab.object_list) {
				file_list.extend(list_object_files(data, object, bake_data, |name| prefab.as_ref()?.material_list.iter().find(|material| read_scene_name(material) == name)));
				prefab_list.extend(read_text(object, "prefab").map(String::from));
			}
		}
		file_list
	}

	//==============================================================================
	/// 파일들을 받기 시작하기. (모두 끝났으면 true, 실패도 끝난 것이고 까닭은 그 파일을 쓰는 일이 알린다)
	//==============================================================================
	fn request_files(&mut self, path_list: &[String]) -> bool {
		let mut is_finished = true;
		for path in path_list {
			let load_handle = self.table.entry(path.clone()).or_insert_with(|| (self.request.borrow_mut())(path));
			is_finished = is_finished && load_handle.is_finished();
		}
		is_finished
	}
}

//==============================================================================
/// 파일을 얻는 길.
//==============================================================================
pub(super) enum SceneFileSource {
	/// 없다. (set_file_bytes 로 준 것만)
	None,
	/// 그 자리에서 읽는 함수.
	Read(SceneReadFile3D),
	/// 받는 동안 기다리는 것.
	Fetch(SceneFileFetcher),
}

//==============================================================================
/// 텍스처 표의 칸.
//==============================================================================
struct SceneTexture {
	texture: GlTexture,
	/// 쓰는 재질의 수. (0 이 되면 지운다)
	count: usize,
}

//==============================================================================
/// 재질 표의 칸.
//==============================================================================
struct SceneMaterial {
	/// 지은 때의 문서 값의 번호. (문서가 바뀌면 다시 짓는다)
	serial: u64,
	settings: Value,
	textures: SceneTextureTable,
	texture_key_list: Vec<String>,
	/// 모형의 재질을 이어받지 않는 꼴. (물체가 나눠 쓴다)
	shared: Option<SceneDrawOptions>,
	/// 모형의 재질마다 이어받은 꼴. ((모형 열쇠, 재질 번호) → 꼴)
	variant_table: HashMap<(String, Option<usize>), SceneDrawOptions>,
}

//==============================================================================
/// 모형 표의 칸. (같은 파일은 한 번만 올려 나눠 쓴다)
//==============================================================================
struct SceneModel {
	file: String,
	source: SkinnedModel,
	json: Value,
	/// GLB 의 바이너리 덩어리. (그림을 다 풀면 놓는다, 다시 쓸 때 다시 읽는다)
	binary_buffer: Option<Vec<u8>>,
	/// FBX 의 그림. (json 의 textures 가 가리킨다, GLB 면 None)
	image_bytes_list: Option<Vec<Rc<Vec<u8>>>>,
	/// 다 읽지 못한 것을 알릴 글.
	warning_list: Vec<SceneModelWarning3D>,
	/// 쓰는 물체의 수.
	count: usize,
	/// 기본 자세의 상자. (모형 좌표)
	rest_bounds: Option<SceneBounds3D>,
	/// 기본 자세로 서 있는 물체가 같이 쓰는 인스턴스. (처음 그릴 때 짓는다)
	rest_model: Option<SkinnedModel>,
	/// 기본 자세의, 광선이 맞히는 모양.
	rest_ray_parts: Option<ScenePosedParts>,
	/// 클립 이름 → 클립이 지나는 자리의 상자.
	motion_bounds_table: HashMap<(String, bool), Option<SceneBounds3D>>,
	/// 툰과 Unlit 의 색 공간으로 따로 올린 그림. ((그림 번호, 색인지) → 텍스처)
	image_texture_table: HashMap<(usize, bool), GlTexture>,
	/// 모형 파일의 툰 재질. (MToon 을 따라 읽은 VRM 만)
	mtoon_set: Option<MtoonMaterialSet>,
}

//==============================================================================
/// 지형이나 뿌리기의 자료 표의 칸. (같은 파일은 하나를 나눠 쓴다)
//==============================================================================
struct SceneFieldData<T> {
	file: String,
	data: Rc<RefCell<T>>,
	/// 쓰는 물체의 수.
	count: usize,
	/// 읽은 뒤에 고쳤는지. (파일에 없는 것이라 물체를 빼도 남긴다)
	is_edited: bool,
	/// 지형의 높이나 구멍을 고친 차례 번호. (충돌이 다시 지을지 안다)
	height_revision: u64,
}

//==============================================================================
/// 지형 자료에서 바뀐 것. (update_object_terrain 이 무엇을 올릴지)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneTerrainChange {
	Heights,
	Weights,
	Holes,
}

//==============================================================================
/// 충돌과 길 찾기가 읽을 물체. (Scene3D::read_collision 이 빌려 준다, 원본 readCollisionRecords 의 칸)
//==============================================================================
pub(crate) struct SceneCollisionRecord<'a> {
	pub(crate) object: SceneObject3D,
	pub(crate) data: &'a Value,
	pub(crate) world_matrix: &'a Matrix4,
	/// 걸린 모형의 열쇠와 기본 자세의 모형.
	pub(crate) model: Option<(&'a str, &'a SkinnedModel)>,
	/// 지형 자료의 열쇠와 자료와 높이의 차례 번호.
	pub(crate) terrain: Option<(&'a str, Rc<RefCell<TerrainData>>, u64)>,
	/// 뿌리기 자료의 열쇠와 자료.
	pub(crate) foliage: Option<(&'a str, Rc<RefCell<FoliageData>>)>,
	/// 이 물체를 품은 프리팹을 놓은 물체의 값.
	pub(crate) root: Option<&'a Value>,
}

impl SceneCollisionRecord<'_> {
	//==============================================================================
	/// 모형의 기본 자세의 꼭짓점과 세모. (모형 좌표, 모형이 없으면 빈 것)
	//==============================================================================
	pub(crate) fn read_model_vertices(&self) -> (Vec<f32>, Vec<u32>) {
		self.model.map_or((Vec::new(), Vec::new()), |(_, model)| read_model_vertices(model))
	}
}

//==============================================================================
/// 도형 표의 칸. (같은 값의 기본 도형은 하나만 올려 나눠 쓴다, 쓰는 물체가 없으면 지운다)
//==============================================================================
struct SceneMesh {
	mesh: Rc<ToonMesh>,
	rest_bounds: Option<SceneBounds3D>,
	/// 광선이 맞히는 모양. (처음 맞혀 볼 때 짓는다)
	ray_part_list: Option<Rc<Vec<SceneRayPart>>>,
}

//==============================================================================
/// 모형의 드로어블에서 재질을 고르는 데 쓰는 값.
//==============================================================================
struct SceneDrawable {
	material_name: String,
	node_name: String,
	material_index: Option<usize>,
	material: Rc<LitMaterial>,
}

//==============================================================================
/// 물체가 쥔 모형이나 도형.
//==============================================================================
#[derive(Default)]
struct SceneObjectSource {
	/// 지금 걸린 모형이나 도형. (문서와 다르면 다시 읽는다)
	source_key: String,
	/// 모형 표의 열쇠.
	model_key: Option<String>,
	model: Option<SkinnedModel>,
	mesh: Option<Rc<ToonMesh>>,
	terrain: Option<SceneTerrain>,
	foliage: Option<SceneFoliage>,
	/// 지금 자세의, 광선이 맞히는 모양. (클립을 돌리는 모형만)
	ray_parts: Option<ScenePosedParts>,
	/// 기본 자세의 상자. (모형 좌표)
	rest_bounds: Option<SceneBounds3D>,
}

//==============================================================================
/// 물체의 그리기 꼴.
//==============================================================================
#[derive(Default)]
struct SceneObjectDrawing {
	/// 기본 도형의 꼴.
	options: SceneDrawOptions,
	/// 모형의 보이는 드로어블마다의 꼴.
	drawable_options_list: Vec<(usize, SceneDrawOptions)>,
	/// 숨긴 드로어블이 있는지.
	has_hidden_drawable: bool,
	is_shadow_caster: bool,
	/// 그리는 차례를 지켜야 하는지. (다른 물체와 메시를 나눠 쓰지 않는다)
	is_order_fixed: bool,
	/// 모형 파일의 툰 재질로 그리는 드로어블의 번호.
	mtoon_drawable_set: HashSet<usize>,
	/// 물체가 텍스처의 옮김을 정했는지.
	is_uv_transform_given: bool,
	/// 걸린 지형을 문서에 맞출 계획. (물체에 걸 때 쓰고 비운다)
	terrain_plan: Option<SceneTerrainPlan>,
	/// 걸린 뿌리기를 문서에 맞출 계획. (물체에 걸 때 쓰고 비운다)
	foliage_plan: Option<SceneFoliagePlan>,
}

//==============================================================================
/// 물체의 이름과, 바꾼 다음 이름. (손잡이가 이름을 빌려 줄 수 있게 앞의 이름을 지우지 않고 잇는다)
//==============================================================================
struct SceneObjectName {
	name: String,
	next: OnceCell<Rc<SceneObjectName>>,
}

//==============================================================================
/// 물체의 지금 상태.
//==============================================================================
struct SceneRecord {
	id: u64,
	/// 지금 이름. (손잡이와 나눠 든다)
	object_name: Rc<SceneObjectName>,
	/// 문서의 값. (문서의 objects 는 이것을 모은 것이다)
	data: Value,
	/// 문서의 값의 번호. (갈아 끼울 때마다 새 번호)
	data_serial: u64,
	source: SceneObjectSource,
	drawing: SceneObjectDrawing,
	time: f64,
	/// 돌릴 클립. (없으면 기본 자세)
	clip_name: Option<String>,
	/// 돌릴 클립의 길이.
	clip_duration: f64,
	/// 모형에 건 클립.
	applied_clip_name: Option<String>,
	is_pose_dirty: bool,
	world_matrix: Matrix4,
	model_matrix: Matrix4,
	world_bounds: Option<SceneBounds3D>,
	/// 기본 자세와 건 클립이 도는 동안의 자리를 합친 월드의 상자.
	world_motion_bounds: Option<SceneBounds3D>,
	is_shown: bool,
	/// 월드 행렬과 경계를 다시 셈할지.
	is_layout_dirty: bool,
	/// 마지막 셈에서 바뀌었는지. (딸린 물체도 다시 셈한다)
	is_layout_changed: bool,
	layout_serial: u64,
	/// 이 물체를 품은 프리팹을 놓은 문서의 물체의 번호. (문서의 물체면 None)
	root_id: Option<u64>,
	/// 놓은 물체에서 본 이름. ("가지/잎", 문서의 물체면 빈 글)
	part_name: String,
	/// 놓은 물체에서 본 부모의 이름. (놓은 물체에 바로 달렸으면 빈 글)
	part_parent_name: String,
	/// 놓은 물체에서 본, 뿌리기를 심는 면의 이름. (뿌리기가 아니면 빈 글)
	part_surface_name: String,
	/// 프리팹 안의 물체의 수. (안의 프리팹까지, record_list 에서 이 물체 바로 뒤에 있다)
	part_count: usize,
	/// 지금 펼친 프리팹. (문서와 다르면 다시 펼친다)
	prefab_key: String,
	/// 펼치며 읽은 프리팹 파일. (안의 프리팹까지)
	prefab_file_list: Vec<String>,
	/// 멀어서 안쪽을 읽지 않을지. (None 이면 아직 정하지 않았다)
	is_streamed_out: Option<bool>,
	/// 안쪽을 읽지 못했는지. (멀어졌다 다시 가까워지면 다시 읽는다)
	is_streaming_failed: bool,
}

//==============================================================================
/// 물체 하나의 고침. (되돌릴 앞의 값, 새로 더한 물체면 None)
//==============================================================================
struct SceneObjectChange {
	record_id: u64,
	previous: Option<(Value, u64)>,
	serial: u64,
}

//==============================================================================
/// 지었지만 아직 걸지 않은 물체. (원본이 그대로면 source 는 None, 펼친 프리팹이 그대로면 expansion 은 None)
//==============================================================================
struct SceneLoadedObject {
	record_id: u64,
	source: Option<SceneObjectSource>,
	drawing: SceneObjectDrawing,
	expansion: Option<SceneExpansion>,
}

//==============================================================================
/// 펼쳤지만 아직 씬에 넣지 않은 프리팹. (안의 물체는 모형과 재질까지 다 지은 것)
//==============================================================================
struct SceneExpansion {
	root_id: u64,
	prefab_key: String,
	file_list: Vec<String>,
	record_list: Vec<SceneRecord>,
}

//==============================================================================
/// 파일을 읽는 일의 꼴. (되돌릴 앞의 값을 함께 든다)
//==============================================================================
enum SceneTaskKind {
	/// 문서대로 모두 짓기. (컨텍스트를 되살린 뒤면 짓지 못한 구역과 물체만 알리고 나머지는 이어 짓는다)
	Build { is_restored: bool },
	/// 구역의 파일을 읽어 걸기.
	Section { section: SceneSection3D, previous: Option<Value>, next: Option<Value> },
	/// 재질을 문서에 맞추기.
	Material { name: String, previous: Option<(Value, u64)>, serial: u64 },
	/// 물체들을 문서에 맞추기. (하나라도 읽지 못하면 모두 되돌린다)
	Objects { change_list: Vec<SceneObjectChange>, source_id_list: Vec<u64>, previous_file: Option<(String, Option<Rc<Vec<u8>>>)> },
	/// 프리팹 파일을 다시 읽어 놓은 자리마다 갈아 끼우기. (given_file 은 함께 준 파일과 그 앞의 것)
	Prefab { file: String, given_file: Option<(Rc<Vec<u8>>, Option<Rc<Vec<u8>>>)> },
	/// 구역 하나를 프레임을 나눠 읽거나 내려놓기. (늘 줄의 맨 뒤에 하나뿐이다, expansion 은 읽던 것과 다 읽은 물체의 수)
	Streaming { record_id: u64, is_streamed_out: bool, expansion: Option<(SceneExpansion, usize)> },
}

impl SceneTaskKind {
	//==============================================================================
	/// 나눠 읽기인지. (다 읽었는지를 볼 때 세지 않고, 고침이 앞질러 간다)
	//==============================================================================
	fn is_streaming(&self) -> bool {
		matches!(self, SceneTaskKind::Streaming { .. })
	}
}

/// 일의 결과. (끝나기 전에는 None)
type SceneTaskResult = Rc<RefCell<Option<Result<(), String>>>>;

//==============================================================================
/// 줄에 선 일.
//==============================================================================
struct SceneTask {
	kind: SceneTaskKind,
	result: SceneTaskResult,
}

//==============================================================================
/// 씬의 속. (Scene3D 와 SceneObject3D 와 노드 뷰의 그리기 함수가 나눠 든다)
//==============================================================================
struct SceneState {
	color_space: ColorSpace,
	/// 씬 문서. (objects 는 자리만 두고 값은 record_list 가 든다)
	data: Map<String, Value>,
	/// 문서의 값에 붙이는 다음 번호. (같은 이름의 새 값을 앞의 것과 가른다)
	next_serial: u64,
	/// 구역의 값의 번호.
	section_serial_table: HashMap<SceneSection3D, u64>,
	/// 재질의 값의 번호. (이름 → 번호)
	material_serial_table: HashMap<String, u64>,
	file_source: SceneFileSource,
	/// set_file_bytes 로 받은 파일. (경로 → 바이트)
	given_file_table: HashMap<String, Rc<Vec<u8>>>,
	/// 파일을 다시 받을 때마다 오르는 번호. (경로 → 번호, 같은 경로의 새 파일을 앞의 것과 가른다)
	file_revision_table: HashMap<String, u32>,
	renderer: Rc<RefCell<ToonRenderer>>,
	/// 마지막 그리기의 카메라. (노드 뷰가 따라간다)
	camera: Rc<RefCell<Camera3D>>,
	post_process: Option<PostProcessStack>,
	/// 지금 후처리에 건 구역의 번호와 값.
	applied_post_process: Option<(u64, Value)>,
	/// 읽은 색 표. (열쇠, 표)
	color_lookup_file: Option<(String, ColorLookup)>,
	color_lookup_texture: Option<GlTexture>,
	screen_outline: Option<ScreenOutline>,
	applied_screen_outline: Option<(u64, Value)>,
	shadow_map: Option<ShadowMap>,
	applied_shadow: Option<(u64, Value)>,
	shadow_atlas: Option<ShadowAtlas>,
	applied_shadow_atlas: Value,
	environment_map: Option<EnvironmentMap>,
	/// 지금 환경맵을 지은 원본. (파일 이름과 해상도)
	environment_key: String,
	/// 툰 램프 텍스처. (텍스처 표의 열쇠)
	ramp_texture_key: Option<String>,
	lightmap_bake: Option<LightmapBake>,
	light_probes: Option<LightProbeGroup>,
	reflection_probes: Option<ReflectionProbeGroup>,
	/// 반사 프로브 무리를 지은 큐브의 한 변. (0 이면 품질 항목을 따른다)
	reflection_probe_resolution: i32,
	/// 빛이나 물체가 바뀌어 반사 프로브를 다시 찍을지. (저장했다 다시 읽은 화면과 같게)
	is_probe_dirty: bool,
	texture_table: HashMap<String, SceneTexture>,
	/// 갈아 끼운 재질이 쥐던 텍스처의 열쇠. (앞의 재질로 그리는 물체가 남아 있을 수 있어 일의 줄이 비면 놓는다)
	retired_texture_key_list: Vec<String>,
	material_table: HashMap<String, SceneMaterial>,
	/// 나눠 쓰는 툰 재질.
	toon_material_table: HashMap<String, Rc<ToonMaterial>>,
	model_table: HashMap<String, SceneModel>,
	/// 원본 열쇠 → 도형.
	mesh_table: HashMap<String, SceneMesh>,
	/// 지형 파일의 열쇠 → 지형 자료. (GPU 자원이 없어 컨텍스트를 잃어도 남는다, 고친 것은 물체를 빼도 남는다)
	terrain_data_table: HashMap<String, SceneFieldData<TerrainData>>,
	/// 뿌리기 파일의 열쇠 → 자료. (지형과 같은 규칙)
	foliage_data_table: HashMap<String, SceneFieldData<FoliageData>>,
	/// 툰 재질의 움직임에 아직 걸지 않은 시간. (그릴 때 건다)
	mtoon_delta_time: f64,
	/// 읽은 프리팹 파일. (경로 → 안의 것, GPU 자원이 없어 컨텍스트를 잃어도 남는다)
	prefab_table: HashMap<String, Rc<ScenePrefab>>,
	/// 프리팹의 재질. ("파일#이름" → 값과 그 번호)
	prefab_material_table: HashMap<String, (Value, u64)>,
	/// 재질을 적지 않은 기본 도형의 흰 Lit.
	default_mesh_options: Option<SceneDrawOptions>,
	/// 물체의 지금 상태. (문서의 objects 와 같은 차례)
	record_list: Vec<SceneRecord>,
	/// 이름 → record_list 의 자리.
	record_name_table: HashMap<String, usize>,
	/// 번호 → record_list 의 자리.
	record_id_table: HashMap<u64, usize>,
	/// 월드 행렬과 경계를 다시 셈할지. (바뀐 물체는 상태의 is_layout_dirty 가 켜진다)
	is_layout_dirty: bool,
	/// 월드 행렬을 다시 셈할 때마다 오르는 번호.
	layout_serial: u64,
	/// 물체에 단 빛의 월드 값.
	object_light_list: Vec<ToonPointLight>,
	/// 물체에 단 빛을 장면 빛에 걸지. (걸 때 내린다)
	is_object_light_dirty: bool,
	/// 물체에 달린 반사 프로브. (reflectionProbes 의 차례와 프로브, 물체가 움직이면 자리를 옮긴다)
	attached_probe_list: Vec<(usize, ReflectionProbe)>,
	caster_bounds: Option<SceneBounds3D>,
	scene_bounds: Option<SceneBounds3D>,
	/// 셰이더 시간 애니메이션의 시각.
	elapsed_time: f64,
	/// 파일을 읽는 일의 줄.
	task_list: VecDeque<SceneTask>,
	/// 나눠 읽기의 거리를 재는 자리. (None 이면 카메라의 눈)
	streaming_origin_list: Option<Vec<[f64; 3]>>,
	is_streaming_enabled: bool,
	/// 나눠 읽기가 한 프레임에 쓰는 시간. (밀리초)
	streaming_budget: f64,
	/// 나눠 다 읽어 이제 걸 프리팹. (load_object 가 다시 펼치지 않고 가져간다)
	prepared_expansion: Option<SceneExpansion>,
	/// GPU 자원을 지은 때의 컨텍스트를 잃은 수. (달라졌으면 자원이 사라진 것이라 다시 짓는다)
	context_loss_count: u32,
	/// 마지막으로 알린 그리기 오류. (프레임마다 되풀이해 알리지 않게)
	reported_error: String,
	is_destroyed: bool,
}

//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 펼친 프리팹을 가르는 열쇠. (파일과 구울 때의 이름, prefab 을 적지 않았으면 빈 글)
//==============================================================================
fn create_prefab_key(data: &Value) -> String {
	read_text(data, "prefab").map_or(String::new(), |file| format!("{}|{}|{}", join_scene_path("", file), read_text(data, "lightmapName").unwrap_or(""), read_given(data, "lightmapNames").map_or(String::new(), Value::to_string)))
}

//==============================================================================
/// 옮기기만 하는 물체인지. (지형과 뿌리기, 부모가 돌거나 커도 그 자리에 곧게 놓인다)
//==============================================================================
fn is_scene_upright(data: &Value) -> bool {
	read_given(data, "terrain").is_some() || read_given(data, "foliage").is_some()
}

//==============================================================================
/// 부모의 월드 행렬에 물체의 자리와 회전과 크기 곱하기.
//==============================================================================
fn apply_object_transform(world_matrix: &mut Matrix4, data: &Value) {
	if let Some([x, y, z]) = read_vector(data, "position") {
		world_matrix.translate(x, y, z);
	}
	if let Some([x, y, z, w]) = read_vector(data, "rotation") {
		world_matrix.multiply(&Matrix4::create_rotation_from_quaternion(Quaternion::create(x, y, z, w).normalize()));
	}
	if let Some([x, y, z]) = read_vector(data, "scale") {
		world_matrix.scale(x, y, z);
	}
	if is_scene_upright(data) {
		let [x, y, z] = read_matrix_position(world_matrix);
		*world_matrix = Matrix4::create_translation(x, y, z);
	}
}

//==============================================================================
/// 문서만 보고 셈한 물체의 월드 행렬. (씬을 짓기 전에 가까운 구역을 가리는 데 쓴다)
//==============================================================================
fn read_document_matrix(object_list: &[&Value], name: &str, depth: usize) -> Matrix4 {
	let Some(object) = object_list.iter().find(|object| read_scene_name(object) == name).filter(|_| depth <= object_list.len()) else {
		return Matrix4::create_identity();
	};
	let mut world_matrix = read_text(object, "parent").map_or_else(Matrix4::create_identity, |parent_name| read_document_matrix(object_list, parent_name, depth + 1));
	apply_object_transform(&mut world_matrix, object);
	world_matrix
}

//==============================================================================
/// 문서만 보고 고른, 처음에 읽을 프리팹 파일. (나눠 읽을 것은 카메라에서 가까운 것만)
//==============================================================================
fn list_near_prefabs(data: &Map<String, Value>, object_list: &[&Value]) -> Vec<String> {
	let camera = read_document_camera(data);
	let mut eye_position = camera.and_then(|camera| read_vector(camera, "eyePosition")).unwrap_or_else(|| Camera3D::new().get_eye_position().to_array());
	if let Some(parent_name) = camera.and_then(|camera| read_text(camera, "parent")) {
		eye_position = transform_position(&read_document_matrix(object_list, parent_name, 0), eye_position);
	}
	let is_near = |object: &Value| read_given(object, "streaming").is_none_or(|streaming| {
		read_streaming_distance(streaming, &read_document_matrix(object_list, read_scene_name(object), 0), &[eye_position]) <= read_number(streaming, "loadDistance").unwrap_or(0.0)
	});
	object_list.iter().filter_map(|object| read_text(object, "prefab").filter(|_| is_near(object))).map(String::from).collect()
}

//==============================================================================
/// 나눠 읽는 물체의 구역 상자. (월드)
//==============================================================================
fn read_streaming_bounds(streaming: &Value, world_matrix: &Matrix4) -> SceneBounds3D {
	let center: [f64; 3] = read_vector(streaming, "center").unwrap_or([0.0; 3]);
	let size: [f64; 3] = read_vector(streaming, "size").unwrap_or([0.0; 3]);
	SceneBounds3D { minimum: std::array::from_fn(|axis| center[axis] - size[axis] * 0.5), maximum: std::array::from_fn(|axis| center[axis] + size[axis] * 0.5) }.transform(world_matrix)
}

//==============================================================================
/// 구역의 상자까지의 거리. (자리가 여럿이면 가까운 것, 안이면 0)
///
/// # 인자
/// - `streaming`: 물체의 streaming.
/// - `world_matrix`: 물체의 월드 행렬.
/// - `origin_list`: 재는 자리들.
//==============================================================================
fn read_streaming_distance(streaming: &Value, world_matrix: &Matrix4, origin_list: &[[f64; 3]]) -> f64 {
	let bounds = read_streaming_bounds(streaming, world_matrix);
	origin_list.iter().map(|position| {
		let offset: [f64; 3] = std::array::from_fn(|axis| (bounds.minimum[axis] - position[axis]).max(0.0).max(position[axis] - bounds.maximum[axis]));
		hypot_list(&offset)
	}).fold(f64::INFINITY, f64::min)
}

//==============================================================================
/// 문서의 지금 카메라. (고르지 않았으면 첫 카메라, 없으면 None)
//==============================================================================
fn read_document_camera(data: &Map<String, Value>) -> Option<&Value> {
	let camera_list = read_scene_list(data, "cameras");
	let active_name = data.get("activeCamera").and_then(Value::as_str);
	camera_list.iter().find(|camera| Some(read_scene_name(camera)) == active_name).or_else(|| camera_list.first())
}

//==============================================================================
/// 자리나 방향 셋을 벡터로.
//==============================================================================
fn create_vector(values: [f64; 3]) -> Vector3 {
	Vector3::create(values[0], values[1], values[2])
}

//==============================================================================
/// 물체를 구웠을 때의 이름. (lightmapName, 없으면 물체의 이름)
//==============================================================================
fn read_lightmap_name(data: &Value) -> &str {
	read_text(data, "lightmapName").unwrap_or(read_scene_name(data))
}

//==============================================================================
/// 프리팹 안의 물체를 구웠을 때의 이름. (놓은 물체의 lightmapNames 에 적은 이름, 적지 않았으면 "놓은 물체/안의 물체")
/// - 라이트맵을 구운 뒤에 물체를 프리팹으로 묶어도 다시 굽지 않게 한다. 안의 프리팹에 적으면 그 안쪽은 "적은 이름/나머지" 가 된다.
//==============================================================================
pub(crate) fn read_part_lightmap_name(root_data: &Value, part_name: &str) -> String {
	if let Some(names) = root_data.get("lightmapNames").and_then(Value::as_object) {
		let mut length = Some(part_name.len());
		while let Some(end) = length {
			if let Some(name) = names.get(&part_name[..end]).and_then(Value::as_str) {
				return format!("{}{}", name, &part_name[end..]);
			}
			length = part_name[..end].rfind('/');
		}
	}
	format!("{}/{}", read_lightmap_name(root_data), part_name)
}

//==============================================================================
/// 칸의 글이 앞의 것이면 새 것으로. (이름을 바꿀 때 가리키던 자리)
//==============================================================================
fn replace_scene_text(record: &mut Value, name: &str, text: &str, new_text: &str) {
	if let Some(value) = record.get_mut(name).filter(|value| value.as_str() == Some(text)) {
		*value = Value::from(new_text);
	}
}

//==============================================================================
/// 래디언스 .hdr 파일인지. (첫머리의 "#?")
//==============================================================================
fn is_hdr_file(bytes: &[u8]) -> bool {
	bytes.len() > 2 && bytes.starts_with(b"#?")
}

//==============================================================================
/// 큐브 한 면의 선형 RGBA. (.hdr 은 그대로, 보통 그림은 sRGB 를 푼다)
//==============================================================================
fn read_face_pixels(bytes: &[u8]) -> Result<(usize, Vec<f32>), String> {
	if is_hdr_file(bytes) {
		let hdr_image = HdrImage::decode(bytes)?;
		return Ok((hdr_image.get_width() as usize, hdr_image.get_data().to_vec()));
	}
	let (width, _, pixels) = Image::decode_texture_straight_pixels(&convert_texture_image(bytes)?)?;
	let data = pixels.iter().enumerate().map(|(index, pixel)| {
		let value = *pixel as f64 * (1.0 / 255.0);
		(if index % 4 == 3 { value } else if value <= 0.04045 { value / 12.92 } else { crate::base::math::pow((value + 0.055) / 1.055, 2.4) }) as f32
	}).collect();
	Ok((width as usize, data))
}

//==============================================================================
/// 라이트맵 자료에서 모형이 새로 쓰인 파일의 이름. (원본 LightmapBake.readMeshFileName, 받기 앞이라 자료의 글에서 찾는다)
//==============================================================================
fn find_baked_mesh_file<'v>(bake_data: &'v Value, model_path: &str) -> Option<&'v str> {
	read_group(bake_data, "meshes").as_array()?.iter().find(|mesh| read_scene_name(mesh) == model_path).and_then(|mesh| read_text(mesh, "file"))
}

//==============================================================================
/// 구역이 읽을 파일들. (받기를 앞당길 때, 라이트맵은 자료를 받은 뒤에야 딸린 파일을 안다)
///
/// # 인자
/// - `data`: 씬 문서.
/// - `section`: 구역.
/// - `bake_data`: 받은 lightmap.json. (아직이면 None)
//==============================================================================
fn list_section_files(data: &Map<String, Value>, section: SceneSection3D, bake_data: Option<&Value>) -> Vec<String> {
	let settings = data.get(section.get_name()).unwrap_or(&EMPTY_VALUE);
	let mut file_list: Vec<String> = Vec::new();
	let list_face_files = |record: &Value| -> Vec<String> { read_group(record, "faceFiles").as_array().map_or(Vec::new(), |items| items.iter().filter_map(Value::as_str).map(String::from).collect()) };
	match section {
		SceneSection3D::Environment => {
			match read_text(settings, "file") {
				Some(file) => {
					file_list.push(String::from(file));
				}
				None => {
					file_list.extend(list_face_files(settings));
				}
			}
		}
		SceneSection3D::Toon => {
			file_list.extend(read_text(read_group(settings, "rampTexture"), "file").map(String::from));
		}
		SceneSection3D::PostProcess => {
			file_list.extend(read_text(read_group(settings, "colorLookup"), "file").map(String::from));
		}
		SceneSection3D::Lightmap => {
			if let Some(lightmap_file) = settings.as_str() {
				file_list.push(String::from(lightmap_file));
				if let Some(bake_data) = bake_data {
					let is_hdr = crate::core::engine::read_global_quality_snapshot().is_none_or(|(_, quality_values)| quality_values.lightmap_hdr);
					let directory = read_scene_directory(lightmap_file);
					for lightmap in read_group(bake_data, "lightmaps").as_array().map_or(&[][..], Vec::as_slice) {
						let color_file = read_text(lightmap, "colorRgbm").filter(|_| !is_hdr).or_else(|| read_text(lightmap, "color"));
						file_list.extend([color_file, read_text(lightmap, "direction")].into_iter().flatten().map(|file| join_scene_path(directory, file)));
					}
					file_list.extend(read_text(bake_data, "lightProbes").map(|file| join_scene_path(directory, file)));
				}
			}
		}
		SceneSection3D::LightProbes => {
			file_list.extend(settings.as_str().map(String::from));
		}
		SceneSection3D::ReflectionProbes => {
			file_list.extend(settings.as_array().map_or(&[][..], Vec::as_slice).iter().flat_map(list_face_files));
		}
		_ => {}
	}
	file_list
}

//==============================================================================
/// 물체 하나가 읽을 파일들. (모형과 쓰는 재질의 텍스처, 프리팹은 SceneFileFetcher::list_prefab_files)
//==============================================================================
fn list_object_files<'m>(data: &Map<String, Value>, object: &Value, bake_data: Option<&Value>, find_material: impl Fn(&str) -> Option<&'m Value>) -> Vec<String> {
	let mut file_list: Vec<String> = read_given(object, "terrain").map_or(Vec::new(), list_terrain_files);
	file_list.extend(read_given(object, "foliage").map_or(Vec::new(), list_foliage_files));
	if let Some(model_path) = read_text(object, "model") {
		let baked_file = bake_data.and_then(|bake_data| find_baked_mesh_file(bake_data, model_path)).map(|file| join_scene_path(read_scene_directory(data.get("lightmap").and_then(Value::as_str).unwrap_or("")), file));
		file_list.push(baked_file.unwrap_or_else(|| String::from(model_path)));
	}
	for material_name in read_object_material_names(object) {
		if let Some(material) = find_material(material_name) {
			file_list.extend(read_material_texture_entries(material).into_iter().map(|entry| entry.file));
		}
	}
	file_list
}

//==============================================================================
/// 행렬이 옮기는 자리.
//==============================================================================
fn read_matrix_position(matrix: &Matrix4) -> [f64; 3] {
	let elements = matrix.get_elements();
	[elements[12] as f64, elements[13] as f64, elements[14] as f64]
}

//==============================================================================
/// 모형의 드로어블에서 재질을 고르는 데 쓰는 값들.
//==============================================================================
fn read_scene_drawables(model: &SkinnedModel) -> Vec<SceneDrawable> {
	let node_list = model.get_node_list();
	model.get_drawable_list().iter().map(|drawable| SceneDrawable {
		material_name: drawable.material_name.clone(),
		node_name: drawable.node_index.and_then(|node_index| node_list.get(node_index)).map_or(String::new(), |node| node.name.clone()),
		material_index: drawable.mesh_description.material_index,
		material: drawable.material.clone(),
	}).collect()
}

//==============================================================================
/// 문서의 재질 찾기.
//==============================================================================
fn find_document_material<'m>(data: &'m Map<String, Value>, name: &str) -> Option<&'m Value> {
	read_scene_list(data, "materials").iter().find(|material| read_scene_name(material) == name)
}

//==============================================================================
/// 문서 전체가 읽을 파일들. (씬 파일의 폴더에서 본 경로)
//==============================================================================
fn list_document_files<'m>(data: &Map<String, Value>, object_list: &[&Value], bake_data: Option<&Value>, find_material: impl Fn(&str) -> Option<&'m Value>) -> Vec<String> {
	let mut file_list: Vec<String> = SceneSection3D::ALL.into_iter().flat_map(|section| list_section_files(data, section, bake_data)).collect();
	for object in object_list {
		file_list.extend(list_object_files(data, object, bake_data, &find_material));
	}
	file_list.extend(read_text(data.get("navigation").unwrap_or(&EMPTY_VALUE), "file").map(String::from));
	file_list.iter().map(|file| join_scene_path("", file)).collect()
}

impl SceneRecord {
	//==============================================================================
	/// 생성. (모형과 도형은 읽은 뒤에 건다)
	//==============================================================================
	fn new(id: u64, data: Value, data_serial: u64) -> SceneRecord {
		let time = read_number(read_group(&data, "animation"), "time").unwrap_or(0.0);
		SceneRecord {
			id,
			object_name: Rc::new(SceneObjectName { name: String::from(read_scene_name(&data)), next: OnceCell::new() }),
			data,
			data_serial,
			source: SceneObjectSource::default(),
			drawing: SceneObjectDrawing::default(),
			time,
			clip_name: None,
			clip_duration: 0.0,
			applied_clip_name: None,
			is_pose_dirty: true,
			world_matrix: Matrix4::create_identity(),
			model_matrix: Matrix4::create_identity(),
			world_bounds: None,
			world_motion_bounds: None,
			is_shown: true,
			is_layout_dirty: true,
			is_layout_changed: false,
			layout_serial: 0,
			root_id: None,
			part_name: String::new(),
			part_parent_name: String::new(),
			part_surface_name: String::new(),
			part_count: 0,
			prefab_key: String::new(),
			prefab_file_list: Vec::new(),
			is_streamed_out: None,
			is_streaming_failed: false,
		}
	}

	//==============================================================================
	/// 이름.
	//==============================================================================
	fn get_name(&self) -> &str {
		read_scene_name(&self.data)
	}

	//==============================================================================
	/// 안쪽 물체의 이름과 부모, 구울 때의 이름 쓰기. (놓은 물체의 이름에서)
	//==============================================================================
	fn write_part_name(&mut self, root_name: &str, root_data: &Value) {
		self.data["name"] = Value::from(format!("{}/{}", root_name, self.part_name));
		self.data["parent"] = Value::from(if self.part_parent_name.is_empty() { String::from(root_name) } else { format!("{}/{}", root_name, self.part_parent_name) });
		self.data["lightmapName"] = Value::from(read_part_lightmap_name(root_data, &self.part_name));
		if !self.part_surface_name.is_empty() {
			self.data["foliage"]["surface"] = Value::from(format!("{}/{}", root_name, self.part_surface_name));
		}
	}

	//==============================================================================
	/// 돌아간 클립의 시각을 문서에 적기. (돌지 않은 물체는 그대로)
	//==============================================================================
	fn write_animation_time(&mut self) {
		let time = self.time;
		if let Some(animation) = self.data.get_mut("animation").and_then(Value::as_object_mut) {
			if animation.get("time").and_then(Value::as_f64).unwrap_or(0.0) != time {
				animation.insert(String::from("time"), Value::from(time));
			}
		}
	}

	//==============================================================================
	/// 돌릴 클립 고르기. (이름을 적지 않으면 첫 클립, 모형에 없는 이름이면 알리고 기본 자세)
	//==============================================================================
	fn refresh_clip(&mut self) {
		(self.clip_name, self.clip_duration) = (None, 0.0);
		let (Some(animation), Some(model)) = (read_given(&self.data, "animation"), self.source.model.as_ref()) else {
			return;
		};
		let name_list = model.get_animation_name_list();
		let Some(clip_name) = read_text(animation, "clip").or(name_list.first().map(String::as_str)) else {
			return;
		};
		let Some(clip_index) = name_list.iter().rposition(|name| name == clip_name) else {
			eprintln!("Scene3D: 물체 \"{}\" 의 모형에 클립 \"{}\" 이(가) 없습니다. (있는 것: {})", self.get_name(), clip_name, name_list.join(", "));
			return;
		};
		self.clip_duration = model.get_animation_list()[clip_index].duration;
		self.clip_name = Some(String::from(clip_name));
	}


	//==============================================================================
	/// 캐릭터 그림자 칸에 드리우는 물체인지.
	//==============================================================================
	fn is_character_caster(&self) -> bool {
		self.drawing.options.values.casts_character_shadow || self.drawing.drawable_options_list.iter().any(|(_, options)| options.values.casts_character_shadow)
	}

	//==============================================================================
	/// 자세 셈하기. (클립의 시각이 바뀌었거나 모형이 바뀐 것만, 시각만으로 정해져 저장했다 다시 읽어도 같은 자세다)
	//==============================================================================
	fn refresh_pose(&mut self, gl: &GlContext, model_table: &HashMap<String, SceneModel>) {
		if !self.is_pose_dirty {
			return;
		}
		let Some(model) = self.source.model.as_mut() else {
			return;
		};
		self.is_pose_dirty = false;
		if self.applied_clip_name.is_some() && self.applied_clip_name != self.clip_name {
			// 앞 클립이 바꾼 모프 가중치가 남지 않게 새 인스턴스로 갈아 끼운다. (GPU 자원은 다시 올리지 않는다)
			if let Some(Ok(instance)) = self.source.model_key.as_ref().and_then(|model_key| model_table.get(model_key)).map(|entry| entry.source.create_instance()) {
				std::mem::replace(model, instance).destroy(gl);
			}
			self.applied_clip_name = None;
		}
		match &self.clip_name {
			Some(clip_name) => {
				if self.applied_clip_name.as_ref() != Some(clip_name) {
					model.play_animation(clip_name, 0.0);
					self.applied_clip_name = Some(clip_name.clone());
				}
				model.set_animation_loop(read_boolean(read_group(&self.data, "animation"), "isLoop") != Some(false));
				model.set_animation_time(self.time);
				model.update(0.0);
			}
			None => {
				model.apply_pose(&[]);
			}
		}
		if let Some(morph_weights) = self.data.get("morphWeights").and_then(Value::as_object) {
			for (target_name, weight) in morph_weights {
				model.set_morph_weight(target_name, weight.as_f64().unwrap_or(0.0));
			}
		}
	}

	//==============================================================================
	/// 모형마다 하나인 기본 자세의 인스턴스로 그리는지. (클립도 모프 가중치도 없고 그리는 차례를 지키지 않아도 되는 모형)
	//==============================================================================
	fn is_rest_model_drawn(&self) -> bool {
		self.source.model_key.is_some() && self.clip_name.is_none() && !self.drawing.is_order_fixed && read_given(&self.data, "morphWeights").is_none()
	}

	//==============================================================================
	/// 화면 비율 바깥선이 볼 거리와 세로 시야각. (물체의 배율로 나눈 값, MtoonMaterialSet::update_screen_outline 의 인자)
	//==============================================================================
	fn read_outline_view(&self, camera: &Camera3D) -> Option<(f64, f64)> {
		let elements = self.model_matrix.get_elements();
		let scale = (elements[4] * elements[4] + elements[5] * elements[5] + elements[6] * elements[6]).sqrt() as f64;
		if camera.is_orthographic() {
			return Some((camera.get_orthographic_height() * 0.5 / scale, std::f64::consts::FRAC_PI_2));
		}
		let center = self.world_bounds?.read_center();
		let eye_position = camera.get_eye_position();
		let (x, y, z) = (center[0] - eye_position.x, center[1] - eye_position.y, center[2] - eye_position.z);
		Some(((x * x + y * y + z * z).sqrt() / scale, camera.get_field_of_view()))
	}

	//==============================================================================
	/// 그리기 줄에 담기. (모형은 드로어블마다의 꼴로, 숨긴 드로어블은 그림자와 선에도 들지 않게 담지 않는다)
	//==============================================================================
	fn add_to_queue<'a>(&'a self, queue: &mut DrawQueue3D<'a>, model_table: &'a HashMap<String, SceneModel>, camera: &Camera3D, viewport_height: f64) {
		if let Some(terrain) = self.source.terrain.as_ref().and_then(SceneTerrain::get_terrain) {
			terrain.add_to_draw_queue(queue, camera, viewport_height, self.drawing.options.read_draw_options());
			return;
		}
		if let Some(foliage) = &self.source.foliage {
			foliage.get_foliage().add_to_draw_queue(queue);
			return;
		}
		if let Some(mesh) = &self.source.mesh {
			queue.add_mesh(mesh, &self.model_matrix, self.drawing.options.read_draw_options());
			return;
		}
		// 클립도 모프 가중치도 없는 물체는 모형마다 하나인 기본 자세의 것을 같이 쓴다. (그래서 한 번에 묶여 그려진다)
		let rest_model = if self.is_rest_model_drawn() { self.source.model_key.as_ref().and_then(|model_key| model_table.get(model_key)).and_then(|model_entry| model_entry.rest_model.as_ref()) } else { None };
		let Some(model) = rest_model.or(self.source.model.as_ref()) else {
			return;
		};
		let mtoon_set = self.source.model_key.as_ref().and_then(|model_key| model_table.get(model_key)).and_then(|model_entry| model_entry.mtoon_set.as_ref());
		let outline_view = mtoon_set.and_then(|_| self.read_outline_view(camera));
		let read_drawable_options = |drawable_index: usize, options: &'a SceneDrawOptions| match mtoon_set {
			Some(mtoon_set) if self.drawing.mtoon_drawable_set.contains(&drawable_index) => mtoon_set.write_scene_draw_options(drawable_index, options.read_draw_options(), self.drawing.is_uv_transform_given, outline_view),
			_ => options.read_draw_options(),
		};
		if !self.drawing.has_hidden_drawable {
			let drawable_options_list: Vec<DrawableOptions3D> = self.drawing.drawable_options_list.iter().map(|(drawable_index, options)| DrawableOptions3D { drawable: DrawableKey3D::Index(*drawable_index), options: read_drawable_options(*drawable_index, options) }).collect();
			queue.add_skinned_model(model, &self.model_matrix, ToonDrawOptions::default(), &drawable_options_list);
			return;
		}
		// add_skinned_model 과 같은 꼴과 차례.
		let shared_line_id = queue.get_item_count() as u32 % SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1;
		for (drawable_index, options) in &self.drawing.drawable_options_list {
			if let (Ok(mesh), Some(mut draw_options)) = (model.get_drawable_mesh(*drawable_index), read_skinned_draw_options(model, *drawable_index, &read_drawable_options(*drawable_index, options), &[])) {
				draw_options.line_id = draw_options.line_id.or(Some(shared_line_id));
				queue.add_mesh(mesh, &self.model_matrix, draw_options);
				if let Some(blended_material) = draw_options.mesh_material.and_then(|mesh_material| mesh_material.read_blended_pass_material()) {
					queue.add_mesh(mesh, &self.model_matrix, ToonDrawOptions { mesh_material: Some(blended_material), casts_shadow: false, casts_character_shadow: false, ..draw_options });
				}
			}
		}
	}
}

impl SceneState {
	//==============================================================================
	/// 생성. (빈 문서와 렌더러)
	//==============================================================================
	fn new(gl: &GlContext, color_space: ColorSpace, data: Map<String, Value>, file_source: SceneFileSource) -> Result<SceneState, String> {
		let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space })?;
		Ok(SceneState {
			color_space,
			data,
			next_serial: 1,
			section_serial_table: HashMap::new(),
			material_serial_table: HashMap::new(),
			file_source,
			given_file_table: HashMap::new(),
			file_revision_table: HashMap::new(),
			renderer: Rc::new(RefCell::new(renderer)),
			camera: Rc::new(RefCell::new(Camera3D::new())),
			post_process: None,
			applied_post_process: None,
			color_lookup_file: None,
			color_lookup_texture: None,
			screen_outline: None,
			applied_screen_outline: None,
			shadow_map: None,
			applied_shadow: None,
			shadow_atlas: None,
			applied_shadow_atlas: Value::Null,
			environment_map: None,
			environment_key: String::new(),
			ramp_texture_key: None,
			lightmap_bake: None,
			light_probes: None,
			reflection_probes: None,
			reflection_probe_resolution: 0,
			is_probe_dirty: false,
			texture_table: HashMap::new(),
			retired_texture_key_list: Vec::new(),
			material_table: HashMap::new(),
			toon_material_table: HashMap::new(),
			model_table: HashMap::new(),
			mesh_table: HashMap::new(),
			terrain_data_table: HashMap::new(),
			foliage_data_table: HashMap::new(),
			mtoon_delta_time: 0.0,
			prefab_table: HashMap::new(),
			prefab_material_table: HashMap::new(),
			default_mesh_options: None,
			record_list: Vec::new(),
			record_name_table: HashMap::new(),
			record_id_table: HashMap::new(),
			is_layout_dirty: true,
			layout_serial: 0,
			object_light_list: Vec::new(),
			is_object_light_dirty: false,
			attached_probe_list: Vec::new(),
			caster_bounds: None,
			scene_bounds: None,
			elapsed_time: 0.0,
			task_list: VecDeque::new(),
			streaming_origin_list: None,
			is_streaming_enabled: true,
			streaming_budget: DEFAULT_STREAMING_BUDGET,
			prepared_expansion: None,
			context_loss_count: glcontext::read_context_loss().1,
			reported_error: String::new(),
			is_destroyed: false,
		})
	}

	//==============================================================================
	/// GPU 자원을 지은 컨텍스트가 살아 있는지. (잃었거나 되살아난 뒤 아직 다시 짓지 않았으면 false)
	//==============================================================================
	fn is_context_alive(&self) -> bool {
		glcontext::read_context_loss() == (false, self.context_loss_count)
	}

	//==============================================================================
	/// 다음 번호 받기.
	//==============================================================================
	fn create_serial(&mut self) -> u64 {
		self.next_serial += 1;
		self.next_serial
	}

	//==============================================================================
	/// 구역의 값 읽기. (적지 않았으면 Null)
	//==============================================================================
	fn read_section(&self, section: SceneSection3D) -> &Value {
		self.data.get(section.get_name()).unwrap_or(&EMPTY_VALUE)
	}

	//==============================================================================
	/// 켠 구역의 값과 번호 읽기. (적지 않았거나 isEnabled 가 false 면 None)
	//==============================================================================
	fn read_enabled_section(&self, section: SceneSection3D) -> Option<(u64, Value)> {
		let value = self.read_section(section);
		(value.is_object() && read_boolean(value, "isEnabled") != Some(false)).then(|| (self.section_serial_table.get(&section).copied().unwrap_or(0), value.clone()))
	}

	//==============================================================================
	/// 구역의 값 쓰기. (None 이면 지운다)
	//==============================================================================
	fn write_section(&mut self, section: SceneSection3D, value: Option<Value>) {
		let serial = self.create_serial();
		self.section_serial_table.insert(section, serial);
		match value {
			Some(value) => {
				self.data.insert(String::from(section.get_name()), value);
			}
			None => {
				self.data.shift_remove(section.get_name());
			}
		}
	}

	//==============================================================================
	/// 문서의 목록 쓰기.
	//==============================================================================
	fn write_list(&mut self, name: &str, list: Vec<Value>) {
		self.data.insert(String::from(name), Value::Array(list));
	}

	//==============================================================================
	/// 저장할 문서. (물체의 값을 모아 제자리에 넣은 것)
	//==============================================================================
	fn read_document(&self) -> Value {
		let mut data = self.data.clone();
		if let Some(Value::Array(object_list)) = data.get_mut("objects") {
			*object_list = self.record_list.iter().filter(|record| record.root_id.is_none()).map(|record| record.data.clone()).collect();
		}
		Value::Object(data)
	}

	//==============================================================================
	/// 문서의 물체 목록을 물체의 상태로 옮기기. (문서에는 자리만 남긴다)
	//==============================================================================
	fn take_document_objects(&mut self) {
		if let Some(Value::Array(object_list)) = self.data.get_mut("objects") {
			for data in std::mem::take(object_list) {
				self.next_serial += 1;
				self.record_list.push(SceneRecord::new(self.next_serial, data, self.next_serial));
			}
		}
		self.refresh_record_tables();
	}

	//==============================================================================
	/// 이름과 번호의 찾기 표 다시 짓기. (물체의 자리가 바뀐 뒤에)
	//==============================================================================
	fn refresh_record_tables(&mut self) {
		self.record_name_table = self.record_list.iter().enumerate().map(|(index, record)| (String::from(record.get_name()), index)).collect();
		self.record_id_table = self.record_list.iter().enumerate().map(|(index, record)| (record.id, index)).collect();
	}

	//==============================================================================
	/// 이름으로 물체의 자리 찾기.
	//==============================================================================
	fn find_record_index(&self, name: &str) -> Option<usize> {
		self.record_name_table.get(name).copied()
	}

	//==============================================================================
	/// 라이트맵에 굽는 물체인지. (적지 않은 물체는 부모를 따른다, 프리팹 안의 물체는 놓은 물체까지)
	//==============================================================================
	fn is_light_bake_static(&self, record: &SceneRecord) -> bool {
		let mut next_record = Some(record);
		while let Some(record) = next_record {
			if let Some(is_static) = record.data.get("lightBaking").and_then(|light_baking| light_baking.get("isStatic")).and_then(Value::as_bool) {
				return is_static;
			}
			next_record = read_text(&record.data, "parent").and_then(|parent_name| self.find_record_index(parent_name)).map(|parent_index| &self.record_list[parent_index]);
		}
		false
	}

	//==============================================================================
	/// 번호로 물체 찾기.
	//==============================================================================
	fn find_record(&self, record_id: u64) -> Option<&SceneRecord> {
		self.record_id_table.get(&record_id).map(|record_index| &self.record_list[*record_index])
	}

	//==============================================================================
	/// 번호로 물체 찾기. (변경용)
	//==============================================================================
	fn find_record_mut(&mut self, record_id: u64) -> Option<&mut SceneRecord> {
		self.record_id_table.get(&record_id).map(|record_index| &mut self.record_list[*record_index])
	}

	//==============================================================================
	/// 물체들의 값 살피기. (꼴, 재질의 이름, 부모, 재질과 부모는 바뀐 것만 살핀다)
	///
	/// # 인자
	/// - `change_list`: 새 값과 앞의 값. (새 물체면 None)
	//==============================================================================
	fn check_objects(&self, change_list: &[(&Value, Option<&Value>)]) -> Result<(), String> {
		let mut material_name_set: Option<HashSet<&str>> = None;
		let mut parent_changed_list: Vec<&Value> = Vec::new();
		for (data, previous_data) in change_list {
			check_scene_object(data, &format!("물체 \"{}\"", read_scene_name(data)))?;
			let is_changed = |name: &str| previous_data.is_none_or(|previous_data| previous_data.get(name) != data.get(name));
			if is_changed("material") || is_changed("drawableMaterials") || is_changed("foliage") {
				let material_name_set = material_name_set.get_or_insert_with(|| read_scene_list(&self.data, "materials").iter().map(read_scene_name).collect());
				for material_name in read_object_material_names(data) {
					if !material_name_set.contains(material_name) {
						return Err(create_scene_error("materialMissing", format!("Scene3D: 물체 \"{}\" 의 재질 \"{}\" 이(가) 없다. 재질을 먼저 짓는다.", read_scene_name(data), material_name), &[material_name], &[&format!("objects \"{}\"", read_scene_name(data))]));
					}
				}
			}
			if is_changed("parent") {
				parent_changed_list.push(data);
			}
		}
		let next_table: HashMap<&str, &Value> = change_list.iter().map(|(data, _)| (read_scene_name(data), *data)).collect();
		check_scene_parents(&parent_changed_list, |name| next_table.get(name).copied().or_else(|| self.find_record_index(name).map(|record_index| &self.record_list[record_index]).filter(|record| record.root_id.is_none()).map(|record| &record.data)))
	}

	//==============================================================================
	/// 물체의 문서 바꾸기. (자세와 배치를 다시 셈하게 한다)
	///
	/// # 돌려줌
	/// 앞의 값과 그 번호. (뺀 물체면 None)
	//==============================================================================
	fn replace_object_data(&mut self, record_id: u64, data: Value, data_serial: u64) -> Option<(Value, u64)> {
		self.is_layout_dirty = true;
		self.is_probe_dirty = true;
		let record = self.find_record_mut(record_id)?;
		let previous_data = std::mem::replace(&mut record.data, data);
		let previous_serial = std::mem::replace(&mut record.data_serial, data_serial);
		if !is_same_scene_value(previous_data.get("animation"), record.data.get("animation")) {
			record.time = read_number(read_group(&record.data, "animation"), "time").unwrap_or(0.0);
			record.refresh_clip();
			record.is_pose_dirty = true;
		}
		if previous_data.get("morphWeights") != record.data.get("morphWeights") {
			record.is_pose_dirty = true;
		}
		if previous_data.get("prefab") != record.data.get("prefab") || previous_data.get("streaming") != record.data.get("streaming") {
			record.is_streaming_failed = false; // 고친 값으로 다시 읽어 본다.
		}
		record.is_layout_dirty = true;
		Some((previous_data, previous_serial))
	}

	//==============================================================================
	/// 물체 여럿의 값 고치기. (모두 살핀 뒤에 바꾼다, 파일을 읽지 못하면 모두 앞의 값으로)
	///
	/// # 인자
	/// - `entry_list`: 물체의 번호와 고칠 칸. (같은 물체를 거듭 주면 이어 고친다)
	/// - `file`: 받은 파일. (경로, 바이트, 경로는 같아도 파일이 바뀐 것으로 본다)
	//==============================================================================
	fn change_objects(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, entry_list: Vec<(u64, &Map<String, Value>)>, file: Option<(&str, &[u8])>) -> Result<SceneTaskResult, String> {
		let mut next_list: Vec<(u64, Value)> = Vec::with_capacity(entry_list.len());
		let mut next_index_table: HashMap<u64, usize> = HashMap::with_capacity(entry_list.len());
		for (record_id, changes) in entry_list {
			let Some(record) = self.find_record_mut(record_id) else {
				return Err(String::from("Scene3D: 뺀 물체는 고치지 못한다."));
			};
			if record.root_id.is_some() {
				let name = String::from(record.get_name());
				return Err(self.create_part_error(&name));
			}
			if changes.get("name").is_some_and(|name| name.as_str() != Some(record.get_name())) {
				return Err(String::from("Scene3D: 물체의 이름은 바꾸지 못한다. (rename_object 로 바꾼다)"));
			}
			record.write_animation_time();
			match next_index_table.get(&record_id) {
				Some(next_index) => {
					let next_data = merge_scene_record(Some(&next_list[*next_index].1), changes);
					next_list[*next_index].1 = next_data;
				}
				None => {
					next_index_table.insert(record_id, next_list.len());
					next_list.push((record_id, merge_scene_record(Some(&record.data), changes)));
				}
			}
		}
		self.check_objects(&next_list.iter().map(|(record_id, data)| (data, self.find_record(*record_id).map(|record| &record.data))).collect::<Vec<(&Value, Option<&Value>)>>())?;
		let previous_file = file.map(|(path, bytes)| {
			let previous_bytes = self.given_file_table.get(&join_scene_path("", path)).cloned();
			self.write_given_file(path, Some(Rc::new(bytes.to_vec())));
			(String::from(path), previous_bytes)
		});
		let serial = self.create_serial();
		let mut change_list: Vec<SceneObjectChange> = Vec::with_capacity(next_list.len());
		let mut source_id_list: Vec<u64> = Vec::new();
		for (record_id, data) in next_list {
			let previous = self.replace_object_data(record_id, data, serial);
			if let (Some((previous_data, _)), Some(record)) = (&previous, self.find_record(record_id)) {
				if previous_file.is_some() || SOURCE_VALUE_NAME_LIST.into_iter().any(|name| !is_same_scene_value(previous_data.get(name), record.data.get(name))) {
					source_id_list.push(record_id);
				}
			}
			change_list.push(SceneObjectChange { record_id, previous, serial });
		}
		if source_id_list.is_empty() {
			return Ok(create_finished_result());
		}
		self.submit_task(gl, renderer, SceneTaskKind::Objects { change_list, source_id_list, previous_file })
	}

	//==============================================================================
	/// 재질의 문서 바꾸기. (없던 이름이면 뒤에 더한다, None 이면 지운다)
	//==============================================================================
	fn replace_material_data(&mut self, name: &str, material: Option<(Value, u64)>) {
		let mut material_list = read_scene_list(&self.data, "materials").to_vec();
		let index = material_list.iter().position(|entry| read_scene_name(entry) == name);
		match (material, index) {
			(Some((material, serial)), index) => {
				self.material_serial_table.insert(String::from(name), serial);
				match index {
					Some(index) => {
						material_list[index] = material;
					}
					None => {
						material_list.push(material);
					}
				}
			}
			(None, Some(index)) => {
				self.material_serial_table.remove(name);
				material_list.remove(index);
			}
			(None, None) => {}
		}
		self.write_list("materials", material_list);
	}

	//==============================================================================
	/// 줄에 선 일이 되돌릴 물체의 앞 값과 재질의 앞 값. (그 사이 바꾼 이름이 따라 바뀌게)
	//==============================================================================
	fn list_held_values(&mut self) -> (Vec<&mut Value>, Vec<&mut Value>) {
		let (mut object_list, mut material_list) = (Vec::new(), Vec::new());
		for task in &mut self.task_list {
			match &mut task.kind {
				SceneTaskKind::Objects { change_list, .. } => {
					object_list.extend(change_list.iter_mut().filter_map(|change| change.previous.as_mut()).map(|(data, _)| data));
				}
				SceneTaskKind::Material { previous, .. } => {
					material_list.extend(previous.as_mut().map(|(material, _)| material));
				}
				_ => {}
			}
		}
		(object_list, material_list)
	}

	//==============================================================================
	/// 재질의 이름 바꾸기. (Scene3D::rename_material)
	//==============================================================================
	fn rename_material(&mut self, name: &str, new_name: &str) -> Result<(), String> {
		let is_named = |material: &Value, material_name: &str| read_scene_name(material) == material_name;
		if !read_scene_list(&self.data, "materials").iter().any(|material| is_named(material, name)) {
			return Err(create_scene_error("materialMissing", format!("Scene3D: 재질 \"{}\" 이(가) 없다.", name), &[name], &[]));
		}
		if new_name.is_empty() {
			return Err(create_scene_error("nameMissing", String::from("Scene3D: 재질의 name 이(가) 없다."), &[], &[]));
		}
		if new_name == name {
			return Ok(());
		}
		if read_scene_list(&self.data, "materials").iter().any(|material| is_named(material, new_name)) || self.prefab_material_table.contains_key(new_name) {
			return Err(create_scene_error("nameRepeated", format!("Scene3D: 재질의 이름 \"{}\" 이(가) 겹친다.", new_name), &[new_name], &[]));
		}
		let rename_material = |data: &mut Value| {
			replace_scene_text(data, "material", name, new_name);
			for entry in data.get_mut("drawableMaterials").and_then(Value::as_array_mut).into_iter().flatten() {
				replace_scene_text(entry, "material", name, new_name);
			}
			for foliage_type in data.get_mut("foliage").and_then(|foliage| foliage.get_mut("types")).and_then(Value::as_array_mut).into_iter().flatten() {
				for level in foliage_type.get_mut("levels").and_then(Value::as_array_mut).into_iter().flatten() {
					replace_scene_text(level, "material", name, new_name);
				}
			}
		};
		self.record_list.iter_mut().for_each(|record| rename_material(&mut record.data));
		let (object_list, material_list) = self.list_held_values();
		object_list.into_iter().for_each(rename_material);
		material_list.into_iter().for_each(|material| replace_scene_text(material, "name", name, new_name));
		for task in &mut self.task_list {
			if let SceneTaskKind::Material { name: task_name, .. } = &mut task.kind {
				if task_name == name {
					*task_name = String::from(new_name);
				}
			}
		}
		for material in self.data.get_mut("materials").and_then(Value::as_array_mut).into_iter().flatten() {
			replace_scene_text(material, "name", name, new_name);
		}
		if let Some(serial) = self.material_serial_table.remove(name) {
			self.material_serial_table.insert(String::from(new_name), serial);
		}
		if let Some(material_entry) = self.material_table.remove(name) {
			self.material_table.insert(String::from(new_name), material_entry);
		}
		Ok(())
	}

	//==============================================================================
	/// 물체의 이름 바꾸기. (Scene3D::rename_object)
	//==============================================================================
	fn rename_object(&mut self, name: &str, new_name: &str) -> Result<(), String> {
		let record_index = self.find_record_index(name).ok_or_else(|| create_scene_error("objectMissing", format!("Scene3D: 물체 \"{}\" 이(가) 없다.", name), &[name], &[]))?;
		if new_name.is_empty() {
			return Err(create_scene_error("nameMissing", String::from("Scene3D: 물체의 name 이(가) 없다."), &[], &[]));
		}
		if self.record_list[record_index].root_id.is_some() {
			return Err(self.create_part_error(name));
		}
		if new_name == name {
			return Ok(());
		}
		let part_range = record_index + 1..record_index + 1 + self.record_list[record_index].part_count;
		for next_name in std::iter::once(String::from(new_name)).chain(self.record_list[part_range.clone()].iter().map(|part| format!("{}/{}", new_name, part.part_name))) {
			if self.find_record_index(&next_name).is_some() {
				return Err(create_scene_error("nameRepeated", format!("Scene3D: 물체의 이름 \"{}\" 이(가) 겹친다.", next_name), &[&next_name], &[]));
			}
		}
		let has_lightmap = self.read_section(SceneSection3D::Lightmap).is_string();
		// "house/door" 처럼 놓은 프리팹 안의 물체를 가리키던 칸도 앞의 이름이 따라 바뀐다.
		let inner_prefix = read_given(&self.record_list[record_index].data, "prefab").map(|_| format!("{}/", name));
		let document_name_set: HashSet<String> = self.record_list.iter().filter(|record| record.root_id.is_none()).map(|record| String::from(record.get_name())).collect();
		let replace_reference = |record: &mut Value, key: &str| {
			let Some(value) = record.get_mut(key) else {
				return;
			};
			let next_reference = match value.as_str() {
				Some(reference) if reference == name => String::from(new_name),
				Some(reference) if inner_prefix.as_ref().is_some_and(|prefix| reference.starts_with(prefix.as_str())) && !document_name_set.contains(reference) => format!("{}{}", new_name, &reference[name.len()..]),
				_ => return,
			};
			*value = Value::from(next_reference);
		};
		let rename_object = |data: &mut Value| {
			if read_scene_name(data) == name {
				if has_lightmap && read_given(data, "lightmapName").is_none() && ["mesh", "model", "prefab"].into_iter().any(|name| read_given(data, name).is_some()) {
					data["lightmapName"] = Value::from(name);
				}
				replace_scene_text(data, "name", name, new_name);
			}
			replace_reference(data, "parent");
			if let Some(foliage) = data.get_mut("foliage") {
				replace_reference(foliage, "surface");
			}
		};
		self.record_list.iter_mut().for_each(|record| rename_object(&mut record.data));
		self.list_held_values().0.into_iter().for_each(rename_object);
		for camera in self.data.get_mut("cameras").and_then(Value::as_array_mut).into_iter().flatten() {
			if let Some(fit_settings) = camera.get_mut("fit") {
				replace_reference(fit_settings, "object");
			}
		}
		for list_name in ["cameras", "reflectionProbes"] {
			self.data.get_mut(list_name).and_then(Value::as_array_mut).into_iter().flatten().for_each(|attached| replace_reference(attached, "parent"));
		}
		let record = &mut self.record_list[record_index];
		let object_name = Rc::new(SceneObjectName { name: String::from(new_name), next: OnceCell::new() });
		let previous_name = std::mem::replace(&mut record.object_name, object_name.clone());
		let _ = previous_name.next.set(object_name);
		let root_data = record.data.clone();
		for part in &mut self.record_list[part_range] {
			part.write_part_name(new_name, &root_data);
			let part_name = Rc::new(SceneObjectName { name: String::from(part.get_name()), next: OnceCell::new() });
			let previous_name = std::mem::replace(&mut part.object_name, part_name.clone());
			let _ = previous_name.next.set(part_name);
		}
		self.refresh_record_tables();
		Ok(())
	}

	//==============================================================================
	/// 물체의 차례 바꾸기. (Scene3D::reorder_object_list)
	//==============================================================================
	fn reorder_objects(&mut self, name_list: &[&str], next_name: Option<&str>) -> Result<(), String> {
		let mut moved_index_list: Vec<usize> = Vec::with_capacity(name_list.len());
		let mut is_moved_list = vec![false; self.record_list.len()];
		for name in name_list {
			let record_index = self.find_record_index(name).ok_or_else(|| create_scene_error("objectMissing", format!("Scene3D: 물체 \"{}\" 이(가) 없다.", name), &[name], &[]))?;
			if self.record_list[record_index].root_id.is_some() {
				return Err(self.create_part_error(name));
			}
			if !std::mem::replace(&mut is_moved_list[record_index], true) {
				moved_index_list.push(record_index);
			}
		}
		let next_index = match next_name {
			Some(next_name) => self.find_record_index(next_name).filter(|next_index| !is_moved_list[*next_index]).ok_or_else(|| format!("Scene3D: 물체 \"{}\" 앞에 놓지 못한다. (없거나 옮기는 물체다)", next_name))?,
			None => self.record_list.len(),
		};
		if self.record_list.get(next_index).is_some_and(|record| record.root_id.is_some()) {
			return Err(self.create_part_error(next_name.unwrap_or("")));
		}
		// 프리팹 안의 물체는 놓은 물체를 따라간다.
		let part_count_list: Vec<usize> = self.record_list.iter().map(|record| record.part_count).collect();
		let is_document_list: Vec<bool> = self.record_list.iter().map(|record| record.root_id.is_none()).collect();
		let mut slot_list: Vec<Option<SceneRecord>> = std::mem::take(&mut self.record_list).into_iter().map(Some).collect();
		let index_list = (0..next_index).filter(|record_index| !is_moved_list[*record_index]).chain(moved_index_list).chain((next_index..is_moved_list.len()).filter(|record_index| !is_moved_list[*record_index]));
		self.record_list = index_list.filter(|record_index| is_document_list[*record_index]).flat_map(|record_index| record_index..=record_index + part_count_list[record_index]).filter_map(|record_index| slot_list[record_index].take()).collect();
		self.refresh_record_tables();
		self.is_probe_dirty = true;
		Ok(())
	}

	//==============================================================================
	/// 지금 카메라의 값. (고르지 않았으면 첫 카메라, 없으면 None)
	//==============================================================================
	fn read_active_camera(&self) -> Option<&Value> {
		read_document_camera(&self.data)
	}

	//==============================================================================
	/// 카메라의 값 고치기. (없는 이름이면 새로 짓는다)
	//==============================================================================
	fn change_camera(&mut self, name: &str, values: &Map<String, Value>) -> Result<(), String> {
		let mut camera_list = read_scene_list(&self.data, "cameras").to_vec();
		let index = camera_list.iter().position(|camera| read_scene_name(camera) == name);
		let named_record = serde_json::json!({ "name": name });
		let mut changes = values.clone();
		changes.insert(String::from("name"), Value::from(name));
		let next_camera = merge_scene_record(Some(index.map_or(&named_record, |index| &camera_list[index])), &changes);
		check_scene_camera(&next_camera, &format!("cameras \"{}\"", name))?;
		check_scene_attachments(std::slice::from_ref(&next_camera), "cameras", |object_name| self.is_parent_name(object_name))?;
		match index {
			Some(index) => {
				camera_list[index] = next_camera;
			}
			None => {
				camera_list.push(next_camera);
			}
		}
		self.write_list("cameras", camera_list);
		Ok(())
	}

	//==============================================================================
	/// 파일의 번호. (다시 받을 때마다 오른다)
	//==============================================================================
	fn read_file_revision(&self, path: &str) -> u32 {
		self.file_revision_table.get(&join_scene_path("", path)).copied().unwrap_or(0)
	}

	//==============================================================================
	/// 이미 받은 파일 넣기. (같은 내용이면 그대로 둔다)
	//==============================================================================
	fn write_given_file(&mut self, path: &str, bytes: Option<Rc<Vec<u8>>>) {
		let key = join_scene_path("", path);
		if self.given_file_table.get(&key) == bytes.as_ref() {
			return;
		}
		*self.file_revision_table.entry(key.clone()).or_insert(0) += 1;
		// 붓으로 고쳐 남겨 둔 앞 파일의 자료는 놓는다.
		self.terrain_data_table.retain(|_, data_entry| data_entry.count > 0 || join_scene_path("", &data_entry.file) != key);
		self.foliage_data_table.retain(|_, data_entry| data_entry.count > 0 || join_scene_path("", &data_entry.file) != key);
		match bytes {
			Some(bytes) => {
				self.given_file_table.insert(key, bytes);
			}
			None => {
				self.given_file_table.remove(&key);
			}
		}
	}

	//==============================================================================
	/// 파일 읽기. (받아 둔 것, 받은 것, 읽는 함수의 차례)
	//==============================================================================
	fn read_bytes(&mut self, path: &str) -> Result<Rc<Vec<u8>>, String> {
		let key = join_scene_path("", path);
		if let Some(bytes) = self.given_file_table.get(&key) {
			return Ok(bytes.clone());
		}
		match &mut self.file_source {
			SceneFileSource::None => {
				Err(create_scene_error("fileUnreadable", format!("Scene3D: 파일 {} 을(를) 읽을 함수가 없다. (Scene3DOptions 의 read_file 이나 set_file_bytes)", key), &[], &[&key]))
			}
			SceneFileSource::Read(read_file) => {
				read_file(&key).map(Rc::new)
			}
			SceneFileSource::Fetch(fetcher) => {
				fetcher.request_files(std::slice::from_ref(&key));
				let load_handle = &fetcher.table[&key];
				load_handle.get_bytes().ok_or_else(|| create_scene_error("fileUnreadable", format!("Scene3D: 파일을 받지 못했다. ({})", load_handle.get_error_message().unwrap_or_else(|| key.clone())), &[], &[&key]))
			}
		}
	}

	//==============================================================================
	/// 받은 라이트맵 자료. (받기를 앞당길 때 딸린 파일을 알려고 본다)
	//==============================================================================
	fn read_fetched_bake(&self) -> Option<Value> {
		let key = join_scene_path("", self.read_section(SceneSection3D::Lightmap).as_str()?);
		let bytes = match (&self.file_source, self.given_file_table.get(&key)) {
			(_, Some(bytes)) => bytes.clone(),
			(SceneFileSource::Fetch(fetcher), None) => fetcher.table.get(&key)?.get_bytes()?,
			_ => {
				return None;
			}
		};
		serde_json::from_slice(&bytes).ok()
	}

	//==============================================================================
	/// 일이 쓸 파일을 받기 시작하기. (모두 받았으면 true, 그 자리에서 읽는 씬이면 늘 true)
	//==============================================================================
	fn prepare_task_files(&mut self, kind: &SceneTaskKind) -> bool {
		if !matches!(self.file_source, SceneFileSource::Fetch(_)) {
			return true;
		}
		if let SceneTaskKind::Streaming { is_streamed_out: true, .. } = kind {
			return true;
		}
		let streamed_out_id_set: HashSet<u64> = if kind.is_streaming() { HashSet::new() } else { self.list_streamed_out() };
		// 자료를 받으면 딸린 파일이 드러나므로, 새로 받을 것이 없을 때까지 되풀이한다.
		loop {
			let bake_data = self.read_fetched_bake();
			let file_list: Vec<String> = match kind {
				SceneTaskKind::Build { .. } => {
					let object_list: Vec<&Value> = self.record_list.iter().map(|record| &record.data).collect();
					list_document_files(&self.data, &object_list, bake_data.as_ref(), |name| self.find_material(name))
				}
				SceneTaskKind::Section { section, .. } => {
					let mut file_list = list_section_files(&self.data, *section, bake_data.as_ref());
					if *section == SceneSection3D::Lightmap {
						// 구운 폴더가 바뀌면 모형 파일도 바뀔 수 있다.
						file_list.extend(self.record_list.iter().flat_map(|record| list_object_files(&self.data, &record.data, bake_data.as_ref(), |name| self.find_material(name))));
					}
					else if *section == SceneSection3D::Environment {
						file_list.extend(list_section_files(&self.data, SceneSection3D::ReflectionProbes, None));
					}
					file_list
				}
				SceneTaskKind::Material { name, .. } => {
					self.record_list.iter().filter(|record| read_object_material_names(&record.data).contains(&name.as_str())).flat_map(|record| list_object_files(&self.data, &record.data, bake_data.as_ref(), |name| self.find_material(name))).collect()
				}
				SceneTaskKind::Objects { source_id_list, .. } => {
					source_id_list.iter().filter_map(|record_id| self.find_record(*record_id)).flat_map(|record| list_object_files(&self.data, &record.data, bake_data.as_ref(), |name| self.find_material(name))).collect()
				}
				SceneTaskKind::Prefab { .. } | SceneTaskKind::Streaming { .. } => Vec::new(),
			};
			let is_prefab_user = |record: &SceneRecord| match kind {
				SceneTaskKind::Build { .. } => true,
				SceneTaskKind::Objects { source_id_list, .. } => source_id_list.contains(&record.id),
				SceneTaskKind::Prefab { file, .. } => record.prefab_file_list.contains(file),
				SceneTaskKind::Streaming { record_id, .. } => record.id == *record_id,
				_ => false,
			};
			let prefab_list: Vec<String> = self.record_list.iter().filter(|record| record.root_id.is_none() && !streamed_out_id_set.contains(&record.id)).filter_map(|record| read_text(&record.data, "prefab").filter(|_| is_prefab_user(record))).map(String::from).collect();
			let SceneFileSource::Fetch(fetcher) = &mut self.file_source else {
				return true;
			};
			let reloaded_file = if let SceneTaskKind::Prefab { file, .. } = kind { Some(file.as_str()) } else { None };
			let mut key_list: Vec<String> = file_list.iter().map(|file| join_scene_path("", file)).collect();
			key_list.extend(fetcher.list_prefab_files(prefab_list, &self.data, bake_data.as_ref(), &self.given_file_table, |file| self.prefab_table.get(file).filter(|_| reloaded_file != Some(file)).cloned()).iter().map(|file| join_scene_path("", file)));
			let previous_count = fetcher.table.len();
			let is_finished = fetcher.request_files_with_textures(&key_list, &self.given_file_table);
			if !is_finished {
				return false;
			}
			if fetcher.table.len() == previous_count {
				return true;
			}
		}
	}

	//==============================================================================
	/// 파일을 읽는 일 맡기기. (부른 차례대로 하나씩, 그 자리에서 끝낼 수 있으면 끝낸다)
	///
	/// # 돌려줌
	/// 일의 결과가 담길 자리. 그 자리에서 실패했으면 까닭을 담은 Err. (문서와 화면은 앞의 값으로 돌아갔다)
	//==============================================================================
	fn submit_task(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, kind: SceneTaskKind) -> Result<SceneTaskResult, String> {
		let result: SceneTaskResult = Rc::new(RefCell::new(None));
		if !self.is_context_alive() {
			// 잃은 동안의 고침은 문서에만 남는다. 되살리면 문서대로 다시 짓는다.
			if let SceneTaskKind::Prefab { file, .. } = &kind {
				self.forget_prefab(file);
			}
			*result.borrow_mut() = Some(Ok(()));
			return Ok(result);
		}
		// 나눠 읽던 구역은 뒤로 미룬다. 읽어 둔 것에 닿는 고침이면 그 구역은 처음부터 다시 읽는다.
		if !matches!(kind, SceneTaskKind::Objects { previous_file: None, .. }) {
			self.restart_streaming(gl, renderer, &kind);
		}
		let streaming_task = self.task_list.pop_back_if(|task| task.kind.is_streaming());
		self.task_list.push_back(SceneTask { kind, result: result.clone() });
		self.task_list.extend(streaming_task);
		self.process_tasks(gl, renderer, false);
		let error_message = match &*result.borrow() {
			Some(Err(error_message)) => Some(error_message.clone()),
			_ => None,
		};
		error_message.map_or(Ok(result), Err)
	}

	//==============================================================================
	/// 줄에 선 일 이어 하기. (파일을 다 받은 것까지)
	///
	/// # 인자
	/// - `is_streaming_continued`: 나눠 읽던 구역도 한 프레임의 몫만큼 이어 읽을지.
	//==============================================================================
	fn process_tasks(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, is_streaming_continued: bool) {
		while let Some(mut task) = self.task_list.pop_front() {
			if (task.kind.is_streaming() && !is_streaming_continued) || !self.prepare_task_files(&task.kind) {
				self.task_list.push_front(task);
				return;
			}
			let result = match &mut task.kind {
				SceneTaskKind::Streaming { record_id, is_streamed_out, expansion } => {
					match self.run_streaming(gl, renderer, *record_id, *is_streamed_out, expansion) {
						Ok(false) => {
							self.task_list.push_front(task);
							return;
						}
						result => result.map(|_| ()),
					}
				}
				kind => self.run_task(gl, renderer, kind),
			};
			self.keep_navigation_file();
			for model_entry in self.model_table.values_mut() {
				model_entry.binary_buffer = None;
			}
			// 나눠 읽던 구역이 뒤에 있으면 그 구역의 파일도 여기 들었다.
			if let SceneFileSource::Fetch(fetcher) = &mut self.file_source {
				if self.task_list.is_empty() || !self.task_list.iter().all(|task| task.kind.is_streaming()) {
					fetcher.table.clear();
					fetcher.fbx_texture_table.clear();
					fetcher.prefab_table.clear();
				}
			}
			if let Err(error_message) = &result {
				self.revert_task(gl, renderer, task.kind);
				// 결과를 볼 손잡이를 아무도 들지 않으면 여기서 알린다.
				if Rc::strong_count(&task.result) == 1 {
					self.report_error(error_message.clone());
				}
			}
			*task.result.borrow_mut() = Some(result);
		}
		self.release_retired_textures(gl, renderer);
	}

	//==============================================================================
	/// 나눠 읽던 구역을 처음부터 다시 읽게 하기. (읽어 둔 물체는 놓는다)
	//==============================================================================
	fn restart_streaming(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, kind: &SceneTaskKind) {
		if let (SceneTaskKind::Prefab { file, .. }, SceneFileSource::Fetch(fetcher)) = (kind, &mut self.file_source) {
			fetcher.table.remove(file);
			fetcher.prefab_table.remove(file);
		}
		let expansion = self.task_list.back_mut().and_then(|task| match &mut task.kind {
			SceneTaskKind::Streaming { expansion, .. } => expansion.take(),
			_ => None,
		});
		if let Some((expansion, _)) = expansion {
			self.release_expansion(gl, renderer, expansion);
		}
	}

	//==============================================================================
	/// 나눠 읽기의 거리를 재는 자리. (정한 것이 없으면 카메라의 눈, 아직 그리지 않은 씬은 문서의 카메라)
	//==============================================================================
	fn read_streaming_origins(&mut self) -> Vec<[f64; 3]> {
		if let Some(origin_list) = &self.streaming_origin_list {
			return origin_list.clone();
		}
		if let Some(settings) = self.read_active_camera().cloned() {
			let aspect_ratio = self.camera.borrow().get_aspect_ratio();
			self.apply_camera(&settings, aspect_ratio, true);
		}
		vec![self.camera.borrow().get_eye_position().to_array()]
	}

	//==============================================================================
	/// 나눠 읽기의 거리를 잴 때 카메라를 맞출 상자. (구역은 안쪽 대신 구역 상자로 센다. 안쪽으로 세면 읽을 때마다 카메라가 물러나 읽기와 내려놓기가 되풀이된다)
	///
	/// # 인자
	/// - `target_id`: 맞출 물체의 번호. (장면 전체면 None)
	//==============================================================================
	fn read_streaming_fit_bounds(&self, target_id: Option<u64>) -> Option<SceneBounds3D> {
		if let Some(target_id) = target_id {
			let record = self.find_record(target_id)?;
			let zone_record = record.root_id.and_then(|root_id| self.find_record(root_id)).unwrap_or(record);
			return match read_given(&zone_record.data, "streaming") {
				Some(streaming) => Some(read_streaming_bounds(streaming, &zone_record.world_matrix)),
				None => record.world_motion_bounds,
			};
		}
		let mut bounds = None;
		let mut is_zone_part = false;
		// 프리팹 안의 물체는 놓은 물체 바로 뒤에 선다.
		for record in &self.record_list {
			if record.root_id.is_none() {
				let streaming = read_given(&record.data, "streaming");
				is_zone_part = streaming.is_some();
				if let Some(streaming) = streaming {
					bounds = unite_bounds(bounds, Some(read_streaming_bounds(streaming, &record.world_matrix)));
					continue;
				}
			}
			if record.is_shown && record.part_count == 0 && !is_zone_part {
				bounds = unite_bounds(bounds, record.world_motion_bounds);
			}
		}
		bounds
	}

	//==============================================================================
	/// 멀어서 안쪽을 읽지 않을 물체인지. (아직 정하지 않은 것은 지금 거리로 정한다)
	//==============================================================================
	fn is_streamed_out(&mut self, record_id: u64) -> bool {
		let Some(record) = self.find_record_mut(record_id) else {
			return false;
		};
		let Some(streaming) = read_given(&record.data, "streaming").filter(|_| record.root_id.is_none()).cloned() else {
			record.is_streamed_out = None;
			return false;
		};
		if let Some(is_streamed_out) = record.is_streamed_out {
			return is_streamed_out;
		}
		let is_streamed_out = self.is_streaming_enabled && {
			let origin_list = self.read_streaming_origins();
			self.refresh_layout();
			let world_matrix = self.find_record(record_id).map_or_else(Matrix4::create_identity, |record| record.world_matrix);
			read_streaming_distance(&streaming, &world_matrix, &origin_list) > read_number(&streaming, "loadDistance").unwrap_or(0.0)
		};
		if let Some(record) = self.find_record_mut(record_id) {
			record.is_streamed_out = Some(is_streamed_out);
		}
		is_streamed_out
	}

	//==============================================================================
	/// 멀어서 안쪽을 읽지 않을 물체들의 번호. (그 파일은 받지 않는다)
	//==============================================================================
	fn list_streamed_out(&mut self) -> HashSet<u64> {
		let record_id_list: Vec<u64> = self.record_list.iter().filter(|record| read_given(&record.data, "streaming").is_some()).map(|record| record.id).collect();
		record_id_list.into_iter().filter(|record_id| self.is_streamed_out(*record_id)).collect()
	}

	//==============================================================================
	/// 읽거나 내려놓을 물체들. (내려놓을 것이 먼저, 그다음 가까운 차례)
	///
	/// # 돌려줌
	/// 물체의 번호와, 내려놓을지.
	//==============================================================================
	fn list_streaming_changes(&mut self) -> Vec<(u64, bool)> {
		if !self.record_list.iter().any(|record| record.root_id.is_none() && read_given(&record.data, "streaming").is_some()) {
			return Vec::new();
		}
		let is_enabled = self.is_streaming_enabled;
		let origin_list = if is_enabled { self.read_streaming_origins() } else { Vec::new() };
		self.refresh_layout();
		let mut change_list: Vec<(u64, bool, f64)> = Vec::new();
		for record in self.record_list.iter_mut().filter(|record| record.root_id.is_none()) {
			let Some(streaming) = read_given(&record.data, "streaming") else {
				continue;
			};
			let load_distance = read_number(streaming, "loadDistance").unwrap_or(0.0);
			let unload_distance = read_number(streaming, "unloadDistance").unwrap_or(load_distance * STREAMING_UNLOAD_RATIO);
			let distance = if is_enabled { read_streaming_distance(streaming, &record.world_matrix, &origin_list) } else { 0.0 };
			let is_loaded = !record.prefab_key.is_empty();
			if distance > unload_distance {
				record.is_streaming_failed = false;
				// 프리팹을 잊은 뒤라 열쇠가 비었어도 안쪽이 남아 있으면 비운다.
				if is_loaded || record.part_count > 0 {
					change_list.push((record.id, true, -1.0));
				}
			}
			else if !is_loaded && !record.is_streaming_failed && distance <= load_distance {
				change_list.push((record.id, false, distance));
			}
		}
		change_list.sort_by(|first, second| first.2.total_cmp(&second.2));
		change_list.into_iter().map(|(record_id, is_streamed_out, _)| (record_id, is_streamed_out)).collect()
	}

	//==============================================================================
	/// 나눠 읽을 것 하나 줄에 세우기. (줄이 비었을 때만, 읽기는 그리기가 이어 간다)
	//==============================================================================
	fn update_streaming(&mut self) {
		if self.is_destroyed || !self.is_context_alive() || !self.task_list.is_empty() {
			return;
		}
		if let Some((record_id, is_streamed_out)) = self.list_streaming_changes().first().copied() {
			self.task_list.push_back(SceneTask { kind: SceneTaskKind::Streaming { record_id, is_streamed_out, expansion: None }, result: Rc::new(RefCell::new(None)) });
		}
	}

	//==============================================================================
	/// 나눠 읽기 한 걸음. (한 프레임의 몫만큼 물체를 읽고, 다 읽으면 한꺼번에 건다)
	///
	/// # 돌려줌
	/// 끝났으면 true, 다음 프레임에 이어 읽을 것이 남았으면 false.
	//==============================================================================
	fn run_streaming(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, record_id: u64, is_streamed_out: bool, pending: &mut Option<(SceneExpansion, usize)>) -> Result<bool, String> {
		let start_time = Instant::now();
		// 그 사이 빼거나 고친 물체면 할 일이 달라졌다.
		let record = self.find_record(record_id).filter(|record| read_given(&record.data, "streaming").is_some() && if is_streamed_out { !record.prefab_key.is_empty() || record.part_count > 0 } else { record.prefab_key.is_empty() });
		let root = record.map(|record| (record.data.clone(), String::from(record.get_name())));
		let prefab_key = root.as_ref().map_or(String::new(), |(data, _)| create_prefab_key(data));
		if let Some((expansion, _)) = pending.take_if(|(expansion, _)| expansion.prefab_key != prefab_key) {
			self.release_expansion(gl, renderer, expansion);
		}
		let Some((data, name)) = root else {
			return Ok(true);
		};
		if is_streamed_out {
			if let Some(record) = self.find_record_mut(record_id) {
				record.is_streamed_out = Some(true);
			}
			self.sync_records(gl, renderer, &[record_id])?;
			self.release_unused_prefabs();
			return Ok(true);
		}
		let create_error = |error_message: String| format!("Scene3D: 물체 \"{}\" 의 구역을 읽지 못했습니다. ({})", name, error_message);
		let (mut expansion, mut loaded_count) = match pending.take() {
			Some(pending) => pending,
			None => {
				let mut expansion = SceneExpansion { root_id: record_id, prefab_key, file_list: Vec::new(), record_list: Vec::new() };
				self.create_parts((record_id, &data), &join_scene_path("", read_text(&data, "prefab").unwrap_or("")), "", &mut Vec::new(), &mut expansion).map_err(create_error)?;
				(expansion, 0)
			}
		};
		let first_count = loaded_count;
		while loaded_count < expansion.record_list.len() {
			if loaded_count > first_count && start_time.elapsed().as_secs_f64() * 1000.0 >= self.streaming_budget {
				*pending = Some((expansion, loaded_count));
				return Ok(false);
			}
			if let Err(error_message) = self.load_expansion_part(gl, renderer, &mut expansion.record_list[loaded_count]) {
				self.release_expansion(gl, renderer, expansion);
				return Err(create_error(error_message));
			}
			loaded_count += 1;
		}
		// 읽는 동안 놓은 물체의 이름을 바꿨을 수 있다.
		for part in &mut expansion.record_list {
			part.write_part_name(&name, &data);
			part.object_name = Rc::new(SceneObjectName { name: String::from(part.get_name()), next: OnceCell::new() });
		}
		if let Some(record) = self.find_record_mut(record_id) {
			record.is_streamed_out = Some(false);
		}
		self.prepared_expansion = Some(expansion);
		let result = self.sync_records(gl, renderer, &[record_id]);
		if let Some(expansion) = self.prepared_expansion.take() {
			self.release_expansion(gl, renderer, expansion);
		}
		result.map(|_| true).map_err(create_error)
	}

	//==============================================================================
	/// 아무도 쓰지 않는 프리팹의 문서와 재질 놓기. (구역을 내려놓은 뒤, 재질이 쥔 텍스처까지)
	//==============================================================================
	fn release_unused_prefabs(&mut self) {
		let used_file_set: HashSet<String> = self.record_list.iter().flat_map(|record| record.prefab_file_list.iter().cloned()).collect();
		let unused_file_list: Vec<String> = self.prefab_table.keys().filter(|file| !used_file_set.contains(*file)).cloned().collect();
		for file in unused_file_list {
			let Some(prefab) = self.forget_prefab(&file) else {
				continue;
			};
			prefab.material_list.iter().for_each(|material| self.delete_material_entry(read_scene_name(material)));
		}
	}

	//==============================================================================
	/// 받은 길 찾기 메시를 남기기. (씬을 짓는 데는 쓰지 않아, 게임이 read_file_bytes 로 읽을 때까지 준 파일로 둔다)
	//==============================================================================
	fn keep_navigation_file(&mut self) {
		let Some(key) = read_text(self.data.get("navigation").unwrap_or(&EMPTY_VALUE), "file").map(|file| join_scene_path("", file)) else {
			return;
		};
		if self.given_file_table.contains_key(&key) {
			return;
		}
		if let SceneFileSource::Fetch(fetcher) = &self.file_source {
			if let Some(bytes) = fetcher.table.get(&key).and_then(AssetLoadHandle::get_bytes) {
				self.given_file_table.insert(key, bytes);
			}
		}
	}

	//==============================================================================
	/// 일 하나 하기.
	//==============================================================================
	fn run_task(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, kind: &SceneTaskKind) -> Result<(), String> {
		match kind {
			SceneTaskKind::Build { is_restored } => {
				for section in SceneSection3D::ALL {
					let mut result = self.apply_section(gl, renderer, section);
					if result.is_ok() && self.is_section_load_needed(section) {
						result = self.load_section(gl, renderer, section);
					}
					if let Err(error_message) = result {
						if !is_restored {
							return Err(error_message);
						}
						self.report_error(format!("컨텍스트를 되살린 뒤 구역 {} 을(를) 다시 짓지 못했습니다. ({})", section.get_name(), error_message));
					}
				}
				if !is_restored {
					return self.sync_objects(gl, renderer, |_| true);
				}
				// 잃은 동안 더하거나 고친 물체는 파일을 읽어 보지 못했다. 하나를 읽지 못해도 나머지는 짓는다.
				for record_id in self.record_list.iter().map(|record| record.id).collect::<Vec<u64>>() {
					if let Err(error_message) = self.sync_records(gl, renderer, &[record_id]) {
						let name = self.find_record(record_id).map_or(String::new(), |record| String::from(record.get_name()));
						self.report_error(format!("컨텍스트를 되살린 뒤 물체 \"{}\" 을(를) 다시 짓지 못했습니다. ({})", name, error_message));
					}
				}
				Ok(())
			}
			SceneTaskKind::Section { section, .. } => {
				self.load_section(gl, renderer, *section)
			}
			SceneTaskKind::Material { name, .. } => {
				if !self.record_list.iter().any(|record| read_object_material_names(&record.data).contains(&name.as_str())) {
					self.delete_material_entry(name);
					return Ok(());
				}
				self.sync_objects(gl, renderer, |record| read_object_material_names(&record.data).contains(&name.as_str()))
			}
			SceneTaskKind::Objects { source_id_list, .. } => {
				self.sync_records(gl, renderer, source_id_list)
			}
			SceneTaskKind::Prefab { file, .. } => {
				self.reload_prefab(gl, renderer, file)
			}
			SceneTaskKind::Streaming { .. } => Ok(()), // process_tasks 가 run_streaming 으로 나눠 한다.
		}
	}

	//==============================================================================
	/// 실패한 일의 문서 되돌리기. (그 사이 다시 고친 것은 건드리지 않는다)
	//==============================================================================
	fn revert_task(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, kind: SceneTaskKind) {
		match kind {
			SceneTaskKind::Build { .. } => {}
			SceneTaskKind::Streaming { record_id, .. } => {
				if let Some(record) = self.find_record_mut(record_id) {
					record.is_streaming_failed = true;
					record.is_streamed_out = Some(true);
				}
				self.release_unused_prefabs();
			}
			SceneTaskKind::Section { section, previous, next } => {
				if is_same_scene_value(self.data.get(section.get_name()), next.as_ref()) {
					self.write_section(section, previous);
					if let Err(error_message) = self.apply_section(gl, renderer, section) {
						self.report_error(error_message);
					}
				}
			}
			SceneTaskKind::Material { name, previous, serial } => {
				if self.material_serial_table.get(&name) == Some(&serial) {
					self.replace_material_data(&name, previous);
					// 먼저 맞춘 물체는 새 값의 재질을 쥐고 있다.
					if let Err(error_message) = self.sync_objects(gl, renderer, |record| read_object_material_names(&record.data).contains(&name.as_str())) {
						self.report_error(error_message);
					}
				}
			}
			SceneTaskKind::Prefab { file, given_file } => {
				if let Some((bytes, previous_bytes)) = given_file {
					if self.given_file_table.get(&file).is_some_and(|given_bytes| Rc::ptr_eq(given_bytes, &bytes)) {
						self.write_given_file(&file, previous_bytes);
					}
				}
			}
			SceneTaskKind::Objects { change_list, previous_file, .. } => {
				let mut added_name_list: Vec<String> = Vec::new();
				for SceneObjectChange { record_id, previous, serial } in change_list {
					match previous {
						Some((previous_data, previous_serial)) => {
							if self.find_record(record_id).is_some_and(|record| record.data_serial == serial) {
								self.replace_object_data(record_id, previous_data, previous_serial);
							}
						}
						None => {
							added_name_list.extend(self.find_record(record_id).map(|record| String::from(record.get_name())));
						}
					}
				}
				self.delete_objects(gl, renderer, added_name_list.iter().map(String::as_str));
				if let Some((file, previous_bytes)) = previous_file {
					self.write_given_file(&file, previous_bytes);
				}
			}
		}
	}

	//==============================================================================
	/// 그리기 오류 알리기. (같은 글은 한 번만)
	//==============================================================================
	fn report_error(&mut self, error_message: String) {
		if self.reported_error != error_message {
			eprintln!("Scene3D: {}", error_message.strip_prefix("Scene3D: ").unwrap_or(&error_message));
			self.reported_error = error_message;
		}
	}

	//==============================================================================
	/// 잃었던 컨텍스트가 되살아났으면 다시 짓기. (줄에 섰던 일은 조용히 끝내고 문서대로 모두 짓는다)
	//==============================================================================
	fn refresh_context(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) {
		let (is_lost, loss_count) = glcontext::read_context_loss();
		if is_lost || loss_count == self.context_loss_count {
			return;
		}
		self.release_resources(gl, renderer);
		match ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: self.color_space }) {
			Ok(new_renderer) => {
				*renderer = new_renderer;
			}
			Err(error_message) => {
				self.report_error(error_message);
				return;
			}
		}
		self.context_loss_count = loss_count;
		self.task_list.push_back(SceneTask { kind: SceneTaskKind::Build { is_restored: true }, result: Rc::new(RefCell::new(None)) });
		let result = self.task_list.back().map(|task| task.result.clone());
		self.process_tasks(gl, renderer, false);
		if let Some(Err(error_message)) = result.and_then(|result| result.borrow().clone()) {
			self.report_error(format!("컨텍스트를 되살린 뒤 씬을 다시 짓지 못했습니다. ({})", error_message));
		}
	}

	//==============================================================================
	/// GPU 자원 모두 놓기. (지울 때와 컨텍스트를 되살릴 때, 문서는 그대로)
	//==============================================================================
	fn release_resources(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) {
		for task in std::mem::take(&mut self.task_list) {
			if let SceneTaskKind::Prefab { file, .. } = &task.kind {
				self.forget_prefab(file);
			}
			*task.result.borrow_mut() = Some(Ok(()));
			if let SceneTaskKind::Streaming { expansion: Some((expansion, _)), .. } = task.kind {
				self.release_expansion(gl, renderer, expansion);
			}
		}
		if let SceneFileSource::Fetch(fetcher) = &mut self.file_source {
			fetcher.table.clear();
		}
		for record_index in 0..self.record_list.len() {
			let record = &mut self.record_list[record_index];
			let source = std::mem::take(&mut record.source);
			record.drawing = SceneObjectDrawing::default();
			record.clip_name = None;
			record.applied_clip_name = None;
			record.is_layout_dirty = true;
			self.release_source(gl, renderer, source);
		}
		for name in self.material_table.keys().cloned().collect::<Vec<String>>() {
			self.delete_material_entry(&name);
		}
		for (_, toon_material) in self.toon_material_table.drain() {
			renderer.delete_material(gl, &toon_material);
		}
		for model_key in self.model_table.keys().cloned().collect::<Vec<String>>() {
			self.delete_model_entry(gl, renderer, &model_key);
		}
		self.default_mesh_options = None;
		let light_set = renderer.get_light_set_mut();
		let light_environment = light_set.get_light_environment_mut();
		light_environment.set_environment_map(None);
		light_environment.set_lightmaps(&[]);
		light_environment.set_light_probes(None);
		light_environment.set_reflection_probes(None);
		light_set.get_light_response_mut().set_ramp_texture(None, true);
		renderer.set_shadow(None, DEFAULT_SHADOW_STRENGTH);
		renderer.set_local_shadows(None, 1.0);
		self.delete_post_process(gl);
		self.color_lookup_file = None;
		self.delete_screen_outline(gl);
		self.delete_shadow_map(gl, renderer);
		if let Some(shadow_atlas) = self.shadow_atlas.take() {
			shadow_atlas.destroy(gl);
		}
		if let Some(environment_map) = self.environment_map.take() {
			environment_map.destroy(gl);
		}
		self.environment_key.clear();
		if let Some(mut lightmap_bake) = self.lightmap_bake.take() {
			lightmap_bake.destroy(gl);
		}
		if let Some(light_probes) = self.light_probes.take() {
			light_probes.destroy(gl);
		}
		if let Some(reflection_probes) = self.reflection_probes.take() {
			reflection_probes.destroy(gl);
		}
		self.reflection_probe_resolution = 0;
		self.is_probe_dirty = false;
		self.ramp_texture_key = None;
		self.retired_texture_key_list.clear();
		for (_, texture_entry) in self.texture_table.drain() {
			renderer.delete_texture(gl, texture_entry.texture);
		}
		renderer.destroy(gl);
		self.is_layout_dirty = true;
		self.caster_bounds = None;
		self.scene_bounds = None;
	}

	//==============================================================================
	/// 구역의 값을 엔진 객체에 걸기. (파일을 읽어야 하는 것은 앞의 것을 그대로 두고 값만)
	//==============================================================================
	fn apply_section(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, section: SceneSection3D) -> Result<(), String> {
		if !self.is_context_alive() {
			return Ok(());
		}
		self.is_probe_dirty = true;
		match section {
			SceneSection3D::Light | SceneSection3D::Fog => {
				apply_light_settings(renderer.get_light_set_mut(), self.read_section(SceneSection3D::Light), self.read_section(SceneSection3D::Fog), &self.object_light_list);
				self.is_object_light_dirty = false;
			}
			SceneSection3D::Environment => {
				self.apply_environment(gl, renderer)?;
			}
			SceneSection3D::Toon => {
				if read_given(self.read_section(SceneSection3D::Toon), "rampTexture").is_none() {
					let previous_key = self.ramp_texture_key.take();
					apply_toon_settings(renderer, self.read_section(SceneSection3D::Toon), None);
					if let Some(previous_key) = previous_key {
						self.release_texture(gl, renderer, &previous_key);
					}
					return Ok(());
				}
				let ramp_texture = self.ramp_texture_key.as_ref().and_then(|key| self.texture_table.get(key)).map(|entry| entry.texture);
				apply_toon_settings(renderer, self.read_section(SceneSection3D::Toon), ramp_texture);
			}
			// 앞머리 그림자와 후처리, 바깥선, 그림자는 그릴 때 문서대로 짓고 건다. 구운 것은 읽은 뒤에 건다.
			_ => {}
		}
		Ok(())
	}

	//==============================================================================
	/// 구역이 파일을 읽어야 하는지. (지금 걸린 것과 문서가 다를 때)
	//==============================================================================
	fn is_section_load_needed(&self, section: SceneSection3D) -> bool {
		match section {
			SceneSection3D::Environment => {
				self.read_environment_key() != self.environment_key || self.is_reflection_probe_resolution_changed()
			}
			SceneSection3D::Toon => {
				let ramp_settings = read_group(self.read_section(SceneSection3D::Toon), "rampTexture");
				read_text(ramp_settings, "file").is_some_and(|file| self.ramp_texture_key.as_ref() != Some(&self.read_texture_key(file, &SceneState::read_ramp_texture_options(ramp_settings))))
			}
			SceneSection3D::PostProcess => {
				let key = self.read_color_lookup_key();
				!key.is_empty() && self.color_lookup_file.as_ref().is_none_or(|(applied_key, _)| *applied_key != key)
			}
			SceneSection3D::Lightmap => {
				self.read_section(section).is_string() || self.lightmap_bake.is_some()
			}
			SceneSection3D::LightProbes => {
				self.read_section(section).is_string() || self.light_probes.is_some()
			}
			SceneSection3D::ReflectionProbes => {
				self.read_section(section).as_array().is_some_and(|items| !items.is_empty()) || self.reflection_probes.is_some()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 구역의 파일을 읽어 걸기.
	//==============================================================================
	fn load_section(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, section: SceneSection3D) -> Result<(), String> {
		match section {
			SceneSection3D::Environment => {
				self.load_environment(gl, renderer)?;
				if self.is_reflection_probe_resolution_changed() {
					self.load_reflection_probes(gl, renderer)?;
				}
				Ok(())
			}
			SceneSection3D::Toon => {
				self.load_ramp_texture(gl, renderer)
			}
			SceneSection3D::PostProcess => {
				self.load_color_lookup(gl)
			}
			SceneSection3D::Lightmap => {
				self.load_lightmap(gl, renderer)
			}
			SceneSection3D::LightProbes => {
				self.load_light_probes(gl, renderer)
			}
			SceneSection3D::ReflectionProbes => {
				self.load_reflection_probes(gl, renderer)
			}
			_ => {
				Err(format!("Scene3D: 파일이 없는 구역이다. ({})", section.get_name()))
			}
		}
	}

	//==============================================================================
	/// 환경맵의 원본 열쇠. (그림 파일, 여섯 면, 절차 하늘과 반사 해상도, 환경이 없으면 빈 글)
	//==============================================================================
	fn read_environment_key(&self) -> String {
		let settings = self.read_section(SceneSection3D::Environment);
		let resolution = read_number(settings, "reflectionResolution").unwrap_or(0.0);
		if let Some(file) = read_text(settings, "file") {
			return format!("file:{}|{}", file, resolution);
		}
		if let Some(face_files) = read_given(settings, "faceFiles").and_then(Value::as_array) {
			return format!("faces:{}|{}", face_files.iter().filter_map(Value::as_str).collect::<Vec<&str>>().join("|"), resolution);
		}
		if read_given(settings, "sky").is_some() { format!("sky|{}", resolution) } else { String::new() }
	}

	//==============================================================================
	/// 환경의 값 걸기. (절차 하늘과 환경 없음은 바로 짓고, 그림은 읽은 뒤에 바꾼다)
	//==============================================================================
	fn apply_environment(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let settings = self.read_section(SceneSection3D::Environment).clone();
		let key = self.read_environment_key();
		if key != self.environment_key && read_given(&settings, "file").is_none() && read_given(&settings, "faceFiles").is_none() {
			let environment_map = if key.is_empty() { None } else { Some(EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), SceneState::read_environment_options(&settings))?) };
			self.replace_environment_map(gl, renderer, environment_map, key);
		}
		if let (Some(environment_map), Some(sky_settings)) = (&self.environment_map, read_given(&settings, "sky")) {
			if let Some(mut sky) = environment_map.get_sky_mut() {
				apply_sky_settings(&mut sky, sky_settings);
			}
		}
		apply_environment_settings(renderer.get_light_set_mut().get_light_environment_mut(), &settings, self.environment_map.as_ref());
		Ok(())
	}

	//==============================================================================
	/// 환경맵을 지을 옵션.
	//==============================================================================
	fn read_environment_options(settings: &Value) -> EnvironmentMapOptions {
		EnvironmentMapOptions { resolution: read_integer(settings, "reflectionResolution").unwrap_or(0), ..EnvironmentMapOptions::default() }
	}

	//==============================================================================
	/// 환경맵 바꾸기. (앞의 것은 지운다)
	//==============================================================================
	fn replace_environment_map(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, environment_map: Option<EnvironmentMap>, key: String) {
		renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(environment_map.as_ref());
		if let Some(previous_map) = std::mem::replace(&mut self.environment_map, environment_map) {
			previous_map.destroy(gl);
		}
		self.environment_key = key;
	}

	//==============================================================================
	/// 환경 그림 읽기. (.hdr 은 HDR, 보통 그림은 정거 원통, 여섯 장은 큐브)
	//==============================================================================
	fn load_environment(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let key = self.read_environment_key();
		let settings = self.read_section(SceneSection3D::Environment).clone();
		let file = read_text(&settings, "file");
		let face_files = read_given(&settings, "faceFiles").and_then(Value::as_array);
		if key == self.environment_key || (file.is_none() && face_files.is_none()) {
			return Ok(());
		}
		let options = SceneState::read_environment_options(&settings);
		let environment_map = match file {
			Some(file) => {
				let bytes = self.read_bytes(file)?;
				if is_hdr_file(&bytes) {
					EnvironmentMap::create_from_hdr_image(gl, &HdrImage::decode(&bytes)?, options)?
				}
				else {
					let (width, height, pixels) = Image::decode_texture_straight_pixels(&convert_texture_image(&bytes)?)?;
					EnvironmentMap::create_from_image(gl, width, height, &pixels, options)?
				}
			}
			None => {
				let mut image_list: Vec<(u32, u32, Vec<u8>)> = Vec::new();
				for face_file in face_files.into_iter().flatten().filter_map(Value::as_str) {
					image_list.push(Image::decode_texture_straight_pixels(&convert_texture_image(&self.read_bytes(face_file)?)?)?);
				}
				let pixels_list: Vec<&[u8]> = image_list.iter().map(|(_, _, pixels)| pixels.as_slice()).collect();
				let faces: &[&[u8]; 6] = pixels_list.as_slice().try_into().map_err(|_| String::from("EnvironmentMap: 큐브 그림은 같은 크기의 정사각형 여섯 장이어야 한다. (오른쪽, 왼쪽, 위, 아래, 앞, 뒤)"))?;
				EnvironmentMap::create_from_cube_images(gl, image_list[0].0, faces, options)?
			}
		};
		self.replace_environment_map(gl, renderer, Some(environment_map), key);
		self.apply_environment(gl, renderer)
	}

	//==============================================================================
	/// 램프 텍스처를 올리는 꼴. (가장자리가 돌아 붙지 않게)
	//==============================================================================
	fn read_ramp_texture_options(ramp_settings: &Value) -> ToonTextureOptions {
		ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: read_boolean(ramp_settings, "isFiltered") != Some(false), ..ToonTextureOptions::default() }
	}

	//==============================================================================
	/// 툰 램프 텍스처 읽기.
	//==============================================================================
	fn load_ramp_texture(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let ramp_settings = read_group(self.read_section(SceneSection3D::Toon), "rampTexture").clone();
		let Some(file) = read_text(&ramp_settings, "file") else {
			return Ok(());
		};
		let (key, _) = self.acquire_texture(gl, renderer, file, SceneState::read_ramp_texture_options(&ramp_settings))?;
		let previous_key = self.ramp_texture_key.replace(key);
		self.apply_section(gl, renderer, SceneSection3D::Toon)?;
		if let Some(previous_key) = previous_key {
			self.release_texture(gl, renderer, &previous_key);
		}
		Ok(())
	}

	//==============================================================================
	/// 색 표의 열쇠. (없으면 빈 글)
	//==============================================================================
	fn read_color_lookup_key(&self) -> String {
		let settings = read_group(self.read_section(SceneSection3D::PostProcess), "colorLookup");
		read_text(settings, "file").map_or(String::new(), |file| format!("{}|{}", file, read_boolean(settings, "isBottomUp") == Some(true)))
	}

	//==============================================================================
	/// 색 표 읽기. (.cube 글이나 띠 그림)
	//==============================================================================
	fn load_color_lookup(&mut self, gl: &GlContext) -> Result<(), String> {
		let key = self.read_color_lookup_key();
		let settings = read_group(self.read_section(SceneSection3D::PostProcess), "colorLookup").clone();
		let Some(file) = read_text(&settings, "file") else {
			return Ok(());
		};
		let bytes = self.read_bytes(file)?;
		let color_lookup = if file.to_lowercase().ends_with(".cube") {
			read_cube_color_lookup(&String::from_utf8_lossy(&bytes))?
		}
		else {
			let (width, height, pixels) = Image::decode_texture_straight_pixels(&convert_texture_image(&bytes)?)?;
			read_strip_color_lookup(width as i32, height as i32, ColorLookupStripPixels::Bytes(&pixels), read_boolean(&settings, "isBottomUp") == Some(true))?
		};
		self.color_lookup_file = Some((key, color_lookup));
		self.delete_post_process(gl); // 다음 그리기에서 새 색 표로 다시 짓는다.
		Ok(())
	}

	//==============================================================================
	/// 구운 라이트맵 읽기. (lightmap.json 과 그 폴더의 파일, 라이트 프로브를 따로 적지 않았으면 구운 폴더의 프로브도)
	//==============================================================================
	fn load_lightmap(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let lightmap_bake = match self.read_section(SceneSection3D::Lightmap).as_str().map(String::from) {
			Some(lightmap_file) => {
				let json_bytes = self.read_bytes(&lightmap_file)?;
				let directory = read_scene_directory(&lightmap_file);
				Some(LightmapBake::create_from_files(gl, &String::from_utf8_lossy(&json_bytes), |file_name| self.read_bytes(&join_scene_path(directory, file_name)).map(|bytes| bytes.as_ref().clone()), None)?)
			}
			None => {
				None
			}
		};
		renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(lightmap_bake.as_ref().map_or(&[], LightmapBake::get_lightmaps));
		let previous_bake = std::mem::replace(&mut self.lightmap_bake, lightmap_bake);
		self.apply_light_probes(renderer);
		if let Some(mut previous_bake) = previous_bake {
			previous_bake.destroy(gl);
		}
		self.sync_objects(gl, renderer, |record| !record.source.source_key.is_empty())
	}

	//==============================================================================
	/// 라이트 프로브 읽기.
	//==============================================================================
	fn load_light_probes(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let light_probes = match self.read_section(SceneSection3D::LightProbes).as_str().map(String::from) {
			Some(probe_file) => {
				Some(LightProbeGroup::create_from_json_text(&String::from_utf8_lossy(&self.read_bytes(&probe_file)?), LightProbeGroupOptions::default())?)
			}
			None => {
				None
			}
		};
		let previous_probes = std::mem::replace(&mut self.light_probes, light_probes);
		self.apply_light_probes(renderer);
		if let Some(previous_probes) = previous_probes {
			previous_probes.destroy(gl);
		}
		Ok(())
	}

	//==============================================================================
	/// 받을 라이트 프로브 걸기. (따로 적은 것이 구운 폴더의 것보다 먼저)
	//==============================================================================
	fn apply_light_probes(&self, renderer: &mut ToonRenderer) {
		let baked_probes = self.lightmap_bake.as_ref().and_then(LightmapBake::get_light_probes);
		renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(self.light_probes.as_ref().or(baked_probes));
	}

	//==============================================================================
	/// 반사 프로브의 큐브 한 변 읽기. (environment.reflectionProbeResolution, 적지 않았으면 0)
	//==============================================================================
	fn read_reflection_probe_resolution(&self) -> i32 {
		read_integer(self.read_section(SceneSection3D::Environment), "reflectionProbeResolution").unwrap_or(0)
	}

	//==============================================================================
	/// 지은 반사 프로브의 큐브 한 변이 문서와 다른지. (면의 파일로 채운 프로브는 크기를 바꾸면 다시 채워야 해 무리를 다시 짓는다)
	//==============================================================================
	fn is_reflection_probe_resolution_changed(&self) -> bool {
		self.reflection_probes.is_some() && self.reflection_probe_resolution != self.read_reflection_probe_resolution()
	}

	//==============================================================================
	/// 반사 프로브 짓기. (여섯 면의 파일을 적었으면 그것으로 채우고, 아니면 그릴 때 장면을 찍는다)
	//==============================================================================
	fn load_reflection_probes(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let mut probe_list: Vec<(bool, ReflectionProbeOptions, Option<Vec<(usize, Vec<f32>)>>)> = Vec::new();
		for settings in self.read_section(SceneSection3D::ReflectionProbes).as_array().cloned().unwrap_or_default() {
			let options = self.create_probe_options(&settings);
			let face_list = match read_given(&settings, "faceFiles").and_then(Value::as_array) {
				Some(face_files) => {
					let mut face_list: Vec<(usize, Vec<f32>)> = Vec::new();
					for file in face_files.iter().filter_map(Value::as_str) {
						face_list.push(read_face_pixels(&*self.read_bytes(file)?)?);
					}
					Some(face_list)
				}
				None => {
					None
				}
			};
			probe_list.push((read_given(&settings, "parent").is_some(), options, face_list));
		}
		let resolution = self.read_reflection_probe_resolution();
		let reflection_probes = if probe_list.is_empty() { None } else { Some(ReflectionProbeGroup::new(gl, resolution)?) };
		let mut attached_probe_list: Vec<(usize, ReflectionProbe)> = Vec::new();
		if let Some(reflection_probes) = &reflection_probes {
			for (probe_index, (is_attached, options, face_list)) in probe_list.into_iter().enumerate() {
				let probe = reflection_probes.add_probe(options);
				if is_attached {
					attached_probe_list.push((probe_index, probe.clone()));
				}
				if let Some(face_list) = face_list {
					let size = face_list.first().map_or(0, |(size, _)| *size);
					let face_data_list: Vec<Vec<f32>> = face_list.into_iter().map(|(_, data)| data).collect();
					if let Err(error_message) = reflection_probes.set_probe_faces(gl, &probe, &face_data_list, size) {
						reflection_probes.destroy(gl);
						return Err(error_message);
					}
				}
			}
		}
		self.reflection_probe_resolution = resolution;
		self.attached_probe_list = attached_probe_list;
		renderer.get_light_set_mut().get_light_environment_mut().set_reflection_probes(reflection_probes.as_ref());
		if let Some(previous_probes) = std::mem::replace(&mut self.reflection_probes, reflection_probes) {
			previous_probes.destroy(gl);
		}
		Ok(())
	}

	//==============================================================================
	/// 텍스처의 열쇠. (같은 파일을 같은 꼴로 올린 것은 나눠 쓴다)
	//==============================================================================
	fn read_texture_key(&self, file: &str, options: &ToonTextureOptions) -> String {
		format!("{}|{}|{}|{}|{}|{}|{}", join_scene_path("", file), self.read_file_revision(file), options.is_color_data, options.is_mipmapped, options.is_repeated, options.is_filtered, options.anisotropy)
	}

	//==============================================================================
	/// 텍스처 꺼내기. (없으면 읽어 올린다, 다 쓰면 release_texture)
	//==============================================================================
	fn acquire_texture(&mut self, gl: &GlContext, renderer: &ToonRenderer, file: &str, options: ToonTextureOptions) -> Result<(String, GlTexture), String> {
		let key = self.read_texture_key(file, &options);
		if let Some(texture_entry) = self.texture_table.get_mut(&key) {
			texture_entry.count += 1;
			return Ok((key, texture_entry.texture));
		}
		let bytes = self.read_bytes(file)?;
		let result = if CompressedTexture::is_compressed_texture_bytes(&bytes) {
			CompressedTexture::create_from_bytes(&bytes).and_then(|compressed_texture| renderer.create_compressed_texture(gl, &compressed_texture, options))
		}
		else {
			convert_texture_image(&bytes).and_then(|image_bytes| Image::decode_texture_straight_pixels(&image_bytes)).and_then(|(width, height, pixels)| renderer.create_texture(gl, width, height, &pixels, options))
		};
		let texture = result.map_err(|error_message| create_scene_error_with_cause("textureUnreadable", format!("Scene3D: 텍스처 {} 을(를) 풀지 못했다. ({})", file, error_message), &[file], &error_message))?;
		self.texture_table.insert(key.clone(), SceneTexture { texture, count: 1 });
		Ok((key, texture))
	}

	//==============================================================================
	/// 텍스처 놓기. (아무도 쓰지 않으면 지운다)
	//==============================================================================
	fn release_texture(&mut self, gl: &GlContext, renderer: &ToonRenderer, key: &str) {
		let Some(texture_entry) = self.texture_table.get_mut(key) else {
			return;
		};
		texture_entry.count -= 1;
		if texture_entry.count == 0 {
			renderer.delete_texture(gl, texture_entry.texture);
			self.texture_table.remove(key);
		}
	}

	//==============================================================================
	/// 재질의 칸 맞추기. (문서의 값이 바뀌었으면 텍스처를 읽어 새로 짓는다)
	//==============================================================================
	fn sync_material_entry(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, name: &str) -> Result<(), String> {
		let serial = self.prefab_material_table.get(name).map(|(_, serial)| *serial).or_else(|| self.material_serial_table.get(name).copied()).unwrap_or(0);
		if self.material_table.get(name).is_some_and(|entry| entry.serial == serial) {
			return Ok(());
		}
		let settings = self.find_material(name).cloned().unwrap_or(Value::Null);
		let mut textures = SceneTextureTable::new();
		let mut texture_key_list: Vec<String> = Vec::new();
		for entry in read_material_texture_entries(&settings) {
			match self.acquire_texture(gl, renderer, &entry.file, entry.options) {
				Ok((key, texture)) => {
					texture_key_list.push(key);
					textures.insert(entry.name, texture);
				}
				Err(error_message) => {
					for key in &texture_key_list {
						self.release_texture(gl, renderer, key);
					}
					return Err(error_message);
				}
			}
		}
		self.delete_material_entry(name);
		self.material_table.insert(String::from(name), SceneMaterial { serial, settings, textures, texture_key_list, shared: None, variant_table: HashMap::new() });
		Ok(())
	}

	//==============================================================================
	/// 재질의 칸 지우기. (텍스처는 줄에 선 일이 모두 끝나 앞의 재질로 그리는 물체가 없을 때 놓는다, release_retired_textures)
	//==============================================================================
	fn delete_material_entry(&mut self, name: &str) {
		if let Some(material_entry) = self.material_table.remove(name) {
			self.retired_texture_key_list.extend(material_entry.texture_key_list);
		}
	}

	//==============================================================================
	/// 갈아 끼운 재질이 쥐던 텍스처 놓기. (줄에 선 일이 남았으면 두었다가 그 일이 끝난 뒤에)
	//==============================================================================
	fn release_retired_textures(&mut self, gl: &GlContext, renderer: &ToonRenderer) {
		if !self.task_list.is_empty() {
			return;
		}
		for key in std::mem::take(&mut self.retired_texture_key_list) {
			self.release_texture(gl, renderer, &key);
		}
	}

	//==============================================================================
	/// 재질의 그리기 꼴 꺼내기. (모형의 재질을 이어받는 것은 모형의 재질마다, 아니면 하나를 나눠 쓴다)
	///
	/// # 인자
	/// - `name`: 재질의 이름.
	/// - `followed`: 이어받을 모형의 열쇠와 드로어블. (기본 도형이면 None)
	//==============================================================================
	fn read_material_options(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, name: &str, followed: Option<(&str, &SceneDrawable)>) -> Result<SceneDrawOptions, String> {
		self.sync_material_entry(gl, renderer, name)?;
		let Some(material_entry) = self.material_table.get_mut(name) else {
			return Ok(SceneDrawOptions::default());
		};
		let is_followed = read_boolean(&material_entry.settings, "isMaterialFollowed") == Some(true);
		let Some((model_key, drawable)) = followed.filter(|_| is_followed) else {
			let (color_space, toon_material_table) = (self.color_space, &mut self.toon_material_table);
			let (settings, textures) = (&material_entry.settings, &material_entry.textures);
			return Ok(material_entry.shared.get_or_insert_with(|| create_material_options(settings, textures, None, color_space, toon_material_table)).clone());
		};
		let variant_key = (String::from(model_key), drawable.material_index);
		if let Some(options) = material_entry.variant_table.get(&variant_key) {
			return Ok(options.clone());
		}
		let settings = material_entry.settings.clone();
		let gltf_material = match (self.model_table.get(model_key), drawable.material_index) {
			(Some(model_entry), Some(material_index)) => model_entry.json["materials"][material_index].clone(),
			_ => Value::Null,
		};
		// Lit 과 피부는 모형이 이미 올린 텍스처를 빌려 쓰고, 툰과 Unlit 은 제 색 공간의 꼴로 따로 올린다.
		let material_type = read_material_type(&settings);
		let textures = if matches!(material_type, "toon" | "unlit") { self.read_model_textures(gl, renderer, model_key, &gltf_material, material_type == "toon")? } else { SceneTextureTable::new() };
		let followed_material = FollowedMaterial { lit_material: &drawable.material, gltf_material: &gltf_material, textures };
		let Some(material_entry) = self.material_table.get_mut(name) else {
			return Ok(SceneDrawOptions::default());
		};
		let options = create_material_options(&settings, &material_entry.textures, Some(&followed_material), self.color_space, &mut self.toon_material_table);
		material_entry.variant_table.insert(variant_key, options.clone());
		Ok(options)
	}

	//==============================================================================
	/// 모형 파일의 그림을 툰과 Unlit 의 텍스처로 올리기. (그림마다 한 번, 바깥 파일을 가리키는 그림은 없는 것)
	//==============================================================================
	fn read_model_textures(&mut self, gl: &GlContext, renderer: &ToonRenderer, model_key: &str, gltf_material: &Value, is_toon: bool) -> Result<SceneTextureTable, String> {
		let mut slot_list = vec![("baseColorTexture", read_group(read_group(gltf_material, "pbrMetallicRoughness"), "baseColorTexture"), true)];
		if is_toon {
			slot_list.extend([("normalTexture", read_group(gltf_material, "normalTexture"), false), ("emissiveTexture", read_group(gltf_material, "emissiveTexture"), true)]);
		}
		let mut textures = SceneTextureTable::new();
		for (name, texture_info, is_color_data) in slot_list {
			let Some(texture_index) = read_number(texture_info, "index") else {
				continue;
			};
			let image_index = self.model_table.get(model_key).and_then(|model_entry| read_number(&model_entry.json["textures"][texture_index as usize], "source"));
			if let Some(image_index) = image_index {
				if let Some(texture) = self.read_model_texture(gl, renderer, model_key, image_index as usize, is_color_data)? {
					textures.insert(name, texture);
				}
			}
		}
		Ok(textures)
	}

	//==============================================================================
	/// 모형 파일의 그림 하나를 텍스처로. (바깥 파일을 가리키는 그림이면 None)
	//==============================================================================
	fn read_model_texture(&mut self, gl: &GlContext, renderer: &ToonRenderer, model_key: &str, image_index: usize, is_color_data: bool) -> Result<Option<GlTexture>, String> {
		let Some(model_entry) = self.model_table.get(model_key) else {
			return Ok(None);
		};
		if let Some(texture) = model_entry.image_texture_table.get(&(image_index, is_color_data)) {
			return Ok(Some(*texture));
		}
		if let Some(image_bytes_list) = &model_entry.image_bytes_list {
			// FBX 의 그림은 아래 줄이 V 0 이라 뒤집어 올린다.
			let (width, height, mut pixels) = decode_image_bytes(&image_bytes_list[image_index])?;
			flip_pixel_rows(&mut pixels, width as usize, height as usize);
			let texture = renderer.create_texture(gl, width, height, &pixels, ToonTextureOptions { is_color_data, ..ToonTextureOptions::default() })?;
			if let Some(model_entry) = self.model_table.get_mut(model_key) {
				model_entry.image_texture_table.insert((image_index, is_color_data), texture);
			}
			return Ok(Some(texture));
		}
		let image = &model_entry.json["images"][image_index];
		let Some(buffer_view_index) = read_number(image, "bufferView") else {
			return Ok(None);
		};
		let mime_type = String::from(read_text(image, "mimeType").unwrap_or(""));
		let name = String::from(read_scene_name(image));
		let buffer_view = &model_entry.json["bufferViews"][buffer_view_index as usize];
		let byte_offset = read_number(buffer_view, "byteOffset").unwrap_or(0.0) as usize;
		let byte_length = read_number(buffer_view, "byteLength").unwrap_or(0.0) as usize;
		if model_entry.binary_buffer.is_none() {
			let file = model_entry.file.clone();
			let (_, binary_buffer) = SkinnedModel::read_glb_chunks(&*self.read_bytes(&file)?)?;
			if let Some(model_entry) = self.model_table.get_mut(model_key) {
				model_entry.binary_buffer = Some(binary_buffer);
			}
		}
		let Some(model_entry) = self.model_table.get_mut(model_key) else {
			return Ok(None);
		};
		let data = model_entry.binary_buffer.as_ref().and_then(|binary_buffer| binary_buffer.get(byte_offset..byte_offset.saturating_add(byte_length))).map_or(Vec::new(), <[u8]>::to_vec);
		let (width, height, pixels) = decode_glb_image(&ToonGlbImage { name, mime_type, data })?;
		let texture = renderer.create_texture(gl, width, height, &pixels, ToonTextureOptions { is_color_data, ..ToonTextureOptions::default() })?;
		model_entry.image_texture_table.insert((image_index, is_color_data), texture);
		Ok(Some(texture))
	}

	//==============================================================================
	/// FBX 의 중간 표현 읽기. (바깥 텍스처까지, 찾지 못한 것은 알릴 글로)
	//==============================================================================
	fn read_fbx_content(&mut self, bytes: &[u8], file: &str) -> Result<SceneFbx, String> {
		let mut fbx = read_scene_fbx(bytes, file)?;
		for missing_texture in std::mem::take(&mut fbx.missing_texture_list) {
			let image_bytes = missing_texture.path_list.iter().find_map(|path| self.read_bytes(path).ok());
			fbx.warning_list.extend(write_scene_fbx_texture(&mut fbx.scene_data, &missing_texture, image_bytes));
		}
		for warning in &fbx.warning_list {
			eprintln!("Scene3D: 모형 {}: {}", file, warning.text);
		}
		Ok(fbx)
	}

	//==============================================================================
	/// 모형 꺼내기. (같은 파일은 한 번만 올려 나눠 쓴다, 다 쓰면 release_model)
	//==============================================================================
	fn acquire_model(&mut self, gl: &GlContext, renderer: &ToonRenderer, key: &str, file: &str, is_mtoon_followed: bool) -> Result<(), String> {
		if let Some(model_entry) = self.model_table.get_mut(key) {
			model_entry.count += 1;
			return Ok(());
		}
		let bytes = self.read_bytes(file)?;
		let create_error = |error_message: String| create_scene_error_with_cause("modelUnreadable", format!("Scene3D: 모형 {} 을(를) 읽지 못했다. ({})", file, error_message), &[file], &error_message);
		let mut is_mtoon_used = false;
		let (json, binary_buffer, image_bytes_list, warning_list, mut source) = match read_scene_model_format(&bytes).map_err(create_error)? {
			SceneModelFormat::Fbx => {
				let fbx = self.read_fbx_content(&bytes, file).map_err(create_error)?;
				let mut source = SkinnedModel::create_without_shader_program();
				source.parse_fbx_content(gl, &fbx.scene_data).map_err(create_error)?;
				let (json, image_bytes_list) = create_fbx_material_json(&fbx.scene_data);
				(json, None, Some(image_bytes_list), fbx.warning_list, source)
			}
			SceneModelFormat::Glb => {
				let (json, binary_buffer) = SkinnedModel::read_glb_chunks(&bytes).map_err(create_error)?;
				is_mtoon_used = is_mtoon_followed && read_mtoon_materials(&json).iter().any(|material| read_mtoon_description(&json, material).is_some());
				let source = if is_mtoon_used { SkinnedModel::load_from_bytes_with_mtoon(gl, &bytes, None, self.color_space) } else { SkinnedModel::load_from_content_with_color_space(gl, &json, &binary_buffer, None, self.color_space) }.map_err(create_error)?;
				(json, Some(binary_buffer), None, Vec::new(), source)
			}
		};
		let mtoon_set = match is_mtoon_used.then(|| MtoonMaterialSet::load_for_skinned_model(gl, renderer, &bytes)).transpose() {
			Ok(mtoon_set) => {
				mtoon_set
			}
			Err(error_message) => {
				source.destroy(gl);
				return Err(create_scene_error_with_cause("modelToonUnreadable", format!("Scene3D: 모형 {} 의 툰 재질을 읽지 못했다. ({})", file, error_message), &[file], &error_message));
			}
		};
		source.apply_pose(&[]);
		let rest_bounds = read_skinned_bounds(&source);
		self.model_table.insert(String::from(key), SceneModel { file: String::from(file), source, json, binary_buffer, image_bytes_list, warning_list, count: 1, rest_bounds, rest_model: None, rest_ray_parts: None, motion_bounds_table: HashMap::new(), image_texture_table: HashMap::new(), mtoon_set });
		Ok(())
	}

	//==============================================================================
	/// 모형 놓기. (아무도 쓰지 않으면 지운다)
	//==============================================================================
	fn release_model(&mut self, gl: &GlContext, renderer: &ToonRenderer, key: &str) {
		let Some(model_entry) = self.model_table.get_mut(key) else {
			return;
		};
		model_entry.count -= 1;
		if model_entry.count == 0 {
			self.delete_model_entry(gl, renderer, key);
		}
	}

	//==============================================================================
	/// 모형 지우기. (이어받은 재질과 따로 올린 텍스처까지)
	//==============================================================================
	fn delete_model_entry(&mut self, gl: &GlContext, renderer: &ToonRenderer, key: &str) {
		let Some(mut model_entry) = self.model_table.remove(key) else {
			return;
		};
		for material_entry in self.material_table.values_mut() {
			material_entry.variant_table.retain(|(model_key, _), _| model_key != key);
		}
		for texture in model_entry.image_texture_table.values() {
			renderer.delete_texture(gl, *texture);
		}
		if let Some(mut rest_model) = model_entry.rest_model.take() {
			rest_model.destroy(gl);
		}
		if let Some(mut mtoon_set) = model_entry.mtoon_set.take() {
			mtoon_set.destroy(gl, renderer);
		}
		model_entry.source.destroy(gl);
	}

	//==============================================================================
	/// 물체가 읽을 모형 파일의 경로. (구운 폴더가 두 번째 UV 를 넣어 새로 쓴 모형이면 그 파일)
	//==============================================================================
	fn read_model_path(&self, model_file: &str) -> String {
		match self.lightmap_bake.as_ref().and_then(|lightmap_bake| lightmap_bake.read_mesh_file_name(model_file)) {
			Some(baked_file) => join_scene_path(read_scene_directory(self.read_section(SceneSection3D::Lightmap).as_str().unwrap_or("")), baked_file),
			None => join_scene_path("", model_file),
		}
	}

	//==============================================================================
	/// 물체의 원본 열쇠와 모형 파일. (모형 파일과 그 번호, 기본 도형의 값, 비었으면 빈 글)
	//==============================================================================
	fn read_source_key(&self, record_id: u64, data: &Value) -> (String, Option<String>) {
		if let Some(model_file) = read_text(data, "model") {
			let file = self.read_model_path(model_file);
			let mtoon_key = if read_boolean(data, "isMtoonFollowed") == Some(true) { "|mtoon" } else { "" };
			return (format!("model:{}:{}{}", self.read_file_revision(&file), file, mtoon_key), Some(file));
		}
		if let Some(terrain_file) = read_given(data, "terrain").and_then(|terrain| read_text(terrain, "file")) {
			return (format!("terrain:{}", self.read_terrain_data_key(terrain_file)), None);
		}
		if let Some(foliage_file) = read_given(data, "foliage").and_then(|foliage| read_text(foliage, "file")) {
			return (format!("foliage:{}", self.read_terrain_data_key(foliage_file)), None);
		}
		if let Some(mesh_settings) = read_given(data, "mesh") {
			// 저만의 도형을 쓰는 것. (구운 두 번째 UV 는 구울 때의 이름마다 다르고, 그리는 차례를 지키는 것은 나눠 쓰지 않는다)
			let owner_key = if self.is_order_fixed(data) { record_id.to_string() } else { String::new() };
			let lightmap_key = if self.lightmap_bake.is_some() { format!("{}:{}", self.read_section(SceneSection3D::Lightmap).as_str().unwrap_or(""), read_lightmap_name(data)) } else { String::new() };
			return (format!("mesh:{}:{}:{}", owner_key, lightmap_key, storagetext::stringify_json(mesh_settings, &JsonSurrogateTable::new())), None);
		}
		(String::new(), None)
	}

	//==============================================================================
	/// 지형 자료의 열쇠. (파일의 번호와 경로, 레이어의 그림도 같은 꼴로 가른다)
	//==============================================================================
	fn read_terrain_data_key(&self, file: &str) -> String {
		let path = join_scene_path("", file);
		format!("{}:{}", self.read_file_revision(&path), path)
	}

	//==============================================================================
	/// 지형 자료 꺼내기. (같은 파일은 하나를 나눠 쓴다, 다 쓰면 release_terrain_data)
	//==============================================================================
	fn acquire_terrain_data(&mut self, file: &str) -> Result<SceneTerrain, String> {
		let key = self.read_terrain_data_key(file);
		if !self.terrain_data_table.contains_key(&key) {
			let bytes = self.read_bytes(file)?;
			let data = TerrainData::create_from_bytes(&bytes).ok_or_else(|| create_scene_error("terrainUnreadable", format!("Scene3D: 지형 {} 을(를) 읽지 못했다. (지형 자료의 꼴이 아니거나 깨졌다)", file), &[], &[file]))?;
			self.terrain_data_table.insert(key.clone(), SceneFieldData { file: String::from(file), data: Rc::new(RefCell::new(data)), count: 0, is_edited: false, height_revision: 0 });
		}
		let data_entry = self.terrain_data_table.get_mut(&key).ok_or("Scene3D: 지형 자료가 없다.")?;
		data_entry.count += 1;
		Ok(SceneTerrain::new(key, Rc::clone(&data_entry.data)))
	}

	//==============================================================================
	/// 지형 자료 놓기. (아무도 쓰지 않으면 지운다, 붓으로 고친 것은 파일에 없는 것이라 파일이 바뀔 때까지 남긴다)
	//==============================================================================
	fn release_terrain_data(&mut self, key: &str) {
		let Some(data_entry) = self.terrain_data_table.get_mut(key) else {
			return;
		};
		data_entry.count -= 1;
		if data_entry.count > 0 {
			return;
		}
		let (is_edited, file) = (data_entry.is_edited, data_entry.file.clone());
		if !is_edited || self.read_terrain_data_key(&file) != key {
			self.terrain_data_table.remove(key);
		}
	}

	//==============================================================================
	/// 뿌리기 자료 꺼내기. (같은 파일은 하나를 나눠 쓴다, 다 쓰면 release_foliage_data)
	//==============================================================================
	fn acquire_foliage_data(&mut self, file: &str) -> Result<SceneFoliage, String> {
		let key = self.read_terrain_data_key(file);
		if !self.foliage_data_table.contains_key(&key) {
			let bytes = self.read_bytes(file)?;
			let data = FoliageData::create_from_bytes(&bytes).ok_or_else(|| create_scene_error("foliageUnreadable", format!("Scene3D: 뿌리기 {} 을(를) 읽지 못했다. (뿌리기 자료의 꼴이 아니거나 깨졌다)", file), &[], &[file]))?;
			self.foliage_data_table.insert(key.clone(), SceneFieldData { file: String::from(file), data: Rc::new(RefCell::new(data)), count: 0, is_edited: false, height_revision: 0 });
		}
		let data_entry = self.foliage_data_table.get_mut(&key).ok_or("Scene3D: 뿌리기 자료가 없다.")?;
		data_entry.count += 1;
		Ok(SceneFoliage::new(key, Rc::clone(&data_entry.data)))
	}

	//==============================================================================
	/// 뿌리기 자료 놓기. (지형 자료와 같은 규칙)
	//==============================================================================
	fn release_foliage_data(&mut self, key: &str) {
		let Some(data_entry) = self.foliage_data_table.get_mut(key) else {
			return;
		};
		data_entry.count -= 1;
		if data_entry.count > 0 {
			return;
		}
		let (is_edited, file) = (data_entry.is_edited, data_entry.file.clone());
		if !is_edited || self.read_terrain_data_key(&file) != key {
			self.foliage_data_table.remove(key);
		}
	}

	//==============================================================================
	/// 뿌리기를 문서에 맞출 계획 짓기. (종류마다 단계의 모형과 재질을 읽고 새 메시를 올린다, 아직 걸지 않는다)
	///
	/// # 인자
	/// - `data`: 물체의 값.
	/// - `placed_id`: 메시를 이어 쓸 물체의 번호. (없으면 None)
	//==============================================================================
	fn load_foliage_plan(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, data: &Value, placed_id: Option<u64>) -> Result<SceneFoliagePlan, String> {
		let mut plan: SceneFoliagePlan = Vec::new();
		for (type_index, foliage_type) in read_foliage_types(read_group(data, "foliage")).iter().enumerate() {
			plan.push(Vec::new());
			for (level_index, level) in read_foliage_levels(foliage_type).iter().enumerate() {
				match self.load_foliage_level(gl, renderer, data, level, (placed_id, type_index, level_index)) {
					Ok(level_plan) => {
						plan[type_index].push(level_plan);
					}
					Err(error_message) => {
						self.release_foliage_plan(gl, renderer, plan);
						return Err(error_message);
					}
				}
			}
		}
		Ok(plan)
	}

	//==============================================================================
	/// 단계 하나의 계획 짓기. (place 는 메시를 이어 쓸 물체의 번호와 종류와 단계의 번호)
	//==============================================================================
	fn load_foliage_level(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, data: &Value, level: &Value, place: (Option<u64>, usize, usize)) -> Result<SceneFoliageLevelPlan, String> {
		let material_name = read_text(level, "material");
		let model_file = read_text(level, "model");
		let key = match model_file {
			Some(model_file) => format!("model:{}", self.read_terrain_data_key(model_file)),
			None => format!("mesh:{}", storagetext::stringify_json(read_group(level, "mesh"), &JsonSurrogateTable::new())),
		};
		let is_mesh_kept = place.0.and_then(|placed_id| self.find_record(placed_id)).and_then(|record| record.source.foliage.as_ref()).is_some_and(|foliage| foliage.has_level_mesh(place.1, place.2, &key));
		let mut level_plan = SceneFoliageLevelPlan { key: key.clone(), model_key: None, part_list: Vec::new(), options_list: Vec::new() };
		let result = match model_file {
			Some(model_file) => {
				self.acquire_model(gl, renderer, &key, &join_scene_path("", model_file), false)?;
				level_plan.model_key = Some(key.clone());
				self.load_foliage_model(gl, renderer, &key, material_name, is_mesh_kept, &mut level_plan)
			}
			None => {
				let options = match material_name {
					Some(material_name) => self.read_material_options(gl, renderer, material_name, None)?,
					None => self.read_default_mesh_options(),
				};
				level_plan.options_list.push(options);
				if is_mesh_kept { Ok(()) } else { create_foliage_mesh_part(gl, renderer, read_group(level, "mesh")).map(|part| level_plan.part_list.push(part)) }
			}
		};
		if let Err(error_message) = result {
			self.release_foliage_plan(gl, renderer, vec![vec![level_plan]]);
			return Err(error_message);
		}
		for options in &mut level_plan.options_list {
			apply_draw_options(&mut options.values, read_group(data, "drawOptions"), COMMON_DRAW_OPTION_TABLE, &SceneTextureTable::new());
		}
		Ok(level_plan)
	}

	//==============================================================================
	/// 모형인 단계의 부분과 그리기 꼴. (드로어블마다 하나)
	//==============================================================================
	fn load_foliage_model(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, model_key: &str, material_name: Option<&str>, is_mesh_kept: bool, level_plan: &mut SceneFoliageLevelPlan) -> Result<(), String> {
		self.refresh_rest_model(model_key);
		let model_entry = &self.model_table[model_key];
		if !is_mesh_kept {
			level_plan.part_list = Foliage3D::create_model_parts(gl, renderer, model_entry.rest_model.as_ref().unwrap_or(&model_entry.source))?;
		}
		for drawable in read_scene_drawables(&model_entry.source) {
			level_plan.options_list.push(match material_name {
				Some(material_name) => self.read_material_options(gl, renderer, material_name, Some((model_key, &drawable)))?,
				None => SceneDrawOptions::default(),
			});
		}
		Ok(())
	}

	//==============================================================================
	/// 걸지 않은 뿌리기 계획 놓기. (올린 메시와 모형)
	//==============================================================================
	fn release_foliage_plan(&mut self, gl: &GlContext, renderer: &ToonRenderer, plan: SceneFoliagePlan) {
		let model_key_list = list_plan_model_keys(&plan);
		delete_plan_meshes(gl, renderer, plan);
		model_key_list.iter().for_each(|model_key| self.release_model(gl, renderer, model_key));
	}

	//==============================================================================
	/// 기본 자세로 서 있는 인스턴스 짓기. (모형마다 하나, 있으면 그대로)
	//==============================================================================
	fn refresh_rest_model(&mut self, model_key: &str) {
		if let Some(model_entry) = self.model_table.get_mut(model_key).filter(|model_entry| model_entry.rest_model.is_none()) {
			model_entry.rest_model = model_entry.source.create_instance().ok().map(|mut rest_model| {
				rest_model.apply_pose(&[]);
				rest_model
			});
		}
	}

	//==============================================================================
	/// 고친 뿌리기 자료를 경계에 옮기기. (그리기는 자료의 바뀐 칸을 프레임마다 스스로 올린다, SceneObject3D 가 부른다)
	///
	/// # 인자
	/// - `record_id`: 뿌리기인 물체의 번호. (뿌리기가 아니면 하지 않는다)
	//==============================================================================
	fn update_object_foliage(&mut self, record_id: u64) {
		let Some(key) = self.find_record(record_id).and_then(|record| record.source.foliage.as_ref()).map(|foliage| String::from(foliage.get_data_key())) else {
			return;
		};
		if let Some(data_entry) = self.foliage_data_table.get_mut(&key) {
			data_entry.is_edited = true;
		}
		for record in &mut self.record_list {
			if let Some(foliage) = record.source.foliage.as_ref().filter(|foliage| foliage.get_data_key() == key) {
				record.source.rest_bounds = foliage.read_bounds();
				record.is_layout_dirty = true;
				self.is_layout_dirty = true;
			}
		}
		self.is_probe_dirty = true;
	}

	//==============================================================================
	/// 뿌리기를 심는 면의 물체의 차례. (없으면 None)
	//==============================================================================
	fn find_surface_index(&self, record: &SceneRecord) -> Option<usize> {
		read_foliage_surface_name(&record.data).and_then(|surface_name| self.find_record_index(surface_name))
	}

	//==============================================================================
	/// 뿌리기를 심을 면 짓기. (뿌리기의 좌표로 읽는다, SceneObject3D 가 부른다)
	//==============================================================================
	fn create_object_foliage_surface(&mut self, gl: &GlContext, record_id: u64) -> Option<Box<dyn FoliageSurface>> {
		self.refresh_layout();
		let record = self.find_record(record_id).filter(|record| record.source.foliage.is_some())?;
		let origin = read_matrix_position(&record.world_matrix);
		let surface_index = self.find_surface_index(record)?;
		let surface_record = &self.record_list[surface_index];
		if let Some(terrain) = &surface_record.source.terrain {
			let surface_origin = read_matrix_position(&surface_record.world_matrix);
			return Some(Box::new(SceneTerrainSurface { data: Rc::clone(terrain.get_data()), offset: std::array::from_fn(|axis| origin[axis] - surface_origin[axis]) }));
		}
		let triangles_list = self.read_object_triangles(gl, surface_index, origin);
		if triangles_list.is_empty() { None } else { Some(Box::new(SceneTriangleSurface::new(&triangles_list))) }
	}

	//==============================================================================
	/// 물체의 도형과 모형의 세모들. (프리팹이면 안의 것까지, origin 을 원점으로)
	//==============================================================================
	fn read_object_triangles(&mut self, gl: &GlContext, record_index: usize, origin: [f64; 3]) -> Vec<Vec<f64>> {
		let mut triangles_list: Vec<Vec<f64>> = Vec::new();
		for part_index in record_index..=record_index + self.record_list[record_index].part_count {
			let mut matrix = Matrix4::create_translation(-origin[0], -origin[1], -origin[2]);
			matrix.multiply(&self.record_list[part_index].model_matrix);
			let part = &mut self.record_list[part_index];
			if part.source.mesh.is_some() {
				let geometry = create_scene_geometry(read_group(&part.data, "mesh"));
				triangles_list.push(transform_triangles(&geometry.positions, &geometry.indices, matrix.get_elements()));
			}
			else if part.is_rest_model_drawn() {
				let model_key = part.source.model_key.clone().unwrap_or_default();
				self.refresh_rest_model(&model_key);
				if let Some(rest_model) = self.model_table.get(&model_key).and_then(|model_entry| model_entry.rest_model.as_ref()) {
					triangles_list.extend(read_model_triangles(rest_model, matrix.get_elements()));
				}
			}
			else {
				part.refresh_pose(gl, &self.model_table);
				if let Some(model) = &part.source.model {
					triangles_list.extend(read_model_triangles(model, matrix.get_elements()));
				}
			}
		}
		triangles_list
	}

	//==============================================================================
	/// 물체의 아래와 속에 든 심은 것 찾기. (SceneObject3D 가 부른다)
	//==============================================================================
	fn find_object_foliage_under(&mut self, gl: &GlContext, record_id: u64, target_id: u64, cover: &FoliageCover, type_indexes: Option<&[usize]>) -> Vec<u32> {
		self.refresh_layout();
		let Some((data, origin)) = self.find_record(record_id).and_then(|record| record.source.foliage.as_ref().map(|foliage| (Rc::clone(foliage.get_data()), read_matrix_position(&record.world_matrix)))) else {
			return Vec::new();
		};
		let Some(target_index) = self.record_list.iter().position(|record| record.id == target_id) else {
			return Vec::new();
		};
		// 드로어블을 하나로 이어야 여러 드로어블로 나뉜 닫힌 모형의 속을 가릴 수 있다.
		let triangles = self.read_object_triangles(gl, target_index, origin).concat();
		let ids = data.borrow().find_instances_under_triangles(&triangles, cover, type_indexes);
		ids
	}

	//==============================================================================
	/// 광선이 두르는 것에 닿는 물체들. (가까운 차례로 물체의 번호와 거리)
	//==============================================================================
	fn list_ray_candidates(&mut self, gl: &GlContext, ray: &SceneRay, maximum_distance: f64, includes_hidden: bool) -> Vec<(u64, f64)> {
		self.refresh_layout();
		let mut candidate_list: Vec<(u64, f64)> = Vec::new();
		for record in &mut self.record_list {
			let Some(world_bounds) = record.world_bounds.filter(|_| (record.is_shown || includes_hidden) && record.part_count == 0) else {
				continue;
			};
			let is_posed = record.source.model.is_some() && (record.clip_name.is_some() || read_given(&record.data, "morphWeights").is_some());
			let distance = if is_posed {
				// 자세가 바뀌는 모형은 지금 자세의 경계 구로 본다.
				record.refresh_pose(gl, &self.model_table);
				let (center, radius) = record.source.model.as_ref().map_or(([0.0; 3], 0.0), SkinnedModel::get_bounding_sphere);
				let elements = record.model_matrix.get_elements().map(f64::from);
				let scale = [0, 4, 8].into_iter().map(|column| hypot_list(&elements[column..column + 3])).fold(0.0, f64::max);
				intersect_ray_sphere(ray, transform_position(&record.model_matrix, center), radius * scale)
			}
			else {
				intersect_ray_bounds(ray, &world_bounds)
			};
			candidate_list.extend(distance.filter(|distance| *distance <= maximum_distance).map(|distance| (record.id, distance)));
		}
		candidate_list.sort_by(|first, second| first.1.total_cmp(&second.1));
		candidate_list
	}

	//==============================================================================
	/// 물체 하나의 세모에 광선 쏘기.
	//==============================================================================
	fn raycast_record(&mut self, gl: &GlContext, record_id: u64, ray: &SceneRay, maximum_distance: f64) -> Option<SceneRayHit> {
		let record_index = self.record_list.iter().position(|record| record.id == record_id)?;
		let record = &self.record_list[record_index];
		if let Some(terrain) = &record.source.terrain {
			let hit = terrain.get_terrain()?.raycast(&terrain.get_data().borrow(), Vector3::from(ray.origin), Vector3::from(ray.direction), maximum_distance)?;
			return Some(SceneRayHit { distance: hit.distance, normal: [hit.normal.x, hit.normal.y, hit.normal.z], foliage_instance_id: None });
		}
		if record.source.foliage.is_some() {
			return self.raycast_foliage(record_index, ray, maximum_distance);
		}
		let part_list = if record.source.mesh.is_some() {
			let mesh_entry = self.mesh_table.get_mut(&record.source.source_key)?;
			let mesh_settings = read_group(&record.data, "mesh");
			Rc::clone(mesh_entry.ray_part_list.get_or_insert_with(|| {
				let geometry = create_scene_geometry(mesh_settings);
				Rc::new(vec![SceneRayPart { positions: geometry.positions, indices: geometry.indices }])
			}))
		}
		else if record.is_rest_model_drawn() {
			let model_key = record.source.model_key.clone()?;
			self.read_rest_ray_parts(&model_key)?
		}
		else {
			let record = &mut self.record_list[record_index];
			record.refresh_pose(gl, &self.model_table);
			let ray_parts = read_model_parts(record.source.model.as_ref()?, record.source.ray_parts.take());
			let part_list = Rc::clone(&ray_parts.part_list);
			record.source.ray_parts = Some(ray_parts);
			part_list
		};
		let record = &self.record_list[record_index];
		let is_part_shown = |drawable_index: usize| !record.drawing.has_hidden_drawable || record.drawing.drawable_options_list.iter().any(|(shown_index, _)| *shown_index == drawable_index);
		let parts = part_list.iter().enumerate().filter(|(drawable_index, _)| is_part_shown(*drawable_index)).map(|(_, part)| part);
		raycast_parts(ray, parts, &record.model_matrix.get_elements().map(f64::from), maximum_distance)
	}

	//==============================================================================
	/// 기본 자세의 모형의 모양. (모형마다 하나)
	//==============================================================================
	fn read_rest_ray_parts(&mut self, model_key: &str) -> Option<Rc<Vec<SceneRayPart>>> {
		self.refresh_rest_model(model_key);
		let model_entry = self.model_table.get_mut(model_key)?;
		let ray_parts = read_model_parts(model_entry.rest_model.as_ref()?, model_entry.rest_ray_parts.take());
		let part_list = Rc::clone(&ray_parts.part_list);
		model_entry.rest_ray_parts = Some(ray_parts);
		Some(part_list)
	}

	//==============================================================================
	/// 심은 것에 광선 쏘기. (경계 구에 닿는 것만 가까운 것부터 세모를 본다)
	//==============================================================================
	fn raycast_foliage(&mut self, record_index: usize, ray: &SceneRay, maximum_distance: f64) -> Option<SceneRayHit> {
		let record = &self.record_list[record_index];
		let offset = read_matrix_position(&record.world_matrix);
		let foliage = record.source.foliage.as_ref()?;
		let mut instance_list = foliage.get_foliage().read_ray_instances(&foliage.get_data().borrow(), Vector3::from(ray.origin), Vector3::from(ray.direction), maximum_distance);
		instance_list.sort_by(|first, second| first.distance.total_cmp(&second.distance).then(first.id.cmp(&second.id)));
		let mut nearest: Option<SceneRayHit> = None;
		for instance in instance_list {
			if nearest.is_some_and(|nearest| instance.distance > nearest.distance) {
				break;
			}
			let Some(part_list) = self.read_foliage_ray_parts(record_index, instance.type_index) else {
				continue;
			};
			let mut elements = instance.elements;
			for axis in 0..3 {
				elements[12 + axis] += offset[axis];
			}
			if let Some(mut hit) = raycast_parts(ray, part_list.iter(), &elements, nearest.map_or(maximum_distance, |nearest| nearest.distance)).filter(|hit| nearest.is_none_or(|nearest| hit.distance < nearest.distance)) {
				hit.foliage_instance_id = Some(instance.id);
				nearest = Some(hit);
			}
		}
		nearest
	}

	//==============================================================================
	/// 뿌리기의 종류의 가장 가까운 단계의 모양.
	//==============================================================================
	fn read_foliage_ray_parts(&mut self, record_index: usize, type_index: usize) -> Option<Rc<Vec<SceneRayPart>>> {
		let foliage = self.record_list[record_index].source.foliage.as_mut()?;
		let (key, model_key) = foliage.read_ray_level(type_index).map(|(key, model_key)| (String::from(key), model_key.map(String::from)))?;
		if let Some(part_list) = foliage.get_ray_part_table_mut().get(&key) {
			return Some(Rc::clone(part_list));
		}
		let part_list = match model_key {
			Some(model_key) => {
				self.read_rest_ray_parts(&model_key)?
			}
			None => {
				let settings = read_group(&self.record_list[record_index].data, "foliage");
				let level = read_foliage_types(settings).get(type_index).and_then(|type_settings| read_foliage_levels(type_settings).first().cloned())?;
				Rc::new(vec![read_array_part(&create_foliage_mesh_arrays(read_group(&level, "mesh")))])
			}
		};
		self.record_list[record_index].source.foliage.as_mut()?.get_ray_part_table_mut().insert(key, Rc::clone(&part_list));
		Some(part_list)
	}

	//==============================================================================
	/// 심은 것을 땅에 다시 붙이기. (SceneObject3D 가 부른다)
	///
	/// # 인자
	/// - `record_id`: 뿌리기인 물체의 번호.
	/// - `region`: 바뀐 지형 높이의 네모. (None 이면 모두)
	///
	/// # 돌려줌
	/// 바뀐 것. (없으면 None)
	//==============================================================================
	fn snap_object_foliage(&mut self, gl: &GlContext, record_id: u64, region: Option<TerrainRegion>) -> Option<FoliageChange> {
		let surface = self.create_object_foliage_surface(gl, record_id)?;
		let record = self.find_record(record_id)?;
		let surface_record = &self.record_list[self.find_surface_index(record)?];
		let area = region.zip(surface_record.source.terrain.as_ref()).map(|(region, terrain)| {
			let (origin, surface_origin) = (read_matrix_position(&record.world_matrix), read_matrix_position(&surface_record.world_matrix));
			let area = FoliageData::read_terrain_area(&terrain.get_data().borrow(), &region);
			FoliageArea { x: area.x - (origin[0] - surface_origin[0]), z: area.z - (origin[2] - surface_origin[2]), ..area }
		});
		let data = Rc::clone(record.source.foliage.as_ref()?.get_data());
		let change = data.borrow_mut().snap_to_surface(&*surface, area.as_ref(), None)?;
		self.update_object_foliage(record_id);
		Some(change)
	}

	//==============================================================================
	/// 지형을 문서에 맞출 계획 짓기. (새로 쓰는 그림을 모두 읽는다, 아직 걸지 않는다)
	//==============================================================================
	fn load_terrain_plan(&mut self, mut plan: SceneTerrainPlan) -> Result<SceneTerrainPlan, String> {
		let mut image_table: HashMap<String, Rc<(u32, u32, Vec<u8>)>> = HashMap::new();
		for entry in &mut plan.image_list {
			for (file, image) in entry.file_list.iter().zip(entry.images.iter_mut()) {
				let Some(file) = file else {
					continue;
				};
				if !image_table.contains_key(file) {
					let bytes = self.read_bytes(file)?;
					let decoded = convert_texture_image(&bytes).and_then(|image_bytes| decode_image_bytes(&image_bytes)).map_err(|error_message| create_scene_error_with_cause("textureUnreadable", format!("Scene3D: 텍스처 {} 을(를) 풀지 못했다. ({})", file, error_message), &[file], &error_message))?;
					image_table.insert(file.clone(), Rc::new(decoded));
				}
				*image = image_table.get(file).cloned();
			}
		}
		Ok(plan)
	}

	//==============================================================================
	/// 고친 지형 자료를 GPU 와 경계에 옮기기. (SceneObject3D 가 부른다)
	///
	/// # 인자
	/// - `record_id`: 지형인 물체의 번호. (지형이 아니면 하지 않는다)
	/// - `region`: 바뀐 네모. (None 이면 전체)
	/// - `change`: 무엇이 바뀌었는지.
	//==============================================================================
	fn update_object_terrain(&mut self, gl: &GlContext, record_id: u64, region: Option<TerrainRegion>, change: SceneTerrainChange) -> Result<(), String> {
		let Some(key) = self.find_record(record_id).and_then(|record| record.source.terrain.as_ref()).map(|terrain| String::from(terrain.get_data_key())) else {
			return Ok(());
		};
		let Some(data_entry) = self.terrain_data_table.get_mut(&key) else {
			return Ok(());
		};
		data_entry.is_edited = true;
		data_entry.height_revision += u64::from(change != SceneTerrainChange::Weights);
		let data = data_entry.data.borrow();
		self.is_probe_dirty = true;
		for record in &mut self.record_list {
			let Some(terrain) = record.source.terrain.as_mut().filter(|terrain| terrain.get_data_key() == key).and_then(SceneTerrain::get_terrain_mut) else {
				continue;
			};
			match (change, region) {
				(SceneTerrainChange::Heights, Some(region)) => {
					terrain.update_heights_in(gl, &data, region);
				}
				(SceneTerrainChange::Heights, None) => {
					terrain.update_heights(gl, &data);
				}
				(SceneTerrainChange::Weights, Some(region)) => {
					terrain.update_weights_in(gl, &data, region)?;
				}
				(SceneTerrainChange::Weights, None) => {
					terrain.update_weights(gl, &data)?;
				}
				(SceneTerrainChange::Holes, Some(region)) => {
					terrain.update_holes_in(gl, &data, region)?;
				}
				(SceneTerrainChange::Holes, None) => {
					terrain.update_holes(gl, &data)?;
				}
			}
			if change == SceneTerrainChange::Heights {
				record.source.rest_bounds = Some(terrain.get_bounds());
				record.is_layout_dirty = true;
				self.is_layout_dirty = true;
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 지형 자료를 통째로 바꿔 끼우기. (SceneObject3D::set_terrain_data 가 부른다, 짓지 못하면 앞의 것 그대로)
	//==============================================================================
	fn replace_terrain_data(&mut self, gl: &GlContext, record_id: u64, terrain_data: TerrainData) -> Result<(), String> {
		let key = self.find_record(record_id).and_then(|record| record.source.terrain.as_ref()).map(|terrain| String::from(terrain.get_data_key())).ok_or("Scene3D: 지형이 아니거나 아직 읽는 중이다.")?;
		let data_entry = self.terrain_data_table.get(&key).ok_or("Scene3D: 지형이 아니거나 아직 읽는 중이다.")?;
		if data_entry.data.borrow().get_layer_count() != terrain_data.get_layer_count() {
			return Err(String::from("Scene3D: 새 지형 자료의 레이어 수가 지금 자료와 같아야 한다."));
		}
		let is_user = |record: &SceneRecord| record.source.terrain.as_ref().is_some_and(|terrain| terrain.get_data_key() == key);
		let mut terrain_list: Vec<(usize, Terrain3D)> = Vec::new();
		for (index, record) in self.record_list.iter().enumerate().filter(|(_, record)| is_user(record)) {
			match record.source.terrain.as_ref().map_or(Ok(None), |terrain| terrain.create_replaced_terrain(gl, &terrain_data)) {
				Ok(terrain) => terrain_list.extend(terrain.map(|terrain| (index, terrain))),
				Err(error) => {
					terrain_list.into_iter().for_each(|(_, terrain)| terrain.destroy(gl));
					return Err(error);
				}
			}
		}
		for (index, terrain) in terrain_list {
			let record = &mut self.record_list[index];
			record.source.rest_bounds = Some(terrain.get_bounds());
			record.is_layout_dirty = true;
			if let Some(scene_terrain) = &mut record.source.terrain {
				scene_terrain.replace_terrain(gl, terrain);
			}
		}
		if let Some(data_entry) = self.terrain_data_table.get_mut(&key) {
			data_entry.data.replace(terrain_data);
			data_entry.is_edited = true;
			data_entry.height_revision += 1;
		}
		self.is_layout_dirty = true;
		self.is_probe_dirty = true;
		Ok(())
	}

	//==============================================================================
	/// 여러 물체를 문서에 하나씩 맞추기. (읽지 못하면 거기서 멈추고, 앞의 것은 걸린 채다)
	//==============================================================================
	fn sync_objects(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, is_target: impl Fn(&SceneRecord) -> bool) -> Result<(), String> {
		let record_id_list: Vec<u64> = self.record_list.iter().filter(|record| is_target(record)).map(|record| record.id).collect();
		let mut expansion_list: Vec<SceneExpansion> = Vec::new();
		let result = record_id_list.into_iter().try_for_each(|record_id| self.sync_record_group(gl, renderer, &[record_id], &mut expansion_list));
		self.place_expansions(gl, renderer, expansion_list);
		result
	}

	//==============================================================================
	/// 물체들을 문서에 맞추기. (모형과 도형과 그리기 꼴을 모두 지은 뒤에 한꺼번에 건다, 하나라도 읽지 못하면 모두 앞의 모습 그대로)
	//==============================================================================
	fn sync_records(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, record_id_list: &[u64]) -> Result<(), String> {
		let mut expansion_list: Vec<SceneExpansion> = Vec::new();
		self.sync_record_group(gl, renderer, record_id_list, &mut expansion_list)?;
		self.place_expansions(gl, renderer, expansion_list);
		Ok(())
	}

	//==============================================================================
	/// sync_records 의 몸통. (펼친 프리팹은 씬에 넣지 않고 expansion_list 에 모은다)
	//==============================================================================
	fn sync_record_group(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, record_id_list: &[u64], expansion_list: &mut Vec<SceneExpansion>) -> Result<(), String> {
		let mut loaded_list: Vec<SceneLoadedObject> = Vec::with_capacity(record_id_list.len());
		let mut result = Ok(());
		for record_id in record_id_list {
			match self.load_object(gl, renderer, *record_id) {
				Ok(loaded) => {
					loaded_list.extend(loaded);
				}
				Err(error_message) => {
					result = Err(error_message);
					break;
				}
			}
		}
		if let Err(error_message) = result.and_then(|_| self.check_part_names(expansion_list.iter().chain(loaded_list.iter().filter_map(|loaded| loaded.expansion.as_ref())))) {
			for mut loaded in loaded_list {
				if let Some(foliage_plan) = loaded.drawing.foliage_plan.take() {
					self.release_foliage_plan(gl, renderer, foliage_plan);
				}
				if let Some(source) = loaded.source {
					self.release_source(gl, renderer, source);
				}
				if let Some(expansion) = loaded.expansion {
					self.release_expansion(gl, renderer, expansion);
				}
			}
			return Err(error_message);
		}
		let mut terrain_result = Ok(());
		for SceneLoadedObject { record_id, source, drawing, expansion } in loaded_list {
			expansion_list.extend(expansion);
			let mut previous_source = None;
			let mut previous_model_key_list = Vec::new();
			if let Some(record) = self.find_record_mut(record_id) {
				if let Some(source) = source {
					previous_source = Some(std::mem::replace(&mut record.source, source));
					record.applied_clip_name = None;
					record.refresh_clip();
				}
				record.drawing = drawing;
				if let (Some(terrain_plan), Some(terrain)) = (record.drawing.terrain_plan.take(), record.source.terrain.as_mut()) {
					terrain_result = terrain_result.and(terrain.apply(gl, renderer, read_group(&record.data, "terrain"), &terrain_plan));
					record.source.rest_bounds = terrain.get_terrain().map(Terrain3D::get_bounds);
				}
				if let (Some(foliage_plan), Some(foliage)) = (record.drawing.foliage_plan.take(), record.source.foliage.as_mut()) {
					previous_model_key_list = foliage.list_model_keys();
					foliage.apply(gl, renderer, read_group(&record.data, "foliage"), foliage_plan);
					record.source.rest_bounds = foliage.read_bounds();
				}
				record.is_pose_dirty = true;
				record.is_layout_dirty = true;
			}
			previous_model_key_list.iter().for_each(|model_key| self.release_model(gl, renderer, model_key));
			if let Some(previous_source) = previous_source {
				self.release_source(gl, renderer, previous_source);
			}
		}
		self.is_layout_dirty = true;
		self.is_probe_dirty = true;
		terrain_result
	}

	//==============================================================================
	/// 새로 펼친 프리팹의 안쪽 이름이 겹치는지 살피기. (걸기 바로 앞에)
	//==============================================================================
	fn check_part_names<'e>(&self, expansion_list: impl Iterator<Item = &'e SceneExpansion>) -> Result<(), String> {
		let mut name_set: HashSet<&str> = HashSet::new();
		for expansion in expansion_list {
			for name in expansion.record_list.iter().map(SceneRecord::get_name) {
				if !name_set.insert(name) || self.find_record_index(name).is_some_and(|record_index| self.record_list[record_index].root_id != Some(expansion.root_id)) {
					let file = self.find_record(expansion.root_id).and_then(|root| read_text(&root.data, "prefab")).unwrap_or("");
					return Err(create_scene_error("nameRepeated", format!("Scene3D: 프리팹 {} 안의 물체의 이름 \"{}\" 이(가) 겹친다.", file, name), &[name], &[file]));
				}
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 펼친 프리팹을 씬에 넣기. (놓은 물체 바로 뒤에, 앞에 펼쳤던 것은 놓는다)
	//==============================================================================
	fn place_expansions(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, expansion_list: Vec<SceneExpansion>) {
		if expansion_list.is_empty() {
			return;
		}
		let mut expansion_table: HashMap<u64, SceneExpansion> = expansion_list.into_iter().map(|expansion| (expansion.root_id, expansion)).collect();
		let replaced_id_set: HashSet<u64> = expansion_table.keys().copied().collect();
		for mut record in std::mem::take(&mut self.record_list) {
			if record.root_id.is_some_and(|root_id| replaced_id_set.contains(&root_id)) {
				self.release_source(gl, renderer, record.source);
				continue;
			}
			let expansion = expansion_table.remove(&record.id);
			if let Some(expansion) = &expansion {
				record.part_count = expansion.record_list.len();
				record.prefab_key.clone_from(&expansion.prefab_key);
				record.prefab_file_list.clone_from(&expansion.file_list);
			}
			self.record_list.push(record);
			self.record_list.extend(expansion.into_iter().flat_map(|expansion| expansion.record_list));
		}
		self.refresh_record_tables();
		self.is_layout_dirty = true;
	}

	//==============================================================================
	/// 프리팹 펼치기. (안의 물체를 짓고 모형과 재질까지 읽는다, 아직 씬에 넣지 않는다)
	//==============================================================================
	fn expand_prefab(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, root_id: u64, data: &Value, prefab_key: String) -> Result<SceneExpansion, String> {
		let mut expansion = SceneExpansion { root_id, prefab_key, file_list: Vec::new(), record_list: Vec::new() };
		// 열쇠가 비었으면 프리팹을 지웠거나 멀어서 내려놓는 것이다.
		let Some(file) = read_text(data, "prefab").filter(|_| !expansion.prefab_key.is_empty()) else {
			return Ok(expansion);
		};
		self.create_parts((root_id, data), &join_scene_path("", file), "", &mut Vec::new(), &mut expansion)?;
		for part_index in 0..expansion.record_list.len() {
			if let Err(error_message) = self.load_expansion_part(gl, renderer, &mut expansion.record_list[part_index]) {
				self.release_expansion(gl, renderer, expansion);
				return Err(error_message);
			}
		}
		Ok(expansion)
	}

	//==============================================================================
	/// 펼친 물체 하나의 모형과 재질 읽기.
	//==============================================================================
	fn load_expansion_part(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, part: &mut SceneRecord) -> Result<(), String> {
		let (source, drawing) = self.load_object_data(gl, renderer, part.id, &part.data, None)?;
		part.source = source.unwrap_or_default();
		part.drawing = drawing;
		part.refresh_clip();
		Ok(())
	}

	//==============================================================================
	/// 씬에 넣지 않은 프리팹 놓기.
	//==============================================================================
	fn release_expansion(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, expansion: SceneExpansion) {
		for mut part in expansion.record_list {
			if let Some(foliage_plan) = part.drawing.foliage_plan.take() {
				self.release_foliage_plan(gl, renderer, foliage_plan);
			}
			self.release_source(gl, renderer, part.source);
		}
	}

	//==============================================================================
	/// 프리팹 파일 하나의 물체들 짓기. (안의 프리팹까지 그리는 차례로 expansion 에 담는다)
	///
	/// # 인자
	/// - `root`: 문서에 적힌 놓은 물체의 번호와 값.
	/// - `file`: 프리팹 파일의 경로.
	/// - `owner_name`: 이 파일을 가리키는 물체의 놓은 물체에서 본 이름. (놓은 물체 자신이면 빈 글)
	/// - `chain_list`: 여기까지 거친 프리팹 파일. (고리를 막는다)
	/// - `expansion`: 담을 곳.
	//==============================================================================
	fn create_parts(&mut self, root: (u64, &Value), file: &str, owner_name: &str, chain_list: &mut Vec<String>, expansion: &mut SceneExpansion) -> Result<(), String> {
		let is_looped = chain_list.iter().any(|chain_file| chain_file == file);
		chain_list.push(String::from(file));
		if is_looped {
			return Err(create_scene_error("prefabCycle", format!("Scene3D: 프리팹이 자신을 품고 있다. ({})", chain_list.join(" → ")), &[], &chain_list.iter().map(|file| file.as_ref()).collect::<Vec<&str>>()));
		}
		let prefab = self.acquire_prefab(file)?;
		if !expansion.file_list.iter().any(|read_file| read_file == file) {
			expansion.file_list.push(String::from(file));
		}
		let read_part_name = |name: &str| if owner_name.is_empty() { String::from(name) } else { format!("{}/{}", owner_name, name) };
		for object in &prefab.object_list {
			let serial = self.create_serial();
			let mut part = SceneRecord::new(serial, object.clone(), serial);
			part.root_id = Some(root.0);
			part.part_name = read_part_name(read_scene_name(object));
			part.part_parent_name = read_text(object, "parent").map_or_else(|| String::from(owner_name), read_part_name);
			part.part_surface_name = read_foliage_surface_name(object).map_or(String::new(), read_part_name);
			part.write_part_name(read_scene_name(root.1), root.1);
			part.object_name = Rc::new(SceneObjectName { name: String::from(part.get_name()), next: OnceCell::new() });
			let part_name = part.part_name.clone();
			let part_index = expansion.record_list.len();
			expansion.record_list.push(part);
			if let Some(part_file) = read_text(object, "prefab") {
				self.create_parts(root, &join_scene_path("", part_file), &part_name, chain_list, expansion)?;
				expansion.record_list[part_index].part_count = expansion.record_list.len() - part_index - 1;
			}
		}
		chain_list.pop();
		Ok(())
	}

	//==============================================================================
	/// 프리팹 파일 얻기. (파일마다 한 번만 읽는다)
	//==============================================================================
	fn acquire_prefab(&mut self, file: &str) -> Result<Rc<ScenePrefab>, String> {
		if let Some(prefab) = self.prefab_table.get(file) {
			return Ok(prefab.clone());
		}
		let prefab = Rc::new(ScenePrefab::read(&self.read_bytes(file)?, file)?);
		if prefab.color_space != self.color_space {
			eprintln!("Scene3D: 프리팹 {} 의 색 공간({:?})이 씬의 색 공간({:?})과 다릅니다. 씬의 색 공간으로 그립니다.", file, prefab.color_space, self.color_space);
		}
		let serial = self.create_serial();
		self.write_prefab(file, prefab.clone(), serial);
		Ok(prefab)
	}

	//==============================================================================
	/// 읽은 프리팹을 표에 넣기.
	//==============================================================================
	fn write_prefab(&mut self, file: &str, prefab: Rc<ScenePrefab>, serial: u64) {
		self.prefab_material_table.extend(prefab.material_list.iter().map(|material| (String::from(read_scene_name(material)), (material.clone(), serial))));
		self.prefab_table.insert(String::from(file), prefab);
	}

	//==============================================================================
	/// 읽은 프리팹 잊기. (쓰는 물체는 다음에 맞출 때 파일을 다시 읽어 펼친다)
	//==============================================================================
	fn forget_prefab(&mut self, file: &str) -> Option<Rc<ScenePrefab>> {
		let prefab = self.prefab_table.remove(file);
		for material in prefab.iter().flat_map(|prefab| &prefab.material_list) {
			self.prefab_material_table.remove(read_scene_name(material));
		}
		for record in self.record_list.iter_mut().filter(|record| record.prefab_file_list.iter().any(|prefab_file| prefab_file == file)) {
			record.prefab_key.clear();
		}
		prefab
	}

	//==============================================================================
	/// 프리팹 파일을 다시 읽어 놓은 자리마다 갈아 끼우기. (Scene3D::reload_prefab, 읽지 못하면 앞의 모습 그대로)
	//==============================================================================
	fn reload_prefab(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, file: &str) -> Result<(), String> {
		let user_list: Vec<(u64, String)> = self.record_list.iter().filter(|record| record.prefab_file_list.iter().any(|prefab_file| prefab_file == file)).map(|record| (record.id, record.prefab_key.clone())).collect();
		let user_id_list: Vec<u64> = user_list.iter().map(|(record_id, _)| *record_id).collect();
		let prefab = self.forget_prefab(file);
		let Err(error_message) = self.sync_records(gl, renderer, &user_id_list) else {
			for material in prefab.iter().flat_map(|prefab| &prefab.material_list) {
				if !self.prefab_material_table.contains_key(read_scene_name(material)) {
					self.delete_material_entry(read_scene_name(material));
				}
			}
			return Ok(());
		};
		self.forget_prefab(file);
		if let Some(prefab) = prefab {
			let serial = self.create_serial();
			self.write_prefab(file, prefab, serial);
		}
		for (record_id, prefab_key) in user_list {
			if let Some(record) = self.find_record_mut(record_id) {
				record.prefab_key = prefab_key;
			}
		}
		// 새 재질을 지으며 놓은 앞의 재질을 되돌린다.
		let part_id_list: Vec<u64> = self.record_list.iter().filter(|record| record.root_id.is_some_and(|root_id| user_id_list.contains(&root_id))).map(|record| record.id).collect();
		self.sync_records(gl, renderer, &part_id_list)?;
		Err(error_message)
	}

	//==============================================================================
	/// 재질의 값 찾기. (씬의 재질, 없으면 프리팹의 재질)
	//==============================================================================
	fn find_material(&self, name: &str) -> Option<&Value> {
		find_document_material(&self.data, name).or_else(|| self.prefab_material_table.get(name).map(|(material, _)| material))
	}

	//==============================================================================
	/// 프리팹 안의 물체를 고치려 할 때의 글.
	//==============================================================================
	fn create_part_error(&self, name: &str) -> String {
		let root = self.find_record_index(name).and_then(|record_index| self.record_list[record_index].root_id).and_then(|root_id| self.find_record(root_id));
		let file = root.and_then(|root| read_text(&root.data, "prefab")).unwrap_or("");
		create_scene_error("prefabReadOnly", format!("Scene3D: 프리팹 안의 물체 \"{}\" 은(는) 고치지 못한다. (원본 파일 {} 을(를) 고친다)", name, file), &[name], &[file])
	}

	//==============================================================================
	/// 물체 하나의 모형이나 도형과 그리기 꼴 짓기. (아직 걸지 않는다, 뺀 물체면 None)
	//==============================================================================
	fn load_object(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, record_id: u64) -> Result<Option<SceneLoadedObject>, String> {
		let is_streamed_out = self.is_streamed_out(record_id);
		let Some(record) = self.find_record(record_id) else {
			return Ok(None);
		};
		let data = record.data.clone();
		// 안쪽의 프리팹은 놓은 물체가 한꺼번에 펼친다.
		let prefab_key = if record.root_id.is_none() && !is_streamed_out { create_prefab_key(&data) } else { String::new() };
		// 프리팹을 잊은 뒤라 열쇠가 비었어도 안쪽이 남아 있으면 비운다.
		let is_expanded = prefab_key == record.prefab_key && !(record.root_id.is_none() && prefab_key.is_empty() && record.part_count > 0);
		let expansion = if is_expanded {
			None
		}
		else if let Some(expansion) = self.prepared_expansion.take_if(|expansion| expansion.root_id == record_id && expansion.prefab_key == prefab_key) {
			Some(expansion)
		}
		else {
			Some(self.expand_prefab(gl, renderer, record_id, &data, prefab_key)?)
		};
		match self.load_object_data(gl, renderer, record_id, &data, Some(record_id)) {
			Ok((source, drawing)) => {
				Ok(Some(SceneLoadedObject { record_id, source, drawing, expansion }))
			}
			Err(error_message) => {
				if let Some(expansion) = expansion {
					self.release_expansion(gl, renderer, expansion);
				}
				Err(error_message)
			}
		}
	}

	//==============================================================================
	/// 물체의 값대로 모형이나 도형과 그리기 꼴 짓기.
	///
	/// # 인자
	/// - `record_id`: 물체의 번호.
	/// - `data`: 물체의 값.
	/// - `placed_id`: 이미 걸린 모형을 이어 쓸 물체의 번호. (아직 씬에 없는 물체면 None)
	///
	/// # 돌려줌
	/// 모형이나 도형과 꼴. (걸린 것이 그대로면 앞은 None)
	//==============================================================================
	fn load_object_data(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, record_id: u64, data: &Value, placed_id: Option<u64>) -> Result<(Option<SceneObjectSource>, SceneObjectDrawing), String> {
		let (source_key, model_file) = self.read_source_key(record_id, data);
		let placed_source = placed_id.and_then(|placed_id| self.find_record(placed_id)).map(|record| &record.source);
		let source = if placed_source.is_some_and(|placed_source| placed_source.source_key == source_key) {
			None
		}
		else {
			Some(match model_file {
				Some(model_file) => {
					self.acquire_model(gl, renderer, &source_key, &model_file, read_boolean(data, "isMtoonFollowed") == Some(true))?;
					let model_entry = &self.model_table[&source_key];
					SceneObjectSource { model: Some(model_entry.source.create_instance()?), model_key: Some(source_key.clone()), rest_bounds: model_entry.rest_bounds, source_key, ..SceneObjectSource::default() }
				}
				None if source_key.is_empty() => {
					SceneObjectSource::default()
				}
				None if source_key.starts_with("terrain:") => {
					let terrain = self.acquire_terrain_data(read_text(read_group(data, "terrain"), "file").unwrap_or(""))?;
					SceneObjectSource { terrain: Some(terrain), source_key, ..SceneObjectSource::default() }
				}
				None if source_key.starts_with("foliage:") => {
					let foliage = self.acquire_foliage_data(read_text(read_group(data, "foliage"), "file").unwrap_or(""))?;
					SceneObjectSource { foliage: Some(foliage), source_key, ..SceneObjectSource::default() }
				}
				None => {
					let (mesh, rest_bounds) = self.acquire_mesh(gl, renderer, &source_key, data)?;
					SceneObjectSource { mesh: Some(mesh), rest_bounds, source_key, ..SceneObjectSource::default() }
				}
			})
		};
		let drawn_source = source.as_ref().or_else(|| self.find_record(record_id).map(|record| &record.source));
		let terrain_settings = read_group(data, "terrain").clone();
		let terrain_plan = match drawn_source.and_then(|drawn_source| drawn_source.terrain.as_ref()).map(|terrain| terrain.create_plan(&terrain_settings, |file| self.read_terrain_data_key(file))) {
			Some(terrain_plan) => match self.load_terrain_plan(terrain_plan) {
				Ok(terrain_plan) => {
					Some(terrain_plan)
				}
				Err(error_message) => {
					if let Some(source) = source {
						self.release_source(gl, renderer, source);
					}
					return Err(error_message);
				}
			},
			None => None,
		};
		let mut source = source;
		let drawn_source = source.as_ref().or_else(|| self.find_record(record_id).map(|record| &record.source));
		let (has_mesh, model_key) = drawn_source.map_or((false, None), |drawn_source| (drawn_source.mesh.is_some(), drawn_source.model_key.clone()));
		let drawing = self.create_drawing(gl, renderer, data, has_mesh, model_key.as_deref()).and_then(|mut drawing| {
			drawing.terrain_plan = terrain_plan;
			// 새로 지은 지형은 아직 걸리지 않은 것이라 여기서 다 짓는다. 걸린 지형은 다른 물체까지 다 읽은 뒤에 고친다.
			if let Some(new_source) = source.as_mut() {
				if let (Some(terrain_plan), Some(terrain)) = (drawing.terrain_plan.take(), new_source.terrain.as_mut()) {
					terrain.apply(gl, renderer, &terrain_settings, &terrain_plan)?;
					new_source.rest_bounds = terrain.get_terrain().map(Terrain3D::get_bounds);
				}
			}
			if source.as_ref().or_else(|| self.find_record(record_id).map(|record| &record.source)).is_some_and(|drawn_source| drawn_source.foliage.is_some()) {
				let foliage_plan = self.load_foliage_plan(gl, renderer, data, if source.is_some() { None } else { Some(record_id) })?;
				match source.as_mut().and_then(|new_source| new_source.foliage.as_mut()) {
					Some(foliage) => {
						foliage.apply(gl, renderer, read_group(data, "foliage"), foliage_plan);
						let rest_bounds = foliage.read_bounds();
						if let Some(new_source) = source.as_mut() {
							new_source.rest_bounds = rest_bounds;
						}
					}
					None => {
						drawing.foliage_plan = Some(foliage_plan);
					}
				}
			}
			Ok(drawing)
		});
		match drawing {
			Ok(drawing) => {
				Ok((source, drawing))
			}
			Err(error_message) => {
				if let Some(source) = source {
					self.release_source(gl, renderer, source);
				}
				Err(error_message)
			}
		}
	}

	//==============================================================================
	/// 그리는 차례가 화면을 바꾸는 물체인지. (그 재질이나 drawOptions 가 스텐실이나 깊이 쓰기를 바꾼 것, 메시를 나눠 쓰지 않아 전과 같은 차례로 그린다)
	//==============================================================================
	fn is_order_fixed(&self, data: &Value) -> bool {
		if is_draw_order_fixed(read_group(data, "drawOptions")) {
			return true;
		}
		read_object_material_names(data).into_iter().any(|name| self.find_material(name).is_some_and(is_draw_order_fixed))
	}

	//==============================================================================
	/// 기본 도형 얻기. (같은 값으로 올린 것이 있으면 나눠 쓴다, 라이트맵을 구운 물체처럼 따로여야 하는 것은 열쇠가 다르다)
	//==============================================================================
	fn acquire_mesh(&mut self, gl: &GlContext, renderer: &ToonRenderer, key: &str, data: &Value) -> Result<(Rc<ToonMesh>, Option<SceneBounds3D>), String> {
		if let Some(mesh_entry) = self.mesh_table.get(key) {
			return Ok((Rc::clone(&mesh_entry.mesh), mesh_entry.rest_bounds));
		}
		let (mesh, rest_bounds) = self.create_mesh(gl, renderer, data)?;
		let mesh = Rc::new(mesh);
		self.mesh_table.insert(String::from(key), SceneMesh { mesh: Rc::clone(&mesh), rest_bounds, ray_part_list: None });
		Ok((mesh, rest_bounds))
	}

	//==============================================================================
	/// 기본 도형 올리기.
	//==============================================================================
	fn create_mesh(&self, gl: &GlContext, renderer: &ToonRenderer, data: &Value) -> Result<(ToonMesh, Option<SceneBounds3D>), String> {
		let mesh_settings = read_group(data, "mesh");
		let geometry = create_scene_geometry(mesh_settings);
		let outline_width = read_number(mesh_settings, "outlineWidth").unwrap_or(0.0);
		let part_options = if outline_width > 0.0 { ToonPartOptions { outline_width, ..ToonPartOptions::default() } } else { ToonPartOptions { has_outline: false, ..ToonPartOptions::default() } };
		let mut builder = MeshBuilder::new();
		builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", part_options);
		let arrays = builder.read_arrays();
		let arrays = match &self.lightmap_bake {
			Some(lightmap_bake) => lightmap_bake.read_mesh_arrays(read_lightmap_name(data), &arrays)?,
			None => arrays,
		};
		let mesh = renderer.create_mesh(gl, &arrays).ok_or_else(|| format!("Scene3D: 물체 \"{}\" 의 도형을 올리지 못했다.", read_scene_name(data)))?;
		Ok((mesh, SceneBounds3D::from_points(geometry.positions.chunks_exact(3).map(|position| [position[0], position[1], position[2]]))))
	}

	//==============================================================================
	/// 물체의 그리기 꼴 짓기. (재질의 값, 라이트맵의 자리, 물체의 drawOptions 차례로 뒤가 이긴다)
	//==============================================================================
	fn create_drawing(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, data: &Value, has_mesh: bool, model_key: Option<&str>) -> Result<SceneObjectDrawing, String> {
		let object_settings = read_group(data, "drawOptions");
		let empty_textures = SceneTextureTable::new();
		let is_order_fixed = self.is_order_fixed(data);
		let lightmap_options = self.lightmap_bake.as_ref().map(|lightmap_bake| lightmap_bake.read_draw_options(read_lightmap_name(data))).filter(|options| options.is_lightmap_static);
		let complete_options = |mut options: SceneDrawOptions| {
			if let Some(lightmap_options) = &lightmap_options {
				options.values.is_lightmap_static = true;
				options.values.lightmap_index = lightmap_options.lightmap_index;
				options.values.lightmap_scale_offset = lightmap_options.lightmap_scale_offset;
			}
			apply_draw_options(&mut options.values, object_settings, COMMON_DRAW_OPTION_TABLE, &empty_textures);
			options
		};
		if has_mesh {
			let material_options = match read_text(data, "material") {
				Some(material_name) => self.read_material_options(gl, renderer, material_name, None)?,
				None => self.read_default_mesh_options(),
			};
			let options = complete_options(material_options);
			return Ok(SceneObjectDrawing { is_shadow_caster: options.is_shadow_caster(), options, ..SceneObjectDrawing::default() });
		}
		let Some(model_key) = model_key else {
			return Ok(SceneObjectDrawing { is_shadow_caster: read_boolean(object_settings, "castsShadow") != Some(false), options: complete_options(SceneDrawOptions::default()), ..SceneObjectDrawing::default() });
		};
		let source = &self.model_table[model_key].source;
		let drawable_list = read_scene_drawables(source);
		let override_list = read_group(data, "drawableMaterials").as_array().map_or(&[][..], Vec::as_slice);
		let mut drawing = SceneObjectDrawing { is_order_fixed, is_uv_transform_given: read_given(object_settings, "uvTransform").is_some(), ..SceneObjectDrawing::default() };
		for (drawable_index, drawable) in drawable_list.iter().enumerate() {
			// 번호나 재질 이름이나 메시 노드의 이름, 여럿이 맞으면 뒤 것. (find_drawable_options 와 같은 규칙)
			let drawable_override = override_list.iter().rev().find(|entry| match read_group(entry, "drawable") {
				Value::Number(index) => index.as_f64() == Some(drawable_index as f64),
				Value::String(name) => !name.is_empty() && (*name == drawable.material_name || *name == drawable.node_name),
				_ => false,
			});
			if drawable_override.is_some_and(|entry| read_boolean(entry, "isVisible") == Some(false)) {
				drawing.has_hidden_drawable = true;
				continue;
			}
			let material_name = drawable_override.and_then(|entry| read_text(entry, "material")).or_else(|| read_text(data, "material"));
			let material_options = match material_name {
				Some(material_name) => self.read_material_options(gl, renderer, material_name, Some((model_key, drawable)))?,
				None => match self.model_table[model_key].mtoon_set.as_ref() {
					Some(mtoon_set) => {
						drawing.mtoon_drawable_set.insert(drawable_index);
						SceneDrawOptions { values: mtoon_set.read_static_draw_options(drawable_index), ..SceneDrawOptions::default() }
					}
					None => SceneDrawOptions::default(),
				},
			};
			let options = complete_options(material_options);
			drawing.is_shadow_caster = drawing.is_shadow_caster || options.is_shadow_caster();
			drawing.drawable_options_list.push((drawable_index, options));
		}
		Ok(drawing)
	}

	//==============================================================================
	/// 재질을 적지 않은 기본 도형의 꼴. (흰 Lit 하나를 나눠 쓴다)
	//==============================================================================
	fn read_default_mesh_options(&mut self) -> SceneDrawOptions {
		let (color_space, toon_material_table) = (self.color_space, &mut self.toon_material_table);
		self.default_mesh_options.get_or_insert_with(|| create_material_options(&serde_json::json!({ "name": "sceneDefault", "type": "lit" }), &SceneTextureTable::new(), None, color_space, toon_material_table)).clone()
	}

	//==============================================================================
	/// 모형과 도형 놓기.
	//==============================================================================
	fn release_source(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, mut source: SceneObjectSource) {
		if let Some(mut model) = source.model.take() {
			model.destroy(gl);
		}
		if let Some(model_key) = &source.model_key {
			self.release_model(gl, renderer, model_key);
		}
		if let Some(terrain) = source.terrain.take() {
			let data_key = String::from(terrain.get_data_key());
			terrain.destroy(gl, renderer);
			self.release_terrain_data(&data_key);
		}
		if let Some(foliage) = source.foliage.take() {
			let (data_key, model_key_list) = (String::from(foliage.get_data_key()), foliage.list_model_keys());
			foliage.destroy(gl, renderer);
			model_key_list.iter().for_each(|model_key| self.release_model(gl, renderer, model_key));
			self.release_foliage_data(&data_key);
		}
		if source.mesh.take().is_some() && self.mesh_table.get(&source.source_key).is_some_and(|mesh_entry| Rc::strong_count(&mesh_entry.mesh) == 1) {
			if let Some(mesh) = self.mesh_table.remove(&source.source_key).and_then(|mesh_entry| Rc::try_unwrap(mesh_entry.mesh).ok()) {
				renderer.delete_mesh(gl, mesh);
			}
		}
	}

	//==============================================================================
	/// 물체들 빼기. (딸린 물체와 카메라와 반사 프로브도 같이 뺀다, 없는 이름은 건너뛴다)
	//==============================================================================
	fn delete_objects<'n>(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, name_list: impl Iterator<Item = &'n str>) {
		let mut removed_index_list: Vec<usize> = name_list.filter_map(|name| self.find_record_index(name)).filter(|record_index| self.record_list[*record_index].root_id.is_none()).collect();
		if removed_index_list.is_empty() {
			return;
		}
		let mut child_table: HashMap<&str, Vec<usize>> = HashMap::new();
		for (record_index, record) in self.record_list.iter().enumerate() {
			if let Some(parent_name) = read_text(&record.data, "parent") {
				child_table.entry(parent_name).or_default().push(record_index);
			}
		}
		let mut is_removed_list = vec![false; self.record_list.len()];
		while let Some(record_index) = removed_index_list.pop() {
			if !std::mem::replace(&mut is_removed_list[record_index], true) {
				removed_index_list.extend(child_table.get(self.record_list[record_index].get_name()).into_iter().flatten());
			}
		}
		let mut removed_name_set: HashSet<String> = HashSet::new();
		for (record, is_removed) in std::mem::take(&mut self.record_list).into_iter().zip(is_removed_list) {
			if is_removed {
				removed_name_set.insert(String::from(record.get_name()));
				self.release_source(gl, renderer, record.source);
			}
			else {
				self.record_list.push(record);
			}
		}
		self.refresh_record_tables();
		self.is_layout_dirty = true;
		self.is_probe_dirty = true;
		let is_attached = |attached: &Value| read_text(attached, "parent").is_some_and(|parent_name| removed_name_set.contains(parent_name));
		let removed_camera_list: Vec<String> = read_scene_list(&self.data, "cameras").iter().filter(|camera| is_attached(camera)).map(|camera| String::from(read_scene_name(camera))).collect();
		removed_camera_list.iter().for_each(|name| self.remove_camera(name));
		let previous = self.data.get("reflectionProbes").cloned();
		let probe_list = read_scene_list(&self.data, "reflectionProbes");
		let kept_probe_list: Vec<Value> = probe_list.iter().filter(|probe| !is_attached(probe)).cloned().collect();
		if kept_probe_list.len() < probe_list.len() {
			let next = (!kept_probe_list.is_empty()).then_some(Value::Array(kept_probe_list));
			self.write_section(SceneSection3D::ReflectionProbes, next.clone());
			if let Err(error_message) = self.submit_task(gl, renderer, SceneTaskKind::Section { section: SceneSection3D::ReflectionProbes, previous, next }) {
				self.report_error(error_message);
			}
		}
	}

	//==============================================================================
	/// 카메라 빼기. (Scene3D::remove_camera)
	//==============================================================================
	fn remove_camera(&mut self, name: &str) {
		let camera_list: Vec<Value> = read_scene_list(&self.data, "cameras").iter().filter(|camera| read_scene_name(camera) != name).cloned().collect();
		self.write_list("cameras", camera_list);
		if self.data.get("activeCamera").and_then(Value::as_str) == Some(name) {
			self.data.shift_remove("activeCamera");
		}
	}

	//==============================================================================
	/// 월드 행렬과 경계 다시 셈하기. (물체의 자리나 모형이 바뀐 때만)
	//==============================================================================
	fn refresh_layout(&mut self) {
		if !self.is_layout_dirty {
			return;
		}
		self.is_layout_dirty = false;
		self.layout_serial += 1;
		self.caster_bounds = None;
		self.scene_bounds = None;
		for record_index in 0..self.record_list.len() {
			self.refresh_record_layout(record_index);
			let record = &self.record_list[record_index];
			if !record.is_shown || record.part_count > 0 {
				continue; // 프리팹을 놓은 물체의 상자는 안의 물체가 이미 든다.
			}
			self.scene_bounds = unite_bounds(self.scene_bounds, record.world_motion_bounds);
			if record.drawing.is_shadow_caster {
				self.caster_bounds = unite_bounds(self.caster_bounds, record.world_motion_bounds);
			}
		}
		for record_index in 0..self.record_list.len() {
			let part_count = self.record_list[record_index].part_count;
			if part_count > 0 {
				// 프리팹을 놓은 물체의 상자. (안의 보이는 것 모두, 통째로 숨겼으면 안의 것 모두)
				let is_shown = self.record_list[record_index].is_shown;
				let mut bounds = (None, None);
				for part in self.record_list[record_index + 1..=record_index + part_count].iter().filter(|part| (part.is_shown || !is_shown) && !part.source.source_key.is_empty()) {
					bounds = (unite_bounds(bounds.0, part.world_bounds), unite_bounds(bounds.1, part.world_motion_bounds));
				}
				let record = &mut self.record_list[record_index];
				(record.world_bounds, record.world_motion_bounds) = bounds;
			}
		}
		let object_light_list: Vec<ToonPointLight> = self.record_list.iter().filter(|record| record.is_shown).filter_map(|record| read_given(&record.data, "light").map(|settings| create_object_light(settings, &record.world_matrix))).collect();
		if object_light_list != self.object_light_list {
			self.object_light_list = object_light_list;
			self.is_object_light_dirty = true;
			self.is_probe_dirty = true;
		}
		for (probe_index, probe) in self.attached_probe_list.clone() {
			let Some(settings) = read_scene_list(&self.data, "reflectionProbes").get(probe_index).cloned() else {
				continue;
			};
			let options = self.create_probe_options(&settings);
			if options.position != probe.get_options().position {
				probe.set_options(options);
			}
		}
	}

	//==============================================================================
	/// 물체에 단 빛을 장면 빛에 걸기. (빛이나 물체의 자리가 바뀐 때만)
	//==============================================================================
	fn apply_object_lights(&mut self, renderer: &mut ToonRenderer) {
		self.refresh_layout();
		if std::mem::take(&mut self.is_object_light_dirty) {
			apply_point_lights(renderer.get_light_set_mut().get_light_environment_mut(), self.read_section(SceneSection3D::Light), &self.object_light_list);
		}
	}

	//==============================================================================
	/// 카메라나 반사 프로브가 달릴 수 있는 물체의 이름인지. (씬 문서에 적힌 물체만)
	//==============================================================================
	fn is_parent_name(&self, name: &str) -> bool {
		self.find_record_index(name).is_some_and(|record_index| self.record_list[record_index].root_id.is_none())
	}

	//==============================================================================
	/// 카메라나 반사 프로브가 달린 물체의 월드 행렬. (달리지 않았으면 None)
	//==============================================================================
	fn read_attached_matrix(&mut self, settings: &Value) -> Option<Matrix4> {
		let record_index = read_text(settings, "parent").and_then(|parent_name| self.find_record_index(parent_name))?;
		self.refresh_layout();
		Some(self.record_list[record_index].world_matrix)
	}

	//==============================================================================
	/// 반사 프로브의 월드 값. (물체에 달렸으면 자리와 상자를 함께 옮긴다)
	//==============================================================================
	fn create_probe_options(&mut self, settings: &Value) -> ReflectionProbeOptions {
		let mut options = read_reflection_probe_options(settings, DEFAULT_PROBE_EXTENT);
		if read_given(settings, "faceFiles").is_some() {
			options.refresh = ReflectionProbeRefresh::Manual;
		}
		if let Some(matrix) = self.read_attached_matrix(settings) {
			let world_position = transform_position(&matrix, options.position);
			let offset: [f64; 3] = std::array::from_fn(|axis| world_position[axis] - options.position[axis]);
			let move_position = |position: [f64; 3]| -> [f64; 3] { std::array::from_fn(|axis| position[axis] + offset[axis]) };
			options.position = move_position(options.position);
			options.minimum = move_position(options.minimum);
			options.maximum = move_position(options.maximum);
			options.projection_minimum = options.projection_minimum.map(move_position);
			options.projection_maximum = options.projection_maximum.map(move_position);
		}
		options
	}

	//==============================================================================
	/// 물체 하나의 월드 행렬과 경계. (부모부터, 자신도 부모도 바뀌지 않았으면 앞의 값 그대로)
	//==============================================================================
	fn refresh_record_layout(&mut self, record_index: usize) {
		if self.record_list[record_index].layout_serial == self.layout_serial {
			return;
		}
		self.record_list[record_index].layout_serial = self.layout_serial;
		let parent_index = read_text(&self.record_list[record_index].data, "parent").and_then(|parent_name| self.find_record_index(parent_name));
		if let Some(parent_index) = parent_index {
			self.refresh_record_layout(parent_index);
		}
		let parent_record = parent_index.map(|parent_index| &self.record_list[parent_index]);
		let is_changed = self.record_list[record_index].is_layout_dirty || parent_record.is_some_and(|parent_record| parent_record.is_layout_changed);
		let (mut world_matrix, is_parent_shown) = parent_record.map_or((Matrix4::create_identity(), true), |parent_record| (parent_record.world_matrix, parent_record.is_shown));
		self.record_list[record_index].is_layout_changed = is_changed;
		if !is_changed {
			return;
		}
		self.record_list[record_index].is_layout_dirty = false;
		let motion_bounds = self.read_motion_bounds(record_index);
		let record = &mut self.record_list[record_index];
		apply_object_transform(&mut world_matrix, &record.data);
		if is_scene_upright(&record.data) {
			let [x, y, z] = read_matrix_position(&world_matrix);
			if let Some(terrain) = record.source.terrain.as_mut().and_then(SceneTerrain::get_terrain_mut) {
				terrain.set_position(x, y, z);
			}
			if let Some(foliage) = record.source.foliage.as_mut() {
				foliage.get_foliage_mut().set_position(x, y, z);
			}
		}
		record.world_matrix = world_matrix;
		record.is_shown = is_parent_shown && read_boolean(&record.data, "isVisible") != Some(false);
		let rest_bounds = record.source.rest_bounds;
		let mut model_matrix = world_matrix;
		if let (Some(fit_settings), Some(rest_bounds)) = (read_given(&record.data, "fit"), &rest_bounds) {
			let (scale, translation) = read_fit_transform(rest_bounds, read_number(fit_settings, "size").unwrap_or(1.0), read_text(fit_settings, "axis") == Some("height"));
			model_matrix.translate(translation[0], translation[1], translation[2]);
			model_matrix.scale(scale, scale, scale);
		}
		record.model_matrix = model_matrix;
		record.world_bounds = rest_bounds.map(|bounds| bounds.transform(&model_matrix));
		record.world_motion_bounds = unite_bounds(rest_bounds, motion_bounds).map(|bounds| bounds.transform(&model_matrix));
	}

	//==============================================================================
	/// 클립이 지나는 자리의 상자. (클립을 고르게 나눈 자세마다 재어 두른다, 모형 파일마다 클립 이름으로 기억한다)
	//==============================================================================
	fn read_motion_bounds(&mut self, record_index: usize) -> Option<SceneBounds3D> {
		let record = &self.record_list[record_index];
		let clip_name = record.clip_name.as_ref()?;
		// 되풀이하지 않는 클립은 끝 자세로 멈추므로 끝까지 잰다.
		let is_loop = read_boolean(read_group(&record.data, "animation"), "isLoop") != Some(false);
		let bounds_key = (clip_name.clone(), is_loop);
		let model_entry = self.model_table.get_mut(record.source.model_key.as_ref()?)?;
		if let Some(motion_bounds) = model_entry.motion_bounds_table.get(&bounds_key) {
			return *motion_bounds;
		}
		let source = &mut model_entry.source;
		let duration = source.get_animation_list().iter().find(|animation| animation.name == *clip_name).map_or(0.0, |animation| animation.duration);
		source.play_animation(clip_name, 0.0);
		source.set_animation_loop(is_loop);
		let mut motion_bounds = None;
		for sample_index in 0..MOTION_SAMPLE_COUNT + usize::from(!is_loop) {
			source.set_animation_time(duration * sample_index as f64 / MOTION_SAMPLE_COUNT as f64);
			source.update(0.0);
			motion_bounds = unite_bounds(motion_bounds, read_skinned_bounds(source));
		}
		model_entry.motion_bounds_table.insert(bounds_key, motion_bounds);
		motion_bounds
	}

	//==============================================================================
	/// 카메라에 값 걸기. (fit 이 있으면 물체의 상자에 맞춘다)
	///
	/// # 인자
	/// - `settings`: 카메라의 값. (없으면 Null)
	/// - `aspect_ratio`: 화면의 너비 / 높이.
	/// - `is_streaming`: 나눠 읽기의 거리를 잴 상자에 맞출지.
	//==============================================================================
	fn apply_camera(&mut self, settings: &Value, aspect_ratio: f64, is_streaming: bool) {
		let defaults = Camera3D::new();
		let read_position = |name: &str, default_value: Vector3| read_vector(settings, name).unwrap_or([default_value.x, default_value.y, default_value.z]);
		let mut eye_position = read_position("eyePosition", defaults.get_eye_position());
		let mut target_position = read_position("targetPosition", defaults.get_target_position());
		let mut up_direction = read_position("upDirection", defaults.get_up_direction());
		if let Some(parent_matrix) = self.read_attached_matrix(settings) {
			eye_position = transform_position(&parent_matrix, eye_position);
			target_position = transform_position(&parent_matrix, target_position);
			up_direction = transform_direction(&parent_matrix, up_direction);
		}
		let is_orthographic = read_boolean(settings, "isOrthographic") == Some(true);
		let field_of_view = read_number(settings, "fieldOfView").unwrap_or(defaults.get_field_of_view());
		let mut orthographic_height = read_number(settings, "orthographicHeight").unwrap_or(defaults.get_orthographic_height());
		let mut fit_bounds = None;
		if let Some(fit_settings) = read_given(settings, "fit") {
			self.refresh_layout();
			// 클립이 도는 동안 뻗는 자리까지 든다.
			fit_bounds = match read_text(fit_settings, "object") {
				Some(object_name) if is_streaming => self.find_record_index(object_name).and_then(|record_index| self.read_streaming_fit_bounds(Some(self.record_list[record_index].id))),
				None if is_streaming => self.read_streaming_fit_bounds(None),
				Some(object_name) => self.find_record_index(object_name).and_then(|record_index| self.record_list[record_index].world_motion_bounds),
				None => self.scene_bounds,
			};
			if let Some(fit_bounds) = &fit_bounds {
				let view = read_fit_view(fit_bounds, &FitViewSource { eye_position, target_position, up_direction, is_orthographic, field_of_view, aspect_ratio, margin: read_number(fit_settings, "margin").unwrap_or(DEFAULT_FIT_MARGIN) });
				eye_position = view.eye_position;
				target_position = view.target_position;
				orthographic_height = if is_orthographic { view.orthographic_height } else { orthographic_height };
			}
		}
		let near_distance = read_number(settings, "nearDistance").unwrap_or(defaults.get_near_distance());
		let far_distance = read_number(settings, "farDistance").unwrap_or(defaults.get_far_distance());
		let mut camera = self.camera.borrow_mut();
		camera.set_aspect_ratio(aspect_ratio);
		if is_orthographic {
			camera.set_orthographic(orthographic_height, near_distance, far_distance);
		}
		else {
			camera.set_perspective(field_of_view, near_distance, far_distance);
		}
		camera.look_at(create_vector(eye_position), create_vector(target_position), create_vector(up_direction));
		if let Some(fit_bounds) = fit_bounds.filter(|_| read_given(settings, "nearDistance").is_none() && read_given(settings, "farDistance").is_none()) {
			let clip_bounds = self.scene_bounds.unwrap_or(fit_bounds);
			camera.fit_clip_distances(create_vector(clip_bounds.read_center()), clip_bounds.read_radius() * 1.01, DEFAULT_MINIMUM_NEAR_DISTANCE, DEFAULT_MAXIMUM_DEPTH_RATIO);
		}
	}

	//==============================================================================
	/// 후처리 지우기. (색 표 텍스처까지, 다음 그리기에서 문서대로 다시 짓는다)
	//==============================================================================
	fn delete_post_process(&mut self, gl: &GlContext) {
		if let Some(mut post_process) = self.post_process.take() {
			post_process.delete_color_lookup_texture(gl, self.color_lookup_texture.take());
			post_process.destroy(gl);
			self.applied_post_process = None;
		}
	}

	//==============================================================================
	/// 후처리를 문서에 맞추기. (생성 때만 정하는 칸이 바뀌거나 적었던 칸을 지웠으면 다시 짓는다)
	//==============================================================================
	fn refresh_post_process(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		let Some((serial, settings)) = self.read_enabled_section(SceneSection3D::PostProcess) else {
			self.delete_post_process(gl);
			return Ok(());
		};
		let is_rebuilt = self.applied_post_process.as_ref().is_some_and(|(applied_serial, applied_settings)| {
			*applied_serial != serial && (has_removed_setting(Some(applied_settings), Some(&settings)) || ["useFloatColor", "depthBits", "useStencil"].into_iter().any(|name| !is_same_scene_value(applied_settings.get(name), settings.get(name)))
				|| read_given(applied_settings, "litArea").is_some() != read_given(&settings, "litArea").is_some())
		});
		if is_rebuilt {
			self.delete_post_process(gl);
		}
		let has_color_lookup = !self.read_color_lookup_key().is_empty();
		let is_applied = self.applied_post_process.as_ref().is_some_and(|(applied_serial, _)| *applied_serial == serial);
		let post_process = match &mut self.post_process {
			Some(post_process) => post_process,
			None => self.post_process.insert(create_post_process(gl, width, height, &settings, self.color_space)?),
		};
		if !is_applied {
			let color_lookup = match self.color_lookup_file.as_ref().filter(|_| has_color_lookup) {
				Some((_, color_lookup)) => {
					let texture = match self.color_lookup_texture {
						Some(texture) => texture,
						None => *self.color_lookup_texture.insert(post_process.create_color_lookup_texture(gl, color_lookup)?),
					};
					Some((texture, (color_lookup.domain_minimum, color_lookup.domain_maximum)))
				}
				None => {
					None
				}
			};
			apply_post_process_settings(gl, post_process, &settings, color_lookup)?;
			self.applied_post_process = Some((serial, settings));
		}
		post_process.resize(gl, width, height)
	}

	//==============================================================================
	/// 화면 바깥선 지우기.
	//==============================================================================
	fn delete_screen_outline(&mut self, gl: &GlContext) {
		if let Some(mut screen_outline) = self.screen_outline.take() {
			screen_outline.destroy(gl);
		}
		self.applied_screen_outline = None;
	}

	//==============================================================================
	/// 화면 바깥선을 문서에 맞추기.
	//==============================================================================
	fn refresh_screen_outline(&mut self, gl: &GlContext) -> Result<(), String> {
		let Some((serial, settings)) = self.read_enabled_section(SceneSection3D::ScreenOutline) else {
			self.delete_screen_outline(gl);
			return Ok(());
		};
		if self.applied_screen_outline.as_ref().is_some_and(|(applied_serial, applied_settings)| *applied_serial != serial && has_removed_setting(Some(applied_settings), Some(&settings))) {
			self.delete_screen_outline(gl);
		}
		let screen_outline = match &mut self.screen_outline {
			Some(screen_outline) => screen_outline,
			None => self.screen_outline.insert(ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space: self.color_space })?),
		};
		if self.applied_screen_outline.as_ref().is_none_or(|(applied_serial, _)| *applied_serial != serial) {
			apply_screen_outline_settings(screen_outline, &settings);
			self.applied_screen_outline = Some((serial, settings));
		}
		Ok(())
	}

	//==============================================================================
	/// 해 그림자 판 지우기.
	//==============================================================================
	fn delete_shadow_map(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) {
		if let Some(shadow_map) = self.shadow_map.take() {
			renderer.set_shadow(None, DEFAULT_SHADOW_STRENGTH);
			shadow_map.destroy(gl);
		}
		self.applied_shadow = None;
	}

	//==============================================================================
	/// 해 그림자 판을 문서에 맞추고 빛 행렬 정하기. (extent 를 적지 않으면 드리우는 물체에 맞춘다)
	//==============================================================================
	fn refresh_shadow_map(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let Some((serial, settings)) = self.read_enabled_section(SceneSection3D::Shadow) else {
			self.delete_shadow_map(gl, renderer);
			return Ok(());
		};
		if self.applied_shadow.as_ref().is_some_and(|(applied_serial, applied_settings)| *applied_serial != serial && has_removed_setting(Some(applied_settings), Some(&settings))) {
			self.delete_shadow_map(gl, renderer);
		}
		let shadow_map = match &mut self.shadow_map {
			Some(shadow_map) => shadow_map,
			None => self.shadow_map.insert(match read_integer(&settings, "resolution") {
				Some(resolution) => ShadowMap::new(gl, resolution)?,
				None => ShadowMap::new_from_quality(gl)?,
			}),
		};
		if self.applied_shadow.as_ref().is_none_or(|(applied_serial, _)| *applied_serial != serial) {
			SceneState::apply_shadow_settings(gl, renderer, shadow_map, &settings);
			self.applied_shadow = Some((serial, settings.clone()));
		}
		let sun_direction = create_vector(renderer.get_sun_direction());
		if let Some(extent) = read_number(&settings, "extent") {
			shadow_map.update_light_matrix(create_vector(read_vector(&settings, "focusPosition").unwrap_or([0.0; 3])), sun_direction, extent, read_number(&settings, "nearDistance").unwrap_or(extent * 0.1), read_number(&settings, "farDistance").unwrap_or(extent * 4.0));
		}
		else if let (Some(caster_bounds), Some(scene_bounds)) = (&self.caster_bounds, &self.scene_bounds) {
			let fit = read_fit_shadow(caster_bounds, scene_bounds, read_number(&settings, "margin").unwrap_or(DEFAULT_SHADOW_MARGIN));
			shadow_map.update_light_matrix(create_vector(fit.focus_position), sun_direction, fit.extent, fit.near_distance, fit.far_distance);
		}
		if shadow_map.is_character_shadow_enabled() {
			let bounds_list: Vec<CharacterShadowBounds> = self.record_list.iter().filter(|record| record.is_shown && record.is_character_caster()).filter_map(|record| record.world_motion_bounds).map(|bounds| CharacterShadowBounds { center: bounds.read_center(), radius: bounds.read_radius() }).collect();
			shadow_map.fit_character_light_matrix(&bounds_list, sun_direction, DEFAULT_CHARACTER_SHADOW_MARGIN);
		}
		Ok(())
	}

	//==============================================================================
	/// 해 그림자 판의 값 걸기.
	//==============================================================================
	fn apply_shadow_settings(gl: &GlContext, renderer: &mut ToonRenderer, shadow_map: &mut ShadowMap, settings: &Value) {
		if let Some(resolution) = read_integer(settings, "resolution").filter(|resolution| shadow_map.get_resolution() != *resolution) {
			shadow_map.set_resolution(gl, resolution);
		}
		if let Some(character_resolution) = read_integer(settings, "characterResolution") {
			shadow_map.set_character_shadow_enabled(gl, character_resolution > 0);
			shadow_map.set_character_resolution(gl, character_resolution);
		}
		let (depth_bias, normal_bias) = (read_number(settings, "depthBias"), read_number(settings, "normalBias"));
		if depth_bias.is_some() || normal_bias.is_some() {
			shadow_map.set_bias(depth_bias.unwrap_or(shadow_map.get_depth_bias()), normal_bias.unwrap_or(shadow_map.get_normal_bias()));
		}
		if let Some(light_angular_radius) = read_number(settings, "lightAngularRadius") {
			shadow_map.set_light_angular_radius(light_angular_radius);
		}
		if let Some(focus_step) = read_number(settings, "focusStep") {
			shadow_map.set_focus_step(focus_step);
		}
		if let Some(update_mode) = read_text(settings, "updateMode") {
			shadow_map.set_update_mode(read_shadow_update_mode(update_mode), read_integer(settings, "updateInterval").unwrap_or(1).max(0) as u32);
		}
		let shadow_filter = read_text(settings, "filter");
		renderer.set_shadow_filter(shadow_filter.map_or(ShadowFilter::Pcf3x3, read_shadow_filter));
		renderer.set_quality_following(QualityItem::ShadowFilter, shadow_filter.is_none());
		renderer.set_shadow(Some(shadow_map), read_number(settings, "strength").unwrap_or(DEFAULT_SHADOW_STRENGTH));
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 아틀라스를 문서에 맞추기. (그림자를 드리우는 점광이 있을 때만)
	//==============================================================================
	fn refresh_shadow_atlas(&mut self, gl: &GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
		let shadow_settings = self.read_section(SceneSection3D::Shadow);
		let light_source_list = renderer.get_light_set().get_light_environment().read_shadow_light_sources();
		let is_used = light_source_list.iter().any(|light_source| light_source.casts_shadow) && read_boolean(shadow_settings, "isEnabled") != Some(false);
		let settings = read_group(shadow_settings, "atlas").clone();
		if self.shadow_atlas.is_some() && (!is_used || !is_same_scene_value(Some(&self.applied_shadow_atlas), Some(&settings))) {
			renderer.set_local_shadows(None, 1.0);
			if let Some(shadow_atlas) = self.shadow_atlas.take() {
				shadow_atlas.destroy(gl);
			}
		}
		if !is_used {
			return Ok(());
		}
		let shadow_atlas = match &mut self.shadow_atlas {
			Some(shadow_atlas) => shadow_atlas,
			None => {
				let shadow_atlas = self.shadow_atlas.insert(ShadowAtlas::new_from_quality(gl)?);
				let (resolution, tile_resolution) = (read_integer(&settings, "resolution"), read_integer(&settings, "tileResolution"));
				if resolution.is_some() || tile_resolution.is_some() {
					// 적은 칸만 정하고, 적지 않은 칸은 품질 항목을 따른다.
					shadow_atlas.set_resolution(gl, resolution.unwrap_or(shadow_atlas.get_resolution()), tile_resolution.unwrap_or(shadow_atlas.get_tile_resolution()));
					shadow_atlas.set_quality_following(QualityItem::LocalShadowResolution, resolution.is_none());
					shadow_atlas.set_quality_following(QualityItem::LocalShadowTileResolution, tile_resolution.is_none());
				}
				renderer.set_local_shadows(Some(shadow_atlas), read_number(&settings, "strength").unwrap_or(1.0));
				self.applied_shadow_atlas = settings;
				shadow_atlas
			}
		};
		shadow_atlas.update_lights(&light_source_list);
		Ok(())
	}

	//==============================================================================
	/// 한 프레임 그리기. (is_overlay 면 엔진의 2D 위라, 비치는 바탕은 화면을 비우지 않고 얹는다)
	//==============================================================================
	fn draw_to(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, output_framebuffer: Option<GlFramebuffer>, output_viewport: [i32; 4], is_overlay: bool) {
		if self.is_destroyed || gl.is_context_lost() {
			return;
		}
		self.refresh_context(gl, renderer);
		if !self.is_context_alive() {
			return;
		}
		self.process_tasks(gl, renderer, true);
		let width = output_viewport[2].max(1);
		let height = output_viewport[3].max(1);
		let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
		let mut previous_viewport = [0i32; 4];
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut previous_viewport);
		}
		self.apply_object_lights(renderer);
		let camera_settings = self.read_active_camera().cloned().unwrap_or(Value::Null);
		let result = self.refresh_post_process(gl, width, height).and_then(|_| self.refresh_screen_outline(gl)).and_then(|_| {
			self.apply_camera(&camera_settings, width as f64 / height as f64, false);
			self.refresh_shadow_map(gl, renderer)
		}).and_then(|_| self.refresh_shadow_atlas(gl, renderer));
		// 흐르는 텍스처를 움직이고 고친 빛을 따라간다.
		let mtoon_delta_time = std::mem::take(&mut self.mtoon_delta_time);
		for mtoon_set in self.model_table.values_mut().filter_map(|model_entry| model_entry.mtoon_set.as_mut()) {
			mtoon_set.update(renderer, mtoon_delta_time);
		}
		match result {
			Ok(()) => {
				let mut foliage_result = Ok(());
				for record in self.record_list.iter_mut().filter(|record| record.is_shown) {
					record.refresh_pose(gl, &self.model_table);
					if let Some(foliage) = record.source.foliage.as_mut() {
						let data = Rc::clone(foliage.get_data());
						foliage.get_foliage_mut().set_time(Some(self.elapsed_time));
						foliage_result = foliage_result.and(foliage.get_foliage_mut().update(gl, renderer, &data.borrow(), &self.camera.borrow()));
					}
				}
				if let Err(error_message) = foliage_result {
					self.report_error(error_message);
				}
				let rest_model_key_list: Vec<String> = self.record_list.iter().filter(|record| record.is_shown && record.is_rest_model_drawn()).filter_map(|record| record.source.model_key.as_ref()).filter(|model_key| self.model_table.get(*model_key).is_some_and(|model_entry| model_entry.rest_model.is_none())).cloned().collect();
				rest_model_key_list.iter().for_each(|model_key| self.refresh_rest_model(model_key));
				renderer.clear_screen_rect();
				renderer.set_frame_time(self.elapsed_time);
				self.draw_records(gl, renderer, output_framebuffer, output_viewport, is_overlay);
			}
			Err(error_message) => {
				self.report_error(error_message);
			}
		}
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, previous_framebuffer);
			gl.viewport(previous_viewport[0], previous_viewport[1], previous_viewport[2], previous_viewport[3]);
		}
	}

	//==============================================================================
	/// 물체를 문서의 차례대로 담아 그리기. (그림자, 반사 프로브, 장면, 후처리)
	//==============================================================================
	fn draw_records(&mut self, gl: &GlContext, renderer: &mut ToonRenderer, output_framebuffer: Option<GlFramebuffer>, output_viewport: [i32; 4], is_overlay: bool) {
		let environment_settings = self.read_section(SceneSection3D::Environment);
		let background_color = read_vector(environment_settings, "backgroundColor").unwrap_or([0.0; 3]);
		let background_alpha = read_number(environment_settings, "backgroundAlpha").unwrap_or(1.0);
		let hair_shadow = read_hair_shadow(self.read_section(SceneSection3D::HairShadow));
		let lit_area_settings = read_group(self.read_section(SceneSection3D::PostProcess), "litArea").clone();
		let is_hdr = self.post_process.as_ref().is_some_and(PostProcessStack::get_use_float_color);
		let camera = self.camera.borrow();
		let mut queue = DrawQueue3D::new();
		queue.set_hair_shadow(&hair_shadow);
		for record in self.record_list.iter().filter(|record| record.is_shown) {
			record.add_to_queue(&mut queue, &self.model_table, &camera, output_viewport[3].max(1) as f64);
		}
		if let Some(shadow_map) = &self.shadow_map {
			queue.draw_shadows(gl, renderer, shadow_map);
		}
		if let Some(shadow_atlas) = &self.shadow_atlas {
			queue.draw_local_shadows(gl, renderer, shadow_atlas);
		}
		if let Some(reflection_probes) = &self.reflection_probes {
			// 저절로 찍는 것은 씬을 고친 뒤 다시 찍는다. 클립이 움직인 것만으로는 다시 찍지 않는다.
			if std::mem::take(&mut self.is_probe_dirty) {
				for probe in reflection_probes.get_probes().iter().filter(|probe| probe.get_options().refresh != ReflectionProbeRefresh::Manual) {
					probe.request_capture();
				}
			}
			reflection_probes.update(gl, renderer, |renderer, view| queue.draw_probe_view(gl, renderer, view), usize::MAX);
		}
		renderer.set_hdr_output(is_hdr);
		if let Some(screen_outline) = &mut self.screen_outline {
			screen_outline.set_hdr_output(is_hdr);
			queue.set_screen_outline(Some(screen_outline));
		}
		match &mut self.post_process {
			Some(post_process) => {
				post_process.set_alpha_output(background_alpha < 1.0, background_alpha);
				if lit_area_settings.is_object() {
					post_process.set_lit_area(read_vector(&lit_area_settings, "center").unwrap_or([0.0; 3]), read_number(&lit_area_settings, "innerRadius").unwrap_or(0.0), read_number(&lit_area_settings, "outerRadius").unwrap_or(1.0), &camera.get_inverse_view_projection_matrix());
				}
				post_process.begin(gl, if is_hdr { background_color } else { encode_display_color(background_color, self.color_space) });
				queue.set_post_process(Some(post_process));
				queue.draw(gl, renderer, &camera);
				queue.end_post_process(gl, renderer, output_framebuffer, output_viewport);
			}
			None => {
				SceneState::clear_output(gl, output_framebuffer, output_viewport, encode_display_color(background_color, self.color_space), background_alpha, is_overlay);
				queue.draw(gl, renderer, &camera);
			}
		}
	}

	//==============================================================================
	/// 화면에 바로 그릴 자리 비우기. (후처리를 적지 않은 씬)
	//==============================================================================
	fn clear_output(gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, output_viewport: [i32; 4], color: [f64; 3], background_alpha: f64, is_overlay: bool) {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, output_framebuffer);
			gl.viewport(output_viewport[0], output_viewport[1], output_viewport[2], output_viewport[3]);
			let is_color_cleared = !is_overlay || background_alpha >= 1.0;
			let clear_mask = (if is_color_cleared { glow::COLOR_BUFFER_BIT } else { 0 }) | (if is_overlay { 0 } else { glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT });
			if clear_mask == 0 {
				return;
			}
			let is_scissor_test_enabled = gl.is_enabled(glow::SCISSOR_TEST);
			let mut scissor_box = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::SCISSOR_BOX, &mut scissor_box);
			// 바깥에서 건 가위(2D 자르기)가 있으면 겹친 자리만 비운다.
			let (mut left, mut bottom, mut right, mut top) = (output_viewport[0], output_viewport[1], output_viewport[0] + output_viewport[2], output_viewport[1] + output_viewport[3]);
			if is_scissor_test_enabled {
				left = left.max(scissor_box[0]);
				bottom = bottom.max(scissor_box[1]);
				right = right.min(scissor_box[0] + scissor_box[2]);
				top = top.min(scissor_box[1] + scissor_box[3]);
			}
			let clear_color = color.map(|value| (value * background_alpha) as f32);
			gl.enable(glow::SCISSOR_TEST);
			gl.scissor(left, bottom, (right - left).max(0), (top - bottom).max(0));
			gl.color_mask(true, true, true, true);
			gl.depth_mask(true);
			gl.clear_color(clear_color[0], clear_color[1], clear_color[2], background_alpha as f32);
			gl.clear(clear_mask);
			gl.scissor(scissor_box[0], scissor_box[1], scissor_box[2], scissor_box[3]);
			if !is_scissor_test_enabled {
				gl.disable(glow::SCISSOR_TEST);
			}
		}
	}
}

//==============================================================================
/// 고침 하나의 손잡이. (원본이 돌려주는 프로미스, 파일을 다 읽어 걸리면 끝난다)
/// - 그 자리에서 읽는 씬(create_from_files 의 읽는 함수, 데스크탑의 load_from_url)이면 받은 때 이미 끝나 있다. 웹처럼 받는 동안이면 draw 나 이 손잡이의 await 가 이어 간다.
/// - 받아 보니 읽지 못하는 파일이면 결과가 Err 이고, 문서와 화면은 앞의 값으로 돌아간다. 읽는 사이 씬을 지웠거나 컨텍스트를 잃었으면 조용히 Ok 로 끝난다.
///
/// # 예제
/// 받는 동안 앞의 모습으로 그리다가 결과를 보기
/// ```rust,no_run
/// use serde_json::json;
/// use vanilla::{GlContext, Scene3D, SceneTask3D};
///
/// fn wear_metal(gl: &GlContext, scene: &Scene3D) -> Result<SceneTask3D, String> {
/// 	scene.set_material_settings(gl, "armor", json!({ "metallicRoughnessTexture": "textures/armor.png", "metallicFactor": 1 }))
/// }
///
/// fn check(task: &SceneTask3D) {
/// 	match task.get_result() {
/// 		None => println!("loading"),
/// 		Some(Ok(())) => println!("applied"),
/// 		Some(Err(error_message)) => println!("{}", error_message),
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct SceneTask3D {
	state: Weak<RefCell<SceneState>>,
	result: SceneTaskResult,
}

impl SceneTask3D {
	//==============================================================================
	/// 끝났는지. (걸렸거나 실패했거나)
	///
	/// # 돌려줌
	/// 끝났으면 true.
	//==============================================================================
	pub fn is_finished(&self) -> bool {
		self.result.borrow().is_some()
	}

	//==============================================================================
	/// 결과 반환.
	///
	/// # 돌려줌
	/// 걸렸으면 Ok, 읽지 못했으면 까닭을 담은 Err. (아직이면 None)
	//==============================================================================
	pub fn get_result(&self) -> Option<Result<(), String>> {
		self.result.borrow().clone()
	}
}

impl std::fmt::Debug for SceneTask3D {
	//==============================================================================
	/// 디버그 출력. (결과만)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("SceneTask3D").field("result", &self.result.borrow()).finish()
	}
}

impl Future for SceneTask3D {
	type Output = Result<(), String>;

	//==============================================================================
	/// 폴링. (엔진 작업 안에서 await 하면 그 엔진의 GL 로 일을 이어 간다)
	//==============================================================================
	fn poll(self: Pin<&mut SceneTask3D>, context: &mut Context<'_>) -> Poll<Result<(), String>> {
		if !self.is_finished() {
			continue_tasks(&self.state, false);
		}
		match self.get_result() {
			Some(result) => {
				Poll::Ready(result)
			}
			None if self.state.strong_count() == 0 => {
				Poll::Ready(Ok(()))
			}
			None => {
				context.waker().wake_by_ref();
				Poll::Pending
			}
		}
	}
}

//==============================================================================
/// 폴링하는 엔진의 GL 로 씬의 일 이어 하기.
//==============================================================================
fn continue_tasks(state: &Weak<RefCell<SceneState>>, is_streaming_continued: bool) {
	let Some(state) = state.upgrade() else {
		return;
	};
	task::with_polling_graphic(|graphic| {
		let gl = graphic.get_tracked_gl();
		let renderer = state.borrow().renderer.clone();
		let mut state = state.borrow_mut();
		if !state.is_destroyed && !gl.is_context_lost() {
			let renderer = &mut *renderer.borrow_mut();
			state.refresh_context(gl, renderer);
			if is_streaming_continued {
				state.update_streaming();
			}
			state.process_tasks(gl, renderer, is_streaming_continued);
		}
	});
}

//==============================================================================
/// 씬 파일 받기의 손잡이. (Scene3D::load_from_url 이 준다, 씬 파일과 딸린 파일을 다 받으면 create_scene 으로 짓는다)
///
/// # 예제
/// 다 받으면 한 번 짓기
/// ```rust,no_run
/// use vanilla::{GlContext, Scene3D, Scene3DLoadHandle};
///
/// fn build_when_loaded(gl: &GlContext, load_handle: &Scene3DLoadHandle, scene: &mut Option<Scene3D>) -> Result<(), String> {
/// 	if scene.is_none() {
/// 		*scene = load_handle.create_scene(gl).transpose()?;
/// 	}
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct Scene3DLoadHandle {
	load: Rc<RefCell<SceneLoad>>,
}

//==============================================================================
/// 받기의 속.
//==============================================================================
struct SceneLoad {
	text_handle: AssetLoadHandle,
	/// 받은 씬 글을 읽은 것. (아직이면 None)
	document: Option<Result<Map<String, Value>, String>>,
	request: Rc<RefCell<dyn FnMut(&str) -> AssetLoadHandle>>,
	table: HashMap<String, AssetLoadHandle>,
	fbx_texture_table: SceneFbxTextureTable,
	prefab_table: ScenePrefabDraftTable,
}

impl SceneLoad {
	//==============================================================================
	/// 받기 이어 가기. (씬 글 → 딸린 파일 → 라이트맵 자료의 파일과 FBX 의 텍스처와 프리팹이 쓰는 파일, 다 끝났으면 true)
	//==============================================================================
	fn advance(&mut self) -> bool {
		if !self.text_handle.is_finished() {
			return false;
		}
		let document = self.document.get_or_insert_with(|| match self.text_handle.get_bytes() {
			Some(bytes) => parse_scene_text(&String::from_utf8_lossy(&bytes)),
			None => Err(create_scene_error("fileUnreadable", format!("Scene3D: 파일을 받지 못했다. ({})", self.text_handle.get_error_message().unwrap_or_default()), &[], &[&self.text_handle.get_error_message().unwrap_or_default()])),
		});
		let Ok(data) = document else {
			return true;
		};
		let object_list: Vec<&Value> = read_scene_list(data, "objects").iter().collect();
		let mut fetcher = SceneFileFetcher { request: self.request.clone(), table: std::mem::take(&mut self.table), fbx_texture_table: std::mem::take(&mut self.fbx_texture_table), prefab_table: std::mem::take(&mut self.prefab_table) };
		let is_finished = loop {
			let bake_data = data.get("lightmap").and_then(Value::as_str).and_then(|file| fetcher.table.get(&join_scene_path("", file))).and_then(AssetLoadHandle::get_bytes).and_then(|bytes| serde_json::from_slice(&bytes).ok());
			let previous_count = fetcher.table.len();
			let mut file_list = list_document_files(data, &object_list, bake_data.as_ref(), |name| find_document_material(data, name));
			let prefab_list = list_near_prefabs(data, &object_list);
			file_list.extend(fetcher.list_prefab_files(prefab_list, data, bake_data.as_ref(), &HashMap::new(), |_| None).iter().map(|file| join_scene_path("", file)));
			let is_finished = fetcher.request_files_with_textures(&file_list, &HashMap::new());
			if !is_finished || fetcher.table.len() == previous_count {
				break is_finished;
			}
		};
		self.table = fetcher.table;
		self.fbx_texture_table = fetcher.fbx_texture_table;
		self.prefab_table = fetcher.prefab_table;
		is_finished
	}
}

impl Scene3DLoadHandle {
	//==============================================================================
	/// 씬 파일 받기의 손잡이 반환. (딸린 파일은 들지 않는다)
	///
	/// # 돌려줌
	/// 씬 글의 바이트 읽기 손잡이.
	//==============================================================================
	pub fn get_load_handle(&self) -> AssetLoadHandle {
		self.load.borrow().text_handle.clone()
	}

	//==============================================================================
	/// 끝났는지. (씬 파일과 딸린 모형, 텍스처, 구운 것까지 받았거나 실패했거나, 부를 때마다 받을 것을 이어 부탁한다)
	///
	/// # 돌려줌
	/// 받기가 끝났으면 true.
	//==============================================================================
	pub fn is_finished(&self) -> bool {
		self.load.borrow_mut().advance()
	}

	//==============================================================================
	/// 받은 파일로 씬 짓기. (다시 부르면 씬이 하나 더 생긴다)
	///
	/// # 인자
	/// - `gl`: 씬을 지을 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 받는 중이면 None. 끝났으면 지은 씬, 받지 못했거나 꼴이 틀렸거나 짓지 못하면 까닭을 담은 Err.
	//==============================================================================
	pub fn create_scene(&self, gl: &GlContext) -> Option<Result<Scene3D, String>> {
		if !self.is_finished() {
			return None;
		}
		let load = self.load.borrow();
		match load.document.clone()? {
			Ok(data) => {
				Some(Scene3D::create_from_document(gl, data, SceneFileSource::Fetch(SceneFileFetcher { request: load.request.clone(), table: load.table.clone(), fbx_texture_table: load.fbx_texture_table.clone(), prefab_table: load.prefab_table.clone() })))
			}
			Err(error_message) => {
				Some(Err(error_message))
			}
		}
	}
}

impl std::fmt::Debug for Scene3DLoadHandle {
	//==============================================================================
	/// 디버그 출력. (씬 파일의 손잡이와 받는 파일 수)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let load = self.load.borrow();
		formatter.debug_struct("Scene3DLoadHandle").field("text_handle", &load.text_handle).field("file_count", &load.table.len()).finish()
	}
}

//==============================================================================
/// 3D 씬의 물체 하나의 손잡이. (모형이나 기본 도형 하나와 그 자리, 재질, 애니메이션, 유니티의 GameObject 하나와 그 Renderer 자리)
/// - Scene3D 의 find_object, find_slot, add_object 로 받는다. 값은 모두 씬의 문서에 있고 이것은 그 물체를 가리키는 손잡이라, 고친 값은 to_json_text 에 그대로 담긴다. (clone 은 같은 물체를 가리킨다)
/// - 파일을 읽는 고침(모형, 재질)은 다 읽은 뒤에 걸린다. 읽는 동안에는 앞의 모습으로 그린다. 읽지 못하면 문서도 앞의 값으로 돌아가고 Err 다.
/// - 씬에서 뺀 물체의 손잡이는 이름만 남고 값은 빈 것이다.
///
/// # 예제
/// 빈 자리에 여우를 넣고 걷게 하기
/// ```rust,no_run
/// use serde_json::json;
/// use vanilla::{GlContext, Scene3D};
///
/// fn walk_fox(gl: &GlContext, scene: &Scene3D, fox_bytes: &[u8]) -> Result<(), String> {
/// 	let object = scene.find_slot().ok_or("no slot")?;
/// 	object.set_model(gl, Some("fox.glb"), Some(fox_bytes))?;
/// 	object.set_settings(gl, json!({ "animation": { "clip": "Walk" } }))?;
/// 	scene.update(0.5);
/// 	assert_eq!(object.get_animation_time(), 0.5);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct SceneObject3D {
	state: Rc<RefCell<SceneState>>,
	record_id: u64,
	name: Rc<SceneObjectName>,
}

impl SceneObject3D {
	//==============================================================================
	/// 같은 물체의 손잡이인지. (이름이 같아도 뺐다 다시 넣은 것이면 다른 물체다)
	//==============================================================================
	pub(crate) fn is_same_object(&self, other: &SceneObject3D) -> bool {
		self.record_id == other.record_id && Rc::ptr_eq(&self.state, &other.state)
	}

	//==============================================================================
	/// 이름 반환.
	///
	/// # 돌려줌
	/// 이름. (씬 안에서 하나뿐이다)
	//==============================================================================
	pub fn get_name(&self) -> &str {
		let mut object_name: &SceneObjectName = &self.name;
		while let Some(next_name) = object_name.next.get() {
			object_name = next_name;
		}
		&object_name.name
	}

	//==============================================================================
	/// 안쪽을 읽어 두었는지. (streaming 을 적은 물체가 가까워 읽혔으면 true, 적지 않은 물체는 늘 true)
	///
	/// # 돌려줌
	/// 안의 물체를 찾고 그릴 수 있으면 true.
	//==============================================================================
	pub fn is_streamed_in(&self) -> bool {
		self.read_record(|record| record.root_id.is_some() || read_given(&record.data, "streaming").is_none() || !record.prefab_key.is_empty()).unwrap_or(false)
	}

	//==============================================================================
	/// 태그 반환. (게임이 물체를 고르는 표시, 씬 파일의 tag, Scene3D::find_objects_by_tag 로 찾는다)
	///
	/// # 돌려줌
	/// 태그. (적지 않았거나 뺀 물체면 빈 글)
	//==============================================================================
	pub fn get_tag(&self) -> String {
		self.read_record(|record| String::from(read_text(&record.data, "tag").unwrap_or(""))).unwrap_or_default()
	}

	//==============================================================================
	/// 사용자 데이터 반환. (게임이 읽는 자유로운 값, 씬 파일의 userData, 엔진은 읽지 않는다)
	///
	/// # 돌려줌
	/// 이름마다의 값의 객체. (사본, 적지 않았거나 뺀 물체면 빈 객체, 고치려면 set_settings 의 userData)
	///
	/// # 예제
	/// 문이 이끄는 곳을 읽기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn read_door(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	let door = scene.add_object(gl, json!({ "name": "door", "tag": "portal", "userData": { "target": "cave", "level": 3 } }))?;
	/// 	assert_eq!(door.get_tag(), "portal");
	/// 	assert_eq!(door.get_user_data()["target"], "cave");
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_user_data(&self) -> Value {
		self.read_record(|record| read_given(&record.data, "userData").cloned()).flatten().unwrap_or_else(|| Value::Object(Map::new()))
	}

	//==============================================================================
	/// 모형을 끼우는 빈 자리인지 반환. (씬 파일의 isSlot)
	///
	/// # 돌려줌
	/// 빈 자리로 적었으면 true. (모형을 끼운 뒤에도 true)
	//==============================================================================
	pub fn is_slot(&self) -> bool {
		self.read_record(|record| read_boolean(&record.data, "isSlot") == Some(true)).unwrap_or(false)
	}

	//==============================================================================
	/// 물체의 상태에서 값 읽기. (뺀 물체면 None)
	//==============================================================================
	fn read_record<R>(&self, read: impl FnOnce(&SceneRecord) -> R) -> Option<R> {
		self.state.borrow().find_record(self.record_id).map(read)
	}

	//==============================================================================
	/// 값 반환. (씬 파일의 칸 이름 그대로, 사본)
	///
	/// # 돌려줌
	/// 적은 칸의 객체. (적지 않은 칸은 없다, 돌아가는 클립의 시각은 지금 값, 뺀 물체면 빈 객체)
	//==============================================================================
	pub fn get_settings(&self) -> Value {
		let mut state = self.state.borrow_mut();
		match state.find_record_mut(self.record_id) {
			Some(record) => {
				record.write_animation_time();
				record.data.clone()
			}
			None => {
				Value::Object(Map::new())
			}
		}
	}

	//==============================================================================
	/// 값 고치기. (씬 파일의 칸 이름으로 준 칸만 고친다, null 은 그 칸을 지워 처음 값으로)
	/// - 자리와 보임, 애니메이션은 다음 그리기에 바로 걸린다. 모형, 도형, 재질은 읽은 뒤에 걸린다.
	/// - 이름은 바꾸지 못한다. (부모와 카메라가 이름으로 가리킨다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `values`: 고칠 칸의 객체. (parent, position, rotation, scale, isVisible, isSlot, tag, userData, prefab, terrain, foliage, model, isMtoonFollowed, mesh, fit, material, drawableMaterials, animation, morphWeights, lightmapName, lightmapNames, drawOptions)
	///
	/// # 돌려줌
	/// 고침의 손잡이. (꼴이 틀렸거나 그 자리에서 읽지 못하면 Err)
	///
	/// # 예제
	/// 상자를 돌려 놓고 그림자를 끄기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Quaternion, Scene3D, Scene3DOptions};
	///
	/// fn turn_box(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	let box_object = scene.add_object(gl, json!({ "name": "box", "mesh": { "type": "box" } }))?;
	/// 	let rotation = Quaternion::create_from_euler(0.0, std::f64::consts::FRAC_PI_4, 0.0);
	/// 	box_object.set_settings(gl, json!({ "position": [0, 0.5, 0], "rotation": [rotation.x, rotation.y, rotation.z, rotation.w], "drawOptions": { "castsShadow": false } }))?;
	/// 	assert_eq!(box_object.get_world_matrix().get_elements()[13], 0.5);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_settings(&self, gl: &GlContext, values: Value) -> Result<SceneTask3D, String> {
		self.change(gl, &values, None)
	}

	//==============================================================================
	/// 값 고치기의 몸통.
	///
	/// # 인자
	/// - `values`: 고칠 칸.
	/// - `file`: 받은 파일. (경로, 바이트, 경로는 같아도 파일이 바뀐 것으로 본다)
	//==============================================================================
	fn change(&self, gl: &GlContext, values: &Value, file: Option<(&str, &[u8])>) -> Result<SceneTask3D, String> {
		let Some(changes) = values.as_object() else {
			return Err(String::from("Scene3D: 물체의 값은 객체여야 한다."));
		};
		edit_scene(&self.state, gl, |state, renderer| {
			if state.find_record(self.record_id).is_none() {
				return Err(format!("Scene3D: 뺀 물체는 고치지 못한다. (\"{}\")", self.get_name()));
			}
			state.change_objects(gl, renderer, vec![(self.record_id, changes)], file)
		})
	}

	//==============================================================================
	/// 모형 바꿔 끼우기. (뷰어의 빈 자리, 도형이 있던 물체면 도형 대신 모형이 된다)
	/// - 앞 모형의 애니메이션과 모프 값은 지운다. (다른 모형의 이름이라 뜻이 없다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `file`: 모형 파일의 경로. (.glb, .vrm 같은 GLB 나 이진 .fbx, 확장자가 아니라 파일의 첫머리로 가른다, 씬 파일에서 본 자리, None 이면 비운다)
	/// - `bytes`: 이미 받은 파일. (주면 그 경로를 읽지 않고 이것을 쓴다, 끌어다 놓은 파일, 같은 경로로 다시 주면 새 파일로 갈아 끼운다)
	///
	/// # 돌려줌
	/// 고침의 손잡이. (그 자리에서 읽지 못하면 앞의 모형을 두고 Err)
	//==============================================================================
	pub fn set_model(&self, gl: &GlContext, file: Option<&str>, bytes: Option<&[u8]>) -> Result<SceneTask3D, String> {
		let values = serde_json::json!({ "prefab": null, "terrain": null, "foliage": null, "model": file, "mesh": null, "animation": null, "morphWeights": null, "streaming": null, "lightmapNames": null });
		self.change(gl, &values, file.zip(bytes))
	}

	//==============================================================================
	/// 모형 반환.
	///
	/// # 돌려줌
	/// 이 물체의 모형. (기본 도형이거나 비었거나 아직 읽는 중이면 None, 씬의 것이라 지우지 않는다, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_model(&self) -> Option<Ref<'_, SkinnedModel>> {
		Ref::filter_map(self.state.borrow(), |state| state.find_record(self.record_id).and_then(|record| record.source.model.as_ref())).ok()
	}

	//==============================================================================
	/// 모형 파일에서 다 읽지 못한 것 반환. (FBX 가 가리키는 텍스처 파일이 없거나 풀 수 없는 꼴인 것, 메시가 없는 것, 왼손 좌표, 사이 셰이프, 읽지 않는 디포머와 노드의 칸, 되는 만큼만 그린다)
	///
	/// # 돌려줌
	/// 다 읽지 못한 것마다 하나. (모두 읽었거나 모형이 없으면 빈 목록, 콘솔에도 모형을 읽을 때 한 번 알린다)
	///
	/// # 예제
	/// 모형을 끼운 뒤 없는 텍스처를 알리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Scene3D};
	///
	/// fn show_model(gl: &GlContext, scene: &Scene3D, fbx_bytes: &[u8]) -> Result<(), String> {
	/// 	let object = scene.find_slot().ok_or("no slot")?;
	/// 	object.set_model(gl, Some("mannequin.fbx"), Some(fbx_bytes))?;
	/// 	for warning in object.get_model_warning_list() {
	/// 		println!("{}: {}", warning.code, warning.name_list.join(", "));
	/// 	}
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_model_warning_list(&self) -> Vec<SceneModelWarning3D> {
		let state = self.state.borrow();
		let model_key = state.find_record(self.record_id).and_then(|record| record.source.model_key.as_ref());
		model_key.and_then(|model_key| state.model_table.get(model_key)).map_or(Vec::new(), |model_entry| model_entry.warning_list.clone())
	}

	//==============================================================================
	/// 클립 이름 목록 반환.
	///
	/// # 돌려줌
	/// 모형 파일에 든 애니메이션 클립의 이름. (모형이 없으면 빈 목록)
	//==============================================================================
	pub fn get_animation_name_list(&self) -> Vec<String> {
		self.get_model().map_or(Vec::new(), |model| model.get_animation_name_list())
	}

	//==============================================================================
	/// 클립의 시각 반환.
	///
	/// # 돌려줌
	/// 초. (클립을 고르지 않았으면 0)
	//==============================================================================
	pub fn get_animation_time(&self) -> f64 {
		self.read_record(|record| record.time).unwrap_or(0.0)
	}

	//==============================================================================
	/// 월드 행렬 반환. (부모까지 곱한 물체의 자리, 모형을 맞춘 fit 의 배율은 들지 않는다)
	///
	/// # 돌려줌
	/// 월드 행렬. (사본)
	//==============================================================================
	pub fn get_world_matrix(&self) -> Matrix4 {
		self.state.borrow_mut().refresh_layout();
		self.read_record(|record| record.world_matrix).unwrap_or_else(Matrix4::create_identity)
	}

	//==============================================================================
	/// 모형 좌표의 경계 상자 반환. (기본 자세, fit 과 물체의 배율을 걸기 전의 크기)
	///
	/// # 돌려줌
	/// 상자. (비었거나 아직 읽는 중이면 None)
	//==============================================================================
	pub fn get_model_bounds(&self) -> Option<SceneBounds3D> {
		self.read_record(|record| record.source.rest_bounds).flatten()
	}

	//==============================================================================
	/// 이 물체가 놓은 프리팹 안의 물체 반환. (프리팹 안의 프리팹까지 모두)
	/// - 이름은 "놓은 물체/안의 물체" 꼴이라 Scene3D::find_object 로도 찾는다. 읽기만 한다. (고치려면 원본 파일을 고치고 Scene3D::reload_prefab)
	///
	/// # 돌려줌
	/// 안의 물체. (그리는 차례, 프리팹이 아니거나 아직 읽는 중이면 빈 목록)
	///
	/// # 예제
	/// 나무 하나를 두 자리에 놓기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn plant_trees(gl: &GlContext) -> Result<(), String> {
	/// 	let tree_text = json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "trunk", "mesh": { "type": "cylinder" } }, { "name": "leaf", "parent": "trunk", "tag": "leaf", "mesh": { "type": "sphere" }, "position": [0, 1, 0] }] }).to_string();
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.set_file_bytes("tree.scene3d.json", Some(tree_text.into_bytes()));
	/// 	let tree_list = scene.add_object_list(gl, vec![json!({ "name": "tree 1", "prefab": "tree.scene3d.json" }), json!({ "name": "tree 2", "prefab": "tree.scene3d.json", "position": [3, 0, 0] })])?;
	/// 	assert_eq!(tree_list[1].get_prefab_object_list()[1].get_name(), "tree 2/leaf");
	/// 	assert_eq!(scene.find_objects_by_tag("leaf").len(), 2);
	/// 	assert_eq!(scene.find_object("tree 1/leaf").and_then(|leaf| leaf.get_prefab_root()).ok_or("no root")?.get_name(), "tree 1");
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_prefab_object_list(&self) -> Vec<SceneObject3D> {
		let state = self.state.borrow();
		let Some(record_index) = state.record_id_table.get(&self.record_id).copied() else {
			return Vec::new();
		};
		state.record_list[record_index + 1..=record_index + state.record_list[record_index].part_count].iter().map(|part| self.create_neighbor(part)).collect()
	}

	//==============================================================================
	/// 그리는 지형 반환. (물체의 terrain, 광선으로 맞히기와 조각의 단계 같은 것을 볼 때)
	///
	/// # 돌려줌
	/// 지형. (지형이 아니거나 아직 읽는 중이면 None, 씬의 것이라 지우지 않는다, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_terrain(&self) -> Option<Ref<'_, Terrain3D>> {
		self.state.borrow_mut().refresh_layout();
		Ref::filter_map(self.state.borrow(), |state| state.find_record(self.record_id).and_then(|record| record.source.terrain.as_ref()).and_then(SceneTerrain::get_terrain)).ok()
	}

	//==============================================================================
	/// 지형 자료 반환. (높이와 레이어 무게, 같은 파일을 쓰는 물체는 하나를 나눠 쓴다)
	/// - 고친 뒤에는 바뀐 네모를 update_terrain_heights_in 이나 update_terrain_weights_in 이나 update_terrain_holes_in 에 준다. 고친 것은 씬의 글이 아니라 write_bytes 로 낸 지형 파일에 담긴다.
	///
	/// # 돌려줌
	/// 지형 자료. (지형이 아니거나 아직 읽는 중이면 None, 고치려고 빌린 것은 씬의 함수를 부르기 전에 놓는다)
	//==============================================================================
	pub fn get_terrain_data(&self) -> Option<Rc<RefCell<TerrainData>>> {
		self.read_record(|record| record.source.terrain.as_ref().map(|terrain| Rc::clone(terrain.get_data()))).flatten()
	}

	//==============================================================================
	/// 월드 자리의 땅 높이 읽기. (캐릭터의 발, 물건 놓기)
	///
	/// # 인자
	/// - `x`: 월드 x.
	/// - `z`: 월드 z.
	///
	/// # 돌려줌
	/// 월드 y. (지형 밖이면 가장 가까운 가장자리, 지형이 아니거나 아직 읽는 중이면 None)
	///
	/// # 예제
	/// 지형을 놓고 땅의 높이에 공 세우기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions, TerrainBrush, TerrainData, TerrainDataOptions};
	///
	/// fn place_ball(gl: &GlContext) -> Result<(), String> {
	/// 	let mut data_options = TerrainDataOptions::default();
	/// 	data_options.resolution = 65;
	/// 	data_options.width = 64.0;
	/// 	data_options.depth = 64.0;
	/// 	let mut terrain_data = TerrainData::create(&data_options).ok_or("wrong size")?;
	/// 	let mut brush = TerrainBrush::new(32.0, 32.0, 20.0);
	/// 	brush.strength = 6.0;
	/// 	terrain_data.raise_heights(&brush);
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.set_file_bytes("ground.terrain", Some(terrain_data.write_bytes()));
	/// 	let ground = scene.add_object(gl, json!({ "name": "ground", "position": [-32, 0, -32], "terrain": { "file": "ground.terrain", "layers": [{ "color": [0.2, 0.4, 0.1] }] } }))?;
	/// 	let height = ground.read_terrain_height(0.0, 0.0).ok_or("no terrain")?;
	/// 	assert_eq!(height, 6.0);
	/// 	scene.add_object(gl, json!({ "name": "ball", "mesh": { "type": "sphere" }, "position": [0, height + 0.5, 0] }))?;
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn read_terrain_height(&self, x: f64, z: f64) -> Option<f64> {
		let terrain_data = self.get_terrain_data()?;
		let terrain = self.get_terrain()?;
		let height = terrain.read_world_height(&terrain_data.borrow(), x, z);
		Some(height)
	}

	//==============================================================================
	/// 고친 지형 높이를 모두 올리기. (같은 지형 자료를 쓰는 물체 모두, 물체와 장면의 경계 상자도 다시 잰다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	//==============================================================================
	pub fn update_terrain_heights(&self, gl: &GlContext) {
		// 높이는 짓는 자원이 없어 실패하지 않는다.
		let _ = self.state.borrow_mut().update_object_terrain(gl, self.record_id, None, SceneTerrainChange::Heights);
	}

	//==============================================================================
	/// 고친 지형 높이의 네모 올리기. (같은 지형 자료를 쓰는 물체 모두, 물체와 장면의 경계 상자도 다시 잰다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `region`: 바뀐 네모. (TerrainData 의 편집 함수가 돌려준 것)
	///
	/// # 예제
	/// 폭발로 땅 파기
	/// ```rust,no_run
	/// use vanilla::{GlContext, SceneObject3D, TerrainBrush};
	///
	/// fn dig_hole(gl: &GlContext, ground: &SceneObject3D) {
	/// 	let Some(terrain_data) = ground.get_terrain_data() else {
	/// 		return;
	/// 	};
	/// 	let mut brush = TerrainBrush::new(20.0, 20.0, 4.0);
	/// 	brush.strength = -1.5;
	/// 	let region = terrain_data.borrow_mut().raise_heights(&brush);
	/// 	if let Some(region) = region {
	/// 		ground.update_terrain_heights_in(gl, region);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn update_terrain_heights_in(&self, gl: &GlContext, region: TerrainRegion) {
		let _ = self.state.borrow_mut().update_object_terrain(gl, self.record_id, Some(region), SceneTerrainChange::Heights);
	}

	//==============================================================================
	/// 고친 지형 레이어 무게를 모두 올리기. (같은 지형 자료를 쓰는 물체 모두, 레이어 수를 바꾼 뒤에도 이것을 부른다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 텍스처를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn update_terrain_weights(&self, gl: &GlContext) -> Result<(), String> {
		self.state.borrow_mut().update_object_terrain(gl, self.record_id, None, SceneTerrainChange::Weights)
	}

	//==============================================================================
	/// 고친 지형 레이어 무게의 네모 올리기. (같은 지형 자료를 쓰는 물체 모두)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `region`: 무게 그림의 바뀐 네모. (TerrainData::paint_layer 가 돌려준 것)
	///
	/// # 돌려줌
	/// 텍스처를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn update_terrain_weights_in(&self, gl: &GlContext, region: TerrainRegion) -> Result<(), String> {
		self.state.borrow_mut().update_object_terrain(gl, self.record_id, Some(region), SceneTerrainChange::Weights)
	}

	//==============================================================================
	/// 고친 지형 구멍을 모두 올리기. (같은 지형 자료를 쓰는 물체 모두, 충돌과 길 찾기는 ScenePhysics3D 와 SceneNavigation3D 가 다음에 맞출 때 따라온다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 버퍼를 짓지 못하면 Err(까닭).
	//==============================================================================
	pub fn update_terrain_holes(&self, gl: &GlContext) -> Result<(), String> {
		self.state.borrow_mut().update_object_terrain(gl, self.record_id, None, SceneTerrainChange::Holes)
	}

	//==============================================================================
	/// 고친 지형 구멍의 네모 올리기. (같은 지형 자료를 쓰는 물체 모두)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `region`: 바뀐 칸의 네모. (TerrainData 의 paint_holes, set_hole, write_holes 가 돌려준 것)
	///
	/// # 돌려줌
	/// 버퍼를 짓지 못하면 Err(까닭).
	///
	/// # 예제
	/// 땅에 동굴의 입구 뚫기
	/// ```rust,no_run
	/// use vanilla::{GlContext, SceneObject3D, TerrainBrush};
	///
	/// fn open_cave(gl: &GlContext, ground: &SceneObject3D) -> Result<(), String> {
	/// 	let terrain_data = ground.get_terrain_data().ok_or("not a terrain")?;
	/// 	let region = terrain_data.borrow_mut().paint_holes(&TerrainBrush::new(20.0, 20.0, 2.0), true);
	/// 	if let Some(region) = region {
	/// 		ground.update_terrain_holes_in(gl, region)?;
	/// 	}
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_terrain_holes_in(&self, gl: &GlContext, region: TerrainRegion) -> Result<(), String> {
		self.state.borrow_mut().update_object_terrain(gl, self.record_id, Some(region), SceneTerrainChange::Holes)
	}

	//==============================================================================
	/// 지형 자료를 통째로 바꿔 끼우기. (TerrainData::create_resized 로 크기와 해상도를 바꾼 것이나 게임이 그 자리에서 지은 땅, 같은 지형 자료를 쓰는 물체 모두)
	/// - 물체의 자리와 레이어와 재질은 그대로다. 충돌과 길 찾기는 ScenePhysics3D 와 SceneNavigation3D 가 다음에 맞출 때 따라오고, 심은 것은 snap_foliage 로 새 땅에 다시 붙인다.
	/// - get_terrain_data 로 받아 둔 것도 새 자료를 본다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `terrain_data`: 새 지형 자료. (레이어 수가 지금 자료와 같아야 한다)
	///
	/// # 돌려줌
	/// 지형이 아니거나 아직 읽는 중이거나 레이어 수가 다르거나 버퍼를 짓지 못하면 Err(까닭). (그때는 앞의 땅 그대로다)
	///
	/// # 예제
	/// 땅을 두 배로 넓히기
	/// ```rust,no_run
	/// use vanilla::{GlContext, SceneObject3D, TerrainResizeOptions};
	///
	/// fn widen(gl: &GlContext, ground: &SceneObject3D) -> Result<(), String> {
	/// 	let terrain_data = ground.get_terrain_data().ok_or("not a terrain")?;
	/// 	let mut options = TerrainResizeOptions::default();
	/// 	options.resolution = Some(257);
	/// 	options.width = Some(256.0);
	/// 	options.depth = Some(256.0);
	/// 	options.is_stretched = false;
	/// 	let wide_data = terrain_data.borrow().create_resized(&options).ok_or("wrong size")?;
	/// 	ground.set_terrain_data(gl, wide_data)
	/// }
	/// ```
	//==============================================================================
	pub fn set_terrain_data(&self, gl: &GlContext, terrain_data: TerrainData) -> Result<(), String> {
		self.state.borrow_mut().replace_terrain_data(gl, self.record_id, terrain_data)
	}

	//==============================================================================
	/// 그리는 뿌리기 반환. (물체의 foliage, 광선으로 하나 집기와 그린 수 같은 것을 볼 때)
	///
	/// # 돌려줌
	/// 뿌리기. (뿌리기가 아니거나 아직 읽는 중이면 None, 씬의 것이고 고친 값은 문서에 담기지 않는다)
	//==============================================================================
	pub fn get_foliage(&self) -> Option<Ref<'_, Foliage3D>> {
		self.state.borrow_mut().refresh_layout();
		Ref::filter_map(self.state.borrow(), |state| state.find_record(self.record_id).and_then(|record| record.source.foliage.as_ref()).map(SceneFoliage::get_foliage)).ok()
	}

	//==============================================================================
	/// 뿌리기 자료 반환. (심은 것과 종류의 심는 값, 같은 파일을 쓰는 물체는 하나를 나눠 쓴다, 자리는 물체의 자리에서 잰다)
	/// - 고친 뒤에는 update_foliage 를 부른다. 고친 것은 씬의 글이 아니라 write_bytes 로 낸 뿌리기 파일에 담긴다.
	///
	/// # 돌려줌
	/// 뿌리기 자료. (뿌리기가 아니거나 아직 읽는 중이면 None)
	//==============================================================================
	pub fn get_foliage_data(&self) -> Option<Rc<RefCell<FoliageData>>> {
		self.read_record(|record| record.source.foliage.as_ref().map(|foliage| Rc::clone(foliage.get_data()))).flatten()
	}

	//==============================================================================
	/// 고친 뿌리기 자료 알리기. (같은 자료를 쓰는 물체 모두, 물체와 장면의 경계 상자도 다시 잰다)
	///
	/// # 예제
	/// 게임 중에 풀을 심고 지나간 자리는 지우기
	/// ```rust
	/// use serde_json::json;
	/// use vanilla::{FoliageBrush, FoliageData, FoliageLevel, FoliageType, GlContext, Scene3D, Scene3DOptions};
	///
	/// fn plant_field(gl: &GlContext) -> Result<(), String> {
	/// 	let mut grass = FoliageType::new("Grass");
	/// 	grass.levels.push(FoliageLevel::new("", 40.0));
	/// 	grass.density = 4.0;
	/// 	let mut foliage_data = FoliageData::create(32.0).ok_or("wrong size")?;
	/// 	foliage_data.add_type(&grass);
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.set_file_bytes("field.foliage", Some(foliage_data.write_bytes()));
	/// 	scene.add_object(gl, json!({ "name": "ground", "mesh": { "type": "plane", "width": 20, "depth": 20 } }))?;
	/// 	let field = scene.add_object(gl, json!({ "name": "field", "foliage": { "file": "field.foliage", "surface": "ground", "types": [{ "levels": [{ "mesh": { "type": "grassTuft" } }] }] } }))?;
	/// 	let surface = field.create_foliage_surface(gl).ok_or("no ground")?;
	/// 	let field_data = field.get_foliage_data().ok_or("no foliage")?;
	/// 	field_data.borrow_mut().scatter(0, &FoliageBrush::new(0.0, 0.0, 6.0), &*surface);
	/// 	field_data.borrow_mut().erase(&FoliageBrush::new(0.0, 0.0, 1.0), None);
	/// 	field.update_foliage();
	/// 	assert!(field.get_bounds().is_some());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_foliage(&self) {
		self.state.borrow_mut().update_object_foliage(self.record_id);
	}

	//==============================================================================
	/// 뿌리기를 심을 면 짓기. (foliage 의 surface 가 가리키는 지형이나 물체, FoliageData 의 scatter 와 place_instance 와 snap_to_surface 에 준다)
	/// - 뿌리기의 좌표로 읽는다. 지형은 지금 높이를 그때그때 읽고, 모형과 도형은 지금 놓인 모습을 담아 둔다. (옮겼으면 다시 짓는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 면. (surface 를 적지 않았거나 그 물체가 없거나 아직 읽는 중이면 None)
	//==============================================================================
	pub fn create_foliage_surface(&self, gl: &GlContext) -> Option<Box<dyn FoliageSurface>> {
		self.state.borrow_mut().create_object_foliage_surface(gl, self.record_id)
	}

	//==============================================================================
	/// 심은 것 모두를 땅에 다시 붙이기. (땅이 된 물체를 옮긴 뒤, update_foliage 까지 한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 바뀐 것. (FoliageData::snap_to_surface 의 결과, revert_change 로 되돌린다, 없으면 None)
	//==============================================================================
	pub fn snap_foliage(&self, gl: &GlContext) -> Option<FoliageChange> {
		self.state.borrow_mut().snap_object_foliage(gl, self.record_id, None)
	}

	//==============================================================================
	/// 바뀐 네모 위에 심은 것만 땅에 다시 붙이기. (지형을 깎은 뒤, update_foliage 까지 한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `region`: 바뀐 지형 높이의 네모. (TerrainData 의 편집 함수가 돌려준 것)
	///
	/// # 돌려줌
	/// 바뀐 것. (snap_foliage 와 같다)
	///
	/// # 예제
	/// 언덕을 올리면 그 위의 풀이 따라 오르기
	/// ```rust
	/// use vanilla::{GlContext, SceneObject3D, TerrainBrush};
	///
	/// fn raise_hill(gl: &GlContext, ground: &SceneObject3D, field: &SceneObject3D) {
	/// 	let Some(terrain_data) = ground.get_terrain_data() else {
	/// 		return;
	/// 	};
	/// 	let region = terrain_data.borrow_mut().raise_heights(&TerrainBrush::new(20.0, 20.0, 4.0));
	/// 	if let Some(region) = region {
	/// 		ground.update_terrain_heights_in(gl, region);
	/// 		field.snap_foliage_in(gl, region);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn snap_foliage_in(&self, gl: &GlContext, region: TerrainRegion) -> Option<FoliageChange> {
		self.state.borrow_mut().snap_object_foliage(gl, self.record_id, Some(region))
	}

	//==============================================================================
	/// 다른 물체의 아래와 속에 든 심은 것 찾기. (풀밭에 집이나 길을 놓은 뒤, FoliageData::remove_instances 로 지우고 update_foliage 를 부른다)
	/// - 도형과 모형의 지금 놓인 모습으로 본다. (프리팹이면 안의 것까지, 딸린 물체는 따로 부른다) 지형과 뿌리기에는 든 것이 없다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `object`: 볼 물체. (같은 씬의 것)
	/// - `cover`: 볼 높이와 깊이와 넓힐 폭. (FoliageData::find_instances_under_triangles)
	/// - `type_indexes`: 볼 종류들. (None 이면 모두)
	///
	/// # 돌려줌
	/// 번호들. (작은 것부터)
	///
	/// # 예제
	/// 풀밭에 놓은 집 자리의 풀 비우기
	/// ```rust
	/// use vanilla::{FoliageCover, GlContext, SceneObject3D};
	///
	/// fn clear_ground(gl: &GlContext, field: &SceneObject3D, house: &SceneObject3D) {
	/// 	let mut cover = FoliageCover::default();
	/// 	cover.margin = 0.3;
	/// 	let ids = field.find_foliage_under(gl, house, &cover, None);
	/// 	if let Some(foliage_data) = field.get_foliage_data() {
	/// 		foliage_data.borrow_mut().remove_instances(&ids);
	/// 		field.update_foliage();
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn find_foliage_under(&self, gl: &GlContext, object: &SceneObject3D, cover: &FoliageCover, type_indexes: Option<&[usize]>) -> Vec<u32> {
		self.state.borrow_mut().find_object_foliage_under(gl, self.record_id, object.record_id, cover, type_indexes)
	}

	//==============================================================================
	/// 이 물체를 품은 프리팹의 자리 반환. (씬 문서에 적힌 물체, 화면에서 고른 것이 프리팹의 안쪽인지 볼 때)
	///
	/// # 돌려줌
	/// 프리팹을 놓은 물체. (프리팹 안의 물체가 아니면 None)
	//==============================================================================
	pub fn get_prefab_root(&self) -> Option<SceneObject3D> {
		let state = self.state.borrow();
		state.find_record(self.record_id).and_then(|record| record.root_id).and_then(|root_id| state.find_record(root_id)).map(|root| self.create_neighbor(root))
	}

	//==============================================================================
	/// 같은 씬의 다른 물체의 손잡이 짓기.
	//==============================================================================
	fn create_neighbor(&self, record: &SceneRecord) -> SceneObject3D {
		SceneObject3D { state: self.state.clone(), record_id: record.id, name: record.object_name.clone() }
	}

	//==============================================================================
	/// 월드의 경계 상자 반환. (기본 자세의 모형이나 도형, 클립으로 움직여도 그대로다, 프리팹을 놓은 물체면 안의 것 모두)
	///
	/// # 돌려줌
	/// 상자. (비었거나 아직 읽는 중이면 None)
	//==============================================================================
	pub fn get_bounds(&self) -> Option<SceneBounds3D> {
		self.state.borrow_mut().refresh_layout();
		self.read_record(|record| record.world_bounds).flatten()
	}
}

impl std::fmt::Debug for SceneObject3D {
	//==============================================================================
	/// 디버그 출력. (이름)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("SceneObject3D").field("name", &self.get_name()).finish()
	}
}

//==============================================================================
/// 이미 끝난 고침의 결과. (파일을 읽지 않는 고침)
//==============================================================================
fn create_finished_result() -> SceneTaskResult {
	Rc::new(RefCell::new(Some(Ok(()))))
}

//==============================================================================
/// 씬 고치기. (속과 렌더러를 빌려 부르고, 결과를 손잡이로 감싼다)
//==============================================================================
fn edit_scene(state: &Rc<RefCell<SceneState>>, gl: &GlContext, edit: impl FnOnce(&mut SceneState, &mut ToonRenderer) -> Result<SceneTaskResult, String>) -> Result<SceneTask3D, String> {
	let renderer = state.borrow().renderer.clone();
	let mut renderer = renderer.borrow_mut();
	let mut state_value = state.borrow_mut();
	if state_value.is_destroyed {
		return Err(String::from("Scene3D: 지운 씬은 고치지 못한다."));
	}
	state_value.refresh_context(gl, &mut renderer);
	let result = edit(&mut state_value, &mut renderer)?;
	Ok(SceneTask3D { state: Rc::downgrade(state), result })
}

//==============================================================================
/// 3D 씬. (머리말 참고, clone 은 같은 씬을 가리킨다)
///
/// # 예제
/// 코드로 씬을 지어 글로 저장하고 다시 읽기
/// ```rust,no_run
/// use serde_json::json;
/// use vanilla::{GlContext, Scene3D, Scene3DOptions, SceneSection3D};
///
/// fn create_ball(gl: &GlContext) -> Result<(), String> {
/// 	let scene = Scene3D::new(gl, Scene3DOptions { name: String::from("One Ball"), ..Scene3DOptions::default() })?;
/// 	scene.set_camera_settings("main", json!({ "eyePosition": [0, 1.5, 4], "targetPosition": [0, 0.5, 0], "fieldOfView": 0.7 }))?;
/// 	scene.set_settings(gl, SceneSection3D::Shadow, json!({ "resolution": 1024, "strength": 0.8 }))?;
/// 	scene.set_material_settings(gl, "ball", json!({ "type": "toon", "tintColor": [0.95, 0.6, 0.4, 1] }))?;
/// 	scene.add_object(gl, json!({ "name": "ground", "mesh": { "type": "plane", "width": 6, "depth": 6 }, "drawOptions": { "castsShadow": false } }))?;
/// 	scene.add_object(gl, json!({ "name": "ball", "mesh": { "type": "sphere", "radius": 0.5 }, "position": [0, 0.5, 0], "material": "ball" }))?;
/// 	scene.draw(gl, None, Some([0, 0, 640, 360]));
/// 	let json_text = scene.to_json_text();
/// 	let copy = Scene3D::create_from_files(gl, &json_text, |path| Err(format!("no file is needed: {}", path)))?;
/// 	assert_eq!(copy.to_json_text(), json_text);
/// 	copy.destroy(gl);
/// 	scene.destroy(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct Scene3D {
	state: Rc<RefCell<SceneState>>,
}

impl Scene3D {
	//==============================================================================
	/// 생성. (빈 씬, 파일에서 읽으려면 load_from_url 이나 create_from_files)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	/// - `options`: 이름, 색 공간, 파일 읽는 함수.
	///
	/// # 돌려줌
	/// 빈 씬. (렌더러를 짓지 못하면 Err)
	//==============================================================================
	pub fn new(gl: &GlContext, options: Scene3DOptions) -> Result<Scene3D, String> {
		let color_space = options.color_space.unwrap_or_else(read_engine_color_space);
		let mut data = Map::new();
		data.insert(String::from("kind"), Value::from(SCENE3D_KIND));
		data.insert(String::from("version"), Value::from(SCENE3D_VERSION));
		data.insert(String::from("name"), Value::from(options.name));
		data.insert(String::from("colorSpace"), Value::from(if color_space == ColorSpace::Linear { "linear" } else { "gamma" }));
		let file_source = options.read_file.map_or(SceneFileSource::None, SceneFileSource::Read);
		Ok(Scene3D { state: Rc::new(RefCell::new(SceneState::new(gl, color_space, data, file_source)?)) })
	}

	//==============================================================================
	/// 애셋 경로나 주소에서 받기 부탁. (정적, 모형과 텍스처는 씬 파일의 자리에서 푼다, 다 받으면 손잡이의 create_scene 이 짓는다)
	/// - 데스크탑은 애셋 폴더 후보에서 그 자리에서 읽고, 웹은 asset_base_url 에서 fetch 한다. 지은 뒤의 고침(set_model 에 경로만 준 것 같은)도 같은 길로 받는다.
	///
	/// # 인자
	/// - `engine`: 바이트를 부탁할 엔진.
	/// - `url`: .scene3d.json 의 애셋 경로나 주소.
	///
	/// # 돌려줌
	/// 받기 손잡이.
	//==============================================================================
	pub fn load_from_url(engine: &Engine, url: &str) -> Scene3DLoadHandle {
		let text_handle = engine.request_asset_bytes(url);
		let scene_url = String::from(url);
		let request = move |path: &str| {
			let file_url = read_scene_file_url(&scene_url, path, cfg!(target_arch = "wasm32"));
			match get_global_engine() {
				Ok(engine) => {
					engine.request_asset_bytes(&file_url)
				}
				Err(_) => {
					let load_handle = AssetLoadHandle::create_pending(&file_url);
					load_handle.finish(Err(format!("엔진이 없어 받지 못한다: {}", file_url)));
					load_handle
				}
			}
		};
		Scene3DLoadHandle { load: Rc::new(RefCell::new(SceneLoad { text_handle, document: None, request: Rc::new(RefCell::new(request)), table: HashMap::new(), fbx_texture_table: HashMap::new(), prefab_table: HashMap::new() })) }
	}

	//==============================================================================
	/// 애셋 경로나 주소에서 읽기. (정적, 원본 await Scene3D.loadFromUrl(gl, url), 엔진 작업 안에서 await 한다)
	/// - 다 받으면 작업을 폴링하는 엔진의 GL 로 짓는다.
	///
	/// # 인자
	/// - `engine`: 바이트를 부탁할 엔진.
	/// - `url`: .scene3d.json 의 애셋 경로나 주소.
	///
	/// # 돌려줌
	/// 모형과 텍스처까지 다 읽은 씬으로 끝나는 퓨처. (받지 못하거나 꼴이 틀리면 Err)
	///
	/// # 예제
	/// 엔진 작업에서 받아 나눠 든 자리에 넣기
	/// ```rust,no_run
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, Scene3D};
	///
	/// fn start_load(engine: &Engine, scene_slot: Rc<RefCell<Option<Scene3D>>>) {
	/// 	let scene_future = Scene3D::load_from_url_async(engine, "scene3d/camp.scene3d.json");
	/// 	engine.spawn_task(move |_engine_context| async move {
	/// 		match scene_future.await {
	/// 			Ok(scene) => {
	/// 				*scene_slot.borrow_mut() = Some(scene);
	/// 			}
	/// 			Err(error_message) => {
	/// 				eprintln!("{}", error_message);
	/// 			}
	/// 		}
	/// 	});
	/// }
	/// ```
	//==============================================================================
	pub fn load_from_url_async(engine: &Engine, url: &str) -> impl Future<Output = Result<Scene3D, String>> + 'static {
		let load_handle = Scene3D::load_from_url(engine, url);
		std::future::poll_fn(move |context| {
			if load_handle.is_finished() {
				match task::with_polling_graphic(|graphic| load_handle.create_scene(graphic.get_tracked_gl())) {
					Some(Some(result)) => {
						return Poll::Ready(result);
					}
					Some(None) => {}
					None => {
						return Poll::Ready(Err(String::from("Scene3D: 그래픽을 붙인 엔진의 작업 안에서만 씬을 지을 수 있습니다")));
					}
				}
			}
			context.waker().wake_by_ref();
			Poll::Pending
		})
	}

	//==============================================================================
	/// 글과 파일 읽는 함수로 짓기. (정적, 묶음에 담은 파일이나 폴더의 파일)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	/// - `json_text`: .scene3d.json 의 글.
	/// - `read_file`: 씬 파일의 폴더에서 본 경로 → 바이트. ("textures/skin.png" 처럼 "." 과 ".." 을 푼 경로, 지은 뒤의 고침도 이것으로 읽는다)
	///
	/// # 돌려줌
	/// 모형과 텍스처까지 다 읽은 씬. (꼴이 틀리거나 파일을 읽지 못하면 Err)
	///
	/// # 예제
	/// 폴더에서 읽기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Scene3D};
	///
	/// fn open_scene(gl: &GlContext, folder: &str) -> Result<Scene3D, String> {
	/// 	let json_text = std::fs::read_to_string(format!("{}/room.scene3d.json", folder)).map_err(|error| error.to_string())?;
	/// 	let folder = String::from(folder);
	/// 	Scene3D::create_from_files(gl, &json_text, move |path| std::fs::read(format!("{}/{}", folder, path)).map_err(|error| format!("{} ({})", path, error)))
	/// }
	/// ```
	//==============================================================================
	pub fn create_from_files(gl: &GlContext, json_text: &str, read_file: impl FnMut(&str) -> Result<Vec<u8>, String> + 'static) -> Result<Scene3D, String> {
		Scene3D::create_from_document(gl, parse_scene_text(json_text)?, SceneFileSource::Read(Box::new(read_file)))
	}

	//==============================================================================
	/// 살핀 문서로 짓기.
	//==============================================================================
	pub(super) fn create_from_document(gl: &GlContext, data: Map<String, Value>, file_source: SceneFileSource) -> Result<Scene3D, String> {
		let color_space = read_scene_color_space(data.get("colorSpace").and_then(Value::as_str));
		if get_global_engine().is_ok() && read_engine_color_space() != color_space {
			eprintln!("Scene3D: 씬 파일의 색 공간({:?})이 엔진의 색 공간({:?})과 다릅니다. 이 씬은 씬 파일의 색 공간으로 그립니다.", color_space, read_engine_color_space());
		}
		let mut state = SceneState::new(gl, color_space, data, file_source)?;
		state.take_document_objects();
		let scene = Scene3D { state: Rc::new(RefCell::new(state)) };
		if let Err(error_message) = edit_scene(&scene.state, gl, |state, renderer| state.submit_task(gl, renderer, SceneTaskKind::Build { is_restored: false })) {
			scene.destroy(gl);
			return Err(error_message);
		}
		Ok(scene)
	}

	//==============================================================================
	/// 지우기. (렌더러와 모형과 텍스처까지 이 씬이 지은 GPU 자원을 모두 놓는다, 받던 파일은 버린다, clone 과 붙인 노드 뷰도 빈 것이 된다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		let renderer = self.state.borrow().renderer.clone();
		let mut state = self.state.borrow_mut();
		if state.is_destroyed {
			return;
		}
		state.release_resources(gl, &mut renderer.borrow_mut());
		state.is_destroyed = true;
		state.record_list.clear();
		state.refresh_record_tables();
		state.given_file_table.clear();
	}

	//==============================================================================
	/// 지금 상태를 글로 저장. (.scene3d.json, 돌아가는 클립은 지금 시각까지, 원본 toJsonText 와 바이트까지 같은 글)
	/// - 읽은 파일의 칸 차례와 모르는 칸을 그대로 지켜, 고친 곳만 달라진다. 고친 것이 없으면 몇 번을 저장해도 바이트까지 같다.
	///
	/// # 돌려줌
	/// 탭으로 들여쓴 JSON 글.
	//==============================================================================
	pub fn to_json_text(&self) -> String {
		let mut state = self.state.borrow_mut();
		for record in &mut state.record_list {
			record.write_animation_time();
		}
		write_scene_text(&state.read_document())
	}

	//==============================================================================
	/// 파일을 다 읽었는지. (받는 중이거나 컨텍스트를 잃은 동안이면 false)
	///
	/// # 돌려줌
	/// 문서대로 다 지었으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		let state = self.state.borrow();
		!state.is_destroyed && state.is_context_alive() && state.task_list.iter().all(|task| task.kind.is_streaming())
	}

	//==============================================================================
	/// 다 읽을 때까지 기다리기. (엔진 작업 안에서 await 한다, 읽지 못한 고침이 있어도 풀린다, 그 오류는 그 고침의 손잡이가 알린다)
	///
	/// # 돌려줌
	/// 지금까지 맡긴 고침이 끝나면 풀리는 퓨처.
	//==============================================================================
	pub fn wait_until_ready(&self) -> impl Future<Output = ()> + 'static {
		let state = Rc::downgrade(&self.state);
		std::future::poll_fn(move |context| {
			continue_tasks(&state, false);
			let is_finished = state.upgrade().is_none_or(|state| {
				let state = state.borrow();
				state.is_destroyed || (state.is_context_alive() && state.task_list.iter().all(|task| task.kind.is_streaming()))
			});
			if is_finished {
				return Poll::Ready(());
			}
			context.waker().wake_by_ref();
			Poll::Pending
		})
	}
	//==============================================================================
	/// 나눠 읽기의 거리를 재는 자리 정하기. (물체의 streaming, 기본은 지금 카메라의 눈)
	/// - 여럿이면 그 가운데 가까운 것으로 잰다. (화면을 나눠 하는 두 사람, 순간 이동할 곳을 미리 읽기)
	///
	/// # 인자
	/// - `position_list`: 월드 자리들. (None 이면 카메라의 눈으로 돌아간다)
	///
	/// # 예제
	/// 순간 이동할 곳을 미리 읽고 옮겨 가기
	/// ```rust,no_run
	/// use vanilla::{Engine, Scene3D, Vector3};
	///
	/// async fn prepare_teleport(engine: &Engine) -> Result<(), String> {
	/// 	let scene = Scene3D::load_from_url_async(engine, "scene3d/world.scene3d.json").await?;
	/// 	let eye_position = scene.get_camera().get_eye_position();
	/// 	scene.set_streaming_origins(Some(&[eye_position, Vector3::create(500.0, 0.0, 0.0)]));
	/// 	scene.wait_until_streamed().await;
	/// 	assert!(scene.find_object("tower").is_some_and(|tower| tower.is_streamed_in()));
	/// 	scene.set_streaming_origins(None);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_streaming_origins(&self, position_list: Option<&[Vector3]>) {
		self.state.borrow_mut().streaming_origin_list = position_list.map(|position_list| position_list.iter().map(|position| position.to_array()).collect());
	}

	//==============================================================================
	/// 나눠 읽기의 거리를 재는 자리 반환.
	///
	/// # 돌려줌
	/// 정한 자리들. (정하지 않아 카메라의 눈으로 재면 None)
	//==============================================================================
	pub fn get_streaming_origins(&self) -> Option<Vec<Vector3>> {
		self.state.borrow().streaming_origin_list.as_ref().map(|origin_list| origin_list.iter().map(|position| create_vector(*position)).collect())
	}

	//==============================================================================
	/// 나눠 읽기를 켜고 끄기. (끄면 다음 update 부터 멀리 있는 것까지 모두 읽어 둔다, 편집기와 길 찾기와 라이트맵 굽기)
	///
	/// # 인자
	/// - `is_enabled`: 거리에 따라 읽고 내려놓을지. (기본 true)
	//==============================================================================
	pub fn set_streaming_enabled(&self, is_enabled: bool) {
		self.state.borrow_mut().is_streaming_enabled = is_enabled;
	}

	//==============================================================================
	/// 나눠 읽기를 켰는지.
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_streaming_enabled(&self) -> bool {
		self.state.borrow().is_streaming_enabled
	}

	//==============================================================================
	/// 나눠 읽기가 한 프레임에 쓸 시간 정하기. (물체 사이에서 나눈다, 모형 하나를 푸는 일은 나누지 못한다)
	///
	/// # 인자
	/// - `milliseconds`: 밀리초. (기본 4)
	//==============================================================================
	pub fn set_streaming_budget(&self, milliseconds: f64) {
		self.state.borrow_mut().streaming_budget = milliseconds;
	}

	//==============================================================================
	/// 나눠 읽기가 한 프레임에 쓸 시간 반환.
	///
	/// # 돌려줌
	/// 밀리초.
	//==============================================================================
	pub fn get_streaming_budget(&self) -> f64 {
		self.state.borrow().streaming_budget
	}

	//==============================================================================
	/// 지금 자리에서 읽을 구역을 다 읽었는지. (읽지 못한 구역은 알리고 센다)
	///
	/// # 돌려줌
	/// 읽거나 내려놓을 것이 남지 않았으면 true.
	//==============================================================================
	pub fn is_streamed(&self) -> bool {
		let mut state = self.state.borrow_mut();
		!state.is_destroyed && state.is_context_alive() && state.task_list.is_empty() && state.list_streaming_changes().is_empty()
	}

	//==============================================================================
	/// 지금 자리에서 읽을 구역을 다 읽을 때까지 기다리기. (순간 이동한 뒤의 가림막, 엔진 작업 안에서 await 한다, 기다리는 동안 update 와 draw 를 부르지 않아도 된다)
	///
	/// # 돌려줌
	/// 다 읽으면 풀리는 퓨처. (읽지 못한 구역은 콘솔에 알리고 넘어간다)
	//==============================================================================
	pub fn wait_until_streamed(&self) -> impl Future<Output = ()> + 'static {
		let state = Rc::downgrade(&self.state);
		std::future::poll_fn(move |context| {
			continue_tasks(&state, true);
			let is_finished = state.upgrade().is_none_or(|state| {
				let mut state = state.borrow_mut();
				state.is_destroyed || !state.is_context_alive() || (state.task_list.is_empty() && state.list_streaming_changes().is_empty())
			});
			if is_finished {
				return Poll::Ready(());
			}
			context.waker().wake_by_ref();
			Poll::Pending
		})
	}


	//==============================================================================
	/// 이름 반환.
	///
	/// # 돌려줌
	/// 씬의 이름. (적지 않았으면 빈 글)
	//==============================================================================
	pub fn get_name(&self) -> String {
		String::from(self.state.borrow().data.get("name").and_then(Value::as_str).unwrap_or(""))
	}

	//==============================================================================
	/// 이름 설정.
	///
	/// # 인자
	/// - `name`: 씬의 이름.
	//==============================================================================
	pub fn set_name(&self, name: &str) {
		self.state.borrow_mut().data.insert(String::from("name"), Value::from(name));
	}

	//==============================================================================
	/// 색 공간 반환. (읽거나 지을 때 정하고 바뀌지 않는다)
	///
	/// # 돌려줌
	/// 색 공간.
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.state.borrow().color_space
	}

	//==============================================================================
	/// 이미 받은 파일 넣기. (그 경로를 읽을 때 읽는 함수 대신 이것을 쓴다, 끌어다 놓은 모형과 텍스처)
	/// - 이미 걸린 모형과 텍스처는 그대로 두고, 다음에 그 경로를 걸 때(SceneObject3D::set_model, set_material_settings, set_settings)부터 새 파일을 쓴다.
	///
	/// # 인자
	/// - `path`: 씬 파일의 폴더에서 본 경로.
	/// - `bytes`: 파일의 바이트. (None 이면 뺀다)
	//==============================================================================
	pub fn set_file_bytes(&self, path: &str, bytes: Option<Vec<u8>>) {
		self.state.borrow_mut().write_given_file(path, bytes.map(Rc::new));
	}

	//==============================================================================
	/// 씬 파일에서 본 경로의 파일 바이트 읽기. (set_file_bytes 로 준 것, 읽는 함수의 차례, 구운 길 찾기 메시 같은 딸린 파일)
	/// - 주소에서 읽은 씬(load_from_url)은 씬과 함께 받은 파일만 그 자리에서 준다. 그 밖의 파일은 받기를 시작하고, 받을 때까지 Err 다.
	///
	/// # 인자
	/// - `path`: 씬 파일의 폴더에서 본 경로.
	///
	/// # 돌려줌
	/// 바이트. (읽지 못하면 까닭을 담은 Err)
	///
	/// # 예제
	/// 준 파일을 다시 읽기
	/// ```rust,no_run
	/// use vanilla::Scene3D;
	///
	/// fn read_back(scene: &Scene3D) -> Result<(), String> {
	/// 	scene.set_file_bytes("maps/room.navigation", Some(vec![1, 2, 3]));
	/// 	assert_eq!(scene.read_file_bytes("maps/room.navigation")?.len(), 3);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn read_file_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
		self.state.borrow_mut().read_bytes(path).map(|bytes| bytes.as_ref().clone())
	}

	//==============================================================================
	/// 길 찾기의 값 반환. (씬 파일의 navigation, 구운 파일과 굽는 설정과 구역, 사본)
	///
	/// # 돌려줌
	/// 적은 칸. (적지 않았으면 None)
	//==============================================================================
	pub fn get_navigation_settings(&self) -> Option<Value> {
		self.state.borrow().data.get("navigation").filter(|value| !value.is_null()).cloned()
	}

	//==============================================================================
	/// 길 찾기의 값 고치기. (준 칸만, null 인 칸은 지워 처음 값으로, 값 자체가 null 이면 모두 지운다)
	/// - 화면에는 걸리지 않는다. 굽고 읽는 것은 SceneNavigation3D 가 한다.
	///
	/// # 인자
	/// - `values`: 고칠 칸. (file, agentRadius, agentHeight, stepHeight, slopeLimit, cellSize, tileSize, areas 같은 씬 파일의 칸 이름)
	///
	/// # 돌려줌
	/// 꼴이 틀리면 앞의 값으로 두고 Err.
	///
	/// # 예제
	/// 작은 캐릭터와 물 구역
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::Scene3D;
	///
	/// fn set_small_agent(scene: &Scene3D) -> Result<(), String> {
	/// 	scene.set_navigation_settings(json!({ "agentRadius": 0.3, "agentHeight": 1.2, "areas": [{ "index": 2, "name": "water", "cost": 4 }] }))?;
	/// 	scene.set_navigation_settings(json!({ "agentHeight": null }))?;
	/// 	assert!(scene.get_navigation_settings().ok_or("no navigation")?.get("agentHeight").is_none());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_navigation_settings(&self, values: Value) -> Result<(), String> {
		let mut state = self.state.borrow_mut();
		let next_value = match &values {
			Value::Null => None,
			Value::Object(changes) => Some(merge_scene_record(state.data.get("navigation"), changes)),
			_ => Some(values.clone()),
		};
		check_scene_navigation(next_value.as_ref().unwrap_or(&EMPTY_VALUE))?;
		match next_value {
			Some(value) => {
				state.data.insert(String::from("navigation"), value);
			}
			None => {
				state.data.shift_remove("navigation");
			}
		}
		Ok(())
	}
	//==============================================================================
	/// 라이트맵 굽기의 값 반환. (씬 파일의 lightBaking, 사본)
	///
	/// # 돌려줌
	/// 적은 칸. (적지 않았으면 None)
	//==============================================================================
	pub fn get_light_baking_settings(&self) -> Option<Value> {
		self.state.borrow().data.get("lightBaking").filter(|value| !value.is_null()).cloned()
	}

	//==============================================================================
	/// 라이트맵 굽기의 값 고치기. (준 칸만, null 인 칸은 지워 처음 값으로, 값 자체가 null 이면 모두 지운다)
	/// - 화면에는 걸리지 않는다. create_light_bake_scene 이 읽는다.
	///
	/// # 인자
	/// - `values`: 고칠 칸. (texelsPerUnit, maximumSize, padding, sampleCount, bounceCount, seed, isDenoised, isDirectional, probeSampleCount, sunAngularRadius, pointLightRadius, lightProbes 같은 씬 파일의 칸 이름)
	///
	/// # 돌려줌
	/// 꼴이 틀리면 앞의 값으로 두고 Err.
	//==============================================================================
	pub fn set_light_baking_settings(&self, values: Value) -> Result<(), String> {
		let mut state = self.state.borrow_mut();
		let next_value = match &values {
			Value::Null => None,
			Value::Object(changes) => Some(merge_scene_record(state.data.get("lightBaking"), changes)),
			_ => Some(values.clone()),
		};
		check_scene_light_baking(next_value.as_ref().unwrap_or(&EMPTY_VALUE))?;
		match next_value {
			Some(value) => {
				state.data.insert(String::from("lightBaking"), value);
			}
			None => {
				state.data.shift_remove("lightBaking");
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 이 씬을 구울 장면으로 옮기기. (유니티의 Contribute GI 물체와 Lighting 창 자리)
	/// - lightBaking.isStatic 을 켠 물체만 든다. 적지 않은 물체는 부모를 따르고, 프리팹 안의 물체는 놓은 물체까지 거슬러 본다. 보이지 않는 물체와 뿌리기는 들지 않는다.
	/// - 도형과 뼈대 없는 .glb 모형이 라이트맵을 받는다. 뼈대나 모프가 있는 모형과 FBX 모형과 지형은 빛을 막고 튕기기만 한다. drawableMaterials 는 보지 않고 모형 하나에 재질 하나(material)나 파일의 재질을 쓴다.
	/// - 낸 글은 씬 파일 옆에 두고 굽는다. (안의 파일은 씬 파일에서 본 자리다) 구운 폴더의 lightmap.json 을 씬의 lightmap 에 적으면 걸린다.
	/// - 파일을 다 읽은 뒤에 부른다. (wait_until_ready, 나눠 읽는 씬이면 set_streaming_enabled(false) 와 wait_until_streamed)
	///
	/// # 돌려줌
	/// 물체와 빛과 설정을 넣은 장면. (to_json_text 의 글을 tools/lightbaker 에 준다) 아직 읽는 중이거나 구울 때의 이름이 겹치면 Err.
	///
	/// # 예제
	/// 움직이지 않는 물체를 구울 자료로 쓰기
	/// ```rust
	/// use vanilla::Scene3D;
	///
	/// fn write_bake_file(scene: &Scene3D) -> Result<(), String> {
	/// 	let bake_scene = scene.create_light_bake_scene()?;
	/// 	std::fs::write("room.lightbake.json", bake_scene.to_json_text()).map_err(|error| error.to_string())
	/// }
	/// ```
	//==============================================================================
	pub fn create_light_bake_scene(&self) -> Result<LightBakeScene, String> {
		if !self.is_ready() || !self.is_streamed() {
			return Err(create_scene_error("sceneNotReady", String::from("Scene3D: 아직 읽는 중이라 구울 장면을 지을 수 없다. (wait_until_ready 를 기다리고, 나눠 읽는 씬이면 set_streaming_enabled(false) 와 wait_until_streamed 로 모두 읽는다)"), &[], &[]));
		}
		{
			let mut state = self.state.borrow_mut();
			state.refresh_layout();
			let model_key_list: Vec<String> = state.record_list.iter().filter_map(|record| record.source.model_key.clone()).collect();
			model_key_list.iter().for_each(|model_key| state.refresh_rest_model(model_key));
		}
		let state = self.state.borrow();
		let static_record_list: Vec<&SceneRecord> = state.record_list.iter().filter(|record| record.is_shown && (record.source.mesh.is_some() || record.source.model.is_some() || record.source.terrain.is_some()) && state.is_light_bake_static(record)).collect();
		let terrain_data_list: Vec<_> = static_record_list.iter().map(|record| record.source.terrain.as_ref().map(|terrain| terrain.get_data().borrow())).collect();
		let entry_list: Vec<SceneLightBakeEntry> = static_record_list.iter().zip(&terrain_data_list).map(|(record, terrain_data)| SceneLightBakeEntry {
			lightmap_name: read_lightmap_name(&record.data),
			name: record.get_name(),
			data: &record.data,
			matrix: &record.model_matrix,
			draw_options: record.drawing.drawable_options_list.first().map_or(&record.drawing.options, |(_, options)| options).read_draw_options(),
			model: record.source.model_key.as_ref().and_then(|model_key| state.model_table.get(model_key)).map(|model_entry| model_entry.rest_model.as_ref().unwrap_or(&model_entry.source)),
			terrain_data: terrain_data.as_deref(),
		}).collect();
		let mut bake_scene = create_scene_light_bake(&entry_list, state.data.get("materials").and_then(Value::as_array).map_or(&[], Vec::as_slice))?;
		let light_baking = state.data.get("lightBaking").unwrap_or(&EMPTY_VALUE);
		let read_count = |name: &str| read_number(light_baking, name).map(|value| value as u32);
		let read_flag = |name: &str| light_baking.get(name).and_then(Value::as_bool);
		let renderer = state.renderer.borrow();
		let light_set = renderer.get_light_set();
		let light_environment = light_set.get_light_environment();
		bake_scene.set_light_environment(light_environment, LightBakeLightOptions { sun_angular_radius: read_number(light_baking, "sunAngularRadius").unwrap_or(0.0), point_light_radius: read_number(light_baking, "pointLightRadius").unwrap_or(0.0) });
		let environment_file = read_text(state.data.get("environment").unwrap_or(&EMPTY_VALUE), "file");
		if let Some(file) = environment_file.filter(|file| file.to_lowercase().ends_with(".hdr") && !is_absolute_path(file) && light_environment.get_environment_map().is_some()) {
			bake_scene.set_environment_file(&join_scene_path("", file), light_environment.get_environment_rotation(), light_environment.get_environment_exposure());
		}
		bake_scene.set_energy_normalized(light_set.get_light_model().is_energy_normalized);
		bake_scene.set_settings(LightBakeSettings {
			texels_per_unit: read_number(light_baking, "texelsPerUnit"), maximum_size: read_count("maximumSize"), padding: read_count("padding"), sample_count: read_count("sampleCount"), bounce_count: read_count("bounceCount"),
			seed: read_count("seed"), is_denoised: read_flag("isDenoised"), is_directional: read_flag("isDirectional"), probe_sample_count: read_count("probeSampleCount"),
		});
		bake_scene.set_light_probes(read_given(light_baking, "lightProbes").map(|light_probes| {
			let read_corner = |name: &str| -> [f64; 3] { std::array::from_fn(|axis| light_probes[name][axis].as_f64().unwrap_or(0.0)) };
			let options = LightBakeProbeOptions { minimum: read_corner("minimum"), maximum: read_corner("maximum"), spacing: [read_number(light_probes, "spacing").unwrap_or(1.0); 3], ..Default::default() };
			LightBakeProbeOptions { blocked_threshold: read_number(light_probes, "blockedThreshold").unwrap_or(options.blocked_threshold), ..options }
		}));
		Ok(bake_scene)
	}


	//==============================================================================
	/// 충돌과 길 찾기가 읽을 물체들 빌려 주기. (문서의 차례, 프리팹 안의 것은 놓은 물체 바로 뒤, 위층의 SceneColliderReader3D 가 읽는다)
	///
	/// # 인자
	/// - `callback`: 받을 함수. (안에서 이 씬의 함수를 부르지 않는다)
	//==============================================================================
	pub(crate) fn read_collision<R>(&self, callback: impl FnOnce(&[SceneCollisionRecord<'_>]) -> R) -> R {
		{
			let mut state = self.state.borrow_mut();
			state.refresh_layout();
			let model_key_list: Vec<String> = state.record_list.iter().filter(|record| record.data.get("collider").is_some_and(|collider| !collider.is_null())).filter_map(|record| record.source.model_key.clone()).collect();
			model_key_list.iter().for_each(|model_key| state.refresh_rest_model(model_key));
		}
		let state = self.state.borrow();
		let record_list: Vec<SceneCollisionRecord> = state.record_list.iter().map(|record| SceneCollisionRecord {
			object: self.create_object(record),
			data: &record.data,
			world_matrix: &record.world_matrix,
			model: record.source.model_key.as_ref().and_then(|model_key| state.model_table.get_key_value(model_key)).map(|(model_key, model_entry)| (model_key.as_str(), model_entry.rest_model.as_ref().unwrap_or(&model_entry.source))),
			terrain: record.source.terrain.as_ref().map(|terrain| (terrain.get_data_key(), terrain.get_data().clone(), state.terrain_data_table.get(terrain.get_data_key()).map_or(0, |data_entry| data_entry.height_revision))),
			foliage: record.source.foliage.as_ref().map(|foliage| (foliage.get_data_key(), foliage.get_data().clone())),
			root: record.root_id.and_then(|root_id| state.find_record(root_id)).map(|root| &root.data),
		}).collect();
		callback(&record_list)
	}

	//==============================================================================
	/// 구역의 값 반환. (씬 파일의 칸 이름 그대로, 사본)
	///
	/// # 인자
	/// - `section`: 구역.
	///
	/// # 돌려줌
	/// 적은 칸. (구역을 적지 않았으면 None, Lightmap 과 LightProbes 는 경로 글, ReflectionProbes 는 목록)
	//==============================================================================
	pub fn get_settings(&self, section: SceneSection3D) -> Option<Value> {
		Some(self.state.borrow().read_section(section).clone()).filter(|value| !value.is_null())
	}

	//==============================================================================
	/// 구역의 값 고치기. (준 칸만, null 인 칸은 지워 처음 값으로, 값 자체가 null 이면 구역을 지운다)
	/// - 파일을 읽지 않는 값은 다음 그리기에 바로 걸린다. 환경 그림, 램프 텍스처, 색 표, 구운 것은 읽은 뒤에 걸린다.
	/// - 후처리, 바깥선, 그림자는 isEnabled 로 값을 둔 채 끈다. 안쪽 객체(bloom 같은 것)도 준 칸만 고친다. 목록(pointLights 같은 것)은 통째로 바꾼다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `section`: 구역.
	/// - `values`: 고칠 칸. (씬 파일의 칸 이름)
	///
	/// # 돌려줌
	/// 고침의 손잡이. (꼴이 틀리거나 그 자리에서 읽지 못하면 앞의 값으로 두고 Err)
	///
	/// # 예제
	/// 노을로 바꾸고 블룸만 세게
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, SceneSection3D};
	///
	/// fn set_evening(gl: &GlContext, scene: &Scene3D) -> Result<(), String> {
	/// 	scene.set_settings(gl, SceneSection3D::Light, json!({ "sunDirection": [-0.9, -0.12, -0.3], "sunColor": [1.2, 0.7, 0.4] }))?;
	/// 	scene.set_settings(gl, SceneSection3D::Environment, json!({ "sky": {}, "isSkyVisible": true }))?;
	/// 	scene.set_settings(gl, SceneSection3D::PostProcess, json!({ "sampleCount": 4, "bloom": { "strength": 0.9 } }))?;
	/// 	scene.set_settings(gl, SceneSection3D::PostProcess, json!({ "bloom": { "thresholdStart": 1.2 } }))?;
	/// 	assert_eq!(scene.get_settings(SceneSection3D::PostProcess).ok_or("no section")?["bloom"]["strength"], 0.9);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_settings(&self, gl: &GlContext, section: SceneSection3D, values: Value) -> Result<SceneTask3D, String> {
		edit_scene(&self.state, gl, |state, renderer| {
			let previous = state.data.get(section.get_name()).cloned();
			let next = match &values {
				Value::Null => None,
				Value::Object(changes) => Some(merge_scene_record(previous.as_ref(), changes)),
				_ => Some(values.clone()),
			};
			check_scene_section(section, next.as_ref().unwrap_or(&EMPTY_VALUE))?;
			if section == SceneSection3D::ReflectionProbes {
				check_scene_attachments(next.as_ref().and_then(Value::as_array).map_or(&[], Vec::as_slice), section.get_name(), |name| state.is_parent_name(name))?;
			}
			state.write_section(section, next.clone());
			if let Err(error_message) = state.apply_section(gl, renderer, section) {
				state.write_section(section, previous);
				return Err(error_message);
			}
			if !state.is_section_load_needed(section) {
				return Ok(create_finished_result());
			}
			state.submit_task(gl, renderer, SceneTaskKind::Section { section, previous, next })
		})
	}

	//==============================================================================
	/// 카메라 이름 목록 반환.
	///
	/// # 돌려줌
	/// 이름. (문서의 차례)
	//==============================================================================
	pub fn get_camera_name_list(&self) -> Vec<String> {
		read_scene_list(&self.state.borrow().data, "cameras").iter().map(|camera| String::from(read_scene_name(camera))).collect()
	}

	//==============================================================================
	/// 지금 카메라의 이름 반환.
	///
	/// # 돌려줌
	/// 이름. (고르지 않았으면 첫 카메라, 카메라가 없으면 None)
	//==============================================================================
	pub fn get_active_camera_name(&self) -> Option<String> {
		self.state.borrow().read_active_camera().map(|camera| String::from(read_scene_name(camera)))
	}

	//==============================================================================
	/// 지금 카메라 고르기.
	///
	/// # 인자
	/// - `name`: 카메라의 이름.
	///
	/// # 돌려줌
	/// 없는 이름이면 Err.
	//==============================================================================
	pub fn set_active_camera(&self, name: &str) -> Result<(), String> {
		if !self.get_camera_name_list().iter().any(|camera_name| camera_name == name) {
			return Err(create_scene_error("cameraMissing", format!("Scene3D: 카메라 \"{}\" 이(가) 없다.", name), &[name], &[]));
		}
		self.state.borrow_mut().data.insert(String::from("activeCamera"), Value::from(name));
		Ok(())
	}

	//==============================================================================
	/// 카메라의 값 반환. (씬 파일의 칸 이름 그대로, 사본)
	///
	/// # 인자
	/// - `name`: 카메라의 이름.
	///
	/// # 돌려줌
	/// 적은 칸. (없는 이름이면 None)
	//==============================================================================
	pub fn get_camera_settings(&self, name: &str) -> Option<Value> {
		read_scene_list(&self.state.borrow().data, "cameras").iter().find(|camera| read_scene_name(camera) == name).cloned()
	}

	//==============================================================================
	/// 카메라의 값 고치기. (준 칸만, null 인 칸은 지워 처음 값으로, 없는 이름이면 새로 짓는다)
	/// - 값은 월드의 자리다. parent 에 물체의 이름을 적으면 그 물체의 좌표로 읽고 물체를 따라간다. fit 을 적은 카메라는 보는 쪽(eyePosition 에서 targetPosition)만 쓰고 거리와 보는 곳은 물체에 맞춘다.
	///
	/// # 인자
	/// - `name`: 카메라의 이름.
	/// - `values`: 고칠 칸의 객체. (isOrthographic, fieldOfView 세로 시야각 라디안, orthographicHeight, nearDistance, farDistance, eyePosition, targetPosition, upDirection, parent, fit)
	///
	/// # 돌려줌
	/// 꼴이 틀리면 앞의 값으로 두고 Err.
	///
	/// # 예제
	/// 직교 카메라를 더해 고르기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::Scene3D;
	///
	/// fn look_from_top(scene: &Scene3D) -> Result<(), String> {
	/// 	scene.set_camera_settings("top", json!({ "isOrthographic": true, "orthographicHeight": 6, "eyePosition": [0, 10, 0], "targetPosition": [0, 0, 0], "upDirection": [0, 0, -1] }))?;
	/// 	scene.set_active_camera("top")
	/// }
	/// ```
	//==============================================================================
	pub fn set_camera_settings(&self, name: &str, values: Value) -> Result<(), String> {
		let changes = values.as_object().ok_or("Scene3D: 카메라의 값은 객체여야 한다.")?;
		self.state.borrow_mut().change_camera(name, changes)
	}

	//==============================================================================
	/// 카메라 빼기. (지금 카메라면 첫 카메라가 지금 카메라가 된다)
	///
	/// # 인자
	/// - `name`: 카메라의 이름. (없으면 아무것도 하지 않는다)
	//==============================================================================
	pub fn remove_camera(&self, name: &str) {
		self.state.borrow_mut().remove_camera(name);
	}

	//==============================================================================
	/// 마지막 그리기의 카메라 반환. (3D 점 위에 2D 를 얹을 때, fit 까지 셈한 것)
	///
	/// # 돌려줌
	/// 카메라의 사본. (그릴 때마다 문서의 값으로 다시 맞춘다, 고치려면 set_camera_settings)
	//==============================================================================
	pub fn get_camera(&self) -> Camera3D {
		self.state.borrow().camera.borrow().clone()
	}

	//==============================================================================
	/// 지금 카메라를 물체에 한 번 맞추기. (보는 쪽은 그대로, 셈한 자리를 문서에 적는다)
	///
	/// # 인자
	/// - `object_name`: 물체의 이름. (None 이면 보이는 물체 모두)
	/// - `margin`: 둘레에 둘 여유의 배. (원본 기본값 인자는 1.1)
	///
	/// # 돌려줌
	/// 셈한 값을 적지 못하면 Err.
	//==============================================================================
	pub fn fit_camera(&self, object_name: Option<&str>, margin: f64) -> Result<(), String> {
		let mut state = self.state.borrow_mut();
		let mut settings = state.read_active_camera().and_then(Value::as_object).cloned().unwrap_or_default();
		let name = settings.get("name").and_then(Value::as_str).map_or(String::from("main"), String::from);
		settings.shift_remove("nearDistance");
		settings.shift_remove("farDistance");
		settings.insert(String::from("fit"), serde_json::json!({ "object": object_name, "margin": margin }));
		let aspect_ratio = state.camera.borrow().get_aspect_ratio();
		state.apply_camera(&Value::Object(settings), aspect_ratio, false);
		let camera = state.camera.borrow().clone();
		let active_settings = state.read_active_camera().cloned().unwrap_or(Value::Null);
		let inverse_matrix = state.read_attached_matrix(&active_settings).map(|matrix| Matrix4::create_inverse(&matrix));
		let read_position = |position: Vector3| {
			let position = [position.x, position.y, position.z];
			inverse_matrix.as_ref().map_or(position, |inverse_matrix| transform_position(inverse_matrix, position))
		};
		let mut values = serde_json::json!({ "eyePosition": read_position(camera.get_eye_position()), "targetPosition": read_position(camera.get_target_position()), "nearDistance": camera.get_near_distance(), "farDistance": camera.get_far_distance(), "fit": null });
		if camera.is_orthographic() {
			values["orthographicHeight"] = Value::from(camera.get_orthographic_height());
		}
		state.change_camera(&name, values.as_object().unwrap_or(&Map::new()))
	}

	//==============================================================================
	/// 재질 이름 목록 반환.
	///
	/// # 돌려줌
	/// 이름. (문서의 차례)
	//==============================================================================
	pub fn get_material_name_list(&self) -> Vec<String> {
		read_scene_list(&self.state.borrow().data, "materials").iter().map(|material| String::from(read_scene_name(material))).collect()
	}

	//==============================================================================
	/// 재질의 값 반환. (씬 파일의 칸 이름 그대로, 사본)
	///
	/// # 인자
	/// - `name`: 재질의 이름.
	///
	/// # 돌려줌
	/// 적은 칸. (없는 이름이면 None, 프리팹 안의 물체가 쓰는 "파일#이름" 도 읽는다)
	//==============================================================================
	pub fn get_material_settings(&self, name: &str) -> Option<Value> {
		self.state.borrow().find_material(name).cloned()
	}

	//==============================================================================
	/// 재질의 값 고치기. (준 칸만, null 인 칸은 지워 처음 값으로, 없는 이름이면 새로 짓는다, 그 재질을 쓰는 물체가 모두 바뀐다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `name`: 재질의 이름.
	/// - `values`: 고칠 칸의 객체. (type 은 "lit", "toon", "unlit", "skin", 나머지는 그 재질의 세터와 그리기 꼴의 이름, 텍스처는 경로나 { file, isRepeated, isMipmapped, isFiltered, anisotropy })
	///
	/// # 돌려줌
	/// 고침의 손잡이. (꼴이 틀리거나 그 자리에서 텍스처를 읽지 못하면 앞의 값으로 두고 Err)
	//==============================================================================
	pub fn set_material_settings(&self, gl: &GlContext, name: &str, values: Value) -> Result<SceneTask3D, String> {
		let mut changes = values.as_object().cloned().ok_or("Scene3D: 재질의 값은 객체여야 한다.")?;
		changes.insert(String::from("name"), Value::from(name));
		edit_scene(&self.state, gl, |state, renderer| {
			if state.prefab_material_table.contains_key(name) {
				return Err(create_scene_error("prefabReadOnly", format!("Scene3D: 프리팹 안의 재질은 고치지 못한다. (\"{}\", 원본 파일을 고친다)", name), &[name], &[]));
			}
			let previous = read_scene_list(&state.data, "materials").iter().find(|material| read_scene_name(material) == name).cloned().map(|material| (material, state.material_serial_table.get(name).copied().unwrap_or(0)));
			let named_record = serde_json::json!({ "name": name });
			let next_material = merge_scene_record(Some(previous.as_ref().map_or(&named_record, |(material, _)| material)), &changes);
			check_scene_material(&next_material, &format!("materials \"{}\"", name))?;
			let serial = state.create_serial();
			state.replace_material_data(name, Some((next_material, serial)));
			state.submit_task(gl, renderer, SceneTaskKind::Material { name: String::from(name), previous, serial })
		})
	}

	//==============================================================================
	/// 재질의 이름 바꾸기. (그 재질을 쓰는 물체의 material 과 drawableMaterials 가 따라 바뀐다, 화면은 그대로)
	///
	/// # 인자
	/// - `name`: 지금 이름.
	/// - `new_name`: 새 이름.
	///
	/// # 돌려줌
	/// 없는 재질이거나 새 이름이 비었거나 겹치면 Err.
	//==============================================================================
	pub fn rename_material(&self, name: &str, new_name: &str) -> Result<(), String> {
		self.state.borrow_mut().rename_material(name, new_name)
	}

	//==============================================================================
	/// 재질 빼기.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `name`: 재질의 이름. (없으면 아무것도 하지 않는다)
	///
	/// # 돌려줌
	/// 쓰는 물체가 있으면 Err.
	//==============================================================================
	pub fn remove_material(&self, gl: &GlContext, name: &str) -> Result<(), String> {
		edit_scene(&self.state, gl, |state, renderer| {
			if let Some(user) = state.record_list.iter().find(|record| read_object_material_names(&record.data).contains(&name)) {
				return Err(create_scene_error("materialInUse", format!("Scene3D: 물체 \"{}\" 이(가) 재질 \"{}\" 을(를) 쓴다.", user.get_name(), name), &[&user.get_name(), name], &[]));
			}
			state.replace_material_data(name, None);
			state.delete_material_entry(name);
			state.release_retired_textures(gl, renderer);
			Ok(create_finished_result())
		}).map(|_| ())
	}

	//==============================================================================
	/// 물체 이름 목록 반환.
	///
	/// # 돌려줌
	/// 이름. (그리는 차례, 씬 문서에 적힌 물체만, 프리팹 안의 물체는 SceneObject3D::get_prefab_object_list)
	//==============================================================================
	pub fn get_object_name_list(&self) -> Vec<String> {
		self.state.borrow().record_list.iter().filter(|record| record.root_id.is_none()).map(|record| String::from(record.get_name())).collect()
	}

	//==============================================================================
	/// 조건에 맞는 첫 물체의 손잡이.
	//==============================================================================
	fn find_record_object(&self, is_target: impl Fn(&SceneRecord) -> bool) -> Option<SceneObject3D> {
		self.state.borrow().record_list.iter().find(|record| is_target(record)).map(|record| self.create_object(record))
	}

	//==============================================================================
	/// 물체의 손잡이 짓기.
	//==============================================================================
	fn create_object(&self, record: &SceneRecord) -> SceneObject3D {
		SceneObject3D { state: self.state.clone(), record_id: record.id, name: record.object_name.clone() }
	}

	//==============================================================================
	/// 이름으로 물체 찾기.
	///
	/// # 인자
	/// - `name`: 물체의 이름. (프리팹 안의 물체는 "놓은 물체/안의 물체")
	///
	/// # 돌려줌
	/// 물체. (없으면 None)
	//==============================================================================
	pub fn find_object(&self, name: &str) -> Option<SceneObject3D> {
		let state = self.state.borrow();
		state.find_record_index(name).map(|record_index| self.create_object(&state.record_list[record_index]))
	}

	//==============================================================================
	/// 태그로 물체 찾기.
	///
	/// # 인자
	/// - `tag`: 태그. (씬 파일의 tag, 글자까지 같은 것)
	///
	/// # 돌려줌
	/// 그 태그를 단 물체. (그리는 차례, 없으면 빈 목록)
	///
	/// # 예제
	/// 맵에 놓인 동전을 모두 찾기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn count_coins(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.add_object_list(gl, [1, 5, 10].iter().enumerate().map(|(index, value)| json!({ "name": format!("coin {}", index), "tag": "coin", "userData": { "value": value }, "mesh": { "type": "cylinder", "height": 0.1 }, "position": [index, 0.5, 0] })).collect())?;
	/// 	let total: i64 = scene.find_objects_by_tag("coin").iter().filter_map(|coin| coin.get_user_data()["value"].as_i64()).sum();
	/// 	assert_eq!(total, 16);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn find_objects_by_tag(&self, tag: &str) -> Vec<SceneObject3D> {
		self.state.borrow().record_list.iter().filter(|record| read_text(&record.data, "tag") == Some(tag)).map(|record| self.create_object(record)).collect()
	}

	//==============================================================================
	/// 사용자 데이터로 물체 찾기.
	///
	/// # 인자
	/// - `name`: userData 안의 이름. (맨 위 칸)
	/// - `value`: 바라는 값. (객체와 배열은 안까지 같은지 본다, None 이면 그 이름을 적은 물체 모두)
	///
	/// # 돌려줌
	/// 물체. (그리는 차례, 없으면 빈 목록)
	//==============================================================================
	pub fn find_objects_by_user_data(&self, name: &str, value: Option<&Value>) -> Vec<SceneObject3D> {
		let is_target = |record: &SceneRecord| read_group(&record.data, "userData").get(name).is_some_and(|user_value| value.is_none_or(|value| is_same_scene_value(Some(user_value), Some(value))));
		self.state.borrow().record_list.iter().filter(|record| is_target(record)).map(|record| self.create_object(record)).collect()
	}

	//==============================================================================
	/// 모형을 끼우는 첫 빈 자리 반환.
	///
	/// # 돌려줌
	/// isSlot 을 켠 첫 물체. (없으면 None)
	//==============================================================================
	pub fn find_slot(&self) -> Option<SceneObject3D> {
		self.find_record_object(|record| read_boolean(&record.data, "isSlot") == Some(true))
	}

	//==============================================================================
	/// 물체 더하기.
	/// - 웹처럼 파일을 받는 동안이면 손잡이를 먼저 주고, 다 받으면 걸린다. (wait_until_ready 나 SceneObject3D::get_model 로 안다) 받지 못하면 알리고 씬에서 뺀다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `settings`: 물체의 값의 객체. (씬 파일의 칸 이름, name 은 꼭 준다)
	///
	/// # 돌려줌
	/// 더한 물체. (이름이 겹치거나 꼴이 틀리거나 그 자리에서 파일을 읽지 못하면 빼고 Err)
	//==============================================================================
	pub fn add_object(&self, gl: &GlContext, settings: Value) -> Result<SceneObject3D, String> {
		self.add_object_list(gl, vec![settings])?.pop().ok_or_else(|| String::from("Scene3D: 물체를 더하지 못했다."))
	}

	//==============================================================================
	/// 물체 여럿 더하기. (한 번에 살피고 한 번에 건다, 맵처럼 물체가 많을 때)
	/// - 부모는 이미 있는 물체이거나 같은 목록의 물체다. (목록 안의 차례는 상관없다)
	/// - 하나라도 틀리면 아무것도 더하지 않는다. 파일을 하나라도 읽지 못하면 모두 뺀다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `settings_list`: 물체마다의 값의 객체. (씬 파일의 칸 이름, name 은 꼭 준다)
	///
	/// # 돌려줌
	/// 더한 물체. (준 차례, 이름이 겹치거나 꼴이 틀리거나 그 자리에서 파일을 읽지 못하면 Err)
	///
	/// # 예제
	/// 울타리 말뚝을 한 줄로 놓기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn create_fence(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	let mut settings_list = vec![json!({ "name": "fence" })];
	/// 	for index in 0..20 {
	/// 		settings_list.push(json!({ "name": format!("post {}", index), "parent": "fence", "mesh": { "type": "box", "width": 0.1, "height": 1, "depth": 0.1 }, "position": [index, 0.5, 0] }));
	/// 	}
	/// 	let object_list = scene.add_object_list(gl, settings_list)?;
	/// 	object_list[0].set_settings(gl, json!({ "position": [0, 0, 3] }))?;
	/// 	assert_eq!(object_list[20].get_world_matrix().get_elements()[14], 3.0);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_object_list(&self, gl: &GlContext, settings_list: Vec<Value>) -> Result<Vec<SceneObject3D>, String> {
		let mut data_list: Vec<Value> = Vec::with_capacity(settings_list.len());
		for settings in &settings_list {
			let data = merge_scene_record(None, settings.as_object().ok_or("Scene3D: 물체의 값은 객체여야 한다.")?);
			if read_scene_name(&data).is_empty() {
				return Err(create_scene_error("nameMissing", String::from("Scene3D: 물체의 name 이(가) 없다."), &[], &[]));
			}
			data_list.push(data);
		}
		let mut handle_list: Vec<(u64, Rc<SceneObjectName>)> = Vec::with_capacity(data_list.len());
		edit_scene(&self.state, gl, |state, renderer| {
			let mut name_set: HashSet<&str> = HashSet::with_capacity(data_list.len());
			for name in data_list.iter().map(read_scene_name) {
				if state.find_record_index(name).is_some() || !name_set.insert(name) {
					return Err(create_scene_error("nameRepeated", format!("Scene3D: 물체의 이름 \"{}\" 이(가) 겹친다.", name), &[name], &[]));
				}
			}
			state.check_objects(&data_list.iter().map(|data| (data, None)).collect::<Vec<(&Value, Option<&Value>)>>())?;
			if !state.data.get("objects").is_some_and(Value::is_array) {
				state.write_list("objects", Vec::new());
			}
			for data in std::mem::take(&mut data_list) {
				let serial = state.create_serial();
				let record = SceneRecord::new(serial, data, serial);
				handle_list.push((serial, record.object_name.clone()));
				state.record_list.push(record);
			}
			state.refresh_record_tables();
			state.is_layout_dirty = true;
			state.submit_task(gl, renderer, SceneTaskKind::Objects { change_list: handle_list.iter().map(|(record_id, _)| SceneObjectChange { record_id: *record_id, previous: None, serial: *record_id }).collect(), source_id_list: handle_list.iter().map(|(record_id, _)| *record_id).collect(), previous_file: None })
		})?;
		Ok(handle_list.into_iter().map(|(record_id, name)| SceneObject3D { state: self.state.clone(), record_id, name }).collect())
	}

	//==============================================================================
	/// 물체 여럿의 값 고치기. (한 번에 살피고 한 번에 건다, 여럿을 함께 끌거나 게임이 많은 물체를 옮길 때)
	/// - 물체마다 준 칸만 고친다. (SceneObject3D::set_settings 와 같다) 부모를 서로 바꾸는 고침도 끝난 모습만 살피므로 한 번에 된다.
	/// - 하나라도 틀리면 아무것도 바뀌지 않는다. 파일을 하나라도 읽지 못하면 모두 앞의 값으로 돌아간다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `settings_list`: 물체마다 이름(name)과 고칠 칸의 객체. (씬 파일의 칸 이름, null 은 그 칸을 지운다)
	///
	/// # 돌려줌
	/// 고침의 손잡이. (없는 물체이거나 꼴이 틀리거나 그 자리에서 읽지 못하면 Err)
	///
	/// # 예제
	/// 물체 셋을 한 번에 들어 올리기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn lift_boxes(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	let name_list = ["a", "b", "c"];
	/// 	scene.add_object_list(gl, name_list.iter().enumerate().map(|(index, name)| json!({ "name": name, "mesh": { "type": "box" }, "position": [index * 2, 0, 0] })).collect())?;
	/// 	scene.set_object_settings_list(gl, name_list.iter().enumerate().map(|(index, name)| json!({ "name": name, "position": [index * 2, 1, 0] })).collect())?;
	/// 	assert_eq!(scene.find_object("c").ok_or("no object")?.get_world_matrix().get_elements()[13], 1.0);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_object_settings_list(&self, gl: &GlContext, settings_list: Vec<Value>) -> Result<SceneTask3D, String> {
		edit_scene(&self.state, gl, |state, renderer| {
			let mut entry_list: Vec<(u64, &Map<String, Value>)> = Vec::with_capacity(settings_list.len());
			for settings in &settings_list {
				let changes = settings.as_object().ok_or("Scene3D: 물체의 값은 객체여야 한다.")?;
				let name = read_scene_name(settings);
				let record_index = state.find_record_index(name).ok_or_else(|| create_scene_error("objectMissing", format!("Scene3D: 물체 \"{}\" 이(가) 없다.", name), &[name], &[]))?;
				entry_list.push((state.record_list[record_index].id, changes));
			}
			state.change_objects(gl, renderer, entry_list, None)
		})
	}

	//==============================================================================
	/// 물체의 이름 바꾸기. (딸린 물체와 카메라와 반사 프로브의 parent, 카메라의 fit.object 가 따라 바뀐다, 화면은 그대로, 앞서 받은 손잡이의 get_name 도 새 이름이다)
	/// - "house/door" 처럼 놓은 프리팹 안의 물체를 가리키던 칸도 앞의 이름이 따라 바뀐다.
	/// - 구운 라이트맵은 구울 때의 이름으로 찾으므로, 라이트맵이 걸린 씬이면 앞의 이름을 lightmapName 에 적어 둔다.
	///
	/// # 인자
	/// - `name`: 지금 이름.
	/// - `new_name`: 새 이름.
	///
	/// # 돌려줌
	/// 없는 물체이거나 새 이름이 비었거나 겹치면 Err.
	///
	/// # 예제
	/// 딸린 물체가 있는 물체의 이름 바꾸기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn rename_table(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	let object_list = scene.add_object_list(gl, vec![json!({ "name": "table" }), json!({ "name": "cup", "parent": "table", "mesh": { "type": "cylinder" } })])?;
	/// 	scene.rename_object("table", "desk")?;
	/// 	assert_eq!(object_list[0].get_name(), "desk");
	/// 	assert_eq!(object_list[1].get_settings()["parent"], "desk");
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn rename_object(&self, name: &str, new_name: &str) -> Result<(), String> {
		self.state.borrow_mut().rename_object(name, new_name)
	}

	//==============================================================================
	/// 물체의 차례 바꾸기. (문서의 차례가 곧 그리는 차례다, 딸린 물체는 따라 옮기지 않는다)
	///
	/// # 인자
	/// - `name_list`: 옮길 물체의 이름. (준 차례로 놓인다, 모든 이름을 주면 그 차례가 된다)
	/// - `next_name`: 이 물체 바로 앞에 놓는다. (None 이면 맨 뒤)
	///
	/// # 돌려줌
	/// 없는 이름이거나 옮기는 물체 앞이면 Err.
	///
	/// # 예제
	/// 바닥을 맨 앞으로 옮기기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn move_ground(gl: &GlContext) -> Result<(), String> {
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.add_object_list(gl, vec![json!({ "name": "box" }), json!({ "name": "ball" }), json!({ "name": "ground" })])?;
	/// 	scene.reorder_object_list(&["ground"], Some("box"))?;
	/// 	assert_eq!(scene.get_object_name_list(), ["ground", "box", "ball"]);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn reorder_object_list(&self, name_list: &[&str], next_name: Option<&str>) -> Result<(), String> {
		self.state.borrow_mut().reorder_objects(name_list, next_name)
	}

	//==============================================================================
	/// 물체 빼기. (딸린 물체와 카메라와 반사 프로브도 같이 뺀다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `name`: 물체의 이름. (없거나 프리팹 안의 물체면 아무것도 하지 않는다)
	//==============================================================================
	pub fn remove_object(&self, gl: &GlContext, name: &str) {
		self.remove_object_list(gl, &[name]);
	}

	//==============================================================================
	/// 물체 여럿 빼기. (딸린 물체와 카메라와 반사 프로브도 같이 뺀다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `name_list`: 물체의 이름. (없는 이름과 프리팹 안의 물체는 건너뛴다)
	//==============================================================================
	pub fn remove_object_list(&self, gl: &GlContext, name_list: &[&str]) {
		let renderer = self.state.borrow().renderer.clone();
		self.state.borrow_mut().delete_objects(gl, &mut renderer.borrow_mut(), name_list.iter().copied());
	}

	//==============================================================================
	/// 프리팹 파일을 다시 읽어 놓은 자리마다 갈아 끼우기. (편집기가 원본을 고쳐 저장했을 때, 놓은 물체의 값은 그대로)
	/// - 안의 물체는 새로 짓는다. 앞서 받은 안쪽 물체의 손잡이는 뺀 물체가 되니 다시 찾는다.
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `file`: 프리팹 파일의 경로. (씬 파일의 폴더에서 본 자리, 다른 프리팹이 품은 것이어도 된다)
	/// - `bytes`: 새 파일. (None 이면 앞에 받은 것이나 읽는 함수로 읽는다)
	///
	/// # 돌려줌
	/// 고침의 손잡이. (그 자리에서 읽지 못하면 모두 앞의 모습 그대로 두고 Err)
	///
	/// # 예제
	/// 놓인 나무를 모두 키 큰 나무로 바꾸기
	/// ```rust,no_run
	/// use serde_json::json;
	/// use vanilla::{GlContext, Scene3D, Scene3DOptions};
	///
	/// fn grow_trees(gl: &GlContext) -> Result<(), String> {
	/// 	let write_tree = |height: f64| json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "trunk", "mesh": { "type": "box", "height": height } }] }).to_string().into_bytes();
	/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
	/// 	scene.set_file_bytes("tree.scene3d.json", Some(write_tree(1.0)));
	/// 	let tree = scene.add_object(gl, json!({ "name": "tree", "prefab": "tree.scene3d.json" }))?;
	/// 	scene.reload_prefab(gl, "tree.scene3d.json", Some(&write_tree(4.0)))?;
	/// 	assert_eq!(tree.get_bounds().ok_or("no bounds")?.maximum[1], 2.0);
	/// 	scene.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn reload_prefab(&self, gl: &GlContext, file: &str, bytes: Option<&[u8]>) -> Result<SceneTask3D, String> {
		edit_scene(&self.state, gl, |state, renderer| {
			let key = join_scene_path("", file);
			let given_file = bytes.map(|bytes| {
				let previous_bytes = state.given_file_table.get(&key).cloned();
				let bytes = Rc::new(bytes.to_vec());
				state.write_given_file(&key, Some(bytes.clone()));
				(bytes, previous_bytes)
			});
			state.record_list.iter_mut().for_each(|record| record.is_streaming_failed = false);
			state.submit_task(gl, renderer, SceneTaskKind::Prefab { file: key, given_file })
		})
	}

	//==============================================================================
	/// 장면의 경계 상자 반환. (보이는 물체 모두, 기본 자세와 건 클립이 도는 동안 뻗는 자리까지)
	///
	/// # 돌려줌
	/// 월드의 상자. (보이는 것이 없으면 None)
	//==============================================================================
	pub fn get_bounds(&self) -> Option<SceneBounds3D> {
		let mut state = self.state.borrow_mut();
		state.refresh_layout();
		state.scene_bounds
	}

	//==============================================================================
	/// 광선에 맞는 가장 가까운 물체. (클릭과 터치로 고르기, 시야가 가렸는지 보기, 유니티의 Physics.Raycast, 언리얼의 LineTrace 자리)
	/// - 충돌체가 아니라 그려지는 세모를 맞힌다. 도형, 모형(건 클립의 지금 자세, 모프는 보지 않는다), 지형, 뿌리기(심은 것 하나까지, 가장 가까운 단계의 모양)다.
	/// - 세모는 앞뒤를 가리지 않고, 재질의 투명한 자리도 맞는다. 숨긴 드로어블은 맞지 않는다.
	/// - 경계 상자로 먼저 거르고 가까운 것부터 세모를 본다. 아직 읽는 중인 물체는 맞지 않는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (모형의 자세를 셈할 때 쓴다)
	/// - `origin`: 월드의 시작 자리.
	/// - `direction`: 방향. (길이는 상관없다, 0 이면 None 을 돌려준다)
	/// - `maximum_distance`: 볼 거리. (미터, 끝없이 보려면 f64::INFINITY)
	/// - `options`: 숨긴 물체도 맞힐지와 거르는 함수. (보통 SceneRaycastOptions3D::default())
	///
	/// # 돌려줌
	/// 맞은 물체와 자리. (없으면 None)
	///
	/// # 예제
	/// 화면에서 누른 자리의 물체 고르기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Rect, Scene3D, SceneObject3D, SceneRaycastOptions3D, Vector2};
	///
	/// fn pick_item(gl: &GlContext, scene: &Scene3D, touch_position: Vector2, view_rect: Rect) -> Option<SceneObject3D> {
	/// 	let ray = scene.get_camera().unproject_to_ray(touch_position, view_rect)?;
	/// 	let is_item = |object: &SceneObject3D, _: Option<&SceneObject3D>| object.get_tag() == "item";
	/// 	let mut options = SceneRaycastOptions3D::default();
	/// 	options.filter = Some(&is_item);
	/// 	scene.raycast(gl, ray.origin, ray.direction, 100.0, &options).map(|hit| hit.object)
	/// }
	/// ```
	//==============================================================================
	pub fn raycast(&self, gl: &GlContext, origin: Vector3, direction: Vector3, maximum_distance: f64, options: &SceneRaycastOptions3D<'_>) -> Option<SceneRaycastHit3D> {
		let length = hypot_list(&[direction.x, direction.y, direction.z]);
		if !(length > 0.0 && length < f64::INFINITY) {
			return None;
		}
		let ray = SceneRay { origin: [origin.x, origin.y, origin.z], direction: [direction.x / length, direction.y / length, direction.z / length] };
		let candidate_list = self.state.borrow_mut().list_ray_candidates(gl, &ray, maximum_distance, options.includes_hidden);
		let mut nearest: Option<(SceneRayHit, SceneObject3D, Option<SceneObject3D>)> = None;
		for (record_id, distance) in candidate_list {
			let nearest_distance = nearest.as_ref().map(|(hit, _, _)| hit.distance);
			if nearest_distance.is_some_and(|nearest_distance| distance > nearest_distance) {
				break;
			}
			let Some((object, prefab_object)) = self.create_ray_objects(record_id) else {
				continue;
			};
			if options.filter.is_some_and(|filter| !filter(&object, prefab_object.as_ref())) {
				continue;
			}
			let hit = self.state.borrow_mut().raycast_record(gl, record_id, &ray, nearest_distance.unwrap_or(maximum_distance));
			if let Some(hit) = hit.filter(|hit| nearest_distance.is_none_or(|nearest_distance| hit.distance < nearest_distance)) {
				nearest = Some((hit, object, prefab_object));
			}
		}
		let (hit, object, prefab_object) = nearest?;
		let position = Vector3::from(ray.origin) + Vector3::from(ray.direction) * hit.distance;
		Some(SceneRaycastHit3D { object, prefab_object, distance: hit.distance, position, normal: Vector3::from(hit.normal), foliage_instance_id: hit.foliage_instance_id })
	}

	//==============================================================================
	/// 맞은 물체의 손잡이. (씬 문서의 물체와, 프리팹 안의 물체면 그것)
	//==============================================================================
	fn create_ray_objects(&self, record_id: u64) -> Option<(SceneObject3D, Option<SceneObject3D>)> {
		let state = self.state.borrow();
		let record = state.find_record(record_id)?;
		match record.root_id {
			Some(root_id) => state.find_record(root_id).map(|root| (self.create_object(root), Some(self.create_object(record)))),
			None => Some((self.create_object(record), None)),
		}
	}

	//==============================================================================
	/// 렌더러 반환. (고친 값은 문서에 담기지 않는다, 컨텍스트를 되살리면 같은 자리에 새 렌더러가 든다)
	///
	/// # 돌려줌
	/// 렌더러. (지웠으면 None, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_renderer(&self) -> Option<Rc<RefCell<ToonRenderer>>> {
		// 물체에 단 빛까지 걸린 렌더러를 준다. (부르는 쪽이 빌린 동안이면 다음 그리기에서 건다)
		if let Ok(mut state) = self.state.try_borrow_mut() {
			let renderer = state.renderer.clone();
			if !state.is_destroyed && state.is_context_alive() {
				if let Ok(mut renderer) = renderer.try_borrow_mut() {
					state.apply_object_lights(&mut renderer);
				}
			}
		}
		let state = self.state.borrow();
		(!state.is_destroyed).then(|| state.renderer.clone())
	}

	//==============================================================================
	/// 후처리 반환. (처음 그릴 때 짓는다)
	///
	/// # 돌려줌
	/// 후처리. (쓰지 않거나 아직 그리지 않았으면 None, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_post_process(&self) -> Option<Ref<'_, PostProcessStack>> {
		Ref::filter_map(self.state.borrow(), |state| state.post_process.as_ref()).ok()
	}

	//==============================================================================
	/// 후처리 반환. (변경용, 고친 값은 문서에 담기지 않는다)
	///
	/// # 돌려줌
	/// 후처리. (쓰지 않거나 아직 그리지 않았으면 None)
	//==============================================================================
	pub fn get_post_process_mut(&self) -> Option<RefMut<'_, PostProcessStack>> {
		RefMut::filter_map(self.state.borrow_mut(), |state| state.post_process.as_mut()).ok()
	}

	//==============================================================================
	/// 해 그림자 판 반환. (처음 그릴 때 짓는다)
	///
	/// # 돌려줌
	/// 그림자 판. (쓰지 않거나 아직 그리지 않았으면 None, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_shadow_map(&self) -> Option<Ref<'_, ShadowMap>> {
		Ref::filter_map(self.state.borrow(), |state| state.shadow_map.as_ref()).ok()
	}

	//==============================================================================
	/// 해 그림자 판 반환. (변경용, 고친 값은 문서에 담기지 않는다)
	///
	/// # 돌려줌
	/// 그림자 판. (쓰지 않거나 아직 그리지 않았으면 None)
	//==============================================================================
	pub fn get_shadow_map_mut(&self) -> Option<RefMut<'_, ShadowMap>> {
		RefMut::filter_map(self.state.borrow_mut(), |state| state.shadow_map.as_mut()).ok()
	}

	//==============================================================================
	/// 화면 바깥선 반환. (처음 그릴 때 짓는다)
	///
	/// # 돌려줌
	/// 바깥선. (쓰지 않거나 아직 그리지 않았으면 None, 빌린 동안 씬을 고치거나 그리지 않는다)
	//==============================================================================
	pub fn get_screen_outline(&self) -> Option<Ref<'_, ScreenOutline>> {
		Ref::filter_map(self.state.borrow(), |state| state.screen_outline.as_ref()).ok()
	}

	//==============================================================================
	/// 화면 바깥선 반환. (변경용, 고친 값은 문서에 담기지 않는다)
	///
	/// # 돌려줌
	/// 바깥선. (쓰지 않거나 아직 그리지 않았으면 None)
	//==============================================================================
	pub fn get_screen_outline_mut(&self) -> Option<RefMut<'_, ScreenOutline>> {
		RefMut::filter_map(self.state.borrow_mut(), |state| state.screen_outline.as_mut()).ok()
	}

	//==============================================================================
	/// 시간 보내기. (클립과 셰이더의 시간 애니메이션, 프레임마다 draw 앞에)
	///
	/// # 인자
	/// - `delta_time`: 흐른 시간. (초)
	//==============================================================================
	pub fn update(&self, delta_time: f64) {
		let mut state = self.state.borrow_mut();
		state.elapsed_time += delta_time;
		state.mtoon_delta_time += delta_time;
		if !state.is_context_alive() {
			return;
		}
		for record in &mut state.record_list {
			let animation = read_group(&record.data, "animation");
			if record.clip_name.is_none() || read_boolean(animation, "isPlaying") == Some(false) {
				continue;
			}
			let time = record.time + delta_time * read_number(animation, "timeScale").unwrap_or(1.0);
			let is_loop = read_boolean(animation, "isLoop") != Some(false);
			let next_time = if is_loop { time } else { time.min(record.clip_duration).max(0.0) };
			if !is_loop && next_time == record.time {
				continue; // 끝에서 멈췄다.
			}
			record.time = next_time;
			record.is_pose_dirty = true;
		}
		state.update_streaming();
	}

	//==============================================================================
	/// 그리기. (그림자, 반사 프로브, 장면, 후처리까지 한 프레임, 묶여 있던 프레임 버퍼와 뷰포트는 되돌린다)
	/// - 엔진의 2D 와 섞어 부를 때는 graphic.flush_batch() 뒤에 부르고 graphic.restore_render_state() 로 마친다. (노드 안이면 attach_to_view 가 다 한다)
	///
	/// # 인자
	/// - `gl`: 씬을 지은 GL 컨텍스트.
	/// - `output_framebuffer`: 낼 프레임 버퍼. (None 이면 기본 프레임 버퍼, 후처리를 쓰지 않으면 깊이가 붙어 있어야 한다)
	/// - `output_viewport`: 낼 자리 [x, y, 너비, 높이]. (픽셀, 왼쪽 아래 원점, None 이면 지금 걸린 뷰포트, 엔진의 프레임에서는 화면 전체다)
	///
	/// # 예제
	/// 화면을 반으로 나눠 씬 둘 견주기
	/// ```rust,no_run
	/// use vanilla::{Graphic, Scene3D};
	///
	/// fn draw_pair(graphic: &mut Graphic, first: &Scene3D, second: &Scene3D) {
	/// 	graphic.flush_batch();
	/// 	first.draw(graphic.get_gl(), None, Some([0, 0, 320, 240]));
	/// 	second.draw(graphic.get_gl(), None, Some([320, 0, 320, 240]));
	/// 	graphic.restore_render_state();
	/// }
	/// ```
	//==============================================================================
	pub fn draw(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, output_viewport: Option<[i32; 4]>) {
		let output_viewport = output_viewport.unwrap_or_else(|| {
			let mut viewport = [0i32; 4];
			unsafe {
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			}
			viewport
		});
		let renderer = self.state.borrow().renderer.clone();
		self.state.borrow_mut().draw_to(gl, &mut renderer.borrow_mut(), output_framebuffer, output_viewport, false);
	}

	//==============================================================================
	/// 노드 뷰에 붙이기. (엔진 씬 안, ToonView3D 가 그려질 때마다 노드 사각형에 이 씬을 그린다)
	/// - 뷰의 렌더러와 그리기 함수를 이 씬의 것으로 바꾼다. 뷰의 카메라(ToonView3D::get_camera)는 그릴 때마다 씬의 카메라와 같게 맞춰, project_to_view 로 3D 점 위에 2D 를 얹을 수 있다.
	/// - 시간은 엔진 씬의 tick 에서 update 로 보낸다.
	/// - 아래의 2D 가 비치게 하려면 environment.backgroundAlpha 를 0 으로 둔다.
	///
	/// # 인자
	/// - `view`: 노드에 붙일(붙인) ToonView3D.
	///
	/// # 예제
	/// 노드에 붙인 뷰에 씬 띄우기
	/// ```rust,no_run
	/// use vanilla::{NodeId, NodeTree, Scene3D, ToonView3D};
	///
	/// fn show_scene(node_tree: &mut NodeTree, node_id: NodeId, scene: &Scene3D) {
	/// 	let mut view = ToonView3D::new();
	/// 	scene.attach_to_view(&mut view);
	/// 	node_tree[node_id].add_component(view);
	/// }
	/// ```
	//==============================================================================
	pub fn attach_to_view(&self, view: &mut ToonView3D) {
		let (renderer, camera) = {
			let state = self.state.borrow();
			(state.renderer.clone(), state.camera.clone())
		};
		view.set_renderer(Some(renderer));
		view.set_followed_camera(Some(camera));
		let state = self.state.clone();
		view.set_draw_callback(Some(Box::new(move |renderer, _camera, _screen_rect, gl, output| {
			state.borrow_mut().draw_to(gl, renderer, output.output_framebuffer, output.output_viewport, true);
		})));
	}

	//==============================================================================
	/// 노드 뷰에서 떼기. (그 뷰는 아무것도 그리지 않는다)
	///
	/// # 인자
	/// - `view`: attach_to_view 에 준 뷰. (이 씬을 붙이지 않은 뷰면 아무것도 하지 않는다)
	//==============================================================================
	pub fn detach_from_view(&self, view: &mut ToonView3D) {
		let state = self.state.borrow();
		if view.get_renderer().is_none_or(|renderer| !Rc::ptr_eq(renderer, &state.renderer)) {
			return;
		}
		view.set_draw_callback(None);
		view.set_followed_camera(None);
		view.set_renderer(None);
	}
}

impl std::fmt::Debug for Scene3D {
	//==============================================================================
	/// 디버그 출력. (이름과 물체 이름)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("Scene3D").field("name", &self.get_name()).field("objects", &self.get_object_name_list()).finish()
	}
}

#[cfg(all(test, target_os = "macos"))]
impl Scene3D {
	//==============================================================================
	/// 프리팹을 잊은 채로 두기. (다시 읽기가 끝나기 앞의 모습, 시험만 쓴다)
	//==============================================================================
	pub(crate) fn forget_prefab_for_test(&self, file: &str) {
		self.state.borrow_mut().forget_prefab(file);
	}

	//==============================================================================
	/// 쥐고 있는 프리팹 문서의 수. (시험만 쓴다)
	//==============================================================================
	pub(crate) fn get_prefab_count_for_test(&self) -> usize {
		self.state.borrow().prefab_table.len()
	}
}
