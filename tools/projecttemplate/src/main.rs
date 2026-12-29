//==============================================================================
// 새 게임 프로젝트의 시작 파일. (tools/projecttemplate 을 복사해 이름만 바꿔 쓴다)
// - 빈 장면 하나에 엔진 이름과 사이트 링크만 그린다. 여기서부터 게임을 짓는다.
// - 실행: cargo run
//==============================================================================

use vanilla::{Color, Engine, EngineConfiguration, Graphic, QualityLevel, Scene, SceneBase, TextAlign, TextBaseline, Vector2};

//==============================================================================
// 첫 씬.
//==============================================================================
struct MainScene {
	scene_base: SceneBase,
}

impl Scene for MainScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 이전 출력. (배경을 칠하고 기준 해상도 좌표계를 건다)
	//==============================================================================
	fn pre_draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw_scene_background(graphic);
	}

	//==============================================================================
	// 출력.
	//==============================================================================
	fn draw(&mut self, graphic: &mut Graphic) {
		graphic.set_fill_color(Color::white());
		graphic.set_text_align(TextAlign::Center);
		graphic.set_text_baseline(TextBaseline::Middle);
		graphic.set_font_string("48px default");
		graphic.draw_fill_text("vanilla-engine", 640.0, 330.0);
		graphic.set_font_string("16px default");
		graphic.draw_fill_text("VANILLAPUNCH.COM", 640.0, 680.0);
	}
}

//==============================================================================
// 시작.
//==============================================================================
fn main() {
	// 맥은 Metal, 윈도우는 DirectX 12, 리눅스는 Vulkan, 웹은 WebGL2 로 그린다. (셰이더를 굽는 도구가 없으면 OpenGL)
	vanilla_nativegraphics::install();
	let engine_configuration = EngineConfiguration {
		title: String::from("vanilla-engine"),
		auto_resize_on_window_resize: true,
		reference_resolution_size: Vector2::create(1280.0, 720.0),
		// 품질 단계: vanilla-engine 트랙 기본 셋업은 보통에서 높음이다. 고른 단계가 이 게임의 처음 화면이다. (낮음, 최고도 고를 수 있다)
		quality_level: Some(QualityLevel::High),
		..EngineConfiguration::new()
	};
	let engine = Engine::new(engine_configuration);
	let main_scene = MainScene {
		scene_base: SceneBase::new(),
	};
	if let Err(error) = engine.run(Box::new(main_scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
