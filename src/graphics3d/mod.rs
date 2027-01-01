//==============================================================================
//! 3D 그래픽. (원본 src/graphics3d, WebGL2 3D 스택)
//! - 원본과 같이 2D Graphic 과 GL 컨텍스트 하나를 같이 쓴다. GL 객체를 만들거나 그리는 함수는 원본의 webGL2RenderingContext
//!   멤버 대신 gl: &GlContext 를 받는다. (Graphic.get_gl() 로 꺼낸다. ShaderProgram 과 같은 꼴)
//! - 3D 를 그리기 전에 graphic.flush_batch() 로 모아 둔 2D 를 내보내고, 다 그린 뒤 graphic.restore_render_state() 로
//!   2D 프로그램, 버텍스 어레이, 뷰포트, 블렌드, 깊이 상태를 되돌린다.
//! - 파일 하나가 원본 파일 하나다. fullscreenpass.js 는 core::fullscreenpass 에 있고 여기서 다시 내보낸다.
//!   원본에서 옮기지 않은 것: webgl2.js 와 gl2d.js(죽은 코드, 원본은 src/deprecated 로 옮겼다).
//!
//! # 예제
//! 2D 를 내보내고 3D 모델을 그린 뒤 2D 상태 되돌리기
//! ```rust,no_run
//! use vanilla::{Graphic, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3};
//!
//! fn draw_3d(graphic: &mut Graphic, skinned_model_renderer: &SkinnedModelRenderer, skinned_model: &mut SkinnedModel, view_projection_matrix: &Matrix4, camera_position: Vector3) {
//! 	graphic.flush_batch();
//! 	let model_matrix = Matrix4::create_identity();
//! 	skinned_model_renderer.draw(graphic.get_gl(), skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
//! 	graphic.restore_render_state();
//! }
//! ```
//==============================================================================
pub mod ambientocclusioneffect;
pub mod bloomeffect;
pub(crate) mod cubemapfilter;
pub(crate) mod cubicspline;
pub(crate) mod environmentlight;
pub mod environmentmap;
mod fbxblendshape;
pub mod fbxloader;
mod fbxpivot;
mod fbxproperty;
mod fbxtext;
mod textureimage;
pub mod hairshadow;
pub mod hdrimage;
pub mod jointblock;
pub mod drawqueue3d;
pub mod lightbakescene;
pub mod lightenvironment;
pub mod lightmap;
pub(crate) mod litshader;
pub mod legacylitmaterial;
pub(crate) mod legacylitshader;
pub mod litmaterial;
pub mod material;
pub mod materialbase;
pub(crate) mod meshshaders;
pub(crate) mod modelfilecheck;
pub(crate) mod pointlightlist;
pub mod postprocessstack;
pub mod lightprobegroup;
pub mod probecapture;
pub mod proceduralsky;
pub mod reflectionprobe;
pub mod renderer3d;
pub mod rendertarget;
pub mod scene3d;
pub mod scene3dbounds;
pub mod scene3ddocument;
mod scene3dfbx;
mod scene3dfoliage;
mod scene3dlightbake;
mod scene3draycast;
mod scene3dterrain;
pub mod sceneerror3d;
pub(crate) mod scene3dsettings;
pub mod screenoutline;
pub(crate) mod screenreflection;
pub mod shader;
pub mod shaderprogramcache;
pub mod shadowmap;
mod drawrenderstate;
mod shadowregion;
mod surfacedescription;
mod surfacefield;
pub mod skinnedmodel;
pub(crate) mod skyrenderer;
pub mod sphericalharmonics;
pub mod stencilstate;
pub mod skinnedmodelasset;
pub mod skinmaterial;
pub mod skinnedmodelmesh;
pub mod skinnedmodelrenderer;
pub(crate) mod skinshader;
pub mod subsurfacescatteringeffect;
pub(crate) mod subsurfacescatteringpass;
pub(crate) mod texturequality;
pub mod texturestreaming;
#[cfg(all(test, target_os = "macos"))]
mod texturestreamingtests;
pub mod toon;
pub mod unlitmaterial;

// 풀스크린 패스는 core 의 것을 쓴다. (원본 fullscreenpass.js, ScreenEffect 와 같이 쓰는 부품)
pub use crate::core::fullscreenpass;

/// GL 객체 타입. (core::graphic 에 없는 프레임버퍼와 렌더버퍼)
pub type GlFramebuffer = <glow::Context as glow::HasContext>::Framebuffer;
/// GL 렌더버퍼 핸들. (glow::Context 의 Renderbuffer, 렌더 타겟의 깊이 버퍼 같은 것)
pub type GlRenderbuffer = <glow::Context as glow::HasContext>::Renderbuffer;
pub mod camera3d;
pub mod camerashake;
pub mod humanskinrenderer;
pub mod lodgroup;
pub mod foliage3d;
pub mod foliagedata;
pub mod foliagegeometry;
pub mod terrain3d;
pub mod terraindata;
pub mod terrainlayerset;
pub mod terrainmaterial;

// 지금 묶인 GL 객체 읽기. (앞의 것을 돌려 놓을 때, 원본 getParameter(..._BINDING). 웹에서 null 을 먼저 가리는 까닭은 core::graphic::is_gl_binding_present 머리말)
pub(crate) use crate::core::graphic::{read_framebuffer_binding, read_program_binding, read_texture_binding, read_vertex_array_binding};
pub mod multilevelbloomeffect;
#[cfg(all(test, target_os = "macos"))]
mod ambientocclusioncolortests;
#[cfg(all(test, target_os = "macos"))]
mod depthrimtests;
#[cfg(all(test, target_os = "macos"))]
mod linesurfacetests;
#[cfg(test)]
mod pointlightlisttests;
#[cfg(all(test, target_os = "macos"))]
mod programsourcehashtests;
#[cfg(all(test, target_os = "macos"))]
mod postprocessalphatests;
#[cfg(all(test, target_os = "macos"))]
mod rendertargetimagetests;
#[cfg(all(test, target_os = "macos"))]
mod screenreflectiontests;
#[cfg(all(test, target_os = "macos"))]
mod skinmaterialtests;
#[cfg(all(test, target_os = "macos"))]
mod stencilstatetests;
#[cfg(all(test, target_os = "macos"))]
mod surfacefieldtests;
#[cfg(test)]
mod scene3ddocumenttests;
#[cfg(all(test, target_os = "macos"))]
mod scene3dtests;
