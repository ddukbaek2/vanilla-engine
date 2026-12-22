//==============================================================================
//! 툰 후처리의 옛 이름. (vanilla.js graphics3d/toon/toonpostprocess.js, graphics3d::postprocessstack 의 PostProcessStack 과 딸린 타입을 옛 이름으로 낸다)
//! - 옛 이름은 새 이름과 같은 타입이다. (함수, 칸, 열거 값이 모두 같다)
//! - read_cube_color_lookup, read_strip_color_lookup 은 이름이 그대로라 같은 함수를 낸다.
//! - 이 모듈 길로 부르던 코드가 그대로 돌게 남겨 둔다. 새 코드는 PostProcessStack, PostProcessStackOptions, PostProcessStackPrewarmOptions, AfterPostProcessCallback,
//!   ToneMapping, ColorLookup, ColorLookupStripPixels, GlareSettings, AmbientOcclusionSettings, OcclusionCapsule, CapsuleOcclusion 을 쓴다.
//! - 열거 ToonToneMapping, ToonStripPixels 는 새 열거를 옛 이름으로 다시 낸 것이라 `use 옛 이름::값` 꼴로 값을 가져와도 그대로 된다.
//!
//! # 예제
//! 옛 모듈 길에서 옛 이름 열거의 값을 가져와 톤매핑 곡선 고르기
//! ```rust
//! use vanilla::graphics3d::toon::toonpostprocess::ToonToneMapping::{self, Aces};
//! use vanilla::ToneMapping;
//!
//! let tone_mapping: ToonToneMapping = Aces;
//! assert_eq!(tone_mapping, ToneMapping::Aces);
//! ```
//==============================================================================
use crate::graphics3d::postprocessstack::{AfterPostProcessCallback, AmbientOcclusionSettings, CapsuleOcclusion, ColorLookup, GlareSettings, OcclusionCapsule, PostProcessStack, PostProcessStackOptions, PostProcessStackPrewarmOptions};
pub use crate::graphics3d::postprocessstack::{read_cube_color_lookup, read_strip_color_lookup};

//==============================================================================
/// 툰 후처리. (옛 이름, PostProcessStack 과 같은 타입)
///
/// # 예제
/// 옛 이름으로 실수 판을 쓸 수 있는지 보기
/// ```rust,no_run
/// use vanilla::{GlContext, PostProcessStack, ToonPostProcess};
///
/// fn is_float_color_supported(gl: &GlContext) -> bool {
/// 	ToonPostProcess::is_float_color_supported(gl) == PostProcessStack::is_float_color_supported(gl)
/// }
/// ```
//==============================================================================
pub type ToonPostProcess = PostProcessStack;

//==============================================================================
/// 툰 후처리 생성 옵션. (옛 이름, PostProcessStackOptions 와 같은 타입)
///
/// # 예제
/// 옛 이름으로 옵션 짓기
/// ```rust
/// use vanilla::{PostProcessStackOptions, ToonPostProcessOptions};
///
/// let options: PostProcessStackOptions = ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() };
/// assert_eq!(options.sample_count, 4);
/// ```
//==============================================================================
pub type ToonPostProcessOptions = PostProcessStackOptions;

//==============================================================================
/// 툰 후처리 미리 짓기 옵션. (옛 이름, PostProcessStackPrewarmOptions 와 같은 타입)
//==============================================================================
pub type ToonPostProcessPrewarmOptions = PostProcessStackPrewarmOptions;

//==============================================================================
/// 후처리 뒤 그리기 콜백. (옛 이름, AfterPostProcessCallback 과 같은 타입)
//==============================================================================
pub type ToonAfterPostProcessCallback = AfterPostProcessCallback;

//==============================================================================
/// 톤 매핑 곡선. (옛 이름, ToneMapping 을 다시 낸 같은 열거)
//==============================================================================
pub use crate::graphics3d::postprocessstack::ToneMapping as ToonToneMapping;

//==============================================================================
/// 색 표. (옛 이름, ColorLookup 과 같은 타입)
//==============================================================================
pub type ToonColorLookup = ColorLookup;

//==============================================================================
/// 띠 그림의 화소. (옛 이름, ColorLookupStripPixels 를 다시 낸 같은 열거)
//==============================================================================
pub use crate::graphics3d::postprocessstack::ColorLookupStripPixels as ToonStripPixels;

//==============================================================================
/// 글레어 설정. (옛 이름, GlareSettings 와 같은 타입)
//==============================================================================
pub type ToonGlare = GlareSettings;

//==============================================================================
/// 모서리 어둠 설정. (옛 이름, AmbientOcclusionSettings 와 같은 타입)
//==============================================================================
pub type ToonAmbientOcclusion = AmbientOcclusionSettings;

//==============================================================================
/// 가림 캡슐 하나. (옛 이름, OcclusionCapsule 과 같은 타입)
//==============================================================================
pub type ToonCapsule = OcclusionCapsule;

//==============================================================================
/// 캐릭터 캡슐 가림 설정. (옛 이름, CapsuleOcclusion 과 같은 타입)
//==============================================================================
pub type ToonCapsuleOcclusion = CapsuleOcclusion;
