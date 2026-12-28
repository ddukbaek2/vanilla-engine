//==============================================================================
//! 창에 내기. (NSView 에 CAMetalLayer 를 붙이고, 다 그린 화면을 드로어블로 옮겨 넘긴다)
//! - 엔진은 장치의 화면 텍스처(첫 행이 위, pass.rs)에 그리고, 프레임을 닫을 때 드로어블에 화소 그대로 한 번 옮긴다. 그래서 드로어블이 없는 프레임(가려지거나 숨긴 창)도 그대로 그려지고 읽힌다.
//! - 레이어는 뷰의 뿌리 레이어에 아랫단으로 붙인다. 뿌리를 바꾸면 창 라이브러리의 뷰가 다시 그리라는 알림(drawRect)을 받지 못한다. 자리와 배율과 색 공간은 프레임마다 뷰와 창의 것과 견줘 달라졌을 때만 고친다.
//!
//! # 색
//! - 형식은 sRGB 로 바꾸지 않는 BGRA8Unorm 이고, 색 공간은 창의 것(NSWindow.colorSpace)이다. OpenGL 창과 같은 색이 나온다.
//! - 근거: AppKit 이 OpenGL 의 창에 붙이는 판(_NSOpenGLViewBackingLayer 의 NSCGLSurface)은 colorSpace 가 NSWindow.colorSpace 이고, 그 처음 값은 창이 있는 화면의 색 공간이다. 곧 값이 바뀌지 않고 화면에 나간다. (맥 27.2 의 숨긴 창에서 읽어 확인했다)
//!   CAMetalLayer 의 처음 값은 sRGB 이고(같은 맥에서 읽었다), 헤더의 설명과 달리 nil 로 두어도 CARenderer 가 Display P3 로 합성할 때 sRGB 로 보고 바꾼다. (255, 128, 64) 가 (239, 135, 80) 이 된다. 그래서 창의 것을 늘 적는다.
//!
//! # 기다리는 자리
//! - 화면의 주사를 기다리는 곳은 프레임을 닫는 끝의 wait_for_next_frame 하나다. 방금 그린 것을 넘긴 뒤 다음 프레임의 드로어블을 미리 받는다. 셋이 돌아가므로, 앞앞 프레임의 드로어블이 돌아올 때(앞 프레임이 화면에 나갈 때)까지 여기서 선다.
//!   OpenGL 도 프레임의 끝(flushBuffer)에서 앞의 것이 나갈 때까지 선다. 깊이도 같다: 넘긴 것 하나가 기다리는 동안 다음 것을 그린다. 기다린 뒤에 창의 사건을 받고 다음 프레임을 시작하므로 입력이 기다린 만큼 낡지 않는다. 프레임 머리에서 받으면 받은 입력을 들고 기다리게 된다.
//! - 주사율을 셈하지 않고 레이어의 displaySyncEnabled 에 맡긴다. 60 Hz 는 주사마다, ProMotion 은 다 그린 때의 가장 가까운 주사에 나간다.
//! - 보이지 않는 창(가려짐, 최소화, 숨김, 다른 스페이스)은 드로어블을 받지 않는다. 화면에 나가지 않는 창에서는 드로어블이 돌아오지 않을 수 있고, 그러면 nextDrawable 이 1 초까지 선다. 그동안은 화면의 주사율만큼 쉬어 프레임의 빠르기를 지킨다.
//! - 가려지거나 전체 화면으로 넘어가는 그때는 가려졌다는 알림보다 드로어블이 먼저 끊긴다. 그래서 받는 일은 따로 둔 스레드가 하고, 이 스레드는 DRAWABLE_PATIENCE 까지만 선다. 늦으면 넘기지 않고 다음 프레임을 돌며, 온 뒤에 이어서 넘긴다. (drawabletaker.rs)
//==============================================================================
use crate::commands::CommandStream;
use crate::drawabletaker::DrawableTaker;
use crate::memory::MetalDeviceObject;
use crate::pipeline::MetalPipeline;
use crate::program::{raise_frame_thread, BuildSlot, MetalLibrary, MetalShaders};
use crate::texture::{MetalTexture, TargetAttachment};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{NSColorSpace, NSScreen, NSView, NSWindow, NSWindowOcclusionState};
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLDrawable, MTLLibrary, MTLLoadAction, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLStoreAction, MTLTexture};
use objc2_quartz_core::{CALayer, CAMetalDrawable, CAMetalLayer, CATransaction};
use std::ffi::c_void;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vanilla_backendshared::{log_build, BuildResult};

/// 드로어블.
type MetalDrawable = Retained<ProtocolObject<dyn CAMetalDrawable>>;

/// 스레드 사이로 넘기는 드로어블과 레이어.
struct Carried<T>(T);

// SAFETY: 애플의 렌더 스레드들이 쓰는 길이다. nextDrawable 은 아무 스레드에서나 부를 수 있고, 받은 드로어블은 한 번에 한 스레드만 쥔다. 받는 스레드가 레이어를 쥐고 있는 동안에는 이 스레드가 레이어를 고치지 않는다. (follow_window)
unsafe impl<T> Send for Carried<T> {}

impl<T> Carried<T> {
	//==============================================================================
	/// 든 것. (닫힘이 칸이 아니라 이것을 통째로 쥐게)
	//==============================================================================
	fn get(&self) -> &T {
		&self.0
	}
}

/// 화면 판의 형식.
const DRAWABLE_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
/// 돌아가는 드로어블의 수. (화면에 나간 것, 넘긴 것, 다음에 그릴 것)
const DRAWABLE_COUNT: usize = 3;
/// 드로어블을 기다리는 가장 긴 시간. (가장 느린 24 Hz 화면의 주사 둘보다 길다. 그보다 늦으면 화면이 주지 않는 것이다)
const DRAWABLE_PATIENCE: Duration = Duration::from_millis(100);
/// 화면의 주사율을 모를 때의 값.
const FALLBACK_REFRESH_RATE: f64 = 60.0;

//==============================================================================
/// 레이어의 셈을 움직임 없이 고치기. (따로 붙인 레이어는 자리와 배율이 0.25 초에 걸쳐 바뀐다)
//==============================================================================
fn change_layer(change: impl FnOnce()) {
	CATransaction::begin();
	CATransaction::setDisableActions(true);
	change();
	CATransaction::commit();
}

//==============================================================================
/// 화면을 넘길 파이프라인 짓기. (드로어블은 BGRA 만 받고 화면 텍스처는 엔진에 알린 RGBA 라 GPU 의 옮기기로는 되지 않는다)
//==============================================================================
fn build_present_pipeline(device: &MetalDeviceObject, library: &MetalLibrary) -> BuildResult<MetalPipeline> {
	let descriptor = MTLRenderPipelineDescriptor::new();
	descriptor.setLabel(Some(&NSString::from_str("vanilla-engine 화면 넘기기")));
	descriptor.setVertexFunction(library.newFunctionWithName(&NSString::from_str("presentVertex")).as_deref());
	descriptor.setFragmentFunction(library.newFunctionWithName(&NSString::from_str("presentFragment")).as_deref());
	// SAFETY: 첫 색 판이다.
	unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(DRAWABLE_FORMAT);
	device.newRenderPipelineStateWithDescriptor_error(&descriptor).map_err(|error| format!("Metal 장치: 화면을 넘길 파이프라인을 짓지 못했습니다. {}", error.localizedDescription()))
}

/// 창에 내는 것.
pub(crate) struct WindowOutput {
	view: Retained<NSView>,
	layer: Retained<CAMetalLayer>,
	/// 화면을 넘길 파이프라인. (장치를 지을 때 일꾼에게 맡기고, 처음 넘길 때 쓴다)
	pipeline: Arc<BuildSlot<MetalPipeline>>,
	use_vertical_sync: bool,
	/// 레이어에 적어 둔 크기. (물리 픽셀)
	drawable_size: [u32; 2],
	/// 레이어에 적어 둔 자리와 배율.
	layer_frame: CGRect,
	scale_factor: f64,
	/// 레이어에 적어 둔 색 공간.
	color_space: Option<Retained<NSColorSpace>>,
	/// 다음에 넘길 드로어블. (앞 프레임을 닫으면서 받아 둔다)
	drawable: Option<MetalDrawable>,
	/// 드로어블을 뒤에서 받는 것.
	taker: DrawableTaker<Carried<MetalDrawable>>,
	/// 앞 프레임을 닫은 때.
	last_frame_instant: Instant,
	/// 한 번이라도 넘겼는지.
	has_presented: bool,
	/// 보이지 않는 창에도 넘기는지. (시험과 재기용, 환경 변수 VANILLA_METAL_PRESENT_HIDDEN=1)
	is_hidden_presented: bool,
	/// 마지막에 넘긴 드로어블을 쥐어 두는지와 그것. (시험용)
	is_presented_kept: bool,
	presented_drawable: Option<MetalDrawable>,
}

impl WindowOutput {
	//==============================================================================
	/// 뷰에 레이어 붙이기.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `own_library`: 장치가 스스로 쓰는 셰이더. (ownshaders.metal)
	/// - `view`: NSView 의 포인터. (살아 있는 것)
	/// - `scale_factor`: 창의 배율.
	/// - `use_vertical_sync`: 화면의 주사를 기다리는지.
	///
	/// # 돌려줌
	/// 창에 내는 것. 주 스레드가 아니거나 뷰에 레이어가 없으면 까닭.
	//==============================================================================
	pub(crate) fn new(device: &MetalDeviceObject, own_library: Arc<BuildSlot<MetalLibrary>>, view: *mut c_void, scale_factor: f64, use_vertical_sync: bool) -> Result<WindowOutput, String> {
		if MainThreadMarker::new().is_none() {
			return Err(String::from("Metal 장치: 창에 붙이는 장치는 주 스레드에서 짓습니다."));
		}
		// SAFETY: 엔진이 준 NSView 이고 창이 장치보다 오래 산다. 주 스레드인 것을 위에서 보았다.
		let view = unsafe { Retained::retain(view.cast::<NSView>()) }.ok_or_else(|| String::from("Metal 장치: 창의 뷰(NSView)가 비어 있습니다."))?;
		let pipeline_device = device.clone();
		let pipeline = BuildSlot::new(move || build_present_pipeline(&pipeline_device, &own_library.wait()?));
		view.setWantsLayer(true);
		// SAFETY: NSView 의 layer 는 받는 것 없이 CALayer 나 nil 을 준다.
		let root_layer: Option<Retained<CALayer>> = unsafe { msg_send![&view, layer] };
		let root_layer = root_layer.ok_or_else(|| String::from("Metal 장치: 창의 뷰에 레이어가 없습니다."))?;
		let layer = CAMetalLayer::new();
		layer.setName(Some(&NSString::from_str("vanilla-engine Metal")));
		layer.setDevice(Some(device));
		layer.setPixelFormat(DRAWABLE_FORMAT);
		layer.setFramebufferOnly(true);
		layer.setOpaque(true);
		layer.setMaximumDrawableCount(DRAWABLE_COUNT);
		layer.setDisplaySyncEnabled(use_vertical_sync);
		let layer_frame = view.bounds();
		change_layer(|| {
			layer.setFrame(layer_frame);
			layer.setContentsScale(scale_factor);
			root_layer.addSublayer(&layer);
		});
		let taker_layer = Carried(layer.clone());
		let taker = DrawableTaker::new(raise_frame_thread, move || autoreleasepool(|_| taker_layer.get().nextDrawable()).map(Carried));
		let is_hidden_presented = std::env::var("VANILLA_METAL_PRESENT_HIDDEN").is_ok_and(|value| value == "1");
		Ok(WindowOutput { view, layer, pipeline, use_vertical_sync, drawable_size: [0, 0], layer_frame, scale_factor, color_space: None, drawable: None, taker, last_frame_instant: Instant::now(), has_presented: false, is_hidden_presented, is_presented_kept: false, presented_drawable: None })
	}

	//==============================================================================
	/// 화면을 넘길 파이프라인의 자리. (일꾼에게 맡길 때)
	//==============================================================================
	pub(crate) fn get_pipeline_slot(&self) -> &Arc<BuildSlot<MetalPipeline>> {
		&self.pipeline
	}

	//==============================================================================
	/// 창의 크기, 배율, 색 공간 따라가기. (프레임 머리에서, 달라진 것만 고친다)
	/// - 드로어블을 받는 중이면 다음 프레임에 고친다. 받는 스레드가 레이어의 자물쇠를 쥐고 있어 같이 서게 된다. 그동안 그린 것은 크기가 맞을 때만 넘어간다.
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (물리 픽셀)
	//==============================================================================
	pub(crate) fn follow_window(&mut self, screen_size: [u32; 2]) {
		if self.taker.is_pending() {
			self.drawable = self.take_drawable();
			if self.taker.is_pending() {
				return;
			}
		}
		if self.drawable_size != screen_size {
			self.drawable_size = screen_size;
			self.layer.setDrawableSize(CGSize { width: f64::from(screen_size[0]), height: f64::from(screen_size[1]) });
			// 앞의 크기로 받아 둔 것은 넘기지 않고 돌려준다.
			self.drawable = None;
		}
		let layer_frame = self.view.bounds();
		let window = self.view.window();
		let scale_factor = window.as_ref().map_or(self.scale_factor, |window| window.backingScaleFactor());
		if layer_frame != self.layer_frame || scale_factor != self.scale_factor {
			self.layer_frame = layer_frame;
			self.scale_factor = scale_factor;
			change_layer(|| {
				self.layer.setFrame(layer_frame);
				self.layer.setContentsScale(scale_factor);
			});
		}
		let color_space = window.and_then(|window| window.colorSpace());
		if color_space.is_some() && color_space != self.color_space {
			if let Some(core_color_space) = color_space.as_ref().and_then(|color_space| color_space.CGColorSpace()) {
				self.layer.setColorspace(Some(&core_color_space));
			}
			self.color_space = color_space;
		}
	}

	//==============================================================================
	/// 창이 조금이라도 보이는지.
	/// - 갓 띄운 창은 보인다는 알림이 한두 프레임 늦다. 첫 프레임은 띄우기만 했으면 넘긴다. 그래야 빈 창이 먼저 보이지 않고, 아직 아무것도 넘기지 않아 드로어블이 남아 있으므로 서지도 않는다.
	//==============================================================================
	fn is_shown(&self) -> bool {
		self.is_hidden_presented || self.view.window().is_some_and(|window| window.occlusionState().contains(NSWindowOcclusionState::Visible) || !self.has_presented && window.isVisible())
	}

	//==============================================================================
	/// 드로어블 받기. (빈 것이 없으면 화면이 하나를 돌려줄 때까지, 길어야 DRAWABLE_PATIENCE 만큼 선다. 앞의 것이 늦었으면 서지 않는다)
	//==============================================================================
	fn take_drawable(&mut self) -> Option<MetalDrawable> {
		self.taker.take(DRAWABLE_PATIENCE).map(|drawable| drawable.0)
	}

	//==============================================================================
	/// 화면을 드로어블로 옮기고 넘기는 명령 적기.
	///
	/// # 인자
	/// - `commands`: 명령의 흐름. (열린 명령 묶음이 없을 때 부른다)
	/// - `screen`: 다 그린 화면. (표본 하나)
	///
	/// # 돌려줌
	/// 넘겼으면 true. 창이 보이지 않거나 드로어블을 받지 못했으면 false.
	//==============================================================================
	pub(crate) fn present(&mut self, commands: &mut CommandStream, screen: &TargetAttachment) -> bool {
		if !self.is_shown() {
			self.drawable = None;
			return false;
		}
		let Some(drawable) = self.drawable.take().or_else(|| self.take_drawable()) else {
			return false;
		};
		let target = drawable.texture();
		if [target.width() as u32, target.height() as u32] != screen.size {
			return false;
		}
		let descriptor = MTLRenderPassDescriptor::new();
		// SAFETY: 첫 색 판이다.
		let color_descriptor = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
		color_descriptor.setTexture(Some(&target));
		color_descriptor.setLoadAction(MTLLoadAction::DontCare);
		color_descriptor.setStoreAction(MTLStoreAction::Store);
		let command_buffer = commands.open_main();
		let encoder = command_buffer.renderCommandEncoderWithDescriptor(&descriptor).expect("열린 명령 버퍼는 그리기 명령을 받는다");
		encoder.setLabel(Some(&NSString::from_str("vanilla-engine 화면 넘기기")));
		let start_instant = Instant::now();
		let is_ready = self.pipeline.is_finished();
		encoder.setRenderPipelineState(&self.pipeline.wait().unwrap_or_else(|error| panic!("{}", error)));
		if !is_ready {
			log_build::<MetalShaders>("네모", "presentFragment", start_instant);
		}
		// SAFETY: 셰이더는 0 번 텍스처만 읽고 정점은 번호로만 셈한다.
		unsafe {
			encoder.setFragmentTexture_atIndex(Some(&screen.texture), 0);
			encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
		}
		encoder.endEncoding();
		let metal_drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
		command_buffer.presentDrawable(metal_drawable);
		self.has_presented = true;
		if self.is_presented_kept {
			self.presented_drawable = Some(drawable);
		}
		true
	}

	//==============================================================================
	/// 다음 프레임을 시작할 때까지 기다리기. (명령을 낸 뒤에 부른다)
	/// - 넘긴 프레임이면 다음 드로어블을 미리 받는다. 수직 동기를 끄면 화면을 기다리지 않는 드로어블이 바로 온다.
	/// - 넘기지 않은 프레임은 화면이 걸음을 맞춰 주지 않으므로, 수직 동기를 켰거나 창이 보이지 않으면 앞 프레임에서 주사 한 번만큼 쉰다.
	///
	/// # 인자
	/// - `is_presented`: 이 프레임을 넘겼는지.
	//==============================================================================
	pub(crate) fn wait_for_next_frame(&mut self, is_presented: bool) {
		if is_presented {
			self.drawable = self.take_drawable();
		}
		let now = Instant::now();
		// 보이지 않는 창은 수직 동기를 껐어도 쉰다.
		if !self.use_vertical_sync && (is_presented || self.is_shown()) || self.drawable.is_some() && is_presented {
			self.last_frame_instant = now;
			return;
		}
		let next_instant = self.last_frame_instant + Duration::from_secs_f64(1.0 / self.read_refresh_rate());
		std::thread::sleep(next_instant.saturating_duration_since(now));
		self.last_frame_instant = next_instant.max(now);
	}

	//==============================================================================
	/// 창이 있는 화면의 주사율. (ProMotion 이면 가장 빠른 것)
	//==============================================================================
	fn read_refresh_rate(&self) -> f64 {
		let screen = self.view.window().and_then(|window: Retained<NSWindow>| window.screen()).or_else(|| MainThreadMarker::new().and_then(NSScreen::mainScreen));
		// 맥 12 부터 있는 물음이다.
		screen.filter(|screen| screen.respondsToSelector(sel!(maximumFramesPerSecond))).map(|screen| screen.maximumFramesPerSecond() as f64).filter(|refresh_rate| *refresh_rate >= 1.0).unwrap_or(FALLBACK_REFRESH_RATE)
	}

	//==============================================================================
	/// 넘긴 드로어블을 쥐어 두기. (시험용, 숨긴 창에도 넘기고 넘긴 것을 읽을 수 있게 짓는다)
	//==============================================================================
	pub(crate) fn keep_presented(&mut self) {
		self.is_hidden_presented = true;
		self.is_presented_kept = true;
		self.layer.setFramebufferOnly(false);
		self.drawable = None;
	}

	//==============================================================================
	/// 마지막에 넘긴 드로어블의 텍스처. (keep_presented 뒤에만)
	//==============================================================================
	pub(crate) fn find_presented_texture(&self) -> Option<MetalTexture> {
		self.presented_drawable.as_ref().map(|drawable| drawable.texture())
	}

	//==============================================================================
	/// 레이어에 적은 값. (시험용, 크기와 배율과 자리와 색 공간이 창의 것인지)
	//==============================================================================
	pub(crate) fn read_layer_values(&self) -> ([f64; 2], f64, [f64; 4], bool) {
		let (size, frame) = (self.layer.drawableSize(), self.layer.frame());
		let window_color_space = self.view.window().and_then(|window| window.colorSpace()).and_then(|color_space| color_space.CGColorSpace());
		([size.width, size.height], self.layer.contentsScale(), [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height], window_color_space.is_some() && window_color_space == self.layer.colorspace())
	}
}

impl Drop for WindowOutput {
	//==============================================================================
	/// 레이어 떼기. (창은 엔진이 닫는다)
	//==============================================================================
	fn drop(&mut self) {
		change_layer(|| self.layer.removeFromSuperlayer());
	}
}
