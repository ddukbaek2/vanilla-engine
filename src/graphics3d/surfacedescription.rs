//==============================================================================
//! 모형 파일 재질의 면과 알파 풀이. (안쪽용, 원본 src/graphics3d/surfacedescription.js, 스킨 모형의 LitMaterial 과 정적 GLB 읽기가 같은 뜻으로 읽게 나눠 쓴다)
//! - <https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#alpha-coverage> , #double-sided , #reference-material
//==============================================================================
use serde_json::Value;
use crate::graphics3d::materialbase::CullMode;

//==============================================================================
/// 면과 알파 서술. (원본의 { isDoubleSided, alphaMode, alphaCutoff, opacity }, MaterialDescription 의 같은 이름 칸)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct SurfaceDescription<'a> {
	/// 뒷면도 그리는지.
	pub(crate) is_double_sided: bool,
	/// glTF 의 alphaMode. (None 이면 엔진의 규칙)
	pub(crate) alpha_mode: Option<&'a str>,
	/// MASK 의 문턱.
	pub(crate) alpha_cutoff: f64,
	/// 바탕색의 알파.
	pub(crate) opacity: f64,
}

//==============================================================================
/// 풀어 낸 그리기 값. (원본 resolveSurfaceDescription 의 결과)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResolvedSurface {
	/// 면 버리기.
	pub(crate) cull_mode: CullMode,
	/// 텍스처와 꼭짓점 색의 알파를 읽지 않는지.
	pub(crate) is_alpha_ignored: bool,
	/// 알파 시험 문턱. (0 이면 끔)
	pub(crate) alpha_cutoff: f64,
	/// 문턱과 견줄 때만 곱하는 불투명도.
	pub(crate) mask_opacity: f64,
	/// 비치는 불투명도.
	pub(crate) opacity: f64,
	/// 불투명도가 1 이어도 비치는 것인지.
	pub(crate) is_blended: bool,
}

//==============================================================================
/// glTF 재질의 면과 알파 칸 읽기. (원본 readGltfSurfaceDescription, 없는 칸은 명세의 처음 값: 한 면, OPAQUE, 문턱 0.5, 바탕색의 알파 1, 재질을 주지 않은 프리미티브는 Null)
//==============================================================================
pub(crate) fn read_gltf_surface_description(material: &Value) -> SurfaceDescription<'_> {
	SurfaceDescription {
		is_double_sided: material["doubleSided"].as_bool() == Some(true),
		alpha_mode: Some(material["alphaMode"].as_str().unwrap_or("OPAQUE")),
		alpha_cutoff: material["alphaCutoff"].as_f64().unwrap_or(0.5),
		opacity: material["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap_or(1.0),
	}
}

//==============================================================================
/// 면과 알파 서술을 그리기 값으로 풀기. (원본 resolveSurfaceDescription)
/// - OPAQUE 는 알파를 읽지 않는다. MASK 는 알파(바탕색의 알파 x 텍스처의 알파 x 꼭짓점 색의 알파)가 문턱 이상이면 불투명, 아니면 버린다. 문턱 0 은 모두 남으니 OPAQUE 와 같고 1 을 넘으면 모두 버린다. BLEND 는 비치는 것이다.
/// - alpha_mode 가 None 이거나 모르는 글이면 엔진의 규칙이다. (불투명도가 1 보다 작으면 비치는 것)
//==============================================================================
pub(crate) fn resolve_surface_description(description: SurfaceDescription) -> ResolvedSurface {
	let surface = ResolvedSurface { cull_mode: if description.is_double_sided { CullMode::Off } else { CullMode::Back }, is_alpha_ignored: false, alpha_cutoff: 0.0, mask_opacity: 1.0, opacity: 1.0, is_blended: false };
	match description.alpha_mode {
		Some("OPAQUE") => {
			ResolvedSurface { is_alpha_ignored: true, ..surface }
		}
		Some("MASK") if description.alpha_cutoff <= 0.0 => {
			ResolvedSurface { is_alpha_ignored: true, ..surface }
		}
		Some("MASK") => {
			ResolvedSurface { alpha_cutoff: description.alpha_cutoff, mask_opacity: if description.alpha_cutoff > 1.0 { 0.0 } else { description.opacity }, ..surface }
		}
		Some("BLEND") => {
			ResolvedSurface { opacity: description.opacity, is_blended: true, ..surface }
		}
		_ => {
			ResolvedSurface { opacity: description.opacity, ..surface }
		}
	}
}
