//==============================================================================
//! 엔진 본체. (Engine, 매니저, Scene, 노드, Graphic, 컴포넌트)
//==============================================================================
pub mod animation;
pub mod asset;
pub mod audiobus;
pub mod audiomanager;
pub mod audioplayer;
// UI 뒤 흐림 그리개. (Graphic::draw_backdrop_blur 가 쓴다)
pub(crate) mod backdropblurrenderer;
pub(crate) mod browsergraphiclimit;
pub mod colorglyph;
// 색 공간. (3D 빛 셈의 감마와 선형)
pub mod colorspace;
pub mod component;
pub mod engine;
pub mod globalengine;
// 브라우저 화면 글. (엔진이 그리는 질문 창과 문맥 메뉴의 글)
pub mod browseruitext;
pub mod modaldialog;
// 2D 그리기 대상. (원본 브라우저 캔버스와 2D 컨텍스트 자리)
pub mod canvas2d;
pub mod frame;
pub mod fullscreenpass;
pub mod gamepadmanager;
pub mod graphic;
pub mod glcontext;
pub(crate) mod glstatecache;
// 그래픽 장치. (백엔드의 트레이트와 타입, 검사 장치와 빈 장치, 게임은 vanilla::graphicsdevice 로 쓴다)
pub mod graphicsdevice;
pub mod gpumemorytracker;
pub mod frameprofiler;
// GPU 경계의 수 바꾸기. (f64 를 유니폼의 f32 로)
pub(crate) mod gluniform;
// 읽었지만 아직 올리지 않은 그림. (원본 DecodedImageStore, 로딩 화면 동안 Graphic::prepare_loaded_images 가 올린다)
pub(crate) mod decodedimagestore;
// GPU 압축 텍스처. (KTX2 를 읽어 BC, ASTC, ETC2 를 풀지 않고 올린다)
pub mod compressedtexture;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod compressedtexturetests;
// 실행 중 아틀라스. (작은 그림들을 텍스처 몇 장에 모은다, Graphic::set_dynamic_atlas_enabled)
pub(crate) mod dynamicatlas;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod dynamicatlastests;
pub mod image;
pub mod imagetexturecache;
pub mod inputmanager;
pub mod pointercursor;
// 폴리라인 선의 정점 짓기. (Graphic::draw_polyline 이 쓴다)
pub(crate) mod polylinestroke;
pub mod qualitysettings;
// 나중에 지을 수 있는 셰이더 프로그램 적기. (셰이더 적기를 켰을 때만)
pub(crate) mod reachableprogram;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod reachableprogramtests;
// 멀티샘플 표본 수 고르기. (RenderTarget, 화면 판, 품질 설정이 쓴다)
pub(crate) mod samplecount;
pub(crate) mod screenframebuffer;
pub mod reflection;
pub mod node;
pub mod scene;
pub mod shaderprogram;
pub mod shaderwarmer;
pub mod soundeffectpool;
pub mod soundsystem;
pub mod task;
pub mod textinput;
pub mod textstringtexturecache;
pub mod timemanager;
pub mod tween;
pub mod viewmanager;
pub mod inputactions;
pub mod sharedbakecache;
pub mod textshaping;
pub(crate) mod hankerning;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod avifimage;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod maskgamma;
pub(crate) mod analyticrasterizer;
// 거리장 글자의 거리장 만들기. (글 캐시가 쓴다)
pub(crate) mod distancefield;
pub(crate) mod blurshadow;
// 그림의 색 프로필. (데스크탑, 웹은 원본처럼 브라우저가 풀고 색 공간을 바꾼다)
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod colorprofile;
// JPEG 해독기. (데스크탑의 그림 모두와, 웹에서 그 자리에서 푸는 3D 모형의 텍스처)
pub(crate) mod jpegimage;
// 그림 풀기 일꾼 스레드. (데스크탑, 웹은 브라우저가 푼다)
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod imagedecodepool;
