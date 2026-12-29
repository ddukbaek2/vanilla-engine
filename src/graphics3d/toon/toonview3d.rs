//==============================================================================
//! 툰 3D 를 노드 사각형 안에 그리는 컴포넌트. (vanilla.js graphics3d/toon/toonview3d.js 의 ToonView3D)
//! - draw 에서: 노드의 내용 영역(0, 0, 내용 크기)을 지금 변환으로 드로잉 버퍼 픽셀의 사각형으로 옮기고(돌았으면 감싸는 사각형),
//!   Graphic::run_external_pass 로 앞의 2D 묶음을 내보내고 상태 기억을 잊고 깊이를 비운 뒤, 렌더러의 화면 사각형(set_screen_rect)을 걸고 그리기 함수를 부른다.
//!   끝나면 화면 사각형을 풀고 restore_render_state 로 2D 상태를 되돌린다. (그리기 함수가 패닉해도 둘 다 되돌린다)
//! - 렌더러는 처음 그릴 때 짓는다. 셰이더를 짓지 못하는 기기면 다시 짓지 않고 대체 그리기 함수(set_fallback_draw_callback)로 2D 를 그린다.
//!   여러 노드가 렌더러 하나를 함께 쓰려면 set_renderer 로 넣는다.
//! - 카메라(get_camera_mut)의 가로 세로 비는 그릴 때마다 사각형의 비로 맞춘다. 3D 점 위의 2D 표시는 같은 카메라의 project_to_view 로 셈한다.
//! - 깊이 비우기: 부모 Mask 의 자르기 안이면 Adreno 660 함정(Graphic::clear_depth_buffer 머리말)이 있다. 자르기를 거는 쪽이
//!   begin_clip_rect 앞에서 clear_depth_buffer 를 부르고 이 컴포넌트는 set_depth_cleared(false) 로 둔다.
//! - 그리기 함수: (렌더러, 카메라, 화면 사각형, GL, 출력). 화면 사각형은 지금 프레임 버퍼에서 그릴 사각형(픽셀, 왼쪽 위 원점)이다.
//!   출력(ToonViewOutput)은 지금 묶인 프레임 버퍼(None 이면 기본 프레임 버퍼)와 그 안의 GL 뷰포트([x, y, 너비, 높이], 정수, 왼쪽 아래 원점)다.
//!   보통 ToonDrawQueue 에 담아 queue.draw(gl, renderer, camera) 하거나 begin_frame_with_camera 와 end_frame 사이에 그린다.
//!   ToonPostProcess 를 쓰면 renderer.clear_screen_rect() 를 부르고 실수 렌더 타겟에 그린 뒤 end 에 출력의 프레임 버퍼와 뷰포트를 준다.
//!   (그래야 렌더 스케일, 투명도 층과 상관없이 맞는 자리에 낸다)
//!   후처리 뒤 그리기(ToonPostProcess::add_after_post_process_pass, ToonDrawOptions 의 is_drawn_after_post_process)는 그 end 안에서 끝 화면 판에 그리고 FXAA 와 함께 출력에 내므로
//!   렌더 스케일(set_render_scale), 후처리의 해상도 배율과 상관없이 같은 자리에 맞는다. (2D 자르기의 가위는 판에 걸지 않고 출력에 낼 때 다시 건다)
//! - 렌더 스케일(set_render_scale, 0.05 ~ 4, 기본 1): 1 이 아니면 3D 만 내용 영역의 화면 크기 x 배율의 판(깊이 24, 기본 프레임 버퍼가
//!   멀티샘플이면 표본 4)에 투명하게 비운 뒤 그리고, 2D 그리기 길로 선형 거르기, source-over 로 늘여 얹는다. (UI 는 기기 화소 그대로,
//!   유니티 URP renderScale, 언리얼 화면 비율과 같은 뜻) 판은 제 깊이를 쓰므로 set_depth_cleared(false) 로 앞의 3D 깊이를 이어 쓰던 것은 배율이 1 일 때만 된다.
//!   판은 노드에서 떨어질 때(detach)와 버려질 때(Drop) 지운다.
//! - 전역 알파(노드와 부모의 투명도를 곱한 값)와 이미지 틴트는 기본으로 걸지 않는다. set_alpha_and_tint_following(true) 면 UI 와 함께 사라지고 물든다.
//! - 원본과 다른 것:
//!   - 공유 렌더러는 `Rc<RefCell<ToonRenderer>>` 다. 원본은 객체 참조를 나눠 든다. 그리는 동안 렌더러를 빌려 그리기 함수에 넘긴다.
//!   - 원본 화면 사각형 객체의 outputFramebuffer, outputViewport 는 다섯째 인자 ToonViewOutput 의 output_framebuffer, output_viewport 다.
//==============================================================================
use crate::core::glcontext::GlContext;
use std::cell::{RefCell, RefMut};
use std::rc::{Rc, Weak};


use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::component::{Component, ComponentBase};
use crate::core::graphic::{BlendMode, Graphic, FLOATS_PER_VERTEX};
use crate::core::node::worldnode::NodeTransform;
use crate::core::qualitysettings::QualityItem;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::renderer3d::apply_engine_frame_time;
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use crate::graphics3d::{read_framebuffer_binding, GlFramebuffer};

/// 렌더 스케일 최솟값.
const MINIMUM_RENDER_SCALE: f64 = 0.05;
/// 렌더 스케일 최댓값.
const MAXIMUM_RENDER_SCALE: f64 = 4.0;

//==============================================================================
/// 그리기 함수. (렌더러, 카메라, 화면 사각형, GL, 출력)
//==============================================================================
pub type ToonViewDrawCallback = Box<dyn FnMut(&mut ToonRenderer, &Camera3D, Rect, &GlContext, ToonViewOutput)>;

//==============================================================================
/// 그리기 함수의 출력. (원본 화면 사각형 객체의 outputFramebuffer, outputViewport)
/// - ToonPostProcess::end 처럼 따로 내는 것은 이 둘로 내야 렌더 스케일, 투명도 층과 상관없이 맞는 자리에 낸다.
///
/// # 예제
/// 기본 프레임 버퍼에 그리는 출력
/// ```rust
/// use vanilla::ToonViewOutput;
///
/// let output = ToonViewOutput { output_framebuffer: None, output_viewport: [0, 0, 960, 540] };
/// assert!(output.output_framebuffer.is_none());
/// assert_eq!(output.output_viewport[2], 960);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]

pub struct ToonViewOutput {
	/// 지금 묶인 프레임 버퍼. (None 이면 기본 프레임 버퍼)
	pub output_framebuffer: Option<GlFramebuffer>,
	/// 그 안의 GL 뷰포트. ([x, y, 너비, 높이], 정수 픽셀, 왼쪽 아래 원점)
	pub output_viewport: [i32; 4],
}

//==============================================================================
/// 대체 그리기 함수. (렌더러를 짓지 못한 기기에서 2D 로, 노드 변환이 걸린 Graphic 과 내용 크기)
//==============================================================================
pub type ToonViewFallbackDrawCallback = Box<dyn FnMut(&mut Graphic, Vector2)>;

//==============================================================================
/// 그리는 동안 렌더러를 빌려 들고, 끝나면(패닉해도) 화면 사각형을 푸는 가드.
//==============================================================================
struct ScreenRectGuard<'a> {
	renderer: RefMut<'a, ToonRenderer>,
}

impl Drop for ScreenRectGuard<'_> {
	//==============================================================================
	/// 화면 사각형 풀기.
	//==============================================================================
	fn drop(&mut self) {
		self.renderer.clear_screen_rect();
	}
}

//==============================================================================
/// 툰 3D 를 노드 사각형 안에 그리는 컴포넌트. (머리말 참고)
///
/// # 예제
/// 노드 사각형 안에 툰 3D 장면 그리기
/// ```rust
/// use vanilla::{create_sphere_geometry, Camera3D, GlContext, Matrix4, MeshBuilder, NodeTree, Rect, ToonDrawOptions, ToonDrawQueue, ToonMesh, ToonPartOptions, ToonRenderer, ToonView3D, ToonViewOutput, Vector3};
///
/// let mut node_tree = NodeTree::new();
/// let root_id = node_tree.get_root_id();
/// let view_id = node_tree.create_child(root_id, "view");
/// node_tree[view_id].set_content_size_xy(320.0, 240.0);
/// let view = node_tree[view_id].add_component(ToonView3D::new());
/// view.get_camera_mut().set_perspective(0.8, 0.1, 100.0);
/// view.get_camera_mut().look_at(Vector3::create(0.0, 1.5, 3.0), Vector3::create(0.0, 0.5, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// let mut builder = MeshBuilder::new();
/// builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.5, 0.0), "#f0b080", ToonPartOptions::default());
/// let arrays = builder.read_arrays();
/// let mut mesh: Option<ToonMesh> = None;
/// view.set_draw_callback(Some(Box::new(move |renderer: &mut ToonRenderer, camera: &Camera3D, _screen_rect: Rect, gl: &vanilla::GlContext, _output: ToonViewOutput| {
/// 	if mesh.is_none() {
/// 		mesh = renderer.create_mesh(gl, &arrays);
/// 	}
/// 	if let Some(mesh) = mesh.as_ref() {
/// 		let mut queue = ToonDrawQueue::new();
/// 		queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 		queue.draw(gl, renderer, camera);
/// 	}
/// })));
/// assert!(view.get_renderer().is_none());
/// assert!(view.is_depth_cleared());
/// assert_eq!(view.get_render_scale(), 1.0);
/// ```
/// <!-- image: toon-view.webp -->
//==============================================================================
pub struct ToonView3D {
	component_base: ComponentBase,
	/// 툰 렌더러. (처음 그릴 때 짓거나 set_renderer 로 넣은 것, 여러 노드가 함께 쓸 수 있다)
	renderer: Option<Rc<RefCell<ToonRenderer>>>,
	/// 렌더러를 짓지 못함. (다시 짓지 않음)
	is_renderer_failed: bool,
	/// 렌더러를 스스로 지었는지. (컨텍스트를 잃었다 되살아나면 스스로 지은 것만 다시 짓는다)
	is_renderer_owned: bool,
	/// 렌더러와 배율 판을 지은 때까지 컨텍스트를 잃은 수. (달라졌으면 사라진 것이라 새로 짓는다)
	context_loss_count: u32,
	camera: Camera3D,
	/// 그린 뒤 이 뷰의 카메라가 따라갈 카메라. (Scene3D::attach_to_view 가 씬의 카메라를 건다, 없으면 None)
	followed_camera: Option<Rc<RefCell<Camera3D>>>,
	draw_callback: Option<ToonViewDrawCallback>,
	fallback_draw_callback: Option<ToonViewFallbackDrawCallback>,
	is_depth_cleared: bool,
	/// 스텐실을 쓰는 장면인지. (원본 #isStencilEnabled, 기본 false)
	is_stencil_enabled: bool,
	/// 이번 그리기의 화면 사각형. (드로잉 버퍼 픽셀)
	screen_rect: Rect,
	/// 3D 를 그리는 판의 배율. (1 이면 화면에 바로, 아니면 그 배율의 판에 그려 선형으로 늘여 얹는다)
	render_scale: f64,
	/// 렌더 스케일이 품질 항목 RenderScale 을 따르는지. (처음 따름, set_render_scale 을 부르면 끈다)
	is_render_scale_quality_following: bool,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 다음 그리기에서 다시 건다)
	applied_quality_change_serial: Option<u64>,
	/// 전역 알파와 이미지 틴트를 따르는지. (기본 false)
	is_alpha_and_tint_following: bool,
	/// 배율 판. (처음 쓸 때 짓는다, 전역 알파와 틴트를 걸 때도 쓴다)
	render_scale_target: Option<RenderTarget>,
	/// 배율 판을 지을 때 바란 표본 수. (화면 표본 수, 바뀌면 판을 다시 짓는다)
	render_scale_sample_count: i32,
	/// 배율 판을 지은 GL 컨텍스트의 약한 손잡이. (detach 와 Drop 이 판을 지울 때 쓴다)
	gl_context: Weak<GlContext>,
}

#[crate::reflect]
impl ToonView3D {
	//==============================================================================
	/// 생성. (깊이를 비움)
	///
	/// # 돌려줌
	/// 새 컴포넌트. (렌더러는 처음 그릴 때 짓는다)
	//==============================================================================
	pub fn new() -> ToonView3D {
		ToonView3D {
			component_base: ComponentBase::new(),
			renderer: None,
			is_renderer_failed: false,
			is_renderer_owned: false,
			context_loss_count: 0,
			camera: Camera3D::new(),
			followed_camera: None,
			draw_callback: None,
			fallback_draw_callback: None,
			is_depth_cleared: true,
			is_stencil_enabled: false,
			screen_rect: Rect::zero(),
			render_scale: 1.0,
			is_render_scale_quality_following: true,
			applied_quality_change_serial: None,
			is_alpha_and_tint_following: false,
			render_scale_target: None,
			render_scale_sample_count: 0,
			gl_context: Weak::new(),
		}
	}

	//==============================================================================
	/// 렌더 스케일 설정. (3D 만 이 배율의 판에 그려 선형 거르기로 늘여 얹는다, UI 는 기기 화소 그대로. 유니티 URP renderScale, 언리얼 화면 비율과 같은 뜻)
	/// - 1(기본)이면 화면에 바로 그린다. 1 이 아니면 판(내용 영역의 화면 크기 x 배율, 깊이 포함, 기본 프레임 버퍼가 멀티샘플이면 표본 4)에
	///   투명하게 비운 뒤 그리고, 2D 그리기 길로 source-over 로 얹는다. (2D 자르기를 따르고, 3D 가 덮지 않은 곳은 아래 2D 가 비친다)
	/// - 판은 제 깊이를 쓰므로 set_depth_cleared(false) 로 앞의 3D 깊이를 이어 쓰던 것은 배율이 1 일 때만 된다.
	/// - 그리기 함수는 넘겨받은 출력(ToonViewOutput)의 프레임 버퍼와 뷰포트로 내야 배율과 상관없이 맞는 자리에 낸다. (ToonPostProcess::end 같은 것)
	/// - 부르면 품질 항목 RenderScale 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	/// - 품질 항목 RenderScale 은 카메라 그림 판 하나에 한 번만 걸린다. (유니티 URP 의 renderScale 이 카메라 색 판만 줄이고 그 판 위의 후처리는 다시 줄이지 않는 것과 같다)
	///   이 뷰의 그리기 함수 안에서 쓰는 ToonPostProcess 는 이미 줄인 screen_rect 크기로 짓고 해상도 배율에 RenderScale 을 곱하지 않는다. (곱하면 0.8 x 0.8 = 0.64 로 두 번 준다)
	///
	/// # 인자
	/// - `render_scale`: 배율. (0.05 ~ 4, 1 이면 화면에 바로, 유한한 수가 아니면 1)
	///
	/// # 예제
	/// 3D 만 반 해상도로 그리기
	/// ```rust
	/// use vanilla::{NodeTree, ToonView3D};
	///
	/// let mut node_tree = NodeTree::new();
	/// let root_id = node_tree.get_root_id();
	/// let view_id = node_tree.create_child(root_id, "view");
	/// node_tree[view_id].set_content_size_xy(320.0, 240.0);
	/// let view = node_tree[view_id].add_component(ToonView3D::new());
	/// view.set_render_scale(0.5);
	/// assert_eq!(view.get_render_scale(), 0.5);
	/// ```
	//==============================================================================
	pub fn set_render_scale(&mut self, render_scale: f64) {
		self.is_render_scale_quality_following = false;
		self.apply_render_scale(render_scale);
	}

	//==============================================================================
	/// 렌더 스케일 걸기. (따름을 건드리지 않는다, set_render_scale 과 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_render_scale(&mut self, render_scale: f64) {
		if !render_scale.is_finite() {
			self.render_scale = 1.0;
			return;
		}
		self.render_scale = render_scale.clamp(MINIMUM_RENDER_SCALE, MAXIMUM_RENDER_SCALE);
	}

	//==============================================================================
	/// 렌더 스케일 반환.
	///
	/// # 돌려줌
	/// 배율. (1 이면 화면에 바로 그린다)
	//==============================================================================
	pub fn get_render_scale(&self) -> f64 {
		self.render_scale
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 툰 뷰가 따르는 항목은 RenderScale 하나다. 다른 항목은 무시한다.
	/// - true 면 다음 그리기에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::RenderScale)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 렌더 스케일을 품질 단계에 다시 맡기기
	/// ```rust
	/// use vanilla::{NodeTree, QualityItem, ToonView3D};
	///
	/// let mut node_tree = NodeTree::new();
	/// let root_id = node_tree.get_root_id();
	/// let view_id = node_tree.create_child(root_id, "view");
	/// let view = node_tree[view_id].add_component(ToonView3D::new());
	/// view.set_render_scale(0.5);
	/// view.set_quality_following(QualityItem::RenderScale, true);
	/// assert!(view.is_quality_following(QualityItem::RenderScale));
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		if item != QualityItem::RenderScale {
			return;
		}
		self.is_render_scale_quality_following = is_following;
		if is_following {
			self.applied_quality_change_serial = None;
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (툰 뷰가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		if item != QualityItem::RenderScale {
			return false;
		}
		self.is_render_scale_quality_following
	}

	//==============================================================================
	/// Graphic 의 전역 알파와 이미지 틴트를 따를지 설정. (기본 false, 3D 를 화면에 바로 그려 둘 다 걸지 않는다)
	/// - true 면 노드와 부모의 투명도(set_local_opacity)에 따라 3D 도 2D 그림처럼 함께 사라지고, 그릴 때 걸려 있는 이미지 틴트(Graphic::set_image_tint_color)가 걸린다.
	/// - 전역 알파가 1 이고 틴트가 없는 동안은 켜도 지금처럼 화면에 바로 그린다. (더 드는 것이 없다)
	///   알파가 1 보다 작거나 틴트가 있으면 화면 크기의 판(깊이 포함, 화면과 같은 표본 수)에 투명하게 비운 뒤 그리고 한 장으로 얹는다. (겹친 3D 끼리 비치지 않는다)
	/// - 판은 제 깊이를 쓰므로 set_depth_cleared(false) 로 앞의 3D 깊이를 이어 쓰던 것은 알파가 1 일 때만 된다.
	/// - 대체 그리기 함수(set_fallback_draw_callback)의 2D 는 이 설정과 상관없이 전역 알파를 따른다.
	///
	/// # 인자
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// UI 판과 함께 사라지는 3D 뷰
	/// ```rust
	/// use vanilla::{NodeTree, ToonView3D};
	///
	/// let mut node_tree = NodeTree::new();
	/// let root_id = node_tree.get_root_id();
	/// let panel_id = node_tree.create_child(root_id, "panel");
	/// let view_id = node_tree.create_child(panel_id, "view");
	/// node_tree[view_id].set_content_size_xy(320.0, 240.0);
	/// let view = node_tree[view_id].add_component(ToonView3D::new());
	/// assert!(!view.is_alpha_and_tint_following());
	/// view.set_alpha_and_tint_following(true);
	/// assert!(view.is_alpha_and_tint_following());
	/// node_tree[panel_id].set_local_opacity(0.5);
	/// ```
	//==============================================================================
	pub fn set_alpha_and_tint_following(&mut self, is_following: bool) {
		self.is_alpha_and_tint_following = is_following;
	}

	//==============================================================================
	/// Graphic 의 전역 알파와 이미지 틴트를 따르는지 반환.
	///
	/// # 돌려줌
	/// 따르면 true. (처음 false)
	//==============================================================================
	pub fn is_alpha_and_tint_following(&self) -> bool {
		self.is_alpha_and_tint_following
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&mut self) {
		if !self.is_render_scale_quality_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial = Some(change_serial);
		self.apply_render_scale(quality_values.render_scale);
	}

	//==============================================================================
	/// 그리기 함수 설정. (None 이면 그리지 않음)
	///
	/// # 인자
	/// - `draw_callback`: (렌더러, 카메라, 화면 사각형, GL, 출력) 를 받는 함수. (None 이면 그리지 않음)
	///   화면 사각형은 지금 프레임 버퍼에서 그릴 사각형(픽셀, 왼쪽 위 원점), 출력은 지금 묶인 프레임 버퍼와 그 안의 GL 뷰포트(왼쪽 아래 원점)다.
	//==============================================================================
	pub fn set_draw_callback(&mut self, draw_callback: Option<ToonViewDrawCallback>) {
		self.draw_callback = draw_callback;
	}

	//==============================================================================
	/// 대체 그리기 함수 설정. (렌더러를 짓지 못한 기기에서 2D 로)
	///
	/// # 인자
	/// - `fallback_draw_callback`: (graphic, content_size) 를 받는 함수. 렌더러를 짓지 못한 기기에서 부른다. (None 이면 그리지 않음)
	//==============================================================================
	pub fn set_fallback_draw_callback(&mut self, fallback_draw_callback: Option<ToonViewFallbackDrawCallback>) {
		self.fallback_draw_callback = fallback_draw_callback;
	}

	//==============================================================================
	/// 그리기 전에 깊이를 비울지 설정. (기본 true)
	///
	/// # 인자
	/// - `is_depth_cleared`: 그리기 전에 깊이를 비울지. (부모 Mask 의 자르기 안이면 false 로 두고 자르는 쪽이 비운다)
	//==============================================================================
	pub fn set_depth_cleared(&mut self, is_depth_cleared: bool) {
		self.is_depth_cleared = is_depth_cleared;
	}

	//==============================================================================
	/// 스텐실을 쓰는 장면인지 설정. (기본 false, 그리기 함수가 StencilState 를 준 그리기를 하면 켠다)
	/// - 켜면 판에 그려 얹는 때(렌더 스케일이 1 이 아니거나 전역 알파와 틴트를 걸 때)의 판에 스텐실을 붙인다. 화면은 늘 스텐실이 있어 화면에 바로 그릴 때는 달라지는 것이 없다.
	/// - 2D 자르기(스크롤 뷰, 마스크) 안이면 화면의 스텐실이 자르기 것이라, 켠 뷰는 렌더 스케일이 1 이어도 판에 그려 얹는다.
	///
	/// # 인자
	/// - `is_stencil_enabled`: 스텐실을 쓰면 true.
	///
	/// # 예제
	/// 스텐실을 쓰는 3D 뷰
	/// ```rust
	/// use vanilla::ToonView3D;
	///
	/// let mut view = ToonView3D::new();
	/// view.set_stencil_enabled(true);
	/// assert!(view.is_stencil_enabled());
	/// ```
	//==============================================================================
	pub fn set_stencil_enabled(&mut self, is_stencil_enabled: bool) {
		if is_stencil_enabled == self.is_stencil_enabled {
			return;
		}
		self.is_stencil_enabled = is_stencil_enabled;
		// 판의 깊이 꼴이 바뀌니 다음 그리기에서 다시 짓는다.
		self.render_scale_sample_count = -1;
	}

	//==============================================================================
	/// 스텐실을 쓰는 장면인지 반환.
	///
	/// # 돌려줌
	/// 스텐실을 쓰면 true.
	//==============================================================================
	pub fn is_stencil_enabled(&self) -> bool {
		self.is_stencil_enabled
	}

	//==============================================================================
	/// 그리기 전에 깊이를 비우는지 반환.
	///
	/// # 돌려줌
	/// 그리기 전에 깊이를 비우면 true.
	//==============================================================================
	pub fn is_depth_cleared(&self) -> bool {
		self.is_depth_cleared
	}

	//==============================================================================
	/// 렌더러 넣기. (여러 노드가 하나를 함께 쓸 때, None 이면 처음 그릴 때 짓는다)
	///
	/// # 인자
	/// - `renderer`: 함께 쓸 렌더러. (None 이면 처음 그릴 때 짓는다)
	///
	/// 그래픽 컨텍스트를 잃었다 되살아나면 넣은 렌더러는 게임이 새로 지어 다시 넣는다. 스스로 지은 렌더러는 다음에 그릴 때 새로 짓는다.
	//==============================================================================
	pub fn set_renderer(&mut self, renderer: Option<Rc<RefCell<ToonRenderer>>>) {
		self.renderer = renderer;
		self.is_renderer_failed = false;
		self.is_renderer_owned = false;
	}

	//==============================================================================
	/// 렌더러 반환. (아직 짓지 않았거나 짓지 못했으면 None)
	///
	/// # 돌려줌
	/// 렌더러. (아직 짓지 않았거나 짓지 못했으면 None)
	//==============================================================================
	pub fn get_renderer(&self) -> Option<&Rc<RefCell<ToonRenderer>>> {
		self.renderer.as_ref()
	}

	//==============================================================================
	/// 렌더러를 짓지 못했는지.
	///
	/// # 돌려줌
	/// 렌더러를 짓지 못했으면 true. (그때는 대체 그리기 함수로 그린다)
	//==============================================================================
	pub fn is_renderer_failed(&self) -> bool {
		self.is_renderer_failed
	}

	//==============================================================================
	/// 카메라 반환.
	///
	/// # 돌려줌
	/// 이 컴포넌트의 카메라. (가로 세로 비는 그릴 때마다 사각형에 맞춘다)
	//==============================================================================
	pub fn get_camera(&self) -> &Camera3D {
		&self.camera
	}

	//==============================================================================
	/// 카메라 반환. (투영과 보는 자리를 정할 때)
	///
	/// # 돌려줌
	/// 이 컴포넌트의 카메라. (가로 세로 비는 그릴 때마다 사각형에 맞춘다)
	//==============================================================================
	pub fn get_camera_mut(&mut self) -> &mut Camera3D {
		&mut self.camera
	}

	//==============================================================================
	/// 지난 그리기의 화면 사각형 반환. (드로잉 버퍼 픽셀)
	///
	/// # 돌려줌
	/// 드로잉 버퍼 픽셀의 사각형. (왼쪽 위가 원점, 아직 그리지 않았으면 빈 사각형)
	//==============================================================================
	pub fn get_screen_rect(&self) -> Rect {
		self.screen_rect
	}

	//==============================================================================
	/// 렌더러 읽기. (처음이면 짓고, 짓지 못하면 None 이고 다시 짓지 않는다)
	///
	/// # 인자
	/// - `graphic`: 그래픽. (처음이면 그 GL 로 렌더러를 짓는다)
	///
	/// # 돌려줌
	/// 렌더러. (짓지 못했으면 None)
	//==============================================================================
	pub fn read_renderer(&mut self, graphic: &mut Graphic) -> Option<Rc<RefCell<ToonRenderer>>> {
		self.forget_lost_resources();
		if self.renderer.is_some() || self.is_renderer_failed {
			return self.renderer.clone();
		}
		graphic.flush_batch();
		match ToonRenderer::new(graphic.get_tracked_gl()) {
			Ok(renderer) => {
				self.renderer = Some(Rc::new(RefCell::new(renderer)));
				self.is_renderer_owned = true;
			}
			Err(error) => {
				eprintln!("[ToonView3D] 툰 렌더러를 짓지 못해 대체 그리기로 갑니다. {}", error);
				self.renderer = None;
				// 셰이더 탓이면 게임에 한 번 알리고 다시 짓지 않는다. 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않고, 되살린 뒤 다시 짓는다.
				if crate::core::shaderprogram::report_shader_build_failure(graphic.get_tracked_gl(), "ToonRenderer", &error) {
					self.is_renderer_failed = true;
				}
			}
		}
		graphic.restore_render_state();
		self.renderer.clone()
	}

	//==============================================================================
	/// 내용 영역을 드로잉 버퍼 픽셀의 사각형으로. (지금 변환으로 네 귀를 옮겨 감싸는 사각형)
	///
	/// # 인자
	/// - `graphic`: Graphic. (지금 변환을 읽는다)
	/// - `content_size`: 내용 영역의 크기.
	//==============================================================================
	pub fn refresh_screen_rect(&mut self, graphic: &Graphic, content_size: Vector2) {
		let transform_matrix = graphic.get_transform_matrix();
		let mut minimum = Vector2::create(f64::INFINITY, f64::INFINITY);
		let mut maximum = Vector2::create(f64::NEG_INFINITY, f64::NEG_INFINITY);
		for (corner_x, corner_y) in [(0.0, 0.0), (content_size.x, 0.0), (0.0, content_size.y), (content_size.x, content_size.y)] {
			let screen_position = transform_matrix.transform_point(corner_x, corner_y);
			minimum.x = minimum.x.min(screen_position.x);
			minimum.y = minimum.y.min(screen_position.y);
			maximum.x = maximum.x.max(screen_position.x);
			maximum.y = maximum.y.max(screen_position.y);
		}
		self.screen_rect = Rect::create(minimum.x, minimum.y, maximum.x - minimum.x, maximum.y - minimum.y);
	}
}

impl Default for ToonView3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> Self {
		ToonView3D::new()
	}
}

#[crate::reflect]
impl Component for ToonView3D {
	//==============================================================================
	/// 공통 상태 반환.
	//==============================================================================
	fn get_component_base(&self) -> &ComponentBase {
		&self.component_base
	}

	//==============================================================================
	/// 공통 상태 반환. (변경용)
	//==============================================================================
	fn get_component_base_mut(&mut self) -> &mut ComponentBase {
		&mut self.component_base
	}

	//==============================================================================
	/// 컴포넌트 이름.
	//==============================================================================
	fn get_component_type(&self) -> &'static str {
		"ToonView3D"
	}

	//==============================================================================
	/// 갱신할 것이 없다.
	//==============================================================================
	#[reflect(skip)]
	fn is_tick_needed(&self) -> bool {
		false
	}

	//==============================================================================
	/// 내용 영역 안에서만 그리는지 반환. (가위로 자른다)
	//==============================================================================
	#[reflect(after = "getScreenRect")]
	fn is_drawn_inside_content(&self) -> bool {
		true
	}

	//==============================================================================
	/// 출력. (렌더러가 없으면 대체 그리기, 있으면 run_external_pass 안에서 그리기 함수)
	//==============================================================================
	fn draw(&mut self, transform: &NodeTransform, graphic: &mut Graphic) {
		let content_size = transform.get_content_size();
		if content_size.x <= 0.0 || content_size.y <= 0.0 {
			return;
		}
		self.follow_quality_settings();
		let renderer = match self.read_renderer(graphic) {
			Some(renderer) => {
				renderer
			}
			None => {
				if let Some(fallback_draw_callback) = self.fallback_draw_callback.as_mut() {
					fallback_draw_callback(graphic, content_size);
				}
				return;
			}
		};
		if self.draw_callback.is_none() {
			return;
		}
		self.refresh_screen_rect(graphic, content_size);
		let screen_rect = self.screen_rect;
		if screen_rect.size.x <= 0.0 || screen_rect.size.y <= 0.0 {
			return;
		}
		self.camera.set_aspect_ratio(screen_rect.size.x / screen_rect.size.y);
		apply_engine_frame_time(&mut renderer.borrow_mut()); // 셰이더 시간 애니메이션의 프레임 시각. (그리기 함수가 렌더러를 바로 써도 엔진 시각)
		// 2D 자르기 안의 화면 스텐실은 자르기 것이라, 스텐실을 쓰는 장면은 제 스텐실이 있는 판에 그려 얹는다.
		let mut is_drawn_to_target = self.render_scale != 1.0 || (self.is_stencil_enabled && graphic.is_clipped());
		if self.is_alpha_and_tint_following {
			let global_alpha = graphic.get_global_alpha();
			if global_alpha <= 0.0 {
				return;
			}
			is_drawn_to_target = is_drawn_to_target || global_alpha < 1.0 || graphic.get_image_tint_color().is_some_and(|image_tint_color| image_tint_color.alpha > 0.0);
		}
		if is_drawn_to_target && self.draw_with_render_scale(graphic, &renderer) {
			self.follow_camera();
			return;
		}
		let camera = &self.camera;
		let draw_callback = match self.draw_callback.as_mut() {
			Some(draw_callback) => {
				draw_callback
			}
			None => {
				return;
			}
		};
		graphic.run_external_pass(self.is_depth_cleared, |gl| {
			let output = read_output(gl, screen_rect.position.x, screen_rect.position.y, screen_rect.size.x, screen_rect.size.y);
			let mut guard = ScreenRectGuard { renderer: renderer.borrow_mut() };
			guard.renderer.set_screen_rect(screen_rect.position.x, screen_rect.position.y, screen_rect.size.x, screen_rect.size.y);
			draw_callback(&mut guard.renderer, camera, screen_rect, gl, output);
		});
		self.follow_camera();
	}

	//==============================================================================
	/// 노드에서 떨어짐. (배율 판을 지운다, 다시 붙으면 처음 쓸 때 다시 짓는다)
	//==============================================================================
	fn detach(&mut self, _transform: &mut NodeTransform) {
		self.destroy_render_scale_target();
	}
}

impl ToonView3D {
	//==============================================================================
	/// 따라갈 카메라 걸기. (그린 뒤마다 이 뷰의 카메라를 그것과 같게 맞춘다, None 이면 따라가지 않는다)
	/// - 그리기 함수는 카메라를 읽기만 하는 참조로 받아, 그 안에서 뷰의 카메라를 고치지 못한다. (원본은 그리기 함수 안에서 고친다)
	//==============================================================================
	pub(crate) fn set_followed_camera(&mut self, followed_camera: Option<Rc<RefCell<Camera3D>>>) {
		self.followed_camera = followed_camera;
	}

	//==============================================================================
	/// 건 카메라와 같게 맞추기. (투영과 보는 자리, 원본 Scene3D 의 #copyCameraTo, 가로 세로 비는 그릴 때 맞춘 사각형의 것)
	//==============================================================================
	fn follow_camera(&mut self) {
		let Some(followed_camera) = &self.followed_camera else {
			return;
		};
		let followed_camera = followed_camera.borrow();
		if followed_camera.is_orthographic() {
			self.camera.set_orthographic(followed_camera.get_orthographic_height(), followed_camera.get_near_distance(), followed_camera.get_far_distance());
		}
		else {
			self.camera.set_perspective(followed_camera.get_field_of_view(), followed_camera.get_near_distance(), followed_camera.get_far_distance());
		}
		self.camera.look_at(followed_camera.get_eye_position(), followed_camera.get_target_position(), followed_camera.get_up_direction());
	}

	//==============================================================================
	/// 판에 그려 얹기. (렌더 스케일이 1 이 아니거나, 전역 알파와 틴트를 걸 때. 얹었으면 true, 판을 짓지 못했으면 false 이고 화면에 바로 그린다)
	/// - 배율이 1 이 아니면 판 전체를 화면 사각형에 늘여 얹는다.
	/// - 배율이 1 이면 판을 화면 화소에 맞춰 놓고 그 안의 제자리에 그려, 화면에 바로 그린 것과 화소가 같은 자리다. (움직이는 동안 판 크기가 바뀌지 않게 소수 자리 몫의 한 줄을 더 둔다)
	//==============================================================================
	fn draw_with_render_scale(&mut self, graphic: &mut Graphic, renderer: &Rc<RefCell<ToonRenderer>>) -> bool {
		let screen_rect = self.screen_rect;
		let render_scale = self.render_scale;
		let (composite_rect, draw_rect, target_width, target_height) = if render_scale == 1.0 {
			let composite_x = screen_rect.position.x.floor();
			let composite_y = screen_rect.position.y.floor();
			let target_width = screen_rect.size.x.ceil() + 1.0;
			let target_height = screen_rect.size.y.ceil() + 1.0;
			let draw_rect = Rect::create(screen_rect.position.x - composite_x, screen_rect.position.y - composite_y, screen_rect.size.x, screen_rect.size.y);
			(Rect::create(composite_x, composite_y, target_width, target_height), draw_rect, target_width as i32, target_height as i32)
		}
		else {
			let target_width = ((screen_rect.size.x * render_scale).round() as i32).max(1);
			let target_height = ((screen_rect.size.y * render_scale).round() as i32).max(1);
			(screen_rect, Rect::create(0.0, 0.0, target_width as f64, target_height as f64), target_width, target_height)
		};
		// 화면이 멀티샘플이면 판도 같은 표본 수의 멀티샘플로 그린다. (Graphic::get_screen_sample_count, 품질 항목 screen_msaa_sample_count 를 실행 중 바꾸면 따라간다)
		let screen_sample_count = graphic.get_screen_sample_count();
		let sample_count = if screen_sample_count >= 2 { screen_sample_count } else { 0 };
		// 판을 다시 짓거나 크기를 바꾸기 전에, 지난번 판을 쓰는 앞의 2D 묶음을 먼저 그린다.
		graphic.flush_batch();
		if let Some(gl_context) = crate::core::imagetexturecache::find_gl_context_handle(graphic.get_tracked_gl()) {
			self.gl_context = gl_context;
		}
		let Some(target) = read_render_scale_target(graphic.get_tracked_gl(), &mut self.render_scale_target, &mut self.render_scale_sample_count, &mut self.render_scale, target_width, target_height, sample_count, self.is_stencil_enabled) else {
			return false;
		};
		let camera = &self.camera;
		let Some(draw_callback) = self.draw_callback.as_mut() else {
			return false;
		};
		target.render(graphic, Some([0.0; 4]), |gl| {
			let output = read_output(gl, draw_rect.position.x, draw_rect.position.y, draw_rect.size.x, draw_rect.size.y);
			// 렌더러 가드가 먼저 풀리고(화면 사각형) 그 뒤 판이 풀린다. (원본 finally 와 같은 차례)
			let mut guard = ScreenRectGuard { renderer: renderer.borrow_mut() };
			guard.renderer.set_screen_rect(draw_rect.position.x, draw_rect.position.y, draw_rect.size.x, draw_rect.size.y);
			draw_callback(&mut guard.renderer, camera, draw_rect, gl, output);
		});
		let Some(color_texture) = target.get_color_texture(0) else {
			return false;
		};

		// 판을 단위 행렬, 흰색으로 source-over 로 얹는다. (판은 미리 곱한 알파, 텍스처는 아래가 0 행, 선형 거르기)
		// 따르지 않으면 3D 를 화면에 바로 그릴 때처럼 전역 알파와 틴트는 걸지 않는다.
		graphic.push_state();
		graphic.reset_transform();
		if !self.is_alpha_and_tint_following {
			graphic.set_global_alpha(1.0);
			graphic.set_image_tint_color(None);
		}
		graphic.set_blend_mode(BlendMode::Normal);
		let float_count = graphic.write_quad(0, composite_rect.position.x, composite_rect.position.y, composite_rect.position.x + composite_rect.size.x, composite_rect.position.y + composite_rect.size.y, 0.0, 1.0, 1.0, 0.0);
		let white_color = graphic.get_white_color();
		graphic.draw_vertices(float_count / FLOATS_PER_VERTEX, color_texture, white_color);
		graphic.pop_state();
		true
	}

	//==============================================================================
	/// 컨텍스트를 잃었다 되살아났으면 사라진 배율 판과 스스로 지은 렌더러를 잊기. (다음에 쓸 때 새로 짓는다)
	//==============================================================================
	fn forget_lost_resources(&mut self) {
		let context_loss_count = crate::core::glcontext::read_context_loss().1;
		if self.context_loss_count == context_loss_count {
			return;
		}
		self.context_loss_count = context_loss_count;
		self.render_scale_target = None;
		if self.is_renderer_owned {
			self.renderer = None;
			self.is_renderer_owned = false;
		}
	}

	//==============================================================================
	/// 배율 판 지우기. (GL 컨텍스트가 이미 사라졌으면 판도 같이 사라졌으므로 놓기만 한다)
	//==============================================================================
	fn destroy_render_scale_target(&mut self) {
		let Some(mut render_scale_target) = self.render_scale_target.take() else {
			return;
		};
		if let Some(gl) = self.gl_context.upgrade() {
			render_scale_target.destroy(&gl);
		}
	}
}

impl Drop for ToonView3D {
	//==============================================================================
	/// 버려질 때 배율 판 지우기.
	//==============================================================================
	fn drop(&mut self) {
		self.destroy_render_scale_target();
	}
}

//==============================================================================
/// 그리기 함수에 넘길 출력 읽기. (지금 묶인 프레임 버퍼와 그 안의 GL 뷰포트, 왼쪽 아래 원점, 원본 writeOutputScreenRect)
/// - 사각형은 지금 뷰포트 안의 픽셀(왼쪽 위 원점)이다. 정수 픽셀로 반올림한다. (GL 뷰포트는 정수)
//==============================================================================
fn read_output(gl: &GlContext, x: f64, y: f64, width: f64, height: f64) -> ToonViewOutput {
	let mut viewport = [0i32; 4];
	unsafe {
		crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
	}
	let output_width = (width.round() as i32).max(1);
	let output_height = (height.round() as i32).max(1);
	ToonViewOutput {
		output_framebuffer: read_framebuffer_binding(gl),
		output_viewport: [viewport[0] + x.round() as i32, viewport[1] + viewport[3] - y.round() as i32 - output_height, output_width, output_height],
	}
}

//==============================================================================
/// 배율 판 읽기. (없거나 크기가 다르면 짓거나 고친다, 표본 수가 바뀌었으면 다시 짓는다, 못 지으면 렌더 스케일을 1 로 되돌리고 None)
//==============================================================================
fn read_render_scale_target<'a>(gl: &GlContext, render_scale_target: &'a mut Option<RenderTarget>, render_scale_sample_count: &mut i32, render_scale: &mut f64, width: i32, height: i32, sample_count: i32, use_stencil: bool) -> Option<&'a RenderTarget> {
	// 화면 표본 수가 바뀌었으면 판을 다시 짓는다. (품질 항목 screen_msaa_sample_count 를 실행 중 바꾼 때)
	if render_scale_target.is_some() && *render_scale_sample_count != sample_count {
		if let Some(mut target) = render_scale_target.take() {
			target.destroy(gl);
		}
	}
	if render_scale_target.is_none() {
		let options = RenderTargetOptions { sample_count, depth_bits: 24, use_stencil, ..RenderTargetOptions::default() };
		match RenderTarget::new(gl, width, height, true, Some(options)) {
			Ok(target) => {
				*render_scale_target = Some(target);
				*render_scale_sample_count = sample_count;
			}
			Err(error) => {
				eprintln!("[ToonView3D] 렌더 스케일 판을 짓지 못해 화면에 바로 그립니다. {}", error);
				*render_scale = 1.0;
				return None;
			}
		}
	}
	let target = render_scale_target.as_mut()?;
	if target.get_width() != width || target.get_height() != height {
		if let Err(error) = target.resize(gl, width, height) {
			eprintln!("[ToonView3D] 렌더 스케일 판 크기를 바꾸지 못했습니다. {}", error);
		}
	}
	Some(target)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::node::nodetree::NodeTree;

	//==============================================================================
	/// 노드에 붙인 컴포넌트를 다시 찾아 설정 읽기. (깊이 비우기를 끈 것, 렌더러는 아직 없음)
	//==============================================================================
	#[test]
	fn component_is_found_without_type_argument() {
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let node_id = node_tree.create_child(root_id, "view");
		let toon_view = node_tree[node_id].add_component(ToonView3D::new());
		toon_view.set_draw_callback(Some(Box::new(|_renderer, _camera, _screen_rect, _gl, _output| {
		})));
		toon_view.set_depth_cleared(false);
		let found = node_tree[node_id].get_component_mut::<ToonView3D>().expect("ToonView3D");
		assert!(!found.is_depth_cleared());
		assert!(found.get_renderer().is_none());
		assert!(!found.is_renderer_failed());
	}

	//==============================================================================
	/// 렌더 스케일: 기본 1, 0.05 ~ 4 로 자르고, 유한하지 않으면 1. (원본 setRenderScale 과 같다)
	//==============================================================================
	#[test]
	fn render_scale_is_clamped() {
		let mut toon_view = ToonView3D::new();
		assert_eq!(toon_view.get_render_scale(), 1.0);
		toon_view.set_render_scale(0.5);
		assert_eq!(toon_view.get_render_scale(), 0.5);
		toon_view.set_render_scale(0.01);
		assert_eq!(toon_view.get_render_scale(), 0.05);
		toon_view.set_render_scale(8.0);
		assert_eq!(toon_view.get_render_scale(), 4.0);
		toon_view.set_render_scale(f64::NAN);
		assert_eq!(toon_view.get_render_scale(), 1.0);
		toon_view.set_render_scale(f64::INFINITY);
		assert_eq!(toon_view.get_render_scale(), 1.0);
	}
}
