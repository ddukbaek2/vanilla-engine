//==============================================================================
//! vanilla-engine. 크레이트 이름은 vanilla-engine, 코드에서는 vanilla 로 쓴다.
//! - vanilla.js 엔진을 러스트로 옮긴 것이다. 공개 API 는 원본의 쓰임새를 따르고, 이름은 원본 이름을 러스트 규칙으로 바꾼 것이다.
//! - 원본의 WebGL2 렌더러는 OpenGL 3.3 코어(glow)로, 캔버스와 DOM 이벤트는 창(winit)과 GL 컨텍스트(glutin)로 바꿨다.
//!   웹(wasm32)으로 빌드하면 원본처럼 캔버스와 WebGL2, request_animation_frame 으로 돈다. (platform/web.rs)
//! - 이름은 러스트 규칙을 따른다. (함수와 변수는 snake_case, 타입과 열거 값은 UpperCamelCase, 상수는 SCREAMING_SNAKE_CASE, 원본의 setFillColor 는 set_fill_color)
//! - 쓰는 꼴: Scene 트레이트를 구현한 씬(SceneBase 를 품는다)을 만들어 Engine::new(설정).run(첫 씬) 으로 돌린다. 공개 타입은 대부분 크레이트 뿌리(vanilla::)에서 바로 쓴다.
//!
//! # 예제
//! 씬 하나를 만들어 흰 사각형 하나를 그리기 (창이 떠서 컴파일만, examples/quickstart.rs 와 같다)
//! ```rust,no_run
//! use vanilla::{Colors, Engine, EngineConfiguration, Graphic, Rect, Scene, SceneBase, Vector2};
//!
//! struct MainScene {
//! 	scene_base: SceneBase,
//! }
//!
//! impl Scene for MainScene {
//! 	fn get_scene_base(&self) -> &SceneBase {
//! 		&self.scene_base
//! 	}
//!
//! 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
//! 		&mut self.scene_base
//! 	}
//!
//! 	fn pre_draw(&mut self, graphic: &mut Graphic) {
//! 		self.scene_base.draw_scene_background(graphic);
//! 	}
//!
//! 	fn draw(&mut self, graphic: &mut Graphic) {
//! 		graphic.set_fill_color(Colors::WHITE);
//! 		graphic.draw_rect(Rect::create(100.0, 100.0, 200.0, 120.0));
//! 	}
//! }
//!
//! fn main() {
//! 	let mut engine_configuration = EngineConfiguration::new();
//! 	engine_configuration.title = String::from("vanilla-engine");
//! 	engine_configuration.auto_resize_on_window_resize = true;
//! 	engine_configuration.reference_resolution_size = Vector2::create(1280.0, 720.0);
//! 	let engine = Engine::new(engine_configuration);
//! 	let main_scene = MainScene {
//! 		scene_base: SceneBase::new(),
//! 	};
//! 	if let Err(error) = engine.run(Box::new(main_scene)) {
//! 		eprintln!("{}", error);
//! 		std::process::exit(1);
//! 	}
//! }
//! ```
//==============================================================================
#![allow(clippy::too_many_arguments)]

// 반사 매크로가 지은 코드는 엔진을 ::vanilla 경로로 가리킨다. 엔진 크레이트 안에서도 같은 경로가 통하게 자기 자신을 vanilla 로 부른다.
extern crate self as vanilla;

pub mod animation;
pub mod base;
pub mod core;
pub mod effect;
pub mod experimental;
pub mod game;
pub mod graphics3d;
pub mod misc;
pub mod navigation3d;
pub mod physics2d;
pub mod physics3d;
pub mod platform;
pub mod resource;
pub mod scenecollision3d;
pub mod ui;
pub mod web;

pub use crate::base::color::Color;
pub use crate::base::colors::Colors;
pub use crate::base::lineargradient::LinearGradient;
pub use crate::base::format;
pub use crate::base::fsm::{FiniteStateMachine, StateHandlers};
pub use crate::base::math;
pub use crate::base::matrix4::{Matrix4, TransformedPoint};
pub use crate::base::obb::OBB;
pub use crate::base::objectpool::ObjectPool;
pub use crate::base::pivot::Pivot;
pub use crate::base::platform::{BrowserType, Platform, PlatformType};
pub use crate::base::quaternion::Quaternion;
pub use crate::base::rect::Rect;
pub use crate::base::seededrandom::SeededRandom;
pub use crate::base::timer::{Cooldown, RepeatTimer};
pub use crate::base::transformmatrix::TransformMatrix;
pub use crate::base::vector2::Vector2;
pub use crate::base::vector3::Vector3;
pub use crate::base::version::Version;
pub use crate::base::wait;
pub use crate::core::animation::Animation;
pub use crate::core::audiobus::AudioBus;
pub use crate::core::audiomanager::AudioManager;
pub use crate::core::audioplayer::AudioPlayer;
pub use crate::core::asset::{Asset, AssetBase, AssetLoadFuture, AssetLoadHandle, AssetLoadState, AssetType};
pub use crate::core::component::mask::Mask;
pub use crate::core::component::outline::Outline;
pub use crate::core::component::backdropblur::BackdropBlur;
pub use crate::core::component::boxshadow::BoxShadow;
pub use crate::core::component::paint::Paint;
pub use crate::core::component::richtext::{RichText, RichTextAttributes, RichTextLayout, RichTextRun, RichTextSegment};
pub use crate::core::component::sprite::{Sprite, SpriteBlendMode, SpriteDrawMode};
pub use crate::core::component::shadowimage::ShadowImage;
pub use crate::core::component::shadowtext::{blur_coverage, compose_shadow_image, ShadowText};
pub use crate::core::component::softshade::{SoftShade, SoftShadeShape};
pub use crate::core::component::text::Text;
pub use crate::core::component::{Component, ComponentBase};
pub use crate::core::reflection::{FromReflectValue, Reflect, ReflectedGetter, ReflectedProperty, ReflectValue, ToReflectValue};
// 반사 매크로. (컴포넌트의 impl 블록과 impl Component 블록에 #[vanilla::reflect] 로 붙인다. 원본의 실행 중 반사 자리)
pub use vanilla_engine_macros::reflect;
pub use crate::core::engine::{Engine, EngineConfiguration, GpuThroughput};
pub use crate::core::colorspace::ColorSpace;
pub use crate::core::qualitysettings::{AmbientOcclusionMethod, FrontHairShadowPath, QualityChangeListener, QualityDeviceLimits, QualityItem, QualityLevel, QualityListenerId, QualitySettings, QualityValue, QualityValues, ScreenMsaaPath, ScreenMsaaResolvePath, ShadowFilter};
pub use crate::core::globalengine::EngineAccessError;
pub use crate::core::engine::{PageEvent, PageEventListener, MonitorMode, WindowMode, GraphicContextEvent, GraphicContextEventListener, GraphicError, GraphicErrorKind, GraphicErrorListener};
pub use crate::core::modaldialog::{ModalDialogHandle, ModalDialogKind, ModalDialogResult};
pub use crate::core::frame::Frame;
pub use crate::core::shaderprogram::ShaderProgram;
pub use crate::core::shaderwarmer::{ShaderWarmer, ShaderWarmerSource};
pub use crate::core::fullscreenpass::FullscreenPass;
pub use crate::core::gamepadmanager::{Gamepad, GamepadAnalogStickCode, GamepadButton, GamepadButtonCode, GamepadInputCallback, GamepadInputType, GamepadManager, GamepadTriggerCode};
pub use crate::core::graphic::{BlendMode, GeometryKey, GeometryKeyValue, Graphic, TextAlign, TextBaseline};
pub use crate::core::glcontext::GlContext;
/// GL 객체 손잡이 타입 모음이다. 공개 함수의 인자와 돌려줌에 나오는 이 타입들을 게임이 glow 를 따로 의존하지 않고도 구조체에 담을 수 있게 엔진 뿌리에서 내보낸다.
///
/// # 예제
/// ```
/// use vanilla::GlTexture;
///
/// struct TextureHolder {
/// 	texture: Option<GlTexture>,
/// }
///
/// let holder = TextureHolder { texture: None };
/// assert!(holder.texture.is_none());
/// ```
pub use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlShader, GlTexture, GlUniformLocation, GlVertexArray};
pub use crate::graphics3d::GlRenderbuffer;
pub use crate::core::gpumemorytracker::{GpuMemoryKind, GpuMemoryKindUsage, GpuMemoryOwnerUsage, GpuMemoryUsage};
pub use crate::core::frameprofiler::{FrameProfile, FrameTimeStatistics, GpuScopeProfile, FRAME_PROFILE_FRAME_COUNT, FRAME_PROFILE_ROOT_SCOPE_NAME};
pub use crate::core::compressedtexture::{CompressedTexture, CompressedTextureFormat};
pub use crate::core::image::Image;
pub use crate::core::canvas2d::{Canvas2D, CanvasFillRule, CanvasGradient, CanvasGradientKind, CanvasImageSource, CanvasLineCap, CanvasLineJoin, CanvasMatrix, CanvasPattern, CanvasPatternRepetition, CanvasRadius, CanvasStyle, CanvasTextAlign, CanvasTextBaseline, ImageData, Path2D};
pub use crate::core::inputmanager::{InputManager, KeyCode, MouseButton, TouchPoint};
pub use crate::core::pointercursor::{CursorValue, PointerCursor};
pub use crate::core::textstringtexturecache::TextRaster;
pub use crate::core::textinput::{TextInput, TextInputEvent, TextInputEventKind, TextInputFieldState, TextInputKey};
pub use crate::core::node::nodetree::{ComponentContext, NodeId, NodeTree, TouchKind};
pub use crate::core::node::worldnode::{NodeTransform, WorldNode};
pub use crate::core::scene::{Scene, SceneBase};
pub use crate::core::scene::SceneId;
pub use crate::core::soundeffectpool::SoundEffectPool;
pub use crate::core::soundsystem::{SoundLoadFuture, SoundLoadHandle, SoundRow, SoundSystem};
pub use crate::core::task::{EngineContext, Promise, PromiseResolver, SceneContext, TaskHandle};
pub use crate::core::timemanager::TimeManager;
pub use crate::core::tween::{easing_function, Tween, TweenId, TweenProperty, TweenValue, TweenValues};
pub use crate::core::viewmanager::{ViewManager, ViewScaleMode};
pub use crate::effect::particlesystem::ParticleSystem;
pub use crate::effect::screeneffect::{ScreenEffect, ScreenEffectRegion, ScreenEffectType, SCREEN_EFFECT_PARAMETER_NAMES};
pub use crate::effect::shadersprite::{ShaderSprite, ShaderSpriteEffect};
pub use crate::effect::trailrenderer::TrailRenderer;
pub use crate::graphics3d::ambientocclusioneffect::AmbientOcclusionEffect;
pub use crate::graphics3d::bloomeffect::BloomEffect;
pub use crate::graphics3d::legacylitmaterial::LegacyLitMaterial;
pub use crate::graphics3d::litmaterial::{ImageDescription, ImageDescriptionLoadFuture, ImageDescriptionOptions, ImageSource, LitMaterial, LitMaterialOptions, MaterialDescription};
pub use crate::graphics3d::skinmaterial::{SkinMaterial, SkinMaterialOptions};
pub use crate::graphics3d::material::Material;
pub use crate::graphics3d::unlitmaterial::{UnlitMaterial, UnlitMaterialOptions};
pub use crate::graphics3d::materialbase::{CullMode, IndirectSource, MaterialBase, MeshMaterial};
pub use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation, StencilState};
pub use crate::graphics3d::texturestreaming::TextureStreaming;
pub use crate::graphics3d::shader::{IndirectMode, Shader, ShaderComposeFunction, ShaderDescription, ShaderLibrary, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShaderSampler, SHADER_MAXIMUM_SAMPLERS};
pub use crate::graphics3d::environmentmap::{EnvironmentMap, EnvironmentMapOptions, EnvironmentSource};
pub use crate::graphics3d::hdrimage::HdrImage;
pub use crate::graphics3d::lightprobegroup::{LightProbeGroup, LightProbeGroupOptions};
pub use crate::graphics3d::probecapture::ProbeCaptureView;
pub use crate::graphics3d::reflectionprobe::{ReflectionProbe, ReflectionProbeDebugArrays, ReflectionProbeGroup, ReflectionProbeOptions, ReflectionProbeRefresh};
pub use crate::graphics3d::proceduralsky::{ProceduralSky, ProceduralSkySun};
pub use crate::graphics3d::sphericalharmonics::{SphericalHarmonics, SPHERICAL_HARMONICS_COEFFICIENT_COUNT};
pub use crate::graphics3d::lightbakescene::{LightBakeLightOptions, LightBakeMaterial, LightBakeModel, LightBakeObjectOptions, LightBakeProbeOptions, LightBakeScene, LightBakeSettings};
pub use crate::graphics3d::lightenvironment::{LightBakeMode, LightEnvironment, LightFog, ToonPointLight, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS};
pub use crate::graphics3d::hairshadow::HairShadowSettings;
pub use crate::graphics3d::lightmap::{Lightmap, LightmapBake};
pub use crate::graphics3d::shaderprogramcache::{ShaderPendingBuild, ShaderProgramCache, ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmGroup, ShaderProgramPrewarmSource, SHADER_PREWARM_FINISH_PER_STEP, SHADER_PREWARM_TIME_BUDGET};
pub use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
pub use crate::graphics3d::shadowmap::{CharacterShadowBounds, ShadowAtlas, ShadowAtlasLight, ShadowAtlasLightSource, ShadowAtlasTile, ShadowMap, ShadowUpdateMode, DEFAULT_SHADOW_ATLAS_RESOLUTION, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS, SHADOW_ATLAS_MAXIMUM_LIGHTS, SHADOW_PCSS_GLSL, read_point_light_shadow_far, read_point_light_shadow_near, read_shadow_filter_radius, read_shadow_filter_settings};
pub use crate::graphics3d::skinnedmodel::{AnimationClip, AnimationInterpolation, AnimationPath, Drawable, MeshDescription, MorphTarget, Skin, SkinnedModel, SkinnedModelNode, MORPH_TARGET_MAXIMUM};
pub use crate::graphics3d::skinnedmodelasset::{SkinnedModelAsset, SkinnedModelAssetContent};
pub use crate::graphics3d::skinnedmodelmesh::{DrawableKey3D, DrawableOptions3D};
pub use crate::graphics3d::skinnedmodelrenderer::{SkinnedModelRenderer, MORPH_GLSL};
pub use crate::graphics3d::jointblock::{JOINT_BLOCK_GLSL, JOINT_BLOCK_MAXIMUM};
pub use crate::graphics3d::subsurfacescatteringeffect::SubsurfaceScatteringEffect;
pub use crate::graphics3d::subsurfacescatteringpass::SubsurfaceScatteringSettings;
pub use crate::graphics3d::toon::glbmeshreader::{adjust_bones, read_animation_swing, read_glb_arrays, read_glb_arrays_with_mtoon, read_glb_arrays_with_options, read_glb_node_arrays, read_glb_node_arrays_with_mtoon, read_glb_node_arrays_with_options, read_glb_node_infos, write_skin_pose, BoneModifier, BoneModifyMode, ToonAnimation, ToonAnimationChannel, ToonChannelPath, ToonGlbReadOptions, ToonNodeInfo, ToonOutlineOptions, ToonPartArrays, ToonPoseAdjust, ToonPoseBlend, ToonSkeleton, ToonSkeletonNode, ToonSwingScales, ToonVertexColorChannel, ToonVertexColorUsage};
pub use crate::graphics3d::toon::meshbuilder::{create_box_geometry, create_capsule_geometry, create_cylinder_geometry, create_doorway_geometry, create_lathe_geometry, create_octahedron_geometry, create_part_matrix, create_prism_geometry, create_pyramid_geometry, create_rounded_box_geometry, create_sphere_geometry, create_stairs_geometry, create_torus_geometry, create_wedge_geometry, read_color_values, MeshBuilder, ToonGeometry, ToonMeshArrays, ToonPartOptions, ToonQuad, DEFAULT_OUTLINE_WIDTH, SKIN_FLOAT_COUNT, VERTEX_FLOAT_COUNT};
pub use crate::graphics3d::postprocessstack::{read_cube_color_lookup, read_strip_color_lookup, AfterPostProcessCallback, AmbientOcclusionSettings, CapsuleOcclusion, ColorLookup, ColorLookupStripPixels, DepthRimSettings, GlareSettings, OcclusionCapsule, PostProcessStack, PostProcessStackOptions, PostProcessStackPrewarmOptions, ToneMapping};
pub use crate::graphics3d::toon::toonpostprocess::ToonPostProcess;
pub use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonFrameStatistics, ToonInstance, ToonProgramPrewarm, ToonProgramPrewarmOptions, ToonRenderer, TOON_ATTRIBUTE_LOCATIONS, TOON_INSTANCE_FLOAT_COUNT, TOON_MAXIMUM_JOINTS, TOON_MAXIMUM_MORPH_TARGETS};
pub use crate::misc::beepplayer::{BeepPlayer, BeepTone, BeepWaveform};
pub use crate::misc::camera2d::Camera2D;
pub use crate::misc::cameragestures::CameraGestures;
pub use crate::misc::collision2d::{CircleOverlapPush, Collision2D};
pub use crate::misc::dialogue::{DialogueCurrent, DialogueEntry, DialogueOption, DialogueRunner, DialogueScriptParser};
pub use crate::misc::floatingtext::{FloatingText, FloatingTextOptions};
pub use crate::misc::focusnavigator::{FocusNavigator, FocusNavigatorOptions};
pub use crate::misc::frameprobe::FrameProbe;
pub use crate::misc::grid::{Grid, GridCell};
pub use crate::misc::imagescroller::ImageScroller;
pub use crate::misc::localization::{Localization, LocalizationTable, LocalizationValue};
pub use crate::misc::localstorage::LocalStorage;
pub use crate::misc::nodelayout::{NodeLayout, NodeLayoutFanOptions};
pub use crate::misc::pathfinder::PathFinder;
pub use crate::misc::persistedstore::{PersistedStore, PersistedStoreSubscription};
pub use crate::misc::savegamemanager::{calculate_crc32, SaveGameError, SaveGameLoadResult, SaveGameManager, SaveSlotInfo, SaveSlotOptions};
pub use crate::misc::savestorage::{LocalSaveStorage, MemorySaveStorage, SaveCloudProvider, SaveStorage};
pub use crate::misc::platformerbody::PlatformerBody;
pub use crate::misc::pointergesture::{PointerGesture, PointerGestureOptions};
pub use crate::misc::shaker::{Shaker, ShakerOptions};
pub use crate::misc::spriteanimator::{SpriteAnimator, SpriteAnimatorPlayOptions};
pub use crate::misc::steering2d::Steering2D;
pub use crate::misc::toucheffect::{TouchEffect, TouchParticle};
pub use crate::misc::typewriter::{Typewriter, TypewriterOptions, TypewriterTarget};
pub use crate::misc::virtualpad::{VirtualPad, VirtualPadState};
pub use crate::resource::audioasset::{AudioAsset, AudioLoadFuture, AudioLoadHandle, AudioLoadType, AUTOMATIC_STREAMING_BYTE_THRESHOLD};
pub use crate::resource::blobasset::BlobAsset;
pub use crate::resource::fontasset::{FontAsset, FontLoadFuture, FontLoadHandle};
pub use crate::resource::imageasset::{ImageAsset, ImageReadyFuture, ImageReadyHandler};
pub use crate::resource::textasset::{JsonAsset, TextAsset};
pub use crate::ui::buttonmotion::{set_button_motion_area, shake_button, ButtonLitHandler, ButtonMotion, ButtonMotionArea, ButtonMotionStyle};
pub use crate::ui::popupmotion::{PopupMotion, PopupMotionEvent, PopupMotionOptions, PopupMotionState};
pub use crate::ui::toastmotion::{read_toast_seconds, ToastApplyText, ToastMotion, ToastPhase};
pub use crate::ui::touchrecognizer::TouchRecognizer;
pub use crate::ui::uibutton::{ButtonState, UIButton, UIButtonEvent};
pub use crate::ui::uichart::{UIBarChart, UILineChart};
pub use crate::ui::uicontextmenu::{UIContextMenu, UIContextMenuHandler, UIContextMenuItem, UIContextMenuOptions};
pub use crate::ui::uicontrol::UIControl;
pub use crate::ui::uidialog::{UIDialog, UIDialogHandler, UIDialogOptions, UIDialogShowOptions};
pub use crate::ui::uidraggable::{UIDraggable, UIDraggableEvent, UIDraggablePositionEvent};
pub use crate::ui::uidropdown::{UIDropdown, UIDropdownEvent, UIDropdownOptions};
pub use crate::ui::uihitarea::UIHitArea;
pub use crate::ui::uiimageview::UIImageView;
pub use crate::ui::uiinputfield::{TextEditBuffer, TextEditKind, UIInputField, UIInputFieldEvent, UIInputFieldMenuAction};
pub use crate::ui::uilabel::UILabel;
pub use crate::ui::uilistview::{UIListView, UIListViewBindItemEvent, UIListViewCreateItemEvent, UIListViewReachEndEvent};
pub use crate::ui::uiprogressview::{ProgressDirection, UIProgressView};
pub use crate::ui::uiprogressring::UIProgressRing;
pub use crate::ui::uiscrollbar::{ScrollBarAxis, UIScrollBar};
pub use crate::ui::uiscrollview::{ScrollMode, UIScrollView};
pub use crate::ui::uislider::{UISlider, UISliderEvent};
pub use crate::ui::uisnapscrollview::UISnapScrollView;
pub use crate::ui::uispinner::{UISpinner, UISpinnerOptions};
pub use crate::ui::uitoast::{UIToast, UIToastOptions};
pub use crate::ui::uitogglebutton::{UIToggleButton, UIToggleButtonEvent};
pub use crate::ui::uiview::UIView;
pub use crate::animation::action::{Action, ActionCallbacks};
pub use crate::animation::animator::{AnimationCondition, AnimationConditionMode, AnimationState, AnimationTransition, Animator, AnimatorParameter};
pub use crate::animation::timeline::{compose_timeline_color, create_bezier_easing, find_timeline_property_definition, parse_timeline_color, resolve_timeline_easing, Timeline, TimelineCompleteHandler, TimelineEasing, TimelineEventHandler, TimelineExternalProperty, TimelineKey, TimelineMarker, TimelineMarkerHandler, TimelineNodeDescription, TimelinePropertyDefinition, TimelinePropertyKind, TimelinePropertyTarget, TimelineSound, TimelineSpriteFrameGrid, TimelineTarget, TimelineTargetResolver, TimelineValue, TIMELINE_EASING_NAMES, TIMELINE_NODE_DEFAULTS, TIMELINE_PROPERTY_DEFINITIONS};
pub use crate::effect::heathazeeffect::HeatHazeEffect;
pub use crate::game::gamescene::GameSceneBase;
pub use crate::misc::indicator::Indicator;
pub use crate::misc::visual::Visual;
pub use crate::resource::bunchasset::BunchAsset;
pub use crate::resource::visualasset::VisualAsset;
pub use crate::web::websocketclient::{WebSocketClient, WebSocketReceiveEvent};
pub use crate::ui::uidocument::{UIDocument, UIDocumentLoadContext, UIDocumentSaveContext, UIDOCUMENT_VERSION};
pub use crate::effect::particlesystem::{ParticleEmitterShape, ParticleRenderShape};
pub use crate::core::component::text::TextWrapMode;
pub use crate::core::inputmanager::{InputDevice, TouchPhase};
pub use crate::core::inputactions::{InputActionSource, InputActions};
pub use crate::core::gamepadmanager::{read_gamepad_kind, GamepadKind};
pub use crate::graphics3d::camera3d::{Camera3D, ProjectedPoint, ViewRay};
pub use crate::graphics3d::camerashake::{create_offset_view_matrix, CameraShake, CameraShakeOffset, CameraShakeOptions};
pub use crate::graphics3d::lodgroup::{LodFadeMode, LodGroup, LodLevel};
pub use crate::graphics3d::foliagedata::{FoliageArea, FoliageBrush, FoliageChange, FoliageCover, FoliageData, FoliageEntries, FoliageInstance, FoliageLevel, FoliagePlacement, FoliageSurface, FoliageSurfacePoint, FoliageType, FOLIAGE_MAXIMUM_LEVELS, FOLIAGE_MAXIMUM_TYPES};
pub use crate::graphics3d::foliage3d::{Foliage3D, FoliagePart, FoliageRaycastHit, FoliageStatistics, FoliageWind};
pub use crate::graphics3d::foliagegeometry::{create_cross_plane_arrays, create_grass_tuft_arrays, CrossPlaneOptions, GrassTuftOptions};
pub use crate::graphics3d::terrain3d::{Terrain3D, Terrain3DOptions};
pub use crate::graphics3d::terraindata::{TerrainBrush, TerrainData, TerrainDataOptions, TerrainRaycastHit, TerrainRegion, TerrainResizeOptions, TERRAIN_MAXIMUM_LAYERS, TERRAIN_MAXIMUM_RESOLUTION};
pub use crate::graphics3d::terrainlayerset::{TerrainLayer, TerrainLayerImage, TerrainLayerSet, TerrainLayerSetOptions};
pub use crate::graphics3d::terrainmaterial::{TerrainMaterial, TerrainMaterialOptions, TerrainSurfaceMaterial, TerrainToonMaterial, TerrainToonMaterialOptions};
pub use crate::base::aabb2d::AABB2D;
pub use crate::base::aabb3d::AABB3D;
pub use crate::base::dynamictree2d::DynamicTree2D;
pub use crate::base::dynamictree3d::DynamicTree3D;
pub use crate::base::physicsmath2d::{PhysicsMath2D, Rotation2D};
pub use crate::physics2d::body2d::{Body2D, BodyDefinition2D, BodyType2D, MotionLock2D};
pub use crate::physics2d::charactercontroller2d::{CharacterCollision2D, CharacterController2D, CharacterHit2D};
pub use crate::physics2d::geometry2d::{Capsule2D, Circle2D, Polygon2D, Segment2D, ShapeGeometry2D, ShapeType2D, PHYSICS2D_MAXIMUM_POLYGON_VERTICES};
pub use crate::physics2d::joint2d::{DistanceJointDefinition2D, HingeJointDefinition2D, Joint2D, JointType2D, MotorJointDefinition2D, MouseJointDefinition2D, SliderJointDefinition2D, WeldJointDefinition2D, WheelJointDefinition2D};
pub use crate::physics2d::physicsdebugdraw2d::PhysicsDebugDraw2D;
pub use crate::physics2d::physicsid2d::{BodyId2D, JointId2D, ShapeId2D};
pub use crate::physics2d::physicsuserdata2d::PhysicsUserData2D;
pub use crate::physics2d::physicsworld2d::{ClosestPointResult2D, ContactEvent2D, ContactHitEvent2D, PhysicsWorld2D, RayResult2D, SensorEvent2D, ShapeCastResult2D, WorldDefinition2D};
pub use crate::physics2d::rigidbody2d::RigidBody2D;
pub use crate::physics2d::shape2d::{ChainDefinition2D, CollisionFilter2D, QueryFilter2D, Shape2D, ShapeDefinition2D};
pub use crate::physics3d::body3d::{Body3D, BodyDefinition3D, BodyType3D, MotionLock3D};
pub use crate::physics3d::charactercontroller3d::{CharacterCollision3D, CharacterController3D, CharacterHit3D};
pub use crate::physics3d::geometry3d::{Box3D, Capsule3D, ConvexHull3D, HeightField3D, ShapeGeometry3D, ShapeType3D, Sphere3D, TriangleMesh3D, PHYSICS3D_MAXIMUM_HULL_VERTICES};
pub use crate::physics3d::joint3d::{BallJointDefinition3D, DistanceJointDefinition3D, HingeJointDefinition3D, Joint3D, JointType3D, MotorJointDefinition3D, MouseJointDefinition3D, SliderJointDefinition3D, WeldJointDefinition3D, WheelJointDefinition3D};
pub use crate::physics3d::physicsdebugdraw3d::{PhysicsDebugContact3D, PhysicsDebugDraw3D, PhysicsDebugLine3D};
pub use crate::physics3d::physicsid3d::{BodyId3D, JointId3D, ShapeId3D};
pub use crate::physics3d::physicsmath3d::{InertiaTensor3D, PhysicsMath3D};
pub use crate::physics3d::physicsuserdata3d::PhysicsUserData3D;
pub use crate::physics3d::physicsworld3d::{ClosestPointResult3D, ContactEvent3D, ContactHitEvent3D, PhysicsWorld3D, RayResult3D, SensorEvent3D, ShapeCastResult3D, WorldDefinition3D};
pub use crate::physics3d::shape3d::{CollisionFilter3D, QueryFilter3D, Shape3D, ShapeDefinition3D};
pub use crate::navigation3d::navigationcrowd3d::{NavigationAgent3D, NavigationAgentDefinition3D, NavigationAgentState3D, NavigationCrowd3D};
pub use crate::navigation3d::navigationdebugdraw3d::NavigationDebugDraw3D;
pub use crate::navigation3d::navigationmesh3d::{NavigationLinkDefinition3D, NavigationMesh3D, NavigationMeshBuilder3D};
pub use crate::navigation3d::navigationmeshsource3d::NavigationMeshSource3D;
pub use crate::navigation3d::navigationquery3d::{NavigationEdgeResult3D, NavigationPath3D, NavigationPathPoint3D, NavigationPathStatus3D, NavigationPoint3D, NavigationQueryFilter3D, NavigationRaycastResult3D};
pub use crate::navigation3d::navigationsettings3d::{NavigationArea3D, NavigationMeshSettings3D, NAVIGATION3D_MAXIMUM_AREAS};
pub use crate::scenecollision3d::scenenavigation3d::SceneNavigation3D;
pub use crate::scenecollision3d::scenephysics3d::ScenePhysics3D;
pub use crate::graphics3d::drawqueue3d::{DrawPassCallback3D, DrawQueue3D, DrawStage3D, ShadowCasterCallback3D, ShadowCasterOptions};
pub use crate::graphics3d::toon::toondrawqueue::ToonDrawQueue;
pub use crate::graphics3d::toon::toonview3d::{ToonView3D, ToonViewDrawCallback, ToonViewFallbackDrawCallback, ToonViewOutput};
pub use crate::graphics3d::scene3d::{Scene3D, Scene3DLoadHandle, Scene3DOptions, SceneModelWarning3D, SceneObject3D, SceneRaycastFilter3D, SceneRaycastHit3D, SceneRaycastOptions3D, SceneReadFile3D, SceneTask3D};
pub use crate::graphics3d::scene3dbounds::SceneBounds3D;
pub use crate::graphics3d::scene3ddocument::SceneSection3D;
pub use crate::graphics3d::sceneerror3d::SceneError3D;
pub use crate::graphics3d::toon::meshbuilder::{blend_sphere_normals, create_faceted_chunk_geometry, ToonMeshPiece, ToonOutlineVertexData};
pub use crate::misc::graphicsqualitygovernor::{GraphicsQuality, GraphicsQualityGovernor};
pub use crate::misc::fixedstepper::FixedStepper;
pub use crate::misc::localstorage::LocalStorageBackend;
pub use crate::resource::assetloader::{AssetLoadFailure, AssetLoader, AssetLoaderCompleteHandler, AssetLoaderLoadFuture, AssetLoaderLoadHandle, AssetLoaderProgressHandler};
pub use crate::misc::loadingprogress::LoadingProgress;
pub use crate::game::gamescene::LoadingDrawer;
pub use crate::misc::buildinfo::{BuildInfo, BuildInfoLoadFuture, BuildInfoLoadHandle};
pub use crate::platform::document::Document;
pub use crate::platform::LocalTime;
pub use crate::platform::service::{PlatformService, PlatformServiceError, PlatformServiceErrorKind, PlatformSignInMode, PlatformUser};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::platform::external::{ExternalPlatform, PlatformAssetFile, PlatformAssetSource, PlatformAudioRenderer, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformTouchPhase, StandardAssetSource};
#[cfg(vanilla_external_platform)]
pub use crate::platform::external::install_external_platform;
// 그래픽 장치. (엔진 밖의 크레이트가 백엔드를 지을 때, 타입이 많아 뿌리에 펼치지 않고 모듈 하나로 둔다)
#[cfg(not(target_arch = "wasm32"))]
pub use crate::core::graphicsdevice;
#[cfg(not(target_arch = "wasm32"))]
pub use crate::core::graphicsdevice::GraphicsDevice;
#[cfg(all(not(target_arch = "wasm32"), not(vanilla_external_platform)))]
pub use crate::platform::desktop::{install_graphics_device, GraphicsDeviceRequest, NativeWindowHandle};
#[cfg(target_os = "windows")]
pub use crate::platform::service::gdk::{GdkPlatformService, GdkPlatformServiceOptions};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::misc::foldersavestorage::FolderSaveStorage;
pub use crate::graphics3d::screenreflection::ScreenReflectionSettings;
pub use crate::graphics3d::screenoutline::{read_jump_flood_steps, LineDrawOptions, LineTarget, OutlinePath, OutlineWidthUnit, ScreenOutline, ScreenOutlineOptions, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
pub use crate::graphics3d::toon::toonscreenoutline::{ToonLineDrawOptions, ToonOutlinePath, ToonOutlineWidthUnit, ToonScreenOutline, TOON_SCREEN_OUTLINE_MAXIMUM_LINE_ID};
pub use crate::graphics3d::toon::toonvfx::{ToonBeamOptions, ToonDecalOptions, ToonFireballOptions, ToonGlintOptions, ToonLightningOptions, ToonParticleOptions, ToonPlumeOptions, ToonRibbonOptions, ToonShockwaveOptions, ToonVfx, ToonVfxCounts, ToonVfxDecalMode, ToonVfxLook, ToonVfxRange, ToonVfxShape, ToonVfxSlot, TOON_VFX_DEFAULT_PARTICLE_CAPACITY, TOON_VFX_MAXIMUM_RAMPS};
pub use crate::ui::uiscale::{UIScale, UIScaleOptions};
pub use crate::ui::uiwindow::{UIWindow, UIWindowBehavior, UIWindowDefaultBehavior, UIWindowEvent, UIWindowParts};
pub use crate::ui::uiwindowlayer::{UIWindowChangeEvent, UIWindowLayer};
pub use crate::ui::uiconfirmwindow::{UIConfirmWindow, UIConfirmWindowOptions};
pub use crate::game::gamescene::{PlayInput, ScreenFadeDarkStarter, ScreenFadeEvent, ScreenFadeHold};
pub use crate::core::viewmanager::SafeAreaInsets;
pub use crate::core::viewmanager::SafeAreaSide;
pub use crate::resource::spriteatlas::{SpriteAtlas, SpriteAtlasLoadFuture, SpriteAtlasLoadHandle};
pub use crate::graphics3d::humanskinrenderer::{HumanSkinRenderer, SKIN_SHADING_EYE, SKIN_SHADING_FACIALHAIR, SKIN_SHADING_FLUID, SKIN_SHADING_HAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_SKIN, SKIN_TEXTURE_UNIT_AUXILIARY, SKIN_TEXTURE_UNIT_DETAILHEIGHT, SKIN_TEXTURE_UNIT_LAYERCOLOR, SKIN_TEXTURE_UNIT_LAYERNORMAL, SKIN_TEXTURE_UNIT_MASKATLAS, SKIN_TEXTURE_UNIT_MICRO, WRINKLE_CHANNEL_COUNT};
pub use crate::animation::action::ActionConditionCallbacks;
pub use crate::graphics3d::renderer3d::{extract_frustum_planes, read_camera_roll, read_frame_camera, read_matrix_determinant, read_outline_vertex_data, read_uv_data, read_view_rotation, FrameCamera3D, FrameStatistics3D, InstanceLayout3D, Renderer3D, ToonInstanceAttribute, ToonInstanceBounds, ToonInstanceBuffer, ToonMesh, ToonMorphTexture, ToonTextureFuture, ToonTextureOptions, ATTRIBUTE_LOCATIONS_3D, TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION, TOON_INSTANCE_LINE_ID_LOCATION, TOON_INSTANCE_LINE_ID_NAME, TOON_INSTANCE_MATRIX_NAME, TOON_INSTANCE_TINT_NAME, TOON_MAXIMUM_INSTANCE_ATTRIBUTES};
pub use crate::graphics3d::toon::toonscreenoutline::{ToonLineTarget, ToonScreenOutlineOptions};
pub use crate::graphics3d::toon::toonrenderer::ToonRendererOptions;
pub use crate::graphics3d::toon::toonvfx::ToonFlashOptions;
pub use crate::graphics3d::toon::toonvfx::ToonRampColor;
pub use crate::web::pane::{Pane, PaneDirection, PaneOptions, PaneResizableEdges, PaneResizeCallback, PaneSize, PaneStyle, PaneStyleOptions, PaneTheme};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::web::pane::{PaneClickCallback, PaneElement};
pub use crate::game::gamescene::{GameScene, PlayInputHandler, ScreenFadeHoldEvent};
pub use crate::ui::autolayout::layoutconstraint::LayoutConstraint;
pub use crate::ui::autolayout::layoutconstraintaxis::LayoutConstraintAxis;
pub use crate::ui::autolayout::layoutexpression::LayoutExpression;
pub use crate::ui::autolayout::layoutpriority::LayoutPriority;
pub use crate::ui::autolayout::layoutrelation::LayoutRelation;
pub use crate::ui::autolayout::layoutsolver::{LayoutError, LayoutSolver};
pub use crate::ui::autolayout::layoutstrength::LayoutStrength;
pub use crate::ui::autolayout::layoutterm::LayoutTerm;
pub use crate::ui::autolayout::layoutvariable::{LayoutVariable, LayoutVariableEvent};
pub use crate::ui::uinode::{LayoutMargins, UINode, NO_INTRINSIC_METRIC};
pub use crate::ui::uiscene::{UIScene, UISceneBase};
pub use crate::ui::buttonmotion::attach_button_motion;
pub use crate::ui::toastmotion::attach_toast_motion;
pub use crate::misc::devtools::DevTools;
pub use crate::core::component::text::{count_graphemes, split_graphemes, split_words, TextWrappedSize};
pub use crate::core::graphic::{detect_text_direction, TextDirection, TextRenderMode};
pub use crate::core::textshaping::{FontFaceDescriptors, ShapingDirection};
pub use crate::core::textstringtexturecache::TextMetrics;
pub use crate::misc::dynamicfont::{DynamicFont, GlyphInfo};
pub use crate::misc::languagepack;
pub use crate::misc::languagepack::{LanguageEntry, LanguageLoadFuture, LanguageLoadHandle, LanguageLoadedAsyncHandler};
pub use crate::misc::uifont;
pub use crate::misc::uifont::{UiFontLoadFuture, UiFontLoadHandle, UiFontOptions, UiFontTextLoadFuture, UiFontTextLoadHandle};
pub use crate::core::soundsystem::{read_sound_system, set_sound_system};
pub use crate::base::platform::{LoadedFile, ResourceUsage};
pub use crate::base::identifier::Identifier;
pub use crate::core::engine::FrameCaptureHandler;
pub use crate::base::fsm::StateChangeRequester;
pub use crate::graphics3d::fbxloader::{FbxLoadFuture, FbxLoadHandle};
pub use crate::graphics3d::litmaterial::ImageDescriptionLoadHandle;
pub use crate::graphics3d::skinnedmodel::{AnimationLoadFuture, AnimationLoadHandle, SkinnedModelLoadHandle, SkinnedVertexAttribute, SkinnedVertexLayout};
pub use crate::graphics3d::multilevelbloomeffect::MultiLevelBloomEffect;
pub use crate::graphics3d::toon::toonpostprocess::{ToonAfterPostProcessCallback, ToonAmbientOcclusion, ToonCapsule, ToonCapsuleOcclusion, ToonColorLookup, ToonGlare, ToonPostProcessOptions, ToonPostProcessPrewarmOptions, ToonStripPixels, ToonToneMapping};
pub use crate::graphics3d::toon::toonvfx::ToonBlobShadowOptions;
pub use crate::base::identifier::create_guid;
pub use crate::core::component::text::slice_graphemes;
pub use crate::core::graphic::ImageSmoothingQuality;
pub use crate::graphics3d::toon::toonlightset::{ToonLightSet, TOON_MAXIMUM_POINT_LIGHTS};
pub use crate::graphics3d::toon::toonlightresponse::{ToonBacklight, ToonLightColorUsage, ToonLightColorUsageAmount, ToonLightModel, ToonLightResponse, ToonRampTextureOptions, ToonRimLight, ToonRimShade, ToonShade, ToonShadeRamp, ToonShadeRimLight, ToonSpecular, ToonSpecularRamp, TOON_MAXIMUM_BAND_STEPS, TOON_MAXIMUM_SPECULAR_RAMP_STEPS};
pub use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonBufferUsage, ToonDissolveMode, ToonHairTangentAxis, ToonMatcapBlend, ToonOutlineBaseColorMode, ToonShadeColorBlend, ToonSunDirectionBlend, ToonSunDirectionSpace, ToonVertexDetailChannel, ToonInstanceLayout, ToonMaterial, ToonMaterialChunks};
pub use crate::graphics3d::toon::toonuvmotion::ToonUvMotion;
pub use crate::graphics3d::toon::toonrenderer::{compose_toon_program_sources, compose_toon_program_sources_with_depth_features, compose_toon_program_sources_with_enabled_features, compose_toon_program_sources_with_outline_features, compose_toon_program_sources_with_lod_fade, read_toon_solid_sampler_count, read_toon_solid_sampler_count_with_enabled_features, create_reflection_matrix, is_sphere_in_frustum, read_instance_buffer_sphere, ToonBeforeDrawCallback, ToonFrameCamera, ToonProgramKind, ToonProgramSources, TOON_MAXIMUM_MATERIAL_TEXTURES, TOON_MAXIMUM_SOLID_SAMPLERS, TOON_MORPH_GLSL};
pub use crate::graphics3d::toon::toondrawqueue::{ToonDrawStage, ToonPassCallback};
pub use crate::graphics3d::toon::meshbuilder::{ToonMaterialRange, ToonRangeDrawOptions};
pub use crate::graphics3d::toon::mtoonmaterial::{MtoonDescription, MtoonMaterialRange, MtoonMeshArrays, MtoonOutlineWidthMode, MtoonPartArrays, MtoonRangeDrawOptions, MtoonTexture, MtoonUvMotion};
pub use crate::graphics3d::toon::mtoonmaterialset::MtoonMaterialSet;
pub use crate::graphics3d::toon::glbmeshreader::{decode_glb_image, read_glb_images, ToonGlbImage};
